//! Bibliothèque de termes dans l'application : chargement au démarrage,
//! écriture à chaque modification des listes, fenêtre « Conserver cette liste
//! pour les prochaines fois ? » et panneau « Bibliothèque de termes ».
//!
//! L'état et les écritures sont dans `state::library` ; ici, le lien avec le
//! trousseau du système, les dialogues de fichier, les listes de l'analyse et
//! l'interface. La bibliothèque suit les listes de `AnonymizeState` : à chaque
//! image, si elles ont changé (ajout, retrait, annulation, import), elle est
//! alignée, puis réécrite ou proposée.

use super::*;
use crate::ui::state::library::{self as lib, ImportDraft, Persistence, Startup};
use crate::ui::widgets::button::icon_button;
use crate::ui::widgets::field::mono_font;
use crate::ui::widgets::{Badge, TextField, body, caption, muted};
use anon_vault::library::LIBRARY_FILE_NAME;

/// Libellés de la fenêtre de proposition et du panneau (repris par les tests).
pub const ASK_TITLE: &str = "Conserver cette liste pour les prochaines fois ?";
pub const ASK_TEXT: &str = "Elle sera chiffrée sur cet ordinateur.";
pub const ASK_KEEP: &str = "Conserver";
pub const ASK_DONT_KEEP: &str = "Ne pas conserver";
pub const LIBRARY_TITLE: &str = "Bibliothèque de termes";
pub const OPEN_LIBRARY: &str = "Ouvrir la bibliothèque de termes";
pub const EXPORT: &str = "Exporter pour un collègue";
pub const IMPORT: &str = "Importer";
pub const MERGE: &str = "Fusionner";
pub const UNLOCK: &str = "Ouvrir";
pub const COPY_PHRASE: &str = "Copier la phrase de passe";
/// Notification après « Copier la phrase de passe ».
pub const PHRASE_COPIED: &str = "Phrase de passe copiée";
/// Consigne affichée avec la phrase d'une copie exportée.
pub const EXPORT_ADVICE: &str = "Transmettez cette phrase de passe à part du fichier : par un autre moyen que celui qui sert à envoyer le fichier. Elle ne sera plus affichée.";
/// Textes du panneau, tenus à part pour que le code reste lisible.
const PANEL_INTRO: &str = "Les termes que vous masquez toujours, et ceux que vous ne masquez jamais, d'un dossier à l'autre.";
const LOCKED_TEXT: &str = "La bibliothèque enregistrée est fermée : sa phrase de passe n'est pas dans le trousseau de cet ordinateur.";
const SESSION_TEXT: &str =
    "Ces listes ne sont conservées que jusqu'à la fermeture de l'application.";
const EXPORT_TIP: &str =
    "Une copie du fichier, avec sa propre phrase de passe, à transmettre à part";
const IMPORT_TIP: &str = "Ajoute les termes d'une bibliothèque reçue d'un collègue";
const NOT_KEPT: &str =
    "Bibliothèque non enregistrée : les listes durent jusqu'à la fermeture de l'application.";
/// Nom accessible du champ de la phrase d'une bibliothèque fermée.
const UNLOCK_FIELD: &str = "Phrase de passe de la bibliothèque";
/// Largeur du panneau et de la fenêtre de proposition.
const LIBRARY_PANEL_W: f32 = 660.0;
const ASK_W: f32 = 480.0;
/// Zone des listes de termes : plus basse quand la fenêtre l'est (le reste du
/// panneau, copie exportée ou importation comprises, mesure `TERMS_CHROME_H`).
const TERMS_MAX_H: f32 = 220.0;
const TERMS_MIN_H: f32 = 80.0;
const TERMS_CHROME_H: f32 = 480.0;

/// Ce que demande un clic dans le panneau.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Act {
    Close,
    Keep,
    RemoveAlways(usize),
    RemoveNever(usize),
    ChangePlace,
    Export,
    PickImport,
    Merge,
    CancelImport,
    Unlock,
    CopyPhrase,
    DismissExport,
    UnlockShared,
}

