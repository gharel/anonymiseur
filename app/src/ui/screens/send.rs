//! Étape « Envoyer » (maquette D). Avant l'écriture : la clé de restauration
//! (comment la rouvrir, puis une ligne « Enregistrée dans… · conservée 12 mois »
//! dont « Modifier » déplie nouvelle clé ou clé reprise, conservation, dossier
//! des clés), ou, sans clé, le verdict et sa confirmation ; une ligne pour le
//! dossier des fichiers. Après l'écriture : les fichiers prêts, le texte à
//! copier pour l'IA, la clé créée, le rappel Ctrl+V, et la fiche d'évaluation,
//! repliée en bas.

use super::{busy_card, card_title, control_row, copy_button, file_tile, truncated_text};
use crate::ui::app::Effect;
use crate::ui::runner::Shared;
use crate::ui::service::{BatchReport, Outcome, RETENTION_CHOICES, file_name};
use crate::ui::shortcuts;
use crate::ui::state::anonymize::{
    AnonymizeState, Busy, ProtectMode, ProtectState, not_remembered, secret_name,
};
use crate::ui::state::bilan;
use crate::ui::state::files::FileFormat;
use crate::ui::state::toasts::count_label;
use crate::ui::theme::{CONTROL_MD, CONTROL_SM, Weight, font, palette, radius};
use crate::ui::widgets::field::mono_font;
use crate::ui::widgets::nav::segmented;
use crate::ui::widgets::{
    Badge, Banner, Card, Checkbox, ChoiceCard, Icon, PillButton, StrengthMeter, TextField, body,
    caption, muted, overline,
};
use anon_core::{AssessSettings, Goal, WarningCode};
use egui::{RichText, Ui};

/// Identifiant du premier champ de mot de passe (focus à l'arrivée sur l'étape).
pub const PASSWORD_FIELD: &str = "mdp";
/// Largeur maximale des champs.
const FIELD_MAX_W: f32 = 420.0;
/// Largeur maximale des champs de la fiche.
const FICHE_FIELD_W: f32 = 560.0;
/// Largeur à partir de laquelle les deux choix de la clé sont côte à côte.
const TWO_CHOICES_MIN_W: f32 = 640.0;
/// Les deux façons de rouvrir la clé plus tard.
const REMEMBER_TITLE: &str = "Retenir sur cet ordinateur";
const REMEMBER_TEXT: &str = "Recommandé. Rien à noter : la clé s’ouvre sur cet ordinateur, \
avec votre compte. Pour ouvrir la clé sur un autre ordinateur, choisissez « Noter la phrase de \
passe ».";
const NOTE_TITLE: &str = "Noter la phrase de passe";
const NOTE_TEXT: &str = "Pour rouvrir la clé sur un autre ordinateur. Sans elle, la réponse de l’IA ne pourra pas être restaurée.";
/// Case qui confirme que la phrase de passe est notée.
pub const NOTED_LABEL: &str = "J’ai noté la phrase de passe";
/// Largeur réservée aux boutons d'une ligne « chemin + Changer ».
const CHANGE_BUTTON_W: f32 = 120.0;
/// Consigne de l'étape, sous l'en-tête.
pub const INSTRUCTION: &str = "Enregistrez les documents masqués, puis collez-les dans votre IA.";
/// Une fois les fichiers enregistrés.
pub const INSTRUCTION_SENT: &str = "Joignez les fichiers ou collez le texte dans votre IA.";
/// Fichiers produits montrés d'office ; au-delà, la liste est repliée.
pub const OUTPUTS_SHOWN: usize = 5;
/// Titres des deux façons d'envoyer, à l'écran Envoyé.
pub const FILES_WAY: &str = "Joindre les fichiers dans votre IA";
pub const TEXT_WAY: &str = "Coller le texte dans votre IA";
/// Boutons du texte pour l'IA : d'un coup, ou en plusieurs parties au-delà de
/// `anon_engine::LONG_TEXT_WORDS` mots.
pub const COPY_TEXT_FOR_AI: &str = "Copier le texte pour l’IA";
pub const COPY_IN_PARTS: &str = "Copier en plusieurs parties";
pub const COPY_NEXT_PART: &str = "Copier la partie suivante";
/// Pastille d'un fichier dont les images masquées ne se restaureront pas.
pub const NOT_RESTORABLE: &str = "Non restaurable";

/// Ce que l'écran doit savoir en plus de l'état des documents.
#[derive(Debug, Clone, PartialEq)]
pub struct SendContext {
    pub goal: Goal,
    /// Réglages de l'évaluation (verdict de l'objectif « Anonymiser définitivement »).
    pub settings: AssessSettings,
    /// Raison pour laquelle le trousseau n'est pas disponible.
    pub keychain: Option<String>,
    /// La session a déjà servi à un envoi : mêmes balises, mêmes personnes.
    pub reused: bool,
    /// Date du jour, `AAAA-MM-JJ` (fin de conservation proposée).
    pub today: String,
    /// Fichiers que l'enregistrement produira : (document, fichier produit).
    pub outputs: Vec<(String, String)>,
    /// Le dossier des clés est fixé par l'organisation.
    pub key_dir_fixed: bool,
    /// Emplacement du registre des traitements, tel qu'on le montre.
    pub register_place: Option<String>,
}

