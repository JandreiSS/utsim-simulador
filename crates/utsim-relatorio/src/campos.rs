//! Os parâmetros e as distribuições de cada objeto, lidos do modelo como ele é gravado e
//! com os nomes do painel de propriedades ([`crate::rotulos`]).

use serde_json::Value;
use utsim_core::Dist;
use utsim_model::{Model, ObjectDef};

use crate::rotulos::{CAMPOS, OPCOES};
use crate::{TELAS, fx, numero, tx};

/// Um parâmetro de um objeto.
#[derive(Clone, Debug, PartialEq)]
pub struct Campo {
    /// O caminho no arquivo do modelo (`process`, `batch.size`).
    pub caminho: String,
    pub nome: String,
    pub valor: String,
    /// É uma distribuição: sai na seção dos dados de entrada.
    pub distribuicao: bool,
}

/// Uma distribuição que o modelo sorteia.
#[derive(Clone, Debug, PartialEq)]
pub struct Entrada {
    pub objeto: String,
    pub campo: String,
    pub distribuicao: String,
    pub media: f64,
    pub constante: bool,
    /// Os dados de onde veio, quando foi ajustada a valores observados.
    pub origem: Option<String>,
}

fn nome(chave: &str) -> String {
    TELAS.f(chave, &[])
}

/// Uma distribuição por extenso, com os nomes das telas: `Exponencial (média 5)`.
pub fn distribuicao(d: &Dist) -> String {
    let com = |familia: &str, p: &[(&str, f64)]| {
        let p: Vec<String> = p
            .iter()
            .map(|(k, v)| format!("{} {}", nome(&format!("godot-param-{k}")), numero(*v)))
            .collect();
        format!(
            "{} ({})",
            nome(&format!("godot-dist-{familia}")),
            p.join(", ")
        )
    };
    let pontos = |familia: &str, n: usize| {
        format!(
            "{} ({})",
            nome(&format!("godot-dist-{familia}")),
            fx("entradas-valores", &[("n", &n.to_string())])
        )
    };
    match d {
        Dist::Const(v) => com("constante", &[("valor", *v)]),
        Dist::Uniform { min, max } => com("uniforme", &[("minimo", *min), ("maximo", *max)]),
        Dist::Exp { mean } => com("exponencial", &[("media", *mean)]),
        Dist::Triangular { min, mode, max } => com(
            "triangular",
            &[("minimo", *min), ("moda", *mode), ("maximo", *max)],
        ),
        Dist::Normal { mean, sd } => com("normal", &[("media", *mean), ("desvio-padrao", *sd)]),
        Dist::LogNormal { mean, sd } => {
            com("lognormal", &[("media", *mean), ("desvio-padrao", *sd)])
        }
        Dist::Gamma { shape, scale } => com("gama", &[("forma", *shape), ("escala", *scale)]),
        Dist::Erlang { k, mean } => com("erlang", &[("fases", f64::from(*k)), ("media", *mean)]),
        Dist::Weibull { shape, scale } => com("weibull", &[("forma", *shape), ("escala", *scale)]),
        Dist::Beta {
            alpha,
            beta,
            min,
            max,
        } => com(
            "beta",
            &[
                ("alfa", *alpha),
                ("beta", *beta),
                ("minimo", *min),
                ("maximo", *max),
            ],
        ),
        Dist::LogLogistic { shape, scale } => {
            com("log-logistica", &[("forma", *shape), ("escala", *scale)])
        }
        Dist::PearsonV { shape, scale } => {
            com("pearson-v", &[("forma", *shape), ("escala", *scale)])
        }
        Dist::PearsonVI {
            shape1,
            shape2,
            scale,
        } => com(
            "pearson-vi",
            &[
                ("forma-1", *shape1),
                ("forma-2", *shape2),
                ("escala", *scale),
            ],
        ),
        Dist::Poisson { mean } => com("poisson", &[("media", *mean)]),
        Dist::Geometric { p } => com("geometrica", &[("probabilidade", *p)]),
        Dist::Binomial { n, p } => com(
            "binomial",
            &[("tentativas", f64::from(*n)), ("probabilidade", *p)],
        ),
        Dist::NegBinomial { r, p } => com(
            "binomial-negativa",
            &[("sucessos", *r), ("probabilidade", *p)],
        ),
        Dist::Shifted { offset, dist } => format!(
            "{} + {}",
            com("deslocada", &[("deslocamento", *offset)]),
            distribuicao(dist)
        ),
        Dist::Discrete(v) => pontos("discreta", v.len()),
        Dist::Empirical(v) => pontos("empirica", v.len()),
    }
}

/// O nome da variante de um enum gravado e o que ela carrega: `"Fifo"`, `{"Split": {..}}`.
fn variante(v: &Value) -> Option<(&str, &Value)> {
    match v {
        Value::String(s) => Some((s, &Value::Null)),
        Value::Object(o) if o.len() == 1 => o.iter().next().map(|(k, v)| (k.as_str(), v)),
        _ => None,
    }
}

/// O valor em `caminho`, entrando também na variante de um enum (`mode.copies`).
fn em<'a>(raiz: &'a Value, caminho: &str) -> Option<&'a Value> {
    let mut v = raiz;
    for parte in caminho.split('.') {
        v = v
            .get(parte)
            .or_else(|| variante(v).and_then(|(_, dentro)| dentro.get(parte)))?;
    }
    (!v.is_null()).then_some(v)
}

