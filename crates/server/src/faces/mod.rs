//! Reconnaissance des visages de la maison (lot 2, côté serveur). Voir
//! `docs/reconnaissance-visages.md`, qui fait foi.
//!
//! # La chaîne
//!
//! ```text
//! fin d'un passage « Personne » (detection/watcher.rs) ── capture JPEG ──▶ file bornée (8 tâches)
//!                       fil « visages » : moteur (engine.rs) ── visages + signatures
//!                                   │
//!        comparer aux personnes (cosinus, meilleure au-dessus du seuil, sinon inconnu)
//!        ranger : chez la personne, ou dans un groupe d'inconnus (library.rs)
//!                                   ▼
//!     champ `faces` de l'événement (store.rs) ──▶ rediffusé aux clients + `faces_changed`
//! ```
//!
//! - **Éteinte par défaut, et seulement sur le Mac** : l'interrupteur (`serveur/visages/reglages.json`)
//!   n'a aucune route d'écriture. Éteinte, rien ne tourne, aucun fichier n'est écrit.
//! - **Sans moteur** (modèles YuNet et SFace absents ou refusés : [`engine::default_engine`],
//!   [`real`]), l'interrupteur allumé dit « moteur indisponible » et rien ne tourne.
//! - **Rien ne bloque** : ni le fil d'analyse des caméras ni le fil d'écriture des événements
//!   ne font l'analyse ; tout passe par la file et le fil des visages.
//! - **Dans le doute, alerte** : un visage de qualité insuffisante n'est pas compté ; un score sous
//!   le seuil est « inconnu ».
//! - **Rien dans les journaux** : ni signature, ni score, ni nom ; seulement des nombres de visages.
//! - **Pas de présence par la caméra** : la reconnaissance ne change jamais le mode ni la présence déclarée
//!   (`follow_presence`, `apply_wifi_rule` et `others_at_home` ne la lisent pas) ; en Absent et Vacances, la
//!   personne reconnue reçoit la question « Est-ce bien vous ? » (`push/`) et décide elle-même.
//! - **Contacts sans compte** : voir `library.rs` (`Contact`), reconnus comme un compte, sans notification.

pub mod engine;
pub mod exif;
#[doc(hidden)]
pub mod fake;
pub mod geometry;
pub mod library;
pub mod real;
pub mod settings;
pub mod yunet;

#[cfg(test)]
mod tests;

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, Weak};

use anyhow::Result;

use protocol::wire::{
    DetectedClass, DetectionEventView, FaceContactView, FaceGroupsResponse, FaceMatch,
    FacesStatusView,
};

use crate::hub::Hub;
use engine::{FaceEngine, FoundFace, CROP_SIDE, MIN_QUALITY};
use library::{Library, Member, Sig};
use settings::Settings;

/// Tâches en attente au plus ; au-delà, la plus ancienne part (avec une ligne au journal).
pub const QUEUE_MAX: usize = 8;
/// Ce que dit l'état quand l'interrupteur est allumé sans moteur.
pub const ENGINE_UNAVAILABLE: &str = "moteur indisponible";
pub const OFF: &str = "éteinte";

/// Où en est le moteur de reconnaissance (voir [`Faces::engine_state`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EngineState {
    /// L'interrupteur est éteint : rien n'est chargé.
    Off,
    /// Allumée, le moteur n'a pas encore été cherché.
    NotLoaded,
    Loading,
    /// Prêt, avec son nom (« YuNet + SFace, CoreML »).
    Ready(String),
    /// Modèles absents (`None`) ou refusés (la raison).
    Unavailable(Option<String>),
}

/// Ce qui peut échouer dans une action sur les visages.
#[derive(Debug)]
pub enum FacesError {
    /// Groupe, signature ou personne inconnu.
    NotFound,
    /// Le compte n'a pas accepté d'être reconnu.
    NoConsent,
    Invalid(&'static str),
    Io(anyhow::Error),
}

impl std::fmt::Display for FacesError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FacesError::NotFound => f.write_str("introuvable"),
            FacesError::NoConsent => f.write_str("ce compte n'a pas accepté d'être reconnu"),
            FacesError::Invalid(why) => f.write_str(why),
            FacesError::Io(_) => f.write_str("écriture impossible"),
        }
    }
}

struct Job {
    event_id: String,
    jpeg: Vec<u8>,
    /// Le plus de personnes vues en même temps pendant le passage (0 : inconnu).
    people: usize,
}

#[derive(Default)]
struct Queue {
    jobs: VecDeque<Job>,
    closed: bool,
}

