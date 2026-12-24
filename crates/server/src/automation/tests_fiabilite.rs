//! Fiabilité du moteur : attentes, redémarrages, horaires, ordres ratés. L'horloge est simulée ; un
//! seul essai passe par la vraie boucle ([`spawn`]), avec une attente d'une seconde.

use std::path::Path;
use std::sync::mpsc::{channel, Receiver};
use std::sync::Mutex;

use protocol::automation::CoverCommand;

use super::*;

/// Fait une règle jusqu'au bout, attentes comprises : comme la boucle du moteur, sans attendre.
pub(super) async fn run_to_end(
    firing: Firing,
    actuator: Arc<dyn Actuator>,
    ui: EventSink,
    names: HashMap<u64, String>,
    lights: HashSet<u64>,
    watch: Watch,
) {
    let id = firing.rule.id;
    let engine = watch
        .engine
        .clone()
        .unwrap_or_else(|| Arc::new(Mutex::new(Engine::new(vec![firing.rule.clone()]))));
    let mut clock = Clock::local();
    let mut step = Step::default();
    engine
        .lock()
        .unwrap()
        .submit(firing, watch.trial, &clock, &mut step);
    while let Some(job) = step.launch.pop() {
        let (names, lights) = (names.clone(), lights.clone());
        let end = run(
            job,
            actuator.clone(),
            ui.clone(),
            names,
            lights,
            watch.clone(),
        )
        .await;
        let mut engine = engine.lock().unwrap();
        let wait = end.as_ref().map_or(0, |(_, s)| *s);
        engine.segment_done(id, end, &clock, &mut step);
        clock.now += wait as f64;
        engine.due_runs(&clock, &mut step);
        for event in step.events.drain(..) {
            ui.send(event);
        }
    }
}

/// L'heure de Paris en 2026 : été du 29 mars au 25 octobre, à 1 h UTC.
#[derive(Clone, Copy, Debug)]
struct Paris;

const SUMMER: std::ops::Range<i64> = 1_774_746_000..1_792_890_000;

fn paris(hours: i32) -> chrono::FixedOffset {
    chrono::FixedOffset::east_opt(hours * 3600).unwrap()
}

impl chrono::TimeZone for Paris {
    type Offset = chrono::FixedOffset;

    fn from_offset(_: &chrono::FixedOffset) -> Self {
        Paris
    }

    fn offset_from_local_date(
        &self,
        _: &chrono::NaiveDate,
    ) -> chrono::MappedLocalTime<chrono::FixedOffset> {
        unreachable!("inutile ici")
    }

    fn offset_from_local_datetime(
        &self,
        local: &chrono::NaiveDateTime,
    ) -> chrono::MappedLocalTime<chrono::FixedOffset> {
        let local = local.and_utc().timestamp();
        let summer = SUMMER.contains(&(local - 7200));
        let winter = !SUMMER.contains(&(local - 3600));
        match (summer, winter) {
            (true, true) => chrono::MappedLocalTime::Ambiguous(paris(2), paris(1)),
            (true, false) => chrono::MappedLocalTime::Single(paris(2)),
            (false, true) => chrono::MappedLocalTime::Single(paris(1)),
            (false, false) => chrono::MappedLocalTime::None,
        }
    }

    fn offset_from_utc_date(&self, _: &chrono::NaiveDate) -> chrono::FixedOffset {
        paris(1)
    }

    fn offset_from_utc_datetime(&self, utc: &chrono::NaiveDateTime) -> chrono::FixedOffset {
        let summer = SUMMER.contains(&utc.and_utc().timestamp());
        paris(if summer { 2 } else { 1 })
    }
}

/// L'horloge à cet instant, à Paris.
fn at(now: f64) -> Clock {
    use chrono::TimeZone;
    let mut clock = Clock::at(
        &Paris.timestamp_opt(now as i64, 0).unwrap(),
        |day, minute| wall_instant(&Paris, day, minute),
    );
    clock.now = now;
    clock
}

/// L'instant de « jour/mois/2026 h:min » à Paris (la première fois si l'heure existe deux fois).
fn paris_time(day: u32, month: u32, hour: u32, minute: u32) -> f64 {
    use chrono::Datelike;
    let date = chrono::NaiveDate::from_ymd_opt(2026, month, day).unwrap();
    wall_instant(&Paris, date.num_days_from_ce(), hour * 60 + minute)
}

/// Un dossier de données factice, effacé à la fin.
struct Dir(PathBuf);

impl Dir {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("ostal-regles-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Dir(dir)
    }

    fn file(&self) -> PathBuf {
        self.0.join(STATE_FILE)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Des appareils qui notent les ordres reçus, et répondent les erreurs prévues.
#[derive(Default)]
struct Devices {
    sent: Mutex<Vec<(u64, Order)>>,
    errors: Mutex<Vec<anyhow::Error>>,
    orders: Orders,
}

impl Devices {
    fn receive(&self, node_id: u64, order: Order) -> Result<()> {
        self.sent.lock().unwrap().push((node_id, order));
        self.errors.lock().unwrap().pop().map_or(Ok(()), Err)
    }
}

impl Actuator for Devices {
    fn orders(&self) -> &Orders {
        &self.orders
    }

    fn set_on_off(&self, node_id: u64, command: OnOffCommand) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move { self.receive(node_id, Order::Switch(command)) })
    }

    fn set_cover(&self, node_id: u64, command: CoverCommand) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move { self.receive(node_id, Order::Cover(command)) })
    }
}

const DOOR: u64 = 4;
const LAMP: u64 = 9;
const ON: Order = Order::Switch(OnOffCommand::On);
const OFF: Order = Order::Switch(OnOffCommand::Off);
const TOGGLE: Order = Order::Switch(OnOffCommand::Toggle);

/// Un serveur : le moteur, son fichier d'état, des appareils factices. Fait ce que fait la boucle de
/// [`spawn`], à l'heure qu'on lui donne.
struct House {
    engine: Arc<Mutex<Engine>>,
    keeper: Keeper,
    devices: Arc<Devices>,
    ui: EventSink,
    seen: Receiver<Event>,
}

impl House {
    fn start(rules: Vec<Rule>, state: Option<&Path>, now: f64) -> Self {
        let mut engine = Engine::new(rules);
        engine.init_mode(HomeMode::Present);
        let file = state.and_then(|p| saved::load(p).0);
        engine.restore(file, &at(now));
        let (tx, seen) = channel();
        let mut house = House {
            engine: Arc::new(Mutex::new(engine)),
            keeper: Keeper::new(state.map(Path::to_path_buf)),
            devices: Arc::default(),
            ui: EventSink::new(tx),
            seen,
        };
        house.keeper.save(&house.engine, now, false);
        house
    }

