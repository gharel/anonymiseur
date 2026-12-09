//! Vérification dans le document (maquette B) : document affiché, file
//! « À décider », valeurs sûres repliées sous « Masquées », curseur clavier,
//! sélection de texte (« Masquer partout », « Toujours masquer ») et recherche.
//! Chaque décision passe par l'historique d'annulation de l'état. Sans egui.

use super::anonymize::{AnonymizeState, needs_confirmation};
use super::history::Action;
use super::toasts::count_label;
use anon_core::{EntityKind, Session};
use anon_engine::{Candidate, DocumentView, Span};
use anon_replace::{fold, key};
use std::collections::{HashMap, HashSet};
use std::ops::Range;

/// Caractères gardés de part et d'autre de la valeur dans l'extrait de la file.
pub const EXCERPT_CHARS: usize = 60;
/// Texte recalculé au plus par image après une décision (octets) : sur un long
/// document, le recalcul exact des blocs touchés se répartit sur plusieurs
/// images pour que chacune reste sous 16 ms.
pub const REFRESH_BYTES_PER_FRAME: usize = 8 * 1024;

/// Où se trouve la valeur dans le dossier, pour la carte de décision et le
/// tableau : « 3 fois dans le dossier » ; pour une valeur trouvée seulement
/// dans une image (aucune occurrence dans le texte), le nom du fichier :
/// « dans carte-visite.png ». Les noms de fichiers sont ceux du dossier, jamais
/// le contenu d'un document.
pub fn presence(c: &Candidate) -> String {
    presence_in(c.occurrences, &c.files)
}

/// [`presence`] à partir du nombre d'occurrences et des fichiers de la valeur.
pub fn presence_in(occurrences: usize, files: &[String]) -> String {
    if occurrences > 0 {
        return format!(
            "{} dans le dossier",
            count_label(occurrences, "fois", "fois")
        );
    }
    match files {
        [] => "dans le dossier".to_owned(),
        [only] => format!("dans {only}"),
        [first, rest @ ..] => format!(
            "dans {first} et {}",
            count_label(rest.len(), "autre fichier", "autres fichiers")
        ),
    }
}

/// Compteur unique de la file : « 1 restante », « 3 restantes ».
pub fn remaining_label(n: usize) -> String {
    if n == 1 {
        "1 restante".to_owned()
    } else {
        format!("{n} restantes")
    }
}

/// Valeurs visibles citées au plus dans le bandeau des valeurs non vérifiées.
pub const UNVERIFIED_CITED: usize = 3;

/// Phrase des valeurs non vérifiées : `masked` resteront masquées, `visible`
/// (leurs valeurs) resteront visibles, citées entre guillemets (au plus
/// [`UNVERIFIED_CITED`], puis « … »). `None` s'il n'y en a aucune.
pub fn unverified_line(masked: usize, visible: &[String]) -> Option<String> {
    let n = masked + visible.len();
    if n == 0 {
        return None;
    }
    let head = if n == 1 {
        "1 valeur n'a pas été vérifiée".to_owned()
    } else {
        format!("{n} valeurs n'ont pas été vérifiées")
    };
    let mut cited: Vec<String> = visible
        .iter()
        .take(UNVERIFIED_CITED)
        .map(|v| format!("« {v} »"))
        .collect();
    if visible.len() > UNVERIFIED_CITED {
        cited.push("…".to_owned());
    }
    let cited = cited.join(", ");
    let tail = match (masked, visible.len()) {
        (_, 0) if n == 1 => "elle restera masquée".to_owned(),
        (_, 0) => "elles resteront masquées".to_owned(),
        (0, 1) => format!("elle restera visible ({cited})"),
        (0, _) => format!("elles resteront visibles ({cited})"),
        (m, v) => {
            let m = if m == 1 {
                "1 restera masquée".to_owned()
            } else {
                format!("{m} resteront masquées")
            };
            let v = if v == 1 {
                format!("1 restera visible ({cited})")
            } else {
                format!("{v} resteront visibles ({cited})")
            };
            format!("{m}, {v}")
        }
    };
    Some(format!("{head} : {tail}."))
}

/// Vue de l'étape Vérifier, choisie par le sélecteur « Document | Tableau » et
/// retenue dans les préférences. Le tableau à la première ouverture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VerifyMode {
    /// Texte surligné et file « À décider ».
    Document,
    /// Toutes les valeurs dans un tableau : tri, filtres, traitements en masse.
    #[default]
    Table,
}

impl VerifyMode {
    /// Vue retenue dans les préférences (`document_view`).
    pub fn from_pref(document_view: bool) -> Self {
        if document_view {
            Self::Document
        } else {
            Self::Table
        }
    }
}

/// Bloc de texte tel qu'il partira : chaque valeur masquée remplacée par sa
/// balise (ou sa forme moins précise), les valeurs laissées visibles telles quelles.
#[derive(Clone, PartialEq, Eq)]
pub struct PreviewBlock {
    pub text: String,
    /// Plages (octets) des remplacements dans `text`, avec le candidat remplacé.
    pub replaced: Vec<(Range<usize>, usize)>,
}

impl std::fmt::Debug for PreviewBlock {
    /// Ni le texte ni les balises : sa longueur et le nombre de remplacements.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreviewBlock")
            .field("len", &self.text.len())
            .field("replaced", &self.replaced.len())
            .finish()
    }
}

/// Texte d'un bloc tel qu'il partira : les occurrences masquées (`Span::masked`,
/// celles que le `Replacer` remplace) prennent le texte de `replacement`
/// (balise ou forme moins précise de la valeur) ; une occurrence sans
/// remplacement connu, ou gardée visible, reste telle quelle.
pub fn preview_block(
    text: &str,
    spans: &[Span],
    replacement: impl Fn(usize) -> Option<String>,
) -> PreviewBlock {
    let mut out = String::with_capacity(text.len());
    let mut replaced = Vec::new();
    let mut pos = 0usize;
    for s in spans.iter().filter(|s| s.masked) {
        let (Some(before), Some(_)) = (text.get(pos..s.start), text.get(s.start..s.end)) else {
            continue;
        };
        let Some(with) = replacement(s.candidate) else {
            continue;
        };
        out.push_str(before);
        let start = out.len();
        out.push_str(&with);
        replaced.push((start..out.len(), s.candidate));
        pos = s.end;
    }
    out.push_str(text.get(pos..).unwrap_or(""));
    PreviewBlock {
        text: out,
        replaced,
    }
}

/// Intervalle de texte d'un bloc du document affiché (octets, sur des
/// frontières de caractères).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextRange {
    pub block: usize,
    pub start: usize,
    pub end: usize,
}

/// Occurrence d'une valeur dans le document affiché : bloc et début de la plage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Occurrence {
    pub block: usize,
    pub start: usize,
}

/// Résultats de la recherche dans le document affiché, gardés tant que ni le
/// texte cherché ni le texte du document ne changent : le compteur « 3 sur
/// 12 » est lu à chaque image sans recompter.
#[derive(Clone, PartialEq, Eq)]
struct FindCache {
    /// Texte cherché, sans accents ni majuscules.
    needle: String,
    doc: usize,
    preview: bool,
    /// Version du texte cherché : `Review::view_version` pour l'aperçu, dont
    /// le texte suit les décisions ; `Review::text_version` pour le texte
    /// d'origine, qui ne change qu'avec une nouvelle vue.
    version: u64,
    found: Vec<TextRange>,
}

/// Où en est la recherche dans le document : rang du résultat courant (à
/// partir de 1) s'il y en a un, et nombre de résultats.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FindStatus {
    pub current: Option<usize>,
    pub total: usize,
}

/// Compteur de la recherche : « 3 sur 12 », « 12 résultats » quand aucun n'est
/// le résultat courant, « Aucun résultat ».
pub fn find_label(status: FindStatus) -> String {
    match (status.current, status.total) {
        (_, 0) => "Aucun résultat".to_owned(),
        (Some(i), n) => format!("{i} sur {n}"),
        (None, n) => count_label(n, "résultat", "résultats"),
    }
}

/// État de la vérification dans le document.
pub struct Review {
    pub mode: VerifyMode,
    /// Vue choisie par l'utilisateur à cette image (sélecteur « Document |
    /// Tableau »), à retenir dans les préférences.
    pub mode_chosen: Option<VerifyMode>,
    /// Document affiché : indice dans `Analysis::files`.
    pub doc: usize,
    /// Valeur courante de la file « À décider » (identifiant de candidat).
    pub current: Option<usize>,
    /// Occurrence qui a le curseur clavier dans le texte.
    pub cursor: Option<Occurrence>,
    /// Passage à faire défiler jusqu'à l'écran à la prochaine image.
    pub reveal: Option<TextRange>,
    /// Texte sélectionné (souris, Maj+flèches, recherche).
    pub selection: Option<TextRange>,
    /// Type donné au texte sélectionné quand il est masqué.
    pub selection_kind: EntityKind,
    /// Liste « Masquées » dépliée.
    pub masked_open: bool,
    /// Liste « Laissées visibles » dépliée.
    pub kept_open: bool,
    /// Notification à montrer après une bascule par clic dans le document
    /// (« « Jean Dupont » reste visible partout. »), avec « Annuler ».
    pub notice: Option<String>,
    /// Choix de l'aperçu fait par l'utilisateur à cette image, à retenir dans
    /// les préférences.
    pub preview_chosen: Option<bool>,
    /// Panneau « À décider » déplié (fenêtre de moins de 1280 px).
    pub queue_open: bool,
    /// Images affichées à la place du texte (document qui a les deux) ;
    /// `None` : les images si le texte n'a aucune valeur (PDF scanné).
    pub show_images: Option<bool>,
    /// Recherche dans le document.
    pub search: String,
    /// Aperçu « Ce que l'IA verra » : le texte avec ses balises, en lecture seule.
    pub preview: bool,
    /// Résultat courant de la recherche pendant l'aperçu : plage dans le texte
    /// tel qu'il partira (et non dans celui du document, voir `selection`).
    pub found: Option<TextRange>,
    /// Touches d'une seule lettre (M, V, S, P) actives : préférence du panneau F1.
    pub single_keys: bool,
    /// Vue du document `doc`, et ce qu'une décision y a rendu périmé.
    view: Option<(usize, DocumentView)>,
    dirty: Dirty,
    /// Blocs à recalculer exactement, après une décision.
    pending_blocks: Vec<usize>,
    /// Premier bloc visible à l'écran : les blocs proches sont recalculés d'abord.
    pub visible_hint: usize,
    /// Candidats du document, dans l'ordre de leur première occurrence.
    order: Vec<usize>,
    /// Change à chaque modification de la vue du document (nouvelle vue, état
    /// d'une valeur, blocs recalculés) : le texte de l'aperçu a pu changer.
    view_version: u64,
    /// Change seulement quand la vue est reconstruite : le texte d'origine ne
    /// change qu'avec elle.
    text_version: u64,
    /// Résultats de la dernière recherche.
    find: Option<FindCache>,
}

