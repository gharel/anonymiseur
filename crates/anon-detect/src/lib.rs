//! Règles de détection à clé, fusion des détections.
//!
//! - [`checksums`] : contrôles de clé (Luhn, IBAN, NIR, SIREN/SIRET, DNI…).
//! - [`rules`] : [`rules::RuleDetector`], expressions régulières et contrôles de
//!   clé, données sensibles (santé, opinions, religion, syndicat, orientation,
//!   origine, génétique, biométrie, condamnations) par lexiques et règles de
//!   contexte (`sensitive`).
//! - `labels` : identifiants repérés par leur libellé (« N° CAFAT », « n° de
//!   client », « Passeport n° »…), pseudonymes après un nom de réseau,
//!   coordonnées GPS ; appelé par [`rules::RuleDetector`].
//! - [`quasi`] : [`quasi::QuasiDetector`], dates, âges, montants, fonctions,
//!   matricules, événements personnels (`sensitive`).
//! - [`columns`] : [`columns::ColumnDetector`], type décidé par l'en-tête de colonne.
//! - [`lists`] : [`lists::ListDetector`], termes « toujours anonymiser ».
//! - [`pipeline`] : lancement des détecteurs et résolution des chevauchements.

pub mod checksums;
pub mod columns;
mod fold;
mod labels;
pub mod lists;
pub mod pipeline;
pub mod quasi;
pub mod rules;
mod sensitive;

pub use columns::ColumnDetector;
pub use lists::ListDetector;
pub use pipeline::{Pipeline, merge};
pub use quasi::QuasiDetector;
pub use rules::RuleDetector;
