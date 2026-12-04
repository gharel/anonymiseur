//! Étape « Bilan » (maquette C) : le verdict d'abord, puis les trois
//! vérifications (le terme du CEPD est dans l'infobulle), un point par
//! correction avec la correction conseillée (« Appliquer », « Autre »),
//! « Tout corriger », ce que l'IA pourrait deviner, et les questions de contexte
//! (repliées, facultatives). Le destinataire se choisit dans la puce de
//! l'en-tête : le sous-titre le rappelle, avec « Changer ». L'évaluation vient
//! du fil de travail ; chaque correction s'annule par Ctrl+Z.

use super::{busy_card, card_title, control_row};
use crate::ui::app::Effect;
use crate::ui::runner::Shared;
use crate::ui::state::anonymize::{AnonymizeState, Busy};
use crate::ui::state::bilan::{
    self, Assessed, BilanState, ChangeList, ClueRows, DetailPart, QUESTIONS, SubjectView,
    answer_label, answer_mut,
};
use crate::ui::state::workspace::Workspace;
use crate::ui::theme::{CONTROL_MD, CONTROL_SM, Weight, font, palette};
use crate::ui::widgets::nav::segmented;
use crate::ui::widgets::{
    Badge, Banner, BannerKind, Card, Icon, PillButton, ProgressBar, TextField, body, caption,
    heading, muted,
};
use anon_core::{AssessSettings, Criterion, Fix, Verdict};
use egui::{RichText, Ui};

/// Largeur minimale d'une colonne du tableau des lignes concernées.
const ROWS_COL_MIN_W: f32 = 96.0;
/// Largeur du nom d'une vérification (« Relier à d'autres fichiers »).
const CRITERION_W: f32 = 200.0;
/// Sous-titre de l'écran, avant le destinataire.
const SUBTITLE: &str = "Pour ce destinataire, l'outil vérifie si l'on peut reconnaître quelqu'un, le relier à d'autres fichiers ou deviner une information sur une personne.";
/// Largeur de la colonne des questions de contexte.
const QUESTION_W: f32 = 400.0;
/// Réglage de la taille de groupe minimale (`AssessSettings.k_min`), et son
/// explication. « Groupe » est un mot réservé aux infobulles et à la fiche
/// (test de vocabulaire du lot 3) : le libellé dit « personnes pareilles »,
/// comme les phrases du Bilan (« il en faut au moins 5 pareilles »).
pub const GROUP_SIZE_LABEL: &str = "Nombre minimal de personnes pareilles";
/// Infobulle du réglage : le terme technique y a sa place.
const GROUP_SIZE_TIP: &str =
    "Taille de groupe minimale (k-anonymat) : 5 est la valeur recommandée.";
const GROUP_SIZE_HINT: &str = "Une combinaison d'indices doit concerner au moins ce nombre de \
personnes pour que personne ne soit reconnaissable.";

pub fn show(
    ui: &mut Ui,
    st: &mut AnonymizeState,
    workspace: &Workspace,
    settings: &AssessSettings,
    progress: &Shared,
    fx: &mut Vec<Effect>,
) {
    let p = palette();
    title(ui, workspace, fx);
    if st.busy == Some(Busy::Fixing) {
        busy_card(ui, Busy::Fixing.label(), &[], progress, fx);
        return;
    }
    super::unverified_banner(ui, st, fx);
    let current = st.assessment(settings).is_some();
    let Some(assessed) = st.bilan.latest.clone() else {
        Card::new().show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = p.space(3);
            ui.add(ProgressBar::new(0.0, "Évaluation du dossier en cours"));
            muted(ui, "Le bilan s'affiche dès que l'évaluation est terminée.");
        });
        context_card(ui, st);
        return;
    };
    let a = &assessed.assessment;
    let kind = match a.verdict {
        Verdict::Anonymous => BannerKind::Success,
        Verdict::Reidentifiable { .. } => BannerKind::Warning,
        Verdict::Inconclusive => BannerKind::Info,
    };
    let line = bilan::verdict_line(a);
    let generalized = st.generalized_count() > 0;
    let fixes_left = bilan::fixes_left(a);
    let mut note = bilan::verdict_note_for(workspace.goal, a, fixes_left, generalized);
    // « Continuer sans corriger », dans la barre du bas : ce qu'il laisse.
    if fixes_left && let Some(c) = bilan::skip_consequence(a) {
        note.push_str(&format!(" Continuer sans corriger : {}", lower_first(&c)));
    }
    Banner::new(kind, &note).title(&line).show(ui);
    if !current {
        caption(
            ui,
            "Mise à jour de l'évaluation après vos dernières décisions…",
        );
    }
    criteria_card(ui, &assessed);
    let subjects = bilan::subjects(st, &assessed);
    if !subjects.is_empty() {
        // Sous une correction qui rend moins précis : un exemple, et ce qui ne
        // reviendra pas dans la réponse.
        let notes: Vec<Option<String>> = subjects
            .iter()
            .map(|s| {
                s.fixes
                    .first()
                    .and_then(|(fix, _)| bilan::fix_note(st, fix, workspace.goal))
            })
            .collect();
        fixes_card(ui, &mut st.bilan, &subjects, &notes, current, fx);
    }
    guesses_card(ui, st, &assessed);
    context_card(ui, st);
}