    /// Prend les déclenchements, écrit l'état et rend les étapes à faire.
    fn begin(&mut self, now: f64, act: impl FnOnce(&mut Engine, &mut Step)) -> Vec<Job> {
        let mut step = Step::default();
        act(&mut self.engine.lock().unwrap(), &mut step);
        self.keeper.save(&self.engine, now, false);
        step.events.into_iter().for_each(|e| self.ui.send(e));
        step.launch
    }

    /// Les actions d'une exécution, jusqu'à sa prochaine attente.
    fn segment(&self, job: Job) -> impl Future<Output = Option<(Job, u64)>> + Send + 'static {
        let watch = Watch {
            engine: Some(self.engine.clone()),
            trial: job.trial,
        };
        let names = HashMap::from([(LAMP, "Lampe".to_string())]);
        run(
            job,
            self.devices.clone(),
            self.ui.clone(),
            names,
            HashSet::new(),
            watch,
        )
    }

    /// Dans `secs` secondes (temps simulé), pendant que les actions se font.
    fn later(&self, secs: u64, act: impl FnOnce(&mut Engine, &Devices) + Send + 'static) {
        let (engine, devices) = (self.engine.clone(), self.devices.clone());
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(secs)).await;
            act(&mut engine.lock().unwrap(), &devices);
        });
    }

    async fn finish(&mut self, now: f64, mut jobs: Vec<Job>) {
        while let Some(job) = jobs.pop() {
            let id = job.firing.rule.id;
            let end = self.segment(job).await;
            jobs.extend(self.begin(now, |e, step| e.segment_done(id, end, &at(now), step)));
        }
    }

    async fn event(&mut self, now: f64, event: Event) {
        let jobs = self.begin(now, |e, step| {
            for firing in e.on_event(&event, &at(now)) {
                e.submit(firing, false, &at(now), step);
            }
        });
        self.finish(now, jobs).await;
    }

    async fn tick(&mut self, now: f64) {
        let jobs = self.begin(now, |e, step| {
            e.due_runs(&at(now), step);
            for firing in e.on_tick(&at(now)) {
                e.submit(firing, false, &at(now), step);
            }
            e.flush_alerts(&at(now), step);
        });
        self.finish(now, jobs).await;
    }

    /// La porte s'ouvre, puis se referme une seconde après.
    async fn pass(&mut self, now: f64) {
        for (value, at) in [(false, now), (true, now), (false, now + 1.0)] {
            self.event(at, state(DOOR, StateKind::Open, value, at))
                .await;
        }
    }

    async fn status(&mut self, now: f64, node_id: u64, online: bool) {
        let status = if online {
            NodeStatus::Online
        } else {
            NodeStatus::Unreachable {
                error: String::new(),
                retry_in_s: 5,
            }
        };
        self.event(now, Event::Status { node_id, status }).await;
    }

    /// Les ordres reçus depuis la dernière fois.
    fn sent(&self) -> Vec<Order> {
        let mut sent = self.devices.sent.lock().unwrap();
        sent.drain(..).map(|(_, order)| order).collect()
    }

    /// (comptes rendus, notifications) depuis la dernière fois.
    fn said(&self) -> (Vec<(bool, String)>, Vec<String>) {
        let (mut runs, mut notes) = (Vec::new(), Vec::new());
        for event in self.seen.try_iter() {
            match event {
                Event::RuleRun { ok, detail, .. } => runs.push((ok, detail)),
                Event::Notification { title, message, .. } => {
                    notes.push(format!("{title} : {message}"))
                }
                _ => {}
            }
        }
        (runs, notes)
    }
}

fn state(node_id: u64, kind: StateKind, value: bool, at: f64) -> Event {
    Event::State {
        node_id,
        kind,
        value,
        at,
    }
}

fn degrees(value: f64, at: f64) -> Event {
    Event::Measurement {
        node_id: DOOR,
        kind: MeasureKind::Temperature,
        value,
        at,
    }
}

fn switch(command: OnOffCommand) -> Action {
    Action::SetOnOff {
        node_id: LAMP,
        command,
    }
}

/// « Porte ouverte : allumer, attendre 5 min, éteindre », anti-rafale de 10 min.
fn passage_light() -> Rule {
    let mut rule = Rule::new(1);
    rule.name = "Entrée".into();
    rule.trigger = Trigger::Contact {
        node_id: DOOR,
        open: true,
    };
    rule.cooldown_s = 600;
    rule.actions = vec![
        switch(OnOffCommand::On),
        Action::Delay { seconds: 300 },
        switch(OnOffCommand::Off),
    ];
    rule
}

fn daily(hour: u8, minute: u8) -> Rule {
    let mut rule = Rule::new(1);
    rule.name = "Volets".into();
    rule.trigger = Trigger::Time {
        hour,
        minute,
        days: [true; 7],
    };
    rule.actions = vec![switch(OnOffCommand::Off)];
    rule
}

fn hot(for_s: u64) -> Rule {
    let mut rule = passage_light();
    rule.trigger = Trigger::Threshold {
        node_id: DOOR,
        measure: MeasureKind::Temperature,
        above: true,
        value: 25.0,
        for_s,
    };
    rule.cooldown_s = 0;
    rule.actions = vec![switch(OnOffCommand::Off)];
    rule
}

/// Un mardi ordinaire, 19 h.
fn evening() -> f64 {
    paris_time(10, 2, 19, 0)
}

// --- Une exécution par règle, le minuteur repart au dernier passage (automatisations-1) ---

#[tokio::test]
async fn the_light_goes_off_after_the_last_passage_even_within_the_cooldown() {
    let t = evening();
    let mut house = House::start(vec![passage_light()], None, t);
    house.pass(t).await;
    house.pass(t + 240.0).await; // retenu par l'anti-rafale
    assert_eq!(house.sent(), [ON]);
    house.tick(t + 301.0).await;
    house.tick(t + 539.0).await;
    assert_eq!(house.sent(), [], "le second passage prolonge");
    house.tick(t + 541.0).await;
    house.tick(t + 900.0).await;
    assert_eq!(house.sent(), [OFF], "une seule fois");
    let (runs, _) = house.said();
    assert_eq!(runs.len(), 1);
    assert!(runs[0].1.contains("prolongée"), "{runs:?}");
}

#[tokio::test]
async fn a_condition_broken_by_the_rule_itself_still_extends_the_wait() {
    let mut rule = passage_light();
    rule.cooldown_s = 0;
    rule.conditions = vec![Condition::Switch {
        node_id: LAMP,
        on: false,
    }];
    let t = evening();
    let mut house = House::start(vec![rule], None, t);
    house
        .event(t, state(LAMP, StateKind::OnOff, false, t))
        .await;
    house.pass(t).await;
    house.event(t, state(LAMP, StateKind::OnOff, true, t)).await;
    house.pass(t + 200.0).await;
    house.tick(t + 310.0).await;
    assert_eq!(house.sent(), [ON]);
    house.tick(t + 501.0).await;
    assert_eq!(house.sent(), [OFF]);
}

