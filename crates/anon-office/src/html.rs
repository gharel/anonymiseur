//! Pages HTML (`html`, `htm`).
//!
//! Lecture en flux d'un sous-ensemble sûr du HTML : texte des éléments (entités
//! `&eacute;` et `&#233;` décodées, blancs repliés), paragraphes découpés aux
//! éléments de bloc, attributs `title`, `alt`, `aria-label`, `placeholder`,
//! `value` (champs), `content` (`<meta>`) et `href` (par
//! `TextTransform::apply_uri`), titre de la page, commentaires. Le contenu de
//! `<script>` et `<style>` n'est jamais lu ni modifié.
//!
//! Le fichier produit est le même HTML : seuls les morceaux de texte touchés
//! par un remplacement sont réécrits, le reste est recopié à l'identique.
//! L'encodage est conservé ; un caractère qu'il ne sait pas représenter est
//! écrit en référence numérique (`&#321;`).
//!
//! Contrôle de fuite (`deep_scan`) : paragraphes, toutes les valeurs
//! d'attributs (décodées, et décodées du codage en pourcent), le document
//! entier entités décodées, scripts, styles et commentaires compris. Une entité
//! nommée inconnue collée à une lettre (`&Xstrok;ukasz`) pourrait cacher une
//! partie de mot : le fichier est alors refusé plutôt que mal lu.

use crate::para::Para;
use crate::textfile::{CP1252_HIGH, Encoding, decode, encode};
use crate::xml::{Patch, apply_patches, escape_text};
use anon_core::{
    BlockContext, BlockRole, Extraction, FormatError, Handler, Output, TextBlock, TextTransform,
    TransformOptions,
};
use std::ops::Range;

/// Pages HTML.
#[derive(Debug, Clone, Copy, Default)]
pub struct HtmlHandler;

/// Emplacement affiché des blocs (jamais de contenu).
const PART: &str = "html";
/// Longueur maximale d'un nom d'entité.
const MAX_ENTITY_NAME: usize = 32;

// ---------------------------------------------------------------------------
// Entités

/// Entités Latin-1 (U+00A0 à U+00FF), dans l'ordre : aussi reconnues sans
/// point-virgule final (forme héritée).
const LATIN1: [&str; 96] = [
    "nbsp", "iexcl", "cent", "pound", "curren", "yen", "brvbar", "sect", "uml", "copy", "ordf",
    "laquo", "not", "shy", "reg", "macr", "deg", "plusmn", "sup2", "sup3", "acute", "micro",
    "para", "middot", "cedil", "sup1", "ordm", "raquo", "frac14", "frac12", "frac34", "iquest",
    "Agrave", "Aacute", "Acirc", "Atilde", "Auml", "Aring", "AElig", "Ccedil", "Egrave", "Eacute",
    "Ecirc", "Euml", "Igrave", "Iacute", "Icirc", "Iuml", "ETH", "Ntilde", "Ograve", "Oacute",
    "Ocirc", "Otilde", "Ouml", "times", "Oslash", "Ugrave", "Uacute", "Ucirc", "Uuml", "Yacute",
    "THORN", "szlig", "agrave", "aacute", "acirc", "atilde", "auml", "aring", "aelig", "ccedil",
    "egrave", "eacute", "ecirc", "euml", "igrave", "iacute", "icirc", "iuml", "eth", "ntilde",
    "ograve", "oacute", "ocirc", "otilde", "ouml", "divide", "oslash", "ugrave", "uacute", "ucirc",
    "uuml", "yacute", "thorn", "yuml",
];

/// Autres entités aussi reconnues sans point-virgule final.
const LEGACY: &[(&str, u32)] = &[
    ("amp", 38),
    ("lt", 60),
    ("gt", 62),
    ("quot", 34),
    ("AMP", 38),
    ("LT", 60),
    ("GT", 62),
    ("QUOT", 34),
    ("COPY", 169),
    ("REG", 174),
];