impl AnonApp {
    /// Cherche la bibliothèque (emplacement des préférences, sinon
    /// `Documents/Anonymiseur`) et l'ouvre en silence si sa phrase est dans le
    /// trousseau. À l'ouverture de l'application ; les tests l'appellent après
    /// avoir préparé leur dossier et leur trousseau.
    pub fn library_startup(&mut self) {
        let path = self
            .prefs
            .library_path
            .clone()
            .or_else(|| self.platform.library_path());
        let store = self.keychain.as_ref().ok().cloned();
        let outcome = self.library.startup(
            path,
            store
                .as_deref()
                .map(|k| k as &dyn anon_vault::keychain::SecretStore),
        );
        if outcome == Startup::Loaded {
            let (always, never) = self.library.lists();
            self.anonymize.always = always;
            self.anonymize.never = never;
        }
    }

    /// Chaque image : aligne la bibliothèque sur les listes si elles ont changé,
    /// puis réécrit le fichier (bibliothèque conservée) ou propose de la
    /// conserver (première valeur ajoutée).
    pub(super) fn library_sync(&mut self, ctx: &egui::Context) {
        self.anonymize.terms_session_only = self.library.persistence == Persistence::SessionOnly;
        let today = self.today();
        let changed = self
            .library
            .sync(&self.anonymize.always, &self.anonymize.never, &today);
        if !changed {
            return;
        }
        match self.library.persistence {
            Persistence::Stored => {
                if let Err(why) = self.library.persist() {
                    self.toast(
                        ToastKind::Error,
                        format!("Bibliothèque de termes non enregistrée : {why}"),
                    );
                }
            }
            Persistence::Unasked if self.library.should_offer() => {
                // Sans trousseau pour la phrase, ou sans emplacement connu, rien
                // n'est proposé : les listes durent jusqu'à la fermeture.
                if self.keychain.is_ok() && self.library.path.is_some() {
                    self.library.asking = true;
                    ctx.request_repaint();
                } else {
                    self.library.session_only();
                }
            }
            _ => {}
        }
    }

    /// Le trousseau, tel que le veut `state::library`.
    fn library_store(&self) -> Option<Arc<dyn SecretStore + Send + Sync>> {
        self.keychain.as_ref().ok().cloned()
    }

    /// Emplacement de la bibliothèque ou, à défaut, celui que choisit
    /// l'utilisateur dans un dialogue « Enregistrer sous ».
    fn library_target(&mut self) -> Option<PathBuf> {
        if let Some(p) = self.library.path.clone() {
            return Some(p);
        }
        if let Some(p) = self.platform.library_path() {
            return Some(p);
        }
        self.platform.save_file(SaveRequest {
            title: "Enregistrer la bibliothèque de termes",
            start: None,
            name: LIBRARY_FILE_NAME,
            filters: &[("Bibliothèque de termes", &["anonlib"])],
        })
    }

    /// « Conserver » : fichier chiffré, phrase dans le trousseau.
    fn library_keep(&mut self) {
        let Some(path) = self.library_target() else {
            self.library.session_only();
            self.toast(ToastKind::Info, NOT_KEPT);
            return;
        };
        let store = self.library_store();
        let kept = self.library.keep(
            path.clone(),
            store.as_deref().map(|k| k as &dyn SecretStore),
        );
        match kept {
            Ok(()) => {
                self.remember_library_place(&path);
                self.toast(
                    ToastKind::Success,
                    "Bibliothèque conservée : elle est chiffrée sur cet ordinateur.",
                );
            }
            Err(why) => {
                self.library.session_only();
                self.toast(
                    ToastKind::Warning,
                    format!("Bibliothèque non conservée : {why}"),
                );
            }
        }
    }

    /// Retient l'emplacement dans les préférences seulement s'il n'est pas
    /// l'emplacement habituel.
    fn remember_library_place(&mut self, path: &std::path::Path) {
        let default = self.platform.library_path();
        self.prefs.library_path = (default.as_deref() != Some(path)).then(|| path.to_path_buf());
    }

    /// Les listes de l'application deviennent celles de la bibliothèque
    /// (ouverture ou fusion) ; l'analyse affichée est relancée si elles changent.
    fn library_lists_to_app(&mut self, fx: &mut Vec<Effect>) {
        let (always, never) = self.library.lists();
        if let Some(job) = self.anonymize.set_term_lists(always, never) {
            fx.push(Effect::Analyze(job));
        }
    }

