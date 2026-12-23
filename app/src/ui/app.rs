//! Fenêtre principale : en-tête (logo, étapes du dossier, et à droite annuler,
//! puce du dossier, recherche de commandes, thème), contenu, barre d'action
//! (un seul message, l'action principale), pied, notifications, voile de
//! dépôt, palette de commandes et panneau des raccourcis. Relie l'état au
//! moteur : les traitements longs passent par le fil de travail.

mod about;
mod express;
mod keys;
mod library;
mod notes;
mod settings;

pub use about::{
    ABOUT_TITLE, COPY_LINK, KNOWN_LIMITS, LINK_COPIED, LITE_PILL, LITE_PILL_GAP, LITE_PILL_W,
    LITE_TIP, RELEASES_URL, SEE_RELEASES, edition, version_line,
};
pub use keys::DESTROY_TITLE as KEY_DESTROY_TITLE;
pub use library::{
    ASK_DONT_KEEP, ASK_KEEP, ASK_TEXT, ASK_TITLE, COPY_PHRASE, EXPORT, EXPORT_ADVICE, IMPORT,
    LIBRARY_TITLE, MERGE, OPEN_LIBRARY, PHRASE_COPIED, UNLOCK,
};
pub use notes::NOTES_TITLE;

use super::clipboard::{Clipboard, MemoryClipboard, SystemClipboard};
use super::hotkeys::{GlobalHotkeys, Hotkeys, NoHotkeys};
use super::org::OrgSettings;
use super::platform::{Platform, SaveRequest, file_entry};
use super::prefs::{self, Preferences};
use super::runner::{Msg, Runner, Shared};
use super::screens;
use super::screens::palette::Outcome as PaletteOutcome;
use super::service::{
    self, anonymize_batch_tracked, assess_folder, fix_all_folder, read_documents, restore_batch,
};
use super::shortcuts::{self, Command};
use super::state::anonymize::{AddReport, AnalyzeJob, AnonymizeState, Busy, ProtectMode};
use super::state::bilan;
use super::state::deanonymize::{DeanonymizeState, MapStatus, is_map};
use super::state::drop_hint;
use super::state::express::ExpressState;
use super::state::files::{self, FileEntry, FileFormat, FolderScan};
use super::state::keys::KeysState;
use super::state::library::LibraryState;
use super::state::palette::{self as pal, PaletteState};
use super::state::review::VerifyMode;
use super::state::toasts::{ToastAction, ToastKind, Toasts, count_label};
use super::state::workspace::{self, FolderFacts, Primary, Screen, Step, StepStatus, Workspace};
use super::theme::{
    self, CONTROL_MD, CONTROL_SM, ThemeChoice, Weight, font, palette, radius, with_alpha,
};
use super::widgets::button::icon_button_tip;
use super::widgets::field::field_id;
use super::widgets::nav::{chip, chip_popup_id, chip_width, menu_heading, menu_row, theme_button};
use super::widgets::{Badge, Icon, PillButton, StepBar, StepItem, toast};
use crate::moteur::IaStatus;
use anon_core::{AssessSettings, Fix, Goal, Recipient, Session};
use anon_engine::Engine;
use anon_vault::keychain::{MemoryStore, SecretStore, SystemStore};
use egui::{
    CentralPanel, Frame, Margin, Panel, RichText, ScrollArea, Stroke, StrokeKind, Ui, vec2,
};
use std::path::PathBuf;
use std::sync::Arc;

/// Largeur maximale du contenu : vérification et réponse (tableau, deux colonnes).
const CONTENT_WIDE: f32 = 1120.0;
/// Largeur maximale du contenu : bilan et envoi.
const CONTENT_NARROW: f32 = 960.0;
/// Hauteur de l'en-tête (`header-height` de la charte : 72 px).
const HEADER_H: f32 = 72.0;
const FOOTER_H: f32 = 40.0;
/// Barre d'action du dossier, au-dessus du pied.
const ACTION_BAR_H: f32 = 64.0;
/// Marge au-dessus et au-dessous du contenu.
const CONTENT_PAD_Y: f32 = 24.0;
/// La même à l'étape Vérifier quand la fenêtre est basse.
const CONTENT_PAD_LOW_Y: f32 = 12.0;
/// Largeur de fenêtre sous laquelle la puce du dossier ne dit que l'objectif.
const CHIP_COMPACT_W: f32 = 1100.0;
/// Texte de la puce quand même l'objectif ne tient pas dans l'en-tête.
const CHIP_SHORT: &str = "Dossier";
/// Largeur minimale du panneau de la puce.
const CHIP_PANEL_W: f32 = 320.0;
/// Largeur minimale du message de la barre d'action.
const ACTION_MESSAGE_MIN_W: f32 = 120.0;
/// Largeur de l'icône de la barre d'action.
const ACTION_ICON_W: f32 = 18.0;
/// Largeur de la confirmation « Fermer le dossier ? ».
const CLOSE_CONFIRM_W: f32 = 440.0;
/// Largeur de la fenêtre d'un texte collé à balises.
const TAGGED_PASTE_W: f32 = 560.0;
/// Largeur et hauteur de la fenêtre « Texte exact qui sera copié ».
const COPY_PREVIEW_W: f32 = 640.0;
const COPY_PREVIEW_MAX_H: f32 = 420.0;
/// Largeur de la confirmation « Changer d'objectif ? ».
const GOAL_CONFIRM_W: f32 = 440.0;
/// Texte de la confirmation du changement d'objectif après l'enregistrement.
pub const GOAL_CONFIRM_TEXT: &str =
    "Changer d'objectif oubliera les fichiers enregistrés à cette étape.";
/// Lien de l'écran Envoyé, et titre de sa fenêtre.
pub const COPY_PREVIEW_LINK: &str = "Voir le texte exact qui sera copié";
pub const COPY_PREVIEW_TITLE: &str = "Texte exact qui sera copié";
/// Texte de la confirmation « Fermer le dossier ? ».
pub const CLOSE_CONFIRM_TEXT: &str = "Le dossier et vos décisions seront oubliés. \
Les fichiers déjà enregistrés et la clé restent sur le disque.";
/// Fenêtre d'un texte collé qui contient des balises, sans clé ouverte : les
/// deux choix.
pub const TAGGED_PASTE_RESTORE: &str = "Ouvrir une clé pour le restaurer";
pub const TAGGED_PASTE_DOCUMENT: &str = "L'ajouter comme document";
/// Mémoire d'egui : le focus a été donné au bouton qui annule d'une
/// confirmation, une fois, à son ouverture.
const CANCEL_FOCUSED: &str = "focus-annuler-confirmation";
/// Largeur du logo dans l'en-tête.
const LOGO_W: f32 = 110.0;
/// En deçà de cette largeur (points), atteinte seulement avec le zoom (la
/// fenêtre ne descend pas sous 900 points à 100 %), le logo de l'en-tête laisse
/// sa place aux étapes d'un dossier ouvert.
const LOGO_HIDDEN_BELOW_W: f32 = prefs::WINDOW_MIN[0];
/// Hauteur d'une ligne du panneau des raccourcis (touche et écart).
const SHORTCUT_ROW_H: f32 = 40.0;
/// Largeur de la colonne des touches du panneau des raccourcis.
const SHORTCUT_KEYS_W: f32 = 190.0;
/// Hauteur du panneau des raccourcis hors liste : marges et titre.
const SHORTCUTS_CHROME_H: f32 = 150.0;
/// Images attendues au plus pour recevoir le texte du presse-papiers.
const PASTE_WAIT_FRAMES: u32 = 30;
/// Intervalle entre deux images d'attente du presse-papiers, en millisecondes.
const PASTE_POLL_MS: u64 = 30;
/// Identifiant du champ de recherche de l'étape Vérifier (dans le document,
/// ou dans le tableau : un seul est affiché à la fois).
pub const SEARCH_FIELD: &str = "recherche-detections";

/// Demandes émises par les écrans, exécutées par `AnonApp`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    PickDocuments,
    TryExamples,
    Analyze(AnalyzeJob),
    /// Relance l'analyse des documents du dossier.
    Reanalyze,
    /// Le texte du presse-papiers devient un document du dossier.
    PasteDocument,
    /// Choisir une clé `.anonmap` : le dossier s'ouvre à l'étape Réponse.
    PickKey,
    Unlock,
    PickExistingMap,
    OpenExistingMap,
    PickOutputDir,
    /// Masquer et enregistrer les documents (étape Envoyer).
    Anonymize,
    ExportText(String),
    /// Copier le texte masqué des documents, avec la phrase d'explication pour
    /// l'IA (la première partie d'un long dossier).
    CopyTextForAi,
    /// Long dossier : copier la partie suivante du texte pour l'IA.
    CopyNextAiPart,
    /// Envoyé : montrer, en lecture seule, le texte que copiera
    /// « Copier le texte pour l'IA ».
    ShowCopyText,
    /// Notification d'une décision, avec « Annuler » (vue tableau).
    UndoableNotice(String),
    PickResponses,
    PickRestoreDir,
    /// Restaurer la réponse collée (à chaque modification).
    RestoreText,
    RestoreFiles,
    /// Colle le presse-papiers dans la réponse et la restaure aussitôt.
    PasteAndRestore,
    OpenFolder(PathBuf),
    /// Copie `text` et affiche la notification `toast`. `sensitive` : vraies
    /// valeurs ou phrase de passe, tenues hors de l'historique (Win+V) et du
    /// presse-papiers en ligne du système.
    Copy {
        text: String,
        toast: &'static str,
        sensitive: bool,
    },
    /// Message d'avertissement (action impossible).
    Notice(&'static str),
    Cancel,
    /// Longue analyse : lire les cellules restantes sans l'IA de noms.
    SkipNerInCells,
    /// Vérifier : aller à la première valeur qui attend une décision, dans son
    /// document (« Vérifier les 4 restantes », « Les vérifier »).
    ReviewRemaining,
    /// Demande de fermer le dossier : ouvre la confirmation.
    AskCloseDossier,
    /// Fermer le dossier, une fois confirmé : décisions et clé oubliées.
    CloseDossier,
    /// Ouvre le panneau de la puce du dossier (objectif, destinataire).
    OpenContextPanel,
    ShowShortcuts,
    /// Ouvre le panneau « Bibliothèque de termes ».
    OpenLibrary,
    /// Ouvre « À propos d'Anonymiseur ».
    OpenAbout,
    /// Ouvre la fenêtre « Notes de version ».
    OpenNotes,
    /// Ouvre « Mes clés de restauration ».
    OpenKeys,
    /// Ouvre une adresse dans le navigateur du système (à la demande de
    /// l'utilisateur ; l'application ne se connecte jamais elle-même).
    OpenUrl(&'static str),
    OpenPalette,
    Go(Step),
    Next,
    Back,
    Home,
    /// Revenir au dossier ouvert depuis l'accueil.
    Resume,
    SetGoal(Goal),
    SetRecipient(Recipient),
    Undo,
    Redo,
    Find,
    /// Bilan : appliquer une correction proposée.
    ApplyFix(Fix),
    /// Bilan : « Tout corriger » (fil de travail, une seule annulation).
    FixAll,
    /// Envoyer : choisir le dossier de la clé de restauration.
    PickKeyDir,
    /// Envoyer : enregistrer la fiche d'évaluation (Markdown ou PDF).
    SaveFiche,
    /// Envoyé : enregistrer le rappel de réévaluation (`.ics`).
    SaveReminder,
    /// Envoyé : choisir le dossier du registre des traitements.
    PickRegisterDir,
    /// Envoyé : ouvrir le dossier du registre des traitements.
    OpenRegister,
    /// Réponse : enregistrer la réponse restaurée (`.md`, `.docx` ou `.odt`).
    SaveRestored(RestoredFormat),
    /// Réponse : détruire la clé (après confirmation).
    DestroyKey,
}

/// Format d'enregistrement de la réponse restaurée.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RestoredFormat {
    Markdown,
    Word,
    OpenDocument,
}

impl RestoredFormat {
    pub fn extension(self) -> &'static str {
        match self {
            RestoredFormat::Markdown => "md",
            RestoredFormat::Word => "docx",
            RestoredFormat::OpenDocument => "odt",
        }
    }
}

/// Sous-titre de la fenêtre « Texte exact qui sera copié » : ce que copie le
/// bouton, en combien de parties, et le nombre de mots.
pub fn copy_preview_subtitle(ai: Option<&anon_engine::AiText>) -> String {
    let Some(ai) = ai else {
        return "Lecture seule : c'est ce que « Copier le texte pour l'IA » met dans le \
presse-papiers."
            .to_owned();
    };
    let words = anon_engine::approx_words(ai.words);
    if ai.is_split() {
        format!(
            "Lecture seule : c'est ce que « Copier en plusieurs parties » met dans le \
presse-papiers, en {} parties ({words}).",
            ai.parts.len()
        )
    } else {
        format!(
            "Lecture seule : c'est ce que « Copier le texte pour l'IA » met dans le \
presse-papiers ({words})."
        )
    }
}

/// Nom proposé pour la réponse restaurée.
pub const RESTORED_NAME: &str = "reponse-restauree";

/// Copie sensible refusée par le presse-papiers du système.
pub const COPY_FAILED: &str =
    "Copie impossible : le presse-papiers du système est indisponible. Réessayez.";

/// Noms des fichiers que produira l'étape Envoyer, et ce dont ils dépendent :
/// révision des décisions, objectif, verdict.
type OutputsCache = (
    (u64, Goal, Option<anon_core::Verdict>),
    Vec<(String, String)>,
);

/// Destination du texte demandé au presse-papiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PasteTarget {
    Document,
    Response,
}

/// Texte collé qui contient des balises, sans clé ouverte : sans doute la
/// réponse d'une IA. Il attend le choix de l'utilisateur.
#[derive(Clone, PartialEq, Eq)]
struct TaggedPaste {
    text: String,
    /// Première balise reconnue, citée dans la fenêtre (« [PERSONNE_1] »).
    tag: String,
}

