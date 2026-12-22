//! Esteiras e caminhos desenhados por nós no Editar, como se desenham ruas, sem tipos do
//! Godot: o encaixe de cada clique, a prévia do trecho (comprimento e inclinação), as
//! linhas que a cena desenha e as edições, cada uma um `utsim_edit::Command` (ou um
//! `Batch`, um passo de desfazer).
//!
//! Quatro ferramentas: a esteira simples, a esteira com canaletas, o caminho no piso e a via
//! de empilhadeira (um trecho da rede de caminhos, [`crate::via_edit`]). As duas esteiras viram uma `Conveyor` com `route` (nós relativos à posição dela); o
//! caminho vira um corredor de pedestres com `heights` e `radii` (a rede de corredores
//! passa a segui-lo).
//!
//! Tudo aqui está em coordenadas do modelo (metros, `z` para cima); a classe converte
//! para o Godot.

use crate::texto::{fx, tx, vx};
use utsim_edit::Command;
use utsim_model::trajeto::{self as tr, BeltDrive, BeltRoute, BeltStyle};
use utsim_model::{Aisle, AisleKind, Model, ObjectKind, PathNode};

use crate::document::{Editor, snap_to};
use crate::via_edit::{VIA_MAX_GRADE, VIA_MIN_RADIUS, all_paths, is_via, not_for_via, path_of};

/// Ids da biblioteca das quatro ferramentas.
pub const BELT_SIMPLE: &str = "EsteiraDesenhada";
pub const BELT_CHANNELED: &str = "EsteiraCanaletas";
pub const FLOOR_PATH: &str = "CaminhoPiso";
/// A via de empilhadeira: um trecho da rede de caminhos ([`crate::via_edit`]).
pub const VIA: &str = "ViaEmpilhadeira";
pub const IDS: [&str; 4] = [BELT_SIMPLE, BELT_CHANNELED, FLOOR_PATH, VIA];

/// Altura padrão da superfície de uma esteira nova (m): a de uma bancada.
pub const BELT_HEIGHT: f64 = 0.8;
/// Largura padrão de um caminho novo (m): a passagem principal de pedestres.
pub const PATH_WIDTH: f64 = 1.2;
/// Distância mínima (m) de uma junção em T às pontas da esteira atravessada.
pub const T_GAP: f64 = 0.3;
/// Raio pedido ao curvar um trecho pela alça do meio: reduzido ao maior que cabe.
pub const BEND_RADIUS: f64 = 1000.0;
/// Comprimento em planta de uma rampa de pedestre por metro de altura (1:12, 8,33 %).
pub const RAMP_RUN: f64 = 12.0;
/// Passo do encaixe de ângulo (graus).
pub const ANGLE_STEP: f64 = 15.0;

/// A ferramenta de uma entrada da biblioteca, se for uma das quatro.
pub fn tool_of(id: &str) -> Option<&'static str> {
    IDS.into_iter().find(|t| *t == id)
}

pub fn style_of(tool: &str) -> BeltStyle {
    if tool == BELT_CHANNELED {
        BeltStyle::Channeled
    } else {
        BeltStyle::Simple
    }
}

pub fn style_name(s: BeltStyle) -> &'static str {
    match s {
        BeltStyle::Simple => "simples",
        BeltStyle::Channeled => "canaletas",
    }
}

pub fn drive_name(d: BeltDrive) -> &'static str {
    match d {
        BeltDrive::Powered => "motorizada",
        BeltDrive::Gravity => "gravidade",
        BeltDrive::Chute => "calha",
    }
}

/// No que um clique encaixou.
#[derive(Clone, Debug, PartialEq)]
pub struct Snap {
    pub at: [f64; 3],
    /// `porta` (ponta de esteira ou objeto), `no` (nó de trajeto), `caminho` (ponto ou
    /// linha de corredor), `angulo`, `grade` ou `livre`.
    pub what: &'static str,
    /// O objeto da porta (para ligar a esteira nova a ele).
    pub object: Option<String>,
    /// Ponta de saída (`true`) ou de entrada de uma esteira; `None` para os demais.
    pub output: Option<bool>,
}

/// Até quantos metros duas pontas contam como a mesma, para juntar trajetos.
pub const JOIN_TOL: f64 = 0.05;

/// Raio mínimo de curva de uma esteira desenhada (m): abaixo dele, o painel e a leitura
/// avisam. É também o raio de desenho de partida.
pub const BELT_MIN_RADIUS: f64 = 0.8;
/// Raio mínimo de curva de um caminho no piso (m).
pub const PATH_MIN_RADIUS: f64 = 0.5;
/// Abaixo desta virada (graus), o nó não faz curva.
const TURN_DEG: f64 = 1.0;

/// O raio mínimo de curva da ferramenta `tool`.
pub fn min_radius(tool: &str) -> f64 {
    match tool {
        FLOOR_PATH => PATH_MIN_RADIUS,
        VIA => VIA_MIN_RADIUS,
        _ => BELT_MIN_RADIUS,
    }
}

/// Quanto o trajeto vira no nó `i` (graus, em planta); 0 nas pontas.
fn turn_deg(nodes: &[PathNode], i: usize) -> f64 {
    if i == 0 || i + 1 >= nodes.len() {
        return 0.0;
    }
    let (a, b, c) = (nodes[i - 1].at, nodes[i].at, nodes[i + 1].at);
    let (u, v) = ([b[0] - a[0], b[1] - a[1]], [c[0] - b[0], c[1] - b[1]]);
    if u[0].hypot(u[1]) < 1e-9 || v[0].hypot(v[1]) < 1e-9 {
        return 0.0;
    }
    (u[0] * v[1] - u[1] * v[0])
        .atan2(u[0] * v[0] + u[1] * v[1])
        .abs()
        .to_degrees()
}

/// O raio que o nó `i` usa: o pedido, reduzido quando não cabe; 0 na quina viva.
fn used_radius(nodes: &[PathNode], i: usize) -> f64 {
    utsim_nav::path3d::fillet(nodes, i).map_or(0.0, |f| f.radius)
}

/// O maior raio que cabe no nó `i` (o arco não passa da metade de nenhum dos dois
/// trechos); 0 onde não há curva possível.
pub fn fitting_radius(nodes: &[PathNode], i: usize) -> f64 {
    if i == 0 || i + 1 >= nodes.len() {
        return 0.0;
    }
    let mut big = nodes.to_vec();
    big[i].radius = Some(1e9);
    used_radius(&big, i)
}

/// Os nós do meio onde o trajeto vira numa curva mais fechada que `min` (a quina viva
/// também): `(índice, raio usado)`.
pub fn tight_corners(nodes: &[PathNode], min: f64) -> Vec<(usize, f64)> {
    (1..nodes.len().saturating_sub(1))
        .filter(|&i| turn_deg(nodes, i) > TURN_DEG)
        .map(|i| (i, used_radius(nodes, i)))
        .filter(|(_, r)| *r < min - 1e-6)
        .collect()
}

pub(crate) fn d2(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

fn abs_nodes(origin: [f64; 3], r: &BeltRoute) -> Vec<[f64; 3]> {
    r.nodes
        .iter()
        .map(|n| {
            [
                n.at[0] + origin[0],
                n.at[1] + origin[1],
                n.at[2] + origin[2],
            ]
        })
        .collect()
}

/// Encaixe de um ponto do piso `p` (em planta; `z` é a altura que a ferramenta quer):
/// 1. porta: a ponta de uma esteira (na altura dela) ou o centro de um objeto fixo, a
///    menos de `radius`;
/// 2. nó de outro trajeto ou ponto de corredor, a menos de `radius` (com a altura dele);
/// 3. com `prev`, o ângulo em passos de [`ANGLE_STEP`] e o comprimento no passo da grade;
/// 4. a grade.
///
/// `skip` é a esteira que se edita (não encaixa nela mesma); vários nomes vão separados por
/// quebra de linha (as pontas presas que andam junto com o nó arrastado, [`skipped`]).
pub fn snap(
    model: &Model,
    p: [f64; 3],
    step: f64,
    radius: f64,
    prev: Option<[f64; 3]>,
    skip: Option<&str>,
) -> Snap {
    snap_along(model, p, step, radius, prev, None, skip)
}

/// `name` está na lista `skip` de [`snap`] (nomes separados por quebra de linha).
pub fn skipped(skip: Option<&str>, name: &str) -> bool {
    skip.is_some_and(|s| s.split('\n').any(|k| k == name))
}

/// Até quantos graus da direção do trecho anterior o próximo nó segue reto
/// ([`snap_along`]).
pub const TANGENT_DEG: f64 = 6.0;

/// [`snap`] com a direção do trecho anterior (`tangent`, em planta): perto dela, o nó
/// segue na mesma direção, sem quebrar a linha (o trecho continua a curva ou a reta que
/// chega), antes do encaixe de 15°.
pub fn snap_along(
    model: &Model,
    p: [f64; 3],
    step: f64,
    radius: f64,
    prev: Option<[f64; 3]>,
    tangent: Option<[f64; 2]>,
    skip: Option<&str>,
) -> Snap {
    let mut best: Option<(f64, Snap)> = None;
    let offer = |d: f64, s: Snap, best: &mut Option<(f64, Snap)>| {
        if d < radius && best.as_ref().is_none_or(|(bd, _)| d < *bd) {
            *best = Some((d, s));
        }
    };
    for (name, i, e) in model.belt_ends() {
        if skipped(skip, &name) {
            continue;
        }
        for (end, output) in [(i, false), (e, true)] {
            offer(
                d2(p, end),
                Snap {
                    at: end,
                    what: "porta",
                    object: Some(name.clone()),
                    output: Some(output),
                },
                &mut best,
            );
        }
    }
    // The faces of the fixed objects: the middle of each side of the area it takes on the
    // floor, so a belt ends at the face of the machine and not inside it.
    let bodies = model.nav_bodies();
    for b in bodies
        .iter()
        .filter(|b| !matches!(b.shape, utsim_nav::Shape::Conveyor { .. }))
    {
        let poly = b.polygon();
        for k in 0..poly.len() {
            let (a, c) = (poly[k], poly[(k + 1) % poly.len()]);
            let mid = [(a[0] + c[0]) / 2.0, (a[1] + c[1]) / 2.0, p[2]];
            offer(
                d2(p, mid),
                Snap {
                    at: mid,
                    what: "porta",
                    object: Some(b.name.clone()),
                    output: None,
                },
                &mut best,
            );
        }
    }
    for o in model.objects.iter().filter(|o| {
        !matches!(
            o.kind,
            ObjectKind::Conveyor { .. }
                | ObjectKind::Transporter { .. }
                | ObjectKind::Dispatcher { .. }
        )
    }) {
        offer(
            d2(p, o.position),
            Snap {
                at: [o.position[0], o.position[1], p[2]],
                what: "porta",
                object: Some(o.name.clone()),
                output: None,
            },
            &mut best,
        );
    }
    if let Some((_, s)) = best {
        return s;
    }
    for o in &model.objects {
        if skipped(skip, &o.name) {
            continue;
        }
        if let Some(r) = tr::valid_route(&o.kind) {
            let nodes = abs_nodes(o.position, r);
            let last = nodes.len().saturating_sub(1);
            for (k, n) in nodes.into_iter().enumerate() {
                // A middle node names its belt: a belt that starts or ends there is a
                // divert or a merge, as on its line ([`Editor::add_belt_joined`]).
                let inner = k > 0 && k < last;
                offer(
                    d2(p, n),
                    Snap {
                        at: n,
                        what: "no",
                        object: inner.then(|| o.name.clone()),
                        output: None,
                    },
                    &mut best,
                );
            }
        }
    }
    for a in all_paths(model).filter(|a| !skipped(skip, &a.name)) {
        for (k, q) in a.points.iter().enumerate() {
            let z = a.heights.get(k).copied().unwrap_or(0.0);
            offer(
                d2(p, [q[0], q[1], 0.0]),
                Snap {
                    at: [q[0], q[1], z],
                    what: "caminho",
                    object: None,
                    output: None,
                },
                &mut best,
            );
        }
    }
    if let Some((_, s)) = best {
        return s;
    }
    // On the line of a drawn belt, away from its ends: a T joint (merge or divert).
    for (name, origin, route) in drawn(model) {
        if skipped(skip, name) {
            continue;
        }
        let line = route.line(origin);
        let (first, last) = (line[0], line[line.len() - 1]);
        for w in line.windows(2) {
            let (u, v) = (w[0], w[1]);
            let (dx, dy) = (v[0] - u[0], v[1] - u[1]);
            let len2 = dx * dx + dy * dy;
            if len2 <= 0.0 {
                continue;
            }
            let t = (((p[0] - u[0]) * dx + (p[1] - u[1]) * dy) / len2).clamp(0.0, 1.0);
            let q = [u[0] + dx * t, u[1] + dy * t, u[2] + (v[2] - u[2]) * t];
            if d2(q, first) < T_GAP || d2(q, last) < T_GAP {
                continue;
            }
            offer(
                d2(p, q),
                Snap {
                    at: q,
                    what: "linha",
                    object: Some(name.to_string()),
                    output: None,
                },
                &mut best,
            );
        }
    }
    // On the line of a floor path: a T-junction (the aisle network joins there).
    for a in all_paths(model).filter(|a| !skipped(skip, &a.name)) {
        let line = a.centerline();
        for w in line.windows(2) {
            let (u, v) = (w[0], w[1]);
            let (dx, dy) = (v[0] - u[0], v[1] - u[1]);
            let len2 = dx * dx + dy * dy;
            if len2 <= 0.0 {
                continue;
            }
            let t = (((p[0] - u[0]) * dx + (p[1] - u[1]) * dy) / len2).clamp(0.0, 1.0);
            let q = [u[0] + dx * t, u[1] + dy * t, u[2] + (v[2] - u[2]) * t];
            offer(
                d2(p, q),
                Snap {
                    at: q,
                    what: "caminho",
                    object: None,
                    output: None,
                },
                &mut best,
            );
        }
    }
    if let Some((_, s)) = best {
        return s;
    }
    if let (Some(q), Some(t)) = (prev, tangent) {
        let tl = (t[0] * t[0] + t[1] * t[1]).sqrt();
        let (dx, dy) = (p[0] - q[0], p[1] - q[1]);
        let len = (dx * dx + dy * dy).sqrt();
        if tl > 1e-9 && len > 1e-9 {
            let u = [t[0] / tl, t[1] / tl];
            let along = dx * u[0] + dy * u[1];
            let cos = (along / len).clamp(-1.0, 1.0);
            if along > 0.0 && cos.acos().to_degrees() < TANGENT_DEG {
                let l = if step > 0.0 {
                    snap_to(along, step).max(step)
                } else {
                    along
                };
                return Snap {
                    at: [q[0] + u[0] * l, q[1] + u[1] * l, p[2]],
                    what: "tangente",
                    object: None,
                    output: None,
                };
            }
        }
    }
    if let Some(q) = prev {
        let (dx, dy) = (p[0] - q[0], p[1] - q[1]);
        let len = (dx * dx + dy * dy).sqrt();
        if len > 1e-9 {
            let ang = dy.atan2(dx).to_degrees();
            let snapped = (ang / ANGLE_STEP).round() * ANGLE_STEP;
            // Only when the pointer is near the angle (a third of a step either way).
            if (ang - snapped).abs() < ANGLE_STEP / 3.0 {
                let l = if step > 0.0 {
                    snap_to(len, step).max(step)
                } else {
                    len
                };
                let r = snapped.to_radians();
                return Snap {
                    at: [q[0] + l * r.cos(), q[1] + l * r.sin(), p[2]],
                    what: "angulo",
                    object: None,
                    output: None,
                };
            }
        }
    }
    if step > 0.0 {
        return Snap {
            at: [snap_to(p[0], step), snap_to(p[1], step), p[2]],
            what: "grade",
            object: None,
            output: None,
        };
    }
    Snap {
        at: p,
        what: "livre",
        object: None,
        output: None,
    }
}

/// O que se mostra ao desenhar um trecho de `a` a `b`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Preview {
    /// Comprimento 3D do trecho (m).
    pub length: f64,
    /// Comprimento em planta (m).
    pub run: f64,
    /// Inclinação em % e em graus (com sinal: subindo é positivo).
    pub percent: f64,
    pub degrees: f64,
    /// Passa do limite da ferramenta.
    pub too_steep: bool,
}

