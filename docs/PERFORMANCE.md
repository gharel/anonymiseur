# Performance sur de gros fichiers

Mesures du 3 décembre 2026 (lot 11 du plan d'amélioration), avec le moteur tel qu'il est livré (`moteur::build`), compilé en `--release`.

## Comment mesurer

```powershell
. .\tools\dev-env.ps1
.\tools\perf.ps1 -Dossier $env:TEMP\anonymiseur-perf          # édition complète
.\tools\perf.ps1 -Dossier $env:TEMP\anonymiseur-perf -Lite    # édition Lite
.\tools\perf.ps1 -Dossier $env:TEMP\anonymiseur-perf -SansGenerer -SansClasseur -Lignes 2500,5000
```

`-SansClasseur` saute le classeur de 100 000 lignes, qui demande aujourd'hui plusieurs heures (voir plus bas) ; `-Lignes` génère et mesure des classeurs plus petits.

Le banc d'essai est `app/examples/perf.rs`, sans dépendance nouvelle :

- `generer <dossier>` écrit trois fichiers fictifs (personnes inventées, adresses en `example.com`) hors du dépôt ; `--lignes N` n'écrit qu'un classeur de N lignes ;
- `mesurer <fichiers ou dossiers>` charge le moteur, analyse les fichiers comme un seul dossier (profil de l'application, `Renforce`), évalue le dossier (trois critères), puis enregistre chaque fichier en mémoire (remplacement, contrôle de fuite ; rien n'est écrit sur le disque, la clé n'est pas scellée).

`tools/perf.ps1` lance chaque mesure dans son propre processus et relève le pic de son ensemble de travail (`PeakWorkingSet64`), c'est-à-dire la mémoire maximale réellement occupée. Sous macOS, `/usr/bin/time -l` donne la même valeur (« maximum resident set size »).

| Fichier | Contenu |
|---|---|
| `perf-100-pages.pdf` | PDF texte de 100 pages A4, mis en page par le moteur de la fiche d'évaluation : paragraphes d'environ 300 caractères, chacun avec deux personnes, une ville, un numéro de dossier, un courriel, un téléphone et une date. |
| `perf-100000-lignes.xlsx` | Classeur d'une feuille, 100 000 lignes et 7 colonnes (Nom, Prénom, Courriel, Téléphone, Date de naissance, Commune, Montant), chaînes partagées comme Excel, paquet zip non compressé (29 Mo). |
| `perf-200-pages.docx` | Document Word de 2 400 paragraphes (environ 200 pages de 3 600 caractères), du même texte que le PDF. |

## Résultats

Machine : ordinateur portable Intel Core Ultra 9 285H (16 cœurs), 63 Go de mémoire, Windows 11 Famille. Exécutable compilé en `--release` (profil de livraison : LTO léger, une unité de compilation), CRT dynamique de développement. Chaque mesure a été faite deux fois, à quelques heures d'écart : les deux valeurs sont données quand elles diffèrent nettement, la machine variant d'un essai à l'autre (fréquence réduite à la chauffe).

### Édition complète (IA de noms active)

| Fichier | Valeurs trouvées | Analyse | Évaluation (3 critères) | Enregistrement | Mémoire maximale |
|---|---|---|---|---|---|
| PDF texte, 100 pages (0,5 Mo) | 3 015 | 27,5 à 38,4 s | 3,6 à 5,0 s | 6,3 à 8,8 s (7 237 remplacements) | 289 Mo |
| Word, 200 pages (0,1 Mo) | 5 303 | 55,7 à 60,5 s | 10,4 à 13,4 s | 2,8 à 3,9 s (14 400 remplacements) | 496 Mo |
| Classeur, 2 500 lignes (0,8 Mo) | 7 705 | 9,1 à 11,8 s | 15,0 à 21,5 s | 4,4 à 5,7 s | 282 Mo |
| Classeur, 5 000 lignes (1,5 Mo) | 14 851 | 42,4 à 55,1 s | 56,9 à 98,7 s | 18,2 à 25,2 s | 304 Mo |
| Classeur, 100 000 lignes (29 Mo) | | non terminée en 49 minutes (arrêtée) | | | |
| Dossier `exemples` (28 fichiers, 0,5 Mo) | 314 | 8,4 à 8,6 s | 0,1 s | 3,1 à 4,2 s | 506 Mo |
| PDF, Word et `exemples` ensemble (30 fichiers) | 7 914 | 108,1 à 120,8 s | 24,0 à 27,5 s | 14,6 à 16,6 s | 635 Mo |

Le moteur se charge en 0,4 à 0,8 s, modèles compris.

### Édition Lite (sans IA)

Mesurée une fois, après les corrections du contrôle de fuite.

| Fichier | Valeurs trouvées | Analyse | Évaluation (3 critères) | Enregistrement | Mémoire maximale |
|---|---|---|---|---|---|
| PDF texte, 100 pages | 2 923 | 1,8 s | 3,2 s | 4,5 s (6 587 remplacements) | 55 Mo |
| Word, 200 pages | 5 230 | 2,9 s | 11,9 s | 3,3 s (12 983 remplacements) | 56 Mo |
| Classeur, 2 500 lignes | 7 704 | 11,3 s | 14,6 s | 4,5 s | 57 Mo |
| Classeur, 5 000 lignes | 14 850 | 35,9 s | 62,5 s | 14,1 s | 78 Mo |
| Dossier `exemples` (28 fichiers) | 239 | 1,9 s | 0,0 s | 3,5 s | 193 Mo |
| PDF, Word et `exemples` ensemble | 7 745 | 17,6 s | 17,6 s | 19,8 s | 205 Mo |

Le moteur Lite se charge en moins de 0,1 s. Sans l'IA, l'analyse d'un PDF ou d'un document Word est 15 à 21 fois plus rapide (4 fois pour le dossier `exemples`) et la mémoire 5 à 9 fois plus faible ; celle d'un classeur ne change presque pas : l'IA de noms n'y est pas le poste principal, la gestion des valeurs de la session l'est (voir plus bas). Le dossier `exemples` monte à 193 Mo pour la lecture des images et des pages scannées (OCR).

## Ce qu'il faut en retenir

- **PDF et documents Word : acceptables.** Une à deux minutes pour 100 à 200 pages dans l'édition complète, sous 0,5 Go ; moins de 20 s et moins de 60 Mo dans l'édition Lite. L'analyse prend l'essentiel du temps, et dans l'analyse, l'IA de noms : 1,8 s sans elle contre 27,5 à 38,4 s avec, pour le PDF. La lecture du fichier est négligeable. La barre d'avancement avance fichier par fichier ; pour un seul gros fichier, elle reste longtemps immobile (amélioration possible : avancement par bloc).
- **Classeurs : le temps croît comme le carré du nombre de valeurs.** Doubler les lignes (2 500 puis 5 000) multiplie chaque étape par 3 à 6 selon l'essai (analyse : 3,6 et 6,1 ; évaluation : 2,6 et 6,6 ; enregistrement : 3,2 et 5,7), par 4 environ en moyenne, alors que le nombre de valeurs ne fait que doubler. Le classeur de 100 000 lignes n'a pas fini son analyse en 49 minutes ; à ce rythme, il faudrait plusieurs heures (de l'ordre de 5 h pour l'analyse seule si la croissance reste quadratique). La mémoire, elle, reste modeste (304 Mo pour 5 000 lignes).
  - Cause : chaque valeur ajoutée à la session cherche sa jumelle en parcourant toutes les valeurs déjà connues, en recalculant à chaque fois leur clé de comparaison (`anon_replace::session_ext`, `find_entity` et `next_index`, appelées par `intern` à chaque enregistrement : recomptage des candidats, valeurs des tableaux pour l'évaluation, `apply_selection`) ; s'y ajoutent des recherches linéaires d'un candidat par son numéro (`Analysis::candidate`, `position`) et d'une valeur par sa balise (`Session::entity`). 15 000 valeurs font ainsi plus de cent millions de comparaisons, chacune avec une normalisation de chaîne.
  - Correction proposée (lot suivant) : un index `(type, clé de comparaison) → valeur` et le dernier numéro de chaque type, tenus à jour par `intern` ; un index `numéro → position` dans l'analyse. Aucun changement de format (`.anonmap` inchangé), et un test de non-régression sur le classeur de 5 000 lignes (temps borné, résultats identiques).
  - En attendant, le README le dit : au-delà de quelques milliers de lignes, mieux vaut découper le classeur.
- **Deux refus à tort du contrôle de fuite, corrigés.** Le banc d'essai a fait apparaître deux fichiers refusés alors que rien ne fuyait (le contrôle bloquant a joué son rôle, mais l'utilisateur ne pouvait pas enregistrer) :
  - dans le classeur généré, 15 montants entiers sur 2 500 lignes : la valeur d'une cellule de texte d'un classeur à chaînes partagées (`<c t="s"><v>12</v></c>`, tous les classeurs d'Excel) est le rang de sa chaîne, pas un contenu ; les exemples du dépôt, en chaînes en ligne, ne le montraient pas ;
  - dans le dossier `exemples` analysé d'un bloc, le lieu « US » de `report-en.docx` (« +1 202 555 0143 (US) ») était trouvé dans les codes de langue (`w:eastAsia="en-US"`, `lang="en-US"`, `<dc:language>`) de tous les documents Word et PowerPoint.

  Les deux emplacements sont maintenant crédités comme les identifiants structurels (`crates/anon-engine/src/structure.rs`, tests `rang_de_chaine_partagee_n_est_pas_une_fuite` et `code_de_langue_n_est_pas_une_fuite`) ; une valeur restée dans le contenu bloque toujours le fichier. Après correction, toutes les mesures ci-dessus enregistrent sans échec.
- **OCR** : non mesuré ici (le PDF est un PDF texte). L'analyse annonce désormais la durée d'une lecture de plus de 20 pages scannées, mesurée sur les 3 premières, et Échap l'interrompt entre deux pages.

## Lecture des fichiers en parallèle

Le plan prévoyait de lire les fichiers d'un dossier sur plusieurs fils (`std::thread::scope`, au plus `min(4, cœurs)`), seulement si les mesures montraient un gain. La lecture parallèle a été écrite et mesurée : les fichiers étaient lus (et leurs images lues par OCR) sur quatre fils, la détection restait sur le fil appelant, fichier après fichier, pour que l'ordre des valeurs et des balises ne dépende pas du nombre de fils (un test comparait les deux). **Elle n'a pas été gardée** : le gain est faible, et il n'existe que là où l'attente est déjà courte.

| Mesure (édition complète) | 1 fil | 4 fils |
|---|---|---|
| Dossier `exemples` (28 fichiers, 0,5 Mo), analyse, trois essais alternés | 7,5 s · 11,8 s · 7,4 s | 6,7 s · 6,9 s · 6,9 s |
| PDF, Word et `exemples` (30 fichiers, 1,1 Mo), analyse | 108,1 s | 135,3 s |
| Mémoire maximale, dossier `exemples` | 503 Mo | 503 Mo |

- Sur le dossier `exemples`, le gain est d'environ 0,6 s sur 7,4 s (8 %), en écartant l'essai à 11,8 s.
- Sur les gros fichiers, il est nul : la lecture d'un PDF ou d'un document Word ne compte presque pas dans le temps d'analyse, que prend la détection (règles, dictionnaires, IA de noms). Or la détection doit rester sur un seul fil : l'ordre des balises en dépend, et l'IA de noms est un seul modèle derrière un verrou. L'essai à quatre fils de la deuxième ligne était plus lent, mais l'évaluation et l'enregistrement, que le nombre de fils ne touche pas, l'étaient aussi (41,3 s contre 27,5 s, 23,6 s contre 16,6 s) : c'est la machine (fréquence réduite à la chauffe), pas la lecture parallèle.
- Là où la lecture serait longue, l'OCR des pages scannées, le parallélisme n'apporte rien : Tesseract et Leptonica sont appelés sous un verrou global (`anon-pdf`, `ocr.rs`), une page à la fois, et la détection des visages aussi.

Le risque, lui, n'est pas nul : un fichier lu en avance reste en mémoire jusqu'à son tour de détection, et la lecture allant plus vite que la détection, c'est vite tout le dossier (il aurait fallu borner la file) ; l'annulation, elle, doit attendre la fin des lectures en cours. Pour 8 % sur des dossiers qui s'analysent déjà en quelques secondes, cela ne vaut pas la complexité. Ce qui a été gardé du travail : l'annulation par Échap vérifiée avant chaque image lue par OCR (et plus seulement entre deux fichiers), et l'estimation de durée d'une longue lecture par OCR.

Le vrai gain est ailleurs : dans le coût des tableurs (ci-dessus), qui croît comme le carré du nombre de valeurs. Paralléliser n'y changerait rien.
