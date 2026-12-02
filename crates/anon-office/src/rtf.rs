//! Documents RTF (`rtf`).
//!
//! Lecture en flux : groupes `{…}`, mots de commande, caractères échappés
//! `\'e9` (page de codes Windows-1252) et `\uNNNN?` (Unicode, caractères de
//! repli sautés selon `\ucN`). Le texte du corps, des en-têtes et pieds de
//! page, des notes et des commentaires est découpé en paragraphes (`\par`,
//! `\cell`…), sans les groupes `\*` facultatifs, qui ne sont pas lus à
//! l'extraction. Les propriétés (`\info`) sont lues comme métadonnées ; auteur,
//! opérateur, société et responsable sont vidés à l'anonymisation.
//!
//! Le remplacement se fait dans le flux : seuls les morceaux de texte touchés
//! sont réécrits (`\{`, `\\`, `{\uc1荤?}` pour un caractère hors ASCII), le
//! reste est recopié à l'identique. Les groupes facultatifs (signets, styles,
//! champs…) sont transformés aussi, sans être lus : une valeur validée n'y
//! reste pas. Images et objets embarqués (`\pict`, `\objdata`) ne sont ni lus
//! ni modifiés.
//!
//! Contrôle de fuite (`deep_scan`) : le texte de toutes les destinations, même
//! facultatives, décodé de la même façon. Un caractère `\'hh` d'une page de
//! codes autre que Windows-1252 (police d'Europe centrale, cyrillique…) serait
//! mal lu : le fichier est alors refusé plutôt que mal contrôlé.

use crate::para::Para;
use crate::rules::{NEUTRAL_AUTHOR, NEUTRAL_INITIALS};
use crate::textfile::{CP1252_HIGH, decode, encode};
use crate::xml::{Patch, apply_patches};
use anon_core::{
    BlockContext, BlockRole, Extraction, FormatError, Handler, Output, Replacement, TextBlock,
    TextTransform, TransformOptions, Warning, WarningCode,
};
use std::collections::{HashMap, HashSet};
use std::ops::Range;

/// Documents RTF.
#[derive(Debug, Clone, Copy, Default)]
pub struct RtfHandler;

/// Emplacement affiché des erreurs.
const PART: &str = "rtf";
/// Profondeur maximale de groupes imbriqués.
const MAX_GROUP_DEPTH: usize = 1024;
/// Longueur maximale d'un mot de commande (spécification RTF).
const MAX_CONTROL_WORD: usize = 32;
/// Nombre de chiffres au plus d'un paramètre numérique.
const MAX_PARAM_DIGITS: usize = 10;
/// Caractères de repli d'un `\uN` par défaut.
const DEFAULT_UC: usize = 1;
/// Page de codes Windows occidentale, la seule décodée.
const WESTERN_CODEPAGE: i32 = 1252;
/// Jeux de caractères de police lus comme la page de codes du document :
/// ANSI (0), par défaut (1), symbole (2).
const PLAIN_CHARSETS: &[i32] = &[0, 1, 2];

/// Destination d'un groupe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Dest {
    /// Texte du document, avec son rôle.
    Text(BlockRole),
    /// Propriété du document (`\info`) ; valeur neutre écrite à
    /// l'anonymisation pour les auteurs.
    Info(Option<&'static str>),
    /// Instruction de champ (`\fldinst`) : seuls ses littéraux entre
    /// guillemets passent par la transformation.
    Field,
    /// Destination facultative ou structurelle (signet, styles, `\*…`) : non
    /// lue à l'extraction, transformée et contrôlée.
    Hidden,
    /// Table des polices : lue pour les jeux de caractères.
    Fonts,
    /// Données binaires, image, couleurs : ignorées.
    Skip,
}

