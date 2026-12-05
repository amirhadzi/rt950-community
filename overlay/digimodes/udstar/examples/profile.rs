//! Host-only timing probe, not a Cortex-M4 timing guarantee.
#[path = "../tests/support/mod.rs"]
mod support;

use std::{hint::black_box, time::Instant};
use udstar::Receiver;

fn measure(name: &str, pcm: &[i16]) {
    let mut ordinary = Vec::new();
    let mut completing = Vec::new();
    let mut max_fec = 0;
    let mut accepted = 0;
    let mut rejected = 0;
    let mut receiver = Receiver::new();
    for _ in 0..2000 {
        receiver.reset();
        for block in pcm.chunks(192) {
            let before = receiver.stats();
            let started = Instant::now();
            receiver.push(black_box(block), |header| {
                black_box(header);
            });
            let elapsed = started.elapsed().as_nanos();
            let after = receiver.stats();
            let fec = after.crc_fail - before.crc_fail + after.headers - before.headers;
            max_fec = max_fec.max(fec);
            accepted += after.headers - before.headers;
            rejected += after.crc_fail - before.crc_fail;
            if fec != 0 {
                completing.push(elapsed);
            } else {
                ordinary.push(elapsed);
            }
        }
    }
    println!("{name}: headers={accepted} crc_fail={rejected} max_FEC_per_192_samples={max_fec}");
    for (kind, times) in [
        ("ordinary", &mut ordinary),
        ("FEC-completing", &mut completing),
    ] {
        if times.is_empty() {
            continue;
        }
        times.sort_unstable();
        println!(
            "  {kind}: n={} p50={}ns p99={}ns max={}ns",
            times.len(),
            times[times.len() / 2],
            times[times.len() * 99 / 100],
            times[times.len() - 1]
        );
    }
}

fn main() {
    println!(
        "host sizes: Receiver={} BitReceiver={} Header={}",
        core::mem::size_of::<Receiver>(),
        core::mem::size_of::<udstar::BitReceiver>(),
        core::mem::size_of::<udstar::Header>()
    );
    let clean = support::frame(&support::header());
    measure(
        "clean",
        &support::audio(&clean, 0, 2000.0, 0.0, 0.0, 0.0, false),
    );
    let mut invalid_header = support::header();
    invalid_header[29] ^= 1;
    let mut invalid = support::frame(&invalid_header);
    measure(
        "invalid CRC",
        &support::audio(&invalid, 0, 2000.0, 0.0, 0.0, 0.0, false),
    );
    // This preamble admits an early inexact sync and the real sync, exercising both candidates.
    for at in [33, 38, 43, 48, 53, 58, 68] {
        invalid[at] ^= 1;
    }
    measure(
        "overlapping invalid candidates",
        &support::audio(&invalid, 0, 2000.0, 0.0, 0.0, 0.0, false),
    );
    measure(
        "overlapping candidates in one block",
        &support::audio(&invalid, 96, 2000.0, 0.0, 0.0, 0.0, false),
    );
    let mut seed = 0x5359_4e43u32;
    let noise: Vec<i16> = (0..4096)
        .map(|_| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed as i16
        })
        .collect();
    measure("noise", &noise);
}
