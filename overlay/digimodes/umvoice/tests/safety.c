/* Standalone ASan/UBSan test using generated bits, no received speech. */
#include <assert.h>
#include <limits.h>
#include <math.h>
#include <stdio.h>
#include "codec.h"

static void pitch(uint8_t bits[49], int value) {
    const int positions[7]={39,38,37,3,2,1,0};
    for(int i=0;i<7;++i) bits[positions[i]]=(value>>i)&1;
}
int main(void) {
    umvoice_state state;
    float pcm[160];
    uint8_t bits[49]={0};
    umvoice_init(&state,1);
    /* Both low and high parameter combinations, including maximum L=56. */
    for(int fill=0;fill<2;++fill) for(int p=0;p<128;++p) {
        for(int i=0;i<49;++i) bits[i]=(uint8_t)fill;
        pitch(bits,p);
        for(int repeat=0;repeat<8;++repeat) {
            umvoice_decode_float(&state,bits,pcm);
            for(int i=0;i<160;++i) assert(isfinite(pcm[i]) && fabsf(pcm[i])<=1.0f);
        }
    }
    uint32_t random=UINT32_C(0x832ba951);
    for(int frame=0;frame<10000;++frame) {
        for(int i=0;i<49;++i) {
            random^=random<<13;random^=random>>17;random^=random<<5;
            bits[i]=(uint8_t)(random&1);
        }
        umvoice_decode_float(&state,bits,pcm);
        for(int i=0;i<160;++i) assert(isfinite(pcm[i]) && fabsf(pcm[i])<=1.0f);
    }
    state.previous.L=INT_MAX;
    assert(umvoice_decode_float(&state,bits,pcm)==4);
    for(int i=0;i<160;++i) assert(pcm[i]==0.0f);
    bits[48]=255;
    assert(umvoice_decode_float(&state,bits,pcm)==3);
    for(int i=0;i<160;++i) assert(pcm[i]==0.0f);
    puts("umvoice ASan/UBSan generated-bit checks passed");
    return 0;
}