/// Entités nommées (HTML 4.01, ponctuation ASCII et lettres latines étendues
/// de HTML5), hors Latin-1.
const NAMED: &[(&str, u32)] = &[
    // HTML 4.01 : caractères spéciaux.
    ("apos", 39),
    ("OElig", 338),
    ("oelig", 339),
    ("Scaron", 352),
    ("scaron", 353),
    ("Yuml", 376),
    ("circ", 710),
    ("tilde", 732),
    ("ensp", 8194),
    ("emsp", 8195),
    ("thinsp", 8201),
    ("zwnj", 8204),
    ("zwj", 8205),
    ("lrm", 8206),
    ("rlm", 8207),
    ("ndash", 8211),
    ("mdash", 8212),
    ("lsquo", 8216),
    ("rsquo", 8217),
    ("sbquo", 8218),
    ("ldquo", 8220),
    ("rdquo", 8221),
    ("bdquo", 8222),
    ("dagger", 8224),
    ("Dagger", 8225),
    ("permil", 8240),
    ("lsaquo", 8249),
    ("rsaquo", 8250),
    ("euro", 8364),
    // HTML 4.01 : symboles et lettres grecques.
    ("fnof", 402),
    ("Alpha", 913),
    ("Beta", 914),
    ("Gamma", 915),
    ("Delta", 916),
    ("Epsilon", 917),
    ("Zeta", 918),
    ("Eta", 919),
    ("Theta", 920),
    ("Iota", 921),
    ("Kappa", 922),
    ("Lambda", 923),
    ("Mu", 924),
    ("Nu", 925),
    ("Xi", 926),
    ("Omicron", 927),
    ("Pi", 928),
    ("Rho", 929),
    ("Sigma", 931),
    ("Tau", 932),
    ("Upsilon", 933),
    ("Phi", 934),
    ("Chi", 935),
    ("Psi", 936),
    ("Omega", 937),
    ("alpha", 945),
    ("beta", 946),
    ("gamma", 947),
    ("delta", 948),
    ("epsilon", 949),
    ("zeta", 950),
    ("eta", 951),
    ("theta", 952),
    ("iota", 953),
    ("kappa", 954),
    ("lambda", 955),
    ("mu", 956),
    ("nu", 957),
    ("xi", 958),
    ("omicron", 959),
    ("pi", 960),
    ("rho", 961),
    ("sigmaf", 962),
    ("sigma", 963),
    ("tau", 964),
    ("upsilon", 965),
    ("phi", 966),
    ("chi", 967),
    ("psi", 968),
    ("omega", 969),
    ("thetasym", 977),
    ("upsih", 978),
    ("piv", 982),
    ("bull", 8226),
    ("hellip", 8230),
    ("prime", 8242),
    ("Prime", 8243),
    ("oline", 8254),
    ("frasl", 8260),
    ("weierp", 8472),
    ("image", 8465),
    ("real", 8476),
    ("trade", 8482),
    ("alefsym", 8501),
    ("larr", 8592),
    ("uarr", 8593),
    ("rarr", 8594),
    ("darr", 8595),
    ("harr", 8596),
    ("crarr", 8629),
    ("lArr", 8656),
    ("uArr", 8657),
    ("rArr", 8658),
    ("dArr", 8659),
    ("hArr", 8660),
    ("forall", 8704),
    ("part", 8706),
    ("exist", 8707),
    ("empty", 8709),
    ("nabla", 8711),
    ("isin", 8712),
    ("notin", 8713),
    ("ni", 8715),
    ("prod", 8719),
    ("sum", 8721),
    ("minus", 8722),
    ("lowast", 8727),
    ("radic", 8730),
    ("prop", 8733),
    ("infin", 8734),
    ("ang", 8736),
    ("and", 8743),
    ("or", 8744),
    ("cap", 8745),
    ("cup", 8746),
    ("int", 8747),
    ("there4", 8756),
    ("sim", 8764),
    ("cong", 8773),
    ("asymp", 8776),
    ("ne", 8800),
    ("equiv", 8801),
    ("le", 8804),
    ("ge", 8805),
    ("sub", 8834),
    ("sup", 8835),
    ("nsub", 8836),
    ("sube", 8838),
    ("supe", 8839),
    ("oplus", 8853),
    ("otimes", 8855),
    ("perp", 8869),
    ("sdot", 8901),
    ("lceil", 8968),
    ("rceil", 8969),
    ("lfloor", 8970),
    ("rfloor", 8971),
    ("lang", 10216),
    ("rang", 10217),
    ("loz", 9674),
    ("spades", 9824),
    ("clubs", 9827),
    ("hearts", 9829),
    ("diams", 9830),
    // HTML5 : ponctuation ASCII (adresses déguisées : `jean&commat;example.com`).
    ("Tab", 9),
    ("NewLine", 10),
    ("excl", 33),
    ("num", 35),
    ("dollar", 36),
    ("percnt", 37),
    ("lpar", 40),
    ("rpar", 41),
    ("ast", 42),
    ("midast", 42),
    ("plus", 43),
    ("comma", 44),
    ("period", 46),
    ("sol", 47),
    ("colon", 58),
    ("semi", 59),
    ("equals", 61),
    ("quest", 63),
    ("commat", 64),
    ("lsqb", 91),
    ("lbrack", 91),
    ("bsol", 92),
    ("rsqb", 93),
    ("rbrack", 93),
    ("Hat", 94),
    ("lowbar", 95),
    ("UnderBar", 95),
    ("grave", 96),
    ("DiacriticalGrave", 96),
    ("lcub", 123),
    ("lbrace", 123),
    ("verbar", 124),
    ("vert", 124),
    ("VerticalLine", 124),
    ("rcub", 125),
    ("rbrace", 125),
    ("NonBreakingSpace", 160),
    ("hyphen", 8208),
    ("dash", 8208),
    // HTML5 : lettres latines étendues (U+0100 à U+017F).
    ("Amacr", 256),
    ("amacr", 257),
    ("Abreve", 258),
    ("abreve", 259),
    ("Aogon", 260),
    ("aogon", 261),
    ("Cacute", 262),
    ("cacute", 263),
    ("Ccirc", 264),
    ("ccirc", 265),
    ("Cdot", 266),
    ("cdot", 267),
    ("Ccaron", 268),
    ("ccaron", 269),
    ("Dcaron", 270),
    ("dcaron", 271),
    ("Dstrok", 272),
    ("dstrok", 273),
    ("Emacr", 274),
    ("emacr", 275),
    ("Edot", 278),
    ("edot", 279),
    ("Eogon", 280),
    ("eogon", 281),
    ("Ecaron", 282),
    ("ecaron", 283),
    ("Gcirc", 284),
    ("gcirc", 285),
    ("Gbreve", 286),
    ("gbreve", 287),
    ("Gdot", 288),
    ("gdot", 289),
    ("Gcedil", 290),
    ("Hcirc", 292),
    ("hcirc", 293),
    ("Hstrok", 294),
    ("hstrok", 295),
    ("Itilde", 296),
    ("itilde", 297),
    ("Imacr", 298),
    ("imacr", 299),
    ("Iogon", 302),
    ("iogon", 303),
    ("Idot", 304),
    ("imath", 305),
    ("inodot", 305),
    ("IJlig", 306),
    ("ijlig", 307),
    ("Jcirc", 308),
    ("jcirc", 309),
    ("Kcedil", 310),
    ("kcedil", 311),
    ("kgreen", 312),
    ("Lacute", 313),
    ("lacute", 314),
    ("Lcedil", 315),
    ("lcedil", 316),
    ("Lcaron", 317),
    ("lcaron", 318),
    ("Lmidot", 319),
    ("lmidot", 320),
    ("Lstrok", 321),
    ("lstrok", 322),
    ("Nacute", 323),
    ("nacute", 324),
    ("Ncedil", 325),
    ("ncedil", 326),
    ("Ncaron", 327),
    ("ncaron", 328),
    ("napos", 329),
    ("ENG", 330),
    ("eng", 331),
    ("Omacr", 332),
    ("omacr", 333),
    ("Odblac", 336),
    ("odblac", 337),
    ("Racute", 340),
    ("racute", 341),
    ("Rcedil", 342),
    ("rcedil", 343),
    ("Rcaron", 344),
    ("rcaron", 345),
    ("Sacute", 346),
    ("sacute", 347),
    ("Scirc", 348),
    ("scirc", 349),
    ("Scedil", 350),
    ("scedil", 351),
    ("Tcedil", 354),
    ("tcedil", 355),
    ("Tcaron", 356),
    ("tcaron", 357),
    ("Tstrok", 358),
    ("tstrok", 359),
    ("Utilde", 360),
    ("utilde", 361),
    ("Umacr", 362),
    ("umacr", 363),
    ("Ubreve", 364),
    ("ubreve", 365),
    ("Uring", 366),
    ("uring", 367),
    ("Udblac", 368),
    ("udblac", 369),
    ("Uogon", 370),
    ("uogon", 371),
    ("Wcirc", 372),
    ("wcirc", 373),
    ("Ycirc", 374),
    ("ycirc", 375),
    ("Zacute", 377),
    ("zacute", 378),
    ("Zdot", 379),
    ("zdot", 380),
    ("Zcaron", 381),
    ("zcaron", 382),
    ("imped", 437),
    ("gacute", 501),
];

