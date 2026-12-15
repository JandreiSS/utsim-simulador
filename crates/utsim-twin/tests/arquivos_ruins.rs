//! Bad files do not take the twin down: a recording cut in the middle of its last line
//! (the twin stopped while writing it) is reproduced without it; a line spoiled in the
//! middle is an error that says the file, the line and what to do; a `.gemeo.ron` whose
//! rule names an object the model does not have says which names exist.

use std::path::{Path, PathBuf};

use utsim_twin::record::Recording;

fn examples() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/gemeo")
}

/// A copy of the example session in a temporary folder; returns it and its observations.
fn copia(nome: &str) -> (PathBuf, PathBuf) {
    let de = examples().join("gravacoes/sessao-20261201-110000");
    let dir = std::env::temp_dir().join(format!("utsim-twin-ruins-{nome}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for e in std::fs::read_dir(&de).unwrap().flatten() {
        std::fs::copy(e.path(), dir.join(e.file_name())).unwrap();
    }
    let obs = dir.join("observacoes-20261201.jsonl");
    (dir, obs)
}

#[test]
fn a_recording_cut_in_its_last_line_reproduces_the_rest() {
    let inteira = Recording::open(&examples().join("gravacoes")).unwrap();
    assert!(inteira.cortada.is_none());
    let (dir, obs) = copia("cortada");
    let mut texto = std::fs::read_to_string(&obs).unwrap();
    let ultima = texto.trim_end().lines().last().unwrap().to_string();
    texto.push_str(&ultima[..ultima.len() / 2]);
    std::fs::write(&obs, texto).unwrap();
    let r = Recording::open(&dir).unwrap();
    assert_eq!(r.lines.len(), inteira.lines.len());
    let onde = r.cortada.expect("a linha cortada é dita");
    assert!(onde.contains("observacoes-20261201.jsonl, linha"), "{onde}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_line_spoiled_in_the_middle_says_where_and_what_to_do() {
    let (dir, obs) = copia("meio");
    let texto = std::fs::read_to_string(&obs).unwrap();
    let mut linhas: Vec<&str> = texto.lines().collect();
    linhas.insert(3, "{\"t\": 1.0, \"lixo");
    std::fs::write(&obs, linhas.join("\n") + "\n").unwrap();
    let e = match Recording::open(&dir) {
        Err(e) => e,
        Ok(_) => panic!("a linha estragada no meio devia ser recusada"),
    };
    assert!(e.contains("observacoes-20261201.jsonl, linha 4"), "{e}");
    assert!(e.contains("apague essa linha"), "{e}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_rule_for_an_object_the_model_lacks_names_the_objects() {
    let texto = std::fs::read_to_string(examples().join("linha.gemeo.ron")).unwrap();
    let ruim = texto.replace("object: \"fila\"", "object: \"fila_velha\"");
    assert_ne!(ruim, texto);
    let e = match utsim_twin::prepare_text(&ruim, Some(&examples()), None) {
        Err(e) => e,
        Ok(_) => panic!("a regra para fila_velha devia ser recusada"),
    };
    assert!(e.contains("'fila_velha' não existe no modelo"), "{e}");
    assert!(
        e.contains("objetos do modelo: chegada, fila, maquina, saida"),
        "{e}"
    );
}
