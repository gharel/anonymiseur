//! « Mes clés de restauration » : panneau ouvert depuis l'accueil et la
//! palette. Liste les clés `.anonmap` du dossier des clés ; l'échéance des
//! clés dont la phrase est dans le trousseau est lue sur un fil à part, à
//! l'ouverture du panneau. « Ouvrir » mène à l'étape Réponse avec la clé ;
//! « Détruire » demande confirmation, puis supprime le fichier et la phrase du
//! trousseau. Au démarrage, au plus une fois par jour, les clés échues sont
//! comptées pour le rappel de l'accueil.

use super::*;
use crate::ui::state::keys::{self as k, KEYS_TITLE};
use crate::ui::widgets::{Banner, ProgressBar, caption, muted};
use anon_engine::Progress;
use anon_vault::keys::{count_expired, is_remembered, list_keys, read_deadline_at};

/// Largeur du panneau.
const KEYS_PANEL_W: f32 = 660.0;
/// Hauteur de la liste : plus basse quand la fenêtre l'est.
const KEYS_LIST_MAX_H: f32 = 380.0;
const KEYS_LIST_MIN_H: f32 = 120.0;
const KEYS_CHROME_H: f32 = 380.0;
/// Confirmation dont le bouton qui annule reçoit le focus.
const KEY_DESTROY_FOCUS: &str = "detruire-une-cle-de-la-liste";
/// Confirmation de la destruction.
pub const DESTROY_TITLE: &str = "Détruire définitivement la clé ?";

/// Ce que demande un clic dans le panneau.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Act {
    Close,
    Open(PathBuf),
    AskDestroy(PathBuf),
    Destroy(PathBuf),
    Keep,
    OpenFolder(PathBuf),
}

impl AnonApp {
    /// Dossier des clés : celui de l'organisation, sinon celui du dossier en
    /// cours (`Documents/Anonymiseur/Clés` par défaut).
    pub fn keys_folder(&self) -> Option<PathBuf> {
        self.org
            .keys_dir
            .clone()
            .or_else(|| self.anonymize.key_dir.clone())
    }

    /// Ouvre « Mes clés » : la liste tout de suite, les échéances lues sur un
    /// fil à part pour les clés dont la phrase est dans le trousseau.
    pub fn open_keys_panel(&mut self) {
        self.palette.close();
        self.show_shortcuts = false;
        let dir = self.keys_folder();
        let files = dir.as_deref().map(list_keys).unwrap_or_default();
        let store = self.keychain.as_ref().ok().cloned();
        let to_read = self
            .keys
            .open_on(dir, files, |p| match (&store, std::fs::read(p)) {
                (Some(s), Ok(bytes)) => is_remembered(&bytes, s.as_ref()),
                _ => false,
            });
        let Some(store) = store.filter(|_| !to_read.is_empty()) else {
            self.keys.loading = false;
            return;
        };
        self.keys_runner.spawn(move |progress| {
            let total = to_read.len();
            let mut read = Vec::with_capacity(total);
            for (i, path) in to_read.into_iter().enumerate() {
                progress.step(i, total, "");
                let d = read_deadline_at(&path, store.as_ref());
                read.push((path, d));
            }
            progress.step(total, total, "");
            Msg::KeyDeadlines(read)
        });
    }

    /// Rappel des clés échues, au plus une fois par jour : compte, sur un fil
    /// à part, les clés du dossier dont la phrase est dans le trousseau et
    /// dont la durée de conservation est dépassée. Au démarrage ; les tests
    /// l'appellent après avoir préparé leur dossier et leur trousseau.
    pub fn check_expired_keys(&mut self) {
        let today = self.today();
        if self.prefs.keys_checked_on.as_deref() == Some(today.as_str()) {
            return;
        }
        let (Some(dir), Ok(store)) = (self.keys_folder(), self.keychain.as_ref()) else {
            return;
        };
        let store = Arc::clone(store);
        self.keys_runner.spawn(move |_| Msg::ExpiredKeys {
            count: count_expired(&dir, store.as_ref(), &today),
            today,
        });
    }

    /// Échéances lues : le rappel de l'accueil suit le panneau.
    pub(super) fn key_deadlines_read(&mut self, read: Vec<(PathBuf, anon_vault::keys::Deadline)>) {
        self.keys.deadlines_read(read);
        let today = self.today();
        self.prefs.keys_expired = self.keys.expired(&today);
        self.prefs.keys_checked_on = Some(today);
    }

