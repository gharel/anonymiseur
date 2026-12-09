//! Débit de l'IA de noms sur des cellules de classeur fictives (commentaires
//! courts, une personne, une date et une ville inventées par ligne) : lecture
//! cellule par cellule ([`NerDetector::find`]) contre lecture par lots
//! ([`NerDetector::find_many`]), et contrôle que les deux trouvent la même chose.
//!
//! `cargo run -p anon-ner --release --example lot -- [cellules] [taille du lot]`

#![allow(clippy::print_stdout, clippy::print_stderr)]

use anon_ner::NerDetector;
use std::time::Instant;

const FIRST: &[&str] = &["Camille", "Hugo", "Léa", "Louis", "Manon", "Jules", "Chloé"];
const LAST: &[&str] = &["Fictif", "Exemplier", "Démonstre", "Testard", "Modélin"];
const TOWNS: &[&str] = &["Nouméa", "Lyon", "Rennes", "Bordeaux", "Dumbéa", "Koné"];
const FILLER: &[&str] = &[
    "Le point d'étape a porté sur le calendrier des actions.",
    "Les participants ont relu le compte rendu précédent.",
    "Une nouvelle réunion est prévue pour vérifier l'avancement.",
];

fn cell(k: usize) -> String {
    let pick =
        |l: &[&'static str], m: usize| l.get((k * m + k / 7) % l.len()).copied().unwrap_or("");
    format!(
        "Appel de {} {} le {:02}/{:02}/2025, transmis à {} {} ({}). {}",
        pick(FIRST, 3),
        pick(LAST, 5),
        1 + k % 28,
        1 + k % 12,
        pick(FIRST, 11),
        pick(LAST, 13),
        pick(TOWNS, 7),
        pick(FILLER, 17)
    )
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let n: usize = args.get(1).and_then(|a| a.parse().ok()).unwrap_or(1_000);
    let size: usize = args.get(2).and_then(|a| a.parse().ok()).unwrap_or(64);
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let d = NerDetector::from_dir(format!("{root}/assets/ner"))?;
    d.warm_up()?;
    let cells: Vec<String> = (0..n).map(cell).collect();

    let t = Instant::now();
    let one: Vec<_> = cells.iter().map(|c| d.find(c)).collect::<Result<_, _>>()?;
    let s1 = t.elapsed().as_secs_f64();
    println!(
        "cellule par cellule : {s1:.2} s ({:.1} ms par cellule)",
        s1 * 1000.0 / n as f64
    );

    let t = Instant::now();
    let mut many = Vec::with_capacity(n);
    for chunk in cells.chunks(size.max(1)) {
        let texts: Vec<&str> = chunk.iter().map(String::as_str).collect();
        many.extend(d.find_many(&texts)?);
    }
    let s2 = t.elapsed().as_secs_f64();
    println!(
        "par lots de {size} : {s2:.2} s ({:.1} ms par cellule), {:.1} fois plus rapide",
        s2 * 1000.0 / n as f64,
        s1 / s2
    );
    let differ = one
        .iter()
        .zip(&many)
        .filter(|(a, b)| {
            a.len() != b.len()
                || a.iter()
                    .zip(b.iter())
                    .any(|(x, y)| x.kind != y.kind || x.start != y.start || x.end != y.end)
        })
        .count();
    let max_conf = one
        .iter()
        .zip(&many)
        .flat_map(|(a, b)| a.iter().zip(b.iter()))
        .map(|(x, y)| (x.confidence - y.confidence).abs())
        .fold(0.0f32, f32::max);
    println!(
        "cellules aux résultats différents : {differ} ; écart de confiance maximal : {max_conf:e}"
    );
    Ok(())
}
