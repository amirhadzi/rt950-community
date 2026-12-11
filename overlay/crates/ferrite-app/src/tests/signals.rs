//! Signals (`hacker`): the screen's keys, levels, bursts, Morse list and pulse measurements.

use super::*;
use crate::sample::Sample;
use crate::screens::nav::Dest;
use crate::screens::signals::Signals;
use ferrite_core::morse::Over;
use ferrite_core::pulse::{Pattern, Summary};
use ferrite_ui::gfx::DIM;
use std::string::String;
use std::vec::Vec;

struct S {
    app: App,
    s: Sample,
    t: u32,
    live: LiveAll,
}

impl S {
    fn survey_step(&mut self, dbm: i16, fresh: bool) {
        while let Some(cmd) = self.app.pop_cmd() {
            match cmd {
                RadioCmd::TuneSlot { slot, freq } => {
                    self.live.slots[slot as usize].freq = freq;
                    self.live.slots[slot as usize].rssi_freq = freq;
                }
                RadioCmd::Transmit { on: true, .. } | RadioCmd::TransmitData { on: true, .. } => panic!("survey transmitted"),
                _ => {}
            }
        }
        self.t += 50;
        if fresh {
            let s = &mut self.live.slots[0];
            s.rssi_at = self.t;
            s.rssi_valid = true;
            s.rssi_raw = dbm;
        }
        self.app.tick(self.t, &self.live, &self.s);
    }

    fn survey_record(&self, i: usize) -> String {
        let mut line = crate::term::cmd::Line::new();
        assert!(self.app.survey_line(i, &mut line));
        String::from_utf8(line.as_bytes().to_vec()).unwrap()
    }
    fn new() -> Self {
        let mut app = App::new(crate::tests::set(), crate::tests::alert());
        app.signals_attach(std::boxed::Box::leak(std::boxed::Box::default()));
        app.set.backlight = 0;
        app.set_watch(2);
        while app.pop_cmd().is_some() {}
        let mut a = S { app, s: Sample::new(), t: 1000, live: LiveAll::default() };
        a.level(200, -105);
        a
    }

    /// Opened by its path, 0 3 9.
    fn opened() -> Self {
        let mut a = Self::new();
        a.app.open(Dest::Signals);
        a.level(3000, -105);
        a
    }

    fn level(&mut self, ms: u32, dbm: i16) {
        (self.live.slots[0].rssi, self.live.slots[0].rssi_raw) = (dbm, dbm);
        for _ in 0..ms / 50 {
            self.t += 50;
            self.app.tick(self.t, &self.live, &self.s);
        }
    }

    fn tap(&mut self, k: Key) {
        self.app.key_down(k, self.t, &self.s);
        self.level(100, self.live.slots[0].rssi_raw);
        self.app.key_up(k, self.t, &self.s);
        self.level(50, self.live.slots[0].rssi_raw);
    }

    fn up(&self) -> Signals {
        match self.app.screen() {
            Screen::Signals(s) => s,
            s => panic!("not on Signals: {s:?}"),
        }
    }

    fn render(&mut self) -> FrameBuffer {
        let mut fb = FrameBuffer::new();
        self.draw(&mut fb);
        fb
    }

    fn draw(&mut self, fb: &mut FrameBuffer) {
        let dev = Device { clock_min: Some(19 * 60 + 6), ..Default::default() };
        self.app.render(fb, &self.live, &dev, &self.s);
    }

    fn lines(&self) -> Vec<String> {
        let mut v = Vec::new();
        crate::screens::signals::lines(&self.app, self.up(), &mut |l| v.push(String::from_utf8_lossy(l).into_owned()));
        v
    }

    fn pulse_command(&mut self) -> Option<(u8, Freq10, u8)> {
        core::iter::from_fn(|| self.app.pop_cmd())
            .filter_map(|c| match c {
                RadioCmd::Pulse { slot, freq, run } => Some((slot, freq, run)),
                RadioCmd::Transmit { .. } | RadioCmd::TransmitData { .. } => panic!("Signals must receive only"),
                _ => None,
            })
            .last()
    }
}

fn survey_number(record: &str, name: &str) -> u32 {
    record.split(&std::format!("\"{name}\":")).nth(1).unwrap()
        .split([',', '}']).next().unwrap().parse().unwrap()
}

#[test]
fn survey_counts_only_fresh_rf_exposure_and_restores_configured_slot() {
    let mut a = S::opened();
    let original = a.app.tuned_freq(0);
    let cfg = a.app.tuned_cfg(0);
    let plan = [original, original + 1250];
    a.app.survey_start(&plan, 1000, -100).unwrap();
    for _ in 0..55 { a.survey_step(-80, true); }
    for i in 1..=2 {
        let row = a.survey_record(i);
        assert!(survey_number(&row, "observed_ms") >= 700, "{row}");
        assert_eq!(survey_number(&row, "busy_ms"), survey_number(&row, "observed_ms"));
        assert!(row.ends_with('}'));
    }
    assert_eq!(a.app.tuned_freq(0), original, "survey never edits the VFO");
    assert_eq!(a.app.tuned_cfg(0), cfg);
    a.app.survey_stop();
    let cmds: Vec<_> = core::iter::from_fn(|| a.app.pop_cmd()).collect();
    assert!(cmds.contains(&RadioCmd::TuneSlot { slot: 0, freq: original }));
    assert!(!a.app.survey_running());
}

#[test]
fn survey_stale_meter_and_wrong_frequency_do_not_create_observations() {
    let mut a = S::opened();
    let original = a.app.tuned_freq(0);
    a.app.survey_start(&[original], 2000, -100).unwrap();
    for _ in 0..12 { a.survey_step(-80, true); }
    let before = survey_number(&a.survey_record(1), "observed_ms");
    let history = a.app.survey_history().version();
    for _ in 0..12 { a.survey_step(-80, false); }
    assert_eq!(survey_number(&a.survey_record(1), "observed_ms"), before);
    assert_eq!(a.app.survey_history().version(), history, "stale UI polls cannot paint the waterfall");
    a.live.slots[0].rssi_freq = original + 1250;
    for _ in 0..8 { a.survey_step(-80, true); }
    assert_eq!(survey_number(&a.survey_record(1), "observed_ms"), before);
    assert_eq!(a.app.survey_history().version(), history, "wrong-frequency readings cannot paint the waterfall");
}

