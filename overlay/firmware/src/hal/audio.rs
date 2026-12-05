//! The audio converters, each paced by a timer and fed by DMA into a ping-pong buffer (roadmap 2f, 5b, 5c):
//!
//! - **Capture:** ADC1 channel 2 (PA2, the BK4829s' EARO), triggered by TMR4 channel 4 at
//!   [`ferrite_core::audio::ADC_HZ`], DMA1 channel 1 into [`ADC_BUF`]; each half done raises DMA1 channel 1's
//!   interrupt, which signals [`ADC_HALF`]. Stock's path, at 48 kHz instead of 9.6 (`analysis/audio_path.md`:
//!   stock triggers on TMR2 CH2, DMA1 ch1). Ferrite's TMR2 dims the keypad light ([`super::backlight`], DISP-22),
//!   so the trigger is TMR4 CH4, the other timer compare ADC1's ordinary group takes. Only its internal compare
//!   event is used: TMR4 CH4's pin, PB9 (Bluetooth power), stays a general-purpose output, so the channel's
//!   output never reaches it.
//! - **Playback:** DAC1 (PA4, output buffer off for TX as stock), triggered by TMR6's update at
//!   [`ferrite_core::audio::DAC_HZ`], DMA2 channel 3 from [`DAC_BUF`]; each half played signals [`DAC_HALF`] for
//!   the DSP task to refill. PC12 high routes DAC1 into the BK4829's microphone input while it plays, low after
//!   (stock: set at 0x080064EA, cleared at 0x08006578).
//!   With `c4fm-speech`, receive playback uses the same DAC buffer at 8 kHz with
//!   PC12 low and the output buffer on, like the local beep path. The radio task
//!   owns speaker-amplifier routing and authorization. PA4 and PA2 meet ahead of
//!   the volume control, so this speech comes back in the capture: the capture's
//!   interrupt notes where the DAC is and keeps its timer in step with the capture
//!   ([`rx_mark`]) for the DSP task to take the speech out again.
//!
//! The software reads (battery PA1, mic level PA0, the sensors: [`super::adc::read`]) go through ADC1's preempted
//! group. Each costs the capture a sample or more ([`read_preempted`]). All of it is bench-confirm: nothing here has run
//! on a radio yet.

use super::gpio::{pin, Mode, Pin, GPIOA, GPIOC};
use super::regs::*;
use super::{clock, irq, modify, rd, wr};
use core::sync::atomic::{AtomicBool, AtomicU16, AtomicU32, AtomicU8, Ordering::Relaxed};
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex as M;
use embassy_sync::signal::Signal;
use ferrite_core::audio::{ADC_HZ, BLOCK_DAC, BLOCK_IN, DAC_HZ};
#[cfg(all(feature = "c4fm-speech", feature = "rx-audio-probe"))]
use ferrite_core::c4voice::probe::output::{self, RT950_C4FM_OUTPUT as OUTPUT};

pub(super) const CRM_AHBEN: u32 = 0x4002_1014;
const CRM_AHB_DMA1: u32 = 1 << 0;
pub(super) const CRM_AHB_DMA2: u32 = 1 << 1;

const DMA1: u32 = 0x4002_0000;
pub(super) const DMA2: u32 = 0x4002_0400;
const DMA_STS: u32 = 0x00;
const DMA_CLR: u32 = 0x04;
/// Channel n's registers (1-based): control, count, peripheral and memory address.
pub(super) const fn ch(dma: u32, n: u32) -> u32 {
    dma + 0x08 + 20 * (n - 1)
}
pub(super) const CH_CTRL: u32 = 0x00;
pub(super) const CH_DTCNT: u32 = 0x04;
pub(super) const CH_PADDR: u32 = 0x08;
pub(super) const CH_MADDR: u32 = 0x0C;
pub(super) const DMA_EN: u32 = 1 << 0;
const DMA_FDTIEN: u32 = 1 << 1; // transfer complete
const DMA_HDTIEN: u32 = 1 << 2; // half transfer
pub(super) const DMA_DTD_M2P: u32 = 1 << 4; // memory to peripheral
pub(super) const DMA_LM: u32 = 1 << 5; // circular
pub(super) const DMA_MINCM: u32 = 1 << 7;
const DMA_PWIDTH_16: u32 = 1 << 8;
const DMA_MWIDTH_16: u32 = 1 << 10;
const DMA_CHPL_HIGH: u32 = 2 << 12;
pub(super) const DMA_PWIDTH_32: u32 = 2 << 8;
pub(super) const DMA_MWIDTH_32: u32 = 2 << 10;
/// A channel's flags in DMA_STS / DMA_CLR: global, complete, half, error.
const fn flags(n: u32) -> u32 {
    0xF << (4 * (n - 1))
}
const fn half_flag(n: u32) -> u32 {
    1 << (4 * (n - 1) + 2)
}

