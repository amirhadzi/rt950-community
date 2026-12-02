//! Survey orchestration stays on the UI task. The RF task supplies stamped readings;
//! the fixed-memory core accounts only measured exposure. Working channel records
//! and persistent VFO settings are never modified by survey tuning.
use super::*;
use ferrite_core::survey::{Action, Config, Survey, Threshold};

pub(super) struct Session {
    engine: Survey,
    slot: u8,
    origin: Freq10,
    cfg: crate::slot::SlotCfg,
    pending: Option<Freq10>,
    seen: Option<u32>,
    run: u32,
    awake_at: u32,
}

impl Session {
    pub const fn new() -> Self {
        Self { engine: Survey::new(), slot: 0, origin: 0, cfg: crate::slot::DEFAULT_CFG,
            pending: None, seen: None, run: 0, awake_at: 0 }
    }
}

impl App {
    pub fn survey_running(&self) -> bool { self.sig().survey.engine.running() }

    pub fn survey_start(&mut self, freqs: &[Freq10], dwell_ms: u32, threshold_dbm: i16) -> Result<(), &'static str> {
        let slot = self.active;
        let origin = self.tuned_freq(slot);
        let cfg = self.tuned_cfg(slot);
        if self.survey_running() { return Err("Stop the current survey first"); }
        if self.radio.keyed.is_some() || self.radio.data_keyed || self.radio.mode != super::super::activity::Mode::Off
            || self.aprs_c() || self.slot_off(slot) || self.scan_mask != 0 || self.low_power()
        { return Err("Stop other receive tools first"); }
        if !matches!(cfg.mode, 0 | 1 | 2 | 7) || cfg.reverse || self.slot(slot).clar != 0 {
            return Err("Use FM/NFM/AM with no clarifier");
        }
        let path = ferrite_core::freq::band(origin);
        if ferrite_core::freq::needs_relay(origin) || freqs.iter().any(|&f|
            !ferrite_core::freq::receivable(f) || ferrite_core::freq::band(f) != path)
        { return Err("Use one VHF/UHF receiver band"); }
        let now = self.now;
        let Some(state) = self.signals.as_deref_mut() else { return Err("Survey is unavailable") };
        let s = &mut state.survey;
        s.engine.start(freqs, Config { dwell_ms, threshold: Threshold::Absolute(threshold_dbm), ..Config::default() }, now)
            .map_err(|_| "Invalid survey frequencies or timing")?;
        s.slot = slot;
        s.origin = origin;
        s.cfg = cfg;
        s.pending = None;
        s.seen = None;
        s.run = s.run.wrapping_add(1);
        s.awake_at = now;
        self.screen = Screen::Signals(Signals { survey: true, ..Signals::default() });
        self.out.push(RadioCmd::Watch(1 << slot));
        self.out.push(RadioCmd::Activity);
        Ok(())
    }

    pub fn survey_stop(&mut self) {
        if !self.survey_running() { return; }
        let slot = self.sig().survey.slot;
        let now = self.now;
        if let Some(s) = self.signals.as_deref_mut() {
            s.survey.engine.stop();
            s.survey.pending = None;
            s.survey.seen = None;
            s.bursts.resume();
            s.restart(now);
        }
        // Restore the *current* configured slot, including an intentional remote
        // edit made while surveying. No channel/VFO data was changed by the scan.
        self.out.push(RadioCmd::TuneSlot { slot, freq: self.tuned_cfg(slot).rx_of(self.tuned_freq(slot)) });
        self.out.push(RadioCmd::SlotParam { slot, param: ferrite_core::msg::Param::Clarifier, value: self.slot(slot).clar as i32 * 100 });
        self.out.push(RadioCmd::Watch(self.watch_mask()));
    }

    pub(super) fn survey_tick(&mut self, live: &LiveAll) {
        if !self.survey_running() { return; }
        let s = &self.sig().survey;
        if !matches!(self.screen, Screen::Signals(Signals { survey: true, .. }))
            || self.active != s.slot || self.tuned_freq(s.slot) != s.origin || self.tuned_cfg(s.slot) != s.cfg
            || self.slot(s.slot).clar != 0 || self.scan_mask != 0 || self.low_power()
            || self.aprs_c() || self.slot_off(s.slot) || self.radio.keyed.is_some() || self.radio.data_keyed
            || self.radio.mode != super::super::activity::Mode::Off
        {
            self.survey_stop();
            return;
        }
        let now = self.now;
        let state = self.signals.as_deref_mut().unwrap();
        let s = &mut state.survey;
        let reading = &live.slots[s.slot as usize];
        let fresh = reading.rssi_valid && !live.rx_asleep && now.wrapping_sub(reading.rssi_at) <= 150;
        if fresh && s.seen != Some(reading.rssi_at) {
            s.seen = Some(reading.rssi_at);
            if s.pending == Some(reading.rssi_freq) && s.engine.tuned(reading.rssi_at, reading.rssi_freq) {
                s.pending = None;
            }
            s.engine.sample(reading.rssi_at, reading.rssi_freq, Some(reading.rssi_raw));
        } else if !fresh {
            // Invalid evidence breaks adjacency; it never means an idle channel.
            s.engine.sample(now, reading.rssi_freq, None);
        }
        let action = s.engine.tick(now);
        if now.wrapping_sub(s.awake_at) >= 500 {
            s.awake_at = now;
            self.out.push(RadioCmd::Activity);
        }
        if let Action::Tune { freq, .. } = action {
            s.pending = Some(freq);
            s.seen = None;
            self.out.push(RadioCmd::TuneSlot { slot: s.slot, freq });
            self.out.push(RadioCmd::Activity);
        }
    }

    /// JSONL schema v1. Time is radio uptime, not UTC. The companion adds its own
    /// session identity; no coordinates or page contents are inferred or exported.
    pub fn survey_line(&self, i: usize, out: &mut crate::term::cmd::Line) -> bool {
        out.clear();
        let session = &self.sig().survey;
        let e = &session.engine;
        if i == 0 {
            let s = e.snapshot();
            let c = e.config();
            let threshold = match c.threshold { Threshold::Absolute(v) => v, _ => -100 };
            let _ = uwrite!(out, "{{\"schema\":\"rt950.survey.v1\",\"run\":{},\"running\":{},\"elapsed_ms\":{},\"timebase\":\"uptime_ms\",\"channels\":{},\"dwell_ms\":{},\"settle_ms\":{},\"threshold_dbm\":{},\"mode\":{},\"clock_gaps\":{}}}",
                session.run, s.running as u8, s.elapsed_ms, s.channels, c.dwell_ms, c.settle_ms, threshold, session.cfg.mode, s.clock_discontinuities);
            return true;
        }
        let Some(r) = e.stats(i - 1) else { return false };
        let mut peak = Buf::<8>::new();
        if r.samples == 0 { peak.set(b"null"); } else { let _ = uwrite!(peak, "{}", r.max_dbm); }
        let _ = uwrite!(out, "{{\"channel\":{},\"freq_hz\":{},\"observed_ms\":{},\"busy_ms\":{},\"samples\":{},\"peak_dbm\":{},\"last_ms\":{},\"gaps\":{},\"gap_ms\":{},\"visits\":{}}}",
            i - 1, r.freq * 10, r.observed_ms, r.busy_ms, r.samples, Txt(peak.as_bytes()), r.last_ms, r.gaps, r.gap_ms, r.visits);
        true
    }
}

