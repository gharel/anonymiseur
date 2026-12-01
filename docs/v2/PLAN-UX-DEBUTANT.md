# Anonymiseur : plan UX pour un utilisateur débutant

Audit du 1er décembre 2026, version 2.0.3. Mené sur les captures de référence (`app/tests/snapshots`, 1280×800, 900×650, pleine page) et sur le code de l'interface (`app/src/ui`). Il complète la section 5 de [PLAN.md](PLAN.md), dont les corrections sont en place.

## 1. Diagnostic

La V2 a réglé les défauts de structure de la V1 : une seule boucle, la vérification dans le document, une correction pour chaque alerte, l'annulation. L'application reste pourtant difficile pour un débutant, pour une raison principale : **elle montre au même niveau ce dont le débutant a besoin et ce dont l'expert ou le délégué à la protection des données a besoin.**

La question du débutant tient en une ligne : « Mon texte est-il sûr à coller dans l'IA, et comment je récupère sa réponse avec les vrais noms ? ». Pour y répondre, le parcours actuel lui fait croiser :

- **plus de 20 notions** : objectif, destinataire, à décider, garder, catégories, indices, vue tableau, bilan, isolement, recoupement, déduction, groupe, indice visible, rendre moins précis, contexte de l'envoi, clé de restauration, phrase de passe, nouvelle clé ou reprendre une clé, conservation, dossier de la clé, fiche d'évaluation, base légale, finalité, risques acceptés, consigne, balise, session ;
- **8 raccourcis affichés** sur l'écran Vérifier (Ctrl+K, Ctrl+Z, M, G, J, K, Ctrl+Entrée, F1) ;
- **4 bandeaux fixes** (en-tête, barre du dossier, barre d'action, barre d'état) qui occupent 228 px sur 800, soit 29 % de la hauteur ;
- **13 réglages ou champs** sur l'écran Envoyer, aucun obligatoire, avant le bouton qui produit les fichiers.

## 2. Constats

### Bloquants : le débutant perd son travail ou laisse passer une donnée

| # | Écran | Constat | Effet sur un débutant |
|---|---|---|---|
| B1 | Tous | « Nouvelle session », dans la barre d'état, toujours visible, efface le dossier, les décisions et la clé en mémoire **en un clic, sans confirmation ni annulation** (`app.rs:2041`, `new_session`). | « Session » ne veut rien dire pour lui. Il clique pour « recommencer un document » et perd tout ; après l'envoi, il perd la clé ouverte et doit retrouver une phrase de passe qu'il n'a pas notée. |
| B2 | Vérifier, presse-papiers | Le bouton « Garder » signifie « laisser visible » (le code lui-même écrit « gardée visible », `review.rs:846`). | Il lit « garder le masquage ». Il fait l'inverse de ce qu'il veut, et la valeur part en clair. C'est le seul endroit où une erreur de vocabulaire provoque une fuite. |
| B3 | Envoyer | La phrase de passe est générée, affichée une fois, « Retenir sur cet ordinateur » est décoché par défaut (`state/anonymize.rs:276`), et la consigne « Notez-la en lieu sûr » est en petit gris. | Tant que l'application reste ouverte, la clé est en mémoire et tout marche. S'il la ferme avant la réponse de l'IA, cas courant, la restauration est impossible. |
| B4 | Bilan | Le bandeau dit « Corrigez-les avant l'envoi » puis « Vous pouvez envoyer » (`state/bilan.rs:190`). « Tout corriger » est sous la ligne de flottaison en 1280×800, alors que « Continuer » est le bouton principal visible. | Deux consignes contraires, et le bouton visible est celui qui ne corrige pas : il continue sans corriger. |

### Majeurs : le débutant ne comprend pas ce qu'on lui demande

