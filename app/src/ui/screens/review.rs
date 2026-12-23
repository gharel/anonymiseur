//! Étape Vérifier, dans le document (maquette B), sous la barre des vues
//! (`verify::view_bar`) : à gauche les documents du dossier (décisions
//! restantes) ; au centre le texte surligné ; à droite la file « À décider »
//! et les valeurs masquées d'office. En dessous de 1280 px, la file devient un
//! panneau repliable au-dessus du texte ; en dessous de 900 px, tout tient
//! dans une colonne.
//!
//! Clavier (hors champ de saisie) : S et P parcourent la file, M masque, V
//! laisse visible ; Ctrl+F ouvre la recherche dans le document. Dans le texte :
//! flèches, Espace, Maj+flèches (sélection), Échap.

use super::columns::{GROUPS_SHOWN_DOCUMENT, column_groups_card};
use super::document::{self, DocInput, Look, ValueInfo};
use super::images::document_images;
use super::verify::{kind_menu, rejected_banner};
use super::{format_style, low_window, truncated_text};
use crate::ui::app::SEARCH_FIELD;
use crate::ui::state::anonymize::AnonymizeState;
use crate::ui::state::files::FileFormat;
use crate::ui::state::review::{VerifyMode, find_label, presence};
use crate::ui::state::toasts::count_label;
use crate::ui::theme::{CONTROL_SM, Weight, font, palette, radius};
use crate::ui::widgets::button::{icon_button, icon_button_tip, more_button};
use crate::ui::widgets::field::{Mark, marked_label};
use crate::ui::widgets::nav::{pill_menu, segmented, segmented_width};
use crate::ui::widgets::{Badge, Icon, PillButton, TextField, caption, muted, overline};
use anon_core::Session;
use anon_engine::SELECT_MIN_CONFIDENCE;
use egui::text::{LayoutJob, TextFormat};
use egui::{
    Align, Key, Layout, Modifiers, Rect, RichText, Sense, Stroke, StrokeKind, Ui, UiBuilder, pos2,
    vec2,
};
use std::collections::HashMap;
use std::path::Path;

/// Largeur de fenêtre à partir de laquelle la file est une troisième colonne.
pub const THREE_COLUMNS_MIN_W: f32 = 1280.0;
/// Largeur de fenêtre sous laquelle tout tient dans une colonne.
pub const TWO_COLUMNS_MIN_W: f32 = 900.0;
/// Colonne des documents.
const LEFT_W: f32 = 264.0;
const LEFT_W_NARROW: f32 = 224.0;
/// Colonne de la file « À décider ».
const RIGHT_W: f32 = 344.0;
const DOC_ROW_H: f32 = 40.0;
/// Valeurs suivantes de la file montrées sous la valeur courante.
const NEXT_SHOWN: usize = 3;
/// Ligne de légende (ou de sélection) sous le texte : repères et, dessous,
/// ce que font clic et sélection.
const LEGEND_H: f32 = 54.0;
const LEGEND_LOW_H: f32 = 30.0;
/// Hauteur maximale de la liste « Masquées » dans le panneau replié.
const MASKED_LIST_MAX_H: f32 = 220.0;
/// Hauteur minimale de la liste « Masquées » dépliée (colonne de droite).
const MASKED_LIST_MIN_H: f32 = 96.0;
/// Hauteur minimale de la file « À décider » quand la liste est dépliée : la
/// carte de la valeur courante, jusqu'à ses deux boutons.
const QUEUE_MIN_H: f32 = 340.0;
/// Largeur du champ de recherche dans le document.
const SEARCH_W: f32 = 260.0;
/// Largeur minimale du champ de recherche, et de la place gardée au nom du
/// document quand le sélecteur de l'aperçu prend la sienne.
const SEARCH_MIN_W: f32 = 150.0;
const TITLE_MIN_W: f32 = 240.0;
/// Pendant une recherche, le compteur et les deux flèches prennent place à
/// droite du champ, qui peut alors descendre jusqu'à cette largeur.
const SEARCH_FINDING_MIN_W: f32 = 120.0;
/// Côté des flèches « Résultat précédent », « Résultat suivant ».
const FIND_BUTTON: f32 = 28.0;
/// Noms accessibles (et infobulles) des flèches de la recherche.
pub const PREVIOUS_RESULT: &str = "Résultat précédent";
pub const NEXT_RESULT: &str = "Résultat suivant";
/// En deçà, le nom du document n'est pas écrit dans l'en-tête de la feuille :
/// il est déjà dans la colonne des documents (ou le choix du document). Au-delà,
/// un nom trop long est tronqué par « … » : à 1280 × 800, à côté du sélecteur
/// de l'aperçu et de la recherche, il reste environ 125 points.
const TITLE_SHOWN_MIN_W: f32 = 96.0;
/// Les deux états du sélecteur de l'aperçu (vérification et presse-papiers).
pub const MINE_LABEL: &str = "Mon document";
pub const PREVIEW_LABEL: &str = "Ce que l'IA verra";
/// Nom du sélecteur pour les lecteurs d'écran.
pub const PREVIEW_GROUP: &str = "Aperçu du document";
/// Infobulle du sélecteur : ce qu'il montre, et ce qu'il verrouille.
pub const PREVIEW_HINT: &str = "« Ce que l'IA verra » montre le texte tel qu'il partira, avec les balises à la place des valeurs masquées. Le texte est alors en lecture seule.";
/// Légende sous le texte : ce que fait un clic, ce que fait une sélection.
pub const LEGEND_HINT: &str = "Cliquez sur une valeur pour la laisser visible ou la masquer. Sélectionnez du texte pour en masquer un autre.";
/// Consigne de l'étape Vérifier, dans la barre des vues (la file est à
/// droite en trois colonnes, au-dessus du texte sinon).
pub const INSTRUCTION_RIGHT: &str =
    "Les valeurs grises seront masquées. Décidez des jaunes à droite.";
pub const INSTRUCTION_ABOVE: &str =
    "Les valeurs grises seront masquées. Décidez des jaunes ci-dessus.";
/// Interligne de l'extrait autour de la valeur à décider.
const EXCERPT_LINE_HEIGHT: f32 = 22.0;
/// Infobulle de « Masquer aussi dans les prochains dossiers » : la liste est
/// conservée par la bibliothèque de termes.
pub const NEXT_FOLDERS_HINT: &str = "Le masque partout, maintenant et dans les prochains dossiers";
/// La même, quand l'utilisateur a choisi « Ne pas conserver ».
pub const NEXT_FOLDERS_SESSION_HINT: &str = "Le masque partout, maintenant et dans les prochains dossiers, jusqu'à la fermeture de l'application";
/// Chevrons de la file en panneau (fenêtre de moins de 1280 px) : noms
/// accessibles, repris en infobulle.
pub const PREVIOUS_VALUE: &str = "Valeur précédente";
pub const NEXT_VALUE: &str = "Valeur suivante";
pub const UNFOLD: &str = "Déplier";
pub const FOLD: &str = "Replier";

/// Vrai si l'étape Vérifier montre la vue dans le document (pleine fenêtre).
pub fn active(st: &AnonymizeState) -> bool {
    st.analysis.is_some() && st.busy.is_none() && st.review.mode == VerifyMode::Document
}

/// Zone de la file « À décider » à la dernière image (colonne de droite ou
/// panneau au-dessus du texte) : les touches d'une lettre y agissent.
fn queue_area_id() -> egui::Id {
    egui::Id::unique("zone-file-a-decider")
}

