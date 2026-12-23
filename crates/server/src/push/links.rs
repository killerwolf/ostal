//! À quelle connexion tient chaque abonnement, et ce qu'on retient de ceux qui sont partis.
//!
//! Un abonnement créé par l'app web porte la connexion (téléphone, ordinateur) qui l'a fait : il vit
//! autant qu'elle. Déconnexion, coupure depuis un autre écran, expiration, nouveau mot de passe : le
//! fil n'envoie plus rien, et l'abonnement est oublié.
//!
//! - **Abonnements d'avant ce lien** : l'app les rattache à sa prochaine ouverture (elle renvoie son
//!   abonnement à chaque démarrage). D'ici là ils reçoivent comme avant, [`UNLINKED_S`] au plus, et
//!   plus du tout dès que le mot de passe de la personne change.
//! - **Accès retiré par une personne** : l'app web se réabonne seule à chaque démarrage ; ce renvoi
//!   automatique est refusé tant que « Autoriser » n'a pas été touché (`explicit`).
//! - **Parti avec sa connexion** : le nom et les choix sont retenus, et repris quand le même appareil
//!   se reconnecte.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use protocol::wire::PushCategories;

use super::store::{Stored, Subscription};

/// Ce qu'un abonnement sans lien reçoit encore après la mise à jour : 30 jours, la durée d'une
/// connexion inutilisée.
pub const UNLINKED_S: f64 = 30.0 * 86_400.0;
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

/// Dit l'état d'un abonnement d'après sa personne et sa connexion (`None` : sans lien).
pub type LinkFilter = std::sync::Arc<dyn Fn(&str, Option<&str>) -> Link + Send + Sync>;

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
    if sub.connection_id.is_none() && unlinked_until.is_some_and(|t| now >= t) {
        return Link::Dead;
    }
    filter(user, sub.connection_id.as_deref())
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
