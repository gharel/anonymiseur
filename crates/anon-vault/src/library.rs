//! Fichier `.anonlib` : la bibliothèque de termes, chiffrée par phrase de passe.
//!
//! Elle garde d'une session à l'autre les listes « Toujours masquer » et « Ne
//! jamais masquer ». Même conteneur que la clé `.anonmap` (Argon2id, AES-256-GCM,
//! même en-tête de 46 octets, voir la documentation de la racine du crate), avec sa
//! propre marque, `ANONLIB\0`, pour qu'on ne puisse pas ouvrir une clé comme une
//! bibliothèque, ni l'inverse. Le contenu est un CBOR de [`Library`].
//!
//! La phrase de passe est rangée dans le trousseau du système sous
//! [`LIBRARY_KEY_ID`] (un identifiant fixe). Le fichier est réécrit à chaque
//! modification des listes avec la clé dérivée à l'ouverture ([`LibraryKey`]) :
//! même sel, même en-tête, nonce neuf, sans refaire la dérivation Argon2id.
//! Aucun contenu utilisateur n'apparaît dans les erreurs ni dans `Debug`.

use crate::{
    KEY_LEN, KdfParams, NONCE_LEN, SALT_LEN, VaultError, derive_key, open_payload,
    open_payload_key, seal_payload, seal_payload_key,
};
use anon_core::entities::EntityKind;
use serde::{Deserialize, Serialize};
use std::fmt;
use std::path::Path;
use zeroize::Zeroizing;

/// Marque en tête du fichier.
const LIBRARY_MAGIC: &[u8; 8] = b"ANONLIB\0";

/// Version du contenu écrit par ce code.
///
/// - 1 : deux listes de termes, chacun avec son type et sa date d'ajout.
pub const LIBRARY_FORMAT_VERSION: u32 = 1;

/// Identifiant de la phrase de passe de la bibliothèque dans le trousseau. Il ne
/// ressemble pas à celui d'une clé (32 caractères hexadécimaux).
pub const LIBRARY_KEY_ID: &str = "bibliotheque-de-termes";

/// Nom du fichier proposé par défaut.
pub const LIBRARY_FILE_NAME: &str = "Bibliothèque.anonlib";

/// Termes au plus par liste : au-delà, le fichier est jugé corrompu.
pub const MAX_LIBRARY_TERMS: usize = 10_000;

/// Un terme de la bibliothèque.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LibraryTerm {
    pub value: String,
    /// Type de la valeur masquée. Pour « Ne jamais masquer », le type n'a pas
    /// de sens : `Autre`.
    pub kind: EntityKind,
    /// Date d'ajout, `AAAA-MM-JJ`.
    pub added_on: String,
}

impl fmt::Debug for LibraryTerm {
    /// Jamais le terme lui-même (pas de contenu utilisateur dans les journaux).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LibraryTerm")
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}

/// Les deux listes conservées.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Library {
    pub format_version: u32,
    /// « Toujours masquer » : termes cherchés dans chaque analyse.
    pub always: Vec<LibraryTerm>,
    /// « Ne jamais masquer » : valeurs jamais proposées au masquage.
    pub never: Vec<LibraryTerm>,
}

impl Default for Library {
    fn default() -> Self {
        Self {
            format_version: LIBRARY_FORMAT_VERSION,
            always: Vec::new(),
            never: Vec::new(),
        }
    }
}

impl fmt::Debug for Library {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Library")
            .field("always", &self.always.len())
            .field("never", &self.never.len())
            .finish()
    }
}

/// Forme de comparaison d'un terme : sans tenir compte de la casse.
fn fold(value: &str) -> String {
    value.trim().to_lowercase()
}

