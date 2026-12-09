//! Banc d'essai sur de gros fichiers fictifs : temps d'analyse, d'évaluation et
//! d'enregistrement avec le moteur tel qu'il est livré (`moteur::build`, IA de
//! noms comprise dans l'édition complète). Résultats : `docs/PERFORMANCE.md`.
//!
//! ```text
//! cargo run -p anonymiseur --release --example perf -- generer <dossier>
//! cargo run -p anonymiseur --release --example perf -- generer <dossier> --lignes 10000
//! cargo run -p anonymiseur --release --example perf -- mesurer <fichier ou dossier>...
//! ```
//!
//! `generer` écrit dans le dossier donné (hors du dépôt : plusieurs dizaines de
//! mégaoctets) un PDF texte d'au moins 100 pages, un classeur de 100 000 lignes
//! et un document Word d'environ 200 pages, tous fictifs (adresses en
//! `example.com`) ; avec `--lignes N`, seulement un classeur de N lignes, pour
//! voir comment le temps croît. `mesurer` analyse les fichiers comme un seul
//! dossier, puis évalue et enregistre chaque fichier, sans rien écrire. La mémoire maximale se lit de
//! l'extérieur du processus : `tools/perf.ps1` sous Windows, `/usr/bin/time -l`
//! sous macOS.
#![allow(clippy::print_stdout)]

use anon_core::{AssessSettings, Session};
use anon_engine::{AnalyzeOptions, AnonymizeOptions, InputFile, Progress};
use anonymiseur::moteur::{self, IaStatus};
use std::collections::HashMap;
use std::error::Error;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::Instant;

type Res<T> = Result<T, Box<dyn Error>>;

/// Pages du PDF texte, lignes du classeur, paragraphes du document Word
/// (12 paragraphes d'environ 300 caractères par page, comme le document fictif
/// du test de fluidité de `document.rs`).
const PDF_PAGES: usize = 100;
const SHEET_ROWS: usize = 100_000;
const DOCX_PAGES: usize = 200;
const PARAGRAPHS_PER_PAGE: usize = 12;
/// Profil d'analyse de l'application (`ANALYSIS_PROFILE`).
const PROFILE: anon_core::Profile = anon_core::Profile::Renforce;

fn main() -> Res<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("generer") => {
            let dir = args.get(1).ok_or("dossier de sortie manquant")?;
            match args.get(2).map(String::as_str) {
                // Classeur seul, d'une autre taille : croissance du temps d'analyse.
                Some("--lignes") => {
                    let rows: usize = args.get(3).ok_or("--lignes sans nombre")?.parse()?;
                    sheet_file(Path::new(dir), rows)
                }
                _ => generate(Path::new(dir)),
            }
        }
        Some("mesurer") => measure(args.get(1..).unwrap_or_default()),
        _ => Err("usage : perf generer <dossier> [--lignes N] | perf mesurer <fichiers>".into()),
    }
}

// --- Texte fictif ----------------------------------------------------------------

/// Générateur pseudo-aléatoire déterministe (congruence linéaire).
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        self.0 >> 33
    }

    fn pick<'a>(&mut self, list: &[&'a str]) -> &'a str {
        let n = list.len().max(1) as u64;
        list.get((self.next() % n) as usize).copied().unwrap_or("")
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
}

const FIRST: &[&str] = &[
    "Camille", "Hugo", "Léa", "Louis", "Manon", "Jules", "Chloé", "Lucas", "Inès", "Gabriel",
    "Sarah", "Arthur", "Emma", "Nathan", "Jade", "Raphaël", "Lina", "Tom", "Alice", "Noah",
];
const LAST: &[&str] = &[
    "Fictif",
    "Exemplier",
    "Démonstre",
    "Testard",
    "Modélin",
    "Simulé",
    "Prototon",
    "Essaibon",
    "Maquetti",
    "Brouillet",
    "Factice",
    "Imaginaire",
    "Supposé",
    "Inventel",
    "Fabulet",
];
const TOWNS: &[&str] = &[
    "Nouméa", "Lyon", "Rennes", "Bordeaux", "Lille", "Dumbéa", "Toulouse", "Nantes", "Koné",
];
const FILLER: &[&str] = &[
    "Le point d'étape a porté sur le calendrier des actions et sur les moyens disponibles.",
    "Les participants ont relu le compte rendu précédent et validé les décisions prises.",
    "Une nouvelle réunion est prévue pour vérifier l'avancement des travaux engagés.",
    "Le budget prévisionnel reste inchangé ; aucune dépense nouvelle n'a été engagée.",
    "Les documents de référence seront transmis à l'ensemble de l'équipe avant la séance.",
];

