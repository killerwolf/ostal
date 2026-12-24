//! Notifications web push de l'app web (ticket n° 17) : l'iPhone ou l'iPad reçoit une alerte même
//! quand l'app web est fermée (PWA ajoutée à l'écran d'accueil, iOS 16.4 ou plus). Voir
//! `docs/notifications.md`.
//!
//! # La chaîne
//!
//! ```text
//! règle « Notifier » (Event::Notification) ─┐
//! passage détecté, clos ou décrit (watcher) ─┼─▶ texte nettoyé (content.rs) ─▶ file bornée (64)
//! pile faible, appareil injoignable (Hub) ──┘
//!                    fil « notifications » : pour chaque abonnement qui veut la catégorie,
//!                    chiffrement RFC 8291 (crypto.rs) + jeton VAPID ─▶ curl ─▶ service de push
//!                    (Apple : web.push.apple.com) ─▶ appareil (service worker de l'app web)
//! ```
//!
//! - **Rien ne bloque** : le fil des événements, l'analyse des caméras et les règles ne font que
//!   déposer un message dans la file ; un seul fil envoie.
//! - **Ce qui sort du Mac** : le message chiffré de bout en bout (seul l'appareil le déchiffre),
//!   l'adresse d'abonnement et le jeton VAPID, vers le service de push de l'appareil seulement.
//! - **Abonnement mort** (404, 410) : oublié aussitôt. Réseau coupé, 429 et 5xx : le message attend
//!   et repart, sans retarder les autres (voir [`retry`]). Autre refus : abandonné.
//! - **Avant chaque essai**, le message doit encore être vrai et utile (voir [`Push::still_true`]).
//! - **Démonstration** : rien n'est écrit ni envoyé (les abonnements restent en mémoire).

pub mod content;
pub mod crypto;
mod episode;
pub mod links;
mod retry;
pub mod store;
pub mod transport;

#[cfg(test)]
pub(crate) mod tests;

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, Weak};
use std::time::{Duration, Instant};

use protocol::mode::HomeMode;
use protocol::wire::{
    CameraProblem, CameraStatus, DetectionEventView, PushCategories, PushPayload, PushStatus,
    PushSubscribeRequest, PushSubscriptionView, PushUpdateRequest, PUSH_LABEL_MAX,
    PUSH_MAX_SUBSCRIPTIONS,
};

use crate::events::{now_unix, Event, MeasureKind, NodeStatus, StateKind};
use crypto::VapidKey;
use links::{Link, LinkFilter};
use store::{Files, Stored, Subscription};
use transport::{PushRequest, Transport};

/// Messages en attente au plus ; au-delà, le plus ancien part (une ligne au journal).
pub const QUEUE_MAX: usize = 64;
/// Pile faible : en dessous (%), un message ; il n'y en a pas d'autre avant de repasser au-dessus
/// de [`BATTERY_REARM`].
pub const BATTERY_LOW: f64 = 15.0;
pub const BATTERY_REARM: f64 = 20.0;
/// Une mesure plus ancienne (historique rejoué au démarrage) ne déclenche rien.
const RECENT_S: f64 = 600.0;
/// Un appareil injoignable depuis plus longtemps est signalé (une fois par panne).
pub const UNREACHABLE_AFTER: Duration = Duration::from_secs(10 * 60);
/// Quand une panne s'annonce, celles qui durent déjà depuis ce délai partent dans le même message. Une
/// coupure commune ne se voit pas partout en même temps : un appareil branché se tait jusqu'à 5 minutes
/// avant d'être dit injoignable. Au bout de 10 minutes pour le premier, les autres le sont donc depuis 5
/// minutes environ. Rien n'est retardé.
const OUTAGE_JOIN: Duration = Duration::from_secs(4 * 60);
/// Une annonce de panne que personne n'a reçue (refusée, périmée) repart au plus à ce rythme.
const OUTAGE_AGAIN: Duration = Duration::from_secs(3600);
/// Le fil vérifie les pannes à ce rythme.
const TICK: Duration = Duration::from_secs(30);
/// Nouvel essai du message « Ouvrez Ostal… » après un envoi raté.
const REMIND_RETRY_S: f64 = 3600.0;
/// Passages déjà notifiés retenus (un seul message par passage).
const SENT_KEPT: usize = 256;
/// Au plus une question « Est-ce bien vous ? » par personne dans ce délai ; ensuite, les passages
/// redonnent l'alerte ordinaire.
pub const QUESTION_GAP: Duration = Duration::from_secs(10 * 60);
/// Attente avant le premier nouvel essai d'un message ; elle double ensuite.
const FIRST_RETRY: Duration = Duration::from_secs(2);
/// Un message parti avec plus de retard que cela (secondes) dit l'heure de l'événement.
const LATE_S: f64 = 60.0;

/// Ce qu'annonce un message (et ce qu'un appareil choisit de recevoir).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    Rules,
    Detections,
    Battery,
    Unreachable,
    /// Une demande d'un agent d'IA à valider (envoyée à une seule personne).
    AgentRequests,
    /// « Ouvrez Ostal… », envoyé à des appareils précis, quels que soient leurs choix.
    Reopen,
}

impl Category {
    fn wanted_by(self, c: &PushCategories) -> bool {
        match self {
            Category::Rules => c.rules,
            Category::Detections => c.detections,
            Category::Battery => c.battery,
            Category::Unreachable => c.unreachable,
            Category::AgentRequests => c.agent_requests,
            Category::Reopen => true,
        }
    }

    /// Urgence (`Urgency`) et durée de vie (`TTL`, s) chez le service de push : une alarme part
    /// tout de suite et ne sert plus à rien après une heure ; une pile faible peut attendre.
    fn delivery(self) -> (&'static str, u64) {
        match self {
            Category::Rules | Category::Detections => ("high", 3600),
            Category::Battery => ("normal", 24 * 3600),
            Category::Unreachable => ("normal", 6 * 3600),
            // Une demande expire au bout de 5 minutes : plus aucun intérêt après.
            Category::AgentRequests => ("high", 300),
            // Un téléphone éteint quelques jours le reçoit encore avant l'échéance.
            Category::Reopen => ("normal", links::REMIND_S as u64),
        }
    }
}

/// Un refus d'une demande d'un client (texte court, renvoyé comme détail d'erreur).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PushError {
    Invalid(&'static str),
    TooMany,
    NotFound,
    Disabled,
    Storage,
    /// Une personne a retiré l'accès de cet appareil : il ne se réabonne pas tout seul.
    Refused,
}

struct Job {
    /// Les abonnements qui ont coché « Ne pas me prévenir pour les gens de la maison » ne reçoivent
    /// pas ce message (passage où toutes les personnes vues sont reconnues, en Présent ou Nuit).
    house_only: bool,
    /// Un seul abonnement (notification d'essai) ; sinon tous ceux qui veulent la catégorie.
    target: Option<String>,
    /// Les abonnements de cette personne seulement (jamais ceux sans propriétaire).
    owner: Option<String>,
    /// Les personnes qui reçoivent à la place une question « Est-ce bien vous ? » : leurs appareils
    /// ne reçoivent pas ce message.
    except: Vec<String>,
    category: Option<Category>,
    /// Le passage dont parle ce message : un seul message par appareil et par caméra tant que les
    /// passages s'enchaînent (voir [`episode`]). `None` : le message part toujours.
    passage: Option<episode::Passage>,
    /// La pile faible annoncée : remontée, le message ne part plus.
    trouble: Option<Arc<Trouble>>,
    /// Les pannes annoncées ensemble : le texte est refait à chaque essai, sans celles qui sont finies
    /// (toutes finies : le message ne part plus). Vide : le message parle d'autre chose.
    down: Vec<Down>,
    /// Quand le message a été mis en file (secondes Unix, posé par [`Push::enqueue`]).
    at: f64,
    payload: PushPayload,
}

impl Job {
    fn new(category: Option<Category>, payload: PushPayload) -> Job {
        Job {
            house_only: false,
            target: None,
            owner: None,
            except: Vec::new(),
            category,
            passage: None,
            trouble: None,
            down: Vec::new(),
            at: 0.0,
            payload,
        }
    }

    /// Le texte à envoyer maintenant : une annonce de pannes ne nomme que ce qui ne répond toujours pas.
    fn text(&self) -> PushPayload {
        let left: Vec<&Down> = self.down.iter().filter(|d| !d.trouble.is_over()).collect();
        if left.is_empty() {
            return self.payload.clone();
        }
        PushPayload {
            tag: self.payload.tag.clone(),
            ..unreachable_text(&left)
        }
    }

    /// Urgence et durée de vie (s).
    fn delivery(&self) -> (&'static str, u64) {
        self.category.map_or(("normal", 600), Category::delivery)
    }

    fn is_urgent(&self) -> bool {
        self.delivery().0 == "high"
    }

    /// Au-delà (secondes Unix), le message ne part plus.
    fn expires(&self) -> f64 {
        self.at + self.delivery().1 as f64
    }

