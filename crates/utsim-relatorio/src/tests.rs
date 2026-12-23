use std::path::Path;

use utsim_idiomas::Idioma;
use utsim_model::experiment::Experiment;

use super::*;

fn exemplo(nome: &str) -> Model {
    let mut m = Model::load(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples")
            .join(nome),
    )
    .unwrap();
    m.run.stop_time = m.run.stop_time.min(2000.0);
    m.run.warmup = m.run.warmup.min(200.0);
    m
}

fn dados<'a>(model: &'a Model, reports: &'a [RunReport]) -> Dados<'a> {
    Dados {
        model,
        reports,
        imagem: None,
        cenarios: None,
        autor: "Ana",
        data: "22/12/2026",
        arquivo: "modelo.ron",
    }
}

fn png(cor: png::ColorType, px: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut e = png::Encoder::new(&mut out, 2, 1);
    e.set_color(cor);
    let mut w = e.write_header().unwrap();
    w.write_image_data(px).unwrap();
    w.finish().unwrap();
    out
}

/// Every section with data is there, in order; the ones without go to the final list.
#[test]
fn sections_without_data_are_left_out_and_listed() {
    let m = exemplo("mm1.ron");
    let r = m.run_replications().unwrap();
    let doc = documento(&dados(&m, &r), &Secao::TODAS);
    let h = doc.headings();
    assert_eq!(h.first(), Some(&Secao::Resumo.titulo()));
    assert!(!h.contains(&Secao::Imagem.titulo()) && !h.contains(&Secao::Cenarios.titulo()));
    assert_eq!(h.last(), Some(&tx("fora-titulo")));
    let t = doc.plain_text();
    assert!(
        t.contains(tx("falta-imagem")) && t.contains(tx("falta-cenarios")),
        "{t}"
    );

    // A section the person did not choose is listed as such.
    let doc = documento(&dados(&m, &r), &[Secao::Resumo, Secao::Resultados]);
    assert_eq!(doc.headings().len(), 3);
    assert!(doc.plain_text().contains(tx("fora-escolha")));

    // A model that never ran still gives its objects and its inputs.
    let doc = documento(&dados(&m, &[]), &Secao::TODAS);
    let h = doc.headings();
    assert!(h.contains(&Secao::Objetos.titulo()) && h.contains(&Secao::Entradas.titulo()));
    assert!(!h.contains(&Secao::Resultados.titulo()) && !h.contains(&Secao::Resumo.titulo()));
}

/// The numbers are those of `analysis`, written as the Results window writes them.
#[test]
fn the_numbers_are_the_ones_of_the_analysis() {
    let m = exemplo("mm1.ron");
    let r = m.run_replications().unwrap();
    let stats = analysis::object_stats_at(&m, &r, utsim_stats::DEFAULT_LEVEL);
    let doc = documento(&dados(&m, &r), &Secao::TODAS);
    let t = doc.plain_text();
    for s in &stats {
        for c in [media(&s.input, false), media(&s.content, false)] {
            assert!(t.contains(&c), "{}: {c}", s.name);
        }
    }
    let g = &stats[analysis::bottleneck(&stats).unwrap()];
    assert!(t.contains(&media(&g.utilization.unwrap(), true)));
    assert_eq!(numero(0.0), "0");
    assert_eq!(numero(1234.56), "1235");
    assert_eq!(numero(0.5), "0.5");
    assert_eq!(numero(f64::NAN), "-");
}

/// The scenario comparison and its paired differences, also when rebuilt from the values.
#[test]
fn scenarios_come_with_the_paired_difference() {
    let e = Experiment::load(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/experimento_tutorial_02.ron"),
    )
    .unwrap();
    let res = e.run().unwrap();
    let m = Model::load(e.model_path()).unwrap();
    let refeito = comparacao(
        &res.name,
        res.measures.clone(),
        res.scenarios
            .iter()
            .map(|s| (s.name.clone(), s.per_replication.clone()))
            .collect(),
    );
    let mut textos = Vec::new();
    for c in [&res, &refeito] {
        let mut d = dados(&m, &[]);
        d.cenarios = Some(c);
        let doc = documento(&d, &[Secao::Cenarios]);
        assert_eq!(doc.headings()[0], Secao::Cenarios.titulo());
        textos.push(doc.plain_text());
    }
    assert_eq!(textos[0], textos[1]);
    let k = res.metric_names()[0].clone();
    let d = res.difference_to_first(1, &k).unwrap();
    assert!(textos[0].contains(&media(&d, false)), "{k}\n{}", textos[0]);
}

