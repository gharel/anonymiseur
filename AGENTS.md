# Anonymiseur — règles pour les agents et les développeurs

Application de bureau **locale** (Windows, macOS) qui remplace les données sensibles d'un document par des balises (`[PERSONNE_1]`), puis remet les vraies valeurs dans la réponse d'une IA. Exécutable unique, aucun réseau. Projet de Skazy Formation, licence AGPL-3.0.

Lire ce fichier en entier avant de modifier le code.

## Commandes

```bash
cargo fmt --all                                          # formater
cargo clippy --workspace --all-targets -- -D warnings    # lint, zéro avertissement
cargo test --workspace                                   # tous les tests
cargo test -p anon-core                                  # un seul crate
cargo run -p anonymiseur                                 # lancer l'application
uv run --project tools tools/make_examples.py            # régénérer les faux fichiers d'exemple
uv run --project tools tools/import_charte.py            # régénérer assets/charte depuis design-skazy
uv run --project tools tools/make_icon.py               # régénérer l'icône du logiciel (assets/logo, site/img/icon-256.png)
cargo run -p anonymiseur --release --example perf -- generer <dossier hors dépôt>   # gros fichiers fictifs (docs/PERFORMANCE.md)
```

Mesures de performance (Windows, temps et mémoire maximale) : `.\tools\perf.ps1 -Dossier $env:TEMP\anonymiseur-perf`.

Environnement Windows (PowerShell, à la racine) : `mupdf-sys` a besoin de libclang, sans LLVM installé.

```powershell
uv venv tools/.venv; uv pip install --python tools/.venv libclang   # une fois
. .\tools\dev-env.ps1                                     # LIBCLANG_PATH, BINDGEN_EXTRA_CLANG_ARGS (CRT dynamique, développement)
```

Modèles de l'IA (`assets/ner/*.onnx`, non versionnés, requis par l'édition complète et par `cargo test --workspace`) :

```bash
uv run --project tools/model tools/model/prepare_assets.py                    # les préparer (réseau, voir assets/ner/LISEZMOI.md)
gh release download modeles-v1 --pattern '*.onnx' --dir assets/ner --clobber  # ou les récupérer depuis la release du dépôt
cd assets/ner && sha256sum -c SHA256SUMS                                      # vérifier les empreintes
```

Exécutables livrés (Windows, CRT statique, aucune DLL hors système) :

```powershell
.\tools\build-ort.ps1                      # ONNX Runtime 1.31 statique /MT, CPU seul, dans target-ort\ (30 à 60 min, une fois)
gh release download ort-1.31.0 --dir target-ort; tar -xzf target-ort\onnxruntime-1.31.0-windows-x64-mt.tar.gz -C target-ort  # ou la récupérer déjà compilée (empreinte : tools\ort\SHA256SUMS)
.\tools\build-release.ps1                  # dist\Anonymiseur.exe ; taille, SHA-256, DLL
```

