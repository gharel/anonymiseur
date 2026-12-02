//! Effets de bord du système (dialogues natifs, explorateur de fichiers),
//! isolés pour que le rendu reste testable sans fenêtre.

use super::state::files::FileEntry;
use std::path::{Path, PathBuf};

/// Sous-dossiers des clés de restauration sous le dossier Documents :
/// `Anonymiseur/Clés`, distinct du dossier des fichiers produits.
pub const KEYS_SUBDIR: [&str; 2] = ["Anonymiseur", "Clés"];

/// Dossier des clés sous un dossier Documents.
pub fn keys_dir_in(documents: &Path) -> PathBuf {
    KEYS_SUBDIR
        .iter()
        .fold(documents.to_path_buf(), |d, part| d.join(part))
}

/// Sous-dossier de la bibliothèque de termes sous le dossier Documents :
/// `Anonymiseur/Bibliothèque.anonlib`, à côté du dossier des clés.
pub const LIBRARY_SUBDIR: &str = "Anonymiseur";

/// Fichier de la bibliothèque de termes sous un dossier Documents.
pub fn library_path_in(documents: &Path) -> PathBuf {
    documents
        .join(LIBRARY_SUBDIR)
        .join(anon_vault::library::LIBRARY_FILE_NAME)
}

/// Registre des traitements sous un dossier Documents :
/// `Anonymiseur/registre-des-traitements.csv`, à côté du dossier des clés.
pub fn register_path_in(documents: &Path) -> PathBuf {
    documents
        .join(LIBRARY_SUBDIR)
        .join(anon_engine::REGISTER_FILE_NAME)
}

/// Dialogue « Enregistrer sous » : titre, dossier de départ, nom proposé et
/// formats (libellé, extensions sans point).
#[derive(Debug, Clone, Copy)]
pub struct SaveRequest<'a> {
    pub title: &'a str,
    pub start: Option<&'a Path>,
    pub name: &'a str,
    pub filters: &'a [(&'a str, &'a [&'a str])],
}

pub trait Platform {
    /// Dialogue de choix de documents à masquer.
    fn pick_documents(&mut self) -> Vec<FileEntry>;
    /// Dialogue de choix d'une clé de restauration `.anonmap`.
    fn pick_map(&mut self) -> Option<PathBuf>;
    /// Dialogue de choix de fichiers à restaurer.
    fn pick_responses(&mut self) -> Vec<FileEntry>;
    /// Dialogue de choix d'une bibliothèque de termes `.anonlib` à importer.
    fn pick_library(&mut self) -> Option<PathBuf>;
    /// Emplacement habituel de la bibliothèque de termes
    /// (`Documents/Anonymiseur/Bibliothèque.anonlib`), s'il est connu.
    fn library_path(&mut self) -> Option<PathBuf>;
    /// Emplacement habituel du registre des traitements
    /// (`Documents/Anonymiseur/registre-des-traitements.csv`), s'il est connu.
    fn register_path(&mut self) -> Option<PathBuf>;
    /// Dialogue de choix d'un dossier.
    fn pick_folder(&mut self, start: Option<&Path>) -> Option<PathBuf>;
    /// Emplacement fixe des exemples (`Documents/Anonymiseur/Exemples`), s'il
    /// est connu.
    fn examples_dir(&mut self) -> Option<PathBuf>;
    /// Dossier proposé pour les clés de restauration
    /// (`Documents/Anonymiseur/Clés`), s'il est connu.
    fn keys_dir(&mut self) -> Option<PathBuf>;
    /// Dialogue de choix du dossier où copier les fichiers d'exemple (repli
    /// quand le dossier Documents est introuvable).
    fn pick_examples_folder(&mut self) -> Option<PathBuf>;
    /// Dialogue « Enregistrer sous ».
    fn save_file(&mut self, request: SaveRequest<'_>) -> Option<PathBuf>;
    /// Ouvre un dossier dans l'explorateur.
    fn open_folder(&mut self, path: &Path);
}

/// Entrée de liste pour un chemin (taille lue sans échouer).
pub fn file_entry(path: PathBuf) -> FileEntry {
    let size = std::fs::metadata(&path).ok().map(|m| m.len());
    FileEntry::new(path, size)
}

/// Implémentation native : `rfd` pour les dialogues.
#[derive(Debug, Default)]
pub struct NativePlatform;

impl Platform for NativePlatform {
    fn pick_documents(&mut self) -> Vec<FileEntry> {
        rfd::FileDialog::new()
            .set_title("Choisir les documents à masquer")
            .pick_files()
            .unwrap_or_default()
            .into_iter()
            .map(file_entry)
            .collect()
    }

    fn pick_map(&mut self) -> Option<PathBuf> {
        rfd::FileDialog::new()
            .set_title("Choisir la clé de restauration")
            .add_filter("Clé de restauration", &["anonmap"])
            .pick_file()
    }

    fn pick_responses(&mut self) -> Vec<FileEntry> {
        rfd::FileDialog::new()
            .set_title("Choisir les fichiers à restaurer")
            .pick_files()
            .unwrap_or_default()
            .into_iter()
            .map(file_entry)
            .collect()
    }

    fn pick_library(&mut self) -> Option<PathBuf> {
        rfd::FileDialog::new()
            .set_title("Choisir la bibliothèque de termes")
            .add_filter("Bibliothèque de termes", &["anonlib"])
            .pick_file()
    }