    /// Les deux messages vont-ils toujours aux mêmes appareils, quels que soient leurs choix ? (tout ce
    /// que lit [`Job::is_for`])
    fn same_audience(&self, other: &Job) -> bool {
        self.category == other.category
            && self.target == other.target
            && self.owner == other.owner
            && self.house_only == other.house_only
            && self.except == other.except
    }

    /// Cet appareil doit-il recevoir ce message ? Revu à chaque essai : un choix a pu changer
    /// pendant l'attente. (Coupé ou désactivé : voir [`Push::receiver`].)
    fn is_for(&self, s: &Subscription) -> bool {
        // L'app a été ouverte, ou l'appareil est déjà prévenu : plus rien à demander.
        let reopen = self.category == Some(Category::Reopen);
        if reopen && (s.connection_id.is_some() || s.reminded_at.is_some()) {
            return false;
        }
        self.owner
            .as_deref()
            .is_none_or(|owner| s.user_id.as_deref() == Some(owner))
            && !(self.house_only && s.categories.skip_house)
            && !s.user_id.as_ref().is_some_and(|u| self.except.contains(u))
            && match (&self.target, self.category) {
                (Some(id), _) => &s.id == id,
                (None, Some(c)) => c.wanted_by(&s.categories),
                (None, None) => false,
            }
    }
}

/// Une pile faible ou une panne annoncée. Tant qu'un message en parle (en file ou en attente), ce
/// repère existe ; il disparaît avec le dernier, parti ou abandonné.
#[derive(Default)]
struct Trouble {
    /// L'appareil dont la pile est faible (`None` : une panne).
    battery_of: Option<u64>,
    /// La pile est remontée, l'appareil est revenu ou n'est plus là : le message serait faux.
    over: AtomicBool,
    /// Une panne : un téléphone au moins a reçu l'annonce.
    told: AtomicBool,
}

impl Trouble {
    fn end(&self) {
        self.over.store(true, Ordering::SeqCst);
    }

    fn is_over(&self) -> bool {
        self.over.load(Ordering::SeqCst)
    }

    fn is_told(&self) -> bool {
        self.told.load(Ordering::SeqCst)
    }
}

/// L'annonce d'une pile faible.
struct BatteryAlert {
    /// Existe encore : un message est en file ou attend.
    message: Weak<Trouble>,
    /// Reçue par un appareil au moins (aussi sur disque, sauf si l'écriture a échoué).
    told: bool,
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

/// Un passage n'est notifié qu'une fois : à sa fin, ou à l'arrivée de sa description si elle est
/// attendue (voir [`Push::detection_closed`]).
#[derive(Default)]
struct Detections {
    pending: HashMap<String, Waiting>,
    sent: VecDeque<String>,
}

/// Ce qui part pour un passage (voir [`Push::plan_detection`]).
struct Planned {
    alert: PushPayload,
    house_only: bool,
    /// Les questions « Est-ce bien vous ? » : (compte, message).
    questions: Vec<(String, PushPayload)>,
    passage: episode::Passage,
}

/// Ce qu'un passage attend avant de partir : sa description (ticket n° 19) et/ou la reconnaissance
/// de ses visages.
#[derive(Debug, Clone, Copy)]
struct Waiting {
    description: bool,
    faces: bool,
}

/// Le contexte d'un message de détection : le mode de la maison (la règle « reconnu : pas de
/// notification » ne vaut qu'en Présent et Nuit) et le nom d'un compte (titre « Personne · Anna »).
pub struct DetectionCtx<'a> {
    pub mode: HomeMode,
    pub name_of: &'a dyn Fn(&str) -> String,
    /// Cette personne a-t-elle un compte ? Seuls les comptes reçoivent la question « Est-ce bien
    /// vous ? » (jamais un contact sans compte).
    pub is_account: &'a dyn Fn(&str) -> bool,
}

impl DetectionCtx<'_> {
    /// Sans visages ni mode particulier (essais, anciens appels).
    fn plain() -> DetectionCtx<'static> {
        DetectionCtx {
            mode: HomeMode::Present,
            name_of: &|_| "Quelqu'un".to_string(),
            is_account: &|_| false,
        }
    }
}

/// Ce qui peut tomber en panne. Un appareil ponté et une caméra peuvent porter le même numéro.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Faulty {
    Device(u64),
    Camera(u64),
}

/// Une panne en cours.
struct Outage {
    since: Instant,
    name: Option<String>,
    /// La dernière annonce mise en file. Reçue ou non : voir [`Trouble::told`].
    announced: Option<Instant>,
    trouble: Arc<Trouble>,
    /// Caméra : pourquoi elle ne donne plus d'image.
    problem: Option<CameraProblem>,
    /// Caméra : le début de la panne d'après son suivi. Une autre valeur : elle est revenue entre-temps.
    seen: Option<u64>,
}

impl Outage {
    fn new(since: Instant, name: Option<String>, seen: Option<u64>) -> Outage {
        Outage {
            since,
            name,
            announced: None,
            trouble: Arc::default(),
            problem: None,
            seen,
        }
    }

    /// Un message en parle encore (en file, ou en attente d'un nouvel essai).
    fn has_message(&self) -> bool {
        Arc::strong_count(&self.trouble) > 1
    }

    /// À annoncer : personne ne l'a reçue, aucun message n'en parle, et le dernier est assez ancien.
    fn is_untold(&self, now: Instant) -> bool {
        let again = |at: Instant| now.saturating_duration_since(at) >= OUTAGE_AGAIN;
        !self.trouble.is_told() && !self.has_message() && self.announced.is_none_or(again)
    }
}

/// Une panne dans un message.
struct Down {
    name: Option<String>,
    /// Une caméra, et pourquoi elle ne donne plus d'image.
    camera: Option<CameraProblem>,
    minutes: u64,
    trouble: Arc<Trouble>,
}

fn unreachable_text(down: &[&Down]) -> PushPayload {
    let down: Vec<content::Unreachable<'_>> = down
        .iter()
        .map(|d| content::Unreachable {
            name: d.name.as_deref(),
            camera: d.camera,
            minutes: d.minutes,
        })
        .collect();
    content::unreachable(&|s| s.to_string(), &down)
}

/// Une caméra, pour l'annonce des pannes.
#[derive(Debug, Clone)]
pub struct CameraWatch {
    pub id: u64,
    /// Déjà nettoyé.
    pub name: String,
    /// En Surveillance dans le mode du moment, avec quelque chose à détecter.
    pub watched: bool,
    pub status: CameraStatus,
}

/// Les caméras du moment (`None` : le serveur s'arrête).
pub type CameraSource = Arc<dyn Fn() -> Option<Vec<CameraWatch>> + Send + Sync>;

/// Le résultat d'un envoi à un appareil.
#[derive(Debug, PartialEq, Eq)]
enum Delivery {
    Sent,
    /// 404 ou 410 : l'abonnement n'existe plus (app supprimée, autorisation retirée).
    Gone,
    /// Réseau coupé ou service saturé : à réessayer, pas avant `after` si le service le demande.
    Later {
        why: String,
        after: Option<Duration>,
    },
    /// Refusé : un nouvel essai n'y changerait rien.
    Failed(String),
}

