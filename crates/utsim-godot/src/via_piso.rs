//! O piso pintado das vias de empilhadeira (as arestas da rede de caminhos), sem tipos do
//! Godot: as duas faixas de delimitação e as setas de mão única, pelas mesmas contas e cores
//! dos corredores (`utsim_nav::aisles::floor_marks`), seguindo as curvas.
//!
//! A faixa de uma via não entra na pista de outra: nos encontros e cruzamentos o chão fica
//! aberto. A pintura é só desenho, nunca lida pela simulação.

use utsim_model::{Aisle, AisleKind, MarkShape, Model, Pattern, Profile};

use crate::via_edit::VIA_WIDTH;

/// Passo com que a faixa é cortada perto de outra via (m).
const STEP: f64 = 0.2;
/// Distância entre as setas de mão única (m).
const ARROWS: f64 = 5.0;
/// Acima desta altura (m) o trecho não está no chão e não é pintado.
const ON_FLOOR: f64 = 0.05;

type Pt = [f64; 2];

struct Lane {
    name: String,
    two_way: bool,
    line: Vec<Pt>,
    lo: Pt,
    hi: Pt,
}

fn point_segment(p: Pt, a: Pt, b: Pt) -> f64 {
    let d = [b[0] - a[0], b[1] - a[1]];
    let len2 = d[0] * d[0] + d[1] * d[1];
    let t = if len2 > 0.0 {
        (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (p[0] - a[0] - d[0] * t).hypot(p[1] - a[1] - d[1] * t)
}

impl Lane {
    /// `margin` metres around the box of the lane.
    fn near(&self, lo: Pt, hi: Pt, margin: f64) -> bool {
        (0..2).all(|k| lo[k] <= self.hi[k] + margin && hi[k] >= self.lo[k] - margin)
    }

    fn distance(&self, p: Pt) -> f64 {
        self.line
            .windows(2)
            .map(|w| point_segment(p, w[0], w[1]))
            .fold(f64::INFINITY, f64::min)
    }
}

fn bounds(points: &[Pt]) -> (Pt, Pt) {
    points
        .iter()
        .fold(([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]), |(l, h), p| {
            (
                [l[0].min(p[0]), l[1].min(p[1])],
                [h[0].max(p[0]), h[1].max(p[1])],
            )
        })
}

/// As pistas no chão: cada via com a linha realmente percorrida, partida onde sobe.
fn lanes(model: &Model) -> Vec<Lane> {
    let Some(net) = &model.network else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for e in &net.edges {
        let Some(line) = net.edge_line(e) else {
            continue;
        };
        for run in line.split(|p| p[2].abs() > ON_FLOOR) {
            let mut pts: Vec<Pt> = run.iter().map(|p| [p[0], p[1]]).collect();
            pts.dedup();
            if pts.len() < 2 || !pts.iter().flatten().all(|v| v.is_finite()) {
                continue;
            }
            let (lo, hi) = bounds(&pts);
            out.push(Lane {
                name: crate::via_edit::via_name(&e.from, &e.to),
                two_way: e.two_way,
                line: pts,
                lo,
                hi,
            });
        }
    }
    out
}

/// Os pontos de `line` com os trechos partidos de `STEP` em `STEP`.
fn fine(line: &[Pt]) -> Vec<Pt> {
    let mut out = vec![line[0]];
    for w in line.windows(2) {
        let (a, b) = (w[0], w[1]);
        let n = ((b[0] - a[0]).hypot(b[1] - a[1]) / STEP).ceil().max(1.0) as usize;
        out.extend((1..=n).map(|k| {
            let t = k as f64 / n as f64;
            [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
        }));
    }
    out
}

/// As faixas e as setas de todas as vias do modelo.
pub fn marks(model: &Model) -> Vec<MarkShape> {
    let lanes = lanes(model);
    if lanes.is_empty() {
        return Vec::new();
    }
    let marking = model.marking();
    let mut spec = marking.profile.spec();
    spec.arrow_spacing = ARROWS;
    let profile = Profile::Custom(spec);
    let clear = VIA_WIDTH / 2.0 - marking.line_width.max(0.0);
    let mut out = Vec::new();
    for (i, lane) in lanes.iter().enumerate() {
        let others: Vec<&Lane> = lanes
            .iter()
            .enumerate()
            .filter(|(j, o)| *j != i && o.near(lane.lo, lane.hi, VIA_WIDTH))
            .map(|(_, o)| o)
            .collect();
        let path = Aisle {
            name: lane.name.clone(),
            kind: AisleKind::Forklift,
            points: if others.is_empty() {
                lane.line.clone()
            } else {
                fine(&lane.line)
            },
            width: VIA_WIDTH,
            two_way: lane.two_way,
            secondary: false,
            profile: Some(profile.clone()),
            heights: Vec::new(),
            radii: Vec::new(),
            stair: false,
        };
        let shapes = utsim_nav::floor_marks(&[path], &Default::default(), &marking);
        out.extend(shapes.into_iter().filter(|m| {
            let n = m.polygon.len() as f64;
            let c = m
                .polygon
                .iter()
                .fold([0.0; 2], |c, p| [c[0] + p[0] / n, c[1] + p[1] / n]);
            match m.pattern {
                Pattern::Continuous => others.iter().all(|o| o.distance(c) >= clear),
                // Two one-way edges over the same line: arrows both ways say nothing.
                _ => !others.iter().any(|o| {
                    let (a, b) = (lane.line[0], lane.line[lane.line.len() - 1]);
                    o.line[0] == b && o.line[o.line.len() - 1] == a && o.distance(c) < STEP
                }),
            }
        }));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::Editor;

    fn count(m: &[MarkShape], p: Pattern) -> usize {
        m.iter().filter(|s| s.pattern == p).count()
    }

    #[test]
    fn a_curved_via_is_painted_along_its_curve() {
        let mut e = Editor::new("t");
        e.add_via(
            &[[0.0; 3], [10.0, 0.0, 0.0], [10.0, 10.0, 0.0]],
            &[0.0, 4.0, 0.0],
            false,
        )
        .unwrap();
        let m = marks(e.model());
        assert!(count(&m, Pattern::Arrow) >= 3, "one-way: arrows");
        // No stripe reaches the corner the curve cuts, and all of them stay at the side.
        let lane = &lanes(e.model())[0];
        for s in m.iter().filter(|s| s.pattern == Pattern::Continuous) {
            for p in &s.polygon {
                let d = lane.distance(*p);
                assert!((1.1..1.3).contains(&d), "{p:?} at {d}");
            }
        }
    }

    #[test]
    fn a_two_way_via_has_no_arrows_and_a_meeting_is_left_open() {
        let mut e = Editor::new("t");
        e.add_via(&[[0.0; 3], [20.0, 0.0, 0.0]], &[], true).unwrap();
        let alone = marks(e.model());
        assert_eq!(count(&alone, Pattern::Arrow), 0);
        assert_eq!(count(&alone, Pattern::Continuous), 2);
        e.add_via(&[[10.0, 0.0, 0.0], [10.0, 9.0, 0.0]], &[], true)
            .unwrap();
        let clear = VIA_WIDTH / 2.0 - e.model().marking().line_width;
        for s in marks(e.model()) {
            let c = [0, 1].map(|k| s.polygon.iter().map(|p| p[k]).sum::<f64>() / 4.0);
            let on_first = point_segment(c, [0.0, 0.0], [20.0, 0.0]) < clear;
            let on_second = point_segment(c, [10.0, 0.0], [10.0, 9.0]) < clear;
            assert!(!on_first && !on_second, "{c:?}");
        }
    }

    #[test]
    fn a_raised_via_and_a_model_without_network_paint_nothing() {
        let mut e = Editor::new("t");
        assert!(marks(e.model()).is_empty());
        e.add_via(&[[0.0, 0.0, 3.0], [20.0, 0.0, 3.0]], &[], true)
            .unwrap();
        assert!(marks(e.model()).is_empty());
    }
}