/// Fitted inputs say where the values came from; the others that they were typed.
#[test]
fn inputs_say_where_they_come_from() {
    let m = exemplo("dados_reais.ron");
    let e = entradas(&m);
    let c = e.iter().find(|x| x.objeto == "chegada").unwrap();
    let origem = c.origem.as_deref().unwrap();
    assert!(
        origem.contains("tutorial_05_chegadas.csv") && origem.contains("99"),
        "{origem}"
    );
    assert!(
        c.distribuicao.starts_with("Exponencial (média"),
        "{}",
        c.distribuicao
    );
    assert!(
        entradas(&exemplo("mm1.ron"))
            .iter()
            .all(|x| x.origem.is_none())
    );
}

/// No example is left with a raw key or without a name for a parameter, in any language.
#[test]
fn every_example_reads_in_every_language() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let mut vistos = 0;
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.extension().is_none_or(|x| x != "ron") {
            continue;
        }
        let Ok(m) = Model::load(&p) else { continue };
        vistos += 1;
        for i in [Idioma::PtBr, Idioma::En, Idioma::Es, Idioma::Fr, Idioma::It] {
            utsim_idiomas::definir_nesta_thread(Some(i));
            let t = documento(&dados(&m, &[]), &Secao::TODAS).plain_text();
            assert!(!t.contains("godot-"), "{}: {t}", p.display());
        }
        utsim_idiomas::definir_nesta_thread(None);
    }
    assert!(vistos > 30, "{vistos}");
    assert!(TEXTOS.faltas().is_empty(), "{:?}", TEXTOS.faltas());
    assert!(TELAS.faltas().is_empty(), "{:?}", TELAS.faltas());
}

/// What makes a reader careful: few replications, a resource at its limit, no warm-up.
#[test]
fn warnings_follow_the_run() {
    let mut m = exemplo("mm1.ron");
    m.run.replications = 2;
    m.run.warmup = 0.0;
    let r = m.run_replications().unwrap();
    let stats = analysis::object_stats_at(&m, &r, utsim_stats::DEFAULT_LEVEL);
    let v = avisos(&dados(&m, &r), &stats);
    assert!(v.iter().any(|a| a.contains("2 replicações")), "{v:?}");
    assert!(v.iter().any(|a| a == tx("aviso-sem_aquecimento")), "{v:?}");
}

/// The picture becomes plain RGB over white, and goes in both formats.
#[test]
fn the_picture_goes_in_the_pdf_and_the_html() {
    let rgba = png(png::ColorType::Rgba, &[255, 0, 0, 255, 0, 0, 0, 0]);
    let rgb = imagem_rgb(&rgba).unwrap();
    assert_eq!(rgb, png(png::ColorType::Rgb, &[255, 0, 0, 255, 255, 255]));
    assert!(imagem_rgb(b"nada").is_err());
    let m = exemplo("mm1.ron");
    let mut d = dados(&m, &[]);
    d.imagem = Some(&rgb);
    let doc = documento(&d, &[Secao::Imagem]);
    assert!(em_html(&doc, &d).contains("data:image/png;base64,"));
    let pdf = em_pdf(&doc, &d);
    assert!(pdf.starts_with(b"%PDF") && pdf.windows(6).any(|w| w == b"/Image"));
}

#[test]
fn section_ids_go_both_ways() {
    for s in Secao::TODAS {
        assert_eq!(Secao::de_id(s.id()), Some(s));
    }
    assert_eq!(Secao::de_id("nada"), None);
}
