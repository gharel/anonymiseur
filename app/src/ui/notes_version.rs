//! Notes de version, montrées par la fenêtre « Notes de version » (« À propos
//! d'Anonymiseur », palette). Écrites pour l'utilisateur : une phrase par
//! nouveauté, la plus importante d'abord, sans terme technique. À chaque
//! version publiée, ajouter son entrée en tête ; le détail reste dans
//! `CHANGELOG.md`.

/// Une version et ses nouveautés.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Note {
    pub version: &'static str,
    /// Date de publication, `AAAA-MM-JJ`.
    pub date: &'static str,
    pub changes: &'static [&'static str],
}

/// Versions montrées au plus, et nouveautés par version.
pub const NOTES_MAX: usize = 10;
pub const CHANGES_MAX: usize = 8;

/// Nouveauté telle qu'affichée : garde les guillemets collés à leur contenu en fin de ligne.
pub fn shown(text: &str) -> String {
    text.replace("« ", "«\u{a0}")
        .replace(" »", "\u{a0}»")
        .replace(" ;", "\u{a0};")
        .replace(" :", "\u{a0}:")
}

/// Versions, la plus récente d'abord.
pub const NOTES: &[Note] = &[
    Note {
        version: "2.6.1",
        date: "2026-12-27",
        changes: &[
            "Une fois les documents enregistrés, l’écran vous dit quoi faire ensuite : joindre les fichiers ou coller le texte dans votre IA.",
            "« À propos d’Anonymiseur » ne parle plus d’« édition complète » : il n’y en a qu’une.",
        ],
    },
    Note {
        version: "2.6.0",
        date: "2026-12-24",
        changes: &[
            "Après l’enregistrement, l’écran vous demande de copier le texte masqué au lieu d’annoncer qu’il l’est déjà : vous ne risquez plus de coller l’original dans l’IA.",
            "Le bilan donne le numéro et les vraies valeurs de chaque ligne en cause, à l’écran seulement, pour la retrouver dans votre fichier.",
            "Le bilan ne cite que les colonnes encore lisibles, et dit quand une correction supprime une valeur au lieu de la rendre moins précise.",
            "Dans le tableau des valeurs, la colonne « Extrait » est assez large pour juger une valeur ; « Respecter la casse » passe dans le menu « … » de chaque ligne.",
            "Dans une petite fenêtre, les barres se resserrent et l’image à masquer s’adapte à la hauteur disponible.",
            "Vous pouvez donner un nom au dossier au moment de l’envoi, pour retrouver sa clé dans « Mes clés ».",
            "Une phrase de passe proposée par l’outil s’appelle partout « phrase de passe » ; si l’ordinateur ne peut pas la retenir, elle s’affiche pour que vous la notiez.",
            "Les notes de version s’ouvrent depuis « À propos d’Anonymiseur ».",
        ],
    },
    Note {
        version: "2.5.0",
        date: "2026-12-23",
        changes: &[
            "Dans un classeur, les valeurs à décider d’une même colonne se règlent en une fois.",
            "Une longue analyse annonce le temps restant, et vous pouvez continuer sans l’IA qui repère les noms.",
            "Les classeurs avec beaucoup de texte libre s’analysent plus vite, et la barre d’avancement suit l’analyse d’un gros fichier.",
            "Le filtre « À décider » se combine avec « Masquées » ou « Visibles ».",
            "Un classeur n’est plus refusé à tort quand un montant ressemble à une année.",
            "L’édition Lite n’est plus proposée : seule l’édition complète est publiée.",
        ],
    },
    Note {
        version: "2.4.0",
        date: "2026-12-04",
        changes: &[
            "L’étape Vérifier s’ouvre sur le tableau, et un sélecteur passe du document au tableau.",
            "Un bouton « Confirmer » garde le choix proposé pour une valeur à décider.",
            "La recherche dans le document compte les résultats et passe de l’un à l’autre.",
            "Le bilan montre tous les changements d’une correction, groupés par type.",
            "« Suivante à décider » amène à la bonne ligne du tableau et la garde en évidence.",
        ],
    },
    Note {
        version: "2.3.0",
        date: "2026-12-04",
        changes: &[
            "La recherche fonctionne aussi dans « Ce que l’IA verra ».",
            "Le tableau se filtre par état : à décider, masquées, visibles.",
            "Le bilan montre les lignes d’un tableau qui restent reconnaissables.",
            "Le logiciel a une nouvelle icône : un document aux lignes caviardées.",
        ],
    },
    Note {
        version: "2.2.1",
        date: "2026-12-03",
        changes: &[
            "Les grands classeurs sont traités en quelques minutes.",
            "Le panneau « Mes clés de restauration » s’ouvre à sa place.",
        ],
    },
    Note {
        version: "2.2.0",
        date: "2026-12-03",
        changes: &[
            "« Mes clés de restauration » liste vos clés et leur date de fin de conservation.",
            "La bibliothèque de termes garde, chiffrées, vos listes de mots à toujours ou à ne jamais masquer.",
            "Les pages web, les documents RTF et les sous-titres sont pris en charge.",
            "La réponse restaurée s’enregistre en document Word ou OpenDocument mis en forme.",
            "Les tableaux gardent leur forme dans le texte copié pour l’IA.",
            "Les noms du Pacifique et davantage de numéros (client, contrat, passeport) sont reconnus.",
            "Toute l’interface s’agrandit ou se réduit avec Ctrl+plus et Ctrl+moins.",
            "Vous pouvez voir le texte exact avant de le copier pour l’IA.",
        ],
    },
    Note {
        version: "2.1.0",
        date: "2026-12-01",
        changes: &[
            "Pour rouvrir la clé, vous choisissez entre la retenir sur cet ordinateur et noter sa phrase de passe.",
            "Le bilan pose trois questions en mots simples et propose « Tout corriger ».",
            "« Ce que l’IA verra » montre le texte tel qu’il partira.",
            "Avec « Masquer pour l’IA », un poste (gérant, comptable) reste visible pour que la réponse garde son sens.",
            "Une même personne garde une seule balise quand « de » précède son nom.",
        ],
    },
    Note {
        version: "2.0.3",
        date: "2026-11-25",
        changes: &["Les composants du logiciel sont à jour, dont un correctif de sécurité."],
    },
    Note {
        version: "2.0.2",
        date: "2026-11-18",
        changes: &[
            "La réponse restaurée et la phrase de passe copiées restent hors de l’historique du presse-papiers.",
            "Une valeur masquée est aussi remplacée dans le nom du fichier produit.",
            "Un mot de passe trop facile à deviner est mieux repéré.",
            "Les fichiers joints et les formulaires cachés d’un PDF sont retirés du fichier produit.",
        ],
    },
];