fn person(r: &mut Lcg) -> (String, String) {
    (r.pick(FIRST).to_owned(), r.pick(LAST).to_owned())
}

fn email(first: &str, last: &str) -> String {
    let fold = |s: &str| -> String {
        s.chars()
            .map(|c| match c {
                'é' | 'è' | 'ê' => 'e',
                'ï' | 'î' => 'i',
                'ë' => 'e',
                _ => c,
            })
            .collect::<String>()
            .to_lowercase()
    };
    format!("{}.{}@example.com", fold(first), fold(last))
}

fn phone(r: &mut Lcg) -> String {
    format!(
        "06 {:02} {:02} {:02} {:02}",
        r.below(100),
        r.below(100),
        r.below(100),
        r.below(100)
    )
}

fn date(r: &mut Lcg) -> String {
    format!(
        "{:02}/{:02}/{}",
        1 + r.below(28),
        1 + r.below(12),
        1950 + r.below(70)
    )
}

/// Paragraphe d'environ 300 caractères avec deux personnes, un courriel, un
/// téléphone et une date.
fn paragraph(r: &mut Lcg) -> String {
    let (f1, l1) = person(r);
    let (f2, l2) = person(r);
    format!(
        "Le {}, {f1} {l1} a rencontré {f2} {l2} à {} au sujet du dossier n° {}. \
Contact : {}, tél. {}. {} {}",
        date(r),
        r.pick(TOWNS),
        10_000 + r.below(90_000),
        email(&f1, &l1),
        phone(r),
        r.pick(FILLER),
        r.pick(FILLER)
    )
}

fn paragraphs(seed: u64, n: usize) -> Vec<String> {
    let mut r = Lcg(seed);
    (0..n).map(|_| paragraph(&mut r)).collect()
}

// --- Fichiers ----------------------------------------------------------------------

fn generate(dir: &Path) -> Res<()> {
    std::fs::create_dir_all(dir)?;
    let t = Instant::now();
    let docx =
        anon_office::text_to_docx(&paragraphs(1, DOCX_PAGES * PARAGRAPHS_PER_PAGE).join("\n"))?;
    let docx_path = dir.join(format!("perf-{DOCX_PAGES}-pages.docx"));
    std::fs::write(&docx_path, &docx)?;
    println!("{} ({})", docx_path.display(), size(docx.len()));

    let (pdf, pages) = text_pdf(PDF_PAGES)?;
    let pdf_path = dir.join(format!("perf-{PDF_PAGES}-pages.pdf"));
    std::fs::write(&pdf_path, &pdf)?;
    println!(
        "{} ({pages} pages, {})",
        pdf_path.display(),
        size(pdf.len())
    );

    sheet_file(dir, SHEET_ROWS)?;
    println!("Fichiers produits en {:.1} s", t.elapsed().as_secs_f64());
    Ok(())
}

/// Classeur de `rows` lignes : `perf-<rows>-lignes.xlsx`.
fn sheet_file(dir: &Path, rows: usize) -> Res<()> {
    std::fs::create_dir_all(dir)?;
    let xlsx = workbook(rows)?;
    let xlsx_path = dir.join(format!("perf-{rows}-lignes.xlsx"));
    std::fs::write(&xlsx_path, &xlsx)?;
    println!("{} ({})", xlsx_path.display(), size(xlsx.len()));
    Ok(())
}

