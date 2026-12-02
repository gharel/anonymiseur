//! Bilan avant envoi (écran C) : l'évaluation des trois critères du CEPD
//! pour le destinataire, dite avec les mots de l'utilisateur (repérer
//! quelqu'un, relier à d'autres fichiers, deviner une information ; le terme
//! du CEPD reste dans l'infobulle) : verdict, une ligne par critère, un point
//! à corriger par correction (indices lisibles, personnes ou lignes
//! concernées), ce que l'IA pourrait deviner. Réponses aux
//! questions de contexte et champs saisis de la fiche d'évaluation. Sans egui.
//!
//! L'évaluation est calculée sur le fil de travail, sur une copie de
//! l'analyse ([`AnonymizeState::revision`] dit si elle est encore à jour).
//! Invariant 9 : le mot « anonyme » n'apparaît que si elle conclut à l'anonymat.

use super::anonymize::AnonymizeState;
use super::toasts::count_label;
use crate::ui::service::{FolderAssessment, TableName};
use anon_core::assess::K_MIN_DEFAULT;
use anon_core::{
    AssessSettings, Assessment, ContextAnswers, Criterion, EntityKind, FailureReason, Fix, Goal,
    Recipient, SubjectRef, Treatment, Verdict,
};
use std::fmt;

/// Évaluation reçue du fil de travail.
#[derive(Debug, Clone, PartialEq)]
pub struct Assessed {
    /// Révision des décisions évaluées ([`AnonymizeState::revision`]).
    pub revision: u64,
    pub assessment: Assessment,
    /// Tableaux évalués, dans l'ordre de l'évaluation.
    pub tables: Vec<TableName>,
}

/// Champs saisis de la fiche d'évaluation (facultatifs).
#[derive(Clone, PartialEq, Default)]
pub struct FicheFields {
    pub legal_basis: String,
    pub purpose: String,
    pub accepted_risks: String,
    pub risks_justification: String,
    /// Faire figurer le nom des fichiers dans la fiche.
    pub with_file_names: bool,
    /// Nom de l'organisation (prérempli par le modèle retenu, ou fixé par
    /// l'organisation).
    pub organization: String,
    /// « Retenir ces valeurs pour les prochaines fiches » : organisation, base
    /// légale et finalité deviennent le modèle des préférences.
    pub remember: bool,
    /// « Tenir un registre des traitements sur cet ordinateur » (préférence).
    pub register: bool,
}

impl fmt::Debug for FicheFields {
    /// Aucun champ saisi (contenu de l'utilisateur).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FicheFields")
            .field("with_file_names", &self.with_file_names)
            .field("remember", &self.remember)
            .field("register", &self.register)
            .finish_non_exhaustive()
    }
}

/// État du bilan : dernière évaluation, demande en cours, contexte, fiche.
#[derive(Clone, PartialEq)]
pub struct BilanState {
    pub latest: Option<Assessed>,
    /// Évaluation demandée et pas encore reçue (révision, réglages).
    pub pending: Option<(u64, AssessSettings)>,
    /// Réponses aux trois questions de contexte (approche contextuelle).
    pub answers: ContextAnswers,
    /// Justification des réponses, reprise dans la fiche.
    pub answers_justification: String,
    /// Taille minimale d'un groupe (`K_MIN_DEFAULT`, ou le choix retenu).
    pub k_min: u32,
    /// La taille minimale est fixée par l'organisation : elle ne se choisit pas.
    pub k_min_fixed: bool,
    /// Le nom de l'organisation de la fiche est fixé par l'organisation.
    pub organization_fixed: bool,
    /// « Ce que l'IA pourrait deviner » déplié.
    pub guesses_open: bool,
    /// « Préciser le contexte (facultatif) » déplié (questions de contexte).
    pub context_open: bool,
    /// « Fiche d'évaluation (facultatif) » dépliée, à l'écran Envoyé.
    pub fiche_open: bool,
    pub fiche: FicheFields,
}

impl Default for BilanState {
    fn default() -> Self {
        Self {
            latest: None,
            pending: None,
            answers: ContextAnswers::default(),
            answers_justification: String::new(),
            k_min: K_MIN_DEFAULT,
            k_min_fixed: false,
            organization_fixed: false,
            guesses_open: false,
            context_open: false,
            fiche_open: false,
            fiche: FicheFields::default(),
        }
    }
}

impl fmt::Debug for BilanState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BilanState")
            .field("latest", &self.latest.as_ref().map(|a| a.revision))
            .field("pending", &self.pending.map(|p| p.0))
            .field("answers", &self.answers)
            .finish_non_exhaustive()
    }
}

impl BilanState {
    /// Réglages de l'évaluation pour cet objectif et ce destinataire.
    pub fn settings(&self, goal: Goal, recipient: Recipient) -> AssessSettings {
        AssessSettings {
            goal,
            recipient,
            answers: self.answers,
            k_min: self.k_min,
        }
    }

    /// Dernière évaluation, si elle porte sur ces décisions et ces réglages.
    pub fn current(&self, revision: u64, settings: &AssessSettings) -> Option<&Assessed> {
        self.latest
            .as_ref()
            .filter(|a| a.revision == revision && a.assessment.settings == *settings)
    }

    /// Une évaluation est à demander : la dernière est périmée et rien n'est
    /// en cours pour ces décisions et ces réglages.
    pub fn needs(&self, revision: u64, settings: &AssessSettings) -> bool {
        self.current(revision, settings).is_none() && self.pending != Some((revision, *settings))
    }

    /// Évaluation reçue. Une évaluation plus ancienne que la dernière gardée
    /// est ignorée.
    pub fn received(&mut self, revision: u64, settings: AssessSettings, result: FolderAssessment) {
        if self.pending == Some((revision, settings)) {
            self.pending = None;
        }
        if self.latest.as_ref().is_some_and(|a| a.revision > revision) {
            return;
        }
        self.latest = Some(Assessed {
            revision,
            assessment: result.assessment,
            tables: result.tables,
        });
    }

    /// Nouvelle analyse : l'évaluation repart de zéro ; le contexte et la
    /// fiche sont gardés.
    pub fn reset(&mut self) {
        self.latest = None;
        self.pending = None;
    }
}

// ---------------------------------------------------------------------------
// Phrases
// ---------------------------------------------------------------------------

/// Mention sous la taille de groupe minimale quand elle est sous la recommandation.
pub const BELOW_RECOMMENDED: &str = "Moins prudent que la recommandation (5).";

/// Choix de la taille de groupe minimale : valeur et libellé, la
/// recommandation d'abord.
pub fn k_min_options() -> Vec<(u32, String)> {
    crate::ui::org::K_MIN_CHOICES
        .iter()
        .map(|k| {
            let label = if *k == K_MIN_DEFAULT {
                format!("{k} (recommandé)")
            } else {
                k.to_string()
            };
            (*k, label)
        })
        .collect()
}

/// Mention à afficher sous la taille de groupe minimale choisie.
pub fn k_min_note(k_min: u32) -> Option<&'static str> {
    (k_min < K_MIN_DEFAULT).then_some(BELOW_RECOMMENDED)
}

/// Type d'une valeur en minuscule initiale, sigles gardés (« âge », « IBAN »).
pub fn kind_word(kind: EntityKind) -> String {
    let label = kind.label();
    let mut chars = label.chars();
    match (chars.next(), chars.next()) {
        (Some(first), Some(second)) if second.is_lowercase() || !second.is_alphabetic() => {
            first.to_lowercase().chain(label.chars().skip(1)).collect()
        }
        _ => label.to_owned(),
    }
}

/// Vrai si l'évaluation ne peut pas conclure faute d'avoir vérifié les visages.
fn faces_unchecked(a: &Assessment) -> bool {
    a.failures
        .iter()
        .any(|f| f.reason == FailureReason::FacesNotChecked)
}

/// Au moins une correction automatique reste à appliquer (« Tout corriger »).
pub fn fixes_left(a: &Assessment) -> bool {
    a.failures.iter().any(|f| !f.fixes.is_empty())
}

