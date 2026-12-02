//! Noms de feuilles de tableur : renommage par `TextTransform::apply_bare` et
//! mise à jour des références qui les citent (formules Excel, références
//! OpenDocument).
//!
//! Excel interdit `[ ] : * ? / \` dans un nom de feuille, une apostrophe au
//! début ou à la fin, et plus de 31 caractères ; deux feuilles ne peuvent pas
//! porter le même nom, sans égard à la casse. Les balises y sont donc écrites
//! sans crochets (`PERSONNE_1`), et un doublon reçoit un suffixe (`PERSONNE_1 (2)`).

use anon_core::text::apply_replacements;
use anon_core::{Replacement, TextTransform};
use std::collections::{HashMap, HashSet};
use std::ops::Range;

/// Longueur maximale d'un nom de feuille (Excel).
pub(crate) const MAX_SHEET_NAME_CHARS: usize = 31;
/// Caractères interdits dans un nom de feuille (Excel, LibreOffice).
const FORBIDDEN: &[char] = &['[', ']', ':', '*', '?', '/', '\\'];
/// Nom donné à une feuille dont le nom renommé serait vide.
const EMPTY_NAME: &str = "Feuille";
/// Plus grand suffixe essayé pour distinguer deux feuilles de même nom.
const MAX_DUPLICATE_SUFFIX: usize = 9999;

/// Coupe à `max` caractères.
fn truncate(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

/// Nom de feuille valide : caractères interdits changés en tirets, apostrophes
/// et espaces retirées aux extrémités, 31 caractères au plus.
pub(crate) fn clean_sheet_name(s: &str) -> String {
    let replaced: String = s
        .chars()
        .map(|c| {
            if FORBIDDEN.contains(&c) || c.is_control() {
                '-'
            } else {
                c
            }
        })
        .collect();
    let trimmed = replaced.trim_matches(|c: char| c == '\'' || c.is_whitespace());
    let cut = truncate(trimmed, MAX_SHEET_NAME_CHARS);
    let cut = cut.trim_end_matches(|c: char| c == '\'' || c.is_whitespace());
    if cut.is_empty() {
        EMPTY_NAME.to_string()
    } else {
        cut.to_string()
    }
}

/// Nouveaux noms des feuilles (ancien → nouveau, seulement ceux qui changent).
/// Un nom renommé qui en rejoint un autre, sans égard à la casse, reçoit un
/// suffixe ` (2)`, ` (3)`… dans la limite de 31 caractères.
pub(crate) fn rename_sheets(names: &[String], tr: &dyn TextTransform) -> HashMap<String, String> {
    let mut changed: Vec<(&String, String)> = Vec::new();
    let mut used: HashSet<String> = HashSet::new();
    for name in names {
        let new = tr.apply_bare(name);
        if new == name.as_str() {
            used.insert(name.to_lowercase());
        } else {
            changed.push((name, clean_sheet_name(&new)));
        }
    }
    let mut out = HashMap::new();
    for (old, new) in changed {
        if out.contains_key(old) {
            continue;
        }
        let mut candidate = new.clone();
        let mut n = 2usize;
        while used.contains(&candidate.to_lowercase()) && n <= MAX_DUPLICATE_SUFFIX {
            let suffix = format!(" ({n})");
            let room = MAX_SHEET_NAME_CHARS.saturating_sub(suffix.chars().count());
            let base = truncate(&new, room);
            candidate = format!("{}{suffix}", base.trim_end());
            n += 1;
        }
        used.insert(candidate.to_lowercase());
        out.insert(old.clone(), candidate);
    }
    out
}

/// Référence à une ou plusieurs feuilles dans une formule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SheetRef {
    /// Intervalle à réécrire : guillemets compris si le nom était entre
    /// apostrophes.
    pub raw: Range<usize>,
    /// Noms cités (deux pour une référence 3D `Feuil1:Feuil3`).
    pub names: Vec<String>,
}

/// Caractère d'un nom de feuille écrit sans apostrophes.
fn unquoted_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '.'
}

/// Lit un nom entre apostrophes commençant en `open` : contenu (`''` ramené à
/// `'`) et position de l'apostrophe fermante.
fn quoted_at(f: &str, open: usize) -> Option<(String, usize)> {
    let b = f.as_bytes();
    let mut j = open + 1;
    let mut name = Vec::new();
    loop {
        match b.get(j) {
            None => return None,
            Some(b'\'') if b.get(j + 1) == Some(&b'\'') => {
                name.push(b'\'');
                j += 2;
            }
            Some(b'\'') => break,
            Some(&x) => {
                name.push(x);
                j += 1;
            }
        }
    }
    String::from_utf8(name).ok().map(|n| (n, j))
}

