//! Fil de travail : les traitements longs (chargement du moteur, analyse,
//! évaluation et corrections du bilan, anonymisation, ouverture et scellement
//! de la clé, restauration, analyse du texte copié) tournent hors du fil de
//! l'interface. Résultats
//! par canal, avancement et annulation par un état partagé.

use crate::moteur::IaStatus;
use crate::ui::service::{BatchReport, FolderAssessment, Rejected, RestoreOutcome};
use anon_core::{AssessSettings, Session};
use anon_engine::{Analysis, DetectionEstimate, Engine, FixUndo, InputFile, Progress};
use anon_vault::VaultError;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// État d'un fichier pendant un traitement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileStatus {
    Pending,
    Running,
    Done,
    Failed,
}

impl FileStatus {
    pub fn label(self) -> &'static str {
        match self {
            FileStatus::Pending => "En attente",
            FileStatus::Running => "En cours",
            FileStatus::Done => "Terminé",
            FileStatus::Failed => "Erreur",
        }
    }
}

/// Échelle de [`Shared::part`] (millièmes).
const PART_SCALE: usize = 1000;

/// Avancement partagé entre le fil de travail et l'interface.
#[derive(Debug, Default)]
pub struct Shared {
    done: AtomicUsize,
    total: AtomicUsize,
    /// Avancement dans le fichier en cours, en millièmes.
    part: AtomicUsize,
    cancel: AtomicBool,
    /// Nom du fichier en cours (affichage seulement, jamais journalisé).
    label: Mutex<String>,
    /// Fichiers en erreur (indices).
    failed: Mutex<Vec<usize>>,
    /// Début du traitement.
    started: Mutex<Option<Instant>>,
    /// Durée annoncée d'une longue lecture par OCR (« Lecture des pages
    /// scannées : environ 3 minutes »).
    estimate: Mutex<Option<String>>,
    /// Durée restante d'une longue analyse, et si l'IA de noms peut sauter les
    /// cellules du fichier.
    detection: Mutex<Option<DetectionEstimate>>,
    /// « Continuer sans l'IA » : cellules restantes lues sans l'IA de noms.
    skip_ner: AtomicBool,
}

impl Shared {
    pub fn fraction(&self) -> f32 {
        let total = self.total.load(Ordering::Relaxed);
        if total == 0 {
            return 0.0;
        }
        let done = self.done.load(Ordering::Relaxed);
        let part = if done < total {
            self.part.load(Ordering::Relaxed).min(PART_SCALE) as f32 / PART_SCALE as f32
        } else {
            0.0
        };
        ((done as f32 + part) / total as f32).min(1.0)
    }

    pub fn label(&self) -> String {
        self.label.lock().map(|l| l.clone()).unwrap_or_default()
    }

    pub fn request_cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    pub fn is_cancel_requested(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    /// Le fichier `index` a échoué (contrôle de fuite, format illisible…).
    pub fn mark_failed(&self, index: usize) {
        if let Ok(mut f) = self.failed.lock() {
            f.push(index);
        }
    }

    /// État du fichier `index` : terminé avant le fichier en cours, en cours,
    /// en attente après lui.
    pub fn status(&self, index: usize) -> FileStatus {
        if self.failed.lock().is_ok_and(|f| f.contains(&index)) {
            return FileStatus::Failed;
        }
        let done = self.done.load(Ordering::Relaxed);
        let total = self.total.load(Ordering::Relaxed);
        if index < done {
            FileStatus::Done
        } else if index == done && done < total {
            FileStatus::Running
        } else {
            FileStatus::Pending
        }
    }

    /// Durée annoncée d'une longue lecture par OCR, s'il y en a une.
    pub fn estimate_label(&self) -> Option<String> {
        self.estimate.lock().ok().and_then(|e| e.clone())
    }

    /// Durée restante d'une longue analyse, s'il y en a une.
    pub fn detection_estimate(&self) -> Option<DetectionEstimate> {
        self.detection.lock().ok().and_then(|e| *e)
    }

    pub fn request_skip_ner(&self) {
        self.skip_ner.store(true, Ordering::Relaxed);
    }

    pub fn is_skip_ner_requested(&self) -> bool {
        self.skip_ner.load(Ordering::Relaxed)
    }

    /// Secondes écoulées depuis le début du traitement (0 s'il n'a pas démarré).
    pub fn elapsed_secs(&self) -> u64 {
        self.started
            .lock()
            .ok()
            .and_then(|s| *s)
            .map_or(0, |t| t.elapsed().as_secs())
    }

    fn reset(&self) {
        self.done.store(0, Ordering::Relaxed);
        self.part.store(0, Ordering::Relaxed);
        self.total.store(0, Ordering::Relaxed);
        self.cancel.store(false, Ordering::Relaxed);
        if let Ok(mut l) = self.label.lock() {
            l.clear();
        }
        if let Ok(mut f) = self.failed.lock() {
            f.clear();
        }
        if let Ok(mut s) = self.started.lock() {
            *s = Some(Instant::now());
        }
        if let Ok(mut e) = self.estimate.lock() {
            *e = None;
        }
        if let Ok(mut e) = self.detection.lock() {
            *e = None;
        }
        self.skip_ner.store(false, Ordering::Relaxed);
    }
}

/// Durée lisible : « 8 s », « 1 min 05 s ».
pub fn duration_label(secs: u64) -> String {
    if secs < 60 {
        format!("{secs} s")
    } else {
        format!("{} min {:02} s", secs / 60, secs % 60)
    }
}

impl Progress for Shared {
    fn step(&self, done: usize, total: usize, label: &str) {
        self.done.store(done, Ordering::Relaxed);
        self.part.store(0, Ordering::Relaxed);
        self.total.store(total, Ordering::Relaxed);
        if let Ok(mut l) = self.label.lock() {
            label.clone_into(&mut l);
        }
    }

