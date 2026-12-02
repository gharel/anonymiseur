//! Accueil : une seule action principale (déposer des fichiers ou coller un
//! texte), le choix de l'objectif avec ses conséquences, et des liens :
//! restaurer une réponse avec une clé, mes clés de restauration, essayer avec
//! des exemples. Une ligne discrète rappelle les clés échues.

use super::control_row;
use super::verify::rejected_banner;
use crate::ui::app::Effect;
use crate::ui::shortcuts::{self, with_shortcut};
use crate::ui::state::anonymize::AnonymizeState;
use crate::ui::state::keys::{KEYS_TITLE, SEE_KEYS, expired_line};
use crate::ui::state::toasts::count_label;
use crate::ui::state::workspace::{goal_key_note, goal_summary};
use crate::ui::theme::{CONTROL_SM, Weight, font, palette};
use crate::ui::widgets::{ChoiceCard, DropZone, Icon, PillButton, muted, overline};
use anon_core::Goal;
use egui::{RichText, Ui};

/// Largeur maximale de l'accueil.
const HOME_MAX_W: f32 = 960.0;
/// Hauteur approximative du contenu avec la zone de dépôt à sa hauteur pleine,
/// pour le centrer verticalement et pour savoir de combien la réduire quand la
/// fenêtre est basse.
const HOME_H: f32 = 580.0;
/// Taille du titre de l'accueil.
const TITLE_SIZE: f32 = 32.0;
/// Hauteur de la zone de dépôt et de la bande de ses boutons.
const DROP_H: f32 = 208.0;
const DROP_FOOTER_H: f32 = 64.0;
/// Hauteur minimale de la zone de dépôt (fenêtre basse) : le titre, son
/// sous-titre et la bande des boutons ; l'icône disparaît avant.
const DROP_MIN_H: f32 = 132.0;
/// Marge sous la bande des boutons : avec des boutons de 32 points centrés
/// dans le reste de la bande, ils restent à 24 points du bord en pointillés.
const DROP_FOOTER_PAD: f32 = 16.0;
/// Largeur à partir de laquelle les deux objectifs sont côte à côte.
const TWO_COLUMNS: f32 = 640.0;

/// La boucle en trois temps : numéro et phrase, sans étape technique.
pub const LOOP: [(&str, &str); 3] = [
    ("1.", "Déposez ou collez votre document."),
    ("2.", "Copiez la version masquée dans votre IA."),
    (
        "3.",
        "Revenez avec la réponse de l'IA : ouvrez votre clé, collez la réponse, les vrais noms reviennent.",
    ),
];

/// Ce que l'accueil affiche du dossier en cours.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HomeInfo {
    pub goal: Goal,
    /// Documents du dossier déjà ouvert (0 : aucun).
    pub documents: usize,
    /// Un dossier (documents ou clé) est ouvert : on peut le reprendre.
    pub resumable: bool,
    pub busy: bool,
    /// Clés du trousseau dont la durée de conservation est dépassée (dernière
    /// vérification).
    pub expired_keys: usize,
}

