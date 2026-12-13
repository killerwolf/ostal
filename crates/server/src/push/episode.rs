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
}

/// Ce qu'un appareil a reçu pour l'événement en cours d'une caméra.
#[derive(Debug)]
struct Episode {
    /// Fin du dernier passage, annoncé ou non : le calme se compte depuis là.
    end: f64,
    mode: HomeMode,
    niveau: u8,
    person: bool,
    only_known: bool,
}

impl Episode {
    fn covers(&self, p: &Passage) -> bool {
        self.same_event(p)
            && p.niveau <= self.niveau
            && (self.person || !p.person)
            && !(self.only_known && p.unknown)
    }

    fn same_event(&self, p: &Passage) -> bool {
        self.mode == p.mode && p.start - self.end < CALM_S
    }
}

/// Par appareil (identifiant de l'abonnement) et par caméra.
#[derive(Debug, Default)]
pub struct Episodes(HashMap<(String, u64), Episode>);

impl Episodes {
    /// Cet appareil doit-il recevoir le message de ce passage ? Un passage déjà couvert prolonge
    /// l'événement.
    pub fn wants(&mut self, device: &str, p: &Passage) -> bool {
        let Some(episode) = self.0.get_mut(&(device.to_string(), p.camera_id)) else {
            return true;
        };
        if !episode.covers(p) {
            return true;
        }
        episode.end = episode.end.max(p.end);
        p.always
    }

    /// Le message de ce passage est parti vers cet appareil.
    pub fn sent(&mut self, device: &str, p: &Passage) {
        // Les événements finis ne servent plus à rien.
        self.0.retain(|_, e| p.start - e.end < CALM_S);
        let key = (device.to_string(), p.camera_id);
        let before = self.0.remove(&key).filter(|e| e.same_event(p));
        let episode = match before {
            Some(e) => Episode {
                end: e.end.max(p.end),
                mode: p.mode,
                niveau: e.niveau.max(p.niveau),
                person: e.person || p.person,
                only_known: e.only_known && p.only_known,
            },
            None => Episode {
                end: p.end,
                mode: p.mode,
                niveau: p.niveau,
                person: p.person,
                only_known: p.only_known,
            },
        };
        self.0.insert(key, episode);
    }
}
