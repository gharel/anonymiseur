# 001 · Anonymiseur : masquer les données sensibles avant une IA

Statut : livrée (2.6.1) ; spec reconstituée après coup le 28 décembre 2026, à relire sur les points à confirmer.

> Aucune spec n’avait été écrite avant le code de la version 0.1. « Prévu » = écrit dans une source, citée ; « déduit » = tiré de l’existant ; le reste est dit inconnu. Les plans des versions suivantes sont résumés ici, pas recopiés : [`PLAN.md`](../v2/PLAN.md), [`PLAN-UX-DEBUTANT.md`](../v2/PLAN-UX-DEBUTANT.md), [`PLAN-AMELIORATIONS.md`](../v2/PLAN-AMELIORATIONS.md).

## Besoin

Remplacer les données sensibles d’un document par des balises, l’envoyer à une IA, puis remettre les vraies valeurs dans sa réponse, sans rien envoyer sur Internet (README).

Public : les apprenants et les formateurs ; un projet de Skazy Formation, sous licence AGPL-3.0 (README).

## Prévu

### Depuis le début (12 novembre 2026)

- Un exécutable autonome, sans rien à installer, la technologie choisie sur ses mérites (demande du 12 novembre). Livré.
- La charte graphique Skazy Formation (demande du 12 novembre). Livré.
- Des tests contre les régressions, un `AGENTS.md`, de l’intégration continue et un journal des versions (demande du 12 novembre). Livré.
- Des invariants : aucun réseau, contrôle de fuite bloquant, aucun contenu dans les journaux, clé uniquement chiffrée, mot « anonyme » seulement si l’évaluation le permet (`AGENTS.md`).

### Version 2 (plan validé le 15 novembre, [`PLAN.md`](../v2/PLAN.md))

- Deux objectifs nommés : « Masquer pour l’IA » et « Anonymiser définitivement » (§1, §11). Livré en 2.0.0.
- Les trois critères du CEPD évalués personne par personne, pour un destinataire donné, avec une correction en un clic et une fiche d’évaluation (§3, §4). Livré en 2.0.0.
- Un seul dossier de travail, de la vérification à la réponse restaurée (§7). Livré en 2.0.0.
- Un seuil de groupe de 5 par défaut ; des données de population de France et de Nouvelle-Calédonie (§11). Livré.
- Des raccourcis globaux pour masquer et restaurer le texte copié (§11). Livré en 2.0.0.
- Des objectifs mesurés en séances de test : score SUS d’au moins 85, 95 % des tâches réussies, aucun envoi avec un identifiant direct (§8).

### Pour un débutant (1er décembre, [`PLAN-UX-DEBUTANT.md`](../v2/PLAN-UX-DEBUTANT.md))

- Cinq lots : ne plus perdre de travail, corriger les défauts visibles, des mots simples, montrer moins, faire comprendre. Livré en 2.1.0.
- Décisions : phrase de passe retenue sur l’ordinateur par défaut ou notée ; raccourcis refaits, faute d’utilisateurs habitués ; catégories retirées de l’écran Vérifier.

### Après la 2.1.0 (2 décembre, [`PLAN-AMELIORATIONS.md`](../v2/PLAN-AMELIORATIONS.md))

- Lot 6, tenir les promesses de l’interface ; lot 7, voir ce qui part. Livrés en 2.2.0.
- Lot 8, mieux repérer les noms et identifiants calédoniens. Livré en 2.2.0, prénoms seulement pour les noms.
- Lots 9 et 10 : bibliothèque de termes chiffrée, formats en plus, seuil réglable, « Mes clés », réglages d’organisation. Livrés en 2.2.0, sauf un point ci-dessous.
- Lot 11 : signature, recettes, accessibilité, mesures sur gros fichiers. Livré pour une part.

### Ensuite

