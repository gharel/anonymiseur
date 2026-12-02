//! Fiche d'évaluation (section 4.5 du plan de la V2, § 41 des lignes
//! directrices 02/2026 du CEPD) : document Markdown à conserver avec le dossier.
//!
//! La fiche ne contient que des balises, des catégories et des nombres : jamais
//! une valeur réelle ni une forme généralisée. Seuls les champs saisis par
//! l'utilisateur (base légale, finalité, justifications) et, s'il le demande,
//! les noms des fichiers y sont repris tels quels. Le mot « anonyme » n'y
//! figure que si le verdict est `Verdict::Anonymous` (invariant 9) : ailleurs,
//! il est retiré même des champs saisis.
//!
//! Le module fournit aussi ce qui accompagne la fiche : l'empreinte SHA-256
//! de chaque fichier produit (dans la fiche), un rappel de réévaluation au
//! format iCalendar ([`reassessment_ics`]) et une ligne du registre local des
//! traitements ([`RegisterEntry`], [`append_register`]). Ni le rappel ni le
//! registre ne contiennent de nom de fichier ou de valeur (invariant 3).

use crate::analysis::Analysis;
use crate::error::extension_of;
use crate::evaluation::Techniques;
use anon_core::assess::{K_MIN_DEFAULT, REASSESS_MONTHS};
use anon_core::{
    Approach, Assessment, ContextAnswers, Criterion, EntityKind, FailureReason, Goal, Recipient,
    SubjectRef, Tag, Verdict,
};
use anon_dict::hierarchy::max_level;
use anon_vault::retention::add_months;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::io::Write;
use std::path::Path;

/// Nombre maximal de sujets détaillés dans le tableau de la fiche (les autres
/// sont comptés).
pub const FICHE_MAX_SUBJECTS: usize = 200;

/// Mot réservé au verdict d'anonymat (invariant 9).
const RESERVED_WORD: &str = "anonyme";
/// Remplace le mot réservé dans un champ saisi quand le verdict ne le permet pas.
const RESERVED_WORD_REPLACEMENT: &str = "[terme retiré]";

/// Document traité, tel que la fiche le mentionne.
#[derive(Clone, PartialEq, Eq)]
pub struct FicheDocument {
    /// Extension en minuscules (vide pour un texte collé).
    pub extension: String,
    /// Nom du fichier, seulement si l'utilisateur a demandé à le faire figurer.
    pub name: Option<String>,
}

impl fmt::Debug for FicheDocument {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FicheDocument")
            .field("extension", &self.extension)
            .field("name", &self.name.is_some())
            .finish()
    }
}

/// Fichier produit, tel que la fiche le mentionne : son empreinte, toujours ;
/// son nom, seulement si l'utilisateur l'a demandé.
#[derive(Clone, PartialEq, Eq)]
pub struct FicheOutput {
    pub name: Option<String>,
    /// SHA-256 du fichier écrit, en hexadécimal minuscule.
    pub sha256: String,
}

impl fmt::Debug for FicheOutput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FicheOutput")
            .field("name", &self.name.is_some())
            .field("sha256", &self.sha256)
            .finish()
    }
}

/// Renseignements de la fiche qui ne viennent pas de l'évaluation elle-même.
#[derive(Clone, PartialEq)]
pub struct FicheMeta {
    /// Date de l'évaluation, `AAAA-MM-JJ`.
    pub date: String,
    pub tool_version: String,
    pub goal: Goal,
    pub recipient: Recipient,
    /// Réponses aux questions de l'approche contextuelle.
    pub answers: ContextAnswers,
    /// Justification des réponses qui écartent un risque (saisie).
    pub answers_justification: String,
    pub documents: Vec<FicheDocument>,
    /// Fichiers produits et leur empreinte (vide avant l'enregistrement).
    pub outputs: Vec<FicheOutput>,
    /// Nom de l'organisation (saisi, ou fixé par l'organisation).
    pub organization: String,
    /// Base légale de l'anonymisation (saisie, § 38).
    pub legal_basis: String,
    /// Finalité (saisie).
    pub purpose: String,
    /// Risques résiduels acceptés (saisis).
    pub accepted_risks: String,
    /// Justification des risques acceptés (saisie).
    pub risks_justification: String,
    pub techniques: Techniques,
    /// Balise de chaque valeur masquée (identifiant de valeur → balise), pour
    /// désigner les personnes.
    pub tags: BTreeMap<usize, Tag>,
}

impl fmt::Debug for FicheMeta {
    /// N'affiche ni les champs saisis ni les noms de fichiers.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FicheMeta")
            .field("date", &self.date)
            .field("tool_version", &self.tool_version)
            .field("goal", &self.goal)
            .field("recipient", &self.recipient)
            .field("answers", &self.answers)
            .field("documents", &self.documents)
            .field("outputs", &self.outputs)
            .field("techniques", &self.techniques)
            .field("tags", &self.tags.len())
            .finish_non_exhaustive()
    }
}

