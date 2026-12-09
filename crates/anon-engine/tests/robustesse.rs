//! Robustesse : fichiers vides, inconnus, anciens, corrompus ; annulation.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use anon_core::{Profile, Session};
use anon_engine::{AnonymizeOptions, Engine, EngineError, InputFile, Progress};
use common::*;
use std::sync::Mutex;

/// 8. Erreurs par fichier au milieu d'un lot, jamais de panique.
#[test]
fn lot_avec_fichiers_illisibles() {
    let engine = Engine::standard();
    let mut contrat = input("contrat-prestation.docx").bytes;
    contrat.truncate(contrat.len() / 2);
    let files = vec![
        input("notes.txt"),
        InputFile::new("vide.docx", Vec::new()),
        InputFile::new("inconnu.zzz", b"abc".to_vec()),
        InputFile::new("ancien.doc", vec![0xD0, 0xCF, 0x11, 0xE0]),
        InputFile::new("raccourci.gdoc", b"{\"url\":\"x\"}".to_vec()),
        InputFile::new("corrompu.docx", b"PK\x03\x04 pas un zip".to_vec()),
        InputFile::new("tronque.docx", contrat),
        InputFile::new("sans-extension", b"Jean Dupont".to_vec()),
        input("brief.md"),
    ];
    let analysis = analyze(&engine, &files, Profile::Standard);
    let errs: Vec<Option<&EngineError>> = analysis.files.iter().map(|f| f.error.as_ref()).collect();
    assert!(errs[0].is_none());
    assert!(matches!(errs[1], Some(EngineError::Empty)));
    assert!(matches!(errs[2], Some(EngineError::Unsupported { extension }) if extension == "zzz"));
    let doc = errs[3].unwrap().to_string();
    assert!(
        doc.contains("réenregistrez") && doc.contains(".docx"),
        "{doc}"
    );
    assert!(errs[4].unwrap().to_string().contains("Télécharger"));
    assert!(matches!(errs[5], Some(EngineError::Format(_))));
    assert!(matches!(errs[6], Some(EngineError::Format(_))));
    assert!(
        matches!(errs[7], Some(EngineError::Unsupported { extension }) if extension.is_empty())
    );
    assert!(errs[8].is_none());
    // Les fichiers lisibles sont analysés.
    assert!(
        analysis
            .candidates
            .iter()
            .any(|c| c.files.iter().any(|f| f == "notes.txt"))
    );
    assert!(
        analysis
            .candidates
            .iter()
            .any(|c| c.files.iter().any(|f| f == "brief.md"))
    );
    // Aucun message d'erreur ne contient de contenu.
    for e in errs.into_iter().flatten() {
        assert!(!e.to_string().contains("Dupont"));
    }

    // Les autres opérations renvoient une erreur, sans paniquer.
    let mut session = Session::new();
    engine.apply_selection(&analysis, &mut session);
    for f in &files[1..8] {
        assert!(
            engine
                .anonymize(f, &analysis, &mut session, &AnonymizeOptions::default())
                .is_err()
        );
        assert!(engine.restore(f, &session).is_err());
        assert!(engine.export_text(f, &session).is_err());
    }
}

/// Fichiers tronqués à plusieurs longueurs : jamais de panique.
#[test]
fn fichiers_tronques() {
    let engine = Engine::standard();
    for f in handled(&engine) {
        let full = input(&f.name).bytes;
        for cut in [1, 10, 100, full.len() / 3, full.len() - 1] {
            let file = InputFile::new(f.name.clone(), full[..cut.min(full.len())].to_vec());
            let analysis = analyze(&engine, std::slice::from_ref(&file), Profile::Renforce);
            let mut session = Session::new();
            engine.apply_selection(&analysis, &mut session);
            let _ = engine.anonymize(&file, &analysis, &mut session, &AnonymizeOptions::default());
            let _ = engine.restore(&file, &session);
        }
    }
}

/// Annule après le premier fichier.
struct CancelAfterFirst {
    steps: Mutex<Vec<(usize, usize)>>,
}

