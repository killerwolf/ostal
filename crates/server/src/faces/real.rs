//! Le moteur réel : YuNet (trouver les visages et leurs 5 repères) puis SFace (signature de 128
//! nombres), sur l'ONNX Runtime de la détection (`detection/onnx.rs` : même bibliothèque, mêmes
//! dossiers, mêmes contrôles de propriétaire et de droits).
//!
//! # Les fichiers
//!
//! Dans le dossier des modèles (celui de l'application, sinon `<données>/models/`) :
//!
//! | Fichier | Modèle (OpenCV Zoo) | SHA-256 épinglé |
//! |---|---|---|
//! | `face-detector.onnx` | `face_detection_yunet_2023mar.onnx` (MIT, ~230 Ko) | [`DETECTOR_SHA256`] |
//! | `face-recognizer.onnx` | `face_recognition_sface_2021dec.onnx` (Apache-2.0, ~37 Mo) | [`RECOGNIZER_SHA256`] |
//!
//! Un fichier dont l'empreinte diffère est **refusé** avec un message clair : c'est du code que le
//! serveur exécute. Fichiers absents : « moteur indisponible », comme sans moteur.
//!
//! # Ce que lit chaque modèle (relu dans les fichiers eux-mêmes)
//!
//! - YuNet : voir [`super::yunet`] (entrée BGR `[1, 3, 640, 640]`, 0 à 255 ; douze sorties).
//! - SFace : entrée `data` `[1, 3, 112, 112]`, sortie `fc1` `[1, 128]`. La soustraction de 127,5 et la
//!   division par 128 sont **dans le modèle** (`Sub` puis `Mul`) : on lui donne l'imagette alignée en
//!   **RGB**, 0 à 255, comme `FaceRecognizerSF::feature` d'OpenCV (`swapRB`, sans échelle).

use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use ort::session::Session;
use ort::value::Tensor;
use sha2::{Digest, Sha256};

use ostal_video::Image;

use super::engine::{FaceEngine, FoundFace, Signature, CROP_SIDE, DIM};
use super::geometry::{align_crop, is_gray, laplacian_variance, quality};
use super::yunet::{self, Detected, Head, INPUT, SCORE_MIN, STRIDES};
use crate::detection::onnx::{init_runtime, model_dirs, trusted};

pub const DETECTOR: &str = "face-detector.onnx";
pub const RECOGNIZER: &str = "face-recognizer.onnx";
pub const DETECTOR_SHA256: &str =
    "8f2383e4dd3cfbb4553ea8718107fc0423210dc964f9f4280604804ed2552fa4";
pub const RECOGNIZER_SHA256: &str =
    "0ba9fbfa01b5270c96627c4ef784da859931e02f04419c829e83484087c34e79";

/// JPEG vers pixels RGB (même décodeur que le client : `zune-jpeg`, Rust pur), **remis à
/// l'endroit** selon l'orientation EXIF (les photos de téléphone sont enregistrées couchées) : le
/// moteur et `faces-essai` passent tous deux par ici.
pub fn decode_jpeg(bytes: &[u8]) -> Option<Image> {
    let image = decode_raw(bytes)?;
    Some(super::exif::apply(image, super::exif::orientation(bytes)))
}

fn decode_raw(bytes: &[u8]) -> Option<Image> {
    let mut decoder = zune_jpeg::JpegDecoder::new(zune_core::bytestream::ZCursor::new(bytes));
    let rgb = decoder.decode().ok()?;
    let info = decoder.info()?;
    let (width, height) = (usize::from(info.width), usize::from(info.height));
    if width == 0 || height == 0 || rgb.len() != width * height * 3 {
        return None;
    }
    Some(Image {
        width: u32::from(info.width),
        height: u32::from(info.height),
        rgb,
    })
}

fn sha256_hex(path: &Path) -> Result<String, String> {
    use std::io::Read;
    let mut file = std::fs::File::open(path).map_err(|e| format!("illisible ({})", e.kind()))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| format!("illisible ({})", e.kind()))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

