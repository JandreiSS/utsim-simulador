//! The Qualidade, Segurança and Manutenção tabs of a node in the properties panel (owner's
//! direction of 2026-11-08, `docs/plano_integracao_familia.md`, section 3): the fields of
//! `utsim_edit::abas`, the same UTSim Qualidade and Segurança edit, drawn in the panel's
//! two columns. It changes nothing itself: an edit comes out as [`AbaAcao`], which the
//! bridge turns into the `Set*` command of `abas::editar` / `adicionar` / `remover` (one
//! undo step). Read only while another app or person holds the model's lock.
//!
//! Widget names for the scripted runs: `Aba_Qualidade`, `Aba_Seguranca`, `Aba_Manutencao`, `Aba_Ambiental`
//! (the tabs), `AbaCampo_<path>` (a field: dots and brackets as underscores, so
//! `safety.hazards[0].severity` is `AbaCampo_safety_hazards_0_severity`),
//! `AbaAdicionar_<list>`, `AbaRemover_<item>`, `AbaItem_<item>` (opens and closes an item),
//! `AbaTrava` (who edits), `AbaErro` (the last refusal) and `AbaSim_<k>` (line `k` of what
//! the last run says, `indicadores.rs`; `AbaSimNota` above them).

use crate::texto::{fx, sx, tx, vx};
use std::collections::HashSet;

use egui::{Button, Label, RichText, Sense, Ui, Vec2};
use utsim_edit::abas::{Aba, Campo, Tipo};
use utsim_ui_tema::{colors, widgets};

use crate::egui_widgets::Registry;
use crate::ui_props::{
    PropAction, PropsState, PropsView, combo, line_edit, named, named_toggle, row_label,
};

/// What the last run says about the object: the lines of each tab (in the order of
/// `PropsView::abas`) and the note above them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Simulado {
    pub nota: String,
    pub linhas: Vec<Vec<crate::indicadores::Linha>>,
    /// The quality and safety numbers are still being computed.
    pub calculando: bool,
}

/// What the user did in a tab.
#[derive(Clone, Debug, PartialEq)]
pub enum AbaAcao {
    /// Set field `caminho` to `valor` (as typed).
    Editar { caminho: String, valor: String },
    /// Add an item to list `lista` (`safety.hazards`...).
    Adicionar(String),
    /// Remove item `indice` of list `lista`.
    Remover(String, usize),
    /// "Abrir no UTSim Qualidade / Segurança": the app (`qualidade`, `seguranca`).
    AbrirApp(String),
}

/// What the tabs keep between frames.
#[derive(Debug, Default)]
pub struct AbasState {
    /// The tab shown (index in `Aba::TODAS`); kept from one object to the next.
    pub aba: usize,
    /// List items closed by the user (by path).
    fechados: HashSet<String>,
    /// The last refusal: the path and why.
    pub erro: Option<(String, String)>,
}

impl AbasState {
    /// A new object: its items open and no error.
    pub fn outro_objeto(&mut self) {
        self.fechados.clear();
        self.erro = None;
    }
}

/// The widget name of field `caminho`.
pub fn nome_campo(prefixo: &str, caminho: &str) -> String {
    let mut s = String::with_capacity(caminho.len());
    for ch in caminho.chars() {
        match ch {
            '.' | '[' => s.push('_'),
            ']' => {}
            c => s.push(c),
        }
    }
    format!("{prefixo}_{s}")
}

fn nome_aba(a: Aba) -> &'static str {
    match a {
        Aba::Qualidade => "Aba_Qualidade",
        Aba::Seguranca => "Aba_Seguranca",
        Aba::Manutencao => "Aba_Manutencao",
        Aba::Ambiental => "Aba_Ambiental",
    }
}

/// `safety.hazards[2]` is (`safety.hazards`, 2).
pub fn separar_item(caminho: &str) -> Option<(String, usize)> {
    let i = caminho.rfind('[')?;
    let n = caminho[i + 1..].strip_suffix(']')?.parse().ok()?;
    Some((caminho[..i].to_string(), n))
}

