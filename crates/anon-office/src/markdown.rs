//! Lecture ligne par ligne du sous-ensemble de Markdown qu'écrivent les IA :
//! titres `#` à `###`, paragraphes séparés par une ligne vide, gras,
//! italique, code, listes à puces et numérotées, tableaux simples
//! `| a | b |`, citations, blocs de code, lignes de séparation. Sert à
//! enregistrer la réponse restaurée en document mis en forme (`newdoc`).
//!
//! Tout ce qui n'est pas reconnu reste du texte : rien n'est perdu.

/// Mise en forme d'un morceau de texte.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Style {
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
}

/// Morceau de texte d'une même mise en forme.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Span {
    pub text: String,
    pub style: Style,
}

/// Ligne de texte mis en forme.
pub(crate) type Line = Vec<Span>;

/// Bloc du document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Block {
    /// Titre de niveau 1 à 3.
    Heading(u8, Line),
    /// Paragraphe : ses lignes, séparées par un saut de ligne.
    Paragraph(Vec<Line>),
    /// Élément de liste : niveau (0 = premier), numéro pour une liste
    /// numérotée (`None` : puce), identifiant de la liste numérotée.
    Item {
        level: u8,
        number: Option<u32>,
        list: usize,
        text: Line,
    },
    /// Tableau : en-tête puis lignes.
    Table {
        header: Vec<Line>,
        rows: Vec<Vec<Line>>,
    },
    /// Citation (`> …`).
    Quote(Vec<Line>),
    /// Bloc de code : lignes brutes.
    Code(Vec<String>),
    /// Ligne de séparation (`---`).
    Rule,
}

/// Niveau d'imbrication maximal d'une liste.
const MAX_LIST_LEVEL: u8 = 2;
/// Espaces d'indentation par niveau de liste.
const LIST_INDENT: usize = 2;

/// Marque de titre : niveau et texte.
fn heading(line: &str) -> Option<(u8, &str)> {
    let hashes = line.chars().take_while(|c| *c == '#').count();
    if !(1..=6).contains(&hashes) {
        return None;
    }
    let rest = line.get(hashes..)?;
    if !rest.is_empty() && !rest.starts_with(' ') {
        return None;
    }
    let level = u8::try_from(hashes.min(3)).ok()?;
    Some((level, rest.trim().trim_end_matches('#').trim_end()))
}

/// Élément de liste : indentation, numéro (`None` : puce), texte.
fn list_item(line: &str) -> Option<(usize, Option<u32>, &str)> {
    let indent = line.len() - line.trim_start_matches(' ').len();
    let t = line.get(indent..)?;
    for marker in ["- ", "* ", "+ "] {
        if let Some(rest) = t.strip_prefix(marker) {
            return Some((indent, None, rest));
        }
    }
    let digits = t.chars().take_while(char::is_ascii_digit).count();
    if digits == 0 || digits > 9 {
        return None;
    }
    let rest = t.get(digits..)?;
    let rest = rest
        .strip_prefix(". ")
        .or_else(|| rest.strip_prefix(") "))?;
    let n = t.get(..digits)?.parse().ok()?;
    Some((indent, Some(n), rest))
}

/// Ligne de séparation : trois `-`, `*` ou `_` au moins, seuls.
fn is_rule(line: &str) -> bool {
    let t: String = line.chars().filter(|c| !c.is_whitespace()).collect();
    t.len() >= 3
        && (t.chars().all(|c| c == '-')
            || t.chars().all(|c| c == '*')
            || t.chars().all(|c| c == '_'))
}

/// Ligne de tableau `| a | b |` : ses cellules.
fn table_cells(line: &str) -> Option<Vec<&str>> {
    let t = line.trim();
    let inner = t.strip_prefix('|')?;
    let inner = inner.strip_suffix('|').unwrap_or(inner);
    let mut cells = Vec::new();
    let mut start = 0usize;
    let b = inner.as_bytes();
    let mut i = 0usize;
    while let Some(&c) = b.get(i) {
        if c == b'\\' {
            i += 2;
            continue;
        }
        if c == b'|' {
            cells.push(inner.get(start..i)?.trim());
            start = i + 1;
        }
        i += 1;
    }
    cells.push(inner.get(start..)?.trim());
    Some(cells)
}

/// Ligne de séparation d'un tableau : `|---|:---:|`.
fn is_table_rule(cells: &[&str]) -> bool {
    !cells.is_empty()
        && cells.iter().all(|c| {
            let c = c.trim();
            !c.is_empty() && c.contains('-') && c.chars().all(|x| matches!(x, '-' | ':' | ' '))
        })
}

