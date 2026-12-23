//! O relatório completo de um estudo de simulação, em HTML e PDF: o que foi simulado, o
//! resultado em linguagem simples, a imagem do modelo, os objetos, os dados de entrada, como
//! rodou, os resultados com intervalo de confiança, o gargalo, os cenários e os avisos.
//!
//! O UTSim 3D e o comando `utsim relatorio` chamam a mesma [`documento`], com as
//! replicações que já rodaram: os números saem de `utsim_model::analysis`, escritos por
//! [`numero`] e [`media`], as mesmas funções da janela Resultados. Quem emite escolhe as
//! seções; a que não tem dados sai do relatório e entra na lista do fim, com o motivo.

mod campos;
mod rotulos;

use std::collections::BTreeMap;

use utsim_core::RunReport;
use utsim_core::stats::Summary;
use utsim_ferramentas::relatorios::{
    Block, Chart, ChartKind, Cover, Document, Kpi, Template, Tone, html, pdf,
};
use utsim_idiomas::{Catalogo, Valor};
use utsim_model::analysis::{self, ObjectStats};
use utsim_model::experiment::{ExperimentResult, ScenarioResult};
use utsim_model::{Model, ObjectKind};

pub use campos::{Campo, Entrada, distribuicao, entradas, parametros};

/// Os textos do relatório nas cinco línguas.
pub static TEXTOS: Catalogo = utsim_idiomas::catalogo!("relatorio");
/// Os nomes das telas do UTSim 3D (tipos, campos, colunas), para o relatório falar igual.
pub static TELAS: Catalogo = utsim_idiomas::catalogo!("godot");

fn tx(chave: &'static str) -> &'static str {
    TEXTOS.t(chave)
}

fn fx(chave: &str, args: &[(&str, &str)]) -> String {
    let v: Vec<(&str, Valor)> = args
        .iter()
        .map(|(k, x)| (*k, Valor::from(x.to_string())))
        .collect();
    TEXTOS.f(chave, &v)
}

/// Abaixo deste número de replicações o intervalo de confiança diz pouco.
const POUCAS: usize = 5;
/// Ocupação a partir da qual um recurso está no limite.
const NO_LIMITE: f64 = 0.95;
/// Meia-amplitude relativa das saídas a partir da qual o resultado é pouco preciso.
const IMPRECISO: f64 = 0.10;
/// Quantas barras cabem num gráfico sem virar um borrão.
const BARRAS: usize = 20;

/// As seções que quem emite escolhe, na ordem do relatório.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Secao {
    Resumo,
    Imagem,
    Objetos,
    Entradas,
    Rodada,
    Resultados,
    Ocupacao,
    Cenarios,
    Avisos,
}

impl Secao {
    pub const TODAS: [Secao; 9] = [
        Secao::Resumo,
        Secao::Imagem,
        Secao::Objetos,
        Secao::Entradas,
        Secao::Rodada,
        Secao::Resultados,
        Secao::Ocupacao,
        Secao::Cenarios,
        Secao::Avisos,
    ];

    /// O nome na linha de comando e nas ações da tela.
    pub fn id(self) -> &'static str {
        match self {
            Secao::Resumo => "resumo",
            Secao::Imagem => "imagem",
            Secao::Objetos => "objetos",
            Secao::Entradas => "entradas",
            Secao::Rodada => "rodada",
            Secao::Resultados => "resultados",
            Secao::Ocupacao => "ocupacao",
            Secao::Cenarios => "cenarios",
            Secao::Avisos => "avisos",
        }
    }

    pub fn de_id(id: &str) -> Option<Secao> {
        Secao::TODAS.into_iter().find(|s| s.id() == id.trim())
    }

    pub fn titulo(self) -> &'static str {
        match self {
            Secao::Resumo => tx("secao-resumo"),
            Secao::Imagem => tx("secao-imagem"),
            Secao::Objetos => tx("secao-objetos"),
            Secao::Entradas => tx("secao-entradas"),
            Secao::Rodada => tx("secao-rodada"),
            Secao::Resultados => tx("secao-resultados"),
            Secao::Ocupacao => tx("secao-ocupacao"),
            Secao::Cenarios => tx("secao-cenarios"),
            Secao::Avisos => tx("secao-avisos"),
        }
    }
}

