//! Les messages qui n'ont pas pu partir (Internet coupé, service de push saturé) et attendent un
//! nouvel essai.
//!
//! - **Une ligne par appareil** : un appareil dont le service ne répond pas n'évince pas les messages
//!   des autres. Le fil d'envoi ne dort jamais ici : il fait un essai à la fois, quand il n'y a plus de
//!   message neuf. Un essai sans réponse dure jusqu'à 15 s et retarde d'autant ce qui suit ; au premier
//!   message d'une panne, chaque appareil dont le service ne répond pas est essayé une fois, à son tour.
//! - **Un seul essai à la fois par appareil** : 2 s après l'échec, puis 4, 8… jusqu'à 60 s
//!   ([`WAIT_MAX`]), ou ce que demande le service (`Retry-After`). Un message neuf avance l'essai.
//!   Dès qu'un message passe, les autres suivent.
//! - **Bornée** : [`PER_DEVICE`] messages par appareil (abandonnés d'abord : ceux qu'un autre dit déjà,
//!   puis les moins urgents), chacun pas plus longtemps que la durée de vie de sa catégorie.
//! - **Un message par événement** : un passage déjà couvert par un message en attente s'y ajoute (voir
//!   [`Line::add`] et [`Line::best`]).
//!
//! Tout est en mémoire : un redémarrage du serveur oublie ces messages.

use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::episode::Passage;
use super::store::Subscription;
use super::Job;

/// Messages en attente au plus pour un appareil.
pub const PER_DEVICE: usize = 32;
/// Attente la plus longue entre deux essais.
pub const WAIT_MAX: Duration = Duration::from_secs(60);
/// Attente la plus longue acceptée d'un service (`Retry-After`) : bien moins que la durée de vie d'une
/// alerte (1 h), sinon elle périrait avant son nouvel essai.
const RETRY_AFTER_MAX: Duration = Duration::from_secs(10 * 60);

/// Un message pour un appareil.
#[derive(Clone)]
pub(super) struct Item {
    pub job: Arc<Job>,
    /// La personne de l'appareil quand le message lui a été destiné (`None` : personne).
    user: Option<String>,
    /// Le passage du message, prolongé par ceux qu'il couvre.
    pub passage: Option<Passage>,
    /// Au-delà (secondes Unix), le message ne sert plus à rien.
    pub expires: f64,
}

impl Item {
    pub fn new(job: &Arc<Job>) -> Item {
        Item {
            job: job.clone(),
            user: None,
            passage: job.passage.clone(),
            expires: job.expires(),
        }
    }

    /// Ce message, pour cet appareil.
    pub fn for_device(&self, sub: &Subscription) -> Item {
        Item {
            user: sub.user_id.clone(),
            ..self.clone()
        }
    }

    /// L'appareil veut-il encore ce message ? Jamais s'il est passé à une autre personne depuis :
    /// elle ne reçoit pas ce qui attendait pour la précédente.
    pub fn is_wanted(&self, sub: &Subscription) -> bool {
        (self.user.is_none() || self.user == sub.user_id) && self.job.is_for(sub)
    }

    /// Sur le même événement, ce message dit-il déjà ce que dit `other` ?
    fn covers(&self, other: &Item) -> bool {
        match (&self.passage, &other.passage) {
            (Some(p), Some(q)) => p.covers(q),
            _ => false,
        }
    }

    /// Prend la suite de `other`, qu'il couvre : l'événement dure, son message reste utile.
    fn absorb(&mut self, other: &Item) {
        if let (Some(p), Some(q)) = (&mut self.passage, &other.passage) {
            p.extend(q);
        }
        self.expires = self.expires.max(other.expires);
    }

    /// Une question « Est-ce bien vous ? » : elle part toujours.
    fn is_question(&self) -> bool {
        self.passage.as_ref().is_some_and(Passage::is_always)
    }

    /// Sur le même événement, ce message dit tout ce que dit `other`, et plus. Une question « Est-ce
    /// bien vous ? » passe avant une alerte, jamais l'inverse.
    fn says_more_than(&self, other: &Item) -> bool {
        self.covers(other)
            && match (self.is_question(), other.is_question()) {
                (true, false) => true,
                (false, true) => false,
                _ => !other.covers(self),
            }
    }
}

struct Line {
    items: VecDeque<Item>,
    /// Échecs de suite.
    failures: u32,
    /// Pas d'essai avant.
    until: Instant,
    /// Le service a demandé d'attendre jusque-là : un message neuf n'avance pas l'essai.
    held: bool,
}

/// Par appareil (identifiant de l'abonnement).
#[derive(Default)]
pub(super) struct Lines(BTreeMap<String, Line>);

impl Lines {
    /// Si des messages attendent déjà pour cet appareil, celui-ci les rejoint (`true`). Sinon,
    /// `false` : il part tout de suite. Les messages que l'appareil ne veut plus sont oubliés avant :
    /// ils ne doivent pas tenir lieu de celui-ci.
    pub fn join(
        &mut self,
        device: &str,
        item: Item,
        now: Instant,
        wanted: impl Fn(&Item) -> bool,
    ) -> bool {
        let Some(line) = self.0.get_mut(device) else {
            return false;
        };
        line.items.retain(&wanted);
        if line.items.is_empty() {
            return false;
        }
        if !line.held {
            line.until = line.until.min(now);
        }
        line.add(item);
        true
    }

