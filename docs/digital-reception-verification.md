# Digital reception verification, 3 December 2026

The experimental D-STAR and C4FM metadata build passed its host tests, ARM
flash-placement and stack checks, package verification and flash dry run. It was
installed on one RT-950 Pro, and the handset reported the expected build ID.
Live D-STAR and C4FM decoding remains unverified. Listening checks in four
90-second windows and two 180-second C4FM windows produced no valid displayed
header or offline replay result; this record makes no claim of a successful
digital header decode.

This build reads CRC-validated D-STAR radio headers and C4FM Frame Information
Channel records. It does not decode speech, D-STAR slow data, C4FM callsigns or
WIRES-X traffic. See [the receiver instructions](digital-metadata.md) for the
supported fields, handset controls and audio-path limitations.

## Build identity

| Item | Value |
| --- | --- |
| Upstream revision | `6dfee849f9b43fed4978e9ded2ab74854a9b57b1` |
| Overlay tree used by the build | `19f811cf972067510d0923014016ad30102fc69d` |
| Implementation through | `73db22a` |
| Firmware build ID | `471848945a9b39f7` |
| Features | `tx`, `hacker`, `dv-metadata`; game omitted |
| Package SHA-256 | `2567c81a987c7834cf858c2d6d658746b484ac61c958c39a47ed8245d39ef4cc` |

This identifies the unsigned operator build tested here. It includes private
customisations and is not a public firmware download. A neutral release needs
its own package hash and verification. The game was left out to retain space
for the receive tools; the source still supports it as an optional feature.

## Automated checks

The final verification run completed 31 Rust test suites, with 1,573 passing
test executions, and 45 Python tests. These are executions across the selected
suites, not a count of unique tests or a claim that ignored tests ran. The
firmware build, `slowcheck`, `stackcheck`, package checks and backup-aware flash
dry run all passed.
The standalone offline replay tool's two input-parser tests also passed.

Synthetic modem tests cover valid framing, CRC rejection, polarity, partial
headers, noise and streaming boundaries. Integration tests cover decoder
selection, exact slot and frequency matching, source changes, lost audio
blocks, stale events and display handling. The firmware resets metadata state
when capture restarts, and transfers complete validated records to the UI in a
bounded queue. It drops whole records if that queue fills.

The D-STAR and C4FM implementations were written from the published protocol
specifications. Their source directories document the protocol references and
test limitations. Synthetic success does not establish receiver sensitivity,
compatibility with a particular transmitter, or operation through the radio's
analog path.

## Resource checks

| Resource | Final build |
| --- | ---: |
| Application image | 993,280 bytes |
| Space left in the 1,012 KiB application region | 43,008 bytes, or 42 KiB |
| Fast-flash allocation | 203,864 of 217,088 bytes |
| Fast-flash budget remaining | 13,224 bytes |
| Static RAM | 71,936 bytes |
| Remaining stack region | 26,368 bytes |
| Stack checker worst bound | 24,236 bytes |
| Required stack reserve | 1,088 bytes |
| Margin beyond that reserve | 1,044 bytes |

These figures apply to this feature set and exact build. The stack figure is a
static bound under the checker's call-graph and interrupt model. It is not a
runtime high-water measurement or proof that every possible input meets the
8 ms audio-processing deadline. Known-signal tests and target timing evidence
are still needed before claiming reliable live digital reception.

After all six digital checks and the APRS observation, the runtime stack
watermark reported 8,104 unused bytes. Restart diagnostics still reported the
normal startup with zero consecutive restarts. This bounds stack use only for
the paths exercised in these windows; it does not replace the static audit.

ARM machine-code inspection confirmed that D-STAR and C4FM initialise their
state directly in the shared decoder slot. The AFSK and SSTV initial values
reside in named fast-flash tables and copy directly into that slot. No large
decoder construction temporary or new slow-flash audit waiver was required.

## Installation and preserved data

The backup-aware dry run and physical installation both completed successfully.
Post-installation readback matched build `471848945a9b39f7` and confirmed the
Hacker theme. The 424-byte settings record, saved test channel and APRS settings
matched their pre-installation bytes.

Package verification also checked all 24,499 original boot-picture bytes and
all 704 repeater records. This establishes that the tested package retained
those assets. It does not substitute for a new visual inspection of the boot
animation. Private artwork, settings, backups, recordings and received traffic
are excluded from this report.

## Field evidence and remaining work

Earlier [APRS field checks](aprs-field-validation.md) established live decoding
on the preceding installed build. They included an independent decode of audio
captured from the same handset, with the limitations recorded there. Those
results are separate from verification of this new firmware.

After the first four digital checks, this new build received a live APRS frame during a
120-second NFM observation on 144.800 MHz with open squelch and USB audio off.
The frame counter reached one, with zero failed-frame or queue-drop counts.
A subsequent Heard readout contained an updated station entry whose age placed
it in that window. The audio-stream block counter stayed unchanged. No audio
was recorded for an independent decode in this window. Original settings,
APRS settings and the channel were restored and compared byte-for-byte; the
radio was left on Home with the Hacker theme selected and the cable closed.

Six receive-only checks used FM, open squelch and a direct antenna feed. The
selected reader stayed available and controls remained responsive. Both test
sessions returned to the original APRS memory. Settings and the channel record were
restored and verified byte-for-byte. No transmission was initiated.

