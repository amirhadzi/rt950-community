# C4FM speech startup reserve

The optional speech decoder now holds up to twelve packed voice units instead
of seven. Each entry is seven bytes. The extra five entries add 35 bytes of
payload storage; alignment can increase the containing type by more. The two
PCM frames and the codec's existing retained float frame are unchanged. Final
image, static RAM and stack gates still apply.

Normal playback waits for the existing three completed frames plus seven
queued encoded units. With five units per 100 ms payload, this waits for a
second burst before starting the speaker. The reserve reduces sensitivity to
late bursts without claiming to fix sustained synthesis slower than playback.

A terminator releases this gate. So does 160 ms without accepted input, counted
by the continuing 24 kHz input samples. RF payload reception already resets
that age; successfully accepted injected test units now do so too. Rejected or
overflowed test units do not refresh it. No timer field was added. This is a
quiet-input timeout, not a fixed delay from the first unit: continuing sparse
input can extend the wait until the normal reserve is present or input stops.

One or two completed frames can also start after the terminator or quiet
timeout, provided there is no remaining encoded or working unit. Startup needs
complete, unconsumed PCM frames and never starts an empty DAC. Both DMA halves
are initialized. A partial startup half enters the existing tail drain, and
software idle cannot stop valid samples already copied to active DMA. Source,
PTT, fault and permit revocation still stop playback immediately.

Only an exhausted terminated tail suppresses the underflow count. A shortage
that discards encoded, working or retained ready speech remains a counted
underflow even after a terminator. Queue overflow, cancellation and the
ten-second injected-test lease remain bounded and visible. The existing RF
gap rule of 150 ms and the 4 ms work / 6.5 ms ADC limits are unchanged.

The frozen probe remains version 1 and 112 bytes. Its four-bit queued-count
field supports twelve entries; a compile-time assertion prevents growth beyond
fifteen. Earlier seven-entry images retain their original capacity. A reader
accepting snapshots up to twelve does not establish the capacity of an older
image; bind every measurement to its exact build and source.

Host checks use production queue and startup operations with 128-sample DAC
halves, delayed grants and five-unit arrival bursts, including 50 ms of added
burst delay. They check ordered samples, one/two/five-unit tails, termination,
timeout, overflow, cancellation and sustained insufficient synthesis capacity.
An actual-firmware-module model checks both DMA halves, short-tail draining,
late grants, PTT revocation and the unchanged timing guards. These are offline
checks, not proof of RF reception, physical DAC rate or audible continuity.
