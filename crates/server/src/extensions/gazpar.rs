//! Extension « Gaz (GRDF) » : la consommation de gaz par jour (kWh et m³), relevée par le
//! compteur Gazpar et lue dans l'espace client **monespace.grdf.fr**, comme le fait la bibliothèque
//! libre pygazpar. GRDF n'ouvre son API (ADICT) qu'aux entreprises : un particulier n'a que son
//! compte. C'est **fragile** : GRDF peut changer sa page de connexion à tout moment.
//!
//! - **Désactivée par défaut** ; tant qu'elle l'est, ou sans identifiant ni mot de passe, aucun
//!   appel ne part. L'identifiant (`config.login`, privé), le PCE facultatif (`config.pce`, privé)
//!   et le mot de passe (un secret) se règlent **seulement** dans Ostal Server, sur le Mac. Ni
//!   l'un ni l'autre ne va au journal, dans l'API ou dans `gazpar.json` (des empreintes seulement).
//! - **Connexion** (une par relevé, jamais plus de [`MAX_LOGINS_PER_DAY`] par jour) : la page
//!   d'accueil de monespace.grdf.fr renvoie vers la page de connexion Okta de connexion.grdf.fr, qui
//!   porte un `stateToken` (lu sous toutes ses formes plausibles, sinon un `stateHandle` : voir
//!   [`login_token`]) ; `POST /idp/idx/identify` (l'identifiant), puis
//!   `POST /idp/idx/challenge/answer` (le mot de passe) rendent `success.href`, suivi jusqu'à
//!   monespace.grdf.fr qui pose le cookie de session. Les redirections sont suivies à la main
//!   (au plus [`MAX_REDIRECTS`], https et `*.grdf.fr` seulement) avec un petit bocal à cookies en
//!   mémoire ; cookies, mot de passe et adresses passent à `curl` par son entrée standard.
//! - **Relevés** : `GET /api/e-conso/pce/consommation/informatives` (données « informatives »,
//!   journalières, 24 à 48 h de retard, 3 ans au plus). À l'activation, la reprise de l'historique
//!   par tranches de 365 jours, toutes dans la même session ; puis un relevé par jour à une heure
//!   fixe propre au compte entre 6 h 10 et 7 h 50 (rien après 10 h), seulement s'il manque la veille.
//! - **Erreurs** : identifiants refusés ⇒ plus aucun appel tant que l'identifiant ou le mot de
//!   passe ne change pas, même après un redémarrage ; CAPTCHA ou vérification supplémentaire (code
//!   par e-mail…) ⇒ pareil ; PCE inconnu du compte ⇒ pareil tant que le PCE ne change pas ; 429, 5xx,
//!   page HTML de l'API au lieu des données ou pas de réponse ⇒ nouvel essai après 10 puis 20
//!   minutes, dans la limite de 3 connexions par jour ; réponse d'une forme inattendue, connexion qui
//!   ne finit pas sur l'espace client ou API renvoyée vers la page de connexion (le parcours de GRDF
//!   a changé) ⇒ plus rien ce jour-là.
//!   Aucune boucle de réessais.
//! - Les séries restent quand on l'éteint (masquées) ; « Délier » ou un autre compte les efface.
//!
//! L'analyse des réponses (page de connexion, étapes Okta, liste des PCE, relevés) est faite par
//! des fonctions pures, essayées sur des exemples inventés dans la forme des fichiers d'essai
//! publics de pygazpar (`fixtures/gazpar-*`). Ce qui reste à vérifier avec un vrai compte est dans
//! `docs/energie.md`.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use chrono::{Duration as Days, NaiveDate, NaiveDateTime, Timelike};
use serde::Serialize;
use serde_json::{json, Value};

use super::conso::{self, Saved};
use super::{Changes, Descriptor, Extension, SecretField, Settings};

pub const ID: &str = "gazpar";
pub const STATE_FILE: &str = "gazpar.json";
pub const PASSWORD: &str = "password";
const START_URL: &str = "https://monespace.grdf.fr/";
const ANSWER_URL: &str = "https://connexion.grdf.fr/idp/idx/challenge/answer";
const IDENTIFY_URL: &str = "https://connexion.grdf.fr/idp/idx/identify";
const API: &str = "https://monespace.grdf.fr/api/e-conso/pce";
const API_ROOT: &str = "https://monespace.grdf.fr/api/";
/// Là où la connexion doit finir : l'espace client (et non la page de connexion).
const HOME_HOST: &str = "monespace.grdf.fr";
/// L'en-tête d'un navigateur, comme pygazpar : la page de connexion de GRDF est faite pour eux.
const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64)";
const OKTA_ACCEPT: &str = "Accept: application/json; okta-version=1.0.0";
/// Au moins une minute entre deux relevés.
pub const MIN_GAP_S: f64 = 60.0;
/// Jamais plus de connexions que cela par jour (relevé, reprise et nouveaux essais compris).
pub const MAX_LOGINS_PER_DAY: u8 = 3;
/// Les redirections suivies au plus, par appel.
pub const MAX_REDIRECTS: usize = 10;
/// L'historique que GRDF donne (3 ans : 1 095 jours, d'après pygazpar).
const HISTORY_DAYS: i64 = 1095;
/// Une tranche de reprise (jours).
const CHUNK_DAYS: i64 = 365;
/// Le relevé du jour redemande la dernière semaine (corrections, retard de 24 à 48 h).
const REFRESH_DAYS: i64 = 7;
/// Recul après une erreur passagère : 10, puis 20 minutes (60 au plus).
const RETRY_MIN_S: f64 = 600.0;
const RETRY_MAX_S: f64 = 3600.0;
const TIMEOUT: Duration = Duration::from_secs(20);
const MAX_BYTES: usize = 4 * 1024 * 1024;
/// La plus longue valeur de jeton acceptée : le `stateToken` de GRDF fait près de 4 700
/// caractères (essai du 9/12/2026, l'ancienne limite de 4 096 le refusait) ; large marge.
const MAX_TOKEN: usize = 32 * 1024;
/// La même, avant dé-échappement (`\x2D` prend quatre caractères pour un).
const MAX_TOKEN_RAW: usize = 4 * MAX_TOKEN;

pub static DESCRIPTOR: Descriptor = Descriptor {
    id: ID,
    name: "Gaz (GRDF)",
    description: "Votre consommation de gaz jour par jour (kWh et m³), relevée par le compteur \
Gazpar : page Consommation et rangée « Hier » dans l'app web.",
    disclosure:
        "Une fois activée, Ostal se connecte à votre espace client GRDF (monespace.grdf.fr, \
connexion par connexion.grdf.fr) avec votre identifiant et votre mot de passe, une fois par jour \
entre 6 h et 10 h, et à l'activation pour reprendre l'historique (3 ans). Rien d'autre ne part. \
GRDF peut changer sa page de connexion ou demander un CAPTCHA : Ostal s'arrête alors et vous le \
dit. Désactivée, plus aucun appel.",
    secrets: &[SecretField {
        key: PASSWORD,
        label: "Mot de passe GRDF",
        help:
            "Celui de votre espace client monespace.grdf.fr. Il reste sur ce Mac et n'est jamais \
réaffiché.",
    }],
    private_config: &["login", "pce"],
    normalize,
};

/// Valide la configuration `{"login": "", "pce": "" | "<14 chiffres>" | "GI<6 chiffres>"}` (les
/// espaces du PCE sont retirés) ; rien d'autre n'est gardé.
fn normalize(value: &Value) -> Result<Value, &'static str> {
    const BAD: &str = "Réglages du gaz invalides.";
    let obj = value.as_object().ok_or(BAD)?;
    if obj.keys().any(|k| k != "login" && k != "pce") {
        return Err(BAD);
    }
    let text = |key: &str| -> Result<String, &'static str> {
        match obj.get(key) {
            None | Some(Value::Null) => Ok(String::new()),
            Some(v) => Ok(v.as_str().ok_or(BAD)?.to_string()),
        }
    };
    let login = text("login")?.trim().to_string();
    if login.chars().count() > 254 || login.chars().any(char::is_control) {
        return Err("Identifiant GRDF invalide.");
    }
    let pce: String = text("pce")?
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .to_ascii_uppercase();
    if !pce.is_empty() && !pce_ok(&pce) {
        return Err("Numéro de PCE invalide : 14 chiffres (ou GI suivi de 6 chiffres).");
    }
    Ok(json!({ "login": login, "pce": pce }))
}

/// Un PCE : 14 chiffres (compteurs Gazpar) ou `GI` et 6 chiffres (anciens compteurs).
pub fn pce_ok(pce: &str) -> bool {
    let digits = |s: &str, n: usize| s.len() == n && s.chars().all(|c| c.is_ascii_digit());
    digits(pce, 14) || pce.strip_prefix("GI").is_some_and(|rest| digits(rest, 6))
}

fn config_of(config: &Value) -> (String, String) {
    let c = normalize(config).unwrap_or_else(|_| json!({"login": "", "pce": ""}));
    let get = |k: &str| c[k].as_str().unwrap_or("").to_string();
    (get("login"), get("pce"))
}

/// Changer d'identifiant **sans redonner le mot de passe** efface le mot de passe : il ne part
/// jamais pour un autre compte. Appelée par `Extensions::update` avant l'écriture.
pub fn guard_login_change(update: &mut super::Update, current: &Value) {
    let Some(new) = update.config.as_ref().and_then(|c| normalize(c).ok()) else {
        return; // refusée plus loin
    };
    if config_of(&new).0 != config_of(current).0 && !update.secrets.contains_key(PASSWORD) {
        update.secrets.insert(PASSWORD.to_string(), None);
    }
}

// ---- l'appel ---------------------------------------------------------------------------------

/// Pourquoi une connexion ou un relevé n'a rien donné.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FetchError {
    /// Identifiant ou mot de passe refusés par GRDF.
    Rejected,
    /// Un CAPTCHA, ou une vérification que Ostal ne sait pas faire (code par e-mail ou SMS…).
    Verification,
    /// Le PCE n'est pas dans ce compte, ou le compte en a plusieurs et aucun n'est choisi.
    UnknownPce,
    /// La demande elle-même (dates) : jamais rejouée.
    BadRequest,
    /// 429, 5xx, ou une page HTML au lieu des données : plus tard.
    Busy,
    /// Pas de réponse (hors ligne, délai, curl absent).
    Unreachable,
    /// Une réponse d'une forme inattendue (GRDF a changé sa page ?) : pas aujourd'hui. Le motif
    /// est un texte fixe, sans aucune donnée de la réponse (il va au journal).
    Unexpected(&'static str),
}

/// Des motifs d'[`FetchError::Unexpected`] (ceux que les essais vérifient).
pub const NOT_JSON: &str = "réponse non JSON";
pub const BAD_STATUS: &str = "statut HTTP inattendu";
pub const OUTSIDE_GRDF: &str = "adresse hors de *.grdf.fr (https)";

// ---- le diagnostic ---------------------------------------------------------------------------

/// L'étape de la session chez GRDF où une réponse inattendue est arrivée.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// La page d'accueil de monespace.grdf.fr et sa redirection vers Okta.
    Home,
    /// Le jeton de la page de connexion (`stateToken`, sinon `stateHandle`).
    StateToken,
    /// `POST /idp/idx/identify`.
    Identify,
    /// `POST /idp/idx/challenge/answer`.
    Answer,
    /// `success.href` et ses redirections.
    Redirects,
    /// La fin de la connexion : l'espace client et son cookie de session.
    SessionCookie,
    /// La liste des PCE du compte.
    PceList,
    /// Les relevés informatifs.
    Readings,
}

impl Step {
    pub fn label(self) -> &'static str {
        match self {
            Step::Home => "page d'accueil et redirection Okta",
            Step::StateToken => "stateToken",
            Step::Identify => "identify",
            Step::Answer => "challenge/answer",
            Step::Redirects => "success.href et redirections",
            Step::SessionCookie => "cookie de session",
            Step::PceList => "liste des PCE",
            Step::Readings => "relevés",
        }
    }
}

/// Ce qu'on garde d'une réponse pour le diagnostic : **jamais** le corps, une adresse entière, un
/// cookie, un jeton, l'identifiant, le mot de passe ni le PCE ; seulement le statut, l'hôte, le
/// type, la forme du JSON (noms de clés filtrés) et les codes d'Okta.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Seen {
    pub status: Option<u16>,
    pub host: Option<String>,
    pub content_type: Option<String>,
    /// `objet {clés}`, `tableau (n)`, `non JSON`, `vide`…
    pub shape: Option<String>,
    /// `remediation.value[].name` et `messages.value[].i18n.key`.
    pub codes: Vec<String>,
    /// L'hôte où l'on était envoyé (redirection, `success.href`), s'il y en a un.
    pub next_host: Option<String>,
    /// Pour la page de connexion sans jeton lisible : ce qu'elle porte, en mots fixes (voir
    /// [`page_clues`]) ; jamais une valeur, un caractère ni une longueur de jeton.
    pub page: Option<String>,
}

/// La ligne de diagnostic d'une réponse inattendue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub step: Step,
    pub why: &'static str,
    pub seen: Seen,
    /// Les redirections suivies avant la réponse.
    pub hops: usize,
    /// Le nombre de cookies que monespace.grdf.fr recevrait (jamais leurs noms ni leurs valeurs).
    pub home_cookies: Option<usize>,
}

impl Diagnostic {
    pub fn line(&self) -> String {
        let s = &self.seen;
        let mut parts = vec![format!(
            "gazpar : diagnostic, étape « {} » : {}",
            self.step.label(),
            self.why
        )];
        if let Some(status) = s.status {
            parts.push(format!("HTTP {status}"));
        }
        if let Some(host) = &s.host {
            parts.push(format!("hôte {host}"));
        }
        if let Some(ct) = &s.content_type {
            parts.push(format!("type {ct}"));
        }
        if let Some(shape) = &s.shape {
            parts.push(shape.clone());
        }
        if !s.codes.is_empty() {
            parts.push(format!("codes Okta [{}]", s.codes.join(", ")));
        }
        if let Some(next) = &s.next_host {
            parts.push(format!("vers l'hôte {next}"));
        }
        if let Some(page) = &s.page {
            parts.push(format!("page : {page}"));
        }
        if self.hops > 0 {
            parts.push(format!("après {} redirection(s)", self.hops));
        }
        if let Some(n) = self.home_cookies {
            parts.push(format!("{n} cookie(s) de GRDF pour {HOME_HOST}"));
        }
        parts.join(" ; ")
    }
}

/// L'hôte d'une adresse http ou https, pour le journal (port retiré) ; `?` si l'adresse ne se
/// lit pas proprement. Jamais le chemin, la requête ni un identifiant.
pub fn log_host(url: &str) -> String {
    let rest = url
        .trim()
        .strip_prefix("https://")
        .or_else(|| url.trim().strip_prefix("http://"));
    let Some(rest) = rest else {
        return "?".into();
    };
    let end = rest.find(['/', '?', '#', '\\']).unwrap_or(rest.len());
    let host = &rest[..end];
    if host.contains('@') {
        return "?".into();
    }
    let host = host.split(':').next().unwrap_or("");
    let fine = !host.is_empty()
        && host.len() <= 253
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-');
    if fine {
        host.to_ascii_lowercase()
    } else {
        "?".into()
    }
}

/// Le type d'une réponse sans ses paramètres (`application/json`), ou `?`.
fn log_media_type(ct: &str) -> String {
    let media = ct
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let fine = !media.is_empty()
        && media.len() <= 64
        && media
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "./+-".contains(c));
    if fine {
        media
    } else {
        "?".into()
    }
}

/// Un nom (clé JSON, code d'Okta) qu'on peut écrire au journal : court, de lettres, chiffres et
/// `_ - . $`, commençant par une lettre, `_` ou `$` ; jamais un PCE, ni une suite de plus de 7
/// chiffres (les codes d'Okta comme `E0000004` en ont 7).
fn log_name(name: &str) -> Option<&str> {
    let fine = !name.is_empty()
        && name.len() <= 48
        && name
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_' || c == '$')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_-.$".contains(c))
        && !pce_ok(&name.to_ascii_uppercase())
        && name
            .split(|c: char| !c.is_ascii_digit())
            .all(|run| run.len() <= 7);
    fine.then_some(name)
}

