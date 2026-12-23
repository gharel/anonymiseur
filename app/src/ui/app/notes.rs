//! Fenêtre « Notes de version » : les nouveautés de chaque version, la plus
//! récente d'abord. Ouverte depuis « À propos d'Anonymiseur » et la palette.

use super::*;
use crate::ui::notes_version::{NOTES, long_date, shown};

/// Titre de la fenêtre, et libellé de ce qui l'ouvre.
pub const NOTES_TITLE: &str = "Notes de version";
/// Largeur de la fenêtre.
const NOTES_W: f32 = 600.0;
/// Hauteur gardée hors de la liste : titre, marges, écart avec les bords.
const NOTES_CHROME_H: f32 = 168.0;
/// Hauteur minimale de la liste.
const NOTES_MIN_H: f32 = 200.0;

impl AnonApp {
    pub(super) fn notes_window(&mut self, ui: &Ui) {
        let p = palette();
        let modal = egui::Modal::new(egui::Id::unique("notes-de-version"))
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
                let screen = ui.ctx().content_rect();
                ui.set_width(NOTES_W.min(screen.width() - 96.0));
                ui.spacing_mut().item_spacing.y = p.space(3);
                let close = ui
                    .horizontal(|ui| {
                        Icon::Sparkles.show(ui, p.accent, 20.0);
                        ui.label(
                            RichText::new(NOTES_TITLE)
                                .font(font(Weight::Semibold, p.text_md))
                                .color(p.heading),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.add(PillButton::secondary("Fermer").small()).clicked()
                        })
                        .inner
                    })
                    .inner;
                let list_h = (screen.height() - NOTES_CHROME_H).max(NOTES_MIN_H);
                ScrollArea::vertical()
                    .id_salt("notes-de-version-liste")
                    .max_height(list_h)
                    // Sans cette hauteur, la fenêtre resterait à sa taille par
                    // défaut, même sur un grand écran.
                    .min_scrolled_height(list_h)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        // Le texte ne passe pas sous la barre de défilement.
                        ui.set_width(ui.available_width() - p.space(4));
                        for (i, note) in NOTES.iter().enumerate() {
                            if i > 0 {
                                ui.add_space(p.space(2));
                            }
                            version_notes(ui, note, i == 0);
                        }
                    });
                close
            });
        if modal.inner || modal.should_close() {
            self.notes_open = false;
        }
    }
}

/// Une version : son numéro, sa date, puis une ligne par nouveauté.
fn version_notes(ui: &mut Ui, note: &crate::ui::notes_version::Note, current: bool) {
    let p = palette();
    ui.spacing_mut().item_spacing.y = p.space(2);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = p.space(2);
        ui.label(
            RichText::new(format!("Version {}", note.version))
                .font(font(Weight::Semibold, p.text_base))
                .color(p.heading),
        );
        if current {
            ui.add(crate::ui::widgets::Badge::brand("Votre version").small());
        }
        crate::ui::widgets::caption(ui, &long_date(note.date));
    });
    for change in note.changes {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = p.space(2);
            ui.label(
                RichText::new("•")
                    .font(font(Weight::Regular, p.text_sm))
                    .color(p.text_secondary),
            );
            ui.add(
                egui::Label::new(
                    RichText::new(shown(change))
                        .font(font(Weight::Regular, p.text_sm))
                        .color(p.text),
                )
                .wrap(),
            );
        });
    }
}