/// Retient la zone de la file dessinée à cette image.
fn remember_queue_area(ctx: &egui::Context, rect: Rect) {
    ctx.data_mut(|d| d.insert_temp(queue_area_id(), rect));
}

/// Vrai si le focus clavier est sur un contrôle de la zone `area` (dernière
/// image connue), ou nulle part : la page elle-même.
pub fn focus_nowhere_or_in(ctx: &egui::Context, area: Option<Rect>) -> bool {
    let Some(id) = ctx.memory(|m| m.focused()) else {
        return true;
    };
    match (area, ctx.read_response(id)) {
        (Some(a), Some(r)) => a.expand(0.5).contains_rect(r.rect),
        _ => false,
    }
}

/// Raccourcis de la file : S, P, M, V (WCAG 2.1.4). Ils n'agissent que si le
/// focus est dans le document, dans la file « À décider » ou nulle part :
/// jamais pendant une saisie, sur un autre contrôle, dans un menu ou une
/// fenêtre ouverte, ni quand la préférence « Raccourcis d'une seule touche »
/// est décochée.
fn handle_keys(ui: &Ui, st: &mut AnonymizeState, session: &Session) {
    let ctx = ui.ctx();
    if !st.review.single_keys
        || ctx.text_edit_focused()
        || egui::Popup::is_any_open(ctx)
        || ctx.memory(|m| m.top_modal_layer().is_some())
    {
        return;
    }
    let doc = st.review_document_name().unwrap_or_default();
    let in_text = document::has_focus(ctx, &doc);
    let queue = ctx.data(|d| d.get_temp::<Rect>(queue_area_id()));
    if !in_text && !focus_nowhere_or_in(ctx, queue) {
        return;
    }
    let (next, previous, mask, keep) = ctx.input_mut(|i| {
        (
            i.consume_key(Modifiers::NONE, Key::S),
            i.consume_key(Modifiers::NONE, Key::P),
            i.consume_key(Modifiers::NONE, Key::M),
            i.consume_key(Modifiers::NONE, Key::V),
        )
    });
    let mut changed = false;
    if next {
        changed |= st.queue_step(true).is_some();
    }
    if previous {
        changed |= st.queue_step(false).is_some();
    }
    if mask {
        changed |= st.decide_current(true, in_text, session).is_some();
    }
    if keep {
        changed |= st.decide_current(false, in_text, session).is_some();
    }
    if changed {
        ctx.request_repaint();
    }
}

/// Étape Vérifier dans le document, sur tout l'espace disponible.
pub fn show(ui: &mut Ui, st: &mut AnonymizeState, session: &Session) {
    handle_keys(ui, st, session);
    st.sync_review(session);
    let full = ui.available_rect_before_wrap();
    let w = full.width();
    let column = |ui: &mut Ui, rect: Rect, add: &mut dyn FnMut(&mut Ui)| {
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(rect)
                .layout(Layout::top_down(Align::Min)),
            |ui| {
                ui.set_clip_rect(rect.intersect(ui.clip_rect()));
                add(ui);
            },
        );
    };
    if w >= THREE_COLUMNS_MIN_W {
        let left = Rect::from_min_size(full.min, vec2(LEFT_W, full.height()));
        let right = Rect::from_min_max(pos2(full.max.x - RIGHT_W, full.min.y), full.max);
        let center =
            Rect::from_min_max(pos2(left.max.x, full.min.y), pos2(right.min.x, full.max.y));
        side_panel(ui, left, false);
        side_panel(ui, right, true);
        column(ui, left, &mut |ui| left_column(ui, st));
        column(ui, center, &mut |ui| {
            center_column(ui, st, session, Layout3::Wide)
        });
        column(ui, right, &mut |ui| queue_column(ui, st, session));
    } else if w >= TWO_COLUMNS_MIN_W {
        let left = Rect::from_min_size(full.min, vec2(LEFT_W_NARROW, full.height()));
        let center = Rect::from_min_max(pos2(left.max.x, full.min.y), full.max);
        side_panel(ui, left, false);
        column(ui, left, &mut |ui| left_column(ui, st));
        column(ui, center, &mut |ui| {
            center_column(ui, st, session, Layout3::Panel)
        });
    } else {
        column(ui, full, &mut |ui| {
            center_column(ui, st, session, Layout3::Single)
        });
    }
    ui.advance_cursor_after_rect(full);
}

/// Disposition de la colonne centrale.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Layout3 {
    /// Trois colonnes : la file est à droite.
    Wide,
    /// Deux colonnes : la file est un panneau repliable au-dessus du texte.
    Panel,
    /// Une colonne : choix du document en haut, puis le panneau.
    Single,
}

/// Fond et bord d'une colonne latérale.
fn side_panel(ui: &Ui, rect: Rect, right: bool) {
    let p = palette();
    ui.painter().rect_filled(rect, 0.0, p.surface);
    let x = if right { rect.min.x } else { rect.max.x };
    ui.painter().line_segment(
        [pos2(x, rect.min.y), pos2(x, rect.max.y)],
        Stroke::new(1.0, p.border),
    );
}

/// Contenu avec une marge intérieure.
fn padded(ui: &mut Ui, x: f32, y: f32, add: impl FnOnce(&mut Ui)) {
    let rect = ui.available_rect_before_wrap().shrink2(vec2(x, y));
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::top_down(Align::Min)),
        add,
    );
}

// --- Colonne de gauche ------------------------------------------------------

fn left_column(ui: &mut Ui, st: &mut AnonymizeState) {
    let p = palette();
    padded(ui, p.space(3), p.space(4), |ui| {
        let list_h = ui.available_height().max(80.0);
        egui::ScrollArea::vertical()
            .id_salt("colonne-documents")
            .max_height(list_h)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.add_space(2.0);
                ui_overline(ui, "Documents");
                let mut chosen = None;
                for (i, name) in st.review_documents() {
                    let n = st.remaining_in(&name);
                    if doc_row(ui, &name, n, i == st.review.doc).clicked() {
                        chosen = Some(i);
                    }
                }
                if let Some(i) = chosen {
                    st.select_document(i);
                }
            });
    });
}

fn ui_overline(ui: &mut Ui, text: &str) {
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        overline(ui, text);
    });
    ui.add_space(4.0);
}

