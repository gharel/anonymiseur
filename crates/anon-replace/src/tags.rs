//! Reconnaissance tolérante des balises dans un texte (formes entre crochets,
//! formes URI, forme nue). Partagé par `Replacer` (protection des balises déjà
//! présentes) et `Restorer`.
//!
//! La restauration reconnaît en plus, « avec réserve », les formes qu'une IA
//! fabrique en réécrivant les balises ([`find_restorable`]) : la forme nue
//! `PERSONNE_1` hors d'une URI, les préfixes traduits en anglais (`[PERSON_1]`)
//! et plusieurs balises dans un seul crochet (`[PERSONNE_1, PERSONNE_2]`).

use crate::normalize;
use anon_core::{EntityKind, Tag};
use regex::{Captures, Regex};
use std::ops::Range;
use std::sync::LazyLock;

/// `[PERSONNE_1]` et ses variantes : casse quelconque, espace ou tiret au lieu
/// du souligné, souligné ou crochets échappés en Markdown, accents, préfixe en
/// plusieurs mots, crochets pleine chasse.
const BRACKET: &str = r"(?:\\?\[|【|［)[ \t\x{A0}\x{202F}]*(?P<bp>[\p{L}\p{M}]+(?:(?:\\?_|[ \-])+[\p{L}\p{M}]+)*)(?:\\?_|[ \-])+(?P<bn>[0-9]{1,9})[ \t\x{A0}\x{202F}]*(?:\\?\]|】|］)";
/// `https://anon.invalid/URL_1`.
const URL: &str = r"(?i:https?://anon\.invalid/(?P<up>[a-z]+(?:_[a-z]+)*)_(?P<un>[0-9]{1,9}))";
/// `EMAIL_1@anon.invalid`.
const EMAIL: &str = r"(?i:\b(?P<ep>[a-z]+(?:_[a-z]+)*)_(?P<en>[0-9]{1,9})@anon\.invalid)";
/// `PERSONNE_1`, seulement dans une cible d'URI.
const BARE: &str = r"\b(?P<np>[A-Za-z]+(?:_[A-Za-z]+)*)_(?P<nn>[0-9]{1,9})\b";

/// Une balise d'une liste entre crochets : préfixe, séparateur, indice.
const LIST_ITEM: &str =
    r"(?P<ip>[\p{L}\p{M}]+(?:(?:\\?_|[ \-])+[\p{L}\p{M}]+)*)(?:\\?_|[ \-])+(?P<in>[0-9]{1,9})";
/// Séparateur de deux balises d'une même liste : virgule, point-virgule, barre
/// oblique, esperluette, « et », « ou », « and », « or ».
const LIST_SEP: &str =
    r"[ \t\x{A0}\x{202F}]*(?:,|;|/|&|\bet\b|\bou\b|\band\b|\bor\b)[ \t\x{A0}\x{202F}]*";
/// Bords d'une liste entre crochets.
const LIST_OPEN: &str = r"(?:\\?\[|【|［)[ \t\x{A0}\x{202F}]*";
const LIST_CLOSE: &str = r"[ \t\x{A0}\x{202F}]*(?:\\?\]|】|］)";
/// Forme nue en majuscules hors d'une URI (`PERSONNE_1`, `PERSONNE\_1`) :
/// restaurée seulement si la balise est dans la clé, hors d'un mot plus long.
const BARE_TEXT: &str = r"\b(?P<xp>[A-Z]+(?:\\?_[A-Z]+)*)\\?_(?P<xn>[0-9]{1,9})\b";

static TEXT_RE: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(&format!("{BRACKET}|{URL}|{EMAIL}")).ok());
static URI_RE: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(&format!("{BRACKET}|{URL}|{EMAIL}|{BARE}")).ok());
/// Une balise d'une liste, seule, avec ses groupes `ip` et `in`.
static ITEM_RE: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(&format!("^{LIST_ITEM}$")).ok());
/// Séparateur de deux balises d'une liste.
static SEP_RE: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(LIST_SEP).ok());