pub fn show(
    ui: &mut Ui,
    st: &mut AnonymizeState,
    ctx: &SendContext,
    progress: &Shared,
    fx: &mut Vec<Effect>,
) {
    match st.busy {
        Some(Busy::Anonymizing) => {
            busy_card(
                ui,
                Busy::Anonymizing.label(),
                &st.document_names(),
                progress,
                fx,
            );
            return;
        }
        Some(Busy::OpeningKey) => {
            busy_card(ui, Busy::OpeningKey.label(), &[], progress, fx);
            return;
        }
        _ => {}
    }
    let saved = st
        .report
        .as_ref()
        .is_some_and(|r| r.fatal.is_none() && r.delivered() > 0);
    super::instruction(ui, if saved { INSTRUCTION_SENT } else { INSTRUCTION });
    match st.report.clone() {
        Some(report) => {
            written(ui, &report, &st.protect, ctx.goal, fx);
            fiche_card(ui, st, ctx, fx);
        }
        None => {
            // Avant l'écriture seulement : après, les fichiers sont partis.
            super::unverified_banner(ui, st, fx);
            protect(ui, st, ctx, fx);
        }
    }
}

/// Avant l'écriture : clé de restauration (ou verdict sans clé), puis une ligne
/// pour le dossier des fichiers. Pas de fiche d'évaluation ici : elle est
/// proposée à l'écran suivant, une fois les fichiers enregistrés.
fn protect(ui: &mut Ui, st: &mut AnonymizeState, ctx: &SendContext, fx: &mut Vec<Effect>) {
    let p = palette();
    Card::new().show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = p.space(4);
        match ctx.goal {
            Goal::Mask => key_form(ui, st, ctx, fx),
            Goal::Anonymize => without_key(ui, st, ctx),
        }
    });
    let dir = st
        .out_dir
        .as_deref()
        .map(|d| d.display().to_string())
        .unwrap_or_else(|| "aucun dossier choisi".to_owned());
    if path_row(
        ui,
        &format!("Fichiers masqués : {dir}"),
        "Changer le dossier des fichiers",
        "Choisir le dossier où enregistrer les fichiers masqués. Un fichier existant n’est \
jamais remplacé.",
    ) {
        fx.push(Effect::PickOutputDir);
    }
    outputs_list(ui, st, &ctx.outputs);
}

/// Fichiers que l'enregistrement produira : « contrat.docx →
/// contrat_masque.docx ». Au-delà de [`OUTPUTS_SHOWN`], la liste est repliée.
fn outputs_list(ui: &mut Ui, st: &mut AnonymizeState, outputs: &[(String, String)]) {
    if outputs.is_empty() {
        return;
    }
    let p = palette();
    let folded = outputs.len() > OUTPUTS_SHOWN;
    let open = !folded || st.protect.outputs_open;
    if folded {
        let (label, icon) = if open {
            (
                "Replier la liste des fichiers produits".to_owned(),
                Icon::ChevronDown,
            )
        } else {
            (
                format!("Afficher les {} fichiers produits", outputs.len()),
                Icon::ChevronRight,
            )
        };
        if ui
            .add(PillButton::ghost(&label).icon(icon).small())
            .clicked()
        {
            st.protect.outputs_open = !open;
        }
    } else {
        overline(ui, "Fichiers produits");
    }
    if !open {
        return;
    }
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = p.space(1);
        for (from, to) in outputs {
            let w = ui.available_width();
            truncated_text(
                ui,
                w,
                20.0,
                RichText::new(format!("{from} → {to}"))
                    .font(font(Weight::Regular, p.text_sm))
                    .color(p.text),
            );
        }
    });
}

/// Texte tronqué (en entier dans l'infobulle) et lien « Changer » ; renvoie
/// vrai au clic. `name` est le nom du lien pour les lecteurs d'écran.
fn path_row(ui: &mut Ui, text: &str, name: &str, hint: &str) -> bool {
    let p = palette();
    control_row(ui, CONTROL_SM, |ui| {
        ui.spacing_mut().item_spacing.x = p.space(3);
        let w = (ui.available_width() - CHANGE_BUTTON_W).max(120.0);
        truncated_text(
            ui,
            w,
            CONTROL_SM,
            RichText::new(text)
                .font(font(Weight::Regular, p.text_sm))
                .color(p.text),
        );
        ui.add(PillButton::ghost("Changer").small().accessible_label(name))
            .on_hover_text(hint)
            .clicked()
    })
}

/// Dossier tel qu'on le dit à voix haute : à partir de « Documents » s'il y est
/// (`Documents/Anonymiseur/Clés`), sinon le chemin entier.
pub fn short_dir(dir: &std::path::Path) -> String {
    let parts: Vec<String> = dir
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    match parts
        .iter()
        .position(|c| c.eq_ignore_ascii_case("Documents"))
    {
        Some(i) => parts.iter().skip(i).cloned().collect::<Vec<_>>().join("/"),
        None => dir.display().to_string(),
    }
}

/// Objectif « Anonymiser définitivement » : aucune clé ; le verdict décide du
/// nom des fichiers, et un envoi sans conclusion d'anonymat se confirme.
fn without_key(ui: &mut Ui, st: &mut AnonymizeState, ctx: &SendContext) {
    card_title(ui, Icon::Lock, "Aucune clé de restauration");
    body(
        ui,
        "Objectif « Anonymiser définitivement » : aucune clé n’est créée. Les balises ne \
pourront jamais être remplacées par les vraies valeurs.",
    );
    let verdict = st.assessment(&ctx.settings).map(|a| {
        (
            a.assessment.is_anonymous(),
            bilan::verdict_line(&a.assessment),
        )
    });
    match verdict {
        None => muted(ui, "Évaluation du dossier en cours…"),
        Some((true, line)) => Banner::success(
            "Les fichiers seront nommés « _anonyme ». Une fois les fichiers enregistrés, vous \
pourrez enregistrer la fiche d’évaluation avec le dossier.",
        )
        .title(&line)
        .show(ui),
        Some((false, line)) => {
            Banner::warning(
                "Corrigez les points restants à l’étape Bilan, ou confirmez l’envoi : les \
fichiers seront alors nommés « _masque_sans_cle ».",
            )
            .title(&line)
            .show(ui);
            let mut confirmed = st.protect.confirmed;
            let r = crate::ui::widgets::checkbox::toggle(
                ui,
                &mut confirmed,
                "Confirmer l’envoi sans correction : fichiers masqués, sans clé",
            );
            if r.changed() {
                st.protect.confirmed = confirmed;
            }
            r
        }
    };
}

