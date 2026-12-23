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
//! - **Abonnement mort** (404, 410) : oublié aussitôt. 429 et 5xx : un nouvel essai.
//! - **Démonstration** : rien n'est écrit ni envoyé (les abonnements restent en mémoire).

pub mod content;
pub mod crypto;
mod episode;
pub mod links;
pub mod store;
pub mod transport;

#[cfg(test)]
pub(crate) mod tests;

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, Weak};
use std::time::{Duration, Instant};

use protocol::mode::HomeMode;
use protocol::wire::{
    DetectionEventView, PushCategories, PushPayload, PushStatus, PushSubscribeRequest,
    PushSubscriptionView, PushUpdateRequest, PUSH_LABEL_MAX, PUSH_MAX_SUBSCRIPTIONS,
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
/// Le fil vérifie les pannes à ce rythme.
const TICK: Duration = Duration::from_secs(30);
/// Nouvel essai du message « Ouvrez Ostal… » après un envoi raté.
const REMIND_RETRY_S: f64 = 3600.0;
/// Passages déjà notifiés retenus (un seul message par passage).
const SENT_KEPT: usize = 256;
/// Au plus une question « Est-ce bien vous ? » par personne dans ce délai ; ensuite, les passages
/// redonnent l'alerte ordinaire.
pub const QUESTION_GAP: Duration = Duration::from_secs(10 * 60);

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
    payload: PushPayload,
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

/// Une panne en cours.
struct Outage {
    since: Instant,
    name: Option<String>,
    alerted: bool,
}

/// Le résultat d'un envoi à un appareil.
#[derive(Debug, PartialEq, Eq)]
enum Delivery {
    Sent,
    /// 404 ou 410 : l'abonnement n'existe plus (app supprimée, autorisation retirée).
    Gone,
    Failed(String),
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub struct Push {
    files: Files,
    vapid: VapidKey,
    stored: Mutex<Stored>,
    transport: Mutex<Arc<dyn Transport>>,
    shared: Arc<Shared>,
    worker_started: Mutex<bool>,
    detections: Mutex<Detections>,
    outages: Mutex<BTreeMap<u64, Outage>>,
    /// Attente avant le nouvel essai quand la réponse ne dit pas `retry-after`.
    retry_default: Mutex<Duration>,
    /// L'état d'un abonnement d'après sa personne et sa connexion (voir [`links`]). Sans filtre :
    /// tout le monde reçoit.
    link: Mutex<Option<LinkFilter>>,
    /// Les abonnements coupés que le disque n'a pas pu oublier : plus aucun envoi, et
    /// [`Push::sweep_links`] recommence. Se prend sous `stored`, jamais l'inverse.
    blocked: Mutex<HashSet<String>>,
    /// Pour chaque abonnement à prévenir (« Ouvrez Ostal… ») : pas de nouvel essai avant cette heure
    /// (infini : parti, même si le disque n'a pas pu le noter).
    reminders: Mutex<HashMap<String, f64>>,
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
            retry_default: Mutex::new(Duration::from_secs(2)),
            link: Mutex::new(None),
            blocked: Mutex::new(HashSet::new()),
            reminders: Mutex::new(HashMap::new()),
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
        self.sweep_links_at(now_unix());
    }

    fn sweep_links_at(self: &Arc<Self>, now: f64) {
        let filter = lock(&self.link).clone();
        let mut waiting = links::to_remind(&lock(&self.stored), now, filter.as_ref());
        // Un envoi raté est retenté, une fois par heure ([`Push::process`] note ceux qui sont partis).
        waiting.retain(|id| {
            let mut next = lock(&self.reminders);
            let due = next.get(id).is_none_or(|t| now >= *t);
            if due {
                next.insert(id.clone(), now + REMIND_RETRY_S);
            }
            due
        });
        for id in waiting {
            self.enqueue(Job {
                house_only: false,
                target: Some(id),
                owner: None,
                except: Vec::new(),
                category: Some(Category::Reopen),
                passage: None,
                payload: content::reopen_message(),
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

    /// Remplace l'envoi (tests d'intégration : un faux service local, jamais le réseau).
    pub fn set_transport(&self, transport: Arc<dyn Transport>) {
        *lock(&self.transport) = transport;
    }

    #[cfg(test)]
    pub(crate) fn set_retry_default(&self, wait: Duration) {
        *lock(&self.retry_default) = wait;
    }

    /// Tests : pas de fil, les messages sont envoyés par [`Push::run_pending`].
    #[cfg(test)]
    pub(crate) fn manual(&self) {
        *lock(&self.worker_started) = true;
    }

    #[cfg(test)]
    pub(crate) fn run_pending(&self) {
        loop {
            let job = lock(&self.shared.queue).jobs.pop_front();
            match job {
                Some(job) => self.process(&job),
                None => return,
            }
        }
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
            house_only: false,
            target: Some(id.to_string()),
            owner: None,
            except: Vec::new(),
            category: None,
            passage: None,
            payload: content::test_message(),
        });
        Ok(())
    }

    /// Un message pour les appareils qui veulent la catégorie (sans effet si les notifications
    /// sont coupées ou si aucun appareil ne la veut).
    pub fn notify(self: &Arc<Self>, category: Category, payload: PushPayload) {
        self.notify_about(category, payload, None);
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
        self.notify_about(Category::Rules, payload, passage);
    }

    fn notify_about(
        self: &Arc<Self>,
        category: Category,
        payload: PushPayload,
        passage: Option<episode::Passage>,
    ) {
        {
            let stored = lock(&self.stored);
            if !stored.enabled
                || !stored
                    .subscriptions
                    .iter()
                    .any(|s| category.wanted_by(&s.categories))
            {
                return;
            }
        }
        self.enqueue(Job {
            house_only: false,
            target: None,
            owner: None,
            except: Vec::new(),
            category: Some(category),
            passage,
            payload,
        });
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
            house_only: false,
            target: None,
            owner: Some(user_id.to_string()),
            except: Vec::new(),
            category: Some(category),
            passage,
            payload,
        });
    }

    fn enqueue(self: &Arc<Self>, job: Job) {
        self.ensure_worker();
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
            target: None,
            owner: None,
            except,
            category: Some(Category::Detections),
            passage: Some(passage),
            payload,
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
                        .entry(*node_id)
                        .or_insert_with(|| Outage {
                            since: Instant::now(),
                            name: name.map(str::to_string),
                            alerted: false,
                        });
                }
                NodeStatus::Online => {
                    lock(&self.outages).remove(node_id);
                }
                // « Connexion… » entre deux essais : la panne continue.
                _ => {}
            },
            Event::NodeRemoved(id) => {
                lock(&self.outages).remove(id);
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
        match self.update_stored(|s| s.battery_alerted.insert(node_id)) {
            Ok(true) => {}
            Ok(false) => return,
            // Sans écriture possible, on préfère ne rien envoyer qu'envoyer à chaque mesure.
            Err(_) => return,
        }
        self.notify(
            Category::Battery,
            content::battery(&|s| s.to_string(), name, percent),
        );
    }

    fn battery_ok(&self, node_id: u64) {
        // Pas de copie ni d'écriture quand rien ne change (cas courant : à chaque mesure).
        if !lock(&self.stored).battery_alerted.contains(&node_id) {
            return;
        }
        let _ = self.update_stored(|s| s.battery_alerted.remove(&node_id));
    }

    /// Les pannes plus longues que [`UNREACHABLE_AFTER`] (une fois chacune).
    pub(crate) fn check_outages(self: &Arc<Self>, now: Instant, after: Duration) {
        let late: Vec<(Option<String>, u64)> = lock(&self.outages)
            .values_mut()
            .filter(|o| !o.alerted && now.duration_since(o.since) >= after)
            .map(|o| {
                o.alerted = true;
                (o.name.clone(), now.duration_since(o.since).as_secs() / 60)
            })
            .collect();
        for (name, minutes) in late {
            self.notify(
                Category::Unreachable,
                content::unreachable(&|s| s.to_string(), name.as_deref(), minutes),
            );
        }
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

    /// Arrêt du serveur : les messages en attente sont abandonnés.
    pub fn shutdown(&self) {
        let pending = {
            let mut queue = lock(&self.shared.queue);
            queue.closed = true;
            let n = queue.jobs.len();
            queue.jobs.clear();
            n
        };
        if pending > 0 {
            log::info!("notifications : {pending} message(s) abandonné(s) à l'arrêt");
        }
        self.shared.wake.notify_all();
    }

    fn process(&self, job: &Job) {
        let link = lock(&self.link).clone();
        let started = now_unix();
        let targets: Vec<Subscription> = {
            let stored = lock(&self.stored);
            if !stored.enabled {
                return;
            }
            let until = stored.unlinked_until;
            let blocked = lock(&self.blocked).clone();
            stored
                .subscriptions
                .iter()
                // Personne désactivée, connexion coupée : plus rien ; un appareil sans propriétaire
                // (aucun compte à l'époque) reçoit comme avant.
                .filter(|s| {
                    !blocked.contains(&s.id)
                        && links::link_of(s, until, started, link.as_ref()) == Link::Alive
                })
                .filter(|s| {
                    job.owner
                        .as_deref()
                        .is_none_or(|owner| s.user_id.as_deref() == Some(owner))
                })
                .filter(|s| !(job.house_only && s.categories.skip_house))
                .filter(|s| !s.user_id.as_ref().is_some_and(|u| job.except.contains(u)))
                .filter(|s| match (&job.target, job.category) {
                    (Some(id), _) => &s.id == id,
                    (None, Some(c)) => c.wanted_by(&s.categories),
                    (None, None) => false,
                })
                .filter(|s| {
                    job.passage
                        .as_ref()
                        .is_none_or(|p| lock(&self.episodes).wants(&s.id, p))
                })
                .cloned()
                .collect()
        };
        if targets.is_empty() {
            return;
        }
        let (urgency, ttl) = job.category.map_or(("normal", 600), Category::delivery);
        let plaintext = match serde_json::to_vec(&job.payload) {
            Ok(p) => p,
            Err(_) => return,
        };
        let results: Vec<(String, Delivery)> = targets
            .iter()
            .map(|s| (s.id.clone(), self.deliver(s, &plaintext, urgency, ttl)))
            .collect();
        // Seul un envoi réussi compte : après un échec, le passage suivant prévient.
        if let Some(passage) = &job.passage {
            let mut episodes = lock(&self.episodes);
            for (id, _) in results.iter().filter(|(_, r)| matches!(r, Delivery::Sent)) {
                episodes.sent(id, passage);
            }
        }
        let reminder = job.category == Some(Category::Reopen);
        if reminder {
            let mut next = lock(&self.reminders);
            for (id, _) in results.iter().filter(|(_, r)| matches!(r, Delivery::Sent)) {
                next.insert(id.clone(), f64::INFINITY);
            }
        }
        let now = now_unix();
        let _ = self.update_stored(|stored| {
            for (id, result) in &results {
                match result {
                    Delivery::Gone => {
                        log::info!("notifications : abonnement expiré, oublié");
                        stored.subscriptions.retain(|s| &s.id != id);
                    }
                    Delivery::Sent => {
                        if let Some(s) = stored.subscriptions.iter_mut().find(|s| &s.id == id) {
                            s.last_sent_at = Some(now);
                            s.last_error = None;
                            if reminder {
                                s.reminded_at = Some(now);
                            }
                        }
                    }
                    Delivery::Failed(why) => {
                        log::warn!("notifications : envoi impossible : {why}");
                        if let Some(s) = stored.subscriptions.iter_mut().find(|s| &s.id == id) {
                            s.last_error = Some(why.clone());
                        }
                    }
                }
            }
        });
    }

    /// Un envoi à un appareil, avec au plus un nouvel essai (429, 5xx, réseau).
    fn deliver(
        &self,
        sub: &Subscription,
        plaintext: &[u8],
        urgency: &'static str,
        ttl: u64,
    ) -> Delivery {
        if transport::service_of(&sub.endpoint).is_none() {
            return Delivery::Failed("adresse de service de push refusée".into());
        }
        let (Some(p256dh), Some(auth)) = (
            crypto::b64url_decode(&sub.p256dh),
            crypto::b64url_decode(&sub.auth),
        ) else {
            return Delivery::Failed("clés de l'abonnement illisibles".into());
        };
        let body = match crypto::encrypt(&p256dh, &auth, plaintext) {
            Ok(b) => b,
            Err(why) => return Delivery::Failed(why),
        };
        let Some(audience) = transport::origin_of(&sub.endpoint) else {
            return Delivery::Failed("adresse d'abonnement illisible".into());
        };
        let authorization = match self.vapid.authorization(&audience, now_unix() as u64) {
            Ok(a) => a,
            Err(why) => return Delivery::Failed(why),
        };
        let request = PushRequest {
            endpoint: sub.endpoint.clone(),
            authorization,
            ttl_s: ttl,
            urgency,
            body,
        };
        let transport = lock(&self.transport).clone();
        let retry_default = *lock(&self.retry_default);
        let mut attempt = 0;
        loop {
            attempt += 1;
            let (why, wait) = match transport.post(&request) {
                Ok(r) if (200..300).contains(&r.status) => return Delivery::Sent,
                Ok(r) if r.status == 404 || r.status == 410 => return Delivery::Gone,
                Ok(r) if r.status == 429 || r.status >= 500 => (
                    format!("HTTP {}", r.status),
                    r.retry_after.unwrap_or(retry_default),
                ),
                Ok(r) => return Delivery::Failed(format!("HTTP {}", r.status)),
                Err(e) if e.retryable => (e.why, retry_default),
                Err(e) => return Delivery::Failed(e.why),
            };
            if attempt >= 2 {
                return Delivery::Failed(why);
            }
            std::thread::sleep(wait.min(Duration::from_secs(30)));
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

/// Le fil : un message à la fois, et la vérification des pannes toutes les 30 s.
fn worker(shared: &Shared, push: &Weak<Push>) {
    let mut last_tick = Instant::now();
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
                let (q, timeout) = shared
                    .wake
                    .wait_timeout(queue, TICK)
                    .unwrap_or_else(|e| e.into_inner());
                queue = q;
                if timeout.timed_out() {
                    break None;
                }
            }
        };
        let Some(push) = push.upgrade() else { return };
        if let Some(job) = job {
            push.process(&job);
        }
        if last_tick.elapsed() >= TICK {
            last_tick = Instant::now();
            push.check_outages(last_tick, UNREACHABLE_AFTER);
        }
    }
}