    /// Détruit la clé `path` de la liste : fichier supprimé, phrase oubliée.
    fn destroy_listed_key(&mut self, path: &std::path::Path) {
        let store = self.keychain.as_ref().ok().cloned();
        let (file, forgotten) =
            anon_vault::keys::destroy(path, store.as_deref().map(|k| k as &dyn SecretStore));
        if !file {
            self.keys.confirm = None;
            self.toast(
                ToastKind::Error,
                "Suppression impossible : la clé est peut-être ouverte dans une autre \
                 application. Rien n'a été détruit.",
            );
            return;
        }
        // La clé ouverte à l'étape Réponse : elle est oubliée aussi.
        if self.deanonymize.key_path.as_deref() == Some(path) {
            self.deanonymize.destroy_done();
        }
        self.keys.removed(path);
        if !self.keys.loading {
            let today = self.today();
            self.prefs.keys_expired = self.keys.expired(&today);
        }
        if forgotten {
            self.toast(ToastKind::Success, "Clé détruite.");
        } else {
            self.toast(
                ToastKind::Warning,
                "Clé détruite. Le mot de passe n'a pas pu être retiré du trousseau.",
            );
        }
    }

    fn keys_act(&mut self, act: Act, ctx: &egui::Context) {
        match act {
            Act::Close => {
                self.keys.close();
                forget_focus_once(ctx, KEY_DESTROY_FOCUS);
            }
            Act::Open(path) => {
                if self.is_busy() {
                    self.toast(ToastKind::Warning, workspace::BUSY);
                    return;
                }
                self.keys.close();
                self.open_key(path);
            }
            Act::AskDestroy(path) => {
                forget_focus_once(ctx, KEY_DESTROY_FOCUS);
                self.keys.confirm = Some(path);
            }
            Act::Destroy(path) => {
                self.destroy_listed_key(&path);
                forget_focus_once(ctx, KEY_DESTROY_FOCUS);
            }
            Act::Keep => {
                self.keys.confirm = None;
                forget_focus_once(ctx, KEY_DESTROY_FOCUS);
            }
            Act::OpenFolder(dir) => self.platform.open_folder(&dir),
        }
    }

    /// Échap : annule la confirmation ouverte, sinon ferme le panneau.
    pub(super) fn keys_back(&mut self) {
        if self.keys.confirm.is_some() {
            self.keys.confirm = None;
        } else {
            self.keys.close();
        }
    }

