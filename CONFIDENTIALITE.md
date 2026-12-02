# Confidentialité

## Tout reste sur votre ordinateur

Vos documents, les données détectées et les résultats ne quittent jamais votre machine. L'application ne se connecte pas à Internet. L'IA de noms et le détecteur de visages sont des modèles embarqués dans l'exécutable : ils tournent localement. Les chiffres de population qui servent à l'évaluation (Insee, ISEE) sont eux aussi embarqués.

**Ce qui le garantit.** Aucune bibliothèque réseau n'est liée à l'application. À chaque modification du code, deux contrôles automatiques le vérifient. L'outil `cargo deny` refuse les dépendances réseau (par exemple `reqwest`, `hyper`, `tokio`). Une tâche dédiée examine en plus l'arbre des dépendances de l'application sur Windows et sur macOS. Les téléchargements (modèles, dictionnaires, données de population, polices) n'existent que dans les scripts de préparation du dépôt, jamais dans l'application. Ces contrôles portent sur le code : si vous voulez une preuve de votre côté, un pare-feu qui bloque l'application suffit à la constater.

## Deux objectifs

- **Masquer pour l'IA** : les valeurs sont remplacées par des balises et une clé de restauration est créée. C'est une pseudonymisation : avec la clé et son mot de passe, tout est réversible. Les fichiers produits restent des données personnelles au sens du RGPD. Les postes (gérant, comptable…) sont repérés mais laissés visibles par défaut, pour ne pas retirer de contexte à l'IA : vous les masquez d'un clic, et le bilan signale ceux qui, joints à une société nommée ou à un lieu, désignent une seule personne.
- **Anonymiser définitivement** : aucune clé n'est créée, aucune image d'origine n'est gardée et la numérotation des balises est propre à cet envoi. Le fichier ne prend le suffixe `_anonyme` que si l'évaluation des trois critères conclut que personne n'y est reconnaissable ; sinon il s'appelle `_masque_sans_cle`.

## Ce qui est écrit sur le disque

- **Les fichiers produits**, à l'endroit que vous choisissez.
- **La clé de restauration `.anonmap`** (objectif « Masquer pour l'IA »), par défaut dans `Documents\Anonymiseur\Clés`, un dossier distinct de celui des fichiers produits. Elle contient les vraies valeurs, leurs balises, l'objectif, le destinataire, sa date de création et la date jusqu'à laquelle la garder. Elle est chiffrée avec une clé dérivée de votre mot de passe (Argon2id) et l'algorithme AES-256-GCM. **Le mot de passe n'est pas récupérable** : personne, y compris Skazy Formation, ne peut ouvrir la clé sans lui. Un mot de passe oublié signifie une clé perdue. Un mauvais mot de passe et un fichier altéré donnent le même message d'erreur.
- **Le mot de passe d'une clé, si vous gardez le choix « Retenir sur cet ordinateur » (proposé par défaut à l'étape Envoyer ; l'autre choix est « Noter la phrase de passe »)** : il est confié au Gestionnaire d'identification de Windows ou au Trousseau de macOS, sous un identifiant tiré du fichier de la clé, sans aucun contenu de vos documents. Toute personne qui ouvre votre session peut alors restaurer sans mot de passe. « Détruire la clé » efface le fichier et cette entrée.
- **La bibliothèque de termes `.anonlib`**, seulement si vous répondez « Conserver » à la première valeur ajoutée à « Toujours masquer » ou « Ne jamais masquer » (voir la section ci-dessous).
- **La fiche d'évaluation**, si vous l'enregistrez (Markdown ou PDF). Elle ne contient que des balises, des catégories et des nombres, l'empreinte SHA-256 de chaque fichier produit (elle prouve qu'un fichier est celui qui a été évalué, sans rien révéler de son contenu) et les champs que vous saisissez (organisation, base légale, finalité, risques acceptés) ; le nom des fichiers seulement si vous le demandez.
- **Le rappel de réévaluation** (`.ics`), si vous cliquez sur « Ajouter un rappel à mon agenda » : un seul événement, « Réévaluer le traitement (Anonymiseur) », à la date de réévaluation conseillée. Ni nom de fichier ni valeur.
- **Le registre des traitements** (`registre-des-traitements.csv`, par défaut dans le dossier Anonymiseur de vos Documents), seulement si vous cochez « Tenir un registre des traitements sur cet ordinateur » (décochée par défaut). Une ligne par fiche enregistrée : date, objectif, destinataire, verdict du bilan, nombre de documents, taille de groupe minimale, version de l'outil, empreinte de la fiche. Ni nom de fichier ni valeur. Les lignes existantes ne sont jamais réécrites ; pour l'effacer, supprimez le fichier.
- **Les préférences** (`preferences.json`) : thème, taille de la fenêtre, taille de l'interface (zoom), dernier destinataire, activation des raccourcis du presse-papiers et des touches d'une seule lettre, taille de groupe minimale choisie au Bilan, activation du registre, date de la dernière recherche des clés échues et leur nombre, l'emplacement de la bibliothèque de termes et celui du registre seulement si vous les avez déplacés. Si vous cochez « Retenir ces valeurs pour les prochaines fiches », trois textes saisis aussi : le nom de l'organisation, la base légale et la finalité de la fiche. Ce ne sont pas des données personnelles, mais ce sont vos mots : ne les y mettez pas s'ils citent une personne. Aucun autre chemin de fichier, aucun contenu de vos documents.

