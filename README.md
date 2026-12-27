# Anonymiseur

Anonymiseur remplace les données sensibles d'un document (noms, adresses, numéros, montants, indices) par des balises comme `[PERSONNE_1]`. Vous pouvez alors envoyer le document à une IA. Quand l'IA répond, l'outil remet les vraies valeurs à la place des balises. Avant l'envoi, un bilan vérifie si quelqu'un reste reconnaissable, selon les trois critères du Comité européen de la protection des données. Tout se passe sur votre ordinateur, dans un seul exécutable, sans connexion à Internet.

Il s'adresse aux apprenants et aux formateurs qui veulent utiliser une IA sur des documents contenant des données personnelles. C'est un projet de Skazy Formation, libre sous licence AGPL-3.0.

**[Télécharger pour Windows ou macOS](https://gharel.github.io/anonymiseur/)** : page de présentation, empreintes SHA-256 et lien d'analyse VirusTotal pour chaque fichier. Les exécutables sont aussi dans les [publications du dépôt](https://github.com/gharel/anonymiseur/releases/latest).

## Deux objectifs

- **Masquer pour l'IA** : vous récupérez la réponse de l'IA avec les vraies valeurs. L'outil crée une clé de restauration chiffrée. C'est une pseudonymisation : les fichiers produits restent des données personnelles.
- **Anonymiser définitivement** : aucune clé, aucun retour possible. Si le bilan conclut que personne n'est reconnaissable pour le destinataire choisi, le fichier sort du champ du RGPD et prend le suffixe `_anonyme`.

## Le parcours

1. **Déposer.** Glissez vos fichiers dans la fenêtre (un dossier est parcouru avec ses sous-dossiers, jusqu'à 500 fichiers et 512 Mo), ou collez un texte (Ctrl+V) : il devient un document du dossier de travail. Une fois le dossier ouvert, la puce de l'en-tête (« Masquer pour l'IA · Assistant IA grand public ») donne accès à l'objectif, au destinataire et à « Fermer le dossier » ; les étapes, « Annuler » (Ctrl+Z) et la recherche de commandes (Ctrl+K) sont dans le même en-tête.
2. **Vérifier.** Un sélecteur « Document | Tableau », en haut de l'étape, choisit la vue ; le tableau s'affiche à la première ouverture, puis la dernière vue choisie. Le tableau liste toutes les valeurs du dossier avec leur extrait (tri, filtres, traitements en masse ; le menu « … » d'une ligne contient « Ne jamais masquer cette valeur » et « Respecter la casse ») ; « Suivante à décider » met en avant la prochaine valeur douteuse, et « Confirmer » garde son choix (masquée ou visible). Dans la vue document, le texte s'affiche, chaque valeur surlignée : en gris ce qui sera masqué, en jaune ce qui reste à décider. La file « À décider » présente les cas douteux un par un (M masque, V laisse visible, S et P passent à la suivante ou à la précédente). Sélectionnez un passage pour le masquer partout ; la recherche dit « 3 sur 12 » et passe d'un résultat à l'autre (Entrée, Maj+Entrée). Tant que des valeurs restent à décider, l'action principale « Vérifier les 4 restantes » y mène ; « Voir le bilan quand même » passe outre, et le Bilan comme l'écran Envoyer disent alors ce qui restera visible.
3. **Bilan.** Pour le destinataire choisi dans la puce de l'en-tête (assistant IA grand public, IA de votre organisation, partage externe, publication ; « Changer » le rouvre), l'outil évalue l'isolement, le recoupement et la déduction, personne par personne. Pour un tableau, il montre le numéro et les valeurs des lignes en cause, à l'écran seulement. Chaque échec vient avec sa correction : masquer, rendre moins précis (une commune devient un département, un âge une tranche), retirer une valeur, supprimer quelques lignes d'un tableau, masquer un visage. « Tout corriger » applique les corrections conseillées ; Ctrl+Z les annule.
4. **Envoyer.** L'écran d'enregistrement tient en deux blocs : la clé de restauration (« Retenir sur cet ordinateur » ou « Noter la phrase de passe », un « Nom de ce dossier » facultatif, repris dans le nom de la clé pour la retrouver dans « Mes clés », puis une ligne « Enregistrée dans Documents/Anonymiseur/Clés · conservée 12 mois » dont « Modifier » déplie nouvelle clé ou clé reprise, durée de conservation et dossier de la clé) et une ligne « Fichiers masqués » avec « Changer ». L'outil produit les fichiers, vérifie qu'aucune valeur masquée n'y subsiste (sinon il ne les crée pas), puis propose de copier le texte pour l'IA, avec une phrase d'explication : un classeur ou un CSV y devient un tableau Markdown par feuille, le bouton dit le nombre de mots (« environ 1 200 mots »), et au-delà de 6 000 mots le texte se copie en plusieurs parties, chacune avec la phrase et sa place (« Partie 1 sur 3 »). La fiche d'évaluation (Markdown ou PDF), qui garde la trace de ce qui a été fait, est proposée une fois les fichiers enregistrés, repliée en bas de l'écran (« Pour votre délégué à la protection des données : fiche d'évaluation (facultatif) »).
5. **Réponse.** Collez la réponse de l'IA (Ctrl+V : une fois les fichiers enregistrés, un texte collé est la réponse de l'IA, et non un nouveau document ; sans clé ouverte, un texte qui contient des balises propose d'ouvrir la clé pour le restaurer) : elle s'affiche à côté de sa version restaurée. Les balises que l'IA a légèrement abîmées (`[Personne 1]`, `[personne_2]`) sont reconnues ; une balise inconnue est signalée et laissée intacte. Les balises que l'IA a réécrites sont restaurées « avec réserve » : la forme sans crochets `PERSONNE_1` (fréquente dans les tableaux), seulement si la balise est dans la clé et isolée par des séparateurs, les préfixes traduits en anglais (`[PERSON_1]`, `[COMPANY_2]`) et les listes dans un seul crochet (`[PERSONNE_1, PERSONNE_2]`). Elles sont surlignées à part, avec l'infobulle « Balise retrouvée sous une forme modifiée par l'IA : vérifiez. », et comptées dans une ligne de résumé. Copiez le résultat ou enregistrez-le en `.md`, en `.docx` ou en `.odt` : dans Word et OpenDocument, la mise en forme Markdown de la réponse est appliquée (titres `#` à `###` en styles Titre 1 à 3, gras, italique, listes à puces et numérotées, tableaux simples).

Un fichier déjà produit par l'outil (`_masque`, `_anonyme`, `_restaure`, `.anonmap`) n'est jamais traité une seconde fois.

## Presse-papiers express

Pour un échange rapide avec une IA, sans passer par les étapes, l'application garde deux raccourcis actifs même quand sa fenêtre est en arrière-plan :

- **Ctrl+Alt+M** masque le texte copié, avec les mêmes balises que le dossier ouvert, et le remet dans le presse-papiers : il ne reste qu'à le coller dans l'IA. S'il reste des valeurs à décider, une petite fenêtre de vérification s'ouvre d'abord (M masque, V laisse visible, Entrée remplace le presse-papiers, Échap annule).
- **Ctrl+Alt+R** restaure le texte copié, par exemple la réponse de l'IA, avec la clé ouverte.

Une notification en bas à droite de l'écran donne le résultat (« 12 valeurs masquées, presse-papiers prêt »), sans jamais afficher le texte copié. Sans dossier ouvert, le texte masqué devient le document « presse-papiers.txt » d'un dossier gardé en mémoire jusqu'à la fermeture, pour pouvoir restaurer ensuite. Si une autre application utilise déjà l'un de ces raccourcis, l'application le signale ; les actions « Masquer le presse-papiers » et « Restaurer le presse-papiers » restent disponibles dans la palette (Ctrl+K), où les raccourcis globaux se désactivent aussi.

## Bibliothèque de termes

Les listes « Toujours masquer » (termes cherchés dans chaque dossier : nom de projet, client, lieu-dit) et « Ne jamais masquer » sont conservées d'une session à l'autre dans une bibliothèque chiffrée. À la première valeur ajoutée, une fenêtre demande « Conserver cette liste pour les prochaines fois ? Elle sera chiffrée sur cet ordinateur. » : « Conserver » crée le fichier `Documents/Anonymiseur/Bibliothèque.anonlib` (même chiffrement que la clé de restauration) et range sa phrase de passe dans le trousseau du système ; « Ne pas conserver » ne garde rien après la fermeture de l'application. Au démarrage, la bibliothèque s'ouvre en silence si sa phrase est dans le trousseau. Le panneau « Ouvrir la bibliothèque de termes » (palette, ou carte « Masquées dans tous les dossiers » de Vérifier) montre les deux listes, l'emplacement du fichier (modifiable), « Exporter pour un collègue » (une copie avec sa propre phrase de passe, affichée une fois, à transmettre à part) et « Importer » (les listes d'un collègue sont fusionnées avec les vôtres). Une bibliothèque partagée est un jeu de données personnelles : voir [CONFIDENTIALITE.md](CONFIDENTIALITE.md).

## Formats pris en charge

| Type | Extensions |
|---|---|
| Word | `.docx` |
| Excel | `.xlsx` |
| PowerPoint | `.pptx` |
| OpenDocument | `.odt`, `.ods`, `.odp` |
| PDF avec texte | `.pdf` |
| PDF scanné | `.pdf` (lu par OCR) |
| Images | `.png`, `.jpg`, `.jpeg`, `.gif`, `.bmp`, `.tif`, `.tiff`, `.webp` (lues par OCR) |
| Texte | `.txt`, `.md`, `.csv`, `.json`, `.log` |
| Sous-titres et transcriptions de visioconférence | `.srt`, `.vtt` |
| Pages web | `.html`, `.htm` |
| Texte mis en forme | `.rtf` |

- **Sous-titres `.srt` et `.vtt`** : les numéros de séquence et les horodatages ne sont ni détectés ni modifiés ; le nom du locuteur en tête de ligne (`Jean Dupont : …`) ou dans la balise `<v Jean Dupont>` est détecté et masqué comme le reste du texte. La restauration marche de même.
- **Pages web `.html` et `.htm`** : le texte des éléments est lu, entités décodées (`&eacute;`, `&#233;`), avec le titre de la page, les attributs `title`, `alt` et les liens (`mailto:`), sans le contenu des scripts ni des styles. Le fichier produit est la même page, valeurs remplacées, le reste recopié à l'identique. La vérification finale décode les entités partout (attributs, scripts, commentaires compris) : une valeur écrite en entités ne passe pas. Une entité inconnue collée à un mot (qui pourrait cacher une lettre) fait refuser la page.
- **Documents `.rtf`** : le texte du corps, des en-têtes et pieds de page, des notes et des commentaires est lu, échappements décodés (`\'e9`, `\u233`) ; les groupes facultatifs `\*` ne sont pas lus mais sont masqués quand même. Le remplacement se fait dans le fichier, le reste est recopié à l'identique ; auteur et société des propriétés sont vidés. Les images et objets embarqués ne sont ni lus ni modifiés (avertissement). Un document dont les caractères accentués sont écrits dans une autre page de codes que Windows-1252 (Europe centrale, cyrillique…) est refusé : enregistrez-le de nouveau depuis un traitement de texte récent.
- **Google Docs, Sheets, Slides** : dans Google, choisissez Fichier, Télécharger, puis le format Microsoft Office ou OpenDocument. Un raccourci `.gdoc` ou `.gsheet` ne contient pas le document.
- **Anciens formats `.doc`, `.xls`, `.ppt`** : ouvrez le fichier dans Word, Excel ou PowerPoint et réenregistrez-le au format moderne. L'application affiche ce conseil si vous en déposez un.

## Édition

Une seule édition est publiée, pour Windows 10 ou 11 (64 bits) et pour Mac Apple Silicon (macOS 13.4 ou plus récent) : règles, dictionnaires, IA de noms (deux modèles embarqués, un pour le français, un pour les autres langues) et détection des visages dans les images. « À propos d'Anonymiseur » (palette, ou panneau des raccourcis F1) donne la version, la licence, les limites connues et un bouton « Voir les publications » qui ouvre la page des publications dans le navigateur à votre demande (l'application ne se connecte à rien d'elle-même).

Les Mac à processeur Intel ne sont plus pris en charge : ONNX Runtime, qui fait tourner l'IA de noms, n'y a pas de version précompilée.

## Données reconnues

- **Identifiants directs** : personnes (noms et prénoms), sociétés, adresses et coordonnées GPS, emails, téléphones, IBAN, numéros de sécurité sociale, SIRET et SIREN, RIDET, cartes bancaires, adresses IP, liens, plaques d'immatriculation, matricules et identifiants. Dans le texte, un identifiant est reconnu par son libellé : n° CAFAT, de client, de contrat, de facture, de commande, de passeport, de carte d'identité, de permis de conduire, RPPS ou ADELI, numéro fiscal (RID), avec « n° », « no », « numéro » ou « num. » ; un pseudonyme en ligne aussi, après le nom du réseau (« Instagram : @pseudo »).
- **Noms du Pacifique** : en plus des listes de l'Insee, les prénoms polynésiens courants (liste des prénoms donnés à Pirae, à Tahiti). Faute de liste ouverte de noms de famille kanak, wallisiens, futuniens ou polynésiens (aucune n'a été trouvée), un nom inconnu qui suit un prénom connu (« Pierre Wanabo », « Mme Marie Josiane Hnaweo ») et qui a une graphie du Pacifique (`hn`, `ng`, `dj`, `tch`, apostrophe glottale, syllabes ouvertes…) est proposé « à décider ».
- **Indices** : dates, âges, fonctions, lieux, codes postaux, montants, événements personnels (licenciement, divorce, arrêt de travail). Pris ensemble, ils peuvent suffire à reconnaître quelqu'un ; le bilan estime combien de personnes partagent ces indices, d'après les chiffres de population de l'Insee et de l'ISEE (France et Nouvelle-Calédonie). Avec « Masquer pour l'IA », les postes (gérant, comptable, directrice financière) sont repérés mais laissés visibles par défaut : seuls, ils identifient rarement quelqu'un, et les masquer retire à l'IA un contexte utile ; on les masque d'un clic dans le document. Ce qui identifie, c'est le poste avec une société nommée ou, pour une fonction unique (maire, préfet, président…), avec son lieu : le bilan le signale et propose de masquer la société ou le lieu. Avec « Anonymiser définitivement », les postes sont masqués par défaut.
- **Données sensibles** (RGPD, articles 9 et 10) : santé, opinion politique ou philosophique, religion, appartenance syndicale, orientation sexuelle, origine, données génétiques et biométriques, condamnations. Elles ne sont retenues que rattachées à une personne (« suivi pour une dépression », « déléguée syndicale »).
- **Colonnes de tableur** : le type de donnée est déduit de l'en-tête (« Nom », « Diagnostic », « Code postal », « N° dossier »…).

## Premier lancement

L'exécutable n'est pas signé. Votre système l'affichera avec un avertissement : c'est attendu. La signature est préparée dans la publication ; ses options, son coût et ses démarches sont décrits dans [docs/SIGNATURE.md](docs/SIGNATURE.md).

- **Windows** : à l'avertissement SmartScreen, cliquez sur « Informations complémentaires », puis sur « Exécuter quand même ». Si Smart App Control bloque le fichier, faites un clic droit sur le fichier, Propriétés, cochez « Débloquer », puis validez.
- **macOS 15 et suivants** : ouvrez Réglages Système, Confidentialité et sécurité, puis cliquez sur « Ouvrir quand même » à côté du message concernant l'application.

## Limites à connaître

- **« Masquer pour l'IA » est une pseudonymisation.** Tant que la clé existe, les données peuvent être retrouvées.
- **Le bilan est une estimation.** Il suit l'approche simplifiée des lignes directrices 02/2026 du CEPD : les tailles de groupe viennent de statistiques nationales, pas de ce que le destinataire sait déjà. La décision d'anonymat et sa justification restent celles du responsable de traitement.
- **Aucune détection n'est exhaustive.** Un nom rare, une faute de frappe ou un format inhabituel peuvent passer. C'est pourquoi l'étape Vérifier existe : relisez-la toujours.
- **L'OCR lit mal l'écriture manuscrite**, et le détecteur de visages peut manquer un visage de profil ou caché. Sur un scan ou une photo, vérifiez le résultat à l'œil.
- **Casse des variantes.** Si une valeur apparaît sous une variante de casse, la restauration la remet sous sa forme canonique, pas sous la casse d'origine.
- **Noms de feuilles de tableur.** Une feuille dont le nom contient une valeur masquée (« Suivi Dupont ») est renommée : la balise y est écrite sans crochets, qu'Excel interdit (« Suivi NOM_1 »), en 31 caractères au plus, et un nom déjà pris reçoit un suffixe (« NOM_1 (2) »). Les formules, les noms définis, les graphiques, les liens internes et les tableaux croisés qui citent la feuille suivent, ainsi que les références OpenDocument ; la restauration redonne le nom d'origine. Un nom défini (une plage nommée) qui contient lui-même une valeur n'est pas renommé : la vérification finale bloque alors le classeur.
- **Ce qui n'a pas été vérifié.** L'application n'a pas été testée sur macOS. Les fichiers Word, Excel et PowerPoint produits n'ont pas été ouverts dans Microsoft Office lui-même : ils ont été relus avec des bibliothèques tierces (python-docx, openpyxl, python-pptx), et la CI fait ouvrir ceux des exemples par LibreOffice. Le glisser-déposer réel et les lecteurs d'écran n'ont pas non plus été vérifiés : les recettes à dérouler avant chaque version sont [docs/RECETTE-WINDOWS.md](docs/RECETTE-WINDOWS.md) (avec NVDA) et [docs/RECETTE-MACOS.md](docs/RECETTE-MACOS.md) (avec VoiceOver).
- **Gros fichiers.** Mesures sur un PDF de 100 pages, un classeur de 100 000 lignes et un document Word de 200 pages : [docs/PERFORMANCE.md](docs/PERFORMANCE.md). Un PDF de 100 pages ou un document Word de 200 pages demande une à deux minutes ; un classeur de 10 000 lignes, 10 à 40 secondes selon la machine, et de 100 000 lignes, un peu plus de 2 minutes (1 Go de mémoire) : son temps croît comme son nombre de lignes. Avant une longue lecture de pages scannées, l'analyse annonce sa durée (« Lecture des pages scannées : environ 3 minutes ») ; Échap l'arrête entre deux pages.

Détails sur les données et leur protection : [CONFIDENTIALITE.md](CONFIDENTIALITE.md).

## Fichiers d'exemple

Le bouton « Essayer avec des exemples » charge en un clic de faux fichiers, entièrement fictifs, dans chaque format. Ils sont placés dans `Documents\Anonymiseur\Exemples` (sous macOS, `Documents/Anonymiseur/Exemples`) : le même dossier est réutilisé à chaque clic, seuls les fichiers d'exemple manquants sont recréés et aucun fichier existant n'est remplacé. Le fichier `LISEZMOI.md` de ce dossier propose un scénario guidé ; `reponse-ia-exemple.md` simule la réponse d'une IA pour l'étape Réponse ; `patients.xlsx`, `compte-rendu-commission.docx` et `courrier-arret-maladie.txt` montrent le bilan à l'œuvre. Les mêmes fichiers sont dans le dossier `exemples/` du dépôt.

## Raccourcis clavier

| Touches | Action |
|---|---|
| Ctrl+K | Palette de commandes : toutes les actions, par recherche |
| Ctrl+O | Ajouter des fichiers au dossier de travail |
| Ctrl+V | Coller : un texte devient un document du dossier ; une fois les fichiers enregistrés, la réponse de l'IA est collée et restaurée |
| Ctrl+Entrée | Action principale de l'écran |
| Échap | Arrêter le traitement en cours, sinon revenir |
| Ctrl+Z | Annuler une décision ou une correction |
| Ctrl+Y ou Ctrl+Maj+Z | Rétablir |
| Ctrl+F | Rechercher dans le document ou le tableau |
| M, V | Masquer, laisser visible la valeur à décider (dans le document ou la file « À décider ») |
| S, P | Valeur à décider suivante, précédente (idem) |
| ← → ↑ ↓, Espace | Parcourir les valeurs du texte ou du tableau, les masquer ou les laisser visibles |
| Maj+← → | Étendre la sélection d'un mot, pour la masquer partout |
| Ctrl+plus, Ctrl+moins, Ctrl+molette | Agrandir ou réduire toute l'interface, de 80 % à 200 % |
| Ctrl+0 | Revenir à la taille normale |
| Ctrl+Alt+M | Masquer le texte copié, même application en arrière-plan |
| Ctrl+Alt+R | Restaurer le texte copié, même application en arrière-plan |
| F1 | Afficher les raccourcis, en quatre groupes : « Partout », « Pendant la vérification », « Taille de l'affichage », « Depuis une autre application » (aussi en pied de page) |

Aucune touche n'est dessinée sur les boutons : le raccourci d'un bouton est dans son infobulle (« Voir le bilan (Ctrl+Entrée) »). Les étapes se cliquent dans l'en-tête.

Les touches d'une seule lettre (M, V, S, P) n'agissent que si le focus est dans le document ou dans la file « À décider », jamais dans un champ ni sur un autre bouton. La case « Raccourcis d'une seule touche » du panneau F1 les désactive, par exemple avec un lecteur d'écran (critère 2.1.4 des WCAG).

Sous macOS, Cmd remplace Ctrl, et Option remplace Alt.

## Thème et préférences

Le bouton en haut à droite choisit le thème : Système (par défaut, suit le réglage de l'ordinateur), Clair ou Sombre. Le thème, le dernier destinataire, la taille de la fenêtre, la taille de l'interface (zoom), l'activation des raccourcis du presse-papiers et celle des touches d'une seule lettre sont retenus d'une session à l'autre dans un petit fichier `preferences.json` du dossier de configuration (`%APPDATA%\Anonymiseur` sous Windows, `~/Library/Application Support/Anonymiseur` sous macOS). Ce fichier ne contient aucun chemin de fichier ni aucun contenu de vos documents.

## Compiler depuis les sources

Voir [AGENTS.md](AGENTS.md) pour les commandes et l'architecture, et [crates/anon-pdf/BUILD.md](crates/anon-pdf/BUILD.md) pour les prérequis du PDF et de l'OCR (Windows et macOS). Sans les modèles, `--no-default-features` sur le paquet `anonymiseur` compile l'application sans IA, pour le développement seulement.

## Technologies

- Langages : Rust, Python (préparation des modèles et dictionnaires)
- Interface : egui
- Autres : ONNX Runtime (reconnaissance des noms), MuPDF et Tesseract (PDF et lecture des images)
- Outils : Cargo

## Licence

GNU AGPL version 3 : voir [LICENSE](LICENSE). Les logos et la marque Skazy Formation ne sont pas couverts. Les composants tiers sont listés dans [THIRD-PARTY.md](THIRD-PARTY.md).
