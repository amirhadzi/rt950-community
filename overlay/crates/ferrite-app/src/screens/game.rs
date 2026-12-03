//! Hidden, optional original Doom-map player. Hold 9 on About to enter.
use super::shared::*;
use super::{Cx, Hints, View};
use crate::chan::ChannelStore;
use crate::doom::{Action, Level};
use crate::keys::{KeyEvent, Press};
use crate::{App, Screen};
use ferrite_core::keys::Key;
use ferrite_core::msg::LiveAll;
use ferrite_ui::assets::*;
use ferrite_ui::gfx::*;
use ferrite_ui::panel::Panel;
use ferrite_ui::text::Buf;
use ferrite_ui::widgets as w;
use ufmt::uwrite;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct GameScreen;

pub fn enter(app: &mut App) {
    let Some(level) = Level::checked(crate::doom::PACK) else {
        app.show_toast(b"Game assets invalid", b"", false);
        return;
    };
    app.game.start(level, app.now);
    app.push_back();
    app.screen = Screen::Game(GameScreen);
}

impl View for GameScreen {
    fn name(self) -> &'static str { if Level::current().authentic() { "E1M1" } else { "Test room" } }
    fn own_arrows(self) -> bool { true }
    fn timeout(self) -> Option<u32> { None }
    fn key(self, app: &mut App, e: KeyEvent, _: &impl ChannelStore) {
        if !matches!(e.press, Press::Short | Press::Repeat) { return; }
        let action = match e.key {
            Key::Exit => { app.back(); return; }
            Key::Up | Key::Digit(2) => Action::Forward,
            Key::Down | Key::Digit(8) => Action::Backward,
            Key::Left | Key::Digit(4) => Action::Left,
            Key::Right | Key::Digit(6) => Action::Right,
            Key::Digit(1) => Action::StrafeLeft,
            Key::Digit(3) => Action::StrafeRight,
            Key::Digit(5) => Action::Fire,
            Key::Menu => Action::Use,
            Key::Hash if app.game.health == 0 || app.game.won => { app.game.start(Level::current(), app.now); return; }
            _ => return,
        };
        app.game.action(Level::current(), action);
    }
    fn knob(self, app: &mut App, d: i32, _: &impl ChannelStore) {
        if d != 0 { app.game.action(Level::current(), if d > 0 { Action::Right } else { Action::Left }); }
    }
    // PTT keeps its normal radio meaning: it leaves this screen through the
    // standard transmit path. Game controls never issue a radio command.
    fn tick(self, app: &mut App, _: &LiveAll) { app.game.tick(Level::current(), app.now); }
    fn render(self, app: &mut App, lcd: &mut impl Panel, _: &Cx<impl ChannelStore>) {
        // The pixel renderer cannot be recorded as UI drawing primitives. Reject
        // that tentative pass before mutating timestamps or dirty state, so the
        // existing direct-draw fallback paints the first frame correctly.
        if let Some(record) = lcd.rec() { record.fail(); return; }
        let l = Level::current();
        if app.now.wrapping_sub(app.game.last_render) < 125 { return; }
        if !app.dirty(R_TOP, app.game.revision) { return; }
        if !crate::doom::render::draw(lcd, l, &app.game) {
            // Do not mark an interrupted frame complete.
            app.drawn.hash[R_TOP] = FRESH;
            return;
        }
        app.game.last_render = app.now;
        crate::doom::render::sprite(lcd, l, if app.game.shotgun { 3 } else if app.game.flash != 0 { 1 } else { 0 }, 84, 132, 72, 68);
        lcd.fill(0, 200, 240, 48, 0x8410);
        lcd.fill(0, 200, 240, 2, 0xC618);
        crate::doom::render::sprite(lcd, l, 2, 100, 204, 40, 40);
        let mut health = Buf::<16>::new();
        let mut ammo = Buf::<16>::new();
        let mut armour = Buf::<16>::new();
        let _ = uwrite!(health, "{}%", app.game.health);
        let _ = uwrite!(ammo, "{}", app.game.ammo);
        let _ = uwrite!(armour, "{}%", app.game.armour);
        for (x, width, value, label) in [(4, 44, ammo.as_bytes(), b"AMMO".as_slice()),
            (48, 50, health.as_bytes(), b"HEALTH".as_slice()), (146, 88, armour.as_bytes(), b"ARMOUR".as_slice())] {
            w::field(lcd, x, width, 203, 226, 222, value, &w::st(&UI_15B, 0xD000, 0x8410, Align::Center));
            w::field(lcd, x, width, 228, 246, 241, label, &w::st(&UI_12, 0xFFFF, 0x8410, Align::Center));
        }
        lcd.fill(0, 248, 240, 52, BG);
        let message = if app.game.won { b"E1M1 complete - # restart".as_slice() }
            else if app.game.health == 0 { b"You died - # restart" }
            else { match app.game.notice { 1 => b"Nothing to open".as_slice(), 2 => b"A key is needed", 3 => b"Out of ammo", 4 => b"Door opened", _ => b"Arrows move / turn  1/3 strafe" } };
        w::field(lcd, 4, 232, 251, 269, 265, message, &w::st(&UI_12, TEXT, BG, Align::Center));
        let footer = if l.authentic() { b"E1M1 - compact map player".as_slice() } else { b"Original test level / no WAD" };
        w::field(lcd, 4, 232, 274, 294, 289, footer, &w::st(&UI_12, SUB, BG, Align::Center));
    }
    fn hints(self, _: &App) -> Hints { Hints::new(&[("5", "Fire"), ("OK", "Use"), ("BACK", "Exit")]) }
}
