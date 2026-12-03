/* Original bounded bridge; ISC, see COPYRIGHT. */
#include <math.h>
#include <string.h>
#include "codec.h"

static void clear_history(umvoice_state *s) {
    memset(&s->current, 0, sizeof(s->current));
    memset(&s->previous, 0, sizeof(s->previous));
    memset(&s->enhanced, 0, sizeof(s->enhanced));
    umvoice_mbe_initMbeParms(&s->current, &s->previous, &s->enhanced);
    memset(s->pcm, 0, sizeof(s->pcm));
}

void umvoice_init(umvoice_state *s, uint32_t seed) {
    clear_history(s);
    s->rng = seed ? seed : UINT32_C(0x6d2b79f5);
}

/* Reject invalid numeric state before spectral math or float-to-int casts.
 * Limits exceed the ordinary codec range while keeping squared energy finite. */
static int valid(const umvoice_parms *p) {
    if (p->L < 9 || p->L > 56 || !isfinite(p->w0) || p->w0 < .01f || p->w0 > 1.0f
        || !isfinite(p->gamma) || fabsf(p->gamma) > 100.0f) return 0;
    for (int i=0; i<57; ++i) {
        if (!isfinite(p->Ml[i]) || p->Ml[i] < 0.0f || p->Ml[i] > 1.0e6f
            || !isfinite(p->log2Ml[i]) || fabsf(p->log2Ml[i]) > 100.0f
            || !isfinite(p->PHIl[i]) || !isfinite(p->PSIl[i])) return 0;
    }
    return 1;
}

static int prepare(umvoice_state *s, const uint8_t bits[49]) {
    char input[49];
    for (int i=0; i<49; ++i) {
        if (bits[i] > 1) { clear_history(s); return 3; }
        input[i] = (char)bits[i];
    }
    if (!valid(&s->previous) || !valid(&s->enhanced)) { clear_history(s); return 4; }
    int result=umvoice_mbe_decodeAmbe2450Parms(input, &s->current, &s->previous);
    if (result) { clear_history(s); return result==2 ? 1 : 2; }
    if (!valid(&s->current)) { clear_history(s); return 4; }
    umvoice_mbe_moveMbeParms(&s->current, &s->previous);
    umvoice_mbe_spectralAmpEnhance(&s->current);
    if (!valid(&s->current)) { clear_history(s); return 4; }
    umvoice_mbe_synthesizeSpeechf(s->pcm, &s->current, &s->enhanced, &s->rng);
    if (!valid(&s->current)) { clear_history(s); return 4; }
    for (int i=0; i<160; ++i) {
        if (!isfinite(s->pcm[i])) { clear_history(s); return 4; }
    }
    umvoice_mbe_moveMbeParms(&s->current, &s->enhanced);
    return 0;
}

static float scaled(float sample) {
    sample *= 7.0f;
    if (sample > 32760.0f) return 32760.0f;
    if (sample < -32760.0f) return -32760.0f;
    return sample;
}

int umvoice_decode_float(umvoice_state *s, const uint8_t bits[49], float out[160]) {
    int status=prepare(s,bits);
    for (int i=0; i<160; ++i) out[i]=scaled(s->pcm[i]) * (1.0f/32768.0f);
    return status;
}

int umvoice_decode_pcm(umvoice_state *s, const uint8_t bits[49], int16_t out[160]) {
    int status=prepare(s,bits);
    for (int i=0; i<160; ++i) out[i]=(int16_t)scaled(s->pcm[i]);
    return status;
}