/// Destination d'un mot de commande en tête de groupe.
fn destination(name: &str) -> Option<Dest> {
    Some(match name {
        "fonttbl" => Dest::Fonts,
        "colortbl" | "pict" | "objdata" | "themedata" | "colorschememapping" | "datastore"
        | "blipuid" | "panose" | "rsidtbl" | "xmlnstbl" | "mmathPr" | "wgrffmtfilter"
        | "passwordhash" | "nonshppict" | "fchars" | "lchars" => Dest::Skip,
        "header" | "headerl" | "headerr" | "headerf" => Dest::Text(BlockRole::Header),
        "footer" | "footerl" | "footerr" | "footerf" => Dest::Text(BlockRole::Footer),
        "footnote" => Dest::Text(BlockRole::Note),
        "annotation" => Dest::Text(BlockRole::Comment),
        "shptxt" => Dest::Text(BlockRole::Body),
        "title" | "subject" | "keywords" | "comment" | "doccomm" | "category" | "hlinkbase"
        | "propname" | "staticval" => Dest::Info(None),
        "author" | "operator" | "manager" | "company" => Dest::Info(Some("")),
        "atnauthor" => Dest::Info(Some(NEUTRAL_AUTHOR)),
        "atnid" => Dest::Info(Some(NEUTRAL_INITIALS)),
        "fldinst" => Dest::Field,
        "stylesheet" | "listtable" | "listoverridetable" | "revtbl" | "generator" | "bkmkstart"
        | "bkmkend" | "upr" | "ud" | "sn" | "sv" | "nonesttables" | "info" => Dest::Hidden,
        _ => return None,
    })
}

/// Mots de commande qui terminent un paragraphe.
const PARAGRAPH_ENDS: &[&str] = &["par", "sect", "page", "cell", "row", "nestcell", "nestrow"];

/// Mots de commande qui valent un caractère.
fn symbol(name: &str) -> Option<&'static str> {
    Some(match name {
        "emdash" => "\u{2014}",
        "endash" => "\u{2013}",
        "bullet" => "\u{2022}",
        "lquote" => "\u{2018}",
        "rquote" => "\u{2019}",
        "ldblquote" => "\u{201C}",
        "rdblquote" => "\u{201D}",
        "emspace" => "\u{2003}",
        "enspace" => "\u{2002}",
        "qmspace" => "\u{2005}",
        _ => return None,
    })
}

#[derive(Clone, Copy)]
enum Op<'a> {
    Extract,
    /// Lecture exhaustive du contrôle de fuite.
    Scan,
    Transform {
        tr: &'a dyn TextTransform,
        scrub: bool,
    },
}

/// État d'un groupe.
#[derive(Debug, Clone)]
struct Group {
    dest: Dest,
    uc: usize,
    font: Option<i64>,
    /// Le groupe vient de s'ouvrir : son premier mot peut être une destination.
    fresh: bool,
    /// `\*` lu en tête du groupe.
    ignorable: bool,
    /// Paragraphe ouvert de la destination (indice dans `State::paras`).
    para: usize,
    /// Le groupe a ouvert ce paragraphe (destination propre).
    owns_para: bool,
}

struct OpenPara {
    para: Para,
    dest: Dest,
}

struct State<'a> {
    src: &'a str,
    op: Op<'a>,
    groups: Vec<Group>,
    paras: Vec<OpenPara>,
    /// Jeu de caractères de chaque police (`\fN\fcharsetM`).
    charsets: HashMap<i64, i64>,
    /// Police en cours de définition dans la table des polices.
    font_def: Option<i64>,
    default_font: Option<i64>,
    codepage: i32,
    /// Fins de mots de commande écrits sans délimiteur : un texte écrit juste
    /// après doit être précédé d'une espace (qui sert alors de délimiteur).
    bare_ends: HashSet<usize>,
    blocks: Vec<TextBlock>,
    patches: Vec<Patch>,
    count: usize,
    warnings: Vec<Warning>,
    /// Paragraphes du corps déjà terminés (emplacements).
    body_paras: usize,
}

fn corrupt(reason: &str) -> FormatError {
    FormatError::corrupt(PART, reason)
}

/// Texte d'un caractère hors ASCII ou spécial, écrit dans le flux RTF.
fn rtf_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '{' => out.push_str("\\{"),
            '}' => out.push_str("\\}"),
            '\t' => out.push_str("\\tab "),
            '\n' => out.push_str("\\line "),
            '\r' => {}
            c if c.is_ascii() && !c.is_ascii_control() => out.push(c),
            c => {
                let mut buf = [0u16; 2];
                out.push_str("{\\uc1");
                for unit in c.encode_utf16(&mut buf) {
                    // Paramètre signé sur 16 bits, comme l'écrit Word.
                    let signed = i32::from(*unit as i16);
                    out.push_str(&format!("\\u{signed}?"));
                }
                out.push('}');
            }
        }
    }
    out
}

/// Littéraux entre guillemets d'une instruction de champ.
fn field_literals(instr: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut start = None;
    for (i, c) in instr.char_indices() {
        if c == '"' {
            match start.take() {
                Some(s) => out.push(s..i),
                None => start = Some(i + 1),
            }
        }
    }
    out
}

