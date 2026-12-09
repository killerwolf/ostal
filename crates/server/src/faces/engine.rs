//! Le moteur de reconnaissance : trouver les visages d'une image et en calculer une signature.
//!
//! Un trait, pour que tout le reste (groupes, comparaison, fichiers, API) se teste avec un moteur
//! factice ([`super::fake`]) sans aucun modèle. Le moteur réel (YuNet pour trouver les visages,
//! SFace pour la signature, via ONNX Runtime comme la détection) n'est **pas écrit** : les modèles
//! ne sont pas encore autorisés au téléchargement. Voir [`default_engine`].

use std::sync::Arc;

use serde::{Deserialize, Serialize};

/// Nombre de nombres d'une signature (SFace).
pub const DIM: usize = 128;
/// Côté de l'imagette alignée rendue par le moteur (pixels).
pub const CROP_SIDE: usize = 112;
/// Au-dessous de cette qualité (0 à 1 : taille, face / profil, netteté), un visage n'est pas
/// exploitable : « dans le doute, alerte » (l'événement reste « Personne »).
pub const MIN_QUALITY: f32 = 0.5;

/// La signature d'un visage : 128 nombres, de norme 1. Jamais affichée (`Debug` la cache), jamais
/// journalisée, jamais envoyée.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Signature(Vec<f32>);

impl Signature {
    /// Normalise un vecteur de 128 nombres finis, non nul. `None` sinon.
    pub fn new(mut values: Vec<f32>) -> Option<Signature> {
        if values.len() != DIM || values.iter().any(|v| !v.is_finite()) {
            return None;
        }
        let norm = values.iter().map(|v| v * v).sum::<f32>().sqrt();
        if norm < 1e-6 {
            return None;
        }
        values.iter_mut().for_each(|v| *v /= norm);
        Some(Signature(values))
    }

    pub fn values(&self) -> &[f32] {
        &self.0
    }

    /// Similarité cosinus (les deux signatures sont de norme 1).
    pub fn cosine(&self, other: &Signature) -> f32 {
        self.0.iter().zip(&other.0).map(|(a, b)| a * b).sum()
    }

    /// Le centre (moyenne normalisée) de plusieurs signatures.
    pub fn center<'a>(all: impl Iterator<Item = &'a Signature>) -> Option<Signature> {
        let mut sum = vec![0f32; DIM];
        for s in all {
            sum.iter_mut().zip(&s.0).for_each(|(a, b)| *a += b);
        }
        Signature::new(sum)
    }
}

impl std::fmt::Debug for Signature {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Signature(…)")
    }
}

/// Un visage trouvé dans une image.
#[derive(Clone)]
pub struct FoundFace {
    pub signature: Signature,
    /// 0 à 1 ; sous [`MIN_QUALITY`], le visage est ignoré.
    pub quality: f32,
    /// Image grise (infrarouge) : le seuil est plus strict.
    pub night: bool,
    /// Le visage redressé, `CROP_SIDE` × `CROP_SIDE` en RGB (3 octets par pixel), pour la
    /// vignette. Vide : pas de vignette.
    pub crop: Vec<u8>,
}

impl std::fmt::Debug for FoundFace {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FoundFace")
            .field("night", &self.night)
            .finish_non_exhaustive()
    }
}

/// Trouve les visages d'une capture JPEG d'événement et en calcule la signature.
pub trait FaceEngine: Send + Sync {
    /// Le nom affiché dans l'état (« YuNet + SFace, CoreML »).
    fn name(&self) -> String;

    /// Les visages de l'image, du plus net au moins net. Une erreur (image illisible, moteur
    /// tombé) ne dit rien d'autre que sa cause : jamais de contenu d'image.
    fn analyse(&self, jpeg: &[u8]) -> Result<Vec<FoundFace>, String>;
}

/// Le moteur réel, s'il est disponible. **Aujourd'hui toujours `None`.**
///
/// TODO (moteur réel, lot 1 de `docs/reconnaissance-visages.md`, après l'accord d'Hamdi pour
/// télécharger les modèles) : charger YuNet (`face_detection_yunet_2023mar.onnx`) et SFace
/// (`face_recognition_sface_2021dec.onnx`) depuis `data_dir/models/` (déposés par
/// `scripts/fetch-detection-assets.sh`, empreintes SHA-256 épinglées) avec le même ONNX Runtime
/// que `detection/onnx.rs`, puis : trouver le visage, vérifier la qualité (≥ 64 px, de face,
/// net), redresser à 112 × 112 sur les 5 repères, calculer la signature, et rendre un
/// `FoundFace`. Tant que ce n'est pas fait, l'interrupteur allumé affiche « moteur indisponible »
/// et rien ne tourne.
pub fn default_engine(_models_dir: &std::path::Path) -> Option<Arc<dyn FaceEngine>> {
    None
}