/// Un fichier de modèle de confiance : à l'utilisateur, non modifiable par d'autres, et dont
/// l'empreinte est celle qu'on a épinglée.
fn verify(path: &Path, pinned: &str) -> Result<(), String> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    trusted(path).map_err(|why| format!("{name} refusé : {why}"))?;
    let found = sha256_hex(path).map_err(|why| format!("{name} {why}"))?;
    if found != pinned {
        return Err(format!(
            "{name} refusé : empreinte SHA-256 inattendue ({}…, attendue {}…) ; ce n'est pas le \
             modèle prévu (voir docs/reconnaissance-visages.md)",
            &found[..12],
            &pinned[..12]
        ));
    }
    Ok(())
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// CoreML d'abord (avec un cache de modèles compilés dans le dossier des modèles), sinon le
/// processeur : ces modèles sont petits.
fn open(path: &Path, coreml_cache: Option<&Path>) -> Result<(Session, &'static str), String> {
    let text = |e: ort::Error<_>| e.to_string();
    if let Some(cache) = coreml_cache {
        let attempt = || -> Result<Session, String> {
            let _ = crate::persistence::ensure_private_dir(cache);
            let ep = ort::ep::CoreML::default()
                .with_compute_units(ort::ep::coreml::ComputeUnits::All)
                .with_model_format(ort::ep::coreml::ModelFormat::MLProgram)
                .with_model_cache_dir(cache.display())
                .build()
                .error_on_failure();
            let builder = Session::builder().map_err(|e| e.to_string())?;
            let mut builder = builder.with_execution_providers([ep]).map_err(text)?;
            builder.commit_from_file(path).map_err(|e| e.to_string())
        };
        match attempt() {
            Ok(session) => return Ok((session, "CoreML")),
            Err(why) => log::info!("visages : CoreML indisponible ({why}), processeur"),
        }
    }
    let builder = Session::builder().map_err(|e| e.to_string())?;
    let mut builder = builder.with_intra_threads(2).map_err(text)?;
    let session = builder.commit_from_file(path).map_err(|e| e.to_string())?;
    Ok((session, "CPU"))
}

/// Un visage, avec tout ce que l'outil d'essai montre.
#[derive(Clone)]
pub struct Candidate {
    pub detected: Detected,
    /// Variance du laplacien de l'imagette (netteté).
    pub sharp: f32,
    pub found: FoundFace,
}

pub struct OnnxFaceEngine {
    detector: Mutex<Session>,
    recognizer: Mutex<Session>,
    detector_input: String,
    recognizer_input: String,
    label: String,
}

fn input_of(
    session: &Session,
    wanted: &[&str],
    shape: [i64; 4],
    what: &str,
) -> Result<String, String> {
    let input = session
        .inputs()
        .iter()
        .find(|i| wanted.contains(&i.name()))
        .or_else(|| session.inputs().first())
        .ok_or_else(|| format!("{what} : pas d'entrée"))?;
    let found: Vec<i64> = input
        .dtype()
        .tensor_shape()
        .map(|s| s.to_vec())
        .unwrap_or_default();
    if found != shape {
        return Err(format!(
            "{what} : entrée {found:?}, attendue {shape:?} (autre modèle ?)"
        ));
    }
    Ok(input.name().to_string())
}

