# Performance sur de gros fichiers

Mesures du 3 décembre 2026, avec le moteur tel qu'il est livré (`moteur::build`), compilé en `--release` : d'abord au lot 11 du plan d'amélioration, puis le soir même, après la correction du coût des classeurs (lot 12, voir « Classeurs » plus bas).

## Comment mesurer

```powershell
. .\tools\dev-env.ps1
.\tools\perf.ps1 -Dossier $env:TEMP\anonymiseur-perf
.\tools\perf.ps1 -Dossier $env:TEMP\anonymiseur-perf -SansGenerer -SansClasseur -Lignes 2500,5000
```

`-SansClasseur` saute le classeur de 100 000 lignes (environ 2 minutes et 1 Go de mémoire) ; `-Lignes` génère et mesure des classeurs plus petits, pour suivre la croissance du temps avec le nombre de lignes.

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

### Édition complète (IA de noms active), avant la correction (lot 11)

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

### Édition complète, après la correction (lot 12)

Deux séries le soir du 3 décembre avec le même exécutable, et une troisième pour les classeurs de 2 500 à 10 000 lignes. La machine était alors par moments chargée par d'autres travaux et chauffait : d'un essai à l'autre, le même calcul a varié jusqu'à un facteur 4, et jusqu'à 10 pour l'IA de noms et l'OCR (PDF, document Word, dossier `exemples`) : une heure plus tôt, le même moteur analysait le PDF en 21,0 s, le document Word en 60,7 s et le dossier `exemples` en 6,4 s. Les fourchettes donnent le plus rapide et le plus lent des essais.

| Fichier | Valeurs trouvées | Analyse | Évaluation (3 critères) | Enregistrement | Mémoire maximale |
|---|---|---|---|---|---|
| PDF texte, 100 pages | 3 015 | 31,7 à 207,5 s | 0,2 à 1,8 s | 6,6 à 37,3 s (7 237 remplacements) | 296 à 298 Mo |
| Word, 200 pages | 5 303 | 75,4 à 85,9 s | 1,0 à 1,5 s | 0,6 à 0,8 s (14 400 remplacements) | 493 à 494 Mo |
| Classeur, 2 500 lignes | 7 705 | 2,0 à 3,2 s | 0,1 à 0,3 s | 0,2 à 0,9 s | 278 à 280 Mo |
| Classeur, 5 000 lignes | 14 851 | 4,3 à 11,4 s | 0,3 à 1,3 s | 0,5 à 2,0 s | 302 Mo |
| Classeur, 10 000 lignes (3,0 Mo) | 28 487 | 6,4 à 27,1 s | 0,5 à 2,5 s | 2,3 à 5,9 s | 342 Mo |
| Classeur, 100 000 lignes (29 Mo) | 218 624 | 80,5 à 105,9 s | 6,4 à 21,2 s | 14,6 à 34,0 s (223 502 remplacements) | 1 017 à 1 018 Mo |
| Dossier `exemples` (28 fichiers) | 314 | 48,6 à 60,9 s | 0,0 à 0,1 s | 11,3 à 11,5 s | 503 à 506 Mo |
| PDF, Word et `exemples` ensemble | 7 914 | 368,2 à 428,4 s | 0,8 à 1,0 s | 7,4 à 11,7 s | 632 à 633 Mo |

Les valeurs trouvées et les remplacements sont exactement les mêmes qu'avant la correction. Les durées d'analyse des PDF, documents Word et du dossier `exemples`, que prennent l'IA de noms et l'OCR, ne se comparent pas à celles du lot 11 : la correction ne touche pas la détection, et l'écart vient de la machine (essai d'une heure plus tôt ci-dessus). L'évaluation, elle, est nettement plus rapide malgré la machine : 0,2 à 1,8 s au lieu de 3,6 à 5,0 s pour le PDF, 1,0 à 1,5 s au lieu de 10,4 à 13,4 s pour le document Word, et l'enregistrement du document Word 0,6 à 0,8 s au lieu de 2,8 à 3,9 s.

### Édition Lite (sans IA), avant la correction (lot 11)

Mesurée une fois, après les corrections du contrôle de fuite.

