//! The editing core behind `UtsimDocument`, with no Godot types: a
//! [`utsim_edit::Document`] plus what the editor keeps between calls (the clipboard and
//! its paste count, the starting positions of a drag) and the views the Godot side
//! draws (objects, connections with their port numbers, properties as a schema).
//!
//! Every change is a [`Command`] applied by the document, so it is validated and undone
//! like in the Bevy editor; operations on several objects come from
//! [`utsim_edit::arrange`] as one `Batch`, so they are one undo step.
//!
//! Positions are model coordinates here (`x`, `y` on the floor plan, `z` up); `lib.rs`
//! converts from and to Godot coordinates with [`crate::coords`].

use crate::texto::{fx, sx, tx, vx};
use std::path::Path;

use utsim_core::RunReport;
use utsim_edit::abas;
use utsim_edit::arrange::{self, Align, Axis, Clipboard};
use utsim_edit::{Command, Document, FieldSource, Issue, PaletteEntry};
use utsim_model::replay::{Replay, ReplayBlock, kind_name};
use utsim_model::{Model, ObjectKind, VisualDef, is_mobile};

use crate::schema::{self, Field, Value};

/// Undo key of a drag (consecutive moves merge into one step).
const DRAG_KEY: &str = "arrastar";

/// Undo key of a turn of the rotate handle.
const TURN_KEY: &str = "girar";

/// `deg` brought to [0, 360), rounded to a millionth of a degree (so 90 + 270 is 0, not
/// a hair under 360).
pub fn normal_degrees(deg: f64) -> f64 {
    let d = (deg.rem_euclid(360.0) * 1e6).round() / 1e6;
    if d >= 360.0 { 0.0 } else { d + 0.0 }
}

/// The heading a belt is drawn with when it has no `visual.yaw`: towards the object its
/// first outgoing connection reaches (degrees in [0, 360), counter-clockwise seen from
/// above; 0 without a connection), as the scene and the navigation draw it. `None` for
/// the other kinds.
pub fn belt_heading(model: &Model, obj: &utsim_model::ObjectDef) -> Option<f64> {
    if !matches!(obj.kind, ObjectKind::Conveyor { .. }) {
        return None;
    }
    let to = model
        .connections
        .iter()
        .find(|(f, _)| *f == obj.name)
        .and_then(|(_, t)| model.objects.iter().find(|o| &o.name == t));
    Some(to.map_or(0.0, |q| {
        let (dx, dy) = (
            q.position[0] - obj.position[0],
            q.position[1] - obj.position[1],
        );
        if dx.abs() + dy.abs() > 1e-9 {
            normal_degrees(dy.atan2(dx).to_degrees())
        } else {
            0.0
        }
    }))
}

/// The turn of `obj` as drawn (degrees in [0, 360)): its `visual.yaw`; unset, a belt's
/// [`belt_heading`] and 0 for the others.
pub fn yaw_of(model: &Model, obj: &utsim_model::ObjectDef) -> f64 {
    match obj
        .visual
        .as_ref()
        .and_then(|v| v.yaw)
        .filter(|y| y.is_finite())
    {
        Some(y) => normal_degrees(y),
        None => belt_heading(model, obj).unwrap_or(0.0),
    }
}

/// The `visual` of `obj` turned to `degrees` (brought to [0, 360)). 0 clears `visual.yaw`
/// (a belt keeps `Some(0.0)`: unset, it would follow its connection again), and no
/// `visual` is left when nothing else of it is set (the file stays tidy).
pub fn turned_visual(obj: &utsim_model::ObjectDef, degrees: f64) -> Option<VisualDef> {
    let d = normal_degrees(degrees);
    let belt = matches!(obj.kind, ObjectKind::Conveyor { .. });
    let mut v: VisualDef = obj.visual.clone().unwrap_or_default();
    v.yaw = (belt || d != 0.0).then_some(d);
    (v != VisualDef::default()).then_some(v)
}

/// The command that turns `obj` to `degrees` ([`turned_visual`]).
pub fn yaw_command(obj: &utsim_model::ObjectDef, degrees: f64) -> Command {
    Command::SetVisual {
        name: obj.name.clone(),
        visual: turned_visual(obj, degrees),
    }
}

/// Offset of the `n`-th paste (n >= 1) of the same clipboard: two metres right and two
/// down per paste, so the copies do not land on top of each other (the Bevy editor's).
pub fn paste_offset(n: u32) -> [f64; 3] {
    let k = 2.0 * n.max(1) as f64;
    [k, -k, 0.0]
}

/// Default sampling interval of the content series: about 200 points over the
/// statistics window, rounded to 1, 2 or 5 times a power of ten (the Bevy results
/// window's choice).
pub fn default_sample_interval(stop_time: f64, warmup: f64) -> f64 {
    let span = (stop_time - warmup).max(1e-9);
    let raw = span / 200.0;
    let p = 10f64.powf(raw.log10().floor());
    [1.0, 2.0, 5.0, 10.0]
        .into_iter()
        .map(|m| m * p)
        .find(|v| *v >= raw)
        .unwrap_or(raw)
}

/// Default number of histogram bins.
pub const DEFAULT_HISTOGRAM_BINS: usize = 20;

/// Library entry of a stack: a `Queue` with `discipline: Lifo` (the Godot library adds
/// it right after "Fila", which stays FIFO).
pub const STACK_ID: &str = "QueueLifo";

/// The names the Godot editor gives the core kinds, the usual ones of discrete-event
/// simulation: library id, label (Portuguese; [`library_label`] gives the language of now)
/// and the base of the names of new objects (`fonte`, `fonte_2`...). The model file is
/// not touched: the kinds stay `Source`, `Queue`... and an object keeps the name it has.
pub const KIND_NAMES: [(&str, &str, &str); 6] = [
    ("Source", "Fonte", "fonte"),
    ("Queue", "Fila", "fila"),
    ("Processor", "Processador", "processador"),
    ("Combiner", "Combinador", "combinador"),
    ("Separator", "Separador", "separador"),
    ("Rack", "Rack", "rack"),
];

/// The object library of the Godot editor: [`utsim_edit::PALETTE`] with the names of
/// [`KIND_NAMES`]. The queue is one entry: FIFO or LIFO is its "Política de acesso", not
/// a second entry. `STACK_ID` still adds a LIFO queue (older scripts), but is not listed.
pub fn palette() -> Vec<PaletteEntry> {
    utsim_edit::PALETTE
        .into_iter()
        .map(|e| match KIND_NAMES.iter().find(|k| k.0 == e.id) {
            Some((_, label, name_base)) => PaletteEntry {
                label,
                name_base,
                ..e
            },
            None => e,
        })
        .chain(path_tools())
        .collect()
}

/// The label of a library entry in the language of now: the core kinds by
/// [`crate::schema`]'s names (the same word in the library, the model tree and the
/// properties), the rest as the family names them.
pub fn library_label(id: &str, label: &str) -> String {
    let key = match id {
        "Source" => "godot-objeto-fonte",
        "Queue" | STACK_ID => "godot-objeto-fila",
        "Processor" => "godot-objeto-processador",
        "Combiner" => "godot-objeto-combinador",
        "Separator" => "godot-objeto-separador",
        "Sink" => "godot-objeto-saida",
        "Rack" => "godot-objeto-rack",
        crate::path_edit::BELT_SIMPLE => "godot-gd-esteira-desenhada",
        crate::path_edit::BELT_CHANNELED => "godot-gd-esteira-com-canaletas",
        crate::path_edit::FLOOR_PATH => "godot-gd-caminho-no-piso",
        crate::path_edit::VIA => "godot-gd-via-de-empilhadeira",
        _ => return utsim_edit::texto::rotulo_de(id, label).to_owned(),
    };
    tx(key).to_owned()
}

/// As quatro ferramentas de desenho por nós ([`crate::path_edit`]): não se colocam com um
/// clique, armam a ferramenta "trajeto" (cada clique põe um nó).
fn path_tools() -> [PaletteEntry; 4] {
    let belt = |id, label, name_base| PaletteEntry {
        id,
        kind: "Conveyor",
        label,
        category: utsim_edit::CATEGORIES[2],
        name_base,
        asset: None,
    };
    [
        belt(
            crate::path_edit::BELT_SIMPLE,
            "Esteira desenhada",
            "esteira",
        ),
        belt(
            crate::path_edit::BELT_CHANNELED,
            "Esteira com canaletas",
            "esteira_canaletas",
        ),
        belt(
            crate::path_edit::FLOOR_PATH,
            "Corredor desenhado",
            "caminho",
        ),
        belt(crate::path_edit::VIA, "Via de empilhadeira", "via"),
    ]
}

pub fn palette_entry(id: &str) -> Option<PaletteEntry> {
    if id == STACK_ID {
        let mut e = palette().into_iter().find(|e| e.id == "Queue")?;
        e.id = STACK_ID;
        return Some(e);
    }
    palette().into_iter().find(|e| e.id == id)
}

/// The command that adds an object of library entry `id` called `name` at `position`
/// (one undo step), or `None` for an unknown entry.
pub fn add_command(id: &str, name: &str, position: [f64; 3]) -> Option<Command> {
    if id == STACK_ID {
        let queue = utsim_edit::from_palette("Queue", name, position)?;
        return Some(Command::Batch(vec![
            Command::Add(Box::new(queue)),
            Command::Set {
                key: format!("{name}.discipline"),
                value: "Lifo".into(),
            },
        ]));
    }
    let object = utsim_edit::from_palette(id, name, position)?;
    Some(Command::Add(Box::new(object)))
}