/// O que o relatório mostra.
#[derive(Clone, Copy)]
pub struct Dados<'a> {
    pub model: &'a Model,
    /// As replicações já rodadas.
    pub reports: &'a [RunReport],
    /// A vista do modelo, em PNG ([`imagem_rgb`]).
    pub imagem: Option<&'a [u8]>,
    pub cenarios: Option<&'a ExperimentResult>,
    pub autor: &'a str,
    /// A data como sai na capa ([`data`]).
    pub data: &'a str,
    /// O arquivo do modelo, só o nome (vazio: ainda não foi salvo).
    pub arquivo: &'a str,
}

/// Um número com uns quatro algarismos significativos, sem zeros à direita (`-` quando não
/// é finito).
pub fn numero(x: f64) -> String {
    if !x.is_finite() {
        return "-".into();
    }
    if x == 0.0 {
        return "0".into();
    }
    let digits = (3 - x.abs().log10().floor() as i32).clamp(0, 6) as usize;
    let s = format!("{x:.digits$}");
    let s = if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        s
    };
    if s == "-0" { "0".into() } else { s }
}

/// `média ± meia-amplitude` (`percent`: vezes 100, com `%`).
pub fn media(s: &Summary, percent: bool) -> String {
    if !s.mean.is_finite() {
        return "-".into();
    }
    let (k, unit) = if percent { (100.0, "%") } else { (1.0, "") };
    if s.half_width.is_finite() {
        format!(
            "{} ± {}{unit}",
            numero(s.mean * k),
            numero(s.half_width * k)
        )
    } else {
        format!("{}{unit}", numero(s.mean * k))
    }
}

/// Uma data (`ano, mês, dia`) como se escreve na língua da interface.
pub fn data(ano: i32, mes: u32, dia: u32) -> String {
    match utsim_idiomas::atual() {
        utsim_idiomas::Idioma::En => format!("{ano:04}-{mes:02}-{dia:02}"),
        _ => format!("{dia:02}/{mes:02}/{ano:04}"),
    }
}

/// Um PNG qualquer como o relatório o embute: 8 bits, RGB, sobre branco.
pub fn imagem_rgb(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let ruim = |e: String| fx("erro-imagem", &[("erro", &e)]);
    let mut d = png::Decoder::new(std::io::Cursor::new(bytes));
    d.set_transformations(png::Transformations::normalize_to_color8());
    let mut r = d.read_info().map_err(|e| ruim(e.to_string()))?;
    let size = r
        .output_buffer_size()
        .ok_or_else(|| ruim("tamanho".into()))?;
    let mut buf = vec![0; size];
    let info = r.next_frame(&mut buf).map_err(|e| ruim(e.to_string()))?;
    let over =
        |c: u8, a: u8| ((u32::from(c) * u32::from(a) + 255 * (255 - u32::from(a))) / 255) as u8;
    let px = &buf[..info.buffer_size()];
    let rgb: Vec<u8> = match info.color_type {
        png::ColorType::Rgb => px.to_vec(),
        png::ColorType::Rgba => px
            .chunks_exact(4)
            .flat_map(|p| [over(p[0], p[3]), over(p[1], p[3]), over(p[2], p[3])])
            .collect(),
        png::ColorType::Grayscale => px.iter().flat_map(|g| [*g; 3]).collect(),
        png::ColorType::GrayscaleAlpha => px
            .chunks_exact(2)
            .flat_map(|p| [over(p[0], p[1]); 3])
            .collect(),
        png::ColorType::Indexed => return Err(ruim("paleta".into())),
    };
    let mut out = Vec::new();
    let mut e = png::Encoder::new(&mut out, info.width, info.height);
    e.set_color(png::ColorType::Rgb);
    e.set_depth(png::BitDepth::Eight);
    let mut w = e.write_header().map_err(|e| ruim(e.to_string()))?;
    w.write_image_data(&rgb).map_err(|e| ruim(e.to_string()))?;
    w.finish().map_err(|e| ruim(e.to_string()))?;
    Ok(out)
}

