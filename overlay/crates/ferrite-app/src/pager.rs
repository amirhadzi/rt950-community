//! POCSAG and FLEX pagers (0 4 2): when the pager decoder is wanted, and what a
//! decoded page becomes. Shared by the firmware's UI task and the simulators.

use crate::data::{Event, Src};
use crate::App;
use ferrite_core::decoders::Page;
use ferrite_core::msg::LiveAll;
use ferrite_ui::text::Buf;
use ufmt::uwrite;

/// DEC-4.3: how many recent pages are kept to spot one sent again.
pub const SEEN: usize = 16;
/// DEC-4.3: a page the same as one shown this long ago or less is a repeat, in seconds.
pub const REPEAT_S: u16 = 600;

/// Largest numbered two-word FLEX address supported by the decoder.
pub const FLEX_CAPCODE_MAX: u32 = 2_068_480 + 0x8000 + (0x8000 << 15);

/// Both the on-radio editor and the terminal use this range. Zero is every capcode.
pub fn parse_capcode(digits: &[u8], flex: bool) -> Option<u32> {
    let max = if flex { FLEX_CAPCODE_MAX } else { ferrite_core::decoders::CAPCODE_MAX };
    if digits.len() > if flex { 10 } else { 7 } {
        return None;
    }
    let mut n = 0u32;
    for &c in digits {
        if !c.is_ascii_digit() {
            return None;
        }
        n = n.saturating_mul(10).saturating_add(u32::from(c - b'0'));
    }
    (n <= max).then_some(n)
}

/// DEC-4.2: a page with nothing to read: tone only (no text), or text without a single letter or digit (blanks,
/// padding, punctuation alone).
pub fn page_empty(p: &Page) -> bool {
    !p.text().iter().any(|c| c.is_ascii_alphanumeric())
}

/// LP1 lives in the otherwise empty pager name. Write the prefix last so
/// newest-first log readers see the original order. The hash binds parts of
/// this one delivery. It is not an RF integrity claim.
#[inline(never)]
pub fn log_parts(p: &Page, e: &mut Event, room: usize, mut write: impl FnMut(&Event) -> bool) {
    let data = p.text();
    if data.len() < 64 && !p.truncated {
        write(e);
        return;
    }
    let n = data.len().div_ceil(64).max(1);
    let mut tag = *b"LP1:00000000:11.";
    let mut hash = data.iter().fold(0x811c9dc5u32, |v, &c| (v ^ c as u32).wrapping_mul(0x01000193));
    for i in (4..12).rev() {
        tag[i] = b"0123456789ABCDEF"[(hash & 15) as usize];
        hash >>= 4;
    }
    tag[14] = b'0' + n as u8;
    if p.truncated { tag[15] = b'+'; }
    for index in (0..if n <= room { n } else { 1 }).rev() {
        tag[13] = b'1' + index as u8;
        e.name = Buf::from(&tag);
        e.text = Buf::from(&data[index * 64..]);
        e.unread = index == 0;
        if !write(e) { break; }
    }
}

pub fn part_label(e: &Event, dst: &mut [u8; 4]) -> bool {
    if cfg!(all(target_os = "none", feature = "bench")) { return false; }
    let tag = e.name.as_bytes();
    if tag.len() != 16 || !tag.starts_with(b"LP1:") || (tag[14] == b'1' && tag[15] == b'.') {
        return false;
    }
    *dst = [tag[13], b'/', tag[14], if tag[15] == b'+' { b'+' } else { b' ' }];
    true
}

/// Include the tuned frequency and protocol: independent networks can use identical pages.
fn page_hash(p: &Page, freq: ferrite_core::freq::Freq10) -> u32 {
    let mut h = 0x811c_9dc5u32;
    for &b in freq.to_le_bytes().iter().chain(p.capcode.to_le_bytes().iter()).chain(&[p.function, (p.baud == ferrite_core::pagerrx::FLEX) as u8]).chain(p.text()) {
        h = (h ^ b as u32).wrapping_mul(0x0100_0193);
    }
    h | 1
}