pub fn show(
    ui: &mut Ui,
    st: &mut AnonymizeState,
    info: HomeInfo,
    view_h: f32,
    fx: &mut Vec<Effect>,
) {
    let p = palette();
    let avail = ui.available_width();
    let side = p.space(6);
    let width = (avail - 2.0 * side).min(HOME_MAX_W);
    let left = ((avail - width) / 2.0).max(side);
    // Lignes du bas en plus : liens passés à la ligne, rappel des clés échues.
    let row_h = CONTROL_SM + p.space(2);
    // Les liens perdent leur icône quand cela suffit à les faire tenir sur
    // une ligne (fenêtre étroite).
    let icons = link_rows(ui, info, width, true) == 1 || link_rows(ui, info, width, false) > 1;
    let link_rows = link_rows(ui, info, width, icons);
    let reminder = usize::from(info.expired_keys > 0);
    let extra_h = (link_rows.saturating_sub(1) + reminder) as f32 * row_h;
    let home_h = HOME_H + extra_h;
    ui.add_space(((view_h - home_h) / 2.0).max(0.0));
    ui.horizontal(|ui| {
        ui.add_space(left);
        ui.vertical(|ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.y = p.space(2);
            ui.vertical_centered(|ui| {
                ui.label(
                    RichText::new("Préparer des documents pour une IA")
                        .font(font(Weight::Bold, TITLE_SIZE))
                        .color(p.heading),
                );
                ui.horizontal(|ui| {
                    let text = "Tout reste sur votre ordinateur.";
                    let g = ui.painter().layout_no_wrap(
                        text.to_owned(),
                        font(Weight::Regular, p.text_md),
                        p.text_secondary,
                    );
                    let w = 20.0 + p.space(2) + g.size().x;
                    ui.add_space(((ui.available_width() - w) / 2.0).max(0.0));
                    ui.spacing_mut().item_spacing.x = p.space(2);
                    Icon::ShieldCheck.show(ui, p.accent, 20.0);
                    ui.label(
                        RichText::new(text)
                            .font(font(Weight::Regular, p.text_md))
                            .color(p.text_secondary),
                    );
                });
            });
            ui.add_space(p.space(3));
            loop_steps(ui, width);
            ui.add_space(p.space(3));
            let drop_h = (DROP_H - (home_h - view_h).max(0.0)).clamp(DROP_MIN_H, DROP_H);
            drop_zone(ui, info, drop_h, fx);
            if rejected_banner(ui, &st.rejected) {
                st.dismiss_rejected();
            }
            ui.add_space(p.space(4));
            overline(ui, "Objectif");
            goal_choice(ui, info.goal, fx);
            ui.add_space(p.space(3));
            links(ui, info, icons, fx);
            expired_keys(ui, info, fx);
        });
    });
}

/// « 2 clés ont dépassé leur durée de conservation. [Voir mes clés] » : une
/// ligne discrète, seulement s'il y en a.
fn expired_keys(ui: &mut Ui, info: HomeInfo, fx: &mut Vec<Effect>) {
    let Some(line) = expired_line(info.expired_keys) else {
        return;
    };
    let p = palette();
    control_row(ui, CONTROL_SM, |ui| {
        ui.spacing_mut().item_spacing.x = p.space(2);
        Icon::Clock.show(ui, p.text_secondary, 16.0);
        muted(ui, &line);
        if ui
            .add(
                PillButton::ghost(SEE_KEYS)
                    .small()
                    .accessible_label("Voir mes clés de restauration"),
            )
            .clicked()
        {
            fx.push(Effect::OpenKeys);
        }
    });
}

/// Texte d'une étape de la boucle : numéro en vert gras, phrase, centrés et
/// coupés à `width`.
fn step_job((n, text): (&str, &str), width: f32) -> egui::text::LayoutJob {
    let p = palette();
    let mut job = egui::text::LayoutJob {
        halign: egui::Align::Center,
        ..Default::default()
    };
    job.wrap.max_width = width;
    job.append(
        n,
        0.0,
        egui::text::TextFormat {
            font_id: font(Weight::Bold, p.text_sm),
            color: p.accent,
            ..Default::default()
        },
    );
    job.append(
        &format!(" {text}"),
        0.0,
        egui::text::TextFormat {
            font_id: font(Weight::Regular, p.text_sm),
            color: p.text_secondary,
            ..Default::default()
        },
    );
    job
}

