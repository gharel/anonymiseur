//! Contrôle de fuite et identifiants structurels du format (numéro de ligne,
//! référence de cellule, priorité de style) : ils ne comptent pas comme une
//! fuite, mais une vraie valeur restée dans le contenu bloque toujours le
//! fichier.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use anon_core::{
    EntityKind, Extraction, FormatError, Handler, Output, Profile, Session, TextBlock,
    TextTransform, TransformOptions,
};
use anon_engine::{AnonymizeOptions, Engine, EngineError, InputFile};
use std::io::{Cursor, Read, Write};

/// Ajoute une valeur absente du contenu, la valide, et anonymise.
fn anonymize_with(name: &str, kind: EntityKind, value: &str) -> Result<Vec<u8>, EngineError> {
    let engine = Engine::standard();
    let file = common::input(name);
    let mut analysis = common::analyze(&engine, std::slice::from_ref(&file), Profile::Standard);
    analysis.add_manual(kind, value).unwrap();
    let mut session = Session::new();
    engine.apply_selection(&analysis, &mut session);
    engine
        .anonymize(&file, &analysis, &mut session, &AnonymizeOptions::default())
        .map(|a| a.bytes)
}

/// Anomalie relevée sur `patients.xlsx` : un âge « 19 » était « trouvé » dans
/// le numéro de la ligne 19 (`<row r="19">`) et le fichier était refusé.
#[test]
fn numero_de_ligne_n_est_pas_une_fuite() {
    let out = anonymize_with("patients.xlsx", EntityKind::Age, "19");
    assert!(out.is_ok(), "{:?}", out.err());
}

/// Même anomalie dans un document Word : `w:uiPriority="35"` des styles.
#[test]
fn priorite_de_style_n_est_pas_une_fuite() {
    for value in ["35", "62", "73"] {
        let out = anonymize_with("contrat-prestation.docx", EntityKind::Age, value);
        assert!(out.is_ok(), "{value} : {:?}", out.err());
    }
}

/// Anomalie relevée par le banc d'essai du lot 11 : « US », lieu repéré dans
/// `report-en.docx` (« +1 202 555 0143 (US) »), était « trouvé » dans les codes
/// de langue (`w:eastAsia="en-US"`, `lang="en-US"` de PowerPoint,
/// `<dc:language>en-US</dc:language>`) et bloquait tout document Word ou
/// PowerPoint du dossier.
#[test]
fn code_de_langue_n_est_pas_une_fuite() {
    for name in [
        "report-en.docx",
        "contrat-prestation.docx",
        "presentation-projet.pptx",
    ] {
        let out = anonymize_with(name, EntityKind::Lieu, "US");
        assert!(out.is_ok(), "{name} : {:?}", out.err());
    }
}

/// Classeur à chaînes partagées, comme Excel les écrit : une cellule de texte
/// ne contient que le rang de sa chaîne (`<c t="s"><v>12</v></c>`). Vingt
/// personnes fictives, leur commune et leur âge (de 40 à 59 : aucun n'est un
/// rang de chaîne).
fn shared_strings_workbook() -> Vec<u8> {
    const NAMES: [&str; 20] = [
        "Durand", "Martin", "Bernard", "Thomas", "Petit", "Robert", "Richard", "Dubois", "Moreau",
        "Laurent", "Simon", "Michel", "Lefebvre", "Leroy", "Roux", "David", "Bertrand", "Morel",
        "Fournier", "Girard",
    ];
    // Rangs 0 à 2 : en-têtes ; 3 : la commune ; 4 à 23 : les noms.
    let mut strings = vec!["Nom", "Commune", "Âge", "Dumbéa"];
    strings.extend(NAMES);
    let mut sheet = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>1</v></c><c r="C1" t="s"><v>2</v></c></row>"#,
    );
    for (i, _) in NAMES.iter().enumerate() {
        let row = i + 2;
        let age = 40 + i;
        sheet.push_str(&format!(
            r#"<row r="{row}"><c r="A{row}" t="s"><v>{}</v></c><c r="B{row}" t="s"><v>3</v></c><c r="C{row}"><v>{age}</v></c></row>"#,
            i + 4
        ));
    }
    sheet.push_str("</sheetData></worksheet>");
    let mut sst = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" count="{n}" uniqueCount="{n}">"#,
        n = strings.len()
    );
    for s in &strings {
        sst.push_str(&format!("<si><t>{s}</t></si>"));
    }
    sst.push_str("</sst>");
    let ct = "application/vnd.openxmlformats-officedocument.spreadsheetml";
    let rel = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let parts = [
        (
            "[Content_Types].xml",
            format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="{ct}.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="{ct}.worksheet+xml"/><Override PartName="/xl/sharedStrings.xml" ContentType="{ct}.sharedStrings+xml"/></Types>"#
            ),
        ),
        (
            "_rels/.rels",
            format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{rel}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#
            ),
        ),
        (
            "xl/workbook.xml",
            format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="{rel}"><sheets><sheet name="Patients" sheetId="1" r:id="rId1"/></sheets></workbook>"#
            ),
        ),
        (
            "xl/_rels/workbook.xml.rels",
            format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{rel}/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="{rel}/sharedStrings" Target="sharedStrings.xml"/></Relationships>"#
            ),
        ),
        ("xl/worksheets/sheet1.xml", sheet),
        ("xl/sharedStrings.xml", sst),
    ];
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data) in parts {
        out.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        out.write_all(data.as_bytes()).unwrap();
    }
    out.finish().unwrap().into_inner()
}

