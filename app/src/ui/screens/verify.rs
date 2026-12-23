//! Étape « Vérifier » : analyse en cours, dossier vide, barre des vues
//! (« Document | Tableau », la même dans les deux vues), et la vue tableau :
//! toutes les valeurs (tri, filtres, traitements en masse, « Confirmer »), les
//! images avec leurs zones masquées, la liste « toujours masquer ». La vue
//! dans le document est dans `review`. Chaque décision passe par l'état, qui
//! la rend annulable (Ctrl+Z).

use super::columns::{GROUPS_SHOWN, column_groups_card};
use super::images::images_card;
use super::review::{INSTRUCTION_ABOVE, INSTRUCTION_RIGHT, THREE_COLUMNS_MIN_W};
use super::{busy_card, card_title, control_row, empty_state, low_window, truncated_text};
use crate::ui::app::{Effect, OPEN_LIBRARY, SEARCH_FIELD};
use crate::ui::runner::Shared;
use crate::ui::service::Rejected;
use crate::ui::shortcuts::{self, with_shortcut};
use crate::ui::state::anonymize::{AnonymizeState, Busy, SortKey, StateFilter};
use crate::ui::state::generalize::rule_label;
use crate::ui::state::review::{VerifyMode, presence};
use crate::ui::state::toasts::count_label;
use crate::ui::theme::{CONTROL_MD, CONTROL_SM, Weight, font, palette};
use crate::ui::widgets::badge::{FAMILIES, family_label, family_tint};
use crate::ui::widgets::button::{icon_button, more_button_tip};
use crate::ui::widgets::field::tag_font;
use crate::ui::widgets::nav::{filter_chip, segmented};
use crate::ui::widgets::{
    Badge, Banner, Card, CheckState, Checkbox, Column, DataTable, Icon, PillButton, RowTone,
    Select, TextField, body, caption, muted,
};
use anon_core::{EntityKind, Session};
use egui::{Align, Layout, Rect, RichText, Sense, Stroke, Ui, UiBuilder, vec2};

/// Hauteur de la barre des vues, en haut de l'étape Vérifier.
pub const VIEW_BAR_H: f32 = 56.0;
/// La même dans une fenêtre basse, sans la consigne.
const VIEW_BAR_LOW_H: f32 = 48.0;
/// Sélecteur des vues : nom pour les lecteurs d'écran, choix, infobulle.
pub const VIEW_GROUP: &str = "Vue de la vérification";
pub const DOCUMENT_VIEW: &str = "Document";
pub const TABLE_VIEW: &str = "Tableau";
pub const VIEW_HINT: &str = "Document : le texte surligné et la file « À décider ». Tableau : \
toutes les valeurs du dossier, avec tri, filtres et traitements en masse.";
/// Consigne de la vue tableau, à droite du sélecteur.
pub const TABLE_INSTRUCTION: &str =
    "Toutes les valeurs du dossier : tri, filtres, traitements en masse.";
/// Bouton de la barre d'outils du tableau : la valeur suivante à décider.
pub const NEXT_PENDING: &str = "Suivante à décider";
/// Bouton d'une ligne à décider : garder le choix tel quel.
pub const CONFIRM: &str = "Confirmer";
/// Bouton de la barre d'outils : confirmer toutes les lignes affichées à décider.
pub const CONFIRM_SHOWN: &str = "Confirmer les choix affichés";

/// Nom accessible du bouton « Confirmer » de la ligne `value`.
pub fn confirm_label(value: &str) -> String {
    format!("{CONFIRM} {value}")
}

/// Infobulle du bouton « Confirmer » : ce qui sera gardé.
fn confirm_hint(masked: bool) -> &'static str {
    if masked {
        "Garder ce choix : la valeur reste masquée et quitte « À décider »"
    } else {
        "Garder ce choix : la valeur reste visible et quitte « À décider »"
    }
}

/// Notification après « Confirmer les choix affichés ».
pub fn confirmed_notice(n: usize) -> String {
    format!("{}.", count_label(n, "choix confirmé", "choix confirmés"))
}

/// Vrai si l'étape Vérifier montre ses vues (document ou tableau) : une
/// analyse est faite et rien n'est en cours.
pub fn has_views(st: &AnonymizeState) -> bool {
    st.analysis.is_some() && st.busy.is_none()
}

/// Barre du haut de l'étape Vérifier, la même dans les deux vues : le
/// sélecteur « Document | Tableau » (le choix est retenu dans les
/// préférences) et la consigne de la vue affichée.
pub fn view_bar(ui: &mut Ui, st: &mut AnonymizeState) {
    let p = palette();
    let low = low_window(ui.ctx());
    let full = ui.available_rect_before_wrap();
    let bar_h = if low { VIEW_BAR_LOW_H } else { VIEW_BAR_H };
    let bar = Rect::from_min_size(full.min, vec2(full.width(), bar_h));
    ui.painter().rect_filled(bar, 0.0, p.surface);
    ui.painter().line_segment(
        [bar.left_bottom(), bar.right_bottom()],
        Stroke::new(1.0, p.border),
    );
    let inner = bar.shrink2(vec2(p.space(6), 0.0));
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(inner)
            .layout(Layout::left_to_right(Align::Center)),
        |ui| {
            ui.set_clip_rect(inner.intersect(ui.clip_rect()));
            ui.spacing_mut().item_spacing.x = p.space(4);
            let instruction = match st.review.mode {
                VerifyMode::Table => TABLE_INSTRUCTION,
                VerifyMode::Document if bar.width() >= THREE_COLUMNS_MIN_W => INSTRUCTION_RIGHT,
                VerifyMode::Document => INSTRUCTION_ABOVE,
            };
            // Fenêtre basse : la consigne passe dans l'infobulle du sélecteur.
            let hint = if low {
                format!("{instruction}\n{VIEW_HINT}")
            } else {
                VIEW_HINT.to_owned()
            };
            let mut mode = st.review.mode;
            let r = segmented(
                ui,
                VIEW_GROUP,
                &mut mode,
                &[
                    (VerifyMode::Document, DOCUMENT_VIEW),
                    (VerifyMode::Table, TABLE_VIEW),
                ],
            )
            .on_hover_text(hint);
            if r.changed() {
                st.choose_mode(mode);
                ui.ctx().request_repaint();
            }
            if low {
                return;
            }
            let w = ui.available_width().max(0.0);
            truncated_text(
                ui,
                w,
                18.0,
                RichText::new(instruction)
                    .font(font(Weight::Regular, p.text_sm))
                    .color(p.text_secondary),
            );
        },
    );
    ui.advance_cursor_after_rect(bar);
}