/// Titre, et sous-titre qui finit par le destinataire (« Changer » ouvre la
/// puce de l'en-tête, où il se choisit).
fn title(ui: &mut Ui, workspace: &Workspace, fx: &mut Vec<Effect>) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        heading(ui, "Bilan avant envoi");
        muted(ui, SUBTITLE);
        // Le sous-titre finit par le destinataire, avec « Changer » à côté.
        control_row(ui, CONTROL_SM, |ui| {
            ui.spacing_mut().item_spacing.x = palette().space(2);
            muted(
                ui,
                &format!("Destinataire : {}", workspace.recipient.label()),
            );
            if ui
                .add(
                    PillButton::ghost("Changer")
                        .small()
                        .accessible_label("Changer le destinataire"),
                )
                .on_hover_text("Choisir un autre destinataire")
                .clicked()
            {
                fx.push(Effect::OpenContextPanel);
            }
        });
    });
}

/// Les trois vérifications, une ligne chacune.
fn criteria_card(ui: &mut Ui, assessed: &Assessed) {
    let p = palette();
    let a = &assessed.assessment;
    Card::new().show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = p.space(2);
        card_title(ui, Icon::ShieldCheck, "Trois vérifications");
        for c in Criterion::ALL {
            control_row(ui, CONTROL_SM, |ui| {
                ui.spacing_mut().item_spacing.x = p.space(3);
                ui.allocate_ui_with_layout(
                    egui::vec2(CRITERION_W, CONTROL_SM),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.label(
                            RichText::new(bilan::criterion_question(c))
                                .font(font(Weight::Semibold, p.text_sm))
                                .color(p.heading),
                        )
                        .on_hover_text(bilan::criterion_hint(c));
                    },
                );
                let failing = a.summary(c).1 > 0;
                let (icon, ink) = if failing {
                    (Icon::TriangleAlert, p.error)
                } else {
                    (Icon::CircleCheck, p.accent)
                };
                icon.show(ui, ink, 16.0);
                body(ui, &bilan::criterion_line(a, c));
            });
        }
    });
}

/// Un sujet par échec, sa correction conseillée, puis « Tout corriger ».
fn fixes_card(
    ui: &mut Ui,
    bilan: &mut BilanState,
    subjects: &[SubjectView],
    notes: &[Option<String>],
    current: bool,
    fx: &mut Vec<Effect>,
) {
    let p = palette();
    let stale = (!current).then_some("Patientez : l'évaluation est en cours de mise à jour.");
    Card::new().show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = p.space(3);
        card_title(ui, Icon::TriangleAlert, "À corriger");
        for (i, s) in subjects.iter().enumerate() {
            if i > 0 {
                ui.separator();
            }
            let note = notes.get(i).and_then(Option::as_deref);
            subject(ui, bilan, i, s, note, stale, fx);
        }
    });
}

