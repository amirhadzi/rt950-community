use super::*;
use crate::chan::Table;
use crate::keys::{KeyEvent, Press};
use crate::screens::{game::GameScreen, info::{Info, Page}, View};
use crate::{App, Screen};
use ferrite_core::keys::Key;
use ferrite_core::msg::{Device, LiveAll, RadioCmd};
use ferrite_ui::fb::FrameBuffer;

fn fixture() -> Level<'static> { Level::checked(include_bytes!("demo.r95")).unwrap() }

#[test]
fn bounded_state_and_valid_pack() {
    std::println!("Game state: {} bytes; asset pack: {} bytes", core::mem::size_of::<Game>(), PACK.len());
    assert!(core::mem::size_of::<Game>() <= 320);
    assert_eq!(fixture().sector_at(64.0, 64.0), Some(0));
    assert_eq!(fixture().sector_at(136.0, 64.0), Some(1));
    assert_eq!(fixture().sector_at(220.0, 64.0), Some(2));
    assert_eq!(fixture().sector_at(-20.0, 64.0), None);
    assert!(Level::checked(PACK).is_some());
}

#[test]
fn private_level_has_route_to_exit_after_doors_open() {
    // With a private E1M1 pack, check that the collision/step rules admit a route
    // from the real start to a real exit. Door activation itself is covered by
    // the synthetic interaction test; this graph test opens closed sectors.
    let l = Level::current();
    if !l.authentic() { return; }
    let mut g = Game::new();
    g.start(l, 0);
    for i in 0..l.sectors() {
        let s = l.sector(i as u16);
        if s.ceiling - s.floor < 56 { g.open_door(i as u16); }
    }
    let start = (g.x as i32, g.y as i32);
    let mut queue = std::collections::VecDeque::from([start]);
    let mut visited = std::collections::HashSet::from([start]);
    let mut complete = false;
    while let Some((x, y)) = queue.pop_front() {
        assert!(visited.len() < 200_000, "bounded path search");
        g.x = x as f32; g.y = y as f32;
        g.sector = l.sector_at(g.x, g.y).unwrap();
        for i in 0..l.walls() {
            let w = l.wall(i);
            if !matches!(w.special, 11 | 51 | 52 | 124) { continue; }
            let dx = (w.a.0 + w.b.0) * 0.5 - g.x;
            let dy = (w.a.1 + w.b.1) * 0.5 - g.y;
            if dx * dx + dy * dy > 75.0 * 75.0 { continue; }
            g.angle = ((dy.atan2(dx) * 128.0 / core::f32::consts::PI) as i32).rem_euclid(256) as u8;
            g.action(l, Action::Use);
            if g.won { complete = true; break; }
        }
        if complete { break; }
        for (dx, dy) in [(16, 0), (-16, 0), (0, 16), (0, -16)] {
            let p = (x + dx, y + dy);
            if !visited.contains(&p) && g.can_move(l, p.0 as f32, p.1 as f32) {
                visited.insert(p); queue.push_back(p);
            }
        }
    }
    std::println!("Private level: reached exit after visiting {} walkable positions", visited.len());
    assert!(complete, "imported level must be traversable to its exit");
}

#[test]
fn malformed_pack_never_reaches_renderer() {
    let bytes = include_bytes!("demo.r95");
    for end in 0..bytes.len() { assert!(Level::checked(&bytes[..end]).is_none()); }
    let mut bad = bytes.to_vec();
    bad[28] = 0;
    assert!(Level::checked(&bad).is_none());
    bad.copy_from_slice(bytes);
    let wall = u32at(&bad, 32);
    bad[wall..wall + 2].copy_from_slice(&65535u16.to_le_bytes());
    assert!(Level::checked(&bad).is_none());
    bad.copy_from_slice(bytes);
    bad[58..60].copy_from_slice(&8u16.to_le_bytes());
    assert!(Level::checked(&bad).is_none(), "unsupported sprite resolution");
    bad[58..60].copy_from_slice(&16u16.to_le_bytes());
    assert!(Level::checked(&bad).is_none(), "sprite size must match section boundaries");
}

