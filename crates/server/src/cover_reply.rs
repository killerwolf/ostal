//! La réponse d'un ordre de volet d'**extension** (Somfy) demandé par une règle (#40).
//!
//! Le moteur d'automatisations ne pilote pas lui-même ces volets : il émet
//! `Event::CoverRequested`, que la pompe d'événements passe au hub, qui met l'ordre dans la file de
//! l'extension ; l'ordre part plus tard, depuis un autre fil. Pour que la règle sache si l'ordre est
//! vraiment parti, elle inscrit ici une attente ([`register`]) et met son numéro dans l'événement ;
//! la pompe la reprend ([`take`]) et la donne avec l'ordre, et le fil de l'extension y répond.
//! « Changer le mode » (`Event::HomeModeRequested`) emploie la même attente : le hub y répond une fois
//! le mode enregistré, ou dit pourquoi il ne l'est pas.
//!
//! Une attente abandonnée (ordre remplacé par un plus récent, file vidée, extension éteinte) se
//! lit côté règle comme une erreur de réception.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use tokio::sync::oneshot;

/// Pourquoi l'ordre n'est pas parti.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    /// En français, sans adresse ni code.
    pub why: String,
    /// Un nouvel essai, un peu plus tard, a des chances de passer (Somfy ne répondait pas).
    pub retry: bool,
}

/// Le résultat d'un ordre.
pub type Outcome = Result<(), Failure>;
/// Le côté qui répond (le fil de l'extension, ou le hub si l'ordre est refusé tout de suite).
pub type Reply = oneshot::Sender<Outcome>;

static NEXT: AtomicU64 = AtomicU64::new(1);
static WAITING: Mutex<Option<HashMap<u64, Reply>>> = Mutex::new(None);

/// Inscrit une attente : son numéro (à mettre dans `Event::CoverRequested`) et le côté qui
/// attend.
pub fn register() -> (u64, oneshot::Receiver<Outcome>) {
    let (tx, rx) = oneshot::channel();
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    WAITING
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(HashMap::new)
        .insert(id, tx);
    (id, rx)
}

/// Reprend l'attente de ce numéro (une seule fois). `0` ou numéro inconnu : `None`.
pub fn take(id: u64) -> Option<Reply> {
    WAITING
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_mut()
        .and_then(|m| m.remove(&id))
}

/// Répond, si quelqu'un attend encore.
pub fn answer(reply: Option<Reply>, outcome: Outcome) {
    if let Some(reply) = reply {
        let _ = reply.send(outcome);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_waiting_order_is_taken_once_and_answered() {
        let (id, mut rx) = register();
        let reply = take(id);
        assert!(reply.is_some());
        assert!(take(id).is_none());
        assert!(take(0).is_none());
        answer(reply, Ok(()));
        assert_eq!(rx.try_recv(), Ok(Ok(())));
        // Abandonnée sans réponse : le côté qui attend le voit.
        let (id, mut rx) = register();
        drop(take(id));
        assert!(rx.try_recv().is_err());
    }
}
