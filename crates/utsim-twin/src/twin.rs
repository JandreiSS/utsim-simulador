//! The twin in shadow mode: observations in, observed state, window KPIs, comparison with
//! the model and alerts out. No network and no clock here: the live loop
//! ([`crate::live`]) and the replay ([`replay`]) feed the same [`Twin`], so a replay of a
//! recording gives the same report as the live session.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use utsim_model::{InitialState, Model};

use utsim_dash::config::TimeUnit;

use crate::config::{Counter, Measure, StateClass, TwinConfig};
use crate::drift::{Alert, DriftMonitor, KpiStatus, Limits};
use crate::espelho::{Espelho, FORMATO, Fase, JanelaEspelho, ObjetoEspelho, Origem};
use crate::forecast::{self, Forecast, ForecastSettings, Snapshot};
use crate::live::Shared;
use crate::map::{Mapper, RuleStats, Skip};
use crate::obs::{Observation, Quality, Value};
use crate::record::{Anonymizer, Line, Recorder, Recording};
use crate::shadow::{self, Accumulator, ObjectState, WindowKpis};
use crate::simdist::{SimDistribution, mapped_measures};

/// One mapping rule as the panel shows it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RuleView {
    pub fonte: String,
    pub tag: String,
    pub objeto: String,
    pub medida: Measure,
    #[serde(flatten)]
    pub stats: RuleStats,
}

/// Everything the twin knows, as JSON for the panel and for the replay comparison.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TwinReport {
    pub modelo: String,
    pub modo: String,
    /// Twin time reached.
    pub tempo: f64,
    pub janela: f64,
    pub janelas: Vec<WindowKpis>,
    pub kpis: BTreeMap<String, KpiStatus>,
    pub alertas: Vec<Alert>,
    pub limites: Limits,
    /// KPI tests done (KPIs × windows).
    pub testes: usize,
    pub objetos: BTreeMap<String, ObjectState>,
    pub regras: Vec<RuleView>,
    pub recebidas: u64,
    pub nao_mapeadas: u64,
    /// Unmapped tags seen (at most 200), with their counts.
    pub tags_nao_mapeados: BTreeMap<String, u64>,
    pub replicacoes_simuladas: u32,
    pub janelas_por_replicacao: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub estado_inicial: Option<InitialState>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notas_estado: Vec<String>,
}

pub struct Twin {
    model: Model,
    cfg: TwinConfig,
    mapper: Mapper,
    acc: Accumulator,
    drift: DriftMonitor,
    tested: usize,
    anonymizer: Option<Anonymizer>,
    recorder: Option<Recorder>,
    record_errors: u64,
    received: u64,
    unmapped: u64,
    unmapped_tags: BTreeMap<String, u64>,
    forecast: Option<ForecastPlan>,
    snapshots: Vec<Snapshot>,
    forecasts: Vec<Forecast>,
    forecast_errors: Vec<String>,
    forecasts_queued: usize,
    /// Wall time of the last observation (the day file of a forecast line follows it).
    last_wall_ms: u64,
    /// Last state name read per object (the mirror's phase and label).
    state_names: BTreeMap<String, String>,
    origem: Origem,
    /// The session ended (`finish`, end of a replay).
    ended: bool,
    /// The recording's clock in a paced replay (absent: the wall clock).
    clock_ms: Option<u64>,
}

/// The forecast of a twin: its settings and the next scheduled instant.
struct ForecastPlan {
    settings: ForecastSettings,
    unit: TimeUnit,
    every: Option<f64>,
    next: f64,
    /// Replaying a recording: forecasts come from its lines, not from the schedule.
    replaying: bool,
}

/// Forecasts kept in memory (the oldest are dropped).
pub const MAX_FORECASTS: usize = 200;

/// The forecast part of the panel's JSON.
#[derive(Clone, Debug, Serialize)]
pub struct ForecastStatus<'a> {
    pub ativa: bool,
    /// Twin time of the next scheduled forecast (absent: only on request).
    pub proxima: Option<f64>,
    /// Snapshots waiting for their forecast.
    pub na_fila: usize,
    pub erros: &'a [String],
    pub ultima: Option<&'a Forecast>,
}