    fn library_unlock(&mut self, fx: &mut Vec<Effect>) {
        let phrase = self.library.unlock_phrase.clone();
        let store = self.library_store();
        match self
            .library
            .unlock(&phrase, store.as_deref().map(|k| k as &dyn SecretStore))
        {
            Ok(remembered) => {
                self.library_lists_to_app(fx);
                match remembered {
                    None => self.toast(
                        ToastKind::Success,
                        "Bibliothèque ouverte. Phrase de passe retenue sur cet ordinateur.",
                    ),
                    Some(why) => self.toast(
                        ToastKind::Warning,
                        format!("Bibliothèque ouverte. Phrase non retenue : {why}"),
                    ),
                }
            }
            Err(why) => self.library.unlock_error = Some(why),
        }
    }

    fn library_merge(&mut self, fx: &mut Vec<Effect>) {
        let Some(draft) = self.library.import.clone() else {
            return;
        };
        let result = match std::fs::read(&draft.path) {
            Ok(bytes) => self.library.import(&bytes, &draft.phrase),
            Err(_) => Err(lib::READ_FAILED.to_owned()),
        };
        match result {
            Ok(added) => {
                self.library.import = None;
                self.library_lists_to_app(fx);
                let text = if added == 0 {
                    "Rien à ajouter : la bibliothèque contenait déjà ces termes.".to_owned()
                } else {
                    format!(
                        "{} dans la bibliothèque.",
                        count_label(added, "terme ajouté", "termes ajoutés")
                    )
                };
                self.toast(ToastKind::Success, text);
            }
            Err(why) => {
                if let Some(d) = self.library.import.as_mut() {
                    d.error = Some(why);
                }
            }
        }
    }

    /// « Exporter pour un collègue » : une copie, scellée avec une phrase neuve,
    /// que le panneau montre une seule fois.
    fn library_export(&mut self) {
        let (bytes, phrase) = match self.library.export() {
            Ok(x) => x,
            Err(why) => {
                self.toast(ToastKind::Error, why);
                return;
            }
        };
        let start = self
            .library
            .path
            .as_deref()
            .and_then(|p| p.parent())
            .map(std::path::Path::to_path_buf);
        let Some(path) = self.platform.save_file(SaveRequest {
            title: "Enregistrer une copie de la bibliothèque de termes",
            start: start.as_deref(),
            name: LIBRARY_FILE_NAME,
            filters: &[("Bibliothèque de termes", &["anonlib"])],
        }) else {
            return;
        };
        match service::save_bytes(&path, &bytes) {
            Ok(()) => {
                self.library.import = None;
                self.library.exported = Some(lib::Exported {
                    phrase,
                    file: service::file_name(&path),
                });
            }
            Err(why) => self.toast(ToastKind::Error, why),
        }
    }

    fn library_change_place(&mut self) {
        let start = self
            .library
            .path
            .as_deref()
            .and_then(|p| p.parent())
            .map(std::path::Path::to_path_buf);
        let Some(dir) = self.platform.pick_folder(start.as_deref()) else {
            return;
        };
        let new = dir.join(LIBRARY_FILE_NAME);
        match self.library.move_to(new.clone()) {
            Ok(()) => {
                self.remember_library_place(&new);
                self.toast(ToastKind::Success, "Emplacement de la bibliothèque changé.");
            }
            Err(why) => self.toast(ToastKind::Warning, why),
        }
    }

    pub(super) fn close_library_panel(&mut self) {
        self.library.open = false;
        self.library.exported = None;
        self.library.import = None;
        self.library.unlock_phrase.clear();
        self.library.unlock_error = None;
    }

