//! Texte du document à vérifier : chaque occurrence d'une valeur est surlignée
//! (« masqué » neutre, « à décider » jaune) ; une valeur laissée visible est
//! soulignée d'un pointillé neutre.
//!
//! - Mise en page virtualisée : seuls les blocs visibles (plus celui du curseur
//!   et celui à montrer) sont mis en page ; les autres gardent leur hauteur
//!   mesurée, ou une estimation tant qu'ils n'ont jamais été affichés.
//! - Survol : infobulle (balise, type, « 10 fois ») ; clic : bascule de la
//!   valeur dans tout le dossier ; glisser : sélection de texte.
//! - Clavier : Tab atteint l'occurrence courante ; flèches, Espace, Maj+flèches
//!   et Échap sont rendus à l'appelant sous forme d'événements.
//! - Lecteurs d'écran : chaque surlignage visible est un nœud nommé
//!   « Jean Dupont, personne, masqué, 10 fois ».
//! - Surlignages : la mise en page ne porte que la couleur du texte ; fonds et
//!   soulignements sont peints à part, dans la hauteur du texte centrée dans
//!   sa ligne (comme [`marked_label`](crate::ui::widgets::field::marked_label)).

use crate::ui::state::review::{Occurrence, TextRange, preview_block};
use crate::ui::state::toasts::count_label;
use crate::ui::theme::{Weight, font, palette, radius, with_alpha};
use crate::ui::widgets::field::{char_index, mark_rects, paint_mark, range_rects, text_band};
use anon_core::{BlockRole, EntityKind};
use anon_engine::{DocBlock, DocumentView, Span};
use egui::text::{LayoutJob, TextFormat};
use egui::{
    Align, Color32, CornerRadius, EventFilter, FontId, Id, Key, Modifiers, Pos2, Rect, Sense,
    Stroke, StrokeKind, Ui, pos2, vec2,
};
use std::borrow::Cow;
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

/// Taille du texte du document.
pub const TEXT_SIZE: f32 = 15.0;
/// Hauteur d'une ligne de texte (place pour le fond des surlignages).
pub const LINE_HEIGHT: f32 = 26.0;
/// Espace entre deux blocs.
const BLOCK_GAP: f32 = 10.0;
/// Hauteur du libellé d'emplacement (« Page 3 », « En-tête ») au-dessus d'un bloc.
const LABEL_H: f32 = 22.0;
/// Largeur moyenne estimée d'un caractère, en part de la taille du texte
/// (estimation de la hauteur d'un bloc jamais affiché).
const CHAR_WIDTH_EM: f32 = 0.5;
/// Marge intérieure du texte, à gauche et à droite.
pub const PAPER_PAD_X: f32 = 32.0;
/// Marge intérieure du texte, en haut et en bas.
const PAPER_PAD_Y: f32 = 20.0;

/// Infobulle d'une valeur laissée visible.
pub const KEPT_HINT: &str = "Laissée visible : cliquez pour la masquer";
/// Pointillé d'une valeur laissée visible : rayon des points et écart.
const KEPT_DOT_RADIUS: f32 = 0.9;
const KEPT_DOT_SPACING: f32 = 3.5;

/// Ce que l'interface sait d'une valeur pour la dessiner et l'annoncer.
#[derive(Clone)]
pub struct ValueInfo {
    pub value: String,
    pub kind: EntityKind,
    /// Occurrences dans tout le dossier.
    pub occurrences: usize,
    /// Valeur ambiguë ou incertaine pas encore tranchée.
    pub pending: bool,
    /// Balise ou forme moins précise qui remplacera la valeur.
    pub replacement: Option<String>,
}

impl std::fmt::Debug for ValueInfo {
    /// Ni la valeur ni ce qui la remplace.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ValueInfo")
            .field("kind", &self.kind)
            .field("occurrences", &self.occurrences)
            .field("pending", &self.pending)
            .finish_non_exhaustive()
    }
}

/// Style d'une occurrence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    Masked,
    Pending,
    Kept,
}

pub fn look(span: &Span, info: Option<&ValueInfo>) -> Look {
    if info.is_some_and(|i| i.pending) {
        Look::Pending
    } else if span.masked {
        Look::Masked
    } else {
        Look::Kept
    }
}

/// Couleurs d'une occurrence : fond, texte, soulignement (`None` : valeur
/// laissée visible, sans surlignage).
pub fn look_style(look: Look) -> Option<(Color32, Color32, Stroke)> {
    let p = palette();
    match look {
        Look::Masked => Some((p.masked.fill, p.masked.ink, Stroke::new(1.5, p.masked.edge))),
        Look::Pending => Some((
            p.pending.fill,
            p.pending.ink,
            Stroke::new(2.5, p.pending.edge),
        )),
        Look::Kept => None,
    }
}

/// Type en minuscules dans une phrase (« personne »), sigles gardés (« IBAN »).
pub fn kind_in_sentence(kind: EntityKind) -> String {
    let label = kind.label();
    let mut chars = label.chars();
    match (chars.next(), chars.next()) {
        (Some(first), Some(second)) if second.is_lowercase() || !second.is_alphabetic() => {
            first.to_lowercase().chain(label.chars().skip(1)).collect()
        }
        _ => label.to_owned(),
    }
}

/// Annonce d'un surlignage pour les lecteurs d'écran :
/// « Jean Dupont, personne, masqué, 10 fois ».
pub fn announce(span: &Span, info: &ValueInfo) -> String {
    let state = match (look(span, Some(info)), span.masked) {
        (Look::Pending, true) => "à décider, masqué pour l'instant",
        (Look::Pending, false) => "à décider, visible pour l'instant",
        (_, true) => "masqué",
        (_, false) => "laissé visible",
    };
    format!(
        "{}, {}, {state}, {}",
        info.value,
        kind_in_sentence(info.kind),
        count_label(info.occurrences, "fois", "fois")
    )
}

/// Infobulle d'un surlignage : ce qui remplacera la valeur, son type, le
/// nombre d'occurrences et l'effet du clic.
pub fn tooltip(span: &Span, info: &ValueInfo) -> String {
    let times = count_label(info.occurrences, "fois", "fois");
    if !info.pending && !span.masked {
        return format!(
            "{KEPT_HINT}
{} · {times}",
            info.kind.label()
        );
    }
    let head = match (&info.replacement, span.masked) {
        (Some(r), true) => format!("{r} · {} · {times}", info.kind.label()),
        _ => format!("Laissé visible · {} · {times}", info.kind.label()),
    };
    let click = if span.masked {
        "Clic : laisser visible partout"
    } else {
        "Clic : masquer partout"
    };
    if info.pending {
        format!("{head}\nÀ décider · {click}")
    } else {
        format!("{head}\n{click}")
    }
}

