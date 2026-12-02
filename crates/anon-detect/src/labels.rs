//! Identifiants repérés par leur libellé dans le texte libre : « N° CAFAT »,
//! « n° de client », « Contrat n° », « numéro de passeport », « n° RPPS »…
//! (type `Identifiant`), pseudonyme en ligne après un nom de réseau
//! (« Instagram : @pseudo », type `Identifiant`), coordonnées GPS décimales ou
//! en degrés, minutes et secondes (type `Adresse`).
//!
//! Les coordonnées GPS sont des adresses : à quatre décimales près (une dizaine
//! de mètres), elles désignent un logement ou un lieu de rendez-vous aussi
//! sûrement qu'une adresse postale. Le type `Lieu` (une commune, un
//! quasi-identifiant repéré seulement en profil « Renforcé ») serait trop
//! faible : une coordonnée doit être masquée dans les deux profils.
//!
//! Le matricule et le numéro de dossier restent des matricules (`quasi.rs`).

use std::sync::LazyLock;

use anon_core::EntityKind;
use regex::Regex;

use crate::rules::{GLUE, Out, Re, char_after, char_before, is_word, pat, push, re, right_ok};

/// Confiance d'un identifiant introduit par son libellé.
const CONF_LABELED_ID: f32 = 0.85;
/// Confiance d'un pseudonyme introduit par un nom de réseau.
const CONF_PSEUDO: f32 = 0.85;
/// Confiance d'une coordonnée GPS.
const CONF_GPS: f32 = 0.85;

/// Caractères alphanumériques minimaux d'un identifiant : « facture n° 12 »,
/// « n° 3 de la liste » ne sont pas des identifiants.
const MIN_ID_CHARS: usize = 4;
/// Caractères maximaux d'un identifiant.
const MAX_ID_CHARS: usize = 24;
/// Chiffres minimaux d'un identifiant (« client n° ABCD » n'en est pas un).
const MIN_ID_DIGITS: usize = 2;
/// Longueur minimale d'un pseudonyme, `@` non compris.
const MIN_PSEUDO_CHARS: usize = 2;
/// Décimales minimales d'une coordonnée GPS décimale (quatre décimales :
/// une dizaine de mètres). En deçà, deux nombres décimaux séparés par une
/// virgule ne sont pas des coordonnées.
const MIN_GPS_DECIMALS: usize = 4;
/// Bornes d'une latitude et d'une longitude, en degrés.
const MAX_LATITUDE: f64 = 90.0;
const MAX_LONGITUDE: f64 = 180.0;
/// Minutes et secondes d'arc : strictement moins de 60.
const MAX_ARC_SUBUNIT: f64 = 60.0;

/// « n° », « no », « numéro », « num. ».
const NUM_WORD: &str = r"(?:n[°º]\.?|no\b\.?|num[ée]ro|num\.)";
/// Libellés d'un identifiant (casse ignorée).
const ID_LABEL: &str = r"(?:cafat|client|contrat|facture|commande|passeport|carte<S>+(?:nationale<S>+)?d['’]<S>*identit[ée]|cni|permis(?:<S>+de<S>+conduire)?|rpps|adeli|rid)";
/// Fin d'un libellé : espaces, deux-points, signe égal, dièse.
const LABEL_END: &str = r"[ \x{a0}\x{202f}]*[:=#]?[ \x{a0}\x{202f}]*";
/// Valeur : lettres et chiffres, tirets, barres obliques, points ou soulignés
/// internes.
const ID_VALUE: &str = r"(?P<v>[A-Za-z0-9](?:[A-Za-z0-9\-/._]*[A-Za-z0-9])?)";

re!(
    LABELED_ID,
    &format!(
        r"(?i)(?:\b{NUM_WORD}<S>*(?:(?:de|du)<S>+|d['’]<S>*)?(?:la<S>+)?{ID_LABEL}\b|\b{ID_LABEL}<S>*{NUM_WORD}|\bnum[ée]ro<S>+fiscal(?:<S>*\(<S>*rid<S>*\))?|(?-i:\b(?:CAFAT|RPPS|ADELI|CNI|RID)\b)){LABEL_END}{ID_VALUE}"
    )
);