impl FicheMeta {
    /// Fiche préremplie à partir de l'analyse et de l'évaluation, datée de
    /// `date` (`AAAA-MM-JJ`, par exemple `anon_vault::retention::today()`).
    /// Les noms des fichiers n'y figurent que si `with_file_names`. Les champs
    /// saisis (base légale, finalité, justifications) restent vides.
    pub fn new(
        analysis: &Analysis,
        assessment: &Assessment,
        date: &str,
        with_file_names: bool,
    ) -> Self {
        Self {
            date: date.to_string(),
            tool_version: env!("CARGO_PKG_VERSION").to_string(),
            goal: assessment.settings.goal,
            recipient: assessment.settings.recipient,
            answers: assessment.settings.answers,
            answers_justification: String::new(),
            documents: analysis
                .files
                .iter()
                .map(|f| FicheDocument {
                    extension: extension_of(&f.name),
                    name: with_file_names.then(|| f.name.clone()),
                })
                .collect(),
            outputs: Vec::new(),
            organization: String::new(),
            legal_basis: String::new(),
            purpose: String::new(),
            accepted_risks: String::new(),
            risks_justification: String::new(),
            techniques: analysis.techniques(),
            tags: analysis.preview_tags(&analysis.base).into_iter().collect(),
        }
    }
}

/// `AAAA-MM-JJ` → `JJ/MM/AAAA` ; une date mal formée est reprise telle quelle.
fn french_date(date: &str) -> String {
    match date.split('-').collect::<Vec<_>>().as_slice() {
        [y, m, d] if y.len() == 4 && m.len() == 2 && d.len() == 2 => format!("{d}/{m}/{y}"),
        _ => date.to_string(),
    }
}

fn plural(n: usize, one: &str, many: &str) -> String {
    if n > 1 {
        format!("{n} {many}")
    } else {
        format!("{n} {one}")
    }
}

/// Destinataire dans une phrase (« pour un assistant IA grand public »).
fn recipient_phrase(r: Recipient) -> &'static str {
    match r {
        Recipient::PublicAi => "un assistant IA grand public",
        Recipient::OrganizationAi => "l'IA de votre organisation, sous contrat",
        Recipient::ExternalShare => "un partage externe",
        Recipient::Publication => "une publication ouverte",
    }
}

fn goal_detail(g: Goal) -> &'static str {
    match g {
        Goal::Mask => "pseudonymisation, réversible avec la clé de restauration",
        Goal::Anonymize => "aucune clé de restauration créée",
    }
}

fn approach_detail(a: Approach) -> &'static str {
    match a {
        Approach::Simplified => "toute voie de réidentification compte, quel que soit l'attaquant",
        Approach::Contextual => {
            "les réponses sur le destinataire, consignées ci-dessous, écartent certains risques"
        }
    }
}

/// Type de document (singulier, pluriel) d'après l'extension.
fn document_kind(ext: &str) -> (&'static str, &'static str) {
    match ext {
        "docx" | "docm" | "dotx" => ("document Word", "documents Word"),
        "xlsx" | "xlsm" | "xltx" => ("classeur Excel", "classeurs Excel"),
        "pptx" | "pptm" | "potx" => ("présentation PowerPoint", "présentations PowerPoint"),
        "odt" => ("texte OpenDocument", "textes OpenDocument"),
        "ods" => ("classeur OpenDocument", "classeurs OpenDocument"),
        "odp" => ("présentation OpenDocument", "présentations OpenDocument"),
        "pdf" => ("document PDF", "documents PDF"),
        "png" | "jpg" | "jpeg" | "gif" | "bmp" | "tif" | "tiff" | "webp" => ("image", "images"),
        "csv" | "tsv" => ("tableau CSV", "tableaux CSV"),
        "" => ("texte collé", "textes collés"),
        _ => ("fichier texte", "fichiers texte"),
    }
}

/// Niveau de généralisation en clair (hiérarchies d'`anon_dict::hierarchy`).
fn level_label(kind: EntityKind, level: Option<u8>) -> String {
    let Some(level) = level else {
        return "forme choisie à la main".into();
    };
    if level > max_level(kind) {
        return "valeur remplacée par « * »".into();
    }
    let named = match (kind, level) {
        (EntityKind::Date | EntityKind::DateNaiss, 1) => "mois et année",
        (EntityKind::Date | EntityKind::DateNaiss, 2) => "année",
        (EntityKind::Date | EntityKind::DateNaiss, 3) => "décennie",
        (EntityKind::Age, 1) => "tranche de 5 ans",
        (EntityKind::Age, 2) => "tranche de 10 ans",
        (EntityKind::Lieu, 1) => "département, province ou code postal à deux chiffres",
        (EntityKind::Lieu, 2) => "région",
        (EntityKind::Lieu, 3) => "territoire",
        (EntityKind::Montant, 1) => "tranche du premier chiffre",
        (EntityKind::Montant, 2) => "ordre de grandeur",
        (EntityKind::Montant, 3) => "deux ordres de grandeur",
        (EntityKind::Fonction, 1) => "catégorie plus large",
        (EntityKind::Fonction, 2) => "« professionnel »",
        _ => "",
    };
    if named.is_empty() {
        format!("niveau {level}")
    } else {
        format!("niveau {level}, {named}")
    }
}