`build-release.ps1` compile dans `target-dist\` (options d'édition de liens distinctes de `target\`). macOS : `packaging/macos/bundle.sh` (paquet `.app`), utilisé par `.github/workflows/release.yml` sur une étiquette `v*`.

Le dépôt `microsoft/onnxruntime`, dont `build-ort.ps1` clone les sources, a été introuvable sur GitHub en novembre 2026 (de nouveau accessible le 25 décembre) : l'archive précompilée reste la voie normale. La release du dépôt `ort-1.31.0` contient la bibliothèque déjà compilée par ce script (`target-ort\lib`, archivée en `.tar.gz`) ; `release.yml` la télécharge et vérifie son empreinte (`tools/ort/SHA256SUMS`), et ne compile qu'en repli. Changer `ORT_VERSION` ou les options de `build-ort.ps1` impose de publier une nouvelle archive et sa nouvelle empreinte. `release.yml` lancé à la main (`workflow_dispatch`) construit et teste les exécutables Windows et macOS sans rien publier. La fonctionnalité Rust `ia` (par défaut) reste désactivable (`--no-default-features`) pour compiler sans les modèles en développement ; aucune édition sans IA n'est publiée.

## Architecture

Espace de travail Cargo. Les dépendances ne vont que vers le bas de cette liste.

| Crate | Rôle |
|---|---|
| `app` (`anonymiseur`) | Interface egui à la charte Skazy. Aucune logique métier. |
| `crates/anon-engine` | Orchestration : analyse, vue document, évaluation et corrections, anonymisation, restauration, contrôle de fuite, texte pour l'IA (tableaux Markdown, parties), fiche d'évaluation (empreintes, rappel `.ics`, registre des traitements). Tests d'intégration pilotés par `exemples/attendu.json` et `exemples/evaluation.json`. |
| `crates/anon-office` | Gestionnaires Word/Excel/PowerPoint (OOXML), ODF, texte brut, sous-titres, HTML, RTF ; documents neufs mis en forme (`.docx`, `.odt`). Pur Rust. |
| `crates/anon-pdf` | PDF, images, OCR (MuPDF + Tesseract). Seul crate autorisé à utiliser `unsafe` (FFI). |
| `crates/anon-ner` | Détection de noms et de visages (YuNet) par modèles ONNX. Optionnel (fonctionnalité `ia`). |
| `crates/anon-assess` | Évaluation des trois critères du CEPD : tableaux, textes, images. |
| `crates/anon-detect` | Règles à clé, colonnes de tableur, indices, données sensibles, listes, fusion des détections. |
| `crates/anon-dict` | Dictionnaires embarqués (prénoms, noms, communes), population (Insee, ISEE), métiers, hiérarchies de généralisation. |
| `crates/anon-replace` | Normalisation, `Replacer`, `Restorer`, enregistrement des valeurs dans la session. |
| `crates/anon-vault` | Clé de restauration `.anonmap` (session chiffrée par mot de passe), bibliothèque de termes `.anonlib` (même conteneur, autre marque), phrase de passe, trousseau du système, dates de conservation, liste des clés et leur échéance (« Mes clés »). |
| `crates/anon-core` | **Contrats** partagés, rien d'autre. |

`spikes/` contient des prototypes jetables, hors espace de travail.

### Contrats (`anon-core`)

- `entities` : `EntityKind` (le préfixe de balise est figé), `Family`, `Tag`, `Detection`, `Source`.
- `text` : `TextBlock`, `BlockContext`, `Replacement`, trait `TextTransform` (`apply`, `apply_uri` pour une cible de lien, `apply_bare` pour un nom de feuille).
- `format` : trait `Handler` (`extract`, `deep_scan`, `transform`, `tables`), `TableData` (dont `row_numbers`, le numéro de chaque ligne dans le fichier), `MediaTransform`, `ImageProcessor`, `Warning`.
- `detect` : trait `Detector` (`detect`, et `detect_many` pour traiter des blocs par lots, redéfini par l'IA de noms), `DetectOptions`, `Profile`.
- `session` : `Session` (dont objectif, destinataire, dates de la clé), `Entity` — sérialisés dans `.anonmap`.
- `assess` : `Goal`, `Recipient`, `AssessSettings`, `AssessInput` (textes, tableaux avec le numéro de leurs lignes, images), `Criterion`, `Assessment`, `SubjectReport` (dont `rows`, les lignes d'un groupe), `Verdict`, `Failure`, `Fix`, seuils `K_MIN_*`.

Changer un contrat = mettre à jour tous les crates consommateurs et ce fichier ; pour `session`, incrémenter `FORMAT_VERSION` avec un test de relecture de l'ancien format (`crates/anon-vault/tests/fixtures`) ; pour `entities`, ajouter un type nouveau en fin d'`EntityKind`, sans jamais renommer ni réordonner l'existant. La bibliothèque `.anonlib` (`anon-vault::library`) suit la même règle : incrémenter `LIBRARY_FORMAT_VERSION` et ajouter une référence dans `crates/anon-vault/tests/fixtures`.

### Modèle de fonctionnement

1. `Handler::extract` donne des **blocs de texte logiques** (un paragraphe entier, une cellule).
2. Les `Detector` proposent des `Detection` ; l'utilisateur valide ; les valeurs entrent dans la `Session`.
3. `Replacer` (un `TextTransform`) remplace **toutes** les occurrences des valeurs validées, en une passe. Ce n'est pas un remplacement par position.
4. `Handler::transform` réécrit le fichier ; ce qui n'est pas touché est recopié à l'identique.
5. Contrôle de fuite : `Handler::deep_scan` sur le fichier produit, puis recherche de toute valeur validée.
6. Restauration : même `Handler::transform` avec `Restorer`.

## Invariants — ne jamais les casser

1. **Aucun réseau.** Aucune dépendance réseau à l'exécution (`reqwest`, `hyper`, `ureq`, `tokio`, sockets). `deny.toml` les interdit ; la CI échoue sinon. Les téléchargements n'existent que dans `tools/` (scripts de préparation).
2. **Contrôle de fuite bloquant.** Un fichier où subsiste une valeur validée n'est jamais livré à l'utilisateur.
3. **Aucun contenu utilisateur dans les journaux, erreurs, avertissements ou `Debug`.** Seulement des emplacements (`word/document.xml`, `page 3`) et des balises.
4. **Aucune panique sur un fichier corrompu.** `unwrap`, `expect`, `panic!` et l'indexation non vérifiée sont interdits hors tests ; on renvoie `FormatError`.
5. **Exemples uniquement fictifs.** Aucune donnée réelle dans `exemples/`, les tests ou les instantanés. Emails en `example.com`.
6. **La table de correspondance et la bibliothèque de termes ne touchent le disque que chiffrées**, à l'endroit choisi par l'utilisateur (la bibliothèque est écrite de façon atomique, dans le même dossier). Aucun fichier temporaire contenant des données en clair.
7. **Le dépôt `design-skazy` (dossier voisin `../design-skazy`, ou variable `DESIGN_SKAZY`) est la source de la charte.** `assets/charte/` est une copie générée : ne pas l'éditer à la main, ne rien écrire dans `design-skazy`.
8. **Textes de l'interface** : français, vouvoiement, aucun emoji, titres en majuscule initiale.
9. **Le mot « anonyme » n'apparaît (écran, nom de fichier, fiche d'évaluation) que si l'évaluation des trois critères conclut à l'anonymat.**

## Définition de « terminé »

Un changement est terminé quand :

- toute fonctionnalité nouvelle a ses tests ; tout bug corrigé a un test qui échouait avant la correction ;
- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` et `cargo test --workspace` passent ;
- aucun test existant n'a été affaibli, supprimé ou marqué `#[ignore]` pour passer ; si un test doit changer, la raison est écrite dans le message de commit ;
- les seuils de `tests/baseline.json` (rappel et précision de détection) ne baissent pas ;
- un nouveau format ou un nouveau cas piège a son faux fichier dans `exemples/` et son entrée dans `exemples/attendu.json` ;
- `CHANGELOG.md` est à jour (section « Non publié »).