/// CM2: channel 4 output, PWM mode A (C4OCTRL = 110, bits 12-14).
const TMR_CM2_C4_PWM1: u32 = 6 << 12;
const TMR_CCTRL_C4EN: u32 = 1 << 12;
const TMR_CTRL1_CNTEN: u32 = 1 << 0;

const ADC_PSQ: u32 = ADC1 + 0x38; // preempted sequence: with one conversion, the channel is in bits 15-19
const ADC_PDT1: u32 = ADC1 + 0x3C;
const ADC_CTRL2_DMAEN: u32 = 1 << 8;
const ADC_CTRL2_OCTESEL_MASK: u32 = 7 << 17;
/// OCTESEL = 0101: TMR4 CH4 event (RM_AT32F403A_407 V2.07, Table 19-1 and 19.6.3 ADC_CTRL2; OCTESEL[3] is bit 25,
/// left 0). Was 0011, TMR2 CH2, before the keypad light took TMR2.
const ADC_CTRL2_OCTESEL_TMR4CH4: u32 = 5 << 17;
const ADC_CTRL2_PCTESEL_SW: u32 = 7 << 12;
const ADC_CTRL2_PCTEN: u32 = 1 << 15;
const ADC_CTRL2_PCSWTRG: u32 = 1 << 21;
const ADC_STS_PCCE: u32 = 1 << 2;
/// Channel 2's sample time code in SPT2 (bits 6-8): 28.5 cycles, stock's.
const SPT2_CH2_MASK: u32 = 7 << 6;
const SPT2_CH2_28: u32 = 3 << 6;

const DAC_CTRL_D1OBDIS: u32 = 1 << 1;
const DAC_CTRL_D1DMAEN: u32 = 1 << 12;

/// DMA1 channel 1 (ADC1) and DMA2 channel 3 (DAC1) interrupt lines.
pub const IRQ_ADC_DMA: u16 = 11;
pub const IRQ_DAC_DMA: u16 = 58;
/// Above the DSP executor (6): a half is announced at once.
const PRIO: u8 = 5;

/// PC12: DAC1 into the transmitting BK4829's microphone input (stock's APRS switch; in `board::SAFE_LOW`).
pub const MIC_INJECT: Pin = pin(GPIOC, 12);

