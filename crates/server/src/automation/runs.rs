//! Exécutions des règles : **une seule à la fois par règle**, et les attentes (« Attendre … »).
//!
//! Une exécution avance par étapes : [`super::run`] fait les actions jusqu'à la prochaine attente,
//! puis rend la main. L'attente n'est pas une tâche qui dort : c'est une échéance (heure réelle)
//! tenue ici, dans le moteur, et écrite sur disque ([`super::saved`]). Un redémarrage, une mise en
//! veille du Mac et une prolongation passent donc par le même chemin ([`Engine::due_runs`]).
//!
//! Un nouveau déclenchement :
//! - **pendant une attente** : la règle repart du début. Ses actions sont refaites (allumer une
//!   lampe déjà allumée ne change rien), sauf « Inverser », qui serait défaite : elle est sautée ;
//! - **pendant une attente, mais retenu** par l'anti-rafale ou une condition : aucune action n'est
//!   refaite, seule l'échéance recule ([`Engine::extend`]) ;
//! - **pendant une action** : il attend son tour. Un ordre en vol n'est jamais interrompu.

use std::collections::{BTreeSet, VecDeque};

use serde::{Deserialize, Serialize};

use super::*;

/// Une suite dont l'échéance est passée depuis plus longtemps (serveur arrêté, Mac en veille)
/// n'est pas faite : la maison a pu changer. Une notification le dit.
pub const LATE_MAX_S: f64 = 15.0 * 60.0;
/// Déclenchements d'une même règle qui attendent leur tour, au plus.
const QUEUE_MAX: usize = 5;

/// Une règle manquée ou inachevée, à dire dans une notification.
pub(super) struct Alert {
    /// Le titre et le message si elle est seule.
    pub title: &'static str,
    pub message: String,
    pub rule: String,
}
/// Noms cités au plus dans une notification qui en regroupe plusieurs.
const ALERT_NAMES: usize = 4;

/// Une exécution, où elle en est.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Job {
    pub firing: Firing,
    /// « Essayer la règle » (voir [`Watch`]).
    pub trial: bool,
    /// La prochaine action à faire.
    pub next: usize,
    /// Ce que dira le journal de la règle.
    pub ok: bool,
    pub lines: Vec<String>,
    /// Appareils que cette exécution a inversés (et pas encore remis comme avant).
    #[serde(default)]
    pub toggled: BTreeSet<u64>,
    /// Appareils déjà inversés par l'exécution que celle-ci remplace : à ne pas inverser de nouveau.
    #[serde(skip)]
    pub carried: BTreeSet<u64>,
}

impl Job {
    pub fn new(firing: Firing, trial: bool) -> Self {
        let lines = Some(firing.note.clone()).filter(|n| !n.is_empty());
        Self {
            firing,
            trial,
            next: 0,
            ok: true,
            lines: lines.into_iter().collect(),
            toggled: BTreeSet::new(),
            carried: BTreeSet::new(),
        }
    }

    /// Remplace `before`, qui attendait : ce qu'elle a inversé ne l'est pas une seconde fois. Une règle
    /// modifiée entre-temps repart à neuf.
    fn carry(&mut self, before: &Job) {
        if before.firing.rule == self.firing.rule {
            self.carried = before.toggled.clone();
        }
    }

    /// Le compte rendu de l'exécution, pour le journal des règles.
    pub fn report(&self, at: f64) -> Event {
        let detail = self.lines.join(" ; ");
        log::info!("règle « {} » : {detail}", self.firing.rule.name);
        Event::RuleRun {
            rule_id: self.firing.rule.id,
            name: self.firing.rule.name.clone(),
            at,
            ok: self.ok,
            detail,
        }
    }
}

/// Une exécution arrivée à « Attendre … ».
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Waiting {
    pub job: Job,
    pub seconds: u64,
    /// Quand faire la suite (s Unix).
    pub due: f64,
    /// L'échéance a reculé au moins une fois.
    #[serde(default)]
    pub extended: bool,
    /// La suite a commencé : après un redémarrage, on ne sait pas où elle s'est arrêtée.
    #[serde(default)]
    pub started: bool,
}

impl Waiting {
    /// Une exécution dont les actions commencent tout de suite.
    fn started(job: &Job, now: f64) -> Self {
        Self {
            job: job.clone(),
            seconds: 0,
            due: now,
            extended: false,
            started: true,
        }
    }
}

#[derive(Default)]
pub(super) struct Slot {
    /// Une tâche fait en ce moment des actions de cette règle.
    active: bool,
    /// Pendant que `active`, l'attente d'avant est gardée : si le serveur s'arrête là, elle vaut
    /// encore au redémarrage.
    pub(super) waiting: Option<Waiting>,
    queue: VecDeque<Job>,
}