impl Default for Review {
    fn default() -> Self {
        Self {
            mode: VerifyMode::Table,
            mode_chosen: None,
            doc: 0,
            current: None,
            cursor: None,
            reveal: None,
            selection: None,
            selection_kind: EntityKind::Autre,
            masked_open: false,
            kept_open: false,
            notice: None,
            preview_chosen: None,
            queue_open: false,
            show_images: None,
            search: String::new(),
            preview: false,
            found: None,
            single_keys: true,
            view: None,
            dirty: Dirty::Clean,
            pending_blocks: Vec::new(),
            visible_hint: 0,
            order: Vec::new(),
            view_version: 0,
            text_version: 0,
            find: None,
        }
    }
}

impl std::fmt::Debug for Review {
    /// Ni la recherche ni le texte du document.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Review")
            .field("mode", &self.mode)
            .field("doc", &self.doc)
            .field("current", &self.current)
            .field("cursor", &self.cursor)
            .field("selection", &self.selection)
            .finish_non_exhaustive()
    }
}

impl Review {
    /// Nouvelle analyse : tout repart de zéro, sauf la vue choisie et
    /// l'aperçu (« Mon document » ou « Ce que l'IA verra »).
    pub fn reset(&mut self) {
        let mode = self.mode;
        let preview = self.preview;
        *self = Self {
            mode,
            preview,
            ..Self::default()
        };
    }

    /// Une décision a changé ce qui est masqué : la vue sera recalculée.
    pub fn invalidate(&mut self) {
        self.dirty = Dirty::Full;
    }

    /// Seule la sélection des valeurs `ids` a changé : la vue ne recalculera
    /// que les blocs où elles apparaissent.
    pub fn invalidate_values(&mut self, ids: &[usize]) {
        match &mut self.dirty {
            Dirty::Clean => self.dirty = Dirty::Values(ids.to_vec()),
            Dirty::Values(v) => v.extend_from_slice(ids),
            Dirty::Full => {}
        }
    }

    /// Vue du document affiché (éventuellement périmée d'une décision).
    pub fn view(&self) -> Option<&DocumentView> {
        self.view.as_ref().map(|(_, v)| v)
    }

    /// Vrai si des blocs attendent encore leur recalcul exact.
    pub fn refreshing(&self) -> bool {
        !self.pending_blocks.is_empty()
    }
}

/// Ce qui est à recalculer dans la vue du document affiché.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
enum Dirty {
    #[default]
    Clean,
    /// Seule la sélection de ces valeurs a changé.
    Values(Vec<usize>),
    /// Tout (valeur ajoutée ou retirée, type, casse, nouveau document).
    Full,
}

/// Début du mot suivant la position `at` (fin du mot pour `forward`).
fn word_edge(text: &str, at: usize, forward: bool) -> usize {
    let is_word = |c: char| c.is_alphanumeric();
    if forward {
        let rest = text.get(at..).unwrap_or("");
        let mut seen_word = false;
        for (i, c) in rest.char_indices() {
            if is_word(c) {
                seen_word = true;
            } else if seen_word {
                return at + i;
            }
        }
        text.len()
    } else {
        let head = text.get(..at).unwrap_or("");
        let mut seen_word = false;
        for (i, c) in head.char_indices().rev() {
            if is_word(c) {
                seen_word = true;
            } else if seen_word {
                return i + c.len_utf8();
            }
        }
        0
    }
}

/// Toutes les occurrences de `needle` dans les blocs `texts` (sans accents ni
/// majuscules, espaces des extrémités ignorés), dans l'ordre du texte. Les
/// plages sont des octets du bloc d'origine.
pub fn find_matches<'a>(texts: impl Iterator<Item = &'a str>, needle: &str) -> Vec<TextRange> {
    let n = fold(needle).text.trim().to_owned();
    if n.is_empty() {
        return Vec::new();
    }
    let mut found = Vec::new();
    for (bi, text) in texts.enumerate() {
        let f = fold(text);
        for (i, _) in f.text.match_indices(n.as_str()) {
            if let Some(r) = f.origin_range(text, i, i + n.len()) {
                found.push(TextRange {
                    block: bi,
                    start: r.start,
                    end: r.end,
                });
            }
        }
    }
    found
}

/// Résultat qui suit `after` (en reprenant au début), le premier sans `after`.
fn next_match(found: &[TextRange], after: Option<TextRange>) -> Option<TextRange> {
    match after {
        Some(a) => found
            .iter()
            .find(|r| (r.block, r.start) > (a.block, a.start))
            .or(found.first()),
        None => found.first(),
    }
    .copied()
}

/// Résultat qui précède `before` (en reprenant à la fin), le dernier sans
/// `before`.
fn previous_match(found: &[TextRange], before: Option<TextRange>) -> Option<TextRange> {
    match before {
        Some(b) => found
            .iter()
            .rev()
            .find(|r| (r.block, r.start) < (b.block, b.start))
            .or(found.last()),
        None => found.last(),
    }
    .copied()
}

impl AnonymizeState {
    // --- Document affiché ----------------------------------------------------

