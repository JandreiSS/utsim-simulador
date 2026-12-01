//! Writes the example recording of the twin (`examples/gemeo/gravacoes/`): a UTSim model
//! plays the plant, as `utsim emular` would publish it, and every `dt` the values the
//! `.gemeo.ron` maps that changed become observations. No network and a fixed clock
//! (twin time 0 is 01/12/2026 08:00 in Brasília, one time unit lasts one second), so the
//! files come out the same every time.
//!
//! ```bash
//! cargo run -p utsim-twin --example gravar_exemplo -- \
//!     examples/gemeo/linha_real.ron examples/gemeo/linha.gemeo.ron examples/gemeo/gravacoes \
//!     --ate 1200 --dt 1
//! ```

use std::io::Write;
use std::path::{Path, PathBuf};

use utsim_emu::Emulator;
use utsim_model::Model;
use utsim_twin::map::Mapper;
use utsim_twin::obs::{Observation, Quality, Value};
use utsim_twin::record::{HEADER, Line, SessionHeader, day_stamp};
use utsim_twin::{TwinConfig, model_hash};

/// 2026-12-01 11:00:00 UTC.
const START_MS: u64 = 1_796_122_800_000;

fn arg(args: &[String], name: &str, default: f64) -> f64 {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [plant, config, out] = [0, 1, 2].map(|i| args.get(i).map(PathBuf::from));
    let (Some(plant), Some(config_path), Some(out)) = (plant, config, out) else {
        return Err(
            "uso: gravar_exemplo <planta.ron> <gemeo.ron> <pasta> [--ate T] [--dt D]".into(),
        );
    };
    let until = arg(&args, "--ate", 1200.0);
    let dt = arg(&args, "--dt", 1.0);
    let config_text = std::fs::read_to_string(&config_path).map_err(|e| e.to_string())?;
    let cfg = TwinConfig::parse(&config_text).map_err(|e| e.to_string())?;
    let model_path = cfg.model_path(&config_path);
    let model_text = std::fs::read_to_string(&model_path).map_err(|e| e.to_string())?;
    let mut plant = Model::load(&plant).map_err(|e| e.to_string())?;
    // Without warm-up: its statistics reset would look like a counter reset to the twin.
    plant.run.warmup = 0.0;
    let source = cfg
        .sources
        .first()
        .map(|s| s.name.clone())
        .unwrap_or_default();
    let mapper = Mapper::new(&cfg.tags);
    let prefix = format!("UTSim/{}", plant.name);

    let mut emu = Emulator::new(plant.build(0)).map_err(|e| e.to_string())?;
    let mut lines = Vec::new();
    let mut last: Vec<(String, Value)> = Vec::new();
    let mut seq = 0;
    let mut step = 0u64;
    loop {
        let t = step as f64 * dt;
        if t > until {
            break;
        }
        emu.advance(t).map_err(|e| e.to_string())?;
        for b in emu.snapshot(1.0).blocks {
            for (var, v) in [
                ("Conteudo", Value::Num(f64::from(b.content))),
                ("Estado", Value::Text(b.state.clone())),
                ("Entradas", Value::Num(b.inputs as f64)),
                ("Saidas", Value::Num(b.outputs as f64)),
            ] {
                let tag = format!("{prefix}/{}/{var}", b.name);
                let Some(rule) = mapper.rule_for(&source, &tag) else {
                    continue;
                };
                match last.iter_mut().find(|(k, _)| *k == tag) {
                    Some((_, old)) if *old == v => continue,
                    Some((_, old)) => *old = v.clone(),
                    None => last.push((tag.clone(), v.clone())),
                }
                lines.push(Line::Obs(Observation {
                    t,
                    wall_ms: START_MS + (t * 1000.0).round() as u64,
                    source: source.clone(),
                    seq,
                    tag,
                    value: v,
                    quality: Quality::Good,
                    rule: Some(rule),
                }));
                seq += 1;
            }
        }
        step += 1;
    }
    lines.push(Line::End { t: until });

    let header = SessionHeader {
        formato: 1,
        inicio_ms: START_MS,
        config: config_text,
        modelo: Path::new(&cfg.model)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        hash_modelo: model_hash(&model_text),
        anonimizado: true,
        retencao_dias: 30,
    };
    let session = out.join(format!("sessao-{}-110000", day_stamp(START_MS)));
    std::fs::create_dir_all(&session).map_err(|e| e.to_string())?;
    let text = serde_json::to_string_pretty(&header).map_err(|e| e.to_string())?;
    std::fs::write(session.join(HEADER), text + "\n").map_err(|e| e.to_string())?;
    let file = session.join(format!("observacoes-{}.jsonl", day_stamp(START_MS)));
    let mut w = std::io::BufWriter::new(std::fs::File::create(&file).map_err(|e| e.to_string())?);
    for l in &lines {
        let s = serde_json::to_string(l).map_err(|e| e.to_string())?;
        writeln!(w, "{s}").map_err(|e| e.to_string())?;
    }
    w.flush().map_err(|e| e.to_string())?;
    println!("{} linhas em {}", lines.len(), file.display());
    Ok(())
}