| Reader | Receive frequency | Listening time | Valid header displayed | Offline valid headers | Lost USB audio blocks |
| --- | ---: | ---: | --- | ---: | ---: |
| C4FM | 145.6125 MHz | 90 s | No | 0 | 1 |
| C4FM | 439.5875 MHz | 90 s | No | 0 | 4 |
| D-STAR | 439.7625 MHz | 90 s | No | 0 | 2 |
| D-STAR | 430.2875 MHz | 90 s | No | 0 | 5 |
| C4FM | 439.7125 MHz | 180 s | No | 0 | 4 |
| C4FM | 433.0250 MHz | 180 s | No | 0 | 2 |

The two longer checks prioritised C4FM at the operator's request. The repeater
keeper lists [GB7PT on 439.7125 MHz](https://cambridgerepeaters.net/repeaters/gb7pt)
as Fusion-only. [GB3BV on 433.025 MHz](https://hertsrepeaters.com/)
supports Fusion and analogue FM. Directory status is not a live transmission
confirmation. These frequencies had the strongest UHF peaks in the preceding
direct-feed survey, which itself did not identify a digital signal.

The handset display was sampled approximately every ten seconds. Its latest
validated metadata remains visible until cleared or replaced. These are display
observations, not a hardware frame-counter measurement. Offline replay used the
same Rust receiver implementation as the firmware, so it is not an independent
decoder comparison. None of the six replays reported a sync candidate.

The recordings used the normal 12 kHz, companded USB audio stream and were
resampled to 24 kHz for replay. Native metadata decoding receives 24 kHz PCM
after the ADC DC-removal and 5 kHz low-pass stage. USB audio adds stream-only
adaptive gain, half-band filtering and decimation, followed by mu-law encoding.
It is not a sample-identical copy of the native decoder input. SQL 0 was verified
because the USB stream remains squelch-gated even with a metadata reader active.
The four initial recording lengths were 89.936 to 90.000 seconds; the longer
recordings were 179.936 and 179.984 seconds. In all recordings,
transport gaps were not padded. Resampling does not restore analog bandwidth or
information lost to companding or transport gaps. Firmware audio queue drops
remained zero across these checks. The complete UI snapshots also reported no
lost ADC halves: this build omits the `late` field while its global counter is
zero. USB losses are a separate measurement. No lost halves in these windows
does not establish the processing margin for every possible received frame.

The second C4FM window reported cached CPU load of 81 to 82 percent; the second
D-STAR window reported 61 to 64 percent, at 120 MHz. These observations do not
cover the processing cost of successful FEC and header recovery. They do not
establish the worst-case audio-processing deadline.

No known transmission was available. A display waiting for a header cannot
distinguish an inactive transmitter from a receive-path limitation. D-STAR also
needs the start of a transmission to read its radio header. Stronger UHF RSSI
after bypassing the antenna device does not identify a modulation or prove a
digital decode. The device model and port response remain unverified.

The next evidence needed is a known transmission through the handset's actual
receive path, compared with an independent reference or a known fixture, plus
on-target timing and continuity checks. Successful decoding should be recorded
with the exact build and configuration before this capability is described as
verified over the air.

## Independent C4FM examples

The unchanged offline receiver recovered 232 CRC-valid FICH records from three
independently published I/Q examples. The first two come from
[Michael Roe's SDR samples](https://github.com/michael-roe/sdr-samples/tree/43e7ceb29be2ddf0dd76f7d07cbf3e656e97e708).
The source revision was `43e7ceb29be2ddf0dd76f7d07cbf3e656e97e708`. Its README
describes examples of voice/data mode 2 and full-rate voice, sampled at 48 kHz.
It does not establish whether they were captured over the air, so no such claim
is made here.
The third is the [DSD-Neo YSF input fixture](https://github.com/arancormonk/dsd-neo/blob/f47e8a7cb5fb741330696a9857bd1393539a012e/tests/fixtures/iq/ysf.iq),
an unsigned 8-bit I/Q file at 48 kHz. No third-party decoder was run, and no
external decoder code or sample file was added to the firmware or public tree.

| Source file | Duration | CRC-valid FICH records | Decoded data type |
| --- | ---: | ---: | --- |
| `c4fm-48k.wav` | 12.90625 s | 86 | 2, voice/data mode 2 |
| `c4fm-vw-48k.wav` | 12.28125 s | 87 | 3, full-rate voice |
| DSD-Neo `ysf.iq` | 6.000 s | 59 | 2, voice/data mode 2 |

The first two results each included one header and one terminator. The third
included one header. The remaining records were communications frames. None of
the three replays reported a FEC or CRC failure. The total
number of transmitted frames is not independently known, so these counts are
not a measured decode rate or sensitivity result.

The I/Q examples were converted to a discriminator waveform using
consecutive-sample phase differences, median frequency-offset subtraction and
polyphase resampling from 48 to 24 kHz. The output scale was two PCM counts per
hertz. No firmware or decoder changes were made to obtain these results. The
recordings, conversion scripts and detailed results remain outside the public
source tree. This provides a check independent of this project's generated
fixtures, but still does not exercise the handset's analog path or decode speech.
