//! An original, small Doom-map player. This is not id's engine or Doom95.
//! Geometry and artwork are imported offline from an operator's WAD. The public
//! build contains only our own test room. No heap, audio, flash writes or RF code.
pub mod render;

const NONE: u16 = u16::MAX;
pub const MAX_THINGS: usize = 192;
pub const MAX_SECTORS: usize = 256;
const RADIUS: f32 = 12.0;

pub static PACK: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/radio-game.r95"));

#[derive(Clone, Copy)]
pub struct Level<'a> {
    data: &'a [u8],
}

#[derive(Clone, Copy)]
pub struct Wall {
    pub a: (f32, f32),
    pub b: (f32, f32),
    pub front: u16,
    pub back: u16,
    pub texture: [u8; 6],
    pub flags: u16,
    pub special: u16,
    pub tag: u16,
    pub offsets: [i16; 4],
    pub length: u16,
}

#[derive(Clone, Copy)]
pub struct Sector {
    pub floor: i16,
    pub ceiling: i16,
    pub light: u8,
    pub special: u8,
    pub tag: u16,
    pub floor_texture: u8,
    pub ceiling_texture: u8,
}

#[derive(Clone, Copy)]
pub struct Thing {
    pub x: f32,
    pub y: f32,
    pub kind: u16,
    pub sector: u16,
    pub sprite: u8,
    pub hp: u8,
}

fn u16at(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}
fn i16at(b: &[u8], at: usize) -> i16 { u16at(b, at) as i16 }
fn u32at(b: &[u8], at: usize) -> usize {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]) as usize
}

