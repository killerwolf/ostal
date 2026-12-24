//! Le texte des notifications : français, court, et **jamais** d'adresse de caméra, de mot de
//! passe, d'identifiant d'appareil brut ni d'adresse `rtsp://` (le texte d'une notification
//! s'affiche sur l'écran verrouillé de l'iPhone).
//!
//! Le nettoyage :
//! 1. les caractères de contrôle deviennent des espaces ;
//! 2. chaque secret connu (hôte, identifiant et mot de passe des caméras) est masqué tel quel ;
//! 3. toute adresse avec un schéma (`rtsp://…`, `https://…`) ou une adresse IPv4 devient
//!    « <adresse> » ; un mot qui ressemble à un identifiant de nœud (`0x…`, 16 chiffres
//!    hexadécimaux) devient « <appareil> » ;
//! 4. les chemins locaux sont masqués (`Scrubber`, comme pour les clients) ;
//! 5. titre et corps sont coupés (80 et 240 caractères).

use protocol::wire::{CameraProblem, DetectionEventView, PushPayload};

pub const TITLE_MAX: usize = 80;
pub const BODY_MAX: usize = 240;

/// Masque les secrets et ce qui ressemble à une adresse ou un identifiant.
#[derive(Debug, Clone, Default)]
pub struct Sanitizer {
    /// Masqués tels quels, du plus long au plus court.
    secrets: Vec<String>,
}

impl Sanitizer {
    pub fn new(secrets: impl IntoIterator<Item = String>) -> Sanitizer {
        let mut secrets: Vec<String> = secrets
            .into_iter()
            .map(|s| s.trim().to_string())
            // Trop court, un « secret » masquerait des mots ordinaires (« 1 », « ab »).
            .filter(|s| s.chars().count() >= 3)
            .collect();
        secrets.sort_by_key(|s| std::cmp::Reverse(s.len()));
        secrets.dedup();
        Sanitizer { secrets }
    }

    pub fn clean(&self, text: &str) -> String {
        let mut out: String = text
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        for secret in &self.secrets {
            out = replace_ci(&out, secret);
        }
        // Des mots séparés par toute espace (y compris insécable) ou par `=` (`motdepasse=…`).
        let mut masked = String::with_capacity(out.len());
        let mut word = String::new();
        for c in out.chars() {
            if c.is_whitespace() || c == '=' {
                masked.push_str(&mask_word(&word));
                word.clear();
                masked.push(if c == '=' { '=' } else { ' ' });
            } else {
                word.push(c);
            }
        }
        masked.push_str(&mask_word(&word));
        masked.split_whitespace().collect::<Vec<_>>().join(" ")
    }
}

/// Remplace `needle` par « ••• » sans tenir compte de la casse (`Admin`, `ADMIN`…).
fn replace_ci(text: &str, needle: &str) -> String {
    let needle: Vec<char> = needle.chars().collect();
    let chars: Vec<char> = text.chars().collect();
    let same = |a: char, b: char| a == b || a.to_lowercase().eq(b.to_lowercase());
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        if i + needle.len() <= chars.len()
            && chars[i..i + needle.len()]
                .iter()
                .zip(&needle)
                .all(|(a, b)| same(*a, *b))
        {
            out.push_str("•••");
            i += needle.len();
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

fn mask_word(word: &str) -> String {
    let is_edge = |c: char| "()[]{}<>\"'«»`,;.!?:".contains(c);
    let core = word.trim_matches(is_edge);
    if core.is_empty() {
        return word.to_string();
    }
    let start = word.find(core).unwrap_or(0);
    let (before, after) = (&word[..start], &word[start + core.len()..]);
    let masked = if looks_like_url(core) || looks_like_ipv4(core) {
        "<adresse>"
    } else if looks_like_node_id(core) {
        "<appareil>"
    } else {
        return word.to_string();
    };
    format!("{before}{masked}{after}")
}

/// `schéma://…` (rtsp, http, https…), ou `user:mot@hôte`.
fn looks_like_url(word: &str) -> bool {
    if let Some((scheme, rest)) = word.split_once("://") {
        return !scheme.is_empty()
            && !rest.is_empty()
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c));
    }
    // Identifiants dans une adresse sans schéma : `admin:secret@192.168.1.2`.
    word.contains('@') && word.contains(':')
}

