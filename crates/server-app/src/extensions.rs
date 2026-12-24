//! La page « Extensions » d'Ostal Server, sans dessin : l'état de chaque extension en une phrase
//! (avec son niveau), d'après ce que le serveur qui tourne en dit. Le dessin et les feuilles sont
//! dans `extensions_ui.rs`. Les extensions s'activent et se règlent seulement ici, sur le Mac.
//! Jamais un identifiant, une adresse ni un secret dans ces phrases.

use ostal_server::extensions::weather::Status;
use serde_json::Value;

use crate::overview::Level;
use crate::presence::clock_text;

/// « 7,4 °C · 82 % · 1014 hPa ».
pub fn reading_text(status: &Status) -> Option<String> {
    let r = status.reading.as_ref()?;
    let mut parts = Vec::new();
    if let Some(t) = r.temperature {
        parts.push(format!("{} °C", format!("{t:.1}").replace('.', ",")));
    }
    if let Some(h) = r.humidity {
        parts.push(format!("{h:.0} %"));
    }
    if let Some(p) = r.pressure {
        parts.push(format!("{p:.0} hPa"));
    }
    (!parts.is_empty()).then(|| parts.join(" · "))
}

/// L'état de la météo extérieure. Un échec reste visible (orange), avec la dernière valeur.
pub fn weather_line(enabled: bool, status: &Status) -> (Level, String) {
    if !enabled {
        return (
            Level::Info,
            "Inactive : Ostal n'appelle pas Open-Meteo.".into(),
        );
    }
    let Some(place) = &status.place else {
        return (
            Level::Info,
            "Aucun lieu choisi : Ostal ne relève rien tant qu'il n'y en a pas.".into(),
        );
    };
    match (&status.reading, status.failing) {
        (None, false) => (Level::Info, format!("{place} : premier relevé en cours…")),
        (None, true) => (
            Level::Warn,
            format!("{place} : la dernière vérification a échoué (Open-Meteo ne répond pas). Nouvel essai dans quelques minutes."),
        ),
        (Some(r), failing) => {
            let values = reading_text(status).unwrap_or_default();
            let at = clock_text(r.at);
            if failing {
                (
                    Level::Warn,
                    format!("{place} : la dernière vérification a échoué. Dernier relevé à {at} : {values}."),
                )
            } else {
                (Level::Ok, format!("{place} : {values} (relevé à {at})."))
            }
        }
    }
}

/// L'état des volets Somfy, d'après `View::status` (`state`, `devices`, `last_error`).
pub fn somfy_line(status: &Value) -> (Level, String) {
    let n = status["devices"].as_u64().unwrap_or(0);
    let shutters = format!("{n} volet{}", if n > 1 { "s" } else { "" });
    match status["state"].as_str().unwrap_or("off") {
        "unconfigured" => (
            Level::Info,
            "Aucun compte : saisissez l'identifiant et le mot de passe TaHoma.".into(),
        ),
        "waiting" => (Level::Info, "Connexion à Somfy en cours…".into()),
        "offline" if n > 0 => (
            Level::Warn,
            format!("Somfy ne répond pas pour l'instant : {shutters} dans Ostal, d'après la dernière liste connue."),
        ),
        "offline" => (
            Level::Warn,
            "Somfy ne répond pas pour l'instant : nouvel essai dans quelques minutes.".into(),
        ),
        "rejected" => (
            Level::Error,
            "Somfy refuse l'identifiant ou le mot de passe. Ostal n'essaiera plus tant qu'ils ne changent pas.".into(),
        ),
        "ok" if n == 0 => (
            Level::Warn,
            "Connecté à Somfy, mais aucun volet n'est montré : choisissez-en dans « Régler… ».".into(),
        ),
        "ok" => (Level::Ok, format!("Connecté à Somfy : {shutters} dans Ostal.")),
        _ => (
            Level::Info,
            "Inactive : Ostal n'appelle pas le cloud de Somfy.".into(),
        ),
    }
}

/// Le dernier ordre de volet qui n'est pas parti, s'il y en a un.
pub fn somfy_last_error(status: &Value) -> Option<String> {
    status["last_error"]
        .as_str()
        .map(|e| format!("Dernier ordre non transmis : {e}"))
}

/// « 12,3 kWh ».
pub fn kwh_text(kwh: f64) -> String {
    format!("{} kWh", format!("{kwh:.1}").replace('.', ","))
}