struct Shared {
    queue: Mutex<Queue>,
    wake: Condvar,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn now() -> f64 {
    chrono::Utc::now().timestamp() as f64
}

/// Les essais : un chargeur de moteur de remplacement.
#[cfg(test)]
type TestLoader = Box<dyn Fn() -> Option<Arc<dyn FaceEngine>> + Send + Sync>;

pub struct Faces {
    /// Le dossier de données (`None` en démonstration : rien n'est lu ni écrit).
    data_dir: Option<PathBuf>,
    models_dir: PathBuf,
    settings: Mutex<Settings>,
    engine: Mutex<Option<Arc<dyn FaceEngine>>>,
    /// Le moteur réel a déjà été cherché (une seule fois).
    engine_tried: Mutex<bool>,
    /// Pourquoi les modèles ont été refusés (empreinte, droits…) ; `None` : absents ou chargés.
    engine_error: Mutex<Option<String>>,
    library: Mutex<Library>,
    shared: Arc<Shared>,
    worker_started: Mutex<bool>,
    /// Les passages dont on cherche les visages et depuis quand : le message web push et les règles
    /// qui les emploient attendent (au plus [`FACES_WAIT`]).
    awaiting: Mutex<std::collections::HashMap<String, (std::time::Instant, DetectionEventView)>>,
    /// Un fil charge déjà le moteur (voir [`Faces::preload`]).
    preloading: Mutex<bool>,
    /// Les essais : remplace la recherche des vrais modèles.
    #[cfg(test)]
    loader: Mutex<Option<TestLoader>>,
    wait: Mutex<std::time::Duration>,
}

/// Combien de temps après la fin d'un passage les notifications et les règles attendent les
/// visages ; au-delà, elles partent sans nom (dans le doute, on alerte).
pub const FACES_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

fn encode_thumb(crop: &[u8]) -> Option<Vec<u8>> {
    if crop.len() != CROP_SIDE * CROP_SIDE * 3 {
        return None;
    }
    let mut out = Vec::new();
    jpeg_encoder::Encoder::new(&mut out, 80)
        .encode(
            crop,
            CROP_SIDE as u16,
            CROP_SIDE as u16,
            jpeg_encoder::ColorType::Rgb,
        )
        .ok()?;
    Some(out)
}

impl Faces {
    /// Lit `serveur/visages/` s'il existe (sans rien créer). En démonstration, rien n'est lu ni
    /// écrit.
    pub fn new(data_dir: &Path, models_dir: &Path, demo: bool) -> Faces {
        let data_dir = (!demo).then(|| data_dir.to_path_buf());
        let settings = data_dir
            .as_ref()
            .map(|d| {
                d.join(crate::persistence::SERVER_DIR)
                    .join(library::DIR)
                    .join(settings::FILE)
            })
            .map(
                |file| match crate::persistence::load_json::<Settings>(&file) {
                    Ok(found) => found.unwrap_or_default().sanitized(),
                    Err(_) => {
                        log::warn!("visages : réglages illisibles, reconnaissance éteinte");
                        Settings::default()
                    }
                },
            )
            .unwrap_or_default();
        Faces {
            library: Mutex::new(Library::open(data_dir.as_deref())),
            data_dir,
            models_dir: models_dir.to_path_buf(),
            settings: Mutex::new(settings),
            engine: Mutex::new(None),
            engine_tried: Mutex::new(false),
            engine_error: Mutex::new(None),
            shared: Arc::new(Shared {
                queue: Mutex::new(Queue::default()),
                wake: Condvar::new(),
            }),
            worker_started: Mutex::new(false),
            awaiting: Mutex::new(std::collections::HashMap::new()),
            preloading: Mutex::new(false),
            #[cfg(test)]
            loader: Mutex::new(None),
            wait: Mutex::new(FACES_WAIT),
        }
    }

    pub fn settings(&self) -> Settings {
        *lock(&self.settings)
    }

    /// Enregistre de nouveaux réglages (fenêtre du serveur, sur le Mac : **aucune route de l'API
    /// n'appelle ceci**).
    pub fn update(&self, new: Settings) -> Result<()> {
        let new = new.sanitized();
        if let Some(data_dir) = &self.data_dir {
            let server = crate::security::server_dir(data_dir)?;
            let dir = server.join(library::DIR);
            crate::persistence::ensure_private_dir(&dir)?;
            crate::persistence::save_json(&dir.join(settings::FILE), &new)?;
        }
        *lock(&self.settings) = new;
        if !new.enabled {
            // Éteinte : plus aucun modèle en mémoire ; rallumée, ils sont rechargés.
            *lock(&self.engine) = None;
            *lock(&self.engine_tried) = false;
            *lock(&self.engine_error) = None;
        }
        Ok(())
    }

    /// Où en est le moteur, **sans jamais attendre** (la fenêtre du serveur l'interroge à chaque
    /// image : charger les modèles peut prendre des secondes). `NotLoaded` : allumée, pas encore
    /// cherché : [`Faces::load_engine`] dans un fil à part.
    pub fn engine_state(&self) -> EngineState {
        if !self.settings().enabled {
            return EngineState::Off;
        }
        if let Some(engine) = lock(&self.engine).as_ref() {
            return EngineState::Ready(engine.name());
        }
        match self.engine_tried.try_lock() {
            Err(std::sync::TryLockError::WouldBlock) => EngineState::Loading,
            Err(std::sync::TryLockError::Poisoned(_)) => EngineState::Unavailable(None),
            Ok(tried) if *tried => EngineState::Unavailable(lock(&self.engine_error).clone()),
            Ok(_) => EngineState::NotLoaded,
        }
    }

    /// Cherche et charge le moteur (bloque le temps du chargement : à lancer dans un fil à part).
    pub fn load_engine(&self) {
        let _ = self.engine();
    }

    /// Branche un moteur (les essais, et un jour le moteur réel).
    pub fn set_engine(&self, engine: Option<Arc<dyn FaceEngine>>) {
        *lock(&self.engine) = engine;
        *lock(&self.engine_tried) = true;
    }

