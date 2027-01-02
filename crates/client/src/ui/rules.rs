//! Onglet « Automatisations » : liste des règles, éditeur « Quand / Si / Alors », journal.

use std::collections::{BTreeMap, VecDeque};
use std::time::Instant;

use eframe::egui::{self, RichText};

use super::plan::{glyph, icon_of};
use super::sync::{Failure, Incoming, SyncState};
use super::theme;
use super::{ago, Device};
use protocol::automation::{
    is_webhook_url, Action, Condition, CoverCommand, OnOffCommand, Rule, RuleSet, Trigger,
};
use protocol::events::{now_unix, MeasureKind};
use protocol::mode::HomeMode;
use protocol::wire::RuleRunView;

const DAYS: [&str; 7] = ["L", "M", "M", "J", "V", "S", "D"];
const MEASURES: [MeasureKind; 5] = [
    MeasureKind::Temperature,
    MeasureKind::Humidity,
    MeasureKind::Power,
    MeasureKind::Battery,
    MeasureKind::Position,
];

pub enum RulesAction {
    None,
    Test(u64),
}

pub struct RulesView {
    /// Les caméras (identifiant, nom), pour le déclencheur « détection » : recopiées par la
    /// fenêtre avant chaque affichage.
    pub cameras: Vec<(u64, String)>,
    /// Les comptes qui ont donné leur accord à la reconnaissance des visages (identifiant, nom),
    /// pour le filtre « de … » du déclencheur « détection » : recopiés par la fenêtre.
    pub people: Vec<(String, String)>,
    /// Compte membre : les règles se lisent sans se modifier.
    pub locked: bool,
    set: RuleSet,
    selected: Option<u64>,
    confirm_delete: bool,
    /// L'historique des exécutions est ouvert (depuis la barre d'état).
    history_open: bool,
    /// Rectangle du premier interrupteur de la liste (tests : où cliquer).
    #[cfg(test)]
    first_switch: egui::Rect,
    /// Suivi de la synchronisation avec le serveur (dernière modification gagnante).
    sync: SyncState<RuleSet>,
}

/// Ce qui empêche d'envoyer ces règles : le serveur refuse (400) une action « Appeler une adresse web »
/// dont l'adresse n'est pas une adresse http(s) sans espace. Tant qu'elle est vide ou à moitié
/// saisie, l'ensemble reste un brouillon visible, et rien ne part (ni ne revient en arrière).
///
/// Une règle **désactivée** peut garder une adresse incomplète (le serveur l'accepte, c'est ce que
/// l'import d'une sauvegarde de la v0.2.1 produit) : elle ne bloque pas l'envoi des autres.
///
/// `stored` : les règles du serveur. Une règle qui ne partirait jamais mais qu'il garde déjà ne bloque pas
/// l'envoi des autres.
fn rules_problem(set: &RuleSet, stored: Option<&RuleSet>) -> Option<String> {
    // Un élément d'une version plus récente du serveur (`Unknown`) n'est jamais envoyé : ce
    // serveur le refuserait. Vaut pour toute règle, activée ou non.
    if let Some(why) = set.rules.iter().find_map(unknown_part_problem) {
        return Some(why);
    }
    // Un visage reconnu n'est pas une clé : le serveur refuse ces actions, on le dit avant d'envoyer
    // (les lumières, que le client ne distingue pas ici, sont jugées par le serveur).
    if let Some(why) = set.rules.iter().filter(|r| r.is_face_restricted()).find_map(|rule| {
        rule.actions.iter().find_map(|a| {
            protocol::automation::face_rule_refusal(a, &|_| true).map(|why| {
                format!(
                    "la règle « {} » est déclenchée par un visage reconnu : elle ne peut pas {why}. Un visage n'est pas une clé : seules les notifications, les lumières et la fermeture d'un volet sont permises",
                    rule.name
                )
            })
        })
    }) {
        return Some(why);
    }
    if let Some((rule, why)) = set.impossible_rule(stored) {
        return Some(format!(
            "la règle « {} » ne partirait jamais : {why}",
            rule.name
        ));
    }
    set.rules
        .iter()
        .filter(|rule| rule.enabled)
        .find_map(|rule| {
            rule.actions.iter().find_map(|action| match action {
                Action::Webhook { url, .. } if !is_webhook_url(url) => Some(format!(
                    "l'action « Appeler une adresse web » de la règle « {} » n'a pas d'adresse valable \
                 (http:// ou https://, sans espace)",
                    rule.name
                )),
                // Le serveur refuse ce couple (anti-boucle) : on le dit avant d'envoyer.
                Action::SetMode { .. }
                    if matches!(rule.trigger, Trigger::Mode { .. })
                        && rule.cooldown_s < protocol::automation::MIN_MODE_COOLDOWN_S =>
                {
                    Some(format!(
                        "la règle « {} » change le mode quand le mode change : son délai entre deux exécutions doit être d'au moins {} s",
                        rule.name,
                        protocol::automation::MIN_MODE_COOLDOWN_S
                    ))
                }
                _ => None,
            })
        })
}

/// Pourquoi certaines actions sont grisées quand le déclencheur est un visage reconnu.
const FACE_RULE_NOTE: &str = "Un visage reconnu n'ouvre rien et ne change pas le mode (une photo suffirait à le tromper) : seules les notifications, les lumières et la fermeture d'un volet sont permises.";

/// La règle contient un déclencheur, une condition ou une action `Unknown` : on dit lequel.
fn unknown_part_problem(rule: &Rule) -> Option<String> {
    let (what, other) = if matches!(rule.trigger, Trigger::Unknown) {
        ("un déclencheur", "choisissez-en un autre")
    } else if rule
        .conditions
        .iter()
        .any(|c| matches!(c, Condition::Unknown))
    {
        ("une condition", "choisissez-en une autre")
    } else if rule.actions.iter().any(|a| matches!(a, Action::Unknown)) {
        ("une action", "choisissez-en une autre")
    } else {
        return None;
    };
    Some(format!(
        "la règle « {} » a {what} d'une version plus récente du serveur : {other}",
        rule.name
    ))
}

/// Quel genre d'appareil un sélecteur doit proposer.
#[derive(Clone, Copy)]
enum Need {
    Contact,
    Switch,
    Cover,
    Measure(MeasureKind),
    Any,
}

fn measure_label(m: MeasureKind) -> &'static str {
    match m {
        MeasureKind::Temperature => "température (°C)",
        MeasureKind::Humidity => "humidité (%)",
        MeasureKind::Power => "puissance (W)",
        MeasureKind::Energy => "énergie (kWh)",
        MeasureKind::Battery => "pile (%)",
        MeasureKind::Position => "ouverture du volet (%)",
    }
}

fn suits(d: &Device, need: Need) -> bool {
    let c = d.info.caps;
    match need {
        Need::Contact => c.contact,
        Need::Switch => c.on_off,
        Need::Cover => c.cover,
        Need::Measure(MeasureKind::Temperature) => c.temperature,
        Need::Measure(MeasureKind::Humidity) => c.humidity,
        Need::Measure(MeasureKind::Power) => c.power,
        Need::Measure(MeasureKind::Energy) => c.energy,
        Need::Measure(MeasureKind::Battery) => c.battery,
        Need::Measure(MeasureKind::Position) => c.cover_position,
        Need::Any => true,
    }
}

fn device_label(devices: &BTreeMap<u64, Device>, id: u64) -> String {
    devices
        .get(&id)
        .map(|d| format!("{} {}", glyph(icon_of(d)), d.info.name))
        .unwrap_or_else(|| {
            if id == 0 {
                "— choisir —".into()
            } else {
                format!("Appareil inconnu ({id:016X})")
            }
        })
}

/// Sélecteur d'appareil filtré par capacité. Retourne `true` si la valeur a changé.
fn device_picker(
    ui: &mut egui::Ui,
    salt: impl std::hash::Hash + std::fmt::Debug,
    id: &mut u64,
    need: Need,
    devices: &BTreeMap<u64, Device>,
) -> bool {
    let mut changed = false;
    egui::ComboBox::from_id_salt(salt)
        .selected_text(device_label(devices, *id))
        .width(220.0)
        .show_ui(ui, |ui| {
            for (node_id, d) in devices.iter().filter(|(_, d)| suits(d, need)) {
                changed |= ui
                    .selectable_value(
                        id,
                        *node_id,
                        format!("{} {}", glyph(icon_of(d)), d.info.name),
                    )
                    .changed();
            }
        });
    changed
}