#[test]
fn survey_waterfall_partial_pass_has_distinct_unseen_quiet_and_busy_pixels() {
    let mut a = S::opened();
    let f = a.app.tuned_freq(0);
    a.app.survey_start(&[f, f + 1250, f + 2500], 1000, -100).unwrap();
    for _ in 0..29 { a.survey_step(-110, true); }
    for _ in 0..5 { a.survey_step(-70, true); }
    assert_eq!(a.app.survey_history().len(), 1);
    assert_eq!(a.app.survey_history().level(0, 0), Some(0));
    assert!(a.app.survey_history().level(0, 1).unwrap() > 0);
    assert_eq!(a.app.survey_history().level(0, 2), None);
    let fb = a.render();
    let width = 224usize / 3;
    let at = |channel: usize| fb.px[111 * 240 + 8 + channel * width + width / 2];
    assert_eq!(at(0), ferrite_ui::gfx::rgb565(35, 69, 99));
    assert_ne!(at(1), at(0));
    assert_eq!(at(2), DIM, "unseen is a dash, distinct from a quiet sample");
    assert_ne!(at(1), DIM);
}

#[test]
fn survey_waterfall_incremental_render_selection_stats_and_stopped_age() {
    let mut a = S::opened();
    let f = a.app.tuned_freq(0);
    let plan: [Freq10; 16] = core::array::from_fn(|i| f + i as u32 * 1250);
    a.app.survey_start(&plan, 250, -100).unwrap();
    let mut fb = a.render();
    for step in 0..7000 {
        let channel = a.live.slots[0].rssi_freq.saturating_sub(f) / 1250;
        let level = match (channel + step / 160) % 7 { 0 => -180, 1 => -115, n => -112 + n as i16 * 11 };
        a.survey_step(level, true);
        if step % 233 == 0 {
            a.draw(&mut fb);
            a.app.redraw_all();
            assert!(fb.px == a.render().px, "history redraw at step {step}");
        }
    }
    assert_eq!(a.app.survey_history().len(), ferrite_core::survey::HISTORY_ROWS);
    a.app.knob(15, a.t, &a.s);
    assert_eq!(a.up().top, 15);
    a.draw(&mut fb);
    a.app.redraw_all();
    assert!(fb.px == a.render().px, "selected channel 16 and two-digit headings fit");
    a.tap(Key::Hash);
    assert!(a.up().survey_details && a.app.survey_running());
    a.draw(&mut fb);
    a.app.redraw_all();
    assert!(fb.px == a.render().px, "full counters are still available while surveying");
    a.tap(Key::Hash);
    assert!(!a.up().survey_details && a.app.survey_running());
    a.draw(&mut fb);
    a.app.redraw_all();
    assert!(fb.px == a.render().px, "returning to waterfall keeps its history");
    a.app.survey_stop();
    a.draw(&mut fb);
    let version = a.app.survey_history().version();
    let age_row = fb.px[41 * 240..64 * 240].to_vec();
    a.level(5000, -80);
    a.draw(&mut fb);
    assert_eq!(a.app.survey_history().version(), version, "stop retains history without adding samples");
    assert_ne!(age_row, fb.px[41 * 240..64 * 240], "sample age continues to advance when stopped");
    a.app.redraw_all();
    assert!(fb.px == a.render().px);
    // Optional private/local review artifact: synthetic samples only, using the real screen renderer.
    if let Ok(path) = std::env::var("RT950_SURVEY_PREVIEW") { fb.write_ppm(std::path::Path::new(&path)).unwrap(); }
    assert_eq!(core::mem::size_of::<ferrite_core::survey::History>(), 392);
}

#[test]
fn survey_rejects_mixed_paths_and_interfering_decoders_before_tuning() {
    let mut a = S::opened();
    let f = a.app.tuned_freq(0);
    while a.app.pop_cmd().is_some() {}
    assert!(a.app.survey_start(&[f, mhz(433)], 1000, -100).is_err());
    assert!(!a.app.survey_running());
    assert!(a.app.pop_cmd().is_none());
    a.app.set.pocsag_on = true;
    assert!(a.app.survey_start(&[f], 1000, -100).is_err());
}

#[test]
fn survey_stops_on_exit_and_refuses_transmit_during_the_session() {
    let mut a = S::opened();
    let f = a.app.tuned_freq(0);
    a.app.survey_start(&[f], 1000, -100).unwrap();
    assert_eq!(crate::screens::transmit::ptt_refusal(&a.app, 0), Some(ferrite_core::txplan::Refusal::ReceiveOnlyHere));
    a.app.go_home();
    assert!(!a.app.survey_running());
    let cmds: Vec<_> = core::iter::from_fn(|| a.app.pop_cmd()).collect();
    assert!(cmds.contains(&RadioCmd::TuneSlot { slot: 0, freq: f }));
}

#[test]
fn survey_terminal_parses_atomically_and_read_is_read_only() {
    use crate::term::cmd::{self, Done, List};
    let mut a = S::opened();
    let dev = Device::default();
    assert!(!cmd::writes(b"survey"));
    assert!(cmd::writes(b"survey stop"));
    assert!(cmd::writes(b"survey start 1000 -100 146.52 146.5325"));
    assert!(cmd::run(&mut a.app, &a.s, &dev, b"survey start 1000 -100 146.52 invalid", false).is_err());
    assert!(!a.app.survey_running());
    assert!(matches!(cmd::run(&mut a.app, &a.s, &dev, b"survey start 1000 -100 146.52 146.5325", false), Ok(Done::List(List::Survey))));
    assert_eq!(survey_number(&a.survey_record(0), "channels"), 2);
    assert!(a.app.slot_tune(0, crate::slotctl::Tune::Scan(true), &a.s).is_err());
    assert!(a.app.slot_apply(0, &crate::slotctl::SlotChange { freq: Some(mhz(147)), ..Default::default() }, &a.s).is_err());
    assert!(a.app.survey_running(), "refused competing commands leave the survey intact");
    assert!(cmd::run(&mut a.app, &a.s, &dev, b"survey stop trailing", false).is_err());
    assert!(a.app.survey_running());
    assert!(cmd::run(&mut a.app, &a.s, &dev, b"survey stop", false).is_ok());
    assert!(!a.app.survey_running());
}

