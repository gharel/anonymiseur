//! Restauration : remet les vraies valeurs à la place des balises.

use crate::{tags, uri};
use anon_core::text::apply_replacements;
use anon_core::{BlockContext, BlockRole, Replacement, Session, Tag, TextTransform, Treatment};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::sync::{Mutex, MutexGuard};

/// Bilan cumulé des restaurations depuis la création ou le dernier `reset`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RestoreReport {
    /// Nombre de balises remplacées par leur valeur (celles restaurées avec
    /// réserve comprises).
    pub restored: usize,
    /// Parmi elles, balises restaurées « avec réserve » : retrouvées sous une
    /// forme que l'IA a modifiée (forme nue `PERSONNE_1`, préfixe anglais
    /// `[PERSON_1]`, liste `[PERSONNE_1, PERSONNE_2]`). À vérifier.
    pub reserved: usize,
    /// Balises de type valide mais d'indice inconnu, laissées telles quelles
    /// (forme normalisée `[TYPE_N]`, sans doublon, dans l'ordre d'apparition).
    pub unknown: Vec<String>,
    /// Balises de la session (traitement `Tag`, activées) jamais rencontrées.
    pub unused: Vec<Tag>,
}

#[derive(Default)]
struct State {
    restored: usize,
    reserved: usize,
    unknown: Vec<String>,
    used: HashSet<Tag>,
}

/// Une balise (ou une liste de balises) remplacée, avec la nature de sa forme.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Restoration {
    /// Intervalle remplacé dans le texte d'entrée (octets).
    pub start: usize,
    pub end: usize,
    /// Texte mis à la place : la valeur, ou les valeurs d'une liste avec ses
    /// séparateurs.
    pub with: String,
    /// Forme modifiée par l'IA, restaurée avec réserve.
    pub reserved: bool,
}

/// Désanonymiseur. Reconnaît les balises sous forme tolérante (voir le module
/// `tags`). Indépendant de la session après construction.
pub struct Restorer {
    values: HashMap<Tag, String>,
    expected: Vec<Tag>,
    state: Mutex<State>,
}

impl fmt::Debug for Restorer {
    /// N'affiche aucune valeur.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Restorer")
            .field("values", &self.values.len())
            .finish_non_exhaustive()
    }
}

impl Restorer {
    pub fn new(session: &Session) -> Self {
        let mut values = HashMap::new();
        for e in &session.entities {
            values.entry(e.tag).or_insert_with(|| e.value.clone());
        }
        let expected = session
            .entities
            .iter()
            .filter(|e| e.enabled && e.treatment == Treatment::Tag)
            .map(|e| e.tag)
            .collect();
        Self {
            values,
            expected,
            state: Mutex::new(State::default()),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Bilan cumulé de tous les appels.
    pub fn report(&self) -> RestoreReport {
        let st = self.state();
        RestoreReport {
            restored: st.restored,
            reserved: st.reserved,
            unknown: st.unknown.clone(),
            unused: self
                .expected
                .iter()
                .copied()
                .filter(|t| !st.used.contains(t))
                .collect(),
        }
    }

    /// Remet le bilan à zéro.
    pub fn reset(&self) {
        *self.state() = State::default();
    }

    /// Balises remplacées dans `text`, avec la nature de leur forme. Chaque
    /// appel alimente le bilan. Un bloc de rôle `Hyperlink` est traité comme
    /// une cible d'URI.
    pub fn restorations(&self, text: &str, ctx: &BlockContext) -> Vec<Restoration> {
        let mode = if ctx.role == BlockRole::Hyperlink {
            Mode::Uri
        } else {
            Mode::Text
        };
        self.compute(text, mode)
    }

    fn value_of(&self, tag: Tag, uri_mode: bool) -> Option<String> {
        let v = self.values.get(&tag)?;
        Some(if uri_mode { uri::encode(v) } else { v.clone() })
    }

    fn compute(&self, text: &str, mode: Mode) -> Vec<Restoration> {
        let uri_mode = mode == Mode::Uri;
        let found = tags::find_restorable(text, uri_mode);
        if found.is_empty() {
            return Vec::new();
        }
        let mut out = Vec::with_capacity(found.len());
        let mut st = self.state();
        for f in found {
            // Texte mis à la place : chaque balise connue par sa valeur, une
            // balise inconnue d'une liste sous sa forme normalisée.
            let mut with = String::new();
            let mut at = f.items.first().map_or(f.range.start, |(r, _)| r.start);
            let mut known = 0usize;
            for (range, tag) in &f.items {
                if f.list {
                    with.push_str(text.get(at..range.start).unwrap_or_default());
                }
                at = range.end;
                match self.value_of(*tag, uri_mode) {
                    Some(v) => {
                        with.push_str(&v);
                        known += 1;
                        st.used.insert(*tag);
                    }
                    None => {
                        with.push_str(&tag.to_string());
                        // Une forme nue inconnue n'est pas une balise : rien à signaler.
                        let s = tag.to_string();
                        if !f.bare && !st.unknown.contains(&s) {
                            st.unknown.push(s);
                        }
                    }
                }
            }
            if known == 0 {
                continue;
            }
            st.restored = st.restored.saturating_add(known);
            // Dans un nom de feuille, la forme nue est celle qu'écrit
            // l'anonymisation : aucune réserve.
            let reserved = f.reserved && !(mode == Mode::Bare && f.bare);
            if reserved {
                st.reserved = st.reserved.saturating_add(known);
            }
            out.push(Restoration {
                start: f.range.start,
                end: f.range.end,
                with,
                reserved,
            });
        }
        out
    }
}

impl TextTransform for Restorer {
    /// Un bloc de rôle `Hyperlink` est traité comme une cible d'URI. Chaque appel
    /// alimente le bilan.
    fn replacements(&self, text: &str, ctx: &BlockContext) -> Vec<Replacement> {
        plain(self.restorations(text, ctx))
    }

    fn apply_uri<'a>(&self, uri: &'a str) -> Cow<'a, str> {
        let reps = plain(self.compute(uri, Mode::Uri));
        apply_replacements(uri, &reps)
    }