/// The capture buffer: two halves of [`BLOCK_IN`] samples, written by DMA (an AtomicU16 is a u16 in memory).
pub static ADC_BUF: [AtomicU16; 2 * BLOCK_IN] = [const { AtomicU16::new(0) }; 2 * BLOCK_IN];
/// The playback buffer: two halves of [`BLOCK_DAC`] DAC codes, read by DMA.
pub static DAC_BUF: [AtomicU16; 2 * BLOCK_DAC] = [const { AtomicU16::new(0) }; 2 * BLOCK_DAC];
/// Which half is ready (0 first, 1 second): captured, or played and free to refill.
pub static ADC_HALF: Signal<M, u8> = Signal::new();
pub static DAC_HALF: Signal<M, u8> = Signal::new();
/// Playback overrun events: an unread signal or both DMA completion flags in
/// one interrupt. One increment per interrupt, not an exact lost-sample count.
#[cfg(feature = "c4fm-speech")]
pub static DAC_LATE: AtomicU32 = AtomicU32::new(0);
#[cfg(feature = "c4fm-speech")]
const RX_DAC_HZ: u32 = 8_000;
#[cfg(feature = "c4fm-speech")]
const PLAY_TX: u8 = 1;
#[cfg(feature = "c4fm-speech")]
const PLAY_RX: u8 = 2;
#[cfg(feature = "c4fm-speech")]
static PLAY_OWNER: AtomicU8 = AtomicU8::new(0);
/// Where the RX playback's DAC was as each capture half last ended ([`rx_mark`]), for either half: the count its
/// DMA had left (0: no RX playback, or not read), [`LOCKED`] when its timer was put back in step there and [`OFF`]
/// when it was found out of step and left. The speech leaks into the capture, and the DSP task takes it out again
/// (`ferrite_core::c4voice::echo`).
#[cfg(feature = "c4fm-speech")]
static RX_MARK: [AtomicU16; 2] = [const { AtomicU16::new(0) }; 2];
#[cfg(feature = "c4fm-speech")]
const LOCKED: u32 = 1 << 15;
#[cfg(feature = "c4fm-speech")]
const OFF: u32 = 1 << 14;
/// Halves the DSP task didn't take in time (it was busy): a capture overrun, a block of audio lost (APRS-56.4: the
/// readback's `decode` line, `late`).
pub static ADC_LATE: AtomicU32 = AtomicU32::new(0);
/// The cycle count when the last capture half was announced: the DSP task's wake-up delay (APRS-56.4).
pub static ADC_AT: AtomicU32 = AtomicU32::new(0);
/// The capture runs (between [`capture_start`] and [`capture_stop`]).
pub static CAPTURING: AtomicBool = AtomicBool::new(false);

/// A timer's reload for `hz` from its clock (TMR4 and TMR6 are on APB1; with APB1 /2 they run at twice it, 120 MHz;
/// stock's 9599.2 Hz is 120 MHz / 12501). Fits 16 bits down to 1.9 kHz.
fn reload(hz: u32) -> u32 {
    clock::tree().reload(hz)
}

/// Capture on: PA2 analog, TMR4 at the ADC rate, ADC1 on its trigger, DMA1 channel 1 circular. ADC1 must have
/// been through [`super::adc::init`].
pub fn capture_start() {
    CAPTURING.store(true, Relaxed);
    pin(GPIOA, 2).config(Mode::Analog);
    critical_section::with(|_| modify(CRM_AHBEN, 0, CRM_AHB_DMA1)); // beside DMA2's users (`dma2_use`)
    modify(CRM_APB1EN, 0, CRM_APB1_TMR4);
    let c = ch(DMA1, 1);
    wr(c + CH_CTRL, 0);
    wr(DMA1 + DMA_CLR, flags(1));
    wr(c + CH_PADDR, ADC_ODT);
    wr(c + CH_MADDR, ADC_BUF.as_ptr() as u32);
    wr(c + CH_DTCNT, ADC_BUF.len() as u32);
    wr(c + CH_CTRL, DMA_MINCM | DMA_LM | DMA_PWIDTH_16 | DMA_MWIDTH_16 | DMA_CHPL_HIGH | DMA_HDTIEN | DMA_FDTIEN);
    modify(c + CH_CTRL, 0, DMA_EN);
    // ADC1: channel 2 alone in the ordinary group, short sample time, each conversion on TMR4 CH4, to DMA.
    modify(ADC_SPT2, SPT2_CH2_MASK, SPT2_CH2_28);
    wr(ADC_OSQ1, 0);
    wr(ADC_OSQ3, 2);
    modify(ADC_CTRL2, ADC_CTRL2_OCTESEL_MASK, ADC_CTRL2_OCTESEL_TMR4CH4 | ADC_CTRL2_OCTEN | ADC_CTRL2_DMAEN);
    // TMR4 CH4: PWM at the ADC rate, its compare edge the trigger (channel enabled as stock's TMR2 CH2 was; PB9
    // is a GPIO output, `board::BT_PWR`, so nothing reaches the pin).
    let pr = reload(ADC_HZ);
    wr(TMR4 + TMR_CTRL1, 0);
    wr(TMR4 + TMR_DIV, 0);
    wr(TMR4 + TMR_PR, pr - 1);
    wr(TMR4 + TMR_C4DT, pr / 2);
    wr(TMR4 + TMR_CM2, TMR_CM2_C4_PWM1);
    wr(TMR4 + TMR_CCTRL, TMR_CCTRL_C4EN);
    wr(TMR4 + TMR_SWEVT, 1);
    irq::enable(IRQ_ADC_DMA, PRIO);
    wr(TMR4 + TMR_CTRL1, TMR_CTRL1_CNTEN);
}

