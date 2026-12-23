//! The top of the Godot interface, in egui (pure egui: no Godot types, unit tested): the
//! menu line and, under it, the toolbar.
//!
//! The menu line has the brand, the menus *Arquivo*, *Editar*, *Exibir*, *Simulação*,
//! *Análise* and *Ajuda* (every command, with its shortcut) and the model name on the right.
//! The toolbar has what is used all the time: the file and undo buttons, the modes (Editar |
//! Simular), the editing tools as segmented toggles (only in Editar), the simulation
//! controls (Executar in Editar; Reiniciar, the steps, Executar or Pausar, Parar, the speed
//! and the clock in Simular) and the analyses. When the window is too narrow, the groups a
//! menu also has leave the toolbar, least used first ([`fit`]), so nothing is cut.
//!
//! The bar changes nothing itself: it reads a [`BarState`] and the [`PlayView`] (set by the
//! main scene and the clock) and returns actions (`"novo"`, `"modo:simular"`,
//! `"ferramenta:ligar"`, `"executar"`, `"reproduzir"`, `"tempo:0"`...) that the main scene
//! and the clock run. Every widget keeps a stable name (`Modo_Editar`, `Botao_Novo`,
//! `Reproducao_Play`...), recorded in the [`Registry`]: the scripts click by it.

use crate::texto::tx;
use crate::ui_bottom::{PlayView, SPEEDS, speed_label};
use egui::{Align, ComboBox, Frame, Layout, Margin, RichText, Stroke, Ui};
use utsim_ui_tema::{colors, sizes, widgets};

use crate::egui_widgets::Registry;

/// Snapping steps of the grid, in metres.
pub const STEPS: [f64; 5] = [0.25, 0.5, 1.0, 2.0, 5.0];

/// Height of the menu line, in points.
pub const MENU_HEIGHT: f32 = 30.0;

/// What the bar shows (the main scene's state).
#[derive(Clone, Debug, PartialEq)]
pub struct BarState {
    /// Editar (true) or Simular.
    pub editing: bool,
    /// The editor's tool: `selecionar`, `ligar`, `rede`, `corredor`, `trajeto`, `zona` or
    /// `colocar`.
    pub tool: String,
    pub snap: bool,
    pub step: f64,
    pub can_undo: bool,
    pub can_redo: bool,
    /// The model name (with ` *` when it has unsaved changes).
    pub title: String,
    /// The title's tooltip: name and file.
    pub title_tip: String,
    /// The kinds of team and request lines hidden (`equipe`, `transporte`...).
    pub links_hidden: Vec<String>,
    /// The mirror of the digital twin is on.
    pub espelho: bool,
    /// What the view shows while it is on: `real`, `simulado` or `comparar`.
    pub espelho_vista: String,
}

/// The team and request lines the "Conexões na vista 3D" menu shows or hides: kind and
/// label.
pub fn link_kinds() -> [(&'static str, &'static str); 6] {
    [
        ("equipe", tx("godot-ui-bar-equipe_despachante_membro")),
        ("transporte", tx("godot-ui-bar-transporte_pedido")),
        ("operadores", tx("godot-ui-bar-operadores_pedidos")),
        ("manutencao", tx("godot-ui-bar-equipe_de_manutencao")),
        ("casa", tx("godot-ui-bar-casa")),
        ("pausa", tx("godot-ui-bar-local_de_pausa")),
    ]
}

impl Default for BarState {
    fn default() -> Self {
        BarState {
            editing: true,
            tool: "selecionar".into(),
            snap: true,
            step: 1.0,
            can_undo: false,
            can_redo: false,
            title: String::new(),
            title_tip: String::new(),
            links_hidden: Vec::new(),
            espelho: false,
            espelho_vista: "real".into(),
        }
    }
}

/// The toolbar groups a menu also has: they leave the toolbar when it is too narrow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    Arquivo,
    Historico,
    Pert,
}

pub const UNITS: [Unit; 3] = [Unit::Arquivo, Unit::Historico, Unit::Pert];

/// The order in which groups leave the toolbar when it is too narrow (first, the least
/// used).
pub const REMOVAL: [Unit; 3] = [Unit::Pert, Unit::Arquivo, Unit::Historico];

fn index(u: Unit) -> usize {
    UNITS.iter().position(|x| *x == u).unwrap_or(0)
}

/// Whether a group is in the toolbar in this mode (undo and redo only in Editar).
pub fn present(u: Unit, editing: bool) -> bool {
    match u {
        Unit::Historico => editing,
        _ => true,
    }
}

/// Which groups stay in the toolbar: `widths` of each group (with its separator), `fixed`
/// the width of what never leaves (modes, tools, simulation controls, Resultados) and
/// `avail` the toolbar's width. Groups leave in [`REMOVAL`] order.
pub fn fit(widths: &[f32; 3], shown: [bool; 3], fixed: f32, avail: f32) -> [bool; 3] {
    let mut shown = shown;
    let total = |s: &[bool; 3]| -> f32 {
        fixed
            + widths
                .iter()
                .zip(s)
                .filter(|(_, on)| **on)
                .map(|(w, _)| *w)
                .sum::<f32>()
    };
    for u in REMOVAL {
        if total(&shown) <= avail {
            break;
        }
        shown[index(u)] = false;
    }
    shown
}

/// Widths measured in earlier frames (a group's width is known once it was drawn).
#[derive(Clone, Debug, Default)]
pub struct BarMemory {
    pub widths: [f32; 3],
    pub fixed: f32,
    /// Groups in the toolbar in the last frame drawn.
    pub shown: [bool; 3],
}