    fn cancelled(&self) -> bool {
        self.is_cancel_requested()
    }

    fn within(&self, part: f32) {
        let scaled = (part.clamp(0.0, 1.0) * PART_SCALE as f32) as usize;
        self.part.store(scaled, Ordering::Relaxed);
    }

    fn estimate(&self, remaining: std::time::Duration) {
        if let Ok(mut e) = self.estimate.lock() {
            *e = Some(anon_engine::ocr_estimate_label(remaining));
        }
    }

    fn detection_estimate(&self, estimate: Option<DetectionEstimate>) {
        if let Ok(mut e) = self.detection.lock() {
            *e = estimate;
        }
    }

    fn skip_ner_in_cells(&self) -> bool {
        self.is_skip_ner_requested()
    }
}

/// Ce que renvoie un traitement.
pub enum Msg {
    EngineReady(Arc<Engine>, IaStatus),
    Analyzed {
        inputs: Vec<InputFile>,
        rejected: Vec<Rejected>,
        analysis: Analysis,
    },
    /// Évaluation du dossier pour une révision des décisions et des réglages.
    Assessed {
        revision: u64,
        settings: AssessSettings,
        result: FolderAssessment,
    },
    /// « Tout corriger » : l'analyse corrigée, de quoi l'annuler, l'évaluation.
    FixedAll {
        analysis: Analysis,
        token: FixUndo,
        settings: AssessSettings,
        result: FolderAssessment,
    },
    Anonymized {
        report: BatchReport,
        /// En boîte : la session est la plus grosse charge du message.
        session: Box<Session>,
        inputs: Vec<InputFile>,
        analysis: Analysis,
    },
    /// Clé ouverte pour l'étape Réponse : identifiant pour le trousseau, et
    /// mot de passe retenu (`Some(Ok)`) ou non (`Some(Err(raison))`) s'il était
    /// demandé.
    MapOpened {
        result: Result<Session, VaultError>,
        key_id: Option<String>,
        remembered: Option<Result<(), String>>,
    },
    /// Table existante reprise à l'étape Protéger (mot de passe gardé pour resceller).
    ExistingOpened(Result<Session, VaultError>),
    Restored(Vec<RestoreOutcome>),
    /// Presse-papiers express : texte copié analysé, décisions reprises.
    ExpressPrepared(Box<crate::ui::state::express::Prepared>),
    /// « Mes clés » : échéances lues avec les phrases du trousseau.
    KeyDeadlines(Vec<(std::path::PathBuf, anon_vault::keys::Deadline)>),
    /// Rappel des clés échues : nombre trouvé à la date `today`.
    ExpiredKeys {
        count: usize,
        today: String,
    },
}

impl std::fmt::Debug for Msg {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let name = match self {
            Msg::EngineReady(..) => "EngineReady",
            Msg::Analyzed { .. } => "Analyzed",
            Msg::Assessed { .. } => "Assessed",
            Msg::FixedAll { .. } => "FixedAll",
            Msg::Anonymized { .. } => "Anonymized",
            Msg::MapOpened { .. } => "MapOpened",
            Msg::ExistingOpened(_) => "ExistingOpened",
            Msg::Restored(_) => "Restored",
            Msg::ExpressPrepared(_) => "ExpressPrepared",
            Msg::KeyDeadlines(_) => "KeyDeadlines",
            Msg::ExpiredKeys { .. } => "ExpiredKeys",
        };
        f.write_str(name)
    }
}

/// Lance les traitements, un à la fois (l'interface désactive les actions
/// pendant un traitement).
pub struct Runner {
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    pub shared: Arc<Shared>,
    running: usize,
    /// Exécute sur le fil appelant (tests et instantanés).
    synchronous: bool,
    repaint: Option<egui::Context>,
}

impl std::fmt::Debug for Runner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Runner")
            .field("running", &self.running)
            .field("synchronous", &self.synchronous)
            .finish_non_exhaustive()
    }
}

impl Runner {
    pub fn new(repaint: Option<egui::Context>) -> Self {
        let (tx, rx) = channel();
        Self {
            tx,
            rx,
            shared: Arc::new(Shared::default()),
            running: 0,
            synchronous: false,
            repaint,
        }
    }