/// Capture off: the timer stopped, ADC1 back to software triggers, DMA off.
pub fn capture_stop() {
    CAPTURING.store(false, Relaxed);
    wr(TMR4 + TMR_CTRL1, 0);
    irq::disable(IRQ_ADC_DMA);
    modify(ch(DMA1, 1) + CH_CTRL, DMA_EN, 0);
    modify(ADC_CTRL2, ADC_CTRL2_OCTESEL_MASK | ADC_CTRL2_DMAEN, super::regs::ADC_CTRL2_OCTESEL_SW);
    // PWR-23: the capture's timer and DMA unclocked until the next start (DMA1 serves only the capture).
    modify(CRM_APB1EN, CRM_APB1_TMR4, 0);
    critical_section::with(|_| modify(CRM_AHBEN, CRM_AHB_DMA1, 0));
}

/// As a capture half ends, first thing in its interrupt: where the RX playback's DAC is, from the DAC's own
/// registers, for the DSP task's leak canceller.
///
/// The count its DMA has left says which code plays; its timer says how far into that code's period. Both timers
/// divide one clock and a capture half is 64 DAC periods, so the timer reads the same at every half's end. The
/// canceller's filters hold the leak as it arrives with the timer an eighth of a period in (three quarters of a
/// capture sample: clear of the period's start, where the DMA is still taking its code). Read more than a
/// sixteenth of a period from there (8 us), the timer is out of step, or this interrupt ran late: the key scan
/// runs at its priority for 80 us every 10 ms, on a clock in step with the capture's, so on some captures every
/// fifth half is read that late. So the timer is put there at a playback's first reading (`before`, the mark a
/// half ago, is 0), which may fall anywhere, and after that only at the second reading in a row to find it out of
/// step (on the radio, playbacks restarted after an underflow ran up to four periods ahead of where their start
/// put them; bench runs of 2026-12-05, cause not found). The code in play runs on to the end of the period, so
/// one code is held up to a period longer or shorter. A first reading that ran late sets the timer late by as
/// much, and the next two put it right.
#[cfg(feature = "c4fm-speech")]
#[inline(always)]
fn rx_mark_take(before: u32) -> u32 {
    // A tone takes the timer without asking: it is the tone's then, whoever the playback's owner still is
    // (`rx_playing` asks that too, and that the timer runs).
    if !rx_playing() {
        return 0;
    }
    let left = rd(ch(DMA2, 3) + CH_DTCNT);
    let at = rd(TMR6 + TMR_CVAL);
    let step = (rd(TMR6 + TMR_PR) + 1) / 16;
    // The DMA takes its code a few counts into the period: a count read sooner may still be the last period's.
    let mut mark = if at >= 32 { left } else { 0 };
    if at.wrapping_sub(step) >= 2 * step {
        if before == 0 || before & OFF != 0 {
            wr(TMR6 + TMR_CVAL, 2 * step);
            mark |= LOCKED;
        } else {
            mark |= OFF;
        }
    }
    mark
}

