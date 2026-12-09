//! Contrôle de fuite : identifiants structurels d'un paquet Office ou OpenDocument.
//!
//! `Handler::deep_scan` lit **toutes** les valeurs d'attributs d'un paquet, y
//! compris celles qui ne décrivent que sa structure : numéro de ligne
//! (`<row r="19">`), plage (`spans="1:6"`), priorité d'un style
//! (`w:uiPriority="35"`), dimensions, ancrage d'un dessin (`<xdr:row>19</xdr:row>`).
//! Une valeur validée courte, comme un âge « 19 », y était trouvée à tort et
//! bloquait le fichier.
//!
//! Ce module compte, partie par partie, les occurrences de chaque balise dans
//! ces seuls emplacements structurels : attributs et éléments d'une liste fermée
//! ([`STRUCTURAL_ATTRIBUTES`], [`STRUCTURAL_VAL_ELEMENTS`],
//! [`STRUCTURAL_TEXT_ELEMENTS`]) dont la valeur n'est faite que de chiffres, de
//! lettres majuscules (références de cellule) et de séparateurs. Le contrôle de
//! fuite retire ce nombre des occurrences trouvées dans la même partie : chaque
//! occurrence structurelle n'en compense qu'une, donc une occurrence de contenu
//! (texte, attribut hors liste, cache de tableau croisé, valeur d'une cellule
//! OpenDocument) reste toujours comptée. Toute anomalie de lecture ne retire rien.
//!
//! Les codes de langue et de pays sont crédités de la même façon, dans leur
//! propre liste fermée ([`LANGUAGE_ATTRIBUTES`], [`LANGUAGE_VAL_ELEMENTS`],
//! [`LANGUAGE_TEXT_ELEMENTS`]) et seulement s'ils ont la forme d'un code
//! (`en-US`, `fr`, `FR`) : un lieu validé « US » était trouvé dans
//! `w:eastAsia="en-US"` et bloquait tout document Word ou PowerPoint.
//!
//! Enfin, la valeur d'une cellule de texte d'un classeur à chaînes partagées
//! (`<c t="s"><v>12</v></c>`, tous ceux d'Excel) n'est que le rang de sa
//! chaîne dans `xl/sharedStrings.xml` : un âge validé « 12 » y était trouvé.
//! Elle est créditée ; celle d'une cellule numérique reste comptée.
//!
//! Le type d'une relation (`<Relationship Type="http://schemas.openxmlformats.org/
//! officeDocument/2006/relationships/worksheet">`) est une adresse fixée par la
//! norme, et l'horodatage du fichier (`<dcterms:created>2026-12-09T03:37:35Z`)
//! est écrit par le logiciel : un montant validé « 2006 » ou « 2026 » y était
//! trouvé et bloquait tout classeur. Ils sont crédités, sauf une date validée
//! trouvée dans l'horodatage. La cible d'une relation (`Target`, qui peut être
//! un lien saisi) reste comptée.

use anon_core::{EntityKind, Tag};
use anon_office::{MAX_ENTRIES, MAX_ENTRY_UNCOMPRESSED, MAX_TOTAL_UNCOMPRESSED};
use anon_replace::Replacer;
use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader, XmlVersion};
use std::collections::HashMap;
use std::io::{Cursor, Read};

/// Longueur maximale d'un nom d'entrée repris tel quel comme emplacement (même
/// règle que `anon-office`, qui nomme sinon l'entrée par son rang).
const PLAIN_NAME_MAX_BYTES: usize = 160;
/// Longueur maximale d'une valeur structurelle.
const MAX_STRUCTURAL_CHARS: usize = 64;

