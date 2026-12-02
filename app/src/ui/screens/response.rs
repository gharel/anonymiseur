//! Étape « Réponse » (maquette E) : la réponse collée de l'IA et sa version
//! restaurée, côte à côte, les valeurs remises surlignées. La clé reste
//! ouverte en mémoire : rien n'est redemandé. Une clé ouverte depuis l'accueil
//! s'ouvre sans mot de passe s'il est retenu sur cet ordinateur ; sinon il est
//! demandé une fois, avec « Retenir sur cet ordinateur ». Les balises
//! inconnues de la clé sont signalées au-dessus des colonnes, jamais devinées.
//! « Enregistrer » (Word ou Markdown), date de conservation et destruction de
//! la clé. En dessous, les fichiers renvoyés par l'IA se restaurent aussi.

use super::{busy_card, card_title, control_row, file_row, truncated_text};
use crate::ui::app::{Effect, RestoredFormat};
use crate::ui::runner::Shared;
use crate::ui::screens::send::french_date;
use crate::ui::service::{file_name, unused_tags};
use crate::ui::shortcuts;
use crate::ui::state::deanonymize::{Busy, DeanonymizeState, MapStatus, tag_ranges};
use crate::ui::state::toasts::count_label;
use crate::ui::theme::{CONTROL_MD, CONTROL_SM, Weight, font, palette, radius};
use crate::ui::widgets::button::icon_button;
use crate::ui::widgets::field::{Mark, area_height_for_rows, marked_label, mono_format};
use crate::ui::widgets::{
    Banner, Card, Checkbox, Icon, PillButton, TextField, body, caption, muted, subheading,
};
use anon_engine::RestoredMark;
use egui::{Frame, Margin, RichText, Ui};

/// Identifiant du champ « mot de passe de la clé ».
pub const PASSWORD_FIELD: &str = "mdp-cle";
/// Identifiant de la zone où coller la réponse de l'IA.
pub const RESPONSE_FIELD: &str = "reponse-ia";
/// Lignes visibles au moins dans chaque colonne.
const MIN_ROWS: usize = 12;
/// Hauteur occupée autour des colonnes : marges, consigne, ligne de la clé,
/// titres, message.
const CHROME_H: f32 = 232.0;
/// Consigne de l'étape, sous l'en-tête.
pub const INSTRUCTION: &str = "Collez la réponse de l'IA : les vrais noms reviennent.";
/// Bouton d'enregistrement de la réponse restaurée, et les choix de son menu.
pub const SAVE_LABEL: &str = "Enregistrer";
pub const SAVE_WORD: &str = "Document Word (.docx)";
pub const SAVE_MARKDOWN: &str = "Texte Markdown (.md)";
pub const SAVE_ODT: &str = "Document OpenDocument (.odt)";
/// Largeur à partir de laquelle les deux colonnes sont côte à côte.
const TWO_COLUMNS: f32 = 720.0;
/// Côté de l'icône d'un titre de colonne.
const HEAD_ICON: f32 = 20.0;
/// Titre de la colonne de droite.
const RESTORED_TITLE: &str = "Réponse restaurée";

/// Message après la destruction d'une clé.
pub const DESTROYED: &str = "Les réponses de l'IA ne peuvent plus être restaurées avec cette \
clé. Vos documents d'origine restent des données personnelles : conservez-les ou supprimez-les \
selon vos règles.";

/// Hauteur des deux zones de texte pour une zone de contenu haute de `view_h`.
pub fn area_height(view_h: f32) -> f32 {
    (view_h - CHROME_H).max(area_height_for_rows(MIN_ROWS))
}

/// Ce que l'écran doit savoir en plus de l'état de la clé.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResponseContext {
    /// Date du jour, `AAAA-MM-JJ` (rappel de conservation).
    pub today: String,
    /// Le trousseau du système est disponible (« Retenir sur cet ordinateur »).
    pub keychain: bool,
}

