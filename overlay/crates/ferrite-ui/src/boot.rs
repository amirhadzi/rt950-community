//! Community splash, optional operator picture and saved owner card.

use crate::assets::*;
#[cfg(not(rt950_boot_image))]
use crate::bootanim::{self, Logo, WINDINGS};
use crate::gfx::{Align, Gfx, BG, BLUE, LINE, RED, SUB, TEXT};
use crate::panel::Panel;
#[cfg(not(rt950_boot_image))]
use crate::theme::{ink_on, map, map_bg};
use crate::text::Buf;
use crate::profile::NAME;
use crate::v;
use crate::widgets::{fit, hint_bar};

#[derive(Clone, Copy, PartialEq)]
pub enum State {
    Pending,
    Ok,
    Off,
    Fail,
}

#[derive(Clone, Copy)]
pub struct Check {
    pub label: &'static str,
    pub value: &'static str,
    pub state: State,
}

/// The owner card's lines (SETUP-11): user data, any bytes. Characters the fonts lack draw as '?', and a line
/// too long for the screen is cut.
#[derive(Clone, Copy, Default)]
pub struct Owner<'a> {
    pub name: &'a [u8],
    pub phone: &'a [u8],
    pub email: &'a [u8],
}

pub struct BootInfo<'a> {
    pub version: &'a str,
    /// The owner's callsign, on the owner card; None until one is set.
    pub callsign: Option<&'a [u8]>,
    /// The logo screen's line under the version: Power-on message (0 7 3 2) gives the callsign, a text or None.
    pub line: Option<&'a [u8]>,
    /// The owner card, when the boot screen is set to it (MENU 0 7 3 3); None: the logo.
    pub owner: Option<Owner<'a>>,
    pub checks: &'a [Check],
    /// A slow step's line ("Checking GPSâ€¦", "Installing SSB patch"); None: the status line stays empty.
    pub note: Option<&'a [u8]>,
}

/// The text column's width, 12 px margins.
const COL: i32 = 216;

/// The callsign in capitals (SETUP-12), at most 16 characters.
fn upper(call: &[u8], out: &mut [u8; 16]) -> usize {
    let n = call.len().min(out.len());
    for (d, s) in out.iter_mut().zip(call) {
        *d = s.to_ascii_uppercase();
    }
    n
}

/// Full screen.
pub fn draw(lcd: &mut impl Panel, b: &BootInfo) {
    paint(lcd, b, true)
}

/// Only what the self-test changes: the bar and the status line (the logo, wordmark and card stay). Redrawing the
/// whole screen per check flashed the logo on the radio (Oct 12, 2026). Call after [`draw`], with the same
/// owner/failed layout (a failure switches from the card to the logo screen: [`draw`] again then).
pub fn update(lcd: &mut impl Panel, b: &BootInfo) {
    paint(lcd, b, false)
}

/// Whether `b` shows the owner card (the logo screen otherwise): a change needs [`draw`].
pub fn shows_card(b: &BootInfo) -> bool {
    b.owner.is_some() && !b.checks.iter().any(|c| c.state == State::Fail)
}

/// Draw the splash once. Updating self-test status leaves the artwork and wordmark in place.
pub fn draw_at(lcd: &mut impl Panel, b: &BootInfo, _time: u32) { draw(lcd, b); }
pub fn frame(_lcd: &mut impl Panel, _b: &BootInfo, _time: u32) {}
pub const ANIM_MS: u32 = 0;

#[cfg(not(rt950_boot_image))]
/// The still logo (the animation's last frame: the ring and the windings at full), when the logo part is there
/// (UPD-23); the wordmark alone otherwise.
#[inline(never)]
fn still_logo(lcd: &mut dyn Panel) {
    if crate::logo::present() {
        let bg = map_bg(BG);
        let (ring, wind) = (ink_on(map(BLUE), bg), ink_on(map(SUB), bg));
        bootanim::logo(lcd, 64, 28, &Logo { bg, ring, wind: [(wind, 15); WINDINGS], halo: [bg; 16], peak: 0 });
    }
}

fn paint(lcd: &mut impl Panel, b: &BootInfo, full: bool) {
    let n = b.checks.len() as i32;
    let done = b.checks.iter().filter(|c| c.state != State::Pending).count() as i32;
    let failed = b.checks.iter().find(|c| c.state == State::Fail);
    if let (Some(o), None) = (b.owner, failed) {
        return card(lcd, b, &o, done, n, full);
    }
    #[cfg(rt950_boot_image)]
    {
        if full { crate::bootpic::draw(lcd); }
        picture_lines(lcd, b, failed);
    }
    #[cfg(not(rt950_boot_image))]
    neutral(lcd, b, full, failed);
}