impl Twin {
    pub fn new(model: Model, cfg: TwinConfig, sim: SimDistribution) -> Twin {
        let measures = mapped_measures(&cfg);
        let mut acc = Accumulator::new(cfg.shadow.window, cfg.shadow.warmup, &measures, None);
        for r in &cfg.tags {
            if r.counter == Counter::Pulse
                && matches!(r.measure, Measure::Inputs | Measure::Outputs)
            {
                acc.baseline(&r.object, r.measure, cfg.shadow.warmup);
            }
        }
        let anonymizer = cfg
            .record
            .anonymize_people
            .then(|| Anonymizer::new(&cfg.record.people));
        Twin {
            mapper: Mapper::new(&cfg.tags),
            drift: DriftMonitor::new(&cfg.shadow, sim),
            acc,
            model,
            cfg,
            tested: 0,
            anonymizer,
            recorder: None,
            record_errors: 0,
            received: 0,
            unmapped: 0,
            unmapped_tags: BTreeMap::new(),
            forecast: None,
            snapshots: Vec::new(),
            forecasts: Vec::new(),
            forecast_errors: Vec::new(),
            forecasts_queued: 0,
            last_wall_ms: 0,
            state_names: BTreeMap::new(),
            origem: Origem::AoVivo,
            ended: false,
            clock_ms: None,
        }
    }

    /// Turns the forecast on: every `settings.every` twin time units (and on request),
    /// a snapshot of the observed state is taken; [`Twin::take_snapshots`] hands them
    /// to whoever computes the forecasts ([`forecast::of_snapshot`]).
    pub fn enable_forecast(&mut self, settings: ForecastSettings, unit: TimeUnit) {
        let every = settings.interval(unit);
        self.forecast = Some(ForecastPlan {
            next: every.map_or(f64::INFINITY, |e| e.max(self.now())),
            every,
            settings,
            unit,
            replaying: false,
        });
    }

    /// The model, settings and unit a forecast of this twin needs.
    pub fn forecast_job(&self) -> Option<(Model, ForecastSettings, TimeUnit)> {
        self.forecast
            .as_ref()
            .map(|p| (self.model.clone(), p.settings.clone(), p.unit))
    }

    /// Takes a snapshot for a forecast now (on request). `false` when the forecast is off.
    pub fn request_forecast(&mut self) -> bool {
        if self.forecast.is_none() {
            return false;
        }
        let t = self.now();
        self.snapshot(t, true);
        true
    }

    fn snapshot(&mut self, t: f64, on_request: bool) {
        // The line goes to the day file of the observations around it, so the replay
        // reads it at the same point of the sequence.
        let wall_ms = if self.last_wall_ms > 0 {
            self.last_wall_ms
        } else {
            crate::obs::now_ms()
        };
        if let Some(rec) = &mut self.recorder {
            if rec
                .write(&Line::Forecast { t, on_request }, wall_ms)
                .is_err()
            {
                self.record_errors += 1;
            }
        }
        self.snapshots.push(Snapshot {
            t,
            on_request,
            objects: self.acc.objects_at(t),
        });
    }

    /// Scheduled snapshot due before an event at `t`: the state then holds every
    /// observation up to the scheduled instant. When several instants passed without
    /// any event, only the last one is taken.
    fn due(&mut self, t: f64) {
        let Some(plan) = &mut self.forecast else {
            return;
        };
        let Some(every) = plan.every.filter(|_| !plan.replaying) else {
            return;
        };
        if t <= plan.next {
            return;
        }
        let mut at = plan.next;
        while at + every < t {
            at += every;
        }
        plan.next = at + every;
        self.snapshot(at, false);
    }

    /// Snapshots waiting for their forecast (in order).
    pub fn take_snapshots(&mut self) -> Vec<Snapshot> {
        let v = std::mem::take(&mut self.snapshots);
        self.forecasts_queued += v.len();
        v
    }