#[cfg(feature = "rx-audio-probe")]
#[test]
fn rxprobe_parses_before_queueing_and_read_is_read_only() {
    use crate::term::cmd::{self, Done, List};
    use ferrite_core::rxprobe::Command;
    let mut a = S::opened();
    let dev = Device::default();
    while a.app.pop_cmd().is_some() {}
    assert!(!cmd::writes(b"rxprobe"));
    assert!(cmd::writes(b"rxprobe start"));
    assert!(cmd::writes(b"rxprobe stop"));
    assert!(matches!(cmd::run(&mut a.app, &a.s, &dev, b"rxprobe", false), Ok(Done::List(List::Ui))));
    for line in [b"rxprobe start trailing".as_slice(), b"rxprobe stop trailing", b"rxprobe forever"] {
        assert!(cmd::run(&mut a.app, &a.s, &dev, line, false).is_err());
        assert!(a.app.pop_cmd().is_none());
        assert!(!a.app.rx_probe_keys);
    }
    assert!(cmd::run(&mut a.app, &a.s, &dev, b"rxprobe start", false).is_ok());
    assert_eq!(a.app.pop_cmd(), Some(RadioCmd::RxAudioProbe(Command::Start)));
    assert!(a.app.rx_probe_keys);
    assert!(cmd::run(&mut a.app, &a.s, &dev, b"rxprobe stop", false).is_ok());
    assert_eq!(a.app.pop_cmd(), Some(RadioCmd::RxAudioProbe(Command::Stop)));
}

#[cfg(all(feature = "c4fm-speech", feature = "rx-audio-probe"))]
#[test]
fn voice_test_validates_whole_batch_and_keeps_test_input_distinct() {
    use crate::term::cmd::{self, Done, List};
    let mut a = S::opened();
    while a.app.pop_cmd().is_some() {}
    let dev = Device::default();
    assert!(!cmd::writes(b"voice-test"));
    assert!(cmd::writes(b"voice-test start"));
    assert!(matches!(cmd::run(&mut a.app, &a.s, &dev, b"voice-test", false), Ok(Done::List(List::Ui))));
    for bad in ["voice-test start trailing", "voice-test bits 0101",
        "voice-test batch 0000000000000000000000000000000000000000000000000000000000000000000002"] {
        assert!(cmd::run(&mut a.app, &a.s, &dev, bad.as_bytes(), false).is_err());
        assert!(a.app.pop_cmd().is_none());
    }
    assert!(cmd::run(&mut a.app, &a.s, &dev, b"voice-test start", false).is_ok());
    assert!(a.app.rx_probe_keys);
    assert!(matches!(a.app.pop_cmd(), Some(RadioCmd::VoiceTest(true))));
    let batch = b"voice-test batch 0100000000000002000000000000030000000000000400000000000005000000000000";
    assert!(cmd::run(&mut a.app, &a.s, &dev, batch, false).is_ok());
    for n in 1..=5 {
        assert!(matches!(a.app.pop_cmd(), Some(RadioCmd::VoiceBits(bits)) if bits == [n,0,0,0,0,0,0]));
    }
    assert!(a.app.pop_cmd().is_none());
    assert!(cmd::run(&mut a.app, &a.s, &dev, b"voice-test stop", false).is_ok());
    assert!(matches!(a.app.pop_cmd(), Some(RadioCmd::VoiceTest(false))));
}

#[cfg(all(feature = "c4fm-speech", feature = "rx-audio-probe"))]
#[test]
fn voice_probe_streams_only_frozen_words_without_general_memory_access() {
    use crate::term::cmd::{self, Done, List};
    use ferrite_core::c4voice::probe::RT950_C4FM_PROBE as probe;
    let mut a = S::opened();
    while a.app.pop_cmd().is_some() {}
    let dev = Device::default();
    assert!(!cmd::writes(b"voice-test diag"));
    assert!(!cmd::writes(b"voice-test output"));
    assert!(cmd::writes(b"voice-test diag extra"));
    assert!(cmd::writes(b"voice-test output extra"));
    probe.start();
    assert!(cmd::run(&mut a.app, &a.s, &dev, b"voice-test diag", false).is_err());
    assert!(cmd::run(&mut a.app, &a.s, &dev, b"voice-test output", false).is_err());
    probe.discard(128, 2);
    assert!(matches!(cmd::run(&mut a.app, &a.s, &dev, b"voice-test diag", false), Ok(Done::List(List::VoiceDiag))));
    assert!(cmd::run(&mut a.app, &a.s, &dev, b"voice-test diag extra", false).is_err());
    assert!(matches!(cmd::run(&mut a.app, &a.s, &dev, b"voice-test output", false), Ok(Done::List(List::VoiceOutput))));
    assert!(cmd::run(&mut a.app, &a.s, &dev, b"voice-test output 20000000", false).is_err());
    assert!(a.app.pop_cmd().is_none());
    let mut out = cmd::Line::new();
    let words = ferrite_core::c4voice::probe::WORDS;
    let rows = words.div_ceil(4) as u16;
    for row in 0..rows {
        assert!(cmd::list_line(&a.app, &a.s, &dev, &ferrite_core::msg::LiveAll::default(), List::VoiceDiag, row, &mut out));
        let mut expected = std::format!("  {:08X} ", row * 16);
        for word in 0..4.min(words - row as usize * 4) { expected.push_str(&std::format!(" {:08X}", probe.frozen_word(row as usize * 4 + word).unwrap())); }
        assert_eq!(out.as_bytes(), expected.as_bytes());
    }
    assert!(!cmd::list_line(&a.app, &a.s, &dev, &ferrite_core::msg::LiveAll::default(), List::VoiceDiag, rows, &mut out));
    for (row, expected) in [
        "  00000000  43564F31 00280001 00000000 00000000",
        "  00000010  00000000 00000000 00000000 00000000",
        "  00000020  00000000 00000000",
    ].into_iter().enumerate() {
        assert!(cmd::list_line(&a.app, &a.s, &dev, &ferrite_core::msg::LiveAll::default(), List::VoiceOutput, row as u16, &mut out));
        assert_eq!(out.as_bytes(), expected.as_bytes());
    }
    assert!(!cmd::list_line(&a.app, &a.s, &dev, &ferrite_core::msg::LiveAll::default(), List::VoiceOutput, 3, &mut out));
    probe.start();
    assert!(cmd::list_line(&a.app, &a.s, &dev, &ferrite_core::msg::LiveAll::default(), List::VoiceOutput, 0, &mut out));
    assert_eq!(out.as_bytes(), b"voice-probe busy");
    assert!(!cmd::list_line(&a.app, &a.s, &dev, &ferrite_core::msg::LiveAll::default(), List::VoiceOutput, 1, &mut out));
    probe.discard(128, 2);
    #[cfg(not(feature = "bench"))]
    assert!(cmd::run(&mut a.app, &a.s, &dev, b"mem32 20000000 28", false).is_err());
}