À chaque version publiée, ajouter son entrée en tête de `app/src/ui/notes_version.rs` (fenêtre « Notes de version ») : une phrase par nouveauté, pour l'utilisateur, sans terme technique, 8 au plus, 10 versions au plus. Un test compare la première entrée à la version de `Cargo.toml` et les dates à `CHANGELOG.md`.

## Tests

- **Unitaires** : dans chaque module (`#[cfg(test)]`).
- **Propriétés** (`proptest`) : anonymiser puis restaurer redonne le texte d'origine ; une balise n'est jamais re-remplacée.
- **Intégration** : `crates/anon-engine/tests`, pilotés par `exemples/attendu.json`.
- **Instantanés** (`insta`) : `cargo insta review` pour accepter un écart, jamais d'acceptation en bloc sans lecture. Écrans de l'application (`app/tests/snapshots.rs`, `egui_kittest`) : `UPDATE_SNAPSHOTS=force` sur un filtre, puis regarder chaque image modifiée.
- **Robustesse** : fichiers tronqués ou corrompus → `Err`, pas de panique.

Vérifier un comportement en lançant le test, pas en le supposant. Un rapport « ça marche » sans sortie de test ne vaut rien.

## Conventions

- Identifiants en anglais, commentaires et messages utilisateur en français.
- Erreurs typées avec `thiserror` ; pas de `String` comme type d'erreur public.
- Commits conventionnels en français (`feat:`, `fix:`, `test:`, `docs:`, `chore:`), versions sémantiques.
- Une dépendance nouvelle doit être justifiée (taille, licence compatible AGPL, pas de réseau) et ajoutée avec `cargo add -p <crate>`.
- Les nombres magiques de détection (seuils, longueurs) sont des constantes nommées.