/// Draws the menu line and the toolbar at the top of `ui` and pushes the actions clicked
/// to `out`.
pub fn show(
    ui: &mut Ui,
    s: &BarState,
    play: &PlayView,
    mem: &mut BarMemory,
    reg: &mut Registry,
    out: &mut Vec<String>,
) {
    let frame = Frame::new()
        .fill(colors::PANEL)
        .inner_margin(Margin::symmetric(10, 0))
        .stroke(Stroke::NONE);
    egui::Panel::top("utsim_barra_menus")
        .exact_size(MENU_HEIGHT)
        .resizable(false)
        .show_separator_line(true)
        .frame(frame)
        .show(ui, |ui| {
            ui.horizontal_centered(|ui| menu_line(ui, s, play, reg, out));
        });
    let frame = Frame::new()
        .fill(colors::BAR)
        .inner_margin(Margin::symmetric(10, 0))
        .stroke(Stroke::NONE);
    egui::Panel::top("utsim_barra_superior")
        .exact_size(sizes::BAR_HEIGHT)
        .resizable(false)
        .show_separator_line(true)
        .frame(frame)
        .show(ui, |ui| {
            ui.horizontal_centered(|ui| toolbar(ui, s, play, mem, reg, out));
        });
}

// ---------------------------------------------------------------------------
// The menu line
// ---------------------------------------------------------------------------

fn menu_line(
    ui: &mut Ui,
    s: &BarState,
    play: &PlayView,
    reg: &mut Registry,
    out: &mut Vec<String>,
) {
    ui.spacing_mut().item_spacing.x = 2.0;
    ui.spacing_mut().button_padding = egui::vec2(8.0, 3.0);
    ui.label(
        RichText::new("UTSim")
            .size(sizes::HEADING)
            .strong()
            .color(colors::ACCENT),
    );
    ui.add_space(8.0);
    // The menu titles are plain text until the mouse is over them, as a menu line is.
    ui.scope(|ui| {
        let w = &mut ui.visuals_mut().widgets;
        w.inactive.weak_bg_fill = egui::Color32::TRANSPARENT;
        w.inactive.bg_stroke = Stroke::NONE;
        let menus: [(&str, &str, MenuFn); 6] = [
            ("Menu_Arquivo", tx("godot-ui-bar-arquivo"), menu_arquivo),
            ("Menu_Editar", tx("godot-ui-bar-editar"), menu_editar),
            ("Menu_Exibir", tx("godot-ui-bar-exibir"), menu_exibir),
            (
                "Menu_Simulacao",
                tx("godot-ui-bar-simulacao"),
                menu_simulacao,
            ),
            ("Menu_Analise", tx("godot-ui-bar-analise"), menu_analise),
            ("Menu_Ajuda", tx("godot-ui-bar-ajuda"), menu_ajuda),
        ];
        // A click on a switch (the grid, the connections shown) leaves the menu open; a
        // command closes it ([`item`]).
        let config = egui::containers::menu::MenuConfig::new()
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
        for (name, title, contents) in menus {
            let (r, _) = egui::containers::menu::MenuButton::new(title)
                .config(config.clone())
                .ui(ui, |ui| {
                    ui.set_min_width(250.0);
                    contents(ui, s, play, reg, out);
                });
            reg.put(name, &r, title);
        }
    });
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        let title = ui
            .add(egui::Label::new(RichText::new(&s.title).color(colors::TEXT)).truncate())
            .on_hover_text(&s.title_tip);
        reg.put("Titulo", &title, &s.title);
    });
}

type MenuFn = fn(&mut Ui, &BarState, &PlayView, &mut Registry, &mut Vec<String>);

/// A submenu: its stable name, its title and its items (text and what each does).
type Submenu<'a> = (&'a str, &'a str, &'a [(&'a str, &'a str)]);

/// One menu item with its stable name and, on the right, its shortcut; true when clicked
/// (the menu closes).
fn item(
    ui: &mut Ui,
    reg: &mut Registry,
    name: &str,
    text: &str,
    shortcut: &str,
    enabled: bool,
) -> bool {
    let mut b = egui::Button::new(text);
    if !shortcut.is_empty() {
        b = b.shortcut_text(RichText::new(shortcut).color(colors::TEXT_WEAK));
    }
    let r = ui.add_enabled(enabled, b);
    reg.put(name, &r, text);
    let clicked = r.clicked();
    if clicked {
        ui.close();
    }
    clicked
}

fn menu_arquivo(
    ui: &mut Ui,
    s: &BarState,
    _: &PlayView,
    reg: &mut Registry,
    out: &mut Vec<String>,
) {
    for (what, text, key) in [
        ("novo", tx("godot-ui-bar-novo"), "Ctrl+N"),
        ("abrir", tx("godot-ui-bar-abrir"), "Ctrl+O"),
        ("salvar", tx("godot-ui-bar-salvar"), "Ctrl+S"),
        (
            "salvar_como",
            tx("godot-ui-bar-salvar_como"),
            "Ctrl+Shift+S",
        ),
    ] {
        if item(ui, reg, &format!("Arquivo_{what}"), text, key, true) {
            out.push(what.into());
        }
    }
    ui.separator();
    if item(
        ui,
        reg,
        "Arquivo_gravar_replay",
        tx("godot-ui-bar-gravar_replay"),
        "",
        !s.editing,
    ) {
        out.push("gravar_replay".into());
    }
    ui.separator();
    if item(
        ui,
        reg,
        "Arquivo_configuracoes",
        tx("godot-ui-bar-configuracoes"),
        "",
        true,
    ) {
        out.push("configuracoes".into());
    }
}