/// L'heure : `mono` pour les attentes entre deux essais, `unix` pour l'âge des messages (elle avance
/// aussi quand le Mac dort).
#[derive(Clone, Copy)]
struct Now {
    mono: Instant,
    unix: f64,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Répond par oui ou non pour une personne.
pub type OwnerFilter = Arc<dyn Fn(&str) -> bool + Send + Sync>;

pub struct Push {
    files: Files,
    vapid: VapidKey,
    stored: Mutex<Stored>,
    transport: Mutex<Arc<dyn Transport>>,
    shared: Arc<Shared>,
    worker_started: Mutex<bool>,
    detections: Mutex<Detections>,
    outages: Mutex<BTreeMap<Faulty, Outage>>,
    /// Les caméras, relues à chaque tour. Appelé sans aucun verrou d'ici (il prend celui du hub).
    cameras: Mutex<Option<CameraSource>>,
    /// L'état d'un abonnement d'après sa personne et sa connexion (voir [`links`]). Sans filtre :
    /// tout le monde reçoit.
    link: Mutex<Option<LinkFilter>>,
    /// Les abonnements coupés que le disque n'a pas pu oublier : plus aucun envoi, et
    /// [`Push::sweep_links`] recommence. Se prend sous `stored`, jamais l'inverse.
    blocked: Mutex<HashSet<String>>,
    /// Pour chaque abonnement à prévenir (« Ouvrez Ostal… ») : pas de nouvel essai avant cette heure
    /// (infini : parti, même si le disque n'a pas pu le noter).
    reminders: Mutex<HashMap<String, f64>>,
    /// Les annonces de pile faible en cours, par appareil.
    batteries: Mutex<HashMap<u64, BatteryAlert>>,
    /// Les messages qui attendent un nouvel essai.
    retries: Mutex<retry::Lines>,
    /// Voir [`FIRST_RETRY`].
    first_retry: Mutex<Duration>,
    /// Cette personne a-t-elle encore une demande d'agent à valider ? (sans filtre : oui)
    request_pending: Mutex<Option<OwnerFilter>>,
    /// Tests : le temps ajouté à l'heure du Mac.
    #[cfg(test)]
    ahead: Mutex<Duration>,
    /// Quand chaque personne a reçu sa dernière question « Est-ce bien vous ? » : au plus une toutes
    /// les [`QUESTION_GAP`] (puis l'alerte ordinaire).
    questions: Mutex<HashMap<String, Instant>>,
    question_gap: Mutex<Duration>,
    /// Ce que chaque appareil a déjà reçu pour chaque caméra.
    episodes: Mutex<episode::Episodes>,
}

impl Push {
    /// Lit `serveur/push-vapid.json` et `serveur/push.json` (créés au besoin). En démonstration,
    /// rien n'est lu ni écrit, et rien ne part.
    pub fn new(data_dir: &Path, demo: bool) -> Push {
        let server_dir = if demo {
            None
        } else {
            match crate::security::server_dir(data_dir) {
                Ok(dir) => Some(dir),
                Err(e) => {
                    log::error!("notifications : dossier du serveur inutilisable : {e:#}");
                    None
                }
            }
        };
        if !demo {
            crate::descriptions::clean_leftover_bodies(transport::BODY_PREFIX);
        }
        let files = Files::new(server_dir.as_deref());
        let (vapid, created) = files.load_or_create_vapid().unwrap_or_else(|e| {
            log::error!("notifications : clé VAPID non enregistrée, en mémoire seulement : {e:#}");
            (VapidKey::generate().expect("clé VAPID"), true)
        });
        let mut stored = files.load();
        if created && !stored.subscriptions.is_empty() {
            log::warn!(
                "notifications : nouvelle clé VAPID, {} abonnement(s) oublié(s) : réabonnez les appareils",
                stored.subscriptions.len()
            );
            stored.subscriptions.clear();
            if let Err(e) = files.save(&stored) {
                log::warn!("notifications : {e:#}");
            }
        }
        // Les abonnements d'avant les comptes nominatifs reviennent au premier utilisateur.
        if let Some(dir) = &server_dir {
            if stored.subscriptions.iter().any(|s| s.user_id.is_none()) {
                if let Some(first) = crate::security::account::first_user_id(dir) {
                    for sub in stored
                        .subscriptions
                        .iter_mut()
                        .filter(|s| s.user_id.is_none())
                    {
                        sub.user_id = Some(first.clone());
                    }
                    match files.save(&stored) {
                        Ok(()) => log::info!(
                            "notifications : abonnements existants rattachés au premier utilisateur"
                        ),
                        Err(e) => log::warn!("notifications : {e:#}"),
                    }
                }
            }
        }
        // Ceux d'avant le lien avec une connexion ont une échéance.
        if links::set_deadline(&mut stored, now_unix()) {
            if let Err(e) = files.save(&stored) {
                log::warn!("notifications : {e:#}");
            }
        }
        let transport: Arc<dyn Transport> = if demo || cfg!(test) {
            Arc::new(transport::NullTransport)
        } else {
            Arc::new(transport::CurlTransport::default())
        };
        Push {
            files,
            vapid,
            stored: Mutex::new(stored),
            transport: Mutex::new(transport),
            shared: Arc::new(Shared {
                queue: Mutex::new(Queue::default()),
                wake: Condvar::new(),
            }),
            worker_started: Mutex::new(false),
            detections: Mutex::new(Detections::default()),
            outages: Mutex::new(BTreeMap::new()),
            cameras: Mutex::new(None),
            link: Mutex::new(None),
            blocked: Mutex::new(HashSet::new()),
            reminders: Mutex::new(HashMap::new()),
            batteries: Mutex::new(HashMap::new()),
            retries: Mutex::new(retry::Lines::default()),
            first_retry: Mutex::new(FIRST_RETRY),
            request_pending: Mutex::new(None),
            #[cfg(test)]
            ahead: Mutex::new(Duration::ZERO),
            questions: Mutex::new(HashMap::new()),
            question_gap: Mutex::new(QUESTION_GAP),
            episodes: Mutex::new(episode::Episodes::default()),
        }
    }

    /// Rattache à `user_id` les abonnements d'avant les comptes nominatifs (sans propriétaire).
    /// Idempotent : sans abonnement orphelin, rien n'est écrit. Les abonnements, leurs clés et
    /// leurs catégories restent tels quels.
    pub fn adopt_unowned(&self, user_id: &str) -> Result<usize, PushError> {
        self.update_stored(|s| {
            let mut n = 0;
            for sub in s.subscriptions.iter_mut().filter(|x| x.user_id.is_none()) {
                sub.user_id = Some(user_id.to_string());
                n += 1;
            }
            n
        })
    }

    /// Dit quels abonnements vivent encore (compte actif, même mot de passe) : les autres ne
    /// reçoivent plus de notifications.
    pub fn set_link_filter(&self, filter: LinkFilter) {
        *lock(&self.link) = Some(filter);
    }

    /// Chaque minute : prévient une fois les appareils d'avant la mise à jour qui vont s'arrêter, et
    /// oublie les abonnements finis (le filtre les prive déjà de tout envoi).
    pub fn sweep_links(self: &Arc<Self>) {
        self.sweep_links_at(self.now().unix);
    }

    fn sweep_links_at(self: &Arc<Self>, now: f64) {
        let filter = lock(&self.link).clone();
        let mut waiting = links::to_remind(&lock(&self.stored), now, filter.as_ref());
        // Un message qui attend le réseau suffit ; refusé ou abandonné, il repart, une fois par heure
        // ([`Push::attempt`] note ceux qui sont partis).
        waiting.retain(|id| {
            let reminds = |job: &Job| job.category == Some(Category::Reopen);
            if lock(&self.retries).waits_for(id, reminds) {
                return false;
            }
            let mut next = lock(&self.reminders);
            let due = next.get(id).is_none_or(|t| now >= *t);
            if due {
                next.insert(id.clone(), now + REMIND_RETRY_S);
            }
            due
        });
        for id in waiting {
            self.enqueue(Job {
                target: Some(id),
                ..Job::new(Some(Category::Reopen), content::reopen_message())
            });
        }
        let n = self.update_stored(|s| {
            let until = s.unlinked_until;
            let blocked = lock(&self.blocked).clone();
            links::retire(s, false, now, |sub| {
                blocked.contains(&sub.id)
                    || links::link_of(sub, until, now, filter.as_ref()) == Link::Dead
            })
        });
        if let Ok(n @ 1..) = n {
            log::info!("notifications : {n} abonnement(s) fini(s) oublié(s)");
        }
    }

    /// Oublie les abonnements d'une connexion coupée ou déconnectée (`owner` : limite à une
    /// personne), et ceux **sans connexion** des personnes `unlinked_of` : l'un d'eux peut venir de
    /// l'appareil coupé. Aucun refus n'est retenu : un appareil encore connecté revient en ouvrant
    /// l'app. Rend leur nombre ; `Err` : ils ne reçoivent plus rien, mais le disque n'a pas pu les
    /// oublier.
    pub fn drop_connection(
        &self,
        owner: Option<&str>,
        connection_id: &str,
        unlinked_of: &[String],
    ) -> Result<usize, PushError> {
        let hit = |sub: &Subscription| match &sub.connection_id {
            Some(c) => c == connection_id && owns(owner, sub),
            None => sub
                .user_id
                .as_ref()
                .is_some_and(|u| unlinked_of.contains(u)),
        };
        {
            let stored = lock(&self.stored);
            let ids = stored.subscriptions.iter().filter(|s| hit(s));
            lock(&self.blocked).extend(ids.map(|s| s.id.clone()));
        }
        self.update_stored(|s| links::retire(s, false, now_unix(), hit))
    }

    /// D'où viennent les caméras dont la panne s'annonce.
    pub fn set_camera_source(&self, source: CameraSource) {
        *lock(&self.cameras) = Some(source);
    }

    /// Dit si une personne a encore une demande d'agent à valider : une demande déjà traitée dans
    /// l'app ne donne plus de notification.
    pub fn set_request_filter(&self, filter: OwnerFilter) {
        *lock(&self.request_pending) = Some(filter);
    }

    /// Remplace l'envoi (tests d'intégration : un faux service local, jamais le réseau).
    pub fn set_transport(&self, transport: Arc<dyn Transport>) {
        *lock(&self.transport) = transport;
    }

    fn now(&self) -> Now {
        #[cfg(test)]
        let ahead = *lock(&self.ahead);
        #[cfg(not(test))]
        let ahead = Duration::ZERO;
        Now {
            mono: Instant::now() + ahead,
            unix: now_unix() + ahead.as_secs_f64(),
        }
    }

    #[cfg(test)]
    pub(crate) fn set_first_retry(&self, wait: Duration) {
        *lock(&self.first_retry) = wait;
    }

    /// Tests : pas de fil, les messages sont envoyés par [`Push::run_pending`].
    #[cfg(test)]
    pub(crate) fn manual(&self) {
        *lock(&self.worker_started) = true;
    }

    /// Tests : envoie ce qui est en file et fait les nouveaux essais dont l'heure est venue.
    #[cfg(test)]
    pub(crate) fn run_pending(&self) {
        loop {
            let job = lock(&self.shared.queue).jobs.pop_front();
            if !self.step(job) {
                return;
            }
        }
    }

