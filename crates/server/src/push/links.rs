//! De quelle connexion vient chaque abonnement, et ce qu'on retient de ceux qui sont partis.
//!
//! Un abonnement créé par l'app web porte la connexion (téléphone, ordinateur) qui l'a fait, et
//! l'époque des sessions de la personne à ce moment. Il s'arrête quand quelqu'un le décide :
//! déconnexion, coupure depuis un autre écran, nouveau mot de passe, compte désactivé, accès retiré.
//! Une session qui **expire** (30 jours sans ouvrir l'app, 180 en tout) ne l'arrête pas : perdre les
//! alertes en silence serait pire. Il reste dans la liste des appareils, et l'app le rattache à la
//! nouvelle session quand la personne se reconnecte.
//!
//! - **Abonnements d'avant ce lien** : l'app les rattache à sa prochaine ouverture (elle renvoie son
//!   abonnement à chaque démarrage). D'ici là ils reçoivent comme avant, [`UNLINKED_S`] au plus :
//!   [`REMIND_S`] avant la fin, un message demande d'ouvrir l'app ; sans lui, rien ne s'arrête. On ne
//!   sait pas de quel appareil ils viennent : couper une connexion les oublie tous pour cette personne.
//! - **Accès retiré par une personne** : l'app web se réabonne seule à chaque démarrage ; ce renvoi
//!   automatique est refusé tant que « Autoriser » n'a pas été touché (`explicit`).
//! - **Parti sans refus** : le nom et les choix sont retenus, et repris quand le même appareil
//!   revient.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use protocol::wire::PushCategories;

use super::store::{Stored, Subscription};

/// Ce qu'un abonnement sans lien reçoit encore après la mise à jour.
pub const UNLINKED_S: f64 = 30.0 * 86_400.0;
/// Combien de temps avant la fin le message « Ouvrez Ostal » part (et au moins ce délai après lui).
pub const REMIND_S: f64 = 5.0 * 86_400.0;
/// Abonnements partis retenus au plus.
const FORMER_MAX: usize = 64;

/// Un abonnement parti.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Former {
    pub user_id: String,
    /// Absent si l'abonnement n'avait pas de lien, ou si la même connexion en a encore un autre.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection_id: Option<String>,
    /// SHA-256 de l'adresse : de quoi la reconnaître, pas de quoi écrire à l'appareil.
    pub endpoint_hash: String,
    pub label: String,
    #[serde(default)]
    pub categories: PushCategories,
    /// Une personne a retiré l'accès (et non : parti avec sa connexion).
    #[serde(default)]
    pub refused: bool,
    pub at: f64,
}

/// L'état d'un abonnement au regard de sa connexion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Link {
    /// Reçoit.
    Alive,
    /// Ne reçoit pas, pour l'instant (compte désactivé).
    Paused,
    /// Ne recevra plus : à oublier.
    Dead,
}

/// La connexion qui demande un abonnement, et l'époque de sa session.
#[derive(Debug, Clone, Copy)]
pub struct Origin<'a> {
    pub connection_id: &'a str,
    pub epoch: u64,
}

/// Dit l'état d'un abonnement d'après sa personne et l'époque de sa session (`None` : sans lien).
pub type LinkFilter = std::sync::Arc<dyn Fn(&str, Option<u64>) -> Link + Send + Sync>;

fn hash(endpoint: &str) -> String {
    hex::encode(Sha256::digest(endpoint.as_bytes()))
}

/// L'état de `sub`. Sans propriétaire (aucun compte à l'époque) ou sans filtre : il reçoit.
pub fn link_of(
    sub: &Subscription,
    unlinked_until: Option<f64>,
    now: f64,
    filter: Option<&LinkFilter>,
) -> Link {
    let (Some(filter), Some(user)) = (filter, &sub.user_id) else {
        return Link::Alive;
    };
    if deadline(sub, unlinked_until).is_some_and(|t| now >= t) {
        return Link::Dead;
    }
    filter(user, sub.connection_id.is_some().then_some(sub.epoch))
}

/// L'échéance d'un abonnement sans lien : [`REMIND_S`] après le message au moins. Aucune tant que le
/// service de push n'a pas accepté ce message : jamais d'arrêt sans avoir prévenu cet appareil
/// (serveur éteint, réseau coupé, notifications ou compte désactivés entre-temps).
fn deadline(sub: &Subscription, unlinked_until: Option<f64>) -> Option<f64> {
    if sub.connection_id.is_some() {
        return None;
    }
    Some(unlinked_until?.max(sub.reminded_at? + REMIND_S))
}