fn menu_editar(ui: &mut Ui, s: &BarState, _: &PlayView, reg: &mut Registry, out: &mut Vec<String>) {
    if item(
        ui,
        reg,
        "Editar_desfazer",
        tx("godot-ui-bar-desfazer"),
        "Ctrl+Z",
        s.editing && s.can_undo,
    ) {
        out.push("desfazer".into());
    }
    if item(
        ui,
        reg,
        "Editar_refazer",
        tx("godot-ui-bar-refazer"),
        "Ctrl+Y",
        s.editing && s.can_redo,
    ) {
        out.push("refazer".into());
    }
    ui.separator();
    for (what, text, key) in [
        ("recortar", tx("godot-ui-bar-recortar"), "Ctrl+X"),
        ("copiar", tx("godot-ui-bar-copiar"), "Ctrl+C"),
        ("colar", tx("godot-ui-bar-colar"), "Ctrl+V"),
        ("duplicar", tx("godot-ui-bar-duplicar"), "Ctrl+D"),
        ("excluir", tx("godot-ui-bar-excluir"), "Del"),
        ("tudo", tx("godot-ui-bar-selecionar_tudo"), "Ctrl+A"),
    ] {
        if item(ui, reg, &format!("Organizar_{what}"), text, key, s.editing) {
            out.push(format!("organizar:{what}"));
        }
    }
    ui.separator();
    let groups: [Submenu; 2] = [
        (
            "Menu_Alinhar",
            tx("godot-ui-bar-alinhar"),
            &[
                (tx("godot-ui-bar-alinhar_a_esquerda"), "alinhar:esquerda"),
                (tx("godot-ui-bar-alinhar_ao_centro_x"), "alinhar:centro_x"),
                (tx("godot-ui-bar-alinhar_a_direita"), "alinhar:direita"),
                (tx("godot-ui-bar-alinhar_ao_topo"), "alinhar:topo"),
                (tx("godot-ui-bar-alinhar_ao_centro_y"), "alinhar:centro_y"),
                (tx("godot-ui-bar-alinhar_a_base"), "alinhar:base"),
            ],
        ),
        (
            "Menu_Distribuir",
            tx("godot-ui-bar-distribuir"),
            &[
                (tx("godot-ui-bar-distribuir_em_x"), "distribuir:x"),
                (tx("godot-ui-bar-distribuir_em_y"), "distribuir:y"),
            ],
        ),
    ];
    for (name, title, items) in groups {
        let r = ui.add_enabled_ui(s.editing, |ui| {
            ui.menu_button(title, |ui| {
                ui.set_min_width(220.0);
                for (text, what) in items {
                    if item(
                        ui,
                        reg,
                        &format!("Organizar_{}", what.replace(':', "_")),
                        text,
                        "",
                        true,
                    ) {
                        out.push(format!("organizar:{what}"));
                    }
                }
            })
            .response
        });
        reg.put(name, &r.inner, title);
    }
}

fn menu_exibir(ui: &mut Ui, s: &BarState, _: &PlayView, reg: &mut Registry, out: &mut Vec<String>) {
    let mut on = s.snap;
    let r = ui
        .add_enabled(
            s.editing,
            egui::Checkbox::new(&mut on, tx("godot-ui-bar-encaixar_na_grade")),
        )
        .on_hover_text(tx("godot-ui-bar-encaixar_na_grade_ao_por"));
    reg.put_toggle("Grade_Encaixe", &r, "Grade", s.snap);
    if r.changed() {
        out.push(if on { "grade:ligar" } else { "grade:desligar" }.into());
    }
    let label = |v: f64| format!("{} m", trim(v));
    let r = ui.add_enabled_ui(s.editing, |ui| {
        ui.menu_button(
            format!("{}: {}", tx("godot-ui-bar-passo_da_grade"), label(s.step)),
            |ui| {
                for v in STEPS {
                    let r = ui.radio((v - s.step).abs() < 1e-9, label(v));
                    reg.put(&format!("Grade_Passo_{}", label(v)), &r, label(v));
                    if r.clicked() {
                        out.push(format!("passo:{}", trim(v)));
                        ui.close();
                    }
                }
            },
        )
        .response
    });
    reg.put("Grade_Passo", &r.inner, label(s.step));
    ui.separator();
    links_menu(ui, s, reg, out);
    ui.separator();
    if item(
        ui,
        reg,
        "Exibir_enquadrar",
        tx("godot-ui-bar-enquadrar"),
        "Home",
        true,
    ) {
        out.push("enquadrar".into());
    }
}

fn menu_simulacao(
    ui: &mut Ui,
    s: &BarState,
    play: &PlayView,
    reg: &mut Registry,
    out: &mut Vec<String>,
) {
    let sim = !s.editing;
    let (text, what) = if sim && play.playing {
        (tx("godot-ui-bar-pausar"), "reproduzir")
    } else if sim {
        (tx("godot-ui-bar-executar"), "reproduzir")
    } else {
        (tx("godot-ui-bar-executar"), "executar")
    };
    if item(ui, reg, "Simulacao_executar", text, "F5", true) {
        out.push(what.into());
    }
    for (name, text, key, what) in [
        (
            "Simulacao_reiniciar",
            tx("godot-ui-bar-reiniciar"),
            "F6",
            "reiniciar",
        ),
        (
            "Simulacao_passo",
            tx("godot-ui-bar-passo"),
            "F10",
            "evento:1",
        ),
        (
            "Simulacao_passo_anterior",
            tx("godot-ui-bar-passo_anterior"),
            "Shift+F10",
            "evento:-1",
        ),
        (
            "Simulacao_parar",
            tx("godot-ui-bar-parar"),
            "Shift+F5",
            "modo:editar",
        ),
    ] {
        if item(ui, reg, name, text, key, sim) {
            out.push(what.into());
        }
    }
    ui.separator();
    if item(
        ui,
        reg,
        "Simulacao_executar_de_novo",
        tx("godot-ui-bar-executar_de_novo"),
        "",
        sim,
    ) {
        out.push("rodar_de_novo".into());
    }
    ui.separator();
    // The digital twin: the real plant in the view (its mirror file), or back.
    let text = if s.espelho {
        tx("godot-ui-bar-gemeo_parar")
    } else {
        tx("godot-ui-bar-gemeo_ao_vivo")
    };
    if item(ui, reg, "Simulacao_gemeo", text, "", true) {
        out.push("gemeo".into());
    }
    if s.espelho && sim {
        for (name, vista, text, _) in VISTAS {
            let shown = if s.espelho_vista == vista {
                format!("✓ {}", tx(text))
            } else {
                tx(text).to_string()
            };
            if item(ui, reg, &format!("Simulacao_{name}"), &shown, "", true) {
                out.push(format!("espelho_vista:{vista}"));
            }
        }
    }
}

fn menu_analise(
    ui: &mut Ui,
    _: &BarState,
    _: &PlayView,
    reg: &mut Registry,
    out: &mut Vec<String>,
) {
    for (text, what) in [
        (tx("godot-ui-bar-resultados"), "resultados"),
        (tx("godot-ui-bar-relatorio"), "relatorio"),
        (tx("godot-ui-bar-pert_cpm"), "pert_auto"),
        (tx("godot-ui-bar-pert_cpm_da_selecao"), "pert"),
        (tx("godot-ui-bar-pert_cpm_de_ate_dois"), "pert_trecho"),
        (tx("godot-ui-bar-fluxos_de_tokens"), "fluxos"),
    ] {
        if item(ui, reg, &format!("Analisar_{what}"), text, "", true) {
            out.push(format!("analisar:{what}"));
        }
        if what == "relatorio" {
            ui.separator();
        }
    }
}