/// Mobile resources are not wired by ports: the message shown when the user tries to
/// connect one (`None` for ordinary blocks).
pub fn connect_blocked(kind: &str) -> Option<&'static str> {
    match kind {
        "Transporter" | "Dispatcher" => {
            Some(tx("godot-document-transportadores_e_despachantes_nao_usam"))
        }
        _ => None,
    }
}

/// Snaps `v` to a grid of `step` (no snapping when `step` is not positive). Never
/// returns `-0.0`.
pub fn snap_to(v: f64, step: f64) -> f64 {
    if step.is_finite() && step > 0.0 {
        (v / step).round() * step + 0.0
    } else {
        v + 0.0
    }
}

/// One object as the editor lists and draws it.
#[derive(Clone, Debug, PartialEq)]
pub struct ObjectRow {
    pub name: String,
    pub kind: &'static str,
    pub kind_label: &'static str,
    pub position: [f64; 3],
    pub mobile: bool,
    /// Problems attached to this object.
    pub problems: usize,
    pub warnings: usize,
}

/// One connection: `port` is its number among the outputs of `from` (1, 2...), the
/// order the output rule uses.
#[derive(Clone, Debug, PartialEq)]
pub struct ConnectionRow {
    pub from: String,
    pub to: String,
    pub port: usize,
    /// The source hands its items to a transporter: the link is only logical flow.
    pub logical: bool,
}

/// Everything the properties panel shows for one object.
#[derive(Clone, Debug, PartialEq)]
pub struct Properties {
    pub name: String,
    pub kind: &'static str,
    pub kind_label: &'static str,
    pub fields: Vec<Field>,
    pub problems: Vec<String>,
    pub warnings: Vec<String>,
    /// Destinations of the outgoing connections, in port order.
    pub outputs: Vec<String>,
    /// Sources of the incoming connections.
    pub inputs: Vec<String>,
}

/// The editor state of one open model.
pub struct Editor {
    pub doc: Document,
    clipboard: Clipboard,
    /// Pastes of the current clipboard so far (each one lands further away).
    pastes: u32,
    /// Positions at the start of the current drag.
    drag: Vec<(String, [f64; 3])>,
    /// While set, the commands applied merge into one undo step (`group`).
    group: Option<String>,
}

impl Default for Editor {
    fn default() -> Self {
        Editor::new("novo_modelo")
    }
}

impl Editor {
    pub fn new(name: &str) -> Editor {
        Editor::with(Document::new(name))
    }

    pub fn open(path: &Path) -> Result<Editor, String> {
        Document::open(path)
            .map(Editor::with)
            .map_err(|e| crate::arquivo_ruim::modelo(&e))
    }

    fn with(doc: Document) -> Editor {
        Editor {
            doc,
            clipboard: Clipboard::default(),
            pastes: 0,
            drag: Vec::new(),
            group: None,
        }
    }

    /// Runs `f` with every command it applies merged into a single undo step.
    pub fn group<T>(
        &mut self,
        f: impl FnOnce(&mut Editor) -> Result<T, String>,
    ) -> Result<T, String> {
        self.doc.end_gesture();
        let before = self.doc.revision();
        self.group = Some(format!("grupo:{before}"));
        let r = f(self);
        self.group = None;
        // A group that failed half way leaves nothing behind.
        if r.is_err() && self.doc.revision() != before {
            self.doc.undo();
        }
        self.doc.end_gesture();
        r
    }

    pub fn model(&self) -> &Model {
        self.doc.model()
    }

    pub fn apply(&mut self, command: Command) -> Result<(), String> {
        match self.group.clone() {
            Some(key) => self.doc.apply_coalescing(command, Some(&key)),
            None => self.doc.apply(command),
        }
    }