/// Un sujet : nom, critères en échec, raisons, indices, lignes concernées
/// (repliées), corrections ; sous la correction conseillée, `note` (exemple
/// d'une valeur rendue moins précise) et ses changements (repliés).
fn subject(
    ui: &mut Ui,
    bilan: &mut BilanState,
    index: usize,
    s: &SubjectView,
    note: Option<&str>,
    stale: Option<&str>,
    fx: &mut Vec<Effect>,
) {
    let p = palette();
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = p.space(1);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = p.space(2);
            ui.label(
                RichText::new(&s.label)
                    .font(font(Weight::Semibold, p.text_sm))
                    .color(p.heading),
            );
            for c in &s.criteria {
                ui.add(Badge::error(bilan::criterion_badge(*c)).small());
            }
        });
        for r in &s.reasons {
            body(ui, r);
        }
        if let Some(c) = &s.clues {
            muted(ui, c);
        }
        if let Some(g) = &s.group {
            muted(ui, g);
        }
        if let Some(rows) = &s.rows {
            let label = bilan::rows_toggle_label(rows.total);
            let open = detail_toggle(ui, bilan, &s.subject, DetailPart::Rows, &label, index);
            if open {
                rows_table(ui, rows, index);
            }
        }
        let Some(((first, first_label), others)) = s.fixes.split_first() else {
            muted(
                ui,
                "Aucune correction automatique : revenez à l'étape Vérifier.",
            );
            return;
        };
        control_row(ui, CONTROL_SM, |ui| {
            ui.spacing_mut().item_spacing.x = p.space(2);
            let w = (ui.available_width() - 220.0).max(160.0);
            super::truncated_text(
                ui,
                w,
                CONTROL_SM,
                RichText::new(format!("Correction : {first_label}"))
                    .font(font(Weight::Medium, p.text_sm))
                    .color(p.text),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = p.space(2);
                if !others.is_empty() {
                    let name = format!("Autres corrections, point {}", index + 1);
                    let r = super::guarded_button(
                        ui,
                        PillButton::ghost("Autre")
                            .icon(Icon::ChevronDown)
                            .small()
                            .accessible_label(&name),
                        stale,
                    );
                    if let Some(fix) = other_fixes_menu(&r, others) {
                        fx.push(Effect::ApplyFix(fix));
                    }
                }
                let name = format!("Appliquer : {first_label}");
                let apply = super::guarded_button(
                    ui,
                    PillButton::secondary("Appliquer")
                        .small()
                        .accessible_label(&name),
                    stale,
                );
                if apply.clicked() {
                    fx.push(Effect::ApplyFix(first.clone()));
                }
            });
        });
        if let Some(note) = note {
            muted(ui, note);
        }
        // Les changements de la correction conseillée.
        if let Some(Some(list)) = s.changes.first() {
            let label = bilan::changes_toggle_label(list);
            let open = detail_toggle(ui, bilan, &s.subject, DetailPart::Changes(0), &label, index);
            if open {
                changes_list(ui, list, index);
            }
        }
    });
}

/// Bouton qui déplie ou replie un détail ; renvoie vrai s'il est déplié.
fn detail_toggle(
    ui: &mut Ui,
    bilan: &mut BilanState,
    subject: &anon_core::SubjectRef,
    part: DetailPart,
    label: &str,
    index: usize,
) -> bool {
    let open = bilan.detail_open(subject, part);
    let icon = if open {
        Icon::ChevronDown
    } else {
        Icon::ChevronRight
    };
    let name = format!("{label}, point {}", index + 1);
    if ui
        .add(
            PillButton::ghost(label)
                .icon(icon)
                .small()
                .accessible_label(&name),
        )
        .clicked()
    {
        bilan.toggle_detail(subject, part);
    }
    open
}

