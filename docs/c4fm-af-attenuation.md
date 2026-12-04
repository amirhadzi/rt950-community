# C4FM AF DAC level experiment

This optional digital-reception build selects REG48 `0xB1FC` only for the exact C4FM FM receive slot and frequency. D-STAR retains `0xB1FF`; normal reception and APRS restore stock `0xB2BF`. The C4FM change lowers the AF DAC field from 15 to 12. It does not change filters, Raw9 routing, bandwidth, codec gain, receiver thresholds or the MCU DAC.

Signals sends the receive mode explicitly with the full source ID. A source or mode change invalidates captured audio and reapplies the receive recipe, including D-STAR/C4FM switches at the same frequency. The gain recipe is reapplied after light, changed and full retunes and after sleep, so APRS retaining `data=true` cannot inherit the C4FM value.

Host tests cover route selection, mode-only commands, register writes and restoration. They do not establish attenuation, speaker isolation or reception quality. Lower AF levels may reduce the signal reaching the ADC and prevent acquisition. Target resource checks and a controlled hardware comparison remain required before treating this as an improvement.