impl<'a> State<'a> {
    fn new(src: &'a str, op: Op<'a>) -> Self {
        Self {
            src,
            op,
            groups: Vec::new(),
            paras: Vec::new(),
            charsets: HashMap::new(),
            font_def: None,
            default_font: None,
            codepage: WESTERN_CODEPAGE,
            bare_ends: HashSet::new(),
            blocks: Vec::new(),
            patches: Vec::new(),
            count: 0,
            warnings: Vec::new(),
            body_paras: 0,
        }
    }

    fn top(&self) -> Option<&Group> {
        self.groups.last()
    }

    fn dest(&self) -> Dest {
        self.top().map_or(Dest::Skip, |g| g.dest)
    }

    /// Le texte de la destination courante est lu (ou transformé).
    fn reads_text(&self) -> bool {
        !matches!(self.dest(), Dest::Skip | Dest::Fonts)
    }

    fn warn(&mut self, code: WarningCode, detail: &str) {
        let w = Warning::new(code, PART, detail);
        if !self.warnings.contains(&w) {
            self.warnings.push(w);
        }
    }

    fn para_mut(&mut self) -> Option<&mut Para> {
        let idx = self.top()?.para;
        self.paras.get_mut(idx).map(|p| &mut p.para)
    }

    fn push_text(&mut self, text: &str, src: Range<usize>) {
        if !self.reads_text() {
            return;
        }
        if let Some(p) = self.para_mut() {
            p.push_text(text, src, None);
        }
    }

    fn push_virtual(&mut self, text: &str) {
        if !self.reads_text() {
            return;
        }
        if let Some(p) = self.para_mut() {
            p.push_virtual(text);
        }
    }

    /// Le premier jeton d'un groupe a été lu : la destination est fixée.
    fn settle(&mut self) {
        if let Some(g) = self.groups.last_mut() {
            g.fresh = false;
        }
    }

    /// Ouvre une destination propre au groupe courant.
    fn enter(&mut self, dest: Dest) {
        let idx = self.paras.len();
        let opens = !matches!(dest, Dest::Skip | Dest::Fonts);
        if opens {
            self.paras.push(OpenPara {
                para: Para::new(),
                dest,
            });
        }
        if let Some(g) = self.groups.last_mut() {
            g.dest = dest;
            if opens {
                g.para = idx;
                g.owns_para = true;
            }
        }
    }

    fn open_group(&mut self) -> Result<(), FormatError> {
        if self.groups.len() >= MAX_GROUP_DEPTH {
            return Err(corrupt("imbrication excessive"));
        }
        let g = match self.top() {
            Some(parent) => Group {
                fresh: true,
                ignorable: false,
                owns_para: false,
                ..parent.clone()
            },
            None => {
                self.paras.push(OpenPara {
                    para: Para::new(),
                    dest: Dest::Text(BlockRole::Body),
                });
                Group {
                    dest: Dest::Text(BlockRole::Body),
                    uc: DEFAULT_UC,
                    font: None,
                    fresh: true,
                    ignorable: false,
                    para: 0,
                    owns_para: true,
                }
            }
        };
        self.groups.push(g);
        Ok(())
    }

    /// Ferme un groupe ; vrai si c'était le groupe du document.
    fn close_group(&mut self) -> Result<bool, FormatError> {
        let g = self
            .groups
            .pop()
            .ok_or_else(|| corrupt("accolade fermante en trop"))?;
        if g.owns_para {
            self.finish(g.para);
            self.paras.truncate(g.para);
        }
        Ok(self.groups.is_empty())
    }

