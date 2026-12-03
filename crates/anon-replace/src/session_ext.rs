//! Enregistrement des valeurs validées dans la session : attribution des
//! balises, liaison PERSONNE/NOM/PRENOM, variantes, liste « jamais ».
//!
//! Les enregistrements en lot (comptage des occurrences, aperçu des balises,
//! enregistrement de la sélection) passent par un [`Interner`] : il emprunte la
//! session le temps du lot et tient à jour des index (clé de comparaison →
//! valeur, balise → valeur, dernier numéro de chaque type, mots des noms de
//! personnes). Chaque opération coûte alors un temps à peu près constant, au
//! lieu d'un parcours de toute la session : enregistrer n valeurs coûte n
//! opérations, et non n². [`SessionLookup`] fait de même pour des recherches
//! seules, sur une session empruntée en lecture.
//!
//! Les index ne vivent que le temps de l'emprunt : la session ne peut pas
//! changer sans eux, et rien n'est ajouté au format de la clé (`.anonmap`).
//! Une opération isolée sur une [`Session`] (trait [`SessionExt`]) construit un
//! `Interner` pour l'occasion, ou parcourt la session : même résultat, coût
//! linéaire.

use crate::normalize::{fold_keep_case, is_separator, key};
use anon_core::{Entity, EntityKind, Session, Source, Tag, Treatment};
use std::collections::{HashMap, HashSet};
use std::fmt;

/// Une valeur dont la clé fait au plus ce nombre de caractères est, par défaut,
/// sensible à la casse (sigles, initiales, mots courts).
pub const CASE_SENSITIVE_MAX_CHARS: usize = 3;

/// Types dont la valeur correspond quels que soient les espaces, points ou
/// tirets entre ses caractères (`06 12 34 56 78` = `06.12.34.56.78`).
pub fn has_variable_separators(kind: EntityKind) -> bool {
    matches!(
        kind,
        EntityKind::Tel
            | EntityKind::Iban
            | EntityKind::Nir
            | EntityKind::Siret
            | EntityKind::Ridet
            | EntityKind::Cb
    )
}

/// Clé de comparaison selon le type : sans séparateurs pour les types à
/// séparateurs variables, [`key`] sinon.
pub fn match_key(kind: EntityKind, value: &str) -> String {
    match_key_of(kind, key(value))
}

/// [`match_key`] à partir de la clé [`key`] déjà calculée de la valeur.
fn match_key_of(kind: EntityKind, k: String) -> String {
    if has_variable_separators(kind) {
        // Même résultat que `compact_key` : la clé, sans ses séparateurs.
        k.chars().filter(|c| !is_separator(*c)).collect()
    } else {
        k
    }
}

/// Opérations d'enregistrement sur une [`Session`], ou sur un [`Interner`]
/// pour un lot d'opérations.
pub trait SessionExt {
    /// Balise de la valeur, créée au besoin. `None` si la valeur est vide ou
    /// dans la liste « jamais ». Sensibilité à la casse par défaut (voir
    /// [`CASE_SENSITIVE_MAX_CHARS`]).
    fn intern(&mut self, kind: EntityKind, value: &str, source: Source) -> Option<Tag>;

    /// Comme [`intern`](Self::intern), en imposant la sensibilité à la casse
    /// (y compris sur une entité existante).
    fn intern_with_case(
        &mut self,
        kind: EntityKind,
        value: &str,
        source: Source,
        case_sensitive: bool,
    ) -> Option<Tag>;

    /// Ajoute une forme de surface à l'entité. Faux si l'entité n'existe pas,
    /// si la forme est vide, dans la liste « jamais » ou déjà connue.
    fn add_variant(&mut self, tag: Tag, variant: &str) -> bool;

    /// Ajoute une valeur à la liste « ne jamais anonymiser ». Faux si vide ou déjà présente.
    fn add_never(&mut self, value: &str) -> bool;

    fn set_enabled(&mut self, tag: Tag, enabled: bool) -> bool;
    fn set_case_sensitive(&mut self, tag: Tag, case_sensitive: bool) -> bool;
    fn set_treatment(&mut self, tag: Tag, treatment: Treatment) -> bool;