fn menu_ajuda(ui: &mut Ui, _: &BarState, _: &PlayView, reg: &mut Registry, out: &mut Vec<String>) {
    if item(
        ui,
        reg,
        "Ajuda_atalhos",
        tx("godot-ui-bar-atalhos"),
        "F1",
        true,
    ) {
        out.push("atalhos".into());
    }
    if item(
        ui,
        reg,
        "Ajuda_desempenho",
        tx("godot-ui-bar-desempenho"),
        "F3",
        true,
    ) {
        out.push("desempenho".into());
    }
    if item(
        ui,
        reg,
        "Ajuda_creditos",
        tx("godot-ui-bar-creditos"),
        "",
        true,
    ) {
        out.push("creditos".into());
    }
    ui.separator();
    let r = ui
        .button(tx("godot-ui-bar-modo_missao_utsim_ensino"))
        .on_hover_text(tx("godot-ui-bar-abre_as_missoes_do_utsim"));
    reg.put("Ensino_Abrir", &r, "Modo missão (UTSim Ensino)");
    if r.clicked() {
        out.push("ensino:abrir".into());
        ui.close();
    }
}

/// The toggles of the team and request lines (conexões) the 3D view draws, in the
/// "Exibir" menu.
fn links_menu(ui: &mut Ui, s: &BarState, reg: &mut Registry, out: &mut Vec<String>) {
    ui.label(
        RichText::new(tx("godot-ui-bar-ligacoes_na_vista_3d"))
            .small()
            .color(colors::TEXT_WEAK),
    );
    for (kind, label) in link_kinds() {
        let mut on = !s.links_hidden.iter().any(|h| h == kind);
        let c = ui.checkbox(&mut on, label);
        reg.put_toggle(&format!("Ligacoes_{kind}"), &c, label, on);
        if c.changed() {
            out.push(format!(
                "ligacoes:{kind}:{}",
                if on { "ligar" } else { "desligar" }
            ));
        }
    }
    let mut on = !s.links_hidden.iter().any(|h| h == "simulacao");
    let label = tx("godot-ui-bar-tambem_durante_a_simulacao");
    let c = ui
        .checkbox(&mut on, label)
        .on_hover_text(tx("godot-ui-bar-as_linhas_tracejadas_entre_operadores"));
    reg.put_toggle("Ligacoes_simulacao", &c, label, on);
    if c.changed() {
        out.push(format!(
            "ligacoes:simulacao:{}",
            if on { "ligar" } else { "desligar" }
        ));
    }
}

// ---------------------------------------------------------------------------
// The toolbar
// ---------------------------------------------------------------------------

fn toolbar(
    ui: &mut Ui,
    s: &BarState,
    play: &PlayView,
    mem: &mut BarMemory,
    reg: &mut Registry,
    out: &mut Vec<String>,
) {
    ui.spacing_mut().item_spacing.x = 4.0;
    ui.spacing_mut().button_padding = egui::vec2(6.0, 4.0);
    let avail = ui.available_width();
    let mut present_now = [false; 3];
    for (k, u) in UNITS.iter().enumerate() {
        present_now[k] = present(*u, s.editing);
    }
    // Groups never drawn yet count as narrow: the first frame shows them all to measure.
    let shown = fit(&mem.widths, present_now, mem.fixed, avail);
    let gap = ui.spacing().item_spacing.x;
    let mut fixed_now = 0.0;
    let group = |ui: &mut Ui, sep: bool, add: &mut dyn FnMut(&mut Ui)| -> f32 {
        let r = ui.horizontal(|ui| {
            if sep {
                ui.separator();
            }
            add(ui);
        });
        r.response.rect.width() + gap
    };
    let mut first = true;
    for u in [Unit::Arquivo, Unit::Historico] {
        let k = index(u);
        if shown[k] {
            mem.widths[k] = group(ui, !first, &mut |ui| unit(ui, u, s, reg, out));
            first = false;
        }
    }
    fixed_now += group(ui, !first, &mut |ui| modes(ui, s, reg, out));
    fixed_now += group(ui, true, &mut |ui| run_controls(ui, s, play, reg, out));
    if s.espelho && !s.editing {
        fixed_now += group(ui, true, &mut |ui| views(ui, s, reg, out));
    }
    fixed_now += group(ui, true, &mut |ui| {
        if button(
            ui,
            reg,
            "Botao_Resultados",
            tx("godot-ui-bar-resultados"),
            tx("godot-ui-bar-tabela_graficos_analises_cenarios_e"),
            true,
        ) {
            out.push("analisar:resultados".into());
        }
    });
    let k = index(Unit::Pert);
    if shown[k] {
        mem.widths[k] = group(ui, false, &mut |ui| unit(ui, Unit::Pert, s, reg, out));
    }
    mem.fixed = fixed_now;
    mem.shown = shown;
    // A group measured for the first time (or grown) may not fit: lay the toolbar out again
    // in this frame with the new widths (egui runs the pass once more).
    if fit(&mem.widths, present_now, mem.fixed, avail) != shown {
        ui.ctx()
            .request_discard("a faixa de ferramentas mudou de largura");
    }
}

/// A plain button with its stable name and tooltip; true when clicked.
fn button(
    ui: &mut Ui,
    reg: &mut Registry,
    name: &str,
    text: &str,
    tip: &str,
    enabled: bool,
) -> bool {
    let r = ui
        .add_enabled(enabled, egui::Button::new(text))
        .on_hover_text(tip)
        .on_disabled_hover_text(tip);
    reg.put(name, &r, text);
    r.clicked()
}