/// Ligne d'un document : icône du format, nom, décisions restantes.
fn doc_row(ui: &mut Ui, name: &str, remaining: usize, selected: bool) -> egui::Response {
    let p = palette();
    let w = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(w, DOC_ROW_H), Sense::click());
    let label = format!(
        "{name}, {}",
        match remaining {
            0 => "aucune décision restante".to_owned(),
            n => count_label(n, "décision restante", "décisions restantes"),
        }
    );
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, &label));
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let fill = if selected {
            p.brand.fill
        } else if response.hovered() {
            p.hover
        } else {
            p.surface
        };
        painter.rect_filled(rect, radius(p.radius_md), fill);
        let (icon, tint) = format_style(FileFormat::from_path(Path::new(name)));
        let ink = if selected { p.brand.ink } else { tint.ink };
        icon.paint(
            ui,
            Rect::from_center_size(pos2(rect.min.x + 20.0, rect.center().y), vec2(18.0, 18.0)),
            ink,
        );
        // Pastille : décisions restantes.
        let count = remaining.to_string();
        let (pill_fill, pill_ink, weight) = if remaining > 0 {
            (p.pending.fill, p.data.ink, Weight::Bold)
        } else {
            (egui::Color32::TRANSPARENT, p.text_secondary, Weight::Medium)
        };
        let g = painter.layout_no_wrap(count, font(weight, p.text_xs), pill_ink);
        let pill = Rect::from_min_max(
            pos2(
                rect.max.x - 10.0 - g.size().x - 16.0,
                rect.center().y - 10.0,
            ),
            pos2(rect.max.x - 10.0, rect.center().y + 10.0),
        );
        painter.rect_filled(pill, radius(p.radius_full), pill_fill);
        painter.galley(pill.center() - g.size() / 2.0, g, pill_ink);
        // Nom, tronqué.
        let name_max = (pill.min.x - 8.0 - (rect.min.x + 38.0)).max(20.0);
        let weight = if selected {
            Weight::Semibold
        } else {
            Weight::Regular
        };
        let mut job = LayoutJob::simple_singleline(
            name.to_owned(),
            font(weight, p.text_sm),
            if selected { p.brand.ink } else { p.text },
        );
        job.wrap = egui::text::TextWrapping::truncate_at_width(name_max);
        let ng = painter.layout_job(job);
        painter.galley(
            pos2(rect.min.x + 38.0, rect.center().y - ng.size().y / 2.0),
            ng,
            p.text,
        );
        if response.has_focus() {
            painter.rect_stroke(
                rect.shrink(1.0),
                radius(p.radius_md),
                Stroke::new(2.0, p.border_focus),
                StrokeKind::Inside,
            );
        }
    }
    response
        .on_hover_text(name)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

// --- Colonne centrale ---------------------------------------------------------

/// Ce que le texte doit savoir de chaque valeur du document affiché.
fn value_infos(st: &AnonymizeState) -> HashMap<usize, ValueInfo> {
    let order: Vec<usize> = st.queue().into_iter().chain(st.sure_values()).collect();
    order
        .into_iter()
        .filter_map(|id| {
            let c = st.candidate(id)?;
            let replacement = st.replacement_for(id);
            Some((
                id,
                ValueInfo {
                    value: c.value.clone(),
                    kind: c.kind,
                    occurrences: c.occurrences,
                    pending: st.is_undecided(id),
                    replacement,
                },
            ))
        })
        .collect()
}

/// Hauteur de la légende : une seule ligne sous une image, resserrée quand la
/// fenêtre est basse.
fn legend_height(ui: &Ui, st: &AnonymizeState) -> f32 {
    if low_window(ui.ctx()) && !text_view_shown(st) {
        LEGEND_LOW_H
    } else if low_window(ui.ctx()) {
        // Les marges y sont resserrées : la seconde ligne reste entière.
        LEGEND_H + palette().space(2)
    } else {
        LEGEND_H
    }
}

fn center_column(ui: &mut Ui, st: &mut AnonymizeState, session: &Session, layout: Layout3) {
    let p = palette();
    let (px, py) = match layout {
        _ if low_window(ui.ctx()) => (p.space(4), p.space(2)),
        Layout3::Wide => (p.space(6), p.space(4)),
        _ => (p.space(4), p.space(3)),
    };
    padded(ui, px, py, |ui| {
        ui.spacing_mut().item_spacing.y = p.space(3);
        // La consigne est dans la barre des vues, au-dessus.
        if layout == Layout3::Single {
            document_picker(ui, st);
        }
        if rejected_banner(ui, &st.rejected) {
            st.dismiss_rejected();
        }
        // Valeurs à décider par colonne de tableur : en tête, au-dessus du
        // document et de la file.
        column_groups_card(ui, st, session, GROUPS_SHOWN_DOCUMENT);
        if layout != Layout3::Wide {
            queue_panel(ui, st, session);
        }
        let paper_h = (ui.available_height() - legend_height(ui, st)).max(160.0);
        let paper = Rect::from_min_size(
            ui.available_rect_before_wrap().min,
            vec2(ui.available_width(), paper_h),
        );
        paper_frame(ui, paper);
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(paper.shrink(1.0))
                .layout(Layout::top_down(Align::Min)),
            |ui| {
                ui.set_clip_rect(paper.shrink(1.0).intersect(ui.clip_rect()));
                // Image dans une fenêtre basse : l'en-tête ne répéterait que le
                // nom déjà choisi dans la liste des documents.
                if text_view_shown(st) || !low_window(ui.ctx()) {
                    paper_header(ui, st);
                }
                paper_body(ui, st, session);
            },
        );
        ui.advance_cursor_after_rect(paper);
        legend_or_selection(ui, st, session);
    });
}

/// Choix du document (une colonne).
fn document_picker(ui: &mut Ui, st: &mut AnonymizeState) {
    let p = palette();
    let docs = st.review_documents();
    let labels: Vec<(usize, String)> = docs
        .iter()
        .map(|(i, name)| (*i, format!("{name} · {}", st.remaining_in(name))))
        .collect();
    let options: Vec<(usize, &str)> = labels.iter().map(|(i, l)| (*i, l.as_str())).collect();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = p.space(3);
        if let Some(i) = pill_menu(ui, "Document", st.review.doc, &options) {
            st.select_document(i);
        }
    });
}

/// Feuille blanche du texte : fond, bord, ombre.
fn paper_frame(ui: &Ui, rect: Rect) {
    let p = palette();
    let r = radius(p.radius_lg);
    ui.painter().add(p.shadow_sm.as_shape(rect, r));
    ui.painter().rect(
        rect,
        r,
        document::paper_fill(),
        Stroke::new(1.0, p.border),
        StrokeKind::Inside,
    );
}