/// L'état de l'électricité (Linky), d'après `View::status` (`state`, `yesterday`, `days`,
/// `last_ok`, `backfilling`, `curve_unavailable`). Ni le PRM ni le jeton.
pub fn linky_line(status: &Value) -> (Level, String) {
    let yesterday = status["yesterday"]["kwh"].as_f64().map(kwh_text);
    let at = status["last_ok"]
        .as_f64()
        .map(|t| format!(" · relevé à {}", clock_text(t)))
        .unwrap_or_default();
    match status["state"].as_str().unwrap_or("off") {
        "unconfigured" => (
            Level::Info,
            "Aucun compteur : saisissez le numéro de compteur (PRM) et le jeton Conso API.".into(),
        ),
        "waiting" => (Level::Info, "Premier relevé en cours…".into()),
        "offline" => (
            Level::Warn,
            match yesterday {
                Some(y) => format!("Conso API ne répond pas pour l'instant. Hier : {y}{at}."),
                None => "Conso API ne répond pas pour l'instant : nouvel essai dans quelques minutes."
                    .into(),
            },
        ),
        "unexpected" => (
            Level::Warn,
            "Réponse inattendue de Conso API : relevé sauté, nouvel essai demain. Voir le journal technique.".into(),
        ),
        "rejected" => (
            Level::Error,
            "Jeton refusé par Conso API (expiré, révoqué ou sans accès à ce compteur) : à renouveler. Ostal n'essaiera plus tant qu'il ne change pas.".into(),
        ),
        "ok" => {
            let mut line = match yesterday {
                Some(y) => format!("Hier : {y}{at}."),
                None => format!("Relevés reçus, la veille n'est pas encore disponible{at}."),
            };
            if status["backfilling"].as_bool() == Some(true) {
                line.push_str(" Reprise de l'historique en cours.");
            }
            if status["curve_unavailable"].as_bool() == Some(true) {
                line.push_str(" Courbe à la demi-heure refusée : activez sa collecte dans votre espace Enedis.");
            }
            (Level::Ok, line)
        }
        _ => (
            Level::Info,
            "Inactive : Ostal n'appelle pas Conso API.".into(),
        ),
    }
}

/// « 12 m³ » (une décimale si besoin).
pub fn m3_text(m3: f64) -> String {
    if m3.fract() == 0.0 {
        format!("{m3:.0} m³")
    } else {
        format!("{} m³", format!("{m3:.1}").replace('.', ","))
    }
}

/// « 6 déc. » d'une date « AAAA-MM-JJ ».
fn short_date(date: &str) -> String {
    const MONTHS: [&str; 12] = [
        "janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.",
        "déc.",
    ];
    let mut parts = date.split('-').skip(1).map(|p| p.parse::<usize>().ok());
    match (parts.next().flatten(), parts.next().flatten()) {
        (Some(m @ 1..=12), Some(d)) => format!("{d} {}", MONTHS[m - 1]),
        _ => date.to_string(),
    }
}

/// Un jour de gaz : « 67,0 kWh (6 m³) ».
fn gas_day_text(day: &Value) -> Option<String> {
    let kwh = day["kwh"].as_f64()?;
    Some(match day["m3"].as_f64() {
        Some(m3) => format!("{} ({})", kwh_text(kwh), m3_text(m3)),
        None => kwh_text(kwh),
    })
}

/// L'état du gaz (GRDF), d'après `View::status` (`state`, `yesterday`, `latest`, `days`,
/// `last_ok`, `backfilling`). Ni l'identifiant, ni le mot de passe, ni le PCE.
pub fn gazpar_line(status: &Value) -> (Level, String) {
    let yesterday = gas_day_text(&status["yesterday"]);
    let latest = status["latest"]["date"]
        .as_str()
        .zip(gas_day_text(&status["latest"]))
        .map(|(d, t)| format!("{} : {t}", short_date(d)));
    let at = status["last_ok"]
        .as_f64()
        .map(|t| format!(" · relevé à {}", clock_text(t)))
        .unwrap_or_default();
    let known = match (&yesterday, &latest) {
        (Some(y), _) => Some(format!("Hier : {y}")),
        (None, Some(l)) => Some(format!("Dernier jour relevé, {l}")),
        _ => None,
    };
    match status["state"].as_str().unwrap_or("off") {
        "unconfigured" => (
            Level::Info,
            "Aucun compte : saisissez l'identifiant et le mot de passe de votre espace client GRDF.".into(),
        ),
        "waiting" => (Level::Info, "Premier relevé en cours…".into()),
        "offline" => (
            Level::Warn,
            match known {
                Some(k) => format!("GRDF ne répond pas pour l'instant. {k}{at}."),
                None => "GRDF ne répond pas pour l'instant : nouvel essai dans quelques minutes (3 connexions par jour au plus).".into(),
            },
        ),
        "unexpected" => (
            Level::Warn,
            "Réponse inattendue de GRDF (page de connexion changée ?) : relevé sauté, nouvel essai demain. Voir le journal technique.".into(),
        ),
        "rejected" => (
            Level::Error,
            "Identifiant ou mot de passe refusés par GRDF : vérifiez-les sur monespace.grdf.fr puis saisissez-les de nouveau. Ostal n'essaiera plus tant qu'ils ne changent pas.".into(),
        ),
        "verification" => (
            Level::Error,
            "GRDF demande une vérification (CAPTCHA ou code) qu'Ostal ne sait pas faire : connectez-vous une fois sur monespace.grdf.fr, puis saisissez de nouveau le mot de passe. Ostal n'essaiera plus d'ici là.".into(),
        ),
        "pce" => (
            Level::Error,
            "PCE inconnu de ce compte, ou le compte en a plusieurs : saisissez le numéro de PCE (sur votre facture). Ostal n'essaiera plus d'ici là.".into(),
        ),
        "ok" => {
            let mut line = match known {
                Some(k) => format!("{k}{at}."),
                None => format!("Relevés reçus, aucun jour encore disponible{at}."),
            };
            if yesterday.is_none() && latest.is_some() {
                line.push_str(" GRDF publie les relevés avec 1 à 2 jours de retard.");
            }
            if status["backfilling"].as_bool() == Some(true) {
                line.push_str(" Reprise de l'historique en cours.");
            }
            (Level::Ok, line)
        }
        _ => (Level::Info, "Inactive : Ostal ne se connecte pas à GRDF.".into()),
    }
}

