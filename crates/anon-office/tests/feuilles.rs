//! Noms de feuilles de tableur qui contiennent une valeur masquée : renommés
//! (balise sans crochets), avec les références qui les citent (formules, noms
//! définis, graphiques, liens internes, tableaux croisés, titres des parties,
//! équivalents OpenDocument). Le fichier produit passe le contrôle de fuite et
//! la restauration redonne les noms.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use anon_core::{EntityKind::*, Handler, Session, Source, Tag, TransformOptions, WarningCode};
use anon_office::{OdfHandler, XlsxHandler};
use anon_replace::{Replacer, Restorer, SessionExt};
use common::*;
use std::io::{Cursor, Write};

const CT: &str = r#"<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/xml"/><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/xl/worksheets/sheet2.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/docProps/app.xml" ContentType="application/vnd.openxmlformats-officedocument.extended-properties+xml"/><Override PartName="/xl/charts/chart1.xml" ContentType="application/vnd.openxmlformats-officedocument.drawingml.chart+xml"/><Override PartName="/xl/pivotCache/pivotCacheDefinition1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.pivotCacheDefinition+xml"/></Types>"#;
const RELS: &str = r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/extended-properties" Target="docProps/app.xml"/></Relationships>"#;
const APP: &str = r#"<Properties xmlns="http://schemas.openxmlformats.org/officeDocument/2006/extended-properties" xmlns:vt="http://schemas.openxmlformats.org/officeDocument/2006/docPropsVTypes"><HeadingPairs><vt:vector size="4" baseType="variant"><vt:variant><vt:lpstr>Feuilles de calcul</vt:lpstr></vt:variant><vt:variant><vt:i4>2</vt:i4></vt:variant><vt:variant><vt:lpstr>Plages nommées</vt:lpstr></vt:variant><vt:variant><vt:i4>1</vt:i4></vt:variant></vt:vector></HeadingPairs><TitlesOfParts><vt:vector size="3" baseType="lpstr"><vt:lpstr>Suivi Dupont</vt:lpstr><vt:lpstr>Synthèse</vt:lpstr><vt:lpstr>'Suivi Dupont'!Zone_suivi</vt:lpstr></vt:vector></TitlesOfParts></Properties>"#;
const WORKBOOK: &str = r#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Suivi Dupont" sheetId="1" r:id="rId1"/><sheet name="Synthèse" sheetId="2" r:id="rId2"/></sheets><definedNames><definedName name="Zone_suivi">'Suivi Dupont'!$A$1:$B$3</definedName><definedName name="_xlnm.Print_Area" localSheetId="0">'Suivi Dupont'!$A$1:$B$3</definedName></definedNames></workbook>"#;
const WORKBOOK_RELS: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet2.xml"/></Relationships>"#;
const SHEET1: &str = r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>Nom</t></is></c><c r="B1" t="inlineStr"><is><t>Montant</t></is></c></row><row r="2"><c r="A2" t="inlineStr"><is><t>Jean Dupont</t></is></c><c r="B2"><v>12</v></c></row><row r="3"><c r="A3" t="inlineStr"><is><t>Hélène Kaloï</t></is></c><c r="B3"><v>30</v></c></row></sheetData><hyperlinks><hyperlink ref="A1" location="'Suivi Dupont'!B2" display="Voir"/></hyperlinks></worksheet>"#;
const SHEET2: &str = r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>Total</t></is></c><c r="B1"><f>SUM('Suivi Dupont'!B2:B3)</f><v>42</v></c></row></sheetData></worksheet>"#;
const CHART: &str = r#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart><c:plotArea><c:barChart><c:ser><c:tx><c:strRef><c:f>'Suivi Dupont'!$B$1</c:f><c:strCache><c:ptCount val="1"/><c:pt idx="0"><c:v>Montant</c:v></c:pt></c:strCache></c:strRef></c:tx><c:val><c:numRef><c:f>'Suivi Dupont'!$B$2:$B$3</c:f></c:numRef></c:val></c:ser></c:barChart></c:plotArea></c:chart></c:chartSpace>"#;
const PIVOT: &str = r#"<pivotCacheDefinition xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><cacheSource type="worksheet"><worksheetSource ref="A1:B3" sheet="Suivi Dupont"/></cacheSource><cacheFields count="1"><cacheField name="Nom"><sharedItems/></cacheField></cacheFields></pivotCacheDefinition>"#;

