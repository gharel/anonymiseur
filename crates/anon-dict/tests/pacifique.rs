//! Mesure de la règle d'orthographe des noms du Pacifique (règle 4 du
//! détecteur à dictionnaires) : ses propositions, reconnues à leur confiance
//! [`PACIFIC_NAME_CONFIDENCE`], sur tout le jeu de contrôle
//! (`tools/model/controle/controle.jsonl`, toutes langues) et sur les textes de
//! `exemples/`. La règle n'est gardée que si sa précision reste au-dessus de
//! [`MIN_PRECISION`]. Détail : `cargo test -p anon-dict --test pacifique -- --nocapture`.
#![allow(clippy::unwrap_used, clippy::print_stdout)]

use anon_core::{BlockContext, BlockRole, DetectOptions, Detector, Profile, TextBlock};
use anon_dict::{DictionaryDetector, PACIFIC_NAME_CONFIDENCE};
use serde_json::Value;
use std::path::PathBuf;

/// Précision minimale des propositions de la règle.
const MIN_PRECISION: f64 = 0.9;
/// Propositions justes minimales : la règle doit servir.
const MIN_CORRECT: usize = 3;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn is_person(kind: &str) -> bool {
    matches!(kind, "PERSONNE" | "NOM" | "PRENOM")
}

/// Textes et noms de personnes attendus : jeu de contrôle, puis exemples texte.
fn corpus() -> Vec<(String, Vec<String>)> {
    let mut out = Vec::new();
    let raw = std::fs::read_to_string(root().join("tools/model/controle/controle.jsonl")).unwrap();
    for line in raw.lines().filter(|l| !l.trim().is_empty()) {
        let v: Value = serde_json::from_str(line).unwrap();
        let persons = v["entites"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| is_person(e["type"].as_str().unwrap()))
            .map(|e| e["valeur"].as_str().unwrap().to_string())
            .collect();
        out.push((v["text"].as_str().unwrap().to_string(), persons));
    }
    let dir = root().join("exemples");
    let attendu: Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("attendu.json")).unwrap()).unwrap();
    for f in attendu["fichiers"].as_array().unwrap() {
        let name = f["fichier"].as_str().unwrap();
        if !(name.ends_with(".txt") || name.ends_with(".md") || name.ends_with(".csv")) {
            continue;
        }
        let persons = f["entites"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| is_person(e["type"].as_str().unwrap()))
            .map(|e| e["valeur"].as_str().unwrap().to_string())
            .collect();
        out.push((std::fs::read_to_string(dir.join(name)).unwrap(), persons));
    }
    out
}

#[test]
fn precision_de_la_regle_des_noms_du_pacifique() {
    let detector = DictionaryDetector::new();
    let opts = DetectOptions {
        profile: Profile::Renforce,
        ..Default::default()
    };
    let (mut correct, mut wrong) = (Vec::new(), Vec::new());
    for (text, persons) in corpus() {
        // Bloc par paragraphe, comme les gestionnaires de fichiers.
        for para in text.split("\n\n") {
            let block = TextBlock {
                text: para.to_string(),
                ctx: BlockContext::new("mesure", BlockRole::Body),
            };
            for d in detector.detect(&block, &opts) {
                if d.confidence != PACIFIC_NAME_CONFIDENCE {
                    continue;
                }
                assert!(d.kind.is_person_part(), "{:?}", d.kind);
                let value = &para[d.start..d.end];
                if persons
                    .iter()
                    .any(|p| p.contains(value) || value.contains(p.as_str()))
                {
                    correct.push(value.to_string());
                } else {
                    wrong.push(format!("« {value} » dans « {para} »"));
                }
            }
        }
    }
    let total = correct.len() + wrong.len();
    let precision = correct.len() as f64 / total.max(1) as f64;
    println!(
        "Noms du Pacifique : {} propositions, {} justes, précision {:.2}",
        total,
        correct.len(),
        precision
    );
    correct.iter().for_each(|c| println!("  juste : {c}"));
    wrong.iter().for_each(|w| println!("  faux : {w}"));
    assert!(
        correct.len() >= MIN_CORRECT,
        "{} propositions justes",
        correct.len()
    );
    assert!(precision >= MIN_PRECISION, "précision {precision:.2}");
}
