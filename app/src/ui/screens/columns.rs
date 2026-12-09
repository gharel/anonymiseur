//! « Décider par colonne », en tête de l'étape Vérifier (au-dessus du tableau,
//! ou du document et de sa file) : les valeurs à décider d'une même colonne de
//! tableur et d'un même type, avec « Masquer toute la colonne », « Laisser
//! visible » et « Voir le détail ». Chaque décision groupée passe par l'état,
//! qui la rend annulable (notification avec « Annuler », Ctrl+Z).

use crate::ui::state::anonymize::AnonymizeState;
use crate::ui::state::columns::{ColumnGroup, column_notice, group_line};
use crate::ui::state::toasts::count_label;
use crate::ui::theme::{CONTROL_SM, Weight, font, palette};
use crate::ui::widgets::{Badge, Card, Icon, PillButton, muted};
use anon_core::Session;
use egui::{Align, Layout, RichText, Ui};

use super::card_title;

/// Titre de la carte.
pub const TITLE: &str = "Décider par colonne";
/// Pourquoi chaque valeur doit être confirmée, même d'un coup.
pub const WHY: &str = "Une valeur est remplacée partout dans le dossier, pas seulement dans sa \
colonne : un « 12 » masqué l'est aussi dans « 12 rue des Essais ».";
/// Actions d'un groupe.
pub const MASK_COLUMN: &str = "Masquer toute la colonne";
pub const KEEP_COLUMN: &str = "Laisser visible";
pub const SHOW_DETAIL: &str = "Voir le détail";
/// Groupes montrés avant « Afficher les autres colonnes », dans la vue
/// tableau et dans la vue document (où le texte garde la place).
pub const GROUPS_SHOWN: usize = 3;
pub const GROUPS_SHOWN_DOCUMENT: usize = 1;
/// Largeur réservée au badge du type pour savoir si une ligne tient (le plus
/// long, « Plaque d'immatriculation », en petit).
const BADGE_W: f32 = 200.0;
/// Hauteur au plus de la liste dépliée dans la vue document, avant défilement.
const DOCUMENT_LIST_MAX_H: f32 = 180.0;

/// Nom accessible de « Masquer toute la colonne » d'un groupe.
pub fn mask_label(g: &ColumnGroup) -> String {
    format!(
        "{MASK_COLUMN} « {} » ({})",
        g.key.column,
        count_label(g.ids.len(), "valeur", "valeurs")
    )
}

/// Nom accessible de « Laisser visible » d'un groupe.
pub fn keep_label(g: &ColumnGroup) -> String {
    format!(
        "{KEEP_COLUMN} toute la colonne « {} » ({})",
        g.key.column,
        count_label(g.ids.len(), "valeur", "valeurs")
    )
}

/// Nom accessible de « Voir le détail » d'un groupe.
pub fn detail_label(g: &ColumnGroup) -> String {
    format!("{SHOW_DETAIL} de la colonne « {} »", g.key.column)
}

/// Bouton qui déplie ou replie la liste : « Afficher les 2 autres colonnes ».
pub fn more_label(hidden: usize) -> String {
    if hidden == 1 {
        "Afficher l'autre colonne".to_owned()
    } else {
        format!("Afficher les {hidden} autres colonnes")
    }
}

/// Action choisie sur un groupe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Choice {
    Mask,
    Keep,
    Detail,
}

