//! The "Relatório" tab of the Resultados window: which sections go in, who signs, where it
//! is written, and the buttons that write the PDF and the HTML. The report itself is
//! [`utsim_relatorio`], the same of `utsim relatorio`; it gets the run the window shows, so
//! its numbers are the ones on the screen (the test below compares the cells).

use std::collections::BTreeMap;
use std::path::PathBuf;

use egui::{RichText, Ui};
use serde_json::Value;
use utsim_model::Model;
use utsim_model::experiment::ExperimentResult;
use utsim_relatorio::{Dados, Secao};
use utsim_ui_tema::colors;

use crate::egui_widgets::Registry;
use crate::texto::{fx, tx, vx};
use crate::ui_props::named_toggle;
use crate::ui_results::{ResultsMemory, ResultsView, button, error, explain, field, heading};

/// What the tab keeps between frames.
#[derive(Clone, Debug, PartialEq)]
pub struct Memoria {
    /// One switch per [`Secao::TODAS`].
    pub secoes: [bool; Secao::TODAS.len()],
    pub autor: String,
    /// Where it is written, without the extension.
    pub arquivo: String,
    /// The place suggested for the model shown: replaced with the model, unless edited.
    sugerido: String,
    pub erro: String,
    /// The files of the last report written.
    pub gravados: Vec<PathBuf>,
    /// The model the scenarios on the screen were compared with.
    pub modelo_dos_cenarios: Option<Box<Model>>,
}

impl Default for Memoria {
    fn default() -> Self {
        Memoria {
            secoes: [true; Secao::TODAS.len()],
            autor: String::new(),
            arquivo: String::new(),
            sugerido: String::new(),
            erro: String::new(),
            gravados: Vec::new(),
            modelo_dos_cenarios: None,
        }
    }
}

impl Memoria {
    /// A new run is shown: the report goes next to its model, unless the person chose a place.
    pub fn novo_resultado(&mut self, pasta_csv: &str) {
        let novo = format!(
            "{}_relatorio",
            pasta_csv.strip_suffix("_resultados").unwrap_or(pasta_csv)
        );
        if self.arquivo.trim().is_empty() || self.arquivo == self.sugerido {
            self.arquivo.clone_from(&novo);
        }
        self.sugerido = novo;
        self.gravados.clear();
        self.erro.clear();
    }

    fn escolhidas(&self) -> Vec<Secao> {
        Secao::TODAS
            .into_iter()
            .zip(self.secoes)
            .filter_map(|(s, on)| on.then_some(s))
            .collect()
    }
}

/// The scenario comparison of the window as the report takes it: only when it was made with
/// the model now shown.
pub fn cenarios(v: &ResultsView, mem: &ResultsMemory) -> Option<ExperimentResult> {
    let mut a = mem.relatorio.modelo_dos_cenarios.as_deref()?.clone();
    // The comparison has its own number of replications.
    a.run.replications = v.run.model.run.replications;
    if a != v.run.model {
        return None;
    }
    let d = mem.sc.as_ref()?;
    let lista = d["per_replication"]
        .as_array()?
        .iter()
        .map(|c| {
            let valores: BTreeMap<String, Vec<f64>> = c["values"]
                .as_object()
                .into_iter()
                .flatten()
                .map(|(m, v)| {
                    let v = v.as_array().into_iter().flatten();
                    (
                        m.clone(),
                        v.map(|x| x.as_f64().unwrap_or(f64::NAN)).collect(),
                    )
                })
                .collect();
            (c["name"].as_str().unwrap_or_default().to_owned(), valores)
        })
        .collect();
    let medidas = d["rows"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| r["metric"].as_str().map(str::to_owned))
        .collect();
    Some(utsim_relatorio::comparacao("cenarios", medidas, lista))
}

/// The values of each scenario by replication, for [`cenarios`].
pub fn por_replicacao(r: &ExperimentResult) -> Value {
    r.scenarios
        .iter()
        .map(|s| serde_json::json!({"name": s.name, "values": s.per_replication}))
        .collect()
}

/// What comes from the interface when the report is written.
#[derive(Clone, Debug, Default)]
pub struct Pedido {
    /// `pdf`, `html` or `ambos`.
    pub formato: String,
    /// The view of the model (PNG).
    pub imagem: Vec<u8>,
    pub data: (i32, u32, u32),
    /// Name of the model file (empty: not saved yet).
    pub modelo: String,
}

