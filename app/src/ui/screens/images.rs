//! Aperçu des images analysées à l'étape « Vérifier » : zones masquées pour la
//! sélection courante, valeurs à décider surlignées en ambre, zones tracées à
//! la main (ajout à la souris, retrait).

use super::{card_title, low_window};
use crate::ui::state::anonymize::{AnonymizeState, ImageInfo};
use crate::ui::state::images::Fit;
use crate::ui::theme::{Weight, font, palette, radius, with_alpha};
use crate::ui::widgets::button::{icon_button, icon_button_tip};
use crate::ui::widgets::nav::filter_chip;
use crate::ui::widgets::{Badge, Banner, Card, Icon, PillButton, body, caption, muted};
use egui::{
    Color32, ColorImage, CornerRadius, Id, Pos2, Rect, RichText, Sense, Stroke, StrokeKind,
    TextureHandle, TextureOptions, Ui, pos2, vec2,
};

/// Hauteur maximale de l'aperçu, en points.
const CANVAS_MAX_H: f32 = 460.0;
/// Fenêtre basse : place gardée au-dessus de l'image (choix, légende).
const CANVAS_RESERVE_H: f32 = 56.0;
/// Fenêtre basse : hauteur sous laquelle l'aperçu ne descend pas, et largeur en
/// dessous de laquelle une page ne se lit plus (elle garde alors sa taille, et
/// on la fait défiler).
const CANVAS_MIN_H: f32 = 200.0;
const CANVAS_MIN_W: f32 = 300.0;
/// Explication du tracé de zones, et le bouton qui la déplie quand la fenêtre
/// est basse.
pub const ZONES_TEXT: &str = "Les zones sombres seront masquées avec la sélection actuelle. \
Tracez un rectangle à la souris pour masquer aussi une zone que la lecture a manquée : signature, \
tampon, texte manuscrit.";
pub const ZONES_HELP: &str = "Aide sur les zones masquées";
/// Côté maximal de la texture d'aperçu : les grandes pages sont réduites.
const TEXTURE_MAX: u32 = 2048;

/// Texture d'aperçu et dimensions de l'image d'origine.
#[derive(Clone)]
struct Preview {
    texture: Option<TextureHandle>,
    size: [u32; 2],
}

/// Nom affiché d'une image : le fichier seul pour une image isolée.
pub fn image_label(info: &ImageInfo) -> String {
    if info.name == "image" {
        info.file.clone()
    } else {
        format!("{} · {}", info.file, info.name)
    }
}

/// Décode l'image une fois et la garde en mémoire d'egui.
fn preview(ui: &Ui, info: &ImageInfo, bytes: &[u8]) -> Preview {
    let id = Id::unique(("apercu-image", &info.file, &info.name, bytes.len()));
    if let Some(p) = ui.data(|d| d.get_temp::<Preview>(id)) {
        return p;
    }
    let p = match image::load_from_memory(bytes) {
        Ok(img) => {
            let size = [img.width(), img.height()];
            let img = if img.width() > TEXTURE_MAX || img.height() > TEXTURE_MAX {
                img.thumbnail(TEXTURE_MAX, TEXTURE_MAX)
            } else {
                img
            };
            let rgba = img.to_rgba8();
            let color = ColorImage::from_rgba_unmultiplied(
                [rgba.width() as usize, rgba.height() as usize],
                rgba.as_raw(),
            );
            Preview {
                texture: Some(ui.ctx().load_texture(
                    format!("apercu-{}", id.value()),
                    color,
                    TextureOptions::LINEAR,
                )),
                size,
            }
        }
        Err(_) => Preview {
            texture: None,
            size: [info.width, info.height],
        },
    };
    ui.data_mut(|d| d.insert_temp(id, p.clone()));
    p
}

fn to_rect(r: [f32; 4]) -> Rect {
    Rect::from_min_max(pos2(r[0], r[1]), pos2(r[2], r[3]))
}

