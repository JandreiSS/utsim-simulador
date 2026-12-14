//! Scrap and rework counters: the twin accepts them in the mapping, the shadow ignores them
//! (the observed state and the alerts do not change), and the recording is read by the
//! family's `utsim-gemeo` (what the quality apps use) with the same counts.

mod common;

use utsim_twin::config::{Measure, TwinConfig};
use utsim_twin::obs::{Quality, Value};
use utsim_twin::record::{Recorder, SessionHeader};
use utsim_twin::simdist;
use utsim_twin::{Twin, TwinReport};

const WINDOW: f64 = 200.0;
const UNTIL: f64 = 400.0 + 6.0 * WINDOW;
/// 2026-12-14 08:00:00 UTC.
const INICIO_MS: u64 = 1_797_235_200_000;

/// The usual mapping plus scrap (running total) and rework (pulses) of the machine.
fn config_com_refugo() -> String {
    common::config_text("opc.tcp://127.0.0.1:4840/", WINDOW, 20).replace(
        "    ],\n    shadow:",
        r#"        (source: "clp", tag: "UTSim/linha/maquina/Refugo", object: "maquina", measure: Refugo),
        (source: "clp", tag: "UTSim/linha/maquina/Retrabalho", object: "maquina", measure: Retrabalho, counter: Pulse),
    ],
    shadow:"#,
    )
}

/// Runs the plant through a twin; with `refugo`, the scrap and rework tags too: every 7th
/// output is scrapped (the total goes up) and every 11th sent to rework (one pulse).
fn rodar(cfg_text: &str, refugo: bool, rec: Option<Recorder>) -> (Twin, f64, f64) {
    let model = common::model(0.6, 20_000.0);
    let cfg = TwinConfig::parse(cfg_text).unwrap();
    cfg.validate(&model, None).unwrap();
    let sim = simdist::simulate(&model, &cfg).unwrap();
    let mut twin = Twin::new(model, cfg, sim);
    if let Some(r) = rec {
        twin = twin.with_recorder(r);
    }
    let plant = common::model(0.6, 1e9);
    let (mut refugadas, mut retrabalhos) = (0.0, 0.0);
    let mut seq = 0;
    let mut emitir = |twin: &mut Twin, t: f64, tag: &str, v: Value| {
        seq += 1;
        let ms = INICIO_MS + (t * 1000.0) as u64;
        let obs = twin.stamp("clp", tag, v, Quality::Good, seq, t, ms);
        twin.ingest(obs);
    };
    for (t, tag, v) in common::plant(&plant, 1000, UNTIL, 1.0) {
        let saidas = match (&v, tag.ends_with("maquina/Saidas")) {
            (Value::Num(n), true) => Some(*n),
            _ => None,
        };
        emitir(&mut twin, t, &tag, v);
        let Some(n) = saidas.filter(|_| refugo) else {
            continue;
        };
        if n as u64 % 7 == 0 {
            refugadas += 1.0;
            emitir(
                &mut twin,
                t,
                "UTSim/linha/maquina/Refugo",
                Value::Num(refugadas),
            );
        }
        if n as u64 % 11 == 0 {
            retrabalhos += 1.0;
            emitir(
                &mut twin,
                t,
                "UTSim/linha/maquina/Retrabalho",
                Value::Bool(true),
            );
        }
    }
    twin.finish(UNTIL);
    (twin, refugadas, retrabalhos)
}

fn sem_hora(r: &TwinReport) -> String {
    serde_json::to_string(&(&r.janelas, &r.alertas, &r.objetos)).unwrap()
}

#[test]
fn scrap_and_rework_are_counters_with_the_family_names() {
    let cfg = TwinConfig::parse(&config_com_refugo()).unwrap();
    let medidas: Vec<Measure> = cfg.tags.iter().map(|r| r.measure).collect();
    assert_eq!(&medidas[3..], [Measure::Scrap, Measure::Rework]);
    assert!(Measure::Scrap.is_count() && Measure::Rework.is_count());
    assert!(!Measure::Scrap.in_shadow() && !Measure::Rework.in_shadow());
    // The English names too, as the family writes them.
    let en = config_com_refugo()
        .replace("measure: Refugo", "measure: Scrap")
        .replace("measure: Retrabalho", "measure: Rework");
    assert_eq!(TwinConfig::parse(&en).unwrap().tags, cfg.tags);
    // Two rules counting the same scrap: double counting, refused.
    let dupla = config_com_refugo().replace(
        "maquina/Retrabalho\", object: \"maquina\", measure: Retrabalho",
        "maquina/Refugo2\", object: \"maquina\", measure: Refugo",
    );
    let erro = TwinConfig::parse(&dupla)
        .unwrap()
        .validate(&common::model(0.6, 20_000.0), None)
        .unwrap_err();
    assert!(erro.to_string().contains("refugo"), "{erro}");
}

#[test]
fn the_shadow_ignores_scrap_and_rework() {
    let (sem, _, _) = rodar(
        &common::config_text("opc.tcp://127.0.0.1:4840/", WINDOW, 20),
        false,
        None,
    );
    let (com, refugadas, retrabalhos) = rodar(&config_com_refugo(), true, None);
    assert!(refugadas > 10.0 && retrabalhos > 5.0);
    assert_eq!(sem_hora(&com.report(false)), sem_hora(&sem.report(false)));
}

#[test]
fn the_family_reads_the_scrap_and_rework_of_the_recording() {
    let dir = std::env::temp_dir().join(format!("utsim-twin-refugo-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let cfg_text = config_com_refugo();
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
    let (twin, refugadas, retrabalhos) = rodar(&cfg_text, true, Some(rec));
    let saidas = twin.report(false).objetos["maquina"].saidas;
    drop(twin);

    let gravacao = utsim_gemeo::record::Recording::open(&dir).unwrap();
    let mapa = gravacao.mapping().unwrap();
    let dias = utsim_gemeo::production::production(&gravacao, &mapa);
    let maquina: Vec<_> = dias.iter().filter(|d| d.object == "maquina").collect();
    assert_eq!(maquina.len(), 1, "{dias:?}");
    let d = maquina[0];
    assert_eq!(d.day, "2026-12-14");
    // The total starts counting at its first reading, as the shadow does.
    assert_eq!(d.scrap, refugadas - 1.0);
    assert_eq!(d.rework, retrabalhos);
    assert!(
        d.outputs > 0.0 && d.outputs <= saidas + 1.0,
        "{d:?} {saidas}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
