/*
 * Copyright (C) 2010 mbelib Author
 * GPG Key ID: 0xEA5EFE2C (9E7A 5527 9CDC EBF7 BF1B  D772 4F98 E863 EA5E FE2C)
 *
 * Permission to use, copy, modify, and/or distribute this software for any
 * purpose with or without fee is hereby granted, provided that the above
 * copyright notice and this permission notice appear in all copies.
 *
 * THE SOFTWARE IS PROVIDED "AS IS" AND ISC DISCLAIMS ALL WARRANTIES WITH
 * REGARD TO THIS SOFTWARE INCLUDING ALL IMPLIED WARRANTIES OF MERCHANTABILITY
 * AND FITNESS.  IN NO EVENT SHALL ISC BE LIABLE FOR ANY SPECIAL, DIRECT,
 * INDIRECT, OR CONSEQUENTIAL DAMAGES OR ANY DAMAGES WHATSOEVER RESULTING FROM
 * LOSS OF USE, DATA OR PROFITS, WHETHER IN AN ACTION OF CONTRACT, NEGLIGENCE
 * OR OTHER TORTIOUS ACTION, ARISING OUT OF OR IN CONNECTION WITH THE USE OR
 * PERFORMANCE OF THIS SOFTWARE.
 */
/* Modified subset: see PATCHES.md. */
#include <math.h>
#include <string.h>
#include "codec.h"
#undef M_PI
#undef M_E
#define M_PI 3.14159265358979323846f
#define M_E 2.71828182845904523536f
#include "mbelib_const.h"
/* Per-instance xorshift32; the upper 24 bits convert exactly to float. */
static float umvoice_random(uint32_t *rng) {
  uint32_t x=*rng; x^=x<<13; x^=x>>17; x^=x<<5; *rng=x;
  return (float)(x>>8) * 0x1p-24f;
}
static float umvoice_random_phase(uint32_t *rng) {
  return umvoice_random(rng) * (2.0f * M_PI) - M_PI;
}
typedef struct { float c, s, dc, ds; } umvoice_mbe_osc;
static umvoice_mbe_osc osc_make(float phase, float step) {
  umvoice_mbe_osc x = {cosf(phase), sinf(phase), cosf(step), sinf(step)};
  return x;
}
static float osc_next(umvoice_mbe_osc *x) {
  float out = x->c;
  float c = x->c * x->dc - x->s * x->ds;
  x->s = x->s * x->dc + x->c * x->ds;
  x->c = c;
  return out;
}
void
umvoice_mbe_moveMbeParms (umvoice_parms * cur_mp, umvoice_parms * prev_mp)
{

  int l;

  prev_mp->w0 = cur_mp->w0;
  prev_mp->L = cur_mp->L;
  prev_mp->K = cur_mp->K;       // necessary?
  prev_mp->Ml[0] = (float) 0;
  prev_mp->gamma = cur_mp->gamma;
  prev_mp->repeat = cur_mp->repeat;
  for (l = 0; l <= 56; l++)
    {
      prev_mp->Ml[l] = cur_mp->Ml[l];
      prev_mp->Vl[l] = cur_mp->Vl[l];
      prev_mp->log2Ml[l] = cur_mp->log2Ml[l];
      prev_mp->PHIl[l] = cur_mp->PHIl[l];
      prev_mp->PSIl[l] = cur_mp->PSIl[l];
    }
}

void
umvoice_mbe_initMbeParms (umvoice_parms * cur_mp, umvoice_parms * prev_mp, umvoice_parms * prev_mp_enhanced)
{

  int l;

  prev_mp->w0 = 0.09378f;
  prev_mp->L = 30;
  prev_mp->K = 10;
  prev_mp->gamma = (float) 0;
  for (l = 0; l <= 56; l++)
    {
      prev_mp->Ml[l] = (float) 0;
      prev_mp->Vl[l] = 0;
      prev_mp->log2Ml[l] = (float) 0;   // log2 of 1 == 0
      prev_mp->PHIl[l] = (float) 0;
      prev_mp->PSIl[l] = (M_PI / (float) 2);
    }
  prev_mp->repeat = 0;
  umvoice_mbe_moveMbeParms (prev_mp, cur_mp);
  umvoice_mbe_moveMbeParms (prev_mp, prev_mp_enhanced);
}

/* Classify without a floating comparison, so NaNs reach the original powf
 * without an extra exception. Positive normal inputs use hardware square roots;
 * subnormals keep the library path regardless of target flush-to-zero mode. */
