# Pager reception integrity

Work item: reception integrity and diagnostics, supporting the field-validation and
companion-status workstreams. These are host-tested changes; they establish no new
over-the-air reception claim.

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
The FIFO interruption counter saturates. Diagnostic counters are bench-only and
retain no page content or addresses.

The shared audio continuity decision is tested for absent routes, route changes
between adjacent halves, missed halves and counter rollover. A header count is
still separate from queued pages; queued pages are still separate from UI filtering
and stored records.

## Remaining checks

- Compare complete live pages with an independent receiver before claiming field
  decoding reliability.
- The first FIFO batch can release several completed pages together while polarity
  is being established. The bounded queue can still overflow; its drop count must
  be included in field reports. This change does not enlarge the queues.
- Re-run flash and stack checks for the final combined community image. Other
  features can change the resource margins.
