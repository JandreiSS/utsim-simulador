//! `UtsimDocument`: the Godot class over [`crate::document::Editor`] (a
//! `utsim_edit::Document` with the editor's clipboard and drag state). Every method is a
//! thin conversion between Godot values and the pure core: positions in and out are
//! Godot coordinates (`(x, z, -y)` of the model), names are strings, and a property value
//! is a `Variant` turned into a [`Value`].
//!
//! Methods that change the model return `true` when the command was applied; on `false`
//! the reason is in [`UtsimDocument::last_error`] and nothing changed.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;

use godot::prelude::*;

use crate::aisle_edit;
use crate::aisle_godot;
use crate::dados::{self, FitCache};
use crate::document::{self, Editor, Properties, edit_replay, look_model, palette_model};
use crate::jobs::Task;
use crate::jobs_class::{UtsimJob, job_object, variant_of_json};
use crate::network_edit;
use crate::playback::Playback;
use crate::schema::{self, Field, Value};
use crate::{UtsimModel, UtsimPlayback, put, strings};

/// Godot point to model coordinates.
fn to_model(v: Vector3) -> [f64; 3] {
    [f64::from(v.x), -f64::from(v.z), f64::from(v.y)]
}

/// Model point to Godot coordinates.
fn to_godot(p: [f64; 3]) -> Vector3 {
    Vector3::new(p[0] as f32, p[2] as f32, -(p[1] as f32))
}

fn names_of(list: &PackedStringArray) -> Vec<String> {
    list.as_slice().iter().map(|s| s.to_string()).collect()
}

/// A property value from GDScript.
fn value_of(v: &Variant) -> Value {
    match v.get_type() {
        VariantType::NIL => Value::Null,
        VariantType::BOOL => Value::Bool(v.to::<bool>()),
        VariantType::INT => Value::Int(v.to::<i64>()),
        VariantType::FLOAT => Value::Float(v.to::<f64>()),
        VariantType::STRING | VariantType::STRING_NAME => {
            Value::Text(v.to::<GString>().to_string())
        }
        VariantType::PACKED_STRING_ARRAY => Value::List(names_of(&v.to::<PackedStringArray>())),
        _ => Value::Text(v.stringify().to_string()),
    }
}

fn variant_of(v: &Value) -> Variant {
    match v {
        Value::Null => Variant::nil(),
        Value::Bool(b) => b.to_variant(),
        Value::Int(i) => i.to_variant(),
        Value::Float(f) => f.to_variant(),
        Value::Text(t) => GString::from(t.as_str()).to_variant(),
        Value::List(l) => strings(l).to_variant(),
    }
}

fn field_dict(f: &Field) -> VarDictionary {
    let mut d = VarDictionary::new();
    put(&mut d, "path", GString::from(f.path.as_str()));
    put(&mut d, "label", GString::from(f.label.as_str()));
    put(&mut d, "type", f.ty.name());
    d.set(&"value".to_variant(), &variant_of(&f.value));
    let mut choices = VarArray::new();
    for c in &f.choices {
        let mut e = VarDictionary::new();
        put(&mut e, "value", GString::from(c.value.as_str()));
        put(&mut e, "label", GString::from(c.label.as_str()));
        put(&mut e, "help", GString::from(c.help.as_str()));
        put(&mut e, "group", GString::from(c.group.as_str()));
        choices.push(&e.to_variant());
    }
    put(&mut d, "choices", choices);
    put(&mut d, "unit", f.unit);
    put(&mut d, "help", GString::from(f.help.as_str()));
    put(&mut d, "section", f.section);
    put(&mut d, "depth", i64::from(f.depth));
    put(&mut d, "optional", f.optional);
    put(&mut d, "enabled", f.enabled);
    match f.min {
        Some(m) => put(&mut d, "min", m),
        None => d.set(&"min".to_variant(), &Variant::nil()),
    }
    if let Some(view) = &f.dist {
        let mut e = VarDictionary::new();
        put(&mut e, "family", view.family as i64);
        put(&mut e, "text", GString::from(view.text.as_str()));
        put(&mut e, "mean", view.mean);
        let mut params = VarArray::new();
        for p in &view.params {
            let mut q = VarDictionary::new();
            put(&mut q, "key", p.key);
            put(&mut q, "label", p.label);
            put(&mut q, "value", p.value);
            put(&mut q, "integer", p.integer);
            params.push(&q.to_variant());
        }
        put(&mut e, "params", params);
        put(&mut d, "dist", e);
    }
    d
}

fn properties_dict(p: &Properties) -> VarDictionary {
    let mut d = VarDictionary::new();
    put(&mut d, "name", GString::from(p.name.as_str()));
    put(&mut d, "kind", p.kind);
    put(&mut d, "kind_label", p.kind_label);
    let mut fields = VarArray::new();
    for f in &p.fields {
        fields.push(&field_dict(f).to_variant());
    }
    put(&mut d, "fields", fields);
    put(&mut d, "problems", strings(&p.problems));
    put(&mut d, "warnings", strings(&p.warnings));
    put(&mut d, "outputs", strings(&p.outputs));
    put(&mut d, "inputs", strings(&p.inputs));
    d
}

fn issues_array(list: &[utsim_edit::Issue]) -> VarArray {
    let mut out = VarArray::new();
    for i in list {
        let mut e = VarDictionary::new();
        put(
            &mut e,
            "object",
            GString::from(i.object.as_deref().unwrap_or("")),
        );
        put(&mut e, "message", GString::from(i.message.as_str()));
        out.push(&e.to_variant());
    }
    out
}

/// The scene of a model as it is being edited (no run): `None` if building it panicked
/// (a model too broken to draw), which the caller reports.
fn edit_playback(
    model: &utsim_model::Model,
    dir: Option<&std::path::Path>,
    skeletal: bool,
) -> Option<Playback> {
    catch_unwind(AssertUnwindSafe(|| {
        Playback::new(&edit_replay(model), Some(model), dir, skeletal)
    }))
    .ok()
}

fn playback_object(core: Playback) -> Gd<UtsimPlayback> {
    Gd::from_init_fn(|base| UtsimPlayback {
        core: Some(core),
        base,
    })
}

/// A model being edited, with undo and redo.
#[derive(GodotClass)]
#[class(base = RefCounted, init)]
pub struct UtsimDocument {
    pub(crate) editor: Editor,
    /// The one-writer lock of the file (`trava_modelo`).
    pub(crate) trava: crate::trava_modelo::TravaModelo,
    /// What the file held when we last read or wrote it (`disco.rs`).
    marca: Option<crate::disco::Marca>,
    last_error: String,
    fits: FitCache,
    base: Base<RefCounted>,
}

