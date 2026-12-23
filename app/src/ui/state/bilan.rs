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
use std::collections::HashSet;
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
    /// Détails dépliés d'un point « À corriger » (lignes concernées, changements).
    pub details_open: Vec<(SubjectRef, DetailPart)>,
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
            details_open: Vec::new(),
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
        self.details_open.clear();
    }

    /// Le détail `part` du point `subject` est déplié.
    pub fn detail_open(&self, subject: &SubjectRef, part: DetailPart) -> bool {
        self.details_open
            .iter()
            .any(|(s, p)| s == subject && *p == part)
    }

    /// Déplie ou replie le détail `part` du point `subject`.
    pub fn toggle_detail(&mut self, subject: &SubjectRef, part: DetailPart) {
        match self
            .details_open
            .iter()
            .position(|(s, p)| s == subject && *p == part)
        {
            Some(i) => {
                self.details_open.remove(i);
            }
            None => self.details_open.push((subject.clone(), part)),
        }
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

/// Première lettre en minuscule (« Les 3 personnes… » après « : »).
pub(crate) fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_lowercase().chain(c).collect(),
        None => String::new(),
    }
}

/// Types de ces valeurs (« lieu, âge »), triés et sans doublon.
fn kinds_of(st: &AnonymizeState, ids: impl Iterator<Item = usize>) -> Vec<String> {
    let mut kinds: Vec<String> = ids
        .filter_map(|id| st.candidate(id).map(|c| kind_word(c.kind)))
        .collect();
    kinds.sort();
    kinds.dedup();
    kinds
}

/// Vrai si cette nouvelle forme efface la valeur (« * ») : il n'en reste rien de
/// lisible.
fn is_removed(form: &str) -> bool {
    !form.chars().any(char::is_alphanumeric)
}

/// Nouvelle forme telle que l'écran la dit : « supprimé » pour une valeur
/// effacée. Le fichier, lui, contient « * ».
pub fn shown_form(form: &str) -> &str {
    if is_removed(form) { "supprimé" } else { form }
}

/// « Retirer 7 valeurs (âge) » : un verbe, un nombre et les types concernés.
fn many_label(st: &AnonymizeState, one: &str, many: &str, ids: &[usize]) -> Option<String> {
    let what = match ids {
        [] => return None,
        [_] => format!("{one} 1 valeur"),
        _ => format!("{many} {} valeurs", ids.len()),
    };
    let kinds = kinds_of(st, ids.iter().copied());
    Some(if kinds.is_empty() {
        what
    } else {
        format!("{what} ({})", kinds.join(", "))
    })
}

