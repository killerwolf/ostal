//! Extension « Volets Somfy » : les volets roulants (RTS) du Kit de connectivité Somfy, pilotés par
//! le cloud de Somfy (l'API de l'app TaHoma, voir `overkiz.rs`), sans Homebridge ni pont Apple Maison.
//!
//! - **Désactivée par défaut** ; tant qu'elle l'est (ou sans identifiant ni mot de passe), aucun
//!   appel ne part. L'éteindre, ou effacer le mot de passe, retire les volets d'Ostal, vide la file
//!   des ordres et oublie la session.
//! - Le compte : l'identifiant (e-mail, `config.email`, privé) et le mot de passe (un secret, jamais
//!   relu ni journalisé ; il ne vit en mémoire que dans `Credentials`).
//! - **Peu d'appels** : la liste des appareils est lue quand on active l'extension, quand l'identifiant
//!   ou le mot de passe change et sur demande (« Actualiser ») ; jamais en boucle. Un volet RTS n'a
//!   pas de retour d'état : rien à relever. Chaque ordre est un appel, envoyé par **un seul fil**,
//!   un ordre à la fois et avec un écart entre deux (pas de rafale).
//! - **Identifiants refusés** : un refus de Somfy bloque tout appel jusqu'à ce que l'identifiant ou
//!   le mot de passe change (ou qu'on rallume l'extension) : réessayer un mauvais mot de passe
//!   risque de faire bloquer le compte. Hors ligne : nouvel essai de la liste après 1, 2, 4… minutes
//!   (15 au plus), mais les ordres n'attendent que 30 s, puis 1 minute au plus ; une panne ne compte
//!   qu'une fois, et les ordres en file sont rendus « non exécutés ». « Trop de demandes » : plus
//!   aucun appel pendant 1, 2, 4… 15 minutes. Un volet refusé attend 30 s, sans gêner les autres. Un
//!   **ordre** raté n'est jamais rejoué tout seul (un volet qui bouge en retard est pire qu'un volet
//!   qui n'a pas bougé).
//! - **État** : l'état affiché d'un volet est **le dernier ordre qu'Ostal lui a donné**
//!   (ouvert ou fermé), pas son état réel : si on le bouge à la télécommande, Ostal ne le sait pas.
//! - Les appareils d'Ostal (`NodeInfo`) sont construits par le hub à partir de [`Somfy::exposed`] ;
//!   leurs identifiants sont stables (gardés dans `somfy.json`, 0600, jamais exporté) et dans la plage
//!   [`protocol::events::EXTENSION_ID_MIN`].

use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::overkiz::{Credentials, Order, OverkizApi, OverkizError, RemoteDevice};
use super::{Changes, Descriptor, Extension, SecretField, Settings};
use crate::security::write_secret;
use protocol::events::{EXTENSION_ID_MAX, EXTENSION_ID_MIN};

pub const ID: &str = "somfy";
pub const STATE_FILE: &str = "somfy.json";
pub const PASSWORD: &str = "password";
/// La classe Overkiz des volets roulants : cochés d'office.
const SHUTTER_KIND: &str = "RollerShutter";
/// Écart minimal entre deux ordres envoyés au cloud.
const ORDER_GAP: Duration = Duration::from_millis(700);
/// Un ordre qui attend dans la file depuis plus longtemps n'est plus envoyé : un volet ne bouge pas
/// des minutes après la demande. C'est aussi ce qu'une règle attend au plus. Douze volets commandés
/// d'un coup passent si Somfy répond normalement (quelques secondes chacun). Un ordre de l'app web
/// porte sa propre date limite, plus courte.
const ORDER_LIMIT: Duration = Duration::from_secs(60);
/// Ordres en attente au plus (au-delà : « occupé »).
const MAX_QUEUE: usize = 16;
/// Attente de l'arrêt pour un ordre en cours, au plus.
const SHUTDOWN_WAIT: Duration = Duration::from_secs(3);
/// Écart minimal entre deux lectures de la liste demandées à la main.
const MIN_REFRESH_GAP_S: f64 = 20.0;
/// La liste, et « trop de demandes » : 1 minute, puis 2, 4… 15 au plus.
const RETRY_MIN_S: f64 = 60.0;
const RETRY_MAX_S: f64 = 15.0 * 60.0;
/// Les ordres, quand Somfy ne répond pas : 30 s, puis 1 minute au plus. Un volet refusé : 30 s, lui seul.
const ORDER_WAIT_MIN_S: f64 = 30.0;
const ORDER_WAIT_MAX_S: f64 = 60.0;
const MAX_EMAIL: usize = 254;
const MAX_EXPOSED: usize = 200;
const MAX_KEY: usize = 200;

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "Volets Somfy",
    description: "Ouvrir et fermer vos volets roulants Somfy (Kit de connectivité) depuis Ostal : \
tuiles, plan de la maison, automatisations.",
    disclosure: "Une fois activée, Ostal se connecte au cloud de Somfy (ha101-1.overkiz.com, sur \
Internet) avec l'identifiant et le mot de passe de votre compte TaHoma : le mot de passe part chez \
Somfy à chaque connexion, et chaque ordre (ouvrir, fermer) y passe aussi. Ostal lit la liste de vos \
appareils quand vous activez l'extension, quand vous changez de compte et quand vous demandez \
« Actualiser ». Rien d'autre ne part. Désactivée, ou sans mot de passe, plus aucun appel.",
    secrets: &[SecretField {
        key: PASSWORD,
        label: "Mot de passe TaHoma",
        help: "Celui du compte de l'app TaHoma by Somfy, qui pilote votre Kit de connectivité. Les \
volets doivent déjà être ajoutés au Kit dans cette app. Le Kit n'a pas d'API locale : les ordres \
passent par le cloud de Somfy, Internet est donc nécessaire. Un volet RTS ne renvoie pas son état : \
Ostal affiche le dernier ordre qu'il lui a donné.",
    }],
    private_config: &["email", "exposed"],
    normalize,
};

/// Valide la configuration `{"email": "…", "exposed": null | ["<oid>", …]}` ; rien d'autre n'est
/// gardé. `exposed: null` : les volets roulants du compte (le choix d'office) ; une liste : ces
/// appareils-là, et eux seuls.
fn normalize(value: &Value) -> Result<Value, &'static str> {
    const BAD: &str = "Réglages Somfy invalides.";
    let obj = value.as_object().ok_or(BAD)?;
    if obj.keys().any(|k| k != "email" && k != "exposed") {
        return Err(BAD);
    }
    let email = match obj.get("email") {
        None | Some(Value::Null) => String::new(),
        Some(v) => v.as_str().ok_or(BAD)?.trim().to_string(),
    };
    if email.chars().count() > MAX_EMAIL || email.chars().any(char::is_control) {
        return Err("Identifiant invalide.");
    }
    let exposed = match obj.get("exposed") {
        None | Some(Value::Null) => Value::Null,
        Some(list) => {
            let list = list.as_array().ok_or(BAD)?;
            if list.len() > MAX_EXPOSED {
                return Err("Trop d'appareils choisis.");
            }
            let mut keys: Vec<String> = Vec::new();
            for key in list {
                let key = key.as_str().ok_or(BAD)?;
                if key.is_empty() || key.len() > MAX_KEY || key.chars().any(char::is_control) {
                    return Err(BAD);
                }
                if !keys.iter().any(|k| k == key) {
                    keys.push(key.to_string());
                }
            }
            json!(keys)
        }
    };
    Ok(json!({"email": email, "exposed": exposed}))
}

/// Changer l'identifiant **sans redonner le mot de passe** efface le mot de passe : le mot de passe
/// gardé ne part jamais chez Somfy avec un autre compte (même règle que l'adresse de la box). Seul
/// l'identifiant compte : cocher un volet (`exposed`) ne touche pas au mot de passe. Appelée par
/// `Extensions::update` avant l'écriture.
pub fn guard_email_change(update: &mut super::Update, current: &Value) {
    let Some(new) = update.config.as_ref().and_then(|c| normalize(c).ok()) else {
        return; // refusée plus loin, rien n'est changé
    };
    let old = normalize(current).unwrap_or_else(|_| json!({"email": "", "exposed": null}));
    if email_of(&new) != email_of(&old) && !update.secrets.contains_key(PASSWORD) {
        update.secrets.insert(PASSWORD.to_string(), None);
    }
}

fn email_of(config: &Value) -> String {
    config
        .get("email")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

fn exposed_of(config: &Value) -> Option<Vec<String>> {
    config.get("exposed")?.as_array().map(|list| {
        list.iter()
            .filter_map(|k| k.as_str().map(str::to_owned))
            .collect()
    })
}

// ---- ce qui est gardé sur disque -------------------------------------------------------------

#[derive(Clone, Serialize, Deserialize)]
struct Cached {
    oid: String,
    url: String,
    name: String,
    #[serde(default)]
    kind: String,
    #[serde(default)]
    commandable: bool,
}

impl std::fmt::Debug for Cached {
    /// Jamais l'adresse (`url`) : elle contient le code du Kit.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Cached")
            .field("oid", &self.oid)
            .field("name", &self.name)
            .field("kind", &self.kind)
            .field("commandable", &self.commandable)
            .finish_non_exhaustive()
    }
}

