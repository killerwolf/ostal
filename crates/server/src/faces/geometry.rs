//! La partie pure du moteur réel : alignement du visage (similitude de Umeyama vers le gabarit
//! d'`alignCrop` d'OpenCV), recadrage 112 × 112, qualité, image grise. Aucun modèle ici : tout
//! s'essaie sur des images et des points fabriqués.

use ostal_video::Image;

use super::engine::CROP_SIDE;

/// Un repère du visage, en pixels.
pub type Point = (f32, f32);

/// Le gabarit des 5 repères dans l'imagette 112 × 112 : œil gauche de l'image (l'œil droit du
/// sujet), œil droit de l'image, nez, coin gauche et coin droit de la bouche. Ce sont les valeurs
/// d'ArcFace (96 × 96) décalées de 8 px, celles qu'utilise `FaceRecognizerSF::alignCrop` d'OpenCV
/// pour SFace. L'ordre est celui des repères de YuNet.
pub const TEMPLATE: [Point; 5] = [
    (38.2946, 51.6963),
    (73.5318, 51.5014),
    (56.0252, 71.7366),
    (41.5493, 92.3655),
    (70.7299, 92.2041),
];

/// Une similitude (rotation, échelle, translation) : `x' = a·x − b·y + tx`, `y' = b·x + a·y + ty`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Similarity {
    pub a: f32,
    pub b: f32,
    pub tx: f32,
    pub ty: f32,
}

impl Similarity {
    pub fn apply(&self, (x, y): Point) -> Point {
        (
            self.a * x - self.b * y + self.tx,
            self.b * x + self.a * y + self.ty,
        )
    }

    /// La transformation inverse (`None` si l'échelle est nulle).
    pub fn inverse(&self) -> Option<Similarity> {
        let det = self.a * self.a + self.b * self.b;
        if det < 1e-12 {
            return None;
        }
        let (a, b) = (self.a / det, -self.b / det);
        Some(Similarity {
            a,
            b,
            tx: -(a * self.tx - b * self.ty),
            ty: -(b * self.tx + a * self.ty),
        })
    }

    pub fn scale(&self) -> f32 {
        (self.a * self.a + self.b * self.b).sqrt()
    }
}

/// La similitude (sans symétrie) qui envoie au mieux `src` sur `dst` au sens des moindres carrés
/// (Umeyama, en 2D). `None` si les points sont confondus ou en nombre insuffisant.
pub fn umeyama(src: &[Point], dst: &[Point]) -> Option<Similarity> {
    let n = src.len();
    if n < 2 || n != dst.len() {
        return None;
    }
    let mean = |p: &[Point]| {
        let (sx, sy) = p.iter().fold((0.0f64, 0.0f64), |a, q| {
            (a.0 + f64::from(q.0), a.1 + f64::from(q.1))
        });
        (sx / n as f64, sy / n as f64)
    };
    let (ms, md) = (mean(src), mean(dst));
    let (mut re, mut im, mut var) = (0.0f64, 0.0f64, 0.0f64);
    for (s, d) in src.iter().zip(dst) {
        let (sx, sy) = (f64::from(s.0) - ms.0, f64::from(s.1) - ms.1);
        let (dx, dy) = (f64::from(d.0) - md.0, f64::from(d.1) - md.1);
        re += sx * dx + sy * dy;
        im += sx * dy - sy * dx;
        var += sx * sx + sy * sy;
    }
    if var < 1e-9 {
        return None;
    }
    let (a, b) = (re / var, im / var);
    let tx = md.0 - (a * ms.0 - b * ms.1);
    let ty = md.1 - (b * ms.0 + a * ms.1);
    Some(Similarity {
        a: a as f32,
        b: b as f32,
        tx: tx as f32,
        ty: ty as f32,
    })
}