#[tokio::test]
async fn a_new_firing_replaces_the_waiting_run_and_never_toggles_twice() {
    let mut rule = passage_light();
    rule.cooldown_s = 0;
    rule.actions = vec![
        switch(OnOffCommand::Toggle),
        Action::Delay { seconds: 300 },
        switch(OnOffCommand::Toggle),
    ];
    let t = evening();
    let mut house = House::start(vec![rule], None, t);
    for passage in [0.0, 100.0, 200.0] {
        house.pass(t + passage).await;
    }
    assert_eq!(house.sent(), [TOGGLE]);
    house.tick(t + 499.0).await;
    assert_eq!(house.sent(), []);
    house.tick(t + 501.0).await;
    house.tick(t + 1000.0).await;
    assert_eq!(house.sent(), [TOGGLE]);
    let (runs, _) = house.said();
    assert_eq!(runs.len(), 3, "{runs:?}");
    // La fois d'après repart à neuf.
    house.pass(t + 2000.0).await;
    assert_eq!(house.sent(), [TOGGLE]);
}

#[tokio::test]
async fn firings_during_the_actions_take_their_turn_and_none_is_lost() {
    let mut rule = passage_light();
    rule.cooldown_s = 0;
    rule.actions = vec![switch(OnOffCommand::On)];
    let t = evening();
    let mut house = House::start(vec![rule], None, t);
    house.event(t, state(DOOR, StateKind::Open, false, t)).await;
    let fire = |engine: &mut Engine, step: &mut Step| {
        engine.on_event(&state(DOOR, StateKind::Open, false, t), &at(t));
        for f in engine.on_event(&state(DOOR, StateKind::Open, true, t), &at(t)) {
            engine.submit(f, false, &at(t), step);
        }
    };
    let first = house.begin(t, fire);
    assert_eq!(first.len(), 1);
    assert!(house.begin(t, fire).is_empty(), "une seule à la fois");
    house.finish(t, first).await;
    assert_eq!(house.sent(), [ON, ON]);
    assert_eq!(house.said().0.len(), 2);
}

// --- Redémarrages (automatisations-5) ---

#[tokio::test]
async fn a_waiting_run_survives_a_restart_and_runs_once() {
    // (secondes entre l'arrêt et le retour, la suite est faite)
    for (back, done) in [
        (100.0, true),
        (300.0 + 600.0, true),
        (300.0 + 1200.0, false),
    ] {
        let dir = Dir::new("reprise");
        let t = evening();
        let mut house = House::start(vec![passage_light()], Some(&dir.file()), t);
        house.pass(t).await;
        drop(house);

        let mut house = House::start(vec![passage_light()], Some(&dir.file()), t + back);
        house.tick(t + back).await;
        if back < 300.0 {
            assert_eq!(house.sent(), [], "pas avant l'heure");
            house.tick(t + 301.0).await;
        }
        assert_eq!(house.sent(), if done { vec![OFF] } else { vec![] });
        let (runs, notes) = house.said();
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].0, done, "{runs:?}");
        assert_eq!(notes.is_empty(), done, "{notes:?}");
        if !done {
            assert!(notes[0].contains("éteindre"), "{notes:?}");
        }
        drop(house);

        let mut house = House::start(vec![passage_light()], Some(&dir.file()), t + back + 400.0);
        house.tick(t + back + 400.0).await;
        assert_eq!(house.sent(), [], "jamais deux fois");
        assert_eq!(house.said().0, []);
    }
}

#[tokio::test]
async fn a_rule_changed_while_stopped_does_not_resume() {
    let mut changed = passage_light();
    changed.actions.pop();
    let mut disabled = passage_light();
    disabled.enabled = false;
    for rules in [vec![changed], vec![disabled], vec![]] {
        let dir = Dir::new("changee");
        let t = evening();
        let mut house = House::start(vec![passage_light()], Some(&dir.file()), t);
        house.pass(t).await;
        house.sent();
        let mut house = House::start(rules, Some(&dir.file()), t + 310.0);
        house.tick(t + 310.0).await;
        assert_eq!(house.sent(), []);
        let (runs, notes) = house.said();
        assert!(runs[0].1.contains("arrêtée"), "{runs:?}");
        assert!(notes.is_empty());
    }
}

#[tokio::test]
async fn a_stop_in_the_middle_of_the_actions_is_told_and_nothing_is_redone() {
    let dir = Dir::new("coupure");
    let t = evening();
    let mut house = House::start(vec![passage_light()], Some(&dir.file()), t);
    house.pass(t).await;
    // L'échéance arrive ; le serveur est coupé avant de savoir si la lampe s'est éteinte.
    let jobs = house.begin(t + 301.0, |e, step| e.due_runs(&at(t + 301.0), step));
    assert_eq!(jobs.len(), 1);
    drop(house);
    let mut house = House::start(vec![passage_light()], Some(&dir.file()), t + 310.0);
    house.tick(t + 310.0).await;
    assert_eq!(house.sent(), []);
    let (runs, notes) = house.said();
    assert!(!runs[0].0);
    assert_eq!(notes.len(), 1, "{notes:?}");
}

#[tokio::test]
async fn a_full_disk_neither_stops_the_engine_nor_repeats_actions() {
    let dir = Dir::new("plein");
    let t = evening();
    let mut house = House::start(vec![passage_light()], Some(&dir.file()), t);
    house.pass(t).await;
    assert!(dir.file().exists());
    // Plus rien ne s'écrit : le fichier temporaire est un dossier.
    let block = dir.file().with_extension("json.tmp");
    std::fs::create_dir_all(block.join("x")).unwrap();
    house.tick(t + 301.0).await;
    assert_eq!(house.sent(), [ON, OFF], "le moteur continue de mémoire");
    assert!(
        !dir.file().exists(),
        "l'ancien état ferait refaire la suite"
    );
    let mut house = House::start(vec![passage_light()], Some(&dir.file()), t + 310.0);
    house.tick(t + 310.0).await;
    assert_eq!(house.sent(), []);
    // La panne n'est dite qu'une fois, et les petits changements ne réessaient pas sans cesse.
    let mut keeper = Keeper::new(Some(dir.file()));
    let engine = Mutex::new(Engine::new(Vec::new()));
    engine.lock().unwrap().dirty = Dirty::Now;
    assert!(keeper.save(&engine, t, false).is_some());
    assert!(!keeper.is_due(engine.lock().unwrap().dirty, t + 30.0));
    assert!(keeper.is_due(engine.lock().unwrap().dirty, t + 61.0));
    assert!(keeper.save(&engine, t + 61.0, false).is_none());
    // La place revient.
    std::fs::remove_dir_all(&block).unwrap();
    keeper.save(&engine, t + 122.0, false);
    assert!(dir.file().exists());
}