/// Le verdict en une phrase (vocabulaire du plan de la V2, § 7.4). Un constat,
/// sans consigne : ce qu'il faut faire est dit par `verdict_note` et par
/// l'action principale de l'étape.
pub fn verdict_line(a: &Assessment) -> String {
    match a.verdict {
        Verdict::Anonymous => "Aucune personne reconnaissable pour ce destinataire.".to_owned(),
        Verdict::Reidentifiable { subjects: 1 } => "1 personne reste reconnaissable.".to_owned(),
        Verdict::Reidentifiable { subjects } => {
            format!("{subjects} personnes restent reconnaissables.")
        }
        Verdict::Inconclusive if faces_unchecked(a) => {
            "Évaluation non concluante : visages non vérifiés (édition Lite).".to_owned()
        }
        Verdict::Inconclusive => {
            "Évaluation non concluante : des images n'ont pas pu être vérifiées.".to_owned()
        }
    }
}

/// Le verdict en peu de mots, pour la barre d'action d'une fenêtre étroite :
/// « 3 personnes reconnaissables. » au lieu de « 3 personnes restent
/// reconnaissables. ».
pub fn verdict_short(a: &Assessment) -> String {
    match a.verdict {
        Verdict::Anonymous => "Aucune personne reconnaissable.".to_owned(),
        Verdict::Reidentifiable { subjects: 1 } => "1 personne reconnaissable.".to_owned(),
        Verdict::Reidentifiable { subjects } => {
            format!("{subjects} personnes reconnaissables.")
        }
        Verdict::Inconclusive => "Évaluation non concluante.".to_owned(),
    }
}

/// Ce que le verdict veut dire pour l'envoi, selon l'objectif. `fixes_left` :
/// des corrections automatiques restent à appliquer ; un seul message alors,
/// celui de l'action principale « Tout corriger », sans « vous pouvez envoyer ».
pub fn verdict_note(goal: Goal, a: &Assessment, fixes_left: bool) -> String {
    verdict_note_for(goal, a, fixes_left, false)
}

/// Fin de la promesse de la clé quand des valeurs ont été rendues moins
/// précises : elles ne reviendront pas dans la réponse.
const EXCEPT_LESS_PRECISE: &str = ", sauf celles que vous avez rendues moins précises";

/// Comme [`verdict_note`] ; `generalized` : au moins une valeur a été rendue
/// moins précise. La clé ne la restaure pas : avec « Masquer pour l'IA », la
/// promesse de retrouver les vraies valeurs le dit.
pub fn verdict_note_for(goal: Goal, a: &Assessment, fixes_left: bool, generalized: bool) -> String {
    let except = if generalized { EXCEPT_LESS_PRECISE } else { "" };
    if fixes_left && matches!(a.verdict, Verdict::Reidentifiable { .. }) {
        let undo = crate::ui::shortcuts::UNDO.label();
        let plural = !matches!(a.verdict, Verdict::Reidentifiable { subjects: 1 });
        let fix = if plural {
            format!("Tout corriger les rend moins précises ; vous pourrez annuler ({undo}).")
        } else {
            format!("Tout corriger la rend moins précise ; vous pourrez annuler ({undo}).")
        };
        return match goal {
            Goal::Mask => fix,
            Goal::Anonymize => format!(
                "{fix} Sans correction, les fichiers seront enregistrés masqués, sans clé, sous \
le suffixe « _masque_sans_cle »."
            ),
        };
    }
    match (goal, a.is_anonymous()) {
        (Goal::Mask, true) => {
            return format!(
                "Le masquage protège cet envoi, et la clé de restauration vous permet de \
retrouver les vraies valeurs dans la réponse{except}."
            );
        }
        (Goal::Mask, false) => {
            return format!(
                "Vous pouvez envoyer : le masquage protège cet envoi, et la clé de restauration \
remettra les vraies valeurs dans la réponse{except}. Corriger réduit ce que l'IA peut deviner."
            );
        }
        (Goal::Anonymize, true) => {
            "Les fichiers seront nommés « _anonyme ». Enregistrez la fiche d'évaluation avec le \
dossier."
        }
        (Goal::Anonymize, false) => {
            "Sans correction, les fichiers seront enregistrés masqués, sans clé, sous le suffixe \
« _masque_sans_cle » : l'étape Envoyer vous demandera de confirmer."
        }
    }
    .to_owned()
}

/// Le critère dit comme une question de l'utilisateur (le terme du CEPD est
/// dans [`criterion_hint`]).
pub fn criterion_question(c: Criterion) -> &'static str {
    match c {
        Criterion::Isolation => "Reconnaître quelqu'un",
        Criterion::Linkage => "Relier à d'autres fichiers",
        Criterion::Inference => "Deviner une information",
    }
}

/// Infobulle d'un critère : le terme et la source du CEPD.
pub fn criterion_hint(c: Criterion) -> String {
    let term = match c {
        Criterion::Isolation => "d'isolement",
        Criterion::Linkage => "de recoupement",
        Criterion::Inference => "de déduction",
    };
    format!("Critère {term} (lignes directrices 02/2026 du CEPD)")
}

/// Pastille d'un point à corriger : le critère en échec, en un mot.
pub fn criterion_badge(c: Criterion) -> &'static str {
    match c {
        Criterion::Isolation => "Reconnaissable",
        Criterion::Linkage => "Reliable",
        Criterion::Inference => "Donnée sensible",
    }
}

/// Résultat d'un critère en une ligne (`Assessment::summary`).
pub fn criterion_line(a: &Assessment, c: Criterion) -> String {
    let (ok, ko) = a.summary(c);
    let total = ok + ko;
    let plural = ko > 1;
    match c {
        Criterion::Isolation => {
            if total == 0 {
                "Aucune personne à évaluer".to_owned()
            } else if ko == 0 && total == 1 {
                "La personne n'est pas reconnaissable".to_owned()
            } else if ko == 0 {
                format!("Aucune des {total} personnes n'est reconnaissable")
            } else if plural {
                format!("{ko} personnes sur {total} restent reconnaissables")
            } else {
                format!("1 personne sur {total} reste reconnaissable")
            }
        }
        Criterion::Linkage => {
            if ko == 0 {
                "Aucun numéro ni identifiant ne reste visible".to_owned()
            } else if plural {
                format!("{ko} personnes restent reliables par un numéro ou un identifiant")
            } else {
                "1 personne reste reliable par un numéro ou un identifiant".to_owned()
            }
        }
        Criterion::Inference => {
            if ko == 0 {
                "Aucune donnée sensible (santé, opinions, religion…) liée à une personne \
reconnaissable"
                    .to_owned()
            } else if plural {
                format!("{ko} personnes reconnaissables sont liées à une donnée sensible")
            } else {
                "1 personne reconnaissable est liée à une donnée sensible".to_owned()
            }
        }
    }
}

/// Valeur telle qu'elle reste lisible : la forme moins précise si elle est
/// choisie, sinon la valeur.
fn readable(st: &AnonymizeState, id: usize) -> Option<String> {
    let c = st.candidate(id)?;
    Some(match (&c.treatment, c.selected) {
        (Treatment::Generalize(g), true) => g.clone(),
        _ => c.value.clone(),
    })
}

/// Nom d'un sujet : balise de la personne (ou sa valeur si elle reste
/// visible), tableau et nombre de lignes concernées, image. `rows` : lignes du
/// tableau concernées, si on les connaît.
pub fn subject_label(
    st: &AnonymizeState,
    assessed: &Assessed,
    subject: &SubjectRef,
    rows: Option<u64>,
) -> String {
    match subject {
        SubjectRef::Person { value_id } => match st.tag_preview.get(value_id) {
            Some(tag) => tag.to_string(),
            None => readable(st, *value_id)
                .map(|v| format!("« {v} »"))
                .unwrap_or_else(|| "Personne".to_owned()),
        },
        SubjectRef::TableGroup { table, .. } => {
            let name = assessed
                .tables
                .get(*table)
                .map(|t| {
                    if t.sheet.trim().is_empty() || t.sheet == t.file {
                        t.file.clone()
                    } else {
                        format!("{} · {}", t.file, t.sheet)
                    }
                })
                .unwrap_or_else(|| format!("Tableau {}", table.saturating_add(1)));
            match rows {
                Some(n) => {
                    let n = usize::try_from(n).unwrap_or(usize::MAX);
                    format!("{name} ({})", count_label(n, "ligne", "lignes"))
                }
                None => name,
            }
        }
        SubjectRef::Image { file, media } => {
            let name = st
                .analysis
                .as_ref()
                .and_then(|a| a.files.get(*file))
                .map(|f| f.name.clone())
                .unwrap_or_default();
            if name.is_empty() || name == *media {
                format!("Image {media}")
            } else {
                format!("Image {media} · {name}")
            }
        }
    }
}