impl Progress for CancelAfterFirst {
    fn step(&self, done: usize, total: usize, _label: &str) {
        self.steps.lock().unwrap().push((done, total));
    }
    fn cancelled(&self) -> bool {
        !self.steps.lock().unwrap().is_empty()
    }
}

#[test]
fn annulation_entre_deux_fichiers() {
    let engine = Engine::standard();
    let files = vec![
        input("notes.txt"),
        input("brief.md"),
        input("contrat-prestation.docx"),
    ];
    let progress = CancelAfterFirst {
        steps: Mutex::new(Vec::new()),
    };
    let analysis = engine.analyze(&files, &opts(Profile::Standard), &Session::new(), &progress);
    assert!(analysis.cancelled);
    assert!(analysis.files[0].error.is_none());
    assert!(matches!(
        analysis.files[1].error,
        Some(EngineError::Cancelled)
    ));
    assert!(matches!(
        analysis.files[2].error,
        Some(EngineError::Cancelled)
    ));
    assert!(
        analysis
            .candidates
            .iter()
            .all(|c| c.files.iter().all(|f| f == "notes.txt"))
    );
    assert_eq!(progress.steps.lock().unwrap()[0], (0, 3));
}

/// Fichier de `lines` lignes, chacune avec un courriel fictif différent.
fn long_csv(lines: usize) -> InputFile {
    let mut text = String::from(
        "Nom;Courriel
",
    );
    for k in 0..lines {
        text.push_str(&format!(
            "Fictif{k};personne{k}@example.com
"
        ));
    }
    InputFile::new("long.csv", text.into_bytes())
}

/// Relève l'avancement dans le fichier ; annule au premier relevé si demandé.
struct WatchWithin {
    parts: Mutex<Vec<f32>>,
    cancel_on_first: bool,
}

impl Progress for WatchWithin {
    fn step(&self, _done: usize, _total: usize, _label: &str) {}
    fn cancelled(&self) -> bool {
        self.cancel_on_first && !self.parts.lock().unwrap().is_empty()
    }
    fn within(&self, part: f32) {
        self.parts.lock().unwrap().push(part);
    }
}

/// Un seul gros fichier : l'avancement progresse pendant sa détection, au
/// lieu de rester à zéro jusqu'à la fin.
#[test]
fn avancement_dans_un_gros_fichier() {
    let engine = Engine::standard();
    let progress = WatchWithin {
        parts: Mutex::new(Vec::new()),
        cancel_on_first: false,
    };
    let analysis = engine.analyze(
        &[long_csv(6_000)],
        &opts(Profile::Standard),
        &Session::new(),
        &progress,
    );
    assert!(!analysis.cancelled);
    let parts = progress.parts.lock().unwrap();
    assert!(parts.len() >= 10, "{} relevés", parts.len());
    assert!(parts.windows(2).all(|w| w[0] <= w[1]));
    assert!(parts.iter().all(|p| (0.0..=1.0).contains(p)));
    assert!(*parts.last().unwrap() > 0.9);
}

/// Échap pendant la détection d'un gros fichier : arrêt sans attendre la fin
/// du fichier, et aucune valeur de ce fichier dans l'analyse.
#[test]
fn annulation_pendant_un_gros_fichier() {
    let engine = Engine::standard();
    let progress = WatchWithin {
        parts: Mutex::new(Vec::new()),
        cancel_on_first: true,
    };
    let analysis = engine.analyze(
        &[long_csv(6_000), input("notes.txt")],
        &opts(Profile::Standard),
        &Session::new(),
        &progress,
    );
    assert!(analysis.cancelled);
    assert!(matches!(
        analysis.files[0].error,
        Some(EngineError::Cancelled)
    ));
    assert!(matches!(
        analysis.files[1].error,
        Some(EngineError::Cancelled)
    ));
    assert!(analysis.candidates.is_empty());
    assert_eq!(progress.parts.lock().unwrap().len(), 1);
}

