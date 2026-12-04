# C4FM AF DAC level experiment

This optional digital-reception build selects REG48 `0xB1FC` only for the exact C4FM FM receive slot and frequency. D-STAR retains `0xB1FF`; normal reception and APRS restore stock `0xB2BF`. The C4FM change lowers the AF DAC field from 15 to 12. It does not change filters, Raw9 routing, bandwidth, codec gain, receiver thresholds or the MCU DAC.

Signals sends the receive mode explicitly with the full source ID. A source or mode change invalidates captured audio and reapplies the receive recipe, including D-STAR/C4FM switches at the same frequency. The gain recipe is reapplied after light, changed and full retunes and after sleep, so APRS retaining `data=true` cannot inherit the C4FM value.

Host tests cover route selection, mode-only commands, register writes and restoration. They do not establish attenuation, speaker isolation or reception quality. Lower AF levels may reduce the signal reaching the ADC and prevent acquisition. Target resource checks and a controlled hardware comparison remain required before treating this as an improvement.

## Optional runtime control

Builds with both `c4fm-speech` and `rx-audio-probe` accept `voice-test af 0` through `voice-test af 15`. Select C4FM reception first. The command queues the requested level; it does not acknowledge a hardware write. `voice-test af` reads the Radio owner's chosen setting, not REG48. An inactive setting or an unchanged queried value can mean the route is not ready or the owner refused a queued request.

The Radio owner checks the exact source, current tuned receive chip, Raw9 route, ADC capture and idle receive state before accepting a change. A valid SET cancels playback, invalidates captured audio, then retunes with the new level. Invalid, stale or transmitting requests make no change. Queries do not cancel playback. D-STAR and other receive modes ignore the level.

The override is not saved. Reboot, source/mode changes, PTT and commands that interrupt receive clear the retained override; the next C4FM receive recipe uses level 12. Clearing the chosen-setting observation alone does not claim an immediate REG48 restoration before that retune. Levels 0 and 15 are valid field values; neither is claimed to provide independent speaker isolation. Keep the receiver thresholds unchanged while measuring whether lowering this field also reduces ADC signal and acquisition.

The Beken-branded [BK4829 register table, pages 26-27](https://github.com/user-attachments/files/24468902/1_BK4829.Registers.Table.pdf) describes the low AF DAC field as 15 maximum and 0 minimum, with approximately 2 dB steps. This is a public mirror, not an authenticated vendor-hosted copy. The same table marks Raw9 as reserved. Neither the minimum level nor this route is documented here as an independent speaker mute.