/// Pourquoi un petit groupe échoue : `estimates` donne la taille de chaque
/// groupe de tableau (plusieurs quand une même correction les corrige tous)
/// ou, pour une personne, le nombre estimé de personnes qui correspondent aux
/// indices.
fn small_group_line(table: bool, estimates: &[u64], k_min: u32) -> String {
    let total: u64 = estimates.iter().sum();
    let n = usize::try_from(total).unwrap_or(usize::MAX);
    if table {
        return match estimates {
            [_, _, ..] => format!(
                "Ces {n} lignes ont une combinaison d'indices trop rare : il en faut au moins \
{k_min} pareilles."
            ),
            _ if n == 1 => format!(
                "1 ligne seule avec cette combinaison d'indices ; il en faut au moins {k_min} \
pareilles."
            ),
            _ => format!(
                "Seulement {n} lignes partagent cette combinaison d'indices ; il en faut au moins \
{k_min} pareilles."
            ),
        };
    }
    let n = estimates
        .first()
        .map_or(0, |e| usize::try_from(*e).unwrap_or(usize::MAX));
    if n == 1 {
        format!(
            "Environ 1 personne correspond à ces indices ; il en faut au moins {k_min} pour \
qu'elle ne soit pas reconnaissable."
        )
    } else {
        format!(
            "Environ {n} personnes correspondent à ces indices ; il en faut au moins {k_min} \
pour qu'elles ne soient pas reconnaissables."
        )
    }
}

/// Raison d'un échec en une phrase (les petits groupes sont dits par
/// [`small_group_line`]).
fn reason_line(assessed: &Assessed, subject: &SubjectRef, reason: &FailureReason) -> String {
    match reason {
        FailureReason::DirectIdentifier { kind } => {
            format!("Identifiant direct visible : {}.", kind_word(*kind))
        }
        // Dit à part, avec les autres petits groupes du même tableau.
        FailureReason::SmallGroup { .. } => String::new(),
        FailureReason::StableIdentifier { kind } => {
            format!("Identifiant stable visible : {}.", kind_word(*kind))
        }
        FailureReason::SensitiveLinked { kind } => {
            format!("Donnée sensible liée à la personne : {}.", kind_word(*kind))
        }
        FailureReason::HomogeneousGroup { column } => {
            let header = match subject {
                SubjectRef::TableGroup { table, .. } => assessed
                    .tables
                    .get(*table)
                    .and_then(|t| t.headers.get(*column))
                    .cloned(),
                _ => None,
            };
            match header {
                Some(h) => format!(
                    "Toutes ces lignes ont la même valeur de « {h} » : on la devine pour chacune."
                ),
                None => "Toutes ces lignes ont la même donnée sensible : on la devine pour \
chacune."
                    .to_owned(),
            }
        }
        FailureReason::FaceVisible => "Un visage reste visible.".to_owned(),
        FailureReason::FacesNotChecked => {
            "Visages non vérifiés : cette édition ne les détecte pas.".to_owned()
        }
    }
}

/// Types des valeurs que rend moins précises une correction (« lieu, âge »),
/// triés et sans doublon ; aucun pour une correction qui masque.
fn fix_kinds(st: &AnonymizeState, fix: &Fix) -> Vec<String> {
    let ids: Vec<usize> = match fix {
        Fix::GeneralizeMany { items } => items.iter().map(|(id, _)| *id).collect(),
        Fix::Generalize { value_id, .. } => vec![*value_id],
        _ => Vec::new(),
    };
    let mut kinds: Vec<String> = ids
        .iter()
        .filter_map(|id| st.candidate(*id).map(|c| kind_word(c.kind)))
        .collect();
    kinds.sort();
    kinds.dedup();
    kinds
}

/// Correction en clair (valeurs affichées à l'écran seulement).
pub fn fix_label(st: &AnonymizeState, fix: &Fix) -> String {
    let value = |id: usize| readable(st, id).unwrap_or_default();
    match fix {
        Fix::Mask { value_id } => match st.candidate(*value_id) {
            Some(c) => format!("Masquer « {} » ({})", value(*value_id), kind_word(c.kind)),
            None => "Masquer la valeur".to_owned(),
        },
        Fix::Generalize { value_id, to } => format!(
            "Rendre moins précis : « {} » devient « {to} »",
            value(*value_id)
        ),
        Fix::GeneralizeMany { items } => {
            let kinds = fix_kinds(st, fix);
            let what = if items.len() == 1 {
                "Rendre moins précise 1 valeur".to_owned()
            } else {
                format!("Rendre moins précises {} valeurs", items.len())
            };
            if kinds.is_empty() {
                what
            } else {
                format!("{what} ({})", kinds.join(", "))
            }
        }
        Fix::SuppressRows { rows, .. } => format!(
            "Masquer les indices de {}",
            count_label(rows.len(), "ligne", "lignes")
        ),
        Fix::MaskRegion { .. } => "Masquer le visage".to_owned(),
    }
}

/// Sous une correction qui rend des valeurs moins précises : un exemple réel,
/// tiré des valeurs concernées (« Exemple : « Païta » devient « Province
/// Sud ». »), puis, avec « Masquer pour l'IA », la conséquence : la clé ne les
/// restaurera pas. `None` pour une correction qui masque. La correction d'une
/// seule valeur dit déjà son exemple dans son libellé.
pub fn fix_note(st: &AnonymizeState, fix: &Fix, goal: Goal) -> Option<String> {
    let (example, count) = match fix {
        Fix::GeneralizeMany { items } => {
            // Une forme lisible (« Province Sud ») plutôt qu'une valeur effacée
            // (« * »), si la correction en a une.
            let example = |readable: bool| {
                items.iter().find_map(|(id, to)| {
                    let c = st.candidate(*id)?;
                    let shown = to.chars().any(char::is_alphanumeric);
                    (c.value != *to && shown == readable)
                        .then(|| format!("Exemple : « {} » devient « {to} ».", c.value))
                })
            };
            (example(true).or_else(|| example(false)), items.len())
        }
        Fix::Generalize { .. } => (None, 1),
        _ => return None,
    };
    let consequence = match (goal, count) {
        (Goal::Anonymize, _) => None,
        (Goal::Mask, 1) => Some("Cette valeur ne reviendra pas dans la réponse de l'IA."),
        (Goal::Mask, _) => Some("Ces valeurs ne reviendront pas dans la réponse de l'IA."),
    };
    let parts: Vec<&str> = example.as_deref().into_iter().chain(consequence).collect();
    (!parts.is_empty()).then(|| parts.join(" "))
}

/// Un point à corriger, tel que l'écran le montre.
#[derive(Clone, PartialEq)]
pub struct SubjectView {
    pub subject: SubjectRef,
    pub label: String,
    /// Critères en échec, dans l'ordre.
    pub criteria: Vec<Criterion>,
    /// Une phrase par échec.
    pub reasons: Vec<String>,
    /// « Indices encore lisibles : fonction, société, âge. »
    pub clues: Option<String>,
    /// « Environ 1 personne correspond à ces indices. » (si aucune raison ne
    /// le dit déjà).
    pub group: Option<String>,
    /// Corrections, la conseillée d'abord, avec leur libellé.
    pub fixes: Vec<(Fix, String)>,
}

impl fmt::Debug for SubjectView {
    /// Ni le nom du sujet ni les libellés (ils peuvent citer une valeur).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SubjectView")
            .field("subject", &self.subject)
            .field("criteria", &self.criteria)
            .field("fixes", &self.fixes.len())
            .finish_non_exhaustive()
    }
}

