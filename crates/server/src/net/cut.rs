//! Couper une connexion (un téléphone perdu, un ordinateur rendu) : une seule fonction pour l'app web
//! (`DELETE /api/me/installations/{id}`) et la fenêtre d'Ostal Server. Tout ce qui vient d'elle tombe
//! avec elle : sa session, ses raccourcis, son widget, les agents d'IA qu'elle a créés et ses
//! notifications.

use protocol::wire::{ApiError, ErrorCode};

use super::Auth;
use crate::audit::{Action, Entry, Who};
use crate::hub::Hub;
use crate::security::agent_tokens;

/// Coupe la connexion `id`. `user_id` : limite à une personne (l'API) ; `None` : la fenêtre du
/// serveur. `Ok(false)` : elle n'existait pas, et rien ne venait d'elle.
///
/// L'ordre compte. Sa session est **refusée d'abord** : plus aucune préparation en cours ne peut
/// installer un jeton ou un agent (chacune revérifie la session sous son verrou). Les accès tombent
/// ensuite, et la session n'est effacée qu'à la fin : si une écriture échoue (disque plein), la
/// réponse est une erreur, la connexion reste dans la liste, et recommencer reprend tout.
///
/// Peut attendre quelques secondes (une signature de raccourcis en cours) : à appeler hors d'une
/// tâche asynchrone.
pub fn cut_connection(
    auth: &Auth,
    hub: Option<&Hub>,
    user_id: Option<&str>,
    id: &str,
    who: &Who,
) -> Result<bool, ApiError> {
    // Son nom et sa personne, pris avant la coupure : après, la connexion n'existe plus.
    let (names, owners): (Vec<String>, Vec<String>) = auth
        .sessions
        .connections()
        .into_iter()
        .filter(|c| c.id == id && user_id.is_none_or(|u| u == c.user_id))
        .map(|c| (c.name, c.user_id))
        .unzip();
    let name = names.into_iter().next().unwrap_or_default();
    let mut found = auth.sessions.block_connection(user_id, id) > 0;
    // Chacun est essayé, même si un autre échoue.
    let mut failed = false;
    if let Some(hub) = hub {
        match hub.revoke_installation_tokens(user_id, id) {
            Ok(n) => found |= n > 0,
            Err(_) => failed = true,
        }
        match hub.push().drop_connection(user_id, id, &owners) {
            Ok(n) => found |= n > 0,
            Err(_) => failed = true,
        }
    }
    let agents =
        agent_tokens::revoke_connection(auth.accounts.dir(), user_id, id).unwrap_or_else(|e| {
            log::error!("agents d'IA d'une connexion non révoqués : {e:#}");
            failed = true;
            Vec::new()
        });
    found |= !agents.is_empty();
    if !failed {
        if let Err(e) = auth.sessions.cut_connection(user_id, id) {
            log::error!("coupure d'une connexion non enregistrée : {e:#}");
            failed = true;
        }
    }
    let result = if failed {
        Err(ApiError::with_detail(
            ErrorCode::Internal,
            "la coupure n'a pas pu être enregistrée en entier (disque plein ?) : recommencez",
        ))
    } else {
        Ok(found)
    };
    if let Some(hub) = hub {
        for agent in &agents {
            hub.audit()
                .record(Entry::new(Action::AgentRevoked, who).target(&agent.label));
        }
        if found || failed {
            hub.audit().record(
                Entry::new(Action::ConnectionCut, who)
                    .target(name)
                    .outcome(&result),
            );
        }
    }
    result
}
