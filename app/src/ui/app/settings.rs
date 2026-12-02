//! Réglages appliqués au dossier : préférences (taille de groupe minimale,
//! modèle de fiche, registre) et réglages d'organisation (fichier
//! `anonymiseur-organisation.json`, voir `ui::org`). Fiche d'évaluation :
//! enregistrement avec les empreintes, modèle retenu, registre des
//! traitements, rappel de réévaluation.

use super::*;
use crate::ui::org::{self, K_MIN_CHOICES, ORG_INVALID, OrgLoad, OrgSettings};
use crate::ui::prefs::FicheTemplate;
use crate::ui::state::library::{SharedLibrary, SharedStatus};

impl AnonApp {
    /// Cherche le fichier de réglages d'organisation (à côté de l'exécutable,
    /// puis dans le dossier de configuration de la machine) et l'applique. Un
    /// fichier invalide est ignoré, avec une notification sans son contenu.
    pub(super) fn org_startup(&mut self) {
        self.apply_org_load(org::load(&org::candidates()));
    }

    /// Issue de la recherche du fichier d'organisation : appliqué, absent, ou
    /// ignoré avec une notification (l'application démarre normalement).
    pub fn apply_org_load(&mut self, load: OrgLoad) {
        match load {
            OrgLoad::Absent => {}
            OrgLoad::Loaded(o) => self.apply_org(o),
            OrgLoad::Invalid => self.toast(ToastKind::Warning, ORG_INVALID),
        }
    }

    /// Applique des réglages d'organisation : destinataire et conservation
    /// proposés, valeurs imposées, bibliothèque commune. Les tests l'appellent
    /// avec leurs propres réglages.
    pub fn apply_org(&mut self, org: OrgSettings) {
        if let Some(r) = org.recipient {
            self.workspace.recipient = r;
            self.session.recipient = r;
        }
        if org.hotkeys_forbidden() {
            let _ = self.hotkeys.set_enabled(false);
        }
        self.org = org;
        self.apply_dossier_settings();
        self.shared_library_startup();
    }

    /// Réglages d'organisation en vigueur.
    pub fn org(&self) -> &OrgSettings {
        &self.org
    }

    /// Préférences et réglages d'organisation sur le dossier : taille de
    /// groupe minimale, modèle de la fiche, registre, durée de conservation et
    /// dossier de la clé. Au démarrage et à chaque dossier neuf.
    pub fn apply_dossier_settings(&mut self) {
        let k_min = if K_MIN_CHOICES.contains(&self.prefs.k_min) {
            self.prefs.k_min
        } else {
            anon_core::assess::K_MIN_DEFAULT
        };
        let bilan = &mut self.anonymize.bilan;
        bilan.k_min = self.org.k_min.unwrap_or(k_min);
        bilan.k_min_fixed = self.org.k_min.is_some();
        bilan.organization_fixed = self.org.organization.is_some();
        let t = &self.prefs.fiche;
        let f = &mut bilan.fiche;
        if f.organization.is_empty() {
            f.organization.clone_from(&t.organization);
        }
        if let Some(o) = &self.org.organization {
            f.organization.clone_from(o);
        }
        if f.legal_basis.is_empty() {
            f.legal_basis.clone_from(&t.legal_basis);
        }
        if f.purpose.is_empty() {
            f.purpose.clone_from(&t.purpose);
        }
        f.register = self.prefs.register;
        if let Some(m) = self.org.retention_months {
            self.anonymize.protect.keep_months = m;
        }
        if let Some(d) = &self.org.keys_dir {
            self.anonymize.key_dir = Some(d.clone());
        }
    }

    /// Retient les choix du dossier qui sont des préférences : taille de
    /// groupe minimale (si l'organisation ne la fixe pas) et registre.
    pub(super) fn track_dossier_prefs(&mut self) {
        if !self.anonymize.bilan.k_min_fixed {
            self.prefs.k_min = self.anonymize.bilan.k_min;
        }
        self.prefs.register = self.anonymize.bilan.fiche.register;
    }