/// A distribuição gravada em `v`, se for uma.
fn dist(v: &Value) -> Option<Dist> {
    v.is_object()
        .then(|| serde_json::from_value(v.clone()).ok())
        .flatten()
}

fn escrito(tipo: &str, caminho: &str, v: &Value) -> Option<String> {
    let opcao = |id: &str| {
        OPCOES
            .iter()
            .find(|(t, c, o, _)| *t == tipo && *c == caminho && *o == id)
            .map(|(_, _, _, chave)| nome(chave))
    };
    match v {
        Value::Bool(b) => Some(tx(if *b { "sim" } else { "nao" }).into()),
        Value::Number(n) => n.as_f64().map(numero),
        Value::String(s) => Some(opcao(s).unwrap_or_else(|| s.clone())),
        Value::Array(a) if a.is_empty() => None,
        Value::Array(a) if a.iter().all(|x| x.is_string() || x.is_number()) => Some(
            a.iter()
                .map(|x| {
                    x.as_str()
                        .map_or_else(|| numero(x.as_f64().unwrap_or(f64::NAN)), str::to_owned)
                })
                .collect::<Vec<_>>()
                .join(", "),
        ),
        Value::Array(a) => Some(fx("campo-itens", &[("n", &a.len().to_string())])),
        Value::Object(o) if o.is_empty() => None,
        // A choice with contents; a group whose parts come next says nothing by itself.
        Value::Object(_) => match variante(v).and_then(|(id, _)| opcao(id)) {
            Some(t) => Some(t),
            None => {
                let prefixo = format!("{caminho}.");
                let partes = CAMPOS
                    .iter()
                    .any(|(t, c, _, _)| *t == tipo && c.starts_with(&prefixo));
                (!partes).then(|| tx("campo-definido").to_string())
            }
        },
        Value::Null => None,
    }
}

fn do_tipo(raiz: &Value, tipo: &str, out: &mut Vec<Campo>) {
    for (_, caminho, chave, unidade) in CAMPOS.iter().filter(|(t, ..)| *t == tipo) {
        let Some(v) = em(raiz, caminho) else { continue };
        // The labels drawn for each item: one distribution per label.
        if *caminho == "labels" {
            for (rotulo, d) in v.as_object().into_iter().flatten() {
                if let Some(d) = dist(d) {
                    out.push(Campo {
                        caminho: format!("labels.{rotulo}"),
                        nome: format!("{} {rotulo}", nome(chave)),
                        valor: distribuicao(&d),
                        distribuicao: true,
                    });
                }
            }
            continue;
        }
        let d = dist(v);
        let valor = match &d {
            Some(d) => Some(distribuicao(d)),
            None => escrito(tipo, caminho, v),
        };
        let Some(valor) = valor else { continue };
        out.push(Campo {
            caminho: (*caminho).into(),
            nome: nome(chave),
            valor: if unidade.is_empty() || d.is_some() {
                valor
            } else {
                format!("{valor} {}", unidade.replace("u.t.", tx("unidade-tempo")))
            },
            distribuicao: d.is_some(),
        });
    }
}

/// O tipo do objeto como o arquivo o grava, e a parte gravada desse tipo.
fn gravado(o: &ObjectDef) -> (Value, String, Value) {
    let raiz = serde_json::to_value(o).unwrap_or_default();
    let (tipo, dentro) = raiz
        .get("kind")
        .and_then(variante)
        .map_or((String::new(), Value::Null), |(t, v)| (t.into(), v.clone()));
    (raiz, tipo, dentro)
}

/// Os parâmetros de um objeto que o modelo define, na ordem do painel.
pub fn parametros(o: &ObjectDef) -> Vec<Campo> {
    let (raiz, tipo, dentro) = gravado(o);
    let mut out = Vec::new();
    do_tipo(&dentro, &tipo, &mut out);
    do_tipo(&raiz, "*", &mut out);
    out
}

/// As distribuições do modelo inteiro, com a origem de cada uma.
pub fn entradas(model: &Model) -> Vec<Entrada> {
    let mut out = Vec::new();
    for o in &model.objects {
        let (raiz, _, dentro) = gravado(o);
        for c in parametros(o).into_iter().filter(|c| c.distribuicao) {
            let Some(d) = em(&dentro, &c.caminho)
                .or_else(|| em(&raiz, &c.caminho))
                .and_then(dist)
            else {
                continue;
            };
            let campo = format!("{}.{}", o.name, c.caminho);
            let origem = model.data.iter().find(|x| x.field == campo).map(|x| {
                let n = x.fitted.as_ref().map_or(x.values.len(), |f| f.n);
                let n = n.to_string();
                match &x.source {
                    Some(arquivo) => fx("entradas-arquivo", &[("arquivo", arquivo), ("n", &n)]),
                    None => fx("entradas-observados", &[("n", &n)]),
                }
            });
            out.push(Entrada {
                objeto: o.name.clone(),
                campo: c.nome,
                distribuicao: c.valor,
                media: d.mean(),
                constante: matches!(d, Dist::Const(_)),
                origem,
            });
        }
    }
    out
}