/// Petit tableau des lignes concernées : le nombre de lignes de chaque
/// combinaison d'indices et la valeur lisible de chaque indice. Les valeurs
/// ne s'affichent qu'ici, à l'écran.
fn rows_table(ui: &mut Ui, rows: &ClueRows, index: usize) {
    let p = palette();
    ui.indent(("lignes-concernees", index), |ui| {
        let cols = rows.headers.len() + 1;
        let gap = p.space(4);
        let w = ((ui.available_width() - gap * cols as f32) / cols as f32).max(60.0);
        egui::Grid::new(("lignes-concernees-grille", index))
            .num_columns(cols)
            .spacing(egui::vec2(gap, p.space(1)))
            .min_col_width(ROWS_COL_MIN_W)
            .max_col_width(w.max(ROWS_COL_MIN_W))
            .striped(true)
            .show(ui, |ui| {
                let head = |ui: &mut Ui, t: &str| {
                    ui.add(
                        egui::Label::new(
                            RichText::new(t)
                                .font(font(Weight::Semibold, p.text_xs))
                                .color(p.text_secondary),
                        )
                        .truncate(),
                    );
                };
                head(ui, "Lignes");
                for h in &rows.headers {
                    head(ui, h);
                }
                ui.end_row();
                for r in &rows.rows {
                    let lines = crate::ui::state::toasts::count_label(r.lines, "ligne", "lignes");
                    for text in std::iter::once(&lines).chain(&r.cells) {
                        ui.add(
                            egui::Label::new(
                                RichText::new(text)
                                    .font(font(Weight::Regular, p.text_sm))
                                    .color(p.text),
                            )
                            .truncate(),
                        );
                    }
                    ui.end_row();
                }
            });
        if rows.hidden > 0 {
            caption(ui, &bilan::more_rows_line(rows.hidden));
        }
    });
}

/// Liste des changements d'une correction : tous, « valeur → nouvelle forme »,
/// sous un petit sous-titre par type d'indice. Au-delà de 20 lignes, chaque
/// type se répartit sur deux colonnes si la largeur le permet (une seule à la
/// largeur minimale de la fenêtre).
fn changes_list(ui: &mut Ui, list: &ChangeList, index: usize) {
    let p = palette();
    ui.indent(("changements", index), |ui| {
        ui.spacing_mut().item_spacing.y = p.space(1);
        let gap = CHANGES_GAP;
        let columns = bilan::change_columns(list.lines(), ui.available_width(), gap);
        for (g, group) in list.groups.iter().enumerate() {
            if g > 0 {
                ui.add_space(p.space(2));
            }
            ui.label(
                RichText::new(&group.label)
                    .font(font(Weight::Semibold, p.text_xs))
                    .color(p.text_secondary),
            );
            if columns < 2 {
                for change in &group.changes {
                    change_line(ui, change);
                }
                continue;
            }
            let first = bilan::first_column_len(group.changes.len(), columns);
            let w = ((ui.available_width() - gap) / 2.0).max(0.0);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                let parts = [
                    group.changes.get(..first).unwrap_or_default(),
                    group.changes.get(first..).unwrap_or_default(),
                ];
                for part in parts {
                    ui.vertical(|ui| {
                        ui.set_width(w);
                        ui.spacing_mut().item_spacing.y = p.space(1);
                        for change in part {
                            change_line(ui, change);
                        }
                    });
                }
            });
        }
    });
}

/// Écart entre les deux colonnes de la liste des changements.
const CHANGES_GAP: f32 = 24.0;

/// Une ligne de la liste des changements : « valeur → nouvelle forme ».
fn change_line(ui: &mut Ui, (from, to): &(String, String)) {
    let p = palette();
    ui.add(
        egui::Label::new(
            RichText::new(format!("{from} → {to}"))
                .font(font(Weight::Regular, p.text_sm))
                .color(p.text),
        )
        .truncate(),
    );
}

/// Menu « Autre » : les autres corrections du sujet.
fn other_fixes_menu(response: &egui::Response, others: &[(Fix, String)]) -> Option<Fix> {
    let mut chosen = None;
    egui::Popup::menu(response).show(|ui| {
        ui.set_min_width(320.0);
        for (fix, label) in others {
            if ui.selectable_label(false, label).clicked() {
                chosen = Some(fix.clone());
            }
        }
    });
    chosen
}

/// « Ce que l'IA pourrait deviner », repliable ; absent s'il n'y a rien à
/// deviner.
fn guesses_card(ui: &mut Ui, st: &mut AnonymizeState, assessed: &Assessed) {
    let p = palette();
    let guesses = bilan::guesses(st, assessed);
    if guesses.is_empty() {
        return;
    }
    Card::new().show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = p.space(2);
        let open = st.bilan.guesses_open;
        let icon = if open {
            Icon::ChevronDown
        } else {
            Icon::ChevronRight
        };
        let label = format!("Ce que l'IA pourrait deviner ({})", guesses.len());
        if ui
            .add(PillButton::ghost(&label).icon(icon).small())
            .on_hover_text("Indices restés lisibles, personne par personne")
            .clicked()
        {
            st.bilan.guesses_open = !open;
        }
        if !open {
            return;
        }
        muted(
            ui,
            "Une IA croise ces indices pour deviner qui est concerné. Masquez-les ou rendez-les \
moins précis à l'étape Vérifier.",
        );
        for g in &guesses {
            body(ui, g);
        }
    });
}