    /// The drag of the Equipe tool from `from` to `to` (`docs/plano_chegadas_e_equipes_3d.md`,
    /// E1b), one undo step; returns what changed, in a sentence:
    /// - dispatcher → transporter: the member joins the team, or leaves it;
    /// - object → transporter or dispatcher: who carries its items out (`transport`), or,
    ///   with `operators` and a processor, where its operators come from; the same drag
    ///   again clears it.
    pub fn team_link(&mut self, from: &str, to: &str, operators: bool) -> Result<String, String> {
        use utsim_edit::teams;
        let model = self.model();
        let find = |n: &str| {
            model
                .objects
                .iter()
                .find(|o| o.name == n)
                .ok_or_else(|| fx("godot-document-objeto_nao_existe", &[("n", vx(&n))]))
        };
        let (a, b) = (find(from)?, find(to)?);
        if from == to {
            return Err(tx("godot-document-arraste_de_um_objeto_ate").into());
        }
        let (command, said) = match (&a.kind, &b.kind) {
            (ObjectKind::Dispatcher { team, .. }, ObjectKind::Transporter { .. }) => {
                let leaving = team.iter().any(|m| m == to);
                (
                    teams::team_toggle(model, from, to)?,
                    if leaving {
                        fx(
                            "godot-document-saiu_da_equipe_de",
                            &[("to", vx(&to)), ("from", vx(&from))],
                        )
                    } else {
                        fx(
                            "godot-document-entrou_na_equipe_de",
                            &[("to", vx(&to)), ("from", vx(&from))],
                        )
                    },
                )
            }
            (ObjectKind::Processor { operators: op, .. }, _) if operators => {
                let same = op.as_ref().is_some_and(|o| o.team == to);
                let new = (!same).then(|| {
                    // A new request: one operator for setup and process (the defaults).
                    let mut o = match op.clone() {
                        Some(o) => o,
                        None => ron::from_str(r#"(team: "")"#).expect("default operators"),
                    };
                    o.team = to.to_owned();
                    o
                });
                (
                    teams::set_operators(model, from, new.as_ref())?,
                    if same {
                        fx(
                            "godot-document-nao_pede_mais_operadores_de",
                            &[("from", vx(&from)), ("to", vx(&to))],
                        )
                    } else {
                        fx(
                            "godot-document-pede_operadores_de",
                            &[("from", vx(&from)), ("to", vx(&to))],
                        )
                    },
                )
            }
            (_, ObjectKind::Transporter { .. } | ObjectKind::Dispatcher { .. }) => {
                let same = a.transport.as_deref() == Some(to);
                (
                    teams::set_transport(model, from, (!same).then_some(to))?,
                    if same {
                        fx(
                            "godot-document-nao_pede_mais_transporte_a",
                            &[("from", vx(&from)), ("to", vx(&to))],
                        )
                    } else {
                        fx(
                            "godot-document-pede_transporte_a",
                            &[("from", vx(&from)), ("to", vx(&to))],
                        )
                    },
                )
            }
            _ => {
                return Err(tx("godot-document-arraste_do_despachante_a_um").into());
            }
        };
        self.apply(command)?;
        Ok(said)
    }

    /// Switches on the content series (`run.sample_interval`, from the simulated time)
    /// and the histograms (`run.histogram_bins`) that the model leaves off, as one undo
    /// step. Returns the values written (`None` for one already on); an error when both
    /// were on.
    pub fn enable_samples(&mut self) -> Result<(Option<f64>, Option<usize>), String> {
        let run = &self.model().run;
        let interval = run
            .sample_interval
            .is_none()
            .then(|| default_sample_interval(run.stop_time, run.warmup));
        let bins = run
            .histogram_bins
            .is_none()
            .then_some(DEFAULT_HISTOGRAM_BINS);
        let mut all = Vec::new();
        if let Some(v) = interval {
            all.push(Command::Set {
                key: "run.sample_interval".into(),
                value: format!("Some({})", crate::ron_text::float(v)),
            });
        }
        if let Some(b) = bins {
            all.push(Command::Set {
                key: "run.histogram_bins".into(),
                value: format!("Some({b})"),
            });
        }
        if all.is_empty() {
            return Err(tx("godot-document-a_serie_e_os_histogramas").into());
        }
        self.apply(Command::Batch(all))?;
        self.doc.end_gesture();
        Ok((interval, bins))
    }

    fn apply_some(&mut self, command: Option<Command>, none: &str) -> Result<(), String> {
        match command {
            Some(c) => self.apply(c),
            None => Err(none.to_string()),
        }
    }

    /// Adds an object of palette entry `id` at `position` (model coordinates) with a free
    /// name; returns the name.
    pub fn add(&mut self, id: &str, position: [f64; 3]) -> Result<String, String> {
        if let Some(placed) = crate::linha::add_command(&self.doc, id, position) {
            let (name, command) = placed?;
            self.apply(command)?;
            return Ok(name);
        }
        if crate::path_edit::tool_of(id).is_some() {
            return Err(tx("godot-document-desenhe_clicando_os_nos_no").into());
        }
        let entry = palette_entry(id)
            .ok_or_else(|| fx("godot-document-tipo_desconhecido", &[("id", vx(&id))]))?;
        let name = self.doc.unique_name(entry.name_base);
        let command = add_command(id, &name, position)
            .ok_or_else(|| fx("godot-document-tipo_desconhecido", &[("id", vx(&id))]))?;
        self.apply(command)?;
        Ok(name)
    }

    pub fn remove(&mut self, names: &[String]) -> Result<(), String> {
        self.apply_some(
            arrange::delete_command(names),
            tx("godot-document-nada_selecionado"),
        )
    }

    pub fn connect(&mut self, from: &str, to: &str) -> Result<(), String> {
        for end in [from, to] {
            if let Some(o) = self.model().objects.iter().find(|o| o.name == end)
                && let Some(msg) = connect_blocked(kind_name(&o.kind))
            {
                return Err(msg.to_string());
            }
        }
        self.apply(Command::Connect {
            from: from.into(),
            to: to.into(),
        })
    }

    pub fn disconnect(&mut self, from: &str, to: &str) -> Result<(), String> {
        self.apply(Command::Disconnect {
            from: from.into(),
            to: to.into(),
        })
    }

    /// Destinations of `name`'s outgoing connections, in port order.
    pub fn outputs(&self, name: &str) -> Vec<String> {
        self.model()
            .connections
            .iter()
            .filter(|(a, _)| a == name)
            .map(|(_, b)| b.clone())
            .collect()
    }

    pub fn inputs(&self, name: &str) -> Vec<String> {
        self.model()
            .connections
            .iter()
            .filter(|(_, b)| b == name)
            .map(|(a, _)| a.clone())
            .collect()
    }

    /// Moves output `index` (0-based) of `from` by `delta` places in the port order, as
    /// one undo step: the outputs from the first changed port on are disconnected and
    /// connected again in the new order (`Connect` appends, so the earlier ports keep
    /// their place).
    pub fn move_connection(&mut self, from: &str, index: usize, delta: i64) -> Result<(), String> {
        let outs = self.outputs(from);
        let target = index as i64 + delta;
        if index >= outs.len() || target < 0 || target >= outs.len() as i64 {
            return Err(tx("godot-document-nao_ha_para_onde_mover").into());
        }
        let target = target as usize;
        let mut order = outs.clone();
        let moved = order.remove(index);
        order.insert(target, moved);
        let first = index.min(target);
        let mut batch: Vec<Command> = outs[first..]
            .iter()
            .map(|to| Command::Disconnect {
                from: from.into(),
                to: to.clone(),
            })
            .collect();
        batch.extend(order[first..].iter().map(|to| Command::Connect {
            from: from.into(),
            to: to.clone(),
        }));
        self.apply(Command::Batch(batch))
    }

    /// Starts dragging `names` (their positions now are the reference of [`Self::drag`]).
    pub fn begin_drag(&mut self, names: &[String]) {
        self.doc.end_gesture();
        self.drag = arrange::positions(self.model(), names);
    }

    /// Moves the dragged objects by `delta` (plan `x`, `y`) from where the drag started;
    /// every call of one drag is one undo step. With a grid `step` (> 0) the delta is
    /// adjusted so the first dragged object lands on the grid (the others keep their
    /// offsets to it).
    pub fn drag(&mut self, delta: [f64; 2], step: f64) -> Result<(), String> {
        let Some((_, first)) = self.drag.first() else {
            return Err(tx("godot-document-nenhum_arrasto_comecou").into());
        };
        let delta = [
            snap_to(first[0] + delta[0], step) - first[0],
            snap_to(first[1] + delta[1], step) - first[1],
        ];
        let unchanged = self.drag.iter().all(|(name, start)| {
            self.model()
                .objects
                .iter()
                .find(|o| &o.name == name)
                .is_some_and(|o| {
                    o.position[0] == start[0] + delta[0] && o.position[1] == start[1] + delta[1]
                })
        });
        if unchanged {
            return Ok(());
        }
        let command = arrange::moved_from(&self.drag, delta);
        self.doc.apply_coalescing(command, Some(DRAG_KEY))
    }

    pub fn end_drag(&mut self) {
        self.drag.clear();
        self.doc.end_gesture();
    }

    /// Moves `names` by `delta` in one step (the arrow keys).
    pub fn nudge(&mut self, names: &[String], delta: [f64; 2]) -> Result<(), String> {
        self.apply_some(
            arrange::move_command(self.model(), names, delta),
            tx("godot-document-nada_selecionado"),
        )
    }

    /// Starts turning `name` with the rotate handle (every [`Self::rotate_drag`] of the
    /// turn is one undo step, until [`Self::end_drag`]).
    pub fn begin_rotate(&mut self) {
        self.doc.end_gesture();
    }

    /// The rotate handle turned `name` to `degrees` (its `visual.yaw`, brought to
    /// [0, 360)); the calls of one turn merge into one undo step.
    pub fn rotate_drag(&mut self, name: &str, degrees: f64) -> Result<(), String> {
        let obj = self
            .model()
            .objects
            .iter()
            .find(|o| o.name == name)
            .ok_or_else(|| fx("godot-document-objeto_nao_existe-2", &[("name", vx(&name))]))?;
        if is_mobile(&obj.kind) {
            return Err(fx(
                "godot-document-e_um_recurso_movel_ele",
                &[("name", vx(&name))],
            ));
        }
        if turned_visual(obj, degrees) == obj.visual {
            return Ok(());
        }
        let command = yaw_command(obj, degrees);
        self.doc.apply_coalescing(command, Some(TURN_KEY))
    }

    /// Turns every fixed object of `names` by `delta` degrees (counter-clockwise seen from
    /// above), each about its own centre, in one undo step (R, Shift+R, Ctrl+R). The mobile
    /// resources are left as they are; an error when none of `names` turns.
    pub fn rotate_by(&mut self, names: &[String], delta: f64) -> Result<usize, String> {
        self.doc.end_gesture();
        let batch: Vec<Command> = names
            .iter()
            .filter_map(|n| self.model().objects.iter().find(|o| &o.name == n))
            .filter(|o| !is_mobile(&o.kind))
            .map(|o| yaw_command(o, yaw_of(self.model(), o) + delta))
            .collect();
        if batch.is_empty() {
            return Err(if names.is_empty() {
                tx("godot-document-nada_selecionado").into()
            } else {
                tx("godot-document-recursos_moveis_nao_giram_eles").into()
            });
        }
        let n = batch.len();
        self.apply(if n == 1 {
            batch
                .into_iter()
                .next()
                .unwrap_or(Command::Batch(Vec::new()))
        } else {
            Command::Batch(batch)
        })?;
        self.doc.end_gesture();
        Ok(n)
    }

    pub fn copy(&mut self, names: &[String]) -> usize {
        self.clipboard = Clipboard::copy(self.model(), names);
        self.pastes = 0;
        self.clipboard.objects.len()
    }

    pub fn cut(&mut self, names: &[String]) -> Result<usize, String> {
        let n = self.copy(names);
        if n == 0 {
            return Err(tx("godot-document-nada_selecionado").into());
        }
        self.remove(names)?;
        Ok(n)
    }

    pub fn has_clipboard(&self) -> bool {
        !self.clipboard.is_empty()
    }

    /// Pastes the clipboard; returns the new names. After a cut the first paste goes back
    /// where the objects were; each later paste lands further away.
    pub fn paste(&mut self) -> Result<Vec<String>, String> {
        let gone = self
            .clipboard
            .objects
            .iter()
            .all(|o| !self.model().objects.iter().any(|m| m.name == o.name));
        let offset = if gone && self.pastes == 0 {
            [0.0; 3]
        } else {
            paste_offset(self.pastes + 1)
        };
        let (command, names) = self
            .clipboard
            .paste(self.model(), offset)
            .ok_or(tx("godot-document-a_area_de_transferencia_esta"))?;
        self.apply(command)?;
        self.pastes += 1;
        Ok(names)
    }

    /// Copies `names` and pastes them next to the originals, keeping the clipboard.
    pub fn duplicate(&mut self, names: &[String]) -> Result<Vec<String>, String> {
        let clip = Clipboard::copy(self.model(), names);
        let (command, new) = clip
            .paste(self.model(), paste_offset(1))
            .ok_or(tx("godot-document-nada_selecionado"))?;
        self.apply(command)?;
        Ok(new)
    }

    /// `how`: `esquerda`, `centro_x`, `direita`, `topo`, `centro_y` or `base`.
    pub fn align(&mut self, names: &[String], how: &str) -> Result<(), String> {
        let how = match how {
            "esquerda" => Align::Left,
            "centro_x" => Align::CenterX,
            "direita" => Align::Right,
            "topo" => Align::Top,
            "centro_y" => Align::CenterY,
            "base" => Align::Bottom,
            _ => {
                return Err(fx(
                    "godot-document-alinhamento_desconhecido",
                    &[("how", vx(&how))],
                ));
            }
        };
        self.apply_some(
            arrange::align_command(self.model(), names, how),
            tx("godot-document-selecione_dois_objetos_ou_mais"),
        )
    }

    /// `axis`: `x` or `y`.
    pub fn distribute(&mut self, names: &[String], axis: &str) -> Result<(), String> {
        let axis = match axis {
            "x" => Axis::X,
            "y" => Axis::Y,
            _ => {
                return Err(fx(
                    "godot-document-eixo_desconhecido",
                    &[("axis", vx(&axis))],
                ));
            }
        };
        self.apply_some(
            arrange::distribute_command(self.model(), names, axis),
            tx("godot-document-selecione_tres_objetos_ou_mais"),
        )
    }

    /// Sets property `path` of `object` (`"run"` for the run settings), and the same on
    /// `others` when they are of the same kind (one undo step). Look edits of one gesture
    /// (dragging in the colour picker) merge until [`Document::end_gesture`].
    pub fn set_property(
        &mut self,
        object: &str,
        path: &str,
        value: &Value,
        others: &[String],
    ) -> Result<(), String> {
        let mut command = schema::edit(self.model(), object, path, value)?;
        // Editing (or switching off) a field fed by real data takes it back to a plain
        // distribution first, in the same undo step.
        if let Some(field) = self.data_field_of(object, path) {
            let current = utsim_model::dados::get_dist(self.model(), &field)?.ok_or_else(|| {
                fx(
                    "godot-document-nao_tem_distribuicao",
                    &[("field", vx(&field))],
                )
            })?;
            command = Command::Batch(vec![
                Command::SetFieldSource {
                    field,
                    source: FieldSource::Dist(current),
                },
                command,
            ]);
        }
        let mut all = vec![object.to_string()];
        all.extend(others.iter().cloned());
        let command = if others.is_empty() || path == "name" || path.starts_with("position.") {
            command
        } else if arrange::same_kind(self.model(), &all) {
            arrange::fan_out(std::slice::from_ref(&command), object, others).unwrap_or(command)
        } else {
            command
        };
        // Inside a group (`Editor::group`), the edit joins the group's undo step.
        let key = self.group.clone().or_else(|| {
            path.starts_with("visual.")
                .then(|| format!("aparencia:{}", all.join(",")))
        });
        self.doc.apply_coalescing(command, key.as_deref())
    }

    /// The Qualidade, Segurança and Manutenção tabs of `object` (`utsim_edit::abas`, the
    /// fields UTSim Qualidade and Segurança edit too); none for the run settings.
    pub fn tab_fields(&self, object: &str) -> Vec<(abas::Aba, Vec<abas::Campo>)> {
        abas::Aba::TODAS
            .iter()
            .filter_map(|a| abas::campos(self.model(), object, *a).ok().map(|c| (*a, c)))
            .collect()
    }

    /// Sets field `caminho` of a tab to `valor` as typed (one undo step).
    pub fn tab_edit(&mut self, object: &str, caminho: &str, valor: &str) -> Result<(), String> {
        let c = abas::editar(self.model(), object, caminho, valor)?;
        self.apply(c)
    }

    /// Adds an item to list `lista` of a tab.
    pub fn tab_add(&mut self, object: &str, lista: &str) -> Result<(), String> {
        let c = abas::adicionar(self.model(), object, lista)?;
        self.apply(c)
    }

    /// Removes item `indice` of list `lista` of a tab.
    pub fn tab_remove(&mut self, object: &str, lista: &str, indice: usize) -> Result<(), String> {
        let c = abas::remover(self.model(), object, lista, indice)?;
        self.apply(c)
    }

    /// The key of the data entry that feeds the distribution `path` of `object` belongs
    /// to (`path` may be the field itself, `process.family`, `setup.on`...).
    fn data_field_of(&self, object: &str, path: &str) -> Option<String> {
        self.model()
            .data
            .iter()
            .map(|i| i.field.as_str())
            .find(|f| {
                f.strip_prefix(object)
                    .and_then(|r| r.strip_prefix('.'))
                    .is_some_and(|field| path == field || path.starts_with(&format!("{field}.")))
            })
            .map(str::to_string)
    }

    pub fn objects(&self) -> Vec<ObjectRow> {
        let issues = self.doc.issues();
        let warnings = self.doc.warnings();
        let count = |list: &[Issue], n: &str| {
            list.iter()
                .filter(|i| i.object.as_deref() == Some(n))
                .count()
        };
        self.model()
            .objects
            .iter()
            .map(|o| ObjectRow {
                name: o.name.clone(),
                kind: kind_name(&o.kind),
                kind_label: schema::kind_label(&o.kind),
                position: o.position,
                mobile: is_mobile(&o.kind),
                problems: count(&issues, &o.name),
                warnings: count(&warnings, &o.name),
            })
            .collect()
    }

    pub fn connections(&self) -> Vec<ConnectionRow> {
        let model = self.model();
        let mut ports: Vec<(&str, usize)> = Vec::new();
        model
            .connections
            .iter()
            .map(|(a, b)| {
                let port = match ports.iter_mut().find(|(n, _)| *n == a.as_str()) {
                    Some((_, k)) => {
                        *k += 1;
                        *k
                    }
                    None => {
                        ports.push((a.as_str(), 1));
                        1
                    }
                };
                ConnectionRow {
                    from: a.clone(),
                    to: b.clone(),
                    port,
                    logical: model
                        .objects
                        .iter()
                        .any(|o| &o.name == a && o.transport.is_some()),
                }
            })
            .collect()
    }

    /// The properties of `object`, or of the run settings for `"run"` (or an unknown
    /// name), with the issues that concern it.
    pub fn properties(&self, object: &str) -> Properties {
        let issues = self.doc.issues();
        let warnings = self.doc.warnings();
        let model = self.model();
        let Some(obj) = model.objects.iter().find(|o| o.name == object) else {
            // The model's own list: what belongs to no object, and what talks about an
            // aisle (its warnings also name a vehicle, which would file them under it).
            let general = |list: &[Issue]| -> Vec<String> {
                list.iter()
                    .filter(|i| {
                        i.object.is_none()
                            || model
                                .aisles
                                .iter()
                                .any(|a| i.message.contains(&format!("'{}'", a.name)))
                    })
                    .map(|i| i.message.clone())
                    .collect()
            };
            return Properties {
                name: "run".into(),
                kind: "run",
                kind_label: tx("godot-document-modelo"),
                fields: schema::run_fields(model),
                problems: general(&issues),
                warnings: general(&warnings),
                outputs: Vec::new(),
                inputs: Vec::new(),
            };
        };
        let mine = |list: &[Issue]| -> Vec<String> {
            list.iter()
                .filter(|i| i.object.as_deref() == Some(object))
                .map(|i| i.message.clone())
                .collect()
        };
        Properties {
            name: obj.name.clone(),
            kind: kind_name(&obj.kind),
            kind_label: schema::kind_label(&obj.kind),
            fields: schema::object_fields(model, obj),
            problems: mine(&issues),
            warnings: mine(&warnings),
            outputs: self.outputs(object),
            inputs: self.inputs(object),
        }
    }
}

/// The static part of a replay for the model as it is being edited (no run, no
/// validation): one block per object, flow and fluid node, like
/// `Model::empty_replay`, and only the connections whose ends exist. The edit view draws
/// it with the same scene code as the playback.
pub fn edit_replay(model: &Model) -> Replay {
    let index = |name: &str| model.objects.iter().position(|o| o.name == name);
    Replay {
        model: model.name.clone(),
        replication: 0,
        stop_time: 0.0,
        blocks: model
            .objects
            .iter()
            .map(|o| ReplayBlock {
                name: o.name.clone(),
                kind: kind_name(&o.kind).to_string(),
                position: o.position,
            })
            .chain(model.flows.iter().map(|f| ReplayBlock {
                name: f.name.clone(),
                kind: "Flow".to_string(),
                position: [0.0; 3],
            }))
            .chain(model.fluids.iter().map(|f| ReplayBlock {
                name: f.name.clone(),
                kind: "Fluid".to_string(),
                position: [0.0; 3],
            }))
            .collect(),
        connections: model
            .connections
            .iter()
            .filter_map(|(a, b)| Some((index(a)?, index(b)?)))
            .collect(),
        records: Vec::new(),
        report: RunReport {
            replication: 0,
            seed: model.run.seed,
            stats_from: 0.0,
            end_time: 0.0,
            events: 0,
            blocks: Vec::new(),
        },
        fluids: model.fluids.clone(),
        floor_color: model.marking().floor_color.clone(),
    }
}

/// Compact RON of a value, for comparing two models part by part.
fn ron_of<T: serde::Serialize>(v: &T) -> String {
    ron::to_string(v).unwrap_or_else(|e| format!("<{e}>"))
}

/// What differs between model `got` and model `want`, in Portuguese, one line per
/// difference (empty when they are the same model): the name, the description, the run
/// settings, each object (by name, so the order of the list does not matter), the
/// connections (in order: it gives the ports) and the other parts as a whole. Comments
/// and formatting of the files do not count. The scripted check of the Godot interface
/// compares the `.ron` it saved with an example this way.
pub fn model_differences(got: &Model, want: &Model) -> Vec<String> {
    let mut out = Vec::new();
    if got.name != want.name {
        out.push(fx(
            "godot-document-nome_em_vez_de",
            &[
                ("name", sx(format!("{:?}", got.name))),
                ("name2", sx(format!("{:?}", want.name))),
            ],
        ));
    }
    if got.description != want.description {
        out.push(fx(
            "godot-document-descricao_em_vez_de",
            &[
                ("description", sx(format!("{:?}", got.description))),
                ("description2", sx(format!("{:?}", want.description))),
            ],
        ));
    }
    if got.run != want.run {
        out.push(fx(
            "godot-document-run_em_vez_de",
            &[
                ("run", vx(&ron_of(&got.run))),
                ("run2", vx(&ron_of(&want.run))),
            ],
        ));
    }
    for w in &want.objects {
        match got.objects.iter().find(|g| g.name == w.name) {
            None => out.push(fx(
                "godot-document-falta_o_objeto",
                &[("name", vx(&w.name))],
            )),
            Some(g) if g != w => out.push(fx(
                "godot-document-objeto_em_vez_de",
                &[
                    ("name", vx(&w.name)),
                    ("g", vx(&ron_of(g))),
                    ("w", vx(&ron_of(w))),
                ],
            )),
            Some(_) => {}
        }
    }
    for g in &got.objects {
        if !want.objects.iter().any(|w| w.name == g.name) {
            out.push(fx("godot-document-objeto_a_mais", &[("name", vx(&g.name))]));
        }
    }
    if got.connections != want.connections {
        out.push(fx(
            "godot-document-ligacoes_em_vez_de",
            &[
                ("connections", vx(&ron_of(&got.connections))),
                ("connections2", vx(&ron_of(&want.connections))),
            ],
        ));
    }
    let rest = |m: &Model| {
        let mut m = m.clone();
        m.name.clear();
        m.description.clear();
        m.objects.clear();
        m.connections.clear();
        m.run = want.run.clone();
        ron_of(&m)
    };
    if rest(got) != rest(want) {
        out.push(tx("godot-document-outras_partes_do_modelo_calendarios").into());
    }
    out
}

/// [`model_differences`] between the models of two files.
pub fn file_differences(got: &Path, want: &Path) -> Result<Vec<String>, String> {
    let read = |p: &Path| {
        Document::open(p)
            .map(|d| d.model().clone())
            .map_err(|e| format!("{}: {e}", p.display()))
    };
    Ok(model_differences(&read(got)?, &read(want)?))
}

/// A model with only object `name` of `model`, at the origin and with `asset` as its
/// `visual.asset` (`""` for the default look of its kind; scale, turn and colour kept):
/// the miniature of the asset picker. A rack or a conveyor keeps its own size. `None`
/// when there is no such object.
pub fn look_model(model: &Model, name: &str, asset: &str) -> Option<Model> {
    let mut object = model.objects.iter().find(|o| o.name == name)?.clone();
    object.position = [0.0; 3];
    let mut visual = object.visual.clone().unwrap_or_default();
    let asset = asset.trim();
    visual.asset = (!asset.is_empty()).then(|| asset.to_string());
    object.visual = (visual != VisualDef::default()).then_some(visual);
    // Settings that name other objects (a team, a transporter) would not validate alone;
    // the miniature only needs the look.
    let mut doc = Document::new("miniatura");
    doc.apply(Command::Add(Box::new(object))).ok()?;
    Some(doc.model().clone())
}

/// A model with only palette entry `id` at the origin (the ghost shown while placing).
pub fn palette_model(id: &str) -> Option<Model> {
    if id.contains('/') {
        return crate::linha::preset_model(id);
    }
    // The drawing tools have no ghost of their own: a straight belt stands for them.
    let id = if crate::path_edit::tool_of(id).is_some() {
        "Conveyor"
    } else {
        id
    };
    let mut doc = Document::new("fantasma");
    let base = palette_entry(id)?.name_base;
    doc.apply(add_command(id, base, [0.0; 3])?).ok()?;
    Some(doc.model().clone())
}

/// The keyboard and mouse shortcuts of the Godot editor, as the "Atalhos" window shows
/// them (shortcut, what it does).
pub fn shortcuts() -> [(&'static str, &'static str); 45] {
    [
        (
            tx("godot-document-clique"),
            tx("godot-document-seleciona_o_bloco_ou_a"),
        ),
        (
            tx("godot-document-clique_de_novo_no_mesmo"),
            tx("godot-document-passa_para_o_proximo_bloco"),
        ),
        ("Shift + clique", tx("godot-document-poe_ou_tira_o_bloco")),
        (
            tx("godot-document-shift_arrastar_no_chao"),
            tx("godot-document-selecao_por_caixa_soma_a"),
        ),
        (
            tx("godot-document-arrastar_no_chao"),
            tx("godot-document-selecao_por_caixa_troca_a"),
        ),
        (
            tx("godot-document-arrastar_um_bloco"),
            tx("godot-document-move_o_bloco_ou_a"),
        ),
        (
            tx("godot-document-arrastar_da_porta_de_saida"),
            tx("godot-document-liga_ao_bloco_ou_a"),
        ),
        (
            tx("godot-document-botao_direito_arrastar"),
            tx("godot-document-gira_a_vista"),
        ),
        (
            tx("godot-document-shift_botao_direito_arrastar"),
            tx("godot-document-desloca_a_vista"),
        ),
        (
            tx("godot-document-roda_do_mouse"),
            tx("godot-document-aproxima_e_afasta"),
        ),
        (
            tx("godot-document-biblioteca_clique_e_clique_no"),
            tx("godot-document-coloca_um_objeto_shift_mantem"),
        ),
        (
            tx("godot-document-biblioteca_arrastar_ate_o_chao"),
            tx("godot-document-coloca_um_objeto_onde_soltar"),
        ),
        (
            tx("godot-document-setas"),
            tx("godot-document-move_a_selecao_um_passo"),
        ),
        ("R", tx("godot-document-girar_90_anti_horario_visto")),
        ("Shift + R", tx("godot-document-girar_90_horario")),
        (
            "Ctrl + R / Ctrl + Shift + R",
            tx("godot-document-girar_15_15"),
        ),
        (
            tx("godot-document-arrastar_a_alca_de_giro"),
            tx("godot-document-gira_o_objeto_selecionado_em"),
        ),
        ("Del", tx("godot-document-exclui_a_selecao_ou_a")),
        ("L", tx("godot-document-ferramenta_ligar_arraste_da_origem")),
        (
            "C",
            tx("godot-document-ferramenta_corredor_clique_pontos_no"),
        ),
        ("Z", tx("godot-document-ferramenta_zona_zonas_de_risco")),
        (
            tx("godot-document-e_ou_alt_com_ligar"),
            tx("godot-document-ferramenta_equipe_arraste_do_despachante"),
        ),
        ("Esc", tx("godot-document-cancela_a_ferramenta_a_ligacao")),
        (
            tx("godot-document-simular_clique_num_objeto"),
            tx("godot-document-abre_o_painel_de_resultados"),
        ),
        (
            tx("godot-document-simular_esc"),
            tx("godot-document-fecha_o_painel_ao_vivo"),
        ),
        (
            tx("godot-document-f_editar_ou_home"),
            tx("godot-document-enquadra_o_modelo"),
        ),
        (
            tx("godot-document-simular_f"),
            tx("godot-document-anda_pela_fabrica_em_primeira"),
        ),
        ("G", tx("godot-document-liga_ou_desliga_o_encaixe")),
        ("Tab", tx("godot-document-alterna_entre_editar_e_simular")),
        ("F5", tx("godot-document-executa_a_simulacao_ou_pausa")),
        ("Shift + F5", tx("godot-document-para_a_simulacao_e_volta")),
        ("F6", tx("godot-document-volta_o_relogio_ao_inicio")),
        (
            "F10 / Shift + F10",
            tx("godot-document-vai_ao_proximo_evento_ou"),
        ),
        ("F1", tx("godot-document-mostra_ou_esconde_esta_janela")),
        ("Ctrl + A", tx("godot-document-seleciona_todos_os_objetos")),
        ("Ctrl + C", tx("godot-document-copia_a_selecao")),
        ("Ctrl + X", tx("godot-document-recorta_a_selecao")),
        (
            "Ctrl + V",
            tx("godot-document-cola_nomes_unicos_ligacoes_internas"),
        ),
        ("Ctrl + D", tx("godot-document-duplica_a_selecao")),
        ("Ctrl + Z", "desfaz"),
        ("Ctrl + Y ou Ctrl + Shift + Z", "refaz"),
        ("Ctrl + S", "salva"),
        ("Ctrl + Shift + S", tx("godot-document-salva_como")),
        ("Ctrl + O", tx("godot-document-abre_um_modelo")),
        ("Ctrl + N", tx("godot-document-novo_modelo")),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line() -> Editor {
        let mut e = Editor::new("teste");
        for (i, id) in ["Source", "Queue", "Processor", "Sink"].iter().enumerate() {
            e.add(id, [3.0 * i as f64, 0.0, 0.0]).unwrap();
        }
        for (a, b) in [
            ("fonte", "fila"),
            ("fila", "processador"),
            ("processador", "saida"),
        ] {
            e.connect(a, b).unwrap();
        }
        e
    }

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    fn position(e: &Editor, n: &str) -> [f64; 3] {
        e.model()
            .objects
            .iter()
            .find(|o| o.name == n)
            .unwrap()
            .position
    }

    #[test]
    fn a_line_built_from_the_palette_runs_and_undoes_step_by_step() {
        let mut e = line();
        assert!(e.doc.issues().is_empty(), "{:?}", e.doc.issues());
        assert_eq!(e.objects().len(), 4);
        assert_eq!(e.objects()[2].kind_label, "Processador");
        e.set_property(
            "processador",
            "process",
            &Value::Text("Const(2.0)".into()),
            &[],
        )
        .unwrap();
        assert!(e.model().run_replications().is_ok());
        for _ in 0..8 {
            assert!(e.doc.undo());
        }
        assert!(e.model().objects.is_empty());
        assert!(!e.doc.undo());
        while e.doc.redo() {}
        assert_eq!(e.model().connections.len(), 3);
    }

    #[test]
    fn the_drawing_tools_have_their_names_in_every_language() {
        use utsim_idiomas::{Idioma, definir_nesta_thread};
        let tools: Vec<_> = palette()
            .into_iter()
            .filter(|e| crate::path_edit::tool_of(e.id).is_some())
            .collect();
        assert_eq!(tools.len(), 4);
        definir_nesta_thread(Some(Idioma::PtBr));
        for e in &tools {
            assert_eq!(library_label(e.id, e.label), e.label);
        }
        definir_nesta_thread(Some(Idioma::En));
        for e in &tools {
            assert_ne!(library_label(e.id, e.label), e.label, "{}", e.id);
        }
        definir_nesta_thread(None);
    }

    /// The names changed on screen only: a model saved before, with the objects the
    /// library used to name `chegada`, `espera` and `processo`, opens, shows the kinds by
    /// their names of now, runs and is saved with the names it had; the next object from
    /// the library takes the new base.
    #[test]
    fn a_model_with_the_old_default_names_opens_and_runs() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("antigo.ron");
        std::fs::write(
            &path,
            r#"Model(name: "antigo", run: (stop_time: 200.0, seed: 1, replications: 2),
            objects: [
                (name: "chegada", kind: Source(interarrival: Exp(mean: 5.0)), position: (0.0, 0.0, 0.0)),
                (name: "espera", kind: Queue(), position: (3.0, 0.0, 0.0)),
                (name: "processo", kind: Processor(process: Const(2.0)), position: (6.0, 0.0, 0.0)),
                (name: "saida", kind: Sink, position: (9.0, 0.0, 0.0)),
            ],
            connections: [("chegada", "espera"), ("espera", "processo"), ("processo", "saida")])"#,
        )
        .unwrap();
        let mut e = Editor::open(&path).unwrap();
        assert!(e.doc.issues().is_empty(), "{:?}", e.doc.issues());
        let rows: Vec<(String, &str)> = e
            .objects()
            .into_iter()
            .map(|o| (o.name, o.kind_label))
            .collect();
        assert_eq!(
            rows,
            vec![
                ("chegada".to_owned(), "Fonte"),
                ("espera".to_owned(), "Fila"),
                ("processo".to_owned(), "Processador"),
                ("saida".to_owned(), "Saída"),
            ]
        );
        assert!(e.model().run_replications().is_ok());
        // New objects take the new base, beside the old names.
        assert_eq!(e.add("Source", [0.0, 4.0, 0.0]).unwrap(), "fonte");
        assert_eq!(e.add("Queue", [3.0, 4.0, 0.0]).unwrap(), "fila");
        assert_eq!(e.add("Processor", [6.0, 4.0, 0.0]).unwrap(), "processador");
        assert_eq!(
            e.add("Processor", [6.0, 8.0, 0.0]).unwrap(),
            "processador_2"
        );
        for (id, base) in [
            ("Combiner", "combinador"),
            ("Separator", "separador"),
            ("Rack", "rack"),
        ] {
            assert_eq!(e.add(id, [12.0, 4.0, 0.0]).unwrap(), base, "{id}");
        }
        e.doc.save().unwrap();
        let saved = std::fs::read_to_string(&path).unwrap();
        for name in [
            "\"chegada\"",
            "\"espera\"",
            "\"processo\"",
            "Source(",
            "Queue(",
            "Processor(",
        ] {
            assert!(saved.contains(name), "{name}: {saved}");
        }
    }

