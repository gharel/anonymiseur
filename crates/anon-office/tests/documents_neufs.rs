//! Réponse restaurée enregistrée en Word et en OpenDocument : mise en forme
//! Markdown appliquée, relue par les gestionnaires, et par python-docx et odfpy
//! quand les outils du dépôt sont là (variable `ANON_TOOLS_PYTHON` : chemin de
//! l'interpréteur Python de `tools/.venv`).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use anon_core::{BlockRole, Handler};
use anon_office::{DocxHandler, OdfHandler, text_to_docx, text_to_odt};

const REPONSE: &str = "# Synthèse\n\nLe dossier de **Hélène Kaloï** est suivi par *Jean Dupont*.\n\n## Actions\n\n- appeler [SOCIETE_1]\n- écrire à Jean & Marie <ici>\n\n1. relire\n2. signer\n\n| Nom | Ville |\n|---|---|\n| Hélène Kaloï | Dumbéa |\n";

#[test]
fn word_and_opendocument_are_read_back_by_their_handlers() {
    for (bytes, handler) in [
        (text_to_docx(REPONSE).unwrap(), &DocxHandler as &dyn Handler),
        (text_to_odt(REPONSE).unwrap(), &OdfHandler),
    ] {
        let blocks = handler.extract(&bytes).unwrap().blocks;
        let texts: Vec<&str> = blocks.iter().map(|b| b.text.as_str()).collect();
        for want in [
            "Synthèse",
            "Actions",
            "Le dossier de Hélène Kaloï est suivi par Jean Dupont.",
            "appeler [SOCIETE_1]",
            "écrire à Jean & Marie <ici>",
            "relire",
            "signer",
            "Nom",
            "Dumbéa",
        ] {
            assert!(texts.contains(&want), "{want} : {texts:?}");
        }
        assert!(blocks.iter().all(|b| b.ctx.role != BlockRole::Metadata));
    }
}

#[test]
fn produced_documents_open_in_external_tools_when_available() {
    let Some(python) = std::env::var_os("ANON_TOOLS_PYTHON") else {
        return;
    };
    let dir = std::env::temp_dir().join(format!("anon-documents-neufs-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let docx = dir.join("reponse.docx");
    let odt = dir.join("reponse.odt");
    std::fs::write(&docx, text_to_docx(REPONSE).unwrap()).unwrap();
    std::fs::write(&odt, text_to_odt(REPONSE).unwrap()).unwrap();
    let script = r#"import sys, docx
sys.stdout.reconfigure(encoding='utf-8')
d = docx.Document(sys.argv[1])
for p in d.paragraphs:
    print(p.style.name, '|', p.text, '|', any(r.bold for r in p.runs))
for t in d.tables:
    for row in t.rows:
        print('cellules', '|', ' ; '.join(c.text for c in row.cells))
from odf.opendocument import load
from odf import text, teletype
o = load(sys.argv[2])
for h in o.getElementsByType(text.H):
    print('odt-titre', '|', teletype.extractText(h))
print('odt-listes', '|', len(o.getElementsByType(text.List)))
"#;
    let out = std::process::Command::new(python)
        .args(["-c", script])
        .arg(&docx)
        .arg(&odt)
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    for want in [
        "Heading 1 | Synthèse |",
        "Heading 2 | Actions |",
        "Normal | Le dossier de Hélène Kaloï est suivi par Jean Dupont. | True",
        "List Paragraph | appeler [SOCIETE_1] | False",
        "cellules | Hélène Kaloï ; Dumbéa",
        "odt-titre | Synthèse",
        "odt-titre | Actions",
        "odt-listes | 2",
    ] {
        assert!(stdout.contains(want), "{want}\n{stdout}");
    }
}