/// Carte « Décider par colonne », s'il y a des groupes. `shown` : groupes
/// montrés avant de déplier ([`GROUPS_SHOWN`], [`GROUPS_SHOWN_DOCUMENT`]).
/// Une décision groupée pose la notification avec « Annuler ».
pub fn column_groups_card(ui: &mut Ui, st: &mut AnonymizeState, session: &Session, shown: usize) {
    let groups = st.column_groups();
    if groups.is_empty() {
        return;
    }
    let p = palette();
    let document = shown < GROUPS_SHOWN;
    let mut chosen: Option<(usize, Choice)> = None;
    let mut toggle = false;
    Card::new().accent(p.pending.edge).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = p.space(2);
        card_title(ui, Icon::FileSpreadsheet, TITLE);
        muted(ui, WHY);
        let open = st.column_groups_open;
        let visible = if open {
            groups.len()
        } else {
            shown.min(groups.len())
        };
        let mut rows = |ui: &mut Ui| {
            for (i, g) in groups.iter().take(visible).enumerate() {
                if let Some(c) = group_row(ui, g) {
                    chosen = Some((i, c));
                }
            }
        };
        if open && document {
            egui::ScrollArea::vertical()
                .id_salt("decider-par-colonne")
                .max_height(DOCUMENT_LIST_MAX_H)
                .show(ui, |ui| rows(ui));
        } else {
            rows(ui);
        }
        let hidden = groups.len().saturating_sub(shown);
        if hidden > 0 {
            let (label, icon) = if open {
                ("Replier".to_owned(), Icon::ChevronUp)
            } else {
                (more_label(hidden), Icon::ChevronDown)
            };
            toggle = ui
                .add(PillButton::ghost(&label).icon(icon).small())
                .clicked();
        }
    });
    if toggle {
        st.column_groups_open = !st.column_groups_open;
    }
    let Some((i, choice)) = chosen else {
        return;
    };
    let Some(g) = groups.get(i) else {
        return;
    };
    match choice {
        Choice::Mask | Choice::Keep => {
            let mask = choice == Choice::Mask;
            let n = st.decide_column(&g.key, mask, session);
            if n > 0 {
                st.review.notice = Some(column_notice(n, &g.key.column, mask));
            }
        }
        Choice::Detail => st.show_column(&g.key),
    }
    ui.ctx().request_repaint();
}

/// Ligne d'un groupe : type, « 658 valeurs · colonne « Montant » », puis les
/// trois actions à droite ; trop étroite, les actions passent dessous.
fn group_row(ui: &mut Ui, g: &ColumnGroup) -> Option<Choice> {
    let p = palette();
    let line = group_line(g);
    let (mask_name, keep_name, detail_name) = (mask_label(g), keep_label(g), detail_label(g));
    let mask = PillButton::primary(MASK_COLUMN)
        .icon(Icon::EyeOff)
        .small()
        .accessible_label(&mask_name);
    let keep = PillButton::secondary(KEEP_COLUMN)
        .icon(Icon::Eye)
        .small()
        .accessible_label(&keep_name);
    let detail = PillButton::ghost(SHOW_DETAIL)
        .small()
        .accessible_label(&detail_name);
    let gap = p.space(2);
    let buttons_w =
        mask.natural_width(ui) + keep.natural_width(ui) + detail.natural_width(ui) + 2.0 * gap;
    let text = RichText::new(&line)
        .font(font(Weight::Semibold, p.text_sm))
        .color(p.heading);
    let text_w = ui
        .painter()
        .layout_no_wrap(line.clone(), font(Weight::Semibold, p.text_sm), p.heading)
        .size()
        .x;
    let one_row = BADGE_W + text_w + buttons_w + 2.0 * gap <= ui.available_width();
    // De droite à gauche : « Voir le détail » au bout.
    let actions = |ui: &mut Ui| -> Option<Choice> {
        ui.spacing_mut().item_spacing.x = gap;
        let mut choice = None;
        if ui
            .add(detail)
            .on_hover_text("Afficher dans le tableau les valeurs à décider de cette colonne")
            .clicked()
        {
            choice = Some(Choice::Detail);
        }
        if ui
            .add(keep)
            .on_hover_text("Laisser visibles partout les valeurs à décider de cette colonne")
            .clicked()
        {
            choice = Some(Choice::Keep);
        }
        if ui
            .add(mask)
            .on_hover_text("Masquer partout les valeurs à décider de cette colonne")
            .clicked()
        {
            choice = Some(Choice::Mask);
        }
        choice
    };
    let mut actions = Some(actions);
    let mut choice = None;
    ui.horizontal(|ui| {
        ui.set_min_height(CONTROL_SM + 4.0);
        ui.spacing_mut().item_spacing.x = gap;
        ui.add(Badge::entity(g.key.kind).small());
        if one_row {
            // La ligne tient : le texte entier, les actions à droite.
            ui.label(text);
            if let Some(a) = actions.take() {
                choice = ui
                    .with_layout(Layout::right_to_left(Align::Center), a)
                    .inner;
            }
        } else {
            ui.add(egui::Label::new(text).truncate());
        }
    });
    if let Some(a) = actions.take() {
        choice = ui
            .horizontal(|ui| {
                ui.set_min_height(CONTROL_SM);
                ui.with_layout(Layout::right_to_left(Align::Center), a)
                    .inner
            })
            .inner;
    }
    choice
}