    /// Termine le paragraphe `idx` et en ouvre un neuf à sa place.
    fn finish(&mut self, idx: usize) {
        let Some(open) = self.paras.get_mut(idx) else {
            return;
        };
        let para = std::mem::take(&mut open.para);
        let dest = open.dest;
        if para.text.trim().is_empty() {
            return;
        }
        let (label, role) = match dest {
            Dest::Text(BlockRole::Body) => {
                self.body_paras += 1;
                (format!("paragraphe {}", self.body_paras), BlockRole::Body)
            }
            Dest::Text(BlockRole::Header) => ("en-tête".to_owned(), BlockRole::Header),
            Dest::Text(BlockRole::Footer) => ("pied de page".to_owned(), BlockRole::Footer),
            Dest::Text(BlockRole::Note) => ("note".to_owned(), BlockRole::Note),
            Dest::Text(BlockRole::Comment) => ("commentaire".to_owned(), BlockRole::Comment),
            Dest::Text(role) => ("texte".to_owned(), role),
            // Auteurs vidés à l'anonymisation : emplacement marqué `#`, comme les
            // métadonnées retirées des autres formats.
            Dest::Info(Some(_)) => ("propriétés#auteur".to_owned(), BlockRole::Metadata),
            Dest::Info(None) => ("propriétés".to_owned(), BlockRole::Metadata),
            Dest::Field => ("champ".to_owned(), BlockRole::Hyperlink),
            Dest::Hidden | Dest::Fonts | Dest::Skip => ("rtf".to_owned(), BlockRole::Other),
        };
        let ctx = BlockContext::new(label, role);
        match self.op {
            Op::Extract => self.extract_block(&para, dest, ctx),
            Op::Scan => self.blocks.push(TextBlock {
                text: para.text.clone(),
                ctx: BlockContext::new(ctx.part, BlockRole::Other),
            }),
            Op::Transform { tr, scrub } => {
                let reps = match dest {
                    Dest::Info(Some(neutral)) if scrub => {
                        if para.text == neutral {
                            Vec::new()
                        } else {
                            vec![Replacement {
                                start: 0,
                                end: para.text.len(),
                                with: neutral.to_owned(),
                            }]
                        }
                    }
                    Dest::Field => field_replacements(&para.text, tr, &ctx),
                    _ => tr.replacements(&para.text, &ctx),
                };
                if reps.is_empty() {
                    return;
                }
                let edits = para.edits(&reps, &rtf_escape);
                if !matches!(dest, Dest::Info(Some(_)) if scrub) {
                    self.count += edits.applied;
                }
                for mut p in edits.patches {
                    // Après un mot de commande sans délimiteur, une espace en tête
                    // sert de délimiteur : le texte écrit n'est pas avalé par lui.
                    if !p.with.is_empty() && self.bare_ends.contains(&p.range.start) {
                        p.with.insert(0, ' ');
                    }
                    self.patches.push(p);
                }
            }
        }
    }

    fn extract_block(&mut self, para: &Para, dest: Dest, ctx: BlockContext) {
        match dest {
            Dest::Text(_) | Dest::Info(_) => self.blocks.push(TextBlock {
                text: para.text.trim().to_owned(),
                ctx,
            }),
            Dest::Field => {
                let hyperlink = para
                    .text
                    .trim_start()
                    .to_ascii_uppercase()
                    .starts_with("HYPERLINK");
                for (k, r) in field_literals(&para.text).into_iter().enumerate() {
                    let Some(lit) = para.text.get(r) else {
                        continue;
                    };
                    if lit.trim().is_empty() {
                        continue;
                    }
                    let role = if hyperlink && k == 0 {
                        BlockRole::Hyperlink
                    } else {
                        BlockRole::Other
                    };
                    self.blocks.push(TextBlock {
                        text: lit.to_owned(),
                        ctx: BlockContext::new(ctx.part.clone(), role),
                    });
                }
            }
            Dest::Hidden | Dest::Fonts | Dest::Skip => {}
        }
    }

    /// Mot de commande lu (`span` : délimiteur compris).
    fn control_word(&mut self, name: &str, param: Option<i64>, span: Range<usize>) {
        let fresh = self.top().is_some_and(|g| g.fresh);
        if fresh {
            let ignorable = self.top().is_some_and(|g| g.ignorable);
            self.settle();
            if let Some(dest) = destination(name) {
                match name {
                    "pict" => self.warn(WarningCode::ImageNotProcessed, "Image non analysée."),
                    "objdata" => self.warn(
                        WarningCode::EmbeddedBinary,
                        "Objet embarqué binaire non analysé.",
                    ),
                    _ => {}
                }
                self.enter(dest);
                return;
            }
            if ignorable {
                self.enter(Dest::Hidden);
                return;
            }
        }
        let dest = self.dest();
        match name {
            "uc" => {
                if let Some(g) = self.groups.last_mut() {
                    g.uc = usize::try_from(param.unwrap_or(1).max(0)).unwrap_or(DEFAULT_UC);
                }
            }
            "f" if dest == Dest::Fonts => self.font_def = param,
            "fcharset" if dest == Dest::Fonts => {
                if let (Some(f), Some(cs)) = (self.font_def, param) {
                    self.charsets.insert(f, cs);
                }
            }
            "f" => {
                if let Some(g) = self.groups.last_mut() {
                    g.font = param;
                }
            }
            "deff" => self.default_font = param,
            "ansicpg" => {
                self.codepage = param
                    .and_then(|p| i32::try_from(p).ok())
                    .unwrap_or(WESTERN_CODEPAGE);
            }
            "mac" => self.codepage = 10000,
            "pc" => self.codepage = 437,
            "pca" => self.codepage = 850,
            "line" => self.push_virtual("\n"),
            "tab" => self.push_virtual("\t"),
            _ if PARAGRAPH_ENDS.contains(&name) => {
                if let Some(idx) = self.top().map(|g| g.para) {
                    self.finish(idx);
                }
            }
            _ => {
                if let Some(s) = symbol(name) {
                    self.push_text(s, span);
                }
            }
        }
    }

