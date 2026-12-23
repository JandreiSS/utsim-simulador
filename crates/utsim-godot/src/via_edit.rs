//! Vias de empilhadeira desenhadas por nós, sem tipos do Godot: os trechos da rede de
//! caminhos (`Model.network`) na ferramenta Trajeto, com curvas de raio pedido.
//!
//! Uma via é uma aresta da rede (`EdgeDef`): as pontas são nós da rede e os nós do meio são
//! os pontos `via` dela. Para as edições de [`crate::path_edit`], ela é um caminho como os
//! corredores ([`path_of`]); a escrita de volta ([`Editor::edit_via`]) move os nós da rede
//! nas pontas (e com eles as outras vias que chegam ali) e regrava os pontos do meio.

use std::borrow::Cow;
use std::collections::HashMap;

use utsim_edit::network::{NODE_BASE, edge_index};
use utsim_edit::{Command, EdgeDef, NodeDef};
use utsim_model::{Aisle, AisleKind, Model, PathNode};

use crate::document::Editor;
use crate::path_edit::{JOIN_TOL, d2, round_mm, round3};
use crate::texto::{fx, sx, tx, vx};

/// Raio mínimo de curva de uma via (m), medido no meio do veículo: o de uma empilhadeira
/// contrabalançada comum. É também o raio de desenho de partida.
pub const VIA_MIN_RADIUS: f64 = 1.5;
/// Rampa máxima de uma via (10 %).
pub const VIA_MAX_GRADE: f64 = 0.10;
/// Largura da via (m), a do piso pintado. A rede não tem largura: não se mostra nem se grava.
pub const VIA_WIDTH: f64 = 2.5;
/// Até quantos metros da linha um ponto conta como estando nela.
const ON_LINE: f64 = 0.02;

/// O nome de uma via na ferramenta Trajeto: os nós da rede das pontas.
pub fn via_name(from: &str, to: &str) -> String {
    format!("{from} → {to}")
}

/// A aresta com o nome de via `name`.
pub fn via_of<'a>(model: &'a Model, name: &str) -> Option<&'a EdgeDef> {
    // Every name lookup of an aisle or a belt passes here: no string is built for them.
    if !name.contains(" → ") {
        return None;
    }
    model
        .network
        .as_ref()?
        .edges
        .iter()
        .find(|e| via_name(&e.from, &e.to) == name)
}

fn as_path(e: &EdgeDef, from: [f64; 3], to: [f64; 3]) -> Aisle {
    let mut a = Aisle {
        name: via_name(&e.from, &e.to),
        kind: AisleKind::Forklift,
        points: Vec::with_capacity(e.via.len() + 2),
        width: VIA_WIDTH,
        two_way: e.two_way,
        secondary: false,
        profile: None,
        heights: Vec::new(),
        radii: Vec::new(),
        stair: false,
    };
    for (i, n) in e.path(from, to).iter().enumerate() {
        a.points.push([n.at[0], n.at[1]]);
        a.set_height(i, n.at[2]);
        a.set_radius(i, n.radius.unwrap_or(0.0));
    }
    a
}

/// As vias da rede como caminhos, na ordem das arestas (as de nó inexistente ficam fora).
pub fn vias(model: &Model) -> Vec<(&EdgeDef, Aisle)> {
    let Some(net) = &model.network else {
        return Vec::new();
    };
    let at: HashMap<&str, [f64; 3]> = net
        .nodes
        .iter()
        .map(|n| (n.name.as_str(), n.position))
        .collect();
    net.edges
        .iter()
        .filter_map(|e| {
            let (a, b) = (at.get(e.from.as_str())?, at.get(e.to.as_str())?);
            Some((e, as_path(e, *a, *b)))
        })
        .collect()
}

/// Os corredores e as vias, os caminhos que a ferramenta Trajeto mostra e edita.
pub fn all_paths(model: &Model) -> impl Iterator<Item = Cow<'_, Aisle>> {
    model
        .aisles
        .iter()
        .map(Cow::Borrowed)
        .chain(vias(model).into_iter().map(|(_, a)| Cow::Owned(a)))
}

