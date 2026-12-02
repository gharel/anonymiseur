//! Documents neufs, mis en forme : la réponse restaurée de l'IA enregistrée en
//! Word (`.docx`) ou en OpenDocument (`.odt`).
//!
//! Le texte est lu comme du Markdown (module `markdown`) : titres `#` à `###`
//! en styles « Titre 1 » à « Titre 3 » (`heading 1`, reconnu par Word et
//! LibreOffice dans leur langue), gras, italique, code, listes à puces et
//! numérotées, tableaux simples, citations, lignes vides en séparateurs de
//! paragraphe. Les caractères spéciaux XML sont échappés, les caractères
//! interdits en XML retirés. Word, LibreOffice et les gestionnaires
//! `DocxHandler` et `OdfHandler` relisent ces documents.

use crate::markdown::{Block, Line, Span, Style, parse};
use crate::xml::escape_text;
use anon_core::FormatError;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::{Cursor, Write};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

/// Police des passages de code.
const CODE_FONT: &str = "Courier New";

/// Vrai pour un caractère admis dans un document XML 1.0.
fn xml_char(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\r' | '\u{20}'..='\u{D7FF}' | '\u{E000}'..='\u{FFFD}' | '\u{10000}'..='\u{10FFFF}'
    )
}

/// Texte sans les caractères interdits en XML ni retours chariot.
fn clean(text: &str) -> String {
    text.chars()
        .filter(|c| xml_char(*c) && *c != '\r')
        .collect()
}

/// Écrit un paquet zip ; `stored` : entrées non compressées (le `mimetype`
/// d'un OpenDocument, en premier).
fn package(entries: &[(&str, String, bool)], what: &str) -> Result<Vec<u8>, FormatError> {
    let err = || FormatError::Other(format!("écriture du document {what} impossible"));
    let mut w = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, body, stored) in entries {
        let method = if *stored {
            CompressionMethod::Stored
        } else {
            CompressionMethod::Deflated
        };
        let opts = SimpleFileOptions::default().compression_method(method);
        w.start_file(*name, opts).map_err(|_| err())?;
        w.write_all(body.as_bytes()).map_err(|_| err())?;
    }
    let cur = w.finish().map_err(|_| err())?;
    Ok(cur.into_inner())
}

/// Numéro de départ de chaque liste numérotée (identifiant → premier numéro).
fn list_starts(blocks: &[Block]) -> BTreeMap<usize, u32> {
    let mut starts = BTreeMap::new();
    for b in blocks {
        if let Block::Item {
            number: Some(n),
            list,
            ..
        } = b
        {
            starts.entry(*list).or_insert(*n);
        }
    }
    starts
}

/// Largeur d'un tableau : nombre de cellules de sa ligne la plus large.
fn table_width(header: &[Line], rows: &[Vec<Line>]) -> usize {
    rows.iter()
        .map(Vec::len)
        .chain(std::iter::once(header.len()))
        .max()
        .unwrap_or(1)
        .max(1)
}

// ---------------------------------------------------------------------------
// Word

const DOCX_CONTENT_TYPES: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/><Override PartName="/word/numbering.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml"/></Types>"#;

const DOCX_RELS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#;

const DOCX_DOCUMENT_RELS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/numbering" Target="numbering.xml"/></Relationships>"#;