    /// Caractère `\'hh` hors repli d'un `\uN`.
    fn hex_char(&mut self, byte: u8, span: Range<usize>) -> Result<(), FormatError> {
        self.settle();
        if !self.reads_text() {
            return Ok(());
        }
        let c = if byte < 0x80 {
            char::from(byte)
        } else {
            let font = self.top().and_then(|g| g.font).or(self.default_font);
            let charset = font
                .and_then(|f| self.charsets.get(&f))
                .copied()
                .unwrap_or(0);
            let symbol_font = charset == 2;
            let plain = PLAIN_CHARSETS.iter().any(|c| i64::from(*c) == charset);
            if !plain || (!symbol_font && self.codepage != WESTERN_CODEPAGE) {
                return Err(FormatError::Unsupported(
                    "page de codes RTF non prise en charge : enregistrez le document en RTF \
                     depuis un traitement de texte récent, ou en Word, puis recommencez"
                        .into(),
                ));
            }
            match byte {
                0x80..=0x9F => CP1252_HIGH
                    .get(usize::from(byte - 0x80))
                    .copied()
                    .unwrap_or('\u{FFFD}'),
                _ => char::from(byte),
            }
        };
        self.push_text(&c.to_string(), span);
        Ok(())
    }
}

/// Remplacements d'une instruction de champ : littéraux entre guillemets, le
/// premier par `apply_uri` pour un champ `HYPERLINK`.
fn field_replacements(instr: &str, tr: &dyn TextTransform, ctx: &BlockContext) -> Vec<Replacement> {
    let hyperlink = instr
        .trim_start()
        .to_ascii_uppercase()
        .starts_with("HYPERLINK");
    let lctx = BlockContext::new(ctx.part.clone(), BlockRole::Other);
    let mut out = Vec::new();
    for (k, r) in field_literals(instr).into_iter().enumerate() {
        let Some(lit) = instr.get(r.clone()) else {
            continue;
        };
        let new = if hyperlink && k == 0 {
            tr.apply_uri(lit).into_owned()
        } else {
            tr.apply(lit, &lctx).into_owned()
        };
        if new != lit {
            out.push(Replacement {
                start: r.start,
                end: r.end,
                with: new.replace('"', "'"),
            });
        }
    }
    out
}

/// Paramètre numérique en `at` (signe `-` compris) : valeur et position après.
fn param_at(b: &[u8], at: usize) -> (Option<i64>, usize) {
    let mut j = at;
    if b.get(j) == Some(&b'-') && b.get(j + 1).is_some_and(u8::is_ascii_digit) {
        j += 1;
    }
    let digits_start = j;
    while b.get(j).is_some_and(u8::is_ascii_digit) && j - digits_start < MAX_PARAM_DIGITS {
        j += 1;
    }
    if j == digits_start {
        return (None, at);
    }
    let v = std::str::from_utf8(b.get(at..j).unwrap_or_default())
        .ok()
        .and_then(|s| s.parse::<i64>().ok());
    (v, j)
}

/// Lit le mot de commande dont le nom commence en `at` : nom, paramètre, fin
/// (délimiteur compris) et présence d'un délimiteur espace.
fn word_at(src: &str, at: usize) -> (&str, Option<i64>, usize, bool) {
    let b = src.as_bytes();
    let mut j = at;
    while b.get(j).is_some_and(u8::is_ascii_alphabetic) && j - at < MAX_CONTROL_WORD {
        j += 1;
    }
    let name = src.get(at..j).unwrap_or("");
    let (param, mut end) = param_at(b, j);
    let spaced = b.get(end) == Some(&b' ');
    if spaced {
        end += 1;
    }
    (name, param, end, spaced)
}