impl From<RemoteDevice> for Cached {
    fn from(d: RemoteDevice) -> Self {
        Self {
            oid: d.oid,
            url: d.url,
            name: d.name,
            kind: d.kind,
            commandable: d.commandable,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
struct LastOrder {
    open: bool,
    at: f64,
}

/// `somfy.json` : les identifiants d'Ostal (jamais réutilisés), la dernière liste connue du compte
/// et le dernier ordre de chaque volet. Les adresses des appareils contiennent le code du Kit :
/// fichier privé (0600), hors de l'export, jamais montré.
#[derive(Default, Serialize, Deserialize)]
struct Saved {
    #[serde(default)]
    version: u32,
    /// `oid` → identifiant d'Ostal.
    #[serde(default)]
    ids: BTreeMap<String, u64>,
    #[serde(default)]
    devices: Vec<Cached>,
    #[serde(default)]
    synced_at: Option<f64>,
    #[serde(default)]
    orders: BTreeMap<String, LastOrder>,
    /// Empreinte (SHA-256) du compte et du mot de passe que Somfy a refusés : au redémarrage, on
    /// ne réessaie pas le même couple. Jamais le mot de passe lui-même.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    rejected: Option<String>,
}

impl std::fmt::Debug for Saved {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Saved")
            .field("ids", &self.ids.len())
            .field("devices", &self.devices)
            .field("orders", &self.orders.len())
            .finish_non_exhaustive()
    }
}

/// L'empreinte d'un couple identifiant et mot de passe.
fn fingerprint(creds: &Credentials) -> String {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    hash.update(b"ostal-somfy\0");
    hash.update(creds.user.as_bytes());
    hash.update(b"\0");
    hash.update(creds.password.as_bytes());
    hash.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

// ---- ce que voit le reste du serveur ---------------------------------------------------------

/// Un volet exposé dans Ostal.
#[derive(Debug, Clone, PartialEq)]
pub struct Exposed {
    pub id: u64,
    pub name: String,
    /// Le dernier ordre donné par Ostal (`true` : ouvrir) et son heure ; `None` : jamais.
    pub last_order: Option<(bool, f64)>,
}

/// Un appareil du compte, pour la page de réglages (droit « extensions »). `key` est l'`oid`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DeviceChoice {
    pub key: String,
    pub name: String,
    /// La classe Overkiz (`RollerShutter`…).
    pub kind: String,
    /// Sait ouvrir et fermer : sinon, on ne peut pas le choisir.
    pub commandable: bool,
    pub selected: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Choices {
    pub devices: Vec<DeviceChoice>,
    pub synced_at: Option<f64>,
}

/// L'état de santé de la connexion au cloud.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Health {
    /// Pas encore d'appel réussi ni échoué.
    Unknown,
    Ok,
    /// Somfy refuse l'identifiant ou le mot de passe : plus aucun appel tant qu'ils ne changent pas.
    Rejected,
    /// Pas de réponse du cloud.
    Offline,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrderError {
    /// Éteinte, ou sans identifiant ni mot de passe.
    Disabled,
    /// Pas un volet exposé.
    Unknown,
    /// Somfy a refusé le compte : corrigez-le d'abord.
    Rejected,
    /// Trop d'ordres en attente.
    Busy,
    /// Somfy ne vient pas de répondre : pas de nouvel ordre avant `wait_s` secondes.
    Offline { wait_s: u32 },
    /// Somfy reçoit trop de demandes : plus aucun appel avant `wait_s` secondes.
    Limited { wait_s: u32 },
    /// Somfy vient de refuser un ordre pour ce volet, et lui seul.
    Refused { wait_s: u32 },
}

impl OrderError {
    /// Pour une règle qui attend l'ordre (#40).
    fn failure(self) -> crate::cover_reply::Failure {
        let (why, retry) = match self {
            OrderError::Disabled => ("l'extension Somfy est éteinte ou sans mot de passe", false),
            OrderError::Unknown => ("ce volet n'est plus dans l'extension Somfy", false),
            OrderError::Rejected => ("Somfy refuse l'identifiant ou le mot de passe", false),
            OrderError::Busy => ("trop d'ordres en attente pour Somfy", true),
            OrderError::Offline { .. } => ("Somfy ne répond pas", true),
            OrderError::Limited { .. } => ("Somfy reçoit trop de demandes", true),
            OrderError::Refused { .. } => ("Somfy refuse l'ordre pour ce volet", true),
        };
        crate::cover_reply::Failure {
            why: why.to_string(),
            retry,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefreshError {
    Disabled,
    Rejected,
    TooSoon,
    /// Somfy reçoit trop de demandes : il faut attendre quelques minutes.
    Limited,
}

/// Le temps qu'on laisse à Somfy après un échec (secondes, à l'horloge de `now`).
#[derive(Default)]
struct Waits {
    /// Pas de lecture de la liste avant.
    list: f64,
    list_failures: u32,
    /// Pas d'ordre avant : Somfy ne répond pas.
    orders: f64,
    outages: u32,
    /// Aucun appel avant : « trop de demandes ».
    all: f64,
    limits: u32,
    /// Pas d'ordre à ce volet (`oid`) avant : Somfy vient de le refuser.
    refused: BTreeMap<String, f64>,
}

fn doubling(first: f64, times: u32, max: f64) -> f64 {
    (first * 2f64.powi(times.saturating_sub(1).min(16) as i32)).min(max)
}

impl Waits {
    /// Somfy répond de nouveau : plus d'attente. Un volet refusé garde la sienne, et « trop de
    /// demandes » aussi (la réponse d'un appel déjà parti ne la lève pas).
    fn clear(&mut self, now: f64) {
        self.bound(now);
        let limited = now < self.all;
        *self = Self {
            refused: std::mem::take(&mut self.refused),
            all: if limited { self.all } else { 0.0 },
            limits: if limited { self.limits } else { 0 },
            ..Self::default()
        };
    }

    /// L'horloge du Mac a pu reculer : aucune attente ne dépasse, vue d'ici, le maximum prévu.
    fn bound(&mut self, now: f64) {
        self.list = self.list.min(now + RETRY_MAX_S);
        self.all = self.all.min(now + RETRY_MAX_S);
        self.orders = self.orders.min(now + ORDER_WAIT_MAX_S);
        for until in self.refused.values_mut() {
            *until = until.min(now + ORDER_WAIT_MIN_S);
        }
    }

    /// Un appel sans réponse. Une même panne ne compte qu'une fois : ce qui échoue pendant l'attente
    /// (un appel déjà parti) ne l'allonge pas.
    fn outage(&mut self, now: f64) {
        self.bound(now);
        if now < self.orders {
            return;
        }
        self.outages = self.outages.saturating_add(1);
        self.orders = now + doubling(ORDER_WAIT_MIN_S, self.outages, ORDER_WAIT_MAX_S);
        self.list = self.list.max(self.orders);
    }

    /// La liste n'a pas pu être lue : elle attend plus longtemps que les ordres. Rend l'attente.
    fn list_failed(&mut self, now: f64) -> f64 {
        self.list_failures = self.list_failures.saturating_add(1);
        let wait = doubling(RETRY_MIN_S, self.list_failures, RETRY_MAX_S);
        self.list = now + wait;
        self.outage(now);
        wait
    }

    /// « Trop de demandes » : plus aucun appel, même demandé à la main. Rend l'attente.
    fn limited(&mut self, now: f64) -> f64 {
        self.limits = self.limits.saturating_add(1);
        let wait = doubling(RETRY_MIN_S, self.limits, RETRY_MAX_S);
        self.all = now + wait;
        wait
    }

    /// Un ordre à ce volet doit-il attendre ?
    fn order(&mut self, oid: &str, now: f64) -> Result<(), OrderError> {
        self.bound(now);
        let left = |until: f64| (until > now).then(|| (until - now).ceil() as u32);
        if let Some(wait_s) = left(self.all) {
            return Err(OrderError::Limited { wait_s });
        }
        if let Some(wait_s) = left(self.orders) {
            return Err(OrderError::Offline { wait_s });
        }
        if let Some(wait_s) = self.refused.get(oid).copied().and_then(left) {
            return Err(OrderError::Refused { wait_s });
        }
        self.refused.remove(oid);
        Ok(())
    }
}

/// Jusqu'à quand un ordre peut partir. Deux horloges : celle du Mac avance pendant la veille, l'autre
/// ne recule jamais ; la première passée suffit.
#[derive(Clone, Copy)]
struct Expiry {
    wall: SystemTime,
    steady: Instant,
}

impl Expiry {
    fn after(delay: Duration) -> Self {
        Self {
            wall: SystemTime::now() + delay,
            steady: Instant::now() + delay,
        }
    }

    fn passed(&self) -> bool {
        SystemTime::now() > self.wall || Instant::now() > self.steady
    }
}

struct Job {
    /// Passé ce moment, l'ordre est abandonné sans partir.
    expiry: Expiry,
    /// Quand il est entré dans la file (`state.at`, à l'horloge qui ne recule jamais).
    queued: Instant,
    oid: String,
    url: String,
    name: String,
    order: Order,
    /// Ce que l'ordre devient dans Ostal (« dernier ordre ») une fois parti.
    state: LastOrder,
    /// Une règle attend de savoir si l'ordre est parti (#40). Abandonné (ordre remplacé, file
    /// vidée) : elle le voit.
    reply: Option<crate::cover_reply::Reply>,
}

struct Inner {
    saved: Saved,
    enabled: bool,
    /// Le compte, quand l'extension est allumée et complète.
    creds: Option<Credentials>,
    exposed: Option<Vec<String>>,
    health: Health,
    /// Une lecture de la liste est à faire.
    sync_due: bool,
    waits: Waits,
    last_attempt: f64,
    /// Il faut oublier la session (compte changé, extension éteinte) : fait par le fil des
    /// extensions, jamais sous le verrou des réglages.
    forget_session: bool,
    /// Les ordres envoyés dans Ostal et pas encore partis : montrés comme déjà donnés.
    pending: BTreeMap<String, LastOrder>,
    queue: VecDeque<Job>,
    worker: Option<JoinHandle<()>>,
    worker_running: bool,
    stopping: bool,
    /// Dernier ordre raté (phrase française, sans adresse ni code), pour l'état de l'extension.
    last_error: Option<&'static str>,
    /// Phrases pour le journal d'Ostal (`Hub::sync_extension_devices`).
    notices: Vec<String>,
}

pub struct Somfy {
    dir: Option<PathBuf>,
    api: Arc<dyn OverkizApi>,
    inner: Mutex<Inner>,
    /// Une lecture de la liste à la fois.
    sync_lock: Mutex<()>,
    /// Ce qu'Ostal montre a changé : le hub le relit.
    changed: AtomicBool,
}

impl Somfy {
    pub fn new(dir: Option<&Path>, api: Arc<dyn OverkizApi>) -> Self {
        let saved: Saved = dir
            .and_then(|d| std::fs::read(d.join(STATE_FILE)).ok())
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        Self {
            dir: dir.map(Path::to_path_buf),
            api,
            inner: Mutex::new(Inner {
                saved,
                enabled: false,
                creds: None,
                exposed: None,
                health: Health::Unknown,
                sync_due: false,
                waits: Waits::default(),
                last_attempt: 0.0,
                forget_session: false,
                pending: BTreeMap::new(),
                queue: VecDeque::new(),
                worker: None,
                worker_running: false,
                stopping: false,
                last_error: None,
                notices: Vec::new(),
            }),
            sync_lock: Mutex::new(()),
            changed: AtomicBool::new(false),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn mark_changed(&self) {
        self.changed.store(true, Ordering::SeqCst);
    }

    /// Ce qu'Ostal montre a-t-il changé depuis la dernière fois ? (Remet à zéro.)
    pub fn take_changed(&self) -> bool {
        self.changed.swap(false, Ordering::SeqCst)
    }

    /// Les phrases à mettre au journal d'Ostal (ordre raté…), une fois chacune.
    pub fn take_notices(&self) -> Vec<String> {
        std::mem::take(&mut self.lock().notices)
    }

    /// Écrit `somfy.json` (sous le verrou de l'état : les écritures ne s'entrecroisent pas).
    fn save(&self, inner: &Inner) {
        let Some(dir) = &self.dir else { return };
        let saved = Saved {
            version: 1,
            ids: inner.saved.ids.clone(),
            devices: inner.saved.devices.clone(),
            synced_at: inner.saved.synced_at,
            orders: inner.saved.orders.clone(),
            rejected: inner.saved.rejected.clone(),
        };
        let result = serde_json::to_vec(&saved)
            .map_err(anyhow::Error::from)
            .and_then(|b| write_secret(&dir.join(STATE_FILE), &b));
        if let Err(e) = result {
            log::warn!("somfy : état non gardé sur disque : {e:#}");
        }
    }

    /// Un appareil du compte est-il exposé dans Ostal ?
    fn is_exposed(inner: &Inner, device: &Cached) -> bool {
        device.commandable
            && match &inner.exposed {
                Some(list) => list.contains(&device.oid),
                None => device.kind == SHUTTER_KIND,
            }
    }

    /// L'identifiant d'Ostal d'un appareil (tiré une fois, gardé pour toujours).
    fn id_of(inner: &mut Inner, oid: &str) -> Option<u64> {
        if let Some(id) = inner.saved.ids.get(oid) {
            return Some(*id);
        }
        let next = inner
            .saved
            .ids
            .values()
            .copied()
            .max()
            .map_or(EXTENSION_ID_MIN + 1, |m| m + 1);
        if next > EXTENSION_ID_MAX {
            return None;
        }
        inner.saved.ids.insert(oid.to_string(), next);
        Some(next)
    }

    fn live(inner: &Inner) -> bool {
        inner.enabled && inner.creds.is_some()
    }

    /// « Délier » : oublie ce que le compte a appris (la liste des appareils, dont les adresses
    /// portent le code du Kit, l'heure de lecture, les derniers ordres, l'empreinte d'un refus). Les
    /// identifiants d'Ostal restent : un volet du plan retrouve son lien si le compte revient.
    pub fn forget_account(&self) {
        let mut inner = self.lock();
        inner.saved.devices.clear();
        inner.saved.synced_at = None;
        inner.saved.orders.clear();
        inner.saved.rejected = None;
        inner.pending.clear();
        inner.queue.clear();
        self.save(&inner);
        drop(inner);
        self.mark_changed();
    }

    /// Les volets exposés dans Ostal : rien tant que l'extension est éteinte ou incomplète.
    pub fn exposed(&self) -> Vec<Exposed> {
        let mut inner = self.lock();
        if !Self::live(&inner) {
            return Vec::new();
        }
        let devices: Vec<Cached> = inner
            .saved
            .devices
            .iter()
            .filter(|d| Self::is_exposed(&inner, d))
            .cloned()
            .collect();
        let mut fresh = false;
        let mut out = Vec::new();
        for d in devices {
            let known = inner.saved.ids.contains_key(&d.oid);
            let Some(id) = Self::id_of(&mut inner, &d.oid) else {
                continue;
            };
            fresh |= !known;
            let last = inner
                .pending
                .get(&d.oid)
                .or_else(|| inner.saved.orders.get(&d.oid))
                .copied();
            out.push(Exposed {
                id,
                name: d.name,
                last_order: last.map(|o| (o.open, o.at)),
            });
        }
        if fresh {
            self.save(&inner);
        }
        out
    }

    /// Le compte est refusé : les volets sont montrés « injoignables » avec la raison.
    pub fn rejected(&self) -> bool {
        let inner = self.lock();
        Self::live(&inner) && inner.health == Health::Rejected
    }

    /// Les appareils du compte (dernière liste connue), pour la page de réglages.
    pub fn choices(&self) -> Choices {
        let inner = self.lock();
        Choices {
            devices: inner
                .saved
                .devices
                .iter()
                .map(|d| DeviceChoice {
                    key: d.oid.clone(),
                    name: d.name.clone(),
                    kind: d.kind.clone(),
                    commandable: d.commandable,
                    selected: Self::is_exposed(&inner, d),
                })
                .collect(),
            synced_at: inner.saved.synced_at,
        }
    }

    // ---- réglages -------------------------------------------------------------------------

    fn creds_of(settings: &Settings) -> Option<Credentials> {
        let user = email_of(settings.config);
        let password = settings.secret(PASSWORD)?.to_string();
        (!user.is_empty()).then_some(Credentials { user, password })
    }

    /// Prend les réglages en compte. `fresh` : le compte, ou l'état allumé/éteint, a changé : on
    /// oublie une éventuelle interdiction d'appeler et on relit la liste.
    fn apply(&self, settings: &Settings, changes: Option<&Changes>) {
        let creds = if settings.enabled {
            Self::creds_of(settings)
        } else {
            None
        };
        let mut inner = self.lock();
        let was_live = Self::live(&inner);
        let account_changed = inner.creds != creds;
        inner.enabled = settings.enabled;
        inner.exposed = exposed_of(settings.config);
        inner.creds = creds;
        if !Self::live(&inner) {
            // Éteinte ou incomplète : plus rien ne part, plus rien n'est montré.
            inner.queue.clear();
            inner.pending.clear();
            inner.sync_due = false;
            inner.health = Health::Unknown;
            inner.last_error = None;
            inner.forget_session |= was_live;
        } else if changes.is_none() {
            // Démarrage du serveur : la dernière liste connue suffit, aucun appel ; sans liste
            // (jamais lue), on la lit. Un couple déjà refusé par Somfy n'est pas réessayé.
            inner.sync_due = inner.saved.devices.is_empty();
            let refused = inner.creds.as_ref().map(fingerprint) == inner.saved.rejected;
            if refused && inner.saved.rejected.is_some() {
                inner.health = Health::Rejected;
                inner.sync_due = false;
            }
        } else if account_changed || changes.is_some_and(|c| c.switched.is_some()) || !was_live {
            inner.health = Health::Unknown;
            inner.waits = Waits::default();
            inner.last_error = None;
            inner.sync_due = true;
            // Une ancienne session ne sert plus : on repart d'une connexion.
            inner.forget_session |= account_changed && was_live;
            // Un autre compte, ou un nouvel allumage : on peut réessayer.
            if inner.saved.rejected.take().is_some() {
                self.save(&inner);
            }
        } else if inner.saved.devices.is_empty() && inner.health != Health::Rejected {
            inner.sync_due = true;
        }
        drop(inner);
        self.mark_changed();
    }

    // ---- la liste des appareils -----------------------------------------------------------

    /// Une lecture de la liste si elle est due et permise. Bloquant. `true` : un appel est parti.
    fn poll(&self, now: f64) -> bool {
        let _one_at_a_time = match self.sync_lock.try_lock() {
            Ok(g) => g,
            Err(std::sync::TryLockError::Poisoned(p)) => p.into_inner(),
            Err(std::sync::TryLockError::WouldBlock) => return false,
        };
        let creds = {
            let mut inner = self.lock();
            if inner.forget_session {
                inner.forget_session = false;
                drop(inner);
                self.api.forget_session();
                inner = self.lock();
            }
            inner.waits.bound(now);
            if !Self::live(&inner)
                || !inner.sync_due
                || inner.health == Health::Rejected
                || now < inner.waits.list.max(inner.waits.all)
            {
                return false;
            }
            inner.last_attempt = now;
            match inner.creds.clone() {
                Some(c) => c,
                None => return false,
            }
        };
        let result = self.api.devices(&creds);
        self.record_devices(&creds, now, result);
        true
    }

    fn record_devices(
        &self,
        creds: &Credentials,
        now: f64,
        result: Result<Vec<RemoteDevice>, OverkizError>,
    ) {
        let mut inner = self.lock();
        // Le compte a changé pendant l'appel : ce résultat ne vaut plus.
        if inner.creds.as_ref() != Some(creds) {
            return;
        }
        match result {
            Ok(list) => {
                inner.saved.devices = list.into_iter().map(Cached::from).collect();
                inner.saved.synced_at = Some(now);
                inner.health = Health::Ok;
                inner.waits.clear(now);
                inner.sync_due = false;
                // Des identifiants pour tout ce qui est exposé, gardés pour toujours.
                let wanted: Vec<String> = inner
                    .saved
                    .devices
                    .iter()
                    .filter(|d| Self::is_exposed(&inner, d))
                    .map(|d| d.oid.clone())
                    .collect();
                for oid in wanted {
                    Self::id_of(&mut inner, &oid);
                }
                self.save(&inner);
                log::info!(
                    "somfy : {} appareil(s) dans le compte",
                    inner.saved.devices.len()
                );
            }
            Err(OverkizError::Rejected) => {
                inner.health = Health::Rejected;
                inner.sync_due = false;
                inner.queue.clear();
                inner.pending.clear();
                inner.saved.rejected = Some(fingerprint(creds));
                self.save(&inner);
                log::warn!(
                    "somfy : identifiant ou mot de passe refusés par Somfy, plus aucun appel"
                );
            }
            Err(e) => {
                inner.health = Health::Offline;
                let wait = match e {
                    OverkizError::TooMany => {
                        Self::drop_queue(&mut inner, OrderError::Limited { wait_s: 0 });
                        inner.waits.limited(now)
                    }
                    _ => inner.waits.list_failed(now),
                };
                log::warn!(
                    "somfy : liste des appareils impossible ({}), nouvel essai dans {} s",
                    match e {
                        OverkizError::BadReply => "réponse inattendue",
                        OverkizError::TooMany => "trop de demandes",
                        _ => "pas de réponse de Somfy",
                    },
                    wait as u64
                );
            }
        }
        drop(inner);
        self.mark_changed();
    }

    /// « Actualiser » : lire la liste maintenant (au plus une fois toutes les 20 s).
    pub fn request_refresh(&self, now: f64) -> Result<(), RefreshError> {
        let mut inner = self.lock();
        if !Self::live(&inner) {
            return Err(RefreshError::Disabled);
        }
        if inner.health == Health::Rejected {
            return Err(RefreshError::Rejected);
        }
        if now >= inner.last_attempt && now - inner.last_attempt < MIN_REFRESH_GAP_S {
            return Err(RefreshError::TooSoon);
        }
        inner.waits.bound(now);
        if now < inner.waits.all {
            return Err(RefreshError::Limited);
        }
        inner.sync_due = true;
        inner.waits.list = 0.0;
        Ok(())
    }

    // ---- les ordres -----------------------------------------------------------------------

    /// Un ordre à un volet : mis en file (jamais d'appel ici), montré aussitôt comme donné, envoyé
    /// par le fil des ordres. `true` : ouvrir.
    pub fn order(this: &Arc<Self>, id: u64, order: Order, now: f64) -> Result<(), OrderError> {
        Self::order_replying(this, id, order, now, None, None)
    }

    /// Comme [`Somfy::order`] ; `reply` reçoit le résultat de l'envoi (règle qui attend), ou tout de
    /// suite le refus de la file. `valid_until` (secondes Unix, comme `now`) : la date limite donnée
    /// par le client, ramenée à [`ORDER_LIMIT`] au plus.
    pub fn order_replying(
        this: &Arc<Self>,
        id: u64,
        order: Order,
        now: f64,
        valid_until: Option<f64>,
        reply: Option<crate::cover_reply::Reply>,
    ) -> Result<(), OrderError> {
        let mut reply = reply;
        let result = Self::enqueue(this, id, order, now, valid_until, &mut reply);
        if let Err(e) = result {
            crate::cover_reply::answer(reply.take(), Err(e.failure()));
        }
        result
    }

    fn enqueue(
        this: &Arc<Self>,
        id: u64,
        order: Order,
        now: f64,
        valid_until: Option<f64>,
        reply: &mut Option<crate::cover_reply::Reply>,
    ) -> Result<(), OrderError> {
        let mut inner = this.lock();
        if !Self::live(&inner) || inner.stopping {
            return Err(OrderError::Disabled);
        }
        if inner.health == Health::Rejected {
            return Err(OrderError::Rejected);
        }
        let device = inner
            .saved
            .devices
            .iter()
            .find(|d| inner.saved.ids.get(&d.oid) == Some(&id) && Self::is_exposed(&inner, d))
            .cloned()
            .ok_or(OrderError::Unknown)?;
        // Somfy vient d'échouer : jamais d'ordres en rafale.
        inner.waits.order(&device.oid, now)?;
        // Un ordre plus récent pour le même volet remplace celui qui attend.
        inner.queue.retain(|j| j.oid != device.oid);
        if inner.queue.len() >= MAX_QUEUE {
            return Err(OrderError::Busy);
        }
        let state = LastOrder {
            open: order == Order::Open,
            at: now,
        };
        inner.pending.insert(device.oid.clone(), state);
        let limit = ORDER_LIMIT.as_secs_f64();
        let delay = valid_until.map_or(limit, |until| (until - now).max(0.0).min(limit));
        inner.queue.push_back(Job {
            expiry: Expiry::after(Duration::from_secs_f64(delay)),
            queued: Instant::now(),
            oid: device.oid,
            url: device.url,
            name: device.name,
            order,
            state,
            reply: reply.take(),
        });
        if !inner.worker_running {
            inner.worker_running = true;
            let old = inner.worker.take();
            let me = Arc::clone(this);
            match std::thread::Builder::new()
                .name("somfy".into())
                .spawn(move || me.work())
            {
                Ok(handle) => {
                    // L'ancien fil a déjà rendu `worker_running` : il finit sans rien attendre.
                    if let Some(old) = old {
                        let _ = old.join();
                    }
                    inner.worker = Some(handle);
                }
                Err(_) => {
                    inner.worker_running = false;
                    inner.queue.clear();
                    inner.pending.clear();
                    return Err(OrderError::Busy);
                }
            }
        }
        this.mark_changed();
        Ok(())
    }

    /// Le fil des ordres : un à la fois, avec un écart, jusqu'à ce que la file soit vide.
    fn work(self: Arc<Self>) {
        loop {
            let (job, creds) = {
                let mut inner = self.lock();
                let next = if inner.stopping {
                    None
                } else {
                    inner.queue.pop_front().zip(inner.creds.clone())
                };
                match next {
                    Some(pair) => pair,
                    None => {
                        inner.worker_running = false;
                        return;
                    }
                }
            };
            if job.expiry.passed() {
                self.abandon(job);
                continue;
            }
            let label = format!("Ostal : {}", job.name);
            let result = self.api.order(&creds, &job.url, &label, job.order);
            self.record_order(&creds, job, result);
            // Pas de rafale : un écart avant l'ordre suivant, interrompu par l'arrêt.
            let mut waited = Duration::ZERO;
            while waited < ORDER_GAP {
                {
                    let inner = self.lock();
                    if inner.stopping || inner.queue.is_empty() {
                        break;
                    }
                }
                std::thread::sleep(Duration::from_millis(50));
                waited += Duration::from_millis(50);
            }
        }
    }

    /// Un ordre resté trop longtemps dans la file : il ne part pas, et on le dit.
    fn abandon(&self, mut job: Job) {
        crate::cover_reply::answer(
            job.reply.take(),
            Err(crate::cover_reply::Failure {
                why: "resté trop longtemps en attente".into(),
                retry: false,
            }),
        );
        let mut inner = self.lock();
        if inner.pending.get(&job.oid) == Some(&job.state) {
            inner.pending.remove(&job.oid);
        }
        inner.notices.push(format!(
            "{} : ordre resté trop longtemps en attente, il n'a pas été envoyé.",
            job.name
        ));
        drop(inner);
        self.mark_changed();
        log::warn!("somfy : ordre abandonné, resté trop longtemps en attente");
    }

    fn record_order(&self, creds: &Credentials, mut job: Job, result: Result<(), OverkizError>) {
        // La règle qui attend apprend ce qu'il est advenu de l'ordre, quoi qu'on note ensuite.
        let failure = |why: &str, retry| crate::cover_reply::Failure {
            why: why.to_string(),
            retry,
        };
        let reply = job.reply.take();
        match result {
            Ok(()) => crate::cover_reply::answer(reply, Ok(())),
            Err(OverkizError::Rejected) => crate::cover_reply::answer(
                reply,
                Err(failure(
                    "Somfy refuse l'identifiant ou le mot de passe",
                    false,
                )),
            ),
            Err(OverkizError::Refused) => {
                crate::cover_reply::answer(reply, Err(OrderError::Refused { wait_s: 0 }.failure()))
            }
            Err(OverkizError::TooMany) => {
                crate::cover_reply::answer(reply, Err(OrderError::Limited { wait_s: 0 }.failure()))
            }
            // Sans réponse claire, Somfy a pu prendre l'ordre.
            Err(OverkizError::BadReply) => crate::cover_reply::answer_unknown(
                reply,
                failure("réponse inattendue de Somfy", true),
            ),
            Err(OverkizError::Unreachable) => {
                crate::cover_reply::answer_unknown(reply, failure("Somfy ne répond pas", true))
            }
        }
        let mut inner = self.lock();
        // Éteinte (ou compte changé) pendant l'appel : rien à noter.
        if inner.creds.as_ref() != Some(creds) {
            return;
        }
        // Un ordre plus récent pour ce volet peut attendre : il garde sa place dans `pending`.
        if inner.pending.get(&job.oid) == Some(&job.state) {
            inner.pending.remove(&job.oid);
        }
        // L'heure de cette réponse, à la même horloge que les ordres (`now`).
        let now = job.state.at + job.queued.elapsed().as_secs_f64();
        let (why, line) = match result {
            Ok(()) => {
                inner.saved.orders.insert(job.oid.clone(), job.state);
                self.save(&inner);
                inner.health = Health::Ok;
                inner.last_error = None;
                inner.waits.clear(now);
                drop(inner);
                self.mark_changed();
                return;
            }
            // L'ordre n'est pas parti, ou on ne le sait pas : l'état d'avant revient (le dernier
            // ordre réussi), et on le dit. Jamais rejoué.
            Err(OverkizError::Rejected) => {
                inner.health = Health::Rejected;
                inner.queue.clear();
                inner.pending.clear();
                inner.saved.rejected = Some(fingerprint(creds));
                self.save(&inner);
                (
                    "Somfy refuse l'identifiant ou le mot de passe.",
                    "Somfy refuse l'identifiant ou le mot de passe : plus aucun ordre ne part.",
                )
            }
            Err(OverkizError::Refused) => {
                // Somfy répond : pas de panne, seul ce volet attend.
                inner.health = Health::Ok;
                inner.waits.clear(now);
                inner
                    .waits
                    .refused
                    .insert(job.oid.clone(), now + ORDER_WAIT_MIN_S);
                (
                    "Somfy refuse l'ordre pour un volet.",
                    "Somfy refuse l'ordre pour ce volet, il n'a pas été exécuté.",
                )
            }
            Err(OverkizError::TooMany) => {
                inner.waits.limited(now);
                (
                    "Somfy reçoit trop de demandes.",
                    "Somfy reçoit trop de demandes, l'ordre n'a pas été exécuté.",
                )
            }
            Err(OverkizError::BadReply) => {
                inner.waits.outage(now);
                (
                    "Réponse inattendue de Somfy.",
                    "réponse inattendue de Somfy, ordre non confirmé.",
                )
            }
            Err(OverkizError::Unreachable) => {
                inner.waits.outage(now);
                (
                    "Somfy ne répond pas.",
                    "Somfy ne répond pas, ordre non confirmé.",
                )
            }
        };
        inner.last_error = Some(why);
        inner.notices.push(format!("{} : {line}", job.name));
        log::warn!("somfy : ordre non abouti ({why})");
        match result {
            Err(OverkizError::TooMany) => {
                Self::drop_queue(&mut inner, OrderError::Limited { wait_s: 0 })
            }
            Err(OverkizError::Unreachable | OverkizError::BadReply) => {
                Self::drop_queue(&mut inner, OrderError::Offline { wait_s: 0 })
            }
            _ => {}
        }
        drop(inner);
        self.mark_changed();
    }

    /// Une panne (ou une limite) vient d'être apprise : les ordres qui attendaient ne partent pas,
    /// un par un, buter sur elle. Chacun est dit « non exécuté ».
    fn drop_queue(inner: &mut Inner, error: OrderError) {
        let failure = error.failure();
        for mut job in std::mem::take(&mut inner.queue) {
            crate::cover_reply::answer(job.reply.take(), Err(failure.clone()));
            inner.pending.remove(&job.oid);
            inner.notices.push(format!(
                "{} : {}, l'ordre n'a pas été exécuté.",
                job.name, failure.why
            ));
        }
    }

    // ---- état montré à tous ---------------------------------------------------------------

    fn view(&self, enabled: bool) -> Value {
        let inner = self.lock();
        let live = Self::live(&inner);
        let state = if !enabled {
            "off"
        } else if !live {
            "unconfigured"
        } else {
            match inner.health {
                Health::Rejected => "rejected",
                Health::Offline => "offline",
                Health::Ok => "ok",
                Health::Unknown => "waiting",
            }
        };
        let devices = if live {
            inner
                .saved
                .devices
                .iter()
                .filter(|d| Self::is_exposed(&inner, d))
                .count()
        } else {
            0
        };
        json!({
            "state": state,
            "devices": devices,
            "synced_at": if live { inner.saved.synced_at } else { None },
            "last_error": if live { inner.last_error } else { None },
        })
    }
}

impl Extension for Somfy {
    fn status(&self, enabled: bool, _config: &Value) -> Value {
        // Ni l'identifiant ni une adresse : tous les comptes voient ce résultat.
        self.view(enabled)
    }

    fn start(&self, settings: &Settings) {
        self.apply(settings, None);
    }

    fn on_change(&self, settings: &Settings, changes: &Changes) {
        // Sous le verrou des réglages : on note, rien de long (les appels partent plus tard, du fil
        // des extensions).
        self.apply(settings, Some(changes));
    }

    fn tick(&self, now: f64, _settings: &Settings) -> bool {
        self.poll(now)
    }

    fn shutdown(&self) {
        let worker = {
            let mut inner = self.lock();
            inner.stopping = true;
            inner.queue.clear();
            inner.worker.take()
        };
        if let Some(worker) = worker {
            // Un appel en cours finit tout seul (son résultat est jeté) : on attend quelques
            // secondes au plus, puis on le laisse.
            let started = std::time::Instant::now();
            while !worker.is_finished() && started.elapsed() < SHUTDOWN_WAIT {
                std::thread::sleep(Duration::from_millis(20));
            }
            if worker.is_finished() {
                let _ = worker.join();
            }
        }
        self.api.forget_session();
    }
}

#[cfg(test)]
mod tests {
    use super::super::overkiz::parse_devices;
    use super::*;
    use std::sync::atomic::AtomicUsize;

    const DEVICES: &str = include_str!("fixtures/overkiz-devices.json");

    /// Un faux cloud : la liste enregistrée, des ordres notés, des pannes à la demande.
    #[derive(Default)]
    struct Fake {
        lists: AtomicUsize,
        orders: Mutex<Vec<(String, Order, String)>>,
        fail: Mutex<Option<OverkizError>>,
        /// Le volet (une partie de son adresse) que Somfy refuse.
        refuse: Mutex<Option<String>>,
        /// Les ordres reçus par le cloud, réussis ou non.
        calls: AtomicUsize,
        delay: Mutex<Duration>,
        /// Des volets en plus de ceux de la liste enregistrée.
        extra: AtomicUsize,
        forgets: AtomicUsize,
        logins_seen: Mutex<Vec<String>>,
    }

    impl OverkizApi for Fake {
        fn devices(&self, creds: &Credentials) -> Result<Vec<RemoteDevice>, OverkizError> {
            self.lists.fetch_add(1, Ordering::SeqCst);
            self.logins_seen.lock().unwrap().push(creds.user.clone());
            if let Some(e) = *self.fail.lock().unwrap() {
                return Err(e);
            }
            let mut list = parse_devices(DEVICES.as_bytes()).unwrap();
            for n in 0..self.extra.load(Ordering::SeqCst) {
                let mut more = list[0].clone();
                more.oid = format!("{n}{}", more.oid);
                more.url = format!("{}{n}", more.url);
                list.push(more);
            }
            Ok(list)
        }
        fn order(
            &self,
            _creds: &Credentials,
            url: &str,
            label: &str,
            order: Order,
        ) -> Result<(), OverkizError> {
            let delay = *self.delay.lock().unwrap();
            std::thread::sleep(delay);
            self.calls.fetch_add(1, Ordering::SeqCst);
            if self
                .refuse
                .lock()
                .unwrap()
                .as_ref()
                .is_some_and(|r| url.contains(r.as_str()))
            {
                return Err(OverkizError::Refused);
            }
            if let Some(e) = *self.fail.lock().unwrap() {
                return Err(e);
            }
            self.orders
                .lock()
                .unwrap()
                .push((url.to_string(), order, label.to_string()));
            Ok(())
        }
        fn forget_session(&self) {
            self.forgets.fetch_add(1, Ordering::SeqCst);
        }
    }

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ostal-somfy-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    struct Setup {
        enabled: bool,
        config: Value,
        secrets: BTreeMap<String, String>,
    }

    impl Setup {
        fn on() -> Self {
            Self {
                enabled: true,
                config: json!({"email": "sam@example.org", "exposed": null}),
                secrets: BTreeMap::from([(PASSWORD.to_string(), "pa\"ss\\".to_string())]),
            }
        }
        fn settings(&self) -> Settings<'_> {
            Settings::new(self.enabled, &self.config, &self.secrets)
        }
    }

    fn wait_idle(somfy: &Somfy) {
        for _ in 0..200 {
            if !somfy.lock().worker_running {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("le fil des ordres ne s'arrête pas");
    }

    fn enabled(fake: &Arc<Fake>, dir: Option<&Path>) -> (Arc<Somfy>, Setup) {
        let somfy = Arc::new(Somfy::new(dir, fake.clone()));
        let setup = Setup::on();
        somfy.start(&setup.settings());
        (somfy, setup)
    }

    #[test]
    fn nothing_is_called_while_off_or_incomplete() {
        let fake = Arc::new(Fake::default());
        let somfy = Arc::new(Somfy::new(None, fake.clone()));
        // Jamais configurée.
        somfy.start(&Setup::on().settings());
        let mut off = Setup::on();
        off.enabled = false;
        somfy.on_change(&off.settings(), &Changes::default());
        assert!(!somfy.tick(1.0, &off.settings()));
        // Allumée sans mot de passe : rien non plus, et rien n'est exposé.
        let mut no_password = Setup::on();
        no_password.secrets.clear();
        somfy.on_change(&no_password.settings(), &Changes::default());
        assert!(!somfy.tick(2.0, &no_password.settings()));
        // Sans identifiant.
        let mut no_email = Setup::on();
        no_email.config = json!({"email": "", "exposed": null});
        somfy.on_change(&no_email.settings(), &Changes::default());
        assert!(!somfy.tick(3.0, &no_email.settings()));
        assert_eq!(fake.lists.load(Ordering::SeqCst), 0);
        assert!(somfy.exposed().is_empty());
        assert_eq!(
            somfy.status(true, &no_email.config)["state"],
            "unconfigured"
        );
        assert_eq!(somfy.status(false, &no_email.config)["state"], "off");
    }

    #[test]
    fn enabling_reads_the_list_once_and_exposes_only_the_shutters() {
        let fake = Arc::new(Fake::default());
        let (somfy, setup) = enabled(&fake, None);
        assert!(somfy.take_changed());
        assert!(somfy.tick(10.0, &setup.settings()));
        assert!(!somfy.tick(11.0, &setup.settings()), "une seule lecture");
        assert_eq!(fake.lists.load(Ordering::SeqCst), 1);
        let names: Vec<_> = somfy.exposed().into_iter().map(|e| e.name).collect();
        assert_eq!(names, ["Porte", "Garage"], "ni le voyant, ni le Kit");
        let choices = somfy.choices();
        assert_eq!(choices.devices.len(), 3);
        assert!(choices.devices[0].selected && !choices.devices[2].selected);
        assert!(!choices.devices[2].commandable);
        // L'état montré à tous ne dit ni l'identifiant ni une adresse.
        let status = somfy.status(true, &setup.config).to_string();
        assert!(status.contains("\"ok\"") && status.contains("\"devices\":2"));
        assert!(
            !status.contains("sam@") && !status.contains("1234-5678") && !status.contains("rts")
        );
    }

    #[test]
    fn a_manual_choice_replaces_the_default_and_never_picks_what_cannot_open() {
        let fake = Arc::new(Fake::default());
        let (somfy, mut setup) = enabled(&fake, None);
        somfy.tick(10.0, &setup.settings());
        setup.config = json!({"email": "sam@example.org", "exposed": [
            "5a1ae8c2-0000-4000-8000-000000000002", // Garage
            "5a1ae8c2-0000-4000-8000-000000000004", // le voyant : ne sait pas ouvrir
        ]});
        somfy.on_change(
            &setup.settings(),
            &Changes {
                config: true,
                ..Changes::default()
            },
        );
        // Un simple choix ne rappelle pas le cloud.
        assert!(!somfy.tick(100.0, &setup.settings()));
        let names: Vec<_> = somfy.exposed().into_iter().map(|e| e.name).collect();
        assert_eq!(names, ["Garage"]);
    }

    #[test]
    fn ids_are_stable_in_the_extension_range_and_survive_a_restart_offline() {
        let dir = temp("ids");
        let fake = Arc::new(Fake::default());
        let (somfy, setup) = enabled(&fake, Some(&dir));
        somfy.tick(10.0, &setup.settings());
        let first = somfy.exposed();
        assert!(first
            .iter()
            .all(|e| protocol::events::is_extension_id(e.id)));
        assert_ne!(first[0].id, first[1].id);
        // Redémarrage : même liste, mêmes identifiants, sans aucun appel au cloud.
        let again_fake = Arc::new(Fake::default());
        let (again, again_setup) = enabled(&again_fake, Some(&dir));
        assert!(!again.tick(20.0, &again_setup.settings()));
        assert_eq!(again_fake.lists.load(Ordering::SeqCst), 0);
        assert_eq!(again.exposed(), first);
        // Le fichier est privé.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(dir.join(STATE_FILE))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_order_is_queued_shown_at_once_sent_by_the_worker_and_remembered() {
        let dir = temp("order");
        let fake = Arc::new(Fake::default());
        let (somfy, setup) = enabled(&fake, Some(&dir));
        somfy.tick(10.0, &setup.settings());
        let porte = somfy.exposed()[0].id;
        assert_eq!(somfy.exposed()[0].last_order, None);
        Somfy::order(&somfy, porte, Order::Open, 50.0).unwrap();
        wait_idle(&somfy);
        let sent = fake.orders.lock().unwrap().clone();
        assert_eq!(
            sent,
            vec![(
                "rts://1234-5678-9012/16756321".into(),
                Order::Open,
                "Ostal : Porte".into()
            )]
        );
        assert_eq!(somfy.exposed()[0].last_order, Some((true, 50.0)));
        // Après un redémarrage, le dernier ordre est toujours là (sans appel).
        let (again, _) = enabled(&Arc::new(Fake::default()), Some(&dir));
        assert_eq!(again.exposed()[0].last_order, Some((true, 50.0)));
        // Ni éteinte ni inconnue : refusé.
        assert_eq!(
            Somfy::order(&somfy, 12345, Order::Open, 60.0),
            Err(OrderError::Unknown)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_order_goes_back_to_the_previous_state_and_is_never_replayed() {
        let fake = Arc::new(Fake::default());
        let (somfy, setup) = enabled(&fake, None);
        somfy.tick(10.0, &setup.settings());
        let porte = somfy.exposed()[0].id;
        Somfy::order(&somfy, porte, Order::Open, 50.0).unwrap();
        wait_idle(&somfy);
        *fake.fail.lock().unwrap() = Some(OverkizError::Unreachable);
        Somfy::order(&somfy, porte, Order::Close, 60.0).unwrap();
        wait_idle(&somfy);
        assert_eq!(
            somfy.exposed()[0].last_order,
            Some((true, 50.0)),
            "l'ordre n'est pas parti"
        );
        let notices = somfy.take_notices();
        assert_eq!(notices.len(), 1);
        assert!(notices[0].starts_with("Porte"), "{notices:?}");
        assert!(somfy.status(true, &setup.config)["last_error"]
            .as_str()
            .unwrap()
            .contains("ne répond pas"));
        // Le réseau revient : rien n'est rejoué tout seul.
        *fake.fail.lock().unwrap() = None;
        assert!(!somfy.tick(70.0, &setup.settings()));
        assert_eq!(fake.orders.lock().unwrap().len(), 1);
        // Un ordre qui réussit efface l'erreur.
        // Somfy vient de ne pas répondre : pas d'ordre avant l'attente (30 s), jamais en rafale.
        assert!(matches!(
            Somfy::order(&somfy, porte, Order::Close, 80.0),
            Err(OrderError::Offline { wait_s: 10..=12 })
        ));
        Somfy::order(&somfy, porte, Order::Close, 130.0).unwrap();
        wait_idle(&somfy);
        assert_eq!(somfy.status(true, &setup.config)["last_error"], Value::Null);
        assert_eq!(somfy.exposed()[0].last_order, Some((false, 130.0)));
    }

    /// #40 : une règle qui attend l'ordre apprend s'il est vraiment parti.
    #[test]
    fn a_rule_waiting_for_an_order_learns_whether_it_left() {
        use crate::cover_reply::{self, Failure};
        let fake = Arc::new(Fake::default());
        let (somfy, setup) = enabled(&fake, None);
        somfy.tick(10.0, &setup.settings());
        let ids: Vec<u64> = somfy.exposed().iter().map(|e| e.id).collect();
        // Un ordre, et ce que la règle en apprend une fois la file vide.
        let order = |id, order, at| {
            let (request, mut rx) = cover_reply::register();
            let queued =
                Somfy::order_replying(&somfy, id, order, at, None, cover_reply::take(request));
            wait_idle(&somfy);
            (queued, rx.try_recv())
        };
        // Parti.
        assert_eq!(order(ids[0], Order::Open, 50.0), (Ok(()), Ok(Ok(()))));
        // Somfy ne répond pas : l'échec revient, et un nouvel essai a du sens.
        *fake.fail.lock().unwrap() = Some(OverkizError::Unreachable);
        let failure = Failure {
            why: "Somfy ne répond pas".into(),
            retry: true,
        };
        assert_eq!(
            order(ids[0], Order::Close, 60.0),
            (Ok(()), Ok(Err(failure.clone())))
        );
        // Refusé par la file (Somfy vient de ne pas répondre) : dit tout de suite.
        *fake.fail.lock().unwrap() = None;
        let (refused, told) = order(ids[0], Order::Close, 70.0);
        assert!(matches!(
            refused,
            Err(OrderError::Offline { wait_s: 20..=22 })
        ));
        assert_eq!(told, Ok(Err(failure)));
        // Un mot de passe refusé : pas de nouvel essai.
        *fake.fail.lock().unwrap() = Some(OverkizError::Rejected);
        let (_, outcome) = order(ids[1], Order::Open, 200.0);
        assert!(matches!(outcome, Ok(Err(Failure { retry: false, .. }))));
    }

    /// `n` volets commandés à `at` pendant que le cloud, lent, finit par rendre `fail`. Rend ce que
    /// chaque personne a appris, dans l'ordre de la file.
    fn cut(
        fake: &Arc<Fake>,
        somfy: &Arc<Somfy>,
        n: usize,
        at: f64,
        fail: OverkizError,
    ) -> Vec<crate::cover_reply::End> {
        *fake.fail.lock().unwrap() = Some(fail);
        *fake.delay.lock().unwrap() = Duration::from_millis(200);
        let ids: Vec<u64> = somfy.exposed().iter().map(|e| e.id).collect();
        let mut answers = Vec::new();
        for id in &ids[..n] {
            let (request, rx) = crate::cover_reply::register_person();
            let reply = crate::cover_reply::take(request);
            Somfy::order_replying(somfy, *id, Order::Close, at, None, reply).unwrap();
            answers.push(rx);
        }
        wait_idle(somfy);
        *fake.fail.lock().unwrap() = None;
        *fake.delay.lock().unwrap() = Duration::ZERO;
        answers
            .iter_mut()
            .map(|rx| rx.try_recv().unwrap())
            .collect()
    }

    fn big_house() -> (Arc<Fake>, Arc<Somfy>, Setup, Vec<u64>) {
        let fake = Arc::new(Fake::default());
        fake.extra.store(4, Ordering::SeqCst);
        let (somfy, setup) = enabled(&fake, None);
        somfy.tick(0.0, &setup.settings());
        let ids = somfy.exposed().iter().map(|e| e.id).collect();
        (fake, somfy, setup, ids)
    }

    /// Une coupure avec 3 ou 5 ordres en file : un seul appel, un seul échec, 30 s d'attente.
    #[test]
    fn an_outage_counts_once_whatever_the_queue() {
        use crate::cover_reply::End;
        for n in [3, 5] {
            let (fake, somfy, _, ids) = big_house();
            let answers = cut(&fake, &somfy, n, 100.0, OverkizError::Unreachable);
            assert_eq!(fake.calls.load(Ordering::SeqCst), 1, "un seul ordre bute");
            assert_eq!(answers[0], End::Unknown("Somfy ne répond pas".into()));
            for answer in &answers[1..] {
                assert_eq!(*answer, End::NotDone("Somfy ne répond pas".into()));
            }
            assert_eq!(somfy.take_notices().len(), n, "chaque volet est dit");
            assert!(somfy.exposed().iter().all(|e| e.last_order.is_none()));
            // Pendant l'attente : refusé tout de suite, sans appel.
            assert!(matches!(
                Somfy::order(&somfy, ids[4], Order::Close, 120.0),
                Err(OrderError::Offline { wait_s: 1..=20 })
            ));
            assert_eq!(fake.calls.load(Ordering::SeqCst), 1);
            // Internet est revenu : au bout de 30 s, tous les volets répondent.
            for id in &ids {
                Somfy::order(&somfy, *id, Order::Close, 132.0).unwrap();
            }
            for _ in 0..ORDER_LIMIT.as_secs() + 10 {
                if !somfy.lock().worker_running {
                    break;
                }
                std::thread::sleep(Duration::from_secs(1));
            }
            assert_eq!(fake.orders.lock().unwrap().len(), ids.len());
        }
    }

    /// Une panne qui dure : l'attente des ordres ne dépasse jamais une minute ; celle de la liste, si.
    #[test]
    fn a_long_outage_never_blocks_the_orders_for_more_than_a_minute() {
        let (fake, somfy, setup, ids) = big_house();
        for at in [100.0, 200.0, 300.0, 400.0] {
            cut(&fake, &somfy, 3, at, OverkizError::Unreachable);
        }
        assert!(matches!(
            Somfy::order(&somfy, ids[0], Order::Close, 401.0),
            Err(OrderError::Offline { wait_s: 50..=70 })
        ));
        // La liste échoue plusieurs fois : elle attend 4 minutes, les ordres une au plus.
        *fake.fail.lock().unwrap() = Some(OverkizError::Unreachable);
        somfy.request_refresh(1000.0).unwrap();
        assert!(somfy.tick(1000.0, &setup.settings()));
        assert!(somfy.tick(1061.0, &setup.settings()));
        assert!(somfy.tick(1182.0, &setup.settings()));
        assert!(!somfy.tick(1182.0 + 239.0, &setup.settings()));
        *fake.fail.lock().unwrap() = None;
        assert_eq!(Somfy::order(&somfy, ids[0], Order::Close, 1243.0), Ok(()));
        wait_idle(&somfy);
    }

    /// L'horloge du Mac recule d'une heure pendant une attente : elle ne s'allonge pas d'autant.
    #[test]
    fn a_clock_set_back_never_lengthens_a_wait() {
        let mut waits = Waits::default();
        waits.outage(10_000.0);
        assert_eq!(
            waits.order("a", 6_400.0),
            Err(OrderError::Offline { wait_s: 60 })
        );
        assert_eq!(waits.order("a", 6_460.0), Ok(()));
        waits.refused.insert("a".into(), 10_030.0);
        assert_eq!(
            waits.order("a", 6_460.0),
            Err(OrderError::Refused { wait_s: 30 })
        );
        waits.limited(10_000.0);
        assert_eq!(
            waits.order("a", 6_400.0),
            Err(OrderError::Limited { wait_s: 900 })
        );
        // La liste non plus.
        let fake = Arc::new(Fake::default());
        let (somfy, setup) = enabled(&fake, None);
        *fake.fail.lock().unwrap() = Some(OverkizError::Unreachable);
        assert!(somfy.tick(10_000.0, &setup.settings()));
        assert!(!somfy.tick(6_400.0, &setup.settings()));
        assert!(somfy.tick(7_301.0, &setup.settings()));
    }

    /// Un volet que Somfy refuse n'arrête que lui : les autres de la file partent.
    #[test]
    fn a_refused_shutter_does_not_block_the_others() {
        use crate::cover_reply::End;
        let (fake, somfy, _, ids) = big_house();
        *fake.refuse.lock().unwrap() = Some("16756321".into()); // « Porte » et ses copies…
        let refused = |oid_url: &str| oid_url.contains("16756321");
        let urls: Vec<bool> = somfy
            .lock()
            .saved
            .devices
            .iter()
            .filter(|d| d.kind == SHUTTER_KIND && d.commandable)
            .map(|d| refused(&d.url))
            .collect();
        let bad = urls.iter().position(|r| *r).unwrap();
        let good = urls.iter().position(|r| !*r).unwrap();
        let (request, mut rx) = crate::cover_reply::register_person();
        let reply = crate::cover_reply::take(request);
        Somfy::order_replying(&somfy, ids[bad], Order::Close, 100.0, None, reply).unwrap();
        Somfy::order(&somfy, ids[good], Order::Close, 100.0).unwrap();
        wait_idle(&somfy);
        assert_eq!(
            rx.try_recv(),
            Ok(End::NotDone("Somfy refuse l'ordre pour ce volet".into()))
        );
        assert_eq!(fake.orders.lock().unwrap().len(), 1, "l'autre est parti");
        // Lui seul attend 30 s, même après la réussite d'un autre.
        assert!(matches!(
            Somfy::order(&somfy, ids[bad], Order::Close, 110.0),
            Err(OrderError::Refused { .. })
        ));
        assert_eq!(Somfy::order(&somfy, ids[good], Order::Open, 110.0), Ok(()));
        wait_idle(&somfy);
        *fake.refuse.lock().unwrap() = None;
        assert_eq!(Somfy::order(&somfy, ids[bad], Order::Close, 132.0), Ok(()));
        wait_idle(&somfy);
    }

    /// « Trop de demandes » : plus aucun appel, et une attente qui double jusqu'à 15 minutes.
    #[test]
    fn too_many_requests_keep_their_long_wait() {
        use crate::cover_reply::End;
        let (fake, somfy, setup, ids) = big_house();
        let mut at = 100.0;
        for wait in [60.0, 120.0, 240.0, 480.0, 900.0, 900.0] {
            let calls = fake.calls.load(Ordering::SeqCst);
            let answers = cut(&fake, &somfy, 3, at, OverkizError::TooMany);
            assert_eq!(fake.calls.load(Ordering::SeqCst), calls + 1);
            for answer in answers {
                assert_eq!(answer, End::NotDone("Somfy reçoit trop de demandes".into()));
            }
            assert!(matches!(
                Somfy::order(&somfy, ids[4], Order::Close, at + wait - 2.0),
                Err(OrderError::Limited { .. })
            ));
            // « Actualiser » ne passe pas outre.
            let lists = fake.lists.load(Ordering::SeqCst);
            assert_eq!(
                somfy.request_refresh(at + wait - 2.0),
                Err(RefreshError::Limited)
            );
            somfy.tick(at + wait - 2.0, &setup.settings());
            assert_eq!(fake.lists.load(Ordering::SeqCst), lists);
            at += wait + 2.0;
        }
        assert_eq!(Somfy::order(&somfy, ids[0], Order::Close, at), Ok(()));
        wait_idle(&somfy);
        assert_eq!(fake.orders.lock().unwrap().len(), 1);
    }

    /// Un ordre périmé dans la file ne part jamais ; il est alors « non exécuté ». Sans réponse de
    /// Somfy, une personne apprend qu'on ne sait pas.
    #[test]
    fn an_order_too_old_in_the_queue_never_leaves() {
        use crate::cover_reply::{self, End};
        let fake = Arc::new(Fake::default());
        let (somfy, setup) = enabled(&fake, None);
        somfy.tick(10.0, &setup.settings());
        let ids: Vec<u64> = somfy.exposed().iter().map(|e| e.id).collect();
        // Le premier occupe Somfy 300 ms ; le second n'était valable que 100 ms.
        *fake.delay.lock().unwrap() = Duration::from_millis(300);
        Somfy::order(&somfy, ids[0], Order::Open, 50.0).unwrap();
        for _ in 0..100 {
            if somfy.lock().queue.is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        let (request, mut rx) = cover_reply::register_person();
        let reply = cover_reply::take(request);
        Somfy::order_replying(&somfy, ids[1], Order::Close, 50.0, Some(50.1), reply).unwrap();
        wait_idle(&somfy);
        assert_eq!(
            fake.orders.lock().unwrap().len(),
            1,
            "le second n'est pas parti"
        );
        assert_eq!(
            rx.try_recv(),
            Ok(End::NotDone("resté trop longtemps en attente".into()))
        );
        assert_eq!(
            somfy.exposed()[1].last_order,
            None,
            "l'état d'avant revient"
        );
        // Un ordre sans date limite part ; Somfy muet : la fin est inconnue, pas « non exécutée ».
        *fake.fail.lock().unwrap() = Some(OverkizError::Unreachable);
        let (request, mut rx) = cover_reply::register_person();
        let reply = cover_reply::take(request);
        Somfy::order_replying(&somfy, ids[1], Order::Close, 60.0, None, reply).unwrap();
        wait_idle(&somfy);
        assert_eq!(
            rx.try_recv(),
            Ok(End::Unknown("Somfy ne répond pas".into()))
        );
    }

    /// Douze volets commandés d'un coup, sans date limite, partent tous ; et la limite laisse 3 s de
    /// réponse à chacun.
    #[test]
    fn twelve_shutters_ordered_at_once_all_leave() {
        let fake = Arc::new(Fake::default());
        fake.extra.store(10, Ordering::SeqCst);
        let (somfy, setup) = enabled(&fake, None);
        somfy.tick(10.0, &setup.settings());
        let ids: Vec<u64> = somfy.exposed().iter().map(|e| e.id).collect();
        assert_eq!(ids.len(), 12);
        for id in ids {
            Somfy::order(&somfy, id, Order::Close, 50.0).unwrap();
        }
        // Environ 9 s ; sur une machine chargée, bien plus. Passé la limite, un ordre serait abandonné.
        for _ in 0..ORDER_LIMIT.as_secs() + 10 {
            if !somfy.lock().worker_running {
                break;
            }
            std::thread::sleep(Duration::from_secs(1));
        }
        assert_eq!(fake.orders.lock().unwrap().len(), 12);
        assert!(12 * (Duration::from_secs(3) + ORDER_GAP) < ORDER_LIMIT);
    }

    #[test]
    fn the_sleep_of_the_mac_counts_in_the_age_of_an_order() {
        assert!(!Expiry::after(ORDER_LIMIT).passed());
        let old = Expiry {
            wall: SystemTime::now() - Duration::from_secs(1),
            ..Expiry::after(ORDER_LIMIT)
        };
        assert!(old.passed(), "la veille du Mac compte");
    }

    #[test]
    fn orders_are_sent_one_at_a_time_and_a_newer_one_replaces_a_waiting_one() {
        let fake = Arc::new(Fake::default());
        let (somfy, setup) = enabled(&fake, None);
        somfy.tick(10.0, &setup.settings());
        let ids: Vec<u64> = somfy.exposed().iter().map(|e| e.id).collect();
        // Trois ordres d'affilée : ouvrir et fermer la porte (le dernier gagne), ouvrir le garage.
        Somfy::order(&somfy, ids[0], Order::Open, 50.0).unwrap();
        Somfy::order(&somfy, ids[1], Order::Open, 50.1).unwrap();
        Somfy::order(&somfy, ids[0], Order::Close, 50.2).unwrap();
        wait_idle(&somfy);
        let sent = fake.orders.lock().unwrap().clone();
        // Au plus un ordre par volet est parti après le premier ; jamais deux en même temps.
        assert!(sent.len() <= 3 && sent.len() >= 2, "{sent:?}");
        assert_eq!(somfy.exposed()[0].last_order, Some((false, 50.2)));
        assert_eq!(somfy.exposed()[1].last_order, Some((true, 50.1)));
    }

    #[test]
    fn refused_credentials_stop_every_call_until_they_change() {
        let fake = Arc::new(Fake::default());
        *fake.fail.lock().unwrap() = Some(OverkizError::Rejected);
        let (somfy, mut setup) = enabled(&fake, None);
        assert!(somfy.tick(10.0, &setup.settings()));
        assert_eq!(somfy.status(true, &setup.config)["state"], "rejected");
        assert!(somfy.rejected());
        // Ni relecture automatique, ni « Actualiser », ni ordre : jamais deux fois le même essai.
        for t in [11.0, 1000.0, 100_000.0] {
            assert!(!somfy.tick(t, &setup.settings()));
        }
        assert_eq!(
            somfy.request_refresh(100_000.0),
            Err(RefreshError::Rejected)
        );
        assert_eq!(fake.lists.load(Ordering::SeqCst), 1);
        // Un autre mot de passe : on réessaie, une seule fois.
        *fake.fail.lock().unwrap() = None;
        setup.secrets.insert(PASSWORD.into(), "nouveau".into());
        somfy.on_change(
            &setup.settings(),
            &Changes {
                secrets: true,
                ..Changes::default()
            },
        );
        assert!(!somfy.rejected());
        assert!(somfy.tick(20.0, &setup.settings()));
        assert_eq!(somfy.status(true, &setup.config)["state"], "ok");
        assert_eq!(fake.lists.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn offline_retries_with_a_growing_delay_and_keeps_the_known_list() {
        let fake = Arc::new(Fake::default());
        let (somfy, setup) = enabled(&fake, None);
        somfy.tick(0.0, &setup.settings());
        let before = somfy.exposed();
        assert_eq!(before.len(), 2);
        // La liste est relue sur demande, mais le cloud ne répond pas.
        *fake.fail.lock().unwrap() = Some(OverkizError::Unreachable);
        somfy.request_refresh(1000.0).unwrap();
        assert!(somfy.tick(1000.0, &setup.settings()));
        assert_eq!(somfy.status(true, &setup.config)["state"], "offline");
        assert_eq!(somfy.exposed(), before, "la dernière liste reste");
        // 1 minute, puis 2, puis 4 : jamais plus tôt.
        assert!(!somfy.tick(1030.0, &setup.settings()));
        assert!(somfy.tick(1061.0, &setup.settings()));
        assert!(!somfy.tick(1061.0 + 100.0, &setup.settings()));
        assert!(somfy.tick(1061.0 + 121.0, &setup.settings()));
        assert_eq!(fake.lists.load(Ordering::SeqCst), 4);
        // « Actualiser » en rafale est refusé.
        assert_eq!(
            somfy.request_refresh(1061.0 + 125.0),
            Err(RefreshError::TooSoon)
        );
    }

    #[test]
    fn switching_off_or_clearing_the_password_removes_the_shutters_and_stops_the_calls() {
        let fake = Arc::new(Fake::default());
        let (somfy, mut setup) = enabled(&fake, None);
        somfy.tick(10.0, &setup.settings());
        let porte = somfy.exposed()[0].id;
        assert_eq!(somfy.exposed().len(), 2);
        // Mot de passe effacé : même effet que l'extinction.
        let secrets = std::mem::take(&mut setup.secrets);
        somfy.on_change(
            &setup.settings(),
            &Changes {
                secrets: true,
                ..Changes::default()
            },
        );
        assert!(somfy.exposed().is_empty());
        assert_eq!(
            Somfy::order(&somfy, porte, Order::Open, 20.0),
            Err(OrderError::Disabled)
        );
        assert_eq!(somfy.request_refresh(1e6), Err(RefreshError::Disabled));
        // La session est oubliée par le fil des extensions (jamais sous le verrou des réglages).
        assert_eq!(fake.forgets.load(Ordering::SeqCst), 0);
        assert!(!somfy.tick(30.0, &setup.settings()));
        assert_eq!(fake.forgets.load(Ordering::SeqCst), 1);
        // Remis : les mêmes volets, les mêmes identifiants.
        setup.secrets = secrets;
        somfy.on_change(
            &setup.settings(),
            &Changes {
                secrets: true,
                ..Changes::default()
            },
        );
        somfy.tick(40.0, &setup.settings());
        assert_eq!(somfy.exposed()[0].id, porte);
        // Éteinte.
        setup.enabled = false;
        somfy.on_change(
            &setup.settings(),
            &Changes {
                switched: Some(false),
                ..Changes::default()
            },
        );
        assert!(somfy.exposed().is_empty());
        let lists = fake.lists.load(Ordering::SeqCst);
        assert!(!somfy.tick(50.0, &setup.settings()));
        assert_eq!(fake.lists.load(Ordering::SeqCst), lists);
        somfy.shutdown();
    }

    #[test]
    fn shutdown_waits_for_the_worker_and_drops_the_waiting_orders() {
        let fake = Arc::new(Fake::default());
        let (somfy, setup) = enabled(&fake, None);
        somfy.tick(10.0, &setup.settings());
        let ids: Vec<u64> = somfy.exposed().iter().map(|e| e.id).collect();
        Somfy::order(&somfy, ids[0], Order::Open, 50.0).unwrap();
        somfy.shutdown();
        assert!(!somfy.lock().worker_running);
        assert_eq!(
            Somfy::order(&somfy, ids[1], Order::Open, 51.0),
            Err(OrderError::Disabled)
        );
    }

    #[test]
    fn a_refused_account_is_not_retried_after_a_restart_until_it_changes() {
        let dir = temp("rejected");
        let fake = Arc::new(Fake::default());
        *fake.fail.lock().unwrap() = Some(OverkizError::Rejected);
        let (somfy, setup) = enabled(&fake, Some(&dir));
        assert!(somfy.tick(10.0, &setup.settings()));
        // Le fichier garde une empreinte, jamais le mot de passe.
        let file = std::fs::read_to_string(dir.join(STATE_FILE)).unwrap();
        assert!(
            file.contains("rejected") && !file.contains("pa\\\"ss"),
            "{file}"
        );
        // Redémarrage, même compte : aucun appel, état « refusé ».
        let again_fake = Arc::new(Fake::default());
        let (again, again_setup) = enabled(&again_fake, Some(&dir));
        assert!(!again.tick(20.0, &again_setup.settings()));
        assert_eq!(again_fake.lists.load(Ordering::SeqCst), 0);
        assert!(again.rejected());
        // Un autre mot de passe : on réessaie.
        let mut other = Setup::on();
        other.secrets.insert(PASSWORD.into(), "autre".into());
        again.on_change(
            &other.settings(),
            &Changes {
                secrets: true,
                ..Changes::default()
            },
        );
        assert!(again.tick(30.0, &other.settings()));
        assert_eq!(again_fake.lists.load(Ordering::SeqCst), 1);
        assert!(!again.rejected());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn debug_never_shows_a_device_address() {
        let somfy = Arc::new(Somfy::new(None, Arc::new(Fake::default())));
        let setup = Setup::on();
        somfy.start(&setup.settings());
        somfy.tick(1.0, &setup.settings());
        let shown = format!("{:?}", somfy.lock().saved);
        assert!(
            shown.contains("Porte") && !shown.contains("rts://") && !shown.contains("1234-5678")
        );
    }

    #[test]
    fn config_is_checked_and_cleaned() {
        let ok =
            normalize(&json!({"email": "  sam@example.org ", "exposed": ["a", "a", "b"]})).unwrap();
        assert_eq!(
            ok,
            json!({"email": "sam@example.org", "exposed": ["a", "b"]})
        );
        assert_eq!(
            normalize(&json!({})).unwrap(),
            json!({"email": "", "exposed": null})
        );
        for bad in [
            json!([]),
            json!({"email": 3}),
            json!({"password": "x"}),
            json!({"email": "a\u{7}b"}),
            json!({"exposed": "a"}),
            json!({"exposed": [1]}),
            json!({"exposed": [""]}),
        ] {
            assert!(normalize(&bad).is_err(), "{bad}");
        }
    }
}