/// Identifiant du tableau de vérification.
pub const TABLE_ID: &str = "detections";
/// Hauteur d'une ligne du tableau.
const ROW_H: f32 = 44.0;
/// Lignes visibles au moins, et au plus, avant défilement du tableau.
const MIN_ROWS: f32 = 5.0;
const MAX_ROWS: f32 = 12.0;
/// Hauteur occupée au-dessus des lignes : marges, recherche, deux rangées de
/// filtres (familles, états), en-tête.
const TABLE_CHROME_H: f32 = 232.0;
/// La même dans une fenêtre basse : une seule rangée de filtres.
const TABLE_CHROME_LOW_H: f32 = TABLE_CHROME_H - CONTROL_SM - 12.0;

/// Hauteur du tableau pour une zone de contenu haute de `view_h` : la première
/// valeur est visible sans défiler, le tableau remplit l'écran.
pub fn table_height(view_h: f32, low: bool) -> f32 {
    let chrome = if low {
        TABLE_CHROME_LOW_H
    } else {
        TABLE_CHROME_H
    };
    (view_h - chrome).clamp(ROW_H * MIN_ROWS, ROW_H * MAX_ROWS)
}

pub fn show(
    ui: &mut Ui,
    st: &mut AnonymizeState,
    session: &Session,
    progress: &Shared,
    view_h: f32,
    fx: &mut Vec<Effect>,
) {
    if st.busy == Some(Busy::Analyzing) {
        busy_card(
            ui,
            Busy::Analyzing.label(),
            &st.document_names(),
            progress,
            fx,
        );
        return;
    }
    if st.analysis.is_none() {
        Card::new().show(ui, |ui| {
            if empty_state(
                ui,
                Icon::Inbox,
                "Aucun document analysé dans ce dossier.",
                Some(("Ajouter des fichiers", Icon::Plus)),
            ) {
                fx.push(Effect::PickDocuments);
            }
        });
        if rejected_banner(ui, &st.rejected) {
            st.dismiss_rejected();
        }
        return;
    }
    // Un seul message : les fichiers non pris en compte, s'il y en a. Le
    // choix de la vue et la consigne sont dans la barre des vues, au-dessus.
    if rejected_banner(ui, &st.rejected) {
        st.dismiss_rejected();
    }
    ner_skipped_banner(ui, st);
    // Beaucoup de valeurs à décider dans des colonnes de tableur : on les
    // décide d'abord par colonne, au-dessus du tableau.
    column_groups_card(ui, st, session, GROUPS_SHOWN);
    table_card(ui, st, session, view_h, fx);
    images_card(ui, st);
    always_card(ui, st, fx);
    keep_all_confirmation(ui, st, session);
}

/// Texte de la confirmation de « Tout laisser visible ».
pub fn keep_all_question(n: usize) -> String {
    format!("Laisser visibles {n} valeurs ? Elles partiront en clair.")
}
/// Bouton qui confirme « Tout laisser visible ».
pub const KEEP_ALL_CONFIRM: &str = "Les laisser visibles";
/// Menu « … » d'une ligne : ne masquer que la même écriture, et ce que cela veut
/// dire.
pub const MATCH_CASE: &str = "Respecter la casse";
pub const MATCH_CASE_HINT: &str = "Coché : seule la même écriture, majuscules comprises, est \
masquée (« Rose », pas « rose »)";
/// Libellés des traitements en masse et de la colonne « … ».
pub const KEEP_ALL: &str = "Tout laisser visible";
pub const MASK_ALL: &str = "Tout masquer";
pub const NEVER_MASK: &str = "Ne jamais masquer cette valeur";
/// Notification après « Ne jamais masquer cette valeur ».
pub fn never_notice(value: &str) -> String {
    format!("« {value} » ne sera plus masquée.")
}

/// Confirmation de « Tout laisser visible » au-delà de cinq lignes :
/// « Annuler » a le focus, Échap annule.
fn keep_all_confirmation(ui: &mut Ui, st: &mut AnonymizeState, session: &Session) {
    let Some(n) = st.keep_all_confirm else {
        crate::ui::app::forget_focus_once(ui.ctx(), KEEP_ALL_FOCUS);
        return;
    };
    let p = palette();
    let modal = egui::Modal::new(egui::Id::unique("tout-laisser-visible"))
        .backdrop_color(crate::ui::theme::with_alpha(egui::Color32::BLACK, 0.4))
        .frame(
            egui::Frame::new()
                .fill(p.surface)
                .stroke(egui::Stroke::new(1.0, p.border))
                .corner_radius(crate::ui::theme::radius(p.radius_xl))
                .shadow(p.shadow_xl)
                .inner_margin(egui::Margin::same(24)),
        )
        .show(ui.ctx(), |ui| {
            ui.set_width(440.0);
            ui.spacing_mut().item_spacing.y = p.space(3);
            ui.add(
                egui::Label::new(
                    RichText::new(keep_all_question(n))
                        .font(font(Weight::Semibold, p.text_md))
                        .color(p.heading),
                )
                .wrap(),
            );
            let mut choice = None;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = p.space(3);
                if ui
                    .add(PillButton::danger(KEEP_ALL_CONFIRM).icon(Icon::Eye).small())
                    .clicked()
                {
                    choice = Some(true);
                }
                let cancel = ui.add(
                    PillButton::secondary("Annuler")
                        .small()
                        .accessible_label("Annuler : garder les valeurs masquées"),
                );
                crate::ui::app::focus_once(ui, &cancel, KEEP_ALL_FOCUS);
                if cancel.clicked() {
                    choice = Some(false);
                }
            });
            choice
        });
    match modal.inner {
        Some(true) => {
            st.keep_all_confirm = None;
            st.set_all_visible(false, session);
        }
        Some(false) => st.keep_all_confirm = None,
        None if modal.should_close() => st.keep_all_confirm = None,
        None => {}
    }
}

