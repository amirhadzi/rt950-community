#![cfg(feature = "hacker")]
mod common;
use common::Radio;
use ferrite_core::{keys::Key, msg::RadioCmd};

#[test]
fn handset_survey_observes_and_restores_without_saving_channel_changes() {
    let mut r = Radio::new();
    for slot in 0..3 { r.sim.radio_mut().cmd(RadioCmd::Scan { slot, on: false }); }
    r.sim.app_mut().settings_mut().aprs_mode = false;
    r.wait(400);
    let f = r.sim.app().tuned_freq(r.sim.app().active());
    r.run("menu 0 3 9; press 6");
    assert!(r.has("Survey"));
    r.press(Key::Menu).wait(1600);
    assert!(r.sim.app().survey_running(), "{}", r.text());
    assert!(r.has("Sequential passes"));
    assert!(r.has("Last sample"));
    r.press(Key::Hash);
    assert!(r.has("Observed"));
    assert!(r.sim.app().survey_running(), "changing view must not stop reception");
    r.press(Key::Hash);
    assert!(r.has("Sequential passes"));
    let mut line = ferrite_app::term::cmd::Line::new();
    assert!(r.sim.app().survey_line(1, &mut line));
    let row = core::str::from_utf8(line.as_bytes()).unwrap();
    assert!(!row.contains("\"observed_ms\":0,"), "{row}");
    assert_eq!(r.sim.app().tuned_freq(r.sim.app().active()), f);
    if let Some(path) = std::env::var_os("RT950_SURVEY_SHOT") {
        let pixels = r.sim.screen_rgb();
        let rgb: Vec<u8> = pixels.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8]).collect();
        let file = std::fs::File::create(path).unwrap();
        let mut encoder = png::Encoder::new(file, 240, 320);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.write_header().unwrap().write_image_data(&rgb).unwrap();
    }
    r.press(Key::Exit).wait(200);
    assert!(!r.sim.app().survey_running());
    assert_eq!(r.sim.radio().live.slots[r.sim.app().active() as usize].freq, f);
    r.hold(Key::Exit);
    assert_eq!(r.screen(), "Home");
}