    fn library_act(&mut self, act: Act, fx: &mut Vec<Effect>) {
        match act {
            Act::Close => self.close_library_panel(),
            Act::Keep => self.library_keep(),
            Act::RemoveAlways(i) => {
                if let Some(job) = self.anonymize.remove_always(i) {
                    fx.push(Effect::Analyze(job));
                }
            }
            Act::RemoveNever(i) => {
                if let Some(job) = self.anonymize.remove_never(i) {
                    fx.push(Effect::Analyze(job));
                }
            }
            Act::ChangePlace => self.library_change_place(),
            Act::Export => self.library_export(),
            Act::PickImport => {
                if let Some(path) = self.platform.pick_library() {
                    self.library.exported = None;
                    self.library.import = Some(ImportDraft {
                        file: service::file_name(&path),
                        path,
                        phrase: String::new(),
                        error: None,
                    });
                }
            }
            Act::Merge => self.library_merge(fx),
            Act::CancelImport => self.library.import = None,
            Act::Unlock => self.library_unlock(fx),
            Act::CopyPhrase => {
                if let Some(e) = &self.library.exported {
                    fx.push(Effect::Copy {
                        text: e.phrase.clone(),
                        toast: PHRASE_COPIED,
                        sensitive: true,
                    });
                }
            }
            Act::DismissExport => self.library.exported = None,
            Act::UnlockShared => self.unlock_shared_library(fx),
        }
    }