/// Champ saisi par l'utilisateur : une ligne, `|` neutralisé, mot réservé
/// retiré si le verdict ne le permet pas.
fn user_text(s: &str, anonymous: bool) -> String {
    let flat = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let flat = flat.replace('|', "/");
    if anonymous {
        return flat;
    }
    flat.split(' ')
        .map(|w| {
            if anon_replace::key(w).contains(RESERVED_WORD) {
                RESERVED_WORD_REPLACEMENT
            } else {
                w
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn filled(s: &str, anonymous: bool) -> String {
    let t = user_text(s, anonymous);
    if t.trim().is_empty() {
        "à compléter".into()
    } else {
        t
    }
}

fn yes_no(v: Option<bool>) -> &'static str {
    match v {
        Some(true) => "oui",
        Some(false) => "non",
        None => "sans réponse (approche simplifiée sur ce point)",
    }
}

fn subject_label(subject: &SubjectRef, meta: &FicheMeta) -> String {
    match subject {
        SubjectRef::Person { value_id } => match meta.tags.get(value_id) {
            Some(tag) => format!("`{tag}`"),
            None => format!("personne non masquée (réf. {value_id})"),
        },
        SubjectRef::TableGroup { table, group } => format!(
            "tableau {}, groupe {}",
            table.saturating_add(1),
            group.saturating_add(1)
        ),
        SubjectRef::Image { file, media } => {
            format!("image `{media}` (document {})", file.saturating_add(1))
        }
    }
}

fn reason_text(subject: &SubjectRef, reason: &FailureReason, k_min: u32) -> String {
    match reason {
        FailureReason::DirectIdentifier { kind } => {
            format!("identifiant direct visible ({})", kind.label())
        }
        FailureReason::SmallGroup { estimate } => {
            let n = usize::try_from(*estimate).unwrap_or(usize::MAX);
            let size = match subject {
                SubjectRef::TableGroup { .. } => plural(n, "ligne", "lignes"),
                _ => format!("estimé à {}", plural(n, "personne", "personnes")),
            };
            format!("groupe de {size}, moins de {k_min}")
        }
        FailureReason::StableIdentifier { kind } => {
            format!("identifiant stable visible ({})", kind.label())
        }
        FailureReason::SensitiveLinked { kind } => format!(
            "donnée sensible ou événement personnel ({}) lié à une personne isolable",
            kind.label()
        ),
        FailureReason::HomogeneousGroup { column } => format!(
            "valeur sensible commune à tout le groupe (colonne {})",
            column.saturating_add(1)
        ),
        FailureReason::FaceVisible => "visage visible".into(),
        FailureReason::FacesNotChecked => {
            "visages non vérifiés (édition sans détection des visages)".into()
        }
    }
}

fn verdict_text(a: &Assessment, meta: &FicheMeta) -> String {
    let to = recipient_phrase(meta.recipient);
    let date = french_date(&meta.date);
    let approach = a.approach.label().to_lowercase();
    match a.verdict {
        Verdict::Anonymous => {
            let mut s = format!("Anonyme pour {to}, évaluation du {date}, {approach}.");
            if meta.goal == Goal::Mask {
                s.push_str(
                    " Pour vous, qui gardez la clé de restauration, le dossier reste une \
                     donnée personnelle (pseudonymisation).",
                );
            }
            s
        }
        Verdict::Reidentifiable { subjects } => format!(
            "{} pour {to} : le dossier reste une donnée personnelle (un seul sujet \
             reconnaissable suffit, § 36). Évaluation du {date}, {approach}.",
            if subjects > 1 {
                format!("{subjects} sujets restent reconnaissables")
            } else {
                format!("{subjects} sujet reste reconnaissable")
            }
        ),
        Verdict::Inconclusive => format!(
            "Évaluation non concluante pour {to} : des images n'ont pas pu être vérifiées \
             (visages non vérifiés). Le dossier reste traité comme une donnée personnelle. \
             Évaluation du {date}, {approach}."
        ),
    }
}

/// Fiche d'évaluation au format Markdown.
pub fn render_markdown(assessment: &Assessment, meta: &FicheMeta) -> String {
    let anonymous = assessment.verdict == Verdict::Anonymous;
    let k_min = assessment.settings.k_min;
    let mut md = String::new();
    let mut line = |s: &str| {
        md.push_str(s);
        md.push('\n');
    };

    line("# Fiche d'évaluation");
    line("");
    line(&format!(
        "Évaluation du {} · Anonymiseur {}",
        french_date(&meta.date),
        meta.tool_version
    ));
    line("");
    line("## Conclusion");
    line("");
    line(&verdict_text(assessment, meta));
    line("");

    line("## Contexte");
    line("");
    line("| Élément | Valeur |");
    line("|---|---|");
    let organization = user_text(&meta.organization, anonymous);
    if !organization.trim().is_empty() {
        line(&format!("| Organisation | {organization} |"));
    }
    line(&format!(
        "| Objectif | {} ({}) |",
        meta.goal.label(),
        goal_detail(meta.goal)
    ));
    line(&format!("| Destinataire | {} |", meta.recipient.label()));
    line(&format!(
        "| Approche | {} : {} |",
        assessment.approach.label(),
        approach_detail(assessment.approach)
    ));
    let below = if k_min < K_MIN_DEFAULT {
        format!(", moins prudent que la recommandation ({K_MIN_DEFAULT})")
    } else {
        String::new()
    };
    line(&format!(
        "| Taille minimale d'un groupe | {}{below} |",
        plural(
            usize::try_from(k_min).unwrap_or(usize::MAX),
            "personne",
            "personnes"
        )
    ));
    line(
        "| Référentiel | Projet de lignes directrices 02/2026 du CEPD sur l'anonymisation \
         (version 1.0 du 7 juillet 2026, soumise à consultation) : isolement, recoupement, \
         déduction ; approche simplifiée de la version 2.0 de l'outil |",
    );
    line("");
    if assessment.approach == Approach::Contextual {
        line("### Réponses sur le destinataire");
        line("");
        line(&format!(
            "- Le destinataire connaît-il les personnes ? {}",
            yes_no(meta.answers.recipient_knows_people)
        ));
        line(&format!(
            "- Le document sera-t-il publié ? {}",
            yes_no(meta.answers.published)
        ));
        line(&format!(
            "- D'autres documents du même dossier lui seront-ils envoyés ? {}",
            yes_no(meta.answers.other_documents)
        ));
        line(&format!(
            "- Justification : {}",
            filled(&meta.answers_justification, anonymous)
        ));
        line("");
    }

    line("## Documents traités");
    line("");
    let mut kinds: BTreeMap<(&str, &str), usize> = BTreeMap::new();
    for d in &meta.documents {
        let n = kinds.entry(document_kind(&d.extension)).or_insert(0);
        *n = n.saturating_add(1);
    }
    if kinds.is_empty() {
        line("Aucun document.");
    }
    for ((one, many), n) in &kinds {
        line(&format!("- {}", plural(*n, one, many)));
    }
    let names: Vec<String> = meta
        .documents
        .iter()
        .filter_map(|d| d.name.as_deref())
        .map(|n| user_text(n, anonymous))
        .collect();
    if !names.is_empty() {
        line("");
        line("Noms des fichiers (mentionnés à votre demande) :");
        line("");
        for n in names {
            line(&format!("- {n}"));
        }
    }
    line("");

    if !meta.outputs.is_empty() {
        line("## Fichiers produits");
        line("");
        line(
            "Empreinte SHA-256 de chaque fichier enregistré : elle permet de vérifier plus \
             tard qu'un fichier est bien celui qui a été évalué.",
        );
        line("");
        line("| Fichier | SHA-256 |");
        line("|---|---|");
        for (i, o) in meta.outputs.iter().enumerate() {
            let name = o
                .name
                .as_deref()
                .map(|n| user_text(n, anonymous))
                .unwrap_or_else(|| format!("fichier {}", i.saturating_add(1)));
            line(&format!("| {name} | `{}` |", o.sha256));
        }
        line("");
    }

    line("## Techniques appliquées");
    line("");
    let t = &meta.techniques;
    let masked: usize = t.masked.values().sum();
    if masked > 0 {
        let detail = t
            .masked
            .iter()
            .map(|(k, n)| format!("{} : {n}", k.label()))
            .collect::<Vec<_>>()
            .join(", ");
        line(&format!(
            "- Masquage (remplacement par une balise) : {} ({detail})",
            plural(masked, "valeur", "valeurs")
        ));
    }
    if !t.generalized.is_empty() {
        line("- Rendre moins précis (généralisation) :");
        for ((kind, level), n) in &t.generalized {
            line(&format!(
                "  - {}, {} : {}",
                kind.label(),
                level_label(*kind, *level),
                plural(*n, "valeur", "valeurs")
            ));
        }
    }
    if t.suppressed_rows > 0 {
        line(&format!(
            "- Suppression de lignes : {} (indices masqués, lignes retirées de l'évaluation)",
            plural(t.suppressed_rows, "ligne", "lignes")
        ));
    }
    if t.masked_regions > 0 {
        line(&format!("- Zones d'image masquées : {}", t.masked_regions));
    }
    if masked == 0 && t.generalized.is_empty() && t.suppressed_rows == 0 && t.masked_regions == 0 {
        line("Aucune technique appliquée.");
    }
    line("");

    line("## Résultat par critère");
    line("");
    line("| Critère | Sujets qui passent | Sujets en échec |");
    line("|---|---|---|");
    for c in Criterion::ALL {
        let (ok, ko) = assessment.summary(c);
        line(&format!("| {} | {ok} | {ko} |", c.label()));
    }
    line("");
    for c in Criterion::ALL {
        line(&format!("### {}", c.label()));
        line("");
        let mut any = false;
        for f in assessment.failures_of(c) {
            any = true;
            line(&format!(
                "- {} : {}",
                subject_label(&f.subject, meta),
                reason_text(&f.subject, &f.reason, k_min)
            ));
        }
        if !any {
            line("Aucun échec.");
        }
        line("");
    }

    line("## Sujets évalués");
    line("");
    if assessment.subjects.is_empty() {
        line("Aucun sujet : aucune personne, aucun tableau à évaluer, aucune image.");
    } else {
        line("| Sujet | Isolement | Recoupement | Déduction | Groupe estimé | Indices visibles |");
        line("|---|---|---|---|---|---|");
        for s in assessment.subjects.iter().take(FICHE_MAX_SUBJECTS) {
            let result = |c: Criterion| {
                if s.passed.get(c.index()).copied().unwrap_or(false) {
                    "réussi"
                } else {
                    "échec"
                }
            };
            let clues: BTreeSet<&str> = s.clues.iter().map(|(k, _)| k.label()).collect();
            let clues = if clues.is_empty() {
                "aucun".to_string()
            } else {
                clues.into_iter().collect::<Vec<_>>().join(", ")
            };
            line(&format!(
                "| {} | {} | {} | {} | {} | {clues} |",
                subject_label(&s.subject, meta),
                result(Criterion::Isolation),
                result(Criterion::Linkage),
                result(Criterion::Inference),
                s.group_estimate
                    .map_or_else(|| "non estimé".to_string(), |n| n.to_string()),
            ));
        }
        let rest = assessment.subjects.len().saturating_sub(FICHE_MAX_SUBJECTS);
        if rest > 0 {
            line("");
            line(&format!(
                "Et {} non détaillés ici.",
                plural(rest, "autre sujet", "autres sujets")
            ));
        }
        line("");
        line(
            "Les indices visibles sont ce qu'une IA pourrait croiser pour deviner qui est \
             concerné (§ 82 et 83).",
        );
    }
    line("");

    line("## Risques résiduels acceptés");
    line("");
    line(&format!(
        "- Risques acceptés : {}",
        filled(&meta.accepted_risks, anonymous)
    ));
    line(&format!(
        "- Justification : {}",
        filled(&meta.risks_justification, anonymous)
    ));
    line(
        "- Hors de portée de l'outil : le recoupement avec des données externes qu'il ne \
         connaît pas, et les indices de style (tournures, fautes récurrentes) qui trahissent \
         un auteur.",
    );
    line("");

    line("## Base légale et finalité");
    line("");
    line(&format!(
        "- Base légale : {}",
        filled(&meta.legal_basis, anonymous)
    ));
    line(&format!(
        "- Finalité : {}",
        filled(&meta.purpose, anonymous)
    ));
    line("");

    line("## Réévaluation");
    line("");
    match reassessment_date(&meta.date) {
        Some(d) => line(&format!(
            "Réévaluation conseillée au plus tard le {} ({REASSESS_MONTHS} mois, § 35).",
            french_date(&d)
        )),
        None => line(&format!(
            "Réévaluation conseillée dans {REASSESS_MONTHS} mois (§ 35)."
        )),
    }
    line("");
    line("Réévaluez plus tôt en cas de :");
    line("");
    line("- incident de sécurité ;");
    line("- nouvelle publication de données sur les mêmes personnes ;");
    line("- diffusion plus large que le destinataire prévu.");
    line("");

    line("## Responsabilité");
    line("");
    line(
        "L'outil documente une évaluation prudente, à titre d'aide à la décision ; ses \
         estimations donnent un ordre de grandeur. Le responsable de traitement décide et \
         répond de sa décision (RGPD, art. 5, § 2, et art. 24). Conservez cette fiche avec le \
         dossier (§ 41).",
    );
    line("");
    line("Cette fiche ne contient que des balises, des catégories et des nombres.");
    md
}

/// Date de réévaluation conseillée (`AAAA-MM-JJ`) d'une évaluation datée de
/// `date` : [`REASSESS_MONTHS`] mois plus tard (§ 35).
pub fn reassessment_date(date: &str) -> Option<String> {
    add_months(date, REASSESS_MONTHS)
}

// ---------------------------------------------------------------------------
// Rappel de réévaluation (iCalendar, RFC 5545)
// ---------------------------------------------------------------------------

/// Titre de l'événement du rappel.
pub const REMINDER_TITLE: &str = "Réévaluer le traitement (Anonymiseur)";
/// Description de l'événement du rappel : aucune donnée du dossier.
const REMINDER_DESCRIPTION: &str = "Réévaluation conseillée de l'anonymisation (§ 35 du \
projet de lignes directrices 02/2026 du CEPD). Reprenez la fiche d'évaluation, conservée \
avec le dossier.";
/// Longueur maximale d'une ligne iCalendar, en octets, sans la fin de ligne.
const ICS_LINE_MAX: usize = 75;
/// Longueur maximale de l'identifiant du rappel.
const ICS_UID_MAX: usize = 64;

/// Échappe une valeur de type TEXT (RFC 5545, § 3.3.11).
fn ics_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            ';' => out.push_str("\\;"),
            ',' => out.push_str("\\,"),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            c => out.push(c),
        }
    }
    out
}