#[cfg(feature = "rx-audio-probe")]
#[test]
fn rxprobe_cancels_before_key_actions_even_before_a_snapshot() {
    use ferrite_core::rxprobe::Command;
    let mut a = S::opened();
    a.app.rx_probe_keys = true;
    while a.app.pop_cmd().is_some() {}
    a.app.key_down(Key::Ptt(0), a.t, &a.s);
    assert_eq!(a.app.pop_cmd(), Some(RadioCmd::RxAudioProbe(Command::PttDown)));
    while a.app.pop_cmd().is_some() {}
    a.app.key_up(Key::Ptt(0), a.t + 20, &a.s);
    assert_eq!(a.app.pop_cmd(), Some(RadioCmd::RxAudioProbe(Command::PttUp)));
    while a.app.pop_cmd().is_some() {}
    a.app.key_down(Key::Exit, a.t + 30, &a.s);
    assert_eq!(a.app.pop_cmd(), Some(RadioCmd::RxAudioProbe(Command::Key)));
    while a.app.pop_cmd().is_some() {}
    a.app.knob(1, a.t + 40, &a.s);
    assert_eq!(a.app.pop_cmd(), Some(RadioCmd::RxAudioProbe(Command::Key)));
}

#[test]
fn survey_cancellation_preserves_a_new_reverse_setting_and_clarifier() {
    let mut a = S::opened();
    let f = a.app.tuned_freq(0);
    a.app.survey_start(&[f, f + 1250], 1000, -100).unwrap();
    a.survey_step(-80, true);
    let mut cfg = a.app.tuned_cfg(0);
    cfg.reverse = true;
    cfg.offset = 60_000;
    a.app.set_vfo_cfg(0, cfg);
    while a.app.pop_cmd().is_some() {} // the changed setting's sync already reached the RF task
    a.app.slots[0].clar = 2;
    a.t += 50;
    a.app.tick(a.t, &a.live, &a.s);
    assert!(!a.app.survey_running());
    let cmds: Vec<_> = core::iter::from_fn(|| a.app.pop_cmd()).collect();
    assert!(cmds.contains(&RadioCmd::TuneSlot { slot: 0, freq: f + 60_000 }));
    assert!(cmds.contains(&RadioCmd::SlotParam { slot: 0, param: Param::Clarifier, value: 200 }));
    assert!(!cmds.contains(&RadioCmd::TuneSlot { slot: 0, freq: f }));
}

#[test]
fn survey_page_draws_inside_content_and_has_no_observation_until_measured() {
    let mut a = S::opened();
    a.tap(Key::Digit(6));
    assert!(a.up().survey);
    a.render();
    let f = a.app.tuned_freq(0);
    a.app.survey_start(&[f], 1000, -100).unwrap();
    let row = a.survey_record(1);
    assert!(row.contains("\"peak_dbm\":null"));
    assert_eq!(survey_number(&row, "observed_ms"), 0);
    a.render();
    a.tap(Key::Exit);
    assert!(!a.up().survey);
    assert!(!a.app.survey_running());
}

#[test]
fn opens_by_its_path_and_pauses_the_watch() {
    let mut a = S::new();
    for k in [Key::Menu, Key::Digit(0), Key::Digit(3), Key::Digit(9)] {
        a.tap(k);
    }
    a.up();
    let cmds: Vec<_> = core::iter::from_fn(|| a.app.pop_cmd()).collect();
    assert!(cmds.contains(&RadioCmd::Watch(0b001)), "{cmds:?}");
    a.tap(Key::Exit);
    assert!(!matches!(a.app.screen(), Screen::Signals(_)));
    let cmds: Vec<_> = core::iter::from_fn(|| a.app.pop_cmd()).collect();
    assert!(cmds.contains(&RadioCmd::Watch(0b111)), "{cmds:?}");
}

/// The watch follows the active slot while the screen is up (it listens to that slot alone).
#[test]
fn another_active_slot_moves_the_watch() {
    let mut a = S::opened();
    while a.app.pop_cmd().is_some() {}
    a.app.active = 1;
    a.level(200, -105);
    let cmds: Vec<_> = core::iter::from_fn(|| a.app.pop_cmd()).collect();
    assert!(cmds.contains(&RadioCmd::Watch(0b010)), "{cmds:?}");
}

#[test]
fn bursts_are_listed_and_a_steady_interval_found() {
    let mut a = S::opened();
    for _ in 0..5 {
        a.level(400, -70);
        a.level(9_600, -105);
    }
    let l = a.lines();
    assert!(l[0].starts_with("signals page=levels n=5 floor=-105 now=-105 every=10000"), "{l:?}");
    assert_eq!(l.len(), 6, "{l:?}");
    assert!(l[1].ends_with("dbm=-70") && l[1].starts_with("burst ago=9 ms=350"), "{l:?}");
    let fb = a.render();
    assert!(count_px(&fb, 44, 108, |c| c != BG) > 1000, "the trace is drawn");
    a.tap(Key::Hash);
    assert!(a.lines()[0].contains("n=0"), "# clears");
}

#[test]
fn another_frequency_starts_again_and_the_same_keeps_its_list() {
    let mut a = S::opened();
    a.level(400, -70);
    a.level(2_000, -105);
    assert!(a.lines()[0].contains("n=1 "));
    // away and back: the list stays, and the gap makes no burst
    a.tap(Key::Exit);
    a.level(5_000, -60);
    a.app.open(Dest::Signals);
    a.level(3_000, -105);
    assert!(a.lines()[0].contains("n=1 "), "{:?}", a.lines());
    let f = a.app.slots[0].vfo;
    (a.app.slots[0].vfo_mode, a.app.slots[0].vfo) = (true, f + 2_500);
    a.level(1_000, -105);
    assert!(a.lines()[0].contains("n=0 "), "{:?}", a.lines());
}

#[test]
fn a_slot_not_listened_to_makes_no_level() {
    let mut a = S::opened();
    a.level(20_000, -121);
    let l = a.lines();
    assert!(l[0].contains("n=0") && l[0].contains("now=0"), "{l:?}");
    a.render();
}

#[test]
fn the_morse_page_claims_the_decoder_and_lists_overs() {
    let mut a = S::opened();
    assert!(!a.app.signals_morse());
    a.tap(Key::Star);
    assert!(a.app.signals_morse() && a.up().morse);
    a.render();
    let mut o = Over { text: [b' '; ferrite_core::morse::TEXT], len: 5, wpm: 18, hz: 1000 };
    o.text[..5].copy_from_slice(b"N0ABC");
    for k in 0..9 {
        o.wpm = 10 + k;
        a.app.morse_heard(&o);
        a.level(2_000, -105);
    }
    let l = a.lines();
    assert_eq!(l.len(), 7, "{l:?}");
    assert!(l[0].starts_with("signals page=morse n=6") && l[1] == "over ago=2 wpm=18 hz=1000 \"N0ABC\"" || l[1] == "over ago=1 wpm=18 hz=1000 \"N0ABC\"", "{l:?}");
    a.render();
    a.tap(Key::Hash);
    assert_eq!(a.lines().len(), 1);
    a.tap(Key::Star);
    assert!(!a.app.signals_morse());
    a.tap(Key::Star);
    a.tap(Key::Exit);
    assert!(!a.app.signals_morse(), "closed: the decoders back");
}