    /// Tests : le temps passe, et les nouveaux essais se font à leur heure.
    #[cfg(test)]
    pub(crate) fn advance(&self, time: Duration) {
        self.run_pending();
        let end = *lock(&self.ahead) + time;
        loop {
            // Le verrou est rendu avant l'envoi, qui le reprend.
            let due = lock(&self.retries).next_due();
            let Some(due) = due else { break };
            let wait = due.saturating_duration_since(self.now().mono);
            if *lock(&self.ahead) + wait > end {
                break;
            }
            *lock(&self.ahead) += wait;
            self.run_pending();
        }
        *lock(&self.ahead) = end;
        self.run_pending();
    }

    pub fn public_key(&self) -> String {
        self.vapid.public_key_b64()
    }

    /// Tous les abonnements (fenêtre du serveur).
    pub fn status(&self) -> PushStatus {
        self.status_of(None)
    }

    /// Les abonnements de cette personne seulement, jamais ceux des autres (app web).
    pub fn status_for(&self, owner: &str) -> PushStatus {
        self.status_of(Some(owner))
    }

    fn status_of(&self, owner: Option<&str>) -> PushStatus {
        let stored = lock(&self.stored);
        PushStatus {
            enabled: stored.enabled,
            public_key: self.public_key(),
            subscriptions: stored
                .subscriptions
                .iter()
                .filter(|s| owner.is_none_or(|o| s.user_id.as_deref() == Some(o)))
                .map(view)
                .collect(),
        }
    }

    pub fn enabled(&self) -> bool {
        lock(&self.stored).enabled
    }

    fn update_stored<R>(&self, change: impl FnOnce(&mut Stored) -> R) -> Result<R, PushError> {
        let mut stored = lock(&self.stored);
        let mut next = stored.clone();
        let result = change(&mut next);
        if next != *stored {
            self.files.save(&next).map_err(|e| {
                log::error!("notifications : {e:#}");
                PushError::Storage
            })?;
            *stored = next;
        }
        // Ceux que le disque a oubliés n'ont plus à être retenus.
        lock(&self.blocked).retain(|id| stored.subscriptions.iter().any(|s| &s.id == id));
        Ok(result)
    }

    /// Le réglage général (fenêtre du serveur, app web).
    pub fn set_enabled(&self, enabled: bool) -> Result<(), PushError> {
        self.update_stored(|s| s.enabled = enabled)?;
        log::info!(
            "notifications : {}",
            if enabled { "activées" } else { "coupées" }
        );
        Ok(())
    }

    /// Enregistre un abonnement sans propriétaire (ou met à jour celui de la même adresse).
    pub fn subscribe(
        &self,
        request: PushSubscribeRequest,
        user_agent: &str,
    ) -> Result<PushSubscriptionView, PushError> {
        self.subscribe_inner(None, None, request, user_agent)
    }

    /// Enregistre l'abonnement d'un appareil au nom de cette personne (ou met à jour celui de la
    /// même adresse, qui lui revient : le téléphone a changé de compte).
    pub fn subscribe_for(
        &self,
        owner: &str,
        request: PushSubscribeRequest,
        user_agent: &str,
    ) -> Result<PushSubscriptionView, PushError> {
        self.subscribe_inner(Some(owner), None, request, user_agent)
    }

    /// Comme [`Push::subscribe_for`], rattaché à la connexion qui le demande (voir [`links`]).
    pub fn subscribe_from(
        &self,
        owner: &str,
        from: links::Origin<'_>,
        request: PushSubscribeRequest,
        user_agent: &str,
    ) -> Result<PushSubscriptionView, PushError> {
        self.subscribe_inner(Some(owner), Some(from), request, user_agent)
    }

    fn subscribe_inner(
        &self,
        owner: Option<&str>,
        from: Option<links::Origin<'_>>,
        request: PushSubscribeRequest,
        user_agent: &str,
    ) -> Result<PushSubscriptionView, PushError> {
        let connection_id = from.map(|f| f.connection_id);
        let refused = PushError::Invalid("adresse d'abonnement refusée (service de push inconnu)");
        let raw = request.endpoint.trim();
        if transport::service_of(raw).is_none() {
            return Err(refused);
        }
        // L'adresse normalisée (hôte en minuscules…) : c'est elle qui est gardée, comparée et
        // envoyée, et elle est vérifiée de nouveau.
        let endpoint = url::Url::parse(raw)
            .map(|u| u.as_str().to_string())
            .map_err(|_| refused.clone())?;
        if transport::service_of(&endpoint).is_none() {
            return Err(refused);
        }
        let p256dh = crypto::b64url_decode(&request.keys.p256dh)
            .filter(|k| k.len() == crypto::PUBLIC_KEY_LEN && k[0] == 0x04)
            .ok_or(PushError::Invalid("clé p256dh invalide"))?;
        // Un point qui n'est pas sur la courbe serait refusé à chaque envoi : refusé tout de suite.
        if crypto::encrypt(&p256dh, &[0u8; crypto::AUTH_LEN], b"").is_err() {
            return Err(PushError::Invalid("clé p256dh invalide"));
        }
        let auth = crypto::b64url_decode(&request.keys.auth)
            .filter(|k| k.len() == crypto::AUTH_LEN)
            .ok_or(PushError::Invalid("secret auth invalide"))?;
        let label = clean_label(&request.label);
        let user_agent: String = user_agent
            .chars()
            .filter(|c| !c.is_control())
            .take(200)
            .collect();
        self.update_stored(|s| {
            let known = s.subscriptions.iter().any(|x| x.endpoint == endpoint);
            if !known && s.subscriptions.len() >= PUSH_MAX_SUBSCRIPTIONS {
                return Err(PushError::TooMany);
            }
            let former = match owner {
                Some(owner) => links::admit(s, owner, connection_id, &endpoint, request.explicit)
                    .map_err(|links::Refused| PushError::Refused)?,
                None => None,
            };
            if let Some(existing) = s.subscriptions.iter_mut().find(|x| x.endpoint == endpoint) {
                existing.p256dh = crypto::b64url(&p256dh);
                existing.auth = crypto::b64url(&auth);
                // Le nom n'est donné qu'à la création : l'app web renvoie son abonnement à chaque
                // démarrage avec un nom générique, qui ne doit pas écraser un nom choisi
                // (`PUT …/{id}` le change).
                existing.user_agent = user_agent.clone();
                existing.last_error = None;
                if let Some(c) = request.categories {
                    existing.categories = c;
                }
                // Le téléphone passe d'un compte à un autre : il reçoit désormais pour le nouveau,
                // avec ses catégories à lui (celles de l'ancienne personne ne le suivent pas).
                if let Some(owner) = owner {
                    if existing.user_id.as_deref().is_some_and(|o| o != owner) {
                        existing.categories = request.categories.unwrap_or_default();
                    }
                    existing.user_id = Some(owner.to_string());
                }
                if let Some(from) = from {
                    existing.connection_id = Some(from.connection_id.to_string());
                    existing.epoch = from.epoch;
                    existing.reminded_at = None;
                }
                lock(&self.blocked).remove(&existing.id);
                return Ok(view(existing));
            }
            // Un appareil qui revient retrouve son nom et ses choix.
            let (label, before) = match former {
                Some(f) => (f.label, f.categories),
                None => (label.clone(), PushCategories::default()),
            };
            let sub = Subscription {
                id: new_id(&s.subscriptions),
                endpoint: endpoint.clone(),
                p256dh: crypto::b64url(&p256dh),
                auth: crypto::b64url(&auth),
                label,
                user_agent: user_agent.clone(),
                created_at: now_unix(),
                last_sent_at: None,
                last_error: None,
                categories: request.categories.unwrap_or(before),
                user_id: owner.map(str::to_string),
                connection_id: connection_id.map(str::to_string),
                epoch: from.map_or(0, |f| f.epoch),
                reminded_at: None,
            };
            let v = view(&sub);
            s.subscriptions.push(sub);
            log::info!("notifications : nouvel abonnement « {} »", v.label);
            Ok(v)
        })?
    }

    pub fn update(
        &self,
        id: &str,
        request: PushUpdateRequest,
    ) -> Result<PushSubscriptionView, PushError> {
        self.update_inner(None, id, request)
    }

    /// Comme [`Push::update`], pour un appareil de cette personne seulement (`NotFound` sinon).
    pub fn update_for(
        &self,
        owner: &str,
        id: &str,
        request: PushUpdateRequest,
    ) -> Result<PushSubscriptionView, PushError> {
        self.update_inner(Some(owner), id, request)
    }

    fn update_inner(
        &self,
        owner: Option<&str>,
        id: &str,
        request: PushUpdateRequest,
    ) -> Result<PushSubscriptionView, PushError> {
        self.update_stored(|s| {
            let sub = s
                .subscriptions
                .iter_mut()
                .find(|x| x.id == id && owns(owner, x))
                .ok_or(PushError::NotFound)?;
            if let Some(c) = request.categories {
                sub.categories = c;
            }
            if let Some(label) = &request.label {
                sub.label = clean_label(label);
            }
            Ok(view(sub))
        })?
    }