/// Position après les `n` caractères de repli d'un `\uN` lus à partir de `at`
/// (caractère littéral ou `\'hh` ; un groupe ou un autre mot de commande
/// arrête le repli).
fn skip_fallback(src: &str, at: usize, n: usize) -> usize {
    let b = src.as_bytes();
    let mut j = at;
    let mut left = n;
    while left > 0 {
        match b.get(j) {
            Some(b'\r' | b'\n') => j += 1,
            Some(b'\\') if b.get(j + 1) == Some(&b'\'') => {
                j = (j + 4).min(b.len());
                left -= 1;
            }
            Some(b'\\' | b'{' | b'}') | None => break,
            Some(_) => {
                let len = src
                    .get(j..)
                    .and_then(|r| r.chars().next())
                    .map_or(1, char::len_utf8);
                j += len;
                left -= 1;
            }
        }
    }
    j
}

/// Unité UTF-16 d'un paramètre `\uN` (signé ou non).
fn utf16_unit(param: Option<i64>) -> u16 {
    let v = param.unwrap_or(0);
    if v < 0 {
        u16::try_from(v + 65_536).unwrap_or(0xFFFD)
    } else {
        u16::try_from(v).unwrap_or(0xFFFD)
    }
}

/// Lecture (ou réécriture) d'un document : blocs, correctifs, avertissements.
fn process<'a>(src: &'a str, op: Op<'a>) -> Result<(State<'a>, usize), FormatError> {
    let start = src.len() - src.trim_start().len();
    if !src.get(start..).is_some_and(|r| r.starts_with("{\\rtf")) {
        return Err(corrupt("en-tête RTF absent"));
    }
    let b = src.as_bytes();
    let mut st = State::new(src, op);
    let mut i = start;
    let mut end_of_doc = None;
    while let Some(&c) = b.get(i) {
        match c {
            b'{' => {
                st.open_group()?;
                i += 1;
            }
            b'}' => {
                i += 1;
                if st.close_group()? {
                    end_of_doc = Some(i);
                    break;
                }
            }
            b'\r' | b'\n' => i += 1,
            b'\\' => i = control(&mut st, i)?,
            _ => {
                let run_end = src
                    .get(i..)
                    .and_then(|r| r.find(['\\', '{', '}', '\r', '\n']))
                    .map_or(src.len(), |k| i + k);
                st.settle();
                if let Some(text) = src.get(i..run_end) {
                    st.push_text(text, i..run_end);
                }
                i = run_end.max(i + 1);
            }
        }
    }
    let Some(end) = end_of_doc else {
        return Err(corrupt("groupe non refermé (fichier tronqué)"));
    };
    Ok((st, end))
}