/// En-tête de la feuille : nom du document, recherche dans le document.
fn paper_header(ui: &mut Ui, st: &mut AnonymizeState) {
    let p = palette();
    let name = st.review_document_name().unwrap_or_default();
    let top = ui.available_rect_before_wrap();
    let row = Rect::from_min_size(top.min, vec2(top.width(), 56.0));
    let inner = row.shrink2(vec2(document::PAPER_PAD_X - 8.0, 8.0));
    // Texte du document seulement : une image montre déjà ses zones masquées.
    let text_shown = text_view_shown(st);
    let toggle_w = if text_shown {
        preview_switch_width(ui)
    } else {
        0.0
    };
    // Un texte est cherché : le compteur (« 3 sur 12 ») et les deux flèches
    // suivent le champ. Les résultats ne sont recomptés que si le texte
    // cherché ou celui du document change.
    let counter = if text_shown {
        st.find_status().map(|s| (find_label(s), s.total > 0))
    } else {
        None
    };
    let counter_w = counter.as_ref().map_or(0.0, |(text, _)| {
        ui.painter()
            .layout_no_wrap(text.clone(), counter_font(), p.text_secondary)
            .size()
            .x
            .ceil()
    });
    let finder_w = if counter.is_some() {
        p.space(2) + counter_w + p.space(2) + 2.0 * FIND_BUTTON + p.space(1)
    } else {
        0.0
    };
    // La recherche reste dans les deux vues : texte d'origine, ou texte tel
    // qu'il partira (balises comprises) pendant l'aperçu. Pendant une
    // recherche, le champ garde sa largeur s'il le peut ; le nom du document
    // cède la place.
    let search_w = if text_shown {
        let normal = SEARCH_W.min((inner.width() - toggle_w - TITLE_MIN_W).max(SEARCH_MIN_W));
        if counter.is_some() {
            normal.min((inner.width() - toggle_w - p.space(3) - finder_w).max(SEARCH_FINDING_MIN_W))
        } else {
            normal
        }
    } else {
        0.0
    };
    // Interrupteur et recherche à droite, nom du document à gauche.
    let right_w = search_w
        + finder_w
        + toggle_w
        + if search_w > 0.0 && toggle_w > 0.0 {
            p.space(3)
        } else {
            0.0
        };
    let controls = Rect::from_min_max(pos2(inner.max.x - right_w, inner.min.y), inner.max);
    let title = Rect::from_min_max(inner.min, pos2(controls.min.x - p.space(4), inner.max.y));
    // Trop peu de place : le nom du document est déjà dans la colonne de gauche.
    let title_shown = !text_shown || title.width() >= TITLE_SHOWN_MIN_W;
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(title)
            .layout(Layout::left_to_right(Align::Center)),
        |ui| {
            if !title_shown {
                return;
            }
            ui.spacing_mut().item_spacing.x = p.space(2);
            let (icon, _) = format_style(FileFormat::from_path(Path::new(&name)));
            icon.show(ui, p.text_secondary, 18.0);
            let w = ui.available_width().max(40.0);
            truncated_text(
                ui,
                w,
                CONTROL_SM,
                RichText::new(&name)
                    .font(font(Weight::Semibold, p.text_sm))
                    .color(p.heading),
            );
        },
    );
    // Rien à chercher ni à prévisualiser dans une image seule.
    if text_shown {
        // Chaque contrôle dans sa propre place : la recherche (et son
        // compteur) à l'extrême droite, l'interrupteur à sa gauche.
        let search = Rect::from_min_max(
            pos2(inner.max.x - search_w - finder_w, inner.min.y),
            inner.max,
        );
        let switch_right = if search_w > 0.0 {
            search.min.x - p.space(3)
        } else {
            inner.max.x
        };
        let switch = Rect::from_min_max(
            pos2(switch_right - toggle_w, inner.min.y),
            pos2(switch_right, inner.max.y),
        );
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(search)
                .layout(Layout::left_to_right(Align::Center)),
            |ui| {
                search_field(ui, st, search_w);
                if let Some((text, any)) = &counter {
                    find_counter(ui, st, text, counter_w, *any);
                }
            },
        );
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(switch)
                .layout(Layout::left_to_right(Align::Center)),
            |ui| preview_switch(ui, st),
        );
    }
    ui.advance_cursor_after_rect(row);
    ui.painter().line_segment(
        [
            pos2(row.min.x + 16.0, row.max.y),
            pos2(row.max.x - 16.0, row.max.y),
        ],
        Stroke::new(1.0, p.border),
    );
}

/// Largeur du sélecteur « Mon document | Ce que l'IA verra ».
pub fn preview_switch_width(ui: &Ui) -> f32 {
    segmented_width(ui, &[MINE_LABEL, PREVIEW_LABEL])
}

/// Sélecteur « Mon document | Ce que l'IA verra » : le texte d'origine, ou le
/// texte tel qu'il partira, balises comprises (lecture seule). L'aperçu se met
/// à jour après chaque décision ; le choix est retenu dans les préférences.
fn preview_switch(ui: &mut Ui, st: &mut AnonymizeState) {
    let mut on = st.review.preview;
    let r = segmented(
        ui,
        PREVIEW_GROUP,
        &mut on,
        &[(false, MINE_LABEL), (true, PREVIEW_LABEL)],
    )
    .on_hover_text(PREVIEW_HINT);
    if r.changed() {
        st.set_preview(on);
        st.review.preview_chosen = Some(on);
        ui.ctx().request_repaint();
    }
}

/// Vrai si la feuille montre le texte du document (pas ses images).
fn text_view_shown(st: &AnonymizeState) -> bool {
    if !has_text(st) {
        return false;
    }
    let name = st.review_document_name().unwrap_or_default();
    let has_images = st.images().iter().any(|i| i.file == name);
    let images_first = st
        .review
        .show_images
        .unwrap_or_else(|| st.document_view().is_none_or(|v| v.span_count() == 0));
    !(has_images && images_first)
}

/// Recherche dans le document : la première occurrence est sélectionnée (à
/// masquer partout), Entrée passe à la suivante, Maj+Entrée à la précédente,
/// en boucle. Pendant l'aperçu, la recherche porte sur le texte tel qu'il
/// partira et le résultat est surligné sans être sélectionné (lecture seule).
fn search_field(ui: &mut Ui, st: &mut AnonymizeState, w: f32) {
    let r = TextField::new("Rechercher dans le document", &mut st.review.search)
        .placeholder("Rechercher")
        .id_salt(SEARCH_FIELD)
        .hide_label()
        .width(w)
        .show_control(ui)
        .on_hover_text(format!(
            "{} ; Entrée : suivant ; Maj+Entrée : précédent",
            crate::ui::shortcuts::with_shortcut(
                "Rechercher dans le document",
                crate::ui::shortcuts::FIND
            )
        ));
    let needle = st.review.search.clone();
    if r.changed() {
        if st.find_next(&needle, None).is_none() {
            st.clear_find();
        }
    } else if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
        // Le champ d'une ligne rend le focus sur Entrée : on le lui redonne.
        let forward = !ui.input(|i| i.modifiers.shift);
        if st.find_step(forward).is_some() {
            r.request_focus();
        }
    }
}

/// Police du compteur de la recherche.
fn counter_font() -> egui::FontId {
    font(Weight::Medium, palette().text_xs)
}

/// Compteur de la recherche (« 3 sur 12 », « Aucun résultat ») et flèches
/// « Résultat précédent », « Résultat suivant » ; `any` : au moins un
/// résultat (sinon les flèches sont grisées).
fn find_counter(ui: &mut Ui, st: &mut AnonymizeState, text: &str, w: f32, any: bool) {
    let p = palette();
    ui.add_space(p.space(2) - ui.spacing().item_spacing.x);
    ui.allocate_ui_with_layout(
        vec2(w, FIND_BUTTON),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.add(
                egui::Label::new(
                    RichText::new(text)
                        .font(counter_font())
                        .color(p.text_secondary),
                )
                .selectable(false),
            );
        },
    );
    ui.add_space(p.space(2) - ui.spacing().item_spacing.x);
    let spacing = ui.spacing().item_spacing.x;
    ui.spacing_mut().item_spacing.x = p.space(1);
    let previous = icon_button_tip(
        ui,
        Icon::ChevronUp,
        PREVIOUS_RESULT,
        &format!("{PREVIOUS_RESULT} (Maj+Entrée)"),
        p.text_secondary,
        FIND_BUTTON,
        any,
    );
    let next = icon_button_tip(
        ui,
        Icon::ChevronDown,
        NEXT_RESULT,
        &format!("{NEXT_RESULT} (Entrée)"),
        p.text_secondary,
        FIND_BUTTON,
        any,
    );
    ui.spacing_mut().item_spacing.x = spacing;
    if previous.clicked() {
        st.find_step(false);
    }
    if next.clicked() {
        st.find_step(true);
    }
}

