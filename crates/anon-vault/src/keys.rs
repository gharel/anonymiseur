//! « Mes clés » : les fichiers `.anonmap` d'un dossier de clés, et leur
//! échéance de conservation.
//!
//! L'échéance (`Session::keep_until`) est dans la partie chiffrée de la clé :
//! l'en-tête ne l'expose pas (son format ne change pas). Elle n'est donc lue
//! qu'en déchiffrant la clé, avec la phrase de passe rangée dans le trousseau,
//! et seulement à la demande ([`read_deadline`]). Une clé dont la phrase n'est
//! pas retenue garde son échéance secrète.
//!
//! Aucune fonction ne panique ; un fichier illisible est ignoré ou signalé,
//! sans son contenu (invariant 3).

use crate::keychain::{SecretStore, key_id};
use crate::retention::{date_of, is_past};
use std::fmt;
use std::path::{Path, PathBuf};

/// Extension des clés de restauration.
pub const MAP_EXTENSION: &str = "anonmap";
/// Nombre maximal de clés listées dans un dossier (les plus récentes).
pub const MAX_LISTED_KEYS: usize = 500;

/// Une clé du dossier.
#[derive(Clone, PartialEq, Eq)]
pub struct KeyFile {
    pub path: PathBuf,
    /// Nom du fichier, montré à l'utilisateur.
    pub name: String,
    /// Date de dernière modification, `AAAA-MM-JJ` (UTC).
    pub modified: Option<String>,
    /// Taille en octets.
    pub size: u64,
}

impl fmt::Debug for KeyFile {
    /// Ni le nom ni le chemin : l'utilisateur a pu renommer la clé.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KeyFile")
            .field("modified", &self.modified)
            .field("size", &self.size)
            .finish_non_exhaustive()
    }
}

/// Liste les fichiers `.anonmap` de `dir` (sans descendre dans les
/// sous-dossiers ni suivre les liens), des plus récents aux plus anciens, puis
/// par nom. Un dossier absent ou illisible donne une liste vide.
pub fn list_keys(dir: &Path) -> Vec<KeyFile> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut keys: Vec<(Option<std::time::SystemTime>, KeyFile)> = entries
        .filter_map(Result::ok)
        .filter_map(|e| {
            let path = e.path();
            let is_map = path
                .extension()
                .and_then(|x| x.to_str())
                .is_some_and(|x| x.eq_ignore_ascii_case(MAP_EXTENSION));
            // `file_type` ne suit pas les liens : un lien n'est pas listé.
            let file = e.file_type().ok().is_some_and(|t| t.is_file());
            if !is_map || !file {
                return None;
            }
            let meta = e.metadata().ok()?;
            let time = meta.modified().ok();
            Some((
                time,
                KeyFile {
                    name: e.file_name().to_string_lossy().into_owned(),
                    path,
                    modified: time.map(date_of),
                    size: meta.len(),
                },
            ))
        })
        .collect();
    keys.sort_by(|(ta, a), (tb, b)| tb.cmp(ta).then_with(|| a.name.cmp(&b.name)));
    keys.truncate(MAX_LISTED_KEYS);
    keys.into_iter().map(|(_, k)| k).collect()
}

/// Échéance d'une clé, lue à la demande.
#[derive(Clone, PartialEq, Eq)]
pub enum Deadline {
    /// Clé ouverte avec la phrase du trousseau : sa date de fin de
    /// conservation (`AAAA-MM-JJ`), ou `None` si la clé n'en a pas.
    Known(Option<String>),
    /// La phrase de passe n'est pas dans le trousseau : l'échéance reste
    /// secrète jusqu'à l'ouverture de la clé.
    NotRemembered,
    /// Fichier illisible, ou phrase du trousseau refusée.
    Unreadable,
}

impl fmt::Debug for Deadline {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Deadline::Known(d) => f.debug_tuple("Known").field(d).finish(),
            Deadline::NotRemembered => f.write_str("NotRemembered"),
            Deadline::Unreadable => f.write_str("Unreadable"),
        }
    }
}

impl Deadline {
    /// L'échéance est connue et dépassée à la date `today` (`AAAA-MM-JJ`).
    pub fn is_past(&self, today: &str) -> bool {
        matches!(self, Deadline::Known(Some(d)) if is_past(d, today))
    }
}

/// Phrase de passe de la clé `bytes` retenue dans le trousseau, s'il y en a une.
pub fn is_remembered(bytes: &[u8], store: &dyn SecretStore) -> bool {
    key_id(bytes)
        .and_then(|id| store.recall(&id).ok().flatten())
        .is_some()
}

/// Lit l'échéance de la clé `bytes` en la déchiffrant avec la phrase de passe
/// du trousseau (dérivation Argon2id : une fraction de seconde par clé).
pub fn read_deadline(bytes: &[u8], store: &dyn SecretStore) -> Deadline {
    let Some(id) = key_id(bytes) else {
        return Deadline::Unreadable;
    };
    let password = match store.recall(&id) {
        Ok(Some(p)) => p,
        Ok(None) => return Deadline::NotRemembered,
        Err(_) => return Deadline::Unreadable,
    };
    match crate::open(bytes, &password) {
        Ok(session) => Deadline::Known(session.keep_until),
        Err(_) => Deadline::Unreadable,
    }
}

/// Échéance de la clé du fichier `path` (voir [`read_deadline`]).
pub fn read_deadline_at(path: &Path, store: &dyn SecretStore) -> Deadline {
    match std::fs::read(path) {
        Ok(bytes) => read_deadline(&bytes, store),
        Err(_) => Deadline::Unreadable,
    }
}