/// O caminho `name`: um corredor ou uma via.
pub fn path_of(model: &Model, name: &str) -> Option<Aisle> {
    if let Some(a) = model.aisles.iter().find(|a| a.name == name) {
        return Some(a.clone());
    }
    let e = via_of(model, name)?;
    let net = model.network.as_ref()?;
    Some(as_path(e, net.position(&e.from)?, net.position(&e.to)?))
}

/// Já há uma aresta que faz o papel de `from -> to`?
fn taken(model: &Model, from: &str, to: &str, two_way: bool) -> bool {
    model.network.as_ref().is_some_and(|n| {
        n.edges.iter().any(|e| {
            (e.from == from && e.to == to)
                || (e.from == to && e.to == from && (e.two_way || two_way))
        })
    })
}

/// O ponto de `u -> v` à distância `d` de `u` em planta, com a altura do trecho ali.
fn towards(u: [f64; 3], v: [f64; 3], d: f64) -> [f64; 3] {
    let t = d / d2(u, v).max(1e-9);
    std::array::from_fn(|k| u[k] + (v[k] - u[k]) * t)
}

/// Os nós do meio antes e depois do ponto `q` da linha de `nodes`. Num arco, a quina vira
/// duas (as tangentes em `q` e nas pontas do arco), para as duas partes chegarem a `q` na
/// mesma direção.
fn halves(nodes: &[PathNode], q: [f64; 3]) -> (Vec<PathNode>, Vec<PathNode>) {
    let last = nodes.len() - 1;
    let inner = |r: std::ops::Range<usize>| -> Vec<PathNode> {
        nodes[r]
            .iter()
            .filter(|n| d2(n.at, q) > 1e-3)
            .cloned()
            .collect()
    };
    for i in 1..last {
        let Some(f) = utsim_nav::path3d::fillet(nodes, i) else {
            continue;
        };
        let turn = |p: [f64; 2]| {
            let (a, b) = (
                [p[0] - f.center[0], p[1] - f.center[1]],
                [q[0] - f.center[0], q[1] - f.center[1]],
            );
            (a[0] * b[1] - a[1] * b[0])
                .atan2(a[0] * b[0] + a[1] * b[1])
                .abs()
        };
        let off = ((q[0] - f.center[0]).hypot(q[1] - f.center[1]) - f.radius).abs();
        let (before, after) = (turn(f.start), turn(f.end));
        if off > ON_LINE || (before + after - f.angle).abs() > 1e-3 {
            continue;
        }
        let corner = nodes[i].at;
        // Where the tangent at `q` meets each straight, `t` metres past the arc's end.
        let meet = |end: [f64; 2], angle: f64, from: [f64; 3]| {
            let t = f.radius * (angle / 2.0).tan();
            let reach = d2([end[0], end[1], 0.0], from) + t;
            PathNode {
                at: round3(towards(from, corner, reach)),
                radius: nodes[i].radius,
            }
        };
        let (mut first, mut second) = (inner(1..i), Vec::new());
        if before > 1e-3 {
            first.push(meet(f.start, before, nodes[i - 1].at));
        }
        if after > 1e-3 {
            second.push(meet(f.end, after, nodes[i + 1].at));
        }
        second.extend(inner(i + 1..last));
        return (first, second);
    }
    let seg = |k: usize| {
        let (a, b) = (nodes[k].at, nodes[k + 1].at);
        utsim_nav::geom::point_segment([q[0], q[1]], [a[0], a[1]], [b[0], b[1]])
    };
    let k = (0..last)
        .min_by(|a, b| seg(*a).total_cmp(&seg(*b)))
        .unwrap_or(0);
    (inner(1..k + 1), inner(k + 1..last))
}

impl Editor {
    fn edge_of_via(&self, name: &str) -> Result<EdgeDef, String> {
        via_of(self.model(), name).cloned().ok_or_else(|| {
            fx(
                "godot-path-edit-nao_existe_o_caminho",
                &[("name", vx(&name))],
            )
        })
    }