impl<'a> Level<'a> {
    /// Fully checked once when opening the game. A pack is
    /// data, never source code. Every index used by the inner renderer is checked.
    pub fn checked(data: &'a [u8]) -> Option<Self> {
        if data.len() < 64 || &data[..4] != b"R95A" || u16at(data, 4) != 1 || data.len() > 180_000 { return None; }
        let l = Self { data };
        let counts = [l.vertices(), l.walls(), l.sectors(), l.things(), l.textures(), l.sprites(), 256];
        if !matches!(l.texture_size(), 16 | 32) || !matches!(l.sprite_size(), 16 | 32) { return None; }
        let strides = [4, 32, 12, 10, 4 + l.texture_size() * l.texture_size(), 4 + l.sprite_size() * l.sprite_size(), 2];
        if counts[0] == 0 || counts[0] > 2048 || counts[1] == 0 || counts[1] > 2048 ||
           counts[2] == 0 || counts[2] > MAX_SECTORS || counts[3] > MAX_THINGS ||
           counts[4] == 0 || counts[4] > 64 || counts[5] < 4 || counts[5] > 64 { return None; }
        let mut end = 64;
        for i in 0..7 {
            if l.offset(i) != end { return None; }
            end += counts[i] * strides[i];
            if end > data.len() { return None; }
        }
        if end != data.len() || u16at(data, 24) as usize >= l.sectors() { return None; }
        for i in 0..l.walls() {
            let at = l.offset(1) + i * 32;
            if u16at(data, at) as usize >= l.vertices() || u16at(data, at + 2) as usize >= l.vertices() { return None; }
            let w = l.wall(i);
            if w.front as usize >= l.sectors() || (w.back != NONE && w.back as usize >= l.sectors()) ||
                w.texture.iter().any(|&t| t as usize >= l.textures()) { return None; }
        }
        for i in 0..l.things() {
            let t = l.thing(i);
            if t.sector as usize >= l.sectors() || t.sprite as usize >= l.sprites() { return None; }
        }
        for i in 0..l.sectors() {
            let s = l.sector(i as u16);
            if s.floor_texture as usize >= l.textures() || s.ceiling_texture as usize >= l.textures() { return None; }
        }
        for part in [4, 5] {
            for i in 0..counts[part] {
                let at = l.offset(part) + i * strides[part];
                if u16at(data, at) == 0 || u16at(data, at + 2) == 0 { return None; }
            }
        }
        Some(l)
    }
    pub fn current() -> Self { Self { data: PACK } }
    fn offset(self, part: usize) -> usize { u32at(self.data, 28 + part * 4) }
    pub fn vertices(self) -> usize { u16at(self.data, 6) as usize }
    pub fn walls(self) -> usize { u16at(self.data, 8) as usize }
    pub fn sectors(self) -> usize { u16at(self.data, 10) as usize }
    pub fn things(self) -> usize { u16at(self.data, 12) as usize }
    pub fn textures(self) -> usize { u16at(self.data, 14) as usize }
    pub fn sprites(self) -> usize { u16at(self.data, 16) as usize }
    pub fn authentic(self) -> bool { u16at(self.data, 26) == 1 }
    pub fn texture_size(self) -> usize { u16at(self.data, 56) as usize }
    pub fn sprite_size(self) -> usize {
        let size = u16at(self.data, 58) as usize;
        if size == 0 { self.texture_size() } else { size }
    }
    pub fn vertex(self, i: u16) -> (f32, f32) {
        let at = self.offset(0) + i as usize * 4;
        (i16at(self.data, at) as f32, i16at(self.data, at + 2) as f32)
    }
    pub fn wall(self, i: usize) -> Wall {
        let b = self.data;
        let at = self.offset(1) + i * 32;
        Wall { a: self.vertex(u16at(b, at)), b: self.vertex(u16at(b, at + 2)),
            front: u16at(b, at + 4), back: u16at(b, at + 6),
            texture: [b[at + 8], b[at + 9], b[at + 10], b[at + 11], b[at + 12], b[at + 13]],
            flags: u16at(b, at + 14), special: u16at(b, at + 16), tag: u16at(b, at + 18),
            offsets: [i16at(b, at + 20), i16at(b, at + 22), i16at(b, at + 24), i16at(b, at + 26)],
            length: u16at(b, at + 28) }
    }
    pub fn sector(self, i: u16) -> Sector {
        let at = self.offset(2) + i as usize * 12;
        Sector { floor: i16at(self.data, at), ceiling: i16at(self.data, at + 2),
            light: self.data[at + 4], special: self.data[at + 5], tag: u16at(self.data, at + 6),
            floor_texture: self.data[at + 8], ceiling_texture: self.data[at + 9] }
    }
    pub fn thing(self, i: usize) -> Thing {
        let at = self.offset(3) + i * 10;
        Thing { x: i16at(self.data, at) as f32, y: i16at(self.data, at + 2) as f32,
            kind: u16at(self.data, at + 4), sector: u16at(self.data, at + 6), sprite: self.data[at + 8], hp: self.data[at + 9] }
    }
    pub fn picture(self, sprite: bool, i: u8) -> (u16, u16, &'a [u8]) {
        let size = if sprite { self.sprite_size() } else { self.texture_size() };
        let stride = 4 + size * size;
        let at = self.offset(if sprite { 5 } else { 4 }) + i as usize * stride;
        (u16at(self.data, at), u16at(self.data, at + 2), &self.data[at + 4..at + stride])
    }
    pub fn colour(self, i: u8) -> u16 { u16at(self.data, self.offset(6) + i as usize * 2) }