/// Corps de la feuille : texte surligné, ou images du document.
fn paper_body(ui: &mut Ui, st: &mut AnonymizeState, session: &Session) {
    let p = palette();
    let name = st.review_document_name().unwrap_or_default();
    let has_images = st.images().iter().any(|i| i.file == name);
    let has_text = has_text(st);
    let images_first = st
        .review
        .show_images
        .unwrap_or_else(|| st.document_view().is_none_or(|v| v.span_count() == 0));
    if has_images && has_text {
        ui.add_space(p.space(2));
        ui.horizontal(|ui| {
            ui.add_space(document::PAPER_PAD_X - 4.0);
            let mut images = images_first;
            segmented(
                ui,
                "Contenu",
                &mut images,
                &[(false, "Texte"), (true, "Images")],
            );
            if images != images_first {
                st.review.show_images = Some(images);
            }
        });
    }
    if has_images && (!has_text || images_first) {
        let rect = ui
            .available_rect_before_wrap()
            .shrink2(vec2(p.space(5), p.space(3)));
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(rect)
                .layout(Layout::top_down(Align::Min)),
            |ui| {
                egui::ScrollArea::vertical()
                    .id_salt(("images-document", &name))
                    .auto_shrink([false, false])
                    .show(ui, |ui| document_images(ui, st, &name));
            },
        );
        return;
    }
    if !has_text {
        ui.add_space(p.space(6));
        ui.vertical_centered(|ui| muted(ui, "Aucun texte lu dans ce document."));
        return;
    }
    let values = value_infos(st);
    // Une décision a pu changer le texte tel qu'il partira.
    st.refresh_found();
    let events = {
        let Some(view) = st.document_view() else {
            return;
        };
        let input = DocInput {
            view,
            values: &values,
            cursor: st.review.cursor,
            selection: st.review.selection,
            found: st.review.found,
            reveal: st.review.reveal,
            preview: st.review.preview,
        };
        document::show(ui, &input)
    };
    let mut changed = false;
    if let Some(o) = events.cursor {
        st.set_cursor(o);
        changed = true;
    }
    if let Some(id) = events.toggled
        && st.toggle_everywhere(id, session)
    {
        st.review.notice = st.toggle_notice(id);
        changed = true;
    }
    if let Some(forward) = events.step {
        st.move_cursor(forward);
        changed = true;
    }
    if events.toggle_cursor
        && let Some(id) = st.cursor_candidate()
        && st.toggle_everywhere(id, session)
    {
        st.review.notice = st.toggle_notice(id);
        changed = true;
    }
    if let Some(forward) = events.extend {
        st.extend_selection(forward);
        changed = true;
    }
    if let Some(sel) = events.selection {
        st.select_text(sel);
        changed = true;
    }
    if events.revealed && events.cursor.is_none() {
        st.review.reveal = None;
    }
    st.review.visible_hint = events.first_visible;
    if st.review.refreshing() {
        // Recalcul exact des blocs touchés par une décision, réparti sur les
        // images suivantes.
        ui.ctx().request_repaint();
    }
    if changed {
        ui.ctx().request_repaint();
    }
}

/// Vrai si le document affiché a du texte (pas une image seule).
fn has_text(st: &AnonymizeState) -> bool {
    st.document_view().is_some_and(|v| !v.blocks.is_empty())
}

/// Sous la feuille : légende, ou actions sur le texte sélectionné.
fn legend_or_selection(ui: &mut Ui, st: &mut AnonymizeState, session: &Session) {
    let p = palette();
    let rect = Rect::from_min_size(
        ui.available_rect_before_wrap().min,
        vec2(ui.available_width(), legend_height(ui, st)),
    );
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::left_to_right(Align::Center)),
        |ui| {
            ui.spacing_mut().item_spacing.x = p.space(4);
            match st.selected_text() {
                _ if st.review.preview && text_view_shown(st) => {
                    document::legend_swatch(ui, Look::Masked, "Masqué");
                    caption(
                        ui,
                        "Aperçu en lecture seule : décidez dans la file « À décider ».",
                    );
                }
                Some(text) => selection_bar(ui, st, session, &text),
                None if text_view_shown(st) => {
                    // Les repères sur une ligne, ce que font clic et sélection
                    // sur la suivante.
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = p.space(1);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = p.space(4);
                            document::legend_swatch(ui, Look::Masked, "Masqué");
                            document::legend_swatch(ui, Look::Pending, "À décider");
                            document::legend_swatch(ui, Look::Kept, "Laissé visible");
                        });
                        let w = ui.available_width();
                        truncated_text(
                            ui,
                            w,
                            16.0,
                            RichText::new(LEGEND_HINT)
                                .font(font(Weight::Regular, p.text_xs))
                                .color(p.text_secondary),
                        );
                    });
                }
                // Images : la consigne du tracé est au-dessus de l'image ; ici,
                // le repère de la valeur à décider, surlignée sur l'image.
                None => {
                    document::legend_swatch(ui, Look::Pending, "À décider");
                }
            }
        },
    );
    ui.advance_cursor_after_rect(rect);
}

/// Texte sélectionné : son type, « Masquer partout », et dans le menu « … » :
/// « Masquer aussi dans les prochains dossiers ».
fn selection_bar(ui: &mut Ui, st: &mut AnonymizeState, session: &Session, text: &str) {
    let p = palette();
    ui.spacing_mut().item_spacing.x = p.space(2);
    let shown = format!("« {text} »");
    let w = (ui.available_width() - 520.0).clamp(80.0, 260.0);
    truncated_text(
        ui,
        w,
        CONTROL_SM,
        RichText::new(shown)
            .font(font(Weight::Semibold, p.text_sm))
            .color(p.heading),
    );
    let kind = st.review.selection_kind;
    let type_label = format!("Type : {}", kind.label());
    let r = ui
        .add(
            PillButton::ghost(&type_label)
                .icon(Icon::ChevronDown)
                .small(),
        )
        .on_hover_text("Type de la valeur masquée");
    if let Some(k) = kind_menu(&r, kind) {
        st.review.selection_kind = k;
    }
    if ui
        .add(
            PillButton::primary("Masquer partout")
                .icon(Icon::EyeOff)
                .small(),
        )
        .on_hover_text("Masque ce texte dans tous les documents du dossier")
        .clicked()
    {
        st.mask_selection(false, session);
        ui.ctx().request_repaint();
    }
    let more = more_button(ui, "Plus d'actions", p.text_secondary);
    if more_actions_menu(&more, st.terms_session_only) {
        st.mask_selection(true, session);
        ui.ctx().request_repaint();
    }
    if icon_button(ui, Icon::X, "Annuler la sélection", p.text_secondary).clicked() {
        st.select_text(None);
    }
}

/// Menu « … » de la sélection : vrai si « Masquer aussi dans les prochains
/// dossiers » est choisi (le texte est masqué partout et cherché dans les
/// prochains dossiers).
fn more_actions_menu(response: &egui::Response, session_only: bool) -> bool {
    let mut chosen = false;
    egui::Popup::menu(response).show(|ui| {
        ui.set_min_width(280.0);
        chosen = ui
            .selectable_label(false, "Masquer aussi dans les prochains dossiers")
            .on_hover_text(if session_only {
                NEXT_FOLDERS_SESSION_HINT
            } else {
                NEXT_FOLDERS_HINT
            })
            .clicked();
    });
    chosen
}

// --- File « À décider » ---------------------------------------------------------

/// Listes repliables sous la file : valeurs masquées d'office, valeurs
/// laissées visibles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ValueList {
    Masked,
    Kept,
}

impl ValueList {
    /// Valeurs de la liste, dans l'ordre de lecture du document.
    fn ids(self, st: &AnonymizeState) -> Vec<usize> {
        match self {
            // Valeurs sûres masquées : les autres sont dans la file, ou
            // laissées visibles.
            ValueList::Masked => st
                .sure_values()
                .into_iter()
                .filter(|id| st.candidate(*id).is_some_and(|c| c.selected))
                .collect(),
            ValueList::Kept => st.kept_values(),
        }
    }

