//! The frame of the real plant (the mirror of the digital twin, [`crate::espelho`]): the
//! same arrays as [`Playback::frame`], from the live state instead of the trace.
//!
//! The layout is the playback's at `t = 0` (the twin knows counts, not where each mobile
//! or item is): mobiles stay home and items rest on their block. Each block mapped by the
//! twin gets the colour of its real phase (the playback's colour of the matching state),
//! its label (`name · phase`, with the content and what does not fit), its content as
//! items on its places, and the clip of its Blender element for the real state (looping
//! by `relogio`, the reader's own clock). A block the twin does not read is drawn neutral,
//! "sem leitura".
//!
//! [`Playback::frame_comparar`] is the other way round (the view "Comparar"): the
//! playback at `t` as it is, with the colour of each block's real phase beside it (for the
//! marks on the floor) and, in the label, where the plant and the model differ (the phase,
//! the content).

use utsim_core::State;
use utsim_scene::style::{self, Shape};

use super::{BlockView, Playback, turned};
use crate::coords::layout_to_godot;
use crate::espelho::{Fase, Mensagem};
use crate::modelos3d::{self, Run};
use crate::texto::{fx, sx, tx, vx};

/// Ids of the items of the real frame: far from the trace's, one range per block.
const ITEM_ID_BASE: i64 = 1 << 40;
const ITEMS_PER_BLOCK: i64 = 1 << 16;

/// The label of a phase in the language of the interface.
pub fn fase_texto(fase: Option<Fase>) -> &'static str {
    match fase {
        Some(Fase::Operando) => tx("godot-espelho-fase-operando"),
        Some(Fase::Setup) => tx("godot-espelho-fase-setup"),
        Some(Fase::Parada) => tx("godot-espelho-fase-parada"),
        Some(Fase::Falha) => tx("godot-espelho-fase-falha"),
        None => tx("godot-espelho-sem_leitura"),
    }
}

/// The phase a simulated state stands for, to compare with the real one (no state yet,
/// at the start: stopped).
pub fn fase_simulada(state: Option<State>) -> Fase {
    match state {
        Some(State::Processing) => Fase::Operando,
        Some(State::Setup) => Fase::Setup,
        Some(State::Down) => Fase::Falha,
        _ => Fase::Parada,
    }
}

/// The playback beside the plant ([`Playback::frame_comparar`]).
pub struct Comparacao {
    pub frame: super::FrameData,
    /// Per block, the colour of its real phase (the playback's colour without one).
    pub cor_real: Vec<[f32; 3]>,
    /// Per block, whether the twin gives it a real phase.
    pub lido: Vec<bool>,
}

impl Playback {
    /// The playback at `t` with the plant beside it (see the module docs).
    pub fn frame_comparar(&self, t: f64, m: &Mensagem) -> Comparacao {
        let mut frame = self.frame(t);
        let mut cor_real = frame.color.clone();
        let mut lido = vec![false; self.blocks.len()];
        for (i, v) in self.blocks.iter().enumerate() {
            let Some(o) = m.objetos.get(&v.name) else {
                continue;
            };
            let mut diferencas = Vec::new();
            if let Some(real) = o.fase {
                lido[i] = true;
                cor_real[i] = Fase::cor(Some(real));
                let modelo = fase_simulada(self.scene.timeline.block_state(v.b, t));
                if modelo != real {
                    diferencas.push(fx(
                        "godot-espelho-comparar-fase",
                        &[
                            ("real", sx(fase_texto(Some(real)).to_string())),
                            ("modelo", sx(fase_texto(Some(modelo)).to_string())),
                        ],
                    ));
                }
            }
            if let Some(c) = o.conteudo {
                let real = c.max(0.0).round() as usize;
                if real != self.scene.timeline.block_content(v.b, t) {
                    diferencas.push(fx("godot-espelho-comparar-conteudo", &[("n", vx(&real))]));
                }
            }
            if !diferencas.is_empty() {
                frame.label[i] = format!("{} · {}", frame.label[i], diferencas.join(" · "));
            }
        }
        Comparacao {
            frame,
            cor_real,
            lido,
        }
    }