/// Styles : normal, titres 1 à 3 (noms intégrés `heading N`, affichés
/// « Titre N » par un Word français), paragraphe de liste, citation, code,
/// grille de tableau.
const DOCX_STYLES: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Calibri" w:hAnsi="Calibri" w:eastAsia="Calibri" w:cs="Calibri"/><w:sz w:val="22"/><w:szCs w:val="22"/><w:lang w:val="fr-FR"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after="160" w:line="259" w:lineRule="auto"/></w:pPr></w:pPrDefault></w:docDefaults><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:qFormat/></w:style><w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:uiPriority w:val="9"/><w:qFormat/><w:pPr><w:keepNext/><w:spacing w:before="360" w:after="120"/><w:outlineLvl w:val="0"/></w:pPr><w:rPr><w:b/><w:sz w:val="32"/><w:szCs w:val="32"/></w:rPr></w:style><w:style w:type="paragraph" w:styleId="Heading2"><w:name w:val="heading 2"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:uiPriority w:val="9"/><w:qFormat/><w:pPr><w:keepNext/><w:spacing w:before="240" w:after="80"/><w:outlineLvl w:val="1"/></w:pPr><w:rPr><w:b/><w:sz w:val="28"/><w:szCs w:val="28"/></w:rPr></w:style><w:style w:type="paragraph" w:styleId="Heading3"><w:name w:val="heading 3"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:uiPriority w:val="9"/><w:qFormat/><w:pPr><w:keepNext/><w:spacing w:before="200" w:after="60"/><w:outlineLvl w:val="2"/></w:pPr><w:rPr><w:b/><w:sz w:val="24"/><w:szCs w:val="24"/></w:rPr></w:style><w:style w:type="paragraph" w:styleId="ListParagraph"><w:name w:val="List Paragraph"/><w:basedOn w:val="Normal"/><w:uiPriority w:val="34"/><w:qFormat/><w:pPr><w:spacing w:after="60"/><w:contextualSpacing/></w:pPr></w:style><w:style w:type="paragraph" w:styleId="Quote"><w:name w:val="Quote"/><w:basedOn w:val="Normal"/><w:uiPriority w:val="29"/><w:qFormat/><w:pPr><w:ind w:left="567" w:right="567"/></w:pPr><w:rPr><w:i/></w:rPr></w:style><w:style w:type="paragraph" w:customStyle="1" w:styleId="Code"><w:name w:val="Code"/><w:basedOn w:val="Normal"/><w:pPr><w:spacing w:after="0" w:line="240" w:lineRule="auto"/></w:pPr><w:rPr><w:rFonts w:ascii="Courier New" w:hAnsi="Courier New" w:cs="Courier New"/><w:sz w:val="20"/></w:rPr></w:style><w:style w:type="table" w:styleId="TableGrid"><w:name w:val="Table Grid"/><w:uiPriority w:val="39"/><w:pPr><w:spacing w:after="0" w:line="240" w:lineRule="auto"/></w:pPr><w:tblPr><w:tblBorders><w:top w:val="single" w:sz="4" w:space="0" w:color="auto"/><w:left w:val="single" w:sz="4" w:space="0" w:color="auto"/><w:bottom w:val="single" w:sz="4" w:space="0" w:color="auto"/><w:right w:val="single" w:sz="4" w:space="0" w:color="auto"/><w:insideH w:val="single" w:sz="4" w:space="0" w:color="auto"/><w:insideV w:val="single" w:sz="4" w:space="0" w:color="auto"/></w:tblBorders><w:tblCellMar><w:left w:w="108" w:type="dxa"/><w:right w:w="108" w:type="dxa"/></w:tblCellMar></w:tblPr></w:style></w:styles>"#;

const DOCX_HEAD: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>"#;

const DOCX_TAIL: &str = "<w:sectPr/></w:body></w:document>";

/// Puces des trois niveaux.
const BULLETS: [&str; 3] = ["\u{2022}", "\u{25E6}", "\u{25AA}"];

