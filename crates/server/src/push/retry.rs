//! Les messages qui n'ont pas pu partir (Internet coupé, service de push saturé) et attendent un
//! nouvel essai.
//!
//! - **Une ligne par appareil** : un appareil dont le service ne répond pas n'évince pas les messages
//!   des autres. Le fil d'envoi ne dort jamais ici : il fait un essai à la fois, quand il n'y a plus de
//!   message neuf. Les autres appareils attendent au pire la fin de l'essai en cours (15 s).
//! - **Un seul essai à la fois par appareil** : 2 s après l'échec, puis 4, 8… jusqu'à 60 s
//!   ([`WAIT_MAX`]), ou ce que demande le service (`Retry-After`). Un message neuf avance l'essai.
//!   Dès qu'un message passe, les autres suivent.
//! - **Bornée** : [`PER_DEVICE`] messages par appareil (les moins urgents sont abandonnés d'abord),
//!   chacun pas plus longtemps que la durée de vie de sa catégorie.
//! - **Un message par événement** : un passage déjà couvert par un message en attente s'y ajoute.
//!
//! Tout est en mémoire : un redémarrage du serveur oublie ces messages.

use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::episode::Passage;
use super::Job;

/// Messages en attente au plus pour un appareil.
pub const PER_DEVICE: usize = 32;
/// Attente la plus longue entre deux essais.
pub const WAIT_MAX: Duration = Duration::from_secs(60);
/// Attente la plus longue acceptée d'un service (`Retry-After`).
const RETRY_AFTER_MAX: Duration = Duration::from_secs(3600);

/// Un message pour un appareil.
#[derive(Clone)]
pub(super) struct Item {
    pub job: Arc<Job>,
    /// Le passage du message, prolongé par ceux qu'il couvre.
    pub passage: Option<Passage>,
    /// Au-delà (secondes Unix), le message ne sert plus à rien.
    pub expires: f64,
}

impl Item {
    pub fn new(job: &Arc<Job>) -> Item {
        Item {
            job: job.clone(),
            passage: job.passage.clone(),
            expires: job.expires(),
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
    /// `false` : il part tout de suite.
    pub fn join(&mut self, device: &str, item: Item, now: Instant) -> bool {
        let Some(line) = self.0.get_mut(device).filter(|l| !l.items.is_empty()) else {
            return false;
        };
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

    /// Cet appareil n'est plus abonné.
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

    /// Le plus ancien message d'un appareil dont l'attente est finie.
    pub fn take_due(&mut self, now: Instant) -> Option<(String, Item)> {
        let (device, line) = self
            .0
            .iter_mut()
            .filter(|(_, l)| !l.items.is_empty() && l.until <= now)
            .min_by_key(|(_, l)| l.until)?;
        Some((device.clone(), line.items.pop_front()?))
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
    fn add(&mut self, new: Item) {
        if let Some(p) = &new.passage {
            // Déjà dit par un message en attente (la question « Est-ce bien vous ? » part toujours).
            if !p.is_always() {
                let told = self.items.iter_mut().find_map(|i| {
                    let covers = i.passage.as_ref().is_some_and(|q| q.covers(p));
                    covers.then_some(i)
                });
                if let Some(told) = told {
                    if let Some(q) = &mut told.passage {
                        q.extend(p);
                    }
                    // L'événement dure : son message reste utile.
                    told.expires = told.expires.max(new.expires);
                    return;
                }
            }
            // Il dit tout ce que disait un message du même événement : il le remplace (jamais une
            // question par une alerte).
            self.items.retain(|i| {
                !i.passage
                    .as_ref()
                    .is_some_and(|q| p.covers(q) && (p.is_always() || !q.is_always()))
            });
        }
        self.items.push_back(new);
        self.trim();
    }

    /// Trop de messages : le plus ancien des moins urgents s'en va, sinon le plus ancien.
    fn trim(&mut self) {
        while self.items.len() > PER_DEVICE {
            let least = self.items.iter().position(|i| !i.job.is_urgent());
            self.items.remove(least.unwrap_or(0));
            log::warn!(
                "notifications : trop de messages en attente pour un appareil, un abandonné"
            );
        }
    }
}