/// La valeur (R, V, B) bilinéaire de l'image en `(x, y)` ; hors de l'image : noir.
pub fn sample(image: &Image, x: f32, y: f32) -> [f32; 3] {
    let (w, h) = (image.width as i64, image.height as i64);
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let (x0, y0) = (x0 as i64, y0 as i64);
    let at = |xi: i64, yi: i64| -> [f32; 3] {
        if xi < 0 || yi < 0 || xi >= w || yi >= h {
            return [0.0; 3];
        }
        let i = (yi as usize * w as usize + xi as usize) * 3;
        [
            f32::from(image.rgb[i]),
            f32::from(image.rgb[i + 1]),
            f32::from(image.rgb[i + 2]),
        ]
    };
    let (p00, p10, p01, p11) = (
        at(x0, y0),
        at(x0 + 1, y0),
        at(x0, y0 + 1),
        at(x0 + 1, y0 + 1),
    );
    let mut out = [0.0; 3];
    for c in 0..3 {
        let top = p00[c] * (1.0 - fx) + p10[c] * fx;
        let bottom = p01[c] * (1.0 - fx) + p11[c] * fx;
        out[c] = top * (1.0 - fy) + bottom * fy;
    }
    out
}

/// Le visage redressé : l'imagette 112 × 112 RGB (3 octets par pixel) obtenue en envoyant `lm`
/// (les 5 repères de l'image) sur [`TEMPLATE`]. `None` si l'alignement est impossible.
pub fn align_crop(image: &Image, lm: &[Point; 5]) -> Option<Vec<u8>> {
    let forward = umeyama(lm, &TEMPLATE)?;
    let back = forward.inverse()?;
    let mut out = Vec::with_capacity(CROP_SIDE * CROP_SIDE * 3);
    for v in 0..CROP_SIDE {
        for u in 0..CROP_SIDE {
            let (x, y) = back.apply((u as f32, v as f32));
            let px = sample(image, x, y);
            out.extend(px.iter().map(|c| c.round().clamp(0.0, 255.0) as u8));
        }
    }
    Some(out)
}

/// La variance du laplacien (noyau 3 × 3) de l'imagette en gris : grande si nette, petite si floue.
pub fn laplacian_variance(rgb: &[u8], side: usize) -> f32 {
    if side < 3 || rgb.len() != side * side * 3 {
        return 0.0;
    }
    let gray: Vec<f32> = rgb
        .as_chunks::<3>()
        .0
        .iter()
        .map(|p| 0.299 * f32::from(p[0]) + 0.587 * f32::from(p[1]) + 0.114 * f32::from(p[2]))
        .collect();
    let mut values = Vec::with_capacity((side - 2) * (side - 2));
    for y in 1..side - 1 {
        for x in 1..side - 1 {
            let i = y * side + x;
            values
                .push(gray[i - 1] + gray[i + 1] + gray[i - side] + gray[i + side] - 4.0 * gray[i]);
        }
    }
    let mean = values.iter().sum::<f32>() / values.len() as f32;
    values.iter().map(|v| (v - mean) * (v - mean)).sum::<f32>() / values.len() as f32
}

/// L'imagette est-elle grise (infrarouge de nuit) : l'écart moyen entre les canaux est minime.
pub fn is_gray(rgb: &[u8]) -> bool {
    if rgb.is_empty() {
        return false;
    }
    let total: u64 = rgb
        .as_chunks::<3>()
        .0
        .iter()
        .map(|p| u64::from(p[0].abs_diff(p[1])) + u64::from(p[1].abs_diff(p[2])))
        .sum();
    (total as f64 / (rgb.len() / 3) as f64) < 6.0
}

/// Au-dessous de cette variance du laplacien (sur l'imagette 112 × 112), la qualité de netteté est
/// sous 0,5 (**non étalonné** : à régler avec `faces-essai` sur de vraies captures).
pub const SHARP_HALF: f32 = 20.0;