/// Mémoire du focus donné à « Annuler » de la confirmation.
const KEEP_ALL_FOCUS: &str = "tout-laisser-visible";

/// Fichiers refusés ou illisibles, avec la raison. Renvoie vrai si
/// l'utilisateur referme le message.
pub fn rejected_banner(ui: &mut Ui, rejected: &[Rejected]) -> bool {
    if rejected.is_empty() {
        return false;
    }
    let text = rejected
        .iter()
        .map(|r| format!("{} : {}", r.name, r.reason))
        .collect::<Vec<_>>()
        .join("\n");
    let title = count_label(
        rejected.len(),
        "fichier non pris en compte",
        "fichiers non pris en compte",
    );
    Banner::warning(&text).title(&title).show(ui);
    control_row(ui, CONTROL_SM, |ui| {
        ui.add(PillButton::ghost("Masquer ce message").small())
            .clicked()
    })
}

/// Message de l'étape Vérifier après « Continuer sans l'IA de noms ».
pub fn ner_skipped_text(cells: usize) -> String {
    let what = count_label(
        cells,
        "cellule a été lue sans l'IA de noms",
        "cellules ont été lues sans l'IA de noms",
    );
    format!(
        "{what} : les prénoms et les noms y ont été cherchés par les dictionnaires et les règles seulement. Parcourez les colonnes de texte libre pour repérer un nom rare."
    )
}

/// Cellules lues sans l'IA de noms, à la demande de l'utilisateur.
fn ner_skipped_banner(ui: &mut Ui, st: &AnonymizeState) {
    let cells = st.analysis.as_ref().map_or(0, |a| a.ner_skipped_cells());
    if cells > 0 {
        Banner::warning(&ner_skipped_text(cells))
            .title("Analyse abrégée")
            .show(ui);
    }
}

/// Texte de la carte « Masquées dans tous les dossiers » : les termes durent
/// jusqu'à la fermeture de l'application seulement si l'utilisateur a choisi
/// « Ne pas conserver ».
pub fn always_card_text(session_only: bool) -> String {
    let mut text = "Termes cherchés dans tous les documents, même si la détection les manque (nom de projet, client, lieu-dit). L'analyse est relancée à chaque modification.".to_owned();
    if session_only {
        text.push_str(" Ils durent jusqu'à la fermeture de l'application.");
    }
    text
}

/// Liste « toujours masquer » : termes cherchés dans chaque analyse.
fn always_card(ui: &mut Ui, st: &mut AnonymizeState, fx: &mut Vec<Effect>) {
    let p = palette();
    Card::new().show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = p.space(3);
        card_title(ui, Icon::Plus, "Masquées dans tous les dossiers");
        muted(ui, &always_card_text(st.terms_session_only));
        if ui
            .add(PillButton::ghost(OPEN_LIBRARY).icon(Icon::Lock).small())
            .on_hover_text("Voir, partager ou importer les termes conservés d'un dossier à l'autre")
            .clicked()
        {
            fx.push(Effect::OpenLibrary);
        }
        let kinds = kind_options();
        let error = st.always_error.map(|e| e.message());
        let enter = control_row(ui, CONTROL_MD, |ui| {
            ui.spacing_mut().item_spacing.x = p.space(2);
            let field_w = (ui.available_width() - 380.0).clamp(200.0, 420.0);
            let r = TextField::new("Terme à toujours masquer", &mut st.always_term)
                .placeholder("Terme à toujours masquer")
                .id_salt("terme-toujours")
                .hide_label()
                .error(error.map(|_| ""))
                .width(field_w)
                .show_control(ui);
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            Select::new(
                "type-toujours",
                "Type du terme",
                &mut st.always_kind,
                &kinds,
            )
            .width(200.0)
            .show(ui);
            let add = ui.add(PillButton::secondary("Ajouter à la liste").icon(Icon::Plus));
            enter || add.clicked()
        });
        field_error(ui, error);
        if enter && let Ok(Some(job)) = st.add_always() {
            fx.push(Effect::Analyze(job));
        }
        let mut remove = None;
        if !st.always.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(p.space(2), p.space(2));
                for (i, (term, kind)) in st.always.iter().enumerate() {
                    ui.add(Badge::entity(*kind).small());
                    body(ui, term);
                    if icon_button(ui, Icon::X, &format!("Retirer {term}"), p.text_secondary)
                        .clicked()
                    {
                        remove = Some(i);
                    }
                    ui.add_space(p.space(2));
                }
            });
        }
        if let Some(i) = remove
            && let Some(job) = st.remove_always(i)
        {
            fx.push(Effect::Analyze(job));
        }
    });
}

/// Menu balise / forme moins précise d'une ligne : `Some(true)` pour la forme moins précise.
fn treatment_menu(response: &egui::Response, tag: &str, general: &str) -> Option<bool> {
    let mut chosen = None;
    egui::Popup::menu(response).show(|ui| {
        ui.set_min_width(300.0);
        if ui
            .selectable_label(false, format!("Balise {tag}"))
            .clicked()
        {
            chosen = Some(false);
        }
        if ui
            .selectable_label(
                false,
                format!("Rendre moins précis : {general} (sans retour)"),
            )
            .clicked()
        {
            chosen = Some(true);
        }
    });
    chosen
}

/// Menu de choix du type d'une ligne.
pub(super) fn kind_menu(response: &egui::Response, current: EntityKind) -> Option<EntityKind> {
    let mut chosen = None;
    egui::Popup::menu(response).show(|ui| {
        ui.set_min_width(220.0);
        egui::ScrollArea::vertical()
            .max_height(320.0)
            .show(ui, |ui| {
                for k in EntityKind::ALL {
                    if ui.selectable_label(*k == current, k.label()).clicked() {
                        chosen = Some(*k);
                    }
                }
            });
    });
    chosen
}