    /// Documents vérifiables du dossier : (indice dans l'analyse, nom).
    pub fn review_documents(&self) -> Vec<(usize, String)> {
        self.analysis
            .as_ref()
            .map(|a| {
                a.files
                    .iter()
                    .enumerate()
                    .filter(|(_, f)| f.error.is_none())
                    .map(|(i, f)| (i, f.name.clone()))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Nom du document affiché.
    pub fn review_document_name(&self) -> Option<String> {
        let a = self.analysis.as_ref()?;
        a.files.get(self.review.doc).map(|f| f.name.clone())
    }

    /// Ce que le fichier contiendra à la place de la valeur `id` si elle est
    /// masquée : sa forme moins précise, sinon sa balise (la même que
    /// l'enregistrement produira, voir `tag_preview`).
    pub fn replacement_for(&self, id: usize) -> Option<String> {
        self.generalized(id)
            .map(str::to_owned)
            .or_else(|| self.tag_preview.get(&id).map(|t| t.to_string()))
    }

    /// Texte du document affiché tel qu'il partira, bloc par bloc.
    pub fn preview_blocks(&self) -> Vec<PreviewBlock> {
        self.document_view()
            .map(|v| {
                v.blocks
                    .iter()
                    .map(|b| preview_block(&b.text, &b.spans, |id| self.replacement_for(id)))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Un seul bloc du document affiché, tel qu'il partira.
    pub fn preview_block_at(&self, block: usize) -> Option<PreviewBlock> {
        let b = self.document_view()?.blocks.get(block)?;
        Some(preview_block(&b.text, &b.spans, |id| {
            self.replacement_for(id)
        }))
    }

    /// Sélecteur « Document | Tableau » : change de vue ; le choix est retenu
    /// dans les préférences (`mode_chosen`).
    pub fn choose_mode(&mut self, mode: VerifyMode) {
        self.review.mode = mode;
        self.review.mode_chosen = Some(mode);
    }

    /// Active ou coupe l'aperçu « Ce que l'IA verra ». Pendant l'aperçu le
    /// texte est en lecture seule : la sélection et le curseur sont lâchés.
    pub fn set_preview(&mut self, on: bool) {
        if self.review.preview == on {
            return;
        }
        self.review.preview = on;
        self.select_text(None);
        self.review.found = None;
        if on {
            self.review.cursor = None;
        }
        // Le texte cherché est gardé d'une vue à l'autre : on le retrouve dans
        // la nouvelle.
        let needle = self.review.search.clone();
        self.find_next(&needle, None);
    }

    /// Vue du document affiché, telle que calculée à la dernière synchronisation.
    pub fn document_view(&self) -> Option<&DocumentView> {
        self.review.view()
    }

    /// Recalcule ce qui doit l'être avant d'afficher : vue du document (après
    /// une décision ou un changement de document), valeur courante de la file,
    /// curseur et sélection encore valides.
    pub fn sync_review(&mut self, session: &Session) {
        let docs = self.review_documents();
        if docs.is_empty() {
            self.review.view = None;
            self.review.order.clear();
            return;
        }
        if !docs.iter().any(|(i, _)| *i == self.review.doc) {
            self.review.doc = docs.first().map_or(0, |(i, _)| *i);
        }
        let doc = self.review.doc;
        let same_doc = self.review.view.as_ref().is_some_and(|(d, _)| *d == doc);
        match (same_doc, std::mem::take(&mut self.review.dirty)) {
            (true, Dirty::Clean) => {}
            (true, Dirty::Values(ids)) => {
                // Tout de suite : les occurrences connues de ces valeurs prennent
                // leur nouvel état. Puis, image après image, le recalcul exact des
                // blocs où elles peuvent apparaître (chevauchements compris).
                let flags: HashMap<usize, bool> = ids
                    .iter()
                    .filter_map(|id| self.candidate(*id).map(|c| (*id, c.selected)))
                    .collect();
                let forms: Vec<(EntityKind, Vec<String>)> = ids
                    .iter()
                    .filter_map(|id| {
                        self.candidate(*id).map(|c| {
                            let f = std::iter::once(&c.value).chain(&c.variants).cloned();
                            (c.kind, f.collect())
                        })
                    })
                    .collect();
                self.review.view_version = self.review.view_version.wrapping_add(1);
                if let Some((_, view)) = self.review.view.as_mut() {
                    for s in view.blocks.iter_mut().flat_map(|b| b.spans.iter_mut()) {
                        if let Some(masked) = flags.get(&s.candidate) {
                            s.masked = *masked;
                        }
                    }
                    let blocks = forms.iter().flat_map(|(kind, f)| {
                        let refs: Vec<&str> = f.iter().map(String::as_str).collect();
                        view.blocks_mentioning(*kind, &refs)
                    });
                    self.review.pending_blocks.extend(blocks);
                    self.review.pending_blocks.sort_unstable();
                    self.review.pending_blocks.dedup();
                }
            }
            _ => {
                let view = self
                    .analysis
                    .as_ref()
                    .and_then(|a| a.document(doc, session));
                self.review.view = view.map(|v| (doc, v));
                self.review.view_version = self.review.view_version.wrapping_add(1);
                self.review.text_version = self.review.text_version.wrapping_add(1);
                self.review.pending_blocks.clear();
                self.review.order = self.reading_order();
            }
        }
        self.refresh_pending(session);
        let queue = self.queue();
        if self.review.current.is_none_or(|c| !queue.contains(&c)) {
            self.review.current = queue.iter().copied().find(|id| self.is_undecided(*id));
        }
        if let Some(c) = self.review.cursor
            && self.span_at(c).is_none()
        {
            self.review.cursor = None;
        }
        if let Some(s) = self.review.selection
            && self
                .document_view()
                .and_then(|v| v.blocks.get(s.block))
                .is_none_or(|b| b.text.get(s.start..s.end).is_none())
        {
            self.review.selection = None;
        }
    }

    /// Recalcule exactement une part des blocs touchés par une décision, les
    /// plus proches de l'écran d'abord, dans la limite de
    /// [`REFRESH_BYTES_PER_FRAME`].
    fn refresh_pending(&mut self, session: &Session) {
        if self.review.pending_blocks.is_empty() {
            return;
        }
        let hint = self.review.visible_hint;
        let mut pending = std::mem::take(&mut self.review.pending_blocks);
        pending.sort_by_key(|b| b.abs_diff(hint));
        let (Some(a), Some((_, view))) = (self.analysis.as_ref(), self.review.view.as_mut()) else {
            return;
        };
        let mut bytes = 0usize;
        let mut now = Vec::new();
        let mut later = Vec::new();
        for b in pending {
            if bytes < REFRESH_BYTES_PER_FRAME {
                bytes += view.blocks.get(b).map_or(0, |x| x.text.len());
                now.push(b);
            } else {
                later.push(b);
            }
        }
        a.refresh_document(view, session, &now);
        self.review.view_version = self.review.view_version.wrapping_add(1);
        later.sort_unstable();
        self.review.pending_blocks = later;
        if self.review.pending_blocks.is_empty() {
            self.review.order = self.reading_order();
        }
    }

    /// Candidats du document affiché, dans l'ordre de lecture ; ceux qui n'ont
    /// pas d'occurrence dans le texte (lus dans une image) à la fin.
    fn reading_order(&self) -> Vec<usize> {
        let mut seen = HashSet::new();
        let mut order = Vec::new();
        if let Some(v) = self.document_view() {
            for b in &v.blocks {
                for s in &b.spans {
                    if seen.insert(s.candidate) {
                        order.push(s.candidate);
                    }
                }
            }
        }
        if let Some(name) = self.review_document_name() {
            for c in self.candidates() {
                if c.files.contains(&name) && seen.insert(c.id) {
                    order.push(c.id);
                }
            }
        }
        order
    }

    /// Change de document affiché.
    pub fn select_document(&mut self, doc: usize) {
        if self.review.doc == doc {
            return;
        }
        self.review.doc = doc;
        self.review.view = None;
        self.review.pending_blocks.clear();
        self.review.visible_hint = 0;
        self.review.order.clear();
        self.review.current = None;
        self.review.cursor = None;
        self.review.selection = None;
        self.review.reveal = None;
        self.review.show_images = None;
    }

    // --- File « À décider » --------------------------------------------------

    fn by_id(&self) -> HashMap<usize, &Candidate> {
        self.candidates().iter().map(|c| (c.id, c)).collect()
    }

    /// Vrai si la valeur demande une décision qui n'a pas encore été prise.
    pub fn is_undecided(&self, id: usize) -> bool {
        !self.decided.contains(&id) && self.candidate(id).is_some_and(needs_confirmation)
    }

    /// Valeurs du dossier qui attendent encore une décision.
    pub fn undecided_count(&self) -> usize {
        self.candidates()
            .iter()
            .filter(|c| needs_confirmation(c) && !self.decided.contains(&c.id))
            .count()
    }

    /// Décisions restantes pour le document `name`.
    pub fn remaining_in(&self, name: &str) -> usize {
        self.candidates()
            .iter()
            .filter(|c| {
                needs_confirmation(c)
                    && !self.decided.contains(&c.id)
                    && c.files.iter().any(|f| f == name)
            })
            .count()
    }

    /// File « À décider » du document affiché, dans l'ordre de lecture :
    /// valeurs ambiguës ou incertaines, tranchées ou non.
    pub fn queue(&self) -> Vec<usize> {
        let map = self.by_id();
        self.review
            .order
            .iter()
            .copied()
            .filter(|id| map.get(id).is_some_and(|c| needs_confirmation(c)))
            .collect()
    }

    /// Compteur unique de l'en-tête « À décider » : « 2 dans ce document ·
    /// 5 en tout » (un seul document : « 2 restantes »).
    pub fn queue_counter(&self) -> String {
        let all = self.undecided_count();
        let docs = self.review_documents();
        if docs.len() <= 1 {
            return remaining_label(all);
        }
        let here = self
            .review_document_name()
            .map_or(0, |name| self.remaining_in(&name));
        format!("{here} dans ce document · {all} en tout")
    }

    /// Compteur de la file en panneau étroit : « 5 à décider » (tout le dossier).
    pub fn queue_counter_short(&self) -> String {
        format!("{} à décider", self.undecided_count())
    }

    /// Avancement de la file du document : (décidées, total).
    pub fn queue_progress(&self) -> (usize, usize) {
        let q = self.queue();
        let done = q.iter().filter(|id| self.decided.contains(id)).count();
        (done, q.len())
    }

    /// Valeurs sûres du document (hors file), dans l'ordre de lecture : elles
    /// sont masquées d'office et repliées sous « Masquées ».
    pub fn sure_values(&self) -> Vec<usize> {
        let map = self.by_id();
        self.review
            .order
            .iter()
            .copied()
            .filter(|id| map.get(id).is_some_and(|c| !needs_confirmation(c)))
            .collect()
    }

    /// Valeurs du document laissées visibles, dans l'ordre de lecture : ni
    /// masquées ni en attente de décision (« Laissées visibles · 3 »).
    pub fn kept_values(&self) -> Vec<usize> {
        let map = self.by_id();
        self.review
            .order
            .iter()
            .copied()
            .filter(|id| map.get(id).is_some_and(|c| !c.selected) && !self.is_undecided(*id))
            .collect()
    }

    /// Notification après une bascule dans le document : « « Jean Dupont »
    /// reste visible partout. » ou « « Jean Dupont » est masquée partout. ».
    pub fn toggle_notice(&self, id: usize) -> Option<String> {
        let c = self.candidate(id)?;
        Some(if c.selected {
            format!("« {} » est masquée partout.", c.value)
        } else {
            format!("« {} » reste visible partout.", c.value)
        })
    }

    /// Nombre de valeurs sûres du document actuellement masquées.
    pub fn sure_masked_count(&self) -> usize {
        let map = self.by_id();
        self.sure_values()
            .iter()
            .filter(|id| map.get(id).is_some_and(|c| c.selected))
            .count()
    }

    /// Premier document, après celui affiché, qui attend encore des décisions.
    pub fn next_document_with_decisions(&self) -> Option<usize> {
        let docs = self.review_documents();
        let pos = docs.iter().position(|(i, _)| *i == self.review.doc)?;
        docs.iter()
            .cycle()
            .skip(pos + 1)
            .take(docs.len().saturating_sub(1))
            .find(|(_, name)| self.remaining_in(name) > 0)
            .map(|(i, _)| *i)
    }

    /// « Vérifier les 4 restantes », « Les vérifier » : la première valeur qui
    /// attend une décision devient la valeur courante, dans son document (le
    /// premier de la liste qui en a). La vue choisie est gardée : dans le
    /// tableau, la ligne de cette valeur est mise en avant, comme par
    /// « Suivante à décider ». Faux s'il n'y en a plus.
    pub fn review_first_undecided(&mut self, session: &Session) -> bool {
        let Some(doc) = self
            .review_documents()
            .into_iter()
            .find(|(_, name)| self.remaining_in(name) > 0)
            .map(|(i, _)| i)
        else {
            return false;
        };
        self.select_document(doc);
        self.sync_review(session);
        let Some(id) = self.queue().into_iter().find(|id| self.is_undecided(*id)) else {
            return false;
        };
        self.set_current(id);
        if self.review.mode == VerifyMode::Table {
            self.show_row(id);
        }
        true
    }

    /// Valeurs sans décision : combien resteront masquées, et celles qui
    /// resteront visibles (pour l'écran seulement, jamais pour un journal).
    pub fn undecided_split(&self) -> (usize, Vec<String>) {
        let mut masked = 0;
        let mut visible = Vec::new();
        for c in self
            .candidates()
            .iter()
            .filter(|c| needs_confirmation(c) && !self.decided.contains(&c.id))
        {
            if c.selected {
                masked += 1;
            } else {
                visible.push(c.value.clone());
            }
        }
        (masked, visible)
    }

    /// Bandeau du Bilan et d'Envoyer : « 4 valeurs n'ont pas été vérifiées :
    /// 3 resteront masquées, 1 restera visible (« Standard Nautilus »). » ;
    /// `None` quand tout est vérifié.
    pub fn unverified_line(&self) -> Option<String> {
        let (masked, visible) = self.undecided_split();
        unverified_line(masked, &visible)
    }

    /// Fait de `id` la valeur courante ; le curseur et l'écran vont à sa
    /// première occurrence dans le document.
    pub fn set_current(&mut self, id: usize) {
        self.review.current = Some(id);
        self.review.selection = None;
        if let Some((block, span)) = self.document_view().and_then(|v| v.occurrences(id).next()) {
            self.review.cursor = Some(Occurrence {
                block,
                start: span.start,
            });
            self.review.reveal = Some(TextRange {
                block,
                start: span.start,
                end: span.end,
            });
        }
    }

    /// J (suivante) ou K (précédente) : valeur suivante ou précédente de la
    /// file, en reprenant au début ; l'écran défile jusqu'à son occurrence.
    pub fn queue_step(&mut self, forward: bool) -> Option<usize> {
        let q = self.queue();
        if q.is_empty() {
            return None;
        }
        let pos = self
            .review
            .current
            .and_then(|c| q.iter().position(|x| *x == c));
        let len = q.len();
        let next = match (pos, forward) {
            (Some(p), true) => (p + 1) % len,
            (Some(p), false) => (p + len - 1) % len,
            (None, true) => 0,
            (None, false) => len - 1,
        };
        let id = *q.get(next)?;
        self.set_current(id);
        Some(id)
    }

    /// Tranche une valeur, dans tout le dossier : masquée (`mask`) ou gardée
    /// visible. La valeur quitte la file ; la valeur courante passe à la
    /// suivante qui attend une décision. Renvoie faux si rien ne change.
    pub fn decide(&mut self, id: usize, mask: bool, session: &Session) -> bool {
        let Some(selected) = self.candidate(id).map(|c| c.selected) else {
            return false;
        };
        if selected == mask && self.decided.contains(&id) {
            return false;
        }
        self.checkpoint(if mask { Action::Mask } else { Action::Keep });
        self.decided.insert(id);
        if selected != mask {
            if let Some(a) = self.analysis.as_mut() {
                a.set_selected(id, mask);
            }
            self.refresh_preview_values(session, &[id]);
        }
        if self.review.current == Some(id) {
            self.advance_after(id);
        }
        true
    }

    /// M ou G : tranche la valeur sous le curseur du texte (`on_cursor`), sinon
    /// la valeur courante de la file. Renvoie la valeur tranchée.
    pub fn decide_current(
        &mut self,
        mask: bool,
        on_cursor: bool,
        session: &Session,
    ) -> Option<usize> {
        let id = if on_cursor {
            self.cursor_candidate().or(self.review.current)
        } else {
            self.review.current
        }?;
        self.decide(id, mask, session);
        Some(id)
    }

    /// Valeur suivante de la file qui attend une décision, après `id`.
    pub(super) fn advance_after(&mut self, id: usize) {
        let q = self.queue();
        let start = q.iter().position(|x| *x == id).map_or(0, |p| p + 1);
        let len = q.len();
        let next = (0..len)
            .filter_map(|k| q.get((start + k) % len.max(1)).copied())
            .find(|x| *x != id && self.is_undecided(*x));
        match next {
            Some(n) => self.set_current(n),
            None => self.review.current = None,
        }
    }

    /// Clic sur un surlignage : masquée devient gardée et inversement, pour
    /// toutes les occurrences du dossier.
    pub fn toggle_everywhere(&mut self, id: usize, session: &Session) -> bool {
        let Some(selected) = self.candidate(id).map(|c| c.selected) else {
            return false;
        };
        self.decide(id, !selected, session)
    }

    // --- Curseur clavier dans le texte ----------------------------------------

    /// Plage sous l'occurrence `o` : (indice dans le bloc, plage).
    pub fn span_at(&self, o: Occurrence) -> Option<(usize, anon_engine::Span)> {
        let b = self.document_view()?.blocks.get(o.block)?;
        b.spans
            .iter()
            .enumerate()
            .find(|(_, s)| s.start == o.start)
            .or_else(|| {
                b.spans
                    .iter()
                    .enumerate()
                    .find(|(_, s)| s.start <= o.start && o.start < s.end)
            })
            .map(|(i, s)| (i, *s))
    }

    /// Valeur sous le curseur du texte.
    pub fn cursor_candidate(&self) -> Option<usize> {
        self.span_at(self.review.cursor?).map(|(_, s)| s.candidate)
    }

    /// Place le curseur sur une occurrence ; si sa valeur est dans la file,
    /// elle devient la valeur courante.
    pub fn set_cursor(&mut self, o: Occurrence) {
        let Some((_, span)) = self.span_at(o) else {
            return;
        };
        self.review.cursor = Some(Occurrence {
            block: o.block,
            start: span.start,
        });
        self.review.reveal = Some(TextRange {
            block: o.block,
            start: span.start,
            end: span.end,
        });
        if self.queue().contains(&span.candidate) {
            self.review.current = Some(span.candidate);
        }
    }

    /// Flèches : occurrence suivante ou précédente du document, quelle que
    /// soit la valeur. Sans curseur : la première (ou la dernière).
    pub fn move_cursor(&mut self, forward: bool) -> Option<Occurrence> {
        let all: Vec<Occurrence> = self
            .document_view()?
            .blocks
            .iter()
            .enumerate()
            .flat_map(|(bi, b)| {
                b.spans.iter().map(move |s| Occurrence {
                    block: bi,
                    start: s.start,
                })
            })
            .collect();
        let pos = self
            .review
            .cursor
            .and_then(|c| all.iter().position(|o| *o == c));
        let next = match (pos, forward) {
            (Some(p), true) => all.get(p + 1).or(all.get(p)),
            (Some(p), false) => all.get(p.saturating_sub(1)),
            (None, true) => all.first(),
            (None, false) => all.last(),
        }
        .copied()?;
        self.set_cursor(next);
        Some(next)
    }

    // --- Sélection de texte ---------------------------------------------------

    /// Texte sélectionné, sans les espaces des extrémités.
    pub fn selected_text(&self) -> Option<String> {
        let s = self.review.selection?;
        let t = self
            .document_view()?
            .blocks
            .get(s.block)?
            .text
            .get(s.start..s.end)?
            .trim();
        (!key(t).is_empty()).then(|| t.to_owned())
    }

    /// Sélectionne un passage ; le type proposé est celui d'une valeur
    /// connue de même forme, sinon « Autre ».
    pub fn select_text(&mut self, range: Option<TextRange>) {
        self.review.selection = range.filter(|r| r.start < r.end);
        let guess = self.selected_text().and_then(|t| {
            let k = key(&t);
            self.candidates()
                .iter()
                .find(|c| {
                    std::iter::once(&c.value)
                        .chain(c.variants.iter())
                        .any(|v| key(v) == k)
                })
                .map(|c| c.kind)
        });
        self.review.selection_kind = guess.unwrap_or(EntityKind::Autre);
    }

    /// Maj+→ (Maj+←) : étend la sélection d'un mot vers la droite (la
    /// gauche). Sans sélection, elle part de l'occurrence sous le curseur.
    pub fn extend_selection(&mut self, forward: bool) {
        let start = match self.review.selection {
            Some(s) => Some(s),
            None => self.review.cursor.and_then(|c| {
                self.span_at(c).map(|(_, s)| TextRange {
                    block: c.block,
                    start: s.start,
                    end: s.end,
                })
            }),
        };
        let Some(mut r) = start else {
            return;
        };
        let Some(text) = self
            .document_view()
            .and_then(|v| v.blocks.get(r.block))
            .map(|b| b.text.clone())
        else {
            return;
        };
        if self.review.selection.is_some() {
            if forward {
                r.end = word_edge(&text, r.end, true);
            } else {
                r.start = word_edge(&text, r.start, false);
            }
        }
        self.select_text(Some(r));
        self.review.reveal = Some(r);
    }

    /// « Masquer partout » (ou « Toujours masquer » avec `always`) : le texte
    /// sélectionné devient une valeur masquée dans tout le dossier ; avec
    /// `always`, il rejoint aussi la liste cherchée à chaque analyse.
    /// Renvoie l'identifiant de la valeur.
    pub fn mask_selection(&mut self, always: bool, session: &Session) -> Option<usize> {
        let text = self.selected_text()?;
        self.analysis.as_ref()?;
        let kind = self.review.selection_kind;
        self.checkpoint(if always {
            Action::AlwaysMask
        } else {
            Action::MaskEverywhere
        });
        if always
            && !self
                .always
                .iter()
                .any(|(t, k)| *k == kind && key(t) == key(&text))
        {
            self.always.push((text.clone(), kind));
        }
        let id = self
            .analysis
            .as_mut()
            .and_then(|a| a.add_manual(kind, &text));
        match id {
            Some(id) => {
                self.decided.insert(id);
                self.refresh_preview_values(session, &[id]);
            }
            None => self.refresh_preview(session),
        }
        self.review.selection = None;
        id
    }

    // --- Recherche dans le document ---------------------------------------------

    /// Occurrence suivante de `needle` dans le document (sans accents ni
    /// majuscules), après `after`, en reprenant au début. Elle devient la
    /// sélection et l'écran y défile.
    ///
    /// Pendant l'aperçu, la recherche porte sur le texte tel qu'il partira,
    /// balises comprises (« PERSONNE_3 » trouve les endroits remplacés) : le
    /// résultat est alors `review.found`, en lecture seule, et `after` est une
    /// plage de ce même texte.
    pub fn find_next(&mut self, needle: &str, after: Option<TextRange>) -> Option<TextRange> {
        let next = next_match(self.find_results(needle), after)?;
        self.show_find(next);
        Some(next)
    }

    /// Occurrence de `needle` qui précède `before`, en reprenant à la fin ;
    /// comme [`AnonymizeState::find_next`], elle devient le résultat courant et
    /// l'écran y défile.
    pub fn find_previous(&mut self, needle: &str, before: Option<TextRange>) -> Option<TextRange> {
        let previous = previous_match(self.find_results(needle), before)?;
        self.show_find(previous);
        Some(previous)
    }

    /// Entrée ou flèche du bas (`forward`), Maj+Entrée ou flèche du haut :
    /// résultat suivant ou précédent du texte cherché, en boucle.
    pub fn find_step(&mut self, forward: bool) -> Option<TextRange> {
        let needle = self.review.search.clone();
        let at = self.current_find();
        if forward {
            self.find_next(&needle, at)
        } else {
            self.find_previous(&needle, at)
        }
    }

    /// Compteur de la recherche : rang du résultat courant et nombre de
    /// résultats ; `None` sans texte cherché. Lu à chaque image : les
    /// résultats ne sont recomptés que si le texte cherché ou celui du
    /// document a changé.
    pub fn find_status(&mut self) -> Option<FindStatus> {
        let needle = self.review.search.clone();
        if fold(&needle).text.trim().is_empty() {
            return None;
        }
        let at = self.current_find();
        let found = self.find_results(&needle);
        let rank = at.and_then(|c| {
            found
                .binary_search_by(|r| (r.block, r.start, r.end).cmp(&(c.block, c.start, c.end)))
                .ok()
        });
        Some(FindStatus {
            current: rank.map(|i| i + 1),
            total: found.len(),
        })
    }

    /// Résultat montré : la sélection (texte d'origine) ou le passage trouvé
    /// (aperçu, en lecture seule) ; l'écran y défile.
    fn show_find(&mut self, r: TextRange) {
        if self.review.preview {
            self.review.found = Some(r);
        } else {
            self.select_text(Some(r));
        }
        self.review.reveal = Some(r);
    }

    /// Toutes les occurrences de `needle` dans le texte affiché (d'origine, ou
    /// tel qu'il partira pendant l'aperçu), dans l'ordre du texte. Gardées
    /// d'un appel à l'autre : recalculées seulement si le texte cherché, le
    /// document, la vue ou le texte du document ont changé.
    fn find_results(&mut self, needle: &str) -> &[TextRange] {
        let folded = fold(needle).text.trim().to_owned();
        let doc = self.review.doc;
        let preview = self.review.preview;
        let version = if preview {
            self.review.view_version
        } else {
            self.review.text_version
        };
        let fresh = self.review.find.as_ref().is_some_and(|c| {
            c.needle == folded && c.doc == doc && c.preview == preview && c.version == version
        });
        if !fresh {
            let found = if folded.is_empty() {
                Vec::new()
            } else if preview {
                let texts: Vec<String> =
                    self.preview_blocks().into_iter().map(|b| b.text).collect();
                find_matches(texts.iter().map(String::as_str), needle)
            } else {
                self.document_view()
                    .map(|v| find_matches(v.blocks.iter().map(|b| b.text.as_str()), needle))
                    .unwrap_or_default()
            };
            self.review.find = Some(FindCache {
                needle: folded,
                doc,
                preview,
                version,
                found,
            });
        }
        self.review
            .find
            .as_ref()
            .map_or(&[], |c| c.found.as_slice())
    }

    /// Résultat courant de la recherche, dans la vue affichée : le passage
    /// sélectionné, ou pendant l'aperçu celui du texte tel qu'il partira.
    pub fn current_find(&self) -> Option<TextRange> {
        if self.review.preview {
            self.review.found
        } else {
            self.review.selection
        }
    }

    /// Plus de résultat : la sélection et le passage trouvé sont lâchés.
    pub fn clear_find(&mut self) {
        self.select_text(None);
        self.review.found = None;
    }

    /// Le résultat de l'aperçu n'a plus de sens (une décision a changé le
    /// texte tel qu'il partira) : on retrouve le premier résultat à partir du
    /// même endroit, sans faire défiler l'écran. Appelé à chaque image : seul
    /// le bloc du résultat est reconstruit tant que rien n'a changé. Renvoie
    /// vrai s'il a fallu le recalculer.
    pub fn refresh_found(&mut self) -> bool {
        if !self.review.preview {
            return false;
        }
        let Some(before) = self.review.found else {
            return false;
        };
        let needle = fold(&self.review.search).text.trim().to_owned();
        let still = self.preview_block_at(before.block).is_some_and(|b| {
            b.text
                .get(before.start..before.end)
                .is_some_and(|t| fold(t).text.trim() == needle)
        });
        if still {
            return false;
        }
        let search = self.review.search.clone();
        let found = self.find_results(&search);
        let next = found
            .iter()
            .find(|r| (r.block, r.start) >= (before.block, before.start))
            .or(found.first())
            .copied();
        self.review.found = next;
        true
    }

    /// Extrait du document autour de la première occurrence de `id` :
    /// (avant, valeur, après), tronqués à [`EXCERPT_CHARS`] caractères.
    pub fn excerpt(&self, id: usize) -> Option<(String, String, String)> {
        let v = self.document_view()?;
        let (bi, s) = v.occurrences(id).next()?;
        let text = &v.blocks.get(bi)?.text;
        let before = text.get(..s.start)?;
        let value = text.get(s.start..s.end)?;
        let after = text.get(s.end..)?;
        let skip = before.chars().count().saturating_sub(EXCERPT_CHARS);
        let mut b: String = before.chars().skip(skip).collect();
        if skip > 0 {
            b.insert(0, '…');
        }
        let mut a: String = after.chars().take(EXCERPT_CHARS).collect();
        if after.chars().count() > EXCERPT_CHARS {
            a.push('…');
        }
        Some((b, value.to_owned(), a))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presence_says_where_the_value_is() {
        let files = |n: &[&str]| n.iter().map(|f| (*f).to_owned()).collect::<Vec<_>>();
        assert_eq!(
            presence_in(10, &files(&["a.docx"])),
            "10 fois dans le dossier"
        );
        assert_eq!(presence_in(1, &[]), "1 fois dans le dossier");
        // Valeur lue seulement dans une image : le fichier, jamais « 0 fois ».
        assert_eq!(
            presence_in(0, &files(&["carte-visite.png"])),
            "dans carte-visite.png"
        );
        assert_eq!(
            presence_in(0, &files(&["a.png", "b.png"])),
            "dans a.png et 1 autre fichier"
        );
        assert_eq!(
            presence_in(0, &files(&["a.png", "b.png", "c.pdf"])),
            "dans a.png et 2 autres fichiers"
        );
        assert_eq!(presence_in(0, &[]), "dans le dossier");
    }
    use crate::ui::state::anonymize::StateFilter;
    use crate::ui::state::anonymize::tests::engine;
    use crate::ui::state::files::FileEntry;
    use anon_engine::{Engine, InputFile, NoProgress};
    use std::path::PathBuf;

    const COURRIER: &str = "Rose rencontre Pierre Garnier à Nouméa.\n\
        Le gérant, Pierre Garnier, signe avec Rose.\n\
        Contact : pierre.garnier@example.com, Projet Corail.\n\
        Le gérant repart.";

    /// Dossier d'un document dont les valeurs sont posées à la main : « Rose »
    /// et « gérant » demandent une décision (ambiguës), les autres sont sûres.
    fn folder(texts: &[(&str, &str)]) -> (AnonymizeState, Session) {
        let engine = Engine::standard();
        let mut s = AnonymizeState::default();
        s.add_files(
            texts
                .iter()
                .map(|(n, _)| FileEntry::new(PathBuf::from("C:/d").join(n), Some(1))),
            &["txt"],
        );
        let _ = s.begin_analysis();
        let inputs: Vec<InputFile> = texts
            .iter()
            .map(|(n, t)| InputFile::new(*n, t.as_bytes().to_vec()))
            .collect();
        let session = Session::new();
        let mut a = engine.analyze(&inputs, &s.analyze_options(), &session, &NoProgress);
        a.candidates.clear();
        for (k, v) in [
            (EntityKind::Prenom, "Rose"),
            (EntityKind::Personne, "Pierre Garnier"),
            (EntityKind::Lieu, "Nouméa"),
            (EntityKind::Fonction, "gérant"),
            (EntityKind::Email, "pierre.garnier@example.com"),
        ] {
            a.add_manual(k, v);
        }
        for c in &mut a.candidates {
            c.source = anon_core::Source::Dictionary;
            c.ambiguous = matches!(c.value.as_str(), "Rose" | "gérant");
            // « gérant » : détection incertaine, gardée visible d'office.
            if c.value == "gérant" {
                c.confidence = 0.4;
                c.selected = false;
            }
        }
        assert!(s.analysis_done(inputs, Vec::new(), a, &session));
        s.sync_review(&session);
        (s, session)
    }

    fn id(s: &AnonymizeState, v: &str) -> usize {
        s.candidates()
            .iter()
            .find(|c| c.value == v)
            .map(|c| c.id)
            .unwrap_or(usize::MAX)
    }

    fn masked(s: &AnonymizeState, v: &str) -> bool {
        s.candidate(id(s, v)).is_some_and(|c| c.selected)
    }

    #[test]
    fn queue_lists_values_to_decide_in_reading_order() {
        let (s, _) = folder(&[("courrier.txt", COURRIER)]);
        assert_eq!(s.queue(), [id(&s, "Rose"), id(&s, "gérant")]);
        assert_eq!(s.review.current, Some(id(&s, "Rose")));
        assert_eq!(s.queue_progress(), (0, 2));
        assert_eq!(s.undecided_count(), 2);
        assert_eq!(s.remaining_in("courrier.txt"), 2);
        // Valeurs sûres, repliées sous « Masquées ».
        assert_eq!(
            s.sure_values(),
            [
                id(&s, "Pierre Garnier"),
                id(&s, "Nouméa"),
                id(&s, "pierre.garnier@example.com")
            ]
        );
        assert_eq!(s.sure_masked_count(), 3);
        assert!(
            s.review_summary().starts_with("2 valeurs à vérifier · "),
            "{}",
            s.review_summary()
        );
    }

    #[test]
    fn m_and_g_decide_then_move_to_the_next_value() {
        let (mut s, session) = folder(&[("courrier.txt", COURRIER)]);
        let (rose, gerant) = (id(&s, "Rose"), id(&s, "gérant"));
        // M sur « Rose » (déjà masquée d'office) : décidée, la file avance.
        assert_eq!(s.decide_current(true, false, &session), Some(rose));
        s.sync_review(&session);
        assert!(masked(&s, "Rose"));
        assert_eq!(s.review.current, Some(gerant));
        assert_eq!(s.queue_progress(), (1, 2));
        // L'écran défile jusqu'à « gérant ».
        let r = s.review.reveal.unwrap();
        let text = &s.document_view().unwrap().blocks[r.block].text;
        assert_eq!(&text[r.start..r.end], "gérant");
        // V : laissée visible, plus rien à décider.
        assert_eq!(s.decide_current(false, false, &session), Some(gerant));
        s.sync_review(&session);
        assert!(!masked(&s, "gérant"));
        assert_eq!(s.review.current, None);
        assert_eq!(s.undecided_count(), 0);
        assert_eq!(s.remaining_in("courrier.txt"), 0);
        // Rien ne change : rien n'est retenu.
        let n = s.history.len();
        assert!(!s.decide(gerant, false, &session));
        assert_eq!(s.history.len(), n);
    }

    #[test]
    fn j_and_k_walk_the_queue_and_wrap() {
        let (mut s, _) = folder(&[("courrier.txt", COURRIER)]);
        let (rose, gerant) = (id(&s, "Rose"), id(&s, "gérant"));
        assert_eq!(s.queue_step(true), Some(gerant));
        assert_eq!(s.queue_step(true), Some(rose), "reprise au début");
        assert_eq!(s.queue_step(false), Some(gerant), "K revient en arrière");
        let c = s.review.cursor.unwrap();
        assert_eq!(s.cursor_candidate(), Some(gerant));
        assert_eq!(c.block, 1);
    }

    #[test]
    fn decisions_are_undone_and_the_value_returns_to_the_queue() {
        let (mut s, session) = folder(&[("courrier.txt", COURRIER)]);
        let gerant = id(&s, "gérant");
        s.queue_step(true);
        assert!(s.decide(gerant, true, &session));
        s.sync_review(&session);
        assert!(masked(&s, "gérant"));
        assert_eq!(s.history.next_undo(), Some(Action::Mask));
        assert_eq!(s.undo(engine(), &session), Some(Action::Mask));
        s.sync_review(&session);
        assert!(!masked(&s, "gérant"));
        assert!(s.is_undecided(gerant));
        assert_eq!(s.redo(engine(), &session), Some(Action::Mask));
        assert!(!s.is_undecided(gerant));
    }

    #[test]
    fn click_toggles_every_occurrence_of_the_folder() {
        let (mut s, session) = folder(&[
            ("courrier.txt", COURRIER),
            ("note.txt", "Pierre Garnier passe lundi."),
        ]);
        let pg = id(&s, "Pierre Garnier");
        assert!(s.toggle_everywhere(pg, &session));
        s.sync_review(&session);
        let view = s.document_view().unwrap();
        assert_eq!(view.occurrences(pg).count(), 2);
        assert!(view.occurrences(pg).all(|(_, sp)| !sp.masked));
        // Seuls les blocs touchés sont recalculés : même résultat qu'une vue neuve.
        let fresh = s.analysis.as_ref().and_then(|a| a.document(0, &session));
        assert_eq!(s.document_view(), fresh.as_ref());
        s.select_document(1);
        s.sync_review(&session);
        let view = s.document_view().unwrap();
        assert_eq!(view.name, "note.txt");
        assert!(
            view.occurrences(pg).all(|(_, sp)| !sp.masked),
            "tout le dossier"
        );
        assert_eq!(s.history.next_undo(), Some(Action::Keep));
        s.undo(engine(), &session);
        s.sync_review(&session);
        assert!(
            s.document_view()
                .unwrap()
                .occurrences(pg)
                .all(|(_, sp)| sp.masked)
        );
        let fresh = s.analysis.as_ref().and_then(|a| a.document(1, &session));
        assert_eq!(s.document_view(), fresh.as_ref(), "annulation : vue à jour");
    }

    #[test]
    fn unverified_values_are_said_in_one_sentence() {
        let v = |names: &[&str]| names.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert_eq!(unverified_line(0, &[]), None);
        assert_eq!(
            unverified_line(3, &v(&["Standard Nautilus"])).as_deref(),
            Some(
                "4 valeurs n'ont pas été vérifiées : 3 resteront masquées, 1 restera visible \
                 (« Standard Nautilus »)."
            )
        );
        // Singulier.
        assert_eq!(
            unverified_line(1, &[]).as_deref(),
            Some("1 valeur n'a pas été vérifiée : elle restera masquée.")
        );
        assert_eq!(
            unverified_line(0, &v(&["Rose"])).as_deref(),
            Some("1 valeur n'a pas été vérifiée : elle restera visible (« Rose »).")
        );
        assert_eq!(
            unverified_line(1, &v(&["Rose", "Corail"])).as_deref(),
            Some(
                "3 valeurs n'ont pas été vérifiées : 1 restera masquée, 2 resteront visibles \
                 (« Rose », « Corail »)."
            )
        );
        assert_eq!(
            unverified_line(2, &[]).as_deref(),
            Some("2 valeurs n'ont pas été vérifiées : elles resteront masquées.")
        );
        // Trois valeurs visibles citées au plus, puis « … ».
        assert_eq!(
            unverified_line(0, &v(&["A", "B", "C", "D"])).as_deref(),
            Some(
                "4 valeurs n'ont pas été vérifiées : elles resteront visibles (« A », « B », \
                 « C », …)."
            )
        );
    }

    #[test]
    fn remaining_values_lead_to_the_first_one_in_its_document() {
        let (mut s, session) = folder(&[
            ("note.txt", "Pierre Garnier passe lundi."),
            ("courrier.txt", COURRIER),
        ]);
        // Premier document sans valeur à décider ; « Rose » et « gérant » sont
        // dans le second. La vue document est gardée (la vue tableau aussi,
        // voir le test suivant).
        assert_eq!(s.remaining_in("note.txt"), 0);
        assert_eq!(s.review.doc, 0);
        s.review.mode = VerifyMode::Document;
        assert!(s.review_first_undecided(&session));
        assert_eq!(s.review.mode, VerifyMode::Document);
        assert_eq!(s.review_document_name().as_deref(), Some("courrier.txt"));
        let rose = id(&s, "Rose");
        assert_eq!(s.review.current, Some(rose));
        assert_eq!(s.cursor_candidate(), Some(rose));
        // Masquée d'office, « gérant » laissé visible : le bandeau le dit.
        assert_eq!(
            s.unverified_line().as_deref(),
            Some(
                "2 valeurs n'ont pas été vérifiées : 1 restera masquée, 1 restera visible \
                 (« gérant »)."
            )
        );
        // « Rose » décidée : on va à « gérant ».
        s.decide(rose, true, &session);
        s.review.current = None;
        assert!(s.review_first_undecided(&session));
        assert_eq!(s.review.current, Some(id(&s, "gérant")));
        s.decide(id(&s, "gérant"), false, &session);
        assert!(!s.review_first_undecided(&session), "plus rien à décider");
        assert_eq!(s.unverified_line(), None);
    }

    #[test]
    fn remaining_values_are_shown_in_the_table_when_it_is_the_chosen_view() {
        let (mut s, session) = folder(&[
            ("note.txt", "Pierre Garnier passe lundi."),
            ("courrier.txt", COURRIER),
        ]);
        s.review.mode = VerifyMode::Table;
        // Une recherche et un filtre cachent « Rose » : ils sont levés.
        // (« Rose », à décider, est masquée par défaut : « Visibles » la cache.)
        s.search = "Garnier".to_owned();
        s.set_state_filter(StateFilter::Kept);
        assert!(s.review_first_undecided(&session));
        assert_eq!(s.review.mode, VerifyMode::Table, "la vue choisie reste");
        let rose = id(&s, "Rose");
        assert_eq!(s.review.current, Some(rose));
        assert_eq!(s.focus_value, Some(rose), "sa ligne est mise en avant");
        assert!(s.jump, "le tableau y défile");
        assert!(s.search.is_empty());
        assert!(!s.state_filter.any());
        assert!(s.visible().contains(&rose));
        // Plus rien à décider : rien ne change.
        s.decide(rose, true, &session);
        s.decide(id(&s, "gérant"), false, &session);
        s.focus_value = None;
        s.jump = false;
        assert!(!s.review_first_undecided(&session));
        assert_eq!(s.focus_value, None);
        assert!(!s.jump);
    }

    #[test]
    fn the_chosen_view_is_remembered() {
        let mut s = AnonymizeState::default();
        assert_eq!(s.review.mode, VerifyMode::Table, "le tableau d'abord");
        assert_eq!(VerifyMode::from_pref(false), VerifyMode::Table);
        assert_eq!(VerifyMode::from_pref(true), VerifyMode::Document);
        s.choose_mode(VerifyMode::Document);
        assert_eq!(s.review.mode, VerifyMode::Document);
        assert_eq!(s.review.mode_chosen, Some(VerifyMode::Document));
        // Un nouveau dossier garde la vue choisie.
        s.review.mode_chosen = None;
        s.review.reset();
        assert_eq!(s.review.mode, VerifyMode::Document);
    }

    #[test]
    fn documents_count_their_remaining_decisions() {
        let (mut s, session) = folder(&[
            ("courrier.txt", COURRIER),
            ("note.txt", "Rose passe lundi."),
        ]);
        assert_eq!(s.remaining_in("courrier.txt"), 2);
        assert_eq!(s.remaining_in("note.txt"), 1);
        assert_eq!(s.next_document_with_decisions(), Some(1));
        s.decide(id(&s, "Rose"), true, &session);
        assert_eq!(s.remaining_in("note.txt"), 0);
        assert_eq!(s.next_document_with_decisions(), None);
    }

    #[test]
    fn selection_masked_everywhere_then_undone() {
        let (mut s, session) = folder(&[
            ("courrier.txt", COURRIER),
            ("note.txt", "Le Projet Corail avance."),
        ]);
        let block = 2;
        let text = s.document_view().unwrap().blocks[block].text.clone();
        let start = text.find("Projet Corail").unwrap();
        s.select_text(Some(TextRange {
            block,
            start,
            end: start + "Projet Corail".len(),
        }));
        assert_eq!(s.selected_text().as_deref(), Some("Projet Corail"));
        assert_eq!(s.review.selection_kind, EntityKind::Autre);
        let added = s.mask_selection(false, &session).unwrap();
        s.sync_review(&session);
        assert!(s.review.selection.is_none());
        assert!(s.candidate(added).is_some_and(|c| c.selected));
        assert!(!s.is_undecided(added));
        assert_eq!(
            s.candidate(added).map(|c| c.occurrences),
            Some(2),
            "partout"
        );
        assert!(s.always.is_empty());
        assert_eq!(s.undo(engine(), &session), Some(Action::MaskEverywhere));
        assert!(s.candidate(added).is_none());
    }

    #[test]
    fn always_mask_joins_the_list_and_is_undone() {
        let (mut s, session) = folder(&[("courrier.txt", COURRIER)]);
        let text = s.document_view().unwrap().blocks[2].text.clone();
        let start = text.find("Corail").unwrap();
        s.select_text(Some(TextRange {
            block: 2,
            start,
            end: start + "Corail".len(),
        }));
        s.review.selection_kind = EntityKind::Societe;
        let added = s.mask_selection(true, &session).unwrap();
        assert_eq!(s.always, vec![("Corail".to_owned(), EntityKind::Societe)]);
        assert!(s.candidate(added).is_some_and(|c| c.selected));
        assert_eq!(s.undo(engine(), &session), Some(Action::AlwaysMask));
        assert!(s.always.is_empty(), "la liste revient aussi");
        // Une sélection vide ou faite d'espaces ne masque rien.
        s.select_text(Some(TextRange {
            block: 2,
            start: 7,
            end: 8,
        }));
        let n = s.history.len();
        assert_eq!(s.mask_selection(false, &session), None);
        assert_eq!(s.history.len(), n);
    }

    #[test]
    fn selecting_a_known_value_proposes_its_type() {
        let (mut s, _) = folder(&[("courrier.txt", COURRIER)]);
        let text = s.document_view().unwrap().blocks[0].text.clone();
        let start = text.find("Nouméa").unwrap();
        s.select_text(Some(TextRange {
            block: 0,
            start,
            end: start + "Nouméa".len(),
        }));
        assert_eq!(s.review.selection_kind, EntityKind::Lieu);
    }

    #[test]
    fn keyboard_cursor_and_word_selection() {
        let (mut s, _) = folder(&[("courrier.txt", COURRIER)]);
        // Flèches : chaque occurrence, dans l'ordre du texte.
        let first = s.move_cursor(true).unwrap();
        assert_eq!((first.block, first.start), (0, 0));
        assert_eq!(s.cursor_candidate(), Some(id(&s, "Rose")));
        let second = s.move_cursor(true).unwrap();
        assert_eq!(s.cursor_candidate(), Some(id(&s, "Pierre Garnier")));
        assert_eq!(s.move_cursor(false), Some(first));
        assert_eq!(s.move_cursor(false), Some(first), "pas avant la première");
        s.set_cursor(second);
        // Maj+→ : la sélection part de la valeur et s'étend d'un mot.
        s.extend_selection(true);
        assert_eq!(s.selected_text().as_deref(), Some("Pierre Garnier"));
        s.extend_selection(true);
        assert_eq!(s.selected_text().as_deref(), Some("Pierre Garnier à"));
        s.extend_selection(false);
        assert_eq!(
            s.selected_text().as_deref(),
            Some("rencontre Pierre Garnier à")
        );
    }

    #[test]
    fn find_in_document_ignores_accents_and_case() {
        let (mut s, _) = folder(&[("courrier.txt", COURRIER)]);
        let r = s.find_next("GERANT", None).unwrap();
        assert_eq!(r.block, 1);
        assert_eq!(s.selected_text().as_deref(), Some("gérant"));
        let r2 = s.find_next("gerant", Some(r)).unwrap();
        assert_eq!(r2.block, 3);
        assert_eq!(s.find_next("gerant", Some(r2)), Some(r), "reprise au début");
        assert_eq!(s.find_next("  ", None), None);
        assert_eq!(s.find_next("absent", None), None);
    }

    #[test]
    fn the_search_counts_its_results_and_steps_both_ways_in_a_loop() {
        let (mut s, _) = folder(&[("courrier.txt", COURRIER)]);
        // Rien de cherché : pas de compteur.
        assert_eq!(s.find_status(), None);
        s.review.search = "  ".to_owned();
        assert_eq!(s.find_status(), None);
        // « Rose » : deux fois (blocs 0 et 1).
        s.review.search = "ROSE".to_owned();
        assert_eq!(
            s.find_status(),
            Some(FindStatus {
                current: None,
                total: 2
            }),
            "aucun résultat courant avant le premier pas"
        );
        let first = s.find_step(true).unwrap();
        assert_eq!(first.block, 0);
        assert_eq!(s.selected_text().as_deref(), Some("Rose"));
        assert_eq!(s.review.reveal, Some(first), "l'écran y défile");
        let status = s.find_status().unwrap();
        assert_eq!(find_label(status), "1 sur 2");
        let second = s.find_step(true).unwrap();
        assert_eq!(second.block, 1);
        assert_eq!(find_label(s.find_status().unwrap()), "2 sur 2");
        // En boucle, dans les deux sens.
        assert_eq!(
            s.find_step(true),
            Some(first),
            "après le dernier : le premier"
        );
        assert_eq!(
            s.find_step(false),
            Some(second),
            "avant le premier : le dernier"
        );
        assert_eq!(s.find_step(false), Some(first));
        assert_eq!(find_label(s.find_status().unwrap()), "1 sur 2");
        // Sans résultat courant, le pas arrière va au dernier.
        s.clear_find();
        assert_eq!(s.find_step(false), Some(second));
        // Rien trouvé.
        s.review.search = "absent".to_owned();
        let none = s.find_status().unwrap();
        assert_eq!(none.total, 0);
        assert_eq!(find_label(none), "Aucun résultat");
        assert_eq!(s.find_step(true), None);
        assert_eq!(s.find_step(false), None);
        // Des résultats, aucun courant (sélection faite ailleurs).
        assert_eq!(
            find_label(FindStatus {
                current: None,
                total: 3
            }),
            "3 résultats"
        );
        assert_eq!(
            find_label(FindStatus {
                current: None,
                total: 1
            }),
            "1 résultat"
        );
    }

    #[test]
    fn the_search_in_the_preview_counts_and_steps_too() {
        let (mut s, _) = folder(&[("courrier.txt", COURRIER)]);
        let rose = tag_of(&s, "Rose");
        let inner = rose.trim_matches(|c| c == '[' || c == ']').to_owned();
        s.set_preview(true);
        s.review.search = inner.clone();
        let first = s.find_step(true).unwrap();
        assert_eq!(s.review.found, Some(first));
        assert_eq!(find_label(s.find_status().unwrap()), "1 sur 2");
        let last = s.find_step(false).unwrap();
        assert_eq!((last.block, preview_at(&s, last)), (1, inner));
        assert_eq!(find_label(s.find_status().unwrap()), "2 sur 2");
        assert!(s.review.selection.is_none(), "lecture seule");
    }

    /// Le compteur est lu à chaque image : les résultats ne sont recomptés
    /// que si le texte cherché, le document, la vue ou le texte changent.
    #[test]
    fn the_search_results_are_counted_once_until_something_changes() {
        let (mut s, session) = folder(&[("courrier.txt", COURRIER), ("note.txt", "Rose et Rose.")]);
        s.review.search = "rose".to_owned();
        assert_eq!(s.find_status().map(|f| f.total), Some(2));
        // Résultat retenu altéré à la main : s'il est relu tel quel, c'est
        // qu'il n'a pas été recompté.
        let marker = TextRange {
            block: 9,
            start: 0,
            end: 1,
        };
        let tamper = |s: &mut AnonymizeState| {
            if let Some(c) = s.review.find.as_mut() {
                c.found.push(marker);
            }
        };
        tamper(&mut s);
        assert_eq!(s.find_status().map(|f| f.total), Some(3), "pas recompté");
        // Une décision ne change pas le texte d'origine : pas recompté.
        assert!(s.decide(id(&s, "gérant"), true, &session));
        s.sync_review(&session);
        while s.review.refreshing() {
            s.sync_review(&session);
        }
        assert_eq!(s.find_status().map(|f| f.total), Some(3), "même texte");
        // Autre texte cherché : recompté.
        s.review.search = "rose ".to_owned();
        assert_eq!(s.find_status().map(|f| f.total), Some(3), "mêmes mots");
        s.review.search = "noumea".to_owned();
        assert_eq!(s.find_status().map(|f| f.total), Some(1));
        // Autre document : recompté.
        s.review.search = "rose".to_owned();
        assert_eq!(s.find_status().map(|f| f.total), Some(2));
        tamper(&mut s);
        s.select_document(1);
        s.sync_review(&session);
        assert_eq!(
            s.find_status().map(|f| f.total),
            Some(2),
            "« Rose et Rose. »"
        );
        // L'aperçu : son texte suit les décisions, il est recompté après
        // chacune.
        s.select_document(0);
        s.sync_review(&session);
        s.set_preview(true);
        s.review.search = "gerant".to_owned();
        assert_eq!(
            s.find_status().map(|f| f.total),
            Some(0),
            "« gérant » masqué"
        );
        assert!(s.decide(id(&s, "gérant"), false, &session));
        s.sync_review(&session);
        while s.review.refreshing() {
            s.sync_review(&session);
        }
        assert_eq!(
            s.find_status().map(|f| f.total),
            Some(2),
            "visible de nouveau"
        );
    }

    #[test]
    fn excerpt_surrounds_the_first_occurrence() {
        let (s, _) = folder(&[("courrier.txt", COURRIER)]);
        let (before, value, after) = s.excerpt(id(&s, "gérant")).unwrap();
        assert_eq!(before, "Le ");
        assert_eq!(value, "gérant");
        assert_eq!(after, ", Pierre Garnier, signe avec Rose.");
        assert_eq!(word_edge("ab cd", 0, true), 2);
        assert_eq!(word_edge("ab cd", 5, false), 3);
    }

    #[test]
    fn a_new_analysis_keeps_the_chosen_view_only() {
        let (mut s, session) = folder(&[("courrier.txt", COURRIER)]);
        s.review.mode = VerifyMode::Table;
        s.decide(id(&s, "Rose"), true, &session);
        s.review.reset();
        assert_eq!(s.review.mode, VerifyMode::Table);
        assert!(s.review.current.is_none() && s.document_view().is_none());
        assert!(!format!("{:?}", s.review).contains("Rose"));
    }
    fn tag_of(s: &AnonymizeState, v: &str) -> String {
        s.replacement_for(id(s, v)).unwrap_or_default()
    }

    /// Plage de la première occurrence de `needle` dans `text`.
    fn span_of(text: &str, needle: &str, candidate: usize, masked: bool) -> Span {
        let start = text.find(needle).unwrap_or(0);
        Span {
            start,
            end: start + needle.len(),
            candidate,
            masked,
        }
    }

    #[test]
    fn preview_block_replaces_only_masked_values() {
        let text = "Rose voit le gérant à Nouméa.";
        let spans = [
            span_of(text, "Rose", 1, true),
            span_of(text, "gérant", 2, false),
            span_of(text, "Nouméa", 3, true),
        ];
        let tag = |id: usize| match id {
            1 => Some("[PRENOM_1]".to_owned()),
            3 => Some("[LIEU_1]".to_owned()),
            _ => None,
        };
        let b = preview_block(text, &spans, tag);
        assert_eq!(b.text, "[PRENOM_1] voit le gérant à [LIEU_1].");
        // Les plages couvrent exactement les balises, dans le texte produit.
        let marked: Vec<&str> = b.replaced.iter().map(|(r, _)| &b.text[r.clone()]).collect();
        assert_eq!(marked, ["[PRENOM_1]", "[LIEU_1]"]);
        assert_eq!(
            b.replaced.iter().map(|(_, c)| *c).collect::<Vec<_>>(),
            [1, 3]
        );
        // Aucun remplacement connu : le texte reste tel quel, sans panique.
        let none = preview_block(text, &spans, |_| None);
        assert_eq!(none.text, text);
        assert!(none.replaced.is_empty());
        // Plages hors du texte ou qui se chevauchent : ignorées.
        let bad = [
            Span {
                start: 40,
                end: 50,
                candidate: 1,
                masked: true,
            },
            span_of(text, "Rose", 1, true),
            Span {
                start: 2,
                end: 6,
                candidate: 3,
                masked: true,
            },
        ];
        let b = preview_block(text, &bad, |_| Some("[X]".to_owned()));
        assert!(b.text.starts_with("[X]"), "{}", b.text);
        // Ni le texte ni les balises dans le Debug (invariant 3).
        let dbg = format!("{b:?}");
        assert!(!dbg.contains("Rose") && !dbg.contains("[X]"), "{dbg}");
    }

    /// Dossier analysé par le vrai moteur, pour l'objectif donné.
    fn analyzed_for(goal: anon_core::Goal, text: &str) -> (AnonymizeState, Session) {
        let mut s = AnonymizeState::default();
        s.add_files(
            [FileEntry::new(
                PathBuf::from("C:/d").join("compte-rendu.txt"),
                Some(1),
            )],
            &["txt"],
        );
        let _ = s.begin_analysis();
        let inputs = vec![InputFile::new("compte-rendu.txt", text.as_bytes().to_vec())];
        let mut session = Session::new();
        session.goal = goal;
        let a = engine().analyze(&inputs, &s.analyze_options(), &session, &NoProgress);
        assert!(s.analysis_done(inputs, Vec::new(), a, &session));
        s.sync_review(&session);
        while s.review.refreshing() {
            s.sync_review(&session);
        }
        (s, session)
    }

    const GERANT: &str = "Pierre Garnier, gérant de Nautilus Pacifique SARL, a signé.";

    /// Objectif « Masquer pour l'IA » : le poste n'est plus à décider, l'aperçu
    /// le montre en clair et la société masquée ; « Anonymiser définitivement »
    /// ne change rien (poste masqué, à confirmer comme avant).
    #[test]
    fn roles_are_not_in_the_queue_when_masking_for_the_ai() {
        use anon_core::Goal;
        let (s, _) = analyzed_for(Goal::Mask, GERANT);
        let gerant = id(&s, "gérant");
        assert_ne!(gerant, usize::MAX, "poste détecté");
        assert!(!s.queue().contains(&gerant), "{:?}", s.queue());
        assert!(!masked(&s, "gérant"));
        let company = tag_of(&s, "Nautilus Pacifique SARL");
        assert!(company.starts_with('['), "{company}");
        let preview: Vec<String> = s.preview_blocks().into_iter().map(|b| b.text).collect();
        assert_eq!(preview.len(), 1);
        assert!(preview[0].contains("gérant"), "{}", preview[0]);
        assert!(preview[0].contains(&company), "{}", preview[0]);
        assert!(!preview[0].contains("Nautilus"), "{}", preview[0]);

        let (s, _) = analyzed_for(Goal::Anonymize, GERANT);
        assert!(masked(&s, "gérant"));
        assert!(s.queue().contains(&id(&s, "gérant")), "{:?}", s.queue());
    }

    /// Le changement d'objectif après l'analyse met à jour les postes laissés
    /// par défaut, dans les deux sens, sans effacer une décision.
    #[test]
    fn switching_the_goal_after_the_analysis_updates_the_queue() {
        use anon_core::Goal;
        let (mut s, session) = analyzed_for(Goal::Mask, GERANT);
        let gerant = id(&s, "gérant");
        s.apply_goal_to_analysis(Goal::Anonymize, &session);
        assert!(masked(&s, "gérant"));
        assert!(s.queue().contains(&gerant), "{:?}", s.queue());
        s.apply_goal_to_analysis(Goal::Mask, &session);
        assert!(!masked(&s, "gérant"));
        assert!(!s.queue().contains(&gerant), "{:?}", s.queue());
        // Décision explicite : masquer le poste, puis changer d'objectif.
        assert!(s.decide(gerant, true, &session));
        s.apply_goal_to_analysis(Goal::Anonymize, &session);
        s.apply_goal_to_analysis(Goal::Mask, &session);
        assert!(masked(&s, "gérant"), "décision gardée");
    }

    #[test]
    fn the_preview_shows_the_tags_and_follows_every_decision() {
        let (mut s, session) = folder(&[("courrier.txt", COURRIER)]);
        let (rose, garnier) = (tag_of(&s, "Rose"), tag_of(&s, "Pierre Garnier"));
        let (lieu, mail) = (
            tag_of(&s, "Nouméa"),
            tag_of(&s, "pierre.garnier@example.com"),
        );
        assert!(rose.starts_with('[') && garnier.starts_with('['));
        let texts = |s: &AnonymizeState| -> Vec<String> {
            s.preview_blocks().into_iter().map(|b| b.text).collect()
        };
        // « gérant » est laissé visible d'office : il reste tel quel.
        assert_eq!(
            texts(&s),
            [
                format!("{rose} rencontre {garnier} à {lieu}."),
                format!("Le gérant, {garnier}, signe avec {rose}."),
                format!("Contact : {mail}, Projet Corail."),
                "Le gérant repart.".to_owned(),
            ]
        );
        // Une décision se lit tout de suite dans l'aperçu.
        let gerant = id(&s, "gérant");
        assert!(s.decide(gerant, true, &session));
        s.sync_review(&session);
        while s.review.refreshing() {
            s.sync_review(&session);
        }
        let tag = tag_of(&s, "gérant");
        assert!(tag.starts_with('['), "{tag}");
        assert_eq!(texts(&s)[3], format!("Le {tag} repart."));
        // Laissée visible de nouveau : le texte d'origine revient.
        assert!(s.decide(gerant, false, &session));
        s.sync_review(&session);
        while s.review.refreshing() {
            s.sync_review(&session);
        }
        assert_eq!(texts(&s)[3], "Le gérant repart.");
    }

    #[test]
    fn the_preview_is_read_only_and_drops_the_selection() {
        let (mut s, _) = folder(&[("courrier.txt", COURRIER)]);
        s.find_next("Corail", None);
        assert!(s.selected_text().is_some());
        assert!(!s.review.preview);
        s.set_preview(true);
        assert!(s.review.preview);
        assert!(s.selected_text().is_none() && s.review.cursor.is_none());
        s.set_preview(false);
        assert!(!s.review.preview);
        // Plan 7.1 : l'aperçu choisi est retenu ; une nouvelle analyse le garde.
        s.set_preview(true);
        s.review.reset();
        assert!(s.review.preview);
    }

    #[test]
    fn find_matches_lists_every_occurrence_in_reading_order() {
        let texts = ["Le Gérant, le gérant.", "rien", "GERANT"];
        let found = find_matches(texts.iter().copied(), " gerant ");
        let at: Vec<(usize, &str)> = found
            .iter()
            .map(|r| (r.block, &texts[r.block][r.start..r.end]))
            .collect();
        assert_eq!(at, [(0, "Gérant"), (0, "gérant"), (2, "GERANT")]);
        assert!(find_matches(texts.iter().copied(), "   ").is_empty());
        assert!(find_matches(texts.iter().copied(), "absent").is_empty());
        let first = found.first().copied();
        assert_eq!(next_match(&found, first), found.get(1).copied());
        assert_eq!(next_match(&found, found.last().copied()), first, "reprise");
        assert_eq!(next_match(&[], None), None);
    }

    /// Texte de l'aperçu sous la plage trouvée.
    fn preview_at(s: &AnonymizeState, r: TextRange) -> String {
        s.preview_blocks()[r.block].text[r.start..r.end].to_owned()
    }

    #[test]
    fn the_search_in_the_preview_finds_the_tags() {
        let (mut s, _) = folder(&[("courrier.txt", COURRIER)]);
        let rose = tag_of(&s, "Rose");
        let inner = rose.trim_matches(|c| c == '[' || c == ']').to_owned();
        s.set_preview(true);
        // La balise, sans accents ni casse, est trouvée : deux fois (blocs 0 et 1).
        let first = s.find_next(&inner.to_lowercase(), None).unwrap();
        assert_eq!((first.block, preview_at(&s, first)), (0, inner.clone()));
        assert_eq!(s.review.found, Some(first));
        assert_eq!(s.review.reveal, Some(first), "l'écran y défile");
        assert_eq!(s.current_find(), Some(first));
        // Lecture seule : rien n'est sélectionné dans le document.
        assert!(s.review.selection.is_none() && s.selected_text().is_none());
        let second = s.find_next(&inner, Some(first)).unwrap();
        assert_eq!((second.block, preview_at(&s, second)), (1, inner.clone()));
        assert_eq!(s.find_next(&inner, Some(second)), Some(first), "reprise");
        // Une valeur masquée n'est plus dans le texte qui partira.
        assert_eq!(s.find_next("Pierre Garnier", None), None);
        assert_eq!(s.find_next("pierre.garnier@example", None), None);
        // Une valeur laissée visible, si.
        let gerant = s.find_next("gérant", None).unwrap();
        assert_eq!((gerant.block, preview_at(&s, gerant)), (1, "gérant".into()));
        s.clear_find();
        assert!(s.review.found.is_none() && s.current_find().is_none());
    }

    #[test]
    fn the_searched_text_is_kept_when_the_view_changes() {
        let (mut s, _) = folder(&[("courrier.txt", COURRIER)]);
        s.review.search = "gerant".to_owned();
        let doc = s.find_next("gerant", None).unwrap();
        assert_eq!(s.selected_text().as_deref(), Some("gérant"));
        s.set_preview(true);
        assert_eq!(s.review.search, "gerant");
        assert!(
            s.review.selection.is_none(),
            "l'aperçu est en lecture seule"
        );
        let found = s.review.found.expect("retrouvé dans l'aperçu");
        assert_eq!(preview_at(&s, found), "gérant");
        s.set_preview(false);
        assert_eq!(s.review.search, "gerant");
        assert!(s.review.found.is_none());
        assert_eq!(s.review.selection, Some(doc), "retrouvé dans le document");
        // Pas de recherche : rien n'est sélectionné au changement de vue.
        s.review.search.clear();
        s.set_preview(true);
        s.set_preview(false);
        assert!(s.review.selection.is_none() && s.review.found.is_none());
    }

    #[test]
    fn the_found_passage_follows_the_decisions_in_the_preview() {
        let (mut s, session) = folder(&[("courrier.txt", COURRIER)]);
        s.review.search = "gerant".to_owned();
        s.set_preview(true);
        let found = s.review.found.expect("« gérant » est resté visible");
        assert!(!s.refresh_found(), "rien n'a changé : rien à recalculer");
        assert_eq!(s.review.found, Some(found));
        // « gérant » masqué : il n'est plus dans le texte qui partira.
        assert!(s.decide(id(&s, "gérant"), true, &session));
        s.sync_review(&session);
        while s.review.refreshing() {
            s.sync_review(&session);
        }
        assert!(s.refresh_found());
        assert_eq!(s.review.found, None);
        // Laissé visible de nouveau : un nouveau passage se trouve à la recherche.
        assert!(s.decide(id(&s, "gérant"), false, &session));
        s.sync_review(&session);
        while s.review.refreshing() {
            s.sync_review(&session);
        }
        assert!(s.find_next("gerant", None).is_some());
    }

    #[test]
    fn kept_values_and_the_notice_of_a_toggle() {
        let (mut s, session) = folder(&[("courrier.txt", COURRIER)]);
        let gerant = id(&s, "gérant");
        let garnier = id(&s, "Pierre Garnier");
        // « gérant » attend une décision : ni masquée, ni laissée visible.
        assert!(!s.kept_values().contains(&gerant));
        assert!(s.decide(gerant, false, &session));
        s.sync_review(&session);
        assert_eq!(s.kept_values(), [gerant]);
        assert_eq!(
            s.toggle_notice(gerant).as_deref(),
            Some("« gérant » reste visible partout.")
        );
        assert!(s.toggle_everywhere(garnier, &session));
        s.sync_review(&session);
        assert!(s.kept_values().contains(&garnier));
        assert!(s.toggle_everywhere(garnier, &session));
        assert_eq!(
            s.toggle_notice(garnier).as_deref(),
            Some("« Pierre Garnier » est masquée partout.")
        );
        assert_eq!(remaining_label(1), "1 restante");
        assert_eq!(remaining_label(0), "0 restantes");
        assert_eq!(remaining_label(3), "3 restantes");
    }
}
