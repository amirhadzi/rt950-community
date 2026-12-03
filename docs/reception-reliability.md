# Pager reception integrity

Work item: reception integrity and diagnostics, supporting the field-validation and
companion-status workstreams. The changes below have synthetic regression coverage.
Later bounded [handset checks](signals-handset-verification.md) exercise their
diagnostics; neither establishes independently matched live-page reliability.

## Interrupted FIFO reception

A retune, an ownership change, an exclusive tool or leaving the modem bench test
interrupts reception. It must not finalize an unfinished POCSAG message as though
the transmission ended normally. The FIFO decoder now has a distinct interruption
path. It retains pages already terminated by an address or idle word and discards
the unfinished message, polarity and orphan words until a fresh hardware sync.

The regression covers first and subsequent batches, both polarities and both
supported baud rates, followed by fresh reception. Normal end-of-transmission
handling is unchanged. Repeat suppression also includes the tuned frequency, so
an identical page on a different channel is independently reported.

## Passive bench diagnostics

`fsk pager stats` retains its existing framing, queued-page and queue-drop totals
and adds the following since-boot counters:

| Field | Meaning |
| --- | --- |
| Audio blocks | ADC halves actually handed to the pager modem. Each half is 8 ms. |
| Skipped | Pager halves withheld because the matching route was absent or a fresh stream had to be established. These are deliberate skips, not counted lost DMA interrupts. |
| Restarts | Decoder restarts after initial acquisition, a route change, or a changed ADC overrun count. The first potentially mixed half is skipped. |
| Capture overruns (all modes) | The existing global ADC lost-half counter. It includes other audio modes, so use before/after readings around an isolated pager run. |
| FIFO interruptions | In-progress hardware FIFO frames discarded by a retune, ownership change or exclusive mode. |

Reading the counters does not reset them, retune the receiver or touch modem
registers. Synthetic audio replay does not increment the pager audio counters.
Audio counters are 32-bit wrapping totals; compare them with wrapping deltas.
The FIFO interruption counter saturates. The `fsk pager stats` command is
bench-only. Normal user builds expose the relevant passive counters through
[Reception quality](reception-quality.md); they retain no page content or addresses.

The shared audio continuity decision is tested for absent routes, route changes
between adjacent halves, missed halves and counter rollover. A header count is
still separate from queued pages; queued pages are still separate from UI filtering
and stored records.

## Stack use while receiving

The hardware flash driver now declares at compile time that writes must be
queued. Shared callers cannot disable that requirement. This removes the
simulator's synchronous write future from the hardware UI stack and prevents a
future caller from blocking that task on flash timers. The simulator keeps its
existing synchronous and explicitly queued modes.

The empty store is constructed as a constant before its runtime flash driver is
attached and before it is published or mounted. This avoids nested full-store
and log-constructor temporaries during boot, at the cost of a constant in slow
flash. It adds no static RAM. Startup and terminal command buffers also have
separate function frames, so unrelated UI work does not retain their temporary
stack allocations.

SSTV and AFSK decoder startup copies a fully initialized constant into the shared
decoder storage instead of constructing another decoder on the interrupt stack.
Their two 6,048-byte initialization tables remain in slow flash, with narrowly
scoped audit allowances for these startup functions only. Per-sample tables and
processing retain their fast-flash requirements. PCM stream setters have separate
frames, and the SSTV transmit picture's constant row initialization avoids a large
temporary in the DSP task's polling frame. These changes add no static RAM.

Synthetic store regressions cover required queuing, refusal when the queue is
full, worker completion, and mounting after attaching a driver to the constant
empty store. The three profiles built from `206cfcb` passed the complete nested
interrupt stack check; their exact historical margins are recorded in
[three-profile verification](verification.md). The later private Signals build
has its own [resource audit](signals-verification.md). The final merged release
and other feature combinations require their own checks.

## Remaining checks

- Compare complete live pages with an independent receiver before claiming field
  decoding reliability.
- The first FIFO batch can release several completed pages together while polarity
  is being established. The bounded queue can still overflow; its drop count must
  be included in field reports. This change does not enlarge the queues.
- Re-run flash and stack checks when changing the verified profiles. Other
  features can change the resource margins.