/// Plie une ligne à 75 octets au plus (RFC 5545, § 3.1), sans couper un
/// caractère UTF-8 ; chaque ligne finit par CRLF.
fn ics_fold(line: &str, out: &mut String) {
    let mut width = 0;
    for c in line.chars() {
        let n = c.len_utf8();
        if width + n > ICS_LINE_MAX {
            out.push_str("\r\n ");
            // L'espace de continuation compte dans la ligne suivante.
            width = 1;
        }
        out.push(c);
        width += n;
    }
    out.push_str("\r\n");
}

/// Horodatage UTC `AAAAMMJJTHHMMSSZ` bien formé.
fn is_ics_stamp(stamp: &str) -> bool {
    let b = stamp.as_bytes();
    b.len() == 16
        && b.get(8) == Some(&b'T')
        && b.get(15) == Some(&b'Z')
        && b.iter()
            .enumerate()
            .all(|(i, c)| i == 8 || i == 15 || c.is_ascii_digit())
}

/// Rappel de réévaluation au format iCalendar : un seul événement, sur la
/// journée `due` (`AAAA-MM-JJ`), intitulé [`REMINDER_TITLE`], sans nom de
/// fichier ni valeur. `uid` est un identifiant aléatoire (par exemple
/// `anon_vault::random_uid`), `stamp` l'heure de création en UTC
/// (`AAAAMMJJTHHMMSSZ`). Lignes CRLF, pliées à 75 octets. `None` si la date,
/// l'identifiant ou l'horodatage sont mal formés.
pub fn reassessment_ics(due: &str, uid: &str, stamp: &str) -> Option<String> {
    if !anon_vault::retention::is_valid_date(due) {
        return None;
    }
    let day = due.replace('-', "");
    let uid_ok = !uid.is_empty()
        && uid.len() <= ICS_UID_MAX
        && uid.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    if !uid_ok || !is_ics_stamp(stamp) {
        return None;
    }
    let lines = [
        "BEGIN:VCALENDAR".to_owned(),
        "VERSION:2.0".to_owned(),
        "PRODID:-//Skazy Formation//Anonymiseur//FR".to_owned(),
        "CALSCALE:GREGORIAN".to_owned(),
        "METHOD:PUBLISH".to_owned(),
        "BEGIN:VEVENT".to_owned(),
        format!("UID:{uid}@anonymiseur"),
        format!("DTSTAMP:{stamp}"),
        format!("DTSTART;VALUE=DATE:{day}"),
        format!("SUMMARY:{}", ics_text(REMINDER_TITLE)),
        format!("DESCRIPTION:{}", ics_text(REMINDER_DESCRIPTION)),
        "TRANSP:TRANSPARENT".to_owned(),
        "END:VEVENT".to_owned(),
        "END:VCALENDAR".to_owned(),
    ];
    let mut out = String::new();
    for l in &lines {
        ics_fold(l, &mut out);
    }
    Some(out)
}