static float quarter_power(float x) {
  uint32_t bits;
  memcpy(&bits, &x, sizeof(bits));
  if (bits >= UINT32_C(0x00800000) && bits < UINT32_C(0x7f800000))
    return sqrtf(sqrtf(x));
  return powf(x, 0.25f);
}

void umvoice_enhancement_start(umvoice_enhancement_work *p)
{
  p->Rm0=0; p->Rm1=0; p->phase=0; p->cursor=1;
}

/* Eight complete harmonics per expensive phase. The final two linear
 * reductions have at most56 elements and preserve their original order. */
int umvoice_enhancement_step(umvoice_enhancement_work *p, umvoice_parms *cur_mp)
{
  int L=cur_mp->L;
  if(L<9 || L>56 || p->cursor<1 || p->cursor>L)return 4;
  int end=p->cursor+8;if(end>L+1)end=L+1;
  if(p->phase==0) {
    for(int l=p->cursor;l<end;++l) {
      p->Rm0=p->Rm0+(cur_mp->Ml[l]*cur_mp->Ml[l]);
      p->Rm1=p->Rm1+((cur_mp->Ml[l]*cur_mp->Ml[l])*cosf(cur_mp->w0*(float)l));
    }
    p->cursor=(uint8_t)end;
    if(end==L+1) {p->R2m0=p->Rm0*p->Rm0;p->R2m1=p->Rm1*p->Rm1;p->phase=1;p->cursor=1;}
    return 5;
  }
  if(p->phase==1) {
    float Rm0=p->Rm0,Rm1=p->Rm1,R2m0=p->R2m0,R2m1=p->R2m1;
    for(int l=p->cursor;l<end;++l)if(cur_mp->Ml[l]!=0) {
      float Wl=sqrtf(cur_mp->Ml[l])*quarter_power((((float)0.96f*M_PI*((R2m0+R2m1)-((float)2*Rm0*Rm1*cosf(cur_mp->w0*(float)l))))/(cur_mp->w0*Rm0*(R2m0-R2m1))));
      if((8*l)<=L) {}
      else if(Wl>1.2f)cur_mp->Ml[l]=1.2f*cur_mp->Ml[l];
      else if(Wl<0.5f)cur_mp->Ml[l]=0.5f*cur_mp->Ml[l];
      else cur_mp->Ml[l]=Wl*cur_mp->Ml[l];
    }
    p->cursor=(uint8_t)end;
    if(end==L+1) {p->phase=2;p->cursor=1;}
    return 5;
  }
  if(p->phase==2) {
    float sum=0;
    for(int l=1;l<=L;++l) {float M=cur_mp->Ml[l];if(M<0)M=-M;sum+=(M*M);}
    float gamma=sum==0?(float)1.0f:sqrtf(p->Rm0/sum);
    for(int l=1;l<=L;++l)cur_mp->Ml[l]=gamma*cur_mp->Ml[l];
    return 0;
  }
  return 4;
}

void umvoice_mbe_spectralAmpEnhance(umvoice_parms *cur_mp)
{
  umvoice_enhancement_work p;umvoice_enhancement_start(&p);
  while(umvoice_enhancement_step(&p,cur_mp)==5) {}
}

int
umvoice_mbe_synthesis_begin (float *aout_buf, umvoice_parms * cur_mp, umvoice_parms * prev_mp, uint32_t *rng)
{
  int l, n, maxl;
  float *Ss;
  int numUv;
  float cw0, pw0;
  const int N = 160;

  // count number of unvoiced bands
  numUv = 0;
  for (l = 1; l <= cur_mp->L; l++)
    {
      if (cur_mp->Vl[l] == 0)
        {
          numUv++;
        }
    }

  cw0 = cur_mp->w0;
  pw0 = prev_mp->w0;

  // init aout_buf
  Ss = aout_buf;
  for (n = 0; n < N; n++)
    {
      *Ss = (float) 0;
      Ss++;
    }

  // eq 128 and 129
  if (cur_mp->L > prev_mp->L)
    {
      maxl = cur_mp->L;
      for (l = prev_mp->L + 1; l <= maxl; l++)
        {
          prev_mp->Ml[l] = (float) 0;
          prev_mp->Vl[l] = 1;
        }
    }
  else
    {
      maxl = prev_mp->L;
      for (l = cur_mp->L + 1; l <= maxl; l++)
        {
          cur_mp->Ml[l] = (float) 0;
          cur_mp->Vl[l] = 1;
        }
    }

  // update phil from eq 139,140
  for (l = 1; l <= 56; l++)
    {
      cur_mp->PSIl[l] = prev_mp->PSIl[l] + ((pw0 + cw0) * ((float) (l * N) / (float) 2));
      if (l <= (int) (cur_mp->L / 4))
        {
          cur_mp->PHIl[l] = cur_mp->PSIl[l];
        }
      else
        {
          cur_mp->PHIl[l] = cur_mp->PSIl[l] + ((numUv * umvoice_random_phase(rng)) / cur_mp->L);
        }
    }

  return maxl;
}