| Fichier | Valeurs trouvées | Analyse | Évaluation (3 critères) | Enregistrement | Mémoire maximale |
|---|---|---|---|---|---|
| PDF texte, 100 pages | 2 923 | 1,8 s | 3,2 s | 4,5 s (6 587 remplacements) | 55 Mo |
| Word, 200 pages | 5 230 | 2,9 s | 11,9 s | 3,3 s (12 983 remplacements) | 56 Mo |
| Classeur, 2 500 lignes | 7 704 | 11,3 s | 14,6 s | 4,5 s | 57 Mo |
| Classeur, 5 000 lignes | 14 850 | 35,9 s | 62,5 s | 14,1 s | 78 Mo |
| Dossier `exemples` (28 fichiers) | 239 | 1,9 s | 0,0 s | 3,5 s | 193 Mo |
| PDF, Word et `exemples` ensemble | 7 745 | 17,6 s | 17,6 s | 19,8 s | 205 Mo |

Le moteur Lite se charge en moins de 0,1 s. Sans l'IA, l'analyse d'un PDF ou d'un document Word est 15 à 21 fois plus rapide (4 fois pour le dossier `exemples`) et la mémoire 5 à 9 fois plus faible ; celle d'un classeur ne changeait presque pas : l'IA de noms n'y était pas le poste principal, la gestion des valeurs de la session l'était (corrigé depuis, voir plus bas). Le dossier `exemples` monte à 193 Mo pour la lecture des images et des pages scannées (OCR).

### Édition Lite, après la correction (lot 12)

Mesurée une fois, le soir du 3 décembre, juste après la deuxième série de l'édition complète.

| Fichier | Valeurs trouvées | Analyse | Évaluation (3 critères) | Enregistrement | Mémoire maximale |
|---|---|---|---|---|---|
| PDF texte, 100 pages | 2 923 | 1,1 s | 0,1 s | 4,4 s (6 587 remplacements) | 66 Mo |
| Word, 200 pages | 5 230 | 1,9 s | 1,0 s | 0,9 s (12 983 remplacements) | 53 Mo |
| Classeur, 2 500 lignes | 7 704 | 2,3 s | 0,1 s | 0,2 s | 56 Mo |
| Classeur, 5 000 lignes | 14 850 | 5,5 s | 0,4 s | 0,8 s | 78 Mo |
| Classeur, 10 000 lignes | 28 486 | 10,2 s | 1,2 s | 2,7 s | 117 Mo |
| Classeur, 100 000 lignes | 218 623 | 89,3 s | 12,9 s | 24,3 s (223 501 remplacements) | 791 Mo |
| Dossier `exemples` (28 fichiers) | 239 | 1,5 s | 0,0 s | 4,7 s | 192 Mo |
| PDF, Word et `exemples` ensemble | 7 745 | 4,8 s | 1,6 s | 14,5 s | 206 Mo |

Sans l'IA, un classeur ne s'analyse pas plus vite : l'IA de noms n'y est pas le poste principal. Évaluer le document Word passe de 11,9 s à 1,0 s, et l'ensemble PDF, Word et `exemples` de 17,6 s à 1,6 s.

## Ce qu'il faut en retenir

