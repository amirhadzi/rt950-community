//! The quality view is reachable without entering an exclusive receive tool.
mod common;
use common::Radio;
use ferrite_app::Screen;
use ferrite_core::{keys::Key, msg::RadioCmd};

#[test]
fn quality_menu_preserves_reception_and_saved_settings() {
    let mut r = Radio::new();
    r.run("menu 0 4 2 2; press OK; home; wait 1s");
    let before = *r.sim.app().settings();
    let frequencies: [u32; 3] = core::array::from_fn(|s| r.sim.app().tuned_freq(s as u8));
    r.take_cmds();

    r.menu("0 4 2 7").wait(300);
    assert!(matches!(r.sim.app().screen(), Screen::RxQuality(_)), "{}", r.text());
    r.knob(1).press(Key::Menu).knob(1).wait(500);
    assert!(matches!(r.sim.app().screen(), Screen::RxQuality(_)));
    assert_eq!(*r.sim.app().settings(), before);
    for (slot, frequency) in frequencies.into_iter().enumerate() {
        assert_eq!(r.sim.app().tuned_freq(slot as u8), frequency);
    }
    for command in r.take_cmds() {
        assert!(!matches!(command,
            RadioCmd::TuneSlot { .. } | RadioCmd::Watch(_)
            | RadioCmd::Transmit { on: true, .. }
            | RadioCmd::TransmitData { on: true, .. }), "{command:?}");
    }

    r.home();
    assert_eq!(r.screen(), "Home");
    assert_eq!(*r.sim.app().settings(), before);
}

#[cfg(feature = "hacker")]
#[test]
fn signals_shortcut_opens_the_same_quality_view() {
    let mut r = Radio::new();
    r.run("menu 0 3 9; press 7");
    assert!(matches!(r.sim.app().screen(), Screen::RxQuality(_)), "{}", r.text());
    r.hold(Key::Exit);
    assert_eq!(r.screen(), "Home");
}