/// Jeton qui commence par `\` en `i` ; renvoie la position suivante.
fn control(st: &mut State<'_>, i: usize) -> Result<usize, FormatError> {
    let src = st.src;
    let b = src.as_bytes();
    let Some(&next) = b.get(i + 1) else {
        return Err(corrupt("échappement tronqué"));
    };
    if next.is_ascii_alphabetic() {
        let (name, param, end, spaced) = word_at(src, i + 1);
        if !spaced {
            st.bare_ends.insert(end);
        }
        match name {
            "bin" => {
                // Données binaires : `param` caractères sautés tels quels.
                st.settle();
                let n = usize::try_from(param.unwrap_or(0).max(0)).unwrap_or(usize::MAX);
                let rest = src.get(end..).unwrap_or("");
                let skip: usize = rest.chars().take(n).map(char::len_utf8).sum();
                if rest.chars().take(n).count() < n {
                    return Err(corrupt("données binaires tronquées"));
                }
                return Ok(end + skip);
            }
            "u" => {
                st.settle();
                let uc = st.top().map_or(DEFAULT_UC, |g| g.uc);
                let mut stop = skip_fallback(src, end, uc);
                let unit = utf16_unit(param);
                let c = if (0xD800..0xDC00).contains(&unit) {
                    // Paire de substitution : le `\uN` suivant porte la seconde moitié.
                    let low = if src.get(stop..).is_some_and(|r| r.starts_with("\\u"))
                        && b.get(stop + 2)
                            .is_some_and(|c| c.is_ascii_digit() || *c == b'-')
                    {
                        let (_, p2, e2, _) = word_at(src, stop + 1);
                        let u2 = utf16_unit(p2);
                        (0xDC00..0xE000).contains(&u2).then(|| {
                            stop = skip_fallback(src, e2, uc);
                            u2
                        })
                    } else {
                        None
                    };
                    low.and_then(|l| char::decode_utf16([unit, l]).next()?.ok())
                        .unwrap_or('\u{FFFD}')
                } else {
                    char::decode_utf16([unit])
                        .next()
                        .and_then(Result::ok)
                        .unwrap_or('\u{FFFD}')
                };
                st.push_text(&c.to_string(), i..stop);
                return Ok(stop);
            }
            _ => {
                st.control_word(name, param, i..end);
                return Ok(end);
            }
        }
    }
    match next {
        b'\'' => {
            let hex = src.get(i + 2..i + 4).unwrap_or("");
            let byte =
                u8::from_str_radix(hex, 16).map_err(|_| corrupt("caractère \\' illisible"))?;
            st.hex_char(byte, i..i + 4)?;
            Ok(i + 4)
        }
        b'\\' | b'{' | b'}' => {
            st.settle();
            st.push_text(&char::from(next).to_string(), i..i + 2);
            Ok(i + 2)
        }
        b'~' => {
            st.settle();
            st.push_text("\u{A0}", i..i + 2);
            Ok(i + 2)
        }
        b'_' => {
            st.settle();
            st.push_text("\u{2011}", i..i + 2);
            Ok(i + 2)
        }
        b'*' => {
            if let Some(g) = st.groups.last_mut()
                && g.fresh
            {
                g.ignorable = true;
            }
            Ok(i + 2)
        }
        b'\r' | b'\n' => {
            // `\` suivi d'un saut de ligne vaut `\par`.
            st.settle();
            st.control_word("par", None, i..i + 2);
            Ok(i + 2)
        }
        _ => {
            st.settle();
            let len = src
                .get(i + 1..)
                .and_then(|r| r.chars().next())
                .map_or(1, char::len_utf8);
            Ok(i + 1 + len)
        }
    }
}

/// Texte approché d'un morceau de RTF hors document : `\'hh` et `\uN`
/// décodés, autres mots de commande et accolades retirés.
fn loose_text(raw: &str) -> String {
    let b = raw.as_bytes();
    let mut out = String::with_capacity(raw.len());
    let mut i = 0usize;
    while let Some(&c) = b.get(i) {
        match c {
            b'{' | b'}' => i += 1,
            b'\\' if b.get(i + 1) == Some(&b'\'') => {
                let byte = raw
                    .get(i + 2..i + 4)
                    .and_then(|h| u8::from_str_radix(h, 16).ok());
                match byte {
                    Some(v @ 0x80..=0x9F) => out.push(
                        CP1252_HIGH
                            .get(usize::from(v - 0x80))
                            .copied()
                            .unwrap_or('\u{FFFD}'),
                    ),
                    Some(v) => out.push(char::from(v)),
                    None => {}
                }
                i += 4;
            }
            b'\\' if b.get(i + 1).is_some_and(u8::is_ascii_alphabetic) => {
                let (name, param, end, _) = word_at(raw, i + 1);
                if name == "u" {
                    let unit = utf16_unit(param);
                    out.push(
                        char::decode_utf16([unit])
                            .next()
                            .and_then(Result::ok)
                            .unwrap_or('\u{FFFD}'),
                    );
                    i = skip_fallback(raw, end, DEFAULT_UC);
                } else {
                    i = end;
                }
            }
            _ => {
                let len = raw
                    .get(i..)
                    .and_then(|r| r.chars().next())
                    .map_or(1, char::len_utf8);
                out.push_str(raw.get(i..i + len).unwrap_or(""));
                i += len;
            }
        }
    }
    out
}

