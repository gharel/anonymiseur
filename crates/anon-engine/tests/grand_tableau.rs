//! Coût d'un grand tableau : analyse, évaluation, enregistrement et contrôle
//! de fuite d'un tableau de plusieurs milliers de lignes, toutes différentes,
//! en un temps borné. Avant les index de la session (`anon_replace::Interner`)
//! et la recherche d'une valeur par dichotomie (`Analysis::candidate`), chaque
//! étape croissait comme le carré du nombre de valeurs (docs/PERFORMANCE.md).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use anon_core::{AssessSettings, EntityKind, Profile, Session};
use anon_engine::{AnalyzeOptions, AnonymizeOptions, Engine, InputFile, NoProgress};
use std::collections::BTreeSet;
use std::time::{Duration, Instant};

/// Lignes du tableau : cinq valeurs distinctes par ligne (10 000 valeurs).
const ROWS: usize = 2_000;
/// Durée maximale des trois étapes, compilation de test (non optimisée) :
/// environ 25 s, la détection en prend l'essentiel. Avant la correction,
/// enregistrer 4 000 valeurs dans une session prenait déjà plus de 20 s dans
/// cette compilation ; l'analyse, l'évaluation et l'enregistrement en
/// enregistrent ici chacune 10 000.
const MAX_DURATION: Duration = Duration::from_secs(90);

/// Mot fictif propre à `i`, en lettres seulement (« Bacedi »).
fn word(i: usize) -> String {
    const CONSONANTS: &[u8] = b"bcdfglmnprstv";
    const VOWELS: &[u8] = b"aeiou";
    let mut out = String::new();
    let mut n = i;
    for _ in 0..4 {
        let c = CONSONANTS[n % CONSONANTS.len()];
        n /= CONSONANTS.len();
        let v = VOWELS[n % VOWELS.len()];
        n /= VOWELS.len();
        out.push(char::from(c));
        out.push(char::from(v));
    }
    let mut chars = out.chars();
    chars
        .next()
        .map(|f| f.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// Tableau fictif (courriels en `example.com`) : nom complet, nom, prénom,
/// courriel et téléphone de chaque ligne.
fn table(rows: usize) -> String {
    let mut out = String::from("Nom complet;Nom;Prénom;Courriel;Téléphone\n");
    for i in 0..rows {
        let last = word(i);
        let first = word(i + rows);
        out.push_str(&format!(
            "{first} {last};{last};{first};{}.{}@example.com;06 {:02} {:02} {:02} {:02}\n",
            first.to_lowercase(),
            last.to_lowercase(),
            i / 1_000_000 % 100,
            i / 10_000 % 100,
            i / 100 % 100,
            i % 100
        ));
    }
    out
}

#[test]
fn grand_tableau_en_temps_borne() {
    let engine = Engine::standard();
    let file = InputFile::new("grand-tableau.csv", table(ROWS).into_bytes());
    let mut opts = AnalyzeOptions::default();
    opts.detect.profile = Profile::Renforce;

    let started = Instant::now();
    let analysis = engine.analyze(
        std::slice::from_ref(&file),
        &opts,
        &Session::new(),
        &NoProgress,
    );
    let analyzed = started.elapsed();
    assert!(analysis.files.iter().all(|f| f.error.is_none()));
    for kind in [
        EntityKind::Personne,
        EntityKind::Nom,
        EntityKind::Prenom,
        EntityKind::Email,
        EntityKind::Tel,
    ] {
        let n = analysis
            .candidates
            .iter()
            .filter(|c| c.kind == kind)
            .count();
        assert!(n >= ROWS, "{kind:?} : {n}");
    }

    let t = Instant::now();
    let assessment = engine.assess(&analysis, &AssessSettings::default());
    let assessed = t.elapsed();
    assert!(!assessment.subjects.is_empty());

    let t = Instant::now();
    let mut session = Session::new();
    engine.apply_selection(&analysis, &mut session);
    let out = engine
        .anonymize(&file, &analysis, &mut session, &AnonymizeOptions::default())
        .expect("aucune valeur ne doit rester");
    let saved = t.elapsed();
    assert!(out.report.replacements >= 5 * ROWS);
    // Le nom et le prénom d'une ligne reprennent le numéro de son nom complet.
    let indices = |kind: EntityKind| -> BTreeSet<u32> {
        session
            .entities
            .iter()
            .filter(|e| e.tag.kind == kind)
            .map(|e| e.tag.index)
            .collect()
    };
    let persons = indices(EntityKind::Personne);
    assert!(persons.len() >= ROWS);
    assert_eq!(indices(EntityKind::Nom), persons);
    assert_eq!(indices(EntityKind::Prenom), persons);

    let total = started.elapsed();
    println!(
        "{ROWS} lignes : analyse {analyzed:?}, évaluation {assessed:?}, enregistrement {saved:?}"
    );
    assert!(total < MAX_DURATION, "{ROWS} lignes : {total:?}");
}