pub struct AnonApp {
    pub workspace: Workspace,
    pub anonymize: AnonymizeState,
    pub deanonymize: DeanonymizeState,
    pub palette: PaletteState,
    /// Session courante, en mémoire seulement (jamais écrite en clair).
    pub session: Session,
    pub engine: Option<Arc<Engine>>,
    pub ia: Option<IaStatus>,
    /// Notifications (coin bas droit).
    pub toasts: Toasts,
    /// Panneau « Raccourcis » ouvert.
    pub show_shortcuts: bool,
    /// Confirmation « Fermer le dossier ? » ouverte.
    pub close_confirm: bool,
    /// Bibliothèque de termes : listes conservées d'une session à l'autre.
    pub library: LibraryState,
    /// Fenêtre « À propos d'Anonymiseur » ouverte.
    pub about_open: bool,
    /// Fenêtre « Notes de version » ouverte.
    pub notes_open: bool,
    /// Panneau « Mes clés de restauration ».
    pub keys: KeysState,
    /// Lecture des échéances des clés, hors du fil de l'interface.
    keys_runner: Runner,
    /// Réglages d'organisation (fichier facultatif ; vides sans fichier).
    org: OrgSettings,
    /// Changement d'objectif qui attend sa confirmation (des fichiers sont
    /// déjà enregistrés à l'étape Envoyer).
    pub goal_confirm: Option<Goal>,
    /// Texte exact que copiera « Copier le texte pour l'IA », montré en
    /// lecture seule. En mémoire seulement : jamais écrit ni journalisé.
    copy_preview: Option<String>,
    /// Fichiers que produira l'étape Envoyer, pour (révision, objectif,
    /// verdict) : noms affichés seulement.
    outputs_cache: Option<OutputsCache>,
    /// Révision des décisions juste après celle qu'annonce la notification
    /// « Annuler » : une autre décision lui retire son action.
    undo_toast_rev: Option<u64>,
    /// Texte collé à balises en attente : restaurer avec une clé, ou en faire
    /// un document. Jamais dans `Debug` (contenu de l'utilisateur).
    tagged_paste: Option<TaggedPaste>,
    /// Date du jour imposée (`AAAA-MM-JJ`) : instantanés et tests ; `None` :
    /// la date du système.
    pub fixed_today: Option<String>,
    /// Préférences (thème, destinataire, fenêtre).
    pub prefs: Preferences,
    /// Fichier des préférences ; `None` : rien n'est écrit (tests).
    prefs_path: Option<PathBuf>,
    /// Préférences telles qu'enregistrées la dernière fois.
    saved_prefs: Preferences,
    /// Thème appliqué au contexte egui.
    applied_theme: Option<ThemeChoice>,
    /// Collage demandé : images écoulées depuis la demande, et destination.
    paste_wait: Option<(u32, PasteTarget)>,
    /// Analyse demandée pendant le chargement du moteur.
    queued: Option<AnalyzeJob>,
    /// Champ à activer à l'image suivante (il n'existe pas encore à celle-ci).
    pending_focus: Option<egui::Id>,
    /// Instant de l'image en cours (secondes).
    now: f64,
    runner: Runner,
    /// Évaluations faites pendant la vérification : toujours sur un fil à part,
    /// pour que l'écran ne s'arrête jamais pendant le calcul.
    live: Runner,
    /// Évaluation confiée à `live` (révision, réglages), pas encore reçue.
    live_key: Option<(u64, AssessSettings)>,
    /// Trousseau du système (mémoire en test) ; `Err` : la raison pour
    /// laquelle il n'est pas disponible.
    keychain: Result<Arc<dyn SecretStore + Send + Sync>, String>,
    platform: Box<dyn Platform>,
    /// Presse-papiers express : analyse en cours, vérification, notification.
    pub express: ExpressState,
    /// Presse-papiers du système (en mémoire en test).
    clipboard: Box<dyn Clipboard>,
    /// Raccourcis globaux du presse-papiers (aucun en test).
    hotkeys: Box<dyn Hotkeys>,
    /// Analyse du texte copié, hors du fil de l'interface.
    express_runner: Runner,
    /// Horloge des notifications du presse-papiers : celle d'egui s'arrête
    /// quand la fenêtre est cachée.
    started: std::time::Instant,
    /// Horloge imposée (secondes) : tests.
    pub fixed_clock: Option<f64>,
    /// Fenêtres du presse-papiers montrées à la dernière image.
    express_shown: bool,
    /// Images restantes pour donner le focus à la vérification.
    express_focus: u32,
    /// Taille de l'écran de la fenêtre, en points (dernière connue).
    monitor: Option<egui::Vec2>,
    /// Fenêtre du presse-papiers ouverte récemment : à montrer dès sa création
    /// (horloge de `clock`).
    express_reveal_until: f64,
}

impl std::fmt::Debug for AnonApp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AnonApp")
            .field("workspace", &self.workspace)
            .field("engine", &self.engine.is_some())
            .finish_non_exhaustive()
    }
}

impl AnonApp {
    /// Installe le thème, lit les préférences, lance le chargement du moteur
    /// sur le fil de travail.
    pub fn new(ctx: &egui::Context, platform: Box<dyn Platform>) -> Self {
        let path = prefs::default_path();
        let loaded = path.as_deref().map(Preferences::load).unwrap_or_default();
        theme::install(ctx, loaded.theme);
        let mut runner = Runner::new(Some(ctx.clone()));
        runner.spawn(|_| {
            let m = crate::moteur::build();
            Msg::EngineReady(Arc::new(m.engine), m.ia)
        });
        let keychain: Result<Arc<dyn SecretStore + Send + Sync>, String> = match SystemStore::new()
        {
            Ok(s) => Ok(Arc::new(s)),
            Err(e) => Err(service::sentence(&e.to_string())),
        };
        let mut app = Self::assemble(runner, platform, None, None, loaded, path);
        app.live = Runner::new(Some(ctx.clone()));
        app.keychain = keychain;
        app.express_runner = Runner::new(Some(ctx.clone()));
        app.keys_runner = Runner::new(Some(ctx.clone()));
        // Réglages d'organisation : avant les raccourcis globaux, qu'ils
        // peuvent interdire.
        app.org_startup();
        // Raccourcis enregistrés ici, sur le fil principal, la boucle
        // d'événements de winit lancée.
        app.set_express_system(
            Box::new(SystemClipboard::default()),
            Box::new(GlobalHotkeys::new(ctx.clone())),
        );
        // Bibliothèque de termes : ouverte en silence si sa phrase est dans le trousseau.
        app.library_startup();
        // Clés échues : au plus une fois par jour, sur un fil à part.
        app.check_expired_keys();
        app
    }

    /// Moteur déjà chargé, traitements exécutés immédiatement (tests, instantanés).
    /// Préférences par défaut, jamais enregistrées.
    pub fn with_engine(
        ctx: &egui::Context,
        platform: Box<dyn Platform>,
        engine: Arc<Engine>,
        ia: IaStatus,
    ) -> Self {
        let prefs = Preferences::default();
        theme::install(ctx, prefs.theme);
        let mut app = Self::assemble(
            Runner::synchronous(),
            platform,
            Some(engine),
            Some(ia),
            prefs,
            None,
        );
        // Trousseau en mémoire et emplacement de la plateforme : jamais ceux de
        // l'utilisateur. Sans emplacement, la bibliothèque n'est pas proposée.
        app.library_startup();
        app
    }

    fn assemble(
        runner: Runner,
        mut platform: Box<dyn Platform>,
        engine: Option<Arc<Engine>>,
        ia: Option<IaStatus>,
        prefs: Preferences,
        prefs_path: Option<PathBuf>,
    ) -> Self {
        let workspace = Workspace {
            recipient: prefs.recipient,
            ..Workspace::default()
        };
        let session = Session {
            recipient: prefs.recipient,
            ..Session::new()
        };
        let mut anonymize = AnonymizeState::default();
        anonymize.key_dir = platform.keys_dir();
        anonymize.review.preview = prefs.ai_preview;
        anonymize.review.mode = VerifyMode::from_pref(prefs.document_view);
        let mut app = Self {
            workspace,
            anonymize,
            deanonymize: DeanonymizeState::default(),
            palette: PaletteState::default(),
            session,
            engine,
            ia,
            toasts: Toasts::default(),
            show_shortcuts: false,
            close_confirm: false,
            library: LibraryState::default(),
            about_open: false,
            notes_open: false,
            keys: KeysState::default(),
            keys_runner: Runner::synchronous(),
            org: OrgSettings::default(),
            goal_confirm: None,
            copy_preview: None,
            outputs_cache: None,
            undo_toast_rev: None,
            tagged_paste: None,
            fixed_today: None,
            saved_prefs: prefs.clone(),
            prefs,
            prefs_path,
            applied_theme: None,
            paste_wait: None,
            queued: None,
            pending_focus: None,
            now: 0.0,
            runner,
            live: Runner::new(None),
            live_key: None,
            // Tests et instantanés : jamais le trousseau de l'utilisateur.
            keychain: Ok(Arc::new(MemoryStore::new())),
            platform,
            express: ExpressState::default(),
            // Ni le presse-papiers ni les raccourcis de l'utilisateur.
            clipboard: Box::new(MemoryClipboard::default()),
            hotkeys: Box::new(NoHotkeys),
            express_runner: Runner::synchronous(),
            started: std::time::Instant::now(),
            fixed_clock: None,
            express_shown: false,
            express_focus: 0,
            monitor: None,
            express_reveal_until: 0.0,
        };
        // Préférences du dossier : taille de groupe, modèle de fiche, registre.
        app.apply_dossier_settings();
        app
    }

    /// Trousseau utilisé (en mémoire pour les tests et instantanés).
    pub fn keychain(&self) -> Option<&(dyn SecretStore + Send + Sync)> {
        self.keychain.as_ref().ok().map(|k| k.as_ref())
    }

    /// Raison pour laquelle le trousseau n'est pas disponible.
    pub fn keychain_unavailable(&self) -> Option<&str> {
        self.keychain.as_ref().err().map(String::as_str)
    }

    /// Date du jour, `AAAA-MM-JJ` (imposée en test).
    pub fn today(&self) -> String {
        self.fixed_today
            .clone()
            .unwrap_or_else(anon_vault::retention::today)
    }

    /// Réglages de l'évaluation : objectif, destinataire, réponses de contexte.
    pub fn assess_settings(&self) -> AssessSettings {
        self.anonymize
            .bilan
            .settings(self.workspace.goal, self.workspace.recipient)
    }

    /// Avancement du traitement en cours (affichage, tests).
    pub fn progress(&self) -> Arc<Shared> {
        Arc::clone(&self.runner.shared)
    }

    /// Un traitement de l'utilisateur est en cours (analyse, écriture, clé…).
    pub fn is_busy(&self) -> bool {
        self.anonymize.busy.is_some() || self.deanonymize.busy.is_some()
    }

    /// Ce que la navigation doit savoir du dossier.
    pub fn facts(&self) -> FolderFacts {
        FolderFacts {
            documents: self.anonymize.documents(),
            analyzed: self.anonymize.analysis.is_some(),
            selected: self.anonymize.selected_count(),
            written: self.anonymize.report.is_some(),
            key: self.deanonymize.has_key(),
            busy: self.is_busy(),
            // La dernière évaluation, même si une décision la fait recalculer :
            // l'action principale ne change pas pendant le recalcul.
            fixes_left: self
                .anonymize
                .bilan
                .latest
                .as_ref()
                .is_some_and(|a| bilan::fixes_left(&a.assessment)),
            undecided: self.anonymize.undecided_count(),
        }
    }

    /// La fenêtre « Ce texte contient des balises » attend un choix.
    pub fn tagged_paste_pending(&self) -> bool {
        self.tagged_paste.is_some()
    }

    /// Contexte de la palette de commandes.
    fn palette_context(&self) -> pal::Context {
        pal::Context {
            screen: self.workspace.screen,
            step: self.workspace.step,
            goal: self.workspace.goal,
            recipient: self.workspace.recipient,
            theme: self.prefs.theme,
            facts: self.facts(),
            can_undo: self.anonymize.can_undo(),
            can_redo: self.anonymize.can_redo(),
            fix_all: self.fix_all_blocker(),
            global_hotkeys: self.prefs.clipboard_hotkeys && !self.org.hotkeys_forbidden(),
            hotkeys_fixed: self.org.hotkeys_forbidden(),
            key_open: self.deanonymize.is_unlocked(),
            zoom_percent: pal::zoom_percent(self.prefs.zoom_factor()),
        }
    }