/// Liste dans un seul crochet (`[PERSONNE_1, PERSONNE_2]`), groupe `list` :
/// l'intérieur, sans les crochets. Les groupes des balises sont anonymes.
fn list_pattern() -> String {
    let item = LIST_ITEM.replace("?P<ip>", "").replace("?P<in>", "");
    format!("{LIST_OPEN}(?P<list>{item}(?:{LIST_SEP}{item})+){LIST_CLOSE}")
}

static RESTORE_TEXT_RE: LazyLock<Option<Regex>> = LazyLock::new(|| {
    let list = list_pattern();
    Regex::new(&format!("{list}|{BRACKET}|{URL}|{EMAIL}|{BARE_TEXT}")).ok()
});
static RESTORE_URI_RE: LazyLock<Option<Regex>> = LazyLock::new(|| {
    let list = list_pattern();
    Regex::new(&format!("{list}|{BRACKET}|{URL}|{EMAIL}|{BARE}")).ok()
});

/// Balise trouvée : intervalle d'octets dans le texte et balise de type valide.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FoundTag {
    pub range: Range<usize>,
    pub tag: Tag,
}

/// Balises de type valide (indice connu ou non), triées, sans chevauchement.
/// `uri` ajoute la forme nue `PERSONNE_1`.
pub(crate) fn find_tags(text: &str, uri: bool) -> Vec<FoundTag> {
    let re = if uri { &*URI_RE } else { &*TEXT_RE };
    let Some(re) = re else {
        return Vec::new();
    };
    re.captures_iter(text)
        .filter_map(|caps| {
            let whole = caps.get(0)?;
            let tag = parse(&caps)?;
            Some(FoundTag {
                range: whole.range(),
                tag,
            })
        })
        .collect()
}

/// Balise (ou liste de balises) trouvée par la restauration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Restorable {
    /// Intervalle remplacé (crochets compris).
    pub range: Range<usize>,
    /// Balises et leur intervalle dans le texte : une seule, ou celles d'une
    /// liste entre crochets.
    pub items: Vec<(Range<usize>, Tag)>,
    /// Forme modifiée par l'IA : alias anglais, liste, forme nue hors d'une URI.
    pub reserved: bool,
    /// Forme nue hors d'une URI : restaurée seulement si la balise est dans la
    /// clé, jamais signalée comme inconnue.
    pub bare: bool,
    /// Liste entre crochets : les séparateurs sont gardés, les crochets ôtés.
    pub list: bool,
}

/// Balises à restaurer, triées, sans chevauchement : celles de [`find_tags`],
/// plus les formes « avec réserve » (alias anglais, listes, forme nue hors d'une
/// URI). Une liste dont une balise n'a pas de type reconnu n'est pas retenue.
pub(crate) fn find_restorable(text: &str, uri: bool) -> Vec<Restorable> {
    let re = if uri {
        &*RESTORE_URI_RE
    } else {
        &*RESTORE_TEXT_RE
    };
    let Some(re) = re else {
        return Vec::new();
    };
    re.captures_iter(text)
        .filter_map(|caps| {
            let whole = caps.get(0)?;
            if let Some(list) = caps.name("list") {
                return Some(Restorable {
                    range: whole.range(),
                    items: list_items(text, list.range())?,
                    reserved: true,
                    bare: false,
                    list: true,
                });
            }
            if let (Some(p), Some(n)) = (caps.name("xp"), caps.name("xn")) {
                // Forme nue : préfixe français seulement (`ID_2` reste un code).
                let kind = parse_prefix(p.as_str())?;
                let tag = Tag::new(kind, n.as_str().parse().ok()?);
                return Some(Restorable {
                    range: whole.range(),
                    items: vec![(whole.range(), tag)],
                    reserved: true,
                    bare: true,
                    list: false,
                });
            }
            // Forme nue dans une URI (`?q=PERSONNE_1`) : la forme exacte écrite
            // par `Replacer`, préfixe français seulement (`?id_1=` reste tel quel).
            let (tag, alias) = if caps.name("np").is_some() {
                (parse(&caps)?, false)
            } else {
                parse_tolerant(&caps)?
            };
            Some(Restorable {
                range: whole.range(),
                items: vec![(whole.range(), tag)],
                reserved: alias,
                bare: false,
                list: false,
            })
        })
        .collect()
}