fn key_form(ui: &mut Ui, st: &mut AnonymizeState, ctx: &SendContext, fx: &mut Vec<Effect>) {
    card_title(ui, Icon::KeyRound, "Clé de restauration");
    let generated = st.protect.uses_generated();
    muted(
        ui,
        &format!(
            "La clé relie chaque balise à sa vraie valeur. Elle est chiffrée : sans {} {}, la \
restauration est impossible.",
            if generated { "sa" } else { "son" },
            secret_name(generated)
        ),
    );
    // Sans trousseau, retenir est impossible : la phrase se note.
    if ctx.keychain.is_some() {
        st.protect.remember = false;
    }
    if st.protect.mode != ProtectMode::ExistingTable {
        reopen_choice(ui, st, ctx, fx);
        TextField::new(FOLDER_NAME_LABEL, &mut st.protect.folder_name)
            .id_salt("nom-du-dossier")
            .placeholder("Exemple : Contrats du printemps")
            .hint(FOLDER_NAME_HINT)
            .width(ui.available_width().min(FIELD_MAX_W))
            .show(ui);
    }
    // Où la clé est rangée et combien de temps : une ligne, « Modifier » déplie
    // les réglages dans la même carte. Une clé reprise, ou un dossier de clé pas
    // encore choisi, les montrent d'office.
    let forced = st.protect.mode == ProtectMode::ExistingTable || st.key_dir.is_none();
    let open = st.protect.settings_open || forced;
    key_summary(ui, st, open, forced);
    if open {
        key_settings(ui, st, ctx, fx);
    }
    if ctx.reused || st.protect.mode == ProtectMode::ExistingTable {
        Banner::warning(
            "Les mêmes balises désignent les mêmes personnes : l’IA peut relier ces \
conversations. Pour un envoi sans lien avec le précédent, fermez le dossier et ouvrez-en un nouveau.",
        )
        .title("Clé déjà utilisée pour un envoi")
        .show(ui);
    }
    if st.key_beside_outputs() {
        Banner::warning(
            "La clé est dans le dossier des fichiers à envoyer : elle risque de partir avec eux. \
Choisissez un autre dossier.",
        )
        .title("Clé à côté des fichiers")
        .show(ui);
    }
}

/// « Enregistrée dans Documents/Anonymiseur/Clés · conservée 12 mois » et le lien
/// « Modifier » (« Replier » quand les réglages sont dépliés).
fn key_summary(ui: &mut Ui, st: &mut AnonymizeState, open: bool, forced: bool) {
    let p = palette();
    let place = match st.key_dir.as_deref() {
        Some(dir) => format!("Enregistrée dans {}", short_dir(dir)),
        None => "Dossier de la clé à choisir".to_owned(),
    };
    let text = format!("{place} · conservée {} mois", st.protect.keep_months);
    control_row(ui, CONTROL_SM, |ui| {
        ui.spacing_mut().item_spacing.x = p.space(3);
        let w = (ui.available_width() - CHANGE_BUTTON_W).max(120.0);
        let full = st
            .key_dir
            .as_deref()
            .map(|d| format!("{} · {}", d.display(), text))
            .unwrap_or_else(|| text.clone());
        truncated_text(
            ui,
            w,
            CONTROL_SM,
            RichText::new(&text)
                .font(font(Weight::Regular, p.text_sm))
                .color(p.text),
        )
        .on_hover_text(full);
        // Des réglages imposés ne se replient pas.
        if forced {
            return;
        }
        let (label, name) = if open {
            ("Replier", "Replier les réglages de la clé")
        } else {
            ("Modifier", "Modifier les réglages de la clé")
        };
        if ui
            .add(PillButton::ghost(label).small().accessible_label(name))
            .on_hover_text("Nouvelle clé ou clé reprise, durée de conservation, dossier de la clé")
            .clicked()
        {
            st.protect.settings_open = !open;
        }
    });
}

/// Réglages de la clé, dans la carte : nouvelle clé ou clé reprise, durée de
/// conservation, dossier de la clé.
fn key_settings(ui: &mut Ui, st: &mut AnonymizeState, ctx: &SendContext, fx: &mut Vec<Effect>) {
    let mut mode = st.protect.mode;
    segmented(
        ui,
        "Clé de restauration",
        &mut mode,
        &[
            (ProtectMode::NewPassword, "Nouvelle clé"),
            (ProtectMode::ExistingTable, "Reprendre une clé"),
        ],
    );
    if mode != st.protect.mode {
        st.protect.mode = mode;
        st.protect.password.clear();
        st.protect.confirm.clear();
        if mode == ProtectMode::NewPassword {
            st.protect.propose_passphrase();
        } else {
            st.protect.generated = None;
        }
    }
    if st.protect.mode == ProtectMode::ExistingTable {
        let field_w = ui.available_width().min(FIELD_MAX_W);
        existing_key(ui, st, field_w, fx);
        remember_checkbox(ui, st, ctx);
    }
    // Durée de conservation.
    overline(ui, "Conservation de la clé");
    let options: Vec<(u32, String)> = RETENTION_CHOICES
        .iter()
        .map(|m| (*m, format!("{m} mois")))
        .collect();
    let labels: Vec<(u32, &str)> = options.iter().map(|(m, l)| (*m, l.as_str())).collect();
    segmented(
        ui,
        "Durée de conservation de la clé",
        &mut st.protect.keep_months,
        &labels,
    );
    if let Some(until) = anon_vault::retention::add_months(&ctx.today, st.protect.keep_months) {
        caption(
            ui,
            &format!(
                "Jusqu’au {}. Passé cette date, l’étape Réponse vous proposera de la détruire.",
                french_date(&until)
            ),
        );
    }
    // Dossier des clés.
    overline(ui, "Dossier de la clé");
    let dir = st
        .key_dir
        .as_deref()
        .map(|d| d.display().to_string())
        .unwrap_or_else(|| "Aucun dossier choisi".to_owned());
    if ctx.key_dir_fixed {
        body(ui, &dir);
        caption(ui, crate::ui::org::FIXED_BY_ORG);
    } else if path_row(
        ui,
        &dir,
        "Changer le dossier de la clé",
        "Choisir le dossier de la clé de restauration",
    ) {
        fx.push(Effect::PickKeyDir);
    }
    if let Some(name) = st.key_file() {
        caption(ui, &format!("Nom du fichier : {name}"));
    }
}

