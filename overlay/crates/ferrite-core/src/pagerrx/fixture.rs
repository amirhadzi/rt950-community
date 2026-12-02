//! A known POCSAG reception for a bench handset, starting after the modem's first sync interrupt.

use super::PagerRx;
use crate::decoders::Page;

/// From tools/bench-blade/pocsaggen.py: page(1234567, 3, "RT950 RX TEST 42", False).
/// Omit the first sync codeword (the interrupt), then read each pair of air bytes little-endian,
/// as the BK4829 delivers them. The address falls in frame 7 and the message crosses the batch boundary.
pub(super) static FIFO: [u16; 66] = [
    // First batch: 14 idle codewords, the address, the first message word.
    0x897a, 0x97c1, 0x897a, 0x97c1, 0x897a, 0x97c1, 0x897a, 0x97c1,
    0x897a, 0x97c1, 0x897a, 0x97c1, 0x897a, 0x97c1, 0x897a, 0x97c1,
    0x897a, 0x97c1, 0x897a, 0x97c1, 0x897a, 0x97c1, 0x897a, 0x97c1,
    0x897a, 0x97c1, 0x897a, 0x97c1, 0x5a4b, 0x251a, 0x2ba5, 0x9738,
    // The next sync is in the FIFO. Five message words follow, then idle to the end of the batch.
    0xd27c, 0xd815,
    0x06ab, 0x5907, 0x46c9, 0xbb83, 0xb4a2, 0x9477, 0x50a9, 0x9b43, 0x31d9, 0xb205,
    0x897a, 0x97c1, 0x897a, 0x97c1, 0x897a, 0x97c1, 0x897a, 0x97c1,
    0x897a, 0x97c1, 0x897a, 0x97c1, 0x897a, 0x97c1, 0x897a, 0x97c1,
    0x897a, 0x97c1, 0x897a, 0x97c1, 0x897a, 0x97c1,
];

/// Replay into a private receiver and return the page it actually decoded if every field matches.
#[inline(never)]
pub fn verified_page() -> Option<Page> {
    let mut rx = PagerRx::new(1200);
    let mut page = None;
    let mut count = 0;
    let mut found = |p| {
        page = Some(p);
        count += 1;
    };
    rx.sync(&mut found);
    for &word in &FIFO {
        rx.word(word, &mut found);
    }
    rx.end(found);
    page.filter(|p| {
        count == 1 && p.capcode == 1_234_567 && p.baud == 1200 && p.function == 3
            && !p.numeric && p.text() == b"RT950 RX TEST 42"
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pager_selftest_recovers_known_page() {
        let page = verified_page().expect("exactly one complete page from both batches");
        assert_eq!((page.capcode, page.function, page.baud, page.numeric), (1_234_567, 3, 1200, false));
        assert_eq!(page.text(), b"RT950 RX TEST 42");
    }
}
