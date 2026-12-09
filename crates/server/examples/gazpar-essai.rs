//! Outil de mise au point de la connexion à GRDF (extension « Gaz (GRDF) »), lancé à la main par
//! le titulaire du compte, dans son terminal, avec ses vrais identifiants. Il passe par **le même
//! code** que le serveur (`gazpar::fetch_observed`, qui reprend la session de `CurlGazpar`) : une
//! correction trouvée ici profite directement au serveur.
//!
//! ```text
//! cargo run --offline -p ostal-server --example gazpar-essai -- \
//!     [--env FICHIER] [--jusqua accueil|identify|challenge|session|releves] \
//!     [--brut DOSSIER] [--pce PCE] [--jours N]
//! ```
//!
//! - Identifiants dans un fichier hors du dépôt (`~/.config/ostal/gazpar-essai.env` par défaut,
//!   `chmod 600`) : `GRDF_LOGIN=…` et `GRDF_PASSWORD=…`.
//! - **Une seule** tentative de connexion par lancement (aucun nouvel essai automatique : GRDF
//!   bloquerait le compte). `--jusqua accueil` n'envoie aucun identifiant.
//! - L'affichage ne montre **aucun secret** : tout passe par [`Masker::mask`] (identifiant, mot de
//!   passe, jetons et cookies vus, adresses e-mail, suites de 14 chiffres, longs jetons).
//! - `--brut DOSSIER` enregistre les réponses entières (avec leurs secrets) dans un dossier `0700`
//!   hors du dépôt, pour soi seul. Jamais par défaut.
//!
//! Ne touche à aucune donnée du serveur : ni dossier de données, ni journal, ni `gazpar.json`.

use std::collections::HashMap;
use std::fs;
use std::io::Write as _;
use std::os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use chrono::{Duration as Days, Local};
use ostal_server::extensions::gazpar::{self, FetchError, Observed, Observer};
use serde_json::Value;

/// Le fichier d'identifiants par défaut, sous `$HOME`.
const DEFAULT_ENV: &str = ".config/ostal/gazpar-essai.env";
const API_ROOT: &str = "https://monespace.grdf.fr/api/";

// ---- les étapes -----------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Phase {
    Accueil,
    Identify,
    Challenge,
    Session,
    Releves,
}

impl Phase {
    fn parse(s: &str) -> Option<Phase> {
        Some(match s.to_ascii_lowercase().as_str() {
            "accueil" => Phase::Accueil,
            "identify" => Phase::Identify,
            "challenge" => Phase::Challenge,
            "session" => Phase::Session,
            "releves" | "relevés" => Phase::Releves,
            _ => return None,
        })
    }

    fn label(self) -> &'static str {
        match self {
            Phase::Accueil => "page d'accueil et page de connexion",
            Phase::Identify => "identify (l'identifiant)",
            Phase::Challenge => "challenge/answer (le mot de passe)",
            Phase::Session => "session (success.href et redirections)",
            Phase::Releves => "relevés (liste des PCE et consommation)",
        }
    }
}

// ---- les arguments --------------------------------------------------------------------------

#[derive(Debug)]
struct Args {
    env: Option<PathBuf>,
    jusqua: Phase,
    brut: Option<PathBuf>,
    pce: Option<String>,
    jours: i64,
}

const USAGE: &str = "\
Usage : cargo run --offline -p ostal-server --example gazpar-essai -- [options]

  --env FICHIER     fichier d'identifiants (défaut : ~/.config/ostal/gazpar-essai.env)
  --jusqua ÉTAPE    s'arrêter après : accueil, identify, challenge, session ou releves (défaut)
                    (accueil : aucun identifiant n'est envoyé)
  --brut DOSSIER    enregistrer les réponses ENTIÈRES (avec secrets) dans ce dossier (0700)
  --pce PCE         le PCE à relever (si le compte en a plusieurs)
  --jours N         jours de relevés demandés (défaut : 30, au plus 365)
  --aide            cette aide

Une seule tentative de connexion par lancement.";

/// `Ok(None)` : `--aide`.
fn parse_args(args: impl IntoIterator<Item = String>) -> Result<Option<Args>, String> {
    let mut out = Args {
        env: None,
        jusqua: Phase::Releves,
        brut: None,
        pce: None,
        jours: 30,
    };
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        let mut value = |name: &str| args.next().ok_or(format!("{name} demande une valeur"));
        match arg.as_str() {
            "--aide" | "-h" | "--help" => return Ok(None),
            "--env" => out.env = Some(PathBuf::from(value("--env")?)),
            "--brut" => out.brut = Some(PathBuf::from(value("--brut")?)),
            "--jusqua" => {
                let v = value("--jusqua")?;
                out.jusqua = Phase::parse(&v).ok_or(format!("étape inconnue : {v}"))?;
            }
            "--pce" => {
                let v = value("--pce")?.trim().to_ascii_uppercase();
                if !gazpar::pce_ok(&v) {
                    return Err("--pce : 14 chiffres attendus".into());
                }
                out.pce = Some(v);
            }
            "--jours" => {
                let v = value("--jours")?;
                out.jours = v
                    .parse::<i64>()
                    .ok()
                    .filter(|n| (1..=365).contains(n))
                    .ok_or("--jours : un nombre de 1 à 365")?;
            }
            other => return Err(format!("option inconnue : {other}")),
        }
    }
    Ok(Some(out))
}