fn unit(ui: &mut Ui, u: Unit, s: &BarState, reg: &mut Registry, out: &mut Vec<String>) {
    let mut act = |a: &str| out.push(a.to_owned());
    match u {
        Unit::Arquivo => {
            for (name, text, tip, a) in [
                (
                    "Botao_Novo",
                    tx("godot-ui-bar-novo"),
                    tx("godot-ui-bar-novo_modelo_ctrl_n"),
                    "novo",
                ),
                (
                    "Botao_Abrir",
                    tx("godot-ui-bar-abrir"),
                    tx("godot-ui-bar-abrir_um_modelo_ou_um"),
                    "abrir",
                ),
                (
                    "Botao_Salvar",
                    tx("godot-ui-bar-salvar"),
                    tx("godot-ui-bar-salvar_ctrl_s"),
                    "salvar",
                ),
            ] {
                if button(ui, reg, name, text, tip, true) {
                    act(a);
                }
            }
        }
        Unit::Historico => {
            if button(
                ui,
                reg,
                "Botao_Desfazer",
                tx("godot-ui-bar-desfazer"),
                tx("godot-ui-bar-desfazer_ctrl_z"),
                s.can_undo,
            ) {
                act("desfazer");
            }
            if button(
                ui,
                reg,
                "Botao_Refazer",
                tx("godot-ui-bar-refazer"),
                tx("godot-ui-bar-refazer_ctrl_y"),
                s.can_redo,
            ) {
                act("refazer");
            }
        }
        Unit::Pert => {
            if button(
                ui,
                reg,
                "Botao_Pert",
                tx("godot-ui-bar-pert_cpm"),
                tx("godot-ui-bar-pert_cpm_da_selecao_com"),
                true,
            ) {
                act("analisar:pert_auto");
            }
        }
    }
}

/// Editar | Simular, and the editing tools (only in Editar), as segmented toggles.
fn modes(ui: &mut Ui, s: &BarState, reg: &mut Registry, out: &mut Vec<String>) {
    let r = widgets::segmented(
        ui,
        &[tx("godot-ui-bar-editar"), tx("godot-ui-bar-simular")],
        Some(if s.editing { 0 } else { 1 }),
    );
    let tips = [
        tx("godot-ui-bar-montar_o_modelo_tab_alterna"),
        tx("godot-ui-bar-rodar_as_replicacoes_e_reproduzir"),
    ];
    for (k, (name, mode)) in [("Modo_Editar", "editar"), ("Modo_Simular", "simular")]
        .iter()
        .enumerate()
    {
        let on = s.editing == (k == 0);
        reg.put_toggle(
            name,
            &r[k],
            if k == 0 {
                tx("godot-ui-bar-editar")
            } else {
                tx("godot-ui-bar-simular")
            },
            on,
        );
        if r[k].clicked() {
            out.push(format!("modo:{mode}"));
        }
        r[k].clone().on_hover_text(tips[k]);
    }
    if !s.editing {
        return;
    }
    ui.add_space(8.0);
    let tools = [
        (
            "Ferramenta_Selecionar",
            tx("godot-ui-bar-selecionar"),
            "selecionar",
            tx("godot-ui-bar-selecionar_e_mover_esc"),
        ),
        (
            "Ferramenta_Ligar",
            tx("godot-ui-bar-ligar"),
            "ligar",
            tx("godot-ui-bar-ligar_arraste_da_origem_ao"),
        ),
        (
            "Ferramenta_Rede",
            tx("godot-ui-bar-rede"),
            "rede",
            tx("godot-ui-bar-rede_de_caminhos_nos_e"),
        ),
        (
            "Ferramenta_Corredor",
            tx("godot-ui-bar-corredor"),
            "corredor",
            tx("godot-ui-bar-corredores_de_circulacao_com_faixas"),
        ),
        (
            "Ferramenta_Trajeto",
            tx("godot-ui-bar-trajeto"),
            "trajeto",
            tx("godot-ui-bar-trajeto_dica"),
        ),
        (
            "Ferramenta_Zona",
            tx("godot-ui-bar-zona"),
            "zona",
            tx("godot-ui-bar-zonas_de_risco_no_piso"),
        ),
        (
            "Ferramenta_Equipe",
            tx("godot-ui-bar-equipe"),
            "equipe",
            tx("godot-ui-bar-equipe_arraste_do_despachante_a"),
        ),
    ];
    let current = match s.tool.as_str() {
        "ligar" => 1,
        "rede" => 2,
        "corredor" => 3,
        "trajeto" => 4,
        "zona" => 5,
        "equipe" => 6,
        _ => 0,
    };
    let labels: Vec<&str> = tools.iter().map(|t| t.1).collect();
    let r = widgets::segmented(ui, &labels, Some(current));
    for (k, (name, text, tool, tip)) in tools.iter().enumerate() {
        reg.put_toggle(name, &r[k], text, k == current);
        if r[k].clicked() {
            out.push(format!("ferramenta:{tool}"));
        }
        r[k].clone().on_hover_text(*tip);
    }
}

/// The views of the digital twin's mirror: Real (the plant now), Simulado (the playback)
/// and Comparar (the playback with the real phases on the floor and the differences in the
/// labels).
pub const VISTAS: [(&str, &str, &str, &str); 3] = [
    (
        "Espelho_Real",
        "real",
        "godot-ui-bar-espelho_real",
        "godot-ui-bar-espelho_real_dica",
    ),
    (
        "Espelho_Simulado",
        "simulado",
        "godot-ui-bar-espelho_simulado",
        "godot-ui-bar-espelho_simulado_dica",
    ),
    (
        "Espelho_Comparar",
        "comparar",
        "godot-ui-bar-espelho_comparar",
        "godot-ui-bar-espelho_comparar_dica",
    ),
];

fn views(ui: &mut Ui, s: &BarState, reg: &mut Registry, out: &mut Vec<String>) {
    let labels: Vec<&str> = VISTAS.iter().map(|v| tx(v.2)).collect();
    let current = VISTAS
        .iter()
        .position(|v| v.1 == s.espelho_vista)
        .unwrap_or(0);
    let r = widgets::segmented(ui, &labels, Some(current));
    for (k, (name, vista, text, tip)) in VISTAS.iter().enumerate() {
        reg.put_toggle(name, &r[k], tx(text), k == current);
        if r[k].clicked() {
            out.push(format!("espelho_vista:{vista}"));
        }
        r[k].clone().on_hover_text(tx(tip));
    }
}