/// Caractère d'une entité nommée suivie de `;`.
fn named(name: &str) -> Option<char> {
    if let Some(i) = LATIN1.iter().position(|n| *n == name) {
        return u32::try_from(i).ok().and_then(|i| char::from_u32(0xA0 + i));
    }
    LEGACY
        .iter()
        .chain(NAMED)
        .find(|(n, _)| *n == name)
        .and_then(|(_, c)| char::from_u32(*c))
}

/// Caractère d'une entité héritée écrite sans `;`.
fn legacy(name: &str) -> Option<char> {
    if let Some(i) = LATIN1.iter().position(|n| *n == name) {
        return u32::try_from(i).ok().and_then(|i| char::from_u32(0xA0 + i));
    }
    LEGACY
        .iter()
        .find(|(n, _)| *n == name)
        .and_then(|(_, c)| char::from_u32(*c))
}

/// Caractère d'une référence numérique, comme le lit un navigateur.
fn numeric(code: u32) -> char {
    match code {
        0 | 0xD800..=0xDFFF => '\u{FFFD}',
        0x80..=0x9F => usize::try_from(code - 0x80)
            .ok()
            .and_then(|i| CP1252_HIGH.get(i))
            .copied()
            .unwrap_or('\u{FFFD}'),
        _ => char::from_u32(code).unwrap_or('\u{FFFD}'),
    }
}

/// Morceau d'un texte brut : texte littéral, ou référence (entité,
/// référence numérique) et son texte décodé.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Piece {
    /// Intervalle brut, absolu dans la source.
    src: Range<usize>,
    text: String,
    reference: bool,
}

/// Découpe un texte brut (`raw`, à la position `base` de la source) en
/// morceaux, références décodées. `attr` : règles d'une valeur d'attribut
/// (une entité héritée suivie d'une lettre ou de `=` n'y est pas décodée).
/// `strict` : erreur si une entité nommée inconnue touche une lettre ou un
/// chiffre (texte et attributs, que le navigateur décode) ; sans, elle reste
/// telle quelle (contenu des scripts, relu par le contrôle de fuite).
fn pieces(raw: &str, base: usize, attr: bool, strict: bool) -> Result<Vec<Piece>, FormatError> {
    let mut out: Vec<Piece> = Vec::new();
    let b = raw.as_bytes();
    let mut lit = 0usize;
    let mut i = 0usize;
    let push_lit = |out: &mut Vec<Piece>, from: usize, to: usize| {
        if to > from
            && let Some(t) = raw.get(from..to)
        {
            out.push(Piece {
                src: base + from..base + to,
                text: t.to_string(),
                reference: false,
            });
        }
    };
    while let Some(&c) = b.get(i) {
        if c != b'&' {
            i += 1;
            continue;
        }
        let Some((len, text)) = reference_at(raw, i, attr, strict)? else {
            i += 1;
            continue;
        };
        push_lit(&mut out, lit, i);
        out.push(Piece {
            src: base + i..base + i + len,
            text,
            reference: true,
        });
        i += len;
        lit = i;
    }
    push_lit(&mut out, lit, raw.len());
    Ok(out)
}

