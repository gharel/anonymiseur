//! Fonctions uniques : tenues par une seule personne dans un lieu donné.
//!
//! Source et critère. Liste écrite à la main (contenu du projet, AGPL-3.0),
//! sans donnée externe. Une fonction y figure quand une seule personne la
//! tient à la fois dans un territoire : commune, département, province,
//! académie, ressort d'un tribunal ou pays (maire, préfet, haut-commissaire,
//! président d'une collectivité, recteur, procureur, bâtonnier, ambassadeur).
//! Le critère est celui du Bilan : « maire de Païta » désigne une seule
//! personne alors que la part des maires dans la population, rapportée à
//! celle de Païta, laisserait croire à plusieurs.
//!
//! Écartées : les fonctions uniques dans une société ou un établissement, et
//! non dans un lieu (gérant, PDG, directeur général, proviseur : une commune
//! en compte beaucoup ; avec la société nommée, la règle fonction et
//! organisation du Bilan s'applique déjà), et les intitulés ambigus :
//! « principal » (adjectif et nom courants), « doyen » (aussi un âge),
//! « directeur » seul, « chef ». « Président » reste, par prudence : celui
//! d'une province, d'un département ou d'un tribunal est unique dans son lieu.
//!
//! Les formes sont pliées comme `data/metiers.txt` (`fold`), masculin et
//! féminin. La comparaison est exacte : « directeur général adjoint » n'en est
//! pas une.

use crate::fold;

/// Fonctions uniques, pliées.
const UNIQUE_ROLES: &[&str] = &[
    "ambassadeur",
    "ambassadrice",
    "batonnier",
    "batonniere",
    "bourgmestre",
    "gouverneur",
    "gouverneure",
    "haut commissaire",
    "haute commissaire",
    "maire",
    "mairesse",
    "prefet",
    "prefete",
    "president",
    "presidente",
    "procureur",
    "procureure",
    "recteur",
    "rectrice",
    "sous prefet",
    "sous prefete",
];

/// Vrai si l'intitulé est une fonction tenue par une seule personne dans un
/// lieu (« maire », « Présidente », « haut-commissaire »).
pub fn is_unique_role(title: &str) -> bool {
    let folded = fold(title);
    UNIQUE_ROLES.contains(&folded.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_unique_roles() {
        for t in [
            "maire",
            "Maire",
            "présidente",
            "préfète",
            "haut-commissaire",
            "Procureure",
            "bâtonnière",
            "rectrice",
        ] {
            assert!(is_unique_role(t), "{t}");
        }
    }

    #[test]
    fn other_roles_are_not_unique() {
        for t in [
            "comptable",
            "gérant",
            "gérante",
            "PDG",
            "directrice générale",
            "proviseur",
            "principal",
            "directeur",
            "directeur général adjoint",
            "adjoint au maire",
            "",
        ] {
            assert!(!is_unique_role(t), "{t}");
        }
    }

    #[test]
    fn list_is_folded_and_sorted() {
        for w in UNIQUE_ROLES {
            assert_eq!(fold(w), *w);
        }
        assert!(UNIQUE_ROLES.windows(2).all(|p| p[0] < p[1]));
    }
}
