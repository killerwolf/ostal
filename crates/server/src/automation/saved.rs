//! Ce que le moteur retient d'un démarrage à l'autre : `regles-etat.json`, dans le dossier de
//! données. Jamais exporté : après l'import d'une sauvegarde, le moteur repart sans mémoire.
//!
//! - Écrit **avant** de lancer les actions : après un arrêt brutal, une règle n'agit pas deux fois.
//!   Les petits changements (réarmement d'un seuil, échéance prolongée) sont regroupés : une écriture
//!   par minute au plus. Une mesure n'écrit rien.
//! - Écriture impossible (disque plein) : le moteur continue de mémoire, et l'ancien fichier est
//!   effacé, car il ferait refaire des actions déjà faites. Nouvel essai au plus une fois par minute
//!   (ou à la prochaine règle qui part).
//! - Pas de fichier (première fois, import) ou fichier illisible : rien ne part en rafale, voir
//!   [`Engine::restore`].

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::runs::Waiting;
use super::*;

pub const STATE_FILE: &str = "regles-etat.json";
const VERSION: u32 = 1;
/// Écart entre deux écritures des petits changements.
const SOON_S: f64 = 60.0;

/// Faut-il écrire ?
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Dirty {
    #[default]
    No,
    /// Dans la minute.
    Soon,
    /// Avant toute action.
    Now,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct SavedRule {
    id: u64,
    /// Un état ne vaut que pour ce déclencheur : les numéros de règle resservent.
    trigger: Trigger,
    #[serde(flatten)]
    state: RuleState,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct StateFile {
    version: u32,
    #[serde(default)]
    rules: Vec<SavedRule>,
    #[serde(default)]
    waiting: Vec<Waiting>,
    /// Appareils injoignables que des règles surveillent, et depuis quand.
    #[serde(default)]
    unreachable: Vec<(u64, f64)>,
}

/// Un fichier illisible mis de côté (un seul est gardé) est effacé après ce temps : il peut contenir des
/// noms et des descriptions.
const ASIDE_KEPT: Duration = Duration::from_secs(30 * 86_400);

/// Lit le fichier. Illisible : mis de côté, avec une phrase pour le journal.
pub fn load(path: &Path) -> (Option<StateFile>, Option<String>) {
    let aside = path.with_extension("json.illisible");
    let old = std::fs::metadata(&aside)
        .and_then(|m| m.modified())
        .is_ok_and(|t| t.elapsed().is_ok_and(|age| age > ASIDE_KEPT));
    if old {
        let _ = std::fs::remove_file(&aside);
    }
    let found = crate::persistence::load_json::<StateFile>(path).and_then(|file| match file {
        Some(f) if f.version != VERSION => bail!("version {} inconnue", f.version),
        other => Ok(other),
    });
    match found {
        Ok(file) => (file, None),
        Err(e) => {
            // Un renommage garde la date du fichier : on repart d'aujourd'hui pour l'effacement.
            let _ = std::fs::rename(path, &aside);
            let _ = std::fs::File::options()
                .append(true)
                .open(&aside)
                .and_then(|f| f.set_modified(std::time::SystemTime::now()));
            (
                None,
                Some(format!(
                    "{STATE_FILE} illisible ({e:#}), mis de côté sous {} : les règles repartent sans mémoire.",
                    aside.file_name().unwrap_or_default().to_string_lossy()
                )),
            )
        }
    }
}

/// Écrit l'état du moteur, seul à le faire.
pub(super) struct Keeper {
    /// `None` : rien sur disque (démonstration, essais).
    path: Option<PathBuf>,
    last_try: f64,
    failing: bool,
}

impl Keeper {
    pub fn new(path: Option<PathBuf>) -> Self {
        Self {
            path,
            last_try: f64::NEG_INFINITY,
            failing: false,
        }
    }

    /// Y a-t-il à écrire maintenant ?
    pub fn is_due(&self, dirty: Dirty, now: f64) -> bool {
        match dirty {
            Dirty::No => false,
            Dirty::Soon => !(0.0..SOON_S).contains(&(now - self.last_try)),
            Dirty::Now => true,
        }
    }

    /// Écrit s'il le faut. Rend une phrase pour le journal quand l'écriture se met à échouer.
    /// `closing` : le moteur s'arrête, les petits changements n'attendent plus.
    pub fn save(
        &mut self,
        engine: &std::sync::Mutex<Engine>,
        now: f64,
        closing: bool,
    ) -> Option<String> {
        let file = {
            let mut engine = engine.lock().unwrap_or_else(|e| e.into_inner());
            if engine.dirty == Dirty::No || !(closing || self.is_due(engine.dirty, now)) {
                return None;
            }
            engine.dirty = Dirty::No;
            self.path.as_ref()?;
            engine.snapshot()
        };
        let path = self.path.as_ref()?;
        self.last_try = now;
        match crate::persistence::save_json(path, &file) {
            Ok(()) => {
                self.failing = false;
                None
            }
            Err(e) => {
                let _ = std::fs::remove_file(path);
                let _ = std::fs::remove_file(path.with_extension("json.tmp"));
                let mut engine = engine.lock().unwrap_or_else(|e| e.into_inner());
                engine.dirty = engine.dirty.max(Dirty::Soon);
                if std::mem::replace(&mut self.failing, true) {
                    return None;
                }
                log::error!("enregistrement de {STATE_FILE} : {e:#}");
                Some(
                    "La mémoire des automatisations ne s'enregistre pas (disque plein ?) : si Ostal \
                     Server redémarre, les suites en attente seront perdues."
                        .into(),
                )
            }
        }
    }
}

impl Engine {
    fn snapshot(&self) -> StateFile {
        let watched: HashSet<u64> = self
            .rules
            .iter()
            .filter_map(|r| match r.trigger {
                Trigger::Unreachable { node_id, .. } => Some(node_id),
                _ => None,
            })
            .collect();
        StateFile {
            version: VERSION,
            rules: self
                .rules
                .iter()
                .map(|r| SavedRule {
                    id: r.id,
                    trigger: r.trigger.clone(),
                    state: self.states.get(&r.id).cloned().unwrap_or_default(),
                })
                .collect(),
            waiting: self
                .runs
                .values()
                .filter_map(|s| s.waiting.clone())
                .collect(),
            unreachable: watched
                .into_iter()
                .filter_map(|id| {
                    self.nodes
                        .get(&id)
                        .and_then(|n| n.unreachable_since)
                        .or_else(|| self.unreachable_before.get(&id).copied())
                        .map(|since| (id, since))
                })
                .collect(),
        }
    }

    /// Reprend l'état du démarrage précédent. Une règle sans état (pas de fichier, déclencheur changé
    /// entre-temps) repart sans mémoire **et sans bruit** : aucun horaire passé n'est rattrapé, et un
    /// seuil déjà franchi est tenu pour signalé. Les suites en attente sont revues au premier
    /// battement du moteur ([`Engine::due_runs`]).
    pub(super) fn restore(&mut self, file: Option<StateFile>, clock: &Clock) {
        let file = file.unwrap_or_default();
        self.states = self
            .rules
            .iter()
            .map(|r| {
                let known = file
                    .rules
                    .iter()
                    .find(|s| s.id == r.id && s.trigger == r.trigger);
                let state = match known {
                    Some(s) => RuleState {
                        // Une date dans le futur (horloge du Mac corrigée) bloquerait la règle.
                        last_run: s.state.last_run.filter(|t| *t <= clock.now),
                        armed_at: s.state.armed_at.min(clock.now),
                        ..s.state.clone()
                    },
                    None => RuleState {
                        armed_at: clock.now,
                        quiet: true,
                        ..RuleState::default()
                    },
                };
                (r.id, state)
            })
            .collect();
        self.unreachable_before = file
            .unreachable
            .into_iter()
            .map(|(id, since)| (id, since.min(clock.now)))
            .collect();
        self.dirty = Dirty::Now;
        for waiting in file.waiting {
            let id = waiting.job.firing.rule.id;
            self.runs.entry(id).or_default().waiting = Some(waiting);
        }
    }
}