/// Carré de légende.
fn swatch(ui: &mut Ui, fill: Color32, edge: Color32, text: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let (rect, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
        ui.painter().rect(
            rect,
            CornerRadius::same(2),
            fill,
            Stroke::new(1.5, edge),
            StrokeKind::Inside,
        );
        caption(ui, text);
    });
}

/// Couleur des zones masquées automatiquement : celle du masque réel (anthracite),
/// quel que soit le thème, puisqu'elle est posée sur l'image.
const MASK_INK: Color32 = Color32::from_rgb(0x4a, 0x4a, 0x4a);

fn auto_colors() -> (Color32, Color32) {
    let p = palette();
    let edge = if p.dark_mode { p.line_strong } else { MASK_INK };
    (with_alpha(MASK_INK, 215.0 / 255.0), edge)
}

fn manual_colors() -> (Color32, Color32) {
    let p = palette();
    let c = p.primary_dark;
    let edge = if p.dark_mode { p.accent } else { c };
    (with_alpha(c, 120.0 / 255.0), edge)
}

/// Carte « Images » de la vue tableau de l'étape Vérifier. Ne s'affiche que
/// s'il y a des images.
pub fn images_card(ui: &mut Ui, st: &mut AnonymizeState) {
    if st.images().is_empty() {
        return;
    }
    let p = palette();
    Card::new().show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = p.space(3);
        card_title(ui, Icon::Image, "Images : zones masquées");
        images_body(ui, st, None);
    });
}

/// Images d'un document, dans la vérification dans le document : la page
/// rendue, ses zones masquées et le tracé de zones.
pub fn document_images(ui: &mut Ui, st: &mut AnonymizeState, file: &str) {
    let p = palette();
    ui.spacing_mut().item_spacing.y = p.space(3);
    images_body(ui, st, Some(file));
}

/// Explication, avertissement de lecture, choix de l'image, aperçu et zones
/// ajoutées, pour toutes les images ou celles du fichier `only`.
fn images_body(ui: &mut Ui, st: &mut AnonymizeState, only: Option<&str>) {
    let p = palette();
    let all = st.images();
    let images: Vec<(usize, &ImageInfo)> = all
        .iter()
        .enumerate()
        .filter(|(_, x)| only.is_none_or(|f| x.file == f))
        .collect();
    let Some(&(first, _)) = images.first() else {
        return;
    };
    let idx = if images.iter().any(|(i, _)| *i == st.image_index) {
        st.image_index
    } else {
        first
    };
    // Fenêtre basse : l'explication est repliée derrière le bouton d'aide.
    let low_win = low_window(ui.ctx());
    let help_id = Id::unique("aide-zones-masquees");
    let help_open = ui.data(|d| d.get_temp::<bool>(help_id)).unwrap_or(false);
    {
        if !low_win || help_open {
            muted(ui, ZONES_TEXT);
        }
        let low: Vec<String> = images
            .iter()
            .filter(|(_, i)| i.low_confidence)
            .map(|(_, i)| image_label(i))
            .collect();
        if !low.is_empty() {
            let text = format!(
                "{} : le texte a été mal lu. Des données peuvent avoir échappé à la détection : \
regardez ces images et tracez les zones manquantes.",
                low.join(", ")
            );
            Banner::warning(&text).title("Lecture incertaine").show(ui);
        }
        if images.len() > 1 {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(p.space(2), p.space(2));
                let brand = p.brand;
                for (i, info) in &images {
                    let n = st.masks.of_image(&info.file, &info.name).len();
                    let count = (n > 0).then_some(n);
                    if filter_chip(ui, &image_label(info), count, *i == idx, brand).clicked() {
                        st.image_index = *i;
                    }
                }
            });
        }
        let Some(info) = all.get(idx) else {
            return;
        };
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = p.space(3);
            // Le nom du fichier est déjà dans la liste des documents.
            let repeated = only.is_some_and(|f| image_label(info) == f);
            if !(low_win && repeated) {
                ui.label(
                    RichText::new(image_label(info))
                        .font(font(Weight::Semibold, p.text_sm))
                        .color(p.heading),
                );
            }
            if info.low_confidence {
                ui.add(Badge::warning("Lecture incertaine").small());
            }
            let (af, ae) = auto_colors();
            swatch(ui, af, ae, "Masquage automatique");
            let (mf, me) = manual_colors();
            swatch(ui, mf, me, "Zone ajoutée");
            if low_win
                && icon_button_tip(
                    ui,
                    Icon::CircleHelp,
                    ZONES_HELP,
                    ZONES_TEXT,
                    p.text_secondary,
                    HELP_BUTTON,
                    true,
                )
                .clicked()
            {
                ui.data_mut(|d| d.insert_temp(help_id, !help_open));
            }
        });
        canvas(ui, st, idx, info);
        manual_list(ui, st, info);
    }
}