/// Por que uma seção não pode sair, ou `None` quando há o que mostrar.
pub fn falta(d: &Dados, s: Secao) -> Option<&'static str> {
    let rodou = !d.reports.is_empty();
    match s {
        Secao::Resumo | Secao::Resultados | Secao::Ocupacao if !rodou => {
            Some(tx("falta-resultados"))
        }
        Secao::Imagem if d.imagem.is_none() => Some(tx("falta-imagem")),
        Secao::Objetos if d.model.objects.is_empty() => Some(tx("falta-objetos")),
        Secao::Entradas if entradas(d.model).is_empty() => Some(tx("falta-entradas")),
        Secao::Cenarios if d.cenarios.is_none_or(|c| c.scenarios.is_empty()) => {
            Some(tx("falta-cenarios"))
        }
        _ => None,
    }
}

/// O tipo de um objeto como a tela o chama.
pub fn tipo(kind: &ObjectKind) -> &'static str {
    TELAS.t(match kind {
        ObjectKind::Source { .. } => "godot-objeto-fonte",
        ObjectKind::Queue { .. } => "godot-objeto-fila",
        ObjectKind::Processor { .. } => "godot-objeto-processador",
        ObjectKind::Combiner { .. } => "godot-objeto-combinador",
        ObjectKind::Separator { .. } => "godot-objeto-separador",
        ObjectKind::Sink => "godot-objeto-saida",
        ObjectKind::Transporter { .. } => "godot-objeto-transportador",
        ObjectKind::Crane { .. } => "godot-objeto-ponte-rolante",
        ObjectKind::Dispatcher { .. } => "godot-objeto-despachante",
        ObjectKind::Conveyor { .. } => "godot-objeto-esteira",
        ObjectKind::Rack { .. } => "godot-objeto-rack",
    })
}

/// O tipo de um bloco dos resultados como a tela o chama.
fn tipo_resultado(kind: &str) -> String {
    let chave = format!("godot-tipo-{kind}");
    if TELAS.tem(&chave) {
        TELAS.f(&chave, &[])
    } else {
        kind.into()
    }
}

/// As saídas do modelo (o que chegou às Saídas) por replicação.
pub fn saidas(reports: &[RunReport]) -> Summary {
    let v: Vec<f64> = reports
        .iter()
        .map(|r| {
            r.blocks
                .iter()
                .filter(|b| b.kind == "sink")
                .map(|b| b.input as f64)
                .sum()
        })
        .collect();
    utsim_stats::summary(&v, utsim_stats::DEFAULT_LEVEL)
}

/// Os avisos sobre este resultado: o que pode enganar quem lê.
pub fn avisos(d: &Dados, stats: &[ObjectStats]) -> Vec<String> {
    let mut v = Vec::new();
    let n = d.reports.len();
    if n == 0 {
        return vec![tx("falta-resultados").into()];
    }
    if n < POUCAS {
        v.push(fx(
            "aviso-poucas",
            &[("n", &n.to_string()), ("minimo", &POUCAS.to_string())],
        ));
    }
    let s = saidas(d.reports);
    if s.mean <= 0.0 {
        v.push(tx("aviso-sem_saida").into());
    } else if s.half_width.is_finite() && s.half_width / s.mean > IMPRECISO {
        v.push(fx(
            "aviso-impreciso",
            &[
                ("saidas", &media(&s, false)),
                ("pct", &numero(100.0 * s.half_width / s.mean)),
            ],
        ));
    }
    for o in stats {
        if let Some(u) = o.utilization.filter(|u| u.mean >= NO_LIMITE) {
            v.push(fx(
                "aviso-no_limite",
                &[("objeto", &o.name), ("ocupacao", &media(&u, true))],
            ));
        }
    }
    // A queue that ends every replication well above its own mean is still growing.
    for o in stats.iter().filter(|o| o.kind == "queue") {
        let fim: f64 = d
            .reports
            .iter()
            .filter_map(|r| r.blocks.iter().find(|b| b.name == o.name))
            .map(|b| b.content_now as f64)
            .sum::<f64>()
            / n as f64;
        if fim >= 5.0 && fim > 1.5 * o.content.mean {
            v.push(fx(
                "aviso-crescendo",
                &[
                    ("fila", &o.name),
                    ("fim", &numero(fim)),
                    ("media", &numero(o.content.mean)),
                ],
            ));
        }
    }
    if d.model.run.warmup <= 0.0 {
        v.push(tx("aviso-sem_aquecimento").into());
    }
    let e = entradas(d.model);
    if !e.is_empty() && e.iter().all(|x| x.constante) {
        v.push(tx("aviso-sem_variacao").into());
    }
    v
}

