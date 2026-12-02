//! Fichiers déposés : nom, format reconnu à l'extension, taille.

use std::path::{Path, PathBuf};

/// Format d'un fichier, d'après son extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileFormat {
    Word,
    Excel,
    PowerPoint,
    OdfText,
    OdfSheet,
    OdfSlides,
    Pdf,
    Text,
    Csv,
    /// Page web (`.html`, `.htm`).
    Html,
    /// Document RTF.
    Rtf,
    Image,
    /// Raccourci Google (`.gdoc`, `.gsheet`, `.gslides`) : pas de contenu local.
    GoogleShortcut,
    Unsupported,
}

impl FileFormat {
    pub fn from_path(path: &Path) -> Self {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        match ext.as_str() {
            "docx" | "docm" | "dotx" => FileFormat::Word,
            "xlsx" | "xlsm" | "xltx" => FileFormat::Excel,
            "pptx" | "pptm" | "potx" => FileFormat::PowerPoint,
            "odt" | "ott" => FileFormat::OdfText,
            "ods" | "ots" => FileFormat::OdfSheet,
            "odp" | "otp" => FileFormat::OdfSlides,
            "pdf" => FileFormat::Pdf,
            "txt" | "md" | "json" | "log" | "srt" | "vtt" => FileFormat::Text,
            "csv" | "tsv" => FileFormat::Csv,
            "html" | "htm" => FileFormat::Html,
            "rtf" => FileFormat::Rtf,
            "png" | "jpg" | "jpeg" | "gif" | "bmp" | "tif" | "tiff" | "webp" => FileFormat::Image,
            "gdoc" | "gsheet" | "gslides" => FileFormat::GoogleShortcut,
            _ => FileFormat::Unsupported,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            FileFormat::Word => "Document Word",
            FileFormat::Excel => "Classeur Excel",
            FileFormat::PowerPoint => "Présentation PowerPoint",
            FileFormat::OdfText => "Texte OpenDocument",
            FileFormat::OdfSheet => "Classeur OpenDocument",
            FileFormat::OdfSlides => "Présentation OpenDocument",
            FileFormat::Pdf => "PDF",
            FileFormat::Text => "Texte brut",
            FileFormat::Csv => "Tableau CSV",
            FileFormat::Html => "Page web",
            FileFormat::Rtf => "Document RTF",
            FileFormat::Image => "Image",
            FileFormat::GoogleShortcut => "Raccourci Google",
            FileFormat::Unsupported => "Format non pris en charge",
        }
    }

    pub fn is_supported(self) -> bool {
        !matches!(self, FileFormat::GoogleShortcut | FileFormat::Unsupported)
    }
}

/// Fichier de la liste.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileEntry {
    pub path: PathBuf,
    pub name: String,
    pub format: FileFormat,
    pub size_bytes: Option<u64>,
}

impl FileEntry {
    pub fn new(path: PathBuf, size_bytes: Option<u64>) -> Self {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "fichier sans nom".to_owned());
        let format = FileFormat::from_path(&path);
        Self {
            path,
            name,
            format,
            size_bytes,
        }
    }
}

/// Sous-dossier de sortie par défaut, à côté du premier fichier : les résultats
/// ne se mélangent pas aux sources.
pub const OUTPUT_DIR_NAME: &str = "Anonymisés";

/// Suffixes des fichiers produits par l'outil (voir `anon_engine::output_file_name`) :
/// ceux de la V2 (`_masque`, `_masque_sans_cle`, `_anonyme`), ceux de la V1
/// (`_anonymise`) et les fichiers restaurés (`_restaure`).
const OUTPUT_SUFFIXES: [&str; 5] = [
    "_masque_sans_cle",
    "_masque",
    "_anonyme",
    "_anonymise",
    "_restaure",
];

