//! O que o UTSim 3D traz de outras pessoas e projetos, para a janela Créditos da família
//! (`utsim_ui_tema::creditos`): os pacotes de `assets/terceiros`, os humanos do MakeHuman, o
//! motor Godot e a definição do Sparkplug B. As bibliotecas Rust vêm de `creditos.json`,
//! gerado por `scripts/creditos.py`.

use utsim_ui_tema::creditos::{Credito, Creditos};

use crate::texto::tx;

/// A janela, com as bibliotecas Rust deste executável.
pub fn janela() -> Creditos {
    Creditos::novo("UTSim 3D", include_str!("../creditos.json"))
}

/// A frase que a CC-BY 3.0 exige para a empilhadeira e a paleteira, como está em
/// `assets/terceiros/CREDITOS.md`.
pub const FRASE_KOLOS: &str =
    "\"Forklift\" e \"Pallet Truck\" por KolosStudios, licença CC-BY 3.0, via Poly Pizza.";

struct Pacote {
    /// A pasta em `assets/terceiros` (o teste confere que não falta nenhuma).
    #[cfg_attr(not(test), allow(dead_code))]
    pasta: &'static str,
    /// A chave do texto que diz onde ele é usado.
    uso: &'static str,
    /// O `LICENCA.txt` da pasta: nome, autor, licença, endereço e as páginas de origem.
    ficha: &'static str,
    /// O texto que veio no pacote, quando veio.
    original: Option<&'static str>,
    frase: &'static str,
}

macro_rules! pacote {
    ($pasta:literal, $uso:literal, $frase:expr, $original:expr) => {
        Pacote {
            pasta: $pasta,
            uso: $uso,
            ficha: include_str!(concat!(
                "../../../assets/terceiros/",
                $pasta,
                "/LICENCA.txt"
            )),
            original: $original,
            frase: $frase,
        }
    };
    ($pasta:literal, $uso:literal) => {
        pacote!(
            $pasta,
            $uso,
            "",
            Some(include_str!(concat!(
                "../../../assets/terceiros/",
                $pasta,
                "/LICENCA_ORIGINAL.txt"
            )))
        )
    };
}

/// Os que exigem atribuição primeiro.
static PACOTES: [Pacote; 7] = [
    pacote!(
        "polypizza_ccby",
        "godot-creditos-polypizza_ccby",
        FRASE_KOLOS,
        None
    ),
    pacote!("quaternius_ual", "godot-creditos-quaternius_ual"),
    pacote!("quaternius_ual2", "godot-creditos-quaternius_ual2"),
    pacote!(
        "kenney_mini_characters",
        "godot-creditos-kenney_mini_characters"
    ),
    pacote!("kenney_factory_kit", "godot-creditos-kenney_factory_kit"),
    pacote!("kenney_conveyor_kit", "godot-creditos-kenney_conveyor_kit"),
    pacote!("polypizza_cc0", "godot-creditos-polypizza_cc0", "", None),
];