/// What the capture's interrupt found as capture half `half` (0 or 1) last ended: the [`DAC_BUF`] index of the
/// code the RX playback's DAC was playing (`None`: no RX playback, or not read), and whether its timer was put
/// back in step with the capture there. The DAC's trigger puts out the code its DMA loaded on the trigger before, so it plays the code two
/// before the one its DMA takes next; until a playback's first code plays that is the index before 0, the
/// ring's last.
#[cfg(feature = "c4fm-speech")]
pub fn rx_mark(half: usize) -> (Option<usize>, bool) {
    let mark = RX_MARK[half & 1].load(Relaxed) as u32;
    let left = (mark & (OFF - 1)) as usize;
    ((left != 0).then(|| (2 * DAC_BUF.len() - 2 - left) % DAC_BUF.len()), mark & LOCKED != 0)
}

/// DMA1 channel 1: a capture half is full.
pub fn adc_isr() {
    let sts = rd(DMA1 + DMA_STS);
    let half = if sts & half_flag(1) != 0 { 0 } else { 1 };
    #[cfg(feature = "c4fm-speech")]
    RX_MARK[half as usize].store(rx_mark_take(RX_MARK[half as usize ^ 1].load(Relaxed) as u32) as u16, Relaxed);
    wr(DMA1 + DMA_CLR, flags(1));
    if ADC_HALF.signaled() {
        ADC_LATE.fetch_add(1, Relaxed);
    }
    ADC_AT.store(super::time::cycles(), Relaxed);
    ADC_HALF.signal(half);
}

/// DMA2's users: the playback (channel 3) and the screen light's dither (`super::backlight`, channel 1,
/// DISP-23.1). DMA2 is clocked while either runs and unclocked when neither does (PWR-23).
pub(super) const DMA2_PLAY: u8 = 1;
pub(super) const DMA2_BACKLIGHT: u8 = 2;
static DMA2_USERS: AtomicU8 = AtomicU8::new(0);

/// `user` starts or stops using DMA2: its clock on with the first, off after the last (interrupts held off, so a
/// task and a speed switch can't race on the clock bit).
pub(super) fn dma2_use(user: u8, on: bool) {
    critical_section::with(|_| {
        let u = ferrite_core::screenpwm::dma2_users(DMA2_USERS.load(Relaxed), user, on);
        DMA2_USERS.store(u, Relaxed);
        if u != 0 {
            modify(CRM_AHBEN, 0, CRM_AHB_DMA2);
        } else {
            modify(CRM_AHBEN, CRM_AHB_DMA2, 0);
        }
    });
}

/// Playback on: PA4 analog, DAC1 on TMR6's update at the DAC rate, DMA2 channel 3 circular from [`DAC_BUF`]
/// (the caller has filled both halves), PC12 high.
pub fn play_start() {
    #[cfg(feature = "c4fm-speech")]
    critical_section::with(|_| {
        rx_play_stop();
        PLAY_OWNER.store(PLAY_TX, Relaxed);
        play_start_at(DAC_HZ, true);
    });
    #[cfg(not(feature = "c4fm-speech"))]
    play_start_at(DAC_HZ, true);
}

fn play_start_at(hz: u32, inject: bool) {
    MIC_INJECT.output(false, Mode::OutPp);
    pin(GPIOA, 4).config(Mode::Analog);
    dma2_use(DMA2_PLAY, true);
    modify(CRM_APB1EN, 0, CRM_APB1_TMR6 | CRM_APB1_DAC);
    modify(CRM_APB1RST, CRM_APB1_DAC, 0);
    wr(TMR6 + TMR_CTRL1, 0);
    let c = ch(DMA2, 3);
    wr(c + CH_CTRL, 0);
    wr(DMA2 + DMA_CLR, flags(3));
    wr(c + CH_PADDR, DAC_DHR12R1);
    wr(c + CH_MADDR, DAC_BUF.as_ptr() as u32);
    wr(c + CH_DTCNT, DAC_BUF.len() as u32);
    wr(c + CH_CTRL, DMA_DTD_M2P | DMA_MINCM | DMA_LM | DMA_PWIDTH_16 | DMA_MWIDTH_16 | DMA_CHPL_HIGH | DMA_HDTIEN | DMA_FDTIEN);
    modify(c + CH_CTRL, 0, DMA_EN);
    // RX uses the buffered speaker path, like tone::start. TX retains stock's
    // unbuffered mic path. Channel 2 (the PA drive, `hal::pa`) is untouched.
    let buffer = if inject { DAC_CTRL_D1OBDIS } else { 0 };
    modify(DAC_CTRL, !DAC_CTRL_CH2_MASK, DAC_CTRL_EN1 | DAC_CTRL_TEN1 | DAC_CTRL_TSEL1_TMR6 | buffer | DAC_CTRL_D1DMAEN);
    wr(TMR6 + TMR_DIV, 0);
    wr(TMR6 + TMR_PR, reload(hz) - 1);
    wr(TMR6 + TMR_CTRL2, TMR_CTRL2_PTOS_OVF);
    wr(TMR6 + TMR_SWEVT, 1);
    MIC_INJECT.write(inject);
    irq::enable(IRQ_DAC_DMA, PRIO);
    wr(TMR6 + TMR_CTRL1, TMR_CTRL1_CNTEN);
}