    /// Révoque un abonnement (l'appareil ne reçoit plus rien, et ne se réabonne pas tout seul : il
    /// faut toucher « Autoriser »).
    pub fn remove(&self, id: &str) -> Result<(), PushError> {
        self.remove_inner(None, id)
    }

    /// Comme [`Push::remove`], pour un appareil de cette personne seulement (`NotFound` sinon).
    pub fn remove_for(&self, owner: &str, id: &str) -> Result<(), PushError> {
        self.remove_inner(Some(owner), id)
    }

    fn remove_inner(&self, owner: Option<&str>, id: &str) -> Result<(), PushError> {
        self.update_stored(|s| {
            let n = links::retire(s, true, now_unix(), |x| x.id == id && owns(owner, x));
            if n == 0 {
                Err(PushError::NotFound)
            } else {
                Ok(())
            }
        })??;
        log::info!("notifications : abonnement révoqué");
        Ok(())
    }

    /// Une notification d'essai vers un seul appareil.
    pub fn send_test(self: &Arc<Self>, id: &str) -> Result<(), PushError> {
        self.send_test_inner(None, id)
    }

    /// Comme [`Push::send_test`], vers un appareil de cette personne seulement.
    pub fn send_test_for(self: &Arc<Self>, owner: &str, id: &str) -> Result<(), PushError> {
        self.send_test_inner(Some(owner), id)
    }

    fn send_test_inner(self: &Arc<Self>, owner: Option<&str>, id: &str) -> Result<(), PushError> {
        if !self.enabled() {
            return Err(PushError::Disabled);
        }
        if !lock(&self.stored)
            .subscriptions
            .iter()
            .any(|x| x.id == id && owns(owner, x))
        {
            return Err(PushError::NotFound);
        }
        self.enqueue(Job {
            target: Some(id.to_string()),
            ..Job::new(None, content::test_message())
        });
        Ok(())
    }

    /// Un message pour les appareils qui veulent la catégorie (sans effet si les notifications
    /// sont coupées ou si aucun appareil ne la veut).
    pub fn notify(self: &Arc<Self>, category: Category, payload: PushPayload) {
        self.notify_about(category, payload, None, None);
    }

    /// Le message d'une règle « Notifier ». `passage` : le passage détecté qui l'a déclenchée ; le
    /// message est alors regroupé avec ceux de la même caméra (voir [`episode`]).
    pub fn notify_rule(
        self: &Arc<Self>,
        payload: PushPayload,
        passage: Option<&DetectionEventView>,
        mode: HomeMode,
    ) {
        let passage = passage.map(|e| episode::Passage::new(e, mode));
        self.notify_about(Category::Rules, payload, passage, None);
    }

    fn notify_about(
        self: &Arc<Self>,
        category: Category,
        payload: PushPayload,
        passage: Option<episode::Passage>,
        trouble: Option<Arc<Trouble>>,
    ) {
        self.notify_job(Job {
            passage,
            trouble,
            ..Job::new(Some(category), payload)
        });
    }

    /// Met le message en file, si un appareil au moins veut sa catégorie.
    fn notify_job(self: &Arc<Self>, job: Job) {
        if job.category.is_some_and(|c| self.is_wanted(c)) {
            self.enqueue(job);
        }
    }

    /// Les notifications sont allumées, et un appareil au moins veut cette catégorie.
    fn is_wanted(&self, category: Category) -> bool {
        let stored = lock(&self.stored);
        let mut subs = stored.subscriptions.iter();
        stored.enabled && subs.any(|s| category.wanted_by(&s.categories))
    }

    /// Comme [`Push::notify`], mais **aux appareils de cette personne seulement** (ceux qui veulent
    /// la catégorie) : la demande d'un agent ne part jamais vers le téléphone d'un autre. Un
    /// appareil sans propriétaire (abonné avant les comptes) n'est pas à elle : il ne reçoit rien.
    pub fn notify_user(self: &Arc<Self>, user_id: &str, category: Category, payload: PushPayload) {
        self.notify_user_about(user_id, category, payload, None);
    }

    fn notify_user_about(
        self: &Arc<Self>,
        user_id: &str,
        category: Category,
        payload: PushPayload,
        passage: Option<episode::Passage>,
    ) {
        {
            let stored = lock(&self.stored);
            if !stored.enabled
                || !stored.subscriptions.iter().any(|s| {
                    s.user_id.as_deref() == Some(user_id) && category.wanted_by(&s.categories)
                })
            {
                return;
            }
        }
        self.enqueue(Job {
            owner: Some(user_id.to_string()),
            passage,
            ..Job::new(Some(category), payload)
        });
    }

    fn enqueue(self: &Arc<Self>, mut job: Job) {
        self.ensure_worker();
        job.at = self.now().unix;
        // Une étiquette propre au message : reçu deux fois (la réponse du service s'est perdue), il ne
        // s'affiche qu'une.
        job.payload
            .tag
            .get_or_insert_with(|| format!("alerte-{:016x}", rand::random::<u64>()));
        let dropped = {
            let mut queue = lock(&self.shared.queue);
            if queue.closed {
                return;
            }
            let dropped = (queue.jobs.len() >= QUEUE_MAX)
                .then(|| queue.jobs.pop_front())
                .flatten();
            queue.jobs.push_back(job);
            dropped
        };
        self.shared.wake.notify_one();
        if dropped.is_some() {
            log::warn!("notifications : file pleine, le plus ancien message est abandonné");
        }
    }

    // -----------------------------------------------------------------------
    // Détection : un message par passage
    // -----------------------------------------------------------------------

    /// Un passage vient de se terminer. Si sa description est attendue (`awaiting`), le message
    /// part avec elle ([`Push::detection_described`]) ; sinon tout de suite.
    ///
    /// `awaiting` est évalué sous le verrou des passages : la description ne peut pas arriver
    /// entre la question et l'inscription (elle prend le même verrou après avoir quitté
    /// l'attente), il y a toujours exactement un message.
    pub fn detection_closed(
        self: &Arc<Self>,
        event: &DetectionEventView,
        awaiting: impl FnOnce() -> bool,
        clean: &dyn Fn(&str) -> String,
    ) {
        self.detection_closed_with(
            event,
            || None,
            awaiting,
            || false,
            clean,
            &DetectionCtx::plain(),
        );
    }

    /// Comme [`Push::detection_closed`], avec la reconnaissance des visages : le message attend aussi
    /// `awaiting_faces` ([`Push::detection_faces_ready`], au plus quelques secondes : le délai est
    /// tenu par la reconnaissance). `current` relit la fiche **sous le verrou**, une fois les attentes
    /// évaluées : si la reconnaissance a fini entre-temps, ses visages y sont.
    pub fn detection_closed_with(
        self: &Arc<Self>,
        event: &DetectionEventView,
        current: impl FnOnce() -> Option<DetectionEventView>,
        awaiting: impl FnOnce() -> bool,
        awaiting_faces: impl FnOnce() -> bool,
        clean: &dyn Fn(&str) -> String,
        ctx: &DetectionCtx<'_>,
    ) {
        let planned = {
            let mut det = lock(&self.detections);
            if det.sent.contains(&event.id) || det.pending.contains_key(&event.id) {
                return;
            }
            let (description, faces) = (awaiting(), awaiting_faces());
            if description || faces {
                det.pending
                    .insert(event.id.clone(), Waiting { description, faces });
                // Borné : une attente se résout toujours (description, visages, ou leur échéance).
                if det.pending.len() > SENT_KEPT {
                    log::warn!(
                        "notifications : {} passages attendaient leur message, oubliés",
                        det.pending.len()
                    );
                    det.pending.clear();
                }
                return;
            }
            remember(&mut det, &event.id);
            let latest = current();
            self.plan_detection(clean, latest.as_ref().unwrap_or(event), ctx)
        };
        self.send_planned(planned);
    }

    /// La description d'un passage est arrivée (ou ne viendra pas) : le message du passage part
    /// s'il l'attendait (et n'attend plus ses visages).
    pub fn detection_described(
        self: &Arc<Self>,
        event: &DetectionEventView,
        clean: &dyn Fn(&str) -> String,
    ) {
        self.detection_described_with(event, clean, &DetectionCtx::plain());
    }

    pub fn detection_described_with(
        self: &Arc<Self>,
        event: &DetectionEventView,
        clean: &dyn Fn(&str) -> String,
        ctx: &DetectionCtx<'_>,
    ) {
        self.resolve_waiting(event, clean, ctx, |w| w.description = false);
    }

    /// Les visages d'un passage sont reconnus (ou ne le seront pas : délai dépassé, moteur absent) :
    /// le message du passage part s'il les attendait (et n'attend plus sa description). `event`
    /// porte `faces` : un passage dont tous les visages sont reconnus ne prévient pas, en Présent
    /// et Nuit, les appareils qui l'ont choisi.
    pub fn detection_faces_ready(
        self: &Arc<Self>,
        event: &DetectionEventView,
        clean: &dyn Fn(&str) -> String,
        ctx: &DetectionCtx<'_>,
    ) {
        self.resolve_waiting(event, clean, ctx, |w| w.faces = false);
    }

