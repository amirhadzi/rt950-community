//! The real receive recipes and route predicate on the existing recording bus.
//! These checks establish register selection and restoration, not analogue gain.

use super::*;
use crate::mock::RecBus;
use bk4829::reg;
use ferrite_core::audioout::slot_source;
use ferrite_core::digital::{flat_receive, RxMode};

/// Data receive levels leave ADC headroom; the D-STAR setting still needs live validation.
const DSTAR_GAIN: u16 = if cfg!(feature = "dstar-data") { 0xB1F3 } else { 0xB1FF };
const C4FM_GAIN: u16 = if cfg!(feature = "c4fm-data") { 0xB1F3 } else { 0xB1FC };

fn route(source: u32, slot: u8, freq: u32, am: bool) -> Option<RxMode> {
    flat_receive(source, slot, freq, am).then_some(RxMode::Dstar)
}

fn setup(data: bool, am: bool) -> RxSetup {
    RxSetup { freq: mhz(433), narrow: false, am, rx_tone: 0, rx_tail: false, data }
}

fn receiver(s: &RxSetup) -> Bk4829<RecBus> {
    let mut bus = RecBus::new();
    bus.regs[0x28] = 0x0B40;
    bus.regs[0x73] = 0x4682;
    let mut bk = Bk4829::new(bus);
    tune(&mut bk, s);
    rx_data(&mut bk, s.data);
    bk
}

#[test]
fn gain_changes_only_gain_fields_for_the_exact_flat_route() {
    let s = setup(true, false);
    let mut bk = receiver(&s);
    let before = bk.release();
    let regs = before.regs;
    let writes = before.writes.len();
    bk = Bk4829::new(before);
    rx_digital_gain(&mut bk, route(slot_source(1, s.freq), 1, s.freq, s.am));
    let after = bk.release();
    assert_eq!(&after.writes[writes..], &[(reg::AF_GAIN, DSTAR_GAIN)]);
    assert_eq!((regs[reg::AF_GAIN as usize] >> 4) & 63, 43);
    assert_eq!((after.regs[reg::AF_GAIN as usize] >> 4) & 63, 31);
    assert_eq!(after.regs[reg::AF_GAIN as usize] & !0x03FF, regs[reg::AF_GAIN as usize] & !0x03FF);
    for (r, (&old, &new)) in regs.iter().zip(&after.regs).enumerate() {
        if r != reg::AF_GAIN as usize { assert_eq!(new, old, "register {r:02x}"); }
    }
    assert_eq!(after.regs[reg::AF_FILTERS as usize], 0x0500);
}

#[test]
fn gain_rejects_other_slot_frequency_am_and_no_request() {
    let s = setup(true, false);
    let requested = slot_source(1, s.freq);
    for (request, slot, freq, am) in [(requested, 0, s.freq, false),
        (requested, 1, s.freq + 1, false), (requested, 1, s.freq, true),
        (requested, 3, s.freq, false), (0, 1, s.freq, false)] {
        let mut bk = receiver(&RxSetup { freq, am, ..s });
        rx_digital_gain(&mut bk, route(request, slot, freq, am));
        assert_eq!(bk.read(reg::AF_GAIN), 0xB2BF);
        assert_eq!(bk.read(reg::AF_FILTERS), 0x0500);
    }
}

#[test]
fn gain_selection_does_not_change_the_other_chip() {
    let s = setup(true, false);
    let requested = slot_source(1, s.freq);
    let mut first = receiver(&s);
    let mut second = receiver(&s);
    rx_digital_gain(&mut first, route(requested, 0, s.freq, false));
    rx_digital_gain(&mut second, route(requested, 1, s.freq, false));
    assert_eq!(first.read(reg::AF_GAIN), 0xB2BF);
    assert_eq!(second.read(reg::AF_GAIN), DSTAR_GAIN);
    rx_digital_gain(&mut second, route(0, 1, s.freq, false));
    assert_eq!(first.read(reg::AF_GAIN), 0xB2BF);
    assert_eq!(second.read(reg::AF_GAIN), 0xB2BF);
}

#[test]
fn gain_restores_stock_on_digital_to_aprs_light_retune() {
    let digital = setup(true, false);
    for same in [true, false] {
        let mut bk = receiver(&digital);
        rx_digital_gain(&mut bk, Some(RxMode::Dstar));
        let aprs = RxSetup { freq: digital.freq + if same { 0 } else { 1250 }, ..digital };
        let order = rx_order(Some(same), true, Some(&digital), &aprs, false);
        assert_eq!(order, RxOrder::Light { mute: !same });
        rx_retune(&mut bk, order, Some(&digital), &aprs, None);
        // Both routes are data=true, so neither the light recipe nor rx_data resets gain.
        assert_eq!(bk.read(reg::AF_GAIN), DSTAR_GAIN);
        rx_digital_gain(&mut bk, route(0, 1, aprs.freq, aprs.am));
        assert_eq!(bk.read(reg::AF_GAIN), 0xB2BF);
        assert_eq!(bk.read(reg::AF_FILTERS), 0x0500);
        assert_eq!(bk.read(0x28), 0x0A40);
        assert_eq!(bk.read(0x73), 0x4692);
    }
}