    /// Edita a via como um caminho. As pontas continuam a ser os nós da rede: uma ponta
    /// movida leva o nó (e as outras vias dele). Um passo de desfazer.
    pub(crate) fn edit_via(
        &mut self,
        name: &str,
        f: impl FnOnce(&mut Aisle),
    ) -> Result<(), String> {
        let mut edge = self.edge_of_via(name)?;
        let mut a = path_of(self.model(), name).ok_or(tx("godot-rede-sem_rede"))?;
        let before = a.nodes();
        f(&mut a);
        if let Some(p) = a.problem() {
            return Err(p);
        }
        let nodes = a.nodes();
        let last = nodes.len() - 1;
        let mut batch = Vec::new();
        for (node, old, new) in [
            (&edge.from, before[0].at, nodes[0].at),
            (&edge.to, before[before.len() - 1].at, nodes[last].at),
        ] {
            if old != new {
                batch.push(Command::MoveNode {
                    name: node.clone(),
                    position: round3(new),
                });
            }
        }
        let (from, to) = (edge.from.clone(), edge.to.clone());
        edge.via = nodes[1..last].to_vec();
        batch.push(Command::SetEdge { from, to, edge });
        self.apply(Command::Batch(batch))
    }

    /// O nó da rede no ponto `p`: o que já está ali, um novo que divide a via que passa por
    /// `p`, ou um novo solto.
    fn via_end(&mut self, p: [f64; 3]) -> Result<String, String> {
        if let Some(n) = self.via_node_at(p) {
            return Ok(n);
        }
        match self.via_through(p) {
            Some(name) => self.split_via_at(&name, p),
            None => {
                let name = self.doc.unique_node_name(NODE_BASE);
                self.apply(Command::AddNode(NodeDef {
                    name: name.clone(),
                    position: p,
                }))?;
                Ok(name)
            }
        }
    }

    fn via_node_at(&self, p: [f64; 3]) -> Option<String> {
        let net = self.model().network.as_ref()?;
        net.nodes
            .iter()
            .find(|n| d2(n.position, p) < JOIN_TOL && (n.position[2] - p[2]).abs() < JOIN_TOL)
            .map(|n| n.name.clone())
    }

    /// A via cuja linha passa por `p`.
    fn via_through(&self, p: [f64; 3]) -> Option<String> {
        vias(self.model()).into_iter().find_map(|(_, a)| {
            let on = a.centerline().windows(2).any(|w| {
                let d = utsim_nav::geom::point_segment(
                    [p[0], p[1]],
                    [w[0][0], w[0][1]],
                    [w[1][0], w[1][1]],
                );
                let (lo, hi) = (w[0][2].min(w[1][2]), w[0][2].max(w[1][2]));
                d < ON_LINE && p[2] > lo - JOIN_TOL && p[2] < hi + JOIN_TOL
            });
            on.then_some(a.name)
        })
    }

    /// Via nova pelos `points`, com os raios por nó. Cada ponta (e cada nó do meio) que cai
    /// num nó da rede se liga a ele; na linha de outra via, a divide ali com um nó novo. Os
    /// outros nós do meio são só pontos da via. Um passo de desfazer; devolve o nome da via
    /// (da última, quando o desenho passou por nós da rede e deu mais de uma).
    pub fn add_via(
        &mut self,
        points: &[[f64; 3]],
        radii: &[f64],
        two_way: bool,
    ) -> Result<String, String> {
        let mut nodes: Vec<PathNode> = Vec::new();
        for (i, p) in points.iter().enumerate() {
            let at = round3(*p);
            if nodes.last().is_none_or(|n| n.at != at) {
                nodes.push(PathNode {
                    at,
                    radius: radii.get(i).copied().filter(|r| *r > 0.0).map(round_mm),
                });
            }
        }
        if nodes.len() < 2 {
            return Err(tx("godot-path-edit-a_via_precisa_de_ao_menos").into());
        }
        self.group(|e| {
            let mut from = e.via_end(nodes[0].at)?;
            let mut via: Vec<PathNode> = Vec::new();
            let mut made = String::new();
            let last = nodes.len() - 1;
            for (i, n) in nodes.iter().enumerate().skip(1) {
                let joins =
                    i == last || e.via_node_at(n.at).is_some() || e.via_through(n.at).is_some();
                if !joins {
                    via.push(n.clone());
                    continue;
                }
                let to = e.via_end(n.at)?;
                // Back to the same node, or beside a way that already joins the two: a
                // node of the network in the middle keeps the two ways apart.
                if (from == to || taken(e.model(), &from, &to, two_way)) && !via.is_empty() {
                    let k = via.len() / 2;
                    let mid = e.via_end(via[k].at)?;
                    e.add_edge_by(&from, &mid, two_way, via[..k].to_vec())?;
                    via.drain(..=k);
                    from = mid;
                }
                e.add_edge_by(&from, &to, two_way, std::mem::take(&mut via))?;
                made = via_name(&from, &to);
                from = to;
            }
            Ok(made)
        })
    }