    /// Ouvre la bibliothèque commune fixée par l'organisation, en lecture
    /// seule, avec la phrase du trousseau s'il la connaît.
    pub fn shared_library_startup(&mut self) {
        let Some(path) = self.org.shared_library.clone() else {
            self.library.shared = None;
            return;
        };
        let store = self.keychain.as_ref().ok().cloned();
        let shared = SharedLibrary::startup(path, store.as_deref().map(|k| k as &dyn SecretStore));
        self.library.shared = Some(shared);
        let _ = self.shared_lists_to_app();
    }

    /// Les listes de la bibliothèque commune ouverte rejoignent l'analyse.
    /// Renvoie l'analyse à relancer si elles changent.
    pub(super) fn shared_lists_to_app(&mut self) -> Option<AnalyzeJob> {
        let (always, never) = match &self.library.shared {
            Some(s) if s.status == SharedStatus::Open => (s.always.clone(), s.never.clone()),
            _ => (Vec::new(), Vec::new()),
        };
        self.anonymize.set_shared_lists(always, never)
    }

    /// « Ouvrir » la bibliothèque commune avec la phrase saisie.
    pub(super) fn unlock_shared_library(&mut self, fx: &mut Vec<Effect>) {
        let store = self.keychain.as_ref().ok().cloned();
        let Some(shared) = self.library.shared.as_mut() else {
            return;
        };
        match shared.unlock(store.as_deref().map(|k| k as &dyn SecretStore)) {
            Ok(remembered) => {
                if let Some(job) = self.shared_lists_to_app() {
                    fx.push(Effect::Analyze(job));
                }
                match remembered {
                    None => self.toast(
                        ToastKind::Success,
                        "Bibliothèque commune ouverte. Phrase de passe retenue sur cet ordinateur.",
                    ),
                    Some(why) => self.toast(
                        ToastKind::Warning,
                        format!("Bibliothèque commune ouverte. Phrase non retenue : {why}"),
                    ),
                }
            }
            Err(why) => shared.error = Some(why),
        }
    }

    // --- Fiche d'évaluation ----------------------------------------------

    /// Emplacement du registre : celui des préférences, sinon l'habituel
    /// (`Documents/Anonymiseur/registre-des-traitements.csv`).
    pub fn register_path(&mut self) -> Option<PathBuf> {
        self.prefs
            .register_path
            .clone()
            .or_else(|| self.platform.register_path())
    }

    /// Emplacement du registre tel qu'on le montre.
    pub(super) fn register_place(&mut self) -> Option<String> {
        self.register_path().map(|p| screens::send::short_dir(&p))
    }

    /// « Changer » : le registre est désormais tenu dans le dossier choisi.
    pub(super) fn pick_register_dir(&mut self) {
        let current = self.register_path();
        let start = current.as_deref().and_then(std::path::Path::parent);
        let Some(dir) = self.platform.pick_folder(start) else {
            return;
        };
        let new = dir.join(anon_engine::REGISTER_FILE_NAME);
        let default = self.platform.register_path();
        self.prefs.register_path = (default.as_deref() != Some(new.as_path())).then_some(new);
    }

    /// « Ouvrir le registre » : son dossier, dans l'explorateur du système.
    pub(super) fn open_register(&mut self) {
        let Some(path) = self.register_path() else {
            return;
        };
        match path.parent() {
            Some(dir) if path.exists() => self.platform.open_folder(dir),
            _ => self.toast(
                ToastKind::Info,
                "Le registre n'existe pas encore : il sera créé avec la prochaine fiche enregistrée.",
            ),
        }
    }