/// Draws the tab strip and the fields of the tab shown.
pub fn show(
    ui: &mut Ui,
    v: &PropsView,
    st: &mut PropsState,
    reg: &mut Registry,
    out: &mut Vec<PropAction>,
) {
    if v.abas.is_empty() {
        return;
    }
    let n = v.abas.len();
    if st.abas.aba >= n {
        st.abas.aba = 0;
    }
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let w = ((ui.available_width() - 4.0 * (n as f32 - 1.0)) / n as f32).max(60.0);
        for (k, (aba, _)) in v.abas.iter().enumerate() {
            let on = st.abas.aba == k;
            let r = ui.add_sized(
                [w, 28.0],
                Button::selectable(on, RichText::new(aba.nome()).strong()),
            );
            named_toggle(ui, reg, nome_aba(*aba), &r, aba.nome(), on);
            if r.clicked() && !on {
                st.abas.aba = k;
                st.abas.erro = None;
            }
        }
    });
    if let Some(quem) = &v.somente_leitura {
        let r = ui.add(
            Label::new(
                RichText::new(fx("aba-so-leitura", &[("quem", quem.clone().into())]))
                    .color(colors::WARNING),
            )
            .wrap(),
        );
        named(ui, reg, "AbaTrava", &r, quem);
    }
    if let Some((_, e)) = &st.abas.erro {
        let r = ui.add(Label::new(RichText::new(e).color(colors::ERROR)).wrap());
        named(ui, reg, "AbaErro", &r, e);
    }
    abrir_app(ui, reg, out, v.abas[st.abas.aba].0);
    if v.abas[st.abas.aba].0 == Aba::Qualidade
        && let Some(q) = &v.qualidade
    {
        resumo_qualidade(ui, reg, q);
    }
    if let Some(s) = &v.simulado {
        simulado(ui, reg, s, st.abas.aba);
    }
    let editavel = v.somente_leitura.is_none();
    let campos = &v.abas[st.abas.aba].1;
    let mut esconder: Option<u8> = None;
    ui.add_enabled_ui(editavel, |ui| {
        for c in campos {
            if let Some(p) = esconder {
                if c.profundidade > p {
                    continue;
                }
                esconder = None;
            }
            if c.tipo == Tipo::Item && st.abas.fechados.contains(&c.caminho) {
                esconder = Some(c.profundidade);
            }
            campo(ui, st, reg, out, c);
        }
    });
}

/// "Abrir no UTSim Qualidade" on the Qualidade tab, "Abrir no UTSim Segurança" on the
/// Segurança tab (`outro_app.rs`): the app opens on this node of the saved model.
fn abrir_app(ui: &mut Ui, reg: &mut Registry, out: &mut Vec<PropAction>, aba: Aba) {
    let (app, texto, ajuda) = match aba {
        Aba::Qualidade => (
            "qualidade",
            tx("aba-abrir-qualidade"),
            tx("aba-abrir-qualidade-dica"),
        ),
        Aba::Seguranca => (
            "seguranca",
            tx("aba-abrir-seguranca"),
            tx("aba-abrir-seguranca-dica"),
        ),
        Aba::Ambiental => (
            "ambiental",
            tx("aba-abrir-ambiental"),
            tx("aba-abrir-ambiental-dica"),
        ),
        Aba::Manutencao => return,
    };
    let r = ui
        .add_sized([ui.available_width(), 26.0], Button::new(texto))
        .on_hover_text(ajuda);
    named(ui, reg, &format!("AbaAbrir_{app}"), &r, texto);
    if r.clicked() {
        out.push(PropAction::Aba(AbaAcao::AbrirApp(app.into())));
    }
}