/// Inclinação máxima da ferramenta (graus): a do tipo de esteira; num caminho, a de uma
/// rampa de pedestres (8,33 %, 1:12); numa via, 10 %.
pub fn max_slope(tool: &str) -> f64 {
    match tool {
        FLOOR_PATH => (1.0f64 / 12.0).atan().to_degrees(),
        VIA => VIA_MAX_GRADE.atan().to_degrees(),
        _ => style_of(tool).max_slope(),
    }
}

pub fn preview(tool: &str, a: [f64; 3], b: [f64; 3]) -> Preview {
    let run = d2(a, b);
    let rise = b[2] - a[2];
    let length = (run * run + rise * rise).sqrt();
    let grade = if run > 1e-9 { rise / run } else { 0.0 };
    let degrees = grade.atan().to_degrees();
    Preview {
        length,
        run,
        percent: grade * 100.0,
        degrees,
        too_steep: degrees.abs() > max_slope(tool) + 1e-9,
    }
}

/// Comprimento total (3D, com as curvas) de um trajeto ainda em desenho.
pub fn draft_length(points: &[[f64; 3]], radii: &[f64]) -> f64 {
    tr::path_length(&nodes_of(points, radii, [0.0; 3]))
}

fn nodes_of(points: &[[f64; 3]], radii: &[f64], origin: [f64; 3]) -> Vec<PathNode> {
    points
        .iter()
        .enumerate()
        .map(|(i, p)| PathNode {
            at: [p[0] - origin[0], p[1] - origin[1], p[2] - origin[2]],
            radius: radii.get(i).copied().filter(|r| *r > 0.0),
        })
        .collect()
}

/// Uma esteira desenhada como a cena e o painel a mostram.
#[derive(Clone, Debug, PartialEq)]
pub struct RouteRow {
    pub name: String,
    pub style: BeltStyle,
    pub drive: BeltDrive,
    /// Nós absolutos e raios (0: quina viva).
    pub nodes: Vec<[f64; 3]>,
    pub radii: Vec<f64>,
    /// A linha real (curvas amostradas), absoluta.
    pub line: Vec<[f64; 3]>,
    pub width: f64,
    pub length: f64,
    /// Maior inclinação (graus) e o limite.
    pub max_degrees: f64,
    pub limit: f64,
    /// Velocidade equivalente (m/s) e tempo de passagem (s).
    pub speed: f64,
    pub transit: f64,
    /// Itens que cabem (comprimento ÷ item).
    pub capacity: usize,
    /// Para onde a esteira entrega, na ordem das portas: com duas ou mais, é um desvio.
    pub outputs: Vec<String>,
    /// Quantas conexões entram nela: com duas ou mais, é uma junção.
    pub inputs: usize,
    /// A regra de saída (`FirstAvailable`, `RoundRobin`, `Random`, `Weighted`...) e os
    /// pesos dela (vazios fora de `Weighted`).
    pub rule: &'static str,
    pub weights: Vec<f64>,
    /// A velocidade da esteira (a do campo; `speed` é a equivalente do trajeto).
    pub belt_speed: f64,
    /// Por trecho (entre os nós `i` e `i + 1`): o tempo de passagem (s), de nó a nó.
    pub segment_transit: Vec<f64>,
    /// Os nós com curva mais fechada que [`BELT_MIN_RADIUS`] e o raio que usam.
    pub tight: Vec<(usize, f64)>,
}

/// As esteiras desenhadas sem o resto da linha do painel (nome, posição e trajeto): o
/// encaixe e a busca de nós e trechos rodam a cada movimento do cursor e só precisam disso.
fn drawn(model: &Model) -> impl Iterator<Item = (&str, [f64; 3], &BeltRoute)> {
    model
        .objects
        .iter()
        .filter_map(|o| Some((o.name.as_str(), o.position, tr::valid_route(&o.kind)?)))
}

pub fn routes(model: &Model) -> Vec<RouteRow> {
    model
        .objects
        .iter()
        .filter_map(|o| {
            let r = tr::valid_route(&o.kind)?;
            let ObjectKind::Conveyor {
                speed, item_length, ..
            } = &o.kind
            else {
                return None;
            };
            let outputs: Vec<String> = model
                .connections
                .iter()
                .filter(|(a, _)| *a == o.name)
                .map(|(_, b)| b.clone())
                .collect();
            let inputs = model
                .connections
                .iter()
                .filter(|(_, b)| *b == o.name)
                .count();
            let weights = match &o.output {
                utsim_core::OutputRule::Weighted(w) => w.clone(),
                _ => Vec::new(),
            };
            let line = r.line(o.position);
            let length = r.length();
            let v = r.speed(*speed);
            let mut piece = r.clone();
            let segment_transit = r
                .nodes
                .windows(2)
                .map(|w| {
                    piece.nodes = w
                        .iter()
                        .map(|n| PathNode {
                            at: n.at,
                            radius: None,
                        })
                        .collect();
                    let (l, sv) = (piece.length(), piece.speed(*speed));
                    if sv > 0.0 { l / sv } else { 0.0 }
                })
                .collect();
            Some(RouteRow {
                name: o.name.clone(),
                style: r.style,
                drive: r.drive,
                nodes: abs_nodes(o.position, r),
                radii: r.nodes.iter().map(|n| n.radius.unwrap_or(0.0)).collect(),
                max_degrees: utsim_nav::path3d::degrees(tr::max_grade(&line)),
                line,
                width: r.width(),
                length,
                limit: r.max_slope(),
                speed: v,
                transit: if v > 0.0 { length / v } else { 0.0 },
                capacity: if *item_length > 0.0 {
                    (length / item_length).floor() as usize
                } else {
                    0
                },
                outputs,
                inputs,
                rule: crate::schema::output_id(&o.output),
                weights,
                belt_speed: *speed,
                segment_transit,
                tight: tight_corners(&r.nodes, BELT_MIN_RADIUS),
            })
        })
        .collect()
}

/// Nó de trajeto a menos de `radius` de `p` (em planta): `(esteira ou caminho, índice,
/// é caminho)`; o mais perto.
pub fn node_near(model: &Model, p: [f64; 3], radius: f64) -> Option<(String, usize, bool)> {
    let mut best: Option<(f64, (String, usize, bool))> = None;
    let mut take = |d: f64, v: (String, usize, bool)| {
        if d < radius && best.as_ref().is_none_or(|(bd, _)| d < *bd) {
            best = Some((d, v));
        }
    };
    for (name, origin, r) in drawn(model) {
        for (i, n) in abs_nodes(origin, r).into_iter().enumerate() {
            take(d2(p, n), (name.to_string(), i, false));
        }
    }
    for a in all_paths(model) {
        for (i, q) in a.points.iter().enumerate() {
            take(d2(p, [q[0], q[1], 0.0]), (a.name.clone(), i, true));
        }
    }
    best.map(|(_, v)| v)
}

/// Trecho de trajeto cuja linha passa a menos de `radius` de `p`: `(nome, índice do nó
/// de onde o trecho sai, é caminho)`.
pub fn segment_near(model: &Model, p: [f64; 3], radius: f64) -> Option<(String, usize, bool)> {
    let q = [p[0], p[1]];
    let mut best: Option<(f64, (String, usize, bool))> = None;
    let mut take = |d: f64, v: (String, usize, bool)| {
        if d < radius && best.as_ref().is_none_or(|(bd, _)| d < *bd) {
            best = Some((d, v));
        }
    };
    let seg =
        |a: [f64; 3], b: [f64; 3]| utsim_nav::geom::point_segment(q, [a[0], a[1]], [b[0], b[1]]);
    for (name, origin, r) in drawn(model) {
        for (i, w) in abs_nodes(origin, r).windows(2).enumerate() {
            take(seg(w[0], w[1]), (name.to_string(), i, false));
        }
    }
    for a in all_paths(model) {
        for (i, w) in a.points.windows(2).enumerate() {
            take(
                seg([w[0][0], w[0][1], 0.0], [w[1][0], w[1][1], 0.0]),
                (a.name.clone(), i, true),
            );
        }
    }
    best.map(|(_, v)| v)
}

/// Where a drawn belt stands: the middle of its route (half its length), on the floor,
/// rounded to the millimetre. The nodes are relative to it; the label and the click are
/// there, away from the objects at its ends.
fn middle(points: &[[f64; 3]], radii: &[f64]) -> [f64; 3] {
    let line = tr::sample(&nodes_of(points, radii, [0.0; 3]));
    let half = utsim_nav::path3d::length3(&line) / 2.0;
    let p = utsim_nav::path3d::point_at(&line, half).map_or(points[0], |(p, _)| p);
    [round_mm(p[0]), round_mm(p[1]), 0.0]
}

pub(crate) fn round_mm(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0 + 0.0
}

pub(crate) fn round3(p: [f64; 3]) -> [f64; 3] {
    p.map(round_mm)
}

impl Editor {
    fn route_of(&self, name: &str) -> Result<([f64; 3], BeltRoute), String> {
        let o = self
            .model()
            .objects
            .iter()
            .find(|o| o.name == name)
            .ok_or_else(|| fx("godot-path-edit-nao_existe", &[("name", vx(&name))]))?;
        match &o.kind {
            ObjectKind::Conveyor { route: Some(r), .. } => Ok((o.position, (**r).clone())),
            ObjectKind::Conveyor { .. } => Err(fx(
                "godot-path-edit-e_uma_esteira_reta_sem",
                &[("name", vx(&name))],
            )),
            _ => Err(fx(
                "godot-path-edit-nao_e_uma_esteira",
                &[("name", vx(&name))],
            )),
        }
    }

    fn put_route(&mut self, name: &str, route: BeltRoute) -> Result<(), String> {
        self.apply(Command::SetRoute {
            name: name.to_string(),
            route: Some(Box::new(route)),
        })
    }

    /// Esteira nova pelos `points` (absolutos; ao menos 2 diferentes), com os raios por
    /// nó, do tipo da ferramenta. Fica ligada aos objetos das portas onde começa e acaba
    /// (`from` → esteira → `to`). Um passo de desfazer; devolve o nome.
    pub fn add_belt_route(
        &mut self,
        tool: &str,
        points: &[[f64; 3]],
        radii: &[f64],
        from: Option<&str>,
        to: Option<&str>,
    ) -> Result<String, String> {
        let mut pts: Vec<[f64; 3]> = points.iter().map(|p| round3(*p)).collect();
        pts.dedup();
        if pts.len() < 2 {
            return Err(tx("godot-path-edit-a_esteira_precisa_de_ao").into());
        }
        let origin = middle(&pts, radii);
        let route = BeltRoute {
            nodes: nodes_of(&pts, radii, origin),
            style: style_of(tool),
            drive: BeltDrive::Powered,
            max_slope: None,
            width: None,
        };
        if let Some(p) = tr::problem(&route.nodes, "esteira") {
            return Err(p);
        }
        let base = if tool == BELT_CHANNELED {
            "esteira_canaletas"
        } else {
            "esteira"
        };
        let name = self.doc.unique_name(base);
        let obj = utsim_edit::from_palette("Conveyor", &name, origin)
            .ok_or(tx("godot-path-edit-a_biblioteca_nao_tem_esteira"))?;
        let mut batch = vec![
            Command::Add(Box::new(obj)),
            Command::SetRoute {
                name: name.clone(),
                route: Some(Box::new(route)),
            },
        ];
        if let Some(f) = from.filter(|f| *f != name) {
            batch.push(Command::Connect {
                from: f.to_string(),
                to: name.clone(),
            });
        }
        if let Some(t) = to.filter(|t| *t != name && Some(*t) != from) {
            batch.push(Command::Connect {
                from: name.clone(),
                to: t.to_string(),
            });
        }
        self.apply(Command::Batch(batch))?;
        Ok(name)
    }