impl App {
    /// The pager slot: C in Pager mode (DEC-20; PWR-24: never in Low Power Mode).
    pub fn pager_slot(&self, _live: &LiveAll) -> Option<u8> {
        self.pager_on().then_some(crate::aprs::APRS_SLOT)
    }

    /// Active protocol and speed. FLEX 1600/2 is distinct from both POCSAG baud rates.
    pub fn pager_baud(&self) -> u16 {
        if self.set.pager_flex() { ferrite_core::pagerrx::FLEX } else { ferrite_core::pagerrx::BAUDS[self.set.pocsag_fast as usize & 1] }
    }

    /// Whether slot C owns pager reception.
    pub fn pager_wanted(&self, live: &LiveAll) -> bool {
        self.pager_slot(live).is_some()
    }

    /// A queued receiver result can outlive a retune, a baud change or leaving Pager mode.
    pub fn pager_received(&mut self, freq: ferrite_core::freq::Freq10, p: &Page, live: &LiveAll) -> Option<Event> {
        if freq != self.set.pocsag_freq || p.baud != self.pager_baud() {
            return None;
        }
        self.pager_hit(p, live)
    }

    /// A page the decoder heard: through the capcode filter (0 4 2 3), past the empty pages (DEC-4.2) and the
    /// repeats (DEC-4.3), into the inbox with a toast if Popups is on (DEC-7), and the event log record to keep
    /// (INBOX-6). None when it is dropped.
    pub fn pager_hit(&mut self, p: &Page, live: &LiveAll) -> Option<Event> {
        let slot = self.pager_slot(live)?;
        let flex = p.baud == ferrite_core::pagerrx::FLEX;
        if flex != self.set.pager_flex() {
            return None;
        }
        let cap = self.set.pager_capcode();
        if cap != 0 && p.capcode != cap {
            return None;
        }
        // DEC-4.2: a tone-only or empty page is shown only for the capcode the filter names (a pager's own alert);
        // DEC-20.1: the card counts what was hidden
        if cap == 0 && page_empty(p) || self.page_repeat(p) {
            self.pages_hidden = self.pages_hidden.saturating_add(1);
            return None;
        }
        let s = &self.set;
        let freq = s.pocsag_freq;
        let mut head = Buf::<20>::new();
        let _ = uwrite!(head, "{} {}", if flex { "FLEX" } else { "Pager" }, p.capcode);
        let text: &[u8] = if p.len == 0 { b"(tone only)" } else { p.text() };
        self.notify_decode(head.as_bytes(), text);
        self.pages_unread = self.pages_unread.saturating_add(1); // DEC-22: in the mail badge
        self.pages_boot = self.pages_boot.saturating_add(1); // DEC-20.1: the card's count and newest page
        self.last_page = (p.capcode, self.now);
        let kind = if flex { p.numeric as u16 } else { p.function as u16 };
        Some(Event { src: Src::Pocsag, ago_s: 0, freq, slot, unread: true, id: p.capcode, x: p.baud, y: kind, pos: None, name: Buf::new(), text: Buf::from(text) })
    }

    /// DEC-4.3: whether this page is one shown in the last [`REPEAT_S`] (the same capcode, function and text);
    /// if not, it is noted in place of the oldest.
    fn page_repeat(&mut self, p: &Page) -> bool {
        let (h, now) = (page_hash(p, self.set.pocsag_freq), (self.now / 1000) as u16);
        let (hs, ts) = &mut self.page_seen;
        if hs.iter().zip(ts.iter()).any(|(&x, &t)| x == h && now.wrapping_sub(t) <= REPEAT_S) {
            return true;
        }
        let old = (0..SEEN).max_by_key(|&i| if hs[i] == 0 { u16::MAX } else { now.wrapping_sub(ts[i]) }).unwrap_or(0);
        (hs[old], ts[old]) = (h, now);
        false
    }
}

#[cfg(test)]
mod tests {
    use crate::App;
    use ferrite_core::keys::Key;
    use ferrite_core::decoders::{Page, PAGE_TEXT};
    use ferrite_core::msg::{LiveAll, RadioCmd};