/// Types proposés dans les sélecteurs, avec leur nom.
fn kind_options() -> Vec<(EntityKind, &'static str)> {
    EntityKind::ALL.iter().map(|k| (*k, k.label())).collect()
}

/// Message d'erreur sous une ligne de contrôles (le champ n'affiche que son bord rouge).
fn field_error(ui: &mut Ui, error: Option<&str>) {
    let Some(msg) = error else { return };
    let p = palette();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        Icon::TriangleAlert.show(ui, p.error, 14.0);
        ui.label(
            RichText::new(msg)
                .font(font(Weight::Medium, p.text_xs))
                .color(p.error),
        );
    });
}

/// Colonnes du tableau de vérification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Col {
    Kind,
    Value,
    Excerpt,
    Count,
    Replacement,
    More,
}

/// Largeur à partir de laquelle le tableau montre la colonne Nombre, et le
/// libellé du bouton « Confirmer » des lignes à décider.
const WIDE_TABLE: f32 = 960.0;
/// Colonne des actions d'une ligne : le bouton « … » seul (32 px) et les
/// marges de la cellule (12 px de chaque côté), sans quoi il est rogné.
const MORE_COL_W: f32 = CONTROL_SM + 24.0;
/// Colonne Nombre.
const COUNT_COL_W: f32 = 92.0;
/// Part de la colonne Extrait dans la largeur restante (Valeur : 1).
const EXCERPT_SHARE: f32 = 1.4;
/// Marges d'une cellule (12 px de chaque côté).
const CELL_PAD: f32 = 24.0;
/// Largeur sous laquelle la colonne Extrait ne montrerait pas une vingtaine de
/// caractères : elle disparaît, l'extrait reste en infobulle de la valeur.
const EXCERPT_MIN_W: f32 = 144.0 + CELL_PAD;
/// Bornes des colonnes ajustées à leur contenu.
const KIND_COL: std::ops::RangeInclusive<f32> = 96.0..=190.0;
const REPLACEMENT_COL: std::ops::RangeInclusive<f32> = 148.0..=200.0;
/// Caractères gardés devant la valeur quand son extrait est trop long pour la
/// colonne : la valeur elle-même reste visible.
const EXCERPT_LEAD: usize = 12;

/// Extrait dont le début est abrégé, au mot près, pour que `value` reste
/// visible quand la colonne coupe la fin : « …dossier de Rose Kaloï, suivi ».
pub fn excerpt_around(context: &str, value: &str) -> String {
    let value = value.split_whitespace().collect::<Vec<_>>().join(" ");
    let Some(before) = context.find(&value).and_then(|at| context.get(..at)) else {
        return context.to_owned();
    };
    let extra = before.chars().count().saturating_sub(EXCERPT_LEAD);
    if extra == 0 {
        return context.to_owned();
    }
    // Premier début de mot après les caractères retirés, sinon la valeur.
    let mut cut = before.len();
    let mut previous = ' ';
    for (n, (at, c)) in before.char_indices().enumerate() {
        if n >= extra && previous == ' ' && c != ' ' {
            cut = at;
            break;
        }
        previous = c;
    }
    match context.get(cut..) {
        Some(rest) => format!("…{rest}"),
        None => context.to_owned(),
    }
}

/// Largeur de la colonne Type : le plus large des types trouvés dans le
/// dossier. Elle ne dépend pas des filtres : rien ne bouge en les changeant.
fn kind_col_width(ui: &Ui, st: &AnonymizeState) -> f32 {
    let mut kinds: Vec<EntityKind> = Vec::new();
    for c in st.analysis.iter().flat_map(|a| &a.candidates) {
        if !kinds.contains(&c.kind) {
            kinds.push(c.kind);
        }
    }
    let widest = kinds
        .into_iter()
        .map(|k| Badge::entity(k).natural_width(ui))
        .fold(0.0, f32::max);
    (widest + CELL_PAD).clamp(*KIND_COL.start(), *KIND_COL.end())
}

/// Largeur de la colonne « Remplacée par » : la plus longue balise, et le
/// chevron du menu des formes moins précises.
fn replacement_col_width(ui: &Ui, st: &AnonymizeState) -> f32 {
    let longest = st
        .tag_preview
        .values()
        .map(|t| t.kind.prefix().len() + t.index.max(1).ilog10() as usize + 4)
        .max()
        .unwrap_or(0);
    // Police à chasse fixe : tous les caractères ont la même largeur.
    let text =
        ui.painter()
            .layout_no_wrap("0".repeat(longest), tag_font(), egui::Color32::PLACEHOLDER);
    let chevron = 14.0 + ui.spacing().item_spacing.x;
    (text.size().x + chevron + CELL_PAD).clamp(*REPLACEMENT_COL.start(), *REPLACEMENT_COL.end())
}

/// « 3 fois ».
fn times(n: usize) -> String {
    count_label(n, "fois", "fois")
}