#[test]
fn digital_text_on_fm_vfos_and_channels_follows_the_slot_and_tuning() {
    use ferrite_core::decoders::HfDigital::{Psk31, Rtty};
    use ferrite_core::freq::mhz;

    let mut a = S::opened();
    let mut fb = a.render();
    assert_eq!(a.app.slot_digital_config(), None);
    a.app.set_vfo(0, mhz(50));
    a.app.slots[0].cfg.mode = 0; // wide FM
    a.tap(Key::Digit(5));
    assert_eq!(a.app.slot_digital_config(), Some((Rtty, 0, mhz(50), false)));
    a.draw(&mut fb);
    for &byte in b"CQ\r\nTEST" {
        a.app.slot_decoded_byte(byte);
    }
    assert_eq!(a.lines(), ["signals page=digital mode=RTTY reverse=0 enabled=1", "text \"CQ\"", "text \"TEST\""]);
    a.draw(&mut fb);
    a.app.redraw_all();
    assert!(fb.px == a.render().px);
    a.tap(Key::Star);
    assert_eq!(a.app.slot_digital_config(), Some((Rtty, 0, mhz(50), true)));
    assert_eq!(a.lines().len(), 1);
    a.app.slot_decoded_byte(b'R');
    a.tap(Key::Hash);
    assert_eq!(a.lines().len(), 1);
    a.tap(Key::Digit(5));
    a.app.set_vfo(0, mhz(145));
    a.app.slots[0].cfg.mode = 1; // narrow FM
    assert_eq!(a.app.slot_digital_config(), Some((Psk31, 0, mhz(145), false)));
    a.app.slot_decoded_byte(b'A');
    a.app.slots[0].clar = 3;
    a.level(50, -105);
    assert_eq!(a.app.slot_digital_config(), Some((Psk31, 0, mhz(145) + 30, false)));
    a.app.slots[0].clar = 0;
    a.level(50, -105);
    assert_eq!(a.lines().len(), 1);
    let slot = &mut a.app.slots[1];
    slot.ch = Some(crate::chan::channel(1, 0, mhz(433), "UHF test", crate::slot::DEFAULT_CFG));
    slot.vfo_mode = false;
    a.app.active = 1;
    a.level(50, -105);
    assert_eq!(a.app.slot_digital_config(), Some((Psk31, 1, mhz(433), false)));
    assert_eq!(a.lines().len(), 1);
    a.app.slot_decoded_byte(b'B');
    a.draw(&mut fb);
    a.app.redraw_all();
    assert!(fb.px == a.render().px);
    assert_eq!(a.lines()[1], "text \"B\"");
    #[cfg(feature = "dv-metadata")]
    { a.tap(Key::Digit(5)); a.tap(Key::Digit(5)); }
    a.tap(Key::Digit(5));
    assert_eq!(a.app.slot_digital_config(), None);
    assert!(a.lines()[0].starts_with("signals page=levels "));
    a.tap(Key::Digit(5));
    a.tap(Key::Exit);
    assert_eq!(a.app.slot_digital_config(), None);
    assert!(a.pulse_command().is_none(), "no transmitter or pulse command");
}

#[test]
fn digital_text_rejects_other_demodulators_and_a_disabled_slot() {
    let mut a = S::opened();
    a.app.set_vfo(0, ferrite_core::freq::mhz(145));
    a.tap(Key::Digit(5));
    for mode in [2, crate::slot::NAM, crate::slot::WFM] {
        a.app.slots[0].cfg.mode = mode;
        assert_eq!(a.app.slot_digital_config(), None);
        a.app.slot_decoded_byte(b'?');
        assert_eq!(a.lines(), ["signals page=digital mode=RTTY reverse=0 enabled=0"]);
        a.render();
    }
    a.app.slots[0].cfg.mode = 1;
    a.app.off |= 1;
    assert_eq!(a.app.slot_digital_config(), None);
    a.app.off = 0;
    a.app.radio.keyed = Some(0);
    assert_eq!(a.app.slot_digital_config(), None);
}

#[cfg(feature = "dv-metadata")]
fn checked_test_header() -> ferrite_core::digital::Metadata {
    use ferrite_core::digital::{DstarHeader, Metadata};
    Metadata::Dstar(DstarHeader { source: *b"N0TEST  ", destination: *b"CQCQCQ  ", rpt1: *b"TEST   B", rpt2: *b"TEST   G",
        flags: [0; 3], suffix: *b"DEMO", corrected_bits: 0, inverted: false })
}

