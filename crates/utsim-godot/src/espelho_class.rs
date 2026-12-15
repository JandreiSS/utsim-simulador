//! A classe `UtsimEspelho` da ponte: entrega ao GDScript o estado ao vivo da fábrica que o
//! gêmeo digital escreve ([`crate::espelho`]): a situação (ao vivo, dados velhos, sem
//! conexão, encerrado) e, por objeto do modelo, a fase real, a cor dela e os contadores. O
//! GDScript só desenha.

use godot::prelude::*;

use crate::espelho::{Fase, Fonte, Leitor, Mensagem};
use crate::put;

/// O espelho de um gêmeo: um arquivo (`utsim gemeo ... --espelho arquivo.json`) ou o
/// painel (`http://127.0.0.1:PORTA`).
#[derive(GodotClass)]
#[class(base = RefCounted, init)]
pub struct UtsimEspelho {
    leitor: Option<Leitor>,
    last_error: String,
    base: Base<RefCounted>,
}

impl UtsimEspelho {
    /// The last message read (for the real frame of the playback).
    pub(crate) fn mensagem(&self) -> Option<Mensagem> {
        self.leitor.as_ref()?.leitura().mensagem
    }
}

fn rgb(c: [f32; 3]) -> Color {
    Color::from_rgb(c[0], c[1], c[2])
}

/// A mirror file that exists must read as one: a file picked by mistake (another JSON, a
/// file cut short) is refused with what to do, instead of a view that never comes. The
/// twin rewrites the file every 200 ms, so a file caught half written is read once more
/// before it is refused. A file that does not exist yet waits for the twin.
fn legivel(f: Fonte) -> Result<Fonte, String> {
    let Fonte::Arquivo(p) = &f else {
        return Ok(f);
    };
    if !p.is_file() {
        return Ok(f);
    }
    if f.ler().is_ok() {
        return Ok(f);
    }
    std::thread::sleep(std::time::Duration::from_millis(250));
    match f.ler() {
        Ok(_) => Ok(f),
        Err(e) => {
            let nome = p.file_name().map(|n| n.to_string_lossy().into_owned());
            Err(crate::arquivo_ruim::espelho(&nome.unwrap_or_default(), &e))
        }
    }
}

#[godot_api]
impl UtsimEspelho {
    /// Começa a ler `fonte` (um arquivo ou `http://endereço:porta`) numa thread própria.
    /// Falso se a fonte não é válida (veja `last_error`); um arquivo que ainda não existe é
    /// válido: a leitura fica "aguardando" ou "sem conexão" até ele aparecer.
    #[func]
    fn abrir(&mut self, fonte: GString) -> bool {
        match Fonte::de(&fonte.to_string()).and_then(legivel) {
            Ok(f) => {
                self.leitor = Some(Leitor::abrir(f));
                self.last_error.clear();
                true
            }
            Err(e) => {
                self.leitor = None;
                self.last_error = e;
                false
            }
        }
    }

    /// Para de ler.
    #[func]
    fn fechar(&mut self) {
        self.leitor = None;
    }

    #[func]
    fn aberto(&self) -> bool {
        self.leitor.is_some()
    }

    #[func]
    fn last_error(&self) -> GString {
        GString::from(self.last_error.as_str())
    }

    /// O estado agora, sem esperar: `{situacao, segundos, conexao, erro, lidas, modelo,
    /// origem, tempo, hora_s, idade_s, recebidas, alertas, objetos, kpis}`.
    ///
    /// `situacao` é `aguardando`, `ao_vivo`, `dados_velhos`, `sem_conexao` ou `encerrado`;
    /// `segundos` o silêncio (dados velhos, gêmeo parado). `hora_s` é a hora da última
    /// leitura em segundos desde 1970 (UTC; -1 sem leitura). `objetos` vai do nome do
    /// objeto do modelo a `{fase, estado, cor, conteudo, entradas, saidas, desde}`: `fase`
    /// `operando`, `setup`, `parada`, `falha` ou vazia; `cor` a da fase na reprodução;
    /// `conteudo` e `desde` -1 quando o gêmeo não sabe.
    #[func]
    fn leitura(&self) -> VarDictionary {
        let mut d = VarDictionary::new();
        let Some(leitor) = &self.leitor else {
            put(&mut d, "situacao", "fechado");
            return d;
        };
        let l = leitor.leitura();
        let g = &l.diagnostico;
        put(&mut d, "situacao", g.situacao.nome());
        put(&mut d, "segundos", g.segundos);
        put(&mut d, "conexao", g.conexao.clone().unwrap_or_default());
        put(&mut d, "erro", g.erro.clone().unwrap_or_default());
        put(&mut d, "lidas", l.lidas as i64);
        let mut objetos = VarDictionary::new();
        let mut kpis = VarDictionary::new();
        if let Some(m) = &l.mensagem {
            put(&mut d, "modelo", m.modelo.as_str());
            put(&mut d, "origem", m.origem.as_str());
            put(&mut d, "tempo", m.tempo);
            put(
                &mut d,
                "hora_s",
                m.hora_ms.map_or(-1.0, |ms| ms as f64 / 1000.0),
            );
            put(
                &mut d,
                "idade_s",
                m.idade_ms.map_or(-1.0, |ms| ms as f64 / 1000.0),
            );
            put(&mut d, "recebidas", m.recebidas as i64);
            put(&mut d, "alertas", m.alertas as i64);
            for (nome, o) in &m.objetos {
                let mut od = VarDictionary::new();
                put(&mut od, "fase", o.fase.map_or("", Fase::nome));
                put(&mut od, "estado", o.estado.clone().unwrap_or_default());
                put(&mut od, "cor", rgb(Fase::cor(o.fase)));
                put(&mut od, "conteudo", o.conteudo.unwrap_or(-1.0));
                put(&mut od, "entradas", o.entradas);
                put(&mut od, "saidas", o.saidas);
                put(&mut od, "desde", o.desde.unwrap_or(-1.0));
                put(&mut objetos, nome, od);
            }
            for (k, v) in &m.kpis {
                put(&mut kpis, k, *v);
            }
        }
        put(&mut d, "objetos", objetos);
        put(&mut d, "kpis", kpis);
        d
    }
}