    pub fn sector_at(self, x: f32, y: f32) -> Option<u16> {
        let mut bits = [0u32; MAX_SECTORS / 32];
        for i in 0..self.walls() {
            let w = self.wall(i);
            if (w.a.1 > y) != (w.b.1 > y) && x < w.a.0 + (y - w.a.1) * (w.b.0 - w.a.0) / (w.b.1 - w.a.1) {
                bits[w.front as usize / 32] ^= 1 << (w.front % 32);
                if w.back != NONE { bits[w.back as usize / 32] ^= 1 << (w.back % 32); }
            }
        }
        (0..self.sectors()).find(|&i| bits[i / 32] & (1 << (i % 32)) != 0).map(|i| i as u16)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action { Forward, Backward, Left, Right, StrafeLeft, StrafeRight, Fire, Use }

/// < 300 bytes of persistent state, independent of geometry/texture sizes.
pub struct Game {
    pub x: f32,
    pub y: f32,
    pub angle: u8,
    pub sector: u16,
    pub health: u8,
    pub armour: u8,
    pub ammo: u16,
    pub shotgun: bool,
    pub keys: u8,
    pub won: bool,
    pub kills: u16,
    pub flash: u8,
    pub notice: u8,
    pub revision: u32,
    pub last_tick: u32,
    pub last_render: u32,
    hp: [u8; MAX_THINGS],
    removed: [u32; MAX_THINGS / 32],
    doors: [u32; MAX_SECTORS / 32],
    ticks: u8,
}

impl Default for Game { fn default() -> Self { Self::new() } }
impl Game {
    pub const fn new() -> Self {
        Self { x: 0.0, y: 0.0, angle: 0, sector: 0, health: 100, armour: 0, ammo: 50,
            shotgun: false, keys: 0, won: false, kills: 0, flash: 0, notice: 0, revision: 0,
            last_tick: 0, last_render: 0, hp: [0; MAX_THINGS], removed: [0; MAX_THINGS / 32], doors: [0; MAX_SECTORS / 32], ticks: 0 }
    }
    pub fn start(&mut self, level: Level<'_>, now: u32) {
        *self = Self::new();
        self.x = i16at(level.data, 18) as f32;
        self.y = i16at(level.data, 20) as f32;
        self.angle = (u16at(level.data, 22) as u32 * 256 / 360) as u8;
        self.sector = u16at(level.data, 24);
        self.last_tick = now;
        self.last_render = now.wrapping_sub(125);
        for (i, hp) in self.hp.iter_mut().take(level.things()).enumerate() { *hp = level.thing(i).hp; }
        self.revision = 1;
    }
    pub fn gone(&self, i: usize) -> bool { self.removed[i / 32] & (1 << (i % 32)) != 0 }
    fn remove(&mut self, i: usize) { self.removed[i / 32] |= 1 << (i % 32); }
    pub fn open(&self, sector: u16) -> bool { self.doors[sector as usize / 32] & (1 << (sector % 32)) != 0 }
    fn open_door(&mut self, sector: u16) { self.doors[sector as usize / 32] |= 1 << (sector % 32); }
    pub fn ceiling(&self, l: Level<'_>, sector: u16) -> f32 {
        let s = l.sector(sector);
        if self.open(sector) { (s.floor as f32 + 128.0).max(s.ceiling as f32) } else { s.ceiling as f32 }
    }
    pub fn direction(&self) -> (f32, f32) { (sin(self.angle.wrapping_add(64)), sin(self.angle)) }
    pub fn eye(&self, l: Level<'_>) -> f32 { l.sector(self.sector).floor as f32 + 41.0 }
    pub fn blocked(&self, l: Level<'_>, w: Wall) -> bool {
        if w.back == NONE || w.flags & 1 != 0 { return true; }
        let a = l.sector(w.front);
        let b = l.sector(w.back);
        let floor = a.floor.max(b.floor) as f32;
        let ceiling = self.ceiling(l, w.front).min(self.ceiling(l, w.back));
        ceiling - floor < 56.0 || floor - l.sector(self.sector).floor as f32 > 24.0
    }
    fn can_move(&self, l: Level<'_>, x: f32, y: f32) -> bool {
        for i in 0..l.walls() {
            let w = l.wall(i);
            if self.blocked(l, w) && distance2(x, y, w) < RADIUS * RADIUS { return false; }
        }
        l.sector_at(x, y).is_some()
    }
    pub fn visible(&self, l: Level<'_>, x: f32, y: f32) -> bool {
        for i in 0..l.walls() {
            let w = l.wall(i);
            if let Some((t, _)) = intersection(self.x, self.y, x - self.x, y - self.y, w) {
                if t < 1.0 && self.blocked(l, w) { return false; }
            }
        }
        true
    }
    pub fn action(&mut self, l: Level<'_>, action: Action) {
        if self.health == 0 || self.won { return; }
        let (dx, dy) = self.direction();
        let movement = match action {
            Action::Forward => Some((dx * 14.0, dy * 14.0)),
            Action::Backward => Some((-dx * 14.0, -dy * 14.0)),
            Action::StrafeLeft => Some((-dy * 14.0, dx * 14.0)),
            Action::StrafeRight => Some((dy * 14.0, -dx * 14.0)),
            Action::Left => { self.angle = self.angle.wrapping_add(6); None }
            Action::Right => { self.angle = self.angle.wrapping_sub(6); None }
            Action::Fire => { self.fire(l); None }
            Action::Use => { self.use_wall(l); None }
        };
        if let Some((mx, my)) = movement {
            if self.can_move(l, self.x + mx, self.y) { self.x += mx; }
            if self.can_move(l, self.x, self.y + my) { self.y += my; }
            if let Some(sector) = l.sector_at(self.x, self.y) { self.sector = sector; }
            self.pickups(l);
        }
        self.revision = self.revision.wrapping_add(1);
    }
    fn fire(&mut self, l: Level<'_>) {
        if self.ammo == 0 { self.notice = 3; return; }
        self.ammo -= 1;
        self.flash = 2;
        let (dx, dy) = self.direction();
        let mut best = None;
        let mut distance = 1024.0;
        for i in 0..l.things() {
            if self.gone(i) || self.hp[i] == 0 { continue; }
            let t = l.thing(i);
            let (x, y) = (t.x - self.x, t.y - self.y);
            let forward = x * dx + y * dy;
            let side = (x * dy - y * dx).abs();
            if forward > 0.0 && forward < distance && side < (forward * 0.09).max(16.0) && self.visible(l, t.x, t.y) {
                best = Some(i); distance = forward;
            }
        }
        if let Some(i) = best {
            self.hp[i] = self.hp[i].saturating_sub(if self.shotgun { 60 } else { 20 });
            if self.hp[i] == 0 { self.remove(i); self.kills += 1; self.ammo = self.ammo.saturating_add(3); }
        }
    }
    fn use_wall(&mut self, l: Level<'_>) {
        let (dx, dy) = self.direction();
        let mut nearest = 80.0;
        let mut found = None;
        for i in 0..l.walls() {
            let w = l.wall(i);
            if let Some((t, _)) = intersection(self.x, self.y, dx, dy, w) {
                if t < nearest && (w.special != 0 || self.blocked(l, w)) { nearest = t; found = Some(w); }
            }
        }
        let Some(w) = found else { self.notice = 1; return; };
        if matches!(w.special, 11 | 51 | 52 | 124) { self.won = true; return; }
        let key = match w.special { 26 | 32 => 1, 27 | 34 => 2, 28 | 33 => 4, _ => 0 };
        if key != 0 && self.keys & key == 0 { self.notice = 2; return; }
        if w.special == 0 { self.notice = 1; return; }
        if w.tag != 0 {
            for i in 0..l.sectors() { if l.sector(i as u16).tag == w.tag { self.open_door(i as u16); } }
        } else if w.back != NONE {
            let a = l.sector(w.front);
            let b = l.sector(w.back);
            self.open_door(if a.ceiling as i32 - a.floor as i32 <= b.ceiling as i32 - b.floor as i32 { w.front } else { w.back });
        }
        self.notice = 4;
    }
    fn pickups(&mut self, l: Level<'_>) {
        for i in 0..l.things() {
            if self.gone(i) || self.hp[i] != 0 { continue; }
            let t = l.thing(i);
            if (t.x - self.x) * (t.x - self.x) + (t.y - self.y) * (t.y - self.y) > 24.0 * 24.0 { continue; }
            let used = match t.kind {
                2001 => { self.shotgun = true; self.ammo = self.ammo.saturating_add(8); true }
                2007 | 2008 => { self.ammo = self.ammo.saturating_add(10); true }
                2048 | 2049 => { self.ammo = self.ammo.saturating_add(50); true }
                2011 | 2012 | 2014 if self.health < 100 => { self.health = self.health.saturating_add(if t.kind == 2012 { 25 } else if t.kind == 2011 { 10 } else { 1 }).min(100); true }
                2018 | 2019 => { self.armour = 100; true }
                2015 => { self.armour = self.armour.saturating_add(1).min(100); true }
                5 | 6 | 13 => { self.keys |= match t.kind { 5 => 1, 6 => 2, _ => 4 }; true }
                _ => false,
            };
            if used { self.remove(i); }
        }
    }
    /// Four game ticks/second at most; never catch up in a loop after a busy UI.
    pub fn tick(&mut self, l: Level<'_>, now: u32) {
        if now.wrapping_sub(self.last_tick) < 250 { return; }
        let before = (self.flash, self.notice, self.health, self.armour);
        self.last_tick = now;
        self.flash = self.flash.saturating_sub(1);
        self.notice = 0;
        self.ticks = self.ticks.wrapping_add(1);
        if self.health > 0 && !self.won && self.ticks.is_multiple_of(8) {
            let mut hits = 0;
            for i in 0..l.things() {
                if self.gone(i) || self.hp[i] == 0 { continue; }
                let t = l.thing(i);
                let d2 = (t.x - self.x) * (t.x - self.x) + (t.y - self.y) * (t.y - self.y);
                if d2 < 600.0 * 600.0 && self.visible(l, t.x, t.y) { hits += 1; if hits == 3 { break; } }
            }
            let damage = hits * 2 + if matches!(l.sector(self.sector).special & 127, 4 | 5 | 7 | 16) { 3 } else { 0 };
            let absorbed = self.armour.min(damage / 2);
            self.armour -= absorbed;
            self.health = self.health.saturating_sub(damage - absorbed);
        }
        if before != (self.flash, self.notice, self.health, self.armour) {
            self.revision = self.revision.wrapping_add(1);
        }
    }
}

/// Positive ray distance and fraction along a segment, with no square roots.
pub fn intersection(x: f32, y: f32, dx: f32, dy: f32, w: Wall) -> Option<(f32, f32)> {
    let (sx, sy) = (w.b.0 - w.a.0, w.b.1 - w.a.1);
    let den = dx * sy - dy * sx;
    if den.abs() < 0.00001 { return None; }
    let (qx, qy) = (w.a.0 - x, w.a.1 - y);
    let t = (qx * sy - qy * sx) / den;
    let u = (qx * dy - qy * dx) / den;
    (t > 0.01 && (0.0..=1.0).contains(&u)).then_some((t, u))
}
fn distance2(x: f32, y: f32, w: Wall) -> f32 {
    let (dx, dy) = (w.b.0 - w.a.0, w.b.1 - w.a.1);
    let len = dx * dx + dy * dy;
    let t = if len > 0.0 { (((x - w.a.0) * dx + (y - w.a.1) * dy) / len).clamp(0.0, 1.0) } else { 0.0 };
    let (a, b) = (x - w.a.0 - t * dx, y - w.a.1 - t * dy);
    a * a + b * b
}

// Quarter-wave polynomial. Its angle argument is reduced to [-pi/2, pi/2].
// Error is <0.0002 across the 256 heading steps; no libm or lookup-table RAM.
fn sin(angle: u8) -> f32 {
    let q = angle as u16;
    let v = if q <= 64 { q as i16 } else if q <= 192 { 128 - q as i16 } else { q as i16 - 256 };
    let x = v as f32 * (core::f32::consts::PI / 128.0);
    let x2 = x * x;
    x * (1.0 + x2 * (-1.0 / 6.0 + x2 * (1.0 / 120.0 - x2 / 5040.0)))
}

#[cfg(test)]
mod tests;
