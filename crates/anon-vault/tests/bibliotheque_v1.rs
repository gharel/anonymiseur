//! Relecture d'une bibliothèque de termes de la version 1 du format.
//!
//! `fixtures/bibliotheque-v1.anonlib` représente les bibliothèques déjà
//! enregistrées chez les utilisateurs (liste fictive ci-dessous). Ne jamais la
//! régénérer : si le format change, incrémenter `LIBRARY_FORMAT_VERSION` et ajouter
//! une nouvelle référence.

use anon_core::entities::EntityKind;
use anon_vault::VaultError;
use anon_vault::library::{LIBRARY_FORMAT_VERSION, open_library, seal_library};

const PASSWORD: &str = "bibliotheque-de-test-é";
const FIXTURE: &[u8] = include_bytes!("fixtures/bibliotheque-v1.anonlib");

#[test]
fn une_bibliotheque_v1_se_relit() {
    let library = open_library(FIXTURE, PASSWORD).expect("bibliothèque v1 refusée");
    assert_eq!(library.format_version, 1);
    assert_eq!(
        library.always_terms(),
        vec![
            ("Projet Nautilus".to_owned(), EntityKind::Societe),
            ("Anse Vata".to_owned(), EntityKind::Lieu),
        ]
    );
    assert_eq!(
        library.never_terms(),
        vec!["Bonjour".to_owned(), "Hélène".to_owned()]
    );
    assert_eq!(library.always[0].added_on, "2026-11-20");
    assert_eq!(library.never[0].added_on, "2026-11-22");
}

#[test]
fn une_bibliotheque_v1_rescellee_se_relit_a_l_identique() {
    let library = open_library(FIXTURE, PASSWORD).expect("bibliothèque v1 refusée");
    let resealed = seal_library(&library, PASSWORD).expect("scellement");
    let reopened = open_library(&resealed, PASSWORD).expect("relecture");
    assert_eq!(reopened.format_version, LIBRARY_FORMAT_VERSION);
    assert_eq!(reopened, library);
}

#[test]
fn une_bibliotheque_refuse_un_mauvais_mot_de_passe() {
    assert_eq!(
        open_library(FIXTURE, "autre phrase"),
        Err(VaultError::WrongPassword)
    );
}

#[test]
fn une_bibliotheque_n_est_pas_une_cle() {
    assert_eq!(
        anon_vault::open(FIXTURE, PASSWORD),
        Err(VaultError::NotAVault)
    );
}