/// Attributs (nom local) qui ne portent jamais de contenu : références,
/// indices, tailles et positions (SpreadsheetML, WordprocessingML, DrawingML,
/// OpenDocument). Les attributs qui peuvent porter une valeur saisie (`v`,
/// `val`, `value`, `name`, `descr`, `title`, `formula`…) n'y sont pas.
const STRUCTURAL_ATTRIBUTES: &[&str] = &[
    // SpreadsheetML : références, styles, vues, mise en page.
    "r",
    "ref",
    "sqref",
    "spans",
    "s",
    "min",
    "max",
    "width",
    "customWidth",
    "customHeight",
    "ht",
    "outlineLevel",
    "outlineLevelRow",
    "outlineLevelCol",
    "count",
    "uniqueCount",
    "sheetId",
    "numFmtId",
    "fontId",
    "fillId",
    "borderId",
    "xfId",
    "dxfId",
    "dyDescent",
    "activeTab",
    "firstSheet",
    "topLeftCell",
    "activeCell",
    "defaultRowHeight",
    "defaultColWidth",
    "baseColWidth",
    "workbookViewId",
    "zoomScale",
    "zoomScaleNormal",
    "zoomScalePageLayoutView",
    "zoomScaleSheetLayoutView",
    "windowWidth",
    "windowHeight",
    "xWindow",
    "yWindow",
    "tabRatio",
    "xSplit",
    "ySplit",
    "iconId",
    "priority",
    "indexed",
    "theme",
    "tint",
    "rgb",
    "authorId",
    "cm",
    "vm",
    "paperSize",
    "scale",
    "fitToWidth",
    "fitToHeight",
    "horizontalDpi",
    "verticalDpi",
    "copies",
    "firstPageNumber",
    "left",
    "right",
    "top",
    "bottom",
    "header",
    "footer",
    "id",
    // WordprocessingML : styles, espacements, retraits, sections, révisions.
    "uiPriority",
    "after",
    "before",
    "line",
    "afterLines",
    "beforeLines",
    "firstLine",
    "hanging",
    "start",
    "end",
    "gutter",
    "space",
    "linePitch",
    "charSpace",
    "num",
    "w",
    "h",
    "code",
    "abstractNumId",
    "numId",
    "ilvl",
    "rsidR",
    "rsidRPr",
    "rsidRDefault",
    "rsidP",
    "rsidTr",
    "rsidSect",
    "rsidDel",
    "paraId",
    "textId",
    "distT",
    "distB",
    "distL",
    "distR",
    "tblpX",
    "tblpY",
    "percent",
    "pos",
    // DrawingML : positions, tailles, marges, effets.
    "x",
    "y",
    "cx",
    "cy",
    "rot",
    "l",
    "t",
    "b",
    "lIns",
    "tIns",
    "rIns",
    "bIns",
    "marL",
    "marR",
    "indent",
    "lvl",
    "spc",
    "kern",
    "baseline",
    "sz",
    "defTabSz",
    "idx",
    "ang",
    "dist",
    "dir",
    "blurRad",
    "stA",
    "endA",
    "stPos",
    "endPos",
    "sx",
    "sy",
    "kx",
    "ky",
    "fov",
    "rad",
    "numCol",
    "spcCol",
    // OpenDocument : répétitions et fusions de cellules, niveaux.
    "number-columns-repeated",
    "number-rows-repeated",
    "number-columns-spanned",
    "number-rows-spanned",
    "number-matrix-columns-spanned",
    "number-matrix-rows-spanned",
    "z-index",
    "outline-level",
    "start-value",
    "level",
];

/// Éléments (nom local) dont l'attribut `val` est un réglage de mise en forme :
/// taille de police, interligne, priorité de style, transformations de couleur,
/// indices et réglages d'un graphique. Ailleurs, `val` peut porter une valeur
/// saisie (filtre automatique, champ de formulaire, variable de document) et
/// reste compté.
const STRUCTURAL_VAL_ELEMENTS: &[&str] = &[
    "sz",
    "szCs",
    "kern",
    "position",
    "spacing",
    "w",
    "uiPriority",
    "outlineLvl",
    "ilvl",
    "numId",
    "abstractNumId",
    "start",
    "lvlRestart",
    "defaultTabStop",
    "gridSpan",
    "tblStyleRowBandSize",
    "tblStyleColBandSize",
    "family",
    "charset",
    "alpha",
    "alphaMod",
    "alphaOff",
    "lumMod",
    "lumOff",
    "shade",
    "tint",
    "satMod",
    "satOff",
    "hueMod",
    "hueOff",
    "hue",
    "sat",
    "lum",
    "red",
    "green",
    "blue",
    "spcPct",
    "spcPts",
    "buSzPct",
    "buSzPts",
    "idx",
    "order",
    "axId",
    "crossAx",
    "ptCount",
    "gapWidth",
    "overlap",
    "holeSize",
    "firstSliceAng",
    "explosion",
    "lblOffset",
    "tickLblSkip",
    "tickMarkSkip",
    "rotX",
    "rotY",
    "depthPercent",
    "hPercent",
    "gapDepth",
    "bubbleScale",
];