pub fn show(
    ui: &mut Ui,
    st: &mut DeanonymizeState,
    ctx: &ResponseContext,
    progress: &Shared,
    view_h: f32,
    fx: &mut Vec<Effect>,
) {
    match st.busy {
        Some(Busy::Opening) => {
            busy_card(ui, "Ouverture de la clé", &[], progress, fx);
            return;
        }
        Some(Busy::Restoring) => {
            let names: Vec<String> = st.input_files.iter().map(|f| f.name.clone()).collect();
            busy_card(ui, "Restauration des fichiers", &names, progress, fx);
            return;
        }
        None => {}
    }
    super::instruction(ui, INSTRUCTION);
    match st.map.clone() {
        MapStatus::None => {
            if st.destroyed {
                Banner::success(DESTROYED).title("Clé détruite").show(ui);
            }
            Card::new().show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = palette().space(3);
                card_title(ui, Icon::KeyRound, "Clé de restauration");
                muted(
                    ui,
                    "Ouvrez la clé (.anonmap) créée quand les documents ont été masqués.",
                );
                if ui
                    .add(PillButton::secondary("Ouvrir une clé").icon(Icon::FolderOpen))
                    .clicked()
                {
                    fx.push(Effect::PickKey);
                }
            });
        }
        MapStatus::Locked { name, .. } => unlock_card(ui, st, &name, ctx, fx),
        MapStatus::Unlocked { .. } => {
            key_bar(ui, st, ctx, fx);
            // Les balises inconnues, au-dessus des colonnes : visibles sans
            // défiler, même dans une petite fenêtre.
            unknown_banner(ui, st);
            reserved_banner(ui, st);
            side_by_side(ui, st, view_h, fx);
            message(ui, st);
            files_card(ui, st, fx);
        }
    }
}

fn unlock_card(
    ui: &mut Ui,
    st: &mut DeanonymizeState,
    name: &str,
    ctx: &ResponseContext,
    fx: &mut Vec<Effect>,
) {
    let p = palette();
    Card::new().show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = p.space(4);
        card_title(ui, Icon::KeyRound, "Ouvrir la clé de restauration");
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = p.space(2);
            Icon::Lock.show(ui, p.text_secondary, 18.0);
            body(ui, name);
        });
        let error = st.unlock_error.as_deref();
        let r = TextField::password("Mot de passe de la clé", &mut st.password)
            .id_salt(PASSWORD_FIELD)
            .error(error)
            .width(ui.available_width().min(420.0))
            .show(ui);
        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let remember = st.remember && ctx.keychain;
        if ui
            .add(Checkbox::new(remember, "Retenir sur cet ordinateur").enabled(ctx.keychain))
            .clicked()
            && ctx.keychain
        {
            st.remember = !remember;
        }
        if !ctx.keychain {
            caption(
                ui,
                "Option indisponible : le trousseau du système n'est pas accessible.",
            );
        }
        let blocker = st.unlock_blocker();
        control_row(ui, CONTROL_MD, |ui| {
            ui.spacing_mut().item_spacing.x = p.space(3);
            let go = super::guarded_button(
                ui,
                PillButton::primary("Ouvrir la clé").icon(Icon::LockOpen),
                blocker,
            );
            if (go.clicked() || enter) && blocker.is_none() {
                fx.push(Effect::Unlock);
            }
            if ui.add(PillButton::ghost("Changer de clé")).clicked() {
                fx.push(Effect::PickKey);
            }
        });
    });
}