/// Côté du bouton d'aide, à la hauteur de la légende.
const HELP_BUTTON: f32 = 28.0;

/// Hauteur de l'aperçu d'une image de `w` × `h` pixels dans une zone visible
/// haute de `visible` : l'image entière tient à l'écran, sauf une page étroite,
/// qui deviendrait illisible.
fn low_canvas_height(visible: f32, w: u32, h: u32) -> f32 {
    let room = (visible - CANVAS_RESERVE_H).clamp(CANVAS_MIN_H, CANVAS_MAX_H);
    let readable = CANVAS_MIN_W * h as f32 / w.max(1) as f32;
    room.max(readable.min(CANVAS_MAX_H))
}

fn canvas(ui: &mut Ui, st: &mut AnonymizeState, idx: usize, info: &ImageInfo) {
    let p = palette();
    let Some(bytes) = st
        .analysis
        .as_ref()
        .and_then(|a| a.image(&info.file, &info.name))
        .map(|i| i.bytes)
    else {
        return;
    };
    let pv = preview(ui, info, bytes);
    // Coordonnées des zones : pixels lus par l'OCR, sinon ceux de l'image.
    let (w, h) = if info.width > 0 && info.height > 0 {
        (info.width, info.height)
    } else {
        (pv.size[0], pv.size[1])
    };
    let max_h = if low_window(ui.ctx()) {
        low_canvas_height(ui.clip_rect().height(), w, h)
    } else {
        CANVAS_MAX_H
    };
    let Some(fit) = Fit::new(0.0, 0.0, ui.available_width(), max_h, w, h) else {
        caption(ui, "Aperçu indisponible pour cette image.");
        return;
    };
    let (sw, sh) = fit.size();
    let (rect, response) = ui.allocate_exact_size(vec2(sw, sh), Sense::drag());
    let fit = fit.at(rect.left(), rect.top());
    let label = format!(
        "Aperçu de {} : tracez un rectangle pour masquer une zone",
        image_label(info)
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, &label));
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, radius(0.0), p.muted);
    match &pv.texture {
        Some(t) => {
            painter.image(
                t.id(),
                rect,
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        None => {
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "Aperçu indisponible pour ce format",
                font(Weight::Regular, p.text_sm),
                p.text_secondary,
            );
        }
    }
    // Valeurs à décider : surlignées en ambre, comme dans le texte. Le fond
    // passe sous le masquage (une valeur masquée pour l'instant reste
    // sombre), le contour par-dessus.
    let pending: Vec<Rect> = st
        .pending_zones(idx)
        .into_iter()
        .map(|r| to_rect(fit.to_screen(r)).expand(2.0))
        .collect();
    for r in &pending {
        painter.rect_filled(*r, CornerRadius::same(2), with_alpha(p.pending.fill, 0.7));
    }
    let (af, ae) = auto_colors();
    for r in st.auto_zones(idx) {
        painter.rect(
            to_rect(fit.to_screen(*r)),
            CornerRadius::ZERO,
            af,
            Stroke::new(1.0, ae),
            StrokeKind::Inside,
        );
    }
    for r in &pending {
        painter.rect_stroke(
            *r,
            CornerRadius::same(2),
            Stroke::new(2.5, p.pending.edge),
            StrokeKind::Outside,
        );
    }
    let (mf, me) = manual_colors();
    for r in st.masks.of_image(&info.file, &info.name) {
        painter.rect(
            to_rect(fit.to_screen(r)),
            CornerRadius::ZERO,
            mf,
            Stroke::new(2.0, me),
            StrokeKind::Inside,
        );
    }
    painter.rect_stroke(
        rect,
        radius(0.0),
        Stroke::new(1.0, p.border),
        StrokeKind::Inside,
    );

    // Tracé à la souris.
    let start_id = response.id.with("debut-trace");
    if response.drag_started()
        && let Some(pos) = response.interact_pointer_pos()
    {
        ui.data_mut(|d| d.insert_temp(start_id, pos));
    }
    let start: Option<Pos2> = ui.data(|d| d.get_temp(start_id));
    if let Some(start) = start {
        let current = response
            .interact_pointer_pos()
            .or(ui.ctx().pointer_latest_pos());
        if let Some(cur) = current {
            painter.rect_stroke(
                Rect::from_two_pos(start, cur),
                CornerRadius::ZERO,
                Stroke::new(2.0, me),
                StrokeKind::Inside,
            );
            if response.drag_stopped() {
                if let Some(r) = fit.drag_to_rect((start.x, start.y), (cur.x, cur.y)) {
                    st.add_mask(&info.file, &info.name, r);
                }
                ui.data_mut(|d| d.remove::<Pos2>(start_id));
            }
        }
        if !response.dragged() && !response.drag_stopped() {
            ui.data_mut(|d| d.remove::<Pos2>(start_id));
        }
    }
    response.on_hover_cursor(egui::CursorIcon::Crosshair);
}

