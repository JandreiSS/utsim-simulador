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
//! Qualidade's instrument screen computes them. With the verdict of that latest MSA (stage
//! F2): the family's `instrumentos::linhas` and `msas_dos_estudos`, which compute each study
//! with `utsim_estudo::calculo::calcular`, the same the app's instrument screen uses.
//!
//! Since stage F3 the rules are the family's (`utsim_qualidade_core`): `no::do_no` gives the
//! node's stations, control-plan lines, NCs and open 8Ds; `acoes::em_aberto` the open
//! actions; `coleta` the limits of a line, its launches and subgroups; `instrumentos` the
//! instruments. The same functions the app uses, so the tab and the app cannot disagree.
//!
//! Before F3, the NC, the 8D, the frozen limits and the launches were read through small local records with only the fields shown, all
//! optional, so a newer app that adds fields is still read. Nothing is written.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use utsim_estudo::{ESTUDOS, Estudo};
use utsim_ferramentas::relatorios::Tone;
use utsim_posto::pasta::MANIFESTO;
use utsim_posto::{POSTOS, Posto, Unidade};
use utsim_qualidade_core::acoes::{self, Tipo};
use utsim_qualidade_core::cep::{Conjunto, Origem, fase2};
use utsim_qualidade_core::coleta::{self, LIMITES, Lancamento, LimitesCongelados, MEDICOES};
use utsim_qualidade_core::instrumentos::{self as inst, Instrumento, linhas, msas_dos_estudos};
use utsim_qualidade_core::nc::Disposicao;
use utsim_qualidade_core::no::do_no as no_na_unidade;
use utsim_qualidade_core::planos::LinhaControle;
use utsim_quality::RuleSet;

/// Days before a due date when it starts to show (the app's `instrumentos::AVISO_DIAS`).
pub const AVISO_DIAS: i64 = 30;

/// How often the open unit is read again (other people's operations come by the Drive).
pub const RELER: Duration = Duration::from_secs(4);

/// Lines of each list shown in the tab.
pub const MAX_LINHAS: usize = 5;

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
    /// The verdict of that MSA study (`None`: no study, or nothing to compute).
    pub veredito: Option<Veredito>,
}

/// The verdict of an MSA study, from the worst tone of its findings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Veredito {
    Aprovado,
    Condicional,
    Reprovado,
}

impl Veredito {
    pub fn de(t: Option<Tone>) -> Option<Veredito> {
        match t? {
            Tone::Ok => Some(Veredito::Aprovado),
            Tone::Warn => Some(Veredito::Condicional),
            Tone::Danger => Some(Veredito::Reprovado),
            Tone::Info => None,
        }
    }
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
    /// A customer complaint: answer within the customer's deadline.
    Resposta,
}

/// An open NC of the node.
#[derive(Clone, Debug, PartialEq)]
pub struct NcAberta {
    pub data: String,
    pub defeito: String,
    pub quantidade: u32,
    pub prazo: String,
    pub atrasada: bool,
    /// Who was operating when it was made (empty: not said).
    pub operador: String,
}

/// An open action of the node.
#[derive(Clone, Debug, PartialEq)]
pub struct AcaoAberta {
    pub tipo: TipoAcao,
    /// What to do (empty: the 8D task has no text; for an NC, the defect; for an answer, the
    /// customer, or the defect without one).
    pub acao: String,
    pub responsavel: String,
    pub prazo: String,
    /// The 8D title, or the NC's date and defect.
    pub origem: String,
    pub atrasada: bool,
    /// The NC still has no decision on the parts.
    pub pendente: bool,
    /// What was decided for the NC's parts.
    pub disposicao: Disposicao,
    pub quantidade: u32,
}

/// Minutes before the next control when it becomes "due within the hour" (the app's
/// `controles::AVISO_MIN`).
pub const AVISO_MIN: i64 = 60;

/// `AAAA-MM-DDTHH:MM[:SS]Z` (or with a space for the `T`) in minutes since 1970, as the
/// app's `controles::minutos`; a bare date is its midnight.
pub fn minutos(quando: &str) -> Option<i64> {
    let q = quando.trim();
    let dias = dias_de_data(q.get(..10)?)?;
    if q.len() == 10 {
        return Some(dias * 1440);
    }
    let h: i64 = q.get(11..13)?.parse().ok()?;
    let m: i64 = q.get(14..16)?.parse().ok()?;
    ((0..24).contains(&h) && (0..60).contains(&m)).then_some(dias * 1440 + h * 60 + m)
}