    /// Caminho no piso novo (corredor de pedestres) pelos `points`, com alturas (rampas) e
    /// raios. Um passo de desfazer; devolve o nome.
    pub fn add_floor_path(
        &mut self,
        points: &[[f64; 3]],
        radii: &[f64],
        width: f64,
    ) -> Result<String, String> {
        let mut pts: Vec<[f64; 3]> = points.iter().map(|p| round3(*p)).collect();
        pts.dedup();
        if pts.len() < 2 {
            return Err(tx("godot-path-edit-o_caminho_precisa_de_ao").into());
        }
        let name = self.doc.unique_aisle_name();
        let mut aisle = Aisle {
            name: name.clone(),
            kind: AisleKind::Pedestrian,
            points: pts.iter().map(|p| [p[0], p[1]]).collect(),
            width: if width > 0.0 { width } else { PATH_WIDTH },
            two_way: true,
            secondary: false,
            profile: None,
            heights: Vec::new(),
            radii: Vec::new(),
            stair: false,
        };
        for (i, p) in pts.iter().enumerate() {
            aisle.set_height(i, p[2]);
            aisle.set_radius(i, radii.get(i).copied().unwrap_or(0.0));
        }
        if let Some(p) = aisle.problem() {
            return Err(p);
        }
        self.apply(Command::AddAisle(Box::new(aisle)))?;
        Ok(name)
    }

    fn edit_route(
        &mut self,
        name: &str,
        f: impl FnOnce(&mut BeltRoute, [f64; 3]),
    ) -> Result<(), String> {
        let (origin, mut r) = self.route_of(name)?;
        f(&mut r, origin);
        self.put_route(name, r)
    }

    fn edit_path(&mut self, name: &str, f: impl FnOnce(&mut Aisle)) -> Result<(), String> {
        if is_via(self.model(), name) {
            return self.edit_via(name, f);
        }
        let mut a = path_of(self.model(), name).ok_or_else(|| {
            fx(
                "godot-path-edit-nao_existe_o_caminho",
                &[("name", vx(&name))],
            )
        })?;
        f(&mut a);
        self.apply(Command::SetAisle {
            name: name.to_string(),
            aisle: Box::new(a),
        })
    }

    /// Põe o nó `index` em `p` (absoluto: X, Y e altura exatos). Numa ponta, as pontas
    /// presas a ela ([`Editor::linked_ends`]) andam o mesmo tanto, no mesmo passo de
    /// desfazer: a junção não se quebra.
    pub fn set_route_node(
        &mut self,
        name: &str,
        path: bool,
        index: usize,
        p: [f64; 3],
    ) -> Result<(), String> {
        let held = self.linked_ends(name, path, index);
        let Some(old) = self
            .node_abs(name, path, index)
            .filter(|_| !held.is_empty())
        else {
            return self.set_route_node_alone(name, path, index, p);
        };
        let q = round3(p);
        let d = [q[0] - old[0], q[1] - old[1], q[2] - old[2]];
        self.group(|e| {
            e.set_route_node_alone(name, path, index, q)?;
            for (n, pth, i) in &held {
                e.nudge_route_nodes_alone(n, *pth, &[*i], d)?;
            }
            Ok(())
        })
    }

    /// [`Editor::set_route_node`] sem levar as pontas presas (Alt ao arrastar): o nó se
    /// solta dos vizinhos.
    pub fn set_route_node_alone(
        &mut self,
        name: &str,
        path: bool,
        index: usize,
        p: [f64; 3],
    ) -> Result<(), String> {
        let p = round3(p);
        if path {
            return self.edit_path(name, |a| {
                if index < a.points.len() {
                    a.points[index] = [p[0], p[1]];
                    a.set_height(index, p[2]);
                }
            });
        }
        let (_, r) = self.route_of(name)?;
        if index >= r.nodes.len() {
            return Err(fx(
                "godot-path-edit-nao_tem_o_no",
                &[("name", vx(&name)), ("index", vx(&(index + 1)))],
            ));
        }
        self.edit_route(name, |r, o| {
            r.nodes[index].at = [p[0] - o[0], p[1] - o[1], p[2] - o[2]];
        })
    }

    /// Desloca os nós `indices` por `d` (mover vários juntos; o ajuste fino pelo teclado).
    /// As pontas presas às pontas movidas andam junto, no mesmo passo de desfazer.
    pub fn nudge_route_nodes(
        &mut self,
        name: &str,
        path: bool,
        indices: &[usize],
        d: [f64; 3],
    ) -> Result<(), String> {
        let mut held: Vec<(String, bool, usize)> = Vec::new();
        for &i in indices {
            for h in self.linked_ends(name, path, i) {
                if !held.contains(&h) {
                    held.push(h);
                }
            }
        }
        if held.is_empty() {
            return self.nudge_route_nodes_alone(name, path, indices, d);
        }
        self.group(|e| {
            e.nudge_route_nodes_alone(name, path, indices, d)?;
            for (n, pth, i) in &held {
                e.nudge_route_nodes_alone(n, *pth, &[*i], d)?;
            }
            Ok(())
        })
    }

    /// [`Editor::nudge_route_nodes`] sem levar as pontas presas.
    pub fn nudge_route_nodes_alone(
        &mut self,
        name: &str,
        path: bool,
        indices: &[usize],
        d: [f64; 3],
    ) -> Result<(), String> {
        if path {
            return self.edit_path(name, |a| {
                let n = a.points.len();
                for &i in indices.iter().filter(|i| **i < n) {
                    a.points[i] = [
                        round_mm(a.points[i][0] + d[0]),
                        round_mm(a.points[i][1] + d[1]),
                    ];
                    let z = a.heights.get(i).copied().unwrap_or(0.0);
                    a.set_height(i, round_mm(z + d[2]));
                }
            });
        }
        self.edit_route(name, |r, _| {
            let n = r.nodes.len();
            for &i in indices.iter().filter(|i| **i < n) {
                let n = &mut r.nodes[i];
                n.at = round3([n.at[0] + d[0], n.at[1] + d[1], n.at[2] + d[2]]);
            }
        })
    }

    /// Posição absoluta do nó `index` de um trajeto (no caminho, a altura do ponto).
    fn node_abs(&self, name: &str, path: bool, index: usize) -> Option<[f64; 3]> {
        if path {
            let a = path_of(self.model(), name)?;
            let p = a.points.get(index)?;
            return Some([p[0], p[1], a.heights.get(index).copied().unwrap_or(0.0)]);
        }
        let (_, origin, r) = drawn(self.model()).find(|(n, ..)| *n == name)?;
        abs_nodes(origin, r).get(index).copied()
    }

    /// As pontas de outros trajetos presas à ponta `index` de `name` (a primeira ou a
    /// última; num nó do meio, nenhuma): no mesmo lugar em planta, a menos de
    /// [`JOIN_TOL`]. Entre esteiras, só as ligadas a ela, direto ou por outra ponta presa
    /// (num T, as duas metades da esteira dividida e a que chega ou sai ali); a altura pode
    /// ser outra (a queda de uma esteira na seguinte). Entre caminhos, toda ponta no mesmo
    /// lugar (a rede de corredores os junta ali). `(nome, é caminho, índice do nó)`.
    pub fn linked_ends(&self, name: &str, path: bool, index: usize) -> Vec<(String, bool, usize)> {
        let m = self.model();
        let is_end = |n: usize| n >= 2 && (index == 0 || index + 1 == n);
        if path {
            let Some(a) = m.aisles.iter().find(|a| a.name == name) else {
                return Vec::new();
            };
            if !is_end(a.points.len()) {
                return Vec::new();
            }
            let at = [a.points[index][0], a.points[index][1], 0.0];
            let mut out = Vec::new();
            for b in m
                .aisles
                .iter()
                .filter(|b| b.name != name && b.points.len() >= 2)
            {
                let k = b.points.len();
                for i in [0, k - 1] {
                    let q = b.points[i];
                    if d2(at, [q[0], q[1], 0.0]) < JOIN_TOL {
                        out.push((b.name.clone(), true, i));
                    }
                }
            }
            return out;
        }
        let Some((_, origin, r)) = drawn(m).find(|(n, ..)| *n == name) else {
            return Vec::new();
        };
        let nodes = abs_nodes(origin, r);
        if !is_end(nodes.len()) {
            return Vec::new();
        }
        let at = nodes[index];
        let mut near: Vec<(String, usize)> = Vec::new();
        for (other, o, rr) in drawn(m).filter(|(n, ..)| *n != name) {
            let ns = abs_nodes(o, rr);
            if ns.len() < 2 {
                continue;
            }
            for i in [0, ns.len() - 1] {
                if d2(at, ns[i]) < JOIN_TOL {
                    near.push((other.to_string(), i));
                }
            }
        }
        let linked = |a: &str, b: &str| {
            m.connections
                .iter()
                .any(|(f, t)| (f == a && t == b) || (f == b && t == a))
        };
        let mut held: Vec<String> = vec![name.to_string()];
        let mut out: Vec<(String, bool, usize)> = Vec::new();
        loop {
            let before = out.len();
            for (other, i) in &near {
                let taken = out.iter().any(|(n, _, j)| n == other && j == i);
                if !taken && held.iter().any(|h| linked(h, other)) {
                    out.push((other.clone(), false, *i));
                    if !held.contains(other) {
                        held.push(other.clone());
                    }
                }
            }
            if out.len() == before {
                return out;
            }
        }
    }

    /// A regra do desvio da esteira `name` (a regra de saída dela, como nas
    /// Propriedades): `FirstAvailable`, `RoundRobin`, `Random`, `Weighted`...
    pub fn set_divert_rule(&mut self, name: &str, rule: &str) -> Result<(), String> {
        self.set_property(
            name,
            "output",
            &crate::schema::Value::Text(rule.into()),
            &[],
        )
    }

    /// O peso da saída `k` (na ordem das portas) do desvio da esteira `name`: a regra
    /// passa a ser `Weighted`, com um peso por saída (1 nas que não tinham).
    pub fn set_divert_weight(&mut self, name: &str, k: usize, weight: f64) -> Result<(), String> {
        let row = routes(self.model())
            .into_iter()
            .find(|r| r.name == name)
            .ok_or_else(|| {
                fx(
                    "godot-path-edit-nao_e_uma_esteira_desenhada",
                    &[("name", vx(&name))],
                )
            })?;
        let n = row.outputs.len();
        if k >= n {
            return Err(fx(
                "godot-path-edit-nao_tem_a_saida",
                &[("name", vx(&name)), ("k", vx(&(k + 1)))],
            ));
        }
        let mut w = row.weights.clone();
        w.resize(n, 1.0);
        w[k] = if weight.is_finite() {
            weight.max(0.0)
        } else {
            0.0
        };
        self.set_property(
            name,
            "output.weights",
            &crate::schema::Value::Text(crate::ron_text::floats(&w)),
            &[],
        )
    }

    /// O comprimento do trecho entre os nós `index` e `index + 1` (3D, de nó a nó): o nó
    /// `index + 1` anda na direção do trecho, e os nós depois dele vão junto, com as
    /// pontas presas a eles. A inclinação do trecho fica. Um passo de desfazer.
    pub fn set_segment_length(
        &mut self,
        name: &str,
        path: bool,
        index: usize,
        length: f64,
    ) -> Result<(), String> {
        let (Some(u), Some(v)) = (
            self.node_abs(name, path, index),
            self.node_abs(name, path, index + 1),
        ) else {
            return Err(tx("godot-path-edit-nao_ha_trecho_depois_do").into());
        };
        if !(length.is_finite() && length >= 0.01) {
            return Err(tx("godot-path-edit-comprimento_do_trecho_invalido").into());
        }
        let dv = [v[0] - u[0], v[1] - u[1], v[2] - u[2]];
        let now = (dv[0] * dv[0] + dv[1] * dv[1] + dv[2] * dv[2]).sqrt();
        if now < 1e-6 {
            return Err(tx("godot-path-edit-trecho_sem_comprimento").into());
        }
        let k = length / now - 1.0;
        let d = [dv[0] * k, dv[1] * k, dv[2] * k];
        let mut after = Vec::new();
        let mut i = index + 1;
        while self.node_abs(name, path, i).is_some() {
            after.push(i);
            i += 1;
        }
        self.nudge_route_nodes(name, path, &after, d)
    }

    /// A velocidade da esteira desenhada `name` (o campo Velocidade das Propriedades).
    pub fn set_belt_speed(&mut self, name: &str, speed: f64) -> Result<(), String> {
        self.route_of(name)?;
        if !(speed.is_finite() && speed > 0.0) {
            return Err(tx("godot-path-edit-velocidade_invalida").into());
        }
        self.set_property(name, "speed", &crate::schema::Value::Float(speed), &[])
    }

    /// A velocidade só do trecho entre os nós `index` e `index + 1` da esteira `name`:
    /// ela é dividida nas pontas do trecho que são nós do meio, e o pedaço do trecho fica
    /// com a velocidade nova (o motor tem uma velocidade por esteira). Um passo de
    /// desfazer; devolve o nome do pedaço.
    pub fn set_segment_speed(
        &mut self,
        name: &str,
        index: usize,
        speed: f64,
    ) -> Result<String, String> {
        let n = self.route_of(name)?.1.nodes.len();
        if index + 1 >= n {
            return Err(tx("godot-path-edit-nao_ha_trecho_depois_do").into());
        }
        if !(speed.is_finite() && speed > 0.0) {
            return Err(tx("godot-path-edit-velocidade_invalida").into());
        }
        self.group(|e| {
            if index + 2 < n {
                e.split_route(name, index + 1)?;
            }
            let piece = if index > 0 {
                e.split_route(name, index)?
            } else {
                name.to_string()
            };
            e.set_belt_speed(&piece, speed)?;
            Ok(piece)
        })
    }

    /// Move o trajeto inteiro por `d` (m; a altura também). Na esteira, muda só a posição
    /// dela (os nós são relativos); no caminho, todos os pontos.
    pub fn move_route(&mut self, name: &str, path: bool, d: [f64; 3]) -> Result<(), String> {
        if path {
            return self.edit_path(name, |a| {
                for i in 0..a.points.len() {
                    a.points[i] = [
                        round_mm(a.points[i][0] + d[0]),
                        round_mm(a.points[i][1] + d[1]),
                    ];
                    let z = a.heights.get(i).copied().unwrap_or(0.0);
                    a.set_height(i, round_mm((z + d[2]).max(0.0)));
                }
            });
        }
        let pos = self
            .model()
            .objects
            .iter()
            .find(|o| o.name == name)
            .map(|o| o.position)
            .ok_or_else(|| fx("godot-path-edit-nao_existe", &[("name", vx(&name))]))?;
        self.apply(Command::Move {
            name: name.to_string(),
            position: round3([pos[0] + d[0], pos[1] + d[1], pos[2] + d[2]]),
        })
    }