/// Writes the report; the status line. The reason of a failure stays under the buttons too.
pub fn emitir(v: &ResultsView, mem: &mut ResultsMemory, p: &Pedido) -> String {
    mem.relatorio.erro.clear();
    match gravar(v, mem, p) {
        Ok(arquivos) => {
            let nomes: Vec<String> = arquivos.iter().map(|a| a.display().to_string()).collect();
            mem.relatorio.gravados = arquivos;
            fx(
                "godot-relatorio-gravado",
                &[("arquivos", vx(&nomes.join(", ")))],
            )
        }
        Err(e) => {
            mem.relatorio.erro.clone_from(&e);
            e
        }
    }
}

fn gravar(v: &ResultsView, mem: &ResultsMemory, p: &Pedido) -> Result<Vec<PathBuf>, String> {
    let base = mem.relatorio.arquivo.trim();
    if base.is_empty() {
        return Err(tx("godot-relatorio-sem_arquivo").into());
    }
    let escolhidas = mem.relatorio.escolhidas();
    if escolhidas.is_empty() {
        return Err(tx("godot-relatorio-sem_secao").into());
    }
    let base = base
        .strip_suffix(".pdf")
        .or_else(|| base.strip_suffix(".html"))
        .unwrap_or(base);
    let imagem = (!p.imagem.is_empty())
        .then(|| utsim_relatorio::imagem_rgb(&p.imagem))
        .transpose()?;
    let comparados = cenarios(v, mem);
    let data = utsim_relatorio::data(p.data.0, p.data.1, p.data.2);
    let d = Dados {
        model: &v.run.model,
        reports: &v.run.reports,
        imagem: imagem.as_deref(),
        cenarios: comparados.as_ref(),
        autor: &mem.relatorio.autor,
        data: &data,
        arquivo: &p.modelo,
    };
    let doc = utsim_relatorio::documento(&d, &escolhidas);
    let mut saida = Vec::new();
    for (ext, quer) in [("pdf", p.formato != "html"), ("html", p.formato != "pdf")] {
        if !quer {
            continue;
        }
        let bytes = if ext == "pdf" {
            utsim_relatorio::em_pdf(&doc, &d)
        } else {
            utsim_relatorio::em_html(&doc, &d).into_bytes()
        };
        let path = PathBuf::from(format!("{base}.{ext}"));
        std::fs::write(&path, bytes).map_err(|e| {
            fx(
                "godot-relatorio-nao_gravou",
                &[("path", vx(&path.display())), ("e", vx(&e))],
            )
        })?;
        saida.push(path);
    }
    Ok(saida)
}