// ---------------------------------------------------------------------------
// Registre local des traitements (CSV)
// ---------------------------------------------------------------------------

/// Nom du fichier du registre, dans `Documents/Anonymiseur` par défaut.
pub const REGISTER_FILE_NAME: &str = "registre-des-traitements.csv";
/// Colonnes du registre, dans l'ordre.
pub const REGISTER_COLUMNS: [&str; 8] = [
    "Date",
    "Objectif",
    "Destinataire",
    "Verdict du bilan",
    "Nombre de documents",
    "Taille de groupe minimale",
    "Version de l'outil",
    "Empreinte de la fiche (SHA-256)",
];
/// Séparateur des colonnes : le point-virgule, que le tableur ouvre en
/// colonnes avec les réglages français.
const REGISTER_SEPARATOR: char = ';';
/// Marque d'ordre des octets UTF-8, en tête du fichier : le tableur lit les accents.
const UTF8_BOM: char = '\u{feff}';

/// Une ligne du registre : un enregistrement de fiche d'évaluation. Seulement
/// des dates, des catégories, des nombres et une empreinte : jamais un nom de
/// fichier ni une valeur (invariant 3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegisterEntry {
    /// `AAAA-MM-JJ`.
    pub date: String,
    pub goal: Goal,
    pub recipient: Recipient,
    pub verdict: Verdict,
    pub documents: usize,
    pub k_min: u32,
    pub tool_version: String,
    /// SHA-256 de la fiche enregistrée.
    pub fiche_sha256: String,
}