fn first_device(devices: &BTreeMap<u64, Device>, need: Need) -> u64 {
    devices
        .iter()
        .find(|(_, d)| suits(d, need))
        .map_or(0, |(id, _)| *id)
}

fn measure_picker(
    ui: &mut egui::Ui,
    salt: impl std::hash::Hash + std::fmt::Debug,
    m: &mut MeasureKind,
) -> bool {
    let mut changed = false;
    egui::ComboBox::from_id_salt(salt)
        .selected_text(measure_label(*m))
        .show_ui(ui, |ui| {
            for k in MEASURES {
                changed |= ui.selectable_value(m, k, measure_label(k)).changed();
            }
        });
    changed
}

fn above_picker(
    ui: &mut egui::Ui,
    salt: impl std::hash::Hash + std::fmt::Debug,
    above: &mut bool,
) -> bool {
    let mut changed = false;
    egui::ComboBox::from_id_salt(salt)
        .selected_text(if *above { "dépasse" } else { "descend sous" })
        .show_ui(ui, |ui| {
            changed |= ui.selectable_value(above, true, "dépasse").changed();
            changed |= ui.selectable_value(above, false, "descend sous").changed();
        });
    changed
}

fn bool_picker(
    ui: &mut egui::Ui,
    salt: impl std::hash::Hash + std::fmt::Debug,
    v: &mut bool,
    yes: &str,
    no: &str,
) -> bool {
    let mut changed = false;
    egui::ComboBox::from_id_salt(salt)
        .selected_text(if *v { yes } else { no })
        .show_ui(ui, |ui| {
            changed |= ui.selectable_value(v, true, yes).changed();
            changed |= ui.selectable_value(v, false, no).changed();
        });
    changed
}

/// « 22:00 », « 7:05 » : une heure et des minutes valides, sinon `None`.
pub fn parse_hhmm(text: &str) -> Option<(u8, u8)> {
    let (h, m) = text.trim().split_once(':')?;
    let digits = |t: &str| (1..=2).contains(&t.len()) && t.bytes().all(|b| b.is_ascii_digit());
    if !digits(h) || !digits(m) {
        return None;
    }
    let (h, m): (u8, u8) = (h.parse().ok()?, m.parse().ok()?);
    (h < 24 && m < 60).then_some((h, m))
}

/// Un seul champ « hh:mm ». Tant qu'on écrit, le texte est gardé tel quel ; une valeur invalide
/// est entourée en rouge et ne change rien à la règle ; en quittant le champ, le texte reprend
/// la valeur de la règle.
fn hhmm(
    ui: &mut egui::Ui,
    salt: impl std::hash::Hash + std::fmt::Debug,
    h: &mut u8,
    m: &mut u8,
) -> bool {
    let id = ui.make_persistent_id(salt);
    let editing = ui.memory(|mem| mem.has_focus(id));
    let mut text: String = if editing {
        ui.data_mut(|d| d.get_temp(id))
            .unwrap_or_else(|| format!("{h:02}:{m:02}"))
    } else {
        format!("{h:02}:{m:02}")
    };
    let response = ui.add(
        egui::TextEdit::singleline(&mut text)
            .id(id)
            .hint_text("hh:mm")
            .desired_width(52.0),
    );
    let parsed = parse_hhmm(&text);
    let mut changed = false;
    match parsed {
        Some((nh, nm)) => {
            if (nh, nm) != (*h, *m) {
                *h = nh;
                *m = nm;
                changed = true;
            }
        }
        None => {
            ui.painter().rect_stroke(
                response.rect,
                theme::tokens().radius.sm,
                egui::Stroke::new(1.5, theme::palette(ui).error),
                egui::StrokeKind::Outside,
            );
            response.on_hover_text("Heure invalide : écrivez hh:mm, par exemple 22:00.");
        }
    }
    ui.data_mut(|d| d.insert_temp(id, text));
    changed
}

/// Coche ou décoche un mode d'une condition. Le dernier mode coché ne se décoche pas (une
/// condition sans mode ne serait jamais vraie, et le serveur la refuse) ; l'ordre reste celui de
/// `HomeMode::ALL`.
fn toggle_mode(modes: &mut Vec<HomeMode>, mode: HomeMode, on: bool) {
    if on {
        if !modes.contains(&mode) {
            modes.push(mode);
        }
    } else if modes.len() > 1 {
        modes.retain(|m| *m != mode);
    }
    modes.sort();
}

fn trigger_kind(t: &Trigger) -> usize {
    match t {
        Trigger::Contact { .. } => 0,
        Trigger::Threshold { .. } => 1,
        Trigger::Switch { .. } => 2,
        Trigger::Unreachable { .. } => 3,
        Trigger::Time { .. } => 4,
        Trigger::Mode { .. } => 5,
        Trigger::Detection { .. } => 6,
        Trigger::Unknown => UNKNOWN_TRIGGER_KIND,
    }
}

/// Les déclencheurs qu'on peut choisir. `Trigger::Unknown` (indice `UNKNOWN_TRIGGER_KIND` de
/// `trigger_kind`) n'en fait jamais partie : il ne vient que d'un serveur plus récent.
const TRIGGER_KINDS: [&str; 7] = [
    "Une porte / fenêtre change",
    "Une mesure franchit un seuil",
    "Une prise / lampe change",
    "Un appareil ne répond plus",
    "À une heure donnée",
    "Le mode de la maison change",
    "Une caméra détecte quelqu'un ou quelque chose",
];

/// Indice de `Trigger::Unknown` pour `trigger_kind` : hors de `TRIGGER_KINDS`.
const UNKNOWN_TRIGGER_KIND: usize = TRIGGER_KINDS.len();
const UNKNOWN_TRIGGER_LABEL: &str = "Inconnu (version plus récente du serveur)";

fn trigger_kind_label(kind: usize) -> &'static str {
    TRIGGER_KINDS
        .get(kind)
        .copied()
        .unwrap_or(UNKNOWN_TRIGGER_LABEL)
}

fn default_trigger(kind: usize, devices: &BTreeMap<u64, Device>) -> Trigger {
    match kind {
        0 => Trigger::Contact {
            node_id: first_device(devices, Need::Contact),
            open: true,
        },
        1 => Trigger::Threshold {
            node_id: first_device(devices, Need::Measure(MeasureKind::Temperature)),
            measure: MeasureKind::Temperature,
            above: true,
            value: 26.0,
            for_s: 0,
        },
        2 => Trigger::Switch {
            node_id: first_device(devices, Need::Switch),
            on: true,
        },
        3 => Trigger::Unreachable {
            node_id: first_device(devices, Need::Any),
            for_s: 3600,
        },
        5 => Trigger::Mode {
            to: HomeMode::Absent,
        },
        6 => Trigger::Detection {
            camera_id: None,
            classes: vec![protocol::wire::DetectedClass::Personne],
            faces: None,
        },
        _ => Trigger::Time {
            hour: 7,
            minute: 0,
            days: [true; 7],
        },
    }
}

/// « Absent », « Absent ou Vacances », « Absent, Nuit ou Vacances ».
fn modes_text(modes: &[HomeMode]) -> String {
    let labels: Vec<&str> = modes.iter().map(|m| m.label()).collect();
    match labels.split_last() {
        None => "?".to_string(),
        Some((last, [])) => (*last).to_string(),
        Some((last, rest)) => format!("{} ou {last}", rest.join(", ")),
    }
}

/// Les classes suivies, en clair : « personne ou chat », « quelque chose » si aucune.
fn classes_text(classes: &[protocol::wire::DetectedClass]) -> String {
    let words: Vec<&str> = classes.iter().map(|c| c.lower()).collect();
    match words.split_last() {
        None => "quelque chose".to_string(),
        Some((last, [])) => (*last).to_string(),
        Some((last, rest)) => format!("{} ou {last}", rest.join(", ")),
    }
}