/// Balises d'une liste entre crochets (`inner` : l'intérieur, sans les
/// crochets). `None` si l'une n'a pas de type reconnu.
fn list_items(text: &str, inner: Range<usize>) -> Option<Vec<(Range<usize>, Tag)>> {
    let (item_re, sep_re) = (ITEM_RE.as_ref()?, SEP_RE.as_ref()?);
    let start = inner.start;
    let body = text.get(inner)?;
    // Les balises sont les morceaux entre les séparateurs (un préfixe en
    // plusieurs mots ne doit pas avaler le « et » qui le précède).
    let mut bounds = Vec::new();
    let mut at = 0;
    for sep in sep_re.find_iter(body) {
        bounds.push(at..sep.start());
        at = sep.end();
    }
    bounds.push(at..body.len());
    let mut items = Vec::with_capacity(bounds.len());
    for b in bounds {
        let caps = item_re.captures(body.get(b.clone())?)?;
        let kind = parse_any_prefix(caps.name("ip")?.as_str())?.0;
        let index = caps.name("in")?.as_str().parse::<u32>().ok()?;
        items.push((start + b.start..start + b.end, Tag::new(kind, index)));
    }
    (items.len() >= 2).then_some(items)
}

/// Première balise reconnue dans un texte (formes entre crochets, formes URI),
/// avec les mêmes tolérances que la restauration. L'interface s'en sert pour
/// reconnaître une réponse d'IA collée sans clé ouverte.
pub fn first_tag(text: &str) -> Option<Tag> {
    find_tags(text, false).first().map(|f| f.tag)
}

fn parse(caps: &Captures<'_>) -> Option<Tag> {
    let (p, n) = [("bp", "bn"), ("up", "un"), ("ep", "en"), ("np", "nn")]
        .into_iter()
        .find_map(|(p, n)| Some((caps.name(p)?, caps.name(n)?)))?;
    let kind = parse_prefix(p.as_str())?;
    let index = n.as_str().parse::<u32>().ok()?;
    Some(Tag::new(kind, index))
}

/// Comme `parse`, avec les préfixes anglais : vrai en second si le préfixe est
/// un alias (forme restaurée avec réserve).
fn parse_tolerant(caps: &Captures<'_>) -> Option<(Tag, bool)> {
    let (p, n) = [("bp", "bn"), ("up", "un"), ("ep", "en"), ("np", "nn")]
        .into_iter()
        .find_map(|(p, n)| Some((caps.name(p)?, caps.name(n)?)))?;
    let (kind, alias) = parse_any_prefix(p.as_str())?;
    let index = n.as_str().parse::<u32>().ok()?;
    Some((Tag::new(kind, index), alias))
}

/// Préfixe écrit par l'IA, mis à la forme des préfixes de balise : accents
/// ôtés, espaces et tirets changés en soulignés, majuscules.
fn clean_prefix(prefix: &str) -> String {
    let cleaned: String = prefix.chars().filter(|c| *c != '\\').collect();
    let folded = normalize::fold(&cleaned).text;
    let mut out = String::with_capacity(folded.len());
    for c in folded.chars() {
        let c = if c == ' ' || c == '-' { '_' } else { c };
        if c == '_' && (out.is_empty() || out.ends_with('_')) {
            continue;
        }
        out.push(c.to_ascii_uppercase());
    }
    while out.ends_with('_') {
        out.pop();
    }
    out
}

/// `Prénom`, `date naiss`, `DATE\_NAISS`, `societe` → type correspondant.
pub(crate) fn parse_prefix(prefix: &str) -> Option<EntityKind> {
    EntityKind::from_prefix(&clean_prefix(prefix))
}

/// Préfixe français ou alias anglais ; vrai en second pour un alias.
pub(crate) fn parse_any_prefix(prefix: &str) -> Option<(EntityKind, bool)> {
    let cleaned = clean_prefix(prefix);
    if let Some(kind) = EntityKind::from_prefix(&cleaned) {
        return Some((kind, false));
    }
    EntityKind::ALL
        .iter()
        .copied()
        .find(|k| english_aliases(*k).contains(&cleaned.as_str()))
        .map(|k| (k, true))
}