// ---- le fichier d'identifiants --------------------------------------------------------------

/// Un fichier `CLE=valeur` : lignes vides et `#…` ignorées, `export ` permis, espaces autour de
/// la clé et de la valeur retirés, guillemets `"…"` ou `'…'` autour de la valeur retirés (rien
/// n'est dé-échappé). Coupé au premier `=` seulement ; un `#` dans une valeur reste.
fn parse_env(text: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for line in text.lines() {
        let line = line.trim_end_matches('\r').trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").unwrap_or(line);
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        if key.is_empty() {
            continue;
        }
        let value = value.trim();
        let value = ['"', '\'']
            .iter()
            .find_map(|q| {
                value
                    .strip_prefix(*q)
                    .and_then(|v| v.strip_suffix(*q))
                    .filter(|_| value.len() >= 2)
            })
            .unwrap_or(value);
        out.insert(key.to_string(), value.to_string());
    }
    out
}

fn env_help(path: &Path) -> String {
    let p = path.display();
    format!(
        "Fichier d'identifiants introuvable : {p}\n\
         Pour le créer (hors du dépôt, lisible par vous seul) :\n\
         \n  mkdir -p \"$(dirname \"{p}\")\"\n  touch \"{p}\"\n  chmod 600 \"{p}\"\n  open -e \"{p}\"   \
         # ou nano : pas de echo, le mot de passe resterait dans l'historique du shell\n\
         \nContenu :\n\n  GRDF_LOGIN=adresse@e-mail\n  GRDF_PASSWORD=mot-de-passe\n\
         \n(guillemets facultatifs ; lignes # ignorées)"
    )
}

/// La racine du dépôt (le dossier qui contient `crates/`).
fn repo_root() -> Option<PathBuf> {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .ok()
}

/// Le chemin absolu, résolu par son plus proche parent qui existe (il peut ne pas exister).
fn resolved(path: &Path) -> Option<PathBuf> {
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir().ok()?.join(path)
    };
    let mut rest = Vec::new();
    let mut cur = abs.as_path();
    loop {
        if let Ok(c) = cur.canonicalize() {
            let mut out = c;
            for part in rest.iter().rev() {
                out.push(part);
            }
            return Some(out);
        }
        rest.push(cur.file_name()?.to_os_string());
        cur = cur.parent()?;
    }
}

fn inside_repo(path: &Path) -> bool {
    match (resolved(path), repo_root()) {
        (Some(p), Some(root)) => p.starts_with(root),
        _ => true, // dans le doute, refusé
    }
}

// ---- le masquage ----------------------------------------------------------------------------

/// Tout ce qui s'affiche passe par [`Masker::mask`] : les secrets connus d'abord (identifiant
/// sous ses formes, mot de passe, jetons et valeurs de cookies vus), puis les adresses e-mail,
/// les suites d'au moins 14 chiffres (PCE) et les longs jetons.
struct Masker {
    /// `(valeur, remplacement, sans casse)`, les plus longues d'abord.
    secrets: Vec<(String, &'static str, bool)>,
}

impl Masker {
    fn new(login: &str, password: &str) -> Masker {
        let mut m = Masker {
            secrets: Vec::new(),
        };
        if !password.is_empty() {
            m.push(password.to_string(), "<mot de passe>", false);
        }
        if !login.is_empty() {
            m.push(login.to_string(), "<identifiant>", true);
            let encoded = login
                .replace('%', "%25")
                .replace('@', "%40")
                .replace('+', "%2B");
            m.push(encoded, "<identifiant>", true);
        }
        m
    }

    fn push(&mut self, value: String, label: &'static str, ci: bool) {
        if self.secrets.iter().any(|(v, _, _)| *v == value) {
            return;
        }
        self.secrets.push((value, label, ci));
        self.secrets
            .sort_by_key(|(v, _, _)| std::cmp::Reverse(v.len()));
    }

    /// Un jeton, une valeur de cookie… vus pendant la session (6 caractères au moins).
    fn add(&mut self, value: &str) {
        let value = value.trim();
        if value.chars().count() >= 6 {
            self.push(value.to_string(), "<jeton connu>", false);
        }
    }

