//! The real receive recipes and route predicate on the existing recording bus.
//! These checks establish register selection and restoration, not analogue gain.

use super::*;
use crate::mock::RecBus;
use bk4829::reg;
use ferrite_core::audioout::slot_source;
use ferrite_core::digital::flat_receive;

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
fn gain_changes_only_gain2_for_the_exact_flat_route() {
    let s = setup(true, false);
    let mut bk = receiver(&s);
    let before = bk.release();
    let regs = before.regs;
    let writes = before.writes.len();
    bk = Bk4829::new(before);
    rx_digital_gain(&mut bk, flat_receive(slot_source(1, s.freq), 1, s.freq, s.am));
    let after = bk.release();
    assert_eq!(&after.writes[writes..], &[(reg::AF_GAIN, 0xB1FF)]);
    assert_eq!((regs[reg::AF_GAIN as usize] >> 4) & 63, 43);
    assert_eq!((after.regs[reg::AF_GAIN as usize] >> 4) & 63, 31);
    assert_eq!(after.regs[reg::AF_GAIN as usize] & !0x03F0, regs[reg::AF_GAIN as usize] & !0x03F0);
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
        rx_digital_gain(&mut bk, flat_receive(request, slot, freq, am));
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
    rx_digital_gain(&mut first, flat_receive(requested, 0, s.freq, false));
    rx_digital_gain(&mut second, flat_receive(requested, 1, s.freq, false));
    assert_eq!(first.read(reg::AF_GAIN), 0xB2BF);
    assert_eq!(second.read(reg::AF_GAIN), 0xB1FF);
    rx_digital_gain(&mut second, flat_receive(0, 1, s.freq, false));
    assert_eq!(first.read(reg::AF_GAIN), 0xB2BF);
    assert_eq!(second.read(reg::AF_GAIN), 0xB2BF);
}

#[test]
fn gain_restores_stock_on_digital_to_aprs_light_retune() {
    let digital = setup(true, false);
    for same in [true, false] {
        let mut bk = receiver(&digital);
        rx_digital_gain(&mut bk, true);
        let aprs = RxSetup { freq: digital.freq + if same { 0 } else { 1250 }, ..digital };
        let order = rx_order(Some(same), true, Some(&digital), &aprs, false);
        assert_eq!(order, RxOrder::Light { mute: !same });
        rx_retune(&mut bk, order, Some(&digital), &aprs, None);
        // Both routes are data=true, so neither the light recipe nor rx_data resets gain.
        assert_eq!(bk.read(reg::AF_GAIN), 0xB1FF);
        rx_digital_gain(&mut bk, flat_receive(0, 1, aprs.freq, aprs.am));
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
        rx_digital_gain(&mut bk, true);
        let next = setup(false, am);
        let order = rx_order(Some(true), true, Some(&digital), &next, true);
        assert_eq!(order, RxOrder::Changed);
        rx_retune(&mut bk, order, Some(&digital), &next, None);
        rx_data(&mut bk, next.data);
        rx_digital_gain(&mut bk, flat_receive(0, 1, next.freq, next.am));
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
    rx_digital_gain(&mut bk, true);
    sleep_begin(&mut bk);
    tune(&mut bk, &s);
    assert_eq!(bk.read(reg::AF_GAIN), 0xB2BF);
    for order in [RxOrder::Full, RxOrder::Changed, RxOrder::Light { mute: false }] {
        rx_retune(&mut bk, order, Some(&s), &s, None);
        rx_digital_gain(&mut bk, flat_receive(requested, 1, s.freq, s.am));
        assert_eq!(bk.read(reg::AF_GAIN), 0xB1FF);
        assert_eq!(bk.read(reg::AF_FILTERS), 0x0500);
    }
}