#[cfg(feature = "dv-metadata")]
#[test]
fn digital_metadata_selection_records_whole_headers_and_restores_route() {
    use ferrite_core::audioout::slot_source;
    use ferrite_core::decoders::HfDigital;
    let mut a = S::opened();
    a.app.set.aprs_mode = false;
    a.app.set.tracker = false;
    a.app.set.pocsag_on = false;
    a.app.set_vfo(0, ferrite_core::freq::mhz(145));
    a.app.slots[0].cfg.mode = 1;
    while a.app.pop_cmd().is_some() {}
    for _ in 0..3 { a.tap(Key::Digit(5)); }
    assert_eq!(a.app.slot_digital_config().map(|c| c.0), Some(HfDigital::Dstar));
    let cmds: Vec<_> = core::iter::from_fn(|| a.app.pop_cmd()).collect();
    assert!(cmds.contains(&RadioCmd::DigitalRx { source: slot_source(0, ferrite_core::freq::mhz(145)), mode: ferrite_core::digital::RxMode::Dstar }));
    assert!(!cmds.iter().any(|c| matches!(c, RadioCmd::Transmit { .. } | RadioCmd::TransmitData { .. })));
    a.app.slot_decoded_byte(b'!');
    assert_eq!(a.lines().len(), 1, "byte events cannot fabricate a metadata record");
    a.app.slot_decoded_metadata(checked_test_header());
    assert_eq!(&a.lines()[1..], ["text \"SRC N0TEST  /DEMO\"", "text \"DST CQCQCQ  \"", "text \"R1 TEST   B\"", "text \"R2 TEST   G\""]);
    let mut fb = a.render();
    let ferrite_core::digital::Metadata::Dstar(mut header) = checked_test_header() else { unreachable!() };
    header.source = [0, 10, 13, 27, 255, b'A', b'B', b'C'];
    a.app.slot_decoded_metadata(ferrite_core::digital::Metadata::Dstar(header));
    assert_eq!(a.lines()[1], "text \"SRC ?????ABC/DEMO\"");
    a.draw(&mut fb);
    a.app.redraw_all();
    assert!(fb.px == a.render().px);
    a.app.set_vfo(0, ferrite_core::freq::mhz(146));
    a.level(50, -105);
    assert_eq!(a.lines().len(), 1, "retuning removes the old station");
    a.tap(Key::Digit(5));
    assert_eq!(a.app.slot_digital_config().map(|c| c.0), Some(HfDigital::C4fm));
    a.app.slot_decoded_metadata(checked_test_header());
    assert_eq!(a.lines().len(), 1, "a late D-STAR event cannot appear as C4FM");
    a.app.slot_decoded_metadata(ferrite_core::digital::Metadata::C4fm(ferrite_core::digital::C4fmHeader {
        raw: [0x40, 0x13, 0x02, 0], frame_type: 1, data_type: 2, frame_number: 2, frame_total: 3,
        block_number: 0, block_total: 0, callsign_type: 0, call_mode: 0, narrow: false, routing: 0,
        internet: false, squelch_enabled: true, squelch_code: 0, inverted: false, sync_errors: 0,
        convolution_cost: 0, golay_corrected: 0,
    }));
    assert_eq!(&a.lines()[1..], ["text \"FICH 40130200\"", "text \"FI 1 DT 2 CM 0\"", "text \"FN 2/3 BN 0/0\"", "text \"SQL 0\""]);
    a.render();
    a.tap(Key::Exit);
    let cmds: Vec<_> = core::iter::from_fn(|| a.app.pop_cmd()).collect();
    assert!(cmds.contains(&RadioCmd::DigitalRx { source: 0, mode: ferrite_core::digital::RxMode::Dstar }), "leaving restores the receive route");
    assert!(!a.app.set.aprs_mode && !a.app.set.tracker);
    assert!(!cmds.iter().any(|c| matches!(c, RadioCmd::Transmit { .. } | RadioCmd::TransmitData { .. })));
}

#[cfg(feature = "dv-metadata")]
#[test]
fn digital_metadata_rejects_background_transmit_modes_and_non_fm() {
    let mut a = S::opened();
    a.app.set.aprs_mode = false;
    a.app.set.tracker = false;
    a.app.set.pocsag_on = false;
    a.app.set_vfo(0, ferrite_core::freq::mhz(145));
    a.app.slots[0].cfg.mode = 1;
    for _ in 0..3 { a.tap(Key::Digit(5)); }
    assert!(a.app.slot_digital_config().is_some());
    for setting in 0..3 {
        a.app.set.aprs_mode = setting == 0;
        a.app.set.tracker = setting == 1;
        a.app.set.pocsag_on = setting == 2;
        a.level(50, -105);
        assert_eq!(a.app.slot_digital_config(), None);
        a.app.slot_decoded_metadata(checked_test_header());
        assert_eq!(a.lines().len(), 1);
    }
    a.app.set.pocsag_on = false;
    for mode in [2, crate::slot::NAM, crate::slot::WFM] {
        a.app.slots[0].cfg.mode = mode;
        assert_eq!(a.app.slot_digital_config(), None);
    }
    a.app.slots[0].cfg.mode = 1;
    a.app.radio.data_keyed = true;
    assert_eq!(a.app.slot_digital_config(), None);
}

#[cfg(feature = "dstar-data")]
#[test]
fn dstar_station_shows_callsigns_text_checked_position_and_range() {
    use ferrite_core::digital::{DstarCall, Metadata};
    let mut a = S::opened();
    a.app.set.aprs_mode = false;
    a.app.set.tracker = false;
    a.app.set.pocsag_on = false;
    a.app.set_vfo(0, ferrite_core::freq::mhz(145));
    a.app.slots[0].cfg.mode = 1;
    for _ in 0..3 { a.tap(Key::Digit(5)); }
    let mut fb = a.render();
    let mut call = DstarCall { source: [0; 8], destination: [0; 8], message: [0; 20], position: None };
    a.app.slot_decoded_metadata(Metadata::DstarCall(call));
    assert_eq!(&a.lines()[1..], ["text \"... > ...\"", "text \"Waiting for text\""]);
    a.draw(&mut fb);
    call.source = *b"N0TEST  ";
    call.destination = *b"CQCQCQ  ";
    call.message = *b"D-STAR data demo    ";
    call.position = Some((52_000_000, 0));
    a.app.slot_decoded_from(Metadata::DstarCall(call), Some(crate::data::Pos { lat: 510_000_000, lon: 0 }));
    assert_eq!(&a.lines()[1..], ["text \"N0TEST > CQCQCQ\"", "text \"D-STAR data demo\"", "text \"52.000N 0.000E JO02aa\"", "text \"111 km N 0 deg\""]);
    a.draw(&mut fb);
    call.source = [b'N', 27, b'0', 0, 255, b'\n', b'W', b'W'];
    call.destination = *b"WWWWWWWW";
    call.message = *b"WWWWWWWWWWWWWWWWWWWW";
    call.message[1] = b'\n';
    call.message[2] = 27;
    call.position = Some((-89_999_833, -179_999_833));
    a.app.slot_decoded_from(Metadata::DstarCall(call), Some(crate::data::Pos { lat: 899_000_000, lon: 1_799_000_000 }));
    assert_eq!(&a.lines()[1..4], ["text \"N?0???WW > WWWWWWWW\"", "text \"W??WWWWWWWWWWWWWWWWW\"", "text \"89.999S 179.999W AA00aa\""]);
    assert_eq!(a.lines().len(), 5, "exactly four data rows");
    a.draw(&mut fb);
    a.app.redraw_all();
    assert!(fb.px == a.render().px, "incremental redraw clears old data");
    call.position = Some((i32::MAX, i32::MIN));
    a.app.slot_decoded_metadata(Metadata::DstarCall(call));
    assert_eq!(a.lines().len(), 3, "invalid coordinates cannot overflow or reach the display");
    call = DstarCall { source: *b"N0NEXT  ", destination: *b"CQCQCQ  ", message: [0; 20], position: None };
    a.app.slot_decoded_metadata(Metadata::DstarCall(call));
    assert_eq!(&a.lines()[1..], ["text \"N0NEXT > CQCQCQ\"", "text \"Waiting for text\""]);
    a.app.set_vfo(0, ferrite_core::freq::mhz(146));
    a.level(50, -105);
    assert_eq!(a.lines().len(), 1, "retuning clears the station snapshot");
    a.tap(Key::Digit(5));
    a.app.slot_decoded_metadata(Metadata::DstarCall(call));
    assert_eq!(a.lines().len(), 1, "D-STAR cannot update the C4FM page");
    let commands: Vec<_> = core::iter::from_fn(|| a.app.pop_cmd()).collect();
    assert!(!commands.iter().any(|c| matches!(c, RadioCmd::Transmit { .. } | RadioCmd::TransmitData { .. })));
}

