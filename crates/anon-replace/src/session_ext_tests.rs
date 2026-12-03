//! Index de la session ([`Interner`], [`SessionLookup`]) : mêmes résultats que
//! l'enregistrement d'avant les index, gardé ici comme référence (chaque
//! opération y parcourt toute la session), et coût linéaire.

use super::*;
use EntityKind::*;
use proptest::prelude::*;
use std::time::{Duration, Instant};

/// Enregistrement d'avant les index, à l'identique : la référence des tests.
/// Chaque valeur cherche sa jumelle dans toute la session, le numéro suivant
/// aussi, et la liaison des personnes vérifie pour chaque entité que sa place
/// est libre en parcourant de nouveau la session.
mod reference {
    use super::super::{CASE_SENSITIVE_MAX_CHARS, contains_words, keep_case, match_key};
    use crate::normalize::key;
    use anon_core::{Entity, EntityKind, Session, Source, Tag, Treatment};

    fn find_entity(session: &Session, kind: EntityKind, mk: &str) -> Option<usize> {
        session.entities.iter().position(|e| {
            e.tag.kind == kind
                && std::iter::once(&e.value)
                    .chain(e.variants.iter())
                    .any(|v| match_key(kind, v) == mk)
        })
    }

    fn slot_free(session: &Session, kind: EntityKind, index: u32) -> bool {
        session.entity(Tag::new(kind, index)).is_none()
    }

    fn linked_person_index(session: &Session, kind: EntityKind, k: &str) -> Option<u32> {
        session
            .entities
            .iter()
            .filter(|e| e.tag.kind.is_person_part() && slot_free(session, kind, e.tag.index))
            .find(|e| {
                let ek = key(&e.value);
                match (kind, e.tag.kind) {
                    (EntityKind::Personne, EntityKind::Nom | EntityKind::Prenom) => {
                        contains_words(k, &ek)
                    }
                    (EntityKind::Nom | EntityKind::Prenom, EntityKind::Personne) => {
                        contains_words(&ek, k)
                    }
                    _ => false,
                }
            })
            .map(|e| e.tag.index)
    }

    fn next_index(session: &Session, kind: EntityKind) -> u32 {
        session
            .entities
            .iter()
            .filter(|e| {
                e.tag.kind == kind || (kind.is_person_part() && e.tag.kind.is_person_part())
            })
            .map(|e| e.tag.index)
            .max()
            .unwrap_or(0)
            .saturating_add(1)
    }

    pub fn is_never(session: &Session, value: &str) -> bool {
        let k = key(value);
        !k.is_empty() && session.never.iter().any(|n| key(n) == k)
    }