/// Vrai pour un fichier produit par l'outil : `nom_masque.ext`,
/// `nom_masque_2.ext`, `nom_masque_sans_cle.ext`, `nom_anonyme.ext`,
/// `nom_anonymise.ext` (V1), `nom_restaure_3.ext`, ou une clé `.anonmap` de
/// tout nom. Ces fichiers ne sont jamais masqués une seconde fois.
pub fn is_tool_output(path: &Path) -> bool {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    if ext == "anonmap" {
        return true;
    }
    let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
        return false;
    };
    let stem = stem.to_lowercase();
    // `_2`, `_3`… ajouté quand le nom était pris.
    let base = match stem.rsplit_once('_') {
        Some((head, n)) if !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()) => head,
        _ => stem.as_str(),
    };
    OUTPUT_SUFFIXES.iter().any(|s| base.ends_with(s))
}

/// Dossier de sortie par défaut pour un premier fichier : `Anonymisés` à côté
/// de lui (ou son dossier s'il s'appelle déjà ainsi).
pub fn default_output_dir(first_file: &Path) -> Option<PathBuf> {
    let parent = first_file.parent()?;
    let already = parent
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n == OUTPUT_DIR_NAME);
    Some(if already {
        parent.to_path_buf()
    } else {
        parent.join(OUTPUT_DIR_NAME)
    })
}

/// Plafonds d'un dossier déposé ou choisi, parcouru récursivement : nombre de
/// fichiers ajoutés et taille totale.
pub const FOLDER_MAX_FILES: usize = 500;
pub const FOLDER_MAX_BYTES: u64 = 512 * 1024 * 1024;
/// Entrées examinées au plus (fichiers et sous-dossiers) : un dossier immense
/// déposé par erreur (un disque entier) ne fige pas l'application.
pub const FOLDER_MAX_VISITED: usize = 20_000;
/// Profondeur de sous-dossiers parcourue au plus.
pub const FOLDER_MAX_DEPTH: usize = 32;

/// Fichiers trouvés dans des dossiers déposés ou choisis.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderScan {
    /// Fichiers pris en charge, dans l'ordre des chemins.
    pub files: Vec<FileEntry>,
    /// Ignorés : format non pris en charge, fichiers produits par l'outil
    /// (`_masque`, `_anonyme`…), clés `.anonmap`. Les fichiers cachés ne
    /// comptent pas : l'utilisateur ne les voit pas.
    pub ignored: usize,
    /// Un plafond a été atteint : les premiers fichiers seulement sont pris.
    pub capped: bool,
    /// Taille totale des fichiers pris.
    bytes: u64,
    /// Entrées examinées.
    visited: usize,
    /// Plafonds : fichiers, octets ([`FOLDER_MAX_FILES`], [`FOLDER_MAX_BYTES`]).
    max_files: usize,
    max_bytes: u64,
}

impl Default for FolderScan {
    fn default() -> Self {
        Self::with_limits(FOLDER_MAX_FILES, FOLDER_MAX_BYTES)
    }
}

/// Fichier ou dossier caché : nom commençant par un point, ou attribut
/// « caché » de Windows.
fn is_hidden(path: &Path, meta: &std::fs::Metadata) -> bool {
    let dot = path
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.starts_with('.'));
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        /// `FILE_ATTRIBUTE_HIDDEN`.
        const HIDDEN: u32 = 0x2;
        dot || meta.file_attributes() & HIDDEN != 0
    }
    #[cfg(not(windows))]
    {
        let _ = meta;
        dot
    }
}

impl FolderScan {
    /// Parcours vide, avec d'autres plafonds que ceux de l'application (tests).
    pub fn with_limits(max_files: usize, max_bytes: u64) -> Self {
        Self {
            files: Vec::new(),
            ignored: 0,
            capped: false,
            bytes: 0,
            visited: 0,
            max_files,
            max_bytes,
        }
    }

