//! Recette des fichiers produits : chaque exemple Word, Excel, PowerPoint et
//! OpenDocument est masqué par le moteur, puis restauré.
//!
//! Avec la variable `ANON_RECETTE_DIR`, les fichiers masqués et restaurés sont
//! écrits dans ce dossier : la tâche « Recette Office » de la CI
//! (`.github/workflows/ci.yml`) les ouvre ensuite avec LibreOffice sans
//! interface. Sans la variable, le parcours est vérifié et rien n'est écrit.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use anon_core::{Profile, Session};
use anon_engine::{AnonymizeOptions, Engine, InputFile};
use common::*;
use std::path::{Path, PathBuf};

/// Dossier de sortie de la recette, donné par la CI.
const RECETTE_DIR: &str = "ANON_RECETTE_DIR";

/// Formats ouverts par LibreOffice dans la recette.
const OFFICE_EXTENSIONS: [&str; 6] = ["docx", "xlsx", "pptx", "odt", "ods", "odp"];

/// Masque puis restaure chaque exemple Office et OpenDocument ; écrit les deux
/// fichiers dans `dir` s'il est donné. Renvoie les noms des fichiers produits.
fn produce(dir: Option<&Path>) -> Vec<String> {
    let engine = Engine::standard();
    let mut names: Vec<String> = std::fs::read_dir(exemples())
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| {
            n.rsplit_once('.')
                .is_some_and(|(_, ext)| OFFICE_EXTENSIONS.contains(&ext))
        })
        .collect();
    names.sort();
    for ext in OFFICE_EXTENSIONS {
        assert!(
            names.iter().any(|n| n.ends_with(&format!(".{ext}"))),
            "aucun exemple .{ext}"
        );
    }
    if let Some(d) = dir {
        std::fs::create_dir_all(d).unwrap();
    }
    let mut produced = Vec::new();
    for name in &names {
        let file = input(name);
        let analysis = analyze(&engine, std::slice::from_ref(&file), Profile::Renforce);
        assert!(analysis.files[0].error.is_none(), "{name}");
        let mut session = Session::new();
        engine.apply_selection(&analysis, &mut session);
        let masked = engine
            .anonymize(&file, &analysis, &mut session, &AnonymizeOptions::default())
            .unwrap_or_else(|e| panic!("{name} : {e}"));
        assert!(!masked.bytes.is_empty(), "{name}");
        let restored = engine
            .restore(
                &InputFile::new(masked.name.clone(), masked.bytes.clone()),
                &session,
            )
            .unwrap_or_else(|e| panic!("{name} restauré : {e}"));
        for (out_name, bytes) in [
            (&masked.name, &masked.bytes),
            (&restored.name, &restored.bytes),
        ] {
            if let Some(d) = dir {
                std::fs::write(d.join(out_name), bytes).unwrap();
            }
            produced.push(out_name.clone());
        }
    }
    produced
}

/// Parcours de la recette ; fichiers écrits seulement si la CI le demande.
#[test]
fn fichiers_office_produits_pour_libreoffice() {
    let dir = std::env::var_os(RECETTE_DIR).map(PathBuf::from);
    let produced = produce(dir.as_deref());
    assert!(produced.iter().any(|n| n.ends_with("_masque.docx")));
    assert!(produced.iter().any(|n| n.ends_with("_restaure.odp")));
    if let Some(d) = dir {
        for n in &produced {
            assert!(d.join(n).is_file(), "{n} absent de la recette");
        }
    }
}

/// Le dossier donné reçoit les fichiers masqués et restaurés, et eux seuls ;
/// sans dossier, `produce` n'écrit rien (aucun chemin ne lui est donné).
#[test]
fn la_recette_ecrit_dans_le_dossier_donne_et_seulement_la() {
    let d = std::env::temp_dir().join(format!("anon-recette-office-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let produced = produce(Some(&d));
    let mut on_disk: Vec<String> = std::fs::read_dir(&d)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    on_disk.sort();
    let mut expected = produced.clone();
    expected.sort();
    assert_eq!(on_disk, expected);
    assert!(
        produced
            .iter()
            .all(|n| n.contains("_masque.") || n.contains("_restaure.")),
        "{produced:?}"
    );
    let _ = std::fs::remove_dir_all(&d);
}