    fn mask(&self, text: &str) -> String {
        let mut s = text.to_string();
        for (value, label, ci) in &self.secrets {
            s = if *ci {
                replace_ci(&s, value, label)
            } else {
                s.replace(value.as_str(), label)
            };
        }
        let s = mask_emails(&s);
        let s = mask_digits(&s);
        mask_long_tokens(&s)
    }
}

/// Remplace `needle` sans tenir compte de la casse ASCII.
fn replace_ci(s: &str, needle: &str, by: &str) -> String {
    if needle.is_empty() {
        return s.to_string();
    }
    let lower = s.to_ascii_lowercase();
    let n = needle.to_ascii_lowercase();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while let Some(j) = lower[i..].find(&n) {
        out.push_str(&s[i..i + j]);
        out.push_str(by);
        i += j + n.len();
    }
    out.push_str(&s[i..]);
    out
}

fn mask_emails(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let local = |c: char| c.is_ascii_alphanumeric() || "._%+-".contains(c);
    let domain = |c: char| c.is_ascii_alphanumeric() || ".-".contains(c);
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    let mut start_copy = 0;
    let mut pieces: Vec<(usize, usize)> = Vec::new();
    while i < chars.len() {
        if chars[i] == '@' {
            let mut a = i;
            while a > 0 && local(chars[a - 1]) {
                a -= 1;
            }
            let mut b = i + 1;
            while b < chars.len() && domain(chars[b]) {
                b += 1;
            }
            let dom: String = chars[i + 1..b].iter().collect();
            if a < i && dom.trim_matches('.').contains('.') {
                pieces.push((a, b));
                i = b;
                continue;
            }
        }
        i += 1;
    }
    for (a, b) in pieces {
        out.extend(&chars[start_copy..a]);
        out.push_str("<e-mail>");
        start_copy = b;
    }
    out.extend(&chars[start_copy..]);
    out
}

/// Les suites d'au moins 14 chiffres (un PCE en a 14).
fn mask_digits(s: &str) -> String {
    replace_runs(
        s,
        |c| c.is_ascii_digit(),
        |run| (run.len() >= 14).then(|| format!("<{} chiffres>", run.len())),
    )
}

/// Les longs jetons : plus de 20 caractères de jeton (lettres, chiffres, `_-.~+=%`) avec au moins
/// un chiffre, ou plus de 40 de toute façon (un JWT, un `stateHandle`, une valeur de cookie…).
fn mask_long_tokens(s: &str) -> String {
    replace_runs(
        s,
        |c| c.is_ascii_alphanumeric() || "_-.~+=%".contains(c),
        |run| {
            let n = run.chars().count();
            let digit = run.chars().any(|c| c.is_ascii_digit());
            ((n > 20 && digit) || n > 40).then(|| format!("<jeton {n} car.>"))
        },
    )
}

fn replace_runs(
    s: &str,
    in_run: impl Fn(char) -> bool,
    replace: impl Fn(&str) -> Option<String>,
) -> String {
    let mut out = String::with_capacity(s.len());
    let mut run_start: Option<usize> = None;
    let flush = |out: &mut String, run: &str| match replace(run) {
        Some(r) => out.push_str(&r),
        None => out.push_str(run),
    };
    for (i, c) in s.char_indices() {
        if in_run(c) {
            run_start.get_or_insert(i);
        } else {
            if let Some(st) = run_start.take() {
                flush(&mut out, &s[st..i]);
            }
            out.push(c);
        }
    }
    if let Some(st) = run_start {
        flush(&mut out, &s[st..]);
    }
    out
}

/// La classe de caractères d'une valeur : `a-z A-Z 0-9` et les autres signes présents.
fn char_class(v: &str) -> String {
    let mut parts: Vec<String> = Vec::new();
    if v.chars().any(|c| c.is_ascii_lowercase()) {
        parts.push("a-z".into());
    }
    if v.chars().any(|c| c.is_ascii_uppercase()) {
        parts.push("A-Z".into());
    }
    if v.chars().any(|c| c.is_ascii_digit()) {
        parts.push("0-9".into());
    }
    let mut others: Vec<char> = Vec::new();
    for c in v.chars() {
        if !c.is_ascii_alphanumeric() && !others.contains(&c) && others.len() < 12 {
            others.push(c);
        }
    }
    for c in others {
        parts.push(match c {
            ' ' => "espace".into(),
            c if c.is_control() => "contrôle".into(),
            c if !c.is_ascii() => "non ASCII".into(),
            c => c.to_string(),
        });
    }
    parts.dedup();
    format!("[{}]", parts.join(" "))
}

fn placeholder(v: &str) -> String {
    let mut extra = String::new();
    if v.contains("://") || v.starts_with('/') {
        extra.push_str(", adresse");
    }
    for key in ["stateToken", "stateHandle"] {
        if v.contains(key) {
            extra.push_str(&format!(", contient « {key} »"));
        }
    }
    format!(
        "<valeur {} car., {}{extra}>",
        v.chars().count(),
        char_class(v)
    )
}

// ---- le squelette de la page de connexion ---------------------------------------------------

/// Les guillemets reconnus, comme `gazpar.rs` (échappés pour JavaScript, pour le HTML, ou nus).
const QUOTES: [&str; 7] = ["\\u0022", "\\x22", "\\\"", "&quot;", "&#34;", "\"", "'"];

fn quote_at(s: &str) -> Option<&'static str> {
    QUOTES.iter().find(|q| s.starts_with(**q)).copied()
}

fn back(s: &str, pos: usize, n: usize) -> usize {
    let mut p = pos.saturating_sub(n);
    while !s.is_char_boundary(p) {
        p -= 1;
    }
    p
}

fn fwd(s: &str, pos: usize, n: usize) -> usize {
    let mut p = (pos + n).min(s.len());
    while !s.is_char_boundary(p) {
        p += 1;
    }
    p
}

/// La fin (exclue) de la chaîne ouverte par `q` à `open` (juste après le guillemet ouvrant) :
/// `(fin du contenu, fin du guillemet fermant)`.
fn string_end(s: &str, open: usize, q: &str) -> Option<(usize, usize)> {
    let rest = &s[open..];
    let limit = 8192.min(rest.len());
    if q.len() == 1 {
        let mut escaped = false;
        for (i, c) in rest.char_indices() {
            if i > limit {
                return None;
            }
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if rest[i..].starts_with(q) {
                return Some((open + i, open + i + 1));
            }
        }
        None
    } else {
        rest.find(q)
            .filter(|i| *i <= limit)
            .map(|i| (open + i, open + i + q.len()))
    }
}