/// Playback off: PC12 low first, then the timer, DMA and DAC1's channel.
pub fn play_stop() {
    #[cfg(feature = "c4fm-speech")]
    critical_section::with(|_| play_stop_inner());
    #[cfg(not(feature = "c4fm-speech"))]
    play_stop_inner();
}

fn play_stop_inner() {
    #[cfg(feature = "c4fm-speech")]
    PLAY_OWNER.store(0, Relaxed);
    MIC_INJECT.write(false);
    wr(TMR6 + TMR_CTRL1, 0);
    irq::disable(IRQ_DAC_DMA);
    modify(ch(DMA2, 3) + CH_CTRL, DMA_EN, 0);
    // PWR-23: DAC channel 1 off (it was left on at mid-scale); channel 2, the PA drive (`hal::pa`), untouched.
    // DMA2 off unless the screen light's dither still uses it; TMR6 was stopped above (a beep starts it, clock
    // included, again).
    modify(DAC_CTRL, DAC_CTRL_D1DMAEN | DAC_CTRL_TEN1 | DAC_CTRL_EN1, 0);
    dma2_use(DMA2_PLAY, false);
    modify(CRM_APB1EN, CRM_APB1_TMR6, 0);
    #[cfg(feature = "c4fm-speech")]
    {
        wr(DMA2 + DMA_CLR, flags(3));
        DAC_HALF.reset();
    }
}

/// Start speaker-only 8 kHz playback without touching ADC capture. The caller
/// fills both halves before starting and owns speaker-amplifier routing.
/// Refuse a tone, TX playback or another active DAC1 user; PC12 never goes high.
#[cfg(feature = "c4fm-speech")]
pub fn rx_play_start() -> bool {
    critical_section::with(|_| {
        if super::tone::playing() || PLAY_OWNER.load(Relaxed) == PLAY_TX {
            #[cfg(feature = "rx-audio-probe")]
            OUTPUT.start_result(false);
            return false;
        }
        if PLAY_OWNER.load(Relaxed) == PLAY_RX {
            if rx_playing() {
                return true;
            }
            rx_play_stop();
        }
        if rd(CRM_APB1EN) & CRM_APB1_DAC != 0 && rd(DAC_CTRL) & DAC_CTRL_EN1 != 0 {
            #[cfg(feature = "rx-audio-probe")]
            OUTPUT.start_result(false);
            return false;
        }
        DAC_HALF.reset();
        PLAY_OWNER.store(PLAY_RX, Relaxed);
        play_start_at(RX_DAC_HZ, false);
        #[cfg(feature = "rx-audio-probe")]
        OUTPUT.start_result(true);
        true
    })
}