    /// The clip of the Blender element of block `i` for a real phase: the line of its
    /// state table named by the state read, else by the phase's usual state; `(-1, 0)`
    /// without one. Open-ended, so a looping clip loops by `relogio` (seconds).
    fn anim_real(
        &self,
        i: usize,
        fase: Option<Fase>,
        estado: Option<&str>,
        relogio: f64,
    ) -> (i32, f32) {
        let Some((a, _)) = self.animados.get(i).and_then(|x| x.as_ref()) else {
            return (-1, 0.0);
        };
        let Some(fase) = fase else {
            return (-1, 0.0);
        };
        let usual: &[&str] = match fase {
            Fase::Operando if self.unmanned(i) => &[modelos3d::PROCESSING_AUTO, "processing"],
            Fase::Operando => &["processing"],
            Fase::Setup => &["setup"],
            Fase::Parada => &["idle"],
            Fase::Falha => &["down"],
        };
        let line = estado
            .into_iter()
            .chain(usual.iter().copied())
            .find_map(|n| a.estados.iter().position(|(name, _)| name == n));
        a.anim(
            Some(Run {
                line,
                peca: None,
                start: 0.0,
                end: f64::INFINITY,
            }),
            relogio,
        )
    }

    /// Centres (layout) of the first `n` places items rest on at block `v`, as the scene lays them; fewer when the block shows fewer (racks, mobiles
    /// and blocks that are not drawn show none).
    fn real_places(&self, v: &BlockView, n: usize) -> Vec<[f32; 3]> {
        let s = &self.scene;
        let b = v.b;
        let Some(geom) = s.geoms.get(b) else {
            return Vec::new();
        };
        if v.role.is_some() || geom.shape == Shape::Rack || n == 0 {
            return Vec::new();
        }
        let base = s.base_at(b, 0.0);
        let add = |o: [f32; 3]| [base[0] + o[0], base[1] + o[1], base[2] + o[2]];
        if geom.shape == Shape::Belt {
            let Some(p) = geom.belt_params() else {
                return Vec::new();
            };
            return (0..n)
                .map_while(|k| geom.belt_item(p.item_length * (k as f64 + 1.0)))
                .map(|(o, _)| add(o))
                .collect();
        }
        let shown = n.min(style::visible_slots_in(geom.shape, geom.half));
        (0..shown)
            .map(|k| {
                add(turned(
                    style::slot_offset_in(geom.shape, k, geom.half),
                    s.turn(b),
                ))
            })
            .collect()
    }