pub(super) fn key(app: &mut App, view: Signals, event: KeyEvent) {
    match (event.key, event.press) {
        (Key::Menu, Press::Short) if app.survey_running() => app.survey_stop(),
        (Key::Menu, Press::Short) => {
            let first = app.tuned_freq(app.active);
            let step = crate::slot::STEPS[app.tuned_cfg(app.active).step as usize % crate::slot::STEPS.len()].0;
            let mut plan = [0; 8];
            for (i, f) in plan.iter_mut().enumerate() { *f = first.saturating_add(step.saturating_mul(i as u32)); }
            if let Err(why) = app.survey_start(&plan, 1000, -100) { app.show_toast(b"Survey", why.as_bytes(), true); }
        }
        (Key::Exit, Press::Short) => {
            app.survey_stop();
            app.screen = Screen::Signals(Signals::default());
        }
        (Key::Up | Key::Down, Press::Short | Press::Repeat) => knob(app, view, if event.key == Key::Up { -1 } else { 1 }),
        _ => {}
    }
}

pub(super) fn knob(app: &mut App, view: Signals, delta: i32) {
    let n = app.sig().survey.engine.len().max(1) as i32;
    app.screen = Screen::Signals(Signals { top: (view.top as i32 + delta).rem_euclid(n) as u8, ..view });
}

pub(super) fn render(app: &mut App, view: Signals, lcd: &mut impl Panel) {
    let running = app.survey_running();
    app.page(lcd, (b"survey", running, view.top));
    app.row1(lcd, 0, b"Survey", if running { b"Running" } else { b"Stopped" }, false, false, false);
    let e = &app.sig().survey.engine;
    let (n, elapsed, row) = (e.len(), e.snapshot().elapsed_ms, e.stats(view.top as usize).copied());
    let mut text = Buf::<24>::new();
    let _ = uwrite!(text, "{} channels / {} s", n, elapsed / 1000);
    app.row1(lcd, 1, b"Session", text.as_bytes(), false, false, false);
    if let Some(r) = row {
        text.clear();
        let _ = uwrite!(text, "{}", view.top as u32 + 1);
        app.row1(lcd, 2, b"Channel", text.as_bytes(), false, false, false);
        let mut frequency = [0; 20];
        let len = ferrite_core::freq::format(r.freq, &mut frequency);
        app.row1(lcd, 3, b"MHz", &frequency[..len], false, false, false);
        text.clear(); let _ = uwrite!(text, "{} ms", r.observed_ms);
        app.row1(lcd, 4, b"Observed", text.as_bytes(), false, false, false);
        text.clear();
        if let Some(p) = r.occupancy_permille() { let _ = uwrite!(text, "{}.{} %", p / 10, p % 10); }
        else { text.set(b"Not observed"); }
        app.row1(lcd, 5, b"Busy", text.as_bytes(), false, false, false);
        text.clear();
        if r.samples == 0 { text.set(b"--"); } else { let _ = uwrite!(text, "{} dBm", r.max_dbm); }
        app.row1(lcd, 6, b"Peak", text.as_bytes(), false, false, false);
        text.clear(); let _ = uwrite!(text, "{} / {}", r.samples, r.gaps);
        app.row1(lcd, 7, b"Samples / gaps", text.as_bytes(), false, false, false);
        text.clear();
        let threshold = match app.sig().survey.engine.config().threshold { Threshold::Absolute(v) => v, _ => -100 };
        let _ = uwrite!(text, "{} dBm", threshold);
        app.row1(lcd, 8, b"Busy threshold", text.as_bytes(), false, false, false);
    } else {
        app.row1(lcd, 3, b"Start", b"8 channels from VFO", false, false, false);
        app.row1(lcd, 4, b"Dwell", b"1 s / 150 ms settle", false, false, false);
        app.row1(lcd, 5, b"Busy threshold", b"-100 dBm", false, false, false);
    }
}