/// « Comment voulez-vous rouvrir la clé plus tard ? » : deux cartes, puis ce
/// qui va avec le choix. « Retenir sur cet ordinateur » est le choix par
/// défaut : la phrase de passe est rangée dans le trousseau du système, rien à
/// noter. « Noter la phrase de passe » : la phrase s'affiche, et la case
/// « J'ai noté la phrase de passe » est exigée avant de continuer.
fn reopen_choice(ui: &mut Ui, st: &mut AnonymizeState, ctx: &SendContext, fx: &mut Vec<Effect>) {
    let p = palette();
    ui.label(
        RichText::new("Comment voulez-vous rouvrir la clé plus tard ?")
            .font(font(Weight::Semibold, p.text_base))
            .color(p.heading),
    );
    let remember = st.protect.remember && ctx.keychain.is_none();
    match &ctx.keychain {
        None => {
            let remember_card = ChoiceCard::new(REMEMBER_TITLE, REMEMBER_TEXT, remember);
            let note_card = ChoiceCard::new(NOTE_TITLE, NOTE_TEXT, !remember);
            let mut chosen = None;
            if ui.available_width() >= TWO_CHOICES_MIN_W {
                let gap = p.space(4);
                let w = (ui.available_width() - gap) / 2.0;
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    if ui.add(remember_card.width(w)).clicked() {
                        chosen = Some(true);
                    }
                    if ui.add(note_card.width(w)).clicked() {
                        chosen = Some(false);
                    }
                });
            } else {
                if ui.add(remember_card).clicked() {
                    chosen = Some(true);
                }
                if ui.add(note_card).clicked() {
                    chosen = Some(false);
                }
            }
            if let Some(r) = chosen {
                st.protect.choose_remember(r);
            }
        }
        Some(why) => {
            caption(
                ui,
                &format!("Retenir sur cet ordinateur est indisponible : {why}"),
            );
        }
    }
    let field_w = ui.available_width().min(FIELD_MAX_W);
    if !st.protect.uses_generated() {
        own_password(ui, st, field_w);
    } else if remember {
        remembered(ui, st, fx);
    } else {
        to_note(ui, st, fx);
    }
}

/// Phrase de passe en grand, dans un cadre.
fn phrase_frame(ui: &mut Ui, phrase: &str) {
    let p = palette();
    egui::Frame::new()
        .fill(p.sunken)
        .corner_radius(radius(p.radius_md))
        .inner_margin(egui::Margin::symmetric(16, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(
                egui::Label::new(
                    RichText::new(phrase)
                        .font(mono_font())
                        .size(p.text_lg)
                        .color(p.heading),
                )
                .wrap()
                .selectable(false),
            )
            .on_hover_text("Phrase de passe de la clé");
        });
}

/// Bouton « Copier » de la phrase : copie sensible, hors de l'historique.
fn copy_phrase(ui: &mut Ui, phrase: &str, fx: &mut Vec<Effect>) {
    if copy_button(
        ui,
        "copier-phrase",
        PillButton::secondary("Copier").icon(Icon::Copy).small(),
        true,
    )
    .clicked()
    {
        fx.push(Effect::Copy {
            text: phrase.to_owned(),
            toast: "Phrase de passe copiée",
            sensitive: true,
        });
    }
}

/// Phrase retenue sur cet ordinateur : rien à noter ; elle reste consultable.
fn remembered(ui: &mut Ui, st: &mut AnonymizeState, fx: &mut Vec<Effect>) {
    let p = palette();
    if !st.protect.reveal_phrase {
        if ui
            .add(PillButton::ghost("Afficher la phrase de passe").small())
            .clicked()
        {
            st.protect.reveal_phrase = true;
        }
        return;
    }
    phrase_frame(ui, &st.protect.password);
    control_row(ui, CONTROL_SM, |ui| {
        ui.spacing_mut().item_spacing.x = p.space(3);
        copy_phrase(ui, &st.protect.password, fx);
        if ui
            .add(PillButton::ghost("Masquer la phrase de passe").small())
            .clicked()
        {
            st.protect.reveal_phrase = false;
        }
    });
}

/// Phrase à noter : en grand, à copier ou à remplacer, et la case qui confirme
/// qu'elle est notée.
fn to_note(ui: &mut Ui, st: &mut AnonymizeState, fx: &mut Vec<Effect>) {
    let p = palette();
    overline(ui, "Phrase de passe");
    phrase_frame(ui, &st.protect.password);
    control_row(ui, CONTROL_SM, |ui| {
        ui.spacing_mut().item_spacing.x = p.space(3);
        copy_phrase(ui, &st.protect.password, fx);
        if ui
            .add(
                PillButton::ghost("Générer une autre")
                    .icon(Icon::RefreshCw)
                    .small(),
            )
            .clicked()
        {
            st.protect.propose_passphrase();
        }
        if ui
            .add(PillButton::ghost("Choisir votre propre mot de passe").small())
            .clicked()
        {
            st.protect.choose_own();
        }
    });
    let mut noted = st.protect.noted;
    if crate::ui::widgets::checkbox::toggle(ui, &mut noted, NOTED_LABEL).changed() {
        st.protect.noted = noted;
    }
}