- **PDF et documents Word : acceptables.** Une à deux minutes pour 100 à 200 pages dans l'édition complète, sous 0,5 Go ; moins de 20 s et moins de 60 Mo dans l'édition Lite. L'analyse prend l'essentiel du temps, et dans l'analyse, l'IA de noms : 1,8 s sans elle contre 27,5 à 38,4 s avec, pour le PDF. La lecture du fichier est négligeable. La barre d'avancement avance fichier par fichier ; pour un seul gros fichier, elle reste longtemps immobile (amélioration possible : avancement par bloc).
- **Classeurs : le temps croît désormais comme le nombre de lignes (corrigé au lot 12).**
  - Avant : doubler les lignes (2 500 puis 5 000) multipliait chaque étape par 3 à 6 selon l'essai (analyse : 3,6 et 6,1 ; évaluation : 2,6 et 6,6 ; enregistrement : 3,2 et 5,7), par 4 environ en moyenne, alors que le nombre de valeurs ne faisait que doubler. 10 000 lignes demandaient 5 min 35 s (analyse 110,9 s, évaluation 163,2 s, enregistrement 60,4 s, mesuré le soir même avec le moteur d'avant) ; le classeur de 100 000 lignes n'avait pas fini son analyse en 49 minutes, et il aurait fallu plusieurs heures.
  - Après : 10 000 lignes en 9 à 36 s selon la charge de la machine, 100 000 lignes en un peu plus de 2 minutes (127 et 136 s, analyse, évaluation et enregistrement), 1 Go de mémoire (791 Mo dans l'édition Lite). Dans une mesure instrumentée sur 2 500, 5 000 et 10 000 lignes, l'analyse prenait 2,2, 4,2 et 7,5 s, dont 0,13, 0,24 et 0,54 s pour tout ce qui suit la détection (agrégation, regroupement des formes de personnes, comptage des occurrences, valeurs des tableaux) : la détection (règles, dictionnaires, IA de noms) fait l'essentiel, et elle croît comme le nombre de cellules. Plus besoin de découper un classeur.
  - Cause, confirmée en lisant le code et en mesurant : chaque valeur enregistrée dans la session (`anon_replace::session_ext`, `intern`) cherchait sa jumelle en parcourant toutes les valeurs déjà connues et en recalculant leur clé de comparaison (`find_entity`), puis son numéro par un autre parcours (`next_index`), et, pour un nom ou un prénom, la personne à laquelle se rattacher et la place libre de ce numéro (`linked_person_index`, `slot_free`, un parcours par candidat). `Session::entity`, la recherche d'une valeur par sa balise, parcourt aussi la session. Or `intern` est appelé pour chaque valeur à chaque étape : comptage des occurrences et valeurs des tableaux (`Analysis::finish`), balises prévisionnelles de l'évaluation et de l'écran de validation (`ValueFinder`, `MaskedFinder`, `preview_tags`), `apply_selection` à l'enregistrement. 15 000 valeurs font ainsi plus de cent millions de comparaisons, chacune avec une normalisation de chaîne. S'y ajoutaient des recherches linéaires plus petites : un candidat par son numéro (`Analysis::candidate`, `position`, `set_selected`, `set_treatment`, corrections et leur annulation), la balise existante de chaque valeur dans la session de départ (`tag_for` puis `entity`), les doublons des valeurs de session, des fuites, des corrections et des étapes d'annulation (`Vec::contains` ou parcours), le regroupement des formes d'une même personne (`merge_person_variants`, qui recomparait toutes les formes deux à deux après chaque fusion), l'ordre des valeurs de la vue document (`candidates_in_order`), et dans l'application `express::extends` (une recherche par balise pour chaque valeur de la session) et `Prepared::candidate` (un parcours, appelé pour chaque valeur par `pending_count`).
  - Correction : un lot d'enregistrements emprunte la session dans un `anon_replace::Interner`, qui tient à jour des index le temps de l'emprunt : clé de comparaison (par type) vers la première valeur qui la porte, balise vers sa première valeur, liste « jamais », plus grand numéro de chaque type (PERSONNE, NOM et PRENOM partagent le leur), et, pour rattacher un nom ou un prénom à sa personne, les personnes par mot et les noms et prénoms par premier mot. `SessionLookup` fait de même en lecture seule. Les index ne vivent que le temps de l'emprunt : la session ne peut pas changer sans eux, et la clé `.anonmap` ne change pas (aucun champ nouveau). Une valeur de l'analyse est retrouvée par dichotomie sur son numéro (les numéros sont croissants ; parcours en repli si les lignes ont été réordonnées) ; les formes d'une même personne sont rapprochées une seule fois, par leurs mots triés ou leurs initiales, puis seules les formes touchées par une fusion sont réexaminées ; doublons et fuites passent par des tables de hachage.
  - Résultats identiques : mêmes balises, mêmes numéros, même ordre, mêmes liaisons PERSONNE, NOM et PRENOM (« la première entité candidate gagne »), même traitement de la casse et des variantes. Vérifié par l'ancienne recherche, gardée dans les tests comme référence (`crates/anon-replace/src/session_ext_tests.rs` : cas choisis et test de propriétés sur des suites aléatoires d'enregistrements, de variantes, de liste « jamais » et de sessions irrégulières ; `analysis.rs` : regroupement des formes de personnes, cas choisis et test de propriétés), par les tests existants inchangés (`exemples/attendu.json`, instantanés), et en comparant les sorties du moteur d'avant et d'après sur le dossier `exemples`, le PDF, le document Word et les classeurs de 2 500 et 5 000 lignes : mêmes valeurs, mêmes balises prévisionnelles, même session, même évaluation, mêmes « Tout corriger » et annulation (dossier `exemples`, document Word, classeur de 2 500 lignes), mêmes fichiers produits (octet pour octet, sauf deux PDF des exemples dont les octets changent d'une exécution à l'autre avec le même programme) et même texte pour l'IA.
  - Garde-fous : `crates/anon-replace/src/session_ext_tests.rs` enregistre 40 000 valeurs distinctes en moins de 20 s en compilation de test (moins d'une seconde mesurée ; l'ancienne recherche dépassait 20 s avant 4 000 valeurs) ; `crates/anon-engine/tests/grand_tableau.rs` analyse, évalue et enregistre un tableau de 2 000 lignes toutes différentes (10 000 valeurs) en moins de 90 s dans la même compilation.
  - Ce qui reste linéaire par appel : une opération isolée sur une `Session` (`tag_for`, `add_variant`, `set_enabled`, `Session::entity`…) parcourt toujours la session, et `intern` y construit les index pour l'occasion. C'est sans conséquence pour un appel isolé de l'interface ; une boucle sur les valeurs doit passer par un `Interner` ou un `SessionLookup`.
