# Passive raw ADC diagnostics

Local work item: characterize ADC headroom before changing receiver gain. The implementation and host tests use synthetic data only. Physical validation belongs to the coordinated handset session; no hardware result is claimed here.

Normal receive and transmit builds expose a fourth RX quality page, **Raw ADC**. Open RX quality directly through `MENU 0 4 2 7`; use `1`/`3`, up/down or the knob to select the page. It does not retune, change filters or gain, reset decoders, or clear hardware counters. MENU still resets only the existing Global ADC display interval.

Each completed window summarizes exactly 48,000 raw ADC samples consumed by the DSP task, normally one second at 48 kHz. It retains no audio. The denominator, counts at the lower rail (`<= 4`) and upper rail (`>= 4091`), raw minimum, maximum and integer arithmetic mean all describe those same samples before decimation, DC removal, FLEX compensation or listening AGC. The original boot-total rail counter keeps its original thresholds and behavior.

These are ADC-code measurements. Noise can hit a rail; these numbers do not establish clipping during a wanted transmission, RF signal quality, successful decoding or BER. The mean is a raw code, not an audio/DC-removed amplitude. Out-of-range ADC codes are retained in the maximum/mean rather than concealed by masking.

The page shows age and wall span in milliseconds. Its end timestamp is device uptime when the final DMA half was consumed, not UTC or a precise RF arrival timestamp. A complete window remains visible when capture stops, explicitly labelled inactive; while capture runs it becomes stale after two seconds without a new completed window. Missing values are unavailable/collecting, never measured zero.

Pager frequency attribution is present only when every half was accepted by the existing pager admission guard at the same frequency. Changes in route generation, the missed-half total, or a scheduling gap over 24 ms discard the partial window and suppress attribution on its first new half. Other ADC consumers, unadmitted halves or mixed routes have **Global / unknown** scope. The frequency describes the historical window, not a claim that the receiver is currently tuned there. No decoder admission decisions change.

The ordinary UI readback also includes one `adcraw` line when hardware supports these measurements:

```
adcraw samples=48000 low=0 high=0 min=1200 max=2800 mean=2048 at=10000 span=1000 freq10=15302500 capture=1 fresh=1
```

`freq10` uses 10 Hz units; zero means unknown/global attribution. `at` and `span` are milliseconds; `capture` and `fresh` are numeric booleans. Poll readback without navigation keys to avoid contaminating a measurement with unrelated UI activity. Do not sum successive copies of the same completed window. A UI answer can span task ticks; the single `adcraw` line uses one coherent device snapshot. The simulator reports this hardware measurement unavailable unless a test explicitly supplies a synthetic snapshot.

Acceptance checks:

- Synthetic threshold-boundary samples have an exact denominator and correct separate rail counts, minimum, maximum and mean.
- Missing halves, route changes and long gaps discard partial windows; mixed or absent routes never inherit pager attribution.
- Uptime wrap, stale/inactive/empty states and invalid raw codes remain explicit.
- All four RX quality pages render within bounds; controls/readback leave settings, watch, slots and radio commands unchanged.
- Worst-case readback values fit the existing 256-byte line. No payload data or ADC sample buffers are added.
- The bounded types are at most 32 B for a published snapshot, 52 B for the partial window and 16 B for a stack-local block summary. Integrated ARM flash/RAM/nested-stack audits remain required.

Focused tests in an isolated prepared source checkout:

```
cargo test --locked -p ferrite-core --lib adcquality::
cargo test --locked -p ferrite-app --features hacker --lib screens::rxquality::
cargo test --locked -p ferrite-core --lib msg::tests::small
cargo test --locked -p ferrite-sim --features hacker --test signals_views
```

Set `RT950_RXQUALITY_PREVIEW` to a private output prefix for optional synthetic render previews. Physical follow-up should compare stable no-key windows with and without independently verified wanted RF activity before deciding whether an analog gain change is appropriate. Preserve existing settings and runtime slot state; gain experiments are outside this change.

Host validation: all 12 selected tests above passed with the pinned `nightly-2026-10-01` toolchain and offline dependencies (4 ADC tests, 5 quality-view tests, 1 message-size test, 2 simulator navigation tests). The fourth-page synthetic render was inspected. These checks used normal `hacker` features without `bench`; integrated ARM resource audits and physical measurements remain separate acceptance steps.
