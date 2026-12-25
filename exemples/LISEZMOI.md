# Jeu de fichiers d'exemple

DONNÉES FICTIVES — exemple de test

Tous les fichiers de ce dossier sont **entièrement fictifs** et générés par `tools/make_examples.py`
(`uv run --project tools python tools/make_examples.py`). Les emails sont en `example.com` ou `example.org`.
La vérité terrain lisible par les tests est dans `attendu.json` : toute valeur sensible d'un fichier y figure.

## Contenu

| Fichier | Ce qu'il permet de vérifier |
|---|---|
| `contrat-prestation.docx` | nom coupé entre deux mises en forme, en-tête, pied de page, commentaire, révision suivie, lien `mailto:`, propriétés |
| `fichier-clients.xlsx` | tableau Excel, téléphones et montants saisis en nombres, formule, commentaire de cellule, graphique, 2e feuille |
| `patients.xlsx` | évaluation des trois critères : tableau de patients où un groupe partage le même diagnostic et où trois lignes sont uniques |
| `presentation-projet.pptx` | diapositives, notes du présentateur, graphique, image contenant du texte |
| `facture.pdf` | PDF avec texte, métadonnées |
| `courrier-scanne.pdf`, `carte-visite.png` | images seules : aucun texte extractible, OCR nécessaire |
| `compte-rendu.odt`, `planning.ods`, `support.odp` | formats OpenDocument |
| `notes.txt`, `export.csv`, `brief.md` | texte brut, CSV à séparateur `;`, Markdown |
| `report-en.docx`, `informe-es.txt` | anglais et espagnol, téléphones internationaux |
| `compte-rendu-commission.docx` | évaluation des textes : une personne reste reconnaissable par sa fonction et sa commune (infirmière du dispensaire de Farino, 62 ans), une fonction dans une société nommée, une appartenance syndicale |
| `compte-rendu-conseil.txt` | fonction unique liée à son lieu (« maire de Païta » désigne une seule personne ; un comptable seul non), postes laissés visibles par défaut avec « Masquer pour l'IA », mot voisin à ne pas détecter (« la mairie ») |
| `courrier-arret-maladie.txt` | donnée de santé liée à une personne (arrêt maladie, suivi médical), arrêt de travail, mentions générales à ne pas détecter |
| `fiche-liaison-sociale.txt` | noms kanak, wallisiens et polynésiens après une civilité ou un prénom ; tribu (« Saint-Louis ») et lieu (« Wé ») qui ne sont pas des personnes |
| `releve-identifiants.txt` | identifiants reconnus par leur libellé (N° CAFAT, client, contrat, facture, commande, passeport, CNI, permis, RPPS, numéro fiscal), pseudonymes en ligne, coordonnées GPS ; référence, numéro de liste, page et heure à ne pas détecter |
| `reunion-equipe.srt`, `entretien-equipe.vtt` | transcriptions de visioconférence : numéros de séquence et horodatages ni détectés ni modifiés, nom du locuteur détecté (`Jean Dupont : …` ou `<v Marie-Claire de La Fontaine>`) |
| `fiche-contact.html` | page HTML : nom écrit en entités (`H&eacute;l&egrave;ne`), adresse en références numériques (`&#64;`), titre, auteur, attributs `alt` et `title`, lien `mailto:`, commentaire ; script et style jamais lus |
| `courrier-relance.rtf` | courrier RTF : nom écrit en échappements (`H\'e9l\'e8ne`, `\u239`), lien `mailto:` dans un champ, propriétés, pied de page |
| `reponse-ia-exemple.md` | réponse d'IA avec balises correctes, altérées, réécrites (restaurées avec réserve) et inventée |

Les mêmes sociétés et les mêmes sept personnes reviennent d'un fichier à l'autre : Jean Dupont (écrit aussi
`DUPONT Jean` et `J. Dupont`), Marie-Claire de La Fontaine, Hélène Kaloï, Martin Lefèvre, Pierre Garnier,
Anaïs Vaitiare, Olivier Nguyen.

## Scénario de test guidé

### 1. Anonymiser le contrat