/// Une clé qu'on peut montrer telle quelle dans le squelette.
fn key_like(v: &str) -> bool {
    !v.is_empty()
        && v.len() <= 40
        && v.chars()
            .all(|c| c.is_ascii_alphanumeric() || "_$-".contains(c))
}

/// Le texte de `html[lo..hi]`, chaque valeur (entre guillemets, ou après `=`) remplacée par sa
/// longueur et sa classe de caractères ; les clés (chaîne suivie de `:`) restent. L'analyse part
/// de `scan` (plus haut) pour savoir si la fenêtre commence dans une chaîne.
fn render(html: &str, scan: usize, lo: usize, hi: usize) -> String {
    let mut out = String::new();
    let mut i = scan;
    while i < hi {
        let rest = &html[i..];
        // Une apostrophe du texte (« l'espace ») n'ouvre pas de chaîne : seulement après `=`,
        // `:`, `,`, une parenthèse… ou une espace.
        let quote = quote_at(rest).filter(|q| {
            *q != "'"
                || html[scan..i]
                    .chars()
                    .next_back()
                    .is_none_or(|c| c.is_whitespace() || "=:,([{+!&|?;".contains(c))
        });
        if let Some(q) = quote {
            let open = i + q.len();
            let Some((end, after)) = string_end(html, open, q) else {
                if i >= lo {
                    out.push_str(&format!("{q}<chaîne non fermée>"));
                    return out;
                }
                i = open;
                continue;
            };
            if after > lo {
                let content = &html[open..end];
                let is_key = html[after..].trim_start().starts_with(':')
                    || html[after..].trim_start().starts_with("\\u003A");
                let shown = if is_key && key_like(content) {
                    content.to_string()
                } else {
                    placeholder(content)
                };
                out.push_str(&format!("{q}{shown}{q}"));
            }
            i = after;
            continue;
        }
        let c = rest.chars().next().unwrap_or(' ');
        if c == '=' {
            let value = &rest[1..];
            let end = value
                .find(|c: char| "&\"'<>;,)\\".contains(c) || c.is_whitespace() || c == '=')
                .unwrap_or(value.len());
            if end > 0 {
                if i >= lo {
                    out.push('=');
                    out.push_str(&placeholder(&value[..end]));
                }
                i += 1 + end;
                continue;
            }
        }
        if i >= lo {
            out.push(if c.is_control() { ' ' } else { c });
        }
        i += c.len_utf8();
    }
    out
}

/// Chaque occurrence de `stateToken` et `stateHandle` (12 au plus par clé) avec ~40 caractères
/// de contexte de chaque côté, valeurs remplacées.
fn skeleton(html: &str) -> Vec<String> {
    let mut out = Vec::new();
    for key in ["stateToken", "stateHandle"] {
        let mut from = 0;
        let mut n = 0;
        while let Some(i) = html[from..].find(key) {
            let at = from + i;
            from = at + key.len();
            n += 1;
            if n > 12 {
                out.push(format!("{key} : … (d'autres occurrences)"));
                break;
            }
            let lo = back(html, at, 40);
            let hi = fwd(html, at + key.len(), 40);
            let scan = back(html, at, 2000);
            out.push(format!(
                "{key} à l'octet {at} : …{}…",
                render(html, scan, lo, hi)
            ));
        }
    }
    out
}

// ---- le JSON --------------------------------------------------------------------------------

/// Les clés de premier et de second niveau : `a{b, c}`, `l[3]{x, y}`.
fn json_outline(value: &Value) -> String {
    fn sub(v: &Value) -> String {
        match v {
            Value::Object(m) => format!(
                "{{{}}}",
                m.keys().take(12).cloned().collect::<Vec<_>>().join(", ")
                    + if m.len() > 12 { ", …" } else { "" }
            ),
            Value::Array(l) => format!(
                "[{}]{}",
                l.len(),
                match l.first() {
                    Some(Value::Object(m)) => format!(
                        "{{{}}}",
                        m.keys().take(12).cloned().collect::<Vec<_>>().join(", ")
                    ),
                    _ => String::new(),
                }
            ),
            _ => String::new(),
        }
    }
    match value {
        Value::Object(m) => {
            let mut parts: Vec<String> = m
                .iter()
                .take(24)
                .map(|(k, v)| format!("{k}{}", sub(v)))
                .collect();
            if m.len() > 24 {
                parts.push(format!("… ({} clés)", m.len()));
            }
            format!("{{{}}}", parts.join(", "))
        }
        Value::Array(_) => sub(value),
        Value::Null => "null".into(),
        _ => "scalaire".into(),
    }
}