/// Where the control of a control-plan line with an interval is now (the app's
/// `controles::Situacao`, same rule: the last launch plus the interval against now).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SituacaoControle {
    /// Late by so many minutes.
    Atrasado(i64),
    /// The line never had a launch.
    NuncaMedido,
    /// Due in so many minutes (up to [`AVISO_MIN`]).
    VenceLogo(i64),
    /// Due in so many minutes.
    EmDia(i64),
}

impl SituacaoControle {
    /// With the last launch at `ultimo`, every `intervalo_horas` hours, at `agora` (all in
    /// minutes since 1970).
    pub fn de(ultimo: Option<i64>, intervalo_horas: f64, agora: i64) -> SituacaoControle {
        let Some(u) = ultimo else {
            return SituacaoControle::NuncaMedido;
        };
        let falta = u + (intervalo_horas * 60.0).round() as i64 - agora;
        if falta < 0 {
            SituacaoControle::Atrasado(-falta)
        } else if falta <= AVISO_MIN {
            SituacaoControle::VenceLogo(falta)
        } else {
            SituacaoControle::EmDia(falta)
        }
    }

    /// Someone has to measure: late or never measured.
    pub fn pendente(self) -> bool {
        matches!(
            self,
            SituacaoControle::Atrasado(_) | SituacaoControle::NuncaMedido
        )
    }

    /// The most urgent first, as the app's Controles screen: late (the oldest first),
    /// never measured, due soon, on time.
    fn ordem(self) -> (u8, i64) {
        match self {
            SituacaoControle::Atrasado(m) => (0, -m),
            SituacaoControle::NuncaMedido => (1, 0),
            SituacaoControle::VenceLogo(m) => (2, m),
            SituacaoControle::EmDia(m) => (3, m),
        }
    }
}

/// A control-plan line of the node with an interval, and where its control is.
#[derive(Clone, Debug, PartialEq)]
pub struct ControleNo {
    pub caracteristica: String,
    pub intervalo_horas: f64,
    /// When the last launch was (as recorded).
    pub ultimo: Option<String>,
    pub situacao: SituacaoControle,
}

/// The controls of `linhas` (the ones with an interval) at `agora` (minutes since 1970),
/// the most urgent first, as the app's `controles::controles`.
fn controles(linhas: &[LinhaControle], lancamentos: &[Lancamento], agora: i64) -> Vec<ControleNo> {
    let mut v: Vec<ControleNo> = linhas
        .iter()
        .filter_map(|l| {
            let h = l.intervalo_horas.filter(|h| *h > 0.0)?;
            let ultimo = lancamentos
                .iter()
                .filter(|x| x.linha == l.id && minutos(&x.quando).is_some())
                .max_by(|a, b| (a.quando.as_str(), a.ordem).cmp(&(b.quando.as_str(), b.ordem)))
                .map(|x| x.quando.clone());
            let u = ultimo.as_deref().and_then(minutos);
            Some(ControleNo {
                caracteristica: l.caracteristica.clone(),
                intervalo_horas: h,
                situacao: SituacaoControle::de(u, h, agora),
                ultimo,
            })
        })
        .collect();
    v.sort_by(|a, b| {
        a.situacao
            .ordem()
            .cmp(&b.situacao.ordem())
            .then(a.caracteristica.cmp(&b.caracteristica))
    });
    v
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
    /// Files of the unit that did not read (relative to it): left out of the summary.
    pub ilegiveis: Vec<String>,
    /// The node's control-plan lines with an interval, the most urgent first.
    pub controles: Vec<ControleNo>,
    /// The model is in no unit folder.
    pub sem_unidade: bool,
}

impl ResumoQualidade {
    /// Controls late, never measured and due within the hour.
    pub fn controles_contagem(&self) -> (usize, usize, usize) {
        let conta = |f: &dyn Fn(SituacaoControle) -> bool| {
            self.controles.iter().filter(|c| f(c.situacao)).count()
        };
        (
            conta(&|x| matches!(x, SituacaoControle::Atrasado(_))),
            conta(&|x| x == SituacaoControle::NuncaMedido),
            conta(&|x| matches!(x, SituacaoControle::VenceLogo(_))),
        )
    }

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