    fn resolve_waiting(
        self: &Arc<Self>,
        event: &DetectionEventView,
        clean: &dyn Fn(&str) -> String,
        ctx: &DetectionCtx<'_>,
        done: impl FnOnce(&mut Waiting),
    ) {
        let planned = {
            let mut det = lock(&self.detections);
            let Some(waiting) = det.pending.get_mut(&event.id) else {
                return;
            };
            done(waiting);
            if waiting.description || waiting.faces {
                return;
            }
            det.pending.remove(&event.id);
            remember(&mut det, &event.id);
            self.plan_detection(clean, event, ctx)
        };
        self.send_planned(planned);
    }

    /// Ce qui part pour un passage dont les attentes sont finies : le message ordinaire et, en Absent
    /// ou Vacances, la question « Est-ce bien vous ? » de chaque personne reconnue qui a un compte et
    /// un appareil abonné aux passages (au plus une question toutes les [`QUESTION_GAP`]).
    ///
    /// Appelé **sous le verrou des passages**, une seule fois par passage : la décision de poser la
    /// question et l'heure de la dernière question s'écrivent ici, sans course.
    fn plan_detection(
        &self,
        clean: &dyn Fn(&str) -> String,
        event: &DetectionEventView,
        ctx: &DetectionCtx<'_>,
    ) -> Planned {
        let (alert, house_only) = detection_message(clean, event, ctx);
        let mut questions = Vec::new();
        if matches!(ctx.mode, HomeMode::Absent | HomeMode::Vacances) {
            let gap = *lock(&self.question_gap);
            let now = Instant::now();
            let mut persons: Vec<&str> = Vec::new();
            for person in event.faces.iter().filter_map(|f| f.person.as_deref()) {
                if !persons.contains(&person) {
                    persons.push(person);
                }
            }
            for person in persons {
                if !(ctx.is_account)(person) || !self.reachable_for_detections(person) {
                    continue;
                }
                if !self.take_question(person, now, gap) {
                    continue;
                }
                questions.push((person.to_string(), content::question(clean, event)));
            }
        }
        Planned {
            alert,
            house_only,
            questions,
            passage: episode::Passage::new(event, ctx.mode),
        }
    }

    /// Cette personne a-t-elle un appareil abonné aux passages (notifications allumées) ?
    fn reachable_for_detections(&self, person: &str) -> bool {
        let stored = lock(&self.stored);
        stored.enabled
            && stored.subscriptions.iter().any(|s| {
                s.user_id.as_deref() == Some(person)
                    && Category::Detections.wanted_by(&s.categories)
            })
    }

    /// Réserve la question de `person` : `false` si elle en a reçu une il y a moins de `gap`.
    fn take_question(&self, person: &str, now: Instant, gap: Duration) -> bool {
        let mut asked = lock(&self.questions);
        if asked
            .get(person)
            .is_some_and(|before| now.saturating_duration_since(*before) < gap)
        {
            return false;
        }
        asked.retain(|_, before| now.saturating_duration_since(*before) < gap);
        asked.insert(person.to_string(), now);
        true
    }

    #[cfg(test)]
    pub(crate) fn set_question_gap(&self, gap: Duration) {
        *lock(&self.question_gap) = gap;
    }

    fn send_planned(self: &Arc<Self>, planned: Planned) {
        let Planned {
            alert,
            house_only,
            questions,
            passage,
        } = planned;
        let asked: Vec<String> = questions.iter().map(|(p, _)| p.clone()).collect();
        self.notify_detection(alert, house_only, asked, passage.clone());
        for (person, payload) in questions {
            // La question attend une réponse : elle part toujours (elle a son propre délai), et
            // compte comme le message de ce passage.
            let passage = passage.clone().always();
            self.notify_user_about(&person, Category::Detections, payload, Some(passage));
        }
    }

    /// Un message de détection. `house_only` : les appareils qui ont coché « Ne pas me prévenir pour
    /// les gens de la maison » ne le reçoivent pas. `except` : les personnes qui reçoivent à la place
    /// la question « Est-ce bien vous ? ».
    fn notify_detection(
        self: &Arc<Self>,
        payload: PushPayload,
        house_only: bool,
        except: Vec<String>,
        passage: episode::Passage,
    ) {
        {
            let stored = lock(&self.stored);
            if !stored.enabled
                || !stored.subscriptions.iter().any(|s| {
                    Category::Detections.wanted_by(&s.categories)
                        && !(house_only && s.categories.skip_house)
                        && !s.user_id.as_ref().is_some_and(|u| except.contains(u))
                })
            {
                return;
            }
        }
        self.enqueue(Job {
            house_only,
            except,
            passage: Some(passage),
            ..Job::new(Some(Category::Detections), payload)
        });
    }

    // -----------------------------------------------------------------------
    // Pile faible et appareil injoignable
    // -----------------------------------------------------------------------

    /// Un événement du backend (déjà retenu par le hub). `name` : le nom de l'appareil, déjà
    /// nettoyé (`None` : inconnu).
    pub fn observe(self: &Arc<Self>, event: &Event, name: Option<&str>, retained: bool) {
        let recent = |at: f64| now_unix() - at <= RECENT_S;
        match event {
            Event::Measurement {
                node_id,
                kind: MeasureKind::Battery,
                value,
                at,
            } if retained && recent(*at) => {
                // Le pourcentage fait foi dès qu'il a été vu une fois (retenu sur disque) : le
                // drapeau « pile faible » de l'appareil, qui peut le contredire, n'est plus lu.
                if !lock(&self.stored).battery_percent.contains(node_id) {
                    let _ = self.update_stored(|s| s.battery_percent.insert(*node_id));
                }
                if *value < BATTERY_LOW {
                    self.battery_low(*node_id, name, Some(*value));
                } else if *value >= BATTERY_REARM {
                    self.battery_ok(*node_id);
                }
            }
            Event::State {
                node_id,
                kind: StateKind::BatteryLow,
                value,
                at,
            } if retained && recent(*at) => {
                if lock(&self.stored).battery_percent.contains(node_id) {
                    return;
                }
                if *value {
                    self.battery_low(*node_id, name, None);
                } else {
                    self.battery_ok(*node_id);
                }
            }
            Event::Status { node_id, status } => match status {
                NodeStatus::Unreachable { .. } => {
                    lock(&self.outages)
                        .entry(Faulty::Device(*node_id))
                        .or_insert_with(|| {
                            Outage::new(Instant::now(), name.map(str::to_string), None)
                        });
                }
                NodeStatus::Online => self.outage_over(Faulty::Device(*node_id)),
                // « Connexion… » entre deux essais : la panne continue.
                _ => {}
            },
            Event::NodeRemoved(id) => {
                self.outage_over(Faulty::Device(*id));
                self.battery_ok(*id);
                let _ = self.update_stored(|s| {
                    s.battery_alerted.remove(id);
                    s.battery_percent.remove(id);
                });
            }
            _ => {}
        }
    }

    fn battery_low(self: &Arc<Self>, node_id: u64, name: Option<&str>, percent: Option<f64>) {
        // Personne pour la recevoir (coupé, ou aucun appareil ne veut les piles) : rien n'est
        // retenu, l'alerte partira à la prochaine mesure quand quelqu'un la voudra.
        {
            let stored = lock(&self.stored);
            if !stored.enabled
                || stored.battery_alerted.contains(&node_id)
                || !stored
                    .subscriptions
                    .iter()
                    .any(|s| Category::Battery.wanted_by(&s.categories))
            {
                return;
            }
        }
        let trouble = Arc::new(Trouble {
            battery_of: Some(node_id),
            ..Trouble::default()
        });
        {
            let mut batteries = lock(&self.batteries);
            if batteries
                .get(&node_id)
                .is_some_and(|a| a.told || a.message.strong_count() > 0)
            {
                return;
            }
            batteries.insert(
                node_id,
                BatteryAlert {
                    message: Arc::downgrade(&trouble),
                    told: false,
                },
            );
        }
        // Notée « annoncée » une fois reçue seulement ([`Push::battery_told`]) : perdue, l'alerte
        // revient à la prochaine mesure.
        self.notify_about(
            Category::Battery,
            content::battery(&|s| s.to_string(), name, percent),
            None,
            Some(trouble),
        );
    }

    /// Un appareil a reçu l'alerte de pile faible.
    fn battery_told(&self, node_id: u64, trouble: &Trouble) {
        // Retenu aussi en mémoire : sans écriture possible, un message suffit quand même.
        if let Some(alert) = lock(&self.batteries).get_mut(&node_id) {
            alert.told = true;
        }
        let _ = self.update_stored(|s| {
            // La pile est remontée pendant l'envoi : rien à retenir.
            if !trouble.is_over() {
                s.battery_alerted.insert(node_id);
            }
        });
    }

    fn battery_ok(&self, node_id: u64) {
        // Un message encore en attente serait faux.
        if let Some(trouble) = lock(&self.batteries)
            .remove(&node_id)
            .and_then(|a| a.message.upgrade())
        {
            trouble.end();
        }
        // Pas de copie ni d'écriture quand rien ne change (cas courant : à chaque mesure).
        if !lock(&self.stored).battery_alerted.contains(&node_id) {
            return;
        }
        let _ = self.update_stored(|s| s.battery_alerted.remove(&node_id));
    }