fn resumo(doc: &mut Document, d: &Dados, stats: &[ObjectStats]) {
    let run = &d.model.run;
    let n = d.reports.len();
    let s = saidas(d.reports);
    let mut cards = vec![Kpi {
        label: tx("cartao-saidas").into(),
        value: media(&s, false),
        note: tx("cartao-saidas_nota").into(),
    }];
    let gargalo = analysis::bottleneck(stats).map(|i| &stats[i]);
    if let Some(g) = gargalo {
        cards.push(Kpi {
            label: tx("cartao-gargalo").into(),
            value: g.name.clone(),
            note: g.utilization.map_or(String::new(), |u| {
                fx("cartao-ocupacao", &[("valor", &media(&u, true))])
            }),
        });
    }
    let fila = stats
        .iter()
        .filter(|o| o.kind == "queue" && o.content.mean > 0.0)
        .max_by(|a, b| a.content.mean.total_cmp(&b.content.mean));
    if let Some(f) = fila {
        cards.push(Kpi {
            label: tx("cartao-fila").into(),
            value: f.name.clone(),
            note: fx("cartao-fila_nota", &[("valor", &media(&f.content, false))]),
        });
    }
    if !d.model.description.trim().is_empty() {
        doc.para(d.model.description.trim());
    }
    doc.para(&fx(
        "resumo-simulado",
        &[
            ("modelo", &d.model.name),
            ("objetos", &d.model.objects.len().to_string()),
            ("n", &n.to_string()),
            ("tempo", &numero(run.stop_time)),
        ],
    ));
    doc.kpis(cards);
    doc.para(&if s.half_width.is_finite() {
        fx(
            "resumo-saidas_ic",
            &[
                ("media", &numero(s.mean)),
                ("de", &numero((s.mean - s.half_width).max(0.0))),
                ("ate", &numero(s.mean + s.half_width)),
            ],
        )
    } else {
        fx("resumo-saidas", &[("media", &numero(s.mean))])
    });
    match gargalo.and_then(|g| Some((g, g.utilization?))) {
        Some((g, u)) => {
            let pct = numero(u.mean * 100.0);
            let args: &[(&str, &str)] = &[("objeto", &g.name), ("pct", &pct)];
            doc.para(&fx("resumo-gargalo", args));
            if u.mean >= NO_LIMITE {
                doc.para(&fx("resumo-gargalo_cheio", args));
            } else if u.mean < 0.7 {
                doc.para(&fx("resumo-gargalo_folga", args));
            }
        }
        None => {
            doc.para(tx("resumo-sem_gargalo"));
        }
    }
    if let Some(f) = fila {
        doc.para(&fx(
            "resumo-fila",
            &[("fila", &f.name), ("media", &numero(f.content.mean))],
        ));
    }
    let k = avisos(d, stats).len();
    if k > 0 {
        doc.callout(
            Tone::Warn,
            tx("secao-avisos"),
            &fx("resumo-avisos", &[("n", &k.to_string())]),
        );
    }
}

