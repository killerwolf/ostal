//! Automatisations « Quand… Si… Alors… ».
//!
//! - Les règles sont sauvegardées dans `regles.json` par le hub du serveur, seul à l'écrire
//!   (rien en mode démo). Les clients les éditent par l'API ; le hub les envoie au moteur
//!   (`Command::SetRules`).
//! - Le moteur tourne dans le runtime tokio du backend : il reçoit une copie de chaque
//!   événement (`EventSink::with_tap`), tient l'état courant des appareils, évalue les
//!   déclencheurs et lance les actions dans des tâches séparées (un délai ne bloque rien).
//! - Les règles s'exécutent tant que le serveur tourne.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{bail, Context as _, Result};
use percent_encoding::{utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};
use protocol::mode::{HomeMode, ModeSource};
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;

use crate::curl;
use crate::events::{now_unix, Event, EventSink, MeasureKind, NodeStatus, StateKind};

mod runs;
mod saved;
#[cfg(test)]
mod tests_fiabilite;

use runs::{notice, Alert, Job, Slot, Step};
pub use saved::STATE_FILE;
use saved::{Dirty, Keeper};

pub const FILE_NAME: &str = "regles.json";
pub const DEMO_FILE_NAME: &str = "regles-demo.json";
/// Un événement plus vieux que ça (relecture de l'historique) met à jour l'état sans déclencher.
const STALE_AFTER_S: f64 = 30.0;
const TICK: Duration = if cfg!(test) {
    Duration::from_millis(50)
} else {
    Duration::from_secs(5)
};
/// Une règle à heure fixe manquée (serveur en redémarrage, Mac en veille) part encore si elle a moins
/// de retard que ça ; au-delà, une notification le dit.
const CATCH_UP_S: f64 = 10.0 * 60.0;
/// Après un redémarrage, un appareil déjà injoignable avant doit l'être encore ce temps-là avant
/// qu'une règle « injoignable » parte : le réseau du Mac met parfois un moment à revenir.
const UNREACHABLE_CONFIRM_S: f64 = 300.0;
/// Retour d'un appareil : un seuil « pendant N minutes » attend au moins ce temps d'écoute (la mesure
/// du moment arrive juste après la reconnexion).
const BACK_ONLINE_S: f64 = 60.0;
/// Une action « Attendre » est bornée à une heure.
const MAX_DELAY_S: u64 = 3600;

pub fn path(demo: bool) -> PathBuf {
    crate::persistence::data_dir().join(if demo { DEMO_FILE_NAME } else { FILE_NAME })
}

// ---------------------------------------------------------------------------
// Modèle (partagé avec le client : crate `protocol`)
// ---------------------------------------------------------------------------

pub use protocol::automation::*;

/// Règles sauvegardées, ou `default` si le fichier n'existe pas encore.
pub fn load(demo: bool, default: impl FnOnce() -> RuleSet) -> (RuleSet, Option<String>) {
    match crate::persistence::load_json::<RuleSet>(&path(demo)) {
        Ok(Some(set)) => (set, None),
        Ok(None) => (default(), None),
        Err(e) => (
            default(),
            Some(format!(
                "Règles illisibles, règles par défaut utilisées : {e:#}"
            )),
        ),
    }
}

// ---------------------------------------------------------------------------
// Moteur (logique pure, testable avec une horloge simulée)
// ---------------------------------------------------------------------------

/// Instant courant : secondes Unix, jour et heure locaux.
#[derive(Debug, Clone, Copy)]
pub struct Clock {
    pub now: f64,
    /// Jour local, compté depuis le 1er janvier de l'an 1 (un lundi, le jour 1).
    pub day: i32,
    pub minute_of_day: u32,
    /// L'instant réel (s Unix) d'un jour et d'une minute locaux.
    pub instant: fn(i32, u32) -> f64,
}

/// L'instant de l'heure murale `minute` du jour `day`. Heure qui existe deux fois (octobre) : la
/// première. Heure qui n'existe pas (mars, 2 h 30) : une heure plus tard (3 h 30).
fn wall_instant<Z: chrono::TimeZone>(zone: &Z, day: i32, minute: u32) -> f64 {
    let hour = chrono::TimeDelta::hours(1);
    chrono::NaiveDate::from_num_days_from_ce_opt(day)
        .and_then(|d| d.and_hms_opt(minute / 60, minute % 60, 0))
        .and_then(|wall| {
            zone.from_local_datetime(&wall).earliest().or_else(|| {
                zone.from_local_datetime(&(wall - hour))
                    .earliest()
                    .map(|t| t + hour)
            })
        })
        .map_or(f64::NAN, |t| t.timestamp() as f64)
}

impl Clock {
    pub fn local() -> Self {
        Self::at(&chrono::Local::now(), |day, minute| {
            wall_instant(&chrono::Local, day, minute)
        })
    }

    fn at<Z: chrono::TimeZone>(t: &chrono::DateTime<Z>, instant: fn(i32, u32) -> f64) -> Self {
        use chrono::{Datelike, Timelike};
        Self {
            now: t.timestamp_millis() as f64 / 1000.0,
            day: t.num_days_from_ce(),
            minute_of_day: t.hour() * 60 + t.minute(),
            instant,
        }
    }

    fn hhmm(&self) -> String {
        hhmm(self.minute_of_day)
    }
}

fn hhmm(minute_of_day: u32) -> String {
    format!("{:02}:{:02}", minute_of_day / 60, minute_of_day % 60)
}

#[derive(Default)]
struct NodeState {
    name: String,
    /// Rangé comme une lumière (icône « Lumière ») : seule sorte d'appareil qu'une règle déclenchée par
    /// un visage a le droit d'allumer ou d'éteindre.
    light: bool,
    values: HashMap<MeasureKind, f64>,
    open: Option<bool>,
    on: Option<bool>,
    /// Depuis quand il est injoignable, éventuellement déjà avant le démarrage…
    unreachable_since: Option<f64>,
    /// … et depuis quand ce démarrage-ci le constate.
    unreachable_seen: Option<f64>,
    /// En ligne, d'après le dernier état reçu.
    online: bool,
    /// Il a dit son état (marche/arrêt, position) depuis qu'il est en ligne : ce n'est plus celui
    /// d'avant une panne.
    fresh: bool,
    /// Un volet bouge en ce moment.
    moving: bool,
    /// Combien de fois il a changé d'état (allumé, éteint, volet qui se met à bouger). Le premier état
    /// reçu à son retour ne compte que s'il diffère de celui d'avant la panne.
    changes: u64,
    /// Dernière communication réussie.
    last_heard: Option<f64>,
}

/// Où en est une règle ; gardé sur disque (`saved`), sauf le décompte d'un seuil : pendant un arrêt,
/// personne n'a regardé la mesure.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct RuleState {
    /// Depuis quand la condition du déclencheur (seuil) est vraie.
    #[serde(skip)]
    true_since: Option<f64>,
    /// Le décompte d'un seuil, suspendu tant que l'appareil est injoignable : ce qui est déjà compté.
    #[serde(skip)]
    held: Option<f64>,
    /// Déjà exécutée pour la période en cours (seuil, injoignable).
    done: bool,
    last_run: Option<f64>,
    /// Jour (local) du dernier horaire traité : un seul passage par jour.
    last_day: Option<i32>,
    /// Un horaire d'avant cet instant (règle créée, modifiée ou réactivée depuis) n'est pas rattrapé.
    armed_at: f64,
    /// Règle reprise sans mémoire : si la première mesure dépasse déjà le seuil, elle ne part pas.
    quiet: bool,
}

/// Une règle à exécuter, avec le contexte des variables de texte.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Firing {
    pub rule: Rule,
    pub device: String,
    pub value: String,
    pub time: String,
    /// Description de l'événement de détection (vide s'il n'y en a pas) et son niveau en mots.
    pub description: String,
    pub niveau: String,
    /// Les noms des visages d'un événement de détection, séparés par des virgules : `{qui}`
    /// (« Anna », « Hamdi, Inconnu » ; « Inconnu » sans visage).
    pub who: String,
    /// D'où vient le changement de mode (règle « Quand le mode devient… ») : `{source}`. Vide
    /// pour les autres déclencheurs.
    pub source: String,
    /// Le passage détecté qui a déclenché la règle (`None` : autre déclencheur, ou essai).
    pub passage: Option<Box<protocol::wire::DetectionEventView>>,
    /// À dire au journal de la règle (« horaire de 21:30 rattrapé »), vide le plus souvent.
    #[serde(default)]
    pub note: String,
}

/// Ce que [`run`] relit avant de refaire un ordre raté : la règle et l'appareil tels qu'ils sont
/// **maintenant** dans le moteur. Sans moteur (essais de `run`), rien n'est relu.
#[derive(Clone, Default)]
pub struct Watch {
    engine: Option<Arc<std::sync::Mutex<Engine>>>,
    /// « Essayer la règle » : partie à la demande, sans regarder si elle est active ni ses
    /// conditions ; seule une règle supprimée ou modifiée l'arrête.
    trial: bool,
}

impl Watch {
    /// Ce que l'on sait de l'appareil (`None` : pas de moteur).
    fn known(&self, node_id: u64) -> Option<Known> {
        let engine = self.engine.as_ref()?;
        let engine = engine.lock().unwrap_or_else(|e| e.into_inner());
        Some(
            engine
                .nodes
                .get(&node_id)
                .map_or_else(Known::default, |n| Known {
                    online: n.online,
                    fresh: n.fresh,
                    moving: n.moving,
                    changes: n.changes,
                    on: n.on,
                    position: n.values.get(&MeasureKind::Position).copied(),
                }),
        )
    }

    /// Pourquoi ne pas refaire un ordre raté, ou `None`. Plus strict que [`Engine::still_wanted`] : pour
    /// « Quand le mode devient X », la maison doit encore être en X (ou dans le mode que la règle a
    /// elle-même choisi). La suite d'un « Attendre » ne regarde pas cela (#39).
    fn no_retry_reason(&self, rule: &Rule) -> Option<&'static str> {
        let engine = self.engine.as_ref()?;
        let engine = engine.lock().unwrap_or_else(|e| e.into_inner());
        if engine.is_superseded(rule.id) {
            return Some("la règle repart");
        }
        if let (Trigger::Mode { to }, false) = (&rule.trigger, self.trial) {
            let chosen = rule
                .actions
                .iter()
                .any(|a| matches!(a, Action::SetMode { mode } if *mode == engine.mode));
            if engine.mode != *to && !chosen {
                return Some("la maison a changé de mode");
            }
        }
        engine.still_wanted(rule, &Clock::local(), self.trial).err()
    }
}

/// L'état d'un appareil à un moment donné, pour savoir s'il a changé entre un ordre raté et son second
/// essai.
#[derive(Debug, Default, Clone, Copy)]
struct Known {
    online: bool,
    fresh: bool,
    moving: bool,
    changes: u64,
    on: Option<bool>,
    position: Option<f64>,
}

#[derive(Default)]
pub struct Engine {
    rules: Vec<Rule>,
    /// Le mode global de la maison, tenu à jour par `EngineCommand::Mode`.
    mode: HomeMode,
    nodes: HashMap<u64, NodeState>,
    states: HashMap<u64, RuleState>,
    /// Les exécutions en cours et en attente, une par règle.
    runs: BTreeMap<u64, Slot>,
    /// Appareils injoignables avant le démarrage, pas encore revus.
    unreachable_before: HashMap<u64, f64>,
    /// L'état a changé depuis la dernière écriture sur disque.
    dirty: Dirty,
    /// Comptes rendus des horaires manqués.
    missed: Vec<Event>,
    /// Règles manquées ou inachevées après un arrêt, à dire en **une** notification
    /// ([`Engine::flush_alerts`]).
    alerts: Vec<Alert>,
    /// Passages dont des règles attendent la description ou les visages (voir
    /// [`Engine::on_detection_with`]).
    pending: HashMap<String, Pending>,
}

/// Ce qu'un passage attend encore.
#[derive(Debug, Default, Clone, Copy)]
struct Pending {
    description: bool,
    faces: bool,
}

/// Passages en attente retenus au plus (un passage attendu est toujours résolu, ou oublié ici).
const PENDING_MAX: usize = 256;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Resolved {
    Description,
    Faces,
}

fn compare(v: f64, above: bool, threshold: f64) -> bool {
    if above {
        v > threshold
    } else {
        v < threshold
    }
}

fn format_measure(kind: MeasureKind, v: f64) -> String {
    use protocol::format::{format_energy, format_humidity, format_power, format_temperature};
    match kind {
        MeasureKind::Temperature => format_temperature(v),
        MeasureKind::Humidity => format_humidity(v),
        MeasureKind::Power => format_power(v),
        MeasureKind::Energy => format_energy(v),
        MeasureKind::Battery => format!("{v:.0} %"),
        MeasureKind::Position => format!("{v:.0} %"),
    }
}

impl Engine {
    pub fn new(rules: Vec<Rule>) -> Self {
        Self {
            rules,
            ..Default::default()
        }
    }

    pub fn set_rules(&mut self, rules: Vec<Rule>, now: f64) {
        self.states
            .retain(|id, _| rules.iter().any(|r| r.id == *id));
        for r in &rules {
            let before = self.rules.iter().find(|o| o.id == r.id);
            // Un déclencheur nouveau ou modifié repart de zéro.
            if before.is_none_or(|o| o.trigger != r.trigger) {
                self.states.remove(&r.id);
            }
            // Créée, modifiée ou réactivée à 21:33 : l'horaire de 21:30 est passé, on n'y revient pas.
            if before.is_none_or(|o| o.trigger != r.trigger || (r.enabled && !o.enabled)) {
                self.states.entry(r.id).or_default().armed_at = now;
            }
        }
        self.rules = rules;
        self.dirty = Dirty::Now;
    }

    /// Un événement relu de l'historique (au démarrage) : il dit où en sont les appareils, et ne
    /// déclenche jamais rien, même s'il est très récent.
    fn replay(&mut self, event: &Event) {
        match event {
            Event::State {
                node_id,
                kind,
                value,
                ..
            } => {
                let n = self.nodes.entry(*node_id).or_default();
                match kind {
                    StateKind::Open => n.open = Some(*value),
                    StateKind::OnOff => n.on = Some(*value),
                    StateKind::BatteryLow => {}
                }
            }
            Event::Measurement {
                node_id,
                kind,
                value,
                ..
            } => {
                let n = self.nodes.entry(*node_id).or_default();
                n.values.insert(*kind, *value);
            }
            Event::Node(info) => self.learn(info),
            _ => {}
        }
    }

