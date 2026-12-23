//! End-to-end: `utsim relatorio` on the model of the first guide.

use std::path::Path;
use std::process::{Command, Output};

fn utsim(args: &[&str]) -> Output {
    let modelo = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/guias/primeira-linha/primeira_linha.ron");
    Command::new(env!("CARGO_BIN_EXE_utsim"))
        .arg("relatorio")
        .arg(modelo)
        .args(args)
        .output()
        .expect("runs utsim")
}

#[test]
fn the_report_is_written_in_pdf_and_html() {
    let dir = std::env::temp_dir().join(format!("utsim-relatorio-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (pdf, html) = (dir.join("r.pdf"), dir.join("r.html"));
    let out = utsim(&[
        "--pdf",
        pdf.to_str().unwrap(),
        "--html",
        html.to_str().unwrap(),
        "--autor",
        "Ana Souza",
    ]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(std::fs::read(&pdf).unwrap().starts_with(b"%PDF"));
    let texto = std::fs::read_to_string(&html).unwrap();
    for parte in [
        "Minha primeira linha",
        "Ana Souza",
        "furacao",
        "Resumo em uma página",
    ] {
        assert!(texto.contains(parte), "falta {parte}");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn an_unknown_section_or_language_is_refused() {
    for (args, erro) in [
        (["--secoes", "capitulo"], "capitulo"),
        (["--idioma", "xx"], "xx"),
    ] {
        let out = utsim(&args);
        assert!(!out.status.success());
        assert!(String::from_utf8_lossy(&out.stderr).contains(erro));
    }
}