/// Pages d'un PDF : parties « page N » lues par le gestionnaire PDF.
fn pdf_pages(bytes: &[u8]) -> Res<usize> {
    use anon_core::Handler;
    let ex = anon_pdf::PdfHandler.extract(bytes)?;
    let mut parts: Vec<&str> = ex
        .blocks
        .iter()
        .map(|b| b.ctx.part.as_str())
        .filter(|p| p.starts_with("page "))
        .collect();
    parts.sort_unstable();
    parts.dedup();
    Ok(parts.len())
}

/// PDF texte d'au moins `pages` pages, mis en page par le moteur de la fiche
/// d'évaluation (`anon_pdf::render_fiche_pdf`).
fn text_pdf(pages: usize) -> Res<(Vec<u8>, usize)> {
    let markdown = |n: usize| {
        let mut md = String::from("# Comptes rendus fictifs\n\n");
        for (i, p) in paragraphs(2, n).iter().enumerate() {
            if i % 10 == 0 {
                let _ = writeln!(md, "## Séance {}\n", i / 10 + 1);
            }
            let _ = writeln!(md, "{p}\n");
        }
        md
    };
    let mut n = pages * PARAGRAPHS_PER_PAGE / 2;
    for _ in 0..6 {
        let pdf = anon_pdf::render_fiche_pdf(&markdown(n))?;
        let got = pdf_pages(&pdf)?;
        if got >= pages {
            return Ok((pdf, got));
        }
        n = n * pages / got.max(1) + PARAGRAPHS_PER_PAGE;
    }
    Err("PDF trop court".into())
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Classeur Excel minimal de `rows` lignes (et une ligne d'en-tête), chaînes
/// partagées comme Excel les écrit.
fn workbook(rows: usize) -> Res<Vec<u8>> {
    const HEADERS: [&str; 7] = [
        "Nom",
        "Prénom",
        "Courriel",
        "Téléphone",
        "Date de naissance",
        "Commune",
        "Montant",
    ];
    let mut strings: Vec<String> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    let mut intern = |s: String| -> usize {
        if let Some(&i) = index.get(&s) {
            return i;
        }
        strings.push(s.clone());
        index.insert(s, strings.len() - 1);
        strings.len() - 1
    };
    let mut sheet = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>"#,
    );
    let cell = |sheet: &mut String, col: usize, row: usize, s: usize| {
        let letter = char::from(b'A' + col as u8);
        let _ = write!(sheet, r#"<c r="{letter}{row}" t="s"><v>{s}</v></c>"#);
    };
    sheet.push_str(r#"<row r="1">"#);
    for (c, h) in HEADERS.iter().enumerate() {
        let s = intern((*h).to_owned());
        cell(&mut sheet, c, 1, s);
    }
    sheet.push_str("</row>");
    let mut r = Lcg(3);
    for i in 0..rows {
        let row = i + 2;
        let (first, last) = person(&mut r);
        let values = [
            last.clone(),
            first.clone(),
            email(&first, &last),
            phone(&mut r),
            date(&mut r),
            r.pick(TOWNS).to_owned(),
        ];
        let _ = write!(sheet, r#"<row r="{row}">"#);
        for (c, v) in values.into_iter().enumerate() {
            let s = intern(v);
            cell(&mut sheet, c, row, s);
        }
        let amount = r.below(1_000_000) as f64 / 100.0;
        let _ = write!(sheet, r#"<c r="G{row}"><v>{amount}</v></c></row>"#);
    }
    sheet.push_str("</sheetData></worksheet>");
    let mut shared = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" count="{n}" uniqueCount="{n}">"#,
        n = strings.len()
    );
    for s in &strings {
        let _ = write!(shared, "<si><t>{}</t></si>", xml_escape(s));
    }
    shared.push_str("</sst>");
    let main = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
    let rel = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let ct = "application/vnd.openxmlformats-officedocument.spreadsheetml";
    let parts: Vec<(&str, String)> = vec![
        (
            "[Content_Types].xml",
            format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="{ct}.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="{ct}.worksheet+xml"/><Override PartName="/xl/sharedStrings.xml" ContentType="{ct}.sharedStrings+xml"/></Types>"#
            ),
        ),
        (
            "_rels/.rels",
            format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{rel}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#
            ),
        ),
        (
            "xl/workbook.xml",
            format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<workbook xmlns="{main}" xmlns:r="{rel}"><sheets><sheet name="Clients" sheetId="1" r:id="rId1"/></sheets></workbook>"#
            ),
        ),
        (
            "xl/_rels/workbook.xml.rels",
            format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{rel}/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="{rel}/sharedStrings" Target="sharedStrings.xml"/></Relationships>"#
            ),
        ),
        ("xl/worksheets/sheet1.xml", sheet),
        ("xl/sharedStrings.xml", shared),
    ];
    Ok(stored_zip(&parts))
}

