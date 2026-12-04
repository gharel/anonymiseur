//! Préférences retenues d'une session à l'autre : thème, destinataire choisi,
//! taille de la fenêtre, raccourcis globaux du presse-papiers, aperçu du
//! document (« Mon document » ou « Ce que l'IA verra »), emplacement de la
//! bibliothèque de termes quand l'utilisateur l'a déplacée, taille de groupe
//! minimale du Bilan, modèle de la fiche d'évaluation (organisation, base
//! légale, finalité), registre des traitements, dernière vérification des
//! clés échues, échelle de l'interface (zoom) et raccourcis d'une seule touche.
//!
//! Petit fichier JSON dans le dossier de configuration du système
//! (`%APPDATA%\Anonymiseur\preferences.json` sous Windows). Il ne contient
//! aucun contenu des documents. Les seuls chemins sont ceux de la bibliothèque
//! de termes et du registre, seulement s'ils ne sont pas à leur emplacement
//! habituel ; les seuls textes saisis, les trois champs du modèle de fiche,
//! seulement si l'utilisateur a demandé à les retenir. Voir les champs de
//! [`Preferences`]. Un fichier absent ou abîmé donne les réglages
//! par défaut, sans erreur. Les champs de la version 0.1 (niveau de
//! protection, bandeau d'accueil) sont ignorés à la lecture.
//!
//! L'objectif n'est pas retenu : chaque session repart de « Masquer pour
//! l'IA », réversible, pour qu'un choix irréversible soit toujours délibéré.

use crate::ui::theme::ThemeChoice;
use anon_core::Recipient;
use anon_core::assess::K_MIN_DEFAULT;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Nom du dossier de l'application dans le dossier de configuration.
const APP_DIR: &str = "Anonymiseur";
const FILE_NAME: &str = "preferences.json";

/// Plus petite et plus grande taille de fenêtre retenue (points).
pub const WINDOW_MIN: [f32; 2] = [900.0, 650.0];
const WINDOW_MAX: f32 = 8192.0;

/// Échelle de l'interface (`zoom_factor` d'egui) : de 80 % à 200 %, par pas de 10 %.
pub const ZOOM_MIN: f32 = 0.8;
pub const ZOOM_MAX: f32 = 2.0;
pub const ZOOM_STEP: f32 = 0.1;
pub const ZOOM_DEFAULT: f32 = 1.0;

/// Échelle suivante (`steps` pas de 10 %, négatif pour réduire), arrondie au
/// dixième et ramenée entre [`ZOOM_MIN`] et [`ZOOM_MAX`].
pub fn zoom_step(current: f32, steps: i32) -> f32 {
    let current = if current.is_finite() {
        current
    } else {
        ZOOM_DEFAULT
    };
    let next = current + ZOOM_STEP * steps as f32;
    ((next * 10.0).round() / 10.0).clamp(ZOOM_MIN, ZOOM_MAX)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub theme: ThemeChoice,
    /// Destinataire choisi la dernière fois (exigence R2 : retenu, sans contenu).
    pub recipient: Recipient,
    /// Taille intérieure de la fenêtre, en points.
    pub window: Option<[f32; 2]>,
    /// Raccourcis globaux du presse-papiers (Ctrl+Alt+M, Ctrl+Alt+R) : activés
    /// par défaut, désactivables dans la palette de commandes.
    pub clipboard_hotkeys: bool,
    /// Aperçu « Ce que l'IA verra » choisi la dernière fois ; « Mon document »
    /// par défaut.
    pub ai_preview: bool,
    /// Vue de l'étape Vérifier choisie la dernière fois : le document (vrai)
    /// ou le tableau, la vue par défaut.
    pub document_view: bool,
    /// Emplacement de la bibliothèque de termes, seulement quand l'utilisateur
    /// l'a déplacée ; `None` : l'emplacement habituel.
    pub library_path: Option<PathBuf>,
    /// Taille de groupe minimale choisie dans le Bilan (5 recommandé).
    pub k_min: u32,
    /// Modèle de la fiche d'évaluation, retenu à la demande (« Retenir ces
    /// valeurs pour les prochaines fiches ») : ce ne sont pas des données
    /// personnelles, mais des textes saisis.
    pub fiche: FicheTemplate,
    /// Tenir un registre des traitements sur cet ordinateur (désactivé par défaut).
    pub register: bool,
    /// Emplacement du registre, seulement quand l'utilisateur l'a déplacé ;
    /// `None` : `Documents/Anonymiseur/registre-des-traitements.csv`.
    pub register_path: Option<PathBuf>,
    /// Date (`AAAA-MM-JJ`) de la dernière recherche des clés échues, faite au
    /// plus une fois par jour, et le nombre trouvé.
    pub keys_checked_on: Option<String>,
    pub keys_expired: usize,
    /// Échelle de toute l'interface (Ctrl+plus, Ctrl+moins, Ctrl+0,
    /// Ctrl+molette) ; 1.0 : taille normale.
    pub zoom: f32,
    /// Touches d'une seule lettre de la vérification (M, V, S, P) : activées
    /// par défaut, désactivables dans le panneau F1 (WCAG 2.1.4).
    pub single_key_shortcuts: bool,
}