/// Ce que la boucle du moteur doit faire, une fois l'état écrit sur disque.
#[derive(Default)]
pub(super) struct Step {
    pub launch: Vec<Job>,
    pub events: Vec<Event>,
}

pub(super) fn notice(title: &str, message: String, at: f64) -> Event {
    Event::Notification {
        title: title.to_string(),
        message,
        at,
        passage: None,
    }
}

impl Engine {
    /// Une règle vient de se déclencher.
    pub(super) fn submit(&mut self, firing: Firing, trial: bool, clock: &Clock, step: &mut Step) {
        let slot = self.runs.entry(firing.rule.id).or_default();
        let mut job = Job::new(firing, trial);
        if slot.active {
            // Avec « Attendre », chaque départ relance le même minuteur : seul le dernier compte. Sans,
            // chacun compte (une notification par passage, « Inverser »).
            let mut actions = job.firing.rule.actions.iter();
            if actions.any(|a| matches!(a, Action::Delay { .. })) {
                for mut older in slot.queue.drain(..) {
                    older
                        .lines
                        .push("remplacée par un déclenchement plus récent".into());
                    step.events.push(older.report(clock.now));
                }
            }
            if slot.queue.len() < QUEUE_MAX {
                slot.queue.push_back(job);
            } else {
                job.ok = false;
                job.lines.push(
                    "ignorée : la règle est encore occupée par ses exécutions d'avant".into(),
                );
                step.events.push(job.report(clock.now));
            }
            return;
        }
        slot.active = true;
        match &slot.waiting {
            Some(waiting) => {
                job.carry(&waiting.job);
                step.events.push(superseded(&waiting.job, clock.now));
            }
            // Si le serveur s'arrête pendant ces actions, le prochain démarrage le dira.
            None => slot.waiting = Some(Waiting::started(&job, clock.now)),
        }
        step.launch.push(job);
    }

    /// Un déclenchement retenu (anti-rafale, condition que la règle a elle-même changée…) pendant une
    /// attente : la suite se fera après **ce** passage-là.
    pub(super) fn extend(&mut self, rule: &Rule, clock: &Clock) {
        if self.still_wanted(rule, clock, false).is_err() {
            return;
        }
        let Some(slot) = self.runs.get_mut(&rule.id).filter(|s| !s.active) else {
            return;
        };
        if let Some(w) = &mut slot.waiting {
            w.due = clock.now + w.seconds as f64;
            w.extended = true;
            self.dirty = self.dirty.max(Dirty::Soon);
        }
    }

    /// Une étape est finie : l'exécution attend (`Some` : combien de secondes) ou est terminée.
    pub(super) fn segment_done(
        &mut self,
        rule_id: u64,
        outcome: Option<(Job, u64)>,
        clock: &Clock,
        step: &mut Step,
    ) {
        let next = self.next_in_line(rule_id, clock, step);
        let slot = self.runs.entry(rule_id).or_default();
        slot.active = next.is_some();
        self.dirty = Dirty::Now;
        slot.waiting = outcome.map(|(job, seconds)| Waiting {
            job,
            seconds,
            due: clock.now + seconds as f64,
            extended: false,
            started: false,
        });
        if let Some(mut job) = next {
            match &slot.waiting {
                Some(waiting) => {
                    job.carry(&waiting.job);
                    step.events.push(superseded(&waiting.job, clock.now));
                }
                None => slot.waiting = Some(Waiting::started(&job, clock.now)),
            }
            step.launch.push(job);
        }
    }

    /// Le prochain déclenchement qui attendait son tour, s'il est toujours voulu.
    fn next_in_line(&mut self, rule_id: u64, clock: &Clock, step: &mut Step) -> Option<Job> {
        loop {
            let mut job = self.runs.get_mut(&rule_id)?.queue.pop_front()?;
            match self.still_wanted(&job.firing.rule, clock, job.trial) {
                Ok(()) => return Some(job),
                Err(why) => {
                    job.lines.push(format!("arrêtée : {why}"));
                    step.events.push(job.report(clock.now));
                }
            }
        }
    }

    /// Un nouveau déclenchement de cette règle attend son tour : inutile d'insister.
    pub(super) fn is_superseded(&self, rule_id: u64) -> bool {
        self.runs.get(&rule_id).is_some_and(|s| !s.queue.is_empty())
    }

