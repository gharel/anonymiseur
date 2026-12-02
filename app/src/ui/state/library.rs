//! Bibliothèque de termes : les listes « Toujours masquer » et « Ne jamais
//! masquer », conservées d'une session à l'autre dans un fichier `.anonlib`
//! chiffré (`anon_vault::library`). Sans egui : l'état, les écritures et les
//! lectures se testent seuls, avec un trousseau en mémoire et un dossier
//! temporaire.
//!
//! La bibliothèque en mémoire reflète toujours les listes de l'application. Elle
//! n'est écrite que si l'utilisateur l'a demandé ([`Persistence::Stored`]) : la
//! phrase de passe est alors dans le trousseau du système, sous un identifiant
//! fixe. Si le fichier existe mais que sa phrase manque ([`Persistence::Locked`]),
//! rien n'est jamais écrit tant qu'il n'est pas ouvert : une bibliothèque
//! existante n'est pas remplacée par des listes vides.

use anon_core::EntityKind;
use anon_vault::keychain::SecretStore;
use anon_vault::library::{
    LIBRARY_KEY_ID, Library, LibraryKey, is_library, open_library, open_library_key, seal_library,
    write_atomic,
};
use anon_vault::{DEFAULT_PASSPHRASE_WORDS, VaultError, try_generate_passphrase};
use std::path::{Path, PathBuf};

/// « Toujours masquer » : terme et type.
pub type AlwaysList = Vec<(String, EntityKind)>;

/// Où en est la conservation des listes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Persistence {
    /// Rien n'a été proposé : la fenêtre « Conserver cette liste ? » s'ouvre à
    /// la première valeur ajoutée.
    Unasked,
    /// « Ne pas conserver » : les listes durent jusqu'à la fermeture de
    /// l'application.
    SessionOnly,
    /// Fichier et phrase de passe connus : chaque modification est écrite.
    Stored,
    /// Le fichier existe, mais sa phrase n'est pas dans le trousseau (ou il est
    /// illisible) : on le laisse intact en attendant la phrase.
    Locked,
}

/// Issue de la recherche d'une bibliothèque au démarrage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Startup {
    /// Pas de fichier : première utilisation.
    Fresh,
    /// Fichier ouvert avec la phrase du trousseau : listes chargées.
    Loaded,
    /// Fichier présent, phrase absente ou refusée.
    Locked,
}

/// Importation en cours : fichier choisi, phrase saisie.
#[derive(Clone, PartialEq, Eq)]
pub struct ImportDraft {
    pub path: PathBuf,
    /// Nom du fichier choisi, seul montré.
    pub file: String,
    pub phrase: String,
    pub error: Option<String>,
}

impl std::fmt::Debug for ImportDraft {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ImportDraft")
    }
}

/// Copie exportée pour un collègue : sa phrase de passe, montrée une fois.
#[derive(Clone, PartialEq, Eq)]
pub struct Exported {
    pub phrase: String,
    /// Nom du fichier écrit.
    pub file: String,
}

impl std::fmt::Debug for Exported {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Exported")
    }
}

/// État de la bibliothèque de termes.
pub struct LibraryState {
    /// Les deux listes, miroir de celles de l'application.
    pub library: Library,
    /// Emplacement du fichier, s'il est connu.
    pub path: Option<PathBuf>,
    pub persistence: Persistence,
    /// Clé dérivée à l'ouverture ou à la création, tenue en mémoire pour
    /// réécrire le fichier sans refaire la dérivation Argon2id : l'interface ne
    /// se fige pas à chaque modification. Effacée à sa libération ; la phrase
    /// de passe, elle, n'est pas gardée.
    key: Option<LibraryKey>,
    /// Listes de l'application telles que la bibliothèque les a vues.
    synced: (AlwaysList, Vec<String>),
    /// Fenêtre « Conserver cette liste pour les prochaines fois ? » ouverte.
    pub asking: bool,
    /// Panneau « Bibliothèque de termes » ouvert.
    pub open: bool,
    /// Phrase saisie pour ouvrir une bibliothèque fermée, et son erreur.
    pub unlock_phrase: String,
    pub unlock_error: Option<String>,
    /// Importation en cours.
    pub import: Option<ImportDraft>,
    /// Dernière copie exportée.
    pub exported: Option<Exported>,
    /// Bibliothèque commune fixée par l'organisation (lecture seule).
    pub shared: Option<SharedLibrary>,
}

