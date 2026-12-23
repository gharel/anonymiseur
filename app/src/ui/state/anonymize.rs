//! Documents du dossier de travail et décisions de vérification : fichiers et
//! textes collés, analyse (toujours en profil Renforcé), valeurs cochées et
//! leur historique d'annulation, protection par la clé de restauration, bilan
//! d'écriture. Aucune dépendance à egui : les transitions se testent seules.
//! Les traitements longs sont confiés au fil de travail par `AnonApp` ; l'état
//! reçoit leurs résultats par les méthodes `*_done`.

use super::bilan::{Assessed, BilanState};
use super::columns::ColumnKey;
use super::files::{FileEntry, default_output_dir, is_tool_output};
use super::generalize::{generalize, is_generalizable};
use super::history::{Action, History};
use super::images::{FileMask, ManualMasks};
use super::review::Review;
use crate::ui::service::{
    BatchReport, FolderAssessment, KeyPlan, Protection, Rejected, SendPlan, key_file_name,
    local_now, unsupported_reason,
};
use anon_core::{
    AssessSettings, DetectOptions, EntityKind, Family, Fix, Goal, PixelRect, Profile, Session, Tag,
    Treatment,
};
use anon_engine::{
    Analysis, AnalyzeOptions, Candidate, Engine, FixUndo, InputFile, SELECT_MIN_CONFIDENCE,
};
use anon_vault::{
    DEFAULT_PASSPHRASE_WORDS, PasswordStrength, generate_passphrase, password_strength,
};
use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;

/// Profil de détection : la V2 cherche toujours les indices (dates, âges,
/// fonctions, lieux, montants) en plus des identifiants.
pub const ANALYSIS_PROFILE: Profile = Profile::Renforce;

/// Traitement en cours.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Busy {
    Analyzing,
    OpeningKey,
    Anonymizing,
    /// « Tout corriger » : corrections et réévaluation.
    Fixing,
}

impl Busy {
    pub fn label(self) -> &'static str {
        match self {
            Busy::Analyzing => "Analyse des documents",
            Busy::OpeningKey => "Ouverture de la clé",
            Busy::Anonymizing => "Masquage et vérification finale",
            Busy::Fixing => "Corrections et nouvelle évaluation",
        }
    }
}

/// Bilan d'un ajout de fichiers.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AddReport {
    /// Fichiers ajoutés au dossier.
    pub added: usize,
    /// Fichiers produits par l'outil (hors clés), écartés.
    pub outputs: usize,
    /// Fichiers refusés (format non pris en charge).
    pub refused: usize,
    /// Clé `.anonmap` déposée (la dernière) : à ouvrir à l'étape Réponse.
    pub map: Option<PathBuf>,
}

impl AddReport {
    /// Message pour les fichiers produits par l'outil, s'il y en a.
    pub fn outputs_message(&self) -> Option<String> {
        match self.outputs {
            0 => None,
            1 => Some("1 fichier déjà masqué ignoré : un fichier produit par l'outil n'est pas traité une seconde fois.".to_owned()),
            n => Some(format!("{n} fichiers déjà masqués ignorés : les fichiers produits par l'outil ne sont pas traités une seconde fois.")),
        }
    }
}

/// Forme de comparaison : minuscules, sans accents (recherche et tri).
pub fn fold(s: &str) -> String {
    s.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'à' | 'â' | 'ä' | 'á' | 'ã' => 'a',
            'ç' => 'c',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'î' | 'ï' | 'í' | 'ì' => 'i',
            'ô' | 'ö' | 'ó' | 'ò' | 'õ' => 'o',
            'û' | 'ü' | 'ú' | 'ù' => 'u',
            'ÿ' => 'y',
            other => other,
        })
        .collect()
}

/// Valeurs dont seule la sélection diffère entre deux listes de décisions ;
/// `None` si autre chose a changé (valeur ajoutée, retirée, type, casse…).
fn selection_changes(before: &[Candidate], after: &[Candidate]) -> Option<Vec<usize>> {
    if before.len() != after.len() {
        return None;
    }
    let mut ids = Vec::new();
    for (b, a) in before.iter().zip(after) {
        if b.selected == a.selected {
            if b != a {
                return None;
            }
            continue;
        }
        let mut same = b.clone();
        same.selected = a.selected;
        if same != *a {
            return None;
        }
        ids.push(a.id);
    }
    Some(ids)
}

/// Une ligne est « à confirmer » : valeur ambiguë ou confiance faible. Un
/// poste laissé visible par la règle de l'objectif « Masquer pour l'IA » n'y
/// va pas : l'utilisateur peut le masquer d'un clic dans le document.
pub fn needs_confirmation(c: &Candidate) -> bool {
    !c.left_visible && (c.ambiguous || c.confidence < SELECT_MIN_CONFIDENCE)
}

/// Erreurs de saisie d'un terme manuel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ManualTermError {
    Empty,
    AlreadyListed,
}

impl ManualTermError {
    pub fn message(self) -> &'static str {
        match self {
            ManualTermError::Empty => "Saisissez un terme à masquer.",
            ManualTermError::AlreadyListed => "Ce terme est déjà dans la liste.",
        }
    }
}

/// Image analysée, telle que listée à l'écran de vérification.
#[derive(Clone, PartialEq, Eq)]
pub struct ImageInfo {
    pub file: String,
    pub name: String,
    /// Dimensions lues par l'OCR (0 si inconnues).
    pub width: u32,
    pub height: u32,
    pub low_confidence: bool,
}

impl std::fmt::Debug for ImageInfo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ImageInfo")
            .field("name", &self.name)
            .field("low_confidence", &self.low_confidence)
            .finish_non_exhaustive()
    }
}

/// Texte collé : un document du dossier, gardé en mémoire seulement
/// (jamais écrit en clair sur le disque).
#[derive(Clone, PartialEq, Eq)]
pub struct PastedText {
    /// Nom du document (`texte-colle-1.txt`), aussi nom du fichier produit.
    pub name: String,
    pub text: String,
}

impl std::fmt::Debug for PastedText {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PastedText")
            .field("len", &self.text.len())
            .finish_non_exhaustive()
    }
}

/// Préfixe du nom d'un texte collé.
pub const PASTED_PREFIX: &str = "texte-colle";

/// Texte collé refusé.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasteError {
    Empty,
}

impl PasteError {
    pub fn message(self) -> &'static str {
        match self {
            PasteError::Empty => "Le presse-papiers ne contient pas de texte.",
        }
    }
}

/// Mode de protection choisi à l'étape « Envoyer ».
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ProtectMode {
    #[default]
    NewPassword,
    /// Reprendre une clé existante : mêmes balises, même mot de passe.
    ExistingTable,
    /// Objectif « Anonymiser définitivement » : aucune clé.
    Irreversible,
}

/// Clé existante ouverte (session gardée en mémoire seulement).
#[derive(Clone, PartialEq)]
pub struct ExistingTable {
    pub name: String,
    pub session: Session,
    pub entries: usize,
}

impl std::fmt::Debug for ExistingTable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ExistingTable")
            .field("entries", &self.entries)
            .finish_non_exhaustive()
    }
}

/// Erreurs de mot de passe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasswordIssue {
    TooWeak,
    Mismatch,
}

impl PasswordIssue {
    pub fn message(self) -> &'static str {
        match self {
            PasswordIssue::TooWeak => {
                "Mot de passe trop facile à deviner : évitez les mots de passe courants, les suites de clavier (azerty, 1234), les prénoms et les dates. Préférez une phrase de plusieurs mots, ou la phrase de passe proposée."
            }
            PasswordIssue::Mismatch => "Les deux mots de passe ne correspondent pas.",
        }
    }
}

/// Ce qui bloque l'envoi quand la phrase de passe doit être notée.
pub const NOTE_PASSPHRASE: &str = "Cochez « J'ai noté la phrase de passe » pour continuer.";

/// Niveau minimal accepté pour chiffrer la clé.
pub fn is_acceptable(s: PasswordStrength) -> bool {
    s >= PasswordStrength::Correct
}

/// Protection de la clé de restauration (étape « Envoyer »).
#[derive(Clone, PartialEq)]
pub struct ProtectState {
    pub mode: ProtectMode,
    pub password: String,
    pub confirm: String,
    /// Phrase de passe proposée par l'outil : tant que le mot de passe la
    /// reprend, aucune confirmation n'est demandée (elle s'affiche en clair,
    /// à copier ou noter).
    pub generated: Option<String>,
    /// Comment rouvrir la clé plus tard : `true`, le mot de passe est retenu
    /// dans le trousseau de cet ordinateur (choix par défaut, rien à noter) ;
    /// `false`, l'utilisateur note la phrase de passe.
    pub remember: bool,
    /// « J'ai noté la phrase de passe » : exigé tant que la phrase proposée
    /// n'est pas retenue sur cet ordinateur.
    pub noted: bool,
    /// « Afficher la phrase de passe » : la phrase retenue s'affiche aussi.
    pub reveal_phrase: bool,
    /// Durée de conservation de la clé, en mois (`RETENTION_CHOICES`).
    pub keep_months: u32,
    /// « Modifier » : réglages de la clé dépliés (nouvelle clé ou clé reprise,
    /// conservation, dossier de la clé).
    pub settings_open: bool,
    /// Liste des fichiers produits dépliée (plus de cinq fichiers).
    pub outputs_open: bool,
    /// Objectif « Anonymiser définitivement » : envoi confirmé alors que
    /// l'évaluation ne conclut pas (fichiers `_masque_sans_cle`).
    pub confirmed: bool,
    /// Fichier `.anonmap` choisi pour la reprise, avant ouverture.
    pub existing_path: Option<PathBuf>,
    pub existing: Option<ExistingTable>,
    pub existing_error: Option<String>,
    /// « Nom de ce dossier » (facultatif) : repris dans le nom de la clé, pour
    /// la retrouver dans « Mes clés ».
    pub folder_name: String,
    /// Le dernier envoi a utilisé la phrase proposée par l'outil : les messages
    /// disent « phrase de passe », et « mot de passe » pour un mot choisi.
    pub sent_generated: bool,
    /// Phrase proposée que le trousseau n'a pas pu retenir : l'écran Envoyé la
    /// montre pour qu'elle soit notée. En mémoire seulement, jamais journalisée.
    pub to_write_down: Option<String>,
}

impl Default for ProtectState {
    fn default() -> Self {
        Self {
            mode: ProtectMode::default(),
            password: String::new(),
            confirm: String::new(),
            generated: None,
            remember: true,
            noted: false,
            reveal_phrase: false,
            keep_months: anon_vault::retention::DEFAULT_RETENTION_MONTHS,
            settings_open: false,
            outputs_open: false,
            confirmed: false,
            existing_path: None,
            existing: None,
            existing_error: None,
            folder_name: String::new(),
            sent_generated: false,
            to_write_down: None,
        }
    }
}

/// Nom du secret de la clé à l'écran : « phrase de passe » quand l'outil l'a
/// proposée, « mot de passe » quand l'utilisateur a choisi le sien.
pub fn secret_name(generated: bool) -> &'static str {
    if generated {
        "phrase de passe"
    } else {
        "mot de passe"
    }
}

/// « Phrase de passe non retenue sur cet ordinateur » ou « Mot de passe non
/// retenu sur cet ordinateur ».
pub fn not_remembered(generated: bool) -> &'static str {
    if generated {
        "Phrase de passe non retenue sur cet ordinateur"
    } else {
        "Mot de passe non retenu sur cet ordinateur"
    }
}

impl std::fmt::Debug for ProtectState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProtectState")
            .field("mode", &self.mode)
            .field("generated", &self.generated.is_some())
            .field("remember", &self.remember)
            .field("noted", &self.noted)
            .field("keep_months", &self.keep_months)
            .field("existing", &self.existing)
            .finish_non_exhaustive()
    }
}

impl ProtectState {
    pub fn strength(&self) -> PasswordStrength {
        password_strength(&self.password)
    }

    /// Le mot de passe est la phrase de passe proposée par l'outil.
    pub fn uses_generated(&self) -> bool {
        !self.password.is_empty() && self.generated.as_deref() == Some(self.password.as_str())
    }

    /// Propose une phrase de passe (`anon_vault::generate_passphrase`), qui
    /// devient le mot de passe de la clé.
    pub fn propose_passphrase(&mut self) {
        let phrase = generate_passphrase(DEFAULT_PASSPHRASE_WORDS);
        if phrase.is_empty() {
            // Générateur du système en échec : l'utilisateur choisit le sien.
            self.generated = None;
            return;
        }
        self.password = phrase.clone();
        self.confirm.clear();
        self.to_write_down = None;
        self.generated = Some(phrase);
        // Une nouvelle phrase n'a pas encore été notée.
        self.noted = false;
    }

    /// La phrase proposée doit être notée avant de continuer : elle n'est pas
    /// retenue sur cet ordinateur et l'utilisateur ne l'a pas encore notée.
    fn must_note_passphrase(&self) -> bool {
        self.uses_generated() && !self.remember && !self.noted
    }

    /// « Retenir sur cet ordinateur » (`true`) ou « Noter la phrase de passe »
    /// (`false`). Retenir repose toujours sur une phrase proposée : rien à
    /// noter, donc le mot de passe saisi à la main est remplacé.
    pub fn choose_remember(&mut self, remember: bool) {
        if self.remember == remember {
            return;
        }
        self.remember = remember;
        self.noted = false;
        if remember && self.mode == ProtectMode::NewPassword && !self.uses_generated() {
            self.propose_passphrase();
        }
    }

    /// L'utilisateur choisit son propre mot de passe (à saisir et confirmer).
    pub fn choose_own(&mut self) {
        self.generated = None;
        self.password.clear();
        self.confirm.clear();
    }

    pub fn password_issue(&self) -> Option<PasswordIssue> {
        if self.mode != ProtectMode::NewPassword
            || self.password.is_empty()
            || self.uses_generated()
        {
            return None;
        }
        (!is_acceptable(self.strength())).then_some(PasswordIssue::TooWeak)
    }

    pub fn confirm_issue(&self) -> Option<PasswordIssue> {
        if self.mode != ProtectMode::NewPassword || self.confirm.is_empty() || self.uses_generated()
        {
            return None;
        }
        (self.confirm != self.password).then_some(PasswordIssue::Mismatch)
    }

    /// Ce qui manque pour continuer, en une phrase.
    pub fn blocker(&self) -> Option<&'static str> {
        match self.mode {
            ProtectMode::NewPassword if self.must_note_passphrase() => Some(NOTE_PASSPHRASE),
            ProtectMode::NewPassword if self.uses_generated() => None,
            ProtectMode::NewPassword => {
                if self.password.is_empty() {
                    Some("Choisissez un mot de passe pour la clé de restauration.")
                } else if !is_acceptable(self.strength()) {
                    Some("Le mot de passe est trop faible.")
                } else if self.confirm.is_empty() {
                    Some("Confirmez le mot de passe.")
                } else if self.confirm != self.password {
                    Some("Les deux mots de passe diffèrent.")
                } else {
                    None
                }
            }
            ProtectMode::ExistingTable => {
                if self.existing_path.is_none() {
                    Some("Choisissez la clé à reprendre.")
                } else if self.existing.is_none() {
                    Some("Ouvrez d'abord la clé à reprendre.")
                } else {
                    None
                }
            }
            ProtectMode::Irreversible => None,
        }
    }

    pub fn can_proceed(&self) -> bool {
        match self.mode {
            ProtectMode::NewPassword if self.uses_generated() => !self.must_note_passphrase(),
            ProtectMode::NewPassword => {
                is_acceptable(self.strength()) && self.password == self.confirm
            }
            ProtectMode::ExistingTable => self.existing.is_some() && !self.password.is_empty(),
            ProtectMode::Irreversible => true,
        }
    }

    pub fn protection(&self) -> Protection {
        match self.mode {
            ProtectMode::Irreversible => Protection::Irreversible,
            _ => Protection::Password(self.password.clone()),
        }
    }

    pub fn clear_secrets(&mut self) {
        self.password.clear();
        self.confirm.clear();
        self.generated = None;
        self.noted = false;
        self.existing = None;
        self.confirmed = false;
        self.to_write_down = None;
    }
}