/// Préfixes anglais qu'une IA met à la place du préfixe français en traduisant
/// la balise (`[PERSON_1]` pour `[PERSONNE_1]`). Un préfixe anglais identique
/// au français (`EMAIL`, `IBAN`, `DATE`, `AGE`) n'y figure pas : c'est la forme
/// exacte. La correspondance est exhaustive : un type ajouté à `EntityKind`
/// doit y recevoir ses alias (éventuellement aucun).
pub(crate) fn english_aliases(kind: EntityKind) -> &'static [&'static str] {
    match kind {
        EntityKind::Personne => &["PERSON", "INDIVIDUAL"],
        EntityKind::Nom => &["NAME", "LAST_NAME", "LASTNAME", "SURNAME", "FAMILY_NAME"],
        EntityKind::Prenom => &["FIRST_NAME", "FIRSTNAME", "GIVEN_NAME", "FORENAME"],
        EntityKind::Societe => &["COMPANY", "ORGANIZATION", "ORGANISATION", "ORG", "BUSINESS"],
        EntityKind::Lieu => &["PLACE", "LOCATION", "CITY", "TOWN"],
        EntityKind::Adresse => &["ADDRESS"],
        EntityKind::Email => &["E_MAIL", "MAIL"],
        EntityKind::Tel => &["PHONE", "TELEPHONE", "PHONE_NUMBER"],
        EntityKind::Iban => &["BANK_ACCOUNT"],
        EntityKind::Nir => &["SSN", "SOCIAL_SECURITY_NUMBER"],
        EntityKind::Siret | EntityKind::Ridet | EntityKind::Ip => &[],
        EntityKind::Cb => &["CARD", "CREDIT_CARD", "CARD_NUMBER"],
        EntityKind::Url => &["LINK", "WEBSITE"],
        EntityKind::DateNaiss => &["BIRTH_DATE", "BIRTHDATE", "DATE_OF_BIRTH", "DOB"],
        EntityKind::Date | EntityKind::Age | EntityKind::Opinion | EntityKind::Religion => &[],
        EntityKind::Fonction => &["JOB", "JOB_TITLE", "POSITION", "ROLE", "OCCUPATION"],
        EntityKind::Montant => &["AMOUNT"],
        EntityKind::Matricule => &["EMPLOYEE_ID", "EMPLOYEE_NUMBER", "STAFF_NUMBER"],
        EntityKind::Plaque => &["LICENSE_PLATE", "LICENCE_PLATE", "NUMBER_PLATE"],
        EntityKind::Identifiant => &["IDENTIFIER", "ID"],
        EntityKind::Autre => &["OTHER"],
        EntityKind::Sante => &["HEALTH", "MEDICAL"],
        EntityKind::Syndicat => &["TRADE_UNION", "UNION"],
        EntityKind::Orientation => &["SEXUAL_ORIENTATION"],
        EntityKind::Origine => &["ORIGIN", "ETHNICITY", "ETHNIC_ORIGIN"],
        EntityKind::Genetique => &["GENETIC", "GENETICS"],
        EntityKind::Biometrie => &["BIOMETRIC", "BIOMETRICS"],
        EntityKind::Judiciaire => &["CRIMINAL_RECORD", "CRIMINAL", "JUDICIAL"],
        EntityKind::Evenement => &["EVENT"],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn regexes_compile() {
        assert!(TEXT_RE.is_some());
        assert!(URI_RE.is_some());
    }

    #[test]
    fn prefixes() {
        assert_eq!(parse_prefix("Prénom"), Some(EntityKind::Prenom));
        assert_eq!(parse_prefix("PRE\u{301}NOM"), Some(EntityKind::Prenom));
        assert_eq!(parse_prefix("date naiss"), Some(EntityKind::DateNaiss));
        assert_eq!(parse_prefix("DATE\\_NAISS"), Some(EntityKind::DateNaiss));
        assert_eq!(parse_prefix("Date-Naiss"), Some(EntityKind::DateNaiss));
        assert_eq!(parse_prefix("NOTE"), None);
        // Types ajoutés en V2, écrits avec ou sans accents par l'IA.
        assert_eq!(parse_prefix("SANTÉ"), Some(EntityKind::Sante));
        assert_eq!(parse_prefix("Événement"), Some(EntityKind::Evenement));
        assert_eq!(parse_prefix("génétique"), Some(EntityKind::Genetique));
        assert_eq!(parse_prefix("BIOMÉTRIE"), Some(EntityKind::Biometrie));
        for kind in EntityKind::ALL {
            assert_eq!(parse_prefix(kind.prefix()), Some(*kind), "{kind:?}");
        }
    }

    fn one(text: &str, uri: bool) -> Option<(Tag, &str)> {
        let found = find_tags(text, uri);
        let f = found.first()?;
        Some((f.tag, &text[f.range.clone()]))
    }

    #[test]
    fn tolerant_bracket_forms() {
        let p1 = Tag::new(EntityKind::Personne, 1);
        for form in [
            "[PERSONNE_1]",
            "[personne_1]",
            "[Personne 1]",
            "[PERSONNE-1]",
            "[PERSONNE\\_1]",
            "\\[PERSONNE_1\\]",
            "【PERSONNE_1】",
            "［PERSONNE_1］",
            "[ PERSONNE_1 ]",
        ] {
            assert_eq!(one(form, false), Some((p1, form)), "{form}");
        }
        assert_eq!(
            one("[PRÉNOM_1]", false).map(|t| t.0),
            Some(Tag::new(EntityKind::Prenom, 1))
        );
        assert_eq!(
            one("[SOCIÉTÉ_2]", false).map(|t| t.0),
            Some(Tag::new(EntityKind::Societe, 2))
        );
        assert_eq!(
            one("[DATE NAISS 3]", false).map(|t| t.0),
            Some(Tag::new(EntityKind::DateNaiss, 3))
        );
        assert_eq!(
            one("**[SOCIETE_1]**", false),
            Some((Tag::new(EntityKind::Societe, 1), "[SOCIETE_1]"))
        );
    }

    #[test]
    fn uri_forms() {
        assert_eq!(
            one("écrire à EMAIL_1@anon.invalid.", false),
            Some((Tag::new(EntityKind::Email, 1), "EMAIL_1@anon.invalid"))
        );
        assert_eq!(
            one("voir https://anon.invalid/URL_2 ici", false),
            Some((Tag::new(EntityKind::Url, 2), "https://anon.invalid/URL_2"))
        );
        assert_eq!(one("PERSONNE_1", false), None);
        assert_eq!(
            one("https://example.com/?q=PERSONNE_1", true),
            Some((Tag::new(EntityKind::Personne, 1), "PERSONNE_1"))
        );
    }

    fn restorable(text: &str) -> Vec<(&str, Vec<Tag>, bool)> {
        find_restorable(text, false)
            .into_iter()
            .map(|f| {
                let tags = f.items.iter().map(|(_, t)| *t).collect();
                (&text[f.range], tags, f.reserved)
            })
            .collect()
    }

    #[test]
    fn restore_regexes_compile() {
        assert!(RESTORE_TEXT_RE.is_some());
        assert!(RESTORE_URI_RE.is_some());
        assert!(ITEM_RE.is_some());
    }

    #[test]
    fn english_aliases_are_reserved() {
        let p = |i| Tag::new(EntityKind::Personne, i);
        assert_eq!(
            restorable("[PERSON_1]"),
            vec![("[PERSON_1]", vec![p(1)], true)]
        );
        assert_eq!(
            restorable("**[Company 2]**").first().map(|f| f.1.clone()),
            Some(vec![Tag::new(EntityKind::Societe, 2)])
        );
        assert_eq!(
            restorable("[DATE_OF_BIRTH_3]").first().map(|f| f.1.clone()),
            Some(vec![Tag::new(EntityKind::DateNaiss, 3)])
        );
        assert_eq!(
            restorable("[first name 4]").first().map(|f| f.1.clone()),
            Some(vec![Tag::new(EntityKind::Prenom, 4)])
        );
        // Préfixe français, même altéré : forme exacte, pas de réserve.
        assert_eq!(restorable("[EMAIL_1]").first().map(|f| f.2), Some(false));
        assert_eq!(restorable("[Personne 1]").first().map(|f| f.2), Some(false));
        // Ni la protection des balises par `Replacer`, ni `first_tag` ne
        // reconnaissent un alias.
        assert!(find_tags("[PERSON_1]", false).is_empty());
        assert_eq!(first_tag("[PERSON_1]"), None);
    }

    #[test]
    fn lists_in_one_bracket() {
        let p = |i| Tag::new(EntityKind::Personne, i);
        let s = |i| Tag::new(EntityKind::Societe, i);
        for (text, tags) in [
            ("[PERSONNE_1, PERSONNE_2]", vec![p(1), p(2)]),
            ("[PERSONNE_1 et PERSONNE_2]", vec![p(1), p(2)]),
            ("[ PERSONNE_1 ; SOCIETE_2 ]", vec![p(1), s(2)]),
            ("[PERSON_1 and COMPANY_2]", vec![p(1), s(2)]),
            (
                "[PERSONNE_1, PERSONNE_2 et PERSONNE_3]",
                vec![p(1), p(2), p(3)],
            ),
            ("\\[PERSONNE\\_1, PERSONNE\\_2\\]", vec![p(1), p(2)]),
        ] {
            assert_eq!(restorable(text), vec![(text, tags, true)], "{text}");
        }
        // Une balise de type inconnu : la liste n'est pas retenue.
        assert!(restorable("[PERSONNE_1, NOTE_2]").is_empty());
        assert!(restorable("[voir 1, 2 et 3]").is_empty());
    }

    #[test]
    fn bare_form_outside_uris() {
        let p1 = Tag::new(EntityKind::Personne, 1);
        assert_eq!(
            restorable("| PERSONNE_1 |"),
            vec![("PERSONNE_1", vec![p1], true)]
        );
        assert_eq!(
            restorable("voir PERSONNE\\_1.").first().map(|f| f.0),
            Some("PERSONNE\\_1")
        );
        for text in [
            "XPERSONNE_1",
            "PERSONNE_1x",
            "personne_1",
            "a_PERSONNE_1",
            "PERSONNE_1_b",
            "PERSON_1",
            "COVID_19",
        ] {
            assert!(restorable(text).is_empty(), "{text}");
        }
        // Dans une URI, la forme nue est la forme exacte écrite par `Replacer`,
        // jamais un alias anglais.
        assert_eq!(
            find_restorable("https://example.com/?q=PERSONNE_1", true)
                .first()
                .map(|f| f.reserved),
            Some(false)
        );
        assert!(find_restorable("https://example.com/?id_1=x&person_2=y", true).is_empty());
    }

    #[test]
    fn aliases_are_distinct_and_never_a_french_prefix() {
        let mut seen = std::collections::HashSet::new();
        for kind in EntityKind::ALL {
            for alias in english_aliases(*kind) {
                assert!(seen.insert(*alias), "alias en double : {alias}");
                assert_eq!(EntityKind::from_prefix(alias), None, "{alias}");
                assert_eq!(clean_prefix(alias), *alias, "{alias} mal formé");
                assert_eq!(parse_any_prefix(alias), Some((*kind, true)), "{alias}");
            }
        }
        assert_eq!(
            parse_any_prefix("PERSON"),
            Some((EntityKind::Personne, true))
        );
        assert_eq!(
            parse_any_prefix("Personne"),
            Some((EntityKind::Personne, false))
        );
        assert_eq!(parse_any_prefix("NOTE"), None);
    }

    #[test]
    fn not_tags() {
        assert!(find_tags("[1] [NOTE_1] [PERSONNE] [PERSONNE_]", false).is_empty());
    }

    #[test]
    fn first_tag_of_a_pasted_answer() {
        assert_eq!(
            first_tag("Bonjour [Personne 1], voici [LIEU_2]."),
            Some(Tag::new(EntityKind::Personne, 1))
        );
        assert_eq!(
            first_tag("Écrire à EMAIL_3@anon.invalid"),
            Some(Tag::new(EntityKind::Email, 3))
        );
        // Ni une note entre crochets, ni la forme nue hors d'une URI.
        assert_eq!(first_tag("Voir [1] et [NOTE_1], PERSONNE_1."), None);
        assert_eq!(first_tag(""), None);
    }
}