    pub fn intern(
        session: &mut Session,
        kind: EntityKind,
        value: &str,
        source: Source,
        forced_case: Option<bool>,
    ) -> Option<Tag> {
        let mk = match_key(kind, value);
        if mk.is_empty() || is_never(session, value) {
            return None;
        }
        let surface = value.trim();
        if let Some(i) = find_entity(session, kind, &mk) {
            let entity = session.entities.get_mut(i)?;
            if let Some(cs) = forced_case {
                entity.case_sensitive = cs;
            }
            if entity.case_sensitive {
                let form = keep_case(surface);
                let known = std::iter::once(&entity.value)
                    .chain(entity.variants.iter())
                    .any(|v| keep_case(v) == form);
                if !known {
                    entity.variants.push(surface.to_string());
                }
            }
            return Some(entity.tag);
        }
        let index = if kind.is_person_part() {
            linked_person_index(session, kind, &key(value))
                .unwrap_or_else(|| next_index(session, kind))
        } else {
            next_index(session, kind)
        };
        let tag = Tag::new(kind, index);
        let case_sensitive =
            forced_case.unwrap_or_else(|| key(value).chars().count() <= CASE_SENSITIVE_MAX_CHARS);
        session.entities.push(Entity {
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

    pub fn add_variant(session: &mut Session, tag: Tag, variant: &str) -> bool {
        let v = variant.trim();
        if key(v).is_empty() || is_never(session, v) {
            return false;
        }
        let Some(entity) = session.entity_mut(tag) else {
            return false;
        };
        if entity.value == v || entity.variants.iter().any(|x| x == v) {
            return false;
        }
        entity.variants.push(v.to_string());
        true
    }

    pub fn add_never(session: &mut Session, value: &str) -> bool {
        let k = key(value);
        if k.is_empty() || session.never.iter().any(|n| key(n) == k) {
            return false;
        }
        session.never.push(value.trim().to_string());
        true
    }

    pub fn set_case_sensitive(session: &mut Session, tag: Tag, case_sensitive: bool) -> bool {
        session
            .entity_mut(tag)
            .map(|e| e.case_sensitive = case_sensitive)
            .is_some()
    }

    pub fn tag_for(session: &Session, kind: EntityKind, value: &str) -> Option<Tag> {
        let mk = match_key(kind, value);
        if mk.is_empty() {
            return None;
        }
        let i = find_entity(session, kind, &mk)?;
        session.entities.get(i).map(|e| e.tag)
    }
}

/// Une opération d'un lot. Les balises visées sont prises parmi celles de la
/// session au moment de l'opération (rang modulo leur nombre).
#[derive(Debug, Clone)]
enum Op {
    Intern(EntityKind, String, Option<bool>),
    Variant(usize, String),
    Never(String),
    SetCase(usize, bool),
    TagFor(EntityKind, String),
}

/// Résultat d'une opération, comparé entre les trois façons de faire.
#[derive(Debug, Clone, PartialEq)]
enum Out {
    Tag(Option<Tag>),
    Done(bool),
}

fn target(session: &Session, i: usize) -> Tag {
    let n = session.entities.len();
    session
        .entities
        .get(i.checked_rem(n).unwrap_or(0))
        .map_or(Tag::new(Nom, 1), |e| e.tag)
}

fn naive(session: &mut Session, op: &Op) -> Out {
    match op {
        Op::Intern(kind, value, case) => Out::Tag(reference::intern(
            session,
            *kind,
            value,
            Source::Manual,
            *case,
        )),
        Op::Variant(i, v) => {
            let tag = target(session, *i);
            Out::Done(reference::add_variant(session, tag, v))
        }
        Op::Never(v) => Out::Done(reference::add_never(session, v)),
        Op::SetCase(i, cs) => {
            let tag = target(session, *i);
            Out::Done(reference::set_case_sensitive(session, tag, *cs))
        }
        Op::TagFor(kind, v) => Out::Tag(reference::tag_for(session, *kind, v)),
    }
}

/// La même opération par le trait (sur un `Interner` ou sur la session).
fn indexed(s: &mut impl SessionExt, tags: &Session, op: &Op) -> Out {
    match op {
        Op::Intern(kind, value, case) => Out::Tag(match case {
            Some(cs) => s.intern_with_case(*kind, value, Source::Manual, *cs),
            None => s.intern(*kind, value, Source::Manual),
        }),
        Op::Variant(i, v) => Out::Done(s.add_variant(target(tags, *i), v)),
        Op::Never(v) => Out::Done(s.add_never(v)),
        Op::SetCase(i, cs) => Out::Done(s.set_case_sensitive(target(tags, *i), *cs)),
        Op::TagFor(kind, v) => Out::Tag(s.tag_for(*kind, v)),
    }
}

/// Joue les opérations de trois façons : référence, un seul `Interner` pour
/// tout le lot, et opérations isolées sur la session. Mêmes résultats, même
/// session à chaque pas (balises, numéros, ordre, variantes, casse).
fn check(start: &Session, ops: &[Op]) -> Session {
    let mut a = start.clone();
    let mut b = start.clone();
    let mut c = start.clone();
    let mut interner = Interner::new(&mut b);
    for (step, op) in ops.iter().enumerate() {
        let tags = a.clone();
        let expected = naive(&mut a, op);
        assert_eq!(
            indexed(&mut interner, &tags, op),
            expected,
            "pas {step} (lot) : {op:?}"
        );
        assert_eq!(indexed(&mut c, &tags, op), expected, "pas {step} : {op:?}");
        assert!(*interner.session() == a, "pas {step} (lot) : {op:?}");
        assert!(c == a, "pas {step} : {op:?}");
        // Recherches en lecture : mêmes balises et mêmes entités.
        let lookup = SessionLookup::new(&c);
        for e in &a.entities {
            for v in std::iter::once(&e.value).chain(e.variants.iter()) {
                let tag = reference::tag_for(&a, e.tag.kind, v);
                assert_eq!(lookup.tag_for(e.tag.kind, v), tag, "pas {step}");
                assert_eq!(interner.tag_for(e.tag.kind, v), tag, "pas {step}");
                if let Some(t) = tag {
                    assert!(lookup.entity(t) == a.entity(t), "pas {step}");
                    assert!(interner.entity(t) == a.entity(t), "pas {step}");
                }
            }
            assert_eq!(lookup.is_never(&e.value), reference::is_never(&a, &e.value));
        }
    }
    a
}

fn interns(items: &[(EntityKind, &str)]) -> Vec<Op> {
    items
        .iter()
        .map(|(k, v)| Op::Intern(*k, (*v).to_string(), None))
        .collect()
}

fn raw(kind: EntityKind, index: u32, value: &str, variants: &[&str]) -> Entity {
    Entity {
        tag: Tag::new(kind, index),
        value: value.to_string(),
        variants: variants.iter().map(|v| (*v).to_string()).collect(),
        case_sensitive: false,
        enabled: true,
        treatment: Treatment::Tag,
        source: Source::Manual,
    }
}

#[test]
fn same_results_for_linked_persons() {
    let ops = interns(&[
        (Personne, "Jean Dupont"),
        (Personne, "Marie Dupont"),
        (Societe, "Acme"),
        (Nom, "Dupont"),
        (Prenom, "Marie"),
        (Prenom, "Jean"),
        (Nom, "Lefort"),
        (Prenom, "Zoé"),
        (Personne, "Marie Lefort"),
        (Personne, "Zoé  LEFORT"),
        (Personne, "Jean-Pierre Martinez"),
        (Prenom, "Jean-Pierre"),
        (Nom, "Martin"),
        (Nom, "Martinez"),
        (Personne, "Jean Paul Dupont"),
        (Prenom, "Jean Paul"),
        (Personne, "Paul"),
        (Nom, "Paul"),
        (Prenom, "Paul"),
    ]);
    let s = check(&Session::new(), &ops);
    // La première entité candidate gagne : « Dupont » va à Jean Dupont (1).
    assert_eq!(
        s.entities
            .iter()
            .find(|e| e.value == "Dupont")
            .map(|e| e.tag),
        Some(Tag::new(Nom, 1))
    );
}

#[test]
fn same_results_for_variants_case_and_separators() {
    let mut ops = interns(&[
        (Societe, "ABC"),
        (Societe, "Abc"),
        (Societe, "abc"),
        (Societe, "Acmé Conseil"),
        (Societe, " ACME  conseil "),
        (Tel, "06 12 34 56 78"),
        (Tel, "06.12.34.56.78"),
        (Tel, "0612345678"),
        (Lieu, "Œuvre"),
    ]);
    ops.extend([
        Op::Variant(0, "A.B.C.".into()),
        Op::Variant(3, "Acme".into()),
        Op::Variant(3, "Acme".into()),
        Op::Intern(Societe, "ACME".into(), None),
        Op::TagFor(Societe, "acme".into()),
        Op::TagFor(Tel, "06-12-34-56-78".into()),
        Op::TagFor(Lieu, "oeuvre".into()),
        Op::Intern(Prenom, "Pierre".into(), Some(true)),
        Op::Intern(Prenom, "PIERRE".into(), None),
        Op::SetCase(7, false),
        Op::Intern(Prenom, "pierre".into(), Some(false)),
        Op::Intern(Societe, "  \u{200B} ".into(), None),
    ]);
    check(&Session::new(), &ops);
}

#[test]
fn same_results_with_never_list() {
    let ops = vec![
        Op::Never("Pierre".into()),
        Op::Never("PIERRE".into()),
        Op::Intern(Prenom, "pierre".into(), None),
        Op::Intern(Personne, "Pierre Martin".into(), None),
        Op::Variant(0, " pierre ".into()),
        Op::Never("Martin".into()),
        Op::Intern(Nom, "Martin".into(), None),
        Op::TagFor(Personne, "pierre martin".into()),
        Op::Never("   ".into()),
    ];
    check(&Session::new(), &ops);
}

/// Session modifiée ailleurs : balises en double, numéros manquants, clés
/// partagées par deux entités, numéro maximal, valeurs désactivées.
#[test]
fn same_results_on_an_irregular_session() {
    let mut start = Session::new();
    start.entities = vec![
        raw(Nom, 7, "Dupont", &[]),
        raw(Personne, 2, "Jean Dupont", &["J. Dupont"]),
        raw(Personne, 2, "Marie Dupont", &[]),
        raw(Societe, 0, "Acme", &[]),
        raw(Societe, 3, "ACME", &["Globex"]),
        raw(Tel, u32::MAX, "06 12", &[]),
        raw(Prenom, 4, "", &[]),
    ];
    start.never = vec!["Rose".into(), " ".into()];
    let ops = vec![
        Op::Intern(Prenom, "Jean".into(), None),
        Op::Intern(Prenom, "Marie".into(), None),
        Op::Intern(Nom, "Dupont".into(), None),
        Op::Intern(Societe, "globex".into(), None),
        Op::Intern(Societe, "Initech".into(), None),
        Op::Intern(Tel, "07 00".into(), None),
        Op::Intern(Tel, "07.00".into(), None),
        Op::Intern(Personne, "Rose Dupont".into(), None),
        Op::Intern(Prenom, "Rose".into(), None),
        Op::Variant(1, "Jean DUPONT".into()),
        Op::Intern(Personne, "jean dupont".into(), None),
        Op::TagFor(Personne, "j. dupont".into()),
        Op::SetCase(2, true),
        Op::Intern(Personne, "MARIE DUPONT".into(), None),
    ];
    check(&start, &ops);
}

const WORDS: &[&str] = &[
    "Jean",
    "jean",
    "JEAN",
    "Jéan",
    "Dupont",
    "DUPONT",
    "Marie",
    "Lefort",
    "Jean-Pierre",
    "de",
    "La",
    "ABC",
    "abc",
    "Zoé",
    "zoe",
    "06",
    "12",
    "06.12",
    "0612",
    "Œuvre",
    "oeuvre",
    "x",
    "\u{200B}",
];
const SEPARATORS: &[&str] = &[" ", "  ", "\u{00A0}", "-", "."];
const KINDS: &[EntityKind] = &[Personne, Nom, Prenom, Tel, Societe];

fn kind() -> impl Strategy<Value = EntityKind> {
    prop::sample::select(KINDS)
}

fn value() -> impl Strategy<Value = String> {
    (
        prop::collection::vec(prop::sample::select(WORDS), 1..4),
        prop::sample::select(SEPARATORS),
        any::<bool>(),
    )
        .prop_map(|(words, sep, padded)| {
            let v = words.join(sep);
            if padded { format!(" {v}\t") } else { v }
        })
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        6 => (kind(), value(), prop::option::of(any::<bool>()))
            .prop_map(|(k, v, c)| Op::Intern(k, v, c)),
        2 => (any::<usize>(), value()).prop_map(|(i, v)| Op::Variant(i, v)),
        1 => value().prop_map(Op::Never),
        1 => (any::<usize>(), any::<bool>()).prop_map(|(i, b)| Op::SetCase(i, b)),
        2 => (kind(), value()).prop_map(|(k, v)| Op::TagFor(k, v)),
    ]
}

/// Entité posée telle quelle (session modifiée ailleurs que par `intern`).
fn raw_entity() -> impl Strategy<Value = Entity> {
    (
        kind(),
        0u32..5,
        value(),
        prop::collection::vec(value(), 0..2),
        any::<bool>(),
        any::<bool>(),
    )
        .prop_map(
            |(kind, index, value, variants, case_sensitive, enabled)| Entity {
                tag: Tag::new(kind, index),
                value,
                variants,
                case_sensitive,
                enabled,
                treatment: Treatment::Tag,
                source: Source::Manual,
            },
        )
}

fn start() -> impl Strategy<Value = Session> {
    (
        prop::collection::vec(raw_entity(), 0..5),
        prop::collection::vec(value(), 0..2),
    )
        .prop_map(|(entities, never)| {
            let mut s = Session::new();
            s.entities = entities;
            s.never = never;
            s
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    /// Suites aléatoires d'opérations : l'`Interner` et les opérations isolées
    /// donnent exactement ce que donnait l'enregistrement d'avant.
    #[test]
    fn interner_matches_reference(start in start(), ops in prop::collection::vec(op(), 0..40)) {
        check(&start, &ops);
    }
}

/// Nombre de valeurs distinctes du test de coût.
const COST_VALUES: usize = 40_000;
/// Durée maximale du test de coût, compilation de test (non optimisée)
/// comprise. L'enregistrement d'avant les index y dépassait cette durée dès
/// quelques milliers de valeurs (coût en n², et en n³ pour la liaison des
/// noms) ; avec les index, il faut moins d'une seconde.
const COST_MAX: Duration = Duration::from_secs(20);

/// Quelques dizaines de milliers de valeurs distinctes en un seul lot :
/// personnes, noms et prénoms liés, courriels, téléphones, puis recherche de
/// chacune et ajout d'une variante. Temps borné (coût linéaire).
#[test]
fn many_distinct_values_in_bounded_time() {
    let people = COST_VALUES / 5;
    let started = Instant::now();
    let mut s = Session::new();
    let mut interner = Interner::new(&mut s);
    for i in 0..people {
        let (first, last) = (format!("Prenom{i}"), format!("Nom{i}"));
        let person = interner.intern(Personne, &format!("{first} {last}"), Source::Ner);
        assert_eq!(
            interner.intern(Nom, &last, Source::Column),
            person.map(|t| Tag::new(Nom, t.index))
        );
        interner.intern(Prenom, &first, Source::Column);
        interner.intern(Email, &format!("p{i}@example.com"), Source::Rule);
        interner.intern(
            Tel,
            &format!(
                "06 {:02} {:02} {:02} {:02}",
                i / 1_000_000,
                i / 10_000 % 100,
                i / 100 % 100,
                i % 100
            ),
            Source::Rule,
        );
    }
    for i in 0..people {
        let tag = interner.tag_for(Personne, &format!("PRENOM{i} NOM{i}"));
        assert!(tag.is_some());
        if let Some(tag) = tag {
            assert!(interner.add_variant(tag, &format!("P. Nom{i}")));
        }
        assert!(
            interner
                .tag_for(
                    Tel,
                    &format!(
                        "06{:02}{:02}{:02}{:02}",
                        i / 1_000_000,
                        i / 10_000 % 100,
                        i / 100 % 100,
                        i % 100
                    )
                )
                .is_some()
        );
    }
    drop(interner);
    let elapsed = started.elapsed();
    assert_eq!(s.entities.len(), COST_VALUES);
    assert!(elapsed < COST_MAX, "{COST_VALUES} valeurs : {elapsed:?}");
}
