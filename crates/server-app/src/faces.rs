//! La section « Reconnaissance des visages » de la fenêtre d'Ostal Server (docs/reconnaissance-visages.md) :
//! les textes, le curseur « Plus prudent · Plus tolérant » et l'état du moteur, sans dessin (le dessin
//! est dans `faces_ui.rs`, côté binaire). Tout ce qui se décide ici se teste.
//!
//! **L'interrupteur et les seuils ne se règlent qu'ici, sur le Mac** : l'API et l'app web refusent
//! (`PUT /api/faces/settings`), comme pour la box et les extensions.

use ostal_server::faces::engine::MIN_QUALITY;
use ostal_server::faces::settings::{DEFAULT_THRESHOLD_DAY, DEFAULT_THRESHOLD_NIGHT};
use ostal_server::faces::EngineState;
use protocol::wire::FaceGroupsResponse;

use crate::overview::Level;

/// Ce que ça fait : à lire avant d'allumer.
pub const SWITCH_HELP: &str = "Quand une caméra voit une personne, Ostal compare son visage à ceux des gens de la maison (qui ont donné leur accord dans l'app) et note qui c'est sur l'événement. Un visage reconnu n'ouvre rien et ne désarme rien.";

pub const PRIVACY_NOTE: &str = "La comparaison se fait sur ce Mac : aucun service en ligne ne reçoit d'empreinte ni de vignette. Le nom de la personne reconnue apparaît dans vos notifications, et dans l'adresse web d'une règle si vous y mettez « {qui} ». Les empreintes et les vignettes ne sont jamais dans une sauvegarde « .ostal », et chacun peut effacer les siennes depuis l'app.";

pub const SLIDER_NOTE: &str = "Plus prudent : il faut un visage très ressemblant pour être reconnu, plus de personnes restent « Inconnu » (et donc signalées). Plus tolérant : on reconnaît plus facilement, au risque de confondre deux personnes. Dans le doute, la maison alerte.";

/// De combien le curseur déplace le seuil vers le prudent (jusqu'à +0,10) : à 0,50 de jour il faut une
/// ressemblance forte ; au-delà, même une photo de la même personne passerait mal.
const PRUDENT_STEP: f32 = 0.10;
/// Vers le tolérant (jusqu'à −0,06) : le seuil de jour ne descend pas sous 0,34, juste sous le seuil
/// publié pour SFace (0,363, « même personne »), et reste au-dessus du plus haut score mesuré entre
/// deux personnes différentes (0,28) : au-delà, on confondrait des gens.
const TOLERANT_STEP: f32 = 0.06;

/// Les seuils (jour, nuit) pour une position du curseur : de −1 (le plus prudent) à +1 (le plus
/// tolérant) ; 0, le milieu, donne les valeurs par défaut (0,40 le jour, 0,55 la nuit). Arrondis au
/// centième.
pub fn thresholds(position: f32) -> (f32, f32) {
    let v = position.clamp(-1.0, 1.0);
    let shift = if v < 0.0 {
        -v * PRUDENT_STEP
    } else {
        -v * TOLERANT_STEP
    };
    let round = |x: f32| (x * 100.0).round() / 100.0;
    (
        round(DEFAULT_THRESHOLD_DAY + shift),
        round(DEFAULT_THRESHOLD_NIGHT + shift),
    )
}

/// La position du curseur qui donne ce seuil de jour (l'inverse de [`thresholds`]) ; les valeurs
/// hors bornes tombent sur le bord.
pub fn position(threshold_day: f32) -> f32 {
    let shift = threshold_day - DEFAULT_THRESHOLD_DAY;
    let v = if shift > 0.0 {
        -shift / PRUDENT_STEP
    } else {
        -shift / TOLERANT_STEP
    };
    v.clamp(-1.0, 1.0)
}

/// « Jour 0,40 · nuit 0,55 ».
pub fn thresholds_line(day: f32, night: f32) -> String {
    format!("Jour {day:.2} · nuit {night:.2}").replace('.', ",")
}

/// La ligne d'état du moteur : modèles présents ou non.
pub fn engine_line(state: &EngineState) -> (Level, String) {
    match state {
        EngineState::Off => (Level::Info, "Éteinte : aucun modèle n'est chargé.".into()),
        EngineState::NotLoaded | EngineState::Loading => {
            (Level::Info, "Chargement des modèles…".into())
        }
        EngineState::Ready(name) => (Level::Ok, format!("Moteur prêt : {name}.")),
        EngineState::Unavailable(None) => (
            Level::Warn,
            "Moteur indisponible : modèles absents. Déposez face-detector.onnx et face-recognizer.onnx dans le dossier des modèles d'Ostal (voir docs/reconnaissance-visages.md). Rien ne tourne tant qu'ils manquent.".into(),
        ),
        EngineState::Unavailable(Some(why)) => (
            Level::Error,
            format!("Moteur indisponible : {why}. Rien ne tourne."),
        ),
    }
}

/// Combien de photos (signatures) la reconnaissance garde, personnes et inconnus.
pub fn stored_photos(response: &FaceGroupsResponse) -> usize {
    response.people.iter().map(|p| p.count).sum::<usize>()
        + response.groups.iter().map(|g| g.count).sum::<usize>()
}

