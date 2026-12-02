# uflex

**FLEX pager messages for microcontrollers, from 640 bytes of RAM.**

uflex reads FLEX frames at every speed the format has (1600, 3200 and 6400 bit/s, on two or four FSK levels) from
discriminator audio or from a stream of symbols, and gives back the frames heard and their pages: address, kind and
text, numeric or alphanumeric. FLEX is the paging format of most wide-area networks that are not POCSAG. The crate
corrects up to two bit errors per codeword with the same BCH code POCSAG uses (it calls `upocsag` for it), checks
each message's own check sum, and can also encode frames, for tests and a bench generator. It is `no_std`,
allocates nothing, and uses integers only.

Status: **prototype, 0.1**. It decodes four public recordings of live signals (below): 1600 bit/s and 3200 bit/s on
four levels fully, 6400 bit/s in part. It has not run on a radio.

## At a glance

| | |
| --- | --- |
| Speeds | 1600 (one phase), 3200 on two or four levels (two phases), 6400 (four phases) |
| Polarity | both, found at each frame's sync |
| Sync | 3 wrong bits allowed in the 32 fixed ones, 4 in the two copies of the mode pattern |
| Pages | tone only, short numeric, numeric (standard, special format, numbered), alphanumeric with its fragment flags; one-word and long addresses |
| Reported, not decoded | HEX/binary and secure messages, short instructions other than a temporary address |
| Audio | 9600 to 48000 samples/s (16000 up for the 3200-baud modes) |
| RAM, symbols in, one phase kept | **640 B** (352 of codewords, 256 of text) |
| RAM, symbols in, two and four phases | 992 B and 1696 B |
| RAM, audio in | 360 B more: 1000 B for one phase, 2056 B for four |
| Flash, CPU | not measured yet |

## Live recordings

The Signal Identification Wiki's FLEX samples (MP3s of receiver audio; a fetch script beside the test data's other
ones gets them and converts them). Two measures need no other decoder: frames are numbered, so a run of them in
order was read right; and every numeric or alphanumeric message carries its own check sum (6 or 10 bits), so a page
whose check holds was decoded as it was sent.

| Recording | Mode | Frames | Codewords not correctable | Pages | Message check held / failed |
| --- | --- | --- | --- | --- | --- |
| sigid_1600 | 1600 bit/s, 2 levels | 3 | 0 of 264 | 3 | **3 / 0** |
| sigid_3200 | 3200 bit/s, 4 levels | 15 | 21 of 2464 | 469 | **445 / 0** |
| sigid_6400 | 6400 bit/s, 4 levels | 7 | 124 of 1056 | 33 | 24 / 0 |
| sigid_flex | 6400 bit/s, 4 levels | 10 | 290 of 1760 | 39 | 33 / 0 |

(At 22050 samples/s; 48000 gives the same within two pages. Pages without a check are tone only, short messages, or
have a word that could not be corrected. Three more samples on that page carry no FLEX frame either decoder finds.)

- **1600 bit/s:** all three pages are identical, address and text, to multimon-ng's.
- **3200 bit/s on four levels:** both phases decode. 445 messages with a good check and none with a bad one is the
  evidence that the four-level slicing, the phases and the page layouts are right.
- **6400 bit/s:** both recordings are speaker audio with a strong high-pass: a symbol's level sags by about a third
  within three symbols. Each symbol's first bit (phases A and C) survives that and its pages check; its second bit
  (phases B and D, idle in these recordings) does not. **Four phases at once are so far proven only on this
  crate's own encoder.**
- **multimon-ng as a reference:** the 1.1.9 that Ubuntu 22.04 packages crashes on the 3200 sample and prints long
  addresses wrongly, so beyond the 1600 sample it could not be compared with. A current one is still to try.

The recordings are live traffic and say what real pages said. The report prints counts only, and nothing from them
is in this repository.

```sh
cargo test --release -p uflex --test report -- --ignored --nocapture
```

## Using it

```rust
use uflex::{Demodulator, Event};

let mut rx: Demodulator = Demodulator::new(22050); // discriminator audio, 9600 to 48000 samples/s
for &x in samples {
    rx.push(x, |event| match event {
        Event::Frame(f) => { /* f.mode, f.cycle, f.frame */ }
        Event::Page(p) => { /* p.address.capcode(), p.kind, p.text, p.fragment, p.checked, p.errors */ }
        Event::Phase(s) => { /* s.state, s.pages, s.bad_words, s.corrected: how well the frame came in */ }
    });
}
```

A source of symbols uses `Receiver`: `rate()` says how the next symbol is sent (1600 a second on two levels through
a frame's sync part, then the frame's own rate) and `push` takes its level, 0 (the lowest frequency) to 3.
`Receiver<1>` keeps one phase, enough for 1600 bit/s. A source that already has a phase's 88 codewords calls
`decode::phase`. A hardware modem that syncs on `SYNC_MARKER` (the 32 bits that follow the mode pattern in every
frame) calls `Receiver::marker` and pushes the bits after it: the rest of sync 1 names the mode once more.

An alphanumeric message too long for a frame comes as fragments, frames apart. Each is reported as its own page
with its place (`Fragment`: number, more to come, message number); putting them together is the caller's.

## How it works

