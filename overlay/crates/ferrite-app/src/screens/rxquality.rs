//! Passive reception diagnostics. Counts describe stages and queues, never BER or validated messages.
//! MENU restarts only the display's global ADC interval; no receiver state or hardware total is reset.

use super::{Cx, Hints, View};
use crate::chan::ChannelStore;
use crate::keys::{KeyEvent, Press};
use crate::{App, Screen};
use ferrite_core::keys::Key;
use ferrite_core::msg::{Device, LiveAll};
use ferrite_ui::panel::Panel;
use ferrite_ui::text::Buf;
use ufmt::uwrite;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct RxQuality {
    page: u8,
    baseline: Option<Baseline>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Baseline { at: u32, rails: u32, lost: u32 }

impl Baseline {
    fn new(now: u32, dev: &Device) -> Self {
        Self { at: now, rails: dev.audio[3], lost: dev.decode[9] }
    }

    /// u32 counters and uptime wrap normally. A backward jump/reset is unknown, not a huge loss.
    /// Differences spanning half the counter range are deliberately ambiguous.
    fn delta(self, now: u32, dev: &Device) -> Option<(u32, u32, u32)> {
        if !dev.pager_audio.available { return None; }
        let d = (now.wrapping_sub(self.at), dev.audio[3].wrapping_sub(self.rails), dev.decode[9].wrapping_sub(self.lost));
        (d.0 < 0x8000_0000 && d.1 < 0x8000_0000 && d.2 < 0x8000_0000).then_some(d)
    }
}

/// Separate screen: Signals relinquishes its watch pause normally on the next App tick.
pub fn open() -> Screen { Screen::RxQuality(RxQuality::default()) }

fn number(b: &mut Buf<32>, value: u32, available: bool) {
    if available { let _ = uwrite!(b, "{}", value); } else { b.set(b"-- unavailable"); }
}

fn frequency(b: &mut Buf<32>, freq: u32, available: bool) {
    if !available || freq == 0 { b.set(b"-- no route"); return; }
    let mut text = [0; 20];
    let n = ferrite_core::freq::format(freq, &mut text);
    b.set(&text[..n]);
}

impl RxQuality {
    pub(crate) fn row(self, i: usize, now: u32, live: &LiveAll, dev: &Device, b: &mut Buf<32>) -> &'static [u8] {
        b.clear();
        let a = &dev.pager_audio;
        let p = &live.pager;
        if i == 0 {
            let _ = uwrite!(b, "Boot {} s", now / 1000);
            return match self.page { 1 => b"Pager FIFO", 2 => b"Pager ADC", _ => b"Global ADC" };
        }
        match (self.page, i) {
            (0, 1) => { b.set(if !a.available { b"Unavailable" } else if a.capture_on { b"Capturing" } else { b"Inactive" }); b"Capture" }
            (0, 2) => { number(b, dev.audio[3], a.available); b"Rails total" }
            (0, 3) => { number(b, dev.decode[9], a.available); b"Lost halves" }
            (0, 4) => {
                if a.available && a.capture_on { let _ = uwrite!(b, "{} / 32767", dev.audio[4]); }
                else { b.set(b"-- inactive"); }
                b"Last peak"
            }
            (0, 5) => {
                if a.available && a.stream_on { let _ = uwrite!(b, "{}.{} x", dev.audio[5] / 256, dev.audio[5] % 256 * 10 / 256); }
                else { b.set(b"-- no stream"); }
                b"Stream gain"
            }
            (0, 6) => { number(b, dev.audio[1], a.available); b"Stream drops"
            }
            (0, 7..=9) => {
                if let Some((ms, rails, lost)) = self.baseline.and_then(|v| v.delta(now, dev)) {
                    number(b, match i { 7 => ms / 1000, 8 => rails, _ => lost }, true);
                } else { b.set(b"-- reset/unknown"); }
                match i { 7 => b"Window sec", 8 => b"Window rails +", _ => b"Window lost +" }
            }
            (0, _) => { b.set(b"All ADC users"); b"Scope" }
            (1, 1) => { b.set(if !p.available { b"Unavailable" } else if p.armed { b"Armed" } else { b"Paused/off" }); b"FIFO receiver" }
            (1, 2) => { frequency(b, p.freq, p.available); b"C MHz" }
            (1, 3) => { number(b, p.syncs, p.available); b"Syncs total" }
            (1, 4) => { number(b, p.words, p.available); b"16-bit words" }
            (1, 5) => { number(b, p.queued, p.available); b"Queued cand." }
            (1, 6) => { number(b, p.dropped, p.available); b"Queue drops" }
            (1, 7) => { number(b, p.interrupted, p.available); b"Interrupted" }
            (1, 8) => { b.set(b"All C tunings"); b"Boot totals" }
            (1, 9) => { b.set(b"Not a message"); b"Sync" }
            (1, _) => { b.set(b"Not inbox count"); b"Queue" }
            (2, 1) => { b.set(if !a.available { b"Unavailable" } else if a.freq != 0 && a.capture_on { b"Present" } else { b"Paused/off" }); b"ADC route" }
            (2, 2) => { frequency(b, a.freq, a.available); b"Route MHz" }
            (2, 3) => { number(b, a.headers, a.available); b"Headers total" }
            (2, 4) => { number(b, a.queued, a.available); b"Queued cand." }
            (2, 5) => { number(b, a.dropped, a.available); b"Queue drops" }
            (2, 6) => { number(b, a.blocks, a.available); b"Fed halves" }
            (2, 7) => { number(b, a.skipped, a.available); b"Skipped halves" }
            (2, 8) => { number(b, a.restarts, a.available); b"Restarts" }
            (2, 9) => { b.set(b"All pager routes"); b"Boot totals" }
            _ => { b.set(b"Not a message"); b"Header" }
        }
    }
}