    /// Gira o trajeto inteiro `degrees` (anti-horário, visto de cima) em volta do meio
    /// dele; as alturas e os raios ficam.
    pub fn rotate_route(&mut self, name: &str, path: bool, degrees: f64) -> Result<(), String> {
        let (s, c) = degrees.to_radians().sin_cos();
        let turn = |p: [f64; 2], o: [f64; 2]| {
            let (x, y) = (p[0] - o[0], p[1] - o[1]);
            [
                round_mm(o[0] + c * x - s * y),
                round_mm(o[1] + s * x + c * y),
            ]
        };
        if path {
            return self.edit_path(name, |a| {
                // About the point at half its length, as the editor draws the handles.
                let line = a.centerline();
                let half = utsim_nav::path3d::length3(&line) / 2.0;
                let o = utsim_nav::path3d::point_at(&line, half)
                    .map_or(a.points[0], |(q, _)| [q[0], q[1]]);
                for p in a.points.iter_mut() {
                    *p = turn(*p, o);
                }
            });
        }
        // A belt turns about its own position (the middle of its route).
        self.edit_route(name, |r, _| {
            for n in r.nodes.iter_mut() {
                let q = turn([n.at[0], n.at[1]], [0.0, 0.0]);
                n.at = [q[0], q[1], n.at[2]];
            }
        })
    }

    /// Raio da curva no nó `index` (0: quina viva).
    pub fn set_route_radius(
        &mut self,
        name: &str,
        path: bool,
        index: usize,
        radius: f64,
    ) -> Result<(), String> {
        if !(radius.is_finite() && radius >= 0.0) {
            return Err(tx("godot-path-edit-o_raio_deve_ser_um").into());
        }
        if path {
            return self.edit_path(name, |a| a.set_radius(index, radius));
        }
        self.edit_route(name, |r, _| {
            if let Some(n) = r.nodes.get_mut(index) {
                n.radius = (radius > 0.0).then_some(round_mm(radius));
            }
        })
    }

    /// Arredonda as quinas do trajeto: em cada nó do meio onde ele vira, o raio passa a
    /// ser o maior que cabe, até `radius` (a curva que já é mais aberta fica). Um passo de
    /// desfazer; devolve quantos nós mudaram.
    pub fn round_corners(&mut self, name: &str, path: bool, radius: f64) -> Result<usize, String> {
        if !(radius.is_finite() && radius > 0.0) {
            return Err(tx("godot-path-edit-o_raio_deve_ser_um").into());
        }
        let nodes: Vec<PathNode> = if path {
            path_of(self.model(), name)
                .map(|a| a.nodes())
                .ok_or_else(|| {
                    fx(
                        "godot-path-edit-nao_existe_o_caminho",
                        &[("name", vx(&name))],
                    )
                })?
        } else {
            self.route_of(name)?.1.nodes
        };
        let set: Vec<(usize, f64)> = (1..nodes.len().saturating_sub(1))
            .filter(|&i| turn_deg(&nodes, i) > TURN_DEG)
            .filter_map(|i| {
                let r = round_mm(radius.min(fitting_radius(&nodes, i)));
                (r > used_radius(&nodes, i) + 1e-3).then_some((i, r))
            })
            .collect();
        if set.is_empty() {
            return Ok(0);
        }
        if path {
            self.edit_path(name, |a| {
                for (i, r) in &set {
                    a.set_radius(*i, *r);
                }
            })?;
        } else {
            self.edit_route(name, |r, _| {
                for (i, v) in &set {
                    if let Some(n) = r.nodes.get_mut(*i) {
                        n.radius = Some(*v);
                    }
                }
            })?;
        }
        Ok(set.len())
    }

    /// Curva o trecho que sai do nó `index` (a alça do meio dele arrastada até `p`): um nó
    /// novo em `p` com o maior raio que cabe, para o trajeto fazer uma curva suave no lugar
    /// da reta. Um passo de desfazer.
    pub fn bend(
        &mut self,
        name: &str,
        path: bool,
        index: usize,
        p: [f64; 3],
    ) -> Result<(), String> {
        let p = round3(p);
        let fit = |nodes: &mut Vec<PathNode>, at: usize| {
            nodes[at].radius = Some(BEND_RADIUS);
            let r = utsim_nav::path3d::fillet(nodes, at).map_or(0.0, |f| f.radius);
            nodes[at].radius = (r > 0.0).then_some(round_mm(r));
        };
        if path {
            return self.edit_path(name, |a| {
                let at = (index + 1).min(a.points.len());
                a.insert_point(at, [p[0], p[1]], p[2]);
                let mut nodes = a.nodes();
                fit(&mut nodes, at);
                a.set_radius(at, nodes[at].radius.unwrap_or(0.0));
            });
        }
        self.edit_route(name, |r, o| {
            let at = (index + 1).min(r.nodes.len());
            r.nodes
                .insert(at, PathNode::new([p[0] - o[0], p[1] - o[1], p[2] - o[2]]));
            fit(&mut r.nodes, at);
        })
    }