    /// L'envoi de `item` a échoué : il reprend sa place en tête et attend.
    pub fn failed(
        &mut self,
        device: &str,
        item: Item,
        now: Instant,
        first_wait: Duration,
        retry_after: Option<Duration>,
    ) -> u32 {
        let line = self.0.entry(device.to_string()).or_insert_with(|| Line {
            items: VecDeque::new(),
            failures: 0,
            until: now,
            held: false,
        });
        line.failures = line.failures.saturating_add(1);
        let wait = first_wait
            .saturating_mul(1 << (line.failures - 1).min(16))
            .min(WAIT_MAX);
        line.held = retry_after.is_some();
        line.until = now + wait.max(retry_after.unwrap_or_default().min(RETRY_AFTER_MAX));
        line.items.push_front(item);
        line.trim();
        line.failures
    }

    /// Le service de cet appareil a répondu : les messages suivants partent sans attendre.
    pub fn answered(&mut self, device: &str, now: Instant) {
        if let Some(line) = self.0.get_mut(device) {
            line.failures = 0;
            line.held = false;
            line.until = now;
        }
    }

    /// Un message que `which` désigne attend-il pour cet appareil ?
    pub fn waits_for(&self, device: &str, which: impl Fn(&Job) -> bool) -> bool {
        let line = self.0.get(device);
        line.is_some_and(|l| l.items.iter().any(|i| which(&i.job)))
    }

    /// Cet appareil n'est plus abonné, ou ne reçoit plus.
    pub fn forget(&mut self, device: &str) {
        self.0.remove(device);
    }

    /// Retire les messages périmés ou devenus faux ; rend leur nombre.
    pub fn purge(&mut self, keep: impl Fn(&Item) -> bool) -> usize {
        let before = self.len();
        for line in self.0.values_mut() {
            line.items.retain(&keep);
        }
        let after = self.len();
        self.0.retain(|_, l| !l.items.is_empty());
        before - after
    }

    /// L'appareil dont l'attente est finie depuis le plus longtemps.
    pub fn due_device(&self, now: Instant) -> Option<String> {
        self.0
            .iter()
            .filter(|(_, l)| !l.items.is_empty() && l.until <= now)
            .min_by_key(|(_, l)| l.until)
            .map(|(device, _)| device.clone())
    }

    /// Le message à envoyer à cet appareil, parmi ceux qu'il veut encore (les autres sont oubliés).
    pub fn take(&mut self, device: &str, wanted: impl Fn(&Item) -> bool) -> Option<Item> {
        let line = self.0.get_mut(device)?;
        line.items.retain(&wanted);
        if line.items.is_empty() {
            return None;
        }
        let best = line.best();
        line.items.remove(best)
    }

    /// Quand faire le prochain essai.
    pub fn next_due(&self) -> Option<Instant> {
        self.0
            .values()
            .filter(|l| !l.items.is_empty())
            .map(|l| l.until)
            .min()
    }

    pub fn len(&self) -> usize {
        self.0.values().map(|l| l.items.len()).sum()
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }
}

impl Line {
    /// Regroupe `new` avec un message du même événement **adressé de la même façon** : l'un et l'autre
    /// partent ou non ensemble, quoi que la personne décoche pendant l'attente. Une règle et une
    /// détection du même passage restent donc côte à côte ; [`Line::best`] choisit au moment d'envoyer.
    fn add(&mut self, mut new: Item) {
        // Déjà dit par un message en attente (la question « Est-ce bien vous ? » part toujours).
        if !new.is_question() {
            let told = self
                .items
                .iter_mut()
                .find(|i| i.covers(&new) && i.job.same_audience(&new.job));
            if let Some(told) = told {
                told.absorb(&new);
                return;
            }
        }
        // Il dit tout ce que disait un message du même événement : il le remplace.
        self.items.retain(|i| {
            let replaced = new.covers(i) && i.job.same_audience(&new.job);
            if replaced {
                new.absorb(i);
            }
            !replaced
        });
        self.items.push_back(new);
        self.trim();
    }

    /// Le message à envoyer : le plus ancien, ou celui qui en dit plus sur le même événement. Les
    /// autres messages de l'événement restent jusqu'à ce qu'il soit parti ; ils sont alors déjà dits.
    fn best(&self) -> usize {
        let mut best = 0;
        // Chaque pas dit strictement plus que le précédent : au plus un tour par message.
        while let Some(better) = self
            .items
            .iter()
            .position(|i| i.says_more_than(&self.items[best]))
        {
            best = better;
        }
        best
    }

    /// Trop de messages : d'abord celui dont un autre dit déjà l'événement (le plus complet reste),
    /// puis le plus ancien des moins urgents, sinon le plus ancien.
    fn trim(&mut self) {
        while self.items.len() > PER_DEVICE {
            if let Some((extra, kept)) = self.twin() {
                let gone = self.items[extra].clone();
                self.items[kept].absorb(&gone);
                self.items.remove(extra);
                continue;
            }
            let least = self.items.iter().position(|i| !i.job.is_urgent());
            self.items.remove(least.unwrap_or(0));
            log::warn!(
                "notifications : trop de messages en attente pour un appareil, un abandonné"
            );
        }
    }

    /// Deux messages du même événement : (celui de trop, celui qui le dit déjà). À égalité, le plus
    /// ancien reste. Une question n'est jamais de trop à cause d'une alerte.
    fn twin(&self) -> Option<(usize, usize)> {
        (0..self.items.len()).rev().find_map(|extra| {
            let item = &self.items[extra];
            let kept = self.items.iter().enumerate().position(|(n, other)| {
                other.says_more_than(item)
                    || (n < extra
                        && other.covers(item)
                        && other.is_question() == item.is_question())
            })?;
            Some((extra, kept))
        })
    }
}