## Bibliothèque de termes

Les listes « Toujours masquer » et « Ne jamais masquer » peuvent être conservées d'une session à l'autre. Ce choix vous est proposé une seule fois, à la première valeur ajoutée à l'une des deux listes : « Conserver cette liste pour les prochaines fois ? Elle sera chiffrée sur cet ordinateur. ». « Ne pas conserver » ne garde rien : les listes durent jusqu'à la fermeture de l'application.

- **Ce qu'elle contient.** Les termes que vous avez ajoutés (nom de projet, de client, lieu-dit, mot à ne jamais masquer), chacun avec son type et sa date d'ajout. Ce sont des valeurs réelles : rien ne vient des documents eux-mêmes, mais un nom de client reste un nom de client.
- **Où elle est.** Par défaut `Bibliothèque.anonlib` dans le dossier Anonymiseur de vos Documents, à côté du dossier des clés. Vous pouvez la déplacer : le panneau « Bibliothèque de termes » montre l'emplacement et propose « Changer l'emplacement ». L'application ne remplace jamais un fichier qui existe déjà à l'endroit choisi.
- **Comment elle est chiffrée.** Comme la clé de restauration : clé dérivée d'une phrase de passe (Argon2id), AES-256-GCM, mêmes paramètres, avec une marque de type propre (`ANONLIB`) : une clé `.anonmap` ne s'ouvre pas comme une bibliothèque, ni l'inverse. La phrase de passe est générée par l'application et rangée dans le Gestionnaire d'identification de Windows ou le Trousseau de macOS, sous l'identifiant `bibliotheque-de-termes` : toute personne qui ouvre votre session peut ouvrir la bibliothèque. Le fichier est réécrit à chaque modification des listes, dans le même dossier, sans fichier temporaire en clair (le fichier voisin est déjà chiffré). Pour ne pas refaire la dérivation à chaque écriture, la clé dérivée est gardée en mémoire tant que l'application est ouverte (même sel, nonce neuf à chaque écriture), puis effacée ; la phrase de passe, elle, n'est pas gardée. Sans la phrase de passe (autre ordinateur, trousseau vidé), la bibliothèque reste fermée et intacte jusqu'à ce que vous la saisissiez dans le panneau.
- **La partager.** « Exporter pour un collègue » écrit une copie, chiffrée avec une phrase de passe neuve, affichée une seule fois : la vôtre ne sort pas. Transmettez la phrase par un autre moyen que celui du fichier. « Importer » fusionne les listes d'un fichier reçu avec les vôtres. **Une bibliothèque partagée est un jeu de données personnelles** : elle contient des noms de clients ou de projets de votre organisation, et son destinataire a le droit de les connaître avant de la recevoir.
- **Bibliothèque commune.** Si votre organisation en fixe une (voir « Réglages d'organisation »), elle est ouverte en lecture seule, jamais écrite : ses termes s'ajoutent à vos listes à chaque analyse sans entrer dans votre bibliothèque. Sa phrase de passe, transmise par votre organisation, est saisie une fois dans le panneau puis rangée dans le trousseau sous l'identifiant `bibliotheque-commune`.
- **L'effacer.** Supprimez le fichier `.anonlib` (le panneau montre où il est), puis, si vous le souhaitez, l'entrée « bibliotheque-de-termes » du Gestionnaire d'identification ou du Trousseau. Retirer tous les termes dans le panneau vide la bibliothèque sans supprimer le fichier. Les copies exportées sont à supprimer chez leurs destinataires.

## Ce qui n'est jamais écrit

- La clé de restauration et la bibliothèque de termes en clair.
- Un journal contenant du contenu de vos documents. Les messages d'erreur et d'avertissement ne citent que des emplacements (par exemple `word/document.xml`, `page 3`) et des balises.
- Un fichier temporaire contenant du contenu de vos documents. Les images, le texte reconnu par l'OCR et les documents sont traités en mémoire.

**Une exception.** Pour l'OCR, les données de langue (français et anglais) sont extraites dans un dossier temporaire privé le temps du traitement, puis supprimées. Elles sont embarquées dans l'exécutable et ne contiennent rien qui vienne de vous.

## Presse-papiers express

Les raccourcis Ctrl+Alt+M et Ctrl+Alt+R lisent le presse-papiers seulement quand vous les pressez. Le texte copié est traité en mémoire, jamais écrit sur le disque. Sans dossier ouvert, la clé qui permet de le restaurer reste en mémoire jusqu'à la fermeture de l'application. La notification n'affiche que des nombres et des balises. Le texte restauré est placé dans le presse-papiers sans entrer dans l'historique du presse-papiers ni dans sa synchronisation entre appareils (Windows) ; sous macOS, il est marqué pour que les gestionnaires d'historique l'ignorent. Le texte masqué, lui, n'est remplacé dans le presse-papiers que si aucune valeur masquée n'y subsiste.

## Durée de conservation

À la création d'une clé, vous choisissez combien de temps la garder (12 mois par défaut). Une fois la date passée, l'application vous le rappelle à l'ouverture de la clé et propose de la détruire. Détruire la clé ne détruit pas vos documents d'origine : ils restent des données personnelles, à protéger comme avant.

Le panneau « Mes clés de restauration » (accueil, palette) liste les clés du dossier des clés : nom, date de modification, taille. La date de fin de conservation est dans la partie chiffrée de la clé, jamais en clair dans son en-tête : elle n'est lue qu'en ouvrant la clé avec la phrase rangée dans le trousseau, à l'ouverture du panneau ; une clé dont la phrase n'est pas retenue garde son échéance secrète. Au démarrage, au plus une fois par jour, l'application compte de la même façon les clés échues et l'accueil le rappelle (« 2 clés ont dépassé leur durée de conservation. »). « Détruire » supprime le fichier et sa phrase du trousseau, après confirmation.

Une même clé réutilisée pour plusieurs conversations permet à l'IA de relier ces conversations entre elles : l'application le signale.

## Vérification finale avant livraison

Après le traitement, l'application relit le fichier produit (commentaires, métadonnées, révisions et liens compris) et cherche toute valeur masquée. Si elle en retrouve une, le fichier n'est pas créé. L'application indique alors les balises et les emplacements concernés, jamais les valeurs.

## Évaluation des trois critères

Avant l'envoi, le bilan applique les trois critères des lignes directrices 02/2026 du Comité européen de la protection des données :

- **Isolement** : peut-on distinguer une personne ? Un nom resté visible, ou un groupe estimé de moins de 5 personnes d'après le lieu, l'âge et le métier. La taille de groupe minimale se règle dans le Bilan, sous « Préciser le contexte » (« Nombre minimal de personnes pareilles ») : 5 (recommandé), 3, 10 ou 20. Sous 5, l'écran le dit (« Moins prudent que la recommandation (5). ») et la fiche d'évaluation reprend la valeur. 2 n'est pas proposé : un groupe de deux personnes laisse chacune reconnaître l'autre. Le mot « anonyme » n'apparaît que si l'évaluation conclut à l'anonymat avec la taille choisie.
- **Recoupement** : un identifiant stable (matricule, numéro de dossier, lien, SIRET) permet-il de relier le document à une autre source ?
- **Déduction** : une donnée sensible (santé, opinion, religion, syndicat, condamnation…) est-elle liée à une personne qu'on peut isoler ?

L'évaluation vaut pour le destinataire choisi et pour l'état du document au moment du bilan. Les tailles de groupe sont des estimations tirées des chiffres de population ; elles ne tiennent pas compte de ce que le destinataire sait déjà.

## Réglages d'organisation

Un administrateur peut poser un fichier `anonymiseur-organisation.json` à côté de l'exécutable, ou dans le dossier de configuration de la machine (`%ProgramData%\Anonymiseur` sous Windows, `/Library/Application Support/Anonymiseur` sous macOS). L'application le lit au démarrage, ne l'écrit jamais et n'envoie rien. Il peut proposer un destinataire et une durée de conservation, fixer le dossier des clés, la taille de groupe minimale, le nom de l'organisation de la fiche, interdire les raccourcis globaux et désigner une bibliothèque de termes commune. Les valeurs fixées s'affichent avec la mention « Fixé par votre organisation » et sont listées dans « À propos ». **Ce n'est pas une frontière de sécurité** : quiconque peut modifier ou supprimer ce fichier change ces réglages. Format : [docs/ORGANISATION.md](docs/ORGANISATION.md).

## Ce que l'outil ne garantit pas

- **Une détection complète.** Elle peut manquer des données. La relecture de l'étape Vérifier vous revient.
- **Une anonymisation certaine.** Le verdict du bilan est une évaluation selon une approche simplifiée. La décision et sa justification restent celles du responsable de traitement, et l'évaluation est à refaire si le contexte change : incident de sécurité, nouvelle publication de données, diffusion plus large.
- **La protection de votre ordinateur.** Si une personne accède à votre session ou à votre mot de passe, elle accède aux fichiers. Choisissez un mot de passe solide, ou gardez la phrase de passe proposée.
- **Ce que devient le fichier une fois envoyé à une IA.** Les balises protègent les données remplacées, pas le reste du contenu. Ne partagez que ce que vous avez relu.
- **Une lecture correcte des scans.** L'OCR peut manquer du texte, surtout manuscrit. Le détecteur de visages peut en manquer un de profil ou partiellement caché.