    /// Ce qui empêche « Tout corriger », en une phrase.
    pub fn fix_all_blocker(&self) -> Option<&'static str> {
        if self.is_busy() {
            return Some(workspace::BUSY);
        }
        if self.workspace.screen != Screen::Folder || self.anonymize.analysis.is_none() {
            return Some(workspace::NO_DOCUMENT);
        }
        match self.anonymize.assessment(&self.assess_settings()) {
            None => Some(super::state::anonymize::ASSESSING),
            Some(a) if !bilan::fixes_left(&a.assessment) => Some(pal::NOTHING_TO_FIX),
            Some(_) => None,
        }
    }

    /// Toutes les actions de la palette, avec leur état.
    pub fn palette_entries(&self) -> Vec<pal::Entry> {
        pal::entries(&self.palette_context())
    }

    fn toast(&mut self, kind: ToastKind, text: impl Into<String>) {
        self.toasts.push(kind, text, self.now);
    }

    /// Notification d'une décision, avec « Annuler » (Ctrl+Z). Seule la
    /// dernière garde son action : « Annuler » défait la dernière décision.
    fn toast_undo(&mut self, text: impl Into<String>) {
        self.toasts.drop_actions();
        self.toasts
            .push_with(ToastKind::Info, text, Some(ToastAction::Undo), self.now);
        self.undo_toast_rev = Some(self.anonymize.revision);
    }

    /// La fenêtre « Texte exact qui sera copié » est ouverte.
    pub fn copy_preview_open(&self) -> bool {
        self.copy_preview.is_some()
    }

    /// Applique le thème choisi au contexte (effectif à l'image suivante).
    fn apply_theme(&mut self, ctx: &egui::Context) {
        if self.applied_theme != Some(self.prefs.theme) {
            ctx.set_theme(self.prefs.theme.preference());
            self.applied_theme = Some(self.prefs.theme);
            ctx.request_repaint();
        }
    }

    /// Retient le destinataire et la taille de la fenêtre ; enregistre les
    /// préférences quand un réglage choisi par l'utilisateur change.
    fn track_prefs(&mut self, ctx: &egui::Context) {
        self.prefs.recipient = self.workspace.recipient;
        self.track_dossier_prefs();
        // Taille à l'échelle 100 % : la fenêtre rouverte ne grandit ni ne
        // rétrécit avec le zoom.
        if let Some(r) = ctx.input(|i| i.viewport().inner_rect) {
            let z = ctx.zoom_factor();
            self.prefs.window = Some([r.width() * z, r.height() * z]);
        }
        let changed = Preferences {
            window: self.saved_prefs.window,
            ..self.prefs.clone()
        } != self.saved_prefs;
        if changed {
            self.save_prefs();
        }
    }

    /// Écrit les préférences (sauf en test, sans fichier).
    pub fn save_prefs(&mut self) {
        if let Some(path) = &self.prefs_path {
            let _ = self.prefs.save(path);
        }
        self.saved_prefs = self.prefs.clone();
    }

    fn supported(&self) -> Vec<&'static str> {
        self.engine
            .as_ref()
            .map(|e| e.supported_extensions())
            .unwrap_or_default()
    }

    /// Fichiers déposés ou choisis : documents du dossier, clé, ou fichiers à
    /// restaurer à l'étape Réponse.
    pub fn add_paths(&mut self, paths: Vec<PathBuf>) {
        self.add_entries(paths.into_iter().map(file_entry).collect());
    }

    fn add_entries(&mut self, entries: Vec<FileEntry>) {
        if entries.is_empty() {
            return;
        }
        if self.is_busy() {
            self.toast(ToastKind::Warning, workspace::BUSY);
            return;
        }
        let in_response =
            self.workspace.screen == Screen::Folder && self.workspace.step == Step::Response;
        if in_response {
            let (maps, docs): (Vec<FileEntry>, Vec<FileEntry>) =
                entries.into_iter().partition(|e| is_map(&e.path));
            if let Some(m) = maps.into_iter().last() {
                self.open_key(m.path);
            }
            let before = self.deanonymize.input_files.len();
            self.deanonymize.add_input_files(docs);
            let added = self.deanonymize.input_files.len() - before;
            if added > 0 {
                self.toast(
                    ToastKind::Success,
                    format!(
                        "{} à restaurer.",
                        count_label(added, "fichier ajouté", "fichiers ajoutés")
                    ),
                );
            }
            return;
        }
        let supported = self.supported();
        // Un dossier déposé ou choisi : son contenu, parcouru récursivement.
        let (dirs, entries): (Vec<FileEntry>, Vec<FileEntry>) =
            entries.into_iter().partition(|e| e.path.is_dir());
        let mut scan = FolderScan::default();
        let accepts = |p: &std::path::Path| {
            if supported.is_empty() {
                FileFormat::from_path(p).is_supported()
            } else {
                supported.contains(&service::extension(p).as_str())
            }
        };
        for d in &dirs {
            scan.add_dir(&d.path, &accepts);
        }
        let all = entries.into_iter().chain(scan.files.iter().cloned());
        let report = self.anonymize.add_files(all, &supported);
        if dirs.is_empty() {
            self.report_added(&report);
        } else {
            let ignored = scan.ignored + report.outputs + report.refused;
            let text = files::folder_message(&scan, report.added, ignored);
            let kind = if scan.capped || report.added == 0 {
                ToastKind::Warning
            } else {
                ToastKind::Success
            };
            self.toast(kind, text);
        }
        match (&report.map, report.added) {
            (Some(map), 0) => self.open_key(map.clone()),
            (Some(map), _) => {
                let _ = self.deanonymize.choose_map(map.clone());
            }
            _ => {}
        }
        if report.added > 0 {
            self.start_analysis();
        }
    }

    /// Une seule notification pour un ajout de fichiers.
    fn report_added(&mut self, report: &AddReport) {
        let mut parts = Vec::new();
        if report.added > 0 {
            parts.push(count_label(
                report.added,
                "fichier ajouté au dossier",
                "fichiers ajoutés au dossier",
            ));
        }
        if report.outputs > 0 {
            parts.push(count_label(
                report.outputs,
                "fichier déjà masqué ignoré",
                "fichiers déjà masqués ignorés",
            ));
        }
        if report.refused > 0 {
            parts.push(format!(
                "{} : la raison est indiquée à l'écran",
                count_label(report.refused, "fichier refusé", "fichiers refusés")
            ));
        }
        if report.map.is_some() && report.added > 0 {
            parts.push("clé de restauration choisie pour l'étape Réponse".to_owned());
        }
        if parts.is_empty() {
            return;
        }
        let kind = if report.refused > 0 || report.added == 0 {
            ToastKind::Warning
        } else {
            ToastKind::Success
        };
        let mut text = parts.join(" ; ");
        text.push('.');
        self.toast(kind, text);
    }

    /// Lance l'analyse des documents du dossier et ouvre l'étape Vérifier.
    fn start_analysis(&mut self) {
        match self.anonymize.begin_analysis() {
            Ok(job) => self.spawn_analysis(job),
            Err(e) => self.toast(ToastKind::Warning, e.message()),
        }
    }

    /// Confie l'analyse au fil de travail (ou la met en attente du moteur).
    fn spawn_analysis(&mut self, job: AnalyzeJob) {
        self.workspace.enter(Step::Verify);
        let Some(engine) = self.engine.clone() else {
            self.queued = Some(job);
            return;
        };
        let opts = self.anonymize.analyze_options();
        let mut session = self.session.clone();
        // L'objectif décide de la sélection par défaut des postes.
        session.goal = self.workspace.goal;
        self.runner.spawn(move |progress| {
            let (inputs, rejected) = read_documents(&job);
            let analysis = engine.analyze(&inputs, &opts, &session, progress);
            Msg::Analyzed {
                inputs,
                rejected,
                analysis,
            }
        });
    }

    /// Choisit une clé de restauration et ouvre le dossier à l'étape Réponse.
    /// Si son mot de passe est retenu sur cet ordinateur, elle s'ouvre sans le
    /// demander ; sinon le champ du mot de passe prend le focus.
    fn open_key(&mut self, path: PathBuf) {
        if let Err(e) = self.deanonymize.choose_map(path.clone()) {
            self.toast(ToastKind::Error, e.message());
            return;
        }
        self.workspace.enter(Step::Response);
        let bytes = std::fs::read(&path).ok();
        let key_id = bytes.as_deref().and_then(anon_vault::keychain::key_id);
        self.deanonymize.key_id = key_id.clone();
        let recalled = match (self.keychain(), &key_id) {
            (Some(store), Some(id)) => store.recall(id).ok().flatten(),
            _ => None,
        };
        match (recalled, bytes) {
            (Some(password), Some(bytes)) => {
                self.deanonymize.busy = Some(super::state::deanonymize::Busy::Opening);
                let password = password.to_string();
                self.runner.spawn(move |_| Msg::MapOpened {
                    result: anon_vault::open(&bytes, &password),
                    key_id,
                    remembered: None,
                });
            }
            _ => self.pending_focus = Some(field_id(screens::response::PASSWORD_FIELD)),
        }
    }

    /// Demande l'évaluation du dossier si la dernière est périmée : sur le fil
    /// principal au bilan et à l'envoi (ou la première fois), sur un fil à part
    /// pendant la vérification, pour que l'écran ne s'arrête jamais.
    fn reconcile_assessment(&mut self) {
        if self.workspace.screen != Screen::Folder
            || self.is_busy()
            || self.anonymize.analysis.is_none()
        {
            return;
        }
        let Some(engine) = self.engine.clone() else {
            return;
        };
        let settings = self.assess_settings();
        let in_verify = self.workspace.step == Step::Verify;
        let first = self.anonymize.bilan.latest.is_none();
        let live = in_verify && !first;
        if !live && self.live_key.is_some() && self.anonymize.bilan.pending == self.live_key {
            // Le bilan attend : la demande partie sur le fil à part est refaite ici.
            self.anonymize.bilan.pending = None;
            self.live_key = None;
        }
        if live && self.live.is_busy() {
            // Une seule évaluation à la fois sur le fil à part.
            return;
        }
        let Some(job) = self.anonymize.begin_assessment(settings) else {
            return;
        };
        let key = (job.revision, job.settings);
        let work = move |_: &Shared| {
            let mut analysis = job.analysis;
            let result = assess_folder(&engine, &mut analysis, &job.masks, &job.settings);
            Msg::Assessed {
                revision: job.revision,
                settings: job.settings,
                result,
            }
        };
        if live {
            self.live_key = Some(key);
            self.live.spawn(work);
        } else {
            self.runner.spawn(work);
        }
    }

    fn take_dropped_files(&mut self, ui: &Ui) {
        let dropped: Vec<PathBuf> = ui.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect()
        });
        if !dropped.is_empty() {
            self.add_paths(dropped);
        }
    }

    /// Résultats du fil de travail.
    pub fn poll(&mut self) {
        let mut msgs = self.runner.poll();
        msgs.extend(self.live.poll());
        msgs.extend(self.keys_runner.poll());
        for msg in msgs {
            match msg {
                Msg::EngineReady(engine, ia) => {
                    self.engine = Some(engine);
                    self.ia = Some(ia);
                    if let Some(job) = self.queued.take() {
                        self.spawn_analysis(job);
                    }
                }
                Msg::Analyzed {
                    inputs,
                    rejected,
                    analysis,
                } => {
                    let ok =
                        self.anonymize
                            .analysis_done(inputs, rejected, analysis, &self.session);
                    if ok {
                        self.workspace.enter(Step::Verify);
                    } else if self.anonymize.documents() == 0 {
                        self.workspace.home();
                        self.toast(
                            ToastKind::Warning,
                            "Aucun document n'a pu être lu : la raison est indiquée à l'écran.",
                        );
                    }
                }
                Msg::Assessed {
                    revision,
                    settings,
                    result,
                } => {
                    if self.live_key == Some((revision, settings)) {
                        self.live_key = None;
                    }
                    self.anonymize.assessment_done(revision, settings, result);
                }
                Msg::FixedAll {
                    analysis,
                    token,
                    settings,
                    result,
                } => {
                    let changed = self.anonymize.fix_all_done(
                        analysis,
                        token,
                        settings,
                        result,
                        &self.session,
                    );
                    if changed {
                        let undo = shortcuts::UNDO.label();
                        self.toast(
                            ToastKind::Success,
                            format!("Corrections appliquées. {undo} les annule toutes."),
                        );
                    } else {
                        self.toast(ToastKind::Info, "Aucune correction à appliquer.");
                    }
                }
                Msg::Anonymized {
                    report,
                    session,
                    inputs,
                    analysis,
                } => {
                    self.session = *session;
                    let (kind, text) = written_message(&report);
                    if let Some(map) = &report.map_path {
                        self.deanonymize
                            .open_in_memory(service::file_name(map), self.session.clone());
                        self.deanonymize.key_path = Some(map.clone());
                        self.deanonymize.key_id = report.key_id.clone();
                        self.restore_text_now();
                    }
                    let remembered = report.remembered.clone();
                    self.anonymize.anonymize_done(report, inputs, analysis);
                    self.toast(kind, text);
                    if let Some(Err(why)) = remembered {
                        let what = super::state::anonymize::not_remembered(
                            self.anonymize.protect.sent_generated,
                        );
                        self.toast(ToastKind::Warning, format!("{what} : {why}"));
                    }
                }
                Msg::ExistingOpened(r) => {
                    self.anonymize
                        .existing_opened(r.map_err(|e| service::vault_message(&e)));
                }
                Msg::MapOpened {
                    result,
                    key_id,
                    remembered,
                } => {
                    let ok = result.is_ok();
                    self.deanonymize
                        .unlock_done(result.map_err(|e| service::vault_message(&e)));
                    if ok {
                        if key_id.is_some() {
                            self.deanonymize.key_id = key_id;
                        }
                        match remembered {
                            Some(Ok(())) => self.toast(
                                ToastKind::Success,
                                "Clé ouverte. Mot de passe retenu sur cet ordinateur.",
                            ),
                            Some(Err(why)) => self.toast(
                                ToastKind::Warning,
                                format!("Clé ouverte. Mot de passe non retenu : {why}"),
                            ),
                            None => self.toast(ToastKind::Success, "Clé ouverte."),
                        }
                        self.restore_text_now();
                    }
                }
                Msg::Restored(results) => self.deanonymize.restore_files_done(results),
                Msg::ExpressPrepared(p) => self.express_prepared(*p),
                Msg::KeyDeadlines(read) => self.key_deadlines_read(read),
                Msg::ExpiredKeys { count, today } => {
                    self.prefs.keys_expired = count;
                    self.prefs.keys_checked_on = Some(today);
                }
            }
        }
    }

    /// Raccourcis clavier de cette image.
    fn run_commands(&mut self, commands: Vec<Command>, fx: &mut Vec<Effect>) {
        for c in commands {
            // Taille de l'interface : partout, même une fenêtre ouverte.
            match c {
                Command::ZoomIn => {
                    self.zoom_by(1);
                    continue;
                }
                Command::ZoomOut => {
                    self.zoom_by(-1);
                    continue;
                }
                Command::ZoomReset => {
                    self.prefs.zoom = prefs::ZOOM_DEFAULT;
                    continue;
                }
                _ => {}
            }
            if self.tagged_paste.is_some() {
                // Fenêtre modale : Échap la ferme sans rien ajouter.
                if c == Command::Back {
                    self.tagged_paste = None;
                }
                continue;
            }
            if self.close_confirm {
                // La confirmation est modale : Échap l'annule, le reste attend.
                if c == Command::Back {
                    self.close_confirm = false;
                }
                continue;
            }
            if self.goal_confirm.is_some()
                || self.copy_preview.is_some()
                || self.anonymize.keep_all_confirm.is_some()
            {
                // Fenêtres modales : Échap les ferme sans rien changer.
                if c == Command::Back {
                    self.goal_confirm = None;
                    self.copy_preview = None;
                    self.anonymize.keep_all_confirm = None;
                }
                continue;
            }
            if self.library.asking {
                // Proposition de conservation : Échap ne conserve rien.
                if c == Command::Back {
                    self.library.session_only();
                }
                continue;
            }
            if self.keys.open {
                // « Mes clés » : Échap annule la confirmation, puis ferme.
                if c == Command::Back {
                    self.keys_back();
                }
                continue;
            }
            if self.library.open || self.about_open || self.notes_open {
                // Panneau de la bibliothèque, « À propos » et notes de version :
                // Échap les ferme.
                if c == Command::Back {
                    self.about_open = false;
                    self.notes_open = false;
                    if self.library.open {
                        self.close_library_panel();
                    }
                }
                continue;
            }
            if self.palette.open && !matches!(c, Command::Palette | Command::Help) {
                // egui retire le focus du champ à Échap avant cette lecture :
                // Échap arrive ici, et ferme la palette.
                if c == Command::Back {
                    self.palette.close();
                }
                continue;
            }
            match c {
                Command::Palette => {
                    self.show_shortcuts = false;
                    self.palette.toggle();
                }
                Command::Help => {
                    self.palette.close();
                    self.show_shortcuts = !self.show_shortcuts;
                }
                Command::Back => {
                    if self.is_busy() {
                        fx.push(Effect::Cancel);
                    } else if self.show_shortcuts {
                        self.show_shortcuts = false;
                    } else {
                        fx.push(Effect::Back);
                    }
                }
                Command::Open if !self.is_busy() => {
                    let in_response = self.workspace.screen == Screen::Folder
                        && self.workspace.step == Step::Response;
                    fx.push(if in_response {
                        Effect::PickResponses
                    } else {
                        Effect::PickDocuments
                    });
                }
                Command::Open => {}
                Command::Next => fx.push(Effect::Next),
                Command::Undo => fx.push(Effect::Undo),
                Command::Redo => fx.push(Effect::Redo),
                Command::Find => fx.push(Effect::Find),
                Command::ZoomIn | Command::ZoomOut | Command::ZoomReset => {}
            }
        }
    }

    /// Action principale de l'étape (bouton de la barre d'action, Ctrl+Entrée).
    fn primary_action(&mut self, fx: &mut Vec<Effect>) {
        if self.workspace.screen == Screen::Home {
            let f = self.facts();
            if f.documents > 0 || f.key {
                fx.push(Effect::Resume);
            } else {
                self.toast(
                    ToastKind::Info,
                    "Déposez des fichiers ou collez un texte pour commencer.",
                );
            }
            return;
        }
        if let Some(why) = self.primary_blocker() {
            self.toast(ToastKind::Warning, why);
            return;
        }
        let f = self.facts();
        match workspace::primary(self.workspace.step, self.workspace.goal, &f) {
            Primary::GoTo(s) => fx.push(Effect::Go(s)),
            Primary::ReviewRemaining => fx.push(Effect::ReviewRemaining),
            Primary::FixAll => fx.push(Effect::FixAll),
            Primary::Write => fx.push(Effect::Anonymize),
            Primary::OpenOutput => {
                if let Some(r) = &self.anonymize.report {
                    fx.push(Effect::OpenFolder(r.out_dir.clone()));
                }
            }
            Primary::CopyRestored => {
                if let Some((text, _)) = &self.deanonymize.text_result {
                    fx.push(Effect::Copy {
                        text: text.clone(),
                        toast: "Réponse restaurée copiée",
                        sensitive: true,
                    });
                }
            }
        }
    }

    /// Ce qui empêche l'action principale de l'étape, en une phrase.
    fn primary_blocker(&self) -> Option<&'static str> {
        let f = self.facts();
        if f.busy {
            return Some(workspace::BUSY);
        }
        match workspace::primary(self.workspace.step, self.workspace.goal, &f) {
            Primary::GoTo(s) => workspace::blocker(s, self.workspace.goal, &f),
            Primary::ReviewRemaining => None,
            Primary::FixAll => self.fix_all_blocker(),
            Primary::Write => self
                .anonymize
                .protect_blocker()
                .or_else(|| self.anonymize.verdict_blocker(&self.assess_settings())),
            Primary::OpenOutput => None,
            Primary::CopyRestored => self
                .deanonymize
                .text_result
                .is_none()
                .then_some("Collez d'abord la réponse de l'IA."),
        }
    }

    /// Libellé du bouton principal de l'étape.
    fn primary_label(&self) -> String {
        let f = self.facts();
        match workspace::primary(self.workspace.step, self.workspace.goal, &f) {
            Primary::GoTo(Step::Response) => "Passer à la réponse",
            Primary::GoTo(Step::Bilan) => "Voir le bilan",
            Primary::GoTo(_) => "Continuer",
            Primary::ReviewRemaining => return workspace::review_remaining_label(f.undecided),
            Primary::FixAll => "Tout corriger",
            Primary::Write => "Masquer et enregistrer",
            Primary::OpenOutput => "Ouvrir le dossier des fichiers",
            Primary::CopyRestored => "Copier la réponse restaurée",
        }
        .to_owned()
    }

    /// Message unique de la barre d'action.
    fn status_message(&self) -> String {
        let a = &self.anonymize;
        match self.workspace.step {
            Step::Verify => match a.busy {
                Some(b) => format!("{}…", b.label()),
                None if a.analysis.is_some() => a.review_summary(),
                None => "Aucun document analysé.".to_owned(),
            },
            Step::Bilan => match (a.busy, a.assessment(&self.assess_settings())) {
                (Some(b), _) => format!("{}…", b.label()),
                (None, Some(x)) => bilan::verdict_line(&x.assessment),
                (None, None) => "Évaluation du dossier en cours…".to_owned(),
            },
            Step::Send => match (&a.report, a.busy) {
                (_, Some(b)) => format!("{}…", b.label()),
                (None, None) => match a
                    .protect_blocker()
                    .or_else(|| a.verdict_blocker(&self.assess_settings()))
                {
                    Some(why) => why.to_owned(),
                    None => {
                        let docs = count_label(a.documents(), "document", "documents");
                        // Des valeurs non vérifiées partiront en clair : la barre le dit.
                        match a.undecided_split().1.len() {
                            0 => format!("Prêt : {docs} à masquer et enregistrer."),
                            1 => format!("Prêt : {docs} · 1 valeur non vérifiée restera visible"),
                            n => format!(
                                "Prêt : {docs} · {n} valeurs non vérifiées resteront visibles"
                            ),
                        }
                    }
                },
                (Some(_), None) if self.deanonymize.has_key() => format!(
                    "Quand l'IA a répondu, copiez sa réponse puis revenez ici ({}).",
                    shortcuts::PASTE.label()
                ),
                (Some(_), None) => {
                    "Fichiers enregistrés sans clé : aucun retour possible.".to_owned()
                }
            },
            Step::Response => {
                let key = self.deanonymize.key_name().unwrap_or_default().to_owned();
                match (&self.deanonymize.map, &self.deanonymize.text_result) {
                    (MapStatus::Locked { .. }, _) => {
                        "Saisissez le mot de passe de la clé pour l'ouvrir.".to_owned()
                    }
                    (_, Some((_, r))) => format!(
                        "{} · Clé ouverte : {key}",
                        count_label(r.restored, "valeur restaurée", "valeurs restaurées")
                    ),
                    _ => format!(
                        "Clé ouverte : {key}. Collez la réponse de l'IA ({}).",
                        shortcuts::PASTE.label()
                    ),
                }
            }
        }
    }

    /// Forme courte du message de la barre d'action, pour une fenêtre étroite :
    /// le verdict du Bilan, et à l'étape Réponse ce qui reste à faire ou le
    /// nombre de valeurs restaurées, sans le nom de la clé (écrit sur l'écran).
    fn status_message_short(&self) -> Option<String> {
        if self.anonymize.busy.is_some() {
            return None;
        }
        match self.workspace.step {
            // Le bouton dit déjà ce qui reste à vérifier : les valeurs masquées.
            Step::Verify if self.anonymize.undecided_count() > 0 => Some(count_label(
                self.anonymize.selected_count(),
                "valeur masquée",
                "valeurs masquées",
            )),
            Step::Bilan => self
                .anonymize
                .assessment(&self.assess_settings())
                .map(|x| bilan::verdict_short(&x.assessment)),
            Step::Response => match (&self.deanonymize.map, &self.deanonymize.text_result) {
                (MapStatus::Locked { .. }, _) => None,
                (_, Some((_, r))) => Some(count_label(
                    r.restored,
                    "valeur restaurée",
                    "valeurs restaurées",
                )),
                _ => Some(format!(
                    "Collez la réponse de l'IA ({}).",
                    shortcuts::PASTE.label()
                )),
            },
            _ => None,
        }
    }

    /// Texte du presse-papiers demandé (« Coller un texte », « Coller la réponse »).
    fn receive_paste(&mut self, ctx: &egui::Context) {
        let Some((waited, target)) = self.paste_wait else {
            return;
        };
        let pasted = ctx.input_mut(|i| {
            let pos = i
                .events
                .iter()
                .position(|e| matches!(e, egui::Event::Paste(_)));
            pos.map(|p| i.events.remove(p))
        });
        match pasted {
            Some(egui::Event::Paste(text)) if !text.trim().is_empty() => {
                self.paste_wait = None;
                self.paste_text(target, text);
            }
            Some(_) => {
                self.paste_wait = None;
                self.toast(
                    ToastKind::Warning,
                    "Le presse-papiers ne contient pas de texte.",
                );
            }
            None if waited >= PASTE_WAIT_FRAMES => {
                self.paste_wait = None;
                self.toast(
                    ToastKind::Warning,
                    "Le presse-papiers ne contient pas de texte.",
                );
            }
            None => {
                self.paste_wait = Some((waited + 1, target));
                ctx.request_repaint_after(std::time::Duration::from_millis(PASTE_POLL_MS));
            }
        }
    }

    /// Destination d'un Ctrl+V sans champ actif : la réponse de l'IA quand une
    /// clé est ouverte et que le dossier a déjà produit ses fichiers, qu'il n'y a
    /// pas de dossier (clé seule), ou qu'on est à l'étape Réponse ; sinon un
    /// nouveau document du dossier.
    fn paste_target(&self) -> PasteTarget {
        let f = self.facts();
        let on_response =
            self.workspace.screen == Screen::Folder && self.workspace.step == Step::Response;
        if f.key && (f.written || f.documents == 0 || on_response) {
            PasteTarget::Response
        } else {
            PasteTarget::Document
        }
    }

    /// Ctrl+V sans champ actif : le texte devient un document du dossier, ou la
    /// réponse de l'IA, collée et restaurée (voir [`Self::paste_target`]).
    fn take_unrequested_paste(&mut self, ctx: &egui::Context) {
        if self.paste_wait.is_some()
            || self.palette.open
            || self.show_shortcuts
            || self.library.open
            || self.library.asking
            || self.about_open
            || self.notes_open
            || self.keys.open
            || ctx.text_edit_focused()
        {
            return;
        }
        let pasted = ctx.input_mut(|i| {
            let pos = i
                .events
                .iter()
                .position(|e| matches!(e, egui::Event::Paste(_)));
            pos.map(|p| i.events.remove(p))
        });
        let Some(egui::Event::Paste(text)) = pasted else {
            return;
        };
        let target = self.paste_target();
        if target == PasteTarget::Response {
            if self.is_busy() {
                self.toast(ToastKind::Warning, workspace::BUSY);
                return;
            }
            // La réponse restaurée s'affiche à l'étape Réponse.
            self.workspace.enter(Step::Response);
            self.entered(Step::Response);
        }
        self.paste_text(target, text);
    }

    fn paste_text(&mut self, target: PasteTarget, text: String) {
        match target {
            PasteTarget::Document => {
                if self.is_busy() {
                    self.toast(ToastKind::Warning, workspace::BUSY);
                    return;
                }
                // Des balises sans clé ouverte : sans doute la réponse d'une IA.
                // L'utilisateur choisit : la restaurer, ou en faire un document.
                if !self.deanonymize.is_unlocked()
                    && let Some(tag) = anon_replace::first_tag(&text)
                {
                    self.palette.close();
                    self.show_shortcuts = false;
                    self.tagged_paste = Some(TaggedPaste {
                        text,
                        tag: tag.to_string(),
                    });
                    return;
                }
                self.add_pasted_document(&text);
            }
            PasteTarget::Response => {
                self.deanonymize.pasted = text;
                if !self.deanonymize.is_unlocked() {
                    self.toast(
                        ToastKind::Info,
                        "Réponse collée : ouvrez la clé pour la restaurer.",
                    );
                    return;
                }
                self.restore_text_now();
                if let Some((_, r)) = &self.deanonymize.text_result {
                    let msg = format!(
                        "Réponse collée : {}.",
                        count_label(r.restored, "balise restaurée", "balises restaurées")
                    );
                    self.toast(ToastKind::Success, msg);
                }
            }
        }
    }

    /// Le texte collé devient un document du dossier ; l'analyse est relancée.
    fn add_pasted_document(&mut self, text: &str) {
        match self.anonymize.add_pasted(text) {
            Ok(name) => {
                self.toast(
                    ToastKind::Success,
                    format!("Texte collé ajouté au dossier : {name}."),
                );
                self.start_analysis();
            }
            Err(e) => self.toast(ToastKind::Warning, e.message()),
        }
    }

    /// « Ouvrir une clé pour le restaurer » : le texte collé devient la réponse
    /// de l'IA, restaurée dès que la clé choisie est ouverte.
    fn restore_tagged_paste(&mut self) {
        let Some(TaggedPaste { text, .. }) = self.tagged_paste.take() else {
            return;
        };
        self.deanonymize.pasted = text;
        match self.platform.pick_map() {
            Some(path) => self.open_key(path),
            None => self.toast(
                ToastKind::Info,
                "Réponse gardée : ouvrez une clé pour la restaurer.",
            ),
        }
    }

    /// « L'ajouter comme document » : le texte collé rejoint le dossier.
    fn add_tagged_paste(&mut self) {
        if let Some(TaggedPaste { text, .. }) = self.tagged_paste.take() {
            if self.is_busy() {
                self.toast(ToastKind::Warning, workspace::BUSY);
                return;
            }
            self.add_pasted_document(&text);
        }
    }

    /// Demande le texte du presse-papiers (il arrive à une image suivante).
    fn request_paste(&mut self, ctx: &egui::Context, target: PasteTarget) {
        // Le texte collé ne doit pas aller dans un champ qui aurait le focus.
        ctx.memory_mut(|m| {
            if let Some(f) = m.focused() {
                m.surrender_focus(f);
            }
        });
        ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste);
        self.paste_wait = Some((0, target));
        ctx.request_repaint();
    }

    /// Restaure la réponse collée, si une clé est ouverte et qu'il y a un texte.
    fn restore_text_now(&mut self) {
        let Some(engine) = self.engine.clone() else {
            return;
        };
        if self.deanonymize.is_unlocked() {
            let _ = self
                .deanonymize
                .restore_text_marked(|t, s| engine.restore_text_marked(t, s));
        }
    }

    fn go(&mut self, step: Step) {
        let f = self.facts();
        match self.workspace.go(step, &f) {
            Ok(()) => self.entered(step),
            Err(why) => self.toast(ToastKind::Warning, why),
        }
    }

    /// Arrivée sur une étape : le premier champ utile prend le focus. À
    /// l'envoi d'une nouvelle clé, une phrase de passe est proposée et la clé
    /// reçoit son nom (heure locale).
    fn entered(&mut self, step: Step) {
        if step == Step::Send && self.anonymize.report.is_none() {
            let st = &mut self.anonymize;
            if st.key_name.is_none() {
                st.key_name = Some(service::key_file_name(&service::local_now()));
            }
            if self.workspace.goal == Goal::Mask
                && st.protect.mode == ProtectMode::NewPassword
                && st.protect.password.is_empty()
            {
                st.protect.propose_passphrase();
            }
        }
        self.pending_focus = match step {
            Step::Send
                if self.anonymize.report.is_none()
                    && self.workspace.goal == Goal::Mask
                    && self.anonymize.protect.password.is_empty() =>
            {
                Some(field_id(screens::send::PASSWORD_FIELD))
            }
            Step::Response if matches!(self.deanonymize.map, MapStatus::Locked { .. }) => {
                Some(field_id(screens::response::PASSWORD_FIELD))
            }
            _ => None,
        };
    }

    fn apply(&mut self, ui: &Ui, effects: Vec<Effect>) {
        for e in effects {
            self.apply_one(ui, e);
        }
    }

    fn apply_one(&mut self, ui: &Ui, effect: Effect) {
        match effect {
            Effect::PickDocuments => {
                if self.is_busy() {
                    return;
                }
                let files = self.platform.pick_documents();
                self.add_entries(files);
            }
            Effect::TryExamples => self.try_examples(),
            Effect::Analyze(job) => self.spawn_analysis(job),
            Effect::Reanalyze => self.start_analysis(),
            Effect::PasteDocument => {
                if self.is_busy() {
                    self.toast(ToastKind::Warning, workspace::BUSY);
                } else {
                    self.request_paste(ui.ctx(), PasteTarget::Document);
                }
            }
            Effect::PickKey => {
                if let Some(path) = self.platform.pick_map() {
                    self.open_key(path);
                }
            }
            Effect::Unlock => {
                if let Ok((path, password)) = self.deanonymize.begin_unlock() {
                    let remember = self.deanonymize.remember;
                    let store = self.keychain.as_ref().ok().cloned();
                    self.runner.spawn(move |_| {
                        let (result, key_id) = match std::fs::read(&path) {
                            Ok(bytes) => (
                                anon_vault::open(&bytes, &password),
                                anon_vault::keychain::key_id(&bytes),
                            ),
                            Err(_) => (Err(anon_vault::VaultError::NotAVault), None),
                        };
                        // Retenu seulement si le mot de passe ouvre bien la clé.
                        let remembered =
                            (remember && result.is_ok()).then(|| match (&store, &key_id) {
                                (Some(s), Some(id)) => {
                                    s.remember(id, &password).map_err(|e| e.to_string())
                                }
                                _ => Err(anon_vault::VaultError::KeychainUnavailable.to_string()),
                            });
                        Msg::MapOpened {
                            result,
                            key_id,
                            remembered,
                        }
                    });
                }
            }
            Effect::PickExistingMap => {
                if let Some(path) = self.platform.pick_map() {
                    self.anonymize.protect.existing_path = Some(path);
                    self.anonymize.protect.existing = None;
                    self.anonymize.protect.existing_error = None;
                }
            }
            Effect::OpenExistingMap => {
                let Some(path) = self.anonymize.protect.existing_path.clone() else {
                    return;
                };
                let password = self.anonymize.protect.password.clone();
                self.anonymize.busy = Some(Busy::OpeningKey);
                self.runner.spawn(move |_| {
                    Msg::ExistingOpened(match std::fs::read(&path) {
                        Ok(bytes) => anon_vault::open(&bytes, &password),
                        Err(_) => Err(anon_vault::VaultError::NotAVault),
                    })
                });
            }
            Effect::PickOutputDir => {
                if let Some(dir) = self.platform.pick_folder(self.anonymize.out_dir.as_deref()) {
                    self.anonymize.out_dir = Some(dir);
                }
            }
            Effect::Anonymize => self.anonymize_now(),
            Effect::ExportText(name) => self.export_text(&name),
            Effect::CopyTextForAi => self.copy_text_for_ai(ui.ctx()),
            Effect::CopyNextAiPart => self.copy_next_ai_part(ui.ctx()),
            Effect::ShowCopyText => self.show_copy_text(),
            Effect::UndoableNotice(text) => self.toast_undo(text),
            Effect::PickResponses => {
                let files = self.platform.pick_responses();
                let n = files.len();
                self.deanonymize.add_input_files(files);
                if n > 0 {
                    self.toast(
                        ToastKind::Success,
                        format!(
                            "{} à restaurer.",
                            count_label(n, "fichier ajouté", "fichiers ajoutés")
                        ),
                    );
                }
            }
            Effect::PickRestoreDir => {
                if let Some(dir) = self
                    .platform
                    .pick_folder(self.deanonymize.out_dir.as_deref())
                {
                    self.deanonymize.out_dir = Some(dir);
                }
            }
            Effect::RestoreText => self.restore_text_now(),
            Effect::RestoreFiles => self.restore_files(),
            Effect::PasteAndRestore => {
                let f = self.facts();
                if let Some(why) = workspace::blocker(Step::Response, self.workspace.goal, &f) {
                    self.toast(ToastKind::Warning, why);
                    return;
                }
                self.workspace.enter(Step::Response);
                if let Some(why) = self.deanonymize.paste_blocker() {
                    self.entered(Step::Response);
                    self.toast(ToastKind::Warning, why);
                    return;
                }
                self.request_paste(ui.ctx(), PasteTarget::Response);
            }
            Effect::OpenFolder(dir) => self.platform.open_folder(&dir),
            Effect::Copy {
                text,
                toast,
                sensitive,
            } => {
                if sensitive {
                    // Presse-papiers du système, comme le presse-papiers
                    // express : `copy_text` d'egui ne sait pas exclure la
                    // copie de l'historique. Jamais de repli sur lui.
                    if !self.clipboard.write_text(&text, true) {
                        self.toast(ToastKind::Error, COPY_FAILED);
                        return;
                    }
                } else {
                    ui.ctx().copy_text(text);
                }
                self.toast(ToastKind::Success, toast);
            }
            Effect::Notice(msg) => self.toast(ToastKind::Warning, msg),
            Effect::Cancel => self.runner.shared.request_cancel(),
            Effect::SkipNerInCells => self.runner.shared.request_skip_ner(),
            Effect::AskCloseDossier => {
                if self.is_busy() {
                    self.toast(ToastKind::Warning, workspace::BUSY);
                } else {
                    self.palette.close();
                    self.show_shortcuts = false;
                    self.close_confirm = true;
                }
            }
            Effect::CloseDossier => self.close_dossier(),
            Effect::ReviewRemaining => {
                let f = self.facts();
                match self.workspace.go(Step::Verify, &f) {
                    Ok(()) => {
                        self.entered(Step::Verify);
                        self.anonymize.review_first_undecided(&self.session);
                    }
                    Err(why) => self.toast(ToastKind::Warning, why),
                }
            }
            Effect::OpenContextPanel => {
                self.palette.close();
                self.show_shortcuts = false;
                egui::Popup::open_id(ui.ctx(), chip_popup_id());
                ui.ctx().request_repaint();
            }
            Effect::ShowShortcuts => {
                self.palette.close();
                self.show_shortcuts = true;
            }
            Effect::OpenLibrary => {
                self.palette.close();
                self.show_shortcuts = false;
                self.library.open = true;
            }
            Effect::OpenAbout => {
                self.palette.close();
                self.show_shortcuts = false;
                self.about_open = true;
            }
            Effect::OpenNotes => {
                self.palette.close();
                self.show_shortcuts = false;
                self.about_open = false;
                self.notes_open = true;
            }
            Effect::OpenKeys => self.open_keys_panel(),
            Effect::OpenUrl(url) => ui.ctx().open_url(egui::OpenUrl::new_tab(url)),
            Effect::OpenPalette => {
                self.show_shortcuts = false;
                self.palette.open();
            }
            Effect::Go(step) => self.go(step),
            Effect::Next => {
                let mut fx = Vec::new();
                self.primary_action(&mut fx);
                self.apply(ui, fx);
            }
            Effect::Back => {
                let f = self.facts();
                self.workspace.back(&f);
            }
            Effect::Home => self.workspace.home(),
            Effect::Resume => {
                let f = self.facts();
                let step = if f.documents == 0 && !f.analyzed && f.key {
                    Step::Response
                } else {
                    self.workspace.step
                };
                self.workspace.enter(step);
                self.entered(step);
            }
            // Des fichiers déjà enregistrés seraient oubliés : on le demande.
            Effect::SetGoal(g) if self.anonymize.report.is_some() && g != self.workspace.goal => {
                self.palette.close();
                self.show_shortcuts = false;
                self.goal_confirm = Some(g);
            }
            Effect::SetGoal(g) => self.set_goal(g),
            Effect::SetRecipient(r) => {
                self.workspace.recipient = r;
                self.session.recipient = r;
            }
            Effect::Undo => {
                // La décision qu'annonçait une notification « Annuler » est
                // défaite : la notification part. Une autre décision a suivi :
                // elle perd seulement son action.
                if self.undo_toast_rev == Some(self.anonymize.revision) {
                    self.toasts.dismiss_actionable();
                } else {
                    self.toasts.drop_actions();
                }
                self.undo_toast_rev = None;
                let done = self
                    .engine
                    .clone()
                    .and_then(|e| self.anonymize.undo(&e, &self.session));
                match done {
                    Some(a) => self.toast(ToastKind::Info, format!("Annulé : {}.", a.label())),
                    None => self.toast(ToastKind::Info, "Aucune décision à annuler."),
                }
            }
            Effect::Redo => {
                let done = self
                    .engine
                    .clone()
                    .and_then(|e| self.anonymize.redo(&e, &self.session));
                match done {
                    Some(a) => self.toast(ToastKind::Info, format!("Rétabli : {}.", a.label())),
                    None => self.toast(ToastKind::Info, "Aucune décision à rétablir."),
                }
            }
            Effect::Find => {
                if self.anonymize.analysis.is_some() {
                    self.go(Step::Verify);
                    self.pending_focus = Some(field_id(SEARCH_FIELD));
                }
            }
            Effect::ApplyFix(fix) => {
                let Some(engine) = self.engine.clone() else {
                    return;
                };
                if self.anonymize.apply_fix(&engine, &fix, &self.session) {
                    let undo = shortcuts::UNDO.label();
                    self.toast(
                        ToastKind::Success,
                        format!("Correction appliquée. {undo} l'annule."),
                    );
                } else {
                    self.toast(ToastKind::Info, "Cette correction est déjà appliquée.");
                }
            }
            Effect::FixAll => self.fix_all(),
            Effect::PickKeyDir if self.org.keys_dir.is_some() => {
                self.toast(ToastKind::Info, crate::ui::org::FIXED_BY_ORG);
            }
            Effect::PickKeyDir => {
                let start = self.anonymize.key_dir.clone();
                if let Some(dir) = self.platform.pick_folder(start.as_deref()) {
                    self.anonymize.key_dir = Some(dir);
                }
            }
            Effect::SaveFiche => self.save_fiche(),
            Effect::SaveReminder => self.save_reminder(),
            Effect::PickRegisterDir => self.pick_register_dir(),
            Effect::OpenRegister => self.open_register(),
            Effect::SaveRestored(format) => self.save_restored(format),
            Effect::DestroyKey => self.destroy_key(),
        }
    }

    /// Change l'objectif : la protection suit, et les postes laissés visibles
    /// par défaut changent avec lui.
    fn set_goal(&mut self, g: Goal) {
        self.goal_confirm = None;
        self.workspace.goal = g;
        self.anonymize.apply_goal(g);
        self.anonymize.apply_goal_to_analysis(g, &self.session);
    }

    /// « Voir le texte exact qui sera copié » : le texte de « Copier le texte
    /// pour l'IA », phrase d'explication comprise, gardé en mémoire le temps
    /// de la fenêtre.
    fn show_copy_text(&mut self) {
        let Some(ai) = self.ai_text() else {
            return;
        };
        let text = ai.parts.join("\n\n");
        if ai.documents == 0 {
            self.toast(
                ToastKind::Warning,
                "Aucun texte à copier : joignez les fichiers à la conversation.",
            );
            return;
        }
        self.palette.close();
        self.show_shortcuts = false;
        self.copy_preview = Some(text);
    }

    /// « Tout corriger » : sur le fil de travail, une seule annulation.
    fn fix_all(&mut self) {
        let Some(engine) = self.engine.clone() else {
            return;
        };
        let settings = self.assess_settings();
        match self.anonymize.begin_fix_all(settings) {
            Ok(job) => self.runner.spawn(move |_| {
                let mut analysis = job.analysis;
                let (token, result) =
                    fix_all_folder(&engine, &mut analysis, &job.masks, &job.settings);
                Msg::FixedAll {
                    analysis,
                    token,
                    settings: job.settings,
                    result,
                }
            }),
            Err(e) => self.toast(ToastKind::Warning, e.message()),
        }
    }

    /// Enregistre la réponse restaurée en `.md`, `.docx` ou `.odt`.
    fn save_restored(&mut self, format: RestoredFormat) {
        let Some((text, _)) = self.deanonymize.text_result.clone() else {
            self.toast(ToastKind::Warning, "Collez d'abord la réponse de l'IA.");
            return;
        };
        let name = format!("{RESTORED_NAME}.{}", format.extension());
        let filter: &[(&str, &[&str])] = match format {
            RestoredFormat::Markdown => &[("Markdown", &["md"])],
            RestoredFormat::Word => &[("Document Word", &["docx"])],
            RestoredFormat::OpenDocument => &[("Document OpenDocument", &["odt"])],
        };
        let start = self.deanonymize.out_dir.clone();
        let request = SaveRequest {
            title: "Enregistrer la réponse restaurée",
            start: start.as_deref(),
            name: &name,
            filters: filter,
        };
        let Some(path) = self.platform.save_file(request) else {
            return;
        };
        let written = service::restored_bytes(&text, &path)
            .and_then(|bytes| service::save_bytes(&path, &bytes));
        match written {
            Ok(()) => self.toast(
                ToastKind::Success,
                format!("Réponse enregistrée : {}.", service::file_name(&path)),
            ),
            Err(why) => self.toast(ToastKind::Error, why),
        }
    }

    /// Détruit la clé ouverte : fichier supprimé, mot de passe oublié par le
    /// trousseau. Les documents d'origine restent, eux, des données personnelles.
    fn destroy_key(&mut self) {
        if !self.deanonymize.can_destroy() {
            return;
        }
        let d = &self.deanonymize;
        let done = service::destroy_key(
            d.key_path.as_deref(),
            d.key_id.as_deref(),
            self.keychain
                .as_ref()
                .ok()
                .map(|k| k.as_ref() as &dyn SecretStore),
        );
        if !done.file {
            self.deanonymize.destroy_confirm = false;
            self.toast(
                ToastKind::Error,
                "Suppression impossible : la clé est peut-être ouverte dans une autre \
                 application. Rien n'a été détruit.",
            );
            return;
        }
        self.deanonymize.destroy_done();
        let kind = if done.keychain {
            ToastKind::Success
        } else {
            ToastKind::Warning
        };
        let text = if done.keychain {
            "Clé détruite."
        } else {
            "Clé détruite. Le mot de passe n'a pas pu être retiré du trousseau."
        };
        self.toast(kind, text);
    }

    /// Masque et enregistre les documents (étape Envoyer).
    fn anonymize_now(&mut self) {
        let Some(engine) = self.engine.clone() else {
            return;
        };
        let settings = self.assess_settings();
        let blocker = self
            .anonymize
            .protect_blocker()
            .or_else(|| self.anonymize.verdict_blocker(&settings));
        if let Some(why) = blocker {
            self.toast(ToastKind::Warning, why);
            return;
        }
        let Ok(mut job) = self.anonymize.begin_anonymize() else {
            return;
        };
        job.plan.settings = settings;
        let mut session = job.session.take().unwrap_or_else(|| self.session.clone());
        session.recipient = self.workspace.recipient;
        let keychain = self.keychain.as_ref().ok().cloned();
        self.runner.spawn(move |progress| {
            let mut session = session;
            let report = anonymize_batch_tracked(
                &engine,
                &job.inputs,
                &job.analysis,
                &job.never,
                &job.masks,
                &mut session,
                &job.plan,
                keychain.as_deref().map(|k| k as &dyn SecretStore),
                progress,
                &|i| progress.mark_failed(i),
            );
            drop(job.plan);
            Msg::Anonymized {
                report,
                session: Box::new(session),
                inputs: job.inputs,
                analysis: job.analysis,
            }
        });
    }

    fn restore_files(&mut self) {
        let Some(engine) = self.engine.clone() else {
            return;
        };
        if let Ok(job) = self.deanonymize.begin_restore_files() {
            self.runner.spawn(move |progress| {
                let (inputs, unreadable) = service::read_inputs(&job.paths);
                let mut results =
                    restore_batch(&engine, &inputs, &job.session, &job.out_dir, progress);
                results.extend(unreadable.into_iter().map(|r| service::RestoreOutcome {
                    name: r.name,
                    result: Err(r.reason),
                }));
                Msg::Restored(results)
            });
        } else if let Some(why) = self.deanonymize.files_blocker() {
            self.toast(ToastKind::Warning, why);
        }
    }

    /// Texte pour l'IA du dernier envoi : préparé avec le lot, sinon calculé.
    fn ai_text(&self) -> Option<anon_engine::AiText> {
        let engine = self.engine.as_ref()?;
        let report = self.anonymize.report.as_ref()?;
        Some(report.ai_text.clone().unwrap_or_else(|| {
            service::text_for_ai(engine, &self.anonymize.inputs, report, &self.session)
        }))
    }

    /// « Copier le texte pour l'IA », ou, pour un long dossier, « Copier en
    /// plusieurs parties » : la première partie.
    fn copy_text_for_ai(&mut self, ctx: &egui::Context) {
        let Some(ai) = self.ai_text() else {
            return;
        };
        let Some(first) = ai.parts.first().filter(|_| ai.documents > 0) else {
            self.toast(
                ToastKind::Warning,
                "Aucun texte à copier : joignez les fichiers à la conversation.",
            );
            return;
        };
        ctx.copy_text(first.clone());
        let split = ai.is_split();
        if let Some(r) = self.anonymize.report.as_mut() {
            r.ai_parts_copied = split.then_some(1);
        }
        let text = if split {
            format!(
                "Partie 1 sur {} copiée : collez-la dans la conversation, puis copiez la partie \
suivante.",
                ai.parts.len()
            )
        } else {
            format!(
                "Texte pour l'IA copié : {}.",
                count_label(ai.documents, "document", "documents")
            )
        };
        self.toast(ToastKind::Success, text);
    }

    /// « Copier la partie suivante » du texte pour l'IA d'un long dossier.
    fn copy_next_ai_part(&mut self, ctx: &egui::Context) {
        let Some(ai) = self.ai_text() else {
            return;
        };
        let Some(copied) = self
            .anonymize
            .report
            .as_ref()
            .and_then(|r| r.ai_parts_copied)
        else {
            return;
        };
        let Some(part) = ai.parts.get(copied) else {
            return;
        };
        ctx.copy_text(part.clone());
        let total = ai.parts.len();
        let now = copied + 1;
        if let Some(r) = self.anonymize.report.as_mut() {
            r.ai_parts_copied = Some(now);
        }
        let text = if now >= total {
            format!("Partie {now} sur {total} copiée : c'est la dernière.")
        } else {
            format!("Partie {now} sur {total} copiée.")
        };
        self.toast(ToastKind::Success, text);
    }

    /// Oublie le dossier et la clé en mémoire. Les listes « toujours masquer »
    /// et « ne jamais masquer » restent jusqu'à la fermeture de l'application ;
    /// les fichiers déjà enregistrés et la clé écrite sur le disque restent.
    fn close_dossier(&mut self) {
        self.close_confirm = false;
        if self.is_busy() {
            self.toast(ToastKind::Warning, workspace::BUSY);
            return;
        }
        self.session = Session {
            recipient: self.workspace.recipient,
            ..Session::new()
        };
        self.anonymize.reset();
        self.anonymize.review.preview = self.prefs.ai_preview;
        self.apply_dossier_settings();
        self.goal_confirm = None;
        self.copy_preview = None;
        self.deanonymize.lock();
        self.workspace = Workspace {
            recipient: self.workspace.recipient,
            ..Workspace::default()
        };
        self.palette.close();
        self.queued = None;
        self.toast(ToastKind::Info, "Dossier fermé.");
    }

    /// Charge les exemples fictifs, en un clic : toujours le même dossier
    /// (`Documents/Anonymiseur/Exemples`), réutilisé ; dialogue seulement si le
    /// dossier Documents est introuvable.
    fn try_examples(&mut self) {
        if self.is_busy() {
            return;
        }
        let dir = match self.platform.examples_dir() {
            Some(d) => d,
            None => match self.platform.pick_examples_folder() {
                Some(parent) => parent.join(service::EXAMPLES_FALLBACK_DIR),
                None => return,
            },
        };
        self.load_examples(&dir);
    }

    /// Prépare les exemples dans `dir` (fichiers manquants recréés, rien
    /// d'écrasé), les ajoute au dossier et lance l'analyse.
    pub fn load_examples(&mut self, dir: &std::path::Path) {
        match service::prepare_examples(dir) {
            Ok(ready) => {
                let supported = self.supported();
                let total = ready.documents.len();
                let report = self
                    .anonymize
                    .add_files(ready.documents.into_iter().map(file_entry), &supported);
                let msg = if report.added == 0 && total > 0 {
                    "Exemples prêts : ils sont déjà dans le dossier.".to_owned()
                } else {
                    format!(
                        "Exemples prêts : {} fictifs, dans {}.",
                        count_label(report.added, "document", "documents"),
                        examples_place(dir)
                    )
                };
                self.toast(ToastKind::Success, msg);
                if report.added > 0 {
                    self.start_analysis();
                } else if self.anonymize.analysis.is_some() {
                    self.workspace.enter(Step::Verify);
                }
            }
            Err(_) => self.toast(
                ToastKind::Error,
                "Préparation des exemples impossible : le dossier Documents n'est pas accessible en écriture.",
            ),
        }
    }

    /// Nom proposé pour le texte masqué d'un fichier, en `.md`, comme les
    /// fichiers produits (`anon_engine::masked_file_name`) : valeurs validées
    /// du nom remplacées par leurs balises, `_anonyme` seulement si
    /// l'évaluation à jour conclut à l'anonymat.
    pub fn export_text_name(&self, name: &str) -> String {
        let stem = name.rsplit_once('.').map(|(s, _)| s).unwrap_or(name);
        let verdict = self
            .anonymize
            .assessment(&self.assess_settings())
            .map(|a| a.assessment.verdict);
        anon_engine::masked_file_name(&format!("{stem}.md"), &self.session, verdict)
    }

    /// Fichiers que l'enregistrement produira : (document, fichier produit),
    /// noms calculés comme à l'écriture (valeurs du nom masquées, suffixe de
    /// l'objectif). Recalculés seulement quand les décisions, l'objectif ou le
    /// verdict changent.
    fn planned_outputs(&mut self) -> Vec<(String, String)> {
        let goal = self.workspace.goal;
        let verdict = self
            .anonymize
            .assessment(&self.assess_settings())
            .map(|a| a.assessment.verdict);
        let key = (self.anonymize.revision, goal, verdict);
        if let Some((k, names)) = &self.outputs_cache
            && *k == key
        {
            return names.clone();
        }
        let (Some(engine), Some(analysis)) =
            (self.engine.as_ref(), self.anonymize.analysis.as_ref())
        else {
            return Vec::new();
        };
        let mut session = self.session.clone();
        session.goal = goal;
        engine.apply_selection(analysis, &mut session);
        let names: Vec<(String, String)> = analysis
            .files
            .iter()
            .filter(|f| f.error.is_none())
            .map(|f| {
                let out = anon_engine::masked_file_name(&f.name, &session, verdict);
                (f.name.clone(), out)
            })
            .collect();
        self.outputs_cache = Some((key, names.clone()));
        names
    }

    /// Texte masqué d'un fichier bloqué par la vérification finale, en `.md`.
    fn export_text(&mut self, name: &str) {
        let Some(engine) = self.engine.clone() else {
            return;
        };
        let Some(input) = self.anonymize.input(name).cloned() else {
            return;
        };
        let suggested = self.export_text_name(name);
        let start = self.anonymize.report.as_ref().map(|r| r.out_dir.clone());
        let request = SaveRequest {
            title: "Enregistrer le texte masqué",
            start: start.as_deref(),
            name: &suggested,
            filters: &[("Markdown", &["md"])],
        };
        let Some(path) = self.platform.save_file(request) else {
            return;
        };
        let (kind, msg) = match engine.export_text(&input, &self.session) {
            Ok(text) => match std::fs::write(&path, text) {
                Ok(()) => (
                    ToastKind::Success,
                    format!("Texte masqué enregistré : {}.", service::file_name(&path)),
                ),
                Err(_) => (
                    ToastKind::Error,
                    "Écriture impossible à cet endroit.".to_owned(),
                ),
            },
            Err(e) => (ToastKind::Error, service::sentence(&e.to_string())),
        };
        self.toast(kind, msg);
    }

    // --- Rendu ---------------------------------------------------------------

    fn header(&mut self, ui: &mut Ui, fx: &mut Vec<Effect>) {
        let p = palette();
        let in_folder = self.workspace.screen == Screen::Folder;
        let items = self.step_items();
        let bar = StepBar::new(&items);
        // Annuler : sa place est réservée dès qu'un dossier est ouvert, pour que
        // les étapes ne bougent pas ; grisé sans dossier analysé ou pendant un
        // traitement (le seul « Annuler » actif est alors celui du traitement).
        let undo_shown = in_folder;
        let undo_ready = !self.is_busy() && self.anonymize.analysis.is_some();
        let goal = self.workspace.goal.label();
        let recipient = self.workspace.recipient.label();
        let chip_name = format!("Objectif et destinataire : {goal} · {recipient}");
        let narrow = ui.ctx().content_rect().width() < CHIP_COMPACT_W;
        let logo_shown = !in_folder || ui.ctx().content_rect().width() >= LOGO_HIDDEN_BELOW_W;
        Panel::top("entete")
            .exact_size(HEADER_H)
            .resizable(false)
            .frame(
                Frame::new()
                    .fill(p.surface)
                    .inner_margin(Margin::symmetric(24, 0))
                    .stroke(Stroke::new(1.0, p.border)),
            )
            .show(ui, |ui| {
                let full = ui.max_rect();
                let logo = if p.dark_mode {
                    egui::include_image!("../../../assets/charte/logo-white-color.png")
                } else {
                    egui::include_image!("../../../assets/charte/logo-color.png")
                };
                // Fenêtre étroite : des écarts resserrés, pour que l'objectif tienne.
                let gap = if narrow { p.space(2) } else { p.space(3) };
                let bar_w = if in_folder { bar.width(ui) } else { 0.0 };
                // Texte de la puce : « objectif · destinataire », puis l'objectif
                // seul (fenêtre étroite ou manque de place), puis « Dossier ».
                let variants = [
                    format!("{goal} · {recipient}"),
                    goal.to_owned(),
                    CHIP_SHORT.to_owned(),
                ];
                let cluster = |chip_w: f32| {
                    let mut w = 2.0 * CONTROL_MD + gap + chip_w + gap;
                    if undo_shown {
                        w += CONTROL_MD + gap;
                    }
                    w
                };
                // Édition Lite : la pastille se place après le logo ; la place est
                // réservée aux étapes, qui ne bougent pas.
                let after_logo = if crate::moteur::EDITION_LITE {
                    LITE_PILL_W
                } else {
                    p.space(4)
                };
                let logo_w = if logo_shown { LOGO_W } else { 0.0 };
                let left_edge = full.min.x + logo_w + after_logo;
                let room = |w: f32| full.max.x - w - p.space(4) - left_edge;
                let first = usize::from(narrow);
                let chosen = variants
                    .iter()
                    .skip(first)
                    .find(|t| room(cluster(chip_width(ui, t))) >= bar_w)
                    .or(variants.last())
                    .cloned()
                    .unwrap_or_default();
                let right_w = if in_folder {
                    cluster(chip_width(ui, &chosen))
                } else {
                    2.0 * CONTROL_MD + gap
                };
                ui.horizontal_centered(|ui| {
                    if logo_shown {
                        ui.add(
                            egui::Image::new(logo)
                                .fit_to_exact_size(vec2(LOGO_W, 36.0))
                                .alt_text("Skazy Formation"),
                        );
                    }
                    if crate::moteur::EDITION_LITE {
                        ui.add_space(LITE_PILL_GAP);
                        ui.add(Badge::warning(LITE_PILL).tiny())
                            .on_hover_text(LITE_TIP);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        theme_button(ui, &mut self.prefs.theme);
                        let search = icon_button_tip(
                            ui,
                            Icon::Search,
                            "Commandes",
                            &shortcuts::with_shortcut("Commandes", shortcuts::PALETTE),
                            p.text,
                            CONTROL_MD,
                            true,
                        );
                        if search.clicked() {
                            fx.push(Effect::OpenPalette);
                        }
                        if !in_folder {
                            return;
                        }
                        let button = chip(ui, &chosen, &chip_name);
                        egui::Popup::menu(&button)
                            .gap(4.0)
                            .show(|ui| self.context_panel(ui, fx));
                        if undo_shown {
                            let can = undo_ready && self.anonymize.can_undo();
                            let tip = if can {
                                shortcuts::with_shortcut("Annuler", shortcuts::UNDO)
                            } else if self.is_busy() {
                                workspace::BUSY.to_owned()
                            } else {
                                "Aucune décision à annuler.".to_owned()
                            };
                            let undo = icon_button_tip(
                                ui,
                                Icon::Undo,
                                "Annuler",
                                &tip,
                                p.text,
                                CONTROL_MD,
                                can,
                            );
                            if undo.clicked() {
                                fx.push(Effect::Undo);
                            }
                        }
                    });
                });
                if in_folder {
                    let right_edge = full.max.x - right_w - p.space(4);
                    let x = (full.center().x - bar_w / 2.0)
                        .clamp(left_edge, (right_edge - bar_w).max(left_edge));
                    let rect = egui::Rect::from_min_size(
                        egui::pos2(x, full.center().y - CONTROL_SM / 2.0),
                        vec2(bar_w + 1.0, CONTROL_SM),
                    );
                    let clicked = ui
                        .scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| bar.show(ui))
                        .inner;
                    if let Some(i) = clicked
                        && let Some(s) = Step::from_index(i)
                    {
                        fx.push(Effect::Go(s));
                    }
                }
            });
    }

    /// Panneau de la puce du dossier : objectif, destinataire, puis « Fermer le
    /// dossier » (qui demande confirmation).
    fn context_panel(&self, ui: &mut Ui, fx: &mut Vec<Effect>) {
        let p = palette();
        ui.set_min_width(CHIP_PANEL_W);
        ui.spacing_mut().item_spacing.y = 0.0;
        let docs = self.anonymize.documents();
        let detail = if docs == 0 && self.deanonymize.has_key() {
            "Dossier : clé de restauration seule".to_owned()
        } else {
            format!("Dossier : {}", count_label(docs, "document", "documents"))
        };
        ui.horizontal(|ui| {
            ui.add_space(12.0);
            ui.label(
                RichText::new(detail)
                    .font(font(Weight::Regular, p.text_sm))
                    .color(p.text_secondary),
            );
        });
        menu_heading(ui, "Objectif");
        for g in Goal::ALL {
            let selected = self.workspace.goal == *g;
            if menu_row(ui, g.label(), selected, None, true).clicked() && !selected {
                fx.push(Effect::SetGoal(*g));
            }
            // La conséquence de l'objectif, comme sur l'accueil.
            ui.horizontal(|ui| {
                ui.add_space(12.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(workspace::goal_summary(*g))
                            .font(font(Weight::Regular, p.text_xs))
                            .color(p.text_secondary),
                    )
                    .wrap(),
                );
            });
            ui.add_space(4.0);
        }
        menu_heading(ui, "Destinataire");
        for r in Recipient::ALL {
            let selected = self.workspace.recipient == *r;
            if menu_row(ui, r.label(), selected, None, true).clicked() && !selected {
                fx.push(Effect::SetRecipient(*r));
            }
            // Qui est ce destinataire, en une phrase.
            ui.horizontal(|ui| {
                ui.add_space(12.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(workspace::recipient_summary(*r))
                            .font(font(Weight::Regular, p.text_xs))
                            .color(p.text_secondary),
                    )
                    .wrap(),
                );
            });
            ui.add_space(4.0);
        }
        ui.add_space(4.0);
        ui.separator();
        let busy = self.is_busy();
        let tip = if busy {
            "Attendez la fin du traitement en cours."
        } else {
            "Oublie le dossier, vos décisions et la clé ouverte."
        };
        let close = menu_row(ui, "Fermer le dossier", false, Some(Icon::X), !busy);
        if close.on_hover_text(tip).clicked() {
            fx.push(Effect::AskCloseDossier);
        }
    }

    /// Étapes de l'indicateur de l'en-tête.
    fn step_items(&self) -> Vec<StepItem<'static>> {
        let f = self.facts();
        Step::ALL
            .iter()
            .map(|s| {
                let status = self.workspace.status(*s);
                let blocked = if status == StepStatus::Current {
                    None
                } else {
                    workspace::blocker(*s, self.workspace.goal, &f)
                };
                StepItem {
                    label: s.label(),
                    // Une étape sautée (clé ouverte sans document) n'est pas « faite ».
                    done: status == StepStatus::Done && blocked.is_none(),
                    current: status == StepStatus::Current,
                    blocked,
                }
            })
            .collect()
    }

    /// Barre d'action du dossier : un seul message, retour, action principale.
    fn action_bar(&mut self, ui: &mut Ui, fx: &mut Vec<Effect>) {
        let p = palette();
        let message = self.status_message();
        let blocker = self.primary_blocker();
        let label = self.primary_label();
        let label = label.as_str();
        let next_tip = shortcuts::with_shortcut(label, shortcuts::NEXT);
        let busy = self.is_busy();
        // Au Bilan, tant que des corrections restent à appliquer : « Tout
        // corriger » est l'action principale, « Continuer sans corriger » passe
        // en secondaire.
        let primary = workspace::primary(self.workspace.step, self.workspace.goal, &self.facts());
        let skip_fixes = self.workspace.step == Step::Bilan && primary == Primary::FixAll;
        // Ce que laisse « Continuer sans corriger », en infobulle.
        let skip_tip = self
            .anonymize
            .bilan
            .latest
            .as_ref()
            .and_then(|a| bilan::skip_consequence(&a.assessment));
        // À Vérifier, tant que des valeurs restent à décider : « Vérifier les 4
        // restantes » est l'action principale, le Bilan passe en secondaire.
        let skip_review = primary == Primary::ReviewRemaining;
        let short = self.status_message_short();
        let back_label = if self.workspace.step == Step::Verify {
            "Accueil"
        } else {
            "Retour"
        };
        Panel::bottom("barre-action")
            .exact_size(ACTION_BAR_H)
            .resizable(false)
            .frame(
                Frame::new()
                    .fill(p.surface)
                    .inner_margin(Margin::symmetric(24, 0))
                    .stroke(Stroke::new(1.0, p.border)),
            )
            .show(ui, |ui| {
                // La place des boutons est mesurée, non devinée : le message prend le
                // reste, en forme courte si la longue n'y tient pas (« 3 personnes
                // reconnaissables. »), tronquée en dernier recours.
                let (gap, icon_gap) = (p.space(3), p.space(2));
                let mut buttons_w = PillButton::ghost(back_label).natural_width(ui)
                    + PillButton::primary(label).natural_width(ui)
                    + gap;
                if skip_fixes {
                    buttons_w +=
                        PillButton::secondary("Continuer sans corriger").natural_width(ui) + gap;
                }
                if skip_review {
                    buttons_w +=
                        PillButton::secondary(workspace::BILAN_ANYWAY).natural_width(ui) + gap;
                }
                let room = (ui.available_width() - buttons_w - ACTION_ICON_W - 2.0 * icon_gap)
                    .max(ACTION_MESSAGE_MIN_W);
                let message_w = |text: &str| {
                    ui.painter()
                        .layout_no_wrap(text.to_owned(), font(Weight::Medium, p.text_sm), p.text)
                        .size()
                        .x
                };
                let shown = match short {
                    Some(s) if message_w(&message) > room && message_w(&s) <= room => s,
                    _ => message.clone(),
                };
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = icon_gap;
                    Icon::Info.show(ui, p.accent, ACTION_ICON_W);
                    screens::truncated_text(
                        ui,
                        room,
                        CONTROL_SM,
                        RichText::new(&shown)
                            .font(font(Weight::Medium, p.text_sm))
                            .color(p.text),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = p.space(3);
                        let go = screens::guarded_button_tip(
                            ui,
                            PillButton::primary(label),
                            blocker,
                            &next_tip,
                        );
                        if go.clicked() {
                            fx.push(Effect::Next);
                        }
                        if skip_fixes {
                            let blocker =
                                workspace::blocker(Step::Send, self.workspace.goal, &self.facts());
                            let skip = screens::guarded_button(
                                ui,
                                PillButton::secondary("Continuer sans corriger"),
                                blocker,
                            );
                            let skip = match (&skip_tip, blocker) {
                                (Some(tip), None) => skip.on_hover_text(tip),
                                _ => skip,
                            };
                            if skip.clicked() {
                                fx.push(Effect::Go(Step::Send));
                            }
                        }
                        if skip_review {
                            let blocker =
                                workspace::blocker(Step::Bilan, self.workspace.goal, &self.facts());
                            let anyway = screens::guarded_button(
                                ui,
                                PillButton::secondary(workspace::BILAN_ANYWAY),
                                blocker,
                            );
                            if anyway.clicked() {
                                fx.push(Effect::Go(Step::Bilan));
                            }
                        }
                        if ui
                            .add(PillButton::ghost(back_label).enabled(!busy))
                            .on_hover_text(shortcuts::with_shortcut(
                                "Étape précédente",
                                shortcuts::BACK,
                            ))
                            .clicked()
                        {
                            fx.push(Effect::Back);
                        }
                    });
                });
            });
    }

    fn footer(&mut self, ui: &mut Ui, effects: &mut Vec<Effect>) {
        let p = palette();
        Panel::bottom("pied")
            .exact_size(FOOTER_H)
            .resizable(false)
            .frame(
                Frame::new()
                    .fill(p.surface)
                    .inner_margin(Margin::symmetric(24, 0))
                    .stroke(Stroke::new(1.0, p.border)),
            )
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.set_min_height(CONTROL_SM);
                    ui.spacing_mut().item_spacing.x = p.space(2);
                    Icon::ShieldCheck.show(ui, p.accent, 16.0);
                    let small = |t: &str| {
                        RichText::new(t)
                            .font(font(Weight::Regular, p.text_xs))
                            .color(p.text_secondary)
                    };
                    ui.label(small("Tout reste sur votre ordinateur, aucune connexion"));
                    ui.label(small("·"));
                    let ia = self
                        .ia
                        .map(IaStatus::label)
                        .unwrap_or("Chargement du moteur…");
                    let r = ui.label(small(ia));
                    if let Some(s) = self.ia {
                        r.on_hover_text(s.detail());
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(
                                PillButton::ghost("Raccourcis")
                                    .icon(Icon::Keyboard)
                                    .small()
                                    .accessible_label("Raccourcis clavier"),
                            )
                            .on_hover_text(shortcuts::with_shortcut(
                                "Liste des raccourcis clavier",
                                shortcuts::HELP,
                            ))
                            .clicked()
                        {
                            effects.push(Effect::ShowShortcuts);
                        }
                    });
                });
            });
    }

    /// Voile sur toute la fenêtre quand des fichiers la survolent.
    fn drop_overlay(&self, ui: &Ui) {
        let (paths, count) = ui.input(|i| {
            (
                i.raw
                    .hovered_files
                    .iter()
                    .filter_map(|f| f.path.clone())
                    .collect::<Vec<_>>(),
                i.raw.hovered_files.len(),
            )
        });
        if count == 0 {
            return;
        }
        let p = palette();
        let hint = drop_hint(
            self.workspace.screen,
            self.workspace.step,
            self.is_busy(),
            &paths,
            count,
        );
        let screen = ui.ctx().content_rect();
        egui::Area::new(egui::Id::unique("voile-depot"))
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min)
            .interactable(false)
            .show(ui.ctx(), |ui| {
                let (rect, _) = ui.allocate_exact_size(screen.size(), egui::Sense::hover());
                let painter = ui.painter();
                painter.rect_filled(rect, 0.0, with_alpha(p.page, 0.95));
                painter.rect_stroke(
                    rect.shrink(16.0),
                    radius(p.radius_xl),
                    Stroke::new(2.0, p.accent),
                    StrokeKind::Inside,
                );
                let c = rect.center();
                painter.circle_filled(c - vec2(0.0, 40.0), 32.0, p.primary_subtle);
                Icon::Upload.paint(
                    ui,
                    egui::Rect::from_center_size(c - vec2(0.0, 40.0), vec2(32.0, 32.0)),
                    p.accent,
                );
                ui.put(
                    egui::Rect::from_center_size(
                        c + vec2(0.0, 24.0),
                        vec2(rect.width() - 96.0, 40.0),
                    ),
                    egui::Label::new(
                        RichText::new(&hint)
                            .font(font(Weight::Semibold, p.text_lg))
                            .color(p.heading),
                    ),
                );
            });
    }

    /// Panneau « Raccourcis clavier ».
    fn shortcuts_panel(&mut self, ui: &Ui, fx: &mut Vec<Effect>) {
        let p = palette();
        let modal = egui::Modal::new(egui::Id::unique("raccourcis"))
            .backdrop_color(with_alpha(egui::Color32::BLACK, 0.4))
            .frame(
                Frame::new()
                    .fill(p.surface)
                    .stroke(Stroke::new(1.0, p.border))
                    .corner_radius(radius(p.radius_xl))
                    .shadow(p.shadow_xl)
                    .inner_margin(Margin::same(24)),
            )
            .show(ui.ctx(), |ui| {
                ui.set_width(560.0);
                ui.spacing_mut().item_spacing.y = p.space(3);
                // « Fermer » en haut, à côté du titre : toujours visible ; le lien vers
                // « À propos » (version, édition, licence, limites) à sa gauche.
                let (close, about) = ui
                    .horizontal(|ui| {
                        Icon::Keyboard.show(ui, p.accent, 20.0);
                        ui.label(
                            RichText::new("Raccourcis clavier")
                                .font(font(Weight::Semibold, p.text_md))
                                .color(p.heading),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let close = ui.add(PillButton::secondary("Fermer").small()).clicked();
                            let about = ui
                                .add(PillButton::ghost(ABOUT_TITLE).icon(Icon::Info).small())
                                .clicked();
                            (close, about)
                        })
                        .inner
                    })
                    .inner;
                // Petite fenêtre : la liste défile, le titre et « Fermer » restent.
                let groups = shortcuts::help_groups();
                let list_h = (ui.ctx().content_rect().height() - SHORTCUTS_CHROME_H).max(160.0);
                // Lignes, plus la case « Raccourcis d'une seule touche ».
                let content_h = (shortcuts::help_line_count() + 1) as f32 * SHORTCUT_ROW_H;
                ScrollArea::vertical()
                    .id_salt("defilement-raccourcis")
                    .max_height(list_h)
                    .min_scrolled_height(list_h.min(content_h))
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = p.space(2);
                        for (i, group) in groups.into_iter().enumerate() {
                            if i > 0 {
                                ui.add_space(p.space(2));
                            }
                            ui.label(
                                RichText::new(group.title)
                                    .font(font(Weight::Semibold, p.text_base))
                                    .color(p.heading),
                            );
                            // Deux colonnes de largeur fixe : l'action passe à la ligne,
                            // une longue phrase n'élargit pas la fenêtre.
                            for (keys, action) in group.rows {
                                ui.horizontal_top(|ui| {
                                    ui.spacing_mut().item_spacing.x = p.space(4);
                                    ui.allocate_ui_with_layout(
                                        vec2(SHORTCUT_KEYS_W, 0.0),
                                        egui::Layout::left_to_right(egui::Align::Min),
                                        |ui| {
                                            ui.set_min_width(SHORTCUT_KEYS_W);
                                            super::widgets::keycap(ui, &keys)
                                        },
                                    );
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(action)
                                                .font(font(Weight::Regular, p.text_sm))
                                                .color(p.text),
                                        )
                                        .wrap(),
                                    );
                                });
                            }
                            // Les touches d'une lettre se désactivent ici (WCAG 2.1.4).
                            if group.title == shortcuts::GROUP_VERIFY {
                                let mut on = self.prefs.single_key_shortcuts;
                                if super::widgets::checkbox::toggle(
                                    ui,
                                    &mut on,
                                    shortcuts::SINGLE_KEY_LABEL,
                                )
                                .on_hover_text(shortcuts::SINGLE_KEY_HINT)
                                .changed()
                                {
                                    self.prefs.single_key_shortcuts = on;
                                }
                            }
                        }
                    });
                (close, about)
            });
        let (close, about) = modal.inner;
        if about {
            fx.push(Effect::OpenAbout);
        }
        if close || modal.should_close() {
            self.show_shortcuts = false;
        }
    }

    /// Confirmation « Fermer le dossier ? » : fenêtre modale, Échap annule.
    fn close_confirmation(&mut self, ui: &Ui, fx: &mut Vec<Effect>) {
        let p = palette();
        let modal = egui::Modal::new(egui::Id::unique("fermer-le-dossier"))
            .backdrop_color(with_alpha(egui::Color32::BLACK, 0.4))
            .frame(
                Frame::new()
                    .fill(p.surface)
                    .stroke(Stroke::new(1.0, p.border))
                    .corner_radius(radius(p.radius_xl))
                    .shadow(p.shadow_xl)
                    .inner_margin(Margin::same(24)),
            )
            .show(ui.ctx(), |ui| {
                ui.set_width(CLOSE_CONFIRM_W);
                ui.spacing_mut().item_spacing.y = p.space(3);
                ui.label(
                    RichText::new("Fermer le dossier ?")
                        .font(font(Weight::Semibold, p.text_md))
                        .color(p.heading),
                );
                ui.label(
                    RichText::new(CLOSE_CONFIRM_TEXT)
                        .font(font(Weight::Regular, p.text_sm))
                        .color(p.text),
                );
                let mut choice = None;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = p.space(3);
                    // Action destructive en rouge ; « Annuler » a le focus :
                    // Entrée ne ferme rien.
                    if ui
                        .add(
                            PillButton::danger("Fermer le dossier")
                                .icon(Icon::X)
                                .small()
                                .accessible_label("Confirmer la fermeture du dossier"),
                        )
                        .clicked()
                    {
                        choice = Some(true);
                    }
                    let cancel = ui.add(
                        PillButton::secondary("Annuler")
                            .small()
                            .accessible_label("Annuler la fermeture du dossier"),
                    );
                    focus_once(ui, &cancel, CLOSE_FOCUS);
                    if cancel.clicked() {
                        choice = Some(false);
                    }
                });
                choice
            });
        match modal.inner {
            Some(true) => fx.push(Effect::CloseDossier),
            Some(false) => self.close_confirm = false,
            None if modal.should_close() => self.close_confirm = false,
            None => {}
        }
    }

    /// Confirmation du changement d'objectif après l'enregistrement des
    /// fichiers : « Annuler » a le focus, Échap annule.
    fn goal_confirmation(&mut self, ui: &Ui) {
        let Some(goal) = self.goal_confirm else {
            return;
        };
        let p = palette();
        let modal = egui::Modal::new(egui::Id::unique("changer-d-objectif"))
            .backdrop_color(with_alpha(egui::Color32::BLACK, 0.4))
            .frame(
                Frame::new()
                    .fill(p.surface)
                    .stroke(Stroke::new(1.0, p.border))
                    .corner_radius(radius(p.radius_xl))
                    .shadow(p.shadow_xl)
                    .inner_margin(Margin::same(24)),
            )
            .show(ui.ctx(), |ui| {
                ui.set_width(GOAL_CONFIRM_W);
                ui.spacing_mut().item_spacing.y = p.space(3);
                ui.label(
                    RichText::new(format!("Passer à « {} » ?", goal.label()))
                        .font(font(Weight::Semibold, p.text_md))
                        .color(p.heading),
                );
                ui.add(
                    egui::Label::new(
                        RichText::new(GOAL_CONFIRM_TEXT)
                            .font(font(Weight::Regular, p.text_sm))
                            .color(p.text),
                    )
                    .wrap(),
                );
                let mut choice = None;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = p.space(3);
                    if ui
                        .add(
                            PillButton::primary("Changer")
                                .small()
                                .accessible_label("Confirmer le changement d'objectif"),
                        )
                        .clicked()
                    {
                        choice = Some(true);
                    }
                    let cancel = ui.add(
                        PillButton::secondary("Annuler")
                            .small()
                            .accessible_label("Garder l'objectif actuel"),
                    );
                    focus_once(ui, &cancel, GOAL_FOCUS);
                    if cancel.clicked() {
                        choice = Some(false);
                    }
                });
                choice
            });
        match modal.inner {
            Some(true) => self.set_goal(goal),
            Some(false) => self.goal_confirm = None,
            None if modal.should_close() => self.goal_confirm = None,
            None => {}
        }
    }

    /// Fenêtre « Texte exact qui sera copié » : lecture seule, « Copier » et
    /// « Fermer ». Rien n'est écrit sur le disque.
    fn copy_preview_dialog(&mut self, ui: &Ui, fx: &mut Vec<Effect>) {
        let Some(text) = self.copy_preview.as_deref() else {
            return;
        };
        let ai = self
            .anonymize
            .report
            .as_ref()
            .and_then(|r| r.ai_text.as_ref());
        let subtitle = copy_preview_subtitle(ai);
        let p = palette();
        let modal = egui::Modal::new(egui::Id::unique("texte-copie"))
            .backdrop_color(with_alpha(egui::Color32::BLACK, 0.4))
            .frame(
                Frame::new()
                    .fill(p.surface)
                    .stroke(Stroke::new(1.0, p.border))
                    .corner_radius(radius(p.radius_xl))
                    .shadow(p.shadow_xl)
                    .inner_margin(Margin::same(24)),
            )
            .show(ui.ctx(), |ui| {
                let w = COPY_PREVIEW_W.min(ui.ctx().content_rect().width() - 96.0);
                ui.set_width(w);
                ui.spacing_mut().item_spacing.y = p.space(3);
                let close = ui
                    .horizontal(|ui| {
                        Icon::Clipboard.show(ui, p.accent, 20.0);
                        ui.label(
                            RichText::new(COPY_PREVIEW_TITLE)
                                .font(font(Weight::Semibold, p.text_md))
                                .color(p.heading),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.add(PillButton::ghost("Fermer").small()).clicked()
                        })
                        .inner
                    })
                    .inner;
                ui.label(
                    RichText::new(&subtitle)
                        .font(font(Weight::Regular, p.text_xs))
                        .color(p.text_secondary),
                );
                let h = COPY_PREVIEW_MAX_H.min(ui.ctx().content_rect().height() - 260.0);
                Frame::new()
                    .fill(p.sunken)
                    .stroke(Stroke::new(1.0, p.border))
                    .corner_radius(radius(p.radius_md))
                    .inner_margin(Margin::same(12))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ScrollArea::vertical()
                            .id_salt("texte-copie-defilement")
                            .max_height(h.max(120.0))
                            .show(ui, |ui| {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(text)
                                            .font(super::widgets::field::mono_font())
                                            .color(p.text),
                                    )
                                    .wrap()
                                    .selectable(true),
                                );
                            });
                    });
                let copy = ui
                    .add(PillButton::primary("Copier").icon(Icon::Copy).small())
                    .on_hover_text("Copier ce texte, comme « Copier le texte pour l'IA »")
                    .clicked();
                (close, copy)
            });
        let (close, copy) = modal.inner;
        if copy {
            fx.push(Effect::CopyTextForAi);
            self.copy_preview = None;
        } else if close || modal.should_close() {
            self.copy_preview = None;
        }
    }

    /// Fenêtre « Ce texte contient des balises » : un texte collé sans clé
    /// ouverte ressemble à la réponse d'une IA. Restaurer avec une clé, ou
    /// l'ajouter comme document ; Échap ne fait ni l'un ni l'autre.
    fn tagged_paste_dialog(&mut self, ui: &Ui) {
        let Some(tag) = self.tagged_paste.as_ref().map(|t| t.tag.clone()) else {
            return;
        };
        let p = palette();
        let modal = egui::Modal::new(egui::Id::unique("texte-a-balises"))
            .backdrop_color(with_alpha(egui::Color32::BLACK, 0.4))
            .frame(
                Frame::new()
                    .fill(p.surface)
                    .stroke(Stroke::new(1.0, p.border))
                    .corner_radius(radius(p.radius_xl))
                    .shadow(p.shadow_xl)
                    .inner_margin(Margin::same(24)),
            )
            .show(ui.ctx(), |ui| {
                ui.set_width(TAGGED_PASTE_W);
                ui.spacing_mut().item_spacing.y = p.space(4);
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = p.space(3);
                    Icon::KeyRound.show(ui, p.accent, 20.0);
                    ui.add(
                        egui::Label::new(
                            RichText::new(tagged_paste_question(&tag))
                                .font(font(Weight::Medium, p.text_base))
                                .color(p.heading),
                        )
                        .wrap(),
                    );
                });
                let mut choice = None;
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(p.space(3), p.space(2));
                    if ui
                        .add(
                            PillButton::primary(TAGGED_PASTE_RESTORE)
                                .icon(Icon::KeyRound)
                                .small(),
                        )
                        .clicked()
                    {
                        choice = Some(true);
                    }
                    if ui
                        .add(PillButton::secondary(TAGGED_PASTE_DOCUMENT).small())
                        .clicked()
                    {
                        choice = Some(false);
                    }
                });
                choice
            });
        match modal.inner {
            Some(true) => self.restore_tagged_paste(),
            Some(false) => self.add_tagged_paste(),
            None if modal.should_close() => self.tagged_paste = None,
            None => {}
        }
    }

    /// Palette de commandes ; renvoie l'effet de l'action choisie.
    fn command_palette(&mut self, ui: &Ui, fx: &mut Vec<Effect>) {
        let list = self.palette_entries();
        match screens::palette::show(ui, &mut self.palette, &list) {
            PaletteOutcome::None => {}
            PaletteOutcome::Close => self.palette.close(),
            PaletteOutcome::Blocked(why) => self.toast(ToastKind::Warning, why),
            PaletteOutcome::Run(action) => {
                self.palette.close();
                self.run_palette_action(action, fx);
            }
        }
    }

    fn run_palette_action(&mut self, action: pal::Action, fx: &mut Vec<Effect>) {
        use pal::Action as A;
        match action {
            A::GoTo(s) => fx.push(Effect::Go(s)),
            A::Next => match self.workspace.step.next() {
                Some(step) => fx.push(Effect::Go(step)),
                None => fx.push(Effect::Next),
            },
            A::Home => fx.push(Effect::Home),
            A::AddFiles => fx.push(Effect::PickDocuments),
            A::PasteText => fx.push(Effect::PasteDocument),
            A::OpenKey => fx.push(Effect::PickKey),
            A::Examples => fx.push(Effect::TryExamples),
            A::SetGoal(g) => fx.push(Effect::SetGoal(g)),
            A::SetRecipient(r) => fx.push(Effect::SetRecipient(r)),
            A::Theme(t) => self.prefs.theme = t,
            A::Undo => fx.push(Effect::Undo),
            A::Redo => fx.push(Effect::Redo),
            A::PasteResponse => fx.push(Effect::PasteAndRestore),
            A::CopyInstruction => fx.push(Effect::Copy {
                text: anon_engine::ai_instruction().to_owned(),
                toast: pal::INSTRUCTION_COPIED,
                sensitive: false,
            }),
            A::Find => fx.push(Effect::Find),
            A::Shortcuts => fx.push(Effect::ShowShortcuts),
            A::Library => fx.push(Effect::OpenLibrary),
            A::About => fx.push(Effect::OpenAbout),
            A::Notes => fx.push(Effect::OpenNotes),
            A::Keys => fx.push(Effect::OpenKeys),
            A::CloseDossier => fx.push(Effect::AskCloseDossier),
            A::FixAll => {
                fx.push(Effect::Go(Step::Bilan));
                fx.push(Effect::FixAll);
            }
            A::Clipboard(a) => self.express_run(a),
            A::GlobalHotkeys(on) => self.set_global_hotkeys(on),
            A::Zoom(steps) => self.zoom_by(steps),
            A::ZoomReset => self.prefs.zoom = prefs::ZOOM_DEFAULT,
        }
    }

    /// Agrandit (`steps` positif) ou réduit toute l'interface, entre 80 % et
    /// 200 % ; l'échelle est appliquée à l'image suivante et retenue.
    fn zoom_by(&mut self, steps: i32) {
        self.prefs.zoom = prefs::zoom_step(self.prefs.zoom_factor(), steps);
    }

    /// Applique l'échelle choisie au contexte (effective à l'image suivante).
    /// Le zoom intégré d'egui est coupé : il ignore les bornes et les préférences.
    fn apply_zoom(&mut self, ctx: &egui::Context) {
        if ctx.options(|o| o.zoom_with_keyboard) {
            ctx.options_mut(|o| o.zoom_with_keyboard = false);
        }
        let zoom = self.prefs.zoom_factor();
        if (ctx.zoom_factor() - zoom).abs() > f32::EPSILON {
            ctx.set_zoom_factor(zoom);
        }
    }

    /// Contenu de l'écran courant.
    fn content(&mut self, ui: &mut Ui, view_h: f32, fx: &mut Vec<Effect>) {
        let p = palette();
        let shared = Arc::clone(&self.runner.shared);
        if self.workspace.screen == Screen::Home {
            let f = self.facts();
            let info = screens::home::HomeInfo {
                goal: self.workspace.goal,
                documents: f.documents,
                resumable: f.documents > 0 || f.key,
                busy: f.busy,
                expired_keys: self.prefs.keys_expired,
            };
            screens::home::show(ui, &mut self.anonymize, info, view_h, fx);
            return;
        }
        let max = match self.workspace.step {
            Step::Verify | Step::Response => CONTENT_WIDE,
            Step::Bilan | Step::Send => CONTENT_NARROW,
        };
        let side = p.space(6);
        let avail = ui.available_width();
        let width = (avail - 2.0 * side).min(max);
        let left = ((avail - width) / 2.0).max(side);
        ui.horizontal(|ui| {
            ui.add_space(left);
            ui.vertical(|ui| {
                ui.set_width(width);
                ui.spacing_mut().item_spacing.y = p.space(4);
                match self.workspace.step {
                    Step::Verify => screens::verify::show(
                        ui,
                        &mut self.anonymize,
                        &self.session,
                        &shared,
                        view_h,
                        fx,
                    ),
                    Step::Bilan => {
                        let settings = self.assess_settings();
                        screens::bilan::show(
                            ui,
                            &mut self.anonymize,
                            &self.workspace,
                            &settings,
                            &shared,
                            fx,
                        );
                    }
                    Step::Send => {
                        let outputs = if self.anonymize.report.is_none() {
                            self.planned_outputs()
                        } else {
                            Vec::new()
                        };
                        let ctx = screens::send::SendContext {
                            goal: self.workspace.goal,
                            settings: self.assess_settings(),
                            keychain: self.keychain.as_ref().err().cloned(),
                            reused: !self.session.entities.is_empty(),
                            today: self.today(),
                            outputs,
                            key_dir_fixed: self.org.keys_dir.is_some(),
                            register_place: self.register_place(),
                        };
                        screens::send::show(ui, &mut self.anonymize, &ctx, &shared, fx)
                    }
                    Step::Response => {
                        let ctx = screens::response::ResponseContext {
                            today: self.today(),
                            keychain: self.keychain.is_ok(),
                        };
                        screens::response::show(
                            ui,
                            &mut self.deanonymize,
                            &ctx,
                            &shared,
                            view_h,
                            fx,
                        )
                    }
                }
            });
        });
    }

    /// Construit toute l'interface dans `ui`.
    pub fn show(&mut self, ui: &mut Ui) {
        self.now = ui.input(|i| i.time);
        self.apply_theme(ui.ctx());
        self.apply_zoom(ui.ctx());
        theme::sync(ui);
        let p = palette();
        self.poll();
        // Évaluation à refaire (décision, correction, destinataire) : demandée
        // avant le rendu ; en test, le résultat arrive aussitôt.
        self.reconcile_assessment();
        self.poll();
        self.receive_paste(ui.ctx());
        self.take_dropped_files(ui);
        self.take_unrequested_paste(ui.ctx());
        if let Some(id) = self.pending_focus.take() {
            ui.ctx().memory_mut(|m| m.request_focus(id));
        }
        let mut effects = Vec::new();
        // Vérification du presse-papiers intégrée à cette fenêtre (système sans
        // fenêtres multiples, tests) : le clavier est à elle.
        let commands = if self.express.review.is_some() && ui.ctx().embed_viewports() {
            Vec::new()
        } else {
            shortcuts::read(ui.ctx())
        };
        self.run_commands(commands, &mut effects);
        if self.runner.is_busy() || self.live.is_busy() {
            // L'avancement est lu dans l'état partagé : on redessine régulièrement.
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(100));
        }
        self.header(ui, &mut effects);
        self.footer(ui, &mut effects);
        let folder = self.workspace.screen == Screen::Folder;
        if folder {
            self.action_bar(ui, &mut effects);
        }
        // Vérifier : la barre des vues (« Document | Tableau ») en haut, la
        // même dans les deux vues. Dans le document : trois colonnes sur toute
        // la fenêtre, chacune avec son propre défilement.
        let verify_views = folder
            && self.workspace.step == Step::Verify
            && screens::verify::has_views(&self.anonymize);
        CentralPanel::default()
            .frame(Frame::new().fill(p.page))
            .show(ui, |ui| {
                if verify_views {
                    screens::verify::view_bar(ui, &mut self.anonymize);
                }
                let in_document = verify_views && screens::review::active(&self.anonymize);
                if in_document {
                    self.anonymize.review.single_keys = self.prefs.single_key_shortcuts;
                    screens::review::show(ui, &mut self.anonymize, &self.session);
                    return;
                }
                // Vérifier dans une fenêtre basse : la place va aux valeurs.
                let pad_y = if verify_views && screens::low_window(ui.ctx()) {
                    CONTENT_PAD_LOW_Y
                } else {
                    CONTENT_PAD_Y
                };
                let view_h = ui.available_height() - 2.0 * pad_y;
                ScrollArea::vertical()
                    .id_salt(("contenu", folder, self.workspace.step.index()))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.add_space(pad_y);
                        self.content(ui, view_h, &mut effects);
                        ui.add_space(pad_y);
                    });
            });
        if self.palette.open {
            self.command_palette(ui, &mut effects);
        }
        if self.show_shortcuts {
            self.shortcuts_panel(ui, &mut effects);
        }
        if self.close_confirm {
            self.close_confirmation(ui, &mut effects);
        } else {
            forget_focus_once(ui.ctx(), CLOSE_FOCUS);
        }
        if self.tagged_paste.is_some() {
            self.tagged_paste_dialog(ui);
        }
        if self.goal_confirm.is_some() {
            self.goal_confirmation(ui);
        } else {
            forget_focus_once(ui.ctx(), GOAL_FOCUS);
        }
        if self.copy_preview.is_some() {
            self.copy_preview_dialog(ui, &mut effects);
        }
        if self.library.open {
            self.library_panel(ui, &mut effects);
        }
        if self.library.asking {
            self.library_ask_dialog(ui);
        }
        if self.about_open {
            self.about_window(ui, &mut effects);
        }
        if self.notes_open {
            self.notes_window(ui);
        }
        if self.keys.open {
            self.keys_panel(ui);
        }
        // Vérifier dans le document : bascule par clic (notification avec
        // « Annuler »), choix de l'aperçu (retenu dans les préférences).
        if let Some(text) = self.anonymize.review.notice.take() {
            self.toast_undo(text);
        }
        if let Some(on) = self.anonymize.review.preview_chosen.take() {
            self.prefs.ai_preview = on;
        }
        if let Some(mode) = self.anonymize.review.mode_chosen.take() {
            self.prefs.document_view = mode == VerifyMode::Document;
        }
        self.apply(ui, effects);
        // Traitements synchrones (tests) : résultat visible dès cette image.
        self.poll();
        self.reconcile_assessment();
        self.poll();
        // Listes de termes modifiées : bibliothèque réécrite ou proposée.
        self.library_sync(ui.ctx());
        if self.pending_focus.is_some() {
            ui.ctx().request_repaint();
        }
        let bottom = if folder {
            FOOTER_H + ACTION_BAR_H
        } else {
            FOOTER_H
        };
        // Une autre décision a suivi celle qu'annonce « Annuler » : le bouton
        // ne la défairait plus, il part.
        if self
            .undo_toast_rev
            .is_some_and(|r| r != self.anonymize.revision)
        {
            self.toasts.drop_actions();
            self.undo_toast_rev = None;
        }
        if toast::show(ui, &mut self.toasts, self.now, bottom) == Some(ToastAction::Undo) {
            self.apply_one(ui, Effect::Undo);
        }
        self.drop_overlay(ui);
        self.express_windows(ui.ctx());
        self.track_prefs(ui.ctx());
    }
}