    /// Variante qui exécute chaque traitement immédiatement.
    pub fn synchronous() -> Self {
        let mut r = Self::new(None);
        r.synchronous = true;
        r
    }

    pub fn is_busy(&self) -> bool {
        self.running > 0
    }

    pub fn spawn(&mut self, job: impl FnOnce(&Shared) -> Msg + Send + 'static) {
        self.shared.reset();
        self.running += 1;
        if self.synchronous {
            let msg = job(&self.shared);
            let _ = self.tx.send(msg);
            return;
        }
        let tx = self.tx.clone();
        let shared = Arc::clone(&self.shared);
        let ctx = self.repaint.clone();
        std::thread::spawn(move || {
            let msg = job(&shared);
            let _ = tx.send(msg);
            if let Some(ctx) = ctx {
                ctx.request_repaint();
            }
        });
    }

    /// Résultats arrivés depuis le dernier appel.
    pub fn poll(&mut self) -> Vec<Msg> {
        let msgs: Vec<Msg> = self.rx.try_iter().collect();
        self.running = self.running.saturating_sub(msgs.len());
        msgs
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_and_cancel() {
        let s = Shared::default();
        assert_eq!(s.fraction(), 0.0);
        s.step(1, 4, "a.txt");
        assert_eq!(s.fraction(), 0.25);
        assert_eq!(s.label(), "a.txt");
        assert!(!s.cancelled());
        s.request_cancel();
        assert!(s.cancelled());
        s.reset();
        assert!(!s.cancelled());
    }

    /// Un seul gros fichier : la barre avance pendant sa détection, puis le
    /// fichier suivant repart de sa propre part.
    #[test]
    fn progress_within_file() {
        let s = Shared::default();
        s.step(0, 1, "classeur.xlsx");
        assert_eq!(s.fraction(), 0.0);
        s.within(0.5);
        assert_eq!(s.fraction(), 0.5);
        s.within(3.0);
        assert_eq!(s.fraction(), 1.0);
        s.step(1, 2, "b.txt");
        assert_eq!(s.fraction(), 0.5);
        s.within(0.5);
        assert_eq!(s.fraction(), 0.75);
        s.step(2, 2, "");
        assert_eq!(s.fraction(), 1.0);
        s.reset();
        assert_eq!(s.fraction(), 0.0);
    }

    /// Longue lecture par OCR : la durée annoncée par le moteur est affichée,
    /// puis oubliée au traitement suivant.
    #[test]
    fn ocr_estimate_shown_then_reset() {
        let s = Shared::default();
        assert_eq!(s.estimate_label(), None);
        s.estimate(std::time::Duration::from_secs(150));
        assert_eq!(
            s.estimate_label().as_deref(),
            Some("Lecture des pages scannées : environ 3 minutes")
        );
        s.reset();
        assert_eq!(s.estimate_label(), None);
    }

    /// Longue analyse : la durée annoncée et le choix « sans l'IA » sont
    /// oubliés au traitement suivant.
    #[test]
    fn detection_estimate_and_skip_reset() {
        let s = Shared::default();
        assert_eq!(s.detection_estimate(), None);
        assert!(!s.skip_ner_in_cells());
        let e = DetectionEstimate {
            remaining: std::time::Duration::from_secs(600),
            cells: true,
        };
        Progress::detection_estimate(&s, Some(e));
        assert_eq!(s.detection_estimate(), Some(e));
        s.request_skip_ner();
        assert!(s.skip_ner_in_cells());
        s.reset();
        assert_eq!(s.detection_estimate(), None);
        assert!(!s.skip_ner_in_cells());
    }

    #[test]
    fn file_statuses() {
        let s = Shared::default();
        assert_eq!(s.status(0), FileStatus::Pending);
        assert_eq!(s.elapsed_secs(), 0);
        s.step(1, 3, "b.txt");
        s.mark_failed(0);
        assert_eq!(s.status(0), FileStatus::Failed);
        assert_eq!(s.status(1), FileStatus::Running);
        assert_eq!(s.status(2), FileStatus::Pending);
        s.step(3, 3, "");
        assert_eq!(s.status(2), FileStatus::Done);
        s.reset();
        assert_eq!(s.status(0), FileStatus::Pending);
        assert_eq!(duration_label(8), "8 s");
        assert_eq!(duration_label(65), "1 min 05 s");
    }

    #[test]
    fn threaded_job_reports_back() {
        let mut r = Runner::new(None);
        r.spawn(|_| Msg::Restored(Vec::new()));
        assert!(r.is_busy());
        let mut got = Vec::new();
        for _ in 0..200 {
            got = r.poll();
            if !got.is_empty() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(matches!(got.first(), Some(Msg::Restored(_))));
        assert!(!r.is_busy());
    }

    #[test]
    fn synchronous_job_is_ready_at_once() {
        let mut r = Runner::synchronous();
        r.spawn(|_| Msg::MapOpened {
            result: Err(VaultError::NotAVault),
            key_id: None,
            remembered: None,
        });
        assert!(matches!(
            r.poll().first(),
            Some(Msg::MapOpened { result: Err(_), .. })
        ));
    }
}
