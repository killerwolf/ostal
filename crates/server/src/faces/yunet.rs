//! YuNet (`face_detection_yunet_2023mar.onnx`) : préparation de l'image, décodage des sorties,
//! suppression des doublons. La partie pure, essayée sur des sorties fabriquées.
//!
//! Lu dans le modèle lui-même (pas deviné) : une entrée `input` `[1, 3, 640, 640]` en `float32`,
//! et douze sorties `float32` : pour chaque pas (`8`, `16`, `32`), `cls_N [1, n, 1]`,
//! `obj_N [1, n, 1]`, `bbox_N [1, n, 4]` et `kps_N [1, n, 10]`, avec `n = (640 / N)²` (6400, 1600,
//! 400). Les `Sigmoid` sont dans le modèle : `cls` et `obj` sont déjà des probabilités. Comme
//! `FaceDetectorYN` d'OpenCV : l'image va en **BGR**, valeurs 0 à 255 sans normalisation ; pour la
//! cellule `(r, c)` du pas `s` : centre `((c + bbox₀)·s, (r + bbox₁)·s)`, taille `(eˣ·s, eʸ·s)`,
//! repères `((c + kpsₖ)·s, (r + kpsₖ₊₁)·s)`, score `√(cls·obj)`.

use ostal_video::Image;

use super::geometry::{sample, Point};

/// Côté de l'entrée du modèle.
pub const INPUT: usize = 640;
pub const STRIDES: [usize; 3] = [8, 16, 32];
/// Score minimal d'un visage retenu.
pub const SCORE_MIN: f32 = 0.6;
/// Deux cadres qui se recouvrent plus que ça sont le même visage.
pub const NMS_IOU: f32 = 0.3;
/// Visages gardés au plus par image.
pub const MAX_FACES: usize = 5;

/// Un visage trouvé, en pixels de l'image d'origine.
#[derive(Debug, Clone, PartialEq)]
pub struct Detected {
    pub x1: f32,
    pub y1: f32,
    pub x2: f32,
    pub y2: f32,
    pub score: f32,
    /// Œil gauche de l'image, œil droit, nez, coin gauche, coin droit de la bouche.
    pub landmarks: [Point; 5],
}

impl Detected {
    pub fn height(&self) -> f32 {
        self.y2 - self.y1
    }

    fn area(&self) -> f32 {
        (self.x2 - self.x1).max(0.0) * (self.y2 - self.y1).max(0.0)
    }
}

/// Les sorties d'un pas.
pub struct Head<'a> {
    pub stride: usize,
    pub cls: &'a [f32],
    pub obj: &'a [f32],
    pub bbox: &'a [f32],
    pub kps: &'a [f32],
}

/// L'image mise à l'échelle dans le carré 640 × 640 (coin haut gauche, le reste noir), en BGR,
/// planaire (`3 × 640 × 640`), et l'échelle utilisée (pixels du carré par pixel d'origine).
pub fn preprocess(image: &Image) -> (Vec<f32>, f32) {
    let scale =
        (INPUT as f32 / image.width.max(1) as f32).min(INPUT as f32 / image.height.max(1) as f32);
    let (rw, rh) = (
        ((image.width as f32 * scale).round() as usize).min(INPUT),
        ((image.height as f32 * scale).round() as usize).min(INPUT),
    );
    let plane = INPUT * INPUT;
    let mut data = vec![0.0f32; 3 * plane];
    for y in 0..rh {
        for x in 0..rw {
            // Centre du pixel de sortie ramené dans l'image d'origine.
            let px = sample(
                image,
                (x as f32 + 0.5) / scale - 0.5,
                (y as f32 + 0.5) / scale - 0.5,
            );
            let i = y * INPUT + x;
            data[i] = px[2];
            data[plane + i] = px[1];
            data[2 * plane + i] = px[0];
        }
    }
    (data, scale)
}

fn iou(a: &Detected, b: &Detected) -> f32 {
    let (ix1, iy1) = (a.x1.max(b.x1), a.y1.max(b.y1));
    let (ix2, iy2) = (a.x2.min(b.x2), a.y2.min(b.y2));
    let inter = (ix2 - ix1).max(0.0) * (iy2 - iy1).max(0.0);
    let union = a.area() + b.area() - inter;
    if union <= 0.0 {
        0.0
    } else {
        inter / union
    }
}

/// Garde, du meilleur score au pire, les cadres qui ne recouvrent pas un cadre déjà gardé.
pub fn nms(mut faces: Vec<Detected>, iou_max: f32, keep: usize) -> Vec<Detected> {
    faces.sort_by(|a, b| b.score.total_cmp(&a.score));
    let mut kept: Vec<Detected> = Vec::new();
    for face in faces {
        if kept.len() >= keep {
            break;
        }
        if kept.iter().all(|k| iou(k, &face) <= iou_max) {
            kept.push(face);
        }
    }
    kept
}