/// Des noms pour le journal : au plus 12, ceux qu'on ne peut pas écrire remplacés par `<masqué>`.
fn log_names<'a>(names: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let (mut total, mut dropped) = (0, false);
    for name in names {
        total += 1;
        let shown = log_name(name).unwrap_or("<masqué>").to_string();
        if shown == "<masqué>" && out.contains(&shown) {
            continue;
        }
        if out.len() < 12 {
            out.push(shown);
        } else {
            dropped = true;
        }
    }
    if dropped {
        out.push(format!("… ({total} en tout)"));
    }
    out
}

/// La forme d'un corps et les codes d'Okta qu'il porte ; l'hôte de `success.href` s'il y en a.
pub fn summarize(body: &[u8]) -> (String, Vec<String>, Option<String>) {
    if body.iter().all(u8::is_ascii_whitespace) {
        return ("corps vide".into(), Vec::new(), None);
    }
    let Ok(value) = serde_json::from_slice::<Value>(body) else {
        let first = body.iter().find(|b| !b.is_ascii_whitespace());
        let what = if first == Some(&b'<') {
            "corps non JSON (HTML ?)"
        } else {
            "corps non JSON"
        };
        return (what.into(), Vec::new(), None);
    };
    let shape = match &value {
        Value::Object(map) => format!(
            "JSON {{{}}}",
            log_names(map.keys().map(String::as_str)).join(", ")
        ),
        Value::Array(list) => format!("JSON tableau ({})", list.len()),
        Value::Null => "JSON null".into(),
        _ => "JSON scalaire".into(),
    };
    let names = remediations(&value)
        .into_iter()
        .filter_map(|r| r["name"].as_str())
        .collect::<Vec<_>>();
    let keys = value["messages"]["value"]
        .as_array()
        .map(|l| {
            l.iter()
                .filter_map(|m| m["i18n"]["key"].as_str())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let codes = if names.is_empty() && keys.is_empty() {
        Vec::new()
    } else {
        log_names(names.into_iter().chain(keys))
    };
    let next = value["success"]["href"].as_str().map(log_host);
    (shape, codes, next)
}

/// Ce qu'on garde d'une réponse (`url` : l'adresse appelée).
pub(crate) fn seen(url: &str, reply: &crate::curl::Reply) -> Seen {
    let (shape, codes, mut next_host) = summarize(&reply.body);
    if matches!(reply.status, 301 | 302 | 303 | 307 | 308) {
        next_host = reply.location.as_deref().map(|l| match resolve(url, l) {
            Some(u) => log_host(&u),
            None => "?".into(),
        });
    }
    Seen {
        status: Some(reply.status),
        host: Some(log_host(url)),
        content_type: reply.content_type.as_deref().map(log_media_type),
        shape: Some(shape),
        codes,
        next_host,
        page: None,
    }
}

/// Le résultat d'une session : le PCE lu et, pour chaque tranche demandée dans l'ordre, le corps
/// de la réponse (200) ou l'erreur ; la session s'arrête à la première erreur.
pub struct Fetched {
    pub pce: String,
    pub bodies: Vec<Result<Vec<u8>, FetchError>>,
}

/// Qui parle à GRDF : le vrai (`CurlGazpar`), la démonstration ou un faux (essais).
pub trait GazparApi: Send + Sync {
    /// Une connexion, puis les relevés informatifs de chaque tranche `[from, to)` (dates locales),
    /// dans la même session. `pce` : `None` pour prendre le seul PCE du compte. Bloquant.
    fn fetch(
        &self,
        login: &str,
        password: &str,
        pce: Option<&str>,
        ranges: &[(NaiveDate, NaiveDate)],
    ) -> Result<Fetched, FetchError>;
    /// L'écart minimal entre deux relevés.
    fn min_gap_s(&self) -> f64 {
        MIN_GAP_S
    }
}

// ---- analyse de la connexion (fonctions pures) -----------------------------------------------

/// Les guillemets qu'on reconnaît autour d'une clé ou d'une valeur de la page de connexion : en
/// clair, échappés pour JavaScript (`\"`, `\x22`, `\u0022`, d'une configuration écrite dans une
/// chaîne) ou pour le HTML (`&quot;`, `&#34;`, d'un attribut `data-…`).
const QUOTES: [&str; 7] = ["\\u0022", "\\x22", "\\\"", "&quot;", "&#34;", "\"", "'"];

fn quote_at(s: &str) -> Option<&'static str> {
    QUOTES.iter().find(|q| s.starts_with(**q)).copied()
}

/// La forme d'une occurrence d'une clé (`stateToken`, `stateHandle`) dans la page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenForm {
    /// Une valeur lisible entre guillemets (`"clé" : "valeur"`, guillemets échappés compris).
    Read,
    /// Lisible, dans une adresse (`?stateToken=…`).
    InUrl,
    /// Entre guillemets, mais vide.
    Empty,
    /// Entre guillemets, mais un caractère ou un échappement inattendu.
    Odd,
    /// `:` suivi d'autre chose qu'une chaîne (`null`, une variable…).
    NoString,
    /// Le mot seul, sans `:` ni `=` (dans du code : `signIn.stateToken`…).
    Mention,
}

impl TokenForm {
    fn label(self) -> &'static str {
        match self {
            TokenForm::Read => "lisible",
            TokenForm::InUrl => "dans une adresse",
            TokenForm::Empty => "vide",
            TokenForm::Odd => "caractère inattendu",
            TokenForm::NoString => "sans chaîne (null ?)",
            TokenForm::Mention => "sans « : »",
        }
    }
}

fn ident_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '$'
}

/// Ce qu'on a trouvé d'une clé dans la page : chaque occurrence (forme et, si lisible, valeur).
fn scan_key(html: &str, key: &str) -> Vec<(TokenForm, Option<String>)> {
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(i) = html[from..].find(key) {
        let start = from + i;
        let at = start + key.len();
        from = at;
        let before = html[..start].chars().next_back();
        let after = html[at..].chars().next();
        let quoted = QUOTES.iter().any(|q| html[..start].ends_with(q));
        if (before.is_some_and(ident_char) && !quoted) || after.is_some_and(ident_char) {
            continue; // une autre clé (`oktaStateToken`, `stateTokenExpiry`…)
        }
        if found.len() >= 99 {
            break;
        }
        let rest = &html[at..];
        // Dans une adresse : `?stateToken=…` ou `&stateToken=…`.
        if matches!(before, Some('?' | '&')) {
            if let Some(value) = rest.strip_prefix('=') {
                let end = value
                    .find(|c: char| "&#\"'<>\\".contains(c) || c.is_whitespace())
                    .unwrap_or(value.len());
                found.push(match decode_token(&value[..end]) {
                    Some(v) => (TokenForm::InUrl, Some(v)),
                    None if end == 0 => (TokenForm::Empty, None),
                    None => (TokenForm::Odd, None),
                });
                continue;
            }
        }
        // La clé, son guillemet fermant (ou aucun : clé JavaScript nue), puis `:`.
        let rest = match quote_at(rest) {
            Some(q) => &rest[q.len()..],
            None => rest,
        };
        let Some(rest) = rest.trim_start().strip_prefix(':') else {
            found.push((TokenForm::Mention, None));
            continue;
        };
        let rest = rest.trim_start();
        let Some(q) = quote_at(rest) else {
            found.push((TokenForm::NoString, None));
            continue;
        };
        let rest = &rest[q.len()..];
        let Some(end) = rest.find(q).filter(|end| *end <= MAX_TOKEN_RAW) else {
            found.push((TokenForm::Odd, None));
            continue;
        };
        let raw = &rest[..end];
        found.push(if raw.is_empty() {
            (TokenForm::Empty, None)
        } else {
            match decode_token(raw) {
                Some(v) => (TokenForm::Read, Some(v)),
                None => (TokenForm::Odd, None),
            }
        });
    }
    found
}

/// Un passage d'échappements JavaScript : `\xHH`, `\uHHHH`, `\/`, `\\`, `\-`. `None` : un autre
/// échappement, ou un échappement coupé.
fn unescape_js(raw: &str) -> Option<String> {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        let width = match chars.next()? {
            'x' => 2,
            'u' => 4,
            c @ ('/' | '\\' | '-') => {
                out.push(c);
                continue;
            }
            _ => return None,
        };
        let hex: String = chars.by_ref().take(width).collect();
        if hex.len() != width {
            return None;
        }
        let code = u32::from_str_radix(&hex, 16).ok()?;
        out.push(char::from_u32(code)?);
    }
    Some(out)
}

/// Une valeur de jeton dé-échappée (jusqu'à trois fois : une configuration écrite dans une
/// chaîne double les `\`) ; `None` si elle est vide, trop longue, ou porte une espace, un
/// guillemet, `\`, `<`, `>`, `&` ou un caractère non ASCII. Comme pygazpar, pas de liste fermée
/// de caractères permis : le jeton repart dans du JSON.
fn decode_token(raw: &str) -> Option<String> {
    let mut value = raw.to_string();
    for _ in 0..3 {
        if !value.contains('\\') {
            break;
        }
        value = unescape_js(&value)?;
    }
    let fine = !value.is_empty()
        && value.len() <= MAX_TOKEN
        && value
            .chars()
            .all(|c| c.is_ascii_graphic() && !"\"'\\<>&".contains(c));
    fine.then_some(value)
}

/// La première valeur lisible d'une clé : entre guillemets d'abord, sinon dans une adresse.
fn first_value(found: &[(TokenForm, Option<String>)]) -> Option<String> {
    [TokenForm::Read, TokenForm::InUrl].iter().find_map(|form| {
        found
            .iter()
            .find(|(f, v)| f == form && v.is_some())
            .and_then(|(_, v)| v.clone())
    })
}

/// Le `stateToken` de la page de connexion (`"stateToken" : "02.id.…"`, les `-` écrits `\x2D`
/// ou `\u002D`). Comme pygazpar, la première occurrence qui a une valeur lisible : une autre vide,
/// `null` ou illisible plus haut ne compte pas. Les guillemets peuvent être échappés (`\x22`,
/// `\"`, `&quot;`…) ou simples ; en dernier recours, un `?stateToken=…` d'une adresse.
pub fn state_token(html: &str) -> Option<String> {
    first_value(&scan_key(html, "stateToken"))
}

/// Le jeton à envoyer à `/idp/idx/identify` comme `stateHandle` : le `stateToken` de la page
/// (comme pygazpar), sinon un `stateHandle` qu'elle porterait (page Okta Identity Engine qui le
/// donnerait sous ce nom). Sinon, un motif fixe qui dit ce qu'on a vu.
pub fn login_token(html: &str) -> Result<String, &'static str> {
    let tokens = scan_key(html, "stateToken");
    if let Some(t) = first_value(&tokens) {
        return Ok(t);
    }
    if let Some(h) = first_value(&scan_key(html, "stateHandle")) {
        return Ok(h);
    }
    let has = |form| tokens.iter().any(|(f, _)| *f == form);
    Err(if tokens.is_empty() {
        "stateToken absent de la page"
    } else if has(TokenForm::Odd) {
        "stateToken illisible : valeur à caractère inattendu"
    } else if has(TokenForm::Empty) {
        "stateToken illisible : valeur vide"
    } else if has(TokenForm::NoString) {
        "stateToken illisible : sans valeur entre guillemets (null ?)"
    } else {
        "stateToken illisible : mot sans « : » (dans du code ?)"
    })
}

/// Des repères de la page de connexion pour le diagnostic, en mots fixes : pour `stateToken` et
/// `stateHandle`, le nombre d'occurrences et leurs formes ; puis les mots connus présents
/// (`interactionHandle`, `introspect`, `oktaData`…). Jamais une valeur, ni rien de la page.
pub fn page_clues(html: &str) -> String {
    let mut parts = Vec::new();
    for key in ["stateToken", "stateHandle"] {
        let found = scan_key(html, key);
        if found.is_empty() {
            parts.push(format!("{key} ×0"));
            continue;
        }
        let mut forms: Vec<&str> = Vec::new();
        for (f, _) in &found {
            if !forms.contains(&f.label()) {
                forms.push(f.label());
            }
        }
        parts.push(format!("{key} ×{} ({})", found.len(), forms.join(", ")));
    }
    const MARKERS: [&str; 10] = [
        "interactionHandle",
        "introspect",
        "oktaData",
        "OktaSignIn",
        "okta-sign-in",
        "signin-widget",
        "captcha",
        "<form",
        "<noscript",
        "window.location",
    ];
    let lower = html.to_ascii_lowercase();
    let seen: Vec<&str> = MARKERS
        .iter()
        .filter(|m| lower.contains(&m.to_ascii_lowercase()))
        .copied()
        .collect();
    parts.push(format!("repères [{}]", seen.join(", ")));
    parts.join(", ")
}

/// La réponse parle d'un CAPTCHA (une clé `captcha…` non nulle, ou un champ qui s'appelle ainsi).
pub fn mentions_captcha(value: &Value) -> bool {
    match value {
        Value::Object(map) => map.iter().any(|(k, v)| {
            (k.to_ascii_lowercase().contains("captcha") && !v.is_null())
                || (k == "name"
                    && v.as_str()
                        .is_some_and(|s| s.to_ascii_lowercase().contains("captcha")))
                || mentions_captcha(v)
        }),
        Value::Array(list) => list.iter().any(mentions_captcha),
        _ => false,
    }
}

fn remediations(value: &Value) -> Vec<&Value> {
    value["remediation"]["value"]
        .as_array()
        .map(|l| l.iter().collect())
        .unwrap_or_default()
}

fn remediation<'a>(value: &'a Value, name: &str) -> Option<&'a Value> {
    remediations(value)
        .into_iter()
        .find(|r| r["name"].as_str() == Some(name))
}

/// Le `stateHandle` d'une étape : au premier niveau, sinon dans le formulaire de l'étape.
fn state_handle(value: &Value, step: Option<&Value>) -> Option<String> {
    let from_step = || {
        step?["value"]
            .as_array()?
            .iter()
            .find(|f| f["name"].as_str() == Some("stateHandle"))?["value"]
            .as_str()
    };
    value["stateHandle"]
        .as_str()
        .or_else(from_step)
        .filter(|s| !s.is_empty() && s.len() <= 4096 && !s.chars().any(char::is_control))
        .map(str::to_string)
}