/// En tête : la clé ouverte, sa date de conservation (rappel si elle est
/// dépassée) et « Détruire la clé », avec sa confirmation.
fn key_bar(ui: &mut Ui, st: &mut DeanonymizeState, ctx: &ResponseContext, fx: &mut Vec<Effect>) {
    let p = palette();
    let expired = st.expired_since(&ctx.today).map(french_date);
    // Un seul bandeau : la confirmation de la destruction prend la place du
    // rappel de la durée dépassée, qu'elle reprend.
    let confirming = st.destroy_confirm && st.can_destroy();
    if let (Some(until), false) = (&expired, confirming) {
        Banner::warning(
            "Une clé conservée plus longtemps que prévu prolonge le traitement des données. \
Détruisez-la si vous n'en avez plus besoin.",
        )
        .title(&format!(
            "La durée de conservation de cette clé est dépassée depuis le {until}."
        ))
        .show(ui);
    }
    let name = st.key_name().unwrap_or_default().to_owned();
    let until = st.keep_until().map(french_date);
    let destroyable = st.can_destroy() && !st.destroy_confirm;
    control_row(ui, CONTROL_SM, |ui| {
        ui.spacing_mut().item_spacing.x = p.space(2);
        Icon::KeyRound.show(ui, p.accent, 18.0);
        let w = (ui.available_width() - 360.0).max(120.0);
        truncated_text(
            ui,
            w,
            CONTROL_SM,
            RichText::new(format!("Clé ouverte : {name}"))
                .font(font(Weight::Medium, p.text_sm))
                .color(p.text),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = p.space(3);
            if destroyable {
                let button = if expired.is_some() {
                    PillButton::secondary("Détruire la clé")
                } else {
                    PillButton::ghost("Détruire la clé")
                };
                if ui
                    .add(button.icon(Icon::Trash).small())
                    .on_hover_text("Supprimer le fichier de la clé et son mot de passe retenu")
                    .clicked()
                {
                    st.destroy_confirm = true;
                }
            }
            if let (Some(until), None) = (&until, &expired) {
                caption(ui, &format!("À conserver jusqu'au {until}"));
            }
        });
    });
    if confirming {
        destroy_confirmation(ui, st, expired.as_deref(), fx);
    } else {
        crate::ui::app::forget_focus_once(ui.ctx(), crate::ui::app::DESTROY_FOCUS);
    }
}

/// Texte de la confirmation de la destruction de la clé.
pub const DESTROY_TEXT: &str = "Le fichier de la clé est supprimé et son mot de passe oublié \
par cet ordinateur : aucune réponse ne pourra plus être restaurée. Vos documents d'origine \
restent des données personnelles.";

/// Confirmation de la destruction de la clé ; `expired` : date de fin de
/// conservation dépassée, rappelée en tête (un seul bandeau). « Détruire » est
/// en rouge ; « Conserver la clé » a le focus : Entrée ne détruit rien.
fn destroy_confirmation(
    ui: &mut Ui,
    st: &mut DeanonymizeState,
    expired: Option<&str>,
    fx: &mut Vec<Effect>,
) {
    let p = palette();
    let text = match expired {
        Some(until) => {
            format!("Sa durée de conservation est dépassée depuis le {until}. {DESTROY_TEXT}")
        }
        None => DESTROY_TEXT.to_owned(),
    };
    Banner::error(&text)
        .title("Détruire définitivement la clé ?")
        .show(ui);
    control_row(ui, CONTROL_SM, |ui| {
        ui.spacing_mut().item_spacing.x = p.space(3);
        if ui
            .add(
                PillButton::danger("Détruire")
                    .icon(Icon::Trash)
                    .small()
                    .accessible_label("Confirmer la destruction de la clé"),
            )
            .clicked()
        {
            fx.push(Effect::DestroyKey);
        }
        let keep = ui.add(PillButton::secondary("Conserver la clé").small());
        crate::ui::app::focus_once(ui, &keep, crate::ui::app::DESTROY_FOCUS);
        if keep.clicked() {
            st.destroy_confirm = false;
        }
    });
}

/// Largeur d'un titre de colonne (icône, titre, espaces) suivi d'actions
/// larges de `actions_w`, sur une seule ligne.
fn head_width(ui: &Ui, title: &str, actions_w: f32) -> f32 {
    let p = palette();
    let title_w = ui
        .painter()
        .layout_no_wrap(
            title.to_owned(),
            font(Weight::Semibold, p.text_md),
            p.heading,
        )
        .size()
        .x;
    HEAD_ICON + 2.0 * p.space(2) + title_w + actions_w
}