/// Correction en clair (valeurs affichées à l'écran seulement).
pub fn fix_label(st: &AnonymizeState, fix: &Fix) -> String {
    let value = |id: usize| readable(st, id).unwrap_or_default();
    match fix {
        Fix::Mask { value_id } => match st.candidate(*value_id) {
            Some(c) => format!("Masquer « {} » ({})", value(*value_id), kind_word(c.kind)),
            None => "Masquer la valeur".to_owned(),
        },
        Fix::Generalize { value_id, to } if is_removed(to) => {
            let kind = kinds_of(st, std::iter::once(*value_id));
            match kind.first() {
                Some(k) => format!("Retirer « {} » ({k})", value(*value_id)),
                None => "Retirer la valeur".to_owned(),
            }
        }
        Fix::Generalize { value_id, to } => format!(
            "Rendre moins précis : « {} » devient « {to} »",
            value(*value_id)
        ),
        Fix::GeneralizeMany { items } => {
            let ids = |removed: bool| -> Vec<usize> {
                items
                    .iter()
                    .filter(|(_, to)| is_removed(to) == removed)
                    .map(|(id, _)| *id)
                    .collect()
            };
            let parts: Vec<String> = [
                many_label(
                    st,
                    "Rendre moins précise",
                    "Rendre moins précises",
                    &ids(false),
                ),
                many_label(st, "Retirer", "Retirer", &ids(true)),
            ]
            .into_iter()
            .flatten()
            .collect();
            match parts.as_slice() {
                [first, second] => format!("{first}, {}", lower_first(second)),
                _ => parts.concat(),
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
                    (c.value != *to && is_removed(to) != readable).then(|| {
                        if readable {
                            format!("Exemple : « {} » devient « {to} ».", c.value)
                        } else {
                            format!("Exemple : « {} » sera supprimé.", c.value)
                        }
                    })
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
    /// « Indices encore lisibles : fonction, société, âge. » ; pour un tableau,
    /// les colonnes lisibles : « Indice encore lisible : « Sexe ». »
    pub clues: Option<String>,
    /// « Environ 1 personne correspond à ces indices. » (si aucune raison ne
    /// le dit déjà).
    pub group: Option<String>,
    /// Corrections, la conseillée d'abord, avec leur libellé.
    pub fixes: Vec<(Fix, String)>,
    /// Lignes d'un tableau concernées et leurs valeurs (à l'écran seulement,
    /// jamais dans un journal).
    pub rows: Option<ClueRows>,
    /// Changements que produit chaque correction de `fixes`, dans le même ordre ;
    /// `None` pour une correction qui dit déjà tout dans son libellé.
    pub changes: Vec<Option<ChangeList>>,
}

impl fmt::Debug for SubjectView {
    /// Ni le nom du sujet, ni les libellés, ni les valeurs du détail (ils
    /// peuvent citer une valeur du document).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SubjectView")
            .field("subject", &self.subject)
            .field("criteria", &self.criteria)
            .field("fixes", &self.fixes.len())
            .finish_non_exhaustive()
    }
}

/// Lignes concernées montrées au plus dans le détail d'un point ; le reste se
/// dit en une ligne (« et 3 autres lignes »). Les changements d'une correction
/// sont tous montrés (voir [`ChangeList`]).
pub const DETAIL_MAX: usize = 10;

/// Lignes au-delà desquelles la liste des changements d'une correction passe
/// en deux colonnes, si la largeur le permet (voir [`change_columns`]).
pub const CHANGES_ONE_COLUMN_MAX: usize = 20;
/// Largeur minimale d'une colonne de changements : à la largeur minimale de la
/// fenêtre (900 points), deux colonnes ne tiennent pas et la liste en garde une.
pub const CHANGES_COLUMN_MIN_W: f32 = 400.0;

/// Partie du détail d'un point : les lignes concernées, ou les changements de
/// la correction numéro `n` de `SubjectView::fixes`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetailPart {
    Rows,
    Changes(usize),
}

/// Une ligne du tableau concernée par un point.
#[derive(Clone, PartialEq)]
pub struct ClueRow {
    /// Numéro de la ligne dans le fichier, tel qu'un tableur l'affiche.
    pub number: u64,
    /// Valeur d'origine de chaque colonne de [`ClueRows::headers`].
    pub cells: Vec<String>,
}

/// Lignes d'un tableau concernées par un point, dans l'ordre du fichier, avec
/// les valeurs d'origine de leurs colonnes d'indices (commune, âge, sexe),
/// masquées ou non : elles permettent de retrouver la ligne dans le fichier. À
/// l'écran seulement.
#[derive(Clone, PartialEq)]
pub struct ClueRows {
    pub headers: Vec<String>,
    /// Au plus [`DETAIL_MAX`] lignes.
    pub rows: Vec<ClueRow>,
    /// Lignes du tableau concernées en tout.
    pub total: usize,
    /// Lignes non montrées.
    pub hidden: usize,
}

impl fmt::Debug for ClueRow {
    /// Le numéro de la ligne, jamais les valeurs.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ClueRow")
            .field("number", &self.number)
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for ClueRows {
    /// Des nombres seulement : ni les noms de colonnes ni les valeurs.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ClueRows")
            .field("columns", &self.headers.len())
            .field("rows", &self.rows.len())
            .field("total", &self.total)
            .field("hidden", &self.hidden)
            .finish()
    }
}

impl fmt::Debug for ChangeList {
    /// Des nombres seulement : jamais les valeurs ni leur nouvelle forme.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ChangeList")
            .field("kind", &self.kind)
            .field("groups", &self.groups.len())
            .field("total", &self.total)
            .finish()
    }
}

impl fmt::Debug for ChangeGroup {
    /// Le nombre de changements, jamais les valeurs.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ChangeGroup")
            .field("changes", &self.changes.len())
            .finish_non_exhaustive()
    }
}

/// Ce que fait une correction à ses valeurs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeKind {
    /// Rendues moins précises (« Nouméa → province Sud ») ou effacées (« * »).
    Generalize,
    /// Masquées : « Nouméa → [LIEU_3] ».
    Mask,
}

/// Changements d'une correction : « valeur → nouvelle forme », sans doublon,
/// tous montrés, groupés par type d'indice.
#[derive(Clone, PartialEq)]
pub struct ChangeList {
    pub kind: ChangeKind,
    /// Un groupe par type d'indice (« Âge », « Lieu »), dans l'ordre de la
    /// première apparition d'une valeur de ce type dans la correction.
    pub groups: Vec<ChangeGroup>,
    /// Changements distincts en tout.
    pub total: usize,
}

/// Changements d'un même type d'indice.
#[derive(Clone, PartialEq)]
pub struct ChangeGroup {
    /// Type d'indice, en sous-titre : « Fonction », « Date », « Montant ».
    pub label: String,
    /// « valeur → nouvelle forme », dans l'ordre de la correction.
    pub changes: Vec<(String, String)>,
}

