# Bounded speech refill

Receive speech uses two 128-sample DAC halves at 8 kHz. A half plays for
16 ms; the DSP processes captured audio every 8 ms. Previously, a shortage
at the start of a DSP wake discarded the working speech unit and queued
input before that wake could finish synthesis.

When a unit is already in progress and fewer than 128 published samples
remain, the scheduler can leave the DAC-half signal pending until the end
of the same wake. It never waits for another wake. Synthesis gets 1 ms less
admission time to reserve the final copy. The cumulative 4 ms speech limit
and 6.5 ms total ADC-work limit remain unchanged. If the frame cannot finish,
the existing partial-tail drain and underflow accounting still apply.

The delayed copy checks the current DMA transfer count. The signaled half
must still be inactive, with at least 16 transfers remaining. At 8 kHz this
provides at least 1.875 ms, including an arbitrary timer phase. The check
and 128 integer sample conversions run under a short interrupt mask. Codec
publication and resets stay outside it. UART reception is polled before
each group of eight samples using the existing clock-switch polling path.
The copy has a separate 1 ms guard and contributes to both cumulative limits.
Source permission, DMA loss counters and physical position are checked again
afterward. A stale half cancels playback instead of receiving new data.

An RF discontinuity or expired test lease between the two service calls
cancels the delayed copy. It cannot start a replacement unit with the smaller
time allowance. Rejected codec units still occupy their normal 20 ms as
silence. They are distinct from discarded queued or unfinished units.

## Reproducing the scheduler checks

With Python 3 and the installed `nightly-2026-10-01` rustup toolchain:

```sh
python3 tools/check_speech_scheduler.py
```

To check the files used for an exact prepared build:

```sh
python3 tools/check_speech_scheduler.py \
  --source .work/<prepared-source>/firmware/src/tasks/speech.rs
```

`--rustc` selects a rustup compiler shim if it is not on `PATH`. The tool
uses a temporary directory and reports the tested scheduler and audio-HAL
hashes only after compilation and both test groups pass. Tests run serially
because the fake hardware uses global state.

The tool compiles the actual scheduler and DMA-position guard. It models
Voice, DMA interrupts, clock costs and UART reception. Coverage includes
180 combinations of half, event age, PCM shortage and final-stage count;
lost or newly arrived DMA events; delayed entry into the mask; post-copy
cancellation; partial tails; source replacement; and unchanged timing guards.
The core tests separately verify real codec queue and PCM accounting,
including rejected silent units and a completed float frame awaiting a slot.

The model demonstrates ownership and scheduling behavior under its stated
costs. It does not measure target execution time. Its 2 microsecond UART-poll
cost is a test assumption. The linked image still needs fast-flash and nested
stack checks, inspection of the protected copy and UART polling interval at
the supported baud rates, and a hardware run with transport and DMA-loss
counters retained. Passing the model alone is not a hardware playback claim.