/// `192.168.1.20` ou `192.168.1.20:554` (et le début d'un chemin : `10.0.0.2/live`).
fn looks_like_ipv4(word: &str) -> bool {
    let host = word.split(['/', ':']).next().unwrap_or("");
    let parts: Vec<&str> = host.split('.').collect();
    parts.len() == 4
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.len() <= 3 && p.bytes().all(|b| b.is_ascii_digit()))
}

/// `0x1A2B…` ou 16 chiffres hexadécimaux (l'écriture `{:016X}` d'un nœud sans nom).
fn looks_like_node_id(word: &str) -> bool {
    let hex = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_hexdigit());
    if let Some(rest) = word.strip_prefix("0x").or_else(|| word.strip_prefix("0X")) {
        return hex(rest);
    }
    word.len() >= 12 && hex(word) && word.bytes().any(|b| b.is_ascii_digit())
}

/// Coupe proprement (« … » si coupé).
pub fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let mut cut: String = text.chars().take(max - 1).collect();
    cut.push('…');
    cut
}

/// La page de l'app web à ouvrir.
pub const HOME_URL: &str = "/app/";

/// La page d'un événement de détection (l'app web ouvre sa fiche).
pub fn event_url(id: &str) -> String {
    // L'identifiant est vérifié (`wire::is_event_id`) avant d'arriver ici ; on n'y laisse de toute
    // façon que des caractères sûrs dans une URL.
    let safe: String = id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    format!("/app/#evenement={safe}")
}

/// Une notification prête à chiffrer : textes nettoyés et coupés.
pub fn payload(
    clean: &dyn Fn(&str) -> String,
    title: &str,
    body: &str,
    url: String,
    tag: Option<String>,
) -> PushPayload {
    let title = truncate(&clean(title), TITLE_MAX);
    PushPayload {
        title: if title.is_empty() {
            "Ostal".into()
        } else {
            title
        },
        body: truncate(&clean(body), BODY_MAX),
        url,
        tag,
    }
}

/// « à 14:05 », ou « le 22/12 à 14:05 » si c'était un autre jour (heure du Mac).
fn when(at: f64, now: f64) -> Option<String> {
    let local = |t: f64| {
        chrono::DateTime::from_timestamp(t as i64, 0).map(|t| t.with_timezone(&chrono::Local))
    };
    let (at, now) = (local(at)?, local(now)?);
    let format = if at.date_naive() == now.date_naive() {
        "à %H:%M"
    } else {
        "le %d/%m à %H:%M"
    };
    Some(at.format(format).to_string())
}

/// Le même message, parti en retard : il commence par l'heure de l'événement (« À 14:05 : … »), sauf
/// si son texte la donne déjà.
pub fn delayed(payload: &PushPayload, at: f64, now: f64) -> PushPayload {
    let mut payload = payload.clone();
    if let Some(when) = when(at, now).filter(|w| !payload.body.contains(w.as_str())) {
        let when = when.replacen('à', "À", usize::from(when.starts_with('à')));
        let when = when.replacen('l', "L", usize::from(when.starts_with('l')));
        payload.body = truncate(&format!("{when} : {}", payload.body), BODY_MAX);
    }
    payload
}

/// Un passage détecté : « Personne · Entrée », et la description si elle est venue.
pub fn detection(
    clean: &dyn Fn(&str) -> String,
    event: &DetectionEventView,
    name_of: &dyn Fn(&str) -> String,
) -> PushPayload {
    let classes: Vec<String> = event
        .classes
        .iter()
        .map(|c| c.label().to_string())
        .collect();
    // Avec des visages reconnus : « Personne · Anna » (le nom reste dans la maison : jamais dans
    // ce qui part vers l'API Anthropic).
    let what = event.faces_title(name_of).unwrap_or_else(|| {
        if classes.is_empty() {
            "Mouvement".to_string()
        } else {
            classes.join(", ")
        }
    });
    let title = format!("{what} · {}", event.camera_name);
    let at = chrono::DateTime::from_timestamp(event.start as i64, 0)
        .map(|t| t.with_timezone(&chrono::Local).format("%H:%M").to_string())
        .unwrap_or_default();
    let body = match (&event.description, event.niveau) {
        (Some(d), Some(n)) if n >= 1 => {
            format!("{d} (menace : {})", protocol::wire::niveau_label(n))
        }
        (Some(d), _) => d.clone(),
        (None, _) if at.is_empty() => "Passage détecté.".to_string(),
        (None, _) => format!("Passage détecté à {at}."),
    };
    payload(
        clean,
        &title,
        &body,
        event_url(&event.id),
        Some(format!(
            "evenement-{}",
            event_url(&event.id).trim_start_matches("/app/#evenement=")
        )),
    )
}