/// Résumé d'une ligne d'une règle, pour la liste.
#[cfg(test)]
fn summary(rule: &Rule, devices: &BTreeMap<u64, Device>) -> String {
    summary_with(rule, devices, &[])
}

fn summary_with(rule: &Rule, devices: &BTreeMap<u64, Device>, cameras: &[(u64, String)]) -> String {
    let name = |id: u64| {
        devices
            .get(&id)
            .map_or_else(|| "?".to_string(), |d| d.info.name.clone())
    };
    let when = match &rule.trigger {
        Trigger::Unknown => "un déclencheur inconnu".to_string(),
        Trigger::Contact { node_id, open } => format!(
            "{} {}",
            name(*node_id),
            if *open { "s'ouvre" } else { "se ferme" }
        ),
        Trigger::Threshold {
            node_id,
            measure,
            above,
            value,
            for_s,
        } => {
            let dur = if *for_s > 0 {
                format!(" pendant {} min", for_s / 60)
            } else {
                String::new()
            };
            format!(
                "{} : {} {} {value}{dur}",
                name(*node_id),
                measure_label(*measure),
                if *above { ">" } else { "<" }
            )
        }
        Trigger::Switch { node_id, on } => format!(
            "{} {}",
            name(*node_id),
            if *on { "s'allume" } else { "s'éteint" }
        ),
        Trigger::Unreachable { node_id, for_s } => {
            format!(
                "{} ne répond plus depuis {} min",
                name(*node_id),
                for_s / 60
            )
        }
        Trigger::Time { hour, minute, .. } => format!("à {hour:02}:{minute:02}"),
        Trigger::Mode { to } => format!("le mode devient {}", to.label()),
        Trigger::Detection {
            camera_id,
            classes,
            faces,
        } => {
            let camera = match camera_id {
                None => "une caméra".to_string(),
                Some(id) => cameras
                    .iter()
                    .find(|(c, _)| c == id)
                    .map_or_else(|| "?".to_string(), |(_, n)| n.clone()),
            };
            let who = match faces {
                None => String::new(),
                Some(f) => format!(" ({})", ostal_client::faces::face_filter_text(f, &|_| None)),
            };
            format!("{camera} détecte {}{who}", classes_text(classes))
        }
    };
    let then: Vec<String> = rule
        .actions
        .iter()
        .map(|a| match a {
            Action::Unknown => "une action inconnue".to_string(),
            Action::Notify { .. } => "envoyer une notification".to_string(),
            Action::SetOnOff { node_id, command } => {
                format!("{} {}", command.label().to_lowercase(), name(*node_id))
            }
            Action::SetCover { node_id, command } => {
                format!("{} {}", command.label().to_lowercase(), name(*node_id))
            }
            Action::Webhook { .. } => "appeler une adresse web".to_string(),
            Action::Delay { seconds } => format!("attendre {seconds} s"),
            Action::SetMode { mode } => format!("passer en mode {}", mode.label()),
        })
        .collect();
    let conditions: Vec<String> = rule
        .conditions
        .iter()
        .map(|c| match c {
            Condition::Unknown => "une condition inconnue".to_string(),
            Condition::TimeBetween { from, to } => format!(
                "il est entre {:02}:{:02} et {:02}:{:02}",
                from.0, from.1, to.0, to.1
            ),
            Condition::Contact { node_id, open } => format!(
                "{} est {}",
                name(*node_id),
                super::devices::open_label(*open).to_lowercase()
            ),
            Condition::Switch { node_id, on } => format!(
                "{} est {}",
                name(*node_id),
                if *on { "allumée" } else { "éteinte" }
            ),
            Condition::Threshold {
                node_id,
                measure,
                above,
                value,
            } => format!(
                "{} : {} {} {value}",
                name(*node_id),
                measure_label(*measure),
                if *above { ">" } else { "<" }
            ),
            Condition::Mode { is } => format!("le mode est {}", modes_text(is)),
        })
        .collect();
    // Une phrase : « Quand Porte s'ouvre, seulement si il est entre 22:00 et 07:00, allumer
    // Lampe. » ; une règle à heure fixe commence par l'heure : « À 23:00, éteindre Prise. »
    let lead = match &rule.trigger {
        Trigger::Time { .. } => when.replace("à ", "À "),
        _ => format!("Quand {when}"),
    };
    let only = if conditions.is_empty() {
        String::new()
    } else {
        format!(", seulement si {}", conditions.join(" et "))
    };
    format!(
        "{lead}{only}, {}.",
        if then.is_empty() {
            "ne rien faire".into()
        } else {
            then.join(", ")
        }
    )
}

impl RulesView {
    /// Aucune règle : les vraies viennent du serveur (état complet à la connexion).
    pub fn new() -> Self {
        Self {
            cameras: Vec::new(),
            people: Vec::new(),
            locked: false,
            set: RuleSet::default(),
            selected: None,
            confirm_delete: false,
            history_open: false,
            #[cfg(test)]
            first_switch: egui::Rect::NOTHING,
            sync: SyncState::with_check(rules_problem),
        }
    }

    /// Simule « + Nouvelle règle » puis une action « Appeler une adresse web » (tests).
    #[cfg(test)]
    pub fn add_webhook_rule(&mut self, url: &str) {
        let id = self.set.next_id();
        let mut rule = Rule::new(id);
        rule.actions.push(Action::Webhook {
            url: url.into(),
            body: String::new(),
        });
        self.set.rules.push(rule);
        self.sync.mark_changed(Instant::now());
    }

    /// Simule la saisie de l'adresse du webhook de la dernière règle (tests).
    #[cfg(test)]
    pub fn set_webhook_url(&mut self, url: &str) {
        if let Some(Action::Webhook { url: u, .. }) =
            self.set.rules.last_mut().and_then(|r| r.actions.last_mut())
        {
            *u = url.into();
        }
        self.sync.mark_changed(Instant::now());
    }

    #[cfg(test)]
    pub fn rule_count(&self) -> usize {
        self.set.rules.len()
    }

    /// Une modification locale n'est pas encore arrivée au serveur.
    pub fn editing(&self) -> bool {
        self.sync.editing()
    }

    /// Déconnexion : les règles affichées ne sont plus celles du serveur, on les oublie.
    pub fn reset(&mut self) {
        *self = Self::new();
    }

    /// Règles reçues du serveur (état complet ou `rules_changed`). Une édition en cours n'est
    /// jamais écrasée : voir `SyncState`.
    pub fn on_server(&mut self, incoming: RuleSet) {
        if self.sync.on_server(incoming, &mut self.set) == Incoming::Adopted {
            self.fix_selection();
        }
    }

    fn fix_selection(&mut self) {
        self.confirm_delete = false;
        if !self
            .selected
            .is_some_and(|id| self.set.rules.iter().any(|r| r.id == id))
        {
            self.selected = self.set.rules.first().map(|r| r.id);
        }
    }

    /// Modification à envoyer maintenant, s'il y en a une. `holding` : le pointeur est
    /// enfoncé (glisser en cours), on n'envoie rien avant le relâchement.
    pub fn poll_save(&self, now: Instant, holding: bool) -> Option<RuleSet> {
        self.sync.due(now, holding, &self.set)
    }

    /// Modification à envoyer sans attendre le délai de calme (fermeture de la fenêtre).
    pub fn poll_save_now(&self) -> Option<RuleSet> {
        self.sync.due_now(&self.set)
    }

    pub fn sent(&mut self, request_id: u64, content: RuleSet) {
        self.sync.sent(request_id, content);
    }

    pub fn saved(&mut self, request_id: u64, stored: Option<RuleSet>) {
        self.sync.on_saved(request_id, stored, &mut self.set);
    }

    /// Envoi échoué. `true` si c'était un envoi des règles. Selon la panne, le brouillon reste
    /// (refus du contenu, panne passagère) ou les règles reviennent à la version du serveur.
    pub fn failed(&mut self, request_id: u64, failure: Failure, now: Instant) -> bool {
        let was_ours = self.sync.on_failed(request_id, failure, now, &mut self.set);
        if was_ours {
            self.fix_selection();
        }
        was_ours
    }

