//! L'orientation EXIF d'un JPEG (balise 0x0112), lue sans aucune crate, et les 8 transformations
//! qui remettent l'image à l'endroit. Un téléphone enregistre ses photos « couchées » avec cette
//! balise ; le décodeur ne la lit pas, et les visages arriveraient tournés.
//!
//! Un EXIF absent, abîmé, tronqué ou hors des valeurs 1 à 8 donne `1` (rien à faire). Aucune
//! lecture hors du fichier : tout est borné.

use ostal_video::Image;

const TAG_ORIENTATION: u16 = 0x0112;

/// Les octets de `data[at..at + n]`, ou `None`.
fn bytes(data: &[u8], at: usize, n: usize) -> Option<&[u8]> {
    data.get(at..at.checked_add(n)?)
}

/// L'orientation (1 à 8) de ce JPEG ; 1 si elle est absente ou illisible.
pub fn orientation(jpeg: &[u8]) -> u8 {
    read(jpeg).filter(|o| (1..=8).contains(o)).unwrap_or(1)
}

fn read(jpeg: &[u8]) -> Option<u8> {
    if bytes(jpeg, 0, 2)? != [0xFF, 0xD8] {
        return None;
    }
    let mut at = 2;
    // Les segments avant l'image : au plus quelques dizaines (APP0, APP1, quantification…).
    for _ in 0..64 {
        if *jpeg.get(at)? != 0xFF {
            return None;
        }
        let marker = *jpeg.get(at + 1)?;
        if marker == 0xFF {
            at += 1; // octet de remplissage
            continue;
        }
        // Début de l'image ou fin : plus de métadonnées.
        if marker == 0xDA || marker == 0xD9 {
            return None;
        }
        let len = usize::from(u16::from_be_bytes(bytes(jpeg, at + 2, 2)?.try_into().ok()?));
        if len < 2 {
            return None;
        }
        let body = bytes(jpeg, at + 4, len - 2)?;
        if marker == 0xE1 && body.starts_with(b"Exif\0\0") {
            return tiff_orientation(&body[6..]);
        }
        at += 2 + len;
    }
    None
}