    /// Um trajeto novo ao lado deste, a `offset` m (positivo: à esquerda do sentido), com
    /// as mesmas alturas e as curvas concêntricas (o raio de dentro diminui, o de fora
    /// aumenta). A esteira nova é do mesmo tipo e não se liga a nada. Devolve o nome.
    pub fn parallel(&mut self, name: &str, path: bool, offset: f64) -> Result<String, String> {
        if !(offset.is_finite() && offset.abs() > 1e-3) {
            return Err(tx("godot-path-edit-a_distancia_do_paralelo_deve").into());
        }
        let (nodes, kind_width): (Vec<PathNode>, Option<(AisleKind, f64)>) = if path {
            let a = path_of(self.model(), name).ok_or_else(|| {
                fx(
                    "godot-path-edit-nao_existe_o_caminho",
                    &[("name", vx(&name))],
                )
            })?;
            (a.nodes(), Some((a.kind, a.width)))
        } else {
            let (o, r) = self.route_of(name)?;
            let abs = abs_nodes(o, &r);
            (
                r.nodes
                    .iter()
                    .zip(abs)
                    .map(|(n, at)| PathNode {
                        at,
                        radius: n.radius,
                    })
                    .collect(),
                None,
            )
        };
        let plan: Vec<[f64; 2]> = nodes.iter().map(|n| [n.at[0], n.at[1]]).collect();
        let moved = utsim_nav::aisles::offset_polyline(&plan, offset);
        let n = nodes.len();
        let mut pts = Vec::with_capacity(n);
        let mut radii = Vec::with_capacity(n);
        for i in 0..n {
            pts.push([moved[i][0], moved[i][1], nodes[i].at[2]]);
            let r = nodes[i].radius.unwrap_or(0.0);
            let turn = if i > 0 && i + 1 < n {
                let (a, b, c) = (plan[i - 1], plan[i], plan[i + 1]);
                let cross = (b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0]);
                cross.signum()
            } else {
                0.0
            };
            // Turning left, the left side is the inside of the curve.
            radii.push(if r > 0.0 {
                (r - offset * turn).max(0.0)
            } else {
                0.0
            });
        }
        if path && is_via(self.model(), name) {
            let two_way = path_of(self.model(), name).is_some_and(|a| a.two_way);
            return self.add_via(&pts, &radii, two_way);
        }
        if let Some((kind, width)) = kind_width {
            let made = self.add_floor_path(&pts, &radii, width)?;
            if kind != AisleKind::Pedestrian {
                let mut a = self
                    .model()
                    .aisles
                    .iter()
                    .find(|a| a.name == made)
                    .cloned()
                    .ok_or(tx("godot-path-edit-o_caminho_novo_sumiu"))?;
                a.kind = kind;
                self.apply(Command::SetAisle {
                    name: made.clone(),
                    aisle: Box::new(a),
                })?;
            }
            return Ok(made);
        }
        let (_, r) = self.route_of(name)?;
        let tool = if r.style == BeltStyle::Channeled {
            BELT_CHANNELED
        } else {
            BELT_SIMPLE
        };
        let made = self.add_belt_route(tool, &pts, &radii, None, None)?;
        // Same drive and width as the original.
        let (_, mut nr) = self.route_of(&made)?;
        nr.drive = r.drive;
        nr.width = r.width;
        nr.max_slope = r.max_slope;
        self.put_route(&made, nr)?;
        Ok(made)
    }

    /// Divide o trecho que sai do nó `index` com um nó novo em `p` (absoluto).
    pub fn insert_route_node(
        &mut self,
        name: &str,
        path: bool,
        index: usize,
        p: [f64; 3],
    ) -> Result<(), String> {
        let p = round3(p);
        if path {
            return self.edit_path(name, |a| a.insert_point(index + 1, [p[0], p[1]], p[2]));
        }
        self.edit_route(name, |r, o| {
            let at = (index + 1).min(r.nodes.len());
            r.nodes
                .insert(at, PathNode::new([p[0] - o[0], p[1] - o[1], p[2] - o[2]]));
        })
    }

    /// Tira o nó `index` (ficam ao menos 2).
    pub fn remove_route_node(
        &mut self,
        name: &str,
        path: bool,
        index: usize,
    ) -> Result<(), String> {
        if path {
            let n = path_of(self.model(), name).map_or(0, |a| a.points.len());
            if n <= 2 {
                return Err(tx("godot-path-edit-o_caminho_precisa_de_ao-2").into());
            }
            if (index == 0 || index + 1 == n) && is_via(self.model(), name) {
                return Err(tx("godot-path-edit-a_ponta_da_via_e_um").into());
            }
            return self.edit_path(name, |a| a.remove_point(index));
        }
        let (_, r) = self.route_of(name)?;
        if r.nodes.len() <= 2 {
            return Err(tx("godot-path-edit-a_esteira_precisa_de_ao-2").into());
        }
        self.edit_route(name, |r, _| {
            if index < r.nodes.len() {
                r.nodes.remove(index);
            }
        })
    }

    /// Divide a esteira `name` no ponto da linha dela mais perto de `p` (em planta): um nó
    /// novo ali e as duas metades em série. Devolve o nome da segunda metade.
    pub fn split_at(&mut self, name: &str, p: [f64; 3]) -> Result<String, String> {
        let nodes = drawn(self.model())
            .find(|(n, ..)| *n == name)
            .map(|(_, origin, r)| abs_nodes(origin, r))
            .ok_or_else(|| {
                fx(
                    "godot-path-edit-nao_e_uma_esteira_desenhada",
                    &[("name", vx(&name))],
                )
            })?;
        let mut best = (f64::INFINITY, 0usize, nodes[0]);
        for (i, w) in nodes.windows(2).enumerate() {
            let (u, v) = (w[0], w[1]);
            let (dx, dy) = (v[0] - u[0], v[1] - u[1]);
            let len2 = (dx * dx + dy * dy).max(1e-12);
            let t = (((p[0] - u[0]) * dx + (p[1] - u[1]) * dy) / len2).clamp(0.0, 1.0);
            let q = [u[0] + dx * t, u[1] + dy * t, u[2] + (v[2] - u[2]) * t];
            let d = d2(p, q);
            if d < best.0 {
                best = (d, i, q);
            }
        }
        let (_, i, q) = best;
        // Exactly on a middle node (a branch from a node): split there, without a node on
        // top of it.
        if i > 0 && d2(q, nodes[i]) < 1e-3 {
            return self.split_route(name, i);
        }
        if i + 2 < nodes.len() && d2(q, nodes[i + 1]) < 1e-3 {
            return self.split_route(name, i + 1);
        }
        self.insert_route_node(name, false, i, q)?;
        self.split_route(name, i + 1)
    }

    /// Esteira nova como em [`Editor::add_belt_route`], podendo começar ou acabar na linha
    /// de outra esteira desenhada: acabando (`to_line`), a outra é dividida ali e a nova
    /// entra na segunda metade (junção); começando (`from_line`), a primeira metade da
    /// outra também sai para a nova (desvio). Um passo de desfazer; devolve o nome.
    #[allow(clippy::too_many_arguments)]
    pub fn add_belt_joined(
        &mut self,
        tool: &str,
        points: &[[f64; 3]],
        radii: &[f64],
        from: Option<&str>,
        to: Option<&str>,
        from_line: Option<&str>,
        to_line: Option<&str>,
    ) -> Result<String, String> {
        if from_line.is_none() && to_line.is_none() {
            return self.add_belt_route(tool, points, radii, from, to);
        }
        let (first, last) = match (points.first(), points.last()) {
            (Some(a), Some(b)) => (*a, *b),
            _ => return Err(tx("godot-path-edit-a_esteira_precisa_de_ao-2").into()),
        };
        self.group(|e| {
            let made = e.add_belt_route(tool, points, radii, from, to)?;
            if let Some(target) = to_line {
                let second = e.split_at(target, last)?;
                e.apply(Command::Connect {
                    from: made.clone(),
                    to: second,
                })?;
            }
            if let Some(source) = from_line {
                e.split_at(source, first)?;
                e.apply(Command::Connect {
                    from: source.to_string(),
                    to: made.clone(),
                })?;
            }
            Ok(made)
        })
    }

    /// Caminho como escada (degraus, só pedestres) ou de volta a rampa ou piso.
    pub fn set_stair(&mut self, name: &str, on: bool) -> Result<(), String> {
        if is_via(self.model(), name) {
            return Err(not_for_via(name));
        }
        self.edit_path(name, |a| {
            a.stair = on;
            if on {
                a.kind = AisleKind::Pedestrian;
            }
        })
    }

    /// Rampas de acesso de pedestre (1:12) nas pontas de um caminho que termina no alto (uma
    /// passarela): um nó novo no piso, em linha com a ponta, a 12 vezes a altura dela. Um
    /// passo de desfazer; devolve quantas rampas pôs.
    pub fn access_ramps(&mut self, name: &str) -> Result<usize, String> {
        if is_via(self.model(), name) {
            return Err(not_for_via(name));
        }
        let a = path_of(self.model(), name).ok_or_else(|| {
            fx(
                "godot-path-edit-nao_existe_o_caminho",
                &[("name", vx(&name))],
            )
        })?;
        let nodes = a.nodes();
        let n = nodes.len();
        if n < 2 {
            return Err(tx("godot-path-edit-o_caminho_precisa_de_ao-2").into());
        }
        let mut added = 0;
        let mut out = a.clone();
        let foot = |end: [f64; 3], next: [f64; 3]| {
            let (dx, dy) = (end[0] - next[0], end[1] - next[1]);
            let l = (dx * dx + dy * dy).sqrt().max(1e-9);
            let run = end[2] * RAMP_RUN;
            [
                round_mm(end[0] + dx / l * run),
                round_mm(end[1] + dy / l * run),
            ]
        };
        if nodes[n - 1].at[2] > 1e-6 {
            let p = foot(nodes[n - 1].at, nodes[n - 2].at);
            out.insert_point(out.points.len(), p, 0.0);
            added += 1;
        }
        if nodes[0].at[2] > 1e-6 {
            let p = foot(nodes[0].at, nodes[1].at);
            out.insert_point(0, p, 0.0);
            added += 1;
        }
        if added == 0 {
            return Err(tx("godot-path-edit-as_duas_pontas_ja_estao").into());
        }
        self.apply(Command::SetAisle {
            name: name.to_string(),
            aisle: Box::new(out),
        })?;
        Ok(added)
    }

    /// Prolonga a esteira pela ponta de saída (ou de entrada, com `at_start`) até `p`.
    pub fn extend_route(&mut self, name: &str, at_start: bool, p: [f64; 3]) -> Result<(), String> {
        let p = round3(p);
        self.edit_route(name, |r, o| {
            let n = PathNode::new([p[0] - o[0], p[1] - o[1], p[2] - o[2]]);
            if at_start {
                r.nodes.insert(0, n);
            } else {
                r.nodes.push(n);
            }
        })
    }

    /// Nós `from..=to` em inclinação constante entre as duas pontas (nivelado se as duas
    /// têm a mesma altura).
    pub fn constant_slope(
        &mut self,
        name: &str,
        path: bool,
        from: usize,
        to: usize,
    ) -> Result<(), String> {
        let (from, to) = (from.min(to), from.max(to));
        if path {
            return self.edit_path(name, |a| {
                let mut nodes = a.nodes();
                utsim_nav::path3d::constant_slope(&mut nodes, from, to);
                for (i, n) in nodes.iter().enumerate() {
                    a.set_height(i, round_mm(n.at[2]));
                }
            });
        }
        self.edit_route(name, |r, _| {
            utsim_nav::path3d::constant_slope(&mut r.nodes, from, to);
            for n in &mut r.nodes {
                n.at[2] = round_mm(n.at[2]);
            }
        })
    }

    /// Todos os nós `from..=to` na altura `z` (absoluta).
    pub fn level_route(
        &mut self,
        name: &str,
        path: bool,
        from: usize,
        to: usize,
        z: f64,
    ) -> Result<(), String> {
        let (from, to) = (from.min(to), from.max(to));
        let z = round_mm(z);
        if path {
            return self.edit_path(name, |a| {
                for i in from..=to.min(a.points.len().saturating_sub(1)) {
                    a.set_height(i, z);
                }
            });
        }
        self.edit_route(name, |r, o| {
            for n in r.nodes.iter_mut().take(to + 1).skip(from) {
                n.at[2] = z - o[2];
            }
        })
    }

    pub fn set_route_style(&mut self, name: &str, style: &str) -> Result<(), String> {
        let s = match style {
            "simples" => BeltStyle::Simple,
            "canaletas" => BeltStyle::Channeled,
            _ => {
                return Err(fx(
                    "godot-path-edit-tipo_de_esteira_desconhecido",
                    &[("style", vx(&style))],
                ));
            }
        };
        self.edit_route(name, |r, _| r.style = s)
    }

    pub fn set_route_drive(&mut self, name: &str, drive: &str) -> Result<(), String> {
        let d = match drive {
            "motorizada" => BeltDrive::Powered,
            "gravidade" => BeltDrive::Gravity,
            "calha" => BeltDrive::Chute,
            _ => {
                return Err(fx(
                    "godot-path-edit-acionamento_desconhecido",
                    &[("drive", vx(&drive))],
                ));
            }
        };
        self.edit_route(name, |r, _| r.drive = d)
    }

    pub fn set_route_width(&mut self, name: &str, width: f64) -> Result<(), String> {
        if !(width.is_finite() && width > 0.0) {
            return Err(tx("godot-path-edit-a_largura_deve_ser_0").into());
        }
        self.edit_route(name, |r, _| r.width = Some(round_mm(width)))
    }

    /// Inclinação máxima própria (graus); 0: a do tipo.
    pub fn set_route_max_slope(&mut self, name: &str, degrees: f64) -> Result<(), String> {
        if !(degrees.is_finite() && (0.0..90.0).contains(&degrees)) {
            return Err(tx("godot-path-edit-a_inclinacao_maxima_fica_entre").into());
        }
        self.edit_route(name, |r, _| {
            r.max_slope = (degrees > 0.0).then_some(degrees)
        })
    }

    /// Divide a esteira no nó `index` (do meio) em duas, ligadas em série: a primeira
    /// fica com o nome e as entradas, a segunda com as saídas. Um passo de desfazer;
    /// devolve o nome da segunda.
    pub fn split_route(&mut self, name: &str, index: usize) -> Result<String, String> {
        let (origin, r) = self.route_of(name)?;
        if index == 0 || index + 1 >= r.nodes.len() {
            return Err(tx("godot-path-edit-divida_num_no_do_meio").into());
        }
        let obj = self
            .model()
            .objects
            .iter()
            .find(|o| o.name == name)
            .cloned()
            .ok_or_else(|| fx("godot-path-edit-nao_existe", &[("name", vx(&name))]))?;
        let abs = abs_nodes(origin, &r);
        let mut first = r.clone();
        first.nodes.truncate(index + 1);
        if let Some(n) = first.nodes.last_mut() {
            n.radius = None;
        }
        let tail: Vec<[f64; 3]> = abs[index..].to_vec();
        let tail_radii: Vec<f64> = r.nodes[index..]
            .iter()
            .map(|n| n.radius.unwrap_or(0.0))
            .collect();
        let o2 = middle(&tail, &tail_radii);
        let mut second = r.clone();
        second.nodes = tail
            .iter()
            .zip(r.nodes[index..].iter())
            .map(|(p, n)| PathNode {
                at: round3([p[0] - o2[0], p[1] - o2[1], p[2] - o2[2]]),
                radius: n.radius,
            })
            .collect();
        second.nodes[0].radius = None;
        let name2 = self.doc.unique_name(&obj.name);
        let mut copy = obj.clone();
        copy.name = name2.clone();
        copy.position = o2;
        let outs: Vec<String> = self
            .model()
            .connections
            .iter()
            .filter(|(f, _)| f == name)
            .map(|(_, t)| t.clone())
            .collect();
        let mut batch = vec![
            Command::Add(Box::new(copy)),
            Command::SetRoute {
                name: name2.clone(),
                route: Some(Box::new(second)),
            },
            Command::SetRoute {
                name: name.to_string(),
                route: Some(Box::new(first)),
            },
        ];
        for t in &outs {
            batch.push(Command::Disconnect {
                from: name.to_string(),
                to: t.clone(),
            });
            batch.push(Command::Connect {
                from: name2.clone(),
                to: t.clone(),
            });
        }
        batch.push(Command::Connect {
            from: name.to_string(),
            to: name2.clone(),
        });
        self.apply(Command::Batch(batch))?;
        Ok(name2)
    }

    /// Apaga o trecho entre os nós `index` e `index + 1`. Numa ponta, o nó da ponta sai e
    /// o trajeto encurta; no meio, o trajeto vira dois (a segunda metade fica com as
    /// saídas e não se liga mais à da frente). Um passo de desfazer; devolve o nome do
    /// trajeto novo (vazio se não houve).
    pub fn cut_segment(&mut self, name: &str, path: bool, index: usize) -> Result<String, String> {
        if path && is_via(self.model(), name) {
            return Err(not_for_via(name));
        }
        let n = if path {
            path_of(self.model(), name)
                .map(|a| a.points.len())
                .ok_or_else(|| {
                    fx(
                        "godot-path-edit-nao_existe_o_caminho",
                        &[("name", vx(&name))],
                    )
                })?
        } else {
            self.route_of(name)?.1.nodes.len()
        };
        if index + 1 >= n {
            return Err(tx("godot-path-edit-nao_ha_trecho_depois_do").into());
        }
        if n <= 2 {
            return Err(if path {
                tx("godot-path-edit-o_caminho_so_tem_esse").into()
            } else {
                tx("godot-path-edit-a_esteira_so_tem_esse").into()
            });
        }
        if index == 0 || index + 2 == n {
            let end = if index == 0 { 0 } else { n - 1 };
            return self.group(|e| {
                e.remove_route_node(name, path, end)?;
                if path {
                    let k = if index == 0 { 0 } else { n - 2 };
                    e.edit_path(name, |a| a.set_radius(k, 0.0))?;
                } else {
                    e.edit_route(name, |r, _| {
                        if let Some(x) = if index == 0 {
                            r.nodes.first_mut()
                        } else {
                            r.nodes.last_mut()
                        } {
                            x.radius = None;
                        }
                    })?;
                }
                Ok(String::new())
            });
        }
        if path {
            let a = path_of(self.model(), name).ok_or_else(|| {
                fx(
                    "godot-path-edit-nao_existe_o_caminho",
                    &[("name", vx(&name))],
                )
            })?;
            let mut first = a.clone();
            while first.points.len() > index + 1 {
                first.remove_point(first.points.len() - 1);
            }
            first.set_radius(index, 0.0);
            let mut second = a;
            for _ in 0..=index {
                second.remove_point(0);
            }
            second.set_radius(0, 0.0);
            let name2 = self.doc.unique_aisle_name();
            second.name = name2.clone();
            self.apply(Command::Batch(vec![
                Command::SetAisle {
                    name: name.to_string(),
                    aisle: Box::new(first),
                },
                Command::AddAisle(Box::new(second)),
            ]))?;
            return Ok(name2);
        }
        // A belt: split at the far node of the segment, then the first half drops that
        // node and stops feeding the second.
        self.group(|e| {
            let name2 = e.split_route(name, index + 1)?;
            e.apply(Command::Disconnect {
                from: name.to_string(),
                to: name2.clone(),
            })?;
            e.edit_route(name, |r, _| {
                r.nodes.pop();
                if let Some(x) = r.nodes.last_mut() {
                    x.radius = None;
                }
            })?;
            Ok(name2)
        })
    }

    /// Inverte o sentido do trajeto: os nós na ordem contrária e, numa esteira, as
    /// ligações também (quem a alimentava passa a recebê-la). Um passo de desfazer.
    pub fn reverse_route(&mut self, name: &str, path: bool) -> Result<(), String> {
        if path {
            if is_via(self.model(), name) {
                return self.reverse_via(name).map(|_| ());
            }
            return self.edit_path(name, |a| a.reverse());
        }
        let ins: Vec<String> = self
            .model()
            .connections
            .iter()
            .filter(|(_, t)| t == name)
            .map(|(f, _)| f.clone())
            .collect();
        let outs: Vec<String> = self
            .model()
            .connections
            .iter()
            .filter(|(f, _)| f == name)
            .map(|(_, t)| t.clone())
            .collect();
        let (_, mut r) = self.route_of(name)?;
        r.nodes.reverse();
        let mut batch = vec![Command::SetRoute {
            name: name.to_string(),
            route: Some(Box::new(r)),
        }];
        for f in &ins {
            batch.push(Command::Disconnect {
                from: f.clone(),
                to: name.to_string(),
            });
        }
        for t in &outs {
            batch.push(Command::Disconnect {
                from: name.to_string(),
                to: t.clone(),
            });
        }
        for t in &outs {
            batch.push(Command::Connect {
                from: t.clone(),
                to: name.to_string(),
            });
        }
        for f in &ins {
            batch.push(Command::Connect {
                from: name.to_string(),
                to: f.clone(),
            });
        }
        self.apply(Command::Batch(batch))
    }

    /// O trajeto que continua `name` pela ponta e pode virar um só com ele: numa esteira, a
    /// esteira desenhada que começa (a menos de [`JOIN_TOL`]) onde esta acaba, de
    /// preferência a que ela já alimenta; num caminho, outro caminho com uma ponta numa
    /// ponta deste. `None` se não há.
    pub fn join_partner(&self, name: &str, path: bool) -> Option<String> {
        let near = |a: [f64; 3], b: [f64; 3]| d2(a, b) < JOIN_TOL && (a[2] - b[2]).abs() < JOIN_TOL;
        if path {
            if is_via(self.model(), name) {
                return self.via_partner(name);
            }
            let a = path_of(self.model(), name)?;
            let ends = |a: &Aisle| {
                let n = a.nodes();
                (n[0].at, n[n.len() - 1].at)
            };
            let (s, e) = ends(&a);
            return self
                .model()
                .aisles
                .iter()
                .filter(|b| b.name != name && b.points.len() >= 2)
                .find(|b| {
                    let (s2, e2) = ends(b);
                    near(s, s2) || near(s, e2) || near(e, s2) || near(e, e2)
                })
                .map(|b| b.name.clone());
        }
        let (o, r) = self.route_of(name).ok()?;
        let last = *abs_nodes(o, &r).last()?;
        let feeds = |t: &str| {
            self.model()
                .connections
                .iter()
                .any(|(f, x)| f == name && x == t)
        };
        let mut found: Vec<&str> = drawn(self.model())
            .filter(|(n, o2, r2)| *n != name && near(abs_nodes(*o2, r2)[0], last))
            .map(|(n, ..)| n)
            .collect();
        found.sort_by_key(|n| !feeds(n));
        found.first().map(|n| n.to_string())
    }

    /// Junta `name` com o trajeto que o continua ([`Editor::join_partner`]) num trajeto só,
    /// o inverso de dividir: fica o nome, o tipo e as entradas de `name`; o outro some e as
    /// saídas (e as outras entradas) dele passam a este. Um passo de desfazer; devolve o
    /// nome do que sumiu (nas vias, o nome da via única, que é o dos nós das pontas).
    pub fn join_routes(&mut self, name: &str, path: bool) -> Result<String, String> {
        if path && is_via(self.model(), name) {
            return self.join_vias(name);
        }
        let other = self
            .join_partner(name, path)
            .ok_or(tx("godot-path-edit-nenhum_trajeto_comeca_onde_este"))?;
        if path {
            let mut a = path_of(self.model(), name).ok_or_else(|| {
                fx(
                    "godot-path-edit-nao_existe_o_caminho",
                    &[("name", vx(&name))],
                )
            })?;
            let mut b = self
                .model()
                .aisles
                .iter()
                .find(|x| x.name == other)
                .cloned()
                .ok_or_else(|| {
                    fx(
                        "godot-path-edit-nao_existe_o_caminho-2",
                        &[("other", vx(&other))],
                    )
                })?;
            let end = |x: &Aisle, last: bool| {
                let n = x.nodes();
                if last { n[n.len() - 1].at } else { n[0].at }
            };
            let near = |p: [f64; 3], q: [f64; 3]| d2(p, q) < JOIN_TOL;
            // a ... joint, joint ... b
            if !near(end(&a, true), end(&b, false)) && !near(end(&a, true), end(&b, true)) {
                a.reverse();
            }
            if !near(end(&a, true), end(&b, false)) {
                b.reverse();
            }
            let k = a.points.len() - 1;
            a.set_radius(k, 0.0);
            for n in b.nodes().into_iter().skip(1) {
                a.insert_point(a.points.len(), [n.at[0], n.at[1]], n.at[2]);
                let at = a.points.len() - 1;
                a.set_radius(at, n.radius.unwrap_or(0.0));
            }
            if let Some(p) = a.problem() {
                return Err(p);
            }
            self.apply(Command::Batch(vec![
                Command::RemoveAisle {
                    name: other.clone(),
                },
                Command::SetAisle {
                    name: name.to_string(),
                    aisle: Box::new(a),
                },
            ]))?;
            return Ok(other);
        }
        let (oa, ra) = self.route_of(name)?;
        let (ob, rb) = self.route_of(&other)?;
        let mut pts = abs_nodes(oa, &ra);
        let mut radii: Vec<f64> = ra.nodes.iter().map(|n| n.radius.unwrap_or(0.0)).collect();
        if let Some(r) = radii.last_mut() {
            *r = 0.0;
        }
        pts.extend(abs_nodes(ob, &rb).into_iter().skip(1));
        radii.extend(rb.nodes.iter().skip(1).map(|n| n.radius.unwrap_or(0.0)));
        let origin = middle(&pts, &radii);
        let route = BeltRoute {
            nodes: nodes_of(&pts, &radii, origin),
            ..ra
        };
        if let Some(p) = tr::problem(&route.nodes, "esteira") {
            return Err(p);
        }
        let m = self.model();
        let outs: Vec<String> = m
            .connections
            .iter()
            .filter(|(f, t)| f == &other && t != name)
            .map(|(_, t)| t.clone())
            .collect();
        let ins: Vec<String> = m
            .connections
            .iter()
            .filter(|(f, t)| t == &other && f != name)
            .map(|(f, _)| f.clone())
            .filter(|f| !m.connections.contains(&(f.clone(), name.to_string())))
            .collect();
        let mut batch = vec![
            Command::Remove {
                name: other.clone(),
            },
            Command::Move {
                name: name.to_string(),
                position: origin,
            },
            Command::SetRoute {
                name: name.to_string(),
                route: Some(Box::new(route)),
            },
        ];
        for t in outs {
            batch.push(Command::Connect {
                from: name.to_string(),
                to: t,
            });
        }
        for f in ins {
            batch.push(Command::Connect {
                from: f,
                to: name.to_string(),
            });
        }
        self.apply(Command::Batch(batch))?;
        Ok(other)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn belt(e: &mut Editor, pts: &[[f64; 3]]) -> String {
        e.add_belt_route(BELT_SIMPLE, pts, &[], None, None).unwrap()
    }

    #[test]
    fn a_drawn_belt_is_one_undo_step_and_its_length_is_the_route() {
        let mut e = Editor::new("t");
        let name = belt(&mut e, &[[1.0, 2.0, 0.8], [5.0, 2.0, 0.8], [5.0, 5.0, 1.8]]);
        let rows = routes(e.model());
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].nodes[0], [1.0, 2.0, 0.8]);
        let want = 4.0 + 10f64.sqrt();
        assert!((rows[0].length - want).abs() < 1e-9);
        let o = e.model().objects.iter().find(|o| o.name == name).unwrap();
        assert!(
            matches!(o.kind, ObjectKind::Conveyor { length, .. } if (length - want).abs() < 1e-3)
        );
        e.doc.undo();
        assert!(e.model().objects.is_empty());
    }

    #[test]
    fn a_node_height_is_set_exactly_and_nudged() {
        let mut e = Editor::new("t");
        let name = belt(&mut e, &[[0.0, 0.0, 0.8], [4.0, 0.0, 0.8]]);
        e.set_route_node(&name, false, 1, [4.0, 0.0, 1.8]).unwrap();
        assert_eq!(routes(e.model())[0].nodes[1], [4.0, 0.0, 1.8]);
        e.nudge_route_nodes(&name, false, &[0, 1], [0.0, 0.0, 0.01])
            .unwrap();
        let r = &routes(e.model())[0];
        assert_eq!(r.nodes[0][2], 0.81);
        assert_eq!(r.nodes[1][2], 1.81);
        e.doc.undo();
        assert_eq!(routes(e.model())[0].nodes[0][2], 0.8);
    }

    #[test]
    fn moving_the_belt_moves_its_nodes() {
        let mut e = Editor::new("t");
        let name = belt(&mut e, &[[0.0, 0.0, 0.8], [4.0, 0.0, 0.8]]);
        // The belt stands in the middle of its route.
        let at = e.model().objects[0].position;
        assert_eq!(at, [2.0, 0.0, 0.0]);
        e.apply(Command::Move {
            name: name.clone(),
            position: [12.0, 0.0, 0.0],
        })
        .unwrap();
        assert_eq!(routes(e.model())[0].nodes[1], [14.0, 0.0, 0.8]);
    }

    #[test]
    fn constant_slope_and_level() {
        let mut e = Editor::new("t");
        let name = belt(&mut e, &[[0.0, 0.0, 0.8], [2.0, 0.0, 3.0], [4.0, 0.0, 1.8]]);
        e.constant_slope(&name, false, 0, 2).unwrap();
        assert_eq!(routes(e.model())[0].nodes[1][2], 1.3);
        e.level_route(&name, false, 0, 2, 1.0).unwrap();
        assert!(routes(e.model())[0].nodes.iter().all(|n| n[2] == 1.0));
    }

    #[test]
    fn a_belt_is_split_in_two_in_series() {
        let mut e = Editor::new("t");
        let name = belt(&mut e, &[[0.0, 0.0, 0.8], [4.0, 0.0, 0.8], [4.0, 4.0, 0.8]]);
        let out = e.add("Sink", [8.0, 4.0, 0.0]).unwrap();
        e.apply(Command::Connect {
            from: name.clone(),
            to: out.clone(),
        })
        .unwrap();
        let second = e.split_route(&name, 1).unwrap();
        let m = e.model();
        assert!(m.connections.contains(&(name.clone(), second.clone())));
        assert!(m.connections.contains(&(second.clone(), out)));
        let rows = routes(m);
        let total: f64 = rows.iter().map(|r| r.length).sum();
        assert!((total - 8.0).abs() < 1e-9);
        assert!(m.validate().is_ok());
    }

    #[test]
    fn cutting_a_middle_segment_leaves_two_belts_apart() {
        let mut e = Editor::new("t");
        let name = belt(
            &mut e,
            &[
                [0.0, 0.0, 0.8],
                [4.0, 0.0, 0.8],
                [8.0, 0.0, 0.8],
                [12.0, 0.0, 0.8],
            ],
        );
        let out = e.add("Sink", [16.0, 0.0, 0.0]).unwrap();
        e.apply(Command::Connect {
            from: name.clone(),
            to: out.clone(),
        })
        .unwrap();
        let before = e.model().clone();
        let second = e.cut_segment(&name, false, 1).unwrap();
        let m = e.model();
        assert!(!m.connections.contains(&(name.clone(), second.clone())));
        assert!(m.connections.contains(&(second.clone(), out)));
        let rows = routes(m);
        let total: f64 = rows.iter().map(|r| r.length).sum();
        assert!((total - 8.0).abs() < 1e-9, "{total}");
        assert_eq!(
            rows.iter().find(|r| r.name == name).unwrap().nodes[1],
            [4.0, 0.0, 0.8]
        );
        assert_eq!(
            rows.iter().find(|r| r.name == second).unwrap().nodes[0],
            [8.0, 0.0, 0.8]
        );
        // One undo step.
        e.doc.undo();
        assert_eq!(e.model(), &before);
    }

    #[test]
    fn cutting_an_end_segment_shortens_the_route() {
        let mut e = Editor::new("t");
        let name = belt(&mut e, &[[0.0, 0.0, 0.8], [4.0, 0.0, 0.8], [8.0, 0.0, 0.8]]);
        assert_eq!(e.cut_segment(&name, false, 1).unwrap(), "");
        let r = &routes(e.model())[0];
        assert_eq!(r.nodes, vec![[0.0, 0.0, 0.8], [4.0, 0.0, 0.8]]);
        assert!(e.cut_segment(&name, false, 0).is_err());
        let path = e
            .add_floor_path(
                &[
                    [0.0, 5.0, 0.0],
                    [4.0, 5.0, 0.0],
                    [8.0, 5.0, 0.0],
                    [12.0, 5.0, 0.0],
                ],
                &[],
                1.2,
            )
            .unwrap();
        let other = e.cut_segment(&path, true, 1).unwrap();
        let a = |n: &str| {
            e.model()
                .aisles
                .iter()
                .find(|a| a.name == n)
                .unwrap()
                .points
                .clone()
        };
        assert_eq!(a(&path), vec![[0.0, 5.0], [4.0, 5.0]]);
        assert_eq!(a(&other), vec![[8.0, 5.0], [12.0, 5.0]]);
        e.cut_segment(&path, true, 0).unwrap_err();
        e.cut_segment(&other, true, 0).unwrap_err();
    }

    #[test]
    fn reversing_a_belt_flips_its_nodes_and_links() {
        let mut e = Editor::new("t");
        let src = e.add("Source", [-2.0, 0.0, 0.0]).unwrap();
        let name = belt(&mut e, &[[0.0, 0.0, 0.8], [4.0, 0.0, 1.0], [4.0, 4.0, 1.0]]);
        let out = e.add("Sink", [8.0, 4.0, 0.0]).unwrap();
        for (f, t) in [(src.clone(), name.clone()), (name.clone(), out.clone())] {
            e.apply(Command::Connect { from: f, to: t }).unwrap();
        }
        e.reverse_route(&name, false).unwrap();
        let m = e.model();
        assert_eq!(routes(m)[0].nodes[0], [4.0, 4.0, 1.0]);
        assert_eq!(routes(m)[0].nodes[2], [0.0, 0.0, 0.8]);
        assert!(m.connections.contains(&(out.clone(), name.clone())));
        assert!(m.connections.contains(&(name.clone(), src.clone())));
        assert!(!m.connections.contains(&(src, name.clone())));
        e.doc.undo();
        assert_eq!(routes(e.model())[0].nodes[0], [0.0, 0.0, 0.8]);
    }

    #[test]
    fn two_belts_in_series_join_into_one() {
        let mut e = Editor::new("t");
        let src = e.add("Source", [-2.0, 0.0, 0.0]).unwrap();
        let a = belt(&mut e, &[[0.0, 0.0, 0.8], [4.0, 0.0, 0.8], [6.0, 0.0, 0.8]]);
        let out = e.add("Sink", [10.0, 6.0, 0.0]).unwrap();
        e.apply(Command::Connect {
            from: src.clone(),
            to: a.clone(),
        })
        .unwrap();
        let second = e.split_route(&a, 1).unwrap();
        e.apply(Command::Connect {
            from: second.clone(),
            to: out.clone(),
        })
        .unwrap();
        assert_eq!(e.join_partner(&a, false).as_deref(), Some(second.as_str()));
        let before = e.model().clone();
        assert_eq!(e.join_routes(&a, false).unwrap(), second);
        let m = e.model();
        assert!(m.objects.iter().all(|o| o.name != second));
        let rows = routes(m);
        assert_eq!(rows.len(), 1);
        assert_eq!(
            rows[0].nodes,
            vec![[0.0, 0.0, 0.8], [4.0, 0.0, 0.8], [6.0, 0.0, 0.8]]
        );
        assert!((rows[0].length - 6.0).abs() < 1e-9);
        assert!(m.connections.contains(&(src, a.clone())));
        assert!(m.connections.contains(&(a.clone(), out)));
        assert!(m.validate().is_ok());
        assert!(e.join_partner(&a, false).is_none());
        e.doc.undo();
        assert_eq!(e.model(), &before);
    }

    #[test]
    fn two_paths_end_to_end_join_into_one() {
        let mut e = Editor::new("t");
        let p = e
            .add_floor_path(&[[0.0, 0.0, 0.0], [4.0, 0.0, 0.0]], &[], 1.2)
            .unwrap();
        // Drawn the other way: it ends where the first one ends.
        let q = e
            .add_floor_path(&[[4.0, 6.0, 0.5], [4.0, 0.0, 0.0]], &[], 1.2)
            .unwrap();
        assert_eq!(e.join_partner(&p, true).as_deref(), Some(q.as_str()));
        e.join_routes(&p, true).unwrap();
        let m = e.model();
        assert_eq!(m.aisles.len(), 1);
        let a = &m.aisles[0];
        assert_eq!(a.points, vec![[0.0, 0.0], [4.0, 0.0], [4.0, 6.0]]);
        assert_eq!(a.nodes()[2].at[2], 0.5);
    }

    #[test]
    fn a_new_belt_snaps_to_a_port_and_connects_to_it() {
        let mut e = Editor::new("t");
        let src = e.add("Source", [0.0, 0.0, 0.0]).unwrap();
        let s = snap(e.model(), [0.2, 0.1, 0.8], 0.5, 0.5, None, None);
        assert_eq!(s.what, "porta");
        assert_eq!(s.object.as_deref(), Some(src.as_str()));
        let name = e
            .add_belt_route(
                BELT_CHANNELED,
                &[s.at, [5.0, 0.0, 0.8]],
                &[],
                s.object.as_deref(),
                None,
            )
            .unwrap();
        assert!(e.model().connections.contains(&(src, name.clone())));
        assert_eq!(routes(e.model())[0].style, BeltStyle::Channeled);
        // The next belt starts at this one's output end, at its height.
        let s = snap(e.model(), [5.1, 0.1, 0.0], 0.5, 0.5, None, None);
        assert_eq!(s.at, [5.0, 0.0, 0.8]);
        assert_eq!(s.output, Some(true));
    }

    #[test]
    fn the_next_node_goes_on_along_the_last_segment() {
        let e = Editor::new("t");
        // The last segment went at 20° (not a multiple of 15°): pointing about that way
        // keeps the line straight.
        let r = 20f64.to_radians();
        let t = [r.cos(), r.sin()];
        let p = [
            3.0 * (21f64.to_radians()).cos(),
            3.0 * (21f64.to_radians()).sin(),
            0.8,
        ];
        let s = snap_along(e.model(), p, 0.5, 0.3, Some([0.0, 0.0, 0.8]), Some(t), None);
        assert_eq!(s.what, "tangente");
        assert!((s.at[1] / s.at[0] - r.tan()).abs() < 1e-9);
        assert!(((s.at[0].powi(2) + s.at[1].powi(2)).sqrt() - 3.0).abs() < 1e-9);
    }

    #[test]
    fn angles_snap_in_steps_of_15_degrees() {
        let e = Editor::new("t");
        let s = snap(
            e.model(),
            [3.0, 0.1, 0.8],
            0.5,
            0.3,
            Some([0.0, 0.0, 0.8]),
            None,
        );
        assert_eq!(s.what, "angulo");
        assert!((s.at[1]).abs() < 1e-9 && (s.at[0] - 3.0).abs() < 1e-9);
    }

    #[test]
    fn a_path_can_start_on_the_line_of_another_one() {
        let mut e = Editor::new("t");
        e.add_floor_path(&[[0.0, 0.0, 0.0], [10.0, 0.0, 1.0]], &[], 0.0)
            .unwrap();
        let s = snap(e.model(), [4.0, 0.3, 0.0], 0.5, 0.5, None, None);
        assert_eq!(s.what, "caminho");
        assert!(
            (s.at[1]).abs() < 1e-9 && (s.at[2] - 0.4).abs() < 1e-9,
            "{:?}",
            s.at
        );
    }

    #[test]
    fn the_panel_of_a_drawn_belt_shows_the_route_and_hides_the_length() {
        let mut e = Editor::new("t");
        let name = belt(&mut e, &[[0.0, 0.0, 0.8], [4.0, 0.0, 0.8]]);
        let obj = e.model().objects.iter().find(|o| o.name == name).unwrap();
        let fields = crate::schema::object_fields(e.model(), obj);
        let paths: Vec<&str> = fields.iter().map(|f| f.path.as_str()).collect();
        assert!(paths.contains(&"route.info") && paths.contains(&"route.editar"));
        assert!(!paths.contains(&"length"));
    }

    #[test]
    fn a_walkway_gets_its_access_ramps_at_1_in_12() {
        let mut e = Editor::new("t");
        let name = e
            .add_floor_path(&[[0.0, 0.0, 3.0], [10.0, 0.0, 3.0]], &[], 0.0)
            .unwrap();
        assert_eq!(e.access_ramps(&name).unwrap(), 2);
        let a = &e.model().aisles[0];
        assert_eq!(
            a.points,
            vec![[-36.0, 0.0], [0.0, 0.0], [10.0, 0.0], [46.0, 0.0]]
        );
        assert_eq!(a.heights, vec![0.0, 3.0, 3.0, 0.0]);
        assert!(e.access_ramps(&name).is_err());
        e.doc.undo();
        assert_eq!(e.model().aisles[0].points.len(), 2);
    }

    #[test]
    fn dragging_the_middle_of_a_segment_bends_it() {
        let mut e = Editor::new("t");
        let name = belt(&mut e, &[[0.0, 0.0, 0.8], [10.0, 0.0, 0.8]]);
        e.bend(&name, false, 0, [5.0, 3.0, 0.8]).unwrap();
        let r = &routes(e.model())[0];
        assert_eq!(r.nodes.len(), 3);
        // The largest radius that fits: tangent points halfway along both legs.
        assert!(r.radii[1] > 1.0);
        let straight = 2.0 * (25.0f64 + 9.0).sqrt();
        assert!(r.length < straight && r.length > 10.0, "{}", r.length);
        e.doc.undo();
        assert_eq!(routes(e.model())[0].nodes.len(), 2);
    }

    #[test]
    fn a_parallel_belt_keeps_heights_and_concentric_curves() {
        let mut e = Editor::new("t");
        let name = e
            .add_belt_route(
                BELT_CHANNELED,
                &[[0.0, 0.0, 0.8], [10.0, 0.0, 0.8], [10.0, 10.0, 1.8]],
                &[0.0, 3.0, 0.0],
                None,
                None,
            )
            .unwrap();
        // 1 m to the left: the left is the inside of this left turn.
        let other = e.parallel(&name, false, 1.0).unwrap();
        let rows = routes(e.model());
        let r = rows.iter().find(|r| r.name == other).unwrap();
        assert_eq!(r.style, BeltStyle::Channeled);
        assert_eq!(r.nodes[0], [0.0, 1.0, 0.8]);
        assert_eq!(r.nodes[2][2], 1.8);
        assert!((r.radii[1] - 2.0).abs() < 1e-9);
        let path = e
            .add_floor_path(&[[0.0, -5.0, 0.0], [10.0, -5.0, 0.0]], &[], 0.0)
            .unwrap();
        let p2 = e.parallel(&path, true, -2.0).unwrap();
        let a = e.model().aisles.iter().find(|a| a.name == p2).unwrap();
        assert_eq!(a.points[0], [0.0, -7.0]);
    }

    #[test]
    fn a_belt_ending_on_another_one_merges_into_it_in_one_step() {
        let mut e = Editor::new("t");
        let main = belt(&mut e, &[[0.0, 0.0, 0.8], [10.0, 0.0, 0.8]]);
        let out = e.add("Sink", [12.0, 0.0, 0.0]).unwrap();
        e.apply(Command::Connect {
            from: main.clone(),
            to: out.clone(),
        })
        .unwrap();
        let s = snap(e.model(), [6.0, 0.2, 0.8], 0.0, 0.5, None, None);
        assert_eq!(
            (s.what, s.object.as_deref()),
            ("linha", Some(main.as_str()))
        );
        let side = e
            .add_belt_joined(
                BELT_SIMPLE,
                &[[6.0, -5.0, 0.8], s.at],
                &[],
                None,
                None,
                None,
                Some(&main),
            )
            .unwrap();
        let m = e.model();
        let second = m
            .connections
            .iter()
            .find(|(f, _)| *f == side)
            .map(|(_, t)| t.clone())
            .unwrap();
        assert!(m.connections.contains(&(main.clone(), second.clone())));
        assert!(m.connections.contains(&(second.clone(), out)));
        assert!(m.validate().is_ok());
        // The main line is as long as before, in two parts.
        let total: f64 = routes(m)
            .iter()
            .filter(|r| r.name == main || r.name == second)
            .map(|r| r.length)
            .sum();
        assert!((total - 10.0).abs() < 1e-9);
        // One undo takes all of it back.
        e.doc.undo();
        assert_eq!(routes(e.model()).len(), 1);
    }

    #[test]
    fn a_belt_starting_on_another_one_diverts_from_it() {
        let mut e = Editor::new("t");
        let main = belt(&mut e, &[[0.0, 0.0, 0.8], [10.0, 0.0, 0.8]]);
        let side = e
            .add_belt_joined(
                BELT_SIMPLE,
                &[[4.0, 0.0, 0.8], [4.0, 5.0, 0.8]],
                &[],
                None,
                None,
                Some(&main),
                None,
            )
            .unwrap();
        assert!(e.model().connections.contains(&(main.clone(), side)));
        assert_eq!(routes(e.model()).len(), 3);
    }

    #[test]
    fn a_whole_route_moves_and_turns_in_one_step() {
        let mut e = Editor::new("t");
        let name = belt(&mut e, &[[0.0, 0.0, 0.8], [4.0, 0.0, 1.2]]);
        e.move_route(&name, false, [1.0, 2.0, 0.0]).unwrap();
        assert_eq!(routes(e.model())[0].nodes[0], [1.0, 2.0, 0.8]);
        e.rotate_route(&name, false, 90.0).unwrap();
        // About its middle (3, 2): the ends go to (3, 0) and (3, 4), heights kept.
        let r = &routes(e.model())[0];
        assert_eq!(r.nodes[0], [3.0, 0.0, 0.8]);
        assert_eq!(r.nodes[1], [3.0, 4.0, 1.2]);
        e.doc.undo();
        assert_eq!(routes(e.model())[0].nodes[1], [5.0, 2.0, 1.2]);
        let p = e
            .add_floor_path(&[[0.0, 0.0, 0.0], [2.0, 0.0, 0.0]], &[], 0.0)
            .unwrap();
        e.rotate_route(&p, true, 90.0).unwrap();
        assert_eq!(e.model().aisles[0].points, vec![[1.0, -1.0], [1.0, 1.0]]);
        e.move_route(&p, true, [0.0, 1.0, 0.0]).unwrap();
        assert_eq!(e.model().aisles[0].points[0], [1.0, 0.0]);
    }

    #[test]
    fn a_belt_snaps_to_the_face_of_a_machine() {
        let mut e = Editor::new("t");
        // A processor at (5, 0): its area is 1,8 × 1,8 m, so its west face is at x = 4,1.
        let m = e.add("Processor", [5.0, 0.0, 0.0]).unwrap();
        let s = snap(e.model(), [4.0, 0.1, 0.8], 0.5, 0.45, None, None);
        assert_eq!((s.what, s.object.as_deref()), ("porta", Some(m.as_str())));
        assert!(
            (s.at[0] - 4.1).abs() < 1e-9 && s.at[1].abs() < 1e-9,
            "{:?}",
            s.at
        );
        assert_eq!(s.at[2], 0.8);
        // Near its centre, the centre still counts.
        let s = snap(e.model(), [5.1, 0.1, 0.8], 0.5, 0.45, None, None);
        assert_eq!(s.at[0], 5.0);
    }

    #[test]
    fn preview_shows_length_and_slope() {
        let p = preview(BELT_SIMPLE, [0.0, 0.0, 0.0], [4.0, 0.0, 3.0]);
        assert_eq!(p.length, 5.0);
        assert_eq!(p.percent, 75.0);
        assert!(p.too_steep);
        let ramp = preview(FLOOR_PATH, [0.0, 0.0, 0.0], [12.0, 0.0, 1.0]);
        assert!(!ramp.too_steep);
    }

    #[test]
    fn a_floor_path_is_an_aisle_with_ramps_and_curves() {
        let mut e = Editor::new("t");
        let name = e
            .add_floor_path(
                &[[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [10.0, 6.0, 0.5]],
                &[0.0, 2.0, 0.0],
                0.0,
            )
            .unwrap();
        let a = &e.model().aisles[0];
        assert_eq!(a.name, name);
        assert_eq!(a.heights, vec![0.0, 0.0, 0.5]);
        assert_eq!(a.radii, vec![0.0, 2.0, 0.0]);
        e.nudge_route_nodes(&name, true, &[2], [0.0, 0.0, -0.5])
            .unwrap();
        assert!(e.model().aisles[0].heights.is_empty());
        e.insert_route_node(&name, true, 0, [5.0, 0.0, 0.0])
            .unwrap();
        assert_eq!(e.model().aisles[0].points.len(), 4);
        assert_eq!(e.model().aisles[0].radii, vec![0.0, 0.0, 2.0, 0.0]);
    }

    fn nodes_of_route(e: &Editor, name: &str) -> Vec<[f64; 3]> {
        routes(e.model())
            .into_iter()
            .find(|r| r.name == name)
            .unwrap()
            .nodes
    }

    /// Two belts in series: moving the end of the first one takes the start of the
    /// second along (one undo step); with Alt (`_alone`) it goes by itself.
    #[test]
    fn the_end_of_a_belt_takes_the_start_of_the_next_one_along() {
        let mut e = Editor::new("t");
        let a = belt(&mut e, &[[0.0, 0.0, 0.8], [4.0, 0.0, 0.8]]);
        let b = belt(&mut e, &[[4.0, 0.0, 0.8], [8.0, 0.0, 0.8]]);
        e.apply(Command::Connect {
            from: a.clone(),
            to: b.clone(),
        })
        .unwrap();
        assert_eq!(e.linked_ends(&a, false, 1), vec![(b.clone(), false, 0)]);
        assert!(e.linked_ends(&a, false, 0).is_empty());
        let before = e.model().clone();
        e.set_route_node(&a, false, 1, [4.0, 2.0, 0.8]).unwrap();
        assert_eq!(nodes_of_route(&e, &a)[1], [4.0, 2.0, 0.8]);
        assert_eq!(nodes_of_route(&e, &b)[0], [4.0, 2.0, 0.8]);
        assert_eq!(nodes_of_route(&e, &b)[1], [8.0, 0.0, 0.8]);
        e.doc.undo();
        assert_eq!(e.model(), &before);
        e.set_route_node_alone(&a, false, 1, [4.0, 2.0, 0.8])
            .unwrap();
        assert_eq!(nodes_of_route(&e, &b)[0], [4.0, 0.0, 0.8]);
        // The arrows move the end node and its partner too.
        e.doc.undo();
        e.nudge_route_nodes(&b, false, &[0], [0.0, -1.0, 0.0])
            .unwrap();
        assert_eq!(nodes_of_route(&e, &a)[1], [4.0, -1.0, 0.8]);
        assert_eq!(nodes_of_route(&e, &b)[0], [4.0, -1.0, 0.8]);
    }

    /// Ends in the same place that are not connected are not held: two belts that only
    /// touch stay apart.
    #[test]
    fn ends_that_only_touch_are_not_held() {
        let mut e = Editor::new("t");
        let a = belt(&mut e, &[[0.0, 0.0, 0.8], [4.0, 0.0, 0.8]]);
        let b = belt(&mut e, &[[4.0, 0.0, 0.8], [4.0, 4.0, 0.8]]);
        assert!(e.linked_ends(&a, false, 1).is_empty());
        e.set_route_node(&a, false, 1, [5.0, 0.0, 0.8]).unwrap();
        assert_eq!(nodes_of_route(&e, &b)[0], [4.0, 0.0, 0.8]);
    }

    /// A drop: the end of the upper belt and the start of the lower one share the plan
    /// point, not the height. Both move by the same amount, and the drop stays.
    #[test]
    fn a_drop_between_belts_moves_together_and_keeps_its_height() {
        let mut e = Editor::new("t");
        let a = belt(&mut e, &[[0.0, 0.0, 1.2], [4.0, 0.0, 1.2]]);
        let b = belt(&mut e, &[[4.0, 0.0, 0.8], [8.0, 0.0, 0.8]]);
        e.apply(Command::Connect {
            from: a.clone(),
            to: b.clone(),
        })
        .unwrap();
        e.set_route_node(&a, false, 1, [5.0, 1.0, 1.3]).unwrap();
        assert_eq!(nodes_of_route(&e, &b)[0], [5.0, 1.0, 0.9]);
    }

    /// At a T, the belt that arrives and the two halves of the one it was split into share
    /// the node: moving any of them moves the three.
    #[test]
    fn the_node_of_a_t_junction_moves_the_three_ends() {
        let mut e = Editor::new("t");
        let main = belt(&mut e, &[[0.0, 0.0, 0.8], [10.0, 0.0, 0.8]]);
        let side = e
            .add_belt_joined(
                BELT_SIMPLE,
                &[[6.0, -5.0, 0.8], [6.0, 0.0, 0.8]],
                &[],
                None,
                None,
                None,
                Some(&main),
            )
            .unwrap();
        let second = e
            .model()
            .connections
            .iter()
            .find(|(f, _)| *f == side)
            .map(|(_, t)| t.clone())
            .unwrap();
        let mut held = e.linked_ends(&side, false, 1);
        held.sort();
        let mut want = vec![(main.clone(), false, 1), (second.clone(), false, 0)];
        want.sort();
        assert_eq!(held, want);
        e.set_route_node(&side, false, 1, [6.0, 1.0, 0.8]).unwrap();
        assert_eq!(*nodes_of_route(&e, &main).last().unwrap(), [6.0, 1.0, 0.8]);
        assert_eq!(nodes_of_route(&e, &second)[0], [6.0, 1.0, 0.8]);
        // From the half that goes on, the other two come along as well.
        e.doc.undo();
        assert_eq!(e.linked_ends(&second, false, 0).len(), 2);
    }

    /// Two floor paths that meet end to end: the network joins them there, so the end of
    /// one takes the end of the other along.
    #[test]
    fn floor_paths_meeting_end_to_end_move_together() {
        let mut e = Editor::new("t");
        let p = e
            .add_floor_path(&[[0.0, 0.0, 0.0], [4.0, 0.0, 0.0]], &[], 1.2)
            .unwrap();
        let q = e
            .add_floor_path(&[[4.0, 0.0, 0.0], [4.0, 6.0, 0.0]], &[], 1.2)
            .unwrap();
        assert_eq!(e.linked_ends(&p, true, 1), vec![(q.clone(), true, 0)]);
        e.set_route_node(&p, true, 1, [5.0, 0.0, 0.0]).unwrap();
        let a = e.model().aisles.iter().find(|a| a.name == q).unwrap();
        assert_eq!(a.points[0], [5.0, 0.0]);
    }

    /// The snap of a dragged end skips the ends that go with it (names one per line).
    #[test]
    fn the_snap_skips_every_name_of_the_list() {
        let mut e = Editor::new("t");
        let a = belt(&mut e, &[[0.0, 0.0, 0.8], [4.0, 0.0, 0.8]]);
        let b = belt(&mut e, &[[4.0, 0.0, 0.8], [8.0, 0.0, 0.8]]);
        let s = snap(e.model(), [4.1, 0.1, 0.8], 0.0, 0.5, None, Some(&a));
        assert_eq!(s.what, "porta");
        let both = format!("{a}\n{b}");
        let s = snap(e.model(), [4.1, 0.1, 0.8], 0.0, 0.5, None, Some(&both));
        assert_ne!(s.what, "porta");
        assert!(skipped(Some(&both), &b));
        assert!(!skipped(Some(&both), "outra"));
    }

    /// A belt that starts on a middle node of another one is a divert from there: the
    /// other one is split at that node (no node on top of it) and its first half delivers
    /// to the second half and to the new belt; the rule of the divert is its output rule.
    #[test]
    fn a_belt_starting_on_a_middle_node_diverts_from_it() {
        let mut e = Editor::new("t");
        let main = belt(
            &mut e,
            &[[0.0, 0.0, 0.8], [5.0, 0.0, 0.8], [10.0, 0.0, 0.8]],
        );
        let s = snap(e.model(), [5.1, 0.1, 0.8], 0.0, 0.5, None, None);
        assert_eq!((s.what, s.object.as_deref()), ("no", Some(main.as_str())));
        // The ends of a belt are ports, not middle nodes.
        let end = snap(e.model(), [10.1, 0.1, 0.8], 0.0, 0.5, None, None);
        assert_eq!(end.what, "porta");
        let side = e
            .add_belt_joined(
                BELT_SIMPLE,
                &[s.at, [5.0, 5.0, 0.8]],
                &[],
                None,
                None,
                Some(&main),
                None,
            )
            .unwrap();
        let rows = routes(e.model());
        assert_eq!(rows.len(), 3);
        let m = rows.iter().find(|r| r.name == main).unwrap();
        assert_eq!(m.nodes, vec![[0.0, 0.0, 0.8], [5.0, 0.0, 0.8]]);
        assert_eq!(m.outputs.len(), 2);
        assert!(m.outputs.contains(&side));
        assert_eq!(m.rule, "FirstAvailable");
        let second = m.outputs.iter().find(|o| **o != side).unwrap().clone();
        let r2 = rows.iter().find(|r| r.name == second).unwrap();
        assert_eq!(r2.nodes, vec![[5.0, 0.0, 0.8], [10.0, 0.0, 0.8]]);
        assert_eq!(r2.inputs, 1);
        // The rule and the weights from the route's panel.
        e.set_divert_rule(&main, "RoundRobin").unwrap();
        let m = routes(e.model())
            .into_iter()
            .find(|r| r.name == main)
            .unwrap();
        assert_eq!(m.rule, "RoundRobin");
        let k = m.outputs.iter().position(|o| *o == side).unwrap();
        e.set_divert_weight(&main, k, 3.0).unwrap();
        let m = routes(e.model())
            .into_iter()
            .find(|r| r.name == main)
            .unwrap();
        assert_eq!(m.rule, "Weighted");
        let mut want = vec![1.0, 1.0];
        want[k] = 3.0;
        assert_eq!(m.weights, want);
        assert!(e.set_divert_weight(&main, 2, 1.0).is_err());
    }

    /// A belt that ends on a middle node of another one merges into it there.
    #[test]
    fn a_belt_ending_on_a_middle_node_merges_into_it() {
        let mut e = Editor::new("t");
        let main = belt(
            &mut e,
            &[[0.0, 0.0, 0.8], [5.0, 0.0, 0.8], [10.0, 0.0, 0.8]],
        );
        let side = e
            .add_belt_joined(
                BELT_SIMPLE,
                &[[5.0, -5.0, 0.8], [5.0, 0.0, 0.8]],
                &[],
                None,
                None,
                None,
                Some(&main),
            )
            .unwrap();
        let rows = routes(e.model());
        let s = rows.iter().find(|r| r.name == side).unwrap();
        assert_eq!(s.outputs.len(), 1);
        let second = s.outputs[0].clone();
        let r2 = rows.iter().find(|r| r.name == second).unwrap();
        assert_eq!(r2.inputs, 2);
        assert_eq!(r2.nodes[0], [5.0, 0.0, 0.8]);
        assert_eq!(rows.iter().find(|r| r.name == main).unwrap().nodes.len(), 2);
    }

    /// The length of a segment: the node after it goes along the segment's direction and
    /// the rest of the route follows, the grade stays; the next belt's start comes along.
    #[test]
    fn the_length_of_a_segment_moves_the_nodes_after_it() {
        let mut e = Editor::new("t");
        let a = belt(&mut e, &[[0.0, 0.0, 0.8], [4.0, 0.0, 0.8], [4.0, 3.0, 0.8]]);
        let b = e
            .add_belt_route(
                BELT_SIMPLE,
                &[[4.0, 3.0, 0.8], [8.0, 3.0, 0.8]],
                &[],
                Some(&a),
                None,
            )
            .unwrap();
        e.set_segment_length(&a, false, 0, 6.0).unwrap();
        let rows = routes(e.model());
        let ra = rows.iter().find(|r| r.name == a).unwrap();
        assert_eq!(
            ra.nodes,
            vec![[0.0, 0.0, 0.8], [6.0, 0.0, 0.8], [6.0, 3.0, 0.8]]
        );
        let rb = rows.iter().find(|r| r.name == b).unwrap();
        assert_eq!(rb.nodes[0], [6.0, 3.0, 0.8]);
        assert_eq!(rb.nodes[1], [8.0, 3.0, 0.8]);
        // Sloped: the grade stays.
        let c = belt(&mut e, &[[0.0, 10.0, 0.0], [3.0, 10.0, 4.0]]);
        e.set_segment_length(&c, false, 0, 10.0).unwrap();
        let rc = routes(e.model()).into_iter().find(|r| r.name == c).unwrap();
        let q = rc.nodes[1];
        assert!(
            (q[0] - 6.0).abs() < 1e-6 && (q[2] - 8.0).abs() < 1e-6,
            "{q:?}"
        );
        assert!(e.set_segment_length(&c, false, 1, 2.0).is_err());
        assert!(e.set_segment_length(&c, false, 0, 0.0).is_err());
        // One undo step.
        e.doc.undo();
        let rc = routes(e.model()).into_iter().find(|r| r.name == c).unwrap();
        assert_eq!(rc.nodes[1], [3.0, 10.0, 4.0]);
    }

    /// The speed of a segment splits the belt at the segment's ends and gives the piece
    /// the new speed; the passage time of each segment is in the route's row.
    #[test]
    fn the_speed_of_a_segment_splits_the_belt_around_it() {
        let mut e = Editor::new("t");
        let a = belt(
            &mut e,
            &[
                [0.0, 0.0, 0.8],
                [4.0, 0.0, 0.8],
                [8.0, 0.0, 0.8],
                [12.0, 0.0, 0.8],
            ],
        );
        let r = routes(e.model()).into_iter().find(|r| r.name == a).unwrap();
        assert_eq!(r.segment_transit.len(), 3);
        let v = r.belt_speed;
        assert!((r.segment_transit[1] - 4.0 / v).abs() < 1e-9);
        let piece = e.set_segment_speed(&a, 1, 2.0 * v).unwrap();
        let rows = routes(e.model());
        assert_eq!(rows.len(), 3);
        let p = rows.iter().find(|r| r.name == piece).unwrap();
        assert_eq!(p.nodes, vec![[4.0, 0.0, 0.8], [8.0, 0.0, 0.8]]);
        assert!((p.belt_speed - 2.0 * v).abs() < 1e-9);
        assert!((p.segment_transit[0] - 2.0 / v).abs() < 1e-9);
        let first = rows.iter().find(|r| r.name == a).unwrap();
        assert_eq!(first.nodes.len(), 2);
        assert!((first.belt_speed - v).abs() < 1e-9);
        assert_eq!(first.outputs, vec![piece.clone()]);
        assert_eq!(p.outputs.len(), 1);
        // The first segment: only one split, the piece keeps the name.
        let mut e2 = Editor::new("t");
        let b = belt(
            &mut e2,
            &[[0.0, 0.0, 0.8], [4.0, 0.0, 0.8], [8.0, 0.0, 0.8]],
        );
        assert_eq!(e2.set_segment_speed(&b, 0, 0.5).unwrap(), b);
        assert_eq!(routes(e2.model()).len(), 2);
        assert!(e2.set_segment_speed(&b, 0, 0.0).is_err());
        // One undo step.
        e.doc.undo();
        assert_eq!(routes(e.model()).len(), 1);
    }

    /// A corner tighter than the minimum radius (a sharp one too) is listed with the radius
    /// it uses; rounding the corners puts the largest radius that fits, up to the one asked.
    #[test]
    fn tight_corners_are_listed_and_rounded() {
        let mut e = Editor::new("t");
        // A sharp corner at node 1, and node 2 between short segments (0,6 m on each side).
        let a = belt(
            &mut e,
            &[
                [0.0, 0.0, 0.8],
                [5.0, 0.0, 0.8],
                [5.0, 0.6, 0.8],
                [5.6, 0.6, 0.8],
                [5.6, 5.0, 0.8],
            ],
        );
        let r = routes(e.model()).into_iter().find(|r| r.name == a).unwrap();
        assert_eq!(
            r.tight.iter().map(|t| t.0).collect::<Vec<_>>(),
            vec![1, 2, 3]
        );
        assert!(r.tight.iter().all(|t| t.1 == 0.0));
        let n = e.round_corners(&a, false, 2.0).unwrap();
        assert_eq!(n, 3);
        let r = routes(e.model()).into_iter().find(|r| r.name == a).unwrap();
        // A right angle: the tangent is the radius, at most half of 0,6 m.
        assert!((r.radii[1] - 0.3).abs() < 1e-9, "{:?}", r.radii);
        assert!((r.radii[2] - 0.3).abs() < 1e-9, "{:?}", r.radii);
        // Still tighter than 0,8 m: the segments are too short.
        assert_eq!(r.tight.len(), 3);
        // Nothing more fits: nothing changes.
        assert_eq!(e.round_corners(&a, false, 2.0).unwrap(), 0);
        assert!(e.round_corners(&a, false, 0.0).is_err());
        // Room enough: the radius asked, and no warning.
        let b = belt(
            &mut e,
            &[[0.0, 10.0, 0.8], [5.0, 10.0, 0.8], [5.0, 15.0, 0.8]],
        );
        assert_eq!(e.round_corners(&b, false, BELT_MIN_RADIUS).unwrap(), 1);
        let r = routes(e.model()).into_iter().find(|r| r.name == b).unwrap();
        assert_eq!(r.radii[1], BELT_MIN_RADIUS);
        assert!(r.tight.is_empty());
        // A straight node is not a corner.
        let c = belt(
            &mut e,
            &[[0.0, 20.0, 0.8], [5.0, 20.0, 0.8], [9.0, 20.0, 0.8]],
        );
        let r = routes(e.model()).into_iter().find(|r| r.name == c).unwrap();
        assert!(r.tight.is_empty());
        assert_eq!(e.round_corners(&c, false, 1.0).unwrap(), 0);
    }
}