/// Les clés d'erreur d'Okta (`errors.E0000004`…) des messages d'une réponse.
fn error_keys(value: &Value) -> Vec<String> {
    value["messages"]["value"]
        .as_array()
        .map(|l| {
            l.iter()
                .filter_map(|m| m["i18n"]["key"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// L'étape « identifiant » d'Okta : `(stateHandle, adresse où envoyer le mot de passe)`, ou
/// pourquoi on s'arrête. Un identifiant inconnu répond aussi 200 (le refus vient au mot de passe).
pub fn read_identify(status: u16, body: &[u8]) -> Result<(String, String), FetchError> {
    if status == 429 || (500..600).contains(&status) {
        return Err(FetchError::Busy);
    }
    let value: Value =
        serde_json::from_slice(body).map_err(|_| FetchError::Unexpected(NOT_JSON))?;
    if mentions_captcha(&value) || status == 403 {
        return Err(FetchError::Verification);
    }
    match status {
        200 => {}
        400 | 401 if error_keys(&value).iter().any(|k| k.ends_with("E0000004")) => {
            return Err(FetchError::Rejected)
        }
        401 => return Err(FetchError::Rejected),
        _ => return Err(FetchError::Unexpected(BAD_STATUS)),
    }
    let enrollment = value["currentAuthenticatorEnrollment"]["value"]["type"].as_str();
    if let Some(challenge) = remediation(&value, "challenge-authenticator") {
        if enrollment.is_some_and(|t| t != "password") {
            // Un code par e-mail ou par SMS : Ostal ne sait pas y répondre.
            return Err(FetchError::Verification);
        }
        let handle = state_handle(&value, Some(challenge))
            .ok_or(FetchError::Unexpected("stateHandle absent ou illisible"))?;
        let href = challenge["href"]
            .as_str()
            .filter(|h| allowed(h))
            .unwrap_or(ANSWER_URL)
            .to_string();
        return Ok((handle, href));
    }
    let names: Vec<&str> = remediations(&value)
        .iter()
        .filter_map(|r| r["name"].as_str())
        .collect();
    if names
        .iter()
        .any(|n| n.contains("authenticator") || n.contains("challenge"))
    {
        Err(FetchError::Verification)
    } else {
        Err(FetchError::Unexpected(
            "pas d'étape challenge-authenticator",
        ))
    }
}

/// L'étape « mot de passe » d'Okta : l'adresse `success.href` à suivre, ou pourquoi on s'arrête.
pub fn read_answer(status: u16, body: &[u8]) -> Result<String, FetchError> {
    if status == 429 || (500..600).contains(&status) {
        return Err(FetchError::Busy);
    }
    let value: Value = serde_json::from_slice(body).map_err(|_| match status {
        400 | 401 | 403 => FetchError::Rejected,
        _ => FetchError::Unexpected(NOT_JSON),
    })?;
    if mentions_captcha(&value) {
        return Err(FetchError::Verification);
    }
    match status {
        200 => {}
        // E0000004 (« Authentication failed »), compte verrouillé, mot de passe expiré… : refusé.
        400 | 401 | 403 => return Err(FetchError::Rejected),
        _ => return Err(FetchError::Unexpected(BAD_STATUS)),
    }
    if let Some(href) = value["success"]["href"].as_str() {
        return if allowed(href) {
            Ok(href.to_string())
        } else {
            Err(FetchError::Unexpected(
                "success.href hors de *.grdf.fr (https)",
            ))
        };
    }
    if !remediations(&value).is_empty() {
        // Une étape de plus est demandée (second facteur, mot de passe à changer…).
        return Err(FetchError::Verification);
    }
    Err(FetchError::Unexpected("ni success.href ni étape suivante"))
}

/// La réponse d'un appel aux données (`final_url` : l'adresse où les redirections ont mené) : le
/// corps si c'est du JSON. Renvoyé hors de l'API (vers la page de connexion), juste après s'être
/// connecté : la session n'a pas pris, le parcours de GRDF a changé ; jamais rejoué le même jour.
pub fn read_api(status: u16, body: &[u8], final_url: &str) -> Result<Vec<u8>, FetchError> {
    if !final_url.starts_with(API_ROOT) {
        return Err(FetchError::Unexpected(
            "renvoyé hors de l'API (session non prise ?)",
        ));
    }
    match status {
        200 => {
            let first = body.iter().find(|b| !b.is_ascii_whitespace());
            match first {
                Some(b'{') | Some(b'[') => Ok(body.to_vec()),
                // Une page HTML de l'API elle-même (maintenance) : plus tard.
                _ => Err(FetchError::Busy),
            }
        }
        400 | 404 | 422 => Err(FetchError::BadRequest),
        403 => Err(FetchError::UnknownPce),
        429 | 500..=599 => Err(FetchError::Busy),
        _ => Err(FetchError::Unexpected(BAD_STATUS)),
    }
}

/// Les PCE d'un compte (`[{"idObject": "…"}]`). `None` : pas la forme attendue.
pub fn parse_pce_list(body: &[u8]) -> Option<Vec<String>> {
    let value: Value = serde_json::from_slice(body).ok()?;
    Some(
        value
            .as_array()?
            .iter()
            .filter_map(|p| {
                ["idObject", "idPce", "pce"]
                    .iter()
                    .find_map(|k| p.get(*k).and_then(Value::as_str))
            })
            .map(|s| s.trim().to_ascii_uppercase())
            .filter(|s| pce_ok(s))
            .collect(),
    )
}

/// Le PCE à relever : celui des réglages, sinon le seul du compte.
pub fn choose_pce(configured: Option<&str>, list: &[String]) -> Result<String, FetchError> {
    match (configured, list) {
        (Some(p), _) => Ok(p.to_string()),
        (None, [one]) => Ok(one.clone()),
        _ => Err(FetchError::UnknownPce),
    }
}

// ---- analyse des relevés ---------------------------------------------------------------------

/// Un jour de gaz : kWh et, si GRDF le donne, m³.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GasDay {
    pub date: NaiveDate,
    pub kwh: f64,
    pub m3: Option<f64>,
}

fn number(v: &Value) -> Option<f64> {
    let n = match v {
        Value::Number(n) => n.as_f64()?,
        Value::String(s) => s.trim().replace(',', ".").parse::<f64>().ok()?,
        _ => return None,
    };
    n.is_finite().then_some(n)
}

/// La journée gazière d'un relevé : `journeeGaziere`, sinon le début d'un relevé d'un jour.
/// Un relevé de plusieurs jours (données publiées) n'est pas une journée : écarté.
fn day_of(r: &Value) -> Option<NaiveDate> {
    if let Some(d) = r["journeeGaziere"].as_str().and_then(conso::parse_date) {
        return Some(d);
    }
    let start = r["dateDebutReleve"].as_str().and_then(conso::parse_date)?;
    let end = r["dateFinReleve"].as_str().and_then(conso::parse_date)?;
    (end - start == Days::days(1)).then_some(start)
}

/// Les relevés journaliers d'une réponse `consommation/informatives` pour ce PCE : `{"<PCE>":
/// {"releves": [{journeeGaziere, energieConsomme (kWh), volumeBrutConsomme (m³), coeffConversion…}]}}`.
/// `None` : pas la forme attendue (pas d'objet pour ce PCE, pas de liste `releves`). Une liste vide
/// est une réponse valide. Un jour sans énergie (« Absence de données ») est écarté ; sans
/// `energieConsomme`, l'énergie est `volume × coefficient`. Les valeurs absurdes sont écartées.
pub fn parse_informatives(body: &[u8], pce: &str) -> Option<Vec<GasDay>> {
    let value: Value = serde_json::from_slice(body).ok()?;
    let obj = value.as_object()?;
    let entry = obj.get(pce).or_else(|| {
        // Un seul PCE dans la réponse, et c'est le bon (clé écrite autrement).
        let mut values = obj.values();
        let only = values.next()?;
        (values.next().is_none() && only["idPce"].as_str() == Some(pce)).then_some(only)
    })?;
    let releves = entry.get("releves")?.as_array()?;
    let mut out: Vec<GasDay> = Vec::new();
    for r in releves {
        let Some(date) = day_of(r) else { continue };
        let m3 =
            number(&r["volumeBrutConsomme"]).filter(|v| (0.0..=conso::DAILY_MAX_M3).contains(v));
        let kwh = number(&r["energieConsomme"]).or_else(|| {
            let coeff = number(&r["coeffConversion"]).filter(|c| (5.0..=15.0).contains(c))?;
            Some(m3? * coeff)
        });
        let Some(kwh) = kwh.map(conso::round3) else {
            continue;
        };
        if !(0.0..=conso::DAILY_MAX_KWH).contains(&kwh) {
            continue;
        }
        out.push(GasDay { date, kwh, m3 });
    }
    out.sort_by_key(|d| d.date);
    out.dedup_by_key(|d| d.date);
    Some(out)
}

// ---- le vrai GRDF ----------------------------------------------------------------------------

/// L'hôte d'une adresse `https://hôte/…`, en minuscules. `None` : un autre schéma, un port, un
/// identifiant dans l'adresse.
pub fn host_of(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://")?;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let host = &rest[..end];
    let fine = !host.is_empty()
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-');
    fine.then(|| host.to_ascii_lowercase())
}

/// Une adresse où Ostal accepte d'aller : https, chez GRDF seulement.
pub fn allowed(url: &str) -> bool {
    host_of(url).is_some_and(|h| h == "grdf.fr" || h.ends_with(".grdf.fr"))
        && !url.chars().any(|c| c.is_control() || c == ' ')
}

/// La fin de la connexion : un 200 **sur l'espace client** ; resté sur la page de connexion, le
/// parcours de GRDF a changé.
pub fn read_login_end(status: u16, final_url: &str) -> Result<(), FetchError> {
    match status {
        429 | 500..=599 => Err(FetchError::Busy),
        200 if host_of(final_url).as_deref() == Some(HOME_HOST) => Ok(()),
        200 => Err(FetchError::Unexpected(
            "connexion finie hors de monespace.grdf.fr",
        )),
        _ => Err(FetchError::Unexpected(BAD_STATUS)),
    }
}

/// L'adresse d'une redirection (`Location`), lue depuis `base`.
pub fn resolve(base: &str, location: &str) -> Option<String> {
    let location = location.trim();
    if location.starts_with("https://") || location.starts_with("http://") {
        return Some(location.to_string());
    }
    if let Some(rest) = location.strip_prefix("//") {
        return Some(format!("https://{rest}"));
    }
    let host = host_of(base)?;
    if location.starts_with('/') {
        return Some(format!("https://{host}{location}"));
    }
    let path = base.strip_prefix("https://")?;
    let path = &path[path.find('/').unwrap_or(path.len())..];
    let path = &path[..path.find(['?', '#']).unwrap_or(path.len())];
    if location.starts_with('?') {
        // Même chemin, autre requête.
        let path = if path.is_empty() { "/" } else { path };
        return Some(format!("https://{host}{path}{location}"));
    }
    let dir = &path[..path.rfind('/').map(|i| i + 1).unwrap_or(0)];
    let dir = if dir.is_empty() { "/" } else { dir };
    Some(format!("https://{host}{dir}{location}"))
}

#[derive(Clone)]
struct Cookie {
    domain: String,
    host_only: bool,
    name: String,
    value: String,
    /// Posé par Ostal (`ln`), pas reçu de GRDF.
    ours: bool,
}

/// Les cookies d'une session, en mémoire seulement (jamais un fichier) ; ni `Path` ni `Secure`
/// (tout est en https, sous `/`).
#[derive(Default)]
pub struct Jar(Vec<Cookie>);

fn cookie_safe(s: &str) -> bool {
    !s.is_empty() && s.len() <= 4096 && !s.chars().any(|c| c.is_control() || c == ';')
}

impl Jar {
    /// Pose un cookie (`Set-Cookie` reçu de `host`) ; un `Domain` étranger à l'hôte est refusé,
    /// une date passée ou `Max-Age=0` l'efface.
    pub fn store(&mut self, host: &str, line: &str) {
        let mut parts = line.split(';');
        let Some((name, value)) = parts.next().and_then(|p| p.trim().split_once('=')) else {
            return;
        };
        let (name, value) = (name.trim(), value.trim());
        if !cookie_safe(name) || name.contains([' ', '=']) {
            return;
        }
        let mut domain = None;
        let mut gone = false;
        for attr in parts {
            let (k, v) = attr
                .split_once('=')
                .map(|(k, v)| (k.trim(), v.trim()))
                .unwrap_or((attr.trim(), ""));
            if k.eq_ignore_ascii_case("domain") {
                let d = v.trim_start_matches('.').to_ascii_lowercase();
                if !d.is_empty() {
                    domain = Some(d);
                }
            } else if k.eq_ignore_ascii_case("max-age") {
                gone |= v.parse::<i64>().is_ok_and(|n| n <= 0);
            } else if k.eq_ignore_ascii_case("expires") {
                gone |= v.contains("1970");
            }
        }
        let (domain, host_only) = match domain {
            Some(d) if host == d || host.ends_with(&format!(".{d}")) => (d, false),
            Some(_) => return,
            None => (host.to_string(), true),
        };
        self.0.retain(|c| !(c.name == name && c.domain == domain));
        if !gone && cookie_safe(value) {
            self.0.push(Cookie {
                domain,
                host_only,
                name: name.to_string(),
                value: value.to_string(),
                ours: false,
            });
        }
    }

    /// L'en-tête `Cookie:` pour `host`, s'il y a des cookies.
    pub fn header(&self, host: &str) -> Option<String> {
        let pairs: Vec<String> = self
            .0
            .iter()
            .filter(|c| {
                c.domain == host || (!c.host_only && host.ends_with(&format!(".{}", c.domain)))
            })
            .map(|c| format!("{}={}", c.name, c.value))
            .collect();
        (!pairs.is_empty()).then(|| format!("Cookie: {}", pairs.join("; ")))
    }

    /// Le nombre de cookies reçus de GRDF que `host` recevrait (pour le diagnostic : jamais les
    /// noms ni les valeurs).
    fn count(&self, host: &str) -> usize {
        self.0
            .iter()
            .filter(|c| {
                !c.ours
                    && (c.domain == host
                        || (!c.host_only && host.ends_with(&format!(".{}", c.domain))))
            })
            .count()
    }

    /// Un cookie posé par Ostal pour tout `grdf.fr` (comme pygazpar, l'identifiant dans `ln`).
    fn set_for_grdf(&mut self, name: &str, value: &str) {
        if cookie_safe(value) && !value.contains([' ', ',', '"', '\\']) {
            self.0.push(Cookie {
                domain: "grdf.fr".into(),
                host_only: false,
                name: name.into(),
                value: value.into(),
                ours: true,
            });
        }
    }
}

/// Un envoi : `(méthode, adresse, en-têtes, corps)` → la réponse. `curl` pour le vrai GRDF, un
/// faux pour les essais.
pub(crate) type Transport<'a> =
    dyn FnMut(&str, &str, &[String], Option<&str>) -> Result<crate::curl::Reply, FetchError> + 'a;

/// Une session chez GRDF : des appels successifs qui partagent le bocal à cookies, et de quoi
/// écrire une ligne de diagnostic si une réponse est inattendue.
struct Session<'a> {
    jar: Jar,
    send: &'a mut Transport<'a>,
    step: Step,
    /// La dernière réponse reçue (forme seulement) et les redirections suivies pour l'obtenir.
    last: Seen,
    hops: usize,
    /// Les lignes de diagnostic de la session.
    notes: Vec<String>,
}

impl<'a> Session<'a> {
    fn new(send: &'a mut Transport<'a>) -> Self {
        Session {
            jar: Jar::default(),
            send,
            step: Step::Home,
            last: Seen::default(),
            hops: 0,
            notes: Vec::new(),
        }
    }

    /// Note une ligne de diagnostic si `result` est une réponse inattendue ; rend `result`.
    fn check<T>(&mut self, result: Result<T, FetchError>) -> Result<T, FetchError> {
        if let Err(FetchError::Unexpected(why)) = result {
            let home_cookies = matches!(
                self.step,
                Step::Redirects | Step::SessionCookie | Step::PceList | Step::Readings
            )
            .then(|| self.jar.count(HOME_HOST));
            let line = Diagnostic {
                step: self.step,
                why,
                seen: self.last.clone(),
                hops: self.hops,
                home_cookies,
            }
            .line();
            self.notes.push(line);
        }
        result
    }

    fn call(
        &mut self,
        method: &str,
        url: &str,
        extra: &[String],
        body: Option<&str>,
    ) -> Result<crate::curl::Reply, FetchError> {
        let Some(host) = host_of(url).filter(|_| allowed(url)) else {
            self.last = Seen {
                next_host: Some(log_host(url)),
                ..Seen::default()
            };
            return Err(FetchError::Unexpected(OUTSIDE_GRDF));
        };
        let mut headers = vec![format!("User-Agent: {USER_AGENT}")];
        headers.extend(extra.iter().cloned());
        headers.extend(self.jar.header(&host));
        let reply = (self.send)(method, url, &headers, body)?;
        for line in &reply.set_cookies {
            self.jar.store(&host, line);
        }
        self.last = seen(url, &reply);
        Ok(reply)
    }

    /// Un `GET` qui suit les redirections (https, chez GRDF, [`MAX_REDIRECTS`] au plus) : la
    /// réponse et l'adresse où il a fini.
    fn get(
        &mut self,
        url: &str,
        extra: &[String],
    ) -> Result<(crate::curl::Reply, String), FetchError> {
        let mut url = url.to_string();
        self.hops = 0;
        for hop in 0..=MAX_REDIRECTS {
            self.hops = hop;
            let reply = self.call("GET", &url, extra, None)?;
            if !matches!(reply.status, 301 | 302 | 303 | 307 | 308) {
                return Ok((reply, url));
            }
            let Some(location) = reply.location.as_deref() else {
                return Err(FetchError::Unexpected("redirection sans Location"));
            };
            url = resolve(&url, location)
                .filter(|u| allowed(u))
                .ok_or(FetchError::Unexpected(
                    "redirection hors de *.grdf.fr (https)",
                ))?;
        }
        Err(FetchError::Unexpected("trop de redirections"))
    }

    fn login(&mut self, login: &str, password: &str) -> Result<(), FetchError> {
        self.step = Step::Home;
        let (page, _) = self.get(START_URL, &[])?;
        match page.status {
            200 => {}
            429 | 500..=599 => return Err(FetchError::Busy),
            _ => return Err(FetchError::Unexpected(BAD_STATUS)),
        }
        self.step = Step::StateToken;
        let html = String::from_utf8_lossy(&page.body);
        let token = match login_token(&html) {
            Ok(token) => token,
            Err(why) => {
                self.last.page = Some(page_clues(&html));
                return Err(FetchError::Unexpected(why));
            }
        };
        // Comme pygazpar : `ln` (l'identifiant) posé après la page de connexion, pas avant (Okta
        // s'en sert pour se souvenir de l'identifiant, ce qui pourrait changer la page servie).
        self.jar.set_for_grdf("ln", login);
        let okta = [
            OKTA_ACCEPT.to_string(),
            "Content-Type: application/json".to_string(),
        ];
        self.step = Step::Identify;
        self.hops = 0;
        let body = json!({ "identifier": login, "stateHandle": token }).to_string();
        let reply = self.call("POST", IDENTIFY_URL, &okta, Some(&body))?;
        let (handle, answer_url) = read_identify(reply.status, &reply.body)?;
        self.step = Step::Answer;
        let body =
            json!({ "credentials": { "passcode": password }, "stateHandle": handle }).to_string();
        let reply = self.call("POST", &answer_url, &okta, Some(&body))?;
        let href = read_answer(reply.status, &reply.body)?;
        self.step = Step::Redirects;
        let (end, at) = self.get(&href, &[])?;
        self.step = Step::SessionCookie;
        read_login_end(end.status, &at)
    }

    fn api(&mut self, url: &str) -> Result<Vec<u8>, FetchError> {
        let (reply, at) = self.get(url, &["Accept: application/json".to_string()])?;
        read_api(reply.status, &reply.body, &at)
    }

    /// Une connexion puis les relevés (voir [`GazparApi::fetch`]).
    fn fetch(
        &mut self,
        login: &str,
        password: &str,
        pce: Option<&str>,
        ranges: &[(NaiveDate, NaiveDate)],
    ) -> Result<Fetched, FetchError> {
        let logged = self.login(login, password);
        self.check(logged)?;
        let pce = match pce {
            Some(p) => p.to_string(),
            None => {
                self.step = Step::PceList;
                let body = self.api(&format!("{API}?details=false"));
                let body = self.check(body)?;
                let list = parse_pce_list(&body).ok_or(FetchError::Unexpected(
                    "liste des PCE d'une forme inattendue",
                ));
                let list = self.check(list)?;
                choose_pce(None, &list)?
            }
        };
        self.step = Step::Readings;
        let mut bodies = Vec::new();
        for (from, to) in ranges {
            let url = informatives_url(&pce, *from, *to).ok_or(FetchError::UnknownPce)?;
            let result = self.api(&url);
            let result = self.check(result);
            let stop = result.is_err();
            bodies.push(result);
            if stop {
                break;
            }
        }
        Ok(Fetched { pce, bodies })
    }
}

/// Une session complète avec cet envoi : le résultat et les lignes de diagnostic.
pub(crate) fn fetch_with<'a>(
    send: &'a mut Transport<'a>,
    login: &str,
    password: &str,
    pce: Option<&str>,
    ranges: &[(NaiveDate, NaiveDate)],
) -> (Result<Fetched, FetchError>, Vec<String>) {
    let mut s = Session::new(send);
    let result = s.fetch(login, password, pce, ranges);
    (result, s.notes)
}

/// L'adresse des relevés informatifs d'un PCE, de `from` à `to`.
pub fn informatives_url(pce: &str, from: NaiveDate, to: NaiveDate) -> Option<String> {
    pce_ok(pce).then(|| {
        format!(
            "{API}/consommation/informatives?dateDebut={}&dateFin={}&pceList%5B%5D={pce}",
            from.format("%Y-%m-%d"),
            to.format("%Y-%m-%d")
        )
    })
}

/// Le vrai GRDF, par le `curl` du système. Jamais appelé par les essais.
#[derive(Default)]
pub struct CurlGazpar;

impl GazparApi for CurlGazpar {
    fn fetch(
        &self,
        login: &str,
        password: &str,
        pce: Option<&str>,
        ranges: &[(NaiveDate, NaiveDate)],
    ) -> Result<Fetched, FetchError> {
        if login.is_empty() || password.is_empty() || pce.is_some_and(|p| !pce_ok(p)) {
            return Err(FetchError::Rejected);
        }
        let mut send = curl_send;
        let (result, notes) = fetch_with(&mut send, login, password, pce, ranges);
        for line in notes {
            log::warn!("{line}");
        }
        result
    }
}

/// Un envoi au vrai GRDF par le `curl` du système : le transport de [`CurlGazpar`] et de
/// [`fetch_observed`].
fn curl_send(
    method: &str,
    url: &str,
    headers: &[String],
    body: Option<&str>,
) -> Result<crate::curl::Reply, FetchError> {
    let config = crate::curl::Call {
        method,
        url,
        headers,
        body,
    }
    .config()
    .ok_or(FetchError::Unexpected(
        "adresse ou en-tête refusés par curl",
    ))?;
    crate::curl::run(&config, TIMEOUT, "=https", MAX_BYTES).map_err(|_| FetchError::Unreachable)
}

// ---- l'outil de mise au point (`examples/gazpar-essai.rs`) -----------------------------------

/// Une réponse vue par l'outil de mise au point : tout ce que `curl` a rendu. **Contient des
/// secrets** (cookies, jetons) : à masquer avant tout affichage.
#[doc(hidden)]
pub struct Observed<'a> {
    pub status: u16,
    pub location: Option<&'a str>,
    pub set_cookies: &'a [String],
    pub content_type: Option<&'a str>,
    pub body: &'a [u8],
}

/// Ce qui regarde passer les appels de [`fetch_observed`] (l'outil de mise au point seulement).
#[doc(hidden)]
pub trait Observer {
    /// Juste avant un envoi ; `false` : ne pas l'envoyer, la session s'arrête là ([`STOPPED`]).
    fn before(&mut self, method: &str, url: &str) -> bool;
    /// La réponse, ou l'erreur du transport (pas de réponse).
    fn after(&mut self, method: &str, url: &str, reply: Result<Observed<'_>, FetchError>);
}

/// Le motif d'arrêt quand l'[`Observer`] refuse un envoi (`--jusqua`).
#[doc(hidden)]
pub const STOPPED: &str = "arrêt demandé par l'outil d'essai";

/// La même session que [`CurlGazpar`] (même code, même `curl`), une seule fois, chaque appel
/// montré à `observer` : pour l'outil de mise au point `examples/gazpar-essai.rs`, jamais pour le
/// serveur. Rend le résultat et les lignes de diagnostic.
#[doc(hidden)]
pub fn fetch_observed(
    login: &str,
    password: &str,
    pce: Option<&str>,
    ranges: &[(NaiveDate, NaiveDate)],
    observer: &mut dyn Observer,
) -> (Result<Fetched, FetchError>, Vec<String>) {
    if login.is_empty() || password.is_empty() || pce.is_some_and(|p| !pce_ok(p)) {
        return (Err(FetchError::Rejected), Vec::new());
    }
    let mut send = |method: &str, url: &str, headers: &[String], body: Option<&str>| {
        if !observer.before(method, url) {
            return Err(FetchError::Unexpected(STOPPED));
        }
        let result = curl_send(method, url, headers, body);
        let seen = match &result {
            Ok(r) => Ok(Observed {
                status: r.status,
                location: r.location.as_deref(),
                set_cookies: &r.set_cookies,
                content_type: r.content_type.as_deref(),
                body: &r.body,
            }),
            Err(e) => Err(*e),
        };
        observer.after(method, url, seen);
        result
    };
    fetch_with(&mut send, login, password, pce, ranges)
}

// ---- la démonstration ------------------------------------------------------------------------

/// La démonstration : jamais de réseau ; des relevés plausibles et déterministes, dans la forme de
/// GRDF (m³ entiers, kWh = m³ × 11,2), jusqu'à la veille.
pub struct DemoGazpar;

pub const DEMO_PCE: &str = "00000000000000";

/// m³ d'un jour de démonstration : le chauffage l'hiver, l'eau chaude toute l'année.
fn demo_m3(day: NaiveDate) -> f64 {
    use chrono::Datelike;
    let doy = f64::from(day.ordinal());
    let n = day.num_days_from_ce() as f64;
    let heating = (4.5 * (std::f64::consts::TAU * (doy - 20.0) / 365.0).cos() + 2.5).max(0.0);
    (0.8 + heating + 1.2 * (n * 1.3).sin().abs()).round()
}

impl GazparApi for DemoGazpar {
    fn fetch(
        &self,
        _login: &str,
        _password: &str,
        pce: Option<&str>,
        ranges: &[(NaiveDate, NaiveDate)],
    ) -> Result<Fetched, FetchError> {
        let pce = pce.unwrap_or(DEMO_PCE).to_string();
        let bodies = ranges
            .iter()
            .map(|(from, to)| {
                let mut releves = Vec::new();
                let mut day = *from;
                while day < *to {
                    let m3 = demo_m3(day);
                    releves.push(json!({
                        "journeeGaziere": day.format("%Y-%m-%d").to_string(),
                        "dateDebutReleve": format!("{}T06:00:00+00:00", day.format("%Y-%m-%d")),
                        "dateFinReleve": format!("{}T06:00:00+00:00", (day + Days::days(1)).format("%Y-%m-%d")),
                        "volumeBrutConsomme": m3,
                        "energieConsomme": (m3 * 11.2).round(),
                        "coeffConversion": 11.2,
                        "qualificationReleve": "Mesuré",
                    }));
                    day += Days::days(1);
                }
                Ok(serde_json::to_vec(&json!({ pce.clone(): { "idPce": pce, "releves": releves } }))
                    .unwrap_or_default())
            })
            .collect();
        Ok(Fetched { pce, bodies })
    }

    fn min_gap_s(&self) -> f64 {
        0.0
    }
}

// ---- l'état ----------------------------------------------------------------------------------

/// Le compte en mémoire : jamais montré (`Debug` le masque).
#[derive(Clone, PartialEq)]
struct Account {
    login: String,
    password: String,
    pce: String,
}

impl std::fmt::Debug for Account {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Account { .. }")
    }
}

/// Pourquoi les appels sont arrêtés (gardé dans `gazpar.json`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Block {
    Rejected,
    Verification,
    Pce,
}