/// Lit la balise dans l'en-tête TIFF (`II` petit-boutiste ou `MM` gros-boutiste).
fn tiff_orientation(tiff: &[u8]) -> Option<u8> {
    let little = match bytes(tiff, 0, 2)? {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    let u16_at = |at: usize| -> Option<u16> {
        let b: [u8; 2] = bytes(tiff, at, 2)?.try_into().ok()?;
        Some(if little {
            u16::from_le_bytes(b)
        } else {
            u16::from_be_bytes(b)
        })
    };
    let u32_at = |at: usize| -> Option<u32> {
        let b: [u8; 4] = bytes(tiff, at, 4)?.try_into().ok()?;
        Some(if little {
            u32::from_le_bytes(b)
        } else {
            u32::from_be_bytes(b)
        })
    };
    if u16_at(2)? != 42 {
        return None;
    }
    let ifd = u32_at(4)? as usize;
    let count = usize::from(u16_at(ifd)?);
    for i in 0..count.min(256) {
        let entry = ifd + 2 + i * 12;
        if u16_at(entry)? == TAG_ORIENTATION {
            // Type SHORT (3), une valeur, rangée dans les 2 premiers octets du champ valeur.
            if u16_at(entry + 2)? != 3 || u32_at(entry + 4)? != 1 {
                return None;
            }
            return u8::try_from(u16_at(entry + 8)?).ok();
        }
    }
    None
}

/// L'image remise à l'endroit selon l'orientation EXIF `o` (1 : inchangée). Les orientations 5 à 8
/// échangent la largeur et la hauteur.
pub fn apply(image: Image, o: u8) -> Image {
    if !(2..=8).contains(&o) {
        return image;
    }
    let (w, h) = (image.width as usize, image.height as usize);
    let (nw, nh) = if o >= 5 { (h, w) } else { (w, h) };
    let mut rgb = Vec::with_capacity(image.rgb.len());
    for y in 0..nh {
        for x in 0..nw {
            // Le pixel d'origine qui arrive en (x, y).
            let (sx, sy) = match o {
                2 => (w - 1 - x, y),
                3 => (w - 1 - x, h - 1 - y),
                4 => (x, h - 1 - y),
                5 => (y, x),
                6 => (y, h - 1 - x),
                7 => (w - 1 - y, h - 1 - x),
                _ => (w - 1 - y, x),
            };
            let i = (sy * w + sx) * 3;
            rgb.extend_from_slice(&image.rgb[i..i + 3]);
        }
    }
    Image {
        width: nw as u32,
        height: nh as u32,
        rgb,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type Put16 = fn(u16) -> [u8; 2];
    type Put32 = fn(u32) -> [u8; 4];

    /// Un JPEG minimal (SOI, APP1 Exif, SOS) dont l'IFD0 porte `entries`.
    fn jpeg_with(little: bool, entries: &[(u16, u16, u32, u16)]) -> Vec<u8> {
        let (p16, p32): (Put16, Put32) = if little {
            (u16::to_le_bytes, u32::to_le_bytes)
        } else {
            (u16::to_be_bytes, u32::to_be_bytes)
        };
        let mut tiff = Vec::new();
        tiff.extend_from_slice(if little { b"II" } else { b"MM" });
        tiff.extend_from_slice(&p16(42));
        tiff.extend_from_slice(&p32(8));
        tiff.extend_from_slice(&p16(entries.len() as u16));
        for (tag, kind, count, value) in entries {
            tiff.extend_from_slice(&p16(*tag));
            tiff.extend_from_slice(&p16(*kind));
            tiff.extend_from_slice(&p32(*count));
            tiff.extend_from_slice(&p16(*value));
            tiff.extend_from_slice(&[0, 0]);
        }
        tiff.extend_from_slice(&p32(0));
        let mut body = b"Exif\0\0".to_vec();
        body.extend(tiff);
        let mut out = vec![0xFF, 0xD8, 0xFF, 0xE1];
        out.extend_from_slice(&((body.len() + 2) as u16).to_be_bytes());
        out.extend(body);
        out.extend_from_slice(&[0xFF, 0xDA, 0, 2]);
        out
    }

    #[test]
    fn the_tag_is_read_in_both_byte_orders() {
        for little in [true, false] {
            for o in 1..=8u16 {
                // Une autre balise avant, pour vérifier qu'on cherche la bonne.
                let jpeg = jpeg_with(little, &[(0x010F, 2, 4, 0), (0x0112, 3, 1, o)]);
                assert_eq!(orientation(&jpeg), o as u8, "{little} {o}");
            }
        }
    }

    #[test]
    fn a_missing_broken_or_truncated_exif_means_normal() {
        assert_eq!(orientation(b""), 1);
        assert_eq!(orientation(b"pas un jpeg"), 1);
        assert_eq!(orientation(&[0xFF, 0xD8, 0xFF, 0xD9]), 1, "sans EXIF");
        assert_eq!(
            orientation(&jpeg_with(true, &[(0x010F, 2, 4, 0)])),
            1,
            "sans la balise"
        );
        assert_eq!(
            orientation(&jpeg_with(true, &[(0x0112, 3, 1, 9)])),
            1,
            "valeur hors 1 à 8"
        );
        assert_eq!(orientation(&jpeg_with(true, &[(0x0112, 3, 1, 0)])), 1);
        assert_eq!(
            orientation(&jpeg_with(true, &[(0x0112, 4, 1, 6)])),
            1,
            "mauvais type"
        );
        let good = jpeg_with(false, &[(0x0112, 3, 1, 6)]);
        for cut in 0..good.len() {
            // Jamais de panique, et jamais une autre valeur que celle du fichier entier.
            let o = orientation(&good[..cut]);
            assert!(o == 1 || o == 6, "{cut} → {o}");
        }
        let mut bad_magic = good.clone();
        bad_magic[12] = b'X'; // « MM » devient « XM »
        assert_eq!(orientation(&bad_magic), 1);
        let mut bad_len = good.clone();
        bad_len[4] = 0xFF;
        bad_len[5] = 0xFF;
        assert_eq!(orientation(&bad_len), 1, "longueur de segment trop grande");
    }

    /// Image 3 × 2 : pixels numérotés 0 à 5, ligne par ligne (le rouge porte le numéro).
    ///
    /// ```text
    /// 0 1 2
    /// 3 4 5
    /// ```
    fn small() -> Image {
        Image {
            width: 3,
            height: 2,
            rgb: (0..6u8).flat_map(|n| [n, 0, 0]).collect(),
        }
    }

    fn numbers(image: &Image) -> Vec<u8> {
        image.rgb.chunks(3).map(|p| p[0]).collect()
    }

    #[test]
    fn the_eight_orientations_straighten_the_image() {
        let cases: [(u8, (u32, u32), [u8; 6]); 8] = [
            (1, (3, 2), [0, 1, 2, 3, 4, 5]),
            (2, (3, 2), [2, 1, 0, 5, 4, 3]),
            (3, (3, 2), [5, 4, 3, 2, 1, 0]),
            (4, (3, 2), [3, 4, 5, 0, 1, 2]),
            (5, (2, 3), [0, 3, 1, 4, 2, 5]),
            (6, (2, 3), [3, 0, 4, 1, 5, 2]),
            (7, (2, 3), [5, 2, 4, 1, 3, 0]),
            (8, (2, 3), [2, 5, 1, 4, 0, 3]),
        ];
        for (o, size, expected) in cases {
            let out = apply(small(), o);
            assert_eq!((out.width, out.height), size, "orientation {o}");
            assert_eq!(numbers(&out), expected, "orientation {o}");
        }
        // Valeurs hors de 1 à 8 : inchangée.
        assert_eq!(numbers(&apply(small(), 0)), [0, 1, 2, 3, 4, 5]);
        assert_eq!(numbers(&apply(small(), 9)), [0, 1, 2, 3, 4, 5]);
    }
}