impl ChangeList {
    /// Lignes de la liste dépliée : un sous-titre par type et une ligne par
    /// changement.
    pub fn lines(&self) -> usize {
        self.groups.len() + self.total
    }

    /// Tous les changements, dans l'ordre des groupes.
    pub fn changes(&self) -> impl Iterator<Item = &(String, String)> {
        self.groups.iter().flat_map(|g| g.changes.iter())
    }
}

/// Colonnes de la liste des changements : deux au-delà de
/// [`CHANGES_ONE_COLUMN_MAX`] lignes (`lines`, sous-titres compris), si `width`
/// laisse deux colonnes d'au moins [`CHANGES_COLUMN_MIN_W`] séparées de `gap` ;
/// une sinon.
pub fn change_columns(lines: usize, width: f32, gap: f32) -> usize {
    if lines > CHANGES_ONE_COLUMN_MAX && width >= 2.0 * CHANGES_COLUMN_MIN_W + gap {
        2
    } else {
        1
    }
}

/// Changements de la première colonne quand un groupe de `n` changements est
/// réparti sur `columns` colonnes : on lit la première de haut en bas, puis la
/// suivante.
pub fn first_column_len(n: usize, columns: usize) -> usize {
    n.div_ceil(columns.max(1))
}

/// Texte du bouton qui déplie les lignes concernées : « Voir les 7 lignes
/// concernées ».
pub fn rows_toggle_label(lines: usize) -> String {
    if lines == 1 {
        "Voir la ligne concernée".to_owned()
    } else {
        format!("Voir les {lines} lignes concernées")
    }
}

/// « et 3 autres lignes » sous les lignes montrées.
pub fn more_rows_line(hidden: usize) -> String {
    if hidden == 1 {
        "et 1 autre ligne".to_owned()
    } else {
        format!("et {hidden} autres lignes")
    }
}

/// Texte du bouton qui déplie les changements d'une correction.
pub fn changes_toggle_label(list: &ChangeList) -> String {
    match (list.kind, list.total) {
        (ChangeKind::Generalize, 1) => "Voir le changement".to_owned(),
        (ChangeKind::Generalize, n) => format!("Voir les {n} changements"),
        (ChangeKind::Mask, 1) => "Voir la valeur masquée".to_owned(),
        (ChangeKind::Mask, n) => format!("Voir les {n} valeurs masquées"),
    }
}

/// Changements d'une correction : valeur d'origine et forme qui la remplace,
/// sans doublon, groupés par type d'indice dans l'ordre de leur première
/// apparition. `None` quand le libellé de la correction dit déjà tout (une
/// valeur isolée) ou quand elle ne change aucune valeur.
pub fn fix_changes(st: &AnonymizeState, fix: &Fix) -> Option<ChangeList> {
    // Type, valeur, nouvelle forme.
    let (kind, triples): (ChangeKind, Vec<(EntityKind, String, String)>) = match fix {
        Fix::GeneralizeMany { items } => (
            ChangeKind::Generalize,
            items
                .iter()
                .filter_map(|(id, to)| {
                    let c = st.candidate(*id)?;
                    Some((c.kind, c.value.clone(), to.clone()))
                })
                .collect(),
        ),
        Fix::SuppressRows { value_ids, .. } => (
            ChangeKind::Mask,
            value_ids
                .iter()
                .filter_map(|id| {
                    let c = st.candidate(*id)?;
                    let tag = st
                        .tag_preview
                        .get(id)
                        .map_or_else(|| "masquée".to_owned(), |t| t.to_string());
                    Some((c.kind, c.value.clone(), tag))
                })
                .collect(),
        ),
        _ => return None,
    };
    let mut seen: HashSet<(String, String)> = HashSet::new();
    let mut groups: Vec<(EntityKind, ChangeGroup)> = Vec::new();
    for (k, from, to) in triples {
        if !seen.insert((from.clone(), to.clone())) {
            continue;
        }
        match groups.iter_mut().find(|(g, _)| *g == k) {
            Some((_, g)) => g.changes.push((from, to)),
            None => groups.push((
                k,
                ChangeGroup {
                    label: k.label().to_owned(),
                    changes: vec![(from, to)],
                },
            )),
        }
    }
    let total = seen.len();
    (total > 0).then(|| ChangeList {
        kind,
        groups: groups.into_iter().map(|(_, g)| g).collect(),
        total,
    })
}