    /// Nom de feuille : la forme nue (`PERSONNE_1`) est restaurée sans réserve,
    /// seulement pour les balises de la clé.
    fn apply_bare<'a>(&self, text: &'a str) -> Cow<'a, str> {
        let reps = plain(self.compute(text, Mode::Bare));
        apply_replacements(text, &reps)
    }
}

/// Nature du texte restauré.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// Texte ordinaire : la forme nue est restaurée avec réserve.
    Text,
    /// Cible d'URI : valeurs codées en pourcent.
    Uri,
    /// Nom de feuille : la forme nue est la forme attendue.
    Bare,
}

fn plain(restorations: Vec<Restoration>) -> Vec<Replacement> {
    restorations
        .into_iter()
        .map(|r| Replacement {
            start: r.start,
            end: r.end,
            with: r.with,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::replace::Replacer;
    use crate::session_ext::SessionExt;
    use anon_core::{EntityKind::*, Source};

    fn ctx() -> BlockContext {
        BlockContext::new("test", BlockRole::Body)
    }

    fn session() -> Session {
        let mut s = Session::new();
        s.intern(Personne, "Jean Dupont", Source::Manual);
        s.intern(Nom, "Dupont", Source::Manual);
        s.intern(Prenom, "Élodie", Source::Manual);
        s.intern(Societe, "Acme Conseil", Source::Manual);
        s.intern(Societe, "Globex", Source::Manual);
        s.intern(DateNaiss, "1er mars 1980", Source::Manual);
        s.intern(DateNaiss, "2 mai 1990", Source::Manual);
        s.intern(DateNaiss, "3 juin 2001", Source::Manual);
        s.intern(Email, "jean@example.com", Source::Manual);
        s.intern(Url, "https://example.com/profil", Source::Manual);
        s
    }

    fn restore(text: &str) -> String {
        Restorer::new(&session()).apply(text, &ctx()).into_owned()
    }

    #[test]
    fn tolerant_forms() {
        for form in [
            "[PERSONNE_1]",
            "[personne_1]",
            "[Personne 1]",
            "[PERSONNE-1]",
            "[PERSONNE\\_1]",
            "\\[PERSONNE_1\\]",
            "【PERSONNE_1】",
            "［PERSONNE_1］",
        ] {
            assert_eq!(
                restore(&format!("M. {form} écrit.")),
                "M. Jean Dupont écrit.",
                "{form}"
            );
        }
        assert_eq!(restore("[PRÉNOM_2]"), "Élodie");
        assert_eq!(restore("[SOCIÉTÉ_2]"), "Globex");
        assert_eq!(restore("[DATE NAISS 3]"), "3 juin 2001");
        assert_eq!(restore("[date\\_naiss\\_2]"), "2 mai 1990");
        assert_eq!(
            restore("**[SOCIETE_1]** et _[NOM_1]_"),
            "**Acme Conseil** et _Dupont_"
        );
    }

    #[test]
    fn uri_forms_in_text_and_uri() {
        assert_eq!(
            restore("Écrire à EMAIL_1@anon.invalid."),
            "Écrire à jean@example.com."
        );
        assert_eq!(
            restore("Voir https://anon.invalid/URL_1."),
            "Voir https://example.com/profil."
        );
        // Forme nue hors d'une URI : restaurée seulement si la balise est dans
        // la clé et hors d'un mot plus long (avec réserve, voir plus bas).
        assert_eq!(restore("PERSONNE_1"), "Jean Dupont");
        assert_eq!(restore("PERSONNE_9"), "PERSONNE_9");
        assert_eq!(
            restore("XPERSONNE_1 PERSONNE_1x"),
            "XPERSONNE_1 PERSONNE_1x"
        );
        let r = Restorer::new(&session());
        assert_eq!(
            r.apply_uri("mailto:EMAIL_1@anon.invalid"),
            "mailto:jean@example.com"
        );
        assert_eq!(
            r.apply_uri("https://example.com/?q=PERSONNE_1"),
            "https://example.com/?q=Jean%20Dupont"
        );
        assert_eq!(
            r.apply_uri("https://anon.invalid/URL_1"),
            "https://example.com/profil"
        );
    }

    #[test]
    fn unknown_index_is_left_and_reported() {
        let r = Restorer::new(&session());
        let text = "[PERSONNE_9] et [personne 9] et [NOTE_1] et [PERSONNE_1]";
        assert_eq!(
            r.apply(text, &ctx()),
            "[PERSONNE_9] et [personne 9] et [NOTE_1] et Jean Dupont"
        );
        let rep = r.report();
        assert_eq!(rep.restored, 1);
        assert_eq!(rep.unknown, vec!["[PERSONNE_9]".to_string()]);
    }

    #[test]
    fn report_is_cumulative_and_resettable() {
        let s = session();
        let r = Restorer::new(&s);
        r.apply("[NOM_1]", &ctx());
        r.apply("[NOM_1] [SOCIETE_2]", &ctx());
        let rep = r.report();
        assert_eq!(rep.restored, 3);
        assert!(rep.unknown.is_empty());
        assert!(!rep.unused.contains(&Tag::new(Nom, 1)));
        assert!(rep.unused.contains(&Tag::new(Personne, 1)));
        assert_eq!(rep.unused.len(), s.entities.len() - 2);
        r.reset();
        assert_eq!(r.report().restored, 0);
        assert_eq!(r.report().unused.len(), s.entities.len());
    }

    #[test]
    fn generalized_values_are_not_restored() {
        let mut s = Session::new();
        let tag = s.intern(Age, "42 ans", Source::Manual).unwrap();
        s.set_treatment(tag, Treatment::Generalize("40-49 ans".into()));
        let anonymized = Replacer::new(&s).apply("Il a 42 ans.", &ctx()).into_owned();
        assert_eq!(anonymized, "Il a 40-49 ans.");
        let r = Restorer::new(&s);
        assert_eq!(r.apply(&anonymized, &ctx()), "Il a 40-49 ans.");
        assert!(r.report().unused.is_empty());
    }

    #[test]
    fn variant_is_restored_in_canonical_form() {
        // Comportement assumé : une occurrence écrite sous une autre forme
        // revient sous la forme canonique de l'entité.
        let s = session();
        let anonymized = Replacer::new(&s).apply("M. DUPONT", &ctx()).into_owned();
        assert_eq!(anonymized, "M. [NOM_1]");
        assert_eq!(restore(&anonymized), "M. Dupont");
    }

    #[test]
    fn forms_rewritten_by_an_ai_are_restored_with_reserve() {
        let r = Restorer::new(&session());
        let text = "| PERSONNE_1 | SOCIETE_2 |\n[PERSON_1] works at [COMPANY_2]. \
                    [PERSONNE_1, SOCIETE_1] ; [PERSONNE_1 et SOCIETE_2] ; [Personne 1]";
        assert_eq!(
            r.apply(text, &ctx()),
            "| Jean Dupont | Globex |\nJean Dupont works at Globex. \
             Jean Dupont, Acme Conseil ; Jean Dupont et Globex ; Jean Dupont"
        );
        let rep = r.report();
        assert_eq!(rep.restored, 9);
        // Toutes sauf `[Personne 1]`, forme déjà tolérée avant (casse, espace).
        assert_eq!(rep.reserved, 8);
        assert!(rep.unknown.is_empty());
    }

    /// Nom de feuille : forme nue restaurée sans réserve, seulement pour une
    /// balise de la clé ; aller-retour avec `Replacer::apply_bare`.
    #[test]
    fn sheet_names_restore_bare_tags_of_the_key() {
        let s = session();
        let r = Restorer::new(&s);
        assert_eq!(r.apply_bare("Suivi NOM_1"), "Suivi Dupont");
        assert_eq!(r.apply_bare("PERSONNE_1 (2)"), "Jean Dupont (2)");
        assert_eq!(r.apply_bare("PERSONNE_9"), "PERSONNE_9");
        assert_eq!(r.apply_bare("Feuil1"), "Feuil1");
        let rep = r.report();
        assert_eq!(rep.restored, 2);
        assert_eq!(rep.reserved, 0);
        assert!(rep.unknown.is_empty());
        let anon = Replacer::new(&s)
            .apply_bare("Suivi Acme Conseil")
            .into_owned();
        assert_eq!(anon, "Suivi SOCIETE_1");
        assert_eq!(r.apply_bare(&anon), "Suivi Acme Conseil");
    }

    #[test]
    fn each_restoration_says_whether_it_is_reserved() {
        let r = Restorer::new(&session());
        let text = "[PERSONNE_1] et PERSONNE_1 puis [PERSON_1] et [NOM_1, PRENOM_2]";
        let all = r.restorations(text, &ctx());
        let got: Vec<(&str, &str, bool)> = all
            .iter()
            .map(|x| (&text[x.start..x.end], x.with.as_str(), x.reserved))
            .collect();
        assert_eq!(
            got,
            vec![
                ("[PERSONNE_1]", "Jean Dupont", false),
                ("PERSONNE_1", "Jean Dupont", true),
                ("[PERSON_1]", "Jean Dupont", true),
                ("[NOM_1, PRENOM_2]", "Dupont, Élodie", true),
            ]
        );
    }

    #[test]
    fn unknown_tags_in_a_list_are_kept_and_reported() {
        let r = Restorer::new(&session());
        assert_eq!(
            r.apply("[PERSONNE_1, PERSONNE_9] et [PERSON_8, PERSONNE_7]", &ctx()),
            "Jean Dupont, [PERSONNE_9] et [PERSON_8, PERSONNE_7]"
        );
        let rep = r.report();
        assert_eq!(rep.restored, 1);
        assert_eq!(rep.reserved, 1);
        assert_eq!(
            rep.unknown,
            vec!["[PERSONNE_9]", "[PERSONNE_8]", "[PERSONNE_7]"]
        );
        // Une forme nue inconnue n'est pas une balise : ni restaurée ni signalée.
        let r = Restorer::new(&session());
        assert_eq!(
            r.apply("COVID_19 et PERSONNE_9", &ctx()),
            "COVID_19 et PERSONNE_9"
        );
        assert!(r.report().unknown.is_empty());
    }

    #[test]
    fn bare_form_needs_separators_and_a_french_prefix() {
        for text in [
            "XPERSONNE_1",
            "PERSONNE_1x",
            "PERSONNE_12",
            "personne_1",
            "a_PERSONNE_1",
            "PERSONNE_1_b",
            "éPERSONNE_1",
            "PERSON_1",
            "ID_1",
        ] {
            assert_eq!(restore(text), text, "{text}");
        }
        assert_eq!(restore("(PERSONNE_1)"), "(Jean Dupont)");
        assert_eq!(restore("PERSONNE\\_1,"), "Jean Dupont,");
        assert_eq!(restore("«SOCIETE_2»"), "«Globex»");
    }

    #[test]
    fn no_tag_borrows() {
        let r = Restorer::new(&session());
        assert!(matches!(r.apply("rien ici", &ctx()), Cow::Borrowed(_)));
    }

    #[test]
    fn hyperlink_block_uses_uri_forms() {
        let r = Restorer::new(&session());
        let link = BlockContext::new("lien", BlockRole::Hyperlink);
        assert_eq!(
            r.apply("mailto:EMAIL_1@anon.invalid", &link),
            "mailto:jean@example.com"
        );
    }
}
