//! Instantanés PNG de la galerie, de l'accueil et de chaque étape du dossier de
//! travail, alimentés par une vraie analyse des fichiers de `exemples/`, à deux
//! tailles de fenêtre (plus une page haute pour voir le contenu sous la ligne
//! de flottaison), et en thème sombre à 1280 × 800. Images comparées sous
//! Windows, édition complète (`COMPARE_IMAGES`). Puis les interactions : parcours
//! complet au clavier, palette de commandes, annuler et rétablir, alignement,
//! noms des boutons, vocabulaire.
//! Mise à jour : `UPDATE_SNAPSHOTS=force cargo test -p anonymiseur --test snapshots`.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use anon_core::{EntityKind, Goal, PixelRect, Session};
use anon_engine::{Engine, NoProgress};
use anonymiseur::moteur::IaStatus;
use anonymiseur::ui::app::COPY_FAILED;
use anonymiseur::ui::clipboard::MemoryClipboard;
use anonymiseur::ui::gallery::{self, GalleryState};
use anonymiseur::ui::hotkeys::{self, ScriptedHotkeys};
use anonymiseur::ui::platform::{NullPlatform, file_entry};
use anonymiseur::ui::screens::express as express_screen;
use anonymiseur::ui::service::{
    Outcome, anonymize_batch, assess_folder, file_name, fix_all_folder, read_documents,
};
use anonymiseur::ui::state::anonymize::{AnonymizeState, Busy, StateFilter};
use anonymiseur::ui::state::bilan::{self, DetailPart};
use anonymiseur::ui::state::deanonymize::MapStatus;
use anonymiseur::ui::state::express::{
    self, Action, ExpressReview, KnownDecisions, MaskRequest, Notice,
};
use anonymiseur::ui::state::review::{Occurrence, VerifyMode};
use anonymiseur::ui::state::toasts::ToastKind;
use anonymiseur::ui::state::workspace::{BILAN_ANYWAY, Screen, Step, review_remaining_label};
use anonymiseur::ui::theme::ThemeChoice;
use anonymiseur::ui::widgets::field::{Mark, RESERVED_HINT, mark_style};
use anonymiseur::ui::widgets::toast;
use anonymiseur::ui::{AnonApp, theme};
use egui_kittest::kittest::{NodeT, Queryable};
use egui_kittest::{Harness, SnapshotResults};
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, OnceLock, PoisonError};

/// Rendus simultanés au plus dans ce binaire. `cargo test` lance les tests sur
/// autant de fils que de cœurs ; au-delà de deux rendus wgpu à la fois, le
/// processus plante sous Windows (STATUS_ACCESS_VIOLATION). Chaque test qui crée
/// un `Harness` prend une place pour toute sa durée : le binaire passe sans
/// `--test-threads`.
const MAX_RENDUS: usize = 2;

/// Places de rendu occupées, et l'avis d'une place libérée.
static RENDUS: (Mutex<usize>, Condvar) = (Mutex::new(0), Condvar::new());

/// Place de rendu, rendue à la fin du test (même en cas d'échec).
struct Rendu;

/// Attend une place de rendu libre.
fn rendu() -> Rendu {
    let (occupees, liberee) = &RENDUS;
    let mut n = occupees.lock().unwrap_or_else(PoisonError::into_inner);
    while *n >= MAX_RENDUS {
        n = liberee.wait(n).unwrap_or_else(PoisonError::into_inner);
    }
    *n += 1;
    Rendu
}

impl Drop for Rendu {
    fn drop(&mut self) {
        let (occupees, liberee) = &RENDUS;
        let mut n = occupees.lock().unwrap_or_else(PoisonError::into_inner);
        *n = n.saturating_sub(1);
        liberee.notify_one();
    }
}

/// Deux tailles de fenêtre, plus une page haute pour voir tout le contenu, et
/// le thème sombre.
const SIZES: [(f32, f32, &str, ThemeChoice); 4] = [
    (1280.0, 800.0, "1280x800", ThemeChoice::Light),
    (900.0, 650.0, "900x650", ThemeChoice::Light),
    (1280.0, 1600.0, "pleine_page", ThemeChoice::Light),
    (1280.0, 800.0, "sombre_1280x800", ThemeChoice::Dark),
];
const PASSWORD: &str = "Cheval-Agrafe-Batterie-47";

/// Les images de référence sont produites sous Windows avec l'édition complète. Ailleurs,
/// chaque écran est quand même rendu, sans comparaison d'image : l'édition Lite affiche un
/// autre pied de page et d'autres détections, et le rendu d'un autre système diffère de
/// quelques pixels.
const COMPARE_IMAGES: bool = cfg!(all(windows, feature = "ia"));

/// Compare l'écran déjà rendu à son image de référence, là où elle s'applique.
fn shot<S>(harness: &mut Harness<'_, S>, name: impl Into<String>) {
    if COMPARE_IMAGES {
        harness.snapshot(name);
    }
}

fn engine() -> (Arc<Engine>, IaStatus) {
    static ENGINE: OnceLock<(Arc<Engine>, IaStatus)> = OnceLock::new();
    ENGINE
        .get_or_init(|| {
            let m = anonymiseur::moteur::build();
            (Arc::new(m.engine), m.ia)
        })
        .clone()
}

fn exemple(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../exemples")
        .join(name)
}

/// Fichiers analysés pour la maquette : bureautique, tableur, texte, PDF scanné.
const FICHIERS: [&str; 4] = [
    "contrat-prestation.docx",
    "fichier-clients.xlsx",
    "notes.txt",
    "courrier-scanne.pdf",
];

/// Images que `Harness::run` peut dessiner avant de juger l'écran stable
/// (4 par défaut). Les images de l'interface sont décodées en arrière-plan
/// (`egui_extras`) : sur un exécuteur lent (macOS de la CI), il faut parfois
/// 6 images. Une boucle de rafraîchissement sans fin dépasserait toujours ce
/// plafond et ferait encore échouer le test.
const MAX_STEPS: u64 = 16;

fn app(width: f32, height: f32, setup: impl FnOnce(&mut AnonApp)) -> Harness<'static, AnonApp> {
    app_with(width, height, NullPlatform::default(), setup)
}

fn app_with(
    width: f32,
    height: f32,
    platform: NullPlatform,
    setup: impl FnOnce(&mut AnonApp),
) -> Harness<'static, AnonApp> {
    let (engine, ia) = engine();
    Harness::builder()
        .with_size([width, height])
        .with_pixels_per_point(1.0)
        .with_max_steps(MAX_STEPS)
        .build_eframe(move |cc| {
            let mut app = AnonApp::with_engine(&cc.egui_ctx, Box::new(platform), engine, ia);
            setup(&mut app);
            app
        })
}

/// Dossier affiché dans les instantanés. Les fichiers sont réellement écrits dans
/// un dossier temporaire, mais on n'en montre pas le chemin : il dépend de la
/// machine et contient le nom de l'utilisateur.
const SHOWN_DIR: &str = "C:/Documents/Formation";
/// Dossier des clés affiché dans les instantanés.
const SHOWN_KEYS: &str = "C:/Documents/Anonymiseur/Clés";
/// Nom de clé fixe des instantanés (l'heure changerait l'image).
const KEY_NAME: &str = "dossier-16-11-2026-14h05.anonmap";
/// Jour fixe des instantanés, et fin de conservation de leur clé (12 mois).
const TODAY: &str = "2026-11-16";
const KEEP_UNTIL: &str = "2027-11-16";
/// Phrase de passe fixe des instantanés (elle est tirée au hasard sinon).
const PHRASE: &str = "lagune-cerf-volant-banian-roulotte-coquillage-47";

fn neutralize_paths(app: &mut AnonApp) {
    let shown = PathBuf::from(SHOWN_DIR);
    let renamed = |p: &PathBuf| shown.join(p.file_name().unwrap_or_default());
    if app.anonymize.out_dir.is_some() {
        app.anonymize.out_dir = Some(shown.clone());
    }
    if app.anonymize.key_dir.is_some() {
        app.anonymize.key_dir = Some(PathBuf::from(SHOWN_KEYS));
    }
    if app.anonymize.key_name.is_some() {
        app.anonymize.key_name = Some(KEY_NAME.into());
    }
    if let Some(report) = app.anonymize.report.as_mut() {
        report.out_dir = shown.clone();
        if let Some(map) = report.map_path.as_mut() {
            *map = PathBuf::from(SHOWN_KEYS).join(map.file_name().unwrap_or_default());
        }
        for f in &mut report.files {
            if let Outcome::Written { path, .. } = &mut f.outcome {
                *path = renamed(path);
            }
        }
    }
    if app.deanonymize.out_dir.is_some() {
        app.deanonymize.out_dir = Some(shown.clone());
    }
    // Dates : celles d'un jour fixe (l'image ne change pas avec le calendrier).
    // Seule la date posée à l'envoi, aujourd'hui plus 12 mois, est remplacée.
    app.fixed_today = Some(TODAY.into());
    let sent = anon_vault::retention::add_months(&anon_vault::retention::today(), 12);
    if let Some(report) = app.anonymize.report.as_mut()
        && report.keep_until == sent
    {
        report.keep_until = Some(KEEP_UNTIL.into());
    }
    if let MapStatus::Unlocked { session, .. } = &mut app.deanonymize.map
        && session.keep_until == sent
    {
        session.keep_until = Some(KEEP_UNTIL.into());
    }
}

fn snap(name: &str, setup: impl Fn(&mut AnonApp)) {
    let mut results = SnapshotResults::new();
    for (w, h, label, theme) in SIZES {
        let mut harness = app(w, h, |a| {
            a.prefs.theme = theme;
            setup(a);
            neutralize_paths(a);
        });
        harness.run();
        shot(&mut harness, format!("{name}_{label}"));
        results.extend_harness(&mut harness);
    }
    results.unwrap();
}

/// Dossier du bilan : un tableau de patients (groupes isolables, corrigés par
/// « Tout corriger ») et un texte.
const BILAN: [&str; 2] = ["patients.xlsx", "notes.txt"];

/// Évalue le dossier tout de suite (comme l'application à l'image suivante).
fn assess_now(app: &mut AnonApp) {
    let engine = app.engine.clone().unwrap();
    let settings = app.assess_settings();
    if let Some(job) = app.anonymize.begin_assessment(settings) {
        let mut a = job.analysis;
        let r = assess_folder(&engine, &mut a, &job.masks, &job.settings);
        app.anonymize.assessment_done(job.revision, job.settings, r);
    }
}

/// « Tout corriger », comme le fil de travail.
fn fix_all(app: &mut AnonApp) {
    let engine = app.engine.clone().unwrap();
    let settings = app.assess_settings();
    let job = app.anonymize.begin_fix_all(settings).unwrap();
    let mut a = job.analysis;
    let (token, result) = fix_all_folder(&engine, &mut a, &job.masks, &job.settings);
    let session = app.session.clone();
    assert!(
        app.anonymize
            .fix_all_done(a, token, job.settings, result, &session)
    );
}

/// Étape Envoyer prête : phrase de passe fixe, dossier et nom de la clé.
fn ready_to_send(app: &mut AnonApp) {
    app.anonymize.protect.generated = Some(PHRASE.into());
    app.anonymize.protect.password = PHRASE.into();
    app.anonymize.key_dir = Some(PathBuf::from(SHOWN_KEYS));
    app.anonymize.key_name = Some(KEY_NAME.into());
}

/// Ajoute les fichiers au dossier et lance une vraie analyse (étape Vérifier).
fn analyze(app: &mut AnonApp) {
    analyze_these(app, &FICHIERS);
}

/// Comme [`analyze_these_in_default_view`], en vue document : ces tests ont été
/// écrits quand la vue document était celle de la première ouverture ; ils
/// gardent ce qu'ils montrent. La vue tableau par défaut a ses propres tests.
fn analyze_these(app: &mut AnonApp, names: &[&str]) {
    analyze_these_in_default_view(app, names);
    app.anonymize.review.mode = VerifyMode::Document;
}

/// Ajoute les fichiers `names` et les analyse, dans la vue de la première
/// ouverture (le tableau).
fn analyze_these_in_default_view(app: &mut AnonApp, names: &[&str]) {
    let engine = app.engine.clone().unwrap();
    let paths: Vec<PathBuf> = names.iter().map(|n| exemple(n)).collect();
    app.anonymize.add_files(
        paths.into_iter().map(file_entry),
        &engine.supported_extensions(),
    );
    let job = app.anonymize.begin_analysis().unwrap();
    let (inputs, rejected) = read_documents(&job);
    #[cfg_attr(feature = "ia", allow(unused_mut))]
    let mut analysis = engine.analyze(
        &inputs,
        &app.anonymize.analyze_options(),
        &app.session,
        &NoProgress,
    );
    // Édition Lite (sans IA de noms) : les postes (« gérant », « responsable
    // technique », « Gérante » de la carte de visite) étaient les seules valeurs
    // à décider des exemples. Laissés visibles par défaut, ils videraient la
    // file « À décider » que ces tests manipulent : on les y remet, comme avant
    // la règle des postes. La règle a ses propres tests (anon-engine, file).
    #[cfg(not(feature = "ia"))]
    for c in &mut analysis.candidates {
        if c.left_visible {
            c.left_visible = false;
            c.selected = c.confidence >= anon_engine::SELECT_MIN_CONFIDENCE;
        }
    }
    assert!(
        app.anonymize
            .analysis_done(inputs, rejected, analysis, &app.session)
    );
    app.workspace.enter(Step::Verify);
}

/// Dossier de sortie des instantanés (vidé à chaque passage).
fn out_dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("anonymiseur-instantanes-{tag}"));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// Parcours jusqu'à l'envoi : fichiers masqués et clé chiffrée écrits dans
/// `dir`, clé ouverte en mémoire pour l'étape Réponse.
fn anonymize_all(app: &mut AnonApp, dir: PathBuf) {
    anonymize_these(app, dir, &FICHIERS);
}

/// Comme [`anonymize_all`], pour les fichiers `names`.
fn anonymize_these(app: &mut AnonApp, dir: PathBuf, names: &[&str]) {
    analyze_these(app, names);
    app.anonymize.key_dir = Some(dir.join("Clés"));
    app.anonymize.key_name = Some(KEY_NAME.into());
    app.anonymize.out_dir = Some(dir);
    app.anonymize.protect.password = PASSWORD.into();
    app.anonymize.protect.confirm = PASSWORD.into();
    let job = app.anonymize.begin_anonymize().unwrap();
    let engine = app.engine.clone().unwrap();
    let report = anonymize_batch(
        &engine,
        &job.inputs,
        &job.analysis,
        &job.never,
        &job.masks,
        &mut app.session,
        &job.plan,
        None,
        &NoProgress,
    );
    let map = report.map_path.clone().unwrap();
    app.deanonymize
        .open_in_memory(file_name(&map), app.session.clone());
    app.deanonymize.key_path = Some(map);
    app.deanonymize.key_id = report.key_id.clone();
    app.anonymize
        .anonymize_done(report, job.inputs, job.analysis);
    app.workspace.enter(Step::Send);
}

fn gallery_in(choice: ThemeChoice, name: &str) {
    let mut harness = Harness::builder()
        .with_size([1280.0, 2700.0])
        .with_pixels_per_point(1.0)
        .with_max_steps(MAX_STEPS)
        .build_ui_state(
            move |ui, (ready, st): &mut (bool, GalleryState)| {
                // Polices et thème installés avant la première mise en page.
                if !*ready {
                    theme::install(ui.ctx(), choice);
                    *ready = true;
                    ui.ctx().request_repaint();
                    return;
                }
                theme::sync(ui);
                egui::Frame::new()
                    .fill(theme::palette().page)
                    .inner_margin(24)
                    .show(ui, |ui| gallery::show(ui, st));
            },
            (false, GalleryState::default()),
        );
    harness.run();
    shot(&mut harness, name);
}

#[test]
fn gallery() {
    let _rendu = rendu();
    gallery_in(ThemeChoice::Light, "galerie");
}

#[test]
fn gallery_dark() {
    let _rendu = rendu();
    gallery_in(ThemeChoice::Dark, "galerie_sombre");
}

// --- Écrans -----------------------------------------------------------------

#[test]
fn home() {
    let _rendu = rendu();
    snap("accueil_0", |_| {});
}

#[test]
fn home_with_refused_files() {
    let _rendu = rendu();
    snap("accueil_1_fichiers_refuses", |app| {
        app.add_paths(vec![
            exemple("ancien-rapport.doc"),
            exemple("Budget formation.gsheet"),
        ]);
        app.toasts = Default::default();
    });
}

#[test]
fn verify_busy() {
    let _rendu = rendu();
    snap("dossier_0_analyse_en_cours", |app| {
        let supported = app.engine.as_ref().unwrap().supported_extensions();
        app.anonymize
            .add_files(FICHIERS.iter().map(|n| file_entry(exemple(n))), &supported);
        app.anonymize.busy = Some(Busy::Analyzing);
        app.workspace.enter(Step::Verify);
        // Deuxième fichier en cours : un terminé, deux en attente.
        app.progress().step(1, 4, "fichier-clients.xlsx");
    });
}

/// Longue analyse d'un classeur : avancement dans le fichier, durée restante
/// et bouton « Continuer sans l'IA de noms ».
#[test]
fn verify_busy_long_sheet() {
    let _rendu = rendu();
    snap("dossier_0b_analyse_longue", |app| {
        let supported = app.engine.as_ref().unwrap().supported_extensions();
        app.anonymize.add_files(
            std::iter::once(file_entry(exemple("fichier-clients.xlsx"))),
            &supported,
        );
        app.anonymize.busy = Some(Busy::Analyzing);
        app.workspace.enter(Step::Verify);
        let p = app.progress();
        p.step(0, 1, "fichier-clients.xlsx");
        anon_engine::Progress::within(&*p, 0.12);
        anon_engine::Progress::detection_estimate(
            &*p,
            Some(anon_engine::DetectionEstimate {
                remaining: std::time::Duration::from_secs(13 * 60 + 20),
                cells: true,
            }),
        );
    });
}

#[test]
fn verify() {
    let _rendu = rendu();
    snap("dossier_1_verifier", analyze);
}

#[test]
fn verify_table_state_filter() {
    let _rendu = rendu();
    // Seconde rangée de filtres : « À décider » actif, avec ses nombres.
    snap("dossier_1j_vue_tableau_etat", |app| {
        analyze(app);
        app.anonymize.review.mode = VerifyMode::Table;
        app.anonymize.set_state_filter(StateFilter::Pending);
    });
}

#[test]
fn vue_tableau_filtres_par_etat() {
    let _rendu = rendu();
    for (w, hh) in [(1280.0, 800.0), (800.0, 650.0)] {
        let mut h = app(w, hh, |app| {
            analyze_these(app, &["notes.txt"]);
            app.anonymize.review.mode = VerifyMode::Table;
        });
        h.run();
        let n = h.state().anonymize.state_counts();
        assert_eq!(n.masked + n.kept, n.all);
        assert!(n.pending > 0 && n.masked > 0, "{n:?}");
        // Les quatre puces, avec leur nombre, tiennent dans la fenêtre.
        for f in StateFilter::CHOICES {
            let label = format!("{} ({})", f.label(), n.of(f));
            let r = h.get_by_label(&label).rect();
            assert!(
                r.min.x >= 0.0 && r.max.x <= w,
                "{w} × {hh} : « {label} » sort de la fenêtre"
            );
        }
        h.get_by_label(&format!("À décider ({})", n.pending))
            .click();
        h.run();
        assert!(h.state().anonymize.state_filter.is_on(StateFilter::Pending));
        assert_eq!(h.state().anonymize.visible().len(), n.pending);
        // « Masquées » et « Visibles » comptent alors parmi les valeurs à décider.
        let n = h.state().anonymize.state_counts();
        assert_eq!(n.masked + n.kept, n.pending);
        // « Masquées » s'allume avec « À décider » : l'intersection.
        if n.masked > 0 {
            h.get_by_label(&format!("Masquées ({})", n.masked)).click();
            h.run();
            let st = &h.state().anonymize;
            assert!(st.state_filter.pending && st.state_filter.masked);
            assert_eq!(st.visible().len(), n.masked);
            h.get_by_label(&format!("Masquées ({})", n.masked)).click();
            h.run();
        }
        // Combinée à une famille : l'intersection ; les nombres ne bougent pas.
        let fam = h
            .state()
            .anonymize
            .visible()
            .first()
            .and_then(|id| h.state().anonymize.candidate(*id))
            .map(|c| c.kind.family());
        if let Some(fam) = fam {
            h.state_mut().anonymize.toggle_family(fam);
            h.run();
            let st = &h.state().anonymize;
            assert!(st.visible().len() <= n.pending && !st.visible().is_empty());
            assert_eq!(st.state_counts(), n);
        }
        // « Toutes » : plus de filtre d'état.
        h.get_by_label(&format!("Toutes ({})", n.all)).click();
        h.run();
        assert!(!h.state().anonymize.state_filter.any());
    }
}

#[test]
fn verify_table() {
    let _rendu = rendu();
    snap("dossier_1d_vue_tableau", |app| {
        analyze(app);
        app.anonymize.review.mode = VerifyMode::Table;
    });
}

#[test]
fn verify_default_table_next_pending() {
    let _rendu = rendu();
    // Première ouverture : le tableau ; « Suivante à décider » a mis une ligne
    // en avant, ses boutons « Confirmer » à droite.
    snap("dossier_1k_vue_tableau_par_defaut", |app| {
        analyze_these_in_default_view(app, &FICHIERS);
        app.anonymize.set_state_filter(StateFilter::Pending);
        app.anonymize.focus_next_pending();
    });
}

#[test]
fn verify_search_counter() {
    let _rendu = rendu();
    // Recherche dans le document : compteur « 2 sur N » et flèches.
    snap("dossier_1l_recherche_compteur", |app| {
        analyze_these(app, &["notes.txt"]);
        app.anonymize.sync_review(&app.session);
        app.anonymize.review.search = "le".into();
        app.anonymize.find_step(true);
        app.anonymize.find_step(true);
    });
}

#[test]
fn verify_selection() {
    let _rendu = rendu();
    snap("dossier_1e_selection", |app| {
        analyze_these(app, &["notes.txt"]);
        app.anonymize.review.queue_open = true;
        app.anonymize.sync_review(&app.session);
        app.anonymize.find_next("antenne", None);
    });
}

#[test]
fn verify_less_precise() {
    let _rendu = rendu();
    snap("dossier_1b_moins_precis", |app| {
        analyze_these(app, &["notes.txt"]);
        let session = app.session.clone();
        let st = &mut app.anonymize;
        for id in st.visible() {
            let general = st
                .candidate(id)
                .is_some_and(|c| matches!(c.kind, EntityKind::Age | EntityKind::Montant));
            if general {
                assert!(st.set_generalized(id, true, &session));
            }
        }
        st.always = vec![("Martinique".into(), EntityKind::Lieu)];
        // Les formes moins précises se lisent dans la liste « Masquées », dépliée.
        st.review.masked_open = true;
        st.review.queue_open = true;
    });
}

#[test]
fn verify_images() {
    let _rendu = rendu();
    snap("dossier_1c_images", |app| {
        analyze_these(app, &["carte-visite.png", "courrier-scanne.pdf"]);
        let info = app.anonymize.images()[0].clone();
        app.anonymize.add_mask(
            &info.file,
            &info.name,
            PixelRect {
                x: 50,
                y: 160,
                w: 500,
                h: 70,
            },
        );
    });
}

#[test]
fn bilan() {
    let _rendu = rendu();
    // Verdict non anonyme : un tableau dont des groupes de lignes restent isolables.
    snap("dossier_2_bilan", |app| {
        analyze_these(app, &BILAN);
        app.anonymize.bilan.guesses_open = true;
        app.workspace.enter(Step::Bilan);
    });
}

#[test]
fn bilan_detail() {
    let _rendu = rendu();
    // Points « À corriger » dépliés : lignes concernées et changements.
    snap("dossier_2d_bilan_detail", |app| {
        analyze_these(app, &BILAN);
        assess_now(app);
        let settings = app.assess_settings();
        let assessed = app.anonymize.assessment(&settings).cloned().unwrap();
        for v in bilan::subjects(&app.anonymize, &assessed) {
            app.anonymize
                .bilan
                .toggle_detail(&v.subject, DetailPart::Rows);
            app.anonymize
                .bilan
                .toggle_detail(&v.subject, DetailPart::Changes(0));
        }
        app.workspace.enter(Step::Bilan);
    });
}

#[test]
fn bilan_detail_se_deplie_et_se_replie() {
    let _rendu = rendu();
    let mut h = app(1280.0, 2400.0, |app| {
        analyze_these(app, &BILAN);
        app.workspace.enter(Step::Bilan);
    });
    h.run();
    let st = &h.state().anonymize;
    let assessed = st.bilan.latest.clone().unwrap();
    let views = bilan::subjects(st, &assessed);
    let with_rows = views.iter().find(|v| v.rows.is_some()).unwrap();
    let rows = with_rows.rows.as_ref().unwrap();
    let label = bilan::rows_toggle_label(rows.total);
    // Replié : le bouton est là, les valeurs ne sont pas à l'écran.
    h.get_by_label_contains(&label);
    assert!(h.query_by_label("Ligne").is_none());
    h.get_by_label_contains(&label).click();
    h.run();
    h.get_by_label("Ligne");
    for header in &rows.headers {
        h.get_by_label(header);
    }
    // Chaque ligne en cause : son numéro dans le fichier et ses vraies valeurs.
    for row in &rows.rows {
        assert!(h.get_all_by_label(&row.number.to_string()).count() >= 1);
        for cell in row.cells.iter().filter(|c| !c.is_empty()) {
            assert!(h.get_all_by_label(cell).count() >= 1);
        }
    }
    h.get_by_label(anonymiseur::ui::screens::bilan::ROWS_NOTE);
    // Replié de nouveau.
    h.get_by_label_contains(&label).click();
    h.run();
    assert!(h.query_by_label("Ligne").is_none());
}

#[test]
fn bilan_corrected() {
    let _rendu = rendu();
    // Après « Tout corriger » : aucune personne reconnaissable.
    snap("dossier_2b_bilan_corrige", |app| {
        analyze_these(app, &BILAN);
        fix_all(app);
        app.workspace.enter(Step::Bilan);
    });
}

#[test]
fn send() {
    let _rendu = rendu();
    // Phrase de passe proposée, dossier des clés, conservation, fiche.
    snap("dossier_3_envoyer", |app| {
        analyze(app);
        ready_to_send(app);
        app.workspace.enter(Step::Send);
    });
}

#[test]
fn send_without_key() {
    let _rendu = rendu();
    // « Anonymiser définitivement », évaluation non concluante : confirmation.
    snap("dossier_3d_envoyer_sans_cle", |app| {
        analyze_these(app, &BILAN);
        app.workspace.goal = Goal::Anonymize;
        app.anonymize.apply_goal(Goal::Anonymize);
        app.workspace.enter(Step::Send);
    });
}

#[test]
fn sent() {
    let _rendu = rendu();
    snap("dossier_3b_envoye", |app| {
        anonymize_all(app, out_dir("envoye"));
    });
}

/// Avertissement du moteur pour une image masquée qu'un format ne conserve pas
/// à l'identique (cas d'un PDF scanné) : on l'ajoute au rapport du PDF.
fn with_unrestorable_warning(app: &mut AnonApp, tag: &str) {
    // Un dossier par test : deux tests en parallèle dans le même dossier se
    // marcheraient dessus et les fichiers seraient numérotés « _2 ».
    anonymize_all(app, out_dir(tag));
    let report = app.anonymize.report.as_mut().unwrap();
    let pdf = report
        .files
        .iter_mut()
        .find(|f| f.name == "courrier-scanne.pdf")
        .unwrap();
    let Outcome::Written { warnings, .. } = &mut pdf.outcome else {
        panic!("PDF non livré");
    };
    warnings.push(anon_core::Warning::new(
        anon_core::WarningCode::ImageNotRestorable,
        "pdf",
        "1 image(s) masquée(s) ne pourront pas être remises à la restauration dans ce format : conservez le fichier d’origine.",
    ));
}

#[test]
fn sent_unrestorable() {
    let _rendu = rendu();
    snap("dossier_3c_image_non_restaurable", |app| {
        with_unrestorable_warning(app, "non-restaurables")
    });
}

#[test]
fn response_locked_key() {
    let _rendu = rendu();
    snap("dossier_4_reponse_cle", |app| {
        app.add_paths(vec![PathBuf::from("C:/Dossiers/table_anonymiseur.anonmap")]);
        app.deanonymize
            .unlock_done(Err(anon_vault::VaultError::WrongPassword.to_string()));
    });
}

#[test]
fn response() {
    let _rendu = rendu();
    snap("dossier_4b_reponse", |app| {
        anonymize_all(app, out_dir("reponse"));
        app.workspace.enter(Step::Response);
        let engine = app.engine.clone().unwrap();
        let d = &mut app.deanonymize;
        d.pasted = std::fs::read_to_string(exemple("reponse-ia-exemple.md")).unwrap();
        d.restore_text_marked(|t, s| engine.restore_text_marked(t, s))
            .unwrap();
    });
}

/// Une balise que l'IA a réécrite (forme nue, préfixe anglais, liste) est
/// restaurée avec réserve : un bandeau la compte, et le survol de la valeur
/// remise dit pourquoi la vérifier (plan 8.3).
#[test]
fn reponse_valeur_restauree_avec_reserve() {
    let _rendu = rendu();
    let mut h = app(1280.0, 800.0, |app| {
        anonymize_all(app, out_dir("reserve"));
        app.workspace.enter(Step::Response);
        let engine = app.engine.clone().unwrap();
        let d = &mut app.deanonymize;
        d.pasted = "PERSONNE_1".into();
        d.restore_text_marked(|t, s| engine.restore_text_marked(t, s))
            .unwrap();
    });
    h.run();
    let (text, report) = h.state().deanonymize.text_result.clone().unwrap();
    assert_eq!((report.restored, report.reserved), (1, 1));
    assert_ne!(text, "PERSONNE_1");
    assert!(h.state().deanonymize.restored_marks[0].reserved);
    h.get_by_label_contains("1 balise restaurée avec réserve : l’IA a modifié sa forme.");
    h.get_by_label(&text).hover();
    h.run_steps(10);
    h.get_by_label(RESERVED_HINT);
}

#[test]
fn response_expired_key() {
    let _rendu = rendu();
    // Durée de conservation dépassée : rappel en tête, destruction à confirmer.
    snap("dossier_4c_cle_expiree", |app| {
        anonymize_all(app, out_dir("cle-expiree"));
        app.workspace.enter(Step::Response);
        if let MapStatus::Unlocked { session, .. } = &mut app.deanonymize.map {
            session.keep_until = Some("2026-05-16".into());
        }
        app.deanonymize.destroy_confirm = true;
    });
}

#[test]
fn command_palette() {
    let _rendu = rendu();
    snap("palette", |app| {
        analyze_these(app, &["notes.txt"]);
        app.palette.open();
    });
}

#[test]
fn shortcuts_panel() {
    let _rendu = rendu();
    snap("raccourcis", |app| {
        app.show_shortcuts = true;
    });
}

#[derive(Debug)]
struct Dropped(PathBuf);

impl egui::DroppedFile for Dropped {
    fn path(&self) -> &std::path::Path {
        &self.0
    }
    fn bytes(&self) -> Result<Vec<u8>, String> {
        Ok(Vec::new())
    }
}

fn hover_files(harness: &mut Harness<'_, AnonApp>, paths: &[PathBuf]) {
    for p in paths {
        harness.input_mut().hovered_files.push(egui::HoveredFile {
            path: Some(p.clone()),
            ..Default::default()
        });
    }
}

#[test]
fn home_drop_overlay() {
    let _rendu = rendu();
    // Voile pendant le survol de fichiers, en clair et en sombre.
    let mut results = SnapshotResults::new();
    for (theme, label) in [
        (ThemeChoice::Light, "1280x800"),
        (ThemeChoice::Dark, "sombre_1280x800"),
    ] {
        let mut h = app(1280.0, 800.0, |app| app.prefs.theme = theme);
        h.run();
        hover_files(
            &mut h,
            &[
                exemple("brief.md"),
                exemple("export.csv"),
                exemple("notes_anonymise.txt"),
            ],
        );
        h.run_steps(3);
        shot(&mut h, format!("accueil_2_voile_de_depot_{label}"));
        results.extend_harness(&mut h);
    }
    results.unwrap();
}

// --- Parcours au clavier ------------------------------------------------------

use egui::accesskit::Role;
use egui::{Key, Modifiers};

/// Ctrl+Maj (Cmd+Maj sous macOS).
fn cmd_shift() -> Modifiers {
    Modifiers::COMMAND | Modifiers::SHIFT
}

/// Dossier des exemples comme sous Documents : `…/Anonymiseur/Exemples`.
fn examples_dir(tag: &str) -> PathBuf {
    out_dir(tag).join("Anonymiseur").join("Exemples")
}

/// Tabulation jusqu'au widget `label` (au plus `max` fois).
fn tab_to(h: &mut Harness<'_, AnonApp>, label: &str, max: usize) {
    for _ in 0..max {
        if h.get_by_label(label).accesskit_node().is_focused() {
            return;
        }
        h.key_press(Key::Tab);
        h.run();
    }
    assert!(
        h.get_by_label(label).accesskit_node().is_focused(),
        "« {label} » n'a pas reçu le focus"
    );
}

/// Tabulation jusqu'au champ d'identifiant `id` (au plus `max` fois).
fn tab_to_field(h: &mut Harness<'_, AnonApp>, id: egui::Id, max: usize) {
    for _ in 0..max {
        if h.ctx.memory(|m| m.focused()) == Some(id) {
            return;
        }
        h.key_press(Key::Tab);
        h.run();
    }
    assert_eq!(h.ctx.memory(|m| m.focused()), Some(id));
}

#[test]
fn parcours_complet_au_clavier() {
    let _rendu = rendu();
    let dir = examples_dir("clavier");
    let keys = out_dir("clavier-cles");
    let platform = NullPlatform {
        examples: Some(dir.clone()),
        keys: Some(keys.clone()),
        ..NullPlatform::default()
    };
    let mut h = app_with(1280.0, 800.0, platform, |_| {});
    h.run();
    assert_eq!(h.state().workspace.screen, Screen::Home);

    // Accueil : palette, « exemples », Entrée.
    h.key_press_modifiers(Modifiers::COMMAND, Key::K);
    h.run();
    assert!(h.state().palette.open);
    h.event(egui::Event::Text("exemples".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert!(!h.state().palette.open);
    assert_eq!(h.state().workspace.screen, Screen::Folder);
    assert_eq!(h.state().workspace.step, Step::Verify);
    assert_eq!(h.state().anonymize.files.len(), 24);
    let checked = h.state().anonymize.selected_count();
    assert!(checked > 10);

    // Vérifier : le tableau à la première ouverture ; le sélecteur « Document
    // | Tableau » se manie au clavier. Puis une décision au clavier, annulée
    // puis rétablie.
    assert_eq!(h.state().anonymize.review.mode, VerifyMode::Table);
    tab_to(&mut h, "Document", 60);
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(h.state().anonymize.review.mode, VerifyMode::Document);
    tab_to(&mut h, "Tableau", 4);
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(h.state().anonymize.review.mode, VerifyMode::Table);
    h.key_press_modifiers(Modifiers::COMMAND, Key::F);
    h.run();
    // Plan 7.4 : « Tout laisser visible » (ancien « Tout décocher ») demande
    // confirmation au-delà de cinq lignes ; « Annuler » a le focus.
    tab_to(&mut h, "Tout laisser visible", 8);
    h.key_press(Key::Enter);
    h.run();
    assert!(h.state().anonymize.keep_all_confirm.is_some());
    assert_eq!(h.state().anonymize.selected_count(), checked);
    h.key_press_modifiers(Modifiers::SHIFT, Key::Tab);
    h.run();
    assert!(
        h.get_by_label("Les laisser visibles")
            .accesskit_node()
            .is_focused()
    );
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(h.state().anonymize.selected_count(), 0);
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run();
    assert_eq!(h.state().anonymize.selected_count(), checked);
    h.key_press_modifiers(cmd_shift(), Key::Z);
    h.run();
    assert_eq!(h.state().anonymize.selected_count(), 0);
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run();
    assert_eq!(h.state().anonymize.selected_count(), checked);

    // Des valeurs restent à décider : Ctrl+Entrée mène à la première, dans
    // la vue choisie (ici le tableau, où sa ligne est mise en avant) ; « Voir
    // le bilan quand même » passe outre (lot 6).
    if h.state().anonymize.undecided_count() > 0 {
        h.key_press_modifiers(Modifiers::COMMAND, Key::Enter);
        h.run();
        let st = &h.state().anonymize;
        assert_eq!(h.state().workspace.step, Step::Verify);
        assert_eq!(st.review.mode, VerifyMode::Table);
        assert!(st.review.current.is_some_and(|id| st.is_undecided(id)));
        assert_eq!(st.focus_value, st.review.current);
        tab_to(&mut h, BILAN_ANYWAY, 80);
        h.key_press(Key::Enter);
    } else {
        h.key_press_modifiers(Modifiers::COMMAND, Key::Enter);
    }

    // Bilan : le verdict, puis « Tout corriger » depuis la palette, défait par
    // une seule annulation et rétabli.
    h.run();
    assert_eq!(h.state().workspace.step, Step::Bilan);
    let failing = |h: &Harness<'_, AnonApp>| {
        let st = h.state();
        let a = st.anonymize.assessment(&st.assess_settings()).unwrap();
        a.assessment.subjects.iter().filter(|s| !s.passes()).count()
    };
    let before = failing(&h);
    assert!(before > 0, "des points à corriger sur les exemples");
    h.get_by_label("Tout corriger");
    h.get_by_label("Continuer sans corriger");
    h.key_press_modifiers(Modifiers::COMMAND, Key::K);
    h.run();
    h.event(egui::Event::Text("tout corriger".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    let after = failing(&h);
    assert!(after < before, "{after} points restants sur {before}");
    assert_eq!(
        h.state().anonymize.history.next_undo(),
        Some(anonymiseur::ui::state::history::Action::FixAll)
    );
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run();
    assert_eq!(failing(&h), before, "une seule annulation");
    h.key_press_modifiers(cmd_shift(), Key::Z);
    h.run();
    assert_eq!(failing(&h), after);

    // Envoyer : une phrase de passe est proposée, la clé a son nom et son
    // dossier ; Ctrl+Entrée enregistre.
    h.key_press_modifiers(Modifiers::COMMAND, Key::Enter);
    h.run();
    assert_eq!(h.state().workspace.step, Step::Send);
    assert!(h.state().anonymize.protect.uses_generated());
    // « Retenir sur cet ordinateur » est choisi d'office : rien à noter.
    assert!(h.state().anonymize.protect.remember);
    h.get_by_label_contains("Retenir sur cet ordinateur. Recommandé");
    h.key_press_modifiers(Modifiers::COMMAND, Key::Enter);
    h.run();
    let report = h.state().anonymize.report.clone().unwrap();
    assert!(report.fatal.is_none());
    let map = report.map_path.clone().expect("clé écrite");
    assert_eq!(map.parent(), Some(keys.as_path()));
    assert!(file_name(&map).starts_with("dossier-"));
    assert!(report.delivered() >= 12);
    assert_eq!(h.state().session.goal, Goal::Mask);
    assert!(h.state().deanonymize.is_unlocked(), "clé gardée en mémoire");

    // Réponse : Ctrl+V, une fois les fichiers enregistrés, colle la réponse de
    // l'IA et la restaure, sans redemander le mot de passe.
    assert_eq!(h.state().workspace.step, Step::Send);
    let reponse = std::fs::read_to_string(exemple("reponse-ia-exemple.md")).unwrap();
    h.input_mut().events.push(egui::Event::Paste(reponse));
    h.run();
    assert_eq!(h.state().workspace.step, Step::Response);
    let (text, r) = h.state().deanonymize.text_result.clone().unwrap();
    assert!(r.restored > 0);
    assert!(!text.contains("[PERSONNE_1]"));
    assert_eq!(r.unknown, vec!["[PERSONNE_99]".to_owned()]);
    h.get_by_label_contains("1 balise ne figure pas dans la clé : [PERSONNE_99].");
    // Ctrl+Entrée à la dernière étape : copie la réponse restaurée.
    h.key_press_modifiers(Modifiers::COMMAND, Key::Enter);
    h.run();
    assert!(
        h.state()
            .toasts
            .texts()
            .contains(&"Réponse restaurée copiée")
    );
}

#[test]
fn palette_de_commandes() {
    let _rendu = rendu();
    let mut h = app(1280.0, 800.0, analyze);
    h.run();
    // Recherche sans accents ni majuscules, Entrée.
    h.key_press_modifiers(Modifiers::COMMAND, Key::K);
    h.run();
    h.event(egui::Event::Text("THEME SOMBRE".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(h.state().prefs.theme, ThemeChoice::Dark);
    assert!(!h.state().palette.open);
    // Flèches : « étape » liste les quatre étapes ; ↓ choisit Bilan.
    h.key_press_modifiers(Modifiers::COMMAND, Key::K);
    h.run();
    h.event(egui::Event::Text("etape".into()));
    h.run();
    h.key_press(Key::ArrowDown);
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(h.state().workspace.step, Step::Bilan);
    // Action impossible : la raison, et la palette reste ouverte.
    h.key_press_modifiers(Modifiers::COMMAND, Key::K);
    h.run();
    h.event(egui::Event::Text("aller reponse".into()));
    h.run();
    h.get_by_label_contains("Enregistrez d’abord les documents");
    h.key_press(Key::Enter);
    h.run();
    assert!(h.state().palette.open);
    assert_eq!(h.state().workspace.step, Step::Bilan);
    assert!(
        h.state()
            .toasts
            .texts()
            .iter()
            .any(|t| t.starts_with("Enregistrez d’abord"))
    );
    // Échap ferme.
    h.key_press(Key::Escape);
    h.run();
    assert!(!h.state().palette.open);
    // Chaque ligne affiche son raccourci.
    let entries = h.state().palette_entries();
    let undo = entries
        .iter()
        .find(|e| e.label == "Annuler la dernière décision")
        .unwrap();
    assert_eq!(
        undo.shortcut,
        Some(anonymiseur::ui::shortcuts::UNDO.label())
    );
}

#[test]
fn texte_colle_devient_un_document() {
    let _rendu = rendu();
    let mut h = app(1280.0, 800.0, |_| {});
    h.run();
    h.input_mut().events.push(egui::Event::Paste(
        "Merci d'écrire à helene.kaloi@example.com avant lundi.".into(),
    ));
    h.run();
    let st = &h.state().anonymize;
    assert_eq!(st.pasted.len(), 1);
    assert!(st.analysis.is_some());
    assert!(
        st.analysis
            .as_ref()
            .unwrap()
            .candidates
            .iter()
            .any(|c| c.selected && c.value == "helene.kaloi@example.com")
    );
    assert_eq!(h.state().workspace.step, Step::Verify);
    close_dossier(&mut h);
    assert_eq!(h.state().workspace.screen, Screen::Home);
    assert_eq!(h.state().anonymize.documents(), 0);
    assert!(h.state().session.entities.is_empty());
}

/// Nom de la puce du dossier dans l'en-tête, avec les valeurs par défaut.
const CHIP: &str = "Objectif et destinataire : Masquer pour l’IA · Assistant IA grand public";

/// Ouvre le panneau de la puce du dossier.
fn open_chip(h: &mut Harness<'_, AnonApp>) {
    h.get_by_label(CHIP).click();
    h.run();
}

/// Demande la fermeture du dossier comme l'utilisateur : la puce de
/// l'en-tête, puis « Fermer le dossier » de son panneau.
fn ask_close(h: &mut Harness<'_, AnonApp>) {
    open_chip(h);
    h.get_by_label("Fermer le dossier").click();
    h.run();
}

/// Ferme le dossier comme l'utilisateur : la puce, « Fermer le dossier », puis
/// la confirmation.
fn close_dossier(h: &mut Harness<'_, AnonApp>) {
    ask_close(h);
    h.get_by_label("Confirmer la fermeture du dossier").click();
    h.run();
}

/// Dossier ouvert, avec une valeur décidée : de quoi voir ce que « Fermer le
/// dossier » efface.
fn dossier_with_decision(app: &mut AnonApp) {
    analyze_these(app, &["notes.txt"]);
    let id = app.anonymize.visible()[0];
    let session = app.session.clone();
    assert!(app.anonymize.decide(id, true, &session));
}

#[test]
fn fermer_le_dossier_demande_confirmation() {
    let _rendu = rendu();
    let mut h = app(1280.0, 800.0, dossier_with_decision);
    h.run();
    let docs = h.state().anonymize.documents();
    let decided = h.state().anonymize.decided.len();
    assert!(docs > 0 && decided > 0);
    // Le bouton n'est plus dans la barre d'état mais dans le panneau de la puce
    // du dossier, et son seul clic ne vide rien : il demande confirmation.
    assert!(h.query_by_label("Nouvelle session").is_none());
    assert!(
        h.query_by_label("Fermer le dossier").is_none(),
        "dans le panneau, fermé"
    );
    ask_close(&mut h);
    assert!(h.state().close_confirm);
    assert_eq!(h.state().anonymize.documents(), docs);
    assert_eq!(h.state().anonymize.decided.len(), decided);
    assert_eq!(h.state().workspace.screen, Screen::Folder);
    h.get_by_label("Fermer le dossier ?");
    h.get_by_label(anonymiseur::ui::app::CLOSE_CONFIRM_TEXT);
    // Annuler : rien n'est oublié.
    h.get_by_label("Annuler la fermeture du dossier").click();
    h.run();
    assert!(!h.state().close_confirm);
    assert_eq!(h.state().anonymize.documents(), docs);
    // Échap annule aussi, sans quitter l'étape.
    ask_close(&mut h);
    assert!(h.state().close_confirm);
    h.key_press(Key::Escape);
    h.run();
    assert!(!h.state().close_confirm);
    assert_eq!(h.state().anonymize.documents(), docs);
    assert_eq!(h.state().workspace.screen, Screen::Folder);
    assert_eq!(h.state().workspace.step, Step::Verify);
    // Confirmer : tout est oublié, retour à l'accueil, notification.
    close_dossier(&mut h);
    assert!(!h.state().close_confirm);
    assert_eq!(h.state().workspace.screen, Screen::Home);
    assert_eq!(h.state().anonymize.documents(), 0);
    assert!(h.state().anonymize.decided.is_empty());
    assert!(h.state().toasts.texts().contains(&"Dossier fermé."));
}

#[test]
fn fermer_le_dossier_par_la_palette_demande_aussi_confirmation() {
    let _rendu = rendu();
    let mut h = app(1280.0, 800.0, dossier_with_decision);
    h.run();
    let docs = h.state().anonymize.documents();
    h.key_press_modifiers(Modifiers::COMMAND, Key::K);
    h.run();
    h.event(egui::Event::Text("fermer le dossier".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert!(h.state().close_confirm, "même confirmation que le bouton");
    assert_eq!(h.state().anonymize.documents(), docs);
    h.get_by_label("Confirmer la fermeture du dossier").click();
    h.run();
    assert_eq!(h.state().workspace.screen, Screen::Home);
    assert_eq!(h.state().anonymize.documents(), 0);
    // Sans dossier ouvert, le bouton n'existe pas (accueil).
    assert!(h.query_by_label("Fermer le dossier").is_none());
}

#[test]
fn objectif_anonymiser_definitivement_sans_cle() {
    let _rendu = rendu();
    let dir = out_dir("sans-cle");
    let mut h = app(1280.0, 1600.0, |app| {
        analyze_these(app, &["notes.txt"]);
        app.anonymize.out_dir = Some(dir.clone());
        app.workspace.home();
    });
    h.run();
    // Choix sur l'accueil, puis retour au dossier.
    h.get_by_label_contains("Anonymiser définitivement.")
        .click();
    h.run();
    assert_eq!(h.state().workspace.goal, Goal::Anonymize);
    h.get_by_label_contains("Reprendre le dossier").click();
    h.run();
    h.state_mut().workspace.enter(Step::Send);
    h.run();
    // Aucun mot de passe demandé. Sans conclusion d'anonymat, l'envoi se
    // confirme d'abord (lot 8) ; les fichiers prennent alors `_masque_sans_cle`.
    h.get_by_label("Aucune clé de restauration");
    let anonymous = {
        let st = h.state();
        let a = st.anonymize.assessment(&st.assess_settings()).unwrap();
        a.assessment.is_anonymous()
    };
    if !anonymous {
        let go = h.get_by_label("Masquer et enregistrer");
        assert!(go.accesskit_node().is_disabled(), "confirmation exigée");
        h.get_by_label("Confirmer l’envoi sans correction : fichiers masqués, sans clé")
            .click();
        h.run();
    }
    h.get_by_label("Masquer et enregistrer").click();
    h.run();
    let report = h.state().anonymize.report.clone().unwrap();
    assert_eq!(report.delivered(), 1);
    assert!(report.map_path.is_none(), "aucune clé écrite");
    let Outcome::Written { path, .. } = &report.files[0].outcome else {
        panic!("{:?}", report.files[0].outcome);
    };
    let expected = if anonymous {
        "notes_anonyme.txt"
    } else {
        "notes_masque_sans_cle.txt"
    };
    assert_eq!(file_name(path), expected);
    assert_eq!(h.state().session.goal, Goal::Anonymize);
    assert!(h.state().session.irreversible);
    assert!(!std::fs::read_dir(dir.join("")).unwrap().any(|e| {
        e.unwrap()
            .path()
            .extension()
            .is_some_and(|x| x == "anonmap")
    }));
    // L'étape Réponse dit pourquoi elle est inaccessible (palette de commandes :
    // les étapes n'ont plus de raccourci).
    assert!(!h.state().deanonymize.has_key());
    h.key_press_modifiers(Modifiers::COMMAND, Key::K);
    h.run();
    h.event(egui::Event::Text("aller reponse".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(h.state().workspace.step, Step::Send);
    assert!(
        h.state()
            .toasts
            .texts()
            .iter()
            .any(|t| t.starts_with("Aucune clé"))
    );
}

#[test]
fn cle_ouverte_depuis_l_accueil_mene_a_la_reponse() {
    let _rendu = rendu();
    let mut h = app(1280.0, 800.0, |_| {});
    h.run();
    h.input_mut()
        .dropped_files
        .push(Arc::new(Dropped(PathBuf::from(
            "C:/d/table_anonymiseur.anonmap",
        ))));
    h.run();
    assert_eq!(h.state().workspace.screen, Screen::Folder);
    assert_eq!(h.state().workspace.step, Step::Response);
    assert!(matches!(
        h.state().deanonymize.map,
        MapStatus::Locked { .. }
    ));
    // Le mot de passe a le focus.
    assert_eq!(
        h.ctx.memory(|m| m.focused()),
        Some(anonymiseur::ui::widgets::field::field_id(
            anonymiseur::ui::screens::response::PASSWORD_FIELD
        ))
    );
    h.get_by_label("Ouvrir la clé");
}

// --- Interactions (sans image) ---------------------------------------------

#[test]
fn dropped_files_are_analyzed_or_refused() {
    let _rendu = rendu();
    let mut h = app(1280.0, 800.0, |_| {});
    h.run();
    for p in [
        exemple("notes.txt"),
        exemple("vieux.xls"),
        exemple("notes_anonymise.txt"),
        exemple("table_anonymiseur.anonmap"),
    ] {
        h.input_mut().dropped_files.push(Arc::new(Dropped(p)));
    }
    h.run();
    assert_eq!(h.state().anonymize.files.len(), 1);
    assert_eq!(h.state().anonymize.rejected.len(), 1);
    assert!(h.state().anonymize.analysis.is_some(), "analyse lancée");
    assert_eq!(h.state().workspace.step, Step::Verify);
    // Une seule notification, qui dit tout ; la clé est retenue pour la réponse.
    let toasts = h.state().toasts.texts();
    assert_eq!(toasts.len(), 1, "{toasts:?}");
    let t = toasts[0];
    assert!(t.starts_with("1 fichier ajouté au dossier"), "{t}");
    assert!(t.contains("1 fichier déjà masqué ignoré"), "{t}");
    assert!(t.contains("1 fichier refusé"), "{t}");
    assert!(h.state().deanonymize.has_key());
}

#[test]
fn retour_a_l_accueil_et_reprise_du_dossier() {
    let _rendu = rendu();
    let mut h = app(1280.0, 1600.0, |app| analyze_these(app, &["notes.txt"]));
    h.run();
    h.get_by_label("Accueil").click();
    h.run();
    assert_eq!(h.state().workspace.screen, Screen::Home);
    h.get_by_label("Reprendre le dossier (1 document)").click();
    h.run();
    assert_eq!(h.state().workspace.screen, Screen::Folder);
    assert_eq!(h.state().workspace.step, Step::Verify);
}

/// Onglet d'étape de l'en-tête.
/// Tranche toutes les valeurs à décider (masquées), comme l'utilisateur.
fn decide_all(h: &mut Harness<'_, AnonApp>) {
    let session = h.state().session.clone();
    let ids: Vec<usize> = h
        .state()
        .anonymize
        .analysis
        .as_ref()
        .unwrap()
        .candidates
        .iter()
        .filter(|c| h.state().anonymize.is_undecided(c.id))
        .map(|c| c.id)
        .collect();
    for id in ids {
        h.state_mut().anonymize.decide(id, true, &session);
    }
    h.run();
    assert_eq!(h.state().anonymize.undecided_count(), 0);
}

/// Bouton principal de Vérifier tant que des valeurs restent à décider.
fn review_label(h: &Harness<'_, AnonApp>) -> String {
    review_remaining_label(h.state().anonymize.undecided_count())
}

fn step_tab<'h>(h: &'h Harness<'_, AnonApp>, label: &'h str) -> egui_kittest::Node<'h> {
    h.get_all_by_label(label)
        .find(|n| n.accesskit_node().role() == Role::Tab)
        .unwrap()
}

#[test]
fn etapes_par_clic_et_clavier() {
    let _rendu = rendu();
    let mut h = app(1280.0, 800.0, |app| analyze_these(app, &["notes.txt"]));
    h.run();
    // Les étapes se cliquent dans l'en-tête ; Ctrl+1 à Ctrl+4 n'existent plus.
    step_tab(&h, "Bilan").click();
    h.run();
    assert_eq!(h.state().workspace.step, Step::Bilan);
    for n in [Key::Num1, Key::Num2, Key::Num3, Key::Num4] {
        h.key_press_modifiers(Modifiers::COMMAND, n);
        h.run();
        assert_eq!(h.state().workspace.step, Step::Bilan, "{n:?}");
    }
    step_tab(&h, "Envoyer").click();
    h.run();
    assert_eq!(h.state().workspace.step, Step::Send);
    step_tab(&h, "Vérifier").click();
    h.run();
    assert_eq!(h.state().workspace.step, Step::Verify);
    // Ctrl+Entrée : l'action principale. Des valeurs restent à décider : la
    // première ; une fois toutes décidées, l'étape suivante.
    assert!(h.state().anonymize.undecided_count() > 0);
    h.key_press_modifiers(Modifiers::COMMAND, Key::Enter);
    h.run();
    assert_eq!(h.state().workspace.step, Step::Verify);
    assert!(h.state().anonymize.review.current.is_some());
    decide_all(&mut h);
    h.key_press_modifiers(Modifiers::COMMAND, Key::Enter);
    h.run();
    assert_eq!(h.state().workspace.step, Step::Bilan);
    // Réponse : inaccessible avant l'envoi, l'onglet est désactivé.
    assert!(step_tab(&h, "Réponse").accesskit_node().is_disabled());
    step_tab(&h, "Réponse").click();
    h.run();
    assert_eq!(h.state().workspace.step, Step::Bilan);
    // Échap : étape précédente, puis accueil.
    h.key_press(Key::Escape);
    h.run();
    assert_eq!(h.state().workspace.step, Step::Verify);
    h.key_press(Key::Escape);
    h.run();
    assert_eq!(h.state().workspace.screen, Screen::Home);
}

#[test]
fn annuler_retablir_une_zone_tracee() {
    let _rendu = rendu();
    let mut h = app(1280.0, 2400.0, |app| {
        analyze_these(app, &["carte-visite.png"]);
    });
    h.run();
    let canvas = h
        .get_by_label("Aperçu de carte-visite.png : tracez un rectangle pour masquer une zone")
        .rect();
    let a = canvas.min + egui::vec2(20.0, 20.0);
    let b = canvas.min + egui::vec2(120.0, 60.0);
    h.hover_at(a);
    h.run();
    h.drag_at(a);
    h.run();
    h.hover_at(b);
    h.run();
    h.drop_at(b);
    h.run();
    let masks = h.state().anonymize.masks.masks.clone();
    assert_eq!(masks.len(), 1, "{masks:?}");
    let r = masks[0].mask.rect;
    assert!(r.w > 0 && r.h > 0 && r.w > r.h, "{r:?}");
    // Annuler (bouton de la barre du dossier), rétablir (clavier).
    h.get_by_label("Annuler").click();
    h.run();
    assert!(h.state().anonymize.masks.is_empty());
    assert_eq!(h.state().toasts.texts(), ["Annulé : zone ajoutée."]);
    h.key_press_modifiers(cmd_shift(), Key::Z);
    h.run();
    assert_eq!(h.state().anonymize.masks.len(), 1);
    // Plan 7.9 : « Zone ajoutée 1 » au lieu des pixels.
    h.get_by_label("Retirer la zone ajoutée 1").click();
    h.run();
    assert!(h.state().anonymize.masks.is_empty());
}

#[test]
fn rapport_signale_les_images_non_restaurables() {
    let _rendu = rendu();
    let mut h = app(1280.0, 2400.0, |app| {
        with_unrestorable_warning(app, "non-restaurables-rapport");
        neutralize_paths(app);
    });
    h.run();
    // Plan 7.7 : le fichier est nommé, sa ligne porte la pastille.
    h.get_by_label_contains(
        "Les images masquées de courrier-scanne.pdf ne pourront pas être restaurées : gardez \
l’original. Le fichier masqué, lui, est protégé.",
    );
    h.get_by_label("NON RESTAURABLE");
}

#[test]
fn bouton_exemples_sans_documents_demande_un_dossier() {
    let _rendu = rendu();
    // Dossier Documents introuvable : repli sur le dialogue, annulé ici.
    let mut h = app(1280.0, 800.0, |_| {});
    h.run();
    h.get_by_label("Essayer avec des exemples").click();
    h.run();
    assert!(h.state().anonymize.files.is_empty());
    assert_eq!(h.state().workspace.screen, Screen::Home);
}

#[test]
fn bouton_exemples_reutilise_le_meme_dossier() {
    let _rendu = rendu();
    let dir = examples_dir("exemples-un-clic");
    let platform = NullPlatform {
        examples: Some(dir.clone()),
        ..NullPlatform::default()
    };
    let mut h = app_with(1280.0, 800.0, platform, |_| {});
    h.run();
    h.get_by_label("Essayer avec des exemples").click();
    h.run();
    let files = h.state().anonymize.files.clone();
    assert_eq!(files.len(), 24, "documents d'exemple seulement");
    assert!(files.iter().all(|f| f.path.starts_with(&dir)));
    assert!(
        files
            .iter()
            .all(|f| f.name != "LISEZMOI.md" && f.name != "reponse-ia-exemple.md")
    );
    assert_eq!(
        h.state().anonymize.out_dir,
        Some(dir.join("Anonymisés")),
        "sorties dans un sous-dossier"
    );
    assert_eq!(h.state().workspace.step, Step::Verify);
    // Un fichier produit par l'outil dans le dossier, un exemple modifié : au
    // second clic, rien n'est recopié ni ajouté deux fois, rien n'est écrasé.
    std::fs::write(dir.join("notes_anonymise.txt"), "sortie").unwrap();
    std::fs::write(dir.join("notes.txt"), "modifié").unwrap();
    h.get_by_label("Accueil").click();
    h.run();
    h.get_by_label("Essayer avec des exemples").click();
    h.run();
    assert_eq!(h.state().anonymize.files.len(), 24);
    assert_eq!(
        std::fs::read_to_string(dir.join("notes.txt")).unwrap(),
        "modifié"
    );
    assert!(!dir.with_file_name("Exemples_2").exists());
}

/// Libellé d'un raccourci tel que l'application l'affiche : « Ctrl+ » devient
/// « Cmd+ » sous macOS.
fn platform_label(label: &str) -> String {
    if cfg!(target_os = "macos") {
        label.replace("Ctrl+", "Cmd+")
    } else {
        label.to_owned()
    }
}

/// Rectangles des nœuds d'accessibilité nommés `labels`.
fn rects(harness: &Harness<'_, AnonApp>, labels: &[&str]) -> Vec<(String, egui::Rect)> {
    labels
        .iter()
        .map(|l| ((*l).to_owned(), harness.get_by_label(l).rect()))
        .collect()
}

/// Les contrôles d'une même ligne ont la même hauteur et le même centre
/// vertical, au pixel près.
fn assert_aligned(screen: &str, row: &[(String, egui::Rect)]) {
    let Some((first, r0)) = row.first() else {
        return;
    };
    for (name, r) in row {
        assert!(
            (r.height() - r0.height()).abs() <= 1.0,
            "{screen} : « {name} » mesure {} px de haut, « {first} » {} px",
            r.height(),
            r0.height()
        );
        assert_centered(screen, name, *r, first, *r0);
    }
}

fn assert_centered(screen: &str, name: &str, r: egui::Rect, first: &str, r0: egui::Rect) {
    assert!(
        (r.center().y - r0.center().y).abs() <= 1.0,
        "{screen} : « {name} » centré à y = {}, « {first} » à y = {}",
        r.center().y,
        r0.center().y
    );
}

/// Les boutons de la zone de dépôt gardent une marge au-dessus du bord en
/// pointillés (ils n'en étaient qu'à 12 points), et ce qui suit la zone
/// reste à distance de son bas.
#[test]
fn boutons_de_la_zone_de_depot_loin_du_bord() {
    let _rendu = rendu();
    let mut h = app(1280.0, 800.0, |_| {});
    h.run();
    let zone = h
        .get_by_label(&platform_label(
            "Déposez des fichiers, ou collez un texte (Ctrl+V). \
             Word, Excel, PowerPoint, PDF, OpenDocument, images, texte",
        ))
        .rect();
    for (name, r) in rects(&h, &["Choisir des fichiers", "Coller un texte"]) {
        let marge = zone.max.y - r.max.y;
        assert!(marge >= 20.0, "{name} : {marge} points du bas de la zone");
    }
    let objectif = h.get_by_label("OBJECTIF").rect();
    let ecart = objectif.min.y - zone.max.y;
    assert!(ecart >= 16.0, "« Objectif » à {ecart} points sous la zone");
}

#[test]
fn controles_alignes_sur_chaque_ecran() {
    let _rendu = rendu();
    use anonymiseur::ui::theme::{CONTROL_MD, CONTROL_SM};
    // Accueil : boutons de la zone de dépôt, liens.
    let mut h = app(1280.0, 800.0, |_| {});
    h.run();
    let row = rects(&h, &["Choisir des fichiers", "Coller un texte"]);
    assert_eq!(row[0].1.height(), CONTROL_SM);
    assert_aligned("Accueil, dépôt", &row);
    assert_aligned(
        "Accueil, liens",
        &rects(
            &h,
            &[
                "Restaurer une réponse avec une clé",
                "Essayer avec des exemples",
            ],
        ),
    );
    // En-tête : recherche de commandes et thème (sans dossier ouvert, ni puce ni
    // « Annuler »).
    let head = rects(&h, &["Commandes", "Thème : Système"]);
    assert_eq!(head[0].1.height(), CONTROL_MD);
    assert_aligned("En-tête", &head);
    assert!(h.query_by_label(CHIP).is_none());
    assert!(h.query_by_label("Annuler").is_none());

    // Vérifier, vue tableau : ajout manuel, liste « toujours », barres du
    // dossier et d'action.
    let mut h = app(1280.0, 2400.0, |app| {
        analyze_these(app, &["notes.txt"]);
        app.anonymize.review.mode = VerifyMode::Table;
    });
    h.run();
    let row = rects(&h, &["Terme à ajouter", "Type du terme ajouté", "Ajouter"]);
    assert_eq!(row[0].1.height(), CONTROL_MD);
    assert_aligned("Vérifier, ajout", &row);
    assert_aligned(
        "Vérifier, toujours",
        &rects(
            &h,
            &[
                "Terme à toujours masquer",
                "Type du terme",
                "Ajouter à la liste",
            ],
        ),
    );
    // Des valeurs restent à décider : « Vérifier les N restantes » et « Voir le
    // bilan quand même » (lot 6).
    let primary = review_label(&h);
    assert_aligned(
        "Barre d'action",
        &rects(&h, &["Accueil", BILAN_ANYWAY, primary.as_str()]),
    );
    // En-tête du dossier : annuler, puce, recherche, thème sont centrés sur la
    // même ligne (la puce est une pilule de 32 px, les icônes des ronds de 40).
    let head = rects(&h, &["Annuler", CHIP, "Commandes", "Thème : Système"]);
    assert_eq!(head[1].1.height(), CONTROL_SM);
    for (name, r) in &head {
        assert_eq!(
            r.height(),
            if name == CHIP { CONTROL_SM } else { CONTROL_MD },
            "{name}"
        );
        assert_centered("En-tête, dossier", name, *r, "Thème", head[3].1);
    }
    // Rien ne se chevauche, de gauche à droite : annuler, puce, recherche, thème.
    for pair in head.windows(2) {
        assert!(
            pair[0].1.max.x <= pair[1].1.min.x + 0.5,
            "« {} » chevauche « {} »",
            pair[0].0,
            pair[1].0
        );
    }
    // Étapes de l'en-tête centrées sur les boutons de l'en-tête.
    let theme_btn = h.get_by_label("Thème : Système").rect();
    for step in ["Vérifier", "Bilan", "Envoyer", "Réponse"] {
        let r = step_tab(&h, step).rect();
        assert_centered("En-tête, étapes", step, r, "Thème", theme_btn);
    }

    // Vérifier dans le document : boutons de la file, sélection.
    let mut h = app(1280.0, 800.0, |app| analyze_these(app, &["notes.txt"]));
    h.run();
    for b in ["Masquer", "Laisser visible", "Suivante", "Précédente"] {
        assert_eq!(h.get_by_label(b).rect().height(), CONTROL_SM, "{b}");
    }
    h.state_mut().anonymize.find_next("antenne", None);
    h.run();
    let sel = rects(
        &h,
        &["Masquer partout", "Plus d’actions", "Annuler la sélection"],
    );
    assert_eq!(sel[0].1.height(), CONTROL_SM);
    assert_aligned("Vérifier, sélection", &sel);

    // Envoyer : barre d'action.
    let mut h = app(1280.0, 1600.0, |app| {
        analyze_these(app, &["notes.txt"]);
        ready_to_send(app);
        app.workspace.enter(Step::Send);
    });
    h.run();
    assert_aligned("Envoyer", &rects(&h, &["Retour", "Masquer et enregistrer"]));
    // Lignes « Modifier » et « Changer » : même hauteur de contrôle.
    assert_eq!(
        h.get_by_label("Modifier les réglages de la clé")
            .rect()
            .height(),
        CONTROL_SM
    );
    assert_eq!(
        h.get_by_label("Changer le dossier des fichiers")
            .rect()
            .height(),
        CONTROL_SM
    );

    // Réponse : ouverture de la clé, puis colonnes.
    let mut h = app(1280.0, 800.0, |app| {
        app.add_paths(vec![PathBuf::from("C:/Dossiers/table_anonymiseur.anonmap")]);
    });
    h.run();
    assert_aligned(
        "Réponse, clé",
        &rects(&h, &["Ouvrir la clé", "Changer de clé"]),
    );
    let mut h = app(1280.0, 800.0, |app| {
        anonymize_all(app, out_dir("alignement"));
        app.workspace.enter(Step::Response);
    });
    h.run();
    let coller = h.get_by_label("Coller").rect();
    let save = h.get_by_label("Enregistrer la réponse restaurée").rect();
    assert_aligned(
        "Réponse, colonnes",
        &[
            ("Coller".to_owned(), coller),
            ("Enregistrer".to_owned(), save),
        ],
    );
}

#[test]
fn premiere_decision_visible_sans_defiler() {
    let _rendu = rendu();
    // Dans le document : la valeur courante de la file et ses boutons M et V,
    // au-dessus de la barre d'action, en 1280 × 800 comme en 900 × 650.
    for (w, hh) in [(1280.0, 800.0), (900.0, 650.0)] {
        let mut h = app(w, hh, analyze);
        h.run();
        // La barre d'action (« Voir le bilan » n'y est plus tant que des
        // valeurs restent à décider) : son bouton « Accueil ».
        let action = h.get_by_label("Accueil").rect();
        for b in ["Masquer", "Laisser visible"] {
            let r = h.get_by_label(b).rect();
            assert!(
                r.max.y < action.min.y - 8.0,
                "{w} × {hh} : « {b} » à y = {}, barre d'action à y = {}",
                r.max.y,
                action.min.y
            );
        }
        assert!(h.state().anonymize.review.current.is_some());
    }
    // Vue tableau : la première ligne.
    let mut h = app(1280.0, 800.0, |app| {
        analyze(app);
        app.anonymize.review.mode = VerifyMode::Table;
    });
    h.run();
    let st = &h.state().anonymize;
    let first = st.visible()[0];
    let label = format!("Sélectionner {}", st.candidate(first).unwrap().value);
    let row = h.get_by_label(&label).rect();
    let action = h.get_by_label("Accueil").rect();
    assert!(
        row.max.y < action.min.y - 8.0,
        "première valeur à y = {}, barre d'action à y = {}",
        row.max.y,
        action.min.y
    );
}

#[test]
fn zones_de_texte_lisibles() {
    let _rendu = rendu();
    // 1280 × 800 : au moins 12 lignes visibles dans la réponse collée, texte de 15 px.
    let mut h = app(1280.0, 800.0, |app| {
        anonymize_all(app, out_dir("zones"));
        app.workspace.enter(Step::Response);
    });
    h.run();
    let area = h.get_by_label("Réponse de l’IA à restaurer").rect();
    let line = anonymiseur::ui::widgets::field::area_line_height();
    assert!(area.height() / line >= 12.0, "{} px", area.height());
    assert!(anonymiseur::ui::widgets::field::mono_font().size >= 15.0);
}

#[test]
fn choix_du_theme_depuis_l_en_tete() {
    let _rendu = rendu();
    let mut h = app(1280.0, 800.0, |_| {});
    h.run();
    assert_eq!(h.ctx.theme(), egui::Theme::Light);
    h.get_by_label("Thème : Système").click();
    h.run();
    h.get_by_label("Sombre").click();
    h.run();
    assert_eq!(h.state().prefs.theme, ThemeChoice::Dark);
    assert_eq!(h.ctx.theme(), egui::Theme::Dark);
    h.get_by_label("Thème : Sombre");
}

#[test]
fn destinataire_et_objectif_depuis_la_puce_du_dossier() {
    let _rendu = rendu();
    let mut h = app(1280.0, 800.0, |app| analyze_these(app, &["notes.txt"]));
    h.run();
    open_chip(&mut h);
    h.get_by_label("Publication").click();
    h.run();
    assert_eq!(
        h.state().workspace.recipient,
        anon_core::Recipient::Publication
    );
    assert_eq!(
        h.state().prefs.recipient,
        anon_core::Recipient::Publication,
        "retenu pour la prochaine fois"
    );
    // La puce dit les valeurs choisies.
    h.get_by_label("Objectif et destinataire : Masquer pour l’IA · Publication");
    h.get_by_label("Objectif et destinataire : Masquer pour l’IA · Publication")
        .click();
    h.run();
    h.get_by_label("Anonymiser définitivement").click();
    h.run();
    assert_eq!(h.state().workspace.goal, Goal::Anonymize);
    assert_eq!(
        h.state().anonymize.protect.mode,
        anonymiseur::ui::state::anonymize::ProtectMode::Irreversible
    );
}

use anon_engine::Progress as _;
use anonymiseur::ui::screens::verify::TABLE_ID;
use anonymiseur::ui::widgets::DataTable;
use anonymiseur::ui::widgets::field::field_id;

#[test]
fn copie_avec_notification_et_libelle_copie() {
    let _rendu = rendu();
    let mut h = app(1280.0, 1600.0, |app| {
        anonymize_all(app, out_dir("copie"));
        neutralize_paths(app);
    });
    h.run();
    // Plan 7.7 : la phrase à joindre se copie depuis la carte des fichiers.
    h.get_by_label("Copier la phrase à joindre aux fichiers")
        .click();
    h.run();
    h.get_by_label("Copié");
    assert_eq!(h.state().toasts.texts(), ["Phrase à joindre copiée"]);
    h.get_by_role_and_label(Role::Status, "Phrase à joindre copiée");
    // Fermeture de la notification.
    h.get_by_label("Fermer la notification : Phrase à joindre copiée")
        .click();
    h.run();
    assert!(h.state().toasts.is_empty());
    // Le texte masqué, précédé d'une phrase pour l'IA, en un clic.
    h.get_by_label(
        "Une phrase est ajoutée au début pour que l’IA recopie les mots entre crochets.",
    );
    // Le nombre de mots est sur le bouton (plan 9.2).
    h.get_by_label_contains("Copier le texte pour l’IA (environ ")
        .click();
    h.run();
    let t = h.state().toasts.texts();
    assert!(
        t.iter().any(|x| x.starts_with("Texte pour l’IA copié : ")),
        "{t:?}"
    );
}

#[test]
fn action_desactivee_dit_pourquoi() {
    let _rendu = rendu();
    let mut h = app(1280.0, 1600.0, |app| {
        analyze_these(app, &["notes.txt"]);
        app.workspace.enter(Step::Send);
    });
    h.run();
    h.get_by_label("Choisissez un mot de passe pour la clé de restauration.");
    let go = h.get_by_label("Masquer et enregistrer");
    assert!(go.accesskit_node().is_disabled());
}

#[test]
fn raccourcis_clavier() {
    let _rendu = rendu();
    let mut h = app(1280.0, 1600.0, |app| analyze_these(app, &["notes.txt"]));
    h.run();
    // Recherche dans le tableau.
    h.key_press_modifiers(Modifiers::COMMAND, Key::F);
    h.run();
    assert_eq!(
        h.ctx.memory(|m| m.focused()),
        Some(field_id(anonymiseur::ui::app::SEARCH_FIELD))
    );
    // Échap quitte d'abord le champ, puis revient à l'accueil.
    h.key_press(Key::Escape);
    h.run();
    h.key_press(Key::Escape);
    h.run();
    assert_eq!(h.state().workspace.screen, Screen::Home);
    // F1 : panneau des raccourcis.
    h.key_press(Key::F1);
    h.run();
    assert!(h.state().show_shortcuts);
    // Trois groupes titrés ; Ctrl+V remplace Ctrl+Maj+V ; plus de Ctrl+1 à 4.
    for title in [
        "Partout",
        "Pendant la vérification",
        "Depuis une autre application",
    ] {
        h.get_by_label(title);
    }
    h.get_by_label(&platform_label("Ctrl+K"));
    h.get_by_label(&platform_label("Ctrl+Z"));
    h.get_by_label(&platform_label("Ctrl+Y ou Ctrl+Maj+Z"));
    h.get_by_label(&platform_label("Ctrl+V"));
    assert!(
        all_texts(&h)
            .iter()
            .all(|t| !t.contains("Maj+V") && !t.contains("Ctrl+1")),
        "{:?}",
        all_texts(&h)
    );
    h.get_by_label("Fermer").click();
    h.run();
    assert!(!h.state().show_shortcuts);
    // Ctrl+K ouvre et ferme la palette.
    h.key_press_modifiers(Modifiers::COMMAND, Key::K);
    h.run();
    assert!(h.state().palette.open);
    h.key_press_modifiers(Modifiers::COMMAND, Key::K);
    h.run();
    assert!(!h.state().palette.open);
}

#[test]
fn tableau_tri_recherche_et_clavier() {
    let _rendu = rendu();
    let mut h = app(1280.0, 2400.0, |app| {
        analyze_these(app, &["notes.txt"]);
        app.anonymize.review.mode = VerifyMode::Table;
    });
    h.run();
    // Tri au clic sur l'en-tête.
    h.get_by_label("Trier par Valeur").click();
    h.run();
    let sort = h.state().anonymize.sort.unwrap();
    assert!(sort.ascending);
    h.get_by_label("Trier par Valeur : croissant");
    // Résumé.
    let summary = h.state().anonymize.review_summary();
    h.get_by_label(&summary);
    // Clavier : ↓ passe à la ligne suivante, Espace la coche ou la décoche, et
    // Ctrl+Z annule même quand la case a le focus.
    let visible = h.state().anonymize.visible();
    let name = |i: usize| {
        let st = &h.state().anonymize;
        format!("Sélectionner {}", st.candidate(visible[i]).unwrap().value)
    };
    let first = name(0);
    h.get_by_label(&first).focus();
    h.run();
    h.key_press(Key::ArrowDown);
    h.run();
    assert_eq!(
        h.ctx.memory(|m| m.focused()),
        Some(DataTable::row_check_id(TABLE_ID, 1))
    );
    let before = h.state().anonymize.candidate(visible[1]).unwrap().selected;
    h.key_press(Key::Space);
    h.run();
    assert_ne!(
        h.state().anonymize.candidate(visible[1]).unwrap().selected,
        before
    );
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run();
    assert_eq!(
        h.state().anonymize.candidate(visible[1]).unwrap().selected,
        before
    );
    // Recherche : seules les lignes correspondantes restent.
    h.state_mut().anonymize.search = "example.com".into();
    h.run();
    let found = h.state().anonymize.visible();
    assert!(!found.is_empty() && found.len() < visible.len());
}

#[test]
fn voile_de_depot_selon_l_etape() {
    let _rendu = rendu();
    // Accueil : le voile annonce ce qui va se passer.
    let mut h = app(1280.0, 800.0, |_| {});
    h.run();
    hover_files(&mut h, &[exemple("notes.txt"), exemple("brief.md")]);
    // egui redessine sans cesse pendant le survol : quelques images suffisent.
    h.run_steps(3);
    h.get_by_label("Déposez pour ajouter 2 fichiers au dossier");
    h.input_mut().hovered_files.clear();
    h.run();
    // Réponse : les fichiers déposés sont à restaurer.
    let mut h = app(1280.0, 800.0, |app| {
        anonymize_all(app, out_dir("voile-reponse"));
        app.workspace.enter(Step::Response);
    });
    h.run();
    hover_files(&mut h, &[exemple("notes.txt")]);
    h.run_steps(3);
    h.get_by_label("Déposez pour restaurer 1 fichier renvoyé par l’IA");
    h.input_mut().hovered_files.clear();
    h.input_mut()
        .dropped_files
        .push(Arc::new(Dropped(exemple("notes.txt"))));
    h.run();
    assert_eq!(h.state().deanonymize.input_files.len(), 1);
}

#[test]
fn coller_et_restaurer_en_un_geste() {
    let _rendu = rendu();
    let mut h = app(1280.0, 1600.0, |app| {
        anonymize_all(app, out_dir("coller"));
        app.workspace.enter(Step::Response);
    });
    h.run();
    // La clé créée à l'envoi est ouverte : aucun mot de passe demandé.
    assert!(h.query_by_label("Mot de passe de la clé").is_none());
    h.get_by_label("Coller").click();
    h.run();
    let reponse = std::fs::read_to_string(exemple("reponse-ia-exemple.md")).unwrap();
    h.input_mut().events.push(egui::Event::Paste(reponse));
    h.run();
    let (text, report) = h.state().deanonymize.text_result.clone().unwrap();
    assert!(!text.contains("[PERSONNE_1]"));
    assert_eq!(report.unknown, vec!["[PERSONNE_99]".to_owned()]);
    // Balise inconnue signalée, avec son nom.
    h.get_by_label_contains("1 balise ne figure pas dans la clé : [PERSONNE_99].");
    // Plan 7.8 : un seul « Copier », celui de la barre d'action.
    assert!(h.query_by_label("Copier").is_none());
    h.get_by_label("Copier la réponse restaurée").click();
    h.run();
    assert!(
        h.state()
            .toasts
            .texts()
            .contains(&"Réponse restaurée copiée")
    );
}

/// Vraies valeurs et phrase de passe : copiées par le presse-papiers du
/// système en mode sensible (hors de l'historique Win+V et du presse-papiers
/// en ligne), jamais par celui d'egui ; la consigne, elle, n'est pas sensible.
#[test]
fn copies_sensibles_hors_historique() {
    let _rendu = rendu();
    let (mut h, clip, _keys) = express_app(1280.0, 1600.0, |app| {
        anonymize_all(app, out_dir("copie-sensible"));
        app.workspace.enter(Step::Response);
    });
    h.run();
    h.get_by_label("Coller").click();
    h.run();
    let reponse = std::fs::read_to_string(exemple("reponse-ia-exemple.md")).unwrap();
    h.input_mut().events.push(egui::Event::Paste(reponse));
    h.run();
    let (text, _) = h.state().deanonymize.text_result.clone().unwrap();
    h.get_by_label("Copier la réponse restaurée").click();
    h.run();
    assert_eq!(clip.writes(), [(text.clone(), true)]);
    // Ctrl+Entrée à la dernière étape : même copie sensible.
    h.key_press_modifiers(Modifiers::COMMAND, Key::Enter);
    h.run();
    assert_eq!(clip.writes().last(), Some(&(text, true)));
    // Le système refuse : aucun repli vers un autre presse-papiers, l'utilisateur est prévenu.
    clip.refuse_writes(true);
    let writes = clip.writes().len();
    h.key_press_modifiers(Modifiers::COMMAND, Key::Enter);
    h.run();
    assert_eq!(clip.writes().len(), writes);
    assert!(h.state().toasts.texts().contains(&COPY_FAILED));

    // Phrase de passe de la clé, à l'étape Envoyer.
    let (mut h, clip, _keys) = express_app(1280.0, 1600.0, |app| {
        analyze(app);
        ready_to_send(app);
        // La phrase se note : elle s'affiche avec son bouton « Copier ».
        app.anonymize.protect.choose_remember(false);
        app.workspace.enter(Step::Send);
    });
    h.run();
    h.get_by_label("Copier").click();
    h.run();
    assert_eq!(clip.writes(), [(PHRASE.to_owned(), true)]);
    assert!(h.state().toasts.texts().contains(&"Phrase de passe copiée"));
}

#[test]
fn avancement_par_fichier() {
    let _rendu = rendu();
    let mut h = app(1280.0, 1600.0, |app| {
        let supported = app.engine.as_ref().unwrap().supported_extensions();
        app.anonymize
            .add_files(FICHIERS.iter().map(|n| file_entry(exemple(n))), &supported);
        app.anonymize.busy = Some(Busy::Analyzing);
        app.workspace.enter(Step::Verify);
        app.progress().step(1, 4, "fichier-clients.xlsx");
    });
    h.run();
    h.get_by_label("Terminé");
    h.get_by_label("En cours");
    assert_eq!(h.get_all_by_label("En attente").count(), 2);
    h.get_by_label("Temps écoulé : 0 s");
    assert!(
        h.get_all_by_label("Annuler")
            .any(|n| n.accesskit_node().role() == Role::Button && !n.accesskit_node().is_disabled()),
        "le traitement s'annule"
    );
}

/// Préparation d'un écran.
type Setup = Box<dyn Fn(&mut AnonApp)>;

/// Écrans d'une revue complète : accueil, chaque étape, palette ouverte.
fn every_screen() -> Vec<(&'static str, Setup)> {
    vec![
        ("accueil", Box::new(|_: &mut AnonApp| {})),
        (
            "vérifier",
            Box::new(|app: &mut AnonApp| analyze_these(app, &["notes.txt", "carte-visite.png"])),
        ),
        (
            "vérifier, images",
            Box::new(|app: &mut AnonApp| {
                analyze_these(app, &["notes.txt", "carte-visite.png"]);
                app.anonymize.select_document(1);
            }),
        ),
        (
            "vérifier, vue tableau",
            Box::new(|app: &mut AnonApp| {
                analyze_these(app, &["notes.txt", "carte-visite.png"]);
                app.anonymize.review.mode = VerifyMode::Table;
            }),
        ),
        (
            "bilan",
            Box::new(|app: &mut AnonApp| {
                analyze_these(app, &["notes.txt"]);
                app.workspace.enter(Step::Bilan);
            }),
        ),
        (
            "envoyer",
            Box::new(|app: &mut AnonApp| {
                analyze_these(app, &["notes.txt"]);
                app.workspace.enter(Step::Send);
            }),
        ),
        (
            "envoyé",
            Box::new(|app: &mut AnonApp| anonymize_all(app, out_dir("revue-envoye"))),
        ),
        (
            "réponse",
            Box::new(|app: &mut AnonApp| {
                anonymize_all(app, out_dir("revue-reponse"));
                app.workspace.enter(Step::Response);
                let engine = app.engine.clone().unwrap();
                app.deanonymize.pasted =
                    std::fs::read_to_string(exemple("reponse-ia-exemple.md")).unwrap();
                let _ = app
                    .deanonymize
                    .restore_text(|t, s| engine.restore_text(t, s));
            }),
        ),
        (
            "clé à ouvrir",
            Box::new(|app: &mut AnonApp| {
                app.add_paths(vec![PathBuf::from("C:/d/table_anonymiseur.anonmap")]);
            }),
        ),
        (
            "palette",
            Box::new(|app: &mut AnonApp| {
                analyze_these(app, &["notes.txt"]);
                app.palette.open();
            }),
        ),
        (
            "raccourcis",
            Box::new(|app: &mut AnonApp| app.show_shortcuts = true),
        ),
    ]
}

/// Tout contrôle (bouton, case, choix, champ, onglet, lien…) a un nom lu par
/// les lecteurs d'écran, sur chaque écran du parcours et sur ceux des lots 6
/// à 10 (bibliothèque, « Mes clés », « À propos », fiche et registre…).
#[test]
fn chaque_bouton_a_un_nom() {
    let _rendu = rendu();
    let mut screens: Vec<(String, Setup, Option<Act>)> = every_screen()
        .into_iter()
        .map(|(n, s)| (n.to_owned(), s, None))
        .collect();
    screens.extend(vocabulary_screens());
    let mut faults = Vec::new();
    for (screen, setup, act) in screens {
        let mut h = app(1280.0, 2400.0, setup);
        h.run();
        if let Some(act) = act {
            act(&mut h);
            h.run();
        }
        for n in h.root().children_recursive() {
            let node = n.accesskit_node();
            if !is_control(node.role()) {
                continue;
            }
            let label = node.label().unwrap_or_default();
            if label.trim().is_empty() {
                faults.push(format!("{screen} : {:?} sans nom : {n:?}", node.role()));
            }
        }
    }
    assert!(
        faults.is_empty(),
        "{}",
        faults.join(
            "
"
        )
    );
}

/// Tous les textes lus par les lecteurs d'écran (libellés et valeurs).
fn all_texts<S>(h: &Harness<'_, S>) -> Vec<String> {
    h.root()
        .children_recursive()
        .flat_map(|n| {
            let a = n.accesskit_node();
            [a.label(), a.value()]
        })
        .flatten()
        .map(|s| s.to_string())
        .collect()
}

#[test]
fn vocabulaire_v2_sur_chaque_ecran() {
    let _rendu = rendu();
    // Termes de la V1 remplacés (plan V2, section 7.4), et le mot « anonyme »
    // réservé à une évaluation réussie (invariant 9) : absents de l'interface.
    // Les noms de fichiers (suffixe de la V1, gardé jusqu'au lot 8) et les
    // données des exemples ne sont pas des textes de l'interface : exclus.
    let forbidden = [
        "anonyme",
        "table de correspondance",
        "contrôle de fuite",
        "généralis",
        "désanonymis",
        "anonymisé",
        "texte libre",
        "casse",
        "occ.",
    ];
    let examples = std::fs::read_dir(exemple(""))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().to_lowercase())
        .collect::<Vec<_>>();
    for (screen, setup) in every_screen() {
        let mut h = app(1280.0, 2400.0, setup);
        h.run();
        // Contenu des documents : valeurs, extraits, réponse collée et restaurée.
        let st = h.state();
        let mut content: Vec<String> = vec![st.deanonymize.pasted.to_lowercase()];
        if let Some((t, _)) = &st.deanonymize.text_result {
            content.push(t.to_lowercase());
        }
        if let Some(a) = &st.anonymize.analysis {
            for c in &a.candidates {
                content.push(c.value.to_lowercase());
                content.push(c.context.to_lowercase());
            }
        }
        content.retain(|c| c.chars().count() >= 4);
        for text in all_texts(&h) {
            // Plan 7.4 : « Respecter la casse » est le libellé voulu du menu « … »
            // du tableau (« casse » seul reste proscrit).
            let lower = text.to_lowercase().replace("respecter la casse", "");
            // Nom d'un fichier produit ou d'un exemple, ou contenu d'un document.
            let not_ui = lower.contains("_anonymise")
                || lower.contains('/')
                || lower.contains('\\')
                || examples.iter().any(|e| lower.contains(e.as_str()))
                || content
                    .iter()
                    .any(|c| lower.contains(c.as_str()) || c.contains(lower.as_str()));
            if not_ui {
                continue;
            }
            for word in forbidden {
                assert!(
                    !lower.contains(word),
                    "{screen} : « {word} » dans « {text} »"
                );
            }
        }
    }
}

// --- Vérifier dans le document (lot 7b) ----------------------------------------

use anonymiseur::ui::screens::document::{ValueInfo, announce, has_focus};
use anonymiseur::ui::state::anonymize::needs_confirmation;

/// Annonce, pour les lecteurs d'écran, de l'occurrence `o` du document affiché.
fn span_label(h: &Harness<'_, AnonApp>, o: Occurrence) -> String {
    let st = &h.state().anonymize;
    let span = st.span_at(o).unwrap().1;
    let c = st.candidate(span.candidate).unwrap();
    let info = ValueInfo {
        value: c.value.clone(),
        kind: c.kind,
        occurrences: c.occurrences,
        pending: st.is_undecided(c.id),
        replacement: None,
    };
    announce(&span, &info)
}

/// Le nœud focalisé porte ce libellé.
fn focused_label(h: &Harness<'_, AnonApp>, label: &str) -> bool {
    h.get_all_by_label(label)
        .any(|n| n.accesskit_node().is_focused())
}

fn is_masked(h: &Harness<'_, AnonApp>, id: usize) -> bool {
    h.state()
        .anonymize
        .candidate(id)
        .is_some_and(|c| c.selected)
}

#[test]
fn decisions_par_document_d_exemple() {
    let _rendu = rendu();
    // Plan V2, section 8 : au plus une dizaine de décisions par document
    // d'exemple (95 valeurs listées en V1). Mesure sur le dossier d'exemples
    // complet, tel que « Essayer avec des exemples » l'analyse ; le compteur de
    // la colonne Documents est la longueur de la file de chaque document.
    let names: Vec<&str> = anonymiseur::ui::service::EXAMPLES
        .iter()
        .filter(|e| e.document)
        .map(|e| e.name)
        .collect();
    let mut h = app(1280.0, 800.0, |app| analyze_these(app, &names));
    h.run();
    let docs = h.state().anonymize.review_documents();
    assert_eq!(docs.len(), names.len());
    let mut lines = Vec::new();
    let mut total = 0;
    for (i, name) in docs {
        h.state_mut().anonymize.select_document(i);
        h.run();
        let st = &h.state().anonymize;
        assert_eq!(st.review_document_name().as_deref(), Some(name.as_str()));
        let queue = st.queue();
        assert!(
            queue
                .iter()
                .all(|id| st.candidate(*id).is_some_and(needs_confirmation)),
            "{name} : seules les valeurs ambiguës ou incertaines sont à décider"
        );
        assert_eq!(queue.len(), st.remaining_in(&name), "{name}");
        let sure = st.sure_values().len();
        total += queue.len();
        lines.push(format!(
            "{name} : {} à décider, {sure} masquées d'office",
            queue.len()
        ));
    }
    println!(
        "Décisions par document d'exemple :\n{}\nTotal : {total}",
        lines.join("\n")
    );
}

#[test]
fn verifier_au_clavier_dans_le_document() {
    let _rendu = rendu();
    // Un document dont les valeurs à décider viennent des dictionnaires
    // (métiers de la colonne « Poste ») : au moins deux, avec ou sans IA de
    // noms. Dans notes.txt, l'édition Lite n'en trouve qu'une.
    let mut h = app(1280.0, 800.0, |app| analyze_these(app, &["planning.ods"]));
    h.run();
    let doc = h.state().anonymize.review_document_name().unwrap();
    let queue = h.state().anonymize.queue();
    assert!(queue.len() >= 2, "{} valeurs à décider", queue.len());
    assert_eq!(h.state().anonymize.review.current, Some(queue[0]));

    // Tab atteint le texte : l'occurrence courante a le focus, annoncée.
    for _ in 0..80 {
        if has_focus(&h.ctx, &doc) {
            break;
        }
        h.key_press(Key::Tab);
        h.run();
    }
    assert!(has_focus(&h.ctx, &doc), "Tab n'atteint pas le texte");
    let c0 = h.state().anonymize.review.cursor.unwrap();
    assert!(focused_label(&h, &span_label(&h, c0)));
    assert!(span_label(&h, c0).ends_with(" fois"));

    // → : occurrence suivante, le focus suit ; ← revient.
    h.key_press(Key::ArrowRight);
    h.run();
    let c1 = h.state().anonymize.review.cursor.unwrap();
    assert_ne!(c0, c1);
    assert!(
        focused_label(&h, &span_label(&h, c1)),
        "focus sur la suivante"
    );
    h.key_press(Key::ArrowLeft);
    h.run();
    assert_eq!(h.state().anonymize.review.cursor, Some(c0));

    // S : valeur à décider suivante, le texte y va ; M la masque partout.
    h.key_press(Key::S);
    h.run();
    let second = queue[1];
    assert_eq!(h.state().anonymize.review.current, Some(second));
    assert_eq!(h.state().anonymize.cursor_candidate(), Some(second));
    assert!(has_focus(&h.ctx, &doc), "le focus reste dans le texte");
    h.key_press(Key::M);
    h.run();
    assert!(is_masked(&h, second));
    assert!(!h.state().anonymize.is_undecided(second));
    let view = h.state().anonymize.document_view().unwrap();
    assert!(view.occurrences(second).all(|(_, s)| s.masked));
    // V sur la valeur sous le curseur : laissée visible partout.
    let under = h.state().anonymize.cursor_candidate().unwrap();
    let was = is_masked(&h, under);
    h.key_press(Key::V);
    h.run();
    assert!(!is_masked(&h, under));
    assert!(!h.state().anonymize.is_undecided(under));
    // Ctrl+Z, puis P.
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run();
    assert_eq!(is_masked(&h, under), was, "annulé");
    // Espace bascule la valeur sous le curseur.
    let under = h.state().anonymize.cursor_candidate().unwrap();
    let before = is_masked(&h, under);
    h.key_press(Key::Space);
    h.run();
    assert_ne!(is_masked(&h, under), before);
    h.key_press(Key::P);
    h.run();
    assert!(h.state().anonymize.review.current.is_some());
    // Les postes restent visibles par défaut : la file ne compte plus que des
    // noms, dont certains (l'auteur du document) ne sont que dans ses
    // métadonnées et n'ont pas d'occurrence dans le texte. La sélection part
    // d'une valeur de la file qui s'y lit.
    {
        let st = &mut h.state_mut().anonymize;
        let readable = queue.iter().copied().find(|id| {
            st.document_view()
                .is_some_and(|v| v.occurrences(*id).next().is_some())
        });
        st.set_current(readable.expect("une valeur à décider lisible dans le texte"));
    }
    h.run();
    for _ in 0..80 {
        if has_focus(&h.ctx, &doc) {
            break;
        }
        h.key_press(Key::Tab);
        h.run();
    }
    assert!(has_focus(&h.ctx, &doc), "le focus revient dans le texte");
    // Maj+→ : sélection au clavier, à partir de la valeur sous le curseur.
    h.key_press_modifiers(Modifiers::SHIFT, Key::ArrowRight);
    h.run();
    assert!(h.state().anonymize.selected_text().is_some());
    h.get_by_label("Masquer partout");
}

#[test]
fn clic_sur_un_surlignage_et_infobulle() {
    let _rendu = rendu();
    let mut h = app(1280.0, 800.0, |app| analyze_these(app, &["notes.txt"]));
    h.run();
    // Première occurrence d'une valeur sûre, masquée d'office.
    let (o, id) = {
        let st = &h.state().anonymize;
        let view = st.document_view().unwrap();
        view.blocks
            .iter()
            .enumerate()
            .flat_map(|(bi, b)| b.spans.iter().map(move |s| (bi, *s)))
            .find(|(_, s)| s.masked && !st.is_undecided(s.candidate))
            .map(|(bi, s)| {
                (
                    Occurrence {
                        block: bi,
                        start: s.start,
                    },
                    s.candidate,
                )
            })
            .unwrap()
    };
    let label = span_label(&h, o);
    assert!(label.contains(", masqué, "), "{label}");
    let tag = h.state().anonymize.tag_preview[&id].to_string();
    // Survol : la balise, le type, le nombre d'occurrences.
    h.get_all_by_label(&label).next().unwrap().hover();
    h.run_steps(10);
    let tip = h.get_by_label_contains("Clic : laisser visible partout");
    let node = tip.accesskit_node();
    let text = [node.label(), node.value()]
        .into_iter()
        .flatten()
        .map(|t| t.to_string())
        .find(|t| t.contains("Clic : laisser visible partout"))
        .unwrap_or_default();
    assert!(text.starts_with(&tag), "{text}");
    assert!(text.contains(" fois"), "{text}");
    // Clic : laissée visible dans tout le dossier.
    h.get_all_by_label(&label).next().unwrap().click();
    h.run();
    assert!(!is_masked(&h, id));
    let view = h.state().anonymize.document_view().unwrap();
    assert!(view.occurrences(id).all(|(_, s)| !s.masked));
    let kept = label.replace(", masqué, ", ", laissé visible, ");
    assert!(h.get_all_by_label(&kept).count() >= 1);
    // Annuler (Ctrl+Z) : masquée de nouveau.
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run();
    assert!(is_masked(&h, id));
    assert_eq!(
        h.state().toasts.texts(),
        ["Annulé : valeur laissée visible."]
    );
}

#[test]
fn selection_masquee_partout_puis_annulee() {
    let _rendu = rendu();
    let mut h = app(1280.0, 800.0, |app| analyze_these(app, &["notes.txt"]));
    h.run();
    // « / » ne lance plus la recherche : Ctrl+F, dans le document.
    h.key_press(Key::Slash);
    h.run();
    assert_ne!(
        h.ctx.memory(|m| m.focused()),
        Some(field_id(anonymiseur::ui::app::SEARCH_FIELD))
    );
    h.key_press_modifiers(Modifiers::COMMAND, Key::F);
    h.run();
    assert_eq!(
        h.ctx.memory(|m| m.focused()),
        Some(field_id(anonymiseur::ui::app::SEARCH_FIELD))
    );
    h.event(egui::Event::Text("ANTENNE".into()));
    h.run();
    assert_eq!(
        h.state().anonymize.selected_text().as_deref(),
        Some("antenne")
    );
    h.get_by_label("« antenne »");
    h.get_by_label("Masquer partout").click();
    h.run();
    let st = &h.state().anonymize;
    let c = st
        .analysis
        .as_ref()
        .unwrap()
        .candidates
        .iter()
        .find(|c| c.value == "antenne")
        .cloned()
        .unwrap();
    assert!(c.selected && c.occurrences == 1);
    assert!(!st.is_undecided(c.id));
    assert!(st.review.selection.is_none());
    assert!(st.always.is_empty());
    h.get_by_label("Annuler").click();
    h.run();
    assert!(h.state().anonymize.candidate(c.id).is_none(), "annulé");

    // À la souris : glisser sur un mot le sélectionne ; menu « … » :
    // « Masquer aussi dans les prochains dossiers ».
    // Une occurrence affichée (le texte a défilé jusqu'à « antenne »).
    let all: Vec<Occurrence> = {
        let view = h.state().anonymize.document_view().unwrap();
        view.blocks
            .iter()
            .enumerate()
            .flat_map(|(bi, b)| {
                b.spans.iter().map(move |s| Occurrence {
                    block: bi,
                    start: s.start,
                })
            })
            .collect()
    };
    let shown = h.state().anonymize.review.visible_hint;
    let o = all
        .into_iter()
        .filter(|o| o.block > shown)
        // Libellé unique : « DUPONT Jean » figure deux fois avec le même libellé,
        // et le premier nœud trouvé serait l'occurrence hors de vue.
        .find(|o| h.query_all_by_label(&span_label(&h, *o)).count() == 1)
        .unwrap();
    let r = h
        .get_all_by_label(&span_label(&h, o))
        .next()
        .unwrap()
        .rect();
    let (a, b) = (
        r.left_center() + egui::vec2(1.0, 0.0),
        r.right_center() - egui::vec2(1.0, 0.0),
    );
    h.hover_at(a);
    h.run();
    h.drag_at(a);
    h.run();
    h.hover_at(b);
    h.run();
    h.drop_at(b);
    h.run();
    let text = h.state().anonymize.selected_text();
    assert!(text.as_deref().is_some_and(|t| !t.is_empty()), "{text:?}");
    assert!(
        h.query_by_label("Masquer aussi dans les prochains dossiers")
            .is_none(),
        "dans le menu « … », fermé"
    );
    h.get_by_label("Plus d’actions").click();
    h.run();
    h.get_by_label("Masquer aussi dans les prochains dossiers")
        .click();
    h.run();
    assert_eq!(h.state().anonymize.always.len(), 1);
    h.get_by_label("Annuler").click();
    h.run();
    assert!(h.state().anonymize.always.is_empty());
}

#[test]
fn bascule_vers_la_vue_tableau_et_retour() {
    let _rendu = rendu();
    let mut h = app(1280.0, 800.0, |app| analyze_these(app, &["notes.txt"]));
    h.run();
    assert!(h.query_by_label("Trier par Valeur").is_none());
    h.get_by_label(TABLE_VIEW).click();
    h.run();
    assert_eq!(h.state().anonymize.review.mode, VerifyMode::Table);
    h.get_by_label("Trier par Valeur");
    // Une décision prise dans le tableau sort la valeur de la file.
    let id = h.state().anonymize.queue()[0];
    let value = h.state().anonymize.candidate(id).unwrap().value.clone();
    h.state_mut().anonymize.search = value.clone();
    h.run();
    h.get_by_label(&format!("Sélectionner {value}")).click();
    h.run();
    assert!(!h.state().anonymize.is_undecided(id));
    h.get_by_label(DOCUMENT_VIEW).click();
    h.run();
    assert_eq!(h.state().anonymize.review.mode, VerifyMode::Document);
    h.get_by_label("Rechercher dans le document");
}

use anonymiseur::ui::screens::review::{NEXT_RESULT, PREVIEW_GROUP, PREVIOUS_RESULT};
use anonymiseur::ui::screens::verify::{
    CONFIRM_SHOWN, DOCUMENT_VIEW, NEXT_PENDING, TABLE_VIEW, VIEW_GROUP, confirm_label,
    confirmed_notice,
};

/// Rectangle du choix `label` du sélecteur des vues, et s'il est choisi.
fn view_choice(h: &Harness<'_, AnonApp>, label: &str) -> (egui::Rect, bool) {
    let node = h.get_by_role_and_label(Role::RadioButton, label);
    let selected = node.accesskit_node().toggled() == Some(egui::accesskit::Toggled::True);
    (node.rect(), selected)
}

#[test]
fn le_tableau_d_abord_puis_la_vue_choisie_au_meme_endroit() {
    let _rendu = rendu();
    for (w, hh) in [(1280.0, 800.0), (900.0, 650.0)] {
        let mut h = app(w, hh, |app| {
            analyze_these_in_default_view(app, &["notes.txt"])
        });
        h.run();
        // Première ouverture : le tableau, choisi dans le sélecteur.
        assert_eq!(h.state().anonymize.review.mode, VerifyMode::Table);
        h.get_by_role_and_label(Role::RadioGroup, VIEW_GROUP);
        let (table_at, on) = view_choice(&h, TABLE_VIEW);
        assert!(on, "{w} : « Tableau » choisi");
        let (doc_at, on) = view_choice(&h, DOCUMENT_VIEW);
        assert!(!on);
        h.get_by_label("Trier par Valeur");
        // « Mon document | Ce que l'IA verra » : seulement dans le document.
        assert!(h.query_by_label(PREVIEW_GROUP).is_none());
        h.get_by_label(DOCUMENT_VIEW).click();
        h.run();
        assert_eq!(h.state().anonymize.review.mode, VerifyMode::Document);
        assert!(h.state().prefs.document_view, "choix retenu");
        h.get_by_label(PREVIEW_GROUP);
        // Le sélecteur n'a pas bougé d'un pixel.
        let (doc_now, on) = view_choice(&h, DOCUMENT_VIEW);
        assert!(on);
        assert_eq!(doc_now, doc_at, "{w} : même place dans les deux vues");
        assert_eq!(view_choice(&h, TABLE_VIEW).0, table_at);
        // Sous l'en-tête, à gauche.
        assert!(doc_at.min.x <= 40.0 && doc_at.min.y < 140.0, "{doc_at:?}");
        h.get_by_label(TABLE_VIEW).click();
        h.run();
        assert_eq!(h.state().anonymize.review.mode, VerifyMode::Table);
        assert!(!h.state().prefs.document_view);
    }
}

/// Vrai si une forme peinte couvre toute la largeur de la ligne dont le centre
/// est à la hauteur `y`, avec le fond ou le contour d'une ligne mise en avant.
fn row_highlighted(h: &Harness<'_, AnonApp>, y: f32) -> bool {
    let p = theme::light();
    h.output()
        .shapes
        .iter()
        .any(|clipped| match &clipped.shape {
            egui::Shape::Rect(r) => {
                r.rect.width() > 600.0
                    && r.rect.min.y <= y
                    && r.rect.max.y >= y
                    && (r.fill == p.primary_subtle
                        || (r.stroke.color == p.border_focus && r.stroke.width >= 2.0))
            }
            _ => false,
        })
}

/// Bouton « Suivante à décider » : sa ligne reste en avant (fond et contour,
/// focus clavier) d'une image à l'autre, et non le temps d'un éclair : le
/// focus donné pendant l'image du clic était aussitôt repris par egui.
/// Au moins `n` valeurs à décider, quelle que soit l'édition : sans IA de
/// noms, l'édition Lite n'en trouve qu'une dans `notes.txt`. Les premières
/// valeurs sûres du dossier rejoignent alors la file, avec leur choix.
fn at_least_pending(app: &mut AnonApp, n: usize) {
    let missing = n.saturating_sub(app.anonymize.undecided_count());
    if let Some(analysis) = app.anonymize.analysis.as_mut() {
        for c in analysis
            .candidates
            .iter_mut()
            .filter(|c| !c.left_visible && !needs_confirmation(c))
            .take(missing)
        {
            c.ambiguous = true;
        }
    }
    assert!(app.anonymize.undecided_count() >= n);
}

#[test]
fn suivante_a_decider_garde_la_ligne_en_avant() {
    let _rendu = rendu();
    let mut h = app(1280.0, 800.0, |app| {
        analyze_these_in_default_view(app, &["notes.txt"]);
        at_least_pending(app, 2);
    });
    h.run();
    assert!(h.state().anonymize.undecided_count() >= 2);
    h.get_by_label(NEXT_PENDING).click();
    for _ in 0..6 {
        h.step();
    }
    let st = &h.state().anonymize;
    let id = st.focus_value.expect("une ligne mise en avant");
    assert!(st.is_undecided(id));
    let value = st.candidate(id).unwrap().value.clone();
    let check_label = format!("Sélectionner {value}");
    let check = h.get_by_label(&check_label);
    assert!(
        check.accesskit_node().is_focused(),
        "la case de la ligne garde le focus clavier"
    );
    let y = check.rect().center().y;
    assert!(row_highlighted(&h, y), "la ligne reste en avant");
    // Encore quelques images, sans rien toucher : toujours en avant.
    h.run();
    assert!(row_highlighted(&h, y));
    // Un clic ailleurs : la mise en avant s'en va.
    h.get_by_label("Trier par Type").click();
    h.run();
    assert_eq!(h.state().anonymize.focus_value, None);
}

#[test]
fn confirmer_une_ligne_puis_la_suivante() {
    let _rendu = rendu();
    let mut h = app(1280.0, 800.0, |app| {
        analyze_these_in_default_view(app, &["notes.txt"]);
        at_least_pending(app, 2);
        app.anonymize.set_state_filter(StateFilter::Pending);
    });
    h.run();
    let pending = h.state().anonymize.undecided_count();
    assert!(pending >= 2, "{pending}");
    let visible = h.state().anonymize.visible();
    let value = |h: &Harness<'_, AnonApp>, id: usize| {
        h.state().anonymize.candidate(id).unwrap().value.clone()
    };
    // « Suivante à décider » met la première en avant ; « Confirmer » sur sa
    // ligne garde son choix, elle quitte « À décider ».
    h.get_by_label(NEXT_PENDING).click();
    h.run();
    let first = h.state().anonymize.focus_value.unwrap();
    assert_eq!(first, visible[0]);
    let masked = h.state().anonymize.candidate(first).unwrap().selected;
    h.get_by_label(&confirm_label(&value(&h, first))).click();
    h.run();
    let st = &h.state().anonymize;
    assert!(!st.is_undecided(first));
    assert_eq!(st.candidate(first).unwrap().selected, masked, "choix gardé");
    assert_eq!(st.undecided_count(), pending - 1);
    assert!(
        !st.visible().contains(&first),
        "hors du filtre « À décider »"
    );
    h.get_by_label(&format!("À décider ({})", pending - 1));
    // L'appui suivant va à la ligne d'après.
    h.get_by_label(NEXT_PENDING).click();
    h.run();
    assert_eq!(h.state().anonymize.focus_value, Some(visible[1]));
    // « Confirmer les choix affichés » : toutes les lignes affichées, en une
    // décision annulable depuis la notification.
    h.get_by_label(CONFIRM_SHOWN).click();
    h.run();
    assert_eq!(h.state().anonymize.undecided_count(), 0);
    assert!(h.query_by_label(NEXT_PENDING).is_none());
    assert!(h.query_by_label(CONFIRM_SHOWN).is_none());
    let notice = confirmed_notice(pending - 1);
    h.get_by_label(&format!("Annuler : {notice}")).click();
    h.run();
    assert_eq!(h.state().anonymize.undecided_count(), pending - 1);
}

#[test]
fn recherche_dans_le_document_compte_et_parcourt_les_resultats() {
    let _rendu = rendu();
    let mut h = app(1280.0, 800.0, |app| analyze_these(app, &["notes.txt"]));
    h.run();
    // Rien de cherché : ni compteur ni flèches.
    assert!(h.query_by_label(NEXT_RESULT).is_none());
    let needle = "le";
    h.get_by_label("Rechercher dans le document").click();
    h.run();
    h.event(egui::Event::Text(needle.into()));
    h.run();
    let total = h.state_mut().anonymize.find_status().unwrap().total;
    assert!(total >= 3, "{total}");
    h.get_by_label(&format!("1 sur {total}"));
    for label in [PREVIOUS_RESULT, NEXT_RESULT] {
        let r = h.get_by_label(label);
        assert!(!r.accesskit_node().is_disabled(), "{label}");
    }
    // Entrée : le suivant ; Maj+Entrée : le précédent ; en boucle.
    h.key_press(Key::Enter);
    h.run();
    h.get_by_label(&format!("2 sur {total}"));
    assert!(
        h.ctx.memory(|m| m.focused()) == Some(field_id(anonymiseur::ui::app::SEARCH_FIELD)),
        "le champ garde le focus"
    );
    h.key_press_modifiers(Modifiers::SHIFT, Key::Enter);
    h.run();
    h.get_by_label(&format!("1 sur {total}"));
    h.key_press_modifiers(Modifiers::SHIFT, Key::Enter);
    h.run();
    h.get_by_label(&format!("{total} sur {total}"));
    h.get_by_label(NEXT_RESULT).click();
    h.run();
    h.get_by_label(&format!("1 sur {total}"));
    h.get_by_label(PREVIOUS_RESULT).click();
    h.run();
    h.get_by_label(&format!("{total} sur {total}"));
    // Le résultat est sélectionné (et l'écran y a défilé).
    let st = &h.state().anonymize;
    assert!(st.current_find().is_some());
    assert_eq!(
        st.selected_text().map(|t| t.to_lowercase()).as_deref(),
        Some(needle)
    );
    // Rien trouvé.
    h.get_by_label("Rechercher dans le document").click();
    h.run();
    h.event(egui::Event::Text("zzqx".into()));
    h.run();
    h.get_by_label("Aucun résultat");
    assert!(h.get_by_label(NEXT_RESULT).accesskit_node().is_disabled());
    // L'aperçu « Ce que l'IA verra » a le même compteur.
    let mut h = app(1280.0, 800.0, |app| {
        analyze_these(app, &["notes.txt"]);
        app.anonymize.set_preview(true);
        app.anonymize.review.search = "le".into();
    });
    h.run();
    let total = h.state_mut().anonymize.find_status().unwrap().total;
    assert!(total >= 1);
    // Aucun résultat courant tant qu'on n'a pas avancé : le nombre seul.
    h.get_by_label(&anonymiseur::ui::state::toasts::count_label(
        total,
        "résultat",
        "résultats",
    ));
    h.get_by_label(NEXT_RESULT).click();
    h.run();
    assert!(h.state().anonymize.review.found.is_some());
    h.get_by_label(&format!("1 sur {total}"));
}

#[test]
fn bilan_les_changements_en_deux_colonnes_si_la_largeur_le_permet() {
    let _rendu = rendu();
    let setup = |app: &mut AnonApp| {
        analyze_these(app, &BILAN);
        assess_now(app);
        let settings = app.assess_settings();
        let assessed = app.anonymize.assessment(&settings).cloned().unwrap();
        for v in bilan::subjects(&app.anonymize, &assessed) {
            app.anonymize
                .bilan
                .toggle_detail(&v.subject, DetailPart::Changes(0));
        }
        app.workspace.enter(Step::Bilan);
    };
    for (w, columns) in [(1280.0, 2), (900.0, 1)] {
        let mut h = app(w, 2400.0, setup);
        h.run();
        let st = &h.state().anonymize;
        let assessed = st.bilan.latest.clone().unwrap();
        let views = bilan::subjects(st, &assessed);
        let list = views
            .iter()
            .flat_map(|v| v.fixes.iter())
            .find_map(|(fix, _)| bilan::fix_changes(st, fix))
            .expect("des changements");
        assert!(list.lines() > bilan::CHANGES_ONE_COLUMN_MAX, "{list:?}");
        // Tout est à l'écran, sans « et N autres », avec un titre par type.
        assert!(all_texts(&h).iter().all(|t| !t.contains(" autres")));
        for g in &list.groups {
            h.get_by_label(&g.label);
        }
        let lefts: std::collections::BTreeSet<i32> = list
            .changes()
            .map(|(from, to)| {
                h.get_all_by_label(&format!("{from} → {}", bilan::shown_form(to)))
                    .next()
                    .unwrap()
                    .rect()
                    .min
                    .x as i32
            })
            .collect();
        assert_eq!(lefts.len(), columns, "{w} : {lefts:?}");
    }
}

#[test]
fn documents_et_file_en_fenetre_etroite() {
    let _rendu = rendu();
    // 900 × 650 : deux colonnes, la file en panneau repliable ; 800 : une
    // colonne, le document se choisit en haut.
    let mut h = app(900.0, 650.0, analyze);
    h.run();
    let doc = h.get_by_label_contains("contrat-prestation.docx, ").rect();
    let paper = h.get_by_label("Rechercher dans le document").rect();
    assert!(doc.max.x < paper.min.x, "documents à gauche du texte");
    // Chevrons nommés « Déplier », « Replier » (lot 6, plan 6.6).
    h.get_by_label("Déplier").click();
    h.run();
    assert!(h.state().anonymize.review.queue_open);
    h.get_by_label("Replier");
    let mut h = app(800.0, 650.0, analyze);
    h.run();
    h.get_by_label_contains("Document : ");
    assert!(
        h.query_by_label_contains("contrat-prestation.docx, ")
            .is_none()
    );
    h.get_by_label("Déplier");
    h.get_by_label("Rechercher dans le document");
}

// --- Bilan, envoi, réponse (lot 8) -------------------------------------------

use anon_core::{Handler, Verdict};
use anonymiseur::ui::state::bilan::says_anonymous;
use anonymiseur::ui::state::history::Action as HistoryAction;

/// Verdict de l'évaluation à jour, s'il y en a une.
fn verdict(h: &Harness<'_, AnonApp>) -> Option<Verdict> {
    let st = h.state();
    st.anonymize
        .assessment(&st.assess_settings())
        .map(|a| a.assessment.verdict)
}

#[test]
fn la_barre_de_verification_parle_de_la_verification_et_pas_du_bilan() {
    let _rendu = rendu();
    let mut h = app(1280.0, 800.0, |app| analyze_these(app, &BILAN));
    h.run();
    assert_eq!(h.state().workspace.step, Step::Verify);
    // « 5 valeurs à vérifier · 94 masquées » : à vérifier d'abord, masquées ensuite.
    let st = &h.state().anonymize;
    let (pending, masked) = (st.undecided_count(), st.selected_count());
    assert!(
        pending > 0 && masked > 1,
        "{pending} à vérifier, {masked} masquées"
    );
    let summary = format!("{pending} valeurs à vérifier · {masked} masquées");
    assert_eq!(st.review_summary(), summary);
    h.get_by_label(&summary);
    for t in all_texts(&h) {
        assert!(
            !t.starts_with("Bilan :") && !t.contains("reconnaissable"),
            "le bilan n'est pas annoncé pendant la vérification : « {t} »"
        );
    }
    // Plus rien à décider : « Tout est vérifié · 94 valeurs masquées ».
    let session = h.state().session.clone();
    let ids: Vec<usize> = h
        .state()
        .anonymize
        .analysis
        .as_ref()
        .unwrap()
        .candidates
        .iter()
        .filter(|c| needs_confirmation(c))
        .map(|c| c.id)
        .collect();
    for id in ids {
        h.state_mut().anonymize.decide(id, true, &session);
    }
    h.run();
    let masked = h.state().anonymize.selected_count();
    h.get_by_label(&format!("Tout est vérifié · {masked} valeurs masquées"));
    h.get_by_label("Voir le bilan").click();
    h.run();
    assert_eq!(h.state().workspace.step, Step::Bilan);
}

#[test]
fn la_file_a_decider_montre_un_seul_compteur() {
    let _rendu = rendu();
    // Un seul document : « 2 restantes ».
    let mut h = app(1280.0, 800.0, |app| analyze_these(app, &["notes.txt"]));
    h.run();
    let n = h.state().anonymize.undecided_count();
    // Édition complète : au moins deux valeurs à décider. Lite (sans IA de
    // noms) : « gérant » seul, d'où « 1 restante ».
    assert!(n >= if cfg!(feature = "ia") { 2 } else { 1 }, "{n}");
    let remaining = if n == 1 {
        "1 restante".to_owned()
    } else {
        format!("{n} restantes")
    };
    h.get_by_label(&remaining);
    assert!(
        all_texts(&h)
            .iter()
            .all(|t| !t.contains(" dans ce document"))
    );
    assert!(
        all_texts(&h)
            .iter()
            .all(|t| t != &format!("0 / {n}") && !t.ends_with(&format!(" / {n}"))),
        "ni « 0 / {n} » ni un second compteur"
    );
    // Deux documents : « 2 dans ce document · 5 en tout ».
    let mut h = app(1280.0, 800.0, |app| {
        analyze_these(app, &["notes.txt", "planning.ods"]);
        app.anonymize.select_document(0);
    });
    h.run();
    let st = &h.state().anonymize;
    let here = st.remaining_in(&st.review_document_name().unwrap());
    let all = st.undecided_count();
    assert!(all > here, "{here} / {all}");
    let counter = format!("{here} dans ce document · {all} en tout");
    assert_eq!(st.queue_counter(), counter);
    h.get_by_label(&counter);
    // En fenêtre étroite, le panneau, replié ou déplié, dit « 5 à décider »
    // (tout le dossier) ; le détail est en infobulle.
    let mut h = app(900.0, 700.0, |app| {
        analyze_these(app, &["notes.txt", "planning.ods"]);
        app.anonymize.select_document(0);
    });
    h.run();
    h.get_by_label(&format!("{all} à décider"));
    let mut h = app(900.0, 700.0, |app| {
        analyze_these(app, &["notes.txt", "planning.ods"]);
        app.anonymize.select_document(0);
        app.anonymize.review.queue_open = true;
    });
    h.run();
    h.get_by_label(&format!("{all} à décider"));
}

#[test]
fn bilan_appliquer_annuler_tout_corriger() {
    let _rendu = rendu();
    let mut h = app(1280.0, 2400.0, |app| {
        analyze_these(app, &BILAN);
        app.workspace.enter(Step::Bilan);
    });
    h.run();
    let before = verdict(&h).unwrap();
    assert!(!matches!(before, Verdict::Anonymous), "{before:?}");
    // Trois vérifications, une ligne chacune, dites en questions.
    h.get_by_label("Trois vérifications");
    for c in [
        "Reconnaître quelqu’un",
        "Relier à d’autres fichiers",
        "Deviner une information",
    ] {
        h.get_by_label(c);
    }
    // Les petits groupes du tableau, corrigés par la même correction, ne font
    // qu'un point : « patients.xlsx · Patients (N lignes) », jamais « groupe ».
    assert_eq!(
        h.get_all_by_label_contains("patients.xlsx · Patients (")
            .count(),
        1
    );
    // Plan 7.6 : un seul mot, « reconnaissable ».
    h.get_by_label("RECONNAISSABLE");
    // Appliquer la correction conseillée du premier point.
    h.get_all_by_label_contains("Appliquer : ")
        .next()
        .unwrap()
        .click();
    h.run();
    assert_eq!(
        h.state().anonymize.history.next_undo(),
        Some(HistoryAction::Fix)
    );
    assert!(
        h.state()
            .toasts
            .texts()
            .iter()
            .any(|t| t.starts_with("Correction appliquée")),
        "{:?}",
        h.state().toasts.texts()
    );
    assert!(verdict(&h).is_some(), "évaluation refaite aussitôt");
    // Ctrl+Z : la correction est défaite par l'annulation du moteur.
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run();
    assert!(
        h.state()
            .toasts
            .texts()
            .contains(&"Annulé : correction appliquée.")
    );
    assert_eq!(verdict(&h), Some(before));
    assert!(!h.state().anonymize.can_undo());
    // « Tout corriger » : plus personne de reconnaissable ; une annulation.
    h.get_by_label("Tout corriger").click();
    h.run();
    assert_eq!(verdict(&h), Some(Verdict::Anonymous));
    assert!(
        h.get_all_by_label_contains("Aucune personne reconnaissable pour ce destinataire")
            .count()
            >= 1
    );
    // Le Bilan ne redemande plus le destinataire : il le rappelle, et « Changer »
    // ouvre le panneau de la puce, où il se choisit. Il relance l'évaluation.
    assert!(
        h.query_by_role_and_label(Role::ComboBox, "Destinataire")
            .is_none()
    );
    h.get_by_label_contains("Destinataire : Assistant IA grand public");
    h.get_by_label("Changer le destinataire").click();
    h.run();
    h.get_by_label("Publication").click();
    h.run();
    h.get_by_label_contains("Destinataire : Publication");
    let st = h.state();
    assert_eq!(st.workspace.recipient, anon_core::Recipient::Publication);
    let a = st.anonymize.assessment(&st.assess_settings()).unwrap();
    assert_eq!(
        a.assessment.settings.recipient,
        anon_core::Recipient::Publication
    );
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run();
    assert_eq!(verdict(&h), Some(before), "une seule annulation");
}

#[test]
fn questions_de_contexte_reportees_dans_la_fiche() {
    let _rendu = rendu();
    let save = out_dir("fiche");
    let platform = NullPlatform {
        save_to: Some(save.clone()),
        ..NullPlatform::default()
    };
    let dir = out_dir("fiche-envoi");
    let mut h = app_with(1280.0, 2400.0, platform, move |app| {
        anonymize_these(app, dir.clone(), &["notes.txt"]);
        app.workspace.enter(Step::Bilan);
    });
    h.run();
    // Les questions de contexte sont repliées sous « Préciser le contexte ».
    assert!(h.query_by_label("Justification de vos réponses").is_none());
    h.get_by_label("Préciser le contexte (facultatif)").click();
    h.run();
    // « Le document sera-t-il publié ? » : Non.
    let no = h.get_all_by_label("Non").nth(1).unwrap();
    no.click();
    h.run();
    assert_eq!(h.state().anonymize.bilan.answers.published, Some(false));
    h.get_by_label("Justification de vos réponses");
    // Fiche, à l'écran Envoyé (fichiers enregistrés), repliée : Markdown, à
    // l'endroit choisi.
    h.state_mut().anonymize.bilan.fiche.legal_basis = "Intérêt légitime".into();
    h.state_mut().workspace.enter(Step::Send);
    h.run();
    assert!(h.query_by_label("Enregistrer la fiche").is_none());
    h.get_by_label(anonymiseur::ui::screens::send::FICHE_TITLE)
        .click();
    h.run();
    h.get_by_label("Enregistrer la fiche").click();
    h.run();
    let fiche = std::fs::read_dir(&save)
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| p.extension().is_some_and(|e| e == "md"))
        .expect("fiche enregistrée");
    let md = std::fs::read_to_string(&fiche).unwrap();
    assert!(md.contains("Approche contextuelle"), "{md}");
    assert!(md.contains("Le document sera-t-il publié ? non"));
    assert!(md.contains("Base légale : Intérêt légitime"));
    assert!(file_name(&fiche).starts_with("fiche-evaluation-"));
    assert!(!says_anonymous(&file_name(&fiche)));
}

#[test]
fn trousseau_retenir_rouvrir_sans_mot_de_passe_detruire() {
    let _rendu = rendu();
    let dir = out_dir("trousseau");
    let keys = dir.join("Clés");
    let platform = NullPlatform {
        keys: Some(keys.clone()),
        ..NullPlatform::default()
    };
    let mut h = app_with(1280.0, 2400.0, platform, |app| {
        analyze_these(app, &["notes.txt"]);
        app.anonymize.out_dir = Some(dir.join("Anonymisés"));
    });
    h.run();
    // Envoyer : phrase proposée, « Retenir sur cet ordinateur » déjà choisi :
    // rien à noter, rien à cocher.
    step_tab(&h, "Envoyer").click();
    h.run();
    assert!(h.state().anonymize.protect.uses_generated());
    assert!(h.state().anonymize.protect.remember);
    h.get_by_label("Masquer et enregistrer").click();
    h.run();
    let report = h.state().anonymize.report.clone().unwrap();
    assert_eq!(report.remembered, Some(Ok(())));
    let map = report.map_path.clone().unwrap();
    let id = report.key_id.clone().unwrap();
    assert!(h.state().keychain().unwrap().recall(&id).unwrap().is_some());

    // Fermer le dossier : la clé en mémoire est oubliée ; déposée, elle se
    // rouvre sans mot de passe (trousseau simulé).
    close_dossier(&mut h);
    assert!(!h.state().deanonymize.has_key());
    h.input_mut()
        .dropped_files
        .push(Arc::new(Dropped(map.clone())));
    h.run();
    assert_eq!(h.state().workspace.step, Step::Response);
    assert!(
        h.state().deanonymize.is_unlocked(),
        "ouverte sans mot de passe"
    );
    assert!(h.query_by_label("Mot de passe de la clé").is_none());

    // Détruire : confirmation, fichier supprimé, mot de passe oublié.
    h.get_by_label("Détruire la clé").click();
    h.run();
    assert!(map.exists(), "rien n'est détruit avant la confirmation");
    h.get_by_label("Confirmer la destruction de la clé").click();
    h.run();
    assert!(!map.exists());
    assert!(h.state().keychain().unwrap().recall(&id).unwrap().is_none());
    assert!(h.state().deanonymize.destroyed);
    h.get_by_label_contains("Vos documents d’origine restent des données personnelles");
}

#[test]
fn mot_de_passe_saisi_et_retenu_a_l_ouverture() {
    let _rendu = rendu();
    // Une clé sans mot de passe retenu : il est demandé, avec « Retenir sur
    // cet ordinateur » ; la fois suivante, plus rien n'est demandé.
    let dir = out_dir("retenir-a-l-ouverture");
    let mut h = app(1280.0, 1600.0, |app| anonymize_all(app, dir.clone()));
    h.run();
    let map = h
        .state()
        .anonymize
        .report
        .clone()
        .unwrap()
        .map_path
        .unwrap();
    close_dossier(&mut h);
    h.input_mut()
        .dropped_files
        .push(Arc::new(Dropped(map.clone())));
    h.run();
    assert!(!h.state().deanonymize.is_unlocked());
    tab_to_field(
        &mut h,
        field_id(anonymiseur::ui::screens::response::PASSWORD_FIELD),
        4,
    );
    h.event(egui::Event::Text(PASSWORD.into()));
    h.run();
    h.get_by_label("Retenir sur cet ordinateur").click();
    h.run();
    h.get_by_label("Ouvrir la clé").click();
    h.run();
    assert!(h.state().deanonymize.is_unlocked());
    assert!(
        h.state()
            .toasts
            .texts()
            .contains(&"Clé ouverte. Mot de passe retenu sur cet ordinateur.")
    );
    close_dossier(&mut h);
    h.input_mut().dropped_files.push(Arc::new(Dropped(map)));
    h.run();
    assert!(
        h.state().deanonymize.is_unlocked(),
        "retenu : ouverte d'emblée"
    );
}

#[test]
fn reponse_exportee_en_md_et_docx() {
    let _rendu = rendu();
    let save = out_dir("export-reponse");
    let platform = NullPlatform {
        save_to: Some(save.clone()),
        ..NullPlatform::default()
    };
    let mut h = app_with(1280.0, 1600.0, platform, |app| {
        anonymize_all(app, out_dir("export-reponse-envoi"));
        app.workspace.enter(Step::Response);
        let engine = app.engine.clone().unwrap();
        app.deanonymize.pasted = std::fs::read_to_string(exemple("reponse-ia-exemple.md")).unwrap();
        app.deanonymize
            .restore_text_marked(|t, s| engine.restore_text_marked(t, s))
            .unwrap();
    });
    h.run();
    assert!(!h.state().deanonymize.restored_marks.is_empty());
    // Plan 7.8 : un seul bouton « Enregistrer », et son menu.
    h.get_by_label("Enregistrer la réponse restaurée").click();
    h.run();
    h.get_by_label("Texte Markdown (.md)").click();
    h.run();
    h.get_by_label("Enregistrer la réponse restaurée").click();
    h.run();
    h.get_by_label("Document Word (.docx)").click();
    h.run();
    h.get_by_label("Enregistrer la réponse restaurée").click();
    h.run();
    h.get_by_label("Document OpenDocument (.odt)").click();
    h.run();
    let (text, _) = h.state().deanonymize.text_result.clone().unwrap();
    let md = std::fs::read_to_string(save.join("reponse-restauree.md")).unwrap();
    assert_eq!(md, text);
    // Word et OpenDocument : la mise en forme Markdown est appliquée (plan 9.4),
    // le titre perd son « # », le gras ses astérisques.
    let first = text.lines().find(|l| !l.trim().is_empty()).unwrap();
    let title = text.lines().find(|l| l.starts_with("# ")).unwrap();
    for (name, handler) in [
        (
            "reponse-restauree.docx",
            &anon_office::DocxHandler as &dyn Handler,
        ),
        ("reponse-restauree.odt", &anon_office::OdfHandler),
    ] {
        let bytes = std::fs::read(save.join(name)).unwrap();
        let blocks = handler.extract(&bytes).unwrap().blocks;
        assert!(
            blocks.iter().any(|b| b.text == first.trim_end()),
            "{name} : {first}"
        );
        assert!(
            blocks
                .iter()
                .any(|b| b.text == title.trim_start_matches("# ").trim_end()),
            "{name} : titre"
        );
        assert!(
            !blocks.iter().any(|b| b.text.contains("**")),
            "{name} : gras"
        );
    }
}

/// Écrans où l'évaluation ne conclut pas à l'anonymat (invariant 9).
fn not_anonymous_screens() -> Vec<(&'static str, Setup)> {
    let mut screens = every_screen();
    screens.push((
        "bilan, tableau",
        Box::new(|app: &mut AnonApp| {
            analyze_these(app, &BILAN);
            app.anonymize.bilan.guesses_open = true;
            app.workspace.enter(Step::Bilan);
        }),
    ));
    screens.push((
        "envoyer sans clé",
        Box::new(|app: &mut AnonApp| {
            analyze_these(app, &BILAN);
            app.workspace.goal = Goal::Anonymize;
            app.anonymize.apply_goal(Goal::Anonymize);
            app.workspace.enter(Step::Send);
        }),
    ));
    screens.push((
        "envoyé sans clé",
        Box::new(|app: &mut AnonApp| {
            analyze_these(app, &BILAN);
            app.workspace.goal = Goal::Anonymize;
            app.anonymize.apply_goal(Goal::Anonymize);
            assess_now(app);
            app.anonymize.protect.confirmed = true;
            app.anonymize.out_dir = Some(out_dir("invariant-sans-cle"));
            let mut job = app.anonymize.begin_anonymize().unwrap();
            job.plan.settings = app.assess_settings();
            let engine = app.engine.clone().unwrap();
            let report = anonymize_batch(
                &engine,
                &job.inputs,
                &job.analysis,
                &job.never,
                &job.masks,
                &mut app.session,
                &job.plan,
                None,
                &NoProgress,
            );
            app.anonymize
                .anonymize_done(report, job.inputs, job.analysis);
            app.workspace.enter(Step::Send);
        }),
    ));
    screens.push((
        "réponse, clé expirée",
        Box::new(|app: &mut AnonApp| {
            anonymize_these(app, out_dir("invariant-expiree"), &BILAN);
            app.workspace.enter(Step::Response);
            if let MapStatus::Unlocked { session, .. } = &mut app.deanonymize.map {
                session.keep_until = Some("2020-01-01".into());
            }
            app.deanonymize.destroy_confirm = true;
        }),
    ));
    screens
}

#[test]
fn anonyme_reserve_a_une_evaluation_qui_conclut() {
    let _rendu = rendu();
    // Invariant 9 : le mot « anonyme » (ou « anonymes », mot entier, toutes
    // casses) n'apparaît sur aucun écran tant que l'évaluation ne conclut pas
    // à l'anonymat. « Anonymiser définitivement », « anonymiser » et
    // « Anonymiseur » sont d'autres mots. Le contenu des documents est exclu.
    let mut checked = Vec::new();
    for (screen, setup) in not_anonymous_screens() {
        let mut h = app(1280.0, 2400.0, setup);
        h.run();
        let st = h.state();
        let anonymous = st
            .anonymize
            .assessment(&st.assess_settings())
            .is_some_and(|a| a.assessment.is_anonymous());
        if anonymous {
            // Le mot y est permis : l'évaluation conclut à l'anonymat.
            continue;
        }
        checked.push(screen);
        let mut content: Vec<String> = vec![st.deanonymize.pasted.to_lowercase()];
        if let Some((t, _)) = &st.deanonymize.text_result {
            content.push(t.to_lowercase());
        }
        if let Some(a) = &st.anonymize.analysis {
            for c in &a.candidates {
                content.push(c.value.to_lowercase());
                content.push(c.context.to_lowercase());
            }
        }
        content.retain(|c| c.chars().count() >= 4);
        for text in all_texts(&h) {
            let lower = text.to_lowercase();
            if content.iter().any(|c| lower.contains(c.as_str())) {
                continue;
            }
            assert!(!says_anonymous(&text), "{screen} : « {text} »");
        }
    }
    for screen in [
        "bilan, tableau",
        "envoyer sans clé",
        "envoyé sans clé",
        "réponse, clé expirée",
    ] {
        assert!(checked.contains(&screen), "{screen} : écran non vérifié");
    }
    // Contre-épreuve : après « Tout corriger », l'objectif « Anonymiser
    // définitivement » annonce le suffixe « _anonyme ».
    let mut h = app(1280.0, 2400.0, |app| {
        analyze_these(app, &BILAN);
        app.workspace.goal = Goal::Anonymize;
        app.anonymize.apply_goal(Goal::Anonymize);
        fix_all(app);
        app.workspace.enter(Step::Bilan);
    });
    h.run();
    assert_eq!(verdict(&h), Some(Verdict::Anonymous));
    assert!(all_texts(&h).iter().any(|t| says_anonymous(t)));
}

#[test]
fn controles_alignes_bilan_envoi_reponse() {
    let _rendu = rendu();
    use anonymiseur::ui::theme::CONTROL_SM;
    // Bilan : correction conseillée, « Appliquer » et « Autre » sur une ligne.
    let mut h = app(1280.0, 2400.0, |app| {
        analyze_these(app, &BILAN);
        app.workspace.enter(Step::Bilan);
    });
    h.run();
    let apply = h
        .get_all_by_label_contains("Appliquer : ")
        .next()
        .unwrap()
        .rect();
    assert_eq!(apply.height(), CONTROL_SM);
    if let Some(other) = h
        .query_all_by_label_contains("Autres corrections, point 1")
        .next()
    {
        assert_aligned(
            "Bilan, correction",
            &[
                ("Appliquer".to_owned(), apply),
                ("Autre".to_owned(), other.rect()),
            ],
        );
    }
    // Des corrections restent à appliquer : « Tout corriger » est l'action
    // principale de la barre d'action, « Continuer sans corriger » le bouton
    // secondaire ; « Continuer » n'est pas proposé.
    assert!(h.query_by_label("Continuer").is_none());
    assert_aligned(
        "Bilan, barre d'action",
        &rects(&h, &["Retour", "Continuer sans corriger", "Tout corriger"]),
    );
    // Envoyer, phrase à noter : « Copier », « Générer une autre » et le lien
    // vers un mot de passe choisi sur une ligne.
    let mut h = app(1280.0, 2400.0, |app| {
        analyze_these(app, &["notes.txt"]);
        ready_to_send(app);
        app.anonymize.protect.choose_remember(false);
        app.workspace.enter(Step::Send);
    });
    h.run();
    let row = rects(
        &h,
        &[
            "Copier",
            "Générer une autre",
            "Choisir votre propre mot de passe",
        ],
    );
    assert_eq!(row[0].1.height(), CONTROL_SM);
    assert_aligned("Envoyer, phrase de passe", &row);
    // Fiche d'évaluation : à l'écran Envoyé, dépliée.
    let mut h = app(1280.0, 2400.0, |app| {
        anonymize_all(app, out_dir("alignement-fiche"));
        app.anonymize.bilan.fiche_open = true;
    });
    h.run();
    assert_eq!(
        h.get_by_label("Enregistrer la fiche").rect().height(),
        CONTROL_SM
    );
    // Réponse : « Enregistrer » sur la ligne du titre, à la hauteur de
    // « Coller ».
    let mut h = app(1280.0, 800.0, |app| {
        anonymize_all(app, out_dir("alignement-reponse"));
        app.workspace.enter(Step::Response);
    });
    h.run();
    let row = rects(&h, &["Coller", "Enregistrer la réponse restaurée"]);
    assert_eq!(row[1].1.height(), CONTROL_SM);
    assert_aligned("Réponse, exports", &row);
}

#[test]
fn titres_de_la_reponse_sans_chevauchement() {
    let _rendu = rendu();
    use anonymiseur::ui::theme::CONTROL_SM;
    // Titres des deux colonnes et leurs boutons : sur une ligne, sans se
    // chevaucher, en 1280 × 800 comme dans la fenêtre la plus étroite (plan
    // 7.8 : un seul « Enregistrer », en entier, au lieu de « .md » et
    // « .docx » réduits à deux icônes identiques).
    for (w, hh) in [(1280.0, 800.0), (900.0, 650.0)] {
        let mut h = app(w, hh, |app| {
            anonymize_all(app, out_dir("titres-reponse"));
            app.workspace.enter(Step::Response);
        });
        h.run();
        let screen = format!("Réponse, {w} × {hh}");
        for (title, buttons) in [
            ("Réponse de l’IA", &["Coller"][..]),
            (
                "Réponse restaurée",
                &["Enregistrer la réponse restaurée"][..],
            ),
        ] {
            let t = h.get_by_label(title).rect();
            let row = rects(&h, buttons);
            for (name, r) in &row {
                assert!(
                    !t.intersects(*r),
                    "{screen} : « {title} » chevauche « {name} »"
                );
                assert!(r.max.x <= w, "{screen} : « {name} » sort de la fenêtre");
                assert_centered(&screen, name, *r, title, t);
            }
            assert_aligned(&screen, &row);
            // Les boutons ne se chevauchent pas entre eux.
            for (i, (a, ra)) in row.iter().enumerate() {
                for (b, rb) in row.iter().skip(i + 1) {
                    assert!(!ra.intersects(*rb), "{screen} : « {a} » sur « {b} »");
                }
            }
        }
        let save = h.get_by_label("Enregistrer la réponse restaurée").rect();
        assert_eq!(save.height(), CONTROL_SM);
        assert!(
            save.width() > save.height(),
            "{screen} : « Enregistrer » en entier"
        );
    }
}

// --- Presse-papiers express -------------------------------------------------

/// Texte copié des instantanés : des valeurs sûres et « Léo » (liste
/// « toujours masquer », valeur courte), à décider.
const COPIE: &str = "Bonjour,\n\
    Jean Dupont confirme le rendez-vous avec Léo, joignable au 06 12 34 56 78.\n\
    Écrire à claire.martin@example.com pour la suite.\n\
    Léo passera au bureau de Nautilus Pacifique SARL jeudi.";

/// Vérification du texte [`COPIE`], avec une session neuve.
fn express_review() -> ExpressReview {
    let (engine, _) = engine();
    let mut st = AnonymizeState::default();
    st.always = vec![("Léo".into(), EntityKind::Personne)];
    let prepared = express::prepare(
        &engine,
        MaskRequest {
            text: COPIE.into(),
            base: Session::new(),
            options: st.analyze_options(),
            known: KnownDecisions::default(),
        },
    );
    ExpressReview::new(prepared)
}

/// Fenêtre du presse-papiers rendue seule, à sa taille (plus la marge de 8 px
/// du banc d'essai), au thème choisi.
fn express_window<S: 'static>(
    size: [f32; 2],
    choice: ThemeChoice,
    state: S,
    mut add: impl FnMut(&mut egui::Ui, &mut S) + 'static,
) -> Harness<'static, (bool, S)> {
    let mut h = Harness::builder()
        .with_size([size[0] + 16.0, size[1] + 16.0])
        .with_pixels_per_point(1.0)
        .with_max_steps(MAX_STEPS)
        .build_ui_state(
            move |ui, (ready, st): &mut (bool, S)| {
                if !*ready {
                    theme::install(ui.ctx(), choice);
                    *ready = true;
                    ui.ctx().request_repaint();
                    return;
                }
                theme::sync(ui);
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(size[0], size[1]), egui::Sense::hover());
                ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| add(ui, st));
            },
            (false, state),
        );
    h.run();
    h
}

fn notice_window(
    choice: ThemeChoice,
    kind: ToastKind,
    text: &str,
) -> Harness<'static, (bool, Notice)> {
    let notice = Notice {
        kind,
        text: text.into(),
        since: 0.0,
    };
    express_window(express_screen::NOTICE_SIZE, choice, notice, |ui, n| {
        express_screen::notification(ui, n);
    })
}

fn review_window(choice: ThemeChoice) -> Harness<'static, (bool, ExpressReview)> {
    express_window(
        express_screen::REVIEW_SIZE,
        choice,
        express_review(),
        |ui, r| {
            let _ = express_screen::review(ui, r);
        },
    )
}

#[test]
fn presse_papiers_notification_et_verification() {
    let _rendu = rendu();
    let mut results = SnapshotResults::new();
    for (choice, suffix) in [(ThemeChoice::Light, ""), (ThemeChoice::Dark, "_sombre")] {
        let mut h = notice_window(choice, ToastKind::Success, &express::masked_notice(12));
        shot(&mut h, format!("presse_papiers_notification{suffix}"));
        results.extend_harness(&mut h);
        let mut h = notice_window(
            choice,
            ToastKind::Warning,
            &express::restored_notice(9, &["[PERSONNE_9]".to_owned()]),
        );
        shot(
            &mut h,
            format!("presse_papiers_notification_inconnue{suffix}"),
        );
        results.extend_harness(&mut h);
        let mut h = review_window(choice);
        shot(&mut h, format!("presse_papiers_verification{suffix}"));
        results.extend_harness(&mut h);
    }
    results.unwrap();
}

#[test]
fn presse_papiers_hauteur_des_controles_et_contraste() {
    let _rendu = rendu();
    use anonymiseur::ui::theme::{AA_LARGE, AA_TEXT, CONTROL_SM, contrast, palette, set_dark};
    let h = review_window(ThemeChoice::Light);
    for b in [
        "Masquer",
        "Laisser visible",
        "Suivante",
        "Précédente",
        "Annuler",
        express_screen::REPLACE,
    ] {
        assert_eq!(h.get_by_label(b).rect().height(), CONTROL_SM, "{b}");
    }
    let row: Vec<(String, egui::Rect)> = ["Annuler", express_screen::REPLACE]
        .iter()
        .map(|l| ((*l).to_owned(), h.get_by_label(l).rect()))
        .collect();
    assert_aligned("Vérification du presse-papiers", &row);
    // Texte et surlignages lisibles en clair et en sombre.
    for dark in [false, true] {
        set_dark(dark);
        let p = palette();
        for (name, fg, bg) in [
            ("texte de la notification", p.text, p.surface),
            ("en-tête de la notification", p.text_secondary, p.surface),
            ("texte copié", p.text, p.surface),
            ("résumé de la vérification", p.text_secondary, p.page),
            ("barre d'actions", p.text_secondary, p.surface),
        ] {
            assert!(contrast(fg, bg) >= AA_TEXT, "{name} (sombre : {dark})");
        }
        for mark in [Mark::Masked, Mark::Pending, Mark::Current] {
            let (fill, ink, line) = mark_style(mark);
            assert!(contrast(ink, fill) >= AA_TEXT, "{mark:?} (sombre : {dark})");
            assert!(line.width > 0.0);
        }
        for kind in [
            ToastKind::Success,
            ToastKind::Info,
            ToastKind::Warning,
            ToastKind::Error,
        ] {
            let (_, ink, _) = toast::style(kind);
            assert!(
                contrast(ink, p.surface) >= AA_LARGE,
                "{kind:?} (sombre : {dark})"
            );
        }
    }
    set_dark(false);
}

/// Application dont le presse-papiers et les raccourcis sont simulés.
fn express_app(
    width: f32,
    height: f32,
    setup: impl FnOnce(&mut AnonApp) + 'static,
) -> (Harness<'static, AnonApp>, MemoryClipboard, ScriptedHotkeys) {
    let clip = MemoryClipboard::default();
    let keys = ScriptedHotkeys::default();
    let (c, k) = (clip.clone(), keys.clone());
    let h = app(width, height, move |app| {
        setup(app);
        app.set_express_system(Box::new(c), Box::new(k));
    });
    (h, clip, keys)
}

/// Aucun toast ni notification ne contient de texte copié.
fn assert_no_content(h: &Harness<'_, AnonApp>, words: &[&str]) {
    let app = h.state();
    let notice = app.express.notice.as_ref().map(|n| n.text.clone());
    for t in app
        .toasts
        .texts()
        .into_iter()
        .map(str::to_owned)
        .chain(notice)
    {
        for w in words {
            assert!(!t.contains(w), "« {w} » dans « {t} »");
        }
    }
}

#[test]
fn presse_papiers_express_au_clavier() {
    let _rendu = rendu();
    let (mut h, clip, keys) = express_app(1280.0, 800.0, |app| {
        app.anonymize.always = vec![("Léo".into(), EntityKind::Personne)];
    });
    h.run();
    assert!(keys.is_enabled(), "raccourcis enregistrés au démarrage");
    let text = "Jean Dupont confirme le rendez-vous avec Léo.\nÉcrire à claire.martin@example.com.";
    let words = ["Dupont", "claire", "example.com", "Léo", "rendez-vous"];
    clip.set_text(text);
    keys.press(Action::Mask);
    h.run();
    // Une valeur à décider : vérification ouverte, presse-papiers inchangé.
    assert!(h.state().express.review.is_some());
    assert_eq!(clip.text().as_deref(), Some(text));
    assert!(clip.writes().is_empty());
    h.get_by_label(express_screen::REPLACE);
    // Ctrl+Alt+M de nouveau : la même vérification revient au premier plan.
    keys.press(Action::Mask);
    h.run();
    assert!(h.state().express.with_review(|r| r.current.is_some()) == Some(true));
    // S, P parcourent la file ; V laisse visible chaque valeur à décider ;
    // G, J et K ne font plus rien.
    let first = h.state().express.with_review(|r| r.current).flatten();
    for old in [egui::Key::G, egui::Key::J, egui::Key::K] {
        h.key_press(old);
        h.run();
        assert_eq!(
            h.state().express.with_review(|r| r.current).flatten(),
            first,
            "{old:?} ne fait plus rien"
        );
    }
    h.key_press(egui::Key::S);
    h.run();
    h.key_press(egui::Key::P);
    h.run();
    let back = h.state().express.with_review(|r| r.current).flatten();
    let len = h
        .state()
        .express
        .with_review(|r| r.queue().len())
        .unwrap_or(0);
    if len == 1 {
        assert_eq!(back, first);
    }
    for _ in 0..len {
        h.key_press(egui::Key::V);
        h.run();
    }
    assert_eq!(
        h.state()
            .express
            .with_review(|r| r.prepared.pending_count()),
        Some(0)
    );
    // Entrée : le presse-papiers est remplacé par le texte masqué.
    h.key_press(egui::Key::Enter);
    h.run();
    assert!(h.state().express.review.is_none());
    let masked = clip.text().unwrap();
    assert!(masked.contains("Léo"), "laissée visible");
    assert!(!masked.contains("Jean Dupont") && !masked.contains("claire.martin@example.com"));
    assert_eq!(clip.writes().last().map(|w| w.1), Some(false));
    let notice = h.state().express.notice.clone().unwrap();
    assert!(
        notice.text.ends_with("masquées, presse-papiers prêt"),
        "{}",
        notice.text
    );
    assert_no_content(&h, &words);
    // Sans dossier : clé « Presse-papiers » ouverte et document du dossier.
    {
        let app = h.state();
        assert_eq!(app.deanonymize.key_name(), Some(express::KEY_NAME));
        assert!(
            app.anonymize
                .document_names()
                .contains(&express::DOCUMENT_NAME.to_owned())
        );
        assert_eq!(app.workspace.screen, Screen::Folder);
        assert!(app.anonymize.analysis.is_some(), "document analysé");
    }
    // Restaurer : la réponse de l'IA copiée, avec une balise inventée.
    let answer = format!("{masked}\n[PERSONNE_99] est inventée.");
    clip.set_text(&answer);
    keys.press(Action::Restore);
    h.run();
    let restored = clip.text().unwrap();
    assert!(restored.starts_with(text), "texte d'origine rendu");
    assert!(
        restored.ends_with("[PERSONNE_99] est inventée."),
        "balise inconnue laissée"
    );
    assert_eq!(
        clip.writes().last().map(|w| w.1),
        Some(true),
        "vraies valeurs : sensibles"
    );
    let notice = h.state().express.notice.clone().unwrap();
    assert_eq!(notice.kind, ToastKind::Warning);
    assert!(
        notice.text.ends_with("· 1 inconnue : [PERSONNE_99]"),
        "{}",
        notice.text
    );
    assert_no_content(&h, &words);
    // Échap : vérification annulée, presse-papiers inchangé.
    h.state_mut().workspace.enter(Step::Response);
    clip.set_text("Léo rappellera.");
    keys.press(Action::Mask);
    h.run();
    assert!(h.state().express.review.is_some());
    let writes = clip.writes().len();
    h.key_press(egui::Key::Escape);
    h.run();
    assert!(h.state().express.review.is_none());
    assert_eq!(clip.writes().len(), writes);
    assert_eq!(clip.text().as_deref(), Some("Léo rappellera."));
    assert_eq!(
        h.state().express.notice.as_ref().map(|n| n.text.as_str()),
        Some(express::CANCELLED)
    );
}

#[test]
fn presse_papiers_avec_la_cle_du_dossier() {
    let _rendu = rendu();
    let (mut h, clip, keys) = express_app(1280.0, 800.0, |app| {
        anonymize_these(app, out_dir("express-dossier"), &["notes.txt"]);
        app.workspace.enter(Step::Response);
    });
    h.run();
    let key = h.state().deanonymize.session().cloned().unwrap();
    let dupont = key
        .entities
        .iter()
        .find(|e| e.value == "Jean Dupont" || e.variants.iter().any(|v| v == "Jean Dupont"))
        .map(|e| e.tag.to_string())
        .unwrap();
    clip.set_text("Merci à Jean Dupont pour son retour.");
    keys.press(Action::Mask);
    h.run();
    assert!(h.state().express.review.is_none(), "rien à décider");
    assert_eq!(
        clip.text().as_deref(),
        Some(format!("Merci à {dupont} pour son retour.").as_str()),
        "même balise que dans les fichiers du dossier"
    );
    assert_eq!(
        h.state().express.notice.as_ref().map(|n| n.text.clone()),
        Some(express::masked_notice(1))
    );
    // La clé reste celle du dossier (aucune valeur nouvelle), sous son nom.
    let after = h.state().deanonymize.session().cloned().unwrap();
    assert_eq!(after.entities, key.entities);
    assert_eq!(h.state().deanonymize.key_name(), Some(KEY_NAME));
    // Restauration avec la clé du dossier.
    clip.set_text(&format!("{dupont} a validé."));
    keys.press(Action::Restore);
    h.run();
    assert!(clip.text().unwrap().ends_with(" a validé."));
    assert!(!clip.text().unwrap().contains(&dupont));
    assert_eq!(
        h.state().express.notice.as_ref().map(|n| n.text.clone()),
        Some(express::restored_notice(1, &[]))
    );
}

#[test]
fn presse_papiers_vide_raccourci_pris_et_preference() {
    let _rendu = rendu();
    // Restaurer est déjà pris par une autre application.
    let (mut h, clip, keys) = express_app(1280.0, 800.0, |_| {});
    keys.take(Action::Restore);
    h.state_mut()
        .set_express_system(Box::new(clip.clone()), Box::new(keys.clone()));
    h.run();
    let taken = format!(
        "Raccourci {} déjà utilisé par une autre application",
        hotkeys::RESTORE.label()
    );
    let count = |h: &Harness<'_, AnonApp>| {
        h.state()
            .toasts
            .texts()
            .iter()
            .filter(|t| t.starts_with(&taken))
            .count()
    };
    assert_eq!(count(&h), 1, "signalé");
    // Une seconde fois (enregistrement refait) : pas de second toast.
    h.state_mut().toasts = Default::default();
    h.state_mut()
        .set_express_system(Box::new(clip.clone()), Box::new(keys.clone()));
    h.run();
    assert_eq!(count(&h), 0, "signalé une seule fois");
    // Presse-papiers vide ou sans texte.
    clip.set_empty();
    keys.press(Action::Mask);
    h.run();
    assert_eq!(
        h.state().express.notice.as_ref().map(|n| n.text.as_str()),
        Some(express::EMPTY)
    );
    assert!(clip.writes().is_empty());
    // Restaurer sans clé : impossible, dit pourquoi ; l'action reste dans la palette.
    clip.set_text("[PERSONNE_1] a validé.");
    h.state_mut().express_run(Action::Restore);
    assert!(
        h.state()
            .express
            .notice
            .as_ref()
            .is_some_and(|n| n.text.starts_with("Aucune clé ouverte"))
    );
    assert!(clip.writes().is_empty());
    let entries = h.state().palette_entries();
    let restore = entries
        .iter()
        .find(|e| e.label == "Restaurer le presse-papiers")
        .unwrap();
    assert!(restore.blocker.is_some());
    // Préférence désactivée depuis la palette : retenue, raccourcis retirés.
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::K);
    h.run();
    h.event(egui::Event::Text("desactiver raccourcis globaux".into()));
    h.run();
    h.key_press(egui::Key::Enter);
    h.run();
    assert!(!h.state().prefs.clipboard_hotkeys);
    assert!(!keys.is_enabled());
    clip.set_text("Écrire à claire.martin@example.com.");
    keys.press(Action::Mask);
    h.run();
    assert!(
        clip.writes().is_empty(),
        "raccourci retiré : rien ne se passe"
    );
    // L'action reste dans la palette, sans raccourci affiché.
    let entries = h.state().palette_entries();
    let mask = entries
        .iter()
        .find(|e| e.label == "Masquer le presse-papiers")
        .unwrap();
    assert!(mask.shortcut.is_none() && mask.enabled());
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::K);
    h.run();
    h.event(egui::Event::Text("masquer le presse-papiers".into()));
    h.run();
    h.key_press(egui::Key::Enter);
    h.run();
    let masked = clip.text().unwrap();
    assert!(
        masked.contains("[EMAIL_") && !masked.contains("example.com"),
        "masqué"
    );
    // Système qui refuse l'écriture : notification d'erreur, presse-papiers inchangé.
    clip.refuse_writes(true);
    clip.set_text("Écrire à paul.durand@example.com.");
    h.state_mut().express_run(Action::Mask);
    h.run();
    assert_eq!(
        h.state().express.notice.as_ref().map(|n| n.text.as_str()),
        Some(express::WRITE_FAILED)
    );
    assert_eq!(
        clip.text().as_deref(),
        Some("Écrire à paul.durand@example.com.")
    );
    assert_no_content(&h, &["claire", "paul", "durand", "example.com"]);
}

/// Édition complète seulement : la valeur lue seulement dans l'image
/// (« Atelier », sur la carte de visite) est repérée par l'IA de noms ; sans
/// elle, aucune valeur de l'image n'est à décider.
#[cfg(feature = "ia")]
#[test]
fn valeur_lue_seulement_dans_une_image_dit_le_fichier() {
    let _rendu = rendu();
    let mut h = app(1280.0, 800.0, |app| {
        analyze_these(app, &["carte-visite.png", "courrier-scanne.pdf"])
    });
    h.run();
    // Une valeur de la carte de visite n'a aucune occurrence dans le texte
    // d'un document : la carte de décision nomme le fichier.
    let lone = h
        .state()
        .anonymize
        .analysis
        .as_ref()
        .unwrap()
        .candidates
        .iter()
        .find(|c| c.occurrences == 0 && h.state().anonymize.is_undecided(c.id))
        .map(|c| c.id)
        .expect("une valeur à décider, lue seulement dans l'image");
    for _ in 0..h.state().anonymize.queue().len() {
        if h.state().anonymize.review.current == Some(lone) {
            break;
        }
        h.key_press(Key::S);
        h.run();
    }
    assert_eq!(h.state().anonymize.review.current, Some(lone));
    h.get_by_label_contains("dans carte-visite.png");
    assert!(
        all_texts(&h).iter().all(|t| !t.contains("0 fois")),
        "plus de « 0 fois dans le dossier »"
    );
    // La vue tableau dit aussi le fichier.
    h.state_mut().anonymize.review.mode = VerifyMode::Table;
    h.run();
    assert!(all_texts(&h).iter().all(|t| !t.contains("0 fois")));
}

#[test]
fn liste_masquees_depliee_laisse_la_carte_de_decision_entiere() {
    let _rendu = rendu();
    let mut h = app(1280.0, 800.0, |app| {
        analyze_these(app, &["notes.txt"]);
        app.anonymize.review.masked_open = true;
    });
    h.run();
    assert!(h.state().anonymize.review.current.is_some());
    // Les deux boutons de la carte sont entiers, au-dessus de la liste
    // « Masquées », qui défile dans sa propre zone.
    let toggle = h
        .get_all_by_label_contains("les valeurs masquées d’office")
        .next()
        .unwrap()
        .rect();
    for b in ["Masquer", "Laisser visible"] {
        let r = h.get_by_label(b).rect();
        assert!(
            r.max.y <= toggle.min.y,
            "« {b} » finit à y = {}, la liste « Masquées » commence à y = {}",
            r.max.y,
            toggle.min.y
        );
    }
    // La liste garde de la place : au moins deux lignes visibles (jusqu'à la
    // barre d'action, et son bouton « Accueil »).
    let action = h.get_by_label("Accueil").rect();
    assert!(
        action.min.y - toggle.max.y >= 80.0,
        "liste « Masquées » trop courte : {} px",
        action.min.y - toggle.max.y
    );
}

#[test]
fn verify_masked_list_open() {
    let _rendu = rendu();
    // Liste « Masquées » dépliée : la carte de décision reste entière.
    snap("dossier_1f_masquees_depliees", |app| {
        analyze_these(app, &["notes.txt"]);
        app.anonymize.review.masked_open = true;
    });
}

#[test]
fn touches_de_la_file_et_libelle_laisser_visible() {
    let _rendu = rendu();
    // Un document dont au moins deux valeurs sont à décider.
    let mut h = app(1280.0, 800.0, |app| analyze_these(app, &["planning.ods"]));
    h.run();
    let queue = h.state().anonymize.queue();
    assert!(queue.len() >= 2, "{} valeurs à décider", queue.len());
    let (first, second) = (queue[0], queue[1]);
    assert_eq!(h.state().anonymize.review.current, Some(first));
    let decided = h.state().anonymize.decided.len();
    // G, J et K ne font plus rien.
    for old in [Key::G, Key::J, Key::K] {
        h.key_press(old);
        h.run();
        assert_eq!(h.state().anonymize.review.current, Some(first), "{old:?}");
        assert_eq!(h.state().anonymize.decided.len(), decided, "{old:?}");
    }
    // S passe à la suivante, P revient à la précédente.
    h.key_press(Key::S);
    h.run();
    assert_eq!(h.state().anonymize.review.current, Some(second));
    h.key_press(Key::P);
    h.run();
    assert_eq!(h.state().anonymize.review.current, Some(first));
    // V laisse visible la valeur courante : elle est tranchée, non masquée.
    h.key_press(Key::V);
    h.run();
    assert!(!h.state().anonymize.is_undecided(first));
    assert!(!is_masked(&h, first));
    assert_eq!(h.state().anonymize.decided.len(), decided + 1);
    assert_eq!(h.state().anonymize.review.current, Some(second));
    // M masque la suivante.
    h.key_press(Key::M);
    h.run();
    assert!(is_masked(&h, second));
}

/// Aucun libellé « Garder » (ni « gardé », « gardée ») : « laisser visible ».
fn assert_no_garder<S>(h: &Harness<'_, S>, screen: &str) {
    for t in all_texts(h) {
        let lower = t.to_lowercase();
        assert!(
            !lower.contains("garder") && !lower.contains("gardé") && !lower.contains("gardée"),
            "{screen} : « {t} »"
        );
    }
}

#[test]
fn aucun_libelle_garder_dans_verifier_et_le_presse_papiers() {
    let _rendu = rendu();
    // Vérifier : trois colonnes (liste « Masquées » dépliée), deux colonnes,
    // une colonne, vue tableau.
    for (w, hh) in [(1280.0, 800.0), (1000.0, 700.0), (700.0, 700.0)] {
        let mut h = app(w, hh, |app| {
            analyze_these(app, &["notes.txt"]);
            app.anonymize.review.masked_open = true;
            app.anonymize.review.queue_open = true;
        });
        h.run();
        h.get_by_label("Laisser visible");
        assert_no_garder(&h, &format!("vérifier {w} × {hh}"));
    }
    let mut h = app(1280.0, 1600.0, |app| {
        analyze_these(app, &["notes.txt"]);
        app.anonymize.review.mode = VerifyMode::Table;
    });
    h.run();
    assert_no_garder(&h, "vérifier, vue tableau");
    // Fenêtre de vérification du presse-papiers, et le panneau F1.
    let h = review_window(ThemeChoice::Light);
    h.get_by_label("Laisser visible");
    assert_no_garder(&h, "presse-papiers");
    let mut h = app(1280.0, 800.0, |app| analyze_these(app, &["notes.txt"]));
    h.run();
    h.key_press(Key::F1);
    h.run();
    assert!(h.state().show_shortcuts);
    assert_no_garder(&h, "raccourcis");
}

#[test]
fn bilan_action_principale_tout_corriger_puis_continuer() {
    let _rendu = rendu();
    for goal in Goal::ALL {
        let goal = *goal;
        let mut h = app(1280.0, 800.0, move |app| {
            analyze_these(app, &BILAN);
            app.workspace.goal = goal;
            app.anonymize.apply_goal(goal);
            app.workspace.enter(Step::Bilan);
        });
        h.run();
        assert!(
            matches!(verdict(&h), Some(Verdict::Reidentifiable { .. })),
            "{goal:?} : {:?}",
            verdict(&h)
        );
        // Des corrections restent : « Tout corriger » est l'action principale,
        // « Continuer sans corriger » le bouton secondaire.
        h.get_by_label("Tout corriger");
        h.get_by_label("Continuer sans corriger");
        assert!(h.query_by_label("Continuer").is_none(), "{goal:?}");
        // Un seul message : le bandeau dit comment corriger, sans « vous pouvez
        // envoyer » ni « corrigez-les avant l'envoi ».
        let texts = all_texts(&h);
        assert!(
            texts
                .iter()
                .any(|t| t.contains("Tout corriger les rend moins précises")),
            "{goal:?}"
        );
        assert!(texts.iter().all(|t| !t.contains("avant l'envoi")));
        assert!(texts.iter().all(|t| !t.contains("Vous pouvez envoyer")));
        // Ctrl+Entrée applique les corrections, sans quitter le bilan.
        h.key_press_modifiers(Modifiers::COMMAND, Key::Enter);
        h.run();
        assert_eq!(h.state().workspace.step, Step::Bilan, "{goal:?}");
        assert_eq!(verdict(&h), Some(Verdict::Anonymous), "{goal:?}");
        assert_eq!(
            h.state().anonymize.history.next_undo(),
            Some(HistoryAction::FixAll)
        );
        // Plus rien à corriger : l'action principale redevient « Continuer ».
        h.get_by_label("Continuer");
        assert!(h.query_by_label("Tout corriger").is_none(), "{goal:?}");
        assert!(h.query_by_label("Continuer sans corriger").is_none());
        // Une seconde fois : l'étape Envoyer.
        h.key_press_modifiers(Modifiers::COMMAND, Key::Enter);
        h.run();
        assert_eq!(h.state().workspace.step, Step::Send, "{goal:?}");
    }
    // « Continuer sans corriger » passe à l'étape Envoyer sans rien appliquer.
    let mut h = app(1280.0, 800.0, |app| {
        analyze_these(app, &BILAN);
        app.workspace.enter(Step::Bilan);
    });
    h.run();
    h.get_by_label("Continuer sans corriger").click();
    h.run();
    assert_eq!(h.state().workspace.step, Step::Send);
    assert!(!h.state().anonymize.can_undo(), "aucune correction");
    // Le dossier déjà corrigé : « Continuer », comme avant.
    let mut h = app(1280.0, 800.0, |app| {
        analyze_these(app, &BILAN);
        fix_all(app);
        app.workspace.enter(Step::Bilan);
    });
    h.run();
    h.get_by_label("Continuer");
    assert!(h.query_by_label("Tout corriger").is_none());
}

#[test]
fn envoyer_retenir_par_defaut_ou_noter_la_phrase_de_passe() {
    let _rendu = rendu();
    let dir = out_dir("choix-phrase");
    let mut h = app(1280.0, 1600.0, |app| {
        analyze_these(app, &["notes.txt"]);
        app.anonymize.out_dir = Some(dir.join("Anonymisés"));
        app.anonymize.key_dir = Some(dir.join("Clés"));
        app.workspace.enter(Step::Send);
        app.anonymize.protect.propose_passphrase();
    });
    h.run();
    h.get_by_label("Comment voulez-vous rouvrir la clé plus tard ?");
    // Par défaut : « Retenir sur cet ordinateur », rien à noter ni à cocher.
    assert!(h.state().anonymize.protect.remember);
    h.get_by_label_contains("Retenir sur cet ordinateur. Recommandé");
    h.get_by_label_contains(
        "Noter la phrase de passe. Pour rouvrir la clé sur un autre ordinateur",
    );
    assert!(h.query_by_label("J’ai noté la phrase de passe").is_none());
    assert!(
        !h.get_by_label("Masquer et enregistrer")
            .accesskit_node()
            .is_disabled()
    );
    // La phrase reste consultable, discrètement.
    let phrase = h.state().anonymize.protect.password.clone();
    assert!(all_texts(&h).iter().all(|t| !t.contains(&phrase)));
    h.get_by_label("Afficher la phrase de passe").click();
    h.run();
    h.get_by_label(&phrase);
    // « Noter la phrase de passe » : la phrase en grand, la case obligatoire.
    h.get_by_label_contains(
        "Noter la phrase de passe. Pour rouvrir la clé sur un autre ordinateur",
    )
    .click();
    h.run();
    assert!(!h.state().anonymize.protect.remember);
    h.get_by_label(&phrase);
    h.get_by_label("Copier");
    h.get_by_label("Générer une autre");
    h.get_by_label("Choisir votre propre mot de passe");
    assert!(
        h.get_by_label("Masquer et enregistrer")
            .accesskit_node()
            .is_disabled(),
        "case non cochée : action principale désactivée"
    );
    h.get_by_label_contains("Cochez « J’ai noté la phrase de passe » pour continuer.");
    h.get_by_label("J’ai noté la phrase de passe").click();
    h.run();
    assert!(h.state().anonymize.protect.noted);
    assert!(
        !h.get_by_label("Masquer et enregistrer")
            .accesskit_node()
            .is_disabled(),
        "case cochée : action principale activée"
    );
    // Une autre phrase doit être notée de nouveau.
    h.get_by_label("Générer une autre").click();
    h.run();
    assert!(!h.state().anonymize.protect.noted);
    assert!(
        h.get_by_label("Masquer et enregistrer")
            .accesskit_node()
            .is_disabled()
    );
    // Retour à « Retenir sur cet ordinateur ».
    h.get_by_label_contains("Retenir sur cet ordinateur. Recommandé")
        .click();
    h.run();
    assert!(h.state().anonymize.protect.remember);
    assert!(
        !h.get_by_label("Masquer et enregistrer")
            .accesskit_node()
            .is_disabled()
    );
}

#[test]
fn send_key_remember() {
    let _rendu = rendu();
    // Les deux cartes, « Retenir sur cet ordinateur » choisie.
    snap("dossier_3e_envoyer_retenir", |app| {
        analyze(app);
        ready_to_send(app);
        app.workspace.enter(Step::Send);
    });
}

#[test]
fn send_key_note() {
    let _rendu = rendu();
    // « Noter la phrase de passe » choisie : la phrase en grand et la case.
    snap("dossier_3f_envoyer_noter", |app| {
        analyze(app);
        ready_to_send(app);
        app.anonymize.protect.choose_remember(false);
        app.workspace.enter(Step::Send);
    });
}

#[test]
fn confirmation_fermer_le_dossier() {
    let _rendu = rendu();
    snap("dossier_5_fermer_le_dossier", |app| {
        analyze(app);
        app.close_confirm = true;
    });
}

// --- Vocabulaire des mots simples (lot 3) ---------------------------------------

/// Action menée sur un écran déjà affiché (ouvrir un menu, par exemple).
type Act = Box<dyn Fn(&mut Harness<'static, AnonApp>)>;

/// Mots réservés aux infobulles, à la fiche d'évaluation et aux fichiers :
/// doctrine du CEPD (isolement, recoupement, déduction), jargon technique
/// (session, groupe, indiscernable), mot flou (consigne) et ancien nom de
/// « Laisser visible » (garder). Comparés mot entier, sans tenir compte de la
/// casse ni des accents composés (« l'isolement » contient « isolement »).
const MOTS_RESERVES: [&str; 21] = [
    "isolement",
    "isolements",
    "isolable",
    "isolables",
    "recoupement",
    "recoupements",
    "déduction",
    "déductions",
    "session",
    "sessions",
    "consigne",
    "consignes",
    "groupe",
    "groupes",
    "indiscernable",
    "indiscernables",
    "garder",
    "gardé",
    "gardée",
    "gardées",
    "gardés",
];

/// Mots réservés trouvés dans un libellé.
fn mots_reserves(text: &str) -> Vec<&'static str> {
    let lower = text.to_lowercase();
    let words: Vec<&str> = lower
        .split(|c: char| !c.is_alphabetic())
        .filter(|w| !w.is_empty())
        .collect();
    MOTS_RESERVES
        .iter()
        .copied()
        .filter(|m| words.contains(m))
        .collect()
}

/// Contenu des documents, en minuscules : valeurs détectées, extraits, texte
/// collé et réponse restaurée. Ce n'est pas du texte de l'interface : exclu.
fn document_content(st: &AnonApp) -> Vec<String> {
    let mut content: Vec<String> = vec![st.deanonymize.pasted.to_lowercase()];
    if let Some((t, _)) = &st.deanonymize.text_result {
        content.push(t.to_lowercase());
    }
    if let Some(a) = &st.anonymize.analysis {
        for c in &a.candidates {
            content.push(c.value.to_lowercase());
            content.push(c.context.to_lowercase());
        }
    }
    content.retain(|c| !c.trim().is_empty());
    content
}

/// Écrans du parcours dans l'état où les instantanés les montrent.
fn vocabulary_screens() -> Vec<(String, Setup, Option<Act>)> {
    let mut out: Vec<(String, Setup, Option<Act>)> = Vec::new();
    for (name, setup) in not_anonymous_screens() {
        out.push((name.to_owned(), setup, None));
    }
    let mut add = |name: &str, setup: Setup, act: Option<Act>| {
        out.push((name.to_owned(), setup, act));
    };
    add(
        "vérifier, tableau",
        Box::new(|app: &mut AnonApp| {
            analyze(app);
            app.anonymize.review.mode = VerifyMode::Table;
        }),
        None,
    );
    add(
        "vérifier, sélection",
        Box::new(|app: &mut AnonApp| {
            analyze_these(app, &["notes.txt"]);
            app.anonymize.review.queue_open = true;
            app.anonymize.sync_review(&app.session);
            app.anonymize.find_next("antenne", None);
        }),
        None,
    );
    add(
        "vérifier, listes dépliées",
        Box::new(|app: &mut AnonApp| {
            analyze_these(app, &["notes.txt"]);
            app.anonymize.always = vec![("Martinique".into(), EntityKind::Lieu)];
            app.anonymize.review.masked_open = true;
            app.anonymize.review.queue_open = true;
        }),
        None,
    );
    add(
        "bilan, corrigé",
        Box::new(|app: &mut AnonApp| {
            analyze_these(app, &BILAN);
            fix_all(app);
            app.workspace.enter(Step::Bilan);
        }),
        None,
    );
    add(
        "bilan, anonymiser définitivement",
        Box::new(|app: &mut AnonApp| {
            analyze_these(app, &BILAN);
            app.workspace.goal = Goal::Anonymize;
            app.anonymize.apply_goal(Goal::Anonymize);
            app.anonymize.bilan.guesses_open = true;
            app.workspace.enter(Step::Bilan);
        }),
        None,
    );
    add(
        "envoyer, retenir",
        Box::new(|app: &mut AnonApp| {
            analyze(app);
            ready_to_send(app);
            app.workspace.enter(Step::Send);
        }),
        None,
    );
    add(
        "envoyer, noter la phrase",
        Box::new(|app: &mut AnonApp| {
            analyze(app);
            ready_to_send(app);
            app.anonymize.protect.choose_remember(false);
            app.workspace.enter(Step::Send);
        }),
        None,
    );
    add(
        "réponse, clé verrouillée",
        Box::new(|app: &mut AnonApp| {
            app.add_paths(vec![PathBuf::from("C:/Dossiers/table_anonymiseur.anonmap")]);
            app.deanonymize
                .unlock_done(Err(anon_vault::VaultError::WrongPassword.to_string()));
        }),
        None,
    );
    add(
        "réponse, restaurée avec repérage",
        Box::new(|app: &mut AnonApp| {
            anonymize_all(app, out_dir("vocabulaire-reponse"));
            app.workspace.enter(Step::Response);
            let engine = app.engine.clone().unwrap();
            let d = &mut app.deanonymize;
            d.pasted = std::fs::read_to_string(exemple("reponse-ia-exemple.md")).unwrap();
            d.restore_text_marked(|t, s| engine.restore_text_marked(t, s))
                .unwrap();
        }),
        None,
    );
    add(
        "fermer le dossier",
        Box::new(|app: &mut AnonApp| {
            analyze(app);
            app.close_confirm = true;
        }),
        None,
    );
    // Écrans du lot 4 : panneau de la puce, réglages de la clé, fiche dépliée,
    // contexte du Bilan, destinataire changé depuis le Bilan.
    add(
        "puce du dossier, panneau ouvert",
        Box::new(|app: &mut AnonApp| analyze(app)),
        Some(Box::new(open_chip)),
    );
    add(
        "envoyer, réglages de la clé dépliés",
        Box::new(|app: &mut AnonApp| {
            analyze(app);
            ready_to_send(app);
            app.anonymize.protect.settings_open = true;
            app.workspace.enter(Step::Send);
        }),
        None,
    );
    add(
        "envoyé, fiche dépliée",
        Box::new(|app: &mut AnonApp| {
            anonymize_all(app, out_dir("vocabulaire-fiche"));
            app.anonymize.bilan.fiche_open = true;
        }),
        None,
    );
    add(
        "bilan, contexte déplié",
        Box::new(|app: &mut AnonApp| {
            analyze_these(app, &BILAN);
            app.anonymize.bilan.context_open = true;
            app.workspace.enter(Step::Bilan);
        }),
        None,
    );
    add(
        "bilan, panneau du destinataire",
        Box::new(|app: &mut AnonApp| {
            analyze_these(app, &BILAN);
            app.workspace.enter(Step::Bilan);
        }),
        Some(Box::new(|h: &mut Harness<'static, AnonApp>| {
            h.get_by_label("Changer le destinataire").click();
        })),
    );
    // Écrans du lot 5 : aperçu « Ce que l'IA verra », accueil avec l'objectif
    // « Anonymiser définitivement » choisi.
    add(
        "vérifier, aperçu",
        Box::new(|app: &mut AnonApp| {
            analyze_these(app, &["notes.txt"]);
            app.anonymize.sync_review(&app.session);
            app.anonymize.set_preview(true);
        }),
        None,
    );
    add(
        "accueil, objectif anonymiser",
        Box::new(|app: &mut AnonApp| {
            app.workspace.goal = Goal::Anonymize;
            app.anonymize.apply_goal(Goal::Anonymize);
        }),
        None,
    );
    // Écrans du lot 9 : bibliothèque de termes (proposition, conservée, fermée,
    // avec une copie exportée et une importation), « À propos », sur l'accueil :
    // le plafond ne compte que leurs propres contrôles. La fenêtre « Conserver
    // cette liste pour les prochaines fois ? » y est : « Ne pas conserver » a
    // remplacé « Seulement pour cette session », qui portait un mot réservé.
    add(
        "bibliothèque de termes, proposition",
        Box::new(|app: &mut AnonApp| {
            app.library.persistence = Persistence::Unasked;
            app.library.path =
                Some(PathBuf::from("C:/Documents/Anonymiseur").join(LIBRARY_FILE_NAME));
            app.library.asking = true;
        }),
        None,
    );
    add(
        "bibliothèque de termes",
        Box::new(|app: &mut AnonApp| {
            library_screen(app, Persistence::Stored);
        }),
        None,
    );
    add(
        "bibliothèque de termes, fermée",
        Box::new(|app: &mut AnonApp| {
            library_screen(app, Persistence::Locked);
        }),
        None,
    );
    add(
        "bibliothèque de termes, copie exportée",
        Box::new(|app: &mut AnonApp| {
            library_screen(app, Persistence::Stored);
            app.library.exported = Some(Exported {
                phrase: PHRASE.into(),
                file: LIBRARY_FILE_NAME.into(),
            });
        }),
        None,
    );
    add(
        "bibliothèque de termes, importation",
        Box::new(|app: &mut AnonApp| {
            library_screen(app, Persistence::Stored);
            app.library.import = Some(ImportDraft {
                path: PathBuf::from("C:/Partage").join(LIBRARY_FILE_NAME),
                file: LIBRARY_FILE_NAME.into(),
                phrase: String::new(),
                error: None,
            });
        }),
        None,
    );
    add(
        "à propos",
        Box::new(|app: &mut AnonApp| {
            app.about_open = true;
        }),
        None,
    );
    // Écrans du lot 10 : « Mes clés » (liste, confirmation de la destruction),
    // « À propos » avec les réglages d'organisation, bibliothèque commune
    // fermée ; sur l'accueil, comme ceux du lot 9.
    add(
        "envoyé, fiche et registre",
        Box::new(|app: &mut AnonApp| {
            anonymize_all(app, out_dir("vocabulaire-registre"));
            app.anonymize.bilan.fiche_open = true;
            app.anonymize.bilan.fiche.register = true;
        }),
        None,
    );
    add(
        "mes clés",
        Box::new(|app: &mut AnonApp| keys_screen(app, false)),
        None,
    );
    add(
        "mes clés, confirmation",
        Box::new(|app: &mut AnonApp| keys_screen(app, true)),
        None,
    );
    add(
        "à propos, organisation",
        Box::new(|app: &mut AnonApp| {
            app.apply_org(org_example());
            app.about_open = true;
        }),
        None,
    );
    add(
        "bibliothèque de termes, commune fermée",
        Box::new(|app: &mut AnonApp| {
            library_screen(app, Persistence::Stored);
            app.library.shared = Some(SharedLibrary {
                path: PathBuf::from("C:/Partage/Commune.anonlib"),
                status: SharedStatus::Locked,
                always: Vec::new(),
                never: Vec::new(),
                phrase: String::new(),
                error: None,
            });
        }),
        None,
    );
    out
}

/// Panneau « Mes clés » sur trois clés d'exemple (une valide, une échue, une
/// dont la phrase n'est pas retenue), sans fichier ; `confirm` : la
/// destruction de la clé échue attend sa confirmation.
fn keys_screen(app: &mut AnonApp, confirm: bool) {
    let dir = PathBuf::from(SHOWN_KEYS);
    let row = |name: &str, deadline: Deadline| KeyRow {
        file: KeyFile {
            path: dir.join(name),
            name: name.to_owned(),
            modified: Some(TODAY.into()),
            size: 2_300,
        },
        deadline: Some(deadline),
    };
    app.keys.rows = vec![
        row(KEY_NAME, Deadline::Known(Some(KEEP_UNTIL.into()))),
        row(
            "dossier-02-01-2025-09h00.anonmap",
            Deadline::Known(Some("2026-01-02".into())),
        ),
        row("dossier-03-03-2025-10h30.anonmap", Deadline::NotRemembered),
    ];
    if confirm {
        app.keys.confirm = Some(dir.join("dossier-02-01-2025-09h00.anonmap"));
    }
    app.keys.dir = Some(dir);
    app.keys.open = true;
    app.fixed_today = Some(TODAY.into());
}

/// Réglages d'organisation d'exemple (aucun fichier n'est lu).
fn org_example() -> OrgSettings {
    OrgSettings {
        organization: Some("Association Exemple".into()),
        recipient: Some(anon_core::Recipient::OrganizationAi),
        retention_months: Some(6),
        keys_dir: Some(PathBuf::from(SHOWN_KEYS)),
        k_min: Some(10),
        global_hotkeys: Some(false),
        shared_library: None,
    }
}

/// Ajoute à `faults` chaque libellé de l'écran qui contient un mot réservé,
/// en nommant l'écran (tous les écrans sont parcourus avant d'échouer).
fn collect_vocabulary<S>(
    h: &Harness<'_, S>,
    screen: &str,
    content: &[String],
    faults: &mut Vec<String>,
) {
    for text in all_texts(h) {
        let lower = text.to_lowercase();
        // Contenu d'un document (extrait, valeur, réponse) : pas de l'interface.
        if content.iter().any(|c| c.contains(lower.as_str())) {
            continue;
        }
        let found = mots_reserves(&text);
        let fault = format!("{screen} : {found:?} dans « {text} »");
        if !found.is_empty() && !faults.contains(&fault) {
            faults.push(fault);
        }
    }
}

#[test]
fn le_vocabulaire_du_parcours_n_emploie_aucun_mot_reserve() {
    let _rendu = rendu();
    // Le détecteur lui-même.
    assert_eq!(
        mots_reserves("L'isolement et les Groupes gardés"),
        ["isolement", "groupes", "gardés"]
    );
    assert!(mots_reserves("Reconnaître quelqu’un ; Laisser visible ; Masquée").is_empty());
    let mut faults: Vec<String> = Vec::new();
    for (screen, setup, act) in vocabulary_screens() {
        let mut h = app(1280.0, 2400.0, setup);
        h.run();
        if let Some(act) = act {
            act(&mut h);
            h.run();
        }
        let content = document_content(h.state());
        collect_vocabulary(&h, &screen, &content, &mut faults);
    }
    // Fenêtres du presse-papiers.
    let content = vec![COPIE.to_lowercase()];
    for choice in [ThemeChoice::Light, ThemeChoice::Dark] {
        let h = review_window(choice);
        collect_vocabulary(&h, "presse-papiers, vérification", &content, &mut faults);
        let mut h = review_window(choice);
        h.state_mut().1.preview = true;
        h.run();
        collect_vocabulary(
            &h,
            "presse-papiers, vérification avec aperçu",
            &content,
            &mut faults,
        );
        let h = notice_window(choice, ToastKind::Success, &express::masked_notice(12));
        collect_vocabulary(&h, "presse-papiers, notification", &content, &mut faults);
        let h = notice_window(
            choice,
            ToastKind::Warning,
            &express::restored_notice(9, &["[PERSONNE_9]".to_owned()]),
        );
        collect_vocabulary(
            &h,
            "presse-papiers, notification inconnue",
            &content,
            &mut faults,
        );
    }
    assert!(
        faults.is_empty(),
        "{} libellé(s) avec un mot réservé :
{}",
        faults.len(),
        faults.join(
            "
"
        )
    );
}

// --- Montrer moins (lot 4) ----------------------------------------------------

/// Survole le bouton `label` et rend l'infobulle visible.
fn hover_label(h: &mut Harness<'_, AnonApp>, label: &str) {
    h.get_by_label(label).hover();
    h.run_steps(10);
}

#[test]
fn en_tete_du_dossier_puce_annuler_recherche_et_theme() {
    let _rendu = rendu();
    use anonymiseur::ui::theme::{CONTROL_MD, CONTROL_SM};
    let mut chip_widths = Vec::new();
    for (w, hh) in [(1280.0, 800.0), (900.0, 650.0)] {
        let mut h = app(w, hh, |app| analyze_these(app, &["notes.txt"]));
        h.run();
        let screen = format!("En-tête, {w} × {hh}");
        // Logo | étapes | annuler, puce, recherche, thème.
        let right = rects(&h, &["Annuler", CHIP, "Commandes", "Thème : Système"]);
        let steps: Vec<(String, egui::Rect)> = ["Vérifier", "Bilan", "Envoyer", "Réponse"]
            .iter()
            .map(|s| ((*s).to_owned(), step_tab(&h, s).rect()))
            .collect();
        let mut row: Vec<(String, egui::Rect)> = steps.clone();
        row.extend(right.clone());
        row.sort_by(|a, b| a.1.min.x.total_cmp(&b.1.min.x));
        // De gauche à droite, rien ne se chevauche et rien ne sort de la fenêtre.
        for pair in row.windows(2) {
            assert!(
                pair[0].1.max.x <= pair[1].1.min.x + 0.5,
                "{screen} : « {} » chevauche « {} »",
                pair[0].0,
                pair[1].0
            );
        }
        for (name, r) in &row {
            assert!(
                r.min.x >= 0.0 && r.max.x <= w,
                "{screen} : « {name} » sort de la fenêtre"
            );
        }
        assert_eq!(right[0].1.height(), CONTROL_MD);
        assert_eq!(right[1].1.height(), CONTROL_SM);
        chip_widths.push(right[1].1.width());
        // Aucune barre du dossier : « Dossier » et « Pour » ont disparu.
        assert!(h.query_by_label("Fermer le dossier").is_none());
        assert!(
            h.query_by_label("Pour : Assistant IA grand public")
                .is_none()
        );
        assert!(h.query_by_label("Objectif : Masquer pour l’IA").is_none());
    }
    // Sous 1100 points, la puce ne dit que l'objectif : elle est plus étroite.
    assert!(
        chip_widths[1] < chip_widths[0] - 100.0,
        "puce à 900 points : {} px, à 1280 points : {} px",
        chip_widths[1],
        chip_widths[0]
    );

    let mut h = app(1280.0, 800.0, |app| analyze_these(app, &["notes.txt"]));
    h.run();
    // « Annuler » : grisé tant que rien n'est à annuler, infobulle « Annuler (Ctrl+Z) ».
    assert!(h.get_by_label("Annuler").accesskit_node().is_disabled());
    let id = h.state().anonymize.visible()[0];
    let session = h.state().session.clone();
    assert!(h.state_mut().anonymize.decide(id, true, &session));
    h.run();
    assert!(!h.get_by_label("Annuler").accesskit_node().is_disabled());
    hover_label(&mut h, "Annuler");
    h.get_by_label(&platform_label("Annuler (Ctrl+Z)"));
    h.get_by_label("Annuler").click();
    h.run();
    assert!(!h.state().anonymize.can_undo());
    // La recherche de commandes ouvre la palette, infobulle « Commandes (Ctrl+K) ».
    hover_label(&mut h, "Commandes");
    h.get_by_label(&platform_label("Commandes (Ctrl+K)"));
    h.get_by_label("Commandes").click();
    h.run();
    assert!(h.state().palette.open);
    h.key_press(Key::Escape);
    h.run();
    assert!(!h.state().palette.open);

    // Le panneau de la puce : objectif, destinataire, séparateur, « Fermer le dossier ».
    open_chip(&mut h);
    for label in [
        "Masquer pour l’IA",
        "Anonymiser définitivement",
        "Assistant IA grand public",
        "Publication",
        "Fermer le dossier",
    ] {
        h.get_by_label(label);
    }
    h.get_by_label_contains("Dossier : 1 document");
    // Sans dossier ouvert (accueil), ni puce ni « Annuler ».
    h.get_by_label("Fermer le dossier").click();
    h.run();
    h.get_by_label("Confirmer la fermeture du dossier").click();
    h.run();
    assert_eq!(h.state().workspace.screen, Screen::Home);
    assert!(h.query_by_label(CHIP).is_none());
    assert!(h.query_by_label("Annuler").is_none());
}

#[test]
fn ctrl_y_retablit_comme_ctrl_maj_z() {
    let _rendu = rendu();
    let mut h = app(1280.0, 800.0, |app| analyze_these(app, &["notes.txt"]));
    h.run();
    let id = h.state().anonymize.visible()[0];
    let session = h.state().session.clone();
    assert!(h.state_mut().anonymize.decide(id, true, &session));
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run();
    assert!(!h.state().anonymize.can_undo());
    assert!(h.state().anonymize.can_redo());
    h.key_press_modifiers(Modifiers::COMMAND, Key::Y);
    h.run();
    assert!(h.state().anonymize.can_undo());
    assert!(!h.state().anonymize.can_redo());
    // Les deux touches font la même chose.
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run();
    h.key_press_modifiers(cmd_shift(), Key::Z);
    h.run();
    assert!(h.state().anonymize.can_undo());
    assert!(
        h.state()
            .toasts
            .texts()
            .iter()
            .any(|t| t.starts_with("Rétabli")),
        "{:?}",
        h.state().toasts.texts()
    );
}

/// Texte collé : le presse-papiers du système envoie un événement « coller ».
fn paste(h: &mut Harness<'_, AnonApp>, text: &str) {
    h.input_mut().events.push(egui::Event::Paste(text.into()));
    h.run();
}

#[test]
fn ctrl_v_colle_un_document_ou_la_reponse_de_l_ia() {
    let _rendu = rendu();
    let reponse = std::fs::read_to_string(exemple("reponse-ia-exemple.md")).unwrap();
    // Dossier en cours, fichiers pas encore produits : un texte devient un
    // nouveau document du dossier.
    let mut h = app(1280.0, 800.0, |app| analyze_these(app, &["notes.txt"]));
    h.run();
    assert_eq!(h.state().anonymize.pasted.len(), 0);
    paste(
        &mut h,
        "Merci d'écrire à claire.martin@example.com avant lundi.",
    );
    assert_eq!(h.state().anonymize.pasted.len(), 1);
    assert_eq!(h.state().workspace.step, Step::Verify);
    assert!(h.state().deanonymize.text_result.is_none());

    // Fichiers produits, clé ouverte : la réponse de l'IA, collée et restaurée,
    // depuis n'importe quelle étape.
    let mut h = app(1280.0, 800.0, |app| {
        anonymize_all(app, out_dir("ctrl-v-reponse"));
        app.workspace.enter(Step::Verify);
    });
    h.run();
    let pasted_before = h.state().anonymize.pasted.len();
    paste(&mut h, &reponse);
    assert_eq!(
        h.state().anonymize.pasted.len(),
        pasted_before,
        "pas un document"
    );
    assert_eq!(h.state().workspace.step, Step::Response);
    let (text, report) = h.state().deanonymize.text_result.clone().unwrap();
    assert!(report.restored > 0 && !text.contains("[PERSONNE_1]"));
    // À l'étape Réponse, un texte collé reste la réponse de l'IA.
    paste(&mut h, "Bonjour [PERSONNE_1].");
    assert_eq!(h.state().deanonymize.pasted, "Bonjour [PERSONNE_1].");

    // Une clé ouverte, sans dossier : la réponse de l'IA aussi.
    let mut h = app(1280.0, 800.0, |app| {
        anonymize_all(app, out_dir("ctrl-v-cle-seule"));
        app.anonymize.reset();
        app.workspace.home();
    });
    h.run();
    assert_eq!(h.state().anonymize.documents(), 0);
    assert!(h.state().deanonymize.has_key());
    paste(&mut h, &reponse);
    assert_eq!(h.state().workspace.step, Step::Response);
    assert!(h.state().deanonymize.text_result.is_some());
    assert_eq!(h.state().anonymize.documents(), 0, "aucun document ajouté");

    // Sans clé ni dossier, c'est un document.
    let mut h = app(1280.0, 800.0, |_| {});
    h.run();
    paste(&mut h, "Un texte à masquer, de Hélène Kaloï.");
    assert_eq!(h.state().anonymize.pasted.len(), 1);
    assert_eq!(h.state().workspace.step, Step::Verify);

    // Ctrl+Maj+V a disparu : il ne demande plus le presse-papiers.
    let mut h = app(1280.0, 800.0, |app| {
        anonymize_all(app, out_dir("ctrl-maj-v"));
    });
    h.run();
    h.key_press_modifiers(cmd_shift(), Key::V);
    h.run();
    assert!(h.state().deanonymize.text_result.is_none());
    assert_eq!(h.state().workspace.step, Step::Send);
    // Le rappel de l'écran Envoyé cite Ctrl+V.
    h.get_by_label_contains(&platform_label(
        "copiez sa réponse, puis revenez ici (Ctrl+V)",
    ));
    assert!(all_texts(&h).iter().all(|t| !t.contains("Maj+V")));
}

#[test]
fn chaque_bouton_a_son_raccourci_dans_l_infobulle() {
    let _rendu = rendu();
    // Accueil : « Choisir des fichiers (Ctrl+O) », « Coller un texte (Ctrl+V) ».
    let mut h = app(1280.0, 800.0, |_| {});
    h.run();
    hover_label(&mut h, "Choisir des fichiers");
    h.get_by_label(&platform_label("Choisir des fichiers (Ctrl+O)"));
    hover_label(&mut h, "Coller un texte");
    h.get_by_label(&platform_label("Coller un texte (Ctrl+V)"));
    // Vérifier : « Vérifier les 2 restantes (Ctrl+Entrée) » (le bouton
    // principal tant que des valeurs restent à décider), « Laisser visible (V) ».
    let mut h = app(1280.0, 800.0, |app| analyze_these(app, &["notes.txt"]));
    h.run();
    let primary = review_label(&h);
    hover_label(&mut h, &primary);
    h.get_by_label(&platform_label(&format!("{primary} (Ctrl+Entrée)")));
    hover_label(&mut h, "Laisser visible");
    h.get_by_label_contains("Laisser cette valeur visible partout (V)");
    // Réponse : « Coller » dit son raccourci.
    let mut h = app(1280.0, 800.0, |app| {
        anonymize_all(app, out_dir("infobulles"));
        app.workspace.enter(Step::Response);
    });
    h.run();
    hover_label(&mut h, "Coller");
    h.get_by_label(&platform_label(
        "Coller la réponse de l’IA et la restaurer aussitôt (Ctrl+V)",
    ));
}

#[test]
fn verifier_ne_montre_plus_les_categories() {
    let _rendu = rendu();
    // Trois colonnes : la colonne de gauche ne garde que les documents ; le
    // sélecteur « Document | Tableau » est au-dessus.
    for (w, hh) in [(1280.0, 800.0), (1000.0, 700.0)] {
        let mut h = app(w, hh, |app| {
            analyze_these(app, &["notes.txt", "planning.ods"])
        });
        h.run();
        h.get_by_label(TABLE_VIEW);
        for t in all_texts(&h) {
            assert!(
                !t.to_lowercase().contains("catégories"),
                "{w} × {hh} : « {t} »"
            );
        }
    }
    // La vue tableau garde ses filtres de catégorie (« Personnes (24) »…).
    let mut h = app(1280.0, 800.0, |app| {
        analyze_these(app, &["notes.txt"]);
        app.anonymize.review.mode = VerifyMode::Table;
    });
    h.run();
    h.get_by_label_contains("Personnes (");
}

#[test]
fn envoyer_une_ligne_par_reglage_et_modifier_deplie_la_cle() {
    let _rendu = rendu();
    let mut h = app(1280.0, 1600.0, |app| {
        analyze(app);
        ready_to_send(app);
        app.anonymize.out_dir = Some(PathBuf::from(SHOWN_DIR));
        app.workspace.enter(Step::Send);
    });
    h.run();
    // Carte « Clé de restauration » : la question et les deux cartes, puis la ligne.
    h.get_by_label("Comment voulez-vous rouvrir la clé plus tard ?");
    h.get_by_label_contains("Retenir sur cet ordinateur. Recommandé");
    h.get_by_label_contains("Noter la phrase de passe. Pour rouvrir");
    h.get_by_label("Enregistrée dans Documents/Anonymiseur/Clés · conservée 12 mois");
    // Une ligne pour les fichiers, sans carte ; plus de fiche sur cet écran.
    h.get_by_label("Fichiers masqués : C:/Documents/Formation");
    h.get_by_label("Changer le dossier des fichiers");
    assert!(h.query_by_label("Enregistrer la fiche").is_none());
    assert!(
        h.query_by_label(anonymiseur::ui::screens::send::FICHE_TITLE)
            .is_none()
    );
    // Les réglages sont repliés : « Modifier » les déplie, dans la même carte.
    for hidden in [
        "Nouvelle clé",
        "Reprendre une clé",
        "Durée de conservation de la clé",
        "Changer le dossier de la clé",
    ] {
        assert!(h.query_by_label(hidden).is_none(), "{hidden} replié");
    }
    h.get_by_label("Modifier les réglages de la clé").click();
    h.run();
    for shown in [
        "Nouvelle clé",
        "Reprendre une clé",
        "Durée de conservation de la clé",
        "Changer le dossier de la clé",
        "C:/Documents/Anonymiseur/Clés",
    ] {
        h.get_by_label(shown);
    }
    h.get_by_label_contains("Nom du fichier : ");
    // Durée : la ligne la dit.
    h.get_by_label("24 mois").click();
    h.run();
    h.get_by_label("Enregistrée dans Documents/Anonymiseur/Clés · conservée 24 mois");
    // « Reprendre une clé » : ses champs, réglages gardés ouverts.
    h.get_by_label("Reprendre une clé").click();
    h.run();
    h.get_by_label("Choisir la clé");
    assert!(h.query_by_label("Replier les réglages de la clé").is_none());
    h.get_by_label("Nouvelle clé").click();
    h.run();
    h.get_by_label("Replier les réglages de la clé").click();
    h.run();
    assert!(h.query_by_label("Changer le dossier de la clé").is_none());

    // « Anonymiser définitivement » : aucune clé, et la ligne des fichiers.
    let mut h = app(1280.0, 1600.0, |app| {
        analyze_these(app, &BILAN);
        app.workspace.goal = Goal::Anonymize;
        app.anonymize.apply_goal(Goal::Anonymize);
        app.anonymize.out_dir = Some(PathBuf::from(SHOWN_DIR));
        app.workspace.enter(Step::Send);
    });
    h.run();
    h.get_by_label("Aucune clé de restauration");
    h.get_by_label("Fichiers masqués : C:/Documents/Formation");
    assert!(
        h.query_by_label("Modifier les réglages de la clé")
            .is_none()
    );
    assert!(h.query_by_label("Enregistrer la fiche").is_none());
}

#[test]
fn la_fiche_est_repliee_a_l_ecran_suivant_l_enregistrement() {
    let _rendu = rendu();
    use anonymiseur::ui::screens::send::FICHE_TITLE;
    assert_eq!(
        FICHE_TITLE,
        "Pour votre délégué à la protection des données : fiche d’évaluation (facultatif)"
    );
    let mut h = app(1280.0, 1600.0, |app| {
        anonymize_all(app, out_dir("fiche-repliee"));
    });
    h.run();
    // Fichiers enregistrés : la fiche est en bas, repliée.
    h.get_by_label(FICHE_TITLE);
    for hidden in ["Enregistrer la fiche", "Base légale"] {
        assert!(h.query_by_label(hidden).is_none(), "{hidden} replié");
    }
    let title = h.get_by_label(FICHE_TITLE).rect();
    let files = h.get_by_label("Ouvrir le dossier des fichiers").rect();
    assert!(title.min.y > files.max.y, "la fiche est en bas de l'écran");
    h.get_by_label(FICHE_TITLE).click();
    h.run();
    h.get_by_label("Base légale");
    h.get_by_label("Enregistrer la fiche");
    // Repliable de nouveau.
    h.get_by_label(FICHE_TITLE).click();
    h.run();
    assert!(h.query_by_label("Enregistrer la fiche").is_none());
}

#[test]
fn bilan_rappelle_le_destinataire_et_replie_le_contexte() {
    let _rendu = rendu();
    let mut h = app(1280.0, 1200.0, |app| {
        analyze_these(app, &BILAN);
        app.workspace.enter(Step::Bilan);
    });
    h.run();
    // Le sous-titre finit par le destinataire ; « Changer » ouvre la puce.
    let subtitle = h
        .get_all_by_label_contains("Destinataire : Assistant IA grand public")
        .next()
        .unwrap();
    let node = subtitle.accesskit_node();
    let text = node
        .label()
        .or_else(|| node.value())
        .map(|t| t.to_string())
        .unwrap_or_default();
    assert!(
        text.ends_with("Destinataire : Assistant IA grand public"),
        "{text}"
    );
    assert!(
        h.query_by_role_and_label(Role::ComboBox, "Destinataire")
            .is_none()
    );
    assert!(h.query_by_label("Contexte de l’envoi").is_none());
    // Les trois questions sont repliées.
    h.get_by_label("Préciser le contexte (facultatif)");
    assert!(h.query_by_label("Justification de vos réponses").is_none());
    assert!(
        all_texts(&h)
            .iter()
            .all(|t| !t.contains("Le document sera-t-il publié"))
    );
    h.get_by_label("Préciser le contexte (facultatif)").click();
    h.run();
    assert!(
        all_texts(&h)
            .iter()
            .any(|t| t.contains("Le document sera-t-il publié"))
    );
    h.get_by_label("Préciser le contexte (facultatif)").click();
    h.run();
    assert!(
        all_texts(&h)
            .iter()
            .all(|t| !t.contains("Le document sera-t-il publié"))
    );
    // « Changer » ouvre le panneau de la puce : on y choisit le destinataire.
    h.get_by_label("Changer le destinataire").click();
    h.run();
    h.get_by_label("Fermer le dossier");
    h.get_by_label("Partage externe").click();
    h.run();
    h.get_by_label_contains("Destinataire : Partage externe");
}

#[test]
fn barre_d_action_du_bilan_sans_message_tronque() {
    let _rendu = rendu();
    use anonymiseur::ui::theme::{Weight, font, palette};
    // Le message « 3 personnes restent reconnaissables. » tient à côté des trois
    // boutons, à 900 × 650 comme à 1280 × 800 : sa place est mesurée, et une
    // forme courte prend le relais quand la longue n'y tient pas.
    for (w, hh) in [(900.0, 650.0), (1280.0, 800.0), (800.0, 650.0)] {
        let mut h = app(w, hh, |app| {
            analyze_these(app, &BILAN);
            app.workspace.enter(Step::Bilan);
        });
        h.run();
        let st = h.state();
        let a = st.anonymize.assessment(&st.assess_settings()).unwrap();
        let long = anonymiseur::ui::state::bilan::verdict_line(&a.assessment);
        let short = anonymiseur::ui::state::bilan::verdict_short(&a.assessment);
        assert!(long.contains("reconnaissable"), "{long}");
        // Le bandeau du Bilan répète la forme longue : le message de la barre
        // d'action est le nœud le plus bas.
        let lowest = |t: &str| {
            h.query_all_by_label(t)
                .map(|n| n.rect())
                .max_by(|a, b| a.min.y.total_cmp(&b.min.y))
        };
        let in_bar = |r: Option<egui::Rect>| r.is_some_and(|r| r.min.y > hh - 100.0);
        let shown = [&long, &short]
            .into_iter()
            .find(|t| in_bar(lowest(t)))
            .unwrap_or_else(|| panic!("{w} × {hh} : ni « {long} » ni « {short} » dans la barre"));
        let r = lowest(shown).unwrap();
        let natural = h.ctx.fonts_mut(|f| {
            f.layout_no_wrap(
                shown.clone(),
                font(Weight::Medium, palette().text_sm),
                egui::Color32::WHITE,
            )
            .size()
            .x
        });
        assert!(
            r.width() + 1.0 >= natural,
            "{w} × {hh} : « {shown} » tronqué ({} px sur {natural})",
            r.width()
        );
        // Les boutons restent à droite du message.
        for b in ["Retour", "Continuer sans corriger", "Tout corriger"] {
            let br = h.get_by_label(b).rect();
            assert!(
                r.max.x <= br.min.x + 0.5,
                "{w} × {hh} : le message touche « {b} »"
            );
            assert!(br.max.x <= w, "{w} × {hh} : « {b} » sort de la fenêtre");
        }
        if w >= 900.0 {
            assert_eq!(shown, &long, "{w} × {hh} : la forme longue tient");
        }
    }
}

// --- Budget d'écran (lot 4) -----------------------------------------------------

/// Plafonds du budget d'écran : pour chaque écran du parcours en 1280 × 800, le
/// nombre de contrôles interactifs (boutons, cases, champs, listes, onglets,
/// choix de menu) hors du contenu du document, relevé à la fin du lot 4 ; relevé
/// d'un contrôle (l'interrupteur « Ce que l'IA verra ») sur chaque écran qui
/// montre le document, au lot 5. Relevé d'un contrôle au lot 6 (plan 6.1) sur
/// les écrans où des valeurs restent à décider : « Voir le bilan quand même »
/// dans la barre de Vérifier (et sous la palette, la fermeture du dossier et
/// le panneau de la puce, ouverts par-dessus), « Les vérifier » dans le
/// bandeau des valeurs non vérifiées du Bilan et d'Envoyer. Le test
/// échoue au-delà du plafond : l'interface ne se recharge pas au fil des
/// versions. Relever un plafond demande une raison dans le message de commit.
///
/// Lot 7 : +1 sur les écrans qui montrent le document (le sélecteur « Mon
/// document | Ce que l'IA verra » a deux segments au lieu d'une case, plan
/// 7.1) ; +1 sur les écrans de Vérifier (« Laissées visibles », plan 7.2) ;
/// +1 sur Envoyé (« Copier la phrase à joindre aux fichiers » et « Voir le
/// texte exact qui sera copié » remplacent « Copier l'explication pour
/// l'IA », plan 7.1 et 7.7) ; +1 sur la clé à ouvrir (« Annuler » de
/// l'en-tête a sa place, grisé, dès qu'un dossier est ouvert, plan 7.9).
///
/// Lot 9 : +1 sur « vérifier, vue tableau » et « vérifier, tableau » (le bouton
/// « Ouvrir la bibliothèque de termes » de la carte « Masquées dans tous les
/// dossiers », seule porte d'entrée du panneau depuis Vérifier, plan 9.1) ; +1 sur
/// « raccourcis » (le lien « À propos d'Anonymiseur », plan 9.6). Les cinq écrans
/// nouveaux (panneau de la bibliothèque dans ses quatre états, « À propos ») se
/// comptent sur l'accueil, qui en fait 10 : le panneau ajoute de 8 à 12 contrôles
/// (les termes retirables en font la différence), « À propos » 3.
///
/// Lot 10 : +1 sur l'accueil et les écrans posés dessus (raccourcis,
/// bibliothèque, « À propos ») : le lien « Mes clés de restauration », seule
/// porte d'entrée du panneau hors de la palette (plan 10.3) ; +4 sur « bilan,
/// contexte déplié » : les quatre choix de la taille de groupe minimale (plan
/// 10.1) ; +4 sur « envoyé, fiche dépliée » : le champ « Organisation », les
/// cases « Retenir ces valeurs pour les prochaines fiches » et « Tenir un
/// registre des traitements sur cet ordinateur », le bouton « Ajouter un
/// rappel à mon agenda » (plan 10.2). Écrans nouveaux : la fiche avec le
/// registre coché (+2 : « Changer » et « Ouvrir le registre »), « Mes clés »
/// sur trois clés (« Fermer », « Ouvrir le dossier », « Ouvrir » et
/// « Détruire » par clé), et sa confirmation (+2), « À propos » avec les
/// réglages d'organisation (aucun contrôle de plus), la bibliothèque commune
/// fermée (sa phrase et « Ouvrir »).
///
/// Lot 11 : +1 sur « raccourcis » (la case « Raccourcis d'une seule touche »,
/// qui désactive M, V, S et P, plan 11.3, WCAG 2.1.4).
///
/// Lot « Vérifier » (aperçu, filtres, détail du bilan) : +1 sur « vérifier,
/// aperçu » (le champ de recherche reste affiché pendant l'aperçu) ; +4 sur les
/// deux écrans de la vue tableau (la seconde rangée de filtres : « Toutes »,
/// « À décider », « Masquées », « Visibles ») ; +2 sur chaque bilan à point
/// « À corriger » (« Voir les N lignes concernées » et « Voir les N
/// changements », deux boutons repliables).
///
/// Lot « Vue de Vérifier » : +1 sur chaque écran de Vérifier, le sélecteur
/// « Document | Tableau » (deux boutons radio) remplaçant le bouton « Vue
/// tableau » ou « Vue document » ; +1 de plus sur les deux écrans de la vue
/// tableau, « Confirmer les choix affichés ». Le bouton « Confirmer » de
/// chaque ligne est un contenu de ligne, hors budget comme ses voisins.
///
/// Version 2.6 : +1 sur les écrans d'Envoyer qui créent une clé (le champ
/// facultatif « Nom de ce dossier ») ; +1 sur « À propos » (« Notes de
/// version »).
const BUDGET: &[(&str, usize)] = &[
    ("accueil", 11),
    ("vérifier", 25),
    ("vérifier, images", 22),
    ("vérifier, vue tableau", 39),
    ("bilan", 15),
    ("envoyer", 27),
    ("envoyé", 16),
    ("réponse", 18),
    ("clé à ouvrir", 16),
    ("palette", 25),
    ("raccourcis", 14),
    ("bilan, tableau", 20),
    ("envoyer sans clé", 14),
    ("envoyé sans clé", 16),
    ("réponse, clé expirée", 19),
    ("vérifier, tableau", 39),
    ("vérifier, sélection", 28),
    ("vérifier, listes dépliées", 24),
    ("bilan, corrigé", 15),
    ("bilan, anonymiser définitivement", 20),
    ("envoyer, retenir", 18),
    ("envoyer, noter la phrase", 21),
    ("réponse, clé verrouillée", 16),
    ("réponse, restaurée avec repérage", 18),
    ("fermer le dossier", 29),
    ("puce du dossier, panneau ouvert", 34),
    ("envoyer, réglages de la clé dépliés", 24),
    ("envoyé, fiche dépliée", 26),
    ("bilan, contexte déplié", 33),
    ("bilan, panneau du destinataire", 27),
    ("vérifier, aperçu", 24),
    ("accueil, objectif anonymiser", 11),
    ("bibliothèque de termes, proposition", 13),
    ("bibliothèque de termes", 19),
    ("bibliothèque de termes, fermée", 22),
    ("bibliothèque de termes, copie exportée", 21),
    ("bibliothèque de termes, importation", 23),
    ("à propos", 15),
    ("envoyé, fiche et registre", 28),
    ("mes clés", 19),
    ("mes clés, confirmation", 21),
    ("à propos, organisation", 15),
    ("bibliothèque de termes, commune fermée", 22),
];

/// Rôles qui comptent comme des contrôles interactifs.
fn is_control(role: Role) -> bool {
    matches!(
        role,
        Role::Button
            | Role::CheckBox
            | Role::RadioButton
            | Role::ComboBox
            | Role::ListBox
            | Role::ListBoxOption
            | Role::TextInput
            | Role::MultilineTextInput
            | Role::PasswordInput
            | Role::SearchInput
            | Role::Tab
            | Role::MenuItem
            | Role::MenuItemRadio
            | Role::MenuItemCheckBox
            | Role::Switch
            | Role::Slider
            | Role::SpinButton
            | Role::Link
    )
}

/// Contrôle d'une ligne du tableau de vérification (le type d'une valeur) : du
/// contenu du document, comme la case de la ligne.
fn is_row_control(label: &str) -> bool {
    label.starts_with("Sélectionner ")
        || (label.starts_with("Type : ") && label.ends_with(". Modifier"))
}

/// Contrôles de l'écran, hors contenu des documents (valeurs détectées, lignes
/// du tableau, extraits).
fn screen_controls(h: &Harness<'_, AnonApp>) -> Vec<String> {
    let content: Vec<String> = document_content(h.state())
        .into_iter()
        .filter(|c| c.chars().count() >= 4)
        .collect();
    h.root()
        .children_recursive()
        .filter(|n| is_control(n.accesskit_node().role()))
        .filter_map(|n| n.accesskit_node().label().map(|l| l.to_string()))
        .filter(|l| {
            let lower = l.to_lowercase();
            !is_row_control(l) && !content.iter().any(|c| lower.contains(c.as_str()))
        })
        .collect()
}

/// Écrans du budget : ceux du test de vocabulaire (mêmes états).
fn budget_counts() -> Vec<(String, usize, Vec<String>)> {
    let mut out = Vec::new();
    for (screen, setup, act) in vocabulary_screens() {
        let mut h = app(1280.0, 800.0, setup);
        h.run();
        if let Some(act) = act {
            act(&mut h);
            h.run();
        }
        let controls = screen_controls(&h);
        out.push((screen, controls.len(), controls));
    }
    out
}

#[test]
fn budget_d_ecran_plafonne_les_controles() {
    let _rendu = rendu();
    let counts = budget_counts();
    let mut faults = Vec::new();
    for (screen, n, controls) in &counts {
        match BUDGET.iter().find(|(s, _)| *s == screen) {
            Some((_, cap)) if n <= cap => {}
            Some((_, cap)) => faults.push(format!(
                "{screen} : {n} contrôles, plafond {cap} (relever un plafond demande une raison \
dans le message de commit)\n  {}",
                controls.join(" | ")
            )),
            None => faults.push(format!(
                "{screen} : {n} contrôles, aucun plafond\n  {}",
                controls.join(" | ")
            )),
        }
    }
    for (s, _) in BUDGET {
        assert!(
            counts.iter().any(|(screen, _, _)| screen == s),
            "plafond d'un écran qui n'existe plus : {s}"
        );
    }
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}

// --- Instantanés du lot 4 -------------------------------------------------------

/// Comme [`snap`], avec une action menée sur l'écran affiché (ouvrir un panneau).
fn snap_act(
    name: &str,
    setup: impl Fn(&mut AnonApp),
    act: impl Fn(&mut Harness<'static, AnonApp>),
) {
    let mut results = SnapshotResults::new();
    for (w, h, label, theme) in SIZES {
        let mut harness = app(w, h, |a| {
            a.prefs.theme = theme;
            setup(a);
            neutralize_paths(a);
        });
        harness.run();
        act(&mut harness);
        shot(&mut harness, format!("{name}_{label}"));
        results.extend_harness(&mut harness);
    }
    results.unwrap();
}

#[test]
fn verify_chip_panel() {
    let _rendu = rendu();
    // Panneau de la puce du dossier : objectif, destinataire, « Fermer le dossier ».
    snap_act("dossier_6_puce_du_dossier", analyze, open_chip);
}

#[test]
fn bilan_context() {
    let _rendu = rendu();
    // Questions de contexte dépliées sous « Préciser le contexte (facultatif) ».
    snap_act(
        "dossier_2c_bilan_contexte",
        |app| {
            analyze_these(app, &BILAN);
            app.anonymize.bilan.context_open = true;
            app.workspace.enter(Step::Bilan);
        },
        |_| {},
    );
}

#[test]
fn send_key_settings() {
    let _rendu = rendu();
    // « Modifier » : nouvelle clé ou clé reprise, conservation, dossier de la clé.
    snap_act(
        "dossier_3g_envoyer_reglages",
        |app| {
            analyze(app);
            ready_to_send(app);
            app.anonymize.protect.settings_open = true;
            app.workspace.enter(Step::Send);
        },
        |_| {},
    );
}

#[test]
fn sent_fiche_open() {
    let _rendu = rendu();
    // Fiche d'évaluation dépliée, en bas de l'écran suivant l'enregistrement.
    snap_act(
        "dossier_3h_envoye_fiche",
        |app| {
            anonymize_all(app, out_dir("envoye-fiche"));
            app.anonymize.bilan.fiche_open = true;
        },
        |_| {},
    );
}

// --- Comprendre ce qui se passe (lot 5) ---------------------------------------

/// Nombre de surlignages cliquables (« Jean Dupont, personne, masqué, 10 fois »)
/// de l'écran : le texte du document n'a pas d'autre nœud.
fn occurrence_nodes(h: &Harness<'_, AnonApp>) -> usize {
    h.root()
        .children_recursive()
        .filter_map(|n| n.accesskit_node().label().map(|l| l.to_string()))
        .filter(|l| l.contains(", masqué, ") || l.contains(", laissé visible, "))
        .count()
}

/// Sélecteur de l'aperçu (plan 7.1) : deux segments, « Mon document » et
/// « Ce que l'IA verra ».
const APERCU: &str = "Ce que l’IA verra";
const MON_DOCUMENT: &str = "Mon document";

#[test]
fn apercu_ce_que_l_ia_verra_en_lecture_seule() {
    let _rendu = rendu();
    let mut h = app(1280.0, 800.0, |app| analyze_these(app, &["notes.txt"]));
    h.run();
    // Texte habituel : surlignages cliquables, recherche.
    assert!(occurrence_nodes(&h) > 5);
    h.get_by_label("Rechercher dans le document");
    assert!(!h.state().anonymize.review.preview);
    h.get_by_role_and_label(Role::RadioButton, APERCU).click();
    h.run();
    assert!(h.state().anonymize.review.preview);
    // Le choix est retenu dans les préférences.
    assert!(h.state().prefs.ai_preview);
    // Lecture seule : aucun surlignage cliquable ; la recherche reste là (elle
    // porte alors sur le texte tel qu'il partira) ; la légende le dit.
    assert_eq!(occurrence_nodes(&h), 0);
    h.get_by_label("Rechercher dans le document");
    assert!(
        all_texts(&h)
            .iter()
            .any(|t| t == "Aperçu en lecture seule : décidez dans la file « À décider ».")
    );
    // La file « À décider » reste utilisable ; l'aperçu l'a suivie.
    let before = h.state().anonymize.undecided_count();
    assert!(before > 0);
    h.get_by_label("Masquer").click();
    h.run();
    assert!(h.state().anonymize.undecided_count() < before);
    assert!(h.state().anonymize.review.preview);
    // Retour à la vue habituelle.
    h.get_by_role_and_label(Role::RadioButton, MON_DOCUMENT)
        .click();
    h.run();
    assert!(!h.state().anonymize.review.preview);
    assert!(!h.state().prefs.ai_preview);
    assert!(occurrence_nodes(&h) > 5);
    h.get_by_label("Rechercher dans le document");
}

/// Le nom du document reste écrit dans l'en-tête de la feuille, à gauche du
/// sélecteur « Mon document | Ce que l'IA verra », sans le chevaucher, en
/// 1280 × 800 comme en 900 × 650 (relecture du lot 7 : il disparaissait à
/// 1280 × 800).
#[test]
fn nom_du_document_dans_l_en_tete_de_la_feuille() {
    let _rendu = rendu();
    for (w, hh) in [(1280.0, 800.0), (900.0, 650.0)] {
        let mut h = app(w, hh, |app| analyze_these(app, &["notes.txt"]));
        h.run();
        let switch = h
            .get_by_role_and_label(Role::RadioButton, MON_DOCUMENT)
            .rect();
        let search = h.get_by_label("Rechercher dans le document").rect();
        let title = h
            .get_all_by_label("notes.txt")
            .map(|n| n.rect())
            .find(|r| r.center().y > switch.min.y && r.center().y < switch.max.y)
            .unwrap_or_else(|| panic!("{w} × {hh} : nom absent de l'en-tête de la feuille"));
        assert!(
            title.max.x <= switch.min.x,
            "{w} × {hh} : le nom touche le sélecteur"
        );
        assert!(
            switch.max.x <= search.min.x,
            "{w} × {hh} : le sélecteur touche la recherche"
        );
    }
}

#[test]
fn apercu_garde_la_recherche_et_lache_la_selection() {
    let _rendu = rendu();
    let mut h = app(1280.0, 800.0, |app| {
        analyze_these(app, &["notes.txt"]);
        app.anonymize.sync_review(&app.session);
        app.anonymize.review.search = "antenne".into();
        app.anonymize.find_next("antenne", None);
    });
    h.run();
    assert!(h.state().anonymize.selected_text().is_some());
    h.get_by_role_and_label(Role::RadioButton, APERCU).click();
    h.run();
    assert!(h.state().anonymize.review.preview);
    // La sélection du document est lâchée, le texte cherché est gardé.
    assert!(h.state().anonymize.selected_text().is_none());
    assert_eq!(h.state().anonymize.review.search, "antenne");
    // Ctrl+F : la recherche prend le focus, l'aperçu reste ouvert.
    h.key_press_modifiers(Modifiers::COMMAND, Key::F);
    h.run();
    assert!(h.state().anonymize.review.preview);
    h.get_by_label("Rechercher dans le document");
    // Retour au document : le texte cherché y est retrouvé et sélectionné.
    h.get_by_role_and_label(Role::RadioButton, MON_DOCUMENT)
        .click();
    h.run();
    assert!(!h.state().anonymize.review.preview);
    assert_eq!(h.state().anonymize.review.search, "antenne");
    assert!(h.state().anonymize.selected_text().is_some());
}

#[test]
fn apercu_recherche_une_balise_et_la_surligne() {
    let _rendu = rendu();
    let mut h = app(1280.0, 800.0, |app| {
        analyze_these(app, &["notes.txt"]);
        app.anonymize.sync_review(&app.session);
        app.anonymize.set_preview(true);
    });
    h.run();
    // Le champ est actif pendant l'aperçu : on y tape une balise.
    h.get_by_label("Rechercher dans le document").click();
    h.get_by_label("Rechercher dans le document")
        .type_text("PERSONNE_1");
    h.run();
    let st = &h.state().anonymize;
    let found = st.review.found.expect("la balise est dans l'aperçu");
    assert_eq!(
        st.preview_blocks()[found.block].text[found.start..found.end].to_owned(),
        "PERSONNE_1"
    );
    assert!(st.review.selection.is_none(), "lecture seule");
    assert_eq!(occurrence_nodes(&h), 0);
}

#[test]
fn apercu_absent_d_un_document_image() {
    let _rendu = rendu();
    // Une image montre déjà ses zones masquées : pas d'interrupteur.
    let mut h = app(1280.0, 800.0, |app| {
        analyze_these(app, &["carte-visite.png"])
    });
    h.run();
    assert!(
        h.query_by_role_and_label(Role::RadioButton, APERCU)
            .is_none(),
        "le sélecteur n'a rien à montrer sur une image"
    );
}

#[test]
fn accueil_boucle_en_trois_temps_sans_defilement() {
    let _rendu = rendu();
    use anonymiseur::ui::screens::home::LOOP;
    assert_eq!(LOOP[0].1, "Déposez ou collez votre document.");
    assert_eq!(LOOP[1].1, "Copiez la version masquée dans votre IA.");
    // Étape 3 (lot 6) : on revient avec la réponse, la clé d'abord.
    assert_eq!(
        LOOP[2].1,
        "Revenez avec la réponse de l’IA : ouvrez votre clé, collez la réponse, les vrais noms reviennent."
    );
    for (w, hh) in [(1280.0, 800.0), (900.0, 650.0), (800.0, 650.0)] {
        let mut h = app(w, hh, |_| {});
        h.run();
        let rects: Vec<egui::Rect> = LOOP
            .iter()
            .map(|(n, t)| h.get_by_label(&format!("{n} {t}")).rect())
            .collect();
        // Sous la mention « Tout reste sur votre ordinateur », au-dessus de la
        // zone de dépôt.
        let mention = h.get_by_label("Tout reste sur votre ordinateur.").rect();
        let zone = h
            .get_by_label_contains("Déposez des fichiers, ou collez un texte")
            .rect();
        for r in &rects {
            assert!(r.min.y >= mention.max.y - 0.5, "{w} × {hh} : {r:?}");
            assert!(r.max.y <= zone.min.y + 0.5, "{w} × {hh} : {r:?}");
            assert!(r.min.x >= 0.0 && r.max.x <= w, "{w} × {hh} : {r:?}");
        }
        // Sans défilement : tout, jusqu'aux deux liens, est au-dessus du pied.
        let footer_top = hh - 40.0;
        for last in [
            "Restaurer une réponse avec une clé",
            "Essayer avec des exemples",
        ] {
            let r = h.get_by_label(last).rect();
            assert!(
                r.max.y <= footer_top,
                "{w} × {hh} : « {last} » sous le pied de page ({} > {footer_top})",
                r.max.y
            );
        }
        assert!(zone.height() >= 120.0, "{w} × {hh} : zone de dépôt écrasée");
    }
}

#[test]
fn objectif_anonymiser_dit_sa_consequence() {
    let _rendu = rendu();
    const MASK: &str = "Vous récupérez la réponse de l’IA avec les vraies valeurs, grâce à une clé de restauration.";
    const ANONYMIZE: &str = "Pour publier ou partager un document. La réponse d’une IA conservera les balises : les vrais noms ne reviendront pas.";
    let mut h = app(1280.0, 800.0, |_| {});
    h.run();
    // « Masquer pour l'IA » reste le choix par défaut, son texte ne change pas.
    assert_eq!(h.state().workspace.goal, Goal::Mask);
    h.get_by_label_contains(&format!("Masquer pour l’IA. {MASK}"));
    h.get_by_label_contains(&format!("Anonymiser définitivement. {ANONYMIZE}"));
    // Panneau de la puce du dossier : les mêmes conséquences sous chaque objectif.
    let mut h = app(1280.0, 800.0, analyze);
    h.run();
    open_chip(&mut h);
    let texts = all_texts(&h);
    assert!(texts.iter().any(|t| t == MASK), "{texts:?}");
    assert!(texts.iter().any(|t| t == ANONYMIZE), "{texts:?}");
}

#[test]
fn barre_d_action_de_la_reponse_sans_message_tronque() {
    let _rendu = rendu();
    use anonymiseur::ui::theme::{Weight, font, palette};
    // « N valeurs restaurées · Clé ouverte : dossier-… » tient à côté des
    // boutons, à 900 × 650 comme ailleurs : sa place est mesurée, et la forme
    // courte (sans le nom de la clé, écrit sur l'écran) prend le relais.
    for (w, hh) in [(900.0, 650.0), (1280.0, 800.0), (800.0, 650.0)] {
        for restored in [true, false] {
            let mut h = app(w, hh, move |app| {
                anonymize_all(app, out_dir("lot5-barre-reponse"));
                app.workspace.enter(Step::Response);
                if restored {
                    let engine = app.engine.clone().unwrap();
                    let d = &mut app.deanonymize;
                    d.pasted = std::fs::read_to_string(exemple("reponse-ia-exemple.md")).unwrap();
                    d.restore_text_marked(|t, s| engine.restore_text_marked(t, s))
                        .unwrap();
                }
            });
            h.run();
            let key = h.state().deanonymize.key_name().unwrap().to_owned();
            // Le nœud du message : le plus bas qui parle de la clé ou de la valeur.
            let wanted = if restored {
                "restaurée"
            } else {
                "Collez la réponse"
            };
            let bar = h
                .root()
                .children_recursive()
                .filter_map(|n| {
                    let a = n.accesskit_node();
                    let l = a.label().or_else(|| a.value())?.to_string();
                    // Le message commence par un nombre (« 3 valeurs restaurées ») ou
                    // par « Clé ouverte » : pas une phrase du corps de l'écran.
                    let is_message = l.starts_with(|c: char| c.is_ascii_digit())
                        || l.starts_with("Clé ouverte")
                        || l.starts_with("Collez");
                    (is_message && l.contains(wanted) && n.rect().min.y > hh - 110.0)
                        .then(|| (l, n.rect()))
                })
                .max_by(|a, b| a.1.min.y.total_cmp(&b.1.min.y));
            let (shown, r) =
                bar.unwrap_or_else(|| panic!("{w} × {hh} : aucun message dans la barre"));
            let natural = h.ctx.fonts_mut(|f| {
                f.layout_no_wrap(
                    shown.clone(),
                    font(Weight::Medium, palette().text_sm),
                    egui::Color32::WHITE,
                )
                .size()
                .x
            });
            assert!(
                r.width() + 1.0 >= natural,
                "{w} × {hh} : « {shown} » tronqué ({} px sur {natural})",
                r.width()
            );
            // Les boutons restent à droite du message.
            let back = h.get_by_label("Retour").rect();
            assert!(
                r.max.x <= back.min.x + 0.5,
                "{w} × {hh} : le message touche « Retour »"
            );
            if w >= 1280.0 && restored {
                assert!(
                    shown.contains(&key),
                    "{w} × {hh} : la forme longue tient : {shown}"
                );
            }
        }
    }
}

// --- Instantanés du lot 5 -------------------------------------------------------

#[test]
fn verify_preview_search() {
    let _rendu = rendu();
    // Aperçu avec une recherche active : la balise cherchée est surlignée.
    snap("dossier_1c_apercu_recherche", |app| {
        analyze_these(app, &["notes.txt"]);
        app.anonymize.sync_review(&app.session);
        app.anonymize.set_preview(true);
        app.anonymize.review.search = "PERSONNE_1".into();
        app.anonymize.find_next("PERSONNE_1", None);
    });
}

#[test]
fn verify_preview() {
    let _rendu = rendu();
    // « Ce que l'IA verra » activé : le texte avec ses balises, en lecture seule.
    snap("dossier_1c_apercu", |app| {
        analyze_these(app, &["notes.txt"]);
        app.anonymize.sync_review(&app.session);
        app.anonymize.set_preview(true);
    });
}

#[test]
fn express_preview() {
    let _rendu = rendu();
    let mut results = SnapshotResults::new();
    for (choice, suffix) in [(ThemeChoice::Light, ""), (ThemeChoice::Dark, "_sombre")] {
        let mut h = review_window(choice);
        h.state_mut().1.preview = true;
        h.run();
        shot(&mut h, format!("presse_papiers_apercu{suffix}"));
        results.extend_harness(&mut h);
    }
    results.unwrap();
}

#[test]
fn express_preview_interrupteur() {
    let _rendu = rendu();
    let mut h = review_window(ThemeChoice::Light);
    assert!(!h.state().1.preview);
    h.get_by_role_and_label(Role::RadioButton, APERCU).click();
    h.run();
    assert!(h.state().1.preview);
    assert_eq!(h.state().1.preview_chosen, Some(true));
    // L'aperçu est le texte que le presse-papiers recevra : plus aucune valeur
    // masquée, mais des balises.
    let r = &h.state().1;
    let shown: String = r
        .preview_blocks()
        .into_iter()
        .map(|b| b.text)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(!shown.contains("claire.martin@example.com"), "{shown}");
    assert!(shown.contains("[EMAIL_"), "{shown}");
    h.get_by_role_and_label(Role::RadioButton, MON_DOCUMENT)
        .click();
    h.run();
    assert!(!h.state().1.preview);
}

// --- Tenir les promesses (lot 6) ------------------------------------------------

use anonymiseur::ui::app::{TAGGED_PASTE_DOCUMENT, TAGGED_PASTE_RESTORE, tagged_paste_question};
use anonymiseur::ui::screens::UNVERIFIED_ACTION;
use anonymiseur::ui::screens::review::{
    NEXT_FOLDERS_HINT, NEXT_FOLDERS_SESSION_HINT, NEXT_VALUE, PREVIOUS_VALUE, UNFOLD,
};

/// Libellé d'un nœud (texte lu par les lecteurs d'écran).
fn node_text(n: &egui_kittest::Node<'_>) -> String {
    let a = n.accesskit_node();
    a.label()
        .or_else(|| a.value())
        .map(|t| t.to_string())
        .unwrap_or_default()
}

#[test]
fn verifier_les_valeurs_restantes_avant_le_bilan() {
    let _rendu = rendu();
    // Deux documents, le second affiché : des valeurs restent à décider dans
    // le premier.
    let mut h = app(1280.0, 800.0, |app| {
        analyze_these(app, &["notes.txt", "planning.ods"]);
        ready_to_send(app);
        app.anonymize.select_document(1);
    });
    h.run();
    let n = h.state().anonymize.undecided_count();
    assert!(n >= 2, "{n} valeurs à décider");
    assert!(h.query_by_label("Voir le bilan").is_none());
    let primary = review_label(&h);
    assert_eq!(primary, format!("Vérifier les {n} restantes"));
    // Le bouton principal mène à la première valeur restante, dans son document.
    h.get_by_label(&primary).click();
    h.run();
    let first_doc = h
        .state()
        .anonymize
        .review_documents()
        .into_iter()
        .find(|(_, name)| h.state().anonymize.remaining_in(name) > 0)
        .map(|(i, _)| i)
        .unwrap();
    let st = &h.state().anonymize;
    assert_eq!(st.review.doc, first_doc);
    let current = st.review.current.unwrap();
    assert!(st.is_undecided(current));
    assert_eq!(
        st.queue().into_iter().find(|id| st.is_undecided(*id)),
        Some(current)
    );
    assert_eq!(h.state().workspace.step, Step::Verify);

    // « Voir le bilan quand même » : le Bilan, avec le bandeau ambre.
    h.get_by_label(BILAN_ANYWAY).click();
    h.run();
    assert_eq!(h.state().workspace.step, Step::Bilan);
    let line = h.state().anonymize.unverified_line().unwrap();
    assert!(
        line.starts_with(&format!("{n} valeurs n’ont pas été vérifiées : ")),
        "{line}"
    );
    h.get_by_label(&line);
    // « Les vérifier » ramène dans Vérifier, sur la première valeur restante.
    h.get_by_label(UNVERIFIED_ACTION).click();
    h.run();
    assert_eq!(h.state().workspace.step, Step::Verify);
    assert_eq!(h.state().anonymize.review.current, Some(current));

    // Envoyer : le même bandeau, et la barre le dit si une valeur restera visible.
    h.state_mut().workspace.enter(Step::Send);
    h.run();
    h.get_by_label(&line);
    let visible = h.state().anonymize.undecided_split().1.len();
    let docs = h.state().anonymize.documents();
    let expected = match visible {
        0 => format!("Prêt : {docs} documents à masquer et enregistrer."),
        1 => format!("Prêt : {docs} documents · 1 valeur non vérifiée restera visible"),
        v => format!("Prêt : {docs} documents · {v} valeurs non vérifiées resteront visibles"),
    };
    assert!(
        all_texts(&h).contains(&expected),
        "« {expected} » absent de la barre"
    );

    // Une seule valeur restante : « Vérifier la dernière ».
    h.state_mut().workspace.enter(Step::Verify);
    let session = h.state().session.clone();
    let ids: Vec<usize> = h
        .state()
        .anonymize
        .analysis
        .as_ref()
        .unwrap()
        .candidates
        .iter()
        .filter(|c| h.state().anonymize.is_undecided(c.id))
        .map(|c| c.id)
        .collect();
    for id in ids.iter().skip(1) {
        h.state_mut().anonymize.decide(*id, true, &session);
    }
    h.run();
    assert_eq!(h.state().anonymize.undecided_count(), 1);
    h.get_by_label("Vérifier la dernière");
    // Tout est décidé : « Voir le bilan » redevient l'action principale, et le
    // bandeau disparaît.
    decide_all(&mut h);
    assert!(h.query_by_label(BILAN_ANYWAY).is_none());
    h.get_by_label("Voir le bilan").click();
    h.run();
    assert_eq!(h.state().workspace.step, Step::Bilan);
    assert!(h.query_by_label(UNVERIFIED_ACTION).is_none());
}

#[test]
fn bandeau_des_valeurs_non_verifiees_dit_ce_qui_restera_visible() {
    let _rendu = rendu();
    // Une valeur à décider laissée visible : citée entre guillemets.
    let mut h = app(1280.0, 1600.0, |app| {
        analyze_these(app, &["notes.txt"]);
        app.workspace.enter(Step::Bilan);
    });
    h.run();
    let st = &h.state().anonymize;
    let id = st
        .analysis
        .as_ref()
        .unwrap()
        .candidates
        .iter()
        .map(|c| c.id)
        .find(|id| st.is_undecided(*id))
        .unwrap();
    let value = st.candidate(id).unwrap().value.clone();
    let session = h.state().session.clone();
    h.state_mut().anonymize.set_selected(id, false, &session);
    h.state_mut().anonymize.decided.remove(&id);
    h.run();
    let line = h.state().anonymize.unverified_line().unwrap();
    assert!(line.contains(&format!("(« {value} »")), "{line}");
    h.get_by_label(&line);
    // Le Bilan s'affiche sous le bandeau ; aucun mot réservé.
    assert!(mots_reserves(&line).is_empty());
}

#[test]
fn bilan_rendre_moins_precis_montre_un_exemple_et_la_consequence() {
    let _rendu = rendu();
    let mut h = app(1280.0, 2400.0, |app| {
        analyze_these(app, &BILAN);
        app.workspace.enter(Step::Bilan);
    });
    h.run();
    // Sous « Rendre moins précises … » : un exemple réel, puis la conséquence.
    let note = all_texts(&h)
        .into_iter()
        .find(|t| t.starts_with("Exemple : « "))
        .expect("exemple sous la correction");
    assert!(
        note.ends_with("». Ces valeurs ne reviendront pas dans la réponse de l’IA."),
        "{note}"
    );
    // Après « Tout corriger », objectif « Masquer pour l'IA » : le bandeau vert
    // ne promet plus les valeurs rendues moins précises.
    let mut h = app(1280.0, 800.0, |app| {
        analyze_these(app, &BILAN);
        fix_all(app);
        app.workspace.enter(Step::Bilan);
    });
    h.run();
    assert!(h.state().anonymize.generalized_count() > 0);
    assert!(
        all_texts(&h)
            .iter()
            .any(|t| t
                .ends_with("dans la réponse, sauf celles que vous avez rendues moins précises.")),
        "bandeau vert sans la réserve"
    );
}

/// Réponse d'IA fictive, collée sans clé ouverte.
const REPONSE_A_BALISES: &str =
    "Bonjour [PERSONNE_1], voici le compte rendu de la réunion avec [SOCIETE_1].";

#[test]
fn texte_colle_a_balises_sans_cle_ouverte() {
    let _rendu = rendu();
    // Sans balise : un document, sans question.
    let mut h = app(1280.0, 800.0, |_| {});
    h.run();
    paste(&mut h, "Un texte de Hélène Kaloï, sans aucune balise.");
    assert!(!h.state().tagged_paste_pending());
    assert_eq!(h.state().anonymize.pasted.len(), 1);
    assert_eq!(h.state().workspace.step, Step::Verify);

    // Des balises : la question, et rien n'est ajouté tant qu'on n'a pas choisi.
    let mut h = app(1280.0, 800.0, |_| {});
    h.run();
    paste(&mut h, REPONSE_A_BALISES);
    assert!(h.state().tagged_paste_pending());
    assert_eq!(h.state().anonymize.documents(), 0);
    h.get_by_label(&tagged_paste_question("[PERSONNE_1]"));
    assert_eq!(
        tagged_paste_question("[PERSONNE_1]"),
        "Ce texte contient des balises comme [PERSONNE_1]. Voulez-vous le restaurer avec une clé ?"
    );
    // Échap : ni l'un ni l'autre.
    h.key_press(Key::Escape);
    h.run();
    assert!(!h.state().tagged_paste_pending());
    assert_eq!(h.state().anonymize.documents(), 0);
    // « L'ajouter comme document ».
    paste(&mut h, REPONSE_A_BALISES);
    h.get_by_label(TAGGED_PASTE_DOCUMENT).click();
    h.run();
    assert!(!h.state().tagged_paste_pending());
    assert_eq!(h.state().anonymize.pasted.len(), 1);
    assert_eq!(h.state().workspace.step, Step::Verify);

    // « Ouvrir une clé pour le restaurer » : la clé choisie s'ouvre, le texte
    // est restauré, aucun document n'est ajouté.
    let dir = out_dir("lot6-balises-cle");
    let platform = NullPlatform {
        map: Some(dir.join("Clés").join(KEY_NAME)),
        ..NullPlatform::default()
    };
    let mut h = app_with(1280.0, 800.0, platform, {
        let dir = dir.clone();
        move |app| anonymize_all(app, dir)
    });
    h.run();
    close_dossier(&mut h);
    assert!(!h.state().deanonymize.has_key());
    let reponse = std::fs::read_to_string(exemple("reponse-ia-exemple.md")).unwrap();
    paste(&mut h, &reponse);
    assert!(h.state().tagged_paste_pending());
    h.get_by_label(TAGGED_PASTE_RESTORE).click();
    h.run();
    assert!(!h.state().tagged_paste_pending());
    assert_eq!(h.state().workspace.step, Step::Response);
    assert_eq!(h.state().anonymize.documents(), 0, "pas un document");
    assert_eq!(h.state().deanonymize.pasted, reponse);
    // Mot de passe de la clé (non retenu dans ce test), puis restauration.
    h.state_mut().deanonymize.password = PASSWORD.into();
    h.get_by_label("Ouvrir la clé").click();
    h.run();
    assert!(h.state().deanonymize.is_unlocked());
    let (text, report) = h.state().deanonymize.text_result.clone().unwrap();
    assert!(report.restored > 0 && !text.contains("[PERSONNE_1]"));
}

#[test]
fn accueil_texte_a_balises() {
    let _rendu = rendu();
    // Fenêtre « Ce texte contient des balises » sur l'accueil.
    snap_act(
        "accueil_3_texte_a_balises",
        |_| {},
        |h| paste(h, REPONSE_A_BALISES),
    );
}

#[test]
fn liste_toujours_masquer_reprise_dans_le_dossier_suivant() {
    let _rendu = rendu();
    // Lot 9 : la bibliothèque de termes conserve la liste ; « jusqu'à la
    // fermeture de l'application » ne s'ajoute que pour « Ne pas conserver ».
    assert_eq!(
        NEXT_FOLDERS_HINT,
        "Le masque partout, maintenant et dans les prochains dossiers"
    );
    assert_eq!(
        NEXT_FOLDERS_SESSION_HINT,
        "Le masque partout, maintenant et dans les prochains dossiers, jusqu’à la fermeture de l’application"
    );
    let mut h = app(1280.0, 800.0, |app| analyze_these(app, &["notes.txt"]));
    h.run();
    // « Masquer aussi dans les prochains dossiers » sur « antenne ».
    let session = h.state().session.clone();
    h.state_mut().anonymize.sync_review(&session);
    h.state_mut().anonymize.find_next("antenne", None);
    h.state_mut()
        .anonymize
        .mask_selection(true, &session)
        .unwrap();
    h.run();
    assert_eq!(h.state().anonymize.always.len(), 1);
    // Fermer le dossier ne vide plus la liste.
    close_dossier(&mut h);
    assert_eq!(h.state().anonymize.documents(), 0);
    assert_eq!(h.state().anonymize.always.len(), 1);
    // Un nouveau dossier : la valeur y est cherchée et masquée.
    paste(&mut h, "Le relais antenne de Koné sera visité mardi.");
    let st = &h.state().anonymize;
    let found = st
        .analysis
        .as_ref()
        .unwrap()
        .candidates
        .iter()
        .find(|c| c.value.eq_ignore_ascii_case("antenne"))
        .cloned();
    assert!(
        found.is_some_and(|c| c.selected),
        "« antenne » reprise et masquée"
    );
}

#[test]
fn actions_destructives_entree_annule() {
    let _rendu = rendu();
    // « Fermer le dossier ? » : « Annuler » a le focus, Entrée ne ferme rien.
    let mut h = app(1280.0, 800.0, dossier_with_decision);
    h.run();
    let docs = h.state().anonymize.documents();
    ask_close(&mut h);
    h.run();
    assert!(h.state().close_confirm);
    assert!(
        h.get_by_label("Annuler la fermeture du dossier")
            .accesskit_node()
            .is_focused()
    );
    h.key_press(Key::Enter);
    h.run();
    assert!(!h.state().close_confirm);
    assert_eq!(h.state().anonymize.documents(), docs);
    assert_eq!(h.state().workspace.screen, Screen::Folder);
    // Rouverte : le focus revient sur « Annuler ».
    ask_close(&mut h);
    h.run();
    assert!(
        h.get_by_label("Annuler la fermeture du dossier")
            .accesskit_node()
            .is_focused()
    );

    // Clé expirée : un seul bandeau, la confirmation reprend la date ;
    // « Conserver la clé » a le focus, Entrée ne détruit rien.
    let mut h = app(1280.0, 800.0, |app| {
        anonymize_all(app, out_dir("lot6-cle-expiree"));
        app.workspace.enter(Step::Response);
        if let MapStatus::Unlocked { session, .. } = &mut app.deanonymize.map {
            session.keep_until = Some("2026-05-16".into());
        }
        app.fixed_today = Some(TODAY.into());
    });
    h.run();
    let map = h.state().deanonymize.key_path.clone().unwrap();
    h.get_by_label_contains("La durée de conservation de cette clé est dépassée");
    h.get_by_label("Détruire la clé").click();
    h.run();
    h.run();
    assert!(h.state().deanonymize.destroy_confirm);
    assert!(
        h.query_by_label_contains("La durée de conservation de cette clé est dépassée")
            .is_none(),
        "un seul bandeau"
    );
    h.get_by_label_contains("Sa durée de conservation est dépassée depuis le 16/05/2026.");
    assert!(
        h.get_by_label("Conserver la clé")
            .accesskit_node()
            .is_focused()
    );
    h.key_press(Key::Enter);
    h.run();
    assert!(!h.state().deanonymize.destroy_confirm);
    assert!(map.exists(), "rien n'est détruit");
}

#[test]
fn file_en_panneau_sans_chevauchement_a_900x650() {
    let _rendu = rendu();
    let mut h = app(900.0, 650.0, |app| analyze_these(app, &["notes.txt"]));
    h.run();
    let n = h.state().anonymize.undecided_count();
    let counter = h.get_by_label(&format!("{n} à décider")).rect();
    // Le titre de la valeur courante, sur la ligne du compteur.
    let title = h
        .root()
        .children_recursive()
        .filter(|n| node_text(n).starts_with("« "))
        .map(|n| n.rect())
        .find(|r| (r.center().y - counter.center().y).abs() < 8.0)
        .expect("titre de la valeur courante");
    let row = rects(
        &h,
        &[
            "Masquer",
            "Laisser visible",
            PREVIOUS_VALUE,
            NEXT_VALUE,
            UNFOLD,
        ],
    );
    assert!(
        counter.max.x <= title.min.x + 0.5,
        "le compteur touche le titre"
    );
    let mut previous = ("titre".to_owned(), title);
    for (name, r) in &row {
        assert!(
            previous.1.max.x <= r.min.x + 0.5,
            "« {} » ({:?}) passe sous « {name} » ({r:?})",
            previous.0,
            previous.1
        );
        assert!(r.max.x <= 900.0, "« {name} » sort de la fenêtre");
        previous = (name.clone(), *r);
    }
    // Infobulles des chevrons : leur nom, et la touche.
    hover_label(&mut h, NEXT_VALUE);
    h.get_by_label(&format!("{NEXT_VALUE} (S)"));
    hover_label(&mut h, PREVIOUS_VALUE);
    h.get_by_label(&format!("{PREVIOUS_VALUE} (P)"));
}

#[test]
fn compteurs_remplacements_et_masquees_du_document() {
    let _rendu = rendu();
    // Envoyé : « 37 remplacements » par fichier, plus « valeurs masquées ».
    let mut h = app(1280.0, 1600.0, |app| {
        anonymize_all(app, out_dir("lot6-compteurs"))
    });
    h.run();
    let texts = all_texts(&h);
    assert!(
        texts.iter().any(|t| t.ends_with(" remplacements")),
        "{texts:?}"
    );
    assert!(
        !texts.iter().any(
            |t| t.ends_with(" valeurs masquées") && t.starts_with(|c: char| c.is_ascii_digit())
        ),
        "{texts:?}"
    );
    // Vérifier, plusieurs documents : « Masquées dans ce document · 30 », à côté
    // de « Afficher » sans le toucher.
    let mut h = app(1280.0, 800.0, analyze);
    h.run();
    let n = h.state().anonymize.sure_masked_count();
    let title = h
        .get_by_label(&format!("Masquées dans ce document · {n}"))
        .rect();
    let toggle = h
        .get_all_by_label_contains("les valeurs masquées d’office")
        .next()
        .unwrap()
        .rect();
    assert!(title.max.x <= toggle.min.x + 0.5, "{title:?} {toggle:?}");
    // Un seul document : c'est tout le dossier.
    let mut h = app(1280.0, 800.0, |app| analyze_these(app, &["notes.txt"]));
    h.run();
    let n = h.state().anonymize.sure_masked_count();
    h.get_by_label(&format!("Masquées · {n}"));
}

#[test]
fn dossier_depose_parcouru_recursivement() {
    let _rendu = rendu();
    // Dossier temporaire du test, avec des fichiers fictifs.
    let dir = out_dir("lot6-dossier-depose");
    std::fs::copy(exemple("notes.txt"), dir.join("notes.txt")).unwrap();
    std::fs::create_dir_all(dir.join("Annexes")).unwrap();
    std::fs::copy(
        exemple("export.csv"),
        dir.join("Annexes").join("export.csv"),
    )
    .unwrap();
    std::fs::write(dir.join("notes_masque.txt"), "[PERSONNE_1]").unwrap();
    std::fs::write(dir.join("rapport_anonyme.txt"), "texte").unwrap();
    std::fs::write(dir.join("programme.exe"), "MZ").unwrap();
    std::fs::write(dir.join(KEY_NAME), "clé").unwrap();
    std::fs::create_dir_all(dir.join(".cache")).unwrap();
    std::fs::write(dir.join(".cache").join("brouillon.txt"), "caché").unwrap();
    let mut h = app(1280.0, 800.0, |_| {});
    h.run();
    h.input_mut()
        .dropped_files
        .push(Arc::new(Dropped(dir.clone())));
    h.run();
    let st = &h.state().anonymize;
    let mut names = st.document_names();
    names.sort();
    assert_eq!(names, ["export.csv", "notes.txt"]);
    assert!(st.rejected.is_empty(), "aucun « Fichier illisible »");
    assert!(
        h.state().toasts.texts().contains(
            &"2 fichiers ajoutés, 4 ignorés (format non pris en charge ou déjà produits)."
        ),
        "{:?}",
        h.state().toasts.texts()
    );
    assert_eq!(h.state().workspace.step, Step::Verify);
    assert!(h.state().anonymize.analysis.is_some());
    // La clé du dossier n'est pas ouverte : elle est ignorée.
    assert!(!h.state().deanonymize.has_key());
}

// --- Voir ce qui part (lot 7) ---------------------------------------------------

use anonymiseur::ui::app::{COPY_PREVIEW_LINK, COPY_PREVIEW_TITLE, GOAL_CONFIRM_TEXT};
use anonymiseur::ui::screens::document::KEPT_HINT;
use anonymiseur::ui::screens::review::{INSTRUCTION_ABOVE, INSTRUCTION_RIGHT, LEGEND_HINT};
use anonymiseur::ui::screens::send::{
    COPY_IN_PARTS, COPY_NEXT_PART, INSTRUCTION, INSTRUCTION_SENT,
};
use anonymiseur::ui::screens::verify::{
    ALL_KINDS, KEEP_ALL, MASK_ALL, MATCH_CASE, NEVER_MASK, TABLE_INSTRUCTION, keep_all_question,
};
use anonymiseur::ui::state::workspace::recipient_summary;

/// Première occurrence d'une valeur sûre, masquée d'office, du document
/// affiché, et sa valeur.
fn first_sure_masked(h: &Harness<'_, AnonApp>) -> (Occurrence, usize, String) {
    let st = &h.state().anonymize;
    let view = st.document_view().unwrap();
    let (o, id) = view
        .blocks
        .iter()
        .enumerate()
        .flat_map(|(bi, b)| b.spans.iter().map(move |s| (bi, *s)))
        .find(|(_, s)| s.masked && !st.is_undecided(s.candidate))
        .map(|(bi, s)| {
            (
                Occurrence {
                    block: bi,
                    start: s.start,
                },
                s.candidate,
            )
        })
        .unwrap();
    let value = st.candidate(id).unwrap().value.clone();
    (o, id, value)
}

#[test]
fn bascule_par_clic_notifiee_et_annulable_depuis_la_notification() {
    let _rendu = rendu();
    let mut h = app(1280.0, 800.0, |app| analyze_these(app, &["notes.txt"]));
    h.run();
    // Légende et consigne (plan 7.3, 7.5).
    let texts = all_texts(&h);
    assert!(texts.iter().any(|t| t == LEGEND_HINT), "{texts:?}");
    assert!(texts.iter().any(|t| t == "Laissé visible"));
    assert!(texts.iter().any(|t| t == INSTRUCTION_RIGHT));
    let (o, id, value) = first_sure_masked(&h);
    let label = span_label(&h, o);
    h.get_all_by_label(&label).next().unwrap().click();
    h.run();
    assert!(!is_masked(&h, id));
    let kept_notice = format!("« {value} » reste visible partout.");
    assert_eq!(h.state().toasts.texts(), [kept_notice.as_str()]);
    // « Annuler » dans la notification : l'annulation habituelle (Ctrl+Z).
    h.get_by_label(&format!("Annuler : {kept_notice}")).click();
    h.run();
    assert!(is_masked(&h, id));
    assert_eq!(
        h.state().toasts.texts(),
        ["Annulé : valeur laissée visible."]
    );
    // Laissée visible de nouveau : le survol dit comment la masquer.
    h.get_all_by_label(&label).next().unwrap().click();
    h.run();
    let kept = label.replace(", masqué, ", ", laissé visible, ");
    h.get_all_by_label(&kept).next().unwrap().hover();
    h.run_steps(10);
    h.get_by_label_contains(KEPT_HINT);
    // Masquée de nouveau par un clic : la notification le dit, et seule la
    // dernière décision garde son « Annuler ».
    h.get_all_by_label(&kept).next().unwrap().click();
    h.run();
    assert!(is_masked(&h, id));
    let masked_notice = format!("« {value} » est masquée partout.");
    assert!(h.state().toasts.texts().contains(&masked_notice.as_str()));
    h.get_by_label(&format!("Annuler : {masked_notice}"));
    assert!(
        h.query_by_label(&format!("Annuler : {kept_notice}"))
            .is_none()
    );
    // Une décision prise ailleurs (la file) : plus aucun « Annuler ».
    h.get_by_label("Masquer").click();
    h.run();
    assert!(
        h.query_by_label(&format!("Annuler : {masked_notice}"))
            .is_none()
    );
}

#[test]
fn vue_tableau_menu_ne_jamais_masquer_et_tout_laisser_visible_confirme() {
    let _rendu = rendu();
    let mut h = app(1280.0, 800.0, |app| {
        analyze_these(app, &["notes.txt"]);
        app.anonymize.review.mode = VerifyMode::Table;
    });
    h.run();
    h.get_by_label(MASK_ALL);
    assert!(h.query_by_label("Tout décocher").is_none());
    assert!(h.query_by_label("Tout cocher").is_none());
    // « Respecter la casse » n'est plus une colonne : dans le menu « … ».
    assert!(
        h.query_by_role_and_label(Role::ColumnHeader, MATCH_CASE)
            .is_none()
    );
    h.get_by_role_and_label(Role::ColumnHeader, "Extrait");
    // « … » : « Ne jamais masquer cette valeur », puis « Annuler ».
    let (id, value) = {
        let st = &h.state().anonymize;
        let id = st.visible()[0];
        (id, st.candidate(id).unwrap().value.clone())
    };
    assert!(
        h.query_by_label(&format!("Ne jamais masquer {value}"))
            .is_none()
    );
    let more = format!("Plus d’actions : {value}");
    for on in [true, false] {
        h.get_by_label(&more).click();
        h.run();
        h.get_by_label(MATCH_CASE).click();
        h.run();
        let c = h.state().anonymize.candidate(id).unwrap();
        assert_eq!(c.case_sensitive, on);
    }
    h.get_by_label(&more).click();
    h.run();
    h.get_by_label(NEVER_MASK).click();
    h.run();
    assert!(h.state().anonymize.candidate(id).is_none());
    assert!(h.state().anonymize.never.contains(&value));
    let notice = format!("« {value} » ne sera plus masquée.");
    assert_eq!(h.state().toasts.texts(), [notice.as_str()]);
    h.get_by_label(&format!("Annuler : {notice}")).click();
    h.run();
    assert!(h.state().anonymize.candidate(id).is_some());
    assert!(!h.state().anonymize.never.contains(&value));
    // « Tout laisser visible » : plus de cinq lignes, confirmation ; Échap
    // annule, « Annuler » a le focus.
    let before = h.state().anonymize.selected_count();
    h.get_by_label(KEEP_ALL).click();
    h.run();
    let n = h.state().anonymize.keep_all_confirm.unwrap();
    assert!(n > 5, "{n}");
    h.get_by_label(&keep_all_question(n));
    assert!(
        h.get_by_label("Annuler : garder les valeurs masquées")
            .accesskit_node()
            .is_focused()
    );
    h.key_press(Key::Escape);
    h.run();
    assert!(h.state().anonymize.keep_all_confirm.is_none());
    assert_eq!(h.state().anonymize.selected_count(), before);
    assert_eq!(
        h.state().workspace.step,
        Step::Verify,
        "Échap ne quitte pas l'étape"
    );
    h.get_by_label(KEEP_ALL).click();
    h.run();
    h.get_by_label("Les laisser visibles").click();
    h.run();
    assert_eq!(h.state().anonymize.selected_count(), 0);
    // Cinq lignes ou moins (après recherche) : sans confirmation.
    h.state_mut().anonymize.search = value.clone();
    h.run();
    h.get_by_label(MASK_ALL).click();
    h.run();
    assert!(is_masked(&h, id));
    h.get_by_label(KEEP_ALL).click();
    h.run();
    assert!(h.state().anonymize.keep_all_confirm.is_none());
    assert!(!is_masked(&h, id));
}

/// Fenêtre basse : consigne en infobulle, types dans un menu à côté des états,
/// et plus de lignes visibles ; l'extrait garde sa colonne.
#[test]
fn vue_tableau_resserree_dans_une_fenetre_basse() {
    let _rendu = rendu();
    let mut h = app(900.0, 650.0, |app| {
        analyze_these(app, &FICHIERS);
        app.anonymize.review.mode = VerifyMode::Table;
    });
    h.run();
    assert!(!has_text(&h, TABLE_INSTRUCTION));
    h.get_by_role_and_label(Role::ColumnHeader, "Extrait");
    let menu = h.get_by_label(ALL_KINDS).rect();
    let state = h.get_by_label_contains("À décider (").rect();
    assert!(
        (menu.center().y - state.center().y).abs() < 2.0,
        "une ligne"
    );
    let action = h.get_by_label("Accueil").rect().min.y;
    let rows = h
        .get_all_by_label_contains("Plus d’actions : ")
        .filter(|n| n.rect().max.y < action)
        .count();
    assert!(rows >= 3, "{rows} lignes visibles");
    // Le menu filtre par type et reste ouvert pendant qu'on coche.
    h.get_by_label(ALL_KINDS).click();
    h.run();
    h.get_by_label_contains("Personnes (").click();
    h.run();
    h.get_by_label_contains("Lieux (").click();
    h.run();
    assert_eq!(h.state().anonymize.family_filter.len(), 2);
    h.get_by_label("2 types");
    h.get_by_label(ALL_KINDS).click();
    h.run();
    assert!(h.state().anonymize.family_filter.is_empty());
}

/// Fenêtre basse : l'image à masquer tient entière dans la zone visible, son
/// explication est repliée derrière l'aide.
#[test]
fn image_entiere_dans_une_fenetre_basse() {
    use anonymiseur::ui::screens::images::{ZONES_HELP, ZONES_TEXT};
    let _rendu = rendu();
    let mut h = app(900.0, 650.0, |app| {
        analyze_these(app, &["carte-visite.png"]);
    });
    h.run();
    assert!(!has_text(&h, ZONES_TEXT));
    let image = h.get_by_label_contains("Aperçu de carte-visite.png").rect();
    let action = h.get_by_label("Accueil").rect().min.y;
    assert!(image.max.y < action, "{image:?}, barre à {action}");
    assert!(image.height() >= 200.0, "{image:?}");
    h.get_by_label(ZONES_HELP).click();
    h.run();
    assert!(has_text(&h, ZONES_TEXT));
    // Fenêtre habituelle : l'explication est là d'office.
    let mut h = app(1280.0, 800.0, |app| {
        analyze_these(app, &["carte-visite.png"]);
    });
    h.run();
    assert!(has_text(&h, ZONES_TEXT));
    assert!(h.query_by_label(ZONES_HELP).is_none());
}

#[test]
fn laissees_visibles_listees_sous_masquees_sans_cacher_la_decision() {
    let _rendu = rendu();
    for (w, hh) in [(1280.0, 800.0), (900.0, 650.0)] {
        let mut h = app(w, hh, |app| {
            analyze_these(app, &["notes.txt"]);
            app.anonymize.sync_review(&app.session);
            // Une valeur sûre laissée visible.
            let session = app.session.clone();
            let st = &mut app.anonymize;
            let sure = st
                .sure_values()
                .into_iter()
                .find(|id| st.candidate(*id).is_some_and(|c| c.selected))
                .unwrap();
            st.set_selected(sure, false, &session);
            st.review.kept_open = true;
            st.review.queue_open = true;
        });
        h.run();
        let screen = format!("{w} × {hh}");
        let kept = h.state().anonymize.kept_values();
        assert!(!kept.is_empty());
        let n = kept.len();
        let instruction = if w >= 1280.0 {
            INSTRUCTION_RIGHT
        } else {
            INSTRUCTION_ABOVE
        };
        // Fenêtre basse : la consigne laisse sa place aux documents, elle est
        // dans l'infobulle du sélecteur de vue.
        assert_eq!(has_text(&h, instruction), hh >= 720.0, "{screen}");
        h.get_by_label(&format!("Laissées visibles · {n}"));
        // La carte de décision reste entière, au-dessus de la barre d'action.
        let action = h.get_by_label("Accueil").rect();
        for b in ["Masquer", "Laisser visible"] {
            let r = h.get_by_label(b).rect();
            assert!(r.max.y < action.min.y - 8.0, "{screen} : « {b} »");
        }
        if w >= 1280.0 {
            let toggle = h
                .get_all_by_label_contains("les valeurs laissées visibles")
                .next()
                .unwrap()
                .rect();
            for b in ["Masquer", "Laisser visible"] {
                assert!(h.get_by_label(b).rect().max.y <= toggle.min.y, "{screen}");
            }
        }
        // Un bouton « Masquer » par ligne.
        let first = kept[0];
        let value = h.state().anonymize.candidate(first).unwrap().value.clone();
        h.get_by_label(&format!("Masquer {value}")).click();
        h.run();
        assert!(is_masked(&h, first), "{screen}");
        assert!(!h.state().anonymize.kept_values().contains(&first));
    }
}

#[test]
fn etapes_a_la_meme_place_d_un_ecran_a_l_autre() {
    let _rendu = rendu();
    let centers = |h: &Harness<'_, AnonApp>| -> Vec<f32> {
        ["Vérifier", "Bilan", "Envoyer", "Réponse"]
            .iter()
            .map(|s| h.get_by_role_and_label(Role::Tab, s).rect().center().x)
            .collect()
    };
    // Vérifier, sans rien à annuler.
    let mut h = app(1280.0, 800.0, analyze);
    h.run();
    let verify = centers(&h);
    // « Annuler » a sa place, grisé.
    assert!(h.get_by_label("Annuler").accesskit_node().is_disabled());
    // Envoyer, deux étapes faites et une décision à annuler.
    let mut h = app(1280.0, 800.0, |app| {
        analyze(app);
        let session = app.session.clone();
        app.anonymize.sync_review(&session);
        let id = app.anonymize.sure_values()[0];
        app.anonymize.toggle(id, &session);
        ready_to_send(app);
        app.workspace.enter(Step::Send);
    });
    h.run();
    assert!(!h.get_by_label("Annuler").accesskit_node().is_disabled());
    let send = centers(&h);
    for (a, b) in verify.iter().zip(&send) {
        assert!((a - b).abs() < 0.5, "Vérifier {verify:?}, Envoyer {send:?}");
    }
    // Analyse en cours : « Annuler » grisé, les étapes à leur place.
    let mut h = app(1280.0, 800.0, |app| {
        let paths = vec![exemple("notes.txt")];
        app.anonymize
            .add_files(paths.into_iter().map(file_entry), &[]);
        app.anonymize.busy = Some(Busy::Analyzing);
        app.workspace.enter(Step::Verify);
    });
    h.run();
    // Deux « Annuler » : celui du traitement, actif, et celui de l'en-tête,
    // grisé, à sa place.
    assert!(
        h.get_all_by_label("Annuler")
            .any(|n| n.rect().max.y <= 72.0 && n.accesskit_node().is_disabled())
    );
    let busy = centers(&h);
    for (a, b) in verify.iter().zip(&busy) {
        assert!((a - b).abs() < 0.5, "Vérifier {verify:?}, analyse {busy:?}");
    }
}

#[test]
fn envoye_montre_le_texte_exact_qui_sera_copie() {
    let _rendu = rendu();
    let out = out_dir("texte-exact");
    let mut h = app(1280.0, 1600.0, |app| {
        anonymize_all(app, out.clone());
        neutralize_paths(app);
    });
    h.run();
    h.get_by_label("Joindre les fichiers dans votre IA");
    h.get_by_label("Coller le texte dans votre IA");
    // Les documents sont enregistrés : la consigne ne demande plus de le faire.
    assert!(has_text(&h, INSTRUCTION_SENT));
    assert!(!has_text(&h, INSTRUCTION));
    // Rien n'est copié avant un clic : l'écran demande de le faire.
    h.get_by_label("Copiez le texte masqué, puis collez-le dans la conversation.");
    assert!(all_texts(&h).iter().all(|t| !t.contains("est copié")));
    assert!(h.state().anonymize.report.as_ref().unwrap().delivered() > 0);
    assert!(
        !output_commands(&h)
            .iter()
            .any(|c| matches!(c, egui::OutputCommand::CopyText(_)))
    );
    assert!(h.query_by_label("Explication pour l’IA").is_none());
    let files = std::fs::read_dir(&out).unwrap().count();
    h.get_by_label(COPY_PREVIEW_LINK).click();
    h.run();
    assert!(h.state().copy_preview_open());
    h.get_by_label(COPY_PREVIEW_TITLE);
    // Le nombre de mots, comme sur le bouton (plan 9.2).
    h.get_by_label_contains(
        "Lecture seule : c’est ce que « Copier le texte pour l’IA » met dans le presse-papiers \
(environ ",
    );
    // Le texte de « Copier le texte pour l'IA », phrase d'explication comprise.
    let instruction = anon_engine::ai_instruction().trim_end().to_owned();
    assert!(
        all_texts(&h)
            .iter()
            .any(|t| t.starts_with(&instruction) && t.contains("--- Document 1 ---")),
        "texte exact"
    );
    // Échap la ferme.
    h.key_press(Key::Escape);
    h.run();
    assert!(!h.state().copy_preview_open());
    assert_eq!(h.state().workspace.step, Step::Send);
    // « Copier » : la même copie que « Copier le texte pour l'IA ».
    h.get_by_label(COPY_PREVIEW_LINK).click();
    h.run();
    h.get_by_label("Copier").click();
    h.run();
    assert!(!h.state().copy_preview_open());
    assert!(
        h.state()
            .toasts
            .texts()
            .iter()
            .any(|t| t.starts_with("Texte pour l’IA copié : "))
    );
    // Rien n'est écrit sur le disque.
    assert_eq!(std::fs::read_dir(&out).unwrap().count(), files);
}

#[test]
fn changer_d_objectif_apres_l_enregistrement_demande_confirmation() {
    let _rendu = rendu();
    let mut h = app(1280.0, 800.0, |app| {
        anonymize_all(app, out_dir("objectif-apres-envoi"));
    });
    h.run();
    assert!(h.state().anonymize.report.is_some());
    open_chip(&mut h);
    // Une phrase sous chaque destinataire.
    for r in anon_core::Recipient::ALL {
        h.get_by_label(recipient_summary(*r));
    }
    h.get_by_label(Goal::Anonymize.label()).click();
    h.run();
    assert_eq!(h.state().goal_confirm, Some(Goal::Anonymize));
    h.get_by_label(GOAL_CONFIRM_TEXT);
    assert!(
        h.get_by_label("Garder l’objectif actuel")
            .accesskit_node()
            .is_focused()
    );
    // Échap : rien ne change.
    h.key_press(Key::Escape);
    h.run();
    assert_eq!(h.state().goal_confirm, None);
    assert_eq!(h.state().workspace.goal, Goal::Mask);
    assert!(h.state().anonymize.report.is_some());
    // « Changer » : l'objectif change, les fichiers enregistrés sont oubliés.
    open_chip(&mut h);
    h.get_by_label(Goal::Anonymize.label()).click();
    h.run();
    h.get_by_label("Confirmer le changement d’objectif").click();
    h.run();
    assert_eq!(h.state().workspace.goal, Goal::Anonymize);
    assert!(h.state().anonymize.report.is_none());
    // Avant l'enregistrement : sans confirmation.
    let mut h = app(1280.0, 800.0, analyze);
    h.run();
    open_chip(&mut h);
    h.get_by_label(Goal::Anonymize.label()).click();
    h.run();
    assert_eq!(h.state().goal_confirm, None);
    assert_eq!(h.state().workspace.goal, Goal::Anonymize);
}

#[test]
fn pied_de_page_et_reconnaissance_des_noms() {
    let _rendu = rendu();
    let mut h = app(1280.0, 800.0, |_| {});
    h.run();
    let ia = h.state().ia.unwrap();
    let label = ia.label();
    let state = if cfg!(feature = "ia") {
        "active"
    } else {
        "inactive"
    };
    assert_eq!(
        label,
        format!("Reconnaissance des noms sur cet ordinateur : {state}")
    );
    h.get_by_label(label);
    assert!(
        all_texts(&h)
            .iter()
            .all(|t| !t.contains("Détection de noms par IA"))
    );
    let _ = IaStatus::Indisponible.detail();
}

#[test]
fn balise_inconnue_au_dessus_des_colonnes_meme_a_900x650() {
    let _rendu = rendu();
    for (w, hh) in [(1280.0, 800.0), (900.0, 650.0)] {
        let mut h = app(w, hh, |app| {
            anonymize_all(app, out_dir("balise-inconnue"));
            app.workspace.enter(Step::Response);
            let engine = app.engine.clone().unwrap();
            app.deanonymize.pasted =
                std::fs::read_to_string(exemple("reponse-ia-exemple.md")).unwrap();
            app.deanonymize
                .restore_text_marked(|t, s| engine.restore_text_marked(t, s))
                .unwrap();
        });
        h.run();
        let screen = format!("{w} × {hh}");
        let all = all_texts(&h);
        assert!(
            all.iter()
                .any(|t| t == "Collez la réponse de l’IA : les vrais noms reviennent."),
            "{screen}"
        );
        let banner = h
            .get_by_label_contains(
                "1 balise ne figure pas dans la clé : [PERSONNE_99]. L’IA l’a peut-être inventée.",
            )
            .rect();
        let action = h.get_by_label("Retour").rect();
        assert!(banner.max.y < action.min.y, "{screen} : bandeau caché");
        let restored = h.get_by_label("Réponse restaurée").rect();
        assert!(
            banner.max.y < restored.min.y,
            "{screen} : au-dessus des colonnes"
        );
        assert!(h.query_by_label("Copier").is_none(), "{screen}");
    }
}

#[test]
fn envoyer_liste_les_fichiers_produits() {
    let _rendu = rendu();
    let mut h = app(1280.0, 1600.0, |app| {
        analyze(app);
        ready_to_send(app);
        app.workspace.enter(Step::Send);
    });
    h.run();
    let all = all_texts(&h);
    assert!(
        all.iter()
            .any(|t| t == "Enregistrez les documents masqués, puis collez-les dans votre IA.")
    );
    h.get_by_label("contrat-prestation.docx → contrat-prestation_masque.docx");
    h.get_by_label("notes.txt → notes_masque.txt");
    h.get_by_label_contains(
        "Pour ouvrir la clé sur un autre ordinateur, choisissez « Noter la phrase de passe ».",
    );
    // Plus de cinq fichiers : la liste est repliée.
    let mut h = app(1280.0, 1600.0, |app| {
        analyze_these(
            app,
            &[
                "contrat-prestation.docx",
                "notes.txt",
                "export.csv",
                "planning.ods",
                "compte-rendu.odt",
                "compte-rendu-conseil.txt",
            ],
        );
        ready_to_send(app);
        app.workspace.enter(Step::Send);
    });
    h.run();
    assert!(h.query_by_label("notes.txt → notes_masque.txt").is_none());
    h.get_by_label("Afficher les 6 fichiers produits").click();
    h.run();
    h.get_by_label("notes.txt → notes_masque.txt");
}

#[test]
fn images_zones_ajoutees_numerotees() {
    let _rendu = rendu();
    let mut h = app(1280.0, 1600.0, |app| {
        analyze_these(app, &["carte-visite.png"]);
        let info = app.anonymize.images()[0].clone();
        app.anonymize.add_mask(
            &info.file,
            &info.name,
            PixelRect {
                x: 50,
                y: 160,
                w: 500,
                h: 70,
            },
        );
    });
    h.run();
    h.get_by_label("Zone ajoutée 1");
    h.get_by_label("Retirer la zone ajoutée 1");
    assert!(all_texts(&h).iter().all(|t| !t.contains(" px)")));
    // Une seule consigne de tracé.
    let traces = all_texts(&h)
        .iter()
        .filter(|t| t.contains("Tracez un rectangle"))
        .count();
    assert_eq!(traces, 1);
    // La valeur à décider a sa zone sur l'image.
    if h.state().anonymize.undecided_count() > 0 {
        assert!(!h.state().anonymize.pending_zones(0).is_empty());
    }
}

#[test]
fn apercu_retenu_d_un_dossier_a_l_autre() {
    let _rendu = rendu();
    let mut h = app(1280.0, 800.0, |app| analyze_these(app, &["notes.txt"]));
    h.run();
    h.get_by_role_and_label(Role::RadioButton, APERCU).click();
    h.run();
    assert!(h.state().prefs.ai_preview);
    close_dossier(&mut h);
    analyze_these(h.state_mut(), &["notes.txt"]);
    h.run();
    assert!(h.state().anonymize.review.preview, "le choix est retenu");
    // La vérification du presse-papiers part du même choix.
    let (mut h, clip, keys) = express_app(1280.0, 800.0, |app| {
        app.prefs.ai_preview = true;
        app.anonymize.always = vec![("Léo".into(), EntityKind::Personne)];
    });
    h.run();
    clip.set_text(COPIE);
    keys.press(Action::Mask);
    h.run();
    let preview = h
        .state()
        .express
        .with_review(|r| r.preview)
        .unwrap_or(false);
    assert!(preview);
    // Compteur unique dans la fenêtre : « 1 restante ».
    let mut w = review_window(ThemeChoice::Light);
    w.run();
    w.get_by_label("1 restante");
}

#[test]
fn bilan_continuer_sans_corriger_dit_ce_qui_reste() {
    let _rendu = rendu();
    let mut h = app(1280.0, 800.0, |app| {
        analyze_these(app, &BILAN);
        app.workspace.enter(Step::Bilan);
    });
    h.run();
    h.run();
    let latest = h.state().anonymize.bilan.latest.clone().unwrap();
    let consequence = anonymiseur::ui::state::bilan::skip_consequence(&latest.assessment).unwrap();
    h.get_by_label_contains("Continuer sans corriger : les ");
    h.get_by_label("Continuer sans corriger").hover();
    h.run_steps(10);
    assert!(
        h.query_all_by_label(&consequence).count() >= 1,
        "{consequence}"
    );
    assert!(
        all_texts(&h)
            .iter()
            .all(|t| !t.contains("en bas de la fenêtre"))
    );
    // Rien à deviner : le repli n'apparaît pas.
    let guesses = anonymiseur::ui::state::bilan::guesses(&h.state().anonymize, &latest);
    if guesses.is_empty() {
        assert!(
            h.query_by_label_contains("Ce que l’IA pourrait deviner")
                .is_none()
        );
    } else {
        h.get_by_label_contains("Ce que l’IA pourrait deviner");
    }
    // Tout corrigé : plus rien à deviner, pas de repli « (0) ».
    let mut h = app(1280.0, 800.0, |app| {
        analyze_these(app, &BILAN);
        app.workspace.enter(Step::Bilan);
        assess_now(app);
        fix_all(app);
    });
    h.run();
    let latest = h.state().anonymize.bilan.latest.clone().unwrap();
    if anonymiseur::ui::state::bilan::guesses(&h.state().anonymize, &latest).is_empty() {
        assert!(
            h.query_by_label_contains("Ce que l’IA pourrait deviner")
                .is_none(),
            "corrigé : pas de repli vide"
        );
    }
}

// --- Instantanés du lot 7 ---------------------------------------------------------

#[test]
fn verify_kept_list_open() {
    let _rendu = rendu();
    snap("dossier_1g_laissees_visibles", |app| {
        analyze_these(app, &["notes.txt"]);
        app.anonymize.sync_review(&app.session);
        let session = app.session.clone();
        let st = &mut app.anonymize;
        let sure = st
            .sure_values()
            .into_iter()
            .find(|id| st.candidate(*id).is_some_and(|c| c.selected))
            .unwrap();
        st.set_selected(sure, false, &session);
        st.review.kept_open = true;
        st.review.queue_open = true;
    });
}

#[test]
fn verify_less_precise_in_text() {
    let _rendu = rendu();
    // Une valeur rendue moins précise, lue dans le texte tel qu'il partira.
    snap("dossier_1h_forme_moins_precise_dans_le_texte", |app| {
        analyze_these(app, &["notes.txt"]);
        let session = app.session.clone();
        let st = &mut app.anonymize;
        for id in st.visible() {
            let general = st
                .candidate(id)
                .is_some_and(|c| matches!(c.kind, EntityKind::Age | EntityKind::Montant));
            if general {
                assert!(st.set_generalized(id, true, &session));
            }
        }
        st.sync_review(&session);
        st.set_preview(true);
    });
}

#[test]
fn verify_table_keep_all_confirm() {
    let _rendu = rendu();
    snap("dossier_1i_tout_laisser_visible", |app| {
        analyze(app);
        app.anonymize.review.mode = VerifyMode::Table;
        let n = app.anonymize.visible_changes(false);
        app.anonymize.keep_all_confirm = Some(n);
    });
}

/// Long dossier (plan 9.2) : au-delà de `LONG_TEXT_WORDS` mots, « Copier en
/// plusieurs parties » copie la première partie, puis « Copier la partie
/// suivante » les autres, chacune avec la phrase pour l'IA et « Partie N sur M ».
#[test]
fn long_dossier_copie_en_plusieurs_parties() {
    let _rendu = rendu();
    let paragraph = |k: usize| {
        (0..2_500)
            .map(|i| format!("mot{k}x{i}"))
            .collect::<Vec<_>>()
            .join(" ")
    };
    let long = (0..5).map(paragraph).collect::<Vec<_>>().join("\n");
    let ai = anon_engine::AiText::new(&[long]);
    assert_eq!(ai.parts.len(), 3);
    let mut h = app(1280.0, 1600.0, |app| {
        anonymize_all(app, out_dir("texte-en-parties"));
        neutralize_paths(app);
        if let Some(r) = app.anonymize.report.as_mut() {
            r.ai_text = Some(ai.clone());
        }
    });
    h.run();
    let words = anon_engine::approx_words(ai.words);
    assert_eq!(words, "environ 12 500 mots");
    assert!(h.query_by_label(COPY_NEXT_PART).is_none());
    h.get_by_label(&format!("{COPY_IN_PARTS} ({words})"))
        .click();
    h.run();
    assert!(
        toast_texts(&h).contains("Partie 1 sur 3 copiée : collez-la"),
        "{}",
        toast_texts(&h)
    );
    assert!(has_text(&h, "Partie 1 sur 3 copiée."));
    shot(&mut h, "dossier_3j_copie_en_plusieurs_parties");
    h.get_by_label(COPY_NEXT_PART).click();
    h.run();
    assert!(has_text(&h, "Partie 2 sur 3 copiée."));
    h.get_by_label(COPY_NEXT_PART).click();
    h.run();
    assert!(toast_texts(&h).contains("Partie 3 sur 3 copiée : c’est la dernière."));
    assert!(has_text(&h, "Partie 3 sur 3 copiée."));
    assert!(
        h.query_by_label(COPY_NEXT_PART).is_none(),
        "plus de partie à copier"
    );
    // La fenêtre « Texte exact qui sera copié » le dit aussi.
    h.get_by_label(COPY_PREVIEW_LINK).click();
    h.run();
    assert!(has_text(
        &h,
        &format!(
            "Lecture seule : c’est ce que « Copier en plusieurs parties » met dans le \
presse-papiers, en 3 parties ({words})."
        )
    ));
    // Chaque partie commence par la phrase pour l'IA.
    for (i, part) in ai.parts.iter().enumerate() {
        assert!(part.starts_with(anon_engine::ai_instruction().trim_end()));
        assert!(part.contains(&format!("Partie {} sur 3.", i + 1)));
    }
}

#[test]
fn sent_copy_preview() {
    let _rendu = rendu();
    let mut results = SnapshotResults::new();
    for (w, hh, label, theme) in SIZES {
        let mut h = app(w, hh, |app| {
            app.prefs.theme = theme;
            anonymize_all(app, out_dir("instantane-texte-exact"));
            neutralize_paths(app);
        });
        h.run();
        h.get_by_label(COPY_PREVIEW_LINK).click();
        h.run();
        h.run();
        shot(&mut h, format!("dossier_3i_texte_exact_copie_{label}"));
        results.extend_harness(&mut h);
    }
    results.unwrap();
}

#[test]
fn goal_change_confirm() {
    let _rendu = rendu();
    snap("dossier_6b_changer_d_objectif", |app| {
        anonymize_all(app, out_dir("instantane-objectif"));
        app.goal_confirm = Some(Goal::Anonymize);
    });
}

#[test]
fn home_with_resumable_folder() {
    let _rendu = rendu();
    // Un dossier est ouvert : l'accueil propose de le reprendre.
    snap("accueil_4_dossier_en_cours", |app| {
        analyze(app);
        app.workspace.home();
    });
}

// --- Bibliothèque de termes, À propos, édition Lite (lot 9) ---------------------

use anon_vault::library::{LIBRARY_FILE_NAME, LIBRARY_KEY_ID, Library, open_library};
use anonymiseur::ui::app::{
    ABOUT_TITLE, ASK_DONT_KEEP, ASK_TEXT, ASK_TITLE, COPY_LINK, COPY_PHRASE, EXPORT, IMPORT,
    LIBRARY_TITLE, LINK_COPIED, LITE_PILL, LITE_TIP, MERGE, NOTES_TITLE, PHRASE_COPIED,
    RELEASES_URL, SEE_RELEASES, UNLOCK, version_line,
};
use anonymiseur::ui::screens::verify::always_card_text;
use anonymiseur::ui::state::library::{Exported, ImportDraft, Persistence};
use std::path::Path;

/// Panneau de la bibliothèque ouvert sur des listes d'exemple, sans fichier : l'état
/// `persistence` et un emplacement affiché, rien n'est écrit.
fn library_screen(app: &mut AnonApp, persistence: Persistence) {
    app.anonymize.always = vec![
        ("Projet Nautilus".to_owned(), EntityKind::Societe),
        ("Anse Vata".to_owned(), EntityKind::Lieu),
    ];
    app.anonymize.never = vec!["Bonjour".to_owned(), "Hélène".to_owned()];
    app.library.persistence = persistence;
    app.library.path = Some(PathBuf::from("C:/Documents/Anonymiseur").join(LIBRARY_FILE_NAME));
    app.library.open = true;
}

/// Nom accessible du bouton « Conserver » de la fenêtre de proposition.
const CONSERVER: &str = "Conserver la bibliothèque de termes";

/// Fichier de bibliothèque propre au test, dans un dossier « Anonymiseur »
/// temporaire : jamais le vrai dossier Documents. Le trousseau de l'application
/// est en mémoire dans les tests : jamais le vrai trousseau.
fn library_file(tag: &str) -> PathBuf {
    out_dir(&format!("bibliotheque-{tag}"))
        .join("Anonymiseur")
        .join(LIBRARY_FILE_NAME)
}

fn library_platform(path: &Path) -> NullPlatform {
    NullPlatform {
        library: Some(path.to_path_buf()),
        ..NullPlatform::default()
    }
}

fn library_app(path: &Path, setup: impl FnOnce(&mut AnonApp)) -> Harness<'static, AnonApp> {
    library_app_with(1280.0, 800.0, library_platform(path), setup)
}

fn library_app_with(
    width: f32,
    height: f32,
    platform: NullPlatform,
    setup: impl FnOnce(&mut AnonApp),
) -> Harness<'static, AnonApp> {
    app_with(width, height, platform, |a| {
        setup(a);
        neutralize_paths(a);
    })
}

/// Ajoute un terme à « Toujours masquer » comme le fait la carte de Vérifier,
/// sans analyse affichée (rien à relancer).
fn add_always(h: &mut Harness<'static, AnonApp>, term: &str, kind: EntityKind) {
    let st = &mut h.state_mut().anonymize;
    st.always_term = term.to_owned();
    st.always_kind = kind;
    st.add_always().unwrap();
    h.run();
}

fn add_never(h: &mut Harness<'static, AnonApp>, term: &str) {
    h.state_mut().anonymize.never.push(term.to_owned());
    h.run();
}

fn has_text(h: &Harness<'_, AnonApp>, text: &str) -> bool {
    all_texts(h).iter().any(|t| t == text)
}

fn toast_texts(h: &Harness<'_, AnonApp>) -> String {
    h.state().toasts.texts().join(" | ")
}

fn stored_phrase(h: &Harness<'_, AnonApp>) -> String {
    h.state()
        .keychain()
        .unwrap()
        .recall(LIBRARY_KEY_ID)
        .unwrap()
        .unwrap()
        .as_str()
        .to_owned()
}

fn on_disk(path: &Path, phrase: &str) -> Library {
    open_library(&std::fs::read(path).unwrap(), phrase).unwrap()
}

/// Bibliothèque conservée avec deux termes « Toujours masquer » et deux valeurs
/// « Ne jamais masquer » : le parcours de l'utilisateur, jusqu'à « Conserver ».
fn kept_library(h: &mut Harness<'static, AnonApp>) {
    add_always(h, "Projet Nautilus", EntityKind::Societe);
    assert!(h.state().library.asking, "première valeur : la proposition");
    h.get_by_label(CONSERVER).click();
    h.run();
    assert_eq!(h.state().library.persistence, Persistence::Stored);
    add_always(h, "Anse Vata", EntityKind::Lieu);
    add_never(h, "Bonjour");
    add_never(h, "Hélène");
}

#[test]
fn bibliotheque_proposee_a_la_premiere_valeur_puis_conservee() {
    let _rendu = rendu();
    let path = library_file("proposition");
    let mut h = library_app(&path, |_| {});
    h.run();
    assert!(
        !h.state().library.asking && !path.exists(),
        "rien à proposer d'abord"
    );
    add_always(&mut h, "Projet Nautilus", EntityKind::Societe);
    assert!(h.state().library.asking);
    assert!(has_text(&h, ASK_TITLE) && has_text(&h, ASK_TEXT));
    assert!(!path.exists(), "rien n'est écrit avant la réponse");
    shot(&mut h, "bibliotheque_1_proposition");

    h.get_by_label(CONSERVER).click();
    h.run();
    assert_eq!(h.state().library.persistence, Persistence::Stored);
    assert!(!h.state().library.asking && path.exists());
    assert!(
        toast_texts(&h).contains("Bibliothèque conservée"),
        "{}",
        toast_texts(&h)
    );
    // Le fichier est chiffré, avec la phrase rangée dans le trousseau.
    let bytes = std::fs::read(&path).unwrap();
    assert!(!String::from_utf8_lossy(&bytes).contains("Nautilus"));
    let phrase = stored_phrase(&h);
    assert_eq!(
        on_disk(&path, &phrase).always_terms(),
        vec![("Projet Nautilus".to_owned(), EntityKind::Societe)]
    );
    // Chaque modification réécrit le fichier, sans fichier temporaire à côté.
    add_never(&mut h, "Bonjour");
    assert!(!h.state().library.asking, "une seule proposition");
    assert_eq!(
        on_disk(&path, &phrase).never_terms(),
        vec!["Bonjour".to_owned()]
    );
    assert_eq!(
        std::fs::read_dir(path.parent().unwrap()).unwrap().count(),
        1
    );
    // Retirer un terme (ici par « Annuler ») réécrit aussi.
    h.state_mut().anonymize.always.clear();
    h.run();
    assert!(on_disk(&path, &phrase).always.is_empty());
}

#[test]
fn ne_pas_conserver_ne_garde_rien_sur_le_disque() {
    let _rendu = rendu();
    let path = library_file("session");
    // Carte « Masquées dans tous les dossiers » : sans choix, rien sur la fermeture.
    let mut h = library_app_with(1280.0, 2400.0, library_platform(&path), |app| {
        analyze_these(app, &["notes.txt"]);
        app.anonymize.review.mode = VerifyMode::Table;
    });
    h.run();
    assert!(has_text(&h, &always_card_text(false)));
    assert!(!always_card_text(false).contains("fermeture"));
    h.state_mut().anonymize.always_term = "Pacifique".into();
    h.get_by_label("Ajouter à la liste").click();
    h.run();
    assert!(h.state().library.asking);
    h.get_by_label(ASK_DONT_KEEP).click();
    h.run();
    assert_eq!(h.state().library.persistence, Persistence::SessionOnly);
    assert!(!h.state().library.asking && !path.exists());
    assert!(
        h.state()
            .keychain()
            .unwrap()
            .recall(LIBRARY_KEY_ID)
            .unwrap()
            .is_none()
    );
    // Choisi : la carte dit « jusqu'à la fermeture de l'application ».
    assert!(has_text(&h, &always_card_text(true)));
    assert!(always_card_text(true).contains("jusqu’à la fermeture de l’application"));
    // La question ne revient pas.
    h.state_mut().anonymize.always_term = "Corail".into();
    h.get_by_label("Ajouter à la liste").click();
    h.run();
    assert!(!h.state().library.asking && !path.exists());

    // Échap ne conserve rien non plus.
    let path = library_file("echap");
    let mut h = library_app(&path, |_| {});
    h.run();
    add_always(&mut h, "Projet Nautilus", EntityKind::Societe);
    assert!(h.state().library.asking);
    h.key_press(Key::Escape);
    h.run();
    assert_eq!(h.state().library.persistence, Persistence::SessionOnly);
    assert!(!h.state().library.asking && !path.exists());
}

#[test]
fn bibliotheque_rechargee_en_silence_au_demarrage() {
    let _rendu = rendu();
    let path = library_file("redemarrage");
    let mut h = library_app(&path, |_| {});
    h.run();
    kept_library(&mut h);
    let phrase = stored_phrase(&h);
    let always = h.state().anonymize.always.clone();
    let never = h.state().anonymize.never.clone();
    assert_eq!(always.len(), 2);
    assert_eq!(never.len(), 2);
    drop(h);

    // Nouvelle application : la phrase est dans le trousseau, la bibliothèque s'ouvre
    // sans fenêtre.
    let mut next = library_app(&path, |app| {
        app.keychain()
            .unwrap()
            .remember(LIBRARY_KEY_ID, &phrase)
            .unwrap();
        app.library_startup();
    });
    next.run();
    assert_eq!(next.state().library.persistence, Persistence::Stored);
    assert_eq!(next.state().anonymize.always, always);
    assert_eq!(next.state().anonymize.never, never);
    assert!(!next.state().library.asking && !next.state().library.open);
    // Les listes alignées : rien n'est réécrit (mêmes octets).
    let before = std::fs::read(&path).unwrap();
    next.run();
    assert_eq!(std::fs::read(&path).unwrap(), before);
}

#[test]
fn bibliotheque_fermee_sans_phrase_reste_intacte_puis_s_ouvre() {
    let _rendu = rendu();
    let path = library_file("fermee");
    let mut h = library_app(&path, |_| {});
    h.run();
    kept_library(&mut h);
    let phrase = stored_phrase(&h);
    drop(h);
    let before = std::fs::read(&path).unwrap();

    // Un autre ordinateur : le fichier est là, la phrase n'est pas dans le trousseau.
    let mut h = library_app(&path, |app| app.library_startup());
    h.run();
    assert_eq!(h.state().library.persistence, Persistence::Locked);
    assert!(
        h.state().anonymize.always.is_empty(),
        "aucune fenêtre, listes vides"
    );
    assert!(!h.state().library.asking);
    // Un terme ajouté pendant que la bibliothèque est fermée ne la remplace pas.
    add_always(&mut h, "Corail", EntityKind::Lieu);
    assert!(!h.state().library.asking);
    assert_eq!(std::fs::read(&path).unwrap(), before);
    // Le panneau propose de l'ouvrir avec sa phrase.
    h.state_mut().library.open = true;
    h.run();
    assert!(has_text(
        &h,
        "La bibliothèque enregistrée est fermée : sa phrase de passe n’est pas dans le trousseau de cet ordinateur."
    ));
    shot(&mut h, "bibliotheque_5_fermee");
    // Mauvaise phrase : refusée, rien ne change.
    h.state_mut().library.unlock_phrase = "mauvaise-phrase".into();
    h.get_by_label(UNLOCK).click();
    h.run();
    assert!(
        has_text(
            &h,
            "Phrase de passe incorrecte. Vérifiez les majuscules et les tirets."
        ),
        "{:?}",
        all_texts(&h)
    );
    assert_eq!(h.state().library.persistence, Persistence::Locked);
    assert_eq!(std::fs::read(&path).unwrap(), before);
    // Bonne phrase : les termes du fichier et ceux de la session sont réunis.
    h.state_mut().library.unlock_phrase = phrase.clone();
    h.get_by_label(UNLOCK).click();
    h.run();
    assert_eq!(h.state().library.persistence, Persistence::Stored);
    assert_eq!(h.state().anonymize.always.len(), 3);
    assert_eq!(h.state().anonymize.never.len(), 2);
    assert_eq!(on_disk(&path, &phrase).always.len(), 3);
    assert_eq!(
        stored_phrase(&h),
        phrase,
        "phrase retenue sur cet ordinateur"
    );
    assert!(
        toast_texts(&h).contains("Bibliothèque ouverte"),
        "{}",
        toast_texts(&h)
    );
}

#[test]
fn panneau_de_la_bibliotheque_listes_emplacement_et_suppression() {
    let _rendu = rendu();
    let path = library_file("panneau");
    let mut h = library_app(&path, |_| {});
    h.run();
    kept_library(&mut h);
    let phrase = stored_phrase(&h);
    h.state_mut().library.open = true;
    h.run();
    assert!(has_text(&h, LIBRARY_TITLE));
    assert!(has_text(&h, "Conservée et chiffrée sur cet ordinateur."));
    h.get_by_label_contains("Emplacement : Documents › Anonymiseur › Bibliothèque.anonlib");
    for term in ["Projet Nautilus", "Anse Vata", "Bonjour", "Hélène"] {
        assert!(has_text(&h, term), "{term}");
    }
    shot(&mut h, "bibliotheque_2_panneau");
    h.state_mut().prefs.theme = ThemeChoice::Dark;
    h.run();
    shot(&mut h, "bibliotheque_2_panneau_sombre");
    h.state_mut().prefs.theme = ThemeChoice::Light;
    h.run();

    // Retirer un terme de chaque liste : l'application et le fichier suivent.
    h.get_by_label("Retirer Anse Vata de Toujours masquer")
        .click();
    h.run();
    assert_eq!(
        h.state().anonymize.always,
        vec![("Projet Nautilus".to_owned(), EntityKind::Societe)]
    );
    h.get_by_label("Retirer Bonjour de Ne jamais masquer")
        .click();
    h.run();
    assert_eq!(h.state().anonymize.never, vec!["Hélène".to_owned()]);
    let lib = on_disk(&path, &phrase);
    assert_eq!(lib.always_terms(), h.state().anonymize.always);
    assert_eq!(lib.never_terms(), h.state().anonymize.never);
    assert!(!has_text(&h, "Anse Vata") && !has_text(&h, "Bonjour"));
    // Échap ferme le panneau.
    h.key_press(Key::Escape);
    h.run();
    assert!(!h.state().library.open);
}

#[test]
fn exporter_pour_un_collegue_puis_importer_et_fusionner() {
    let _rendu = rendu();
    let path = library_file("partage");
    let export_dir = out_dir("bibliotheque-export");
    let mut platform = library_platform(&path);
    platform.save_to = Some(export_dir.clone());
    // Fenêtre haute : le panneau montre d'un coup la copie exportée et l'importation.
    let mut h = library_app_with(1280.0, 1600.0, platform, |_| {});
    h.run();
    kept_library(&mut h);
    let own_phrase = stored_phrase(&h);
    h.state_mut().library.open = true;
    h.run();

    // Export : une copie, avec une phrase neuve, montrée une fois.
    h.get_by_label(EXPORT).click();
    h.run();
    let copy = export_dir.join(LIBRARY_FILE_NAME);
    assert!(copy.exists());
    let phrase = h.state().library.exported.as_ref().unwrap().phrase.clone();
    assert_ne!(phrase, own_phrase, "la phrase personnelle ne sort pas");
    assert_eq!(on_disk(&copy, &phrase).always.len(), 2);
    assert!(open_library(&std::fs::read(&copy).unwrap(), &own_phrase).is_err());
    assert!(has_text(&h, &phrase));
    assert!(has_text(&h, anonymiseur::ui::app::EXPORT_ADVICE));
    h.get_by_label(COPY_PHRASE).click();
    h.run();
    assert!(
        toast_texts(&h).contains(PHRASE_COPIED),
        "{}",
        toast_texts(&h)
    );
    // Phrase fixe pour l'instantané (celle de l'export change à chaque fois).
    h.state_mut().library.exported = Some(Exported {
        phrase: PHRASE.into(),
        file: LIBRARY_FILE_NAME.into(),
    });
    h.run();
    shot(&mut h, "bibliotheque_3_export");
    h.get_by_label("Terminé").click();
    h.run();
    assert!(h.state().library.exported.is_none());
    assert!(!has_text(&h, PHRASE), "la phrase n'est plus affichée");

    // Import chez un collègue : ses propres listes, fusion sans doublon.
    let other_path = library_file("collegue");
    let mut platform = library_platform(&other_path);
    platform.library_to_import = Some(copy.clone());
    let mut other = library_app_with(1280.0, 1600.0, platform, |app| {
        app.library.session_only();
        app.anonymize.always = vec![
            ("projet nautilus".to_owned(), EntityKind::Societe),
            ("Koné".to_owned(), EntityKind::Lieu),
        ];
        app.anonymize.never = vec!["Merci".to_owned()];
    });
    other.state_mut().library.open = true;
    other.run();
    other.get_by_label(IMPORT).click();
    other.run();
    assert!(has_text(
        &other,
        &format!("Fichier choisi : {LIBRARY_FILE_NAME}")
    ));
    // Mauvaise phrase : message, rien n'est fusionné.
    other.state_mut().library.import.as_mut().unwrap().phrase = "mauvaise".into();
    other.get_by_label(MERGE).click();
    other.run();
    assert!(has_text(
        &other,
        "Phrase de passe incorrecte. Vérifiez les majuscules et les tirets."
    ));
    assert_eq!(other.state().anonymize.always.len(), 2);
    shot(&mut other, "bibliotheque_4_import");
    other.state_mut().library.import.as_mut().unwrap().phrase = phrase.clone();
    other.get_by_label(MERGE).click();
    other.run();
    assert!(other.state().library.import.is_none());
    // Projet Nautilus existait déjà (casse ignorée) ; Anse Vata, Bonjour et Hélène arrivent.
    assert_eq!(other.state().anonymize.always.len(), 3);
    assert_eq!(other.state().anonymize.never.len(), 3);
    assert!(
        toast_texts(&other).contains("3 termes ajoutés"),
        "{}",
        toast_texts(&other)
    );
    // Fichier qui n'est pas une bibliothèque : une clé.
    let dir = out_dir("bibliotheque-import-cle");
    let key = dir.join("cle.anonmap");
    std::fs::write(&key, anon_vault::seal(&Session::new(), "x").unwrap()).unwrap();
    let mut platform = library_platform(&library_file("collegue-2"));
    platform.library_to_import = Some(key);
    let mut third = library_app_with(1280.0, 800.0, platform, |_| {});
    third.state_mut().library.open = true;
    third.run();
    third.get_by_label(IMPORT).click();
    third.run();
    third.state_mut().library.import.as_mut().unwrap().phrase = "x".into();
    third.get_by_label(MERGE).click();
    third.run();
    assert!(has_text(
        &third,
        "Ce fichier n’est pas une bibliothèque de termes Anonymiseur."
    ));
    // Trois applications dans le même test : leurs instantanés se règlent ensemble.
    let mut results = SnapshotResults::new();
    results.extend_harness(&mut h);
    results.extend_harness(&mut other);
    results.extend_harness(&mut third);
    results.unwrap();
}

#[test]
fn changer_l_emplacement_de_la_bibliotheque() {
    let _rendu = rendu();
    let path = library_file("deplacement");
    let target = out_dir("bibliotheque-nouvel-emplacement");
    let mut platform = library_platform(&path);
    platform.folder = Some(target.clone());
    let mut h = library_app_with(1280.0, 800.0, platform, |_| {});
    h.run();
    kept_library(&mut h);
    let phrase = stored_phrase(&h);
    h.state_mut().library.open = true;
    h.run();
    h.get_by_label("Changer l’emplacement").click();
    h.run();
    let moved = target.join(LIBRARY_FILE_NAME);
    assert!(moved.exists() && !path.exists());
    assert_eq!(on_disk(&moved, &phrase).always.len(), 2);
    assert_eq!(
        h.state().prefs.library_path.as_deref(),
        Some(moved.as_path())
    );
    h.get_by_label_contains(
        "Emplacement : dossier « anonymiseur-instantanes-bibliotheque-nouvel-emplacement »",
    );
    // Une modification suivante est écrite au nouvel endroit.
    add_never(&mut h, "Merci");
    assert_eq!(on_disk(&moved, &phrase).never.len(), 3);
    // Au démarrage suivant, l'emplacement des préférences prime sur l'emplacement habituel.
    let prefs_path = moved.clone();
    let mut next = library_app(&library_file("autre-emplacement"), |app| {
        app.prefs.library_path = Some(prefs_path);
        app.keychain()
            .unwrap()
            .remember(LIBRARY_KEY_ID, &phrase)
            .unwrap();
        app.library_startup();
    });
    next.run();
    assert_eq!(next.state().library.persistence, Persistence::Stored);
    assert_eq!(next.state().anonymize.never.len(), 3);
    let mut results = SnapshotResults::new();
    results.extend_harness(&mut h);
    results.extend_harness(&mut next);
    results.unwrap();
}

#[test]
fn palette_ouvre_la_bibliotheque_et_a_propos() {
    let _rendu = rendu();
    let mut h = app(1280.0, 800.0, |app| analyze_these(app, &["notes.txt"]));
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::K);
    h.run();
    h.event(egui::Event::Text("bibliothèque".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert!(h.state().library.open && !h.state().palette.open);
    assert!(has_text(&h, LIBRARY_TITLE));
    h.key_press(Key::Escape);
    h.run();
    assert!(!h.state().library.open);
    h.key_press_modifiers(Modifiers::COMMAND, Key::K);
    h.run();
    h.event(egui::Event::Text("propos".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert!(h.state().about_open && !h.state().palette.open);
    h.key_press(Key::Escape);
    h.run();
    assert!(!h.state().about_open);
    // La carte « Masquées dans tous les dossiers » mène aussi au panneau.
    let mut h = library_app_with(1280.0, 2400.0, NullPlatform::default(), |app| {
        analyze_these(app, &["notes.txt"]);
        app.anonymize.review.mode = VerifyMode::Table;
    });
    h.run();
    h.get_by_label(anonymiseur::ui::app::OPEN_LIBRARY).click();
    h.run();
    assert!(h.state().library.open);
}

/// Commandes de la sortie de la dernière image : liens ouverts, textes copiés.
fn output_commands(h: &Harness<'_, AnonApp>) -> Vec<egui::OutputCommand> {
    h.output().platform_output.commands.clone()
}

#[test]
fn notes_de_version_depuis_a_propos_et_la_palette() {
    use anonymiseur::ui::notes_version::{NOTES, long_date, shown};
    let _rendu = rendu();
    let mut results = SnapshotResults::new();
    for (w, hh, label, theme) in SIZES {
        let mut h = app(w, hh, |app| {
            app.prefs.theme = theme;
            app.about_open = true;
        });
        h.run();
        h.get_by_label(NOTES_TITLE).click();
        h.run();
        assert!(h.state().notes_open && !h.state().about_open);
        let first = &NOTES[0];
        assert!(has_text(&h, &format!("Version {}", first.version)));
        assert!(has_text(&h, &long_date(first.date)));
        for change in first.changes {
            assert!(has_text(&h, &shown(change)), "{change}");
        }
        // Le panneau et son bouton tiennent dans la fenêtre.
        let close = h.get_by_label("Fermer").rect();
        assert!(close.min.y > 0.0 && close.max.x < w, "{close:?}");
        shot(&mut h, format!("notes_de_version_{label}"));
        h.key_press(Key::Escape);
        h.run();
        assert!(!h.state().notes_open);
        results.extend_harness(&mut h);
    }
    results.unwrap();
    let mut h = app(1280.0, 800.0, |_| {});
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::K);
    h.run();
    h.event(egui::Event::Text("nouveautés".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert!(h.state().notes_open && !h.state().palette.open);
    h.get_by_label("Fermer").click();
    h.run();
    assert!(!h.state().notes_open);
}

/// « Nom de ce dossier » : repris dans le nom de la clé, avec son conseil.
#[test]
fn nom_du_dossier_repris_dans_celui_de_la_cle() {
    use anonymiseur::ui::screens::send::{FOLDER_NAME_HINT, FOLDER_NAME_LABEL};
    let _rendu = rendu();
    let mut h = app(1280.0, 1600.0, |app| {
        analyze_these(app, &["notes.txt"]);
        ready_to_send(app);
        app.anonymize.protect.settings_open = true;
        app.workspace.enter(Step::Send);
    });
    h.run();
    h.get_by_label(&format!("Nom du fichier : {KEY_NAME}"));
    h.get_by_label(FOLDER_NAME_HINT);
    h.get_by_label(FOLDER_NAME_LABEL).focus();
    h.run();
    h.event(egui::Event::Text("Contrats du printemps".into()));
    h.run();
    let named = KEY_NAME.replacen("dossier", "Contrats du printemps", 1);
    h.get_by_label(&format!("Nom du fichier : {named}"));
}

/// Phrase de passe proposée : un seul mot pour elle, et elle s'affiche quand
/// l'ordinateur n'a pas pu la retenir.
#[test]
fn envoye_dit_phrase_de_passe_et_la_montre_si_elle_n_est_pas_retenue() {
    let _rendu = rendu();
    let out = out_dir("phrase-a-noter");
    let mut h = app(1280.0, 1600.0, |app| {
        anonymize_these(app, out.clone(), &["notes.txt"]);
        neutralize_paths(app);
        app.anonymize.protect.sent_generated = true;
        app.anonymize.protect.to_write_down = Some(PHRASE.into());
        if let Some(r) = app.anonymize.report.as_mut() {
            r.remembered = Some(Err("trousseau fermé".into()));
        }
    });
    h.run();
    h.get_by_label("Phrase de passe non retenue sur cet ordinateur : notez-la.");
    h.get_by_label(PHRASE);
    let texts = all_texts(&h).join("\n").to_lowercase();
    assert!(!texts.contains("mot de passe"), "{texts}");
}

#[test]
fn a_propos_version_edition_licence_limites_et_publications() {
    let _rendu = rendu();
    let mut h = app(1280.0, 800.0, |app| analyze_these(app, &["notes.txt"]));
    h.run();
    // Le lien du panneau des raccourcis (F1).
    h.key_press(Key::F1);
    h.run();
    assert!(h.state().show_shortcuts);
    h.get_by_label(ABOUT_TITLE).click();
    h.run();
    assert!(h.state().about_open && !h.state().show_shortcuts);
    assert!(has_text(&h, &version_line()));
    assert!(version_line().starts_with(&format!("Version {}", env!("CARGO_PKG_VERSION"))));
    // Une seule édition est publiée : elle ne se nomme pas ; seule l'édition Lite se dit.
    assert_eq!(
        version_line().contains("édition"),
        cfg!(not(feature = "ia"))
    );
    assert!(has_text(&h, "Licence AGPL-3.0. Fait par Skazy Formation."));
    for limit in anonymiseur::ui::app::KNOWN_LIMITS {
        assert!(has_text(&h, limit), "{limit}");
    }
    shot(&mut h, "a_propos_1");
    h.state_mut().prefs.theme = ThemeChoice::Dark;
    h.run();
    shot(&mut h, "a_propos_1_sombre");
    h.state_mut().prefs.theme = ThemeChoice::Light;
    h.run();

    // « Voir les publications » : ouvre l'adresse dans le navigateur, à la demande.
    assert_eq!(
        RELEASES_URL,
        "https://github.com/gharel/anonymiseur/releases"
    );
    h.get_by_label(SEE_RELEASES).click();
    h.step();
    assert!(
        output_commands(&h)
            .iter()
            .any(|c| matches!(c, egui::OutputCommand::OpenUrl(u) if u.url == RELEASES_URL)),
        "{:?}",
        output_commands(&h)
    );
    // « Copier le lien ».
    h.get_by_label(COPY_LINK).click();
    h.step();
    assert!(
        output_commands(&h)
            .iter()
            .any(|c| matches!(c, egui::OutputCommand::CopyText(t) if t == RELEASES_URL)),
        "{:?}",
        output_commands(&h)
    );
    h.run();
    assert!(toast_texts(&h).contains(LINK_COPIED), "{}", toast_texts(&h));
    h.get_by_label("Fermer").click();
    h.run();
    assert!(!h.state().about_open);
}

#[test]
fn pastille_lite_dans_l_en_tete_sans_decaler_les_etapes() {
    let _rendu = rendu();
    let lite = cfg!(not(feature = "ia"));
    assert_eq!(version_line().ends_with("édition Lite"), lite);
    for (w, hh) in [(1280.0, 800.0), (900.0, 650.0)] {
        let mut h = app(w, hh, |app| analyze_these(app, &["notes.txt"]));
        h.run();
        let pill_label = LITE_PILL.to_uppercase();
        let pill = h.query_by_label(&pill_label).map(|n| n.rect());
        assert_eq!(pill.is_some(), lite, "pastille « Lite » à {w} × {hh}");
        let bar = |h: &Harness<'_, AnonApp>| -> Vec<egui::Rect> {
            ["Vérifier", "Bilan", "Envoyer", "Réponse"]
                .iter()
                .map(|l| step_tab(h, l).rect())
                .collect()
        };
        let verify = bar(&h);
        // Avec la pastille, les étapes restent après elle, avant « Annuler », et
        // gardent leur place d'un écran à l'autre (plan 7.9 : la pastille est là dès
        // la première image, elle ne les pousse pas quand le moteur finit de charger).
        if let Some(r) = pill {
            assert!(r.min.x > 100.0, "après le logo : {r:?}");
            assert!(r.max.x <= verify[0].min.x, "avant les étapes : {r:?}");
        }
        let undo = h.get_by_label("Annuler").rect();
        assert!(
            verify[3].max.x <= undo.min.x,
            "les étapes ne passent pas sous les boutons"
        );
        for step in [Step::Bilan, Step::Send, Step::Response] {
            h.state_mut().workspace.enter(step);
            h.run();
            // La pastille de l'étape en cours est plus large : on compare les centres.
            for (now, before) in bar(&h).iter().zip(&verify) {
                assert!(
                    (now.center().x - before.center().x).abs() <= 1.0,
                    "{w} × {hh} : les étapes bougent à {step:?}"
                );
            }
        }
    }
    if lite {
        let mut h = app(1280.0, 800.0, |app| analyze_these(app, &["notes.txt"]));
        h.run();
        hover_label(&mut h, &LITE_PILL.to_uppercase());
        assert!(has_text(&h, LITE_TIP));
        assert_eq!(
            LITE_TIP,
            "Édition Lite : les noms de personnes et de sociétés sont repérés avec moins de fiabilité. Relisez avec soin."
        );
    }
}

// --- Organisation et délégué à la protection des données (lot 10) ---------------

use anon_vault::keys::{Deadline, KeyFile};
use anonymiseur::ui::org::{FIXED_BY_ORG, ORG_INVALID, OrgLoad, OrgSettings};
use anonymiseur::ui::screens::bilan::GROUP_SIZE_LABEL;
use anonymiseur::ui::screens::send::{ADD_REMINDER, OPEN_REGISTER, REGISTER_LABEL, REMEMBER_FICHE};
use anonymiseur::ui::state::bilan::BELOW_RECOMMENDED;
use anonymiseur::ui::state::keys::KEYS_TITLE;
use anonymiseur::ui::state::keys::KeyRow;
use anonymiseur::ui::state::library::{SHARED_KEY_ID, SharedLibrary, SharedStatus};

/// Segment `label` d'un sélecteur (bouton radio).
fn segment<'h>(h: &'h Harness<'_, AnonApp>, label: &'h str) -> egui_kittest::Node<'h> {
    h.get_all_by_label(label)
        .find(|n| n.accesskit_node().role() == Role::RadioButton)
        .unwrap_or_else(|| panic!("segment « {label} » absent"))
}

/// Plan 10.1 : la taille de groupe minimale se choisit dans « Préciser le
/// contexte » (5 recommandé, 3, 10, 20), est retenue dans les préférences,
/// relance l'évaluation ; sous 5, la mention « Moins prudent… ». Fixée par
/// l'organisation : la valeur seule, avec la mention.
#[test]
fn taille_de_groupe_minimale_dans_le_bilan() {
    let _rendu = rendu();
    let mut h = app(1280.0, 2400.0, |app| {
        analyze_these(app, &BILAN);
        app.anonymize.bilan.context_open = true;
        app.workspace.enter(Step::Bilan);
    });
    h.run();
    assert_eq!(h.state().anonymize.bilan.k_min, 5);
    assert!(has_text(&h, GROUP_SIZE_LABEL));
    for label in ["5 (recommandé)", "3", "10", "20"] {
        segment(&h, label);
    }
    assert!(!has_text(&h, BELOW_RECOMMENDED));
    segment(&h, "3").click();
    h.run();
    assert_eq!(h.state().anonymize.bilan.k_min, 3);
    assert_eq!(h.state().prefs.k_min, 3, "retenue dans les préférences");
    assert!(has_text(&h, BELOW_RECOMMENDED));
    assert_eq!(h.state().assess_settings().k_min, 3);
    shot(&mut h, "bilan_taille_de_groupe_3");
    segment(&h, "10").click();
    h.run();
    assert_eq!(h.state().anonymize.bilan.k_min, 10);
    assert!(!has_text(&h, BELOW_RECOMMENDED));
    // L'évaluation est refaite avec ce seuil.
    let a = h
        .state()
        .anonymize
        .bilan
        .latest
        .clone()
        .expect("évaluation");
    assert_eq!(a.assessment.settings.k_min, 10);
    // Choix retenu : il revient au dossier suivant.
    let mut h = app(1280.0, 800.0, |app| {
        app.prefs.k_min = 10;
        app.apply_dossier_settings();
    });
    h.run();
    assert_eq!(h.state().anonymize.bilan.k_min, 10);
    // Fixée par l'organisation : pas de choix.
    let mut h = app(1280.0, 2400.0, |app| {
        app.apply_org(OrgSettings {
            k_min: Some(20),
            ..OrgSettings::default()
        });
        analyze_these(app, &BILAN);
        app.anonymize.bilan.context_open = true;
        app.workspace.enter(Step::Bilan);
    });
    h.run();
    assert!(has_text(&h, &format!("{GROUP_SIZE_LABEL} : 20")));
    assert!(has_text(&h, FIXED_BY_ORG));
    assert!(
        h.query_all_by_label("3")
            .all(|n| n.accesskit_node().role() != Role::RadioButton)
    );
    assert_eq!(h.state().assess_settings().k_min, 20);
}

/// Plan 10.2 : modèle de fiche retenu, empreinte de chaque fichier produit,
/// registre (en-tête, une ligne par fiche, aucun nom de fichier ni valeur),
/// rappel `.ics` valide et sans contenu de l'utilisateur. Tout est écrit dans
/// des dossiers temporaires du test.
#[test]
fn fiche_modele_empreintes_registre_et_rappel() {
    let _rendu = rendu();
    let save = out_dir("fiche-lot10");
    let register = out_dir("registre-lot10")
        .join("Anonymiseur")
        .join(anon_engine::REGISTER_FILE_NAME);
    let platform = NullPlatform {
        save_to: Some(save.clone()),
        register: Some(register.clone()),
        ..NullPlatform::default()
    };
    let dir = out_dir("fiche-lot10-envoi");
    let names = ["notes.txt", "fichier-clients.xlsx"];
    let mut h = app_with(1280.0, 2400.0, platform, move |app| {
        anonymize_these(app, dir.clone(), &names);
        app.anonymize.bilan.fiche_open = true;
        app.fixed_today = Some(TODAY.into());
    });
    h.run();
    assert!(!h.state().prefs.register, "registre désactivé par défaut");
    h.state_mut().anonymize.bilan.fiche.organization = "Association Exemple".into();
    h.run();
    h.get_by_label("Organisation");
    h.state_mut().anonymize.bilan.fiche.legal_basis = "Intérêt légitime".into();
    h.get_by_label(REMEMBER_FICHE).click();
    h.run();
    assert!(h.query_by_label(OPEN_REGISTER).is_none());
    h.get_by_label(REGISTER_LABEL).click();
    h.run();
    assert!(
        h.state().prefs.register,
        "case retenue dans les préférences"
    );
    h.get_by_label(OPEN_REGISTER);
    h.get_by_label("Enregistrer la fiche").click();
    h.run();
    let written: Vec<PathBuf> = h
        .state()
        .anonymize
        .report
        .as_ref()
        .unwrap()
        .files
        .iter()
        .filter_map(|f| match &f.outcome {
            Outcome::Written { path, sha256, .. } => {
                assert_eq!(
                    *sha256,
                    anon_engine::sha256_hex(&std::fs::read(path).unwrap())
                );
                Some(path.clone())
            }
            _ => None,
        })
        .collect();
    assert_eq!(written.len(), 2);
    let fiche = std::fs::read_dir(&save)
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| p.extension().is_some_and(|e| e == "md"))
        .expect("fiche enregistrée");
    let md = std::fs::read_to_string(&fiche).unwrap();
    assert!(
        md.contains("| Organisation | Association Exemple |"),
        "{md}"
    );
    assert!(md.contains("## Fichiers produits"));
    for (i, path) in written.iter().enumerate() {
        let sha = anon_engine::sha256_hex(&std::fs::read(path).unwrap());
        assert!(
            md.contains(&format!("| fichier {} | `{sha}` |", i + 1)),
            "empreinte du fichier {}",
            i + 1
        );
        // Le nom n'y est pas : la case « Inclure le nom des fichiers » est décochée.
        assert!(!md.contains(&file_name(path)));
    }
    // Modèle retenu pour les prochaines fiches.
    assert_eq!(h.state().prefs.fiche.organization, "Association Exemple");
    assert_eq!(h.state().prefs.fiche.legal_basis, "Intérêt légitime");
    // Registre : en-tête et une ligne, sans nom de fichier ni valeur.
    let fiche_sha = anon_engine::sha256_hex(&std::fs::read(&fiche).unwrap());
    let csv = std::fs::read_to_string(&register).unwrap();
    let lines: Vec<&str> = csv
        .trim_start_matches('\u{feff}')
        .split("\r\n")
        .filter(|l| !l.is_empty())
        .collect();
    assert_eq!(lines.len(), 2, "{csv}");
    assert_eq!(lines[0], anon_engine::register_header().trim_end());
    assert!(
        lines[1].starts_with(&format!("{TODAY};Masquer pour l’IA;")),
        "{}",
        lines[1]
    );
    assert!(lines[1].ends_with(&format!(";2;5;{};{fiche_sha}", env!("CARGO_PKG_VERSION"))));
    let values: Vec<String> = h
        .state()
        .anonymize
        .analysis
        .as_ref()
        .unwrap()
        .candidates
        .iter()
        .map(|c| c.value.clone())
        .filter(|v| v.chars().count() >= 4)
        .collect();
    for n in names {
        assert!(
            !csv.contains(n.split('.').next().unwrap()),
            "nom de fichier : {n}"
        );
    }
    for v in &values {
        assert!(!csv.contains(v.as_str()), "valeur dans le registre");
    }
    // Une seconde fiche : une ligne de plus, l'en-tête n'est pas répété.
    h.get_by_label("Enregistrer la fiche").click();
    h.run();
    let csv = std::fs::read_to_string(&register).unwrap();
    assert_eq!(csv.matches("Empreinte de la fiche").count(), 1);
    assert_eq!(csv.split("\r\n").filter(|l| !l.is_empty()).count(), 3);
    // Rappel de réévaluation : un fichier .ics, un seul événement, CRLF, aucun
    // nom de fichier ni valeur.
    h.get_by_label(ADD_REMINDER).click();
    h.run();
    let ics_path = save.join("reevaluation-anonymiseur.ics");
    let ics = std::fs::read_to_string(&ics_path).unwrap();
    assert!(ics.starts_with("BEGIN:VCALENDAR\r\n"));
    assert_eq!(ics.matches("BEGIN:VEVENT").count(), 1);
    assert!(ics.contains("SUMMARY:Réévaluer le traitement (Anonymiseur)\r\n"));
    let due = anon_engine::reassessment_date(TODAY)
        .unwrap()
        .replace('-', "");
    assert!(ics.contains(&format!("DTSTART;VALUE=DATE:{due}\r\n")));
    assert!(!ics.replace("\r\n", "").contains('\n'));
    for n in names {
        assert!(!ics.contains(n.split('.').next().unwrap()));
    }
    for v in &values {
        assert!(!ics.contains(v.as_str()));
    }
    // Deux rappels : deux UID différents.
    let uid = |s: &str| {
        s.lines()
            .find(|l| l.starts_with("UID:"))
            .unwrap_or_default()
            .to_owned()
    };
    let first = uid(&ics);
    std::fs::remove_file(&ics_path).unwrap();
    h.get_by_label(ADD_REMINDER).click();
    h.run();
    let again = std::fs::read_to_string(&ics_path).unwrap();
    assert_ne!(first, uid(&again));
    // Modèle prérempli à la fiche suivante.
    let template = h.state().prefs.fiche.clone();
    drop(h);
    let h = app(1280.0, 800.0, move |app| {
        app.prefs.fiche = template.clone();
        app.apply_dossier_settings();
    });
    assert_eq!(
        h.state().anonymize.bilan.fiche.organization,
        "Association Exemple"
    );
    assert_eq!(
        h.state().anonymize.bilan.fiche.legal_basis,
        "Intérêt légitime"
    );
    assert!(h.state().anonymize.bilan.fiche.purpose.is_empty());
}

/// Instantané de la fiche dépliée, registre coché.
#[test]
fn fiche_depliee_avec_registre() {
    let _rendu = rendu();
    let dir = out_dir("fiche-lot10-instantane");
    let mut h = app(1280.0, 2100.0, move |app| {
        anonymize_these(app, dir.clone(), &["notes.txt"]);
        app.anonymize.bilan.fiche_open = true;
        app.anonymize.bilan.fiche.register = true;
        app.prefs.register_path =
            Some(PathBuf::from("C:/Documents/Anonymiseur").join(anon_engine::REGISTER_FILE_NAME));
        neutralize_paths(app);
    });
    h.run();
    assert!(has_text(&h, "Réévaluation conseillée le 16/11/2027."));
    shot(&mut h, "envoye_fiche_registre");
}

/// Clé scellée dans `dir` sous `name`, avec sa fin de conservation.
fn sealed_key(dir: &std::path::Path, name: &str, keep_until: Option<&str>) -> PathBuf {
    let session = Session {
        keep_until: keep_until.map(str::to_owned),
        ..Session::new()
    };
    let bytes = anon_vault::seal(&session, PASSWORD).unwrap();
    std::fs::create_dir_all(dir).unwrap();
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

/// Date de modification fixe (secondes depuis 1970) : « Mes clés » trie par date,
/// et des fichiers écrits coup sur coup peuvent avoir la même, selon la machine.
fn set_modified(path: &std::path::Path, secs: u64) {
    let file = std::fs::File::options().write(true).open(path).unwrap();
    file.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(secs))
        .unwrap();
}

/// Retient la phrase de la clé `path` dans le trousseau (en mémoire) de l'application.
fn remember_key(app: &AnonApp, path: &std::path::Path) {
    let id = anon_vault::keychain::key_id(&std::fs::read(path).unwrap()).unwrap();
    app.keychain().unwrap().remember(&id, PASSWORD).unwrap();
}

/// Plan 10.3 : « Mes clés », depuis l'accueil ; échéance lue pour les clés
/// retenues, cachée pour les autres ; « Détruire » confirmé (fichier et phrase) ;
/// « Ouvrir » mène à la Réponse. Rappel des clés échues, au plus une fois par jour.
/// Dossier de clés temporaire, trousseau en mémoire.
#[test]
fn mes_cles_echeance_ouvrir_detruire_et_rappel() {
    let _rendu = rendu();
    let keys = out_dir("mes-cles").join("Clés");
    let expired = sealed_key(
        &keys,
        "dossier-02-01-2025-09h00.anonmap",
        Some("2026-01-02"),
    );
    let valid = sealed_key(
        &keys,
        "dossier-16-11-2026-14h05.anonmap",
        Some("2027-11-16"),
    );
    let hidden = sealed_key(
        &keys,
        "dossier-03-03-2025-10h30.anonmap",
        Some("2025-09-03"),
    );
    // Ordre de la liste, la plus récente d'abord : cachée, valide, échue.
    set_modified(&expired, 1_794_800_000);
    set_modified(&valid, 1_794_803_600);
    set_modified(&hidden, 1_794_807_200);
    let platform = NullPlatform {
        keys: Some(keys.clone()),
        ..NullPlatform::default()
    };
    let (e2, v2) = (expired.clone(), valid.clone());
    let mut h = app_with(1280.0, 800.0, platform, move |app| {
        app.fixed_today = Some(TODAY.into());
        remember_key(app, &e2);
        remember_key(app, &v2);
        // Rappel au démarrage : une clé du trousseau échue (la troisième, non
        // retenue, n'est pas déchiffrée).
        app.check_expired_keys();
    });
    h.run();
    assert_eq!(h.state().prefs.keys_expired, 1);
    assert_eq!(h.state().prefs.keys_checked_on.as_deref(), Some(TODAY));
    assert!(has_text(&h, "1 clé a dépassé sa durée de conservation."));
    // Le même jour, pas de nouvelle vérification.
    h.state_mut().prefs.keys_expired = 7;
    h.state_mut().check_expired_keys();
    h.run();
    assert_eq!(h.state().prefs.keys_expired, 7);
    h.state_mut().prefs.keys_expired = 1;
    h.run();
    shot(&mut h, "accueil_cles_echues");
    h.get_by_label("Voir mes clés de restauration").click();
    h.run();
    assert!(h.state().keys.open);
    assert!(has_text(&h, KEYS_TITLE));
    assert_eq!(h.state().keys.rows.len(), 3);
    assert!(!h.state().keys.loading);
    let text = all_texts(&h).join("\n");
    assert!(
        text.contains("Durée de conservation dépassée depuis le 02/01/2026"),
        "{text}"
    );
    assert!(text.contains("Échéance : 16/11/2027"));
    assert!(text.contains("Échéance : ouvrez la clé pour la voir"));
    // La troisième, non retenue : son échéance (dépassée) reste secrète.
    assert!(!text.contains("03/09/2025"));
    // Date de modification fixe pour l'image (le fichier vient d'être écrit),
    // dossier affiché sans le chemin de la machine.
    for r in &mut h.state_mut().keys.rows {
        r.file.modified = Some(TODAY.into());
    }
    h.state_mut().keys.dir = Some(PathBuf::from(SHOWN_KEYS));
    h.run();
    // Le panneau est à sa place à la fin de `run` : une image de plus ne le
    // déplace pas (il restait décalé jusqu'au prochain mouvement de la souris,
    // d'une machine à l'autre dans la CI).
    let placed = h.get_by_label("Fermer").rect();
    h.step();
    assert_eq!(h.get_by_label("Fermer").rect(), placed);
    shot(&mut h, "mes_cles");
    // Détruire : confirmation, « Conserver la clé » a le focus.
    let expired_name = file_name(&expired);
    h.get_by_label(&format!("Détruire la clé {expired_name}"))
        .click();
    h.run();
    assert!(
        has_text(&h, anonymiseur::ui::app::KEY_DESTROY_TITLE),
        "{}",
        all_texts(&h).join("\n")
    );
    h.run();
    assert!(h.get_by_label("Conserver la clé").is_focused());
    shot(&mut h, "mes_cles_confirmation");
    h.get_by_label(&format!(
        "Confirmer la destruction de la clé {expired_name}"
    ))
    .click();
    h.run();
    assert!(!expired.exists(), "fichier supprimé");
    let id = |p: &PathBuf| anon_vault::keychain::key_id(&std::fs::read(p).unwrap()).unwrap();
    assert!(
        h.state()
            .keychain()
            .unwrap()
            .recall(&id(&valid))
            .unwrap()
            .is_some()
    );
    assert_eq!(h.state().keys.rows.len(), 2);
    assert_eq!(h.state().prefs.keys_expired, 0);
    assert!(toast_texts(&h).contains("Clé détruite."));
    assert!(hidden.exists());
    // Ouvrir : étape Réponse, clé ouverte sans mot de passe (retenu).
    h.get_by_label(&format!("Ouvrir la clé {}", file_name(&valid)))
        .click();
    h.run();
    assert!(!h.state().keys.open);
    assert_eq!(h.state().workspace.step, Step::Response);
    assert!(h.state().deanonymize.is_unlocked());
    // Échap annule d'abord une confirmation, puis ferme le panneau.
    h.state_mut().workspace.home();
    h.run();
    // La notification « Clé ouverte. » couvre le coin du lien : elle part.
    h.state_mut().toasts = Default::default();
    h.run();
    h.get_by_label(KEYS_TITLE).click();
    h.run();
    assert!(
        h.state().keys.open,
        "lien « Mes clés de restauration » de l'accueil"
    );
    let rows: Vec<String> = h
        .state()
        .keys
        .rows
        .iter()
        .map(|r| r.file.name.clone())
        .collect();
    assert_eq!(rows.len(), 2, "{rows:?}");
    h.get_by_label(&format!("Détruire la clé {}", file_name(&hidden)))
        .click();
    h.run();
    h.key_press(Key::Escape);
    h.run();
    assert!(h.state().keys.open && h.state().keys.confirm.is_none());
    h.key_press(Key::Escape);
    h.run();
    assert!(!h.state().keys.open);
    assert!(hidden.exists(), "Échap ne détruit rien");
}

/// « Mes clés » s'ouvre aussi depuis la palette.
#[test]
fn mes_cles_depuis_la_palette() {
    let _rendu = rendu();
    let mut h = app(1280.0, 800.0, |_| {});
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::K);
    h.run();
    h.event(egui::Event::Text("mes clés".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert!(h.state().keys.open && !h.state().palette.open);
}

/// Plan 10.4 : réglages d'organisation appliqués (destinataire et
/// conservation proposés, dossier des clés, seuil, raccourcis, organisation de
/// la fiche, bibliothèque commune en lecture seule), listés dans « À propos » ;
/// un fichier invalide est ignoré avec une notification sans contenu.
#[test]
fn reglages_d_organisation_appliques() {
    let _rendu = rendu();
    let dir = out_dir("organisation");
    let mut lib = anon_vault::library::Library::new();
    lib.add_always("Projet Nautilus", EntityKind::Societe, TODAY);
    let shared = dir.join("Commune.anonlib");
    std::fs::write(
        &shared,
        anon_vault::library::seal_library(&lib, PASSWORD).unwrap(),
    )
    .unwrap();
    let org = OrgSettings {
        organization: Some("Association Exemple".into()),
        recipient: Some(anon_core::Recipient::OrganizationAi),
        retention_months: Some(6),
        keys_dir: Some(PathBuf::from(SHOWN_KEYS)),
        k_min: Some(10),
        global_hotkeys: Some(false),
        shared_library: Some(shared),
    };
    let mut h = app(1280.0, 800.0, move |app| {
        app.keychain()
            .unwrap()
            .remember(SHARED_KEY_ID, PASSWORD)
            .unwrap();
        app.apply_org(org.clone());
    });
    h.run();
    let st = h.state();
    assert_eq!(st.workspace.recipient, anon_core::Recipient::OrganizationAi);
    assert_eq!(st.anonymize.protect.keep_months, 6);
    assert_eq!(st.anonymize.key_dir, Some(PathBuf::from(SHOWN_KEYS)));
    assert_eq!(st.keys_folder(), Some(PathBuf::from(SHOWN_KEYS)));
    assert_eq!(st.anonymize.bilan.k_min, 10);
    assert!(st.anonymize.bilan.k_min_fixed);
    assert_eq!(st.anonymize.bilan.fiche.organization, "Association Exemple");
    assert!(st.anonymize.bilan.organization_fixed);
    assert_eq!(
        st.library.shared.as_ref().map(|s| s.status),
        Some(SharedStatus::Open)
    );
    assert!(
        st.anonymize
            .analyze_options()
            .always
            .contains(&("Projet Nautilus".to_owned(), EntityKind::Societe))
    );
    // La bibliothèque commune n'entre pas dans la bibliothèque personnelle.
    assert!(st.anonymize.always.is_empty());
    // Raccourcis globaux : l'action de la palette dit pourquoi.
    let entry = st
        .palette_entries()
        .into_iter()
        .find(|e| {
            matches!(
                e.action,
                anonymiseur::ui::state::palette::Action::GlobalHotkeys(_)
            )
        })
        .unwrap();
    assert!(entry.blocker.is_some());
    // Un dossier fermé garde les réglages d'organisation.
    h.state_mut().anonymize.reset();
    h.state_mut().apply_dossier_settings();
    assert_eq!(h.state().anonymize.bilan.k_min, 10);
    assert_eq!(h.state().anonymize.protect.keep_months, 6);
    // « À propos » les liste. Pour l'image, une bibliothèque commune à un
    // emplacement affichable (le dossier temporaire contient le nom de
    // l'utilisateur de la machine).
    let shown = OrgSettings {
        shared_library: Some(PathBuf::from("C:/Partage/Commune.anonlib")),
        ..h.state().org().clone()
    };
    h.state_mut().apply_org(shown);
    h.state_mut().about_open = true;
    h.run();
    assert!(has_text(&h, "Réglages de votre organisation"));
    assert!(has_text(&h, "Organisation : Association Exemple"));
    assert!(has_text(&h, "Nombre minimal de personnes pareilles : 10"));
    shot(&mut h, "a_propos_organisation");
    // Fichier invalide : ignoré, notification sans contenu, l'application démarre.
    let mut h = app(1280.0, 800.0, |app| app.apply_org_load(OrgLoad::Invalid));
    h.run();
    assert!(toast_texts(&h).contains(ORG_INVALID));
    assert_eq!(h.state().workspace.screen, Screen::Home);
    assert!(h.state().org().is_empty());
    assert_eq!(h.state().anonymize.bilan.k_min, 5);
}

/// Bibliothèque commune fermée : la phrase saisie l'ouvre, puis est retenue.
#[test]
fn bibliotheque_commune_fermee_puis_ouverte() {
    let _rendu = rendu();
    let dir = out_dir("bibliotheque-commune");
    let mut lib = anon_vault::library::Library::new();
    lib.add_never("Bonjour", TODAY);
    let shared = dir.join("Commune.anonlib");
    std::fs::write(
        &shared,
        anon_vault::library::seal_library(&lib, PASSWORD).unwrap(),
    )
    .unwrap();
    let mut h = app(1280.0, 800.0, move |app| {
        app.apply_org(OrgSettings {
            shared_library: Some(shared.clone()),
            ..OrgSettings::default()
        });
        app.library.open = true;
    });
    h.run();
    assert_eq!(
        h.state().library.shared.as_ref().map(|s| s.status),
        Some(SharedStatus::Locked)
    );
    shot(&mut h, "bibliotheque_commune_fermee");
    h.get_by_label("Phrase de passe de la bibliothèque commune");
    h.state_mut().library.shared.as_mut().unwrap().phrase = PASSWORD.into();
    h.run();
    h.get_by_label("Ouvrir la bibliothèque commune").click();
    h.run();
    assert_eq!(
        h.state().library.shared.as_ref().map(|s| s.status),
        Some(SharedStatus::Open)
    );
    assert!(
        h.state()
            .anonymize
            .all_never()
            .contains(&"Bonjour".to_owned())
    );
    assert!(h.state().anonymize.never.is_empty());
    let kept = h
        .state()
        .keychain()
        .unwrap()
        .recall(SHARED_KEY_ID)
        .unwrap()
        .map(|p| p.to_string());
    assert_eq!(kept.as_deref(), Some(PASSWORD));
}

// --- Lot 11 : zoom, touches d'une lettre, noms accessibles ----------------------

use anonymiseur::ui::shortcuts::{GROUP_ZOOM, SINGLE_KEY_LABEL};

/// Retire le focus clavier : la page elle-même.
fn drop_focus(h: &mut Harness<'_, AnonApp>) {
    h.ctx.memory_mut(|m| {
        if let Some(id) = m.focused() {
            m.surrender_focus(id);
        }
    });
    h.run();
}

/// M, V, S et P n'agissent que dans le document, dans la file « À décider »
/// ou sans focus ; jamais sur un autre contrôle ; plus du tout quand la
/// préférence du panneau F1 est décochée (WCAG 2.1.4).
#[test]
fn touches_d_une_lettre_seulement_dans_le_document_ou_la_file() {
    let _rendu = rendu();
    let mut h = app(1280.0, 800.0, |app| analyze_these(app, &["planning.ods"]));
    h.run();
    let queue = h.state().anonymize.queue();
    assert!(queue.len() >= 2, "{} valeurs à décider", queue.len());
    let (first, second) = (queue[0], queue[1]);
    let current = |h: &Harness<'_, AnonApp>| h.state().anonymize.review.current;
    let decided = h.state().anonymize.decided.len();
    // Focus sur un autre contrôle (la puce du dossier, dans l'en-tête) : rien.
    h.get_by_label(CHIP).focus();
    h.run();
    assert!(h.get_by_label(CHIP).is_focused());
    for k in [Key::S, Key::P, Key::M, Key::V] {
        h.key_press(k);
        h.run();
        assert_eq!(current(&h), Some(first), "{k:?} sur la puce du dossier");
    }
    assert_eq!(h.state().anonymize.decided.len(), decided);
    // Focus dans la file (« Suivante ») : S passe à la valeur suivante.
    h.get_by_label("Suivante").focus();
    h.run();
    h.key_press(Key::S);
    h.run();
    assert_eq!(current(&h), Some(second), "S dans la file");
    // Sans focus : P revient à la précédente.
    drop_focus(&mut h);
    h.key_press(Key::P);
    h.run();
    assert_eq!(current(&h), Some(first), "P sans focus");
    // Préférence décochée dans le panneau F1 : plus rien, même sans focus.
    h.key_press(Key::F1);
    h.run();
    h.get_by_label(SINGLE_KEY_LABEL).click();
    h.run();
    assert!(!h.state().prefs.single_key_shortcuts);
    h.key_press(Key::Escape);
    h.run();
    assert!(!h.state().show_shortcuts);
    drop_focus(&mut h);
    for k in [Key::S, Key::M, Key::V] {
        h.key_press(k);
        h.run();
        assert_eq!(current(&h), Some(first), "{k:?} désactivée");
    }
    assert_eq!(h.state().anonymize.decided.len(), decided);
    // Recochée : M masque la valeur courante.
    h.state_mut().prefs.single_key_shortcuts = true;
    h.run();
    h.key_press(Key::M);
    h.run();
    assert!(is_masked(&h, first));
    assert_eq!(h.state().anonymize.decided.len(), decided + 1);
}

/// Fenêtre du presse-papiers : les touches d'une lettre suivent la même
/// préférence.
#[test]
fn presse_papiers_touches_d_une_lettre_desactivables() {
    let _rendu = rendu();
    let mut h = review_window(ThemeChoice::Light);
    let first = h.state().1.current;
    assert!(first.is_some());
    let pending = h.state().1.prepared.pending_count();
    // Préférence décochée : M ne décide rien.
    h.state_mut().1.single_keys = false;
    h.run();
    h.key_press(Key::M);
    h.run();
    assert_eq!(h.state().1.current, first, "M désactivée");
    assert_eq!(h.state().1.prepared.pending_count(), pending);
    // Cochée : M masque la valeur courante et passe à la suivante.
    h.state_mut().1.single_keys = true;
    h.run();
    h.key_press(Key::M);
    h.run();
    assert_ne!(h.state().1.current, first, "M active");
}

/// Zoom de toute l'interface : Ctrl+plus, Ctrl+moins, Ctrl+0, entre 80 % et
/// 200 %, retenu dans les préférences ; le zoom intégré d'egui est coupé.
#[test]
fn zoom_au_clavier_borne_et_retenu() {
    let _rendu = rendu();
    let mut h = app(1280.0, 800.0, |_| {});
    h.run();
    let zoom = |h: &Harness<'_, AnonApp>| (h.state().prefs.zoom, h.ctx.zoom_factor());
    assert_eq!(zoom(&h), (1.0, 1.0));
    assert!(!h.ctx.options(|o| o.zoom_with_keyboard));
    h.key_press_modifiers(Modifiers::COMMAND, Key::Plus);
    h.run();
    assert_eq!(zoom(&h), (1.1, 1.1));
    for _ in 0..15 {
        h.key_press_modifiers(Modifiers::COMMAND, Key::Plus);
        h.run();
    }
    assert_eq!(zoom(&h), (2.0, 2.0), "plafond de 200 %");
    h.key_press_modifiers(Modifiers::COMMAND, Key::Num0);
    h.run();
    assert_eq!(zoom(&h), (1.0, 1.0));
    for _ in 0..5 {
        h.key_press_modifiers(Modifiers::COMMAND, Key::Minus);
        h.run();
    }
    assert_eq!(zoom(&h), (0.8, 0.8), "plancher de 80 %");
    // Le panneau F1 a son groupe ; la palette, ses trois entrées.
    h.key_press(Key::F1);
    h.run();
    h.get_by_label(GROUP_ZOOM);
    h.key_press(Key::Escape);
    h.run();
    let labels: Vec<String> = h
        .state()
        .palette_entries()
        .into_iter()
        .map(|e| e.label)
        .collect();
    for l in ["Agrandir", "Réduire", "Taille normale"] {
        assert!(
            labels.iter().any(|x| x == l),
            "« {l} » absent de la palette"
        );
    }
}

/// Contrôles visibles qui se chevauchent sur l'écran (rectangles de plus d'un
/// point carré en commun), hors contenu des documents.
fn overlapping_controls(h: &Harness<'_, AnonApp>, screen: egui::Rect) -> Vec<String> {
    let content: Vec<String> = document_content(h.state())
        .into_iter()
        .filter(|c| c.chars().count() >= 4)
        .collect();
    let controls: Vec<(String, egui::Rect)> = h
        .root()
        .children_recursive()
        .filter(|n| is_control(n.accesskit_node().role()))
        .map(|n| {
            (
                n.accesskit_node().label().unwrap_or_default().to_string(),
                n.rect(),
            )
        })
        .filter(|(l, r)| {
            let lower = l.to_lowercase();
            screen.contains_rect(*r)
                && !is_row_control(l)
                && !content.iter().any(|c| lower.contains(c.as_str()))
        })
        .collect();
    let mut out = Vec::new();
    for (i, (a, ra)) in controls.iter().enumerate() {
        for (b, rb) in controls.iter().skip(i + 1) {
            let common = ra.intersect(*rb);
            let nested = ra.contains_rect(*rb) || rb.contains_rect(*ra);
            if common.is_positive() && common.area() > 1.0 && !nested {
                out.push(format!("« {a} » {ra:?} et « {b} » {rb:?}"));
            }
        }
    }
    out
}

/// À 150 % dans une fenêtre de 1280 × 800 (853 × 533 points), l'accueil et
/// Vérifier restent utilisables : aucun contrôle n'en chevauche un autre, et
/// le bouton principal est entièrement visible.
#[test]
fn zoom_150_accueil_et_verifier_utilisables() {
    let _rendu = rendu();
    let screens: [(&str, Setup); 2] = [
        ("accueil", Box::new(|_: &mut AnonApp| {})),
        (
            "verifier",
            Box::new(|app: &mut AnonApp| analyze_these(app, &["notes.txt"])),
        ),
    ];
    let mut results = SnapshotResults::new();
    for (name, setup) in screens {
        let mut h = app(1280.0, 800.0, |app| {
            setup(app);
            app.prefs.zoom = 1.5;
        });
        h.run();
        assert_eq!(h.ctx.zoom_factor(), 1.5);
        let screen = h.ctx.content_rect();
        assert!(screen.width() < 860.0, "{name} : {screen:?}");
        let primary = if name == "accueil" {
            "Choisir des fichiers".to_owned()
        } else {
            review_remaining_label(h.state().facts().undecided)
        };
        let r = h.get_by_label(&primary).rect();
        assert!(
            screen.contains_rect(r),
            "{name} : « {primary} » {r:?} hors de l'écran {screen:?}"
        );
        let overlaps = overlapping_controls(&h, screen);
        assert!(overlaps.is_empty(), "{name} : {}", overlaps.join("\n"));
        shot(&mut h, format!("{name}_zoom_150_1280x800"));
        results.extend_harness(&mut h);
    }
    results.unwrap();
}

// --- Décider par colonne ------------------------------------------------------

use anonymiseur::ui::screens::columns::{detail_label, keep_label, mask_label};
use anonymiseur::ui::screens::verify::column_filter_label;
use anonymiseur::ui::state::columns::{ColumnGroup, column_notice};

/// Classeur fictif de ventes : 36 montants et 20 âges courts, chacun dans sa
/// colonne (valeurs à décider), des clients et des emails sûrs. Écrit
/// dans un dossier temporaire, puis analysé (vue de la première ouverture).
fn analyze_sales(app: &mut AnonApp) {
    let dir = out_dir("decider-par-colonne");
    let mut csv = String::from("Client;Email;Âge;Montant\n");
    let first = [
        "Hélène", "Maxime", "Noémie", "Patrice", "Sylvie", "Thibault", "Vanessa", "Armand",
    ];
    let last = ["Kaloï", "Garnier", "Wamytan", "Tavernier", "Lefèvre"];
    for i in 0..36 {
        let (f, l) = (first[i % first.len()], last[i % last.len()]);
        csv.push_str(&format!(
            "{f} {l};{}.{}{i}@example.com;{};{}\n",
            f.to_lowercase(),
            l.to_lowercase(),
            21 + i % 20,
            105 + i * 23
        ));
    }
    let path = dir.join("ventes.csv");
    std::fs::write(&path, csv).unwrap();
    let engine = app.engine.clone().unwrap();
    app.anonymize
        .add_files([file_entry(path)], &engine.supported_extensions());
    let job = app.anonymize.begin_analysis().unwrap();
    let (inputs, rejected) = read_documents(&job);
    let analysis = engine.analyze(
        &inputs,
        &app.anonymize.analyze_options(),
        &app.session,
        &NoProgress,
    );
    assert!(
        app.anonymize
            .analysis_done(inputs, rejected, analysis, &app.session)
    );
    app.workspace.enter(Step::Verify);
}

/// Groupe des montants de la colonne « Montant ».
fn amounts_group(st: &AnonymizeState) -> ColumnGroup {
    st.column_groups()
        .into_iter()
        .find(|g| g.key.kind == EntityKind::Montant && &*g.key.column == "Montant")
        .unwrap_or_else(|| panic!("{:?}", st.column_groups()))
}

#[test]
fn verifier_decider_par_colonne() {
    let _rendu = rendu();
    // Vue tableau : les groupes en tête, au-dessus du tableau.
    snap("dossier_1m_decider_par_colonne", analyze_sales);
}

#[test]
fn verifier_decider_par_colonne_document() {
    let _rendu = rendu();
    // Vue document : au-dessus du document et de la file.
    snap("dossier_1n_decider_par_colonne_document", |app| {
        analyze_sales(app);
        app.anonymize.review.mode = VerifyMode::Document;
    });
}

#[test]
fn decider_par_colonne_tranche_le_groupe_en_une_decision_annulable() {
    let _rendu = rendu();
    let mut h = app(1280.0, 800.0, analyze_sales);
    h.run();
    let st = &h.state().anonymize;
    let groups = st.column_groups();
    assert_eq!(groups.len(), 2, "montants et âges : {groups:?}");
    let g = amounts_group(st);
    assert_eq!(g.ids.len(), 36);
    let pending = st.undecided_count();
    let selected = |h: &Harness<'_, AnonApp>| -> Vec<bool> {
        g.ids
            .iter()
            .map(|id| {
                h.state()
                    .anonymize
                    .candidate(*id)
                    .is_some_and(|c| c.selected)
            })
            .collect()
    };
    let before = selected(&h);
    // « Masquer toute la colonne » : tout le groupe masqué et tranché.
    h.get_by_label(&mask_label(&g)).click();
    h.run();
    assert_eq!(h.state().anonymize.undecided_count(), pending - g.ids.len());
    assert!(selected(&h).iter().all(|s| *s));
    assert!(h.query_by_label(&mask_label(&g)).is_none(), "groupe décidé");
    // Une seule annulation, depuis la notification, rétablit le groupe.
    let notice = column_notice(g.ids.len(), "Montant", true);
    h.get_by_label(&format!("Annuler : {notice}")).click();
    h.run();
    assert_eq!(h.state().anonymize.undecided_count(), pending);
    assert_eq!(selected(&h), before);
    // « Laisser visible », puis Ctrl+Z.
    h.get_by_label(&keep_label(&g)).click();
    h.run();
    assert_eq!(h.state().anonymize.undecided_count(), pending - g.ids.len());
    assert!(selected(&h).iter().all(|s| !*s));
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run();
    assert_eq!(h.state().anonymize.undecided_count(), pending);
    assert_eq!(selected(&h), before);
    // « Voir le détail » : le tableau ne montre que ce groupe, avec sa puce.
    h.get_by_label(&detail_label(&g)).click();
    h.run();
    let mut shown = h.state().anonymize.visible();
    shown.sort_unstable();
    let mut want = g.ids.clone();
    want.sort_unstable();
    assert_eq!(shown, want);
    h.get_by_label(&column_filter_label("Montant")).click();
    h.run();
    assert!(h.state().anonymize.column_filter.is_none());
    assert!(h.query_by_label(&column_filter_label("Montant")).is_none());
    // Depuis la vue document, « Voir le détail » ouvre le tableau filtré.
    h.state_mut().anonymize.review.mode = VerifyMode::Document;
    h.run();
    h.get_by_label(&detail_label(&g)).click();
    h.run();
    assert_eq!(h.state().anonymize.review.mode, VerifyMode::Table);
    assert!(h.state().anonymize.column_filter.is_some());
}
