/// Measured on normal RT-950 demodulated audio captured at 16 kHz. The coefficients
/// and symbol period are fixed for every received frame and contain no message data.
pub static NORMAL: uflex::stream::Calibration = uflex::stream::Calibration {
    taps_q7: [
        35, -34, 31, -15, 1, -13, -9, 24, 10, 8, 18, 33, 29, 33, 56, 63, 33,
        24, 33, 21, 37, -4, 11, 32, 13, 21, 4, -2, 19, 15, -9, -22, 41,
    ],
    bias: -51_547,
    samples_per_symbol_q16: 655_285,
};