/// What UTSim Qualidade recorded for the node (`qualidade_no.rs`), read only, at the top of
/// the Qualidade tab: the unit and the node's stations, the open NCs and the open actions.
fn resumo_qualidade(ui: &mut Ui, reg: &mut Registry, q: &crate::qualidade_no::ResumoQualidade) {
    use crate::qualidade_no::MAX_LINHAS;
    let nota = |ui: &mut Ui, reg: &mut Registry, nome: &str, t: &str, cor| {
        let r = ui.add(Label::new(RichText::new(t).color(cor)).wrap());
        named(ui, reg, nome, &r, t);
    };
    if q.sem_unidade {
        nota(
            ui,
            reg,
            "AbaQual_Unidade",
            tx("aba-qual-sem-unidade"),
            colors::TEXT_WEAK,
        );
        ui.separator();
        return;
    }
    if let Some(e) = &q.erro {
        let t = fx("aba-qual-erro", &[("erro", sx(e.clone()))]);
        nota(ui, reg, "AbaQual_Unidade", &t, colors::ERROR);
        ui.separator();
        return;
    }
    let cab = if q.postos.is_empty() {
        fx(
            "aba-qual-unidade-sem-posto",
            &[("unidade", sx(q.unidade.clone()))],
        )
    } else {
        fx(
            "aba-qual-unidade",
            &[
                ("unidade", sx(q.unidade.clone())),
                ("postos", sx(q.postos.join(", "))),
            ],
        )
    };
    let r = ui.add(Label::new(RichText::new(&cab).strong().color(colors::HEADING)).wrap());
    named(ui, reg, "AbaQual_Unidade", &r, &cab);
    if !q.ilegiveis.is_empty() {
        let t = fx(
            "aba-qual-ilegiveis",
            &[
                ("n", vx(&q.ilegiveis.len())),
                ("arquivos", sx(q.ilegiveis.join(", "))),
            ],
        );
        nota(ui, reg, "AbaQual_Ilegiveis", &t, colors::WARNING);
    }
    let cor = |atrasada: bool| {
        if atrasada {
            colors::ERROR
        } else {
            colors::TEXT
        }
    };
    // Open NCs.
    let t = fx(
        "aba-qual-ncs",
        &[
            ("n", vx(&q.ncs.len())),
            ("atrasadas", vx(&q.ncs_atrasadas())),
        ],
    );
    nota(ui, reg, "AbaQual_Ncs", &t, colors::TEXT_STRONG);
    for (k, n) in q.ncs.iter().take(MAX_LINHAS).enumerate() {
        let mut t = fx(
            "aba-qual-nc",
            &[
                ("data", sx(n.data.clone())),
                ("defeito", sx(n.defeito.clone())),
                ("n", vx(&n.quantidade)),
            ],
        );
        if !n.operador.is_empty() {
            t = format!(
                "{t} · {}",
                fx("aba-qual-operador", &[("nome", sx(n.operador.clone()))])
            );
        }
        if !n.prazo.is_empty() {
            t = format!(
                "{t} · {}",
                fx("aba-qual-prazo", &[("prazo", sx(n.prazo.clone()))])
            );
        }
        ui.horizontal_wrapped(|ui| {
            ui.add_space(14.0);
            nota(ui, reg, &format!("AbaQual_Nc_{k}"), &t, cor(n.atrasada));
        });
    }
    mais(ui, q.ncs.len());
    // Open actions.
    let t = fx(
        "aba-qual-acoes",
        &[
            ("n", vx(&q.acoes.len())),
            ("atrasadas", vx(&q.acoes_atrasadas())),
        ],
    );
    nota(ui, reg, "AbaQual_Acoes", &t, colors::TEXT_STRONG);
    for (k, a) in q.acoes.iter().take(MAX_LINHAS).enumerate() {
        let mut t = acao_texto(a);
        if !a.responsavel.is_empty() {
            t = format!("{t} · {}", a.responsavel);
        }
        t = format!(
            "{t} · {}",
            if a.prazo.is_empty() {
                tx("aba-qual-sem-prazo").to_owned()
            } else {
                fx("aba-qual-prazo", &[("prazo", sx(a.prazo.clone()))])
            }
        );
        ui.horizontal_wrapped(|ui| {
            ui.add_space(14.0);
            nota(ui, reg, &format!("AbaQual_Acao_{k}"), &t, cor(a.atrasada));
        });
    }
    mais(ui, q.acoes.len());
    // Control charts: the last signal of each characteristic of the node.
    let t = if q.cep.is_empty() {
        tx("aba-qual-cep-nenhuma").to_owned()
    } else {
        fx(
            "aba-qual-cep",
            &[(
                "n",
                vx(&q.cep.iter().filter(|c| c.ultimo.is_some()).count()),
            )],
        )
    };
    nota(ui, reg, "AbaQual_Cep", &t, colors::TEXT_STRONG);
    for (k, c) in q.cep.iter().enumerate() {
        let (t, cor) = cep_texto(c);
        ui.horizontal_wrapped(|ui| {
            ui.add_space(14.0);
            nota(ui, reg, &format!("AbaQual_Cep_{k}"), &t, cor);
        });
    }
    // The controls of the plan lines with an interval: the last launch and whether it is
    // late, as the app's Controles screen (most urgent first).
    if !q.controles.is_empty() {
        let (atrasados, nunca, _) = q.controles_contagem();
        let t = fx(
            "aba-qual-ctrl",
            &[
                ("n", vx(&q.controles.len())),
                ("atrasados", vx(&atrasados)),
                ("nunca", vx(&nunca)),
            ],
        );
        nota(ui, reg, "AbaQual_Ctrl", &t, colors::TEXT_STRONG);
        for (k, c) in q.controles.iter().take(MAX_LINHAS).enumerate() {
            let (t, cor) = controle_texto(c);
            ui.horizontal_wrapped(|ui| {
                ui.add_space(14.0);
                nota(ui, reg, &format!("AbaQual_Ctrl_{k}"), &t, cor);
            });
        }
        mais(ui, q.controles.len());
    }
    // Measuring instruments of the node's stations: calibration and MSA due dates, and the
    // verdict of the latest MSA.
    let t = if q.instrumentos.is_empty() {
        tx("aba-qual-inst-nenhum").to_owned()
    } else {
        fx(
            "aba-qual-inst",
            &[
                ("n", vx(&q.instrumentos.len())),
                ("vencidos", vx(&q.instrumentos_vencidos())),
                ("reprovados", vx(&q.instrumentos_reprovados())),
            ],
        )
    };
    nota(ui, reg, "AbaQual_Inst", &t, colors::TEXT_STRONG);
    for (k, i) in q.instrumentos.iter().enumerate() {
        let (t, cor) = instrumento_texto(i);
        ui.horizontal_wrapped(|ui| {
            ui.add_space(14.0);
            nota(ui, reg, &format!("AbaQual_Inst_{k}"), &t, cor);
        });
    }
    ui.separator();
}