/// Référence qui commence en `at` (un `&`) : longueur brute et texte décodé.
/// `None` si ce n'est pas une référence (le `&` est alors du texte).
fn reference_at(
    raw: &str,
    at: usize,
    attr: bool,
    strict: bool,
) -> Result<Option<(usize, String)>, FormatError> {
    let rest = raw.get(at + 1..).unwrap_or("");
    let rb = rest.as_bytes();
    if rb.first() == Some(&b'#') {
        let (hex, start) = match rb.get(1) {
            Some(b'x' | b'X') => (true, 2usize),
            _ => (false, 1usize),
        };
        let digits = rb
            .iter()
            .skip(start)
            .take_while(|d| {
                if hex {
                    d.is_ascii_hexdigit()
                } else {
                    d.is_ascii_digit()
                }
            })
            .count();
        if digits == 0 {
            return Ok(None);
        }
        let num = rest.get(start..start + digits).unwrap_or("");
        let code = u32::from_str_radix(num, if hex { 16 } else { 10 }).unwrap_or(u32::MAX);
        let mut len = 1 + start + digits;
        if rb.get(start + digits) == Some(&b';') {
            len += 1;
        }
        return Ok(Some((len, numeric(code).to_string())));
    }
    let name_len = rb
        .iter()
        .take(MAX_ENTITY_NAME + 1)
        .take_while(|c| c.is_ascii_alphanumeric())
        .count();
    if name_len == 0 {
        return Ok(None);
    }
    let name = rest.get(..name_len).unwrap_or("");
    if rb.get(name_len) == Some(&b';') {
        if let Some(c) = named(name) {
            return Ok(Some((name_len + 2, c.to_string())));
        }
        // Entité inconnue : gardée telle quelle, sauf si elle touche un mot.
        let before = raw.get(..at).and_then(|h| h.chars().next_back());
        let after = rest.get(name_len + 1..).and_then(|t| t.chars().next());
        let in_word =
            before.is_some_and(char::is_alphanumeric) || after.is_some_and(char::is_alphanumeric);
        if strict && in_word {
            return Err(FormatError::Unsupported(
                "entité HTML non reconnue au milieu d'un mot : enregistrez la page en UTF-8 \
                 puis recommencez"
                    .into(),
            ));
        }
        return Ok(None);
    }
    // Forme héritée sans `;` : le plus long nom connu en tête.
    for k in (2..=name_len).rev() {
        let Some(prefix) = rest.get(..k) else {
            continue;
        };
        if let Some(c) = legacy(prefix) {
            let next = rb.get(k);
            if attr && next.is_some_and(|n| n.is_ascii_alphanumeric() || *n == b'=') {
                return Ok(None);
            }
            return Ok(Some((k + 1, c.to_string())));
        }
    }
    Ok(None)
}

/// Texte décodé d'un texte brut (texte ou attribut).
fn decoded(raw: &str, attr: bool) -> Result<String, FormatError> {
    Ok(pieces(raw, 0, attr, true)?
        .into_iter()
        .map(|p| p.text)
        .collect())
}

/// Texte décodé sans jamais échouer (page entière, scripts compris).
fn decoded_lenient(raw: &str) -> String {
    pieces(raw, 0, false, false)
        .map(|ps| ps.into_iter().map(|p| p.text).collect())
        .unwrap_or_else(|_| raw.to_owned())
}

// ---------------------------------------------------------------------------
// Découpage en jetons

/// Attribut d'une balise ouvrante.
#[derive(Debug, Clone)]
struct HAttr {
    /// Nom en minuscules.
    name: String,
    /// Valeur brute (sans guillemets) : intervalle absolu, et guillemet.
    raw: Option<Range<usize>>,
    quote: Option<u8>,
}

#[derive(Debug, Clone)]
enum Tok {
    /// Texte hors balises (intervalle brut).
    Text(Range<usize>),
    Start {
        name: String,
        attrs: Vec<HAttr>,
    },
    End {
        name: String,
    },
    /// Intérieur d'un commentaire `<!-- … -->`.
    Comment(Range<usize>),
    /// Contenu de `<script>`, `<style>` : jamais lu ni modifié.
    Raw,
    /// Contenu de `<title>` ou `<textarea>` : texte et entités, sans balises.
    RcData {
        name: String,
        range: Range<usize>,
    },
    /// Doctype, instruction de traitement, section CDATA.
    Other,
}

/// Éléments dont le contenu est du texte brut, jamais lu.
const RAW_TEXT: &[&str] = &[
    "script",
    "style",
    "xmp",
    "iframe",
    "noembed",
    "noframes",
    "plaintext",
];
/// Éléments dont le contenu est du texte avec entités, sans balises.
const RCDATA: &[&str] = &["title", "textarea"];

fn corrupt(reason: &str) -> FormatError {
    FormatError::corrupt(PART, reason)
}

/// Position de `needle` (ASCII, sans égard à la casse) à partir de `from`.
fn find_ci(s: &str, from: usize, needle: &str) -> Option<usize> {
    let hay = s.as_bytes();
    let n = needle.as_bytes();
    let last = hay.len().checked_sub(n.len())?;
    (from..=last).find(|&i| {
        hay.get(i..i + n.len())
            .is_some_and(|w| w.eq_ignore_ascii_case(n))
    })
}