    fn open(self, st: &AnonymizeState) -> bool {
        match self {
            ValueList::Masked => st.review.masked_open,
            ValueList::Kept => st.review.kept_open,
        }
    }

    fn set_open(self, st: &mut AnonymizeState, open: bool) {
        match self {
            ValueList::Masked => st.review.masked_open = open,
            ValueList::Kept => st.review.kept_open = open,
        }
    }
}

/// Colonne de droite (trois colonnes).
///
/// Repliées, « Masquées » et « Laissées visibles » restent en bas de la
/// colonne. Dépliées, elles suivent la carte de décision et chaque liste défile
/// dans sa propre zone : la carte garde toujours la place de ses deux boutons,
/// les listes se partagent le reste.
fn queue_column(ui: &mut Ui, st: &mut AnonymizeState, session: &Session) {
    let p = palette();
    remember_queue_area(ui.ctx(), ui.max_rect());
    padded(ui, p.space(4), p.space(4), |ui| {
        let total_h = ui.available_height();
        let toggle_h = CONTROL_SM + p.space(4);
        let lists: Vec<ValueList> = [ValueList::Masked, ValueList::Kept]
            .into_iter()
            .filter(|l| !l.ids(st).is_empty())
            .collect();
        let toggles_h = toggle_h * lists.len() as f32;
        let open = lists.iter().filter(|l| l.open(st)).count();
        if open > 0 {
            // La file ne cède aux listes que la hauteur au-delà de la carte :
            // elle garde au moins la place des listes vides et de deux lignes.
            let reserve = toggles_h + MASKED_LIST_MIN_H * open as f32;
            egui::ScrollArea::vertical()
                .id_salt("file-a-decider")
                .max_height((total_h - reserve).max(QUEUE_MIN_H))
                .auto_shrink([false, true])
                .show(ui, |ui| queue_content(ui, st, session));
            let list_h = ((ui.available_height() - toggles_h) / open as f32).max(MASKED_LIST_MIN_H);
            for l in lists {
                let h = if l.open(st) { list_h } else { 0.0 };
                list_section(ui, st, session, l, Some(h));
            }
        } else {
            egui::ScrollArea::vertical()
                .id_salt("file-a-decider")
                .max_height((total_h - toggles_h).max(80.0))
                .auto_shrink([false, false])
                .show(ui, |ui| queue_content(ui, st, session));
            for l in lists {
                list_section(ui, st, session, l, Some(0.0));
            }
        }
    });
}

/// En-tête, carte de la valeur courante et valeurs suivantes de la file.
fn queue_content(ui: &mut Ui, st: &mut AnonymizeState, session: &Session) {
    let p = palette();
    ui.spacing_mut().item_spacing.y = p.space(3);
    queue_header(ui, st);
    match st.review.current {
        Some(id) => {
            value_card(ui, st, session, id, true);
            next_values(ui, st, id);
        }
        None => done_card(ui, st),
    }
}

/// « À DÉCIDER » et son compteur unique (le détail, en infobulle). Pas de
/// pastilles d'avancement : la colonne est trop étroite pour le compteur et
/// elles.
fn queue_header(ui: &mut Ui, st: &AnonymizeState) {
    let p = palette();
    let (done, total) = st.queue_progress();
    ui.horizontal(|ui| {
        overline(ui, "À décider");
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = p.space(2);
            ui.label(
                RichText::new(st.queue_counter())
                    .font(font(Weight::Bold, p.text_sm))
                    .color(p.heading),
            )
            .on_hover_text(format!(
                "{} sur {total} dans ce document",
                count_label(done, "valeur décidée", "valeurs décidées")
            ));
        });
    });
}

/// Pourquoi la valeur demande une décision.
fn reason(st: &AnonymizeState, id: usize) -> &'static str {
    let Some(c) = st.candidate(id) else {
        return "";
    };
    let uncertain = c.confidence < SELECT_MIN_CONFIDENCE;
    match (c.ambiguous, uncertain) {
        (true, true) => {
            "Mot courant ou valeur courte, détecté avec peu de certitude : vérifiez qu'il désigne bien une personne, un lieu ou une donnée à masquer."
        }
        (true, false) => {
            "Mot courant ou valeur courte : il peut désigner autre chose qu'une donnée à masquer."
        }
        _ => "Détection incertaine : vérifiez-la dans le texte.",
    }
}

/// Valeur courante : type, valeur, occurrences, extrait, raison, actions.
fn value_card(ui: &mut Ui, st: &mut AnonymizeState, session: &Session, id: usize, full: bool) {
    let p = palette();
    let Some(c) = st.candidate(id).cloned() else {
        return;
    };
    egui::Frame::new()
        .fill(p.surface)
        .stroke(Stroke::new(1.5, p.pending.edge))
        .corner_radius(radius(p.radius_xl))
        .shadow(p.shadow_sm)
        .inner_margin(egui::Margin::same(16))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = p.space(2);
            ui.add(Badge::warning(c.kind.label()).small());
            ui.add(
                egui::Label::new(
                    RichText::new(format!("« {} »", c.value))
                        .font(font(Weight::Extrabold, p.text_xl))
                        .color(p.heading),
                )
                .wrap(),
            );
            let state = match (st.decided.contains(&id), c.selected) {
                (true, true) => "décidé : masquée",
                (true, false) => "décidé : laissée visible",
                (false, true) => "masquée pour l'instant",
                (false, false) => "visible pour l'instant",
            };
            caption(ui, &format!("{} · {state}", presence(&c)));
            if full {
                excerpt_box(ui, st, id);
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = p.space(2);
                    Icon::Info.show(ui, p.accent, 16.0);
                    ui.add(
                        egui::Label::new(
                            RichText::new(reason(st, id))
                                .font(font(Weight::Regular, p.text_xs))
                                .color(p.text_secondary),
                        )
                        .wrap(),
                    );
                });
                ui.add_space(p.space(1));
                ui.spacing_mut().item_spacing.y = p.space(2);
                decision_buttons(ui, st, session);
            }
        });
}

/// Extrait du document autour de la valeur.
fn excerpt_box(ui: &mut Ui, st: &AnonymizeState, id: usize) {
    let p = palette();
    let Some((before, value, after)) = st.excerpt(id) else {
        return;
    };
    let base = TextFormat {
        font_id: font(Weight::Regular, p.text_sm),
        color: p.text_secondary,
        line_height: Some(EXCERPT_LINE_HEIGHT),
        ..Default::default()
    };
    // Valeur en cours de décision : fond et soulignement peints dans la
    // hauteur du texte, pas sur la ligne suivante (interligne).
    let text = format!("{before}{value}{after}");
    let marks = [(before.len()..before.len() + value.len(), Mark::Current)];
    egui::Frame::new()
        .fill(p.sunken)
        .corner_radius(radius(p.radius_md))
        .inner_margin(egui::Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            marked_label(ui, &text, &marks, &base);
        });
}