/// Un point par correction. Un tableau reçoit une seule correction pour tous
/// ses petits groupes, portée par le premier ; les autres petits groupes du
/// même tableau n'en font qu'un avec lui (« patients.xlsx · Patients
/// (7 lignes) »).
pub fn subjects(st: &AnonymizeState, assessed: &Assessed) -> Vec<SubjectView> {
    let a = &assessed.assessment;
    let k_min = a.settings.k_min;
    // Tableau et petit groupe qui porte sa correction.
    let mut carriers: Vec<(usize, &SubjectRef)> = Vec::new();
    for f in &a.failures {
        if let (FailureReason::SmallGroup { .. }, SubjectRef::TableGroup { table, .. }) =
            (&f.reason, &f.subject)
            && !f.fixes.is_empty()
            && !carriers.iter().any(|(t, _)| t == table)
        {
            carriers.push((*table, &f.subject));
        }
    }
    let mut out: Vec<SubjectView> = Vec::new();
    // Taille des petits groupes de chaque point, dans le même ordre que `out`.
    let mut small: Vec<Vec<u64>> = Vec::new();
    for f in &a.failures {
        let subject = match (&f.reason, &f.subject) {
            (FailureReason::SmallGroup { .. }, SubjectRef::TableGroup { table, .. })
                if f.fixes.is_empty() =>
            {
                carriers
                    .iter()
                    .find(|(t, _)| t == table)
                    .map_or(&f.subject, |(_, s)| *s)
            }
            _ => &f.subject,
        };
        let i = match out.iter().position(|s| s.subject == *subject) {
            Some(i) => i,
            None => {
                out.push(SubjectView {
                    subject: subject.clone(),
                    label: String::new(),
                    criteria: Vec::new(),
                    reasons: Vec::new(),
                    clues: None,
                    group: None,
                    fixes: Vec::new(),
                });
                small.push(Vec::new());
                out.len().saturating_sub(1)
            }
        };
        let (Some(view), Some(sizes)) = (out.get_mut(i), small.get_mut(i)) else {
            continue;
        };
        if !view.criteria.contains(&f.criterion) {
            view.criteria.push(f.criterion);
        }
        if let FailureReason::SmallGroup { estimate } = f.reason {
            sizes.push(estimate);
        } else {
            let reason = reason_line(assessed, &f.subject, &f.reason);
            if !view.reasons.contains(&reason) {
                view.reasons.push(reason);
            }
        }
        for fix in &f.fixes {
            if !view.fixes.iter().any(|(x, _)| x == fix) {
                view.fixes.push((fix.clone(), fix_label(st, fix)));
            }
        }
    }
    for (view, sizes) in out.iter_mut().zip(&small) {
        view.criteria.sort();
        let is_table = matches!(view.subject, SubjectRef::TableGroup { .. });
        if !sizes.is_empty() {
            view.reasons
                .insert(0, small_group_line(is_table, sizes, k_min));
        }
        let report = a.subjects.iter().find(|s| s.subject == view.subject);
        let rows = if sizes.is_empty() {
            report.and_then(|r| r.group_estimate)
        } else {
            Some(sizes.iter().sum())
        };
        let rows = if is_table { rows } else { None };
        view.label = subject_label(st, assessed, &view.subject, rows);
        let Some(report) = report else {
            continue;
        };
        // Types des indices, sans « autre ». Une colonne de tableau sans type
        // connu (« autre ») prend le type de la valeur détectée dans ses cellules :
        // c'est lui que dit aussi la correction (« lieu, âge »).
        let mut names: Vec<String> = Vec::new();
        for (k, id) in &report.clues {
            let kind = if *k == EntityKind::Autre {
                st.candidate(*id).map(|c| c.kind)
            } else {
                Some(*k)
            };
            if let Some(kind) = kind.filter(|k| *k != EntityKind::Autre) {
                let name = kind_word(kind);
                if !names.contains(&name) {
                    names.push(name);
                }
            }
        }
        // Aucun type lisible dans les indices (colonnes de tableau sans type, dont
        // les valeurs sont déjà masquées par des balises) : ceux que la
        // correction rend moins précis, les mêmes mots que le libellé de la
        // correction.
        if names.is_empty() {
            names = view
                .fixes
                .iter()
                .flat_map(|(fix, _)| fix_kinds(st, fix))
                .collect();
            names.sort();
            names.dedup();
        }
        if let [one] = names.as_slice() {
            view.clues = Some(format!("Indice encore lisible : {one}."));
        } else if !names.is_empty() {
            view.clues = Some(format!("Indices encore lisibles : {}.", names.join(", ")));
        } else if !report.clues.is_empty() {
            view.clues = Some(format!(
                "{}.",
                count_label(
                    report.clues.len(),
                    "indice encore lisible",
                    "indices encore lisibles"
                )
            ));
        }
        if let (Some(n), false, true) = (report.group_estimate, is_table, sizes.is_empty()) {
            let n = usize::try_from(n).unwrap_or(usize::MAX);
            view.group = Some(if n == 1 {
                "Environ 1 personne correspond à ces indices.".to_owned()
            } else {
                format!("Environ {n} personnes correspondent à ces indices.")
            });
        }
    }
    out
}

/// Ce qu'un indice permet de deviner, pour un sujet : le nom d'une colonne
/// sensible homogène (« Diagnostic »), ou le type d'une donnée sensible liée.
fn guessed_targets(assessed: &Assessed, subject: &SubjectRef) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for f in assessed
        .assessment
        .failures
        .iter()
        .filter(|f| f.subject == *subject && f.criterion == Criterion::Inference)
    {
        let target = match (&f.reason, subject) {
            (FailureReason::HomogeneousGroup { column }, SubjectRef::TableGroup { table, .. }) => {
                assessed
                    .tables
                    .get(*table)
                    .and_then(|t| t.headers.get(*column))
                    .map(|h| format!("« {h} »"))
            }
            (FailureReason::SensitiveLinked { kind }, _) => Some(kind_word(*kind)),
            _ => None,
        };
        if let Some(t) = target
            && !out.contains(&t)
        {
            out.push(t);
        }
    }
    out
}

/// « A », « A et B », « A, B et C ».
fn and_list(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} et {last}", rest.join(", ")),
    }
}

/// « Ce que l'IA pourrait deviner » : pour chaque personne reconnaissable ou
/// liée à une donnée sensible, ce que ses indices restés lisibles permettent,
/// en une phrase : « La colonne « Sexe » (« F ») permet de deviner
/// « Diagnostic » pour 2 lignes. » Le nom de l'indice est celui de sa colonne
/// (tableau) ou son type (texte).
pub fn guesses(st: &AnonymizeState, assessed: &Assessed) -> Vec<String> {
    let a = &assessed.assessment;
    let several_tables = assessed.tables.len() > 1;
    let mut out = Vec::new();
    for s in &a.subjects {
        let failed = |c: Criterion| !s.passed.get(c.index()).copied().unwrap_or(true);
        if !(failed(Criterion::Isolation) || failed(Criterion::Inference)) {
            continue;
        }
        let table = match s.subject {
            SubjectRef::TableGroup { table, .. } => assessed.tables.get(table),
            _ => None,
        };
        let mut items: Vec<String> = Vec::new();
        for (kind, id) in &s.clues {
            let Some(v) = readable(st, *id) else {
                continue;
            };
            let column = table.and_then(|t| t.clue_header(*id));
            let item = match (column, *kind) {
                (Some(h), _) => format!("« {h} » (« {v} »)"),
                (None, EntityKind::Autre) => format!("« {v} »"),
                (None, k) => format!("{} (« {v} »)", kind_word(k)),
            };
            if !items.contains(&item) {
                items.push(item);
            }
        }
        // Sujet de la phrase : « La colonne « Sexe » (« F ») », « L'indice
        // âge (« 44 ans ») », ou le pluriel.
        let (head, verb) = match (table.is_some(), items.len()) {
            (_, 0) => (String::new(), ""),
            (true, 1) => (format!("La colonne {}", and_list(&items)), "permet"),
            (true, _) => (format!("Les colonnes {}", and_list(&items)), "permettent"),
            (false, 1) => (format!("L'indice {}", and_list(&items)), "permet"),
            (false, _) => (format!("Les indices {}", and_list(&items)), "permettent"),
        };
        let targets = guessed_targets(assessed, &s.subject);
        let line = match (&s.subject, table) {
            (SubjectRef::TableGroup { table: t, .. }, _) => {
                let n = usize::try_from(s.group_estimate.unwrap_or(0)).unwrap_or(usize::MAX);
                let rows = count_label(n, "ligne", "lignes");
                let place = if several_tables {
                    let name = subject_label(st, assessed, &s.subject, None);
                    if name.is_empty() {
                        format!(" (tableau {})", t.saturating_add(1))
                    } else {
                        format!(" ({name})")
                    }
                } else {
                    String::new()
                };
                match (head.is_empty(), targets.is_empty()) {
                    (true, true) => {
                        format!("{rows}{place} restent reconnaissables, sans indice lisible.")
                    }
                    (true, false) => {
                        format!("On peut deviner {} pour {rows}{place}.", and_list(&targets))
                    }
                    (false, true) => {
                        let whom = if n == 1 {
                            "la personne d'une ligne".to_owned()
                        } else {
                            format!("les personnes de {rows}")
                        };
                        format!("{head} {verb} de reconnaître {whom}{place}.")
                    }
                    (false, false) => format!(
                        "{head} {verb} de deviner {} pour {rows}{place}.",
                        and_list(&targets)
                    ),
                }
            }
            _ => {
                let label = subject_label(st, assessed, &s.subject, None);
                match (head.is_empty(), targets.is_empty()) {
                    (true, true) => format!("{label} reste reconnaissable, sans indice lisible."),
                    (true, false) => format!(
                        "{label} est liée à une donnée sensible : {}.",
                        and_list(&targets)
                    ),
                    (false, true) => format!("{head} {verb} de reconnaître {label}."),
                    (false, false) => format!(
                        "{head} {verb} de reconnaître {label}, liée à une donnée sensible : {}.",
                        and_list(&targets)
                    ),
                }
            }
        };
        if !out.contains(&line) {
            out.push(line);
        }
    }
    out
}

