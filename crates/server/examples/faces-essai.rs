//! Banc d'essai de la reconnaissance des visages (`docs/reconnaissance-visages.md`, lot 1), lancé
//! à la main par Hamdi sur ses propres captures. Il passe par **le même moteur** que le serveur
//! (`ostal_server::faces::real`) : YuNet pour trouver les visages, SFace pour la signature.
//!
//! ```text
//! ORT_DYLIB_PATH=<libonnxruntime.dylib> cargo run --offline --release -p ostal-server \
//!     --example faces-essai -- <dossier d'images JPEG> <dossier des modèles>
//! ```
//!
//! Le dossier des modèles contient `face-detector.onnx` et `face-recognizer.onnx` (empreintes
//! SHA-256 vérifiées au chargement). `ORT_DYLIB_PATH` : la bibliothèque ONNX Runtime, si elle n'est
//! pas déjà dans le dossier des modèles.
//!
//! Pour chaque image (`.jpg` ou `.jpeg`, sans descendre dans les sous-dossiers) : les visages
//! trouvés, avec leur taille, le score de YuNet, la netteté, jour ou nuit, la qualité et si le
//! serveur le retiendrait. Puis la **matrice de similarité** (cosinus) entre les signatures
//! retenues et un **histogramme** des scores de toutes les paires, avec les seuils du serveur
//! (0,45 le jour, 0,55 la nuit) repérés, pour les régler sur de vraies captures.
//!
//! **N'écrit rien** : seulement sur la sortie standard (processeur seul, pas de cache CoreML). Ne
//! lit que les deux dossiers donnés, jamais le dossier de données du serveur. Les noms de fichiers
//! et les scores s'affichent : à ne pas coller dans un message public avec de vraies captures.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use ostal_server::faces::engine::MIN_QUALITY;
use ostal_server::faces::real::{decode_jpeg, OnnxFaceEngine};
use ostal_server::faces::settings::{DEFAULT_THRESHOLD_DAY, DEFAULT_THRESHOLD_NIGHT};

const MATRIX_MAX: usize = 24;

fn images_in(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|e| format!("dossier d'images illisible : {e}"))?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "jpg" | "jpeg"))
        })
        .collect();
    files.sort();
    Ok(files)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [images, models] = args.as_slice() else {
        eprintln!("usage : faces-essai <dossier d'images JPEG> <dossier des modèles>");
        return ExitCode::from(2);
    };
    match run(Path::new(images), Path::new(models)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("faces-essai : {why}");
            ExitCode::FAILURE
        }
    }
}

struct Kept {
    label: String,
    night: bool,
    signature: ostal_server::faces::engine::Signature,
}