/// Jetons d'une page. Une balise ou un commentaire non refermé (fichier
/// tronqué) est une erreur.
fn tokenize(src: &str) -> Result<Vec<Tok>, FormatError> {
    let b = src.as_bytes();
    let mut out = Vec::new();
    let mut i = 0usize;
    let mut text_start = 0usize;
    let flush = |out: &mut Vec<Tok>, from: usize, to: usize| {
        if to > from {
            out.push(Tok::Text(from..to));
        }
    };
    while let Some(&c) = b.get(i) {
        if c != b'<' {
            i += 1;
            continue;
        }
        let next = b.get(i + 1).copied();
        if src.get(i..).is_some_and(|r| r.starts_with("<!--")) {
            flush(&mut out, text_start, i);
            let end = src
                .get(i + 4..)
                .and_then(|r| r.find("-->"))
                .ok_or_else(|| corrupt("commentaire non refermé"))?;
            out.push(Tok::Comment(i + 4..i + 4 + end));
            i = i + 4 + end + 3;
            text_start = i;
            continue;
        }
        if matches!(next, Some(b'!' | b'?')) {
            flush(&mut out, text_start, i);
            let end = src
                .get(i..)
                .and_then(|r| r.find('>'))
                .ok_or_else(|| corrupt("balise non refermée"))?;
            out.push(Tok::Other);
            i = i + end + 1;
            text_start = i;
            continue;
        }
        let closing = next == Some(b'/');
        let name_at = if closing { i + 2 } else { i + 1 };
        if !b.get(name_at).is_some_and(u8::is_ascii_alphabetic) {
            i += 1;
            continue;
        }
        flush(&mut out, text_start, i);
        let (name, attrs, end) = parse_tag(src, name_at)?;
        i = end;
        text_start = i;
        if closing {
            out.push(Tok::End { name });
            continue;
        }
        let raw = RAW_TEXT.contains(&name.as_str());
        let rcdata = RCDATA.contains(&name.as_str());
        out.push(Tok::Start {
            name: name.clone(),
            attrs,
        });
        if raw || rcdata {
            let close = format!("</{name}");
            let stop = find_ci(src, i, &close).unwrap_or(src.len());
            if raw {
                out.push(Tok::Raw);
            } else {
                out.push(Tok::RcData {
                    name: name.clone(),
                    range: i..stop,
                });
            }
            i = stop;
            text_start = i;
        }
    }
    flush(&mut out, text_start, src.len());
    Ok(out)
}

fn is_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | b'\r' | b'\x0C')
}

/// Lit une balise dont le nom commence en `at` : nom (minuscules), attributs,
/// position après `>`.
fn parse_tag(src: &str, at: usize) -> Result<(String, Vec<HAttr>, usize), FormatError> {
    let b = src.as_bytes();
    let mut i = at;
    while b
        .get(i)
        .is_some_and(|c| !is_space(*c) && *c != b'/' && *c != b'>')
    {
        i += 1;
    }
    let name = src.get(at..i).unwrap_or("").to_ascii_lowercase();
    let mut attrs = Vec::new();
    loop {
        while b.get(i).is_some_and(|c| is_space(*c) || *c == b'/') {
            i += 1;
        }
        match b.get(i) {
            None => return Err(corrupt("balise non refermée")),
            Some(b'>') => return Ok((name, attrs, i + 1)),
            Some(_) => {}
        }
        let name_start = i;
        while b
            .get(i)
            .is_some_and(|c| !is_space(*c) && !matches!(c, b'/' | b'>' | b'='))
        {
            i += 1;
        }
        // Un `=` en tête fait partie du nom (règle HTML) ; avance toujours.
        if i == name_start {
            i += 1;
        }
        let attr_name = src.get(name_start..i).unwrap_or("").to_ascii_lowercase();
        let mut j = i;
        while b.get(j).is_some_and(|c| is_space(*c)) {
            j += 1;
        }
        if b.get(j) != Some(&b'=') {
            attrs.push(HAttr {
                name: attr_name,
                raw: None,
                quote: None,
            });
            continue;
        }
        j += 1;
        while b.get(j).is_some_and(|c| is_space(*c)) {
            j += 1;
        }
        match b.get(j) {
            Some(&q @ (b'"' | b'\'')) => {
                let close = src
                    .get(j + 1..)
                    .and_then(|r| r.find(char::from(q)))
                    .ok_or_else(|| corrupt("attribut non refermé"))?;
                attrs.push(HAttr {
                    name: attr_name,
                    raw: Some(j + 1..j + 1 + close),
                    quote: Some(q),
                });
                i = j + 1 + close + 1;
            }
            Some(_) => {
                let start = j;
                while b.get(j).is_some_and(|c| !is_space(*c) && *c != b'>') {
                    j += 1;
                }
                attrs.push(HAttr {
                    name: attr_name,
                    raw: Some(start..j),
                    quote: None,
                });
                i = j;
            }
            None => return Err(corrupt("balise non refermée")),
        }
    }
}

// ---------------------------------------------------------------------------
// Paragraphes et attributs

/// Éléments en ligne : ils ne coupent pas le paragraphe. Les éléments à
/// préfixe (`o:p`, `st1:personname` des pages enregistrées par Word) aussi.
const INLINE: &[&str] = &[
    "a", "abbr", "acronym", "b", "bdi", "bdo", "big", "cite", "code", "data", "del", "dfn", "em",
    "font", "i", "img", "ins", "kbd", "label", "mark", "nobr", "q", "rp", "rt", "ruby", "s",
    "samp", "small", "span", "strike", "strong", "sub", "sup", "time", "tt", "u", "var", "wbr",
];

fn is_inline(name: &str) -> bool {
    INLINE.contains(&name) || name.contains(':')
}

/// Attributs dont la valeur est du texte : élément (`*` : tout élément),
/// attribut, rôle.
const TEXT_ATTRIBUTES: &[(&str, &str, BlockRole)] = &[
    ("*", "title", BlockRole::Other),
    ("*", "alt", BlockRole::Other),
    ("*", "aria-label", BlockRole::Other),
    ("*", "placeholder", BlockRole::Other),
    ("meta", "content", BlockRole::Metadata),
    ("input", "value", BlockRole::Other),
    ("option", "value", BlockRole::Other),
    ("button", "value", BlockRole::Other),
];

