# Signer les exécutables

Aujourd'hui, les exécutables d'Anonymiseur ne sont pas signés. Windows (SmartScreen) et macOS (Gatekeeper) affichent donc un avertissement au premier lancement, et le README explique comment le passer. Ce document décrit comment les signer : les options, leur coût, les démarches, les secrets à créer et ce qui change ensuite.

La publication est déjà prête (`.github/workflows/release.yml`). Chaque étape de signature ne s'exécute que si ses secrets existent dans le dépôt ; sans eux, une version se publie comme aujourd'hui.

Les prix et les conditions ci-dessous datent de décembre 2026, de mémoire : vérifiez-les auprès de chaque fournisseur avant d'engager une dépense. La décision et le budget sont au point 3 de la section 10 de [PLAN-AMELIORATIONS.md](v2/PLAN-AMELIORATIONS.md).

## Ce que la signature change

| | Sans signature (aujourd'hui) | Avec signature |
|---|---|---|
| **Windows** | SmartScreen : « Windows a protégé votre ordinateur », puis « Informations complémentaires » et « Exécuter quand même ». Smart App Control peut bloquer le fichier. | L'éditeur affiché est le titulaire du certificat. SmartScreen peut avertir encore, tant que le fichier n'a pas acquis de réputation : le nombre de téléchargements la construit, et un nouveau certificat repart de zéro. Depuis 2024, un certificat EV ne donne plus de réputation immédiate. |
| **macOS** | Gatekeeper refuse l'ouverture ; il faut passer par Réglages Système, Confidentialité et sécurité, « Ouvrir quand même ». | Signé avec un certificat Developer ID et notarisé par Apple : l'application s'ouvre après la question habituelle « téléchargée depuis Internet ». |

La signature ne dit rien du contenu du programme : elle garantit que le fichier vient du titulaire du certificat et qu'il n'a pas été modifié depuis.

## Options sous Windows

| Option | Coût indicatif | Ce qu'il faut savoir |
|---|---|---|
| **Certificat OV** (validation de l'organisation) | 200 à 500 € par an | Délivré à Skazy Formation après vérification de l'entreprise (Kbis ou RIDET, téléphone vérifié). Depuis juin 2023, la clé privée d'un nouveau certificat doit rester dans un matériel certifié : jeton USB ou HSM en ligne de l'autorité (DigiCert KeyLocker, SSL.com eSigner, etc.). Voir « Certificat .pfx et matériel » ci-dessous. |
| **Certificat EV** (validation étendue) | 300 à 700 € par an | Vérification plus poussée, clé sur matériel. N'apporte plus de réputation SmartScreen immédiate (changement de Microsoft en 2024) : l'intérêt par rapport à un OV est faible pour ce projet. |
| **Signature en ligne de Microsoft** (Azure Trusted Signing, renommé Artifact Signing) | Environ 10 $ par mois | Microsoft vérifie l'identité et signe dans Azure ; aucune clé à garder. Éligibilité géographique et ancienneté de l'organisation à vérifier pour une entreprise de Nouvelle-Calédonie. Demande une action GitHub propre à la place de l'étape `signtool` actuelle. |
| **SignPath Foundation** (programme gratuit pour les projets libres) | Gratuit | À vérifier : le projet doit être sous licence libre (AGPL-3.0 convient), public, construit dans la CI, et accepté par la fondation. Le certificat est au nom de « SignPath Foundation », pas de Skazy Formation. Demande l'action GitHub de SignPath à la place de l'étape `signtool`. |
| **Microsoft Store** | Compte gratuit pour un particulier, environ 100 $ une fois pour une entreprise (à vérifier) | L'application est empaquetée en MSIX et signée par Microsoft : plus d'avertissement SmartScreen. Il faut un paquet MSIX et la vérification du Store à chaque version, et l'exécutable autonome doit continuer d'être proposé hors Store. |

### Certificat .pfx et matériel

L'étape de `release.yml` signe avec un fichier `.pfx` (certificat et clé privée), donné en secret. C'est la forme la plus simple, mais un certificat OV ou EV acheté aujourd'hui n'est plus livré en `.pfx` exportable : sa clé reste sur un jeton ou dans un HSM en ligne. Selon le choix :

- **certificat avec clé exportable** (ancien certificat, autorité privée, test interne) : l'étape actuelle suffit ;
- **HSM en ligne de l'autorité** : remplacer l'option `/f` de `signtool` par le module de signature de l'autorité, en gardant l'horodatage et la place de l'étape ;
- **Artifact Signing ou SignPath** : remplacer l'étape par leur action GitHub, à la même place, avant l'envoi des exécutables.

Dans tous les cas, la signature doit rester **avant** l'envoi des exécutables par `actions/upload-artifact`, donc avant le calcul des empreintes.

## Option sous macOS

Une seule voie : le **programme Apple Developer**, 99 $ par an. Pour une organisation, Apple demande un numéro D-U-N-S (gratuit, quelques jours à quelques semaines). Il donne :

- un certificat **Developer ID Application**, qui signe l'application avec le runtime renforcé ;
- la **notarisation** : Apple analyse l'archive et rend un ticket, agrafé au paquet `.app` (`stapler`) pour que Gatekeeper l'accepte même hors ligne.

Le Mac App Store n'est pas visé : son bac à sable interdirait les raccourcis globaux et l'accès libre aux dossiers.

## Marche à suivre

### Windows (certificat .pfx)

1. Acheter le certificat au nom de Skazy Formation, ou s'inscrire à l'un des services ci-dessus.
2. Exporter le certificat et sa clé privée en `.pfx`, protégé par un mot de passe long.
3. Encoder le fichier en base64, sans l'écrire ailleurs :

   ```powershell
   [Convert]::ToBase64String([IO.File]::ReadAllBytes("C:\chemin\certificat.pfx")) | gh secret set WINDOWS_CERT_PFX
   gh secret set WINDOWS_CERT_PASSWORD
   ```

4. Vérifier le serveur d'horodatage RFC 3161 de l'autorité (`TIMESTAMP_URL` dans l'étape « Signer les exécutables », DigiCert par défaut) et le corriger au besoin.
5. Lancer `release.yml` à la main (`workflow_dispatch`) : l'étape « Signer les exécutables (Authenticode) » s'exécute, puis télécharger l'artefact `windows-x64` et vérifier la signature :

   ```powershell
   Get-AuthenticodeSignature .\Anonymiseur.exe | Format-List Status, SignerCertificate, TimeStamperCertificate
   ```

   ou, dans l'Explorateur, Propriétés, onglet « Signatures numériques ».
6. Détruire le fichier `.pfx` local s'il n'est pas gardé dans un coffre.

### macOS

1. S'inscrire au programme Apple Developer au nom de Skazy Formation.
2. Dans le compte développeur, créer un certificat **Developer ID Application**, l'installer dans le Trousseau d'un Mac, puis l'exporter en `.p12` avec un mot de passe.
3. Créer un mot de passe pour application sur `account.apple.com` (Connexion et sécurité) pour l'identifiant Apple qui notarise.
4. Relever l'identifiant d'équipe (Team ID, 10 caractères) dans le compte développeur.
5. Créer les cinq secrets :

   ```bash
   base64 -i certificat.p12 | gh secret set APPLE_CERT_P12
   gh secret set APPLE_CERT_PASSWORD
   gh secret set APPLE_ID            # adresse de l'identifiant Apple
   gh secret set APPLE_TEAM_ID
   gh secret set APPLE_APP_PASSWORD  # mot de passe pour application
   ```

6. Lancer `release.yml` à la main ; sur un Mac, après téléchargement de l'archive :

   ```bash
   spctl --assess --type execute --verbose "Anonymiseur.app"   # « source=Notarized Developer ID »
   xcrun stapler validate "Anonymiseur.app"
   ```

7. Dérouler la [recette macOS](RECETTE-MACOS.md), en particulier le premier lancement.

## Ce que fait la publication

- **Windows** : `signtool sign /fd SHA256 /tr <horodatage> /td SHA256` sur `Anonymiseur.exe` et `Anonymiseur-Lite.exe`, puis `signtool verify /pa /tw`. Le `.pfx` n'est écrit sur le disque de l'exécuteur que le temps de l'étape, et effacé même en cas d'échec. `tools/build-release.ps1 -CheckOnly` revérifie ensuite les DLL et recalcule `dist\SHA256SUMS`.
- **macOS** : le `.p12` est importé dans un trousseau temporaire au mot de passe tiré au hasard ; `packaging/macos/bundle.sh` signe avec `codesign --options runtime --timestamp` (variable `CODESIGN_IDENTITY`) ; l'archive est notarisée (`notarytool submit --wait`), le ticket est agrafé, l'archive est refaite. Le trousseau est supprimé à la fin, même en cas d'échec.
- **Secrets** : chaque secret n'est donné qu'à l'étape qui l'utilise. Les conditions `if:` lisent seulement des variables de tâche (`SIGNER_WINDOWS`, `SIGNER_MACOS`) qui valent `true` ou `false`, jamais la valeur d'un secret. Aucune commande n'affiche un secret ; GitHub masque en plus leurs valeurs dans les journaux.
- **Notes de version** : elles disent, pour chaque système, si les exécutables sont signés ou s'il faut suivre la section « Premier lancement » du README.

## Les empreintes changent

Signer modifie le fichier : son empreinte SHA-256 n'est plus celle du fichier non signé. La publication calcule les empreintes **après** la signature : `SHA256SUMS` et les notes de version décrivent donc les fichiers signés, et la page de téléchargement les reprend de la dernière publication (`pages.yml`). Deux conséquences :

- une empreinte notée ailleurs pour une version non signée (message, documentation interne, lien VirusTotal) ne correspond pas au fichier signé de la même version : il faut la reprendre depuis la page des versions ;
- resigner une version déjà publiée (certificat renouvelé) change encore les empreintes : publier plutôt une nouvelle version.

Après la première version signée, mettre à jour la section « Premier lancement » du README et l'avertissement du site.
