# Native speech output diagnostics

The optional `c4fm-speech,rx-audio-probe` build records output measurements during an explicitly started `voice-test` session. They help distinguish codec output, DMA activity and speaker control when decoded-unit counts alone cannot explain silence. They do not establish voltage at the DAC pin, sound at the speaker or RF decoding.

After stopping the test, `voice-test output` streams ten fixed words. It accepts no address or register argument. The existing 112-byte `voice-test diag` timing block is unchanged. A running test refuses the output read; a restart during streaming produces a busy or incomplete reply that the host must reject.

The named `RT950_C4FM_OUTPUT` object contains ten atomic 32-bit words, exactly 40 bytes. Rows use byte offsets `00000000`, `00000010` and `00000020`, with four, four and two hexadecimal words respectively.

| Word | Meaning |
| --- | --- |
| 0 | Magic `43564F31` (`CVO1`) |
| 1 | Byte size in the upper 16 bits, version in the lower 16 bits: `00280001` |
| 2 | Largest absolute native codec PCM sample before firmware's `/8` gain, from 0 to 32768 |
| 3 | New receive DAC starts that reached the HAL start operation |
| 4 | Receive DAC start refusals |
| 5 | Observed receive DMA half/full flags, counting two when both flags are present |
| 6 | Bitwise OR of hardware observations: present at least once |
| 7 | Bitwise AND: present in every recorded observation |
| 8 | Last hardware observation |
| 9 | Number of hardware observations |

Observation bits are PB8 output latch (0), PE4 output latch (1), PC12 output latch (2), DAC1 enabled (3), DAC1 buffer enabled (4), DAC1 DMA enabled (5), TMR6 counter enabled (6), and DMA2 channel 3 enabled (7). They are read while receive playback owns the DAC. Zero observations leaves all three flag words zero and gives them no hardware meaning. OR bits need not have been present simultaneously; the last word describes one observation. Output latches and enable bits are not measurements of an analogue voltage.

DMA flags come from the actual interrupt status register, not playback-service calls. Hardware flags can collapse repeated events before servicing, so this count cannot reconstruct every missed lap. An already-running, idempotent start call counts as neither a new start nor a refusal. All counters saturate. Test start clears measurements; stopping freezes them through the timing probe's existing active state.

A refused or undelivered test start can leave an earlier frozen block intact. A valid layout alone does not establish that measurements belong to the current run. The private reader requires a positive current accepted-unit delta, matching frozen timing counters, consistent timing accounting and the start acknowledgement before interpreting output as current. This consistency check assumes exclusive control of the test session; it is not a firmware session identifier.

The firmware stops receive DMA, disables its IRQ and clears pending flags before resetting the output block. DSP owns the PCM/start/observation fields; only the DAC ISR increments the event field. Peak measurement scans each published 160-sample codec frame before attenuation, outside the masked refill. Hardware observations also run outside that refill and are charged to the existing DAC-service budget. There are no additional PCM buffers or `Device` fields. Normal builds omit this telemetry, and non-test speech skips the PCM scan.

The extra work is a bounded integer peak scan per published frame, a small register snapshot per DSP wake while RX owns playback, and an integer event update in the DAC ISR. The 4 ms synthesis/service and 6.5 ms ADC limits are unchanged. Exact target stack, static RAM, ISR timing and flash placement still require the final image audits.

Host checks use the actual HAL and scheduler sources:

```sh
python tools/check_rx_audio.py --regs PREPARED/firmware/src/hal/regs.rs
python tools/check_speech_scheduler.py
cargo test -p ferrite-core --features c4fm-speech,rx-audio-probe --lib c4voice
cargo test -p ferrite-app --features hacker,c4fm-speech,rx-audio-probe --lib tests::signals::voice
```

The Cargo commands run inside a prepared source tree. The register model checks feature-off behavior, pin and DAC2 preservation, start refusal and idempotence, actual DMA flags, reset ordering, frozen measurements and observation reads that do not write registers. Synthetic timing costs verify accounting and cancellation, not target execution time.