    fn library_path(&mut self) -> Option<PathBuf> {
        dirs::document_dir().map(|d| library_path_in(&d))
    }

    fn register_path(&mut self) -> Option<PathBuf> {
        dirs::document_dir().map(|d| register_path_in(&d))
    }

    fn pick_folder(&mut self, start: Option<&Path>) -> Option<PathBuf> {
        let mut d = rfd::FileDialog::new().set_title("Choisir un dossier");
        if let Some(s) = start {
            d = d.set_directory(s);
        }
        d.pick_folder()
    }

    fn examples_dir(&mut self) -> Option<PathBuf> {
        dirs::document_dir().map(|d| super::service::examples_dir_in(&d))
    }

    fn keys_dir(&mut self) -> Option<PathBuf> {
        dirs::document_dir().map(|d| keys_dir_in(&d))
    }

    fn pick_examples_folder(&mut self) -> Option<PathBuf> {
        rfd::FileDialog::new()
            .set_title("Choisir où copier les fichiers d'exemple")
            .pick_folder()
    }

    fn save_file(&mut self, request: SaveRequest<'_>) -> Option<PathBuf> {
        let mut d = rfd::FileDialog::new()
            .set_title(request.title)
            .set_file_name(request.name);
        for (label, extensions) in request.filters {
            d = d.add_filter(*label, extensions);
        }
        if let Some(s) = request.start {
            d = d.set_directory(s);
        }
        d.save_file()
    }

    fn open_folder(&mut self, path: &Path) {
        let program = if cfg!(target_os = "windows") {
            "explorer"
        } else if cfg!(target_os = "macos") {
            "open"
        } else {
            "xdg-open"
        };
        // Échec silencieux : le chemin est affiché dans le rapport.
        let _ = std::process::Command::new(program).arg(path).spawn();
    }
}

/// Sans effet : tests. Garde la trace des demandes.
#[derive(Debug, Default)]
pub struct NullPlatform {
    pub requests: Vec<&'static str>,
    /// Emplacement des exemples rendu par [`Platform::examples_dir`].
    pub examples: Option<PathBuf>,
    /// Dossier des clés rendu par [`Platform::keys_dir`].
    pub keys: Option<PathBuf>,
    /// Dossier où « Enregistrer sous » enregistre (sous le nom proposé) ;
    /// `None` : l'enregistrement est annulé.
    pub save_to: Option<PathBuf>,
    /// Clé rendue par [`Platform::pick_map`] ; `None` : le choix est annulé.
    pub map: Option<PathBuf>,
    /// Emplacement habituel de la bibliothèque de termes ; `None` : inconnu.
    pub library: Option<PathBuf>,
    /// Bibliothèque rendue par [`Platform::pick_library`] ; `None` : annulé.
    pub library_to_import: Option<PathBuf>,
    /// Dossier rendu par [`Platform::pick_folder`] ; `None` : annulé.
    pub folder: Option<PathBuf>,
    /// Emplacement habituel du registre ; `None` : inconnu.
    pub register: Option<PathBuf>,
    /// Dossiers ouverts dans l'explorateur.
    pub opened: Vec<PathBuf>,
}

impl Platform for NullPlatform {
    fn pick_documents(&mut self) -> Vec<FileEntry> {
        self.requests.push("documents");
        Vec::new()
    }

    fn pick_map(&mut self) -> Option<PathBuf> {
        self.requests.push("table");
        self.map.clone()
    }

    fn pick_responses(&mut self) -> Vec<FileEntry> {
        self.requests.push("réponses");
        Vec::new()
    }

    fn pick_library(&mut self) -> Option<PathBuf> {
        self.requests.push("bibliothèque");
        self.library_to_import.clone()
    }

    fn library_path(&mut self) -> Option<PathBuf> {
        self.library.clone()
    }

    fn register_path(&mut self) -> Option<PathBuf> {
        self.register.clone()
    }

    fn pick_folder(&mut self, _start: Option<&Path>) -> Option<PathBuf> {
        self.requests.push("dossier de sortie");
        self.folder.clone()
    }

    fn examples_dir(&mut self) -> Option<PathBuf> {
        self.examples.clone()
    }

    fn keys_dir(&mut self) -> Option<PathBuf> {
        self.keys.clone()
    }

    fn pick_examples_folder(&mut self) -> Option<PathBuf> {
        self.requests.push("dossier des exemples");
        None
    }

    fn save_file(&mut self, request: SaveRequest<'_>) -> Option<PathBuf> {
        self.requests.push("enregistrer");
        self.save_to.as_ref().map(|d| d.join(request.name))
    }

    fn open_folder(&mut self, path: &Path) {
        self.requests.push("ouvrir le dossier");
        self.opened.push(path.to_path_buf());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_library_goes_next_to_the_keys_folder() {
        assert_eq!(
            library_path_in(Path::new("C:/Users/x/Documents")),
            PathBuf::from("C:/Users/x/Documents/Anonymiseur/Bibliothèque.anonlib")
        );
    }

    #[test]
    fn the_register_goes_next_to_the_keys_folder() {
        assert_eq!(
            register_path_in(Path::new("C:/Users/x/Documents")),
            PathBuf::from("C:/Users/x/Documents/Anonymiseur/registre-des-traitements.csv")
        );
    }

    #[test]
    fn keys_go_under_documents() {
        assert_eq!(
            keys_dir_in(Path::new("C:/Users/x/Documents")),
            PathBuf::from("C:/Users/x/Documents/Anonymiseur/Clés")
        );
    }
}