/// Libellé d'emplacement d'un bloc, s'il change par rapport au précédent.
fn block_label(b: &DocBlock, prev: Option<&DocBlock>) -> Option<String> {
    let of = |b: &DocBlock| -> Option<String> {
        let role = match b.role {
            BlockRole::Header => Some("En-tête"),
            BlockRole::Footer => Some("Pied de page"),
            BlockRole::Comment => Some("Commentaire"),
            BlockRole::Note => Some("Note"),
            BlockRole::Metadata => Some("Propriétés du fichier"),
            BlockRole::Hyperlink => Some("Lien"),
            BlockRole::Formula => Some("Formule"),
            _ => None,
        };
        role.map(str::to_owned).or_else(|| {
            let loc = b.location.trim();
            let page = loc.strip_prefix("page ")?;
            let n: String = page.chars().take_while(char::is_ascii_digit).collect();
            (!n.is_empty()).then(|| format!("Page {n}"))
        })
    };
    let mine = of(b)?;
    (prev.and_then(of).as_deref() != Some(mine.as_str())).then_some(mine)
}

/// Hauteur estimée d'un bloc jamais affiché.
fn estimate(b: &DocBlock, label: bool, width: f32) -> f32 {
    let per_row = (width / (TEXT_SIZE * CHAR_WIDTH_EM)).max(1.0);
    let rows: f32 = b
        .text
        .split('\n')
        .map(|line| (line.chars().count() as f32 / per_row).ceil().max(1.0))
        .sum();
    rows * LINE_HEIGHT + BLOCK_GAP + if label { LABEL_H } else { 0.0 }
}

/// Mise en page des blocs pour une largeur : libellés d'emplacement, hauteurs
/// estimées, et hauteurs mesurées des blocs déjà affichés.
#[derive(Clone, Default)]
struct Heights {
    width: f32,
    labels: Vec<Option<String>>,
    estimated: Vec<f32>,
    measured: Vec<Option<f32>>,
}

impl Heights {
    fn new(view: &DocumentView, width: f32) -> Self {
        let labels: Vec<Option<String>> = view
            .blocks
            .iter()
            .enumerate()
            .map(|(i, b)| block_label(b, i.checked_sub(1).and_then(|j| view.blocks.get(j))))
            .collect();
        let estimated = view
            .blocks
            .iter()
            .zip(&labels)
            .map(|(b, l)| estimate(b, l.is_some(), width))
            .collect();
        Self {
            width,
            labels,
            estimated,
            measured: vec![None; view.blocks.len()],
        }
    }

    fn of(&self, i: usize) -> f32 {
        self.measured
            .get(i)
            .copied()
            .flatten()
            .or_else(|| self.estimated.get(i).copied())
            .unwrap_or(LINE_HEIGHT)
    }
}

/// Événements du texte, appliqués par l'appelant à l'état.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct DocEvents {
    /// Clic sur un surlignage : valeur à basculer dans tout le dossier.
    pub toggled: Option<usize>,
    /// Le curseur clavier va sur cette occurrence (clic, Tab).
    pub cursor: Option<Occurrence>,
    /// Flèches : occurrence suivante (`true`) ou précédente.
    pub step: Option<bool>,
    /// Espace ou Entrée sur l'occurrence courante.
    pub toggle_cursor: bool,
    /// Maj+→ ou Maj+← : étendre la sélection d'un mot.
    pub extend: Option<bool>,
    /// Nouvelle sélection à la souris (`Some(None)` : effacée).
    pub selection: Option<Option<TextRange>>,
    /// Le passage demandé est à l'écran.
    pub revealed: bool,
    /// Le texte a le focus clavier.
    pub focused: bool,
    /// Occurrence qui a le focus clavier.
    pub focused_at: Option<Occurrence>,
    /// Échap avec le focus dans le texte.
    pub escape: bool,
    /// Premier bloc entièrement visible à l'écran.
    pub first_visible: usize,
}

/// Bloc mis en page à cette image, avec le texte qu'il montre (celui du
/// document, ou celui de l'aperçu).
struct Placed<'a> {
    block: usize,
    pos: Pos2,
    galley: Arc<egui::Galley>,
    shown: Cow<'a, DocBlock>,
}

/// Bloc tel qu'il partira (aperçu « Ce que l'IA verra ») : chaque valeur
/// masquée est remplacée par sa balise ou sa forme moins précise, et ne reste
/// à surligner que ce remplacement ; les valeurs laissées visibles sont du
/// texte ordinaire.
pub fn preview_doc_block(b: &DocBlock, values: &HashMap<usize, ValueInfo>) -> DocBlock {
    let shown = preview_block(&b.text, &b.spans, |id| {
        values.get(&id).and_then(|v| v.replacement.clone())
    });
    DocBlock {
        spans: shown
            .replaced
            .iter()
            .map(|(r, candidate)| Span {
                start: r.start,
                end: r.end,
                candidate: *candidate,
                masked: true,
            })
            .collect(),
        text: shown.text,
        role: b.role,
        location: b.location.clone(),
    }
}

/// Octet d'un indice de caractère du texte.
fn byte_index(text: &str, chars: usize) -> usize {
    text.char_indices()
        .nth(chars)
        .map_or(text.len(), |(b, _)| b)
}

/// Police du texte du document.
fn text_font() -> FontId {
    font(Weight::Regular, TEXT_SIZE)
}

/// Occurrences d'un bloc (octets, triées, sans chevauchement ni plage hors du
/// texte) et leur style, valeurs gardées comprises.
fn block_marks(b: &DocBlock, values: &HashMap<usize, ValueInfo>) -> Vec<(Range<usize>, Look)> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    for s in &b.spans {
        if s.start < pos || b.text.get(s.start..s.end).is_none() {
            continue;
        }
        out.push((s.start..s.end, look(s, values.get(&s.candidate))));
        pos = s.end;
    }
    out
}

/// Mise en page d'un bloc. Seule la couleur du texte des occurrences change :
/// leur fond et leur soulignement sont peints à part ([`highlight_rects`]).
/// Avec un interligne plus grand que la police, epaint peindrait le fond d'une
/// section sur toute la hauteur de ligne à partir du haut du texte : il
/// déborderait sur la ligne suivante, soulignement compris.
fn job_for(b: &DocBlock, values: &HashMap<usize, ValueInfo>, width: f32) -> LayoutJob {
    let p = palette();
    let base = TextFormat {
        font_id: text_font(),
        color: p.text,
        line_height: Some(LINE_HEIGHT),
        valign: Align::Center,
        ..Default::default()
    };
    let mut job = LayoutJob::default();
    job.wrap.max_width = width;
    let mut pos = 0usize;
    for (m, look) in block_marks(b, values) {
        if let Some(t) = b.text.get(pos..m.start)
            && !t.is_empty()
        {
            job.append(t, 0.0, base.clone());
        }
        if let Some(t) = b.text.get(m.clone()) {
            let color = look_style(look).map_or(p.text, |(_, ink, _)| ink);
            job.append(
                t,
                0.0,
                TextFormat {
                    color,
                    ..base.clone()
                },
            );
        }
        pos = m.end;
    }
    if let Some(t) = b.text.get(pos..)
        && !t.is_empty()
    {
        job.append(t, 0.0, base.clone());
    }
    if job.is_empty() {
        job.append(" ", 0.0, base);
    }
    job
}