/// Début du nom sans apostrophes qui finit en `end` (exclu).
fn unquoted_start(f: &str, end: usize) -> usize {
    let head = f.get(..end).unwrap_or("");
    let mut start = end;
    for (i, c) in head.char_indices().rev() {
        if unquoted_char(c) {
            start = i;
        } else {
            break;
        }
    }
    start
}

/// Position après le groupe `[…]` qui commence en `open` (références
/// structurées, classeur externe) ; `'` y échappe le caractère suivant.
fn skip_brackets(b: &[u8], open: usize) -> usize {
    let mut depth = 0usize;
    let mut j = open;
    while let Some(&c) = b.get(j) {
        match c {
            b'[' => depth += 1,
            b']' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return j + 1;
                }
            }
            b'\'' => j += 1,
            _ => {}
        }
        j += 1;
    }
    b.len()
}

/// Références de feuilles d'une formule Excel : `'Suivi Dupont'!A1`,
/// `Suivi!A1`, `'Feuil1:Feuil3'!A1`. Les chaînes `"…"` et les groupes `[…]`
/// sont sautés, et une référence à un autre classeur (`[1]Feuil1!A1`) est
/// ignorée.
pub(crate) fn excel_sheet_refs(f: &str) -> Vec<SheetRef> {
    let b = f.as_bytes();
    let mut out = Vec::new();
    let mut i = 0usize;
    while let Some(&c) = b.get(i) {
        match c {
            b'[' => i = skip_brackets(b, i),
            b'"' => {
                let mut j = i + 1;
                loop {
                    match b.get(j) {
                        None => break,
                        Some(b'"') if b.get(j + 1) == Some(&b'"') => j += 2,
                        Some(b'"') => break,
                        Some(_) => j += 1,
                    }
                }
                i = j + 1;
            }
            b'\'' => {
                let Some((name, close)) = quoted_at(f, i) else {
                    break;
                };
                if b.get(close + 1) == Some(&b'!') && !name.contains('[') {
                    out.push(SheetRef {
                        raw: i..close + 1,
                        names: name.split(':').map(str::to_string).collect(),
                    });
                }
                i = close + 1;
            }
            b'!' => {
                let start2 = unquoted_start(f, i);
                if start2 < i && b.get(start2.wrapping_sub(1)) != Some(&b']') {
                    let mut start = start2;
                    let mut names = Vec::new();
                    if start2 > 0 && b.get(start2 - 1) == Some(&b':') {
                        let start1 = unquoted_start(f, start2 - 1);
                        if start1 < start2 - 1 {
                            names.push(f.get(start1..start2 - 1).unwrap_or("").to_string());
                            start = start1;
                        }
                    }
                    names.push(f.get(start2..i).unwrap_or("").to_string());
                    out.push(SheetRef {
                        raw: start..i,
                        names,
                    });
                }
                i += 1;
            }
            _ => i += 1,
        }
    }
    out
}

/// Références de feuilles OpenDocument : `$'Suivi Dupont'.A1`, `'Suivi'.A1`,
/// `$Suivi.A1`, `Suivi.A1` (formules entre crochets et adresses de plages).
/// Les chaînes `"…"` sont sautées. Un nom sans apostrophes n'est retenu que
/// s'il figure dans `known` (sinon `Suivi.A1` pourrait être autre chose).
pub(crate) fn odf_sheet_refs(f: &str, known: &HashMap<String, String>) -> Vec<SheetRef> {
    let b = f.as_bytes();
    let mut out = Vec::new();
    let mut i = 0usize;
    while let Some(&c) = b.get(i) {
        match c {
            b'"' => {
                let mut j = i + 1;
                loop {
                    match b.get(j) {
                        None => break,
                        Some(b'"') if b.get(j + 1) == Some(&b'"') => j += 2,
                        Some(b'"') => break,
                        Some(_) => j += 1,
                    }
                }
                i = j + 1;
            }
            b'\'' => {
                let Some((name, close)) = quoted_at(f, i) else {
                    break;
                };
                if b.get(close + 1) == Some(&b'.') {
                    out.push(SheetRef {
                        raw: i..close + 1,
                        names: vec![name],
                    });
                }
                i = close + 1;
            }
            _ => {
                let Some(ch) = f.get(i..).and_then(|s| s.chars().next()) else {
                    break;
                };
                let boundary = i == 0
                    || matches!(
                        b.get(i - 1),
                        Some(b'$' | b'[' | b':' | b' ' | b';' | b'(' | b',')
                    );
                if boundary && unquoted_char(ch) && ch != '.' {
                    // Nom sans apostrophes : jusqu'au point suivi d'une colonne.
                    let rest = f.get(i..).unwrap_or("");
                    let end = rest
                        .char_indices()
                        .find(|(_, c)| !unquoted_char(*c))
                        .map_or(rest.len(), |(k, _)| k);
                    let word = rest.get(..end).unwrap_or("");
                    let hit = known
                        .keys()
                        .filter(|k| {
                            word.starts_with(k.as_str())
                                && word.get(k.len()..).is_some_and(|r| r.starts_with('.'))
                        })
                        .max_by_key(|k| k.len());
                    if let Some(k) = hit {
                        out.push(SheetRef {
                            raw: i..i + k.len(),
                            names: vec![k.clone()],
                        });
                        i += k.len();
                        continue;
                    }
                }
                i += ch.len_utf8();
            }
        }
    }
    out
}