/// Nombre de clés de `dir` dont la phrase est dans le trousseau et dont la
/// durée de conservation est dépassée à la date `today`. Les clés dont la
/// phrase n'est pas retenue ne sont pas déchiffrées (elles ne comptent pas).
pub fn count_expired(dir: &Path, store: &dyn SecretStore, today: &str) -> usize {
    list_keys(dir)
        .iter()
        .filter(|k| read_deadline_at(&k.path, store).is_past(today))
        .count()
}

/// Détruit une clé : supprime le fichier, puis oublie sa phrase de passe dans
/// le trousseau. Renvoie (fichier supprimé, phrase oubliée). Un fichier
/// absent compte comme supprimé ; un fichier qui ne peut pas l'être laisse
/// tout en place (la phrase reste retenue).
pub fn destroy(path: &Path, store: Option<&dyn SecretStore>) -> (bool, bool) {
    let id = std::fs::read(path).ok().and_then(|b| key_id(&b));
    let file = match std::fs::remove_file(path) {
        Ok(()) => true,
        Err(e) => e.kind() == std::io::ErrorKind::NotFound,
    };
    if !file {
        return (false, false);
    }
    let forgotten = match (store, id) {
        (Some(s), Some(id)) => s.forget(&id).is_ok(),
        _ => true,
    };
    (true, forgotten)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::keychain::MemoryStore;
    use anon_core::Session;

    /// Dossier temporaire propre au test (jamais le vrai dossier des clés).
    fn temp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("anon-vault-cles-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn sealed(keep_until: Option<&str>, password: &str) -> Vec<u8> {
        let session = Session {
            keep_until: keep_until.map(str::to_owned),
            ..Session::new()
        };
        crate::seal_fast_for_tests(&session, password).unwrap()
    }

    #[test]
    fn lists_only_key_files_newest_first() {
        let dir = temp("liste");
        std::fs::write(dir.join("a.anonmap"), b"x").unwrap();
        std::fs::write(dir.join("notes.txt"), b"x").unwrap();
        std::fs::create_dir_all(dir.join("sous.anonmap")).unwrap();
        std::fs::write(dir.join("B.ANONMAP"), b"xyz").unwrap();
        let keys = list_keys(&dir);
        let names: Vec<&str> = keys.iter().map(|k| k.name.as_str()).collect();
        assert_eq!(names.len(), 2, "{names:?}");
        assert!(names.contains(&"a.anonmap") && names.contains(&"B.ANONMAP"));
        let b = keys.iter().find(|k| k.name == "B.ANONMAP").unwrap();
        assert_eq!(b.size, 3);
        assert_eq!(b.modified.as_deref().map(str::len), Some(10));
        // Debug sans le nom du fichier.
        assert!(!format!("{b:?}").contains("ANONMAP"));
        assert!(list_keys(&dir.join("absent")).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn deadline_needs_the_remembered_phrase() {
        let store = MemoryStore::new();
        let bytes = sealed(Some("2026-01-31"), "phrase-de-test-12");
        assert_eq!(read_deadline(&bytes, &store), Deadline::NotRemembered);
        assert!(!is_remembered(&bytes, &store));
        let id = key_id(&bytes).unwrap();
        store.remember(&id, "phrase-de-test-12").unwrap();
        assert!(is_remembered(&bytes, &store));
        let d = read_deadline(&bytes, &store);
        assert_eq!(d, Deadline::Known(Some("2026-01-31".into())));
        assert!(d.is_past("2026-02-01"));
        assert!(!d.is_past("2026-01-31"));
        // Phrase du trousseau refusée, fichier qui n'est pas une clé.
        store.remember(&id, "autre").unwrap();
        assert_eq!(read_deadline(&bytes, &store), Deadline::Unreadable);
        assert_eq!(read_deadline(b"pas une cle", &store), Deadline::Unreadable);
        assert!(!Deadline::NotRemembered.is_past("2099-01-01"));
    }

    #[test]
    fn counts_expired_remembered_keys_only() {
        let dir = temp("echues");
        let store = MemoryStore::new();
        let cases = [
            ("echue.anonmap", Some("2026-01-01"), true),
            ("valide.anonmap", Some("2027-01-01"), true),
            ("sans-date.anonmap", None, true),
            ("non-retenue.anonmap", Some("2020-01-01"), false),
        ];
        for (name, until, remember) in cases {
            let bytes = sealed(until, "phrase-de-test-34");
            if remember {
                store
                    .remember(&key_id(&bytes).unwrap(), "phrase-de-test-34")
                    .unwrap();
            }
            std::fs::write(dir.join(name), &bytes).unwrap();
        }
        assert_eq!(count_expired(&dir, &store, "2026-06-01"), 1);
        assert_eq!(count_expired(&dir, &store, "2027-06-01"), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn destroy_removes_the_file_and_the_phrase() {
        let dir = temp("detruire");
        let store = MemoryStore::new();
        let bytes = sealed(None, "phrase-de-test-56");
        let id = key_id(&bytes).unwrap();
        store.remember(&id, "phrase-de-test-56").unwrap();
        let path = dir.join("cle.anonmap");
        std::fs::write(&path, &bytes).unwrap();
        assert_eq!(destroy(&path, Some(&store)), (true, true));
        assert!(!path.exists());
        assert_eq!(store.recall(&id).unwrap(), None);
        // Déjà absent : rien à faire, sans erreur.
        assert_eq!(destroy(&path, Some(&store)), (true, true));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
