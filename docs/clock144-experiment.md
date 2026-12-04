# Optional 144 MHz experiment

The build tool accepts `--clock-mhz 144` for a separate experimental image.
The default remains 120 MHz. Existing default build identities, feature lists
and filenames are unchanged. The option selects the firmware's existing
`clock-144` configuration without enabling bench commands or changing stored
settings, artwork or the selected theme.
This is the normal operating clock. The existing governor can still select
24 MHz when idle or in Low Power Mode; audio activity prevents a clock switch.
The separate 240 MHz prediction boost becomes 144 MHz in this build.

For the private speech experiment, append the option to the existing verified
build command. The firmware build becomes `tools/mkbtf.sh tx clock-144` with
the same `FERRITE_FEATURES` as before. Do not add `clock-144` to that variable:
it is also passed to the host parts maker, which has no hardware clock feature.
The upstream files are named `ferrite-tx-144.*`; the community variant, output
directory and final filename also gain `-144`.

The selected clock participates in the build ID. A retained proof must use
`build_id(..., clock_mhz=144)`, the suffixed artifact and its `tx-144` manifest
kind. Retain the exact ELF, firmware checksum, Cargo fingerprint chain and
resource audits again. A 120 MHz proof cannot certify this image. Keep the
previous verified image available for restoration.

The identified AT32F403AVGT7 supports 144 MHz within the published 2.6 to 3.6 V
operating range, including the lower clock limit when SPIM is used. This does
not establish the radio board's supply margin, temperature or RF behavior.
See [Artery's operating limits, Table 13](https://www.arterychip.com/download/DS/DS_AT32F403A_V2.04_EN.pdf).
The existing clock driver uses automatic stepping above 108 MHz as described
in [Artery's clock guide](https://www.arterychip.com/download/APNOTE/AN0082_AT32F403A_407_CRM_Start_Guide_EN_V2.0.4.pdf).

The 144 MHz tree has these consequences:

| Item | 120 MHz build | 144 MHz build |
| --- | ---: | ---: |
| Core and AHB | 120 MHz | 144 MHz |
| APB buses | 60 MHz | 36 MHz |
| Timer input clock | 120 MHz | 72 MHz |
| ADC clock | 10 MHz | 6 MHz |
| External flash SPI clock | 15 MHz | 9 MHz |
| LCD strobe delay multiplier | 1 | 2 |

Timer dividers preserve the 2 kHz system tick, 48 kHz ADC trigger and 8 kHz
receive DAC trigger. UART divisors are recalculated; the 230400 setting is
approximately 230769 baud at 144 MHz, an error of +0.16%. The cable uses UART4,
so the MCU's USB clock divider is not part of this link. Core-bound work has
20% more cycles per interval, but peripheral work can take longer. Periodic
preempted sensor conversions also lengthen and can disturb the ordinary ADC
capture. DMA late counters alone cannot rule out that effect.

This option adds no new audio buffer or stored setting. Link size, fast-flash
placement and nested stack usage still need checking for the exact image.
The build tool runs the clock-tree divisor and switching tests for this option
in addition to the usual complete verification pipeline.
No deadline guard is relaxed. The existing low-clock speech refusal remains.

Begin with a bounded receive-only trial and both independent injected speech
fixtures. Record the actual clock, accepted and completed units, timing and
DMA counters, temperature, cleanup and original-asset checks. These tests do
not establish RF decoding. Before making this a normal profile, compare
reception and the noise floor at both clocks, including the VHF and UHF amateur
bands. A 144 MHz clock and its 432 MHz harmonic make self-interference worth
measuring; frequency coincidence alone is not evidence of a spur.

The option is experimental. No 144 MHz hardware or reception result is claimed
by adding this build selector.