#[cfg(feature = "c4fm-data")]
#[test]
fn c4fm_station_shows_callsigns_then_path_position_and_range() {
    use ferrite_core::digital::{C4fmCall, Metadata};
    let mut a = S::opened();
    a.app.set.aprs_mode = false;
    a.app.set.tracker = false;
    a.app.set.pocsag_on = false;
    a.app.set_vfo(0, ferrite_core::freq::mhz(433));
    a.app.slots[0].cfg.mode = 1;
    for _ in 0..4 { a.tap(Key::Digit(5)); }
    assert_eq!(a.app.slot_digital_config().map(|c| c.0), Some(ferrite_core::decoders::HfDigital::C4fm));
    a.render();
    // the first frame of a transmission joined part way: its mode, and nothing invented for the rest
    let mut call = C4fmCall { data_type: 2, ..C4fmCall::NONE };
    a.app.slot_decoded_metadata(Metadata::C4fmCall(call));
    assert_eq!(&a.lines()[1..], ["text \"... > ...\"", "text \"DN\""]);
    call.destination = *b"*****A1b2C";
    call.source = *b"N0TEST    ";
    call.downlink = *b"          ";
    a.app.slot_decoded_metadata(Metadata::C4fmCall(call));
    assert_eq!(&a.lines()[1..], ["text \"N0TEST > ALL\"", "text \"DN\""]);
    call.destination = *b"N0CALL-123";
    call.downlink = *b"N0RPT     ";
    call.position = Some((-33_005_000, -70_050_500));
    a.app.slot_decoded_metadata(Metadata::C4fmCall(call));
    assert_eq!(&a.lines()[1..], ["text \"N0TEST > N0CALL-123\"", "text \"DN via N0RPT\"", "text \"33.005S 70.050W FF46xx\""]);
    a.render();
    // with this radio's own position: one degree of latitude due north of it
    call.position = Some((52_000_000, 0));
    call.data_type = 3;
    a.app.slot_decoded_from(Metadata::C4fmCall(call), Some(crate::data::Pos { lat: 510_000_000, lon: 0 }));
    assert_eq!(&a.lines()[1..], ["text \"N0TEST > N0CALL-123\"", "text \"VW via N0RPT\"", "text \"52.000N 0.000E JO02aa\"", "text \"111 km N 0 deg\""]);
    a.render();
    // the widest a station can be, and bytes that are no text
    call.source = [b'N', 27, b'0', 0, 255, b'\n', b'W', b'W', b'W', b'W'];
    call.destination = *b"WWWWWWWWWW";
    call.downlink = *b"WWWWWWWWWW";
    call.position = Some((-89_999_833, -179_999_833));
    a.app.slot_decoded_from(Metadata::C4fmCall(call), Some(crate::data::Pos { lat: 899_000_000, lon: 1_799_000_000 }));
    let lines = a.lines();
    assert_eq!(&lines[1..4], ["text \"N?0???WWWW > WWWWWWWWWW\"", "text \"VW via WWWWWWWWWW\"", "text \"89.999S 179.999W AA00aa\""]);
    assert_eq!(lines.len(), 5, "four rows and no more: {lines:?}");
    a.render();
    // another mode's page never shows it
    a.tap(Key::Digit(5));
    a.app.slot_decoded_metadata(Metadata::C4fmCall(call));
    assert_eq!(a.lines().len(), 1);
}

#[test]
fn pulse_page_measures_one_frequency_and_rejects_stale_results() {
    let mut a = S::opened();
    a.tap(Key::Menu);
    assert!(a.app.signals_pulses() && !a.app.signals_morse());
    let (slot, freq, run) = a.pulse_command().unwrap();
    assert_eq!((slot, freq), (0, a.app.tuned_freq(0)));
    assert_eq!(a.lines(), ["signals page=pulses ready=0 sample_us=1000 min_us=3000"]);
    let mut fb = a.render();
    let report = Summary { pulses: 8, on_us: [19_000, 49_500], gap_us: [29_000, 0], other: 0, pattern: Pattern::Width };
    a.app.pulse_result(run, true, Some(report));
    a.draw(&mut fb);
    assert_eq!(a.lines(), [
        "signals page=pulses ready=1 sample_us=1000 min_us=3000",
        "pulses n=8 other=0 on_us=19000,49500 gap_us=29000,0",
        "pattern=Variable width",
    ]);
    a.app.redraw_all();
    assert!(a.render().px == fb.px, "incremental pulse results match a fresh render");
    a.tap(Key::Hash);
    let (_, same, cleared) = a.pulse_command().unwrap();
    assert_ne!(run, cleared);
    assert_eq!(same, freq);
    a.app.pulse_result(run, true, Some(report));
    assert_eq!(a.lines().len(), 1);

    a.app.set_vfo(0, freq + 2_500);
    a.level(200, -105);
    let (_, retuned, next) = a.pulse_command().unwrap();
    assert_eq!(retuned, freq + 2_500);
    assert_ne!(next, cleared);
    a.tap(Key::Menu);
    assert_eq!(a.pulse_command().unwrap().1, 0);
    assert!(!a.app.signals_pulses());
    a.tap(Key::Star);
    assert!(a.app.signals_morse());
}

/// DISP-31: what is drawn bit by bit is what a whole redraw gives, through bursts, empty lists, the scroll and both pages.
#[test]
fn drawn_as_it_goes_is_the_same_as_afresh() {
    let mut a = S::opened();
    let mut fb = FrameBuffer::new();
    a.draw(&mut fb);
    let mut seed = 7u32;
    for step in 0..400 {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        match seed >> 29 {
            0 => a.level(300, -75 + (seed >> 8 & 15) as i16),
            1 => a.level(50, -90),
            2 if step % 7 == 0 => a.tap(Key::Star),
            3 => {
                a.app.knob(if seed & 1 == 0 { 1 } else { -1 }, a.t, &a.s);
                a.level(50, -105);
            }
            4 if step % 31 == 0 => a.tap(Key::Hash),
            5 if step % 13 == 0 => a.level(700, -121),
            _ => a.level(600, -105),
        }
        a.draw(&mut fb);
        if step % 10 == 0 {
            // the fresh one drawn over the same state
            a.app.redraw_all();
            let fresh = a.render();
            assert!(fb.px == fresh.px, "step {step}: {:?}", a.lines());
            fb = fresh;
        }
    }
    assert!(a.app.signals.as_ref().unwrap().bursts.count > 3);
}

