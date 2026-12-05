/* Standalone ASan/UBSan test using generated bits, no received speech. */
#include <assert.h>
#include <limits.h>
#include <math.h>
#include <stdio.h>
#include <string.h>
#include "codec.h"

static void pitch(uint8_t bits[49], int value) {
    const int positions[7]={39,38,37,3,2,1,0};
    for(int i=0;i<7;++i) bits[positions[i]]=(value>>i)&1;
}

static void synthesis_boundaries(void) {
    const int harmonics[]={9,30,56};
    /* Explicitly cover maximum-L unvoiced work and both V/UV transitions.
     * Generated bit streams alone need not visit every synthesis branch. */
    for(unsigned c=0;c<3;++c) for(unsigned p=0;p<3;++p)
    for(int old_voice=0;old_voice<2;++old_voice)
    for(int new_voice=0;new_voice<2;++new_voice) {
        umvoice_parms current={0}, previous={0};
        current.L=harmonics[c]; previous.L=harmonics[p];
        current.w0=3.14159265358979323846f/(current.L+0.5f);
        previous.w0=3.14159265358979323846f/(previous.L+0.5f);
        for(int i=0;i<57;++i) {
            current.Vl[i]=new_voice; previous.Vl[i]=old_voice;
            current.Ml[i]=0.1f*(i+1); previous.Ml[i]=0.12f*(i+1);
            current.PSIl[i]=0.02f*i; previous.PSIl[i]=0.03f*i;
        }
        float pcm[160];
        uint32_t rng=UINT32_C(0x950);
        umvoice_mbe_synthesizeSpeechf(pcm,&current,&previous,&rng);
        for(int i=0;i<160;++i) assert(isfinite(pcm[i]));
    }
}

static void staged_corruption(void) {
    umvoice_state state;
    uint8_t bits[49]={0};
    int16_t pcm[160];
    pitch(bits,119);
    for(int fault=0;fault<4;++fault) {
        umvoice_init(&state,1);
        assert(umvoice_begin(&state,bits)==0);
        if (fault==0) state.next_harmonic=0;
        if (fault==1) state.next_harmonic=57;
        if (fault==2) state.last_harmonic=255;
        if (fault==3) state.pending=255;
        for(int i=0;i<160;++i) pcm[i]=1234;
        assert(umvoice_step_pcm(&state,pcm)==4);
        for(int i=0;i<160;++i) assert(pcm[i]==0);
        assert(!state.pending);
    }
    umvoice_init(&state,1);
    assert(umvoice_begin(&state,bits)==0);
    assert(umvoice_step_pcm(&state,pcm)==5);
    state.pcm[5]=NAN;
    int status=5;
    for(int i=0;i<14 && status==5;++i) status=umvoice_step_pcm(&state,pcm);
    assert(status==4);
    for(int i=0;i<160;++i) assert(pcm[i]==0);
    assert(!state.pending);
    for(int fault=0;fault<4;++fault) {
        umvoice_init(&state,1);
        assert(umvoice_begin(&state,bits)==0);
        while(umvoice_advance(&state)==5) {}
        if (fault==0) state.next_harmonic=1;
        if (fault==1) state.last_harmonic=1;
        if (fault==2) state.reserved=255;
        if (fault==3) state.pcm[159]=NAN;
        assert(umvoice_publish_pcm(&state,pcm)==4);
        for(int i=0;i<160;++i) assert(pcm[i]==0);
        assert(!state.pending);
    }
}

static void preparation_boundaries(void) {
    umvoice_state direct, staged, snapshot;
    uint8_t bits[49]={0};
    int16_t expected[160],actual[160];
    umvoice_init(&direct,17);umvoice_init(&staged,17);
    int maximum=0;
    for(int p=0;p<128;++p) {
        pitch(bits,p);
        int want=umvoice_decode_pcm(&direct,bits,expected);
        int got=umvoice_begin_staged(&staged,bits),steps=0;
        if(!got)do {
            assert(steps<48);
            snapshot=staged;
            assert(umvoice_begin_staged(&staged,bits)==4);
            assert(memcmp(&snapshot,&staged,sizeof(staged))==0);
            assert(umvoice_publish_pcm(&staged,actual)==4);
            assert(memcmp(&snapshot,&staged,sizeof(staged))==0);
            for(int i=0;i<160;++i)assert(actual[i]==0);
            got=umvoice_advance(&staged);++steps;
        }while(got==5);
        if(steps>maximum)maximum=steps;
        assert(got==want);
        assert(umvoice_publish_pcm(&staged,actual)==want);
        assert(memcmp(actual,expected,sizeof(actual))==0);
        assert(memcmp(&staged,&direct,sizeof(staged))==0);
    }
    assert(maximum==48);
    /* Cancellation at every prep/harmonic/Ready boundary resets the entire
     * union, history and RNG, with no incomplete output escaping. */
    for(int boundary=0;boundary<=48;++boundary) {
        umvoice_init(&staged,17);pitch(bits,119);
        assert(umvoice_begin_staged(&staged,bits)==0);
        for(int step=0;step<boundary;++step)umvoice_advance(&staged);
        umvoice_init(&staged,29);umvoice_init(&direct,29);
        assert(memcmp(&staged,&direct,sizeof(staged))==0);
    }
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
    synthesis_boundaries();
    staged_corruption();
    preparation_boundaries();
    puts("umvoice ASan/UBSan generated-bit checks passed");
    return 0;
}