/* Complete each harmonic before yielding, so oscillator state stays local.
 * Calls must cover consecutive, non-overlapping ranges in increasing order.
 * PCM and RNG storage must be disjoint from each other and both read-only
 * parameter objects. The bridge passes separate fields of its owned state. */
void
umvoice_mbe_synthesis_range (float *restrict aout_buf, const umvoice_parms *cur_mp, const umvoice_parms *prev_mp, uint32_t *restrict rng, int first, int last)
{
  int i, l, n;
  enum { uvquality = 1 };
  float *Ss, loguvquality;
  float C1, C2, C3, C4;
  float cw0, pw0, cw0l, pw0l;
  float uvsine, uvrand, uvthreshold, uvthresholdf;
  float uvstep, uvoffset;
  float qfactor;
  float rphase[uvquality], rphase2[uvquality];
  umvoice_mbe_osc voiced_old, voiced_new, unvoiced_old[uvquality], unvoiced_new[uvquality];
  const int N = 160;

  uvthresholdf = (float) 2700;
  uvthreshold = ((uvthresholdf * M_PI) / (float) 4000);
  uvsine = (float) 1.3591409f *M_E;
  uvrand = (float) 2.0f;
  // Fixed quality one in both host and ARM builds.
  loguvquality = (float) 1 / M_E;
  uvstep = (float) 1.0f / (float) uvquality;
  qfactor = loguvquality;
  uvoffset = (uvstep * (float) (uvquality - 1)) / (float) 2;
  cw0 = cur_mp->w0;
  pw0 = prev_mp->w0;

  for (l = first; l <= last; l++)
    {
      cw0l = (cw0 * (float) l);
      pw0l = (pw0 * (float) l);
      if ((cur_mp->Vl[l] == 0) && (prev_mp->Vl[l] == 1))
        {
          Ss = aout_buf;
          // init random phase
          for (i = 0; i < uvquality; i++)
            {
              rphase[i] = umvoice_random_phase(rng);
            }
          voiced_old = osc_make(prev_mp->PHIl[l], pw0l);
          for (i=0; i<uvquality; ++i)
            unvoiced_new[i] = osc_make(rphase[i], cw0 * ((float)l + (float)i * uvstep - uvoffset));
          for (n = 0; n < N; n++)
            {
              C1 = 0;
              // eq 131
              C1 = Ws[n + N] * prev_mp->Ml[l] * osc_next(&voiced_old);
              C3 = 0;
              // unvoiced multisine mix
              for (i = 0; i < uvquality; i++)
                {
                  C3 = C3 + osc_next(&unvoiced_new[i]);
                  if (cw0l > uvthreshold)
                    {
                      C3 = C3 + ((cw0l - uvthreshold) * uvrand * umvoice_random(rng));
                    }
                }
              C3 = C3 * uvsine * Ws[n] * cur_mp->Ml[l] * qfactor;
              *Ss = *Ss + C1 + C3;
              Ss++;
            }
        }
      else if ((cur_mp->Vl[l] == 1) && (prev_mp->Vl[l] == 0))
        {
          Ss = aout_buf;
          // init random phase
          for (i = 0; i < uvquality; i++)
            {
              rphase[i] = umvoice_random_phase(rng);
            }
          voiced_new = osc_make(cw0l * (float)(-N) + cur_mp->PHIl[l], cw0l);
          for (i=0; i<uvquality; ++i)
            unvoiced_old[i] = osc_make(rphase[i], pw0 * ((float)l + (float)i * uvstep - uvoffset));
          for (n = 0; n < N; n++)
            {
              C1 = 0;
              // eq 132
              C1 = Ws[n] * cur_mp->Ml[l] * osc_next(&voiced_new);
              C3 = 0;
              // unvoiced multisine mix
              for (i = 0; i < uvquality; i++)
                {
                  C3 = C3 + osc_next(&unvoiced_old[i]);
                  if (pw0l > uvthreshold)
                    {
                      C3 = C3 + ((pw0l - uvthreshold) * uvrand * umvoice_random(rng));
                    }
                }
              C3 = C3 * uvsine * Ws[n + N] * prev_mp->Ml[l] * qfactor;
              *Ss = *Ss + C1 + C3;
              Ss++;
            }
        }
//      else if (((cur_mp->Vl[l] == 1) || (prev_mp->Vl[l] == 1)) && ((l >= 8) || (fabsf (cw0 - pw0) >= ((float) 0.1f * cw0))))
      else if ((cur_mp->Vl[l] == 1) || (prev_mp->Vl[l] == 1))
        {
          Ss = aout_buf;
          voiced_old = osc_make(prev_mp->PHIl[l], pw0l);
          voiced_new = osc_make(cw0l * (float)(-N) + cur_mp->PHIl[l], cw0l);
          for (n = 0; n < N; n++)
            {
              C1 = 0;
              // eq 133-1
              C1 = Ws[n + N] * prev_mp->Ml[l] * osc_next(&voiced_old);
              C2 = 0;
              // eq 133-2
              C2 = Ws[n] * cur_mp->Ml[l] * osc_next(&voiced_new);
              *Ss = *Ss + C1 + C2;
              Ss++;
            }
        }
/*
      // expensive and unnecessary?
      else if ((cur_mp->Vl[l] == 1) || (prev_mp->Vl[l] == 1))
        {
          Ss = aout_buf;
          // eq 137
          deltaphil = cur_mp->PHIl[l] - prev_mp->PHIl[l] - (((pw0 + cw0) * (float) (l * N)) / (float) 2);
          // eq 138
          deltawl = ((float) 1 / (float) N) * (deltaphil - ((float) 2 * M_PI * (int) ((deltaphil + M_PI) / (M_PI * (float) 2))));
          for (n = 0; n < N; n++)
            {
              // eq 136
              thetaln = prev_mp->PHIl[l] + ((pw0l + deltawl) * (float) n) + (((cw0 - pw0) * ((float) (l * n * n)) / (float) (2 * N)));
              // eq 135
              aln = prev_mp->Ml[l] + (((float) n / (float) N) * (cur_mp->Ml[l] - prev_mp->Ml[l]));
              // eq 134
              *Ss = *Ss + (aln * cosf (thetaln));
              Ss++;
            }
        }
*/
      else
        {
          Ss = aout_buf;
          // init random phase
          for (i = 0; i < uvquality; i++)
            {
              rphase[i] = umvoice_random_phase(rng);
            }
          // init random phase
          for (i = 0; i < uvquality; i++)
            {
              rphase2[i] = umvoice_random_phase(rng);
            }
          for (i=0; i<uvquality; ++i) {
            unvoiced_old[i] = osc_make(rphase[i], pw0 * ((float)l + (float)i * uvstep - uvoffset));
            unvoiced_new[i] = osc_make(rphase2[i], cw0 * ((float)l + (float)i * uvstep - uvoffset));
          }
          for (n = 0; n < N; n++)
            {
              C3 = 0;
              // unvoiced multisine mix
              for (i = 0; i < uvquality; i++)
                {
                  C3 = C3 + osc_next(&unvoiced_old[i]);
                  if (pw0l > uvthreshold)
                    {
                      C3 = C3 + ((pw0l - uvthreshold) * uvrand * umvoice_random(rng));
                    }
                }
              C3 = C3 * uvsine * Ws[n + N] * prev_mp->Ml[l] * qfactor;
              C4 = 0;
              // unvoiced multisine mix
              for (i = 0; i < uvquality; i++)
                {
                  C4 = C4 + osc_next(&unvoiced_new[i]);
                  if (cw0l > uvthreshold)
                    {
                      C4 = C4 + ((cw0l - uvthreshold) * uvrand * umvoice_random(rng));
                    }
                }
              C4 = C4 * uvsine * Ws[n] * cur_mp->Ml[l] * qfactor;
              *Ss = *Ss + C3 + C4;
              Ss++;
            }
        }
    }
}

void
umvoice_mbe_synthesizeSpeechf (float *aout_buf, umvoice_parms * cur_mp, umvoice_parms * prev_mp, uint32_t *rng)
{
  int last = umvoice_mbe_synthesis_begin(aout_buf, cur_mp, prev_mp, rng);
  umvoice_mbe_synthesis_range(aout_buf, cur_mp, prev_mp, rng, 1, last);
}
