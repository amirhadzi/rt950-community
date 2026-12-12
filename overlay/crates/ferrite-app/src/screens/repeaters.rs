//! Nearby FM repeaters and simplex gateways from a build-time table. Browsing takes a snapshot
//! of the position so movement cannot change which entry OK will select.

use super::lists::{dist_bearing, dist_short, mhz_text, Row2, ROW2_H, ROWS2};
use super::{Cx, Hints, View};
use crate::chan::ChannelStore;
use crate::data::Pos;
use crate::keys::{KeyEvent, Press};
use crate::{App, Screen};
use ferrite_core::freq::Freq10;
use ferrite_core::keys::Key;
use ferrite_ui::panel::Panel;
use ferrite_ui::text::Buf;
use ufmt::uwrite;

#[path = "repeater_table.rs"]
mod repeater_table;
// Omit the directory on the two flash-constrained ARM profiles, but keep host tests.
#[cfg(not(all(target_os = "none", any(feature = "bench", feature = "radio-game"))))]
#[path="airports.rs"]
pub(crate) mod airports;
use repeater_table::Table;
#[cfg(test)]
#[path = "../../repeaterpack.rs"]
mod repeaterpack;

const RANGE_M: u32 = 200_000;
#[cfg_attr(target_os = "none", link_section = ".slow_rodata.repeaters")]
static TABLE: [u8; include_bytes!(concat!(env!("OUT_DIR"), "/repeaters.bin")).len()] =
    *include_bytes!(concat!(env!("OUT_DIR"), "/repeaters.bin"));

fn table() -> Table<'static> { Table::trusted(&TABLE) }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Repeaters {
    #[cfg(not(all(target_os = "none", any(feature = "bench", feature = "radio-game"))))]
    air: airports::Air,
    origin: Pos,
    selected: u8,
    count: u8,
}

const NO_POSITION: Pos = Pos { lat: i32::MIN, lon: 0 };

impl Default for Repeaters {
    fn default() -> Self {
        Self {
            origin: NO_POSITION, selected: 0, count: 0,
            #[cfg(not(all(target_os = "none", any(feature = "bench", feature = "radio-game"))))]
            air: airports::Air::default(),
        }
    }
}

#[derive(Clone, Copy)]
struct Repeater {
    pos: Pos,
    rx: Freq10,
    tx: Freq10,
    tone: u16,
    call: [u8; 8],
}

impl Repeater {
    fn read(row: &[u8]) -> Self {
        let word = |i| u32::from_le_bytes(row[i..i + 4].try_into().unwrap());
        Self {
            pos: Pos { lat: word(0) as i32, lon: word(4) as i32 },
            rx: word(8),
            tx: word(12),
            tone: u16::from_le_bytes([row[16], row[17]]),
            call: row[18..26].try_into().unwrap(),
        }
    }

    fn name(&self) -> &[u8] {
        self.call.split(|&b| b == 0).next().unwrap_or_default()
    }

