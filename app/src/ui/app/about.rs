//! « À propos d'Anonymiseur » : version, édition, licence, limites connues,
//! réglages de l'organisation s'il y en a, et lien vers les publications. L'application ne fait aucun appel réseau : le lien
//! s'ouvre dans le navigateur du système seulement quand l'utilisateur le demande,
//! par le mécanisme d'egui (`open_url`), et peut aussi être copié.

use super::*;

/// Titre de la fenêtre et lien qui l'ouvre (panneau des raccourcis, palette).
pub const ABOUT_TITLE: &str = "À propos d'Anonymiseur";
/// Page des publications du projet.
pub const RELEASES_URL: &str = "https://github.com/gharel/anonymiseur/releases";
pub const SEE_RELEASES: &str = "Voir les publications";
pub const COPY_LINK: &str = "Copier le lien";
/// Notification après « Copier le lien ».
pub const LINK_COPIED: &str = "Lien copié";
/// Largeur de la fenêtre.
const ABOUT_W: f32 = 540.0;
/// Titre de la liste des réglages d'organisation, et sa note.
pub const ORG_SETTINGS_TITLE: &str = "Réglages de votre organisation";
pub const ORG_SETTINGS_NOTE: &str = "Fixés par votre organisation dans le fichier anonymiseur-organisation.json. Le destinataire et la durée de conservation sont proposés et restent modifiables ; les autres valeurs sont imposées.";
/// Pastille « Lite » de l'en-tête : son texte et son infobulle.
pub const LITE_PILL: &str = "Lite";
pub const LITE_TIP: &str = "Édition Lite : les noms de personnes et de sociétés sont repérés avec moins de fiabilité. Relisez avec soin.";
/// Écart entre le logo et la pastille « Lite », et largeur réservée à la pastille
/// avec ses écarts : elle remplace l'écart habituel après le logo, pour que les
/// étapes gardent leur place à 900 points.
pub const LITE_PILL_GAP: f32 = 4.0;
pub const LITE_PILL_W: f32 = 48.0;
/// Les limites connues, reprises du fichier LISEZMOI du dépôt (README).
pub const KNOWN_LIMITS: [&str; 3] = [
    "« Masquer pour l'IA » est une pseudonymisation : tant que la clé existe, les données peuvent être retrouvées.",
    "Aucune détection n'est exhaustive : un nom rare, une faute de frappe ou un format inhabituel peuvent passer. Relisez toujours l'étape Vérifier.",
    "Le bilan est une estimation : la décision d'anonymat et sa justification restent celles du responsable de traitement.",
];

/// Édition de l'exécutable : « complète » ou « Lite ».
pub fn edition() -> &'static str {
    if crate::moteur::EDITION_LITE {
        "Lite"
    } else {
        "complète"
    }
}

/// Ligne de version : « Version 2.1.0 · édition complète ».
pub fn version_line() -> String {
    format!(
        "Version {} · édition {}",
        env!("CARGO_PKG_VERSION"),
        edition()
    )
}

impl AnonApp {
    /// Fenêtre « À propos d'Anonymiseur » : « Voir les publications » ouvre le
    /// navigateur, « Copier le lien » met l'adresse dans le presse-papiers.
    pub(super) fn about_window(&mut self, ui: &Ui, fx: &mut Vec<Effect>) {
        let p = palette();
        let modal = egui::Modal::new(egui::Id::unique("a-propos"))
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
                ui.set_width(ABOUT_W.min(ui.ctx().content_rect().width() - 96.0));
                ui.spacing_mut().item_spacing.y = p.space(3);
                let close = ui
                    .horizontal(|ui| {
                        Icon::Info.show(ui, p.accent, 20.0);
                        ui.label(
                            RichText::new(ABOUT_TITLE)
                                .font(font(Weight::Semibold, p.text_md))
                                .color(p.heading),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.add(PillButton::secondary("Fermer").small()).clicked()
                        })
                        .inner
                    })
                    .inner;
                let mut notes = false;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = p.space(3);
                    ui.label(
                        RichText::new(version_line())
                            .font(font(Weight::Semibold, p.text_base))
                            .color(p.heading),
                    );
                    notes = ui
                        .add(PillButton::secondary(NOTES_TITLE).small())
                        .on_hover_text("Les nouveautés de chaque version")
                        .clicked();
                });
                crate::ui::widgets::muted(ui, "Licence AGPL-3.0. Fait par Skazy Formation.");
                ui.add_space(p.space(1));
                ui.label(
                    RichText::new("Limites connues")
                        .font(font(Weight::Semibold, p.text_sm))
                        .color(p.heading),
                );
                for limit in KNOWN_LIMITS {
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = p.space(2);
                        ui.label(
                            RichText::new("•")
                                .font(font(Weight::Regular, p.text_sm))
                                .color(p.text_secondary),
                        );
                        ui.add(
                            egui::Label::new(
                                RichText::new(limit)
                                    .font(font(Weight::Regular, p.text_sm))
                                    .color(p.text),
                            )
                            .wrap(),
                        );
                    });
                }
                let org = self.org.summary();
                if !org.is_empty() {
                    ui.add_space(p.space(1));
                    ui.label(
                        RichText::new(ORG_SETTINGS_TITLE)
                            .font(font(Weight::Semibold, p.text_sm))
                            .color(p.heading),
                    );
                    for (label, value) in &org {
                        ui.add(
                            egui::Label::new(
                                RichText::new(format!("{label} : {value}"))
                                    .font(font(Weight::Regular, p.text_sm))
                                    .color(p.text),
                            )
                            .wrap(),
                        );
                    }
                    ui.add(
                        egui::Label::new(
                            RichText::new(ORG_SETTINGS_NOTE)
                                .font(font(Weight::Regular, p.text_xs))
                                .color(p.text_secondary),
                        )
                        .wrap(),
                    );
                }
                ui.add_space(p.space(1));
                let mut choice = None;
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(p.space(3), p.space(2));
                    if ui
                        .add(PillButton::primary(SEE_RELEASES).small())
                        .on_hover_text("Ouvre la page des publications dans votre navigateur")
                        .clicked()
                    {
                        choice = Some(true);
                    }
                    if ui
                        .add(PillButton::secondary(COPY_LINK).icon(Icon::Copy).small())
                        .on_hover_text(RELEASES_URL)
                        .clicked()
                    {
                        choice = Some(false);
                    }
                });
                (close, notes, choice)
            });
        let (close, notes, choice) = modal.inner;
        if notes {
            fx.push(Effect::OpenNotes);
        }
        match choice {
            Some(true) => fx.push(Effect::OpenUrl(RELEASES_URL)),
            Some(false) => fx.push(Effect::Copy {
                text: RELEASES_URL.to_owned(),
                toast: LINK_COPIED,
                sensitive: false,
            }),
            None => {}
        }
        if close || modal.should_close() {
            self.about_open = false;
        }
    }
}