    /// Parcourt `dir` et ses sous-dossiers (sans suivre les liens), dans
    /// l'ordre des noms, jusqu'aux plafonds. `supported` dit si un fichier est
    /// d'un format pris en charge. Un dossier illisible est passé en silence.
    pub fn add_dir(&mut self, dir: &Path, supported: &dyn Fn(&Path) -> bool) {
        self.walk(dir, supported, 0);
    }

    fn walk(&mut self, dir: &Path, supported: &dyn Fn(&Path) -> bool, depth: usize) {
        if self.capped || depth > FOLDER_MAX_DEPTH {
            return;
        }
        let Ok(read) = std::fs::read_dir(dir) else {
            return;
        };
        let mut entries: Vec<PathBuf> = read.filter_map(|e| e.ok().map(|e| e.path())).collect();
        entries.sort();
        for path in entries {
            if self.capped {
                return;
            }
            self.visited += 1;
            if self.visited > FOLDER_MAX_VISITED {
                self.capped = true;
                return;
            }
            // Sans suivre les liens : un lien vers un dossier parent bouclerait.
            let Ok(meta) = std::fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.file_type().is_symlink() || is_hidden(&path, &meta) {
                continue;
            }
            if meta.is_dir() {
                self.walk(&path, supported, depth + 1);
                continue;
            }
            if !meta.is_file() {
                continue;
            }
            if is_tool_output(&path) || !supported(&path) {
                self.ignored += 1;
                continue;
            }
            let size = meta.len();
            if self.files.len() >= self.max_files
                || self.bytes.saturating_add(size) > self.max_bytes
            {
                self.capped = true;
                return;
            }
            self.bytes += size;
            self.files.push(FileEntry::new(path, Some(size)));
        }
    }
}

/// Notification après l'ajout du contenu de dossiers : `added` fichiers
/// ajoutés au dossier de travail (doublons exclus), `ignored` écartés.
pub fn folder_message(scan: &FolderScan, added: usize, ignored: usize) -> String {
    use super::toasts::count_label;
    if scan.capped {
        let n = scan.files.len();
        return if n == 1 {
            "Dossier trop volumineux : le premier fichier a été ajouté.".to_owned()
        } else {
            format!("Dossier trop volumineux : les {n} premiers fichiers ont été ajoutés.")
        };
    }
    let added_text = count_label(added, "fichier ajouté", "fichiers ajoutés");
    match ignored {
        0 if added == 0 => "Aucun fichier pris en charge dans ce dossier.".to_owned(),
        0 => format!("{added_text}."),
        n => format!(
            "{added_text}, {} (format non pris en charge ou déjà produits).",
            count_label(n, "ignoré", "ignorés")
        ),
    }
}

