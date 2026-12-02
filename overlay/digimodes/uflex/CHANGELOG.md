# Changelog

## 0.1.0 (unreleased)

First prototype.

- `Demodulator`: discriminator audio to symbols at 9600 to 48000 samples/s: a half-symbol window, a PLL on the
  middle level's crossings, the frame's levels from sync 1, the middle level followed through the frame.
- `Receiver`: symbols (levels 0 to 3) to frames and pages at 1600, 3200 and 6400 bit/s, either polarity; integer
  only. Keeps one, two or four phases.
- `decode::phase`: a phase's 88 codewords to pages: tone only, short numeric, numeric, alphanumeric fragments,
  on one-word and long addresses, each with its message check.
- `code`: the BCH(31,21) codeword with parity through `upocsag::bch` (two errors corrected), the 4-bit check.
- `encode`: pages to a frame's symbols.
- `Receiver::marker`: a start after a hardware modem's sync word, for the BK4829's FSK modem.
- `modem::capture` and the `modem` example: what a bench build's `fsk rx` caught after FLEX's sync word, read as
  far as the frame information word.
- On the Signal Identification Wiki's recordings: 1600 bit/s as multimon-ng; 3200 bit/s on four levels, 445
  messages with a good check and none bad; 6400 bit/s in part (speaker audio: each symbol's first bit only).