/// Nom écrit entre apostrophes (`'` doublée).
fn quote(name: &str) -> String {
    format!("'{}'", name.replace('\'', "''"))
}

/// Remplacements qui réécrivent les références de `refs` dont un nom est
/// renommé dans `map` : nouveaux noms toujours entre apostrophes.
pub(crate) fn ref_replacements(
    refs: &[SheetRef],
    map: &HashMap<String, String>,
) -> Vec<Replacement> {
    if map.is_empty() {
        return Vec::new();
    }
    refs.iter()
        .filter(|r| r.names.iter().any(|n| map.contains_key(n)))
        .map(|r| {
            let joined = r
                .names
                .iter()
                .map(|n| map.get(n).map_or(n.as_str(), String::as_str))
                .collect::<Vec<_>>()
                .join(":");
            Replacement {
                start: r.raw.start,
                end: r.raw.end,
                with: quote(&joined),
            }
        })
        .collect()
}

/// Texte dont les références `refs` renommées sont réécrites ; `None` si rien
/// ne change.
fn rename_refs(text: &str, refs: &[SheetRef], map: &HashMap<String, String>) -> Option<String> {
    let reps = ref_replacements(refs, map);
    if reps.is_empty() {
        return None;
    }
    Some(apply_replacements(text, &reps).into_owned())
}

/// Formule Excel dont les références de feuilles renommées sont réécrites.
pub(crate) fn rename_in_excel_formula(f: &str, map: &HashMap<String, String>) -> Option<String> {
    if map.is_empty() || !f.contains('!') {
        return None;
    }
    rename_refs(f, &excel_sheet_refs(f), map)
}

/// Formule ou adresse OpenDocument dont les références de feuilles renommées
/// sont réécrites.
pub(crate) fn rename_in_odf_ref(f: &str, map: &HashMap<String, String>) -> Option<String> {
    if map.is_empty() || !f.contains('.') {
        return None;
    }
    rename_refs(f, &odf_sheet_refs(f, map), map)
}

/// Titre d'une partie Excel (`docProps/app.xml`) : nom de feuille, ou nom
/// défini préfixé de sa feuille (`'Suivi Dupont'!Print_Area`).
pub(crate) fn rename_title(t: &str, map: &HashMap<String, String>) -> Option<String> {
    if let Some(new) = map.get(t) {
        return Some(new.clone());
    }
    rename_in_excel_formula(t, map)
}

#[cfg(test)]
mod tests {
    use super::*;
    use anon_core::BlockContext;
    use std::borrow::Cow;