    fn add_edge_by(
        &mut self,
        from: &str,
        to: &str,
        two_way: bool,
        via: Vec<PathNode>,
    ) -> Result<(), String> {
        if from == to {
            return Err(tx("godot-rede-trecho_mesmo_no").into());
        }
        self.apply(Command::AddEdge(EdgeDef {
            from: from.to_string(),
            to: to.to_string(),
            two_way,
            capacity: None,
            via,
        }))
    }

    /// Divide a via `name` no ponto `p` da linha dela, com um nó novo da rede ali; devolve
    /// o nome do nó. As duas partes ficam com o sentido e a capacidade da via.
    fn split_via_at(&mut self, name: &str, p: [f64; 3]) -> Result<String, String> {
        let edge = self.edge_of_via(name)?;
        let path = path_of(self.model(), name).ok_or(tx("godot-rede-sem_rede"))?;
        let p = round3(p);
        let (first, second) = halves(&path.nodes(), p);
        let node = self.doc.unique_node_name(NODE_BASE);
        self.apply(Command::Batch(vec![
            Command::RemoveEdge {
                from: edge.from.clone(),
                to: edge.to.clone(),
            },
            Command::AddNode(NodeDef {
                name: node.clone(),
                position: p,
            }),
            Command::AddEdge(EdgeDef {
                to: node.clone(),
                via: first,
                ..edge.clone()
            }),
            Command::AddEdge(EdgeDef {
                from: node.clone(),
                via: second,
                ..edge
            }),
        ]))?;
        Ok(node)
    }

    /// O nó do meio `index` da via vira um nó da rede (onde os veículos entram e outras vias
    /// chegam), e a via vira duas; devolve o nome da segunda. O nó fica no meio da curva
    /// dele, se ela tem raio.
    pub fn split_via(&mut self, name: &str, index: usize) -> Result<String, String> {
        let to = self.edge_of_via(name)?.to;
        let nodes = path_of(self.model(), name)
            .ok_or(tx("godot-rede-sem_rede"))?
            .nodes();
        if index == 0 || index + 1 >= nodes.len() {
            return Err(tx("godot-path-edit-divida_num_no_do_meio").into());
        }
        let mut at = nodes[index].at;
        if let Some(f) = utsim_nav::path3d::fillet(&nodes, index) {
            // From the centre through the corner: the middle of the arc.
            let c = [f.center[0], f.center[1], at[2]];
            at = towards(c, at, f.radius);
        }
        let node = self.split_via_at(name, at)?;
        Ok(via_name(&node, &to))
    }

    /// Vira a via ao contrário; devolve o nome novo.
    pub fn reverse_via(&mut self, name: &str) -> Result<String, String> {
        let e = self.edge_of_via(name)?;
        self.reverse_edge(&e.from, &e.to)?;
        Ok(via_name(&e.to, &e.from))
    }

    /// Apaga a via inteira. Os nós da rede das pontas saem junto quando nenhuma outra via
    /// chega neles.
    pub fn remove_via(&mut self, name: &str) -> Result<(), String> {
        let e = self.edge_of_via(name)?;
        let mut batch = vec![Command::RemoveEdge {
            from: e.from.clone(),
            to: e.to.clone(),
        }];
        for n in [e.from, e.to] {
            if self.via_degree(&n) == 1 {
                batch.push(Command::RemoveNode { name: n });
            }
        }
        self.apply(Command::Batch(batch))
    }