impl std::fmt::Debug for LibraryState {
    /// Jamais un terme ni la phrase de passe.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LibraryState")
            .field("persistence", &self.persistence)
            .field("library", &self.library)
            .finish_non_exhaustive()
    }
}

impl Default for LibraryState {
    fn default() -> Self {
        Self {
            library: Library::new(),
            path: None,
            persistence: Persistence::Unasked,
            key: None,
            synced: (Vec::new(), Vec::new()),
            asking: false,
            open: false,
            unlock_phrase: String::new(),
            unlock_error: None,
            import: None,
            exported: None,
            shared: None,
        }
    }
}

/// Message d'une erreur du coffre, dans le vocabulaire de la bibliothèque.
pub fn message(e: &VaultError) -> String {
    match e {
        VaultError::WrongPassword => {
            "Phrase de passe incorrecte. Vérifiez les majuscules et les tirets.".to_owned()
        }
        VaultError::NotALibrary | VaultError::NotAVault => {
            "Ce fichier n'est pas une bibliothèque de termes Anonymiseur.".to_owned()
        }
        VaultError::Corrupt => "Le fichier est abîmé ou incomplet.".to_owned(),
        other => other.to_string(),
    }
}

/// Texte quand le fichier ne peut pas être écrit.
pub const WRITE_FAILED: &str = "Écriture impossible à cet endroit.";
/// Texte quand le fichier ne peut pas être lu.
pub const READ_FAILED: &str = "Lecture impossible : le fichier a peut-être été déplacé.";
/// Texte quand le trousseau manque.
pub const NO_KEYCHAIN: &str =
    "Le trousseau du système n'est pas disponible : la phrase de passe ne peut pas être retenue.";

