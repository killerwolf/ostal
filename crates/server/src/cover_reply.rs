//! La réponse d'un ordre : l'appareil a-t-il obéi ? Deux cas : un ordre de volet d'**extension**
//! (Somfy) demandé par une règle (#40), et une commande envoyée par une personne (`Hub::track`).
//!
//! Le moteur d'automatisations ne pilote pas lui-même ces volets : il émet
//! `Event::CoverRequested`, que la pompe d'événements passe au hub, qui met l'ordre dans la file de
//! l'extension ; l'ordre part plus tard, depuis un autre fil. Pour que la règle sache si l'ordre est
//! vraiment parti, elle inscrit ici une attente ([`register`]) et met son numéro dans l'événement ;
//! la pompe la reprend ([`take`]) et la donne avec l'ordre, et le fil de l'extension y répond.
//! Pour une personne, l'attente voyage dans `Command::SetOnOff` ou `Command::SetCover` (`request`) :
//! la tâche Matter y répond quand l'appareil a obéi, refusé ou n'a rien dit.
//! « Changer le mode » (`Event::HomeModeRequested`) emploie la même attente : le hub y répond une fois
//! le mode enregistré, ou dit pourquoi il ne l'est pas.
//!
//! Une attente abandonnée (ordre remplacé par un plus récent, file vidée, extension éteinte) se
//! lit côté règle comme une erreur de réception.
//!
//! Une personne apprend trois fins possibles ([`End`]) : obéi, non exécuté, ou **on ne sait pas**
//! (aucune réponse à temps : l'appareil a pu obéir). Une règle, elle, ne connaît que l'échec.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex};

use tokio::sync::oneshot;

use crate::automation::Undelivered;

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

/// La fin d'un ordre, dite à la personne qui l'a donné. Les textes sont en français.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum End {
    Done,
    /// Un vrai refus, ou un ordre jamais parti.
    NotDone(String),
    /// Parti (ou peut-être parti), sans réponse : l'appareil a pu obéir.
    Unknown(String),
}

/// Le côté qui répond (le fil de l'extension, ou le hub si l'ordre est refusé tout de suite).
pub enum Reply {
    Rule(oneshot::Sender<Outcome>),
    Person(oneshot::Sender<End>),
}

/// L'erreur d'une commande dont on est **sûr** qu'elle n'a pas été exécutée. Toute autre erreur d'une
/// commande Matter (délai dépassé, réponse illisible) laisse la fin inconnue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotDone {
    /// L'appareil a répondu non (statut Matter).
    Refused(u64),
    /// Rien n'est parti : pourquoi.
    NotSent(&'static str),
}

impl std::fmt::Display for NotDone {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NotDone::Refused(status) => {
                write!(f, "commande refusée par l'appareil (statut {status:#04x})")
            }
            NotDone::NotSent(why) => f.write_str(why),
        }
    }
}

impl std::error::Error for NotDone {}

/// Le prochain numéro. Il part de l'heure du démarrage (en microsecondes) : un numéro n'est jamais
/// rendu deux fois, même après un redémarrage du serveur (une app qui attend encore la fin d'un
/// ordre ne prend pas celle d'un autre, et le journal garde une ligne par ordre).
static NEXT: LazyLock<AtomicU64> = LazyLock::new(|| {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    AtomicU64::new(since.map_or(1, |d| d.as_micros() as u64))
});
static WAITING: Mutex<Option<HashMap<u64, Reply>>> = Mutex::new(None);

/// Inscrit une attente : son numéro (à mettre dans `Event::CoverRequested`) et le côté qui
/// attend.
pub fn register() -> (u64, oneshot::Receiver<Outcome>) {
    let (tx, rx) = oneshot::channel();
    (insert(Reply::Rule(tx)), rx)
}

/// Comme [`register`], pour une personne : elle distingue « non exécuté » de « on ne sait pas ».
pub fn register_person() -> (u64, oneshot::Receiver<End>) {
    let (tx, rx) = oneshot::channel();
    (insert(Reply::Person(tx)), rx)
}

fn insert(reply: Reply) -> u64 {
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    WAITING
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(HashMap::new)
        .insert(id, reply);
    id
}

/// Reprend l'attente de ce numéro (une seule fois). `0` ou numéro inconnu : `None`.
pub fn take(id: u64) -> Option<Reply> {
    WAITING
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_mut()
        .and_then(|m| m.remove(&id))
}