    fn is_gateway(&self) -> bool {
        self.rx == self.tx
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Hit {
    row: u16,
    metres: u32,
}

const NO_HIT: Hit = Hit { row: 0, metres: u32::MAX };

fn nearest(table: Table<'_>, origin: Pos) -> [Hit; ROWS2 as usize] {
    let mut hits = [NO_HIT; ROWS2 as usize];
    for i in 0..table.len() {
        let p = Repeater::read(&table.row(i)).pos;
        if p != p.on_globe() || p.lat.abs_diff(origin.lat) > 20_000_000 {
            continue;
        }
        // Use the short longitude difference at the date line. dist_bearing needs only the difference.
        let dx = (p.lon as i64 - origin.lon as i64 + 1_800_000_000).rem_euclid(3_600_000_000) - 1_800_000_000;
        let (metres, _) = dist_bearing(Pos { lat: origin.lat, lon: 0 }, Pos { lat: p.lat, lon: dx as i32 });
        if metres > RANGE_M {
            continue;
        }
        if let Some(j) = hits.iter().position(|hit| metres < hit.metres) {
            hits.copy_within(j..ROWS2 as usize - 1, j + 1);
            hits[j] = Hit { row: i as u16, metres };
        }
    }
    hits
}

fn repeater(hit: Hit) -> Repeater {
    Repeater::read(&table().row(hit.row as usize))
}

fn no_results(s: Repeaters) -> (&'static [u8], &'static [u8]) {
    if table().is_empty() {
        (b"Repeater database empty", b"Load a regional table at build time")
    } else if s.origin == NO_POSITION {
        (b"Waiting for a position", b"Use GPS or set a fixed position")
    } else {
        (b"No repeaters nearby", b"Search range: 200 km")
    }
}

impl View for Repeaters {
    #[cfg(all(target_os = "none", any(feature = "bench", feature = "radio-game")))]
    fn name(self) -> &'static str { "Repeater finder" }

    #[cfg(all(target_os = "none", any(feature = "bench", feature = "radio-game")))]
    fn title(self, _: &App, b: &mut Buf<10>) { b.set(b"Repeater"); }

    #[cfg(not(all(target_os = "none", any(feature = "bench", feature = "radio-game"))))]
    fn name(self) -> &'static str {
        if self.air.page!=0 { "Airports" } else { "Repeater finder" }
    }

    #[cfg(not(all(target_os = "none", any(feature = "bench", feature = "radio-game"))))]
    fn title(self, _: &App, b: &mut Buf<10>) {
        b.set(if self.air.page!=0 { b"Airports" } else { b"Repeater" });
    }

    #[cfg(not(all(target_os = "none", any(feature = "bench", feature = "radio-game"))))]
    fn ptt(self, app: &mut App, down: bool) {
        if down && self.air.page==0 { super::nav::transmit(app); }
    }

    #[cfg(not(all(target_os = "none", any(feature = "bench", feature = "radio-game"))))]
    fn tick(self, app: &mut App, live: &ferrite_core::msg::LiveAll) {
        self.air_tick(app, live);
    }

    fn key(self, app: &mut App, e: KeyEvent, store: &impl ChannelStore) {
        #[cfg(not(all(target_os = "none", any(feature = "bench", feature = "radio-game"))))]
        if self.air.page!=0 || (e.key==Key::Star && e.press==Press::Short) {
            return self.air_key(app,e,store);
        }
        match (e.key, e.press) {
            (Key::Exit, Press::Short) => app.back(),
            (Key::Up, Press::Short | Press::Repeat) => self.knob(app, -1, store),
            (Key::Down, Press::Short | Press::Repeat) => self.knob(app, 1, store),
            (Key::Hash, Press::Short) => {
                app.screen = Screen::Repeaters(Self::default());
                app.redraw_all();
            }
            (Key::Menu, Press::Short) if self.count != 0 => {
                let r = repeater(nearest(table(), self.origin)[self.selected as usize]);
                match app.apply_repeater(r.rx, r.tx, r.tone) {
                    Ok(()) => {
                        app.go_home();
                        app.show_toast(if r.is_gateway() { b"Gateway" } else { b"Repeater" }, r.name(), false);
                    }
                    Err(why) => app.show_toast(b"Cannot tune", why.as_bytes(), true),
                }
            }
            _ => {}
        }
    }

    fn knob(self, app: &mut App, d: i32, _: &impl ChannelStore) {
        #[cfg(not(all(target_os = "none", any(feature = "bench", feature = "radio-game"))))]
        if self.air.page!=0 { return self.air_move(app,d); }
        if self.count != 0 {
            let selected = (self.selected as i32 + d.rem_euclid(self.count as i32)).rem_euclid(self.count as i32) as u8;
            app.screen = Screen::Repeaters(Self { selected, ..self });
        }
    }

    fn render(mut self, app: &mut App, lcd: &mut impl Panel, cx: &Cx<impl ChannelStore>) {
        #[cfg(not(all(target_os = "none", any(feature = "bench", feature = "radio-game"))))]
        if self.air.page!=0 { return self.air_draw(app,lcd,cx); }
        let mut new_position = false;
        if self.origin == NO_POSITION && !table().is_empty() {
            if let Some(fix) = cx.store.data().fix() {
                self.origin = fix.pos.on_globe();
                new_position = true;
            }
        }
        let units = app.set.units;
        app.new_page(lcd, (self.origin != NO_POSITION) as u32);
        if !app.gate((self.origin, self.selected, units)) && !new_position {
            return;
        }
        app.list_head(lcd, b"Nearest FM", b"200 km");
        let hits = if self.origin == NO_POSITION { [NO_HIT; ROWS2 as usize] } else { nearest(table(), self.origin) };
        self.count = hits.iter().take_while(|hit| **hit != NO_HIT).count() as u8;
        if new_position {
            app.screen = Screen::Repeaters(self);
        }
        if self.count == 0 {
            let (head, body) = no_results(self);
            app.empty(lcd, head, body);
            return;
        }
        for (i, &hit) in hits[..self.count as usize].iter().enumerate() {
            let r = repeater(hit);
            let mut distance = Buf::<12>::new();
            dist_short(hit.metres, units, &mut distance);
            let mut freq = Buf::<16>::new();
            mhz_text(r.rx, &mut freq);
            let mut tone = Buf::<16>::new();
            crate::slot::tone_text(r.tone, &mut tone);
            app.row2(lcd, i, &Row2 {
                tag: if r.is_gateway() { b"Gateway" } else { b"" },
                title: r.name(),
                big: true,
                right: distance.as_bytes(),
                sub: freq.as_bytes(),
                sub_right: tone.as_bytes(),
                selected: self.selected as usize == i,
                ..Row2::default()
            });
        }
        app.rows_end(lcd, self.count as usize, ROWS2, ROW2_H);
    }

    #[cfg(all(target_os = "none", any(feature = "bench", feature = "radio-game")))]
    fn hints(self, _: &App) -> Hints {
        if self.count > 0 {
            Hints::new(&[("BACK", "Back"), ("#", "Refresh"), ("OK", "Tune")])
        } else {
            Hints::new(&[("BACK", "Back"), ("#", "Refresh")])
        }
    }

    #[cfg(not(all(target_os = "none", any(feature = "bench", feature = "radio-game"))))]
    fn hints(self, app: &App) -> Hints {
        if self.air.page!=0 {
            return if self.air_list() {
                Hints::new(&[("BACK","Back"),("#",if self.air.page==2 {"A-Z"} else {"Near"}),("OK","Open")])
            } else {
                Hints::new(&[("BACK","Back"),("#",if app.air_run().is_none() {"Scan"} else {"Stop"}),("OK","Tune")])
            };
        }
        if self.count > 0 {
            Hints::new(&[("*", "Air"), ("#", "Refresh"), ("OK", "Tune")])
        } else {
            Hints::new(&[("*", "Air"), ("#", "Refresh")])
        }
    }
}

pub(crate) fn lines(s: Repeaters, mut line: impl FnMut(&[u8])) {
    #[cfg(not(all(target_os = "none", any(feature = "bench", feature = "radio-game"))))]
    if s.air.page!=0 { line(b"GB airports RX"); return; }
    if s.count == 0 {
        let (head, _) = no_results(s);
        line(head);
        return;
    }
    for (i, &hit) in nearest(table(), s.origin)[..s.count as usize].iter().enumerate() {
        let r = repeater(hit);
        let mut out = Buf::<100>::new();
        let kind = if r.is_gateway() { "gateway" } else { "repeater" };
        let _ = uwrite!(out, "repeater {} rx10={} tx10={} tone={} m={} sel={} kind={}", super::lists::Txt(r.name()),
            r.rx, r.tx, r.tone, hit.metres, (i == s.selected as usize) as u8, kind);
        line(out.as_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use repeater_table::{checked, ROW_SIZE};

    #[test]
    fn nearest_ranks_and_limits_the_search_across_the_date_line() {
        let mut table = [0; ROW_SIZE * 4];
        let origin = Pos { lat: 510_000_000, lon: 1_799_900_000 };
        for (row, (lat, lon)) in table.chunks_exact_mut(ROW_SIZE).zip([
            (515_000_000i32, 1_799_900_000i32), (510_000_000, -1_799_900_000),
            (510_000_000, 1_799_900_000), (510_000_000, 1_740_000_000),
        ]) {
            row[..4].copy_from_slice(&lat.to_le_bytes());
            row[4..8].copy_from_slice(&lon.to_le_bytes());
        }
        let packed = repeaterpack::pack(&table);
        let hits = nearest(checked(&packed).unwrap(), origin);
        assert_eq!(hits[..3].iter().map(|h| h.row).collect::<std::vec::Vec<_>>(), [2, 1, 0]);
        assert_eq!(hits[3], NO_HIT);
    }

    #[test]
    fn packed_and_raw_finders_keep_tie_order_and_the_selected_origin() {
        let origin = Pos { lat: 510_000_000, lon: -10_000_000 };
        let mut rows = [0; ROW_SIZE * 16];
        for (i, row) in rows.chunks_exact_mut(ROW_SIZE).enumerate() {
            row[..4].copy_from_slice(&(origin.lat + (i % 4) as i32 * 100_000).to_le_bytes());
            row[4..8].copy_from_slice(&origin.lon.to_le_bytes());
        }
        let packed = repeaterpack::pack(&rows);
        assert_eq!(packed[6], 1);
        let mut raw = std::vec![0; repeater_table::HEADER];
        raw[..4].copy_from_slice(b"RPD1");
        raw[4..6].copy_from_slice(&16u16.to_le_bytes());
        raw.extend_from_slice(&rows);
        let snapshot = Repeaters { origin, selected: 1, count: 4, ..Default::default() };
        let before = nearest(checked(&packed).unwrap(), snapshot.origin);
        assert_eq!(before, nearest(checked(&raw).unwrap(), origin));
        assert_eq!(before[..4].iter().map(|h| h.row).collect::<std::vec::Vec<_>>(), [0, 4, 8, 12]);
        let moved = Pos { lat: origin.lat + 300_000, ..origin };
        assert_eq!(nearest(checked(&packed).unwrap(), moved)[0].row, 3);
        assert_eq!(nearest(checked(&packed).unwrap(), snapshot.origin), before);
        assert_eq!(before[snapshot.selected as usize].row, 4);
    }
}