impl LibraryState {
    /// Cherche la bibliothèque à `path` et l'ouvre avec la phrase du trousseau.
    pub fn startup(&mut self, path: Option<PathBuf>, store: Option<&dyn SecretStore>) -> Startup {
        self.path = path;
        let Some(path) = self.path.clone() else {
            return Startup::Fresh;
        };
        let bytes = match std::fs::read(&path) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Startup::Fresh,
            Err(_) => {
                self.persistence = Persistence::Locked;
                self.unlock_error = Some(READ_FAILED.to_owned());
                return Startup::Locked;
            }
        };
        self.persistence = Persistence::Locked;
        if !is_library(&bytes) {
            self.unlock_error = Some(message(&VaultError::NotALibrary));
            return Startup::Locked;
        }
        let phrase = store.and_then(|s| s.recall(LIBRARY_KEY_ID).ok().flatten());
        let Some(phrase) = phrase else {
            return Startup::Locked;
        };
        match open_library_key(&bytes, phrase.as_str()) {
            Ok((library, key)) => {
                self.synced = (library.always_terms(), library.never_terms());
                self.library = library;
                self.key = Some(key);
                self.persistence = Persistence::Stored;
                Startup::Loaded
            }
            Err(e) => {
                self.unlock_error = Some(message(&e));
                Startup::Locked
            }
        }
    }

    /// Les listes à donner à l'application.
    pub fn lists(&self) -> (AlwaysList, Vec<String>) {
        (self.library.always_terms(), self.library.never_terms())
    }

    /// Aligne la bibliothèque sur les listes de l'application. Vrai si elles ont
    /// changé depuis le dernier passage.
    pub fn sync(&mut self, always: &[(String, EntityKind)], never: &[String], today: &str) -> bool {
        if self.synced.0 == always && self.synced.1 == never {
            return false;
        }
        self.library.set_lists(always, never, today);
        self.synced = (always.to_vec(), never.to_vec());
        true
    }

    /// Lancer la proposition de conservation : la bibliothèque a du contenu, et
    /// rien n'a encore été décidé.
    pub fn should_offer(&self) -> bool {
        self.persistence == Persistence::Unasked && !self.library.is_empty()
    }

    /// Réécrit le fichier si la bibliothèque est conservée ; sans effet sinon.
    /// Avec la clé gardée en mémoire : pas de nouvelle dérivation.
    pub fn persist(&self) -> Result<(), String> {
        if self.persistence != Persistence::Stored {
            return Ok(());
        }
        let (Some(path), Some(key)) = (&self.path, &self.key) else {
            return Ok(());
        };
        let bytes = key.seal(&self.library).map_err(|e| message(&e))?;
        write_atomic(path, &bytes).map_err(|_| WRITE_FAILED.to_owned())
    }

    /// « Conserver » : phrase générée, rangée dans le trousseau, fichier écrit à
    /// `path`. Un fichier existant n'est jamais remplacé.
    pub fn keep(&mut self, path: PathBuf, store: Option<&dyn SecretStore>) -> Result<(), String> {
        let store = store.ok_or_else(|| NO_KEYCHAIN.to_owned())?;
        if path.exists() {
            return Err("Un fichier existe déjà à cet emplacement.".to_owned());
        }
        let phrase = try_generate_passphrase(DEFAULT_PASSPHRASE_WORDS).map_err(|e| message(&e))?;
        let key = LibraryKey::derive(&phrase).map_err(|e| message(&e))?;
        let bytes = key.seal(&self.library).map_err(|e| message(&e))?;
        store
            .remember(LIBRARY_KEY_ID, &phrase)
            .map_err(|e| message(&e))?;
        if write_atomic(&path, &bytes).is_err() {
            let _ = store.forget(LIBRARY_KEY_ID);
            return Err(WRITE_FAILED.to_owned());
        }
        self.path = Some(path);
        self.key = Some(key);
        self.persistence = Persistence::Stored;
        self.asking = false;
        Ok(())
    }

    /// « Ne pas conserver ».
    pub fn session_only(&mut self) {
        self.asking = false;
        if self.persistence == Persistence::Unasked {
            self.persistence = Persistence::SessionOnly;
        }
    }

    /// Ouvre la bibliothèque fermée avec `phrase` : les listes du fichier et
    /// celles de la session sont réunies, le fichier est réécrit, la phrase est
    /// retenue dans le trousseau. `Ok(Some(raison))` : ouverte, mais phrase non
    /// retenue.
    pub fn unlock(
        &mut self,
        phrase: &str,
        store: Option<&dyn SecretStore>,
    ) -> Result<Option<String>, String> {
        let path = self.path.clone().ok_or_else(|| READ_FAILED.to_owned())?;
        let bytes = std::fs::read(&path).map_err(|_| READ_FAILED.to_owned())?;
        let (mut merged, key) = open_library_key(&bytes, phrase).map_err(|e| message(&e))?;
        merged.merge(&self.library);
        self.library = merged;
        self.key = Some(key);
        self.persistence = Persistence::Stored;
        self.unlock_error = None;
        self.unlock_phrase.clear();
        let remembered = match store {
            Some(s) => s
                .remember(LIBRARY_KEY_ID, phrase)
                .err()
                .map(|e| message(&e)),
            None => Some(NO_KEYCHAIN.to_owned()),
        };
        self.persist()?;
        Ok(remembered)
    }

    /// Fusionne les listes d'un fichier `.anonlib` reçu d'un collègue. Renvoie le
    /// nombre de termes ajoutés.
    pub fn import(&mut self, bytes: &[u8], phrase: &str) -> Result<usize, String> {
        let other = open_library(bytes, phrase).map_err(|e| message(&e))?;
        Ok(self.library.merge(&other))
    }

    /// Copie à transmettre : le fichier, scellé avec une phrase de passe neuve
    /// (celle de la bibliothèque personnelle ne sort pas), et cette phrase.
    pub fn export(&self) -> Result<(Vec<u8>, String), String> {
        let phrase = try_generate_passphrase(DEFAULT_PASSPHRASE_WORDS).map_err(|e| message(&e))?;
        let bytes = seal_library(&self.library, &phrase).map_err(|e| message(&e))?;
        Ok((bytes, phrase))
    }

    /// Déplace le fichier vers `new_path` (sans le rouvrir : mêmes octets). Un
    /// fichier existant à la destination n'est jamais remplacé.
    pub fn move_to(&mut self, new_path: PathBuf) -> Result<(), String> {
        if new_path.exists() {
            return Err("Une bibliothèque existe déjà à cet endroit.".to_owned());
        }
        if let Some(old) = self.path.clone()
            && old.exists()
        {
            if let Some(dir) = new_path.parent() {
                std::fs::create_dir_all(dir).map_err(|_| WRITE_FAILED.to_owned())?;
            }
            std::fs::copy(&old, &new_path).map_err(|_| WRITE_FAILED.to_owned())?;
            let _ = std::fs::remove_file(&old);
        }
        self.path = Some(new_path);
        Ok(())
    }
}