    /// Balise d'une valeur déjà enregistrée (valeur canonique ou variante).
    fn tag_for(&self, kind: EntityKind, value: &str) -> Option<Tag>;

    /// Vrai si la clé de la valeur est dans la liste « jamais ».
    fn is_never(&self, value: &str) -> bool;
}

fn tokens(k: &str) -> Vec<&str> {
    k.split(' ').filter(|t| !t.is_empty()).collect()
}

/// Vrai si les mots de `part` forment une suite contiguë des mots de `whole`.
fn contains_words(whole: &str, part: &str) -> bool {
    let w = tokens(whole);
    let p = tokens(part);
    !p.is_empty() && w.windows(p.len()).any(|win| win == p.as_slice())
}

fn keep_case(value: &str) -> String {
    fold_keep_case(value).text.trim_matches(' ').to_string()
}

/// Sensibilité à la casse par défaut d'une valeur de clé `k`.
fn default_case_sensitive(k: &str) -> bool {
    k.chars().count() <= CASE_SENSITIVE_MAX_CHARS
}

/// Une forme de casse différente d'une entité sensible à la casse ne serait
/// jamais remplacée : on l'ajoute comme variante. Vrai si elle a été ajoutée.
fn add_case_form(entity: &mut Entity, surface: &str) -> bool {
    let form = keep_case(surface);
    let known = std::iter::once(&entity.value)
        .chain(entity.variants.iter())
        .any(|v| keep_case(v) == form);
    if !known {
        entity.variants.push(surface.to_string());
    }
    !known
}

/// Ajoute la forme `v` (sans espaces aux extrémités) aux variantes de
/// l'entité. Faux si elle est déjà la valeur ou une variante.
fn push_variant(entity: &mut Entity, v: &str) -> bool {
    if entity.value == v || entity.variants.iter().any(|x| x == v) {
        return false;
    }
    entity.variants.push(v.to_string());
    true
}

/// Index de recherche d'une session : chaque clé de comparaison (valeur ou
/// variante) et chaque balise mènent à la **première** entité qui les porte,
/// dans l'ordre de la session, comme un parcours de `Session::entities`.
#[derive(Default)]
struct KeyIndex {
    /// Type, puis clé de comparaison ([`match_key`]) → position de l'entité.
    by_key: HashMap<EntityKind, HashMap<String, usize>>,
    /// Balise → position de l'entité.
    by_tag: HashMap<Tag, usize>,
    /// Clés ([`key`]) de la liste « jamais ».
    never: HashSet<String>,
}

impl KeyIndex {
    fn new(session: &Session) -> Self {
        let mut index = Self::default();
        for (pos, e) in session.entities.iter().enumerate() {
            index.by_tag.entry(e.tag).or_insert(pos);
            for v in std::iter::once(&e.value).chain(e.variants.iter()) {
                index.add_form(e.tag.kind, match_key(e.tag.kind, v), pos);
            }
        }
        index.never = session.never.iter().map(|n| key(n)).collect();
        index
    }

    /// Clé de comparaison `mk` d'une forme de l'entité en `pos`. Une clé déjà
    /// connue garde la position la plus petite : celle que trouverait un parcours.
    fn add_form(&mut self, kind: EntityKind, mk: String, pos: usize) {
        if mk.is_empty() {
            return;
        }
        self.by_key
            .entry(kind)
            .or_default()
            .entry(mk)
            .and_modify(|p| *p = (*p).min(pos))
            .or_insert(pos);
    }

    fn find(&self, kind: EntityKind, mk: &str) -> Option<usize> {
        self.by_key.get(&kind)?.get(mk).copied()
    }

    fn tag_position(&self, tag: Tag) -> Option<usize> {
        self.by_tag.get(&tag).copied()
    }

    /// Vrai si la clé `k` (non vide) est dans la liste « jamais ».
    fn is_never_key(&self, k: &str) -> bool {
        !k.is_empty() && self.never.contains(k)
    }
}