    /// Le moteur, s'il y en a un. Le moteur réel n'est cherché que si l'interrupteur est allumé
    /// (éteint : aucun modèle chargé).
    fn engine(&self) -> Option<Arc<dyn FaceEngine>> {
        if let Some(engine) = lock(&self.engine).clone() {
            return Some(engine);
        }
        if !self.settings().enabled {
            return None;
        }
        let mut tried = lock(&self.engine_tried);
        if !*tried {
            *tried = true;
            #[cfg(test)]
            if let Some(loader) = lock(&self.loader).as_ref() {
                *lock(&self.engine) = loader();
                return lock(&self.engine).clone();
            }
            let found = match engine::default_engine(&self.models_dir) {
                Ok(found) => {
                    if found.is_none() {
                        log::warn!(
                            "visages : allumée, mais le moteur est indisponible (modèles absents)"
                        );
                    }
                    found
                }
                Err(why) => {
                    log::warn!("visages : allumée, mais le moteur est indisponible : {why}");
                    *lock(&self.engine_error) = Some(why);
                    None
                }
            };
            *lock(&self.engine) = found;
        }
        lock(&self.engine).clone()
    }

    /// L'état pour l'API et la fenêtre du serveur ; `me` : le compte qui interroge.
    pub fn status(&self, me: Option<&str>) -> FacesStatusView {
        let settings = self.settings();
        let engine = if settings.enabled {
            self.engine()
        } else {
            None
        };
        let library = lock(&self.library);
        FacesStatusView {
            enabled: settings.enabled,
            available: settings.enabled && engine.is_some(),
            engine: match (&engine, settings.enabled) {
                (_, false) => OFF.into(),
                (Some(e), true) => e.name(),
                (None, true) => match lock(&self.engine_error).as_ref() {
                    Some(why) => format!("{ENGINE_UNAVAILABLE} : {why}"),
                    None => ENGINE_UNAVAILABLE.into(),
                },
            },
            threshold_day: settings.threshold_day,
            threshold_night: settings.threshold_night,
            unknown_groups: library.group_count(),
            my_consent: me.is_some_and(|m| library.has_consent(m)),
            my_signatures: me.map_or(0, |m| library.signature_count(m)),
            me: me.unwrap_or_default().to_string(),
        }
    }

    // -----------------------------------------------------------------------
    // Après un passage
    // -----------------------------------------------------------------------

    /// La reconnaissance va-t-elle analyser un passage avec ces classes (allumée, moteur **déjà
    /// chargé**, une personne vue) ? Les règles qui filtrent sur les visages et les messages web push
    /// attendent alors ses résultats. **Ne charge jamais le moteur** : cela se fait dans un fil à part
    /// ([`Faces::preload`]), jamais dans le fil d'écriture des événements ; tant qu'il n'est pas prêt,
    /// les alertes partent sans attendre.
    pub fn will_analyse(&self, classes: &[DetectedClass]) -> bool {
        classes.contains(&DetectedClass::Personne)
            && self.settings().enabled
            && lock(&self.engine).is_some()
    }

    /// Charge le moteur dans un fil à part (au démarrage, à l'allumage, et si un passage le trouve
    /// absent). Sans effet s'il est éteint, déjà chargé, déjà refusé ou en cours de chargement.
    pub fn preload(&self, hub: &Arc<Hub>) {
        if !self.settings().enabled || lock(&self.engine).is_some() {
            return;
        }
        match self.engine_tried.try_lock() {
            Ok(tried) if *tried => return,
            Err(_) => return,
            Ok(_) => {}
        }
        {
            let mut running = lock(&self.preloading);
            if *running {
                return;
            }
            *running = true;
        }
        let weak = Arc::downgrade(hub);
        let spawned = std::thread::Builder::new()
            .name("visages-moteur".into())
            .spawn(move || {
                if let Some(hub) = weak.upgrade() {
                    let faces = hub.detection().faces();
                    faces.load_engine();
                    *lock(&faces.preloading) = false;
                }
            });
        if spawned.is_err() {
            *lock(&self.preloading) = false;
        }
    }

    /// Les visages de ce passage sont-ils en cours de recherche (et pas encore rendus) ?
    pub fn is_awaiting(&self, id: &str) -> bool {
        lock(&self.awaiting).contains_key(id)
    }

    /// Un passage est fini (avec sa meilleure capture) : ses visages sont à chercher, si la
    /// reconnaissance est allumée, qu'un moteur est prêt et qu'une personne a été vue. Les règles
    /// qui attendaient les visages sont prévenues dans tous les cas (sans visages si rien n'est
    /// cherché) ; le message web push, lui, attend la fin de la recherche (au plus [`FACES_WAIT`]).
    pub fn on_close(&self, hub: &Arc<Hub>, event: &DetectionEventView, jpeg: &[u8], people: usize) {
        if jpeg.is_empty() || !self.will_analyse(&event.classes) {
            // Allumée mais le moteur n'est pas encore là : il se charge à part, l'alerte part sans attendre.
            self.preload(hub);
            hub.detection_faces_ready(
                &hub.detection()
                    .store()
                    .get(&event.id)
                    .unwrap_or_else(|| event.clone()),
            );
            return;
        }
        self.ensure_worker(hub);
        let dropped = {
            let mut queue = lock(&self.shared.queue);
            if queue.closed {
                return;
            }
            let dropped = if queue.jobs.len() >= QUEUE_MAX {
                queue.jobs.pop_front().map(|j| j.event_id)
            } else {
                None
            };
            // Inscrit avant d'entrer dans la file : le message web push, évalué juste après, voit
            // l'attente.
            lock(&self.awaiting)
                .insert(event.id.clone(), (std::time::Instant::now(), event.clone()));
            queue.jobs.push_back(Job {
                event_id: event.id.clone(),
                jpeg: jpeg.to_vec(),
                people,
            });
            dropped
        };
        self.shared.wake.notify_one();
        if let Some(id) = dropped {
            log::warn!(
                "visages : file pleine, les visages de l'événement {id} ne sont pas cherchés"
            );
            self.finish(hub, &id);
        }
    }