#[test]
fn an_unreadable_state_is_set_aside() {
    for content in ["{ pas du json", r#"{"version": 99}"#] {
        let dir = Dir::new("illisible");
        std::fs::write(dir.file(), content).unwrap();
        let (file, problem) = saved::load(&dir.file());
        assert!(file.is_none() && problem.is_some());
        assert!(!dir.file().exists());
        assert!(dir.file().with_extension("json.illisible").exists());
    }
}

#[tokio::test]
async fn measures_do_not_write_to_disk() {
    let dir = Dir::new("mesures");
    let t = evening();
    let mut house = House::start(vec![hot(600)], Some(&dir.file()), t);
    house.event(t + 1.0, degrees(20.0, t + 1.0)).await;
    house.tick(t + 100.0).await;
    std::fs::remove_file(dir.file()).unwrap();
    for i in 0..200 {
        let now = t + 101.0 + f64::from(i);
        house
            .event(now, degrees(20.0 + f64::from(i % 5), now))
            .await;
    }
    assert!(!dir.file().exists());
}

// --- Règles à heure fixe (#41) ---

/// Les secondes (depuis le début) où la règle est partie, avec un battement toutes les 5 s.
async fn runs_between(house: &mut House, from: f64, to: f64) -> Vec<f64> {
    let (mut now, mut fired) = (from, Vec::new());
    while now < to {
        house.tick(now).await;
        fired.extend(house.sent().iter().map(|_| now));
        now += 5.0;
    }
    fired
}

#[tokio::test]
async fn a_daily_rule_runs_once_a_day_including_on_clock_changes() {
    // (jour, mois, heure voulue, heure réelle du passage)
    let ordinary = paris_time(11, 2, 21, 30);
    let mut house = House::start(vec![daily(21, 30)], None, ordinary - 3600.0);
    let fired = runs_between(&mut house, ordinary - 3600.0, ordinary + 90_000.0).await;
    assert_eq!(fired, [ordinary, ordinary + 86_400.0]);

    // 29 mars : 2 h 30 n'existe pas, la règle part à 3 h 30.
    let spring = paris_time(29, 3, 3, 30);
    let mut house = House::start(vec![daily(2, 30)], None, spring - 7200.0);
    let fired = runs_between(&mut house, spring - 7200.0, spring + 7200.0).await;
    assert_eq!(fired, [spring]);

    // 25 octobre : 2 h 30 existe deux fois, la règle part la première.
    let autumn = paris_time(25, 10, 2, 30);
    let mut house = House::start(vec![daily(2, 30)], None, autumn - 3600.0);
    let fired = runs_between(&mut house, autumn - 3600.0, autumn + 9000.0).await;
    assert_eq!(fired, [autumn]);
}

#[tokio::test]
async fn a_daily_rule_does_not_run_again_when_the_clock_goes_back() {
    for (hour, minute) in [(21, 30), (0, 1)] {
        let mut rule = daily(hour, minute);
        rule.cooldown_s = 0;
        let due = paris_time(11, 2, hour.into(), minute.into());
        // En service depuis plus d'un jour : l'horaire de la veille compte aussi.
        let mut house = House::start(vec![rule], None, due - 90_000.0);
        house.tick(due - 86_400.0).await;
        house.tick(due).await;
        assert_eq!(house.sent(), [OFF, OFF]);
        house.said();
        house.tick(due - 120.0).await;
        house.tick(due).await;
        assert_eq!(house.sent(), []);
        assert_eq!(house.said(), (vec![], vec![]), "ni manquée, ni refaite");
        house.tick(due + 86_400.0).await;
        assert_eq!(house.sent(), [OFF]);
    }
}

#[tokio::test]
async fn a_daily_rule_only_runs_on_its_days() {
    let mut rule = daily(12, 0);
    if let Trigger::Time { days, .. } = &mut rule.trigger {
        *days = [false, true, false, false, false, false, false]; // mardi
    }
    let tuesday = paris_time(10, 2, 12, 0);
    let mut house = House::start(vec![rule], None, tuesday - 86_400.0);
    house.tick(tuesday - 86_400.0).await;
    assert_eq!(house.sent(), []);
    house.tick(tuesday).await;
    assert_eq!(house.sent(), [OFF]);
    house.tick(tuesday + 86_400.0).await;
    assert_eq!(house.sent(), []);
}

#[tokio::test]
async fn a_missed_time_is_caught_up_shortly_after_or_reported() {
    // 23:58, donc rattrapé le lendemain.
    let due = paris_time(11, 2, 23, 58);
    for (back, done) in [(300.0, true), (1200.0, false)] {
        let dir = Dir::new("horaire");
        House::start(vec![daily(23, 58)], Some(&dir.file()), due - 60.0);
        let mut house = House::start(vec![daily(23, 58)], Some(&dir.file()), due + back);
        house.tick(due + back).await;
        house.tick(due + back + 5.0).await;
        assert_eq!(house.sent(), if done { vec![OFF] } else { vec![] });
        let (runs, notes) = house.said();
        assert_eq!(runs.len(), 1, "{runs:?}");
        assert_eq!(runs[0].0, done);
        assert!(runs[0].1.contains("23:58"), "{runs:?}");
        assert_eq!(notes.len(), usize::from(!done), "{notes:?}");
        // Encore un redémarrage : l'horaire est déjà traité.
        let mut house = House::start(vec![daily(23, 58)], Some(&dir.file()), due + back + 60.0);
        house.tick(due + back + 60.0).await;
        assert_eq!((house.sent(), house.said().0), (vec![], vec![]));
    }
}

#[tokio::test]
async fn a_time_already_past_is_not_caught_up_for_a_new_rule_or_a_first_start() {
    let due = paris_time(11, 2, 21, 30);
    // Première installation de cette version : pas de fichier.
    let dir = Dir::new("neuf");
    let mut house = House::start(vec![daily(21, 30)], Some(&dir.file()), due + 120.0);
    house.tick(due + 125.0).await;
    assert_eq!((house.sent(), house.said().0), (vec![], vec![]));
    // Règle créée, déplacée ou réactivée trois minutes après son heure.
    let mut off = daily(21, 30);
    off.enabled = false;
    for before in [vec![], vec![daily(8, 0)], vec![off]] {
        let mut house = House::start(before, None, due - 3600.0);
        house.tick(due - 5.0).await;
        let rules = vec![daily(21, 30)];
        house.engine.lock().unwrap().set_rules(rules, due + 180.0);
        house.tick(due + 185.0).await;
        assert_eq!((house.sent(), house.said().0), (vec![], vec![]));
        house.tick(due + 86_400.0).await;
        assert_eq!(house.sent(), [OFF]);
    }
}