/// Ce que dit « Continuer sans corriger » : « Les 3 personnes resteront
/// reconnaissables pour l'IA. » ; `None` si personne ne reste reconnaissable.
pub fn skip_consequence(a: &Assessment) -> Option<String> {
    match a.verdict {
        Verdict::Reidentifiable { subjects: 1 } => {
            Some("La personne restera reconnaissable pour l'IA.".to_owned())
        }
        Verdict::Reidentifiable { subjects } => Some(format!(
            "Les {subjects} personnes resteront reconnaissables pour l'IA."
        )),
        _ => None,
    }
}

/// Libellé d'une réponse aux questions de contexte.
pub fn answer_label(v: Option<bool>) -> &'static str {
    match v {
        None => "Sans réponse",
        Some(true) => "Oui",
        Some(false) => "Non",
    }
}

/// Les trois questions de l'approche contextuelle (plan de la V2, § 4.2).
pub const QUESTIONS: [&str; 3] = [
    "Le destinataire connaît-il les personnes ?",
    "Le document sera-t-il publié ?",
    "D'autres documents du même dossier lui seront-ils envoyés ?",
];

/// Réponse à la question `i` de [`QUESTIONS`].
pub fn answer_mut(answers: &mut ContextAnswers, i: usize) -> Option<&mut Option<bool>> {
    match i {
        0 => Some(&mut answers.recipient_knows_people),
        1 => Some(&mut answers.published),
        2 => Some(&mut answers.other_documents),
        _ => None,
    }
}

/// L'approche suivie, dite pour l'écran (la V2.0 reste prudente : décision 11).
pub fn approach_line(answers: &ContextAnswers) -> &'static str {
    match answers.approach() {
        anon_core::Approach::Simplified => {
            "Approche simplifiée : toute voie de réidentification compte, quel que soit le \
destinataire."
        }
        anon_core::Approach::Contextual => {
            "Vos réponses sont reportées dans la fiche d'évaluation avec leur justification. \
L'évaluation reste prudente : toute voie de réidentification compte."
        }
    }
}