/// Verdict du bilan en quelques mots. « Anonyme » seulement si l'évaluation
/// conclut à l'anonymat (invariant 9).
pub fn verdict_label(v: Verdict) -> String {
    match v {
        Verdict::Anonymous => "Anonyme".to_owned(),
        Verdict::Reidentifiable { subjects } => format!(
            "Donnée personnelle ({})",
            plural(subjects, "sujet reconnaissable", "sujets reconnaissables")
        ),
        Verdict::Inconclusive => "Non concluant (images non vérifiées)".to_owned(),
    }
}

/// Champ CSV : entre guillemets s'il contient le séparateur, un guillemet ou
/// une fin de ligne (guillemets doublés).
fn csv_field(s: &str) -> String {
    if s.contains([REGISTER_SEPARATOR, '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_owned()
    }
}

fn csv_line<S: AsRef<str>>(fields: &[S]) -> String {
    let mut l = fields
        .iter()
        .map(|f| csv_field(f.as_ref()))
        .collect::<Vec<_>>()
        .join(&REGISTER_SEPARATOR.to_string());
    l.push_str("\r\n");
    l
}

/// En-tête du registre (fin de ligne CRLF comprise).
pub fn register_header() -> String {
    csv_line(&REGISTER_COLUMNS)
}

/// Ligne du registre pour `e` (fin de ligne CRLF comprise).
pub fn register_line(e: &RegisterEntry) -> String {
    csv_line(&[
        e.date.clone(),
        e.goal.label().to_owned(),
        e.recipient.label().to_owned(),
        verdict_label(e.verdict),
        e.documents.to_string(),
        e.k_min.to_string(),
        e.tool_version.clone(),
        e.fiche_sha256.clone(),
    ])
}

/// Ajoute la ligne `e` au registre `path`. Un registre absent ou vide est créé
/// avec son en-tête (dossier créé au besoin). Les lignes existantes ne sont
/// jamais réécrites.
pub fn append_register(path: &Path, e: &RegisterEntry) -> std::io::Result<()> {
    if let Some(dir) = path.parent()
        && !dir.as_os_str().is_empty()
    {
        std::fs::create_dir_all(dir)?;
    }
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    let mut text = String::new();
    if file.metadata()?.len() == 0 {
        text.push(UTF8_BOM);
        text.push_str(&register_header());
    }
    text.push_str(&register_line(e));
    file.write_all(text.as_bytes())?;
    file.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry() -> RegisterEntry {
        RegisterEntry {
            date: "2026-12-02".into(),
            goal: Goal::Mask,
            recipient: Recipient::PublicAi,
            verdict: Verdict::Reidentifiable { subjects: 3 },
            documents: 2,
            k_min: 10,
            tool_version: "2.2.0".into(),
            fiche_sha256: "ab".repeat(32),
        }
    }

    #[test]
    fn ics_is_valid_and_holds_no_user_content() {
        let ics = reassessment_ics(
            "2027-06-02",
            "0123456789abcdef0123456789abcdef",
            "20261202T101500Z",
        )
        .unwrap_or_default();
        assert!(ics.starts_with("BEGIN:VCALENDAR\r\nVERSION:2.0\r\n"));
        assert!(ics.ends_with("END:VEVENT\r\nEND:VCALENDAR\r\n"));
        assert_eq!(ics.matches("BEGIN:VEVENT").count(), 1);
        assert!(ics.contains("\r\nDTSTART;VALUE=DATE:20270602\r\n"));
        assert!(ics.contains("\r\nDTSTAMP:20261202T101500Z\r\n"));
        assert!(ics.contains("\r\nUID:0123456789abcdef0123456789abcdef@anonymiseur\r\n"));
        assert!(ics.contains("\r\nSUMMARY:Réévaluer le traitement (Anonymiseur)\r\n"));
        // Toutes les lignes finissent par CRLF, aucune ne dépasse 75 octets.
        assert!(!ics.replace("\r\n", "").contains(['\r', '\n']));
        for l in ics.split("\r\n").filter(|l| !l.is_empty()) {
            assert!(l.len() <= ICS_LINE_MAX, "{l}");
        }
        // Une ligne pliée reprend par une espace ; dépliée, la description entière.
        let unfolded = ics.replace("\r\n ", "");
        assert!(unfolded.contains(
            "DESCRIPTION:Réévaluation conseillée de l'anonymisation (§ 35 du projet de lignes \
directrices 02/2026 du CEPD). Reprenez la fiche d'évaluation\\, conservée avec le dossier.\r\n"
        ));
        // Entrées mal formées : rien.
        assert_eq!(
            reassessment_ics("2027-02-30", "abc", "20261202T101500Z"),
            None
        );
        assert_eq!(
            reassessment_ics("2027-06-02", "a b", "20261202T101500Z"),
            None
        );
        assert_eq!(reassessment_ics("2027-06-02", "abc", "2026-12-02"), None);
        assert_eq!(
            reassessment_date("2026-12-02").as_deref(),
            Some("2027-12-02")
        );
    }

    #[test]
    fn ics_text_is_escaped_and_folded_on_char_boundaries() {
        assert_eq!(ics_text("a,b;c\\d\ne"), "a\\,b\\;c\\\\d\\ne");
        let mut out = String::new();
        let long = "é".repeat(60);
        ics_fold(&long, &mut out);
        for l in out.split("\r\n").filter(|l| !l.is_empty()) {
            assert!(l.len() <= ICS_LINE_MAX);
        }
        assert_eq!(out.replace("\r\n ", "").trim_end(), long);
    }

    #[test]
    fn register_has_a_header_and_one_line_per_record() {
        let dir = std::env::temp_dir().join(format!("anon-engine-registre-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("Anonymiseur").join(REGISTER_FILE_NAME);
        let first = entry();
        let second = RegisterEntry {
            verdict: Verdict::Anonymous,
            goal: Goal::Anonymize,
            documents: 1,
            ..entry()
        };
        assert!(append_register(&path, &first).is_ok());
        assert!(append_register(&path, &second).is_ok());
        let raw = std::fs::read_to_string(&path).unwrap_or_default();
        let text = raw.strip_prefix(UTF8_BOM).unwrap_or_default();
        let lines: Vec<&str> = text.split("\r\n").filter(|l| !l.is_empty()).collect();
        assert_eq!(lines.len(), 3, "{text}");
        assert_eq!(
            lines.first().copied(),
            Some(
                "Date;Objectif;Destinataire;Verdict du bilan;Nombre de documents;Taille de \
groupe minimale;Version de l'outil;Empreinte de la fiche (SHA-256)"
            )
        );
        let expected = format!(
            "2026-12-02;Masquer pour l'IA;Assistant IA grand public;Donnée personnelle \
(3 sujets reconnaissables);2;10;2.2.0;{}",
            "ab".repeat(32)
        );
        assert_eq!(lines.get(1).copied(), Some(expected.as_str()));
        assert!(lines.get(2).is_some_and(|l| l.contains(";Anonyme;1;10;")));
        // « Anonyme » seulement pour le verdict d'anonymat (invariant 9).
        assert!(
            !lines
                .get(1)
                .is_some_and(|l| l.to_lowercase().contains("anonyme"))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn csv_fields_are_quoted_when_needed() {
        assert_eq!(csv_field("a;b"), "\"a;b\"");
        assert_eq!(csv_field("dit \"x\""), "\"dit \"\"x\"\"\"");
        assert_eq!(csv_field("simple"), "simple");
    }

    #[test]
    fn dates_and_levels() {
        assert_eq!(french_date("2026-11-15"), "15/11/2026");
        assert_eq!(french_date("bientôt"), "bientôt");
        assert_eq!(
            level_label(EntityKind::Age, Some(2)),
            "niveau 2, tranche de 10 ans"
        );
        assert_eq!(
            level_label(EntityKind::Age, Some(3)),
            "valeur remplacée par « * »"
        );
        assert_eq!(
            level_label(EntityKind::Lieu, None),
            "forme choisie à la main"
        );
    }

    #[test]
    fn reserved_word_is_removed_from_user_text() {
        assert_eq!(
            user_text("Données ANONYMES | partage", false),
            "Données [terme retiré] / partage"
        );
        assert_eq!(user_text("données anonymes", true), "données anonymes");
        assert_eq!(filled("  ", false), "à compléter");
    }
}