/// Numérotation et liaison des parties de personne.
#[derive(Default)]
struct LinkIndex {
    /// Plus grand numéro par compteur ([`LinkIndex::counter`]).
    max_index: HashMap<EntityKind, u32>,
    /// Clé ([`key`]) de la valeur de chaque PERSONNE, NOM et PRENOM, par position.
    person_keys: HashMap<usize, String>,
    /// PERSONNE : positions (croissantes) par mot de leur clé.
    persons_by_word: HashMap<String, Vec<usize>>,
    /// NOM et PRENOM : positions (croissantes) par premier mot de leur clé.
    parts_by_first_word: HashMap<String, Vec<usize>>,
}

impl LinkIndex {
    fn new(session: &Session) -> Self {
        let mut index = Self::default();
        for (pos, e) in session.entities.iter().enumerate() {
            index.add(pos, e.tag, || key(&e.value));
        }
        index
    }

    /// Compteur d'un type : PERSONNE, NOM et PRENOM partagent le même.
    fn counter(kind: EntityKind) -> EntityKind {
        if kind.is_person_part() {
            EntityKind::Personne
        } else {
            kind
        }
    }

    /// Entité de balise `tag` en `pos` ; `value_key` donne la clé de sa valeur.
    fn add(&mut self, pos: usize, tag: Tag, value_key: impl FnOnce() -> String) {
        let max = self.max_index.entry(Self::counter(tag.kind)).or_insert(0);
        *max = (*max).max(tag.index);
        match tag.kind {
            EntityKind::Personne => {
                let k = value_key();
                let mut seen = HashSet::new();
                for w in tokens(&k) {
                    if seen.insert(w) {
                        self.persons_by_word
                            .entry(w.to_string())
                            .or_default()
                            .push(pos);
                    }
                }
                self.person_keys.insert(pos, k);
            }
            EntityKind::Nom | EntityKind::Prenom => {
                let k = value_key();
                if let Some(first) = tokens(&k).first() {
                    self.parts_by_first_word
                        .entry((*first).to_string())
                        .or_default()
                        .push(pos);
                }
                self.person_keys.insert(pos, k);
            }
            _ => {}
        }
    }

    /// Numéro d'une nouvelle balise de ce type : le plus grand du compteur, plus un.
    fn next_index(&self, kind: EntityKind) -> u32 {
        self.max_index
            .get(&Self::counter(kind))
            .copied()
            .unwrap_or(0)
            .saturating_add(1)
    }
}

/// Recherches sur une session empruntée en lecture, sans la parcourir à chaque
/// fois : [`SessionLookup::tag_for`] puis [`SessionLookup::entity`] donnent
/// exactement ce que donneraient `SessionExt::tag_for` puis `Session::entity`.
pub struct SessionLookup<'a> {
    session: &'a Session,
    index: KeyIndex,
}

impl fmt::Debug for SessionLookup<'_> {
    /// N'affiche aucune valeur.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SessionLookup")
            .field("entities", &self.session.entities.len())
            .finish_non_exhaustive()
    }
}

impl<'a> SessionLookup<'a> {
    pub fn new(session: &'a Session) -> Self {
        Self {
            session,
            index: KeyIndex::new(session),
        }
    }

    /// Balise d'une valeur déjà enregistrée (valeur canonique ou variante).
    pub fn tag_for(&self, kind: EntityKind, value: &str) -> Option<Tag> {
        let mk = match_key(kind, value);
        let pos = self.index.find(kind, &mk)?;
        self.session.entities.get(pos).map(|e| e.tag)
    }

    /// Première entité de cette balise, comme `Session::entity`.
    pub fn entity(&self, tag: Tag) -> Option<&'a Entity> {
        let pos = self.index.tag_position(tag)?;
        self.session.entities.get(pos)
    }

    /// Vrai si la clé de la valeur est dans la liste « jamais ».
    pub fn is_never(&self, value: &str) -> bool {
        self.index.is_never_key(&key(value))
    }
}