/// « Retenir le mot de passe sur cet ordinateur », pour la clé reprise : le
/// choix à deux cartes ne concerne que les nouvelles clés.
fn remember_checkbox(ui: &mut Ui, st: &mut AnonymizeState, ctx: &SendContext) {
    let mut remember = st.protect.remember && ctx.keychain.is_none();
    let r = ui.add(
        Checkbox::new(remember, "Retenir le mot de passe sur cet ordinateur")
            .enabled(ctx.keychain.is_none()),
    );
    if r.clicked() && ctx.keychain.is_none() {
        remember = !remember;
        st.protect.remember = remember;
    }
    match &ctx.keychain {
        Some(why) => caption(ui, &format!("Option indisponible : {why}")),
        None => caption(
            ui,
            "La restauration ne demandera plus le mot de passe sur cet ordinateur.",
        ),
    };
}

/// Mot de passe choisi par l'utilisateur, avec sa force et sa confirmation.
fn own_password(ui: &mut Ui, st: &mut AnonymizeState, field_w: f32) {
    let issue = st.protect.password_issue().map(|i| i.message());
    TextField::password("Mot de passe", &mut st.protect.password)
        .id_salt(PASSWORD_FIELD)
        .required(true)
        .error(issue)
        .width(field_w)
        .show(ui);
    ui.scope(|ui| {
        ui.set_width(field_w);
        ui.add(StrengthMeter::of(&st.protect.password));
    });
    let confirm_issue = st.protect.confirm_issue().map(|i| i.message());
    TextField::password("Confirmation du mot de passe", &mut st.protect.confirm)
        .id_salt("mdp-confirmation")
        .required(true)
        .error(confirm_issue)
        .width(field_w)
        .show(ui);
    if ui
        .add(PillButton::ghost("Utiliser une phrase de passe proposée").small())
        .clicked()
    {
        st.protect.propose_passphrase();
    }
}

/// Clé reprise : mêmes balises, même mot de passe.
fn existing_key(ui: &mut Ui, st: &mut AnonymizeState, field_w: f32, fx: &mut Vec<Effect>) {
    let p = palette();
    muted(
        ui,
        "Les valeurs déjà présentes dans cette clé gardent leurs balises. Une nouvelle clé, \
complétée, est enregistrée avec le même mot de passe.",
    );
    match &st.protect.existing {
        Some(t) => {
            ui.horizontal(|ui| {
                ui.add(Badge::brand("Ouverte"));
                body(
                    ui,
                    &format!(
                        "{} : {}",
                        t.name,
                        count_label(t.entries, "valeur", "valeurs")
                    ),
                );
            });
        }
        None => {
            let name = st
                .protect
                .existing_path
                .as_deref()
                .map(file_name)
                .unwrap_or_else(|| "Aucune clé choisie".to_owned());
            control_row(ui, CONTROL_SM, |ui| {
                ui.spacing_mut().item_spacing.x = p.space(3);
                if ui
                    .add(
                        PillButton::secondary("Choisir la clé")
                            .icon(Icon::FolderOpen)
                            .small(),
                    )
                    .clicked()
                {
                    fx.push(Effect::PickExistingMap);
                }
                body(ui, &name);
            });
            let error = st.protect.existing_error.as_deref();
            TextField::password("Mot de passe de la clé", &mut st.protect.password)
                .id_salt("mdp-reprise")
                .error(error)
                .width(field_w)
                .show(ui);
            let ready = st.protect.existing_path.is_some() && !st.protect.password.is_empty();
            if ui
                .add(
                    PillButton::primary("Ouvrir la clé")
                        .icon(Icon::LockOpen)
                        .enabled(ready)
                        .small(),
                )
                .clicked()
            {
                fx.push(Effect::OpenExistingMap);
            }
        }
    }
}

/// `AAAA-MM-JJ` → `JJ/MM/AAAA`.
pub fn french_date(date: &str) -> String {
    match date.split('-').collect::<Vec<_>>().as_slice() {
        [y, m, d] => format!("{d}/{m}/{y}"),
        _ => date.to_owned(),
    }
}

/// Titre, replié, de la fiche d'évaluation (à l'écran Envoyé).
pub const FICHE_TITLE: &str =
    "Pour votre délégué à la protection des données : fiche d’évaluation (facultatif)";