/// Modèle de la fiche d'évaluation : prérempli à chaque fiche, modifiable.
#[derive(Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct FicheTemplate {
    pub organization: String,
    pub legal_basis: String,
    pub purpose: String,
}

impl std::fmt::Debug for FicheTemplate {
    /// Aucun texte saisi.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("FicheTemplate")
    }
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            theme: ThemeChoice::default(),
            recipient: Recipient::default(),
            window: None,
            clipboard_hotkeys: true,
            ai_preview: false,
            document_view: false,
            library_path: None,
            k_min: K_MIN_DEFAULT,
            fiche: FicheTemplate::default(),
            register: false,
            register_path: None,
            keys_checked_on: None,
            keys_expired: 0,
            zoom: ZOOM_DEFAULT,
            single_key_shortcuts: true,
        }
    }
}

impl Preferences {
    /// Taille de fenêtre retenue, ramenée dans des bornes raisonnables.
    pub fn window_size(&self) -> Option<[f32; 2]> {
        let [w, h] = self.window?;
        if !(w.is_finite() && h.is_finite()) {
            return None;
        }
        Some([
            w.clamp(WINDOW_MIN[0], WINDOW_MAX),
            h.clamp(WINDOW_MIN[1], WINDOW_MAX),
        ])
    }

    /// Échelle retenue, ramenée entre [`ZOOM_MIN`] et [`ZOOM_MAX`] (un fichier
    /// modifié à la main ne rend pas l'interface illisible).
    pub fn zoom_factor(&self) -> f32 {
        if self.zoom.is_finite() {
            self.zoom.clamp(ZOOM_MIN, ZOOM_MAX)
        } else {
            ZOOM_DEFAULT
        }
    }

    /// Lit les préférences ; tout problème donne les réglages par défaut.
    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    /// Écrit les préférences (dossier créé au besoin). Échec silencieux : ce ne
    /// sont que des réglages de confort.
    pub fn save(&self, path: &Path) -> bool {
        let Ok(json) = serde_json::to_string_pretty(self) else {
            return false;
        };
        if let Some(dir) = path.parent()
            && std::fs::create_dir_all(dir).is_err()
        {
            return false;
        }
        // Écriture dans un fichier voisin puis renommage : un arrêt brutal ne
        // laisse pas un fichier tronqué.
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, json).is_ok() && std::fs::rename(&tmp, path).is_ok()
    }
}