    fn learn(&mut self, info: &crate::events::NodeInfo) {
        let n = self.nodes.entry(info.node_id).or_default();
        n.name = info.name.clone();
        n.light = info.icon == Some(protocol::home::Symbol::Light);
    }

    /// Le décompte des seuils « pendant N minutes » sur cet appareil : suspendu quand il ne répond
    /// plus (on ne garde que le temps où on l'entendait), repris à son retour.
    fn hold_thresholds(&mut self, node_id: u64, online: bool, now: f64) {
        let heard = self.nodes.get(&node_id).and_then(|n| n.last_heard);
        for r in &self.rules {
            let Trigger::Threshold {
                node_id: id, for_s, ..
            } = r.trigger
            else {
                continue;
            };
            let Some(st) = self.states.get_mut(&r.id).filter(|_| id == node_id) else {
                continue;
            };
            if online {
                if let Some(held) = st.held.take() {
                    let most = (for_s as f64 - BACK_ONLINE_S).max(0.0);
                    st.true_since = Some(now - held.min(most));
                }
            } else if let Some(since) = st.true_since.take() {
                st.held = Some((heard.unwrap_or(now).min(now) - since).max(0.0));
            }
        }
    }

    /// Retient le mode enregistré au démarrage, sans rien déclencher.
    pub fn init_mode(&mut self, mode: HomeMode) {
        self.mode = mode;
    }

    /// Le mode change : le retient et rend les règles « Quand le mode devient… » à exécuter.
    /// Redemander le mode actuel ne déclenche rien. `{valeur}` vaut le libellé du mode, `{source}`
    /// d'où vient le changement (« raccourci iPhone »…).
    pub fn on_mode(&mut self, mode: HomeMode, source: &ModeSource, clock: &Clock) -> Vec<Firing> {
        if self.mode == mode {
            return Vec::new();
        }
        self.mode = mode;
        let rules: Vec<Rule> = self.rules.clone();
        rules
            .iter()
            .filter(|r| matches!(r.trigger, Trigger::Mode { to } if to == mode))
            .filter_map(|r| self.fire_or_extend(r, clock, String::new(), mode.label().to_string()))
            .map(|f| Firing {
                source: source.label(),
                ..f
            })
            .collect()
    }

    /// Un passage détecté (ticket n° 18) : les règles « Quand … est détecté » qui le couvrent.
    /// `{appareil}` vaut le nom de la caméra, `{valeur}` la classe (« personne »). Un passage =
    /// un événement : une règle part une fois par passage (et l'anti-rafale s'applique).
    ///
    /// `opening` : le passage commence. Sinon, `event.classes` ne porte que les classes **nouvelles**
    /// d'un passage en cours (une personne sort de la voiture) : seules les règles qui suivent l'une
    /// d'elles partent ; une règle « n'importe quelle classe » est déjà partie à l'ouverture.
    ///
    /// `awaiting` : une description (ticket n° 19) va arriver ; une règle dont le texte emploie
    /// `{description}` ou `{niveau}` attend alors [`Engine::on_described`] au lieu de partir à
    /// l'ouverture.
    pub fn on_detection(
        &mut self,
        event: &protocol::wire::DetectionEventView,
        opening: bool,
        awaiting: bool,
        clock: &Clock,
    ) -> Vec<Firing> {
        self.on_detection_with(event, opening, awaiting, false, clock)
    }

    /// Comme [`Engine::on_detection`], avec `awaiting_faces` : la reconnaissance des visages va
    /// analyser ce passage ; une règle qui filtre sur les visages ou emploie `{qui}` attend alors
    /// [`Engine::on_faces`] (la fin du passage). Une règle qui emploie les deux attend les deux.
    pub fn on_detection_with(
        &mut self,
        event: &protocol::wire::DetectionEventView,
        opening: bool,
        awaiting: bool,
        awaiting_faces: bool,
        clock: &Clock,
    ) -> Vec<Firing> {
        if awaiting || awaiting_faces {
            if self.pending.len() >= PENDING_MAX {
                self.pending.clear();
            }
            let p = self.pending.entry(event.id.clone()).or_default();
            p.description |= awaiting;
            p.faces |= awaiting_faces;
        }
        let firings = self.detection_firings(event, opening, clock, |r| {
            !((awaiting && r.uses_description()) || (awaiting_faces && r.uses_faces()))
        });
        with_who(with_description(firings, event), &faces_text(event, &[]))
    }

    /// La description d'un passage est arrivée (ou ne viendra pas : `event.description` est alors
    /// vide) : les règles qui l'attendaient partent, avec `{description}` et `{niveau}` (si elles
    /// attendent aussi les visages, elles partent à l'arrivée des deux).
    pub fn on_described(
        &mut self,
        event: &protocol::wire::DetectionEventView,
        clock: &Clock,
    ) -> Vec<Firing> {
        let firings = self.resolve(event, Resolved::Description, clock);
        with_who(with_description(firings, event), &faces_text(event, &[]))
    }

    /// Les visages d'un passage sont reconnus (ou ne le seront pas : délai dépassé, moteur absent) :
    /// les règles qui les attendaient partent, avec `{qui}`. `who` : le nom de chaque visage de
    /// `event.faces`, dans le même ordre.
    pub fn on_faces(
        &mut self,
        event: &protocol::wire::DetectionEventView,
        who: &[String],
        clock: &Clock,
    ) -> Vec<Firing> {
        let firings = self.resolve(event, Resolved::Faces, clock);
        with_who(with_description(firings, event), &faces_text(event, who))
    }

    fn resolve(
        &mut self,
        event: &protocol::wire::DetectionEventView,
        which: Resolved,
        clock: &Clock,
    ) -> Vec<Firing> {
        let known = self.pending.get(&event.id).copied();
        // Une résolution des visages sans attente enregistrée : rien ne l'attendait.
        if which == Resolved::Faces && !known.is_some_and(|p| p.faces) {
            return Vec::new();
        }
        let mut left = known.unwrap_or_default();
        match which {
            Resolved::Description => left.description = false,
            Resolved::Faces => left.faces = false,
        }
        if known.is_some() {
            if left.description || left.faces {
                self.pending.insert(event.id.clone(), left);
            } else {
                self.pending.remove(&event.id);
            }
        }
        self.detection_firings(event, true, clock, |r| {
            let relevant = match which {
                Resolved::Description => r.uses_description(),
                Resolved::Faces => r.uses_faces(),
            };
            relevant
                && !(left.description && r.uses_description())
                && !(left.faces && r.uses_faces())
        })
    }

    fn detection_firings(
        &mut self,
        event: &protocol::wire::DetectionEventView,
        opening: bool,
        clock: &Clock,
        wanted: impl Fn(&Rule) -> bool,
    ) -> Vec<Firing> {
        let rules: Vec<Rule> = self.rules.clone();
        rules
            .iter()
            .filter(|r| wanted(r))
            .filter(|r| {
                r.trigger
                    .matches_detection(event.camera_id, &event.classes, &event.faces)
            })
            .filter(|r| {
                opening || matches!(&r.trigger, Trigger::Detection { classes, .. } if !classes.is_empty())
            })
            .filter_map(|r| {
                // La classe qui a fait partir la règle (la plus sûre parmi celles qu'elle suit).
                let class = match &r.trigger {
                    Trigger::Detection { classes, .. } if !classes.is_empty() => event
                        .classes
                        .iter()
                        .find(|c| classes.contains(c))
                        .copied()
                        .unwrap_or(event.class()),
                    _ => event.class(),
                };
                self.fire_or_extend(
                    r,
                    clock,
                    event.camera_name.clone(),
                    class.lower().to_string(),
                )
            })
            .map(|f| Firing {
                passage: Some(Box::new(event.clone())),
                ..f
            })
            .collect()
    }

    pub fn rule(&self, id: u64) -> Option<&Rule> {
        self.rules.iter().find(|r| r.id == id)
    }

    /// Les noms des appareils, et lesquels sont des lumières.
    fn names_and_lights(&self) -> (HashMap<u64, String>, HashSet<u64>) {
        let names = self.nodes.iter();
        let lights = self.nodes.iter().filter(|(_, n)| n.light);
        (
            names.map(|(id, n)| (*id, n.name.clone())).collect(),
            lights.map(|(id, _)| *id).collect(),
        )
    }