/// Anomalie relevée par le banc d'essai du lot 11 : dans un classeur à chaînes
/// partagées (tous ceux d'Excel), une valeur validée égale au rang d'une chaîne
/// (un âge « 12 », une cellule `<c t="s"><v>12</v></c>`) était « trouvée » et
/// bloquait le classeur. Un âge resté dans une cellule numérique est, lui,
/// toujours signalé.
#[test]
fn rang_de_chaine_partagee_n_est_pas_une_fuite() {
    let file = InputFile::new("patients-excel.xlsx", shared_strings_workbook());
    let engine = Engine::standard();
    let mut analysis = common::analyze(&engine, std::slice::from_ref(&file), Profile::Standard);
    analysis.add_manual(EntityKind::Age, "12").unwrap();
    let mut session = Session::new();
    engine.apply_selection(&analysis, &mut session);
    let out = engine.anonymize(&file, &analysis, &mut session, &AnonymizeOptions::default());
    assert!(out.is_ok(), "{:?}", out.err());

    // Réécriture qui oublie tout : l'âge 45 de la cellule C7 est signalé.
    let mut analysis = common::analyze(&engine, std::slice::from_ref(&file), Profile::Standard);
    // Déjà repéré par la colonne « Âge » ou ajouté ici : validé dans les deux cas.
    let _ = analysis.add_manual(EntityKind::Age, "45");
    let mut session = Session::new();
    engine.apply_selection(&analysis, &mut session);
    let lazy = Engine::builder().handler("xlsx", &FORGETFUL).build();
    let err = lazy
        .anonymize(&file, &analysis, &mut session, &AnonymizeOptions::default())
        .expect_err("fuite attendue");
    assert!(matches!(err, EngineError::Leak { .. }), "{err}");
}

/// Classeur `patients.xlsx` dont le premier âge vaut 19 : la valeur figure à la
/// fois dans le contenu (`<v>19</v>`) et dans la structure (`<row r="19">`).
fn patients_with_age_19() -> Vec<u8> {
    let bytes = std::fs::read(common::exemples().join("patients.xlsx")).unwrap();
    let mut zin = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..zin.len() {
        let mut e = zin.by_index(i).unwrap();
        let name = e.name().unwrap().into_owned();
        let mut data = Vec::new();
        e.read_to_end(&mut data).unwrap();
        if name == "xl/worksheets/sheet1.xml" {
            let xml = String::from_utf8(data).unwrap();
            assert!(xml.contains("<v>54</v>") && xml.contains(r#"<row r="19""#));
            data = xml.replacen("<v>54</v>", "<v>19</v>", 1).into_bytes();
        }
        out.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        out.write_all(&data).unwrap();
    }
    out.finish().unwrap().into_inner()
}

/// Gestionnaire Excel dont la réécriture oublie tout (fuite simulée).
struct Forgetful;

impl Handler for Forgetful {
    fn extensions(&self) -> &'static [&'static str] {
        &["xlsx"]
    }
    fn extract(&self, input: &[u8]) -> Result<Extraction, FormatError> {
        anon_office::XlsxHandler.extract(input)
    }
    fn deep_scan(&self, input: &[u8]) -> Result<Vec<TextBlock>, FormatError> {
        anon_office::XlsxHandler.deep_scan(input)
    }
    fn transform(
        &self,
        input: &[u8],
        _: &dyn TextTransform,
        _: &TransformOptions<'_>,
    ) -> Result<Output, FormatError> {
        Ok(Output {
            bytes: input.to_vec(),
            replacements: 0,
            warnings: Vec::new(),
        })
    }
}

static FORGETFUL: Forgetful = Forgetful;

/// La détection d'une vraie valeur n'est jamais affaiblie : un âge 19 resté
/// dans une cellule est signalé, même si la ligne 19 existe aussi.
#[test]
fn vraie_valeur_toujours_signalee() {
    let file = InputFile::new("patients.xlsx", patients_with_age_19());
    let mut session = Session::new();

    // Réécriture normale : la cellule est remplacée, aucune fuite.
    let engine = Engine::standard();
    let mut analysis = common::analyze(&engine, std::slice::from_ref(&file), Profile::Standard);
    analysis.add_manual(EntityKind::Age, "19").unwrap();
    engine.apply_selection(&analysis, &mut session);
    let ok = engine.anonymize(&file, &analysis, &mut session, &AnonymizeOptions::default());
    assert!(ok.is_ok(), "{:?}", ok.err());

    // Réécriture qui oublie la cellule : la fuite est signalée.
    let lazy = Engine::builder().handler("xlsx", &FORGETFUL).build();
    let err = lazy
        .anonymize(&file, &analysis, &mut session, &AnonymizeOptions::default())
        .expect_err("fuite attendue");
    let EngineError::Leak { leaks } = err else {
        panic!("fuite attendue : {err}");
    };
    let age = session
        .entities
        .iter()
        .find(|e| e.value == "19")
        .map(|e| e.tag)
        .unwrap();
    assert!(
        leaks
            .iter()
            .any(|l| l.tag == age && l.part.starts_with("xl/worksheets/sheet1.xml")),
        "{leaks:?}"
    );
}