/// Attributs (nom local) dont la valeur est un code de langue, de pays ou
/// d'écriture : `lang` et `altLang` de DrawingML, `xml:lang`, `fo:language`,
/// `fo:country` et leurs variantes d'OpenDocument.
const LANGUAGE_ATTRIBUTES: &[&str] = &[
    "lang",
    "altLang",
    "language",
    "country",
    "script",
    "language-asian",
    "country-asian",
    "script-asian",
    "language-complex",
    "country-complex",
    "script-complex",
    "rfc-language-tag",
    "rfc-language-tag-asian",
    "rfc-language-tag-complex",
];

/// Éléments (nom local) de WordprocessingML dont les attributs de
/// [`LANGUAGE_VAL_ATTRIBUTES`] sont des codes de langue (`<w:lang>`,
/// `<w:themeFontLang>`).
const LANGUAGE_VAL_ELEMENTS: &[&str] = &["lang", "themeFontLang"];
/// Attributs des éléments de [`LANGUAGE_VAL_ELEMENTS`] : langue latine,
/// d'Asie orientale, bidirectionnelle.
const LANGUAGE_VAL_ATTRIBUTES: &[&str] = &["val", "eastAsia", "bidi"];
/// Éléments (nom local) dont le texte est un code de langue
/// (`<dc:language>` des propriétés du document).
const LANGUAGE_TEXT_ELEMENTS: &[&str] = &["language"];
/// Nom donné, dans la pile des éléments, à une cellule de tableur dont la
/// valeur est le rang d'une chaîne partagée (`<c t="s">`).
const SHARED_STRING_CELL: &str = "c[t=s]";
/// Élément de la valeur d'une cellule de tableur.
const CELL_VALUE_ELEMENT: &str = "v";

/// Élément et attribut du type d'une relation (parties `.rels`).
const RELATIONSHIP_ELEMENT: &str = "Relationship";
const RELATIONSHIP_TYPE_ATTRIBUTE: &str = "Type";
/// Débuts des adresses de type de relation fixées par les normes OOXML
/// (transitionnelle, stricte) et par Microsoft.
const RELATIONSHIP_TYPE_PREFIXES: &[&str] = &[
    "http://schemas.openxmlformats.org/",
    "http://purl.oclc.org/ooxml/",
    "http://schemas.microsoft.com/",
];
/// Éléments (nom local) dont le texte est l'horodatage du fichier, écrit par le
/// logiciel (`docProps/core.xml`).
const TIMESTAMP_TEXT_ELEMENTS: &[&str] = &["created", "modified", "lastPrinted"];

/// Longueur maximale d'un code de langue (BCP 47 : langue, écriture, pays).
const MAX_LANGUAGE_TAG_CHARS: usize = 16;
/// Longueur maximale de la sous-étiquette de langue (`x`, `fr`, `haw`).
const MAX_LANGUAGE_SUBTAG_CHARS: usize = 3;
/// Longueur d'une sous-étiquette d'écriture (`Latn`, `Hans`) ou du `none` de
/// `x-none`.
const SCRIPT_SUBTAG_CHARS: usize = 4;

/// Éléments (nom local) dont le texte est structurel : ancrage d'un dessin
/// dans une feuille, statistiques du document (`docProps/app.xml`).
const STRUCTURAL_TEXT_ELEMENTS: &[&str] = &[
    "row",
    "col",
    "rowOff",
    "colOff",
    "Pages",
    "Words",
    "Characters",
    "CharactersWithSpaces",
    "Lines",
    "Paragraphs",
    "TotalTime",
    "DocSecurity",
    "Slides",
    "Notes",
    "HiddenSlides",
    "MMClips",
    "AppVersion",
    "revision",
];