fn table_card(
    ui: &mut Ui,
    st: &mut AnonymizeState,
    session: &Session,
    view_h: f32,
    fx: &mut Vec<Effect>,
) {
    let p = palette();
    Card::new().show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = p.space(3);
        let low = low_window(ui.ctx());
        let toolbar = review_toolbar(ui, st, session, fx);
        if low {
            // Une seule rangée : les types dans un menu, à côté des états.
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(p.space(2), p.space(2));
                family_menu(ui, st);
                state_filters(ui, st);
            });
        } else {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(p.space(2), p.space(2));
                let all = st.family_filter.is_empty();
                let brand = p.brand;
                if filter_chip(ui, "Toutes", None, all, brand).clicked() {
                    st.clear_filter();
                }
                for fam in FAMILIES {
                    let n = st.count_by_family(fam);
                    if n == 0 {
                        continue;
                    }
                    let on = st.family_filter.contains(&fam);
                    if filter_chip(ui, family_label(fam), Some(n), on, family_tint(fam)).clicked() {
                        st.toggle_family(fam);
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(p.space(2), p.space(2));
                state_filters(ui, st);
            });
        }

        // Fenêtre étroite : sans la colonne Nombre (il reste en infobulle de la
        // valeur), et « Confirmer » réduit à son icône.
        let wide = ui.available_width() >= WIDE_TABLE;
        let visible = st.visible();
        // Des lignes affichées attendent une décision : la colonne des
        // actions s'élargit pour leur bouton « Confirmer ».
        let confirm_button = || {
            let b = PillButton::secondary(CONFIRM).small();
            if wide {
                b
            } else {
                // Icône seule : le nom accessible sert aussi d'infobulle.
                b.icon(Icon::Check).icon_only(true)
            }
        };
        let confirm_w = visible
            .iter()
            .any(|id| st.is_undecided(*id))
            .then(|| confirm_button().natural_width(ui) + p.space(2));
        let kind_w = kind_col_width(ui, st);
        let replacement_w = replacement_col_width(ui, st);
        let more_w = MORE_COL_W + confirm_w.unwrap_or(0.0);
        let count_w = if wide { COUNT_COL_W } else { 0.0 };
        let rest = ui.available_width()
            - crate::ui::widgets::table::CHECK_COL
            - kind_w
            - replacement_w
            - more_w
            - count_w;
        let excerpt_w = rest * EXCERPT_SHARE / (1.0 + EXCERPT_SHARE);
        let mut cols = vec![
            (Col::Kind, Column::fixed("Type", kind_w).sortable()),
            (Col::Value, Column::fill("Valeur", 1.0).sortable()),
        ];
        if excerpt_w >= EXCERPT_MIN_W {
            cols.push((
                Col::Excerpt,
                Column::fill("Extrait", EXCERPT_SHARE)
                    .hint("Le texte autour de la valeur dans le document."),
            ));
        }
        if wide {
            cols.push((
                Col::Count,
                Column::fixed("Nombre", COUNT_COL_W).right().sortable(),
            ));
        }
        cols.extend([
            (
                Col::Replacement,
                Column::fixed("Remplacée par", replacement_w),
            ),
            (Col::More, Column::fixed("", more_w)),
        ]);
        let excerpt_shown = cols.iter().any(|(c, _)| *c == Col::Excerpt);
        let columns: Vec<Column> = cols.iter().map(|(_, c)| *c).collect();
        let col_of = |i: usize| cols.get(i).map(|(c, _)| *c);
        let index_of = |c: Col| cols.iter().position(|(x, _)| *x == c);
        let sorted = st.sort.and_then(|s| {
            let col = match s.key {
                SortKey::Kind => Col::Kind,
                SortKey::Value => Col::Value,
                SortKey::Occurrences => Col::Count,
            };
            index_of(col).map(|i| (i, s.ascending))
        });
        // Défilement et focus clavier vers la ligne mise en avant. Pendant
        // l'image d'un clic (« Suivante à décider »), egui rendrait aussitôt
        // le focus donné à la case de la ligne (clic hors de la case) : ils
        // attendent l'image suivante. La mise en avant, elle, ne dépend pas
        // du focus : elle suit `focus_value` jusqu'au prochain clic ailleurs.
        let clicking = ui.input(|i| i.pointer.any_click());
        let jump = if st.jump && !clicking {
            st.jump = false;
            st.focus_index(&visible)
        } else {
            None
        };
        if st.jump {
            ui.ctx().request_repaint();
        }
        let highlight = st.focus_index(&visible);
        let (checked, total) = st.header_state();
        let header = if checked == 0 {
            CheckState::Unchecked
        } else if checked == total {
            CheckState::Checked
        } else {
            CheckState::Mixed
        };
        let mut kind_change: Option<(usize, EntityKind)> = None;
        let mut case_change: Option<(usize, bool)> = None;
        let mut never: Option<usize> = None;
        let mut general_change: Option<(usize, bool)> = None;
        let mut confirmed: Option<usize> = None;
        let out = {
            let row_of = |i: usize| visible.get(i).and_then(|id| st.candidate(*id));
            let undecided = |i: usize| visible.get(i).is_some_and(|id| st.is_undecided(*id));
            DataTable::new(TABLE_ID, &columns)
                .checkable(header)
                .sorted(sorted)
                .focus_row(jump)
                .highlight(highlight)
                .max_height(table_height(view_h - toolbar.extra_h, low))
                .show(
                    ui,
                    visible.len(),
                    |i| row_of(i).is_some_and(|c| c.selected),
                    |i| {
                        if undecided(i) {
                            RowTone::Attention
                        } else {
                            RowTone::Normal
                        }
                    },
                    |i| row_of(i).map(|c| c.value.clone()).unwrap_or_default(),
                    |ui, i, col| {
                        let (Some(c), Some(col)) = (row_of(i), col_of(col)) else {
                            return;
                        };
                        match col {
                            Col::Kind => {
                                let r = ui.add(Badge::entity(c.kind));
                                let r = ui.interact(r.rect, r.id.with("type"), Sense::click());
                                let label = format!("Type : {}. Modifier", c.kind.label());
                                r.widget_info(|| {
                                    egui::WidgetInfo::labeled(egui::Role::Button, true, &label)
                                });
                                let r = r
                                    .on_hover_text("Changer le type")
                                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                                if let Some(k) = kind_menu(&r, c.kind) {
                                    kind_change = Some((c.id, k));
                                }
                            }
                            Col::Value => {
                                let pending = undecided(i);
                                if pending {
                                    Icon::TriangleAlert.show(ui, p.data.ink, 16.0);
                                }
                                let mut text = RichText::new(&c.value)
                                    .font(font(Weight::Semibold, p.text_sm))
                                    .color(p.heading);
                                if !c.selected {
                                    text = text.color(p.text_secondary);
                                }
                                let r = ui.add(egui::Label::new(text).truncate());
                                let mut tip = c.value.clone();
                                if pending {
                                    tip.push_str(
                                        "\nValeur courte ou incertaine : vérifiez-la avant de continuer.",
                                    );
                                }
                                if !c.variants.is_empty() {
                                    tip.push_str(&format!(
                                        "\nAutres formes : {}",
                                        c.variants.join(", ")
                                    ));
                                }
                                if c.case_sensitive {
                                    tip.push_str(
                                        "\nCasse respectée : seule cette écriture est masquée.",
                                    );
                                }
                                if !excerpt_shown && !c.context.is_empty() {
                                    tip.push_str(&format!("\nExtrait : {}", c.context));
                                }
                                if !wide {
                                    tip.push_str(&format!("\nNombre : {}", count_text(c)));
                                }
                                r.on_hover_text(tip);
                            }
                            Col::Excerpt => {
                                let style = font(Weight::Regular, p.text_sm);
                                let whole = ui.painter().layout_no_wrap(
                                    c.context.clone(),
                                    style.clone(),
                                    p.text_secondary,
                                );
                                // Trop long : la valeur reste visible, la fin est coupée.
                                let shown = if whole.size().x > ui.available_width() {
                                    excerpt_around(&c.context, &c.value)
                                } else {
                                    c.context.clone()
                                };
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(shown).font(style).color(p.text_secondary),
                                    )
                                    .truncate(),
                                )
                                .on_hover_text(c.context.as_str());
                            }
                            Col::Count => {
                                body(ui, &count_text(c));
                            }
                            Col::Replacement => {
                                let tag = st.tag_preview.get(&c.id).map(|t| t.to_string());
                                let general = st.generalization_for(c.id);
                                let chosen = st.generalized(c.id);
                                let shown = match (&tag, chosen) {
                                    (_, Some(g)) if c.selected => Some(
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(g)
                                                    .font(font(Weight::Medium, p.text_sm))
                                                    .color(p.data.ink),
                                            )
                                            .truncate(),
                                        )
                                        .on_hover_text(format!(
                                            "Moins précis ({}) : sans retour à la restauration",
                                            rule_label(c.kind)
                                        )),
                                    ),
                                    (Some(t), _) => Some(ui.label(
                                        RichText::new(t).font(tag_font()).color(p.accent),
                                    )),
                                    _ => {
                                        caption(ui, "visible");
                                        None
                                    }
                                };
                                if let (Some(r), Some(g), Some(t)) = (shown, general, &tag) {
                                    Icon::ChevronDown.show(ui, p.text_secondary, 14.0);
                                    let r = ui.interact(
                                        r.rect,
                                        r.id.with("traitement"),
                                        Sense::click(),
                                    );
                                    let label = format!("Remplacement de {} : modifier", c.value);
                                    r.widget_info(|| {
                                        egui::WidgetInfo::labeled(egui::Role::Button, true, &label)
                                    });
                                    let r = r
                                        .on_hover_text("Balise, ou forme moins précise")
                                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                                    if let Some(on) = treatment_menu(&r, t, &g) {
                                        general_change = Some((c.id, on));
                                    }
                                }
                            }
                            Col::More => {
                                ui.spacing_mut().item_spacing.x = p.space(2);
                                if let Some(w) = confirm_w {
                                    if undecided(i) {
                                        let label = confirm_label(&c.value);
                                        let mut r = ui.add(
                                            confirm_button().accessible_label(&label),
                                        );
                                        if wide {
                                            r = r.on_hover_text(confirm_hint(c.selected));
                                        }
                                        if r.clicked() {
                                            confirmed = Some(c.id);
                                        }
                                    } else {
                                        // « … » reste aligné d'une ligne à l'autre
                                        // (`w` compte déjà l'écart après le bouton).
                                        ui.add_space(w);
                                    }
                                }
                                let label = format!("Plus d'actions : {}", c.value);
                                let more = more_button_tip(
                                    ui,
                                    &label,
                                    "Plus d'actions",
                                    p.text_secondary,
                                );
                                egui::Popup::menu(&more).show(|ui| {
                                    ui.set_min_width(260.0);
                                    if ui.selectable_label(false, NEVER_MASK).clicked() {
                                        never = Some(c.id);
                                    }
                                    ui.add_space(p.space(1));
                                    if ui
                                        .add(Checkbox::new(c.case_sensitive, MATCH_CASE))
                                        .on_hover_text(MATCH_CASE_HINT)
                                        .clicked()
                                    {
                                        case_change = Some((c.id, !c.case_sensitive));
                                    }
                                });
                            }
                        }
                    },
                )
        };
        if out.header_toggled {
            if header == CheckState::Checked {
                st.ask_keep_all_visible(session);
            } else {
                st.set_all_visible(true, session);
            }
        }
        if let Some(col) = out.sort_clicked {
            let key = match col_of(col) {
                Some(Col::Kind) => Some(SortKey::Kind),
                Some(Col::Value) => Some(SortKey::Value),
                Some(Col::Count) => Some(SortKey::Occurrences),
                _ => None,
            };
            if let Some(k) = key {
                st.toggle_sort(k);
            }
        }
        for i in out.toggled_rows {
            if let Some(id) = visible.get(i) {
                st.toggle(*id, session);
            }
        }
        if let Some((id, k)) = kind_change {
            st.set_kind(id, k, session);
        }
        if let Some((id, on)) = case_change {
            st.set_case_sensitive(id, on, session);
        }
        if let Some(id) = never
            && let Some(value) = st.candidate(id).map(|c| c.value.clone())
        {
            st.never_anonymize(id, session);
            fx.push(Effect::UndoableNotice(never_notice(&value)));
        }
        if let Some((id, on)) = general_change {
            st.set_generalized(id, on, session);
        }
        if let Some(id) = confirmed {
            st.confirm(id, session);
        }
        // La mise en avant dure jusqu'au prochain clic ailleurs que dans sa
        // ligne (le clic sur « Suivante à décider » la pose).
        if clicking && !toolbar.jumped && !out.highlight_clicked {
            st.focus_value = None;
        }
        if visible.is_empty() {
            let filtered = !st.search.trim().is_empty()
                || !st.family_filter.is_empty()
                || st.state_filter.any()
                || st.column_filter.is_some();
            if filtered {
                if empty_state(
                    ui,
                    Icon::Search,
                    "Aucune valeur ne correspond à la recherche ou au filtre.",
                    Some(("Tout afficher", Icon::RefreshCw)),
                ) {
                    st.search.clear();
                    st.clear_all_filters();
                }
            } else if empty_state(
                ui,
                Icon::Inbox,
                "Aucune donnée sensible trouvée dans ces documents.",
                Some(("Ajouter un terme", Icon::Plus)),
            ) {
                ui.memory_mut(|m| {
                    m.request_focus(crate::ui::widgets::field::field_id("terme-manuel"));
                });
            }
        }

        // Ajout manuel.
        ui.add_space(p.space(1));
        let kinds = kind_options();
        let error = st.manual_error.map(|e| e.message());
        let add = control_row(ui, CONTROL_MD, |ui| {
            ui.spacing_mut().item_spacing.x = p.space(2);
            let field_w = (ui.available_width() - 380.0).clamp(200.0, 420.0);
            let r = TextField::new("Terme à ajouter", &mut st.manual_term)
                .placeholder("Ajouter un terme absent de la liste")
                .id_salt("terme-manuel")
                .hide_label()
                .error(error.map(|_| ""))
                .width(field_w)
                .show_control(ui);
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            Select::new(
                "type-manuel",
                "Type du terme ajouté",
                &mut st.manual_kind,
                &kinds,
            )
            .width(200.0)
            .show(ui);
            let add = ui.add(PillButton::secondary("Ajouter").icon(Icon::Plus));
            add.clicked() || enter
        });
        field_error(ui, error);
        if add {
            let _ = st.add_manual(session);
        }
        if !st.never.is_empty() {
            caption(
                ui,
                &format!(
                    "Jamais masqués dans ce dossier : {}",
                    st.never.join(", ")
                ),
            );
        }
    });
}