#[cfg(not(rt950_boot_image))]
fn neutral(lcd: &mut impl Panel, b: &BootInfo, full: bool, failed: Option<&Check>) {
    if full {
        lcd.fill(0, 0, 240, 320, BG);
        still_logo(lcd);
        lcd.text4_aligned(120, 176, Align::Center, b"RT950", &NAME_26, TEXT, BG);
        lcd.text4_aligned(120, 196, Align::Center, b"Community", &UI_15B, TEXT, BG);
        lcd.text4_aligned(120, 221, Align::Center, b.version.as_bytes(), &UI_12, SUB, BG);
        if let Some(line) = b.line {
            lcd.text4_aligned(120, 247, Align::Center, fit(line, &UI_15B, COL), &UI_15B, TEXT, BG);
        }
    }
    let mut line = Buf::<31>::new();
    let (text, col): (&[u8], u16) = if let Some(c) = failed {
        (v!(line, "{}: {}", c.label, if c.value.is_empty() { "failed" } else { c.value }), RED)
    } else {
        (b.note.unwrap_or(b""), SUB)
    };
    // Each line paints its own full width (no blank first).
    crate::widgets::field(lcd, 0, 240, 276, 298, 290, text, &crate::widgets::st(&UI_12, col, BG, Align::Center));
    // BOOT-9.1: the foot says # is help (HOME-10), unless a failed check needs its "any key"
    let more: &[u8] = if failed.is_some() { b"Any key: continue" } else { b"Press # for help" };
    crate::widgets::field(lcd, 0, 240, 298, 320, 308, more, const { &crate::widgets::st(&UI_12, SUB, BG, Align::Center) });
}

/// A personal build's lines on the last rows of its picture ([`crate::bootpic`]): a failed check in red or a
/// slow step's note, and under it the version and that # is help ("Any key: continue" after a failure).
#[cfg(rt950_boot_image)]
fn picture_lines(lcd: &mut impl Panel, b: &BootInfo, failed: Option<&Check>) {
    // Not theme tokens: they stay the picture's greens in every theme (red levels in night red).
    const INK: u16 = crate::gfx::rgb565(0x5F, 0xD0, 0x7A);
    const FAINT: u16 = crate::gfx::rgb565(0x3A, 0x90, 0x55);
    let (y, bg) = (crate::bootpic::TEXT_Y, crate::bootpic::ground());
    let mut line = Buf::<31>::new();
    let (text, col): (&[u8], u16) = if let Some(c) = failed {
        (v!(line, "{}: {}", c.label, if c.value.is_empty() { "failed" } else { c.value }), RED)
    } else {
        (b.note.unwrap_or(b""), INK)
    };
    crate::widgets::field(lcd, 0, 240, y, y + 13, y + 10, text, &crate::widgets::st(&UI_12, col, bg, Align::Center));
    let mut foot = Buf::<31>::new();
    let more: &[u8] = if failed.is_some() { b"Any key: continue" } else { v!(foot, "RT950 Community {} \u{b7} # help", b.version) };
    crate::widgets::field(lcd, 0, 240, y + 13, 320, y + 23, more, &crate::widgets::st(&UI_12, FAINT, bg, Align::Center));
}

/// The owner card (D13, BootC mock-up): who owns the radio and how to reach them, with the logo, version and
/// self-test in one line at the bottom. Any key skips it (the firmware's UI task).
fn card(lcd: &mut impl Panel, b: &BootInfo, o: &Owner, done: i32, n: i32, full: bool) {
    if full {
        card_static(lcd, b, o);
    }
    // The bottom line: wordmark and version, the self-test on the right (the version gives way); the bar.
    let x = 12 + crate::gfx::text4_width(NAME, &UI_12B);
    // A slow step's note on the right (the version gives way); nothing while the start-up is quick (decision 215).
    let _ = (done, n);
    let status: &[u8] = b.note.unwrap_or(b"");
    let right = 228 - crate::gfx::text4_width(status, &UI_12);
    crate::widgets::field(lcd, x + 6, 222 - x, 265, 281, 277, fit(b.version.as_bytes(), &UI_12, right - x - 8), const { &crate::widgets::st(&UI_12, SUB, BG, Align::Left) });
    crate::widgets::field(lcd, right, 228 - right, 265, 281, 277, status, const { &crate::widgets::st(&UI_12, SUB, BG, Align::Left) });
}