fn manual_list(ui: &mut Ui, st: &mut AnonymizeState, info: &ImageInfo) {
    let p = palette();
    let zones = st.masks.of_image(&info.file, &info.name);
    if zones.is_empty() {
        caption(ui, "Aucune zone ajoutée sur cette image.");
        return;
    }
    let mut remove = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = p.space(2);
        for i in 0..zones.len() {
            body(ui, &format!("Zone ajoutée {}", i + 1));
            if icon_button(
                ui,
                Icon::X,
                &format!("Retirer la zone ajoutée {}", i + 1),
                p.text_secondary,
            )
            .clicked()
            {
                remove = Some(i);
            }
        }
    });
    if let Some(i) = remove {
        st.remove_mask(&info.file, &info.name, i);
    }
    if ui
        .add(
            PillButton::ghost("Retirer les zones de cette image")
                .icon(Icon::Trash)
                .small(),
        )
        .clicked()
    {
        st.clear_image_masks(&info.file, &info.name);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn in_a_low_window_the_whole_picture_fits_unless_it_would_be_unreadable() {
        // Carte de visite, en largeur : elle tient dans la zone visible.
        let h = low_canvas_height(320.0, 1050, 600);
        assert_eq!(h, 320.0 - CANVAS_RESERVE_H);
        // Page A4 : au moins CANVAS_MIN_W de large, quitte à défiler.
        let page = low_canvas_height(320.0, 1240, 1754);
        assert!(
            (page * 1240.0 / 1754.0 - CANVAS_MIN_W).abs() < 1.0,
            "{page}"
        );
        // Bornes.
        assert_eq!(low_canvas_height(10.0, 1050, 600), CANVAS_MIN_H);
        assert_eq!(low_canvas_height(5000.0, 1050, 600), CANVAS_MAX_H);
        assert_eq!(low_canvas_height(320.0, 10, 90_000), CANVAS_MAX_H);
    }
}