/// An instrument's line: the next calibration, how long the MSA is valid and its verdict;
/// red when one is past due or the MSA failed, amber when one is due within 30 days or the
/// MSA is conditional.
fn instrumento_texto(i: &crate::qualidade_no::InstrumentoNo) -> (String, egui::Color32) {
    use crate::qualidade_no::{Prazo, Veredito};
    let data = |d: &str| [("data", sx(d.to_owned()))];
    let cal = match i.calibracao {
        Prazo::SemData => tx("aba-qual-cal-sem").to_owned(),
        Prazo::Vencido => fx("aba-qual-cal-vencida", &data(&i.calibrar_ate)),
        _ => fx("aba-qual-cal-ate", &data(&i.calibrar_ate)),
    };
    let msa = match i.msa {
        Prazo::SemData if i.msa_em.is_empty() => tx("aba-qual-msa-sem").to_owned(),
        Prazo::SemData => fx("aba-qual-msa-sem-data", &data(&i.msa_em)),
        Prazo::Vencido => fx("aba-qual-msa-vencido", &data(&i.msa_ate)),
        _ => fx("aba-qual-msa-ate", &data(&i.msa_ate)),
    };
    let msa = if i.msa_em.is_empty() {
        msa
    } else {
        let v = match i.veredito {
            Some(Veredito::Aprovado) => tx("aba-qual-ver-aprovado"),
            Some(Veredito::Condicional) => tx("aba-qual-ver-condicional"),
            Some(Veredito::Reprovado) => tx("aba-qual-ver-reprovado"),
            None => tx("aba-qual-ver-sem"),
        };
        format!("{msa}, {v}")
    };
    let cor = if i.calibracao == Prazo::Vencido
        || i.msa == Prazo::Vencido
        || i.veredito == Some(Veredito::Reprovado)
    {
        colors::ERROR
    } else if i.calibracao == Prazo::AVencer
        || i.msa == Prazo::AVencer
        || i.veredito == Some(Veredito::Condicional)
    {
        colors::WARNING
    } else {
        colors::TEXT
    };
    (format!("{}: {cal} · {msa}", i.codigo), cor)
}

/// A duration in minutes, to read: "45 min", "3 h 10 min", "2 d 4 h" (as the app).
fn duracao(min: i64) -> String {
    let m = min.max(0);
    if m < 60 {
        fx("aba-qual-ctrl-min", &[("m", vx(&m))])
    } else if m < 1440 {
        fx(
            "aba-qual-ctrl-h-min",
            &[("h", vx(&(m / 60))), ("m", vx(&(m % 60)))],
        )
    } else {
        fx(
            "aba-qual-ctrl-d-h",
            &[("d", vx(&(m / 1440))), ("h", vx(&(m % 1440 / 60)))],
        )
    }
}

