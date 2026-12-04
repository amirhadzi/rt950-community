/* Original bridge declarations; ISC, see COPYRIGHT. */
#ifndef UMVOICE_CODEC_H
#define UMVOICE_CODEC_H
#include <stdint.h>

/* Layout retained from mbelib 1.3.0, with its ISC notice in COPYRIGHT. */
typedef struct {
    float w0;
    int L, K;
    int Vl[57];
    float Ml[57], log2Ml[57], PHIl[57], PSIl[57];
    float gamma;
    int un, repeat;
} umvoice_parms;

/* Preparation and rendered float PCM have disjoint lifetimes. No output may
 * be published until preparation has finished and synthesis has cleared PCM. */
typedef struct {
    float Cik[4][6], Tl[56];
    union {
        struct { float Gm[9], Ri[9]; uint8_t hoc[4]; } early;
        struct { float delta[56]; uint8_t index[56]; } interp;
    } scratch;
    float Sum43, BigGamma, unvc;
    uint8_t Ji[4], phase, cursor, block, within;
} umvoice_parameter_work;

typedef struct {
    float Rm0, Rm1, R2m0, R2m1;
    uint8_t phase, cursor;
} umvoice_enhancement_work;

typedef union {
    umvoice_parameter_work parameters;
    umvoice_enhancement_work enhancement;
} umvoice_preparation;

typedef struct {
    umvoice_parms current, previous, enhanced;
    uint32_t rng;
    union { float pcm[160]; umvoice_preparation preparation; };
    uint8_t next_harmonic, last_harmonic, pending, reserved;
} umvoice_state;

_Static_assert(sizeof(float)==4 && sizeof(int)==4, "32-bit float/int required");
_Static_assert(sizeof(umvoice_parms)==1164, "unexpected parameter layout");
_Static_assert(sizeof(umvoice_preparation)<=640, "preparation must fit PCM workspace");
_Static_assert(sizeof(umvoice_state)==4140, "Rust/C state size mismatch");
_Static_assert(_Alignof(umvoice_state)==4, "Rust/C state alignment mismatch");

int umvoice_parameters_start(umvoice_parameter_work *, const char *, umvoice_parms *, umvoice_parms *);
int umvoice_parameters_step(umvoice_parameter_work *, umvoice_parms *, umvoice_parms *);
void umvoice_enhancement_start(umvoice_enhancement_work *);
int umvoice_enhancement_step(umvoice_enhancement_work *, umvoice_parms *);
int umvoice_mbe_decodeAmbe2450Parms(char *, umvoice_parms *, umvoice_parms *);
void umvoice_mbe_initMbeParms(umvoice_parms *, umvoice_parms *, umvoice_parms *);
void umvoice_mbe_moveMbeParms(umvoice_parms *, umvoice_parms *);
void umvoice_mbe_spectralAmpEnhance(umvoice_parms *);
void umvoice_mbe_synthesizeSpeechf(float *, umvoice_parms *, umvoice_parms *, uint32_t *);
int umvoice_mbe_synthesis_begin(float *, umvoice_parms *, umvoice_parms *, uint32_t *);
/* Writable PCM/RNG must not overlap each other or either parameter object.
 * Only the range function has this contract; phase preparation mutates params. */
void umvoice_mbe_synthesis_range(float *restrict, const umvoice_parms *, const umvoice_parms *, uint32_t *restrict, int, int);

void umvoice_init(umvoice_state *, uint32_t);
/* Begin prepares parameters synchronously; begin_staged only starts them.
 * Advance performs one bounded preparation stage or four complete harmonics.
 * It returns 5 while working, otherwise retains
 * complete PCM/status until publish consumes it. Rejected units retain silence.
 * Busy begin and premature publish reject without replacing the pending frame. */
int umvoice_begin(umvoice_state *, const uint8_t[49]);
int umvoice_begin_staged(umvoice_state *, const uint8_t[49]);
int umvoice_advance(umvoice_state *);
int umvoice_publish_pcm(umvoice_state *, int16_t[160]);
int umvoice_step_pcm(umvoice_state *, int16_t[160]);
int umvoice_decode_float(umvoice_state *, const uint8_t[49], float[160]);
int umvoice_decode_pcm(umvoice_state *, const uint8_t[49], int16_t[160]);
#endif