/// O valor da linha `Campo: valor` da ficha de um pacote.
fn campo(ficha: &'static str, nome: &str) -> &'static str {
    ficha
        .lines()
        .find_map(|l| l.strip_prefix(nome)?.strip_prefix(':'))
        .map_or("", str::trim)
}

/// O que o motor diz de si mesmo (lido do executável por [`crate::ui_class`]).
#[derive(Clone, Debug, Default)]
pub struct Motor {
    pub versao: String,
    /// A licença do Godot.
    pub licenca: String,
    /// O copyright de cada componente de terceiros do Godot.
    pub componentes: String,
    /// Os textos das licenças desses componentes.
    pub licencas: String,
}

/// A lista do app, na língua de agora.
pub fn do_app(motor: &Motor) -> Vec<Credito> {
    let mut v: Vec<Credito> = PACOTES
        .iter()
        .map(|p| {
            let c = Credito::novo(campo(p.ficha, "Pacote"))
                .autor(campo(p.ficha, "Autor"))
                .licenca(campo(p.ficha, "Licença"))
                .endereco(campo(p.ficha, "Fonte"))
                .uso(tx(p.uso))
                .frase(p.frase)
                .texto(p.ficha);
            match p.original {
                Some(t) => c.texto(t),
                None => c,
            }
        })
        .collect();
    v.push(
        Credito::novo("MakeHuman (MPFB)")
            .versao("2.0.18")
            .autor("MakeHuman Community")
            .licenca("CC0-1.0")
            .endereco("https://static.makehumancommunity.org/")
            .uso(tx("godot-creditos-makehuman")),
    );
    let mut godot = Credito::novo("Godot Engine")
        .versao(motor.versao.as_str())
        .autor("Juan Linietsky, Ariel Manzur, Godot Engine contributors")
        .licenca("MIT")
        .endereco("https://godotengine.org/license/")
        .uso(tx("godot-creditos-godot"));
    if !motor.licenca.is_empty() {
        godot = godot.texto(motor.licenca.as_str());
    }
    v.push(godot);
    if !motor.componentes.is_empty() {
        v.push(
            Credito::novo(tx("godot-creditos-componentes_nome"))
                .licenca(tx("godot-creditos-componentes_licenca"))
                .endereco("https://godotengine.org/license/")
                .uso(tx("godot-creditos-componentes"))
                .texto(motor.componentes.as_str())
                .texto(motor.licencas.as_str()),
        );
    }
    v.push(
        Credito::novo("Sparkplug B (sparkplug_b.proto)")
            .autor("Cirrus Link Solutions, Eclipse Tahu")
            .licenca("EPL-2.0")
            .endereco("https://github.com/eclipse-tahu/tahu")
            .uso(tx("godot-creditos-sparkplug")),
    );
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    /// Every folder of `assets/terceiros` is in the window, with what its card says.
    #[test]
    fn every_third_party_package_is_in_the_credits() {
        let raiz = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/terceiros");
        let mut pastas: Vec<String> = std::fs::read_dir(&raiz)
            .unwrap()
            .flatten()
            .filter(|e| e.path().is_dir())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        pastas.sort();
        let mut listados: Vec<String> = PACOTES.iter().map(|p| p.pasta.to_owned()).collect();
        listados.sort();
        assert_eq!(
            pastas, listados,
            "um pacote de assets/terceiros não está em creditos.rs"
        );
        for p in &PACOTES {
            for c in ["Pacote", "Autor", "Licença", "Fonte"] {
                assert!(!campo(p.ficha, c).is_empty(), "{}: sem {c}", p.pasta);
            }
            let original = raiz.join(p.pasta).join("LICENCA_ORIGINAL.txt").is_file();
            assert_eq!(original, p.original.is_some(), "{}", p.pasta);
        }
    }

    /// A licence that asks for attribution has its sentence, word for word.
    #[test]
    fn what_requires_attribution_says_it() {
        for p in &PACOTES {
            let cc0 = campo(p.ficha, "Licença").starts_with("CC0");
            assert_eq!(cc0, p.frase.is_empty(), "{}", p.pasta);
            assert!(p.ficha.contains(p.frase), "{}: a frase da ficha", p.pasta);
        }
        let md = include_str!("../../../assets/terceiros/CREDITOS.md").replace(['\r', '\n'], " ");
        assert!(md.contains(FRASE_KOLOS));
        let v = do_app(&Motor::default());
        assert_eq!(v[0].frase, FRASE_KOLOS, "first in the list");
    }

    /// The Rust list reads, leaves out the crates of UTSim and has a text for each.
    #[test]
    fn the_rust_list_is_complete() {
        let v = utsim_ui_tema::creditos::ler(include_str!("../creditos.json")).unwrap();
        assert!(v.len() > 100, "{}", v.len());
        for c in &v {
            assert!(!c.nome.starts_with("utsim-"), "{}", c.nome);
            assert!(!c.licenca.is_empty(), "{}: sem licença", c.nome);
            assert!(!c.textos.is_empty(), "{}: sem o texto da licença", c.nome);
        }
        assert!(v.iter().any(|c| c.nome == "godot"));
    }
}
