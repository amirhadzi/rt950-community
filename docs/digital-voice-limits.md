# Digital voice on this handset: what was reached and why it stops here

Reviewed on 5 December 2026. This record closes the digital voice work in this
project. It applies to the experimental `c4fm-speech` feature and, for the
reason given below, to any other mode that would play decoded speech through
the handset (D-STAR voice, DMR and the like).

## Summary

C4FM DN speech is decoded on the handset and is intelligible. It cannot be made
pleasant to listen to in software, because the radio's audio wiring puts the
raw receiver audio and the decoded speech on the same analogue node. The
decoder needs that raw audio, and the speaker hears it too. No register or pin
reachable from firmware separates the two.

The speech feature stays in the source as an experiment and is not part of any
published image. Work continues on the data that travels beside the voice,
which needs neither the speaker nor the speech DAC: see
[C4FM station data](c4fm-station-data.md).

## The shared audio node

Four things meet at one point on the board:

- the audio outputs of the two BK4829 receiver chips,
- the MCU's DAC (PA4), which plays decoded speech and local tones,
- the MCU's ADC input (PA2), which feeds every software decoder,
- the volume control and speaker amplifier.

Two consequences follow.

1. **The speech DAC leaks into the decoder's input.** Measured on the handset,
   the leak is linear and stable at about 0.4 ADC counts per DAC code and does
   not change with the receive level. Without correction it corrupts the C4FM
   symbols while speech plays, which is what made early playback choppy.
2. **The raw C4FM audio is always audible.** A C4FM signal through an FM
   discriminator sounds like harsh noise. Lowering the receiver's audio level
   quietens it, and weakens the decoder's input by the same amount.

The two are one trade. The ratio of decoded speech to raw noise in the speaker
equals the ratio of speech leak to wanted signal at the decoder.

## What was built

- An adaptive canceller removes the DAC leak from the decoder's input. It reads
  the DAC's position at every capture interrupt, predicts the next 64 codes and
  subtracts their filtered copy (three polyphase filters of 12 taps with
  running-average tails). On a model that uses the measured leak path it is
  worth about 30 dB.
- The C4FM receive level became a build setting. At the decoder's ADC a C4FM
  signal measures about 125 counts peak to peak at level 0 and about 1000 at
  level 3; the ADC clips from level 6.

## Results

Model figures, clean voice units once the canceller has learned the path:

| Receive level | Clean units | Decoded speech against raw audio in the speaker |
| ---: | ---: | ---: |
| 3 | 98.5 % | -6.4 dB |
| 2 | 97.7 % | -0.3 dB |
| 1 | 92.9 % | +5.7 dB |
| 0 | 82.5 % | +11.7 dB |

The receiver needs about 30 dB of signal over the speech leak. With a 30 dB
canceller that puts the usable point at level 2, where speech and raw noise are
about equally loud.

Handset, live signal from a second transceiver, one operator listening:

| Receive level | Duration | Units received | Decoded | Rejected | Underflows | Listening report |
| ---: | ---: | ---: | ---: | ---: | ---: | --- |
| 3 | about 15 s | 775 | 684 | 20 | 14 | Every word understood, no choppiness; voice buried under loud noise, volume at maximum |
| 2 | about 28 s | 1420 | 1287 | 30 | 21 | Noise much lower, level with or just under the voice; volume just below maximum |

An injected test clip on the handset decoded 420 of 420 units with one
underflow, the same as with no canceller, so the codec keeps up at 144 MHz.

## What was tried to separate the two

| Attempt | Result |
| --- | --- |
| Two audio switch pins, PB8 held low and PC9 driven high, singly and together | No change in the leak or the raw audio at the decoder's ADC; the operator heard no difference in any of the four states |
| Receiver de-emphasis with matching re-emphasis in the decoder, to dull the raw noise | About half a level step (+5.3 dB at 95 % clean units, against 92.9 % for the same balance by level alone); not pursued |
| Louder playback, hard clipped | Gain 8: +3.2 dB at 95.5 % clean; gain 16: +5.8 dB at 91.3 %. The leak rises with the speech, so this is the receive level trade again |
| Louder playback through a limiter | Worse per decibel than clipping (gain 16: +1.7 dB at 96.1 %) |
| Reading the discriminator digitally instead of through the audio node | The BK4829 offers no such readout |

A second, smaller fault was found on the way. At 144 MHz the periodic battery
measurement shares the ADC with audio capture and each measurement costs the
capture seven or eight samples, most of one C4FM symbol. A model with no leak
at all loses about three points of clean units to it. Withholding the
measurement while speech plays is written but not built, because the speech
image has no flash to spare.

## What would be needed

Hardware that keeps the receiver audio away from the speaker while the decoder
still receives it, or that keeps the speech DAC away from the decoder's input.
Either is a board modification and outside this project's scope.

## Scope of this evidence

Model figures come from a host simulation that uses the leak path measured on
one handset. Handset counters come from the firmware's own readback during the
named tests. Listening results are one operator's report on one radio. No
recording, callsign or received content is published.