    /// La recherche des visages d'un passage est finie (ou son délai dépassé) : le message web push
    /// et les règles qui l'attendaient partent, avec ce que la fiche porte.
    fn finish(&self, hub: &Hub, id: &str) {
        let Some((_, snapshot)) = lock(&self.awaiting).remove(id) else {
            return;
        };
        // Événement effacé pendant l'attente (à la main, ou rétention) : l'alerte part quand même,
        // sans nom, avec la fiche telle qu'elle était à la fin du passage. Dans le doute, on alerte, et
        // une attente n'est jamais laissée sans réponse.
        let event = hub.detection().store().get(id).unwrap_or(snapshot);
        hub.detection_faces_ready(&event);
    }

    /// Les recherches dont le délai est dépassé : le message part sans nom.
    fn expire(&self, hub: &Hub) {
        let wait = *lock(&self.wait);
        let late: Vec<String> = lock(&self.awaiting)
            .iter()
            .filter(|(_, (since, _))| since.elapsed() >= wait)
            .map(|(id, _)| id.clone())
            .collect();
        for id in late {
            log::warn!("visages : délai dépassé pour l'événement {id}, le message part sans nom");
            self.finish(hub, &id);
        }
    }

    /// Les essais : remplace la recherche des vrais modèles (un chargement lent, par exemple).
    #[cfg(test)]
    pub(crate) fn set_loader(
        &self,
        loader: impl Fn() -> Option<Arc<dyn FaceEngine>> + Send + Sync + 'static,
    ) {
        *lock(&self.loader) = Some(Box::new(loader));
    }

    #[cfg(test)]
    pub(crate) fn set_wait(&self, wait: std::time::Duration) {
        *lock(&self.wait) = wait;
    }

    fn ensure_worker(&self, hub: &Arc<Hub>) {
        let mut started = lock(&self.worker_started);
        if *started {
            return;
        }
        let (shared, weak) = (self.shared.clone(), Arc::downgrade(hub));
        match std::thread::Builder::new()
            .name("visages".into())
            .spawn(move || worker(&shared, &weak))
        {
            Ok(_) => *started = true,
            Err(e) => log::error!("fil des visages impossible : {e}"),
        }
        // Le fil des délais : une recherche trop lente ne retient pas les notifications.
        let (shared, weak) = (self.shared.clone(), Arc::downgrade(hub));
        let reaper = std::thread::Builder::new()
            .name("visages-delais".into())
            .spawn(move || loop {
                std::thread::sleep(std::time::Duration::from_millis(100));
                if lock(&shared.queue).closed {
                    return;
                }
                let Some(hub) = weak.upgrade() else { return };
                hub.detection().faces().expire(&hub);
            });
        if let Err(e) = reaper {
            log::error!("fil des délais des visages impossible : {e}");
        }
    }

    /// Arrêt du serveur : le fil finit la tâche en cours et s'arrête ; les autres sont abandonnées,
    /// et ce qui les attendait part sans visages.
    pub fn shutdown(&self, hub: &Hub) {
        lock(&self.shared.queue).closed = true;
        lock(&self.shared.queue).jobs.clear();
        self.shared.wake.notify_all();
        let ids: Vec<String> = lock(&self.awaiting).keys().cloned().collect();
        for id in ids {
            self.finish(hub, &id);
        }
    }

    /// Analyse une capture (fil des visages), puis rend la main à ce qui l'attendait.
    fn process(&self, hub: &Hub, job: &Job) {
        self.analyse_job(hub, job);
        self.finish(hub, &job.event_id);
    }

    /// Moteur, comparaison, rangement, fiche, diffusion.
    ///
    /// **L'analyse (lente) se fait sans aucun verrou ; ce qui s'écrit ensuite ne s'écrit que si rien n'a
    /// été effacé entre-temps** : le verrou de la bibliothèque est pris une fois, le numéro d'effacement
    /// et l'interrupteur sont revérifiés, puis la comparaison, le rangement **et** la fiche de
    /// l'événement se font sous ce même verrou (l'oubli, qui prend le même verrou puis celui des
    /// événements, ne peut donc pas passer entre les deux). Ordre unique des verrous : bibliothèque, puis
    /// événements.
    fn analyse_job(&self, hub: &Hub, job: &Job) {
        let (Some(engine), true) = (self.engine(), self.settings().enabled) else {
            return;
        };
        let store = hub.detection().store();
        if store.get(&job.event_id).is_none() {
            return;
        }
        let epoch = lock(&self.library).epoch();
        let found = match engine.analyse(&job.jpeg) {
            Ok(found) => found,
            Err(why) => {
                log::warn!("visages : analyse impossible : {why}");
                return;
            }
        };
        let mut library = lock(&self.library);
        if library.epoch() != epoch || !self.settings().enabled {
            log::info!("visages : un effacement ou l'interrupteur a changé pendant l'analyse, rien n'est gardé");
            return;
        }
        let matches = self.ingest_locked(&mut library, &job.event_id, found, job.people, &|id| {
            hub.account_active(id)
        });
        if matches.is_empty() {
            return;
        }
        log::info!(
            "visages : {} visage(s) dans l'événement {}",
            matches.len(),
            job.event_id
        );
        let event = store.edit_faces(&job.event_id, |faces| *faces = matches);
        drop(library);
        if let Some(event) = event {
            hub.publish_detection(&event, None, false, false);
        }
        hub.publish_faces_changed();
    }