impl Library {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.always.is_empty() && self.never.is_empty()
    }

    /// Ajoute un terme à « Toujours masquer » ; faux s'il y est déjà (même type,
    /// casse ignorée) ou s'il est vide.
    pub fn add_always(&mut self, value: &str, kind: EntityKind, today: &str) -> bool {
        let key = fold(value);
        if key.is_empty()
            || self
                .always
                .iter()
                .any(|t| t.kind == kind && fold(&t.value) == key)
        {
            return false;
        }
        self.always.push(LibraryTerm {
            value: value.trim().to_owned(),
            kind,
            added_on: today.to_owned(),
        });
        true
    }

    /// Ajoute une valeur à « Ne jamais masquer » ; faux si elle y est déjà ou
    /// si elle est vide.
    pub fn add_never(&mut self, value: &str, today: &str) -> bool {
        let key = fold(value);
        if key.is_empty() || self.never.iter().any(|t| fold(&t.value) == key) {
            return false;
        }
        self.never.push(LibraryTerm {
            value: value.trim().to_owned(),
            kind: EntityKind::Autre,
            added_on: today.to_owned(),
        });
        true
    }

    /// Retire le terme de « Toujours masquer » à cette position.
    pub fn remove_always(&mut self, index: usize) -> bool {
        if index < self.always.len() {
            self.always.remove(index);
            true
        } else {
            false
        }
    }

    /// Retire la valeur de « Ne jamais masquer » à cette position.
    pub fn remove_never(&mut self, index: usize) -> bool {
        if index < self.never.len() {
            self.never.remove(index);
            true
        } else {
            false
        }
    }

    /// « Toujours masquer », sous la forme que lit l'analyse : terme et type.
    pub fn always_terms(&self) -> Vec<(String, EntityKind)> {
        self.always
            .iter()
            .map(|t| (t.value.clone(), t.kind))
            .collect()
    }

    /// « Ne jamais masquer », sous la forme que lit l'analyse.
    pub fn never_terms(&self) -> Vec<String> {
        self.never.iter().map(|t| t.value.clone()).collect()
    }

    /// Aligne la bibliothèque sur les listes `always` et `never` : les termes
    /// déjà présents gardent leur date d'ajout, les nouveaux reçoivent `today`,
    /// ceux qui ne sont plus listés sont retirés. Renvoie vrai si quelque chose a
    /// changé.
    pub fn set_lists(
        &mut self,
        always: &[(String, EntityKind)],
        never: &[String],
        today: &str,
    ) -> bool {
        let before = self.clone();
        let kept = |old: &[LibraryTerm], value: &str, kind: Option<EntityKind>| {
            old.iter()
                .find(|t| fold(&t.value) == fold(value) && kind.is_none_or(|k| t.kind == k))
                .cloned()
        };
        let mut next_always: Vec<LibraryTerm> = Vec::new();
        for (value, kind) in always {
            if value.trim().is_empty()
                || next_always
                    .iter()
                    .any(|t| t.kind == *kind && fold(&t.value) == fold(value))
            {
                continue;
            }
            next_always.push(kept(&self.always, value, Some(*kind)).unwrap_or_else(|| {
                LibraryTerm {
                    value: value.trim().to_owned(),
                    kind: *kind,
                    added_on: today.to_owned(),
                }
            }));
        }
        let mut next_never: Vec<LibraryTerm> = Vec::new();
        for value in never {
            if value.trim().is_empty() || next_never.iter().any(|t| fold(&t.value) == fold(value)) {
                continue;
            }
            next_never.push(
                kept(&self.never, value, None).unwrap_or_else(|| LibraryTerm {
                    value: value.trim().to_owned(),
                    kind: EntityKind::Autre,
                    added_on: today.to_owned(),
                }),
            );
        }
        self.always = next_always;
        self.never = next_never;
        *self != before
    }

    /// Ajoute les termes de `other` qui manquent (avec leur date d'ajout). Renvoie
    /// le nombre de termes ajoutés, des deux listes ensemble.
    pub fn merge(&mut self, other: &Library) -> usize {
        let mut added = 0;
        for t in &other.always {
            if self.add_always(&t.value, t.kind, &t.added_on) {
                added += 1;
            }
        }
        for t in &other.never {
            if self.add_never(&t.value, &t.added_on) {
                added += 1;
            }
        }
        added
    }

    fn check(&self) -> Result<(), VaultError> {
        if self.format_version > LIBRARY_FORMAT_VERSION {
            return Err(VaultError::UnsupportedVersion(self.format_version));
        }
        if self.always.len() > MAX_LIBRARY_TERMS || self.never.len() > MAX_LIBRARY_TERMS {
            return Err(VaultError::Corrupt);
        }
        Ok(())
    }
}

