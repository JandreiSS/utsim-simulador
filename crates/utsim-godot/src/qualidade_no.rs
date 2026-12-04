//! What UTSim Qualidade recorded for a node, read only, for the node's Qualidade tab
//! (stage Q1 of the quality summary): the unit folder the model lives in, the work stations
//! linked to the node, its open non-conformities and the open actions of its 8Ds and NCs.
//!
//! The model of a UTSim Qualidade project lives inside the unit folder (`modelos/`), so the
//! unit is the nearest folder above the model that has `unidade.json`. A station is the
//! node's when it points to this object of this model (or names no model). An NC is the
//! node's when it names the node or one of its stations; an 8D, when it is of one of its
//! stations or came from one of its NCs. The same rules as the app's "unidade no nó" strip.
//!
//! The control charts (stage Q2): for each control-plan line of the node (of one of its
//! stations, or of a characteristic of the node in the model), the frozen limits of the
//! line (the node's; without them, the ones without node; or the only record of the
//! characteristic) applied in phase II to every measurement launched on the line, in order,
//! with the Western Electric rules: the family's `cep::fase2`, the same the app's
//! collection applies. The last signal is computed on reading; nothing new is saved.
//!
//! The measuring instruments (stage Q3): the instruments registered at the node's stations,
//! with the next calibration (last calibration plus the interval) and how long the MSA is
//! valid (the date of the latest MSA study of the Ferramentas that names the instrument,
//! by its code without case or spaces, plus the instrument's MSA validity), as UTSim
//! Qualidade's instrument screen computes them. Only dates: the MSA verdict needs the
//! study's computation, which comes with a newer family, so the tab sends it to the app.
//!
//! The NC, the 8D, the frozen limits, the launches, the instruments and the MSA studies are
//! read through small local records with only the fields shown, all
//! optional, so a newer app that adds fields is still read. Nothing is written.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::Deserialize;
use utsim_posto::pasta::MANIFESTO;
use utsim_posto::{POSTOS, Posto, Unidade};
use utsim_qualidade_core::cep::{Conjunto, Origem, fase2};
use utsim_qualidade_core::planos::{CONTROLE, LinhaControle};
use utsim_quality::{Limits, RuleSet};

/// Collections of UTSim Qualidade.
pub const NCS: &str = "nao_conformidades";
pub const OITO_D: &str = "oito_d";
pub const LIMITES: &str = "cep_limites";
pub const MEDICOES: &str = "cep_medicoes";
pub const INSTRUMENTOS: &str = "instrumentos";
pub const ESTUDOS: &str = "estudos";

/// The MSA tools of the Ferramentas (`Ferramenta::e_msa` of the family's `utsim-estudo`).
const FERRAMENTAS_MSA: [&str; 4] = ["msa", "msa_tipo1", "msa_linearidade", "msa_atributos"];

/// Days before a due date when it starts to show (the app's `instrumentos::AVISO_DIAS`).
pub const AVISO_DIAS: i64 = 30;

/// How often the open unit is read again (other people's operations come by the Drive).
pub const RELER: Duration = Duration::from_secs(4);

