//! « Demandes à valider » : ce qu'un agent d'IA demande par le serveur MCP et qui attend l'accord
//! d'une personne (`docs/agents-ia.md`). Logique pure et phrases françaises, les mêmes que celles
//! de l'app web (`crates/server/web/agents.js`).
//!
//! Le serveur ne rend que du texte qu'il a fabriqué lui-même et le libellé de l'agent. Rien de
//! tout cela n'est une consigne : l'app l'affiche en texte brut.

use std::time::Duration;

use serde_json::Value;

use crate::net::NetError;

/// La liste des demandes en attente de la personne connectée.
pub const PATH: &str = "/api/agent-requests";

/// Le libellé de l'agent est choisi librement : coupé, avec « … », au-delà.
const AGENT_MAX: usize = 300;
const UNKNOWN_AGENT: &str = "Un agent d'IA";

/// Une carte.
#[derive(Debug, Clone, PartialEq)]
pub struct AgentRequest {
    pub id: String,
    pub agent: String,
    /// Ce que l'action fera, exactement : la phrase du serveur.
    pub text: String,
    /// Pourquoi elle attend un accord.
    pub details: Vec<String>,
    /// Les automatismes qu'elle ferait partir.
    pub rules: Vec<String>,
    pub created: f64,
    pub expires: f64,
}

impl AgentRequest {
    /// « Claude Code demande ».
    pub fn title(&self) -> String {
        format!("{} demande", self.agent)
    }

    /// « de Claude Code », ou « d'un agent d'IA » quand il n'a pas de nom.
    pub fn of_agent(&self) -> String {
        if self.agent == UNKNOWN_AGENT {
            "d'un agent d'IA".to_string()
        } else {
            format!("de {}", self.agent)
        }
    }
}

/// La route de la décision. « Autoriser » porte sur cette demande, telle qu'elle est affichée.
pub fn decision_path(id: &str, approve: bool) -> String {
    let verb = if approve { "approve" } else { "refuse" };
    format!("{PATH}/{id}/{verb}")
}

/// Tout entier : ce qu'on autorise ne se lit jamais à moitié, et la carte défile.
fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_string()
}

fn list(value: &Value) -> Vec<String> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter(|v| v.is_string())
        .map(text)
        .collect()
}

fn short(mut label: String) -> String {
    if let Some((end, _)) = label.char_indices().nth(AGENT_MAX) {
        label.truncate(end);
        label.push('…');
    }
    label
}

fn is_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Les cartes à montrer : seulement celles qui ont un identifiant et une échéance, pas encore
/// expirées, les plus anciennes d'abord.
pub fn cards(response: &Value, now: f64) -> Vec<AgentRequest> {
    let mut cards: Vec<AgentRequest> = response["requests"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| {
            let id = r["id"].as_str().filter(|id| is_id(id))?;
            let expires = r["expires"].as_f64().filter(|e| *e > now)?;
            let agent = short(text(&r["agent"]));
            Some(AgentRequest {
                id: id.to_string(),
                agent: if agent.is_empty() {
                    UNKNOWN_AGENT.to_string()
                } else {
                    agent
                },
                text: text(&r["text"]),
                details: list(&r["details"]),
                rules: list(&r["rules"]),
                created: r["created"].as_f64().unwrap_or(0.0),
                expires,
            })
        })
        .collect();
    cards.sort_by(|a, b| a.created.total_cmp(&b.created));
    cards
}

/// Le temps qui reste, en toutes lettres : « 4 min 12 s », « 45 s », « expirée ».
pub fn remaining_text(expires: f64, now: f64) -> String {
    let left = (expires - now).ceil();
    if !left.is_finite() || left <= 0.0 {
        return "expirée".into();
    }
    let left = left as u64;
    match (left / 60, left % 60) {
        (0, s) => format!("{s} s"),
        (m, 0) => format!("{m} min"),
        (m, s) => format!("{m} min {s} s"),
    }
}

/// Ce que dit la carte : « Expire dans 4 min 12 s ».
pub fn expiry_text(expires: f64, now: f64) -> String {
    match remaining_text(expires, now).as_str() {
        "expirée" => "Expirée".into(),
        left => format!("Expire dans {left}"),
    }
}

/// « Elle ferait partir 2 automatismes : « A », « B ». » (rien quand il n'y en a pas).
pub fn rules_text(rules: &[String]) -> Option<String> {
    let names = rules
        .iter()
        .map(|n| format!("« {n} »"))
        .collect::<Vec<_>>()
        .join(", ");
    match rules.len() {
        0 => None,
        1 => Some(format!("Elle ferait partir l'automatisme {names}.")),
        n => Some(format!("Elle ferait partir {n} automatismes : {names}.")),
    }
}

/// Un serveur plus ancien n'a pas la route.
pub fn is_missing_route(error: &NetError) -> bool {
    matches!(
        error,
        NetError::Api {
            status: 404 | 405,
            ..
        }
    )
}

