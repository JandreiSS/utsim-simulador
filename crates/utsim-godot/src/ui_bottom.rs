//! The status bar and the timeline of the Godot interface, in egui (pure: no Godot types,
//! unit tested).
//!
//! The status bar runs along the bottom of the window: the status line (cut with "…" and
//! the whole text in the tooltip when it does not fit), and, while a job runs on the
//! bridge's thread, its progress and "Cancelar"; on the right, the numbers of the model
//! ([`status_info`]) and "Configurações". The timeline (Simular) floats over the 3D
//! view just above it: a line to click or drag to an instant. The buttons of the run
//! (Executar, Pausar, the steps, the speed) and the clock are in the toolbar
//! ([`crate::ui_bar`]), which reads the same [`PlayView`].
//!
//! Actions: `cancelar`, `tempo:<s>`. Names: `Status`, `Status_Info`, `Progresso`, `Botao_Cancelar`,
//! `BarraReproducao` (the timeline's frame) and `Reproducao_Tempo` (the line).

use egui::{Align, Layout, Rect, RichText, Sense, Stroke, Ui, UiBuilder, Vec2};
use utsim_ui_tema::{colors, sizes};

use crate::egui_widgets::Registry;
use crate::ui_props::named;

/// Height of the status bar, in points.
pub const STATUS_HEIGHT: f32 = 32.0;
/// The timeline: its height and its gap to the status bar.
pub const PLAY_HEIGHT: f32 = 30.0;
pub const PLAY_GAP: f32 = 6.0;
/// The playback speeds.
pub const SPEEDS: [f64; 9] = [0.25, 0.5, 1.0, 2.0, 5.0, 10.0, 20.0, 50.0, 100.0];

/// What the status bar shows.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct StatusView {
    pub text: String,
    /// A job is running: its progress in 0..1 (`None`: no job).
    pub progress: Option<f32>,
    /// Whether the progress is known (shown with its percentage) or just moves.
    pub percent: bool,
}

/// The run being played: what the toolbar's controls and the timeline show (Simular).
#[derive(Clone, Debug, PartialEq)]
pub struct PlayView {
    pub visible: bool,
    pub playing: bool,
    pub t: f64,
    pub end: f64,
    pub speed: f64,
}

impl Default for PlayView {
    fn default() -> Self {
        PlayView {
            visible: false,
            playing: false,
            t: 0.0,
            end: 0.0,
            speed: 1.0,
        }
    }
}

/// A speed without trailing zeros (`0.25x`, `1x`).
pub fn speed_label(v: f64) -> String {
    let s = format!("{v}");
    format!("{}x", s.strip_suffix(".0").unwrap_or(&s))
}

/// What the status bar shows on the right. In Editar: how many objects the model has and,
/// with a selection, how many are selected. In Simular: the replications asked for and the
/// bottleneck of the last run.
pub fn status_info(
    editing: bool,
    edit: &crate::ui_left::EditView,
    sim: &crate::ui_left::SimView,
) -> String {
    use crate::texto::{fx, vx};
    let mut parts = Vec::new();
    if editing {
        parts.push(fx(
            "godot-ui-bottom-objetos",
            &[("n", vx(&edit.objects.len()))],
        ));
        if !edit.selected.is_empty() {
            parts.push(fx(
                "godot-ui-bottom-selecionados",
                &[("n", vx(&edit.selected.len()))],
            ));
        }
    } else {
        parts.push(fx("godot-ui-bottom-replicacoes", &[("n", vx(&sim.reps))]));
        if !sim.summary.bottleneck.is_empty() {
            parts.push(fx(
                "godot-ui-left-gargalo",
                &[("bottleneck", vx(&sim.summary.bottleneck))],
            ));
        }
    }
    parts.join("  ·  ")
}