/// Titre de colonne : icône, titre, actions à droite (larges de `actions_w`).
/// Si le tout ne tient pas sur la ligne, les actions passent dessous, à droite.
fn column_head(
    ui: &mut Ui,
    icon: Icon,
    title: &str,
    actions_w: f32,
    actions: impl FnOnce(&mut Ui),
) {
    let p = palette();
    let one_line = head_width(ui, title, actions_w) <= ui.available_width();
    let right = egui::Layout::right_to_left(egui::Align::Center);
    let mut actions = Some(actions);
    control_row(ui, CONTROL_MD, |ui| {
        ui.spacing_mut().item_spacing.x = p.space(2);
        icon.show(ui, p.accent, HEAD_ICON);
        subheading(ui, title);
        if one_line && let Some(add) = actions.take() {
            ui.with_layout(right, add);
        }
    });
    if let Some(add) = actions.take() {
        control_row(ui, CONTROL_MD, |ui| {
            ui.with_layout(right, add);
        });
    }
}

/// Bouton « Enregistrer » de la réponse restaurée, avec son menu (Word ou
/// Markdown). Copier passe par l'action principale de la barre du bas.
fn save_button() -> PillButton<'static> {
    PillButton::secondary(SAVE_LABEL)
        .icon(Icon::Download)
        .small()
        .accessible_label("Enregistrer la réponse restaurée")
}

/// Menu de « Enregistrer » : le format choisi.
fn save_menu(response: &egui::Response) -> Option<RestoredFormat> {
    let mut chosen = None;
    egui::Popup::menu(response).show(|ui| {
        ui.set_min_width(240.0);
        if ui.selectable_label(false, SAVE_WORD).clicked() {
            chosen = Some(RestoredFormat::Word);
        }
        if ui.selectable_label(false, SAVE_ODT).clicked() {
            chosen = Some(RestoredFormat::OpenDocument);
        }
        if ui.selectable_label(false, SAVE_MARKDOWN).clicked() {
            chosen = Some(RestoredFormat::Markdown);
        }
    });
    chosen
}