/// Taille lisible : « 12 ko », « 1,4 Mo ».
pub fn human_size(bytes: u64) -> String {
    const KO: f64 = 1024.0;
    let b = bytes as f64;
    if b < KO {
        format!("{bytes} o")
    } else if b < KO * KO {
        format!("{} ko", (b / KO).round())
    } else {
        format!("{:.1} Mo", b / (KO * KO)).replace('.', ",")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_from_extension() {
        let f = |s: &str| FileFormat::from_path(Path::new(s));
        assert_eq!(f("Contrat.DOCX"), FileFormat::Word);
        assert_eq!(f("a.xlsx"), FileFormat::Excel);
        assert_eq!(f("a.pdf"), FileFormat::Pdf);
        assert_eq!(f("a.gdoc"), FileFormat::GoogleShortcut);
        assert_eq!(f("a.exe"), FileFormat::Unsupported);
        assert_eq!(f("sans_extension"), FileFormat::Unsupported);
        assert!(!FileFormat::GoogleShortcut.is_supported());
        // Acceptés par le moteur, longtemps classés « non pris en charge ».
        assert_eq!(f("photo.GIF"), FileFormat::Image);
        assert_eq!(f("scan.bmp"), FileFormat::Image);
        assert_eq!(f("carte.webp"), FileFormat::Image);
        assert_eq!(f("export.json"), FileFormat::Text);
        assert_eq!(f("serveur.log"), FileFormat::Text);
        assert_eq!(f("reunion.srt"), FileFormat::Text);
        assert_eq!(f("REUNION.VTT"), FileFormat::Text);
        assert_eq!(f("fiche.html"), FileFormat::Html);
        assert_eq!(f("FICHE.HTM"), FileFormat::Html);
        assert_eq!(f("courrier.rtf"), FileFormat::Rtf);
        assert!(FileFormat::Html.is_supported() && FileFormat::Rtf.is_supported());
    }

    #[test]
    fn every_extension_of_the_engine_is_a_known_format() {
        // Les formats du moteur livré (bureautique, PDF, images), sans l'IA.
        let engine = anon_engine::Engine::standard_builder()
            .handlers_from(anon_pdf::handler_for)
            .build();
        let exts = engine.supported_extensions();
        assert!(exts.contains(&"json") && exts.contains(&"webp"), "{exts:?}");
        for ext in exts {
            let format = FileFormat::from_path(Path::new(&format!("fichier.{ext}")));
            assert!(format.is_supported(), "« .{ext} » classé {format:?}");
        }
    }

    #[test]
    fn tool_outputs_are_recognised() {
        let out = |s: &str| is_tool_output(Path::new(s));
        assert!(out("C:/d/contrat_anonymise.docx"));
        assert!(out("contrat_ANONYMISE_2.docx"));
        assert!(out("notes_anonymise_12.txt"));
        assert!(out("notes_restaure.txt"));
        assert!(out("notes_anonymise_2_restaure_3.txt"));
        assert!(out("table_anonymiseur.anonmap"));
        assert!(out("table_anonymiseur_2.ANONMAP"));
        assert!(out("brief_anonymise.md"));
        assert!(out("sans_extension_anonymise"));
        assert!(!out("contrat.docx"));
        assert!(!out("anonymise.txt"), "nom sans préfixe : pas une sortie");
        assert!(!out("notes_anonymiseur.txt"));
        assert!(!out("restaurer_2.txt"));
        assert!(!out("rapport_2.docx"));
        assert!(!out("reponse-ia-exemple.md"));
    }

    #[test]
    fn v2_outputs_and_keys_are_recognised() {
        let out = |s: &str| is_tool_output(Path::new(s));
        // Noms produits par `anon_engine::output_file_name`.
        for goal in anon_core::Goal::ALL {
            for verdict in [None, Some(anon_core::Verdict::Anonymous)] {
                let name = anon_engine::output_file_name("contrat.docx", *goal, verdict);
                assert!(out(&name), "{name}");
            }
        }
        assert!(out("notes_masque.txt"));
        assert!(out("notes_masque_2.txt"));
        assert!(out("clients_masque_sans_cle.xlsx"));
        assert!(out("clients_masque_sans_cle_3.xlsx"));
        assert!(out("clients_anonyme.xlsx"));
        assert!(out("dossier-16-11-2026-14h30.anonmap"), "clé de la V2");
        assert!(out("cle quelconque.ANONMAP"));
        assert!(!out("masque.txt"), "nom sans préfixe : pas une sortie");
        assert!(!out("anonyme.txt"));
        assert!(!out("masques_venitiens.docx"));
    }

    /// Dossier temporaire propre au test, rempli de fichiers fictifs.
    fn tree(tag: &str, files: &[(&str, usize)]) -> PathBuf {
        let root = std::env::temp_dir().join(format!("anonymiseur-dossier-{tag}"));
        let _ = std::fs::remove_dir_all(&root);
        for (name, size) in files {
            let path = root.join(name);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).unwrap();
            }
            std::fs::write(&path, vec![b'x'; *size]).unwrap();
        }
        root
    }

    fn supported(p: &Path) -> bool {
        FileFormat::from_path(p).is_supported()
    }

    fn names(scan: &FolderScan) -> Vec<String> {
        scan.files.iter().map(|f| f.name.clone()).collect()
    }

    #[test]
    fn a_folder_is_walked_recursively_without_outputs_keys_or_hidden_files() {
        let root = tree(
            "parcours",
            &[
                ("a.txt", 3),
                ("b.docx", 3),
                ("c_masque.txt", 3),
                ("d_anonyme.docx", 3),
                ("dossier-16-11-2026-14h05.anonmap", 3),
                ("e.exe", 3),
                (".cache/x.txt", 3),
                (".notes.txt", 3),
                ("sous-dossier/f.md", 3),
                ("sous-dossier/plus-bas/g.csv", 3),
            ],
        );
        let mut scan = FolderScan::default();
        scan.add_dir(&root, &supported);
        assert_eq!(names(&scan), ["a.txt", "b.docx", "f.md", "g.csv"]);
        // Format non pris en charge ou fichier produit ; les fichiers cachés ne
        // comptent pas.
        assert_eq!(scan.ignored, 4);
        assert!(!scan.capped);
        assert_eq!(
            folder_message(&scan, 4, scan.ignored),
            "4 fichiers ajoutés, 4 ignorés (format non pris en charge ou déjà produits)."
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_folder_stops_at_its_limits() {
        // Nombre de fichiers.
        let many: Vec<(String, usize)> = (0..FOLDER_MAX_FILES + 3)
            .map(|i| (format!("note-{i:04}.txt"), 1))
            .collect();
        let refs: Vec<(&str, usize)> = many.iter().map(|(n, s)| (n.as_str(), *s)).collect();
        let root = tree("plafond-nombre", &refs);
        let mut scan = FolderScan::default();
        scan.add_dir(&root, &supported);
        assert!(scan.capped);
        assert_eq!(scan.files.len(), FOLDER_MAX_FILES);
        assert_eq!(
            scan.files.first().map(|f| f.name.as_str()),
            Some("note-0000.txt")
        );
        assert_eq!(
            folder_message(&scan, FOLDER_MAX_FILES, 0),
            "Dossier trop volumineux : les 500 premiers fichiers ont été ajoutés."
        );
        let _ = std::fs::remove_dir_all(&root);
        // Taille totale (plafond réduit pour le test) : les premiers fichiers.
        let root = tree(
            "plafond-taille",
            &[("a.txt", 40), ("b.txt", 40), ("c.txt", 40)],
        );
        let mut scan = FolderScan::with_limits(FOLDER_MAX_FILES, 100);
        scan.add_dir(&root, &supported);
        assert!(scan.capped);
        assert_eq!(names(&scan), ["a.txt", "b.txt"]);
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(FOLDER_MAX_BYTES, 512 * 1024 * 1024);
    }

    #[test]
    fn folder_messages_agree_in_number() {
        let scan = FolderScan::default();
        assert_eq!(
            folder_message(&scan, 1, 1),
            "1 fichier ajouté, 1 ignoré (format non pris en charge ou déjà produits)."
        );
        assert_eq!(folder_message(&scan, 23, 0), "23 fichiers ajoutés.");
        assert_eq!(
            folder_message(&scan, 0, 0),
            "Aucun fichier pris en charge dans ce dossier."
        );
    }

    #[test]
    fn output_dir_is_a_subfolder() {
        assert_eq!(
            default_output_dir(Path::new("C:/d/a.docx")),
            Some(PathBuf::from("C:/d").join(OUTPUT_DIR_NAME))
        );
        let inside = PathBuf::from("C:/d").join(OUTPUT_DIR_NAME).join("a.docx");
        assert_eq!(
            default_output_dir(&inside),
            Some(PathBuf::from("C:/d").join(OUTPUT_DIR_NAME))
        );
    }

    #[test]
    fn sizes() {
        assert_eq!(human_size(512), "512 o");
        assert_eq!(human_size(12 * 1024), "12 ko");
        assert_eq!(human_size(1_468_006), "1,4 Mo");
    }
}