/// Draws the status bar at the bottom of `ui` (a panel: what remains is above it); `info`
/// goes on the right, before "Configurações" ([`status_info`]; empty: nothing).
pub fn show_status(
    ui: &mut Ui,
    v: &StatusView,
    info: &str,
    reg: &mut Registry,
    out: &mut Vec<String>,
) {
    let frame = egui::Frame::new()
        .fill(colors::PANEL)
        .inner_margin(egui::Margin::symmetric(12, 0))
        .stroke(Stroke::NONE);
    egui::Panel::bottom("utsim_barra_status")
        .exact_size(STATUS_HEIGHT)
        .resizable(false)
        .show_separator_line(true)
        .frame(frame)
        .show(ui, |ui| {
            let bar = ui.max_rect();
            let r = ui.allocate_rect(bar, Sense::hover());
            named(ui, reg, "BarraInferior", &r, "");
            let mut child = ui.new_child(
                UiBuilder::new()
                    .max_rect(bar)
                    .layout(Layout::right_to_left(Align::Center)),
            );
            // Configurações, at the right end (the top bar has no room left).
            let label = format!("\u{2699} {}", crate::texto::tx("barra-configuracoes"));
            let r = child
                .add(egui::Button::new(RichText::new(&label).small()).frame(false))
                .on_hover_text(crate::texto::tx("barra-configuracoes-dica"));
            named(&child, reg, "Botao_Configuracoes", &r, &label);
            if r.clicked() {
                out.push("configuracoes".into());
            }
            if !info.is_empty() {
                child.separator();
                let r = child.add(
                    egui::Label::new(RichText::new(info).small().color(colors::TEXT_WEAK))
                        .selectable(false),
                );
                named(&child, reg, "Status_Info", &r, info);
                child.add_space(8.0);
            }
            if let Some(p) = v.progress {
                let r = child
                    .button(crate::texto::tx("godot-ui-bottom-cancelar"))
                    .on_hover_text(crate::texto::tx("godot-ui-bottom-cancelar_dica"));
                named(&child, reg, "Botao_Cancelar", &r, "Cancelar");
                if r.clicked() {
                    out.push("cancelar".into());
                }
                let mut bar = egui::ProgressBar::new(p.clamp(0.0, 1.0)).desired_width(220.0);
                if v.percent {
                    bar = bar.show_percentage();
                } else {
                    bar = bar.animate(true);
                }
                let r = child.add(bar);
                named(&child, reg, "Progresso", &r, &format!("{:.0}%", p * 100.0));
            }
            child.with_layout(Layout::left_to_right(Align::Center), |ui| {
                let r = ui
                    .add(
                        egui::Label::new(RichText::new(&v.text).color(colors::TEXT))
                            .truncate()
                            .sense(Sense::hover()),
                    )
                    .on_hover_text(&v.text);
                named(ui, reg, "Status", &r, &v.text);
            });
        });
}