fn side_by_side(ui: &mut Ui, st: &mut DeanonymizeState, view_h: f32, fx: &mut Vec<Effect>) {
    let p = palette();
    let h = area_height(view_h);
    let pasted = |ui: &mut Ui, st: &mut DeanonymizeState, fx: &mut Vec<Effect>| {
        ui.spacing_mut().item_spacing.y = p.space(2);
        let coller = PillButton::secondary("Coller")
            .icon(Icon::ClipboardPaste)
            .small();
        let coller_w = coller.natural_width(ui);
        column_head(ui, Icon::Sparkles, "Réponse de l'IA", coller_w, |ui| {
            if ui
                .add(coller)
                .on_hover_text(shortcuts::with_shortcut(
                    "Coller la réponse de l'IA et la restaurer aussitôt",
                    shortcuts::PASTE,
                ))
                .clicked()
            {
                fx.push(Effect::PasteAndRestore);
            }
        });
        let r = TextField::new("Réponse de l'IA à restaurer", &mut st.pasted)
            .placeholder("Collez ici la réponse de l'IA, avec ses balises [PERSONNE_1]…")
            .id_salt(RESPONSE_FIELD)
            .hide_label()
            .area_height(h)
            .monospace()
            .show(ui);
        if r.changed() {
            fx.push(Effect::RestoreText);
        }
    };
    let restored = |ui: &mut Ui, st: &mut DeanonymizeState, fx: &mut Vec<Effect>| {
        ui.spacing_mut().item_spacing.y = p.space(2);
        let ready = st.text_result.is_some();
        let none = (!ready).then_some("Collez d'abord la réponse de l'IA.");
        let actions_w = save_button().natural_width(ui);
        column_head(ui, Icon::CircleCheck, RESTORED_TITLE, actions_w, |ui| {
            let save = super::guarded_button(ui, save_button(), none);
            if ready && let Some(format) = save_menu(&save) {
                fx.push(Effect::SaveRestored(format));
            }
        });
        Frame::new()
            .fill(p.sunken)
            .stroke(egui::Stroke::new(1.0, p.border))
            .corner_radius(radius(p.radius_md))
            .inner_margin(Margin::same(16))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.set_min_height(h - 32.0);
                egui::ScrollArea::vertical()
                    .id_salt("reponse-restauree")
                    .max_height(h - 32.0)
                    .auto_shrink([false, false])
                    .show(ui, |ui| match &st.text_result {
                        Some((text, r)) => {
                            let marks = restored_marks(text, &st.restored_marks, &r.unknown);
                            marked_label(ui, text, &marks, &mono_format());
                        }
                        None => {
                            muted(
                                ui,
                                "La réponse restaurée s'affiche ici, avec les vraies valeurs.",
                            );
                        }
                    });
            });
    };
    if ui.available_width() >= TWO_COLUMNS {
        // Texte aligné à gauche : la mise en page des colonnes est justifiée.
        let left = egui::Layout::top_down(egui::Align::Min);
        ui.columns(2, |cols| {
            if let [a, b] = cols {
                a.with_layout(left, |ui| pasted(ui, st, fx));
                b.with_layout(left, |ui| restored(ui, st, fx));
            }
        });
    } else {
        pasted(ui, st, fx);
        restored(ui, st, fx);
    }
}

/// Plages surlignées de la réponse restaurée, triées et sans chevauchement :
/// valeurs remises (avec réserve ou non) et balises inconnues de la clé. Une
/// balise inconnue gardée dans une liste restaurée avec réserve est couverte
/// par la plage de la liste.
pub fn restored_marks(
    text: &str,
    restored: &[RestoredMark],
    unknown: &[String],
) -> Vec<(std::ops::Range<usize>, Mark)> {
    let mut all: Vec<(std::ops::Range<usize>, Mark)> = restored
        .iter()
        .map(|m| {
            let kind = if m.reserved {
                Mark::Reserved
            } else {
                Mark::Restored
            };
            (m.range.clone(), kind)
        })
        .chain(
            tag_ranges(text, unknown)
                .into_iter()
                .map(|m| (m, Mark::Unknown)),
        )
        .collect();
    all.sort_by_key(|(m, _)| (m.start, std::cmp::Reverse(m.end)));
    let mut out: Vec<(std::ops::Range<usize>, Mark)> = Vec::with_capacity(all.len());
    for (m, kind) in all {
        if out.last().is_none_or(|(last, _)| m.start >= last.end) {
            out.push((m, kind));
        }
    }
    out
}

/// Ligne de résumé des balises restaurées avec réserve : « 2 balises
/// restaurées avec réserve : l'IA a modifié leur forme. Vérifiez les valeurs
/// surlignées en bleu. »
pub fn reserved_line(reserved: usize) -> Option<String> {
    match reserved {
        0 => None,
        1 => Some(
            "1 balise restaurée avec réserve : l'IA a modifié sa forme. Vérifiez la valeur \
surlignée en bleu."
                .to_owned(),
        ),
        n => Some(format!(
            "{n} balises restaurées avec réserve : l'IA a modifié leur forme. Vérifiez les \
valeurs surlignées en bleu."
        )),
    }
}

/// Bandeau des balises restaurées avec réserve, au-dessus des colonnes.
fn reserved_banner(ui: &mut Ui, st: &DeanonymizeState) {
    if let Some((_, r)) = &st.text_result
        && let Some(line) = reserved_line(r.reserved)
    {
        Banner::info(&line).show(ui);
    }
}