/// Emplacement montré à l'écran : « Documents › Anonymiseur › Bibliothèque.anonlib »
/// à l'emplacement habituel, sinon le dossier choisi. Jamais le dossier personnel.
pub fn place(path: &Path) -> String {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let parent = path
        .parent()
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    if parent == crate::ui::platform::LIBRARY_SUBDIR {
        format!("Documents › {parent} › {name}")
    } else {
        format!("dossier « {parent} », fichier {name}")
    }
}

// ---------------------------------------------------------------------------
// Bibliothèque commune (réglages d'organisation)
// ---------------------------------------------------------------------------

/// Identifiant, dans le trousseau, de la phrase de la bibliothèque commune.
pub const SHARED_KEY_ID: &str = "bibliotheque-commune";

/// Où en est la bibliothèque commune.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SharedStatus {
    /// Fichier introuvable ou illisible.
    Missing,
    /// Fichier présent ; sa phrase n'est pas dans le trousseau (ou refusée).
    Locked,
    /// Ouverte : ses listes s'ajoutent à celles de l'utilisateur.
    Open,
}

/// Bibliothèque de termes commune, fixée par l'organisation : ouverte en
/// lecture seule, jamais écrite. Ses listes s'ajoutent à l'analyse sans entrer
/// dans la bibliothèque personnelle.
#[derive(Clone, PartialEq, Eq)]
pub struct SharedLibrary {
    pub path: PathBuf,
    pub status: SharedStatus,
    pub always: AlwaysList,
    pub never: Vec<String>,
    /// Phrase saisie pour l'ouvrir, et son erreur.
    pub phrase: String,
    pub error: Option<String>,
}

impl std::fmt::Debug for SharedLibrary {
    /// Ni terme, ni phrase, ni chemin.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SharedLibrary")
            .field("status", &self.status)
            .field("always", &self.always.len())
            .field("never", &self.never.len())
            .finish_non_exhaustive()
    }
}

impl SharedLibrary {
    /// Cherche la bibliothèque commune à `path` et l'ouvre avec la phrase du
    /// trousseau, s'il la connaît.
    pub fn startup(path: PathBuf, store: Option<&dyn SecretStore>) -> Self {
        let mut s = Self {
            path,
            status: SharedStatus::Missing,
            always: Vec::new(),
            never: Vec::new(),
            phrase: String::new(),
            error: None,
        };
        let Ok(bytes) = std::fs::read(&s.path) else {
            s.error = Some(READ_FAILED.to_owned());
            return s;
        };
        s.status = SharedStatus::Locked;
        if !is_library(&bytes) {
            s.error = Some(message(&VaultError::NotALibrary));
            return s;
        }
        let phrase = store.and_then(|st| st.recall(SHARED_KEY_ID).ok().flatten());
        if let Some(phrase) = phrase {
            match open_library(&bytes, phrase.as_str()) {
                Ok(lib) => s.loaded(&lib),
                Err(e) => s.error = Some(message(&e)),
            }
        }
        s
    }