    /// The library, the object list and the properties call a kind by the same word, in
    /// every language.
    #[test]
    fn the_library_names_the_kinds_as_the_panels_do() {
        use utsim_idiomas::{Idioma, definir_nesta_thread};
        for (lang, source, queue) in [
            (Idioma::PtBr, "Fonte", "Fila"),
            (Idioma::En, "Source", "Queue"),
            (Idioma::Es, "Fuente", "Cola"),
        ] {
            definir_nesta_thread(Some(lang));
            assert_eq!(library_label("Source", "Fonte"), source);
            assert_eq!(library_label("Queue", "Fila"), queue);
            assert_eq!(library_label(STACK_ID, "Fila"), queue);
        }
        definir_nesta_thread(Some(Idioma::PtBr));
        for (id, label, _) in KIND_NAMES {
            assert_eq!(library_label(id, label), label, "{id}");
        }
        // The rest keeps the family's names.
        assert_eq!(library_label("Operator", "Operador"), "Operador");
        definir_nesta_thread(None);
    }

    /// Every entry of the library has its name in every language: none shows the key, none
    /// stays "Espera" (the old Portuguese name of the queue), and in English only the words
    /// that are the same in both (AGV, Rack) keep the Portuguese label (Spanish shares many
    /// with Portuguese, so it is not compared).
    #[test]
    fn every_library_entry_is_named_in_every_language() {
        use utsim_idiomas::{Idioma, definir_nesta_thread};
        let p = palette();
        definir_nesta_thread(Some(Idioma::PtBr));
        let pt: Vec<String> = p.iter().map(|e| library_label(e.id, e.label)).collect();
        let mut same_in_english = Vec::new();
        for lang in Idioma::TODOS {
            definir_nesta_thread(Some(lang));
            for (e, pt) in p.iter().zip(&pt) {
                let l = library_label(e.id, e.label);
                assert!(!l.trim().is_empty(), "{lang:?} {}", e.id);
                assert!(
                    !l.starts_with("paleta-") && !l.starts_with("godot-"),
                    "{lang:?} {}: {l}",
                    e.id
                );
                assert_ne!(l, "Espera", "{lang:?} {}", e.id);
                if lang == Idioma::En && &l == pt {
                    same_in_english.push(l);
                }
            }
        }
        definir_nesta_thread(None);
        assert!(
            same_in_english
                .iter()
                .all(|l| ["AGV", "Rack"].contains(&l.as_str())),
            "{same_in_english:?}"
        );
    }

