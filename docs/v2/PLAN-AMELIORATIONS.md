# Plan d'amélioration après la version 2.1.0

Analyse du 2 décembre 2026. Elle a été menée sur trois sources :
- les captures de référence (`app/tests/snapshots`, 1280×800, 900×650, sombre, pleine page) ;
- le code de l'interface et des crates ;
- la documentation : `README.md`, `CONFIDENTIALITE.md`, `docs/v2/PLAN.md`, seuils de `tests/baseline*.json`.

Elle fait suite à [PLAN-UX-DEBUTANT.md](PLAN-UX-DEBUTANT.md), dont les lots 1 à 5 sont livrés dans la 2.1.0. Deux relectures indépendantes ont été faites, l'une de l'interface, l'autre des fonctionnalités. Leurs constats les plus graves ont été revérifiés dans le code, avec le fichier et la ligne cités.

La séance d'observation avec cinq débutants, prévue par le plan précédent, n'a pas eu lieu. Les constats marqués « déduit » sont des hypothèses : cette séance doit les confirmer avant le lot 7.

**Statut au 26 décembre 2026.** Les constats et les propositions ci-dessous datent de la 2.1.0 ; la plupart sont livrés depuis (détail dans `CHANGELOG.md`).

| Lot | Statut |
|---|---|
| 6 à 8, 10 | Livrés (2.2.0). Noms du Pacifique (8.1) : des prénoms seulement, faute de liste ouverte de noms de famille. |
| 9 | Livré (2.2.0), sauf la copie avec mise en forme proposée en option au 9.4. La pastille « Lite » (9.6) n'a plus d'objet : l'édition Lite est retirée (2.5.0). |
| 11.1 | Signature préparée, inactive sans certificat : les exécutables ne sont toujours pas signés. |
| 11.2 | Recette LibreOffice dans la CI et recette macOS écrite ; validateur OOXML non fait. |
| 11.3 | Livré (2.2.0). |
| 11.4 | Banc d'essai et durée d'OCR livrés (2.2.0) ; lecture des fichiers en parallèle essayée et non gardée (`docs/PERFORMANCE.md`). |

Décisions de la section 10 : 1, avertir et laisser continuer (2.2.0) ; 2, bibliothèque faite (2.2.0) ; 3, signature non décidée ; 4, « Mon document » par défaut, le dernier choix est retenu ; 5, aucune trace de la séance.

## 1. En bref

Le parcours est maintenant clair et sobre : quatre étapes, une file « À décider », un Bilan en trois questions, une clé à deux choix. Les défauts qui restent sont surtout des **promesses non tenues** et des **décisions invisibles**. L'interface dit une chose que le logiciel ne fait pas, ou laisse passer en silence une valeur que l'utilisateur n'a pas vue. Côté fonctionnalités, les manques qui pèsent le plus sont les suivants :
- les listes de termes de l'utilisateur sont perdues à chaque dossier ;
- les noms propres du Pacifique sont absents des dictionnaires (édition Lite) ;
- les identifiants courants (CAFAT, n° de client) ne sont pas repérés dans le texte libre ;
- les exécutables ne sont pas signés.

| Priorité | Lot | Pourquoi d'abord | Effort |
|---|---|---|---|
| 1 | **6. Tenir les promesses** | Trois écarts peuvent tromper l'utilisateur sur ce qui part ou revient | S à M |
| 2 | **7. Voir ce qui part** | La confiance repose sur ce que l'on voit avant d'envoyer | M |
| 3 | **8. Mieux repérer en Nouvelle-Calédonie** | Un nom manqué est une fuite ; le public est calédonien | M |
| 4 | **9. Travailler au quotidien** | Usage régulier : listes conservées, tableaux, formats | M |
| 5 | **10. Organisation et délégué à la protection des données** | Traçabilité, réglages communs | M |
| 6 | **11. Diffusion et qualité** | Premier lancement, recette Office et macOS, accessibilité | M |

## 2. Lot 6 : tenir les promesses (corrections)

