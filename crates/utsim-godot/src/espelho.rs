//! The mirror of the digital twin in the 3D view: reads the live state of the plant that
//! `utsim gemeo` writes (`--espelho arquivo.json`, or the route `/api/gemeo/espelho` of
//! its panel) and says whether it is live, stale, cut off or over. Pure (no Godot types),
//! unit tested; the class `UtsimEspelho` ([`crate::espelho_class`]) hands it to GDScript.
//!
//! The message is `utsim_twin::espelho::Espelho` (format 1); the contract file
//! `examples/gemeo/espelho-exemplo.json`, written by the twin's tests, is read by the
//! tests here. Unknown fields are ignored and missing ones take their defaults, so a newer
//! twin still talks to an older view.
//!
//! A thread reads the source every [`INTERVALO`] and keeps the last message that parsed
//! (a file caught half written, or a request that failed, keeps the previous one); the
//! view asks [`Leitor::leitura`] once per frame without waiting.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde::Deserialize;
use utsim_core::State;

/// How often the source is read.
pub const INTERVALO: Duration = Duration::from_millis(200);
/// The producer writes every 200 ms: a message unchanged for this long means it stopped.
pub const SEM_ESCRITA: Duration = Duration::from_secs(3);
/// A last reading older than this (by the producer's clock) is stale data.
pub const VELHO_MS: u64 = 5_000;
/// The panel's route.
pub const ROTA: &str = "/api/gemeo/espelho";

/// What an object is doing (`utsim_twin::espelho::Fase`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fase {
    Operando,
    Setup,
    Parada,
    Falha,
}

impl Fase {
    /// The simulation state drawn with the same colour in the playback.
    pub fn estado(self) -> State {
        match self {
            Fase::Operando => State::Processing,
            Fase::Setup => State::Setup,
            Fase::Parada => State::Idle,
            Fase::Falha => State::Down,
        }
    }

    pub fn nome(self) -> &'static str {
        match self {
            Fase::Operando => "operando",
            Fase::Setup => "setup",
            Fase::Parada => "parada",
            Fase::Falha => "falha",
        }
    }

    /// The colour of the phase, the playback's colour of its state (sRGB).
    pub fn cor(fase: Option<Fase>) -> [f32; 3] {
        utsim_scene::style::state_color(fase.map(Fase::estado))
    }
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Objeto {
    pub fase: Option<Fase>,
    pub estado: Option<String>,
    pub desde: Option<f64>,
    pub conteudo: Option<f64>,
    pub entradas: f64,
    pub saidas: f64,
    pub posicao: Option<[f64; 3]>,
    pub atualizado: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Conexao {
    pub conectada: bool,
    pub recebidas: u64,
    pub erro: Option<String>,
}

/// The message (format 1).
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Mensagem {
    pub formato: u32,
    pub modelo: String,
    /// `ao_vivo` or `reproducao`.
    pub origem: String,
    pub tempo: f64,
    pub hora_ms: Option<u64>,
    pub gerado_ms: u64,
    pub idade_ms: Option<u64>,
    pub fim: bool,
    pub recebidas: u64,
    pub conexoes: BTreeMap<String, Conexao>,
    pub objetos: BTreeMap<String, Objeto>,
    pub kpis: BTreeMap<String, f64>,
    pub alertas: usize,
}

/// Where the mirror comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fonte {
    Arquivo(PathBuf),
    /// The panel of a twin (`http://host:porta`, the route [`ROTA`]).
    Http {
        host: String,
        porta: u16,
    },
}

impl Fonte {
    /// `http://127.0.0.1:8080` (any path is replaced by [`ROTA`]) or a file path.
    pub fn de(texto: &str) -> Result<Fonte, String> {
        let t = texto.trim();
        if t.is_empty() {
            return Err(crate::texto::tx("godot-espelho-fonte_vazia").into());
        }
        let Some(rest) = t.strip_prefix("http://") else {
            if t.starts_with("https://") {
                return Err(crate::texto::tx("godot-espelho-https").into());
            }
            return Ok(Fonte::Arquivo(PathBuf::from(t)));
        };
        let authority = rest.split('/').next().unwrap_or_default();
        let (host, porta) = authority.rsplit_once(':').ok_or_else(|| {
            crate::texto::fx(
                "godot-espelho-falta_porta",
                &[("t", crate::texto::sx(t.to_string()))],
            )
        })?;
        let porta: u16 = porta.parse().map_err(|_| {
            crate::texto::fx(
                "godot-espelho-porta_invalida",
                &[("t", crate::texto::sx(t.to_string()))],
            )
        })?;
        if host.is_empty() {
            return Err(crate::texto::fx(
                "godot-espelho-falta_endereco",
                &[("t", crate::texto::sx(t.to_string()))],
            ));
        }
        Ok(Fonte::Http {
            host: host.to_string(),
            porta,
        })
    }