/// Erreur de transition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepError {
    NoFiles,
    NotAnalyzed,
    NothingSelected,
    PasswordNotReady,
    NoOutputDir,
    NoKeyDir,
    Busy,
}

impl StepError {
    pub fn message(self) -> &'static str {
        match self {
            StepError::NoFiles => "Ajoutez au moins un document pris en charge.",
            StepError::NotAnalyzed => "Les documents ne sont pas encore analysés.",
            StepError::NothingSelected => "Cochez au moins une valeur à masquer.",
            StepError::PasswordNotReady => {
                "Choisissez un mot de passe robuste et confirmez-le, ou reprenez une clé existante."
            }
            StepError::NoOutputDir => "Choisissez le dossier où enregistrer les fichiers.",
            StepError::NoKeyDir => NO_KEY_DIR,
            StepError::Busy => "Un traitement est déjà en cours.",
        }
    }
}

/// Raison : aucun dossier pour la clé de restauration.
pub const NO_KEY_DIR: &str = "Choisissez le dossier de la clé de restauration.";
/// Raison : l'évaluation n'est pas encore à jour (« Anonymiser définitivement »).
pub const ASSESSING: &str = "Patientez : l'évaluation du dossier est en cours.";
/// Raison : envoi sans conclusion d'anonymat, à confirmer.
pub const CONFIRM_NEEDED: &str =
    "Confirmez l'envoi : l'évaluation ne conclut pas à l'anonymat du dossier.";

/// Documents à lire et à analyser : fichiers sur le disque et textes collés.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AnalyzeJob {
    pub paths: Vec<PathBuf>,
    pub texts: Vec<InputFile>,
}

/// Données confiées au fil de travail pour le masquage.
#[derive(Debug)]
pub struct AnonymizeJob {
    pub inputs: Vec<InputFile>,
    pub analysis: Analysis,
    pub never: Vec<String>,
    /// Zones tracées à la main sur les images.
    pub masks: Vec<FileMask>,
    /// Protection, dossier des fichiers, clé (dossier, nom, conservation,
    /// trousseau) et réglages de l'évaluation.
    pub plan: SendPlan,
    /// Session de départ : clé reprise, ou session courante.
    pub session: Option<Session>,
}

/// Données confiées au fil de travail pour évaluer le dossier.
#[derive(Debug)]
pub struct AssessJob {
    /// Copie de l'analyse (les données en mémoire sont partagées).
    pub analysis: Analysis,
    pub masks: Vec<FileMask>,
    pub settings: AssessSettings,
    /// Révision des décisions évaluées.
    pub revision: u64,
}

/// Lignes laissées visibles d'un coup sans confirmation ; au-delà, « Tout
/// laisser visible » demande confirmation (elles partiraient en clair).
pub const KEEP_ALL_CONFIRM_ABOVE: usize = 5;

/// Données confiées au fil de travail pour « Tout corriger ».
#[derive(Debug)]
pub struct FixAllJob {
    /// Copie de l'analyse, corrigée sur le fil de travail puis rendue.
    pub analysis: Analysis,
    pub masks: Vec<FileMask>,
    pub settings: AssessSettings,
}

/// Ce que l'historique d'annulation garde d'une décision.
#[derive(Clone, PartialEq)]
pub enum Undoable {
    /// Décisions de vérification d'avant (pile « annuler ») ou d'après (pile
    /// « rétablir »).
    Decisions(Decisions),
    /// Correction du bilan : de quoi passer à l'autre état
    /// (`Engine::undo_fix`), et les valeurs tranchées de cet autre état.
    Fix {
        token: FixUndo,
        decided: BTreeSet<usize>,
    },
}

impl std::fmt::Debug for Undoable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Undoable::Decisions(d) => d.fmt(f),
            Undoable::Fix { token, .. } => token.fmt(f),
        }
    }
}

/// Décisions de vérification : ce que l'historique d'annulation conserve.
#[derive(Clone, PartialEq)]
pub struct Decisions {
    candidates: Vec<Candidate>,
    never: Vec<String>,
    masks: ManualMasks,
    /// Valeurs tranchées par l'utilisateur (sorties de la file « À décider »).
    decided: BTreeSet<usize>,
    /// Liste « toujours masquer » (« Toujours masquer » sur une sélection).
    always: Vec<(String, EntityKind)>,
}

impl std::fmt::Debug for Decisions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Decisions")
            .field("candidates", &self.candidates.len())
            .field("never", &self.never.len())
            .field("masks", &self.masks.len())
            .field("decided", &self.decided.len())
            .field("always", &self.always.len())
            .finish()
    }
}

/// État des documents du dossier.
#[derive(Debug)]
pub struct AnonymizeState {
    pub files: Vec<FileEntry>,
    /// Textes collés, documents du dossier au même titre que les fichiers.
    pub pasted: Vec<PastedText>,
    /// Numéro du prochain texte collé.
    next_paste: usize,
    /// Fichiers refusés (au dépôt ou à la lecture), avec la raison.
    pub rejected: Vec<Rejected>,
    pub inputs: Vec<InputFile>,
    pub analysis: Option<Analysis>,
    /// Familles affichées ; vide = toutes.
    pub family_filter: Vec<Family>,
    /// État affiché dans la vue tableau, en plus des familles.
    pub state_filter: StateFilters,
    /// Colonne et type affichés dans la vue tableau (« Voir le détail » de
    /// « Décider par colonne ») ; `None` : toutes.
    pub column_filter: Option<ColumnKey>,
    /// « Décider par colonne » : toutes les colonnes affichées, pas seulement
    /// les premières.
    pub column_groups_open: bool,
    pub manual_term: String,
    pub manual_kind: EntityKind,
    pub manual_error: Option<ManualTermError>,
    /// Liste « ne jamais masquer » de cette session.
    pub never: Vec<String>,
    /// Liste « toujours masquer » : terme et type, cherchés à chaque analyse.
    pub always: Vec<(String, EntityKind)>,
    pub always_term: String,
    pub always_kind: EntityKind,
    pub always_error: Option<ManualTermError>,
    /// L'utilisateur a choisi « Ne pas conserver » : les listes de
    /// termes durent jusqu'à la fermeture de l'application (texte des
    /// infobulles et de la carte). Fixé par la fenêtre à chaque image.
    pub terms_session_only: bool,
    /// Listes de la bibliothèque commune de l'organisation (lecture seule) :
    /// elles s'ajoutent aux listes de l'utilisateur pour l'analyse et
    /// l'écriture, sans y entrer.
    pub shared_always: Vec<(String, EntityKind)>,
    pub shared_never: Vec<String>,
    /// Balise prévue par candidat coché.
    pub tag_preview: HashMap<usize, Tag>,
    /// Zones tracées à la main sur les images.
    pub masks: ManualMasks,
    /// Image affichée dans l'aperçu (indice dans [`AnonymizeState::images`]).
    pub image_index: usize,
    /// Zones masquées automatiquement par image, pour la sélection courante.
    pub mask_preview: Vec<Vec<PixelRect>>,
    pub protect: ProtectState,
    pub out_dir: Option<PathBuf>,
    /// Dossier des clés de restauration (`Documents/Anonymiseur/Clés` par défaut).
    pub key_dir: Option<PathBuf>,
    /// Nom de la prochaine clé (`dossier-JJ-MM-AAAA-HHhMM.anonmap`).
    pub key_name: Option<String>,
    pub report: Option<BatchReport>,
    pub busy: Option<Busy>,
    pub error: Option<StepError>,
    /// Recherche dans le tableau (valeur et contexte).
    pub search: String,
    /// Tri du tableau ; `None` : ordre de l'analyse.
    pub sort: Option<Sort>,
    /// Valeur dont la ligne est mise en avant dans le tableau (« Suivante à
    /// décider ») : son identifiant, pas son rang, pour que la mise en avant
    /// suive la ligne quand le tri, le filtre ou une décision la déplacent.
    /// Effacée au prochain clic ailleurs (voir `screens::verify`).
    pub focus_value: Option<usize>,
    /// Faire défiler le tableau jusqu'à `focus_value` (et lui donner le focus
    /// clavier) dès que possible.
    pub jump: bool,
    /// Annuler, rétablir les décisions de vérification et les corrections.
    pub history: History<Undoable>,
    /// Valeurs tranchées par l'utilisateur : elles quittent la file « À décider ».
    pub decided: BTreeSet<usize>,
    /// Vérification dans le document : document affiché, file, sélection.
    pub review: Review,
    /// Révision des décisions : change à chaque décision, correction ou
    /// annulation (une évaluation porte sur une révision).
    pub revision: u64,
    /// Bilan : dernière évaluation, contexte, fiche.
    pub bilan: BilanState,
    /// Vue tableau : « Tout laisser visible » attend sa confirmation pour ce
    /// nombre de lignes.
    pub keep_all_confirm: Option<usize>,
}

/// État d'une valeur dans la vue tableau : les trois états sont exclusifs et
/// leur somme est l'ensemble des valeurs, comme les listes de la vue document
/// (« À décider », « Masquées », « Laissées visibles »).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowState {
    /// Valeur ambiguë ou incertaine, pas encore tranchée.
    Pending,
    /// Sélectionnée : elle sera remplacée (balise ou forme moins précise).
    Masked,
    /// Laissée en clair.
    Kept,
}

/// Filtre par état de la vue tableau, en plus du filtre par famille : les deux
/// se combinent (intersection).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StateFilter {
    /// Toutes les valeurs.
    #[default]
    All,
    Pending,
    Masked,
    Kept,
}

impl StateFilter {
    /// Les choix, dans l'ordre d'affichage.
    pub const CHOICES: [StateFilter; 4] = [
        StateFilter::All,
        StateFilter::Pending,
        StateFilter::Masked,
        StateFilter::Kept,
    ];

    pub fn label(self) -> &'static str {
        match self {
            StateFilter::All => "Toutes",
            StateFilter::Pending => "À décider",
            StateFilter::Masked => "Masquées",
            StateFilter::Kept => "Visibles",
        }
    }

    /// Infobulle de la puce.
    pub fn hint(self) -> &'static str {
        match self {
            StateFilter::All => "Toutes les valeurs, quel que soit leur état",
            StateFilter::Pending => "Valeurs courtes ou incertaines qui attendent votre décision",
            StateFilter::Masked => "Valeurs remplacées par une balise ou une forme moins précise",
            StateFilter::Kept => "Valeurs laissées en clair : elles partiront telles quelles",
        }
    }
}

/// Filtres d'état actifs : « À décider » se combine avec « Masquées » ou
/// « Visibles » (intersection) ; ces deux-là s'excluent. Aucun : « Toutes ».
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StateFilters {
    pub pending: bool,
    pub masked: bool,
    pub kept: bool,
}

impl StateFilters {
    /// Seulement le filtre `f` (« Toutes » : aucun).
    pub fn only(f: StateFilter) -> Self {
        let mut s = Self::default();
        s.toggle(f);
        s
    }

    /// Vrai si un filtre d'état est actif.
    pub fn any(self) -> bool {
        self.pending || self.masked || self.kept
    }

    /// Vrai si la puce `f` est allumée.
    pub fn is_on(self, f: StateFilter) -> bool {
        match f {
            StateFilter::All => !self.any(),
            StateFilter::Pending => self.pending,
            StateFilter::Masked => self.masked,
            StateFilter::Kept => self.kept,
        }
    }

    /// Clic sur la puce `f` : « Toutes » éteint tout ; « À décider » s'allume
    /// ou s'éteint sans toucher aux autres ; « Masquées » et « Visibles »
    /// s'allument l'une à la place de l'autre, ou s'éteignent.
    pub fn toggle(&mut self, f: StateFilter) {
        match f {
            StateFilter::All => *self = Self::default(),
            StateFilter::Pending => self.pending = !self.pending,
            StateFilter::Masked => {
                self.masked = !self.masked;
                self.kept = false;
            }
            StateFilter::Kept => {
                self.kept = !self.kept;
                self.masked = false;
            }
        }
    }

    /// Vrai si une valeur à décider ou non (`pending`), sélectionnée pour le
    /// remplacement ou non (`selected`), passe les filtres.
    pub fn admits(self, pending: bool, selected: bool) -> bool {
        (!self.pending || pending) && (!self.masked || selected) && (!self.kept || !selected)
    }
}

/// Nombre de valeurs de chaque puce d'état (tout le dossier, sans filtre de
/// famille ni recherche, comme les nombres des familles). « Masquées » et
/// « Visibles » se partagent « Toutes », ou « À décider » si cette puce est
/// allumée : chaque nombre est celui des lignes que la puce montrerait.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StateCounts {
    pub all: usize,
    pub pending: usize,
    pub masked: usize,
    pub kept: usize,
}

impl StateCounts {
    /// Nombre de valeurs que montre le filtre `f`.
    pub fn of(&self, f: StateFilter) -> usize {
        match f {
            StateFilter::All => self.all,
            StateFilter::Pending => self.pending,
            StateFilter::Masked => self.masked,
            StateFilter::Kept => self.kept,
        }
    }
}

/// Colonnes triables du tableau de vérification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortKey {
    Kind,
    Value,
    Occurrences,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sort {
    pub key: SortKey,
    pub ascending: bool,
}

impl Default for AnonymizeState {
    fn default() -> Self {
        Self {
            files: Vec::new(),
            pasted: Vec::new(),
            next_paste: 1,
            rejected: Vec::new(),
            inputs: Vec::new(),
            analysis: None,
            family_filter: Vec::new(),
            state_filter: StateFilters::default(),
            column_filter: None,
            column_groups_open: false,
            manual_term: String::new(),
            manual_kind: EntityKind::Autre,
            manual_error: None,
            never: Vec::new(),
            always: Vec::new(),
            always_term: String::new(),
            always_kind: EntityKind::Personne,
            always_error: None,
            terms_session_only: false,
            shared_always: Vec::new(),
            shared_never: Vec::new(),
            tag_preview: HashMap::new(),
            masks: ManualMasks::default(),
            image_index: 0,
            mask_preview: Vec::new(),
            protect: ProtectState::default(),
            out_dir: None,
            key_dir: None,
            key_name: None,
            report: None,
            busy: None,
            error: None,
            search: String::new(),
            sort: None,
            focus_value: None,
            jump: false,
            history: History::default(),
            decided: BTreeSet::new(),
            review: Review::default(),
            revision: 0,
            bilan: BilanState::default(),
            keep_all_confirm: None,
        }
    }
}

impl AnonymizeState {
    /// Ajoute des fichiers : doublons ignorés, fichiers produits par l'outil
    /// écartés, extensions non gérées refusées avec leur raison (`supported`
    /// vide = tout accepter, le moteur tranchera). Une clé `.anonmap` n'est
    /// pas un document : elle est signalée dans le bilan. Le dossier de sortie
    /// par défaut est le sous-dossier `Anonymisés` du premier fichier.
    pub fn add_files(
        &mut self,
        entries: impl IntoIterator<Item = FileEntry>,
        supported: &[&str],
    ) -> AddReport {
        let mut report = AddReport::default();
        for e in entries {
            if self.files.iter().any(|f| f.path == e.path) {
                continue;
            }
            if crate::ui::state::deanonymize::is_map(&e.path) {
                report.map = Some(e.path.clone());
                continue;
            }
            if is_tool_output(&e.path) {
                report.outputs += 1;
                continue;
            }
            let ext = crate::ui::service::extension(&e.path);
            if !supported.is_empty() && !supported.contains(&ext.as_str()) {
                self.rejected.retain(|r| r.name != e.name);
                self.rejected.push(Rejected {
                    name: e.name.clone(),
                    reason: unsupported_reason(&e.path),
                });
                report.refused += 1;
                continue;
            }
            if self.out_dir.is_none() {
                self.out_dir = default_output_dir(&e.path);
            }
            self.files.push(e);
            report.added += 1;
        }
        self.error = None;
        report
    }