    /// L'appareil répond de nouveau, ou n'est plus là.
    fn outage_over(&self, what: Faulty) {
        end_outage(&mut lock(&self.outages), what);
    }

    /// Met les pannes de caméras à jour. Une panne s'ouvre pour une caméra **en Surveillance** dite
    /// injoignable, et finit quand la caméra revient, est supprimée ou change d'adresse (plus rien n'est
    /// vérifié). Un changement de mode ne finit pas une panne déjà reçue : elle n'est pas redite.
    fn sync_cameras(&self, now: Instant) {
        let source = lock(&self.cameras).clone();
        let Some(cameras) = source.and_then(|cameras| cameras()) else {
            return;
        };
        let mut outages = lock(&self.outages);
        let gone: Vec<Faulty> = outages
            .keys()
            .filter(|k| matches!(k, Faulty::Camera(id) if !cameras.iter().any(|c| c.id == *id)))
            .copied()
            .collect();
        for what in gone {
            end_outage(&mut outages, what);
        }
        for camera in cameras {
            let what = Faulty::Camera(camera.id);
            let CameraStatus::Unreachable { problem, since, .. } = camera.status else {
                end_outage(&mut outages, what);
                continue;
            };
            // Revenue puis retombée entre deux tours : une autre panne.
            if outages.get(&what).is_some_and(|o| o.seen != since) {
                end_outage(&mut outages, what);
            }
            if camera.watched {
                let outage = outages
                    .entry(what)
                    .or_insert_with(|| Outage::new(now, None, since));
                outage.name = Some(camera.name);
                outage.problem = Some(problem);
            } else if let Some(outage) = outages.get_mut(&what) {
                // Elle n'a plus à surveiller : un message qui attend encore ne part plus.
                if !outage.trouble.is_told() {
                    end_outage(&mut outages, what);
                } else if outage.has_message() {
                    outage.trouble.end();
                    outage.trouble = Arc::new(Trouble {
                        told: AtomicBool::new(true),
                        ..Trouble::default()
                    });
                }
            }
        }
    }

    /// Annonce les pannes plus longues que `after`, dans un seul message avec celles qui durent depuis
    /// [`OUTAGE_JOIN`]. Une fois reçue, une panne n'est plus annoncée ; sinon, voir [`OUTAGE_AGAIN`].
    pub(crate) fn check_outages(self: &Arc<Self>, now: Instant, after: Duration) {
        self.sync_cameras(now);
        // Personne n'en veut pour l'instant : rien n'est annoncé, ce sera fait dès que quelqu'un en voudra.
        if !self.is_wanted(Category::Unreachable) {
            return;
        }
        let down: Vec<Down> = {
            let mut outages = lock(&self.outages);
            let lasts = |o: &Outage, time| o.is_untold(now) && now.duration_since(o.since) >= time;
            if !outages.values().any(|o| lasts(o, after)) {
                return;
            }
            outages
                .values_mut()
                .filter(|o| lasts(o, OUTAGE_JOIN.min(after)))
                .map(|o| {
                    o.announced = Some(now);
                    Down {
                        name: o.name.clone(),
                        camera: o.problem,
                        minutes: now.duration_since(o.since).as_secs() / 60,
                        trouble: o.trouble.clone(),
                    }
                })
                .collect()
        };
        let payload = unreachable_text(&down.iter().collect::<Vec<_>>());
        self.notify_job(Job {
            down,
            ..Job::new(Some(Category::Unreachable), payload)
        });
    }

    // -----------------------------------------------------------------------
    // Le fil d'envoi
    // -----------------------------------------------------------------------

    fn ensure_worker(self: &Arc<Self>) {
        let mut started = lock(&self.worker_started);
        if *started {
            return;
        }
        let (shared, weak) = (self.shared.clone(), Arc::downgrade(self));
        match std::thread::Builder::new()
            .name("notifications".into())
            .spawn(move || worker(&shared, &weak))
        {
            Ok(_) => *started = true,
            Err(e) => log::error!("fil des notifications impossible : {e}"),
        }
    }

    /// Démarre le fil (pour la surveillance des pannes, même sans message à envoyer).
    pub fn start(self: &Arc<Self>) {
        self.ensure_worker();
    }

    /// Arrêt du serveur : les messages en file ou en attente d'un nouvel essai sont abandonnés.
    pub fn shutdown(&self) {
        let pending = {
            let mut queue = lock(&self.shared.queue);
            queue.closed = true;
            let n = queue.jobs.len();
            queue.jobs.clear();
            n
        };
        let pending = pending + {
            let mut retries = lock(&self.retries);
            let n = retries.len();
            retries.clear();
            n
        };
        if pending > 0 {
            log::info!("notifications : {pending} message(s) abandonné(s) à l'arrêt");
        }
        self.shared.wake.notify_all();
    }

    /// Le message est-il encore vrai ? Une pile remontée, un appareil revenu ou une demande d'agent
    /// déjà traitée n'ont plus rien à annoncer.
    fn still_true(&self, job: &Job) -> bool {
        if job.trouble.as_ref().is_some_and(|t| t.is_over())
            || (!job.down.is_empty() && job.down.iter().all(|d| d.trouble.is_over()))
        {
            return false;
        }
        match (job.category, &job.owner) {
            (Some(Category::AgentRequests), Some(owner)) => {
                let pending = lock(&self.request_pending).clone();
                pending.is_none_or(|pending| pending(owner))
            }
            _ => true,
        }
    }

    /// Un tour du fil d'envoi : le message neuf, ou au plus un nouvel essai quand la file est vide. Un
    /// appareil déjà en attente (jusqu'à 15 s par essai) ne retarde donc pas une série de messages
    /// neufs. `false` : il n'y avait rien à faire.
    fn step(&self, job: Option<Job>) -> bool {
        // Une caméra revenue depuis le dernier tour ne doit plus être annoncée.
        let camera_down = |k: &Faulty| matches!(k, Faulty::Camera(_));
        if lock(&self.outages).keys().any(camera_down) {
            self.sync_cameras(self.now().mono);
        }
        match job {
            Some(job) => {
                self.process(job);
                true
            }
            None => self.retry_one(),
        }
    }

    /// Un message neuf : un essai pour chaque appareil qui le veut. Un appareil dont des messages
    /// attendent déjà le reçoit avec eux, à son prochain essai.
    fn process(&self, job: Job) {
        let job = Arc::new(job);
        let item = retry::Item::new(&job);
        if item.expires <= self.now().unix || !self.still_true(&job) {
            return;
        }
        let devices: Vec<String> = {
            let stored = lock(&self.stored);
            stored.subscriptions.iter().map(|s| s.id.clone()).collect()
        };
        self.purge_retries();
        for id in devices {
            if lock(&self.shared.queue).closed {
                return;
            }
            // Relu juste avant chaque envoi : les appareils d'avant ont pu prendre du temps.
            let Some(sub) = self.receiver(&id) else {
                continue;
            };
            let item = item.for_device(&sub);
            if !item.is_wanted(&sub) || !self.is_news(&id, &item) {
                continue;
            }
            let waits =
                lock(&self.retries).join(&id, item.clone(), self.now().mono, |i| i.is_wanted(&sub));
            if !waits {
                self.attempt(&sub, item);
            }
        }
    }

    /// Cet abonnement, s'il reçoit en ce moment : ni coupé, ni oublié, ni d'une personne désactivée,
    /// et les notifications sont allumées.
    fn receiver(&self, id: &str) -> Option<Subscription> {
        let link = lock(&self.link).clone();
        let now = self.now().unix;
        let stored = lock(&self.stored);
        if !stored.enabled || lock(&self.blocked).contains(id) {
            return None;
        }
        let sub = stored.subscriptions.iter().find(|s| s.id == id)?;
        let alive = links::link_of(sub, stored.unlinked_until, now, link.as_ref()) == Link::Alive;
        alive.then(|| sub.clone())
    }

    /// Le message apprend-il quelque chose à cet appareil (voir [`episode`]) ?
    fn is_news(&self, device: &str, item: &retry::Item) -> bool {
        item.passage
            .as_ref()
            .is_none_or(|p| lock(&self.episodes).wants(device, p))
    }

    fn purge_retries(&self) {
        let now = self.now().unix;
        let dropped = lock(&self.retries).purge(|i| i.expires > now && self.still_true(&i.job));
        if dropped > 0 {
            log::info!(
                "notifications : {dropped} message(s) en attente abandonné(s) : périmés ou plus vrais"
            );
        }
    }

    /// Au plus un nouvel essai, dont l'heure est venue. `false` : rien à faire pour l'instant.
    fn retry_one(&self) -> bool {
        self.purge_retries();
        let Some(device) = lock(&self.retries).due_device(self.now().mono) else {
            return false;
        };
        let Some(sub) = self.receiver(&device) else {
            lock(&self.retries).forget(&device);
            return true;
        };
        let item = lock(&self.retries).take(&device, |i| i.is_wanted(&sub));
        if let Some(item) = item.filter(|i| self.is_news(&device, i)) {
            self.attempt(&sub, item);
        }
        true
    }