    /// Reads the message once.
    pub fn ler(&self) -> Result<Mensagem, String> {
        let bytes = match self {
            Fonte::Arquivo(p) => std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()))?,
            Fonte::Http { host, porta } => http_get(host, *porta, ROTA)?,
        };
        let m: Mensagem = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        if m.formato != 1 {
            return Err(crate::texto::fx(
                "godot-espelho-formato",
                &[("n", crate::texto::vx(&m.formato))],
            ));
        }
        Ok(m)
    }
}

/// `GET` with `Connection: close` (the panel answers with a `Content-Length`).
fn http_get(host: &str, porta: u16, path: &str) -> Result<Vec<u8>, String> {
    let addr = (host, porta)
        .to_socket_addrs()
        .map_err(|e| format!("{host}:{porta}: {e}"))?
        .next()
        .ok_or_else(|| {
            crate::texto::fx(
                "godot-espelho-endereco_nao_encontrado",
                &[("t", crate::texto::sx(format!("{host}:{porta}")))],
            )
        })?;
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_secs(1))
        .map_err(|e| format!("{host}:{porta}: {e}"))?;
    let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
    // One write: a request in pieces may be read in part by the server, which then
    // resets the connection when it closes.
    let req = format!(
        "GET {path} HTTP/1.1
Host: {host}:{porta}
Connection: close

"
    );
    s.write_all(req.as_bytes()).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    s.read_to_end(&mut out).map_err(|e| e.to_string())?;
    let split = out
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or("resposta HTTP incompleta")?;
    let head = String::from_utf8_lossy(&out[..split]);
    let status = head.lines().next().unwrap_or_default();
    if !status.split_whitespace().nth(1).is_some_and(|c| c == "200") {
        return Err(format!("{host}:{porta}{path}: {status}"));
    }
    Ok(out[split + 4..].to_vec())
}

/// How the view should present the mirror.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Situacao {
    /// Nothing read yet.
    Aguardando,
    AoVivo,
    /// The producer is writing, but its last reading is old.
    DadosVelhos,
    /// The producer stopped writing, or a connection to the plant is down.
    SemConexao,
    /// The session ended (end of the recording, Ctrl+C).
    Encerrado,
}

impl Situacao {
    pub fn nome(self) -> &'static str {
        match self {
            Situacao::Aguardando => "aguardando",
            Situacao::AoVivo => "ao_vivo",
            Situacao::DadosVelhos => "dados_velhos",
            Situacao::SemConexao => "sem_conexao",
            Situacao::Encerrado => "encerrado",
        }
    }
}

/// The situation and its detail: the seconds of silence (`DadosVelhos`, `SemConexao`
/// without writes) and the connection that is down (`SemConexao`).
#[derive(Clone, Debug, PartialEq)]
pub struct Diagnostico {
    pub situacao: Situacao,
    pub segundos: f64,
    pub conexao: Option<String>,
    pub erro: Option<String>,
}

/// The situation of the mirror: `msg` the last message read, `parado` how long it has
/// not changed (by the reader's clock), `erro` the last read error.
pub fn diagnostico(msg: Option<&Mensagem>, parado: Duration, erro: Option<&str>) -> Diagnostico {
    let d = |situacao, segundos, conexao: Option<&String>, erro: Option<&str>| Diagnostico {
        situacao,
        segundos,
        conexao: conexao.cloned(),
        erro: erro.map(str::to_string),
    };
    let Some(m) = msg else {
        return match erro {
            Some(e) => d(Situacao::SemConexao, 0.0, None, Some(e)),
            None => d(Situacao::Aguardando, 0.0, None, None),
        };
    };
    if m.fim {
        return d(Situacao::Encerrado, 0.0, None, None);
    }
    if parado >= SEM_ESCRITA {
        return d(Situacao::SemConexao, parado.as_secs_f64(), None, erro);
    }
    if let Some((nome, c)) = m.conexoes.iter().find(|(_, c)| !c.conectada) {
        return d(Situacao::SemConexao, 0.0, Some(nome), c.erro.as_deref());
    }
    match m.idade_ms {
        Some(ms) if ms > VELHO_MS => d(Situacao::DadosVelhos, ms as f64 / 1000.0, None, None),
        _ => d(Situacao::AoVivo, 0.0, None, None),
    }
}