fn objetos(doc: &mut Document, d: &Dados) {
    doc.para(tx("objetos-intro"));
    let rows = d
        .model
        .objects
        .iter()
        .map(|o| {
            let p: Vec<String> = parametros(o)
                .into_iter()
                .filter(|c| !c.distribuicao)
                .map(|c| format!("{}: {}", c.nome, c.valor))
                .collect();
            vec![
                o.name.clone(),
                tipo(&o.kind).into(),
                if p.is_empty() {
                    "-".into()
                } else {
                    p.join("; ")
                },
            ]
        })
        .collect();
    doc.table(
        tx("secao-objetos"),
        &[
            TELAS.t("godot-ui-results-objeto"),
            TELAS.t("godot-ui-results-tipo"),
            tx("coluna-parametros"),
        ],
        rows,
        &[1.3, 1.1, 3.6],
    );
}

fn secao_entradas(doc: &mut Document, d: &Dados) {
    doc.para(tx("entradas-intro"));
    let rows = entradas(d.model)
        .into_iter()
        .map(|e| {
            vec![
                e.objeto,
                e.campo,
                e.distribuicao,
                numero(e.media),
                e.origem.unwrap_or_else(|| tx("entradas-digitada").into()),
            ]
        })
        .collect();
    doc.table(
        tx("secao-entradas"),
        &[
            TELAS.t("godot-ui-results-objeto"),
            tx("coluna-campo"),
            tx("coluna-distribuicao"),
            tx("coluna-media"),
            tx("coluna-origem"),
        ],
        rows,
        &[1.2, 1.5, 2.3, 0.8, 1.4],
    );
}

fn rodada(doc: &mut Document, d: &Dados) {
    let run = &d.model.run;
    let mut kv = vec![
        (tx("rodada-replicacoes"), d.reports.len().to_string()),
        (tx("rodada-tempo"), numero(run.stop_time)),
        (tx("rodada-aquecimento"), numero(run.warmup)),
        (tx("rodada-semente"), run.seed.to_string()),
        (
            tx("rodada-confianca"),
            format!("{}%", numero(100.0 * utsim_stats::DEFAULT_LEVEL)),
        ),
    ];
    if !d.arquivo.is_empty() {
        kv.push((tx("rodada-arquivo"), d.arquivo.into()));
    }
    doc.kv(kv.into_iter().map(|(k, v)| (k.to_string(), v)).collect());
    doc.para(tx("rodada-explica"));
}

/// As linhas da tabela por objeto, na ordem e no formato da janela Resultados.
pub fn linhas_resultados(stats: &[ObjectStats]) -> Vec<Vec<String>> {
    stats
        .iter()
        .map(|s| {
            vec![
                s.name.clone(),
                tipo_resultado(&s.kind),
                media(&s.input, false),
                media(&s.output, false),
                media(&s.content, false),
                media(&s.staytime, false),
                s.utilization.map_or("-".into(), |u| media(&u, true)),
            ]
        })
        .collect()
}

fn resultados(doc: &mut Document, stats: &[ObjectStats]) {
    doc.para(tx("resultados-intro"));
    doc.table(
        tx("secao-resultados"),
        &[
            TELAS.t("godot-ui-results-objeto"),
            TELAS.t("godot-ui-results-tipo"),
            TELAS.t("godot-ui-results-entradas"),
            TELAS.t("godot-ui-results-saidas"),
            TELAS.t("godot-ui-results-conteudo_medio"),
            TELAS.t("godot-ui-results-permanencia"),
            TELAS.t("godot-ui-results-ocupacao"),
        ],
        linhas_resultados(stats),
        &[1.5, 1.2, 1.1, 1.1, 1.1, 1.2, 1.2],
    );
}

fn barras(doc: &mut Document, titulo: &str, mut v: Vec<(&str, f64)>) {
    v.retain(|(_, x)| x.is_finite());
    v.sort_by(|a, b| b.1.total_cmp(&a.1));
    v.truncate(BARRAS);
    if v.is_empty() {
        return;
    }
    doc.chart(Chart {
        title: titulo.into(),
        bars: true,
        kind: ChartKind::Bars,
        labels: v.iter().map(|(n, _)| (*n).to_string()).collect(),
        series: vec![(String::new(), v.iter().map(|(_, x)| *x).collect())],
        ..Chart::default()
    });
}