/// Balises de la réponse absentes de la clé, en une phrase : « 1 balise ne
/// figure pas dans la clé : [PERSONNE_99]. L'IA l'a peut-être inventée. »
pub fn unknown_line(unknown: &[String]) -> Option<String> {
    match unknown {
        [] => None,
        [one] => Some(format!(
            "1 balise ne figure pas dans la clé : {one}. L'IA l'a peut-être inventée."
        )),
        tags => Some(format!(
            "{} balises ne figurent pas dans la clé : {}. L'IA les a peut-être inventées.",
            tags.len(),
            tags.join(", ")
        )),
    }
}

/// Bandeau ambre des balises inconnues, au-dessus des colonnes.
fn unknown_banner(ui: &mut Ui, st: &DeanonymizeState) {
    if let Some((_, r)) = &st.text_result
        && let Some(line) = unknown_line(&r.unknown)
    {
        Banner::warning(&line).show(ui);
    }
}

/// Sous les colonnes : balises de la clé absentes de la réponse (les balises
/// inconnues sont dites au-dessus).
fn message(ui: &mut Ui, st: &DeanonymizeState) {
    let Some((_, r)) = &st.text_result else {
        return;
    };
    if !r.unknown.is_empty() {
        return;
    }
    let unused = unused_tags(r);
    if !unused.is_empty() {
        let text = format!(
            "{} : absentes de la réponse. L'IA les a peut-être supprimées ou réécrites.",
            unused.join(", ")
        );
        Banner::info(&text).title("Balises non retrouvées").show(ui);
    }
}