    /// Compare et range les visages d'un événement ; rend le champ `faces` de la fiche : un visage par
    /// personne reconnue (avec son meilleur score), un par inconnu. **Un visage trouvé mais inexploitable**
    /// (flou, de profil, trop petit) **compte comme un inconnu** : il figure dans `faces` sans
    /// signature, sans vignette, sans groupe (il ne peut donc pas être nommé), mais il empêche de
    /// croire que « tout le monde est reconnu ». De même, quand le passage a vu `people` personnes en
    /// même temps et que l'image n'a donné que moins de visages, les personnes manquantes comptent
    /// comme inconnues. `account_ok` : ce compte est-il actif (un compte désactivé n'est plus reconnu) ?
    pub(crate) fn ingest_locked(
        &self,
        library: &mut Library,
        event_id: &str,
        found: Vec<FoundFace>,
        people: usize,
        account_ok: &dyn Fn(&str) -> bool,
    ) -> Vec<FaceMatch> {
        let settings = self.settings();
        let at = now();
        library.prune(at, crate::detection::store::RETENTION.as_secs_f64());
        let mut out: Vec<FaceMatch> = Vec::new();
        for face in found {
            if face.quality < MIN_QUALITY {
                out.push(FaceMatch {
                    person: None,
                    score: 0.0,
                    outside: false,
                });
                continue;
            }
            let threshold = settings.threshold(face.night);
            let thumb = encode_thumb(&face.crop);
            let sig = Sig {
                id: library::new_id(),
                night: face.night,
                vec: face.signature,
                at,
                link: None,
            };
            let best =
                library.best_person(&sig.vec, &|p: &str| library.is_contact(p) || account_ok(p));
            let result = match best {
                Some((person, score)) if score >= threshold => {
                    let rank = out
                        .iter()
                        .position(|m| m.person.as_deref() == Some(person.as_str()))
                        .unwrap_or(out.len());
                    let sig = Sig {
                        link: Some((event_id.to_string(), rank)),
                        ..sig
                    };
                    let kept = library.add_to_person(&person, sig, thumb.as_deref());
                    match out
                        .iter_mut()
                        .find(|m| m.person.as_deref() == Some(person.as_str()))
                    {
                        Some(known) => known.score = known.score.max(score),
                        None => out.push(FaceMatch {
                            outside: library.is_outside(&person),
                            person: Some(person),
                            score,
                        }),
                    }
                    kept.map(|_| ())
                }
                other => {
                    let score = other.map_or(0.0, |(_, s)| s.clamp(0.0, 1.0));
                    let slot = out.len();
                    out.push(FaceMatch {
                        person: None,
                        score,
                        outside: false,
                    });
                    let member = Member {
                        sig,
                        event_id: event_id.to_string(),
                        slot,
                    };
                    library
                        .add_unknown(member, thumb.as_deref(), threshold, at)
                        .map(|_| ())
                }
            };
            if let Err(e) = result {
                log::warn!("visages : un visage n'a pas pu être rangé : {e}");
            }
        }
        // Des personnes vues en même temps mais sans visage dans l'image : inconnues (rien n'est gardé).
        if out.iter().any(|m| m.person.is_some()) {
            for _ in out.len()..people {
                out.push(FaceMatch {
                    person: None,
                    score: 0.0,
                    outside: false,
                });
            }
        }
        out
    }

    // -----------------------------------------------------------------------
    // Lecture
    // -----------------------------------------------------------------------

    /// Les groupes d'inconnus, les personnes, les comptes et les contacts qui ont donné leur accord.
    /// `names` : le nom affiché d'un compte actif (`None` : compte inconnu ou désactivé).
    pub fn groups(&self, names: &dyn Fn(&str) -> Option<String>) -> FaceGroupsResponse {
        let mut library = lock(&self.library);
        library.prune(now(), crate::detection::store::RETENTION.as_secs_f64());
        let name_of = |library: &Library, p: &str| -> Option<String> {
            library
                .contact(p)
                .map(|c| c.name.clone())
                .or_else(|| names(p))
        };
        // Un compte désactivé (ou disparu) n'est plus reconnu : il sort des gens de la maison et va dans
        // `disabled`, d'où l'on peut oublier son visage. Son nom est rempli par l'appelant (le nom
        // affiché d'un compte désactivé, que `names` ne donne pas).
        let mut disabled: Vec<String> = library.consenting();
        disabled.extend(library.people());
        disabled.sort();
        disabled.dedup();
        disabled.retain(|p| name_of(&library, p).is_none());
        FaceGroupsResponse {
            groups: library.groups_view(),
            people: library
                .people()
                .iter()
                .filter(|p| name_of(&library, p).is_some())
                .map(|p| library.person_view(p, name_of(&library, p).unwrap_or_default()))
                .collect(),
            disabled: disabled
                .iter()
                .map(|p| library.person_view(p, p.clone()))
                .collect(),
            consenting: library
                .consenting()
                .iter()
                .filter_map(|p| Some(library.person_view(p, name_of(&library, p)?)))
                .collect(),
            without_consent: Vec::new(),
            contacts: Self::contacts_of(&library, names),
        }
    }

