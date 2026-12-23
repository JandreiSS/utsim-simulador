//! `utsim relatorio`: the complete report of a study, in PDF and HTML.

use std::path::{Path, PathBuf};

use utsim_idiomas::Idioma;
use utsim_model::Model;
use utsim_model::experiment::Experiment;
use utsim_relatorio::{Dados, Secao};

#[derive(clap::Args)]
pub struct Args {
    /// O modelo (.ron)
    model: PathBuf,
    /// Grava o relatório em PDF neste arquivo (padrão: <modelo>_relatorio.pdf ao lado do modelo)
    #[arg(long)]
    pdf: Option<PathBuf>,
    /// Grava o relatório em HTML neste arquivo
    #[arg(long)]
    html: Option<PathBuf>,
    /// Só estas seções, separadas por vírgula: resumo, imagem, objetos, entradas, rodada,
    /// resultados, ocupacao, cenarios, avisos (padrão: todas)
    #[arg(long, value_delimiter = ',')]
    secoes: Vec<String>,
    /// Imagem do modelo em PNG
    #[arg(long)]
    imagem: Option<PathBuf>,
    /// Arquivo de experimento (.ron) com os cenários a comparar
    #[arg(long)]
    cenarios: Option<PathBuf>,
    /// Quem assina o relatório
    #[arg(long, default_value = "")]
    autor: String,
    /// Língua do relatório: pt, en, es, fr ou it
    #[arg(long, default_value = "pt")]
    idioma: String,
    /// Número de replicações (sobrescreve run.replications)
    #[arg(short = 'n', long)]
    reps: Option<u32>,
}

/// The sections asked for, or all of them.
fn secoes(pedidas: &[String]) -> Result<Vec<Secao>, String> {
    if pedidas.is_empty() {
        return Ok(Secao::TODAS.to_vec());
    }
    pedidas
        .iter()
        .map(|s| {
            Secao::de_id(s).ok_or_else(|| {
                format!(
                    "--secoes: não há a seção '{s}' (use {})",
                    Secao::TODAS.map(Secao::id).join(", ")
                )
            })
        })
        .collect()
}

pub fn run(a: Args) -> Result<(), Box<dyn std::error::Error>> {
    let idioma = Idioma::de_codigo(&a.idioma).ok_or_else(|| {
        format!(
            "--idioma: não conheço '{}' (use pt, en, es, fr ou it)",
            a.idioma
        )
    })?;
    let escolhidas = secoes(&a.secoes)?;
    let mut m = Model::load(&a.model)?;
    if let Some(n) = a.reps {
        m.run.replications = n;
    }
    m.validate()?;
    crate::print_warnings(&m);
    let imagem = match &a.imagem {
        Some(p) => {
            let bytes = std::fs::read(p)
                .map_err(|e| format!("--imagem: não abriu {}: {e}", p.display()))?;
            Some(utsim_relatorio::imagem_rgb(&bytes)?)
        }
        None => None,
    };
    let cenarios = match &a.cenarios {
        Some(p) => Some(Experiment::load(p)?.run()?),
        None => None,
    };
    let reports = m.run_replications()?;
    utsim_idiomas::definir(idioma);
    let hoje = chrono::Local::now().date_naive();
    let (ano, mes, dia) = {
        use chrono::Datelike;
        (hoje.year(), hoje.month(), hoje.day())
    };
    let data = utsim_relatorio::data(ano, mes, dia);
    let arquivo = a
        .model
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let d = Dados {
        model: &m,
        reports: &reports,
        imagem: imagem.as_deref(),
        cenarios: cenarios.as_ref(),
        autor: &a.autor,
        data: &data,
        arquivo: &arquivo,
    };
    let doc = utsim_relatorio::documento(&d, &escolhidas);
    let pdf = a.pdf.or_else(|| {
        a.html.is_none().then(|| {
            let nome = a.model.file_stem().unwrap_or_default().to_string_lossy();
            a.model.with_file_name(format!("{nome}_relatorio.pdf"))
        })
    });
    let grava = |p: &Path, bytes: &[u8]| {
        std::fs::write(p, bytes)
            .map(|()| println!("relatório gravado em {}", p.display()))
            .map_err(|e| format!("não gravou {}: {e}", p.display()))
    };
    if let Some(p) = &pdf {
        grava(p, &utsim_relatorio::em_pdf(&doc, &d))?;
    }
    if let Some(p) = &a.html {
        grava(p, utsim_relatorio::em_html(&doc, &d).as_bytes())?;
    }
    Ok(())
}