#[test]
fn independent_sprite_size_preserves_hud_and_renders_world() {
    let original = fixture();
    let mut bytes = original.data[..original.offset(4)].to_vec();
    for i in 0..original.textures() {
        let (width, height, pixels) = original.picture(false, i as u8);
        bytes.extend_from_slice(&width.to_le_bytes());
        bytes.extend_from_slice(&height.to_le_bytes());
        for y in 0..16 {
            for x in 0..16 { bytes.push(pixels[y * 2 * 32 + x * 2]); }
        }
    }
    let sprites = bytes.len();
    bytes.extend_from_slice(&original.data[original.offset(5)..]);
    let palette = sprites + original.sprites() * (4 + 32 * 32);
    bytes[48..52].copy_from_slice(&(sprites as u32).to_le_bytes());
    bytes[52..56].copy_from_slice(&(palette as u32).to_le_bytes());
    bytes[56..58].copy_from_slice(&16u16.to_le_bytes());
    bytes[58..60].copy_from_slice(&32u16.to_le_bytes());
    let mixed = Level::checked(&bytes).expect("independent sprite stride is valid");
    assert_eq!(original.sprite_size(), 32, "zero means legacy texture size");
    assert_eq!((mixed.texture_size(), mixed.sprite_size()), (16, 32));
    assert_eq!(mixed.picture(false, 0).2.len(), 256);
    assert_eq!(mixed.picture(true, 0).2.len(), 1024);
    let mut a = FrameBuffer::new();
    let mut b = FrameBuffer::new();
    render::sprite(&mut a, original, 0, 80, 100, 64, 64);
    render::sprite(&mut b, mixed, 0, 80, 100, 64, 64);
    assert_eq!(a.px, b.px, "world texture size must not alter weapon/HUD pixels");
    let mut game = Game::new();
    game.start(mixed, 0);
    game.x = 170.0;
    game.sector = 2;
    // Give the legacy pack exactly the same world samples at double resolution,
    // leaving its sprite section untouched. The complete view must then match,
    // including the nearby enemy billboard and its transparent outline.
    let mut reference = original.data.to_vec();
    for i in 0..original.textures() {
        let at = original.offset(4) + i * (4 + 32 * 32) + 4;
        let pixels = mixed.picture(false, i as u8).2;
        for y in 0..32 {
            for x in 0..32 { reference[at + y * 32 + x] = pixels[y / 2 * 16 + x / 2]; }
        }
    }
    assert!(render::draw(&mut a, Level::checked(&reference).unwrap(), &game));
    assert!(render::draw(&mut b, mixed, &game), "world billboards use their own stride too");
    assert_eq!(a.px, b.px, "mixed world detail preserves complete billboard sampling");
}

#[test]
fn collision_door_pickup_shoot_and_exit() {
    let l = fixture();
    let mut g = Game::new();
    g.start(l, 0);
    for _ in 0..12 { g.action(l, Action::Forward); }
    assert!(g.x < 128.0, "closed door blocks movement");
    assert!(!g.visible(l, 208.0, 64.0));
    g.action(l, Action::Use);
    assert!(g.open(1));
    for _ in 0..4 { g.action(l, Action::Forward); }
    assert_eq!(g.sector, 2);
    assert!(g.shotgun, "actual pickup changes weapon");
    assert!(g.visible(l, 208.0, 64.0));
    g.action(l, Action::Fire);
    assert_eq!(g.kills, 1);
    let ammo = g.ammo;
    g.action(l, Action::Fire);
    assert_eq!(g.kills, 1, "dead target cannot award another kill");
    assert_eq!(g.ammo, ammo - 1);
    for _ in 0..8 { g.action(l, Action::Forward); }
    g.action(l, Action::Use);
    assert!(g.won, "exit switch completes the map");
}

#[test]
fn enemies_cannot_fire_through_closed_door_and_tick_does_not_catch_up() {
    let l = fixture();
    let mut g = Game::new();
    g.start(l, u32::MAX - 2000);
    for n in 1..=16 { g.tick(l, (u32::MAX - 2000).wrapping_add(n * 250)); }
    assert_eq!(g.health, 100);
    g.x = 100.0;
    g.action(l, Action::Use);
    for n in 1..=8 { g.tick(l, 2000 + n * 250); }
    assert!(g.health < 100);
    let hp = g.health;
    g.tick(l, 1_000_000);
    assert_eq!(g.health, hp, "missed UI time is not replayed as attacks");
}

#[test]
fn screen_unlock_gameplay_and_exit_never_emit_tx() {
    let store = Table { zones: &[], channels: &[] };
    let mut app = App::new(crate::tests::set(), crate::tests::alert());
    while app.pop_cmd().is_some() {}
    app.screen = Screen::Info(Info { page: Page::About });
    Info { page: Page::About }.key(&mut app, KeyEvent { key: Key::Digit(9), press: Press::Long }, &store);
    assert!(matches!(app.screen, Screen::Game(_)));
    for key in [Key::Digit(5), Key::Up, Key::Menu] {
        GameScreen.key(&mut app, KeyEvent { key, press: Press::Short }, &store);
    }
    while let Some(command) = app.pop_cmd() { assert!(!matches!(command, RadioCmd::Transmit { on: true, .. } | RadioCmd::TransmitData { on: true, .. })); }
    GameScreen.key(&mut app, KeyEvent { key: Key::Exit, press: Press::Short }, &store);
    assert!(matches!(app.screen, Screen::Info(Info { page: Page::About })));
}

#[test]
fn game_screen_renders_inside_content_and_can_write_private_preview() {
    let store = Table { zones: &[], channels: &[] };
    let mut app = App::new(crate::tests::set(), crate::tests::alert());
    crate::screens::game::enter(&mut app);
    let mut fb = FrameBuffer::new();
    ferrite_ui::clipcheck::start();
    app.render(&mut fb, &LiveAll::default(), &Device::default(), &store);
    let clips = ferrite_ui::clipcheck::take();
    ferrite_ui::clipcheck::stop();
    assert!(clips.is_empty(), "{}", ferrite_ui::clipcheck::report(&clips));
    assert!(fb.px[20 * 240..200 * 240].windows(2).filter(|w| w[0] != w[1]).count() > 100);
    if let Ok(path) = std::env::var("RT950_GAME_PREVIEW") { fb.write_ppm(std::path::Path::new(&path)).unwrap(); }
}