    /// Stores the result of a forecast taken by [`Twin::take_snapshots`].
    pub fn add_forecast(&mut self, result: Result<Forecast, String>) {
        self.forecasts_queued = self.forecasts_queued.saturating_sub(1);
        match result {
            Ok(f) => {
                self.forecasts.push(f);
                if self.forecasts.len() > MAX_FORECASTS {
                    self.forecasts.remove(0);
                }
            }
            Err(e) => {
                self.forecast_errors.push(e);
                if self.forecast_errors.len() > 20 {
                    self.forecast_errors.remove(0);
                }
            }
        }
    }

    /// Computes the pending forecasts here (replay, tests, end of a session).
    pub fn run_forecasts(&mut self) {
        let Some((model, settings, unit)) = self.forecast_job() else {
            return;
        };
        for snap in self.take_snapshots() {
            let r = forecast::of_snapshot(&model, &settings, unit, &snap);
            self.add_forecast(r);
        }
    }

    pub fn forecasts(&self) -> &[Forecast] {
        &self.forecasts
    }

    pub fn forecast_errors(&self) -> &[String] {
        &self.forecast_errors
    }

    pub fn forecast_status(&self) -> ForecastStatus<'_> {
        ForecastStatus {
            ativa: self.forecast.is_some(),
            proxima: self
                .forecast
                .as_ref()
                .filter(|p| p.every.is_some() && !p.replaying)
                .map(|p| p.next),
            na_fila: self.snapshots.len() + self.forecasts_queued,
            erros: &self.forecast_errors,
            ultima: self.forecasts.last(),
        }
    }

    /// Records every observation from now on.
    pub fn with_recorder(mut self, recorder: Recorder) -> Twin {
        self.recorder = Some(recorder);
        self
    }

    pub fn recorder(&self) -> Option<&Recorder> {
        self.recorder.as_ref()
    }

    pub fn config(&self) -> &TwinConfig {
        &self.cfg
    }

    pub fn model(&self) -> &Model {
        &self.model
    }

    pub fn now(&self) -> f64 {
        self.acc.now().max(0.0)
    }

    /// Builds the observation of a reading that arrived at twin time `t`: finds its rule
    /// and anonymises it when it is a person.
    #[allow(clippy::too_many_arguments)]
    pub fn stamp(
        &self,
        source: &str,
        tag: &str,
        value: Value,
        quality: Quality,
        seq: u64,
        t: f64,
        wall_ms: u64,
    ) -> Observation {
        let rule = self.mapper.rule_for(source, tag);
        let mut obs = Observation {
            t,
            wall_ms,
            source: source.to_string(),
            seq,
            tag: tag.to_string(),
            value,
            quality,
            rule,
        };
        if let Some(a) = &self.anonymizer {
            let person = rule.is_some_and(|r| self.cfg.tags[r].person) || a.matches(tag);
            if person {
                a.scrub(&mut obs);
            }
        }
        obs
    }

    /// Processes an observation (already stamped; in time order).
    pub fn ingest(&mut self, obs: Observation) {
        self.due(obs.t);
        if let Some(rec) = &mut self.recorder {
            if rec.write(&Line::Obs(obs.clone()), obs.wall_ms).is_err() {
                self.record_errors += 1;
            }
        }
        self.received += 1;
        self.last_wall_ms = self.last_wall_ms.max(obs.wall_ms);
        if let Some(r) = obs.rule {
            if let Some(name) = self.mapper.state_name(r, &obs) {
                self.state_names
                    .insert(self.cfg.tags[r].object.clone(), name);
            }
        }
        match obs.rule {
            Some(r) if r < self.cfg.tags.len() => match self.mapper.apply(r, &obs) {
                Ok(e) => self.acc.apply(&e),
                Err(Skip::Baseline) => {
                    let rule = &self.cfg.tags[r];
                    self.acc.advance(obs.t);
                    self.acc.baseline(&rule.object, rule.measure, obs.t);
                }
                Err(_) => self.acc.advance(obs.t),
            },
            _ => {
                self.unmapped += 1;
                let key = format!("{}: {}", obs.source, obs.tag);
                if self.unmapped_tags.len() < 200 || self.unmapped_tags.contains_key(&key) {
                    *self.unmapped_tags.entry(key).or_default() += 1;
                }
                self.acc.advance(obs.t);
            }
        }
        self.test_new_windows();
    }

    /// The twin's clock reached `t` (no observation): closes the windows that ended.
    pub fn advance(&mut self, t: f64) {
        self.due(t);
        self.acc.advance(t);
        self.test_new_windows();
    }

    /// Ends the session at `t` (written to the recording, so the replay ends there too).
    pub fn finish(&mut self, t: f64) {
        let t = t.max(self.acc.now());
        self.advance(t);
        self.ended = true;
        if let Some(rec) = &mut self.recorder {
            let _ = rec.write(&Line::End { t }, crate::obs::now_ms());
            let _ = rec.flush();
        }
    }

    pub fn flush(&mut self) {
        if let Some(rec) = &mut self.recorder {
            let _ = rec.flush();
        }
    }

    fn test_new_windows(&mut self) {
        let new: Vec<WindowKpis> = self.acc.closed_since(self.tested).to_vec();
        for w in &new {
            self.drift.on_window(w);
        }
        self.tested += new.len();
    }

    pub fn alerts(&self) -> &[Alert] {
        self.drift.alerts()
    }

    pub fn windows(&self) -> &[WindowKpis] {
        self.acc.closed()
    }

    /// The observed state as an initial state file (for the forecast), with notes.
    pub fn initial_state(&self) -> (InitialState, Vec<String>) {
        shadow::initial_state(&self.model, &self.acc.objects(), self.now())
    }

    pub fn record_errors(&self) -> u64 {
        self.record_errors
    }

    /// The live state of the plant for the 3D view ([`crate::espelho`]), without the
    /// connections (the twin does not see them: [`Shared::espelho`] adds them).
    pub fn espelho(&self) -> Espelho {
        let now = self.now();
        let wall = crate::obs::now_ms();
        let clock = self.clock_ms.unwrap_or(wall);
        let objetos = self
            .acc
            .objects_at(now)
            .into_iter()
            .map(|(k, o)| {
                let name = self.state_names.get(&k);
                let fase = o.estado.map(|c| Fase::de(c, name.map(String::as_str)));
                let estado = match (o.estado, name) {
                    (Some(c), Some(n)) if StateClass::of_name(n).is_none_or(|x| x == c) => {
                        Some(n.clone())
                    }
                    _ => None,
                };
                let obj = ObjetoEspelho {
                    fase,
                    estado,
                    desde: o.estado_desde,
                    conteudo: o.conteudo,
                    entradas: o.entradas,
                    saidas: o.saidas,
                    posicao: o.posicao,
                    atualizado: o.atualizado,
                };
                (k, obj)
            })
            .collect();
        let last = self.acc.closed().last();
        let read = (self.last_wall_ms > 0).then_some(self.last_wall_ms);
        Espelho {
            formato: FORMATO,
            modelo: self.model.name.clone(),
            origem: self.origem,
            tempo: now,
            hora_ms: read,
            gerado_ms: wall,
            idade_ms: read.map(|r| clock.saturating_sub(r)),
            fim: self.ended,
            recebidas: self.received,
            conexoes: BTreeMap::new(),
            objetos,
            kpis: last.map(|w| w.values.clone()).unwrap_or_default(),
            janela: last.map(|w| JanelaEspelho {
                indice: w.index,
                inicio: w.start,
                fim: w.end,
            }),
            alertas: self.drift.alerts().len(),
        }
    }

    /// One line of a recording (see [`replay`]); `end` gets the time of its end line.
    fn replay_line(&mut self, line: &Line, end: &mut Option<f64>) {
        match line {
            Line::Obs(o) => self.ingest(o.clone()),
            Line::End { t } => *end = Some(*t),
            Line::Forecast { t, on_request } => {
                if self.forecast.is_some() {
                    self.snapshot(*t, *on_request);
                }
            }
        }
    }

    fn start_replay(&mut self) {
        self.origem = Origem::Reproducao;
        if let Some(p) = &mut self.forecast {
            p.replaying = true;
        }
    }

    fn end_replay(&mut self, end: Option<f64>) {
        if let Some(t) = end {
            self.advance(t);
        }
        self.ended = true;
        // The end of the recording: its last reading is the newest there will be.
        self.clock_ms = Some(self.last_wall_ms);
    }

    /// The report. With `with_state`, the observed state as an initial state too (it
    /// validates against the model: slower).
    pub fn report(&self, with_state: bool) -> TwinReport {
        let (estado_inicial, notas_estado) = if with_state {
            let (s, n) = self.initial_state();
            (Some(s), n)
        } else {
            (None, Vec::new())
        };
        let sim = self.drift.sim();
        TwinReport {
            modelo: self.model.name.clone(),
            modo: "sombra".into(),
            tempo: self.now(),
            janela: self.cfg.shadow.window,
            janelas: self.acc.closed().to_vec(),
            kpis: self.drift.kpis().clone(),
            alertas: self.drift.alerts().to_vec(),
            limites: self.drift.limits().clone(),
            testes: self.drift.tests(),
            objetos: self.acc.objects(),
            regras: self
                .cfg
                .tags
                .iter()
                .zip(&self.mapper.stats)
                .map(|(r, s)| RuleView {
                    fonte: r.source.clone(),
                    tag: if r.person && self.anonymizer.is_some() {
                        "(pessoa: anonimizado)".into()
                    } else {
                        r.tag.clone()
                    },
                    objeto: r.object.clone(),
                    medida: r.measure,
                    stats: s.clone(),
                })
                .collect(),
            recebidas: self.received,
            nao_mapeadas: self.unmapped,
            tags_nao_mapeados: self.unmapped_tags.clone(),
            replicacoes_simuladas: sim.replications,
            janelas_por_replicacao: sim.windows_per_replication,
            estado_inicial,
            notas_estado,
        }
    }
}