    /// Un essai vers un appareil, et ce qu'on en retient.
    fn attempt(&self, sub: &Subscription, item: retry::Item) {
        let item_is_reminder = item.job.category == Some(Category::Reopen);
        let result = self.deliver(sub, &item);
        let now = self.now();
        let id = &sub.id;
        let error = match result {
            Delivery::Sent => {
                // Seul un envoi réussi compte : après un abandon, le passage suivant prévient.
                if let Some(passage) = &item.passage {
                    lock(&self.episodes).sent(id, passage);
                }
                if let Some((node_id, trouble)) = item
                    .job
                    .trouble
                    .as_ref()
                    .and_then(|t| Some((t.battery_of?, t)))
                {
                    self.battery_told(node_id, trouble);
                }
                for down in &item.job.down {
                    down.trouble.told.store(true, Ordering::SeqCst);
                }
                if item_is_reminder {
                    lock(&self.reminders).insert(id.clone(), f64::INFINITY);
                }
                lock(&self.retries).answered(id, now.mono);
                None
            }
            Delivery::Gone => {
                log::info!("notifications : abonnement expiré, oublié");
                lock(&self.retries).forget(id);
                let _ = self.update_stored(|s| s.subscriptions.retain(|x| &x.id != id));
                return;
            }
            Delivery::Failed(why) => {
                log::warn!("notifications : envoi impossible : {why}");
                lock(&self.retries).answered(id, now.mono);
                Some(why)
            }
            Delivery::Later { why, after } => {
                let first_wait = *lock(&self.first_retry);
                let mut retries = lock(&self.retries);
                // L'arrêt a déjà vidé l'attente : rien n'y revient.
                if lock(&self.shared.queue).closed {
                    return;
                }
                // Une ligne au journal par panne, pas une par essai.
                if retries.failed(id, item, now.mono, first_wait, after) == 1 {
                    log::warn!("notifications : envoi impossible : {why} ; nouvel essai bientôt");
                }
                Some(why)
            }
        };
        let _ = self.update_stored(|stored| {
            if let Some(s) = stored.subscriptions.iter_mut().find(|s| &s.id == id) {
                if error.is_none() {
                    s.last_sent_at = Some(now.unix);
                    if item_is_reminder && s.connection_id.is_none() {
                        s.reminded_at = Some(now.unix);
                    }
                }
                s.last_error = error;
            }
        });
    }

    /// Un seul envoi à un appareil, sans attendre. Le message est chiffré et signé à chaque essai (le
    /// jeton VAPID a une durée de vie) ; le service ne le garde que le temps qui lui reste.
    fn deliver(&self, sub: &Subscription, item: &retry::Item) -> Delivery {
        let (job, now) = (&item.job, self.now().unix);
        let (urgency, ttl) = job.delivery();
        let ttl_s = ((item.expires - now).ceil().max(1.0) as u64).min(ttl);
        // « Ouvrez Ostal… » n'est pas un événement : pas d'heure à donner.
        let dated = job.category != Some(Category::Reopen);
        let plaintext = if dated && now - job.at > LATE_S {
            let at = job.passage.as_ref().map_or(job.at, |p| p.start());
            serde_json::to_vec(&content::delayed(&job.text(), at, now))
        } else {
            serde_json::to_vec(&job.text())
        };
        let Ok(plaintext) = plaintext else {
            return Delivery::Failed("message illisible".into());
        };
        if transport::service_of(&sub.endpoint).is_none() {
            return Delivery::Failed("adresse de service de push refusée".into());
        }
        let (Some(p256dh), Some(auth)) = (
            crypto::b64url_decode(&sub.p256dh),
            crypto::b64url_decode(&sub.auth),
        ) else {
            return Delivery::Failed("clés de l'abonnement illisibles".into());
        };
        let body = match crypto::encrypt(&p256dh, &auth, &plaintext) {
            Ok(b) => b,
            Err(why) => return Delivery::Failed(why),
        };
        let Some(audience) = transport::origin_of(&sub.endpoint) else {
            return Delivery::Failed("adresse d'abonnement illisible".into());
        };
        let authorization = match self.vapid.authorization(&audience, now as u64) {
            Ok(a) => a,
            Err(why) => return Delivery::Failed(why),
        };
        let request = PushRequest {
            endpoint: sub.endpoint.clone(),
            authorization,
            ttl_s,
            urgency,
            body,
        };
        let transport = lock(&self.transport).clone();
        match transport.post(&request) {
            Ok(r) if (200..300).contains(&r.status) => Delivery::Sent,
            Ok(r) if r.status == 404 || r.status == 410 => Delivery::Gone,
            Ok(r) if r.status == 408 || r.status == 429 || r.status >= 500 => Delivery::Later {
                why: format!("HTTP {}", r.status),
                after: r.retry_after,
            },
            Ok(r) => Delivery::Failed(format!("HTTP {}", r.status)),
            Err(e) if e.retryable => Delivery::Later {
                why: e.why,
                after: None,
            },
            Err(e) => Delivery::Failed(e.why),
        }
    }
}

/// L'événement intéresse-t-il les notifications (pile, joignabilité, appareil oublié) ? Les autres
/// (mesures ordinaires, très nombreuses) ne coûtent rien.
pub fn concerns(event: &Event) -> bool {
    matches!(
        event,
        Event::Measurement {
            kind: MeasureKind::Battery,
            ..
        } | Event::State {
            kind: StateKind::BatteryLow,
            ..
        } | Event::Status { .. }
            | Event::NodeRemoved(_)
    )
}

/// Le message d'un passage et s'il ne part pas aux appareils « sans les gens de la maison » : au moins
/// une personne de la maison reconnue (même avec des inconnus), et mode Présent ou Nuit. En Absent et Vacances, il part toujours (une
/// photo tenue devant la caméra ne doit rien couper), avec le nom dans le titre.
fn detection_message(
    clean: &dyn Fn(&str) -> String,
    event: &DetectionEventView,
    ctx: &DetectionCtx<'_>,
) -> (PushPayload, bool) {
    let house_only =
        event.has_house_member() && matches!(ctx.mode, HomeMode::Present | HomeMode::Nuit);
    (content::detection(clean, event, ctx.name_of), house_only)
}

/// Fin d'une panne : le message qui l'annonce encore ne la nomme plus.
fn end_outage(outages: &mut BTreeMap<Faulty, Outage>, what: Faulty) {
    if let Some(outage) = outages.remove(&what) {
        outage.trouble.end();
    }
}

fn remember(det: &mut Detections, id: &str) {
    det.sent.push_back(id.to_string());
    while det.sent.len() > SENT_KEPT {
        det.sent.pop_front();
    }
}

/// `owner` : la personne qui demande (`None` : la fenêtre du serveur, qui voit tout).
fn owns(owner: Option<&str>, sub: &Subscription) -> bool {
    owner.is_none_or(|o| sub.user_id.as_deref() == Some(o))
}

fn view(s: &Subscription) -> PushSubscriptionView {
    PushSubscriptionView {
        id: s.id.clone(),
        label: s.label.clone(),
        user_agent: s.user_agent.clone(),
        service: transport::service_of(&s.endpoint)
            .unwrap_or("inconnu")
            .to_string(),
        created_at: s.created_at,
        last_sent_at: s.last_sent_at,
        last_error: s.last_error.clone(),
        categories: s.categories,
        unlinked: s.connection_id.is_none(),
    }
}

fn clean_label(label: &str) -> String {
    let label: String = label
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(PUSH_LABEL_MAX)
        .collect();
    if label.is_empty() {
        "Appareil".into()
    } else {
        label
    }
}

fn new_id(existing: &[Subscription]) -> String {
    loop {
        let id = format!("{:016x}", rand::random::<u64>());
        if !existing.iter().any(|s| s.id == id) {
            return id;
        }
    }
}

/// Le fil : les messages neufs d'abord, puis un nouvel essai à la fois, et la vérification des pannes
/// toutes les 30 s.
fn worker(shared: &Shared, push: &Weak<Push>) {
    let mut last_tick = Instant::now();
    // Le prochain nouvel essai d'un message en attente.
    let mut due: Option<Instant> = None;
    loop {
        let job = {
            let mut queue = lock(&shared.queue);
            loop {
                if queue.closed {
                    return;
                }
                if let Some(job) = queue.jobs.pop_front() {
                    break Some(job);
                }
                let wait = due.map_or(TICK, |d| {
                    d.saturating_duration_since(Instant::now()).min(TICK)
                });
                if wait.is_zero() {
                    break None;
                }
                let (q, timeout) = shared
                    .wake
                    .wait_timeout(queue, wait)
                    .unwrap_or_else(|e| e.into_inner());
                queue = q;
                if timeout.timed_out() {
                    break None;
                }
            }
        };
        let Some(push) = push.upgrade() else { return };
        push.step(job);
        if last_tick.elapsed() >= TICK {
            last_tick = Instant::now();
            push.check_outages(last_tick, UNREACHABLE_AFTER);
        }
        due = lock(&push.retries).next_due();
    }
}