/// The simulation controls. In Editar, "Executar" runs the replications and plays the
/// first one. In Simular: Reiniciar, the previous event, Executar or Pausar, the next
/// event, Parar (back to Editar), the speed and the clock.
fn run_controls(
    ui: &mut Ui,
    s: &BarState,
    play: &PlayView,
    reg: &mut Registry,
    out: &mut Vec<String>,
) {
    if s.editing {
        let text = format!("▶ {}", tx("godot-ui-bar-executar"));
        let r = ui
            .add(widgets::primary(&text))
            .on_hover_text(tx("godot-ui-bar-executar_dica"));
        reg.put("Botao_Executar", &r, &text);
        if r.clicked() {
            out.push("executar".into());
        }
        return;
    }
    if button(
        ui,
        reg,
        "Reproducao_Reiniciar",
        tx("godot-ui-bar-reiniciar"),
        tx("godot-ui-bar-reiniciar_dica"),
        true,
    ) {
        out.push("reiniciar".into());
    }
    if button(
        ui,
        reg,
        "Reproducao_Anterior",
        &format!("◀ {}", tx("godot-ui-bar-passo")),
        tx("godot-ui-bar-passo_anterior_dica"),
        true,
    ) {
        out.push("evento:-1".into());
    }
    let text = if play.playing {
        tx("godot-ui-bar-pausar").to_owned()
    } else {
        format!("▶ {}", tx("godot-ui-bar-executar"))
    };
    let r = ui
        .add(widgets::primary(&text).min_size(egui::vec2(108.0, 0.0)))
        .on_hover_text(tx("godot-ui-bar-executar_ou_pausar_dica"));
    reg.put("Reproducao_Play", &r, &text);
    if r.clicked() {
        out.push("reproduzir".into());
    }
    if button(
        ui,
        reg,
        "Reproducao_Proximo",
        &format!("{} ▶", tx("godot-ui-bar-passo")),
        tx("godot-ui-bar-passo_dica"),
        true,
    ) {
        out.push("evento:1".into());
    }
    if button(
        ui,
        reg,
        "Botao_Parar",
        tx("godot-ui-bar-parar"),
        tx("godot-ui-bar-parar_dica"),
        true,
    ) {
        out.push("modo:editar".into());
    }
    let shown = speed_label(play.speed);
    let mut pick = reg
        .take_request("Reproducao_Velocidade")
        .and_then(|item| SPEEDS.iter().copied().find(|v| speed_label(*v) == item));
    let r = ComboBox::from_id_salt("utsim_reproducao_velocidade")
        .selected_text(&shown)
        .width(64.0)
        .show_ui(ui, |ui| {
            for v in SPEEDS {
                if ui
                    .selectable_label((v - play.speed).abs() < 1e-9, speed_label(v))
                    .clicked()
                {
                    pick = Some(v);
                }
            }
        });
    let resp = r.response.on_hover_text(tx("godot-ui-bar-velocidade_dica"));
    reg.put_list(
        "Reproducao_Velocidade",
        &resp,
        &shown,
        SPEEDS.iter().map(|v| speed_label(*v)).collect(),
    );
    if let Some(v) = pick {
        out.push(format!("velocidade:{v}"));
    }
    let time = clock_text(play.t, play.end);
    let r = Frame::new()
        .fill(colors::FIELD)
        .stroke(Stroke::new(1.0, colors::BORDER))
        .corner_radius(sizes::RADIUS)
        .inner_margin(Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.add(
                egui::Label::new(RichText::new(&time).monospace().color(colors::TEXT_STRONG))
                    .selectable(false),
            )
        })
        .response
        .on_hover_text(tx("godot-ui-bar-relogio_dica"));
    reg.put("Reproducao_T", &r, &time);
}

/// The clock: the time now over the stop time, in the model's time unit.
pub fn clock_text(t: f64, end: f64) -> String {
    format!("t = {t:.2} / {end:.2}")
}

