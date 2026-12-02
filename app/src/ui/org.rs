//! Réglages d'organisation : fichier facultatif `anonymiseur-organisation.json`,
//! posé par l'administrateur à côté de l'exécutable ou dans le dossier de
//! configuration de la machine (`%ProgramData%\Anonymiseur` sous Windows,
//! `/Library/Application Support/Anonymiseur` sous macOS). Format décrit
//! dans `docs/ORGANISATION.md`.
//!
//! Ce n'est pas une frontière de sécurité : l'utilisateur qui peut modifier
//! ou supprimer le fichier change ces réglages. Le fichier fixe des valeurs
//! par défaut et des valeurs imposées pour une utilisation homogène.
//!
//! Un fichier illisible, mal formé, avec un champ inconnu ou une valeur hors
//! des choix proposés est ignoré en entier : l'application démarre avec ses
//! réglages habituels et le dit par une notification, sans en citer le contenu.

use anon_core::Recipient;
use serde::Deserialize;
use std::path::{Path, PathBuf};

/// Nom du fichier de réglages d'organisation.
pub const ORG_FILE_NAME: &str = "anonymiseur-organisation.json";
/// Mention qui accompagne une valeur imposée.
pub const FIXED_BY_ORG: &str = "Fixé par votre organisation";
/// Notification d'un fichier ignoré.
pub const ORG_INVALID: &str = "Les réglages de votre organisation n'ont pas pu être lus : ils \
sont ignorés. Prévenez la personne qui gère Anonymiseur dans votre organisation.";
/// Tailles de groupe minimales proposées (« 5 » est la recommandation).
pub const K_MIN_CHOICES: [u32; 4] = [5, 3, 10, 20];
/// Longueur maximale du nom de l'organisation, en caractères.
const ORGANIZATION_MAX_CHARS: usize = 200;
/// Taille maximale du fichier, en octets : au-delà, il est ignoré.
const ORG_FILE_MAX_BYTES: u64 = 64 * 1024;

/// Réglages lus. Les valeurs imposées sont le dossier des clés, la taille de
/// groupe minimale, l'interdiction des raccourcis globaux, la bibliothèque
/// commune et le nom de l'organisation ; le destinataire et la durée de
/// conservation ne sont que proposés (l'utilisateur peut les changer).
#[derive(Clone, PartialEq, Eq, Default)]
pub struct OrgSettings {
    /// Nom de l'organisation, repris dans la fiche d'évaluation.
    pub organization: Option<String>,
    /// Destinataire proposé à chaque dossier.
    pub recipient: Option<Recipient>,
    /// Durée de conservation proposée pour la clé, en mois.
    pub retention_months: Option<u32>,
    /// Dossier des clés de restauration.
    pub keys_dir: Option<PathBuf>,
    /// Taille de groupe minimale.
    pub k_min: Option<u32>,
    /// `Some(false)` : raccourcis globaux du presse-papiers interdits.
    pub global_hotkeys: Option<bool>,
    /// Bibliothèque de termes commune, ouverte en lecture seule.
    pub shared_library: Option<PathBuf>,
}

impl std::fmt::Debug for OrgSettings {
    /// Les champs présents seulement, sans chemin.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OrgSettings")
            .field("organization", &self.organization.is_some())
            .field("recipient", &self.recipient)
            .field("retention_months", &self.retention_months)
            .field("keys_dir", &self.keys_dir.is_some())
            .field("k_min", &self.k_min)
            .field("global_hotkeys", &self.global_hotkeys)
            .field("shared_library", &self.shared_library.is_some())
            .finish()
    }
}

/// Le fichier tel qu'il est écrit (clés en français).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawOrg {
    organisation: Option<String>,
    destinataire: Option<String>,
    duree_conservation_mois: Option<u32>,
    dossier_des_cles: Option<PathBuf>,
    taille_de_groupe_minimale: Option<u32>,
    raccourcis_globaux: Option<bool>,
    bibliotheque_commune: Option<PathBuf>,
}

/// Valeurs du champ `destinataire`.
pub const RECIPIENT_KEYS: [(&str, Recipient); 4] = [
    ("ia_grand_public", Recipient::PublicAi),
    ("ia_organisation", Recipient::OrganizationAi),
    ("partage_externe", Recipient::ExternalShare),
    ("publication", Recipient::Publication),
];