    /// Quantas vias chegam ao nó da rede `node`.
    fn via_degree(&self, node: &str) -> usize {
        self.model().network.as_ref().map_or(0, |n| {
            n.edges
                .iter()
                .filter(|e| e.from == node || e.to == node)
                .count()
        })
    }

    /// A via que continua `name` e pode virar uma só com ela: num nó onde só as duas chegam,
    /// com o mesmo sentido e a mesma capacidade. Devolve a via única e o que sai:
    /// `(aresta nova, a outra, o nó do meio)`.
    fn via_joint(&self, name: &str) -> Option<(EdgeDef, EdgeDef, String)> {
        let m = self.model();
        let net = m.network.as_ref()?;
        let e = via_of(m, name)?;
        [&e.to, &e.from].into_iter().find_map(|node| {
            if self.via_degree(node) != 2 {
                return None;
            }
            let o = net
                .edges
                .iter()
                .find(|x| *x != e && (x.from == *node || x.to == *node))?;
            if o.two_way != e.two_way || o.capacity != e.capacity {
                return None;
            }
            let at_end = *node == e.to;
            // The other one, going the same way as `e` through the node.
            let same_way = if at_end {
                o.from == *node
            } else {
                o.to == *node
            };
            if !same_way && !e.two_way {
                return None;
            }
            let other = if same_way { o.clone() } else { o.reversed() };
            let (a, b) = if at_end { (e, &other) } else { (&other, e) };
            if a.from == b.to {
                return None;
            }
            // Another way between the two far ends would be the same edge twice.
            if taken(m, &a.from, &b.to, e.two_way) {
                return None;
            }
            let mut via = a.via.clone();
            via.push(PathNode::new(net.position(node)?));
            via.extend(b.via.iter().cloned());
            let whole = EdgeDef {
                from: a.from.clone(),
                to: b.to.clone(),
                via,
                ..e.clone()
            };
            Some((whole, o.clone(), node.clone()))
        })
    }

    pub(crate) fn via_partner(&self, name: &str) -> Option<String> {
        self.via_joint(name)
            .map(|(_, o, _)| via_name(&o.from, &o.to))
    }

    /// Junta a via `name` com a que a continua ([`Editor::via_partner`]): o nó da rede entre
    /// as duas vira um ponto da via. Devolve o nome da via única.
    pub(crate) fn join_vias(&mut self, name: &str) -> Result<String, String> {
        let (whole, _, node) = self
            .via_joint(name)
            .ok_or(tx("godot-path-edit-nenhum_trajeto_comeca_onde_este"))?;
        let made = via_name(&whole.from, &whole.to);
        // The node takes its two edges with it.
        self.apply(Command::Batch(vec![
            Command::RemoveNode { name: node },
            Command::AddEdge(whole),
        ]))?;
        Ok(made)
    }

    /// O sentido (`two_way`) e a capacidade (0: sem limite) da via.
    pub fn set_via(&mut self, name: &str, two_way: bool, capacity: usize) -> Result<(), String> {
        let e = self.edge_of_via(name)?;
        self.set_edge(&e.from, &e.to, two_way, capacity)
    }
}

/// O erro das edições que não servem a uma via.
pub(crate) fn not_for_via(name: &str) -> String {
    fx(
        "godot-path-edit-isto_nao_serve_a_uma_via",
        &[("name", sx(name.to_string()))],
    )
}