impl OnnxFaceEngine {
    /// Cherche les deux modèles : `Ok(None)` s'ils sont absents (« moteur indisponible »), `Err`
    /// (la raison, en clair) s'ils sont refusés ou ne se chargent pas. `coreml` : essayer CoreML
    /// (le cache s'écrit alors dans `models/coreml-cache`) ; faux : processeur seulement, rien
    /// d'écrit.
    pub fn load(models: &Path, coreml: bool) -> Result<Option<OnnxFaceEngine>, String> {
        let Some(dir) = model_dirs(models)
            .into_iter()
            .find(|d| d.join(DETECTOR).is_file() || d.join(RECOGNIZER).is_file())
        else {
            return Ok(None);
        };
        let (det, rec) = (dir.join(DETECTOR), dir.join(RECOGNIZER));
        for (path, name) in [(&det, DETECTOR), (&rec, RECOGNIZER)] {
            if !path.is_file() {
                return Err(format!("{name} absent de {}", dir.display()));
            }
        }
        verify(&det, DETECTOR_SHA256)?;
        verify(&rec, RECOGNIZER_SHA256)?;
        init_runtime(models)?;
        let cache = coreml.then(|| models.join("coreml-cache"));
        let (detector, det_engine) = open(&det, cache.as_deref())?;
        let (recognizer, rec_engine) = open(&rec, cache.as_deref())?;
        let side = INPUT as i64;
        let detector_input = input_of(&detector, &["input"], [1, 3, side, side], "YuNet")?;
        let recognizer_input = input_of(
            &recognizer,
            &["data"],
            [1, 3, CROP_SIDE as i64, CROP_SIDE as i64],
            "SFace",
        )?;
        let label = if det_engine == rec_engine {
            format!("YuNet + SFace, {det_engine}")
        } else {
            format!("YuNet ({det_engine}) + SFace ({rec_engine})")
        };
        Ok(Some(OnnxFaceEngine {
            detector: Mutex::new(detector),
            recognizer: Mutex::new(recognizer),
            detector_input,
            recognizer_input,
            label,
        }))
    }

    fn detect(&self, image: &Image) -> Result<Vec<Detected>, String> {
        let (data, scale) = yunet::preprocess(image);
        let tensor =
            Tensor::from_array(([1usize, 3, INPUT, INPUT], data)).map_err(|e| e.to_string())?;
        let mut session = lock(&self.detector);
        let outputs = session
            .run(ort::inputs![self.detector_input.as_str() => tensor])
            .map_err(|e| e.to_string())?;
        let mut pieces: Vec<[&[f32]; 4]> = Vec::new();
        for stride in STRIDES {
            let mut four: [&[f32]; 4] = [&[]; 4];
            for (slot, name) in ["cls", "obj", "bbox", "kps"].into_iter().enumerate() {
                let key = format!("{name}_{stride}");
                let value = outputs
                    .get(key.as_str())
                    .ok_or_else(|| format!("YuNet : sortie {key} absente (autre modèle ?)"))?;
                let (_, values) = value
                    .try_extract_tensor::<f32>()
                    .map_err(|e| e.to_string())?;
                four[slot] = values;
            }
            pieces.push(four);
        }
        let heads: Vec<Head<'_>> = STRIDES
            .iter()
            .zip(&pieces)
            .map(|(stride, p)| Head {
                stride: *stride,
                cls: p[0],
                obj: p[1],
                bbox: p[2],
                kps: p[3],
            })
            .collect();
        yunet::decode(&heads, scale, SCORE_MIN)
    }

    /// La signature de l'imagette alignée (RGB, 112 × 112).
    fn embed(&self, crop: &[u8]) -> Result<Signature, String> {
        let plane = CROP_SIDE * CROP_SIDE;
        let mut data = vec![0.0f32; 3 * plane];
        for (i, px) in crop.as_chunks::<3>().0.iter().enumerate() {
            for c in 0..3 {
                data[c * plane + i] = f32::from(px[c]);
            }
        }
        let tensor = Tensor::from_array(([1usize, 3, CROP_SIDE, CROP_SIDE], data))
            .map_err(|e| e.to_string())?;
        let mut session = lock(&self.recognizer);
        let outputs = session
            .run(ort::inputs![self.recognizer_input.as_str() => tensor])
            .map_err(|e| e.to_string())?;
        let (shape, values) = outputs[0]
            .try_extract_tensor::<f32>()
            .map_err(|e| e.to_string())?;
        if values.len() != DIM {
            return Err(format!(
                "SFace : sortie de {} nombres, {DIM} attendus ({shape:?})",
                values.len()
            ));
        }
        Signature::new(values.to_vec()).ok_or_else(|| "SFace : signature inutilisable".to_string())
    }