fn clamp01(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// La qualité d'un visage, de 0 à 1 : le plus faible de ses critères, chacun à 0,5 à sa limite.
///
/// - taille : hauteur du cadre en pixels de l'image d'origine, 64 px = 0,5 (128 px et plus = 1) ;
/// - score de YuNet tel quel ;
/// - de face : décalage du nez par rapport au milieu des yeux, en distance entre les yeux
///   (0,3 = 0,5, 0 = 1) ; et inclinaison de la ligne des yeux (35° = 0,5) ;
/// - netteté : variance du laplacien de l'imagette ([`SHARP_HALF`] = 0,5).
pub fn quality(face_height: f32, det_score: f32, lm: &[Point; 5], sharp_variance: f32) -> f32 {
    let size = clamp01(face_height / 128.0);
    let (left, right, nose) = (lm[0], lm[1], lm[2]);
    let eyes = ((right.0 - left.0).powi(2) + (right.1 - left.1).powi(2)).sqrt();
    if eyes < 1e-3 {
        return 0.0;
    }
    let mid_x = (left.0 + right.0) / 2.0;
    let yaw = clamp01(1.0 - (nose.0 - mid_x).abs() / eyes / 0.6);
    let roll_deg = (right.1 - left.1)
        .atan2(right.0 - left.0)
        .to_degrees()
        .abs();
    let roll = clamp01(1.0 - roll_deg / 70.0);
    let sharp = clamp01(sharp_variance / (2.0 * SHARP_HALF));
    [size, clamp01(det_score), yaw, roll, sharp]
        .into_iter()
        .fold(1.0, f32::min)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f32, b: f32, eps: f32) {
        assert!((a - b).abs() <= eps, "{a} ≠ {b}");
    }

    #[test]
    fn umeyama_recovers_a_known_similarity() {
        let truth = Similarity {
            a: 0.6,
            b: -0.25,
            tx: 31.0,
            ty: -7.5,
        };
        let src: Vec<Point> = TEMPLATE.iter().map(|p| truth.apply(*p)).collect();
        // Des repères d'une image envoyés sur le gabarit : on retrouve l'inverse.
        let found = umeyama(&src, &TEMPLATE).unwrap();
        let expected = truth.inverse().unwrap();
        for (f, e) in [
            (found.a, expected.a),
            (found.b, expected.b),
            (found.tx, expected.tx),
            (found.ty, expected.ty),
        ] {
            close(f, e, 1e-3);
        }
        // Le gabarit sur lui-même : l'identité.
        let id = umeyama(&TEMPLATE, &TEMPLATE).unwrap();
        close(id.a, 1.0, 1e-5);
        close(id.b, 0.0, 1e-5);
        close(id.tx, 0.0, 1e-3);
        close(id.ty, 0.0, 1e-3);
        // Jamais de symétrie : pas de déterminant négatif possible, l'échelle reste positive.
        assert!(found.scale() > 0.0);
        assert!(
            umeyama(&[(1.0, 1.0); 5], &TEMPLATE).is_none(),
            "points confondus"
        );
        assert!(umeyama(&TEMPLATE[..1], &TEMPLATE[..1]).is_none());
    }

    #[test]
    fn inverse_round_trips() {
        let s = Similarity {
            a: 1.3,
            b: 0.4,
            tx: -5.0,
            ty: 12.0,
        };
        let p = (17.0, -3.0);
        let back = s.inverse().unwrap().apply(s.apply(p));
        close(back.0, p.0, 1e-3);
        close(back.1, p.1, 1e-3);
        assert!(Similarity {
            a: 0.0,
            b: 0.0,
            tx: 1.0,
            ty: 1.0
        }
        .inverse()
        .is_none());
    }

    /// Une image grise de 200 × 160 avec quelques pixels vifs, aux repères d'un visage fabriqué.
    fn marked_image(lm: &[Point; 5]) -> Image {
        let (w, h) = (200u32, 160u32);
        let mut rgb = vec![40u8; (w * h * 3) as usize];
        for p in lm {
            for dy in -1i32..=1 {
                for dx in -1i32..=1 {
                    let (x, y) = (p.0 as i32 + dx, p.1 as i32 + dy);
                    let i = ((y as u32 * w + x as u32) * 3) as usize;
                    rgb[i..i + 3].copy_from_slice(&[250, 250, 250]);
                }
            }
        }
        Image {
            width: w,
            height: h,
            rgb,
        }
    }

    #[test]
    fn the_crop_puts_the_landmarks_on_the_template() {
        // Les repères du gabarit, agrandis par 0,5 (visage de 56 px de large) et placés dans l'image.
        let place = Similarity {
            a: 0.5,
            b: 0.0,
            tx: 60.0,
            ty: 30.0,
        };
        let lm: [Point; 5] = std::array::from_fn(|i| place.apply(TEMPLATE[i]));
        let image = marked_image(&lm);
        let crop = align_crop(&image, &lm).unwrap();
        assert_eq!(crop.len(), CROP_SIDE * CROP_SIDE * 3);
        // Au nez du gabarit, le pixel est vif ; loin des repères, il est sombre.
        let at = |x: usize, y: usize| crop[(y * CROP_SIDE + x) * 3];
        assert!(at(56, 72) > 200, "{}", at(56, 72));
        assert!(at(38, 52) > 200);
        assert!(at(10, 10) < 80);
    }

    #[test]
    fn a_rotated_face_is_straightened() {
        // Le visage est incliné de 20° ; l'imagette redressée garde les yeux à la même hauteur.
        let (c, s) = (20f32.to_radians().cos(), 20f32.to_radians().sin());
        let place = Similarity {
            a: 0.5 * c,
            b: 0.5 * s,
            tx: 90.0,
            ty: 20.0,
        };
        let lm: [Point; 5] = std::array::from_fn(|i| place.apply(TEMPLATE[i]));
        let crop = align_crop(&marked_image(&lm), &lm).unwrap();
        let at = |x: usize, y: usize| crop[(y * CROP_SIDE + x) * 3];
        assert!(at(38, 52) > 150 && at(74, 52) > 150, "yeux alignés");
    }

    #[test]
    fn sharpness_and_gray_detection() {
        let flat = vec![100u8; CROP_SIDE * CROP_SIDE * 3];
        assert_eq!(laplacian_variance(&flat, CROP_SIDE), 0.0);
        let mut checker = vec![0u8; CROP_SIDE * CROP_SIDE * 3];
        for (i, p) in checker.as_chunks_mut::<3>().0.iter_mut().enumerate() {
            let on = (i % CROP_SIDE + i / CROP_SIDE).is_multiple_of(2);
            p.fill(if on { 255 } else { 0 });
        }
        assert!(laplacian_variance(&checker, CROP_SIDE) > 1000.0);
        assert_eq!(laplacian_variance(&flat[..10], CROP_SIDE), 0.0);
        assert!(is_gray(&flat));
        let mut colour = flat.clone();
        colour
            .as_chunks_mut::<3>()
            .0
            .iter_mut()
            .for_each(|p| p[0] = 200);
        assert!(!is_gray(&colour));
    }

    #[test]
    fn quality_is_the_weakest_criterion_with_half_at_the_limits() {
        // Un visage de face, droit, net, assez grand.
        let lm: [Point; 5] = [
            (40.0, 50.0),
            (80.0, 50.0),
            (60.0, 70.0),
            (45.0, 90.0),
            (75.0, 90.0),
        ];
        let good = quality(140.0, 0.95, &lm, 200.0);
        assert!(good > 0.9, "{good}");
        // 64 px de haut : la limite.
        close(quality(64.0, 0.95, &lm, 200.0), 0.5, 1e-4);
        // Nez décalé de 0,3 fois l'écart des yeux : la limite.
        let turned: [Point; 5] = [lm[0], lm[1], (72.0, 70.0), lm[3], lm[4]];
        close(quality(140.0, 0.95, &turned, 200.0), 0.5, 1e-3);
        // Flou : la limite à SHARP_HALF.
        close(quality(140.0, 0.95, &lm, SHARP_HALF), 0.5, 1e-4);
        // Yeux confondus ou valeurs absurdes : zéro.
        let bad: [Point; 5] = [(1.0, 1.0); 5];
        assert_eq!(quality(140.0, 0.95, &bad, 200.0), 0.0);
        assert_eq!(quality(f32::NAN, 0.95, &lm, 200.0), 0.0);
        // Penché de 35° : 0,5.
        let t = 35f32.to_radians();
        let tilted: [Point; 5] = [
            (60.0 - 20.0 * t.cos(), 50.0 - 20.0 * t.sin()),
            (60.0 + 20.0 * t.cos(), 50.0 + 20.0 * t.sin()),
            (60.0, 70.0),
            lm[3],
            lm[4],
        ];
        assert!(quality(140.0, 0.95, &tilted, 200.0) <= 0.55);
    }
}