fn xlsx_with(workbook: &str, app: &str) -> Vec<u8> {
    make_zip(&[
        ("[Content_Types].xml", CT),
        ("_rels/.rels", RELS),
        ("docProps/app.xml", app),
        ("xl/workbook.xml", workbook),
        ("xl/_rels/workbook.xml.rels", WORKBOOK_RELS),
        ("xl/worksheets/sheet1.xml", SHEET1),
        ("xl/worksheets/sheet2.xml", SHEET2),
        ("xl/charts/chart1.xml", CHART),
        ("xl/pivotCache/pivotCacheDefinition1.xml", PIVOT),
    ])
}

fn values() -> Session {
    session_of(&[
        (Personne, "Jean Dupont".to_string()),
        (Nom, "Dupont".to_string()),
        (Personne, "Hélène Kaloï".to_string()),
    ])
}

#[test]
fn xlsx_sheet_name_and_its_references_are_renamed_then_restored() {
    let input = xlsx_with(WORKBOOK, APP);
    let session = values();
    let r = Replacer::new(&session);
    let out = XlsxHandler
        .transform(&input, &r, &TransformOptions::anonymize())
        .unwrap();
    assert_well_formed(&out.bytes);
    assert!(
        out.warnings
            .iter()
            .any(|w| w.code == WarningCode::SheetNameSensitive)
    );

    let wb = part(&out.bytes, "xl/workbook.xml");
    assert!(
        wb.contains(r#"<sheet name="Suivi NOM_1" sheetId="1""#),
        "{wb}"
    );
    assert!(wb.contains(r#"<sheet name="Synthèse""#), "{wb}");
    assert_eq!(
        wb.matches("'Suivi NOM_1'!$A$1:$B$3</definedName>").count(),
        2,
        "{wb}"
    );
    let app = part(&out.bytes, "docProps/app.xml");
    assert!(app.contains("<vt:lpstr>Suivi NOM_1</vt:lpstr>"), "{app}");
    assert!(
        app.contains("<vt:lpstr>'Suivi NOM_1'!Zone_suivi</vt:lpstr>"),
        "{app}"
    );
    assert!(
        app.contains("<vt:lpstr>Feuilles de calcul</vt:lpstr>"),
        "{app}"
    );
    assert!(
        part(&out.bytes, "xl/worksheets/sheet1.xml")
            .contains(r#"location="&apos;Suivi NOM_1&apos;!B2""#)
    );
    assert!(
        part(&out.bytes, "xl/worksheets/sheet2.xml").contains("<f>SUM('Suivi NOM_1'!B2:B3)</f>")
    );
    let chart = part(&out.bytes, "xl/charts/chart1.xml");
    assert!(chart.contains("<c:f>'Suivi NOM_1'!$B$1</c:f>"), "{chart}");
    assert!(
        chart.contains("<c:f>'Suivi NOM_1'!$B$2:$B$3</c:f>"),
        "{chart}"
    );
    assert!(
        part(&out.bytes, "xl/pivotCache/pivotCacheDefinition1.xml")
            .contains(r#"sheet="Suivi NOM_1""#)
    );

    // Contrôle de fuite : plus rien, le nom de feuille compris.
    let found = leaks(&XlsxHandler.deep_scan(&out.bytes).unwrap(), &r);
    assert!(found.is_empty(), "{found:?}");

    // Le fichier produit reste lisible : blocs et tableaux.
    let ex = XlsxHandler.extract(&out.bytes).unwrap();
    assert!(ex.blocks.iter().any(|b| b.text == "Suivi NOM_1"));
    let sheets: Vec<String> = XlsxHandler
        .tables(&out.bytes)
        .unwrap()
        .into_iter()
        .map(|t| t.sheet)
        .collect();
    assert_eq!(sheets, ["Suivi NOM_1", "Synthèse"]);

    // Restauration : la forme sans crochets redevient le nom d'origine, sans réserve.
    let restorer = Restorer::new(&session);
    let back = XlsxHandler
        .transform(&out.bytes, &restorer, &TransformOptions::restore())
        .unwrap()
        .bytes;
    assert_well_formed(&back);
    let wb = part(&back, "xl/workbook.xml");
    assert!(
        wb.contains(r#"<sheet name="Suivi Dupont" sheetId="1""#),
        "{wb}"
    );
    assert_eq!(
        wb.matches("'Suivi Dupont'!$A$1:$B$3</definedName>").count(),
        2
    );
    assert!(
        part(&back, "docProps/app.xml").contains("<vt:lpstr>'Suivi Dupont'!Zone_suivi</vt:lpstr>")
    );
    assert!(part(&back, "xl/worksheets/sheet2.xml").contains("SUM('Suivi Dupont'!B2:B3)"));
    assert!(part(&back, "xl/charts/chart1.xml").contains("'Suivi Dupont'!$B$2:$B$3"));
    assert!(
        part(&back, "xl/pivotCache/pivotCacheDefinition1.xml").contains(r#"sheet="Suivi Dupont""#)
    );
    assert_eq!(restorer.report().reserved, 0);
    assert!(restorer.report().unknown.is_empty());
}

/// Deux feuilles qui deviennent le même nom : la seconde reçoit un suffixe,
/// dans la limite de 31 caractères.
#[test]
fn xlsx_duplicate_sheet_names_get_a_suffix() {
    let workbook = r#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Dupont" sheetId="1" r:id="rId1"/><sheet name="Dupond" sheetId="2" r:id="rId2"/></sheets><definedNames><definedName name="Total">Dupond!$B$1</definedName></definedNames></workbook>"#;
    let app = APP
        .replace("<vt:lpstr>Suivi Dupont</vt:lpstr><vt:lpstr>Synthèse</vt:lpstr><vt:lpstr>'Suivi Dupont'!Zone_suivi</vt:lpstr>", "<vt:lpstr>Dupont</vt:lpstr><vt:lpstr>Dupond</vt:lpstr><vt:lpstr>Total</vt:lpstr>");
    let empty = r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData/></worksheet>"#;
    let input = make_zip(&[
        ("[Content_Types].xml", CT),
        ("_rels/.rels", RELS),
        ("docProps/app.xml", &app),
        ("xl/workbook.xml", workbook),
        ("xl/_rels/workbook.xml.rels", WORKBOOK_RELS),
        ("xl/worksheets/sheet1.xml", empty),
        ("xl/worksheets/sheet2.xml", empty),
    ]);
    let mut session = Session::new();
    let tag = session.intern(Nom, "Dupont", Source::Manual).unwrap();
    session.add_variant(tag, "Dupond");
    assert_eq!(tag, Tag::new(Nom, 1));
    let r = Replacer::new(&session);
    let out = XlsxHandler
        .transform(&input, &r, &TransformOptions::anonymize())
        .unwrap();
    let wb = part(&out.bytes, "xl/workbook.xml");
    assert!(wb.contains(r#"<sheet name="NOM_1" sheetId="1""#), "{wb}");
    assert!(
        wb.contains(r#"<sheet name="NOM_1 (2)" sheetId="2""#),
        "{wb}"
    );
    assert!(wb.contains("'NOM_1 (2)'!$B$1</definedName>"), "{wb}");
    assert!(part(&out.bytes, "docProps/app.xml").contains("<vt:lpstr>NOM_1 (2)</vt:lpstr>"));
    let found = leaks(&XlsxHandler.deep_scan(&out.bytes).unwrap(), &r);
    assert!(found.is_empty(), "{found:?}");
}

// ---------------------------------------------------------------------------
// OpenDocument

const NS: &str = r#"xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:config="urn:oasis:names:tc:opendocument:xmlns:config:1.0" xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0""#;

fn ods() -> Vec<u8> {
    let content = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><office:document-content {NS}><office:body><office:spreadsheet><table:table table:name="Suivi Dupont"><table:table-row><table:table-cell office:value-type="string"><text:p>Nom</text:p></table:table-cell><table:table-cell office:value-type="string"><text:p>Montant</text:p></table:table-cell></table:table-row><table:table-row><table:table-cell office:value-type="string"><text:p>Jean Dupont</text:p></table:table-cell><table:table-cell office:value-type="float" office:value="12"><text:p>12</text:p></table:table-cell></table:table-row></table:table><table:table table:name="Synthèse"><table:table-row><table:table-cell table:formula="of:=SUM([$'Suivi Dupont'.B2:.B3])" office:value-type="float" office:value="12"><text:p>12</text:p></table:table-cell></table:table-row></table:table><table:named-expressions><table:named-range table:name="Zone_suivi" table:base-cell-address="$'Suivi Dupont'.$A$1" table:cell-range-address="$'Suivi Dupont'.$A$1:.$B$3"/></table:named-expressions></office:spreadsheet></office:body></office:document-content>"#
    );
    let settings = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><office:document-settings {NS}><office:settings><config:config-item-set config:name="ooo:view-settings"><config:config-item-map-indexed config:name="Views"><config:config-item-map-entry><config:config-item config:name="ActiveTable" config:type="string">Suivi Dupont</config:config-item><config:config-item-map-named config:name="Tables"><config:config-item-map-entry config:name="Suivi Dupont"><config:config-item config:name="CursorPositionX" config:type="int">0</config:config-item></config:config-item-map-entry></config:config-item-map-named></config:config-item-map-entry></config:config-item-map-indexed></config:config-item-set></office:settings></office:document-settings>"#
    );
    let mime = "application/vnd.oasis.opendocument.spreadsheet";
    let manifest = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><manifest:manifest {NS}><manifest:file-entry manifest:full-path="/" manifest:media-type="{mime}"/><manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/><manifest:file-entry manifest:full-path="settings.xml" manifest:media-type="text/xml"/></manifest:manifest>"#
    );
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let stored =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let deflated = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    w.start_file("mimetype", stored).unwrap();
    w.write_all(mime.as_bytes()).unwrap();
    for (n, c) in [
        ("META-INF/manifest.xml", manifest),
        ("content.xml", content),
        ("settings.xml", settings),
    ] {
        w.start_file(n, deflated).unwrap();
        w.write_all(c.as_bytes()).unwrap();
    }
    w.finish().unwrap().into_inner()
}

#[test]
fn ods_sheet_name_and_its_references_are_renamed_then_restored() {
    let input = ods();
    let session = values();
    let r = Replacer::new(&session);
    let out = OdfHandler
        .transform(&input, &r, &TransformOptions::anonymize())
        .unwrap();
    assert_well_formed(&out.bytes);
    assert!(
        out.warnings
            .iter()
            .any(|w| w.code == WarningCode::SheetNameSensitive)
    );
    let c = part(&out.bytes, "content.xml");
    assert!(c.contains(r#"table:name="Suivi NOM_1""#), "{c}");
    assert!(c.contains(r#"table:name="Synthèse""#), "{c}");
    assert!(
        c.contains(r#"table:formula="of:=SUM([$&apos;Suivi NOM_1&apos;.B2:.B3])""#),
        "{c}"
    );
    assert!(
        c.contains(r#"table:base-cell-address="$&apos;Suivi NOM_1&apos;.$A$1""#),
        "{c}"
    );
    assert!(
        c.contains(r#"table:cell-range-address="$&apos;Suivi NOM_1&apos;.$A$1:.$B$3""#),
        "{c}"
    );
    let s = part(&out.bytes, "settings.xml");
    assert!(
        s.contains(r#"config:type="string">Suivi NOM_1</config:config-item>"#),
        "{s}"
    );
    assert!(
        s.contains(r#"<config:config-item-map-entry config:name="Suivi NOM_1">"#),
        "{s}"
    );

    let found = leaks(&OdfHandler.deep_scan(&out.bytes).unwrap(), &r);
    assert!(found.is_empty(), "{found:?}");
    let sheets: Vec<String> = OdfHandler
        .tables(&out.bytes)
        .unwrap()
        .into_iter()
        .map(|t| t.sheet)
        .collect();
    assert_eq!(sheets, ["Suivi NOM_1", "Synthèse"]);

    let restorer = Restorer::new(&session);
    let back = OdfHandler
        .transform(&out.bytes, &restorer, &TransformOptions::restore())
        .unwrap()
        .bytes;
    let c = part(&back, "content.xml");
    assert!(c.contains(r#"table:name="Suivi Dupont""#), "{c}");
    assert!(c.contains("[$&apos;Suivi Dupont&apos;.B2:.B3]"), "{c}");
    assert!(c.contains(r#"table:cell-range-address="$&apos;Suivi Dupont&apos;.$A$1:.$B$3""#));
    let s = part(&back, "settings.xml");
    assert!(s.contains(">Suivi Dupont</config:config-item>"), "{s}");
    assert!(s.contains(r#"config:name="Suivi Dupont">"#), "{s}");
    assert_eq!(restorer.report().reserved, 0);
}

/// Les fichiers produits sont relus par openpyxl (classeur Excel) et odfpy
/// (OpenDocument) quand les outils du dépôt sont là (variable
/// `ANON_TOOLS_PYTHON` : interpréteur Python de `tools/.venv`) ; sinon, le test
/// ne vérifie que la relecture par le gestionnaire, faite plus haut.
/// LibreOffice n'est pas utilisé : il n'est pas parmi les outils du dépôt.
#[test]
fn produced_workbooks_open_in_external_tools_when_available() {
    let session = values();
    let r = Replacer::new(&session);
    let xlsx = XlsxHandler
        .transform(
            &xlsx_with(WORKBOOK, APP),
            &r,
            &TransformOptions::anonymize(),
        )
        .unwrap()
        .bytes;
    let Some(python) = std::env::var_os("ANON_TOOLS_PYTHON") else {
        return;
    };
    let ods = OdfHandler
        .transform(&ods(), &r, &TransformOptions::anonymize())
        .unwrap()
        .bytes;
    let dir = std::env::temp_dir().join(format!("anon-feuilles-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("classeur.xlsx");
    let ods_path = dir.join("classeur.ods");
    std::fs::write(&path, &xlsx).unwrap();
    std::fs::write(&ods_path, &ods).unwrap();
    let script = "import sys, openpyxl\nsys.stdout.reconfigure(encoding='utf-8')\nwb = openpyxl.load_workbook(sys.argv[1])\nprint('|'.join(wb.sheetnames))\nprint(wb['Synthèse']['B1'].value)\nfrom odf.opendocument import load\nfrom odf import table\nprint('ods', '|'.join(t.getAttribute('name') for t in load(sys.argv[2]).getElementsByType(table.Table)))\n";
    let out = std::process::Command::new(python)
        .args(["-c", script])
        .arg(&path)
        .arg(&ods_path)
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(stdout.contains("Suivi NOM_1|Synthèse"), "{stdout}");
    assert!(stdout.contains("=SUM('Suivi NOM_1'!B2:B3)"), "{stdout}");
    assert!(stdout.contains("ods Suivi NOM_1|Synthèse"), "{stdout}");
}
