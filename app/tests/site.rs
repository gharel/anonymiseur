//! La page de présentation (`site/`) : politique de sécurité stricte, aucune ressource extérieure.

#![allow(clippy::unwrap_used)]

use std::path::PathBuf;

fn page() -> String {
    std::fs::read_to_string(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../site/index.html"))
        .unwrap()
}

/// Les balises ouvrantes de la page (« `img src="…"` »), sans leurs chevrons.
fn balises(page: &str) -> impl Iterator<Item = &str> {
    page.split('<')
        .skip(1)
        .filter_map(|b| b.split('>').next())
        .filter(|b| !b.starts_with('/'))
}

#[test]
fn la_page_porte_une_politique_de_securite_stricte() {
    let page = page();
    let csp = balises(&page)
        .find(|b| b.contains("Content-Security-Policy"))
        .unwrap();
    for regle in ["default-src 'self'", "object-src 'none'", "base-uri 'self'"] {
        assert!(csp.contains(regle), "règle absente : {regle}");
    }
    assert!(!csp.contains("unsafe"), "{csp}");
    // Elle ne vaut que pour ce qui la suit : avant toute ressource de la page.
    let position = page.find("Content-Security-Policy").unwrap();
    assert!(position < page.find("<link").unwrap() && position < page.find("<script").unwrap());
}

/// Ce que cette politique bloquerait : style ou script dans la page, ressource d'un autre site.
#[test]
fn rien_dans_la_page_ne_heurte_la_politique() {
    for balise in balises(&page()) {
        let nom = balise.split_whitespace().next().unwrap_or_default();
        assert!(nom != "style", "feuille de style dans la page");
        assert!(
            nom != "script" || balise.contains("src="),
            "script dans la page"
        );
        for attribut in balise.split_whitespace().skip(1) {
            assert!(
                !attribut.starts_with("style="),
                "attribut style : <{balise}>"
            );
            assert!(
                !(attribut.starts_with("on") && attribut.contains('=')),
                "gestionnaire en ligne : <{balise}>"
            );
            let ressource = ["src=\"", "srcset=\""]
                .iter()
                .find_map(|p| attribut.strip_prefix(p));
            assert!(
                ressource.is_none_or(|r| !r.contains("//")),
                "ressource extérieure : <{balise}>"
            );
        }
    }
}