    fn contacts_of(
        library: &Library,
        names: &dyn Fn(&str) -> Option<String>,
    ) -> Vec<FaceContactView> {
        library
            .contacts()
            .iter()
            .map(|c| {
                let view = library.person_view(&c.id, c.name.clone());
                FaceContactView {
                    person: c.id.clone(),
                    display_name: c.name.clone(),
                    agreed_by: names(&c.agreed_by).unwrap_or_else(|| "?".to_string()),
                    agreed_at: c.agreed_at,
                    child: c.child,
                    counts_as_house: c.counts_as_house,
                    count: view.count,
                    thumbs: view.thumbs,
                }
            })
            .collect()
    }

    /// La fiche d'un contact (`None` : inconnu).
    pub fn contact_view(
        &self,
        id: &str,
        names: &dyn Fn(&str) -> Option<String>,
    ) -> Option<FaceContactView> {
        Self::contacts_of(&lock(&self.library), names)
            .into_iter()
            .find(|c| c.person == id)
    }

    /// Le nom d'un contact sans compte (`None` : ce n'est pas un contact).
    pub fn contact_name(&self, id: &str) -> Option<String> {
        lock(&self.library).contact(id).map(|c| c.name.clone())
    }

    pub fn is_contact(&self, id: &str) -> bool {
        lock(&self.library).is_contact(id)
    }

    /// La vignette d'une signature (JPEG).
    pub fn thumb(&self, id: &str) -> Option<Vec<u8>> {
        lock(&self.library).thumb(id)
    }

    // -----------------------------------------------------------------------
    // Actions (nommer, corriger, consentir, oublier)
    // -----------------------------------------------------------------------

    /// Un événement a changé : rediffusé aux clients.
    fn publish(hub: &Hub, events: &[DetectionEventView]) {
        for event in events {
            hub.publish_detection(event, None, false, false);
        }
        hub.publish_faces_changed();
    }

    /// Donne le nom d'un compte au visage `slot` d'un événement (s'il est encore inconnu). Si le
    /// compte y figure déjà, les deux entrées n'en font qu'une. Rend la fiche changée et, quand
    /// une entrée a disparu, son rang.
    fn relabel(
        hub: &Hub,
        event_id: &str,
        slot: usize,
        person: &str,
        outside: bool,
    ) -> (Option<DetectionEventView>, Option<(usize, usize)>) {
        let mut removed = None;
        let event = hub.detection().store().edit_faces(event_id, |faces| {
            if slot >= faces.len() || faces[slot].person.is_some() {
                return;
            }
            match faces
                .iter()
                .position(|f| f.person.as_deref() == Some(person))
            {
                Some(i) => {
                    faces[i].score = faces[i].score.max(faces[slot].score);
                    faces.remove(slot);
                    removed = Some((slot, if i > slot { i - 1 } else { i }));
                }
                None => {
                    faces[slot].person = Some(person.to_string());
                    faces[slot].outside = outside;
                }
            }
        });
        (event, removed)
    }

    /// Les signatures déplacées vers `person` : les événements d'où elles viennent prennent son
    /// nom. `members` : celles qui viennent d'être tirées d'un groupe (le groupe n'existe plus,
    /// leurs rangs se décalent entre elles).
    fn name_events(
        hub: &Hub,
        library: &mut Library,
        mut members: Vec<(String, usize)>,
        person: &str,
    ) -> Vec<DetectionEventView> {
        let mut changed = Vec::new();
        for i in 0..members.len() {
            let (event_id, slot) = members[i].clone();
            if event_id.is_empty() {
                continue;
            }
            let outside = library.is_outside(person);
            let (event, removed) = Self::relabel(hub, &event_id, slot, person, outside);
            changed.extend(event);
            if let Some((gone, into)) = removed {
                library.merge_slot(&event_id, gone, into);
                for later in members.iter_mut().skip(i + 1).filter(|m| m.0 == event_id) {
                    if later.1 == gone {
                        later.1 = into;
                    } else if later.1 > gone {
                        later.1 -= 1;
                    }
                }
            }
        }
        changed
    }

    /// « C'est… » : tout le groupe passe à cette personne (qui doit avoir donné son accord).
    pub fn assign_group(&self, hub: &Hub, group: &str, person: &str) -> Result<(), FacesError> {
        let mut library = lock(&self.library);
        let members = library.assign_group(group, person)?;
        let links = members.into_iter().map(|m| (m.event_id, m.slot)).collect();
        let changed = Self::name_events(hub, &mut library, links, person);
        drop(library);
        Self::publish(hub, &changed);
        Ok(())
    }

    pub fn merge_groups(&self, hub: &Hub, a: &str, b: &str) -> Result<(), FacesError> {
        lock(&self.library).merge(a, b)?;
        Self::publish(hub, &[]);
        Ok(())
    }

    pub fn ignore_group(&self, hub: &Hub, id: &str, ignored: bool) -> Result<(), FacesError> {
        lock(&self.library).set_ignored(id, ignored)?;
        Self::publish(hub, &[]);
        Ok(())
    }

