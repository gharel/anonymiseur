# Recette macOS

À dérouler avant chaque version, sur un vrai Mac, avec l'archive téléchargée depuis la page des versions (pas avec un exécutable compilé sur place : la recette vérifie aussi ce que voit l'utilisateur au téléchargement). Une case non cochée bloque la publication, ou est notée dans les notes de version avec sa raison.

Recopiez cette liste dans le ticket de la version et cochez au fur et à mesure.

## Préparation

- [ ] Version : ____  Édition : complète (Apple Silicon) / Lite (Intel)
- [ ] Mac : modèle ____, macOS ____, écran Retina oui / non
- [ ] Empreinte de l'archive vérifiée : `shasum -a 256 Anonymiseur-macos-arm64.zip`, identique à `SHA256SUMS` de la publication
- [ ] Préférences d'une version précédente effacées pour un premier lancement réel : `~/Library/Application Support/Anonymiseur/`

## Premier lancement et Gatekeeper

- [ ] L'archive se décompresse par un double-clic ; le paquet s'appelle « Anonymiseur » (ou « Anonymiseur Lite ») et a l'icône de la charte.
- [ ] Paquet glissé dans Applications, puis ouvert par un double-clic.
- [ ] **Non notarisé** : Gatekeeper refuse ; Réglages Système, Confidentialité et sécurité, « Ouvrir quand même » l'ouvre, comme l'écrit le README.
- [ ] **Notarisé** (secrets Apple présents, voir [SIGNATURE.md](SIGNATURE.md)) : seule la question « téléchargée depuis Internet » apparaît ; `spctl --assess --type execute --verbose /Applications/Anonymiseur.app` répond « accepted, source=Notarized Developer ID ».
- [ ] L'en-tête montre l'édition attendue (pastille « Lite » pour l'édition Lite) ; le pied de page dit si la reconnaissance des noms est active.
- [ ] Aucune connexion réseau : Moniteur d'activité, onglet Réseau, aucun octet envoyé par Anonymiseur pendant toute la recette.

## Glisser-déposer

- [ ] Des fichiers glissés depuis le Finder sur l'accueil sont ajoutés au dossier et analysés.
- [ ] Un dossier glissé est parcouru, sous-dossiers compris.
- [ ] Un fichier non pris en charge est refusé avec son motif, sans bloquer les autres.
- [ ] Une clé `.anonmap` glissée sur l'accueil mène à l'étape Réponse.
- [ ] Le voile de dépôt apparaît au survol et disparaît si l'on ressort de la fenêtre.

## Raccourcis globaux et autorisations

- [ ] Depuis TextEdit, un texte copié puis Cmd+Option+M : la notification « Anonymiseur · presse-papiers » apparaît et le presse-papiers contient le texte masqué.
- [ ] Cmd+Option+R restaure la réponse copiée avec la clé ouverte.
- [ ] Noter si macOS demande une autorisation (Accessibilité ou Surveillance de l'entrée dans Confidentialité et sécurité) ; si oui, l'accorder, relancer, et vérifier que les raccourcis fonctionnent ensuite. Reporter la demande observée dans le README.
- [ ] Désactivés depuis la palette de commandes (Cmd+K), les raccourcis ne font plus rien dans les autres applications ; le réglage est retenu au lancement suivant.

## Trousseau

- [ ] À l'étape Envoyer, « Retenir sur cet ordinateur » : un élément « Anonymiseur » apparaît dans l'app Trousseau d'accès (trousseau « session »).
- [ ] La clé se rouvre ensuite à l'étape Réponse sans saisir la phrase.
- [ ] Si macOS demande l'accès au trousseau, le message nomme Anonymiseur ; « Toujours autoriser » évite la question suivante.
- [ ] « Mes clés » : détruire une clé retire aussi sa phrase du trousseau.
- [ ] La bibliothèque de termes conservée se rouvre en silence au lancement suivant.

## Mode sombre

- [ ] Thème « Système » : l'application suit Réglages Système, Apparence, y compris quand on bascule pendant qu'elle est ouverte.
- [ ] Thèmes « Clair » et « Sombre » forcés depuis l'en-tête : tous les écrans restent lisibles (accueil, Vérifier, Bilan, Envoyer, Réponse, palette, F1, À propos, Mes clés, bibliothèque).

## Écran Retina

- [ ] Texte, icônes et logo nets, sans flou, sur l'écran Retina.
- [ ] Fenêtre déplacée vers un écran externe non Retina et retour : pas de flou durable ni de taille qui saute.
- [ ] Zoom de l'interface : Cmd+plus jusqu'à 200 %, Cmd+moins jusqu'à 80 %, Cmd+0 revient à 100 % ; Cmd+molette fait de même (le pincement du pavé tactile, lui, ne change pas l'échelle) ; l'échelle est retenue au lancement suivant.

## Enregistrement, restauration, fiche PDF

- [ ] « Essayer avec des exemples » crée `Documents/Anonymiseur/Exemples` et ouvre le dossier.
- [ ] Parcours complet : Vérifier, Bilan, Envoyer avec une clé ; les fichiers produits sont dans le dossier choisi.
- [ ] Les fichiers Word, Excel et PowerPoint produits s'ouvrent sans message de réparation dans Pages, Numbers, Keynote et, si disponible, Microsoft Office pour Mac ; les fichiers OpenDocument dans LibreOffice.
- [ ] Le PDF produit et la fiche d'évaluation PDF s'ouvrent dans Aperçu ; les balises sont lisibles.
- [ ] Réponse : `reponse-ia-exemple.md` collé puis restauré ; l'export `.docx` s'ouvre dans Pages.
- [ ] Une analyse longue (PDF scanné de plus de 20 pages) annonce « Lecture des pages scannées : environ N minutes » ; Échap l'arrête en quelques secondes.

## VoiceOver

Activer VoiceOver (Cmd+F5), naviguer au clavier (Tab, VO+flèches), sans souris.

- [ ] **Accueil** : chaque bouton est annoncé par son nom (dont « Essayer avec des exemples »), l'objectif et le destinataire aussi ; aucun contrôle n'est annoncé « bouton » sans nom.
- [ ] **File « À décider »** (Vérifier) : la valeur courante, son type et ses boutons « Masquer », « Laisser visible », « Suivante », « Précédente » sont annoncés ; M, V, S et P agissent quand le focus est dans le document ou dans la file, jamais dans le champ de recherche.
- [ ] Préférence « Raccourcis d'une seule touche » (panneau F1) décochée : M, V, S et P ne font plus rien ; recochée, ils reviennent.
- [ ] **Bilan** : les trois questions, le verdict et « Tout corriger » sont annoncés ; les notifications (« Masquée », « Annuler ») sont lues.
- [ ] Le panneau des raccourcis (F1) et la palette (Cmd+K) se lisent en entier.

## Fin

- [ ] Préférences retenues après fermeture et réouverture (thème, destinataire, taille de fenêtre, zoom).
- [ ] Rien d'écrit en clair hors des dossiers choisis : `~/Library/Application Support/Anonymiseur/` ne contient que `preferences.json` ; `Documents/Anonymiseur/` ne contient que les clés, la bibliothèque de termes chiffrée si elle a été conservée, les exemples et, s'il a été activé, le registre des traitements.
- [ ] Problèmes relevés et leurs tickets : ____