/// Menu des types d'une fenêtre basse : les mêmes choix que la rangée des
/// familles, à cocher ; il reste ouvert pendant qu'on coche.
fn family_menu(ui: &mut Ui, st: &mut AnonymizeState) {
    let p = palette();
    let label = match st.family_filter.as_slice() {
        [] => ALL_KINDS.to_owned(),
        [one] => format!("Type : {}", family_label(*one)),
        many => format!("{} types", many.len()),
    };
    let button = ui
        .add(
            PillButton::secondary(&label)
                .icon(Icon::ChevronDown)
                .small(),
        )
        .on_hover_text("Choisir les types de valeurs à afficher");
    egui::Popup::menu(&button)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_min_width(220.0);
            ui.spacing_mut().item_spacing.y = p.space(1);
            if ui
                .add(Checkbox::new(st.family_filter.is_empty(), ALL_KINDS))
                .clicked()
            {
                st.clear_filter();
            }
            for fam in FAMILIES {
                let n = st.count_by_family(fam);
                if n == 0 {
                    continue;
                }
                let on = st.family_filter.contains(&fam);
                let text = format!("{} ({n})", family_label(fam));
                if ui.add(Checkbox::new(on, &text)).clicked() {
                    st.toggle_family(fam);
                }
            }
        });
}