/// Question de la fenêtre d'un texte collé à balises, avec la première
/// balise reconnue.
pub fn tagged_paste_question(tag: &str) -> String {
    format!("Ce texte contient des balises comme {tag}. Voulez-vous le restaurer avec une clé ?")
}

/// Donne le focus à `button` une seule fois, à l'ouverture de la
/// confirmation `which` (le bouton qui annule : Entrée ne détruit rien).
pub(crate) fn focus_once(ui: &Ui, button: &egui::Response, which: &str) {
    let id = egui::Id::unique((CANCEL_FOCUSED, which));
    let done = ui.ctx().data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    if !done {
        button.request_focus();
        ui.ctx().data_mut(|d| d.insert_temp(id, true));
    }
}

/// Confirmation `which` refermée : la prochaine donnera de nouveau le focus.
pub(crate) fn forget_focus_once(ctx: &egui::Context, which: &str) {
    ctx.data_mut(|d| d.remove::<bool>(egui::Id::unique((CANCEL_FOCUSED, which))));
}

/// Confirmations dont le bouton qui annule reçoit le focus à l'ouverture.
pub(crate) const CLOSE_FOCUS: &str = "fermer-le-dossier";
pub(crate) const DESTROY_FOCUS: &str = "detruire-la-cle";
pub(crate) const GOAL_FOCUS: &str = "changer-d-objectif";