/// L'état de la Bbox, d'après `View::status` (`state`, `devices`, `last_ok`).
pub fn bbox_line(status: &Value) -> (Level, String) {
    let n = status["devices"].as_u64().unwrap_or(0);
    match status["state"].as_str().unwrap_or("off") {
        "legacy" => (
            Level::Warn,
            "Ancien réglage de la box encore lu tel quel : reliez-la de nouveau.".into(),
        ),
        "unconfigured" => (
            Level::Warn,
            "Le mot de passe de la box manque : reliez-la de nouveau.".into(),
        ),
        "waiting" => (Level::Info, "Premier relevé en cours…".into()),
        "unreachable" => (
            Level::Warn,
            "La box ne répond pas : la présence est figée, le mode ne change pas.".into(),
        ),
        "busy" => (
            Level::Warn,
            "La box n'accepte pas de connexion pour l'instant : nouvel essai dans moins d'une heure."
                .into(),
        ),
        "no_session" => (
            Level::Error,
            "La box n'ouvre pas de session : vérifiez son mot de passe, puis reliez-la de nouveau."
                .into(),
        ),
        "refused" => (
            Level::Error,
            "La box refuse le mot de passe : donnez-lui le nouveau.".into(),
        ),
        "ok" => {
            let seen = match n {
                0 => "aucun appareil actif".to_string(),
                1 => "1 appareil actif".to_string(),
                n => format!("{n} appareils actifs"),
            };
            let at = status["last_ok"]
                .as_f64()
                .map(|t| format!(" (relevé à {})", clock_text(t)))
                .unwrap_or_default();
            (Level::Ok, format!("Box reliée : {seen} sur le Wi-Fi{at}."))
        }
        _ => (
            Level::Info,
            "Inactive : Ostal n'interroge pas la box, la présence ne suit que les raccourcis."
                .into(),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ostal_server::extensions::weather::Reading;
    use serde_json::json;

    fn status(place: Option<&str>, reading: bool, failing: bool) -> Status {
        Status {
            place: place.map(str::to_string),
            reading: reading.then_some(Reading {
                temperature: Some(7.4),
                humidity: Some(82.0),
                pressure: Some(1013.6),
                at: 1_764_250_200.0,
                hourly: Vec::new(),
            }),
            failing,
            hourly: Vec::new(),
        }
    }

    #[test]
    fn the_weather_says_its_state_and_keeps_a_failure_visible() {
        let (level, text) = weather_line(false, &status(None, false, false));
        assert_eq!(level, Level::Info);
        assert!(text.starts_with("Inactive"));
        assert!(weather_line(true, &status(None, false, false))
            .1
            .starts_with("Aucun lieu"));
        let (level, text) = weather_line(true, &status(Some("Lyon"), true, false));
        assert_eq!(level, Level::Ok);
        assert!(
            text.starts_with("Lyon : 7,4 °C · 82 % · 1014 hPa"),
            "{text}"
        );
        let (level, text) = weather_line(true, &status(Some("Lyon"), true, true));
        assert_eq!(level, Level::Warn);
        assert!(
            text.contains("a échoué") && text.contains("7,4 °C"),
            "{text}"
        );
        let (level, text) = weather_line(true, &status(Some("Lyon"), false, true));
        assert_eq!(level, Level::Warn);
        assert!(text.contains("a échoué"), "{text}");
    }

    #[test]
    fn somfy_and_the_box_say_their_state_without_account_or_address() {
        let s = |state: &str, n: u64| json!({"state": state, "devices": n});
        assert_eq!(somfy_line(&s("off", 0)).0, Level::Info);
        assert!(somfy_line(&s("unconfigured", 0)).1.contains("Aucun compte"));
        assert_eq!(
            somfy_line(&s("ok", 2)).1,
            "Connecté à Somfy : 2 volets dans Ostal."
        );
        assert_eq!(
            somfy_line(&s("ok", 1)).1,
            "Connecté à Somfy : 1 volet dans Ostal."
        );
        assert_eq!(somfy_line(&s("ok", 0)).0, Level::Warn);
        assert_eq!(somfy_line(&s("rejected", 0)).0, Level::Error);
        assert!(somfy_line(&s("offline", 2)).1.contains("dernière liste"));
        assert_eq!(somfy_last_error(&s("ok", 2)), None);
        assert!(
            somfy_last_error(&json!({"last_error": "Somfy ne répond pas."}))
                .unwrap()
                .contains("non transmis")
        );
        assert_eq!(bbox_line(&json!({"state": "off"})).0, Level::Info);
        assert_eq!(bbox_line(&json!({"state": "refused"})).0, Level::Error);
        assert_eq!(bbox_line(&json!({"state": "busy"})).0, Level::Warn);
        let (level, text) = bbox_line(&json!({"state": "no_session"}));
        assert_eq!(level, Level::Error);
        assert!(text.contains("n'ouvre pas de session"), "{text}");
        assert!(bbox_line(&json!({"state": "ok", "devices": 6}))
            .1
            .contains("6 appareils actifs"));
    }

    #[test]
    fn gazpar_says_yesterday_or_the_latest_day_and_its_troubles() {
        assert_eq!(gazpar_line(&json!({"state": "off"})).0, Level::Info);
        assert!(gazpar_line(&json!({"state": "unconfigured"}))
            .1
            .contains("identifiant"));
        let (level, text) = gazpar_line(&json!({"state": "ok",
            "yesterday": {"date": "2026-12-06", "kwh": 67.0, "m3": 6.0},
            "latest": {"date": "2026-12-06", "kwh": 67.0, "m3": 6.0}}));
        assert_eq!(level, Level::Ok);
        assert!(text.starts_with("Hier : 67,0 kWh (6 m³)"), "{text}");
        let (_, text) = gazpar_line(&json!({"state": "ok", "yesterday": null,
            "latest": {"date": "2026-12-05", "kwh": 89.5, "m3": null}, "backfilling": true}));
        assert!(
            text.starts_with("Dernier jour relevé, 5 déc. : 89,5 kWh")
                && text.contains("retard")
                && text.contains("historique"),
            "{text}"
        );
        for (state, word) in [
            ("rejected", "refusés"),
            ("verification", "CAPTCHA"),
            ("pce", "PCE"),
        ] {
            let (level, text) = gazpar_line(&json!({ "state": state }));
            assert_eq!(level, Level::Error, "{state}");
            assert!(text.contains(word), "{text}");
        }
        assert_eq!(gazpar_line(&json!({"state": "offline"})).0, Level::Warn);
        assert_eq!(gazpar_line(&json!({"state": "unexpected"})).0, Level::Warn);
        assert_eq!(m3_text(6.0), "6 m³");
        assert_eq!(m3_text(6.3), "6,3 m³");
    }

    #[test]
    fn linky_says_yesterday_and_its_troubles_without_meter_or_token() {
        assert_eq!(linky_line(&json!({"state": "off"})).0, Level::Info);
        assert!(linky_line(&json!({"state": "unconfigured"}))
            .1
            .contains("PRM"));
        let (level, text) =
            linky_line(&json!({"state": "ok", "yesterday": {"date": "2026-12-06", "kwh": 12.34}}));
        assert_eq!(level, Level::Ok);
        assert!(text.starts_with("Hier : 12,3 kWh"), "{text}");
        let (_, text) =
            linky_line(&json!({"state": "ok", "backfilling": true, "curve_unavailable": true}));
        assert!(
            text.contains("historique") && text.contains("Enedis"),
            "{text}"
        );
        assert_eq!(linky_line(&json!({"state": "rejected"})).0, Level::Error);
        assert!(linky_line(&json!({"state": "rejected"}))
            .1
            .contains("renouveler"));
        assert_eq!(linky_line(&json!({"state": "offline"})).0, Level::Warn);
        assert_eq!(linky_line(&json!({"state": "unexpected"})).0, Level::Warn);
    }
}