/// The trace after a gap in drawing (a dark screen) of any length, and after another frequency starts it again.
#[test]
fn the_trace_is_right_after_a_gap_and_a_retune() {
    let mut a = S::opened();
    let mut fb = FrameBuffer::new();
    let same = |a: &mut S, fb: &mut FrameBuffer, what: &str| {
        a.draw(fb);
        a.app.redraw_all();
        let fresh = a.render();
        assert!(fb.px == fresh.px, "{what}");
        *fb = fresh;
    };
    for ms in [250, 14_750, 15_000, 15_250, 30_000, 70_000] {
        a.level(5_000, -105);
        a.draw(&mut fb);
        for k in 0..ms / 250 {
            a.level(250, -100 + (k % 40) as i16);
        }
        same(&mut a, &mut fb, &std::format!("after {ms} ms undrawn"));
    }
    for k in 0..8 {
        a.level(3_000 + 250 * k, -60);
        a.draw(&mut fb);
        a.app.slots[0].vfo_mode = true;
        a.app.slots[0].vfo += 2_500;
        a.level(50, -105);
        same(&mut a, &mut fb, &std::format!("retuned {k}"));
    }
    a.level(6_000, -60);
    a.draw(&mut fb);
    a.tap(Key::Exit);
    a.app.open(Dest::Signals);
    a.level(50, -105);
    a.draw(&mut fb);
    same(&mut a, &mut fb, "left and opened again");
}

/// Every width the rows can hold stays in its place (the clip check panics on a cut).
#[test]
fn the_longest_texts_fit() {
    let mut a = S::opened();
    let mut o = Over { text: [b'W'; ferrite_core::morse::TEXT], len: ferrite_core::morse::TEXT as u8, wpm: 60, hz: 1200 };
    a.app.morse_heard(&o);
    o.text = [b'E'; ferrite_core::morse::TEXT];
    a.app.morse_heard(&o);
    a.level(130_000, -60);
    a.level(3_600_000, -105);
    a.render();
    a.tap(Key::Star);
    a.render();
}

#[cfg(feature = "dv-metadata")]
#[test]
fn digital_route_mode_changes_at_the_same_frequency_are_not_deduplicated() {
    use ferrite_core::{audioout::slot_source, digital::RxMode};
    let mut a = S::opened();
    a.app.set.aprs_mode = false;
    a.app.set.tracker = false;
    a.app.set.pocsag_on = false;
    a.app.set_vfo(0, ferrite_core::freq::mhz(145));
    a.app.slots[0].cfg.mode = 1;
    for _ in 0..3 { a.tap(Key::Digit(5)); }
    while a.app.pop_cmd().is_some() {}
    let source = slot_source(0, ferrite_core::freq::mhz(145));
    a.tap(Key::Digit(5));
    let commands: Vec<_> = core::iter::from_fn(|| a.app.pop_cmd()).collect();
    assert!(commands.contains(&RadioCmd::DigitalRx { source, mode: RxMode::C4fm }));
    a.level(200, -105);
    assert!(!core::iter::from_fn(|| a.app.pop_cmd()).any(|c| matches!(c, RadioCmd::DigitalRx { .. })));
    a.tap(Key::Digit(5));
    let commands: Vec<_> = core::iter::from_fn(|| a.app.pop_cmd()).collect();
    assert!(commands.contains(&RadioCmd::DigitalRx { source: 0, mode: RxMode::Dstar }));
    for _ in 0..3 { a.tap(Key::Digit(5)); }
    let commands: Vec<_> = core::iter::from_fn(|| a.app.pop_cmd()).collect();
    assert!(commands.contains(&RadioCmd::DigitalRx { source, mode: RxMode::Dstar }));
}

#[cfg(all(feature = "c4fm-speech", feature = "rx-audio-probe"))]
#[test]
fn voice_af_command_is_bounded_source_bound_and_query_is_read_only() {
    use crate::term::cmd::{self, Done};
    use ferrite_core::{audioout::slot_source, digital::af};
    let mut a = S::opened();
    let dev = Device::default();
    while a.app.pop_cmd().is_some() {}
    assert!(cmd::run(&mut a.app, &a.s, &dev, b"voice-test af 12", false).is_err());
    a.app.set.aprs_mode = false;
    a.app.set.tracker = false;
    a.app.set.pocsag_on = false;
    a.app.set_vfo(0, ferrite_core::freq::mhz(145));
    a.app.slots[0].cfg.mode = 1;
    for _ in 0..4 { a.tap(Key::Digit(5)); }
    while a.app.pop_cmd().is_some() {}
    for bad in ["voice-test af -1", "voice-test af 16", "voice-test af 256", "voice-test af 1.0", "voice-test af 12 extra"] {
        assert!(cmd::writes(bad.as_bytes()));
        assert!(cmd::run(&mut a.app, &a.s, &dev, bad.as_bytes(), false).is_err());
        assert!(a.app.pop_cmd().is_none());
    }
    af::session(false);
    assert!(!cmd::writes(b"voice-test af"));
    assert!(cmd::run(&mut a.app, &a.s, &dev, b"voice-test af", false).is_err());
    for level in 0..=15u8 {
        assert!(af::choose(level)); // Radio-owner observation supplied to the UI test.
        assert!(matches!(cmd::run(&mut a.app, &a.s, &dev, b"voice-test af", false), Ok(Done::Said(_))));
        assert!(a.app.pop_cmd().is_none());
        let line = std::format!("voice-test af {level}");
        assert!(cmd::run(&mut a.app, &a.s, &dev, line.as_bytes(), false).is_ok());
        assert_eq!(a.app.pop_cmd(), Some(RadioCmd::C4fmAf { source: slot_source(0, ferrite_core::freq::mhz(145)), level }));
        assert_eq!(af::chosen(), Some(level));
    }
    a.app.radio.keyed = Some(0);
    assert!(cmd::run(&mut a.app, &a.s, &dev, b"voice-test af 12", false).is_err());
    a.app.radio.keyed = None;
    a.app.slots[0].cfg.mode = 2;
    assert!(cmd::run(&mut a.app, &a.s, &dev, b"voice-test af 12", false).is_err());
    assert!(a.app.pop_cmd().is_none());
    af::session(false);
}