| # | Constat | Preuve | Proposition | Effort |
|---|---|---|---|---|
| 6.1 | **Les valeurs « à décider » non tranchées passent sans un mot.** « Voir le bilan » reste le bouton principal avec « 4 valeurs à vérifier ». Une valeur incertaine laissée « visible pour l'instant » (« Standard Nautilus ») part en clair, et ni le Bilan ni Envoyer n'en parlent. | `workspace::blocker` (`app/src/ui/state/workspace.rs:91`) ne regarde que « aucun document » et « rien de sélectionné » ; rien sur les valeurs à décider dans `bilan.rs` ni `send.rs` | Tant qu'il reste des valeurs à décider, le bouton principal devient « Vérifier les 4 restantes » et « Voir le bilan quand même » passe en secondaire. En haut du Bilan et d'Envoyer : « 4 valeurs n'ont pas été vérifiées : 3 resteront masquées, 1 restera visible (« Standard Nautilus »). [Les vérifier] ». | M |
| 6.2 | **« Rendre moins précis » empêche la restauration, et le Bilan ne le dit pas.** Une fois corrigé, le bandeau promet de « retrouver les vraies valeurs dans la réponse ». | Seule mention : une infobulle de la vue tableau (`verify.rs:445`) ; texte du bandeau dans `state/bilan.rs:231` | Sous la correction : « « Païta » devient « Province Sud », « 34 ans » devient « 30 à 39 ans ». Ces valeurs ne reviendront pas dans la réponse de l'IA. » Bandeau : « … sauf celles que vous avez rendues moins précises. » | S |
| 6.3 | **L'accueil dit « Collez sa réponse ici », mais Ctrl+V y crée un document.** Le lendemain, la réponse collée devient un nouveau document à analyser. | `home.rs:41` ; `paste_target` (`app.rs:1098`) ne restaure que si une clé est ouverte | Étape 3 : « Revenez avec la réponse de l'IA : ouvrez votre clé, collez la réponse, les vrais noms reviennent. » Un texte collé qui contient des balises `[PERSONNE_1]` sans clé ouverte affiche « Ce texte contient des balises. [Ouvrir une clé pour le restaurer] [L'ajouter comme document] ». | M |
| 6.4 | **« Masquer aussi dans les prochains dossiers » est faux** : la liste est vidée à la fermeture du dossier. | `close_dossier` : `self.anonymize.always.clear()` (`app.rs:1739`) ; libellé dans `review.rs:782`, carte « Masquées dans tous les dossiers » (`verify.rs:134`) | Tout de suite : garder la liste jusqu'à la fermeture de l'application, et le dire (« Masquer aussi dans les prochains dossiers, jusqu'à la fermeture de l'application »). Ensuite : la bibliothèque chiffrée du lot 9. | S |
| 6.5 | **Des actions destructives ont le style d'une action principale.** « Détruire » (clé expirée) et « Fermer le dossier » sont des boutons verts pleins ; « Annuler » est un lien. Entrée valide la destruction. | `dossier_4c_cle_expiree_1280x800.png`, `dossier_5_fermer_le_dossier_1280x800.png` | Variante « danger » (rouge) ; « Annuler » ou « Conserver la clé » en bouton secondaire, avec le focus par défaut. Un seul bandeau pour la clé expirée. | S |
| 6.6 | **À 900×650, le titre de la file passe sous le bouton « Masquer »** (« « Standard Nautilus » · Sociét… »). Les trois chevrons n'ont pas de libellé. | `dossier_1f_masquees_depliees_900x650.png` (revérifié) | Réserver la largeur des boutons avant de tronquer ; infobulles et libellés « Valeur précédente », « Valeur suivante », « Déplier ». | S |
| 6.7 | **Les compteurs ne concordent pas.** Vérifier dit « 89 masquées » (valeurs distinctes), Envoyé dit « 37 valeurs masquées » par fichier (occurrences). | `send.rs:906` compte `replacements` | « 37 remplacements » par fichier ; « Masquées dans ce document · 30 » dans la colonne de droite. | S |
| 6.8 | **Déposer un dossier** donne « Fichier illisible : il a peut-être été déplacé… ». | `service.rs:219` (`std::fs::read` sur un dossier) | Parcourir le dossier, avec un plafond de nombre et de taille, et ignorer `_masque`, `_anonyme` et `.anonmap`. Puis : « 23 fichiers pris en charge, 4 ignorés ». | S |
| 6.9 | **La documentation promet plus que l'interface.** Le seuil « réglable de 2 à 20 » n'a aucun réglage. Le README ne cite pas `json` ni `log`, qui sont acceptés, et n'indique pas qu'un classeur dont une feuille porte un nom est refusé. | `CONFIDENTIALITE.md:48` ; `textfile.rs:189` ; `part.rs:1007` | Corriger les textes maintenant ; le réglage du seuil vient au lot 10. | S |

## 3. Lot 7 : voir ce qui part (confiance)

| # | Proposition | Preuve | Effort |
|---|---|---|---|
| 7.1 | **« Ce que l'IA verra » devient un sélecteur à deux états** en tête du document, « Mon document \| Ce que l'IA verra », au lieu d'une petite case. Sur l'écran Envoyé, un lien « Voir le texte exact qui sera copié ». | Case décochée entre le nom du fichier et la recherche (`dossier_1_verifier_1280x800.png`) | M |
| 7.2 | **Les valeurs laissées visibles se voient.** Soulignement pointillé neutre et légende « Laissé visible ». Dans la colonne de droite, une liste « Laissées visibles · 3 », comme « Masquées ». Depuis la 2.1.0, les postes sont dans ce cas : sans ce repère, on ne distingue pas un poste « vu et laissé » d'un poste « non vu ». | `Look::Kept` n'est pas dessiné (`document.rs:102`) | M |
| 7.3 | **Le clic sur une valeur se comprend et s'annule.** Légende : « Cliquez sur une valeur pour la laisser visible ou la masquer. Sélectionnez du texte pour en masquer un autre. » Après une bascule, une notification « « Jean Dupont » reste visible partout. [Annuler] ». Il faut d'abord ajouter une action aux notifications (`widgets/toast.rs`). | Seule l'infobulle le dit (`dossier_1e_selection_1280x800.png`) | M |
| 7.4 | **Vue tableau sans pièges.** L'icône œil barré « Ne jamais masquer » passe dans un menu « … » par ligne : la même icône veut dire « Masquer » ailleurs. « Tout décocher » devient « Tout laisser visible », avec confirmation au-delà de 5 lignes. La colonne « Majuscules » devient « Respecter la casse ». | `dossier_1d_vue_tableau_1280x800.png` ; `set_all_visible` | S |
| 7.5 | **Une ligne de consigne en tête de Vérifier, Envoyer et Réponse**, comme le Bilan : « Les valeurs grises seront masquées. Décidez des jaunes à droite. », « Enregistrez les documents masqués, puis collez-les dans votre IA. », « Collez la réponse de l'IA : les vrais noms reviennent. » | Seul le Bilan a un titre et une phrase d'introduction | S |
| 7.6 | **Le Bilan parle d'une seule voix.** Un seul mot, « reconnaissable », au lieu de quatre (« reconnaissables », « se distinguent », « REPÉRABLE », « repérable »). Réécrire « « F » reste lisible » : « Le sexe (« F ») permet de deviner le diagnostic de 2 lignes. » Masquer le repli « (0) ». Préciser « Continuer sans corriger : 3 personnes resteront reconnaissables pour l'IA. » Supprimer la note de bas de carte, coupée par la barre d'action. | `dossier_2_bilan_pleine_page.png` | S |
| 7.7 | **Envoyé dit ce que l'utilisateur fait.** Les cartes deviennent « Joindre les fichiers dans votre IA » et « Coller le texte dans votre IA ». La carte des fichiers reçoit « Copier la phrase à coller avec les fichiers » ; la carte « Explication pour l'IA » du bas disparaît. « 1 image(s) masquée(s) ne pourront pas… » devient « carte-visite.png ne pourra pas être restaurée : gardez l'original. » | `dossier_3b_envoye_pleine_page.png`, `dossier_3c_image_non_restaurable_1280x800.png` | S |
| 7.8 | **Réponse.** Un seul bouton « Enregistrer ▾ » (Document Word, Texte Markdown) au lieu de « .md » et « .docx », qui deviennent deux icônes identiques à 900 px. La balise inconnue s'affiche en ambre, au-dessus des colonnes, et est surlignée dans le texte restauré : « 1 balise ne figure pas dans la clé : [PERSONNE_99]. L'IA l'a peut-être inventée. » | `dossier_4b_reponse_900x650.png` : le bandeau rouge est caché par la barre d'action | S à M |
| 7.9 | **Finitions.** | | S |
| | Pied de page : « Reconnaissance des noms sur cet ordinateur : active », plutôt que « IA : active », qui peut inquiéter. | | |
| | Puce du dossier : une phrase sous chaque destinataire, et une confirmation si l'on change d'objectif après l'enregistrement, ce qui efface le résultat (`apply_goal` remet `report` à zéro). | | |
| | Envoyer : la liste des fichiers qui seront produits ; la carte « Retenir » précise qu'il faut « Noter la phrase de passe » pour ouvrir la clé sur un autre ordinateur. | | |
| | Images : une seule consigne ; « Zone ajoutée 1 » au lieu des pixels ; la valeur à décider surlignée sur l'image. | | |
| | Étapes de l'en-tête à une place fixe : réserver la place d'« Annuler », même grisé. | | |
| | Presse-papiers express : retirer le compteur « 0 / 1 », comme dans Vérifier. | | |
| | Ajouter les captures manquantes : forme moins précise, reprise d'un dossier. | | |

## 4. Lot 8 : mieux repérer en Nouvelle-Calédonie

| # | Proposition | Preuve | Effort |
|---|---|---|---|
| 8.1 | **Noms et prénoms du Pacifique dans les dictionnaires.** Ajouter `noms_pacifique.txt` et `prenoms_pacifique.txt`, des listes de fréquence avec leur source et leur licence, sans aucun annuaire. Compléter le jeu de contrôle `tools/model/controle` par des cas calédoniens fictifs, et mesurer avant et après. | 0 patronyme sur 29 testés dans `noms.txt` (Insee, France et DOM) ; « Kaloï » des exemples absent ; rappel des personnes de 70,6 % hors français en Lite (`tests/baseline-ia.json`) | M |
| 8.2 | **Identifiants reconnus par leur libellé dans le texte libre.** N° CAFAT, client, contrat, facture, commande, passeport, carte d'identité, permis, RPPS, `@pseudo` après un nom de réseau, coordonnées GPS. Le type `Identifiant` existe déjà, donc aucun contrat ne change. Chaque libellé a son cas piège dans `exemples/attendu.json`. | Seuls matricule, agent et n° de dossier sont reconnus (`quasi.rs:268`) ; le CAFAT n'est reconnu qu'en en-tête de colonne (`columns.rs:142`) | S à M |
| 8.3 | **Restauration plus tolérante.** La forme sans crochets (`PERSONNE_1`, fréquente dans les tableaux) est restaurée seulement si la balise est dans la clé et entourée de séparateurs. Prévoir des alias anglais (`[PERSON_1]`) et les listes dans un seul crochet (`[PERSONNE_1, PERSONNE_2]`). Ces restaurations sont signalées « avec réserve ». | `crates/anon-replace/src/tags.rs` : `one("PERSONNE_1", false) == None` | S à M |

## 5. Lot 9 : travailler au quotidien

| # | Proposition | Preuve | Effort |
|---|---|---|---|
| 9.1 | **Une bibliothèque de termes chiffrée**, « Toujours masquer » et « Ne jamais masquer », conservée d'une session à l'autre. Même conteneur chiffré que la clé, phrase dans le trousseau, import et export pour la partager entre collègues. C'est la suite de 6.4. | Listes en mémoire seulement (`anonymize.rs:495`, `:557`) | M |
| 9.2 | **Un texte pour l'IA qui garde les tableaux** : un tableau Markdown construit depuis `TableData`, passé par le `Replacer` et le contrôle de fuite. Un indicateur « environ N mots » sur le bouton de copie, et une copie en plusieurs parties pour les longs dossiers. | `Engine::export_text` assemble les blocs ligne par ligne (`engine.rs:910`) | M |
| 9.3 | **Noms de feuilles de tableur remplacés** par `PERSONNE_1` (Excel interdit les crochets), avec gestion des doublons et des formules qui citent la feuille. Le contrôle de fuite reste bloquant. | Aujourd'hui, le fichier entier est refusé (`part.rs:1007`, test `cas.rs:319`) | M |
| 9.4 | **Réponse restaurée en Word mis en forme** (titres, gras, listes, tableaux simples), et `.odt` en plus. Copie avec mise en forme en option. | `newdoc.rs` : « un paragraphe par ligne, sans mise en forme » | M |
| 9.5 | **Formats** : `.srt` et `.vtt` (transcriptions de visioconférence) dans le gestionnaire de texte (S). Puis `.html` et `.rtf`, avec décodage des entités (M). | `error.rs:49` : « format non pris en charge » | S puis M |
| 9.6 | **Écran « À propos »** : version, édition, licence, limites connues, lien « Voir les publications » ouvert dans le navigateur à la demande, sans aucun appel réseau de l'application. En édition Lite, une pastille dans l'en-tête : « Les noms de personnes et de sociétés sont repérés avec moins de fiabilité. Relisez avec soin. » | Ni la version ni l'édition ne sont visibles ; rappel des sociétés de 30 % en Lite | S |

## 6. Lot 10 : organisation et délégué à la protection des données

| # | Proposition | Preuve | Effort |
|---|---|---|---|
| 10.1 | **Seuil de groupe réglable** dans le Bilan (5 d'office, 3, 10, 20). Sous 5, la mention « moins prudent » s'affiche, et la fiche reprend la valeur. | `AssessSettings.k_min` existe sans réglage dans l'interface | S |
| 10.2 | **Fiche d'évaluation plus utile** : un modèle mémorisé (organisation, base légale, finalité), l'empreinte SHA-256 de chaque fichier produit, un rappel de réévaluation en `.ics`. Un registre CSV local, désactivé par défaut et sans nom de fichier sauf choix explicite. | `fiche.rs` : champs à ressaisir, aucun lien fiche-fichier | M |
| 10.3 | **« Mes clés »** : la liste des `.anonmap` du dossier des clés, leur échéance quand la phrase est dans le trousseau, leur destruction confirmée, un rappel des clés échues. | L'échéance n'est vue qu'à l'ouverture d'une clé | M |
| 10.4 | **Réglages d'organisation** dans un fichier facultatif posé à côté de l'exécutable : destinataire, durée de conservation, dossier des clés, seuil, bibliothèque commune. Ce n'est pas une frontière de sécurité, et il faut le dire. | Préférences par utilisateur seulement (`prefs.rs`) | M |

## 7. Lot 11 : diffusion et qualité

| # | Proposition | Preuve | Effort |
|---|---|---|---|
| 11.1 | **Signer les exécutables** (Authenticode sous Windows, notarisation Apple). Conditions et coût à étudier ; régénérer les empreintes du site après signature. | Le README demande de passer SmartScreen et Gatekeeper ; « Exécutables non signés » (`release.yml:219`) | M (démarches) |
| 11.2 | **Recette des fichiers produits** : ouverture par LibreOffice en ligne de commande dans la CI, validateur OOXML. **Recette macOS** écrite et déroulée avant chaque version. | Le README avoue : jamais testé dans Microsoft Office ni sur macOS | S à M |
| 11.3 | **Accessibilité** : zoom par Ctrl+plus, Ctrl+moins et Ctrl+0, retenu dans les préférences. Recettes NVDA et VoiceOver. Limiter les touches d'une lettre (M, V, S, P) au focus de la file, pour les lecteurs d'écran (WCAG 2.1.4). | `TEXT_SIZE` est une constante (`document.rs:34`) | S à M |
| 11.4 | **Mesures sur gros fichiers** (PDF de 100 pages, classeur de 100 000 lignes), estimation de durée avant un OCR long, analyse en parallèle sous plafond de mémoire. | Aucun banc d'essai ; un seul fil de travail | M |

## 8. Reporté ou à débattre

- **Noms fictifs à la place des balises** (déjà reporté par `PLAN.md`, §11). L'IA rédige mieux avec un vrai nom, mais la restauration devient ambiguë et un faux nom peut coïncider avec un vrai. À garder en option, désactivée d'office, et seulement après le lot 8.
- **Fichiers protégés par mot de passe** : M pour les PDF, L pour les fichiers Office. Le fichier produit sera en clair, et aucun contenu déchiffré ne doit toucher le disque.
- **Courriels `.eml`** avec pièces jointes : L.
- **Mettre un dossier en pause** dans un fichier chiffré : à faire après la bibliothèque du lot 9, avec le même conteneur.

## 9. À ne pas faire

- Mise à jour automatique, télémétrie, rapport de plantage ou appel à une IA depuis l'application (invariant 1). Seule exception : un lien ouvert dans le navigateur à la demande.
- Une liste, une bibliothèque ou un dossier de travail enregistrés en clair, même « juste les termes » (invariant 6).
- Assouplir le contrôle de fuite pour débloquer un cas pénible : on transforme la valeur, on ne la tolère pas (invariant 2).
- Une clé maître ou une récupération du mot de passe par un tiers : cela casserait la promesse « personne ne peut ouvrir la clé sans lui ».
- Des listes nominatives de personnes réelles (élus, annuaires) pour améliorer le rappel : seulement des fréquences issues de statistiques publiques.
- Un badge « anonymisé » hors du verdict calculé (invariant 9).
- De plus gros modèles d'IA sans mesurer la mémoire : 8 Go restent la limite du public visé.

## 10. Décisions à prendre

1. **Valeurs non vérifiées (6.1)** : avertir et laisser continuer (recommandé), ou bloquer tant que la file n'est pas vide.
2. **Bibliothèque de termes (9.1)** : un nouveau secret à protéger (phrase dans le trousseau) et un fichier à partager entre collègues. À valider, avec sa mention dans `CONFIDENTIALITE.md`.
3. **Signature (11.1)** : budget annuel et démarches administratives au nom de Skazy Formation.
4. **Aperçu (7.1)** : actif par défaut au premier lancement, ou laissé au choix de l'utilisateur.
5. **Séance avec cinq débutants** : avant le lot 7, pour confirmer les constats déduits.