/// Emplacement du fichier de préférences, s'il est connu.
pub fn default_path() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join(APP_DIR).join(FILE_NAME))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(tag: &str) -> PathBuf {
        let d =
            std::env::temp_dir().join(format!("anonymiseur-prefs-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d.join("sous-dossier").join(FILE_NAME)
    }

    #[test]
    fn round_trip() {
        let path = temp("aller-retour");
        let p = Preferences {
            theme: ThemeChoice::Dark,
            recipient: Recipient::Publication,
            window: Some([1400.0, 900.0]),
            clipboard_hotkeys: false,
            ai_preview: true,
            document_view: true,
            library_path: Some(PathBuf::from("D:/Partage/Bibliothèque.anonlib")),
            k_min: 10,
            fiche: FicheTemplate {
                organization: "Association Exemple".into(),
                legal_basis: "Intérêt légitime".into(),
                purpose: "Rédaction d'un rapport".into(),
            },
            register: true,
            register_path: Some(PathBuf::from("D:/Registre/registre.csv")),
            keys_checked_on: Some("2026-12-02".into()),
            keys_expired: 2,
            zoom: 1.5,
            single_key_shortcuts: false,
        };
        assert!(p.save(&path));
        assert_eq!(Preferences::load(&path), p);
        if let Some(d) = path.parent().and_then(Path::parent) {
            let _ = std::fs::remove_dir_all(d);
        }
    }

    #[test]
    fn missing_or_broken_file_gives_defaults() {
        let path = temp("abime");
        assert_eq!(Preferences::load(&path), Preferences::default());
        if let Some(d) = path.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let _ = std::fs::write(&path, "{ pas du json");
        assert_eq!(Preferences::load(&path), Preferences::default());
        // Champ inconnu ou manquant : le reste est lu.
        let _ = std::fs::write(&path, r#"{"theme":"Light","inconnu":3}"#);
        let p = Preferences::load(&path);
        assert_eq!(p.theme, ThemeChoice::Light);
        assert_eq!(p.recipient, Recipient::PublicAi);
        assert!(p.clipboard_hotkeys, "absent : activés par défaut");
        assert!(!p.ai_preview, "absent : « Mon document »");
        assert!(!p.document_view, "absent : la vue tableau");
        assert_eq!(p.k_min, 5, "absent : la recommandation");
        assert!(!p.register, "absent : pas de registre");
        assert_eq!(p.fiche, FicheTemplate::default());
        assert_eq!(p.zoom, 1.0, "absent : taille normale");
        assert!(
            p.single_key_shortcuts,
            "absent : touches d'une lettre activées"
        );
        if let Some(d) = path.parent().and_then(Path::parent) {
            let _ = std::fs::remove_dir_all(d);
        }
    }

    #[test]
    fn version_0_1_file_is_read() {
        let path = temp("v01");
        if let Some(d) = path.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let _ = std::fs::write(
            &path,
            r#"{"theme":"Dark","profile":"Renforce","window":[1300.0,820.0],"welcome_seen":true}"#,
        );
        let p = Preferences::load(&path);
        assert_eq!(p.theme, ThemeChoice::Dark);
        assert_eq!(p.window, Some([1300.0, 820.0]));
        assert_eq!(p.recipient, Recipient::PublicAi);
        if let Some(d) = path.parent().and_then(Path::parent) {
            let _ = std::fs::remove_dir_all(d);
        }
    }

    /// Aucun chemin, sauf ceux de la bibliothèque de termes et du registre
    /// quand ils ont été déplacés, et aucun texte saisi, sauf le modèle de
    /// fiche quand il est retenu : par défaut, le fichier n'en contient aucun.
    #[test]
    fn file_holds_no_path_or_content() {
        let p = Preferences {
            window: Some([1280.0, 800.0]),
            ..Default::default()
        };
        let json = serde_json::to_string(&p).unwrap_or_default();
        let keys: Vec<&str> = [
            "theme",
            "recipient",
            "window",
            "clipboard_hotkeys",
            "ai_preview",
            "document_view",
            "library_path",
            "k_min",
            "fiche",
            "register",
            "register_path",
            "keys_checked_on",
            "keys_expired",
            "zoom",
            "single_key_shortcuts",
        ]
        .to_vec();
        let value: serde_json::Value = serde_json::from_str(&json).unwrap_or_default();
        let found: Vec<String> = value
            .as_object()
            .map(|o| o.keys().cloned().collect())
            .unwrap_or_default();
        assert_eq!(found.len(), keys.len());
        assert!(found.iter().all(|k| keys.contains(&k.as_str())));
        assert!(!json.contains('/') && !json.contains('\\'));
        assert_eq!(value["library_path"], serde_json::Value::Null);
        assert_eq!(value["register_path"], serde_json::Value::Null);
        assert_eq!(
            value["fiche"],
            serde_json::json!({"organization": "", "legal_basis": "", "purpose": ""})
        );
        assert_eq!(value["register"], serde_json::Value::Bool(false));
    }

    #[test]
    fn zoom_steps_by_ten_percent_between_80_and_200() {
        assert_eq!(zoom_step(1.0, 1), 1.1);
        assert_eq!(zoom_step(1.0, -1), 0.9);
        assert_eq!(zoom_step(0.8, -1), ZOOM_MIN);
        assert_eq!(zoom_step(2.0, 1), ZOOM_MAX);
        // Dix pas depuis 100 % : 200 % ; les erreurs d'arrondi ne s'accumulent pas.
        let mut z = 1.0;
        for _ in 0..10 {
            z = zoom_step(z, 1);
        }
        assert_eq!(z, 2.0);
        assert_eq!(zoom_step(1.04, 1), 1.1);
        assert_eq!(zoom_step(f32::NAN, 1), 1.1);
        let p = |zoom| Preferences {
            zoom,
            ..Default::default()
        };
        assert_eq!(p(5.0).zoom_factor(), ZOOM_MAX);
        assert_eq!(p(0.1).zoom_factor(), ZOOM_MIN);
        assert_eq!(p(f32::INFINITY).zoom_factor(), 1.0);
        assert_eq!(p(1.3).zoom_factor(), 1.3);
    }

    #[test]
    fn window_size_is_clamped() {
        let p = |w| Preferences {
            window: w,
            ..Default::default()
        };
        assert_eq!(p(None).window_size(), None);
        assert_eq!(p(Some([100.0, 100.0])).window_size(), Some(WINDOW_MIN));
        assert_eq!(p(Some([f32::NAN, 700.0])).window_size(), None);
        assert_eq!(
            p(Some([1300.0, 820.0])).window_size(),
            Some([1300.0, 820.0])
        );
    }
}