/// Largeur de chaque colonne de la boucle : une étape courte garde sa largeur
/// sur une ligne, la place restante va aux plus longues (la troisième), qui
/// passent à la ligne. Le surplus éventuel est partagé également.
fn column_widths(natural: &[f32], room: f32) -> Vec<f32> {
    let count = natural.len().max(1) as f32;
    let total: f32 = natural.iter().sum();
    if total <= room {
        let extra = (room - total) / count;
        return natural.iter().map(|w| w + extra).collect();
    }
    let mut widths = vec![0.0; natural.len()];
    let mut open: Vec<usize> = (0..natural.len()).collect();
    let mut left = room;
    // Partage par paliers : une étape plus courte que la part égale la garde.
    loop {
        let share = left / open.len().max(1) as f32;
        let fits: Vec<usize> = open
            .iter()
            .copied()
            .filter(|i| natural.get(*i).is_some_and(|w| *w <= share))
            .collect();
        if fits.is_empty() {
            for i in &open {
                if let Some(w) = widths.get_mut(*i) {
                    *w = share;
                }
            }
            return widths;
        }
        for i in fits {
            let w = natural.get(i).copied().unwrap_or(share);
            if let Some(slot) = widths.get_mut(i) {
                *slot = w;
            }
            left -= w;
            open.retain(|x| *x != i);
        }
        if open.is_empty() {
            return widths;
        }
    }
}

/// Lignes au plus d'une étape de la boucle en trois colonnes ; au-delà, la
/// dernière étape passe sous les deux premières, sur toute la largeur.
const LOOP_MAX_ROWS: usize = 2;
/// Étapes de la première rangée quand la dernière passe dessous.
const LOOP_HEAD: usize = 2;
/// Écart entre ces deux rangées.
const LOOP_ROW_GAP: f32 = 2.0;

/// Étapes côte à côte, chacune dans sa colonne.
fn steps_row(ui: &mut Ui, items: &[(&str, &str)], widths: &[f32], gap: f32) {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for (item, w) in items.iter().zip(widths) {
            ui.allocate_ui_with_layout(
                egui::vec2(*w, 0.0),
                egui::Layout::top_down(egui::Align::Center),
                |ui| {
                    ui.set_width(*w);
                    ui.add(egui::Label::new(step_job(*item, *w)).wrap());
                },
            );
        }
    });
}

/// La boucle : trois blocs numérotés côte à côte (l'un sous l'autre dans une
/// fenêtre étroite), texte centré. Si la dernière étape, plus longue, prenait
/// plus de [`LOOP_MAX_ROWS`] lignes dans sa colonne, elle passe sous les deux
/// premières : l'accueil tient sans défilement.
fn loop_steps(ui: &mut Ui, width: f32) {
    let p = palette();
    let gap = p.space(4);
    if width < TWO_COLUMNS {
        ui.vertical_centered(|ui| {
            for item in LOOP {
                ui.add(egui::Label::new(step_job(item, width)).wrap());
            }
        });
        return;
    }
    let natural: Vec<f32> = LOOP
        .iter()
        .map(|item| {
            ui.painter()
                .layout_job(step_job(*item, f32::INFINITY))
                .size()
                .x
                .ceil()
        })
        .collect();
    let widths = column_widths(&natural, width - 2.0 * gap);
    let rows = LOOP
        .iter()
        .zip(&widths)
        .map(|(item, w)| ui.painter().layout_job(step_job(*item, *w)).rows.len())
        .max()
        .unwrap_or(1);
    if rows <= LOOP_MAX_ROWS {
        steps_row(ui, &LOOP, &widths, gap);
        return;
    }
    let (head, tail) = LOOP.split_at(LOOP_HEAD.min(LOOP.len()));
    let head_widths = column_widths(natural.get(..head.len()).unwrap_or(&[]), width - gap);
    // Deux rangées serrées comme deux lignes d'un même texte.
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = LOOP_ROW_GAP;
        steps_row(ui, head, &head_widths, gap);
        ui.vertical_centered(|ui| {
            for item in tail {
                ui.add(egui::Label::new(step_job(*item, width)).wrap());
            }
        });
    });
}