/// Les abonnements sans lien à prévenir maintenant : bientôt finis, qui reçoivent encore, et pas
/// encore prévenus.
pub fn to_remind(stored: &Stored, now: f64, filter: Option<&LinkFilter>) -> Vec<String> {
    let due = stored.unlinked_until.is_some_and(|t| now >= t - REMIND_S);
    if !due || !stored.enabled {
        return Vec::new();
    }
    let waiting = stored
        .subscriptions
        .iter()
        .filter(|s| s.connection_id.is_none() && s.user_id.is_some() && s.reminded_at.is_none())
        .filter(|s| link_of(s, None, now, filter) == Link::Alive);
    waiting.map(|s| s.id.clone()).collect()
}

/// Au chargement : s'il y a des abonnements sans lien, leur échéance (une seule fois). `true` : à
/// enregistrer.
pub fn set_deadline(stored: &mut Stored, now: f64) -> bool {
    let needed = stored.unlinked_until.is_none()
        && stored
            .subscriptions
            .iter()
            .any(|s| s.connection_id.is_none());
    if needed {
        stored.unlinked_until = Some(now + UNLINKED_S);
    }
    needed
}

/// Retire les abonnements que `gone` désigne et les retient ; rend leur nombre.
pub fn retire(
    stored: &mut Stored,
    refused: bool,
    now: f64,
    gone: impl Fn(&Subscription) -> bool,
) -> usize {
    let (out, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut stored.subscriptions)
        .into_iter()
        .partition(|s| gone(s));
    stored.subscriptions = kept;
    let n = out.len();
    for sub in out {
        let Some(user_id) = sub.user_id else { continue };
        // Un autre abonnement de la même connexion vit encore : le refus ne vaut que pour l'adresse.
        let shared = stored.subscriptions.iter().any(|s| {
            s.connection_id.is_some()
                && s.connection_id == sub.connection_id
                && s.user_id.as_deref() == Some(&user_id)
        });
        let endpoint_hash = hash(&sub.endpoint);
        stored
            .former
            .retain(|f| !(f.user_id == user_id && f.endpoint_hash == endpoint_hash));
        stored.former.push(Former {
            user_id,
            connection_id: sub.connection_id.filter(|_| !shared),
            endpoint_hash,
            label: sub.label,
            categories: sub.categories,
            refused,
            at: now,
        });
    }
    // Trop : les plus anciens partent, les refus en dernier.
    while stored.former.len() > FORMER_MAX {
        let i = stored.former.iter().position(|f| !f.refused).unwrap_or(0);
        stored.former.remove(i);
    }
    n
}

/// L'accès de cet appareil a été retiré, et personne n'a touché « Autoriser ».
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Refused;

