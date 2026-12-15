//! Measurements of a quality characteristic: the twin accepts them in the mapping with the
//! family's names (`Characteristic`, `Caracteristica`, `characteristic`), checks the name
//! against the characteristics the node declares in the model, leaves them out of the
//! shadow, and the recording is read by the family's `utsim-gemeo` (what the quality
//! apps' control charts use) with the same values.

mod common;

use utsim_model::Model;
use utsim_twin::config::{Measure, TwinConfig};
use utsim_twin::obs::{Quality, Value};
use utsim_twin::record::{Recorder, SessionHeader};
use utsim_twin::simdist;
use utsim_twin::{Twin, TwinReport};

const WINDOW: f64 = 200.0;
const UNTIL: f64 = 400.0 + 6.0 * WINDOW;
/// 2026-12-14 08:00:00 UTC.
const INICIO_MS: u64 = 1_797_235_200_000;

/// The test line with the machine measuring the diameter of every part.
fn modelo() -> Model {
    let texto = common::model_text(0.6, 20_000.0).replace(
        "(name: \"maquina\", kind: Processor(process: Exp(mean: 0.6))),",
        "(name: \"maquina\", kind: Processor(process: Exp(mean: 0.6)), quality: Some((\
         characteristics: [(name: \"diametro\", value: Normal(mean: 25.0, sd: 0.01)), \
         (name: \"altura\", value: Normal(mean: 8.0, sd: 0.01))]))),",
    );
    let m = Model::parse(&texto).unwrap();
    assert!(m.objects[2].quality.is_some(), "{texto}");
    m
}

/// The usual mapping plus the diameter of the machine, in micrometres (scale 0.001: mm).
fn config_com_medida(regra: &str) -> String {
    common::config_text("opc.tcp://127.0.0.1:4840/", WINDOW, 20).replace(
        "    ],\n    shadow:",
        &format!("        {regra}\n    ],\n    shadow:"),
    )
}

const DIAMETRO: &str = r#"(source: "clp", tag: "UTSim/linha/maquina/Diametro", object: "maquina", measure: Caracteristica, caracteristica: "diametro", scale: 0.001, min: 24.0, max: 26.0),"#;

fn erro(cfg: &str) -> String {
    TwinConfig::parse(cfg)
        .unwrap()
        .validate(&modelo(), None)
        .unwrap_err()
        .to_string()
}

#[test]
fn a_characteristic_rule_names_a_characteristic_of_the_node() {
    let cfg = TwinConfig::parse(&config_com_medida(DIAMETRO)).unwrap();
    cfg.validate(&modelo(), None).unwrap();
    let r = &cfg.tags[3];
    assert_eq!(r.measure, Measure::Characteristic);
    assert_eq!(r.characteristic.as_deref(), Some("diametro"));
    assert!(!Measure::Characteristic.is_count() && !Measure::Characteristic.in_shadow());
    // The English names too, as the family writes them.
    let en = config_com_medida(
        &DIAMETRO
            .replace("measure: Caracteristica", "measure: Characteristic")
            .replace("caracteristica:", "characteristic:"),
    );
    assert_eq!(TwinConfig::parse(&en).unwrap().tags, cfg.tags);
    // A name the node does not declare, or none, is refused with the node's names.
    let e = erro(&config_com_medida(
        &DIAMETRO.replace("\"diametro\"", "\"diâmetro\""),
    ));
    assert!(e.contains("'diâmetro' não existe em 'maquina'"), "{e}");
    assert!(e.contains("características do nó: diametro, altura"), "{e}");
    let e = erro(&config_com_medida(
        &DIAMETRO.replace(", caracteristica: \"diametro\"", ""),
    ));
    assert!(e.contains("diga qual característica de 'maquina'"), "{e}");
    // `characteristic` belongs to characteristic rules only.
    let e = erro(&config_com_medida(
        &DIAMETRO.replace("measure: Caracteristica", "measure: Content"),
    ));
    assert!(
        e.contains("characteristic só vale para característica"),
        "{e}"
    );
    // A node with no characteristics in the model (its plan lines are of a station)
    // takes any name.
    let fila = DIAMETRO
        .replace(
            "maquina/Diametro\", object: \"maquina\"",
            "fila/Peso\", object: \"fila\"",
        )
        .replace("\"diametro\"", "\"peso\"");
    TwinConfig::parse(&config_com_medida(&fila))
        .unwrap()
        .validate(&modelo(), None)
        .unwrap();
}