fn drop_zone(ui: &mut Ui, info: HomeInfo, height: f32, fx: &mut Vec<Effect>) {
    let p = palette();
    let paste = shortcuts::PASTE.label();
    let title = format!("Déposez des fichiers, ou collez un texte ({paste})");
    let zone = ui
        .add(
            DropZone::new(
                &title,
                "Word, Excel, PowerPoint, PDF, OpenDocument, images, texte",
            )
            .height(height)
            .footer(DROP_FOOTER_H),
        )
        .on_hover_text(with_shortcut("Choisir des fichiers", shortcuts::OPEN));
    let band = DropZone::footer_rect(zone.rect, DROP_FOOTER_H);
    let band = band.with_max_y(band.max.y - DROP_FOOTER_PAD);
    let pick = PillButton::primary("Choisir des fichiers")
        .icon(Icon::FolderOpen)
        .small()
        .enabled(!info.busy);
    let paste_btn = PillButton::secondary("Coller un texte")
        .icon(Icon::ClipboardPaste)
        .small()
        .enabled(!info.busy);
    // Les deux boutons, centrés dans la bande du bas de la zone. Un Ui enfant
    // qui ne déplace pas le curseur du parent : la suite reste sous la zone
    // entière, pas sous la bande (plus haute que le bas de la zone).
    let gap = p.space(3);
    let mut row = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(band)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    row.spacing_mut().item_spacing.x = gap;
    let w = pick.natural_width(&row) + gap + paste_btn.natural_width(&row);
    row.add_space(((band.width() - w) / 2.0).max(0.0));
    let pick_r = row
        .add(pick)
        .on_hover_text(with_shortcut("Choisir des fichiers", shortcuts::OPEN));
    let paste_r = row
        .add(paste_btn)
        .on_hover_text(with_shortcut("Coller un texte", shortcuts::PASTE));
    if (zone.clicked() || pick_r.clicked()) && !info.busy {
        fx.push(Effect::PickDocuments);
    }
    if paste_r.clicked() {
        fx.push(Effect::PasteDocument);
    }
}

fn goal_choice(ui: &mut Ui, goal: Goal, fx: &mut Vec<Effect>) {
    let p = palette();
    let two = ui.available_width() >= TWO_COLUMNS;
    let card = |g: Goal| {
        let icon = match g {
            Goal::Mask => Icon::KeyRound,
            Goal::Anonymize => Icon::Lock,
        };
        ChoiceCard::new(g.label(), goal_summary(g), goal == g).note(icon, goal_key_note(g))
    };
    let mut chosen = None;
    if two {
        let gap = p.space(4);
        let w = (ui.available_width() - gap) / 2.0;
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for g in Goal::ALL {
                if ui.add(card(*g).width(w)).clicked() {
                    chosen = Some(*g);
                }
            }
        });
    } else {
        for g in Goal::ALL {
            if ui.add(card(*g)).clicked() {
                chosen = Some(*g);
            }
        }
    }
    if let Some(g) = chosen
        && g != goal
    {
        fx.push(Effect::SetGoal(g));
    }
}

/// Libellé du lien « Reprendre le dossier », avec le nombre de documents.
fn resume_label(info: HomeInfo) -> String {
    if info.documents > 0 {
        format!(
            "Reprendre le dossier ({})",
            count_label(info.documents, "document", "documents")
        )
    } else {
        "Reprendre le dossier".to_owned()
    }
}

/// Nombre de rangées des liens du bas à la largeur `width` : ils passent à
/// la ligne quand la place manque (fenêtre étroite, dossier à reprendre).
fn link_rows(ui: &Ui, info: HomeInfo, width: f32, icons: bool) -> usize {
    let p = palette();
    let gap = p.space(6);
    let mut rows = 1;
    let mut x = 0.0;
    for (label, icon) in link_specs(info) {
        let w = link(&label, icon, icons).natural_width(ui);
        if x > 0.0 && x + gap + w > width {
            rows += 1;
            x = w;
        } else {
            x += if x > 0.0 { gap + w } else { w };
        }
    }
    rows
}