/// Stop only RX-owned playback. An active TX or tone keeps its DAC/timer.
/// A tone takeover must normally be coordinated by the radio task first.
#[cfg(feature = "c4fm-speech")]
pub fn rx_play_stop() {
    critical_section::with(|_| {
        if PLAY_OWNER.load(Relaxed) != PLAY_RX {
            return;
        }
        if super::tone::playing() {
            // A tone directly reprograms DAC1/TMR6. Release our DMA without
            // stopping that tone or resetting its timer/DAC registers.
            PLAY_OWNER.store(0, Relaxed);
            MIC_INJECT.write(false);
            irq::disable(IRQ_DAC_DMA);
            modify(ch(DMA2, 3) + CH_CTRL, DMA_EN, 0);
            wr(DMA2 + DMA_CLR, flags(3));
            DAC_HALF.reset();
            dma2_use(DMA2_PLAY, false);
        } else {
            play_stop_inner();
        }
    });
}

#[cfg(feature = "c4fm-speech")]
pub fn rx_playing() -> bool {
    PLAY_OWNER.load(Relaxed) == PLAY_RX
        && !super::tone::playing()
        && rd(CRM_APB1EN) & (CRM_APB1_TMR6 | CRM_APB1_DAC) == (CRM_APB1_TMR6 | CRM_APB1_DAC)
        && rd(CRM_APB1RST) & CRM_APB1_DAC == 0
        && rd(TMR6 + TMR_CTRL1) & TMR_CTRL1_CNTEN != 0
        && rd(DAC_CTRL) & (DAC_CTRL_EN1 | DAC_CTRL_D1DMAEN) == (DAC_CTRL_EN1 | DAC_CTRL_D1DMAEN)
        && rd(ch(DMA2, 3) + CH_CTRL) & DMA_EN != 0
}


/// DSP samples actual output latches and enable registers while RX owns DMA.
/// No writes, SPI, codec work or masked refill work. Flags are not voltage proof.
#[cfg(all(feature = "c4fm-speech", feature = "rx-audio-probe"))]
pub fn rx_output_observe() {
    if !OUTPUT.enabled() || PLAY_OWNER.load(Relaxed) != PLAY_RX { return; }
    let dac = rd(DAC_CTRL);
    let flags = u32::from(crate::board::AMP_EN[0].out_level()) * output::PB8
        | u32::from(crate::board::AMP_EN[1].out_level()) * output::PE4
        | u32::from(MIC_INJECT.out_level()) * output::PC12
        | u32::from(dac & DAC_CTRL_EN1 != 0) * output::DAC_ON
        | u32::from(dac & DAC_CTRL_D1OBDIS == 0) * output::BUFFER_ON
        | u32::from(dac & DAC_CTRL_D1DMAEN != 0) * output::DAC_DMA
        | u32::from(rd(TMR6 + TMR_CTRL1) & TMR_CTRL1_CNTEN != 0) * output::TIMER_ON
        | u32::from(rd(ch(DMA2, 3) + CH_CTRL) & DMA_EN != 0) * output::DMA_ON;
    OUTPUT.observe(flags);
}

/// A delayed receive refill must still target the inactive half, with at least
/// the requested number of 8 kHz transfers left before DMA returns to it. Zero
/// is ambiguous at circular reload and is refused. Sixteen transfers allow at
/// least 1.875 ms even at the latest phase of the next sample's timer period.
#[cfg(feature = "c4fm-speech")]
pub fn rx_refillable(half: u8, minimum: u32) -> bool {
    let remaining = rd(ch(DMA2, 3) + CH_DTCNT);
    let samples = match (half, remaining) {
        (0, 1..=128) => remaining,
        (1, 129..=256) => remaining - 128,
        _ => 0,
    };
    samples >= minimum && rx_playing()
}

/// Preserve UART RX while the short receive-refill copy masks interrupts, using
/// the same bounded polling path as a clock switch. Caller holds the mask.
#[cfg(feature = "c4fm-speech")]
pub fn rx_refill_poll() { super::uart::poll_rx(); }