/// Réseaux sociaux (casse ignorée), et « X » en capitale seule.
const NETWORK: &str = r"(?:\b(?i:instagram|insta|facebook|tiktok|twitter|snapchat|threads|mastodon|bluesky|youtube|linkedin|telegram|discord|twitch|pinterest)\b|\bX\b)";
re!(
    PSEUDO,
    &format!(
        r"{NETWORK}<S>*(?:[:\-–—(]<S>*)?(?P<at>@)(?P<v>[A-Za-z0-9_](?:[A-Za-z0-9_.]*[A-Za-z0-9_])?)"
    )
);

re!(
    GPS_DOT,
    r"(?P<lat>[-+−]?\d{1,2}\.(?P<d1>\d+))<S>*°?<S>*(?P<h1>[NS])?<S>*[,;/]<S>*(?P<lon>[-+−]?\d{1,3}\.(?P<d2>\d+))<S>*°?(?:<S>*(?P<h2>[EWO])\b)?"
);
re!(
    GPS_COMMA,
    r"(?P<lat>[-+−]?\d{1,2},(?P<d1>\d+))<S>*°?<S>*(?P<h1>[NS])?<S>*[;/]<S>*(?P<lon>[-+−]?\d{1,3},(?P<d2>\d+))<S>*°?(?:<S>*(?P<h2>[EWO])\b)?"
);
/// Degrés, minutes, secondes : `22°16'33"S 166°27'29"E` ; hémisphère avant
/// ou après chaque coordonnée.
const DMS_LAT: &str = r#"(?:(?P<p1>[NS])<S>*)?(?P<a1>\d{1,2})<S>*°<S>*(?P<b1>\d{1,2})<S>*['′’](?:<S>*(?P<c1>\d{1,2}(?:[.,]\d+)?)<S>*(?:''|’’|"|″|”))?(?:<S>*(?P<s1>[NS])\b)?"#;
const DMS_LON: &str = r#"(?:(?P<p2>[EWO])<S>*)?(?P<a2>\d{1,3})<S>*°<S>*(?P<b2>\d{1,2})<S>*['′’](?:<S>*(?P<c2>\d{1,2}(?:[.,]\d+)?)<S>*(?:''|’’|"|″|”))?(?:<S>*(?P<s2>[EWO])\b)?"#;
re!(GPS_DMS, &format!(r"{DMS_LAT}<S>*[,;/]?<S>*{DMS_LON}"));

/// Identifiants introduits par leur libellé, et pseudonymes après un nom de
/// réseau (type `Identifiant`).
pub(crate) fn identifiants(text: &str, out: &mut Out) {
    labeled(text, out);
    pseudo(text, out);
}

fn labeled(text: &str, out: &mut Out) {
    let Some(re) = LazyLock::force(&LABELED_ID).as_ref() else {
        return;
    };
    for caps in re.captures_iter(text) {
        let Some(v) = caps.name("v") else {
            continue;
        };
        let value = v.as_str();
        let alnum = value.chars().filter(char::is_ascii_alphanumeric).count();
        let digits = value.chars().filter(char::is_ascii_digit).count();
        if (MIN_ID_CHARS..=MAX_ID_CHARS).contains(&alnum)
            && digits >= MIN_ID_DIGITS
            && right_ok(text, v.end(), GLUE)
        {
            push(
                out,
                text,
                EntityKind::Identifiant,
                v.start(),
                v.end(),
                CONF_LABELED_ID,
            );
        }
    }
}

fn pseudo(text: &str, out: &mut Out) {
    let Some(re) = LazyLock::force(&PSEUDO).as_ref() else {
        return;
    };
    for caps in re.captures_iter(text) {
        let (Some(at), Some(v)) = (caps.name("at"), caps.name("v")) else {
            continue;
        };
        // `@nom@instance` (Mastodon) ou adresse : pas un pseudonyme seul.
        let glued = char_after(text, v.end()).is_some_and(|c| is_word(c) || c == '@')
            || char_before(text, at.start()).is_some_and(is_word);
        if !glued && v.as_str().chars().count() >= MIN_PSEUDO_CHARS {
            push(
                out,
                text,
                EntityKind::Identifiant,
                at.start(),
                v.end(),
                CONF_PSEUDO,
            );
        }
    }
}