/// Notification après l'écriture des fichiers.
fn written_message(report: &service::BatchReport) -> (ToastKind, String) {
    if report.fatal.is_some() {
        return (
            ToastKind::Error,
            "Aucun fichier écrit : la raison est indiquée à l'écran.".to_owned(),
        );
    }
    let delivered = report.delivered();
    let total = report.files.len();
    if delivered == total {
        (
            ToastKind::Success,
            format!(
                "{} : vérification finale réussie.",
                count_label(delivered, "fichier prêt", "fichiers prêts")
            ),
        )
    } else {
        (
            ToastKind::Warning,
            format!(
                "{} sur {total} : voyez le détail à l'écran.",
                count_label(delivered, "fichier prêt", "fichiers prêts")
            ),
        )
    }
}

/// Emplacement des exemples, sans chemin de la machine : « Documents ›
/// Anonymiseur › Exemples », ou le nom du dossier choisi.
fn examples_place(dir: &std::path::Path) -> String {
    let parts: Vec<String> = dir
        .components()
        .rev()
        .take(service::EXAMPLES_SUBDIR.len())
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    let fixed = parts
        .iter()
        .rev()
        .map(String::as_str)
        .eq(service::EXAMPLES_SUBDIR.iter().copied());
    if fixed {
        "Documents › Anonymiseur › Exemples".to_owned()
    } else {
        format!("le dossier « {} »", service::file_name(dir))
    }
}

impl eframe::App for AnonApp {
    /// Avant chaque image, et même fenêtre réduite ou cachée : raccourcis
    /// globaux et presse-papiers express.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.express_tick(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.show(ui);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.save_prefs();
    }
}
