//! Bench-only ADC replay, paced by the normal DMA half interrupt. Its result is separate from
//! the live RF counters; the Pages queue receives only a decoder-verified synthetic page.

use super::*;
use core::cell::Cell;
use embassy_sync::blocking_mutex::Mutex;
use ferrite_core::{freq::Freq10, pagerrx::audio_fixture::Replay};

#[derive(Clone, Copy)]
enum Status { Idle, Running, Passed, Failed, Interrupted, Full }
static STATUS: Mutex<M, Cell<Status>> = Mutex::new(Cell::new(Status::Idle));

pub(crate) fn request_pager_replay(freq: Freq10, baud: u16) -> Result<(), &'static str> {
    STATUS.lock(|s| {
        if matches!(s.get(), Status::Running) { return Err("pager audio test already running"); }
        DSP.try_send(DspCmd::PagerAudioTest(freq, baud)).map_err(|_| "DSP busy; try again")?;
        s.set(Status::Running);
        Ok(())
    })
}

pub(crate) fn pager_diagnostics() -> (u32, u32, u32, ferrite_core::pagerrx::Health, &'static str) {
    // The Radio interrupt task reads both the slice table and its backing bytes.
    macro_rules! label {
        ($bytes:literal) => {{
            static BYTES: [u8; $bytes.len()] = *$bytes;
            const {
                match core::str::from_utf8(&BYTES) {
                    Ok(s) => s,
                    Err(_) => panic!("invalid pager status label"),
                }
            }
        }};
    }
    static LABELS: [&str; 6] = [
        label!(b"idle"),
        label!(b"running"),
        label!(b"passed, verified page queued"),
        label!(b"failed, expected page unavailable"),
        label!(b"cancelled, pager audio route changed"),
        label!(b"failed, Pages queue full"),
    ];
    let replay = LABELS[STATUS.lock(Cell::get) as usize];
    let health = ferrite_core::pagerrx::Health {
        blocks: PAGER_BLOCKS.load(Relaxed), skipped: PAGER_SKIPPED.load(Relaxed),
        restarts: PAGER_RESTARTS.load(Relaxed), adc_late: audio::ADC_LATE.load(Relaxed), fifo_interrupts: 0,
    };
    (PAGER_FRAMES.load(Relaxed), PAGER_PAGES.load(Relaxed), PAGER_DROPS.load(Relaxed), health, replay)
}

pub(super) fn interrupt() { STATUS.lock(|s| s.set(Status::Interrupted)); }

pub(super) fn start(freq: Freq10, baud: u16, running: DecoderKind, slot: &mut Decoder, dec: &mut Decim) -> Option<Replay> {
    if running != DecoderKind::Pager(baud) || pager_audio_source(baud) != Some(freq) {
        interrupt();
        return None;
    }
    let Some(replay) = Replay::new(freq, baud) else { interrupt(); return None };
    slot.set(Claim::None, running);
    *dec = super::decim(0, running);
    Some(replay)
}

pub(super) fn half(replay: &mut Replay, dec: &mut Decim, slot: &mut Decoder) -> bool {
    if pager_audio_source(replay.baud) != Some(replay.freq) {
        interrupt();
        return true;
    }
    if !replay.block(dec, slot) { return false; }
    let result = match replay.verified_page() {
        None => Status::Failed,
        Some(p) => match AUDIO_PAGES.try_send((replay.freq, p)) {
            Ok(()) => Status::Passed,
            Err(_) => Status::Full,
        }
    };
    STATUS.lock(|s| s.set(result));
    true
}