    /// Les attentes arrivées à échéance : relit la règle, puis fait la suite, l'arrête ou l'abandonne.
    pub(super) fn due_runs(&mut self, clock: &Clock, step: &mut Step) {
        let ids: Vec<u64> = self.runs.keys().copied().collect();
        for id in ids {
            let Some(slot) = self.runs.get_mut(&id).filter(|s| !s.active) else {
                continue;
            };
            let Some(w) = &mut slot.waiting else { continue };
            // L'horloge du Mac a reculé : jamais plus long que l'attente demandée.
            w.due = w.due.min(clock.now + w.seconds as f64);
            if clock.now < w.due && !w.started {
                continue;
            }
            self.dirty = Dirty::Now;
            let late = clock.now - w.due;
            // Écrite « commencée » par le démarrage d'avant : on ne sait pas ce qui a été fait.
            let interrupted = w.started;
            let mut job = w.job.clone();
            if w.seconds > 0 {
                job.lines.push(format!(
                    "attente {} s{}",
                    w.seconds,
                    if w.extended { " (prolongée)" } else { "" }
                ));
            }
            let wanted = self.still_wanted(&job.firing.rule, clock, job.trial);
            let slot = self.runs.entry(id).or_default();
            match wanted {
                Err(why) => {
                    job.lines.push(format!("arrêtée : {why}"));
                    step.events.push(job.report(clock.now));
                    slot.waiting = None;
                }
                Ok(()) if interrupted => {
                    slot.waiting = None;
                    self.abandon(
                        job,
                        "Ostal Server s'est arrêté pendant ses dernières actions",
                        clock,
                        &mut step.events,
                    );
                }
                Ok(()) if late > LATE_MAX_S => {
                    slot.waiting = None;
                    self.abandon(
                        job,
                        &format!(
                            "le Mac ou Ostal Server était arrêté, et l'heure est passée depuis {} min",
                            (late / 60.0).round()
                        ),
                        clock,
                        &mut step.events,
                    );
                }
                Ok(()) => {
                    slot.active = true;
                    if let Some(w) = &mut slot.waiting {
                        w.started = true;
                    }
                    step.launch.push(job);
                }
            }
        }
    }

    /// La suite d'une règle ne sera pas faite : le journal et une notification le disent.
    pub(super) fn abandon(
        &mut self,
        mut job: Job,
        why: &str,
        clock: &Clock,
        events: &mut Vec<Event>,
    ) {
        job.ok = false;
        job.lines.push(format!("suite abandonnée : {why}"));
        events.push(job.report(clock.now));
        let left = self.left_to_do(&job);
        // Rien à faire sur un appareil : le journal suffit.
        if left.is_empty() {
            return;
        }
        self.alerts.push(Alert {
            title: "Règle non terminée",
            message: format!(
                "Règle « {} » : {why}. À vérifier : {}.",
                job.firing.rule.name,
                left.join(", ")
            ),
            rule: job.firing.rule.name,
        });
    }

    /// À chaque battement : les horaires manqués vont au journal, une ligne par règle, et **une seule**
    /// notification dit ce qui n'a pas été fait pendant un arrêt.
    pub(super) fn flush_alerts(&mut self, clock: &Clock, step: &mut Step) {
        step.events.append(&mut self.missed);
        let mut alerts = std::mem::take(&mut self.alerts);
        let (title, message) = match alerts.len() {
            0 => return,
            1 => {
                let alert = alerts.remove(0);
                (alert.title, alert.message)
            }
            n => {
                let mut names: Vec<String> = alerts
                    .iter()
                    .take(ALERT_NAMES)
                    .map(|a| format!("« {} »", a.rule))
                    .collect();
                match n.saturating_sub(ALERT_NAMES) {
                    0 => {}
                    1 => names.push("et 1 autre".into()),
                    more => names.push(format!("et {more} autres")),
                }
                (
                    "Règles non exécutées",
                    format!(
                        "Le Mac ou Ostal Server était arrêté. Règles manquées ou inachevées : {}. Le \
                         journal des règles dit lesquelles et pourquoi.",
                        names.join(", ").replace(", et ", " et ")
                    ),
                )
            }
        };
        step.events.push(notice(title, message, clock.now));
    }

    /// Ce que la règle devait encore faire dans la maison.
    fn left_to_do(&self, job: &Job) -> Vec<String> {
        job.firing
            .rule
            .actions
            .iter()
            .skip(job.next)
            .filter_map(|a| match a {
                Action::SetOnOff { node_id, command } => Some(format!(
                    "{} : {}",
                    self.device_name(*node_id),
                    command.label().to_lowercase()
                )),
                Action::SetCover { node_id, command } => Some(format!(
                    "{} : {}",
                    self.device_name(*node_id),
                    command.label().to_lowercase()
                )),
                Action::SetMode { mode } => Some(format!("mode : {}", mode.label())),
                _ => None,
            })
            .collect()
    }

    /// La plus proche échéance d'une attente.
    pub(super) fn next_due(&self) -> Option<f64> {
        self.runs
            .values()
            .filter(|s| !s.active)
            .filter_map(|s| s.waiting.as_ref())
            .map(|w| w.due)
            .min_by(f64::total_cmp)
    }
}

fn superseded(job: &Job, at: f64) -> Event {
    let mut job = job.clone();
    job.lines
        .push("relancée pendant l'attente : le minuteur repart de zéro".into());
    job.report(at)
}
