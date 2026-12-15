//! What to do about a file that could not be read (item 3 of the round: no bad file takes
//! the app down). Every reader of a file the person picks returns an error with the file
//! and what is wrong; this module adds the next step, in the person's language, so the
//! status line says what to do and not only what failed.

use utsim_model::ModelError;

use crate::texto::{fx, sx, tx};

/// A model that did not open: the error and what to do about it.
pub fn modelo(e: &ModelError) -> String {
    let dica = match e {
        ModelError::Io(io) if io.kind() == std::io::ErrorKind::NotFound => {
            tx("godot-arquivo-nao_existe")
        }
        ModelError::Io(_) => tx("godot-arquivo-sem_leitura"),
        ModelError::Parse(_) => tx("godot-arquivo-sintaxe"),
        ModelError::Format { .. } => tx("godot-arquivo-formato_novo"),
        ModelError::Invalid(_) => tx("godot-arquivo-invalido"),
        ModelError::Sim(_) | ModelError::Cancelled => return e.to_string(),
    };
    com_dica(&e.to_string(), dica)
}

/// A replay (`.json`) that did not open: `erro` and what to do about it.
pub fn reproducao(erro: &str) -> String {
    com_dica(erro, tx("godot-arquivo-reproducao"))
}

/// The mirror file of the twin that does not read as one.
pub fn espelho(arquivo: &str, erro: &str) -> String {
    fx(
        "godot-arquivo-espelho",
        &[
            ("arquivo", sx(arquivo.to_string())),
            ("erro", sx(erro.to_string())),
        ],
    )
}

fn com_dica(erro: &str, dica: &str) -> String {
    let erro = erro.trim_end().trim_end_matches('.');
    format!("{erro}. {dica}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_model_error_says_what_to_do() {
        let parse = utsim_model::Model::parse("Model(name: \"x\", objects: [").unwrap_err();
        let novo = utsim_model::Model::parse("Model(format: Some(99), name: \"x\", objects: [])")
            .unwrap_err();
        let sumiu = utsim_model::Model::load("nao/existe/modelo.ron").unwrap_err();
        let invalido = ModelError::Invalid(vec!["a fila 'f' não existe".into()]);
        for (e, palavra) in [
            (&parse, "editor de texto"),
            (&novo, "atualize"),
            (&sumiu, "movido"),
            (&invalido, "editor de texto"),
        ] {
            let t = modelo(e);
            assert!(
                t.starts_with(&e.to_string().trim_end_matches('.').to_string()),
                "{t}"
            );
            assert!(t.contains(palavra), "{t}");
        }
        assert!(reproducao("replay inválido em r.json: expected value").contains("utsim run"));
        assert!(espelho("e.json", "EOF").contains("e.json"));
    }
}