/// Mois en toutes lettres.
const MONTHS: [&str; 12] = [
    "janvier",
    "février",
    "mars",
    "avril",
    "mai",
    "juin",
    "juillet",
    "août",
    "septembre",
    "octobre",
    "novembre",
    "décembre",
];

/// « 24 décembre 2026 », ou la date telle quelle si elle est mal formée.
pub fn long_date(date: &str) -> String {
    let parts: Vec<&str> = date.split('-').collect();
    if let [year, month, day] = parts.as_slice()
        && let Some(name) = month
            .parse::<usize>()
            .ok()
            .and_then(|m| MONTHS.get(m.checked_sub(1)?))
        && let Ok(day) = day.parse::<u32>()
    {
        let day = if day == 1 {
            "1er".to_owned()
        } else {
            day.to_string()
        };
        return format!("{day} {name} {year}");
    }
    date.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_note_is_the_version_of_the_app() {
        assert_eq!(
            NOTES[0].version,
            env!("CARGO_PKG_VERSION"),
            "ajoutez l'entrée de cette version en tête de NOTES"
        );
    }

    #[test]
    fn notes_are_dated_ordered_and_short() {
        assert!(NOTES.len() <= NOTES_MAX);
        let number = |v: &str| -> Vec<u32> { v.split('.').map(|n| n.parse().unwrap()).collect() };
        for pair in NOTES.windows(2) {
            assert!(number(pair[0].version) > number(pair[1].version));
            assert!(pair[0].date >= pair[1].date);
        }
        let changelog = include_str!("../../../CHANGELOG.md");
        for n in NOTES {
            assert!(!n.changes.is_empty() && n.changes.len() <= CHANGES_MAX);
            assert!(n.changes.iter().all(|c| c.ends_with('.')), "{}", n.version);
            // La même date que dans le journal des modifications.
            let title = format!("## [{}] - {}", n.version, n.date);
            assert!(changelog.contains(&title), "{title}");
        }
    }

    #[test]
    fn dates_are_written_out() {
        assert_eq!(long_date("2026-12-24"), "24 décembre 2026");
        assert_eq!(long_date("2026-08-01"), "1er août 2026");
        for wrong in ["2026-13-01", "2026-00-01", "hier"] {
            assert_eq!(long_date(wrong), wrong);
        }
    }
}