/// Scelle la bibliothèque dans un fichier `.anonlib` (sel et nonce aléatoires).
pub fn seal_library(library: &Library, password: &str) -> Result<Vec<u8>, VaultError> {
    let mut salt = [0u8; SALT_LEN];
    let mut nonce = [0u8; NONCE_LEN];
    getrandom::fill(&mut salt).map_err(|_| VaultError::Crypto)?;
    getrandom::fill(&mut nonce).map_err(|_| VaultError::Crypto)?;
    seal_library_params(library, password, KdfParams::PRODUCTION, salt, nonce)
}

fn seal_library_params(
    library: &Library,
    password: &str,
    params: KdfParams,
    salt: [u8; SALT_LEN],
    nonce: [u8; NONCE_LEN],
) -> Result<Vec<u8>, VaultError> {
    // Un fichier scellé par ce code est au format de ce code.
    let plain = plain_of(library)?;
    seal_payload(
        LIBRARY_MAGIC,
        plain.as_slice(),
        password,
        params,
        salt,
        nonce,
    )
}

/// Clé dérivée d'une bibliothèque, gardée en mémoire tant qu'elle est ouverte :
/// chaque modification des listes réécrit le fichier sans refaire la
/// dérivation Argon2id (environ 0,3 s), avec le même sel et les mêmes
/// paramètres (le même en-tête) et un nonce neuf, tiré au hasard. La phrase de
/// passe n'a plus besoin d'être gardée. Effacée à sa libération ; jamais
/// affichée par `Debug`.
pub struct LibraryKey {
    key: Zeroizing<[u8; KEY_LEN]>,
    params: KdfParams,
    salt: [u8; SALT_LEN],
}

impl fmt::Debug for LibraryKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("LibraryKey")
    }
}

impl LibraryKey {
    /// Clé d'une nouvelle bibliothèque : sel aléatoire, paramètres de production.
    pub fn derive(password: &str) -> Result<Self, VaultError> {
        let mut salt = [0u8; SALT_LEN];
        getrandom::fill(&mut salt).map_err(|_| VaultError::Crypto)?;
        Self::derive_params(password, KdfParams::PRODUCTION, salt)
    }

    fn derive_params(
        password: &str,
        params: KdfParams,
        salt: [u8; SALT_LEN],
    ) -> Result<Self, VaultError> {
        let key = derive_key(password, &salt, params.validate()?)?;
        Ok(Self { key, params, salt })
    }

    /// Scelle la bibliothèque avec cette clé et un nonce neuf.
    pub fn seal(&self, library: &Library) -> Result<Vec<u8>, VaultError> {
        let mut nonce = [0u8; NONCE_LEN];
        getrandom::fill(&mut nonce).map_err(|_| VaultError::Crypto)?;
        let plain = plain_of(library)?;
        seal_payload_key(
            LIBRARY_MAGIC,
            plain.as_slice(),
            &self.key,
            self.params,
            self.salt,
            nonce,
        )
    }
}

/// CBOR d'une bibliothèque, au format de ce code, dans un tampon effacé à sa
/// libération.
fn plain_of(library: &Library) -> Result<Zeroizing<Vec<u8>>, VaultError> {
    let current = Library {
        format_version: LIBRARY_FORMAT_VERSION,
        ..library.clone()
    };
    let mut plain = Zeroizing::new(Vec::new());
    ciborium::into_writer(&current, &mut *plain).map_err(|_| VaultError::Crypto)?;
    Ok(plain)
}

/// Comme [`open_library`], en gardant la clé dérivée pour les écritures suivantes.
pub fn open_library_key(bytes: &[u8], password: &str) -> Result<(Library, LibraryKey), VaultError> {
    let opened = open_payload_key(LIBRARY_MAGIC, bytes, password).map_err(|e| match e {
        VaultError::NotAVault => VaultError::NotALibrary,
        other => other,
    })?;
    let library: Library =
        ciborium::from_reader(opened.plain.as_slice()).map_err(|_| VaultError::Corrupt)?;
    library.check()?;
    let key = LibraryKey {
        key: opened.key,
        params: opened.params,
        salt: opened.salt,
    };
    Ok((library, key))
}

