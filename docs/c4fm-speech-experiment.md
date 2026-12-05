# C4FM speech experiment

The optional `c4fm-speech` feature adds receive playback for System Fusion V/D
Mode 2, usually labelled DN on a Yaesu radio. It requires `dv-metadata` and uses
the existing C4FM selection. Other Fusion payload types and D-STAR speech are
not decoded. FICH CRC validation does not validate the speech payload.

The native path takes 24 kHz discriminator samples. Its decoder, AMBE state,
twelve compressed units and two 160-sample PCM frames share the DSP decoder slot.
Five units arrive in each complete 100 ms radio frame. Parameter preparation
and bounded harmonic stages run after ADC work. A unit can span ADC wakes;
only its completed 160-sample frame becomes playable. At most one unit completes
per wake. The codec retains one completed lookahead frame in its existing float
workspace until a PCM slot is free. It can prepare ahead while both PCM slots
are occupied. The encoded input is released after parameter preparation; result
counters advance only when its final PCM is published. No PCM slot is overwritten.
Normal 8 kHz playback waits for those three completed frames plus seven queued
encoded units, then Radio grants the route. A terminator or 160 ms of accepted-input
quiet releases the reserve gate, with a separate escape for fully decoded short
tails. The five additional packed entries add 35 bytes before alignment. See the
[startup reserve](c4fm-speech-startup.md) for latency, short-tail handling and
resource limits. The ADC continues running. PC12 remains low and Radio retains
speaker control.

The native codec uses one unvoiced oscillator per harmonic, with its synthesis
file compiled at `-O3`. Its parameter decoder and validation bridge retain
`-Os`; fast-math is disabled. This setting changes the synthesized waveform
from quality three. The separate host reference renderer remains unchanged.
Build and listening results are recorded in [verification](c4fm-speech-verification.md).
An optional [144 MHz build experiment](clock144-experiment.md) selects the
existing clock configuration for a separate image; the default remains 120 MHz.

Retuning, a changed source, PTT, muting and a DAC takeover revoke playback.
An interrupted payload resets interpolation history at the first unit after
the gap, after preceding accepted units have been synthesized, provided the queue has
room. Queue shortage still clears interpolation history without
resetting the modem's in-progress acquisition. The final partial DAC half is
padded with silence and drained. A terminator lets the buffered voice finish.
Parameter preparation starts only when preceding ADC work has used at most
2.5 ms. Once preparation is done, harmonic stages are admitted while cumulative
codec work plus DAC service is below 3 ms and
elapsed ADC work is below 5.5 ms, reserving 1 ms for the next stage.
The timing cutoff stops speech if codec work plus DAC service exceeds 4 ms
or work including ADC wake latency exceeds 6.5 ms. DAC service includes bounded
publication of completed float samples and remains charged on a wake that does
not start another unit; no harmonic synthesis runs from the PCM callback. The stage reserve still
requires target measurement. ADC and DAC late counters also revoke playback.
Speech below 120 MHz is refused before decoding, without overriding the clock
policy. A timing fault requires a new session or explicit test to retry.
These are safeguards for the experiment, not evidence that its deadline is met.

The speech feature uses a 240 KiB fast-flash tripwire. Other profiles retain
212 KiB. The physical application limit remains 244 KiB and the linker's hard
boundary check is unchanged. The initial native map used 238,904 bytes of fast
flash, with 10,952 bytes left before the physical boundary. Every packaged build
still needs its own final flash and stack checks.

`ui` reports a `voice` line after activity. `source=1` means RF processing and
`source=2` means explicitly injected test bits. `rf` and `test` count accepted
units, `decoded` and `rejected` count published codec results, and `overflow`
and `underflow` describe queue losses. `max_us` is the largest cumulative codec
work plus conservative DAC service in one ADC wake, including publication and
all stages run in that wake. It does not measure a complete 20 ms voice unit. `budget` counts timing cutoffs and
low-clock refusals, and `adc_late` and `dac_late` are DMA counters.
Counters are cumulative and do not establish intelligibility on their own.

## Scheduling checks

Host tests exercise the actual queues with five-unit bursts every 100 ms,
192-sample ADC wakes, 128-sample DAC halves and a delayed Radio grant. All 880
combinations of two/three-wake processing patterns averaging at most 2.5 wakes
per unit, both DMA phases, eight ADC arrival offsets and tested jitter patterns
including plus or minus 8 ms and up to 50 ms of added burst delay preserve all
420 units and 67,200 samples in order. Separate cases cover one-, two- and
five-unit short streams, termination, quiet timeout and delayed grants.
A sustained three-wake workload fails the throughput check as expected. These
synthetic timing checks do not establish the handset's processing speed or
promise tolerance of arbitrary burst delays. Exact-codec tests separately cover
publication order, rejected-unit silence and cancellation of working or held
frames. Target timing and listening tests are still required for this revision.

## Private playback check

The test input exists only with both `c4fm-speech` and `rx-audio-probe`. It is
excluded from normal release profiles. Select an RX-only memory in C4FM mode
with the flat receive route active. The test refuses a transmitting, scanning,
muted, accessory-connected or otherwise incompatible route.

- `voice-test start` starts a fixed ten-second lease. Repeating it cannot extend
  the lease. PTT aborts it and inhibits key-up until PTT is released.
- `voice-test bits <49 bits>` submits one unit using exactly 49 ASCII zeroes or
  ones.
- `voice-test batch <70 hex digits>` submits five consecutive units. Each unit
  is seven bytes, with bit `i` in byte `i / 8`, least significant bit first.
  Only bit zero of the seventh byte may be set. The whole command is validated
  before any unit is queued. Send one five-unit batch per 100 ms; the `test`
  counter confirms acceptance beyond the terminal's queued acknowledgement.
- `voice-test stop` ends the test. A key, route change or expired lease also
  stops it. `voice-test` without arguments shows the normal UI diagnostics.

Injected bits are never RF decode evidence and cannot request transmit. This
check must be followed by a controlled RF DN transmission and listening test.
Before a hardware image is used, verify the final ELF's flash placement, native
stack call graph including C math, and sustained DWT timing. Keep operator
recordings, settings, boot art and received traffic out of public test fixtures.