/// `name` é uma via da rede?
pub(crate) fn is_via(model: &Model, name: &str) -> bool {
    via_of(model, name).is_some_and(|e| {
        model
            .network
            .as_ref()
            .and_then(|n| edge_index(n, &e.from, &e.to))
            .is_some()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::path_edit::{node_near, segment_near, snap};

    const O: [f64; 3] = [0.0, 0.0, 0.0];

    fn corner(e: &mut Editor) -> String {
        e.add_via(
            &[O, [10.0, 0.0, 0.0], [10.0, 10.0, 0.0]],
            &[0.0, 4.0, 0.0],
            true,
        )
        .unwrap()
    }

    fn net(e: &Editor) -> (usize, usize) {
        e.model()
            .network
            .as_ref()
            .map_or((0, 0), |n| (n.nodes.len(), n.edges.len()))
    }

    fn length(e: &Editor, name: &str) -> f64 {
        path_of(e.model(), name).unwrap().length()
    }

    const LEN: f64 = 12.0 + 2.0 * std::f64::consts::PI;

    #[test]
    fn a_drawn_via_is_one_edge_with_its_curve_and_one_undo_step() {
        let mut e = Editor::new("t");
        let name = corner(&mut e);
        assert_eq!(net(&e), (2, 1));
        let edge = via_of(e.model(), &name).unwrap();
        assert_eq!(edge.via, vec![PathNode::curved([10.0, 0.0, 0.0], 4.0)]);
        assert!((length(&e, &name) - LEN).abs() < 2e-3);
        let rows = crate::network_edit::edges(e.model());
        assert!((rows[0].length - LEN).abs() < 2e-3);
        assert!(rows[0].line.len() > 10);
        assert!(e.doc.undo());
        assert_eq!(net(&e), (0, 0));
        assert!(e.add_via(&[O, O], &[], true).is_err());
    }

    #[test]
    fn the_path_edits_work_on_a_via_and_the_ends_move_the_network_nodes() {
        let mut e = Editor::new("t");
        let name = corner(&mut e);
        // Another way from the same end goes along with it.
        let other = e
            .add_via(&[[10.0, 10.0, 0.0], [20.0, 10.0, 0.0]], &[], true)
            .unwrap();
        assert_eq!(net(&e), (3, 2));
        e.set_route_node(&name, true, 2, [10.0, 12.0, 0.0]).unwrap();
        assert_eq!(path_of(e.model(), &other).unwrap().points[0], [10.0, 12.0]);
        e.set_route_radius(&name, true, 1, 2.0).unwrap();
        e.insert_route_node(&name, true, 0, [5.0, 0.0, 0.0])
            .unwrap();
        assert_eq!(via_of(e.model(), &name).unwrap().via.len(), 2);
        assert_eq!(
            node_near(e.model(), [5.1, 0.0, 0.0], 0.5),
            Some((name.clone(), 1, true))
        );
        assert_eq!(
            segment_near(e.model(), [2.0, 0.1, 0.0], 0.5),
            Some((name.clone(), 0, true))
        );
        e.remove_route_node(&name, true, 1).unwrap();
        // The ends are nodes of the network.
        assert!(e.remove_route_node(&name, true, 0).is_err());
        assert!(e.cut_segment(&name, true, 0).is_err());
        assert!(e.set_stair(&name, true).is_err());
        e.move_route(&name, true, [1.0, 0.0, 0.0]).unwrap();
        assert_eq!(path_of(e.model(), &name).unwrap().points[0], [1.0, 0.0]);
        let s = snap(e.model(), [1.1, 0.1, 0.0], 0.5, 0.4, None, None);
        assert_eq!((s.what, s.at), ("caminho", [1.0, 0.0, 0.0]));
        let side = e.parallel(&name, true, 2.0).unwrap();
        assert_ne!(side, name);
        assert_eq!(net(&e), (5, 3));
    }

    #[test]
    fn a_via_that_ends_on_another_splits_it_with_a_node() {
        let mut e = Editor::new("t");
        let main = e.add_via(&[O, [10.0, 0.0, 0.0]], &[], false).unwrap();
        e.set_via(&main, false, 2).unwrap();
        e.add_via(&[[5.0, 5.0, 0.0], [5.0, 0.0, 0.0]], &[], true)
            .unwrap();
        assert_eq!(net(&e), (4, 3));
        let n = e.model().network.as_ref().unwrap();
        // The halves keep the direction and the capacity.
        let halves: Vec<_> = n.edges.iter().filter(|x| !x.two_way).collect();
        assert_eq!(halves.len(), 2);
        assert!(halves.iter().all(|x| x.capacity == Some(2)));
        assert_eq!(halves[0].to, halves[1].from);
        // One undo takes the new way and gives the old one back whole.
        assert!(e.doc.undo());
        assert_eq!(net(&e), (2, 1));
    }

    #[test]
    fn a_via_through_a_node_joins_it_and_a_loop_gets_a_node() {
        let mut e = Editor::new("t");
        e.add_via(&[[5.0, 0.0, 0.0], [5.0, 5.0, 0.0]], &[], true)
            .unwrap();
        e.add_via(
            &[O, [5.0, 0.0, 0.0], [10.0, 0.0, 0.0]],
            &[0.0, 2.0, 0.0],
            true,
        )
        .unwrap();
        assert_eq!(net(&e), (4, 3));
        let mut e = Editor::new("t");
        e.add_via(
            &[O, [6.0, 0.0, 0.0], [6.0, 6.0, 0.0], [0.0, 6.0, 0.0], O],
            &[0.0, 1.5, 1.5, 1.5, 0.0],
            false,
        )
        .unwrap();
        assert_eq!(net(&e), (2, 2));
        // Beside a way that already joins the two nodes.
        let mut e = Editor::new("t");
        e.add_via(&[O, [8.0, 0.0, 0.0]], &[], true).unwrap();
        e.add_via(
            &[O, [4.0, 3.0, 0.0], [8.0, 0.0, 0.0]],
            &[0.0, 2.0, 0.0],
            true,
        )
        .unwrap();
        assert_eq!(net(&e), (3, 3));
    }

    #[test]
    fn splitting_in_the_curve_keeps_the_line_and_joining_undoes_it() {
        let mut e = Editor::new("t");
        let name = corner(&mut e);
        let second = e.split_via(&name, 1).unwrap();
        assert_eq!(net(&e), (3, 2));
        let first = via_name(
            &via_of(e.model(), &name).map_or_else(
                || crate::network_edit::edges(e.model())[0].from.clone(),
                |x| x.from.clone(),
            ),
            &via_of(e.model(), &second).unwrap().from.clone(),
        );
        // The node is on the arc and both parts leave it along the tangent there.
        let (a, b) = (
            path_of(e.model(), &first).unwrap().centerline(),
            path_of(e.model(), &second).unwrap().centerline(),
        );
        let mid = a[a.len() - 1];
        let r = (mid[0] - 6.0).hypot(mid[1] - 4.0);
        assert!((r - 4.0).abs() < 2e-3, "{mid:?}");
        let (p, q) = (a[a.len() - 2], b[1]);
        let cross = (mid[0] - p[0]) * (q[1] - mid[1]) - (mid[1] - p[1]) * (q[0] - mid[0]);
        assert!(cross.abs() < 0.02, "{cross}");
        let total = length(&e, &first) + length(&e, &second);
        assert!((total - LEN).abs() < 0.3, "{total} {LEN}");
        // Joining: one way again, and one that cannot be joined says so.
        assert_eq!(
            e.join_partner(&second, true).as_deref(),
            Some(first.as_str())
        );
        let whole = e.join_routes(&second, true).unwrap();
        assert_eq!(whole, name);
        assert_eq!(net(&e), (2, 1));
        assert!(e.join_routes(&whole, true).is_err());
        assert!(e.split_via(&whole, 0).is_err());
    }

    #[test]
    fn a_via_turns_around_with_its_curve_and_goes_with_its_loose_nodes() {
        let mut e = Editor::new("t");
        let name = e
            .add_via(
                &[O, [6.0, 0.0, 0.0], [6.0, 6.0, 0.0], [9.0, 9.0, 0.0]],
                &[0.0, 1.5, 2.0, 0.0],
                false,
            )
            .unwrap();
        let before = path_of(e.model(), &name).unwrap().points;
        let back = e.reverse_via(&name).unwrap();
        assert_ne!(back, name);
        let mut after = path_of(e.model(), &back).unwrap().points;
        after.reverse();
        assert_eq!(after, before);
        let beside = e
            .add_via(&[[9.0, 9.0, 0.0], [12.0, 9.0, 0.0]], &[], true)
            .unwrap();
        e.remove_via(&back).unwrap();
        assert_eq!(net(&e), (2, 1));
        e.remove_via(&beside).unwrap();
        assert_eq!(net(&e), (0, 0));
        assert!(e.remove_via(&beside).is_err());
    }
}