/// DMA2 channel 3: a playback half has gone out and may be refilled.
pub fn dac_isr() {
    let sts = rd(DMA2 + DMA_STS);
    wr(DMA2 + DMA_CLR, flags(3));
    #[cfg(feature = "c4fm-speech")]
    {
        let both = half_flag(3) | (1 << (4 * (3 - 1) + 1));
        if sts & both == 0 {
            return;
        }
        #[cfg(feature = "rx-audio-probe")]
        if PLAY_OWNER.load(Relaxed) == PLAY_RX {
            OUTPUT.dma_flags(u32::from(sts & half_flag(3) != 0)
                + u32::from(sts & (both ^ half_flag(3)) != 0));
        }
        if DAC_HALF.signaled() || sts & both == both {
            DAC_LATE.fetch_add(1, Relaxed);
        }
        if sts & both == both {
            // Old flags no longer identify the currently free half. Read the
            // circular transfer position rather than refill the active half.
            let remaining = rd(ch(DMA2, 3) + CH_DTCNT);
            DAC_HALF.signal(if remaining == 0 || remaining > BLOCK_DAC as u32 { 1 } else { 0 });
            return;
        }
    }
    DAC_HALF.signal(if sts & half_flag(3) != 0 { 0 } else { 1 });
}

/// One conversion through the preempted group (software read while the capture runs): 12 bits, 0 if the ADC
/// doesn't answer (16 million turns of the wait: about 1 s at 144 MHz). `chan` is one of `super::adc`'s, under 32.
///
/// A capture trigger that falls within this conversion is lost, not held: a 239.5-cycle read (21 us) is longer
/// than a capture period (20.8 us), so the battery's eight reads every 2 s cost the capture seven or eight samples
/// in a row, most of a C4FM symbol and the speech canceller's place (seen on the radio, 2026-12-05). Starting each
/// read just after a capture conversion was tried and changed nothing.
pub fn read_preempted(chan: u32) -> u16 {
    wr(ADC_PSQ, chan << 15);
    modify(ADC_CTRL2, 7 << 12, ADC_CTRL2_PCTESEL_SW | ADC_CTRL2_PCTEN);
    modify(ADC_STS, ADC_STS_PCCE, 0);
    modify(ADC_CTRL2, 0, ADC_CTRL2_PCSWTRG);
    let mut tries = 1 << 24;
    while rd(ADC_STS) & ADC_STS_PCCE == 0 {
        tries -= 1;
        if tries == 0 {
            return 0;
        }
    }
    modify(ADC_STS, ADC_STS_PCCE, 0);
    (rd(ADC_PDT1) & 0xFFF) as u16
}

/// PWR-24.9: the capture's and the playback's sample timers for the new tree, those that are running (interrupts
/// are off). A beep on TMR6 is `super::tone`'s to re-time.
/// PWR-26.4: the capture (TMR4) or the playback or a beep (TMR6) is running: no speed switch now.
pub fn busy() -> bool {
    let on = |en: u32, tmr: u32| rd(CRM_APB1EN) & en != 0 && rd(tmr + TMR_CTRL1) & TMR_CTRL1_CNTEN != 0;
    on(CRM_APB1_TMR4, TMR4) || on(CRM_APB1_TMR6, TMR6) || super::tone::playing()
}

pub(super) fn retime(t: ferrite_core::clocktree::Tree) {
    if rd(CRM_APB1EN) & CRM_APB1_TMR4 != 0 && rd(TMR4 + TMR_CTRL1) & TMR_CTRL1_CNTEN != 0 {
        let pr = t.reload(ADC_HZ);
        wr(TMR4 + TMR_PR, pr - 1);
        wr(TMR4 + TMR_C4DT, pr / 2);
    }
    if !super::tone::playing() && rd(CRM_APB1EN) & CRM_APB1_TMR6 != 0 && rd(TMR6 + TMR_CTRL1) & TMR_CTRL1_CNTEN != 0 {
        #[cfg(feature = "c4fm-speech")]
        let hz = if PLAY_OWNER.load(Relaxed) == PLAY_RX { RX_DAC_HZ } else { DAC_HZ };
        #[cfg(not(feature = "c4fm-speech"))]
        let hz = DAC_HZ;
        wr(TMR6 + TMR_PR, t.reload(hz) - 1);
    }
}