    #[test]
    fn the_wait_is_one_entry_and_its_policy_chooses_lifo_or_a_priority() {
        let p = palette();
        assert!(p.iter().all(|e| e.id != STACK_ID), "no second entry");
        let q = p.iter().find(|e| e.id == "Queue").unwrap();
        assert_eq!((q.label, q.name_base), ("Fila", "fila"));
        let mut e = line();
        let name = e.add("Queue", [0.0, 6.0, 0.0]).unwrap();
        assert_eq!(name, "fila_2");
        assert_eq!(e.objects().last().unwrap().kind_label, "Fila");
        let policy = |e: &Editor, n: &str| {
            schema::object_fields(e.model(), object(e, n))
                .into_iter()
                .find(|f| f.path == "discipline")
                .unwrap()
        };
        assert_eq!(policy(&e, &name).label, "Política de acesso");
        assert_eq!(policy(&e, &name).value, Value::Text("Fifo".into()));
        // LIFO: one undo step; the scene marks it.
        e.set_property(&name, "discipline", &Value::Text("Lifo".into()), &[])
            .unwrap();
        assert_eq!(
            schema::read_field(object(&e, &name), "discipline").as_deref(),
            Some("Lifo")
        );
        let pb =
            crate::playback::Playback::new(&edit_replay(e.model()), Some(e.model()), None, false);
        let at = pb.blocks.iter().position(|b| b.name == name).unwrap();
        assert!(pb.blocks[at].stack);
        assert_eq!(pb.frame(0.0).label[at], "fila_2 · LIFO");
        // A priority: FIFO plus `order`, never LIFO with `order` (the model's rule).
        e.set_property(&name, "discipline", &Value::Text("Desc".into()), &[])
            .unwrap();
        assert_eq!(
            schema::read_field(object(&e, &name), "discipline").as_deref(),
            Some("Fifo")
        );
        assert_eq!(
            schema::read_field(object(&e, &name), "order").as_deref(),
            Some("Some(Desc(\"prioridade\"))")
        );
        assert_eq!(policy(&e, &name).value, Value::Text("Desc".into()));
        e.set_property(&name, "order.label", &Value::Text("urgencia".into()), &[])
            .unwrap();
        assert_eq!(
            schema::read_field(object(&e, &name), "order").as_deref(),
            Some("Some(Desc(\"urgencia\"))")
        );
        e.set_property(&name, "discipline", &Value::Text("Lifo".into()), &[])
            .unwrap();
        assert_eq!(
            schema::read_field(object(&e, &name), "order").as_deref(),
            Some("None")
        );
        assert!(
            e.doc
                .issues()
                .iter()
                .all(|i| !format!("{i:?}").contains("os dois"))
        );
        assert!(e.doc.undo(), "one step per change");
        assert_eq!(
            schema::read_field(object(&e, &name), "order").as_deref(),
            Some("Some(Desc(\"urgencia\"))")
        );
        // Older scripts: the stack id still adds a LIFO wait.
        let ghost = palette_model(STACK_ID).unwrap();
        assert_eq!(
            schema::read_field(&ghost.objects[0], "discipline").as_deref(),
            Some("Lifo")
        );
    }