/// Rectangles du fond des occurrences surlignées (masquées, à décider) d'un
/// bloc mis en page par [`job_for`], relatifs à la galée : un par ligne, dans
/// la hauteur du texte centrée dans sa ligne, jamais sur la ligne voisine.
pub fn highlight_rects(
    b: &DocBlock,
    values: &HashMap<usize, ValueInfo>,
    galley: &egui::Galley,
    font_height: f32,
) -> Vec<(Rect, Look)> {
    block_marks(b, values)
        .into_iter()
        .filter(|(_, look)| *look != Look::Kept)
        .flat_map(|(m, look)| {
            let (a, z) = (char_index(&b.text, m.start), char_index(&b.text, m.end));
            mark_rects(galley, a, z, font_height)
                .into_iter()
                .map(move |r| (r, look))
        })
        .collect()
}

/// Rectangles des valeurs laissées visibles d'un bloc (relatifs à la galée),
/// à souligner d'un pointillé : un par ligne, comme [`highlight_rects`].
pub fn kept_rects(
    b: &DocBlock,
    values: &HashMap<usize, ValueInfo>,
    galley: &egui::Galley,
    font_height: f32,
) -> Vec<Rect> {
    block_marks(b, values)
        .into_iter()
        .filter(|(_, look)| *look == Look::Kept)
        .flat_map(|(m, _)| {
            let (a, z) = (char_index(&b.text, m.start), char_index(&b.text, m.end));
            mark_rects(galley, a, z, font_height)
        })
        .collect()
}

/// Soulignement pointillé neutre d'une valeur laissée visible, au bas de `r`.
pub fn paint_kept(painter: &egui::Painter, r: Rect) {
    let y = r.bottom() - 1.0;
    painter.extend(egui::Shape::dotted_line(
        &[pos2(r.left() + 1.0, y), pos2(r.right() - 1.0, y)],
        palette().text_secondary,
        KEPT_DOT_SPACING,
        KEPT_DOT_RADIUS,
    ));
}

/// Identifiant du nœud d'une occurrence.
pub fn span_id(doc: &str, block: usize, start: usize) -> Id {
    Id::unique(("occurrence", doc, block, start))
}

/// Entrées du texte.
pub struct DocInput<'a> {
    pub view: &'a DocumentView,
    pub values: &'a HashMap<usize, ValueInfo>,
    pub cursor: Option<Occurrence>,
    pub selection: Option<TextRange>,
    /// Résultat de la recherche pendant l'aperçu : plage du texte tel qu'il
    /// partira (octets de `preview_doc_block`), surlignée comme une sélection.
    pub found: Option<TextRange>,
    pub reveal: Option<TextRange>,
    /// Aperçu « Ce que l'IA verra » : le texte avec ses balises, en lecture
    /// seule (ni sélection, ni décision au clic ou au clavier).
    pub preview: bool,
}

impl std::fmt::Debug for DocInput<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DocInput")
            .field("view", &self.view)
            .field("cursor", &self.cursor)
            .field("selection", &self.selection)
            .field("found", &self.found)
            .field("preview", &self.preview)
            .finish_non_exhaustive()
    }
}

