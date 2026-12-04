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

typedef struct {
    umvoice_parms current, previous, enhanced;
    uint32_t rng;
    float pcm[160];
    uint8_t next_harmonic, last_harmonic, pending, reserved;
} umvoice_state;

_Static_assert(sizeof(float)==4 && sizeof(int)==4, "32-bit float/int required");
_Static_assert(sizeof(umvoice_parms)==1164, "unexpected parameter layout");
_Static_assert(sizeof(umvoice_state)==4140, "Rust/C state size mismatch");
_Static_assert(_Alignof(umvoice_state)==4, "Rust/C state alignment mismatch");

int umvoice_mbe_decodeAmbe2450Parms(char *, umvoice_parms *, umvoice_parms *);
void umvoice_mbe_initMbeParms(umvoice_parms *, umvoice_parms *, umvoice_parms *);
void umvoice_mbe_moveMbeParms(umvoice_parms *, umvoice_parms *);
void umvoice_mbe_spectralAmpEnhance(umvoice_parms *);
void umvoice_mbe_synthesizeSpeechf(float *, umvoice_parms *, umvoice_parms *, uint32_t *);
int umvoice_mbe_synthesis_begin(float *, umvoice_parms *, umvoice_parms *, uint32_t *);
void umvoice_mbe_synthesis_range(float *, umvoice_parms *, umvoice_parms *, uint32_t *, int, int);

void umvoice_init(umvoice_state *, uint32_t);
/* Begin returns 0 when prepared; step returns 5 while pending, 0 on completion.
 * Other values match decode statuses. Pending steps leave output untouched. */
int umvoice_begin(umvoice_state *, const uint8_t[49]);
int umvoice_step_pcm(umvoice_state *, int16_t[160]);
int umvoice_decode_float(umvoice_state *, const uint8_t[49], float[160]);
int umvoice_decode_pcm(umvoice_state *, const uint8_t[49], int16_t[160]);
#endif