/// Attributs de lien, passés par `TextTransform::apply_uri`.
const URI_ATTRIBUTES: &[&str] = &["href"];

/// Vrai si un lien porte un schéma d'URI (`mailto:`, `https:`, `tel:`…).
fn has_scheme(v: &str) -> bool {
    v.split_once(':').is_some_and(|(scheme, _)| {
        scheme.len() >= 2
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c))
    })
}

/// Noms de `<meta name=…>` dont le contenu est vidé à l'anonymisation.
const SCRUBBED_META: &[&str] = &["author", "creator", "publisher", "copyright"];

#[derive(Clone, Copy)]
enum Op<'a> {
    Extract,
    Transform {
        tr: &'a dyn TextTransform,
        scrub: bool,
    },
}

/// Index des débuts de ligne, pour nommer les emplacements.
struct Lines(Vec<usize>);

impl Lines {
    fn new(src: &str) -> Self {
        let mut v = vec![0];
        v.extend(src.match_indices('\n').map(|(i, _)| i + 1));
        Self(v)
    }

    fn label(&self, at: usize) -> String {
        let n = match self.0.binary_search(&at) {
            Ok(i) => i + 1,
            Err(i) => i,
        };
        format!("ligne {n}")
    }
}

struct State<'a> {
    src: &'a str,
    op: Op<'a>,
    lines: Lines,
    para: Para,
    /// Début (dans la source) du paragraphe ouvert.
    para_at: Option<usize>,
    blocks: Vec<TextBlock>,
    patches: Vec<Patch>,
    count: usize,
}

impl<'a> State<'a> {
    fn new(src: &'a str, op: Op<'a>) -> Self {
        Self {
            src,
            op,
            lines: Lines::new(src),
            para: Para::new(),
            para_at: None,
            blocks: Vec::new(),
            patches: Vec::new(),
            count: 0,
        }
    }

    /// Ajoute du texte au paragraphe : blancs repliés en une espace (un blanc
    /// en tête de paragraphe ou après un autre est ignoré), références décodées.
    fn push(&mut self, ps: Vec<Piece>) {
        for p in ps {
            if p.reference {
                self.para_at.get_or_insert(p.src.start);
                self.para.push_text(&p.text, p.src, None);
                continue;
            }
            let mut at = 0usize;
            let t = p.text.as_str();
            while at < t.len() {
                let rest = t.get(at..).unwrap_or("");
                let ws = rest.starts_with(|c: char| c.is_ascii_whitespace());
                let len = rest
                    .find(|c: char| c.is_ascii_whitespace() != ws)
                    .unwrap_or(rest.len());
                let src = p.src.start + at..p.src.start + at + len;
                if ws {
                    let open = !self.para.text.is_empty()
                        && !self.para.text.ends_with(char::is_whitespace);
                    if open {
                        self.para.push_text(" ", src, None);
                    }
                } else if let Some(word) = rest.get(..len) {
                    self.para_at.get_or_insert(src.start);
                    self.para.push_text(word, src, None);
                }
                at += len.max(1);
            }
        }
    }

    /// Termine le paragraphe ouvert : bloc, ou correctifs.
    fn flush(&mut self, role: BlockRole) {
        let para = std::mem::take(&mut self.para);
        let Some(at) = self.para_at.take() else {
            return;
        };
        let text = para.text.trim_end();
        if text.trim().is_empty() {
            return;
        }
        let ctx = BlockContext::new(self.lines.label(at), role);
        match self.op {
            Op::Extract => self.blocks.push(TextBlock {
                text: text.to_string(),
                ctx,
            }),
            Op::Transform { tr, .. } => {
                let reps = tr.replacements(&para.text, &ctx);
                if reps.is_empty() {
                    return;
                }
                let edits = para.edits(&reps, &escape_text);
                self.count += edits.applied;
                self.patches.extend(edits.patches);
            }
        }
    }

    /// Valeur d'attribut : bloc, ou correctif (guillemets ajoutés si besoin).
    /// `scrubbed` : auteur de la page, vidé à l'anonymisation (emplacement
    /// marqué `#`, comme les métadonnées retirées des autres formats).
    fn attr(
        &mut self,
        a: &HAttr,
        role: BlockRole,
        uri: bool,
        scrubbed: bool,
    ) -> Result<(), FormatError> {
        let Some(raw) = a.raw.clone() else {
            return Ok(());
        };
        let value = decoded(self.src.get(raw.clone()).unwrap_or(""), true)?;
        let mut part = self.lines.label(raw.start);
        if scrubbed {
            part.push_str("#auteur");
        }
        let ctx = BlockContext::new(part, role);
        let empty = scrubbed && matches!(self.op, Op::Transform { scrub: true, .. });
        match self.op {
            Op::Extract => {
                // Un lien n'est lu que s'il porte un schéma (`mailto:`, `https:`) :
                // les liens internes (`#haut`, `style.css`) ne sont pas du texte.
                if !value.trim().is_empty() && (!uri || has_scheme(&value)) {
                    self.blocks.push(TextBlock { text: value, ctx });
                }
            }
            Op::Transform { tr, .. } => {
                let new = if empty {
                    String::new()
                } else if uri {
                    tr.apply_uri(&value).into_owned()
                } else {
                    tr.apply(&value, &ctx).into_owned()
                };
                if new == value {
                    return Ok(());
                }
                self.count += 1;
                let q = a.quote.unwrap_or(b'"');
                let mut esc = String::with_capacity(new.len());
                for c in new.chars() {
                    match c {
                        '&' => esc.push_str("&amp;"),
                        '<' => esc.push_str("&lt;"),
                        '>' => esc.push_str("&gt;"),
                        '"' if q == b'"' => esc.push_str("&quot;"),
                        '\'' if q == b'\'' => esc.push_str("&#39;"),
                        _ => esc.push(c),
                    }
                }
                let with = if a.quote.is_some() {
                    esc
                } else {
                    format!("\"{esc}\"")
                };
                self.patches.push(Patch::new(raw, with));
            }
        }
        Ok(())
    }