/// Dessine le texte dans tout l'espace disponible.
pub fn show(ui: &mut Ui, input: &DocInput<'_>) -> DocEvents {
    let p = palette();
    let mut ev = DocEvents::default();
    let view = input.view;
    let doc = view.name.as_str();
    let preview = input.preview;
    let heights_id = Id::unique(("hauteurs", doc, preview));
    let had_focus_id = Id::unique(("texte-focus", doc));
    let anchor_id = Id::unique(("debut-selection", doc));
    let prev_cursor_id = Id::unique(("curseur-precedent", doc));
    let had_focus: bool = ui.data(|d| d.get_temp(had_focus_id).unwrap_or(false));
    let prev_cursor: Option<Occurrence> = ui.data(|d| d.get_temp(prev_cursor_id)).flatten();

    // Aperçu : les valeurs ne sont plus « à décider », tout est du texte parti.
    let preview_values: HashMap<usize, ValueInfo>;
    let values: &HashMap<usize, ValueInfo> = if preview {
        preview_values = input
            .values
            .iter()
            .map(|(id, v)| {
                (
                    *id,
                    ValueInfo {
                        pending: false,
                        ..v.clone()
                    },
                )
            })
            .collect();
        &preview_values
    } else {
        input.values
    };

    let avail_w = ui.available_width();
    let width = (avail_w - 2.0 * PAPER_PAD_X - 12.0).max(120.0);
    let mut heights: Heights = ui
        .data_mut(|d| d.remove_temp(heights_id))
        .unwrap_or_default();
    if (heights.width - width).abs() > 0.5 || heights.measured.len() != view.blocks.len() {
        heights = Heights::new(view, width);
    }
    let labels = std::mem::take(&mut heights.labels);
    // Débuts des blocs (y relatif au haut du texte).
    let mut offsets = Vec::with_capacity(view.blocks.len() + 1);
    let mut y = PAPER_PAD_Y;
    for i in 0..view.blocks.len() {
        offsets.push(y);
        y += heights.of(i);
    }
    let total = y + PAPER_PAD_Y;

    // Passage à montrer hors de l'écran : on y saute d'abord par l'estimation.
    let mut area = egui::ScrollArea::vertical()
        .id_salt(("texte-document", doc))
        .auto_shrink([false, false]);
    let jump_id = Id::unique(("saut", doc));
    if let Some(y) = ui.data_mut(|d| d.remove_temp::<f32>(jump_id)) {
        area = area.vertical_scroll_offset(y);
    }

    let mut jump_to: Option<f32> = None;
    let mut measured_changed = false;
    // Pas d'élastique au bord : la hauteur estimée des blocs jamais affichés
    // change quand ils sont mesurés, le texte ne doit pas rebondir.
    ui.spacing_mut().scroll.kinetic.rubber_band = false;
    area.show_viewport(ui, |ui, viewport| {
        let origin = ui.max_rect().min;
        let content = Rect::from_min_size(origin, vec2(avail_w.max(1.0), total));
        // Fond : sélection à la souris, clic hors des valeurs.
        let bg = ui.interact(
            content,
            Id::unique(("fond-texte", doc)),
            if preview {
                Sense::hover()
            } else {
                Sense::CLICK | Sense::DRAG
            },
        );

        // Blocs à mettre en page : visibles, plus curseur et passage à montrer.
        let first = offsets.partition_point(|&o| o < viewport.min.y - LINE_HEIGHT * 4.0);
        let first = first.saturating_sub(1);
        let mut wanted: Vec<usize> = (first..view.blocks.len())
            .take_while(|&i| offsets.get(i).is_some_and(|&o| o <= viewport.max.y))
            .collect();
        let visible: Vec<usize> = wanted.clone();
        // Premier bloc entièrement à l'écran.
        ev.first_visible = offsets.partition_point(|&o| o < viewport.min.y);
        for extra in [input.cursor.map(|c| c.block), input.reveal.map(|r| r.block)]
            .into_iter()
            .flatten()
        {
            if extra < view.blocks.len() && !wanted.contains(&extra) {
                wanted.push(extra);
            }
        }

        let left = origin.x + PAPER_PAD_X;
        let mut placed: Vec<Placed> = Vec::with_capacity(wanted.len());
        for &bi in &wanted {
            let Some(b) = view.blocks.get(bi) else {
                continue;
            };
            let mut top = origin.y + offsets.get(bi).copied().unwrap_or(0.0);
            let has_label = labels.get(bi).and_then(Option::as_ref);
            if let Some(label) = has_label {
                ui.painter().text(
                    pos2(left, top + LABEL_H / 2.0),
                    egui::Align2::LEFT_CENTER,
                    label.to_uppercase(),
                    font(Weight::Semibold, p.text_xs),
                    p.text_secondary,
                );
                top += LABEL_H;
            }
            let shown = if preview {
                Cow::Owned(preview_doc_block(b, input.values))
            } else {
                Cow::Borrowed(b)
            };
            let galley = ui.painter().layout_job(job_for(&shown, values, width));
            let h = galley.size().y + BLOCK_GAP + if has_label.is_some() { LABEL_H } else { 0.0 };
            if let Some(m) = heights.measured.get_mut(bi)
                && m.is_none_or(|old| (old - h).abs() > 0.5)
            {
                *m = Some(h);
                measured_changed = true;
            }
            placed.push(Placed {
                block: bi,
                pos: pos2(left, top),
                galley,
                shown,
            });
        }

        // Surlignages sous le texte, dans la hauteur du texte de chaque ligne ;
        // pointillé sous les valeurs laissées visibles (pas dans l'aperçu, où
        // elles sont du texte ordinaire).
        let font_height = ui.fonts_mut(|f| f.row_height(&text_font()));
        for pl in &placed {
            for (r, look) in highlight_rects(&pl.shown, values, &pl.galley, font_height) {
                if let Some((fill, _, line)) = look_style(look) {
                    paint_mark(ui.painter(), r.translate(pl.pos.to_vec2()), fill, line);
                }
            }
            if !preview {
                for r in kept_rects(&pl.shown, values, &pl.galley, font_height) {
                    paint_kept(ui.painter(), r.translate(pl.pos.to_vec2()));
                }
            }
        }
        for pl in &placed {
            ui.painter().galley(pl.pos, Arc::clone(&pl.galley), p.text);
        }
        // Sélection, par-dessus le texte (les surlignages ont leur propre fond).
        if let Some(sel) = input.selection
            && !preview
            && let Some(pl) = placed.iter().find(|pl| pl.block == sel.block)
            && let Some(b) = view.blocks.get(sel.block)
        {
            let (a, z) = (char_index(&b.text, sel.start), char_index(&b.text, sel.end));
            for r in mark_rects(&pl.galley, a, z, font_height) {
                ui.painter().rect(
                    r.translate(pl.pos.to_vec2()),
                    radius(2.0),
                    with_alpha(p.primary, 0.28),
                    Stroke::new(1.0, p.border_focus),
                    StrokeKind::Inside,
                );
            }
        }

        // Aperçu : le résultat de la recherche, dans le texte tel qu'il partira.
        if preview
            && let Some(f) = input.found
            && let Some(pl) = placed.iter().find(|pl| pl.block == f.block)
        {
            let (a, z) = (
                char_index(&pl.shown.text, f.start),
                char_index(&pl.shown.text, f.end),
            );
            for r in mark_rects(&pl.galley, a, z, font_height) {
                ui.painter().rect(
                    r.translate(pl.pos.to_vec2()),
                    radius(2.0),
                    with_alpha(p.primary, 0.28),
                    Stroke::new(1.0, p.border_focus),
                    StrokeKind::Inside,
                );
            }
        }

        // Occurrences : survol, clic, focus, annonce.
        let tab_target = input.cursor.or_else(|| {
            visible.iter().find_map(|bi| {
                view.blocks.get(*bi).and_then(|b| {
                    b.spans.first().map(|s| Occurrence {
                        block: *bi,
                        start: s.start,
                    })
                })
            })
        });
        let mut focused_occ = None;
        // Aperçu : lecture seule, aucune occurrence n'est cliquable.
        for pl in placed.iter().filter(|_| !preview) {
            let Some(b) = view.blocks.get(pl.block) else {
                continue;
            };
            for s in &b.spans {
                let Some(info) = input.values.get(&s.candidate) else {
                    continue;
                };
                let occ = Occurrence {
                    block: pl.block,
                    start: s.start,
                };
                let rects: Vec<Rect> = range_rects(
                    &pl.galley,
                    char_index(&b.text, s.start),
                    char_index(&b.text, s.end),
                )
                .into_iter()
                .map(|r| r.translate(pl.pos.to_vec2()))
                .collect();
                let Some(first_rect) = rects.first().copied() else {
                    continue;
                };
                // Cadres de survol et de focus autour du surlignage, pas de la
                // ligne entière (la zone cliquable, elle, garde la ligne).
                let bands: Vec<Rect> = rects.iter().map(|r| text_band(*r, font_height)).collect();
                let is_cursor = input.cursor == Some(occ);
                let sense = if tab_target == Some(occ) {
                    Sense::click()
                } else {
                    Sense::CLICK
                };
                let id = span_id(doc, pl.block, s.start);
                let r = ui.interact(first_rect, id, sense);
                let label = announce(s, info);
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
                // Les lignes suivantes d'une valeur coupée réagissent aussi.
                let mut hovered = r.hovered();
                let mut clicked = r.clicked();
                for (k, extra) in rects.iter().enumerate().skip(1) {
                    let rr = ui.interact(*extra, id.with(k), Sense::CLICK);
                    hovered |= rr.hovered();
                    clicked |= rr.clicked();
                }
                let look = look(s, Some(info));
                if hovered {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    for rr in &bands {
                        ui.painter().rect_stroke(
                            rr.expand(2.0),
                            radius(4.0),
                            Stroke::new(1.5, with_alpha(p.border_focus, 0.6)),
                            StrokeKind::Outside,
                        );
                    }
                }
                if look == Look::Kept && hovered {
                    for rr in &bands {
                        ui.painter().rect_filled(
                            *rr,
                            CornerRadius::same(3),
                            with_alpha(p.hover_strong, 0.5),
                        );
                    }
                }
                let has_focus = r.has_focus();
                if is_cursor || has_focus {
                    let w = if has_focus { 2.5 } else { 1.5 };
                    for rr in &bands {
                        ui.painter().rect_stroke(
                            rr.expand(3.0),
                            radius(5.0),
                            Stroke::new(w, p.border_focus),
                            StrokeKind::Outside,
                        );
                    }
                }
                if has_focus {
                    focused_occ = Some(occ);
                }
                if hovered {
                    let tip = tooltip(s, info);
                    r.clone().on_hover_text(tip);
                }
                if clicked {
                    ev.toggled = Some(s.candidate);
                    ev.cursor = Some(occ);
                    r.request_focus();
                }
            }
        }

        // Le texte avait le focus et le curseur a bougé (flèches, J, K) : le
        // focus suit. S'il est parti par Tab, le curseur n'a pas bougé : on le
        // laisse partir.
        if had_focus
            && !preview
            && input.cursor != prev_cursor
            && let Some(c) = input.cursor
            && focused_occ != Some(c)
        {
            let id = span_id(doc, c.block, c.start);
            ui.memory_mut(|m| m.request_focus(id));
            ui.ctx().request_repaint();
            focused_occ = Some(c);
        } else if let Some(f) = focused_occ
            && input.cursor != Some(f)
            && ev.cursor.is_none()
        {
            // Arrivée par Tab sur la première occurrence visible.
            ev.cursor = Some(f);
        }
        ev.focused = focused_occ.is_some();
        ev.focused_at = focused_occ;
        if let Some(f) = focused_occ {
            let id = span_id(doc, f.block, f.start);
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    id,
                    EventFilter {
                        tab: false,
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        escape: true,
                    },
                );
            });
        }

        // Sélection à la souris, limitée au bloc où elle commence.
        let hit = |pos: Pos2| -> Option<(usize, usize)> {
            let pl = placed
                .iter()
                .filter(|pl| visible.contains(&pl.block))
                .min_by(|a, b| {
                    let da = dist_y(pos.y, a.pos.y, a.pos.y + a.galley.size().y);
                    let db = dist_y(pos.y, b.pos.y, b.pos.y + b.galley.size().y);
                    da.total_cmp(&db)
                })?;
            let b = view.blocks.get(pl.block)?;
            let c = pl.galley.cursor_from_pos(pos - pl.pos);
            Some((pl.block, byte_index(&b.text, c.index.0)))
        };
        // Le glissement commence là où le bouton a été enfoncé.
        if bg.drag_started()
            && let Some(pos) = ui
                .input(|i| i.pointer.press_origin())
                .or(bg.interact_pointer_pos())
            && let Some(start) = hit(pos)
        {
            ui.data_mut(|d| d.insert_temp(anchor_id, start));
        }
        let anchor: Option<(usize, usize)> = ui.data(|d| d.get_temp(anchor_id));
        if bg.dragged()
            && let Some((block, a)) = anchor
            && let Some(pos) = bg.interact_pointer_pos()
            && let Some((hb, h)) = hit(pos)
            && let Some(b) = view.blocks.get(block)
        {
            let h = if hb == block {
                h
            } else if hb > block {
                b.text.len()
            } else {
                0
            };
            let range = TextRange {
                block,
                start: a.min(h),
                end: a.max(h),
            };
            // Seulement si elle change : un glissement immobile ne redessine pas.
            let new = (range.start < range.end).then_some(range);
            if new != input.selection {
                ev.selection = Some(new);
            }
        }
        if bg.drag_stopped() {
            ui.data_mut(|d| d.remove::<(usize, usize)>(anchor_id));
        }
        if bg.clicked() && input.selection.is_some() {
            ev.selection = Some(None);
        }
        if bg.dragged() || bg.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
        }

        // Passage à montrer : visible, on le centre ; sinon on y saute.
        if let Some(rv) = input.reveal {
            let rect = placed
                .iter()
                .find(|pl| pl.block == rv.block)
                .and_then(|pl| {
                    if preview {
                        // Résultat de la recherche : sa plage est dans le texte
                        // tel qu'il partira.
                        if input.found == Some(rv) {
                            let (a, z) = (
                                char_index(&pl.shown.text, rv.start),
                                char_index(&pl.shown.text, rv.end),
                            );
                            return range_rects(&pl.galley, a, z)
                                .into_iter()
                                .reduce(|a, b| a.union(b))
                                .map(|r| r.translate(pl.pos.to_vec2()));
                        }
                        // Autre passage (le texte a changé de forme) : on
                        // montre le bloc entier.
                        return Some(Rect::from_min_size(pl.pos, pl.galley.size()));
                    }
                    let b = view.blocks.get(rv.block)?;
                    let rs = range_rects(
                        &pl.galley,
                        char_index(&b.text, rv.start),
                        char_index(&b.text, rv.end),
                    );
                    rs.into_iter()
                        .reduce(|a, b| a.union(b))
                        .map(|r| r.translate(pl.pos.to_vec2()))
                });
            let on_screen = visible.contains(&rv.block);
            match rect {
                Some(r) if on_screen => {
                    if !viewport
                        .translate(origin.to_vec2())
                        .shrink2(vec2(0.0, 24.0))
                        .contains_rect(r)
                    {
                        ui.scroll_to_rect_animation(
                            r,
                            Some(Align::Center),
                            egui::style::ScrollAnimation::none(),
                        );
                    }
                    ev.revealed = true;
                }
                _ => {
                    let target =
                        offsets.get(rv.block).copied().unwrap_or(0.0) - viewport.height() / 3.0;
                    jump_to = Some(target.max(0.0));
                }
            }
        }

        ui.advance_cursor_after_rect(content);
    });

    // Clavier, quand une occurrence a le focus.
    if ev.focused {
        ui.input_mut(|i| {
            if i.consume_key(Modifiers::SHIFT, Key::ArrowRight) {
                ev.extend = Some(true);
            }
            if i.consume_key(Modifiers::SHIFT, Key::ArrowLeft) {
                ev.extend = Some(false);
            }
            if i.consume_key(Modifiers::NONE, Key::ArrowRight)
                || i.consume_key(Modifiers::NONE, Key::ArrowDown)
            {
                ev.step = Some(true);
            }
            if i.consume_key(Modifiers::NONE, Key::ArrowLeft)
                || i.consume_key(Modifiers::NONE, Key::ArrowUp)
            {
                ev.step = Some(false);
            }
            if i.consume_key(Modifiers::NONE, Key::Space)
                || i.consume_key(Modifiers::NONE, Key::Enter)
            {
                ev.toggle_cursor = true;
            }
            if i.consume_key(Modifiers::NONE, Key::Escape) {
                ev.escape = true;
            }
        });
        // Échap : efface la sélection, sinon quitte le texte.
        if ev.escape {
            if input.selection.is_some() {
                ev.selection = Some(None);
            } else if let Some(f) = ev.focused_at {
                let id = span_id(doc, f.block, f.start);
                ui.memory_mut(|m| m.surrender_focus(id));
            }
        }
    }
    if let Some(y) = jump_to {
        ui.data_mut(|d| d.insert_temp(jump_id, y));
        ui.ctx().request_repaint();
    }
    if measured_changed {
        ui.ctx().request_repaint();
    }
    heights.labels = labels;
    ui.data_mut(|d| {
        d.insert_temp(heights_id, heights);
        d.insert_temp(had_focus_id, ev.focused);
        d.insert_temp(prev_cursor_id, input.cursor);
    });
    ev
}