/// The card's fixed part: drawn once.
fn card_static(lcd: &mut impl Panel, b: &BootInfo, o: &Owner) {
    lcd.fill(0, 0, 240, 320, BG);
    lcd.text4(12, 32, b"THIS RADIO BELONGS TO", &UI_12, SUB, BG);
    if let Some(call) = b.callsign {
        let mut up = [0u8; 16];
        let k = upper(call, &mut up);
        lcd.text4(12, 66, fit(&up[..k], &NAME_26, COL), &NAME_26, TEXT, BG); // 13 characters fit (decision 220)
    }
    lcd.text4(12, 93, fit(o.name, &UI_12B, COL), &UI_12B, TEXT, BG);
    if !o.phone.is_empty() || !o.email.is_empty() {
        lcd.fill(12, 113, COL, 1, LINE);
        lcd.text4(12, 137, b"IF FOUND, PLEASE CONTACT", &UI_12, SUB, BG);
        let mut y = 155;
        for line in [o.phone, o.email].into_iter().filter(|l| !l.is_empty()) {
            lcd.text4(12, y, fit(line, &UI_12B, COL), &UI_12B, TEXT, BG);
            y += 17;
        }
    }
    lcd.text4(12, 277, NAME, &UI_12B, TEXT, BG);
    hint_bar(lcd, &[("Any key", "skip"), ("", "Set in Console")]);
}

#[cfg(all(test, rt950_boot_image))]
mod tests {
    use super::*;
    use crate::fb::FrameBuffer;

    #[test]
    fn operator_picture_matches_every_source_pixel() {
        let original = include_bytes!(env!("RT950_BOOT_IMAGE"));
        let mut fb = FrameBuffer::new();
        for theme in [crate::theme::DARK, crate::theme::NIGHT_RED] {
            crate::theme::set(theme);
            crate::bootpic::draw(&mut fb);
            let mut runs = original[32..].iter().copied();
            let mut written = 0;
            while let Some(header) = runs.next() {
                let count = if header < 16 { 16 + usize::from(runs.next().unwrap()) }
                            else { usize::from(header >> 4) };
                let i = 2 * usize::from(header & 15);
                let rgb = u16::from_le_bytes([original[i], original[i + 1]]);
                let expected = if theme == crate::theme::NIGHT_RED { crate::theme::graded(rgb) } else { rgb };
                assert!(fb.px[written..written + count].iter().all(|&pixel| pixel == expected),
                        "picture differs at run starting at pixel {written}");
                written += count;
            }
            assert_eq!(written, fb.px.len());
        }
    }

    #[test]
    fn operator_picture_keeps_the_status_footer_and_saved_owner_card() {
        crate::theme::set(crate::theme::DARK);
        let info = BootInfo { version: "test", callsign: Some(b"TEST/1"), line: None,
            owner: None, checks: &[], note: Some(b"Checking GPS") };
        let mut expected = FrameBuffer::new();
        crate::bootpic::draw(&mut expected);
        let mut actual = FrameBuffer::new();
        draw_at(&mut actual, &info, 0);
        let footer = (crate::bootpic::TEXT_Y * 240) as usize;
        assert_eq!(actual.px[..footer], expected.px[..footer]);
        assert_ne!(actual.px[footer..], expected.px[footer..]);
        let before = actual.writes.clone();
        frame(&mut actual, &info, 16);
        assert_eq!(actual.writes, before);

        let owner = Owner { name: b"Operator", phone: b"", email: b"" };
        let card = BootInfo { owner: Some(owner), ..info };
        assert!(shows_card(&card));
        draw(&mut actual, &card);
        let mut expected_card = FrameBuffer::new();
        card_static(&mut expected_card, &card, &owner);
        assert_eq!(actual.px[..240 * 256], expected_card.px[..240 * 256]);
    }
}

#[cfg(all(test, not(rt950_boot_image)))]
mod tests {
    use super::*;
    use crate::fb::FrameBuffer;

    fn count(fb: &FrameBuffer, y0: i32, y1: i32, c: u16) -> usize {
        (y0..y1).flat_map(|y| (0..240).map(move |x| (x, y))).filter(|&(x, y)| fb.at(x, y) == c).count()
    }

    fn info<'a>(owner: Option<Owner<'a>>, checks: &'a [Check]) -> BootInfo<'a> {
        BootInfo { version: "v0.9.0", callsign: Some(b"va7fer"), line: Some(b"Hello"), owner, checks, note: None }
    }