1. Ouvrez l'application et déposez `contrat-prestation.docx`.
2. Vérifiez à l'écran que la liste des détections contient : les deux sociétés, les personnes, le RIDET, le
   SIRET, l'IBAN, les adresses (dont la boîte postale), les emails, les téléphones, les dates et les montants.
3. Contrôlez les emplacements difficiles : le nom « Jean Dupont » écrit en deux mises en forme (prénom en gras),
   l'en-tête, le pied de page, le commentaire de Hélène Kaloï, la révision suivie (Pierre Garnier supprimé,
   Olivier Nguyen inséré), le lien `mailto:` et les propriétés du document (auteur, société).
4. Contrôlez aussi que **ne sont pas détectés** : « Martinique », « pierre angulaire », « 1.2.3.4 » et
   « 123456789 ».
5. Validez, anonymisez, puis ouvrez le fichier produit : plus aucune valeur sensible ne doit y subsister, y compris
   dans le commentaire, la révision, le lien et les propriétés. Le contrôle de fuite doit passer sans alerte.

### 2. Cohérence des balises

Dans la même session, ajoutez `facture.pdf`, `notes.txt` et `brief.md`. Une même personne ou société doit
recevoir la même balise partout, y compris sous ses variantes (`Jean Dupont`, `DUPONT Jean`, `J. Dupont`).

### 3. Tableur

Déposez `fichier-clients.xlsx` : les colonnes Nom, Prénom, Email, Téléphone, Adresse, RIDET et Montant doivent être
reconnues. Vérifiez les téléphones saisis en nombres (par exemple `33612345678`), la formule (le nom dans le texte
entre guillemets), le commentaire de la cellule A2 et la feuille « Notes libres ». Le graphique doit survivre à
l'export. Aucun tableau croisé dynamique n'est fourni : Excel n'était pas pilotable par COM sur la machine de
génération.

### 4. Images et OCR

Déposez `courrier-scanne.pdf` et `carte-visite.png` : aucun texte n'est extractible, l'application doit passer par
l'OCR et proposer les valeurs (marquées `ocr: true` dans `attendu.json`). Dans `presentation-projet.pptx`, l'image de
la quatrième diapositive contient un contact (Olivier Nguyen) que seul l'OCR peut trouver ; les notes du
présentateur contiennent un nom et un téléphone.

### 5. Indices

Il n'y a pas de niveau de protection à choisir : chaque analyse cherche aussi les indices, qui n'identifient pas
seuls mais dont la combinaison le peut (dates, âges, fonctions, lieux, montants). Dans `contrat-prestation.docx`,
vérifiez à l'étape Vérifier la présence de « directrice financière », « 44 ans », « Païta », « 2 mars 2026 » et
« 31 500,00 EUR » : ils sont marqués `renforce` dans `attendu.json`. Avec l'objectif « Masquer pour l'IA »
(choisi d'office à l'accueil), un poste est repéré mais laissé visible : on le masque d'un clic dans le document.

### 6. Restauration

Après avoir anonymisé le contrat, collez `reponse-ia-exemple.md` dans la zone de restauration. Les balises
exactes sont remplacées par les vraies valeurs ; les formes altérées (`[Personne 1]`, `[PERSONNE\_1]`,
`**[SOCIETE_1]**`, `[personne_2]`) sont reconnues ; `[PERSONNE_99]` est signalée comme inconnue et reste intacte.
Les balises réécrites par l'IA (forme nue `PERSONNE_1` dans le tableau, `[PERSON_2]`, `[COMPANY_1]`, listes
`[PERSONNE_1, PERSONNE_2]`) sont restaurées avec réserve : surlignées à part et comptées dans une ligne de résumé.
Si votre numérotation diffère de celle du fichier (ordre de détection), adaptez les numéros avant de comparer.

### 7. Autres formats et langues

Déposez `compte-rendu.odt`, `planning.ods`, `support.odp` (auteur en métadonnée, notes du présentateur dans
l'ODP), `export.csv` (séparateur `;`), `report-en.docx` et `informe-es.txt` (téléphones et IBAN internationaux).

## Contrôle automatique

`cargo test -p anon-engine` rejoue ces fichiers contre `attendu.json`. Chaque nouveau cas piège doit recevoir son
fichier ici et son entrée dans `attendu.json`.
