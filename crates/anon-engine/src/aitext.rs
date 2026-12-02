//! Texte pour l'IA : la consigne, puis le texte masqué des documents, en une
//! seule partie ou, pour un long dossier, en plusieurs parties coupées sur des
//! limites de paragraphe. Nombre de mots indicatif (« environ 1 200 mots »).
//!
//! Le texte de chaque document vient de [`crate::Engine::export_text`], qui
//! passe le contrôle de fuite : le découpage ne fait que le répartir.

use crate::ai_instruction;
use std::fmt;

/// Nombre de mots au-delà duquel le texte pour l'IA est copié en plusieurs
/// parties ; c'est aussi la taille maximale d'une partie (consigne exclue).
pub const LONG_TEXT_WORDS: usize = 6_000;

/// En deçà, le nombre de mots est arrondi à la dizaine ; au-delà, à la centaine.
const ROUND_TO_HUNDREDS_FROM: usize = 1_000;

/// Nombre de mots : suites sans blanc qui contiennent une lettre ou un chiffre
/// (les barres et tirets des tableaux ne comptent pas).
pub fn word_count(text: &str) -> usize {
    text.split_whitespace()
        .filter(|w| w.chars().any(char::is_alphanumeric))
        .count()
}

/// Groupe les chiffres par milliers : « 12 300 ».
fn thousands(n: usize) -> String {
    let digits = n.to_string();
    let len = digits.len();
    let mut out = String::with_capacity(len + len / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (len - i).is_multiple_of(3) {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

/// « environ 1 200 mots » : arrondi à la dizaine (à la centaine au-delà de
/// mille mots), jamais moins de dix.
pub fn approx_words(n: usize) -> String {
    let step = if n >= ROUND_TO_HUNDREDS_FROM { 100 } else { 10 };
    let rounded = ((n + step / 2) / step * step).max(10);
    format!("environ {} mots", thousands(rounded))
}

/// Mention d'une partie : « Partie 1 sur 3. », suivie, sauf pour la dernière,
/// d'une consigne d'attente.
pub fn part_label(index: usize, total: usize) -> String {
    if index < total {
        format!("Partie {index} sur {total}. Attendez la dernière partie avant de répondre.")
    } else {
        format!("Partie {index} sur {total}.")
    }
}

/// Texte pour l'IA prêt à copier, en une ou plusieurs parties.
#[derive(Clone, PartialEq, Eq)]
pub struct AiText {
    /// Parties à copier l'une après l'autre ; chacune commence par la consigne.
    pub parts: Vec<String>,
    /// Mots du texte des documents (consigne exclue).
    pub words: usize,
    /// Documents inclus.
    pub documents: usize,
}

impl fmt::Debug for AiText {
    /// N'affiche que des nombres : aucun contenu dans les journaux.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AiText")
            .field("parts", &self.parts.len())
            .field("words", &self.words)
            .field("documents", &self.documents)
            .finish()
    }
}

impl AiText {
    /// Texte des documents (déjà masqué et contrôlé), numérotés sans leur nom :
    /// une seule partie jusqu'à [`LONG_TEXT_WORDS`] mots, plusieurs au-delà.
    pub fn new(documents: &[String]) -> Self {
        let body = documents
            .iter()
            .enumerate()
            .map(|(i, t)| format!("--- Document {} ---\n\n{}", i + 1, t.trim_end()))
            .collect::<Vec<_>>()
            .join("\n\n");
        let words = word_count(&body);
        let chunks = if words > LONG_TEXT_WORDS {
            split_paragraphs(&body, LONG_TEXT_WORDS)
        } else {
            vec![body]
        };
        let total = chunks.len();
        let instruction = ai_instruction().trim_end();
        let parts = chunks
            .into_iter()
            .enumerate()
            .map(|(i, chunk)| {
                let mut s = instruction.to_owned();
                if total > 1 {
                    s.push_str("\n\n");
                    s.push_str(&part_label(i + 1, total));
                }
                s.push_str("\n\n");
                s.push_str(chunk.trim_end());
                s.push('\n');
                s
            })
            .collect();
        Self {
            parts,
            words,
            documents: documents.len(),
        }
    }

    /// Vrai si le texte se copie en plusieurs parties.
    pub fn is_split(&self) -> bool {
        self.parts.len() > 1
    }
}

/// Ligne de séparation d'un tableau Markdown (`| --- | --- |`).
fn is_table_rule(line: &str) -> bool {
    let t = line.trim();
    t.starts_with('|') && t.contains('-') && t.chars().all(|c| matches!(c, '|' | '-' | ':' | ' '))
}

/// Coupe un texte en parties d'au plus `max` mots, sur des limites de
/// paragraphe (une ligne). Une ligne plus longue que `max` est coupée entre
/// deux mots. Une partie qui reprend au milieu d'un tableau Markdown commence
/// par sa ligne d'en-tête. Le texte de chaque partie, en-têtes répétés mis à
/// part, est un morceau du texte d'origine.
pub fn split_paragraphs(text: &str, max: usize) -> Vec<String> {
    let max = max.max(1);
    let lines: Vec<&str> = text.split('\n').collect();
    let mut parts: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut cur_words = 0usize;
    // En-tête du tableau en cours (ligne d'en-tête et ligne de séparation).
    let mut header: Option<String> = None;
    for (i, line) in lines.iter().enumerate() {
        let in_table = line.trim_start().starts_with('|');
        let starts_table = in_table && lines.get(i + 1).is_some_and(|next| is_table_rule(next));
        if starts_table {
            header = Some(format!("{line}\n{}", lines.get(i + 1).unwrap_or(&"")));
        } else if !in_table {
            header = None;
        }
        let w = word_count(line);
        if cur_words > 0 && cur_words + w > max {
            parts.push(std::mem::take(&mut cur));
            cur_words = 0;
            if in_table
                && !starts_table
                && !is_table_rule(line)
                && let Some(h) = &header
            {
                cur.push_str(h);
                cur.push('\n');
                cur_words += word_count(h);
            }
        }
        if w > max {
            // Ligne trop longue : coupée entre deux mots.
            let words: Vec<&str> = line.split(' ').collect();
            let mut piece = String::new();
            let mut piece_words = 0usize;
            for word in words {
                let ww = word_count(word);
                if piece_words + ww > max && piece_words > 0 {
                    cur.push_str(piece.trim_end());
                    parts.push(std::mem::take(&mut cur));
                    cur_words = 0;
                    piece.clear();
                    piece_words = 0;
                }
                piece.push_str(word);
                piece.push(' ');
                piece_words += ww;
            }
            cur.push_str(piece.trim_end());
            cur.push('\n');
            cur_words += piece_words;
            continue;
        }
        cur.push_str(line);
        cur.push('\n');
        cur_words += w;
    }
    if !cur.trim().is_empty() || parts.is_empty() {
        parts.push(cur);
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_are_counted_without_table_marks() {
        assert_eq!(
            word_count("| Nom | Ville |\n| --- | --- |\n| [PERSONNE_1] | Nouméa |"),
            4
        );
        assert_eq!(word_count("Bonjour, Jean-Paul : 3 pommes."), 4);
    }

    #[test]
    fn approximate_counts() {
        assert_eq!(approx_words(3), "environ 10 mots");
        assert_eq!(approx_words(44), "environ 40 mots");
        assert_eq!(approx_words(996), "environ 1 000 mots");
        assert_eq!(approx_words(1_234), "environ 1 200 mots");
        assert_eq!(approx_words(12_351), "environ 12 400 mots");
    }

    /// Un paragraphe de `n` mots.
    fn para(tag: &str, n: usize) -> String {
        (0..n)
            .map(|i| format!("{tag}{i}"))
            .collect::<Vec<_>>()
            .join(" ")
    }

    #[test]
    fn a_long_text_is_split_on_paragraphs() {
        let paragraphs: Vec<String> = (0..5).map(|k| para(&format!("p{k}m"), 2_500)).collect();
        let doc = paragraphs.join("\n");
        let ai = AiText::new(std::slice::from_ref(&doc));
        assert_eq!(ai.words, 12_500 + 2);
        assert!(ai.is_split());
        let n = ai.parts.len();
        assert_eq!(n, 3);
        for (i, part) in ai.parts.iter().enumerate() {
            assert!(
                part.starts_with(ai_instruction().trim_end()),
                "consigne en tête"
            );
            assert!(
                part.contains(&format!("Partie {} sur {n}.", i + 1)),
                "partie {i}"
            );
            // Consigne exclue, au plus LONG_TEXT_WORDS mots.
            let body = part.split_once(&format!("sur {n}.")).unwrap().1;
            let body = body.trim_start_matches(" Attendez la dernière partie avant de répondre.");
            assert!(
                word_count(body) <= LONG_TEXT_WORDS,
                "partie {i} : {}",
                word_count(body)
            );
            // Chaque paragraphe est entier dans une seule partie.
            for p in &paragraphs {
                let first = p.split(' ').next().unwrap();
                if part.contains(&format!("{first} ")) {
                    assert!(part.contains(p.as_str()), "paragraphe coupé");
                }
            }
        }
        assert!(ai.parts[2].contains("Partie 3 sur 3.") && !ai.parts[2].contains("Attendez"));
        assert!(ai.parts[0].contains("Attendez la dernière partie"));
    }

    #[test]
    fn a_short_text_is_a_single_part_without_mention() {
        let ai = AiText::new(&["Bonjour [PERSONNE_1].".to_owned(), "Second.".to_owned()]);
        assert_eq!(ai.parts.len(), 1);
        assert_eq!(ai.documents, 2);
        assert!(!ai.parts[0].contains("Partie "));
        assert!(ai.parts[0].ends_with(
            "--- Document 1 ---\n\nBonjour [PERSONNE_1].\n\n--- Document 2 ---\n\nSecond.\n"
        ));
        assert!(!format!("{ai:?}").contains("Bonjour"));
    }

    #[test]
    fn a_table_cut_in_two_repeats_its_header() {
        let mut table = String::from("| Nom | Ville |\n| --- | --- |\n");
        for i in 0..30 {
            table.push_str(&format!("| n{i} | v{i} |\n"));
        }
        let parts = split_paragraphs(&table, 20);
        assert!(parts.len() > 1);
        for p in &parts {
            assert!(p.starts_with("| Nom | Ville |\n| --- | --- |\n"), "{p}");
        }
    }

    #[test]
    fn an_overlong_line_is_cut_between_words() {
        let parts = split_paragraphs(&para("m", 25), 10);
        assert_eq!(parts.len(), 3);
        assert!(parts.iter().all(|p| word_count(p) <= 10));
        assert_eq!(parts.join(" ").split_whitespace().count(), 25);
    }
}