/// One control: the characteristic, its interval, where it is and the last launch (UTC,
/// as recorded), red when someone has to measure and amber when it is due within the hour.
fn controle_texto(c: &crate::qualidade_no::ControleNo) -> (String, egui::Color32) {
    use crate::qualidade_no::SituacaoControle as S;
    let (situacao, cor) = match c.situacao {
        S::Atrasado(m) => (
            fx("aba-qual-ctrl-atrasado", &[("t", sx(duracao(m)))]),
            colors::ERROR,
        ),
        S::NuncaMedido => (tx("aba-qual-ctrl-nunca").to_owned(), colors::ERROR),
        S::VenceLogo(m) => (
            fx("aba-qual-ctrl-vence", &[("t", sx(duracao(m)))]),
            colors::WARNING,
        ),
        S::EmDia(m) => (
            fx("aba-qual-ctrl-em-dia", &[("t", sx(duracao(m)))]),
            colors::TEXT,
        ),
    };
    let mut t = fx(
        "aba-qual-ctrl-linha",
        &[
            ("c", sx(c.caracteristica.clone())),
            ("h", vx(&c.intervalo_horas)),
            ("situacao", sx(situacao)),
        ],
    );
    if let Some(u) = &c.ultimo {
        let quando: String = u.replace('T', " ").chars().take(16).collect();
        t = format!(
            "{t} · {}",
            fx("aba-qual-ctrl-ultimo", &[("quando", sx(quando))])
        );
    }
    (t, cor)
}

/// One characteristic's line: the last signal (subgroup, day, rule and panel), no signal in
/// so many subgroups, no measurements or no frozen limits.
fn cep_texto(c: &crate::qualidade_no::CepCaracteristica) -> (String, egui::Color32) {
    let nome = || sx(c.caracteristica.clone());
    if let Some(e) = &c.erro {
        return (format!("{}: {e}", c.caracteristica), colors::ERROR);
    }
    if c.sem_limites {
        let t = fx("aba-qual-cep-sem-limites", &[("c", nome())]);
        return (t, colors::TEXT_WEAK);
    }
    if c.atributos {
        let t = fx("aba-qual-cep-atributos", &[("c", nome())]);
        return (t, colors::TEXT_WEAK);
    }
    if c.subgrupos == 0 {
        let t = fx("aba-qual-cep-sem-medicoes", &[("c", nome())]);
        return (t, colors::TEXT_WEAK);
    }
    let Some(s) = &c.ultimo else {
        let t = fx(
            "aba-qual-cep-sem-sinal",
            &[("c", nome()), ("n", vx(&c.subgrupos))],
        );
        return (t, colors::SUCCESS);
    };
    let regra = match s.regra.as_str() {
        "N1" => tx("aba-qual-regra-n1"),
        "N5" => tx("aba-qual-regra-n5"),
        "N6" => tx("aba-qual-regra-n6"),
        "WE4" => tx("aba-qual-regra-we4"),
        _ => "",
    };
    let regra = if regra.is_empty() {
        s.regra.clone()
    } else {
        format!("{} ({regra})", s.regra)
    };
    let t = fx(
        "aba-qual-cep-sinal",
        &[
            ("c", nome()),
            ("s", vx(&s.subgrupo)),
            ("n", vx(&c.subgrupos)),
            ("data", sx(s.data.clone())),
            ("regra", sx(regra)),
            ("painel", sx(s.painel.clone())),
        ],
    );
    // A signal in the last subgroup is the one to react to now.
    let cor = if s.subgrupo == c.subgrupos {
        colors::ERROR
    } else {
        colors::WARNING
    };
    (t, cor)
}

/// "+ n more in UTSim Qualidade" under a list cut at [`crate::qualidade_no::MAX_LINHAS`].
fn mais(ui: &mut Ui, total: usize) {
    let resto = total.saturating_sub(crate::qualidade_no::MAX_LINHAS);
    if resto > 0 {
        ui.horizontal(|ui| {
            ui.add_space(14.0);
            ui.label(
                RichText::new(fx("aba-qual-mais", &[("n", vx(&resto))])).color(colors::TEXT_WEAK),
            );
        });
    }
}