/// La page de la question « Est-ce bien vous ? » (l'app web ouvre un petit écran). **Aucun jeton** :
/// seul l'identifiant de l'événement y figure, l'écran n'agit que dans une session connectée.
pub fn question_url(id: &str) -> String {
    let safe: String = id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    format!("/app/#question={safe}")
}

/// « Est-ce bien vous ? » : envoyée à la personne reconnue par une caméra, en Absent ou Vacances.
/// Le texte reste **générique** (écran verrouillé) : ni le mode, ni ce que la réponse change. Un
/// inconnu dans le passage est dit clairement.
pub fn question(clean: &dyn Fn(&str) -> String, event: &DetectionEventView) -> PushPayload {
    let at = chrono::DateTime::from_timestamp(event.start as i64, 0)
        .map(|t| t.with_timezone(&chrono::Local).format("%H:%M").to_string())
        .unwrap_or_default();
    let mut body = if at.is_empty() {
        format!("La caméra {} a reconnu votre visage.", event.camera_name)
    } else {
        format!(
            "La caméra {} a reconnu votre visage à {at}.",
            event.camera_name
        )
    };
    if event.faces.iter().any(|f| f.person.is_none()) {
        body.push_str(" Une personne inconnue était aussi là.");
    }
    let id = question_url(&event.id);
    payload(
        clean,
        &format!("Est-ce bien vous ? · {}", event.camera_name),
        &body,
        id.clone(),
        Some(format!(
            "question-{}",
            id.trim_start_matches("/app/#question=")
        )),
    )
}

/// Pile faible d'un appareil (nom déjà connu ; « un appareil » sinon).
pub fn battery(
    clean: &dyn Fn(&str) -> String,
    name: Option<&str>,
    percent: Option<f64>,
) -> PushPayload {
    let name = display_name(name);
    let body = match percent {
        Some(p) => format!("{name} : pile à {p:.0} %. Pensez à la remplacer."),
        None => format!("{name} : pile faible. Pensez à la remplacer."),
    };
    payload(clean, "Pile faible", &body, HOME_URL.into(), None)
}

/// Un appareil ou une caméra qui ne répond plus.
pub struct Unreachable<'a> {
    pub name: Option<&'a str>,
    /// Une caméra en Surveillance (elle ne surveille plus), et pourquoi.
    pub camera: Option<CameraProblem>,
    pub minutes: u64,
}

impl Unreachable<'_> {
    /// Une caméra qui répond, mais ne donne pas d'image.
    fn answers(&self) -> bool {
        self.camera.is_some_and(|p| p != CameraProblem::Unreachable)
    }
}

/// « 10 minutes », « 7 heures », « 3 jours ».
fn duration(minutes: u64) -> String {
    match minutes {
        0..=119 => format!("{minutes} minutes"),
        120..=2879 => format!("{} heures", minutes / 60),
        _ => format!("{} jours", minutes / 1440),
    }
}

/// Dans un message groupé : noms cités au plus, et leur longueur. Le tout, avec la phrase des caméras
/// et l'heure d'un message en retard, tient dans [`BODY_MAX`].
const GROUP_NAMES: usize = 4;
const GROUP_NAME_MAX: usize = 22;