    fn start_tag(&mut self, name: &str, attrs: &[HAttr]) -> Result<(), FormatError> {
        let meta_name = attrs
            .iter()
            .find(|a| a.name == "name" || a.name == "property")
            .and_then(|a| a.raw.clone())
            .and_then(|r| self.src.get(r))
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        for a in attrs {
            if URI_ATTRIBUTES.contains(&a.name.as_str()) {
                self.attr(a, BlockRole::Hyperlink, true, false)?;
            } else if let Some((_, _, role)) = TEXT_ATTRIBUTES
                .iter()
                .find(|(e, n, _)| (*e == "*" || *e == name) && *n == a.name)
            {
                let scrubbed = name == "meta"
                    && a.name == "content"
                    && SCRUBBED_META.contains(&meta_name.as_str());
                self.attr(a, *role, false, scrubbed)?;
            }
        }
        Ok(())
    }

    fn comment(&mut self, inner: Range<usize>) {
        let raw = self.src.get(inner.clone()).unwrap_or("");
        if raw.trim().is_empty() {
            return;
        }
        let ctx = BlockContext::new(self.lines.label(inner.start), BlockRole::Metadata);
        match self.op {
            Op::Extract => self.blocks.push(TextBlock {
                text: raw.trim().to_string(),
                ctx,
            }),
            Op::Transform { tr, .. } => {
                let reps = tr.replacements(raw, &ctx);
                if reps.is_empty() {
                    return;
                }
                self.count += reps.len();
                let new = anon_core::text::apply_replacements(raw, &reps).into_owned();
                self.patches.push(Patch::new(inner, new));
            }
        }
    }
}

/// Lecture ou réécriture d'une page : blocs, correctifs, nombre de remplacements.
fn process<'a>(src: &'a str, op: Op<'a>) -> Result<State<'a>, FormatError> {
    let toks = tokenize(src)?;
    let mut st = State::new(src, op);
    for t in toks {
        match t {
            Tok::Text(r) => {
                let ps = pieces(src.get(r.clone()).unwrap_or(""), r.start, false, true)?;
                st.push(ps);
            }
            Tok::Start { name, attrs } => {
                st.start_tag(&name, &attrs)?;
                if name == "br" {
                    if !st.para.text.is_empty() {
                        st.para.push_virtual("\n");
                    }
                } else if !is_inline(&name) {
                    st.flush(BlockRole::Body);
                }
            }
            Tok::End { name } => {
                if !is_inline(&name) && name != "br" {
                    st.flush(BlockRole::Body);
                }
            }
            Tok::Comment(r) => st.comment(r),
            Tok::RcData { name, range } => {
                st.flush(BlockRole::Body);
                let ps = pieces(
                    src.get(range.clone()).unwrap_or(""),
                    range.start,
                    false,
                    true,
                )?;
                st.push(ps);
                let role = if name == "title" {
                    BlockRole::Metadata
                } else {
                    BlockRole::Body
                };
                st.flush(role);
            }
            Tok::Raw | Tok::Other => {}
        }
    }
    st.flush(BlockRole::Body);
    Ok(st)
}

/// Refuse un fichier binaire déguisé (caractère nul).
fn check_text(src: &str) -> Result<(), FormatError> {
    if src.contains('\0') {
        return Err(corrupt("caractère nul : ce n'est pas une page HTML"));
    }
    Ok(())
}

/// Octets de la page dans son encodage ; un caractère que Windows-1252 ne sait
/// pas représenter est écrit en référence numérique.
fn encode_html(s: &str, enc: Encoding) -> Result<Vec<u8>, FormatError> {
    if enc != Encoding::Windows1252 {
        return encode(s, enc);
    }
    let mut safe = String::with_capacity(s.len());
    for c in s.chars() {
        let code = c as u32;
        let ok = code < 0x80 || (0xA0..=0xFF).contains(&code) || CP1252_HIGH.contains(&c);
        if ok {
            safe.push(c);
        } else {
            safe.push_str(&format!("&#{code};"));
        }
    }
    encode(&safe, enc)
}