/// A Godot value as JSON (dictionaries of numbers, text, booleans and lists).
fn json_of(v: &Variant) -> serde_json::Value {
    use serde_json::Value as J;
    match v.get_type() {
        VariantType::BOOL => J::Bool(v.to::<bool>()),
        VariantType::INT => J::from(v.to::<i64>()),
        VariantType::FLOAT => J::from(v.to::<f64>()),
        VariantType::STRING | VariantType::STRING_NAME => J::String(v.to::<GString>().to_string()),
        VariantType::PACKED_FLOAT64_ARRAY => {
            J::from(v.to::<PackedFloat64Array>().as_slice().to_vec())
        }
        VariantType::ARRAY => J::Array(
            v.to::<VarArray>()
                .iter_shared()
                .map(|x| json_of(&x))
                .collect(),
        ),
        VariantType::DICTIONARY => J::Object(
            v.to::<VarDictionary>()
                .iter_shared()
                .map(|(k, x)| (k.stringify().to_string(), json_of(&x)))
                .collect(),
        ),
        _ => J::Null,
    }
}

impl UtsimDocument {
    pub(crate) fn data_list(&self) -> Vec<serde_json::Value> {
        dados::data_fields(self.editor.model(), self.base_dir().as_deref(), &self.fits)
    }

    /// The entries of `data_list` of one object (`"run"`: the run's).
    pub(crate) fn data_list_of(&self, object: &str) -> Vec<serde_json::Value> {
        dados::data_fields_of(
            self.editor.model(),
            object,
            self.base_dir().as_deref(),
            &self.fits,
        )
    }

    fn base_dir(&self) -> Option<PathBuf> {
        self.editor
            .doc
            .path()
            .and_then(|p| p.parent())
            .map(|p| p.to_path_buf())
    }

    /// A path from the panel: absolute, or relative to the model's folder.
    fn data_path(&self, path: &str) -> PathBuf {
        let p = PathBuf::from(path);
        match self.base_dir() {
            Some(b) if p.is_relative() => b.join(p),
            _ => p,
        }
    }

    /// Records the outcome of an edit: `true` when it went through.
    fn done(&mut self, r: Result<(), String>) -> bool {
        match r {
            Ok(()) => {
                self.last_error.clear();
                true
            }
            Err(e) => {
                self.last_error = e;
                false
            }
        }
    }

    /// Refuses writing over `file` when another app wrote it after we read it.
    fn unchanged_on_disk(&self, file: &std::path::Path) -> Result<(), String> {
        match crate::disco::decidir(self.marca, crate::disco::marca(file), true) {
            crate::disco::Disco::Igual => Ok(()),
            _ => Err(crate::disco::recusa()),
        }
    }

    fn file_result(&mut self, r: Result<(), String>) -> VarDictionary {
        let ok = self.done(r);
        let mut d = VarDictionary::new();
        put(&mut d, "ok", ok);
        put(&mut d, "error", GString::from(self.last_error.as_str()));
        d
    }
}

#[godot_api]
impl UtsimDocument {
    /// Starts an empty model called `name`.
    #[func]
    fn new_model(&mut self, name: GString) {
        self.editor = Editor::new(&name.to_string());
        self.trava.soltar();
        self.marca = None;
        self.last_error.clear();
    }

    /// Opens `path`; the model may be incomplete (its problems are listed). Returns
    /// `{ok, error}`; on error the current document stays.
    #[func]
    fn open(&mut self, path: GString) -> VarDictionary {
        let file = PathBuf::from(path.to_string());
        let r = Editor::open(&file).map(|e| self.editor = e);
        if r.is_ok() {
            self.trava.abrir(&file);
            self.marca = crate::disco::marca(&file);
        }
        self.file_result(r)
    }

    /// Saves over the file; refused while another app or person holds its lock, and when
    /// another app wrote the file after we read it.
    #[func]
    fn save(&mut self) -> VarDictionary {
        let file = self.editor.doc.path().map(|p| p.to_path_buf());
        let r = match &file {
            Some(f) => self
                .trava
                .antes_de_gravar(f)
                .and_then(|()| self.unchanged_on_disk(f)),
            None => Ok(()),
        }
        .and_then(|()| self.editor.doc.save().map_err(|e| e.to_string()));
        if r.is_ok()
            && let Some(f) = &file
        {
            self.marca = crate::disco::marca(f);
        }
        self.file_result(r)
    }

    #[func]
    fn save_as(&mut self, path: GString) -> VarDictionary {
        let file = PathBuf::from(path.to_string());
        let same = self.editor.doc.path() == Some(file.as_path());
        let r = self
            .trava
            .antes_de_gravar(&file)
            .and_then(|()| {
                if same {
                    self.unchanged_on_disk(&file)
                } else {
                    Ok(())
                }
            })
            .and_then(|()| {
                self.editor
                    .doc
                    .save_as(file.clone())
                    .map_err(|e| e.to_string())
            });
        if r.is_ok() {
            self.marca = crate::disco::marca(&file);
        }
        self.file_result(r)
    }

    /// Whether the file changed on disk since we read or wrote it (another app saved
    /// it): `""` (no), `recarregar` (no local change: read it again with `reload`) or
    /// `conflito` (local changes too: "Salvar" over it is refused).
    #[func]
    fn disk_check(&self) -> GString {
        let Some(f) = self.editor.doc.path() else {
            return GString::new();
        };
        use crate::disco::Disco;
        match crate::disco::decidir(
            self.marca,
            crate::disco::marca(f),
            self.editor.doc.is_dirty(),
        ) {
            Disco::Igual => "",
            Disco::Recarregar => "recarregar",
            Disco::Conflito => "conflito",
        }
        .into()
    }

    /// Reads the file again (what another app saved), dropping local changes. `{ok,
    /// error}`.
    #[func]
    fn reload(&mut self) -> VarDictionary {
        match self.editor.doc.path().map(|p| p.to_path_buf()) {
            Some(f) => self.open(GString::from(f.to_string_lossy().as_ref())),
            None => self.file_result(Err(crate::texto::tx("godot-doc-sem_arquivo").into())),
        }
    }

    /// Renews the lock of the file (every minute, from the main scene); takes it when the
    /// other writer let it go.
    #[func]
    fn renew_lock(&mut self) {
        self.trava.renovar();
    }