1. **Audio to symbols** (`demod`). A running sum over the middle half of each symbol; a PLL pulled into line by
   crossings of the middle level; while looking for a frame, a threshold half-way between a peak and a valley
   tracker. The 64 symbols that end sync 1 are half high and half low in every mode, so they give the frame's middle
   level and the outer levels' height. Through the frame the middle level is followed symbol by symbol, which is
   what made the 3200 bit/s recording readable: its audio is not flat to DC and the level wanders with the data.
2. **Sync 1.** The last 64 bits are compared, either way up, with a mode pattern, the 32 fixed bits after it and
   the pattern inverted. A match says where the frame is, its speed and its polarity.
3. **The frame information word**, one codeword at 1600 bit/s: the cycle (0 to 14) and the frame (0 to 127). Its
   BCH code, its 4-bit check and its cycle must all hold, or the receiver goes back to looking.
4. **Sync 2** is counted (25 ms at the frame's rate), then **the blocks** are taken apart as they arrive: 11 blocks
   of 8 codewords for each phase, sent a column at a time, each symbol's bit or two going to its codeword.
5. **Each phase** at the frame's end: its 88 codewords are corrected, the block information word says where the
   address and vector fields are, and each address with its vector becomes a page.

## Where the format's details came from

Motorola published FLEX's signalling only in part. What this crate does was written from:

- **Motorola's FLEXchip data sheet** (MC68175, appendices A and B): frame timing and phases, the address word
  ranges and long address sets, the vector types and their fields, numeric and alphanumeric message words, the
  message check sums, the fill characters.
- **S. L. McCulley, "Design and Implementation of a Practical FLEX Paging Decoder"**: the FSK levels and their
  Gray code, the 144-bit sync part at 1600 bit/s, the interleaving, the codeword's layout, generator and parity.
  A test builds the codeword check from that description alone.
- **The long address rule** (two words to a capcode from 2,101,249 up): ARIB STD-43's, as Embedded Artistry's
  FLEX reference page reports it. Only the set whose second word is a "long address 2" word has a capcode here.

Four things are in none of those and are here as the author knows them from how open FLEX decoders have long
worked (no code was taken from any of them): the sync 1 mode patterns, the frame information word's fields, the
block information word's fields, and the rule for the 4-bit check. **The recordings bear all four out** for the
modes heard: frames are found and numbered in order, and the pages in them check.

Still unchecked: the mode patterns for 3200 bit/s on two levels and the second 6400 pattern (no recording has
them), where a long address's five extra short-message digits sit, and what the encoder sends as sync 2 (the
receiver only counts its symbols).

## What it doesn't do yet

- **Audio with a strong high-pass** (a scanner's speaker output) on four levels at 3200 symbols a second. Undoing
  a known high-pass before slicing is the next thing to try, and is the same problem the RT-950 Pro's audio path
  has.
- No joining of fragments, no following of group calls (a temporary address assignment is reported as a page).
- Time and date block information words are skipped; the alphanumeric signature is not checked.
- A page whose check sum fails is still reported, with `checked: Some(false)`.

## On the RT-950 Pro

Ferrite receives POCSAG through the BK4829's own FSK modem, because the board's audio path cuts the low
frequencies a software slicer needs (manual, DEC-23). The same route may serve FLEX. A frame's sync part is at
1600 bit/s on two levels whatever the frame's own speed, so the modem should be able to find the frames of every
mode and read which they are; it can only go on to read the blocks of a 1600 bit/s frame, being two-level, and a
change of rate to 3200 bit/s on two levels would need it set up again inside 25 ms. **None of this has been tried
on a radio.**

The first question is whether the modem syncs at all, at a rate its documents don't name and on 32 bits of
preamble. A stock bench build (`tools/mkbtf.sh tx-bench`) can answer it with the `fsk` command it already has
(manual, TERM-43), the active slot on a FLEX channel, FM, wide:

```
fsk rx 1600 nocrc sync=78f35939 pre=4     word "A" for 1600 bit/s (84e7, 4f97, 215f for the other modes)
fsk rx 1600 nocrc sync=59395555 pre=4     or the 32 bits after any mode's pattern
fsk                                       the counts, and the 32 bytes after the last sync
fsk off
```

For a signal the other way up the sync word is the complement (`870ca6c6`). `modem::capture`, and the `modem`
example around it, read `fsk`'s answer: whether the bytes are a FLEX frame's sync part, which way round the modem
hands them over, the mode, the cycle and the frame. They read nothing of the blocks.

```sh
cargo run -q -p uflex --example modem < answer.txt
```

## Testing

```sh
cargo test -p uflex
```

Symbols: round trips of every kind of page in every phase at every speed and in both polarities; sync with wrong
bits and none in two million symbols of noise; two wrong bits in every codeword, bursts, and symbols read as the
level next door; lost address and vector words; the message checks; a full frame; nonsense that passes the code.
Audio: every speed at six sample rates, a DC offset as large as the signal, both polarities, noise, a sender's
clock 150 parts in a million off, frames of different speeds back to back, and nothing in noise or silence.

## Licence

[PolyForm Noncommercial 1.0.0](https://github.com/FerriteFW/ferrite/blob/6dfee849f9b43fed4978e9ded2ab74854a9b57b1/LICENSE.md).