/// « Rien n'est gardé. », « 12 photos gardées. »
pub fn stored_line(photos: usize) -> String {
    match photos {
        0 => "Rien n'est gardé.".into(),
        1 => "1 photo gardée (empreinte et vignette).".into(),
        n => format!("{n} photos gardées (empreintes et vignettes)."),
    }
}

/// La qualité minimale d'un visage retenu, en pourcentage (pour l'aide).
pub fn quality_note() -> String {
    format!(
        "Un visage trop petit, flou ou de profil (qualité sous {} %) n'est pas compté : l'événement reste « Personne ».",
        (MIN_QUALITY * 100.0).round()
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::wire::{FaceGroupView, FacePersonView};

    #[test]
    fn the_middle_of_the_slider_is_the_default_and_the_ends_are_bounded() {
        assert_eq!(thresholds(0.0), (0.40, 0.55));
        assert_eq!(thresholds(-1.0), (0.50, 0.65), "le plus prudent");
        assert_eq!(thresholds(1.0), (0.34, 0.49), "le plus tolérant");
        // Hors bornes : ramené au bord.
        assert_eq!(thresholds(7.0), thresholds(1.0));
        assert_eq!(thresholds(-7.0), thresholds(-1.0));
        // Le tolérant reste sous le seuil publié de SFace sans descendre sous le plus haut score
        // mesuré entre deux personnes (0,28) ; le prudent reste sous 0,77, le plus haut score mesuré
        // pour une même personne.
        assert!(thresholds(1.0).0 > 0.28 && thresholds(1.0).0 < 0.363);
        assert!(thresholds(-1.0).0 < 0.77);
        // La nuit est toujours plus stricte que le jour.
        for step in -4..=4 {
            let (day, night) = thresholds(step as f32 / 4.0);
            assert!(night > day, "{step}");
        }
    }

    #[test]
    fn the_position_is_the_inverse_of_the_thresholds() {
        for step in -4..=4 {
            let v = step as f32 / 4.0;
            let back = position(thresholds(v).0);
            assert!((back - v).abs() < 0.1, "{v} → {back}");
        }
        assert_eq!(position(0.40), 0.0);
        assert_eq!(position(0.9), -1.0);
        assert_eq!(position(0.1), 1.0);
    }

    #[test]
    fn thresholds_read_in_french() {
        assert_eq!(thresholds_line(0.40, 0.55), "Jour 0,40 · nuit 0,55");
        assert_eq!(thresholds_line(0.34, 0.49), "Jour 0,34 · nuit 0,49");
    }

    #[test]
    fn the_engine_line_says_whether_the_models_are_there() {
        assert_eq!(engine_line(&EngineState::Off).0, Level::Info);
        assert_eq!(
            engine_line(&EngineState::Loading).1,
            "Chargement des modèles…"
        );
        let (level, text) = engine_line(&EngineState::Ready("YuNet + SFace, CoreML".into()));
        assert_eq!(
            (level, text.as_str()),
            (Level::Ok, "Moteur prêt : YuNet + SFace, CoreML.")
        );
        let (level, text) = engine_line(&EngineState::Unavailable(None));
        assert_eq!(level, Level::Warn);
        assert!(text.contains("modèles absents") && text.contains("face-detector.onnx"));
        let (level, text) = engine_line(&EngineState::Unavailable(Some(
            "face-detector.onnx refusé : empreinte SHA-256 inattendue".into(),
        )));
        assert_eq!(level, Level::Error);
        assert!(text.contains("empreinte SHA-256") && text.ends_with("Rien ne tourne."));
    }

    #[test]
    fn what_is_kept_is_counted_and_said() {
        let response = FaceGroupsResponse {
            people: vec![FacePersonView {
                person: "u".into(),
                display_name: "Anna".into(),
                count: 5,
                thumbs: Vec::new(),
                contact: false,
            }],
            groups: vec![FaceGroupView {
                id: "g".into(),
                count: 3,
                ignored: true,
                first_seen: 0.0,
                last_seen: 0.0,
                thumbs: Vec::new(),
                cameras: Vec::new(),
            }],
            ..FaceGroupsResponse::default()
        };
        assert_eq!(stored_photos(&response), 8);
        assert_eq!(stored_photos(&FaceGroupsResponse::default()), 0);
        assert_eq!(stored_line(0), "Rien n'est gardé.");
        assert_eq!(stored_line(1), "1 photo gardée (empreinte et vignette).");
        assert_eq!(
            stored_line(8),
            "8 photos gardées (empreintes et vignettes)."
        );
        assert!(quality_note().contains("50 %"));
    }

    #[test]
    fn the_notes_say_what_it_does_and_that_nothing_leaves_the_mac() {
        assert!(SWITCH_HELP.contains("n'ouvre rien") && SWITCH_HELP.contains("accord"));
        assert!(PRIVACY_NOTE.contains("sur ce Mac") && PRIVACY_NOTE.contains("notifications"));
        assert!(SLIDER_NOTE.contains("Plus prudent") && SLIDER_NOTE.contains("Plus tolérant"));
    }
}