/// Issue de la recherche du fichier.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OrgLoad {
    /// Aucun fichier : réglages habituels.
    Absent,
    Loaded(OrgSettings),
    /// Fichier présent mais ignoré (illisible, mal formé, valeur refusée).
    Invalid,
}

fn non_empty_path(p: Option<PathBuf>) -> Result<Option<PathBuf>, ()> {
    match p {
        Some(p) if p.as_os_str().is_empty() => Err(()),
        other => Ok(other),
    }
}

/// Lit le texte du fichier ; `None` s'il est mal formé ou si une valeur sort
/// des choix proposés.
pub fn parse(text: &str) -> Option<OrgSettings> {
    let raw: RawOrg = serde_json::from_str(text).ok()?;
    let organization = match raw.organisation {
        Some(o) => {
            let o = o.split_whitespace().collect::<Vec<_>>().join(" ");
            if o.is_empty() || o.chars().count() > ORGANIZATION_MAX_CHARS {
                return None;
            }
            Some(o)
        }
        None => None,
    };
    let recipient = match raw.destinataire {
        Some(key) => Some(
            RECIPIENT_KEYS
                .iter()
                .find(|(k, _)| *k == key)
                .map(|(_, r)| *r)?,
        ),
        None => None,
    };
    let retention_months = match raw.duree_conservation_mois {
        Some(m) if crate::ui::service::RETENTION_CHOICES.contains(&m) => Some(m),
        Some(_) => return None,
        None => None,
    };
    let k_min = match raw.taille_de_groupe_minimale {
        Some(k) if K_MIN_CHOICES.contains(&k) => Some(k),
        Some(_) => return None,
        None => None,
    };
    Some(OrgSettings {
        organization,
        recipient,
        retention_months,
        keys_dir: non_empty_path(raw.dossier_des_cles).ok()?,
        k_min,
        global_hotkeys: raw.raccourcis_globaux,
        shared_library: non_empty_path(raw.bibliotheque_commune).ok()?,
    })
}

/// Lit le premier fichier présent parmi `candidates`. Un fichier présent mais
/// invalide n'est pas remplacé par le suivant : il est signalé.
pub fn load(candidates: &[PathBuf]) -> OrgLoad {
    for path in candidates {
        let Ok(meta) = std::fs::metadata(path) else {
            continue;
        };
        if !meta.is_file() || meta.len() > ORG_FILE_MAX_BYTES {
            return OrgLoad::Invalid;
        }
        return match std::fs::read_to_string(path)
            .ok()
            .as_deref()
            .and_then(parse)
        {
            Some(org) => OrgLoad::Loaded(org),
            None => OrgLoad::Invalid,
        };
    }
    OrgLoad::Absent
}

/// Dossier de configuration de la machine.
pub fn machine_dir() -> Option<PathBuf> {
    if cfg!(windows) {
        std::env::var_os("ProgramData").map(|d| PathBuf::from(d).join("Anonymiseur"))
    } else if cfg!(target_os = "macos") {
        Some(PathBuf::from("/Library/Application Support/Anonymiseur"))
    } else {
        None
    }
}

/// Emplacements cherchés, dans l'ordre : à côté de l'exécutable, puis le
/// dossier de configuration de la machine.
pub fn candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(dir) = std::env::current_exe()
        .ok()
        .as_deref()
        .and_then(Path::parent)
    {
        out.push(dir.join(ORG_FILE_NAME));
    }
    if let Some(dir) = machine_dir() {
        out.push(dir.join(ORG_FILE_NAME));
    }
    out
}

impl OrgSettings {
    /// Aucun réglage.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Les raccourcis globaux du presse-papiers sont interdits.
    pub fn hotkeys_forbidden(&self) -> bool {
        self.global_hotkeys == Some(false)
    }