    /// Instruments whose latest MSA failed them.
    pub fn instrumentos_reprovados(&self) -> usize {
        self.instrumentos
            .iter()
            .filter(|i| i.veredito == Some(Veredito::Reprovado))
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

/// The path, canonical and without the long-path prefix (to compare unit folders).
#[cfg(test)]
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

/// The control chart of line `l`: its limits ([`coleta::limites_da_linha`]), its launches
/// in order ([`coleta::da_linha`]) cut into subgroups, and phase II.
fn cep_da_linha(
    l: &LinhaControle,
    postos: &[Posto],
    congelados: &[LimitesCongelados],
    lancamentos: &[Lancamento],
) -> CepCaracteristica {
    let mut r = CepCaracteristica {
        caracteristica: l.caracteristica.clone(),
        ..CepCaracteristica::default()
    };
    let Some(reg) = coleta::limites_da_linha(l, postos, congelados) else {
        r.sem_limites = true;
        return r;
    };
    let Some(n) = coleta::tamanho(&reg.limites) else {
        r.atributos = true;
        return r;
    };
    let meus = coleta::da_linha(lancamentos, &l.id);
    let subgrupos = coleta::subgrupos(&meus, n);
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
    r.ultimo = ultimo.map(|(subgrupo, painel, regra)| SinalCep {
        subgrupo,
        painel,
        regra,
        data: coleta::lancamento_do_subgrupo(&meus, n, subgrupo)
            .map(|x| x.dia().to_owned())
            .unwrap_or_default(),
    });
    r
}

/// What the open unit `u` has about node `no` of the model at `modelo`, at `agora`
/// (`AAAA-MM-DDTHH:MMZ`; a bare date is its midnight).
/// `caracteristicas`: the node's measured characteristics in the model.
pub fn do_no(
    u: &Unidade,
    modelo: &Path,
    no: &str,
    caracteristicas: &[String],
    agora: &str,
) -> ResumoQualidade {
    // The deadlines go by the day; the controls by the minute.
    let hoje = agora.get(..10).unwrap_or(agora);
    let agora_min = minutos(agora).unwrap_or(0);
    let mut r = ResumoQualidade {
        unidade: nome_da_unidade(u.raiz()),
        ..ResumoQualidade::default()
    };
    let n = no_na_unidade(u, Some(modelo), no, caracteristicas);
    let ids = n.ids();
    // The open actions, by deadline, as the app's list of actions.
    for a in acoes::em_aberto(&n.oito_d, &n.ncs) {
        let nc = a.nc.and_then(|i| n.ncs.get(i));
        let tipo = match a.tipo {
            Tipo::Contencao => TipoAcao::Contencao,
            Tipo::Corretiva => TipoAcao::Corretiva,
            Tipo::Preventiva => TipoAcao::Preventiva,
            Tipo::Disposicao => TipoAcao::Disposicao,
            Tipo::Resposta => TipoAcao::Resposta,
        };
        let (acao, origem) = match nc {
            Some(c) => (
                if tipo == TipoAcao::Resposta && !c.cliente.trim().is_empty() {
                    c.cliente.trim().to_owned()
                } else {
                    c.defeito.clone()
                },
                format!("{} {}", c.data, c.defeito).trim().to_owned(),
            ),
            None => (a.tarefa.trim().to_owned(), a.titulo.clone()),
        };
        r.acoes.push(AcaoAberta {
            tipo,
            acao,
            responsavel: a.responsavel.clone(),
            prazo: a.prazo.trim().to_owned(),
            origem,
            atrasada: acoes::situacao(&a.prazo, hoje).atrasada(),
            pendente: tipo == TipoAcao::Disposicao && nc.is_some_and(|c| c.disposicao_pendente()),
            disposicao: nc.map_or(Disposicao::Pendente, |c| c.disposicao),
            quantidade: nc.map_or(0, |c| c.quantidade),
        });
    }
    // The open NCs, newest first.
    for c in n.ncs_abertas() {
        r.ncs.push(NcAberta {
            data: c.data.clone(),
            defeito: c.defeito.clone(),
            quantidade: c.quantidade,
            prazo: c.prazo.trim().to_owned(),
            atrasada: c.atrasada(hoje),
            operador: c.operador.trim().to_owned(),
        });
    }
    // The control charts of the node's control-plan lines.
    let congelados: Vec<LimitesCongelados> = u.estado().lista(LIMITES);
    let lancamentos: Vec<Lancamento> = u.estado().lista(MEDICOES);
    let todos_postos: Vec<Posto> = u.estado().lista(POSTOS);
    for l in &n.controle {
        r.cep
            .push(cep_da_linha(l, &todos_postos, &congelados, &lancamentos));
    }
    r.controles = controles(&n.controle, &lancamentos, agora_min);
    // The instruments of the node's stations, with the latest MSA and its verdict.
    let cadastro: Vec<Instrumento> = u
        .estado()
        .lista::<Instrumento>(inst::COLECAO)
        .into_iter()
        .filter(|i| ids.contains(&i.posto.as_str()))
        .collect();
    let estudos: Vec<Estudo> = u.estado().lista(ESTUDOS);
    // Only the registered ones: `linhas` also lists codes that only appear in studies.
    for l in linhas(&cadastro, &msas_dos_estudos(&estudos)) {
        if !l.cadastrado {
            continue;
        }
        let msa = l.ultimo_msa.as_ref();
        r.instrumentos.push(InstrumentoNo {
            codigo: l.instrumento.codigo.clone(),
            calibracao: Prazo::de(&l.calibrar_ate, hoje),
            msa: Prazo::de(&l.msa_ate, hoje),
            msa_em: msa.map(|m| m.data.clone()).unwrap_or_default(),
            veredito: Veredito::de(msa.and_then(|m| m.veredito)),
            calibrar_ate: l.calibrar_ate,
            msa_ate: l.msa_ate,
        });
    }
    r.postos = n.postos.iter().map(|p| p.nome.clone()).collect();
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

/// Now as `AAAA-MM-DDTHH:MMZ` (UTC, from the system clock, as the launches are recorded).
pub fn agora() -> String {
    let s = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let (d, r) = (s.div_euclid(86_400), s.rem_euclid(86_400));
    format!("{}T{:02}:{:02}Z", data_de_dias(d), r / 3600, r % 3600 / 60)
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

/// The files of `u` that do not read (relative to the unit, with `/`).
fn ilegiveis(u: &Unidade) -> Vec<String> {
    u.pendentes
        .keys()
        .map(|p| {
            p.strip_prefix(u.raiz())
                .unwrap_or(p)
                .to_string_lossy()
                .replace('\\', "/")
        })
        .collect()
}

/// The unit kept open between frames, read again every [`RELER`].
#[derive(Default)]
pub struct Leitor {
    aberta: Option<Unidade>,
    /// The model whose unit was looked for (a model in no unit is not looked for again).
    modelo: Option<PathBuf>,
    erro: Option<String>,
    lida: Option<Instant>,
    /// The minute of the last summary: a control gets late with no new operation.
    minuto: Option<i64>,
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
    /// file), or [`RELER`] passed and the unit has new operations or the minute changed
    /// (the controls count by the minute).
    pub fn atualizar(&mut self, modelo: Option<&Path>) -> bool {
        if modelo.is_some() && modelo != self.modelo.as_deref() {
            return true;
        }
        if self.lida.is_some_and(|t| t.elapsed() < RELER) {
            return false;
        }
        self.lida = Some(Instant::now());
        let outro_minuto = self.aberta.is_some() && self.minuto != minutos(&agora());
        match self.aberta.as_mut().map(Unidade::atualizar) {
            Some(Ok(n)) => n > 0 || outro_minuto,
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
        let agora = agora();
        self.minuto = minutos(&agora);
        Some(match (&self.aberta, &self.erro) {
            (_, Some(e)) => ResumoQualidade {
                erro: Some(e.clone()),
                ..ResumoQualidade::default()
            },
            (Some(u), None) => ResumoQualidade {
                ilegiveis: ilegiveis(u),
                ..do_no(u, modelo, no, caracteristicas, &agora)
            },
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
            TipoAcao::Resposta => "Resposta",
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
        // Who was operating, as the app saved it (family v0.24.0).
        let operadores: Vec<&str> = r.ncs.iter().map(|n| n.operador.as_str()).collect();
        let do_app: Vec<&str> = esperado["operadores"]
            .as_array()
            .unwrap()
            .iter()
            .map(|o| o.as_str().unwrap())
            .collect();
        assert_eq!(operadores, do_app);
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
            (nc2.pendente, nc2.disposicao),
            (false, Disposicao::Retrabalho)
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
                    "veredito": i.veredito.map(|v| match v {
                        Veredito::Aprovado => "Ok",
                        Veredito::Condicional => "Warn",
                        Veredito::Reprovado => "Danger",
                    }),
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
        assert_eq!(r.instrumentos_reprovados(), 1);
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
    fn the_controls_of_the_node_are_the_apps_controls_screen() {
        let raiz = fixture();
        let esperado: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(raiz.join("esperado.json")).unwrap())
                .unwrap();
        let u = Unidade::abrir(&raiz, "teste").unwrap();
        let agora = esperado["controles"]["agora"].as_str().unwrap();
        let r = do_no(&u, &raiz.join("modelos/linha.ron"), "maquina", &[], agora);
        let lidos: Vec<serde_json::Value> = r
            .controles
            .iter()
            .map(|c| {
                serde_json::json!({
                    "caracteristica": c.caracteristica,
                    "intervalo_horas": c.intervalo_horas,
                    "ultimo": c.ultimo,
                    "situacao": format!("{:?}", c.situacao),
                })
            })
            .collect();
        assert_eq!(
            serde_json::Value::Array(lidos),
            esperado["controles"]["linhas"]
        );
        // Late, never measured and due within the hour; the line without an interval is
        // not a control.
        assert_eq!(r.controles_contagem(), (1, 1, 1));
        assert!(r.controles.iter().all(|c| c.caracteristica != "largura"));
    }

    #[test]
    fn a_control_is_late_after_its_interval_as_in_the_app() {
        use SituacaoControle::*;
        let t = |s: &str| minutos(s).unwrap();
        let u = Some(t("2026-12-03T08:00:00Z"));
        assert_eq!(
            SituacaoControle::de(u, 2.0, t("2026-12-03 08:59")),
            EmDia(61)
        );
        assert_eq!(
            SituacaoControle::de(u, 2.0, t("2026-12-03 09:30")),
            VenceLogo(30)
        );
        assert_eq!(
            SituacaoControle::de(u, 2.0, t("2026-12-03 10:00")),
            VenceLogo(0)
        );
        assert_eq!(
            SituacaoControle::de(u, 2.0, t("2026-12-03 10:01")),
            Atrasado(1)
        );
        assert_eq!(
            SituacaoControle::de(u, 2.0, t("2026-12-03 08:30")),
            EmDia(90)
        );
        assert_eq!(SituacaoControle::de(None, 2.0, 0), NuncaMedido);
        assert!(Atrasado(1).pendente() && NuncaMedido.pendente() && !VenceLogo(5).pendente());
        assert_eq!(minutos("2026-12-03"), Some(t("2026-12-03 00:00")));
        assert_eq!(minutos("2026-12-03T25:00Z"), None);
    }

    /// A copy of the fixture unit in a temporary folder.
    fn copia_da_unidade(nome: &str) -> PathBuf {
        fn copiar(de: &Path, para: &Path) {
            std::fs::create_dir_all(para).unwrap();
            for e in std::fs::read_dir(de).unwrap().flatten() {
                let alvo = para.join(e.file_name());
                if e.path().is_dir() {
                    copiar(&e.path(), &alvo);
                } else {
                    std::fs::copy(e.path(), alvo).unwrap();
                }
            }
        }
        let dir = std::env::temp_dir().join(format!("utsim-qual-{nome}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        copiar(&fixture(), &dir);
        dir
    }

    #[test]
    fn a_bad_file_of_the_unit_is_named_and_a_bad_manifest_is_an_error() {
        let dir = copia_da_unidade("ruim");
        std::fs::write(
            dir.join("ops/1797030563999-qualidade-ffff.json"),
            "{\"op\": ",
        )
        .unwrap();
        let modelo = dir.join("modelos/linha.ron");
        let mut l = Leitor::default();
        let r = l.resumo(Some(&modelo), "maquina", &[]).unwrap();
        // The rest of the unit still reads.
        assert_eq!((r.ncs.len(), r.acoes.len()), (2, 6));
        assert_eq!(r.ilegiveis, vec!["ops/1797030563999-qualidade-ffff.json"]);
        std::fs::write(dir.join("unidade.json"), "{\"nome\": ").unwrap();
        let mut l = Leitor::default();
        let r = l.resumo(Some(&modelo), "maquina", &[]).unwrap();
        assert!(
            r.erro
                .as_deref()
                .is_some_and(|e| e.contains("unidade.json")),
            "{r:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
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
        use utsim_qualidade_core::nc::atrasado;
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