    fn loaded(&mut self, lib: &Library) {
        self.always = lib.always_terms();
        self.never = lib.never_terms();
        self.status = SharedStatus::Open;
        self.error = None;
        self.phrase.clear();
    }

    /// Ouvre la bibliothèque commune avec la phrase saisie, et la retient dans
    /// le trousseau. `Ok(Some(raison))` : ouverte, mais phrase non retenue.
    pub fn unlock(&mut self, store: Option<&dyn SecretStore>) -> Result<Option<String>, String> {
        let bytes = std::fs::read(&self.path).map_err(|_| READ_FAILED.to_owned())?;
        let phrase = self.phrase.clone();
        let lib = open_library(&bytes, &phrase).map_err(|e| message(&e))?;
        self.loaded(&lib);
        Ok(match store {
            Some(s) => s
                .remember(SHARED_KEY_ID, &phrase)
                .err()
                .map(|e| message(&e)),
            None => Some(NO_KEYCHAIN.to_owned()),
        })
    }

    /// Nombre de termes des deux listes.
    pub fn terms(&self) -> usize {
        self.always.len().saturating_add(self.never.len())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use anon_vault::keychain::MemoryStore;
    use anon_vault::library::LIBRARY_FILE_NAME;

    /// Bibliothèque commune : lue avec la phrase du trousseau, ou ouverte avec
    /// la phrase saisie (puis retenue) ; jamais écrite.
    #[test]
    fn the_shared_library_is_read_only() {
        let d = dir("commune");
        let path = d.join("Commune.anonlib");
        let store = MemoryStore::new();
        let missing = SharedLibrary::startup(path.clone(), Some(&store));
        assert_eq!(missing.status, SharedStatus::Missing);
        let mut lib = Library::new();
        lib.add_always("Projet Nautilus", EntityKind::Societe, TODAY);
        lib.add_never("Bonjour", TODAY);
        let bytes = seal_library(&lib, "phrase-commune-12").unwrap();
        std::fs::write(&path, &bytes).unwrap();
        let mut locked = SharedLibrary::startup(path.clone(), Some(&store));
        assert_eq!(locked.status, SharedStatus::Locked);
        assert_eq!(locked.terms(), 0);
        locked.phrase = "mauvaise".into();
        assert!(locked.unlock(Some(&store)).is_err());
        assert_eq!(locked.status, SharedStatus::Locked);
        locked.phrase = "phrase-commune-12".into();
        assert_eq!(locked.unlock(Some(&store)), Ok(None));
        assert_eq!(locked.status, SharedStatus::Open);
        assert_eq!(
            locked.always,
            vec![("Projet Nautilus".to_owned(), EntityKind::Societe)]
        );
        assert_eq!(locked.never, vec!["Bonjour".to_owned()]);
        assert!(locked.phrase.is_empty());
        // Au démarrage suivant, la phrase retenue l'ouvre en silence.
        let open = SharedLibrary::startup(path.clone(), Some(&store));
        assert_eq!(open.status, SharedStatus::Open);
        assert_eq!(open.terms(), 2);
        // Jamais écrite.
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        let dbg = format!("{open:?}");
        assert!(!dbg.contains("Nautilus") && !dbg.contains("Commune"));
    }

    const TODAY: &str = "2026-12-02";

    fn dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "anonymiseur-bibliotheque-{tag}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn lists() -> (AlwaysList, Vec<String>) {
        (
            vec![
                ("Projet Nautilus".to_owned(), EntityKind::Societe),
                ("Anse Vata".to_owned(), EntityKind::Lieu),
            ],
            vec!["Bonjour".to_owned()],
        )
    }

    fn kept(path: &Path, store: &MemoryStore) -> LibraryState {
        let mut s = LibraryState::default();
        let (always, never) = lists();
        assert!(s.sync(&always, &never, TODAY));
        assert!(s.should_offer());
        s.keep(path.to_path_buf(), Some(store)).unwrap();
        s
    }