    pub fn device_name(&self, node_id: u64) -> String {
        self.nodes
            .get(&node_id)
            .map(|n| n.name.clone())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| format!("Nœud {node_id:016X}"))
    }

    /// Après une attente : la règle existe toujours, n'a pas changé et est toujours active, et la
    /// maison est toujours dans un des modes de sa condition « mode ». Les autres conditions ne sont
    /// pas revues : les actions de la règle elle-même les changent souvent (« si la lampe est
    /// éteinte : allumer, attendre 5 min, éteindre »), et les plages horaires ont été vérifiées au
    /// départ. Pour la même raison, une règle qui change elle-même le mode ne revoit pas sa
    /// condition « mode ». `trial` : un essai à la demande ne regarde ni l'interrupteur ni le mode.
    pub fn still_wanted(
        &self,
        rule: &Rule,
        clock: &Clock,
        trial: bool,
    ) -> Result<(), &'static str> {
        let Some(now) = self.rules.iter().find(|r| r.id == rule.id) else {
            return Err("la règle a été supprimée pendant l'attente");
        };
        if !trial && !now.enabled {
            return Err("la règle a été désactivée pendant l'attente");
        }
        // L'interrupteur mis à part : il vient d'être regardé (et un essai peut partir d'une règle
        // désactivée).
        let unchanged = Rule {
            enabled: rule.enabled,
            ..now.clone()
        } == *rule;
        if !unchanged {
            return Err("la règle a été modifiée pendant l'attente");
        }
        if trial {
            return Ok(());
        }
        let sets_mode = now
            .actions
            .iter()
            .any(|a| matches!(a, Action::SetMode { .. }));
        let mode_holds = sets_mode
            || now
                .conditions
                .iter()
                .filter(|c| matches!(c, Condition::Mode { .. }))
                .all(|c| self.condition_holds(c, clock));
        if !mode_holds {
            return Err("la maison a changé de mode");
        }
        Ok(())
    }

    fn conditions_hold(&self, rule: &Rule, clock: &Clock) -> bool {
        rule.conditions
            .iter()
            .all(|c| self.condition_holds(c, clock))
    }

    fn condition_holds(&self, c: &Condition, clock: &Clock) -> bool {
        match c {
            Condition::TimeBetween { from, to } => {
                let f = from.0 as u32 * 60 + from.1 as u32;
                let t = to.0 as u32 * 60 + to.1 as u32;
                let m = clock.minute_of_day;
                if f <= t {
                    m >= f && m < t
                } else {
                    m >= f || m < t
                }
            }
            Condition::Contact { node_id, open } => {
                self.nodes.get(node_id).and_then(|n| n.open) == Some(*open)
            }
            Condition::Switch { node_id, on } => {
                self.nodes.get(node_id).and_then(|n| n.on) == Some(*on)
            }
            Condition::Threshold {
                node_id,
                measure,
                above,
                value,
            } => self
                .nodes
                .get(node_id)
                .and_then(|n| n.values.get(measure))
                .is_some_and(|v| compare(*v, *above, *value)),
            Condition::Mode { is } => is.contains(&self.mode),
            // Refusée par la validation ; jamais vraie si elle arrivait quand même.
            Condition::Unknown => false,
        }
    }

    /// Un déclencheur ponctuel (porte, prise, passage, mode, heure) : part, ou, si la règle est retenue
    /// alors que sa suite attend, prolonge l'attente.
    fn fire_or_extend(
        &mut self,
        rule: &Rule,
        clock: &Clock,
        device: String,
        value: String,
    ) -> Option<Firing> {
        let fired = self.try_fire(rule, clock, device, value);
        if fired.is_none() {
            self.extend(rule, clock);
        }
        fired
    }

    /// Vérifie conditions et anti-rafale, puis prépare l'exécution.
    fn try_fire(
        &mut self,
        rule: &Rule,
        clock: &Clock,
        device: String,
        value: String,
    ) -> Option<Firing> {
        if !rule.enabled || !self.conditions_hold(rule, clock) {
            return None;
        }
        let st = self.states.entry(rule.id).or_default();
        // Un écart très négatif : l'horloge du Mac a reculé, l'anti-rafale ne compte plus.
        if st
            .last_run
            .is_some_and(|t| (-60.0..rule.cooldown_s as f64).contains(&(clock.now - t)))
        {
            return None;
        }
        st.last_run = Some(clock.now);
        self.dirty = Dirty::Now;
        Some(Firing {
            rule: rule.clone(),
            device,
            value,
            time: clock.hhmm(),
            description: String::new(),
            niveau: String::new(),
            who: String::new(),
            source: String::new(),
            passage: None,
            note: String::new(),
        })
    }

    /// Traite un événement du backend ; retourne les règles à exécuter.
    pub fn on_event(&mut self, event: &Event, clock: &Clock) -> Vec<Firing> {
        let mut out = Vec::new();
        match event {
            Event::Node(info) => self.learn(info),
            Event::NodeRemoved(id) => {
                self.nodes.remove(id);
                self.unreachable_before.remove(id);
                for r in &self.rules {
                    if matches!(r.trigger, Trigger::Threshold { node_id, .. } if node_id == *id) {
                        if let Some(st) = self.states.get_mut(&r.id) {
                            (st.true_since, st.held) = (None, None);
                        }
                    }
                }
            }
            Event::Seen { node_id, at } => {
                self.nodes.entry(*node_id).or_default().last_heard = Some(*at);
            }
            Event::Status { node_id, status } => {
                let watched: Vec<u64> = self
                    .rules
                    .iter()
                    .filter(|r| matches!(r.trigger, Trigger::Unreachable { node_id: id, .. } if id == *node_id))
                    .map(|r| r.id)
                    .collect();
                let before = self.unreachable_before.get(node_id).copied();
                let n = self.nodes.entry(*node_id).or_default();
                n.online = *status == NodeStatus::Online;
                n.fresh &= n.online;
                let known = n.unreachable_since;
                match status {
                    NodeStatus::Unreachable { .. } => {
                        // Déjà injoignable avant le redémarrage : le décompte continue.
                        n.unreachable_since
                            .get_or_insert(before.unwrap_or(clock.now));
                        n.unreachable_seen.get_or_insert(clock.now);
                        self.unreachable_before.remove(node_id);
                        self.hold_thresholds(*node_id, false, clock.now);
                    }
                    NodeStatus::Online => {
                        n.unreachable_since = None;
                        n.unreachable_seen = None;
                        self.unreachable_before.remove(node_id);
                        for id in &watched {
                            self.states.entry(*id).or_default().done = false;
                        }
                        self.hold_thresholds(*node_id, true, clock.now);
                    }
                    NodeStatus::Connecting => {}
                }
                let changed = self.nodes.get(node_id).and_then(|n| n.unreachable_since) != known
                    || (before.is_some() && !self.unreachable_before.contains_key(node_id));
                if !watched.is_empty() && changed {
                    self.dirty = self.dirty.max(Dirty::Soon);
                }
            }
            Event::CoverMotion { node_id, motion } => {
                let n = self.nodes.entry(*node_id).or_default();
                let moving = *motion != protocol::events::CoverMotion::Stopped;
                n.changes += u64::from(moving && !n.moving);
                n.moving = moving;
            }
            Event::State {
                node_id,
                kind,
                value,
                at,
            } => {
                let fresh = clock.now - at <= STALE_AFTER_S;
                let n = self.nodes.entry(*node_id).or_default();
                let slot = match kind {
                    StateKind::Open => &mut n.open,
                    StateKind::OnOff => &mut n.on,
                    StateKind::BatteryLow => return out,
                };
                let previous = slot.replace(*value);
                if *kind == StateKind::OnOff {
                    n.fresh = true;
                    n.changes += u64::from(previous.is_some_and(|p| p != *value));
                }
                // Front uniquement : la première valeur connue n'est pas un changement.
                if !fresh || previous.is_none() || previous == Some(*value) {
                    return out;
                }
                let device = self.device_name(*node_id);
                let rules: Vec<Rule> = self.rules.clone();
                for r in &rules {
                    let (hit, text) = match (&r.trigger, kind) {
                        (Trigger::Contact { node_id: id, open }, StateKind::Open)
                            if id == node_id && open == value =>
                        {
                            (true, if *value { "ouverte" } else { "fermée" })
                        }
                        (Trigger::Switch { node_id: id, on }, StateKind::OnOff)
                            if id == node_id && on == value =>
                        {
                            (true, if *value { "allumée" } else { "éteinte" })
                        }
                        _ => (false, ""),
                    };
                    if hit {
                        out.extend(self.fire_or_extend(r, clock, device.clone(), text.into()));
                    }
                }
            }
            Event::Measurement {
                node_id,
                kind,
                value,
                at,
            } => {
                let n = self.nodes.entry(*node_id).or_default();
                n.values.insert(*kind, *value);
                n.fresh |= *kind == MeasureKind::Position;
                if clock.now - at > STALE_AFTER_S {
                    return out; // vieille mesure : pas de déclenchement
                }
                n.last_heard = Some(n.last_heard.map_or(*at, |t| t.max(*at)));
                let device = self.device_name(*node_id);
                let rules: Vec<Rule> = self.rules.clone();
                for r in &rules {
                    let Trigger::Threshold {
                        node_id: id,
                        measure,
                        above,
                        value: threshold,
                        for_s,
                    } = r.trigger
                    else {
                        continue;
                    };
                    if id != *node_id || measure != *kind {
                        continue;
                    }
                    let st = self.states.entry(r.id).or_default();
                    let was = (st.done, st.quiet);
                    let pending = if compare(*value, above, threshold) {
                        if let Some(held) = st.held.take() {
                            st.true_since = Some(clock.now - held);
                        }
                        let since = *st.true_since.get_or_insert(*at);
                        // Déjà franchi quand la règle est reprise sans mémoire : tenu pour signalé.
                        st.done |= st.quiet;
                        !st.done && clock.now - since >= for_s as f64
                    } else {
                        (st.true_since, st.held) = (None, None);
                        st.done = false;
                        false
                    };
                    st.quiet = false;
                    if (st.done, st.quiet) != was {
                        self.dirty = self.dirty.max(Dirty::Soon);
                    }
                    if pending {
                        if let Some(f) =
                            self.try_fire(r, clock, device.clone(), format_measure(*kind, *value))
                        {
                            self.states.entry(r.id).or_default().done = true;
                            out.push(f);
                        }
                    }
                }
            }
            _ => {}
        }
        out
    }

    /// Appelé toutes les quelques secondes : horaires, durées de seuil, injoignabilité.
    pub fn on_tick(&mut self, clock: &Clock) -> Vec<Firing> {
        let mut out = Vec::new();
        let rules: Vec<Rule> = self.rules.clone();
        for r in &rules {
            match r.trigger {
                Trigger::Time { hour, minute, days } => {
                    out.extend(self.on_schedule(
                        r,
                        u32::from(hour) * 60 + u32::from(minute),
                        days,
                        clock,
                    ));
                }
                Trigger::Threshold {
                    node_id,
                    measure,
                    for_s,
                    ..
                } if for_s > 0 => {
                    let st = self.states.entry(r.id).or_default();
                    let (since, done) = (st.true_since, st.done);
                    if let (Some(since), false) = (since, done) {
                        if clock.now - since >= for_s as f64 {
                            let value = self
                                .nodes
                                .get(&node_id)
                                .and_then(|n| n.values.get(&measure))
                                .map(|v| format_measure(measure, *v))
                                .unwrap_or_default();
                            if let Some(f) =
                                self.try_fire(r, clock, self.device_name(node_id), value)
                            {
                                self.states.entry(r.id).or_default().done = true;
                                out.push(f);
                            }
                        }
                    }
                }
                Trigger::Unreachable { node_id, for_s } => {
                    let since = self
                        .nodes
                        .get(&node_id)
                        .and_then(|n| n.unreachable_since.zip(n.unreachable_seen));
                    let done = self.states.get(&r.id).is_some_and(|s| s.done);
                    if let (Some((since, seen)), false) = (since, done) {
                        if clock.now - since >= for_s as f64
                            && clock.now - seen >= (for_s as f64).min(UNREACHABLE_CONFIRM_S)
                        {
                            if let Some(f) = self.try_fire(
                                r,
                                clock,
                                self.device_name(node_id),
                                "ne répond plus".into(),
                            ) {
                                self.states.entry(r.id).or_default().done = true;
                                out.push(f);
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        out
    }

    /// L'horaire le plus récent d'une règle à heure fixe, s'il n'a pas encore été traité : à l'heure ou
    /// avec un petit retard, la règle part ; trop tard, on dit qu'elle a été manquée. Traité une seule
    /// fois par jour, que la règle parte ou que ses conditions la retiennent.
    fn on_schedule(
        &mut self,
        rule: &Rule,
        minute: u32,
        days: [bool; 7],
        clock: &Clock,
    ) -> Option<Firing> {
        // Aujourd'hui, ou hier (23:58 rattrapé à 00:03).
        let (day, at) = [clock.day, clock.day - 1]
            .into_iter()
            .map(|day| (day, (clock.instant)(day, minute)))
            .find(|(_, at)| *at <= clock.now)?;
        let st = self.states.entry(rule.id).or_default();
        // L'horloge du Mac a pu reculer un peu : un jour déjà traité le reste, et la veille aussi.
        let handled = st.last_day.is_some_and(|d| (day..=day + 1).contains(&d));
        if !days[(day - 1).rem_euclid(7) as usize] || handled || at < st.armed_at {
            return None;
        }
        st.last_day = Some(day);
        self.dirty = Dirty::Now;
        let late = clock.now - at;
        if late <= CATCH_UP_S {
            let mut firing = self.fire_or_extend(rule, clock, String::new(), String::new())?;
            if late >= 60.0 {
                firing.note = format!("horaire de {} rattrapé", hhmm(minute));
            }
            return Some(firing);
        }
        let mode_holds = rule
            .conditions
            .iter()
            .filter(|c| matches!(c, Condition::Mode { .. }))
            .all(|c| self.condition_holds(c, clock));
        if rule.enabled && mode_holds {
            let why = format!(
                "pas exécutée à {} : le Mac ou Ostal Server était arrêté",
                hhmm(minute)
            );
            self.missed.push(Event::RuleRun {
                rule_id: rule.id,
                name: rule.name.clone(),
                at: clock.now,
                ok: false,
                detail: why.clone(),
            });
            self.alerts.push(Alert {
                title: "Règle non exécutée",
                rule: rule.name.clone(),
                message: format!("Règle « {} » : {why}.", rule.name),
            });
        }
        None
    }
}

// ---------------------------------------------------------------------------
// Exécution des actions
// ---------------------------------------------------------------------------

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Ce qui pilote réellement les appareils : Matter, ou la simulation du mode démo.
pub trait Actuator: Send + Sync + 'static {
    /// Le compte des ordres, commun aux règles et aux commandes faites à la main.
    fn orders(&self) -> &Orders;
    fn set_on_off(&self, node_id: u64, command: OnOffCommand) -> BoxFuture<'_, Result<()>>;
    fn set_cover(&self, node_id: u64, command: CoverCommand) -> BoxFuture<'_, Result<()>>;
}

/// Le dernier ordre donné à chaque appareil et son numéro, d'où qu'il vienne (règle, app) : un ordre
/// raté n'est refait que s'il est toujours le dernier.
#[derive(Default)]
pub struct Orders(std::sync::Mutex<HashMap<u64, (u64, Order)>>);

impl Orders {
    /// L'ordre d'une règle : son numéro.
    fn next(&self, node_id: u64, order: Order) -> u64 {
        let mut last = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let n = last.get(&node_id).map_or(1, |(n, _)| n + 1);
        last.insert(node_id, (n, order));
        n
    }

    /// L'ordre d'une personne, noté avant de savoir s'il aboutit. Le même que le dernier ne change
    /// rien : s'il échoue lui aussi, la règle doit encore refaire le sien. « Inverser » n'est jamais
    /// le même ordre.
    pub fn by_hand(&self, node_id: u64, order: Order) {
        let same = {
            let last = self.0.lock().unwrap_or_else(|e| e.into_inner());
            last.get(&node_id).is_some_and(|(_, o)| *o == order)
        };
        if !same || order == Order::Switch(OnOffCommand::Toggle) {
            self.next(node_id, order);
        }
    }

    fn is_last(&self, node_id: u64, ticket: u64) -> bool {
        let last = self.0.lock().unwrap_or_else(|e| e.into_inner());
        last.get(&node_id).is_some_and(|(n, _)| *n == ticket)
    }
}

/// Un ordre qui n'a pas abouti, quand le refaire a un sens. Les autres erreurs (l'appareil refuse,
/// inconnu, pas de cette sorte) sont définitives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Undelivered {
    /// Rien n'est parti : l'appareil n'est pas connecté.
    NotConnected,
    /// Parti sans réponse : l'appareil l'a **peut-être** exécuté.
    NoAnswer(String),
}

impl std::fmt::Display for Undelivered {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Undelivered::NotConnected => write!(f, "appareil non connecté pour l'instant"),
            Undelivered::NoAnswer(why) => write!(f, "{why}"),
        }
    }
}

impl std::error::Error for Undelivered {}

/// Un ordre à un appareil, donné par une règle ou une personne.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Order {
    Switch(OnOffCommand),
    Cover(CoverCommand),
}

impl Order {
    fn label(self) -> String {
        match self {
            Order::Switch(c) => c.label().to_lowercase(),
            Order::Cover(c) => c.label().to_lowercase(),
        }
    }

    async fn send(self, actuator: &dyn Actuator, node_id: u64) -> Result<()> {
        match self {
            Order::Switch(c) => actuator.set_on_off(node_id, c).await,
            Order::Cover(c) => actuator.set_cover(node_id, c).await,
        }
    }

    /// Faut-il le refaire après cette erreur ? « Inverser » deux fois ne fait rien : jamais dans le
    /// doute. « Arrêter » un volet une minute plus tard n'a plus de sens.
    fn worth_retrying(self, error: &anyhow::Error) -> bool {
        match (error.downcast_ref::<Undelivered>(), self) {
            (None, _) | (_, Order::Cover(CoverCommand::Stop)) => false,
            (Some(Undelivered::NotConnected), _) => true,
            (Some(Undelivered::NoAnswer(_)), order) => order != Order::Switch(OnOffCommand::Toggle),
        }
    }

    /// Que faire d'un ordre raté, d'après l'appareil juste avant l'ordre et maintenant ? `settled` : il
    /// est revenu depuis assez longtemps pour avoir tout dit.
    fn verdict(self, before: &Known, now: &Known, settled: bool) -> Verdict {
        if !now.online {
            return Verdict::Wait;
        }
        let changed = now.changes != before.changes;
        match self {
            // Une prise dit toujours son état en revenant ; sinon (pont), l'état connu vaut encore.
            Order::Switch(command) => {
                let target = match command {
                    OnOffCommand::On => Some(true),
                    OnOffCommand::Off => Some(false),
                    OnOffCommand::Toggle => None,
                };
                match changed {
                    true if target.is_some() && now.on == target => Verdict::Done,
                    true => Verdict::Changed,
                    false if now.fresh || settled => Verdict::Send,
                    false => Verdict::Wait,
                }
            }
            // Un volet n'est renvoyé que si l'on est sûr que personne n'y a touché.
            Order::Cover(command) => {
                let target = match command {
                    CoverCommand::Open => 100.0,
                    CoverCommand::Close => 0.0,
                    CoverCommand::Position(p) => f64::from(p),
                    CoverCommand::Stop => return Verdict::Changed,
                };
                let near = |a: Option<f64>, b: f64| a.is_some_and(|a| (a - b).abs() <= 2.0);
                let still = !changed && now.position.is_some_and(|p| near(before.position, p));
                if now.fresh && !now.moving {
                    if still {
                        return Verdict::Send;
                    }
                    if near(now.position, target) {
                        return Verdict::Done;
                    }
                }
                if settled && !now.moving {
                    Verdict::Changed
                } else {
                    Verdict::Wait
                }
            }
        }
    }
}

enum Verdict {
    /// Pas encore revenu, ou son état n'est pas encore sûr.
    Wait,
    /// Rien n'a changé : le refaire.
    Send,
    /// L'appareil est déjà dans l'état voulu.
    Done,
    /// Il a changé depuis (ou, pour un volet, on n'en est pas sûr) : ne pas y toucher.
    Changed,
}

/// `{description}` et `{niveau}` des règles qui partent : ceux de l'événement s'il en a (vides sinon).
/// `{qui}` des règles qui partent.
fn with_who(mut firings: Vec<Firing>, who: &str) -> Vec<Firing> {
    for f in &mut firings {
        f.who = who.to_string();
    }
    firings
}