/// A step without trailing zeros (`0.25`, `1`).
fn trim(v: f64) -> String {
    let s = format!("{v}");
    s.strip_suffix(".0").map(str::to_owned).unwrap_or(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, Vec2};

    /// Width the model name has at least.
    const TITLE_MIN: f32 = 120.0;

    #[test]
    fn groups_leave_in_order() {
        let w = [180.0, 160.0, 90.0];
        let all = [true; 3];
        assert_eq!(fit(&w, all, 900.0, 2000.0), all);
        // Too narrow by a little: PERT/CPM goes first (the Análise menu has it).
        let total: f32 = w.iter().sum::<f32>() + 900.0;
        let s = fit(&w, all, 900.0, total - 10.0);
        assert!(!s[index(Unit::Pert)]);
        assert!(s[index(Unit::Arquivo)] && s[index(Unit::Historico)]);
        // Much narrower: the file buttons go, undo and redo last.
        let s = fit(&w, all, 900.0, 1100.0);
        assert!(!s[index(Unit::Arquivo)]);
        assert!(s[index(Unit::Historico)]);
        assert_eq!(fit(&w, all, 900.0, 950.0), [false; 3]);
        // A group absent in this mode is never shown.
        let mut sim = all;
        sim[index(Unit::Historico)] = false;
        assert!(!fit(&w, sim, 0.0, 9999.0)[index(Unit::Historico)]);
    }

    struct Bar {
        ctx: Context,
        reg: Registry,
        mem: BarMemory,
        width: f32,
        t: f64,
    }

    impl Bar {
        fn new(width: f32) -> Bar {
            let ctx = Context::default();
            utsim_ui_tema::install(&ctx);
            Bar {
                ctx,
                reg: Registry::default(),
                mem: BarMemory::default(),
                width,
                t: 0.0,
            }
        }

        fn frame(&mut self, s: &BarState, p: &PlayView, events: Vec<Event>) -> Vec<String> {
            self.t += 0.05;
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(
                    Pos2::ZERO,
                    Vec2::new(self.width, 720.0),
                )),
                time: Some(self.t),
                events,
                ..RawInput::default()
            };
            let mut out = Vec::new();
            let (reg, mem) = (&mut self.reg, &mut self.mem);
            self.ctx
                .run_ui(input, |ui| {
                    reg.begin_frame();
                    out.clear();
                    show(ui, s, p, mem, reg, &mut out);
                })
                .drop_without_applying_deltas();
            out
        }

        fn settle(&mut self, s: &BarState, p: &PlayView) {
            for _ in 0..3 {
                self.frame(s, p, vec![]);
            }
        }

        fn click(&mut self, s: &BarState, p: &PlayView, name: &str) -> Vec<String> {
            let at = self
                .reg
                .get(name)
                .unwrap_or_else(|| panic!("{name}: {:?}", self.reg.names()))
                .rect
                .center();
            let mut out = Vec::new();
            for ev in [
                Event::PointerMoved(at),
                Event::PointerButton {
                    pos: at,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
                Event::PointerButton {
                    pos: at,
                    button: PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                },
            ] {
                out.extend(self.frame(s, p, vec![ev]));
            }
            out.extend(self.frame(s, p, vec![]));
            out
        }
    }

    fn state() -> BarState {
        BarState {
            title: "tutorial_01: um caixa".into(),
            title_tip: "tutorial_01.ron".into(),
            ..BarState::default()
        }
    }

    fn loaded() -> PlayView {
        PlayView {
            visible: true,
            playing: false,
            t: 10.0,
            end: 100.0,
            speed: 1.0,
        }
    }

    const MENUS: [&str; 6] = [
        "Menu_Arquivo",
        "Menu_Editar",
        "Menu_Exibir",
        "Menu_Simulacao",
        "Menu_Analise",
        "Menu_Ajuda",
    ];

    /// The widgets of the two lines (not the items of an open menu).
    fn on_the_bar(reg: &Registry) -> Vec<String> {
        let top = MENU_HEIGHT + sizes::BAR_HEIGHT + 0.5;
        reg.names()
            .into_iter()
            .filter(|n| reg.get(n).is_some_and(|w| w.rect.max.y <= top))
            .collect()
    }

    fn assert_no_overlap(reg: &Registry, width: f32) {
        let bar = on_the_bar(reg);
        for a in &bar {
            let ra = reg.get(a).unwrap().rect;
            assert!(ra.max.x <= width + 0.5, "{a} sai da barra: {ra:?}");
            for b in &bar {
                if a < b {
                    let rb = reg.get(b).unwrap().rect;
                    let inter = ra.intersect(rb);
                    assert!(
                        !(inter.width() > 1.0 && inter.height() > 1.0),
                        "{a} {ra:?} cobre {b} {rb:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn editar_has_the_menus_the_tools_and_executar_at_1600() {
        let mut b = Bar::new(1600.0);
        let (s, p) = (state(), PlayView::default());
        b.settle(&s, &p);
        for name in MENUS.into_iter().chain([
            "Botao_Novo",
            "Botao_Abrir",
            "Botao_Salvar",
            "Botao_Desfazer",
            "Botao_Refazer",
            "Modo_Editar",
            "Modo_Simular",
            "Ferramenta_Selecionar",
            "Ferramenta_Ligar",
            "Ferramenta_Rede",
            "Ferramenta_Corredor",
            "Ferramenta_Trajeto",
            "Ferramenta_Zona",
            "Ferramenta_Equipe",
            "Botao_Executar",
            "Botao_Resultados",
            "Botao_Pert",
            "Titulo",
        ]) {
            assert!(
                b.reg.get(name).is_some(),
                "{name} fora da barra: {:?}",
                b.reg.names()
            );
        }
        // The controls of a run in progress are of Simular.
        for name in ["Reproducao_Play", "Reproducao_T", "Botao_Parar"] {
            assert!(b.reg.get(name).is_none(), "{name} no Editar");
        }
        assert_no_overlap(&b.reg, 1600.0);
        // The menu line above, the toolbar under it.
        let menu = b.reg.get("Menu_Arquivo").unwrap().rect;
        let tool = b.reg.get("Modo_Editar").unwrap().rect;
        assert!(menu.max.y <= MENU_HEIGHT + 0.5 && tool.min.y >= MENU_HEIGHT - 0.5);
        assert!(tool.max.y <= MENU_HEIGHT + sizes::BAR_HEIGHT + 0.5);
        let title = b.reg.get("Titulo").unwrap();
        assert!(title.rect.width() >= TITLE_MIN - 1.0, "{:?}", title.rect);
        assert_eq!(
            b.click(&s, &p, "Botao_Executar"),
            vec!["executar".to_owned()]
        );
    }

    #[test]
    fn a_narrow_window_keeps_the_tools_and_executar() {
        let mut b = Bar::new(1280.0);
        let (s, p) = (state(), PlayView::default());
        b.settle(&s, &p);
        for name in MENUS.into_iter().chain([
            "Modo_Editar",
            "Modo_Simular",
            "Ferramenta_Ligar",
            "Ferramenta_Equipe",
            "Botao_Executar",
            "Botao_Resultados",
        ]) {
            assert!(b.reg.get(name).is_some(), "{name}: {:?}", b.reg.names());
        }
        assert_no_overlap(&b.reg, 1280.0);
        // Narrower still: the groups a menu has are gone, the rest stays.
        let mut b = Bar::new(1000.0);
        b.settle(&s, &p);
        assert!(b.reg.get("Botao_Novo").is_none() && b.reg.get("Botao_Pert").is_none());
        assert!(b.reg.get("Botao_Executar").is_some());
    }

    #[test]
    fn simular_has_the_run_controls_and_the_clock() {
        let s = BarState {
            editing: false,
            ..state()
        };
        let p = loaded();
        for width in [1600.0, 1280.0] {
            let mut b = Bar::new(width);
            b.settle(&s, &p);
            for name in ["Botao_Desfazer", "Ferramenta_Ligar", "Botao_Executar"] {
                assert!(b.reg.get(name).is_none(), "{name} no Simular");
            }
            for name in [
                "Reproducao_Reiniciar",
                "Reproducao_Anterior",
                "Reproducao_Play",
                "Reproducao_Proximo",
                "Botao_Parar",
                "Reproducao_Velocidade",
                "Reproducao_T",
                "Botao_Resultados",
            ] {
                assert!(b.reg.get(name).is_some(), "{name}: {:?}", b.reg.names());
            }
            assert_eq!(
                b.reg.get("Modo_Simular").and_then(|w| w.checked),
                Some(true)
            );
            assert_eq!(
                b.reg.get("Reproducao_T").unwrap().text,
                "t = 10.00 / 100.00"
            );
            assert_eq!(b.reg.get("Reproducao_Play").unwrap().text, "▶ Executar");
            assert_no_overlap(&b.reg, width);
            assert_eq!(
                b.click(&s, &p, "Reproducao_Play"),
                vec!["reproduzir".to_owned()]
            );
            assert_eq!(
                b.click(&s, &p, "Reproducao_Proximo"),
                vec!["evento:1".to_owned()]
            );
            assert_eq!(
                b.click(&s, &p, "Reproducao_Anterior"),
                vec!["evento:-1".to_owned()]
            );
            assert_eq!(
                b.click(&s, &p, "Reproducao_Reiniciar"),
                vec!["reiniciar".to_owned()]
            );
            assert_eq!(
                b.click(&s, &p, "Botao_Parar"),
                vec!["modo:editar".to_owned()]
            );
            assert!(b.reg.request("Reproducao_Velocidade", "10x"));
            assert_eq!(b.frame(&s, &p, vec![]), vec!["velocidade:10".to_owned()]);
        }
        // While it runs, the button pauses.
        let mut b = Bar::new(1600.0);
        let run = PlayView {
            playing: true,
            ..loaded()
        };
        b.settle(&s, &run);
        assert_eq!(b.reg.get("Reproducao_Play").unwrap().text, "Pausar");
    }

    #[test]
    fn the_menus_open_and_their_items_act() {
        let mut b = Bar::new(1600.0);
        let (s, p) = (state(), PlayView::default());
        b.settle(&s, &p);
        b.click(&s, &p, "Menu_Arquivo");
        for name in [
            "Arquivo_novo",
            "Arquivo_abrir",
            "Arquivo_salvar",
            "Arquivo_salvar_como",
            "Arquivo_gravar_replay",
            "Arquivo_configuracoes",
        ] {
            assert!(b.reg.get(name).is_some(), "{name}: {:?}", b.reg.names());
        }
        assert!(
            !b.reg.get("Arquivo_gravar_replay").unwrap().enabled,
            "only in Simular"
        );
        assert_eq!(
            b.click(&s, &p, "Arquivo_salvar_como"),
            vec!["salvar_como".to_owned()]
        );
        b.settle(&s, &p);
        assert!(b.reg.get("Arquivo_novo").is_none(), "the click closes it");
        b.click(&s, &p, "Menu_Exibir");
        assert_eq!(
            b.reg.get("Grade_Encaixe").and_then(|w| w.checked),
            Some(true)
        );
        assert_eq!(
            b.click(&s, &p, "Grade_Encaixe"),
            vec!["grade:desligar".to_owned()]
        );
        assert_eq!(
            b.click(&s, &p, "Ligacoes_operadores"),
            vec!["ligacoes:operadores:desligar".to_owned()]
        );
        assert_eq!(
            b.click(&s, &p, "Exibir_enquadrar"),
            vec!["enquadrar".to_owned()]
        );
        b.settle(&s, &p);
        b.click(&s, &p, "Menu_Simulacao");
        assert!(
            !b.reg.get("Simulacao_parar").unwrap().enabled,
            "nothing running"
        );
        assert_eq!(
            b.click(&s, &p, "Simulacao_executar"),
            vec!["executar".to_owned()]
        );
        b.settle(&s, &p);
        b.click(&s, &p, "Menu_Analise");
        assert_eq!(
            b.click(&s, &p, "Analisar_fluxos"),
            vec!["analisar:fluxos".to_owned()]
        );
        b.settle(&s, &p);
        b.click(&s, &p, "Menu_Ajuda");
        assert_eq!(b.click(&s, &p, "Ajuda_atalhos"), vec!["atalhos".to_owned()]);
        b.settle(&s, &p);
        b.click(&s, &p, "Menu_Ajuda");
        assert_eq!(
            b.click(&s, &p, "Ajuda_creditos"),
            vec!["creditos".to_owned()]
        );
        b.settle(&s, &p);
        b.click(&s, &p, "Menu_Editar");
        assert!(
            !b.reg.get("Editar_desfazer").unwrap().enabled,
            "nothing to undo"
        );
        assert_eq!(
            b.click(&s, &p, "Organizar_duplicar"),
            vec!["organizar:duplicar".to_owned()]
        );
    }

    #[test]
    fn steps_print_without_zeros() {
        assert_eq!(trim(1.0), "1");
        assert_eq!(trim(0.25), "0.25");
    }

    /// With `UTSIM_CAPTURAS=<pasta>`: pictures of the top of the window.
    #[test]
    fn bar_pictures() {
        let Some(d) = std::env::var_os("UTSIM_CAPTURAS") else {
            return;
        };
        let d = std::path::PathBuf::from(d);
        std::fs::create_dir_all(&d).unwrap();
        let sim = BarState {
            editing: false,
            ..state()
        };
        for (file, width, s, p) in [
            (
                "barra_editar_1600.png",
                1600.0,
                state(),
                PlayView::default(),
            ),
            (
                "barra_editar_1280.png",
                1280.0,
                state(),
                PlayView::default(),
            ),
            ("barra_simular_1600.png", 1600.0, sim.clone(), loaded()),
            ("barra_simular_1280.png", 1280.0, sim, loaded()),
        ] {
            let ctx = Context::default();
            utsim_ui_tema::install(&ctx);
            let size = Vec2::new(width, 120.0);
            let mut cap = utsim_ui_tema::captura::Captura::new(ctx, size);
            let mut reg = Registry::default();
            let mut mem = BarMemory::default();
            let img = cap.imagem(4, |ui| {
                reg.begin_frame();
                let mut out = Vec::new();
                show(ui, &s, &p, &mut mem, &mut reg, &mut out);
            });
            img.salvar_png(&d.join(file)).unwrap();
        }
    }
}