    /// « Ajouter un rappel à mon agenda » : un fichier `.ics` à la date de
    /// réévaluation conseillée, sans nom de fichier ni valeur.
    pub(super) fn save_reminder(&mut self) {
        let ics = match service::reminder_ics(&self.today()) {
            Ok(ics) => ics,
            Err(why) => {
                self.toast(ToastKind::Error, why);
                return;
            }
        };
        let start = self
            .anonymize
            .report
            .as_ref()
            .map(|r| r.out_dir.clone())
            .or_else(|| self.anonymize.out_dir.clone());
        let request = SaveRequest {
            title: "Enregistrer le rappel de réévaluation",
            start: start.as_deref(),
            name: service::REMINDER_FILE_NAME,
            filters: &[("Agenda", &["ics"])],
        };
        let Some(path) = self.platform.save_file(request) else {
            return;
        };
        match service::save_bytes(&path, ics.as_bytes()) {
            Ok(()) => self.toast(
                ToastKind::Success,
                format!(
                    "Rappel enregistré : {}. Ouvrez-le pour l'ajouter à votre agenda.",
                    service::file_name(&path)
                ),
            ),
            Err(why) => self.toast(ToastKind::Error, why),
        }
    }

    /// Enregistre la fiche d'évaluation (Markdown, ou PDF si le nom choisi
    /// finit par `.pdf`), par défaut à côté des fichiers produits, avec
    /// l'empreinte de chaque fichier produit. Puis, à la demande : retient le
    /// modèle (organisation, base légale, finalité) et ajoute une ligne au
    /// registre des traitements.
    pub(super) fn save_fiche(&mut self) {
        let settings = self.assess_settings();
        let today = self.today();
        let st = &self.anonymize;
        let (Some(analysis), Some(assessed)) = (st.analysis.as_ref(), st.assessment(&settings))
        else {
            self.toast(
                ToastKind::Warning,
                "Patientez : l'évaluation du dossier est en cours.",
            );
            return;
        };
        let assessment = assessed.assessment.clone();
        let documents = analysis.files.len();
        let markdown = service::fiche_markdown(
            analysis,
            &st.masks.masks,
            &assessment,
            &st.bilan,
            st.report.as_ref(),
            &today,
        );
        let start = st
            .report
            .as_ref()
            .map(|r| r.out_dir.clone())
            .or_else(|| st.out_dir.clone());
        let name = service::fiche_file_name(&service::local_now());
        let request = SaveRequest {
            title: "Enregistrer la fiche d'évaluation",
            start: start.as_deref(),
            name: &name,
            filters: &[("Markdown", &["md"]), ("PDF", &["pdf"])],
        };
        let Some(path) = self.platform.save_file(request) else {
            return;
        };
        let bytes = match service::fiche_bytes(&markdown, &path) {
            Ok(b) => b,
            Err(why) => {
                self.toast(ToastKind::Error, why);
                return;
            }
        };
        if let Err(why) = service::save_bytes(&path, &bytes) {
            self.toast(ToastKind::Error, why);
            return;
        }
        let fields = &self.anonymize.bilan.fiche;
        if fields.remember {
            let organization = if self.anonymize.bilan.organization_fixed {
                self.prefs.fiche.organization.clone()
            } else {
                fields.organization.clone()
            };
            self.prefs.fiche = FicheTemplate {
                organization,
                legal_basis: fields.legal_basis.clone(),
                purpose: fields.purpose.clone(),
            };
        }
        let mut text = format!("Fiche enregistrée : {}.", service::file_name(&path));
        if fields.register {
            let sha = anon_engine::sha256_hex(&bytes);
            let registered = self.register_path().map_or_else(
                || Err("Registre non mis à jour : emplacement inconnu.".to_owned()),
                |reg| service::register_fiche(&reg, &assessment, documents, &today, &sha),
            );
            match registered {
                Ok(()) => text.push_str(" Registre des traitements mis à jour."),
                Err(why) => self.toast(ToastKind::Warning, why),
            }
        }
        self.toast(ToastKind::Success, text);
    }
}