    struct Harness {
        app: App,
    }

    #[test]
    fn lp1_log_order_checksum_single_unread_and_pressure() {
        let mut app = App::new(crate::tests::set(), crate::tests::alert());
        app.set_pager(true);
        let data: [u8; 192] = core::array::from_fn(|i| if i == 63 || i == 64 { b' ' } else { b'A' + (i % 26) as u8 });
        let mut p = page(800, &data);
        let mut e = app.pager_hit(&p, &LiveAll::default()).unwrap();
        let mut count = 0;
        super::log_parts(&p, &mut e, 3, |v| {
            let i = 2 - count;
            let mut expected = *b"LP1:130EE760:13.";
            expected[13] += i as u8;
            assert_eq!(v.name.as_bytes(), &expected);
            assert_eq!(v.text.as_bytes(), &data[i * 64..(i + 1) * 64]);
            assert_eq!(v.unread, i == 0);
            count += 1;
            true
        });
        assert_eq!(count, 3);
        p.truncated = true;
        super::log_parts(&p, &mut e, 2, |v| {
            assert_eq!(v.name.as_bytes(), b"LP1:130EE760:13+");
            assert_eq!(v.text.as_bytes(), &data[..64]);
            count += 1;
            true
        });
        assert_eq!(count, 4);
        assert_eq!(app.pages_unread, 1);
    }

    fn page(capcode: u32, text: &[u8]) -> Page {
        let mut p = Page { capcode, baud: 1200, function: 3, numeric: false, truncated: false, len: text.len() as u8, text: [0; PAGE_TEXT] };
        p.text[..text.len()].copy_from_slice(text);
        p
    }

    /// DEC-20: Decode (0 4 2 2) is Pager mode: slot C on the pager frequency, the decoder there; off puts back
    /// the APRS mode it replaced; none in Low Power Mode.
    #[test]
    fn pager_mode_holds_c() {
        let mut t = Harness { app: App::new(crate::tests::set(), crate::tests::alert()) };
        let live = LiveAll::default();
        assert!(!t.app.pager_wanted(&live), "POCSAG off by default");
        t.app.set_aprs_select(2); // APRS mode On
        t.app.set_pager(true);
        assert_eq!(t.app.aprs_holder(), Some(crate::aprs::Holder::Pager));
        assert_eq!(t.app.set.aprs_select(), 4, "0 5 3 says Pager");
        assert!(!t.app.set.aprs_mode && !t.app.aprs_on(), "APRS off meanwhile");
        assert_eq!(t.app.pager_slot(&live), Some(crate::aprs::APRS_SLOT));
        assert_eq!(t.app.tuned_freq(crate::aprs::APRS_SLOT), 43_998_750, "C on 0 4 2's frequency");
        let x = t.app.toast.expect("a toast");
        assert_eq!((x.head.as_bytes(), x.body.as_bytes()), (&b"Pager on"[..], &b"C on 439.987, APRS off"[..]));
        t.app.set_pager(false);
        assert_eq!(t.app.aprs_holder(), Some(crate::aprs::Holder::Mode), "APRS mode back");
        assert!(!t.app.pager_wanted(&live));
    }