/// Les codes d'Okta : noms des `remediation`, puis pour chaque message sa clé i18n, sa classe et
/// son texte (court).
fn okta_codes(value: &Value) -> (Vec<String>, Vec<String>) {
    let names = value["remediation"]["value"]
        .as_array()
        .map(|l| {
            l.iter()
                .filter_map(|r| r["name"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    let messages = value["messages"]["value"]
        .as_array()
        .map(|l| {
            l.iter()
                .map(|m| {
                    let text: String = m["message"]
                        .as_str()
                        .unwrap_or("")
                        .chars()
                        .take(120)
                        .collect();
                    format!(
                        "{} ({}) « {} »",
                        m["i18n"]["key"].as_str().unwrap_or("-"),
                        m["class"].as_str().unwrap_or("-"),
                        text
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    (names, messages)
}

/// Les valeurs à masquer d'une réponse JSON : chaînes sous une clé qui parle de jeton, d'état,
/// de session…, et la `value` d'un champ dont le `name` en parle (`stateHandle` d'un formulaire).
fn json_secrets(value: &Value, out: &mut Vec<String>) {
    let secretish = |k: &str| {
        let k = k.to_ascii_lowercase();
        [
            "handle", "token", "state", "session", "jwt", "secret", "nonce", "code",
        ]
        .iter()
        .any(|w| k.contains(w))
    };
    match value {
        Value::Object(m) => {
            let named = m.get("name").and_then(Value::as_str).is_some_and(secretish);
            for (k, v) in m {
                match v {
                    Value::String(s) if secretish(k) || (named && k == "value") => {
                        out.push(s.clone())
                    }
                    _ => json_secrets(v, out),
                }
            }
        }
        Value::Array(l) => l.iter().for_each(|v| json_secrets(v, out)),
        _ => {}
    }
}

// ---- l'observateur --------------------------------------------------------------------------

/// `https://hôte/chemin` sans requête ni fragment, sans schéma.
fn host_path(url: &str) -> String {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .unwrap_or(url);
    let end = rest.find(['?', '#']).unwrap_or(rest.len());
    rest[..end].to_string()
}

fn path_of(url: &str) -> String {
    let hp = host_path(url);
    hp.find('/')
        .map(|i| hp[i..].to_string())
        .unwrap_or_default()
}

struct Essai {
    masker: Masker,
    phase: Phase,
    jusqua: Phase,
    n: usize,
    brut: Option<PathBuf>,
    stopped: bool,
}

impl Essai {
    /// Le seul chemin vers l'écran.
    fn say(&self, line: &str) {
        println!("{}", self.masker.mask(line));
    }

    fn save_raw(&self, method: &str, url: &str, r: &Observed<'_>) {
        let Some(dir) = &self.brut else { return };
        let ext = match r.content_type.unwrap_or("") {
            t if t.contains("json") => "json",
            t if t.contains("html") => "html",
            _ => "txt",
        };
        let host = gazpar::host_of(url).unwrap_or_else(|| "hote".into());
        let base = format!("{:02}-{method}-{host}", self.n);
        let mut meta = format!(
            "{method} {url}\nHTTP {}\nContent-Type: {}\nLocation: {}\n",
            r.status,
            r.content_type.unwrap_or(""),
            r.location.unwrap_or("")
        );
        for c in r.set_cookies {
            meta.push_str(&format!("Set-Cookie: {c}\n"));
        }
        let write = |name: String, data: &[u8]| {
            let res = fs::OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .mode(0o600)
                .open(dir.join(&name))
                .and_then(|mut f| f.write_all(data));
            if res.is_err() {
                println!("   (brut : écriture de {name} impossible)");
            }
        };
        write(format!("{base}.{ext}"), r.body);
        write(format!("{base}.meta.txt"), meta.as_bytes());
    }

    fn login_page(&mut self, body: &[u8]) {
        let html = String::from_utf8_lossy(body);
        self.say(&format!("   page : {}", gazpar::page_clues(&html)));
        match gazpar::login_token(&html) {
            Ok(token) => {
                self.say(&format!(
                    "   jeton de connexion : lu, {}",
                    placeholder(&token)
                ));
                self.masker.add(&token);
            }
            Err(why) => self.say(&format!("   jeton de connexion : {why}")),
        }
        let lines = skeleton(&html);
        if lines.is_empty() {
            self.say("   squelette : ni stateToken ni stateHandle dans la page");
        }
        for line in lines {
            self.say(&format!("   squelette : {line}"));
        }
    }
}

impl Observer for Essai {
    fn before(&mut self, method: &str, url: &str) -> bool {
        let path = path_of(url);
        let next = if method == "POST" && path.ends_with("/idp/idx/identify") {
            Phase::Identify
        } else if method == "POST" {
            Phase::Challenge
        } else if self.phase >= Phase::Challenge && url.starts_with(API_ROOT) {
            Phase::Releves
        } else if self.phase == Phase::Challenge {
            Phase::Session
        } else {
            self.phase
        };
        if next > self.jusqua {
            self.stopped = true;
            self.say(&format!(
                "\n== Arrêt demandé après « {} » : {method} {} n'est pas envoyé.",
                self.jusqua.label(),
                host_path(url)
            ));
            return false;
        }
        if next != self.phase || self.n == 0 {
            self.phase = next;
            self.say(&format!("\n== Étape : {}", next.label()));
        }
        true
    }

    fn after(&mut self, method: &str, url: &str, reply: Result<Observed<'_>, FetchError>) {
        self.n += 1;
        let r = match reply {
            Ok(r) => r,
            Err(e) => {
                self.say(&format!(
                    "#{} {method} {} → pas de réponse ({e:?})",
                    self.n,
                    host_path(url)
                ));
                return;
            }
        };
        // Les valeurs des cookies et les jetons du JSON sont masqués dès maintenant.
        let mut names = Vec::new();
        for line in r.set_cookies {
            if let Some((name, value)) = line.split(';').next().and_then(|p| p.split_once('=')) {
                self.masker.add(value);
                names.push(name.trim().to_string());
            }
        }
        let json: Option<Value> = serde_json::from_slice(r.body).ok();
        if let Some(v) = &json {
            let mut found = Vec::new();
            json_secrets(v, &mut found);
            for s in found {
                self.masker.add(&s);
            }
        }
        self.say(&format!(
            "#{} {method} {} → HTTP {}",
            self.n,
            host_path(url),
            r.status
        ));
        if let Some(loc) = r.location {
            let to = gazpar::resolve(url, loc).unwrap_or_else(|| loc.to_string());
            self.say(&format!("   Location : {}", host_path(&to)));
        }
        self.say(&format!(
            "   type {} ; {} octets",
            r.content_type
                .map(|t| t.split(';').next().unwrap_or("").trim().to_string())
                .unwrap_or_else(|| "-".into()),
            r.body.len()
        ));
        if !names.is_empty() {
            self.say(&format!("   cookies reçus : {}", names.join(", ")));
        }
        if let Some(v) = &json {
            self.say(&format!("   JSON : {}", json_outline(v)));
            let (rem, msgs) = okta_codes(v);
            if !rem.is_empty() {
                self.say(&format!("   remediation : {}", rem.join(", ")));
            }
            for m in msgs {
                self.say(&format!("   message : {m}"));
            }
            if path_of(url) == "/api/e-conso/pce" {
                if let Some(list) = gazpar::parse_pce_list(r.body) {
                    self.say(&format!("   PCE du compte : {}", list.len()));
                }
            }
        }
        let redirect = matches!(r.status, 301 | 302 | 303 | 307 | 308);
        if self.phase == Phase::Accueil && !redirect && json.is_none() {
            self.login_page(r.body);
        }
        self.save_raw(method, url, &r);
    }
}

// ---- le lancement ---------------------------------------------------------------------------

fn prepare_raw_dir(dir: &Path) -> Result<(), String> {
    if inside_repo(dir) {
        return Err("--brut : le dossier doit être hors du dépôt".into());
    }
    fs::create_dir_all(dir).map_err(|e| format!("--brut : {e}"))?;
    let mode = fs::metadata(dir)
        .map_err(|e| format!("--brut : {e}"))?
        .permissions()
        .mode();
    if mode & 0o077 != 0 {
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
            .map_err(|e| format!("--brut : droits non resserrés ({e})"))?;
        println!("--brut : droits du dossier ramenés à 700.");
    }
    Ok(())
}

fn main() -> ExitCode {
    let args = match parse_args(std::env::args().skip(1)) {
        Ok(Some(a)) => a,
        Ok(None) => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Err(e) => {
            eprintln!("{e}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let env_path = match args.env.clone() {
        Some(p) => p,
        None => match std::env::var_os("HOME") {
            Some(h) => PathBuf::from(h).join(DEFAULT_ENV),
            None => {
                eprintln!("HOME inconnu : passer --env FICHIER");
                return ExitCode::from(2);
            }
        },
    };
    if inside_repo(&env_path) {
        eprintln!(
            "Le fichier d'identifiants doit être hors du dépôt : {}",
            env_path.display()
        );
        return ExitCode::from(2);
    }
    let Ok(meta) = fs::metadata(&env_path) else {
        eprintln!("{}", env_help(&env_path));
        return ExitCode::from(2);
    };
    let mode = meta.permissions().mode() & 0o777;
    if mode & 0o077 != 0 {
        println!(
            "ATTENTION : {} est lisible par d'autres (mode {mode:o}) : chmod 600 \"{}\"",
            env_path.display(),
            env_path.display()
        );
    }
    let text = match fs::read_to_string(&env_path) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("Lecture de {} impossible : {e}", env_path.display());
            return ExitCode::from(2);
        }
    };
    let env = parse_env(&text);
    let login = env.get("GRDF_LOGIN").cloned().unwrap_or_default();
    let password = env.get("GRDF_PASSWORD").cloned().unwrap_or_default();
    if login.is_empty() || password.is_empty() {
        eprintln!(
            "GRDF_LOGIN et GRDF_PASSWORD sont attendus dans {}",
            env_path.display()
        );
        return ExitCode::from(2);
    }
    if let Some(dir) = &args.brut {
        if let Err(e) = prepare_raw_dir(dir) {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
        println!(
            "ATTENTION : --brut enregistre les réponses ENTIÈRES dans {} : jetons, cookies, \
             PCE, identifiant… Pour vous seul ; à effacer après usage, à ne jamais partager.",
            dir.display()
        );
    }
    let today = Local::now().date_naive();
    let ranges = [(today - Days::days(args.jours), today)];
    println!(
        "Essai de connexion GRDF : une seule tentative, jusqu'à « {} ».{}",
        args.jusqua.label(),
        if args.jusqua == Phase::Accueil {
            " Aucun identifiant n'est envoyé."
        } else {
            " Le serveur Ostal peut aussi se connecter de son côté : même limite chez GRDF."
        }
    );
    let mut essai = Essai {
        masker: Masker::new(&login, &password),
        phase: Phase::Accueil,
        jusqua: args.jusqua,
        n: 0,
        brut: args.brut.clone(),
        stopped: false,
    };
    let (result, notes) =
        gazpar::fetch_observed(&login, &password, args.pce.as_deref(), &ranges, &mut essai);
    essai.say("\n== Résultat");
    for note in &notes {
        essai.say(&format!("   {note}"));
    }
    match result {
        Ok(fetched) => {
            essai.say(&format!(
                "   connecté ; PCE relevé : {} ({})",
                fetched.pce,
                if gazpar::pce_ok(&fetched.pce) {
                    "14 chiffres"
                } else {
                    "forme inattendue"
                }
            ));
            for (i, body) in fetched.bodies.iter().enumerate() {
                let line = match body {
                    Ok(b) => match gazpar::parse_informatives(b, &fetched.pce) {
                        Some(days) if days.is_empty() => "0 jour".to_string(),
                        Some(days) => format!(
                            "{} jours, du {} au {}",
                            days.len(),
                            days[0].date,
                            days[days.len() - 1].date
                        ),
                        None => "relevés d'une forme inattendue".to_string(),
                    },
                    Err(e) => format!("erreur {e:?}"),
                };
                essai.say(&format!("   tranche {} : {line}", i + 1));
            }
            ExitCode::SUCCESS
        }
        Err(FetchError::Unexpected(why)) if why == gazpar::STOPPED || essai.stopped => {
            essai.say("   arrêté comme demandé (--jusqua).");
            ExitCode::SUCCESS
        }
        Err(e) => {
            essai.say(&format!("   échec : {e:?}"));
            ExitCode::from(1)
        }
    }
}

// ---- essais (aucun réseau) ------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    const LOGIN: &str = "Jean.Faux+gaz@exemple-faux.fr";
    const PASSWORD: &str = "Mdp=Faux#42!";
    const TOKEN: &str = "02.idFAKEtokenAbCdEfGh-1234567890_zyx";

    fn no_piece_of(out: &str, secret: &str) {
        let chars: Vec<char> = secret.chars().collect();
        for w in chars.windows(8) {
            let piece: String = w.iter().collect();
            assert!(!out.contains(&piece), "« {piece} » visible dans : {out}");
        }
    }

    #[test]
    fn env_parser() {
        let text = "# commentaire\r\n\r\nexport GRDF_LOGIN = \"a@b.fr\"\r\n\
                    GRDF_PASSWORD='p=q#r s'\nAUTRE=x=y # pas un commentaire\n  # retrait\nSANS\n=vide\n\
                    VIDE=\nGUILLEMET=\"\n";
        let env = parse_env(text);
        assert_eq!(env["GRDF_LOGIN"], "a@b.fr");
        assert_eq!(env["GRDF_PASSWORD"], "p=q#r s");
        assert_eq!(env["AUTRE"], "x=y # pas un commentaire");
        assert_eq!(env["VIDE"], "");
        assert_eq!(env["GUILLEMET"], "\"");
        assert!(!env.contains_key("SANS"));
        assert_eq!(env.len(), 5);
    }

    #[test]
    fn env_parser_plain_values() {
        let env = parse_env("GRDF_LOGIN=moi@exemple.fr\nGRDF_PASSWORD=abc\"def\"\n");
        assert_eq!(env["GRDF_LOGIN"], "moi@exemple.fr");
        assert_eq!(env["GRDF_PASSWORD"], "abc\"def\"");
    }

    #[test]
    fn args() {
        let a = |v: &[&str]| parse_args(v.iter().map(|s| s.to_string()));
        let ok = a(&["--jusqua", "challenge", "--jours", "10"])
            .unwrap()
            .unwrap();
        assert_eq!(ok.jusqua, Phase::Challenge);
        assert_eq!(ok.jours, 10);
        assert!(a(&["--aide"]).unwrap().is_none());
        assert!(a(&["--jusqua", "nulle-part"]).is_err());
        assert!(a(&["--pce", "123"]).is_err());
        assert!(a(&["--jours", "0"]).is_err());
        assert!(a(&["--env"]).is_err());
        assert!(Phase::Accueil < Phase::Identify && Phase::Session < Phase::Releves);
    }

    #[test]
    fn masks_known_secrets() {
        let mut m = Masker::new(LOGIN, PASSWORD);
        m.add(TOKEN);
        m.add("abc"); // trop court : ignoré
        let text = format!(
            "id {} / {} / {} / court abc / mdp {PASSWORD} / jeton {TOKEN} / encodé {}",
            LOGIN,
            LOGIN.to_ascii_lowercase(),
            LOGIN.to_ascii_uppercase(),
            LOGIN.replace('@', "%40").replace('+', "%2B")
        );
        let out = m.mask(&text);
        for s in [LOGIN, PASSWORD, TOKEN] {
            no_piece_of(&out, s);
        }
        assert!(out.contains("<mot de passe>") && out.contains("<identifiant>"));
        assert!(out.contains("<jeton connu>"));
        assert!(out.contains("abc"));
    }

    #[test]
    fn masks_patterns() {
        let m = Masker::new("", "");
        let jwt = "eyJhbGciOiJSUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.c2lnbmF0dXJlLWZhdXNzZQ";
        let out = m.mask(&format!(
            "autre.personne@domaine-faux.com PCE 01234567890123 et 123456789012345678 \
             jeton {jwt} cookie a1B2c3D4e5F6g7H8i9J0k1"
        ));
        assert!(!out.contains("autre.personne") && out.contains("<e-mail>"));
        assert!(!out.contains("01234567890123") && out.contains("<14 chiffres>"));
        assert!(out.contains("<18 chiffres>"));
        no_piece_of(&out, jwt);
        no_piece_of(&out, "a1B2c3D4e5F6g7H8i9J0k1");
        // Ce qui doit rester lisible.
        let keep = "challenge-authenticator select-authenticator-authenticate errors.E0000004 \
                    monespace.grdf.fr/api/e-conso/pce 2026-11-09 HTTP 302 a@b";
        assert_eq!(m.mask(keep), keep);
    }

    #[test]
    fn skeleton_hides_values_in_every_form() {
        let pages = [
            format!("<script>var oktaData = {{\"stateToken\":\"{TOKEN}\",\"x\":1}};</script>"),
            format!(
                "config = \"{{\\x22stateToken\\x22:\\x22{}\\x22}}\";",
                TOKEN.replace('-', "\\x2D")
            ),
            format!("s = \"{{\\\"stateToken\\\": \\\"{TOKEN}\\\"}}\";"),
            format!("<div data-cfg=\"{{&quot;stateToken&quot;:&quot;{TOKEN}&quot;}}\"></div>"),
            format!("<a href=\"https://connexion.grdf.fr/x?stateToken={TOKEN}&y=1\">lien</a>"),
            format!("location.href = '/login?a=1&stateToken={TOKEN}';"),
            format!("éèàé{{\"stateHandle\":\"{TOKEN}\"}}éàèç ñ"),
            format!("ééééééééééééééééééééééééééééééééééééééééstateToken:null,{TOKEN}"),
        ];
        let m = Masker::new(LOGIN, PASSWORD);
        for page in &pages {
            let lines = skeleton(page);
            assert!(!lines.is_empty(), "{page}");
            for line in &lines {
                let out = m.mask(line);
                no_piece_of(&out, TOKEN);
                no_piece_of(&out, &TOKEN.replace('-', "\\x2D"));
            }
        }
        let first = skeleton(&pages[0]).join("\n");
        assert!(
            first.contains("\"stateToken\":\"<valeur 37 car., [a-z A-Z 0-9 . - _]>\""),
            "{first}"
        );
        let url = skeleton(&pages[4]).join("\n");
        assert!(
            url.contains("adresse") && url.contains("contient « stateToken »"),
            "{url}"
        );
        let bare = skeleton(&pages[5]).join("\n");
        assert!(bare.contains("<valeur"), "{bare}");
    }

    #[test]
    fn skeleton_cuts_on_char_boundaries() {
        // Des caractères de 2 et 3 octets autour de la clé, à toutes les positions.
        for pad in 0..6 {
            let page = format!("{}€éstateToken€é{}", "é".repeat(pad), "ç".repeat(30));
            let _ = skeleton(&page);
        }
    }

    #[test]
    fn json_reply_is_outlined_without_secrets() {
        let reply = serde_json::json!({
            "version": "1.0.0",
            "stateHandle": TOKEN,
            "user": {"value": {"identifier": LOGIN}},
            "remediation": {"type": "array", "value": [
                {"name": "challenge-authenticator", "href": "https://connexion.grdf.fr/idp/idx/challenge/answer",
                 "value": [{"name": "credentials"}, {"name": "stateHandle", "value": "AUTRE-jeton-0123456789abcdef"}]}
            ]},
            "messages": {"type": "array", "value": [
                {"message": format!("Mot de passe {PASSWORD} refusé pour {LOGIN}"),
                 "i18n": {"key": "errors.E0000004"}, "class": "ERROR"}
            ]},
            "01234567890123": {"releves": []}
        });
        let mut m = Masker::new(LOGIN, PASSWORD);
        let mut found = Vec::new();
        json_secrets(&reply, &mut found);
        assert!(found.contains(&TOKEN.to_string()));
        assert!(found.contains(&"AUTRE-jeton-0123456789abcdef".to_string()));
        for s in &found {
            m.add(s);
        }
        let (rem, msgs) = okta_codes(&reply);
        let out = m.mask(&format!(
            "{} {} {}",
            json_outline(&reply),
            rem.join(","),
            msgs.join(",")
        ));
        for s in [
            LOGIN,
            PASSWORD,
            TOKEN,
            "AUTRE-jeton-0123456789abcdef",
            "01234567890123",
        ] {
            no_piece_of(&out, s);
        }
        assert!(out.contains("challenge-authenticator"));
        assert!(out.contains("errors.E0000004 (ERROR)"));
        assert!(out.contains("remediation{type, value}"));
        assert!(out.contains("user{value}"));
    }

    #[test]
    fn urls_shown_without_query() {
        assert_eq!(
            host_path("https://monespace.grdf.fr/api/e-conso/pce/consommation/informatives?pceList%5B%5D=0"),
            "monespace.grdf.fr/api/e-conso/pce/consommation/informatives"
        );
        assert_eq!(
            path_of("https://connexion.grdf.fr/idp/idx/identify"),
            "/idp/idx/identify"
        );
        assert_eq!(path_of("https://monespace.grdf.fr"), "");
    }

    #[test]
    fn repo_paths_are_refused() {
        let root = repo_root().unwrap();
        assert!(inside_repo(&root.join("crates/server/gazpar-essai.env")));
        assert!(inside_repo(&root.join("pas/encore/cree")));
        assert!(!inside_repo(Path::new(
            "/private/var/empty/gazpar-essai.env"
        )));
    }
}