#[tokio::test]
async fn a_time_whose_conditions_fail_is_not_retried_later() {
    let mut rule = daily(21, 30);
    rule.conditions = vec![Condition::Contact {
        node_id: DOOR,
        open: false,
    }];
    let due = paris_time(11, 2, 21, 30);
    let mut house = House::start(vec![rule], None, due - 60.0);
    house
        .event(due, state(DOOR, StateKind::Open, true, due))
        .await;
    house.tick(due).await;
    house
        .event(due + 60.0, state(DOOR, StateKind::Open, false, due + 60.0))
        .await;
    house.tick(due + 65.0).await;
    assert_eq!(house.sent(), []);
}

// --- Seuils et appareils injoignables (#42, #43) ---

#[tokio::test]
async fn a_threshold_does_not_count_the_time_without_news() {
    let t = evening();
    let mut house = House::start(vec![hot(600)], None, t);
    house.event(t, degrees(20.0, t)).await;
    house.event(t + 10.0, degrees(26.0, t + 10.0)).await;
    house
        .event(
            t + 110.0,
            Event::Seen {
                node_id: DOOR,
                at: t + 110.0,
            },
        )
        .await;
    house.status(t + 300.0, DOOR, false).await;
    house.tick(t + 2000.0).await;
    assert_eq!(house.sent(), [], "valeur vieille d'une demi-heure");
    // De retour, toujours chaud : 100 s étaient comptées, il en manque 500.
    house.status(t + 3000.0, DOOR, true).await;
    house.event(t + 3001.0, degrees(26.0, t + 3001.0)).await;
    house.tick(t + 3495.0).await;
    assert_eq!(house.sent(), []);
    house.tick(t + 3502.0).await;
    assert_eq!(house.sent(), [OFF]);
}

#[tokio::test]
async fn a_threshold_already_reported_stays_so_after_a_restart() {
    let dir = Dir::new("seuil");
    let t = evening();
    let mut house = House::start(vec![hot(0)], Some(&dir.file()), t);
    house.event(t, degrees(20.0, t)).await;
    house.event(t + 1.0, degrees(26.0, t + 1.0)).await;
    assert_eq!(house.sent(), [OFF]);
    let t = t + 3600.0;
    let mut house = House::start(vec![hot(0)], Some(&dir.file()), t);
    house.event(t, degrees(26.5, t)).await;
    assert_eq!(house.sent(), [], "déjà fait avant l'arrêt");
    house.event(t + 1.0, degrees(20.0, t + 1.0)).await;
    house.event(t + 2.0, degrees(26.0, t + 2.0)).await;
    assert_eq!(house.sent(), [OFF], "réarmée");
}

#[tokio::test]
async fn a_first_start_does_not_fire_thresholds_already_crossed() {
    let dir = Dir::new("premier");
    let t = evening();
    let mut house = House::start(vec![hot(0)], Some(&dir.file()), t);
    house.event(t, degrees(26.0, t)).await;
    assert_eq!(house.sent(), []);
    // Une règle créée pendant que le serveur tourne, elle, part tout de suite.
    let mut house = House::start(vec![], None, t);
    house.engine.lock().unwrap().set_rules(vec![hot(0)], t);
    house.event(t, degrees(26.0, t)).await;
    assert_eq!(house.sent(), [OFF]);
}

#[tokio::test]
async fn the_cooldown_survives_a_restart_but_not_a_wrong_clock() {
    let mut rule = passage_light();
    rule.actions.truncate(1);
    let dir = Dir::new("rafale");
    let t = evening();
    let mut house = House::start(vec![rule.clone()], Some(&dir.file()), t);
    house.pass(t).await;
    assert_eq!(house.sent(), [ON]);
    let mut house = House::start(vec![rule.clone()], Some(&dir.file()), t + 60.0);
    house.pass(t + 60.0).await;
    assert_eq!(house.sent(), [], "10 minutes ne sont pas passées");
    // L'horloge du Mac était en avance d'un an : la règle n'est pas bloquée un an.
    let mut house = House::start(vec![rule], Some(&dir.file()), t - 31_000_000.0);
    house.pass(t - 31_000_000.0).await;
    assert_eq!(house.sent(), [ON]);
}

#[tokio::test]
async fn an_unreachable_countdown_goes_on_after_a_restart() {
    let mut rule = hot(0);
    rule.trigger = Trigger::Unreachable {
        node_id: DOOR,
        for_s: 86_400,
    };
    let dir = Dir::new("absent");
    let t = evening();
    let mut house = House::start(vec![rule.clone()], Some(&dir.file()), t);
    house.status(t, DOOR, false).await;
    house.tick(t + 100.0).await;
    // Redémarré après 23 h : il ne manque qu'une heure.
    let t2 = t + 82_800.0;
    let mut house = House::start(vec![rule.clone()], Some(&dir.file()), t2);
    house.status(t2 + 1.0, DOOR, false).await;
    house.tick(t2 + 400.0).await;
    assert_eq!(house.sent(), []);
    house.tick(t + 86_401.0).await;
    assert_eq!(house.sent(), [OFF]);
    // Déjà signalé : pas de nouveau à chaque démarrage.
    let t3 = t + 90_000.0;
    let mut house = House::start(vec![rule], Some(&dir.file()), t3);
    house.status(t3 + 1.0, DOOR, false).await;
    house.tick(t3 + 4000.0).await;
    assert_eq!(house.sent(), []);
}

#[tokio::test]
async fn an_overdue_unreachable_waits_for_the_network_to_come_back() {
    let mut rule = hot(0);
    rule.trigger = Trigger::Unreachable {
        node_id: DOOR,
        for_s: 3600,
    };
    let dir = Dir::new("reseau");
    let t = evening();
    let mut house = House::start(vec![rule.clone()], Some(&dir.file()), t);
    house.status(t, DOOR, false).await;
    house.tick(t + 100.0).await;
    let t = t + 7200.0;
    let mut house = House::start(vec![rule], Some(&dir.file()), t);
    house.status(t + 1.0, DOOR, false).await;
    house.tick(t + 290.0).await;
    assert_eq!(house.sent(), []);
    house.tick(t + 302.0).await;
    assert_eq!(house.sent(), [OFF]);
}

// --- Ordres Matter ratés (automatisations-2) et mode (automatisations-8) ---