/// Fichiers renvoyés par l'IA : ajout, dossier, restauration, résultats.
fn files_card(ui: &mut Ui, st: &mut DeanonymizeState, fx: &mut Vec<Effect>) {
    let p = palette();
    Card::new().show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = p.space(3);
        control_row(ui, CONTROL_SM, |ui| {
            card_title(ui, Icon::File, "Fichiers renvoyés par l'IA");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add(
                        PillButton::secondary("Ajouter des fichiers")
                            .icon(Icon::Plus)
                            .small(),
                    )
                    .on_hover_text("Ou déposez-les sur la fenêtre")
                    .clicked()
                {
                    fx.push(Effect::PickResponses);
                }
            });
        });
        if st.input_files.is_empty() && st.file_results.is_empty() {
            muted(
                ui,
                "Si l'IA a renvoyé un fichier (Word, Excel, PDF…), déposez-le ici : ses balises \
sont remplacées par les vraies valeurs dans une copie.",
            );
            return;
        }
        let mut remove = None;
        for (i, f) in st.input_files.iter().enumerate() {
            file_row(ui, f, |ui| {
                let label = format!("Retirer {}", f.name);
                if icon_button(ui, Icon::X, &label, p.text_secondary).clicked() {
                    remove = Some(i);
                }
            });
        }
        if let Some(i) = remove {
            st.remove_input_file(i);
        }
        if !st.input_files.is_empty() {
            let dir = st
                .out_dir
                .as_deref()
                .map(|d| d.display().to_string())
                .unwrap_or_default();
            control_row(ui, CONTROL_SM, |ui| {
                let w = (ui.available_width() - 120.0).max(80.0);
                truncated_text(
                    ui,
                    w,
                    CONTROL_SM,
                    RichText::new(format!("Enregistrés dans : {dir}"))
                        .font(font(Weight::Regular, p.text_xs))
                        .color(p.text_secondary),
                );
                if ui.add(PillButton::ghost("Changer").small()).clicked() {
                    fx.push(Effect::PickRestoreDir);
                }
            });
            let label = format!(
                "Restaurer {}",
                count_label(st.input_files.len(), "fichier", "fichiers")
            );
            let go = super::guarded_button(
                ui,
                PillButton::primary(&label).icon(Icon::Undo).small(),
                st.files_blocker(),
            );
            if go.clicked() {
                fx.push(Effect::RestoreFiles);
            }
        }
        let mut folder = None;
        for o in &st.file_results {
            match &o.result {
                Ok((path, r)) => {
                    folder = path.parent().map(|d| d.to_path_buf());
                    let reserved = if r.reserved > 0 {
                        format!(" (dont {} avec réserve)", r.reserved)
                    } else {
                        String::new()
                    };
                    let mut line = format!(
                        "{} : {}{reserved}, enregistré sous « {} »",
                        o.name,
                        count_label(r.restored, "balise restaurée", "balises restaurées"),
                        file_name(path)
                    );
                    if !r.unknown.is_empty() {
                        line.push_str(&format!(
                            " ; {} : {}",
                            count_label(r.unknown.len(), "balise inconnue", "balises inconnues"),
                            r.unknown.join(", ")
                        ));
                    }
                    body(ui, &line);
                }
                Err(msg) => {
                    Banner::error(msg).title(&o.name).show(ui);
                }
            }
        }
        if let Some(dir) = folder
            && ui
                .add(
                    PillButton::ghost("Ouvrir le dossier")
                        .icon(Icon::FolderOpen)
                        .small(),
                )
                .clicked()
        {
            fx.push(Effect::OpenFolder(dir));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::widgets::field::area_line_height;

    #[test]
    fn unknown_tags_in_one_sentence() {
        assert_eq!(unknown_line(&[]), None);
        assert_eq!(
            unknown_line(&["[PERSONNE_99]".to_owned()]).as_deref(),
            Some(
                "1 balise ne figure pas dans la clé : [PERSONNE_99]. L'IA l'a peut-être inventée."
            )
        );
        assert_eq!(
            unknown_line(&["[PERSONNE_99]".to_owned(), "[LIEU_42]".to_owned()]).as_deref(),
            Some(
                "2 balises ne figurent pas dans la clé : [PERSONNE_99], [LIEU_42]. L'IA les a \
peut-être inventées."
            )
        );
    }

    #[test]
    fn reserved_restorations_in_one_sentence() {
        assert_eq!(reserved_line(0), None);
        assert_eq!(
            reserved_line(1).as_deref(),
            Some(
                "1 balise restaurée avec réserve : l'IA a modifié sa forme. Vérifiez la valeur surlignée en bleu."
            )
        );
        assert!(
            reserved_line(3).is_some_and(|l| l.starts_with("3 balises restaurées avec réserve"))
        );
    }

    #[test]
    fn reserved_values_have_their_own_mark_and_hint() {
        let text = "Jean Dupont, [PERSONNE_9] et Globex ; [PERSONNE_9]";
        let restored = [
            RestoredMark {
                range: 0..25,
                reserved: true,
            },
            RestoredMark {
                range: 29..35,
                reserved: false,
            },
        ];
        let marks = restored_marks(text, &restored, &["[PERSONNE_9]".to_owned()]);
        // La balise inconnue gardée dans la liste est couverte par la liste.
        assert_eq!(
            marks,
            vec![
                (0..25, Mark::Reserved),
                (29..35, Mark::Restored),
                (38..50, Mark::Unknown),
            ]
        );
        assert_eq!(
            crate::ui::widgets::field::mark_hint(Mark::Reserved),
            Some("Balise retrouvée sous une forme modifiée par l'IA : vérifiez.")
        );
        assert_eq!(crate::ui::widgets::field::mark_hint(Mark::Restored), None);
    }

    #[test]
    fn columns_fill_the_window_with_at_least_twelve_lines() {
        // 1280 × 800 : contenu sous l'en-tête, la barre du dossier, la barre d'action, au-dessus du pied.
        let h = area_height(560.0);
        assert!(h >= area_height_for_rows(MIN_ROWS));
        assert!(h / area_line_height() >= 12.0, "{h}");
        assert_eq!(area_height(300.0), area_height_for_rows(MIN_ROWS));
        assert!(area_height(1000.0) > h);
    }
}