    /// BOOT-10: a failed check names itself in red ("failed" when it has no value of its own) with "Any key:
    /// continue" under it, on the logo screen even when the owner card is set.
    #[test]
    fn a_failed_check_shows_in_red_on_the_logo_screen() {
        let owner = Owner { name: b"Alex", phone: b"", email: b"" };
        let bad = [Check { label: "Flash", value: "", state: State::Fail }];
        let b = info(Some(owner), &bad);
        assert!(!shows_card(&b));
        let mut fb = FrameBuffer::new();
        draw(&mut fb, &b);
        assert!(count(&fb, 276, 298, RED) > 50, "the check's line in red");
        assert!((298..320).flat_map(|y| (0..240).map(move |x| (x, y))).any(|(x, y)| fb.at(x, y) != BG), "any key: continue");
        assert!(count(&fb, 28, 140, BLUE) > 100, "the logo");
    }

    /// BOOT-9.1: with every check fine, the logo screen's foot says "Press # for help" (a line of text there).
    #[test]
    fn the_foot_says_hash_is_help() {
        let ok = [Check { label: "Flash", value: "", state: State::Ok }];
        let mut fb = FrameBuffer::new();
        draw(&mut fb, &info(None, &ok));
        let lit = (298..320).flat_map(|y| (0..240).map(move |x| (x, y))).filter(|&(x, y)| fb.at(x, y) != BG).count();
        assert!(lit > 100, "the help line: {lit} pixels");
    }

    /// SETUP-11: the owner card with only a name has no contact block (no rule, no "If found"); with a phone or an
    /// email it has. The callsign shows in capitals.
    #[test]
    fn the_owner_card_shows_contact_lines_only_when_set() {
        let mut fb = FrameBuffer::new();
        let ok = [Check { label: "Flash", value: "", state: State::Ok }];
        let b = info(Some(Owner { name: b"Alex", phone: b"", email: b"" }), &ok);
        assert!(shows_card(&b));
        draw(&mut fb, &b);
        assert_eq!(count(&fb, 113, 114, LINE), 0);
        assert_eq!(count(&fb, 130, 190, TEXT) + count(&fb, 130, 190, SUB), 0, "no contact block");
        draw(&mut fb, &info(Some(Owner { name: b"Alex", phone: b"", email: b"a@example.ca" }), &ok));
        assert_eq!(count(&fb, 113, 114, LINE), COL as usize, "the rule over the contact block");
        assert!(count(&fb, 150, 170, TEXT) > 50, "the email on the first contact line");
        let mut up = [0u8; 16];
        let n = upper(b"va7fer-9", &mut up);
        assert_eq!(&up[..n], b"VA7FER-9");
    }

    #[test]
    fn community_mark_and_title_stay_still() {
        let mut fb = FrameBuffer::new();
        let b = info(None, &[]);
        draw_at(&mut fb, &b, 0);
        assert!(count(&fb, 28, 140, BLUE) > 100);
        assert!(count(&fb, 145, 201, TEXT) > 100);
        let writes = fb.writes.clone();
        frame(&mut fb, &b, 700);
        assert_eq!(fb.writes, writes);
    }

    /// BOOT-18.4: the owner card isn't animated: a frame draws nothing on it.
    #[test]
    fn the_owner_card_stays_still() {
        let b = info(Some(Owner { name: b"Alex", phone: b"", email: b"" }), &[]);
        let mut fb = FrameBuffer::new();
        draw(&mut fb, &b);
        let before = fb.writes.clone();
        frame(&mut fb, &b, 700);
        assert!(fb.writes == before);
    }

    /// BOOT-9: an update repaints only the status line (the logo stays as drawn: redrawing it flashed on the radio).
    #[test]
    fn an_update_leaves_the_logo_alone() {
        let mut fb = FrameBuffer::new();
        let pending = [Check { label: "GPS", value: "", state: State::Pending }];
        let b = BootInfo { note: Some(b"Checking GPS"), ..info(None, &pending) };
        draw(&mut fb, &b);
        let before = fb.writes.clone();
        update(&mut fb, &BootInfo { note: None, ..b });
        for y in 0..270 {
            for x in 0..240 {
                let i = (y * 240 + x) as usize;
                assert_eq!(fb.writes[i], before[i], "({x}, {y}) written again");
            }
        }
        assert_eq!(count(&fb, 276, 298, SUB), 0, "the note cleared");
    }
}