fn ocupacao(doc: &mut Document, stats: &[ObjectStats]) {
    match analysis::bottleneck(stats).and_then(|i| Some((&stats[i], stats[i].utilization?))) {
        Some((g, u)) => {
            doc.callout(
                Tone::Info,
                &fx("ocupacao-gargalo", &[("objeto", &g.name)]),
                &fx("ocupacao-explica", &[("ocupacao", &media(&u, true))]),
            );
        }
        None => {
            doc.para(tx("resumo-sem_gargalo"));
        }
    }
    if let Some(t) = analysis::bottleneck_in_shift(stats)
        .filter(|t| Some(*t) != analysis::bottleneck(stats))
        .map(|t| &stats[t])
    {
        doc.para(&fx("ocupacao-turno", &[("objeto", &t.name)]));
    }
    barras(
        doc,
        tx("grafico-ocupacao"),
        stats
            .iter()
            .filter_map(|s| Some((s.name.as_str(), 100.0 * s.utilization?.mean)))
            .collect(),
    );
    barras(
        doc,
        tx("grafico-filas"),
        stats
            .iter()
            .filter(|s| s.kind == "queue")
            .map(|s| (s.name.as_str(), s.content.mean))
            .collect(),
    );
    let rows: Vec<Vec<String>> = stats
        .iter()
        .filter(|s| s.is_resource() && !s.states.is_empty())
        .map(|s| {
            let total: f64 = s.states.iter().map(|(_, v)| v.mean).sum();
            let mut v: Vec<(String, f64)> = s
                .states
                .iter()
                .filter(|(_, v)| total > 0.0 && v.mean / total >= 0.0005)
                .map(|(e, v)| (estado(e), 100.0 * v.mean / total))
                .collect();
            v.sort_by(|a, b| b.1.total_cmp(&a.1));
            vec![
                s.name.clone(),
                v.iter()
                    .map(|(e, p)| format!("{e} {}%", numero(*p)))
                    .collect::<Vec<_>>()
                    .join("; "),
            ]
        })
        .collect();
    if !rows.is_empty() {
        doc.para(tx("ocupacao-estados"));
        doc.table(
            tx("ocupacao-estados"),
            &[
                TELAS.t("godot-ui-results-objeto"),
                tx("coluna-tempo_em_cada_estado"),
            ],
            rows,
            &[1.0, 3.6],
        );
    }
}

fn estado(nome: &str) -> String {
    // The names of the states are those of the screens (`utsim_edit::texto`).
    serde_json::from_value::<utsim_core::State>(serde_json::Value::String(nome.into())).map_or_else(
        |_| nome.to_string(),
        |s| utsim_edit::texto::estado(Some(s)).to_string(),
    )
}

fn cenarios(doc: &mut Document, r: &ExperimentResult) {
    doc.para(&fx(
        "cenarios-intro",
        &[("base", r.scenarios.first().map_or("", |s| s.name.as_str()))],
    ));
    let mut header = vec![TELAS.t("godot-ui-results-medida")];
    header.extend(r.scenarios.iter().map(|s| s.name.as_str()));
    let mut widths = vec![1.8];
    widths.extend(r.scenarios.iter().map(|_| 1.4));
    let rows = r
        .metric_names()
        .iter()
        .map(|m| {
            let mut row = vec![m.clone()];
            for (i, s) in r.scenarios.iter().enumerate() {
                let mut c = s
                    .summary
                    .get(m)
                    .map_or("-".to_string(), |v| media(v, false));
                if let Some(d) = r.difference_to_first(i, m) {
                    let chave = if analysis::is_significant(&d) {
                        "cenarios-diferente"
                    } else {
                        "cenarios-igual"
                    };
                    c = format!("{c} ({})", fx(chave, &[("d", &media(&d, false))]));
                }
                row.push(c);
            }
            row
        })
        .collect();
    doc.table(tx("secao-cenarios"), &header, rows, &widths);
}