impl View for RxQuality {
    fn name(self) -> &'static str { "RX quality" }

    fn key(self, app: &mut App, e: KeyEvent, _store: &impl ChannelStore) {
        if e.press != Press::Short { return; }
        match e.key {
            Key::Exit => app.back(),
            Key::Up | Key::Digit(1) => app.screen = Screen::RxQuality(Self { page: (self.page + 2) % 3, ..self }),
            Key::Down | Key::Digit(3) => app.screen = Screen::RxQuality(Self { page: (self.page + 1) % 3, ..self }),
            Key::Menu => app.screen = Screen::RxQuality(Self { baseline: None, ..self }),
            _ => {}
        }
    }

    fn knob(self, app: &mut App, d: i32, _store: &impl ChannelStore) {
        app.screen = Screen::RxQuality(Self { page: (self.page as i32 + d).rem_euclid(3) as u8, ..self });
    }

    fn render(mut self, app: &mut App, lcd: &mut impl Panel, cx: &Cx<impl ChannelStore>) {
        if self.baseline.is_none() && cx.dev.pager_audio.available {
            self.baseline = Some(Baseline::new(app.now, cx.dev));
            app.screen = Screen::RxQuality(self);
        }
        app.page(lcd, (b"rx-quality", self.page));
        let mut text = Buf::<32>::new();
        for i in 0..11 {
            let name = self.row(i, app.now, cx.live, cx.dev, &mut text);
            app.row1(lcd, i, name, text.as_bytes(), false, false, false);
        }
    }

