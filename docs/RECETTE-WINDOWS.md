# Recette Windows

À dérouler avant chaque version, sur un vrai poste Windows 10 ou 11, avec les exécutables téléchargés depuis la page des versions (pas avec un exécutable compilé sur place : la recette vérifie aussi ce que voit l'utilisateur au téléchargement). Une case non cochée bloque la publication, ou est notée dans les notes de version avec sa raison.

Recopiez cette liste dans le ticket de la version et cochez au fur et à mesure. Une partie est faite automatiquement par la CI : ouverture des fichiers produits par LibreOffice (tâche « Recette Office ») ; elle ne remplace pas l'ouverture dans Microsoft Office ci-dessous.

## Préparation

- [ ] Version : ____  Édition : complète (`Anonymiseur.exe`) / Lite (`Anonymiseur-Lite.exe`)
- [ ] Poste : Windows ____, mise à l'échelle de l'écran ____ %, NVDA version ____
- [ ] Empreinte vérifiée : `Get-FileHash .\Anonymiseur.exe -Algorithm SHA256`, identique à `SHA256SUMS` de la publication
- [ ] Préférences d'une version précédente effacées pour un premier lancement réel : `%APPDATA%\Anonymiseur\`

## Premier lancement et SmartScreen

- [ ] **Non signé** : SmartScreen avertit ; « Informations complémentaires », puis « Exécuter quand même » l'ouvre, comme l'écrit le README. Si Smart App Control bloque, Propriétés, « Débloquer » permet l'ouverture.
- [ ] **Signé** (secrets présents, voir [SIGNATURE.md](SIGNATURE.md)) : Propriétés, onglet « Signatures numériques » : signataire Skazy Formation (ou le service choisi), horodatage présent ; `Get-AuthenticodeSignature .\Anonymiseur.exe` répond « Valid ». Noter si SmartScreen avertit encore (réputation en cours d'acquisition).
- [ ] L'exécutable démarre sans installer quoi que ce soit, depuis le dossier Téléchargements comme depuis une clé USB.
- [ ] L'en-tête montre l'édition attendue (pastille « Lite » pour l'édition Lite) ; le pied de page dit si la reconnaissance des noms est active.
- [ ] Aucune connexion réseau : Moniteur de ressources, onglet Réseau, aucun échange d'Anonymiseur pendant toute la recette.

## Glisser-déposer

- [ ] Des fichiers glissés depuis l'Explorateur sur l'accueil sont ajoutés au dossier et analysés.
- [ ] Un dossier glissé est parcouru, sous-dossiers compris.
- [ ] Un fichier non pris en charge est refusé avec son motif, sans bloquer les autres.
- [ ] Une clé `.anonmap` glissée sur l'accueil mène à l'étape Réponse.
- [ ] Le voile de dépôt apparaît au survol et disparaît si l'on ressort de la fenêtre.

## Raccourcis globaux

- [ ] Depuis le Bloc-notes, un texte copié puis Ctrl+Alt+M : la notification « Anonymiseur · presse-papiers » apparaît et le presse-papiers contient le texte masqué.
- [ ] Ctrl+Alt+R restaure la réponse copiée avec la clé ouverte.
- [ ] Si une autre application a déjà pris Ctrl+Alt+M, Anonymiseur le signale au lieu de rester muet.
- [ ] Désactivés depuis la palette de commandes (Ctrl+K), les raccourcis ne font plus rien dans les autres applications ; le réglage est retenu au lancement suivant.
- [ ] La copie masquée n'apparaît pas dans l'historique du presse-papiers (Windows+V).

## Gestionnaire d'identification (trousseau)

- [ ] À l'étape Envoyer, « Retenir sur cet ordinateur » : une entrée « Anonymiseur » apparaît dans le Gestionnaire d'identification, Informations d'identification Windows.
- [ ] La clé se rouvre ensuite à l'étape Réponse sans saisir la phrase.
- [ ] « Mes clés » : détruire une clé retire aussi sa phrase du Gestionnaire d'identification.
- [ ] La bibliothèque de termes conservée se rouvre en silence au lancement suivant.

## Mode sombre et contraste

- [ ] Thème « Système » : l'application suit Paramètres, Personnalisation, Couleurs, y compris quand on bascule pendant qu'elle est ouverte.
- [ ] Thèmes « Clair » et « Sombre » forcés depuis l'en-tête : tous les écrans restent lisibles (accueil, Vérifier, Bilan, Envoyer, Réponse, palette, F1, À propos, Mes clés, bibliothèque).
- [ ] Thème de contraste de Windows activé : noter ce qui devient illisible.

## Mise à l'échelle et zoom

- [ ] Écran à 100 %, 150 % et 200 % de mise à l'échelle : texte net, rien de coupé à la taille minimale de la fenêtre (900 × 650).
- [ ] Fenêtre déplacée entre deux écrans de mises à l'échelle différentes : pas de flou durable ni de taille qui saute.
- [ ] Zoom de l'interface : Ctrl+plus jusqu'à 200 %, Ctrl+moins jusqu'à 80 %, Ctrl+0 revient à 100 % ; Ctrl+molette fait de même ; l'échelle est retenue au lancement suivant.

## Enregistrement, restauration, fiche PDF

- [ ] « Essayer avec des exemples » crée `Documents\Anonymiseur\Exemples` et ouvre le dossier.
- [ ] Parcours complet : Vérifier, Bilan, Envoyer avec une clé ; les fichiers produits sont dans le dossier choisi.
- [ ] Les fichiers Word, Excel et PowerPoint produits s'ouvrent dans **Microsoft Office** sans message de réparation ni contenu illisible ; les fichiers OpenDocument dans LibreOffice.
- [ ] Le PDF produit et la fiche d'évaluation PDF s'ouvrent dans Edge et dans Acrobat Reader ; les balises sont lisibles.
- [ ] Réponse : `reponse-ia-exemple.md` collé puis restauré ; l'export `.docx` s'ouvre dans Word.
- [ ] Une analyse longue (PDF scanné de plus de 20 pages) annonce « Lecture des pages scannées : environ N minutes » ; Échap l'arrête en quelques secondes.

## NVDA

Lancer NVDA, naviguer au clavier (Tab, flèches), sans souris.

- [ ] **Accueil** : chaque bouton est annoncé par son nom (dont « Essayer avec des exemples »), l'objectif et le destinataire aussi ; aucun contrôle n'est annoncé « bouton » sans nom.
- [ ] **File « À décider »** (Vérifier) : la valeur courante, son type et ses boutons « Masquer », « Laisser visible », « Suivante », « Précédente » sont annoncés ; M, V, S et P agissent quand le focus est dans le document ou dans la file, jamais dans le champ de recherche ni sur un autre bouton.
- [ ] Préférence « Raccourcis d'une seule touche » (panneau F1) décochée : M, V, S et P ne font plus rien ; recochée, ils reviennent.
- [ ] **Bilan** : les trois questions, le verdict et « Tout corriger » sont annoncés ; les notifications (« Masquée », « Annuler ») sont lues.
- [ ] Le panneau des raccourcis (F1) et la palette (Ctrl+K) se lisent en entier.
- [ ] Même parcours rapide avec le Narrateur (Ctrl+Windows+Entrée).

## Fin

- [ ] Préférences retenues après fermeture et réouverture (thème, destinataire, taille de fenêtre, zoom).
- [ ] Rien d'écrit en clair hors des dossiers choisis : `%APPDATA%\Anonymiseur\` ne contient que `preferences.json` ; `Documents\Anonymiseur\` ne contient que les clés, la bibliothèque de termes chiffrée si elle a été conservée, les exemples et, s'il a été activé, le registre des traitements.
- [ ] Problèmes relevés et leurs tickets : ____
