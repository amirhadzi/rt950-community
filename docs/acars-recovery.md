# ACARS recovery test

The test compares the same ACARS receiver with soft decisions disabled
and enabled. It uses generated audio and synthetic aircraft identifiers.
Both receivers process the same 48 kHz samples through the ADC decimator
and the 24 kHz demodulator. Each stream contains ten consecutive blocks.
The receiver stays active between blocks. A successful block must match
every transmitted byte after SOH through the two CRC bytes.

## Reproduce the comparison

From the project root, use the Rust nightly pinned by the firmware build.
The preparation step creates a local checkout of the pinned upstream
revision and applies the community overlay.

```sh
source_dir=$(python3 tools/prepare.py)
python3 tools/acars_replay.py --source "$source_dir" --first 8501 --count 128
```

The script compiles two temporary copies of the demodulator. It switches
off soft decisions in the control copy. It leaves the checkout unchanged.
No connected radio, field recordings or private profile are required.

## Results

Each profile uses 128 streams and 1,280 transmitted blocks.

| Synthetic condition | Direct only | With recovery |
| --- | ---: | ---: |
| Clean | 1,280 | 1,280 |
| Noise | 1,161 | 1,249 |
| Filtered audio with noise | 1,166 | 1,251 |
| Interfering tone | 587 | 1,109 |
| Clock drift | 1,265 | 1,272 |
| **All blocks** | **5,459** | **6,161** |

The receiver gained 702 blocks and lost none in these streams. The tone
test accounted for 522 of the gains. Complete reports that fit one log
row increased from 1,511 to 1,766 out of 1,920. No incorrect block passed
CRC in this run. These figures measure recovery on the generated inputs.
Results on air depend on interference, receiver settings and missing
samples.

## What the receiver checks

The readers use a shared history of discriminator samples and independent
bit clocks. A reader that sees an early end marker waits for peers that
saw the same start of header. An intact copy wins. For a downlink with
a failed CRC, the receiver can use the confidence of each phase decision
to form one candidate per reader. It only changes bytes in the payload
after the message number and flight. Each affected byte must have bad odd
parity and one uniquely weak bit. The candidate must match the original
CRC. The decoder rejects conflicting repairs and never fills missing audio
with guessed text.

For a field check, follow the [receiver guide](receiver-update.md). Count
direct and recovered records separately, note incomplete reports and
measure time actually spent on the channel. Report aggregate counts only.
