//! The mirror (live state of the plant for the 3D view): from the example recording,
//! replayed at once and at its own pace, the phases and the contract file the 3D view's
//! bridge reads (`examples/gemeo/espelho-exemplo.json`).

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use utsim_model::Model;
use utsim_twin::espelho::{Espelho, Fase, Origem};
use utsim_twin::live::Shared;
use utsim_twin::obs::{Observation, Quality, Value};
use utsim_twin::record::{Line, Recording};
use utsim_twin::twin::replay_paced;
use utsim_twin::{Twin, TwinConfig, replay, simdist};

fn examples() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/gemeo")
}

/// The example recording and a twin of its model (few replications: the mirror does not
/// depend on them).
fn example() -> (Recording, Twin) {
    let rec = Recording::open(&examples().join("gravacoes")).unwrap();
    let model = Model::load(examples().join("linha.ron")).unwrap();
    let text = std::fs::read_to_string(examples().join("linha.ron")).unwrap();
    assert_eq!(
        utsim_twin::model_hash(&text),
        rec.header.hash_modelo,
        "linha.ron mudou: gere a gravação de novo (crates/utsim-twin/examples/gravar_exemplo.rs)"
    );
    let mut cfg = TwinConfig::parse(&rec.header.config).unwrap();
    cfg.shadow.replications = 3;
    let sim = simdist::simulate(&model, &cfg).unwrap();
    (rec, Twin::new(model, cfg, sim))
}

#[test]
fn the_example_recording_gives_the_state_of_the_line() {
    let (rec, mut twin) = example();
    replay(&mut twin, &rec);
    let e = twin.espelho();
    assert_eq!(e.modelo, "linha");
    assert_eq!(e.origem, Origem::Reproducao);
    assert!(e.fim);
    assert_eq!(e.tempo, 1200.0);
    assert_eq!(e.hora_ms, Some(1_796_122_800_000 + 1_199_000));
    assert_eq!(e.idade_ms, Some(0));
    let m = &e.objetos["maquina"];
    assert!(matches!(m.fase, Some(Fase::Operando | Fase::Parada)));
    assert!(matches!(m.estado.as_deref(), Some("processing" | "idle")));
    assert!(m.saidas > 900.0 && m.conteudo.is_some());
    assert!(e.objetos["fila"].conteudo.is_some());
    assert!(e.kpis.contains_key("maquina.utilizacao"));
    assert_eq!(e.janela.as_ref().map(|j| j.fim), Some(1200.0));

    // The contract with the 3D view: the bridge's tests read this file.
    let mut fixed = e.clone();
    fixed.gerado_ms = fixed.hora_ms.unwrap();
    let text = serde_json::to_string_pretty(&fixed).unwrap() + "\n";
    let path = examples().join("espelho-exemplo.json");
    if std::env::var_os("UTSIM_ATUALIZAR_EXEMPLOS").is_some() {
        std::fs::write(&path, &text).unwrap();
    }
    let kept = std::fs::read_to_string(&path).unwrap_or_default();
    assert_eq!(
        kept.replace("\r\n", "\n"),
        text,
        "{} desatualizado: rode os testes com UTSIM_ATUALIZAR_EXEMPLOS=1",
        path.display()
    );
    let back: Espelho = serde_json::from_str(&kept).unwrap();
    assert_eq!(back, fixed);
}

#[test]
fn a_paced_replay_ends_where_the_instant_one_does() {
    let (rec, mut once) = example();
    replay(&mut once, &rec);
    let (_, twin) = example();
    let shared = Shared {
        twin: Mutex::new(twin),
        health: Vec::new(),
    };
    // 1 200 s of recording in about 0.1 s.
    let end = replay_paced(&shared, &rec, 12_000.0, &AtomicBool::new(false));
    assert_eq!(end, 1200.0);
    let paced = shared.twin.lock().unwrap();
    assert_eq!(
        serde_json::to_string(&paced.report(false)).unwrap(),
        serde_json::to_string(&once.report(false)).unwrap()
    );
    let (mut a, mut b) = (paced.espelho(), once.espelho());
    a.gerado_ms = 0;
    b.gerado_ms = 0;
    assert_eq!(a, b);
}

fn obs(t: f64, wall_ms: u64, seq: u64, value: &str) -> Line {
    Line::Obs(Observation {
        t,
        wall_ms,
        source: "clp".into(),
        seq,
        tag: "UTSim/linha/maquina/Estado".into(),
        value: Value::Text(value.into()),
        quality: Quality::Good,
        rule: Some(1),
    })
}

#[test]
fn the_age_follows_the_recording_clock_while_paced() {
    let (mut rec, twin) = example();
    // Two readings 10 s apart, replayed 20 times faster: 0.5 s.
    rec.lines = vec![
        obs(0.0, 1_000, 0, "processing"),
        obs(10.0, 11_000, 1, "idle"),
    ];
    let shared = Arc::new(Shared {
        twin: Mutex::new(twin),
        health: Vec::new(),
    });
    let s = shared.clone();
    let worker = std::thread::spawn(move || {
        let rec = rec;
        replay_paced(&s, &rec, 20.0, &AtomicBool::new(false))
    });
    std::thread::sleep(Duration::from_millis(250));
    let mid = shared.espelho();
    let end = worker.join().unwrap();
    assert_eq!(end, 10.0);
    assert!(!mid.fim);
    assert_eq!(mid.tempo, 0.0);
    assert_eq!(mid.objetos["maquina"].fase, Some(Fase::Operando));
    let age = mid.idade_ms.unwrap();
    assert!((1_000..10_000).contains(&age), "idade {age}");
    let last = shared.espelho();
    assert!(last.fim);
    assert_eq!(last.objetos["maquina"].fase, Some(Fase::Parada));
    assert_eq!(last.idade_ms, Some(0));
}

#[test]
fn setup_and_failure_phases_come_from_the_state_names() {
    let (_, mut twin) = example();
    let read = |twin: &mut Twin, t: f64, v: &str| {
        let o = twin.stamp(
            "clp",
            "UTSim/linha/maquina/Estado",
            Value::Text(v.into()),
            Quality::Good,
            0,
            t,
            0,
        );
        twin.ingest(o);
        let o = &twin.espelho().objetos["maquina"];
        (o.fase, o.estado.clone())
    };
    assert_eq!(
        read(&mut twin, 1.0, "setup"),
        (Some(Fase::Setup), Some("setup".into()))
    );
    // Same class for the KPIs (running), another phase for the view.
    assert_eq!(
        read(&mut twin, 2.0, "processing"),
        (Some(Fase::Operando), Some("processing".into()))
    );
    assert_eq!(
        read(&mut twin, 3.0, "down"),
        (Some(Fase::Falha), Some("down".into()))
    );
    assert_eq!(twin.espelho().origem, Origem::AoVivo);
    assert!(!twin.espelho().fim);
}
