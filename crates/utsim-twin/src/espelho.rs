//! The mirror: the live state of the plant as one small JSON message, for the 3D view
//! (UTSim 3D) and any other reader that shows the factory as it is now.
//!
//! The twin builds it ([`crate::Twin::espelho`], [`crate::live::Shared::espelho`]) from
//! the observed state of each mapped object; it goes out as
//! - a file rewritten every [`INTERVALO`] by an atomic swap (`--espelho arquivo.json`,
//!   [`escrever`], [`escrever_periodicamente`]): no network and no port;
//! - the route `/api/gemeo/espelho` of the panel ([`crate::panel`]).
//!
//! The message carries its own age ([`Espelho::idade_ms`]: since the last reading, by the
//! producer's clock, which in a paced replay is the recording's), so the reader can say
//! "stale data" without knowing where the data came from; and the wall clock it was
//! written at ([`Espelho::gerado_ms`]): when it stops changing, the producer is gone.
//!
//! Nothing here changes the KPIs, the alerts or the `.gemeo.ron`: the phase
//! ([`Fase`]) only refines the state class with the state name read, when there is one.

use std::collections::BTreeMap;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::config::StateClass;
use crate::live::Shared;

/// Version of the message.
pub const FORMATO: u32 = 1;
/// How often the file is rewritten.
pub const INTERVALO: Duration = Duration::from_millis(200);

/// What an object is doing, as the 3D view colours it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fase {
    Operando,
    Setup,
    Parada,
    Falha,
}

/// State names read as a setup (changeover) of a running object.
const SETUP: &[&str] = &["setup", "changeover", "troca", "preparacao", "preparação"];

impl Fase {
    /// The phase of a state class, refined by the state name read (`setup` is a running
    /// state for the KPIs, a setup for the view). A name of another class (the class is
    /// still waiting for its debounce) does not count.
    pub fn de(class: StateClass, nome: Option<&str>) -> Fase {
        let setup = nome.is_some_and(|n| SETUP.contains(&n.trim().to_lowercase().as_str()));
        match class {
            StateClass::Running if setup => Fase::Setup,
            StateClass::Running => Fase::Operando,
            StateClass::Stopped => Fase::Parada,
            StateClass::Down => Fase::Falha,
        }
    }
}

/// Where the readings come from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Origem {
    /// The plant, through the connectors.
    #[default]
    AoVivo,
    /// A recording replayed (`utsim gemeo reproduzir`).
    Reproducao,
}

/// One object of the mirror.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ObjetoEspelho {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fase: Option<Fase>,
    /// The state name read (`processing`, `blocked`, a code), when it agrees with the
    /// phase; for the label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub estado: Option<String>,
    /// Twin time the phase started.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub desde: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conteudo: Option<f64>,
    pub entradas: f64,
    pub saidas: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub posicao: Option<[f64; 3]>,
    /// Twin time of the last reading of the object.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub atualizado: Option<f64>,
}

/// One connection of the mirror.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ConexaoEspelho {
    pub conectada: bool,
    pub recebidas: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub erro: Option<String>,
}

/// The last closed window.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct JanelaEspelho {
    pub indice: usize,
    pub inicio: f64,
    pub fim: f64,
}

/// The live state of the plant (see the module docs).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Espelho {
    pub formato: u32,
    pub modelo: String,
    pub origem: Origem,
    /// Twin time reached.
    pub tempo: f64,
    /// Wall clock of the last reading applied, ms since 1970 (absent: none yet).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hora_ms: Option<u64>,
    /// Wall clock this message was written at, ms since 1970.
    pub gerado_ms: u64,
    /// Time since the last reading, by the producer's clock (the recording's, in a
    /// paced replay), ms.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idade_ms: Option<u64>,
    /// The session ended (end of the recording, Ctrl+C): nothing more will come.
    pub fim: bool,
    pub recebidas: u64,
    #[serde(default)]
    pub conexoes: BTreeMap<String, ConexaoEspelho>,
    #[serde(default)]
    pub objetos: BTreeMap<String, ObjetoEspelho>,
    /// KPIs of the last closed window.
    #[serde(default)]
    pub kpis: BTreeMap<String, f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub janela: Option<JanelaEspelho>,
    /// Alerts raised so far.
    pub alertas: usize,
}

/// Writes the message to `path` by an atomic swap (a temporary file next to it, then
/// renamed over it): a reader never sees half a message.
pub fn escrever(path: &Path, espelho: &Espelho) -> io::Result<()> {
    let text = serde_json::to_vec(espelho).map_err(io::Error::other)?;
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(&text)?;
        f.flush()?;
    }
    std::fs::rename(&tmp, path)
}

/// A thread that writes the mirror of `shared` to `path` every [`INTERVALO`] until `stop`
/// is set. Write errors (the reader holding the file at that instant) are skipped: the
/// next write tries again. The caller writes the last message after the session ends.
pub fn escrever_periodicamente(
    shared: Arc<Shared>,
    path: PathBuf,
    stop: Arc<AtomicBool>,
) -> JoinHandle<()> {
    std::thread::spawn(move || {
        while !stop.load(Ordering::Relaxed) {
            let _ = escrever(&path, &shared.espelho());
            std::thread::sleep(INTERVALO);
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phases_refine_the_class_with_the_name() {
        assert_eq!(
            Fase::de(StateClass::Running, Some("processing")),
            Fase::Operando
        );
        assert_eq!(Fase::de(StateClass::Running, Some(" Setup ")), Fase::Setup);
        assert_eq!(Fase::de(StateClass::Running, None), Fase::Operando);
        assert_eq!(Fase::de(StateClass::Stopped, Some("setup")), Fase::Parada);
        assert_eq!(Fase::de(StateClass::Down, Some("3")), Fase::Falha);
        assert_eq!(
            serde_json::to_string(&Fase::Operando).unwrap(),
            "\"operando\""
        );
    }

    #[test]
    fn the_file_is_swapped_whole() {
        let dir = std::env::temp_dir().join(format!("utsim-espelho-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("estado.json");
        let mut e = Espelho {
            formato: FORMATO,
            modelo: "linha".into(),
            origem: Origem::AoVivo,
            tempo: 1.0,
            hora_ms: None,
            gerado_ms: 5,
            idade_ms: None,
            fim: false,
            recebidas: 0,
            conexoes: BTreeMap::new(),
            objetos: BTreeMap::new(),
            kpis: BTreeMap::new(),
            janela: None,
            alertas: 0,
        };
        escrever(&path, &e).unwrap();
        e.tempo = 2.0;
        escrever(&path, &e).unwrap();
        let back: Espelho = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(back, e);
        assert!(!dir.join("estado.json.tmp").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