/// "Contenção: Separar o lote (Rebarba no torno)", "NC: decidir o que fazer com 12 peças (rebarba)".
fn acao_texto(a: &crate::qualidade_no::AcaoAberta) -> String {
    use crate::qualidade_no::TipoAcao;
    let tipo = match a.tipo {
        TipoAcao::Contencao => tx("aba-qual-tipo-contencao"),
        TipoAcao::Corretiva => tx("aba-qual-tipo-corretiva"),
        TipoAcao::Preventiva => tx("aba-qual-tipo-preventiva"),
        TipoAcao::Disposicao => tx("aba-qual-tipo-nc"),
        TipoAcao::Resposta => tx("aba-qual-tipo-resposta"),
    };
    let o_que = match a.tipo {
        TipoAcao::Disposicao if a.pendente => fx(
            "aba-qual-decidir",
            &[("n", vx(&a.quantidade)), ("defeito", sx(a.acao.clone()))],
        ),
        TipoAcao::Disposicao => fx(
            "aba-qual-executar",
            &[
                ("disposicao", sx(disposicao(a.disposicao).to_owned())),
                ("n", vx(&a.quantidade)),
                ("defeito", sx(a.acao.clone())),
            ],
        ),
        _ if a.acao.is_empty() => format!("{} ({})", tx("aba-qual-sem-descricao"), a.origem),
        _ => format!("{} ({})", a.acao, a.origem),
    };
    format!("{tipo}: {o_que}")
}

/// The name of an NC disposition.
fn disposicao(d: utsim_qualidade_core::nc::Disposicao) -> &'static str {
    use utsim_qualidade_core::nc::Disposicao;
    match d {
        Disposicao::Refugo => tx("aba-qual-disp-refugo"),
        Disposicao::Retrabalho => tx("aba-qual-disp-retrabalho"),
        Disposicao::Concessao => tx("aba-qual-disp-concessao"),
        Disposicao::Devolucao => tx("aba-qual-disp-devolucao"),
        Disposicao::Pendente => tx("aba-qual-disp-outra"),
    }
}

/// The lines of the last run in the tab shown, above the fields.
fn simulado(ui: &mut Ui, reg: &mut Registry, s: &Simulado, aba: usize) {
    let linhas = s.linhas.get(aba).map_or(&[][..], |l| l.as_slice());
    if linhas.is_empty() && !s.calculando {
        return;
    }
    let nota = if linhas.is_empty() {
        tx("aba-calculando").to_owned()
    } else {
        s.nota.clone()
    };
    let r = ui.add(Label::new(RichText::new(&nota).strong().color(colors::HEADING)).wrap());
    named(ui, reg, "AbaSimNota", &r, &nota);
    for (k, l) in linhas.iter().enumerate() {
        row_label(ui, &l.rotulo, &l.ajuda, 0, |ui, _| {
            let r = ui.add(Label::new(RichText::new(&l.valor).monospace()).wrap());
            named(ui, reg, &format!("AbaSim_{k}"), &r, &l.valor);
        });
    }
    ui.separator();
}

fn editar(out: &mut Vec<PropAction>, caminho: &str, valor: String) {
    out.push(PropAction::Aba(AbaAcao::Editar {
        caminho: caminho.to_owned(),
        valor,
    }));
}

