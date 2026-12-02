//! Reads what a Ferrite bench build's `fsk` command shows after the BK4829's modem synced on FLEX's sync word:
//! whether it is a FLEX frame, and which. See `uflex::modem`.
//!
//! On the radio's terminal, with the active slot tuned to the FLEX channel (FM, wide), one of
//!
//!     fsk rx 1600 nocrc sync=78f35939 pre=4        1600 bit/s frames
//!     fsk rx 1600 nocrc sync=84e75939 pre=4        3200 bit/s on two levels
//!     fsk rx 1600 nocrc sync=4f975939 pre=4        3200 bit/s on four levels
//!     fsk rx 1600 nocrc sync=215f5939 pre=4        6400 bit/s
//!     fsk rx 1600 nocrc sync=59395555 pre=4        any mode: the 32 bits after its pattern
//!
//! (for a signal the other way up, each hex digit's complement: `870ca6c6` for the first), then
//!
//!     fsk                                          after a while: the counts and the last 32 bytes
//!     fsk off
//!
//! With `fsk`'s answer (all of it, or just the bytes in hex) on standard input:
//!
//!     cargo run -q -p uflex --example modem < answer.txt
//!
//! Only the sync part is read: the dotting, the inverted sync word, the frame information word and, for a
//! 1600 bit/s frame, sync 2. The bytes after those are the start of the first block and are not shown or decoded.

use std::io::Read;

/// The bytes of the `fsk` report's "last" lines, or every pair of hex digits when there is no such line.
fn bytes(text: &str) -> Vec<u8> {
    let pairs = |s: &str| -> Vec<u8> {
        s.split_whitespace().filter(|t| t.len() == 2).filter_map(|t| u8::from_str_radix(t, 16).ok()).collect()
    };
    match text.find("bytes):") {
        // the rest of that line and the line of bytes under it
        Some(at) => text[at + 7..].lines().take(2).flat_map(pairs).collect(),
        None => pairs(text),
    }
}

fn main() {
    let mut text = String::new();
    std::io::stdin().read_to_string(&mut text).expect("standard input");
    if let Some(line) = text.lines().find(|l| l.contains("syncs ")) {
        println!("the modem's counts: {}", line.split(':').next().unwrap_or(line).trim());
    }
    let b = bytes(&text);
    println!("{} bytes after the sync word", b.len());
    let Some(c) = uflex::modem::capture(&b) else {
        println!("too few: the frame information word ends at the eighth byte at the earliest");
        return;
    };
    println!(
        "best read as following {}, {}, {}",
        if c.after_marker { "the marker (59395555)" } else { "a word \"A\"" },
        if c.swapped { "each pair of bytes swapped (the modem's words came low byte first)" } else { "the bytes in the order shown" },
        if c.inverted { "inverted" } else { "not inverted" }
    );
    match c.tail_errors {
        0 => println!("the {} bits before the frame information word are FLEX's, for {} bit/s on {} levels", c.tail_bits, c.mode.bps(), c.mode.levels()),
        n if n <= c.tail_bits / 8 => println!("the {} bits before the frame information word are FLEX's but for {n}, for {} bit/s on {} levels", c.tail_bits, c.mode.bps(), c.mode.levels()),
        n => println!("the {} bits before the frame information word are not FLEX's ({n} differ: chance alone gives about a third to a half)", c.tail_bits),
    }
    match c.frame {
        Some((cycle, frame, 0)) => println!("frame information word: cycle {cycle}, frame {frame}"),
        Some((cycle, frame, fixed)) => println!("frame information word: cycle {cycle}, frame {frame} ({fixed} bits corrected)"),
        None => println!("the next 32 bits are not a frame information word (its code or its check fails)"),
    }
    match c.sync2_errors {
        Some(0) => println!("sync 2 is as expected"),
        Some(n) => println!("sync 2 differs from what was expected in {n} of 40 bits"),
        None => {}
    }
    if c.is_flex() {
        println!("=> the modem synced on a FLEX frame and delivered its sync part");
    } else {
        println!("=> not a FLEX frame's sync part");
    }
}
