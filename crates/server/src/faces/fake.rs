//! Le moteur factice des essais : déterministe, sans aucun modèle ni aucune photo.
//!
//! Il ne lit pas de vraie image : la « capture » est un texte `FAKE:` suivi de visages séparés par
//! `;`. Chaque visage s'écrit `graine`, avec en option `~variante` (une autre vue de la même
//! personne : la signature est bruitée, d'autant plus que le nombre est grand), `@qualité`
//! (0 à 1, 0,9 par défaut) et `!n` (vue de nuit, image grise).
//!
//! ```text
//! FAKE:7            une personne (la 7), de jour, nette
//! FAKE:7~2@0.3      la même, une autre vue, mais floue (qualité 0,3 : ignorée)
//! FAKE:7;8!n        deux personnes, la seconde de nuit
//! FAKE:             aucun visage
//! ```
//!
//! La même graine donne toujours la même signature : « même personne » et « personnes
//! différentes » (graines différentes : similarité proche de 0) se fabriquent à volonté.

use super::engine::{FaceEngine, FoundFace, Signature, CROP_SIDE, DIM};

/// Le moteur factice. Sans état.
#[derive(Debug, Default, Clone, Copy)]
pub struct FakeEngine;

/// La « capture » d'un événement de l'essai.
pub fn image(spec: &str) -> Vec<u8> {
    format!("FAKE:{spec}").into_bytes()
}

/// La signature (normalisée) de la personne `seed`, vue de la façon `variant` (0 : la vue de
/// référence).
pub fn signature(seed: u64, variant: u64) -> Signature {
    let mut base = noise(seed, DIM);
    if variant > 0 {
        let extra = noise(seed.wrapping_mul(7919).wrapping_add(variant), DIM);
        let amount = 0.3 * variant as f32;
        base.iter_mut()
            .zip(extra)
            .for_each(|(b, e)| *b += amount * e);
    }
    Signature::new(base).expect("signature factice valide")
}

/// Une suite déterministe de nombres dans [-1, 1] (SplitMix64).
fn noise(seed: u64, len: usize) -> Vec<f32> {
    let mut state = seed ^ 0x9E37_79B9_7F4A_7C15;
    (0..len)
        .map(|_| {
            state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = state;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^= z >> 31;
            (z >> 40) as f32 / (1u64 << 23) as f32 - 1.0
        })
        .collect()
}

fn parse(token: &str) -> Option<FoundFace> {
    let (token, night) = match token.strip_suffix("!n") {
        Some(rest) => (rest, true),
        None => (token, false),
    };
    let (token, quality) = match token.split_once('@') {
        Some((rest, q)) => (rest, q.parse::<f32>().ok()?),
        None => (token, 0.9),
    };
    let (seed, variant) = match token.split_once('~') {
        Some((s, v)) => (s.parse::<u64>().ok()?, v.parse::<u64>().ok()?),
        None => (token.parse::<u64>().ok()?, 0),
    };
    let shade = (seed % 200) as u8 + 30;
    Some(FoundFace {
        signature: signature(seed, variant),
        quality,
        night,
        crop: vec![shade; CROP_SIDE * CROP_SIDE * 3],
    })
}

impl FaceEngine for FakeEngine {
    fn name(&self) -> String {
        "moteur factice (essais)".into()
    }

    fn analyse(&self, jpeg: &[u8]) -> Result<Vec<FoundFace>, String> {
        let text = std::str::from_utf8(jpeg)
            .ok()
            .and_then(|t| t.strip_prefix("FAKE:"))
            .ok_or("image illisible")?;
        text.split(';')
            .filter(|t| !t.trim().is_empty())
            .map(|t| parse(t.trim()).ok_or_else(|| "visage factice illisible".to_string()))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_seed_is_the_same_person_and_others_are_far() {
        let a = signature(7, 0);
        assert_eq!(a, signature(7, 0));
        assert!(a.cosine(&signature(8, 0)).abs() < 0.4);
        let near = a.cosine(&signature(7, 1));
        assert!(near > 0.85 && near < 1.0, "{near}");
        assert!(
            a.cosine(&signature(7, 4)) < near,
            "plus de bruit, moins proche"
        );
    }

    #[test]
    fn the_image_text_is_parsed() {
        let faces = FakeEngine.analyse(&image("7;8~1@0.3!n")).unwrap();
        assert_eq!(faces.len(), 2);
        assert!(!faces[0].night && faces[0].quality == 0.9);
        assert!(faces[1].night && faces[1].quality == 0.3);
        assert!(FakeEngine.analyse(&image("")).unwrap().is_empty());
        assert!(FakeEngine.analyse(b"\xff\xd8 pas factice").is_err());
        assert!(FakeEngine.analyse(&image("x")).is_err());
    }
}