    /// Ajoute un texte collé comme document ; renvoie son nom.
    pub fn add_pasted(&mut self, text: &str) -> Result<String, PasteError> {
        if text.trim().is_empty() {
            return Err(PasteError::Empty);
        }
        let name = format!("{PASTED_PREFIX}-{}.txt", self.next_paste);
        self.next_paste += 1;
        self.pasted.push(PastedText {
            name: name.clone(),
            text: text.to_owned(),
        });
        self.error = None;
        Ok(name)
    }

    /// Ajoute le texte masqué par le presse-papiers express comme document du
    /// dossier, sous le nom `name` (gardé en mémoire seulement).
    pub fn add_named_text(&mut self, name: &str, text: &str) -> Result<String, PasteError> {
        if text.trim().is_empty() {
            return Err(PasteError::Empty);
        }
        self.pasted.push(PastedText {
            name: name.to_owned(),
            text: text.to_owned(),
        });
        self.error = None;
        Ok(name.to_owned())
    }

    /// Documents du dossier : fichiers et textes collés.
    pub fn documents(&self) -> usize {
        self.files.len() + self.pasted.len()
    }

    /// Noms des documents, dans l'ordre de l'analyse.
    pub fn document_names(&self) -> Vec<String> {
        self.files
            .iter()
            .map(|f| f.name.clone())
            .chain(self.pasted.iter().map(|p| p.name.clone()))
            .collect()
    }

    pub fn remove_file(&mut self, index: usize) {
        if index < self.files.len() {
            self.files.remove(index);
        }
    }

    pub fn dismiss_rejected(&mut self) {
        self.rejected.clear();
    }

    pub fn analyze_options(&self) -> AnalyzeOptions {
        AnalyzeOptions {
            detect: DetectOptions {
                profile: ANALYSIS_PROFILE,
                ..DetectOptions::default()
            },
            always: self.all_always(),
            never: self.all_never(),
        }
    }

    /// « Toujours masquer » de l'utilisateur, puis ceux de la bibliothèque
    /// commune qu'il n'a pas déjà.
    pub fn all_always(&self) -> Vec<(String, EntityKind)> {
        let mut out = self.always.clone();
        for t in &self.shared_always {
            if !out.contains(t) {
                out.push(t.clone());
            }
        }
        out
    }

    /// « Ne jamais masquer » de l'utilisateur et de la bibliothèque commune.
    pub fn all_never(&self) -> Vec<String> {
        let mut out = self.never.clone();
        for t in &self.shared_never {
            if !out.contains(t) {
                out.push(t.clone());
            }
        }
        out
    }

    /// Les listes de la bibliothèque commune changent : l'analyse affichée est
    /// relancée si elles diffèrent.
    pub fn set_shared_lists(
        &mut self,
        always: Vec<(String, EntityKind)>,
        never: Vec<String>,
    ) -> Option<AnalyzeJob> {
        if self.shared_always == always && self.shared_never == never {
            return None;
        }
        self.shared_always = always;
        self.shared_never = never;
        self.reanalyze()
    }

    /// Ajoute le terme saisi à la liste « toujours masquer ». Si une analyse
    /// est affichée, elle est relancée : renvoie les documents à relire.
    pub fn add_always(&mut self) -> Result<Option<AnalyzeJob>, ManualTermError> {
        let term = self.always_term.trim().to_owned();
        let r = if term.is_empty() {
            Err(ManualTermError::Empty)
        } else if self
            .always
            .iter()
            .any(|(t, k)| *k == self.always_kind && t.to_lowercase() == term.to_lowercase())
        {
            Err(ManualTermError::AlreadyListed)
        } else {
            self.always.push((term, self.always_kind));
            self.always_term.clear();
            Ok(self.reanalyze())
        };
        self.always_error = r.as_ref().err().copied();
        r
    }

    /// Retire un terme de la liste « toujours masquer » ; relance l'analyse si
    /// elle est affichée.
    pub fn remove_always(&mut self, index: usize) -> Option<AnalyzeJob> {
        if index >= self.always.len() {
            return None;
        }
        self.always.remove(index);
        self.reanalyze()
    }

    /// Retire une valeur de la liste « ne jamais masquer » (panneau de la
    /// bibliothèque de termes) ; relance l'analyse si elle est affichée : la
    /// valeur peut de nouveau être proposée.
    pub fn remove_never(&mut self, index: usize) -> Option<AnalyzeJob> {
        if index >= self.never.len() {
            return None;
        }
        self.never.remove(index);
        self.reanalyze()
    }

    /// Remplace les deux listes (bibliothèque ouverte ou fusionnée) ; relance
    /// l'analyse si elle est affichée et si les listes ont changé.
    pub fn set_term_lists(
        &mut self,
        always: Vec<(String, EntityKind)>,
        never: Vec<String>,
    ) -> Option<AnalyzeJob> {
        if self.always == always && self.never == never {
            return None;
        }
        self.always = always;
        self.never = never;
        self.reanalyze()
    }

    /// Relance l'analyse des documents si elle est affichée (les listes de termes
    /// ont changé).
    pub fn reanalyze(&mut self) -> Option<AnalyzeJob> {
        if self.analysis.is_some() {
            self.begin_analysis().ok()
        } else {
            None
        }
    }

    /// Lance l'analyse : renvoie les documents à lire.
    pub fn begin_analysis(&mut self) -> Result<AnalyzeJob, StepError> {
        let r = if self.busy.is_some() {
            Err(StepError::Busy)
        } else if self.documents() == 0 {
            Err(StepError::NoFiles)
        } else {
            self.busy = Some(Busy::Analyzing);
            Ok(AnalyzeJob {
                paths: self.files.iter().map(|f| f.path.clone()).collect(),
                texts: self
                    .pasted
                    .iter()
                    .map(|p| InputFile::new(p.name.clone(), p.text.as_bytes().to_vec()))
                    .collect(),
            })
        };
        self.error = r.as_ref().err().copied();
        r
    }

    /// Résultat de l'analyse. Les fichiers illisibles passent dans `rejected`.
    /// Renvoie vrai si une analyse est disponible (sinon rien à vérifier).
    /// Les décisions repartent de zéro : l'historique et le bilan d'écriture
    /// sont effacés.
    pub fn analysis_done(
        &mut self,
        inputs: Vec<InputFile>,
        unreadable: Vec<Rejected>,
        analysis: Analysis,
        session: &Session,
    ) -> bool {
        self.busy = None;
        let mut failed = Vec::new();
        for f in &analysis.files {
            if let Some(e) = &f.error {
                failed.push(Rejected {
                    name: f.name.clone(),
                    reason: crate::ui::service::sentence(&e.to_string()),
                });
            }
        }
        for r in unreadable.into_iter().chain(failed) {
            self.rejected.retain(|x| x.name != r.name);
            self.rejected.push(r);
        }
        let ok: Vec<String> = analysis
            .files
            .iter()
            .filter(|f| f.error.is_none())
            .map(|f| f.name.clone())
            .collect();
        self.files.retain(|f| ok.contains(&f.name));
        self.pasted.retain(|p| ok.contains(&p.name));
        self.inputs = inputs
            .into_iter()
            .filter(|i| ok.contains(&i.name))
            .collect();
        self.history.clear();
        self.decided.clear();
        self.review.reset();
        self.bilan.reset();
        if analysis.cancelled || self.inputs.is_empty() {
            self.analysis = None;
            return false;
        }
        self.analysis = Some(analysis);
        self.report = None;
        let images = self.images();
        self.masks
            .retain_images(|f, m| images.iter().any(|i| i.file == f && i.name == m));
        if self.image_index >= images.len() {
            self.image_index = 0;
        }
        self.refresh_preview(session);
        true
    }

    /// Recalcule les aperçus (balises, zones des images) ; la vue du document
    /// sera recalculée entièrement.
    pub fn refresh_preview(&mut self, session: &Session) {
        self.review.invalidate();
        self.update_previews(session);
    }

    /// Comme [`AnonymizeState::refresh_preview`], quand seule la sélection des
    /// valeurs `ids` a changé : la vue du document ne recalcule que les blocs
    /// où elles apparaissent.
    pub(super) fn refresh_preview_values(&mut self, session: &Session, ids: &[usize]) {
        self.review.invalidate_values(ids);
        self.update_previews(session);
    }

    fn update_previews(&mut self, session: &Session) {
        // Ce qui est masqué a pu changer : l'évaluation et la confirmation
        // d'envoi sont à refaire.
        self.revision = self.revision.wrapping_add(1);
        self.protect.confirmed = false;
        self.tag_preview = self
            .analysis
            .as_ref()
            .map(|a| a.preview_tags(session).into_iter().collect())
            .unwrap_or_default();
        self.mask_preview = self
            .analysis
            .as_ref()
            .filter(|a| a.images().next().is_some())
            .map(|a| a.mask_previews(session))
            .unwrap_or_default();
    }