/// Session empruntée pour un lot d'enregistrements (trait [`SessionExt`]) :
/// mêmes balises, mêmes numéros, même ordre et mêmes liaisons qu'une suite
/// d'appels sur la session elle-même, en temps à peu près constant par appel.
pub struct Interner<'a> {
    session: &'a mut Session,
    keys: KeyIndex,
    links: LinkIndex,
}

impl fmt::Debug for Interner<'_> {
    /// N'affiche aucune valeur.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Interner")
            .field("entities", &self.session.entities.len())
            .finish_non_exhaustive()
    }
}

impl<'a> Interner<'a> {
    /// Index construits en un parcours de la session.
    pub fn new(session: &'a mut Session) -> Self {
        let keys = KeyIndex::new(session);
        let links = LinkIndex::new(session);
        Self {
            session,
            keys,
            links,
        }
    }

    /// La session, telle que le lot l'a laissée jusqu'ici.
    pub fn session(&self) -> &Session {
        self.session
    }

    /// Première entité de cette balise, comme `Session::entity`.
    pub fn entity(&self, tag: Tag) -> Option<&Entity> {
        let pos = self.keys.tag_position(tag)?;
        self.session.entities.get(pos)
    }

    fn entity_mut(&mut self, tag: Tag) -> Option<&mut Entity> {
        let pos = self.keys.tag_position(tag)?;
        self.session.entities.get_mut(pos)
    }

    fn slot_free(&self, kind: EntityKind, index: u32) -> bool {
        self.keys.tag_position(Tag::new(kind, index)).is_none()
    }

    /// Indice d'une personne déjà connue à laquelle rattacher cette partie de
    /// nom (ou ce nom complet), de clé `k`. La première entité candidate, dans
    /// l'ordre de la session, gagne.
    fn linked_person_index(&self, kind: EntityKind, k: &str) -> Option<u32> {
        let entities = &self.session.entities;
        let words = tokens(k);
        // Entité en `pos` retenue : numéro libre pour ce type et mots liés.
        let fits = |pos: usize, linked: &dyn Fn(&str) -> bool| -> bool {
            entities
                .get(pos)
                .is_some_and(|e| self.slot_free(kind, e.tag.index))
                && self
                    .links
                    .person_keys
                    .get(&pos)
                    .is_some_and(|ek| linked(ek))
        };
        let pos = match kind {
            // NOM ou PRENOM dont les mots se suivent dans `k` : son premier mot
            // est l'un de ceux de `k`. Dans chaque liste (positions croissantes),
            // la première qui convient ; puis la plus petite de toutes.
            EntityKind::Personne => {
                let mut best: Option<usize> = None;
                let mut seen = HashSet::new();
                for w in &words {
                    if !seen.insert(*w) {
                        continue;
                    }
                    let Some(list) = self.links.parts_by_first_word.get(*w) else {
                        continue;
                    };
                    for &pos in list {
                        if best.is_some_and(|b| pos >= b) {
                            break;
                        }
                        if fits(pos, &|ek| contains_words(k, ek)) {
                            best = Some(pos);
                            break;
                        }
                    }
                }
                best
            }
            // PERSONNE qui contient tous les mots de `k` : la plus courte des
            // listes de ses mots suffit (positions croissantes).
            EntityKind::Nom | EntityKind::Prenom => {
                let mut shortest: Option<&Vec<usize>> = None;
                for w in &words {
                    let list = self.links.persons_by_word.get(*w)?;
                    if shortest.is_none_or(|s| list.len() < s.len()) {
                        shortest = Some(list);
                    }
                }
                shortest?
                    .iter()
                    .copied()
                    .find(|&pos| fits(pos, &|ek| contains_words(ek, k)))
            }
            _ => None,
        }?;
        entities.get(pos).map(|e| e.tag.index)
    }