/// Emplacement d'une entrée, tel que `anon-office` le donne dans `deep_scan`.
fn label(name: &str, index: usize) -> String {
    let plain = name.len() <= PLAIN_NAME_MAX_BYTES
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "/._-[] ".contains(c));
    if plain {
        name.to_string()
    } else {
        format!("entrée n° {}", index.saturating_add(1))
    }
}

/// Vrai pour une valeur faite de chiffres, de lettres majuscules (références de
/// cellule, couleurs) et de séparateurs, avec au moins un chiffre.
fn structural_value(s: &str) -> bool {
    let s = s.trim();
    !s.is_empty()
        && s.len() <= MAX_STRUCTURAL_CHARS
        && s.chars().any(|c| c.is_ascii_digit())
        && s.chars()
            .all(|c| c.is_ascii_digit() || c.is_ascii_uppercase() || "$:.,;-+% ".contains(c))
}

/// Vrai pour un code de langue ou de pays (BCP 47, `_` accepté) : une
/// sous-étiquette de langue d'une à trois lettres, puis des sous-étiquettes
/// d'écriture (quatre lettres) ou de pays (deux lettres ou trois chiffres) ;
/// un code de pays seul (`fo:country="US"`) est une sous-étiquette de deux
/// lettres. `Dupont` n'en est pas un.
fn language_tag(s: &str) -> bool {
    let s = s.trim();
    if s.is_empty() || s.len() > MAX_LANGUAGE_TAG_CHARS {
        return false;
    }
    let letters = |p: &str| p.chars().all(|c| c.is_ascii_alphabetic());
    let region = |p: &str| {
        (p.len() == 2 && letters(p)) || (p.len() == 3 && p.chars().all(|c| c.is_ascii_digit()))
    };
    let mut parts = s.split(['-', '_']);
    let first_ok = parts
        .next()
        .is_some_and(|p| (1..=MAX_LANGUAGE_SUBTAG_CHARS).contains(&p.len()) && letters(p));
    first_ok && parts.all(|p| region(p) || (p.len() == SCRIPT_SUBTAG_CHARS && letters(p)))
}

/// Nom d'un élément ouvert, pour la pile : [`SHARED_STRING_CELL`] pour une
/// cellule de texte à chaîne partagée, le nom local sinon.
fn stack_name(e: &BytesStart<'_>) -> String {
    let name = local_name(e.name().as_ref()).to_string();
    let shared = name == "c"
        && e.attributes()
            .with_checks(false)
            .flatten()
            .any(|a| local_name(a.key.as_ref()) == "t" && &*a.value == "s");
    if shared {
        SHARED_STRING_CELL.to_string()
    } else {
        name
    }
}

fn local_name(name: &str) -> &str {
    name.rsplit_once(':').map_or(name, |(_, l)| l)
}

/// Occurrences structurelles d'un texte, ajoutées au compte de la partie.
fn credit(counts: &mut HashMap<Tag, usize>, replacer: &Replacer, text: &str) {
    if structural_value(text) {
        credit_matches(counts, replacer, text);
    }
}

/// Occurrences d'un code de langue, ajoutées au compte de la partie.
fn credit_language(counts: &mut HashMap<Tag, usize>, replacer: &Replacer, text: &str) {
    if language_tag(text) {
        credit_matches(counts, replacer, text);
    }
}

/// Type de relation fixé par une norme : adresse connue, sans espace.
fn relationship_type(s: &str) -> bool {
    RELATIONSHIP_TYPE_PREFIXES.iter().any(|p| s.starts_with(p))
        && s.len() <= MAX_RELATIONSHIP_TYPE_CHARS
        && !s.chars().any(char::is_whitespace)
}

/// Longueur maximale d'un type de relation.
const MAX_RELATIONSHIP_TYPE_CHARS: usize = 160;

/// Occurrences d'un horodatage, ajoutées au compte de la partie : une date
/// validée qui s'y trouve reste comptée.
fn credit_timestamp(counts: &mut HashMap<Tag, usize>, replacer: &Replacer, text: &str) {
    if !structural_value(text) {
        return;
    }
    for m in replacer.matches(text) {
        if matches!(m.tag.kind, EntityKind::Date | EntityKind::DateNaiss) {
            continue;
        }
        let n = counts.entry(m.tag).or_insert(0);
        *n = n.saturating_add(1);
    }
}

