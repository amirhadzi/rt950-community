//! Column renderer: original geometry, sector heights, palette textures and
//! billboard sprites. One 180-pixel colour/depth column; no full framebuffer.
use super::{Game, Level, intersection, NONE};
use ferrite_ui::panel::Panel;

pub const TOP: i32 = 20;
pub const HEIGHT: usize = 180;
const COLUMNS: usize = 80;
const SCALE: f32 = 120.0;

fn project(z: f32, eye: f32, distance: f32) -> i32 {
    (HEIGHT as f32 * 0.5 - (z - eye) * SCALE / distance.max(0.1)) as i32
}

fn shade(c: u16, light: u8, distance: f32) -> u16 {
    let light = (light as u32).max(96);
    let factor = if distance > 1200.0 { light * 3 / 5 } else if distance > 600.0 { light * 4 / 5 } else { light };
    let r = ((c >> 11) as u32 * factor / 255) as u16;
    let g = (((c >> 5) & 63) as u32 * factor / 255) as u16;
    let b = ((c & 31) as u32 * factor / 255) as u16;
    (r << 11) | (g << 5) | b
}

struct Column {
    colours: [u16; HEIGHT],
    depth: [u16; HEIGHT],
}

impl Column {
    fn new() -> Self { Self { colours: [0; HEIGHT], depth: [u16::MAX; HEIGHT] } }
    fn clear(&mut self) {
        // A fallback beyond the bounded visible-portal list.
        self.colours[..HEIGHT / 2].fill(0x3186);
        self.colours[HEIGHT / 2..].fill(0x4208);
        self.depth.fill(u16::MAX);
    }
    #[allow(clippy::too_many_arguments)]
    fn planes(&mut self, l: Level<'_>, game: &Game, sector: u16, near: f32, far: f32, dx: f32, dy: f32, camera: f32) {
        let s = l.sector(sector);
        let eye = game.eye(l);
        let floor = s.floor as f32;
        let ceiling = game.ceiling(l, sector);
        for y in 0..HEIGHT {
            let below = y >= HEIGHT / 2;
            let z = if below { floor } else { ceiling };
            let denominator = HEIGHT as f32 * 0.5 - y as f32 - 0.5;
            let t = (z - eye) * SCALE / denominator;
            if t <= near || t >= far || t <= 0.01 { continue; }
            let depth = (t * 8.0).clamp(0.0, 65534.0) as u16;
            if depth >= self.depth[y] { continue; }
            let sky = !below && s.special & 128 != 0;
            let side = l.texture_size();
            let (w, h, texture) = l.picture(false, if below { s.floor_texture } else { s.ceiling_texture });
            let (tx, ty) = if sky {
                // Scrolling sky panorama from the private WAD's SKY1 texture.
                (((game.angle as i32 * side as i32 / 64 + (camera * (side / 4) as f32) as i32).rem_euclid(side as i32)) as usize,
                 (y * side / (HEIGHT / 2)).min(side - 1))
            } else {
                (((game.x + dx * t) as i32).rem_euclid(w as i32) as usize * side / w as usize,
                 ((-(game.y + dy * t)) as i32).rem_euclid(h as i32) as usize * side / h as usize)
            };
            let colour = l.colour(texture[ty * side + tx]);
            self.colours[y] = if sky { colour } else { shade(colour, s.light, t) };
            self.depth[y] = depth;
        }
    }
    #[allow(clippy::too_many_arguments)]
    fn wall(&mut self, l: Level<'_>, distance: f32, u: f32, bottom: f32, top: f32,
            eye: f32, texture: u8, offset: (i16, i16), light: u8, length: u16) {
        if top <= bottom { return; }
        let y0 = project(top, eye, distance).max(0);
        let y1 = project(bottom, eye, distance).min(HEIGHT as i32);
        if y0 >= y1 { return; }
        let side = l.texture_size();
        let (tw, th, tex) = l.picture(false, texture);
        let tx = (((u * length as f32) as i32 + offset.0 as i32).rem_euclid(tw as i32) * side as i32 / tw as i32) as usize;
        let z = (distance * 8.0).clamp(0.0, 65534.0) as u16;
        for y in y0..y1 {
            let i = y as usize;
            if z >= self.depth[i] { continue; }
            let world_z = eye + (HEIGHT as f32 * 0.5 - y as f32) * distance / SCALE;
            let ty = (((top - world_z) as i32 + offset.1 as i32).rem_euclid(th as i32) * side as i32 / th as i32) as usize;
            self.colours[i] = shade(l.colour(tex[ty * side + tx]), light, distance);
            self.depth[i] = z;
        }
    }
}