/// Fiche d'évaluation : repliée par défaut ; dépliée, champs facultatifs et
/// enregistrement (Markdown ou PDF).
fn fiche_card(ui: &mut Ui, st: &mut AnonymizeState, ctx: &SendContext, fx: &mut Vec<Effect>) {
    let p = palette();
    let ready = st.assessment(&ctx.settings).is_some();
    Card::new().show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = p.space(3);
        let open = st.bilan.fiche_open;
        let icon = if open {
            Icon::ChevronDown
        } else {
            Icon::ChevronRight
        };
        if ui
            .add(PillButton::ghost(FICHE_TITLE).icon(icon).small())
            .on_hover_text("Garde la trace de l’évaluation, à conserver avec le dossier")
            .clicked()
        {
            st.bilan.fiche_open = !open;
        }
        if !open {
            return;
        }
        muted(
            ui,
            "Elle garde la trace de l’évaluation : balises, catégories et nombres, jamais une \
valeur. Conservez-la avec le dossier. Les champs sont facultatifs.",
        );
        let w = ui.available_width().min(FICHE_FIELD_W);
        let organization_fixed = st.bilan.organization_fixed;
        let f = &mut st.bilan.fiche;
        if organization_fixed {
            control_row(ui, CONTROL_SM, |ui| {
                ui.spacing_mut().item_spacing.x = p.space(3);
                body(ui, &format!("Organisation : {}", f.organization));
                caption(ui, crate::ui::org::FIXED_BY_ORG);
            });
        } else {
            TextField::new("Organisation", &mut f.organization)
                .id_salt("fiche-organisation")
                .width(w)
                .show(ui);
        }
        TextField::new("Base légale", &mut f.legal_basis)
            .id_salt("fiche-base-legale")
            .placeholder("Exemple : intérêt légitime, mission d’intérêt public")
            .width(w)
            .show(ui);
        TextField::new("Finalité", &mut f.purpose)
            .id_salt("fiche-finalite")
            .width(w)
            .show(ui);
        crate::ui::widgets::checkbox::toggle(ui, &mut f.remember, REMEMBER_FICHE);
        TextField::new("Risques acceptés", &mut f.accepted_risks)
            .id_salt("fiche-risques")
            .width(w)
            .show(ui);
        TextField::new(
            "Justification des risques acceptés",
            &mut f.risks_justification,
        )
        .id_salt("fiche-justification")
        .width(w)
        .show(ui);
        crate::ui::widgets::checkbox::toggle(
            ui,
            &mut f.with_file_names,
            "Inclure le nom des fichiers",
        );
        caption(
            ui,
            "L’empreinte SHA-256 de chaque fichier produit y figure toujours : elle prouve qu’un fichier est bien celui qui a été évalué.",
        );
        control_row(ui, CONTROL_SM, |ui| {
            ui.spacing_mut().item_spacing.x = p.space(3);
            let go = super::guarded_button(
                ui,
                PillButton::secondary("Enregistrer la fiche")
                    .icon(Icon::Download)
                    .small(),
                (!ready).then_some("Patientez : l’évaluation du dossier est en cours."),
            );
            if go.clicked() {
                fx.push(Effect::SaveFiche);
            }
            caption(
                ui,
                "Markdown ou PDF, selon le format choisi ; proposée à côté des fichiers produits.",
            );
        });
        register_row(ui, st, ctx, fx);
        reminder_row(ui, ctx, fx);
    });
}

/// Case du modèle de fiche.
pub const REMEMBER_FICHE: &str = "Retenir ces valeurs pour les prochaines fiches";
/// Case et boutons du registre des traitements.
pub const REGISTER_LABEL: &str = "Tenir un registre des traitements sur cet ordinateur";
pub const OPEN_REGISTER: &str = "Ouvrir le registre";
/// Bouton du rappel de réévaluation.
pub const ADD_REMINDER: &str = "Ajouter un rappel à mon agenda";

/// Registre des traitements : la case (retenue dans les préférences), puis,
/// cochée, son emplacement avec « Changer » et « Ouvrir le registre ».
fn register_row(ui: &mut Ui, st: &mut AnonymizeState, ctx: &SendContext, fx: &mut Vec<Effect>) {
    let p = palette();
    crate::ui::widgets::checkbox::toggle(ui, &mut st.bilan.fiche.register, REGISTER_LABEL);
    if !st.bilan.fiche.register {
        return;
    }
    caption(
        ui,
        "Une ligne par fiche enregistrée : date, objectif, destinataire, verdict, nombre de documents, nombre minimal de personnes pareilles, version de l’outil et empreinte de la fiche. Aucun nom de fichier, aucune valeur.",
    );
    let place = ctx
        .register_place
        .clone()
        .unwrap_or_else(|| "emplacement à choisir".to_owned());
    control_row(ui, CONTROL_SM, |ui| {
        ui.spacing_mut().item_spacing.x = p.space(3);
        let w = (ui.available_width() - 2.0 * CHANGE_BUTTON_W - p.space(3)).max(120.0);
        truncated_text(
            ui,
            w,
            CONTROL_SM,
            RichText::new(format!("Registre : {place}"))
                .font(font(Weight::Regular, p.text_sm))
                .color(p.text),
        );
        if ui
            .add(
                PillButton::ghost("Changer")
                    .small()
                    .accessible_label("Changer l’emplacement du registre"),
            )
            .on_hover_text("Choisir le dossier du registre des traitements")
            .clicked()
        {
            fx.push(Effect::PickRegisterDir);
        }
        if ui
            .add(
                PillButton::ghost(OPEN_REGISTER)
                    .icon(Icon::FolderOpen)
                    .small(),
            )
            .on_hover_text("Ouvre le dossier du registre")
            .clicked()
        {
            fx.push(Effect::OpenRegister);
        }
    });
}

/// « Ajouter un rappel à mon agenda » : un fichier `.ics` à la date de
/// réévaluation conseillée.
fn reminder_row(ui: &mut Ui, ctx: &SendContext, fx: &mut Vec<Effect>) {
    let p = palette();
    control_row(ui, CONTROL_SM, |ui| {
        ui.spacing_mut().item_spacing.x = p.space(3);
        if ui
            .add(
                PillButton::secondary(ADD_REMINDER)
                    .icon(Icon::Clock)
                    .small(),
            )
            .on_hover_text("Enregistre un rappel à ouvrir dans votre agenda (fichier .ics)")
            .clicked()
        {
            fx.push(Effect::SaveReminder);
        }
        if let Some(due) = anon_engine::reassessment_date(&ctx.today) {
            caption(
                ui,
                &format!("Réévaluation conseillée le {}.", french_date(&due)),
            );
        }
    });
}

/// Champ facultatif de la carte de la clé et son conseil.
pub const FOLDER_NAME_LABEL: &str = "Nom de ce dossier (facultatif)";
pub const FOLDER_NAME_HINT: &str = "Pour retrouver la clé dans « Mes clés ». Pas de nom de \
personne : ce nom se lit dans celui du fichier de la clé.";

