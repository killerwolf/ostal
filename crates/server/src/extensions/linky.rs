//! Extension « Électricité (Linky) » : la consommation d'électricité de la veille, par jour et à
//! la demi-heure, relevée chez Enedis par **Conso API** (`conso.boris.sh`, passerelle gratuite et
//! indépendante) avec un jeton personnel.
//!
//! - **Désactivée par défaut** ; tant qu'elle l'est, ou sans numéro de compteur (PRM) ni jeton,
//!   aucun appel ne part. Le PRM (`config.prm`, privé) et le jeton (un secret) se règlent
//!   **seulement** dans Ostal Server, sur le Mac. Ni l'un ni l'autre ne va au journal, dans l'API
//!   ou dans `linky.json` (des empreintes seulement).
//! - **Peu d'appels**, comme Conso API le demande : à l'activation, la reprise de l'historique par
//!   tranches (une tranche par tour, une minute au moins entre deux appels) ; puis un relevé par
//!   jour à une heure fixe propre au compteur entre 6 h 10 et 7 h 50 (quotidien, puis courbe), un
//!   second essai entre 9 h 30 et 10 h si la veille manque, rien après 10 h. Voir `conso.rs`.
//! - **Erreurs** : jeton refusé (401 ou 403 sur le quotidien) ⇒ plus aucun appel tant que le PRM
//!   ou le jeton ne change pas, même après un redémarrage ; 400 ⇒ jamais rejoué (la tranche est
//!   sautée) ; réponse illisible pendant la reprise ⇒ la même tranche est redemandée après une heure,
//!   puis après un jour, puis sautée ; deux tranches sautées de suite finissent la reprise ; 429, 5xx ou pas de réponse ⇒ nouvel essai après 1, 2, 4… minutes (15 au plus), sans
//!   sortir de la fenêtre pour le relevé du jour. La courbe est à part : un refus sur la courbe (non
//!   activée chez Enedis) ne bloque jamais le quotidien.
//! - Les séries restent quand on l'éteint (masquées) ; « Délier » ou un autre PRM les efface.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use chrono::{Duration as Days, NaiveDate, NaiveDateTime, Timelike};
use serde::Serialize;
use serde_json::{json, Value};

use super::conso::{self, Saved};
use super::{Changes, Descriptor, Extension, SecretField, Settings};

pub const ID: &str = "linky";
pub const STATE_FILE: &str = "linky.json";
pub const TOKEN: &str = "token";
/// La page où l'on donne son consentement et où l'on obtient le jeton.
pub const CONSENT_URL: &str = "https://conso.boris.sh/";
const API: &str = "https://conso.boris.sh/api";
/// Rien qui identifie la maison : le nom du logiciel seulement.
const USER_AGENT: &str = "Ostal";
/// Au moins une minute entre deux appels.
pub const MIN_GAP_S: f64 = 60.0;
/// Une tranche de reprise du quotidien (jours).
const DAILY_CHUNK_DAYS: i64 = 180;
/// La courbe : les 7 derniers jours.
const CURVE_DAYS: i64 = 7;
/// Le relevé du jour redemande la dernière semaine (corrections d'Enedis, jours manqués).
const REFRESH_DAYS: i64 = 7;
/// Une réponse illisible pendant la reprise : la même tranche est redemandée après ces attentes, puis
/// sautée.
const BACKFILL_RETRY_S: [f64; 2] = [3600.0, 86_400.0];
/// Autant de tranches sautées de suite finissent la reprise.
const BACKFILL_MAX_SKIPPED: u8 = 2;
const TIMEOUT: Duration = Duration::from_secs(15);
const MAX_BYTES: usize = 1024 * 1024;

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "Électricité (Linky)",
    description: "Votre consommation d'électricité de la veille, jour par jour et à la demi-heure, \
relevée chez Enedis : page Consommation et tuile « Hier » dans l'app web.",
    disclosure: "Une fois activée, Ostal interroge Conso API (conso.boris.sh, service indépendant, \
sur Internet) avec votre jeton et votre numéro de compteur (PRM), une fois par jour entre 6 h et \
10 h, et à l'activation pour reprendre l'historique. Conso API relaie la demande à Enedis et voit \
passer vos consommations ; il dit ne rien garder. Rien d'autre ne part. Désactivée, plus aucun appel.",
    secrets: &[SecretField {
        key: TOKEN,
        label: "Jeton Conso API",
        help: "Obtenu sur conso.boris.sh après avoir donné votre accord dans votre espace client \
Enedis. Il reste sur ce Mac et n'est jamais réaffiché.",
    }],
    private_config: &["prm"],
    normalize,
};

/// Valide la configuration `{"prm": "" | "<14 chiffres>"}` (les espaces sont retirés) ; rien
/// d'autre n'est gardé.
fn normalize(value: &Value) -> Result<Value, &'static str> {
    const BAD: &str = "Réglages Linky invalides.";
    let obj = value.as_object().ok_or(BAD)?;
    if obj.keys().any(|k| k != "prm") {
        return Err(BAD);
    }
    let prm: String = match obj.get("prm") {
        None | Some(Value::Null) => String::new(),
        Some(v) => v
            .as_str()
            .ok_or(BAD)?
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect(),
    };
    if !prm.is_empty() && (prm.len() != 14 || !prm.chars().all(|c| c.is_ascii_digit())) {
        return Err("Numéro de compteur (PRM) invalide : 14 chiffres.");
    }
    Ok(json!({ "prm": prm }))
}

fn prm_of(config: &Value) -> String {
    normalize(config)
        .ok()
        .and_then(|c| c["prm"].as_str().map(str::to_string))
        .unwrap_or_default()
}

/// Changer de PRM **sans redonner le jeton** efface le jeton : il ne part jamais pour un autre
/// compteur. Appelée par `Extensions::update` avant l'écriture.
pub fn guard_prm_change(update: &mut super::Update, current: &Value) {
    let Some(new) = update.config.as_ref().and_then(|c| normalize(c).ok()) else {
        return; // refusée plus loin
    };
    if prm_of(&new) != prm_of(current) && !update.secrets.contains_key(TOKEN) {
        update.secrets.insert(TOKEN.to_string(), None);
    }
}

// ---- l'appel ---------------------------------------------------------------------------------

/// Ce qu'on demande à Conso API.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// `consommation_quotidienne` : Wh par jour.
    Daily,
    /// `courbe_de_charge_consommation` : W moyens par demi-heure.
    Curve,
}

impl Kind {
    fn path(self) -> &'static str {
        match self {
            Kind::Daily => "consommation_quotidienne",
            Kind::Curve => "courbe_de_charge_consommation",
        }
    }
}

/// Pourquoi un appel n'a rien donné.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FetchError {
    /// 401 ou 403 : jeton invalide, révoqué, ou sans accès à ce PRM (ou à cette donnée).
    Rejected,
    /// 400 ou 404 : la demande elle-même (dates, donnée non disponible) ; jamais rejouée.
    BadRequest,
    /// 429 ou 5xx : Conso API ou Enedis débordés ; plus tard.
    Busy,
    /// Pas de réponse (hors ligne, délai, curl absent).
    Unreachable,
}

