"""Regenerate the synthetic-model DFE seed coefficients, independently of RF traffic.

Development-only: Python 3, NumPy and SciPy. This does not import the receiver or
read any recordings. The unit tests use a separate Rust signal generator, other
bits/noise and perturbed analogue corners. Output is Q12; firmware adaptations
are bounded separately and do not use known payload bits.
"""
import numpy as np
from scipy import signal

rng = np.random.default_rng(23)
bits = rng.integers(0, 2, 12000)
for start in range(500, len(bits) - 400, 700):
    bits[start:start + 16] = bits[start]
    bits[start + 300:start + 330] = bits[start + 300]

# BT=0.5 Gaussian discriminator, ten samples per symbol at 48 kHz.
sigma = np.sqrt(np.log(2)) / (2 * np.pi * 0.5) * 10
axis = np.arange(-20, 21)
gaussian = np.exp(-axis ** 2 / (2 * sigma ** 2))
x = np.convolve(np.repeat(2.0 * bits - 1.0, 10), gaussian / gaussian.sum(), 'same')
for hz, kind in [(110, 'high'), (110, 'high'), (975, 'high'), (1450, 'low')]:
    b, a = signal.butter(1, hz / 24000, kind)
    x = signal.lfilter(b, a, x)
x *= 700 / (np.percentile(x, 99.5) - np.percentile(x, 0.5))
adc = np.clip(np.round(1242 + x + rng.normal(0, 2, len(x))), 0, 3195).astype(np.int64)

# The project's ADC DC blocker and 48-to-24 kHz FIR; these are model components,
# not coefficients obtained from a third-party D-STAR implementation.
dc = int(adc[0]) << 16
filtered = []
for reading in adc:
    sample = int(reading) << 16
    dc += (sample - dc) >> 11
    filtered.append(np.clip((sample - dc) >> 12, -32768, 32767))
taps = [-4, 7, 46, 104, 135, 69, -150, -490, -788, -780, -199,
        1070, 2877, 4799, 6275, 6826, 6275, 4799, 2877, 1070, -199,
        -780, -788, -490, -150, 69, 135, 104, 46, 7, -4]
y = np.convolve(np.r_[np.zeros(30, dtype=np.int64), filtered], taps[::-1], 'valid') >> 15
y = np.clip(y[1::2], -32768, 32767).astype(float)
y -= y.mean()
box = np.convolve(y, np.ones(5) / 5, 'full')[:len(y)]
box /= box.std()

# Three feed-forward samples, 24 previously transmitted decisions. The target
# is generated random data only. A causal one-symbol-delay solution is used.
z = box[::5]
target = 2.0 * bits - 1.0
w = np.zeros(27)
decisions = np.zeros(len(bits))
for n in range(26, len(bits) - 4):
    m = n + 1
    if m + 1 >= len(z):
        break
    inputs = np.r_[z[m + 1:m - 2:-1], decisions[n - 1:n - 25:-1]]
    estimate = w @ inputs
    decisions[n] = target[n]
    w += 0.01 * (target[n] - estimate) * inputs
print(np.rint(w * 4096).astype(int).tolist())