/// Nombre décimal écrit avec un point ou une virgule, signe moins typographique
/// compris.
fn parse_decimal(s: &str) -> Option<f64> {
    s.replace('−', "-").replace(',', ".").parse().ok()
}

/// Coordonnées GPS (type `Adresse`) : décimales, ou degrés, minutes, secondes.
pub(crate) fn gps(text: &str, out: &mut Out) {
    for re in [&GPS_DOT, &GPS_COMMA] {
        let Some(re) = LazyLock::force(re).as_ref() else {
            continue;
        };
        for caps in re.captures_iter(text) {
            let (Some(whole), Some(lat), Some(lon), Some(d1), Some(d2)) = (
                caps.get(0),
                caps.name("lat"),
                caps.name("lon"),
                caps.name("d1"),
                caps.name("d2"),
            ) else {
                continue;
            };
            let (Some(y), Some(x)) = (parse_decimal(lat.as_str()), parse_decimal(lon.as_str()))
            else {
                continue;
            };
            let precise =
                d1.as_str().len() >= MIN_GPS_DECIMALS && d2.as_str().len() >= MIN_GPS_DECIMALS;
            let left = char_before(text, whole.start())
                .is_none_or(|c| !(is_word(c) || matches!(c, '.' | ',' | '-' | '+')));
            if precise
                && left
                && y.abs() <= MAX_LATITUDE
                && x.abs() <= MAX_LONGITUDE
                && right_ok(text, whole.end(), GLUE)
            {
                push(
                    out,
                    text,
                    EntityKind::Adresse,
                    whole.start(),
                    whole.end(),
                    CONF_GPS,
                );
            }
        }
    }
    let Some(re) = LazyLock::force(&GPS_DMS).as_ref() else {
        return;
    };
    for caps in re.captures_iter(text) {
        let Some(whole) = caps.get(0) else {
            continue;
        };
        let hemispheres = (caps.name("p1").is_some() || caps.name("s1").is_some())
            && (caps.name("p2").is_some() || caps.name("s2").is_some());
        let number = |name: &str| caps.name(name).and_then(|m| parse_decimal(m.as_str()));
        let within = |deg: &str, min: &str, sec: &str, max: f64| {
            number(deg).is_some_and(|d| d <= max)
                && number(min).is_some_and(|m| m < MAX_ARC_SUBUNIT)
                && number(sec).is_none_or(|s| s < MAX_ARC_SUBUNIT)
        };
        let left = char_before(text, whole.start()).is_none_or(|c| !is_word(c));
        if hemispheres
            && left
            && within("a1", "b1", "c1", MAX_LATITUDE)
            && within("a2", "b2", "c2", MAX_LONGITUDE)
            && right_ok(text, whole.end(), &[])
        {
            push(
                out,
                text,
                EntityKind::Adresse,
                whole.start(),
                whole.end(),
                CONF_GPS,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(text: &str, f: fn(&str, &mut Out)) -> Vec<(EntityKind, String)> {
        let mut out = Vec::new();
        f(text, &mut out);
        out.iter()
            .map(|d| (d.kind, text[d.start..d.end].to_string()))
            .collect()
    }

    fn ids(text: &str) -> Vec<String> {
        found(text, identifiants)
            .into_iter()
            .map(|(_, v)| v)
            .collect()
    }

    fn coords(text: &str) -> Vec<String> {
        found(text, gps)
            .into_iter()
            .inspect(|(k, _)| assert_eq!(*k, EntityKind::Adresse))
            .map(|(_, v)| v)
            .collect()
    }

    #[test]
    fn regexes_compile() {
        for re in [&LABELED_ID, &PSEUDO, &GPS_DOT, &GPS_COMMA, &GPS_DMS] {
            assert!(LazyLock::force(re).is_some());
        }
    }

    #[test]
    fn each_label_and_its_forms() {
        for (text, value) in [
            ("N° CAFAT : 1234567", "1234567"),
            ("n° cafat 1234567", "1234567"),
            ("CAFAT : 1234567", "1234567"),
            ("N° de client : CL-2026-0042", "CL-2026-0042"),
            ("no client 884512", "884512"),
            ("numéro de client 884512", "884512"),
            ("num. client 884512", "884512"),
            ("Client n° 884512", "884512"),
            ("Contrat n° CT-88412", "CT-88412"),
            ("numéro de contrat CT-88412", "CT-88412"),
            ("facture n° FA-2026-1187 du 3 mars", "FA-2026-1187"),
            ("n° de facture : 2026/1187", "2026/1187"),
            ("numéro de commande 45-7781.", "45-7781"),
            ("Commande no. 457781", "457781"),
            ("Passeport n° 23AB45678", "23AB45678"),
            ("numéro de passeport : 23AB45678", "23AB45678"),
            ("n° de carte d'identité X4RT8PFW4", "X4RT8PFW4"),
            (
                "numéro de carte nationale d’identité 880692310285",
                "880692310285",
            ),
            ("CNI n° X4RT8PFW4", "X4RT8PFW4"),
            ("n° CNI : 880692310285", "880692310285"),
            ("permis de conduire n° 15AA12345", "15AA12345"),
            ("n° de permis de conduire : 15AA12345", "15AA12345"),
            ("numéro de permis 15AA12345", "15AA12345"),
            ("n° RPPS 10101234567", "10101234567"),
            ("RPPS : 10101234567", "10101234567"),
            ("n° ADELI 751234567", "751234567"),
            ("numéro fiscal (RID) : 0123456", "0123456"),
            ("numéro fiscal 0123456", "0123456"),
            ("n° RID 0123456", "0123456"),
        ] {
            assert_eq!(ids(text), vec![value.to_string()], "{text}");
        }
    }

    #[test]
    fn traps_are_not_identifiers() {
        for text in [
            "réf. 12",
            "voir le n° 3 de la liste",
            "facture n° 12",
            "client n° ABCD",
            "à 10 h 30",
            "page 4",
            "n° 2026-118",
            "le client numéro un",
            "contrat de travail",
            "Nous n'avons pas de client 1234",
            "rid 1234567",
            "la CAFATX 1234567",
        ] {
            assert!(ids(text).is_empty(), "{text} -> {:?}", ids(text));
        }
    }

    #[test]
    fn pseudonyms_after_a_network_name() {
        for (text, value) in [
            ("Instagram : @vaimiti.danse", "@vaimiti.danse"),
            ("sur X @kalo_nc.", "@kalo_nc"),
            ("TikTok (@hina_98)", "@hina_98"),
            ("Facebook - @Lagon.Bleu", "@Lagon.Bleu"),
        ] {
            assert_eq!(ids(text), vec![value.to_string()], "{text}");
        }
        for text in [
            "écrire à jean@example.com",
            "Instagram : @a",
            "x @kalo",
            "@kalo sans réseau",
            "Mastodon : @kalo@pouet.example.org",
        ] {
            assert!(ids(text).is_empty(), "{text} -> {:?}", ids(text));
        }
    }

    #[test]
    fn gps_coordinates() {
        for (text, value) in [
            ("GPS : -22.2758, 166.4580.", "-22.2758, 166.4580"),
            ("(-22.27581;166.45802)", "-22.27581;166.45802"),
            ("22.2758° S, 166.4580° E", "22.2758° S, 166.4580° E"),
            ("−22,2758 ; 166,4580", "−22,2758 ; 166,4580"),
            ("22°16'33\"S 166°27'29\"E", "22°16'33\"S 166°27'29\"E"),
            (
                "S 22° 16′ 33″, E 166° 27′ 29″",
                "S 22° 16′ 33″, E 166° 27′ 29″",
            ),
            ("22°16'S, 166°27'E", "22°16'S, 166°27'E"),
        ] {
            assert_eq!(coords(text), vec![value.to_string()], "{text}");
        }
        for text in [
            "1.25, 3.50",
            "Version 1.2.3.4, 5.6",
            "-122.2758, 166.4580",
            "22.2758, 266.4580",
            "22°76'33\"S 166°27'29\"E",
            "22°16'33\" 166°27'29\"",
            "12,5 ; 13,75",
            "le 22.12.2026, 10.30",
        ] {
            assert!(coords(text).is_empty(), "{text} -> {:?}", coords(text));
        }
    }
}