/// M, V, S, P, en colonne sous la valeur courante.
fn decision_buttons(ui: &mut Ui, st: &mut AnonymizeState, session: &Session) {
    let p = palette();
    let out = ui
        .vertical(|ui| {
            ui.spacing_mut().item_spacing.y = p.space(2);
            [
                ui.add(
                    PillButton::primary("Masquer")
                        .icon(Icon::EyeOff)
                        .small()
                        .full_width(true),
                )
                .on_hover_text("Masquer cette valeur partout (M)")
                .clicked(),
                ui.add(
                    PillButton::secondary("Laisser visible")
                        .icon(Icon::Eye)
                        .small()
                        .full_width(true),
                )
                .on_hover_text("Laisser cette valeur visible partout (V)")
                .clicked(),
                ui.add(
                    PillButton::ghost("Suivante")
                        .icon(Icon::ChevronRight)
                        .small(),
                )
                .on_hover_text("Valeur à décider suivante (S)")
                .clicked(),
                ui.add(
                    PillButton::ghost("Précédente")
                        .icon(Icon::ChevronUp)
                        .small(),
                )
                .on_hover_text("Valeur à décider précédente (P)")
                .clicked(),
            ]
        })
        .inner;
    if out[0] {
        st.decide_current(true, false, session);
    }
    if out[1] {
        st.decide_current(false, false, session);
    }
    if out[2] {
        st.queue_step(true);
    }
    if out[3] {
        st.queue_step(false);
    }
    if out.iter().any(|x| *x) {
        ui.ctx().request_repaint();
    }
}

/// Valeurs suivantes de la file, à décider.
fn next_values(ui: &mut Ui, st: &mut AnonymizeState, current: usize) {
    let p = palette();
    let q = st.queue();
    let start = q.iter().position(|x| *x == current).map_or(0, |i| i + 1);
    let len = q.len();
    let next: Vec<usize> = (0..len)
        .filter_map(|k| q.get((start + k) % len.max(1)).copied())
        .filter(|id| *id != current && st.is_undecided(*id))
        .take(NEXT_SHOWN)
        .collect();
    if next.is_empty() {
        return;
    }
    let mut chosen = None;
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for id in next {
            let Some(c) = st.candidate(id) else {
                continue;
            };
            let w = ui.available_width();
            let (rect, r) = ui.allocate_exact_size(vec2(w, 32.0), Sense::click());
            let label = format!("{}, {}, à décider", c.value, c.kind.label());
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
            let painter = ui.painter();
            if r.hovered() {
                painter.rect_filled(rect, radius(p.radius_sm), p.hover);
            }
            painter.line_segment(
                [pos2(rect.min.x, rect.max.y), pos2(rect.max.x, rect.max.y)],
                Stroke::new(1.0, p.border),
            );
            let mut job = LayoutJob::simple_singleline(
                c.value.clone(),
                font(Weight::Medium, p.text_sm),
                p.pending.ink,
            );
            job.wrap = egui::text::TextWrapping::truncate_at_width(w * 0.6);
            if let Some(s) = job.sections.first_mut() {
                s.format.background = p.pending.fill;
            }
            let g = painter.layout_job(job);
            painter.galley(
                pos2(rect.min.x + 4.0, rect.center().y - g.size().y / 2.0),
                g,
                p.text,
            );
            painter.text(
                pos2(rect.max.x - 4.0, rect.center().y),
                egui::Align2::RIGHT_CENTER,
                c.kind.label(),
                font(Weight::Regular, p.text_xs),
                p.text_secondary,
            );
            if r.has_focus() {
                painter.rect_stroke(
                    rect,
                    radius(p.radius_sm),
                    Stroke::new(2.0, p.border_focus),
                    StrokeKind::Inside,
                );
            }
            if r.clicked() {
                chosen = Some(id);
            }
        }
    });
    if let Some(id) = chosen {
        st.set_current(id);
    }
}

/// Plus rien à décider dans ce document.
fn done_card(ui: &mut Ui, st: &mut AnonymizeState) {
    let p = palette();
    let next = st.next_document_with_decisions();
    let next_name = next.and_then(|i| {
        st.review_documents()
            .into_iter()
            .find(|(j, _)| *j == i)
            .map(|(_, n)| n)
    });
    egui::Frame::new()
        .fill(p.brand.fill)
        .stroke(Stroke::new(1.5, p.primary))
        .corner_radius(radius(p.radius_xl))
        .inner_margin(egui::Margin::same(16))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = p.space(2);
            ui.horizontal(|ui| {
                Icon::CircleCheck.show(ui, p.accent, 20.0);
                ui.label(
                    RichText::new("Plus rien à décider dans ce document.")
                        .font(font(Weight::Semibold, p.text_sm))
                        .color(p.heading),
                );
            });
            match (next, next_name) {
                (Some(i), Some(name)) => {
                    let label = format!("Document suivant : {name}");
                    if ui
                        .add(PillButton::secondary(&label).icon(Icon::ChevronRight).small())
                        .clicked()
                    {
                        st.select_document(i);
                    }
                }
                _ => {
                    muted(ui, "Toutes les valeurs du dossier sont décidées. Les valeurs sûres restent masquées.");
                }
            }
        });
}

/// « Masquées · 90 ▸ » : valeurs sûres du document, masquées d'office ;
/// « Laissées visibles · 3 ▸ » : valeurs du document laissées visibles.
/// Dépliée, chaque ligne est réversible. `max_h` : hauteur de la liste.
fn list_section(
    ui: &mut Ui,
    st: &mut AnonymizeState,
    session: &Session,
    list: ValueList,
    max_h: Option<f32>,
) {
    let p = palette();
    let sure = list.ids(st);
    if sure.is_empty() {
        return;
    }
    let n = sure.len();
    // Le compte porte sur le document affiché : on le dit dès qu'il y en a
    // plusieurs (un seul document, c'est tout le dossier).
    let several = st.review_documents().len() > 1;
    let (title, what) = match (list, several) {
        (ValueList::Masked, true) => (
            format!("Masquées dans ce document · {n}"),
            "les valeurs masquées d'office",
        ),
        (ValueList::Masked, false) => (format!("Masquées · {n}"), "les valeurs masquées d'office"),
        (ValueList::Kept, true) => (
            format!("Laissées visibles dans ce document · {n}"),
            "les valeurs laissées visibles",
        ),
        (ValueList::Kept, false) => (
            format!("Laissées visibles · {n}"),
            "les valeurs laissées visibles",
        ),
    };
    let open = list.open(st);
    ui.painter().line_segment(
        [
            pos2(ui.min_rect().min.x, ui.cursor().min.y),
            pos2(
                ui.min_rect().min.x + ui.available_width(),
                ui.cursor().min.y,
            ),
        ],
        Stroke::new(1.0, p.border),
    );
    let toggle = ui
        .horizontal(|ui| {
            ui.set_min_height(CONTROL_SM + 4.0);
            let (label, icon) = if open {
                ("Replier", Icon::ChevronUp)
            } else {
                ("Afficher", Icon::ChevronRight)
            };
            let access = format!("{label} {what} ({n})");
            let button = PillButton::ghost(label)
                .icon(icon)
                .small()
                .accessible_label(&access);
            // Un titre long (« Masquées dans ce document · 30 ») ne passe pas
            // sous le bouton : celui-ci se réduit à son icône.
            let title_w = ui
                .painter()
                .layout_no_wrap(title.clone(), font(Weight::Semibold, p.text_sm), p.heading)
                .size()
                .x;
            let compact = title_w + ui.spacing().item_spacing.x + button.natural_width(ui)
                > ui.available_width();
            ui.label(
                RichText::new(&title)
                    .font(font(Weight::Semibold, p.text_sm))
                    .color(p.heading),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add(button.icon_only(compact)).clicked()
            })
            .inner
        })
        .inner;
    if toggle {
        list.set_open(st, !open);
    }
    if !list.open(st) {
        return;
    }
    let mut flip = None;
    let mut rows = |ui: &mut Ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for id in &sure {
            let Some(c) = st.candidate(*id) else {
                continue;
            };
            let replacement = st.replacement_for(*id);
            ui.horizontal(|ui| {
                ui.set_min_height(36.0);
                ui.spacing_mut().item_spacing.x = p.space(2);
                let w = (ui.available_width() - 110.0).max(60.0);
                ui.allocate_ui_with_layout(vec2(w, 34.0), Layout::top_down(Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    let ink = if c.selected {
                        p.heading
                    } else {
                        p.text_secondary
                    };
                    ui.add(
                        egui::Label::new(
                            RichText::new(&c.value)
                                .font(font(Weight::Semibold, p.text_sm))
                                .color(ink),
                        )
                        .truncate(),
                    );
                    let detail = match (&replacement, c.selected) {
                        (Some(r), true) => format!("{} · {r}", c.kind.label()),
                        _ => format!("{} · visible", c.kind.label()),
                    };
                    ui.add(
                        egui::Label::new(
                            RichText::new(detail)
                                .font(font(Weight::Regular, p.text_xs))
                                .color(p.text_secondary),
                        )
                        .truncate(),
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let (label, access) = if c.selected {
                        ("Laisser visible", format!("Laisser {} visible", c.value))
                    } else {
                        ("Masquer", format!("Masquer {}", c.value))
                    };
                    if ui
                        .add(PillButton::ghost(label).small().accessible_label(&access))
                        .clicked()
                    {
                        flip = Some(*id);
                    }
                });
            });
        }
    };
    match max_h {
        Some(h) => {
            egui::ScrollArea::vertical()
                .id_salt(("valeurs-repliables", list == ValueList::Kept))
                .max_height(h)
                .show(ui, |ui| rows(ui));
        }
        None => rows(ui),
    }
    if let Some(id) = flip {
        st.toggle_everywhere(id, session);
        ui.ctx().request_repaint();
    }
}