    /// Fenêtre « Conserver cette liste pour les prochaines fois ? » : Échap
    /// ne conserve rien.
    pub(super) fn library_ask_dialog(&mut self, ui: &Ui) {
        let p = palette();
        let place = self.library.path.as_deref().map(lib::place);
        let modal = egui::Modal::new(egui::Id::unique("conserver-la-bibliotheque"))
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
                ui.set_width(ASK_W.min(ui.ctx().content_rect().width() - 96.0));
                ui.spacing_mut().item_spacing.y = p.space(3);
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = p.space(3);
                    Icon::Lock.show(ui, p.accent, 20.0);
                    ui.add(
                        egui::Label::new(
                            RichText::new(ASK_TITLE)
                                .font(font(Weight::Semibold, p.text_md))
                                .color(p.heading),
                        )
                        .wrap(),
                    );
                });
                body(ui, ASK_TEXT);
                if let Some(place) = &place {
                    caption(ui, &format!("Fichier : {place}"));
                }
                let mut keep = None;
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(p.space(3), p.space(2));
                    if ui
                        .add(
                            PillButton::primary(ASK_KEEP)
                                .small()
                                .accessible_label("Conserver la bibliothèque de termes"),
                        )
                        .clicked()
                    {
                        keep = Some(true);
                    }
                    if ui
                        .add(PillButton::secondary(ASK_DONT_KEEP).small())
                        .clicked()
                    {
                        keep = Some(false);
                    }
                });
                keep
            });
        match modal.inner {
            Some(true) => self.library_keep(),
            Some(false) => self.library.session_only(),
            None if modal.should_close() => self.library.session_only(),
            None => {}
        }
    }

    /// Panneau « Bibliothèque de termes » : les deux listes, l'emplacement du
    /// fichier, l'ouverture d'une bibliothèque fermée, l'export pour un
    /// collègue et l'importation (jamais les deux blocs à la fois : la fenêtre
    /// reste dans l'écran, même à 900 × 650).
    pub(super) fn library_panel(&mut self, ui: &Ui, fx: &mut Vec<Effect>) {
        let p = palette();
        let keychain_ok = self.keychain.is_ok();
        let place = self.library.path.as_deref().map(lib::place);
        let persistence = self.library.persistence;
        let empty = self.anonymize.always.is_empty() && self.anonymize.never.is_empty();
        let mut act: Option<Act> = None;
        let modal = egui::Modal::new(egui::Id::unique("bibliotheque-de-termes"))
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
                ui.set_width(LIBRARY_PANEL_W.min(ui.ctx().content_rect().width() - 96.0));
                ui.spacing_mut().item_spacing.y = p.space(3);
                ui.horizontal(|ui| {
                    Icon::Lock.show(ui, p.accent, 20.0);
                    ui.label(
                        RichText::new(LIBRARY_TITLE)
                            .font(font(Weight::Semibold, p.text_md))
                            .color(p.heading),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add(PillButton::secondary("Fermer").small()).clicked() {
                            act = Some(Act::Close);
                        }
                    });
                });
                muted(ui, PANEL_INTRO);
                // Où en est la conservation.
                match persistence {
                    Persistence::Stored => {
                        muted(ui, "Conservée et chiffrée sur cet ordinateur.");
                    }
                    Persistence::Locked => {
                        muted(ui, LOCKED_TEXT);
                        let error = self.library.unlock_error.as_deref();
                        let r = TextField::password(UNLOCK_FIELD, &mut self.library.unlock_phrase)
                            .id_salt("phrase-bibliotheque")
                            .error(error)
                            .width(ui.available_width().min(420.0))
                            .show(ui);
                        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        let ready = !self.library.unlock_phrase.is_empty();
                        let open = ui
                            .add(PillButton::primary(UNLOCK).small().enabled(ready))
                            .clicked();
                        if open || (enter && ready) {
                            act = Some(Act::Unlock);
                        }
                    }
                    Persistence::Unasked | Persistence::SessionOnly => {
                        muted(ui, SESSION_TEXT);
                        if keychain_ok {
                            if ui
                                .add(PillButton::secondary("Conserver les listes").small())
                                .on_hover_text("Les enregistre, chiffrées, sur cet ordinateur")
                                .clicked()
                            {
                                act = Some(Act::Keep);
                            }
                        } else {
                            caption(ui, lib::NO_KEYCHAIN);
                        }
                    }
                }
                if let Some(shared) = self.library.shared.as_mut() {
                    shared_section(ui, shared, &mut act);
                }
                if let Some(place) = &place {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = p.space(2);
                        caption(ui, &format!("Emplacement : {place}"));
                        if ui
                            .add(PillButton::ghost("Changer l'emplacement").small())
                            .clicked()
                        {
                            act = Some(Act::ChangePlace);
                        }
                    });
                }
                // Les deux listes : leur zone défile quand la fenêtre est basse.
                let terms_h = (ui.ctx().content_rect().height() - TERMS_CHROME_H)
                    .clamp(TERMS_MIN_H, TERMS_MAX_H);
                ScrollArea::vertical()
                    .id_salt("bibliotheque-defilement")
                    .max_height(terms_h)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = p.space(2);
                        ui.label(
                            RichText::new("Toujours masquer")
                                .font(font(Weight::Semibold, p.text_sm))
                                .color(p.heading),
                        );
                        if self.anonymize.always.is_empty() {
                            muted(ui, "Aucun terme.");
                        }
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(p.space(2), p.space(2));
                            for (i, (term, kind)) in self.anonymize.always.iter().enumerate() {
                                ui.add(Badge::entity(*kind).small());
                                body(ui, term);
                                if icon_button(
                                    ui,
                                    Icon::X,
                                    &format!("Retirer {term} de Toujours masquer"),
                                    p.text_secondary,
                                )
                                .clicked()
                                {
                                    act = Some(Act::RemoveAlways(i));
                                }
                                ui.add_space(p.space(2));
                            }
                        });
                        ui.add_space(p.space(1));
                        ui.label(
                            RichText::new("Ne jamais masquer")
                                .font(font(Weight::Semibold, p.text_sm))
                                .color(p.heading),
                        );
                        if self.anonymize.never.is_empty() {
                            muted(ui, "Aucun terme.");
                        }
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(p.space(2), p.space(2));
                            for (i, term) in self.anonymize.never.iter().enumerate() {
                                body(ui, term);
                                if icon_button(
                                    ui,
                                    Icon::X,
                                    &format!("Retirer {term} de Ne jamais masquer"),
                                    p.text_secondary,
                                )
                                .clicked()
                                {
                                    act = Some(Act::RemoveNever(i));
                                }
                                ui.add_space(p.space(2));
                            }
                        });
                    });
                // Partager avec un collègue.
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(p.space(3), p.space(2));
                    if ui
                        .add(PillButton::secondary(EXPORT).small().enabled(!empty))
                        .on_hover_text(EXPORT_TIP)
                        .clicked()
                    {
                        act = Some(Act::Export);
                    }
                    if ui
                        .add(PillButton::secondary(IMPORT).small())
                        .on_hover_text(IMPORT_TIP)
                        .clicked()
                    {
                        act = Some(Act::PickImport);
                    }
                });
                if let Some(e) = &self.library.exported {
                    Frame::new()
                        .fill(p.sunken)
                        .stroke(Stroke::new(1.0, p.border))
                        .corner_radius(radius(p.radius_md))
                        .inner_margin(Margin::same(12))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.spacing_mut().item_spacing.y = p.space(2);
                            caption(ui, &format!("Copie enregistrée : {}", e.file));
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&e.phrase).font(mono_font()).color(p.heading),
                                )
                                .selectable(true),
                            );
                            ui.add(
                                egui::Label::new(
                                    RichText::new(EXPORT_ADVICE)
                                        .font(font(Weight::Regular, p.text_xs))
                                        .color(p.text_secondary),
                                )
                                .wrap(),
                            );
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = p.space(3);
                                if ui
                                    .add(
                                        PillButton::secondary(COPY_PHRASE).icon(Icon::Copy).small(),
                                    )
                                    .clicked()
                                {
                                    act = Some(Act::CopyPhrase);
                                }
                                if ui.add(PillButton::ghost("Terminé").small()).clicked() {
                                    act = Some(Act::DismissExport);
                                }
                            });
                        });
                }
                if let Some(d) = self.library.import.as_mut() {
                    Frame::new()
                        .fill(p.sunken)
                        .stroke(Stroke::new(1.0, p.border))
                        .corner_radius(radius(p.radius_md))
                        .inner_margin(Margin::same(12))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.spacing_mut().item_spacing.y = p.space(2);
                            caption(ui, &format!("Fichier choisi : {}", d.file));
                            let error = d.error.clone();
                            let r =
                                TextField::password("Phrase de passe du fichier", &mut d.phrase)
                                    .id_salt("phrase-import")
                                    .error(error.as_deref())
                                    .width(ui.available_width().min(420.0))
                                    .show(ui);
                            let enter =
                                r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                            let ready = !d.phrase.is_empty();
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = p.space(3);
                                if ui
                                    .add(PillButton::primary(MERGE).small().enabled(ready))
                                    .clicked()
                                    || (enter && ready)
                                {
                                    act = Some(Act::Merge);
                                }
                                if ui.add(PillButton::ghost("Annuler").small()).clicked() {
                                    act = Some(Act::CancelImport);
                                }
                            });
                        });
                }
            });
        if let Some(a) = act {
            self.library_act(a, fx);
        } else if modal.should_close() {
            self.close_library_panel();
        }
    }
}