    fn object<'a>(e: &'a Editor, name: &str) -> &'a utsim_model::ObjectDef {
        e.model().objects.iter().find(|o| o.name == name).unwrap()
    }

    #[test]
    fn series_and_histograms_are_switched_on_as_one_undo_step() {
        assert_eq!(default_sample_interval(2000.0, 100.0), 10.0);
        assert_eq!(default_sample_interval(3000.0, 100.0), 20.0);
        let mut e = line();
        e.set_property("run", "stop_time", &Value::Float(2000.0), &[])
            .unwrap();
        e.doc.end_gesture();
        let (interval, bins) = e.enable_samples().unwrap();
        assert_eq!((interval, bins), (Some(10.0), Some(DEFAULT_HISTOGRAM_BINS)));
        assert_eq!(e.model().run.sample_interval, Some(10.0));
        assert_eq!(e.model().run.histogram_bins, Some(DEFAULT_HISTOGRAM_BINS));
        assert!(e.model().run_replications().is_ok());
        assert!(e.enable_samples().is_err(), "both already on");
        assert!(e.doc.undo());
        assert_eq!(e.model().run.sample_interval, None);
        assert_eq!(e.model().run.histogram_bins, None);
        assert_eq!(e.model().run.stop_time, 2000.0, "one step only");
    }

    #[test]
    fn mobile_resources_cannot_be_connected() {
        let mut e = line();
        let agv = e.add("Agv", [0.0, 5.0, 0.0]).unwrap();
        assert_eq!(agv, "agv");
        let err = e.connect("fila", &agv).unwrap_err();
        assert!(err.contains("nó laranja"), "{err}");
        assert!(e.connect("fila", "fila").is_err());
        assert!(
            e.connect("fila", "processador").is_err(),
            "already connected"
        );
    }

    #[test]
    fn connections_have_port_numbers_and_can_be_reordered() {
        let mut e = line();
        e.add("Sink", [6.0, 3.0, 0.0]).unwrap();
        e.add("Sink", [6.0, 6.0, 0.0]).unwrap();
        e.connect("processador", "saida_2").unwrap();
        e.connect("processador", "saida_3").unwrap();
        let ports: Vec<(String, usize)> = e
            .connections()
            .into_iter()
            .filter(|c| c.from == "processador")
            .map(|c| (c.to, c.port))
            .collect();
        assert_eq!(
            ports,
            vec![
                ("saida".into(), 1),
                ("saida_2".into(), 2),
                ("saida_3".into(), 3)
            ]
        );
        e.move_connection("processador", 2, -2).unwrap();
        assert_eq!(
            e.outputs("processador"),
            names(&["saida_3", "saida", "saida_2"])
        );
        e.move_connection("processador", 0, 1).unwrap();
        assert_eq!(
            e.outputs("processador"),
            names(&["saida", "saida_3", "saida_2"])
        );
        assert!(e.move_connection("processador", 2, 1).is_err());
        // One undo step per reorder.
        e.doc.undo();
        assert_eq!(
            e.outputs("processador"),
            names(&["saida_3", "saida", "saida_2"])
        );
        assert_eq!(e.outputs("fonte"), names(&["fila"]));
        e.disconnect("processador", "saida").unwrap();
        assert_eq!(e.outputs("processador"), names(&["saida_3", "saida_2"]));
    }

    fn yaw(e: &Editor, name: &str) -> Option<f64> {
        let o = e.model().objects.iter().find(|o| o.name == name).unwrap();
        o.visual.as_ref().and_then(|v| v.yaw)
    }

    #[test]
    fn r_turns_every_fixed_object_selected_in_one_undo_step() {
        let mut e = line();
        e.add("Transporter", [0.0, 5.0, 0.0]).unwrap();
        let mobile = e.model().objects.last().unwrap().name.clone();
        let sel = names(&["fila", "processador", &mobile]);
        assert_eq!(e.rotate_by(&sel, 90.0), Ok(2), "the mobile does not turn");
        assert_eq!(
            (yaw(&e, "fila"), yaw(&e, "processador")),
            (Some(90.0), Some(90.0))
        );
        assert_eq!(yaw(&e, &mobile), None);
        // Shift+R twice from 90: 0 clears the yaw (no visual left), then 270.
        e.rotate_by(&sel, -90.0).unwrap();
        assert_eq!(yaw(&e, "fila"), None);
        let espera = e.model().objects.iter().find(|o| o.name == "fila");
        assert!(espera.unwrap().visual.is_none(), "a tidy file");
        e.rotate_by(&sel, -90.0).unwrap();
        assert_eq!(yaw(&e, "processador"), Some(270.0));
        // Each press is one step.
        e.doc.undo();
        assert_eq!((yaw(&e, "fila"), yaw(&e, "processador")), (None, None));
        e.doc.undo();
        assert_eq!(yaw(&e, "processador"), Some(90.0));
        assert!(e.rotate_by(&names(&[&mobile]), 15.0).is_err());
        assert!(e.rotate_by(&[], 15.0).is_err());
        // Other looks are kept.
        e.set_property("saida", "visual.scale", &Value::Float(2.0), &[])
            .unwrap();
        e.rotate_by(&names(&["saida"]), 15.0).unwrap();
        let v = e.model().objects.iter().find(|o| o.name == "saida");
        let v = v.unwrap().visual.clone().unwrap();
        assert_eq!((v.scale, v.yaw), (Some(2.0), Some(15.0)));
    }

    #[test]
    fn a_belt_turns_from_its_drawn_heading_and_keeps_0_degrees() {
        let mut e = line();
        // A belt below the wait, feeding it: drawn heading up the plan, 90°.
        let belt = e.add("Conveyor", [3.0, -4.0, 0.0]).unwrap();
        e.connect(&belt, "fila").unwrap();
        let obj = |e: &Editor| {
            e.model()
                .objects
                .iter()
                .find(|o| o.name == belt)
                .unwrap()
                .clone()
        };
        assert_eq!(yaw_of(e.model(), &obj(&e)), 90.0);
        let shown = e
            .properties(&belt)
            .fields
            .into_iter()
            .find(|f| f.path == "visual.yaw")
            .unwrap();
        assert_eq!(
            shown.value,
            Value::Float(90.0),
            "the panel shows the drawn heading"
        );
        // R turns it from where it is drawn; a turn to 0 is kept as 0, not "follow".
        e.rotate_by(&names(&[&belt]), 90.0).unwrap();
        assert_eq!(yaw(&e, &belt), Some(180.0));
        e.rotate_by(&names(&[&belt]), 180.0).unwrap();
        assert_eq!(yaw(&e, &belt), Some(0.0));
        e.set_property(&belt, "visual.yaw", &Value::Float(0.0), &[])
            .unwrap();
        assert_eq!(yaw(&e, &belt), Some(0.0));
        e.doc.undo();
        e.doc.undo();
        assert_eq!(yaw(&e, &belt), Some(180.0));
        e.doc.undo();
        assert_eq!(yaw(&e, &belt), None);
        // A belt without a connection is drawn along +x.
        let lone = e.add("Conveyor", [20.0, 0.0, 0.0]).unwrap();
        let o = e.model().objects.iter().find(|o| o.name == lone).unwrap();
        assert_eq!(belt_heading(e.model(), o), Some(0.0));
    }

    #[test]
    fn a_turn_of_the_handle_is_one_undo_step_in_0_to_360() {
        let mut e = line();
        e.begin_rotate();
        for d in [15.0, 30.0, 45.0, -90.0, 450.0] {
            e.rotate_drag("processador", d).unwrap();
        }
        e.end_drag();
        assert_eq!(yaw(&e, "processador"), Some(90.0));
        e.doc.undo();
        assert_eq!(yaw(&e, "processador"), None);
        assert_eq!(normal_degrees(-15.0), 345.0);
        assert_eq!(normal_degrees(360.0 - 1e-9), 0.0);
        assert!(e.rotate_drag("nada", 15.0).is_err());
    }

    #[test]
    fn a_drag_is_one_undo_step_and_nudge_moves_by_the_step() {
        let mut e = line();
        let sel = names(&["fila", "processador"]);
        e.begin_drag(&sel);
        for k in 1..=5 {
            e.drag([k as f64, 0.5 * k as f64], 0.0).unwrap();
        }
        e.end_drag();
        assert_eq!(position(&e, "fila"), [8.0, 2.5, 0.0]);
        assert_eq!(position(&e, "processador"), [11.0, 2.5, 0.0]);
        e.doc.undo();
        assert_eq!(position(&e, "fila"), [3.0, 0.0, 0.0]);
        e.nudge(&sel, [0.0, -1.0]).unwrap();
        assert_eq!(position(&e, "processador"), [6.0, -1.0, 0.0]);
        assert!(e.drag([1.0, 1.0], 0.0).is_err(), "no drag going on");
        e.begin_drag(&sel);
        e.drag([0.3, 0.8], 1.0).unwrap();
        e.end_drag();
        assert_eq!(position(&e, "fila"), [3.0, 0.0, 0.0], "snapped to the grid");
    }

    #[test]
    fn copy_paste_cut_and_duplicate() {
        let mut e = line();
        assert_eq!(e.copy(&names(&["fila", "processador"])), 2);
        let pasted = e.paste().unwrap();
        assert_eq!(pasted, names(&["fila_2", "processador_2"]));
        assert_eq!(position(&e, "fila_2"), [5.0, -2.0, 0.0]);
        assert!(e.outputs("fila_2").contains(&"processador_2".to_string()));
        let again = e.paste().unwrap();
        assert_eq!(position(&e, again[0].as_str()), [7.0, -4.0, 0.0]);
        let dup = e.duplicate(&names(&["saida"])).unwrap();
        assert_eq!(dup, names(&["saida_2"]));
        assert_eq!(e.cut(&names(&["fonte"])).unwrap(), 1);
        assert!(!e.model().objects.iter().any(|o| o.name == "fonte"));
        assert_eq!(e.paste().unwrap(), names(&["fonte"]));
        assert_eq!(
            position(&e, "fonte"),
            [0.0, 0.0, 0.0],
            "a cut pastes back in place"
        );
        assert!(e.has_clipboard());
    }

    #[test]
    fn align_and_distribute() {
        let mut e = line();
        e.nudge(&names(&["fila"]), [0.0, 2.0]).unwrap();
        e.align(&names(&["fonte", "fila", "processador"]), "topo")
            .unwrap();
        assert_eq!(position(&e, "processador")[1], 2.0);
        e.nudge(&names(&["fila"]), [1.0, 0.0]).unwrap();
        e.distribute(&names(&["fonte", "fila", "processador"]), "x")
            .unwrap();
        assert_eq!(position(&e, "fila")[0], 3.0);
        assert!(e.align(&names(&["fila"]), "esquerda").is_err());
        assert!(e.align(&names(&["fila", "saida"]), "nada").is_err());
    }

    #[test]
    fn properties_carry_issues_and_fan_out_to_the_same_kind() {
        let mut e = Editor::new("t");
        e.add("Processor", [0.0; 3]).unwrap();
        e.add("Processor", [2.0, 0.0, 0.0]).unwrap();
        let p = e.properties("processador");
        assert_eq!(p.kind_label, "Processador");
        assert!(
            !p.problems.is_empty(),
            "a processor with no input is a problem"
        );
        e.set_property(
            "processador",
            "capacity",
            &Value::Int(3),
            &names(&["processador_2"]),
        )
        .unwrap();
        let caps: Vec<String> = e
            .model()
            .objects
            .iter()
            .map(|o| schema::read_field(o, "capacity").unwrap())
            .collect();
        assert_eq!(caps, vec!["3", "3"]);
        e.doc.undo();
        assert_eq!(
            schema::read_field(&e.model().objects[1], "capacity").unwrap(),
            "1"
        );
        // Look edits of one gesture are one step.
        e.set_property(
            "processador",
            "visual.color",
            &Value::Text("#102030".into()),
            &[],
        )
        .unwrap();
        e.set_property(
            "processador",
            "visual.color",
            &Value::Text("#405060".into()),
            &[],
        )
        .unwrap();
        e.doc.end_gesture();
        e.doc.undo();
        assert!(e.model().objects[0].visual.is_none());
        let run = e.properties("run");
        assert_eq!(run.kind, "run");
        assert!(run.fields.iter().any(|f| f.path == "stop_time"));
    }

    #[test]
    fn the_edit_replay_draws_invalid_models_and_the_palette_ghosts_exist() {
        let mut e = line();
        e.apply(Command::Connect {
            from: "saida".into(),
            to: "fonte".into(),
        })
        .unwrap();
        e.add("Dispatcher", [0.0, 9.0, 0.0]).unwrap();
        assert!(!e.doc.issues().is_empty());
        let r = edit_replay(e.model());
        assert_eq!(r.blocks.len(), 5);
        assert_eq!(r.connections.len(), 4);
        for entry in palette() {
            let m = palette_model(entry.id).unwrap();
            assert_eq!(m.objects.len(), 1, "{}", entry.id);
        }
        assert!(palette_model("Nada").is_none());
    }

    #[test]
    fn saving_and_opening_keeps_the_model() {
        let mut e = line();
        let dir = std::env::temp_dir().join(format!("utsim-godot-doc-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("linha.ron");
        e.doc.save_as(&path).unwrap();
        assert!(!e.doc.is_dirty());
        let back = Editor::open(&path).unwrap();
        assert_eq!(back.model(), e.model());
        std::fs::remove_dir_all(&dir).ok();
        assert!(Editor::open(&dir.join("nada.ron")).is_err());
    }

    /// The steps of the scripted check `godot/roteiros/g2_tutorial_01.json`, through the
    /// same calls the interface makes (palette, snapping, the panel's paths, connect),
    /// give the model of `examples/tutorial_01_caixa.ron`.
    #[test]
    fn the_tutorial_01_is_built_from_the_palette_and_the_panel() {
        let mut e = Editor::new("novo_modelo");
        // Dropped near the grid points, as the mouse would.
        for (id, x) in [
            ("Source", 0.2),
            ("Queue", 3.9),
            ("Processor", 8.3),
            ("Sink", 11.8),
        ] {
            let at = [snap_to(x, 1.0), snap_to(-0.3, 1.0), 0.0];
            e.add(id, at).unwrap();
        }
        let set = |e: &mut Editor, object: &str, path: &str, v: Value| {
            e.set_property(object, path, &v, &[])
                .unwrap_or_else(|err| panic!("{object}.{path}: {err}"));
        };
        // The library names them "fonte" and "processador"; the example, "chegada" and
        // "caixa" (the queue is "fila" in both).
        set(&mut e, "fonte", "name", Value::Text("chegada".into()));
        set(&mut e, "processador", "name", Value::Text("caixa".into()));
        set(&mut e, "chegada", "interarrival.mean", Value::Float(5.0));
        set(&mut e, "caixa", "process.family", Value::Int(2));
        set(&mut e, "caixa", "process.mean", Value::Float(4.0));
        for (a, b) in [("chegada", "fila"), ("fila", "caixa"), ("caixa", "saida")] {
            e.connect(a, b).unwrap();
        }
        set(
            &mut e,
            "run",
            "model_name",
            Value::Text("Tutorial 01: um caixa".into()),
        );
        set(
            &mut e,
            "run",
            "description",
            Value::Text("Fila M/M/1 para comparar a simulação com a fórmula".into()),
        );
        set(&mut e, "run", "stop_time", Value::Float(100000.0));
        set(&mut e, "run", "warmup", Value::Float(2000.0));
        set(&mut e, "run", "seed", Value::Int(42));
        set(&mut e, "run", "replications", Value::Int(10));
        assert!(e.doc.issues().is_empty(), "{:?}", e.doc.issues());
        let dir = std::env::temp_dir().join(format!("utsim-godot-t01-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let saved = dir.join("tutorial_01.ron");
        e.doc.save_as(&saved).unwrap();
        let example =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/tutorial_01_caixa.ron");
        let diff = file_differences(&saved, &example).unwrap();
        assert!(diff.is_empty(), "{diff:#?}");
        // One change shows up as one line.
        set(&mut e, "caixa", "process.mean", Value::Float(3.0));
        let diff = model_differences(e.model(), Editor::open(&example).unwrap().model());
        assert_eq!(diff.len(), 1, "{diff:?}");
        assert!(diff[0].starts_with("objeto caixa:"), "{diff:?}");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn differences_name_what_changed() {
        let a = line();
        let mut b = line();
        assert!(model_differences(a.model(), b.model()).is_empty());
        b.remove(&names(&["saida"])).unwrap();
        b.doc
            .apply(Command::SetInfo {
                name: "outro".into(),
                description: String::new(),
            })
            .unwrap();
        let diff = model_differences(b.model(), a.model());
        assert!(diff.iter().any(|d| d.starts_with("nome:")), "{diff:?}");
        assert!(diff.iter().any(|d| d == "falta o objeto saida"), "{diff:?}");
        assert!(diff.iter().any(|d| d.starts_with("conexões:")), "{diff:?}");
        let diff = model_differences(a.model(), b.model());
        assert!(diff.iter().any(|d| d == "objeto a mais: saida"), "{diff:?}");
        assert!(file_differences(Path::new("nada.ron"), Path::new("nada.ron")).is_err());
    }

    #[test]
    fn the_miniature_has_one_object_with_the_asset_asked() {
        let e = line();
        let m = look_model(e.model(), "processador", "bancada_kenney").unwrap();
        assert_eq!(m.objects.len(), 1);
        assert!(m.connections.is_empty());
        let o = &m.objects[0];
        assert_eq!(o.position, [0.0; 3]);
        assert_eq!(
            o.visual.as_ref().unwrap().asset.as_deref(),
            Some("bancada_kenney")
        );
        let m = look_model(e.model(), "processador", " ").unwrap();
        assert_eq!(m.objects[0].visual, None, "the default look");
        assert!(look_model(e.model(), "nada", "").is_none());
        // It draws like any edit scene.
        let r = edit_replay(&m);
        assert_eq!(r.blocks.len(), 1);
    }

    #[test]
    fn snapping() {
        assert_eq!(snap_to(1.26, 0.5), 1.5);
        assert_eq!(snap_to(-0.1, 1.0), 0.0);
        assert!(snap_to(-0.1, 1.0).is_sign_positive());
        assert_eq!(snap_to(1.26, 0.0), 1.26);
    }
}