    fn intern_impl(
        &mut self,
        kind: EntityKind,
        value: &str,
        source: Source,
        forced_case: Option<bool>,
    ) -> Option<Tag> {
        let k = key(value);
        let mk = match_key_of(kind, k.clone());
        if mk.is_empty() || self.keys.is_never_key(&k) {
            return None;
        }
        let surface = value.trim();
        if let Some(pos) = self.keys.find(kind, &mk) {
            let entity = self.session.entities.get_mut(pos)?;
            if let Some(cs) = forced_case {
                entity.case_sensitive = cs;
            }
            let tag = entity.tag;
            if entity.case_sensitive && add_case_form(entity, surface) {
                self.keys.add_form(kind, match_key(kind, surface), pos);
            }
            return Some(tag);
        }
        let index = if kind.is_person_part() {
            self.linked_person_index(kind, &k)
                .unwrap_or_else(|| self.links.next_index(kind))
        } else {
            self.links.next_index(kind)
        };
        let tag = Tag::new(kind, index);
        let case_sensitive = forced_case.unwrap_or_else(|| default_case_sensitive(&k));
        let pos = self.session.entities.len();
        self.keys.by_tag.entry(tag).or_insert(pos);
        self.keys.add_form(kind, mk, pos);
        // La clé de `surface` est celle de `value` : seuls des espaces sont retirés.
        self.links.add(pos, tag, || k);
        self.session.entities.push(Entity {
            tag,
            value: surface.to_string(),
            variants: Vec::new(),
            case_sensitive,
            enabled: true,
            treatment: Treatment::Tag,
            source,
        });
        Some(tag)
    }
}

impl SessionExt for Interner<'_> {
    fn intern(&mut self, kind: EntityKind, value: &str, source: Source) -> Option<Tag> {
        self.intern_impl(kind, value, source, None)
    }

    fn intern_with_case(
        &mut self,
        kind: EntityKind,
        value: &str,
        source: Source,
        case_sensitive: bool,
    ) -> Option<Tag> {
        self.intern_impl(kind, value, source, Some(case_sensitive))
    }

    fn add_variant(&mut self, tag: Tag, variant: &str) -> bool {
        let v = variant.trim();
        let k = key(v);
        if k.is_empty() || self.keys.is_never_key(&k) {
            return false;
        }
        let Some(pos) = self.keys.tag_position(tag) else {
            return false;
        };
        let Some(entity) = self.session.entities.get_mut(pos) else {
            return false;
        };
        if !push_variant(entity, v) {
            return false;
        }
        let kind = entity.tag.kind;
        self.keys.add_form(kind, match_key_of(kind, k), pos);
        true
    }

    fn add_never(&mut self, value: &str) -> bool {
        let k = key(value);
        if k.is_empty() || self.keys.never.contains(&k) {
            return false;
        }
        self.session.never.push(value.trim().to_string());
        self.keys.never.insert(k);
        true
    }

    fn set_enabled(&mut self, tag: Tag, enabled: bool) -> bool {
        self.entity_mut(tag).map(|e| e.enabled = enabled).is_some()
    }

    fn set_case_sensitive(&mut self, tag: Tag, case_sensitive: bool) -> bool {
        self.entity_mut(tag)
            .map(|e| e.case_sensitive = case_sensitive)
            .is_some()
    }

    fn set_treatment(&mut self, tag: Tag, treatment: Treatment) -> bool {
        self.entity_mut(tag)
            .map(|e| e.treatment = treatment)
            .is_some()
    }

    fn tag_for(&self, kind: EntityKind, value: &str) -> Option<Tag> {
        let mk = match_key(kind, value);
        let pos = self.keys.find(kind, &mk)?;
        self.session.entities.get(pos).map(|e| e.tag)
    }

    fn is_never(&self, value: &str) -> bool {
        self.keys.is_never_key(&key(value))
    }
}

/// Première entité de ce type dont la valeur ou une variante a la clé de
/// comparaison `mk` (parcours de la session, pour une recherche isolée).
fn find_entity(session: &Session, kind: EntityKind, mk: &str) -> Option<usize> {
    session.entities.iter().position(|e| {
        e.tag.kind == kind
            && std::iter::once(&e.value)
                .chain(e.variants.iter())
                .any(|v| match_key(kind, v) == mk)
    })
}

/// Opérations isolées. `intern` et `intern_with_case` passent par un
/// [`Interner`] construit pour l'occasion (un parcours de la session) ; pour
/// un lot, en construire un seul.
impl SessionExt for Session {
    fn intern(&mut self, kind: EntityKind, value: &str, source: Source) -> Option<Tag> {
        Interner::new(self).intern(kind, value, source)
    }