    /// Corrige une signature : chez une personne (`Some`, qui doit avoir donné son accord) ou de
    /// nouveau parmi les inconnus (`None`).
    pub fn assign_signature(
        &self,
        hub: &Hub,
        signature: &str,
        person: Option<&str>,
    ) -> Result<(), FacesError> {
        let settings = self.settings();
        let mut library = lock(&self.library);
        let link = library.move_signature(signature, person, |n| settings.threshold(n), now())?;
        let changed: Vec<DetectionEventView> = link
            .and_then(|(event_id, slot)| Self::set_slot(hub, &mut library, &event_id, slot, person))
            .into_iter()
            .collect();
        drop(library);
        Self::publish(hub, &changed);
        Ok(())
    }

    /// Met le visage de rang `slot` d'un événement au nom de `person` (`None` : de nouveau
    /// inconnu), même s'il portait un autre nom. Si ce compte figure déjà dans l'événement, les deux
    /// entrées n'en font qu'une.
    fn set_slot(
        hub: &Hub,
        library: &mut Library,
        event_id: &str,
        slot: usize,
        person: Option<&str>,
    ) -> Option<DetectionEventView> {
        let mut removed = None;
        let outside = person.is_some_and(|p| library.is_outside(p));
        let event = hub.detection().store().edit_faces(event_id, |faces| {
            if slot >= faces.len() {
                return;
            }
            let twin = person.and_then(|p| {
                faces
                    .iter()
                    .enumerate()
                    .position(|(i, f)| i != slot && f.person.as_deref() == Some(p))
            });
            match twin {
                Some(i) => {
                    faces[i].score = faces[i].score.max(faces[slot].score);
                    faces.remove(slot);
                    removed = Some((slot, if i > slot { i - 1 } else { i }));
                }
                None => {
                    faces[slot].person = person.map(str::to_string);
                    faces[slot].outside = outside;
                }
            }
        });
        if let Some((gone, into)) = removed {
            library.merge_slot(event_id, gone, into);
        }
        event
    }

    /// Corrige le visage de rang `slot` d'un événement : « C'est… » (`Some`, qui doit avoir donné
    /// son accord) ou « Ce n'est pas lui » (`None`). La signature d'où vient ce visage change de
    /// fiche avec lui : c'est ainsi que le serveur apprend.
    pub fn correct_event_face(
        &self,
        hub: &Hub,
        event_id: &str,
        slot: usize,
        person: Option<&str>,
    ) -> Result<(), FacesError> {
        self.correct(hub, event_id, slot, person, None)
    }

    /// « Ce n'est pas moi » : retire **mon** nom de ce visage. Refusé si le visage de ce rang porte (ou
    /// porte désormais) un autre nom : vérifié sous le même verrou que la correction.
    pub fn not_me(
        &self,
        hub: &Hub,
        event_id: &str,
        slot: usize,
        me: &str,
    ) -> Result<(), FacesError> {
        self.correct(hub, event_id, slot, None, Some(me))
    }

    fn correct(
        &self,
        hub: &Hub,
        event_id: &str,
        slot: usize,
        person: Option<&str>,
        only_if: Option<&str>,
    ) -> Result<(), FacesError> {
        let settings = self.settings();
        // Le verrou d'abord : un oubli ou une autre correction peut décaler les rangs.
        let mut library = lock(&self.library);
        let current = hub
            .detection()
            .store()
            .get(event_id)
            .and_then(|e| e.faces.get(slot).cloned())
            .ok_or(FacesError::NotFound)?;
        if only_if.is_some() && current.person.as_deref() != only_if {
            return Err(FacesError::NotFound);
        }
        if current.person.as_deref() == person {
            return Ok(());
        }
        // Toutes les signatures de ce visage (plusieurs si deux visages ont été réunis).
        let signatures = library.find_all_by_link(event_id, slot);
        if signatures.is_empty() {
            // Un visage trop flou, de profil ou trop petit (ou une personne vue sans visage) n'a laissé ni
            // signature ni vignette : il n'y a rien à rattacher à quelqu'un.
            return Err(FacesError::Invalid(
                "ce visage est inexploitable (flou, de profil ou trop petit) : il n'a pas été gardé et ne peut pas être nommé",
            ));
        }
        for signature in &signatures {
            library.move_signature(signature, person, |n| settings.threshold(n), now())?;
        }
        let changed: Vec<DetectionEventView> =
            Self::set_slot(hub, &mut library, event_id, slot, person)
                .into_iter()
                .collect();
        drop(library);
        Self::publish(hub, &changed);
        Ok(())
    }

    /// Donne (ou retire) l'accord d'un compte. **Le retrait efface aussi son visage** : une donnée
    /// biométrique ne reste pas sans accord.
    pub fn set_consent(&self, hub: &Hub, person: &str, on: bool) -> Result<(), FacesError> {
        lock(&self.library).set_consent(person, on)?;
        if !on {
            self.forget(hub, person)?;
        }
        Ok(())
    }

    /// « Oublier mon visage » : toutes les signatures et vignettes de la personne sont effacées, et
    /// ses anciens événements repassent à « Personne » (son entrée disparaît de `faces`). Rend le
    /// nombre de signatures effacées. Marche allumée ou non, avec ou sans moteur.
    pub fn forget(&self, hub: &Hub, person: &str) -> Result<usize, FacesError> {
        let mut library = lock(&self.library);
        let count = library.forget(person)?;
        let changed = hub.detection().store().strip_person(person);
        for (event, removed) in &changed {
            library.shift_slots(&event.id, removed);
        }
        drop(library);
        let events: Vec<DetectionEventView> = changed.into_iter().map(|(e, _)| e).collect();
        Self::publish(hub, &events);
        Ok(count)
    }

