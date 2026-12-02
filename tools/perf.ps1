# Banc d'essai sur de gros fichiers fictifs (app/examples/perf.rs), en --release : temps
# d'analyse, d'évaluation et d'enregistrement, et mémoire maximale de chaque mesure (lue de
# l'extérieur du processus, pic de l'ensemble de travail). Résultats : docs/PERFORMANCE.md.
#
# Usage, depuis la racine du dépôt, après . .\tools\dev-env.ps1 :
#     .\tools\perf.ps1 -Dossier $env:TEMP\anonymiseur-perf           # édition complète
#     .\tools\perf.ps1 -Dossier $env:TEMP\anonymiseur-perf -Lite     # édition Lite
#     .\tools\perf.ps1 -Dossier $env:TEMP\anonymiseur-perf -SansGenerer
#     .\tools\perf.ps1 -Dossier $env:TEMP\anonymiseur-perf -SansClasseur -Lignes 2500,5000
#
# Le dossier reçoit les fichiers générés (plusieurs dizaines de mégaoctets) : jamais dans le
# dépôt. Chaque mesure est un processus à part : moteur chargé, fichiers analysés comme un
# dossier, évalués, enregistrés en mémoire (rien n'est écrit).

param(
    [Parameter(Mandatory = $true)]
    [string]$Dossier,
    [switch]$Lite,
    [switch]$SansGenerer,
    # Sans la mesure du classeur de 100 000 lignes : plusieurs heures en l'état, le temps
    # d'analyse d'un classeur croissant plus vite que son nombre de lignes (PERFORMANCE.md).
    [switch]$SansClasseur,
    # Classeurs plus petits, générés et mesurés en plus, pour suivre cette croissance.
    [int[]]$Lignes = @()
)

$ErrorActionPreference = "Stop"
Set-StrictMode -Version Latest

$root = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root "target" }
# Tableau explicite : un « if » qui rend un seul élément le déroulerait en chaîne, que
# l'éclatement (@features) passerait alors caractère par caractère.
[string[]]$features = @()
if ($Lite) { $features += "--no-default-features" }

Push-Location $root
try {
    & cargo build -p anonymiseur --release --example perf @features
    if ($LASTEXITCODE -ne 0) { throw "Échec de la compilation du banc d'essai." }
} finally {
    Pop-Location
}
$exe = Join-Path $target "release\examples\perf.exe"
if (-not (Test-Path $exe)) { throw "Banc d'essai introuvable : $exe" }

New-Item -ItemType Directory -Force $Dossier | Out-Null
if (-not $SansGenerer) {
    & $exe generer $Dossier
    if ($LASTEXITCODE -ne 0) { throw "Échec de la génération des fichiers." }
}

# Lance une mesure et suit le pic de mémoire du processus jusqu'à sa fin.
function Measure-Run {
    param([string]$Titre, [string[]]$Arguments)
    Write-Host ""
    Write-Host "== $Titre"
    $sortie = [IO.Path]::GetTempFileName()
    $p = Start-Process -FilePath $exe -ArgumentList $Arguments -NoNewWindow -PassThru `
        -RedirectStandardOutput $sortie
    $pic = 0
    while (-not $p.HasExited) {
        try {
            $p.Refresh()
            $pic = [Math]::Max($pic, $p.PeakWorkingSet64)
        } catch {
            # Processus terminé entre deux lectures.
        }
        Start-Sleep -Milliseconds 100
    }
    $p.WaitForExit()
    Get-Content $sortie | ForEach-Object { Write-Host $_ }
    Remove-Item $sortie -Force
    if ($p.ExitCode -ne 0) { throw "Échec de la mesure : $Titre" }
    Write-Host ("Mémoire maximale : {0:N0} Mo" -f ($pic / 1MB))
}

$pdf = Join-Path $Dossier "perf-100-pages.pdf"
$xlsx = Join-Path $Dossier "perf-100000-lignes.xlsx"
$docx = Join-Path $Dossier "perf-200-pages.docx"
$exemples = Join-Path $root "exemples"

Measure-Run "PDF texte de 100 pages" @("mesurer", $pdf)
if (-not $SansClasseur) {
    Measure-Run "Classeur de 100 000 lignes" @("mesurer", $xlsx)
}
Measure-Run "Document Word de 200 pages" @("mesurer", $docx)
foreach ($n in $Lignes) {
    $petit = Join-Path $Dossier "perf-$n-lignes.xlsx"
    if (-not $SansGenerer -or -not (Test-Path $petit)) {
        & $exe generer $Dossier --lignes $n
        if ($LASTEXITCODE -ne 0) { throw "Échec de la génération du classeur de $n lignes." }
    }
    Measure-Run "Classeur de $n lignes" @("mesurer", $petit)
}
# Un dossier de fichiers variés, puis tout ensemble.
Measure-Run "Dossier exemples" @("mesurer", $exemples)
Measure-Run "PDF, Word et exemples" @("mesurer", $pdf, $docx, $exemples)