    fn intern_with_case(
        &mut self,
        kind: EntityKind,
        value: &str,
        source: Source,
        case_sensitive: bool,
    ) -> Option<Tag> {
        Interner::new(self).intern_with_case(kind, value, source, case_sensitive)
    }

    fn add_variant(&mut self, tag: Tag, variant: &str) -> bool {
        let v = variant.trim();
        if key(v).is_empty() || self.is_never(v) {
            return false;
        }
        self.entity_mut(tag).is_some_and(|e| push_variant(e, v))
    }

    fn add_never(&mut self, value: &str) -> bool {
        let k = key(value);
        if k.is_empty() || self.never.iter().any(|n| key(n) == k) {
            return false;
        }
        self.never.push(value.trim().to_string());
        true
    }

    fn set_enabled(&mut self, tag: Tag, enabled: bool) -> bool {
        self.entity_mut(tag).map(|e| e.enabled = enabled).is_some()
    }

    fn set_case_sensitive(&mut self, tag: Tag, case_sensitive: bool) -> bool {
        self.entity_mut(tag)
            .map(|e| e.case_sensitive = case_sensitive)
            .is_some()
    }

    fn set_treatment(&mut self, tag: Tag, treatment: Treatment) -> bool {
        self.entity_mut(tag)
            .map(|e| e.treatment = treatment)
            .is_some()
    }

    fn tag_for(&self, kind: EntityKind, value: &str) -> Option<Tag> {
        let mk = match_key(kind, value);
        if mk.is_empty() {
            return None;
        }
        let i = find_entity(self, kind, &mk)?;
        self.entities.get(i).map(|e| e.tag)
    }

    fn is_never(&self, value: &str) -> bool {
        let k = key(value);
        !k.is_empty() && self.never.iter().any(|n| key(n) == k)
    }
}