    /// Oublie le visage d'un compte **désactivé ou disparu** (la personne ne peut plus se connecter pour
    /// le faire elle-même) : signatures, vignettes, accord, et son nom sur les anciens passages. Rend le
    /// nombre de signatures effacées. Un compte actif, lui, s'oublie seul (« Oublier mon visage »).
    pub fn forget_account(&self, hub: &Hub, person: &str) -> Result<usize, FacesError> {
        if library::is_contact_id(person) {
            return Err(FacesError::Invalid(
                "c'est un contact : utilisez « Oublier ce contact »",
            ));
        }
        let mut library = lock(&self.library);
        library.set_consent(person, false)?;
        let count = library.forget(person)?;
        let changed = hub.detection().store().strip_person(person);
        for (event, removed) in &changed {
            library.shift_slots(&event.id, removed);
        }
        drop(library);
        let events: Vec<DetectionEventView> = changed.into_iter().map(|(e, _)| e).collect();
        Self::publish(hub, &events);
        Ok(count)
    }

    /// La purge périodique (au démarrage puis toutes les heures, même sans passage) : aucune signature
    /// d'inconnu ne dépasse 7 jours (par âge de chaque signature), et les personnes dont le compte a
    /// **disparu** sont effacées. Rend le nombre de signatures d'inconnus retirées.
    pub fn purge(&self, hub: &Hub) -> usize {
        let removed =
            lock(&self.library).prune(now(), crate::detection::store::RETENTION.as_secs_f64());
        let gone: Vec<String> = {
            let library = lock(&self.library);
            let mut all = library.consenting();
            all.extend(library.people());
            all.sort();
            all.dedup();
            all.into_iter()
                .filter(|p| !library.is_contact(p) && !hub.account_known(p))
                .collect()
        };
        for person in gone {
            if let Err(e) = self.forget_account(hub, &person) {
                log::warn!("visages : compte disparu non effacé : {e}");
            } else {
                log::info!("visages : un compte a disparu, son visage est effacé");
            }
        }
        removed
    }

    // -----------------------------------------------------------------------
    // Contacts sans compte
    // -----------------------------------------------------------------------

    /// Ajoute un contact sans compte. `agreed_by` : le compte qui atteste « La personne a donné son
    /// accord » (pour un enfant, l'accord d'un parent). Rend son identifiant.
    pub fn add_contact(
        &self,
        hub: &Hub,
        name: &str,
        agreed_by: &str,
        child: bool,
        counts_as_house: bool,
    ) -> Result<String, FacesError> {
        let contact =
            lock(&self.library).add_contact(name, agreed_by, child, counts_as_house, now())?;
        hub.publish_faces_changed();
        Ok(contact.id)
    }

    /// Renomme un contact ou change sa case « Compter comme gens de la maison » (ne vaut que pour
    /// les passages suivants).
    pub fn update_contact(
        &self,
        hub: &Hub,
        id: &str,
        name: Option<&str>,
        counts_as_house: Option<bool>,
    ) -> Result<(), FacesError> {
        lock(&self.library).update_contact(id, name, counts_as_house)?;
        hub.publish_faces_changed();
        Ok(())
    }

    /// Oubli complet d'un contact : signatures, vignettes, fichier, accord, fiche, et son nom
    /// disparaît des passages (ils repassent à « Personne »). Rend le nombre de signatures effacées.
    pub fn forget_contact(&self, hub: &Hub, id: &str) -> Result<usize, FacesError> {
        let mut library = lock(&self.library);
        let count = library.forget_contact(id)?;
        let changed = hub.detection().store().strip_person(id);
        for (event, removed) in &changed {
            library.shift_slots(&event.id, removed);
        }
        drop(library);
        let events: Vec<DetectionEventView> = changed.into_iter().map(|(e, _)| e).collect();
        Self::publish(hub, &events);
        Ok(count)
    }

    /// « Tout effacer » (fenêtre du serveur, et en éteignant l'interrupteur si on le choisit) :
    /// tout le dossier des visages et le champ `faces` de tous les événements.
    pub fn erase_all(&self, hub: &Hub) -> Result<usize, FacesError> {
        let count = lock(&self.library).erase_all()?;
        let store = hub.detection().store();
        let events: Vec<DetectionEventView> = store
            .all()
            .iter()
            .filter(|e| !e.faces.is_empty())
            .filter_map(|e| store.edit_faces(&e.id, Vec::clear))
            .collect();
        Self::publish(hub, &events);
        Ok(count)
    }

    /// Le moteur factice des essais, branché d'un coup.
    #[cfg(test)]
    pub(crate) fn use_fake_engine(&self) {
        self.set_engine(Some(Arc::new(fake::FakeEngine)));
    }

    #[cfg(test)]
    pub(crate) fn library(&self) -> MutexGuard<'_, Library> {
        lock(&self.library)
    }
}

/// Le fil des visages : une tâche à la fois, jusqu'à l'arrêt ou la disparition du hub.
fn worker(shared: &Shared, hub: &Weak<Hub>) {
    loop {
        let job = {
            let mut queue = lock(&shared.queue);
            loop {
                if queue.closed {
                    return;
                }
                if let Some(job) = queue.jobs.pop_front() {
                    break job;
                }
                queue = shared.wake.wait(queue).unwrap_or_else(|e| e.into_inner());
            }
        };
        let Some(hub) = hub.upgrade() else { return };
        hub.detection().faces().process(&hub, &job);
    }
}