/// Draws the timeline in `rect` (points).
pub fn show_playback(
    ui: &mut Ui,
    rect: Rect,
    v: &PlayView,
    reg: &mut Registry,
    out: &mut Vec<String>,
) {
    ui.painter().rect(
        rect,
        sizes::RADIUS as f32,
        colors::PANEL,
        Stroke::new(1.0, colors::BORDER),
        egui::StrokeKind::Inside,
    );
    let r = ui.allocate_rect(rect, Sense::hover());
    named(ui, reg, "BarraReproducao", &r, "");
    let inner = rect.shrink2(Vec2::new(10.0, 4.0));
    let mut ui = ui.new_child(
        UiBuilder::new()
            .max_rect(inner)
            .layout(Layout::left_to_right(Align::Center)),
    );
    let mut t = v.t;
    ui.spacing_mut().slider_width = (ui.available_width() - 4.0).max(60.0);
    let r = ui
        .add(
            egui::Slider::new(&mut t, 0.0..=v.end.max(1e-9))
                .show_value(false)
                .trailing_fill(true),
        )
        .on_hover_text(crate::texto::tx("godot-ui-bar-linha_do_tempo_dica"));
    named(&ui, reg, "Reproducao_Tempo", &r, &format!("{:.2}", v.t));
    if r.changed() {
        out.push(format!("tempo:{t}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput};

    fn run(
        ctx: &Context,
        reg: &mut Registry,
        s: &StatusView,
        p: &PlayView,
        events: Vec<Event>,
        _t: f64,
    ) -> Vec<String> {
        // egui wants the time never to go back: one clock for every frame of a test.
        thread_local!(static CLOCK: std::cell::Cell<f64> = const { std::cell::Cell::new(0.0) });
        let t = CLOCK.with(|c| {
            c.set(c.get() + 0.05);
            c.get()
        });
        let mut out = Vec::new();
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 720.0))),
            time: Some(t),
            events,
            ..RawInput::default()
        };
        ctx.run_ui(input, |ui| {
            reg.begin_frame();
            out.clear();
            show_status(ui, s, "Objetos: 4", reg, &mut out);
            let below = ui.available_rect_before_wrap();
            let rect = Rect::from_min_max(
                Pos2::new(300.0, below.max.y - PLAY_GAP - PLAY_HEIGHT),
                Pos2::new(1270.0, below.max.y - PLAY_GAP),
            );
            show_playback(ui, rect, p, reg, &mut out);
        })
        .drop_without_applying_deltas();
        out
    }

    fn click(
        ctx: &Context,
        reg: &mut Registry,
        s: &StatusView,
        p: &PlayView,
        name: &str,
    ) -> Vec<String> {
        let at = reg
            .get(name)
            .unwrap_or_else(|| panic!("{name}"))
            .rect
            .center();
        let mut out = Vec::new();
        for (k, ev) in [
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
        ]
        .into_iter()
        .enumerate()
        {
            out.extend(run(ctx, reg, s, p, vec![ev], 1.0 + k as f64 * 0.05));
        }
        out
    }

    #[test]
    fn the_status_bar_shows_the_job_and_cancels_it() {
        let ctx = Context::default();
        utsim_ui_tema::install(&ctx);
        let mut reg = Registry::default();
        let mut s = StatusView {
            text: "Arraste um objeto da Biblioteca para o chão.".into(),
            ..StatusView::default()
        };
        let p = PlayView::default();
        run(&ctx, &mut reg, &s, &p, vec![], 0.0);
        assert!(reg.get("Status").unwrap().text.contains("Biblioteca"));
        // The numbers of the model sit on the right, after the status text.
        let info = reg.get("Status_Info").unwrap();
        assert_eq!(info.text, "Objetos: 4");
        assert!(info.rect.min.x >= reg.get("Status").unwrap().rect.max.x - 0.5);
        assert!(reg.get("Progresso").is_none() && reg.get("Botao_Cancelar").is_none());
        let status = reg.get("Status").unwrap().rect;
        assert!(status.max.y <= 720.5 && status.min.y >= 720.0 - STATUS_HEIGHT - 0.5);
        s.progress = Some(0.4);
        s.percent = true;
        run(&ctx, &mut reg, &s, &p, vec![], 0.5);
        assert!(reg.get("Progresso").is_some());
        assert_eq!(
            click(&ctx, &mut reg, &s, &p, "Botao_Cancelar"),
            vec!["cancelar".to_owned()]
        );
    }

    #[test]
    fn the_timeline_seeks() {
        let ctx = Context::default();
        utsim_ui_tema::install(&ctx);
        let mut reg = Registry::default();
        let s = StatusView::default();
        let p = PlayView {
            visible: true,
            playing: false,
            t: 10.0,
            end: 100.0,
            speed: 1.0,
        };
        run(&ctx, &mut reg, &s, &p, vec![], 0.0);
        assert_eq!(reg.get("Reproducao_Tempo").unwrap().text, "10.00");
        let out = click(&ctx, &mut reg, &s, &p, "Reproducao_Tempo");
        let t: f64 = out
            .iter()
            .find_map(|a| a.strip_prefix("tempo:"))
            .and_then(|x| x.parse().ok())
            .unwrap_or_else(|| panic!("{out:?}"));
        assert!((t - 50.0).abs() < 5.0, "o meio da linha do tempo: {t}");
        // The line takes the whole bar, inside the window.
        let bar = reg.get("BarraReproducao").unwrap().rect;
        let line = reg.get("Reproducao_Tempo").unwrap().rect;
        assert!(line.width() > bar.width() - 30.0, "{line:?} {bar:?}");
        assert!(line.max.x <= 1270.5);
    }

    #[test]
    fn the_status_bar_counts_the_model_and_names_the_bottleneck() {
        use crate::ui_left::{EditView, ObjectItem, SimView, Summary};
        let object = |name: &str| ObjectItem {
            name: name.into(),
            kind: "Processor".into(),
            kind_label: "Processador".into(),
            problems: 0,
            warnings: 0,
        };
        let mut edit = EditView {
            objects: vec![object("a"), object("b"), object("c")],
            ..EditView::default()
        };
        let mut sim = SimView::default();
        assert_eq!(status_info(true, &edit, &sim), "Objetos: 3");
        edit.selected = vec!["a".into(), "b".into()];
        assert_eq!(
            status_info(true, &edit, &sim),
            "Objetos: 3  ·  Selecionados: 2"
        );
        sim.reps = 10;
        assert_eq!(status_info(false, &edit, &sim), "Replicações: 10");
        sim.summary = Summary {
            title: "Resultados (10 replicações)".into(),
            bottleneck: "torno".into(),
            lines: Vec::new(),
        };
        assert_eq!(
            status_info(false, &edit, &sim),
            "Replicações: 10  ·  Gargalo: torno"
        );
    }

    #[test]
    fn speeds_print_without_zeros() {
        assert_eq!(speed_label(0.25), "0.25x");
        assert_eq!(speed_label(1.0), "1x");
        assert_eq!(speed_label(100.0), "100x");
    }
}