/// Replays a recording without network and without clock: the same observations, in the
/// same order, at the same twin times.
///
/// With the forecast on, the snapshots are taken where the recording says (its
/// `previsao` lines), not by the schedule, so the forecasts are the session's; compute
/// them with [`Twin::run_forecasts`].
pub fn replay(twin: &mut Twin, recording: &Recording) {
    twin.start_replay();
    let mut end = None;
    for line in &recording.lines {
        twin.replay_line(line, &mut end);
    }
    twin.end_replay(end);
}

/// Replays a recording at the pace it was recorded, `speed` times faster (by the wall
/// clock of its observations, `ts`), through the lock of `shared`: the panel and the
/// mirror follow it as they follow a live session, and the mirror's age is counted on
/// the recording's clock. The results are those of [`replay`]. Stops early when `cancel`
/// is set; returns the twin time reached.
pub fn replay_paced(
    shared: &Shared,
    recording: &Recording,
    speed: f64,
    cancel: &AtomicBool,
) -> f64 {
    let lock = || shared.twin.lock().expect("twin lock");
    lock().start_replay();
    let speed = if speed.is_finite() && speed > 0.0 {
        speed
    } else {
        1.0
    };
    let first = recording
        .lines
        .iter()
        .find_map(|l| match l {
            Line::Obs(o) => Some(o.wall_ms),
            _ => None,
        })
        .unwrap_or(recording.header.inicio_ms);
    let start = Instant::now();
    let clock = || first + (start.elapsed().as_secs_f64() * 1000.0 * speed) as u64;
    let mut end = None;
    let mut mark = first;
    'lines: for line in &recording.lines {
        if let Line::Obs(o) = line {
            mark = mark.max(o.wall_ms);
        }
        loop {
            if cancel.load(Ordering::Relaxed) {
                break 'lines;
            }
            let now = clock();
            if now >= mark {
                break;
            }
            lock().clock_ms = Some(now);
            let wait = ((mark - now) as f64 / speed).ceil() as u64;
            std::thread::sleep(Duration::from_millis(wait.clamp(1, 50)));
        }
        let mut twin = lock();
        twin.clock_ms = Some(clock().max(mark));
        twin.replay_line(line, &mut end);
    }
    let mut twin = lock();
    twin.end_replay(end);
    twin.now()
}