/// Le résultat d'une commande Matter, dit simplement (le texte brut reste au journal technique).
pub fn of_device(result: &anyhow::Result<()>) -> End {
    let Err(e) = result else { return End::Done };
    let why = protocol::status::unreachable_reason(&format!("{e:#}")).to_string();
    match e.downcast_ref::<NotDone>() {
        Some(NotDone::Refused(_)) => End::NotDone("l'appareil a refusé l'ordre".into()),
        _ if surely_not_done(e) => End::NotDone(why),
        _ => End::Unknown(why),
    }
}

/// Est-on sûr que l'ordre n'a pas été exécuté ? Deux erreurs le disent : [`NotDone`], et
/// [`Undelivered::NotConnected`], que les règles emploient pour réessayer.
fn surely_not_done(error: &anyhow::Error) -> bool {
    error.downcast_ref::<NotDone>().is_some()
        || error.downcast_ref::<Undelivered>() == Some(&Undelivered::NotConnected)
}

/// La phrase du journal technique pour une commande qui n'a pas abouti : elle dit la même chose que
/// l'app (« échec » ou « non confirmé »).
pub fn failure_word(error: &anyhow::Error) -> &'static str {
    if surely_not_done(error) {
        "échec"
    } else {
        "non confirmé"
    }
}

/// Répond, si quelqu'un attend encore. Un échec, ici, est sûr : l'ordre n'a pas été exécuté.
pub fn answer(reply: Option<Reply>, outcome: Outcome) {
    match reply {
        Some(Reply::Rule(tx)) => drop(tx.send(outcome)),
        Some(Reply::Person(tx)) => drop(tx.send(match outcome {
            Ok(()) => End::Done,
            Err(failure) => End::NotDone(failure.why),
        })),
        None => {}
    }
}

/// L'ordre est peut-être parti, sans réponse : une règle le lit comme un échec, une personne comme
/// « on ne sait pas ».
pub fn answer_unknown(reply: Option<Reply>, failure: Failure) {
    match reply {
        Some(Reply::Person(tx)) => drop(tx.send(End::Unknown(failure.why))),
        reply => answer(reply, Err(failure)),
    }
}

/// Répond avec le résultat d'une commande Matter (seules les personnes les suivent ainsi).
pub fn answer_device(reply: Option<Reply>, result: &anyhow::Result<()>) {
    if let Some(Reply::Person(tx)) = reply {
        let _ = tx.send(of_device(result));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un délai dépassé ne veut pas dire « non exécuté » : seul un refus de l'appareil, ou un ordre
    /// jamais parti, le dit.
    #[test]
    fn only_a_refusal_or_an_order_never_sent_is_not_done() {
        use anyhow::Context;
        assert_eq!(of_device(&Ok(())), End::Done);
        assert_eq!(
            of_device(&Err(NotDone::Refused(1).into())),
            End::NotDone("l'appareil a refusé l'ordre".into())
        );
        let not_sent = Err(NotDone::NotSent("appareil non connecté pour l'instant"));
        assert_eq!(
            of_device(&not_sent.context("Lampe")),
            End::NotDone("ne répond pas".into())
        );
        let offline = anyhow::Error::from(Undelivered::NotConnected).context("Lampe");
        assert_eq!(failure_word(&offline), "échec");
        assert_eq!(
            of_device(&Err(offline)),
            End::NotDone("ne répond pas".into())
        );
        let silent = Undelivered::NoAnswer("pas de réponse à la commande".into()).into();
        assert_eq!(failure_word(&silent), "non confirmé");
        assert_eq!(
            of_device(&Err(silent)),
            End::Unknown("ne répond pas".into())
        );
        for raw in ["pas de réponse à la commande", "réponse de commande vide"] {
            let error = anyhow::anyhow!("{raw}");
            assert_eq!(failure_word(&error), "non confirmé");
            assert_eq!(
                of_device(&Err(error)),
                End::Unknown("ne répond pas".into()),
                "{raw}"
            );
        }
    }

    #[test]
    fn a_person_learns_that_the_end_is_unknown_and_a_rule_that_it_failed() {
        let failure = Failure {
            why: "Somfy ne répond pas".into(),
            retry: true,
        };
        let (id, mut rx) = register_person();
        answer_unknown(take(id), failure.clone());
        assert_eq!(rx.try_recv(), Ok(End::Unknown(failure.why.clone())));
        let (id, mut rx) = register();
        answer_unknown(take(id), failure.clone());
        assert_eq!(rx.try_recv(), Ok(Err(failure)));
    }

    /// Après un redémarrage, le compteur ne repart pas de 1 : un numéro d'avant ne revient pas.
    #[test]
    fn numbers_are_not_reused_after_a_restart() {
        let micros = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_micros() as u64;
        let (id, _rx) = register();
        assert!(id.abs_diff(micros) < 3_600_000_000, "{id}");
    }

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