/// File « À décider » en panneau repliable (moins de 1280 px).
fn queue_panel(ui: &mut Ui, st: &mut AnonymizeState, session: &Session) {
    let p = palette();
    let panel = egui::Frame::new()
        .fill(p.surface)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(radius(p.radius_lg))
        .inner_margin(egui::Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = p.space(2);
            let open = st.review.queue_open;
            let current = st.review.current.and_then(|id| st.candidate(id).cloned());
            // Sans icône : la ligne doit tenir dans 600 px.
            let mask = PillButton::primary("Masquer").small();
            let keep = PillButton::secondary("Laisser visible").small();
            // Une ligne : la valeur courante à gauche, les actions à droite.
            let right_w = if current.is_some() {
                mask.natural_width(ui)
                    + keep.natural_width(ui)
                    + 3.0 * CONTROL_SM
                    + 5.0 * p.space(2)
            } else {
                CONTROL_SM + 200.0
            };
            let mut act = [false; 4];
            let toggle = ui
                .horizontal(|ui| {
                    ui.set_min_height(CONTROL_SM);
                    ui.spacing_mut().item_spacing.x = p.space(2);
                    // La place des boutons est réservée avant le titre, qui est
                    // tronqué (« … ») : il ne passe jamais sous eux.
                    // Une ligne étroite : « 5 à décider » tient lieu de titre et
                    // de compteur ; le détail est dans l'infobulle.
                    ui.label(
                        RichText::new(st.queue_counter_short())
                            .font(font(Weight::Bold, p.text_sm))
                            .color(p.heading),
                    )
                    .on_hover_text(st.queue_counter());
                    match &current {
                        Some(c) => {
                            let w = (ui.available_width() - right_w).max(40.0);
                            let mut job = LayoutJob::default();
                            job.append(
                                &format!("« {} »", c.value),
                                0.0,
                                TextFormat::simple(font(Weight::Bold, p.text_sm), p.heading),
                            );
                            job.append(
                                &format!(" · {}", c.kind.label()),
                                0.0,
                                TextFormat::simple(
                                    font(Weight::Regular, p.text_xs),
                                    p.text_secondary,
                                ),
                            );
                            job.wrap = egui::text::TextWrapping::truncate_at_width(w);
                            ui.allocate_ui_with_layout(
                                vec2(w, CONTROL_SM),
                                Layout::left_to_right(Align::Center),
                                |ui| {
                                    ui.set_max_width(w);
                                    ui.add(egui::Label::new(job).truncate())
                                },
                            )
                            .inner
                            .on_hover_text(format!(
                                "{} · {}",
                                c.value,
                                c.kind.label()
                            ));
                        }
                        None => {
                            muted(ui, "Plus rien à décider dans ce document.");
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = p.space(2);
                        let (icon, label) = if open {
                            (Icon::ChevronUp, FOLD)
                        } else {
                            (Icon::ChevronDown, UNFOLD)
                        };
                        let toggle = icon_button(ui, icon, label, p.text_secondary).clicked();
                        if current.is_some() {
                            act[2] = icon_button_tip(
                                ui,
                                Icon::ChevronRight,
                                NEXT_VALUE,
                                &format!("{NEXT_VALUE} (S)"),
                                p.text_secondary,
                                CONTROL_SM,
                                true,
                            )
                            .clicked();
                            act[3] = icon_button_tip(
                                ui,
                                Icon::ChevronUp,
                                PREVIOUS_VALUE,
                                &format!("{PREVIOUS_VALUE} (P)"),
                                p.text_secondary,
                                CONTROL_SM,
                                true,
                            )
                            .clicked();
                            act[1] = ui
                                .add(keep)
                                .on_hover_text("Laisser cette valeur visible partout (V)")
                                .clicked();
                            act[0] = ui
                                .add(mask)
                                .on_hover_text("Masquer cette valeur partout (M)")
                                .clicked();
                        } else if let Some(i) = st.next_document_with_decisions()
                            && ui
                                .add(
                                    PillButton::secondary("Document suivant")
                                        .icon(Icon::ChevronRight)
                                        .small(),
                                )
                                .clicked()
                        {
                            st.select_document(i);
                        }
                        toggle
                    })
                    .inner
                })
                .inner;
            if act[0] {
                st.decide_current(true, false, session);
            }
            if act[1] {
                st.decide_current(false, false, session);
            }
            if act[2] {
                st.queue_step(true);
            }
            if act[3] {
                st.queue_step(false);
            }
            if act.iter().any(|x| *x) {
                ui.ctx().request_repaint();
            }
            if toggle {
                st.review.queue_open = !open;
            }
            if st.review.queue_open {
                if let Some(id) = st.review.current {
                    excerpt_box(ui, st, id);
                    caption(ui, reason(st, id));
                }
                list_section(ui, st, session, ValueList::Masked, Some(MASKED_LIST_MAX_H));
                list_section(ui, st, session, ValueList::Kept, Some(MASKED_LIST_MAX_H));
            }
        });
    remember_queue_area(ui.ctx(), panel.response.rect);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn breakpoints_follow_the_plan() {
        // Plan V2, section 7.5 : trois colonnes à partir de 1280 px, deux en
        // dessous, une sous 900 px.
        assert_eq!(THREE_COLUMNS_MIN_W, 1280.0);
        assert_eq!(TWO_COLUMNS_MIN_W, 900.0);
        // Le texte garde au moins la moitié de la fenêtre en trois colonnes.
        const { assert!(LEFT_W + RIGHT_W < THREE_COLUMNS_MIN_W / 2.0) };
    }
}