/// Qui parle à Conso API : le vrai (`CurlLinky`), la démonstration ou un faux (essais). Rend le
/// corps de la réponse (200) ; l'analyse est faite par l'extension.
pub trait LinkyApi: Send + Sync {
    /// Les mesures de `from` (inclus) à `to` (exclu), dates locales. Bloquant.
    fn fetch(
        &self,
        kind: Kind,
        prm: &str,
        token: &str,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<Vec<u8>, FetchError>;
    /// L'écart minimal entre deux appels.
    fn min_gap_s(&self) -> f64 {
        MIN_GAP_S
    }
}

fn status_error(status: u16) -> Option<FetchError> {
    match status {
        200 => None,
        401 | 403 => Some(FetchError::Rejected),
        400 | 404 | 422 => Some(FetchError::BadRequest),
        429 | 500..=599 => Some(FetchError::Busy),
        _ => Some(FetchError::Unreachable),
    }
}

/// Le vrai Conso API, par le `curl` du système. Le jeton n'est que dans l'en-tête, transmis à
/// `curl` par son entrée standard (jamais en argument) ; l'adresse (qui porte le PRM) aussi.
#[derive(Default)]
pub struct CurlLinky;

impl LinkyApi for CurlLinky {
    fn fetch(
        &self,
        kind: Kind,
        prm: &str,
        token: &str,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<Vec<u8>, FetchError> {
        if prm.len() != 14 || !prm.chars().all(|c| c.is_ascii_digit()) {
            return Err(FetchError::BadRequest);
        }
        let url = format!(
            "{API}/{}?pointId={prm}&dateDebut={}&dateFin={}",
            kind.path(),
            from.format("%Y-%m-%d"),
            to.format("%Y-%m-%d")
        );
        let headers = [
            format!("Authorization: Bearer {token}"),
            "Accept: application/json".to_string(),
            format!("User-Agent: {USER_AGENT}"),
        ];
        let config = crate::curl::Call {
            method: "GET",
            url: &url,
            headers: &headers,
            body: None,
        }
        .config()
        .ok_or(FetchError::Rejected)?;
        let reply = crate::curl::run(&config, TIMEOUT, "=https", MAX_BYTES)
            .map_err(|_| FetchError::Unreachable)?;
        match status_error(reply.status) {
            None => Ok(reply.body),
            Some(e) => Err(e),
        }
    }
}

/// La démonstration : jamais de réseau ; des réponses plausibles et déterministes, dans la forme
/// de Conso API (Wh par jour, W par demi-heure, horodatage de fin en heure locale).
pub struct DemoLinky;

/// Wh d'un jour de démonstration : plus en hiver, un peu de variation d'un jour à l'autre.
fn demo_wh(day: NaiveDate) -> f64 {
    use chrono::Datelike;
    let doy = f64::from(day.ordinal());
    let n = day.num_days_from_ce() as f64;
    let season = 9000.0 + 4500.0 * (std::f64::consts::TAU * (doy - 15.0) / 365.0).cos();
    (season + 1800.0 * (n * 1.7).sin() + 700.0 * (n * 0.37).cos()).round()
}

/// W moyens d'une demi-heure de démonstration (fin à `h` heures) : nuit basse, pics matin et soir.
fn demo_w(h: f64, n: f64) -> f64 {
    let bump = |c: f64, w: f64, a: f64| a * (-((h - c) / w).powi(2)).exp();
    (180.0
        + bump(7.5, 1.0, 1400.0)
        + bump(12.5, 1.2, 700.0)
        + bump(19.5, 1.6, 2100.0)
        + 120.0 * (n * 0.9).sin().abs())
    .round()
}

impl LinkyApi for DemoLinky {
    fn fetch(
        &self,
        kind: Kind,
        _prm: &str,
        _token: &str,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<Vec<u8>, FetchError> {
        let mut points = Vec::new();
        let mut day = from;
        while day < to {
            match kind {
                Kind::Daily => points.push(json!({
                    "v": demo_wh(day).to_string(),
                    "d": day.format("%Y-%m-%d").to_string(),
                })),
                Kind::Curve => {
                    for k in 1..=48 {
                        let end =
                            day.and_hms_opt(0, 0, 0).unwrap_or_default() + Days::minutes(30 * k);
                        let n = (day
                            .and_hms_opt(0, 0, 0)
                            .unwrap_or_default()
                            .and_utc()
                            .timestamp()
                            / 1800
                            + k) as f64;
                        points.push(json!({
                            "v": demo_w(k as f64 / 2.0, n).to_string(),
                            "d": end.format("%Y-%m-%d %H:%M:%S").to_string(),
                            "p": "PT30M",
                        }));
                    }
                }
            }
            day += Days::days(1);
        }
        let unit = if kind == Kind::Daily { "Wh" } else { "W" };
        Ok(serde_json::to_vec(&json!({
            "grandeur": [{"grandeurMetier": "CONS", "unite": unit, "points": points}]
        }))
        .unwrap_or_default())
    }

    fn min_gap_s(&self) -> f64 {
        0.0
    }
}

// ---- l'état ----------------------------------------------------------------------------------

/// Le compte en mémoire : jamais montré (`Debug` le masque).
#[derive(Clone, PartialEq)]
struct Account {
    prm: String,
    token: String,
}

impl std::fmt::Debug for Account {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Account { .. }")
    }
}

impl Account {
    fn fingerprint(&self) -> String {
        conso::fingerprint("ostal-linky", &[&self.prm, &self.token])
    }
}

fn point_of(prm: &str) -> String {
    if prm.is_empty() {
        String::new()
    } else {
        conso::fingerprint("ostal-linky-prm", &[prm])
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Health {
    /// Pas encore de réponse.
    Waiting,
    Ok,
    /// Pas de réponse, ou Conso API débordé : nouvel essai bientôt.
    Offline,
    /// Une réponse qui n'a pas la forme attendue.
    BadReply,
    /// Jeton refusé : plus aucun appel tant qu'il ne change pas.
    Rejected,
}

/// Pourquoi on appelle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Purpose {
    Backfill,
    Refresh,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Job {
    kind: Kind,
    from: NaiveDate,
    to: NaiveDate,
    purpose: Purpose,
}

#[derive(Debug)]
struct Inner {
    saved: Saved,
    account: Option<Account>,
    enabled: bool,
    health: Health,
    generation: u64,
    last_call: Option<f64>,
    daily_failures: u32,
    daily_retry_at: f64,
    curve_failures: u32,
    curve_retry_at: f64,
    /// La reprise de l'historique : réponses illisibles pour la tranche en cours, prochain essai de
    /// cette tranche, tranches sautées de suite. En mémoire seulement.
    backfill_tries: usize,
    backfill_retry_at: f64,
    backfill_skipped: u8,
    /// Le jour du relevé quotidien et le nombre d'essais aboutis ce jour-là (réponse ou 400).
    refresh_day: Option<NaiveDate>,
    refresh_tries: u8,
    /// Le jour où la courbe a été relevée (ou dite indisponible).
    curve_day: Option<NaiveDate>,
    /// La dernière demande de courbe a été refusée (courbe non activée chez Enedis ?).
    curve_unavailable: bool,
}

impl Inner {
    fn restart_backfill_tries(&mut self) {
        self.backfill_tries = 0;
        self.backfill_retry_at = 0.0;
        self.backfill_skipped = 0;
    }

    /// Renonce à une tranche de l'historique et passe à celle d'avant ; après deux de suite, il n'y a
    /// sans doute plus rien : la reprise est finie.
    fn skip_backfill_chunk(&mut self, job: &Job) {
        self.backfill_tries = 0;
        self.backfill_retry_at = 0.0;
        self.backfill_skipped += 1;
        self.saved.backfill_until = Some(job.from.format("%Y-%m-%d").to_string());
        if self.backfill_skipped >= BACKFILL_MAX_SKIPPED {
            self.saved.backfill_done = true;
        }
    }
}

/// Le relevé de la veille, pour la tuile « Hier ».
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Day {
    pub date: String,
    pub kwh: f64,
}

/// Ce que `GET /api/energy` montre de l'électricité : jamais le PRM ni le jeton.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Energy {
    pub enabled: bool,
    /// `off`, `unconfigured`, `waiting`, `ok`, `offline`, `unexpected`, `rejected`.
    pub state: &'static str,
    pub yesterday: Option<Day>,
    /// `[date locale, kWh]`, triées.
    pub daily: Vec<(String, f64)>,
    /// `[début de la demi-heure (s Unix), kW moyens]`, triées, 7 jours au plus.
    pub curve: Vec<(i64, f64)>,
    pub last_ok: Option<f64>,
    /// La reprise de l'historique est en cours.
    pub backfilling: bool,
    /// La courbe à la demi-heure est refusée (à activer dans l'espace Enedis).
    pub curve_unavailable: bool,
}

pub struct Linky {
    dir: Option<PathBuf>,
    api: Arc<dyn LinkyApi>,
    /// Heure locale → instants (le fuseau du Mac ; un autre dans les essais).
    local: fn(NaiveDateTime) -> Vec<i64>,
    inner: Mutex<Inner>,
    /// Un appel à la fois.
    poll_lock: Mutex<()>,
}

impl Linky {
    pub fn new(dir: Option<&Path>, api: Arc<dyn LinkyApi>) -> Self {
        let saved = dir
            .and_then(|d| conso::load(&d.join(STATE_FILE)))
            .unwrap_or_default();
        Self {
            dir: dir.map(Path::to_path_buf),
            api,
            local: conso::mac_local,
            inner: Mutex::new(Inner {
                saved,
                account: None,
                enabled: false,
                health: Health::Waiting,
                generation: 0,
                last_call: None,
                daily_failures: 0,
                daily_retry_at: 0.0,
                curve_failures: 0,
                curve_retry_at: 0.0,
                backfill_tries: 0,
                backfill_retry_at: 0.0,
                backfill_skipped: 0,
                refresh_day: None,
                refresh_tries: 0,
                curve_day: None,
                curve_unavailable: false,
            }),
            poll_lock: Mutex::new(()),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn path(&self) -> Option<PathBuf> {
        self.dir.as_ref().map(|d| d.join(STATE_FILE))
    }

    /// Écrit `linky.json` ; appelé sous le verrou de l'état.
    fn save(&self, inner: &Inner) {
        let Some(path) = self.path() else { return };
        let result = if inner.saved.point.is_empty() && inner.saved.rejected.is_none() {
            conso::remove(&path).map_err(anyhow::Error::from)
        } else {
            conso::save(&path, &inner.saved)
        };
        if let Err(e) = result {
            log::warn!("linky : relevés non gardés sur disque : {e:#}");
        }
    }

    /// Prend les réglages en compte (démarrage : `fresh = false`). Un autre PRM oublie les séries ;
    /// un autre jeton (ou PRM) lève l'interdiction d'appeler.
    fn apply(&self, settings: &Settings, fresh: bool) {
        let prm = prm_of(settings.config);
        let token = settings.secret(TOKEN).map(str::to_string);
        let account = match (prm.is_empty(), token) {
            (false, Some(token)) => Some(Account {
                prm: prm.clone(),
                token,
            }),
            _ => None,
        };
        let mut inner = self.lock();
        let point = point_of(&prm);
        let mut dirty = false;
        if inner.saved.point != point {
            // Un autre compteur (ou plus de compteur) : ses séries ne valent plus.
            inner.saved = Saved::new(&point);
            dirty = true;
        }
        if let (Some(rejected), Some(a)) = (&inner.saved.rejected, &account) {
            if *rejected != a.fingerprint() {
                inner.saved.rejected = None;
                dirty = true;
            }
        }
        if fresh || inner.account != account || inner.enabled != settings.enabled {
            inner.generation += 1;
            inner.daily_failures = 0;
            inner.daily_retry_at = 0.0;
            inner.curve_failures = 0;
            inner.curve_retry_at = 0.0;
            inner.restart_backfill_tries();
            inner.last_call = None;
        }
        let rejected = account
            .as_ref()
            .is_some_and(|a| inner.saved.rejected.as_deref() == Some(a.fingerprint().as_str()));
        inner.health = if rejected {
            Health::Rejected
        } else if inner.account != account || inner.health == Health::Rejected {
            Health::Waiting
        } else {
            inner.health
        };
        inner.account = account;
        inner.enabled = settings.enabled;
        if dirty {
            self.save(&inner);
        }
    }

    /// « Délier » : séries et refus oubliés, fichier effacé.
    pub fn forget(&self) {
        let mut inner = self.lock();
        inner.saved = Saved::default();
        inner.generation += 1;
        inner.health = Health::Waiting;
        inner.refresh_day = None;
        inner.curve_day = None;
        inner.curve_unavailable = false;
        inner.restart_backfill_tries();
        self.save(&inner);
    }

    /// Le prochain appel, s'il y en a un à faire maintenant. `today` et `minute` : la date et
    /// l'heure locales du Mac (minutes après minuit). Une reprise sans tranche à demander est
    /// marquée finie ici.
    fn next_job(
        inner: &mut Inner,
        today: NaiveDate,
        minute: u32,
        now: f64,
        gap: f64,
    ) -> Option<Job> {
        inner.account.as_ref()?;
        if !inner.enabled || inner.health == Health::Rejected {
            return None;
        }
        if let Some(last) = inner.last_call {
            // Une horloge qui recule ne bloque rien.
            if now >= last && now - last < gap {
                return None;
            }
        }
        let daily_ready =
            now >= inner.daily_retry_at || now < inner.daily_retry_at - conso::RETRY_MAX_S;
        let curve_ready =
            now >= inner.curve_retry_at || now < inner.curve_retry_at - conso::RETRY_MAX_S;
        let [.., longest] = BACKFILL_RETRY_S;
        let backfill_ready = daily_ready
            && (now >= inner.backfill_retry_at || now < inner.backfill_retry_at - longest);
        let oldest = today - Days::days(conso::DAILY_KEEP_DAYS);
        let s = &mut inner.saved;
        let daily_chunk = |until: NaiveDate| -> Option<Job> {
            let from = (until - Days::days(DAILY_CHUNK_DAYS)).max(oldest);
            (from < until).then_some(Job {
                kind: Kind::Daily,
                from,
                to: until,
                purpose: Purpose::Backfill,
            })
        };
        // 1. À l'activation, quelle que soit l'heure : les six derniers mois d'abord…
        if !s.backfill_done && s.backfill_until.is_none() && backfill_ready {
            return daily_chunk(today);
        }
        // … puis la courbe des 7 derniers jours…
        if !s.curve_backfill_done && curve_ready {
            return Some(Job {
                kind: Kind::Curve,
                from: today - Days::days(CURVE_DAYS),
                to: today,
                purpose: Purpose::Backfill,
            });
        }
        // … puis le reste de l'historique, en remontant.
        if !s.backfill_done && backfill_ready {
            let until = s
                .backfill_until
                .as_deref()
                .and_then(conso::parse_date)
                .unwrap_or(today);
            match daily_chunk(until) {
                Some(job) => return Some(job),
                None => s.backfill_done = true,
            }
        }
        // 2. Le relevé du jour : dans la fenêtre seulement.
        if minute >= conso::WINDOW_END {
            return None;
        }
        let (first, second) = conso::slots(&s.point);
        let tries = if inner.refresh_day == Some(today) {
            inner.refresh_tries
        } else {
            0
        };
        let yesterday = today - Days::days(1);
        let have_yesterday = inner.saved.day(yesterday).is_some();
        if daily_ready
            && !have_yesterday
            && ((tries == 0 && minute >= first) || (tries == 1 && minute >= second))
        {
            let from = inner
                .saved
                .last_day()
                .map(|d| d + Days::days(1))
                .unwrap_or(today)
                .min(today - Days::days(REFRESH_DAYS))
                .max(today - Days::days(DAILY_CHUNK_DAYS));
            return Some(Job {
                kind: Kind::Daily,
                from,
                to: today,
                purpose: Purpose::Refresh,
            });
        }
        // La courbe, une fois la veille arrivée, une fois par jour.
        if curve_ready && have_yesterday && minute >= first && inner.curve_day != Some(today) {
            return Some(Job {
                kind: Kind::Curve,
                from: today - Days::days(CURVE_DAYS),
                to: today,
                purpose: Purpose::Refresh,
            });
        }
        None
    }

    /// Un appel s'il est temps. Bloquant. `true` : un appel est parti. Ne panique jamais.
    fn poll(&self, now: f64, local: NaiveDateTime) -> bool {
        let _one_at_a_time = match self.poll_lock.try_lock() {
            Ok(g) => g,
            Err(std::sync::TryLockError::Poisoned(p)) => p.into_inner(),
            Err(std::sync::TryLockError::WouldBlock) => return false,
        };
        let today = local.date();
        let minute = local.hour() * 60 + local.minute();
        let (job, account, generation) = {
            let mut inner = self.lock();
            let done_before = inner.saved.backfill_done;
            let job = Self::next_job(&mut inner, today, minute, now, self.api.min_gap_s());
            if inner.saved.backfill_done != done_before {
                self.save(&inner);
            }
            let (Some(job), Some(account)) = (job, inner.account.clone()) else {
                return false;
            };
            inner.last_call = Some(now);
            (job, account, inner.generation)
        };
        let result = self
            .api
            .fetch(job.kind, &account.prm, &account.token, job.from, job.to);
        self.record(generation, &account, job, result, now, today);
        true
    }

    /// Note le résultat d'un appel parti à la génération `generation` (un résultat arrivé après un
    /// changement de réglage est jeté).
    fn record(
        &self,
        generation: u64,
        account: &Account,
        job: Job,
        result: Result<Vec<u8>, FetchError>,
        now: f64,
        today: NaiveDate,
    ) {
        let mut inner = self.lock();
        if inner.generation != generation || inner.account.as_ref() != Some(account) {
            return;
        }
        let before = inner.health;
        let raw_dates = match (&result, job.kind) {
            (Ok(body), Kind::Daily) => conso::point_dates(body),
            _ => None,
        };
        let parsed = result.map(|body| match job.kind {
            Kind::Daily => conso::parse_daily(&body).map(Parsed::Daily),
            Kind::Curve => conso::parse_curve(&body, &self.local).map(Parsed::Curve),
        });
        // Un essai abouti du relevé du jour (réponse, 400, réponse illisible).
        let count_try = |inner: &mut Inner| {
            if job.purpose == Purpose::Refresh && job.kind == Kind::Daily {
                if inner.refresh_day != Some(today) {
                    inner.refresh_day = Some(today);
                    inner.refresh_tries = 0;
                }
                inner.refresh_tries = inner.refresh_tries.saturating_add(1);
            }
        };
        match (job.kind, parsed) {
            (Kind::Daily, Ok(Some(Parsed::Daily(days)))) => {
                log::info!(
                    "{}",
                    daily_summary(&job, raw_dates.as_deref(), &days, today)
                );
                inner.saved.merge_daily(&days, today);
                inner.saved.last_ok = Some(now);
                inner.health = Health::Ok;
                inner.daily_failures = 0;
                if job.purpose == Purpose::Backfill {
                    inner.restart_backfill_tries();
                    // Plus rien avant : l'historique d'Enedis s'arrête là.
                    if days.is_empty() {
                        inner.saved.backfill_done = true;
                    } else {
                        inner.saved.backfill_until = Some(job.from.format("%Y-%m-%d").to_string());
                    }
                }
                count_try(&mut inner);
            }
            (Kind::Curve, Ok(Some(Parsed::Curve(points)))) => {
                inner.saved.merge_curve(&points, now);
                inner.saved.last_ok = Some(now);
                inner.saved.curve_backfill_done = true;
                inner.curve_day = Some(today);
                inner.curve_unavailable = false;
                inner.curve_failures = 0;
                if inner.health != Health::Ok && inner.saved.daily.is_empty() {
                    inner.health = Health::Ok;
                }
            }
            (kind, Ok(_)) => {
                // Pas la forme attendue : jamais rejoué tout de suite.
                inner.health = Health::BadReply;
                match kind {
                    // Souvent une page de maintenance : la tranche a encore deux chances.
                    Kind::Daily if job.purpose == Purpose::Backfill => {
                        match BACKFILL_RETRY_S.get(inner.backfill_tries) {
                            Some(wait) => {
                                inner.backfill_tries += 1;
                                inner.backfill_retry_at = now + wait;
                            }
                            None => inner.skip_backfill_chunk(&job),
                        }
                    }
                    Kind::Daily => count_try(&mut inner),
                    Kind::Curve => {
                        inner.saved.curve_backfill_done = true;
                        inner.curve_day = Some(today);
                    }
                }
            }
            (Kind::Daily, Err(FetchError::Rejected)) => {
                inner.health = Health::Rejected;
                inner.saved.rejected = Some(account.fingerprint());
            }
            (Kind::Daily, Err(FetchError::BadRequest)) => {
                if job.purpose == Purpose::Backfill {
                    inner.skip_backfill_chunk(&job);
                } else {
                    count_try(&mut inner);
                }
            }
            (Kind::Curve, Err(FetchError::Rejected | FetchError::BadRequest)) => {
                // La courbe n'est pas activée (ou pas permise) : on n'insiste pas aujourd'hui.
                inner.saved.curve_backfill_done = true;
                inner.curve_day = Some(today);
                inner.curve_unavailable = true;
            }
            (Kind::Daily, Err(FetchError::Busy | FetchError::Unreachable)) => {
                inner.daily_failures = inner.daily_failures.saturating_add(1);
                inner.daily_retry_at = now + conso::backoff(inner.daily_failures);
                inner.health = Health::Offline;
            }
            (Kind::Curve, Err(FetchError::Busy | FetchError::Unreachable)) => {
                inner.curve_failures = inner.curve_failures.saturating_add(1);
                inner.curve_retry_at = now + conso::backoff(inner.curve_failures);
            }
        }
        self.save(&inner);
        // Une ligne au journal seulement quand l'état de santé change (jamais le PRM ni le jeton).
        if inner.health != before {
            match inner.health {
                Health::Ok => log::info!("linky : relevés reçus de Conso API"),
                Health::Offline => log::warn!(
                    "linky : Conso API ne répond pas, nouvel essai dans {} s",
                    conso::backoff(inner.daily_failures) as u64
                ),
                Health::BadReply => {
                    log::warn!("linky : réponse inattendue de Conso API, relevé sauté")
                }
                Health::Rejected => log::warn!(
                    "linky : jeton refusé par Conso API, plus aucun appel tant qu'il ne change pas"
                ),
                Health::Waiting => {}
            }
        }
    }

    fn state(inner: &Inner, enabled: bool) -> &'static str {
        if !enabled {
            "off"
        } else if inner.account.is_none() {
            "unconfigured"
        } else {
            match inner.health {
                Health::Waiting => "waiting",
                Health::Ok => "ok",
                Health::Offline => "offline",
                Health::BadReply => "unexpected",
                Health::Rejected => "rejected",
            }
        }
    }

    /// Ce que montre `GET /api/energy` (`today` : la date locale du Mac). Rien tant qu'elle est
    /// éteinte ou sans compte.
    pub fn energy_at(&self, enabled: bool, today: NaiveDate) -> Energy {
        let inner = self.lock();
        let state = Self::state(&inner, enabled);
        let shown = enabled && inner.account.is_some();
        let yesterday = today - Days::days(1);
        Energy {
            enabled,
            state,
            yesterday: shown
                .then(|| inner.saved.day(yesterday))
                .flatten()
                .map(|kwh| Day {
                    date: yesterday.format("%Y-%m-%d").to_string(),
                    kwh,
                }),
            daily: if shown {
                inner.saved.daily.clone()
            } else {
                Vec::new()
            },
            curve: if shown {
                inner.saved.curve.clone()
            } else {
                Vec::new()
            },
            last_ok: if shown { inner.saved.last_ok } else { None },
            backfilling: shown && !inner.saved.backfill_done,
            curve_unavailable: shown && inner.curve_unavailable,
        }
    }

    pub fn energy(&self, enabled: bool) -> Energy {
        self.energy_at(enabled, chrono::Local::now().date_naive())
    }
}

/// La ligne de journal d'un relevé quotidien reçu : la plage demandée, les dates reçues (avec ou
/// sans mesure), les jours gardés et si la veille y est. Ni PRM ni jeton : des dates seulement.
fn daily_summary(
    job: &Job,
    raw: Option<&[NaiveDate]>,
    days: &[(NaiveDate, f64)],
    today: NaiveDate,
) -> String {
    let ymd = |d: &NaiveDate| d.format("%Y-%m-%d").to_string();
    let span = |first: Option<&NaiveDate>, last: Option<&NaiveDate>| match (first, last) {
        (Some(a), Some(b)) => format!("du {} au {}", ymd(a), ymd(b)),
        _ => "aucun".to_string(),
    };
    let raw = raw.unwrap_or(&[]);
    let yesterday = today - Days::days(1);
    let has = days.iter().any(|(d, _)| *d == yesterday);
    format!(
        "linky : quotidien demandé du {} au {} (exclu) : {} date(s) reçue(s) {}, {} jour(s) mesuré(s) {} ; veille ({}) {}",
        ymd(&job.from),
        ymd(&job.to),
        raw.len(),
        span(raw.first(), raw.last()),
        days.len(),
        span(days.first().map(|d| &d.0), days.last().map(|d| &d.0)),
        ymd(&yesterday),
        if has {
            "présente"
        } else if raw.contains(&yesterday) {
            "reçue sans mesure"
        } else {
            "absente"
        },
    )
}

enum Parsed {
    Daily(Vec<(NaiveDate, f64)>),
    Curve(Vec<(i64, f64)>),
}

impl Extension for Linky {
    /// Visible de tous les comptes : l'état, la veille, le nombre de jours connus. Ni PRM ni jeton.
    fn status(&self, enabled: bool, _config: &Value) -> Value {
        let e = self.energy(enabled);
        json!({
            "state": e.state,
            "yesterday": e.yesterday,
            "days": e.daily.len(),
            "last_ok": e.last_ok,
            "backfilling": e.backfilling,
            "curve_unavailable": e.curve_unavailable,
        })
    }

    fn start(&self, settings: &Settings) {
        self.apply(settings, false);
    }

    fn on_change(&self, settings: &Settings, _changes: &Changes) {
        self.apply(settings, true);
    }

    fn tick(&self, now: f64, _settings: &Settings) -> bool {
        self.poll(now, chrono::Local::now().naive_local())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::sync::atomic::{AtomicUsize, Ordering};

    const PRM: &str = "12345678901234";
    const TOKEN_VALUE: &str = "aaa.SECRET-JETON.zzz";

    /// Rend, dans l'ordre, les résultats prévus ; la démonstration ensuite. Note chaque appel.
    #[derive(Default)]
    struct Fake {
        calls: Mutex<Vec<(Kind, NaiveDate, NaiveDate)>>,
        script: Mutex<Vec<Result<Vec<u8>, FetchError>>>,
        count: AtomicUsize,
    }
    impl Fake {
        fn then(&self, r: Result<Vec<u8>, FetchError>) {
            self.script.lock().unwrap().push(r);
        }
        fn calls(&self) -> Vec<(Kind, NaiveDate, NaiveDate)> {
            self.calls.lock().unwrap().clone()
        }
    }
    impl LinkyApi for Fake {
        fn fetch(
            &self,
            kind: Kind,
            prm: &str,
            token: &str,
            from: NaiveDate,
            to: NaiveDate,
        ) -> Result<Vec<u8>, FetchError> {
            assert_eq!((prm, token), (PRM, TOKEN_VALUE));
            self.count.fetch_add(1, Ordering::SeqCst);
            self.calls.lock().unwrap().push((kind, from, to));
            let mut script = self.script.lock().unwrap();
            if script.is_empty() {
                DemoLinky.fetch(kind, prm, token, from, to)
            } else {
                script.remove(0)
            }
        }
    }

    struct Setup {
        enabled: bool,
        config: Value,
        secrets: BTreeMap<String, String>,
    }
    impl Setup {
        fn on() -> Self {
            let mut secrets = BTreeMap::new();
            secrets.insert(TOKEN.to_string(), TOKEN_VALUE.to_string());
            Setup {
                enabled: true,
                config: json!({ "prm": PRM }),
                secrets,
            }
        }
        fn settings(&self) -> Settings<'_> {
            Settings::new(self.enabled, &self.config, &self.secrets)
        }
    }

    /// UTC : les essais ne dépendent pas du fuseau du Mac.
    fn utc(naive: NaiveDateTime) -> Vec<i64> {
        vec![naive.and_utc().timestamp()]
    }

    fn at(date: &str, h: u32, m: u32) -> NaiveDateTime {
        conso::parse_date(date)
            .unwrap()
            .and_hms_opt(h, m, 0)
            .unwrap()
    }
    fn day(s: &str) -> NaiveDate {
        conso::parse_date(s).unwrap()
    }
    fn secs(t: NaiveDateTime) -> f64 {
        t.and_utc().timestamp() as f64
    }

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ostal-linky-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn linky(fake: &Arc<Fake>, dir: Option<&Path>) -> Linky {
        let mut l = Linky::new(dir, fake.clone());
        l.local = utc;
        l
    }

    /// Joue les tours toutes les 30 s de `from` jusqu'à `until`, rend le nombre d'appels partis.
    fn run(l: &Linky, from: NaiveDateTime, until: NaiveDateTime) -> usize {
        let mut t = from;
        let mut n = 0;
        while t <= until {
            n += usize::from(l.poll(secs(t), t));
            t += Days::seconds(30);
        }
        n
    }

    #[test]
    fn config_is_checked_and_the_prm_is_private() {
        assert_eq!(normalize(&json!({})).unwrap(), json!({"prm": ""}));
        assert_eq!(
            normalize(&json!({"prm": "1234 5678 9012 34"})).unwrap(),
            json!({"prm": PRM})
        );
        for bad in [
            json!({"prm": "123"}),
            json!({"prm": "1234567890123A"}),
            json!({"prm": PRM, "autre": 1}),
            json!({"prm": 12345678901234u64}),
            json!("x"),
        ] {
            assert!(normalize(&bad).is_err(), "{bad}");
        }
        assert_eq!(DESCRIPTOR.private_config, &["prm"]);
        assert_eq!(DESCRIPTOR.secrets[0].key, TOKEN);
    }

    #[test]
    fn another_prm_without_the_token_erases_it() {
        let mut update = super::super::Update {
            config: Some(json!({"prm": "99999999999999"})),
            ..Default::default()
        };
        guard_prm_change(&mut update, &json!({"prm": PRM}));
        assert_eq!(update.secrets.get(TOKEN), Some(&None));
        // Même PRM (écrit avec des espaces) : le jeton reste.
        let mut same = super::super::Update {
            config: Some(json!({"prm": "12345 678901234"})),
            ..Default::default()
        };
        guard_prm_change(&mut same, &json!({"prm": PRM}));
        assert!(same.secrets.is_empty());
    }

    #[test]
    fn nothing_is_called_while_off_or_incomplete() {
        let fake = Arc::new(Fake::default());
        let l = linky(&fake, None);
        let mut s = Setup::on();
        s.enabled = false;
        l.apply(&s.settings(), true);
        assert_eq!(run(&l, at("2026-12-07", 6, 0), at("2026-12-07", 10, 0)), 0);
        let mut s = Setup::on();
        s.secrets.clear();
        l.apply(&s.settings(), true);
        assert_eq!(run(&l, at("2026-12-07", 6, 0), at("2026-12-07", 10, 0)), 0);
        let mut s = Setup::on();
        s.config = json!({"prm": ""});
        l.apply(&s.settings(), true);
        assert_eq!(run(&l, at("2026-12-07", 6, 0), at("2026-12-07", 10, 0)), 0);
        assert_eq!(fake.count.load(Ordering::SeqCst), 0);
        assert_eq!(l.energy_at(false, day("2026-12-07")).state, "off");
        assert_eq!(l.energy_at(true, day("2026-12-07")).state, "unconfigured");
    }

    #[test]
    fn activation_backfills_by_chunks_one_per_minute_at_any_hour() {
        let fake = Arc::new(Fake::default());
        let mut l = Linky::new(None, fake.clone());
        l.local = utc;
        // Le vrai écart (la démonstration n'en a pas, le faux garde celui par défaut).
        l.apply(&Setup::on().settings(), true);
        let start = at("2026-12-07", 23, 15);
        assert!(l.poll(secs(start), start), "à l'activation, même à 23 h");
        let t = start + Days::seconds(30);
        assert!(!l.poll(secs(t), t), "pas deux appels dans la minute");
        let calls = fake.calls();
        assert_eq!(
            calls[0],
            (Kind::Daily, day("2026-06-10"), day("2026-12-07")),
            "les six derniers mois, `dateFin` = aujourd'hui (exclu)"
        );
        // Puis la courbe, puis les tranches plus anciennes jusqu'à 3 ans, une par minute.
        let n = run(&l, start + Days::seconds(60), start + Days::minutes(30));
        let calls = fake.calls();
        assert_eq!(
            calls[1],
            (Kind::Curve, day("2026-11-30"), day("2026-12-07"))
        );
        assert_eq!(
            calls[2],
            (Kind::Daily, day("2025-12-12"), day("2026-06-10"))
        );
        let oldest = day("2026-12-07") - Days::days(conso::DAILY_KEEP_DAYS);
        assert_eq!(calls.last().unwrap().1, oldest, "jamais plus de 3 ans");
        let daily: Vec<_> = calls.iter().filter(|c| c.0 == Kind::Daily).collect();
        assert!(
            daily.windows(2).all(|w| w[1].2 == w[0].1),
            "des tranches jointives, en remontant"
        );
        assert_eq!(n + 1, calls.len());
        assert!(n <= 30, "au plus un appel par minute");
        let e = l.energy_at(true, day("2026-12-07"));
        assert!(!e.backfilling);
        assert_eq!(e.state, "ok");
        assert!(e.daily.len() > 1000 && e.daily.len() <= conso::DAILY_MAX);
        assert_eq!(e.yesterday.as_ref().unwrap().date, "2026-12-06");
        assert!(!e.curve.is_empty());
        // Rien de plus ce soir, ni demain matin : la veille est là… jusqu'au lendemain.
        let calls_before = fake.count.load(Ordering::SeqCst);
        assert_eq!(
            run(&l, at("2026-12-07", 23, 50), at("2026-12-08", 5, 59)),
            0
        );
        assert_eq!(fake.count.load(Ordering::SeqCst), calls_before);
    }

    /// Un compteur dont l'historique est déjà repris (évite les appels de reprise).
    fn caught_up(fake: &Arc<Fake>, dir: Option<&Path>, today: &str) -> Linky {
        let l = linky(fake, dir);
        l.apply(&Setup::on().settings(), true);
        {
            let mut inner = l.lock();
            inner.saved.backfill_done = true;
            inner.saved.curve_backfill_done = true;
            let t = day(today);
            let days: Vec<_> = (2..30).map(|k| (t - Days::days(k), 10.0)).collect();
            inner.saved.merge_daily(&days, t);
        }
        l
    }

    #[test]
    fn the_daily_reading_happens_once_at_the_meter_slot_then_the_curve() {
        let fake = Arc::new(Fake::default());
        let l = caught_up(&fake, None, "2026-12-07");
        let (first, _) = conso::slots(&point_of(PRM));
        let slot = at("2026-12-07", first / 60, first % 60);
        // Rien avant l'heure du compteur.
        assert_eq!(run(&l, at("2026-12-07", 0, 0), slot - Days::seconds(30)), 0);
        assert!(l.poll(secs(slot), slot));
        assert_eq!(
            fake.calls()[0],
            (Kind::Daily, day("2026-11-30"), day("2026-12-07")),
            "la dernière semaine, jusqu'à aujourd'hui exclu"
        );
        let n = run(&l, slot + Days::seconds(30), at("2026-12-07", 23, 59));
        assert_eq!(n, 1, "la courbe, puis plus rien de la journée");
        assert_eq!(fake.calls()[1].0, Kind::Curve);
        assert_eq!(
            l.energy_at(true, day("2026-12-07")).yesterday.unwrap().kwh,
            demo_wh(day("2026-12-06")) / 1000.0
        );
    }

    #[test]
    fn a_second_try_only_when_yesterday_is_missing_and_never_after_ten() {
        let fake = Arc::new(Fake::default());
        let l = caught_up(&fake, None, "2026-12-07");
        // Enedis n'a pas encore la veille : réponse vide.
        fake.then(Ok(br#"{"grandeur":[{"unite":"Wh","points":[]}]}"#.to_vec()));
        fake.then(Ok(br#"{"grandeur":[{"unite":"Wh","points":[]}]}"#.to_vec()));
        let n = run(&l, at("2026-12-07", 6, 0), at("2026-12-07", 23, 59));
        assert_eq!(
            n, 2,
            "un essai à l'heure du compteur, un second entre 9 h 30 et 10 h"
        );
        let calls = fake.calls();
        assert!(
            calls.iter().all(|c| c.0 == Kind::Daily),
            "pas de courbe sans la veille"
        );
        assert_eq!(l.energy_at(true, day("2026-12-07")).yesterday, None);
        // Le lendemain, la fenêtre glissante reprend les jours manquants.
        let n = run(&l, at("2026-12-08", 6, 0), at("2026-12-08", 10, 30));
        assert!(n >= 1);
        let e = l.energy_at(true, day("2026-12-08"));
        assert!(e.daily.iter().any(|(d, _)| d == "2026-12-06"));
        assert!(e.yesterday.is_some());
    }

    #[test]
    fn busy_retries_back_off_and_stop_at_the_end_of_the_window() {
        let fake = Arc::new(Fake::default());
        let l = caught_up(&fake, None, "2026-12-07");
        for _ in 0..40 {
            fake.then(Err(FetchError::Busy));
        }
        let n = run(&l, at("2026-12-07", 6, 0), at("2026-12-07", 23, 59));
        let calls = fake.calls();
        // 1, 2, 4, 8, 15, 15… minutes entre deux essais, jamais après 10 h.
        assert!((4..=20).contains(&n), "{n}");
        assert_eq!(l.energy_at(true, day("2026-12-07")).state, "offline");
        assert_eq!(calls.len(), n);
        let _ = calls;
        // Hors de la fenêtre, plus rien, même si l'erreur continue.
        let before = fake.count.load(Ordering::SeqCst);
        assert_eq!(run(&l, at("2026-12-07", 10, 0), at("2026-12-07", 23, 0)), 0);
        assert_eq!(fake.count.load(Ordering::SeqCst), before);
    }

    #[test]
    fn a_refused_token_stops_every_call_until_it_changes_even_after_a_restart() {
        let dir = temp("rejected");
        let fake = Arc::new(Fake::default());
        let l = linky(&fake, Some(&dir));
        l.apply(&Setup::on().settings(), true);
        fake.then(Err(FetchError::Rejected));
        assert!(l.poll(secs(at("2026-12-07", 8, 0)), at("2026-12-07", 8, 0)));
        assert_eq!(l.energy_at(true, day("2026-12-07")).state, "rejected");
        assert_eq!(run(&l, at("2026-12-07", 8, 1), at("2026-12-08", 10, 0)), 0);
        // Au redémarrage, le même couple n'est pas réessayé ; le fichier n'a ni PRM ni jeton.
        let file = std::fs::read_to_string(dir.join(STATE_FILE)).unwrap();
        assert!(
            !file.contains(PRM) && !file.contains("SECRET-JETON"),
            "{file}"
        );
        let again = linky(&fake, Some(&dir));
        again.apply(&Setup::on().settings(), false);
        assert_eq!(again.energy_at(true, day("2026-12-08")).state, "rejected");
        assert_eq!(
            run(&again, at("2026-12-08", 6, 0), at("2026-12-08", 10, 0)),
            0
        );
        // Un nouveau jeton : on réessaie.
        let mut s = Setup::on();
        s.secrets.insert(TOKEN.into(), "nouveau".into());
        again.apply(&s.settings(), true);
        assert_eq!(again.energy_at(true, day("2026-12-08")).state, "waiting");
        assert!(again.lock().saved.rejected.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_refused_curve_never_blocks_the_daily_reading() {
        let fake = Arc::new(Fake::default());
        let l = linky(&fake, None);
        l.apply(&Setup::on().settings(), true);
        let t = at("2026-12-07", 12, 0);
        // Les six derniers mois arrivent ; la courbe est refusée (403 : non activée chez Enedis).
        assert!(l.poll(secs(t), t));
        fake.then(Err(FetchError::Rejected));
        let t = t + Days::seconds(60);
        assert!(l.poll(secs(t), t));
        let e = l.energy_at(true, day("2026-12-07"));
        assert_eq!(e.state, "ok");
        assert!(e.curve_unavailable && e.curve.is_empty());
        // La reprise continue.
        let t = t + Days::seconds(60);
        assert!(l.poll(secs(t), t));
        assert_eq!(fake.calls()[2].0, Kind::Daily);
    }

    #[test]
    fn two_bad_requests_in_a_row_during_backfill_end_it_without_replay() {
        let fake = Arc::new(Fake::default());
        let l = linky(&fake, None);
        l.apply(&Setup::on().settings(), true);
        let t = at("2026-12-07", 12, 0);
        fake.then(Ok(DemoLinky
            .fetch(Kind::Daily, PRM, "", day("2026-06-10"), day("2026-12-07"))
            .unwrap()));
        fake.then(Ok(DemoLinky
            .fetch(Kind::Curve, PRM, "", day("2026-11-30"), day("2026-12-07"))
            .unwrap()));
        fake.then(Err(FetchError::BadRequest)); // « antérieure à la mise en service du compteur »
        fake.then(Err(FetchError::BadRequest));
        assert_eq!(run(&l, t, t + Days::minutes(20)), 4);
        let calls = fake.calls();
        assert_eq!(calls[3].2, calls[2].1, "la tranche d'avant, pas la même");
        assert!(!l.energy_at(true, day("2026-12-07")).backfilling);
        // Une réponse vide (rien avant) finit aussi la reprise.
        let fake = Arc::new(Fake::default());
        let l = linky(&fake, None);
        l.apply(&Setup::on().settings(), true);
        fake.then(Ok(br#"{"grandeur":[{"unite":"Wh","points":[]}]}"#.to_vec()));
        assert!(l.poll(secs(t), t));
        assert!(!l.energy_at(true, day("2026-12-07")).backfilling);
    }

    #[test]
    fn an_unreadable_reply_during_backfill_is_said_then_asked_again_later() {
        let fake = Arc::new(Fake::default());
        let l = linky(&fake, None);
        l.apply(&Setup::on().settings(), true);
        fake.then(Ok(b"<html>maintenance</html>".to_vec()));
        let t = at("2026-12-07", 12, 0);
        assert!(l.poll(secs(t), t));
        let e = l.energy_at(true, day("2026-12-07"));
        assert_eq!(e.state, "unexpected");
        assert!(e.backfilling, "la reprise n'est pas finie");
        let daily = || -> Vec<_> {
            let mut calls = fake.calls();
            calls.retain(|c| c.0 == Kind::Daily);
            calls
        };
        // Pas en boucle : rien d'autre que la courbe pendant une heure…
        run(&l, t + Days::minutes(1), t + Days::minutes(59));
        assert_eq!(daily().len(), 1);
        // … puis la même tranche, et tout l'historique suit.
        run(&l, t + Days::minutes(60), t + Days::minutes(90));
        let calls = daily();
        assert_eq!(calls[1], calls[0]);
        assert!(!l.energy_at(true, day("2026-12-07")).backfilling);
        let oldest = day("2026-12-07") - Days::days(conso::DAILY_KEEP_DAYS);
        assert_eq!(calls.last().unwrap().1, oldest);
    }

    #[test]
    fn replies_that_stay_unreadable_cost_six_calls_then_the_backfill_stops() {
        let fake = Arc::new(Fake::default());
        let l = linky(&fake, None);
        l.apply(&Setup::on().settings(), true);
        // La courbe est à part : seulement le quotidien ici.
        l.lock().saved.curve_backfill_done = true;
        for _ in 0..30 {
            fake.then(Ok(b"<html>maintenance</html>".to_vec()));
        }
        // De midi à minuit seulement, trois jours de suite : hors de la fenêtre du relevé du jour.
        for date in ["2026-12-07", "2026-12-08", "2026-12-09", "2026-12-10"] {
            run(&l, at(date, 12, 0), at(date, 23, 59));
        }
        let calls = fake.calls();
        assert_eq!(calls.len(), 6, "{calls:?}");
        assert!(l.lock().saved.backfill_done);
    }

    #[test]
    fn series_survive_a_restart_and_another_prm_forgets_them() {
        let dir = temp("restart");
        let fake = Arc::new(Fake::default());
        let l = linky(&fake, Some(&dir));
        l.apply(&Setup::on().settings(), true);
        let t = at("2026-12-07", 12, 0);
        assert!(l.poll(secs(t), t));
        let before = l.energy_at(true, day("2026-12-07"));
        assert!(!before.daily.is_empty());
        let again = linky(&fake, Some(&dir));
        again.apply(&Setup::on().settings(), false);
        assert_eq!(again.energy_at(true, day("2026-12-07")).daily, before.daily);
        // Éteinte : rien de montré, mais rien d'effacé.
        let mut off = Setup::on();
        off.enabled = false;
        again.apply(&off.settings(), true);
        assert!(again.energy_at(false, day("2026-12-07")).daily.is_empty());
        assert!(dir.join(STATE_FILE).exists());
        again.apply(&Setup::on().settings(), true);
        assert_eq!(again.energy_at(true, day("2026-12-07")).daily, before.daily);
        // Un autre PRM : les séries de l'ancien compteur sont oubliées.
        let mut other = Setup::on();
        other.config = json!({"prm": "99999999999999"});
        again.apply(&other.settings(), true);
        assert!(again.energy_at(true, day("2026-12-07")).daily.is_empty());
        // « Délier » efface le fichier.
        again.forget();
        let mut none = Setup::on();
        none.config = json!({"prm": ""});
        none.secrets.clear();
        none.enabled = false;
        again.apply(&none.settings(), true);
        assert!(!dir.join(STATE_FILE).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_result_in_flight_is_dropped_when_the_settings_change() {
        let fake = Arc::new(Fake::default());
        let l = linky(&fake, None);
        l.apply(&Setup::on().settings(), true);
        let generation = l.lock().generation;
        let account = l.lock().account.clone().unwrap();
        let mut off = Setup::on();
        off.enabled = false;
        l.apply(&off.settings(), true);
        let job = Job {
            kind: Kind::Daily,
            from: day("2026-12-01"),
            to: day("2026-12-07"),
            purpose: Purpose::Backfill,
        };
        let body = DemoLinky.fetch(Kind::Daily, PRM, "", job.from, job.to);
        l.record(generation, &account, job, body, 1.0, day("2026-12-07"));
        assert!(l.lock().saved.daily.is_empty());
    }

    #[test]
    fn neither_debug_nor_status_shows_the_prm_or_the_token() {
        let fake = Arc::new(Fake::default());
        let l = linky(&fake, None);
        l.apply(&Setup::on().settings(), true);
        let t = at("2026-12-07", 12, 0);
        assert!(l.poll(secs(t), t));
        let debug = format!("{:?}", l.lock());
        let status = l.status(true, &json!({"prm": PRM})).to_string();
        let energy = serde_json::to_string(&l.energy(true)).unwrap();
        for text in [debug, status, energy] {
            assert!(
                !text.contains(PRM) && !text.contains("SECRET-JETON"),
                "{text}"
            );
        }
    }

    #[test]
    fn the_demo_is_plausible_and_parses() {
        let body = DemoLinky
            .fetch(Kind::Daily, PRM, "", day("2026-01-01"), day("2026-12-31"))
            .unwrap();
        let days = conso::parse_daily(&body).unwrap();
        assert_eq!(days.len(), 364);
        assert!(
            days.iter().all(|(_, k)| (2.0..=20.0).contains(k)),
            "{days:?}"
        );
        let body = DemoLinky
            .fetch(Kind::Curve, PRM, "", day("2026-12-01"), day("2026-12-02"))
            .unwrap();
        let curve = conso::parse_curve(&body, &utc).unwrap();
        assert_eq!(curve.len(), 48);
        assert_eq!(curve[0].0, at("2026-12-01", 0, 0).and_utc().timestamp());
        assert!(curve.iter().all(|(_, kw)| (0.1..=3.0).contains(kw)));
    }

    #[test]
    fn statuses_map_to_the_right_errors() {
        assert_eq!(status_error(200), None);
        assert_eq!(status_error(401), Some(FetchError::Rejected));
        assert_eq!(status_error(403), Some(FetchError::Rejected));
        assert_eq!(status_error(400), Some(FetchError::BadRequest));
        assert_eq!(status_error(429), Some(FetchError::Busy));
        assert_eq!(status_error(503), Some(FetchError::Busy));
        assert_eq!(status_error(302), Some(FetchError::Unreachable));
        // Un PRM mal formé ne part jamais.
        assert_eq!(
            CurlLinky.fetch(
                Kind::Daily,
                "123",
                "t",
                day("2026-12-01"),
                day("2026-12-02")
            ),
            Err(FetchError::BadRequest)
        );
    }

    /// Conso API : `dateFin` exclue et `d` = le jour mesuré (doc de conso.boris.sh, fichiers d'essai
    /// de bokub/linky). Activée à 16 h 52 le 08/12, la première tranche finit donc le 08/12 (exclu)
    /// et la veille, le 07/12, est gardée si elle est dans la réponse.
    #[test]
    fn the_first_chunk_ends_today_excluded_and_keeps_yesterday() {
        let fake = Arc::new(Fake::default());
        let l = linky(&fake, None);
        let mut s = Setup::on();
        s.enabled = true;
        l.apply(&s.settings(), true);
        let t = at("2026-12-08", 16, 52);
        assert!(l.poll(secs(t), t));
        let first = fake.calls()[0];
        assert_eq!(first.0, Kind::Daily);
        assert_eq!((first.1, first.2), (day("2026-06-11"), day("2026-12-08")));
        let e = l.energy_at(true, day("2026-12-08"));
        assert_eq!(e.yesterday.unwrap().date, "2026-12-07");
    }

    #[test]
    fn the_daily_summary_gives_dates_only() {
        let job = Job {
            kind: Kind::Daily,
            from: day("2026-06-11"),
            to: day("2026-12-08"),
            purpose: Purpose::Backfill,
        };
        let raw = [day("2026-06-11"), day("2026-12-06"), day("2026-12-07")];
        let days = [(day("2026-06-11"), 9.0), (day("2026-12-06"), 10.0)];
        let line = daily_summary(&job, Some(&raw), &days, day("2026-12-08"));
        assert_eq!(
            line,
            "linky : quotidien demandé du 2026-06-11 au 2026-12-08 (exclu) : 3 date(s) reçue(s) du 2026-06-11 au 2026-12-07, 2 jour(s) mesuré(s) du 2026-06-11 au 2026-12-06 ; veille (2026-12-07) reçue sans mesure"
        );
        assert!(!line.contains(PRM) && !line.contains(TOKEN_VALUE));
        let none = daily_summary(&job, None, &[], day("2026-12-08"));
        assert!(
            none.contains("0 date(s) reçue(s) aucun") && none.ends_with("absente"),
            "{none}"
        );
        let full = daily_summary(
            &job,
            Some(&raw),
            &[(day("2026-12-07"), 1.0)],
            day("2026-12-08"),
        );
        assert!(full.ends_with("présente"), "{full}");
    }
}