#[derive(Default)]
struct Interno {
    msg: Option<Mensagem>,
    /// When the last message that differs from the one before arrived.
    mudou: Option<Instant>,
    erro: Option<String>,
    /// Messages read that changed something.
    lidas: u64,
}

impl Interno {
    fn receber(&mut self, r: Result<Mensagem, String>, agora: Instant) {
        match r {
            Ok(m) => {
                if self.msg.as_ref() != Some(&m) {
                    self.mudou = Some(agora);
                    self.lidas += 1;
                }
                self.msg = Some(m);
                self.erro = None;
            }
            Err(e) => self.erro = Some(e),
        }
    }
}

/// What the view reads each frame.
#[derive(Clone, Debug)]
pub struct Leitura {
    pub mensagem: Option<Mensagem>,
    pub diagnostico: Diagnostico,
    pub lidas: u64,
}

/// Reads a source in its own thread (see the module docs). Dropping it stops the thread.
pub struct Leitor {
    fonte: Fonte,
    interno: Arc<Mutex<Interno>>,
    criado: Instant,
    parar: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Leitor {
    pub fn abrir(fonte: Fonte) -> Leitor {
        Leitor::com_intervalo(fonte, INTERVALO)
    }

    pub fn com_intervalo(fonte: Fonte, intervalo: Duration) -> Leitor {
        let interno = Arc::new(Mutex::new(Interno::default()));
        let parar = Arc::new(AtomicBool::new(false));
        let thread = {
            let (fonte, interno, parar) = (fonte.clone(), interno.clone(), parar.clone());
            std::thread::spawn(move || {
                while !parar.load(Ordering::Relaxed) {
                    let r = fonte.ler();
                    if let Ok(mut i) = interno.lock() {
                        i.receber(r, Instant::now());
                    }
                    std::thread::sleep(intervalo);
                }
            })
        };
        Leitor {
            fonte,
            interno,
            criado: Instant::now(),
            parar,
            thread: Some(thread),
        }
    }

    pub fn fonte(&self) -> &Fonte {
        &self.fonte
    }

    pub fn leitura(&self) -> Leitura {
        let Ok(i) = self.interno.lock() else {
            return Leitura {
                mensagem: None,
                diagnostico: diagnostico(None, Duration::ZERO, Some("leitor indisponível")),
                lidas: 0,
            };
        };
        let parado = i.mudou.unwrap_or(self.criado).elapsed();
        Leitura {
            diagnostico: diagnostico(i.msg.as_ref(), parado, i.erro.as_deref()),
            mensagem: i.msg.clone(),
            lidas: i.lidas,
        }
    }
}

impl Drop for Leitor {
    fn drop(&mut self) {
        self.parar.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exemplo() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/gemeo/espelho-exemplo.json")
    }

    #[test]
    fn reads_the_twins_contract_file() {
        let m = Fonte::Arquivo(exemplo()).ler().unwrap();
        assert_eq!(m.modelo, "linha");
        assert_eq!(m.origem, "reproducao");
        assert!(m.fim);
        let maq = &m.objetos["maquina"];
        assert_eq!(maq.fase, Some(Fase::Operando));
        assert!(maq.conteudo.is_some() && maq.saidas > 0.0);
        assert!(m.objetos["fila"].conteudo.is_some());
        assert!(m.kpis.contains_key("maquina.utilizacao"));
    }

    #[test]
    fn sources_from_text() {
        assert_eq!(
            Fonte::de(" http://127.0.0.1:8080/gemeo ").unwrap(),
            Fonte::Http {
                host: "127.0.0.1".into(),
                porta: 8080
            }
        );
        assert_eq!(
            Fonte::de("C:/fabrica/estado.json").unwrap(),
            Fonte::Arquivo(PathBuf::from("C:/fabrica/estado.json"))
        );
        assert!(Fonte::de("http://127.0.0.1").is_err());
        assert!(Fonte::de("https://x:1").is_err());
        assert!(Fonte::de("").is_err());
    }