impl Handler for RtfHandler {
    fn extensions(&self) -> &'static [&'static str] {
        &["rtf"]
    }

    fn extract(&self, input: &[u8]) -> Result<Extraction, FormatError> {
        let (s, _) = decode(input)?;
        let (st, _) = process(&s, Op::Extract)?;
        Ok(Extraction {
            blocks: st.blocks,
            media: Vec::new(),
            warnings: st.warnings,
        })
    }

    fn deep_scan(&self, input: &[u8]) -> Result<Vec<TextBlock>, FormatError> {
        let (s, _) = decode(input)?;
        let (st, end) = process(&s, Op::Scan)?;
        let mut blocks = st.blocks;
        // Ce qui suit la fin du document n'est pas affiché mais reste dans le
        // fichier : lu tel quel, et échappements décodés.
        if let Some(tail) = s.get(end..)
            && !tail.trim().is_empty()
        {
            for text in [tail.to_owned(), loose_text(tail)] {
                blocks.push(TextBlock {
                    text,
                    ctx: BlockContext::new("rtf (après la fin)", BlockRole::Other),
                });
            }
        }
        Ok(blocks)
    }

    fn transform(
        &self,
        input: &[u8],
        tr: &dyn TextTransform,
        opts: &TransformOptions<'_>,
    ) -> Result<Output, FormatError> {
        let (s, enc) = decode(input)?;
        let (st, _) = process(
            &s,
            Op::Transform {
                tr,
                scrub: opts.scrub_metadata,
            },
        )?;
        let warnings = st.warnings;
        let count = st.count;
        if st.patches.is_empty() {
            return Ok(Output {
                bytes: input.to_vec(),
                replacements: count,
                warnings,
            });
        }
        let out = apply_patches(&s, st.patches);
        Ok(Output {
            bytes: encode(&out, enc)?,
            replacements: count,
            warnings,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(src: &str) -> Vec<(String, BlockRole)> {
        RtfHandler
            .extract(src.as_bytes())
            .unwrap()
            .blocks
            .into_iter()
            .map(|b| (b.text, b.ctx.role))
            .collect()
    }

    #[test]
    fn escapes_are_decoded_and_ignorable_groups_skipped() {
        let src = r"{\rtf1\ansi\ansicpg1252\deff0{\fonttbl{\f0\fcharset0 Arial;}}{\*\generator Jean Dupont;}{\info{\title Dossier Dupont}{\author Marie Martin}}
\pard H\'e9l\'e8ne {\b Kalo\u239?} \u-10179?x fin\par
Jean\line Du
pont\~!\par{\header En-t\'eate}}";
        let got = texts(src);
        assert_eq!(
            got,
            vec![
                ("Dossier Dupont".to_owned(), BlockRole::Metadata),
                ("Marie Martin".to_owned(), BlockRole::Metadata),
                ("Hélène Kaloï \u{FFFD}x fin".to_owned(), BlockRole::Body),
                ("Jean\nDupont\u{A0}!".to_owned(), BlockRole::Body),
                ("En-tête".to_owned(), BlockRole::Header),
            ]
        );
    }

    #[test]
    fn surrogate_pairs_and_uc() {
        let src = r"{\rtf1{\uc2 a\u-10179\'3f\'3f\u-8704??b\par}}";
        assert_eq!(
            texts(src),
            vec![("a\u{1F600}b".to_owned(), BlockRole::Body)]
        );
    }

    #[test]
    fn escaped_text_is_valid_rtf() {
        assert_eq!(rtf_escape("a{b}\\c"), "a\\{b\\}\\\\c");
        assert_eq!(rtf_escape("é\t€"), "{\\uc1\\u233?}\\tab {\\uc1\\u8364?}");
        assert_eq!(rtf_escape("\u{1F600}"), "{\\uc1\\u-10179?\\u-8704?}");
    }

    #[test]
    fn foreign_codepage_is_refused() {
        let src = r"{\rtf1\ansi\ansicpg1250 \'b3ukasz\par}";
        assert!(matches!(
            RtfHandler.extract(src.as_bytes()),
            Err(FormatError::Unsupported(_))
        ));
        let src = r"{\rtf1\ansi{\fonttbl{\f1\fcharset238 Arial CE;}}\f1 \'b3ukasz\par}";
        assert!(RtfHandler.extract(src.as_bytes()).is_err());
        // Repli d'un `\uN` : jamais décodé, donc accepté.
        let src = r"{\rtf1\ansi\ansicpg1250 \u321\'a3ukasz\par}";
        assert_eq!(texts(src), vec![("Łukasz".to_owned(), BlockRole::Body)]);
    }

    #[test]
    fn truncated_or_not_rtf_is_an_error() {
        assert!(RtfHandler.extract(b"{\\rtf1 Bonjour").is_err());
        assert!(RtfHandler.extract(b"Bonjour").is_err());
        assert!(RtfHandler.extract(b"{\\rtf1 a}}").is_ok());
        assert!(RtfHandler.extract(b"{\\rtf1 \\bin99 ab}").is_err());
        assert!(RtfHandler.extract(b"{\\rtf1 \\'z").is_err());
    }
}