    /// The frame of the real plant (see the module docs). `relogio`: seconds of the
    /// reader's clock, for the looping clips.
    pub fn frame_real(&self, m: &Mensagem, relogio: f64) -> super::FrameData {
        let mut f = self.frame(0.0);
        f.time = m.tempo;
        f.item_id.clear();
        f.item_position.clear();
        f.item_yaw.clear();
        f.item_scale.clear();
        f.item_color.clear();
        f.item_modelo.clear();
        f.item_carrier.clear();
        f.item_stack.clear();
        f.item_ancora_bloco.clear();
        f.item_ancora_ponto.clear();
        f.flash.iter_mut().for_each(|x| *x = 0.0);
        f.task_target.iter_mut().for_each(|x| *x = [f32::NAN; 3]);
        let item_color = style::origin_color(0);
        for (i, v) in self.blocks.iter().enumerate() {
            let Some(o) = m.objetos.get(&v.name) else {
                f.color[i] = Fase::cor(None);
                f.label[i] = format!("{} · {}", v.name, fase_texto(None));
                f.anim_clip[i] = -1;
                f.anim_fase[i] = 0.0;
                continue;
            };
            f.color[i] = Fase::cor(o.fase);
            let (clip, fase) = self.anim_real(i, o.fase, o.estado.as_deref(), relogio);
            f.anim_clip[i] = clip;
            f.anim_fase[i] = fase;
            let content = o.conteudo.map_or(0, |c| c.max(0.0).round() as usize);
            let places = self.real_places(v, content);
            for (k, p) in places.iter().enumerate() {
                f.item_id
                    .push(ITEM_ID_BASE + i as i64 * ITEMS_PER_BLOCK + k as i64);
                f.item_position.push(layout_to_godot(*p));
                f.item_yaw.push(0.0);
                f.item_scale.push(1.0);
                f.item_color.push(item_color);
                f.item_modelo.push(-1);
                f.item_carrier.push(-1);
                f.item_stack.push(0);
                f.item_ancora_bloco.push(-1);
                f.item_ancora_ponto.push(-1);
            }
            let name = match o.fase {
                Some(_) => format!("{} · {}", v.name, fase_texto(o.fase)),
                None => v.name.clone(),
            };
            let received = (v.kind == "Sink").then(|| o.entradas.max(0.0) as usize);
            f.label[i] = style::label_text(&name, content, content - places.len(), received);
        }
        f
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::espelho::Fonte;
    use std::path::PathBuf;

    fn example() -> (Playback, Mensagem) {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/gemeo");
        let mut model = utsim_model::Model::load(dir.join("linha.ron")).unwrap();
        model.run.stop_time = 50.0;
        model.run.warmup = 0.0;
        let replay = model.replay(0).unwrap();
        let pb = Playback::new(&replay, Some(&model), Some(&dir), false);
        let m = Fonte::Arquivo(dir.join("espelho-exemplo.json"))
            .ler()
            .unwrap();
        (pb, m)
    }

    #[test]
    fn the_real_frame_colours_counts_and_places_from_the_mirror() {
        utsim_idiomas::definir_nesta_thread(Some(utsim_idiomas::Idioma::PtBr));
        let (pb, mut m) = example();
        let at = |name: &str| pb.blocks.iter().position(|b| b.name == name).unwrap();
        let f = pb.frame_real(&m, 0.0);
        assert_eq!(f.time, 1200.0);
        let maq = at("maquina");
        assert_eq!(f.color[maq], Fase::cor(Some(Fase::Operando)));
        assert!(
            f.label[maq].starts_with("maquina · operando"),
            "{}",
            f.label[maq]
        );
        // The queue's five items rest on it, as the scene lays them.
        let fila = at("fila");
        assert!(f.label[fila].contains("(5)"), "{}", f.label[fila]);
        let ids = |b: usize| {
            f.item_id
                .iter()
                .filter(|&&id| (id - ITEM_ID_BASE) / ITEMS_PER_BLOCK == b as i64)
                .count()
        };
        assert_eq!(ids(fila), 5);
        assert_eq!(ids(maq), 1);
        assert_eq!(f.item_position.len(), f.item_id.len());
        // The sink is not read by the twin: neutral, "sem leitura".
        let saida = at("saida");
        assert_eq!(f.color[saida], Fase::cor(None));
        assert!(
            f.label[saida].ends_with("sem leitura"),
            "{}",
            f.label[saida]
        );

        // A failure turns the machine red; a full queue says what does not fit.
        m.objetos.get_mut("maquina").unwrap().fase = Some(Fase::Falha);
        m.objetos.get_mut("fila").unwrap().conteudo = Some(500.0);
        let f = pb.frame_real(&m, 0.0);
        assert_eq!(f.color[maq], Fase::cor(Some(Fase::Falha)));
        assert!(f.label[maq].contains("falha"), "{}", f.label[maq]);
        assert!(f.label[fila].contains('+'), "{}", f.label[fila]);
        utsim_idiomas::definir_nesta_thread(None);
    }

    #[test]
    fn comparing_keeps_the_playback_and_says_where_the_plant_differs() {
        utsim_idiomas::definir_nesta_thread(Some(utsim_idiomas::Idioma::PtBr));
        let (pb, mut m) = example();
        let at = |name: &str| pb.blocks.iter().position(|b| b.name == name).unwrap();
        let (maq, fila) = (at("maquina"), at("fila"));
        let t = 30.0;
        let sim = pb.frame(t);
        // The plant as the model is at `t`: nothing to say.
        let b = pb.blocks[maq].b;
        let modelo = fase_simulada(pb.scene.timeline.block_state(b, t));
        m.objetos.get_mut("maquina").unwrap().fase = Some(modelo);
        let conteudo = pb.scene.timeline.block_content(pb.blocks[fila].b, t);
        m.objetos.get_mut("fila").unwrap().conteudo = Some(conteudo as f64);
        let c = pb.frame_comparar(t, &m);
        assert_eq!(c.frame.label, sim.label);
        assert_eq!(c.frame.item_id, sim.item_id);
        assert!(c.lido[maq] && !c.lido[fila]);
        assert_eq!(c.cor_real[maq], Fase::cor(Some(modelo)));
        // A failure and a longer queue in the plant.
        m.objetos.get_mut("maquina").unwrap().fase = Some(Fase::Falha);
        m.objetos.get_mut("fila").unwrap().conteudo = Some(conteudo as f64 + 7.0);
        let c = pb.frame_comparar(t, &m);
        assert_eq!(c.cor_real[maq], Fase::cor(Some(Fase::Falha)));
        assert_eq!(c.frame.color[maq], sim.color[maq]);
        assert!(
            c.frame.label[maq].contains(&format!(
                "real: falha · modelo: {}",
                fase_texto(Some(modelo))
            )),
            "{}",
            c.frame.label[maq]
        );
        assert!(
            c.frame.label[fila].ends_with(&format!("real: {}", conteudo + 7)),
            "{}",
            c.frame.label[fila]
        );
        utsim_idiomas::definir_nesta_thread(None);
    }
}