    /// La liaison est coupée : un brouillon est gardé pour la reprise, sinon tout est oublié.
    pub fn suspend(&mut self, now: Instant) {
        if !self.sync.suspend(now) {
            self.reset();
        }
    }

    /// Un envoi est à faire ou en vol (réveil de l'interface).
    pub fn needs_tick(&self) -> bool {
        self.sync.needs_tick(&self.set)
    }

    /// Ce qu'il faut dire de règles qui ne sont pas (encore) parties.
    pub fn notice(&self) -> Option<String> {
        self.sync.notice(&self.set)
    }

    /// Pourquoi les règles affichées ne peuvent pas être enregistrées telles quelles.
    pub fn blocked(&self) -> Option<String> {
        self.sync.blocked(&self.set)
    }

    /// Enregistrer sans attendre le délai de calme (avant de tester une règle).
    pub fn save_asap(&mut self, now: Instant) {
        self.sync.save_asap(now);
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        devices: &BTreeMap<u64, Device>,
        runs: &VecDeque<RuleRunView>,
    ) -> RulesAction {
        let mut action = RulesAction::None;
        let mut changed = false;
        let mut retry: Option<u64> = None;

        ui.horizontal(|ui| {
            if !self.locked && ui.button("+ Nouvelle règle").clicked() {
                let id = self.set.next_id();
                self.set.rules.push(Rule::new(id));
                self.selected = Some(id);
                changed = true;
            }
            // Une ligne discrète, au lieu d'un paragraphe sous le titre.
            ui.label(
                RichText::new(if self.locked {
                    "Vous voyez les règles. Seul un administrateur de la maison peut les modifier."
                } else {
                    "Les règles s'exécutent sur le serveur, tant qu'il tourne."
                })
                .small()
                .color(theme::palette(ui).text_secondary),
            );
        });
        self.remote_banner(ui);
        self.draft_banner(ui);
        ui.separator();

        // Barre d'état : la dernière exécution et un bouton qui ouvre l'historique.
        let history_open = &mut self.history_open;
        egui::Panel::bottom("rules_status")
            .resizable(false)
            .show(ui, |ui| {
                let p = theme::palette(ui);
                ui.horizontal(|ui| {
                    let now = now_unix();
                    match runs.back() {
                        Some(r) => {
                            let color = if r.ok { p.ok } else { p.error };
                            ui.colored_label(color, "●");
                            ui.label(
                                RichText::new(format!(
                                    "Dernière exécution : {} ({})",
                                    r.name,
                                    ago(now - r.at)
                                ))
                                .small()
                                .color(p.text_secondary),
                            );
                        }
                        None => {
                            ui.label(
                                RichText::new("Aucune exécution depuis le démarrage du serveur.")
                                    .small()
                                    .color(p.text_secondary),
                            );
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let text = if *history_open {
                            "Historique ▾"
                        } else {
                            "Historique ▸"
                        };
                        if ui.small_button(text).clicked() {
                            *history_open = !*history_open;
                        }
                    });
                });
                if *history_open {
                    egui::ScrollArea::vertical()
                        .max_height(160.0)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            let now = now_unix();
                            if runs.is_empty() {
                                ui.small("Aucune exécution depuis le démarrage du serveur.");
                            }
                            for r in runs.iter().rev() {
                                let color = if r.ok { p.ok } else { p.error };
                                ui.horizontal_wrapped(|ui| {
                                    ui.colored_label(color, if r.ok { "✔" } else { "✖" });
                                    ui.small(format!(
                                        "{} — {} ({})",
                                        r.name,
                                        r.detail,
                                        ago(now - r.at)
                                    ));
                                });
                            }
                        });
                }
            });

        egui::Panel::left("rules_list")
            .resizable(false)
            .exact_size(420.0)
            .frame(egui::Frame::new().inner_margin(egui::Margin {
                left: 0,
                right: 12,
                top: 0,
                bottom: 0,
            }))
            .show_separator_line(false)
            .show(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 10.0;
                    if self.set.rules.is_empty() {
                        ui.label("Aucune règle. Cliquez sur « + Nouvelle règle ».");
                    }
                    for (row, rule) in self.set.rules.iter_mut().enumerate() {
                        let _ = row; // (utilisé seulement par les tests)
                        let selected = self.selected == Some(rule.id);
                        let p = theme::palette(ui);
                        let (fill, line) = if selected {
                            (p.accent_soft, egui::Stroke::new(1.0, p.accent))
                        } else {
                            (p.surface, egui::Stroke::new(1.0, p.line))
                        };
                        // Le clic de la ligne est posé AVANT son contenu (`sense` du scope) : un
                        // clic sur l'interrupteur, posé après, l'emporte sur lui.
                        let row_scope = ui.scope_builder(
                            egui::UiBuilder::new().sense(egui::Sense::click()),
                            |ui| {
                                egui::Frame::new()
                                    .fill(fill)
                                    .stroke(line)
                                    .corner_radius(theme::tokens().radius.card)
                                    .inner_margin(egui::Margin::symmetric(14, 12))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.horizontal(|ui| {
                                            let switch = ui
                                                .add_enabled_ui(!self.locked, |ui| {
                                                    theme::toggle_switch(
                                                        ui,
                                                        &mut rule.enabled,
                                                        "Activée",
                                                    )
                                                })
                                                .inner
                                                .on_hover_text("Activée");
                                            #[cfg(test)]
                                            if row == 0 {
                                                self.first_switch = switch.rect;
                                            }
                                            changed |= switch.changed();
                                            let name_color = if rule.enabled {
                                                p.text
                                            } else {
                                                p.text_secondary
                                            };
                                            ui.label(
                                                RichText::new(&rule.name)
                                                    .strong()
                                                    .color(name_color),
                                            );
                                        });
                                        ui.label(
                                            RichText::new(summary_with(
                                                rule,
                                                devices,
                                                &self.cameras,
                                            ))
                                            .color(p.text),
                                        );
                                        // « Dernière exécution », et en échec : l'icône, la cause et
                                        // « Réessayer ».
                                        match runs.iter().rev().find(|r| r.rule_id == rule.id) {
                                            Some(last) if last.ok => {
                                                ui.label(
                                                    RichText::new(format!(
                                                        "Dernière exécution : {}",
                                                        when(last.at)
                                                    ))
                                                    .size(12.0)
                                                    .color(p.text_secondary),
                                                );
                                            }
                                            Some(last) => {
                                                ui.horizontal_wrapped(|ui| {
                                                    ui.label(
                                                        RichText::new("✖").strong().color(p.error),
                                                    );
                                                    ui.label(
                                                        RichText::new(format!(
                                                            "Dernière exécution {} : {}",
                                                            when(last.at),
                                                            last.detail
                                                        ))
                                                        .size(12.0)
                                                        .color(p.error),
                                                    );
                                                    if !self.locked
                                                        && ui.small_button("Réessayer").clicked()
                                                    {
                                                        retry = Some(rule.id);
                                                    }
                                                });
                                            }
                                            None => {
                                                ui.label(
                                                    RichText::new("Pas encore exécutée")
                                                        .size(12.0)
                                                        .color(p.text_secondary),
                                                );
                                            }
                                        }
                                    })
                            },
                        );
                        if row_scope.response.clicked() {
                            self.selected = Some(rule.id);
                            self.confirm_delete = false;
                        }
                    }
                });
            });

        if let Some(id) = retry {
            action = RulesAction::Test(id);
        }
        egui::CentralPanel::default().show(ui, |ui| {
            let Some(idx) = self
                .selected
                .and_then(|id| self.set.rules.iter().position(|r| r.id == id))
            else {
                ui.label("Sélectionnez ou créez une règle.");
                return;
            };
            egui::ScrollArea::vertical()
                .auto_shrink(false)
                .show(ui, |ui| {
                    let (c, a) = ui
                        .add_enabled_ui(!self.locked, |ui| self.editor(ui, idx, devices))
                        .inner;
                    changed |= c;
                    if let Some(a) = a {
                        action = a;
                    }
                });
        });

        if changed {
            self.sync.mark_changed(Instant::now());
        }
        action
    }

    /// Règles non envoyées (brouillon incomplet, refus du serveur, panne passagère), avec de quoi
    /// en sortir : revenir à la version du serveur.
    fn draft_banner(&mut self, ui: &mut egui::Ui) {
        let Some(text) = self.notice() else { return };
        let mut revert = false;
        theme::banner_frame(ui, theme::Banner::Warn).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(text);
                revert = ui
                    .add_enabled(
                        self.sync.can_revert(),
                        egui::Button::new("Revenir à la version du serveur"),
                    )
                    .on_hover_text("Abandonne vos modifications non enregistrées des règles.")
                    .on_disabled_hover_text("Un envoi est en cours : réessayez dans un instant.")
                    .clicked();
            });
        });
        if revert {
            self.revert_to_server();
        }
    }

    /// Abandonne le brouillon : les règles affichées redeviennent celles du serveur. `false` si
    /// c'est impossible pour l'instant (envoi en cours, liaison coupée).
    pub fn revert_to_server(&mut self) -> bool {
        if !self.sync.revert(&mut self.set) {
            return false;
        }
        self.fix_selection();
        true
    }

    /// Un autre client a modifié les règles pendant l'édition : un choix attend.
    pub fn conflict_pending(&self) -> bool {
        self.sync.remote().is_some()
    }

    /// Un autre client a modifié les règles pendant que nous les éditions.
    fn remote_banner(&mut self, ui: &mut egui::Ui) {
        if self.sync.remote().is_none() {
            return;
        }
        theme::banner_frame(ui, theme::Banner::Info).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label("Les règles ont été modifiées par un autre client pendant votre édition.");
                if ui.button("Afficher sa version").clicked() {
                    self.sync.accept_remote(&mut self.set);
                    self.fix_selection();
                }
                if ui.button("Garder la mienne").clicked() {
                    self.sync.keep_mine(Instant::now());
                }
            });
        });
    }

    /// Éditeur d'une règle. Retourne (modifiée ?, action demandée).
    fn editor(
        &mut self,
        ui: &mut egui::Ui,
        idx: usize,
        devices: &BTreeMap<u64, Device>,
    ) -> (bool, Option<RulesAction>) {
        let mut changed = false;
        let mut request = None;
        let mut delete = false;
        let rule = &mut self.set.rules[idx];
        let rid = rule.id;

        ui.horizontal_wrapped(|ui| {
            ui.label("Nom :");
            changed |= ui
                .add(egui::TextEdit::singleline(&mut rule.name).desired_width(260.0))
                .changed();
            changed |= theme::toggle_switch(ui, &mut rule.enabled, "Activée").changed();
            ui.label("Activée");
            if ui
                .button("Essayer maintenant")
                .on_hover_text(
                    "Exécute les actions tout de suite, sans vérifier « Quand » ni « Seulement si ».",
                )
                .clicked()
            {
                request = Some(RulesAction::Test(rid));
            }
            if !self.confirm_delete {
                if ui.button("Supprimer").clicked() {
                    self.confirm_delete = true;
                }
            } else {
                if ui
                    .button(RichText::new("Oui, supprimer").color(theme::palette(ui).error))
                    .clicked()
                {
                    delete = true;
                }
                if ui.button("Annuler").clicked() {
                    self.confirm_delete = false;
                }
            }
        });
        ui.add_space(6.0);

        // QUAND
        ui.heading("Quand");
        let mut kind = trigger_kind(&rule.trigger);
        egui::ComboBox::from_id_salt(("trig_kind", rid))
            .selected_text(trigger_kind_label(kind))
            .width(260.0)
            .show_ui(ui, |ui| {
                for (i, label) in TRIGGER_KINDS.iter().enumerate() {
                    ui.selectable_value(&mut kind, i, *label);
                }
            });
        if kind != trigger_kind(&rule.trigger) {
            rule.trigger = default_trigger(kind, devices);
            changed = true;
        }
        ui.horizontal_wrapped(|ui| match &mut rule.trigger {
            Trigger::Unknown => {
                ui.label(
                    "Déclencheur d'une version plus récente du serveur : choisissez-en un autre.",
                );
            }
            Trigger::Contact { node_id, open } => {
                changed |= device_picker(ui, ("t_dev", rid), node_id, Need::Contact, devices);
                changed |= bool_picker(ui, ("t_open", rid), open, "s'ouvre", "se ferme");
            }
            Trigger::Threshold {
                node_id,
                measure,
                above,
                value,
                for_s,
            } => {
                let mut m = *measure;
                if measure_picker(ui, ("t_meas", rid), &mut m) {
                    *measure = m;
                    *node_id = first_device(devices, Need::Measure(m));
                    changed = true;
                }
                ui.label("de");
                changed |= device_picker(
                    ui,
                    ("t_dev", rid),
                    node_id,
                    Need::Measure(*measure),
                    devices,
                );
                changed |= above_picker(ui, ("t_above", rid), above);
                changed |= ui.add(egui::DragValue::new(value).speed(0.5)).changed();
                ui.label("pendant au moins");
                let mut minutes = *for_s / 60;
                if ui
                    .add(
                        egui::DragValue::new(&mut minutes)
                            .range(0..=1440)
                            .suffix(" min"),
                    )
                    .changed()
                {
                    *for_s = minutes * 60;
                    changed = true;
                }
            }
            Trigger::Switch { node_id, on } => {
                changed |= device_picker(ui, ("t_dev", rid), node_id, Need::Switch, devices);
                changed |= bool_picker(ui, ("t_on", rid), on, "s'allume", "s'éteint");
            }
            Trigger::Unreachable { node_id, for_s } => {
                changed |= device_picker(ui, ("t_dev", rid), node_id, Need::Any, devices);
                ui.label("depuis au moins");
                let mut minutes = *for_s / 60;
                if ui
                    .add(
                        egui::DragValue::new(&mut minutes)
                            .range(1..=10_080)
                            .suffix(" min"),
                    )
                    .changed()
                {
                    *for_s = minutes * 60;
                    changed = true;
                }
            }
            Trigger::Time { hour, minute, days } => {
                changed |= hhmm(ui, ("t_time", rid), hour, minute);
                for (i, d) in DAYS.iter().enumerate() {
                    changed |= ui.toggle_value(&mut days[i], *d).changed();
                }
            }
            Trigger::Detection {
                camera_id,
                classes,
                faces,
            } => {
                ui.label("Caméra");
                let current = match camera_id {
                    None => "toutes".to_string(),
                    Some(id) => self
                        .cameras
                        .iter()
                        .find(|(c, _)| c == id)
                        .map_or_else(|| "?".to_string(), |(_, n)| n.clone()),
                };
                egui::ComboBox::from_id_salt(("t_cam", rid))
                    .selected_text(current)
                    .show_ui(ui, |ui| {
                        changed |= ui.selectable_value(camera_id, None, "toutes").changed();
                        for (id, name) in &self.cameras {
                            changed |= ui
                                .selectable_value(camera_id, Some(*id), name.as_str())
                                .changed();
                        }
                    });
                ui.label("détecte");
                for class in protocol::wire::DetectedClass::ALL {
                    let mut on = classes.contains(&class);
                    if ui.toggle_value(&mut on, class.label()).changed() {
                        if on {
                            classes.push(class);
                            classes.sort();
                        } else {
                            classes.retain(|c| *c != class);
                        }
                        changed = true;
                    }
                }
                if classes.is_empty() {
                    ui.weak("(aucune case : n'importe quoi)");
                }
                // Qui : le filtre de la reconnaissance des visages.
                ui.label("de");
                let people = self.people.clone();
                let name_of =
                    |id: &str| people.iter().find(|(p, _)| p == id).map(|(_, n)| n.clone());
                egui::ComboBox::from_id_salt(("t_who", rid))
                    .selected_text(match faces {
                        None => "n'importe qui".to_string(),
                        Some(f) => ostal_client::faces::face_filter_text(f, &name_of),
                    })
                    .show_ui(ui, |ui| {
                        changed |= ui.selectable_value(faces, None, "n'importe qui").changed();
                        changed |= ui
                            .selectable_value(
                                faces,
                                Some(protocol::automation::FaceFilter::Unknown),
                                "quelqu'un d'inconnu",
                            )
                            .changed();
                        changed |= ui
                            .selectable_value(
                                faces,
                                Some(protocol::automation::FaceFilter::House),
                                "quelqu'un de la maison",
                            )
                            .changed();
                        for (id, name) in &people {
                            changed |= ui
                                .selectable_value(
                                    faces,
                                    Some(protocol::automation::FaceFilter::Person {
                                        person: id.clone(),
                                    }),
                                    name.as_str(),
                                )
                                .changed();
                        }
                    });
                if faces.is_some() {
                    ui.weak("(la règle part à la fin du passage, quand les visages sont reconnus)");
                }
            }
            Trigger::Mode { to } => {
                ui.label("Le mode devient");
                egui::ComboBox::from_id_salt(("t_mode", rid))
                    .selected_text(to.label())
                    .show_ui(ui, |ui| {
                        for mode in HomeMode::ALL {
                            changed |= ui.selectable_value(to, mode, mode.label()).changed();
                        }
                    });
            }
        });
        ui.add_space(6.0);

        // SI
        ui.heading("Seulement si");
        let mut remove_cond = None;
        for (i, cond) in rule.conditions.iter_mut().enumerate() {
            ui.horizontal_wrapped(|ui| {
                match cond {
                    Condition::Unknown => {
                        ui.label("Condition d'une version plus récente du serveur");
                    }
                    Condition::TimeBetween { from, to } => {
                        ui.label("entre");
                        changed |= hhmm(ui, ("c_from", rid, i), &mut from.0, &mut from.1);
                        ui.label("et");
                        changed |= hhmm(ui, ("c_to", rid, i), &mut to.0, &mut to.1);
                    }
                    Condition::Contact { node_id, open } => {
                        changed |=
                            device_picker(ui, ("c_dev", rid, i), node_id, Need::Contact, devices);
                        changed |=
                            bool_picker(ui, ("c_open", rid, i), open, "est ouverte", "est fermée");
                    }
                    Condition::Switch { node_id, on } => {
                        changed |=
                            device_picker(ui, ("c_dev", rid, i), node_id, Need::Switch, devices);
                        changed |=
                            bool_picker(ui, ("c_on", rid, i), on, "est allumée", "est éteinte");
                    }
                    Condition::Threshold {
                        node_id,
                        measure,
                        above,
                        value,
                    } => {
                        let mut m = *measure;
                        if measure_picker(ui, ("c_meas", rid, i), &mut m) {
                            *measure = m;
                            *node_id = first_device(devices, Need::Measure(m));
                            changed = true;
                        }
                        ui.label("de");
                        changed |= device_picker(
                            ui,
                            ("c_dev", rid, i),
                            node_id,
                            Need::Measure(*measure),
                            devices,
                        );
                        changed |= bool_picker(
                            ui,
                            ("c_above", rid, i),
                            above,
                            "est au-dessus de",
                            "est sous",
                        );
                        changed |= ui.add(egui::DragValue::new(value).speed(0.5)).changed();
                    }
                    Condition::Mode { is } => {
                        ui.label("le mode est");
                        for mode in HomeMode::ALL {
                            let mut on = is.contains(&mode);
                            if ui.toggle_value(&mut on, mode.label()).changed() {
                                toggle_mode(is, mode, on);
                                changed = true;
                            }
                        }
                    }
                }
                if ui
                    .small_button("✖")
                    .on_hover_text("Retirer la condition")
                    .clicked()
                {
                    remove_cond = Some(i);
                }
            });
        }
        if let Some(i) = remove_cond {
            rule.conditions.remove(i);
            changed = true;
        }
        ui.horizontal(|ui| {
            ui.menu_button("+ Condition", |ui| {
                if ui.button("Plage horaire").clicked() {
                    rule.conditions.push(Condition::TimeBetween {
                        from: (22, 0),
                        to: (7, 0),
                    });
                    changed = true;
                    ui.close();
                }
                if ui.button("Porte / fenêtre ouverte ou fermée").clicked() {
                    rule.conditions.push(Condition::Contact {
                        node_id: first_device(devices, Need::Contact),
                        open: true,
                    });
                    changed = true;
                    ui.close();
                }
                if ui.button("Prise / lampe allumée ou éteinte").clicked() {
                    rule.conditions.push(Condition::Switch {
                        node_id: first_device(devices, Need::Switch),
                        on: true,
                    });
                    changed = true;
                    ui.close();
                }
                if ui.button("Mode de la maison").clicked() {
                    rule.conditions.push(Condition::Mode {
                        is: vec![HomeMode::Absent],
                    });
                    changed = true;
                    ui.close();
                }
                if ui.button("Mesure au-dessus / en dessous").clicked() {
                    rule.conditions.push(Condition::Threshold {
                        node_id: first_device(devices, Need::Measure(MeasureKind::Temperature)),
                        measure: MeasureKind::Temperature,
                        above: true,
                        value: 20.0,
                    });
                    changed = true;
                    ui.close();
                }
            });
        });
        ui.add_space(6.0);

        // ALORS
        ui.heading("Alors");
        let mut remove_act = None;
        let mut move_up = None;
        let n_actions = rule.actions.len();
        for (i, act) in rule.actions.iter_mut().enumerate() {
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    match act {
                        Action::Unknown => {
                            ui.label("Action d'une version plus récente du serveur");
                        }
                        Action::Notify { title, message } => {
                            ui.label("Notifier :");
                            changed |= ui
                                .add(
                                    egui::TextEdit::singleline(title)
                                        .hint_text("titre")
                                        .desired_width(160.0),
                                )
                                .changed();
                            changed |= ui
                                .add(
                                    egui::TextEdit::singleline(message)
                                        .hint_text("message")
                                        .desired_width(260.0),
                                )
                                .changed();
                        }
                        Action::SetOnOff { node_id, command } => {
                            egui::ComboBox::from_id_salt(("a_cmd", rid, i))
                                .selected_text(command.label())
                                .show_ui(ui, |ui| {
                                    for c in OnOffCommand::ALL {
                                        changed |=
                                            ui.selectable_value(command, c, c.label()).changed();
                                    }
                                });
                            changed |= device_picker(
                                ui,
                                ("a_dev", rid, i),
                                node_id,
                                Need::Switch,
                                devices,
                            );
                        }
                        Action::SetCover { node_id, command } => {
                            egui::ComboBox::from_id_salt(("a_cover", rid, i))
                                .selected_text(command.kind_label())
                                .show_ui(ui, |ui| {
                                    for c in CoverCommand::KINDS {
                                        if ui
                                            .selectable_label(command.same_kind(c), c.kind_label())
                                            .clicked()
                                            && !command.same_kind(c)
                                        {
                                            *command = c;
                                            changed = true;
                                        }
                                    }
                                });
                            if let CoverCommand::Position(percent) = command {
                                changed |= ui
                                    .add(
                                        egui::DragValue::new(percent)
                                            .range(0..=100)
                                            .suffix(" % d'ouverture"),
                                    )
                                    .changed();
                            }
                            changed |=
                                device_picker(ui, ("a_dev", rid, i), node_id, Need::Cover, devices);
                        }
                        Action::Webhook { url, body } => {
                            ui.label("Appeler une adresse web :");
                            changed |= ui
                                .add(
                                    egui::TextEdit::singleline(url)
                                        .hint_text("https://…")
                                        .desired_width(260.0),
                                )
                                .changed();
                            changed |= ui
                                .add(
                                    egui::TextEdit::singleline(body)
                                        .hint_text("corps (vide = GET)")
                                        .desired_width(200.0),
                                )
                                .changed();
                        }
                        Action::SetMode { mode } => {
                            ui.label("Passer en mode");
                            egui::ComboBox::from_id_salt(("a_mode", rid, i))
                                .selected_text(mode.label())
                                .show_ui(ui, |ui| {
                                    for m in HomeMode::ALL {
                                        changed |=
                                            ui.selectable_value(mode, m, m.label()).changed();
                                    }
                                });
                        }
                        Action::Delay { seconds } => {
                            ui.label("Attendre");
                            changed |= ui
                                .add(egui::DragValue::new(seconds).range(1..=3600).suffix(" s"))
                                .changed();
                        }
                    }
                    if i > 0 && ui.small_button("↑").on_hover_text("Monter").clicked() {
                        move_up = Some(i);
                    }
                    if ui
                        .small_button("✖")
                        .on_hover_text("Retirer l'action")
                        .clicked()
                    {
                        remove_act = Some(i);
                    }
                });
            });
        }
        if n_actions == 0 {
            ui.small("Aucune action.");
        }
        if let Some(i) = move_up {
            rule.actions.swap(i - 1, i);
            changed = true;
        }
        if let Some(i) = remove_act {
            rule.actions.remove(i);
            changed = true;
        }
        ui.menu_button("+ Action", |ui| {
            if ui.button("Notification macOS").clicked() {
                rule.actions.push(Action::Notify {
                    title: "{regle}".into(),
                    message: "{appareil} : {valeur} à {heure}".into(),
                });
                changed = true;
                ui.close();
            }
            if ui.button("Allumer / éteindre une prise ou lampe").clicked() {
                rule.actions.push(Action::SetOnOff {
                    node_id: first_device(devices, Need::Switch),
                    command: OnOffCommand::On,
                });
                changed = true;
                ui.close();
            }
            if ui.button("Ouvrir / fermer un volet").clicked() {
                rule.actions.push(Action::SetCover {
                    node_id: first_device(devices, Need::Cover),
                    command: CoverCommand::Close,
                });
                changed = true;
                ui.close();
            }
            let restricted = rule.is_face_restricted();
            if ui
                .add_enabled(!restricted, egui::Button::new("Appeler une adresse web"))
                .on_disabled_hover_text(FACE_RULE_NOTE)
                .clicked()
            {
                rule.actions.push(Action::Webhook {
                    url: String::new(),
                    body: String::new(),
                });
                changed = true;
                ui.close();
            }
            if ui
                .add_enabled(
                    !restricted,
                    egui::Button::new("Changer le mode de la maison"),
                )
                .on_disabled_hover_text(FACE_RULE_NOTE)
                .clicked()
            {
                rule.actions.push(Action::SetMode {
                    mode: HomeMode::Nuit,
                });
                changed = true;
                ui.close();
            }
            if ui.button("Attendre").clicked() {
                rule.actions.push(Action::Delay { seconds: 60 });
                changed = true;
                ui.close();
            }
        });
        ui.small("Variables dans les textes : {appareil}, {valeur}, {heure}, {regle} ; pour une détection aussi {description} et {niveau} (la règle attend alors la description) et {qui} (les noms vus, « Anna », « Inconnu » ; la règle attend alors la fin du passage et la reconnaissance des visages : elle part plus tard que les autres) ; pour un changement de mode, {source} (raccourci iPhone, app web…).");
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label("Pas plus d'une exécution toutes les");
            let mut minutes = rule.cooldown_s / 60;
            if ui
                .add(
                    egui::DragValue::new(&mut minutes)
                        .range(0..=1440)
                        .suffix(" min"),
                )
                .changed()
            {
                rule.cooldown_s = minutes * 60;
                changed = true;
            }
        });

        if delete {
            self.set.rules.remove(idx);
            self.selected = self.set.rules.first().map(|r| r.id);
            self.confirm_delete = false;
            changed = true;
        }
        (changed, request)
    }
}