    #[test]
    fn phases_have_the_playback_colours() {
        assert_eq!(
            Fase::cor(Some(Fase::Falha)),
            utsim_scene::style::state_color(Some(State::Down))
        );
        assert_ne!(
            Fase::cor(Some(Fase::Operando)),
            Fase::cor(Some(Fase::Setup))
        );
        assert_eq!(Fase::cor(None), utsim_scene::style::state_color(None));
    }

    fn msg() -> Mensagem {
        let mut m = Mensagem {
            formato: 1,
            idade_ms: Some(300),
            ..Default::default()
        };
        m.conexoes.insert(
            "clp".into(),
            Conexao {
                conectada: true,
                ..Default::default()
            },
        );
        m
    }

    #[test]
    fn the_situation_says_live_stale_cut_off_or_over() {
        let s = Duration::from_millis(100);
        let sit = |m: Option<&Mensagem>, p, e| diagnostico(m, p, e).situacao;
        assert_eq!(sit(None, s, None), Situacao::Aguardando);
        assert_eq!(sit(None, s, Some("não achei")), Situacao::SemConexao);
        let mut m = msg();
        assert_eq!(sit(Some(&m), s, None), Situacao::AoVivo);
        m.idade_ms = Some(12_000);
        let d = diagnostico(Some(&m), s, None);
        assert_eq!(d.situacao, Situacao::DadosVelhos);
        assert_eq!(d.segundos, 12.0);
        m.idade_ms = Some(300);
        // The producer stopped writing.
        let d = diagnostico(Some(&m), Duration::from_secs(4), Some("x"));
        assert_eq!((d.situacao, d.segundos), (Situacao::SemConexao, 4.0));
        // A connection to the plant is down.
        let c = m.conexoes.get_mut("clp").unwrap();
        c.conectada = false;
        c.erro = Some("tempo esgotado".into());
        let d = diagnostico(Some(&m), s, None);
        assert_eq!(d.situacao, Situacao::SemConexao);
        assert_eq!(d.conexao.as_deref(), Some("clp"));
        assert_eq!(d.erro.as_deref(), Some("tempo esgotado"));
        m.fim = true;
        assert_eq!(
            sit(Some(&m), Duration::from_secs(60), None),
            Situacao::Encerrado
        );
    }

    #[test]
    fn a_failed_read_keeps_the_last_message() {
        let mut i = Interno::default();
        let t0 = Instant::now();
        i.receber(Ok(msg()), t0);
        i.receber(
            Err("arquivo pela metade".into()),
            t0 + Duration::from_secs(1),
        );
        assert!(i.msg.is_some());
        assert_eq!(i.mudou, Some(t0));
        assert_eq!(i.lidas, 1);
        // The same message again does not count as a change.
        i.receber(Ok(msg()), t0 + Duration::from_secs(2));
        assert_eq!(i.mudou, Some(t0));
        assert!(i.erro.is_none());
    }

    #[test]
    fn the_reader_follows_a_file_and_an_http_panel() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("estado.json");
        std::fs::copy(exemplo(), &path).unwrap();
        let leitor = Leitor::com_intervalo(Fonte::Arquivo(path), Duration::from_millis(10));
        let t = Instant::now();
        while leitor.leitura().mensagem.is_none() && t.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(10));
        }
        let l = leitor.leitura();
        assert_eq!(l.diagnostico.situacao, Situacao::Encerrado);
        drop(leitor);

        // A panel answering once, as the twin's does.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let porta = listener.local_addr().unwrap().port();
        let body = std::fs::read(exemplo()).unwrap();
        let server = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut req = Vec::new();
            let mut buf = [0u8; 256];
            while !req.ends_with(
                b"

",
            ) {
                let n = s.read(&mut buf).unwrap();
                assert!(n > 0, "pedido incompleto");
                req.extend_from_slice(&buf[..n]);
            }
            let req = String::from_utf8_lossy(&req).to_string();
            write!(
                s,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",
                body.len()
            )
            .unwrap();
            s.write_all(&body).unwrap();
            req
        });
        let m = Fonte::Http {
            host: "127.0.0.1".into(),
            porta,
        }
        .ler()
        .unwrap();
        let req = server.join().unwrap();
        assert!(req.starts_with("GET /api/gemeo/espelho HTTP/1.1"), "{req}");
        assert!(req.contains(&format!("Host: 127.0.0.1:{porta}")));
        assert_eq!(m.modelo, "linha");
    }
}