/// Lignes concernées par un point : les groupes `groups` de lignes d'un
/// tableau, avec leurs valeurs d'origine. `None` s'il n'y a ni ligne connue ni
/// colonne à montrer.
pub fn clue_rows(assessed: &Assessed, groups: &[SubjectRef]) -> Option<ClueRows> {
    // Les groupes d'un point sont tous dans le même tableau.
    let table = groups.iter().find_map(|g| match g {
        SubjectRef::TableGroup { table, .. } => Some(*table),
        _ => None,
    })?;
    let failing = &assessed.tables.get(table)?.failing;
    if failing.headers.is_empty() {
        return None;
    }
    let concerned: HashSet<usize> = groups
        .iter()
        .filter_map(|g| match g {
            SubjectRef::TableGroup { table: t, group } if *t == table => Some(*group),
            _ => None,
        })
        .collect();
    let lines = || {
        failing
            .lines
            .iter()
            .filter(|l| concerned.contains(&l.group))
    };
    let total = lines().count();
    let rows: Vec<ClueRow> = lines()
        .take(DETAIL_MAX)
        .map(|l| ClueRow {
            number: l.number,
            cells: l.cells.clone(),
        })
        .collect();
    (total > 0).then(|| ClueRows {
        headers: failing.headers.clone(),
        hidden: total.saturating_sub(rows.len()),
        rows,
        total,
    })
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
    // Groupes de lignes de chaque point, dans le même ordre que `out`.
    let mut members: Vec<Vec<SubjectRef>> = Vec::new();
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
                    rows: None,
                    changes: Vec::new(),
                });
                small.push(Vec::new());
                members.push(Vec::new());
                out.len().saturating_sub(1)
            }
        };
        let (Some(view), Some(sizes), Some(groups)) =
            (out.get_mut(i), small.get_mut(i), members.get_mut(i))
        else {
            continue;
        };
        if matches!(f.subject, SubjectRef::TableGroup { .. }) && !groups.contains(&f.subject) {
            groups.push(f.subject.clone());
        }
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
    for ((view, sizes), groups) in out.iter_mut().zip(&small).zip(&members) {
        view.criteria.sort();
        view.rows = clue_rows(assessed, groups);
        view.changes = view
            .fixes
            .iter()
            .map(|(fix, _)| fix_changes(st, fix))
            .collect();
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
        // Indices encore lisibles, et eux seuls : dans un tableau, le nom de leur
        // colonne (« Sexe »), pour toutes les lignes du point ; sinon leur type.
        // Ce que la correction modifie est dit à part, dans son libellé.
        let table = match view.subject {
            SubjectRef::TableGroup { table, .. } => assessed.tables.get(table),
            _ => None,
        };
        let clues: Vec<(EntityKind, usize)> = if is_table {
            a.subjects
                .iter()
                .filter(|s| groups.contains(&s.subject))
                .flat_map(|s| s.clues.iter().copied())
                .collect()
        } else {
            report.clues.clone()
        };
        let mut names: Vec<String> = Vec::new();
        for (k, id) in &clues {
            let kind = if *k == EntityKind::Autre {
                st.candidate(*id).map(|c| c.kind)
            } else {
                Some(*k)
            };
            let name = match table.and_then(|t| t.clue_header(*id)) {
                Some(header) => Some(format!("« {header} »")),
                None => kind.filter(|k| *k != EntityKind::Autre).map(kind_word),
            };
            if let Some(name) = name
                && !names.contains(&name)
            {
                names.push(name);
            }
        }
        if let [one] = names.as_slice() {
            view.clues = Some(format!("Indice encore lisible : {one}."));
        } else if !names.is_empty() {
            view.clues = Some(format!("Indices encore lisibles : {}.", names.join(", ")));
        } else if !clues.is_empty() {
            view.clues = Some(format!(
                "{}.",
                count_label(
                    clues.len(),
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
    use crate::ui::service::{FailingLine, FailingLines, TableName};
    use crate::ui::state::anonymize::tests::{assess_now, engine};
    use crate::ui::state::files::FileEntry;
    use anon_core::{Approach, Failure, Session, SubjectReport};
    use anon_engine::{InputFile, NoProgress};
    use std::path::PathBuf;
    use std::sync::Arc;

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
            rows: Vec::new(),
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
                failing: Arc::default(),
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
            rows: Vec::new(),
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
            rows: Vec::new(),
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
        // La colonne lisible a un nom : c'est lui qui est cité (« Sexe »), et lui
        // seul. Ce que la correction modifie se lit dans son libellé.
        let unknown = vec![(EntityKind::Autre, usize::MAX)];
        let generalize = Fix::GeneralizeMany {
            items: vec![
                (place, "la province Nord".into()),
                (age, "60 à 69 ans".into()),
            ],
        };
        assessed.assessment.failures = vec![small(2, 3, vec![generalize])];
        assessed.assessment.subjects = vec![report(unknown.clone())];
        assessed.tables[0].clue_columns = vec![(usize::MAX, 0)];
        let v = &subjects(&s, &assessed)[0];
        assert_eq!(
            v.clues.as_deref(),
            Some("Indice encore lisible : « Sexe ».")
        );
        assert!(v.fixes[0].1.ends_with("(lieu, âge)"), "{}", v.fixes[0].1);
        // Ni colonne ni type connus : seulement le nombre, jamais les types de la
        // correction.
        assessed.tables[0].clue_columns.clear();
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
                .is_some_and(|n| n.starts_with("Exemple : « ") && n.ends_with("» sera supprimé."))
        );
    }

    #[test]
    fn a_removed_value_is_said_removed_not_less_precise() {
        let (s, _) = folder();
        let place = candidate_of(&s, EntityKind::Lieu);
        let age = candidate_of(&s, EntityKind::Age);
        let label = |items: Vec<(usize, String)>| fix_label(&s, &Fix::GeneralizeMany { items });
        assert_eq!(
            label(vec![(place, "province Sud".into()), (age, "*".into())]),
            "Rendre moins précise 1 valeur (lieu), retirer 1 valeur (âge)"
        );
        assert_eq!(
            label(vec![(age, "*".into()), (age, "*".into())]),
            "Retirer 2 valeurs (âge)"
        );
        // Une forme encore lisible en partie reste « moins précise ».
        assert_eq!(
            label(vec![(place, "98***".into())]),
            "Rendre moins précise 1 valeur (lieu)"
        );
        let one = Fix::Generalize {
            value_id: age,
            to: "*".into(),
        };
        let said = fix_label(&s, &one);
        assert!(
            said.starts_with("Retirer « ") && said.ends_with(" (âge)"),
            "{said}"
        );
        // Dans la liste des changements : « 54 → supprimé ».
        assert_eq!(shown_form("*"), "supprimé");
        assert_eq!(shown_form("98***"), "98***");
        assert_eq!(shown_form("50 à 59 ans"), "50 à 59 ans");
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

    // --- Détail d'un point : lignes concernées et changements -----------------

    /// Dossier dont l'analyse contient ces valeurs (ajoutées à la main) ; rend
    /// leurs identifiants dans le même ordre.
    fn with_values(values: &[(EntityKind, &str)]) -> (AnonymizeState, Vec<usize>) {
        let mut s = AnonymizeState::default();
        s.add_files(
            [FileEntry::new(PathBuf::from("C:/d/a.txt"), Some(1))],
            &["txt"],
        );
        let _ = s.begin_analysis();
        let inputs = vec![InputFile::new("a.txt", b"Texte".to_vec())];
        let session = Session::new();
        let mut a = engine().analyze(&inputs, &s.analyze_options(), &session, &NoProgress);
        let ids = values
            .iter()
            .map(|(k, v)| a.add_manual(*k, v).unwrap_or(usize::MAX))
            .collect();
        assert!(s.analysis_done(inputs, Vec::new(), a, &session));
        (s, ids)
    }

    /// `n` valeurs « Lieu 1 », « Lieu 2 »… de type lieu.
    fn with_places(n: usize) -> (AnonymizeState, Vec<usize>) {
        let owned: Vec<String> = (1..=n).map(|i| format!("Lieu {i}")).collect();
        let refs: Vec<(EntityKind, &str)> = owned
            .iter()
            .map(|v| (EntityKind::Lieu, v.as_str()))
            .collect();
        with_values(&refs)
    }

    /// Changements de la liste, dans l'ordre d'affichage.
    fn all_changes(list: &ChangeList) -> Vec<(String, String)> {
        list.changes().cloned().collect()
    }

    #[test]
    fn changes_are_listed_without_duplicates_and_all_shown() {
        let (st, ids) = with_places(14);
        // Le même changement deux fois : un seul.
        let mut items: Vec<(usize, String)> = ids.iter().map(|id| (*id, "*".to_owned())).collect();
        items.push((ids[0], "*".to_owned()));
        let list = fix_changes(&st, &Fix::GeneralizeMany { items }).unwrap();
        assert_eq!(list.kind, ChangeKind::Generalize);
        assert_eq!(list.total, 14);
        // Tous les changements, sans plafond ni « et N autres ».
        let shown = all_changes(&list);
        assert_eq!(shown.len(), 14);
        assert_eq!(shown[0], ("Lieu 1".to_owned(), "*".to_owned()));
        assert_eq!(shown[13], ("Lieu 14".to_owned(), "*".to_owned()));
        // Un seul type : un seul sous-titre.
        assert_eq!(list.groups.len(), 1);
        assert_eq!(list.groups[0].label, "Lieu");
        assert_eq!(list.lines(), 15);
        assert_eq!(changes_toggle_label(&list), "Voir les 14 changements");
    }

    #[test]
    fn changes_are_grouped_by_kind_in_order_of_first_appearance() {
        let (st, ids) = with_values(&[
            (EntityKind::Fonction, "gérante"),
            (EntityKind::Date, "12 mai 1981"),
            (EntityKind::Fonction, "comptable"),
            (EntityKind::Montant, "1 250 €"),
            (EntityKind::Date, "3 juin 2026"),
        ]);
        let items = ids.iter().map(|id| (*id, "*".to_owned())).collect();
        let list = fix_changes(&st, &Fix::GeneralizeMany { items }).unwrap();
        let labels: Vec<&str> = list.groups.iter().map(|g| g.label.as_str()).collect();
        assert_eq!(labels, ["Fonction", "Date", "Montant"]);
        let values = |i: usize| -> Vec<&str> {
            list.groups[i]
                .changes
                .iter()
                .map(|(from, _)| from.as_str())
                .collect()
        };
        assert_eq!(values(0), ["gérante", "comptable"]);
        assert_eq!(values(1), ["12 mai 1981", "3 juin 2026"]);
        assert_eq!(values(2), ["1 250 €"]);
        assert_eq!(list.total, 5);
        assert_eq!(list.lines(), 8, "trois sous-titres, cinq changements");
        // Le détail ne passe pas par le Debug, ni les types ni les valeurs.
        let dbg = format!("{list:?} {:?}", list.groups[0]);
        assert!(
            !dbg.contains("Fonction") && !dbg.contains("gérante"),
            "{dbg}"
        );
    }

    #[test]
    fn a_long_list_of_changes_takes_two_columns_when_the_width_allows() {
        let gap = 24.0;
        let wide = 2.0 * CHANGES_COLUMN_MIN_W + gap;
        // Jusqu'à 20 lignes : une colonne, quelle que soit la largeur.
        assert_eq!(change_columns(CHANGES_ONE_COLUMN_MAX, 2000.0, gap), 1);
        // Au-delà : deux colonnes si elles tiennent.
        assert_eq!(change_columns(CHANGES_ONE_COLUMN_MAX + 1, wide, gap), 2);
        assert_eq!(change_columns(80, 2000.0, gap), 2);
        // À la largeur minimale de la fenêtre (900 points, la liste a moins de
        // 800 points), une seule colonne.
        assert_eq!(change_columns(80, wide - 1.0, gap), 1);
        // Une colonne se lit de haut en bas, puis la suivante.
        assert_eq!(first_column_len(7, 2), 4);
        assert_eq!(first_column_len(8, 2), 4);
        assert_eq!(first_column_len(1, 2), 1);
        assert_eq!(first_column_len(5, 1), 5);
        assert_eq!(first_column_len(5, 0), 5, "jamais de division par zéro");
        // Les sous-titres comptent : 19 changements de deux types font 21 lignes.
        let owned: Vec<String> = (1..=18).map(|i| format!("Lieu {i}")).collect();
        let mut values: Vec<(EntityKind, &str)> = owned
            .iter()
            .map(|v| (EntityKind::Lieu, v.as_str()))
            .collect();
        values.push((EntityKind::Age, "54"));
        let (st, ids) = with_values(&values);
        let items = ids.iter().map(|id| (*id, "*".to_owned())).collect();
        let list = fix_changes(&st, &Fix::GeneralizeMany { items }).unwrap();
        assert_eq!((list.total, list.groups.len()), (19, 2));
        assert_eq!(list.lines(), 21);
        assert_eq!(change_columns(list.lines(), wide, gap), 2);
    }

    #[test]
    fn a_short_list_of_changes_is_shown_whole() {
        let (st, ids) = with_places(3);
        let items = vec![
            (ids[0], "Province Sud".to_owned()),
            (ids[1], "Province Sud".to_owned()),
            (ids[2], "*".to_owned()),
        ];
        let list = fix_changes(&st, &Fix::GeneralizeMany { items }).unwrap();
        assert_eq!(list.total, 3);
        assert_eq!(
            all_changes(&list),
            [
                ("Lieu 1".to_owned(), "Province Sud".to_owned()),
                ("Lieu 2".to_owned(), "Province Sud".to_owned()),
                ("Lieu 3".to_owned(), "*".to_owned()),
            ]
        );
        // Une seule valeur, une valeur inconnue, une correction qui dit tout.
        let one = vec![(ids[0], "*".to_owned())];
        let list = fix_changes(&st, &Fix::GeneralizeMany { items: one }).unwrap();
        assert_eq!(changes_toggle_label(&list), "Voir le changement");
        let unknown = vec![(usize::MAX, "*".to_owned())];
        assert!(fix_changes(&st, &Fix::GeneralizeMany { items: unknown }).is_none());
        assert!(fix_changes(&st, &Fix::Mask { value_id: ids[0] }).is_none());
        let to = "*".to_owned();
        assert!(
            fix_changes(
                &st,
                &Fix::Generalize {
                    value_id: ids[0],
                    to
                }
            )
            .is_none()
        );
    }

    #[test]
    fn suppressed_rows_list_the_values_they_mask() {
        let (st, ids) = with_places(2);
        let fix = Fix::SuppressRows {
            table: 0,
            rows: vec![3, 5],
            value_ids: ids.clone(),
        };
        let list = fix_changes(&st, &fix).unwrap();
        assert_eq!(list.kind, ChangeKind::Mask);
        assert_eq!(list.total, 2);
        let shown = all_changes(&list);
        assert_eq!(shown[0].0, "Lieu 1");
        // La balise que le fichier contiendra, sinon « masquée ».
        let tag = st
            .tag_preview
            .get(&ids[0])
            .map_or_else(|| "masquée".to_owned(), |t| t.to_string());
        assert_eq!(shown[0].1, tag);
        assert_eq!(changes_toggle_label(&list), "Voir les 2 valeurs masquées");
        // Groupées par type, comme les changements d'une correction.
        assert_eq!(list.groups.len(), 1);
        assert_eq!(list.groups[0].label, "Lieu");
    }

    /// Groupe d'un tableau de test : rang, lignes, indices.
    type TestGroup = (usize, u64, Vec<(EntityKind, usize)>);

    /// Évaluation du tableau `patients()` dont les groupes `(rang, lignes,
    /// indices)` sont ceux de `groups`.
    fn assessed_with_groups(groups: &[TestGroup]) -> Assessed {
        let mut assessed = patients();
        assessed.assessment.subjects = groups
            .iter()
            .map(|(g, size, clues)| SubjectReport {
                subject: group(*g),
                clues: clues.clone(),
                group_estimate: Some(*size),
                rows: Vec::new(),
                passed: [false, true, true],
            })
            .collect();
        assessed
    }

    /// Donne au tableau de test ses lignes en échec : groupe, numéro, valeurs.
    fn with_lines(assessed: &mut Assessed, headers: &[&str], lines: &[(usize, u64, &[&str])]) {
        assessed.tables[0].failing = Arc::new(FailingLines {
            headers: headers.iter().map(|h| (*h).to_owned()).collect(),
            lines: lines
                .iter()
                .map(|(group, number, cells)| FailingLine {
                    group: *group,
                    number: *number,
                    cells: cells.iter().map(|c| (*c).to_owned()).collect(),
                })
                .collect(),
        });
    }

    #[test]
    fn rows_show_each_line_with_its_number_and_real_values() {
        let mut assessed = assessed_with_groups(&[]);
        with_lines(
            &mut assessed,
            &["Commune", "Âge", "Sexe"],
            &[
                (0, 4, &["Nouméa", "44", "F"]),
                (1, 7, &["Païta", "61", "M"]),
                (2, 9, &["Koné", "30", "F"]),
                (1, 12, &["Païta", "61", "M"]),
            ],
        );
        let rows = clue_rows(&assessed, &[group(0), group(1)]).unwrap();
        assert_eq!(rows.headers, ["Commune", "Âge", "Sexe"]);
        // Une ligne du fichier par ligne, dans l'ordre ; pas le groupe 2.
        let numbers: Vec<u64> = rows.rows.iter().map(|r| r.number).collect();
        assert_eq!(numbers, [4, 7, 12]);
        assert_eq!((rows.total, rows.hidden), (3, 0));
        assert_eq!(rows.rows[1].cells, ["Païta", "61", "M"]);
        assert_eq!(
            rows_toggle_label(rows.total),
            "Voir les 3 lignes concernées"
        );
        assert_eq!(rows_toggle_label(1), "Voir la ligne concernée");
    }

    #[test]
    fn rows_are_capped_and_the_rest_is_counted() {
        let mut assessed = assessed_with_groups(&[]);
        let lines: Vec<(usize, u64, &[&str])> = (0..15)
            .map(|i| (i, i as u64 + 2, ["Nouméa"].as_slice()))
            .collect();
        with_lines(&mut assessed, &["Commune"], &lines);
        let refs: Vec<SubjectRef> = (0..15).map(group).collect();
        let rows = clue_rows(&assessed, &refs).unwrap();
        assert_eq!(rows.rows.len(), DETAIL_MAX);
        assert_eq!(rows.total, 15);
        assert_eq!(rows.hidden, 5);
        assert_eq!(more_rows_line(rows.hidden), "et 5 autres lignes");
        assert_eq!(more_rows_line(1), "et 1 autre ligne");
    }

    #[test]
    fn no_line_to_show_means_no_row_detail() {
        let mut assessed = assessed_with_groups(&[(0, 2, Vec::new())]);
        assert!(clue_rows(&assessed, &[group(0)]).is_none());
        // Aucune colonne d'indice, groupe inconnu, ou sujet qui n'est pas un tableau.
        with_lines(&mut assessed, &[], &[(0, 2, &[])]);
        assert!(clue_rows(&assessed, &[group(0)]).is_none());
        with_lines(&mut assessed, &["Commune"], &[(0, 2, &["Nouméa"])]);
        let others = [group(9), SubjectRef::Person { value_id: 1 }];
        assert!(clue_rows(&assessed, &others).is_none());
    }

    #[test]
    fn a_merged_point_lists_the_rows_of_all_its_groups() {
        let (st, ids) = with_values(&[
            (EntityKind::Lieu, "Nouméa"),
            (EntityKind::Lieu, "Païta"),
            (EntityKind::Lieu, "Koné"),
        ]);
        let fix = Fix::GeneralizeMany {
            items: vec![(ids[0], "*".into()), (ids[1], "*".into())],
        };
        let mut assessed = assessed_with_groups(&[
            (2, 1, vec![(EntityKind::Lieu, ids[0])]),
            (4, 2, vec![(EntityKind::Lieu, ids[1])]),
            (6, 3, vec![(EntityKind::Lieu, ids[2])]),
        ]);
        assessed.assessment.failures = vec![
            small(2, 1, vec![fix]),
            small(4, 2, Vec::new()),
            small(6, 3, Vec::new()),
        ];
        with_lines(
            &mut assessed,
            &["Commune"],
            &[
                (2, 2, &["Nouméa"]),
                (4, 3, &["Païta"]),
                (6, 4, &["Koné"]),
                (4, 5, &["Païta"]),
                (6, 6, &["Koné"]),
                (6, 7, &["Koné"]),
            ],
        );
        let views = subjects(&st, &assessed);
        assert_eq!(views.len(), 1);
        let v = &views[0];
        let rows = v.rows.as_ref().unwrap();
        assert_eq!(rows.total, 6, "les 6 lignes du point");
        let shown: Vec<&str> = rows.rows.iter().map(|r| r.cells[0].as_str()).collect();
        assert_eq!(shown, ["Nouméa", "Païta", "Koné", "Païta", "Koné", "Koné"]);
        assert_eq!(v.changes.len(), v.fixes.len());
        let list = v.changes[0].as_ref().unwrap();
        assert_eq!(
            list.changes().next(),
            Some(&("Nouméa".to_owned(), "*".to_owned()))
        );
    }

    #[test]
    fn the_detail_never_reaches_the_debug_output() {
        let (st, ids) = with_places(2);
        let mut assessed = assessed_with_groups(&[(0, 2, vec![(EntityKind::Lieu, ids[0])])]);
        with_lines(&mut assessed, &["Lieu"], &[(0, 2, &["Lieu 1"])]);
        let rows = clue_rows(&assessed, &[group(0)]).unwrap();
        let items = vec![(ids[0], "Secret".to_owned())];
        let list = fix_changes(
            &st,
            &Fix::GeneralizeMany {
                items: items.clone(),
            },
        )
        .unwrap();
        assessed.assessment.failures = vec![small(0, 2, vec![Fix::GeneralizeMany { items }])];
        let view = subjects(&st, &assessed).remove(0);
        assert!(view.rows.is_some() && view.changes[0].is_some());
        for dbg in [
            format!("{rows:?} {:?}", rows.rows[0]),
            format!(
                "{:?} {:?}",
                assessed.tables, assessed.tables[0].failing.lines
            ),
            format!("{list:?}"),
            format!("{view:?}"),
        ] {
            assert!(!dbg.contains("Lieu") && !dbg.contains("Secret"), "{dbg}");
        }
    }

    #[test]
    fn details_open_and_close_one_by_one_and_a_new_analysis_closes_them() {
        let mut b = BilanState::default();
        let (g0, g1) = (group(0), group(1));
        assert!(!b.detail_open(&g0, DetailPart::Rows));
        b.toggle_detail(&g0, DetailPart::Rows);
        b.toggle_detail(&g0, DetailPart::Changes(0));
        assert!(b.detail_open(&g0, DetailPart::Rows));
        assert!(b.detail_open(&g0, DetailPart::Changes(0)));
        assert!(!b.detail_open(&g1, DetailPart::Rows));
        b.toggle_detail(&g0, DetailPart::Rows);
        assert!(!b.detail_open(&g0, DetailPart::Rows));
        assert!(b.detail_open(&g0, DetailPart::Changes(0)));
        b.reset();
        assert!(!b.detail_open(&g0, DetailPart::Changes(0)));
    }
}
