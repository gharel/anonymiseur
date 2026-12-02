//! Pages HTML et documents RTF : valeurs encodées (entités, échappements)
//! remplacées, reste recopié à l'identique, contrôle de fuite qui décode comme
//! la lecture, restauration.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use anon_core::{EntityKind::*, FormatError, Handler, TransformOptions, WarningCode};
use anon_office::{HtmlHandler, RtfHandler, handler_for};
use anon_replace::{Replacer, Restorer};
use common::*;

fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).unwrap()
}

#[test]
fn html_example_values_are_masked_and_the_rest_is_kept() {
    let input = read_example("fiche-contact.html");
    let session = session_of(&expected("fiche-contact.html"));
    let r = Replacer::new(&session);
    let out = HtmlHandler
        .transform(&input, &r, &TransformOptions::anonymize())
        .unwrap();
    let html = text(&out.bytes);
    // Nom écrit en entités, adresse en références numériques : remplacés.
    assert!(html.contains("<strong>[PERSONNE_"), "{html}");
    assert!(
        !html.contains("Kalo&iuml;") && !html.contains("kaloi&#64;"),
        "{html}"
    );
    assert!(html.contains("href=\"mailto:EMAIL_"), "{html}");
    assert!(html.contains("alt=\"Photo de M. [PERSONNE_"), "{html}");
    assert!(html.contains("<!-- Relu par [PERSONNE_"), "{html}");
    // Auteur de la page vidé.
    assert!(
        html.contains("<meta name=\"author\" content=\"\">"),
        "{html}"
    );
    // Le reste à l'identique : entités non touchées, style, script, piège.
    let original = text(&input);
    assert!(
        html.contains("<p>T&eacute;l&eacute;phone : [TEL_"),
        "{html}"
    );
    for kept in [
        "<style>\n  body { font-family: Arial, sans-serif; }\n</style>",
        "<script>\n  document.title = document.title.trim();\n</script>",
        "pierre angulaire",
        "<!DOCTYPE html>",
    ] {
        assert!(original.contains(kept) && html.contains(kept), "{kept}");
    }
    let found = leaks(&HtmlHandler.deep_scan(&out.bytes).unwrap(), &r);
    assert!(found.is_empty(), "{found:?}");

    // Restauration : les valeurs reviennent, en clair.
    let back = HtmlHandler
        .transform(
            &out.bytes,
            &Restorer::new(&session),
            &TransformOptions::restore(),
        )
        .unwrap();
    let back = text(&back.bytes);
    assert!(back.contains("<strong>Hélène Kaloï</strong>"), "{back}");
    assert!(
        back.contains("href=\"mailto:helene.kaloi@example.com\""),
        "{back}"
    );
}

/// Une valeur écrite en entités dans une zone que l'anonymisation ne réécrit
/// pas (attribut quelconque, script) est trouvée par le contrôle de fuite.
#[test]
fn html_leak_check_decodes_entities_everywhere() {
    let session = session_of(&[
        (Personne, "Hélène Kaloï".to_string()),
        (Email, "helene.kaloi@example.com".to_string()),
    ]);
    let r = Replacer::new(&session);
    for page in [
        "<div data-nom=\"H&eacute;l&egrave;ne Kalo&#239;\">x</div>",
        "<script>var n = 'H&#xE9;l&#232;ne Kalo&iuml;';</script>",
        "<a href=\"https://example.com/?m=helene.kaloi%40example.com\">x</a>",
        "<p>H&eacutel&egrave;ne Kalo&iuml</p>",
    ] {
        let found = leaks(&HtmlHandler.deep_scan(page.as_bytes()).unwrap(), &r);
        assert!(!found.is_empty(), "{page}");
    }
    // Une entité inconnue collée à un mot pourrait cacher une lettre : refusé.
    assert!(matches!(
        HtmlHandler.deep_scan("<p>&Xbogus;ukasz</p>".as_bytes()),
        Err(FormatError::Unsupported(_))
    ));
}

#[test]
fn html_cp1252_page_keeps_its_encoding() {
    let page = b"<p>Caf\xe9 de H\xe9l\xe8ne Kalo\xef</p>";
    let session = session_of(&[(Personne, "Hélène Kaloï".to_string())]);
    let out = HtmlHandler
        .transform(
            page,
            &Replacer::new(&session),
            &TransformOptions::anonymize(),
        )
        .unwrap();
    assert_eq!(out.bytes, b"<p>Caf\xe9 de [PERSONNE_1]</p>");
    // Une valeur restaurée hors de Windows-1252 devient une référence numérique.
    let session = session_of(&[(Personne, "Łukasz Nowak".to_string())]);
    let back = HtmlHandler
        .transform(
            b"<p>Caf\xe9 de [PERSONNE_1]</p>",
            &Restorer::new(&session),
            &TransformOptions::restore(),
        )
        .unwrap();
    assert_eq!(back.bytes, b"<p>Caf\xe9 de &#321;ukasz Nowak</p>");
}