/// Liens du bas, dans l'ordre : reprendre le dossier (s'il y en a un),
/// restaurer, essayer, mes clés. Les deux premiers liens habituels restent sur
/// la première ligne, même dans une fenêtre étroite.
fn link_specs(info: HomeInfo) -> Vec<(String, Icon)> {
    let mut v = Vec::new();
    if info.resumable {
        v.push((resume_label(info), Icon::ChevronRight));
    }
    v.push((RESTORE_LINK.to_owned(), Icon::KeyRound));
    v.push((EXAMPLES_LINK.to_owned(), Icon::Sparkles));
    v.push((KEYS_TITLE.to_owned(), Icon::FolderOpen));
    v
}

/// Libellés des liens du bas.
const RESTORE_LINK: &str = "Restaurer une réponse avec une clé";
const EXAMPLES_LINK: &str = "Essayer avec des exemples";

/// Lien du bas, avec ou sans son icône.
fn link<'a>(label: &'a str, icon: Icon, icons: bool) -> PillButton<'a> {
    let b = PillButton::ghost(label).small();
    if icons { b.icon(icon) } else { b }
}

fn links(ui: &mut Ui, info: HomeInfo, icons: bool, fx: &mut Vec<Effect>) {
    let p = palette();
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(p.space(6), p.space(2));
        ui.set_min_height(CONTROL_SM);
        // Un dossier ouvert : le reprendre d'abord (il reste en vue quand les
        // liens passent à la ligne, fenêtre étroite).
        if info.resumable {
            let label = resume_label(info);
            if ui.add(link(&label, Icon::ChevronRight, icons)).clicked() {
                fx.push(Effect::Resume);
            }
        }
        if ui
            .add(link(RESTORE_LINK, Icon::KeyRound, icons).enabled(!info.busy))
            .on_hover_text(
                "Ouvrez une clé de restauration (.anonmap) pour restaurer la réponse d'une IA",
            )
            .clicked()
        {
            fx.push(Effect::PickKey);
        }
        if ui
            .add(link(EXAMPLES_LINK, Icon::Sparkles, icons).enabled(!info.busy))
            .on_hover_text(
                "Charge des documents fictifs, placés dans Documents › Anonymiseur › Exemples.",
            )
            .clicked()
        {
            fx.push(Effect::TryExamples);
        }
        if ui
            .add(link(KEYS_TITLE, Icon::FolderOpen, icons))
            .on_hover_text(
                "Les clés de votre dossier des clés : leur échéance, les ouvrir, les détruire",
            )
            .clicked()
        {
            fx.push(Effect::OpenKeys);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_steps_keep_one_line_and_the_long_one_takes_the_rest() {
        // Tout tient : chaque colonne garde sa largeur, plus une part égale.
        assert_eq!(
            column_widths(&[100.0, 200.0, 300.0], 660.0),
            [120.0, 220.0, 320.0]
        );
        // La troisième étape est longue : les deux premières gardent leur
        // largeur, elle prend le reste.
        assert_eq!(
            column_widths(&[230.0, 260.0, 640.0], 820.0),
            [230.0, 260.0, 330.0]
        );
        // Trois longues étapes : parts égales.
        assert_eq!(
            column_widths(&[500.0, 500.0, 500.0], 900.0),
            [300.0, 300.0, 300.0]
        );
        // Deux étapes (la troisième passée dessous).
        assert_eq!(column_widths(&[230.0, 260.0], 500.0), [235.0, 265.0]);
        // La somme des colonnes ne dépasse jamais la place.
        let w = column_widths(&[230.0, 400.0, 640.0], 820.0);
        assert!(w.iter().sum::<f32>() <= 820.0 + 0.01, "{w:?}");
    }
}