#[tokio::test(start_paused = true)]
async fn a_failed_order_is_retried_once_then_reported() {
    let away = || anyhow::Error::from(Undelivered::NotConnected);
    let silent = || anyhow::Error::from(Undelivered::NoAnswer("pas de réponse".into()));
    let refused = || anyhow::anyhow!("commande refusée");
    let stop = CoverCommand::Stop;
    // (action, erreurs, ordres envoyés, réussie)
    let cases = [
        (switch(OnOffCommand::Off), vec![away()], 2, true),
        (switch(OnOffCommand::Toggle), vec![away()], 2, true),
        (switch(OnOffCommand::Off), vec![silent()], 2, true),
        (
            switch(OnOffCommand::Off),
            vec![silent(), silent()],
            2,
            false,
        ),
        (switch(OnOffCommand::Toggle), vec![silent()], 1, false),
        (switch(OnOffCommand::Off), vec![refused()], 1, false),
        (
            Action::SetCover {
                node_id: LAMP,
                command: stop,
            },
            vec![away()],
            1,
            false,
        ),
    ];
    for (action, errors, sent, ok) in cases {
        let mut rule = daily(21, 30);
        rule.actions = vec![action];
        let due = paris_time(11, 2, 21, 30);
        let mut house = House::start(vec![rule], None, due - 60.0);
        house.status(due - 30.0, LAMP, true).await;
        *house.devices.errors.lock().unwrap() = errors;
        house.tick(due).await;
        let (runs, notes) = house.said();
        assert_eq!(house.sent().len(), sent, "{runs:?}");
        assert_eq!(runs[0].0, ok, "{runs:?}");
        assert_eq!(notes.is_empty(), ok, "{notes:?}");
        if !ok {
            assert!(notes[0].contains("Lampe"), "{notes:?}");
            assert!(notes[0].contains("non commandé"), "{notes:?}");
        }
    }
}

#[tokio::test(start_paused = true)]
async fn an_absent_device_does_not_block_the_other_actions_and_is_reported() {
    let mut rule = daily(21, 30);
    rule.actions = vec![
        switch(OnOffCommand::Off),
        Action::Notify {
            title: "Suite".into(),
            message: String::new(),
        },
    ];
    let due = paris_time(11, 2, 21, 30);
    let mut house = House::start(vec![rule], None, due - 60.0);
    // Jamais revenu : rien d'autre ne part, et l'échec est dit.
    *house.devices.errors.lock().unwrap() = vec![Undelivered::NotConnected.into()];
    house.tick(due).await;
    assert_eq!(house.sent().len(), 1);
    let (runs, notes) = house.said();
    assert!(!runs[0].0);
    assert!(notes[0].starts_with("Suite"), "{notes:?}");
    assert!(notes[1].starts_with("Appareil non commandé"), "{notes:?}");
}

#[tokio::test]
async fn a_mode_that_is_not_saved_is_not_reported_as_done() {
    let (tx, rx) = channel();
    let pump = std::thread::spawn(move || {
        rx.iter()
            .inspect(|e| {
                if let Event::HomeModeRequested { request, .. } = e {
                    crate::cover_reply::answer(
                        crate::cover_reply::take(*request),
                        Err(crate::cover_reply::Failure {
                            why: "disque plein".into(),
                            retry: false,
                        }),
                    );
                }
            })
            .collect::<Vec<Event>>()
    });
    let mut rule = daily(23, 0);
    rule.actions = vec![Action::SetMode {
        mode: HomeMode::Nuit,
    }];
    let firing = Engine::new(vec![rule.clone()])
        .try_fire(&rule, &Clock::local(), String::new(), String::new())
        .unwrap();
    run_to_end(
        firing,
        Arc::<Devices>::default(),
        EventSink::new(tx),
        HashMap::new(),
        HashSet::new(),
        Watch::default(),
    )
    .await;
    let events = pump.join().unwrap();
    assert!(events.iter().any(|e| matches!(
        e,
        Event::RuleRun { ok: false, detail, .. } if detail.contains("non changé : disque plein")
    )));
    assert!(events
        .iter()
        .any(|e| matches!(e, Event::Notification { title, .. } if title == "Mode non changé")));
}

// --- La vraie boucle ---