/// CRC-32 (polynôme de zip), sans table précalculée.
fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

/// Archive zip sans compression (méthode « stored ») : assez pour un paquet
/// Office lisible par Excel, LibreOffice et le moteur.
fn stored_zip(parts: &[(&str, String)]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    let le16 = |v: &mut Vec<u8>, x: u16| v.extend_from_slice(&x.to_le_bytes());
    let le32 = |v: &mut Vec<u8>, x: u32| v.extend_from_slice(&x.to_le_bytes());
    for (name, data) in parts {
        let data = data.as_bytes();
        let crc = crc32(data);
        let len = data.len() as u32;
        let offset = out.len() as u32;
        le32(&mut out, 0x0403_4B50);
        for x in [20u16, 0, 0, 0, 0x21] {
            le16(&mut out, x);
        }
        le32(&mut out, crc);
        le32(&mut out, len);
        le32(&mut out, len);
        le16(&mut out, name.len() as u16);
        le16(&mut out, 0);
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(data);
        le32(&mut central, 0x0201_4B50);
        for x in [20u16, 20, 0, 0, 0, 0x21] {
            le16(&mut central, x);
        }
        le32(&mut central, crc);
        le32(&mut central, len);
        le32(&mut central, len);
        for x in [name.len() as u16, 0, 0, 0, 0] {
            le16(&mut central, x);
        }
        le32(&mut central, 0);
        le32(&mut central, offset);
        central.extend_from_slice(name.as_bytes());
    }
    let cd_offset = out.len() as u32;
    let cd_len = central.len() as u32;
    out.extend_from_slice(&central);
    le32(&mut out, 0x0605_4B50);
    for x in [0u16, 0, parts.len() as u16, parts.len() as u16] {
        le16(&mut out, x);
    }
    le32(&mut out, cd_len);
    le32(&mut out, cd_offset);
    le16(&mut out, 0);
    out
}

// --- Mesure ------------------------------------------------------------------------

fn size(bytes: usize) -> String {
    format!("{:.1} Mo", bytes as f64 / 1_000_000.0)
}

fn inputs(paths: &[String]) -> Res<Vec<InputFile>> {
    let mut files: Vec<PathBuf> = Vec::new();
    for p in paths {
        let p = PathBuf::from(p);
        if p.is_dir() {
            let mut inner: Vec<PathBuf> = std::fs::read_dir(&p)?
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|f| f.is_file())
                .collect();
            inner.sort();
            files.extend(inner);
        } else {
            files.push(p);
        }
    }
    let mut out = Vec::new();
    for f in files {
        let name = f
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        out.push(InputFile::new(name, std::fs::read(&f)?));
    }
    Ok(out)
}

/// Affiche le temps écoulé à chaque fichier commencé et à chaque dixième de la
/// détection d'un fichier : où part le temps d'une longue analyse (lecture,
/// détection, agrégation finale).
struct Watch {
    started: Instant,
    tenth: std::sync::atomic::AtomicUsize,
}

impl Progress for Watch {
    fn step(&self, done: usize, total: usize, _label: &str) {
        self.tenth.store(0, std::sync::atomic::Ordering::Relaxed);
        println!(
            "  {:.1} s : fichier {done} sur {total}",
            self.started.elapsed().as_secs_f64()
        );
    }

    fn within(&self, part: f32) {
        let tenth = (part * 10.0) as usize;
        if tenth > self.tenth.swap(tenth, std::sync::atomic::Ordering::Relaxed) {
            println!(
                "  {:.1} s : détection à {} %",
                self.started.elapsed().as_secs_f64(),
                tenth * 10
            );
        }
    }
}