/// Première lettre en minuscule (« Les 3 personnes… » après « : »).
fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_lowercase().chain(c).collect(),
        None => String::new(),
    }
}

/// Questions facultatives de l'approche contextuelle, repliées sous « Préciser
/// le contexte (facultatif) ».
fn context_card(ui: &mut Ui, st: &mut AnonymizeState) {
    let p = palette();
    Card::new().show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = p.space(3);
        let open = st.bilan.context_open;
        let icon = if open {
            Icon::ChevronDown
        } else {
            Icon::ChevronRight
        };
        if ui
            .add(
                PillButton::ghost("Préciser le contexte (facultatif)")
                    .icon(icon)
                    .small(),
            )
            .on_hover_text("Questions facultatives, reportées dans la fiche d'évaluation")
            .clicked()
        {
            st.bilan.context_open = !open;
        }
        if !open {
            return;
        }
        muted(
            ui,
            "Questions facultatives, reportées dans la fiche d'évaluation.",
        );
        let answers = [None, Some(true), Some(false)].map(|v| (v, answer_label(v)));
        for (i, q) in QUESTIONS.iter().enumerate() {
            let Some(value) = answer_mut(&mut st.bilan.answers, i) else {
                continue;
            };
            // Les questions dans une colonne, les réponses alignées à côté.
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = p.space(3);
                let w = QUESTION_W.min(ui.available_width());
                ui.allocate_ui_with_layout(
                    egui::vec2(w, CONTROL_MD),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        // La colonne garde sa largeur quelle que soit la question.
                        ui.set_min_size(egui::vec2(w, CONTROL_MD));
                        body(ui, q);
                    },
                );
                segmented(ui, q, value, &answers);
            });
        }
        if st.bilan.answers.approach() == anon_core::Approach::Contextual {
            TextField::new(
                "Justification de vos réponses",
                &mut st.bilan.answers_justification,
            )
            .id_salt("justification-reponses")
            .placeholder("Pourquoi ces réponses écartent-elles un risque ?")
            .width(ui.available_width().min(560.0))
            .show(ui);
        }
        caption(ui, bilan::approach_line(&st.bilan.answers));
        group_size(ui, st);
    });
}

/// « Taille de groupe minimale » : 5 (recommandé), 3, 10 ou 20 ; la mention
/// « Moins prudent… » sous 5. Fixée par l'organisation : la valeur seule.
fn group_size(ui: &mut Ui, st: &mut AnonymizeState) {
    let p = palette();
    ui.add_space(p.space(1));
    if st.bilan.k_min_fixed {
        control_row(ui, CONTROL_SM, |ui| {
            ui.spacing_mut().item_spacing.x = p.space(3);
            body(ui, &format!("{GROUP_SIZE_LABEL} : {}", st.bilan.k_min));
            caption(ui, crate::ui::org::FIXED_BY_ORG);
        });
    } else {
        let options = bilan::k_min_options();
        let labels: Vec<(u32, &str)> = options.iter().map(|(k, l)| (*k, l.as_str())).collect();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = p.space(3);
            let w = QUESTION_W.min(ui.available_width());
            ui.allocate_ui_with_layout(
                egui::vec2(w, CONTROL_MD),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.set_min_size(egui::vec2(w, CONTROL_MD));
                    body(ui, GROUP_SIZE_LABEL).on_hover_text(GROUP_SIZE_TIP);
                },
            );
            segmented(ui, GROUP_SIZE_LABEL, &mut st.bilan.k_min, &labels);
        });
    }
    let note = bilan::k_min_note(st.bilan.k_min).unwrap_or(GROUP_SIZE_HINT);
    caption(ui, note);
}