fn run(images: &Path, models: &Path) -> Result<(), String> {
    let files = images_in(images)?;
    if files.is_empty() {
        return Err("aucune image .jpg ou .jpeg dans ce dossier".into());
    }
    let engine = OnnxFaceEngine::load(models, false)?
        .ok_or("modèles absents (face-detector.onnx et face-recognizer.onnx attendus)")?;
    println!(
        "moteur : {}",
        ostal_server::faces::engine::FaceEngine::name(&engine)
    );
    println!("seuil de qualité du serveur : {MIN_QUALITY}\n");

    let mut kept: Vec<Kept> = Vec::new();
    let (mut with_face, mut faces_total) = (0usize, 0usize);
    for (n, path) in files.iter().enumerate() {
        let name = path
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let bytes = std::fs::read(path).map_err(|e| format!("{name} : {e}"))?;
        let Some(image) = decode_jpeg(&bytes) else {
            println!("[{n:>3}] {name} : JPEG illisible");
            continue;
        };
        let started = std::time::Instant::now();
        let found = engine
            .candidates(&image)
            .map_err(|e| format!("{name} : {e}"))?;
        println!(
            "[{n:>3}] {name} ({}×{}) : {} visage(s), {:?}",
            image.width,
            image.height,
            found.len(),
            started.elapsed()
        );
        with_face += usize::from(!found.is_empty());
        faces_total += found.len();
        for (k, c) in found.iter().enumerate() {
            let used = c.found.quality >= MIN_QUALITY;
            println!(
                "      visage {k} : {:.0} px de haut, YuNet {:.2}, netteté {:.0}, {}, qualité {:.2} → {}",
                c.detected.height(),
                c.detected.score,
                c.sharp,
                if c.found.night { "nuit" } else { "jour" },
                c.found.quality,
                if used { "retenu" } else { "écarté" }
            );
            if used {
                kept.push(Kept {
                    label: format!("{n}.{k}"),
                    night: c.found.night,
                    signature: c.found.signature.clone(),
                });
            }
        }
    }
    println!(
        "\n{} image(s), {with_face} avec au moins un visage, {faces_total} visage(s), {} retenu(s).",
        files.len(),
        kept.len()
    );
    if kept.len() < 2 {
        println!("Pas assez de visages retenus pour comparer.");
        return Ok(());
    }

    // Matrice.
    let shown = kept.len().min(MATRIX_MAX);
    println!("\nSimilarité (cosinus) entre les {shown} premiers visages retenus (n = nuit) :");
    print!("{:>8}", "");
    for k in &kept[..shown] {
        print!(
            "{:>7}",
            format!("{}{}", k.label, if k.night { "n" } else { "" })
        );
    }
    println!();
    for a in &kept[..shown] {
        print!(
            "{:>8}",
            format!("{}{}", a.label, if a.night { "n" } else { "" })
        );
        for b in &kept[..shown] {
            print!("{:>7.2}", a.signature.cosine(&b.signature));
        }
        println!();
    }

    // Histogramme de toutes les paires.
    let mut scores: Vec<(f32, bool)> = Vec::new();
    for (i, a) in kept.iter().enumerate() {
        for b in &kept[i + 1..] {
            scores.push((a.signature.cosine(&b.signature), a.night || b.night));
        }
    }
    println!(
        "\nHistogramme des {} paires (une paire de nuit : au moins un visage de nuit) :",
        scores.len()
    );
    println!("{:>11}  {:>6}  {:>6}", "similarité", "jour", "nuit");
    let (lo, step, bins) = (-0.2f32, 0.05f32, 24usize);
    for bin in 0..bins {
        let (from, to) = (lo + step * bin as f32, lo + step * (bin + 1) as f32);
        let count = |night: bool| {
            scores
                .iter()
                .filter(|(s, n)| {
                    *n == night && *s >= from && (*s < to || (bin == bins - 1 && *s <= to))
                })
                .count()
        };
        let (day, night) = (count(false), count(true));
        let mark = if (from..to).contains(&DEFAULT_THRESHOLD_DAY) {
            " ← seuil de jour 0,45"
        } else if (from..to).contains(&DEFAULT_THRESHOLD_NIGHT) {
            " ← seuil de nuit 0,55"
        } else {
            ""
        };
        println!(
            "{from:>5.2}–{to:<5.2}  {day:>6}  {night:>6}  {}{}{}",
            "#".repeat(day.min(40)),
            "+".repeat(night.min(40)),
            mark
        );
    }
    let above = |t: f32, night: bool| {
        scores
            .iter()
            .filter(|(s, n)| *n == night && *s >= t)
            .count()
    };
    println!(
        "\nPaires au-dessus du seuil : jour ≥ {DEFAULT_THRESHOLD_DAY} : {}, nuit ≥ {DEFAULT_THRESHOLD_NIGHT} : {}.",
        above(DEFAULT_THRESHOLD_DAY, false),
        above(DEFAULT_THRESHOLD_NIGHT, true)
    );
    println!(
        "Lecture : deux modes attendus, les paires de personnes différentes (autour de 0 à 0,3) et les \
         paires d'une même personne (au-dessus de 0,4 à 0,5) ; un bon seuil tombe dans le creux entre les deux."
    );
    Ok(())
}
