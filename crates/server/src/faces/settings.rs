//! Les réglages de la reconnaissance des visages : `serveur/visages/reglages.json` (0600).
//!
//! Éteinte par défaut. Le fichier n'est **jamais créé** tant qu'on n'a rien changé. L'interrupteur
//! et les seuils ne se règlent que sur le Mac (comme la box) : l'API les refuse.

use serde::{Deserialize, Serialize};

pub const FILE: &str = "reglages.json";
/// Seuil de similarité de jour (le seuil publié de SFace est 0,363 : on part plus strict).
pub const DEFAULT_THRESHOLD_DAY: f32 = 0.40;
/// Seuil de nuit (infrarouge, image grise : signatures moins fiables).
pub const DEFAULT_THRESHOLD_NIGHT: f32 = 0.55;
/// Bornes acceptées pour un seuil (en dehors, c'est une faute de frappe ou un piège).
pub const MIN_THRESHOLD: f32 = 0.2;
pub const MAX_THRESHOLD: f32 = 0.95;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// « Reconnaître les visages de la maison » (éteint par défaut).
    pub enabled: bool,
    pub threshold_day: f32,
    pub threshold_night: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: false,
            threshold_day: DEFAULT_THRESHOLD_DAY,
            threshold_night: DEFAULT_THRESHOLD_NIGHT,
        }
    }
}

impl Settings {
    /// Le seuil qui s'applique à un visage de jour ou de nuit.
    pub fn threshold(&self, night: bool) -> f32 {
        if night {
            self.threshold_night
        } else {
            self.threshold_day
        }
    }

    /// Réglages ramenés à des valeurs acceptables (un nombre absurde ou NaN reprend le défaut).
    pub fn sanitized(mut self) -> Self {
        let fix = |v: f32, default: f32| {
            if v.is_finite() {
                v.clamp(MIN_THRESHOLD, MAX_THRESHOLD)
            } else {
                default
            }
        };
        self.threshold_day = fix(self.threshold_day, DEFAULT_THRESHOLD_DAY);
        self.threshold_night = fix(self.threshold_night, DEFAULT_THRESHOLD_NIGHT);
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_off_with_the_spec_thresholds() {
        let s = Settings::default();
        assert!(!s.enabled);
        assert_eq!((s.threshold_day, s.threshold_night), (0.40, 0.55));
        assert_eq!(s.threshold(false), 0.40);
        assert_eq!(s.threshold(true), 0.55);
    }

    #[test]
    fn absurd_thresholds_are_brought_back() {
        let s = Settings {
            threshold_day: f32::NAN,
            threshold_night: 7.0,
            ..Settings::default()
        }
        .sanitized();
        assert_eq!(s.threshold_day, DEFAULT_THRESHOLD_DAY);
        assert_eq!(s.threshold_night, MAX_THRESHOLD);
        let partial: Settings = serde_json::from_str(r#"{"enabled": true}"#).unwrap();
        assert!(partial.enabled && partial.threshold_day == 0.40);
    }
}