    fn hints(self, _app: &App) -> Hints { Hints::new(&[("1/3", "Page"), ("OK", "Window"), ("BACK", "Back")]) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chan::Table;
    use ferrite_ui::fb::FrameBuffer;

    fn device() -> Device {
        let mut d = Device::default();
        d.pager_audio.available = true;
        d
    }

    #[test]
    fn delta_wrap_reset_and_unavailable_are_distinct() {
        let mut d = device();
        d.audio[3] = u32::MAX - 1;
        d.decode[9] = u32::MAX;
        let b = Baseline::new(u32::MAX - 999, &d);
        d.audio[3] = 3;
        d.decode[9] = 1;
        assert_eq!(b.delta(1000, &d), Some((2000, 5, 2)));
        let reset = Baseline { at: 10_000, rails: 100, lost: 20 };
        assert_eq!(reset.delta(100, &d), None);
        assert_eq!(reset.delta(11_000, &d), None);
        d.pager_audio.available = false;
        assert_eq!(b.delta(1000, &d), None);
    }

    #[test]
    fn inactive_or_unknown_is_not_a_live_zero_or_validated_page_count() {
        let mut d = device();
        d.audio[4] = 32_767;
        d.pager_audio.headers = 5;
        let mut text = Buf::new();
        let mut screen = RxQuality::default();
        let live = LiveAll::default();
        screen.row(4, 5000, &live, &d, &mut text);
        assert_eq!(text.as_bytes(), b"-- inactive");
        screen.row(5, 5000, &live, &d, &mut text);
        assert_eq!(text.as_bytes(), b"-- no stream");
        screen.page = 2;
        screen.row(3, 5000, &live, &d, &mut text);
        assert_eq!(text.as_bytes(), b"5");
        screen.row(4, 5000, &live, &d, &mut text);
        assert_eq!(text.as_bytes(), b"0", "headers must not manufacture a queued candidate");
        screen.page = 1;
        screen.row(3, 5000, &live, &d, &mut text);
        assert_eq!(text.as_bytes(), b"-- unavailable");
    }

    #[test]
    fn quality_ui_bounds_controls_and_local_window_do_not_mutate_radio() {
        let store = Table { zones: &[], channels: &[] };
        let mut app = App::new(crate::tests::set(), crate::tests::alert());
        while app.pop_cmd().is_some() {}
        let saved_settings = *app.set;
        let saved_slots = app.slots.each_ref().map(|s| s.cfg);
        let saved_watch = app.watch;
        let mut dev = device();
        dev.audio = [100, 2, 3, 7, 32000, 256];
        dev.decode[9] = 4;
        dev.pager_audio.capture_on = true;
        dev.pager_audio.stream_on = true;
        dev.pager_audio.freq = 15_332_500;
        dev.pager_audio.baud = 1600;
        dev.pager_audio.headers = u32::MAX;
        let mut live = LiveAll::default();
        live.pager.available = true;
        live.pager.freq = 15_332_500;
        live.pager.baud = 1200;
        live.pager.words = u32::MAX;
        let (original_dev, original_live) = (dev, live);
        let mut fb = FrameBuffer::new();
        app.screen = open();
        for page in 0..3 {
            let Screen::RxQuality(screen) = app.screen else { panic!("quality page") };
            assert_eq!(screen.page, page);
            ferrite_ui::clipcheck::start();
            app.render(&mut fb, &live, &dev, &store);
            let clips = ferrite_ui::clipcheck::take();
            ferrite_ui::clipcheck::stop();
            assert!(clips.is_empty(), "{}", ferrite_ui::clipcheck::report(&clips));
            if let Ok(prefix) = std::env::var("RT950_RXQUALITY_PREVIEW") {
                fb.write_ppm(std::path::Path::new(&std::format!("{prefix}-{page}.ppm"))).unwrap();
            }
            let Screen::RxQuality(screen) = app.screen else { unreachable!() };
            screen.key(&mut app, KeyEvent { key: Key::Menu, press: Press::Short }, &store);
            let Screen::RxQuality(reset) = app.screen else { unreachable!() };
            assert!(reset.baseline.is_none());
            reset.key(&mut app, KeyEvent { key: Key::Digit(3), press: Press::Short }, &store);
            assert!(app.pop_cmd().is_none());
        }
        assert_eq!((dev, live), (original_dev, original_live));
        assert_eq!(*app.set, saved_settings);
        assert_eq!(app.slots.each_ref().map(|s| s.cfg), saved_slots);
        assert_eq!(app.watch, saved_watch);
        assert!(core::mem::size_of::<RxQuality>() <= 20);
        std::println!("Quality screen {} B; FIFO snapshot {} B; ADC snapshot {} B; Screen {} B", core::mem::size_of::<RxQuality>(), core::mem::size_of::<ferrite_core::msg::PagerFifoLive>(), core::mem::size_of::<ferrite_core::msg::PagerAudioLive>(), core::mem::size_of::<Screen>());
    }
}