/// Lines of each list shown in the tab.
pub const MAX_LINHAS: usize = 5;

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct Nc {
    id: String,
    data: String,
    posto: String,
    objeto: String,
    defeito: String,
    quantidade: u32,
    disposicao: String,
    encerrada: bool,
    responsavel: String,
    prazo: String,
    oito_d: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct Tarefa {
    acao: String,
    responsavel: String,
    prazo: String,
    feita: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct Corretiva {
    tarefa: Tarefa,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct Prevencao {
    acoes: Vec<Tarefa>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct OitoD {
    id: String,
    titulo: String,
    posto: String,
    contencao: Vec<Tarefa>,
    acoes: Vec<Corretiva>,
    prevencao: Prevencao,
    encerrado_em: String,
}

#[derive(Clone, Debug, Deserialize)]
struct Congelados {
    #[serde(default)]
    caracteristica: String,
    #[serde(default)]
    objeto: String,
    limites: Limits,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct Lancamento {
    linha: String,
    quando: String,
    ordem: usize,
    valores: Vec<f64>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(default)]
struct Instrumento {
    codigo: String,
    posto: String,
    calibrado_em: String,
    intervalo_calibracao: u32,
    validade_msa: u32,
}

impl Default for Instrumento {
    fn default() -> Self {
        Instrumento {
            codigo: String::new(),
            posto: String::new(),
            calibrado_em: String::new(),
            intervalo_calibracao: 365,
            validade_msa: 365,
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct ParametrosMsa {
    instrumento: String,
    data_msa: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct AplicacaoMsa {
    ferramenta: String,
    parametros: ParametrosMsa,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct EstudoMsa {
    aplicacoes: Vec<AplicacaoMsa>,
}

/// How a due date stands on a day.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Prazo {
    Vencido,
    /// Due within [`AVISO_DIAS`] days (today included).
    AVencer,
    EmDia,
    SemData,
}

impl Prazo {
    pub fn de(vencimento: &str, hoje: &str) -> Prazo {
        match (dias_de_data(vencimento), dias_de_data(hoje)) {
            (Some(v), Some(h)) if v < h => Prazo::Vencido,
            (Some(v), Some(h)) if v - h <= AVISO_DIAS => Prazo::AVencer,
            (Some(_), Some(_)) => Prazo::EmDia,
            _ => Prazo::SemData,
        }
    }
}

/// An instrument of the node's stations.
#[derive(Clone, Debug, PartialEq)]
pub struct InstrumentoNo {
    pub codigo: String,
    /// Next calibration (`AAAA-MM-DD`; empty without a calibration recorded).
    pub calibrar_ate: String,
    pub calibracao: Prazo,
    /// Date of the latest MSA study of the instrument (empty: none).
    pub msa_em: String,
    /// Until when that MSA is valid (empty without an MSA with date).
    pub msa_ate: String,
    pub msa: Prazo,
}

/// The last signal of a control chart.
#[derive(Clone, Debug, PartialEq)]
pub struct SinalCep {
    /// Subgroup with the signal (1-based, as on the chart).
    pub subgrupo: usize,
    /// The chart panel (`Amplitude móvel (MR)`...), as the family names it.
    pub painel: String,
    /// The rule's code (`N1`, `N5`, `N6`, `WE4`...).
    pub regra: String,
    /// Day of the launch that brought the subgroup (`AAAA-MM-DD`).
    pub data: String,
}

/// The control chart of one characteristic of the node.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CepCaracteristica {
    pub caracteristica: String,
    /// Subgroups launched (0: none, or no limits).
    pub subgrupos: usize,
    /// No frozen limits for the line.
    pub sem_limites: bool,
    /// Limits of an attribute chart (not launched by values).
    pub atributos: bool,
    pub ultimo: Option<SinalCep>,
    /// Phase II could not run (why).
    pub erro: Option<String>,
}

/// Where an open action comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TipoAcao {
    /// D3 of an 8D.
    Contencao,
    /// D5/D6 of an 8D.
    Corretiva,
    /// D7 of an 8D.
    Preventiva,
    /// An open NC: decide or carry out what is done with the parts.
    Disposicao,
}

/// An open NC of the node.
#[derive(Clone, Debug, PartialEq)]
pub struct NcAberta {
    pub data: String,
    pub defeito: String,
    pub quantidade: u32,
    pub prazo: String,
    pub atrasada: bool,
}

/// An open action of the node.
#[derive(Clone, Debug, PartialEq)]
pub struct AcaoAberta {
    pub tipo: TipoAcao,
    /// What to do (empty: the 8D task has no text; for an NC, the defect).
    pub acao: String,
    pub responsavel: String,
    pub prazo: String,
    /// The 8D title, or the NC's date and defect.
    pub origem: String,
    pub atrasada: bool,
    /// The NC still has no decision on the parts.
    pub pendente: bool,
    /// What was decided for the NC's parts (`refugo`, `retrabalho`...), as the app saves it.
    pub disposicao: String,
    pub quantidade: u32,
}

/// What the unit has about the node.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ResumoQualidade {
    /// The unit's name (its `unidade.json`), or the folder's.
    pub unidade: String,
    /// Names of the stations linked to the node.
    pub postos: Vec<String>,
    pub ncs: Vec<NcAberta>,
    pub acoes: Vec<AcaoAberta>,
    /// The control charts of the node's control-plan lines.
    pub cep: Vec<CepCaracteristica>,
    /// The instruments registered at the node's stations, by code.
    pub instrumentos: Vec<InstrumentoNo>,
    /// The unit could not be read (why).
    pub erro: Option<String>,
    /// The model is in no unit folder.
    pub sem_unidade: bool,
}

impl ResumoQualidade {
    pub fn ncs_atrasadas(&self) -> usize {
        self.ncs.iter().filter(|n| n.atrasada).count()
    }

    pub fn acoes_atrasadas(&self) -> usize {
        self.acoes.iter().filter(|a| a.atrasada).count()
    }

    /// Instruments with the calibration or the MSA past due.
    pub fn instrumentos_vencidos(&self) -> usize {
        self.instrumentos
            .iter()
            .filter(|i| i.calibracao == Prazo::Vencido || i.msa == Prazo::Vencido)
            .count()
    }
}

/// The unit folder of a model: the nearest folder above it with `unidade.json`.
pub fn achar_unidade(modelo: &Path) -> Option<PathBuf> {
    modelo
        .parent()?
        .ancestors()
        .find(|d| Unidade::eh_unidade(d))
        .map(Path::to_path_buf)
}

/// A date `AAAA-MM-DD` (as text) passed in `hoje`.
fn atrasado(prazo: &str, hoje: &str) -> bool {
    let p = prazo.trim();
    p.len() == 10 && hoje.len() == 10 && p < hoje
}

fn sem_prefixo(p: &Path) -> PathBuf {
    let p = std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    PathBuf::from(p.to_string_lossy().trim_start_matches(r"\\?\"))
}

fn nome_da_unidade(raiz: &Path) -> String {
    std::fs::read_to_string(raiz.join(MANIFESTO))
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|v| v["nome"].as_str().map(str::to_owned))
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| {
            raiz.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
        })
}

/// The subgroup size of frozen limits (1 for individual values); `None` for attribute charts.
fn tamanho(l: &Limits) -> Option<usize> {
    match l {
        Limits::Variables { n, .. } => Some((*n).max(1)),
        Limits::Fixed { .. } => Some(1),
        _ => None,
    }
}

/// The control chart of line `l`: its limits, its launches in order and phase II.
fn cep_da_linha(
    l: &LinhaControle,
    no_da_linha: &str,
    congelados: &[Congelados],
    lancamentos: &[Lancamento],
) -> CepCaracteristica {
    let nome = l.caracteristica.trim();
    let mut r = CepCaracteristica {
        caracteristica: l.caracteristica.clone(),
        ..CepCaracteristica::default()
    };
    let todos: Vec<&Congelados> = congelados
        .iter()
        .filter(|c| c.caracteristica == nome)
        .collect();
    let reg = todos
        .iter()
        .find(|c| !no_da_linha.is_empty() && c.objeto == no_da_linha)
        .or_else(|| todos.iter().find(|c| c.objeto.is_empty()))
        .or(if todos.len() == 1 {
            todos.first()
        } else {
            None
        });
    let Some(reg) = reg else {
        r.sem_limites = true;
        return r;
    };
    let Some(n) = tamanho(&reg.limites) else {
        r.atributos = true;
        return r;
    };
    let mut meus: Vec<&Lancamento> = lancamentos.iter().filter(|x| x.linha == l.id).collect();
    meus.sort_by(|a, b| a.quando.cmp(&b.quando).then(a.ordem.cmp(&b.ordem)));
    let valores: Vec<f64> = meus
        .iter()
        .flat_map(|x| x.valores.iter().copied())
        .collect();
    let subgrupos: Vec<Vec<f64>> = valores.chunks_exact(n).map(<[f64]>::to_vec).collect();
    r.subgrupos = subgrupos.len();
    if subgrupos.is_empty() {
        return r;
    }
    let conjunto = Conjunto {
        nome: l.caracteristica.clone(),
        origem: Origem::Real,
        subgrupos,
        hash: String::new(),
        avisos: Vec::new(),
    };
    let carta = match fase2(&reg.limites, &conjunto, &RuleSet::western_electric()) {
        Ok(c) => c,
        Err(e) => {
            r.erro = Some(e);
            return r;
        }
    };
    let mut ultimo: Option<(usize, String, String)> = None;
    for p in &carta.panels {
        for v in &p.violations {
            if ultimo.as_ref().is_none_or(|x| v.index + 1 >= x.0) {
                ultimo = Some((v.index + 1, p.name.clone(), v.rule.code()));
            }
        }
    }
    r.ultimo = ultimo.map(|(subgrupo, painel, regra)| {
        // The launch that brought the subgroup.
        let mut ate = 0;
        let data = meus
            .iter()
            .find(|x| {
                ate += x.valores.len();
                ate / n >= subgrupo
            })
            .map(|x| x.quando.chars().take(10).collect())
            .unwrap_or_default();
        SinalCep {
            subgrupo,
            painel,
            regra,
            data,
        }
    });
    r
}

/// What the open unit `u` has about node `no` of the model at `modelo`, on day `hoje`.
/// `caracteristicas`: the node's measured characteristics in the model.
pub fn do_no(
    u: &Unidade,
    modelo: &Path,
    no: &str,
    caracteristicas: &[String],
    hoje: &str,
) -> ResumoQualidade {
    let mut r = ResumoQualidade {
        unidade: nome_da_unidade(u.raiz()),
        ..ResumoQualidade::default()
    };
    let este = sem_prefixo(modelo);
    let mesmo_modelo = |m: &Option<String>| match m.as_deref().map(str::trim) {
        None | Some("") => true,
        Some(m) => sem_prefixo(&u.caminho_modelo(m)) == este,
    };
    let postos: Vec<Posto> = u
        .estado()
        .lista::<Posto>(POSTOS)
        .into_iter()
        .filter(|p| p.objeto.as_deref() == Some(no) && mesmo_modelo(&p.modelo))
        .collect();
    let ids: Vec<&str> = postos.iter().map(|p| p.id.as_str()).collect();
    let ncs: Vec<Nc> = u
        .estado()
        .lista::<Nc>(NCS)
        .into_iter()
        .filter(|n| n.objeto == no || ids.contains(&n.posto.as_str()))
        .collect();
    let das_ncs: Vec<&str> = ncs.iter().filter_map(|n| n.oito_d.as_deref()).collect();
    let oitos: Vec<OitoD> = u
        .estado()
        .lista::<OitoD>(OITO_D)
        .into_iter()
        .filter(|d| d.encerrado_em.trim().is_empty())
        .filter(|d| ids.contains(&d.posto.as_str()) || das_ncs.contains(&d.id.as_str()))
        .collect();
    for d in &oitos {
        let listas: [(TipoAcao, Vec<&Tarefa>); 3] = [
            (TipoAcao::Contencao, d.contencao.iter().collect()),
            (
                TipoAcao::Corretiva,
                d.acoes.iter().map(|a| &a.tarefa).collect(),
            ),
            (TipoAcao::Preventiva, d.prevencao.acoes.iter().collect()),
        ];
        for (tipo, tarefas) in listas {
            for t in tarefas.into_iter().filter(|t| !t.feita) {
                r.acoes.push(AcaoAberta {
                    tipo,
                    acao: t.acao.trim().to_owned(),
                    responsavel: t.responsavel.clone(),
                    prazo: t.prazo.trim().to_owned(),
                    origem: d.titulo.clone(),
                    atrasada: atrasado(&t.prazo, hoje),
                    pendente: false,
                    disposicao: String::new(),
                    quantidade: 0,
                });
            }
        }
    }
    // The actions in the app's order (8D tasks, then the NCs by id), the NCs newest first.
    for n in ncs.iter().filter(|n| !n.encerrada) {
        r.acoes.push(AcaoAberta {
            tipo: TipoAcao::Disposicao,
            acao: n.defeito.clone(),
            responsavel: n.responsavel.clone(),
            prazo: n.prazo.trim().to_owned(),
            origem: format!("{} {}", n.data, n.defeito).trim().to_owned(),
            atrasada: atrasado(&n.prazo, hoje),
            pendente: n.disposicao.is_empty() || n.disposicao == "pendente",
            disposicao: n.disposicao.clone(),
            quantidade: n.quantidade,
        });
        r.ncs.push(NcAberta {
            data: n.data.clone(),
            defeito: n.defeito.clone(),
            quantidade: n.quantidade,
            prazo: n.prazo.trim().to_owned(),
            atrasada: atrasado(&n.prazo, hoje),
        });
    }
    r.ncs.sort_by(|a, b| b.data.cmp(&a.data));
    // By deadline, the oldest first; no deadline at the end.
    r.acoes
        .sort_by(|a, b| (a.prazo.is_empty(), &a.prazo).cmp(&(b.prazo.is_empty(), &b.prazo)));
    // The control charts of the node's control-plan lines.
    let congelados: Vec<Congelados> = u.estado().lista(LIMITES);
    let lancamentos: Vec<Lancamento> = u.estado().lista(MEDICOES);
    let todos_postos: Vec<Posto> = u.estado().lista(POSTOS);
    for l in u
        .estado()
        .lista::<LinhaControle>(CONTROLE)
        .into_iter()
        .filter(|l| ids.contains(&l.posto.as_str()) || caracteristicas.contains(&l.caracteristica))
    {
        let no_da_linha = l
            .objeto_modelo
            .clone()
            .filter(|o| !o.is_empty())
            .or_else(|| {
                todos_postos
                    .iter()
                    .find(|p| p.id == l.posto)
                    .and_then(|p| p.objeto.clone())
            })
            .unwrap_or_default();
        r.cep
            .push(cep_da_linha(&l, &no_da_linha, &congelados, &lancamentos));
    }
    // The instruments of the node's stations.
    let chave = |c: &str| c.trim().to_lowercase();
    let msas: Vec<(String, String)> = u
        .estado()
        .lista::<EstudoMsa>(ESTUDOS)
        .into_iter()
        .flat_map(|e| e.aplicacoes)
        .filter(|a| FERRAMENTAS_MSA.contains(&a.ferramenta.as_str()))
        .filter(|a| !a.parametros.instrumento.trim().is_empty())
        .map(|a| {
            (
                chave(&a.parametros.instrumento),
                a.parametros.data_msa.trim().to_owned(),
            )
        })
        .collect();
    let mut instrumentos: Vec<Instrumento> = u
        .estado()
        .lista::<Instrumento>(INSTRUMENTOS)
        .into_iter()
        .filter(|i| ids.contains(&i.posto.as_str()))
        .collect();
    instrumentos.sort_by_key(|i| chave(&i.codigo));
    for i in instrumentos {
        let k = chave(&i.codigo);
        let msa_em = msas
            .iter()
            .filter(|(c, _)| *c == k)
            .map(|(_, d)| d.clone())
            .max()
            .unwrap_or_default();
        let calibrar_ate = somar_dias(&i.calibrado_em, i.intervalo_calibracao);
        let msa_ate = somar_dias(&msa_em, i.validade_msa);
        r.instrumentos.push(InstrumentoNo {
            codigo: i.codigo.clone(),
            calibracao: Prazo::de(&calibrar_ate, hoje),
            calibrar_ate,
            msa: Prazo::de(&msa_ate, hoje),
            msa_em,
            msa_ate,
        });
    }
    r.postos = postos.into_iter().map(|p| p.nome).collect();
    r
}

/// The measured characteristics of node `no` in the model (its quality block).
pub fn caracteristicas(m: &utsim_model::Model, no: &str) -> Vec<String> {
    m.objects
        .iter()
        .find(|o| o.name == no)
        .and_then(|o| o.quality.as_ref())
        .map(|q| q.characteristics.iter().map(|c| c.name.clone()).collect())
        .unwrap_or_default()
}

/// Today as `AAAA-MM-DD` (UTC, from the system clock).
pub fn hoje() -> String {
    let s = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    data_de_dias(s.div_euclid(86_400))
}

/// The days since 1970-01-01 of a date `AAAA-MM-DD` (`None` if it is not one).
pub fn dias_de_data(data: &str) -> Option<i64> {
    let d = data.trim();
    let mut p = d.splitn(3, '-');
    let (y, m, dia): (i64, i64, i64) = (
        p.next()?.parse().ok()?,
        p.next()?.parse().ok()?,
        p.next()?.parse().ok()?,
    );
    if d.len() != 10 || !(1..=12).contains(&m) || !(1..=31).contains(&dia) {
        return None;
    }
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = if m > 2 { m - 3 } else { m + 9 };
    let doy = (153 * mp + 2) / 5 + dia - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}

/// The date `dias` after `data` (empty when `data` is not a date).
pub fn somar_dias(data: &str, dias: u32) -> String {
    dias_de_data(data).map_or_else(String::new, |d| data_de_dias(d + i64::from(dias)))
}

/// The civil date of a count of days since 1970-01-01.
pub fn data_de_dias(z: i64) -> String {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

/// The unit kept open between frames, read again every [`RELER`].
#[derive(Default)]
pub struct Leitor {
    aberta: Option<Unidade>,
    /// The model whose unit was looked for (a model in no unit is not looked for again).
    modelo: Option<PathBuf>,
    erro: Option<String>,
    lida: Option<Instant>,
}

impl Leitor {
    /// Opens the unit of `modelo` if it is not the one open. True when it changed.
    fn ligar(&mut self, modelo: &Path) -> bool {
        if self.modelo.as_deref() == Some(modelo) {
            return false;
        }
        self.modelo = Some(modelo.to_path_buf());
        self.aberta = None;
        self.erro = None;
        self.lida = Some(Instant::now());
        if let Some(raiz) = achar_unidade(modelo) {
            match Unidade::abrir(&raiz, "utsim-3d") {
                Ok(u) => self.aberta = Some(u),
                Err(e) => self.erro = Some(e.0),
            }
        }
        true
    }

    /// True when the summary must be made again: the model moved (saved elsewhere, another
    /// file), or [`RELER`] passed and the unit has new operations.
    pub fn atualizar(&mut self, modelo: Option<&Path>) -> bool {
        if modelo.is_some() && modelo != self.modelo.as_deref() {
            return true;
        }
        if self.lida.is_some_and(|t| t.elapsed() < RELER) {
            return false;
        }
        self.lida = Some(Instant::now());
        match self.aberta.as_mut().map(Unidade::atualizar) {
            Some(Ok(n)) => n > 0,
            Some(Err(e)) => {
                self.erro = Some(e.0);
                true
            }
            None => false,
        }
    }

    /// The summary of node `no` of the model at `modelo` (`None`: the model was never saved).
    pub fn resumo(
        &mut self,
        modelo: Option<&Path>,
        no: &str,
        caracteristicas: &[String],
    ) -> Option<ResumoQualidade> {
        let modelo = modelo?;
        self.ligar(modelo);
        Some(match (&self.aberta, &self.erro) {
            (_, Some(e)) => ResumoQualidade {
                erro: Some(e.clone()),
                ..ResumoQualidade::default()
            },
            (Some(u), None) => do_no(u, modelo, no, caracteristicas, &hoje()),
            (None, None) => ResumoQualidade {
                sem_unidade: true,
                ..ResumoQualidade::default()
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A unit written by UTSim Qualidade's own code (its records and `Unidade::gravar`), with
    /// what the app's rules give for node `maquina` in `esperado.json`.
    fn fixture() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../godot/roteiros/unidade_qualidade")
    }

    #[test]
    fn a_unit_saved_by_utsim_qualidade_reads_as_the_app_reads_it() {
        let raiz = fixture();
        let esperado: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(raiz.join("esperado.json")).unwrap())
                .unwrap();
        let modelo = raiz.join("modelos/linha.ron");
        assert_eq!(
            achar_unidade(&modelo).map(|p| sem_prefixo(&p)),
            Some(sem_prefixo(&raiz))
        );
        let u = Unidade::abrir(&raiz, "teste").unwrap();
        let no = esperado["no"].as_str().unwrap();
        let r = do_no(&u, &modelo, no, &[], esperado["hoje"].as_str().unwrap());
        assert_eq!(r.unidade, "Fábrica de exemplo");
        let postos: Vec<String> = serde_json::from_value(esperado["postos"].clone()).unwrap();
        assert_eq!(r.postos, postos);
        assert_eq!(
            r.ncs.len() as u64,
            esperado["ncs_abertas"].as_u64().unwrap()
        );
        let tipo = |t: TipoAcao| match t {
            TipoAcao::Contencao => "Contencao",
            TipoAcao::Corretiva => "Corretiva",
            TipoAcao::Preventiva => "Preventiva",
            TipoAcao::Disposicao => "Disposicao",
        };
        let lidas: Vec<(String, String, String)> = r
            .acoes
            .iter()
            .map(|a| (tipo(a.tipo).into(), a.prazo.clone(), a.responsavel.clone()))
            .collect();
        let do_app: Vec<(String, String, String)> = esperado["acoes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| {
                let s = |k: &str| a[k].as_str().unwrap().to_owned();
                (s("tipo"), s("prazo"), s("responsavel"))
            })
            .collect();
        assert_eq!(lidas, do_app);
        // The newest NC first; the late ones on 2026-12-03.
        assert_eq!(r.ncs[0].defeito, "diâmetro fora");
        assert_eq!((r.ncs_atrasadas(), r.acoes_atrasadas()), (1, 2));
        let nc = r
            .acoes
            .iter()
            .find(|a| a.tipo == TipoAcao::Disposicao)
            .unwrap();
        assert!(nc.pendente && nc.quantidade == 12);
        let nc2 = r
            .acoes
            .iter()
            .rfind(|a| a.tipo == TipoAcao::Disposicao)
            .unwrap();
        assert_eq!(
            (nc2.pendente, nc2.disposicao.as_str()),
            (false, "retrabalho")
        );
        // The control charts: the same subgroups and last signal as the app's collection.
        let cep: Vec<serde_json::Value> = r
            .cep
            .iter()
            .map(|c| {
                let mut v = serde_json::json!({
                    "caracteristica": c.caracteristica,
                    "subgrupos": c.subgrupos,
                    "ultimo_sinal": c.ultimo.as_ref().map(|s| serde_json::json!({
                        "subgrupo": s.subgrupo, "painel": s.painel, "regra": s.regra,
                    })),
                });
                if c.sem_limites {
                    v["sem_limites"] = true.into();
                }
                v
            })
            .collect();
        assert_eq!(serde_json::Value::from(cep), esperado["cep"]);
        let d = r.cep[0].ultimo.as_ref().unwrap();
        assert_eq!(d.data.len(), 10);
        // The station of the other node has its own line, not shown here.
        assert!(r.cep.iter().all(|c| c.caracteristica != "etiqueta"));
        // The instruments: the same due dates as the app's instrument screen.
        let inst: Vec<serde_json::Value> = r
            .instrumentos
            .iter()
            .map(|i| {
                serde_json::json!({
                    "codigo": i.codigo, "calibrar_ate": i.calibrar_ate,
                    "msa_ate": i.msa_ate, "msa_em": i.msa_em,
                })
            })
            .collect();
        assert_eq!(serde_json::Value::from(inst), esperado["instrumentos"]);
        let prazos: Vec<(Prazo, Prazo)> = r
            .instrumentos
            .iter()
            .map(|i| (i.calibracao, i.msa))
            .collect();
        assert_eq!(
            prazos,
            [
                (Prazo::EmDia, Prazo::Vencido),
                (Prazo::Vencido, Prazo::EmDia),
                (Prazo::SemData, Prazo::SemData)
            ]
        );
        assert_eq!(r.instrumentos_vencidos(), 2);
    }

    #[test]
    fn a_line_of_a_characteristic_of_the_node_counts_without_a_station() {
        let raiz = fixture();
        let u = Unidade::abrir(&raiz, "teste").unwrap();
        let r = do_no(
            &u,
            &raiz.join("modelos/linha.ron"),
            "fila",
            &["etiqueta".into()],
            "2026-12-03",
        );
        assert_eq!(r.cep.len(), 1);
        // The line's station is of node `saida`; the only frozen record of the
        // characteristic is used, and its 2 individual values are 2 subgroups.
        assert_eq!((r.cep[0].sem_limites, r.cep[0].subgrupos), (false, 2));
    }

    #[test]
    fn another_node_or_another_model_has_nothing() {
        let raiz = fixture();
        let u = Unidade::abrir(&raiz, "teste").unwrap();
        let r = do_no(
            &u,
            &raiz.join("modelos/linha.ron"),
            "fila",
            &[],
            "2026-12-03",
        );
        assert!(r.postos.is_empty() && r.ncs.is_empty() && r.acoes.is_empty());
        // The station of the other model is not this model's.
        let r = do_no(
            &u,
            &raiz.join("modelos/outro.ron"),
            "maquina",
            &[],
            "2026-12-03",
        );
        assert!(r.postos.is_empty());
    }

    #[test]
    fn a_model_in_no_unit_says_so_and_an_unsaved_one_shows_nothing() {
        let dir = std::env::temp_dir().join(format!("utsim-qual-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let modelo = dir.join("m.ron");
        std::fs::write(&modelo, "").unwrap();
        let mut l = Leitor::default();
        assert!(l.resumo(None, "maquina", &[]).is_none());
        let r = l.resumo(Some(&modelo), "maquina", &[]).unwrap();
        assert!(r.sem_unidade && r.erro.is_none());
        let _ = std::fs::remove_dir_all(&dir);
        let mut l = Leitor::default();
        let r = l
            .resumo(Some(&fixture().join("modelos/linha.ron")), "maquina", &[])
            .unwrap();
        assert_eq!((r.ncs.len(), r.acoes.len()), (2, 6));
    }

    #[test]
    fn days_become_dates() {
        assert_eq!(data_de_dias(0), "1970-01-01");
        assert_eq!(data_de_dias(19_723), "2024-01-01");
        assert_eq!(data_de_dias(19_782), "2024-02-29");
        assert!(atrasado("2026-11-30", "2026-12-03"));
        assert!(!atrasado("2026-12-03", "2026-12-03") && !atrasado("", "2026-12-03"));
        for d in [0, 19_723, 19_782, 20_790, -1, 47_482] {
            assert_eq!(dias_de_data(&data_de_dias(d)), Some(d));
        }
        assert_eq!(somar_dias("2026-01-01", 365), "2027-01-01");
        assert_eq!(somar_dias("", 365), "");
        assert_eq!(dias_de_data("2026-13-01"), None);
        assert_eq!(Prazo::de("2026-12-20", "2026-12-03"), Prazo::AVencer);
        assert_eq!(Prazo::de("2027-03-01", "2026-12-03"), Prazo::EmDia);
    }
}