/// Décode les sorties des trois pas, en pixels de l'image d'origine (`scale` : celle de
/// [`preprocess`]). Une sortie de mauvaise taille est une erreur (modèle différent de celui attendu).
pub fn decode(heads: &[Head<'_>], scale: f32, score_min: f32) -> Result<Vec<Detected>, String> {
    if !(scale.is_finite() && scale > 0.0) {
        return Err("échelle invalide".into());
    }
    let mut found = Vec::new();
    for head in heads {
        let cells = INPUT / head.stride;
        let n = cells * cells;
        if head.cls.len() != n
            || head.obj.len() != n
            || head.bbox.len() != n * 4
            || head.kps.len() != n * 10
        {
            return Err(format!(
                "sorties de YuNet inattendues au pas {} (cellules {n})",
                head.stride
            ));
        }
        let s = head.stride as f32;
        for r in 0..cells {
            for c in 0..cells {
                let i = r * cells + c;
                let score = (head.cls[i].clamp(0.0, 1.0) * head.obj[i].clamp(0.0, 1.0)).sqrt();
                if score < score_min || !score.is_finite() {
                    continue;
                }
                let b = &head.bbox[i * 4..i * 4 + 4];
                let (cx, cy) = ((c as f32 + b[0]) * s, (r as f32 + b[1]) * s);
                // Un exposant fou ne doit pas donner un cadre infini.
                let (w, h) = (
                    b[2].clamp(-10.0, 10.0).exp() * s,
                    b[3].clamp(-10.0, 10.0).exp() * s,
                );
                let k = &head.kps[i * 10..i * 10 + 10];
                let landmarks: [Point; 5] = std::array::from_fn(|j| {
                    (
                        (c as f32 + k[2 * j]) * s / scale,
                        (r as f32 + k[2 * j + 1]) * s / scale,
                    )
                });
                found.push(Detected {
                    x1: (cx - w / 2.0) / scale,
                    y1: (cy - h / 2.0) / scale,
                    x2: (cx + w / 2.0) / scale,
                    y2: (cy + h / 2.0) / scale,
                    score,
                    landmarks,
                });
            }
        }
    }
    Ok(nms(found, NMS_IOU, MAX_FACES))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Des sorties vides (score nul partout) pour les trois pas.
    type Entry = (usize, Vec<f32>, Vec<f32>, Vec<f32>, Vec<f32>);

    struct Blank {
        data: Vec<Entry>,
    }

    impl Blank {
        fn new() -> Blank {
            Blank {
                data: STRIDES
                    .iter()
                    .map(|s| {
                        let n = (INPUT / s) * (INPUT / s);
                        (
                            *s,
                            vec![0.0; n],
                            vec![0.0; n],
                            vec![0.0; n * 4],
                            vec![0.0; n * 10],
                        )
                    })
                    .collect(),
            }
        }

        /// Pose un visage dans la cellule `(r, c)` du pas `stride`.
        fn put(&mut self, stride: usize, r: usize, c: usize, cls: f32, obj: f32, bbox: [f32; 4]) {
            let cells = INPUT / stride;
            let i = r * cells + c;
            let entry = self.data.iter_mut().find(|e| e.0 == stride).unwrap();
            entry.1[i] = cls;
            entry.2[i] = obj;
            entry.3[i * 4..i * 4 + 4].copy_from_slice(&bbox);
            // Repères : décalages (0,5 ; 0,5) pour tous, sauf le nez à (1 ; 1).
            let kps = [-0.5, -0.5, 0.5, -0.5, 0.0, 0.0, -0.5, 0.5, 0.5, 0.5];
            entry.4[i * 10..i * 10 + 10].copy_from_slice(&kps);
        }

        fn heads(&self) -> Vec<Head<'_>> {
            self.data
                .iter()
                .map(|(s, cls, obj, bbox, kps)| Head {
                    stride: *s,
                    cls,
                    obj,
                    bbox,
                    kps,
                })
                .collect()
        }
    }

    #[test]
    fn nothing_is_found_in_empty_outputs() {
        let blank = Blank::new();
        assert!(decode(&blank.heads(), 1.0, SCORE_MIN).unwrap().is_empty());
    }

    #[test]
    fn one_cell_decodes_to_a_box_and_five_landmarks() {
        let mut out = Blank::new();
        // Pas 16, ligne 10, colonne 20 : centre (20,25 × 16 ; 10,5 × 16) = (324 ; 168), taille 2 × 16 par 3 × 16.
        out.put(16, 10, 20, 0.81, 0.81, [0.25, 0.5, 2f32.ln(), 3f32.ln()]);
        let faces = decode(&out.heads(), 1.0, SCORE_MIN).unwrap();
        assert_eq!(faces.len(), 1);
        let f = &faces[0];
        assert!((f.score - 0.81).abs() < 1e-5, "√(0,81 × 0,81)");
        assert!((f.x1 - (324.0 - 16.0)).abs() < 1e-3 && (f.x2 - (324.0 + 16.0)).abs() < 1e-3);
        assert!((f.y1 - (168.0 - 24.0)).abs() < 1e-3 && (f.y2 - (168.0 + 24.0)).abs() < 1e-3);
        // Repères : (c + dx) × 16 = (20 − 0,5) × 16 = 312 pour le premier, nez en (20 × 16 ; 10 × 16).
        assert!((f.landmarks[0].0 - 312.0).abs() < 1e-3 && (f.landmarks[0].1 - 152.0).abs() < 1e-3);
        assert!((f.landmarks[2].0 - 320.0).abs() < 1e-3 && (f.landmarks[2].1 - 160.0).abs() < 1e-3);
        assert!((f.height() - 48.0).abs() < 1e-3);
    }

    #[test]
    fn coordinates_are_brought_back_to_the_original_image() {
        let mut out = Blank::new();
        out.put(32, 5, 5, 0.9, 0.9, [0.0, 0.0, 0.0, 0.0]);
        // Image deux fois plus grande que le carré (échelle 0,5) : tout double.
        let big = decode(&out.heads(), 0.5, SCORE_MIN).unwrap();
        let small = decode(&out.heads(), 1.0, SCORE_MIN).unwrap();
        assert!((big[0].x1 - 2.0 * small[0].x1).abs() < 1e-3);
        assert!((big[0].landmarks[1].1 - 2.0 * small[0].landmarks[1].1).abs() < 1e-3);
        assert!(decode(&out.heads(), 0.0, SCORE_MIN).is_err());
    }

    #[test]
    fn low_scores_are_dropped_and_overlaps_merged() {
        let mut out = Blank::new();
        out.put(8, 20, 20, 0.5, 0.5, [0.0, 0.0, 3f32.ln(), 3f32.ln()]); // 0,5 < 0,6
                                                                        // Deux cellules voisines du même visage : un seul reste, le meilleur.
        out.put(16, 20, 20, 0.9, 0.9, [0.0, 0.0, 2f32.ln(), 2f32.ln()]);
        out.put(16, 20, 21, 0.8, 0.8, [0.0, 0.0, 2f32.ln(), 2f32.ln()]);
        // Un autre visage, loin.
        out.put(16, 5, 5, 0.7, 0.7, [0.0, 0.0, 2f32.ln(), 2f32.ln()]);
        let faces = decode(&out.heads(), 1.0, SCORE_MIN).unwrap();
        assert_eq!(faces.len(), 2);
        assert!((faces[0].score - 0.9).abs() < 1e-5 && (faces[1].score - 0.7).abs() < 1e-5);
    }

    #[test]
    fn at_most_five_faces_are_kept_and_nan_is_ignored() {
        let mut out = Blank::new();
        for k in 0..8 {
            out.put(32, 1 + 2 * k, 1 + 2 * k, 0.9, 0.9, [0.0, 0.0, 0.0, 0.0]);
        }
        let entry = out.data.iter_mut().find(|e| e.0 == 32).unwrap();
        entry.1[0] = f32::NAN;
        entry.2[0] = 1.0;
        assert_eq!(
            decode(&out.heads(), 1.0, SCORE_MIN).unwrap().len(),
            MAX_FACES
        );
    }

    #[test]
    fn wrong_output_sizes_are_an_error() {
        let blank = Blank::new();
        let mut heads = blank.heads();
        heads[0].cls = &blank.data[0].1[..10];
        assert!(decode(&heads, 1.0, SCORE_MIN)
            .unwrap_err()
            .contains("inattendues"));
    }

    #[test]
    fn preprocessing_scales_to_the_square_in_bgr() {
        // Une image 1280 × 640 rouge unie : échelle 0,5, 640 × 320 remplis, le reste noir.
        let image = Image {
            width: 1280,
            height: 640,
            rgb: [200u8, 100, 50].repeat(1280 * 640),
        };
        let (data, scale) = preprocess(&image);
        assert_eq!(scale, 0.5);
        let plane = INPUT * INPUT;
        assert_eq!(data.len(), 3 * plane);
        let at = |c: usize, x: usize, y: usize| data[c * plane + y * INPUT + x];
        // Canaux B, V, R dans cet ordre.
        assert_eq!(
            (at(0, 100, 100), at(1, 100, 100), at(2, 100, 100)),
            (50.0, 100.0, 200.0)
        );
        assert_eq!(at(2, 100, 400), 0.0, "sous l'image : noir");
    }
}
