# Original mbelib sources

This directory contains the AMBE2450-related files from
[szechyjs/mbelib](https://github.com/szechyjs/mbelib/tree/9a04ed5c78176a9965f3d43f7aa1b1f5330e771f),
revision `9a04ed5c78176a9965f3d43f7aa1b1f5330e771f`.

The files use the ISC permission notice retained in
each source file and [COPYRIGHT](mbelib/COPYRIGHT). The upstream
[README](mbelib/README.md), including its patent notice, is retained separately.
These files keep their own licence; the project's PolyForm licence does not
replace it. This source licence is not a patent-clearance opinion.

One bounds correction is applied in `ambe3600x2450.c`: the upper interpolation
neighbour is clamped to harmonic 56 at both `log2Ml` reads. Otherwise the last
harmonic can read element 57 before multiplying it by a zero interpolation
weight. Other copied source files are unchanged.

Only the optional computer-side speech tool links these sources. The handset
firmware does not include them at this stage. No code from mbelib-neo or a GPL
decoder is included here.