| # | Écran | Constat |
|---|---|---|
| M1 | Bilan | Vocabulaire du CEPD et du k-anonymat livré tel quel : « Isolement », « Recoupement », « Déduction », « Groupe de 1 ligne, moins de 5 », « 1 indice visible », « « F » reste lisible », « patients.xlsx · Patients · groupe 2 ». Trois lignes répètent le même problème (groupes 2, 4 et 6, corrigés par la même action). |
| M2 | Envoyer | 13 réglages ou champs empilés avant l'action, dont 4 champs juridiques (base légale, finalité, risques acceptés, justification). Aucun n'est utile au débutant ; tous ont une valeur par défaut. |
| M3 | Tous | Deux sélecteurs globaux sur chaque écran du dossier (« Objectif », « Pour ») ; le destinataire est demandé une seconde fois dans le Bilan. Le destinataire change le verdict, mais rien n'aide à le choisir. |
| M4 | Vérifier | Le texte que l'IA recevra, avec ses balises, n'est jamais montré avant la production des fichiers. Le soulignement gris « masqué » est discret : le débutant ne peut pas constater le résultat. |
| M5 | Tous | Une puce de raccourci sur presque chaque bouton, et le champ « Commandes Ctrl+K » en tête de fenêtre. J et K suivent une convention d'éditeur Vim. Ces puces prennent la place des explications. |
| M6 | Vérifier | La barre d'action annonce en gras « Bilan : 8 personnes restent reconnaissables » pendant la vérification, avant le bilan. Deux compteurs ne concordent pas : « 0 / 2 » dans la file (ce document) et « 5 à décider » en bas (le dossier). En 900×650, le message est tronqué (« Bilan : 8 personnes restent … »). |
| M7 | Accueil | « Anonymiser définitivement » a le même poids que « Masquer pour l'IA ». Le mot « définitivement » sonne plus sûr : le débutant le choisit « pour être tranquille » et découvre à la fin qu'il ne peut pas remettre les vrais noms dans la réponse. |
| M8 | Vérifier | Après une sélection, « Masquer partout » et « Toujours masquer » sont côte à côte. La différence (ce dossier, ou aussi tous les prochains) n'est pas dite. |
| M9 | Vérifier | La liste « Catégories » a des pastilles de couleur et des nombres qui ressemblent à des filtres, mais elle ne réagit pas au clic (`review.rs:330`, `Sense::hover`), et ces couleurs n'apparaissent nulle part dans le document (gris ou jaune seulement). |

### Mineurs : défauts visibles

