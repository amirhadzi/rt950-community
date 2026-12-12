//! GB receive directory. The table is immutable and is part of the checked firmware image.
use super::{App, Buf, ChannelStore, Cx, Hit, Key, KeyEvent, NO_HIT, NO_POSITION, Panel, Pos,
            Press, Repeaters, Screen, dist_bearing, dist_short, mhz_text};
use super::super::lists::{ROWS1, ROW1_H};
use ferrite_core::{freq::channel_freq, msg::LiveAll};

#[cfg_attr(target_os = "none", link_section = ".slow_rodata.airports")]
static DATA: [u8; include_bytes!("airports.dat").len()] = *include_bytes!("airports.dat");
const LIST: u8 = 255;
const PAGE: usize = ROWS1 as usize;

fn word(i: usize) -> usize {
    u16::from_le_bytes([DATA[i], DATA[i+1]]) as usize
}
fn site(n: usize) -> usize { word(8+2*n) }
fn name(i: usize) -> &'static [u8] { &DATA[i+12..i+12+DATA[i+11] as usize] }
fn position(i: usize) -> Pos {
    let part = |p: usize| i32::from_le_bytes(DATA[p..p+4].try_into().unwrap());
    Pos { lat: part(i), lon: part(i+4) }
}
fn service(i: usize, n: usize) -> (u32, &'static [u8]) {
    let k = word(6) + (word(i+8)+n)*7;
    (word(k) as u32*500, DATA[k+2..k+7].split(|b| *b==0).next().unwrap_or_default())
}
fn local(origin: Pos) -> [Hit; PAGE] {
    let mut hits = [NO_HIT; PAGE];
    for n in 0..word(4) {
        let (metres, _) = dist_bearing(origin, position(site(n)));
        if let Some(j) = hits.iter().position(|h| metres < h.metres) {
            hits.copy_within(j..PAGE-1, j+1);
            hits[j] = Hit { row: n as u16, metres };
        }
    }
    hits
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub(super) struct Air {
    cursor: u16,
    row: u16,
    pub page: u8, // 0 = repeaters, 1 = alphabetical, 2 = nearest
    pub channel: u8,
}

#[derive(Clone, Copy)]
pub(crate) struct Run {
    since: u32,
    seen: u32,
    origin: u32,
    slot: u8,
    settled: bool,
    held: bool,
}

fn advance(now: u32, since: u32, fresh: bool, carrier: bool, held: bool) -> u8 {
    let elapsed = now.wrapping_sub(since);
    if !fresh { return if elapsed > 3500 { 3 } else { 0 }; }
    if carrier { return 1; }
    if elapsed >= if held { 1400 } else { 600 } { 2 } else { 0 }
}

impl App {
    pub(crate) fn air_run(&self) -> Option<Run> {
        self.signals.as_deref().and_then(|s|s.air_run)
    }
    pub(crate) fn air_stop(&mut self) {
        if let Some(run)=self.signals.as_deref_mut().and_then(|s|s.air_run.take()) {
            self.out.sync(run.slot);
            self.sync_now(run.slot);
            self.out.push(ferrite_core::msg::RadioCmd::Watch(self.watch_mask()));
        }
    }
}
impl Repeaters {
    pub(super) fn air_list(&self) -> bool { self.air.channel == LIST }
    fn put(self, app: &mut App) { app.screen = Screen::Repeaters(self); }
    fn count_ch(&self) -> u8 { DATA[site(self.air.row as usize)+10] }
    fn tune(&mut self, app: &mut App, scan: bool) -> bool {
        let (designator, _) = service(site(self.air.row as usize), self.air.channel as usize);
        if !scan { app.air_stop(); }
        if let Err(why) = app.air_rx(designator,scan) {
            app.air_stop();
            app.show_toast(b"Cannot tune", why.as_bytes(), true);
            return false;
        }
        if scan {
            let run=Run{since:app.now, seen:app.now, origin:app.tuned_freq(app.active), slot:app.active, settled:false, held:false};
            app.signals.as_deref_mut().unwrap().air_run=Some(run);
        }
        true
    }

    pub(super) fn air_move(mut self, app: &mut App, d: i32) {
        app.air_stop();
        let shift = |k: i32, n: i32| (k+d.rem_euclid(n)).rem_euclid(n);
        if self.air_list() {
            let count = if self.air.page==2 { PAGE } else { word(4) };
            self.air.cursor = shift(self.air.cursor as i32, count as i32) as u16;
        } else {
            self.air.channel = shift(self.air.channel as i32, self.count_ch() as i32) as u8;
        }
        self.put(app);
    }
    pub(super) fn air_key(mut self, app: &mut App, e: KeyEvent, store: &impl ChannelStore) {
        match (e.key, e.press) {
            (Key::Up, Press::Short | Press::Repeat) => return self.air_move(app,-1),
            (Key::Down, Press::Short | Press::Repeat) => return self.air_move(app,1),
            (Key::Exit, Press::Short) => {
                if app.air_run().is_some() { app.air_stop(); }
                else if !self.air_list() { self.air.channel = LIST; }
                else { self = Self::default(); }
                app.redraw_all();
            }
            (Key::Star, Press::Short) if self.air.page==0 => {
                self.origin = store.data().fix().map_or(NO_POSITION, |p| p.pos.on_globe());
                self.air.page = if self.origin==NO_POSITION { 1 } else { 2 };
                self.air.channel = LIST;
                app.redraw_all();
            }
            (Key::Hash, Press::Short) if self.air_list() => {
                self.origin = store.data().fix().map_or(NO_POSITION, |p| p.pos.on_globe());
                if self.air.page==1 && self.origin==NO_POSITION {
                    app.show_toast(b"No position", b"Use GPS or a fixed position", true);
                    return;
                }
                self.air.page = 3-self.air.page;
                self.air.cursor = 0;
            }
            (Key::Menu, Press::Short) if self.air_list() => {
                self.air.row = if self.air.page==2 { local(self.origin)[self.air.cursor as usize].row }
                               else { self.air.cursor };
                self.air.channel = 0;
            }
            (Key::Hash, Press::Short) => {
                if app.air_run().is_some() { app.air_stop(); }
                else if self.count_ch()>1 { self.tune(app,true); }
                else { app.show_toast(b"One service", b"OK to tune", false); }
            }
            (Key::Menu, Press::Short) => {
                if self.tune(app,false) { app.go_home(); return; }
            }
            _ => return,
        }
        self.put(app);
    }

    pub(super) fn air_tick(mut self, app: &mut App, live: &LiveAll) {
        let Some(mut run)=app.air_run() else { return; };
        let lv = &live.slots[run.slot as usize];
        let (designator, _) = service(site(self.air.row as usize), self.air.channel as usize);
        let fresh = !live.rx_asleep && lv.rssi_valid && Some(lv.rssi_freq)==channel_freq(designator)
                    && lv.freq==lv.rssi_freq && app.now.wrapping_sub(lv.rssi_at)<=150
                    && (lv.rssi_at.wrapping_sub(run.seen) as i32)>0;
        if fresh {
            run.seen=lv.rssi_at;
            if !run.settled { run.settled=true; run.since=run.seen; }
        }
        let conflict = app.active!=run.slot || !app.air_idle() || run.origin!=app.tuned_freq(run.slot);
        let action=if conflict { 3 } else if fresh { advance(run.seen,run.since,true,lv.carrier,run.held) }
            else { advance(app.now,run.seen,false,false,false) };
        match action {
            1 => { run.since=run.seen; run.held=true; }
            2 => {
                self.air.channel=(self.air.channel+1)%self.count_ch();
                self.tune(app,true);
                return self.put(app);
            }
            3 => {
                app.air_stop();
                app.show_toast(b"Air scan stopped",b"Check active receiver",true);
                return;
            }
            _ => {}
        }
        app.signals.as_deref_mut().unwrap().air_run=Some(run);
    }

    pub(super) fn air_draw(self, app: &mut App, lcd: &mut impl Panel, _: &Cx<impl ChannelStore>) {
        let air = self.air;
        let scan = app.air_run().map(|r|r.held);
        app.new_page(lcd, 8+air.page as u32+self.air_list() as u32*2);
        if !app.gate((air.page,air.cursor,air.row,air.channel,scan,self.origin)) { return; }
        let near=air.page==2;
        let list=self.air_list();
        let i=site(air.row as usize);
        let (cursor, count)=if list {
            app.list_head(lcd, if near { b"Nearest GB" } else { b"GB airports" }, b"RX only");
            (air.cursor as usize, if near {PAGE} else {word(4)})
        } else {
            app.list_head(lcd, name(i), if scan.is_none() {b"RX"} else if scan==Some(true) {b"HOLD"} else {b"SCAN"});
            (air.channel as usize,self.count_ch() as usize)
        };
        let hits = if near && list { local(self.origin) } else { [NO_HIT; PAGE] };
        let start=cursor/PAGE*PAGE;
        let shown=(count-start).min(PAGE);
        for k in 0..shown {
            let n=start+k;
            if list {
                let row=if near {hits[k].row as usize} else {n};
                let mut distance=Buf::<12>::new();
                if self.origin!=NO_POSITION {
                    dist_short(dist_bearing(self.origin,position(site(row))).0,app.set.units,&mut distance);
                }
                app.row1(lcd,k,name(site(row)),distance.as_bytes(),false,n==cursor,false);
            } else {
                let (f,tag)=service(i,n);
                let mut freq=Buf::<16>::new();
                mhz_text(f,&mut freq);
                app.row1(lcd,k,tag,freq.as_bytes(),scan.is_some() && n==cursor,n==cursor,false);
            }
        }
        app.rows_end(lcd,shown,ROWS1,ROW1_H);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gb_airport_data() {
        assert_eq!(&DATA[..4],b"AIR1");
        assert_eq!(word(4),263);
        let mut count=0;
        for n in 0..word(4) {
            let i=site(n);
            assert_eq!(position(i),position(i).on_globe());
            assert_eq!(word(i+8),count);
            assert!(!name(i).is_empty() && DATA[i+10]>0);
            let mut prev=0;
            for k in 0..DATA[i+10] {
                let (d,tag)=service(i,k as usize);
                assert!(d>prev && channel_freq(d).is_some() && !tag.is_empty());
                prev=d;
                count+=1;
            }
        }
        assert_eq!(count,516);
        assert_eq!(word(6)+count*7,DATA.len());
        let hits=local(Pos{lat:518000000,lon:-2000000});
        assert!(hits.windows(2).all(|p|p[0].metres<=p[1].metres));
        assert!(hits[PAGE-1].metres<40000);
    }
    #[test]
    fn airport_scan_restores_and_keeps_vfo() {
        use std::boxed::Box;
        use ferrite_core::msg::RadioCmd;
        let mut app=App::new(Box::leak(Box::new(crate::settings::Settings::DEFAULT)),
                             Box::leak(Box::new(crate::screens::alert::AlertInfo::NONE)));
        app.signals=Some(Box::leak(Box::new(crate::screens::signals::State::new())));
        let slot=app.active;
        let prev=app.tuned_freq(slot);
        let cfg=app.tuned_cfg(slot);
        while app.pop_cmd().is_some() {}
        let mut r=Repeaters::default();
        r.air.page=1;
        r.air.row=(0..word(4)).find(|n|DATA[site(*n)+10]>1).unwrap() as u16;
        r.put(&mut app);
        assert!(r.tune(&mut app,true));
        let mut live=LiveAll::default();
        let freq=channel_freq(service(site(r.air.row as usize),0).0).unwrap();
        let sample = |app:&mut App, live:&mut LiveAll, at:u32, now:u32| {
            live.slots[slot as usize]=ferrite_core::msg::SlotLive{freq,rssi_freq:freq,rssi_at:at,rssi_valid:true,..Default::default()};
            app.now=now;
            r.air_tick(app,live);
        };
        sample(&mut app,&mut live,650,950);
        assert!(!app.air_run().unwrap().settled);
        sample(&mut app,&mut live,1000,1000);
        sample(&mut app,&mut live,1000,1100);
        assert_eq!(app.air_run().unwrap().since,1000);
        sample(&mut app,&mut live,1610,1610);
        assert!(matches!(app.screen,Screen::Repeaters(p) if p.air.channel==1));
        assert_eq!(app.tuned_freq(slot),prev);
        assert_eq!(app.tuned_cfg(slot),cfg);
        while app.pop_cmd().is_some() {}
        app.go_home();
        assert!(app.air_run().is_none());
        assert!(core::iter::from_fn(||app.pop_cmd()).any(|c| c==RadioCmd::TuneSlot{slot,freq:prev}));
        app.air_rx(11_801_000,false).unwrap();
        assert_eq!(app.tuned_freq(slot),11_800_833);
        assert_eq!(app.tuned_cfg(slot).mode,crate::slot::NAM);
        assert!(app.air_rx(11_802_000,false).is_err());
    }
    #[test]
    fn airport_scan_timing() {
        assert_eq!(advance(600,0,false,false,false),0);
        assert_eq!(advance(3501,0,false,false,false),3);
        assert_eq!(advance(600,0,true,true,false),1);
        assert_eq!(advance(601,0,true,false,true),0);
        assert_eq!(advance(1400,0,true,false,true),2);
        assert_eq!(advance(500,u32::MAX-120,true,false,false),2);
    }
}