fn credit_matches(counts: &mut HashMap<Tag, usize>, replacer: &Replacer, text: &str) {
    for m in replacer.matches(text) {
        let n = counts.entry(m.tag).or_insert(0);
        *n = n.saturating_add(1);
    }
}

fn credit_attributes(counts: &mut HashMap<Tag, usize>, replacer: &Replacer, e: &BytesStart<'_>) {
    let element = local_name(e.name().as_ref()).to_string();
    for attr in e.attributes().with_checks(false).flatten() {
        let key = local_name(attr.key.as_ref());
        if element == RELATIONSHIP_ELEMENT && key == RELATIONSHIP_TYPE_ATTRIBUTE {
            if let Ok(value) = attr.normalized_value(XmlVersion::Explicit1_0)
                && relationship_type(&value)
            {
                credit_matches(counts, replacer, &value);
            }
            continue;
        }
        let structural = STRUCTURAL_ATTRIBUTES.contains(&key)
            || (key == "val" && STRUCTURAL_VAL_ELEMENTS.contains(&element.as_str()));
        let language = LANGUAGE_ATTRIBUTES.contains(&key)
            || (LANGUAGE_VAL_ATTRIBUTES.contains(&key)
                && LANGUAGE_VAL_ELEMENTS.contains(&element.as_str()));
        if !structural && !language {
            continue;
        }
        if let Ok(value) = attr.normalized_value(XmlVersion::Explicit1_0) {
            if structural {
                credit(counts, replacer, &value);
            } else {
                credit_language(counts, replacer, &value);
            }
        }
    }
}

/// Texte accumulé depuis la dernière balise : compté s'il appartient à un
/// élément structurel et qu'aucune entité, section CDATA ou commentaire ne s'y
/// mêle.
struct PendingText {
    text: String,
    pure: bool,
}

impl PendingText {
    fn flush(&mut self, counts: &mut HashMap<Tag, usize>, replacer: &Replacer, stack: &[String]) {
        let top = stack.last().map(String::as_str).unwrap_or("");
        let parent = stack.iter().rev().nth(1).map(String::as_str);
        let shared_index = top == CELL_VALUE_ELEMENT && parent == Some(SHARED_STRING_CELL);
        if self.pure && (STRUCTURAL_TEXT_ELEMENTS.contains(&top) || shared_index) {
            credit(counts, replacer, &self.text);
        } else if self.pure && TIMESTAMP_TEXT_ELEMENTS.contains(&top) {
            credit_timestamp(counts, replacer, &self.text);
        } else if self.pure && LANGUAGE_TEXT_ELEMENTS.contains(&top) {
            credit_language(counts, replacer, &self.text);
        }
        self.text.clear();
        self.pure = true;
    }
}

/// Occurrences structurelles d'une partie XML. `None` si elle est mal formée :
/// rien n'est alors retiré pour cette partie.
fn part_counts(src: &str, replacer: &Replacer) -> Option<HashMap<Tag, usize>> {
    let mut reader = Reader::from_str(src);
    reader.config_mut().check_end_names = false;
    let mut counts: HashMap<Tag, usize> = HashMap::new();
    let mut stack: Vec<String> = Vec::new();
    let mut pending = PendingText {
        text: String::new(),
        pure: true,
    };
    loop {
        match reader.read_event().ok()? {
            Event::Start(e) => {
                pending.flush(&mut counts, replacer, &stack);
                credit_attributes(&mut counts, replacer, &e);
                stack.push(stack_name(&e));
            }
            Event::Empty(e) => {
                pending.flush(&mut counts, replacer, &stack);
                credit_attributes(&mut counts, replacer, &e);
            }
            Event::End(_) => {
                pending.flush(&mut counts, replacer, &stack);
                stack.pop()?;
            }
            Event::Text(t) => pending.text.push_str(&t.xml10_content()),
            Event::Eof if stack.is_empty() => break,
            Event::Eof => return None,
            // Référence d'entité, CDATA, commentaire : le texte n'est plus sûr.
            _ => pending.pure = false,
        }
    }
    Some(counts)
}