/// Un abonnement arrive pour `user_id`. `Err(Refused)` : une personne a retiré l'accès de cet appareil, et
/// personne n'a touché « Autoriser » depuis. `Ok(Some)` : l'appareil revient, avec ce qu'il avait.
pub fn admit(
    stored: &mut Stored,
    user_id: &str,
    connection_id: Option<&str>,
    endpoint: &str,
    explicit: bool,
) -> Result<Option<Former>, Refused> {
    let endpoint_hash = hash(endpoint);
    let same = |f: &Former| {
        f.user_id == user_id
            && (f.endpoint_hash == endpoint_hash
                || (f.connection_id.is_some() && f.connection_id.as_deref() == connection_id))
    };
    let already = stored
        .subscriptions
        .iter()
        .any(|s| s.endpoint == endpoint && s.user_id.as_deref() == Some(user_id));
    if !explicit && !already && stored.former.iter().any(|f| f.refused && same(f)) {
        return Err(Refused);
    }
    let last = stored.former.iter().rev().find(|f| same(f)).cloned();
    stored.former.retain(|f| !same(f));
    Ok(last)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn sub(endpoint: &str, connection: Option<&str>) -> Subscription {
        serde_json::from_value(serde_json::json!({
            "id": endpoint, "endpoint": endpoint, "p256dh": "", "auth": "", "label": endpoint,
            "created_at": 0.0, "user_id": "lea", "connection_id": connection,
        }))
        .unwrap()
    }

    #[test]
    fn an_unlinked_subscription_stops_at_the_deadline_and_linked_ones_do_not() {
        let filter: LinkFilter = Arc::new(|_, _| Link::Alive);
        let mut stored = Stored {
            subscriptions: vec![sub("a", None), sub("b", Some("tel-1"))],
            ..Stored::default()
        };
        assert!(set_deadline(&mut stored, 1000.0));
        assert!(!set_deadline(&mut stored, 5000.0), "une seule fois");
        let until = stored.unlinked_until;
        assert_eq!(
            link_of(&stored.subscriptions[0], until, 1e12, Some(&filter)),
            Link::Alive,
            "pas prévenu : pas d'arrêt"
        );
        stored.subscriptions[0].reminded_at = Some(1000.0 + UNLINKED_S - REMIND_S);
        let state = |i: usize, now| link_of(&stored.subscriptions[i], until, now, Some(&filter));
        assert_eq!(state(0, 1000.0 + UNLINKED_S - 1.0), Link::Alive);
        assert_eq!(state(0, 1000.0 + UNLINKED_S), Link::Dead);
        assert_eq!(state(1, 1000.0 + UNLINKED_S), Link::Alive);
        // Tous rattachés : pas d'échéance à poser.
        let mut linked = Stored {
            subscriptions: vec![sub("b", Some("tel-1"))],
            ..Stored::default()
        };
        assert!(!set_deadline(&mut linked, 1000.0));
    }

    #[test]
    fn a_device_is_reminded_near_the_end_and_keeps_five_days_after_that() {
        let filter: LinkFilter = Arc::new(|u, _| {
            if u == "lea" {
                Link::Alive
            } else {
                Link::Paused
            }
        });
        let mut paused = sub("c", None);
        paused.user_id = Some("sam".into());
        let mut stored = Stored {
            subscriptions: vec![sub("a", None), sub("b", Some("tel-1")), paused],
            unlinked_until: Some(UNLINKED_S),
            ..Stored::default()
        };
        let day = 86_400.0;
        assert!(to_remind(&stored, 24.9 * day, Some(&filter)).is_empty());
        assert_eq!(to_remind(&stored, 25.0 * day, Some(&filter)), ["a"]);
        stored.enabled = false;
        assert!(to_remind(&stored, 40.0 * day, Some(&filter)).is_empty());
        stored.enabled = true;
        // Prévenu en retard : cinq jours de plus.
        assert_eq!(to_remind(&stored, 40.0 * day, Some(&filter)), ["a"]);
        stored.subscriptions[0].reminded_at = Some(40.0 * day);
        assert!(to_remind(&stored, 41.0 * day, Some(&filter)).is_empty());
        let until = stored.unlinked_until;
        assert_eq!(deadline(&stored.subscriptions[0], until), Some(45.0 * day));
        // Le compte désactivé pendant ce temps n'a pas été prévenu : il n'a pas d'échéance.
        assert_eq!(deadline(&stored.subscriptions[2], until), None);
    }

    #[test]
    fn a_refusal_covers_the_connection_only_when_nothing_else_of_it_remains() {
        let mut stored = Stored {
            subscriptions: vec![sub("a", Some("tel-1")), sub("b", Some("tel-1"))],
            ..Stored::default()
        };
        assert_eq!(retire(&mut stored, true, 1.0, |s| s.id == "a"), 1);
        assert_eq!(
            admit(&mut stored, "lea", Some("tel-1"), "a", false),
            Err(Refused)
        );
        assert_eq!(
            admit(&mut stored, "lea", Some("tel-1"), "b", false),
            Ok(None)
        );
        assert_eq!(
            admit(&mut stored, "lea", Some("tel-1"), "c", false),
            Ok(None)
        );
        retire(&mut stored, true, 2.0, |s| s.id == "b");
        assert_eq!(
            admit(&mut stored, "lea", Some("tel-1"), "c", false),
            Err(Refused)
        );
        // Une autre personne sur le même téléphone n'est pas concernée.
        assert_eq!(
            admit(&mut stored, "sam", Some("tel-1"), "b", false),
            Ok(None)
        );
        assert!(admit(&mut stored, "lea", Some("tel-1"), "c", true)
            .unwrap()
            .is_some());
    }

    #[test]
    fn the_memory_of_past_subscriptions_is_bounded_and_keeps_refusals_longest() {
        let mut stored = Stored::default();
        stored.subscriptions.push(sub("refus", None));
        retire(&mut stored, true, 0.0, |_| true);
        for i in 0..FORMER_MAX + 5 {
            stored.subscriptions.push(sub(&format!("e{i}"), None));
            retire(&mut stored, false, i as f64, |_| true);
        }
        assert_eq!(stored.former.len(), FORMER_MAX);
        assert!(stored.former[0].refused);
    }
}
