# Réglages d'organisation

Une organisation peut fixer quelques réglages communs à tous ses postes avec un fichier facultatif, `anonymiseur-organisation.json`. Sans ce fichier, Anonymiseur fonctionne comme d'habitude.

**Ce n'est pas une frontière de sécurité.** Le fichier fixe des valeurs par défaut et des valeurs imposées pour une utilisation homogène. Quiconque peut modifier ou supprimer le fichier, ou lancer une autre copie de l'exécutable, change ces réglages. Pour imposer une règle, protégez le fichier par les droits du système (lecture seule pour les utilisateurs) et accompagnez-le d'une consigne écrite.

## Où le poser

L'application cherche le fichier au démarrage, dans cet ordre :

1. à côté de l'exécutable (`Anonymiseur.exe`, ou l'exécutable du paquet `.app`) ;
2. sinon dans le dossier de configuration de la machine :
   - Windows : `%ProgramData%\Anonymiseur\anonymiseur-organisation.json` ;
   - macOS : `/Library/Application Support/Anonymiseur/anonymiseur-organisation.json`.

Le premier fichier trouvé est le seul lu. L'application ne l'écrit jamais et ne se connecte à rien pour le lire.

## Format

Un objet JSON, encodé en UTF-8. Tous les champs sont facultatifs.

| Champ | Valeurs | Effet |
|---|---|---|
| `organisation` | texte, 200 caractères au plus | Nom repris dans la fiche d'évaluation. **Imposé.** |
| `destinataire` | `ia_grand_public`, `ia_organisation`, `partage_externe`, `publication` | Destinataire choisi à l'ouverture de l'application, à la place du dernier destinataire retenu. **Proposé** : l'utilisateur peut le changer. |
| `duree_conservation_mois` | `6`, `12` ou `24` | Durée de conservation proposée pour une nouvelle clé. **Proposé.** |
| `dossier_des_cles` | chemin d'un dossier | Dossier où les clés `.anonmap` sont enregistrées, et que liste « Mes clés de restauration ». **Imposé.** |
| `taille_de_groupe_minimale` | `3`, `5`, `10` ou `20` | Seuil de l'évaluation (critère d'isolement), « Nombre minimal de personnes pareilles » dans le Bilan. **Imposé** : le choix disparaît du Bilan. |
| `raccourcis_globaux` | `true` ou `false` | `false` désactive les raccourcis Ctrl+Alt+M et Ctrl+Alt+R du presse-papiers et empêche de les réactiver. `true` les laisse au choix de l'utilisateur. |
| `bibliotheque_commune` | chemin d'un fichier `.anonlib` | Bibliothèque de termes commune, ouverte en lecture seule : ses termes s'ajoutent aux listes de l'utilisateur à chaque analyse. Sa phrase de passe est saisie une fois dans le panneau « Bibliothèque de termes », puis rangée dans le trousseau du système. **Imposé.** |

Les valeurs imposées s'affichent avec la mention « Fixé par votre organisation ». La fenêtre « À propos d'Anonymiseur » liste tous les réglages lus.

### Exemple

```json
{
  "organisation": "Association Exemple",
  "destinataire": "ia_organisation",
  "duree_conservation_mois": 6,
  "dossier_des_cles": "D:\\Partage\\Anonymiseur\\Clés",
  "taille_de_groupe_minimale": 10,
  "raccourcis_globaux": false,
  "bibliotheque_commune": "D:\\Partage\\Anonymiseur\\Bibliothèque commune.anonlib"
}
```

Sous Windows, chaque barre oblique inverse d'un chemin s'écrit deux fois dans le JSON (`\\`) ; la barre oblique simple (`D:/Partage/Clés`) convient aussi.

## Fichier invalide

Un fichier illisible, qui n'est pas un JSON valide, qui contient un champ inconnu (une faute de frappe, par exemple) ou une valeur hors des choix ci-dessus est **ignoré en entier**. L'application démarre avec ses réglages habituels et affiche une notification : « Les réglages de votre organisation n'ont pas pu être lus : ils sont ignorés. » Elle n'en cite pas le contenu. Un fichier de plus de 64 Kio est aussi ignoré.

## Préparer la bibliothèque commune

1. Sur un poste, remplissez les listes « Toujours masquer » et « Ne jamais masquer », puis, dans le panneau « Bibliothèque de termes », choisissez « Exporter pour un collègue ».
2. Posez la copie exportée à l'emplacement indiqué par `bibliotheque_commune` (un partage en lecture seule convient : l'application ne l'écrit jamais).
3. Transmettez la phrase de passe affichée par un autre moyen que le fichier. Chaque utilisateur la saisit une fois.

Une bibliothèque commune contient des noms de clients ou de projets : c'est un jeu de données personnelles, à réserver aux personnes qui ont le droit de les connaître.
