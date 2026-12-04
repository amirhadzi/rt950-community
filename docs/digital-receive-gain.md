# Digital receive gain comparison

The experimental `dv-metadata` build sets REG48 to `0xB1FF` only for the exact
D-STAR or C4FM receive slot and frequency. This changes Gain2 from 43 to 31,
a nominal 6 dB reduction. The DAC gain, Raw9 route, receive filters and bandwidth
remain unchanged. Every other receive tune restores stock `0xB2BF`, including
a light retune from digital receive to APRS when both use `data=true`.

The existing BK4829 driver uses Gain2 bits 9:4. The manufacturer's
[BK4819 V3 register list, page 8](https://alfaexploit.com/files/BK4819V3Registers_List_20201218.pdf)
documents 0.5 dB steps for that field. Its absolute gain range differs from the
BK4829 driver's comments, so this comparison specifies only the relative change.
The public BK4829 datasheet does not establish whether Raw9 passes this gain
stage. Hardware measurements must confirm its effect on raw ADC levels,
lower-rail samples and decoding before any improvement is claimed.

Run the route and register regressions in a prepared source checkout:

```sh
cargo test --locked -p ferrite-radio --features dv-metadata --lib digital_gain_tests::
```

These tests execute the real route predicate and receive recipes on a recording
bus. They do not establish analogue performance or firmware image size.