| # | Écran | Constat |
|---|---|---|
| m1 | Vérifier, image | « 0 fois dans le dossier » pour une valeur trouvée seulement dans une image (`review.rs:853`). |
| m2 | Vérifier | Quand la liste « Masquées » est dépliée, la carte de décision est coupée et le bouton « Masquer » à moitié caché (capture `dossier_1b_moins_precis`). |
| m3 | Réponse | Mauvais mot de passe : « les deux cas sont indiscernables par construction ». |
| m4 | Envoyer | « Copier le texte et la consigne » : « consigne » n'est pas expliqué ; la carte « Consigne pour l'IA » arrive plus bas, après la liste des fichiers. |
| m5 | Accueil | La boucle (masquer, coller dans l'IA, restaurer la réponse) n'apparaît qu'après le dépôt d'un fichier, sous forme d'étapes sans explication. |

### À garder

La zone de dépôt et « Essayer avec des exemples » ; la file « À décider » avec passage automatique à la suivante ; la réponse et sa version restaurée côte à côte ; « Tout reste sur votre ordinateur » ; l'annulation Ctrl+Z ; la confirmation de « Détruire la clé » ; le presse-papiers express et la palette pour les habitués ; les contrastes vérifiés par test.

## 3. Principes

1. **Une question par écran** pour le débutant : Vérifier, « Qu'est-ce qui doit rester caché ? » ; Bilan, « Peut-on encore reconnaître quelqu'un ? » ; Envoyer, « Où est ce que je colle dans l'IA ? » ; Réponse, « Collez la réponse ».
2. **Tout réglage a une valeur par défaut sûre et se replie** sous « Options ». Le débutant ne doit jamais ouvrir un réglage pour finir le parcours.
3. **Les mots décrivent ce que fait l'utilisateur**, pas la doctrine. Les termes du CEPD restent dans la fiche d'évaluation et dans les infobulles.
4. **Les raccourcis restent, mais discrets** : infobulles, panneau F1, palette ; aucune puce sur les boutons.
5. **Aucune perte sans retour** : une action qui efface le travail se confirme ou s'annule.
6. Les invariants d'`AGENTS.md` s'appliquent, en particulier le 8 (textes) et le 9 (le mot « anonyme »).

## 4. Lots

Taille : S (moins d'une journée), M (un à deux jours), L (trois jours ou plus). Chaque lot suit la définition de « terminé » d'`AGENTS.md` ; les captures modifiées sont relues une à une.

### Lot 1 : ne plus perdre de travail ni de donnée (B1 à B4) — M

1. **« Nouvelle session » devient « Fermer le dossier »**, quitte la barre d'état pour la barre du dossier, et demande confirmation quand il y a des décisions ou une clé ouverte : « Fermer le dossier ? Les décisions non enregistrées et la clé ouverte seront oubliées. » Test : le clic seul ne vide plus le dossier.
2. **« Garder » devient « Laisser visible »** partout (file, tableau, presse-papiers express, palette, annonces pour lecteur d'écran). Touches de la file : M masque, V laisse visible, S passe à la suivante, P revient à la précédente (G, J, K et / disparaissent ; voir lot 4, point 4). Test : aucun libellé « Garder » dans l'arbre d'accessibilité des écrans.
3. **Phrase de passe : les deux possibilités, au choix.** Le bloc « Clé de restauration » de l'écran Envoyer pose la question « Comment voulez-vous rouvrir la clé plus tard ? » avec deux cartes, comme le choix de l'objectif sur l'accueil :
   - **Retenir sur cet ordinateur** (sélectionnée par défaut) : « Recommandé. Rien à noter : la clé s'ouvre sur cet ordinateur, avec votre compte. » La phrase de passe est rangée dans le trousseau du système ; « Afficher la phrase de passe » reste disponible en lien discret.
   - **Noter la phrase de passe** : « Pour rouvrir la clé sur un autre ordinateur. Sans elle, la réponse de l'IA ne pourra pas être restaurée. » La phrase s'affiche en grand avec « Copier » et « Générer une autre », le lien « Choisir votre propre mot de passe », et la case « J'ai noté la phrase de passe ». Tant qu'elle n'est pas cochée, « Masquer et enregistrer » est désactivé et la barre d'action dit : « Cochez « J'ai noté la phrase de passe » pour continuer. »

   Le fichier de clé reste chiffré et rangé à part dans les deux cas ; une personne qui ouvre votre compte a déjà accès aux documents d'origine.
4. **Bilan, un seul message** : s'il reste des personnes reconnaissables, le bouton principal de la barre d'action devient « Tout corriger » ; « Continuer sans corriger » passe en secondaire. Le bandeau devient : « 3 personnes restent reconnaissables. Tout corriger les rend moins précises ; vous pourrez annuler (Ctrl+Z). » Une fois corrigé, le bouton principal redevient « Continuer ».

### Lot 2 : défauts visibles (m1, m2, m3) — S

1. Valeur trouvée dans une image : « dans carte-visite.png » au lieu de « 0 fois dans le dossier ».
2. Colonne de droite : la liste « Masquées » défile dans sa propre zone ; la carte de décision garde toujours ses deux boutons visibles. Capture de non-régression avec la liste dépliée.
3. Mot de passe refusé : « Mot de passe incorrect. Vérifiez les majuscules et les tirets. Si le mot de passe est juste, le fichier de clé est abîmé. »

### Lot 3 : des mots simples (M1, M6, M8, m4) — M

1. **Bilan** : les trois critères deviennent trois questions, avec le terme du CEPD en infobulle.

   | Aujourd'hui | Demain |
   |---|---|
   | Isolement : 9 personnes protégées · 3 isolables | Repérer quelqu'un : 3 personnes sur 12 se distinguent encore |
   | Recoupement : Aucun identifiant stable | Relier à d'autres fichiers : aucun numéro ni identifiant ne reste |
   | Déduction : Aucune donnée sensible liée à une personne isolable | Deviner une information : aucune donnée de santé, d'opinion ou de religion liée à elles |

2. **Points à corriger regroupés par correction**, non par groupe : « patients.xlsx : 3 lignes sont seules à avoir leur combinaison de sexe, d'âge et de commune (il en faut au moins 5 pareilles). Correction : remplacer l'âge par une tranche et la commune par sa province (19 valeurs). [Appliquer] ».
3. **Vérifier** : la barre d'action parle de la vérification, pas du bilan : « 5 valeurs à vérifier · 94 masquées ». Un seul compteur dans la file : « 2 dans ce document · 5 en tout ».
4. **Sélection** : « Masquer partout » reste seul ; « Toujours masquer » passe dans un menu « … » sous le libellé « Masquer aussi dans les prochains dossiers ».
5. **Envoyer** : « Copier le texte et la consigne » devient « Copier le texte pour l'IA », avec en dessous : « Une phrase est ajoutée au début pour que l'IA garde les mots entre crochets. »
6. **Test de vocabulaire** : un test `egui_kittest` parcourt l'arbre d'accessibilité de chaque écran du parcours et échoue si un libellé visible contient un terme réservé aux infobulles ou à la fiche : isolement, recoupement, déduction, session, consigne, groupe, indiscernable, garder. La liste vit dans le test. « Balise » reste permis : c'est le mot du README pour `[PERSONNE_1]`.
7. **Envoyé** : « Ouverte en mémoire jusqu'à la fin de la session » devient « Ouverte jusqu'à la fermeture de l'application ».

### Lot 4 : montrer moins (M2, M3, M5, M9) — L

1. **Envoyer** : un seul bloc « Enregistrement », une ligne par réglage avec sa valeur par défaut et « Modifier » : fichiers masqués, clé (dossier, 12 mois, retenue sur cet ordinateur). « Nouvelle clé / Reprendre une clé » et « Saisir votre mot de passe » passent dans « Modifier ».
2. **Fiche d'évaluation** : quitte l'écran Envoyer pour l'écran suivant (fichiers produits), repliée sous « Pour votre délégué à la protection des données : fiche d'évaluation (facultatif) ».
3. **En-tête** : « Objectif » et « Pour » fusionnent en une seule puce « Masquer pour l'IA · Assistant IA grand public », qui ouvre un panneau ; le destinataire n'est plus redemandé dans le Bilan, et les trois questions facultatives s'y replient sous « Préciser le contexte (facultatif) ». La barre du dossier rejoint l'en-tête : un bandeau de moins.
4. **Raccourcis revus.** L'application n'a pas encore d'utilisateurs habitués : le jeu de touches est refait pour un débutant, sans alias de compatibilité. Plus aucune puce de raccourci sur les boutons ; chaque raccourci reste dans l'infobulle de son bouton (« Voir le bilan (Ctrl+Entrée) »), le panneau F1 et la palette. Le champ « Commandes » devient une icône de recherche, infobulle « Commandes (Ctrl+K) ».

   | Touches | Action | Changement |
   |---|---|---|
   | Ctrl+O | Ajouter des fichiers | inchangé |
   | Ctrl+V | Coller : un texte devient un document ; après l'enregistrement des fichiers, la réponse de l'IA est collée et restaurée | remplace aussi Ctrl+Maj+V |
   | Ctrl+Z ; Ctrl+Y ou Ctrl+Maj+Z | Annuler ; rétablir | Ctrl+Y ajouté (usage Windows) |
   | Ctrl+F | Rechercher dans le document ou le tableau | « / » retiré |
   | Ctrl+Entrée | Action principale de l'écran | inchangé |
   | Échap | Arrêter le traitement en cours, sinon revenir | inchangé |
   | M, V | Masquer, laisser visible la valeur à décider | G devient V |
   | S, P | Valeur à décider suivante, précédente | J et K retirés |
   | Flèches, Espace ; Maj+flèches | Parcourir les valeurs du texte, masquer ou démasquer ; étendre la sélection | inchangé |
   | Ctrl+K | Palette de commandes | inchangé, plus affiché en tête |
   | Ctrl+Alt+M, Ctrl+Alt+R | Masquer, restaurer le texte copié, depuis toute application | inchangé |
   | F1 | Liste des raccourcis | inchangé |

   Ctrl+1 à Ctrl+4 (aller à une étape) sont retirés : les étapes se cliquent dans l'en-tête. Le panneau F1 classe les touches en trois groupes : « Partout », « Pendant la vérification », « Depuis une autre application ».
5. **Catégories : retirées de l'écran Vérifier.** La liste ne réagit pas au clic, ses couleurs n'apparaissent pas dans le document, et la vue tableau filtre déjà par catégorie (« Personnes (24) », « Lieux (13) »…). Des filtres dans la vue document auraient ajouté un état caché (« où sont passés mes surlignages ? ») : la colonne de gauche ne garde que la liste des documents et le bouton « Vue tableau ».
6. **Budget d'écran** : un test compte, pour chaque écran en 1280×800, les contrôles interactifs hors document et les puces de raccourci, et échoue au-delà d'un plafond fixé après ce lot. Il empêche l'interface de se recharger au fil des versions.

### Lot 5 : comprendre ce qui se passe (M4, M7, m5) — M

1. **Aperçu « Ce que l'IA verra »** : une bascule dans la vue document de Vérifier, et dans la fenêtre du presse-papiers express, affiche le texte avec ses balises à la place des valeurs, tel qu'il partira.
2. **Accueil** : sous le titre, la boucle en trois temps, sans étapes techniques : « 1. Déposez ou collez votre document. 2. Copiez la version masquée dans votre IA. 3. Collez sa réponse ici : les vrais noms reviennent. »
3. **Objectif** : « Masquer pour l'IA » reste sélectionné par défaut ; la carte « Anonymiser définitivement » dit sa conséquence en termes d'usage : « Pour publier ou partager un document. La réponse d'une IA conservera les balises : les vrais noms ne reviendront pas. »

## 5. Ordre et vérification

1. Lots 1 et 2 d'abord : ils corrigent des pertes et des fuites, sans changer la structure.
2. **Séance de test courte** avant le lot 4 : le protocole de [PLAN.md](PLAN.md) section 8 n'a pas encore été mené. Cinq apprenants sans profil technique, sur les exemples, trois tâches (préparer le contrat pour une IA, restaurer une réponse, rouvrir la clé le lendemain), à voix haute. Noter où chacun hésite. Ce sont ces hésitations qui doivent fixer le détail des lots 3 à 5.
3. Lots 3, 4 et 5, puis une seconde séance avec les mesures de la section 8 (SUS, 2 minutes jusqu'au premier fichier prêt).

Cible pour le débutant après les cinq lots : moins de 10 notions croisées sur le parcours, aucune puce de raccourci sur les boutons, aucun réglage à ouvrir pour finir, 3 bandeaux fixes.

## 6. Décisions

Prises le 1er décembre 2026 :

1. **Phrase de passe** : les deux possibilités sont proposées à l'utilisateur, « Retenir sur cet ordinateur » sélectionnée par défaut (lot 1, point 3).
2. **Raccourcis** : aucun utilisateur habitué, le jeu de touches est refait sans alias (lot 4, point 4).
3. **Catégories** : retirées de l'écran Vérifier, le filtre reste dans la vue tableau (lot 4, point 5).
4. **Ordre** : les cinq lots s'enchaînent, en commençant par le lot 1. La séance de test de la section 5 reste à organiser par l'équipe Skazy.