- Les vulnérabilités relevées par une session d’audit de sécurité, corrigées (tâche du 18 novembre ; CHANGELOG 2.0.2).
- Décider par colonne, continuer une longue analyse sans l’IA de noms, politique de sécurité sur le site (CHANGELOG 2.5.0).
- Les retours d’un audit UX, acceptés par l’utilisateur le 23 décembre, et des notes de version dans l’application. Livré en 2.6.0.

## Prévu, pas livré

- Les séances de test avec des utilisateurs, à mener par l’équipe Skazy : jamais tenues (`PLAN.md` §8 ; `PLAN-AMELIORATIONS.md`, statut du 26 décembre).
- La signature des exécutables : préparée, inactive sans certificat (lot 11.1).
- Un validateur OOXML des fichiers produits (lot 11.2).
- La copie avec mise en forme, en option (lot 9.4).
- Les noms de famille du Pacifique : aucune liste ouverte trouvée (lot 8.1).
- Une densité d’affichage réglable (`PLAN.md` §7.5) : aucune trace dans le code.
- Des animations coupées si le système le demande (`PLAN.md` §7.5) : aucune trace dans le code.
- Les surlignages du premier fichier pendant l’analyse des suivants (`PLAN.md` §6) : non trouvé.
- Un test automatisé « premiers surlignages en moins d’une seconde » (`PLAN.md` §8) : non trouvé.
- Confirmer ou corriger chaque verdict du bilan (`PLAN.md` §4.2) : seul un champ « risques acceptés » a été trouvé.
- Sous macOS, guider l’autorisation d’accessibilité (`PLAN.md` §7.2) : seulement une ligne de la recette, rien de trouvé dans l’application.

## Écarté ou remis à plus tard

- Une application Python empaquetée : refusée (12 novembre).
- Les noms fictifs à la place des balises : reportés après la 2.0.0 (15 novembre), puis encore (2 décembre).
- Les fichiers protégés par mot de passe, les courriels `.eml`, la mise en pause d’un dossier : reportés (`PLAN-AMELIORATIONS.md` §8).
- Jamais : mise à jour automatique, télémétrie, appel à une IA, listes en clair, contrôle de fuite assoupli, clé maître, listes nominatives de personnes réelles (§9).
- Un seuil de groupe de 2, prévu au départ : non proposé, chacun y reconnaîtrait l’autre (`CONFIDENTIALITE.md`).
- La lecture des fichiers en parallèle : essayée, non gardée (lot 11.4).
- Les éditions Lite : retirées en 2.5.0 ; plus de Mac Intel, faute de bibliothèque précompilée (README).

## Déduit de l’existant

- Formats pris en charge, presse-papiers express, bibliothèque de termes, restauration tolérante : voir le README, à jour sur la 2.6.
- Le site de téléchargement (empreintes, analyse VirusTotal) accompagne chaque publication (README).
- La fiche d’évaluation vise un délégué à la protection des données (libellé de l’application).

## Inconnu, à confirmer

1. Les séances de test avec des utilisateurs sont-elles toujours prévues ?
2. Voulez-vous signer les exécutables ? La décision n’est pas prise.
3. La recette macOS et les essais avec NVDA et VoiceOver ont-ils été faits ?
4. Densité, animations, correction d’un verdict : encore voulus, ou à abandonner ?
5. Des apprenants l’utilisent-ils déjà ? Au 1er décembre, il n’y avait pas d’utilisateur habitué.
6. Une suite est-elle prévue après la 2.6.1 ?

## Sources

- `README.md`, `AGENTS.md`, `CHANGELOG.md`, `CONFIDENTIALITE.md`, `CONTRIBUTING.md`, `docs/` (publication, organisation, signature, recette), les trois plans de `docs/v2/`, code pour les points « pas livrés ».
- Historique git du 12 novembre au 28 décembre 2026.
- 3 conversations des 16, 18 et 24 novembre 2026.
- Mémoires de l’assistant sur le projet et l’audit UX.