    /// Opens `app` (`qualidade`, `seguranca`) on `node` of the saved model, handing it the
    /// lock (`outro_app.rs`, `TravaModelo::ceder`). `""`, or why it did not open. The main
    /// scene saves first: the other app reads the file.
    #[func]
    fn open_in_app(&mut self, app: GString, node: GString) -> GString {
        let Some(a) = crate::outro_app::App::de(&app.to_string()) else {
            return GString::from("App desconhecido.");
        };
        if a == crate::outro_app::App::Estatistica {
            return GString::from(self.open_study_in_stats(&node.to_string()).as_str());
        }
        let Some(file) = self.editor.doc.path().map(|p| p.to_path_buf()) else {
            return GString::from(crate::texto::tx("godot-doc-salve_antes_outro_app"));
        };
        let file = std::fs::canonicalize(&file)
            .map(|p| {
                // Without the `\\?\` prefix of Windows, which other programs may not read.
                PathBuf::from(p.to_string_lossy().trim_start_matches(r"\\?\"))
            })
            .unwrap_or(file);
        let had = self.trava.pode_gravar();
        if had {
            self.trava
                .ceder(a.produto(), utsim_pasta::trava::agora_ms());
        }
        match crate::outro_app::abrir(a, &file, &node.to_string()) {
            Ok(()) => GString::new(),
            Err(e) => {
                if had {
                    // Nobody to hand it to: ours again.
                    self.trava.soltar();
                    self.trava.abrir(&file);
                }
                GString::from(e.as_str())
            }
        }
    }

    /// The readings of the time study of person `node` as a spreadsheet in the UTSim
    /// Estatística (`ui_fadiga::csv`, written to the temporary folder): `""`, or why not.
    /// The model is not handed over: the other app only reads the data.
    fn open_study_in_stats(&self, node: &str) -> String {
        let Some(text) = crate::ui_fadiga::csv(self.editor.model(), node) else {
            return crate::texto::fx(
                "godot-doc-sem_estudo",
                &[("no", crate::texto::sx(node.to_string()))],
            );
        };
        let model = self
            .editor
            .doc
            .path()
            .and_then(|p| p.file_stem())
            .map_or("modelo".to_string(), |s| s.to_string_lossy().into_owned());
        let dir = std::env::temp_dir().join("utsim").join("estudos");
        let file = dir.join(crate::ui_fadiga::csv_name(&model, node));
        if let Err(e) = std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&file, text)) {
            return crate::texto::fx(
                "godot-doc-nao_gravou",
                &[
                    ("arquivo", crate::texto::sx(file.display().to_string())),
                    ("erro", crate::texto::sx(e.to_string())),
                ],
            );
        }
        match crate::outro_app::abrir_arquivo(crate::outro_app::App::Estatistica, &file) {
            Ok(()) => String::new(),
            Err(e) => e,
        }
    }

    /// "Em edição por ..." when another app or person holds the lock, else `""`.
    #[func]
    fn lock_notice(&self) -> GString {
        GString::from(self.trava.aviso().unwrap_or_default().as_str())
    }

    /// File of the document, or `""` before the first save.
    #[func]
    fn path(&self) -> GString {
        self.editor.doc.path().map_or_else(GString::new, |p| {
            GString::from(p.to_string_lossy().replace('\\', "/").as_str())
        })
    }

    #[func]
    fn name(&self) -> GString {
        GString::from(self.editor.model().name.as_str())
    }

    #[func]
    fn last_error(&self) -> GString {
        GString::from(self.last_error.as_str())
    }