    /// Panneau « Mes clés de restauration ».
    pub(super) fn keys_panel(&mut self, ui: &Ui) {
        let p = palette();
        let today = self.today();
        let fraction = self.keys_runner.shared.fraction();
        let mut act: Option<Act> = None;
        let modal = egui::Modal::new(egui::Id::unique("mes-cles"))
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
                ui.set_width(KEYS_PANEL_W.min(ui.ctx().content_rect().width() - 96.0));
                ui.spacing_mut().item_spacing.y = p.space(3);
                ui.horizontal(|ui| {
                    Icon::KeyRound.show(ui, p.accent, 20.0);
                    ui.label(
                        RichText::new(KEYS_TITLE)
                            .font(font(Weight::Semibold, p.text_md))
                            .color(p.heading),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add(PillButton::secondary("Fermer").small()).clicked() {
                            act = Some(Act::Close);
                        }
                    });
                });
                match &self.keys.dir {
                    Some(dir) => {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = p.space(2);
                            muted(ui, &format!("Dossier : {}", screens::send::short_dir(dir)));
                            if self.org.keys_dir.is_some() {
                                caption(ui, crate::ui::org::FIXED_BY_ORG);
                            }
                            if ui
                                .add(
                                    PillButton::ghost("Ouvrir le dossier")
                                        .icon(Icon::FolderOpen)
                                        .small()
                                        .accessible_label("Ouvrir le dossier des clés"),
                                )
                                .clicked()
                            {
                                act = Some(Act::OpenFolder(dir.clone()));
                            }
                        });
                    }
                    None => {
                        muted(
                            ui,
                            "Dossier des clés inconnu : choisissez-le à l'étape Envoyer.",
                        );
                    }
                }
                if self.keys.loading {
                    ui.add(ProgressBar::new(fraction, "Lecture des échéances des clés"));
                }
                if self.keys.rows.is_empty() {
                    muted(ui, "Aucune clé dans ce dossier.");
                }
                let list_h = (ui.ctx().content_rect().height() - KEYS_CHROME_H)
                    .clamp(KEYS_LIST_MIN_H, KEYS_LIST_MAX_H);
                ScrollArea::vertical()
                    .id_salt("mes-cles-defilement")
                    .max_height(list_h)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = p.space(2);
                        for (i, row) in self.keys.rows.iter().enumerate() {
                            if i > 0 {
                                ui.separator();
                            }
                            let name = &row.file.name;
                            let expired = row.deadline.as_ref().is_some_and(|d| d.is_past(&today));
                            control_row_keys(ui, |ui| {
                                ui.spacing_mut().item_spacing.x = p.space(2);
                                ui.label(
                                    RichText::new(name)
                                        .font(font(Weight::Semibold, p.text_sm))
                                        .color(p.heading),
                                );
                                if expired {
                                    ui.add(Badge::error("Échue").small());
                                }
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.spacing_mut().item_spacing.x = p.space(2);
                                        if ui
                                            .add(
                                                PillButton::ghost("Détruire")
                                                    .icon(Icon::Trash)
                                                    .small()
                                                    .accessible_label(&format!(
                                                        "Détruire la clé {name}"
                                                    )),
                                            )
                                            .clicked()
                                        {
                                            act = Some(Act::AskDestroy(row.file.path.clone()));
                                        }
                                        if ui
                                            .add(
                                                PillButton::secondary("Ouvrir")
                                                    .small()
                                                    .accessible_label(&format!(
                                                        "Ouvrir la clé {name}"
                                                    )),
                                            )
                                            .on_hover_text("Ouvre la clé à l'étape Réponse")
                                            .clicked()
                                        {
                                            act = Some(Act::Open(row.file.path.clone()));
                                        }
                                    },
                                );
                            });
                            caption(ui, &k::details(row, &today));
                        }
                    });
                // Confirmation sous la liste : toujours visible, sans défiler.
                let confirming = self
                    .keys
                    .confirm
                    .as_ref()
                    .and_then(|c| self.keys.rows.iter().find(|r| &r.file.path == c));
                if let Some(row) = confirming {
                    let name = &row.file.name;
                    Banner::error(&format!("{name} : {}", screens::response::DESTROY_TEXT))
                        .title(DESTROY_TITLE)
                        .show(ui);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = p.space(3);
                        if ui
                            .add(
                                PillButton::danger("Détruire")
                                    .icon(Icon::Trash)
                                    .small()
                                    .accessible_label(&format!(
                                        "Confirmer la destruction de la clé {name}"
                                    )),
                            )
                            .clicked()
                        {
                            act = Some(Act::Destroy(row.file.path.clone()));
                        }
                        let keep = ui.add(PillButton::secondary("Conserver la clé").small());
                        focus_once(ui, &keep, KEY_DESTROY_FOCUS);
                        if keep.clicked() {
                            act = Some(Act::Keep);
                        }
                    });
                } else {
                    caption(
                        ui,
                        "L'échéance d'une clé retenue sur cet ordinateur est lue en l'ouvrant ; \
les autres la gardent secrète jusqu'à ce que vous les ouvriez.",
                    );
                }
            });
        // Le panneau est centré d'après sa taille à l'image précédente : tant
        // qu'elle change (ouverture, échéances lues, confirmation), on redessine
        // aussitôt ; sinon il resterait décalé jusqu'au prochain mouvement de la
        // souris, puis sauterait à sa place.
        repaint_until_settled(
            ui.ctx(),
            egui::Id::unique("mes-cles-place"),
            modal.response.rect,
        );
        if let Some(a) = act {
            self.keys_act(a, ui.ctx());
        } else if modal.should_close() {
            self.keys_back();
        }
        // Sans confirmation ouverte, la prochaine redonnera le focus à
        // « Conserver la clé ».
        if self.keys.confirm.is_none() {
            forget_focus_once(ui.ctx(), KEY_DESTROY_FOCUS);
        }
    }
}

/// Redessine tout de suite si `rect` a changé depuis l'image précédente.
fn repaint_until_settled(ctx: &egui::Context, id: egui::Id, rect: egui::Rect) {
    let moved = ctx.data_mut(|d| {
        let before = d.get_temp::<egui::Rect>(id);
        d.insert_temp(id, rect);
        before != Some(rect)
    });
    if moved {
        ctx.request_repaint();
    }
}

/// Ligne d'une clé : hauteur d'un petit bouton.
fn control_row_keys(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    screens::control_row(ui, CONTROL_SM, add);
}