/// Runs the plant through a twin; with `medir`, every output of the machine is one part
/// measured: its diameter in micrometres (from a fixed sequence, so the run repeats).
fn rodar(cfg_text: &str, medir: bool, rec: Option<Recorder>) -> (Twin, Vec<f64>) {
    let model = modelo();
    let cfg = TwinConfig::parse(cfg_text).unwrap();
    cfg.validate(&model, None).unwrap();
    let sim = simdist::simulate(&model, &cfg).unwrap();
    let mut twin = Twin::new(model, cfg, sim);
    if let Some(r) = rec {
        twin = twin.with_recorder(r);
    }
    let plant = common::model(0.6, 1e9);
    let mut medidas = Vec::new();
    let mut seq = 0;
    for (t, tag, v) in common::plant(&plant, 1000, UNTIL, 1.0) {
        let saida = matches!(v, Value::Num(_)) && tag.ends_with("maquina/Saidas");
        seq += 1;
        let ms = INICIO_MS + (t * 1000.0) as u64;
        let obs = twin.stamp("clp", &tag, v, Quality::Good, seq, t, ms);
        twin.ingest(obs);
        if saida && medir {
            // 25,000 mm ± a few µm, the same value now and then (two parts, two points).
            let um = 25_000.0 + ((medidas.len() * 7) % 13) as f64 - 6.0;
            medidas.push(um / 1000.0);
            seq += 1;
            let obs = twin.stamp(
                "clp",
                "UTSim/linha/maquina/Diametro",
                Value::Num(um),
                Quality::Good,
                seq,
                t,
                ms,
            );
            twin.ingest(obs);
        }
    }
    twin.finish(UNTIL);
    (twin, medidas)
}

fn sem_hora(r: &TwinReport) -> String {
    serde_json::to_string(&(&r.janelas, &r.alertas, &r.objetos)).unwrap()
}

#[test]
fn the_shadow_ignores_the_measurements() {
    let (sem, _) = rodar(
        &common::config_text("opc.tcp://127.0.0.1:4840/", WINDOW, 20),
        false,
        None,
    );
    let (com, medidas) = rodar(&config_com_medida(DIAMETRO), true, None);
    assert!(medidas.len() > 100, "{}", medidas.len());
    assert_eq!(sem_hora(&com.report(false)), sem_hora(&sem.report(false)));
}

#[test]
fn the_family_reads_the_measurements_of_the_recording() {
    let dir = std::env::temp_dir().join(format!("utsim-twin-medida-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let cfg_text = config_com_medida(DIAMETRO);
    let header = SessionHeader {
        formato: 1,
        inicio_ms: INICIO_MS,
        config: cfg_text.clone(),
        modelo: "linha.ron".into(),
        hash_modelo: String::new(),
        anonimizado: false,
        retencao_dias: 30,
    };
    let rec = Recorder::start(&dir, &header).unwrap();
    let (twin, medidas) = rodar(&cfg_text, true, Some(rec));
    drop(twin);

    let gravacao = utsim_gemeo::record::Recording::open(&dir).unwrap();
    let mapa = gravacao.mapping().unwrap();
    let lidas = utsim_gemeo::measurements(&gravacao, &mapa);
    assert_eq!(lidas.left_out, 0);
    assert_eq!(lidas.values.len(), medidas.len());
    for (m, esperado) in lidas.values.iter().zip(&medidas) {
        assert_eq!(
            (m.object.as_str(), m.characteristic.as_str()),
            ("maquina", "diametro")
        );
        assert!((m.value - esperado).abs() < 1e-9, "{} {esperado}", m.value);
    }
    let _ = std::fs::remove_dir_all(&dir);
}