    /// Réglages lisibles, pour « À propos » : (libellé, valeur). Les valeurs
    /// imposées finissent par « (fixé) », les autres par « (proposé) ».
    pub fn summary(&self) -> Vec<(&'static str, String)> {
        let mut out = Vec::new();
        if let Some(o) = &self.organization {
            out.push(("Organisation", o.clone()));
        }
        if let Some(r) = self.recipient {
            out.push(("Destinataire proposé", r.label().to_owned()));
        }
        if let Some(m) = self.retention_months {
            out.push(("Conservation de la clé proposée", format!("{m} mois")));
        }
        if let Some(d) = &self.keys_dir {
            out.push(("Dossier des clés", d.display().to_string()));
        }
        if let Some(k) = self.k_min {
            out.push(("Nombre minimal de personnes pareilles", k.to_string()));
        }
        if let Some(on) = self.global_hotkeys {
            let v = if on { "autorisés" } else { "désactivés" };
            out.push(("Raccourcis globaux du presse-papiers", v.to_owned()));
        }
        if let Some(l) = &self.shared_library {
            out.push(("Bibliothèque de termes commune", l.display().to_string()));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("anonymiseur-org-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::create_dir_all(&d);
        d
    }

    const FULL: &str = r#"{
        "organisation": "Association Exemple",
        "destinataire": "ia_organisation",
        "duree_conservation_mois": 6,
        "dossier_des_cles": "D:/Partage/Clés",
        "taille_de_groupe_minimale": 10,
        "raccourcis_globaux": false,
        "bibliotheque_commune": "D:/Partage/Commune.anonlib"
    }"#;

    #[test]
    fn every_field_is_read() {
        let org = parse(FULL).unwrap_or_default();
        assert_eq!(org.organization.as_deref(), Some("Association Exemple"));
        assert_eq!(org.recipient, Some(Recipient::OrganizationAi));
        assert_eq!(org.retention_months, Some(6));
        assert_eq!(org.keys_dir, Some(PathBuf::from("D:/Partage/Clés")));
        assert_eq!(org.k_min, Some(10));
        assert!(org.hotkeys_forbidden());
        assert_eq!(
            org.shared_library,
            Some(PathBuf::from("D:/Partage/Commune.anonlib"))
        );
        assert_eq!(org.summary().len(), 7);
        // Debug : ni chemin ni nom.
        let dbg = format!("{org:?}");
        assert!(!dbg.contains("Partage") && !dbg.contains("Exemple"));
        // Tous les champs sont facultatifs.
        assert_eq!(parse("{}"), Some(OrgSettings::default()));
        assert!(parse("{}").is_some_and(|o| o.is_empty()));
    }

    #[test]
    fn invalid_files_are_refused() {
        for bad in [
            "",
            "{ pas du json",
            r#"{"inconnu": 1}"#,
            r#"{"destinataire": "tout le monde"}"#,
            r#"{"taille_de_groupe_minimale": 2}"#,
            r#"{"taille_de_groupe_minimale": 7}"#,
            r#"{"duree_conservation_mois": 36}"#,
            r#"{"organisation": "   "}"#,
            r#"{"dossier_des_cles": ""}"#,
            r#"{"raccourcis_globaux": "non"}"#,
            "[]",
        ] {
            assert_eq!(parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn first_present_file_wins_and_invalid_is_reported() {
        let dir = temp("chargement");
        let beside = dir.join("exe").join(ORG_FILE_NAME);
        let machine = dir.join("machine").join(ORG_FILE_NAME);
        assert_eq!(load(&[beside.clone(), machine.clone()]), OrgLoad::Absent);
        let _ = std::fs::create_dir_all(machine.parent().unwrap_or(&dir));
        let _ = std::fs::write(&machine, r#"{"taille_de_groupe_minimale": 20}"#);
        assert!(matches!(
            load(&[beside.clone(), machine.clone()]),
            OrgLoad::Loaded(o) if o.k_min == Some(20)
        ));
        // À côté de l'exécutable : il passe avant celui de la machine.
        let _ = std::fs::create_dir_all(beside.parent().unwrap_or(&dir));
        let _ = std::fs::write(&beside, r#"{"organisation": "Exemple"}"#);
        assert!(matches!(
            load(&[beside.clone(), machine.clone()]),
            OrgLoad::Loaded(o) if o.organization.as_deref() == Some("Exemple") && o.k_min.is_none()
        ));
        // Invalide : signalé, pas remplacé par le suivant.
        let _ = std::fs::write(&beside, "{ abîmé");
        assert_eq!(load(&[beside, machine]), OrgLoad::Invalid);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn candidates_start_next_to_the_executable() {
        let c = candidates();
        assert!(c.first().is_some_and(|p| p.ends_with(ORG_FILE_NAME)));
        if cfg!(windows) || cfg!(target_os = "macos") {
            assert_eq!(c.len(), 2);
        }
    }
}