#[cfg(test)]
#[path = "session_ext_tests.rs"]
mod index_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use EntityKind::*;

    fn t(kind: EntityKind, i: u32) -> Option<Tag> {
        Some(Tag::new(kind, i))
    }

    #[test]
    fn same_key_same_tag() {
        let mut s = Session::new();
        assert_eq!(
            s.intern(Societe, "Acmé Conseil", Source::Manual),
            t(Societe, 1)
        );
        assert_eq!(
            s.intern(Societe, " ACME  conseil ", Source::Rule),
            t(Societe, 1)
        );
        assert_eq!(s.intern(Societe, "Globex", Source::Rule), t(Societe, 2));
        assert_eq!(s.entities.len(), 2);
        assert_eq!(s.intern(Lieu, "Globex", Source::Rule), t(Lieu, 1));
    }

    #[test]
    fn empty_or_never_is_refused() {
        let mut s = Session::new();
        assert_eq!(s.intern(Nom, "  \u{200B} ", Source::Manual), None);
        assert!(s.add_never("Pierre"));
        assert!(!s.add_never("PIERRE"));
        assert_eq!(s.intern(Prenom, "pierre", Source::Dictionary), None);
        assert!(s.entities.is_empty());
    }

    #[test]
    fn variants_resolve_to_entity() {
        let mut s = Session::new();
        let tag = s.intern(Personne, "Jean Dupont", Source::Ner).unwrap();
        assert!(s.add_variant(tag, "J. Dupont"));
        assert!(!s.add_variant(tag, "J. Dupont"));
        assert!(!s.add_variant(Tag::new(Personne, 9), "x"));
        assert_eq!(s.tag_for(Personne, "j. dupont"), Some(tag));
        assert_eq!(s.intern(Personne, "J. DUPONT", Source::Ner), Some(tag));
        assert_eq!(s.tag_for(Nom, "Jean Dupont"), None);
    }

    #[test]
    fn person_parts_share_counter_and_link() {
        let mut s = Session::new();
        assert_eq!(
            s.intern(Personne, "Jean Dupont", Source::Ner),
            t(Personne, 1)
        );
        assert_eq!(s.intern(Societe, "Acme", Source::Ner), t(Societe, 1));
        assert_eq!(s.intern(Nom, "Dupont", Source::Ner), t(Nom, 1));
        assert_eq!(s.intern(Prenom, "Jean", Source::Ner), t(Prenom, 1));
        // Nom isolé : compteur partagé.
        assert_eq!(s.intern(Nom, "Lefort", Source::Ner), t(Nom, 2));
        assert_eq!(s.intern(Prenom, "Zoé", Source::Ner), t(Prenom, 3));
        // Une personne créée après son nom reprend son indice.
        assert_eq!(
            s.intern(Personne, "Marie Lefort", Source::Ner),
            t(Personne, 2)
        );
        // Prénom d'une personne existante : il reprend son indice.
        assert_eq!(s.intern(Prenom, "Marie", Source::Ner), t(Prenom, 2));
    }

    #[test]
    fn ambiguous_surname_first_person_wins() {
        let mut s = Session::new();
        assert_eq!(
            s.intern(Personne, "Jean Dupont", Source::Ner),
            t(Personne, 1)
        );
        assert_eq!(
            s.intern(Personne, "Marie Dupont", Source::Ner),
            t(Personne, 2)
        );
        assert_eq!(s.intern(Nom, "Dupont", Source::Ner), t(Nom, 1));
        assert_eq!(s.intern(Prenom, "Marie", Source::Ner), t(Prenom, 2));
    }

    #[test]
    fn part_must_be_whole_words() {
        let mut s = Session::new();
        s.intern(Personne, "Jean-Pierre Martinez", Source::Ner);
        assert_eq!(s.intern(Prenom, "Jean", Source::Ner), t(Prenom, 2));
        assert_eq!(s.intern(Nom, "Martin", Source::Ner), t(Nom, 3));
        assert_eq!(s.intern(Prenom, "Jean-Pierre", Source::Ner), t(Prenom, 1));
    }

    #[test]
    fn case_sensitivity_default_and_forced() {
        let mut s = Session::new();
        let short = s.intern(Societe, "ABC", Source::Rule).unwrap();
        let long = s.intern(Societe, "Pierre", Source::Rule).unwrap();
        assert!(s.entity(short).unwrap().case_sensitive);
        assert!(!s.entity(long).unwrap().case_sensitive);
        let forced = s
            .intern_with_case(Prenom, "Pierre", Source::Dictionary, true)
            .unwrap();
        assert!(s.entity(forced).unwrap().case_sensitive);
        assert!(s.set_case_sensitive(forced, false));
        assert!(!s.entity(forced).unwrap().case_sensitive);
        // Autre casse d'une entité sensible à la casse : ajoutée en variante.
        assert_eq!(s.intern(Societe, "Abc", Source::Rule), Some(short));
        assert_eq!(s.entity(short).unwrap().variants, vec!["Abc".to_string()]);
        assert_eq!(s.intern(Societe, "ABC", Source::Rule), Some(short));
        assert_eq!(s.entity(short).unwrap().variants.len(), 1);
    }

    #[test]
    fn variable_separator_kinds_share_key() {
        let mut s = Session::new();
        let tag = s.intern(Tel, "06 12 34 56 78", Source::Rule);
        assert_eq!(s.intern(Tel, "06.12.34.56.78", Source::Rule), tag);
        assert_eq!(s.intern(Tel, "0612345678", Source::Rule), tag);
        assert_eq!(s.tag_for(Tel, "06-12-34-56-78"), tag);
    }

    #[test]
    fn setters() {
        let mut s = Session::new();
        let tag = s.intern(Age, "42 ans", Source::Rule).unwrap();
        assert!(s.set_enabled(tag, false));
        assert!(!s.entity(tag).unwrap().enabled);
        assert!(s.set_treatment(tag, Treatment::Generalize("40-49 ans".into())));
        assert_eq!(
            s.entity(tag).unwrap().treatment,
            Treatment::Generalize("40-49 ans".into())
        );
        assert!(!s.set_enabled(Tag::new(Age, 7), true));
    }
}