    /// Remplace « Dupont » par `NOM_1` et « Jean Dupont » par `PERSONNE_1`.
    struct Bare;
    impl TextTransform for Bare {
        fn replacements(&self, _: &str, _: &BlockContext) -> Vec<Replacement> {
            Vec::new()
        }
        fn apply_bare<'a>(&self, t: &'a str) -> Cow<'a, str> {
            if t.contains("Jean Dupont") {
                Cow::Owned(t.replace("Jean Dupont", "PERSONNE_1"))
            } else if t.contains("Dupont") {
                Cow::Owned(t.replace("Dupont", "NOM_1"))
            } else {
                Cow::Borrowed(t)
            }
        }
    }

    fn names(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn names_are_cleaned_and_cut() {
        assert_eq!(clean_sheet_name("Suivi [NOM_1]"), "Suivi -NOM_1-");
        assert_eq!(clean_sheet_name("'40/49 ans'"), "40-49 ans");
        assert_eq!(clean_sheet_name("  "), "Feuille");
        let long = clean_sheet_name(&"x".repeat(40));
        assert_eq!(long.chars().count(), MAX_SHEET_NAME_CHARS);
    }

    #[test]
    fn duplicates_get_a_suffix() {
        let map = rename_sheets(
            &names(&[
                "Jean Dupont",
                "JEAN DUPONT",
                "PERSONNE_1 (2)",
                "Feuil1",
                "Suivi Dupont",
            ]),
            &Bare,
        );
        assert_eq!(map.get("Jean Dupont").unwrap(), "PERSONNE_1");
        // « JEAN DUPONT » n'est pas remplacé par ce faux transformateur.
        assert!(!map.contains_key("JEAN DUPONT"));
        assert!(!map.contains_key("Feuil1"));
        assert_eq!(map.get("Suivi Dupont").unwrap(), "Suivi NOM_1");
        let map = rename_sheets(&names(&["Jean Dupont", "PERSONNE_1"]), &Bare);
        assert_eq!(map.get("Jean Dupont").unwrap(), "PERSONNE_1 (2)");
        let long = format!("{} Jean Dupont", "x".repeat(30));
        let map = rename_sheets(&names(&[&long, "PERSONNE_1"]), &Bare);
        let n = map.get(&long).unwrap();
        assert!(n.chars().count() <= MAX_SHEET_NAME_CHARS, "{n}");
    }

    #[test]
    fn excel_references() {
        let f = r#"SUM('Suivi Dupont'!A1:A3)+Suivi!B2&"Suivi Dupont!A1"+'Feuil1:Suivi Dupont'!C1+[1]Suivi!A1+'It''s'!A1"#;
        let refs = excel_sheet_refs(f);
        let got: Vec<Vec<String>> = refs.iter().map(|r| r.names.clone()).collect();
        assert_eq!(
            got,
            vec![
                names(&["Suivi Dupont"]),
                names(&["Suivi"]),
                names(&["Feuil1", "Suivi Dupont"]),
                names(&["It's"]),
            ]
        );
        let map: HashMap<String, String> = [
            ("Suivi Dupont".to_string(), "Suivi NOM_1".to_string()),
            ("Suivi".to_string(), "Suivi 2".to_string()),
        ]
        .into();
        assert_eq!(
            rename_in_excel_formula(f, &map).unwrap(),
            r#"SUM('Suivi NOM_1'!A1:A3)+'Suivi 2'!B2&"Suivi Dupont!A1"+'Feuil1:Suivi NOM_1'!C1+[1]Suivi!A1+'It''s'!A1"#
        );
        assert!(rename_in_excel_formula("A1+B2", &map).is_none());
        assert_eq!(rename_title("Suivi Dupont", &map).unwrap(), "Suivi NOM_1");
        assert_eq!(
            rename_title("'Suivi Dupont'!Print_Area", &map).unwrap(),
            "'Suivi NOM_1'!Print_Area"
        );
    }

    #[test]
    fn odf_references() {
        let map: HashMap<String, String> = [
            ("Suivi Dupont".to_string(), "Suivi NOM_1".to_string()),
            ("Dupont".to_string(), "NOM_1".to_string()),
        ]
        .into();
        assert_eq!(
            rename_in_odf_ref(
                "of:=SUM([$'Suivi Dupont'.A1:.A3])&\"'Suivi Dupont'.A1\"",
                &map
            )
            .unwrap(),
            "of:=SUM([$'Suivi NOM_1'.A1:.A3])&\"'Suivi Dupont'.A1\""
        );
        assert_eq!(
            rename_in_odf_ref("$Dupont.$A$1:.$B$2 Dupontel.A1", &map).unwrap(),
            "$'NOM_1'.$A$1:.$B$2 Dupontel.A1"
        );
        assert_eq!(
            rename_in_odf_ref("'Suivi Dupont'.A1:'Suivi Dupont'.B4", &map).unwrap(),
            "'Suivi NOM_1'.A1:'Suivi NOM_1'.B4"
        );
        assert!(rename_in_odf_ref("of:=[.A1]+1.5", &map).is_none());
    }
}