/// Distance verticale d'un point à un intervalle.
fn dist_y(y: f32, top: f32, bottom: f32) -> f32 {
    if y < top {
        top - y
    } else if y > bottom {
        y - bottom
    } else {
        0.0
    }
}

/// Repère de légende : « Masqué », « À décider », « Laissé visible ».
pub fn legend_swatch(ui: &mut Ui, look: Look, text: &str) {
    let p = palette();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let (rect, _) = ui.allocate_exact_size(vec2(26.0, 14.0), Sense::hover());
        let (fill, edge, w) = match look {
            Look::Pending => (p.pending.fill, p.pending.edge, 3.0),
            Look::Masked => (p.masked.fill, p.masked.edge, 2.0),
            Look::Kept => {
                paint_kept(ui.painter(), rect.shrink2(vec2(1.0, 0.0)));
                (Color32::TRANSPARENT, Color32::TRANSPARENT, 0.0)
            }
        };
        if look != Look::Kept {
            ui.painter().rect_filled(rect, radius(4.0), fill);
            ui.painter().line_segment(
                [
                    pos2(rect.left() + 2.0, rect.bottom() - w / 2.0),
                    pos2(rect.right() - 2.0, rect.bottom() - w / 2.0),
                ],
                Stroke::new(w, edge),
            );
        }
        ui.label(
            egui::RichText::new(text)
                .font(font(Weight::Regular, p.text_xs))
                .color(p.text_secondary),
        );
    });
}