fn campo(
    ui: &mut Ui,
    st: &mut PropsState,
    reg: &mut Registry,
    out: &mut Vec<PropAction>,
    c: &Campo,
) {
    let name = nome_campo("AbaCampo", &c.caminho);
    let depth = c.profundidade;
    match c.tipo {
        // A note ("Este tipo de objeto não tem dados de qualidade.").
        Tipo::Info if c.caminho.is_empty() && c.valor.is_empty() && c.rotulo.ends_with('.') => {
            ui.add(Label::new(RichText::new(&c.rotulo).color(colors::TEXT_WEAK)).wrap());
        }
        Tipo::Info => {
            let shown = if c.valor.is_empty() {
                tx("aba-nenhuma")
            } else {
                c.valor.as_str()
            };
            row_label(ui, &c.rotulo, &c.ajuda, depth, |ui, _| {
                let r = ui.add(Label::new(RichText::new(shown).color(colors::TEXT_WEAK)).wrap());
                if !c.caminho.is_empty() {
                    named(ui, reg, &name, &r, &c.valor);
                }
            });
        }
        Tipo::Bloco => {
            ui.horizontal(|ui| {
                ui.add_space(14.0 * depth as f32);
                let on = c.valor == "sim";
                let mut v = on;
                let mut r = ui.checkbox(&mut v, RichText::new(&c.rotulo).strong());
                if !c.ajuda.is_empty() {
                    r = r.on_hover_text(&c.ajuda);
                }
                named_toggle(ui, reg, &name, &r, &c.rotulo, on);
                if r.changed() {
                    editar(out, &c.caminho, if v { "sim" } else { "não" }.into());
                }
            });
        }
        Tipo::Booleano => {
            row_label(ui, &c.rotulo, &c.ajuda, depth, |ui, _| {
                let on = c.valor == "sim";
                let mut v = on;
                let r = ui.checkbox(&mut v, "");
                named_toggle(ui, reg, &name, &r, "", on);
                if r.changed() {
                    editar(out, &c.caminho, if v { "sim" } else { "não" }.into());
                }
            });
        }
        Tipo::Escolha => {
            let choices: Vec<(String, String, String)> = c
                .escolhas
                .iter()
                .map(|e| {
                    let label = if e.is_empty() {
                        tx("aba-nenhum-escolha")
                    } else {
                        e
                    };
                    (e.clone(), label.to_owned(), String::new())
                })
                .collect();
            row_label(ui, &c.rotulo, &c.ajuda, depth, |ui, w| {
                if let Some(p) = combo(ui, reg, &name, &c.valor, &choices, w - 4.0, &c.ajuda) {
                    editar(out, &c.caminho, p);
                }
            });
        }
        Tipo::Conjunto => {
            let help = if c.escolhas.is_empty() {
                c.ajuda.clone()
            } else {
                let opcoes = fx("aba-opcoes", &[("opcoes", c.escolhas.join(", ").into())]);
                if c.ajuda.is_empty() {
                    opcoes
                } else {
                    format!("{}\n{opcoes}", c.ajuda)
                }
            };
            row_label(ui, &c.rotulo, &help, depth, |ui, w| {
                if let Some(t) = line_edit(
                    ui,
                    st,
                    reg,
                    &name,
                    &c.valor,
                    w - 4.0,
                    false,
                    tx("aba-nenhum"),
                ) {
                    editar(out, &c.caminho, t);
                }
            });
        }
        Tipo::Inteiro
        | Tipo::Real
        | Tipo::RealOpcional
        | Tipo::InteiroOpcional
        | Tipo::Texto
        | Tipo::Distribuicao => {
            let mono = c.tipo == Tipo::Distribuicao;
            let hint = match c.tipo {
                Tipo::RealOpcional | Tipo::InteiroOpcional => tx("aba-vazio-nao-usa"),
                _ => "",
            };
            row_label(ui, &c.rotulo, &c.ajuda, depth, |ui, w| {
                let unit_w = if c.unidade.is_empty() { 0.0 } else { 44.0 };
                let typed = line_edit(
                    ui,
                    st,
                    reg,
                    &name,
                    &c.valor,
                    (w - unit_w - 4.0).max(50.0),
                    mono,
                    hint,
                );
                if !c.unidade.is_empty() {
                    ui.label(RichText::new(&c.unidade).color(colors::TEXT_WEAK));
                }
                if let Some(t) = typed {
                    editar(out, &c.caminho, t);
                }
            });
        }
        Tipo::Lista => {
            ui.horizontal(|ui| {
                ui.add_space(14.0 * depth as f32);
                ui.label(RichText::new(&c.rotulo).strong().color(colors::HEADING));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let r = ui.button(tx("aba-adicionar")).on_hover_text(fx(
                        "aba-adicionar-dica",
                        &[("lista", c.rotulo.to_lowercase().into())],
                    ));
                    named(
                        ui,
                        reg,
                        &nome_campo("AbaAdicionar", &c.caminho),
                        &r,
                        tx("aba-adicionar"),
                    );
                    if r.clicked() {
                        out.push(PropAction::Aba(AbaAcao::Adicionar(c.caminho.clone())));
                    }
                });
            });
        }
        Tipo::Item => {
            let fechado = st.abas.fechados.contains(&c.caminho);
            ui.horizontal(|ui| {
                ui.add_space(14.0 * depth as f32);
                let (rect, r) = ui.allocate_exact_size(Vec2::new(18.0, 22.0), Sense::click());
                widgets::paint_chevron(ui.painter(), rect.center(), !fechado, colors::HEADING);
                let r = r
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(if fechado {
                        tx("aba-abrir-item")
                    } else {
                        tx("aba-fechar-item")
                    });
                named(ui, reg, &nome_campo("AbaItem", &c.caminho), &r, &c.rotulo);
                if r.clicked() {
                    if fechado {
                        st.abas.fechados.remove(&c.caminho);
                    } else {
                        st.abas.fechados.insert(c.caminho.clone());
                    }
                    ui.ctx().request_repaint();
                }
                let titulo = if c.rotulo.is_empty() {
                    tx("aba-sem-nome")
                } else {
                    c.rotulo.as_str()
                };
                ui.label(RichText::new(titulo).strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let r = ui
                        .button(tx("aba-remover"))
                        .on_hover_text(tx("aba-remover-dica"));
                    named(
                        ui,
                        reg,
                        &nome_campo("AbaRemover", &c.caminho),
                        &r,
                        tx("aba-remover"),
                    );
                    if r.clicked()
                        && let Some((lista, i)) = separar_item(&c.caminho)
                    {
                        out.push(PropAction::Aba(AbaAcao::Remover(lista, i)));
                    }
                });
            });
        }
    }
    if let Some((p, e)) = &st.abas.erro
        && *p == c.caminho
    {
        ui.horizontal(|ui| {
            ui.add_space(14.0 * depth as f32);
            ui.add(Label::new(RichText::new(e).color(colors::ERROR)).wrap());
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::Editor;

    #[test]
    fn widget_names_flatten_the_path() {
        assert_eq!(
            nome_campo("AbaCampo", "safety.hazards[0].severity"),
            "AbaCampo_safety_hazards_0_severity"
        );
        assert_eq!(nome_campo("AbaCampo", "downtime"), "AbaCampo_downtime");
        assert_eq!(
            separar_item("safety.hazards[12]"),
            Some(("safety.hazards".into(), 12))
        );
        assert_eq!(separar_item("safety.hazards"), None);
    }

    #[test]
    fn a_new_node_has_the_four_tabs_empty_and_edits_undo_in_one_step() {
        let mut e = Editor::new("teste");
        let p = e.add("Processor", [0.0; 3]).unwrap();
        let tabs = e.tab_fields(&p);
        assert_eq!(
            tabs.iter().map(|(a, _)| a.nome()).collect::<Vec<_>>(),
            ["Qualidade", "Segurança", "Manutenção", "Ambiental"]
        );
        // Empty by default: every block switched off.
        for (_, campos) in &tabs {
            assert!(
                campos
                    .iter()
                    .filter(|c| c.tipo == Tipo::Bloco)
                    .all(|c| c.valor == "não")
            );
        }
        let before = e.model().clone();
        e.tab_edit(&p, "quality", "sim").unwrap();
        e.tab_add(&p, "quality.defects").unwrap();
        e.tab_edit(&p, "quality.defects[0].probability", "0,05")
            .unwrap();
        let q = e.model().objects[0].quality.as_ref().unwrap();
        assert_eq!(q.defects.len(), 1);
        assert!((q.defects[0].probability - 0.05).abs() < 1e-12);
        assert!(
            e.tab_edit(&p, "quality.defects[0].probability", "dois")
                .is_err()
        );
        e.tab_remove(&p, "quality.defects", 0).unwrap();
        assert!(
            e.model().objects[0]
                .quality
                .as_ref()
                .unwrap()
                .defects
                .is_empty()
        );
        for _ in 0..4 {
            assert!(e.doc.undo());
        }
        assert_eq!(*e.model(), before, "four edits, four undo steps");
        // Manutenção shows the breakdowns the node already has.
        e.tab_edit(&p, "downtime", "sim").unwrap();
        let manut = &e.tab_fields(&p)[2].1;
        assert!(manut.iter().any(|c| c.caminho == "downtime.mtbf"));
    }

    /// The Ambiental tab switches the block on and edits the power: the same field UTSim
    /// Ambiental edits, one undo step each.
    #[test]
    fn the_ambiental_tab_edits_the_power() {
        let mut e = Editor::new("teste");
        let p = e.add("Processor", [0.0; 3]).unwrap();
        e.tab_edit(&p, "environment", "sim").unwrap();
        e.tab_edit(&p, "environment.power.waiting", "7,5").unwrap();
        let env = e.model().objects[0].environment.as_deref().unwrap();
        assert_eq!(env.power.waiting, 7.5);
        assert!(e.doc.undo());
        assert!(e.doc.undo());
        assert!(e.model().objects[0].environment.is_none());
    }
}