/// O documento com as seções escolhidas. A que não tem dados fica de fora, e a lista do fim
/// diz qual e por quê.
pub fn documento(d: &Dados, escolhidas: &[Secao]) -> Document {
    let stats = analysis::object_stats_at(d.model, d.reports, utsim_stats::DEFAULT_LEVEL);
    let titulo = if d.model.name.trim().is_empty() {
        tx("titulo")
    } else {
        d.model.name.trim()
    };
    let mut doc = Document::new(titulo, tx("titulo"));
    doc.app = "UTSim".into();
    doc.toc = true;
    doc.cover = Some(Cover {
        app: "UTSim".into(),
        title: titulo.into(),
        subtitle: tx("titulo").into(),
        author: d.autor.trim().into(),
        date: d.data.into(),
        source: fx(
            "origem",
            &[
                ("n", &d.reports.len().to_string()),
                ("tempo", &numero(d.model.run.stop_time)),
            ],
        ),
        ..Cover::default()
    });
    let mut fora = Vec::new();
    for s in Secao::TODAS {
        if !escolhidas.contains(&s) {
            fora.push(format!("{}: {}", s.titulo(), tx("fora-escolha")));
            continue;
        }
        if let Some(motivo) = falta(d, s) {
            fora.push(format!("{}: {motivo}", s.titulo()));
            continue;
        }
        doc.heading(s.titulo());
        match s {
            Secao::Resumo => resumo(&mut doc, d, &stats),
            Secao::Imagem => {
                if let Some(p) = d.imagem {
                    doc.image(p.to_vec(), &fx("imagem-legenda", &[("modelo", titulo)]));
                }
            }
            Secao::Objetos => objetos(&mut doc, d),
            Secao::Entradas => secao_entradas(&mut doc, d),
            Secao::Rodada => rodada(&mut doc, d),
            Secao::Resultados => resultados(&mut doc, &stats),
            Secao::Ocupacao => ocupacao(&mut doc, &stats),
            Secao::Cenarios => {
                if let Some(r) = d.cenarios {
                    cenarios(&mut doc, r);
                }
            }
            Secao::Avisos => {
                let v = avisos(d, &stats);
                if v.is_empty() {
                    doc.para(tx("avisos-nenhum"));
                } else {
                    doc.bullets(v);
                }
                doc.callout(Tone::Info, tx("limites-titulo"), tx("limites"));
            }
        }
        // The summary stands alone on its page: what a manager reads.
        if s == Secao::Resumo {
            doc.blocks.push(Block::PageBreak);
        }
    }
    if !fora.is_empty() {
        doc.heading(tx("fora-titulo"));
        doc.bullets(fora);
    }
    doc
}

/// Uma comparação de cenários a partir dos valores por replicação de cada um: os resumos e
/// as diferenças saem das mesmas contas de `utsim_model::experiment`.
pub fn comparacao(
    nome: &str,
    medidas: Vec<String>,
    cenarios: Vec<(String, BTreeMap<String, Vec<f64>>)>,
) -> ExperimentResult {
    ExperimentResult {
        name: nome.into(),
        measures: medidas,
        scenarios: cenarios
            .into_iter()
            .map(|(name, per_replication)| ScenarioResult {
                name,
                summary: per_replication
                    .iter()
                    .map(|(m, v)| (m.clone(), Summary::from_samples(v)))
                    .collect(),
                per_replication,
            })
            .collect(),
    }
}

/// O rodapé de cada página.
fn emitido(d: &Dados) -> String {
    fx("rodape", &[("data", d.data)])
}

pub fn em_html(doc: &Document, d: &Dados) -> String {
    html::render(doc, &Template::default(), &emitido(d))
}

pub fn em_pdf(doc: &Document, d: &Dados) -> Vec<u8> {
    pdf::render(doc, &Template::default(), &emitido(d))
}

#[cfg(test)]
mod tests;