/// Les noms des visages d'un événement, séparés par des virgules, chacun une fois ; « Inconnu »
/// sans visage. `names` : le nom de chaque visage, dans l'ordre (vide : un nom inconnu du moteur
/// s'écrit « Inconnu »).
fn faces_text(event: &protocol::wire::DetectionEventView, names: &[String]) -> String {
    let mut list: Vec<String> = Vec::new();
    for (i, face) in event.faces.iter().enumerate() {
        let name = names
            .get(i)
            .cloned()
            .or_else(|| face.person.is_none().then(|| "Inconnu".to_string()))
            .unwrap_or_else(|| "Inconnu".to_string());
        if !list.contains(&name) {
            list.push(name);
        }
    }
    if list.is_empty() {
        "Inconnu".to_string()
    } else {
        list.join(", ")
    }
}

fn with_description(
    mut firings: Vec<Firing>,
    event: &protocol::wire::DetectionEventView,
) -> Vec<Firing> {
    for f in &mut firings {
        f.description = event.description.clone().unwrap_or_default();
        f.niveau = event
            .niveau
            .map(|n| protocol::wire::niveau_label(n).to_string())
            .unwrap_or_default();
    }
    firings
}

pub fn render(template: &str, f: &Firing) -> String {
    render_with(template, f, |value| value.to_string())
}

/// L'adresse d'un webhook : chaque valeur est encodée (« Porte d'entrée » devient
/// `Porte%20d%27entr%C3%A9e`), donc un espace, `&`, `#`, `/` ou un accent dans un nom ne change
/// jamais l'adresse. Ce que la personne a tapé autour des variables ne bouge pas.
fn render_url(template: &str, f: &Firing) -> String {
    /// Tout sauf les lettres, les chiffres et `-._~` (RFC 3986, caractères non réservés).
    const VALUE: &AsciiSet = &NON_ALPHANUMERIC
        .remove(b'-')
        .remove(b'.')
        .remove(b'_')
        .remove(b'~');
    render_with(template, f, |value| {
        utf8_percent_encode(value, VALUE).to_string()
    })
}

fn render_with(template: &str, f: &Firing, value: impl Fn(&str) -> String) -> String {
    template
        .replace("{appareil}", &value(&f.device))
        .replace("{valeur}", &value(&f.value))
        .replace("{heure}", &value(&f.time))
        .replace("{regle}", &value(&f.rule.name))
        .replace("{description}", &value(&f.description))
        .replace("{niveau}", &value(&f.niveau))
        .replace("{qui}", &value(&f.who))
        .replace("{source}", &value(&f.source))
}

// Même contrôle que celui du client, qui ne doit pas envoyer une adresse que le serveur refuse.
pub use protocol::automation::is_webhook_url;

/// L'appel d'un webhook, pour `curl -K -` (voir `curl.rs`) : l'adresse, qui porte souvent une clé,
/// et le corps passent par l'entrée standard, jamais en argument (visibles dans `ps`). Rien n'est
/// interprété comme une option ni comme un fichier : tout est entre guillemets, et `data-raw`
/// envoie le corps tel quel (même s'il commence par `@`). `None` : un caractère de contrôle dans
/// l'adresse, ou un caractère nul dans le corps (refusé à l'enregistrement : `validate.rs`).
fn webhook_config(url: &str, body: &str) -> Option<String> {
    let content_type = if body.trim_start().starts_with('{') {
        "application/json"
    } else {
        "text/plain"
    };
    let headers = [format!("Content-Type: {content_type}")];
    let (method, headers, body) = if body.is_empty() {
        ("GET", &headers[..0], None)
    } else {
        ("POST", &headers[..], Some(body))
    };
    curl::Call {
        method,
        url,
        headers,
        body,
    }
    .config()
}

/// Appel HTTP via `curl` (présent sur macOS), sans shell. Seuls http et https, et une redirection
/// n'est pas suivie.
async fn webhook(url: String, body: String) -> Result<String> {
    if !is_webhook_url(&url) {
        bail!("adresse invalide (http:// ou https:// attendu, sans espace)");
    }
    let Some(config) = webhook_config(&url, &body) else {
        bail!("caractère interdit dans l'adresse ou le corps");
    };
    let code = tokio::task::spawn_blocking(move || {
        curl::run_status(&config, Duration::from_secs(10), "=http,https")
    })
    .await?
    .map_err(|why| anyhow::anyhow!(why))?;
    if !(200..300).contains(&code) {
        bail!("réponse HTTP {code}");
    }
    Ok(code.to_string())
}

/// Attente maximale de la réponse d'un ordre de volet d'extension : la file de Somfy envoie un
/// ordre à la fois, chacun en quelques secondes.
fn cover_reply_wait() -> Duration {
    if cfg!(test) {
        Duration::from_millis(300)
    } else {
        Duration::from_secs(60)
    }
}

/// Délai avant de réessayer un ordre que Somfy n'a pas reçu : un peu plus que l'attente que
/// l'extension s'impose après un échec (1 min), pour que l'ordre reste récent.
fn cover_retry_after() -> Duration {
    if cfg!(test) {
        Duration::from_millis(10)
    } else {
        Duration::from_secs(65)
    }
}

/// Un ordre à un volet d'extension, demandé au hub par `Event::CoverRequested`, et son vrai
/// résultat. Un seul nouvel essai, seulement si Somfy ne répondait pas, et si la règle est toujours
/// voulue (voir [`Watch`]). `Err` : pourquoi, en français.
async fn extension_cover(
    ui: &EventSink,
    node_id: u64,
    command: protocol::automation::CoverCommand,
    orders: &Orders,
    watch: &Watch,
    rule: &Rule,
) -> Result<(), String> {
    let ticket = orders.next(node_id, Order::Cover(command));
    let mut retried = false;
    loop {
        let (request, answer) = crate::cover_reply::register();
        ui.send(Event::CoverRequested {
            node_id,
            command,
            request,
        });
        let outcome = match tokio::time::timeout(cover_reply_wait(), answer).await {
            Ok(Ok(outcome)) => outcome,
            // Personne n'a répondu : l'ordre a été remplacé par un plus récent, ou la file vidée
            // (extension éteinte, serveur qui s'arrête).
            Ok(Err(_)) => return Err("ordre abandonné, remplacé ou extension arrêtée".into()),
            Err(_) => {
                drop(crate::cover_reply::take(request));
                return Err("pas de réponse de l'extension à temps".into());
            }
        };
        match outcome {
            Ok(()) => return Ok(()),
            Err(failure) if failure.retry && !retried => {
                retried = true;
                tokio::time::sleep(cover_retry_after()).await;
                let newer = (!orders.is_last(node_id, ticket)).then_some(NEWER_ORDER);
                if let Some(why) = newer.or_else(|| watch.no_retry_reason(rule)) {
                    return Err(format!("{}, pas de nouvel essai : {why}", failure.why));
                }
            }
            Err(failure) if retried => {
                return Err(format!("{}, même au second essai", failure.why))
            }
            Err(failure) => return Err(failure.why),
        }
    }
}

/// Combien de temps un ordre Matter raté attend le retour de l'appareil (une reconnexion prend
/// jusqu'à deux ou trois minutes)…
const RETRY_WINDOW: Duration = Duration::from_secs(180);
/// … l'écart entre deux regards…
const RETRY_STEP: Duration = Duration::from_secs(2);
/// … et le temps laissé à l'appareil revenu pour dire son état.
const RETRY_SETTLE: Duration = Duration::from_secs(30);

const NEWER_ORDER: &str = "un ordre plus récent a été donné";

/// Un ordre Matter raté, à refaire une fois.
struct Retry {
    node_id: u64,
    order: Order,
    /// Son numéro ([`Orders`]).
    ticket: u64,
    /// L'appareil juste avant l'ordre.
    before: Option<Known>,
    /// Depuis quand on le voit revenu.
    back: Option<tokio::time::Instant>,
    what: String,
    why: String,
}

/// Prévient qu'une règle n'a pas pu commander un ou plusieurs appareils.
fn orders_failed(ui: &EventSink, rule: &Rule, failures: &[(Order, String)]) {
    let title = match failures {
        [] => return,
        [(Order::Cover(_), _)] => "Volet non commandé",
        [_] => "Appareil non commandé",
        _ => "Appareils non commandés",
    };
    let list: Vec<&str> = failures.iter().map(|(_, text)| text.as_str()).collect();
    ui.send(notice(
        title,
        format!("Règle « {} » : {}.", rule.name, list.join(" ; ")),
        now_unix(),
    ));
}

/// Refait, une seule fois chacun et dès que leur appareil est revenu, les ordres Matter ratés
/// (#40 le fait déjà pour Somfy). Un ordre n'est refait que s'il est encore le dernier donné à
/// l'appareil, si rien n'a changé celui-ci ([`Order::verdict`]) et si la règle est toujours voulue.
/// Rend ceux qui ont échoué pour de bon, à notifier.
async fn retry_orders(
    mut retries: Vec<Retry>,
    actuator: &dyn Actuator,
    watch: &Watch,
    job: &mut Job,
) -> Vec<(Order, String)> {
    let deadline = tokio::time::Instant::now() + RETRY_WINDOW;
    let mut failures = Vec::new();
    while !retries.is_empty() {
        tokio::time::sleep(RETRY_STEP).await;
        let now = tokio::time::Instant::now();
        let last = now >= deadline;
        let mut left = Vec::new();
        for mut r in retries {
            // Relu avant chaque ordre : le précédent a pu prendre du temps.
            let stop = (!actuator.orders().is_last(r.node_id, r.ticket))
                .then_some(NEWER_ORDER)
                .or_else(|| watch.no_retry_reason(&job.firing.rule));
            if let Some(stop) = stop {
                job.give_up(&r, stop);
                continue;
            }
            let known = watch.known(r.node_id);
            let verdict = match (&r.before, &known) {
                (Some(before), Some(known)) => {
                    r.back = known.online.then(|| r.back.unwrap_or(now));
                    let settled = r.back.is_some_and(|t| now - t >= RETRY_SETTLE);
                    r.order.verdict(before, known, settled)
                }
                _ => Verdict::Send,
            };
            match verdict {
                Verdict::Send => {}
                Verdict::Wait if !last => {
                    left.push(r);
                    continue;
                }
                Verdict::Done => {
                    job.lines.push(format!("{} (déjà dans cet état)", r.what));
                    continue;
                }
                Verdict::Wait => {
                    let why = if known.is_some_and(|k| k.online) {
                        "son état n'est pas sûr"
                    } else {
                        "il n'est pas revenu à temps"
                    };
                    failures.push((r.order, job.give_up(&r, why)));
                    continue;
                }
                Verdict::Changed => {
                    let text = job.give_up(&r, "l'appareil a peut-être été commandé depuis");
                    // Une prise changée exprès : le journal suffit. Un volet : dans le doute, on le dit.
                    if matches!(r.order, Order::Cover(_)) {
                        failures.push((r.order, text));
                    }
                    continue;
                }
            }
            match r.order.send(actuator, r.node_id).await {
                Ok(()) => {
                    job.note_toggle(r.node_id, r.order);
                    job.lines.push(format!("{} (au second essai)", r.what));
                }
                // Toujours pas connecté : rien n'est parti, l'essai ne compte pas.
                Err(e) if !last && matches!(e.downcast_ref(), Some(Undelivered::NotConnected)) => {
                    left.push(r)
                }
                Err(e) => {
                    job.ok = false;
                    if matches!(e.downcast_ref(), Some(Undelivered::NoAnswer(_))) {
                        job.note_toggle(r.node_id, r.order);
                    }
                    let text = format!("{} ({e:#}, même au second essai)", r.what);
                    job.lines.push(format!("échec : {text}"));
                    failures.push((r.order, text));
                }
            }
        }
        retries = left;
    }
    failures
}

impl Job {
    /// Un ordre raté ne sera pas refait : le journal dit pourquoi. Rend le texte pour la notification.
    fn give_up(&mut self, r: &Retry, stop: &str) -> String {
        self.ok = false;
        let text = format!("{} ({}, pas de nouvel essai : {stop})", r.what, r.why);
        self.lines.push(format!("échec : {text}"));
        text
    }

    /// Retient qu'un appareil est inversé par rapport au départ (deux fois : comme avant).
    fn note_toggle(&mut self, node_id: u64, order: Order) {
        if order == Order::Switch(OnOffCommand::Toggle) && !self.toggled.remove(&node_id) {
            self.toggled.insert(node_id);
        }
    }
}