    #[test]
    fn pager_navigation_keeps_key_tones_out_of_the_radio_queue_and_preserves_preference() {
        let store = crate::chan::Table { zones: &[], channels: &[] };
        let key_tone = RadioCmd::Beep { hz: crate::KEY_BEEP_HZ, ms: crate::KEY_BEEP_MS };
        for protocol in [0, 1, 2] { // Both POCSAG rates and FLEX, independent of speaker monitoring.
            for muted in [false, true] {
                for remote in [false, true] {
                    let mut app = App::new(crate::tests::set(), crate::tests::alert());
                    app.set.pocsag_fast = protocol;
                    app.set.key_beep = true;
                    app.set_pager(true);
                    app.mute = if muted { 4 } else { 0 };
                    app.screen = crate::screens::rxquality::open();
                    while app.pop_cmd().is_some() {}
                    let saved = *app.set;
                    let slots = app.slots.each_ref().map(|s| s.cfg);
                    let mut now = 1000;
                    for key in [Key::Down, Key::Digit(3), Key::Menu, Key::Up, Key::Digit(1)] {
                        if remote {
                            app.remote_press(crate::remote::code_of(key).unwrap(), crate::remote::Press::Short,
                                crate::remote::BY_CABLE, now, &store).unwrap();
                        } else {
                            app.key_down(key, now, &store);
                            app.key_up(key, now + 10, &store);
                        }
                        let commands: std::vec::Vec<_> = core::iter::from_fn(|| app.pop_cmd()).collect();
                        assert!(commands.contains(&RadioCmd::Activity), "navigation still reaches the app");
                        assert!(!commands.iter().any(|c| matches!(c, RadioCmd::Beep { .. } | RadioCmd::Pager(_) | RadioCmd::TuneSlot { .. })),
                            "passive page navigation must not request a tone, decoder change or retune");
                        assert!(app.pager_on());
                        now += 100;
                    }
                    assert_eq!(*app.set, saved, "including the saved beep preference");
                    assert_eq!(app.slots.each_ref().map(|s| s.cfg), slots);
                    app.set_pager(false);
                    while app.pop_cmd().is_some() {}
                    app.key_down(Key::Down, now, &store);
                    app.key_up(Key::Down, now + 10, &store);
                    let commands: std::vec::Vec<_> = core::iter::from_fn(|| app.pop_cmd()).collect();
                    assert_eq!(commands.iter().filter(|c| **c == key_tone).count(), 1, "ordinary key tones resume when Pager releases C");
                    assert!(app.set.key_beep);
                    app.set.key_beep = false;
                    app.key_down(Key::Up, now + 100, &store);
                    app.key_up(Key::Up, now + 110, &store);
                    assert!(!core::iter::from_fn(|| app.pop_cmd()).any(|c| c == key_tone), "an explicitly disabled preference stays disabled");
                }
            }
        }
    }

    #[test]
    fn pager_does_not_suppress_alert_refusal_or_transmit_timeout_tones() {
        let mut app = App::new(crate::tests::set(), crate::tests::alert());
        let store = crate::chan::Table { zones: &[], channels: &[] };
        app.set_pager(true);
        app.set.key_beep = true;
        app.set.alert_tones = true;
        while app.pop_cmd().is_some() {}
        app.now = 1000;
        app.screen = crate::Screen::Alert(crate::screens::alert::Alert { silenced: false });
        app.alert_tone();
        assert_eq!(app.pop_cmd(), Some(RadioCmd::Beep { hz: crate::ALERT_HZ, ms: crate::ALERT_MS }));
        app.beep_refused();
        assert_eq!(app.pop_cmd(), Some(RadioCmd::Beep { hz: crate::REFUSED_HZ, ms: crate::REFUSED_MS }));
        app.screen = crate::Screen::Home;
        app.timeout_beep = 1500;
        app.tick(1600, &LiveAll::default(), &store);
        assert!(core::iter::from_fn(|| app.pop_cmd()).any(|c| c == RadioCmd::Beep { hz: crate::ALERT_HZ, ms: crate::ALERT_MS }),
            "the existing post-transmit timeout notification still plays");
        assert!(app.set.key_beep && app.set.alert_tones);
    }

    #[test]
    fn capcode_filter_and_the_record() {
        let mut t = Harness { app: App::new(crate::tests::set(), crate::tests::alert()) };
        t.app.set.pocsag_on = true;
        let mut live = LiveAll::default();
        live.slots[2].freq = 43_998_750;
        let before = (t.app.badge(), t.app.log_unread);
        let e = t.app.pager_hit(&page(1_234_567, b"MEETING MOVED TO 1930"), &live).expect("logged");
        assert_eq!((e.id, e.x, e.y, e.slot, e.freq), (1_234_567, 1200, 3, 2, 43_998_750));
        assert_eq!(e.text.as_bytes(), b"MEETING MOVED TO 1930");
        assert_eq!((t.app.badge(), t.app.log_unread), (before.0 + 1, before.1 + 1), "DEC-22: in the mail badge and the log's count");
        t.app.set.pocsag_cap = 42;
        assert!(t.app.pager_hit(&page(1_234_567, b"NOT FOR US"), &live).is_none(), "filtered");
        assert!(t.app.pager_hit(&page(42, b""), &live).is_some_and(|e| e.text.as_bytes() == b"(tone only)"));
    }