/// Returns false if a pending key interrupted the frame. Call again next UI pass.
/// Radio/DSP interrupts pre-empt this thread-mode work throughout.
pub fn draw(lcd: &mut impl Panel, l: Level<'_>, game: &Game) -> bool {
    if lcd.text_only() { return true; }
    let (forward_x, forward_y) = game.direction();
    let eye = game.eye(l);
    let mut column = Column::new();
    for screen_x in 0..COLUMNS {
        if screen_x % 4 == 0 && lcd.input_pending() { return false; }
        column.clear();
        let camera = (screen_x as f32 + 0.5) * (2.0 / COLUMNS as f32) - 1.0;
        let (dx, dy) = (forward_x + forward_y * camera, forward_y - forward_x * camera);
        let mut crossings = [(f32::MAX, 0u16); 24];
        let mut count = 0usize;
        for i in 0..l.walls() {
            let wall = l.wall(i);
            let Some((t, u)) = intersection(game.x, game.y, dx, dy, wall) else { continue; };
            let mut pos = 0;
            while pos < count && crossings[pos].0 <= t { pos += 1; }
            if pos < crossings.len() {
                let end = count.min(crossings.len() - 1);
                for k in (pos..end).rev() { crossings[k + 1] = crossings[k]; }
                crossings[pos] = (t, i as u16);
                count = (count + 1).min(crossings.len());
            }
            let front = (wall.b.0 - wall.a.0) * (game.y - wall.a.1) - (wall.b.1 - wall.a.1) * (game.x - wall.a.0) <= 0.0;
            let (near, far, tex, offset, u) = if front || wall.back == NONE {
                (wall.front, wall.back, 0, (wall.offsets[0], wall.offsets[1]), u)
            } else { (wall.back, wall.front, 3, (wall.offsets[2], wall.offsets[3]), 1.0 - u) };
            let a = l.sector(near);
            let ac = game.ceiling(l, near);
            if far == NONE {
                column.wall(l, t, u, a.floor as f32, ac, eye, wall.texture[tex], offset, a.light, wall.length);
            } else {
                let b = l.sector(far);
                let bc = game.ceiling(l, far);
                column.wall(l, t, u, a.floor as f32, b.floor as f32, eye, wall.texture[tex + 1], offset, a.light, wall.length);
                column.wall(l, t, u, bc, ac, eye, wall.texture[tex + 2], offset, a.light, wall.length);
                // Grates/fences retain their middle texture. Transparent patch
                // holes are deliberately opaque in compact wall textures.
                if wall.texture[tex] != 0 {
                    column.wall(l, t, u, a.floor.max(b.floor) as f32, ac.min(bc), eye, wall.texture[tex], offset, a.light, wall.length);
                }
            }
        }
        let mut sector = game.sector;
        let mut previous = 0.0;
        for &(distance, index) in &crossings[..count] {
            if distance <= previous + 0.01 { continue; }
            let wall = l.wall(index as usize);
            if wall.front != sector && wall.back != sector { continue; }
            column.planes(l, game, sector, previous, distance, dx, dy, camera);
            let next = if wall.front == sector { wall.back } else { wall.front };
            if next == NONE { break; }
            sector = next;
            previous = distance;
        }
        // Billboards are depth tested against the actual projected wall spans.
        let px = (screen_x * 3 + 1) as f32;
        for i in 0..l.things() {
            if game.gone(i) { continue; }
            let thing = l.thing(i);
            let (x, y) = (thing.x - game.x, thing.y - game.y);
            let distance = x * forward_x + y * forward_y;
            if distance <= 5.0 { continue; }
            let side = x * forward_y - y * forward_x;
            let side_len = l.texture_size();
            let (w, h, sprite) = l.picture(true, thing.sprite);
            let centre = 120.0 + side * SCALE / distance;
            let width = w as f32 * SCALE / distance;
            let left = centre - width * 0.5;
            if px < left || px >= left + width { continue; }
            let floor = l.sector(thing.sector).floor as f32;
            let top = project(floor + h as f32, eye, distance);
            let bottom = project(floor, eye, distance);
            let height = bottom - top;
            if height <= 0 { continue; }
            let sx = ((px - left) * side_len as f32 / width).clamp(0.0, (side_len - 1) as f32) as usize;
            let z = (distance * 8.0).clamp(0.0, 65534.0) as u16;
            for sy in top.max(0)..bottom.min(HEIGHT as i32) {
                let idx = sy as usize;
                if z >= column.depth[idx] { continue; }
                let ty = ((sy - top) * side_len as i32 / height).clamp(0, side_len as i32 - 1) as usize;
                let colour = sprite[ty * side_len + sx];
                if colour != 255 {
                    column.colours[idx] = shade(l.colour(colour), l.sector(thing.sector).light, distance);
                    column.depth[idx] = z;
                }
            }
        }
        // A vertical strip is repeated horizontally. Rows are sent as solid runs,
        // with one LCD window per column. Neither a scanline nor a complete
        // screen buffer is needed, and texture detail adds no window commands.
        let x = screen_x as i32 * 3;
        lcd.window(x, TOP, x + 2, TOP + HEIGHT as i32 - 1);
        let mut row = 0;
        while row < HEIGHT {
            let colour = column.colours[row];
            let start = row;
            row += 1;
            while row < HEIGHT && column.colours[row] == colour { row += 1; }
            lcd.push(colour, ((row - start) * 3) as u32);
        }
    }
    true
}

/// A tiny imported sprite over the already drawn scene/HUD. Transparency leaves
/// the background intact. Coordinates are clipped to the screen content region.
pub fn sprite(lcd: &mut impl Panel, l: Level<'_>, id: u8, x: i32, y: i32, w: i32, h: i32) {
    if lcd.text_only() { return; }
    let side = l.texture_size() as i32;
    let (_, _, pixels) = l.picture(true, id);
    for sy in 0..h {
        let py = y + sy;
        if !(20..300).contains(&py) { continue; }
        for sx in 0..w {
            let px = x + sx;
            if !(0..240).contains(&px) { continue; }
            let c = pixels[(sy * side / h) as usize * side as usize + (sx * side / w) as usize];
            if c != 255 { lcd.window(px, py, px, py); lcd.push(l.colour(c), 1); }
        }
    }
}