/// Exécute les actions d'une règle dans l'ordre, jusqu'à la prochaine attente (`Some` : l'exécution
/// et la durée à attendre) ou jusqu'au bout (`None` : le compte rendu est parti vers l'interface).
async fn run(
    mut job: Job,
    actuator: Arc<dyn Actuator>,
    ui: EventSink,
    device_names: HashMap<u64, String>,
    lights: HashSet<u64>,
    watch: Watch,
) -> Option<(Job, u64)> {
    let rule = job.firing.rule.clone();
    let name_of = |node_id: &u64| {
        device_names
            .get(node_id)
            .cloned()
            .unwrap_or_else(|| format!("{node_id:016X}"))
    };
    // Garde-fou : même si la validation a laissé passer une règle (ancien fichier, appareil rangé
    // autrement depuis), une règle déclenchée par un visage n'ouvre rien et ne change pas le mode.
    let face_restricted = rule.is_face_restricted();
    // Les ordres Matter ratés sont refaits à la fin de l'étape : un appareil absent ne retarde pas
    // les autres.
    let mut retries: Vec<Retry> = Vec::new();
    let mut failures: Vec<(Order, String)> = Vec::new();
    let mut wait = None;
    while let Some(action) = rule.actions.get(job.next) {
        job.next += 1;
        if face_restricted {
            if let Some(why) =
                protocol::automation::face_rule_refusal(action, &|n| lights.contains(&n))
            {
                job.ok = false;
                job.lines.push(format!(
                    "refusé : une règle déclenchée par un visage ne peut pas {why}"
                ));
                continue;
            }
        }
        let result: Result<String> = match action {
            // Pas de notification du système : le serveur n'a pas d'écran. Elle part vers les
            // clients connectés, et en web push vers les appareils abonnés (ticket n° 17 : le
            // hub la reçoit comme les clients, `Hub::apply`).
            Action::Notify { title, message } => {
                ui.send(Event::Notification {
                    title: render(title, &job.firing),
                    message: render(message, &job.firing),
                    at: now_unix(),
                    passage: job.firing.passage.clone(),
                });
                Ok("notification transmise aux clients connectés".to_string())
            }
            // Un volet d'extension (Somfy) : le hub le pilote (la pompe d'événements met l'ordre en
            // file, l'extension l'envoie). La règle attend de savoir s'il est vraiment parti, le
            // réessaie une fois si Somfy ne répondait pas, et prévient en cas d'échec (#40).
            Action::SetCover { node_id, command }
                if protocol::events::is_extension_id(*node_id) =>
            {
                let what = format!("{} : {}", name_of(node_id), command.label().to_lowercase());
                match extension_cover(&ui, *node_id, *command, actuator.orders(), &watch, &rule)
                    .await
                {
                    Ok(()) => Ok(what),
                    Err(why) => {
                        orders_failed(
                            &ui,
                            &rule,
                            &[(Order::Cover(*command), format!("{what} ({why})"))],
                        );
                        Err(anyhow::anyhow!("{what} : {why}"))
                    }
                }
            }
            Action::SetOnOff { node_id, .. } | Action::SetCover { node_id, .. } => {
                let order = match action {
                    Action::SetCover { command, .. } => Order::Cover(*command),
                    Action::SetOnOff { command, .. } => Order::Switch(*command),
                    _ => continue,
                };
                let what = format!("{} : {}", name_of(node_id), order.label());
                // La règle repart pendant son attente : ce qui est déjà inversé le reste.
                if order == Order::Switch(OnOffCommand::Toggle) && job.carried.remove(node_id) {
                    job.toggled.insert(*node_id);
                    job.lines.push(format!("{what} (déjà fait)"));
                    continue;
                }
                let ticket = actuator.orders().next(*node_id, order);
                let before = watch.known(*node_id);
                match order.send(actuator.as_ref(), *node_id).await {
                    Ok(()) => {
                        job.note_toggle(*node_id, order);
                        Ok(what)
                    }
                    // Un essai à la demande dit tout de suite ce qu'il en est.
                    Err(e) if !job.trial && order.worth_retrying(&e) => {
                        retries.push(Retry {
                            node_id: *node_id,
                            order,
                            ticket,
                            before,
                            back: None,
                            what,
                            why: format!("{e:#}"),
                        });
                        continue;
                    }
                    Err(e) => {
                        if matches!(e.downcast_ref(), Some(Undelivered::NoAnswer(_))) {
                            job.note_toggle(*node_id, order);
                        }
                        if !job.trial {
                            failures.push((order, format!("{what} ({e:#})")));
                        }
                        Err(e.context(what))
                    }
                }
            }
            Action::Webhook { url, body } => {
                webhook(render_url(url, &job.firing), render(body, &job.firing))
                    .await
                    .map(|code| format!("webhook : HTTP {code}"))
                    .context("webhook")
            }
            // Même chemin qu'une demande d'API (`app::pump_events` → `Hub::set_mode`) : le même mode
            // ne fait rien ; le délai anti-rafale des règles borne les allers-retours. Le hub dit si
            // le mode est vraiment enregistré.
            Action::SetMode { mode } => {
                let (request, answer) = crate::cover_reply::register();
                ui.send(Event::HomeModeRequested {
                    mode: *mode,
                    rule: rule.name.clone(),
                    request,
                });
                let why = match tokio::time::timeout(cover_reply_wait(), answer).await {
                    Ok(Ok(Ok(()))) => None,
                    Ok(Ok(Err(failure))) => Some(failure.why),
                    Ok(Err(_)) => Some("Ostal Server s'arrête".to_string()),
                    Err(_) => {
                        drop(crate::cover_reply::take(request));
                        Some("pas de réponse à temps".to_string())
                    }
                };
                match why {
                    None => Ok(format!("mode : {}", mode.label())),
                    Some(why) => {
                        ui.send(notice(
                            "Mode non changé",
                            format!(
                                "Règle « {} » : la maison n'est pas passée en mode {} ({why}).",
                                rule.name,
                                mode.label()
                            ),
                            now_unix(),
                        ));
                        Err(anyhow::anyhow!("mode {} non changé : {why}", mode.label()))
                    }
                }
            }
            Action::Unknown => Err(anyhow::anyhow!("action inconnue de ce serveur")),
            Action::Delay { seconds } => {
                wait = Some((*seconds).min(MAX_DELAY_S));
                break;
            }
        };
        match result {
            Ok(line) => job.lines.push(line),
            Err(e) => {
                job.ok = false;
                job.lines.push(format!("échec : {e:#}"));
            }
        }
    }
    if !retries.is_empty() {
        failures.extend(retry_orders(retries, actuator.as_ref(), &watch, &mut job).await);
    }
    orders_failed(&ui, &rule, &failures);
    if let Some(seconds) = wait {
        return Some((job, seconds));
    }
    if rule.actions.is_empty() {
        job.lines.push("aucune action".into());
    }
    ui.send(job.report(now_unix()));
    None
}

pub enum EngineCommand {
    SetRules(Vec<Rule>),
    Test(u64),
    /// Le mode de la maison a changé : peut déclencher des règles.
    Mode(HomeMode, ModeSource),
    /// Un passage détecté sur une caméra vient de se terminer (ticket n° 18).
    /// `true` : début du passage ; `false` : classe nouvelle en cours de passage. Le dernier
    /// booléen : une description va arriver (les règles qui l'emploient attendent).
    /// Le dernier booléen : une description va arriver ; l'avant-dernier : les visages vont être
    /// reconnus (les règles qui les emploient attendent).
    Detection(Box<protocol::wire::DetectionEventView>, bool, bool, bool),
    /// La description d'un passage est arrivée, ou ne viendra pas.
    Described(Box<protocol::wire::DetectionEventView>),
    /// Les visages d'un passage sont reconnus, ou ne le seront pas, avec le nom de chacun.
    Faces(Box<protocol::wire::DetectionEventView>, Vec<String>),
    /// La fiche ou l'état d'un appareil d'extension (volet Somfy), que le backend ne connaît pas.
    Device(Box<Event>),
}

/// Lance le moteur dans le runtime courant.
/// `events` : copie des événements du backend ; ceux qui y sont déjà viennent de l'historique et ne
/// déclenchent rien. `ui` : envoi vers l'interface, sans copie. `state` : où garder l'état des règles
/// ([`STATE_FILE`]), `None` pour ne rien écrire. La tâche finit quand `commands` se ferme.
pub fn spawn(
    rules: Vec<Rule>,
    mode: HomeMode,
    mut events: mpsc::UnboundedReceiver<Event>,
    mut commands: mpsc::UnboundedReceiver<EngineCommand>,
    ui: EventSink,
    actuator: Arc<dyn Actuator>,
    state: Option<PathBuf>,
) -> tokio::task::JoinHandle<()> {
    let mut engine = Engine::new(rules);
    // Le mode enregistré, tel que le hub l'a lu : retenu sans rien déclencher.
    engine.init_mode(mode);
    while let Ok(event) = events.try_recv() {
        engine.replay(&event);
    }
    let (file, problem) = state.as_deref().map(saved::load).unwrap_or_default();
    if let Some(line) = problem {
        log::error!("{line}");
        ui.send(Event::Info(line));
    }
    engine.restore(file, &Clock::local());
    let mut keeper = Keeper::new(state);
    tokio::spawn(async move {
        let shared = Arc::new(std::sync::Mutex::new(engine));
        let engine_of = || shared.lock().unwrap_or_else(|p| p.into_inner());
        // Les étapes finies, rendues par leurs tâches.
        let (done_tx, mut done_rx) = mpsc::unbounded_channel();
        // Le premier battement laisse arriver les fiches des appareils : aucune suite ni aucun
        // rattrapage avant lui.
        let mut tick_at = tokio::time::Instant::now() + TICK;
        let mut started = false;
        loop {
            let mut step = Step::default();
            let mut trial = false;
            // Le prochain battement, ou l'échéance d'une attente si elle vient avant.
            let due = engine_of().next_due().filter(|_| started);
            let wake = due.map_or(tick_at, |due| {
                let left = (due - now_unix()).clamp(0.0, TICK.as_secs_f64());
                tick_at.min(tokio::time::Instant::now() + Duration::from_secs_f64(left))
            });
            let firings = tokio::select! {
                ev = events.recv() => match ev {
                    Some(ev) => engine_of().on_event(&ev, &Clock::local()),
                    None => break,
                },
                cmd = commands.recv() => match cmd {
                    Some(EngineCommand::SetRules(rules)) => { engine_of().set_rules(rules, now_unix()); Vec::new() }
                    Some(EngineCommand::Mode(mode, source)) => engine_of().on_mode(mode, &source, &Clock::local()),
                    Some(EngineCommand::Detection(event, opening, awaiting, faces)) => engine_of().on_detection_with(&event, opening, awaiting, faces, &Clock::local()),
                    Some(EngineCommand::Faces(event, who)) => engine_of().on_faces(&event, &who, &Clock::local()),
                    Some(EngineCommand::Described(event)) => engine_of().on_described(&event, &Clock::local()),
                    Some(EngineCommand::Device(event)) => engine_of().on_event(&event, &Clock::local()),
                    Some(EngineCommand::Test(id)) => {
                        trial = true;
                        engine_of()
                            .rule(id)
                            .cloned()
                            .map(|rule| Firing { rule, device: "test".into(), value: "test".into(), time: Clock::local().hhmm(), description: "Une personne se tient devant la porte.".into(), niveau: "suspect".into(), who: "Anna".into(), source: "test".into(), passage: None, note: String::new() })
                            .into_iter()
                            .collect()
                    }
                    None => break,
                },
                Some((rule_id, outcome)) = done_rx.recv() => {
                    engine_of().segment_done(rule_id, outcome, &Clock::local(), &mut step);
                    Vec::new()
                }
                _ = tokio::time::sleep_until(wake) => {
                    started = true;
                    let mut engine = engine_of();
                    engine.due_runs(&Clock::local(), &mut step);
                    if tokio::time::Instant::now() < tick_at {
                        Vec::new()
                    } else {
                        tick_at = tokio::time::Instant::now() + TICK;
                        let firings = engine.on_tick(&Clock::local());
                        engine.flush_alerts(&Clock::local(), &mut step);
                        firings
                    }
                }
            };
            for firing in firings {
                engine_of().submit(firing, trial, &Clock::local(), &mut step);
            }
            // L'état d'abord, les actions ensuite : un arrêt brutal ne les fait pas refaire.
            let dirty = engine_of().dirty;
            if keeper.is_due(dirty, now_unix()) {
                let shared = Arc::clone(&shared);
                let saving = tokio::task::spawn_blocking(move || {
                    let problem = keeper.save(&shared, now_unix(), false);
                    (keeper, problem)
                });
                let problem;
                (keeper, problem) = match saving.await {
                    Ok(saved) => saved,
                    Err(e) => {
                        log::error!("écriture de {STATE_FILE} : {e}");
                        return;
                    }
                };
                if let Some(line) = problem {
                    ui.send(Event::Info(line));
                }
            }
            for event in step.events {
                ui.send(event);
            }
            for job in step.launch {
                let (names, lights) = engine_of().names_and_lights();
                let watch = Watch {
                    engine: Some(Arc::clone(&shared)),
                    trial: job.trial,
                };
                let rule_id = job.firing.rule.id;
                let segment = run(job, actuator.clone(), ui.clone(), names, lights, watch);
                let done = done_tx.clone();
                tokio::spawn(async move {
                    use futures_util::FutureExt;
                    // Une panique ne doit pas laisser la règle « occupée » pour toujours.
                    let outcome = std::panic::AssertUnwindSafe(segment)
                        .catch_unwind()
                        .await
                        .unwrap_or_else(|_| {
                            log::error!("règle {rule_id} : exécution en panique, abandonnée");
                            None
                        });
                    let _ = done.send((rule_id, outcome));
                });
            }
        }
        // Arrêt : les petits changements qui attendaient leur minute.
        keeper.save(&shared, now_unix(), true);
    })
}

#[cfg(test)]
mod tests {
    use super::tests_fiabilite::run_to_end;
    use super::*;
    use crate::events::NodeInfo;

    #[test]
    fn the_webhook_call_is_quoted_and_never_reads_files() {
        let config = webhook_config("http://127.0.0.1/?a=\"b", "@/etc/hosts\nurl = \"x\"").unwrap();
        // Une ligne par réglage : ni l'adresse ni le corps ne peuvent en ajouter une.
        assert_eq!(
            config.lines().collect::<Vec<_>>(),
            [
                r#"url = "http://127.0.0.1/?a=\"b""#,
                r#"request = "POST""#,
                r#"header = "Content-Type: text/plain""#,
                r#"header = "Expect:""#,
                r#"data-raw = "@/etc/hosts\nurl = \"x\"""#,
            ]
        );
        let get = webhook_config("http://a/", "").unwrap();
        assert!(get.contains("request = \"GET\"") && !get.contains("data"));
        assert!(webhook_config("http://a/", "{\"a\":1}")
            .unwrap()
            .contains("application/json"));
        assert!(webhook_config("http://a/", "\u{0}").is_none());
        assert!(!is_webhook_url("http://a/ -K /etc/passwd"));
        assert!(!is_webhook_url("-K http://a/"));
        assert!(!is_webhook_url("file:///etc/passwd"));
        assert!(!is_webhook_url("http://a/\nb"));
        assert!(!is_webhook_url("http://a/\u{0}b"));
        assert!(is_webhook_url("https://exemple.fr/a?b=1"));
    }