    #[test]
    fn pager_flex_and_pocsag_delivery_on_c() {
        let mut app = App::new(crate::tests::set(), crate::tests::alert());
        let live = LiveAll::default();
        app.set_aprs_select(2);
        app.set_pager(true);
        let freq = app.set.pocsag_freq;
        let mut p = page(1_234_567, b"TEST 42");
        assert!(app.pager_received(freq, &p, &live).is_some());
        assert!(app.pager_received(freq, &p, &live).is_none(), "hardware and audio copies produce one page");
        crate::screens::groups::change(&mut app, &[4, 2, 6], 1);
        assert_eq!(app.pager_baud(), ferrite_core::pagerrx::FLEX);
        assert!(!app.aprs_on());
        assert!(app.pager_received(freq, &p, &live).is_none(), "queued POCSAG after switching");
        p.baud = ferrite_core::pagerrx::FLEX;
        assert!(app.pager_received(freq + 1, &p, &live).is_none(), "queued page after a retune");
        let e = app.pager_received(freq, &p, &live).expect("same text on the FLEX network");
        assert!(e.is_flex_page() && e.unread);
        assert_eq!((e.slot, e.id, e.y, e.text.as_bytes()), (2, p.capcode, 0, &b"TEST 42"[..]));
        assert_eq!(app.toast.unwrap().head.as_bytes(), b"FLEX 1234567");
        app.set.pocsag_cap = super::FLEX_CAPCODE_MAX;
        assert!(app.pager_received(freq, &p, &live).is_none(), "capcode filter");
        p.capcode = super::FLEX_CAPCODE_MAX;
        p.numeric = true;
        assert_eq!(app.pager_received(freq, &p, &live).unwrap().y, 1);
        app.set_pager(false);
        assert!(app.pager_received(freq, &p, &live).is_none());
        assert!(app.aprs_on());
    }

    #[test]
    fn identical_pages_on_different_frequencies_are_independent() {
        let mut app = App::new(crate::tests::set(), crate::tests::alert());
        let live = LiveAll::default();
        app.set_pager(true);
        let first = app.set.pocsag_freq;
        let second = first + 1_250;
        let p = page(12345, b"TEST 42");
        assert_eq!(app.pager_received(first, &p, &live).unwrap().freq, first);
        assert!(app.pager_received(first, &p, &live).is_none(), "repeat on first channel");
        app.set.pocsag_freq = second;
        assert!(app.pager_received(first, &p, &live).is_none(), "stale result after retune");
        assert_eq!(app.pager_received(second, &p, &live).unwrap().freq, second);
        assert!(app.pager_received(second, &p, &live).is_none(), "repeat on second channel");
        app.set.pocsag_freq = first;
        assert!(app.pager_received(first, &p, &live).is_none(), "returning does not forget the first channel");
    }

    #[test]
    fn pager_flex_long_capcode_filter() {
        assert_eq!(super::parse_capcode(b"1075843072", true), Some(super::FLEX_CAPCODE_MAX));
        assert_eq!(super::parse_capcode(b"1075843073", true), None);
        assert_eq!(super::parse_capcode(b"4294967299", true), None);
        assert_eq!(super::parse_capcode(b"1075843072", false), None);
        assert_eq!(super::parse_capcode(b"2097151", false), Some(2_097_151));
        assert_eq!(super::parse_capcode(b"", true), Some(0));
    }