/// Décode le codage en pourcent (`%40`), sans échouer.
fn percent_decoded(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0usize;
    while let Some(&c) = b.get(i) {
        if c == b'%'
            && let Some(h) = s.get(i + 1..i + 3)
            && let Ok(v) = u8::from_str_radix(h, 16)
        {
            out.push(v);
            i += 3;
            continue;
        }
        out.push(c);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

impl Handler for HtmlHandler {
    fn extensions(&self) -> &'static [&'static str] {
        &["html", "htm"]
    }

    fn extract(&self, input: &[u8]) -> Result<Extraction, FormatError> {
        let (s, _) = decode(input)?;
        check_text(&s)?;
        let st = process(&s, Op::Extract)?;
        Ok(Extraction {
            blocks: st.blocks,
            ..Default::default()
        })
    }

    fn deep_scan(&self, input: &[u8]) -> Result<Vec<TextBlock>, FormatError> {
        let (s, _) = decode(input)?;
        check_text(&s)?;
        let mut blocks: Vec<TextBlock> = process(&s, Op::Extract)?
            .blocks
            .into_iter()
            .map(|mut b| {
                b.ctx.role = BlockRole::Other;
                b
            })
            .collect();
        let other = |text: String, part: &str| TextBlock {
            text,
            ctx: BlockContext::new(part, BlockRole::Other),
        };
        // Toutes les valeurs d'attributs, décodées, et décodées du pourcent.
        let mut attrs = Vec::new();
        for t in tokenize(&s)? {
            if let Tok::Start { attrs: list, .. } = t {
                for a in list {
                    let Some(raw) = a.raw.and_then(|r| s.get(r)) else {
                        continue;
                    };
                    let v = decoded(raw, true)?;
                    if v.contains('%') {
                        attrs.push(percent_decoded(&v));
                    }
                    attrs.push(v);
                }
            }
        }
        blocks.push(other(attrs.join("\n"), "html (attributs)"));
        // Le document entier, entités décodées (scripts, styles, commentaires).
        blocks.push(other(decoded_lenient(&s), "html (source)"));
        Ok(blocks)
    }

    fn transform(
        &self,
        input: &[u8],
        tr: &dyn TextTransform,
        opts: &TransformOptions<'_>,
    ) -> Result<Output, FormatError> {
        let (s, enc) = decode(input)?;
        check_text(&s)?;
        let st = process(
            &s,
            Op::Transform {
                tr,
                scrub: opts.scrub_metadata,
            },
        )?;
        let count = st.count;
        if st.patches.is_empty() {
            return Ok(Output {
                bytes: input.to_vec(),
                replacements: count,
                warnings: Vec::new(),
            });
        }
        let out = apply_patches(&s, st.patches);
        Ok(Output {
            bytes: encode_html(&out, enc)?,
            replacements: count,
            warnings: Vec::new(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(raw: &str) -> String {
        decoded(raw, false).unwrap()
    }

    #[test]
    fn entities_are_decoded_like_a_browser() {
        assert_eq!(text("H&eacute;l&egrave;ne"), "Hélène");
        assert_eq!(text("H&#233;l&#xE8;ne"), "Hélène");
        assert_eq!(text("H&#233l&#xe8ne"), "Hélène");
        assert_eq!(text("caf&eacute &amp; th&eacute"), "café & thé");
        assert_eq!(text("jean&commat;example&period;com"), "jean@example.com");
        assert_eq!(text("&Lstrok;ukasz &OElig;uvre"), "Łukasz Œuvre");
        assert_eq!(
            text("&#146; &#0; &#xD800; &#x110000;"),
            "\u{2019} \u{FFFD} \u{FFFD} \u{FFFD}"
        );
        assert_eq!(text("a & b &# &x; &check; fin"), "a & b &# &x; &check; fin");
        // Dans un attribut, une entité héritée suivie d'une lettre reste telle quelle.
        assert_eq!(
            decoded("?a=1&copy=2&eacutex", true).unwrap(),
            "?a=1&copy=2&eacutex"
        );
        assert_eq!(decoded("&eacute;t&eacute", true).unwrap(), "été");
    }

    #[test]
    fn unknown_entity_inside_a_word_is_refused() {
        assert!(decoded("&Xstrok;ukasz", false).is_err());
        assert!(decoded("Dupon&unknown;", false).is_err());
        assert!(decoded("ok &unknown; ok", false).is_ok());
        // Dans un script (non décodé par le navigateur), jamais d'erreur.
        assert_eq!(decoded_lenient("a=b&c;d"), "a=b&c;d");
        let page = "<script>x=a&b;y=1</script><p>&eacute;t&eacute;</p>";
        assert!(HtmlHandler.deep_scan(page.as_bytes()).is_ok());
        assert!(HtmlHandler.extract(page.as_bytes()).is_ok());
    }

    #[test]
    fn tokenizer_skips_scripts_and_reads_attributes() {
        let src = "<p title='Jean' data-x=1 hidden>a<script>if (a<b) {}</script><!-- c --></p>";
        let toks = tokenize(src).unwrap();
        assert!(matches!(&toks[0], Tok::Start { name, attrs } if name == "p" && attrs.len() == 3));
        assert!(toks.iter().any(|t| matches!(t, Tok::Raw)));
        assert!(
            !toks
                .iter()
                .any(|t| matches!(t, Tok::Start { name, .. } if name == "b"))
        );
        assert!(
            toks.iter()
                .any(|t| matches!(t, Tok::Comment(r) if &src[r.clone()] == " c "))
        );
        assert!(tokenize("<p class=\"x").is_err());
        assert!(tokenize("<p>a<!-- b").is_err());
        assert!(tokenize("a < b et 3<4").is_ok());
    }

    #[test]
    fn paragraphs_follow_block_elements() {
        let src = "<html><head><title>Dossier Dupont</title></head><body>\n<p>Bonjour\n   <b>Jean</b> Dupont,<br>suite</p><div>Autre</div></body></html>";
        let st = process(src, Op::Extract).unwrap();
        let texts: Vec<(&str, BlockRole)> = st
            .blocks
            .iter()
            .map(|b| (b.text.as_str(), b.ctx.role))
            .collect();
        assert_eq!(
            texts,
            vec![
                ("Dossier Dupont", BlockRole::Metadata),
                ("Bonjour Jean Dupont,\nsuite", BlockRole::Body),
                ("Autre", BlockRole::Body),
            ]
        );
        assert_eq!(st.blocks[1].ctx.part, "ligne 2");
    }

    #[test]
    fn cp1252_output_uses_numeric_references() {
        let bytes = encode_html("Łukasz é", Encoding::Windows1252).unwrap();
        assert_eq!(bytes, b"&#321;ukasz \xE9");
    }
}