    /// Deux écritures successives (clé gardée en mémoire, sans nouvelle
    /// dérivation) se relisent avec la phrase d'origine du trousseau ; une
    /// bibliothèque rouverte au démarrage s'écrit de même.
    #[test]
    fn successive_writes_open_with_the_original_phrase() {
        let d = dir("ecritures");
        let path = d.join(LIBRARY_FILE_NAME);
        let store = MemoryStore::new();
        let mut s = kept(&path, &store);
        let phrase = store.recall(LIBRARY_KEY_ID).unwrap().unwrap();
        let (mut always, mut never) = lists();
        always.push(("Koné".to_owned(), EntityKind::Lieu));
        assert!(s.sync(&always, &never, TODAY));
        s.persist().unwrap();
        let first = std::fs::read(&path).unwrap();
        assert_eq!(open_library(&first, phrase.as_str()).unwrap(), s.library);
        never.push("Merci".to_owned());
        assert!(s.sync(&always, &never, TODAY));
        s.persist().unwrap();
        let second = std::fs::read(&path).unwrap();
        assert_ne!(first, second);
        assert_eq!(open_library(&second, phrase.as_str()).unwrap(), s.library);
        // Rouverte au démarrage, la bibliothèque s'écrit encore avec sa phrase.
        let mut again = LibraryState::default();
        assert_eq!(
            again.startup(Some(path.clone()), Some(&store)),
            Startup::Loaded
        );
        always.remove(0);
        assert!(again.sync(&always, &never, TODAY));
        again.persist().unwrap();
        let third = std::fs::read(&path).unwrap();
        assert_eq!(
            open_library(&third, phrase.as_str()).unwrap(),
            again.library
        );
        assert!(!format!("{again:?}").contains(phrase.as_str()));
    }