#[test]
fn gain_restores_stock_and_filters_on_fm_and_am_changed_retunes() {
    let digital = setup(true, false);
    for am in [false, true] {
        let mut bk = receiver(&digital);
        rx_digital_gain(&mut bk, Some(RxMode::Dstar));
        let next = setup(false, am);
        let order = rx_order(Some(true), true, Some(&digital), &next, true);
        assert_eq!(order, RxOrder::Changed);
        rx_retune(&mut bk, order, Some(&digital), &next, None);
        rx_data(&mut bk, next.data);
        rx_digital_gain(&mut bk, route(0, 1, next.freq, next.am));
        assert_eq!(bk.read(reg::AF_GAIN), 0xB2BF);
        assert_eq!(bk.read(reg::AF_FILTERS), if am { 0x0500 } else { 0 });
        assert_eq!(bk.read(0x28), 0x0B40);
        assert_eq!(bk.read(0x73), 0x4682);
    }
}

#[test]
fn gain_reapplies_after_sleep_and_all_retune_orders() {
    let s = setup(true, false);
    let requested = slot_source(1, s.freq);
    let mut bk = receiver(&s);
    rx_digital_gain(&mut bk, Some(RxMode::Dstar));
    sleep_begin(&mut bk);
    tune(&mut bk, &s);
    assert_eq!(bk.read(reg::AF_GAIN), 0xB2BF);
    for order in [RxOrder::Full, RxOrder::Changed, RxOrder::Light { mute: false }] {
        rx_retune(&mut bk, order, Some(&s), &s, None);
        rx_digital_gain(&mut bk, route(requested, 1, s.freq, s.am));
        assert_eq!(bk.read(reg::AF_GAIN), DSTAR_GAIN);
        assert_eq!(bk.read(reg::AF_FILTERS), 0x0500);
    }
}

#[test]
fn c4fm_attenuates_only_the_af_dac_field_and_same_frequency_mode_changes_restore_it() {
    let s = setup(true, false);
    let mut bk = receiver(&s);
    rx_digital_gain(&mut bk, Some(RxMode::Dstar));
    for mode in [RxMode::Dstar, RxMode::C4fm, RxMode::Dstar, RxMode::C4fm] {
        let order = rx_order(Some(true), true, Some(&s), &s, false);
        assert_eq!(order, RxOrder::Light { mute: false });
        rx_retune(&mut bk, order, Some(&s), &s, None);
        let before = bk.release();
        let regs = before.regs;
        let writes = before.writes.len();
        bk = Bk4829::new(before);
        rx_digital_gain(&mut bk, Some(mode));
        let after = bk.release();
        let expected = if mode == RxMode::C4fm { C4FM_GAIN } else { DSTAR_GAIN };
        assert_eq!(&after.writes[writes..], &[(reg::AF_GAIN, expected)]);
        for (r, (&old, &new)) in regs.iter().zip(&after.regs).enumerate() {
            if r == reg::AF_GAIN as usize { assert_eq!(old & !15, new & !15); }
            else { assert_eq!(old, new, "register {r:02x}"); }
        }
        bk = Bk4829::new(after);
    }
}

#[test]
fn c4fm_restores_stock_on_aprs_fm_am_and_after_sleep() {
    let digital = setup(true, false);
    for (data, am, same) in [(true, false, true), (true, false, false), (false, false, true), (false, true, true)] {
        let mut bk = receiver(&digital);
        rx_digital_gain(&mut bk, Some(RxMode::C4fm));
        let next = RxSetup { freq: digital.freq + if same { 0 } else { 1250 }, data, am, ..digital };
        let order = rx_order(Some(same), true, Some(&digital), &next, true);
        rx_retune(&mut bk, order, Some(&digital), &next, None);
        rx_data(&mut bk, data);
        rx_digital_gain(&mut bk, None);
        assert_eq!(bk.read(reg::AF_GAIN), 0xB2BF);
    }
    for order in [RxOrder::Full, RxOrder::Changed, RxOrder::Light { mute: false }] {
        let mut bk = receiver(&digital);
        rx_digital_gain(&mut bk, Some(RxMode::C4fm));
        sleep_begin(&mut bk);
        tune(&mut bk, &digital);
        assert_eq!(bk.read(reg::AF_GAIN), 0xB2BF);
        rx_retune(&mut bk, order, Some(&digital), &digital, None);
        rx_digital_gain(&mut bk, Some(RxMode::C4fm));
        assert_eq!(bk.read(reg::AF_GAIN), C4FM_GAIN);
    }
}

#[test]
fn runtime_af_field_is_bounded_and_cannot_change_dstar_or_normal_receive() {
    let s = setup(true, false);
    for mode in [None, Some(RxMode::Dstar), Some(RxMode::C4fm)] {
        let mut bk = receiver(&s);
        for level in 0..=15 {
            let before = bk.release();
            let regs = before.regs;
            let writes = before.writes.len();
            bk = Bk4829::new(before);
            assert!(rx_digital_gain_at(&mut bk, mode, level));
            let after = bk.release();
            let expected = match mode { None => 0xB2BF, Some(RxMode::Dstar) => DSTAR_GAIN, Some(RxMode::C4fm) => 0xB1F0 | u16::from(level) };
            assert_eq!(&after.writes[writes..], &[(reg::AF_GAIN, expected)]);
            for (r, (&old, &new)) in regs.iter().zip(&after.regs).enumerate() {
                if r != reg::AF_GAIN as usize { assert_eq!(old, new, "register {r:02x}"); }
            }
            bk = Bk4829::new(after);
        }
        for bad in 16..=255 {
            let before = bk.release();
            let writes = before.writes.len();
            bk = Bk4829::new(before);
            assert!(!rx_digital_gain_at(&mut bk, mode, bad));
            let after = bk.release();
            assert_eq!(after.writes.len(), writes);
            bk = Bk4829::new(after);
        }
    }
}