/// Occurrences de chaque balise dans les emplacements structurels de chaque
/// partie XML d'un paquet (clé : emplacement tel que donné par `deep_scan`).
/// Vide si les octets ne sont pas un paquet lisible ; les fichiers embarqués ne
/// sont pas parcourus (rien n'y est retiré).
pub(crate) fn structural_counts(
    bytes: &[u8],
    replacer: &Replacer,
) -> HashMap<(String, Tag), usize> {
    let mut out = HashMap::new();
    let Ok(mut archive) = zip::ZipArchive::new(Cursor::new(bytes)) else {
        return out;
    };
    if archive.len() > MAX_ENTRIES {
        return out;
    }
    let mut budget = MAX_TOTAL_UNCOMPRESSED;
    for i in 0..archive.len() {
        let Ok(mut entry) = archive.by_index(i) else {
            continue;
        };
        let Ok(name) = entry.name().map(|n| n.into_owned()) else {
            continue;
        };
        let lname = name.to_ascii_lowercase();
        let ext = lname.rsplit_once('.').map(|(_, e)| e).unwrap_or("");
        if entry.is_dir()
            || lname.contains("/embeddings/")
            || !matches!(ext, "xml" | "rels" | "vml" | "rdf")
        {
            continue;
        }
        let limit = MAX_ENTRY_UNCOMPRESSED.min(budget);
        if entry.size() > limit {
            continue;
        }
        let mut raw = Vec::new();
        if (&mut entry).take(limit).read_to_end(&mut raw).is_err() {
            continue;
        }
        budget = budget.saturating_sub(raw.len() as u64);
        let body = raw.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&raw);
        let src = String::from_utf8_lossy(body);
        let Some(counts) = part_counts(&src, replacer) else {
            continue;
        };
        let part = label(&name, i);
        for (tag, n) in counts {
            out.insert((part.clone(), tag), n);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use anon_core::{Session, Source};
    use anon_replace::SessionExt;

    fn replacer(values: &[(EntityKind, &str)]) -> (Replacer, Vec<Tag>) {
        let mut s = Session::new();
        let tags = values
            .iter()
            .filter_map(|(k, v)| s.intern(*k, v, Source::Manual))
            .collect();
        (Replacer::new(&s), tags)
    }

    #[test]
    fn structural_values() {
        for ok in [
            "19",
            "A19",
            "1:19",
            "$B$2:$C$19",
            "0.75",
            "FF000019",
            "B2 C5",
        ] {
            assert!(structural_value(ok), "{ok}");
        }
        for ko in ["", "ABC", "Dupont 19", "rId19", "19 ans", "é19"] {
            assert!(!structural_value(ko), "{ko}");
        }
    }

    #[test]
    fn counts_only_listed_locations() {
        let (r, tags) = replacer(&[(EntityKind::Age, "19")]);
        let tag = tags[0];
        let xml = r#"<worksheet><sheetData>
            <row r="19" spans="1:19"><c r="A19" s="19"><v>19</v></c></row>
            </sheetData>
            <autoFilter><filterColumn><filters><filter val="19"/></filters></filterColumn></autoFilter>
            <x:sz val="19"/><pivot><n v="19"/></pivot>
            <xdr:row>19</xdr:row><t>19</t></worksheet>"#;
        let counts = part_counts(xml, &r).unwrap();
        // r="19", spans="1:19", s="19", <sz val>, <xdr:row> ; pas la valeur
        // de la cellule, ni le filtre, ni le cache, ni le texte.
        assert_eq!(counts.get(&tag), Some(&5));
    }

    #[test]
    fn language_tags() {
        for ok in [
            "en-US",
            "fr",
            "FR",
            "x-none",
            "zh-Hans-CN",
            "es-419",
            "fr_FR",
        ] {
            assert!(language_tag(ok), "{ok}");
        }
        for ko in [
            "",
            "Dupont",
            "US 19",
            "en-Dupont",
            "fr-FR-",
            "Nouméa",
            "en US",
        ] {
            assert!(!language_tag(ko), "{ko}");
        }
    }

    /// Lot 11 : un lieu « US » était trouvé dans les codes de langue d'un
    /// document Word ou PowerPoint ; le texte, lui, reste toujours compté.
    #[test]
    fn counts_language_tags_not_content() {
        let (r, tags) = replacer(&[(EntityKind::Lieu, "US")]);
        let tag = tags[0];
        let xml = r#"<root>
            <w:lang w:val="fr-FR" w:eastAsia="en-US" w:bidi="ar-SA"/>
            <w:themeFontLang w:val="en-US"/>
            <a:rPr lang="en-US" altLang="en-US"/>
            <style:text-properties fo:language="en" fo:country="US"/>
            <dc:language>en-US</dc:language>
            <w:t>US</w:t><w:t>en-US</w:t><a:t>(US)</a:t>
            <w:sdt w:val="US"/><w:lang w:val="Dupont US"/>
            </root>"#;
        let counts = part_counts(xml, &r).unwrap();
        // eastAsia, themeFontLang, lang, altLang, fo:country, dc:language ; pas
        // le texte, ni un `val` hors de `<w:lang>`, ni ce qui n'est pas un code.
        assert_eq!(counts.get(&tag), Some(&6));
    }

    /// Lot 11 : le rang d'une chaîne partagée n'est pas un contenu ; la valeur
    /// d'une cellule numérique ou d'un cache de graphique, si.
    #[test]
    fn counts_shared_string_indexes_not_numbers() {
        let (r, tags) = replacer(&[(EntityKind::Age, "12")]);
        let tag = tags[0];
        let xml = r#"<worksheet><sheetData><row r="2">
            <c r="A2" t="s"><v>12</v></c>
            <c r="B2"><v>12</v></c><c r="C2" t="n"><v>12</v></c>
            <c r="D2" t="str"><v>12</v></c><c r="E2" t="s"><f>12</f></c>
            </row></sheetData>
            <c:pt idx="0"><c:v>12</c:v></c:pt></worksheet>"#;
        let counts = part_counts(xml, &r).unwrap();
        assert_eq!(counts.get(&tag), Some(&1));
    }

    /// Un montant « 2006 » était trouvé dans l'adresse du type de chaque
    /// relation d'un paquet OOXML, et « 2026 » dans l'horodatage du fichier :
    /// tout classeur était refusé. La cible d'une relation reste comptée.
    #[test]
    fn counts_relationship_types_not_targets() {
        let (r, tags) = replacer(&[(EntityKind::Montant, "2006")]);
        let tag = tags[0];
        let xml = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
            <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/>
            <Relationship Id="rId2" Type="http://purl.oclc.org/ooxml/officeDocument/relationships/2006"/>
            <Relationship Id="rId3" Type="http://example.com/2006" Target="https://example.com/2006" TargetMode="External"/>
            </Relationships>"#;
        let counts = part_counts(xml, &r).unwrap();
        assert_eq!(counts.get(&tag), Some(&2));
    }

    #[test]
    fn counts_timestamps_but_not_dates() {
        let xml = r#"<cp:coreProperties>
            <dc:title>2026</dc:title>
            <dcterms:created xsi:type="dcterms:W3CDTF">2026-12-09T03:37:35Z</dcterms:created>
            <dcterms:modified xsi:type="dcterms:W3CDTF">2026-12-09T03:37:36Z</dcterms:modified>
            </cp:coreProperties>"#;
        // L'horodatage seulement, pas le titre.
        let (r, tags) = replacer(&[(EntityKind::Montant, "2026")]);
        assert_eq!(part_counts(xml, &r).unwrap().get(&tags[0]), Some(&2));
        // Jamais une date validée.
        let (r, tags) = replacer(&[(EntityKind::Date, "2026-12-09")]);
        assert_eq!(part_counts(xml, &r).unwrap().get(&tags[0]), None);
    }

    #[test]
    fn malformed_part_gives_nothing() {
        let (r, _) = replacer(&[(EntityKind::Age, "19")]);
        assert!(part_counts(r#"<row r="19"><c>"#, &r).is_none());
        assert!(structural_counts(b"pas un zip", &r).is_empty());
    }

    #[test]
    fn labels_follow_anon_office() {
        assert_eq!(
            label("xl/worksheets/sheet1.xml", 3),
            "xl/worksheets/sheet1.xml"
        );
        assert_eq!(label("xl/données.xml", 3), "entrée n° 4");
    }
}