/// Sous « Coller le texte dans votre IA » : rien n'est copié avant le clic.
pub const TEXT_WAY_HELP: &str = "Copiez le texte masqué, puis collez-le dans la conversation.";

/// Après l'écriture : fichiers prêts, deux façons d'envoyer, clé créée.
fn written(
    ui: &mut Ui,
    report: &BatchReport,
    protect: &ProtectState,
    goal: Goal,
    fx: &mut Vec<Effect>,
) {
    let p = palette();
    let generated = protect.sent_generated;
    let delivered = report.delivered();
    let total = report.files.len();
    if let Some(fatal) = &report.fatal {
        Banner::error(fatal).title("Aucun fichier écrit").show(ui);
    } else {
        let mut text = if delivered == total {
            let files = if total == 1 {
                "le fichier".to_owned()
            } else {
                format!("les {total} fichiers")
            };
            format!("Vérification finale réussie : aucune valeur masquée ne subsiste dans {files}.")
        } else {
            format!(
                "{} sur {total} : les autres n’ont pas passé la vérification finale ou n’ont pas été traités.",
                count_label(delivered, "fichier prêt", "fichiers prêts")
            )
        };
        if report.cancelled {
            text.push_str(" Traitement annulé : les fichiers restants n’ont pas été traités.");
        }
        let banner = if delivered == total {
            Banner::success(&text)
        } else {
            Banner::warning(&text)
        };
        banner.title("Prêt à envoyer").show(ui);
    }
    if delivered > 0 {
        ui.columns(2, |cols| {
            if let [a, b] = cols {
                way(
                    a,
                    Icon::FolderOpen,
                    FILES_WAY,
                    "Les fichiers masqués sont enregistrés dans un dossier. Joignez-les à votre \
conversation avec l’IA, avec la phrase qui lui demande de recopier les balises.",
                    |ui| {
                        if ui
                            .add(PillButton::primary("Ouvrir le dossier des fichiers").small())
                            .clicked()
                        {
                            fx.push(Effect::OpenFolder(report.out_dir.clone()));
                        }
                        if copy_button(
                            ui,
                            "copier-phrase-a-joindre",
                            PillButton::ghost(crate::ui::state::palette::COPY_INSTRUCTION)
                                .icon(Icon::Copy)
                                .small(),
                            true,
                        )
                        .on_hover_text(
                            "Les mots entre crochets, comme [PERSONNE_1], remplacent des données \
personnelles : la phrase demande à l’IA de les recopier tels quels.",
                        )
                        .clicked()
                        {
                            fx.push(Effect::Copy {
                                text: anon_engine::ai_instruction().to_owned(),
                                toast: crate::ui::state::palette::INSTRUCTION_COPIED,
                                sensitive: false,
                            });
                        }
                    },
                );
                way(b, Icon::Clipboard, TEXT_WAY, TEXT_WAY_HELP, |ui| {
                    let ai = report.ai_text.as_ref();
                    let split = ai.is_some_and(anon_engine::AiText::is_split);
                    let action = if split {
                        COPY_IN_PARTS
                    } else {
                        COPY_TEXT_FOR_AI
                    };
                    let copying_parts = ai
                        .is_some_and(|a| report.ai_parts_copied.is_some_and(|n| n < a.parts.len()));
                    // Le nombre de mots, sur le bouton : « environ 1 200 mots ».
                    let label = match ai {
                        Some(a) => format!("{action} ({})", anon_engine::approx_words(a.words)),
                        None => action.to_owned(),
                    };
                    if copy_button(
                        ui,
                        "copier-texte-pour-l-ia",
                        // Une fois la première partie copiée, le bouton plein
                        // est celui de la partie suivante.
                        if copying_parts {
                            PillButton::secondary(&label).small()
                        } else {
                            PillButton::primary(&label).icon(Icon::Copy).small()
                        },
                        true,
                    )
                    .clicked()
                    {
                        fx.push(Effect::CopyTextForAi);
                    }
                    if let (Some(a), Some(copied)) = (ai, report.ai_parts_copied) {
                        let total = a.parts.len();
                        caption(ui, &format!("Partie {copied} sur {total} copiée."));
                        // Sans « Copié » passager : la ligne au-dessus dit déjà
                        // quelle partie est copiée, et le bouton sert aussitôt.
                        if copied < total
                            && ui
                                .add(PillButton::primary(COPY_NEXT_PART).icon(Icon::Copy).small())
                                .clicked()
                        {
                            fx.push(Effect::CopyNextAiPart);
                        }
                    }
                    let explained = match ai.filter(|_| split) {
                        Some(a) => format!(
                            "Texte long : chaque partie commence par la phrase pour l’IA \
et par sa place (Partie 1 sur {}). Collez-les dans l’ordre.",
                            a.parts.len()
                        ),
                        None => "Une phrase est ajoutée au début pour que l’IA recopie les \
mots entre crochets."
                            .to_owned(),
                    };
                    caption(ui, &explained);
                    if ui
                        .add(
                            PillButton::ghost(crate::ui::app::COPY_PREVIEW_LINK)
                                .icon(Icon::Eye)
                                .small(),
                        )
                        .on_hover_text("Lecture seule : rien n’est copié ni enregistré")
                        .clicked()
                    {
                        fx.push(Effect::ShowCopyText);
                    }
                });
            }
        });
        if report.map_path.is_some() {
            muted(
                ui,
                &format!(
                    "Quand l’IA a répondu : copiez sa réponse, puis revenez ici ({}).",
                    shortcuts::PASTE.label()
                ),
            );
        }
    }
    Card::new().show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for f in &report.files {
            file_line(ui, &f.name, &f.outcome, fx);
        }
    });
    Card::new().show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = p.space(2);
        card_title(ui, Icon::KeyRound, "Clé de restauration");
        match (&report.map_path, goal) {
            (Some(map), _) => {
                body(ui, &file_name(map));
                if let Some(dir) = map.parent() {
                    caption(ui, &format!("Dans {}", dir.display()));
                }
                if let Some(until) = &report.keep_until {
                    muted(ui, &format!("À conserver jusqu’au {}.", french_date(until)));
                }
                match &report.remembered {
                    Some(Ok(())) => {
                        muted(
                            ui,
                            if generated {
                                "Phrase de passe retenue sur cet ordinateur."
                            } else {
                                "Mot de passe retenu sur cet ordinateur."
                            },
                        );
                    }
                    Some(Err(_)) => {
                        let what = not_remembered(generated);
                        let pronoun = if generated { "la" } else { "le" };
                        muted(ui, &format!("{what} : notez-{pronoun}."));
                        // Rien d'autre ne la montrera : elle s'affiche ici.
                        if let Some(phrase) = &protect.to_write_down {
                            phrase_frame(ui, phrase);
                            copy_phrase(ui, phrase, fx);
                        }
                    }
                    None => {
                        muted(
                            ui,
                            &format!(
                                "Ouverte jusqu’à la fermeture de l’application : la réponse se \
restaure sans redemander {} {}.",
                                if generated { "la" } else { "le" },
                                secret_name(generated)
                            ),
                        );
                    }
                };
            }
            (None, Goal::Anonymize) => {
                muted(ui, "Aucune clé créée : aucun retour possible.");
            }
            (None, Goal::Mask) => {
                muted(ui, "Aucune clé écrite : aucun fichier n’a été livré.");
            }
        }
    });
}