/// Premier choix du menu des types : aucun filtre.
pub const ALL_KINDS: &str = "Tous les types";

/// Seconde rangée de filtres : « Toutes », « À décider », « Masquées »,
/// « Visibles », chacune avec son nombre. « À décider » s'allume avec
/// « Masquées » ou « Visibles » ; la rangée se combine avec les familles. Les
/// nombres portent sur tout le dossier, comme ceux des familles, pour qu'ils ne
/// bougent pas avec la famille ou la recherche ; « Masquées » et « Visibles »
/// comptent parmi les valeurs à décider quand « À décider » est allumée.
fn state_filters(ui: &mut Ui, st: &mut AnonymizeState) {
    let p = palette();
    let counts = st.state_counts();
    for f in StateFilter::CHOICES {
        let tint = match f {
            StateFilter::All => p.brand,
            StateFilter::Pending => p.pending,
            StateFilter::Masked => p.masked,
            StateFilter::Kept => p.neutral,
        };
        let on = st.state_filter.is_on(f);
        if filter_chip(ui, f.label(), Some(counts.of(f)), on, tint)
            .on_hover_text(f.hint())
            .clicked()
        {
            st.toggle_state_filter(f);
        }
    }
    // « Voir le détail » de « Décider par colonne » : la colonne affichée,
    // levée d'un clic.
    if let Some(label) = st
        .column_filter
        .as_ref()
        .map(|k| column_filter_label(&k.column))
        && filter_chip(ui, &label, None, true, p.pending)
            .on_hover_text("Ne plus filtrer sur cette colonne")
            .clicked()
    {
        st.clear_column_filter();
    }
}

/// Filtre de colonne de la vue tableau : « Colonne « Montant » ».
pub fn column_filter_label(column: &str) -> String {
    format!("Colonne « {column} »")
}

/// Ce que la barre d'outils du tableau a fait à cette image.
struct Toolbar {
    /// « Suivante à décider » a été cliqué : la mise en avant vient d'être posée.
    jumped: bool,
    /// Hauteur ajoutée quand les boutons passent sous la recherche.
    extra_h: f32,
}

/// Boutons de la barre d'outils, de droite à gauche : « Suivante à décider »,
/// « Confirmer les choix affichés », puis les traitements en masse.
struct ToolbarButtons<'a> {
    next: Option<PillButton<'a>>,
    confirm: Option<PillButton<'a>>,
    uncheck: PillButton<'a>,
    check: PillButton<'a>,
}