/// Démarrage avec un historique tout frais (automatisations-7), un arrêt pendant l'attente, puis la
/// reprise. En temps réel : l'attente dure une heure, et l'essai avance l'échéance dans le fichier
/// pendant l'arrêt. Rien ne dépend donc de la vitesse du Mac.
#[tokio::test]
async fn the_loop_ignores_replayed_history_and_resumes_after_a_restart() {
    let dir = Dir::new("boucle");
    let mut rule = passage_light();
    rule.cooldown_s = 0;
    rule.actions[1] = Action::Delay { seconds: 3600 };
    let devices = Arc::<Devices>::default();
    let boot = || {
        let (events, tap) = mpsc::unbounded_channel();
        let (commands, engine_rx) = mpsc::unbounded_channel();
        // L'historique : la porte s'est ouverte à l'instant, avant l'arrêt.
        for open in [false, true, false] {
            let _ = events.send(state(DOOR, StateKind::Open, open, now_unix()));
        }
        let (tx, rx) = channel();
        let engine = spawn(
            vec![rule.clone()],
            HomeMode::Present,
            tap,
            engine_rx,
            EventSink::new(tx),
            devices.clone(),
            Some(dir.file()),
        );
        (events, commands, engine, rx)
    };
    async fn until(what: &str, mut done: impl FnMut() -> bool) {
        for _ in 0..3000 {
            if done() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("jamais vu : {what}");
    }
    let saved = || -> serde_json::Value {
        let text = std::fs::read_to_string(dir.file()).unwrap_or_default();
        serde_json::from_str(&text).unwrap_or_default()
    };

    let (events, commands, engine, _rx) = boot();
    tokio::time::sleep(TICK * 6).await;
    let sent = || devices.sent.lock().unwrap().clone();
    assert_eq!(sent(), [], "l'historique ne déclenche rien");
    events
        .send(state(DOOR, StateKind::Open, true, now_unix()))
        .unwrap();
    until("l'attente sur le disque", || {
        saved()["waiting"][0]["seconds"] == 3600
    })
    .await;
    drop(commands);
    engine.await.unwrap();
    assert_eq!(sent(), [(LAMP, ON)]);

    let mut file = saved();
    file["waiting"][0]["due"] = (now_unix() - 1.0).into();
    std::fs::write(dir.file(), file.to_string()).unwrap();
    let (_events, commands, engine, rx) = boot();
    until("le compte rendu", || {
        rx.try_iter()
            .any(|e| matches!(e, Event::RuleRun { ok: true, .. }))
    })
    .await;
    drop(commands);
    engine.await.unwrap();
    assert_eq!(sent(), [(LAMP, ON), (LAMP, OFF)], "chaque ordre une fois");
}

// --- Le second essai ne défait rien (audit) ---

fn away() -> anyhow::Error {
    Undelivered::NotConnected.into()
}

fn online(engine: &mut Engine, online: bool) {
    let status = if online {
        NodeStatus::Online
    } else {
        NodeStatus::Connecting
    };
    let event = Event::Status {
        node_id: LAMP,
        status,
    };
    engine.on_event(&event, &at(evening()));
}

fn lamp(engine: &mut Engine, on: bool) {
    let t = evening();
    engine.on_event(&state(LAMP, StateKind::OnOff, on, t), &at(t));
}

fn position(engine: &mut Engine, value: f64) {
    let t = evening();
    let event = Event::Measurement {
        node_id: LAMP,
        kind: MeasureKind::Position,
        value,
        at: t,
    };
    engine.on_event(&event, &at(t));
}

/// « Quand le mode devient Absent : éteindre » ; la personne revient avant la prise.
#[tokio::test(start_paused = true)]
async fn a_failed_order_of_a_mode_rule_is_dropped_when_the_mode_changes_back() {
    for (back_home, sent) in [(true, 1), (false, 2)] {
        let mut rule = daily(0, 0);
        rule.trigger = Trigger::Mode {
            to: HomeMode::Absent,
        };
        let t = evening();
        let mut house = House::start(vec![rule], None, t);
        lamp(&mut house.engine.lock().unwrap(), true);
        *house.devices.errors.lock().unwrap() = vec![away()];
        house.later(10, move |e, _| {
            if back_home {
                e.on_mode(HomeMode::Present, &ModeSource::Web, &at(t));
            }
        });
        house.later(20, |e, _| {
            online(e, true);
            lamp(e, true);
        });
        let jobs = house.begin(t, |e, step| {
            for f in e.on_mode(HomeMode::Absent, &ModeSource::Web, &at(t)) {
                e.submit(f, false, &at(t), step);
            }
        });
        house.finish(t, jobs).await;
        assert_eq!(house.sent().len(), sent);
        let (runs, _) = house.said();
        assert_eq!(runs[0].1.contains("changé de mode"), back_home, "{runs:?}");
    }
}

/// #39 ne change pas : après « Attendre », le mode du déclencheur n'est pas revu.
#[tokio::test]
async fn a_mode_rule_still_finishes_after_its_wait_whatever_the_mode() {
    let mut rule = passage_light();
    rule.trigger = Trigger::Mode {
        to: HomeMode::Absent,
    };
    let t = evening();
    let mut house = House::start(vec![rule], None, t);
    let jobs = house.begin(t, |e, step| {
        for f in e.on_mode(HomeMode::Absent, &ModeSource::Web, &at(t)) {
            e.submit(f, false, &at(t), step);
        }
    });
    house.finish(t, jobs).await;
    house
        .engine
        .lock()
        .unwrap()
        .on_mode(HomeMode::Present, &ModeSource::Web, &at(t));
    house.tick(t + 301.0).await;
    assert_eq!(house.sent(), [ON, OFF]);
}

/// Deux règles ratent le même appareil : seul le dernier ordre demandé est refait.
#[tokio::test(start_paused = true)]
async fn the_last_failed_order_wins_across_rules() {
    let t = evening();
    let mut on = daily(0, 0);
    on.id = 2;
    on.actions = vec![switch(OnOffCommand::On)];
    let rules = vec![daily(0, 0), on];
    let house = House::start(rules.clone(), None, t);
    lamp(&mut house.engine.lock().unwrap(), false);
    *house.devices.errors.lock().unwrap() = vec![away(), away()];
    house.later(20, |e, _| {
        online(e, true);
        lamp(e, false);
    });
    let mut tasks = Vec::new();
    for rule in rules {
        let firing = house
            .engine
            .lock()
            .unwrap()
            .try_fire(&rule, &at(t), String::new(), String::new())
            .unwrap();
        tasks.push(tokio::spawn(house.segment(Job::new(firing, false))));
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    for task in tasks {
        task.await.unwrap();
    }
    assert_eq!(house.sent(), [OFF, ON, ON]);
    let (runs, _) = house.said();
    assert_eq!(runs.iter().filter(|r| r.0).count(), 1, "{runs:?}");
}

/// L'appareil a été commandé ou changé pendant la panne : l'ordre raté n'est pas refait.
#[tokio::test(start_paused = true)]
async fn a_failed_order_never_undoes_what_someone_did_since() {
    type Act = fn(&mut Engine, &Devices);
    let cover = Action::SetCover {
        node_id: LAMP,
        command: CoverCommand::Close,
    };
    let off = || switch(OnOffCommand::Off);
    let manual: Act = |e, d| {
        d.orders.by_hand(LAMP, ON);
        lamp(e, true);
    };
    // Des ordres donnés à la main pendant la panne, ratés eux aussi : la prise est restée allumée.
    let tapped_off: Act = |e, d| {
        d.orders.by_hand(LAMP, OFF);
        lamp(e, true);
    };
    let tapped_on: Act = |e, d| {
        d.orders.by_hand(LAMP, ON);
        lamp(e, true);
    };
    let tapped_toggle: Act = |e, d| {
        d.orders.by_hand(LAMP, TOGGLE);
        lamp(e, true);
    };
    // Ou réussi : elle est déjà éteinte.
    let turned_off: Act = |e, d| {
        d.orders.by_hand(LAMP, OFF);
        lamp(e, false);
    };
    let tapped_close: Act = |e, d| {
        d.orders.by_hand(LAMP, Order::Cover(CoverCommand::Close));
        position(e, 80.0);
    };
    let tapped_open: Act = |e, d| {
        d.orders.by_hand(LAMP, Order::Cover(CoverCommand::Open));
        position(e, 80.0);
    };
    // (action, avant, au retour, ordres envoyés, réussie, notifiée)
    let cases: Vec<(&str, Action, Act, Act, usize, bool, bool)> = vec![
        (
            "même état",
            off(),
            |e, _| lamp(e, true),
            |e, _| lamp(e, true),
            2,
            true,
            false,
        ),
        ("app", off(), |e, _| lamp(e, true), manual, 1, false, false),
        (
            "même ordre raté dans l'app",
            off(),
            |e, _| lamp(e, true),
            tapped_off,
            2,
            true,
            false,
        ),
        (
            "ordre contraire raté dans l'app",
            off(),
            |e, _| lamp(e, true),
            tapped_on,
            1,
            false,
            false,
        ),
        (
            "inverser raté dans l'app",
            off(),
            |e, _| lamp(e, true),
            tapped_toggle,
            1,
            false,
            false,
        ),
        (
            "inverser deux fois",
            switch(OnOffCommand::Toggle),
            |e, _| lamp(e, true),
            tapped_toggle,
            1,
            false,
            false,
        ),
        (
            "même ordre réussi dans l'app",
            off(),
            |e, _| lamp(e, true),
            turned_off,
            1,
            true,
            false,
        ),
        (
            "volet, même ordre raté",
            cover.clone(),
            |e, _| position(e, 80.0),
            tapped_close,
            2,
            true,
            false,
        ),
        (
            "volet, ordre contraire raté",
            cover.clone(),
            |e, _| position(e, 80.0),
            tapped_open,
            1,
            false,
            false,
        ),
        (
            "éteinte au mur",
            off(),
            |e, _| lamp(e, true),
            |e, _| lamp(e, false),
            1,
            true,
            false,
        ),
        (
            "allumée au mur",
            off(),
            |e, _| lamp(e, false),
            |e, _| lamp(e, true),
            1,
            false,
            false,
        ),
        (
            "inverser, changée",
            switch(OnOffCommand::Toggle),
            |e, _| lamp(e, false),
            |e, _| lamp(e, true),
            1,
            false,
            false,
        ),
        (
            "volet immobile",
            cover.clone(),
            |e, _| position(e, 80.0),
            |e, _| position(e, 80.0),
            2,
            true,
            false,
        ),
        (
            "volet bougé",
            cover.clone(),
            |e, _| position(e, 80.0),
            |e, _| position(e, 40.0),
            1,
            false,
            true,
        ),
        (
            "volet fermé",
            cover.clone(),
            |e, _| position(e, 80.0),
            |e, _| position(e, 0.0),
            1,
            true,
            false,
        ),
        (
            "volet muet",
            cover.clone(),
            |e, _| position(e, 80.0),
            |_, _| {},
            1,
            false,
            true,
        ),
        (
            "volet inconnu",
            cover,
            |_, _| {},
            |e, _| position(e, 80.0),
            1,
            false,
            true,
        ),
    ];
    for (name, action, before, back, sent, ok, notified) in cases {
        let mut rule = daily(21, 30);
        rule.actions = vec![action];
        let due = paris_time(11, 2, 21, 30);
        let mut house = House::start(vec![rule], None, due - 60.0);
        online(&mut house.engine.lock().unwrap(), true);
        before(&mut house.engine.lock().unwrap(), &house.devices);
        online(&mut house.engine.lock().unwrap(), false);
        *house.devices.errors.lock().unwrap() = vec![away()];
        // En ligne d'abord, son état trois secondes après : il faut l'attendre.
        house.later(20, |e, _| online(e, true));
        house.later(25, back);
        house.tick(due).await;
        let (runs, notes) = house.said();
        assert_eq!(house.sent().len(), sent, "{name} : {runs:?}");
        assert_eq!(runs[0].0, ok, "{name} : {runs:?}");
        assert_eq!(!notes.is_empty(), notified, "{name} : {notes:?}");
    }
}

/// Un volet Somfy commandé à la main entre l'échec et le second essai : l'ordre contraire annule le
/// second essai, même refusé ; le même ordre non (Somfy a pu le refuser aussi, et le volet resterait
/// ouvert).
#[tokio::test]
async fn a_failed_somfy_order_is_dropped_only_after_a_different_one() {
    assert_eq!(somfy_orders_after(CoverCommand::Open).await, 1);
    assert_eq!(somfy_orders_after(CoverCommand::Close).await, 2);
}

/// Une règle ferme un volet, Somfy ne répond pas, quelqu'un tape `tapped` : les ordres de la règle.
async fn somfy_orders_after(tapped: CoverCommand) -> usize {
    let shutter = protocol::events::EXTENSION_ID_MIN + 77;
    let mut rule = daily(21, 30);
    rule.actions = vec![Action::SetCover {
        node_id: shutter,
        command: CoverCommand::Close,
    }];
    let firing = Engine::new(vec![rule.clone()])
        .try_fire(&rule, &Clock::local(), String::new(), String::new())
        .unwrap();
    let devices = Arc::<Devices>::default();
    let (tx, rx) = channel();
    let hand = devices.clone();
    let pump = std::thread::spawn(move || {
        let mut asked = 0;
        for event in rx.iter() {
            if let Event::CoverRequested { request, .. } = event {
                asked += 1;
                hand.orders.by_hand(shutter, Order::Cover(tapped));
                crate::cover_reply::answer(
                    crate::cover_reply::take(request),
                    Err(crate::cover_reply::Failure {
                        why: "Somfy ne répond pas".into(),
                        retry: true,
                    }),
                );
            }
        }
        asked
    });
    run_to_end(
        firing,
        devices,
        EventSink::new(tx),
        HashMap::new(),
        HashSet::new(),
        Watch::default(),
    )
    .await;
    pump.join().unwrap()
}

/// Pendant une action, une règle avec « Attendre » ne garde que le dernier déclenchement.
#[tokio::test]
async fn a_waiting_rule_keeps_only_the_last_queued_firing() {
    let mut toggle = passage_light();
    toggle.actions = vec![switch(OnOffCommand::Toggle)];
    for (mut rule, orders, reports) in [(passage_light(), 2, 4), (toggle, 5, 5)] {
        rule.cooldown_s = 0;
        let t = evening();
        let mut house = House::start(vec![rule.clone()], None, t);
        let mut jobs = Vec::new();
        for _ in 0..5 {
            jobs.extend(house.begin(t, |e, step| {
                let firing = e
                    .try_fire(&rule, &at(t), String::new(), String::new())
                    .unwrap();
                e.submit(firing, false, &at(t), step);
            }));
        }
        assert_eq!(jobs.len(), 1);
        house.finish(t, jobs).await;
        assert_eq!(house.sent().len(), orders);
        assert_eq!(house.said().0.len(), reports);
    }
}

/// Après un long arrêt : une seule notification, une ligne de journal par règle.
#[tokio::test]
async fn a_long_stop_gives_one_notification_for_all_the_rules() {
    let dir = Dir::new("groupe");
    let due = paris_time(11, 2, 21, 30);
    let mut rules: Vec<Rule> = (2..7)
        .map(|id| Rule {
            id,
            name: format!("Horaire {id}"),
            ..daily(21, 30)
        })
        .collect();
    rules.push(passage_light());
    let mut house = House::start(rules.clone(), Some(&dir.file()), due - 60.0);
    house.pass(due - 30.0).await;
    let mut house = House::start(rules, Some(&dir.file()), due + 7200.0);
    house.tick(due + 7200.0).await;
    let (runs, notes) = house.said();
    assert_eq!(runs.len(), 6, "{runs:?}");
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(notes[0].contains("« Entrée »"), "{notes:?}");
    assert!(notes[0].contains("« Horaire 4 » et 2 autres"), "{notes:?}");
    house.tick(due + 7205.0).await;
    assert_eq!(house.said(), (vec![], vec![]));
}

#[test]
fn an_old_unreadable_state_is_erased() {
    let dir = Dir::new("purge");
    let aside = dir.file().with_extension("json.illisible");
    std::fs::write(dir.file(), "abîmé").unwrap();
    saved::load(&dir.file());
    saved::load(&dir.file());
    assert!(aside.exists(), "récent : gardé");
    let old = std::time::SystemTime::now() - Duration::from_secs(31 * 86_400);
    std::fs::File::options()
        .append(true)
        .open(&aside)
        .unwrap()
        .set_modified(old)
        .unwrap();
    saved::load(&dir.file());
    assert!(!aside.exists());
}