/// Message d'un fichier dont les images masquées ne se restaureront pas :
/// « carte-visite.png ne pourra pas être restaurée : gardez l'original. Le
/// fichier masqué, lui, est protégé. »
pub fn not_restorable_line(name: &str, format: FileFormat) -> String {
    let what = if format == FileFormat::Image {
        format!("{name} ne pourra pas être restaurée")
    } else {
        format!("Les images masquées de {name} ne pourront pas être restaurées")
    };
    format!("{what} : gardez l’original. Le fichier masqué, lui, est protégé.")
}

/// Une façon d'envoyer : titre, explication, bouton.
fn way(ui: &mut Ui, icon: Icon, title: &str, text: &str, action: impl FnOnce(&mut Ui)) {
    let p = palette();
    Card::new().show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = p.space(2);
        card_title(ui, icon, title);
        muted(ui, text);
        action(ui);
    });
}

/// Ligne d'un fichier du lot : nom produit, état, avertissements.
fn file_line(ui: &mut Ui, name: &str, outcome: &Outcome, fx: &mut Vec<Effect>) {
    let p = palette();
    let format = FileFormat::from_path(std::path::Path::new(name));
    let unrestorable = matches!(outcome, Outcome::Written { warnings, .. }
        if warnings.iter().any(|w| w.code == WarningCode::ImageNotRestorable));
    control_row(ui, CONTROL_MD + 8.0, |ui| {
        ui.spacing_mut().item_spacing.x = p.space(3);
        file_tile(ui, format);
        let shown = match outcome {
            Outcome::Written { path, .. } => file_name(path),
            _ => name.to_owned(),
        };
        let w = (ui.available_width() - if unrestorable { 380.0 } else { 240.0 }).max(120.0);
        truncated_text(
            ui,
            w,
            CONTROL_MD,
            RichText::new(shown)
                .font(font(Weight::Semibold, p.text_sm))
                .color(p.heading),
        );
        if unrestorable {
            ui.add(Badge::warning(NOT_RESTORABLE).small())
                .on_hover_text(
                    "Les images masquées de ce fichier ne reviendront pas à la restauration",
                );
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let (icon, ink, text) = match outcome {
                Outcome::Written { replacements, .. } => (
                    Icon::CircleCheck,
                    p.accent,
                    count_label(*replacements, "remplacement", "remplacements"),
                ),
                Outcome::Leak { .. } => (
                    Icon::CircleX,
                    p.error,
                    "Non livré : vérification finale".to_owned(),
                ),
                Outcome::Failed(_) => (Icon::CircleX, p.error, "Non traité".to_owned()),
                Outcome::Cancelled => (Icon::Clock, p.text_secondary, "Annulé".to_owned()),
            };
            ui.label(
                RichText::new(text)
                    .font(font(Weight::Semibold, p.text_xs))
                    .color(ink),
            );
            icon.show(ui, ink, 16.0);
        });
    });
    match outcome {
        Outcome::Written { warnings, .. } => {
            if unrestorable {
                Banner::warning(&not_restorable_line(name, format)).show(ui);
            }
            for w in warnings
                .iter()
                .filter(|w| w.code != WarningCode::ImageNotRestorable)
            {
                caption(ui, &format!("{} : {}", w.part, w.detail));
            }
        }
        Outcome::Leak { tags, parts } => {
            let text = format!(
                "Après réécriture, {} restent lisibles ({}). Le fichier n’a pas été enregistré. \
Vous pouvez enregistrer son texte masqué, sans mise en forme.",
                tags.join(", "),
                parts.join(", ")
            );
            Banner::error(&text)
                .title("Vérification finale : fichier bloqué")
                .show(ui);
            if ui
                .add(
                    PillButton::secondary("Enregistrer le texte masqué (.md)")
                        .icon(Icon::Download)
                        .small(),
                )
                .clicked()
            {
                fx.push(Effect::ExportText(name.to_owned()));
            }
        }
        Outcome::Failed(msg) => {
            caption(ui, msg);
        }
        Outcome::Cancelled => {}
    }
}