    /// A text of the interface in the language of now, for the GDScript side:
    /// `texto("godot-gd-…", [valores])`, the values being `{ $p1 }`, `{ $p2 }`… of the
    /// message (a number counts for the plural).
    #[func]
    fn texto(&self, chave: GString, valores: Array<Variant>) -> GString {
        use crate::texto::{dx, fx, sx, vx};
        let nomes: Vec<String> = (1..=valores.len()).map(|k| format!("p{k}")).collect();
        let valores: Vec<utsim_idiomas::Valor<'static>> = valores
            .iter_shared()
            .map(|v| match v.get_type() {
                VariantType::INT => vx(&v.to::<i64>()),
                VariantType::FLOAT => dx(format!("{}", v.to::<f64>())),
                _ => sx(v.stringify().to_string()),
            })
            .collect();
        let pares: Vec<(&str, utsim_idiomas::Valor<'static>)> =
            nomes.iter().map(String::as_str).zip(valores).collect();
        GString::from(fx(&chave.to_string(), &pares).as_str())
    }

    #[func]
    fn is_dirty(&self) -> bool {
        self.editor.doc.is_dirty()
    }

    /// The replications of the model (`run.replications`): what Executar runs.
    #[func]
    fn replications(&self) -> i64 {
        i64::from(self.editor.doc.model().run.replications)
    }

    /// Changes with every edit, undo and redo: equal revisions mean the same model.
    #[func]
    fn revision(&self) -> i64 {
        self.editor.doc.revision() as i64
    }

    #[func]
    fn can_undo(&self) -> bool {
        self.editor.doc.can_undo()
    }

    #[func]
    fn can_redo(&self) -> bool {
        self.editor.doc.can_redo()
    }

    #[func]
    fn undo(&mut self) -> bool {
        self.editor.doc.undo()
    }

    #[func]
    fn redo(&mut self) -> bool {
        self.editor.doc.redo()
    }

    /// Switches on the content series and the histograms the model leaves off
    /// (`run.sample_interval` from the simulated time, `run.histogram_bins` = 20), as one
    /// undo step: `{ok, sample_interval, histogram_bins}` (a value of 0 for a setting that
    /// was already on). On failure `last_error` says why.
    #[func]
    fn enable_samples(&mut self) -> VarDictionary {
        let r = self.editor.enable_samples();
        let mut d = VarDictionary::new();
        let (interval, bins) = r.as_ref().map_or((None, None), |v| *v);
        let ok = self.done(r.map(|_| ()));
        put(&mut d, "ok", ok);
        put(&mut d, "sample_interval", interval.unwrap_or(0.0));
        put(&mut d, "histogram_bins", bins.unwrap_or(0) as i64);
        d
    }

    /// Ends a gesture (a colour drag), so the next edit is a step of its own.
    #[func]
    fn end_gesture(&mut self) {
        self.editor.doc.end_gesture();
    }

    /// The floor's colour (`floor_marking.floor_color`, the default grey without one) and
    /// the grid's on it (`grid.rs`), `[floor, grid]`.
    #[func]
    fn floor_colors(&self) -> PackedColorArray {
        let marking = self.editor.doc.model().marking();
        let floor = crate::grid::floor_color(marking.floor_color.as_deref());
        let grid = crate::grid::grid_color(floor);
        let c = |v: [f32; 3]| Color::from_rgb(v[0], v[1], v[2]);
        PackedColorArray::from(&[c(floor), c(grid)][..])
    }

    /// The saved RON text of the model.
    #[func]
    fn text(&self) -> GString {
        GString::from(self.editor.doc.to_text().as_str())
    }

    /// Adds palette entry `id` at Godot point `at`, snapped to `step` (0: no grid).
    /// Returns the new name, or `""`.
    #[func]
    fn add(&mut self, id: GString, at: Vector3, step: f64) -> GString {
        let mut p = to_model(at);
        p[0] = document::snap_to(p[0], step);
        p[1] = document::snap_to(p[1], step);
        p[2] = 0.0;
        match self.editor.add(&id.to_string(), p) {
            Ok(name) => {
                self.last_error.clear();
                GString::from(name.as_str())
            }
            Err(e) => {
                self.last_error = e;
                GString::new()
            }
        }
    }

    #[func]
    fn remove(&mut self, names: PackedStringArray) -> bool {
        let r = self.editor.remove(&names_of(&names));
        self.done(r)
    }

    #[func]
    fn connect_objects(&mut self, from: GString, to: GString) -> bool {
        let r = self.editor.connect(&from.to_string(), &to.to_string());
        self.done(r)
    }

    /// The drag of the Equipe tool (`document::Editor::team_link`): `{ok, message}`.
    #[func]
    fn team_link(&mut self, from: GString, to: GString, operators: bool) -> VarDictionary {
        let r = self
            .editor
            .team_link(&from.to_string(), &to.to_string(), operators);
        let mut d = VarDictionary::new();
        match r {
            Ok(m) => {
                self.last_error.clear();
                put(&mut d, "ok", true);
                put(&mut d, "message", GString::from(m.as_str()));
            }
            Err(e) => {
                put(&mut d, "ok", false);
                put(&mut d, "message", GString::from(e.as_str()));
                self.last_error = e;
            }
        }
        d
    }

    #[func]
    fn disconnect_objects(&mut self, from: GString, to: GString) -> bool {
        let r = self.editor.disconnect(&from.to_string(), &to.to_string());
        self.done(r)
    }

    /// Moves output `index` (0-based) of `from` by `delta` places in the port order.
    #[func]
    fn move_connection(&mut self, from: GString, index: i64, delta: i64) -> bool {
        let r = self
            .editor
            .move_connection(&from.to_string(), index.max(0) as usize, delta);
        self.done(r)
    }

    #[func]
    fn begin_drag(&mut self, names: PackedStringArray) {
        self.editor.begin_drag(&names_of(&names));
    }

    /// Moves the dragged objects by `delta` (Godot floor vector) from where the drag
    /// started, snapping the first one to `step`.
    #[func]
    fn drag(&mut self, delta: Vector3, step: f64) -> bool {
        let d = to_model(delta);
        let r = self.editor.drag([d[0], d[1]], step);
        self.done(r)
    }

    #[func]
    fn end_drag(&mut self) {
        self.editor.end_drag();
    }

    /// Moves `names` by `delta` (Godot floor vector) in one step.
    #[func]
    fn nudge(&mut self, names: PackedStringArray, delta: Vector3) -> bool {
        let d = to_model(delta);
        let r = self.editor.nudge(&names_of(&names), [d[0], d[1]]);
        self.done(r)
    }

    /// Turns the fixed objects of `names` by `degrees` (counter-clockwise seen from above),
    /// each about its centre, in one undo step; how many turned (0: none, see `last_error`).
    #[func]
    fn rotate_by(&mut self, names: PackedStringArray, degrees: f64) -> i64 {
        match self.editor.rotate_by(&names_of(&names), degrees) {
            Ok(n) => {
                self.done(Ok(()));
                n as i64
            }
            Err(e) => {
                self.last_error = e;
                0
            }
        }
    }

    /// A turn of the rotate handle begins (its steps merge into one undo step until
    /// `end_drag`).
    #[func]
    fn begin_rotate(&mut self) {
        self.editor.begin_rotate();
    }

    /// The rotate handle turned `name` to `degrees` (`visual.yaw`).
    #[func]
    fn rotate_drag(&mut self, name: GString, degrees: f64) -> bool {
        let r = self.editor.rotate_drag(&name.to_string(), degrees);
        self.done(r)
    }

    #[func]
    fn copy(&mut self, names: PackedStringArray) -> i64 {
        self.editor.copy(&names_of(&names)) as i64
    }

    #[func]
    fn cut(&mut self, names: PackedStringArray) -> i64 {
        match self.editor.cut(&names_of(&names)) {
            Ok(n) => n as i64,
            Err(e) => {
                self.last_error = e;
                0
            }
        }
    }

    #[func]
    fn has_clipboard(&self) -> bool {
        self.editor.has_clipboard()
    }

    /// Pastes the clipboard; returns the new names (empty on error).
    #[func]
    fn paste(&mut self) -> PackedStringArray {
        match self.editor.paste() {
            Ok(n) => strings(&n),
            Err(e) => {
                self.last_error = e;
                PackedStringArray::new()
            }
        }
    }

    #[func]
    fn duplicate(&mut self, names: PackedStringArray) -> PackedStringArray {
        match self.editor.duplicate(&names_of(&names)) {
            Ok(n) => strings(&n),
            Err(e) => {
                self.last_error = e;
                PackedStringArray::new()
            }
        }
    }

    /// `how`: `esquerda`, `centro_x`, `direita`, `topo`, `centro_y` or `base`.
    #[func]
    fn align(&mut self, names: PackedStringArray, how: GString) -> bool {
        let r = self.editor.align(&names_of(&names), &how.to_string());
        self.done(r)
    }

    /// `axis`: `x` or `y` (model plan axes).
    #[func]
    fn distribute(&mut self, names: PackedStringArray, axis: GString) -> bool {
        let r = self.editor.distribute(&names_of(&names), &axis.to_string());
        self.done(r)
    }

    /// The path network: `{nodes: [{name, position (Godot), model_position}], edges:
    /// [{from, to, two_way, capacity (0: no limit), controlled, length}]}`.
    #[func]
    fn network(&self) -> VarDictionary {
        let model = self.editor.model();
        let mut nodes = VarArray::new();
        for n in network_edit::nodes(model) {
            let mut d = VarDictionary::new();
            put(&mut d, "name", GString::from(n.name.as_str()));
            put(&mut d, "position", to_godot(n.position));
            put(
                &mut d,
                "model_position",
                Vector3::new(
                    n.position[0] as f32,
                    n.position[1] as f32,
                    n.position[2] as f32,
                ),
            );
            nodes.push(&d.to_variant());
        }
        let mut edges = VarArray::new();
        for e in network_edit::edges(model) {
            let mut d = VarDictionary::new();
            put(&mut d, "from", GString::from(e.from.as_str()));
            put(&mut d, "to", GString::from(e.to.as_str()));
            put(&mut d, "two_way", e.two_way);
            put(&mut d, "capacity", e.capacity.unwrap_or(0) as i64);
            put(&mut d, "controlled", e.controlled());
            put(&mut d, "length", e.length);
            let line: PackedVector3Array = e.line.iter().map(|p| to_godot(*p)).collect();
            put(&mut d, "line", line);
            edges.push(&d.to_variant());
        }
        let mut d = VarDictionary::new();
        put(&mut d, "nodes", nodes);
        put(&mut d, "edges", edges);
        d
    }

    /// Adds a node at Godot point `at` (snapped to `step`) and, when `from` is not
    /// empty, the edge `from -> new` (one undo step). Returns the new name, or `""`.
    #[func]
    fn add_node(&mut self, at: Vector3, step: f64, from: GString, two_way: bool) -> GString {
        let f = from.to_string();
        let r = self.editor.add_node(
            to_model(at),
            step,
            (!f.is_empty()).then_some(f.as_str()),
            two_way,
        );
        match r {
            Ok(name) => {
                self.last_error.clear();
                GString::from(name.as_str())
            }
            Err(e) => {
                self.last_error = e;
                GString::new()
            }
        }
    }

    #[func]
    fn move_node(&mut self, name: GString, at: Vector3, step: f64) -> bool {
        let r = self.editor.move_node(&name.to_string(), to_model(at), step);
        self.done(r)
    }

    #[func]
    fn rename_node(&mut self, from: GString, to: GString) -> bool {
        let r = self.editor.rename_node(&from.to_string(), &to.to_string());
        self.done(r)
    }

    #[func]
    fn remove_nodes(&mut self, names: PackedStringArray) -> bool {
        let r = self.editor.remove_nodes(&names_of(&names));
        self.done(r)
    }

    #[func]
    fn add_edge(&mut self, from: GString, to: GString, two_way: bool) -> bool {
        let r = self
            .editor
            .add_edge(&from.to_string(), &to.to_string(), two_way);
        self.done(r)
    }

    /// Direction and capacity of the edge `from -> to` (`capacity` 0: no limit; with a
    /// capacity the edge is controlled, drawn in red).
    #[func]
    fn set_edge(&mut self, from: GString, to: GString, two_way: bool, capacity: i64) -> bool {
        let r = self.editor.set_edge(
            &from.to_string(),
            &to.to_string(),
            two_way,
            capacity.max(0) as usize,
        );
        self.done(r)
    }

    #[func]
    fn reverse_edge(&mut self, from: GString, to: GString) -> bool {
        let r = self.editor.reverse_edge(&from.to_string(), &to.to_string());
        self.done(r)
    }

    #[func]
    fn remove_edge(&mut self, from: GString, to: GString) -> bool {
        let r = self.editor.remove_edge(&from.to_string(), &to.to_string());
        self.done(r)
    }

    /// The node within `radius` metres of Godot point `at`, or `""`.
    #[func]
    fn node_near(&self, at: Vector3, radius: f64) -> GString {
        self.editor
            .node_near(to_model(at), radius)
            .map_or_else(GString::new, |n| GString::from(n.as_str()))
    }

    // -- Circulation aisles, obstacles and access points (G4) -----------------------------

    /// The aisles in model order: `{name, kind ("pedestrian" | "forklift" | "mixed"),
    /// kind_label, points (Godot, on the floor), model_points, width, two_way, secondary,
    /// profile ("" | "Brasil" | "Branco" | "Custom"), length}`.
    #[func]
    fn aisles(&self) -> VarArray {
        aisle_godot::aisles(self.editor.model())
    }

    /// The polygons of the floor marking of the model as it is now: `{source, pattern
    /// ("continuous" | "zebra" | "arrow"), color, polygon}`.
    #[func]
    fn floor_marks(&self) -> VarArray {
        aisle_godot::marks(Some(self.editor.model()))
    }

    /// Pedestrian x vehicle crossings: `{name, position, radius}`.
    #[func]
    fn crossings(&self) -> VarArray {
        aisle_godot::crossings(Some(self.editor.model()))
    }

    /// The obstacles resources keep clear of: `{name, kind ("objeto" | "parede"),
    /// polygon, clearance}`.
    #[func]
    fn obstacles(&self) -> VarArray {
        aisle_godot::obstacles(self.editor.model())
    }

    /// The access point of each fixed object: `{object, point, center, custom}`.
    #[func]
    fn access_points(&self) -> VarArray {
        aisle_godot::access_points(self.editor.model())
    }

    /// Where a point of an aisle lands when put at `at`: on a vertex or a line of another
    /// aisle within `radius` metres, else on the grid of `step` (0: no grid). `skip_index`
    /// >= 0 leaves out that vertex of `skip` (the one being moved).
    #[func]
    fn aisle_snap(
        &self,
        at: Vector3,
        step: f64,
        radius: f64,
        skip: GString,
        skip_index: i64,
    ) -> Vector3 {
        let p = aisle_godot::plan(at);
        let skip = skip.to_string();
        let skip =
            (skip_index >= 0 && !skip.is_empty()).then_some((skip.as_str(), skip_index as usize));
        let q = aisle_edit::snap_to_aisles(self.editor.model(), p, radius, skip)
            .unwrap_or([document::snap_to(p[0], step), document::snap_to(p[1], step)]);
        aisle_godot::point(q)
    }

    /// The vertex of an aisle within `radius` metres of `at`: `{name, index}`, or `{}`.
    #[func]
    fn aisle_vertex_near(&self, at: Vector3, radius: f64) -> VarDictionary {
        let mut d = VarDictionary::new();
        if let Some((name, index)) =
            aisle_edit::vertex_near(self.editor.model(), aisle_godot::plan(at), radius)
        {
            put(&mut d, "name", GString::from(name.as_str()));
            put(&mut d, "index", index as i64);
        }
        d
    }

    /// Adds an aisle along `points` (Godot, already snapped); `width` 0 takes the default
    /// of its kind. Returns its name, or `""`.
    #[func]
    fn add_aisle(
        &mut self,
        points: PackedVector3Array,
        kind: GString,
        width: f64,
        two_way: bool,
    ) -> GString {
        let line: Vec<[f64; 2]> = points
            .as_slice()
            .iter()
            .map(|v| aisle_godot::plan(*v))
            .collect();
        match self
            .editor
            .add_aisle(&line, &kind.to_string(), width, two_way)
        {
            Ok(name) => {
                self.last_error.clear();
                GString::from(name.as_str())
            }
            Err(e) => {
                self.last_error = e;
                GString::new()
            }
        }
    }

    #[func]
    fn move_aisle_point(&mut self, name: GString, index: i64, at: Vector3) -> bool {
        let r = self.editor.move_aisle_point(
            &name.to_string(),
            index.max(0) as usize,
            aisle_godot::plan(at),
        );
        self.done(r)
    }

    #[func]
    fn insert_aisle_point(&mut self, name: GString, index: i64, at: Vector3) -> bool {
        let r = self.editor.insert_aisle_point(
            &name.to_string(),
            index.max(0) as usize,
            aisle_godot::plan(at),
        );
        self.done(r)
    }

    #[func]
    fn remove_aisle_point(&mut self, name: GString, index: i64) -> bool {
        let r = self
            .editor
            .remove_aisle_point(&name.to_string(), index.max(0) as usize);
        self.done(r)
    }

    /// The right panel of a tool of Editar as `ui_form` rows (JSON): `tool` is `rede`
    /// ({node, edge, two_way}), `corredor` ({selected, vertex, new_kind, new_width,
    /// new_two_way}), `zona` ({selected}) or `ligacao` ({from, to}).
    #[func]
    fn tool_panel(&self, tool: GString, state: VarDictionary) -> GString {
        use crate::tool_panels as tp;
        let model = self.editor.model();
        let issues = self.editor.doc.issues();
        let st = |k: &str| state.get(k).map(|v| v.to_string()).unwrap_or_default();
        let int = |k: &str| state.get(k).and_then(|v| v.try_to::<i64>().ok());
        let flag = |k: &str| {
            state
                .get(k)
                .and_then(|v| v.try_to::<bool>().ok())
                .unwrap_or(false)
        };
        let rows = match tool.to_string().as_str() {
            "rede" => {
                let edge: Vec<String> = state
                    .get("edge")
                    .and_then(|v| v.try_to::<VarArray>().ok())
                    .map(|a| a.iter_shared().map(|v| v.to_string()).collect())
                    .unwrap_or_default();
                tp::network(
                    model,
                    &issues,
                    &tp::NetSel {
                        node: st("node"),
                        edge: (edge.len() == 2).then(|| (edge[0].clone(), edge[1].clone())),
                        two_way: flag("two_way"),
                    },
                )
            }
            "corredor" => tp::aisles(
                model,
                &issues,
                &self.editor.doc.warnings(),
                &tp::AisleSel {
                    selected: st("selected"),
                    vertex: int("vertex").filter(|v| *v >= 0).map(|v| v as usize),
                    new_kind: st("new_kind"),
                    new_width: state
                        .get("new_width")
                        .and_then(|v| v.try_to::<f64>().ok())
                        .unwrap_or(1.2),
                    new_two_way: flag("new_two_way"),
                },
            ),
            "zona" => tp::zones(model, &issues, &st("selected")),
            "ligacao" => tp::link(&st("from"), &st("to")),
            _ => Vec::new(),
        };
        GString::from(serde_json::Value::Array(rows).to_string().as_str())
    }

    // -- Risk zones (`Model.zones`), edited by the Zona tool -----------------------------

    /// The risk zones: `{name, kind, kind_label, level (0 = none), ppe, points (floor,
    /// Godot)}`.
    #[func]
    fn zones(&self) -> VarArray {
        let mut out = VarArray::new();
        for z in &self.editor.model().zones {
            let mut d = VarDictionary::new();
            d.set("name", &GString::from(z.name.as_str()));
            let key = crate::zone_edit::kind_key(z.kind);
            d.set("kind", &GString::from(key));
            d.set(
                "kind_label",
                &GString::from(crate::zone_edit::kind_label(z.kind)),
            );
            d.set("level", z.level.map_or(0, i64::from));
            let ppe: PackedStringArray = z.ppe.iter().map(|p| GString::from(p.as_str())).collect();
            d.set("ppe", &ppe);
            let pts: PackedVector3Array =
                z.polygon.iter().map(|p| aisle_godot::point(*p)).collect();
            d.set("points", &pts);
            out.push(&d.to_variant());
        }
        out
    }

    /// The kinds of zone for the panel: `[label, key]` pairs.
    #[func]
    fn zone_kinds(&self) -> VarArray {
        let mut out = VarArray::new();
        for (kind, key, _) in crate::zone_edit::kinds() {
            let mut a = VarArray::new();
            a.push(&GString::from(crate::zone_edit::kind_label(kind)).to_variant());
            a.push(&GString::from(key).to_variant());
            out.push(&a.to_variant());
        }
        out
    }

    /// The protective equipment the panel offers.
    #[func]
    fn ppe_choices(&self) -> PackedStringArray {
        crate::zone_edit::ppe_choices(self.editor.model())
            .iter()
            .map(|p| GString::from(p.as_str()))
            .collect()
    }

    /// A new zone along `points` (Godot floor points): its name, or `""`.
    #[func]
    fn add_zone(&mut self, points: PackedVector3Array) -> GString {
        let poly = points
            .as_slice()
            .iter()
            .map(|v| aisle_godot::plan(*v))
            .collect();
        let r = crate::zone_edit::add(self.editor.model(), poly)
            .and_then(|(name, c)| self.editor.apply(c).map(|_| name));
        match r {
            Ok(name) => {
                self.last_error.clear();
                GString::from(name.as_str())
            }
            Err(e) => {
                self.last_error = e;
                GString::new()
            }
        }
    }

    #[func]
    fn set_zone_points(&mut self, name: GString, points: PackedVector3Array) -> bool {
        let poly = points
            .as_slice()
            .iter()
            .map(|v| aisle_godot::plan(*v))
            .collect();
        let r = crate::zone_edit::set_polygon(self.editor.model(), &name.to_string(), poly)
            .and_then(|c| self.editor.apply(c));
        self.done(r)
    }

    /// One field of zone `name`: `name`, `kind`, `level` or `ppe` (toggles the item).
    #[func]
    fn set_zone_field(&mut self, name: GString, field: GString, value: GString) -> bool {
        let r = crate::zone_edit::set_field(
            self.editor.model(),
            &name.to_string(),
            &field.to_string(),
            &value.to_string(),
        )
        .and_then(|c| self.editor.apply(c));
        self.done(r)
    }

    #[func]
    fn remove_zone(&mut self, name: GString) -> bool {
        let r = crate::zone_edit::remove(self.editor.model(), &name.to_string())
            .and_then(|c| self.editor.apply(c));
        self.done(r)
    }

    #[func]
    fn remove_aisle(&mut self, name: GString) -> bool {
        let r = self.editor.remove_aisle(&name.to_string());
        self.done(r)
    }

    #[func]
    fn rename_aisle(&mut self, from: GString, to: GString) -> bool {
        let r = self.editor.rename_aisle(&from.to_string(), &to.to_string());
        self.done(r)
    }

    #[func]
    fn set_aisle_kind(&mut self, name: GString, kind: GString) -> bool {
        let r = self
            .editor
            .set_aisle_kind(&name.to_string(), &kind.to_string());
        self.done(r)
    }

    #[func]
    fn set_aisle_width(&mut self, name: GString, width: f64) -> bool {
        let r = self.editor.set_aisle_width(&name.to_string(), width);
        self.done(r)
    }

    #[func]
    fn set_aisle_two_way(&mut self, name: GString, two_way: bool) -> bool {
        let r = self.editor.set_aisle_two_way(&name.to_string(), two_way);
        self.done(r)
    }

    #[func]
    fn set_aisle_secondary(&mut self, name: GString, secondary: bool) -> bool {
        let r = self
            .editor
            .set_aisle_secondary(&name.to_string(), secondary);
        self.done(r)
    }

    /// `""` (the model's), `"Brasil"` or `"Branco"`.
    #[func]
    fn set_aisle_profile(&mut self, name: GString, profile: GString) -> bool {
        let r = self
            .editor
            .set_aisle_profile(&name.to_string(), &profile.to_string());
        self.done(r)
    }

    #[func]
    fn reverse_aisle(&mut self, name: GString) -> bool {
        let r = self.editor.reverse_aisle(&name.to_string());
        self.done(r)
    }

    /// Puts the access point of `object` at the floor point `at` (snapped to `step`, in
    /// the object's own coordinates).
    #[func]
    fn set_access_at(&mut self, object: GString, at: Vector3, step: f64) -> bool {
        let r = self
            .editor
            .set_access_at(&object.to_string(), aisle_godot::plan(at), step);
        self.done(r)
    }

    /// Back to the default access point.
    #[func]
    fn reset_access(&mut self, object: GString) -> bool {
        let r = self.editor.reset_access(&object.to_string());
        self.done(r)
    }

    /// Sets property `path` of `object` (`"run"`: the run settings) to `value`, and the
    /// same on `others` when they are of its kind. See `schema` for the paths.
    #[func]
    fn set_property(
        &mut self,
        object: GString,
        path: GString,
        value: Variant,
        others: PackedStringArray,
    ) -> bool {
        let r = self.editor.set_property(
            &object.to_string(),
            &path.to_string(),
            &value_of(&value),
            &names_of(&others),
        );
        self.done(r)
    }

    /// The current RON text of field `key` of `object` (as `Command::Set` takes it), or
    /// `""`.
    #[func]
    fn field_text(&self, object: GString, key: GString) -> GString {
        let o = object.to_string();
        self.editor
            .model()
            .objects
            .iter()
            .find(|x| x.name == o)
            .and_then(|x| schema::read_field(x, &key.to_string()))
            .or_else(|| {
                // A field of the Qualidade, Segurança and Manutenção tabs, as they show it.
                let k = key.to_string();
                self.editor
                    .tab_fields(&o)
                    .into_iter()
                    .flat_map(|(_, c)| c)
                    .find(|c| c.caminho == k)
                    .map(|c| c.valor)
            })
            .map_or_else(GString::new, |t| GString::from(t.as_str()))
    }

    /// What differs between the model of file `got` and that of file `want` (one line
    /// per difference, empty when they are the same model; comments and formatting do not
    /// count). When a file cannot be read, the only line starts with `erro:`.
    #[func]
    fn file_differences(got: GString, want: GString) -> PackedStringArray {
        let got = PathBuf::from(got.to_string());
        let want = PathBuf::from(want.to_string());
        match document::file_differences(&got, &want) {
            Ok(lines) => strings(&lines),
            Err(e) => strings(&[format!("erro: {e}")]),
        }
    }

    /// Objects in model order: `{name, kind, kind_label, position (Godot), model_position,
    /// mobile, problems, warnings}`.
    #[func]
    fn objects(&self) -> VarArray {
        let mut out = VarArray::new();
        for o in self.editor.objects() {
            let mut d = VarDictionary::new();
            put(&mut d, "name", GString::from(o.name.as_str()));
            put(&mut d, "kind", o.kind);
            put(&mut d, "kind_label", o.kind_label);
            put(&mut d, "position", to_godot(o.position));
            put(
                &mut d,
                "model_position",
                Vector3::new(
                    o.position[0] as f32,
                    o.position[1] as f32,
                    o.position[2] as f32,
                ),
            );
            put(&mut d, "mobile", o.mobile);
            put(&mut d, "problems", o.problems as i64);
            put(&mut d, "warnings", o.warnings as i64);
            out.push(&d.to_variant());
        }
        out
    }

    /// Connections in model order: `{from, to, port, logical}` (`port` counts from 1
    /// among the outputs of `from`).
    #[func]
    fn connections(&self) -> VarArray {
        let mut out = VarArray::new();
        for c in self.editor.connections() {
            let mut d = VarDictionary::new();
            put(&mut d, "from", GString::from(c.from.as_str()));
            put(&mut d, "to", GString::from(c.to.as_str()));
            put(&mut d, "port", c.port as i64);
            put(&mut d, "logical", c.logical);
            out.push(&d.to_variant());
        }
        out
    }

    /// Problems that keep the model from running: `{object, message}`.
    #[func]
    fn issues(&self) -> VarArray {
        issues_array(&self.editor.doc.issues())
    }

    /// Warnings about a model that runs: `{object, message}`.
    #[func]
    fn warnings(&self) -> VarArray {
        issues_array(&self.editor.doc.warnings())
    }

    /// The properties of `object` (or of the run settings for `"run"`) as a schema:
    /// `{name, kind, kind_label, fields, problems, warnings, outputs, inputs}`.
    #[func]
    fn properties(&self, object: GString) -> VarDictionary {
        let name = object.to_string();
        let mut d = properties_dict(&self.editor.properties(&name));
        // `data`: the distribution fields of the object by path (`process`,
        // `downtime.mtbf`...), each `{field, source: "dist" | "dados", ...}`.
        let mut data = VarDictionary::new();
        let prefix = format!("{name}.");
        for f in self.data_list() {
            let key = f["field"].as_str().unwrap_or_default().to_string();
            if let Some(path) = key.strip_prefix(&prefix) {
                data.set(&GString::from(path).to_variant(), &variant_of_json(&f));
            }
        }
        put(&mut d, "data", data);
        d
    }

    /// Every distribution field of the model: `{field, source: "dist" | "dados"}`; with
    /// data also `{config, label, status, stale, changed_on_load, error, family, dist, n,
    /// hash, view}` (`view` is the cached fit, `null` until it ran).
    #[func]
    fn data_fields(&self) -> VarArray {
        let mut out = VarArray::new();
        for f in self.data_list() {
            out.push(&variant_of_json(&f));
        }
        out
    }

    /// The entry of `field` (`"processo.process"`) as `data_fields` lists it, or `{}`.
    #[func]
    fn data_entry(&self, field: GString) -> Variant {
        let f = field.to_string();
        self.data_list()
            .into_iter()
            .find(|v| v["field"] == f.as_str() && v["source"] == "dados")
            .map_or_else(
                || VarDictionary::new().to_variant(),
                |v| variant_of_json(&v),
            )
    }

    /// Names of the families a field can be fixed to ("Gama", "Lognormal"...).
    #[func]
    fn data_families() -> PackedStringArray {
        let names: Vec<String> = utsim_fit::auto::family_names()
            .iter()
            .map(|s| s.to_string())
            .collect();
        strings(&names)
    }

    /// Columns of a data file: `{ok, columns, error}`.
    #[func]
    fn data_columns(&self, path: GString) -> VarDictionary {
        let mut d = VarDictionary::new();
        match dados::columns_of(&self.data_path(&path.to_string())) {
            Ok(c) => {
                put(&mut d, "ok", true);
                put(&mut d, "columns", strings(&c));
                put(&mut d, "error", GString::new());
            }
            Err(e) => {
                put(&mut d, "ok", false);
                put(&mut d, "columns", PackedStringArray::new());
                put(&mut d, "error", GString::from(e.as_str()));
            }
        }
        d
    }

    /// Numbers pasted as text: `{ok, values, error}`.
    #[func]
    fn data_parse_values(text: GString) -> VarDictionary {
        let mut d = VarDictionary::new();
        match dados::parse_values(&text.to_string()) {
            Ok(v) => {
                put(&mut d, "ok", true);
                put(&mut d, "values", PackedFloat64Array::from(v.as_slice()));
                put(&mut d, "error", GString::new());
            }
            Err(e) => {
                put(&mut d, "ok", false);
                put(&mut d, "values", PackedFloat64Array::new());
                put(&mut d, "error", GString::from(e.as_str()));
            }
        }
        d
    }

    /// `path` relative to the model's folder when it is inside it.
    #[func]
    fn data_relative(&self, path: GString) -> GString {
        let base = self.base_dir();
        GString::from(dados::relative_to(base.as_deref(), &path.to_string()).as_str())
    }

    /// Starts the automatic fit of `config` for `field` on a thread (`UtsimJob` of kind
    /// `ajuste`; its `data()` is the view the panel draws). `config`: `{source, column,
    /// timestamps, values, choose, criterion}`. `null` on a bad config (`last_error`).
    #[func]
    fn data_fit(&mut self, field: GString, config: VarDictionary) -> Option<Gd<UtsimJob>> {
        let field = field.to_string();
        match dados::input_from_config(&field, &json_of(&config.to_variant())) {
            Ok(input) => Some(job_object(Task::DataFit {
                input: Box::new(input),
                base: self.base_dir(),
                cache: self.fits.clone(),
            })),
            Err(e) => {
                self.last_error = e;
                None
            }
        }
    }

    /// Makes `field` fed by the data of `config` (one undo step). The fit is the one
    /// `data_fit` already made when there is one; otherwise it runs here.
    #[func]
    fn data_apply(&mut self, field: GString, config: VarDictionary) -> bool {
        let field = field.to_string();
        let r = dados::input_from_config(&field, &json_of(&config.to_variant()))
            .and_then(|i| dados::seeded(&i, self.base_dir().as_deref(), &self.fits))
            .and_then(|input| {
                self.editor.apply(utsim_edit::Command::SetFieldSource {
                    field: field.clone(),
                    source: utsim_edit::FieldSource::Data(Box::new(input)),
                })
            });
        self.done(r)
    }

    /// Takes `field` back to a plain distribution, keeping the one it has now (one undo
    /// step).
    #[func]
    fn data_to_dist(&mut self, field: GString) -> bool {
        let field = field.to_string();
        let r = utsim_model::dados::get_dist(self.editor.model(), &field)
            .and_then(|d| {
                d.ok_or_else(|| {
                    crate::texto::fx(
                        "godot-doc-sem_distribuicao",
                        &[("campo", crate::texto::sx(field.clone()))],
                    )
                })
            })
            .and_then(|dist| {
                self.editor.apply(utsim_edit::Command::SetFieldSource {
                    field: field.clone(),
                    source: utsim_edit::FieldSource::Dist(dist),
                })
            });
        self.done(r)
    }

    /// Starts writing the reports of all the fields with data (`index.html`, one HTML and
    /// one CSV per field) into `dir` on a thread (`UtsimJob` of kind `relatorio_dados`;
    /// `data()` is `{index, files, failed}`). `null` when no field uses data.
    #[func]
    fn data_report(&mut self, dir: GString) -> Option<Gd<UtsimJob>> {
        if self.editor.model().data.is_empty() {
            self.last_error = crate::texto::tx("godot-doc-sem_dados_reais").into();
            return None;
        }
        Some(job_object(Task::DataReport {
            model: Box::new(self.editor.model().clone()),
            base: self.base_dir(),
            dir: PathBuf::from(dir.to_string()),
        }))
    }

    /// The model as it is now, ready to run (`UtsimModel.run` and `playback`). It is not
    /// validated here: `UtsimModel.is_loaded` says whether it can run.
    #[func]
    fn as_model(&self) -> Gd<UtsimModel> {
        let model = self.editor.model().clone();
        let valid = model.validate().is_ok();
        let path = self.editor.doc.path().map(|p| p.to_path_buf());
        Gd::from_init_fn(|base| UtsimModel {
            model: valid.then_some(model),
            replay: None,
            path,
            last_error: String::new(),
            base,
        })
    }

    /// The scene of the model as it is now, with no run (Editar): the same static layout
    /// as a playback, every block where the model puts it. `null` if it cannot be drawn.
    #[func]
    fn edit_scene(&mut self, skeletal_people: bool) -> Option<Gd<UtsimPlayback>> {
        let dir = self
            .editor
            .doc
            .path()
            .and_then(|p| p.parent())
            .map(|p| p.to_path_buf());
        match edit_playback(self.editor.model(), dir.as_deref(), skeletal_people) {
            Some(core) => Some(playback_object(core)),
            None => {
                self.last_error = crate::texto::tx("godot-doc-nao_desenhou").into();
                None
            }
        }
    }

    /// The scene of object `name` alone, at the origin, drawn with `asset` (`""`: the
    /// default look of its kind): the miniature of the asset picker. `null` when there is
    /// no such object.
    #[func]
    fn look_scene(
        &mut self,
        name: GString,
        asset: GString,
        skeletal_people: bool,
    ) -> Option<Gd<UtsimPlayback>> {
        let model = look_model(self.editor.model(), &name.to_string(), &asset.to_string())?;
        let dir = self
            .editor
            .doc
            .path()
            .and_then(|p| p.parent())
            .map(|p| p.to_path_buf());
        edit_playback(&model, dir.as_deref(), skeletal_people).map(playback_object)
    }

    /// The word of the model's specialised line for a core kind ("Processor" → "Posto de
    /// trabalho"), or `""` outside a line or for a kind the line does not rename.
    #[func]
    fn kind_term(&self, kind: GString) -> GString {
        crate::linha::kind_label(self.editor.model(), &kind.to_string())
            .map_or_else(GString::new, |t| GString::from(t.as_str()))
    }

    /// The name of a core kind as the panels call it (`"Source"` → "Fonte"), in the
    /// language of now; the kind itself when it is not a core kind.
    #[func]
    fn kind_name(&self, kind: GString) -> GString {
        let kind = kind.to_string();
        GString::from(crate::schema::kind_name(&kind).unwrap_or(kind.as_str()))
    }

    /// The scene of one object of palette entry `id` at the origin (the ghost shown while
    /// placing it), or `null`.
    #[func]
    fn palette_scene(id: GString, skeletal_people: bool) -> Option<Gd<UtsimPlayback>> {
        let model = palette_model(&id.to_string())?;
        edit_playback(&model, None, skeletal_people).map(playback_object)
    }

    /// The object library: `{id, kind, label, category, name_base, asset}` in
    /// [`document::palette`] order ([`utsim_edit::PALETTE`] plus the stack).
    #[func]
    fn palette() -> VarArray {
        let mut out = VarArray::new();
        for e in document::palette() {
            let mut d = VarDictionary::new();
            put(&mut d, "id", e.id);
            put(&mut d, "kind", e.kind);
            put(&mut d, "label", e.label);
            put(&mut d, "category", e.category);
            put(&mut d, "name_base", e.name_base);
            put(&mut d, "asset", e.asset.unwrap_or(""));
            out.push(&d.to_variant());
        }
        out
    }

    #[func]
    fn categories() -> PackedStringArray {
        strings(&utsim_edit::CATEGORIES)
    }

    /// Distribution family names, in the order of a field's `dist.family`.
    #[func]
    fn families() -> PackedStringArray {
        strings(&schema::family_names())
    }

    /// The "Atalhos" table: `[[shortcut, what it does], ...]`.
    #[func]
    fn shortcuts() -> VarArray {
        let mut out = VarArray::new();
        for (k, v) in document::shortcuts() {
            out.push(&strings(&[k, v]).to_variant());
        }
        out
    }
}