/// `word/numbering.xml` : puces (liste 1), puis une liste numérotée par liste
/// du texte, qui reprend à son premier numéro.
fn docx_numbering(starts: &BTreeMap<usize, u32>) -> String {
    let mut x = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:numbering xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:abstractNum w:abstractNumId="0"><w:multiLevelType w:val="hybridMultilevel"/>"#,
    );
    for (lvl, bullet) in BULLETS.iter().enumerate() {
        let left = 720 * (lvl + 1);
        let _ = write!(
            x,
            r#"<w:lvl w:ilvl="{lvl}"><w:start w:val="1"/><w:numFmt w:val="bullet"/><w:lvlText w:val="{bullet}"/><w:lvlJc w:val="left"/><w:pPr><w:ind w:left="{left}" w:hanging="360"/></w:pPr></w:lvl>"#
        );
    }
    x.push_str(r#"</w:abstractNum><w:abstractNum w:abstractNumId="1"><w:multiLevelType w:val="hybridMultilevel"/>"#);
    for (lvl, fmt) in ["decimal", "lowerLetter", "lowerRoman"].iter().enumerate() {
        let left = 720 * (lvl + 1);
        let n = lvl + 1;
        let _ = write!(
            x,
            r#"<w:lvl w:ilvl="{lvl}"><w:start w:val="1"/><w:numFmt w:val="{fmt}"/><w:lvlText w:val="%{n}."/><w:lvlJc w:val="left"/><w:pPr><w:ind w:left="{left}" w:hanging="360"/></w:pPr></w:lvl>"#
        );
    }
    x.push_str(r#"</w:abstractNum><w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num>"#);
    for (list, start) in starts {
        let id = list + 1;
        let _ = write!(
            x,
            r#"<w:num w:numId="{id}"><w:abstractNumId w:val="1"/><w:lvlOverride w:ilvl="0"><w:startOverride w:val="{start}"/></w:lvlOverride></w:num>"#
        );
    }
    x.push_str("</w:numbering>");
    x
}

/// Un morceau de texte en runs Word (tabulations en `w:tab`).
fn docx_run(x: &mut String, text: &str, style: Style) {
    let text = clean(text);
    if text.is_empty() {
        return;
    }
    x.push_str("<w:r>");
    if style.bold || style.italic || style.code {
        x.push_str("<w:rPr>");
        if style.code {
            let _ = write!(
                x,
                r#"<w:rFonts w:ascii="{CODE_FONT}" w:hAnsi="{CODE_FONT}" w:cs="{CODE_FONT}"/>"#
            );
        }
        if style.bold {
            x.push_str("<w:b/>");
        }
        if style.italic {
            x.push_str("<w:i/>");
        }
        x.push_str("</w:rPr>");
    }
    for (i, part) in text.split('\t').enumerate() {
        if i > 0 {
            x.push_str("<w:tab/>");
        }
        if !part.is_empty() {
            x.push_str(r#"<w:t xml:space="preserve">"#);
            x.push_str(&escape_text(part));
            x.push_str("</w:t>");
        }
    }
    x.push_str("</w:r>");
}

fn docx_spans(x: &mut String, line: &[Span], force_bold: bool) {
    for s in line {
        let style = Style {
            bold: s.style.bold || force_bold,
            ..s.style
        };
        docx_run(x, &s.text, style);
    }
}

/// Paragraphe d'un style, ses lignes séparées par `w:br`.
fn docx_para(x: &mut String, style: Option<&str>, lines: &[Line]) {
    x.push_str("<w:p>");
    if let Some(s) = style {
        let _ = write!(x, r#"<w:pPr><w:pStyle w:val="{s}"/></w:pPr>"#);
    }
    for (i, l) in lines.iter().enumerate() {
        if i > 0 {
            x.push_str("<w:r><w:br/></w:r>");
        }
        docx_spans(x, l, false);
    }
    x.push_str("</w:p>");
}

fn docx_table(x: &mut String, header: &[Line], rows: &[Vec<Line>]) {
    let width = table_width(header, rows);
    x.push_str(r#"<w:tbl><w:tblPr><w:tblStyle w:val="TableGrid"/><w:tblW w:w="0" w:type="auto"/><w:tblLook w:val="04A0" w:firstRow="1" w:lastRow="0" w:firstColumn="0" w:lastColumn="0" w:noHBand="0" w:noVBand="1"/></w:tblPr><w:tblGrid>"#);
    for _ in 0..width {
        x.push_str("<w:gridCol/>");
    }
    x.push_str("</w:tblGrid>");
    let empty: Line = Vec::new();
    for (r, cells) in std::iter::once(header)
        .chain(rows.iter().map(Vec::as_slice))
        .enumerate()
    {
        x.push_str("<w:tr>");
        if r == 0 {
            x.push_str("<w:trPr><w:tblHeader/></w:trPr>");
        }
        for c in 0..width {
            let cell = cells.get(c).unwrap_or(&empty);
            x.push_str(r#"<w:tc><w:tcPr><w:tcW w:w="0" w:type="auto"/></w:tcPr><w:p>"#);
            docx_spans(x, cell, r == 0);
            x.push_str("</w:p></w:tc>");
        }
        x.push_str("</w:tr>");
    }
    x.push_str("</w:tbl>");
}

/// `word/document.xml` d'une suite de blocs.
fn docx_document(blocks: &[Block]) -> String {
    let mut x = String::from(DOCX_HEAD);
    for b in blocks {
        match b {
            Block::Heading(level, line) => {
                docx_para(&mut x, Some(&format!("Heading{level}")), std::slice::from_ref(line));
            }
            Block::Paragraph(lines) => docx_para(&mut x, None, lines),
            Block::Item {
                level,
                number,
                list,
                text,
            } => {
                let num = if number.is_some() { list + 1 } else { 1 };
                let _ = write!(
                    x,
                    r#"<w:p><w:pPr><w:pStyle w:val="ListParagraph"/><w:numPr><w:ilvl w:val="{level}"/><w:numId w:val="{num}"/></w:numPr></w:pPr>"#
                );
                docx_spans(&mut x, text, false);
                x.push_str("</w:p>");
            }
            Block::Table { header, rows } => docx_table(&mut x, header, rows),
            Block::Quote(lines) => docx_para(&mut x, Some("Quote"), lines),
            Block::Code(lines) => {
                for l in lines {
                    x.push_str(r#"<w:p><w:pPr><w:pStyle w:val="Code"/></w:pPr>"#);
                    docx_run(&mut x, l, Style::default());
                    x.push_str("</w:p>");
                }
            }
            Block::Rule => x.push_str(r#"<w:p><w:pPr><w:pBdr><w:bottom w:val="single" w:sz="6" w:space="1" w:color="auto"/></w:pBdr></w:pPr></w:p>"#),
        }
    }
    // Un document vide, ou qui finit par un tableau, finit par un paragraphe.
    if matches!(blocks.last(), None | Some(Block::Table { .. })) {
        x.push_str("<w:p></w:p>");
    }
    x.push_str(DOCX_TAIL);
    x
}

/// Document Word (`.docx`) mis en forme à partir d'un texte Markdown.
pub fn text_to_docx(text: &str) -> Result<Vec<u8>, FormatError> {
    let blocks = parse(text);
    package(
        &[
            ("[Content_Types].xml", DOCX_CONTENT_TYPES.to_owned(), false),
            ("_rels/.rels", DOCX_RELS.to_owned(), false),
            ("word/document.xml", docx_document(&blocks), false),
            (
                "word/_rels/document.xml.rels",
                DOCX_DOCUMENT_RELS.to_owned(),
                false,
            ),
            ("word/styles.xml", DOCX_STYLES.to_owned(), false),
            (
                "word/numbering.xml",
                docx_numbering(&list_starts(&blocks)),
                false,
            ),
        ],
        "Word",
    )
}

// ---------------------------------------------------------------------------
// OpenDocument

const ODT_MIME: &str = "application/vnd.oasis.opendocument.text";

const ODF_NS: &str = r#"xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0" xmlns:svg="urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0" office:version="1.3""#;

fn odt_manifest() -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<manifest:manifest xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0" manifest:version="1.3"><manifest:file-entry manifest:full-path="/" manifest:version="1.3" manifest:media-type="{ODT_MIME}"/><manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/><manifest:file-entry manifest:full-path="styles.xml" manifest:media-type="text/xml"/></manifest:manifest>"#
    )
}

/// Styles nommés : titres 1 à 3 (`Heading_20_N`, affichés « Titre N » par un
/// LibreOffice français), citation, texte préformaté.
fn odt_styles() -> String {
    let mut x = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<office:document-styles {ODF_NS}><office:font-face-decls/><office:styles><style:default-style style:family="paragraph"><style:paragraph-properties fo:margin-bottom="0.25cm"/><style:text-properties style:font-name="Calibri" fo:font-family="Calibri" fo:font-size="11pt" fo:language="fr" fo:country="FR"/></style:default-style><style:style style:name="Standard" style:family="paragraph" style:class="text"/>"#
    );
    for (level, size) in [(1, "16pt"), (2, "14pt"), (3, "12pt")] {
        let _ = write!(
            x,
            r#"<style:style style:name="Heading_20_{level}" style:display-name="Heading {level}" style:family="paragraph" style:parent-style-name="Standard" style:next-style-name="Standard" style:default-outline-level="{level}" style:class="text"><style:paragraph-properties fo:margin-top="0.4cm" fo:margin-bottom="0.2cm" fo:keep-with-next="always"/><style:text-properties fo:font-size="{size}" fo:font-weight="bold"/></style:style>"#
        );
    }
    let _ = write!(
        x,
        r#"<style:style style:name="Quotations" style:family="paragraph" style:parent-style-name="Standard" style:class="html"><style:paragraph-properties fo:margin-left="1cm" fo:margin-right="1cm"/><style:text-properties fo:font-style="italic"/></style:style><style:style style:name="Preformatted_20_Text" style:display-name="Preformatted Text" style:family="paragraph" style:parent-style-name="Standard" style:class="html"><style:paragraph-properties fo:margin-top="0cm" fo:margin-bottom="0cm"/><style:text-properties style:font-name="{CODE_FONT}" fo:font-family="'{CODE_FONT}'" fo:font-size="10pt"/></style:style></office:styles></office:document-styles>"#
    );
    x
}

/// Nom du style automatique d'une mise en forme (`T1` à `T7`), `None` sans
/// mise en forme.
fn odt_text_style(style: Style) -> Option<String> {
    let bits = u8::from(style.bold) | (u8::from(style.italic) << 1) | (u8::from(style.code) << 2);
    (bits != 0).then(|| format!("T{bits}"))
}

/// Styles automatiques : mises en forme de texte, listes, tableau, séparation.
fn odt_automatic_styles() -> String {
    let mut x = String::from("<office:automatic-styles>");
    for bits in 1u8..8 {
        let _ = write!(
            x,
            r#"<style:style style:name="T{bits}" style:family="text"><style:text-properties"#
        );
        if bits & 1 != 0 {
            x.push_str(r#" fo:font-weight="bold""#);
        }
        if bits & 2 != 0 {
            x.push_str(r#" fo:font-style="italic""#);
        }
        if bits & 4 != 0 {
            let _ = write!(
                x,
                r#" style:font-name="{CODE_FONT}" fo:font-family="'{CODE_FONT}'""#
            );
        }
        x.push_str("/></style:style>");
    }
    x.push_str(r#"<text:list-style style:name="LB">"#);
    for (i, bullet) in BULLETS.iter().enumerate() {
        let level = i + 1;
        let indent = format!("{:.2}cm", 0.64 * level as f32);
        let _ = write!(
            x,
            r#"<text:list-level-style-bullet text:level="{level}" text:bullet-char="{bullet}"><style:list-level-properties text:list-level-position-and-space-mode="label-alignment"><style:list-level-label-alignment text:label-followed-by="listtab" fo:text-indent="-0.64cm" fo:margin-left="{indent}"/></style:list-level-properties></text:list-level-style-bullet>"#
        );
    }
    x.push_str(r#"</text:list-style><text:list-style style:name="LN">"#);
    for (i, fmt) in ["1", "a", "i"].iter().enumerate() {
        let level = i + 1;
        let indent = format!("{:.2}cm", 0.64 * level as f32);
        let _ = write!(
            x,
            r#"<text:list-level-style-number text:level="{level}" style:num-format="{fmt}" style:num-suffix="."><style:list-level-properties text:list-level-position-and-space-mode="label-alignment"><style:list-level-label-alignment text:label-followed-by="listtab" fo:text-indent="-0.64cm" fo:margin-left="{indent}"/></style:list-level-properties></text:list-level-style-number>"#
        );
    }
    x.push_str(r#"</text:list-style><style:style style:name="Tbl" style:family="table"><style:table-properties table:align="margins"/></style:style><style:style style:name="TblCell" style:family="table-cell"><style:table-cell-properties fo:padding="0.1cm" fo:border="0.5pt solid #000000"/></style:style><style:style style:name="Rule" style:family="paragraph" style:parent-style-name="Standard"><style:paragraph-properties fo:border-bottom="0.5pt solid #000000" fo:padding-bottom="0.1cm"/></style:style></office:automatic-styles>"#);
    x
}

/// Texte OpenDocument : caractères échappés, espaces multiples en `text:s`,
/// tabulations en `text:tab`.
fn odt_text(x: &mut String, text: &str) {
    let text = clean(text);
    let mut spaces = 0usize;
    let flush = |x: &mut String, spaces: &mut usize| {
        match *spaces {
            0 => {}
            1 => x.push(' '),
            n => {
                x.push(' ');
                let _ = write!(x, r#"<text:s text:c="{}"/>"#, n - 1);
            }
        }
        *spaces = 0;
    };
    for c in text.chars() {
        match c {
            ' ' => spaces += 1,
            '\t' => {
                flush(x, &mut spaces);
                x.push_str("<text:tab/>");
            }
            '\n' => {
                flush(x, &mut spaces);
                x.push_str("<text:line-break/>");
            }
            _ => {
                flush(x, &mut spaces);
                x.push_str(&escape_text(&c.to_string()));
            }
        }
    }
    flush(x, &mut spaces);
}

fn odt_spans(x: &mut String, line: &[Span], force_bold: bool) {
    for s in line {
        let style = Style {
            bold: s.style.bold || force_bold,
            ..s.style
        };
        match odt_text_style(style) {
            Some(name) => {
                let _ = write!(x, r#"<text:span text:style-name="{name}">"#);
                odt_text(x, &s.text);
                x.push_str("</text:span>");
            }
            None => odt_text(x, &s.text),
        }
    }
}

fn odt_para(x: &mut String, style: &str, lines: &[Line]) {
    let _ = write!(x, r#"<text:p text:style-name="{style}">"#);
    for (i, l) in lines.iter().enumerate() {
        if i > 0 {
            x.push_str("<text:line-break/>");
        }
        odt_spans(x, l, false);
    }
    x.push_str("</text:p>");
}

/// Listes ouvertes : niveau le plus profond ouvert et genre de la liste.
#[derive(Default)]
struct OpenList {
    depth: usize,
    /// Identifiant de liste numérotée, `None` : puces.
    kind: Option<Option<usize>>,
}

impl OpenList {
    fn close_all(&mut self, x: &mut String) {
        for _ in 0..self.depth {
            x.push_str("</text:list-item></text:list>");
        }
        self.depth = 0;
        self.kind = None;
    }

    /// Ouvre un élément de liste au niveau `level` (0 = premier).
    fn item(&mut self, x: &mut String, level: usize, kind: Option<usize>, start: Option<u32>) {
        if self.kind.is_some_and(|k| k != kind) {
            self.close_all(x);
        }
        let target = level + 1;
        while self.depth > target {
            x.push_str("</text:list-item></text:list>");
            self.depth -= 1;
        }
        if self.depth == target {
            x.push_str("</text:list-item><text:list-item>");
            return;
        }
        while self.depth < target {
            if self.depth == 0 {
                let style = if kind.is_some() { "LN" } else { "LB" };
                let _ = write!(x, r#"<text:list text:style-name="{style}">"#);
                self.kind = Some(kind);
            } else {
                x.push_str("<text:list>");
            }
            match start.filter(|n| *n != 1 && self.depth == 0) {
                Some(n) => {
                    let _ = write!(x, r#"<text:list-item text:start-value="{n}">"#);
                }
                None => x.push_str("<text:list-item>"),
            }
            self.depth += 1;
        }
    }
}

fn odt_table(x: &mut String, index: usize, header: &[Line], rows: &[Vec<Line>]) {
    let width = table_width(header, rows);
    let _ = write!(
        x,
        r#"<table:table table:name="Tableau{index}" table:style-name="Tbl"><table:table-column table:number-columns-repeated="{width}"/>"#
    );
    let empty: Line = Vec::new();
    for (r, cells) in std::iter::once(header)
        .chain(rows.iter().map(Vec::as_slice))
        .enumerate()
    {
        if r == 0 {
            x.push_str("<table:table-header-rows>");
        }
        x.push_str("<table:table-row>");
        for c in 0..width {
            let cell = cells.get(c).unwrap_or(&empty);
            x.push_str(r#"<table:table-cell table:style-name="TblCell" office:value-type="string"><text:p text:style-name="Standard">"#);
            odt_spans(x, cell, r == 0);
            x.push_str("</text:p></table:table-cell>");
        }
        x.push_str("</table:table-row>");
        if r == 0 {
            x.push_str("</table:table-header-rows>");
        }
    }
    x.push_str("</table:table>");
}

/// `content.xml` d'une suite de blocs.
fn odt_content(blocks: &[Block]) -> String {
    let mut x = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<office:document-content {ODF_NS}>{}<office:body><office:text>"#,
        odt_automatic_styles()
    );
    let starts = list_starts(blocks);
    let mut lists = OpenList::default();
    let mut tables = 0usize;
    for b in blocks {
        if !matches!(b, Block::Item { .. }) {
            lists.close_all(&mut x);
        }
        match b {
            Block::Heading(level, line) => {
                let _ = write!(
                    x,
                    r#"<text:h text:style-name="Heading_20_{level}" text:outline-level="{level}">"#
                );
                odt_spans(&mut x, line, false);
                x.push_str("</text:h>");
            }
            Block::Paragraph(lines) => odt_para(&mut x, "Standard", lines),
            Block::Item {
                level,
                number,
                list,
                text,
            } => {
                let kind = number.map(|_| *list);
                let start = kind.and_then(|l| starts.get(&l).copied());
                lists.item(&mut x, usize::from(*level), kind, start);
                x.push_str(r#"<text:p text:style-name="Standard">"#);
                odt_spans(&mut x, text, false);
                x.push_str("</text:p>");
            }
            Block::Table { header, rows } => {
                tables += 1;
                odt_table(&mut x, tables, header, rows);
            }
            Block::Quote(lines) => odt_para(&mut x, "Quotations", lines),
            Block::Code(lines) => {
                for l in lines {
                    x.push_str(r#"<text:p text:style-name="Preformatted_20_Text">"#);
                    odt_text(&mut x, l);
                    x.push_str("</text:p>");
                }
            }
            Block::Rule => x.push_str(r#"<text:p text:style-name="Rule"/>"#),
        }
    }
    lists.close_all(&mut x);
    if blocks.is_empty() {
        x.push_str(r#"<text:p text:style-name="Standard"/>"#);
    }
    x.push_str("</office:text></office:body></office:document-content>");
    x
}

/// Document OpenDocument (`.odt`) mis en forme à partir d'un texte Markdown.
pub fn text_to_odt(text: &str) -> Result<Vec<u8>, FormatError> {
    let blocks = parse(text);
    package(
        &[
            ("mimetype", ODT_MIME.to_owned(), true),
            ("META-INF/manifest.xml", odt_manifest(), false),
            ("content.xml", odt_content(&blocks), false),
            ("styles.xml", odt_styles(), false),
        ],
        "OpenDocument",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use anon_core::{BlockRole, Handler};
    use quick_xml::Reader;
    use quick_xml::events::Event;
    use std::io::Read;

    const TEXTE: &str = "# Réponse\n\nHélène Kaloï & Pierre <Garnier>\tà Dumbéa.\r\nFin\u{1}.";

    /// Réponse type d'une IA : tous les éléments du sous-ensemble.
    const REPONSE: &str = "# Synthèse du dossier\n\n## Contexte\n\nLe dossier de **Hélène Kaloï** est suivi par *Jean Dupont* & la société « A < B ».\n\n### Points\n\n- premier point\n  - détail\n- second point\n\n1. appeler\n2. écrire\n\n| Nom | Ville |\n|---|---|\n| Hélène Kaloï | Dumbéa |\n| Jean Dupont | Nouméa |\n\nFin du `rapport`.";

    /// Lit toutes les parties du paquet.
    fn parts(bytes: &[u8]) -> Vec<(String, String)> {
        let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        (0..zip.len())
            .map(|i| {
                let mut f = zip.by_index(i).unwrap();
                let mut s = String::new();
                f.read_to_string(&mut s).unwrap();
                (f.name().unwrap().to_string(), s)
            })
            .collect()
    }

    fn part(bytes: &[u8], name: &str) -> String {
        parts(bytes)
            .into_iter()
            .find(|(n, _)| n == name)
            .map(|(_, s)| s)
            .unwrap()
    }

    fn assert_well_formed(bytes: &[u8]) {
        for (name, xml) in parts(bytes) {
            if name == "mimetype" {
                continue;
            }
            let mut r = Reader::from_str(&xml);
            let mut depth = 0i32;
            loop {
                match r.read_event() {
                    Ok(Event::Start(_)) => depth += 1,
                    Ok(Event::End(_)) => depth -= 1,
                    Ok(Event::Eof) => break,
                    Ok(_) => {}
                    Err(e) => panic!("{name} : XML mal formé ({e})"),
                }
                assert!(depth >= 0, "{name}");
            }
            assert_eq!(depth, 0, "{name} : balises non refermées");
        }
    }

    #[test]
    fn the_word_package_has_styles_and_numbering() {
        let bytes = text_to_docx(REPONSE).unwrap();
        let names: Vec<String> = parts(&bytes).into_iter().map(|(n, _)| n).collect();
        assert_eq!(
            names,
            [
                "[Content_Types].xml",
                "_rels/.rels",
                "word/document.xml",
                "word/_rels/document.xml.rels",
                "word/styles.xml",
                "word/numbering.xml"
            ]
        );
        assert_well_formed(&bytes);
        let styles = part(&bytes, "word/styles.xml");
        for (id, name) in [
            ("Heading1", "heading 1"),
            ("Heading2", "heading 2"),
            ("Heading3", "heading 3"),
        ] {
            assert!(
                styles.contains(&format!(r#"w:styleId="{id}"><w:name w:val="{name}"/>"#)),
                "{id}"
            );
        }
        let doc = part(&bytes, "word/document.xml");
        assert!(doc.contains(r#"<w:pStyle w:val="Heading1"/>"#), "{doc}");
        assert!(doc.contains(r#"<w:pStyle w:val="Heading2"/>"#));
        assert!(doc.contains(r#"<w:pStyle w:val="Heading3"/>"#));
        assert!(
            doc.contains(r#"<w:rPr><w:b/></w:rPr><w:t xml:space="preserve">Hélène Kaloï</w:t>"#),
            "{doc}"
        );
        assert!(
            doc.contains(r#"<w:rPr><w:i/></w:rPr><w:t xml:space="preserve">Jean Dupont</w:t>"#)
        );
        assert!(
            doc.contains(r#"<w:numPr><w:ilvl w:val="1"/><w:numId w:val="1"/></w:numPr>"#),
            "{doc}"
        );
        assert!(doc.contains(r#"<w:numId w:val="2"/>"#), "liste numérotée");
        assert!(doc.contains("<w:tbl>") && doc.contains("<w:tblHeader/>"));
        // Caractères spéciaux XML échappés.
        assert!(doc.contains("&amp; la société « A &lt; B »"), "{doc}");
        let numbering = part(&bytes, "word/numbering.xml");
        assert!(numbering.contains(r#"<w:numFmt w:val="bullet"/>"#));
        assert!(numbering.contains(r#"<w:numFmt w:val="decimal"/>"#));
    }

    #[test]
    fn the_word_handler_reads_the_formatted_text_back() {
        let bytes = text_to_docx(REPONSE).unwrap();
        let ex = crate::DocxHandler.extract(&bytes).unwrap();
        let text: Vec<&str> = ex.blocks.iter().map(|b| b.text.as_str()).collect();
        for want in [
            "Synthèse du dossier",
            "Contexte",
            "Le dossier de Hélène Kaloï est suivi par Jean Dupont & la société « A < B ».",
            "premier point",
            "détail",
            "appeler",
            "Hélène Kaloï",
            "Nouméa",
            "Fin du rapport.",
        ] {
            assert!(text.contains(&want), "{want} : {text:?}");
        }
        assert!(
            !text
                .iter()
                .any(|t| t.contains("**") || t.contains('#') || t.contains('|'))
        );
    }

    #[test]
    fn special_characters_are_escaped_or_removed() {
        let bytes = text_to_docx(TEXTE).unwrap();
        assert_well_formed(&bytes);
        let ex = crate::DocxHandler.extract(&bytes).unwrap();
        let text: Vec<&str> = ex.blocks.iter().map(|b| b.text.as_str()).collect();
        assert!(text.contains(&"Réponse"), "{text:?}");
        assert!(
            text.iter()
                .any(|t| t.contains("Hélène Kaloï & Pierre <Garnier>") && t.contains("Fin.")),
            "caractère de contrôle retiré : {text:?}"
        );
        let bytes = text_to_odt(TEXTE).unwrap();
        assert_well_formed(&bytes);
        assert!(part(&bytes, "content.xml").contains("Pierre &lt;Garnier&gt;<text:tab/>"));
    }

    #[test]
    fn empty_text_gives_an_empty_document() {
        let bytes = text_to_docx("").unwrap();
        let doc = &parts(&bytes)[2].1;
        assert!(doc.contains("<w:body><w:p></w:p><w:sectPr/>"), "{doc}");
        let odt = text_to_odt("").unwrap();
        assert!(crate::OdfHandler.extract(&odt).unwrap().blocks.is_empty());
    }

    #[test]
    fn the_opendocument_package_is_read_back_with_its_styles() {
        let bytes = text_to_odt(REPONSE).unwrap();
        assert_well_formed(&bytes);
        let names: Vec<String> = parts(&bytes).into_iter().map(|(n, _)| n).collect();
        assert_eq!(
            names,
            [
                "mimetype",
                "META-INF/manifest.xml",
                "content.xml",
                "styles.xml"
            ]
        );
        let mut zip = zip::ZipArchive::new(Cursor::new(&bytes)).unwrap();
        assert_eq!(
            zip.by_index(0).unwrap().compression(),
            CompressionMethod::Stored,
            "mimetype non compressé, en premier"
        );
        let styles = part(&bytes, "styles.xml");
        for level in 1..=3 {
            assert!(styles.contains(&format!(
                r#"style:name="Heading_20_{level}" style:display-name="Heading {level}""#
            )));
        }
        let content = part(&bytes, "content.xml");
        assert!(content.contains(r#"<text:h text:style-name="Heading_20_1" text:outline-level="1">Synthèse du dossier</text:h>"#), "{content}");
        assert!(content.contains(r#"<text:span text:style-name="T1">Hélène Kaloï</text:span>"#));
        assert!(content.contains(r#"<text:span text:style-name="T2">Jean Dupont</text:span>"#));
        assert!(content.contains(r#"<text:list text:style-name="LB"><text:list-item><text:p text:style-name="Standard">premier point</text:p><text:list><text:list-item>"#), "{content}");
        assert!(content.contains(r#"<text:list text:style-name="LN">"#));
        assert!(content.contains("&amp; la société « A &lt; B »"));
        let ex = crate::OdfHandler.extract(&bytes).unwrap();
        let blocks: Vec<(&str, BlockRole)> = ex
            .blocks
            .iter()
            .map(|b| (b.text.as_str(), b.ctx.role))
            .collect();
        for want in [
            "Synthèse du dossier",
            "Le dossier de Hélène Kaloï est suivi par Jean Dupont & la société « A < B ».",
            "détail",
            "écrire",
            "Fin du rapport.",
        ] {
            assert!(
                blocks.iter().any(|(t, _)| *t == want),
                "{want} : {blocks:?}"
            );
        }
        assert!(
            blocks
                .iter()
                .any(|(t, r)| *t == "Dumbéa" && *r == BlockRole::Cell)
        );
    }
}