impl Block {
    fn key(self) -> &'static str {
        match self {
            Block::Rejected => "rejected",
            Block::Verification => "verification",
            Block::Pce => "pce",
        }
    }
    fn from_key(key: &str) -> Option<Block> {
        match key {
            "rejected" => Some(Block::Rejected),
            "verification" => Some(Block::Verification),
            "pce" => Some(Block::Pce),
            _ => None,
        }
    }
    fn of(error: FetchError) -> Option<Block> {
        match error {
            FetchError::Rejected => Some(Block::Rejected),
            FetchError::Verification => Some(Block::Verification),
            FetchError::UnknownPce => Some(Block::Pce),
            _ => None,
        }
    }
}

impl Account {
    /// L'empreinte qui lève le blocage quand elle change : identifiant et mot de passe pour un
    /// refus ou une vérification, et le PCE en plus pour un PCE inconnu.
    fn fingerprint(&self, block: Block) -> String {
        match block {
            Block::Pce => conso::fingerprint(
                "ostal-gazpar-pce",
                &[&self.login, &self.password, &self.pce],
            ),
            _ => conso::fingerprint("ostal-gazpar", &[&self.login, &self.password]),
        }
    }
}

/// L'empreinte du compteur des séries : l'identifiant (sans casse) et le PCE.
fn point_of(login: &str, pce: &str) -> String {
    if login.is_empty() {
        String::new()
    } else {
        conso::fingerprint("ostal-gazpar-point", &[&login.to_lowercase(), pce])
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Health {
    Waiting,
    Ok,
    Offline,
    BadReply,
    Blocked(Block),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Purpose {
    Backfill,
    Refresh,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Job {
    ranges: Vec<(NaiveDate, NaiveDate)>,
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
    failures: u32,
    retry_at: f64,
    /// Le jour et le nombre de connexions faites ce jour-là.
    login_day: Option<NaiveDate>,
    logins: u8,
    /// Le jour où le relevé est fait (ou sauté) : plus d'appel ce jour-là.
    done_day: Option<NaiveDate>,
}

/// Un jour de gaz pour l'app web.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Day {
    pub date: String,
    pub kwh: f64,
    pub m3: Option<f64>,
}

/// Ce que `GET /api/energy` montre du gaz : jamais l'identifiant, le mot de passe ni le PCE.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Gas {
    pub enabled: bool,
    /// `off`, `unconfigured`, `waiting`, `ok`, `offline`, `unexpected`, `rejected`,
    /// `verification` (CAPTCHA ou code demandé), `pce` (PCE inconnu ou à choisir).
    pub state: &'static str,
    /// La veille, si GRDF l'a déjà (24 à 48 h de retard).
    pub yesterday: Option<Day>,
    /// Le dernier jour relevé.
    pub latest: Option<Day>,
    /// `[date locale, kWh]`, triées.
    pub daily: Vec<(String, f64)>,
    /// `[date locale, m³]`, triées (les jours où GRDF donne le volume).
    pub volume: Vec<(String, f64)>,
    pub last_ok: Option<f64>,
    /// La reprise de l'historique est en cours.
    pub backfilling: bool,
}

pub struct Gazpar {
    dir: Option<PathBuf>,
    api: Arc<dyn GazparApi>,
    inner: Mutex<Inner>,
    /// Un relevé à la fois.
    poll_lock: Mutex<()>,
}

/// Le diagnostic de relevés reçus mais illisibles (les clés de premier niveau sont des PCE :
/// masquées).
fn readings_diagnostic(why: &'static str, body: &[u8]) -> Diagnostic {
    let (shape, codes, _) = summarize(body);
    Diagnostic {
        step: Step::Readings,
        why,
        seen: Seen {
            shape: Some(shape),
            codes,
            ..Seen::default()
        },
        hops: 0,
        home_cookies: None,
    }
}

fn backoff(failures: u32) -> f64 {
    (RETRY_MIN_S * 2f64.powi(failures.saturating_sub(1).min(8) as i32)).min(RETRY_MAX_S)
}

impl Gazpar {
    pub fn new(dir: Option<&Path>, api: Arc<dyn GazparApi>) -> Self {
        let saved = dir
            .and_then(|d| conso::load(&d.join(STATE_FILE)))
            .unwrap_or_default();
        Self {
            dir: dir.map(Path::to_path_buf),
            api,
            inner: Mutex::new(Inner {
                saved,
                account: None,
                enabled: false,
                health: Health::Waiting,
                generation: 0,
                last_call: None,
                failures: 0,
                retry_at: 0.0,
                login_day: None,
                logins: 0,
                done_day: None,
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

    /// Écrit `gazpar.json` ; appelé sous le verrou de l'état.
    fn save(&self, inner: &Inner) {
        let Some(path) = self.path() else { return };
        let result = if inner.saved.point.is_empty() && inner.saved.rejected.is_none() {
            conso::remove(&path).map_err(anyhow::Error::from)
        } else {
            conso::save(&path, &inner.saved)
        };
        if let Err(e) = result {
            log::warn!("gazpar : relevés non gardés sur disque : {e:#}");
        }
    }

    /// Le blocage gardé, s'il vaut encore pour ce compte.
    fn blocked(saved: &Saved, account: Option<&Account>) -> Option<Block> {
        let block = Block::from_key(saved.blocked.as_deref()?)?;
        let a = account?;
        (saved.rejected.as_deref() == Some(a.fingerprint(block).as_str())).then_some(block)
    }

    /// Prend les réglages en compte (démarrage : `fresh = false`).
    fn apply(&self, settings: &Settings, fresh: bool) {
        let (login, pce) = config_of(settings.config);
        let password = settings.secret(PASSWORD).map(str::to_string);
        let account = match (login.is_empty(), password) {
            (false, Some(password)) => Some(Account {
                login: login.clone(),
                password,
                pce: pce.clone(),
            }),
            _ => None,
        };
        let mut inner = self.lock();
        let point = point_of(&login, &pce);
        let mut dirty = false;
        if inner.saved.point != point {
            // Un autre compte ou un autre PCE : ses séries ne valent plus ; le blocage, lui, est
            // relu plus bas (un refus d'identifiants ne se lève pas en changeant de PCE).
            let (rejected, blocked) = (inner.saved.rejected.take(), inner.saved.blocked.take());
            inner.saved = Saved::new(&point);
            inner.saved.rejected = rejected;
            inner.saved.blocked = blocked;
            dirty = true;
        }
        let block = Self::blocked(&inner.saved, account.as_ref());
        if inner.saved.rejected.is_some() && block.is_none() && account.is_some() {
            inner.saved.rejected = None;
            inner.saved.blocked = None;
            dirty = true;
        }
        if fresh || inner.account != account || inner.enabled != settings.enabled {
            inner.generation += 1;
            inner.failures = 0;
            inner.retry_at = 0.0;
            inner.last_call = None;
            if inner.account != account {
                inner.done_day = None;
            }
        }
        inner.health = match block {
            Some(b) => Health::Blocked(b),
            None if inner.account != account || matches!(inner.health, Health::Blocked(_)) => {
                Health::Waiting
            }
            None => inner.health,
        };
        inner.account = account;
        inner.enabled = settings.enabled;
        if dirty {
            self.save(&inner);
        }
    }

    /// « Délier » : séries et blocage oubliés, fichier effacé.
    pub fn forget(&self) {
        let mut inner = self.lock();
        inner.saved = Saved::default();
        inner.generation += 1;
        inner.health = Health::Waiting;
        inner.done_day = None;
        self.save(&inner);
    }

    /// Le prochain relevé, s'il y en a un à faire maintenant (`today`, `minute` : la date et
    /// l'heure locales du Mac).
    fn next_job(
        inner: &mut Inner,
        today: NaiveDate,
        minute: u32,
        now: f64,
        gap: f64,
    ) -> Option<Job> {
        inner.account.as_ref()?;
        if !inner.enabled || matches!(inner.health, Health::Blocked(_)) {
            return None;
        }
        if inner.done_day == Some(today) {
            return None;
        }
        if inner.login_day == Some(today) && inner.logins >= MAX_LOGINS_PER_DAY {
            return None;
        }
        if let Some(last) = inner.last_call {
            if now >= last && now - last < gap {
                return None;
            }
        }
        // Une horloge qui recule ne bloque rien.
        if now < inner.retry_at && now >= inner.retry_at - RETRY_MAX_S {
            return None;
        }
        let s = &mut inner.saved;
        // 1. À l'activation, quelle que soit l'heure : tout l'historique, par tranches, en remontant.
        if !s.backfill_done {
            let oldest = today - Days::days(HISTORY_DAYS);
            let mut until = s
                .backfill_until
                .as_deref()
                .and_then(conso::parse_date)
                .unwrap_or(today);
            let mut ranges = Vec::new();
            while until > oldest {
                let from = (until - Days::days(CHUNK_DAYS)).max(oldest);
                ranges.push((from, until));
                until = from;
            }
            if !ranges.is_empty() {
                return Some(Job {
                    ranges,
                    purpose: Purpose::Backfill,
                });
            }
            s.backfill_done = true;
        }
        // 2. Le relevé du jour : à l'heure du compte, dans la fenêtre, s'il manque la veille.
        let (first, _) = conso::slots(&s.point);
        if minute < first || minute >= conso::WINDOW_END {
            return None;
        }
        if s.day(today - Days::days(1)).is_some() {
            return None;
        }
        let from = s
            .last_day()
            .map(|d| d + Days::days(1))
            .unwrap_or(today)
            .min(today - Days::days(REFRESH_DAYS))
            .max(today - Days::days(CHUNK_DAYS));
        Some(Job {
            ranges: vec![(from, today)],
            purpose: Purpose::Refresh,
        })
    }

    /// Un relevé s'il est temps. Bloquant. `true` : une connexion est partie. Ne panique jamais.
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
            if inner.login_day != Some(today) {
                inner.login_day = Some(today);
                inner.logins = 0;
            }
            inner.logins = inner.logins.saturating_add(1);
            (job, account, inner.generation)
        };
        let pce = (!account.pce.is_empty()).then_some(account.pce.as_str());
        let result = self
            .api
            .fetch(&account.login, &account.password, pce, &job.ranges);
        self.record(generation, &account, &job, result, now, today);
        true
    }

    /// Note le résultat d'une session partie à la génération `generation` (jeté si les réglages ont
    /// changé entre-temps).
    fn record(
        &self,
        generation: u64,
        account: &Account,
        job: &Job,
        result: Result<Fetched, FetchError>,
        now: f64,
        today: NaiveDate,
    ) {
        let mut inner = self.lock();
        if inner.generation != generation || inner.account.as_ref() != Some(account) {
            return;
        }
        let before = inner.health;
        // L'erreur qui arrête la session (connexion ou relevé), et si tout est arrivé.
        let mut error = None;
        match result {
            Err(e) => error = Some(e),
            Ok(fetched) => {
                for (body, (from, _)) in fetched.bodies.into_iter().zip(&job.ranges) {
                    let body = match body {
                        Ok(b) => b,
                        Err(e) => {
                            error = Some(e);
                            break;
                        }
                    };
                    let Some(days) = parse_informatives(&body, &fetched.pce) else {
                        let why = "relevés d'une forme inattendue";
                        log::warn!("{}", readings_diagnostic(why, &body).line());
                        error = Some(FetchError::Unexpected(why));
                        break;
                    };
                    let kwh: Vec<_> = days.iter().map(|d| (d.date, d.kwh)).collect();
                    let m3: Vec<_> = days.iter().filter_map(|d| Some((d.date, d.m3?))).collect();
                    inner.saved.merge_daily(&kwh, today);
                    inner.saved.merge_volume(&m3, today);
                    inner.saved.last_ok = Some(now);
                    inner.health = Health::Ok;
                    inner.failures = 0;
                    if job.purpose == Purpose::Backfill {
                        if days.is_empty() && !inner.saved.daily.is_empty() {
                            // Plus rien avant : l'historique de GRDF s'arrête là.
                            inner.saved.backfill_done = true;
                            break;
                        }
                        inner.saved.backfill_until = Some(from.format("%Y-%m-%d").to_string());
                    }
                }
            }
        }
        match error {
            None => {
                if job.purpose == Purpose::Backfill {
                    inner.saved.backfill_done = true;
                }
                inner.done_day = Some(today);
            }
            Some(e) => match Block::of(e) {
                Some(block) => {
                    inner.health = Health::Blocked(block);
                    inner.saved.rejected = Some(account.fingerprint(block));
                    inner.saved.blocked = Some(block.key().to_string());
                }
                None => match e {
                    FetchError::Busy | FetchError::Unreachable => {
                        inner.failures = inner.failures.saturating_add(1);
                        inner.retry_at = now + backoff(inner.failures);
                        inner.health = Health::Offline;
                    }
                    FetchError::BadRequest if job.purpose == Purpose::Backfill => {
                        // Avant la mise en service du compteur : la reprise s'arrête là.
                        inner.saved.backfill_done = true;
                        inner.done_day = Some(today);
                    }
                    _ => {
                        // Rejouer ne changerait rien aujourd'hui.
                        inner.health = Health::BadReply;
                        inner.done_day = Some(today);
                    }
                },
            },
        }
        self.save(&inner);
        // Une ligne au journal seulement quand l'état change (jamais l'identifiant, le PCE, le
        // mot de passe ni une réponse de GRDF).
        if inner.health != before {
            match inner.health {
                Health::Ok => log::info!("gazpar : relevés reçus de GRDF"),
                Health::Offline => log::warn!(
                    "gazpar : GRDF ne répond pas, nouvel essai dans {} s (au plus {MAX_LOGINS_PER_DAY} connexions par jour)",
                    backoff(inner.failures) as u64
                ),
                Health::BadReply => log::warn!(
                    "gazpar : réponse inattendue de GRDF (page de connexion changée ?), nouvel essai demain"
                ),
                Health::Blocked(Block::Rejected) => log::warn!(
                    "gazpar : identifiant ou mot de passe refusés par GRDF, plus aucun appel tant qu'ils ne changent pas"
                ),
                Health::Blocked(Block::Verification) => log::warn!(
                    "gazpar : GRDF demande un CAPTCHA ou une vérification, plus aucun appel tant que les identifiants ne changent pas"
                ),
                Health::Blocked(Block::Pce) => log::warn!(
                    "gazpar : PCE inconnu de ce compte (ou à choisir), plus aucun appel tant qu'il ne change pas"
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
                Health::Blocked(Block::Rejected) => "rejected",
                Health::Blocked(Block::Verification) => "verification",
                Health::Blocked(Block::Pce) => "pce",
            }
        }
    }

    /// Ce que montre `GET /api/energy` (`today` : la date locale du Mac). Rien tant qu'elle est
    /// éteinte ou sans compte.
    pub fn gas_at(&self, enabled: bool, today: NaiveDate) -> Gas {
        let inner = self.lock();
        let state = Self::state(&inner, enabled);
        let shown = enabled && inner.account.is_some();
        let s = &inner.saved;
        let day = |date: NaiveDate| -> Option<Day> {
            Some(Day {
                date: date.format("%Y-%m-%d").to_string(),
                kwh: s.day(date)?,
                m3: s.volume_of(date),
            })
        };
        let yesterday = today - Days::days(1);
        Gas {
            enabled,
            state,
            yesterday: shown.then(|| day(yesterday)).flatten(),
            latest: shown.then(|| s.last_day().and_then(day)).flatten(),
            daily: if shown { s.daily.clone() } else { Vec::new() },
            volume: if shown { s.volume.clone() } else { Vec::new() },
            last_ok: if shown { s.last_ok } else { None },
            backfilling: shown && !s.backfill_done,
        }
    }

    pub fn gas(&self, enabled: bool) -> Gas {
        self.gas_at(enabled, chrono::Local::now().date_naive())
    }
}

impl Extension for Gazpar {
    /// Visible de tous les comptes : l'état, la veille, le dernier jour, le nombre de jours connus.
    /// Ni identifiant, ni mot de passe, ni PCE.
    fn status(&self, enabled: bool, _config: &Value) -> Value {
        let g = self.gas(enabled);
        json!({
            "state": g.state,
            "yesterday": g.yesterday,
            "latest": g.latest,
            "days": g.daily.len(),
            "last_ok": g.last_ok,
            "backfilling": g.backfilling,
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

    const LOGIN: &str = "personne@exemple.invalid";
    const PASSWORD_VALUE: &str = "MOT-DE-PASSE-SECRET";
    const PCE: &str = "01234567890123";

    const PAGE: &str = include_str!("fixtures/gazpar-connexion.html");
    const PAGE_ESCAPED: &str = include_str!("fixtures/gazpar-connexion-echappee.html");
    const IDENTIFY: &str = include_str!("fixtures/gazpar-identify.json");
    const IDENTIFY_CAPTCHA: &str = include_str!("fixtures/gazpar-identify-captcha.json");
    const IDENTIFY_CODE: &str = include_str!("fixtures/gazpar-identify-code.json");
    const ANSWER_OK: &str = include_str!("fixtures/gazpar-answer-ok.json");
    const ANSWER_REFUSED: &str = include_str!("fixtures/gazpar-answer-refuse.json");
    const PCE_LIST: &str = include_str!("fixtures/gazpar-pce.json");
    const INFORMATIVES: &str = include_str!("fixtures/gazpar-informatives.json");

    fn day(s: &str) -> NaiveDate {
        conso::parse_date(s).unwrap()
    }
    fn at(date: &str, h: u32, m: u32) -> NaiveDateTime {
        day(date).and_hms_opt(h, m, 0).unwrap()
    }
    fn secs(t: NaiveDateTime) -> f64 {
        t.and_utc().timestamp() as f64
    }

    // ---- analyse ----

    #[test]
    fn the_state_token_is_read_from_the_login_page() {
        assert_eq!(
            state_token(PAGE).as_deref(),
            Some("02.id.FICTIF-JETON-DETAT-0000")
        );
        assert_eq!(state_token("<html>pas de jeton</html>"), None);
        assert_eq!(state_token(r#""stateToken":"""#), None);
        assert_eq!(
            state_token(r#""stateToken":"a\x22b""#),
            None,
            "un guillemet échappé"
        );
        assert_eq!(state_token(r#""stateToken": "abc def""#), None);
        assert_eq!(state_token(r#""stateToken":"abc\x2"#), None);
    }

    #[test]
    fn a_long_state_token_like_grdf_s_is_read() {
        // Le vrai jeton de GRDF fait près de 4 700 caractères, ses `-` écrits `\x2D`.
        let raw = "02.id.".to_string() + &"aB3\\x2D_".repeat(1000);
        let html =
            format!(r#"<script>var oktaData = {{"signIn":{{"stateToken":"{raw}"}}}};</script>"#);
        let t = state_token(&html).expect("jeton long lu");
        assert!(t.len() > 4096 && !t.contains('\\') && t.contains("aB3-_"));
    }

    #[test]
    fn the_state_token_skips_empty_occurrences_and_reads_unicode_escapes() {
        let page = r#"{"stateToken": null, "x": 1}
            var oktaData = {"signIn":{"stateToken":"02.id.A\u002DB\x2DC"}};"#;
        assert_eq!(state_token(page).as_deref(), Some("02.id.A-B-C"));
        assert_eq!(state_token(r#""stateToken":"a\u00"#), None);
        assert_eq!(state_token(r#""stateToken":"a\u0022b""#), None);
    }

    #[test]
    fn the_state_token_is_read_in_every_plausible_form() {
        const T: &str = "02.id.A-B-C";
        // `\u0022` (un guillemet échappé en Unicode), écrit en deux morceaux.
        let u22 = ["\\", "u0022"].concat();
        let unicode = format!("{{{u22}stateToken{u22} : {u22}02.id.A-B-C{u22}}}");
        // Comme pygazpar : une valeur vide ou illisible plus haut ne compte pas.
        for page in [
            r#"{"stateToken":""} {"stateToken":"02.id.A\x2DB\x2DC"}"#,
            r#""stateToken":"bad value" "stateToken":"02.id.A-B-C""#,
            // Clé et valeur aux guillemets échappés (configuration écrite dans une chaîne).
            r#"JSON.parse("{\"stateToken\":\"02.id.A\\x2DB\\x2DC\"}")"#,
            r#"JSON.parse('{\x22stateToken\x22:\x2202.id.A\x2DB\x2DC\x22}')"#,
            &unicode,
            r#"<div data-config="{&quot;stateToken&quot;:&quot;02.id.A-B-C&quot;}">"#,
            r#"<div data-config="{&#34;stateToken&#34;:&#34;02.id.A-B-C&#34;}">"#,
            // Guillemets simples, clé JavaScript nue.
            r#"{'stateToken': '02.id.A-B-C'}"#,
            r#"var c = { stateToken: "02.id.A-B-C" };"#,
            // En dernier recours, dans une adresse ; une autre clé qui le contient ne compte pas.
            r#"{"oktaStateToken":"x","stateTokenExpiry":"y"} <a href="/x?a=1&stateToken=02.id.A-B-C">"#,
        ] {
            assert_eq!(state_token(page).as_deref(), Some(T), "{page}");
        }
        // Une valeur entre guillemets passe avant une adresse plus haut.
        assert_eq!(
            state_token(r#"<a href="?stateToken=02.id.URL"> {"stateToken":"02.id.JSON"}"#)
                .as_deref(),
            Some("02.id.JSON")
        );
        // Plus de liste fermée de caractères (comme pygazpar) : `+ / =`, et `\/` dé-échappé.
        assert_eq!(
            state_token(r#""stateToken":"02.id.a+b\/c=""#).as_deref(),
            Some("02.id.a+b/c=")
        );
        // Toujours refusés : espace, guillemet, `\` restant, `<`, non ASCII, échappement inconnu.
        for odd in [
            r#""stateToken":"a b""#,
            r#""stateToken":"a\x22b""#,
            r#""stateToken":"a\x5Cb""#,
            r#""stateToken":"a<b""#,
            r#""stateToken":"aé""#,
            r#""stateToken":"a\nb""#,
        ] {
            assert_eq!(state_token(odd), None, "{odd}");
        }
    }

    #[test]
    fn the_login_token_falls_back_to_a_state_handle_and_says_why_it_failed() {
        assert_eq!(
            login_token(PAGE).as_deref(),
            Ok("02.id.FICTIF-JETON-DETAT-0000")
        );
        assert_eq!(
            login_token(PAGE_ESCAPED).as_deref(),
            Ok("02.id.FICTIF-JETON-DETAT-0000")
        );
        assert_eq!(
            login_token(r#"{"stateToken":null,"stateHandle":"02.id.H-1"}"#).as_deref(),
            Ok("02.id.H-1")
        );
        assert_eq!(
            login_token(r#"{"stateToken":"02.id.T","stateHandle":"02.id.H"}"#).as_deref(),
            Ok("02.id.T"),
            "le stateToken d'abord, comme pygazpar"
        );
        for (page, why) in [
            ("<html>rien</html>", "stateToken absent de la page"),
            (r#"{"stateToken":"a b"}"#, "valeur à caractère inattendu"),
            (r#"{"stateToken":""}"#, "valeur vide"),
            (r#"{"stateToken": null}"#, "sans valeur entre guillemets"),
            ("if (signIn.stateToken) go();", "mot sans « : »"),
        ] {
            let got = login_token(page).unwrap_err();
            assert!(got.contains(why), "{page} : {got}");
        }
    }

    #[test]
    fn page_clues_name_forms_and_markers_never_values() {
        let page = format!(
            r#"<form><noscript>x</noscript><script>
            var cfg = {{"stateToken": null, "stateToken":"{STATE_TOKEN} {PASSWORD_VALUE}",
              "interactionHandle":"{CODE_SECRET}", "user":"{LOGIN}"}};
            fetch("/idp/idx/introspect"); if (signIn.stateToken) {{}}
            </script>"#
        );
        let clues = page_clues(&page);
        assert_eq!(
            clues,
            "stateToken ×3 (sans chaîne (null ?), caractère inattendu, sans « : »), \
             stateHandle ×0, repères [interactionHandle, introspect, <form, <noscript]"
        );
        assert_clean(&clues);
    }

    // ---- diagnostic ----

    const COOKIE_SECRET: &str = "COOKIE-SECRET-4242";
    const STATE_TOKEN: &str = "FICTIF-JETON-DETAT-0000";
    const STATE_HANDLE: &str = "FICTIF-ETAT-APRES-IDENTIFIANT";
    const FINAL_TOKEN: &str = "FICTIF-ETAT-FINAL";
    const CODE_SECRET: &str = "CODE-OAUTH-SECRET";

    fn reply(status: u16, ct: &str, body: &str) -> crate::curl::Reply {
        crate::curl::Reply {
            status,
            cookies: Vec::new(),
            body: body.as_bytes().to_vec(),
            location: None,
            set_cookies: Vec::new(),
            content_type: (!ct.is_empty()).then(|| ct.to_string()),
        }
    }

    fn moved(to: &str, cookie: Option<&str>) -> crate::curl::Reply {
        let mut r = reply(302, "text/html; charset=utf-8", "");
        r.location = Some(to.to_string());
        r.set_cookies = cookie.map(|c| vec![c.to_string()]).unwrap_or_default();
        r
    }

    /// Le parcours complet, réponse par réponse : `(méthode, début de l'adresse, réponse)`.
    fn journey() -> Script {
        let authorize = format!(
            "https://connexion.grdf.fr/oauth2/default/v1/authorize?client_id=x&state={STATE_TOKEN}"
        );
        let mut page = reply(200, "text/html;charset=utf-8", PAGE);
        page.set_cookies = vec![format!("JSESSIONID={COOKIE_SECRET}; Path=/; Secure")];
        let home = format!("https://monespace.grdf.fr/_codexch?code={CODE_SECRET}");
        vec![
            (
                "GET",
                START_URL.to_string(),
                moved(
                    &authorize,
                    Some(&format!("auth_nonce={COOKIE_SECRET}; Path=/")),
                ),
            ),
            ("GET", authorize, page),
            (
                "POST",
                IDENTIFY_URL.to_string(),
                reply(200, "application/json; okta-version=1.0.0", IDENTIFY),
            ),
            (
                "POST",
                ANSWER_URL.to_string(),
                reply(200, "application/json", ANSWER_OK),
            ),
            (
                "GET",
                "https://connexion.grdf.fr/login/token/redirect".to_string(),
                moved(&home, None),
            ),
            (
                "GET",
                home,
                moved(
                    "/",
                    Some(&format!("auth_token={COOKIE_SECRET}; Path=/; HttpOnly")),
                ),
            ),
            (
                "GET",
                START_URL.to_string(),
                reply(200, "text/html", "<html></html>"),
            ),
            (
                "GET",
                format!("{API}?details=false"),
                reply(200, "application/json", PCE_LIST),
            ),
            (
                "GET",
                format!("{API}/consommation/informatives"),
                reply(200, "application/json", INFORMATIVES),
            ),
        ]
    }

    /// Les réponses prévues : `(méthode, début de l'adresse, réponse)`.
    type Script = Vec<(&'static str, String, crate::curl::Reply)>;

    type Sent = Vec<(String, String, Vec<String>, Option<String>)>;

    /// Joue une session sur ces réponses : le résultat, les lignes de diagnostic et les envois.
    fn play(script: Script) -> (Result<Fetched, FetchError>, Vec<String>, Sent) {
        let mut script = std::collections::VecDeque::from(script);
        let mut sent: Sent = Vec::new();
        let mut send = |method: &str, url: &str, headers: &[String], body: Option<&str>| {
            sent.push((
                method.to_string(),
                url.to_string(),
                headers.to_vec(),
                body.map(str::to_string),
            ));
            let (m, start, r) = script.pop_front().ok_or(FetchError::Unreachable)?;
            assert_eq!(m, method, "{url}");
            assert!(url.starts_with(&start), "{url} / {start}");
            Ok(r)
        };
        let ranges = [(day("2026-12-01"), day("2026-12-08"))];
        let (result, notes) = fetch_with(&mut send, LOGIN, PASSWORD_VALUE, None, &ranges);
        (result, notes, sent)
    }

    /// Le parcours, la réponse `at` remplacée (et la suite retirée).
    fn failing_at(at: usize, r: crate::curl::Reply) -> Script {
        let mut j = journey();
        j.truncate(at + 1);
        j[at].2 = r;
        j
    }

    fn assert_clean(line: &str) {
        for secret in [
            LOGIN,
            "personne",
            PASSWORD_VALUE,
            "SECRET",
            PCE,
            STATE_TOKEN,
            STATE_HANDLE,
            FINAL_TOKEN,
            "FICTIF",
            COOKIE_SECRET,
            CODE_SECRET,
            "idp/idx",
        ] {
            assert!(!line.contains(secret), "« {secret} » dans : {line}");
        }
        assert!(
            !line.contains("https://") && !line.contains("http://"),
            "{line}"
        );
    }

    #[test]
    fn a_whole_session_follows_the_login_and_logs_nothing() {
        let (result, notes, sent) = play(journey());
        let fetched = result.unwrap();
        assert_eq!(fetched.pce, PCE);
        assert!(fetched.bodies[0].is_ok());
        assert!(notes.is_empty(), "{notes:?}");
        // Okta : le JSON avec la version de l'API d'Okta, comme pygazpar.
        for (method, url, headers, body) in &sent {
            if method == "POST" {
                assert!(url.starts_with("https://connexion.grdf.fr/idp/idx/"));
                assert!(headers.contains(&OKTA_ACCEPT.to_string()), "{headers:?}");
                assert!(headers.contains(&"Content-Type: application/json".to_string()));
                assert!(body.as_deref().unwrap().contains("stateHandle"));
            }
        }
        // Le jeton de la page part dé-échappé ; le cookie de session revient à l'API seulement.
        assert!(sent[2]
            .3
            .as_deref()
            .unwrap()
            .contains("02.id.FICTIF-JETON-DETAT-0000"));
        let api = &sent[7];
        let cookie = api.2.iter().find(|h| h.starts_with("Cookie: ")).unwrap();
        assert!(cookie.contains("auth_token=") && cookie.contains("auth_nonce="));
        assert!(
            !cookie.contains("JSESSIONID"),
            "cookie de connexion.grdf.fr : {cookie}"
        );
        // `ln` (l'identifiant) seulement après la page de connexion, comme pygazpar.
        let has_ln = |i: usize| sent[i].2.iter().any(|h| h.contains("ln="));
        assert!(!has_ln(0) && !has_ln(1), "{:?}", &sent[..2]);
        assert!(has_ln(2), "{:?}", sent[2].2);
    }

    #[test]
    fn a_login_page_with_an_escaped_configuration_still_logs_in() {
        let mut script = journey();
        script[1].2.body = PAGE_ESCAPED.as_bytes().to_vec();
        let (result, notes, sent) = play(script);
        assert_eq!(result.unwrap().pce, PCE);
        assert!(notes.is_empty(), "{notes:?}");
        let identify: Value = serde_json::from_str(sent[2].3.as_deref().unwrap()).unwrap();
        assert_eq!(identify["stateHandle"], "02.id.FICTIF-JETON-DETAT-0000");
        assert_eq!(identify["identifier"], LOGIN);
    }

    /// Une session qui échoue à chaque étape : une ligne de diagnostic, avec l'étape, le statut,
    /// l'hôte et le type, et aucun secret.
    #[test]
    fn every_unexpected_reply_gets_one_clean_diagnostic_line() {
        let refused_identify = format!(
            r#"{{"stateHandle":"02.id.{STATE_HANDLE}","user":{{"value":{{"identifier":"{LOGIN}"}}}},
            "remediation":{{"value":[{{"name":"redirect-idp","href":"https://connexion.grdf.fr/sso/idps/x?stateToken={STATE_TOKEN}"}}]}},
            "messages":{{"value":[{{"message":"Bonjour {LOGIN}","i18n":{{"key":"idx.unknown.thing"}}}}]}}}}"#
        );
        let away = ANSWER_OK.replace("https://connexion.grdf.fr", "https://grdf.okta-emea.com");
        let pce_keyed = format!(r#"{{"{PCE}":{{"idObject":"{PCE}"}},"GI123456":1}}"#);
        // Une réponse qui renverrait le mot de passe et le jeton : ni l'un ni l'autre au journal.
        let echoed = format!(
            r#"{{"debug":{{"passcode":"{PASSWORD_VALUE}","login":"{LOGIN}"}},"stateHandle":"02.id.{STATE_HANDLE}"}}"#
        );
        let mut no_location = moved("x", None);
        no_location.location = None;
        let cases: Vec<(Step, Script, &[&str])> = vec![
            (
                Step::Home,
                failing_at(0, reply(403, "text/html", "<html>Accès refusé</html>")),
                &[
                    "HTTP 403",
                    "hôte monespace.grdf.fr",
                    "type text/html",
                    BAD_STATUS,
                ],
            ),
            (
                Step::Home,
                failing_at(
                    0,
                    moved(
                        &format!("https://grdf.okta-emea.com/x?stateToken={STATE_TOKEN}&p={PASSWORD_VALUE}"),
                        None,
                    ),
                ),
                &["HTTP 302", "vers l'hôte grdf.okta-emea.com", "hors de"],
            ),
            (
                Step::StateToken,
                failing_at(
                    1,
                    reply(200, "text/html", "<html>Activez JavaScript</html>"),
                ),
                &[
                    "stateToken absent",
                    "HTTP 200",
                    "hôte connexion.grdf.fr",
                    "après 1 redirection",
                    "page : stateToken ×0, stateHandle ×0, repères []",
                ],
            ),
            (
                // Le cas du serveur de production : le mot est là, sans valeur lisible. Le
                // diagnostic dit la forme, jamais la valeur (ici pleine de faux secrets).
                Step::StateToken,
                failing_at(
                    1,
                    reply(
                        200,
                        "text/html",
                        &format!(
                            r#"<noscript>x</noscript><script>var c = {{"stateToken": null,
                            "stateToken":"{STATE_TOKEN} {PASSWORD_VALUE} {LOGIN}",
                            "interactionHandle":"{CODE_SECRET}", "pce":"{PCE}"}};
                            fetch("/idp/idx/introspect");</script>"#
                        ),
                    ),
                ),
                &[
                    "stateToken illisible : valeur à caractère inattendu",
                    "HTTP 200",
                    "type text/html",
                    "corps non JSON (HTML ?)",
                    "après 1 redirection",
                    "page : stateToken ×2 (sans chaîne (null ?), caractère inattendu), \
                     stateHandle ×0, repères [interactionHandle, introspect, <noscript]",
                ],
            ),
            (
                Step::Identify,
                failing_at(2, reply(200, "application/json", &refused_identify)),
                &[
                    "pas d'étape challenge-authenticator",
                    "type application/json",
                    "JSON {messages, remediation, stateHandle, user}",
                    "codes Okta [redirect-idp, idx.unknown.thing]",
                ],
            ),
            (
                Step::Identify,
                failing_at(
                    2,
                    reply(
                        400,
                        "application/ion+json",
                        r#"{"messages":{"value":[{"i18n":{"key":"errors.E0000001"}}]}}"#,
                    ),
                ),
                &[
                    BAD_STATUS,
                    "HTTP 400",
                    "type application/ion+json",
                    "errors.E0000001",
                ],
            ),
            (
                Step::Identify,
                failing_at(2, reply(200, "text/html", "<html>maintenance</html>")),
                &[NOT_JSON, "corps non JSON (HTML ?)"],
            ),
            (
                Step::Answer,
                failing_at(3, reply(200, "application/json", away.as_str())),
                &["success.href hors de", "vers l'hôte grdf.okta-emea.com"],
            ),
            (
                Step::Answer,
                failing_at(3, reply(200, "application/json", &echoed)),
                &[
                    "ni success.href ni étape suivante",
                    "JSON {debug, stateHandle}",
                ],
            ),
            (
                Step::Redirects,
                failing_at(4, no_location),
                &[
                    "redirection sans Location",
                    "HTTP 302",
                    "hôte connexion.grdf.fr",
                ],
            ),
            (
                Step::SessionCookie,
                {
                    let mut j = failing_at(
                        5,
                        moved(
                            &format!("https://connexion.grdf.fr/login?fromURI={CODE_SECRET}"),
                            None,
                        ),
                    );
                    j.push((
                        "GET",
                        "https://connexion.grdf.fr/login".into(),
                        reply(200, "text/html", "<html>connexion</html>"),
                    ));
                    j
                },
                &[
                    "connexion finie hors de monespace.grdf.fr",
                    "hôte connexion.grdf.fr",
                    "après 2 redirection(s)",
                    "1 cookie(s) de GRDF pour monespace.grdf.fr",
                ],
            ),
            (
                Step::PceList,
                failing_at(7, reply(200, "application/json", &pce_keyed)),
                &[
                    "liste des PCE d'une forme inattendue",
                    "JSON {<masqué>}",
                    "2 cookie(s) de GRDF",
                ],
            ),
            (
                Step::PceList,
                failing_at(
                    7,
                    moved(
                        &format!(
                            "https://connexion.grdf.fr/oauth2/v1/authorize?state={STATE_TOKEN}"
                        ),
                        None,
                    ),
                )
                .into_iter()
                .chain([(
                    "GET",
                    "https://connexion.grdf.fr/oauth2".to_string(),
                    reply(200, "text/html", PAGE),
                )])
                .collect(),
                &[
                    "renvoyé hors de l'API",
                    "hôte connexion.grdf.fr",
                    "après 1 redirection",
                ],
            ),
            (
                Step::Readings,
                failing_at(
                    8,
                    reply(
                        401,
                        "application/json",
                        &format!(r#"{{"code":401,"pce":"{PCE}"}}"#),
                    ),
                ),
                &[
                    BAD_STATUS,
                    "HTTP 401",
                    "hôte monespace.grdf.fr",
                    "JSON {code, pce}",
                ],
            ),
        ];
        for (step, script, wanted) in cases {
            let (result, notes, _) = play(script);
            let failed = match result {
                Err(e) => Some(e),
                Ok(f) => f.bodies.into_iter().find_map(Result::err),
            };
            assert!(
                matches!(failed, Some(FetchError::Unexpected(_))),
                "{step:?} : {failed:?}"
            );
            assert_eq!(notes.len(), 1, "{step:?} : {notes:?}");
            let line = &notes[0];
            assert!(
                line.contains(&format!("étape « {} »", step.label())),
                "{line}"
            );
            for w in wanted {
                assert!(line.contains(w), "{step:?} : « {w} » absent de : {line}");
            }
            assert_clean(line);
        }
    }

    #[test]
    fn unreadable_readings_are_diagnosed_without_the_pce() {
        let body = format!(r#"{{"{PCE}":{{"releves":3}},"idPce":"{PCE}"}}"#);
        let line = readings_diagnostic("relevés d'une forme inattendue", body.as_bytes()).line();
        assert!(
            line.contains("étape « relevés »") && line.contains("JSON {<masqué>, idPce}"),
            "{line}"
        );
        assert_clean(&line);
        // Ni une clé faite d'un PCE d'ancien compteur, ni une adresse, ni une suite de chiffres.
        for key in [
            "GI123456",
            "gi123456",
            "personne@exemple.invalid",
            "123456789",
            "a12345678",
        ] {
            assert_eq!(log_name(key), None, "{key}");
        }
        for key in [
            "errors.E0000004",
            "challenge-authenticator",
            "stateHandle",
            "$schema",
        ] {
            assert_eq!(log_name(key), Some(key));
        }
        assert_eq!(log_host("https://u:p@grdf.fr/"), "?");
        assert_eq!(
            log_host("http://Connexion.GRDF.fr:443/a?b"),
            "connexion.grdf.fr"
        );
        assert_eq!(log_host("/relatif"), "?");
        assert_eq!(
            log_media_type("application/json; okta-version=1.0.0"),
            "application/json"
        );
        assert_eq!(log_media_type("text/html\"><script>"), "?");
    }

    #[test]
    fn the_identify_step_is_classified() {
        let (handle, href) = read_identify(200, IDENTIFY.as_bytes()).unwrap();
        assert_eq!(handle, "02.id.FICTIF-ETAT-APRES-IDENTIFIANT");
        assert_eq!(href, ANSWER_URL);
        assert_eq!(
            read_identify(200, IDENTIFY_CAPTCHA.as_bytes()),
            Err(FetchError::Verification)
        );
        assert_eq!(
            read_identify(200, IDENTIFY_CODE.as_bytes()),
            Err(FetchError::Verification),
            "un code par e-mail"
        );
        assert_eq!(read_identify(503, b""), Err(FetchError::Busy));
        assert_eq!(read_identify(429, b"{}"), Err(FetchError::Busy));
        assert_eq!(read_identify(403, b"{}"), Err(FetchError::Verification));
        assert_eq!(read_identify(401, b"{}"), Err(FetchError::Rejected));
        assert_eq!(
            read_identify(200, b"<html>"),
            Err(FetchError::Unexpected(NOT_JSON))
        );
        assert!(matches!(
            read_identify(200, b"{}"),
            Err(FetchError::Unexpected(_))
        ));
        // Sans `stateHandle` au premier niveau, celui du formulaire.
        let mut v: Value = serde_json::from_str(IDENTIFY).unwrap();
        v.as_object_mut().unwrap().remove("stateHandle");
        let body = serde_json::to_vec(&v).unwrap();
        assert_eq!(
            read_identify(200, &body).unwrap().0,
            "02.id.FICTIF-ETAT-APRES-IDENTIFIANT"
        );
        // Une adresse hors de GRDF pour le mot de passe n'est jamais suivie.
        let odd = IDENTIFY.replace(
            "https://connexion.grdf.fr/idp/idx/challenge/answer",
            "https://ailleurs.invalid/answer",
        );
        assert_eq!(read_identify(200, odd.as_bytes()).unwrap().1, ANSWER_URL);
        // `"captcha": null` n'est pas un CAPTCHA.
        let null = IDENTIFY.replacen('{', "{\"captcha\": null,", 1);
        assert!(read_identify(200, null.as_bytes()).is_ok());
    }

    #[test]
    fn the_password_step_is_classified() {
        assert_eq!(
            read_answer(200, ANSWER_OK.as_bytes()).unwrap(),
            "https://connexion.grdf.fr/login/token/redirect?stateToken=02.id.FICTIF-ETAT-FINAL"
        );
        assert_eq!(
            read_answer(401, ANSWER_REFUSED.as_bytes()),
            Err(FetchError::Rejected)
        );
        assert_eq!(read_answer(400, b"pas du json"), Err(FetchError::Rejected));
        assert_eq!(read_answer(502, b""), Err(FetchError::Busy));
        assert_eq!(
            read_answer(200, IDENTIFY_CODE.as_bytes()),
            Err(FetchError::Verification),
            "une étape de plus demandée"
        );
        assert_eq!(
            read_answer(401, IDENTIFY_CAPTCHA.as_bytes()),
            Err(FetchError::Verification)
        );
        let away = ANSWER_OK.replace(
            "https://connexion.grdf.fr",
            "https://grdf.fr.ailleurs.invalid",
        );
        assert!(matches!(
            read_answer(200, away.as_bytes()),
            Err(FetchError::Unexpected(_))
        ));
        assert!(matches!(
            read_answer(200, b"{}"),
            Err(FetchError::Unexpected(_))
        ));
    }

    #[test]
    fn api_replies_are_classified() {
        let api = "https://monespace.grdf.fr/api/e-conso/pce/consommation/informatives?x=1";
        assert_eq!(read_api(200, b" {\"a\":1}", api).unwrap(), b" {\"a\":1}");
        assert_eq!(read_api(200, b"[]", api).unwrap(), b"[]");
        assert_eq!(
            read_api(200, b"<!DOCTYPE html>", api),
            Err(FetchError::Busy)
        );
        assert_eq!(read_api(400, b"{}", api), Err(FetchError::BadRequest));
        assert_eq!(read_api(403, b"{}", api), Err(FetchError::UnknownPce));
        assert_eq!(read_api(500, b"", api), Err(FetchError::Busy));
        assert_eq!(
            read_api(302, b"", api),
            Err(FetchError::Unexpected(BAD_STATUS))
        );
        // Renvoyé vers la page de connexion juste après s'être connecté : la session n'a pas pris.
        let login = "https://connexion.grdf.fr/oauth2/x/v1/authorize?state=1";
        assert!(matches!(
            read_api(200, b"<html>", login),
            Err(FetchError::Unexpected(_))
        ));
        assert!(matches!(
            read_api(200, b"{}", "https://monespace.grdf.fr/"),
            Err(FetchError::Unexpected(_))
        ));
        // La connexion finit sur l'espace client, pas sur la page de connexion.
        assert_eq!(read_login_end(200, "https://monespace.grdf.fr/"), Ok(()));
        assert!(matches!(
            read_login_end(200, login),
            Err(FetchError::Unexpected(_))
        ));
        assert_eq!(
            read_login_end(503, "https://monespace.grdf.fr/"),
            Err(FetchError::Busy)
        );
        assert_eq!(
            read_login_end(401, "https://monespace.grdf.fr/"),
            Err(FetchError::Unexpected(BAD_STATUS))
        );
    }

    #[test]
    fn the_pce_is_read_and_chosen() {
        let list = parse_pce_list(PCE_LIST.as_bytes()).unwrap();
        assert_eq!(list, vec![PCE.to_string()]);
        assert_eq!(choose_pce(None, &list).unwrap(), PCE);
        assert_eq!(choose_pce(Some("GI123456"), &list).unwrap(), "GI123456");
        assert_eq!(choose_pce(None, &[]), Err(FetchError::UnknownPce));
        let two = vec![PCE.to_string(), "99999999999999".to_string()];
        assert_eq!(choose_pce(None, &two), Err(FetchError::UnknownPce));
        assert_eq!(parse_pce_list(b"{}"), None);
        assert_eq!(
            parse_pce_list(br#"[{"idObject":"123"},{"x":1},3]"#),
            Some(vec![])
        );
    }

    #[test]
    fn daily_readings_keep_kwh_and_m3() {
        let days = parse_informatives(INFORMATIVES.as_bytes(), PCE).unwrap();
        // « Absence de données », un relevé d'un mois (publié) et 9 000 kWh sont écartés ;
        // sans `journeeGaziere`, la date de début d'un relevé d'un jour ; « 78,5 » est lu.
        assert_eq!(
            days,
            vec![
                GasDay {
                    date: day("2026-12-03"),
                    kwh: 67.0,
                    m3: Some(6.0)
                },
                GasDay {
                    date: day("2026-12-05"),
                    kwh: 89.0,
                    m3: Some(8.0)
                },
                GasDay {
                    date: day("2026-12-06"),
                    kwh: 78.5,
                    m3: Some(7.0)
                },
            ]
        );
        // Sans énergie, volume × coefficient ; sans volume, l'énergie seule.
        let derived = br#"{"01234567890123":{"releves":[
            {"journeeGaziere":"2026-12-01","volumeBrutConsomme":5,"coeffConversion":11.2},
            {"journeeGaziere":"2026-12-02","energieConsomme":40}]}}"#;
        assert_eq!(
            parse_informatives(derived, PCE).unwrap(),
            vec![
                GasDay {
                    date: day("2026-12-01"),
                    kwh: 56.0,
                    m3: Some(5.0)
                },
                GasDay {
                    date: day("2026-12-02"),
                    kwh: 40.0,
                    m3: None
                },
            ]
        );
        // Un autre PCE, une forme inconnue : `None` (jamais deviné) ; une liste vide est valide.
        assert_eq!(
            parse_informatives(INFORMATIVES.as_bytes(), "99999999999999"),
            None
        );
        for bad in [
            &b"<html>"[..],
            b"",
            b"[]",
            b"{}",
            b"null",
            br#"{"01234567890123":{"releves":3}}"#,
        ] {
            assert!(
                parse_informatives(bad, PCE).is_none(),
                "{:?}",
                String::from_utf8_lossy(bad)
            );
        }
        assert_eq!(
            parse_informatives(br#"{"x":{"idPce":"01234567890123","releves":[]}}"#, PCE),
            Some(vec![])
        );
        let odd = br#"{"01234567890123":{"releves":[3,{"journeeGaziere":"hier","energieConsomme":1},{"journeeGaziere":"2026-12-01","energieConsomme":{"a":1}}]}}"#;
        assert_eq!(parse_informatives(odd, PCE), Some(vec![]));
    }

    #[test]
    fn redirects_stay_at_grdf_over_https() {
        assert!(allowed("https://monespace.grdf.fr/"));
        assert!(allowed(
            "https://connexion.grdf.fr/oauth2/x/v1/authorize?a=1"
        ));
        assert!(allowed("https://grdf.fr"));
        for bad in [
            "http://monespace.grdf.fr/",
            "https://monespace.grdf.fr.ailleurs.invalid/",
            "https://grdf.fr@ailleurs.invalid/",
            "https://monespace.grdf.fr:8443/",
            "https://ailleursgrdf.fr/",
            "https://monespace.grdf.fr/a b",
            "file:///etc/passwd",
        ] {
            assert!(!allowed(bad), "{bad}");
        }
        let base = "https://connexion.grdf.fr/oauth2/v1/authorize?x=1";
        assert_eq!(
            resolve(base, "/_codexch?code=1").unwrap(),
            "https://connexion.grdf.fr/_codexch?code=1"
        );
        assert_eq!(
            resolve(base, "https://monespace.grdf.fr/").unwrap(),
            "https://monespace.grdf.fr/"
        );
        assert_eq!(
            resolve(base, "//monespace.grdf.fr/a").unwrap(),
            "https://monespace.grdf.fr/a"
        );
        assert_eq!(
            resolve(base, "suite").unwrap(),
            "https://connexion.grdf.fr/oauth2/v1/suite"
        );
        assert_eq!(
            resolve(base, "?y=2").unwrap(),
            "https://connexion.grdf.fr/oauth2/v1/authorize?y=2"
        );
        assert_eq!(
            resolve("https://monespace.grdf.fr", "a").unwrap(),
            "https://monespace.grdf.fr/a"
        );
        assert_eq!(
            informatives_url(PCE, day("2025-12-08"), day("2026-12-08")).unwrap(),
            "https://monespace.grdf.fr/api/e-conso/pce/consommation/informatives?dateDebut=2025-12-08&dateFin=2026-12-08&pceList%5B%5D=01234567890123"
        );
        assert_eq!(
            informatives_url("12&x=1", day("2026-01-01"), day("2026-01-02")),
            None
        );
    }

    #[test]
    fn cookies_go_back_only_where_they_belong() {
        let mut jar = Jar::default();
        jar.store(
            "monespace.grdf.fr",
            "auth_nonce=abc; Path=/; Secure; HttpOnly",
        );
        jar.store("connexion.grdf.fr", "JSESSIONID=s1; Path=/");
        jar.store("connexion.grdf.fr", "DT=d1; Domain=.grdf.fr; Path=/");
        jar.store("connexion.grdf.fr", "pirate=1; Domain=ailleurs.invalid");
        jar.store("connexion.grdf.fr", "vide=; Path=/");
        jar.set_for_grdf("ln", LOGIN);
        assert_eq!(
            jar.header("monespace.grdf.fr").unwrap(),
            format!("Cookie: auth_nonce=abc; DT=d1; ln={LOGIN}")
        );
        assert_eq!(
            jar.header("connexion.grdf.fr").unwrap(),
            format!("Cookie: JSESSIONID=s1; DT=d1; ln={LOGIN}")
        );
        // Remplacé, puis effacé.
        jar.store("connexion.grdf.fr", "JSESSIONID=s2");
        assert!(jar
            .header("connexion.grdf.fr")
            .unwrap()
            .contains("JSESSIONID=s2"));
        jar.store(
            "connexion.grdf.fr",
            "JSESSIONID=x; Expires=Thu, 01 Jan 1970 00:00:00 GMT",
        );
        jar.store("connexion.grdf.fr", "DT=x; Domain=grdf.fr; Max-Age=0");
        assert_eq!(
            jar.header("connexion.grdf.fr").unwrap(),
            format!("Cookie: ln={LOGIN}")
        );
        assert_eq!(jar.header("ailleurs.invalid"), None);
        // Un identifiant qui casserait l'en-tête ne part pas en cookie.
        let mut other = Jar::default();
        other.set_for_grdf("ln", "a;b");
        assert_eq!(other.header("monespace.grdf.fr"), None);
    }

    #[test]
    fn config_is_checked_and_private() {
        assert_eq!(
            normalize(&json!({})).unwrap(),
            json!({"login": "", "pce": ""})
        );
        assert_eq!(
            normalize(&json!({"login": "  a@b.fr ", "pce": "0123 4567 8901 23"})).unwrap(),
            json!({"login": "a@b.fr", "pce": PCE})
        );
        assert_eq!(
            normalize(&json!({"pce": "gi123456"})).unwrap()["pce"],
            "GI123456"
        );
        for bad in [
            json!({"pce": "123"}),
            json!({"pce": "GI12345"}),
            json!({"login": "a\nb"}),
            json!({"login": 3}),
            json!({"autre": 1}),
            json!("x"),
        ] {
            assert!(normalize(&bad).is_err(), "{bad}");
        }
        assert_eq!(DESCRIPTOR.private_config, &["login", "pce"]);
        assert_eq!(DESCRIPTOR.secrets[0].key, PASSWORD);
        let mut update = super::super::Update {
            config: Some(json!({"login": "autre@b.fr", "pce": ""})),
            ..Default::default()
        };
        guard_login_change(&mut update, &json!({"login": "a@b.fr", "pce": ""}));
        assert_eq!(update.secrets.get(PASSWORD), Some(&None));
        let mut same = super::super::Update {
            config: Some(json!({"login": "a@b.fr", "pce": PCE})),
            ..Default::default()
        };
        guard_login_change(&mut same, &json!({"login": "a@b.fr", "pce": ""}));
        assert!(
            same.secrets.is_empty(),
            "un autre PCE garde le mot de passe"
        );
    }

    // ---- planification ----

    /// Rend, dans l'ordre, les résultats prévus ; la démonstration ensuite. Note chaque session.
    #[derive(Default)]
    struct Fake {
        calls: Mutex<Vec<Vec<(NaiveDate, NaiveDate)>>>,
        script: Mutex<Vec<Result<Fetched, FetchError>>>,
        count: AtomicUsize,
    }
    impl Fake {
        fn then(&self, r: Result<Fetched, FetchError>) {
            self.script.lock().unwrap().push(r);
        }
        fn calls(&self) -> Vec<Vec<(NaiveDate, NaiveDate)>> {
            self.calls.lock().unwrap().clone()
        }
        fn n(&self) -> usize {
            self.count.load(Ordering::SeqCst)
        }
    }
    impl GazparApi for Fake {
        fn fetch(
            &self,
            login: &str,
            password: &str,
            pce: Option<&str>,
            ranges: &[(NaiveDate, NaiveDate)],
        ) -> Result<Fetched, FetchError> {
            assert_eq!(login, LOGIN);
            assert!(password == PASSWORD_VALUE || password == "nouveau");
            self.count.fetch_add(1, Ordering::SeqCst);
            self.calls.lock().unwrap().push(ranges.to_vec());
            let mut script = self.script.lock().unwrap();
            if script.is_empty() {
                DemoGazpar.fetch(login, password, pce, ranges)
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
            secrets.insert(PASSWORD.to_string(), PASSWORD_VALUE.to_string());
            Setup {
                enabled: true,
                config: json!({ "login": LOGIN, "pce": "" }),
                secrets,
            }
        }
        fn settings(&self) -> Settings<'_> {
            Settings::new(self.enabled, &self.config, &self.secrets)
        }
    }

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ostal-gazpar-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn gazpar(fake: &Arc<Fake>, dir: Option<&Path>) -> Gazpar {
        let g = Gazpar::new(dir, fake.clone());
        g.apply(&Setup::on().settings(), true);
        g
    }

    /// Joue les tours toutes les 30 s de `from` jusqu'à `until`, rend le nombre de connexions.
    fn run(g: &Gazpar, from: NaiveDateTime, until: NaiveDateTime) -> usize {
        let mut t = from;
        let mut n = 0;
        while t <= until {
            n += usize::from(g.poll(secs(t), t));
            t += Days::seconds(30);
        }
        n
    }

    fn slot(g: &Gazpar, date: &str) -> NaiveDateTime {
        let (first, _) = conso::slots(&g.lock().saved.point);
        at(date, first / 60, first % 60)
    }

    #[test]
    fn nothing_is_called_while_off_or_incomplete() {
        let fake = Arc::new(Fake::default());
        let g = Gazpar::new(None, fake.clone());
        let mut s = Setup::on();
        s.enabled = false;
        g.apply(&s.settings(), true);
        assert_eq!(run(&g, at("2026-12-07", 6, 0), at("2026-12-07", 10, 0)), 0);
        let mut s = Setup::on();
        s.secrets.clear();
        g.apply(&s.settings(), true);
        assert_eq!(run(&g, at("2026-12-07", 6, 0), at("2026-12-07", 10, 0)), 0);
        let mut s = Setup::on();
        s.config = json!({"login": ""});
        g.apply(&s.settings(), true);
        assert_eq!(run(&g, at("2026-12-07", 6, 0), at("2026-12-07", 10, 0)), 0);
        assert_eq!(fake.n(), 0);
        assert_eq!(g.gas_at(false, day("2026-12-07")).state, "off");
        assert_eq!(g.gas_at(true, day("2026-12-07")).state, "unconfigured");
    }

    #[test]
    fn activation_takes_three_years_by_chunks_in_one_login_then_once_a_day() {
        let fake = Arc::new(Fake::default());
        let g = gazpar(&fake, None);
        let start = at("2026-12-07", 23, 15);
        assert!(g.poll(secs(start), start), "à l'activation, même à 23 h");
        let calls = fake.calls();
        assert_eq!(calls.len(), 1, "une seule connexion pour toute la reprise");
        assert_eq!(
            calls[0],
            vec![
                (day("2025-12-07"), day("2026-12-07")),
                (day("2024-12-07"), day("2025-12-07")),
                (day("2023-12-08"), day("2024-12-07")),
            ],
            "des tranches de 365 jours, jointives, en remontant, 1 095 jours au plus"
        );
        let e = g.gas_at(true, day("2026-12-07"));
        assert_eq!(e.state, "ok");
        assert!(!e.backfilling);
        assert!(e.daily.len() > 1000 && e.daily.len() <= conso::DAILY_MAX);
        assert_eq!(e.daily.len(), e.volume.len());
        assert_eq!(e.yesterday.as_ref().unwrap().date, "2026-12-06");
        assert_eq!(e.latest, e.yesterday);
        assert!(e.yesterday.unwrap().m3.is_some());
        // Rien de plus ce soir : la veille est là.
        assert_eq!(run(&g, start, at("2026-12-07", 23, 59)), 0);
        // Le lendemain, un relevé à l'heure du compte, la dernière semaine.
        let s = slot(&g, "2026-12-08");
        assert_eq!(run(&g, at("2026-12-08", 0, 0), s - Days::seconds(30)), 0);
        assert_eq!(run(&g, s, at("2026-12-08", 23, 59)), 1);
        assert_eq!(
            fake.calls()[1],
            vec![(day("2026-12-01"), day("2026-12-08"))]
        );
    }

    /// Un compte dont l'historique est déjà repris.
    fn caught_up(fake: &Arc<Fake>, dir: Option<&Path>, today: &str) -> Gazpar {
        let g = Gazpar::new(dir, fake.clone());
        g.apply(&Setup::on().settings(), true);
        {
            let mut inner = g.lock();
            inner.saved.backfill_done = true;
            let t = day(today);
            let days: Vec<_> = (3..30).map(|k| (t - Days::days(k), 50.0)).collect();
            inner.saved.merge_daily(&days, t);
        }
        g
    }

    fn empty() -> Result<Fetched, FetchError> {
        Ok(Fetched {
            pce: PCE.into(),
            bodies: vec![Ok(format!(r#"{{"{PCE}":{{"releves":[]}}}}"#).into_bytes())],
        })
    }

    #[test]
    fn one_daily_login_even_when_grdf_is_late() {
        let fake = Arc::new(Fake::default());
        let g = caught_up(&fake, None, "2026-12-07");
        // GRDF n'a pas encore la veille (24 à 48 h de retard) : une connexion, pas de second essai.
        fake.then(empty());
        assert_eq!(run(&g, at("2026-12-07", 0, 0), at("2026-12-07", 23, 59)), 1);
        let e = g.gas_at(true, day("2026-12-07"));
        assert_eq!(e.state, "ok");
        assert_eq!(e.yesterday, None);
        assert_eq!(
            e.latest.unwrap().date,
            "2026-12-04",
            "le dernier jour relevé"
        );
        // Le lendemain, la fenêtre glissante reprend les jours manquants.
        assert_eq!(run(&g, at("2026-12-08", 0, 0), at("2026-12-08", 23, 59)), 1);
        assert_eq!(
            fake.calls()[1],
            vec![(day("2026-12-01"), day("2026-12-08"))]
        );
        assert!(g.gas_at(true, day("2026-12-08")).yesterday.is_some());
    }

    #[test]
    fn busy_grdf_is_retried_twice_spaced_then_left_for_tomorrow() {
        let fake = Arc::new(Fake::default());
        let g = caught_up(&fake, None, "2026-12-07");
        for _ in 0..10 {
            fake.then(Err(FetchError::Busy));
        }
        let n = run(&g, at("2026-12-07", 0, 0), at("2026-12-07", 23, 59));
        assert_eq!(
            n, MAX_LOGINS_PER_DAY as usize,
            "3 connexions par jour au plus"
        );
        assert_eq!(g.gas_at(true, day("2026-12-07")).state, "offline");
        // Une page HTML au lieu des données (session perdue) : de même.
        let fake = Arc::new(Fake::default());
        let g = caught_up(&fake, None, "2026-12-07");
        fake.then(Ok(Fetched {
            pce: PCE.into(),
            bodies: vec![Err(FetchError::Busy)],
        }));
        let s = slot(&g, "2026-12-07");
        assert!(g.poll(secs(s), s));
        // Pas avant 10 minutes.
        assert_eq!(run(&g, s + Days::seconds(30), s + Days::seconds(570)), 0);
        assert_eq!(run(&g, s + Days::seconds(600), s + Days::seconds(630)), 1);
        assert_eq!(g.gas_at(true, day("2026-12-07")).state, "ok");
    }

    #[test]
    fn refused_credentials_or_a_captcha_stop_every_call_until_they_change() {
        for (error, state) in [
            (FetchError::Rejected, "rejected"),
            (FetchError::Verification, "verification"),
        ] {
            let dir = temp(state);
            let fake = Arc::new(Fake::default());
            let g = gazpar(&fake, Some(&dir));
            fake.then(Err(error));
            let t = at("2026-12-07", 8, 0);
            assert!(g.poll(secs(t), t));
            assert_eq!(g.gas_at(true, day("2026-12-07")).state, state);
            assert_eq!(run(&g, t, at("2026-12-09", 10, 0)), 0);
            // Au redémarrage, rien ; le fichier n'a ni identifiant ni mot de passe.
            let file = std::fs::read_to_string(dir.join(STATE_FILE)).unwrap();
            assert!(!file.contains(LOGIN) && !file.contains("SECRET"), "{file}");
            let again = Gazpar::new(Some(&dir), fake.clone());
            again.apply(&Setup::on().settings(), false);
            assert_eq!(again.gas_at(true, day("2026-12-09")).state, state);
            assert_eq!(
                run(&again, at("2026-12-09", 6, 0), at("2026-12-09", 10, 0)),
                0
            );
            // Un autre PCE ne suffit pas…
            let mut s = Setup::on();
            s.config = json!({"login": LOGIN, "pce": PCE});
            again.apply(&s.settings(), true);
            assert_eq!(again.gas_at(true, day("2026-12-09")).state, state);
            assert_eq!(
                run(&again, at("2026-12-09", 6, 0), at("2026-12-09", 10, 0)),
                0
            );
            // … un autre mot de passe, si.
            let mut s = Setup::on();
            s.secrets.insert(PASSWORD.into(), "nouveau".into());
            again.apply(&s.settings(), true);
            assert_eq!(again.gas_at(true, day("2026-12-09")).state, "waiting");
            assert!(again.lock().saved.rejected.is_none());
            assert_eq!(fake.n(), 1);
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn an_unknown_pce_stops_until_the_pce_changes() {
        let fake = Arc::new(Fake::default());
        let g = gazpar(&fake, None);
        fake.then(Err(FetchError::UnknownPce));
        let t = at("2026-12-07", 8, 0);
        assert!(g.poll(secs(t), t));
        assert_eq!(g.gas_at(true, day("2026-12-07")).state, "pce");
        assert_eq!(run(&g, t, at("2026-12-08", 10, 0)), 0);
        let mut s = Setup::on();
        s.config = json!({"login": LOGIN, "pce": PCE});
        g.apply(&s.settings(), true);
        assert_eq!(g.gas_at(true, day("2026-12-08")).state, "waiting");
        assert_eq!(run(&g, at("2026-12-08", 12, 0), at("2026-12-08", 12, 0)), 1);
    }

    #[test]
    fn an_unexpected_reply_waits_for_tomorrow_without_replay() {
        let fake = Arc::new(Fake::default());
        let g = gazpar(&fake, None);
        fake.then(Err(FetchError::Unexpected("essai")));
        assert_eq!(
            run(&g, at("2026-12-07", 12, 0), at("2026-12-07", 23, 59)),
            1
        );
        let e = g.gas_at(true, day("2026-12-07"));
        assert_eq!(e.state, "unexpected");
        assert!(e.backfilling, "la reprise reprendra demain");
        assert_eq!(run(&g, at("2026-12-08", 0, 0), at("2026-12-08", 0, 0)), 1);
        assert_eq!(g.gas_at(true, day("2026-12-08")).state, "ok");
    }

    #[test]
    fn backfill_keeps_its_progress_and_stops_at_the_start_of_the_history() {
        let fake = Arc::new(Fake::default());
        let g = gazpar(&fake, None);
        // La première tranche arrive, la deuxième est vide : l'historique s'arrête là.
        let first = DemoGazpar
            .fetch(
                LOGIN,
                "",
                Some(PCE),
                &[(day("2025-12-07"), day("2026-12-07"))],
            )
            .unwrap();
        let mut bodies = first.bodies;
        bodies.push(empty().unwrap().bodies.remove(0));
        fake.then(Ok(Fetched {
            pce: PCE.into(),
            bodies,
        }));
        let t = at("2026-12-07", 12, 0);
        assert!(g.poll(secs(t), t));
        assert!(!g.gas_at(true, day("2026-12-07")).backfilling);
        // Une erreur au milieu : la tranche reçue est gardée, la suite reprend là.
        let fake = Arc::new(Fake::default());
        let g = gazpar(&fake, None);
        let mut ok = DemoGazpar
            .fetch(
                LOGIN,
                "",
                Some(PCE),
                &[(day("2025-12-07"), day("2026-12-07"))],
            )
            .unwrap();
        ok.bodies.push(Err(FetchError::Busy));
        fake.then(Ok(ok));
        assert!(g.poll(secs(t), t));
        assert_eq!(g.lock().saved.backfill_until.as_deref(), Some("2025-12-07"));
        let t = t + Days::minutes(10);
        assert!(g.poll(secs(t), t));
        assert_eq!(fake.calls()[1][0], (day("2024-12-07"), day("2025-12-07")));
        assert!(!g.gas_at(true, day("2026-12-07")).backfilling);
    }

    #[test]
    fn series_survive_a_restart_and_unlinking_forgets_them() {
        let dir = temp("restart");
        let fake = Arc::new(Fake::default());
        let g = gazpar(&fake, Some(&dir));
        let t = at("2026-12-07", 12, 0);
        assert!(g.poll(secs(t), t));
        let before = g.gas_at(true, day("2026-12-07"));
        assert!(!before.daily.is_empty());
        let again = Gazpar::new(Some(&dir), fake.clone());
        again.apply(&Setup::on().settings(), false);
        let after = again.gas_at(true, day("2026-12-07"));
        assert_eq!(
            (after.daily, after.volume),
            (before.daily.clone(), before.volume)
        );
        let mut off = Setup::on();
        off.enabled = false;
        again.apply(&off.settings(), true);
        assert!(again.gas_at(false, day("2026-12-07")).daily.is_empty());
        assert!(dir.join(STATE_FILE).exists());
        again.forget();
        let mut none = Setup::on();
        none.config = json!({"login": ""});
        none.secrets.clear();
        none.enabled = false;
        again.apply(&none.settings(), true);
        assert!(!dir.join(STATE_FILE).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_result_in_flight_is_dropped_when_the_settings_change() {
        let fake = Arc::new(Fake::default());
        let g = gazpar(&fake, None);
        let generation = g.lock().generation;
        let account = g.lock().account.clone().unwrap();
        let mut off = Setup::on();
        off.enabled = false;
        g.apply(&off.settings(), true);
        let job = Job {
            ranges: vec![(day("2026-12-01"), day("2026-12-07"))],
            purpose: Purpose::Refresh,
        };
        let r = DemoGazpar.fetch(LOGIN, "", None, &job.ranges);
        g.record(generation, &account, &job, r, 1.0, day("2026-12-07"));
        assert!(g.lock().saved.daily.is_empty());
    }

    #[test]
    fn neither_debug_nor_status_shows_the_account() {
        let fake = Arc::new(Fake::default());
        let g = Gazpar::new(None, fake.clone());
        let mut s = Setup::on();
        s.config = json!({"login": LOGIN, "pce": PCE});
        g.apply(&s.settings(), true);
        let t = at("2026-12-07", 12, 0);
        assert!(g.poll(secs(t), t));
        let debug = format!("{:?}", g.lock());
        let status = g
            .status(true, &json!({"login": LOGIN, "pce": PCE}))
            .to_string();
        let gas = serde_json::to_string(&g.gas(true)).unwrap();
        for text in [debug, status, gas] {
            assert!(
                !text.contains(LOGIN) && !text.contains("SECRET") && !text.contains(PCE),
                "{text}"
            );
        }
    }

    #[test]
    fn the_demo_is_plausible_and_parses() {
        let r = DemoGazpar
            .fetch("", "", None, &[(day("2026-01-01"), day("2026-12-31"))])
            .unwrap();
        let days = parse_informatives(r.bodies[0].as_ref().unwrap(), &r.pce).unwrap();
        assert_eq!(days.len(), 364);
        assert!(
            days.iter()
                .all(|d| (5.0..=150.0).contains(&d.kwh) && d.m3.is_some()),
            "{days:?}"
        );
        let jan = days[10].kwh;
        let jul = days[190].kwh;
        assert!(jan > 3.0 * jul, "plus en hiver : {jan} / {jul}");
        // Un compte mal réglé ne part jamais chez GRDF.
        assert!(CurlGazpar.fetch("", "x", None, &[]).is_err());
        assert!(CurlGazpar.fetch("a@b.fr", "x", Some("12"), &[]).is_err());
    }
}