    /// Tous les visages trouvés, qualité comprise (même ceux que le serveur écartera).
    pub fn candidates(&self, image: &Image) -> Result<Vec<Candidate>, String> {
        let mut out = Vec::new();
        for detected in self.detect(image)? {
            let Some(crop) = align_crop(image, &detected.landmarks) else {
                continue;
            };
            let sharp = laplacian_variance(&crop, CROP_SIDE);
            let quality = quality(
                detected.height(),
                detected.score,
                &detected.landmarks,
                sharp,
            );
            let signature = self.embed(&crop)?;
            out.push(Candidate {
                sharp,
                found: FoundFace {
                    signature,
                    quality,
                    night: is_gray(&crop),
                    crop,
                },
                detected,
            });
        }
        out.sort_by(|a, b| b.found.quality.total_cmp(&a.found.quality));
        Ok(out)
    }
}

impl FaceEngine for OnnxFaceEngine {
    fn name(&self) -> String {
        self.label.clone()
    }

    fn analyse(&self, jpeg: &[u8]) -> Result<Vec<FoundFace>, String> {
        let image = decode_jpeg(jpeg).ok_or("image illisible")?;
        Ok(self
            .candidates(&image)?
            .into_iter()
            .map(|c| c.found)
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("faces-real-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn missing_models_mean_no_engine_not_an_error() {
        let dir = temp("absent");
        assert!(matches!(OnnxFaceEngine::load(&dir, false), Ok(None)));
        // Un seul des deux : une erreur claire.
        std::fs::write(dir.join(DETECTOR), b"x").unwrap();
        let why = OnnxFaceEngine::load(&dir, false).err().unwrap();
        assert!(why.contains(RECOGNIZER), "{why}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_different_file_is_refused_with_a_clear_message() {
        use std::os::unix::fs::PermissionsExt;
        let dir = temp("hash");
        for name in [DETECTOR, RECOGNIZER] {
            let path = dir.join(name);
            std::fs::write(&path, b"pas le bon modele").unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        }
        let why = OnnxFaceEngine::load(&dir, false).err().unwrap();
        assert!(
            why.contains("empreinte SHA-256 inattendue") && why.contains(DETECTOR),
            "{why}"
        );
        // Des droits trop larges : refusé avant même l'empreinte.
        std::fs::set_permissions(dir.join(DETECTOR), std::fs::Permissions::from_mode(0o666))
            .unwrap();
        let why = OnnxFaceEngine::load(&dir, false).err().unwrap();
        assert!(why.contains("droits trop larges"), "{why}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_pinned_digests_are_well_formed() {
        for d in [DETECTOR_SHA256, RECOGNIZER_SHA256] {
            assert_eq!(d.len(), 64);
            assert!(d
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
        }
    }

    #[test]
    fn a_jpeg_decodes_and_garbage_does_not() {
        let mut jpeg = Vec::new();
        jpeg_encoder::Encoder::new(&mut jpeg, 80)
            .encode(
                &vec![120u8; 32 * 24 * 3],
                32,
                24,
                jpeg_encoder::ColorType::Rgb,
            )
            .unwrap();
        let image = decode_jpeg(&jpeg).unwrap();
        assert_eq!((image.width, image.height), (32, 24));
        assert!(decode_jpeg(b"pas un jpeg").is_none());
        assert!(decode_jpeg(&[]).is_none());
    }

    /// CoreML et processeur : mêmes signatures (cosinus > 0,99) si CoreML démarre. Même mode d'emploi
    /// que l'essai ci-dessous ; CoreML écrit son cache dans `<MH_FACE_MODELS>/coreml-cache`.
    #[test]
    #[ignore = "manuel : MH_FACE_MODELS et ORT_DYLIB_PATH"]
    fn coreml_and_cpu_give_the_same_signatures() {
        let dir =
            std::path::PathBuf::from(std::env::var("MH_FACE_MODELS").expect("MH_FACE_MODELS"));
        let cpu = OnnxFaceEngine::load(&dir, false)
            .expect("moteur")
            .expect("modèles");
        let ml = OnnxFaceEngine::load(&dir, true)
            .expect("moteur")
            .expect("modèles");
        eprintln!("moteurs : {} / {}", cpu.name(), ml.name());
        for seed in 1..=3usize {
            let crop: Vec<u8> = (0..CROP_SIDE * CROP_SIDE * 3)
                .map(|i| ((i * (37 + seed) + seed * 11) % 251) as u8)
                .collect();
            let (a, b) = (cpu.embed(&crop).unwrap(), ml.embed(&crop).unwrap());
            eprintln!("entrée {seed} : cosinus CPU / CoreML {:.5}", a.cosine(&b));
            if ml.name().contains("CoreML") {
                assert!(a.cosine(&b) > 0.99);
            }
        }
    }

    /// Essai manuel avec les vrais modèles (jamais en CI : ni modèles ni ONNX Runtime dans le
    /// dépôt) : `MH_FACE_MODELS=<dossier contenant face-detector.onnx et face-recognizer.onnx,
    /// vérifiés par SHA-256> ORT_DYLIB_PATH=<libonnxruntime.dylib> cargo test --offline -p
    /// ostal-server faces::real -- --ignored --nocapture`. Aucune photo : une image synthétique.
    #[test]
    #[ignore = "manuel : MH_FACE_MODELS et ORT_DYLIB_PATH"]
    fn the_real_models_load_and_an_empty_image_has_no_face() {
        let dir =
            std::path::PathBuf::from(std::env::var("MH_FACE_MODELS").expect("MH_FACE_MODELS"));
        let engine = OnnxFaceEngine::load(&dir, false)
            .expect("moteur")
            .expect("modèles présents");
        eprintln!("moteur : {}", engine.name());
        // Formes : relues par `load` (entrées 1×3×640×640 et 1×3×112×112) ; ici, les sorties.
        let blank = Image {
            width: 1024,
            height: 576,
            rgb: vec![110; 1024 * 576 * 3],
        };
        let started = std::time::Instant::now();
        assert!(
            engine.candidates(&blank).expect("YuNet").is_empty(),
            "une image grise n'a pas de visage"
        );
        eprintln!("image vide : {:?}", started.elapsed());
        // Un dégradé coloré, sans visage non plus.
        let mut rgb = Vec::new();
        for y in 0..360u32 {
            for x in 0..640u32 {
                rgb.extend([(x % 256) as u8, (y % 256) as u8, ((x + y) % 256) as u8]);
            }
        }
        let gradient = Image {
            width: 640,
            height: 360,
            rgb,
        };
        assert!(engine.candidates(&gradient).expect("YuNet").is_empty());
        // SFace : une imagette quelconque donne 128 nombres de norme 1, et deux entrées
        // différentes ne donnent pas la même signature.
        let a = engine
            .embed(&vec![90u8; CROP_SIDE * CROP_SIDE * 3])
            .expect("SFace");
        let noisy: Vec<u8> = (0..CROP_SIDE * CROP_SIDE * 3)
            .map(|i| ((i * 37) % 251) as u8)
            .collect();
        let b = engine.embed(&noisy).expect("SFace");
        assert_eq!(a.values().len(), DIM);
        let norm: f32 = a.values().iter().map(|v| v * v).sum();
        assert!((norm - 1.0).abs() < 1e-3);
        assert_ne!(a, b);
        eprintln!(
            "similarité de deux imagettes sans visage : {:.3}",
            a.cosine(&b)
        );
        // Déterminisme : la même entrée donne la même signature.
        assert_eq!(engine.embed(&noisy).expect("SFace"), b);
        // Du bruit pur : pas de visage.
        let mut state = 0x1234_5678_9abc_def0u64;
        let rgb: Vec<u8> = (0..640 * 480 * 3)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                (state >> 24) as u8
            })
            .collect();
        let noise = Image {
            width: 640,
            height: 480,
            rgb,
        };
        assert!(
            engine.candidates(&noise).expect("YuNet").is_empty(),
            "le bruit n'a pas de visage"
        );
        // Le chemin complet par JPEG.
        let mut jpeg = Vec::new();
        jpeg_encoder::Encoder::new(&mut jpeg, 80)
            .encode(&blank.rgb, 1024, 576, jpeg_encoder::ColorType::Rgb)
            .unwrap();
        assert!(engine.analyse(&jpeg).expect("analyse").is_empty());
    }
}