/// Découpe un texte Markdown en blocs.
pub(crate) fn parse(text: &str) -> Vec<Block> {
    let lines: Vec<&str> = text
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect();
    let mut out = Vec::new();
    let mut para: Vec<Line> = Vec::new();
    let mut quote: Vec<Line> = Vec::new();
    let mut lists = 0usize;
    let mut in_list = false;
    // Le dernier élément de liste lu était numéroté.
    let mut numbered = false;
    let mut i = 0usize;
    let flush = |out: &mut Vec<Block>, para: &mut Vec<Line>, quote: &mut Vec<Line>| {
        if !para.is_empty() {
            out.push(Block::Paragraph(std::mem::take(para)));
        }
        if !quote.is_empty() {
            out.push(Block::Quote(std::mem::take(quote)));
        }
    };
    while let Some(&raw) = lines.get(i) {
        // Tabulations de tête comptées comme quatre espaces (niveaux de liste).
        let lead = raw.len() - raw.trim_start_matches([' ', '\t']).len();
        let line = format!(
            "{}{}",
            raw.get(..lead).unwrap_or("").replace('\t', "    "),
            raw.get(lead..).unwrap_or("")
        );
        let trimmed = line.trim();
        if trimmed.is_empty() {
            flush(&mut out, &mut para, &mut quote);
            in_list = false;
            i += 1;
            continue;
        }
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            flush(&mut out, &mut para, &mut quote);
            in_list = false;
            let fence = trimmed.get(..3).unwrap_or("```");
            let mut code = Vec::new();
            i += 1;
            while let Some(&l) = lines.get(i) {
                i += 1;
                if l.trim().starts_with(fence) {
                    break;
                }
                code.push(l.to_string());
            }
            out.push(Block::Code(code));
            continue;
        }
        if let Some((level, title)) = heading(trimmed) {
            flush(&mut out, &mut para, &mut quote);
            in_list = false;
            out.push(Block::Heading(level, inline(title)));
            i += 1;
            continue;
        }
        if is_rule(trimmed) && para.is_empty() {
            flush(&mut out, &mut para, &mut quote);
            in_list = false;
            out.push(Block::Rule);
            i += 1;
            continue;
        }
        if let Some(cells) = table_cells(trimmed)
            && let Some(next) = lines.get(i + 1)
            && let Some(rule) = table_cells(next)
            && is_table_rule(&rule)
        {
            flush(&mut out, &mut para, &mut quote);
            in_list = false;
            let header: Vec<Line> = cells.into_iter().map(inline).collect();
            let mut rows = Vec::new();
            i += 2;
            while let Some(row) = lines.get(i).and_then(|l| table_cells(l)) {
                rows.push(row.into_iter().map(inline).collect());
                i += 1;
            }
            out.push(Block::Table { header, rows });
            continue;
        }
        if let Some((indent, number, rest)) = list_item(&line) {
            flush(&mut out, &mut para, &mut quote);
            if number.is_some() && (!in_list || !numbered) {
                lists += 1;
            }
            in_list = true;
            numbered = number.is_some();
            let level = u8::try_from(indent / LIST_INDENT)
                .unwrap_or(MAX_LIST_LEVEL)
                .min(MAX_LIST_LEVEL);
            out.push(Block::Item {
                level,
                number,
                list: lists,
                text: inline(rest.trim()),
            });
            i += 1;
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix('>') {
            if !para.is_empty() {
                out.push(Block::Paragraph(std::mem::take(&mut para)));
            }
            in_list = false;
            quote.push(inline(rest.trim()));
            i += 1;
            continue;
        }
        if !quote.is_empty() {
            out.push(Block::Quote(std::mem::take(&mut quote)));
        }
        in_list = false;
        para.push(inline(trimmed));
        i += 1;
    }
    flush(&mut out, &mut para, &mut quote);
    out
}

/// Vrai si `c` peut ouvrir ou fermer une mise en forme à `_` (jamais au
/// milieu d'un mot : `jean_dupont@example.com` reste tel quel).
fn word_char(c: Option<char>) -> bool {
    c.is_some_and(char::is_alphanumeric)
}

