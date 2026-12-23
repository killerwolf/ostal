//! Un seul message par événement : tant que les passages s'enchaînent devant **une même caméra**,
//! chaque appareil n'est prévenu qu'une fois, que le message vienne de la détection ou d'une règle
//! « Notifier » déclenchée par elle.
//!
//! Un nouveau message part quand :
//! - c'est une **autre caméra** (chaque caméra a son propre suivi) ;
//! - la caméra est restée calme pendant [`CALM_S`] ;
//! - le **mode de la maison** a changé depuis le dernier message ;
//! - le passage apprend quelque chose de plus grave : niveau de menace plus élevé, une personne
//!   alors que le message ne parlait que d'un animal ou d'un véhicule, un visage inconnu alors
//!   qu'il ne nommait que des gens reconnus.
//!
//! Seul un message parti compte. Pendant une panne d'Internet, le message qui attend (voir
//! [`super::retry`]) tient lieu de message parti : les passages qu'il couvre s'y ajoutent.
//!
//! Tout est en mémoire : au redémarrage, le premier passage prévient.

use std::collections::HashMap;

use protocol::mode::HomeMode;
use protocol::wire::{DetectedClass, DetectionEventView};

/// Secondes de calme devant une caméra avant qu'un passage soit un nouvel événement.
pub const CALM_S: f64 = 600.0;

/// Ce qu'il faut savoir d'un passage pour décider si son message part.
#[derive(Debug, Clone)]
pub struct Passage {
    camera_id: u64,
    start: f64,
    end: f64,
    mode: HomeMode,
    niveau: u8,
    person: bool,
    /// Un visage inconnu a été vu.
    unknown: bool,
    /// Des visages ont été vus, tous reconnus.
    only_known: bool,
    /// Le message part même si l'événement est déjà annoncé (question « Est-ce bien vous ? »).
    always: bool,
}

impl Passage {
    pub fn new(event: &DetectionEventView, mode: HomeMode) -> Self {
        let unknown = event.faces.iter().any(|f| f.person.is_none());
        Self {
            camera_id: event.camera_id,
            start: event.start,
            end: event.end.max(event.start),
            mode,
            niveau: event.niveau.unwrap_or(0),
            person: event.classes.contains(&DetectedClass::Personne),
            unknown,
            only_known: !event.faces.is_empty() && !unknown,
            always: false,
        }
    }

    pub fn always(mut self) -> Self {
        self.always = true;
        self
    }

    pub fn is_always(&self) -> bool {
        self.always
    }

    /// Le début du passage (secondes Unix) : l'heure à dire dans un message retardé.
    pub fn start(&self) -> f64 {
        self.start
    }

    /// Le message de ce passage dit-il déjà tout ce que dirait celui de `p` ?
    pub fn covers(&self, p: &Passage) -> bool {
        self.same_event(p)
            && p.niveau <= self.niveau
            && (self.person || !p.person)
            && !(self.only_known && p.unknown)
    }

    /// Même caméra, même mode, et moins de [`CALM_S`] entre les deux (dans un sens ou dans l'autre :
    /// un message retardé peut partir après un plus récent).
    fn same_event(&self, p: &Passage) -> bool {
        self.camera_id == p.camera_id
            && self.mode == p.mode
            && p.start - self.end < CALM_S
            && self.start - p.end < CALM_S
    }

    /// Prolonge l'événement jusqu'à couvrir la durée de `p`, et retient qu'un inconnu y est passé : un
    /// message qui ne nomme que des gens reconnus n'en tiendra pas lieu.
    pub fn extend(&mut self, p: &Passage) {
        self.unknown |= p.unknown;
        self.start = self.start.min(p.start);
        self.end = self.end.max(p.end);
    }
}

/// Par appareil (identifiant de l'abonnement) et par caméra : le passage annoncé, prolongé par ceux
/// qui ont suivi. Le calme se compte depuis la fin du dernier, annoncé ou non.
#[derive(Debug, Default)]
pub struct Episodes(HashMap<(String, u64), Passage>);

impl Episodes {
    /// Cet appareil doit-il recevoir le message de ce passage ? Un passage déjà couvert prolonge
    /// l'événement.
    pub fn wants(&mut self, device: &str, p: &Passage) -> bool {
        let Some(told) = self.0.get_mut(&(device.to_string(), p.camera_id)) else {
            return true;
        };
        if !told.covers(p) {
            return true;
        }
        told.extend(p);
        p.always
    }

    /// Le message de ce passage est parti vers cet appareil.
    pub fn sent(&mut self, device: &str, p: &Passage) {
        // Les événements finis ne servent plus à rien.
        self.0.retain(|_, e| p.start - e.end < CALM_S);
        let key = (device.to_string(), p.camera_id);
        let told = match self.0.remove(&key) {
            Some(mut e) if e.same_event(p) => {
                e.extend(p);
                e.niveau = e.niveau.max(p.niveau);
                e.person |= p.person;
                e.only_known &= p.only_known;
                e
            }
            // Un message retardé, parti après celui d'un événement plus récent.
            Some(e) if e.end > p.end => e,
            _ => p.clone(),
        };
        self.0.insert(key, told);
    }
}