- **Deux refus à tort du contrôle de fuite, corrigés.** Le banc d'essai a fait apparaître deux fichiers refusés alors que rien ne fuyait (le contrôle bloquant a joué son rôle, mais l'utilisateur ne pouvait pas enregistrer) :
  - dans le classeur généré, 15 montants entiers sur 2 500 lignes : la valeur d'une cellule de texte d'un classeur à chaînes partagées (`<c t="s"><v>12</v></c>`, tous les classeurs d'Excel) est le rang de sa chaîne, pas un contenu ; les exemples du dépôt, en chaînes en ligne, ne le montraient pas ;
  - dans le dossier `exemples` analysé d'un bloc, le lieu « US » de `report-en.docx` (« +1 202 555 0143 (US) ») était trouvé dans les codes de langue (`w:eastAsia="en-US"`, `lang="en-US"`, `<dc:language>`) de tous les documents Word et PowerPoint.

  Les deux emplacements sont maintenant crédités comme les identifiants structurels (`crates/anon-engine/src/structure.rs`, tests `rang_de_chaine_partagee_n_est_pas_une_fuite` et `code_de_langue_n_est_pas_une_fuite`) ; une valeur restée dans le contenu bloque toujours le fichier. Après correction, toutes les mesures ci-dessus enregistrent sans échec.
- **OCR** : non mesuré ici (le PDF est un PDF texte). L'analyse annonce désormais la durée d'une lecture de plus de 20 pages scannées, mesurée sur les 3 premières, et Échap l'interrompt entre deux pages.

## Classeurs à texte libre (décembre 2026)

Un classeur de 27 000 lignes (7 Mo) laissait la barre d'avancement à zéro plus de 7 minutes. Mesures du 9 décembre 2026 sur des classeurs fictifs de 10 colonnes, dont une de commentaires d'environ 200 caractères (deux personnes, une date, une ville par ligne), avec `perf mesurer` :

- l'analyse croît comme le nombre de lignes, et l'IA de noms en prend l'essentiel (30 s sur 35 s pour 2 500 lignes ; colonnes 3 s, règles 0,6 s, quasi-identifiants 0,4 s, dictionnaires 0,1 s) : environ 2 800 textes de 225 octets en moyenne lus par le modèle français, environ 11 ms chacun sur 16 cœurs, ce qui est proche du calcul que le modèle demande ;
- l'IA de noms lit maintenant les cellules par lots (`Detector::detect_many`, `NerDetector::find_many`) : 55 s à 33 s pour 2 500 lignes, trois essais alternés dans le même exécutable, mêmes valeurs ; sur le banc `anon-ner --example lot`, 21 ms à 9,6 ms par cellule, résultats identiques ;
- ONNX Runtime répartit déjà chaque passe sur tous les cœurs : un fil, 83 ms par cellule ; tous, 21 ms. Limitée à 4 cœurs logiques, l'analyse de 2 500 lignes prend 77 s, soit environ 14 minutes pour 27 000 lignes, davantage sur un processeur plus modeste. Les deux modèles ont des débits voisins (1 065 et 1 713 mots par seconde sur `--example debit`) ;
- d'où l'annonce de la durée restante et le bouton « Continuer sans l'IA de noms » pour les cellules (voir `CHANGELOG.md`). La barre avance aussi pendant la détection d'un fichier, et Échap l'interrompt (tous les 512 blocs).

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

Le vrai gain était ailleurs : dans le coût des tableurs, qui croissait comme le carré du nombre de valeurs (corrigé depuis, ci-dessus). Paralléliser n'y aurait rien changé.