/// Titre de la bibliothèque commune dans le panneau.
pub const SHARED_TITLE: &str = "Bibliothèque commune";

/// Bibliothèque commune fixée par l'organisation : lecture seule ; fermée, un
/// champ pour sa phrase de passe.
fn shared_section(ui: &mut Ui, shared: &mut lib::SharedLibrary, act: &mut Option<Act>) {
    let p = palette();
    Frame::new()
        .fill(p.sunken)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(radius(p.radius_md))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = p.space(2);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = p.space(2);
                ui.label(
                    RichText::new(SHARED_TITLE)
                        .font(font(Weight::Semibold, p.text_sm))
                        .color(p.heading),
                );
                caption(ui, crate::ui::org::FIXED_BY_ORG);
            });
            match shared.status {
                lib::SharedStatus::Open => {
                    muted(
                        ui,
                        &format!(
                            "Lecture seule : {} toujours masqués, {} jamais masqués, ajoutés à vos \
listes à chaque analyse.",
                            count_label(shared.always.len(), "terme", "termes"),
                            count_label(shared.never.len(), "terme", "termes")
                        ),
                    );
                }
                lib::SharedStatus::Locked => {
                    muted(
                        ui,
                        "Fermée : saisissez la phrase de passe que votre organisation vous a \
transmise.",
                    );
                    let error = shared.error.clone();
                    let r = TextField::password(
                        "Phrase de passe de la bibliothèque commune",
                        &mut shared.phrase,
                    )
                    .id_salt("phrase-bibliotheque-commune")
                    .error(error.as_deref())
                    .width(ui.available_width().min(420.0))
                    .show(ui);
                    let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    let ready = !shared.phrase.is_empty();
                    let open = ui
                        .add(
                            PillButton::primary(UNLOCK)
                                .small()
                                .enabled(ready)
                                .accessible_label("Ouvrir la bibliothèque commune"),
                        )
                        .clicked();
                    if open || (enter && ready) {
                        *act = Some(Act::UnlockShared);
                    }
                }
                lib::SharedStatus::Missing => {
                    muted(
                        ui,
                        "Introuvable à l'emplacement fixé par votre organisation : prévenez la \
personne qui gère Anonymiseur.",
                    );
                }
            }
        });
}