/// Vrai si `text` contient le mot « anonyme » ou « anonymes » (mot entier,
/// sans tenir compte des majuscules ; « _anonyme » d'un nom de fichier
/// compte) : réservé à une évaluation qui conclut à l'anonymat (invariant 9).
/// « anonymiser », « Anonymiseur » ou « anonymat » ne comptent pas.
pub fn says_anonymous(text: &str) -> bool {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .any(|w| w == "anonyme" || w == "anonymes")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::service::TableName;
    use crate::ui::state::anonymize::tests::{assess_now, engine};
    use crate::ui::state::files::FileEntry;
    use anon_core::{Approach, Failure, Session, SubjectReport};
    use anon_engine::{InputFile, NoProgress};
    use std::path::PathBuf;

    /// Évaluation construite à la main.
    fn assessment(verdict: Verdict, failures: Vec<Failure>) -> Assessment {
        Assessment {
            settings: AssessSettings::default(),
            approach: Approach::Simplified,
            subjects: Vec::new(),
            failures,
            verdict,
        }
    }

    fn failure(reason: FailureReason) -> Failure {
        Failure {
            criterion: Criterion::Isolation,
            subject: SubjectRef::Person { value_id: 1 },
            reason,
            fixes: Vec::new(),
        }
    }

    #[test]
    fn verdict_lines_follow_the_vocabulary() {
        let one = assessment(Verdict::Reidentifiable { subjects: 1 }, Vec::new());
        assert_eq!(verdict_line(&one), "1 personne reste reconnaissable.");
        let three = assessment(Verdict::Reidentifiable { subjects: 3 }, Vec::new());
        assert_eq!(verdict_line(&three), "3 personnes restent reconnaissables.");
        let ok = assessment(Verdict::Anonymous, Vec::new());
        assert_eq!(
            verdict_line(&ok),
            "Aucune personne reconnaissable pour ce destinataire."
        );
        let lite = assessment(
            Verdict::Inconclusive,
            vec![failure(FailureReason::FacesNotChecked)],
        );
        assert_eq!(
            verdict_line(&lite),
            "Évaluation non concluante : visages non vérifiés (édition Lite)."
        );
        // « Masquer pour l'IA », rien à corriger automatiquement : le verdict
        // n'empêche pas d'envoyer.
        let note = verdict_note(Goal::Mask, &one, false);
        assert!(note.contains("Vous pouvez envoyer") && note.contains("clé de restauration"));
        assert!(verdict_note(Goal::Anonymize, &one, false).contains("_masque_sans_cle"));
        // Des corrections restent à appliquer : un seul message, celui de
        // « Tout corriger » ; jamais « corrigez » et « vous pouvez envoyer » ensemble.
        let undo = crate::ui::shortcuts::UNDO.label();
        assert_eq!(
            verdict_note(Goal::Mask, &three, true),
            format!("Tout corriger les rend moins précises ; vous pourrez annuler ({undo}).")
        );
        assert_eq!(
            verdict_note(Goal::Mask, &one, true),
            format!("Tout corriger la rend moins précise ; vous pourrez annuler ({undo}).")
        );
        assert!(verdict_note(Goal::Anonymize, &three, true).contains("Tout corriger"));
        for goal in Goal::ALL {
            for a in [&one, &three] {
                let both = format!("{} {}", verdict_line(a), verdict_note(*goal, a, true));
                assert!(!both.contains("Corrigez") && !both.contains("Vous pouvez envoyer"));
            }
        }
        // Les corrections automatiques restantes se lisent dans l'évaluation.
        let mut fixable = failure(FailureReason::FacesNotChecked);
        assert!(!fixes_left(&one));
        fixable.fixes = vec![anon_core::Fix::Mask { value_id: 1 }];
        assert!(fixes_left(&assessment(
            Verdict::Reidentifiable { subjects: 1 },
            vec![fixable]
        )));
    }

    #[test]
    fn the_word_anonyme_needs_an_anonymous_verdict() {
        assert!(says_anonymous("Anonyme pour un assistant"));
        assert!(says_anonymous("patients_anonyme.xlsx"));
        assert!(says_anonymous("Données ANONYMES."));
        for ok in [
            "Anonymiser définitivement",
            "anonymiser",
            "Anonymiseur",
            "anonymat",
            "anonymisé",
            "_masque_sans_cle",
        ] {
            assert!(!says_anonymous(ok), "{ok}");
        }
        // Aucune phrase d'un verdict non concluant ou négatif ne le dit.
        let not_anonymous = [
            assessment(Verdict::Reidentifiable { subjects: 1 }, Vec::new()),
            assessment(Verdict::Reidentifiable { subjects: 4 }, Vec::new()),
            assessment(
                Verdict::Inconclusive,
                vec![failure(FailureReason::FacesNotChecked)],
            ),
            assessment(Verdict::Inconclusive, Vec::new()),
        ];
        for a in &not_anonymous {
            for goal in Goal::ALL {
                for text in [
                    verdict_line(a),
                    verdict_note(*goal, a, false),
                    verdict_note(*goal, a, true),
                ] {
                    assert!(!says_anonymous(&text), "{text}");
                }
            }
            for c in Criterion::ALL {
                assert!(!says_anonymous(&criterion_line(a, c)));
            }
        }
        // Avec un verdict d'anonymat, l'objectif « Anonymiser définitivement »
        // annonce le suffixe `_anonyme`.
        let ok = assessment(Verdict::Anonymous, Vec::new());
        assert!(says_anonymous(&verdict_note(Goal::Anonymize, &ok, false)));
    }

    #[test]
    fn the_verdict_has_a_short_form_that_says_the_same_thing() {
        let line = |v| verdict_short(&assessment(v, Vec::new()));
        assert_eq!(
            line(Verdict::Reidentifiable { subjects: 3 }),
            "3 personnes reconnaissables."
        );
        assert_eq!(
            line(Verdict::Reidentifiable { subjects: 1 }),
            "1 personne reconnaissable."
        );
        assert_eq!(line(Verdict::Anonymous), "Aucune personne reconnaissable.");
        assert_eq!(line(Verdict::Inconclusive), "Évaluation non concluante.");
        // Jamais plus long que la forme complète, et le mot « anonyme » reste
        // réservé à un verdict qui le conclut.
        for v in [
            Verdict::Reidentifiable { subjects: 12 },
            Verdict::Inconclusive,
            Verdict::Anonymous,
        ] {
            let a = assessment(v, Vec::new());
            assert!(verdict_short(&a).chars().count() <= verdict_line(&a).chars().count());
            assert!(!says_anonymous(&verdict_short(&a)));
        }
    }

    #[test]
    fn criteria_in_one_line_each() {
        let report = |passed: [bool; 3]| SubjectReport {
            subject: SubjectRef::Person { value_id: 1 },
            clues: Vec::new(),
            group_estimate: None,
            passed,
        };
        let mut a = assessment(Verdict::Reidentifiable { subjects: 1 }, Vec::new());
        a.subjects = vec![report([true; 3]), report([false, true, false])];
        assert_eq!(
            criterion_line(&a, Criterion::Isolation),
            "1 personne sur 2 reste reconnaissable"
        );
        assert_eq!(
            criterion_line(&a, Criterion::Linkage),
            "Aucun numéro ni identifiant ne reste visible"
        );
        assert_eq!(
            criterion_line(&a, Criterion::Inference),
            "1 personne reconnaissable est liée à une donnée sensible"
        );
        a.subjects = vec![report([true; 3]); 7];
        assert_eq!(
            criterion_line(&a, Criterion::Isolation),
            "Aucune des 7 personnes n'est reconnaissable"
        );
        assert_eq!(
            criterion_line(&a, Criterion::Inference),
            "Aucune donnée sensible (santé, opinions, religion…) liée à une personne \
reconnaissable"
        );
        a.subjects = vec![report([true; 3])];
        assert_eq!(
            criterion_line(&a, Criterion::Isolation),
            "La personne n'est pas reconnaissable"
        );
        // Échecs au pluriel, sur 12 personnes.
        let mut failing = vec![report([false, false, false]); 3];
        failing.extend(vec![report([true; 3]); 9]);
        a.subjects = failing;
        assert_eq!(
            criterion_line(&a, Criterion::Isolation),
            "3 personnes sur 12 restent reconnaissables"
        );
        assert_eq!(
            criterion_line(&a, Criterion::Linkage),
            "3 personnes restent reliables par un numéro ou un identifiant"
        );
        assert_eq!(
            criterion_line(&a, Criterion::Inference),
            "3 personnes reconnaissables sont liées à une donnée sensible"
        );
        a.subjects = vec![report([true, false, true]), report([true; 3])];
        assert_eq!(
            criterion_line(&a, Criterion::Linkage),
            "1 personne reste reliable par un numéro ou un identifiant"
        );
        a.subjects.clear();
        assert_eq!(
            criterion_line(&a, Criterion::Isolation),
            "Aucune personne à évaluer"
        );
    }

    #[test]
    fn criteria_speak_the_users_words_and_keep_the_cepd_term_in_the_hint() {
        let words = [
            (Criterion::Isolation, "Reconnaître quelqu'un", "isolement"),
            (
                Criterion::Linkage,
                "Relier à d'autres fichiers",
                "recoupement",
            ),
            (Criterion::Inference, "Deviner une information", "déduction"),
        ];
        for (c, question, term) in words {
            assert_eq!(criterion_question(c), question);
            let hint = criterion_hint(c);
            assert!(hint.contains(term) && hint.contains("lignes directrices 02/2026 du CEPD"));
            assert!(!criterion_question(c).to_lowercase().contains(term));
            assert!(!criterion_badge(c).to_lowercase().contains(term));
        }
        assert_eq!(criterion_badge(Criterion::Isolation), "Reconnaissable");
        assert_eq!(criterion_badge(Criterion::Linkage), "Reliable");
        assert_eq!(criterion_badge(Criterion::Inference), "Donnée sensible");
    }

    /// Tableau « patients.xlsx · Patients », avec une colonne « Diagnostic ».
    fn patients() -> Assessed {
        Assessed {
            revision: 0,
            assessment: assessment(Verdict::Reidentifiable { subjects: 3 }, Vec::new()),
            tables: vec![TableName {
                file: "patients.xlsx".into(),
                sheet: "Patients".into(),
                headers: vec!["Sexe".into(), "Diagnostic".into()],
                clue_columns: Vec::new(),
            }],
        }
    }

    fn group(group: usize) -> SubjectRef {
        SubjectRef::TableGroup { table: 0, group }
    }

    fn small(group_of: usize, size: u64, fixes: Vec<Fix>) -> Failure {
        Failure {
            criterion: Criterion::Isolation,
            subject: group(group_of),
            reason: FailureReason::SmallGroup { estimate: size },
            fixes,
        }
    }

    fn table_report(group_of: usize, size: u64) -> SubjectReport {
        SubjectReport {
            subject: group(group_of),
            clues: vec![(EntityKind::Age, 1), (EntityKind::Autre, 2)],
            group_estimate: Some(size),
            passed: [false, true, true],
        }
    }

    #[test]
    fn table_groups_with_the_same_fix_make_one_point() {
        let st = AnonymizeState::default();
        let fix = Fix::GeneralizeMany {
            items: vec![(1, "50 à 59 ans".into())],
        };
        let mut assessed = patients();
        assessed.assessment.failures = vec![
            small(2, 1, vec![fix.clone()]),
            small(4, 2, Vec::new()),
            small(6, 3, Vec::new()),
        ];
        assessed.assessment.subjects =
            vec![table_report(2, 1), table_report(4, 2), table_report(6, 3)];
        let views = subjects(&st, &assessed);
        assert_eq!(views.len(), 1, "une seule correction : un seul point");
        let v = &views[0];
        assert_eq!(v.label, "patients.xlsx · Patients (6 lignes)");
        assert_eq!(v.fixes.len(), 1);
        assert_eq!(
            v.reasons,
            [
                "Ces 6 lignes ont une combinaison d'indices trop rare : il en faut au moins 5 \
pareilles."
            ]
        );
        assert_eq!(v.criteria, [Criterion::Isolation]);
        assert_eq!(v.clues.as_deref(), Some("Indice encore lisible : âge."));
        assert_eq!(v.group, None, "les lignes sont dans le nom du tableau");
        // Aucun libellé ne dit « groupe » ni le rang d'un groupe.
        let said = format!("{} {:?} {:?}", v.label, v.reasons, v.clues);
        assert!(!said.to_lowercase().contains("groupe"), "{said}");
    }

    #[test]
    fn a_lone_table_group_says_how_many_rows_share_the_clues() {
        let st = AnonymizeState::default();
        let mut assessed = patients();
        assessed.assessment.failures = vec![small(0, 1, vec![Fix::Mask { value_id: 9 }])];
        assessed.assessment.subjects = vec![table_report(0, 1)];
        let v = &subjects(&st, &assessed)[0];
        assert_eq!(v.label, "patients.xlsx · Patients (1 ligne)");
        assert_eq!(
            v.reasons,
            ["1 ligne seule avec cette combinaison d'indices ; il en faut au moins 5 pareilles."]
        );
        assessed.assessment.failures = vec![small(0, 3, vec![Fix::Mask { value_id: 9 }])];
        assessed.assessment.subjects = vec![table_report(0, 3)];
        let v = &subjects(&st, &assessed)[0];
        assert_eq!(v.label, "patients.xlsx · Patients (3 lignes)");
        assert_eq!(
            v.reasons,
            [
                "Seulement 3 lignes partagent cette combinaison d'indices ; il en faut au moins \
5 pareilles."
            ]
        );
    }

    #[test]
    fn groups_without_a_shared_fix_stay_separate_and_a_homogeneous_one_names_its_column() {
        let st = AnonymizeState::default();
        let mut assessed = patients();
        // Aucune correction pour les petits groupes : rien à regrouper.
        let homogeneous = Failure {
            criterion: Criterion::Inference,
            subject: group(4),
            reason: FailureReason::HomogeneousGroup { column: 1 },
            fixes: Vec::new(),
        };
        assessed.assessment.failures = vec![
            small(2, 2, Vec::new()),
            small(3, 4, Vec::new()),
            homogeneous,
        ];
        assessed.assessment.subjects = vec![
            table_report(2, 2),
            table_report(3, 4),
            SubjectReport {
                passed: [true, true, false],
                ..table_report(4, 6)
            },
        ];
        let views = subjects(&st, &assessed);
        assert_eq!(views.len(), 3);
        assert_eq!(views[0].label, "patients.xlsx · Patients (2 lignes)");
        assert_eq!(views[1].label, "patients.xlsx · Patients (4 lignes)");
        assert_eq!(views[2].label, "patients.xlsx · Patients (6 lignes)");
        assert_eq!(
            views[2].reasons,
            ["Toutes ces lignes ont la même valeur de « Diagnostic » : on la devine pour chacune."]
        );
        assert_eq!(views[2].criteria, [Criterion::Inference]);
        // Sans nombre de lignes connu : le nom du tableau seul.
        assessed.assessment.subjects.clear();
        let views = subjects(&st, &assessed);
        assert_eq!(views[2].label, "patients.xlsx · Patients");
    }

    #[test]
    fn a_small_group_of_people_is_said_in_people() {
        let reason = |n| small_group_line(false, &[n], 5);
        assert_eq!(
            reason(2),
            "Environ 2 personnes correspondent à ces indices ; il en faut au moins 5 pour \
qu'elles ne soient pas reconnaissables."
        );
        assert_eq!(
            reason(1),
            "Environ 1 personne correspond à ces indices ; il en faut au moins 5 pour \
qu'elle ne soit pas reconnaissable."
        );
    }

    /// Dossier d'un petit texte, avec la valeur `v` ajoutée à la main ; rend son
    /// identifiant.
    fn with_value(v: &str) -> (AnonymizeState, usize) {
        let mut s = AnonymizeState::default();
        s.add_files(
            [FileEntry::new(PathBuf::from("C:/d/a.txt"), Some(1))],
            &["txt"],
        );
        let _ = s.begin_analysis();
        let inputs = vec![InputFile::new("a.txt", b"Sexe : F".to_vec())];
        let session = Session::new();
        let mut a = engine().analyze(&inputs, &s.analyze_options(), &session, &NoProgress);
        let id = a.add_manual(EntityKind::Autre, v).unwrap_or(usize::MAX);
        assert!(s.analysis_done(inputs, Vec::new(), a, &session));
        (s, id)
    }

    #[test]
    fn what_the_ai_could_guess_names_the_column_and_what_it_reveals() {
        let (st, f) = with_value("F");
        let mut assessed = patients();
        assessed.tables[0].clue_columns = vec![(f, 0)];
        assessed.assessment.failures = vec![Failure {
            criterion: Criterion::Inference,
            subject: group(1),
            reason: FailureReason::HomogeneousGroup { column: 1 },
            fixes: Vec::new(),
        }];
        assessed.assessment.subjects = vec![SubjectReport {
            subject: group(1),
            clues: vec![(EntityKind::Autre, f)],
            group_estimate: Some(2),
            passed: [true, true, false],
        }];
        assert_eq!(
            guesses(&st, &assessed),
            ["La colonne « Sexe » (« F ») permet de deviner « Diagnostic » pour 2 lignes."]
        );
        // Rien de sensible à deviner : l'indice permet de reconnaître.
        assessed.assessment.failures.clear();
        assessed.assessment.subjects[0].passed = [false, true, true];
        assert_eq!(
            guesses(&st, &assessed),
            ["La colonne « Sexe » (« F ») permet de reconnaître les personnes de 2 lignes."]
        );
        // Plusieurs tableaux : le tableau est nommé.
        assessed.tables.push(assessed.tables[0].clone());
        assert_eq!(
            guesses(&st, &assessed),
            [
                "La colonne « Sexe » (« F ») permet de reconnaître les personnes de 2 lignes \
(patients.xlsx · Patients)."
            ]
        );
        // « Continuer sans corriger » : ce qui reste.
        let three = assessment(Verdict::Reidentifiable { subjects: 3 }, Vec::new());
        assert_eq!(
            skip_consequence(&three).as_deref(),
            Some("Les 3 personnes resteront reconnaissables pour l'IA.")
        );
        let one = assessment(Verdict::Reidentifiable { subjects: 1 }, Vec::new());
        assert_eq!(
            skip_consequence(&one).as_deref(),
            Some("La personne restera reconnaissable pour l'IA.")
        );
        assert_eq!(
            skip_consequence(&assessment(Verdict::Anonymous, Vec::new())),
            None
        );
    }

    #[test]
    fn what_the_ai_could_guess_names_tables_without_a_group_number() {
        let st = AnonymizeState::default();
        let mut assessed = patients();
        assessed.assessment.subjects = vec![
            SubjectReport {
                clues: Vec::new(),
                ..table_report(2, 3)
            },
            SubjectReport {
                clues: Vec::new(),
                ..table_report(4, 3)
            },
        ];
        let lines = guesses(&st, &assessed);
        assert_eq!(
            lines,
            ["3 lignes restent reconnaissables, sans indice lisible."],
            "deux sujets au même libellé ne font qu'une ligne"
        );
    }

    #[test]
    fn kinds_in_lower_case_keep_their_acronyms() {
        assert_eq!(kind_word(EntityKind::Age), "âge");
        assert_eq!(kind_word(EntityKind::Fonction), "fonction");
        assert_eq!(kind_word(EntityKind::Iban), "IBAN");
        assert_eq!(kind_word(EntityKind::Ridet), "RIDET");
        assert_eq!(kind_word(EntityKind::Ip), "adresse IP");
    }

    /// Dossier fictif : une personne isolable par sa fonction, sa commune et
    /// son âge, laissés visibles.
    fn folder() -> (AnonymizeState, Session) {
        let text = "Le compte rendu cite Hélène Kaloï, infirmière à Farino, 62 ans, en arrêt \
                    maladie depuis mars. Contact : helene.kaloi@example.com.";
        let mut s = AnonymizeState::default();
        s.add_files(
            [FileEntry::new(PathBuf::from("C:/d/note.txt"), Some(1))],
            &["txt"],
        );
        let _ = s.begin_analysis();
        let input = InputFile::new("note.txt", text.as_bytes().to_vec());
        let session = Session::new();
        let a = engine().analyze(
            std::slice::from_ref(&input),
            &s.analyze_options(),
            &session,
            &NoProgress,
        );
        assert!(s.analysis_done(vec![input], Vec::new(), a, &session));
        for id in s.visible() {
            if s.candidate(id)
                .is_some_and(|c| c.kind.is_quasi_identifier())
            {
                s.set_selected(id, false, &session);
            }
        }
        (s, session)
    }

    /// Identifiant d'une valeur détectée de ce type dans le dossier fictif.
    fn candidate_of(s: &AnonymizeState, kind: EntityKind) -> usize {
        s.analysis
            .as_ref()
            .and_then(|a| a.candidates.iter().find(|c| c.kind == kind))
            .map(|c| c.id)
            .unwrap_or_else(|| panic!("aucune valeur de type {kind:?}"))
    }

    #[test]
    fn a_table_point_names_its_clues_like_the_fix_does() {
        // Les colonnes d'un tableau n'ont pas de type connu (« autre ») : le
        // point nomme les types des valeurs détectées dans leurs cellules, comme
        // la correction (« lieu, âge »), et non « 1 indice encore lisible ».
        let (s, _) = folder();
        let place = candidate_of(&s, EntityKind::Lieu);
        let age = candidate_of(&s, EntityKind::Age);
        let mut assessed = patients();
        let report = |clues: Vec<(EntityKind, usize)>| SubjectReport {
            clues,
            ..table_report(2, 3)
        };
        assessed.assessment.failures = vec![small(2, 3, vec![Fix::Mask { value_id: 9 }])];
        assessed.assessment.subjects = vec![report(vec![
            (EntityKind::Autre, place),
            (EntityKind::Autre, age),
        ])];
        let v = &subjects(&s, &assessed)[0];
        assert_eq!(
            v.clues.as_deref(),
            Some("Indices encore lisibles : lieu, âge.")
        );
        // Un seul type, même sur plusieurs cellules : le singulier.
        assessed.assessment.subjects = vec![report(vec![
            (EntityKind::Autre, place),
            (EntityKind::Autre, place),
        ])];
        let v = &subjects(&s, &assessed)[0];
        assert_eq!(v.clues.as_deref(), Some("Indice encore lisible : lieu."));
        // Type connu de la colonne : il est dit tel quel.
        assessed.assessment.subjects = vec![report(vec![(EntityKind::Age, 1)])];
        let v = &subjects(&s, &assessed)[0];
        assert_eq!(v.clues.as_deref(), Some("Indice encore lisible : âge."));
        // Aucun type dans les indices (une colonne sans type, ses valeurs déjà
        // masquées) : ceux que la correction rend moins précis, comme son libellé.
        let unknown = vec![(EntityKind::Autre, usize::MAX)];
        let generalize = Fix::GeneralizeMany {
            items: vec![
                (place, "la province Nord".into()),
                (age, "60 à 69 ans".into()),
            ],
        };
        assessed.assessment.failures = vec![small(2, 3, vec![generalize])];
        assessed.assessment.subjects = vec![report(unknown.clone())];
        let v = &subjects(&s, &assessed)[0];
        assert_eq!(
            v.clues.as_deref(),
            Some("Indices encore lisibles : lieu, âge.")
        );
        assert!(v.fixes[0].1.ends_with("(lieu, âge)"), "{}", v.fixes[0].1);
        // Aucun type connu nulle part : seulement le nombre.
        assessed.assessment.failures = vec![small(2, 3, vec![Fix::Mask { value_id: 9 }])];
        assessed.assessment.subjects = vec![report(unknown)];
        let v = &subjects(&s, &assessed)[0];
        assert_eq!(v.clues.as_deref(), Some("1 indice encore lisible."));
        // Les valeurs ne sont jamais dites, seulement leurs types.
        assert!(
            !format!("{:?}", v.clues).contains("Farino"),
            "types seulement"
        );
    }

    #[test]
    fn a_less_precise_fix_shows_a_real_example_and_that_it_will_not_come_back() {
        let (s, _) = folder();
        let place = candidate_of(&s, EntityKind::Lieu);
        let age = candidate_of(&s, EntityKind::Age);
        let value = |id: usize| s.candidate(id).map(|c| c.value.clone()).unwrap();
        // Un âge effacé (« * ») d'abord : l'exemple prend la forme lisible.
        let many = Fix::GeneralizeMany {
            items: vec![(age, "*".into()), (place, "la province Sud".into())],
        };
        // Un exemple réel (la première valeur concernée), puis la conséquence.
        assert_eq!(
            fix_note(&s, &many, Goal::Mask).as_deref(),
            Some(
                format!(
                    "Exemple : « {} » devient « la province Sud ». Ces valeurs ne reviendront \
                     pas dans la réponse de l'IA.",
                    value(place)
                )
                .as_str()
            )
        );
        // Sans clé, rien ne revient de toute façon : l'exemple seul.
        assert_eq!(
            fix_note(&s, &many, Goal::Anonymize),
            Some(format!(
                "Exemple : « {} » devient « la province Sud ».",
                value(place)
            ))
        );
        // Une seule valeur : son libellé dit déjà l'exemple ; accord au singulier.
        let one = Fix::Generalize {
            value_id: age,
            to: "60 à 69 ans".into(),
        };
        assert_eq!(
            fix_note(&s, &one, Goal::Mask).as_deref(),
            Some("Cette valeur ne reviendra pas dans la réponse de l'IA.")
        );
        assert_eq!(fix_note(&s, &one, Goal::Anonymize), None);
        assert_eq!(fix_note(&s, &Fix::Mask { value_id: age }, Goal::Mask), None);
        // Seulement des valeurs effacées : l'exemple le dit quand même.
        let erased = Fix::GeneralizeMany {
            items: vec![(age, "*".into()), (place, "*".into())],
        };
        assert!(
            fix_note(&s, &erased, Goal::Anonymize)
                .is_some_and(|n| n.starts_with("Exemple : « ") && n.ends_with("devient « * »."))
        );
    }

    #[test]
    fn the_key_promise_excludes_less_precise_values() {
        let ok = assessment(Verdict::Anonymous, Vec::new());
        let one = assessment(Verdict::Reidentifiable { subjects: 1 }, Vec::new());
        // Rien de rendu moins précis : la promesse est entière.
        assert_eq!(
            verdict_note_for(Goal::Mask, &ok, false, false),
            verdict_note(Goal::Mask, &ok, false)
        );
        assert_eq!(
            verdict_note_for(Goal::Mask, &ok, false, true),
            "Le masquage protège cet envoi, et la clé de restauration vous permet de retrouver \
             les vraies valeurs dans la réponse, sauf celles que vous avez rendues moins précises."
        );
        assert!(verdict_note_for(Goal::Mask, &one, false, true).contains(
            "remettra les vraies valeurs dans la réponse, sauf celles que vous avez \
                           rendues moins précises. Corriger"
        ));
        // Sans clé, aucune promesse de restauration : rien à préciser.
        for verdict in [&ok, &one] {
            assert_eq!(
                verdict_note_for(Goal::Anonymize, verdict, false, true),
                verdict_note(Goal::Anonymize, verdict, false)
            );
        }
    }

    #[test]
    fn a_subject_per_failure_with_clues_and_fixes() {
        let (mut s, _) = folder();
        let settings = AssessSettings::default();
        assess_now(&mut s, settings);
        let assessed = s.assessment(&settings).cloned().unwrap();
        assert!(!assessed.assessment.is_anonymous());
        let views = subjects(&s, &assessed);
        assert!(!views.is_empty());
        let person = views
            .iter()
            .find(|v| matches!(v.subject, SubjectRef::Person { .. }))
            .unwrap();
        // La personne est désignée par sa balise, jamais par son nom.
        assert!(person.label.starts_with("[PERSONNE_"), "{}", person.label);
        assert!(!person.criteria.is_empty() && !person.reasons.is_empty());
        let clues = person.clues.as_deref().unwrap_or_default();
        assert!(clues.starts_with("Indices encore lisibles : "), "{clues}");
        assert!(
            !clues.contains("Farino"),
            "types et nombre, pas les valeurs"
        );
        assert!(!person.fixes.is_empty(), "correction conseillée");
        assert!(!format!("{person:?}").contains("Kaloï"));
        // Ce que l'IA pourrait deviner : les indices restés lisibles, à l'écran.
        let guesses = guesses(&s, &assessed);
        assert!(
            guesses
                .iter()
                .any(|g| g.contains("Farino") && g.contains("permettent de reconnaître")),
            "{guesses:?}"
        );
    }

    /// Plan 10.1 : quatre choix, la recommandation d'abord ; la mention sous 5 ;
    /// la phrase des critères reprend le seuil choisi.
    #[test]
    fn group_size_choices_and_sentence() {
        let options = k_min_options();
        let labels: Vec<&str> = options.iter().map(|(_, l)| l.as_str()).collect();
        assert_eq!(labels, ["5 (recommandé)", "3", "10", "20"]);
        assert_eq!(
            k_min_note(3),
            Some("Moins prudent que la recommandation (5).")
        );
        assert_eq!(k_min_note(5), None);
        assert_eq!(k_min_note(10), None);
        assert!(small_group_line(true, &[4], 10).contains("il en faut au moins 10 pareilles"));
        assert!(small_group_line(false, &[2], 10).contains("il en faut au moins 10 pour"));
        let s = BilanState {
            k_min: 10,
            ..BilanState::default()
        };
        assert_eq!(s.settings(Goal::Mask, Recipient::PublicAi).k_min, 10);
    }
}