    /// DEC-4.2: tone-only pages, and pages without a letter or digit, are dropped (no toast, no record, counted as
    /// hidden), except for the capcode the filter names; any page with a letter or digit stays.
    #[test]
    fn dec_4_2_tone_only_and_empty_pages_hidden() {
        let mut t = Harness { app: App::new(crate::tests::set(), crate::tests::alert()) };
        t.app.set.pocsag_on = true;
        let live = LiveAll::default();
        let badge = t.app.badge();
        for text in [&b""[..], b"   ", b"|%", b"-- ."] {
            assert!(t.app.pager_hit(&page(460_292, text), &live).is_none(), "{text:?} hidden");
        }
        assert!(t.app.toast.is_none() && t.app.badge() == badge && t.app.pages_boot == 0, "nothing counted");
        assert_eq!(t.app.pages_hidden, 4, "DEC-20.1: counted as hidden");
        for text in [&b"|u"[..], b"O%", b"---- 911 ----"] {
            assert!(t.app.pager_hit(&page(460_293, text), &live).is_some(), "{text:?} has a letter or digit: shown");
        }
        assert!(t.app.pager_hit(&page(873_253, b"OK"), &live).is_some(), "a short page stays");
        assert!(t.app.pager_hit(&page(873_254, b"5"), &live).is_some(), "a one-digit page stays");
        assert!(t.app.pager_hit(&page(873_255, b"555-1234"), &live).is_some(), "a phone number stays");
        assert!(t.app.pager_hit(&page(873_256, b"OK!"), &live).is_some());
        t.app.set.pocsag_cap = 460_292;
        assert!(t.app.pager_hit(&page(460_292, b""), &live).is_some_and(|e| e.text.as_bytes() == b"(tone only)"), "the filter's capcode shows its tones");
    }

    /// DEC-4.3: the same page (capcode, function, text) again within 10 minutes is dropped, even with 15 other
    /// pages between; from another capcode, with other text, or after 10 minutes it shows.
    #[test]
    fn dec_4_3_repeats_hidden() {
        let mut t = Harness { app: App::new(crate::tests::set(), crate::tests::alert()) };
        t.app.set.pocsag_on = true;
        let live = LiveAll::default();
        t.app.now = 5_000;
        assert!(t.app.pager_hit(&page(1_920_424, b"CASE 0255"), &live).is_some());
        t.app.now = 35_000;
        assert!(t.app.pager_hit(&page(1_920_424, b"CASE 0255"), &live).is_none(), "repeat hidden");
        assert!(t.app.pager_hit(&page(1_920_383, b"CASE 0255"), &live).is_some(), "another capcode: a group page");
        assert!(t.app.pager_hit(&page(1_920_424, b"CASE 0256"), &live).is_some(), "other text");
        for k in 0..13 {
            assert!(t.app.pager_hit(&page(2_000 + k, b"OTHER"), &live).is_some());
        }
        t.app.now = 580_000;
        assert!(t.app.pager_hit(&page(1_920_424, b"CASE 0255"), &live).is_none(), "15 pages later, 9 min 35 s on: still a repeat");
        assert_eq!(t.app.pages_hidden, 2);
        t.app.now = 606_000;
        assert!(t.app.pager_hit(&page(1_920_424, b"CASE 0255"), &live).is_some(), "past 10 minutes it shows again");
        assert_eq!(t.app.pages_boot, 17);
    }

    /// DEC-7: with Popups (0 4 4) off a page still counts in the log's unread and is logged, but shows no toast.
    #[test]
    fn popups_off_logs_without_a_toast() {
        let mut t = Harness { app: App::new(crate::tests::set(), crate::tests::alert()) };
        t.app.set.pocsag_on = true;
        t.app.set.popups = false;
        let mut live = LiveAll::default();
        live.slots[0].freq = 43_998_750;
        let before = (t.app.badge(), t.app.log_unread);
        assert!(t.app.pager_hit(&page(7, b"QUIET"), &live).is_some(), "still logged");
        assert_eq!((t.app.badge(), t.app.log_unread), (before.0 + 1, before.1 + 1), "DEC-22: in the mail badge and the log's count");
        assert!(t.app.toast.is_none(), "no toast with Popups off");
        t.app.set.popups = true;
        t.app.pager_hit(&page(7, b"LOUD"), &live);
        assert!(t.app.toast.is_some(), "a toast with Popups on");
    }
}