pub fn aba(
    ui: &mut Ui,
    v: &ResultsView,
    mem: &mut ResultsMemory,
    reg: &mut Registry,
    out: &mut Vec<String>,
) {
    let tem_cenarios = cenarios(v, mem).is_some();
    let m = &mut mem.relatorio;
    explain(ui, tx("godot-relatorio-explica"));
    heading(ui, tx("godot-relatorio-secoes"));
    for (k, s) in Secao::TODAS.into_iter().enumerate() {
        ui.horizontal(|ui| {
            let r = ui.checkbox(
                &mut m.secoes[k],
                RichText::new(s.titulo()).color(colors::TEXT),
            );
            named_toggle(
                ui,
                reg,
                &format!("Rel_{}", s.id()),
                &r,
                s.titulo(),
                m.secoes[k],
            );
            if s == Secao::Cenarios && !tem_cenarios {
                ui.label(
                    RichText::new(tx("godot-relatorio-sem_cenarios")).color(colors::TEXT_WEAK),
                );
            }
        });
    }
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(tx("godot-relatorio-autor")).color(colors::TEXT));
        field(ui, reg, "Rel_Autor", &mut m.autor, 320.0, "");
    });
    ui.horizontal(|ui| {
        ui.label(RichText::new(tx("godot-relatorio-arquivo")).color(colors::TEXT));
        let w = ui.available_width().max(160.0);
        field(ui, reg, "Rel_Arquivo", &mut m.arquivo, w, "");
    });
    ui.horizontal(|ui| {
        for (name, label, tip, what) in [
            (
                "Rel_PDF",
                tx("godot-relatorio-pdf"),
                tx("godot-relatorio-pdf_dica"),
                "pdf",
            ),
            (
                "Rel_HTML",
                tx("godot-relatorio-html"),
                tx("godot-relatorio-html_dica"),
                "html",
            ),
            (
                "Rel_Ambos",
                tx("godot-relatorio-ambos"),
                tx("godot-relatorio-ambos_dica"),
                "ambos",
            ),
        ] {
            if button(ui, reg, name, label, tip, true) {
                out.push(format!("resultados:relatorio:{what}"));
            }
        }
    });
    error(ui, &m.erro);
    for (k, p) in m.gravados.iter().enumerate() {
        ui.horizontal(|ui| {
            if button(
                ui,
                reg,
                &format!("Rel_Abrir_{k}"),
                tx("godot-relatorio-abrir"),
                tx("godot-relatorio-abrir_dica"),
                true,
            ) {
                out.push(format!("resultados:relatorio_abrir:{k}"));
            }
            ui.label(RichText::new(p.display().to_string()).color(colors::TEXT));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::results::{self, RunOutput};
    use crate::ui_results::{done, object_table, scenario_table};

    fn vista(nome: &str) -> ResultsView {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples")
            .join(nome);
        let mut m = Model::load(path).unwrap();
        m.run.stop_time = m.run.stop_time.min(2000.0);
        m.run.warmup = m.run.warmup.min(200.0);
        m.run.replications = 3;
        let r = m.run_replications().unwrap();
        ResultsView::new(RunOutput::new(m, r), true)
    }

    /// The table by object of the report has the cells of the one on the screen.
    #[test]
    fn the_report_has_the_numbers_of_the_screen() {
        for nome in ["servidores.ron", "tutorial_02_linha.ron", "agvs.ron"] {
            let v = vista(nome);
            let tela: Vec<Vec<String>> = object_table(&v)
                .rows
                .iter()
                .map(|r| r.cells.iter().map(|c| c.text.clone()).collect())
                .collect();
            assert!(!tela.is_empty());
            assert_eq!(
                tela,
                utsim_relatorio::linhas_resultados(&v.run.stats),
                "{nome}"
            );
        }
    }

    /// The scenarios of the report are the ones compared on the screen, only while they are
    /// of the model shown.
    #[test]
    fn the_scenarios_are_the_ones_of_the_screen() {
        let v = vista("servidores.ron");
        let mut mem = ResultsMemory::default();
        assert!(cenarios(&v, &mem).is_none());
        let sc = results::parse_scenarios("[dois]\nmaquina.capacity = 2").unwrap();
        let medidas = vec!["fila.content.mean".to_owned(), "saida.input".to_owned()];
        let r = ExperimentResult {
            name: "cenarios".into(),
            measures: medidas.clone(),
            scenarios: utsim_model::experiment::run_scenarios(
                &v.run.model,
                &sc,
                &medidas,
                &|_, _| true,
            )
            .unwrap(),
        };
        done("cenarios", Some(&results::scenarios(&r)), &v, &mut mem);
        let c = cenarios(&v, &mem).unwrap();
        let tela = scenario_table(mem.sc.as_ref().unwrap());
        for (linha, m) in tela.rows.iter().zip(c.metric_names()) {
            assert_eq!(linha.cells[0].text, m);
            for (k, s) in c.scenarios.iter().enumerate() {
                assert_eq!(
                    linha.cells[k + 1].text,
                    utsim_relatorio::media(&s.summary[&m], false)
                );
            }
        }
        let outro = vista("agvs.ron");
        assert!(
            cenarios(&outro, &mem).is_none(),
            "comparison of another model"
        );
    }

    /// Both files are written; without a place or a section the reason is said.
    #[test]
    fn the_report_is_written_where_asked() {
        let v = vista("servidores.ron");
        let mut mem = ResultsMemory::default();
        let p = Pedido {
            formato: "ambos".into(),
            data: (2026, 12, 22),
            ..Pedido::default()
        };
        assert_eq!(emitir(&v, &mut mem, &p), tx("godot-relatorio-sem_arquivo"));
        let dir = tempfile::tempdir().unwrap();
        mem.relatorio.arquivo = dir.path().join("estudo.pdf").display().to_string();
        emitir(&v, &mut mem, &p);
        assert_eq!(mem.relatorio.erro, "");
        assert_eq!(mem.relatorio.gravados.len(), 2);
        let html = std::fs::read_to_string(dir.path().join("estudo.html")).unwrap();
        assert!(html.contains("22/12/2026"));
        assert!(
            std::fs::read(dir.path().join("estudo.pdf"))
                .unwrap()
                .starts_with(b"%PDF")
        );
        mem.relatorio.secoes = [false; Secao::TODAS.len()];
        assert_eq!(emitir(&v, &mut mem, &p), tx("godot-relatorio-sem_secao"));
    }

    /// The names of the fields in the report are the ones of the properties panel.
    #[test]
    fn the_report_names_the_fields_as_the_panel() {
        for nome in ["tutorial_02_linha.ron", "agvs.ron", "armazem.ron"] {
            let v = vista(nome);
            let m = &v.run.model;
            for o in &m.objects {
                let painel = crate::schema::object_fields(m, o);
                for c in utsim_relatorio::parametros(o) {
                    if let Some(f) = painel.iter().find(|f| f.path == c.caminho) {
                        assert_eq!(f.label, c.nome, "{nome}: {}.{}", o.name, c.caminho);
                    }
                }
            }
        }
    }
}