    /// Images analysées (fichiers image, pages scannées, images des documents).
    pub fn images(&self) -> Vec<ImageInfo> {
        self.analysis
            .as_ref()
            .map(|a| {
                a.images()
                    .map(|i| ImageInfo {
                        file: i.file.to_owned(),
                        name: i.name.to_owned(),
                        width: i.ocr.width,
                        height: i.ocr.height,
                        low_confidence: i.low_confidence(),
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Zones des valeurs encore à décider dans l'image `index` : elles sont
    /// surlignées en ambre sur l'aperçu.
    pub fn pending_zones(&self, index: usize) -> Vec<PixelRect> {
        let Some(a) = self.analysis.as_ref() else {
            return Vec::new();
        };
        let Some(file) = self.images().get(index).map(|i| i.file.clone()) else {
            return Vec::new();
        };
        self.candidates()
            .iter()
            .filter(|c| c.files.contains(&file) && self.is_undecided(c.id))
            .flat_map(|c| {
                a.value_regions(c.id)
                    .into_iter()
                    .nth(index)
                    .unwrap_or_default()
            })
            .collect()
    }

    /// Zones automatiques prévues pour l'image `index`.
    pub fn auto_zones(&self, index: usize) -> &[PixelRect] {
        self.mask_preview
            .get(index)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    /// Forme moins précise proposée pour cette ligne (type daté ou chiffré,
    /// valeur lisible, pas encore dans la clé).
    pub fn generalization_for(&self, id: usize) -> Option<String> {
        let c = self.candidate(id)?;
        if !is_generalizable(c.kind) || c.existing_tag.is_some() {
            return None;
        }
        generalize(c.kind, &c.value)
    }

    /// Forme moins précise retenue pour cette ligne.
    pub fn generalized(&self, id: usize) -> Option<&str> {
        match &self.candidate(id)?.treatment {
            Treatment::Generalize(g) => Some(g.as_str()),
            Treatment::Tag => None,
        }
    }

    /// Nombre de lignes cochées dont la valeur sera rendue moins précise.
    pub fn generalized_count(&self) -> usize {
        self.candidates()
            .iter()
            .filter(|c| c.selected && matches!(c.treatment, Treatment::Generalize(_)))
            .count()
    }

    pub(super) fn candidates(&self) -> &[Candidate] {
        self.analysis
            .as_ref()
            .map(|a| a.candidates.as_slice())
            .unwrap_or(&[])
    }

    /// État de la valeur `c` : à décider tant qu'elle attend une décision (la
    /// même notion que la file « À décider » du document, voir
    /// `is_undecided`), sinon masquée ou laissée visible.
    pub fn row_state(&self, c: &Candidate) -> RowState {
        if self.is_pending_row(c) {
            RowState::Pending
        } else if c.selected {
            RowState::Masked
        } else {
            RowState::Kept
        }
    }

    /// Vrai si la valeur `c` attend une décision (voir `row_state`).
    fn is_pending_row(&self, c: &Candidate) -> bool {
        !self.decided.contains(&c.id) && needs_confirmation(c)
    }

    /// Vrai si la valeur `c` passe les filtres d'état.
    pub fn state_admits(&self, c: &Candidate) -> bool {
        self.state_filter.admits(self.is_pending_row(c), c.selected)
    }

    /// Nombre de valeurs de chaque puce d'état, sur tout le dossier : ces
    /// nombres ne dépendent ni du filtre de famille ni de la recherche, comme
    /// ceux des familles. « Masquées » et « Visibles » comptent parmi les
    /// valeurs à décider si « À décider » est allumée, parmi toutes sinon.
    pub fn state_counts(&self) -> StateCounts {
        let mut n = StateCounts::default();
        for c in self.candidates() {
            n.all += 1;
            let pending = self.is_pending_row(c);
            if pending {
                n.pending += 1;
            }
            if self.state_filter.pending && !pending {
                continue;
            }
            if c.selected {
                n.masked += 1;
            } else {
                n.kept += 1;
            }
        }
        n
    }

    /// Identifiants des lignes visibles (filtres par famille et par état,
    /// recherche dans la valeur et le contexte), triées si un tri est choisi.
    pub fn visible(&self) -> Vec<usize> {
        self.rows(true)
    }

    /// Lignes du tableau dans l'ordre affiché, avec ou sans le filtre d'état.
    fn rows(&self, by_state: bool) -> Vec<usize> {
        let needle = fold(self.search.trim());
        let mut rows: Vec<&Candidate> = self
            .candidates()
            .iter()
            .filter(|c| {
                self.family_filter.is_empty() || self.family_filter.contains(&c.kind.family())
            })
            .filter(|c| !by_state || self.state_admits(c))
            .filter(|c| {
                self.column_filter
                    .as_ref()
                    .is_none_or(|k| c.kind == k.kind && c.column.as_deref() == Some(&*k.column))
            })
            .filter(|c| {
                needle.is_empty()
                    || fold(&c.value).contains(&needle)
                    || fold(&c.context).contains(&needle)
            })
            .collect();
        if let Some(sort) = self.sort {
            rows.sort_by(|a, b| {
                let o = match sort.key {
                    SortKey::Kind => a.kind.label().cmp(b.kind.label()),
                    SortKey::Value => fold(&a.value).cmp(&fold(&b.value)),
                    SortKey::Occurrences => a.occurrences.cmp(&b.occurrences),
                };
                if sort.ascending { o } else { o.reverse() }
            });
        }
        rows.into_iter().map(|c| c.id).collect()
    }

    /// Clic sur un en-tête : tri croissant, puis décroissant.
    pub fn toggle_sort(&mut self, key: SortKey) {
        self.sort = Some(match self.sort {
            Some(s) if s.key == key => Sort {
                key,
                ascending: !s.ascending,
            },
            _ => Sort {
                key,
                ascending: key != SortKey::Occurrences,
            },
        });
        self.focus_value = None;
    }

    /// Résumé de la vérification, sans un mot du bilan : « 5 valeurs à vérifier
    /// · 94 masquées » ; quand plus rien n'est à décider : « Tout est vérifié ·
    /// 94 valeurs masquées ».
    pub fn review_summary(&self) -> String {
        let masked = self.selected_count();
        let pending = self.undecided_count();
        if pending == 0 {
            let masked = if masked <= 1 {
                format!("{masked} valeur masquée")
            } else {
                format!("{masked} valeurs masquées")
            };
            return format!("Tout est vérifié · {masked}");
        }
        let to_check = if pending == 1 {
            "1 valeur à vérifier".to_owned()
        } else {
            format!("{pending} valeurs à vérifier")
        };
        let masked = if masked <= 1 {
            format!("{masked} masquée")
        } else {
            format!("{masked} masquées")
        };
        format!("{to_check} · {masked}")
    }

    /// Valeur affichée, encore à décider, qui suit la valeur `after` dans
    /// l'ordre du tableau, en reprenant au début. Une valeur confirmée n'est
    /// plus à décider : elle est sautée. Si `after` n'est plus affichée (elle
    /// vient de quitter le filtre « À décider »), on repart de sa place.
    pub fn next_pending(&self, after: Option<usize>) -> Option<usize> {
        let vis = self.visible();
        let pending = |id: &usize| vis.contains(id) && self.is_undecided(*id);
        // L'ordre du tableau sans le filtre d'état garde la place de `after`.
        let order = self.rows(false);
        let start = after
            .and_then(|a| order.iter().position(|id| *id == a))
            .map_or(0, |p| p + 1);
        order
            .iter()
            .skip(start)
            .chain(order.iter().take(start))
            .copied()
            .find(|id| pending(id))
    }

    /// Met en avant la ligne suivante à décider (le tableau y défile).
    pub fn focus_next_pending(&mut self) -> Option<usize> {
        self.focus_value = self.next_pending(self.focus_value);
        self.jump = self.focus_value.is_some();
        self.focus_value
    }

    /// Rang, dans les lignes `visible`, de la ligne mise en avant.
    pub fn focus_index(&self, visible: &[usize]) -> Option<usize> {
        let id = self.focus_value?;
        visible.iter().position(|x| *x == id)
    }

    /// Met en avant la ligne de la valeur `id` et y fait défiler le tableau
    /// (« Vérifier les N restantes » dans la vue tableau). Si la recherche ou
    /// les filtres la cachent, ils sont levés.
    pub fn show_row(&mut self, id: usize) {
        if !self.visible().contains(&id) {
            self.search.clear();
            self.clear_all_filters();
        }
        self.focus_value = Some(id);
        self.jump = true;
    }

    /// Raison pour laquelle l'analyse ne peut pas démarrer.
    pub fn analyze_blocker(&self) -> Option<&'static str> {
        (self.documents() == 0).then_some("Ajoutez au moins un document.")
    }

    /// Raison pour laquelle la vérification ne peut pas être validée.
    pub fn review_blocker(&self) -> Option<&'static str> {
        if self.analysis.is_none() {
            Some(StepError::NotAnalyzed.message())
        } else if self.selected_count() == 0 {
            Some(StepError::NothingSelected.message())
        } else {
            None
        }
    }

    /// Raison pour laquelle le masquage ne peut pas démarrer.
    pub fn protect_blocker(&self) -> Option<&'static str> {
        self.review_blocker()
            .or_else(|| self.protect.blocker())
            .or_else(|| {
                self.out_dir
                    .is_none()
                    .then_some("Choisissez le dossier où enregistrer les fichiers.")
            })
            .or_else(|| self.key_dir_missing().then_some(NO_KEY_DIR))
    }

    /// Une clé sera écrite, mais aucun dossier n'est choisi pour elle.
    fn key_dir_missing(&self) -> bool {
        self.protect.mode != ProtectMode::Irreversible && self.key_dir.is_none()
    }

    /// La clé serait écrite dans le dossier des fichiers produits : elle
    /// risque de partir avec eux.
    pub fn key_beside_outputs(&self) -> bool {
        self.protect.mode != ProtectMode::Irreversible
            && self.key_dir.is_some()
            && self.key_dir == self.out_dir
    }

    /// Aligne la protection sur l'objectif : aucune clé pour « Anonymiser
    /// définitivement ». Le bilan d'écriture d'un autre objectif est effacé.
    pub fn apply_goal(&mut self, goal: Goal) {
        let mode = match (goal, self.protect.mode) {
            (Goal::Anonymize, _) => ProtectMode::Irreversible,
            (Goal::Mask, ProtectMode::Irreversible) => ProtectMode::NewPassword,
            (Goal::Mask, m) => m,
        };
        self.protect.confirmed = false;
        if mode != self.protect.mode {
            self.protect.mode = mode;
            self.protect.password.clear();
            self.protect.confirm.clear();
            self.protect.generated = None;
            self.protect.noted = false;
            self.report = None;
        }
    }

    /// Applique l'objectif à l'analyse affichée : les postes laissés visibles
    /// par défaut passent masqués, et inversement, sauf décision de
    /// l'utilisateur (voir `Analysis::set_goal`).
    pub fn apply_goal_to_analysis(&mut self, goal: Goal, session: &Session) {
        let Some(a) = self.analysis.as_mut() else {
            return;
        };
        if a.goal() == goal {
            return;
        }
        let changed = a.set_goal(goal);
        self.refresh_preview_values(session, &changed);
    }

    pub fn candidate(&self, id: usize) -> Option<&Candidate> {
        self.analysis.as_ref().and_then(|a| a.candidate(id))
    }

    pub fn count_by_family(&self, family: Family) -> usize {
        self.candidates()
            .iter()
            .filter(|c| c.kind.family() == family)
            .count()
    }

    pub fn toggle_family(&mut self, family: Family) {
        if let Some(pos) = self.family_filter.iter().position(|f| *f == family) {
            self.family_filter.remove(pos);
        } else {
            self.family_filter.push(family);
        }
    }

    pub fn clear_filter(&mut self) {
        self.family_filter.clear();
    }

    /// Ne garde que le filtre d'état `f` (« Toutes » : aucun). La ligne mise
    /// en avant n'a plus de sens dans la nouvelle liste.
    pub fn set_state_filter(&mut self, f: StateFilter) {
        self.set_state_filters(StateFilters::only(f));
    }

    /// Clic sur la puce d'état `f` ([`StateFilters::toggle`]).
    pub fn toggle_state_filter(&mut self, f: StateFilter) {
        let mut next = self.state_filter;
        next.toggle(f);
        self.set_state_filters(next);
    }

    fn set_state_filters(&mut self, next: StateFilters) {
        if self.state_filter != next {
            self.state_filter = next;
            self.focus_value = None;
        }
    }

    /// Plus aucun filtre : ni famille, ni état, ni colonne.
    pub fn clear_all_filters(&mut self) {
        self.family_filter.clear();
        self.state_filter = StateFilters::default();
        self.column_filter = None;
        self.focus_value = None;
    }

    // --- Décisions de vérification, annulables ------------------------------

    fn decisions(&self) -> Option<Decisions> {
        self.analysis.as_ref().map(|a| Decisions {
            candidates: a.candidates.clone(),
            never: self.never.clone(),
            masks: self.masks.clone(),
            decided: self.decided.clone(),
            always: self.always.clone(),
        })
    }

    fn restore_decisions(&mut self, d: Decisions, session: &Session) {
        let only_selection = self
            .analysis
            .as_ref()
            .and_then(|a| selection_changes(&a.candidates, &d.candidates));
        if let Some(a) = self.analysis.as_mut() {
            a.candidates = d.candidates;
        }
        self.never = d.never;
        self.masks = d.masks;
        self.decided = d.decided;
        self.always = d.always;
        self.report = None;
        self.focus_value = None;
        match only_selection {
            Some(ids) => self.refresh_preview_values(session, &ids),
            None => self.refresh_preview(session),
        }
    }

    /// Retient l'état avant une décision. Une décision rend caduc ce qui a
    /// déjà été enregistré à l'étape Envoyer.
    pub(super) fn checkpoint(&mut self, action: Action) {
        if let Some(d) = self.decisions() {
            self.history.record(action, Undoable::Decisions(d));
            self.report = None;
            self.revision = self.revision.wrapping_add(1);
            self.protect.confirmed = false;
        }
    }

    /// Passe à l'état gardé par `entry` ; renvoie de quoi revenir à l'état
    /// courant. Une correction passe par `Engine::undo_fix`.
    fn swap(&mut self, entry: Undoable, engine: &Engine, session: &Session) -> Option<Undoable> {
        match entry {
            Undoable::Decisions(d) => {
                let current = self.decisions()?;
                self.restore_decisions(d, session);
                Some(Undoable::Decisions(current))
            }
            Undoable::Fix { token, decided } => {
                let a = self.analysis.as_mut()?;
                let back = engine.undo_fix(a, token);
                let decided = std::mem::replace(&mut self.decided, decided);
                self.report = None;
                self.focus_value = None;
                self.refresh_preview(session);
                Some(Undoable::Fix {
                    token: back,
                    decided,
                })
            }
        }
    }

    /// Annule la dernière décision ou correction ; renvoie sa nature.
    pub fn undo(&mut self, engine: &Engine, session: &Session) -> Option<Action> {
        if self.busy.is_some() || self.analysis.is_none() {
            return None;
        }
        let (action, entry) = self.history.pop_undo()?;
        let back = self.swap(entry, engine, session)?;
        self.history.push_redo(action, back);
        Some(action)
    }

    /// Rétablit la dernière décision ou correction annulée ; renvoie sa nature.
    pub fn redo(&mut self, engine: &Engine, session: &Session) -> Option<Action> {
        if self.busy.is_some() || self.analysis.is_none() {
            return None;
        }
        let (action, entry) = self.history.pop_redo()?;
        let back = self.swap(entry, engine, session)?;
        self.history.push_undo(action, back);
        Some(action)
    }

    // --- Bilan : évaluation et corrections ----------------------------------

    /// Évaluation à jour pour ces réglages, s'il y en a une.
    pub fn assessment(&self, settings: &AssessSettings) -> Option<&Assessed> {
        self.bilan.current(self.revision, settings)
    }

    /// Demande d'évaluation pour le fil de travail, si elle est nécessaire :
    /// une copie de l'analyse, les zones tracées, les réglages.
    pub fn begin_assessment(&mut self, settings: AssessSettings) -> Option<AssessJob> {
        if self.busy.is_some() || !self.bilan.needs(self.revision, &settings) {
            return None;
        }
        let analysis = self.analysis.as_ref()?.clone();
        self.bilan.pending = Some((self.revision, settings));
        Some(AssessJob {
            analysis,
            masks: self.masks.masks.clone(),
            settings,
            revision: self.revision,
        })
    }

    /// Évaluation reçue du fil de travail.
    pub fn assessment_done(
        &mut self,
        revision: u64,
        settings: AssessSettings,
        result: FolderAssessment,
    ) {
        self.bilan.received(revision, settings, result);
    }

    /// État (cochée, traitement) de chaque valeur, pour savoir ce qu'une
    /// correction a tranché.
    fn value_states(&self) -> HashMap<usize, (bool, Treatment)> {
        self.candidates()
            .iter()
            .map(|c| (c.id, (c.selected, c.treatment.clone())))
            .collect()
    }

    /// Retient une correction appliquée : les valeurs qu'elle a changées
    /// quittent la file « À décider » ; une seule annulation la défait.
    fn record_fix(
        &mut self,
        action: Action,
        token: FixUndo,
        before: &HashMap<usize, (bool, Treatment)>,
        session: &Session,
    ) {
        let decided = self.decided.clone();
        let changed: Vec<usize> = self
            .candidates()
            .iter()
            .filter(|c| before.get(&c.id) != Some(&(c.selected, c.treatment.clone())))
            .map(|c| c.id)
            .collect();
        self.decided.extend(changed);
        self.history
            .record(action, Undoable::Fix { token, decided });
        self.report = None;
        self.focus_value = None;
        self.refresh_preview(session);
    }

    /// Applique une correction du bilan (`Engine::apply_fix`). Renvoie faux
    /// si elle ne change rien.
    pub fn apply_fix(&mut self, engine: &Engine, fix: &Fix, session: &Session) -> bool {
        if self.busy.is_some() {
            return false;
        }
        let before = self.value_states();
        let Some(a) = self.analysis.as_mut() else {
            return false;
        };
        let token = engine.apply_fix(a, fix);
        if token.is_empty() {
            return false;
        }
        self.record_fix(Action::Fix, token, &before, session);
        true
    }

    /// « Tout corriger » : une copie de l'analyse pour le fil de travail
    /// (`Engine::fix_all`, plusieurs évaluations).
    pub fn begin_fix_all(&mut self, settings: AssessSettings) -> Result<FixAllJob, StepError> {
        let r = if self.busy.is_some() {
            Err(StepError::Busy)
        } else {
            match self.analysis.as_ref() {
                None => Err(StepError::NotAnalyzed),
                Some(a) => {
                    self.busy = Some(Busy::Fixing);
                    Ok(FixAllJob {
                        analysis: a.clone(),
                        masks: self.masks.masks.clone(),
                        settings,
                    })
                }
            }
        };
        self.error = r.as_ref().err().copied();
        r
    }

    /// Résultat de « Tout corriger » : l'analyse corrigée remplace l'actuelle,
    /// la correction entre dans l'historique (une seule annulation), et
    /// l'évaluation du résultat est gardée. Renvoie vrai si quelque chose a
    /// changé.
    pub fn fix_all_done(
        &mut self,
        analysis: Analysis,
        token: FixUndo,
        settings: AssessSettings,
        result: FolderAssessment,
        session: &Session,
    ) -> bool {
        self.busy = None;
        if token.is_empty() || self.analysis.is_none() {
            return false;
        }
        let before = self.value_states();
        self.analysis = Some(analysis);
        self.record_fix(Action::FixAll, token, &before, session);
        self.bilan.received(self.revision, settings, result);
        true
    }

    /// Ce qui empêche l'envoi pour l'objectif « Anonymiser définitivement » :
    /// une évaluation pas encore à jour, ou un envoi sans conclusion
    /// d'anonymat pas encore confirmé.
    pub fn verdict_blocker(&self, settings: &AssessSettings) -> Option<&'static str> {
        if settings.goal != Goal::Anonymize {
            return None;
        }
        match self.assessment(settings) {
            None => Some(ASSESSING),
            Some(a) if !a.assessment.is_anonymous() && !self.protect.confirmed => {
                Some(CONFIRM_NEEDED)
            }
            Some(_) => None,
        }
    }

    pub fn can_undo(&self) -> bool {
        self.busy.is_none() && self.analysis.is_some() && self.history.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.busy.is_none() && self.analysis.is_some() && self.history.can_redo()
    }

    fn with_analysis(&mut self, session: &Session, f: impl FnOnce(&mut Analysis)) {
        if let Some(a) = self.analysis.as_mut() {
            f(a);
        }
        self.refresh_preview(session);
    }

    /// Coche ou décoche une valeur.
    pub fn toggle(&mut self, id: usize, session: &Session) {
        let Some(selected) = self.candidate(id).map(|c| c.selected) else {
            return;
        };
        self.set_selected(id, !selected, session);
    }

    /// Masque (`true`) ou garde visible une valeur.
    pub fn set_selected(&mut self, id: usize, selected: bool, session: &Session) {
        if self.candidate(id).is_none_or(|c| c.selected == selected) {
            return;
        }
        self.checkpoint(if selected {
            Action::Check
        } else {
            Action::Uncheck
        });
        self.decided.insert(id);
        if let Some(a) = self.analysis.as_mut() {
            a.set_selected(id, selected);
        }
        self.refresh_preview_values(session, &[id]);
    }

    pub fn set_kind(&mut self, id: usize, kind: EntityKind, session: &Session) {
        if self.candidate(id).is_none_or(|c| c.kind == kind) {
            return;
        }
        self.checkpoint(Action::Kind);
        let generalized = self.generalized(id).is_some();
        self.with_analysis(session, |a| {
            a.set_kind(id, kind);
        });
        // La forme moins précise dépend du type : recalculée, ou abandonnée.
        if generalized && !self.apply_generalized(id, true, session) {
            self.apply_generalized(id, false, session);
        }
    }

    pub fn set_case_sensitive(&mut self, id: usize, on: bool, session: &Session) {
        if self.candidate(id).is_none_or(|c| c.case_sensitive == on) {
            return;
        }
        self.checkpoint(Action::Case);
        self.with_analysis(session, |a| {
            a.set_case_sensitive(id, on);
        });
    }

    /// « Ne jamais masquer » : la ligne disparaît, la valeur rejoint la liste.
    pub fn never_anonymize(&mut self, id: usize, session: &Session) {
        let Some(value) = self.candidate(id).map(|c| c.value.clone()) else {
            return;
        };
        self.checkpoint(Action::RemoveValue);
        if !self.never.contains(&value) {
            self.never.push(value);
        }
        self.with_analysis(session, |a| {
            a.remove(id);
        });
    }

    /// Choisit la balise (`false`) ou la forme moins précise (`true`). Renvoie
    /// faux si la forme moins précise n'est pas possible pour cette ligne.
    pub fn set_generalized(&mut self, id: usize, on: bool, session: &Session) -> bool {
        if on && self.generalization_for(id).is_none() {
            return false;
        }
        if self.candidate(id).is_none() || self.generalized(id).is_some() == on {
            return self.candidate(id).is_some();
        }
        self.checkpoint(Action::Treatment);
        self.apply_generalized(id, on, session)
    }

    fn apply_generalized(&mut self, id: usize, on: bool, session: &Session) -> bool {
        let treatment = if on {
            match self.generalization_for(id) {
                Some(g) => Treatment::Generalize(g),
                None => return false,
            }
        } else {
            Treatment::Tag
        };
        let mut ok = false;
        self.with_analysis(session, |a| ok = a.set_treatment(id, treatment));
        ok
    }

    /// État de la case d'en-tête : (cochées, visibles).
    pub fn header_state(&self) -> (usize, usize) {
        let vis = self.visible();
        let checked = vis
            .iter()
            .filter(|id| self.candidate(**id).is_some_and(|c| c.selected))
            .count();
        (checked, vis.len())
    }

    /// Lignes affichées qui changeraient avec « Tout laisser visible »
    /// (`selected` faux) ou « Tout masquer ».
    pub fn visible_changes(&self, selected: bool) -> usize {
        self.visible()
            .iter()
            .filter(|id| self.candidate(**id).is_some_and(|c| c.selected != selected))
            .count()
    }

    /// « Tout laisser visible » : tout de suite pour quelques lignes ; au-delà
    /// de [`KEEP_ALL_CONFIRM_ABOVE`], une confirmation est demandée d'abord.
    pub fn ask_keep_all_visible(&mut self, session: &Session) {
        let n = self.visible_changes(false);
        if n > KEEP_ALL_CONFIRM_ABOVE {
            self.keep_all_confirm = Some(n);
        } else {
            self.set_all_visible(false, session);
        }
    }

    /// Coche ou décoche toutes les lignes affichées.
    pub fn set_all_visible(&mut self, selected: bool, session: &Session) {
        let vis = self.visible();
        let changes = vis
            .iter()
            .any(|id| self.candidate(*id).is_some_and(|c| c.selected != selected));
        if !changes {
            return;
        }
        self.checkpoint(if selected {
            Action::CheckAll
        } else {
            Action::UncheckAll
        });
        self.decided.extend(vis.iter().copied());
        if let Some(a) = self.analysis.as_mut() {
            for id in &vis {
                a.set_selected(*id, selected);
            }
        }
        self.refresh_preview_values(session, &vis);
    }

    pub fn selected_count(&self) -> usize {
        self.candidates().iter().filter(|c| c.selected).count()
    }

    /// Valeurs à décider : à confirmer et pas encore tranchées (la même
    /// notion que la file « À décider » du document, voir `is_undecided`).
    pub fn pending_confirmations(&self) -> usize {
        self.undecided_count()
    }

    /// « Confirmer » sur une ligne à décider : garde le choix tel qu'il est
    /// (masquée ou visible) et tranche la valeur, comme « Masquer » ou
    /// « Laisser visible » dans la file du document. La ligne quitte « À
    /// décider ». Annulable. Faux si la valeur n'était pas à décider.
    pub fn confirm(&mut self, id: usize, session: &Session) -> bool {
        if !self.is_undecided(id) {
            return false;
        }
        let Some(selected) = self.candidate(id).map(|c| c.selected) else {
            return false;
        };
        self.decide(id, selected, session)
    }

    /// Lignes affichées encore à décider.
    pub fn visible_undecided(&self) -> usize {
        self.visible()
            .iter()
            .filter(|id| self.is_undecided(**id))
            .count()
    }

    /// « Confirmer les choix affichés » : chaque ligne affichée encore à
    /// décider garde son choix et est tranchée, en une seule décision
    /// annulable. Renvoie le nombre de lignes confirmées.
    pub fn confirm_visible(&mut self) -> usize {
        let ids: Vec<usize> = self
            .visible()
            .into_iter()
            .filter(|id| self.is_undecided(*id))
            .collect();
        if ids.is_empty() {
            return 0;
        }
        self.checkpoint(Action::ConfirmAll);
        self.decided.extend(ids.iter().copied());
        if let Some(current) = self.review.current
            && ids.contains(&current)
        {
            self.advance_after(current);
        }
        ids.len()
    }

    /// Ajoute le terme saisi ; renvoie l'identifiant de la ligne.
    pub fn add_manual(&mut self, session: &Session) -> Result<usize, ManualTermError> {
        let term = self.manual_term.trim().to_owned();
        let kind = self.manual_kind;
        let mut id = None;
        if !term.is_empty() && self.analysis.is_some() {
            self.checkpoint(Action::AddValue);
            self.with_analysis(session, |a| id = a.add_manual(kind, &term));
        }
        let r = id.ok_or(ManualTermError::Empty);
        if r.is_ok() {
            self.manual_term.clear();
            let fam = kind.family();
            if !self.family_filter.is_empty() && !self.family_filter.contains(&fam) {
                self.family_filter.push(fam);
            }
            // La valeur ajoutée est masquée : elle doit se voir dans la liste.
            let shown = id
                .and_then(|i| self.candidate(i))
                .is_none_or(|c| self.state_admits(c));
            if !shown {
                self.state_filter = StateFilters::default();
            }
            // Une valeur ajoutée à la main n'a pas de colonne.
            self.column_filter = None;
        }
        self.manual_error = r.err();
        r
    }

    /// Zone tracée à la main sur une image.
    pub fn add_mask(&mut self, file: &str, media: &str, rect: PixelRect) {
        if self.masks.of_image(file, media).contains(&rect) {
            return;
        }
        self.checkpoint(Action::AddZone);
        self.masks.add(file, media, rect);
    }

    /// Retire la `index`-ième zone d'une image.
    pub fn remove_mask(&mut self, file: &str, media: &str, index: usize) {
        if index >= self.masks.of_image(file, media).len() {
            return;
        }
        self.checkpoint(Action::RemoveZone);
        self.masks.remove(file, media, index);
    }

    /// Retire toutes les zones d'une image.
    pub fn clear_image_masks(&mut self, file: &str, media: &str) {
        if self.masks.of_image(file, media).is_empty() {
            return;
        }
        self.checkpoint(Action::RemoveZone);
        self.masks.clear_image(file, media);
    }

    // --- Envoi ---------------------------------------------------------------

    /// Clé existante ouverte (ou erreur d'ouverture).
    pub fn existing_opened(&mut self, result: Result<Session, String>) {
        self.busy = None;
        match result {
            Ok(session) => {
                let name = self
                    .protect
                    .existing_path
                    .as_deref()
                    .map(crate::ui::service::file_name)
                    .unwrap_or_default();
                self.protect.existing = Some(ExistingTable {
                    name,
                    entries: session.entities.len(),
                    session,
                });
                self.protect.existing_error = None;
            }
            Err(msg) => {
                self.protect.existing = None;
                self.protect.existing_error = Some(msg);
            }
        }
    }

    /// Nom de la prochaine clé, avec le nom donné au dossier s'il y en a un.
    pub fn key_file(&self) -> Option<String> {
        let folder = match self.protect.mode {
            ProtectMode::NewPassword => self.protect.folder_name.as_str(),
            _ => "",
        };
        self.key_name
            .as_deref()
            .map(|base| crate::ui::service::named_key_file(base, folder))
    }

    /// Envoyer → traitement : prend l'analyse et les documents pour le fil de travail.
    pub fn begin_anonymize(&mut self) -> Result<AnonymizeJob, StepError> {
        let r = if self.busy.is_some() {
            Err(StepError::Busy)
        } else if self.analysis.is_none() {
            Err(StepError::NotAnalyzed)
        } else if self.selected_count() == 0 {
            Err(StepError::NothingSelected)
        } else if !self.protect.can_proceed() {
            Err(StepError::PasswordNotReady)
        } else if self.out_dir.is_none() {
            Err(StepError::NoOutputDir)
        } else if self.key_dir_missing() {
            Err(StepError::NoKeyDir)
        } else {
            match (self.analysis.take(), self.out_dir.clone()) {
                (Some(analysis), Some(out_dir)) => {
                    self.busy = Some(Busy::Anonymizing);
                    let key = KeyPlan {
                        dir: self.key_dir.clone().unwrap_or_default(),
                        name: self
                            .key_file()
                            .unwrap_or_else(|| key_file_name(&local_now())),
                        keep_months: self.protect.keep_months,
                        remember: self.protect.remember,
                    };
                    Ok(AnonymizeJob {
                        inputs: std::mem::take(&mut self.inputs),
                        analysis,
                        never: self.all_never(),
                        masks: self.masks.masks.clone(),
                        plan: SendPlan::new(self.protect.protection(), out_dir, key),
                        session: self
                            .protect
                            .existing
                            .as_ref()
                            .filter(|_| self.protect.mode == ProtectMode::ExistingTable)
                            .map(|e| e.session.clone()),
                    })
                }
                _ => Err(StepError::NotAnalyzed),
            }
        };
        self.error = r.as_ref().err().copied();
        r
    }

    /// Résultat du masquage : l'analyse et les documents reviennent (texte
    /// d'un fichier bloqué, nouvel envoi après une autre décision).
    pub fn anonymize_done(
        &mut self,
        report: BatchReport,
        inputs: Vec<InputFile>,
        analysis: Analysis,
    ) {
        self.busy = None;
        self.inputs = inputs;
        self.analysis = Some(analysis);
        let generated = self.protect.uses_generated();
        let lost = (generated && matches!(report.remembered, Some(Err(_))))
            .then(|| self.protect.password.clone());
        self.protect.clear_secrets();
        self.protect.sent_generated = generated;
        self.protect.to_write_down = lost;
        // Le prochain envoi aura sa propre clé, à son heure.
        self.key_name = None;
        self.report = Some(report);
    }

    /// Recommence (les documents sont oubliés). Les listes « toujours masquer »
    /// et « ne jamais masquer » sont gardées (elles sont conservées d'une
    /// session à l'autre par la bibliothèque de termes, ou durent jusqu'à la
    /// fermeture de l'application) ; le dossier des clés aussi.
    pub fn reset(&mut self) {
        let always = std::mem::take(&mut self.always);
        let never = std::mem::take(&mut self.never);
        let shared_always = std::mem::take(&mut self.shared_always);
        let shared_never = std::mem::take(&mut self.shared_never);
        let key_dir = self.key_dir.take();
        let session_only = self.terms_session_only;
        *self = Self::default();
        self.always = always;
        self.never = never;
        self.shared_always = shared_always;
        self.shared_never = shared_never;
        self.key_dir = key_dir;
        self.terms_session_only = session_only;
    }

    /// Document d'entrée par nom (export du texte d'un fichier bloqué).
    pub fn input(&self, name: &str) -> Option<&InputFile> {
        self.inputs.iter().find(|i| i.name == name)
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::bilan::says_anonymous;
    use super::*;
    use anon_engine::{Engine, NoProgress};

    /// Moteur des tests (construit une fois).
    pub(crate) fn engine() -> &'static Engine {
        static ENGINE: std::sync::OnceLock<Engine> = std::sync::OnceLock::new();
        ENGINE.get_or_init(Engine::standard)
    }

    const LETTRE: &str = "Madame Hélène Kaloï, 44 ans, a rencontré Pierre Garnier.\n\
        Contact : helene.kaloi@example.com.\nNautilus Pacifique SARL";

    fn entry(name: &str) -> FileEntry {
        FileEntry::new(PathBuf::from("C:/dossier").join(name), Some(10))
    }

    /// État en vérification sur un vrai texte analysé par le moteur.
    fn reviewed() -> (AnonymizeState, Session) {
        let engine = Engine::standard();
        let mut s = AnonymizeState::default();
        s.add_files([entry("lettre.txt")], &["txt"]);
        let job = s.begin_analysis();
        assert!(job.is_ok());
        let input = InputFile::new("lettre.txt", LETTRE.as_bytes().to_vec());
        let session = Session::new();
        let analysis = engine.analyze(
            std::slice::from_ref(&input),
            &s.analyze_options(),
            &session,
            &NoProgress,
        );
        assert!(s.analysis_done(vec![input], Vec::new(), analysis, &session));
        (s, session)
    }

    #[test]
    fn unsupported_files_are_rejected_with_reason() {
        let mut s = AnonymizeState::default();
        s.add_files(
            [
                entry("a.docx"),
                entry("a.docx"),
                entry("vieux.doc"),
                entry("b.gsheet"),
            ],
            &["docx", "txt"],
        );
        assert_eq!(s.files.len(), 1);
        assert_eq!(s.rejected.len(), 2);
        assert!(s.rejected[0].reason.contains("réenregistrez"));
        assert_eq!(
            s.out_dir,
            Some(PathBuf::from("C:/dossier").join(super::super::files::OUTPUT_DIR_NAME))
        );
        s.remove_file(0);
        assert_eq!(s.begin_analysis(), Err(StepError::NoFiles));
    }

    #[test]
    fn tool_outputs_are_never_added() {
        let mut s = AnonymizeState::default();
        let r = s.add_files(
            [
                entry("contrat_anonymise.docx"),
                entry("notes_anonymise_2.txt"),
                entry("table_anonymiseur.anonmap"),
                entry("notes_restaure.txt"),
                entry("contrat.docx"),
            ],
            &["docx", "txt"],
        );
        assert_eq!(r.added, 1);
        assert_eq!(r.outputs, 3, "la clé est comptée à part");
        assert_eq!(r.refused, 0, "une sortie n'est pas un refus");
        assert!(s.rejected.is_empty());
        assert_eq!(s.files.len(), 1);
        assert_eq!(s.files[0].name, "contrat.docx");
        assert_eq!(
            r.map,
            Some(PathBuf::from("C:/dossier/table_anonymiseur.anonmap"))
        );
        assert!(
            r.outputs_message()
                .is_some_and(|m| m.starts_with("3 fichiers déjà masqués ignorés"))
        );
        let one = AddReport {
            outputs: 1,
            ..Default::default()
        };
        assert!(
            one.outputs_message()
                .is_some_and(|m| m.starts_with("1 fichier déjà masqué ignoré"))
        );
        assert_eq!(AddReport::default().outputs_message(), None);
    }

    #[test]
    fn analysis_is_always_renforce() {
        let s = AnonymizeState::default();
        assert_eq!(s.analyze_options().detect.profile, Profile::Renforce);
        let (s, _) = reviewed();
        assert!(
            s.visible()
                .iter()
                .any(|id| s.candidate(*id).is_some_and(|c| c.kind == EntityKind::Age)),
            "les indices sont cherchés"
        );
    }

    #[test]
    fn analysis_gives_previews() {
        let (s, _) = reviewed();
        assert!(s.analysis.is_some());
        assert!(s.busy.is_none());
        assert!(!s.visible().is_empty());
        assert!(!s.tag_preview.is_empty());
        assert!(s.selected_count() > 0);
    }

    #[test]
    fn failed_file_leaves_nothing_to_review() {
        let engine = Engine::standard();
        let mut s = AnonymizeState::default();
        s.add_files([entry("vide.txt")], &[]);
        let _ = s.begin_analysis();
        let input = InputFile::new("vide.txt", Vec::new());
        let a = engine.analyze(
            std::slice::from_ref(&input),
            &s.analyze_options(),
            &Session::new(),
            &NoProgress,
        );
        assert!(!s.analysis_done(vec![input], Vec::new(), a, &Session::new()));
        assert!(s.analysis.is_none());
        assert!(s.files.is_empty());
        assert_eq!(s.rejected.len(), 1);
        assert!(s.rejected[0].reason.starts_with("Le fichier est vide"));
    }

    #[test]
    fn pasted_text_is_a_document_of_the_folder() {
        let engine = Engine::standard();
        let mut s = AnonymizeState::default();
        assert_eq!(s.add_pasted("  \n "), Err(PasteError::Empty));
        assert_eq!(s.add_pasted(LETTRE).as_deref(), Ok("texte-colle-1.txt"));
        assert_eq!(s.documents(), 1);
        assert_eq!(s.out_dir, None, "aucun dossier deviné pour un texte collé");
        assert!(!format!("{:?}", s.pasted).contains("Kaloï"));
        let job = s.begin_analysis();
        assert!(job.as_ref().is_ok_and(|j| j.paths.is_empty()));
        let Ok(job) = job else { return };
        assert_eq!(job.texts[0].name, "texte-colle-1.txt");
        let session = Session::new();
        let a = engine.analyze(&job.texts, &s.analyze_options(), &session, &NoProgress);
        assert!(s.analysis_done(job.texts, Vec::new(), a, &session));
        assert!(s.selected_count() > 0);
        assert_eq!(s.document_names(), ["texte-colle-1.txt"]);
        assert_eq!(
            s.add_pasted("Autre texte").as_deref(),
            Ok("texte-colle-2.txt")
        );
        assert_eq!(
            s.protect_blocker(),
            Some("Choisissez un mot de passe pour la clé de restauration.")
        );
    }

    #[test]
    fn row_operations() {
        let (mut s, session) = reviewed();
        let ids = s.visible();
        let first = ids[0];
        let before = s.candidate(first).map(|c| c.selected);
        s.toggle(first, &session);
        assert_eq!(s.candidate(first).map(|c| c.selected), before.map(|b| !b));
        s.set_kind(first, EntityKind::Matricule, &session);
        assert_eq!(
            s.candidate(first).map(|c| c.kind),
            Some(EntityKind::Matricule)
        );
        s.set_case_sensitive(first, true, &session);
        assert_eq!(s.candidate(first).map(|c| c.case_sensitive), Some(true));
        let value = s
            .candidate(first)
            .map(|c| c.value.clone())
            .unwrap_or_default();
        s.never_anonymize(first, &session);
        assert!(s.candidate(first).is_none());
        assert!(s.never.contains(&value));
        assert!(s.analyze_options().never.contains(&value));
    }

    #[test]
    fn every_decision_can_be_undone_and_redone() {
        let (mut s, session) = reviewed();
        let original = s.decisions();
        let first = s.visible()[0];
        let value = s.candidate(first).map(|c| c.value.clone()).unwrap();
        let toggled = if s.candidate(first).unwrap().selected {
            Action::Uncheck
        } else {
            Action::Check
        };
        assert!(!s.can_undo() && !s.can_redo());

        let case = !s.candidate(first).unwrap().case_sensitive;
        s.toggle(first, &session);
        s.set_kind(first, EntityKind::Matricule, &session);
        s.set_case_sensitive(first, case, &session);
        s.manual_term = "Projet Corail".into();
        s.manual_kind = EntityKind::Autre;
        let added = s.add_manual(&session).unwrap();
        s.never_anonymize(first, &session);
        s.add_mask(
            "a.png",
            "image",
            PixelRect {
                x: 0,
                y: 0,
                w: 9,
                h: 9,
            },
        );
        assert_eq!(s.history.len(), 6);
        assert!(s.never.contains(&value));

        // Annuler pas à pas, dans l'ordre inverse.
        let mut undone = Vec::new();
        while let Some(a) = s.undo(engine(), &session) {
            undone.push(a);
        }
        assert_eq!(
            undone,
            [
                Action::AddZone,
                Action::RemoveValue,
                Action::AddValue,
                Action::Case,
                Action::Kind,
                toggled,
            ]
        );
        assert_eq!(s.decisions(), original, "état d'origine retrouvé");
        assert!(s.candidate(added).is_none());
        assert!(!s.never.contains(&value));
        assert!(s.masks.is_empty());

        // Tout rétablir.
        while s.redo(engine(), &session).is_some() {}
        assert!(s.candidate(first).is_none(), "retirée de nouveau");
        assert!(s.candidate(added).is_some_and(|c| c.selected));
        assert_eq!(s.masks.len(), 1);
        assert!(!s.can_redo());
    }

    #[test]
    fn treatment_and_bulk_decisions_are_undoable() {
        let (mut s, session) = reviewed();
        let age = s
            .visible()
            .into_iter()
            .find(|id| s.candidate(*id).is_some_and(|c| c.kind == EntityKind::Age))
            .unwrap();
        assert!(s.set_generalized(age, true, &session));
        assert_eq!(s.generalized(age), Some("40-49 ans"));
        assert_eq!(s.undo(engine(), &session), Some(Action::Treatment));
        assert_eq!(s.generalized(age), None);
        let checked = s.selected_count();
        s.set_all_visible(false, &session);
        assert_eq!(s.selected_count(), 0);
        // Sans changement, rien n'est retenu.
        s.set_all_visible(false, &session);
        assert_eq!(s.history.next_undo(), Some(Action::UncheckAll));
        assert_eq!(s.undo(engine(), &session), Some(Action::UncheckAll));
        assert_eq!(s.selected_count(), checked);
        assert_eq!(s.redo(engine(), &session), Some(Action::UncheckAll));
        assert_eq!(s.selected_count(), 0);
    }

    #[test]
    fn a_decision_after_writing_invalidates_the_report() {
        let (mut s, session) = reviewed();
        s.report = Some(BatchReport::default());
        let first = s.visible()[0];
        s.toggle(first, &session);
        assert!(s.report.is_none(), "l'envoi est à refaire");
    }

    #[test]
    fn a_new_analysis_clears_the_history() {
        let (mut s, session) = reviewed();
        let first = s.visible()[0];
        s.toggle(first, &session);
        assert!(s.can_undo());
        let job = s.begin_analysis().unwrap();
        assert!(!s.can_undo(), "pas d'annulation pendant l'analyse");
        let input = InputFile::new("lettre.txt", LETTRE.as_bytes().to_vec());
        let a = Engine::standard().analyze(
            std::slice::from_ref(&input),
            &s.analyze_options(),
            &session,
            &NoProgress,
        );
        assert_eq!(job.paths.len(), 1);
        s.analysis_done(vec![input], Vec::new(), a, &session);
        assert!(!s.can_undo());
    }

    #[test]
    fn family_filter_and_header() {
        let (mut s, session) = reviewed();
        let all = s.visible().len();
        s.toggle_family(Family::Contacts);
        let contacts = s.visible();
        assert!(!contacts.is_empty() && contacts.len() < all);
        assert_eq!(contacts.len(), s.count_by_family(Family::Contacts));
        s.set_all_visible(false, &session);
        assert_eq!(s.header_state().0, 0);
        s.clear_filter();
        assert!(
            s.header_state().0 > 0,
            "les autres familles restent cochées"
        );
        assert_eq!(s.visible().len(), all);
    }

    #[test]
    fn manual_terms() {
        let (mut s, session) = reviewed();
        assert_eq!(s.add_manual(&session), Err(ManualTermError::Empty));
        s.manual_term = "Nautilus".into();
        s.manual_kind = EntityKind::Societe;
        s.toggle_family(Family::Personnes);
        let id = s.add_manual(&session);
        assert!(id.is_ok());
        if let Ok(id) = id {
            assert!(s.visible().contains(&id), "visible malgré le filtre");
            assert!(s.tag_preview.contains_key(&id));
        }
        assert!(s.manual_term.is_empty());
    }

    #[test]
    fn protect_rules() {
        let mut p = ProtectState::default();
        assert!(!p.can_proceed());
        p.password = "court".into();
        assert_eq!(p.password_issue(), Some(PasswordIssue::TooWeak));
        // Dix caractères et deux sortes de caractères ne suffisent plus.
        for weak in ["Motdepasse", "Azerty1234"] {
            p.password = weak.into();
            p.confirm = weak.into();
            assert_eq!(p.password_issue(), Some(PasswordIssue::TooWeak), "{weak}");
            assert!(!p.can_proceed(), "{weak}");
        }
        p.confirm.clear();
        p.password = "Cheval-Agrafe-Batterie-47".into();
        assert_eq!(p.password_issue(), None);
        p.confirm = "Cheval".into();
        assert_eq!(p.confirm_issue(), Some(PasswordIssue::Mismatch));
        assert!(!p.can_proceed());
        p.confirm = p.password.clone();
        assert!(p.can_proceed());
        p.mode = ProtectMode::ExistingTable;
        assert!(!p.can_proceed(), "clé non ouverte");
        p.existing = Some(ExistingTable {
            name: "t.anonmap".into(),
            session: Session::new(),
            entries: 0,
        });
        assert!(p.can_proceed());
        p.mode = ProtectMode::Irreversible;
        assert_eq!(p.protection(), Protection::Irreversible);
        p.clear_secrets();
        assert!(p.password.is_empty() && p.existing.is_none());
    }

    #[test]
    fn goal_sets_the_protection() {
        let mut s = AnonymizeState::default();
        s.protect.password = "x".into();
        s.apply_goal(Goal::Anonymize);
        assert_eq!(s.protect.mode, ProtectMode::Irreversible);
        assert!(s.protect.password.is_empty());
        assert_eq!(s.protect.blocker(), None, "aucun mot de passe demandé");
        s.apply_goal(Goal::Mask);
        assert_eq!(s.protect.mode, ProtectMode::NewPassword);
        s.protect.mode = ProtectMode::ExistingTable;
        s.apply_goal(Goal::Mask);
        assert_eq!(s.protect.mode, ProtectMode::ExistingTable, "choix gardé");
    }

    #[test]
    fn anonymize_job_round_trip() {
        let (mut s, _) = reviewed();
        assert_eq!(s.begin_anonymize().err(), Some(StepError::PasswordNotReady));
        s.apply_goal(Goal::Anonymize);
        let job = s.begin_anonymize();
        assert!(job.is_ok());
        assert_eq!(s.busy, Some(Busy::Anonymizing));
        assert!(s.analysis.is_none());
        assert_eq!(s.begin_anonymize().err(), Some(StepError::Busy));
        if let Ok(job) = job {
            assert_eq!(
                job.plan.out_dir,
                PathBuf::from("C:/dossier").join(super::super::files::OUTPUT_DIR_NAME)
            );
            assert_eq!(job.plan.protection, Protection::Irreversible);
            s.anonymize_done(BatchReport::default(), job.inputs, job.analysis);
        }
        assert!(s.report.is_some());
        assert!(s.analysis.is_some());
        s.reset();
        assert!(s.analysis.is_none() && s.files.is_empty());
    }

    #[test]
    fn always_list() {
        let mut s = AnonymizeState::default();
        s.add_files([entry("lettre.txt")], &["txt"]);
        assert_eq!(s.add_always(), Err(ManualTermError::Empty));
        s.always_term = "  Nautilus ".into();
        s.always_kind = EntityKind::Societe;
        assert_eq!(s.add_always(), Ok(None), "pas d'analyse à relancer");
        assert!(s.always_term.is_empty());
        s.always_term = "nautilus".into();
        assert_eq!(s.add_always(), Err(ManualTermError::AlreadyListed));
        assert_eq!(s.always_error, Some(ManualTermError::AlreadyListed));
        assert_eq!(
            s.analyze_options().always,
            vec![("Nautilus".to_owned(), EntityKind::Societe)]
        );
        // Gardée par « Fermer le dossier », comme la liste « ne jamais masquer » :
        // jusqu'à la fermeture de l'application.
        s.never.push("Corail".into());
        s.reset();
        assert_eq!(s.always.len(), 1);
        assert_eq!(s.never, vec!["Corail".to_owned()]);
        assert_eq!(s.analyze_options().never, vec!["Corail".to_owned()]);
    }

    #[test]
    fn always_list_relaunches_the_analysis() {
        let (mut s, _) = reviewed();
        s.always_term = "Pacifique".into();
        s.always_kind = EntityKind::Societe;
        let job = s.add_always();
        assert_eq!(job.map(|j| j.map(|j| j.paths.len())), Ok(Some(1)));
        assert_eq!(s.busy, Some(Busy::Analyzing));
        s.busy = None;
        assert_eq!(s.remove_always(5), None);
        assert_eq!(s.remove_always(0).map(|j| j.paths.len()), Some(1));
        assert!(s.always.is_empty());
    }

    /// Panneau de la bibliothèque de termes : retirer une valeur de « Ne jamais
    /// masquer » relance l'analyse ; remplacer les listes aussi, mais seulement
    /// si elles changent.
    #[test]
    fn never_list_and_replaced_lists_relaunch_the_analysis() {
        let (mut s, _) = reviewed();
        s.never = vec!["Corail".into(), "Lagon".into()];
        assert_eq!(s.remove_never(5), None);
        assert_eq!(s.remove_never(0).map(|j| j.paths.len()), Some(1));
        assert_eq!(s.never, vec!["Lagon".to_owned()]);
        s.busy = None;
        // Mêmes listes : rien à relancer.
        assert!(s.set_term_lists(Vec::new(), vec!["Lagon".into()]).is_none());
        assert_eq!(s.busy, None);
        let job = s.set_term_lists(
            vec![("Nautilus".into(), EntityKind::Societe)],
            vec!["Lagon".into()],
        );
        assert_eq!(job.map(|j| j.paths.len()), Some(1));
        assert_eq!(s.always, vec![("Nautilus".to_owned(), EntityKind::Societe)]);
        // Sans analyse affichée, les listes changent sans rien relancer.
        let mut fresh = AnonymizeState::default();
        assert!(
            fresh
                .set_term_lists(Vec::new(), vec!["Merci".into()])
                .is_none()
        );
        assert_eq!(fresh.never, vec!["Merci".to_owned()]);
    }

    #[test]
    fn less_precise_values() {
        let (mut s, session) = reviewed();
        let age = s
            .visible()
            .into_iter()
            .find(|id| s.candidate(*id).is_some_and(|c| c.kind == EntityKind::Age));
        let Some(age) = age else {
            panic!("âge non détecté");
        };
        assert_eq!(s.generalization_for(age).as_deref(), Some("40-49 ans"));
        assert_eq!(s.generalized(age), None);
        assert!(s.set_generalized(age, true, &session));
        assert_eq!(s.generalized(age), Some("40-49 ans"));
        assert_eq!(s.generalized_count(), 1);
        // Un type non chiffré abandonne la forme moins précise.
        s.set_kind(age, EntityKind::Matricule, &session);
        assert_eq!(s.generalized(age), None);
        assert!(!s.set_generalized(age, true, &session));
        // Une personne ne se rend pas moins précise.
        let person = s.visible().into_iter().find(|id| {
            s.candidate(*id)
                .is_some_and(|c| c.kind == EntityKind::Personne)
        });
        assert_eq!(person.and_then(|p| s.generalization_for(p)), None);
    }

    #[test]
    fn text_files_have_no_images() {
        let (s, _) = reviewed();
        assert!(s.images().is_empty());
        assert!(s.auto_zones(0).is_empty());
    }

    #[test]
    fn search_sort_and_summary() {
        let (mut s, session) = reviewed();
        let all = s.visible().len();
        s.search = "KALOÏ".into();
        let found = s.visible();
        assert!(!found.is_empty() && found.len() < all);
        // Sans accents : « KALOÏ » trouve aussi l'email « helene.kaloi@… ».
        assert!(found.iter().all(|id| s.candidate(*id).is_some_and(|c| {
            fold(&c.value).contains("kaloi") || fold(&c.context).contains("kaloi")
        })));
        assert!(
            found
                .iter()
                .any(|id| s.candidate(*id).is_some_and(|c| c.value.contains("kaloi@")))
        );
        // Cocher ou décocher : seulement les lignes affichées.
        s.set_all_visible(false, &session);
        s.search.clear();
        assert_eq!(s.selected_count(), all - found.len());
        s.set_all_visible(true, &session);

        s.toggle_sort(SortKey::Value);
        let values: Vec<String> = s
            .visible()
            .iter()
            .filter_map(|id| s.candidate(*id).map(|c| fold(&c.value)))
            .collect();
        let mut sorted = values.clone();
        sorted.sort();
        assert_eq!(values, sorted);
        s.toggle_sort(SortKey::Value);
        assert_eq!(s.sort.map(|x| x.ascending), Some(false));
        s.toggle_sort(SortKey::Occurrences);
        let occ: Vec<usize> = s
            .visible()
            .iter()
            .filter_map(|id| s.candidate(*id).map(|c| c.occurrences))
            .collect();
        assert!(
            occ.windows(2).all(|w| w[0] >= w[1]),
            "plus fréquentes d'abord"
        );

        // Le résumé de la barre d'action : à vérifier, puis masquées ; jamais
        // un mot du bilan.
        let summary = s.review_summary();
        let masked = s.selected_count();
        assert!(masked > 1, "{summary}");
        let pending = s.undecided_count();
        let expected = match pending {
            0 => format!("Tout est vérifié · {masked} valeurs masquées"),
            1 => format!("1 valeur à vérifier · {masked} masquées"),
            n => format!("{n} valeurs à vérifier · {masked} masquées"),
        };
        assert_eq!(summary, expected);
        assert!(!summary.contains("Bilan"));
    }

    /// Dossier où trois valeurs sont dans trois états : une à décider, une
    /// masquée, une laissée visible. Les autres gardent leur état d'origine.
    fn in_three_states() -> (AnonymizeState, Session, [usize; 3]) {
        let (mut s, session) = reviewed();
        let ids: Vec<usize> = s.candidates().iter().map(|c| c.id).collect();
        assert!(ids.len() >= 3, "{ids:?}");
        let (pending, masked, kept) = (ids[0], ids[1], ids[2]);
        if let Some(a) = s.analysis.as_mut() {
            for c in a.candidates.iter_mut() {
                if c.id == pending {
                    c.ambiguous = true;
                    c.left_visible = false;
                    c.selected = true;
                } else if c.id == masked {
                    c.ambiguous = false;
                    c.confidence = 1.0;
                    c.selected = true;
                } else if c.id == kept {
                    c.ambiguous = false;
                    c.confidence = 1.0;
                    c.selected = false;
                }
            }
        }
        s.decided.clear();
        (s, session, [pending, masked, kept])
    }

    #[test]
    fn states_are_exclusive_and_add_up() {
        let (s, _, [pending, masked, kept]) = in_three_states();
        let of = |id: usize| s.candidate(id).map(|c| s.row_state(c));
        assert_eq!(of(pending), Some(RowState::Pending), "à décider d'abord");
        assert_eq!(of(masked), Some(RowState::Masked));
        assert_eq!(of(kept), Some(RowState::Kept));
        let n = s.state_counts();
        assert_eq!(n.all, s.candidates().len());
        // « Masquées » et « Visibles » se partagent « Toutes ».
        assert_eq!(n.masked + n.kept, n.all);
        assert!(n.pending >= 1 && n.masked >= 1 && n.kept >= 1, "{n:?}");
        // La même notion que la file « À décider » du document.
        assert_eq!(n.pending, s.undecided_count());
        // Sans autre filtre, chaque puce montre autant de lignes que son nombre.
        let mut t = s;
        for f in StateFilter::CHOICES {
            t.set_state_filter(f);
            assert_eq!(t.visible().len(), n.of(f), "{f:?}");
        }
    }

    #[test]
    fn the_state_filter_lists_only_its_rows() {
        let (mut s, session, [pending, masked, kept]) = in_three_states();
        assert!(!s.state_filter.any());
        let all = s.visible();
        let selected = |s: &AnonymizeState, id: usize| s.candidate(id).is_some_and(|c| c.selected);
        s.set_state_filter(StateFilter::Pending);
        let v = s.visible();
        assert!(v.contains(&pending) && !v.contains(&masked) && !v.contains(&kept));
        // « Masquées » et « Visibles » comptent aussi les valeurs à décider,
        // selon leur choix par défaut.
        s.set_state_filter(StateFilter::Masked);
        let v = s.visible();
        assert!(v.contains(&masked) && !v.contains(&kept));
        assert_eq!(v.contains(&pending), selected(&s, pending));
        s.set_state_filter(StateFilter::Kept);
        let v = s.visible();
        assert!(v.contains(&kept) && !v.contains(&masked));
        assert_eq!(v.contains(&pending), !selected(&s, pending));
        // « Masquées » et « Visibles » recouvrent le tableau sans se chevaucher.
        let mut union: Vec<usize> = [StateFilter::Masked, StateFilter::Kept]
            .iter()
            .flat_map(|f| {
                s.set_state_filter(*f);
                s.visible()
            })
            .collect();
        union.sort_unstable();
        let mut expected = all.clone();
        expected.sort_unstable();
        assert_eq!(union, expected);
        // Une décision fait passer la valeur d'une liste à l'autre.
        s.set_state_filter(StateFilter::Pending);
        s.set_selected(pending, false, &session);
        assert!(!s.visible().contains(&pending), "décidée : plus à décider");
        s.set_state_filter(StateFilter::Kept);
        assert!(s.visible().contains(&pending), "laissée visible");
        s.clear_all_filters();
        assert_eq!(s.visible().len(), all.len());
    }

    /// « À décider » s'allume avec « Masquées » ou « Visibles » : seules les
    /// valeurs à décider de ce choix restent, et les nombres suivent.
    #[test]
    fn pending_combines_with_masked_or_kept() {
        let (mut s, _, [a, b, c]) = three_pending();
        // a et c masquées par défaut, b laissée visible ; toutes à décider.
        s.toggle_state_filter(StateFilter::Pending);
        s.toggle_state_filter(StateFilter::Masked);
        assert!(s.state_filter.pending && s.state_filter.masked);
        assert_eq!(s.visible(), vec![a, c]);
        let n = s.state_counts();
        assert_eq!((n.pending, n.masked, n.kept), (3, 2, 1));
        // « Visibles » prend la place de « Masquées », « À décider » reste.
        s.toggle_state_filter(StateFilter::Kept);
        assert!(s.state_filter.pending && s.state_filter.kept && !s.state_filter.masked);
        assert_eq!(s.visible(), vec![b]);
        // Un second clic éteint la puce ; « Toutes » éteint tout.
        s.toggle_state_filter(StateFilter::Pending);
        assert!(!s.state_filter.pending && s.state_filter.kept);
        assert!(s.visible().contains(&b) && !s.visible().contains(&a));
        s.toggle_state_filter(StateFilter::All);
        assert!(!s.state_filter.any());
        assert!(s.state_filter.is_on(StateFilter::All));
    }

    #[test]
    fn the_state_filter_combines_with_the_family_filter() {
        let (mut s, _, _) = in_three_states();
        let fam_of = |s: &AnonymizeState, id: usize| s.candidate(id).map(|c| c.kind.family());
        let fam = s.candidates().first().map(|c| c.kind.family());
        let Some(fam) = fam else {
            panic!("aucune valeur");
        };
        for state in [StateFilter::Pending, StateFilter::Masked, StateFilter::Kept] {
            s.family_filter = vec![];
            s.set_state_filter(state);
            let before = s.state_counts();
            s.family_filter = vec![fam];
            let v = s.visible();
            assert!(v.iter().all(|id| fam_of(&s, *id) == Some(fam)));
            assert!(
                v.iter()
                    .all(|id| s.candidate(*id).is_some_and(|c| s.state_admits(c)))
            );
            let expected = s
                .candidates()
                .iter()
                .filter(|c| c.kind.family() == fam && s.state_admits(c))
                .count();
            assert_eq!(v.len(), expected, "{state:?}");
            // Les nombres ne dépendent pas du filtre de famille.
            assert_eq!(s.state_counts(), before);
        }
        assert_eq!(s.count_by_family(fam), {
            s.set_state_filter(StateFilter::Kept);
            s.count_by_family(fam)
        });
    }

    #[test]
    fn changing_the_state_filter_forgets_the_focused_row() {
        let (mut s, _, _) = in_three_states();
        s.focus_value = Some(2);
        s.set_state_filter(StateFilter::All);
        assert_eq!(s.focus_value, Some(2), "rien n'a changé");
        s.set_state_filter(StateFilter::Masked);
        assert_eq!(s.focus_value, None);
    }

    #[test]
    fn a_manual_term_is_not_hidden_by_the_state_filter() {
        let (mut s, session, _) = in_three_states();
        s.set_state_filter(StateFilter::Kept);
        s.manual_term = "Projet Corail".into();
        s.manual_kind = EntityKind::Autre;
        let id = s.add_manual(&session);
        let Ok(id) = id else {
            panic!("terme refusé");
        };
        assert!(s.visible().contains(&id));
        assert!(!s.state_filter.any());
    }

    #[test]
    fn next_pending_cycles() {
        let (mut s, _) = reviewed();
        let pending = s.pending_confirmations();
        if pending == 0 {
            assert_eq!(s.next_pending(None), None);
            return;
        }
        let first = s.focus_next_pending();
        assert!(first.is_some());
        let mut seen = vec![first];
        for _ in 0..pending {
            seen.push(s.focus_next_pending());
        }
        assert_eq!(seen.first(), seen.last(), "on revient au début");
        assert!(
            s.review_summary()
                .starts_with(&format!("{pending} valeurs à vérifier · "))
        );
    }

    /// Dossier où seules les trois premières valeurs sont à décider : `a`
    /// masquée et `b` laissée visible (des personnes), `c` masquée (un email).
    fn three_pending() -> (AnonymizeState, Session, [usize; 3]) {
        let (mut s, session) = reviewed();
        let ids: Vec<usize> = s.candidates().iter().map(|c| c.id).collect();
        assert!(ids.len() >= 4, "{ids:?}");
        let (a, b, c) = (ids[0], ids[1], ids[2]);
        if let Some(an) = s.analysis.as_mut() {
            for x in an.candidates.iter_mut() {
                let pending = [a, b, c].contains(&x.id);
                x.ambiguous = pending;
                x.left_visible = false;
                if !pending {
                    x.confidence = 1.0;
                }
                if x.id == a || x.id == b {
                    x.kind = EntityKind::Personne;
                } else if x.id == c {
                    x.kind = EntityKind::Email;
                }
                if pending {
                    x.selected = x.id != b;
                }
            }
        }
        s.decided.clear();
        s.sort = None;
        assert_eq!(s.undecided_count(), 3);
        assert_eq!(s.visible().get(..3), Some([a, b, c].as_slice()));
        (s, session, [a, b, c])
    }

    #[test]
    fn next_pending_skips_confirmed_values_and_keeps_its_place() {
        let (mut s, session, [a, b, c]) = three_pending();
        assert_eq!(s.pending_confirmations(), 3, "les valeurs à décider");
        s.set_state_filter(StateFilter::Pending);
        assert_eq!(s.focus_next_pending(), Some(a));
        assert_eq!(s.focus_value, Some(a));
        assert!(s.jump, "le tableau y défile");
        assert_eq!(s.focus_index(&s.visible()), Some(0));
        // « Confirmer » sur la ligne mise en avant : le choix reste, la valeur
        // quitte « À décider » (et le filtre).
        assert!(s.confirm(a, &session));
        assert!(!s.is_undecided(a));
        assert!(
            s.candidate(a).is_some_and(|x| x.selected),
            "toujours masquée"
        );
        assert!(!s.confirm(a, &session), "déjà confirmée");
        assert_eq!(s.pending_confirmations(), 2);
        assert!(!s.visible().contains(&a));
        assert_eq!(s.focus_index(&s.visible()), None, "plus affichée");
        // L'appui suivant va à la ligne d'après, pas au début.
        assert_eq!(s.focus_next_pending(), Some(b));
        assert!(s.confirm(b, &session));
        assert!(
            s.candidate(b).is_some_and(|x| !x.selected),
            "toujours visible"
        );
        assert_eq!(s.focus_next_pending(), Some(c));
        // En boucle : c reste la seule.
        assert_eq!(s.focus_next_pending(), Some(c));
        assert!(s.confirm(c, &session));
        assert_eq!(s.focus_next_pending(), None);
        assert!(!s.jump);
        // Chaque « Confirmer » s'annule.
        assert_eq!(s.undo(engine(), &session), Some(Action::Mask));
        assert!(s.is_undecided(c));
        assert_eq!(s.undo(engine(), &session), Some(Action::Keep));
        assert!(s.is_undecided(b));
    }

    #[test]
    fn confirming_the_shown_rows_is_one_undoable_decision() {
        let (mut s, session, [a, b, c]) = three_pending();
        let selected = |s: &AnonymizeState| -> Vec<bool> {
            [a, b, c]
                .iter()
                .map(|id| s.candidate(*id).is_some_and(|x| x.selected))
                .collect()
        };
        let before = selected(&s);
        // Seules les personnes affichées : l'email reste à décider.
        s.family_filter = vec![EntityKind::Personne.family()];
        assert_eq!(s.visible_undecided(), 2);
        let rev = s.revision;
        assert_eq!(s.confirm_visible(), 2);
        assert_ne!(s.revision, rev, "une décision");
        assert!(!s.is_undecided(a) && !s.is_undecided(b));
        assert!(s.is_undecided(c));
        assert_eq!(selected(&s), before, "chaque choix est gardé");
        assert_eq!(s.visible_undecided(), 0);
        assert_eq!(s.confirm_visible(), 0, "rien à confirmer");
        // Une seule annulation les remet à décider, et se rétablit.
        assert_eq!(s.undo(engine(), &session), Some(Action::ConfirmAll));
        assert!(s.is_undecided(a) && s.is_undecided(b));
        assert_eq!(s.redo(engine(), &session), Some(Action::ConfirmAll));
        assert!(!s.is_undecided(a) && !s.is_undecided(b));
        // La valeur courante de la file passe à la suivante à décider.
        s.clear_all_filters();
        s.sync_review(&session);
        s.review.current = Some(c);
        assert_eq!(s.confirm_visible(), 1);
        assert_eq!(s.review.current, None, "plus rien à décider");
    }

    #[test]
    fn showing_a_row_lifts_what_hides_it() {
        let (mut s, _, [a, _, c]) = three_pending();
        s.family_filter = vec![EntityKind::Personne.family()];
        s.show_row(a);
        assert_eq!(s.family_filter.len(), 1, "affichée : rien n'est levé");
        assert_eq!((s.focus_value, s.jump), (Some(a), true));
        s.show_row(c);
        assert!(s.family_filter.is_empty(), "le filtre la cachait");
        assert_eq!(s.focus_value, Some(c));
        assert!(s.visible().contains(&c));
    }

    #[test]
    fn disabled_actions_say_why() {
        let mut s = AnonymizeState::default();
        assert!(s.analyze_blocker().is_some());
        s.add_files([entry("a.txt")], &["txt"]);
        assert_eq!(s.analyze_blocker(), None);
        let mut p = ProtectState::default();
        assert_eq!(
            p.blocker(),
            Some("Choisissez un mot de passe pour la clé de restauration.")
        );
        p.password = "court".into();
        assert_eq!(p.blocker(), Some("Le mot de passe est trop faible."));
        p.password = "Cheval-Agrafe-Batterie-47".into();
        assert_eq!(p.blocker(), Some("Confirmez le mot de passe."));
        p.confirm = "Cheval".into();
        assert_eq!(p.blocker(), Some("Les deux mots de passe diffèrent."));
        p.confirm = p.password.clone();
        assert_eq!(p.blocker(), None);
        p.mode = ProtectMode::ExistingTable;
        assert_eq!(p.blocker(), Some("Choisissez la clé à reprendre."));
        p.existing_path = Some("t.anonmap".into());
        assert_eq!(p.blocker(), Some("Ouvrez d'abord la clé à reprendre."));
        p.mode = ProtectMode::Irreversible;
        assert_eq!(p.blocker(), None);
        let (mut r, session) = reviewed();
        r.protect = p;
        r.out_dir = None;
        assert_eq!(
            r.protect_blocker(),
            Some("Choisissez le dossier où enregistrer les fichiers.")
        );
        assert_eq!(r.review_blocker(), None);
        r.set_all_visible(false, &session);
        assert_eq!(
            r.review_blocker(),
            Some("Cochez au moins une valeur à masquer.")
        );
    }

    #[test]
    fn dropped_key_is_reported_not_added() {
        let mut s = AnonymizeState::default();
        let r = s.add_files([entry("table_anonymiseur.anonmap")], &["txt"]);
        assert_eq!(r.outputs, 0);
        assert_eq!(r.added, 0);
        assert!(r.map.is_some());
        assert!(s.files.is_empty());
    }

    // --- Bilan : évaluation, corrections, envoi -----------------------------

    /// Évalue le dossier comme le fil de travail.
    pub(crate) fn assess_now(s: &mut AnonymizeState, settings: AssessSettings) {
        if let Some(job) = s.begin_assessment(settings) {
            let mut a = job.analysis;
            let r = crate::ui::service::assess_folder(engine(), &mut a, &job.masks, &job.settings);
            s.assessment_done(job.revision, job.settings, r);
        }
    }

    /// Identifiant de la première valeur de ce type.
    fn first_of(s: &AnonymizeState, kind: EntityKind) -> usize {
        s.visible()
            .into_iter()
            .find(|id| s.candidate(*id).is_some_and(|c| c.kind == kind))
            .unwrap_or(usize::MAX)
    }

    #[test]
    fn a_fix_enters_the_history() {
        let (mut s, session) = reviewed();
        let person = first_of(&s, EntityKind::Personne);
        s.set_selected(person, false, &session);
        let settings = AssessSettings::default();
        assess_now(&mut s, settings);
        let assessed = s.assessment(&settings).cloned().unwrap();
        assert!(!assessed.assessment.is_anonymous());
        let fix = assessed
            .assessment
            .failures
            .iter()
            .flat_map(|f| f.fixes.iter())
            .find(|f| matches!(f, Fix::Mask { value_id } if *value_id == person))
            .cloned()
            .unwrap();
        let revision = s.revision;
        assert!(s.apply_fix(engine(), &fix, &session));
        assert_ne!(s.revision, revision, "l'évaluation est à refaire");
        assert!(s.assessment(&settings).is_none());
        assert!(s.candidate(person).is_some_and(|c| c.selected));
        assert!(s.decided.contains(&person), "la valeur quitte la file");
        assert_eq!(s.history.next_undo(), Some(Action::Fix));
        // Ctrl+Z, Ctrl+Maj+Z.
        assert_eq!(s.undo(engine(), &session), Some(Action::Fix));
        assert!(s.candidate(person).is_some_and(|c| !c.selected));
        assert_eq!(s.redo(engine(), &session), Some(Action::Fix));
        assert!(s.candidate(person).is_some_and(|c| c.selected));
        // Déjà appliquée : rien ne change, rien n'entre dans l'historique.
        assert!(!s.apply_fix(engine(), &fix, &session));
        assert_eq!(s.undo(engine(), &session), Some(Action::Fix));
        assert_eq!(s.undo(engine(), &session), Some(Action::Uncheck));
        assert!(s.candidate(person).is_some_and(|c| c.selected));
    }

    #[test]
    fn fix_all_is_undone_at_once() {
        let (mut s, session) = reviewed();
        // La personne et ses indices restés visibles : plusieurs échecs.
        for id in s.visible() {
            let visible = s
                .candidate(id)
                .is_some_and(|c| c.kind == EntityKind::Personne || c.kind.is_quasi_identifier());
            if visible {
                s.set_selected(id, false, &session);
            }
        }
        let settings = AssessSettings::default();
        assess_now(&mut s, settings);
        assert!(
            s.assessment(&settings)
                .is_some_and(|a| !a.assessment.is_anonymous())
        );
        let before = s.analysis.as_ref().map(|a| a.candidates.clone());
        let job = s.begin_fix_all(settings).unwrap();
        assert_eq!(s.busy, Some(Busy::Fixing));
        assert!(!s.can_undo(), "pas d'annulation pendant les corrections");
        assert_eq!(s.begin_fix_all(settings).err(), Some(StepError::Busy));
        let mut fixed = job.analysis;
        let (token, result) =
            crate::ui::service::fix_all_folder(engine(), &mut fixed, &job.masks, &job.settings);
        assert!(s.fix_all_done(fixed, token, job.settings, result, &session));
        assert!(s.busy.is_none());
        assert!(
            s.assessment(&settings).is_some(),
            "l'évaluation du résultat est gardée"
        );
        let after = s.analysis.as_ref().map(|a| a.candidates.clone());
        assert_ne!(after, before);
        assert_eq!(s.undo(engine(), &session), Some(Action::FixAll));
        assert_eq!(
            s.analysis.as_ref().map(|a| a.candidates.clone()),
            before,
            "une seule annulation"
        );
        assert_eq!(s.redo(engine(), &session), Some(Action::FixAll));
        assert_eq!(s.analysis.as_ref().map(|a| a.candidates.clone()), after);
    }

    #[test]
    fn a_new_recipient_asks_for_a_new_assessment() {
        let (mut s, _) = reviewed();
        let ai = s.bilan.settings(Goal::Mask, anon_core::Recipient::PublicAi);
        assert!(s.assessment(&ai).is_none());
        assess_now(&mut s, ai);
        assert!(s.assessment(&ai).is_some());
        assert!(s.begin_assessment(ai).is_none(), "déjà à jour");
        let publication = s
            .bilan
            .settings(Goal::Mask, anon_core::Recipient::Publication);
        assert!(s.assessment(&publication).is_none());
        assert!(s.begin_assessment(publication).is_some());
        assert!(
            s.begin_assessment(publication).is_none(),
            "déjà demandée, pas encore reçue"
        );
        // Une réponse de contexte change aussi les réglages.
        s.bilan.answers.published = Some(false);
        let contextual = s
            .bilan
            .settings(Goal::Mask, anon_core::Recipient::Publication);
        assert_ne!(contextual, publication);
        assert!(s.bilan.needs(s.revision, &contextual));
        // Une évaluation plus ancienne qui arrive en retard est ignorée.
        assess_now(&mut s, contextual);
        let latest = s.bilan.latest.as_ref().map(|a| a.revision);
        let old = crate::ui::service::FolderAssessment {
            assessment: s
                .bilan
                .latest
                .as_ref()
                .map(|a| a.assessment.clone())
                .unwrap(),
            tables: Vec::new(),
        };
        s.assessment_done(s.revision.wrapping_sub(1), ai, old);
        assert_eq!(s.bilan.latest.as_ref().map(|a| a.revision), latest);
    }

    #[test]
    fn sending_without_conclusion_needs_a_confirmation() {
        let (mut s, session) = reviewed();
        let person = first_of(&s, EntityKind::Personne);
        s.set_selected(person, false, &session);
        s.apply_goal(Goal::Anonymize);
        let settings = s
            .bilan
            .settings(Goal::Anonymize, anon_core::Recipient::PublicAi);
        assert_eq!(s.verdict_blocker(&settings), Some(ASSESSING));
        assess_now(&mut s, settings);
        assert_eq!(s.verdict_blocker(&settings), Some(CONFIRM_NEEDED));
        assert!(!says_anonymous(CONFIRM_NEEDED));
        s.protect.confirmed = true;
        assert_eq!(s.verdict_blocker(&settings), None);
        // Une décision de plus : la confirmation est à redonner.
        s.set_selected(person, true, &session);
        assert!(!s.protect.confirmed);
        // L'objectif « Masquer pour l'IA » n'est jamais bloqué par le verdict.
        let mask = s.bilan.settings(Goal::Mask, anon_core::Recipient::PublicAi);
        assert_eq!(s.verdict_blocker(&mask), None);
    }

    #[test]
    fn the_key_has_its_own_folder_name_and_duration() {
        let (mut s, _) = reviewed();
        s.protect.propose_passphrase();
        assert!(s.protect.uses_generated());
        assert_eq!(
            s.protect.blocker(),
            None,
            "phrase proposée : rien à confirmer"
        );
        assert_eq!(s.protect_blocker(), Some(NO_KEY_DIR));
        assert_eq!(s.begin_anonymize().err(), Some(StepError::NoKeyDir));
        let keys = PathBuf::from("C:/Documents/Anonymiseur/Clés");
        s.key_dir = Some(keys.clone());
        assert!(!s.key_beside_outputs());
        s.key_name = Some("dossier-16-11-2026-14h05.anonmap".into());
        s.protect.keep_months = 24;
        s.protect.remember = true;
        let phrase = s.protect.password.clone();
        let job = s.begin_anonymize().unwrap();
        assert_eq!(job.plan.key.dir, keys);
        assert_eq!(job.plan.key.name, "dossier-16-11-2026-14h05.anonmap");
        assert_eq!(job.plan.key.keep_months, 24);
        assert!(job.plan.key.remember);
        assert_eq!(job.plan.protection, Protection::Password(phrase));
        // Clé dans le dossier des fichiers produits : avertissement.
        let mut t = AnonymizeState::default();
        t.key_dir = Some(PathBuf::from("C:/d/Anonymisés"));
        t.out_dir = t.key_dir.clone();
        assert!(t.key_beside_outputs());
        t.apply_goal(Goal::Anonymize);
        assert!(!t.key_beside_outputs(), "sans clé, rien à signaler");
    }

    #[test]
    fn a_passphrase_is_proposed_and_can_be_replaced() {
        let mut p = ProtectState::default();
        assert_eq!(p.keep_months, 12, "conservation par défaut : 12 mois");
        p.propose_passphrase();
        let first = p.password.clone();
        assert!(first.split('-').count() > DEFAULT_PASSPHRASE_WORDS);
        assert!(is_acceptable(p.strength()));
        assert!(p.can_proceed());
        assert_eq!(p.password_issue(), None);
        assert!(
            !format!("{p:?}").contains(&first),
            "aucun secret dans Debug"
        );
        p.propose_passphrase();
        assert_ne!(p.password, first, "« Générer une autre »");
        // Modifiée à la main : confirmation exigée, comme un mot de passe choisi.
        p.password.push('x');
        assert!(!p.uses_generated());
        assert_eq!(p.blocker(), Some("Confirmez le mot de passe."));
        p.choose_own();
        assert!(p.password.is_empty() && p.generated.is_none());
        assert_eq!(
            p.blocker(),
            Some("Choisissez un mot de passe pour la clé de restauration.")
        );
    }

    #[test]
    fn the_password_is_remembered_by_default() {
        // Choix par défaut : « Retenir sur cet ordinateur », rien à noter.
        let mut p = ProtectState::default();
        assert!(p.remember, "défaut : retenir sur cet ordinateur");
        assert!(!p.noted);
        p.propose_passphrase();
        assert_eq!(p.blocker(), None);
        assert!(p.can_proceed());
        let (mut s, _) = reviewed();
        s.protect.propose_passphrase();
        s.key_dir = Some(PathBuf::from("C:/Documents/Anonymiseur/Clés"));
        s.key_name = Some("dossier-16-11-2026-14h05.anonmap".into());
        let job = s.begin_anonymize().unwrap();
        assert!(job.plan.key.remember, "le plan retient le mot de passe");
    }

    #[test]
    fn a_key_takes_the_name_of_the_folder_unless_it_is_reused() {
        let (mut s, _) = reviewed();
        s.protect.propose_passphrase();
        s.key_dir = Some(PathBuf::from("C:/Documents/Anonymiseur/Clés"));
        s.key_name = Some("dossier-16-11-2026-14h05.anonmap".into());
        s.protect.folder_name = " Contrats du printemps ".into();
        let name = "Contrats du printemps-16-11-2026-14h05.anonmap";
        assert_eq!(s.key_file().as_deref(), Some(name));
        // Une clé reprise garde son nom habituel : le champ n'est pas montré.
        s.protect.mode = ProtectMode::ExistingTable;
        assert_eq!(
            s.key_file().as_deref(),
            Some("dossier-16-11-2026-14h05.anonmap")
        );
        s.protect.mode = ProtectMode::NewPassword;
        let job = s.begin_anonymize().unwrap();
        assert_eq!(job.plan.key.name, name);
        assert!(!format!("{:?}", s.protect).contains("Contrats"));
    }

    #[test]
    fn a_proposed_passphrase_the_computer_cannot_remember_is_kept_to_be_noted() {
        let sent = |generated: bool, remembered: Result<(), String>| {
            let (mut s, _) = reviewed();
            s.key_dir = Some(PathBuf::from("C:/Documents/Anonymiseur/Clés"));
            if generated {
                s.protect.propose_passphrase();
            } else {
                s.protect.password = "Lagon-Vitrail-Boussole-42".into();
                s.protect.confirm = s.protect.password.clone();
            }
            let secret = s.protect.password.clone();
            let job = s.begin_anonymize().unwrap();
            let report = BatchReport {
                remembered: Some(remembered),
                ..BatchReport::default()
            };
            s.anonymize_done(report, job.inputs, job.analysis);
            assert!(s.protect.password.is_empty());
            assert_eq!(s.protect.sent_generated, generated);
            assert!(!format!("{:?}", s.protect).contains(&secret));
            (s, secret)
        };
        let failed = || Err("trousseau fermé".to_owned());
        let (mut s, secret) = sent(true, failed());
        assert_eq!(s.protect.to_write_down, Some(secret));
        // Le prochain envoi l'oublie.
        s.protect.propose_passphrase();
        assert_eq!(s.protect.to_write_down, None);
        // Retenue, ou choisie par l'utilisateur : rien à montrer.
        assert_eq!(sent(true, Ok(())).0.protect.to_write_down, None);
        assert_eq!(sent(false, failed()).0.protect.to_write_down, None);
        assert_eq!(secret_name(true), "phrase de passe");
        assert_eq!(secret_name(false), "mot de passe");
    }

    #[test]
    fn a_noted_passphrase_needs_its_checkbox() {
        let mut p = ProtectState::default();
        p.propose_passphrase();
        // « Noter la phrase de passe » : la case est exigée, avec son message.
        p.choose_remember(false);
        assert!(!p.remember && p.uses_generated());
        assert_eq!(p.blocker(), Some(NOTE_PASSPHRASE));
        assert_eq!(
            NOTE_PASSPHRASE,
            "Cochez « J'ai noté la phrase de passe » pour continuer."
        );
        assert!(!p.can_proceed());
        p.noted = true;
        assert_eq!(p.blocker(), None);
        assert!(p.can_proceed());
        // Une autre phrase doit être notée à nouveau.
        p.propose_passphrase();
        assert!(!p.noted);
        assert_eq!(p.blocker(), Some(NOTE_PASSPHRASE));
        // Retenir : plus rien à cocher, même case décochée.
        p.choose_remember(true);
        assert!(p.remember && !p.noted);
        assert_eq!(p.blocker(), None);
        assert!(p.can_proceed());
        // Un mot de passe choisi (sans phrase proposée) n'a pas de case ; revenir
        // à « Retenir » repropose une phrase, rien à noter.
        p.choose_remember(false);
        p.choose_own();
        assert_eq!(
            p.blocker(),
            Some("Choisissez un mot de passe pour la clé de restauration.")
        );
        p.choose_remember(true);
        assert!(p.uses_generated());
        assert_eq!(p.blocker(), None);
        // Les secrets et la case ne survivent pas à l'effacement.
        p.choose_remember(false);
        p.noted = true;
        p.clear_secrets();
        assert!(!p.noted && p.password.is_empty());
    }

    /// Plan 10.4 : les listes de la bibliothèque commune s'ajoutent à
    /// l'analyse (sans doublon) sans entrer dans celles de l'utilisateur, et
    /// survivent à la fermeture du dossier.
    #[test]
    fn shared_lists_join_the_analysis_without_entering_the_user_lists() {
        let mut s = AnonymizeState {
            always: vec![("Anse Vata".to_owned(), EntityKind::Lieu)],
            never: vec!["Bonjour".to_owned()],
            ..AnonymizeState::default()
        };
        assert_eq!(
            s.set_shared_lists(
                vec![
                    ("Projet Nautilus".to_owned(), EntityKind::Societe),
                    ("Anse Vata".to_owned(), EntityKind::Lieu),
                ],
                vec!["Bonjour".to_owned(), "Merci".to_owned()],
            ),
            None,
            "aucune analyse à relancer"
        );
        let o = s.analyze_options();
        assert_eq!(o.always.len(), 2);
        assert!(
            o.always
                .contains(&("Projet Nautilus".to_owned(), EntityKind::Societe))
        );
        assert_eq!(o.never, vec!["Bonjour".to_owned(), "Merci".to_owned()]);
        assert_eq!(s.always.len(), 1);
        assert_eq!(s.never.len(), 1);
        s.reset();
        assert_eq!(s.all_never().len(), 2);
        assert_eq!(s.all_always().len(), 2);
    }
}