    /// Un corps qui commence par `@` part tel quel : curl ne lit pas le fichier désigné.
    #[test]
    fn webhook_body_starting_with_at_is_sent_literally() {
        use std::io::{Read, Write};
        let dir = std::env::temp_dir().join(format!("mhd-webhook-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let secret = dir.join("secret.txt");
        std::fs::write(&secret, "CONTENU-SECRET-DU-MAC").unwrap();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(std::time::Duration::from_secs(5)))
                .unwrap();
            let mut received = Vec::new();
            let mut buf = [0u8; 4096];
            while let Ok(n) = stream.read(&mut buf) {
                if n == 0 {
                    break;
                }
                received.extend_from_slice(&buf[..n]);
                if String::from_utf8_lossy(&received).contains("@/") && received.ends_with(b"txt") {
                    break;
                }
            }
            let _ = stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            String::from_utf8_lossy(&received).into_owned()
        });
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let body = format!("@{}", secret.display());
        let code = runtime
            .block_on(webhook(format!("http://127.0.0.1:{port}/"), body.clone()))
            .unwrap();
        assert_eq!(code, "200");
        let request = server.join().unwrap();
        assert!(request.contains(&body), "{request}");
        assert!(!request.contains("CONTENU-SECRET-DU-MAC"), "{request}");
        let _ = std::fs::remove_dir_all(dir);
    }

    fn clock(now: f64, minute_of_day: u32) -> Clock {
        Clock {
            now,
            day: 3, // un mercredi
            minute_of_day,
            instant: |_, _| f64::NAN,
        }
    }

    fn rule(id: u64, trigger: Trigger) -> Rule {
        Rule {
            cooldown_s: 0,
            ..Rule {
                trigger,
                ..Rule::new(id)
            }
        }
    }

    fn open(node_id: u64, value: bool, at: f64) -> Event {
        Event::State {
            node_id,
            kind: StateKind::Open,
            value,
            at,
        }
    }

    fn temp(node_id: u64, value: f64, at: f64) -> Event {
        Event::Measurement {
            node_id,
            kind: MeasureKind::Temperature,
            value,
            at,
        }
    }

    #[test]
    fn contact_fires_on_edges_only() {
        let mut e = Engine::new(vec![rule(
            1,
            Trigger::Contact {
                node_id: 7,
                open: true,
            },
        )]);
        e.on_event(
            &Event::Node(NodeInfo {
                node_id: 7,
                name: "Porte".into(),
                ..Default::default()
            }),
            &clock(0.0, 0),
        );
        // Première valeur : initialisation, pas de front.
        assert!(e
            .on_event(&open(7, true, 100.0), &clock(100.0, 0))
            .is_empty());
        assert!(e
            .on_event(&open(7, false, 110.0), &clock(110.0, 0))
            .is_empty());
        let fired = e.on_event(&open(7, true, 120.0), &clock(120.0, 0));
        assert_eq!(fired.len(), 1);
        assert_eq!(
            (fired[0].device.as_str(), fired[0].value.as_str()),
            ("Porte", "ouverte")
        );
        // Même valeur répétée (rapport de souscription) : rien.
        assert!(e
            .on_event(&open(7, true, 130.0), &clock(130.0, 0))
            .is_empty());
    }

    /// Écrit dans docs/automatisations.md : l'état trouvé au retour est comparé au dernier connu.
    #[test]
    fn a_door_opened_while_the_server_was_stopped_fires_at_its_return() {
        let door = Trigger::Contact {
            node_id: 7,
            open: true,
        };
        let mut e = Engine::new(vec![rule(1, door)]);
        e.replay(&open(7, false, 100.0));
        assert!(e
            .on_event(&open(7, false, 5_000.0), &clock(5_000.0, 0))
            .is_empty());
        let mut e = Engine::new(e.rules.clone());
        e.replay(&open(7, false, 100.0));
        assert_eq!(
            e.on_event(&open(7, true, 5_000.0), &clock(5_000.0, 0))
                .len(),
            1
        );
    }

    #[test]
    fn stale_events_do_not_fire() {
        let mut e = Engine::new(vec![rule(
            1,
            Trigger::Contact {
                node_id: 7,
                open: true,
            },
        )]);
        e.on_event(&open(7, false, 0.0), &clock(1000.0, 0));
        assert!(
            e.on_event(&open(7, true, 10.0), &clock(1000.0, 0))
                .is_empty(),
            "relecture de l'historique"
        );
        // L'état a quand même été mis à jour.
        assert_eq!(e.nodes[&7].open, Some(true));
    }

    #[test]
    fn threshold_with_duration_fires_once_per_period() {
        let trig = Trigger::Threshold {
            node_id: 3,
            measure: MeasureKind::Temperature,
            above: true,
            value: 26.0,
            for_s: 60,
        };
        let mut e = Engine::new(vec![rule(1, trig)]);
        assert!(
            e.on_event(&temp(3, 27.0, 1000.0), &clock(1000.0, 0))
                .is_empty(),
            "pas encore 60 s"
        );
        assert!(e.on_tick(&clock(1030.0, 0)).is_empty());
        assert_eq!(
            e.on_tick(&clock(1061.0, 0)).len(),
            1,
            "60 s au-dessus : déclenche"
        );
        assert!(
            e.on_tick(&clock(1100.0, 0)).is_empty(),
            "une seule fois par période"
        );
        assert!(e
            .on_event(&temp(3, 25.0, 1200.0), &clock(1200.0, 0))
            .is_empty());
        e.on_event(&temp(3, 26.5, 1300.0), &clock(1300.0, 0));
        assert_eq!(e.on_tick(&clock(1361.0, 0)).len(), 1, "nouvelle période");
    }

    #[test]
    fn threshold_without_duration_and_below() {
        let trig = Trigger::Threshold {
            node_id: 3,
            measure: MeasureKind::Battery,
            above: false,
            value: 20.0,
            for_s: 0,
        };
        let mut e = Engine::new(vec![rule(1, trig)]);
        let ev = |v: f64, t: f64| Event::Measurement {
            node_id: 3,
            kind: MeasureKind::Battery,
            value: v,
            at: t,
        };
        assert!(e.on_event(&ev(50.0, 10.0), &clock(10.0, 0)).is_empty());
        let fired = e.on_event(&ev(15.0, 20.0), &clock(20.0, 0));
        assert_eq!(fired[0].value, "15 %");
    }

    #[test]
    fn conditions_and_cooldown() {
        let mut r = rule(
            1,
            Trigger::Contact {
                node_id: 7,
                open: true,
            },
        );
        r.conditions = vec![Condition::TimeBetween {
            from: (22, 0),
            to: (7, 0),
        }];
        r.cooldown_s = 300;
        let mut e = Engine::new(vec![r]);
        e.on_event(&open(7, false, 0.0), &clock(0.0, 0));
        assert!(
            e.on_event(&open(7, true, 10.0), &clock(10.0, 12 * 60))
                .is_empty(),
            "midi : hors plage"
        );
        e.on_event(&open(7, false, 20.0), &clock(20.0, 23 * 60));
        assert_eq!(
            e.on_event(&open(7, true, 30.0), &clock(30.0, 23 * 60))
                .len(),
            1,
            "23 h : dans la plage"
        );
        e.on_event(&open(7, false, 40.0), &clock(40.0, 23 * 60));
        assert!(
            e.on_event(&open(7, true, 50.0), &clock(50.0, 23 * 60))
                .is_empty(),
            "anti-rafale"
        );
        e.on_event(&open(7, false, 400.0), &clock(400.0, 2 * 60));
        assert_eq!(
            e.on_event(&open(7, true, 410.0), &clock(410.0, 2 * 60))
                .len(),
            1,
            "2 h du matin, après 300 s"
        );
    }

    #[test]
    fn unreachable_for_duration() {
        let mut e = Engine::new(vec![rule(
            1,
            Trigger::Unreachable {
                node_id: 5,
                for_s: 600,
            },
        )]);
        let st = |s: NodeStatus| Event::Status {
            node_id: 5,
            status: s,
        };
        e.on_event(
            &st(NodeStatus::Unreachable {
                error: "x".into(),
                retry_in_s: 5,
            }),
            &clock(0.0, 0),
        );
        assert!(e.on_tick(&clock(300.0, 0)).is_empty());
        assert_eq!(e.on_tick(&clock(601.0, 0)).len(), 1);
        assert!(e.on_tick(&clock(1200.0, 0)).is_empty());
        e.on_event(&st(NodeStatus::Online), &clock(1300.0, 0));
        e.on_event(
            &st(NodeStatus::Unreachable {
                error: "x".into(),
                retry_in_s: 5,
            }),
            &clock(1400.0, 0),
        );
        assert_eq!(e.on_tick(&clock(2001.0, 0)).len(), 1);
    }

    #[test]
    fn disabled_rule_never_fires() {
        let mut r = rule(
            1,
            Trigger::Contact {
                node_id: 7,
                open: true,
            },
        );
        r.enabled = false;
        let mut e = Engine::new(vec![r]);
        e.on_event(&open(7, false, 0.0), &clock(0.0, 0));
        assert!(e.on_event(&open(7, true, 1.0), &clock(1.0, 0)).is_empty());
    }

    #[test]
    fn template_rendering() {
        let f = Firing {
            rule: Rule::new(1),
            device: "Porte d'entrée".into(),
            value: "ouverte".into(),
            time: "22:14".into(),
            description: "Un livreur dépose un colis.".into(),
            niveau: "normal".into(),
            who: "Anna".into(),
            source: "raccourci iPhone".into(),
            passage: None,
            note: String::new(),
        };
        assert_eq!(
            render("{appareil} {valeur} à {heure} ({regle})", &f),
            "Porte d'entrée ouverte à 22:14 (Nouvelle règle)"
        );
        assert_eq!(
            render("[{niveau}] {description}", &f),
            "[normal] Un livreur dépose un colis."
        );
        assert_eq!(render("Mode ({source})", &f), "Mode (raccourci iPhone)");
        // Dans une adresse, seules les valeurs sont encodées.
        assert_eq!(
            render_url("https://exemple.fr/a%20b?q={appareil}&h={heure}#x", &f),
            "https://exemple.fr/a%20b?q=Porte%20d%27entr%C3%A9e&h=22%3A14#x"
        );
    }

    #[test]
    fn json_round_trip() {
        let mut set = RuleSet::default();
        let mut r = Rule::new(set.next_id());
        r.trigger = Trigger::Threshold {
            node_id: 1,
            measure: MeasureKind::Power,
            above: true,
            value: 50.0,
            for_s: 600,
        };
        r.conditions.push(Condition::Switch {
            node_id: 2,
            on: true,
        });
        r.actions.push(Action::SetOnOff {
            node_id: 2,
            command: OnOffCommand::Off,
        });
        r.actions.push(Action::Webhook {
            url: "https://example.org/x".into(),
            body: String::new(),
        });
        r.actions.push(Action::SetCover {
            node_id: 3,
            command: CoverCommand::Position(40),
        });
        set.rules.push(r);
        let text = serde_json::to_string(&set).unwrap();
        assert!(text.contains("\"type\":\"Threshold\""));
        assert!(text.contains("\"Position\":40"), "{text}");
        assert_eq!(serde_json::from_str::<RuleSet>(&text).unwrap(), set);
        assert_eq!(set.next_id(), 2);
    }

    #[test]
    fn mode_trigger_fires_on_a_change_only() {
        let mut e = Engine::new(vec![
            rule(
                1,
                Trigger::Mode {
                    to: HomeMode::Absent,
                },
            ),
            rule(2, Trigger::Mode { to: HomeMode::Nuit }),
        ]);
        // Le mode du démarrage n'est pas un changement, même s'il correspond à une règle.
        e.init_mode(HomeMode::Absent);
        assert!(e
            .on_mode(HomeMode::Absent, &ModeSource::Other, &clock(10.0, 0))
            .is_empty());
        let fired = e.on_mode(HomeMode::Nuit, &ModeSource::Shortcut, &clock(20.0, 600));
        assert_eq!(fired.len(), 1);
        assert_eq!(fired[0].rule.id, 2);
        assert_eq!(fired[0].value, "Nuit", "{{valeur}} est le libellé du mode");
        assert_eq!(
            fired[0].source, "raccourci iPhone",
            "{{source}} dit d'où vient le mode"
        );
        assert_eq!(fired[0].time, "10:00");
        // Redemander le mode actuel : rien.
        assert!(e
            .on_mode(HomeMode::Nuit, &ModeSource::Other, &clock(30.0, 0))
            .is_empty());
        let back = e.on_mode(HomeMode::Absent, &ModeSource::Other, &clock(40.0, 0));
        assert_eq!(back.iter().map(|f| f.rule.id).collect::<Vec<_>>(), [1]);
    }

    #[test]
    fn detection_trigger_matches_camera_and_classes_with_the_mode_condition() {
        use protocol::wire::{DetectedClass, DetectionEventView};
        let event = |camera: u64, classes: Vec<DetectedClass>| DetectionEventView {
            id: format!("1-{camera}"),
            camera_id: camera,
            camera_name: "Allée".into(),
            classes,
            score: 0.9,
            start: 1.0,
            end: 2.0,
            has_clip: true,
            clip_s: 20.0,
            in_progress: false,
            description: None,
            niveau: None,
            faces: Vec::new(),
        };
        let mut person_on_9 = rule(
            1,
            Trigger::Detection {
                camera_id: Some(9),
                classes: vec![DetectedClass::Personne],
                faces: None,
            },
        );
        person_on_9.conditions = vec![Condition::Mode {
            is: vec![HomeMode::Absent],
        }];
        let any = rule(
            2,
            Trigger::Detection {
                camera_id: None,
                classes: Vec::new(),
                faces: None,
            },
        );
        let mut e = Engine::new(vec![person_on_9, any]);
        e.init_mode(HomeMode::Absent);
        // Un chien puis une personne : la règle 1 nomme la classe qu'elle suit.
        let fired = e.on_detection(
            &event(9, vec![DetectedClass::Chien, DetectedClass::Personne]),
            true,
            false,
            &clock(100.0, 0),
        );
        assert_eq!(fired.len(), 2);
        let one = fired.iter().find(|f| f.rule.id == 1).unwrap();
        assert_eq!(
            (one.device.as_str(), one.value.as_str()),
            ("Allée", "personne")
        );
        let two = fired.iter().find(|f| f.rule.id == 2).unwrap();
        assert_eq!(two.value, "chien", "la classe la plus sûre");
        // Autre caméra, ou autre classe : seule la règle « toutes » part (après l'anti-rafale).
        let fired = e.on_detection(
            &event(8, vec![DetectedClass::Personne]),
            true,
            false,
            &clock(500.0, 0),
        );
        assert_eq!(fired.iter().map(|f| f.rule.id).collect::<Vec<_>>(), [2]);
        let fired = e.on_detection(
            &event(9, vec![DetectedClass::Chat]),
            true,
            false,
            &clock(900.0, 0),
        );
        assert_eq!(fired.iter().map(|f| f.rule.id).collect::<Vec<_>>(), [2]);
        // En cours de passage, une classe nouvelle (la personne après le chien) : seules les règles
        // qui la suivent partent, pas la règle « toutes classes » (déjà partie à l'ouverture).
        e.on_mode(HomeMode::Absent, &ModeSource::Other, &clock(950.0, 0));
        let fired = e.on_detection(
            &event(9, vec![DetectedClass::Personne]),
            false,
            false,
            &clock(1500.0, 0),
        );
        assert_eq!(fired.iter().map(|f| f.rule.id).collect::<Vec<_>>(), [1]);
        // Présent : la condition de mode retient la règle 1.
        e.on_mode(HomeMode::Present, &ModeSource::Other, &clock(1000.0, 0));
        let fired = e.on_detection(
            &event(9, vec![DetectedClass::Personne]),
            true,
            false,
            &clock(2000.0, 0),
        );
        assert_eq!(fired.iter().map(|f| f.rule.id).collect::<Vec<_>>(), [2]);
        // Le JSON de la règle (identifiant de caméra en texte sur le fil).
        let text = serde_json::to_string(&protocol::wire::TextIds(RuleSet {
            version: 1,
            rules: vec![rule(
                3,
                Trigger::Detection {
                    camera_id: Some(u64::MAX - 5),
                    classes: vec![DetectedClass::Vehicule],
                    faces: None,
                },
            )],
        }))
        .unwrap();
        assert!(text.contains("\"type\":\"Detection\""), "{text}");
        assert!(
            text.contains(&format!("\"camera_id\":\"{}\"", u64::MAX - 5)),
            "{text}"
        );
        assert!(text.contains("\"classes\":[\"vehicule\"]"), "{text}");
        let back: protocol::wire::TextIds<RuleSet> = serde_json::from_str(&text).unwrap();
        assert!(matches!(
            back.0.rules[0].trigger,
            Trigger::Detection { camera_id: Some(id), .. } if id == u64::MAX - 5
        ));
    }

    #[test]
    fn a_rule_using_the_description_waits_for_it() {
        use protocol::wire::{DetectedClass, DetectionEventView};
        let mut event = DetectionEventView {
            id: "1-9".into(),
            camera_id: 9,
            camera_name: "Allée".into(),
            classes: vec![DetectedClass::Personne],
            score: 0.9,
            start: 1.0,
            end: 2.0,
            has_clip: false,
            clip_s: 0.0,
            in_progress: true,
            description: None,
            niveau: None,
            faces: Vec::new(),
        };
        let trigger = || Trigger::Detection {
            camera_id: None,
            classes: Vec::new(),
            faces: None,
        };
        let mut plain = rule(1, trigger());
        plain.actions = vec![Action::Notify {
            title: "{regle}".into(),
            message: "{valeur}".into(),
        }];
        let mut described = rule(2, trigger());
        described.actions = vec![Action::Notify {
            title: "{regle}".into(),
            message: "{niveau} : {description}".into(),
        }];
        assert!(!plain.uses_description() && described.uses_description());
        let mut e = Engine::new(vec![plain, described]);
        // Une description va arriver : seule la règle qui ne l'emploie pas part à l'ouverture.
        let fired = e.on_detection(&event, true, true, &clock(10.0, 0));
        assert_eq!(fired.iter().map(|f| f.rule.id).collect::<Vec<_>>(), [1]);
        // Elle arrive : l'autre part, avec la phrase et le niveau en mots ; l'autre ne repart pas.
        event.description = Some("Un livreur dépose un colis.".into());
        event.niveau = Some(1);
        let fired = e.on_described(&event, &clock(20.0, 0));
        assert_eq!(fired.len(), 1);
        assert_eq!(fired[0].rule.id, 2);
        assert_eq!(fired[0].description, "Un livreur dépose un colis.");
        assert_eq!(fired[0].niveau, "suspect");
        // Pas de description (refus, plafond) : elle part quand même, avec des variables vides.
        let mut e = Engine::new(vec![rule(3, trigger())]);
        e.rules[0].actions = vec![Action::Notify {
            title: "t".into(),
            message: "{description}".into(),
        }];
        event.description = None;
        event.niveau = None;
        assert!(e
            .on_detection(&event, true, true, &clock(10.0, 0))
            .is_empty());
        let fired = e.on_described(&event, &clock(30.0, 0));
        assert_eq!((fired.len(), fired[0].description.as_str()), (1, ""));
        // Une classe nouvelle en cours de passage (la règle suit la personne, le passage a commencé
        // par un chien) : elle attend aussi la description, et ne part qu'une fois.
        let mut follows_person = rule(
            4,
            Trigger::Detection {
                camera_id: None,
                classes: vec![DetectedClass::Personne],
                faces: None,
            },
        );
        follows_person.actions = vec![Action::Notify {
            title: "t".into(),
            message: "{description}".into(),
        }];
        let mut e = Engine::new(vec![follows_person]);
        let mut dog = event.clone();
        dog.classes = vec![DetectedClass::Chien];
        assert!(e.on_detection(&dog, true, true, &clock(10.0, 0)).is_empty());
        let mut person = event.clone();
        person.classes = vec![DetectedClass::Personne];
        assert!(e
            .on_detection(&person, false, true, &clock(15.0, 0))
            .is_empty());
        let mut done = event.clone();
        done.classes = vec![DetectedClass::Chien, DetectedClass::Personne];
        done.description = Some("Un chien puis son maître.".into());
        done.niveau = Some(0);
        let fired = e.on_described(&done, &clock(20.0, 0));
        assert_eq!(fired.len(), 1, "une seule fois");
        assert_eq!(fired[0].description, "Un chien puis son maître.");
        assert_eq!(fired[0].niveau, "normal");
        // Sans description attendue, la classe nouvelle fait partir la règle tout de suite.
        let mut e = Engine::new(vec![e.rules[0].clone()]);
        assert_eq!(
            e.on_detection(&person, false, false, &clock(10.0, 0)).len(),
            1
        );
        // Aucune description attendue : la règle part tout de suite, comme avant.
        let mut e = Engine::new(vec![e.rules[0].clone()]);
        assert_eq!(
            e.on_detection(&event, true, false, &clock(10.0, 0)).len(),
            1
        );
    }

    #[test]
    fn mode_condition_accepts_any_listed_mode() {
        let mut door = rule(
            1,
            Trigger::Contact {
                node_id: 7,
                open: true,
            },
        );
        door.conditions = vec![Condition::Mode {
            is: vec![HomeMode::Absent, HomeMode::Vacances],
        }];
        let mut e = Engine::new(vec![door]);
        let fire = |e: &mut Engine, at: f64| {
            e.on_event(&open(7, false, at), &clock(at, 0));
            e.on_event(&open(7, true, at + 1.0), &clock(at + 1.0, 0))
        };
        e.on_event(&open(7, false, 1.0), &clock(1.0, 0));
        // Présent (défaut) : la condition échoue.
        assert!(fire(&mut e, 100.0).is_empty());
        e.on_mode(HomeMode::Vacances, &ModeSource::Other, &clock(200.0, 0));
        assert_eq!(fire(&mut e, 300.0).len(), 1);
        e.on_mode(HomeMode::Nuit, &ModeSource::Other, &clock(400.0, 0));
        assert!(fire(&mut e, 500.0).is_empty());
        e.on_mode(HomeMode::Absent, &ModeSource::Other, &clock(600.0, 0));
        assert_eq!(fire(&mut e, 700.0).len(), 1);
    }

    struct NoActuator;

    impl Actuator for NoActuator {
        fn orders(&self) -> &Orders {
            static NONE: std::sync::LazyLock<Orders> = std::sync::LazyLock::new(Orders::default);
            &NONE
        }
        fn set_on_off(&self, _: u64, _: OnOffCommand) -> BoxFuture<'_, Result<()>> {
            Box::pin(async { Ok(()) })
        }
        fn set_cover(&self, _: u64, _: CoverCommand) -> BoxFuture<'_, Result<()>> {
            Box::pin(async { Ok(()) })
        }
    }

    /// #39 : après une attente, une règle désactivée, supprimée ou modifiée, ou dont une condition
    /// ne tient plus (le mode a changé), ne fait plus la suite.
    #[tokio::test]
    async fn a_rule_changed_during_its_wait_stops_there() {
        let mut rule = Rule::new(7);
        rule.name = "Volets 30 min après la porte".into();
        rule.conditions = vec![
            Condition::Mode {
                is: vec![HomeMode::Absent],
            },
            // Vraie au départ ; une attente peut en sortir : jamais revue après l'attente.
            Condition::TimeBetween {
                from: (0, 0),
                to: (0, 0),
            },
        ];
        rule.actions = vec![
            Action::Delay { seconds: 0 },
            Action::Notify {
                title: "suite".into(),
                message: "suite".into(),
            },
        ];
        let firing = |rule: &Rule| Firing {
            rule: rule.clone(),
            device: String::new(),
            value: String::new(),
            time: "12:00".into(),
            description: String::new(),
            niveau: String::new(),
            who: String::new(),
            source: String::new(),
            passage: None,
            note: String::new(),
        };
        // Ce que le moteur tient pendant l'attente → ce que le journal de la règle doit dire.
        let mut disabled = rule.clone();
        disabled.enabled = false;
        let mut edited = rule.clone();
        edited.name = "Autre nom".into();
        let cases: Vec<(Vec<Rule>, HomeMode, bool, Option<&str>)> = vec![
            (vec![rule.clone()], HomeMode::Absent, false, None),
            (
                vec![disabled.clone()],
                HomeMode::Absent,
                false,
                Some("désactivée"),
            ),
            (vec![], HomeMode::Absent, false, Some("supprimée")),
            (vec![edited], HomeMode::Absent, false, Some("modifiée")),
            (
                vec![rule.clone()],
                HomeMode::Present,
                false,
                Some("changé de mode"),
            ),
            // « Essayer la règle » : ni l'interrupteur ni les conditions.
            (vec![disabled], HomeMode::Present, true, None),
        ];
        for (rules, mode, trial, stop) in cases {
            // Un essai part de la règle telle qu'elle est (désactivée ici).
            let started = if trial {
                rules[0].clone()
            } else {
                rule.clone()
            };
            let mut engine = Engine::new(rules);
            engine.init_mode(mode);
            let watch = Watch {
                engine: Some(Arc::new(std::sync::Mutex::new(engine))),
                trial,
            };
            let (tx, rx) = std::sync::mpsc::channel();
            run_to_end(
                firing(&started),
                Arc::new(NoActuator),
                EventSink::new(tx),
                HashMap::new(),
                HashSet::new(),
                watch,
            )
            .await;
            let events: Vec<Event> = rx.try_iter().collect();
            let notified = events
                .iter()
                .any(|e| matches!(e, Event::Notification { .. }));
            let detail = events
                .iter()
                .find_map(|e| match e {
                    Event::RuleRun { detail, ok, .. } => {
                        assert!(*ok, "{detail}");
                        Some(detail.clone())
                    }
                    _ => None,
                })
                .unwrap();
            match stop {
                None => assert!(notified && !detail.contains("arrêtée"), "{detail}"),
                Some(why) => {
                    assert!(!notified, "{detail}");
                    assert!(
                        detail.contains("arrêtée") && detail.contains(why),
                        "{detail}"
                    );
                }
            }
        }
    }

    /// Les actions de la règle changent souvent ses propres conditions : elles ne l'arrêtent pas.
    #[tokio::test]
    async fn a_rule_whose_own_actions_change_its_conditions_runs_to_the_end() {
        // « Si la lampe est éteinte : allumer, attendre, prévenir » (la lampe est allumée pendant
        // l'attente) ; « si Présent : passer en Nuit, attendre, prévenir » (le mode a changé).
        let mut lamp = Rule::new(8);
        lamp.conditions = vec![Condition::Switch {
            node_id: 4,
            on: false,
        }];
        lamp.actions = vec![
            Action::Delay { seconds: 0 },
            Action::Notify {
                title: "suite".into(),
                message: "suite".into(),
            },
        ];
        let mut night = Rule::new(9);
        night.conditions = vec![Condition::Mode {
            is: vec![HomeMode::Present],
        }];
        night.actions = vec![
            Action::SetMode {
                mode: HomeMode::Nuit,
            },
            Action::Delay { seconds: 0 },
            Action::Notify {
                title: "suite".into(),
                message: "suite".into(),
            },
        ];
        for rule in [lamp, night] {
            let mut engine = Engine::new(vec![rule.clone()]);
            engine.init_mode(HomeMode::Nuit);
            engine.on_event(
                &Event::State {
                    node_id: 4,
                    kind: StateKind::OnOff,
                    value: true,
                    at: now_unix(),
                },
                &Clock::local(),
            );
            let watch = Watch {
                engine: Some(Arc::new(std::sync::Mutex::new(engine))),
                trial: false,
            };
            let (tx, rx) = std::sync::mpsc::channel();
            run_to_end(
                Firing {
                    rule,
                    device: String::new(),
                    value: String::new(),
                    time: "12:00".into(),
                    description: String::new(),
                    niveau: String::new(),
                    who: String::new(),
                    source: String::new(),
                    passage: None,
                    note: String::new(),
                },
                Arc::new(NoActuator),
                EventSink::new(tx),
                HashMap::new(),
                HashSet::new(),
                watch,
            )
            .await;
            let events: Vec<Event> = rx.try_iter().collect();
            assert!(
                events
                    .iter()
                    .any(|e| matches!(e, Event::Notification { .. })),
                "{events:?}"
            );
        }
    }

    /// #40 : un volet Somfy commandé par une règle n'est « réussi » que si l'ordre est vraiment
    /// parti ; Somfy qui ne répond pas : un seul nouvel essai, puis l'échec est dit et notifié.
    #[tokio::test]
    async fn an_extension_cover_rule_waits_for_the_real_result_and_retries_once() {
        use crate::cover_reply::{self, Failure};
        let shutter = protocol::events::EXTENSION_ID_MIN + 5;
        let mut rule = Rule::new(3);
        rule.name = "Volets du soir".into();
        rule.actions = vec![Action::SetCover {
            node_id: shutter,
            command: CoverCommand::Close,
        }];
        let unreachable = || {
            Some(Err(Failure {
                why: "Somfy ne répond pas".into(),
                retry: true,
            }))
        };
        let refused = || {
            Some(Err(Failure {
                why: "Somfy refuse l'identifiant ou le mot de passe".into(),
                retry: false,
            }))
        };
        // Les réponses successives de « l'extension » (`None` : l'ordre est abandonné) → la règle
        // a-t-elle réussi, combien d'ordres sont partis vers le hub, et ce que dit son journal.
        let cases: Vec<(Vec<Option<cover_reply::Outcome>>, bool, usize, &str)> = vec![
            (vec![Some(Ok(()))], true, 1, "Volet salon : fermer"),
            (
                vec![unreachable(), Some(Ok(()))],
                true,
                2,
                "Volet salon : fermer",
            ),
            (vec![unreachable(), unreachable()], false, 2, "second essai"),
            (vec![refused()], false, 1, "refuse"),
            (vec![None], false, 1, "abandonné"),
        ];
        for (answers, ok, sent, says) in cases {
            let (tx, rx) = std::sync::mpsc::channel::<Event>();
            // La pompe d'événements et l'extension : répondent dans l'ordre prévu.
            let pump = std::thread::spawn(move || {
                let mut answers = answers.into_iter();
                let mut seen = Vec::new();
                while let Ok(event) = rx.recv_timeout(Duration::from_secs(2)) {
                    if let Event::CoverRequested { request, .. } = &event {
                        let reply = cover_reply::take(*request);
                        match answers.next().flatten() {
                            Some(outcome) => cover_reply::answer(reply, outcome),
                            None => drop(reply),
                        }
                    }
                    let done = matches!(event, Event::RuleRun { .. });
                    seen.push(event);
                    if done {
                        break;
                    }
                }
                seen
            });
            let names = HashMap::from([(shutter, "Volet salon".to_string())]);
            run_to_end(
                Firing {
                    rule: rule.clone(),
                    device: String::new(),
                    value: String::new(),
                    time: "21:30".into(),
                    description: String::new(),
                    niveau: String::new(),
                    who: String::new(),
                    source: String::new(),
                    passage: None,
                    note: String::new(),
                },
                Arc::new(NoActuator),
                EventSink::new(tx),
                names,
                HashSet::new(),
                Watch::default(),
            )
            .await;
            let events = pump.join().unwrap();
            let requests = events
                .iter()
                .filter(|e| matches!(e, Event::CoverRequested { .. }))
                .count();
            assert_eq!(requests, sent, "{says}");
            let (run_ok, detail) = events
                .iter()
                .find_map(|e| match e {
                    Event::RuleRun { ok, detail, .. } => Some((*ok, detail.clone())),
                    _ => None,
                })
                .unwrap();
            assert_eq!(run_ok, ok, "{detail}");
            assert!(detail.contains(says), "{detail}");
            assert!(!detail.contains("demandé"), "{detail}");
            let notified = events.iter().any(
                |e| matches!(e, Event::Notification { title, .. } if title == "Volet non commandé"),
            );
            assert_eq!(notified, !ok, "{detail}");
        }
    }

    /// « Changer le mode » : l'action demande le mode au serveur (même chemin qu'une demande
    /// d'API) et le journal des règles le dit.
    #[tokio::test]
    async fn the_set_mode_action_asks_the_server_for_that_mode() {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut rule = Rule::new(1);
        rule.trigger = Trigger::Time {
            hour: 23,
            minute: 0,
            days: [true; 7],
        };
        rule.name = "Nuit à 23 h".into();
        rule.actions = vec![Action::SetMode {
            mode: HomeMode::Nuit,
        }];
        let firing = Firing {
            rule,
            device: String::new(),
            value: String::new(),
            time: "23:00".into(),
            description: String::new(),
            niveau: String::new(),
            who: String::new(),
            source: String::new(),
            passage: None,
            note: String::new(),
        };
        // La pompe d'événements : le hub enregistre le mode et répond.
        let pump = std::thread::spawn(move || {
            let events: Vec<Event> = rx
                .iter()
                .inspect(|e| {
                    if let Event::HomeModeRequested { request, .. } = e {
                        crate::cover_reply::answer(crate::cover_reply::take(*request), Ok(()));
                    }
                })
                .collect();
            events
        });
        run_to_end(
            firing,
            Arc::new(NoActuator),
            EventSink::new(tx),
            HashMap::new(),
            HashSet::new(),
            Watch::default(),
        )
        .await;
        let events = pump.join().unwrap();
        assert!(events
            .iter()
            .any(|e| matches!(e, Event::HomeModeRequested { mode: HomeMode::Nuit, rule, .. } if rule == "Nuit à 23 h")));
        assert!(events.iter().any(
            |e| matches!(e, Event::RuleRun { ok: true, detail, .. } if detail == "mode : Nuit")
        ));
    }

    /// Deux règles qui se renvoient le mode : la seconde est arrêtée par le délai anti-rafale de la
    /// première (60 s par défaut), pas de boucle.
    #[test]
    fn two_rules_bouncing_the_mode_are_stopped_by_the_cooldown() {
        let mut to_nuit = Rule::new(1);
        to_nuit.trigger = Trigger::Mode { to: HomeMode::Nuit };
        to_nuit.actions = vec![Action::SetMode {
            mode: HomeMode::Absent,
        }];
        let mut to_absent = Rule::new(2);
        to_absent.trigger = Trigger::Mode {
            to: HomeMode::Absent,
        };
        to_absent.actions = vec![Action::SetMode {
            mode: HomeMode::Nuit,
        }];
        let mut e = Engine::new(vec![to_nuit, to_absent]);
        // Présent → Nuit : la règle 1 part (et demandera Absent).
        let first = e.on_mode(HomeMode::Nuit, &ModeSource::Other, &clock(100.0, 0));
        assert_eq!(first.len(), 1);
        // Le serveur applique Absent : la règle 2 part (et demandera Nuit).
        let second = e.on_mode(HomeMode::Absent, &ModeSource::Other, &clock(100.5, 0));
        assert_eq!(second.len(), 1);
        // Nuit de nouveau : la règle 1 est encore dans son délai, rien ne part.
        assert!(e
            .on_mode(HomeMode::Nuit, &ModeSource::Other, &clock(101.0, 0))
            .is_empty());
        // Après le délai, elle repart (une fois, jamais en rafale).
        assert_eq!(
            e.on_mode(HomeMode::Absent, &ModeSource::Other, &clock(200.0, 0))
                .len(),
            1
        );
    }

    #[test]
    fn mode_rules_round_trip_in_json() {
        let mut r = Rule::new(1);
        r.trigger = Trigger::Mode { to: HomeMode::Nuit };
        r.conditions = vec![Condition::Mode {
            is: vec![HomeMode::Present],
        }];
        let text = serde_json::to_string(&r).unwrap();
        assert!(
            text.contains(r#""trigger":{"type":"Mode","to":"nuit"}"#),
            "{text}"
        );
        assert!(text.contains(r#""is":["present"]"#), "{text}");
        assert_eq!(serde_json::from_str::<Rule>(&text).unwrap(), r);
    }

    /// Visages : le filtre « qui » et `{qui}` (docs/reconnaissance-visages.md).
    mod faces {
        use super::*;
        use protocol::automation::FaceFilter;
        use protocol::wire::{DetectedClass, DetectionEventView, FaceMatch};

        fn passage(faces: &[Option<&str>]) -> DetectionEventView {
            DetectionEventView {
                id: "1000-1".into(),
                camera_id: 1,
                camera_name: "Entrée".into(),
                classes: vec![DetectedClass::Personne],
                score: 0.9,
                start: 1.0,
                end: 2.0,
                has_clip: false,
                clip_s: 0.0,
                in_progress: true,
                description: None,
                niveau: None,
                faces: faces
                    .iter()
                    .map(|p| FaceMatch {
                        person: p.map(str::to_string),
                        score: 0.6,
                        outside: false,
                    })
                    .collect(),
            }
        }

        fn filtered(id: u64, filter: Option<FaceFilter>, text: &str) -> Rule {
            let mut r = rule(
                id,
                Trigger::Detection {
                    camera_id: None,
                    classes: Vec::new(),
                    faces: filter,
                },
            );
            r.actions = vec![Action::Notify {
                title: "t".into(),
                message: text.into(),
            }];
            r
        }

        fn ids(fired: &[Firing]) -> Vec<u64> {
            fired.iter().map(|f| f.rule.id).collect()
        }

        #[test]
        fn the_filters_pick_unknown_house_or_one_person() {
            let anna = Some("anna");
            for (filter, faces, expected) in [
                (FaceFilter::Unknown, vec![], true),
                (FaceFilter::Unknown, vec![None], true),
                (FaceFilter::Unknown, vec![anna, None], true),
                (FaceFilter::Unknown, vec![anna], false),
                (FaceFilter::House, vec![], false),
                (FaceFilter::House, vec![anna], true),
                (FaceFilter::House, vec![anna, None], false),
                (
                    FaceFilter::Person {
                        person: "anna".into(),
                    },
                    vec![anna, None],
                    true,
                ),
                (
                    FaceFilter::Person {
                        person: "anna".into(),
                    },
                    vec![Some("hamdi")],
                    false,
                ),
                (
                    FaceFilter::Person {
                        person: "anna".into(),
                    },
                    vec![],
                    false,
                ),
            ] {
                let event = passage(&faces);
                assert_eq!(
                    filter.matches(&event.faces),
                    expected,
                    "{filter:?} sur {faces:?}"
                );
            }
        }

        #[test]
        fn only_rules_with_a_filter_or_who_wait_for_the_end_of_the_passage() {
            let plain = filtered(1, None, "{valeur}");
            let who = filtered(2, None, "{qui} est là");
            let house = filtered(3, Some(FaceFilter::House), "t");
            assert!(!plain.uses_faces() && who.uses_faces() && house.uses_faces());
            let mut e = Engine::new(vec![plain, who, house]);
            // La reconnaissance va analyser : seule la règle sans visages part à l'ouverture.
            let opening = passage(&[]);
            let fired = e.on_detection_with(&opening, true, false, true, &clock(10.0, 0));
            assert_eq!(ids(&fired), [1]);
            // Les visages arrivent : « {qui} » part (Anna) ; « quelqu'un de la maison » aussi ; la
            // règle sans visages ne repart pas.
            let done = passage(&[Some("anna")]);
            let fired = e.on_faces(&done, &["Anna".into()], &clock(20.0, 0));
            assert_eq!(ids(&fired), [2, 3]);
            assert_eq!(fired[0].who, "Anna");
            assert_eq!(render("{qui} est là", &fired[0]), "Anna est là");
            // Une seule fois : une seconde résolution ne fait rien.
            assert!(e
                .on_faces(&done, &["Anna".into()], &clock(21.0, 0))
                .is_empty());
        }

        #[test]
        fn unknown_and_several_names_and_no_face_are_written_out() {
            let who = filtered(1, Some(FaceFilter::Unknown), "{qui}");
            let mut e = Engine::new(vec![who]);
            e.on_detection_with(&passage(&[]), true, false, true, &clock(10.0, 0));
            let both = passage(&[Some("hamdi"), None, Some("hamdi")]);
            let fired = e.on_faces(
                &both,
                &["Hamdi".into(), "Inconnu".into(), "Hamdi".into()],
                &clock(20.0, 0),
            );
            assert_eq!(fired[0].who, "Hamdi, Inconnu", "chaque nom une fois");
            // Délai dépassé ou moteur absent : aucun visage ; « Inconnu » : dans le doute, la règle
            // « quelqu'un d'inconnu » part.
            let mut e = Engine::new(vec![filtered(2, Some(FaceFilter::Unknown), "{qui}")]);
            e.on_detection_with(&passage(&[]), true, false, true, &clock(10.0, 0));
            let fired = e.on_faces(&passage(&[]), &[], &clock(20.0, 0));
            assert_eq!((fired.len(), fired[0].who.as_str()), (1, "Inconnu"));
        }

        #[test]
        fn recognition_off_means_no_wait_at_all() {
            // Rien n'est attendu : une règle à filtre est évaluée tout de suite, sans visage (donc
            // « quelqu'un d'inconnu » part, « quelqu'un de la maison » non), et rien n'attend.
            let mut e = Engine::new(vec![
                filtered(1, Some(FaceFilter::Unknown), "{qui}"),
                filtered(2, Some(FaceFilter::House), "t"),
            ]);
            let fired = e.on_detection_with(&passage(&[]), true, false, false, &clock(10.0, 0));
            assert_eq!(ids(&fired), [1]);
            assert_eq!(fired[0].who, "Inconnu");
            // Et une résolution des visages que personne n'attendait ne fait rien.
            assert!(e.on_faces(&passage(&[]), &[], &clock(20.0, 0)).is_empty());
        }

        #[test]
        fn a_rule_using_the_description_and_the_faces_waits_for_both() {
            let mut r = filtered(1, Some(FaceFilter::House), "{description} {qui}");
            r.actions = vec![Action::Notify {
                title: "t".into(),
                message: "{description} {qui}".into(),
            }];
            let mut e = Engine::new(vec![r]);
            let mut event = passage(&[]);
            assert!(e
                .on_detection_with(&event, true, true, true, &clock(10.0, 0))
                .is_empty());
            event = passage(&[Some("anna")]);
            event.description = Some("Une personne.".into());
            // La description d'abord : la règle attend encore les visages.
            assert!(e.on_described(&event, &clock(20.0, 0)).is_empty());
            let fired = e.on_faces(&event, &["Anna".into()], &clock(21.0, 0));
            assert_eq!(fired.len(), 1);
            assert_eq!(
                render("{description} {qui}", &fired[0]),
                "Une personne. Anna"
            );
        }
    }

    /// Garde-fou à l'exécution : même si une règle déclenchée par un visage a passé la validation (ancien
    /// fichier), ses actions interdites ne partent pas ; une notification et une lumière, si.
    #[tokio::test]
    async fn a_face_rule_never_changes_the_mode_or_opens_at_run_time() {
        use protocol::automation::{FaceFilter, Trigger};
        let (tx, rx) = std::sync::mpsc::channel();
        let mut rule = Rule::new(1);
        rule.name = "visage".into();
        rule.trigger = Trigger::Detection {
            camera_id: None,
            classes: Vec::new(),
            faces: Some(FaceFilter::House),
        };
        rule.actions = vec![
            Action::SetMode {
                mode: HomeMode::Present,
            },
            Action::Webhook {
                url: "https://example.org/ouvre".into(),
                body: String::new(),
            },
            Action::SetCover {
                node_id: 3,
                command: CoverCommand::Open,
            },
            Action::SetOnOff {
                node_id: 9,
                command: OnOffCommand::On,
            },
            Action::Notify {
                title: "ok".into(),
                message: "ok".into(),
            },
        ];
        let firing = Firing {
            rule,
            device: String::new(),
            value: String::new(),
            time: "12:00".into(),
            description: String::new(),
            niveau: String::new(),
            who: String::new(),
            source: String::new(),
            passage: None,
            note: String::new(),
        };
        run_to_end(
            firing,
            Arc::new(NoActuator),
            EventSink::new(tx),
            HashMap::new(),
            HashSet::new(),
            Watch::default(),
        )
        .await;
        let events: Vec<Event> = rx.try_iter().collect();
        assert!(!events.iter().any(|e| matches!(
            e,
            Event::HomeModeRequested { .. } | Event::CoverRequested { .. }
        )));
        assert!(
            events
                .iter()
                .any(|e| matches!(e, Event::Notification { .. })),
            "la notification part"
        );
        let detail = events
            .iter()
            .find_map(|e| match e {
                Event::RuleRun { ok, detail, .. } => Some((*ok, detail.clone())),
                _ => None,
            })
            .expect("compte rendu");
        assert!(
            !detail.0 && detail.1.matches("refusé").count() == 4,
            "{detail:?}"
        );
    }
}