/// Ouvre un fichier `.anonlib`. Une clé `.anonmap`, ou tout autre fichier, est
/// refusée (`NotALibrary`).
pub fn open_library(bytes: &[u8], password: &str) -> Result<Library, VaultError> {
    let plain = open_payload(LIBRARY_MAGIC, bytes, password).map_err(|e| match e {
        VaultError::NotAVault => VaultError::NotALibrary,
        other => other,
    })?;
    let library: Library =
        ciborium::from_reader(plain.as_slice()).map_err(|_| VaultError::Corrupt)?;
    drop(plain);
    library.check()?;
    Ok(library)
}

/// Vrai si `bytes` commence par la marque d'une bibliothèque.
pub fn is_library(bytes: &[u8]) -> bool {
    bytes.get(..LIBRARY_MAGIC.len()) == Some(LIBRARY_MAGIC.as_slice())
}

/// Écrit `bytes` (déjà chiffrés) dans `path` sans jamais laisser un fichier à
/// moitié écrit : écriture dans un fichier voisin du même dossier, puis
/// remplacement. Le dossier est créé s'il manque.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let dir = path.parent().filter(|d| !d.as_os_str().is_empty());
    if let Some(d) = dir {
        std::fs::create_dir_all(d)?;
    }
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".tmp");
    let tmp = path.with_file_name(name);
    let written = (|| {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        std::fs::rename(&tmp, path)
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    written
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::{Session, seal};

    const FAST: KdfParams = KdfParams {
        memory_kib: 16,
        iterations: 1,
        parallelism: 1,
    };
    const PASSWORD: &str = "phrase-d-essai-é-42";
    const TODAY: &str = "2026-12-02";

    fn sample() -> Library {
        let mut l = Library::new();
        assert!(l.add_always("Projet Nautilus", EntityKind::Societe, "2026-11-20"));
        assert!(l.add_always("Anse Vata", EntityKind::Lieu, "2026-11-21"));
        assert!(l.add_never("Bonjour", "2026-11-22"));
        assert!(l.add_never("Hélène", TODAY));
        l
    }

    fn seal_fast(l: &Library) -> Vec<u8> {
        seal_library_params(l, PASSWORD, FAST, [5; SALT_LEN], [6; NONCE_LEN]).unwrap()
    }

    #[test]
    fn round_trip() {
        let l = sample();
        let bytes = seal_fast(&l);
        assert!(is_library(&bytes));
        assert_eq!(open_library(&bytes, PASSWORD).unwrap(), l);
    }

    #[test]
    fn round_trip_production_params() {
        let l = sample();
        let bytes = seal_library(&l, PASSWORD).unwrap();
        assert_eq!(open_library(&bytes, PASSWORD).unwrap(), l);
        let other = seal_library(&l, PASSWORD).unwrap();
        assert_ne!(bytes, other, "sel et nonce neufs à chaque scellement");
    }

    #[test]
    fn wrong_password_is_refused() {
        let bytes = seal_fast(&sample());
        assert_eq!(open_library(&bytes, "faux"), Err(VaultError::WrongPassword));
        assert_eq!(open_library(&bytes, ""), Err(VaultError::WrongPassword));
    }

    #[test]
    fn truncated_file_is_an_error_never_a_panic() {
        let bytes = seal_fast(&sample());
        for len in 0..bytes.len() {
            assert!(
                open_library(&bytes[..len], PASSWORD).is_err(),
                "longueur {len} acceptée"
            );
        }
    }

    #[test]
    fn a_key_is_not_a_library_and_the_other_way_round() {
        let key = seal(&Session::new(), PASSWORD).unwrap();
        assert_eq!(open_library(&key, PASSWORD), Err(VaultError::NotALibrary));
        assert!(!is_library(&key));
        let lib = seal_fast(&sample());
        assert_eq!(crate::open(&lib, PASSWORD), Err(VaultError::NotAVault));
        assert_eq!(
            crate::keychain::key_id(&lib),
            None,
            "une bibliothèque n'a pas d'identifiant de clé"
        );
        for junk in [&b""[..], b"%PDF-1.7 quelconque", &[0u8; 200]] {
            assert_eq!(open_library(junk, PASSWORD), Err(VaultError::NotALibrary));
        }
    }

    #[test]
    fn every_bit_flip_is_rejected() {
        let bytes = seal_fast(&sample());
        for byte in 0..bytes.len() {
            let mut m = bytes.clone();
            m[byte] ^= 1;
            assert!(open_library(&m, PASSWORD).is_err(), "octet {byte}");
        }
    }

    #[test]
    fn newer_content_version_is_refused() {
        let l = Library {
            format_version: LIBRARY_FORMAT_VERSION + 1,
            ..sample()
        };
        // `seal_library_params` écrit toujours la version courante : on scelle à la main.
        let mut plain = Vec::new();
        ciborium::into_writer(&l, &mut plain).unwrap();
        let bytes = seal_payload(
            LIBRARY_MAGIC,
            &plain,
            PASSWORD,
            FAST,
            [1; SALT_LEN],
            [2; NONCE_LEN],
        )
        .unwrap();
        assert_eq!(
            open_library(&bytes, PASSWORD),
            Err(VaultError::UnsupportedVersion(LIBRARY_FORMAT_VERSION + 1))
        );
    }

    #[test]
    fn garbage_payload_is_corrupt() {
        let bytes = seal_payload(
            LIBRARY_MAGIC,
            b"pas du cbor de bibliotheque",
            PASSWORD,
            FAST,
            [1; SALT_LEN],
            [2; NONCE_LEN],
        )
        .unwrap();
        assert_eq!(open_library(&bytes, PASSWORD), Err(VaultError::Corrupt));
    }

    #[test]
    fn terms_are_deduplicated_ignoring_case() {
        let mut l = Library::new();
        assert!(l.add_always("Nautilus", EntityKind::Societe, TODAY));
        assert!(!l.add_always("  nautilus ", EntityKind::Societe, TODAY));
        assert!(
            l.add_always("Nautilus", EntityKind::Lieu, TODAY),
            "un autre type est un autre terme"
        );
        assert!(!l.add_always("   ", EntityKind::Autre, TODAY));
        assert!(l.add_never("Corail", TODAY));
        assert!(!l.add_never("CORAIL", TODAY));
        assert!(l.remove_always(0));
        assert!(!l.remove_always(5));
        assert!(l.remove_never(0));
        assert!(!l.remove_never(0));
    }

    #[test]
    fn set_lists_keeps_dates_adds_and_removes() {
        let mut l = sample();
        let always = vec![
            ("Anse Vata".to_owned(), EntityKind::Lieu),
            ("Dumbéa".to_owned(), EntityKind::Lieu),
        ];
        let never = vec!["Bonjour".to_owned()];
        assert!(l.set_lists(&always, &never, TODAY));
        assert_eq!(l.always.len(), 2);
        assert_eq!(l.always[0].added_on, "2026-11-21", "date conservée");
        assert_eq!(l.always[1].added_on, TODAY, "date du jour pour un nouveau");
        assert_eq!(l.never.len(), 1);
        assert_eq!(l.never[0].added_on, "2026-11-22");
        // Rien ne change : pas de réécriture.
        assert!(!l.set_lists(&always, &never, "2030-01-01"));
    }

    #[test]
    fn merge_adds_only_what_is_missing() {
        let mut mine = sample();
        let mut theirs = Library::new();
        theirs.add_always("projet nautilus", EntityKind::Societe, TODAY);
        theirs.add_always("Koné", EntityKind::Lieu, "2026-10-01");
        theirs.add_never("Bonjour", TODAY);
        theirs.add_never("Merci", "2026-10-02");
        assert_eq!(mine.merge(&theirs), 2);
        assert_eq!(mine.always.len(), 3);
        assert_eq!(mine.always[2].added_on, "2026-10-01");
        assert_eq!(mine.never.len(), 3);
        assert_eq!(mine.merge(&theirs), 0);
    }

    #[test]
    fn debug_never_shows_a_term() {
        let l = sample();
        let shown = format!("{l:?} {:?}", l.always[0]);
        assert!(
            !shown.contains("Nautilus") && !shown.contains("Bonjour"),
            "{shown}"
        );
    }

    #[test]
    fn atomic_write_replaces_and_leaves_no_temporary_file() {
        let dir =
            std::env::temp_dir().join(format!("anon-vault-bibliotheque-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("sous-dossier").join(LIBRARY_FILE_NAME);
        write_atomic(&path, b"un").unwrap();
        write_atomic(&path, b"deux").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"deux");
        let names: Vec<_> = std::fs::read_dir(path.parent().unwrap())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, [std::ffi::OsString::from(LIBRARY_FILE_NAME)]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    // --- Stabilité du format --------------------------------------------------

    const FIXTURE_PASSWORD: &str = "bibliotheque-de-test-é";
    const FIXTURE_SALT: [u8; SALT_LEN] = *b"fixture-lib-salt";
    const FIXTURE_NONCE: [u8; NONCE_LEN] = *b"fixture-lib1";
    const FIXTURE_PATH: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/bibliotheque-v1.anonlib"
    );

    /// Clé gardée en mémoire : deux écritures successives, sans nouvelle
    /// dérivation, se relisent avec la phrase d'origine ; même sel et mêmes
    /// paramètres (même en-tête hors nonce), nonce neuf à chaque écriture.
    #[test]
    fn a_kept_key_rewrites_files_that_the_phrase_still_opens() {
        let first =
            seal_library_params(&sample(), PASSWORD, FAST, [7; SALT_LEN], [1; NONCE_LEN]).unwrap();
        let (opened, key) = open_library_key(&first, PASSWORD).unwrap();
        assert_eq!(opened, sample());
        assert_eq!(format!("{key:?}"), "LibraryKey");
        let mut lib = opened;
        lib.add_always("Anse Vata", EntityKind::Lieu, TODAY);
        let second = key.seal(&lib).unwrap();
        lib.add_never("Bonjour", TODAY);
        let third = key.seal(&lib).unwrap();
        assert_eq!(open_library(&second, PASSWORD).unwrap().always.len(), 2);
        let back = open_library(&third, PASSWORD).unwrap();
        assert_eq!(back, lib);
        // Marque, version, paramètres et sel identiques ; nonces différents.
        let head = 8 + 1 + 4 + 4 + 1 + SALT_LEN;
        assert_eq!(first[..head], second[..head]);
        assert_eq!(second[..head], third[..head]);
        assert_ne!(
            second[head..head + NONCE_LEN],
            third[head..head + NONCE_LEN]
        );
        assert!(open_library(&third, "autre-phrase").is_err());
        // Une clé neuve (nouvelle bibliothèque) écrit un fichier que sa phrase ouvre.
        let fresh = LibraryKey::derive_params(PASSWORD, FAST, [9; SALT_LEN]).unwrap();
        assert_eq!(
            open_library(&fresh.seal(&lib).unwrap(), PASSWORD).unwrap(),
            lib
        );
    }

    /// Protège la relecture des bibliothèques de la version 1 : si ce test échoue,
    /// le format a changé. Ne pas régénérer la référence ; incrémenter la version et
    /// en ajouter une. Création initiale :
    /// `ANON_VAULT_WRITE_FIXTURE=1 cargo test -p anon-vault library_v1_fixture`.
    #[test]
    fn library_v1_fixture_is_stable_and_readable() {
        let produced = seal_library_params(
            &sample(),
            FIXTURE_PASSWORD,
            FAST,
            FIXTURE_SALT,
            FIXTURE_NONCE,
        )
        .unwrap();
        if std::env::var_os("ANON_VAULT_WRITE_FIXTURE").is_some() {
            std::fs::write(FIXTURE_PATH, &produced).unwrap();
        }
        let reference = std::fs::read(FIXTURE_PATH).expect("référence manquante");
        assert_eq!(produced, reference, "le format de la bibliothèque a changé");
        assert_eq!(
            open_library(&reference, FIXTURE_PASSWORD).unwrap(),
            sample()
        );
    }
}