/// Ce qui ne répond plus : un message seul, ou un seul message pour une panne commune.
pub fn unreachable(clean: &dyn Fn(&str) -> String, down: &[Unreachable<'_>]) -> PushPayload {
    let cameras = down.iter().filter(|d| d.camera.is_some()).count();
    let (title, body) = match down {
        [Unreachable {
            name,
            camera: Some(problem),
            minutes,
        }] => {
            // La cause sans détail : ni adresse, ni identifiant.
            let what = match problem {
                CameraProblem::Unreachable => "ne répond plus",
                CameraProblem::Unauthorized | CameraProblem::NotFound => "refuse la connexion",
                CameraProblem::Protocol | CameraProblem::Failed => "ne donne plus d'image",
            };
            let name = name.map_or("Une caméra".into(), |n| format!("La caméra {n}"));
            let since = duration(*minutes);
            let title = match problem {
                CameraProblem::Unreachable => "Une caméra ne répond plus",
                // Elle répond, mais refuse ou n'envoie rien.
                _ => "Une caméra ne surveille plus",
            };
            (
                title,
                format!("{name} {what} depuis {since} : elle ne surveille plus."),
            )
        }
        [one] => (
            "Un appareil ne répond plus",
            format!(
                "{} ne répond plus depuis {}.",
                display_name(one.name),
                duration(one.minutes)
            ),
        ),
        _ => {
            let only_cameras = cameras == down.len();
            // Les caméras d'abord : c'est la surveillance qui manque.
            let (first, then): (Vec<_>, Vec<_>) = down.iter().partition(|d| d.camera.is_some());
            let names: Vec<String> = first
                .into_iter()
                .chain(then)
                .filter_map(|d| {
                    Some((d.camera.is_some(), d.name.filter(|n| !n.trim().is_empty())?))
                })
                .take(GROUP_NAMES)
                .map(|(camera, name)| {
                    let name = truncate(name, GROUP_NAME_MAX);
                    if camera && !only_cameras {
                        format!("caméra {name}")
                    } else {
                        name
                    }
                })
                .collect();
            let others = match down.len() - names.len() {
                _ if names.is_empty() => String::new(),
                0 => String::new(),
                1 => " et 1 autre".into(),
                n => format!(" et {n} autres"),
            };
            let names = match names.is_empty() {
                true => String::new(),
                false => format!(" : {}{others}", names.join(", ")),
            };
            let what = if only_cameras {
                "caméras"
            } else {
                "appareils"
            };
            // Vrai aussi pour une caméra qui répond, mais refuse.
            let (state, title) = match (down.iter().any(Unreachable::answers), only_cameras) {
                (false, true) => ("ne répondent plus", "Des caméras ne répondent plus"),
                (false, false) => ("ne répondent plus", "Des appareils ne répondent plus"),
                (true, true) => (
                    "ne sont plus accessibles",
                    "Des caméras ne surveillent plus",
                ),
                (true, false) => (
                    "ne sont plus accessibles",
                    "Des appareils ne sont plus accessibles",
                ),
            };
            let watch = match cameras {
                0 => String::new(),
                _ if only_cameras => " Elles ne surveillent plus.".into(),
                1 => " La caméra ne surveille plus.".into(),
                n => format!(" Les {n} caméras ne surveillent plus."),
            };
            (
                title,
                format!("{} {what} {state}{names}.{watch}", down.len()),
            )
        }
    };
    payload(clean, title, &body, HOME_URL.into(), None)
}

/// La notification d'essai.
pub fn test_message() -> PushPayload {
    PushPayload {
        title: "Notifications activées".into(),
        body: "Cet appareil recevra les alertes de la maison.".into(),
        url: HOME_URL.into(),
        tag: Some("essai".into()),
    }
}

/// Pour un appareil abonné avant la mise à jour et jamais rouvert depuis (voir [`super::links`]).
pub fn reopen_message() -> PushPayload {
    PushPayload {
        title: "Ostal".into(),
        body: "Ouvrez Ostal pour continuer à recevoir les alertes.".into(),
        url: HOME_URL.into(),
        tag: Some("rouvrir".into()),
    }
}

/// Une demande d'un agent d'IA à valider. Le texte reste **générique** : il s'affiche sur l'écran
/// verrouillé, où ni le mode demandé (« Vacances » dit que la maison est vide) ni l'appareil visé
/// n'ont leur place. Seul le libellé de l'agent, choisi par la personne, y figure.
pub fn agent_request(clean: &dyn Fn(&str) -> String, label: &str) -> PushPayload {
    let who = truncate(clean(label).trim(), 40);
    let who = if who.is_empty() {
        "Un agent d'IA".to_string()
    } else {
        format!("« {who} »")
    };
    PushPayload {
        title: "Demande à valider".into(),
        body: truncate(
            &format!("{who} attend votre accord dans l'app Ostal."),
            BODY_MAX,
        ),
        url: HOME_URL.into(),
        tag: Some("demande-agent".into()),
    }
}

fn display_name(name: Option<&str>) -> String {
    match name.map(str::trim) {
        Some(n) if !n.is_empty() && !looks_like_node_id(n) => n.to_string(),
        _ => "Un appareil".to_string(),
    }
}