impl ToolbarButtons<'_> {
    fn width(&self, ui: &Ui, gap: f32) -> f32 {
        let optional =
            |b: &Option<PillButton<'_>>| b.as_ref().map_or(0.0, |b| b.natural_width(ui) + gap);
        optional(&self.next)
            + optional(&self.confirm)
            + self.uncheck.natural_width(ui)
            + gap
            + self.check.natural_width(ui)
    }

    /// Dessine les boutons (disposition de droite à gauche) ; vrai si
    /// « Suivante à décider » a été cliqué.
    fn show(
        self,
        ui: &mut Ui,
        st: &mut AnonymizeState,
        session: &Session,
        fx: &mut Vec<Effect>,
    ) -> bool {
        let mut jumped = false;
        if let Some(b) = self.next
            && ui
                .add(b)
                .on_hover_text(
                    "Montre la prochaine valeur courte ou incertaine, surlignée en jaune",
                )
                .clicked()
        {
            jumped = st.focus_next_pending().is_some();
        }
        if let Some(b) = self.confirm
            && ui
                .add(b)
                .on_hover_text(
                    "Garde le choix de chaque ligne affichée encore à décider (masquée ou \
visible) : elles quittent « À décider »",
                )
                .clicked()
        {
            let n = st.confirm_visible();
            if n > 0 {
                fx.push(Effect::UndoableNotice(confirmed_notice(n)));
            }
        }
        // Le résumé (« 42 valeurs masquées sur 57 ») est le message de la
        // barre d'action : il n'est pas répété ici.
        if ui
            .add(self.uncheck)
            .on_hover_text(
                "Laisse visibles les lignes affichées (après recherche et filtre) : elles \
partiront en clair",
            )
            .clicked()
        {
            st.ask_keep_all_visible(session);
        }
        if ui
            .add(self.check)
            .on_hover_text("Masque les lignes affichées (après recherche et filtre)")
            .clicked()
        {
            st.set_all_visible(true, session);
        }
        jumped
    }
}

/// Recherche, valeur suivante à décider, confirmer, masquer ou laisser
/// visibles les lignes affichées. Trop étroite pour tout tenir sur une
/// rangée, la barre passe ses boutons sous la recherche.
fn review_toolbar(
    ui: &mut Ui,
    st: &mut AnonymizeState,
    session: &Session,
    fx: &mut Vec<Effect>,
) -> Toolbar {
    let p = palette();
    let buttons = ToolbarButtons {
        next: (st.pending_confirmations() > 0).then(|| {
            PillButton::secondary(NEXT_PENDING)
                .icon(Icon::ArrowDown)
                .small()
        }),
        confirm: (st.visible_undecided() > 0).then(|| PillButton::ghost(CONFIRM_SHOWN).small()),
        uncheck: PillButton::ghost(KEEP_ALL).small(),
        check: PillButton::ghost(MASK_ALL).small(),
    };
    let gap = p.space(3);
    let small_gap = p.space(2);
    // La recherche prend la place que laissent les boutons de droite.
    let room = ui.available_width() - buttons.width(ui, small_gap) - 2.0 * gap - CONTROL_SM;
    let one_row = room >= SEARCH_MIN_W;
    let mut buttons = Some(buttons);
    let mut jumped = false;
    control_row(ui, CONTROL_MD, |ui| {
        ui.spacing_mut().item_spacing.x = gap;
        let w = if one_row {
            room
        } else {
            ui.available_width() - gap - CONTROL_SM
        }
        .clamp(SEARCH_MIN_W, SEARCH_MAX_W);
        TextField::new("Rechercher dans le tableau", &mut st.search)
            .placeholder("Rechercher une valeur ou un extrait")
            .id_salt(SEARCH_FIELD)
            .hide_label()
            .width(w)
            .show_control(ui)
            .on_hover_text(with_shortcut("Rechercher dans le tableau", shortcuts::FIND));
        if !st.search.is_empty()
            && icon_button(ui, Icon::X, "Effacer la recherche", p.text_secondary).clicked()
        {
            st.search.clear();
        }
        if one_row && let Some(b) = buttons.take() {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = small_gap;
                jumped = b.show(ui, st, session, fx);
            });
        }
    });
    let mut extra_h = 0.0;
    if let Some(b) = buttons {
        control_row(ui, CONTROL_SM, |ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = small_gap;
                jumped = b.show(ui, st, session, fx);
            });
        });
        extra_h = CONTROL_SM + ui.spacing().item_spacing.y;
    }
    Toolbar { jumped, extra_h }
}

/// Nombre d'occurrences d'une valeur ; valeur lue seulement dans une image :
/// le fichier.
fn count_text(c: &anon_engine::Candidate) -> String {
    if c.occurrences == 0 {
        presence(c)
    } else {
        times(c.occurrences)
    }
}

/// Largeur du champ de recherche du tableau, au moins et au plus.
const SEARCH_MIN_W: f32 = 180.0;
const SEARCH_MAX_W: f32 = 380.0;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ner_skipped_message() {
        assert!(ner_skipped_text(1).starts_with("1 cellule a été lue sans"));
        assert!(ner_skipped_text(21_512).contains("cellules ont été lues sans"));
    }

    #[test]
    fn a_long_excerpt_keeps_its_value_in_sight() {
        let context = "…convocation envoyée au dossier de Rose Kaloï, suivi trimestriel";
        assert_eq!(
            excerpt_around(context, "Rose Kaloï"),
            "…dossier de Rose Kaloï, suivi trimestriel"
        );
        // Déjà en tête, absente ou au milieu d'un mot long : rien de perdu.
        assert_eq!(
            excerpt_around("Rose Kaloï, 12", "Rose Kaloï"),
            "Rose Kaloï, 12"
        );
        assert_eq!(excerpt_around("sans la valeur", "Rose"), "sans la valeur");
        assert_eq!(excerpt_around("éàéàéàéàéàéàéàéàéàRose", "Rose"), "…Rose");
    }

    #[test]
    fn the_table_fills_the_screen_within_bounds() {
        // 1280 × 800 : en-tête, barre du dossier, barre d'action et pied retirés.
        let h = table_height(560.0, false);
        assert!((ROW_H * MIN_ROWS..=ROW_H * MAX_ROWS).contains(&h), "{h}");
        assert_eq!(table_height(100.0, false), ROW_H * MIN_ROWS);
        assert_eq!(table_height(5000.0, false), ROW_H * MAX_ROWS);
        // Fenêtre basse : la rangée de filtres gagnée revient au tableau.
        assert!(table_height(500.0, true) > table_height(500.0, false));
        assert_eq!(times(1), "1 fois");
        assert_eq!(times(3), "3 fois");
    }
}