/// Mise en forme dans une ligne : `**gras**`, `*italique*`, `_italique_`,
/// `` `code` ``, `[texte](lien)` (texte, puis le lien entre parenthèses),
/// échappements `\*`. Un marqueur sans fermeture reste du texte.
pub(crate) fn inline(line: &str) -> Line {
    let chars: Vec<char> = line.chars().collect();
    let mut out: Line = Vec::new();
    let mut style = Style::default();
    let mut cur = String::new();
    let push = |out: &mut Line, cur: &mut String, style: Style| {
        if !cur.is_empty() {
            out.push(Span {
                text: std::mem::take(cur),
                style,
            });
        }
    };
    let rest_has = |from: usize, pat: &[char]| -> bool {
        (from..chars.len()).any(|k| chars.get(k..k + pat.len()) == Some(pat))
    };
    let mut i = 0usize;
    while let Some(&c) = chars.get(i) {
        let next = chars.get(i + 1).copied();
        let prev = i.checked_sub(1).and_then(|k| chars.get(k)).copied();
        match c {
            '\\' if next.is_some_and(|n| n.is_ascii_punctuation()) => {
                if let Some(n) = next {
                    cur.push(n);
                }
                i += 2;
            }
            '`' => {
                let close = (i + 1..chars.len()).find(|k| chars.get(*k) == Some(&'`'));
                match close {
                    Some(k) => {
                        push(&mut out, &mut cur, style);
                        let code: String = chars.get(i + 1..k).unwrap_or(&[]).iter().collect();
                        out.push(Span {
                            text: code,
                            style: Style {
                                code: true,
                                ..style
                            },
                        });
                        i = k + 1;
                    }
                    None => {
                        cur.push(c);
                        i += 1;
                    }
                }
            }
            '*' | '_' if next == Some(c) => {
                let pair = [c, c];
                if style.bold || rest_has(i + 2, &pair) {
                    push(&mut out, &mut cur, style);
                    style.bold = !style.bold;
                } else {
                    cur.push(c);
                    cur.push(c);
                }
                i += 2;
            }
            '*' | '_' => {
                let closing = style.italic && !(c == '_' && word_char(next));
                let opening = !style.italic
                    && !(c == '_' && word_char(prev))
                    && next.is_some_and(|n| !n.is_whitespace())
                    && rest_has(i + 1, &[c]);
                if closing || opening {
                    push(&mut out, &mut cur, style);
                    style.italic = !style.italic;
                } else {
                    cur.push(c);
                }
                i += 1;
            }
            '[' => {
                // Lien `[texte](cible)` ; une balise `[PERSONNE_1]` reste telle quelle.
                let close = (i + 1..chars.len()).find(|k| chars.get(*k) == Some(&']'));
                let link = close.and_then(|k| {
                    if chars.get(k + 1) != Some(&'(') {
                        return None;
                    }
                    let end = (k + 2..chars.len()).find(|j| chars.get(*j) == Some(&')'))?;
                    Some((k, end))
                });
                match link {
                    Some((k, end)) => {
                        let label: String = chars.get(i + 1..k).unwrap_or(&[]).iter().collect();
                        let target: String = chars.get(k + 2..end).unwrap_or(&[]).iter().collect();
                        cur.push_str(&label);
                        if !target.is_empty() && target != label {
                            cur.push_str(&format!(" ({target})"));
                        }
                        i = end + 1;
                    }
                    None => {
                        cur.push(c);
                        i += 1;
                    }
                }
            }
            _ => {
                cur.push(c);
                i += 1;
            }
        }
    }
    push(&mut out, &mut cur, style);
    out
}

/// Texte brut d'une ligne mise en forme.
#[cfg(test)]
pub(crate) fn plain(line: &Line) -> String {
    line.iter().map(|s| s.text.as_str()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn span(text: &str, bold: bool, italic: bool) -> Span {
        Span {
            text: text.into(),
            style: Style {
                bold,
                italic,
                code: false,
            },
        }
    }

    #[test]
    fn inline_styles() {
        assert_eq!(
            inline("Bonjour **Jean Dupont**, *merci* !"),
            vec![
                span("Bonjour ", false, false),
                span("Jean Dupont", true, false),
                span(", ", false, false),
                span("merci", false, true),
                span(" !", false, false),
            ]
        );
        assert_eq!(
            plain(&inline("jean_dupont@example.com et 2*3")),
            "jean_dupont@example.com et 2*3"
        );
        assert_eq!(plain(&inline("**non fermé")), "**non fermé");
        assert_eq!(plain(&inline("\\*littéral\\*")), "*littéral*");
        assert_eq!(
            plain(&inline("[PERSONNE_9] et [site](https://example.com)")),
            "[PERSONNE_9] et site (https://example.com)"
        );
        let code = inline("lancer `cargo test` ici");
        assert!(code.iter().any(|s| s.style.code && s.text == "cargo test"));
    }

    #[test]
    fn blocks() {
        let md = "# Titre\n\nUn paragraphe\nsur deux lignes.\n\n- puce **grasse**\n  - sous-puce\n1. un\n2. deux\n\n| Nom | Ville |\n|---|:---:|\n| Jean Dupont | Nouméa |\n\n> cité\n\n---\n```\ncode *brut*\n```\n#### Petit titre\n";
        let b = parse(md);
        assert!(matches!(&b[0], Block::Heading(1, l) if plain(l) == "Titre"));
        assert!(matches!(&b[1], Block::Paragraph(lines) if lines.len() == 2));
        assert!(matches!(
            &b[2],
            Block::Item {
                level: 0,
                number: None,
                ..
            }
        ));
        assert!(matches!(
            &b[3],
            Block::Item {
                level: 1,
                number: None,
                ..
            }
        ));
        assert!(matches!(
            &b[4],
            Block::Item {
                number: Some(1),
                list: 1,
                ..
            }
        ));
        assert!(matches!(
            &b[5],
            Block::Item {
                number: Some(2),
                list: 1,
                ..
            }
        ));
        match &b[6] {
            Block::Table { header, rows } => {
                assert_eq!(header.len(), 2);
                assert_eq!(plain(&rows[0][0]), "Jean Dupont");
            }
            other => panic!("{other:?}"),
        }
        assert!(matches!(&b[7], Block::Quote(_)));
        assert_eq!(b[8], Block::Rule);
        assert_eq!(b[9], Block::Code(vec!["code *brut*".to_string()]));
        assert!(matches!(&b[10], Block::Heading(3, _)));
        assert_eq!(b.len(), 11);
    }
}