fn measure(args: &[String]) -> Res<()> {
    let paths: Vec<String> = args.to_vec();
    let t = Instant::now();
    let m = moteur::build();
    let edition = match m.ia {
        IaStatus::Active => "complète, IA de noms active",
        IaStatus::Absente => "Lite",
        IaStatus::Indisponible => "complète, IA de noms indisponible",
    };
    println!("Édition : {edition}");
    println!("Moteur chargé en {:.1} s", t.elapsed().as_secs_f64());
    let engine = m.engine;
    let all = inputs(&paths)?;
    let supported = engine.supported_extensions();
    let files: Vec<InputFile> = all
        .into_iter()
        .filter(|f| supported.contains(&f.extension().as_str()))
        .collect();
    let total: usize = files.iter().map(|f| f.bytes.len()).sum();
    println!("Fichiers : {} ({})", files.len(), size(total));
    let mut opts = AnalyzeOptions::default();
    opts.detect.profile = PROFILE;
    let session = Session::new();

    let t = Instant::now();
    let watch = Watch {
        started: t,
        tenth: std::sync::atomic::AtomicUsize::new(0),
    };
    let analysis = engine.analyze(&files, &opts, &session, &watch);
    let analyze_s = t.elapsed().as_secs_f64();
    let errors = analysis.files.iter().filter(|f| f.error.is_some()).count();
    println!(
        "Analyse : {analyze_s:.1} s, {} valeurs, {errors} fichier(s) en erreur",
        analysis.candidates.len()
    );

    // Valeurs « à décider » de l'écran de vérification (même règle que
    // `needs_confirmation` de l'application), par type, source et raison.
    let mut pending: std::collections::BTreeMap<String, usize> = Default::default();
    for c in &analysis.candidates {
        let low = c.confidence < anon_engine::SELECT_MIN_CONFIDENCE;
        if c.left_visible || !(c.ambiguous || low) {
            continue;
        }
        let why = match (c.ambiguous, low) {
            (true, true) => "ambiguë et incertaine",
            (true, false) => "ambiguë",
            _ => "incertaine",
        };
        *pending
            .entry(format!("{:?} / {:?} / {why}", c.kind, c.source))
            .or_default() += 1;
    }
    println!(
        "À décider : {} (type / source / raison)",
        pending.values().sum::<usize>()
    );
    for (k, n) in &pending {
        println!("  {n:>6}  {k}");
    }

    let t = Instant::now();
    let assessment = engine.assess(&analysis, &AssessSettings::default());
    println!(
        "Évaluation : {:.1} s ({:?})",
        t.elapsed().as_secs_f64(),
        assessment.verdict
    );

    let t = Instant::now();
    let mut session = Session::new();
    engine.apply_selection(&analysis, &mut session);
    let mut written = 0usize;
    let mut replacements = 0usize;
    let mut failed = 0usize;
    for f in &files {
        match engine.anonymize_with(
            f,
            &analysis,
            &mut session,
            &AnonymizeOptions::default(),
            &AssessSettings::default(),
        ) {
            Ok(out) => {
                written += out.bytes.len();
                replacements += out.report.replacements;
            }
            Err(e) => {
                failed += 1;
                // Message et emplacements seulement : aucun contenu (invariant 3).
                println!("Échec de l'enregistrement : {e}");
                if let anon_engine::EngineError::Leak { leaks } = &e {
                    let mut parts: Vec<String> = leaks
                        .iter()
                        .map(|l| format!("{} dans {}", l.tag, l.part))
                        .collect();
                    parts.sort();
                    parts.dedup();
                    for p in parts.iter().take(5) {
                        println!("  {p}");
                    }
                }
            }
        }
    }
    println!(
        "Enregistrement : {:.1} s, {replacements} remplacements, {} produits, {failed} échec(s)",
        t.elapsed().as_secs_f64(),
        size(written)
    );
    // Laisse au script de mesure le temps de lire la mémoire maximale.
    std::thread::sleep(std::time::Duration::from_millis(500));
    Ok(())
}