    #[test]
    fn keeping_writes_an_encrypted_file_and_remembers_the_phrase() {
        let d = dir("creation");
        let path = d.join("Anonymiseur").join(LIBRARY_FILE_NAME);
        let store = MemoryStore::new();
        let s = kept(&path, &store);
        assert_eq!(s.persistence, Persistence::Stored);
        let bytes = std::fs::read(&path).unwrap();
        assert!(is_library(&bytes));
        assert!(
            !String::from_utf8_lossy(&bytes).contains("Nautilus"),
            "le fichier est chiffré"
        );
        let phrase = store.recall(LIBRARY_KEY_ID).unwrap().unwrap();
        assert_eq!(open_library(&bytes, phrase.as_str()).unwrap(), s.library);
        // Aucun fichier temporaire ne reste à côté.
        let names: Vec<_> = std::fs::read_dir(path.parent().unwrap())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names.len(), 1);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_library_is_loaded_silently_at_startup() {
        let d = dir("demarrage");
        let path = d.join(LIBRARY_FILE_NAME);
        let store = MemoryStore::new();
        let first = kept(&path, &store);
        let mut next = LibraryState::default();
        assert_eq!(next.startup(Some(path), Some(&store)), Startup::Loaded);
        assert_eq!(next.persistence, Persistence::Stored);
        assert_eq!(next.lists(), lists());
        assert_eq!(next.library, first.library);
        // Les listes de l'application sont déjà alignées : rien à écrire.
        let (always, never) = next.lists();
        assert!(!next.sync(&always, &never, TODAY));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn no_file_is_a_fresh_start() {
        let d = dir("neuve");
        let mut s = LibraryState::default();
        let missing = d.join(LIBRARY_FILE_NAME);
        assert_eq!(
            s.startup(Some(missing), Some(&MemoryStore::new())),
            Startup::Fresh
        );
        assert_eq!(s.persistence, Persistence::Unasked);
        assert_eq!(s.startup(None, None), Startup::Fresh);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_change_rewrites_the_file_and_a_removal_too() {
        let d = dir("modification");
        let path = d.join(LIBRARY_FILE_NAME);
        let store = MemoryStore::new();
        let mut s = kept(&path, &store);
        let (mut always, mut never) = lists();
        never.push("Merci".to_owned());
        always.remove(0);
        assert!(s.sync(&always, &never, TODAY));
        s.persist().unwrap();
        let phrase = store.recall(LIBRARY_KEY_ID).unwrap().unwrap();
        let on_disk = open_library(&std::fs::read(&path).unwrap(), phrase.as_str()).unwrap();
        assert_eq!(on_disk.always_terms(), always);
        assert_eq!(on_disk.never_terms(), never);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn without_the_phrase_the_library_is_locked_and_never_overwritten() {
        let d = dir("fermee");
        let path = d.join(LIBRARY_FILE_NAME);
        let store = MemoryStore::new();
        let first = kept(&path, &store);
        let before = std::fs::read(&path).unwrap();
        // Autre trousseau (autre ordinateur) : la phrase manque.
        let mut s = LibraryState::default();
        assert_eq!(
            s.startup(Some(path.clone()), Some(&MemoryStore::new())),
            Startup::Locked
        );
        assert_eq!(s.persistence, Persistence::Locked);
        // Des termes ajoutés pendant que la bibliothèque est fermée ne l'écrasent pas.
        s.sync(&[("Corail".to_owned(), EntityKind::Lieu)], &[], TODAY);
        assert!(!s.should_offer());
        s.persist().unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), before);
        // Mauvaise phrase : refusée, rien ne change.
        let err = s
            .unlock("mauvaise phrase", Some(&MemoryStore::new()))
            .unwrap_err();
        assert!(err.starts_with("Phrase de passe incorrecte"), "{err}");
        assert_eq!(s.persistence, Persistence::Locked);
        // Bonne phrase : les deux listes sont réunies, la phrase est retenue.
        let phrase = store.recall(LIBRARY_KEY_ID).unwrap().unwrap();
        let other = MemoryStore::new();
        assert_eq!(s.unlock(phrase.as_str(), Some(&other)), Ok(None));
        assert_eq!(s.persistence, Persistence::Stored);
        let (always, never) = s.lists();
        assert_eq!(always.len(), first.library.always.len() + 1);
        assert_eq!(never, vec!["Bonjour".to_owned()]);
        assert!(other.recall(LIBRARY_KEY_ID).unwrap().is_some());
        let on_disk = open_library(&std::fs::read(&path).unwrap(), phrase.as_str()).unwrap();
        assert_eq!(on_disk, s.library);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_file_that_is_not_a_library_is_left_alone() {
        let d = dir("autre-fichier");
        let path = d.join(LIBRARY_FILE_NAME);
        std::fs::write(&path, b"un document qui n'a rien a voir").unwrap();
        let mut s = LibraryState::default();
        assert_eq!(
            s.startup(Some(path.clone()), Some(&MemoryStore::new())),
            Startup::Locked
        );
        assert_eq!(
            s.unlock_error.as_deref(),
            Some("Ce fichier n'est pas une bibliothèque de termes Anonymiseur.")
        );
        s.sync(&lists().0, &lists().1, TODAY);
        s.persist().unwrap();
        assert_eq!(
            std::fs::read(&path).unwrap(),
            b"un document qui n'a rien a voir"
        );
        // Et « Conserver » ne remplace pas un fichier existant.
        let mut fresh = LibraryState::default();
        fresh.sync(&lists().0, &lists().1, TODAY);
        let store = MemoryStore::new();
        assert!(fresh.keep(path.clone(), Some(&store)).is_err());
        assert_eq!(
            store.recall(LIBRARY_KEY_ID).unwrap(),
            None,
            "phrase non retenue"
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn keeping_needs_the_keychain() {
        let d = dir("sans-trousseau");
        let mut s = LibraryState::default();
        s.sync(&lists().0, &lists().1, TODAY);
        let err = s.keep(d.join(LIBRARY_FILE_NAME), None).unwrap_err();
        assert_eq!(err, NO_KEYCHAIN);
        assert!(!d.join(LIBRARY_FILE_NAME).exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn session_only_keeps_nothing_on_disk() {
        let d = dir("session");
        let mut s = LibraryState::default();
        s.sync(&lists().0, &lists().1, TODAY);
        s.asking = true;
        s.session_only();
        assert_eq!(s.persistence, Persistence::SessionOnly);
        assert!(!s.asking && !s.should_offer());
        s.path = Some(d.join(LIBRARY_FILE_NAME));
        s.persist().unwrap();
        assert!(!d.join(LIBRARY_FILE_NAME).exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_colleague_copy_has_its_own_phrase_and_merges() {
        let d = dir("partage");
        let store = MemoryStore::new();
        let mine = kept(&d.join("a").join(LIBRARY_FILE_NAME), &store);
        let (bytes, phrase) = mine.export().unwrap();
        let my_phrase = store.recall(LIBRARY_KEY_ID).unwrap().unwrap();
        assert_ne!(
            phrase,
            my_phrase.as_str(),
            "la phrase personnelle ne sort pas"
        );
        assert!(open_library(&bytes, my_phrase.as_str()).is_err());
        // Le collègue a ses propres listes : fusion sans doublon.
        let mut theirs = LibraryState::default();
        theirs.sync(
            &[
                ("projet nautilus".to_owned(), EntityKind::Societe),
                ("Koné".to_owned(), EntityKind::Lieu),
            ],
            &["Merci".to_owned()],
            TODAY,
        );
        assert_eq!(
            theirs.import(&bytes, "mauvaise"),
            Err(message(&VaultError::WrongPassword))
        );
        assert_eq!(theirs.import(&bytes, &phrase), Ok(2));
        assert_eq!(theirs.library.always.len(), 3);
        assert_eq!(theirs.library.never.len(), 2);
        assert_eq!(theirs.import(&bytes, &phrase), Ok(0));
        // Un fichier qui n'est pas une bibliothèque : message clair.
        let key = anon_vault::seal(&anon_core::Session::new(), "x").unwrap();
        assert_eq!(
            theirs.import(&key, "x"),
            Err("Ce fichier n'est pas une bibliothèque de termes Anonymiseur.".to_owned())
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn moving_keeps_the_same_bytes_and_refuses_to_replace() {
        let d = dir("deplacement");
        let store = MemoryStore::new();
        let old = d.join("ancien").join(LIBRARY_FILE_NAME);
        let mut s = kept(&old, &store);
        let bytes = std::fs::read(&old).unwrap();
        let new = d.join("nouveau").join(LIBRARY_FILE_NAME);
        s.move_to(new.clone()).unwrap();
        assert!(!old.exists());
        assert_eq!(std::fs::read(&new).unwrap(), bytes);
        assert_eq!(s.path.as_deref(), Some(new.as_path()));
        // La phrase du trousseau ouvre toujours le fichier déplacé.
        let mut next = LibraryState::default();
        assert_eq!(
            next.startup(Some(new.clone()), Some(&store)),
            Startup::Loaded
        );
        // Destination occupée : refusé.
        std::fs::create_dir_all(d.join("occupe")).unwrap();
        std::fs::write(d.join("occupe").join(LIBRARY_FILE_NAME), b"x").unwrap();
        assert!(s.move_to(d.join("occupe").join(LIBRARY_FILE_NAME)).is_err());
        assert!(new.exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn debug_shows_no_term_and_no_phrase() {
        let d = dir("debug");
        let store = MemoryStore::new();
        let s = kept(&d.join(LIBRARY_FILE_NAME), &store);
        let phrase = store.recall(LIBRARY_KEY_ID).unwrap().unwrap();
        let shown = format!("{s:?}");
        assert!(
            !shown.contains("Nautilus") && !shown.contains(phrase.as_str()),
            "{shown}"
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_place_is_shown_without_the_home_folder() {
        let default = Path::new("C:/Users/x/Documents")
            .join(crate::ui::platform::LIBRARY_SUBDIR)
            .join(LIBRARY_FILE_NAME);
        assert_eq!(
            place(&default),
            format!("Documents › Anonymiseur › {LIBRARY_FILE_NAME}")
        );
        let custom = Path::new("D:/Partage/Equipe").join(LIBRARY_FILE_NAME);
        assert_eq!(
            place(&custom),
            format!("dossier « Equipe », fichier {LIBRARY_FILE_NAME}")
        );
    }
}