/// « aujourd'hui 18:30 », « hier 22:30 », sinon « 03/11 22:30 » (heure locale).
fn when(at: f64) -> String {
    use chrono::{Duration, Local, TimeZone};
    let Some(t) = Local.timestamp_opt(at as i64, 0).single() else {
        return String::new();
    };
    let today = Local::now().date_naive();
    let clock = t.format("%H:%M");
    if t.date_naive() == today {
        format!("aujourd'hui {clock}")
    } else if t.date_naive() == today - Duration::days(1) {
        format!("hier {clock}")
    } else {
        format!("{} {clock}", t.format("%d/%m"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::events::Capabilities;
    use protocol::wire::WireNode;

    /// Un clic sur l'interrupteur de la liste bascule la règle, et ne la sélectionne pas : le clic
    /// de la ligne, posé après celui de l'interrupteur, ne doit pas l'emporter.
    #[test]
    fn clicking_the_switch_in_the_list_toggles_the_rule() {
        use eframe::egui::{Context, Event, PointerButton, Pos2, RawInput, Rect};
        let ctx = Context::default();
        let mut view = RulesView::new();
        let mut rule = Rule::new(1);
        rule.enabled = false;
        view.set.rules.push(rule);
        let devices = BTreeMap::new();
        let runs = VecDeque::new();
        let frame = |view: &mut RulesView, events: Vec<Event>| {
            let mut input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(900.0, 600.0))),
                ..Default::default()
            };
            input.events = events;
            let mut out = ctx.run_ui(input, |ui| {
                view.show(ui, &devices, &runs);
            });
            out.textures_delta.clear();
        };
        frame(&mut view, vec![]);
        frame(&mut view, vec![]);
        let at = view.first_switch.center();
        assert!(view.first_switch != Rect::NOTHING, "interrupteur dessiné");
        let button = |pressed| Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        frame(&mut view, vec![Event::PointerMoved(at)]);
        frame(&mut view, vec![button(true)]);
        frame(&mut view, vec![button(false)]);
        frame(&mut view, vec![]);
        assert!(view.set.rules[0].enabled, "la règle s'active");
        assert_eq!(view.selected, None, "et n'est pas sélectionnée");
        // Un clic ailleurs sur la ligne la sélectionne toujours.
        let elsewhere = at + egui::vec2(140.0, 0.0);
        let press = |pressed| Event::PointerButton {
            pos: elsewhere,
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        frame(&mut view, vec![Event::PointerMoved(elsewhere)]);
        frame(&mut view, vec![press(true)]);
        frame(&mut view, vec![press(false)]);
        frame(&mut view, vec![]);
        assert_eq!(view.selected, Some(1));
        assert!(view.set.rules[0].enabled, "sans la basculer");
    }

    #[test]
    fn a_time_is_one_valid_hh_mm_field() {
        assert_eq!(parse_hhmm("22:00"), Some((22, 0)));
        assert_eq!(parse_hhmm("7:05"), Some((7, 5)));
        assert_eq!(parse_hhmm(" 07:5 "), Some((7, 5)));
        for bad in [
            "", "24:00", "12:60", "12", "12:", ":30", "ab:cd", "1:2:3", "123:00",
        ] {
            assert_eq!(parse_hhmm(bad), None, "{bad:?}");
        }
    }

    fn webhook_rule(id: u64, enabled: bool, url: &str) -> Rule {
        let mut rule = Rule::new(id);
        rule.enabled = enabled;
        rule.actions.push(Action::Webhook {
            url: url.into(),
            body: String::new(),
        });
        rule
    }

    /// Un brouillon de webhook dans une règle désactivée (ce que produit l'import d'une
    /// sauvegarde de la v0.2.1) n'empêche pas d'enregistrer les autres règles ; activé, il
    /// bloque comme avant.
    #[test]
    fn a_disabled_rule_may_keep_an_incomplete_webhook() {
        let mut set = RuleSet::default();
        set.rules
            .push(webhook_rule(1, true, "https://exemple.fr/ok"));
        set.rules.push(webhook_rule(2, false, ""));
        set.rules
            .push(webhook_rule(3, false, "exemple.fr/sans-http"));
        set.rules.push(webhook_rule(4, false, "http://a b"));
        assert_eq!(rules_problem(&set, None), None);
        set.rules[1].enabled = true;
        let why = rules_problem(&set, None).expect("une règle activée doit être complète");
        assert!(why.contains(&set.rules[1].name), "{why}");
    }

    /// Le menu « Quand » ne propose jamais « Inconnu » ; il ne s'affiche que si la règle l'a déjà.
    #[test]
    fn unknown_trigger_is_never_selectable() {
        assert_eq!(TRIGGER_KINDS.len(), 7);
        assert!(TRIGGER_KINDS.iter().all(|l| !l.contains("Inconnu")));
        for kind in 0..TRIGGER_KINDS.len() {
            let t = default_trigger(kind, &BTreeMap::new());
            assert!(!matches!(t, Trigger::Unknown), "{kind}");
            assert_eq!(trigger_kind(&t), kind);
        }
        assert_eq!(trigger_kind(&Trigger::Unknown), UNKNOWN_TRIGGER_KIND);
        assert_eq!(
            trigger_kind_label(UNKNOWN_TRIGGER_KIND),
            UNKNOWN_TRIGGER_LABEL
        );
    }

    /// Une règle qui ne partirait jamais reste un brouillon, sauf si le serveur la garde déjà ainsi :
    /// elle ne doit pas empêcher d'enregistrer les autres.
    #[test]
    fn a_rule_that_can_never_run_stays_a_draft_unless_already_saved() {
        let mut stuck = Rule::new(1);
        stuck.trigger = Trigger::Time {
            hour: 8,
            minute: 0,
            days: [false; 7],
        };
        let saved = RuleSet {
            version: 1,
            rules: vec![stuck],
        };
        for (server, sent) in [(RuleSet::default(), false), (saved.clone(), true)] {
            let mut view = RulesView::new();
            view.on_server(server);
            view.set = saved.clone();
            view.set.rules.push(Rule::new(2));
            view.sync.mark_changed(Instant::now());
            let later = Instant::now() + std::time::Duration::from_secs(60);
            assert_eq!(view.poll_save(later, false).is_some(), sent);
            assert_eq!(view.sync.notice(&view.set).is_none(), sent);
        }
    }

    /// Un déclencheur, une condition ou une action `Unknown` garde l'ensemble en brouillon.
    #[test]
    fn unknown_parts_keep_the_set_a_local_draft() {
        let mut bad = Vec::new();
        let mut r = Rule::new(1);
        r.trigger = Trigger::Unknown;
        bad.push((r, "déclencheur"));
        let mut r = Rule::new(2);
        r.conditions.push(Condition::Unknown);
        bad.push((r, "condition"));
        let mut r = Rule::new(3);
        r.actions.push(Action::Unknown);
        bad.push((r, "action"));
        for (rule, word) in bad {
            let name = rule.name.clone();
            let set = RuleSet {
                version: 1,
                rules: vec![rule],
            };
            let why = rules_problem(&set, None).expect("Unknown doit bloquer");
            assert!(why.contains(word) && why.contains(&name), "{why}");
            let mut view = RulesView::new();
            view.on_server(RuleSet::default());
            view.set = set;
            view.sync.mark_changed(Instant::now());
            assert!(view.poll_save_now().is_none());
            let later = Instant::now() + std::time::Duration::from_secs(60);
            assert!(view.poll_save(later, false).is_none());
        }
    }

    /// Ticket n° 8 : une règle « quand le mode devient… » et sa condition de mode se lisent en
    /// français, et une condition garde toujours au moins un mode, dans l'ordre habituel.
    #[test]
    fn mode_rules_read_naturally_and_a_condition_keeps_one_mode() {
        // « Changer le mode » se lit dans la liste, et le couple anti-boucle est signalé.
        let mut r = Rule::new(1);
        r.trigger = Trigger::Mode { to: HomeMode::Nuit };
        r.actions = vec![Action::SetMode {
            mode: HomeMode::Absent,
        }];
        assert!(summary(&r, &BTreeMap::new()).ends_with("passer en mode Absent."));
        r.cooldown_s = 0;
        let set = RuleSet {
            version: 1,
            rules: vec![r.clone()],
        };
        assert!(rules_problem(&set, None).is_some_and(|p| p.contains("délai")));
        r.cooldown_s = 60;
        let set = RuleSet {
            version: 1,
            rules: vec![r],
        };
        assert!(rules_problem(&set, None).is_none());
        let mut rule = Rule::new(1);
        rule.trigger = default_trigger(5, &BTreeMap::new());
        assert_eq!(trigger_kind(&rule.trigger), 5);
        assert_eq!(TRIGGER_KINDS[5], "Le mode de la maison change");
        rule.actions.clear();
        assert_eq!(
            summary(&rule, &BTreeMap::new()),
            "Quand le mode devient Absent, ne rien faire."
        );
        rule.trigger = Trigger::Contact {
            node_id: 7,
            open: true,
        };
        rule.conditions = vec![Condition::Mode {
            is: vec![HomeMode::Absent, HomeMode::Nuit, HomeMode::Vacances],
        }];
        assert_eq!(
            summary(&rule, &BTreeMap::new()),
            "Quand ? s'ouvre, seulement si le mode est Absent, Nuit ou Vacances, ne rien faire."
        );
        assert_eq!(
            modes_text(&[HomeMode::Nuit, HomeMode::Vacances]),
            "Nuit ou Vacances"
        );

        let mut modes = vec![HomeMode::Absent];
        toggle_mode(&mut modes, HomeMode::Absent, false);
        assert_eq!(
            modes,
            [HomeMode::Absent],
            "le dernier mode ne se décoche pas"
        );
        toggle_mode(&mut modes, HomeMode::Present, true);
        assert_eq!(
            modes,
            [HomeMode::Present, HomeMode::Absent],
            "ordre habituel"
        );
        toggle_mode(&mut modes, HomeMode::Present, false);
        assert_eq!(modes, [HomeMode::Absent]);
    }
    #[test]
    fn summary_reads_naturally() {
        let mut devices = BTreeMap::new();
        devices.insert(
            7,
            Device::new(WireNode {
                node_id: 7,
                name: "Porte".into(),
                device_name: "Porte".into(),
                custom_name: None,
                icon: None,
                vendor: None,
                product: None,
                device_types: vec![],
                caps: Capabilities {
                    contact: true,
                    ..Default::default()
                },
                bridge: None,
            }),
        );
        devices.insert(
            8,
            Device::new(WireNode {
                node_id: 8,
                name: "Lampe".into(),
                device_name: "Lampe".into(),
                custom_name: None,
                icon: None,
                vendor: None,
                product: None,
                device_types: vec![],
                caps: Capabilities {
                    on_off: true,
                    ..Default::default()
                },
                bridge: None,
            }),
        );
        devices.insert(
            9,
            Device::new(WireNode {
                node_id: 9,
                name: "Volet".into(),
                device_name: "Volet".into(),
                custom_name: None,
                icon: None,
                vendor: None,
                product: None,
                device_types: vec![],
                caps: Capabilities {
                    cover: true,
                    ..Default::default()
                },
                bridge: None,
            }),
        );
        let mut r = Rule::new(1);
        r.trigger = Trigger::Contact {
            node_id: 7,
            open: true,
        };
        r.actions = vec![
            Action::SetOnOff {
                node_id: 8,
                command: OnOffCommand::On,
            },
            Action::Delay { seconds: 30 },
            Action::SetCover {
                node_id: 9,
                command: CoverCommand::Position(30),
            },
        ];
        // Une règle à heure fixe commence par l'heure ; les conditions sont dans la phrase.
        let mut timed = Rule::new(2);
        timed.trigger = Trigger::Time {
            hour: 23,
            minute: 0,
            days: [true; 7],
        };
        timed.actions = vec![Action::SetOnOff {
            node_id: 8,
            command: OnOffCommand::Off,
        }];
        assert_eq!(summary(&timed, &devices), "À 23:00, éteindre Lampe.");
        timed.conditions = vec![
            Condition::Contact {
                node_id: 7,
                open: false,
            },
            Condition::TimeBetween {
                from: (22, 0),
                to: (7, 0),
            },
        ];
        assert_eq!(
            summary(&timed, &devices),
            "À 23:00, seulement si Porte est fermée et il est entre 22:00 et 07:00, éteindre Lampe."
        );
        assert_eq!(
            summary(&r, &devices),
            "Quand Porte s'ouvre, allumer Lampe, attendre 30 s, ouvrir à 30 % Volet."
        );
        assert_eq!(first_device(&devices, Need::Switch), 8);
        assert_eq!(first_device(&devices, Need::Cover), 9);
        assert_eq!(
            first_device(&devices, Need::Measure(MeasureKind::Position)),
            0
        );
        assert_eq!(first_device(&devices, Need::Measure(MeasureKind::Power)), 0);
        assert!(matches!(
            default_trigger(0, &devices),
            Trigger::Contact {
                node_id: 7,
                open: true
            }
        ));
    }
}