/// Vrai si une occurrence du document `doc` avait le focus clavier à la
/// dernière image (M et G s'appliquent alors à la valeur sous le curseur).
pub fn has_focus(ctx: &egui::Context, doc: &str) -> bool {
    ctx.data(|d| {
        d.get_temp(Id::unique(("texte-focus", doc)))
            .unwrap_or(false)
    })
}

/// Couleur du fond de la page de texte.
pub fn paper_fill() -> Color32 {
    palette().surface
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::moteur::IaStatus;
    use crate::ui::AnonApp;
    use crate::ui::platform::NullPlatform;
    use crate::ui::state::review::VerifyMode;
    use crate::ui::state::workspace::Step;
    use std::time::{Duration, Instant};

    /// Budget d'une image : 60 images par seconde.
    const FRAME_BUDGET: Duration = Duration::from_millis(16);
    /// Paragraphes d'une page du document fictif (environ 3 600 caractères).
    const PARAGRAPHS_PER_PAGE: usize = 12;

    /// Document fictif de `pages` pages : personnes, villes, emails en
    /// `example.com`, des paragraphes tous différents.
    fn long_text(pages: usize) -> String {
        const PRENOMS: [(&str, &str); 8] = [
            ("Hélène", "helene"),
            ("Pierre", "pierre"),
            ("Marie", "marie"),
            ("Jean", "jean"),
            ("Lucie", "lucie"),
            ("Paul", "paul"),
            ("Claire", "claire"),
            ("Louis", "louis"),
        ];
        const NOMS: [(&str, &str); 8] = [
            ("Kaloï", "kaloi"),
            ("Garnier", "garnier"),
            ("Dupont", "dupont"),
            ("Martin", "martin"),
            ("Lefèvre", "lefevre"),
            ("Bernard", "bernard"),
            ("Moreau", "moreau"),
            ("Petit", "petit"),
        ];
        const VILLES: [&str; 5] = ["Nouméa", "Dumbéa", "Lyon", "Bordeaux", "Rennes"];
        let mut s = String::new();
        for k in 0..pages * PARAGRAPHS_PER_PAGE {
            let (pr, pr_mail) = PRENOMS[k % PRENOMS.len()];
            let (no, no_mail) = NOMS[(k / PRENOMS.len()) % NOMS.len()];
            let ville = VILLES[k % VILLES.len()];
            s.push_str(&format!(
                "Le {jour} mars, {pr} {no} a rencontré l'équipe à {ville} pour le dossier {k}. \
Contact : {pr_mail}.{no_mail}@example.com. Le compte rendu précise les points abordés, les \
décisions prises et les suites à donner, dont la relecture du contrat, la mise à jour du \
planning et l'envoi du devis numéro {k} avant la fin du mois, comme convenu avec la direction.\n",
                jour = k % 28 + 1,
            ));
        }
        s
    }

    /// Une image de l'application entière, mise en page et découpée en triangles.
    fn frame(ctx: &egui::Context, app: &mut AnonApp, events: Vec<egui::Event>) -> Duration {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 800.0))),
            events,
            ..Default::default()
        };
        let start = Instant::now();
        let mut out = ctx.run_ui(input, |ui| app.show(ui));
        let shapes = std::mem::take(&mut out.shapes);
        let _ = ctx.tessellate(shapes, out.pixels_per_point);
        let elapsed = start.elapsed();
        // En debug, epaint refuse qu'on abandonne des textures non appliquées.
        out.textures_delta.clear();
        elapsed
    }

    fn key(key: Key) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }
    }

    #[test]
    fn long_document_frames_stay_under_16_ms() {
        let engine = Arc::new(anon_engine::Engine::standard());
        let ctx = egui::Context::default();
        let mut app = AnonApp::with_engine(
            &ctx,
            Box::new(NullPlatform::default()),
            Arc::clone(&engine),
            IaStatus::Absente,
        );
        let text = long_text(200);
        assert!(text.len() > 600_000, "{} octets", text.len());
        let st = &mut app.anonymize;
        assert!(st.add_pasted(&text).is_ok());
        let job = st.begin_analysis().unwrap();
        let t = Instant::now();
        let analysis = engine.analyze(
            &job.texts,
            &st.analyze_options(),
            &app.session,
            &anon_engine::NoProgress,
        );
        let analyze = t.elapsed();
        let mut analysis = analysis;
        // Des valeurs à décider : les villes, marquées ambiguës.
        for c in &mut analysis.candidates {
            if c.kind == EntityKind::Lieu {
                c.ambiguous = true;
            }
        }
        let t = Instant::now();
        let built = analysis.document(0, &app.session).map(|v| v.span_count());
        let view_build = t.elapsed();
        assert!(built.is_some_and(|n| n > 0));
        assert!(
            app.anonymize
                .analysis_done(job.texts, Vec::new(), analysis, &app.session)
        );
        app.workspace.enter(Step::Verify);
        // La vue mesurée est celle du document (le tableau est la vue par défaut).
        app.anonymize.review.mode = VerifyMode::Document;

        // Mise en route : polices, première vue du document (calculée une fois).
        let first = frame(&ctx, &mut app, Vec::new());
        for _ in 0..3 {
            frame(&ctx, &mut app, Vec::new());
        }
        let view = app.anonymize.document_view().unwrap();
        assert_eq!(view.blocks.len(), 200 * PARAGRAPHS_PER_PAGE);
        let spans = view.span_count();
        let values = app
            .anonymize
            .analysis
            .as_ref()
            .map_or(0, |a| a.candidates.len());

        // Trois passages du même parcours ; pour chaque image, la médiane des
        // trois mesures (l'ordinateur peut être occupé par autre chose).
        let runs: Vec<Vec<(&str, Duration)>> = (0..RUNS)
            .map(|run| scenario(&ctx, &mut app, run == 0))
            .collect();
        // Une fois le recalcul réparti terminé, la vue est exacte.
        assert!(!app.anonymize.review.refreshing());
        let exact = app
            .anonymize
            .analysis
            .as_ref()
            .and_then(|a| a.document(0, &app.session));
        assert_eq!(app.anonymize.document_view(), exact.as_ref());

        let frames = runs.first().map_or(0, Vec::len);
        assert!(runs.iter().all(|r| r.len() == frames));
        let medians: Vec<(&str, Duration)> = (0..frames)
            .map(|k| {
                let mut d: Vec<Duration> =
                    runs.iter().filter_map(|r| r.get(k).map(|x| x.1)).collect();
                d.sort();
                let what = runs.first().and_then(|r| r.get(k)).map_or("", |x| x.0);
                (what, d.get(d.len() / 2).copied().unwrap_or_default())
            })
            .collect();
        let all: Vec<Duration> = runs.iter().flatten().map(|x| x.1).collect();
        let (worst_what, worst) = medians
            .iter()
            .copied()
            .max_by_key(|(_, d)| *d)
            .unwrap_or(("", Duration::ZERO));
        let mean = all.iter().sum::<Duration>() / all.len().max(1) as u32;
        let slowest = all.iter().max().copied().unwrap_or_default();
        println!(
            "Document de 200 pages : {} octets, {} blocs, {spans} occurrences, {values} valeurs ; analyse {analyze:?}, vue du document {view_build:?}, première image {first:?} ; {frames} images × {RUNS} : moyenne {mean:?}, pire médiane {worst:?} ({worst_what}), pire mesure {slowest:?}",
            text.len(),
            200 * PARAGRAPHS_PER_PAGE,
        );
        // 16 ms ne s'exigent que d'un code optimisé (`cargo test --release`).
        if env!("ANON_OPT_LEVEL") != "0" {
            for (what, d) in &medians {
                assert!(
                    *d < FRAME_BUDGET,
                    "{what} : {d:?} (budget {FRAME_BUDGET:?})"
                );
            }
        }
    }

    /// Nombre de passages du parcours mesuré.
    const RUNS: usize = 3;

    /// Parcours mesuré : repos, défilement rapide, sauts, J, M, G et le
    /// recalcul qui suit. `first` : vérifie que M tranche bien une valeur.
    fn scenario(
        ctx: &egui::Context,
        app: &mut AnonApp,
        first: bool,
    ) -> Vec<(&'static str, Duration)> {
        let mut times = Vec::new();
        for _ in 0..5 {
            times.push(("au repos", frame(ctx, app, Vec::new())));
        }
        // Défilement rapide : de nouveaux paragraphes à chaque image.
        for _ in 0..40 {
            let wheel = egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(0.0, -2500.0),
                modifiers: Modifiers::NONE,
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Unknown,
            };
            let hover = egui::Event::PointerMoved(pos2(640.0, 400.0));
            times.push(("défilement", frame(ctx, app, vec![hover, wheel])));
        }
        // Saut à la dernière occurrence (fin du document), puis retour au début.
        app.anonymize.review.cursor = None;
        app.anonymize.move_cursor(false);
        for _ in 0..4 {
            times.push(("saut à la fin", frame(ctx, app, Vec::new())));
        }
        app.anonymize.review.cursor = None;
        app.anonymize.move_cursor(true);
        for _ in 0..4 {
            times.push(("saut au début", frame(ctx, app, Vec::new())));
        }
        // File : S, puis des décisions (M, V) et la vue recalculée.
        assert!(!app.anonymize.queue().is_empty(), "des valeurs à décider");
        times.push(("S", frame(ctx, app, vec![key(Key::S)])));
        let decided = app.anonymize.decided.len();
        times.push(("M", frame(ctx, app, vec![key(Key::M)])));
        if first {
            assert_eq!(app.anonymize.decided.len(), decided + 1, "M a tranché");
        }
        for _ in 0..3 {
            times.push(("après M", frame(ctx, app, Vec::new())));
        }
        times.push(("V", frame(ctx, app, vec![key(Key::V)])));
        for _ in 0..40 {
            times.push(("après V", frame(ctx, app, Vec::new())));
        }
        times
    }

    fn block(text: &str, role: BlockRole, location: &str) -> DocBlock {
        DocBlock {
            text: text.to_owned(),
            role,
            location: location.to_owned(),
            spans: Vec::new(),
        }
    }

    #[test]
    fn announcements_and_tooltips_say_everything() {
        let info = ValueInfo {
            value: "Jean Dupont".into(),
            kind: EntityKind::Personne,
            occurrences: 10,
            pending: false,
            replacement: Some("[PERSONNE_1]".into()),
        };
        let span = Span {
            start: 0,
            end: 11,
            candidate: 1,
            masked: true,
        };
        assert_eq!(
            announce(&span, &info),
            "Jean Dupont, personne, masqué, 10 fois"
        );
        assert_eq!(
            tooltip(&span, &info),
            "[PERSONNE_1] · Personne · 10 fois\nClic : laisser visible partout"
        );
        let kept = Span {
            masked: false,
            ..span
        };
        assert_eq!(
            announce(&kept, &info),
            "Jean Dupont, personne, laissé visible, 10 fois"
        );
        // Plan 7.2 : une valeur laissée visible dit comment la masquer.
        assert_eq!(
            tooltip(&kept, &info),
            "Laissée visible : cliquez pour la masquer
Personne · 10 fois"
        );
        let pending = ValueInfo {
            pending: true,
            occurrences: 1,
            ..info
        };
        assert_eq!(
            announce(&span, &pending),
            "Jean Dupont, personne, à décider, masqué pour l'instant, 1 fois"
        );
        assert_eq!(look(&span, Some(&pending)), Look::Pending);
        assert_eq!(kind_in_sentence(EntityKind::Iban), "IBAN");
        assert_eq!(kind_in_sentence(EntityKind::Nir), "n° de sécurité sociale");
        assert_eq!(kind_in_sentence(EntityKind::Prenom), "prénom");
    }

    #[test]
    fn block_labels_only_when_the_place_changes() {
        let a = block("x", BlockRole::Body, "page 1");
        let b = block("y", BlockRole::Body, "page 1");
        let c = block("z", BlockRole::Body, "page 2");
        let h = block("t", BlockRole::Header, "word/header1.xml");
        assert_eq!(block_label(&a, None).as_deref(), Some("Page 1"));
        assert_eq!(block_label(&b, Some(&a)), None);
        assert_eq!(block_label(&c, Some(&b)).as_deref(), Some("Page 2"));
        assert_eq!(block_label(&h, Some(&c)).as_deref(), Some("En-tête"));
        let body = block("u", BlockRole::Body, "word/document.xml");
        assert_eq!(block_label(&body, Some(&h)), None);
    }

    /// Paragraphe de l'instantané `dossier_1_verifier` : valeurs voisines
    /// séparées par « , », une valeur à décider, une valeur gardée visible.
    const PARA: &str = "Nautilus Pacifique SARL, RIDET 1 234 567.001, dont le siège est situé \
        14 rue des Frangipaniers, 98800 Nouméa (BP 1234, 98845 Nouméa Cedex), représentée par \
        Jean Dupont, gérant.";

    /// Bloc [`PARA`] et ses valeurs : (valeur, masquée, à décider).
    fn para() -> (DocBlock, HashMap<usize, ValueInfo>) {
        let found: [(&str, bool, bool); 7] = [
            ("Nautilus Pacifique SARL", true, false),
            ("1 234 567.001", true, false),
            ("14 rue des Frangipaniers", true, false),
            ("98800 Nouméa", true, false),
            ("BP 1234", false, false),
            ("Jean Dupont", true, false),
            ("gérant", true, true),
        ];
        let mut values = HashMap::new();
        let mut spans = Vec::new();
        for (id, (v, masked, pending)) in found.into_iter().enumerate() {
            let start = PARA.find(v).unwrap_or_else(|| panic!("valeur absente"));
            spans.push(Span {
                start,
                end: start + v.len(),
                candidate: id,
                masked,
            });
            values.insert(
                id,
                ValueInfo {
                    value: v.into(),
                    kind: EntityKind::Autre,
                    occurrences: 1,
                    pending,
                    replacement: None,
                },
            );
        }
        let mut b = block(PARA, BlockRole::Body, "word/document.xml");
        b.spans = spans;
        (b, values)
    }

    /// Met en page `job` avec les polices de l'application ; rend aussi la
    /// hauteur de la police du texte.
    fn layout(job: LayoutJob) -> (Arc<egui::Galley>, f32) {
        let ctx = egui::Context::default();
        crate::ui::theme::install(&ctx, crate::ui::theme::ThemeChoice::Light);
        let mut got = None;
        for _ in 0..2 {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                got =
                    Some(ui.fonts_mut(|f| (f.layout_job(job.clone()), f.row_height(&text_font()))));
            });
            // En debug, epaint refuse qu'on abandonne des textures non appliquées.
            out.textures_delta.clear();
        }
        got.unwrap_or_else(|| panic!("aucune mise en page"))
    }

    #[test]
    fn sections_carry_only_the_text_color() {
        let (b, values) = para();
        let job = job_for(&b, &values, 560.0);
        assert_eq!(job.text, PARA, "le texte est repris en entier");
        let p = palette();
        let color_at = |v: &str| {
            let at = PARA.find(v).unwrap_or_default();
            job.sections
                .iter()
                .find(|s| s.byte_range.start.0 <= at && at < s.byte_range.end.0)
                .map(|s| s.format.color)
        };
        assert_eq!(color_at("Nautilus"), Some(p.masked.ink));
        assert_eq!(color_at("gérant"), Some(p.pending.ink));
        assert_eq!(color_at("BP 1234"), Some(p.text), "valeur gardée");
        assert_eq!(color_at("représentée"), Some(p.text));
        // Fond et soulignement ne sont jamais confiés à epaint (débordement sur
        // la ligne suivante avec un interligne).
        for s in &job.sections {
            assert_eq!(s.format.background, Color32::TRANSPARENT);
            assert_eq!(s.format.underline, Stroke::NONE);
        }
    }

    #[test]
    fn highlights_stay_inside_their_line() {
        let (b, values) = para();
        let (galley, font_height) = layout(job_for(&b, &values, 560.0));
        assert!(galley.rows.len() >= 3, "le paragraphe passe à la ligne");
        assert!(
            LINE_HEIGHT > font_height + 2.0 * crate::ui::widgets::field::MARK_PAD_Y,
            "l'interligne laisse de la place"
        );
        let rects = highlight_rects(&b, &values, &galley, font_height);
        // Six valeurs surlignées (la valeur gardée ne l'est pas), dont au moins
        // une coupée en fin de ligne : plus de rectangles que de valeurs.
        assert!(rects.len() > 6, "{} rectangles", rects.len());
        assert_eq!(rects.iter().filter(|(_, l)| *l == Look::Pending).count(), 1);
        assert!(rects.iter().all(|(_, l)| *l != Look::Kept));
        // La valeur gardée (« BP 1234 ») a son pointillé, sur sa seule ligne.
        let kept = kept_rects(&b, &values, &galley, font_height);
        assert_eq!(kept.len(), 1, "{kept:?}");
        let at = PARA.find("BP 1234").unwrap_or_default();
        let (a, z) = (char_index(PARA, at), char_index(PARA, at + 7));
        let expected = mark_rects(&galley, a, z, font_height);
        assert_eq!(kept, expected);
        for (r, _) in &rects {
            let row = galley
                .rows
                .iter()
                .find(|row| row.min_y() <= r.center().y && r.center().y <= row.max_y())
                .unwrap_or_else(|| panic!("surlignage hors de toute ligne"));
            // Dans la ligne, jamais sur la suivante ni la précédente.
            assert!(r.min.y >= row.min_y() && r.max.y <= row.max_y());
            // Centré sur le texte : la hauteur du texte plus la marge.
            let glyph = row.glyphs.first().unwrap_or_else(|| panic!("ligne vide"));
            let text_top = row.pos.y + glyph.pos.y - glyph.font_ascent;
            let pad = crate::ui::widgets::field::MARK_PAD_Y;
            assert!((r.min.y - (text_top - pad)).abs() <= 1.0, "{r:?}");
            assert!(
                (r.height() - (font_height + 2.0 * pad)).abs() <= 1.0,
                "{r:?}"
            );
            assert!(r.width() > 0.0);
        }
        // La valeur gardée et la virgule entre deux valeurs voisines ne sont
        // couvertes par aucun fond.
        for gap in ["BP 1234", ", 98800"] {
            let at = PARA.find(gap).unwrap_or_default();
            let (a, z) = (char_index(PARA, at), char_index(PARA, at + 1));
            for d in mark_rects(&galley, a, z, font_height) {
                assert!(
                    rects.iter().all(|(r, _)| !r.intersects(d.shrink(0.5))),
                    "{gap}"
                );
            }
        }
    }

    #[test]
    fn estimates_grow_with_the_text() {
        let short = block("Bonjour.", BlockRole::Body, "ligne 1");
        let long = block(&"mot ".repeat(400), BlockRole::Body, "ligne 2");
        let (s, l) = (
            estimate(&short, false, 600.0),
            estimate(&long, false, 600.0),
        );
        assert_eq!(s, LINE_HEIGHT + BLOCK_GAP);
        assert!(l > 10.0 * LINE_HEIGHT, "{l}");
        assert!(estimate(&short, true, 600.0) > s);
        assert_eq!(char_index("éa", 2), 1);
        assert_eq!(byte_index("éa", 1), 2);
        assert_eq!(byte_index("éa", 9), 3);
    }
}
