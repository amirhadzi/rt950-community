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
    s->next_harmonic=s->last_harmonic=s->pending=s->reserved=0;
}

void umvoice_init(umvoice_state *s, uint32_t seed) {
    clear_history(s);
    s->rng = seed ? seed : UINT32_C(0x6d2b79f5);
}

/* pending: 0 idle, 1 harmonic work, 2 complete PCM awaiting publication,
 * 3 parameter preparation, 4 enhancement. Preparation uses the float output
 * workspace only before synthesis clears it. The retained Ready status uses
 * the fourth progress byte, without another buffer. */
static int ready(umvoice_state *s, int status) {
    s->next_harmonic=s->last_harmonic=0;
    s->pending=2;
    s->reserved=(uint8_t)status;
    return status;
}

static int failed(umvoice_state *s, int status) {
    clear_history(s);
    return ready(s,status);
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

int umvoice_begin_staged(umvoice_state *s, const uint8_t bits[49]) {
    if (s->pending) return 4;
    char input[49];
    for (int i=0;i<49;++i) {
        if(bits[i]>1)return failed(s,3);
        input[i]=(char)bits[i];
    }
    if(!valid(&s->previous) || !valid(&s->enhanced))return failed(s,4);
    int result=umvoice_parameters_start(&s->preparation.parameters,input,&s->current,&s->previous);
    if(result)return failed(s,result==2?1:2);
    s->next_harmonic=s->last_harmonic=s->reserved=0;
    s->pending=3;
    return 0;
}

int umvoice_begin(umvoice_state *s, const uint8_t bits[49]) {
    int result=umvoice_begin_staged(s,bits);
    if(result)return result;
    while(s->pending==3 || s->pending==4) {
        result=umvoice_advance(s);
        if(result!=5)return result;
    }
    return 0;
}

int umvoice_advance(umvoice_state *s) {
    if(s->pending==3) {
        int result=umvoice_parameters_step(&s->preparation.parameters,&s->current,&s->previous);
        if(result==5)return 5;
        if(result || !valid(&s->current))return failed(s,4);
        umvoice_mbe_moveMbeParms(&s->current,&s->previous);
        umvoice_enhancement_start(&s->preparation.enhancement);
        s->pending=4;
        return 5;
    }
    if(s->pending==4) {
        int result=umvoice_enhancement_step(&s->preparation.enhancement,&s->current);
        if(result==5)return 5;
        if(result || !valid(&s->current))return failed(s,4);
        int last=umvoice_mbe_synthesis_begin(s->pcm,&s->current,&s->enhanced,&s->rng);
        s->next_harmonic=1;s->last_harmonic=(uint8_t)last;s->pending=1;
        return 5;
    }
    if (s->pending==2 && s->next_harmonic==0 && s->last_harmonic==0 && s->reserved<=4)
        return s->reserved;
    if (s->pending!=1 || s->next_harmonic<1 || s->last_harmonic>56
        || s->next_harmonic>s->last_harmonic) {
        return failed(s,4);
    }
    int last=s->next_harmonic+3;
    if (last>s->last_harmonic) last=s->last_harmonic;
    umvoice_mbe_synthesis_range(s->pcm, &s->current, &s->enhanced, &s->rng,
                               s->next_harmonic, last);
    s->next_harmonic=(uint8_t)(last+1);
    if (last<s->last_harmonic) return 5;
    if (!valid(&s->current)) return failed(s,4);
    for (int i=0; i<160; ++i) {
        if (!isfinite(s->pcm[i])) return failed(s,4);
    }
    umvoice_mbe_moveMbeParms(&s->current, &s->enhanced);
    return ready(s,0);
}

static int prepare(umvoice_state *s, const uint8_t bits[49]) {
    /* The whole-unit wrappers cannot consume a prior unpublished frame. */
    if (s->pending) return failed(s,4);
    int result=umvoice_begin(s,bits);
    if (result) return result;
    do { result=umvoice_advance(s); } while (result==5);
    return result;
}

static float scaled(float sample) {
    sample *= 7.0f;
    if (sample > 32760.0f) return 32760.0f;
    if (sample < -32760.0f) return -32760.0f;
    return sample;
}

int umvoice_publish_pcm(umvoice_state *s, int16_t out[160]) {
    if (s->pending!=2) {
        memset(out,0,160*sizeof(*out));
        return 4;
    }
    int status=umvoice_advance(s); /* validates the retained Ready marker */
    for (int i=0; i<160; ++i) {
        if (!isfinite(s->pcm[i])) { status=failed(s,4); break; }
    }
    for (int i=0; i<160; ++i) out[i]=(int16_t)scaled(s->pcm[i]);
    s->next_harmonic=s->last_harmonic=s->pending=s->reserved=0;
    return status;
}

int umvoice_step_pcm(umvoice_state *s, int16_t out[160]) {
    int status=umvoice_advance(s);
    return status==5 ? status : umvoice_publish_pcm(s,out);
}

int umvoice_decode_float(umvoice_state *s, const uint8_t bits[49], float out[160]) {
    int status=prepare(s,bits);
    for (int i=0; i<160; ++i) out[i]=scaled(s->pcm[i]) * (1.0f/32768.0f);
    s->next_harmonic=s->last_harmonic=s->pending=s->reserved=0;
    return status;
}

int umvoice_decode_pcm(umvoice_state *s, const uint8_t bits[49], int16_t out[160]) {
    (void)prepare(s,bits);
    return umvoice_publish_pcm(s,out);
}
