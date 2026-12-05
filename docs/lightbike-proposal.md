# Lightbike game proposal

An original lightbike game could offer a CPU opponent, two players sharing one
handset, and an experimental link between two radios. This is a design proposal;
no game, resource fit or simultaneous packet link has been demonstrated.

## Local play

A 48 by 56 cell board, drawn with five-pixel cells, occupies 240 by 280 pixels.
Two bits per cell require 672 bytes for the board, plus player and game state.
Update changed cells directly. A full 240 by 320 RGB565 framebuffer would need
153,600 bytes, exceeding the MCU's 96 KiB RAM.

Use integer movement, deterministic collision rules and a CPU opponent with a
bounded search. Two players entering the same cell or swapping head positions
on one tick both lose. Local play means sharing the keypad in this proposal.
Separate left/right key pairs are possible, but simultaneous key handling and
comfort need a physical test. Logic at 8 to 12 ticks per second is a target,
not a measured result. Use original artwork and sound.

The game would take exclusive ownership of the inactive decoder workspace.
Survey mode, decoders, automatic beacons and speech would pause while playing.
PTT would pause or leave the game before ordinary radio operation resumes.
Final RAM, stack, code size and display timing need an exact build check. Keep
the game behind an optional feature until those checks pass; current speech
development images have very little application flash available.

## Two radios

Both radios would agree on a seed, rules and tick number. Exchange turn inputs,
session and sequence identifiers, acknowledgements and a state hash. Do not
stream screen images or continuous coordinates. Reject stale packets, bound
retries, listen before sending and pause on link loss or a state mismatch.

The current packet path uses 1,200 bit/s Bell 202 and AX.25. With no digipeater,
18 bytes of header and FCS plus a 12 to 20 byte game payload give a 30 to 38 byte
packet. Its body takes about 200 to 253 ms before bit stuffing, or 240 to 304 ms
with maximum stuffing. Adding the default, configurable 300 ms preamble,
20 ms trail and 100 ms unkey interval gives an estimate of 660 to 724 ms for
framing and unkey time. Allow extra time for DAC drain, task scheduling and receiver settling.
Both players' exchange therefore needs roughly 1.3 to 1.5 seconds plus those
delays, contention and retries.

Choose the update interval from an airtime budget. The two packets alone occupy
roughly 1.1 to 1.25 seconds of RF time at these settings, so an exchange every
three seconds would occupy about 37 to 42 percent of the channel. Longer gaps,
turn-triggered updates and short matches would reduce channel use, battery load
and heating. Such limits are engineering choices, not a claimed legal duty-cycle
rule.

Start RF play with slow, discrete turns. Smooth drawing cannot remove this
input delay. The two BK radio chips expose an opposite-band receive path during
transmit, but current packet software stops receiving during transmission.
Simultaneous packets require new modem scheduling and measured receiver
desensitisation and isolation. Shorter preambles or a faster modem also need
bench validation before promising faster gameplay.

## UK trials

Use licensed, low-power, attended simplex operation on a clear amateur data
channel. Include callsigns and publish the packet format. Ofcom permits amateur
leisure activity and requires identification and avoidance of undue
interference; this suggests a hobby game between amateur stations can fit those
conditions. See the [Ofcom licence conditions](https://www.ofcom.org.uk/siteassets/resources/documents/spectrum/emf/emf-amateur-licence-terms-and-conditions.pdf?v=386197).

The [2026 RSGB 70 cm plan](https://rsgb.services/public/bandplans/21/) lists
digital communications segments at 432.625 to 432.675 MHz and 433.625 to
433.675 MHz. Choose a channel only after checking activity and occupied
bandwidth. Avoid APRS, calling channels, repeaters and satellite allocations.
The [Ofcom coordination notice](https://www.ofcom.org.uk/siteassets/resources/documents/manage-your-licence/amateur/notice-of-coordination-procedures?v=330959)
excludes 431 to 432 MHz within 100 km of Charing Cross. Low power does not remove
that exclusion. Band-plan guidance and licence conditions have different status;
the licence conditions are binding.

## Suggested order

1. CPU and shared-keypad prototype, with resource and key-handling checks.
2. Deterministic two-player protocol tested over a cable, including packet loss.
3. Short, attended simplex RF trials with measured airtime and loss.
4. Faster modem or cross-band work only if the earlier measurements justify it.