#[test]
fn rtf_example_values_are_masked_and_the_rest_is_kept() {
    let input = read_example("courrier-relance.rtf");
    let session = session_of(&expected("courrier-relance.rtf"));
    let r = Replacer::new(&session);
    let out = RtfHandler
        .transform(&input, &r, &TransformOptions::anonymize())
        .unwrap();
    let rtf = text(&out.bytes);
    // Nom écrit en échappements `\'e9` et `\u239` : remplacé dans le flux.
    assert!(rtf.contains("Madame {\\b [PERSONNE_"), "{rtf}");
    assert!(!rtf.contains("Kalo"), "{rtf}");
    assert!(rtf.contains("HYPERLINK \"mailto:EMAIL_"), "{rtf}");
    // Propriétés : auteur et société vidés, titre gardé.
    assert!(
        rtf.contains("{\\author }") && rtf.contains("{\\*\\company }"),
        "{rtf}"
    );
    assert!(rtf.contains("{\\title Relance}"), "{rtf}");
    // Le reste à l'identique.
    for kept in [
        "{\\fonttbl{\\f0\\fswiss\\fcharset0 Arial;}}",
        "{\\*\\generator Exemples Anonymiseur;}",
        "DONN\\'c9ES FICTIVES \\'97 exemple de test\\par",
        "La relecture reste la pierre angulaire du projet.\\par",
    ] {
        assert!(rtf.contains(kept), "{kept}\n{rtf}");
    }
    let found = leaks(&RtfHandler.deep_scan(&out.bytes).unwrap(), &r);
    assert!(found.is_empty(), "{found:?}");

    // Restauration : les lettres accentuées sont réécrites en `\uN`, et relues.
    let back = RtfHandler
        .transform(
            &out.bytes,
            &Restorer::new(&session),
            &TransformOptions::restore(),
        )
        .unwrap();
    let back_text = text(&back.bytes);
    assert!(
        back_text.contains("H{\\uc1\\u233?}l{\\uc1\\u232?}ne Kalo{\\uc1\\u239?}"),
        "{back_text}"
    );
    let blocks = RtfHandler.extract(&back.bytes).unwrap().blocks;
    assert!(blocks.iter().any(|b| b.text == "Madame Hélène Kaloï,"));
    assert!(blocks.iter().any(|b| {
        b.text
            .contains("Jean Dupont, gérant de Nautilus Pacifique SARL")
    }));
}

/// Après un mot de commande sans délimiteur (`\i[NOM_1]`), le texte restauré
/// reçoit une espace qui sert de délimiteur : `\iDupont` serait un autre mot.
#[test]
fn rtf_text_after_a_bare_control_word_stays_text() {
    let session = session_of(&[
        (Nom, "Dupont".to_string()),
        (Date, "12/03/2026".to_string()),
    ]);
    let src = b"{\\rtf1 {\\i[NOM_1]} le {\\b0[DATE_1]}\\par}";
    let back = RtfHandler
        .transform(src, &Restorer::new(&session), &TransformOptions::restore())
        .unwrap();
    assert_eq!(
        text(&back.bytes),
        "{\\rtf1 {\\i Dupont} le {\\b0 12/03/2026}\\par}"
    );
    let blocks = RtfHandler.extract(&back.bytes).unwrap().blocks;
    assert_eq!(blocks[0].text, "Dupont le 12/03/2026");
}

/// Groupes facultatifs (`\*`), signets, propriétés : transformés sans être lus ;
/// le contrôle de fuite les lit tous, échappements décodés.
#[test]
fn rtf_hidden_groups_are_transformed_and_checked() {
    let session = session_of(&[(Nom, "Lefèvre".to_string())]);
    let r = Replacer::new(&session);
    let src = "{\\rtf1{\\*\\bkmkstart Lef\\'e8vre}{\\*\\inconnu Lef\\u232?vre}Texte\\par}";
    let ex = RtfHandler.extract(src.as_bytes()).unwrap();
    assert_eq!(ex.blocks.len(), 1, "{:?}", ex.blocks);
    assert!(!leaks(&RtfHandler.deep_scan(src.as_bytes()).unwrap(), &r).is_empty());
    let out = RtfHandler
        .transform(src.as_bytes(), &r, &TransformOptions::anonymize())
        .unwrap();
    assert_eq!(
        text(&out.bytes),
        "{\\rtf1{\\*\\bkmkstart [NOM_1]}{\\*\\inconnu [NOM_1]}Texte\\par}"
    );
    assert!(leaks(&RtfHandler.deep_scan(&out.bytes).unwrap(), &r).is_empty());
    // Ce qui suit la fin du document reste dans le fichier : il est contrôlé.
    let tail = "{\\rtf1 Texte\\par} Lef\\'e8vre";
    assert!(!leaks(&RtfHandler.deep_scan(tail.as_bytes()).unwrap(), &r).is_empty());
}

#[test]
fn rtf_images_are_reported_not_read() {
    let src = b"{\\rtf1 Avant{\\pict\\pngblip 89504e47}Apr\\'e8s\\par}";
    let ex = RtfHandler.extract(src).unwrap();
    assert_eq!(ex.blocks[0].text, "AvantAprès");
    assert!(
        ex.warnings
            .iter()
            .any(|w| w.code == WarningCode::ImageNotProcessed)
    );
}

#[test]
fn handlers_are_registered() {
    assert!(handler_for("html").is_some() && handler_for(".HTM").is_some());
    assert_eq!(handler_for("rtf").unwrap().extensions(), &["rtf"]);
}