/// IA de noms factice : relève le rôle des blocs qu'elle reçoit.
struct FakeNer {
    roles: Mutex<Vec<anon_core::BlockRole>>,
}

impl anon_core::Detector for FakeNer {
    fn name(&self) -> &'static str {
        "ner"
    }
    fn detect(
        &self,
        block: &anon_core::TextBlock,
        _opts: &anon_core::DetectOptions,
    ) -> Vec<anon_core::Detection> {
        self.roles.lock().unwrap().push(block.ctx.role);
        Vec::new()
    }
}

/// Demande l'arrêt de l'IA de noms dans les cellules dès le départ.
struct SkipNer;

impl Progress for SkipNer {
    fn step(&self, _done: usize, _total: usize, _label: &str) {}
    fn skip_ner_in_cells(&self) -> bool {
        true
    }
}

/// « Continuer sans l'IA » pendant une longue analyse : l'IA de noms ne lit
/// plus les cellules de tableur, mais toujours le texte des autres fichiers,
/// et l'analyse compte les cellules lues sans elle.
#[test]
fn cellules_lues_sans_ia_a_la_demande() {
    let ner = std::sync::Arc::new(FakeNer {
        roles: Mutex::new(Vec::new()),
    });
    struct Shared(std::sync::Arc<FakeNer>);
    impl anon_core::Detector for Shared {
        fn name(&self) -> &'static str {
            self.0.name()
        }
        fn detect(
            &self,
            block: &anon_core::TextBlock,
            opts: &anon_core::DetectOptions,
        ) -> Vec<anon_core::Detection> {
            self.0.detect(block, opts)
        }
    }
    let engine = Engine::standard_builder()
        .detector(Box::new(Shared(std::sync::Arc::clone(&ner))))
        .build();
    let files = [long_csv(50), input("notes.txt")];

    let analysis = engine.analyze(&files, &opts(Profile::Standard), &Session::new(), &SkipNer);
    let roles = ner.roles.lock().unwrap().clone();
    assert!(!roles.is_empty(), "le texte hors tableur reste lu");
    assert!(roles.iter().all(|r| *r != anon_core::BlockRole::Cell));
    assert!(analysis.files[0].ner_skipped_cells > 50);
    assert_eq!(analysis.files[1].ner_skipped_cells, 0);
    assert_eq!(
        analysis.ner_skipped_cells(),
        analysis.files[0].ner_skipped_cells
    );
    // Les règles et les dictionnaires lisent toujours les cellules.
    assert!(!analysis.candidates.is_empty());

    ner.roles.lock().unwrap().clear();
    let analysis = engine.analyze(
        &files,
        &opts(Profile::Standard),
        &Session::new(),
        &anon_engine::NoProgress,
    );
    assert!(
        ner.roles
            .lock()
            .unwrap()
            .contains(&anon_core::BlockRole::Cell)
    );
    assert_eq!(analysis.ner_skipped_cells(), 0);
}

#[test]
fn extensions_gerees() {
    let engine = Engine::standard();
    let exts = engine.supported_extensions();
    for e in ["docx", "xlsx", "pptx", "txt", "md", "csv"] {
        assert!(exts.contains(&e), "{e}");
    }
    assert!(!exts.contains(&"doc"));
    assert!(!exts.contains(&"pdf"));
    let mut sorted = exts.clone();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(sorted, exts);
}

/// Les identifiants et extraits ne fuient pas par `Debug`.
#[test]
fn debug_sans_contenu() {
    let engine = Engine::standard();
    let analysis = engine.analyze_text(
        "Contrat signé par Jean Dupont, jean.dupont@example.com.",
        &opts(Profile::Standard),
        &Session::new(),
    );
    assert!(!analysis.candidates.is_empty());
    let dbg = format!("{analysis:?} {engine:?}");
    assert!(
        !dbg.contains("Dupont") && !dbg.contains("example.com"),
        "{dbg}"
    );
    let file = InputFile::new("Jean Dupont.txt", b"x".to_vec());
    assert!(!format!("{file:?}").contains("Dupont"));
}