/// Ce que dit l'app quand « Autoriser » ou « Refuser » échoue.
pub fn decision_error(error: &NetError) -> &'static str {
    match error {
        NetError::Api { status: 404, .. } => {
            "Cette demande n'existe plus (expirée, déjà traitée ou agent révoqué)."
        }
        NetError::Api { status: 400, .. } => "Cette demande n'est plus à valider.",
        NetError::Api { status: 403, .. } => {
            "Ce compte n'a pas le droit d'autoriser cette demande."
        }
        NetError::Unreachable(_) | NetError::Timeout => {
            "La maison ne répond pas : réessayez dans un instant."
        }
        _ => "Impossible de répondre pour l'instant.",
    }
}

/// Dans combien de temps revoir la liste : vite quand une demande attend, doucement sinon.
pub fn refresh_delay(waiting: bool) -> Duration {
    Duration::from_secs(if waiting { 5 } else { 20 })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const ID: &str = "0123456789abcdef0123456789abcdef";

    fn card(id: &str, created: f64, expires: Value) -> Value {
        json!({"id": id, "agent": "Claude Code", "text": "Mettre la maison en mode Vacances.",
               "details": [], "rules": [], "created": created, "expires": expires})
    }

    // Les mêmes cas que `crates/server/web/agents.test.mjs`.
    #[test]
    fn the_time_left_is_spelled_out() {
        for (now, expected) in [
            (100.0, "5 min"),
            (148.0, "4 min 12 s"),
            (355.0, "45 s"),
            (399.2, "1 s"),
            (400.0, "expirée"),
            (500.0, "expirée"),
        ] {
            assert_eq!(remaining_text(400.0, now), expected, "{now}");
        }
        assert_eq!(remaining_text(f64::NAN, 0.0), "expirée");
        assert_eq!(expiry_text(400.0, 124.0), "Expire dans 4 min 36 s");
        assert_eq!(expiry_text(400.0, 400.0), "Expirée");
    }

    #[test]
    fn only_well_formed_and_living_requests_oldest_first() {
        let b = "b".repeat(32);
        let response = json!({"requests": [
            card(&b, 300.0, json!(700)),
            card(ID, 200.0, json!(400)),
            card("pas-un-id", 1.0, json!(400)),
            card(&"A".repeat(32), 1.0, json!(400)),
            card(&"c".repeat(32), 1.0, json!(50)),
            card(&"d".repeat(32), 1.0, json!("bientôt")),
            null,
            "texte",
        ]});
        let ids: Vec<String> = cards(&response, 100.0).into_iter().map(|c| c.id).collect();
        assert_eq!(ids, vec![ID.to_string(), b]);
        for nothing in [json!({}), json!(null), json!({"requests": "x"})] {
            assert!(cards(&nothing, 0.0).is_empty());
        }
    }

    #[test]
    fn what_is_being_approved_is_never_cut_and_never_interpreted() {
        let names: Vec<String> = (1..=12).map(|n| format!("Règle {n}")).collect();
        let response = json!({"requests": [{"id": ID, "agent": 5, "text": "é".repeat(1000),
            "details": ["ok", 3, null, "<b>"], "rules": names, "expires": 400}]});
        let c = &cards(&response, 0.0)[0];
        assert_eq!(c.title(), "Un agent d'IA demande");
        assert_eq!(c.of_agent(), "d'un agent d'IA");
        assert_eq!(c.text.chars().count(), 1000);
        assert_eq!(c.details, ["ok", "<b>"]);
        let sentence = rules_text(&c.rules).unwrap();
        assert!(sentence.starts_with("Elle ferait partir 12 automatismes"));
        assert!(sentence.ends_with("« Règle 12 »."), "{sentence}");
    }

    #[test]
    fn a_very_long_agent_label_is_cut_with_a_mark() {
        let response = json!({"requests": [{"id": ID, "agent": "é".repeat(400), "expires": 400}]});
        let agent = &cards(&response, 0.0)[0].agent;
        assert_eq!(agent.chars().count(), AGENT_MAX + 1);
        assert!(agent.ends_with('…'));
    }

    #[test]
    fn rules_errors_and_pace_say_the_same_as_the_web_app() {
        assert_eq!(rules_text(&[]), None);
        assert_eq!(
            rules_text(&["Nuit".into()]).unwrap(),
            "Elle ferait partir l'automatisme « Nuit »."
        );
        assert_eq!(
            rules_text(&["A".into(), "B".into()]).unwrap(),
            "Elle ferait partir 2 automatismes : « A », « B »."
        );
        let api = |status| NetError::Api {
            status,
            code: None,
            detail: None,
            retry_after_s: None,
        };
        assert!(decision_error(&api(404)).contains("n'existe plus"));
        assert!(decision_error(&api(400)).contains("n'est plus à valider"));
        assert!(decision_error(&api(403)).contains("pas le droit"));
        assert!(decision_error(&NetError::Timeout).contains("ne répond pas"));
        assert!(decision_error(&api(500)).contains("Impossible"));
        assert!(is_missing_route(&api(404)) && is_missing_route(&api(405)));
        assert!(!is_missing_route(&api(500)) && !is_missing_route(&NetError::Timeout));
        assert_eq!(refresh_delay(false), Duration::from_secs(20));
        assert_eq!(refresh_delay(true), Duration::from_secs(5));
    }
}
