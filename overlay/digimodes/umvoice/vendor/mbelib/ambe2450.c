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
#include "codec.h"
#undef M_PI
#undef M_E
#define M_PI 3.14159265358979323846f
#define M_E 2.71828182845904523536f
#undef M_SQRT2
#define M_SQRT2 1.41421356237309504880f
#include "ambe3600x2450_const.h"
/* Start performs no trigonometric or exponential loops. */
int umvoice_parameters_start(umvoice_parameter_work *p, const char *ambe_d,
                            umvoice_parms *cur_mp, umvoice_parms *prev_mp)
{
  int b0,b1,b2,b3,b4,L,l,jl,L9,silence;
  float f0,deltaGamma;
  silence = 0;


  // copy repeat from prev_mp
  cur_mp->repeat = prev_mp->repeat;

  // decode fundamental frequency w0 from b0
  b0 = 0;
  b0 |= ambe_d[0]<<6;
  b0 |= ambe_d[1]<<5;
  b0 |= ambe_d[2]<<4;
  b0 |= ambe_d[3]<<3;
  b0 |= ambe_d[37]<<2;
  b0 |= ambe_d[38]<<1;
  b0 |= ambe_d[39];
  if ((b0 >= 120) && (b0 <= 123)) // if w0 bits are 1111000, 1111001, 1111010 or 1111011, frame is erasure
    {
      return (2);
    }
  else if ((b0 == 124) || (b0 == 125)) // if w0 bits are 1111100 or 1111101, frame is silence
    {
      silence = 1;
      cur_mp->w0 = ((float) 2 * M_PI) / (float) 32;
      f0 = (float) 1 / (float) 32;
      L = 14;
      cur_mp->L = 14;
      for (l = 1; l <= L; l++)
        {
          cur_mp->Vl[l] = 0;
        }
    }
  else if ((b0 == 126) || (b0 == 127)) // if w0 bits are 1111110 or 1111111, frame is tone
    {
      return (3);
    }

  if (silence == 0)
    {
      // w0 from specification document
      f0 = AmbeW0table[b0];
      cur_mp->w0 = f0 * (float) 2 *M_PI;
      // w0 from patent filings
      //f0 = powf (2, ((float) b0 + (float) 195.626f) / -(float) 45.368f);
      //cur_mp->w0 = f0 * (float) 2 *M_PI;
    }

  p->unvc = (float) 0.2046f / sqrtf (cur_mp->w0);
  //p->unvc = (float) 1;
  //p->unvc = (float) 0.2046f / sqrtf (f0);

  // decode L
  if (silence == 0)
    {
      // L from specification document
      // lookup L in tabl3
      L = AmbeLtable[b0];
      // L formula from patent filings
      //L=(int)((float)0.4627f / f0);
      cur_mp->L = L;
    }
  L9 = L - 9;

  // decode V/UV parameters
  // load b1 from ambe_d
  b1 = 0;
  b1 |= ambe_d[4]<<4;
  b1 |= ambe_d[5]<<3;
  b1 |= ambe_d[6]<<2;
  b1 |= ambe_d[7]<<1;
  b1 |= ambe_d[35];

  for (l = 1; l <= L; l++)
    {
      // jl from specification document
      jl = (int) ((float) l * (float) 16.0f * f0);
      // jl from patent filings?
      //jl = (int)(((float)l * (float)16.0f * f0) + 0.25f);

      if (silence == 0)
        {
          cur_mp->Vl[l] = AmbeVuv[b1][jl];
        }
    }

  // decode gain vector
  // load b2 from ambe_d
  b2 = 0;
  b2 |= ambe_d[8]<<4;
  b2 |= ambe_d[9]<<3;
  b2 |= ambe_d[10]<<2;
  b2 |= ambe_d[11]<<1;
  b2 |= ambe_d[36];

  deltaGamma = AmbeDg[b2];
  cur_mp->gamma = deltaGamma + ((float) 0.5f * prev_mp->gamma);


  // decode PRBA vectors
  p->scratch.early.Gm[1] = 0;

  // load b3 from ambe_d
  b3 = 0;
  b3 |= ambe_d[12]<<8;
  b3 |= ambe_d[13]<<7;
  b3 |= ambe_d[14]<<6;
  b3 |= ambe_d[15]<<5;
  b3 |= ambe_d[16]<<4;
  b3 |= ambe_d[17]<<3;
  b3 |= ambe_d[18]<<2;
  b3 |= ambe_d[19]<<1;
  b3 |= ambe_d[40];
  p->scratch.early.Gm[2] = AmbePRBA24[b3][0];
  p->scratch.early.Gm[3] = AmbePRBA24[b3][1];
  p->scratch.early.Gm[4] = AmbePRBA24[b3][2];

  // load b4 from ambe_d
  b4 = 0;
  b4 |= ambe_d[20]<<6;
  b4 |= ambe_d[21]<<5;
  b4 |= ambe_d[22]<<4;
  b4 |= ambe_d[23]<<3;
  b4 |= ambe_d[41]<<2;
  b4 |= ambe_d[42]<<1;
  b4 |= ambe_d[43];
  p->scratch.early.Gm[5] = AmbePRBA58[b4][0];
  p->scratch.early.Gm[6] = AmbePRBA58[b4][1];
  p->scratch.early.Gm[7] = AmbePRBA58[b4][2];
  p->scratch.early.Gm[8] = AmbePRBA58[b4][3];



  (void)L9;
  p->scratch.early.hoc[0]=(ambe_d[24]<<4)|(ambe_d[25]<<3)|(ambe_d[26]<<2)|(ambe_d[27]<<1)|ambe_d[44];
  p->scratch.early.hoc[1]=(ambe_d[28]<<3)|(ambe_d[29]<<2)|(ambe_d[30]<<1)|ambe_d[45];
  p->scratch.early.hoc[2]=(ambe_d[31]<<3)|(ambe_d[32]<<2)|(ambe_d[33]<<1)|ambe_d[46];
  p->scratch.early.hoc[3]=(ambe_d[34]<<2)|(ambe_d[47]<<1)|ambe_d[48];
  for (int i=0;i<4;++i) p->Ji[i]=(uint8_t)AmbeLmprbl[L][i];
  p->phase=0; p->cursor=1; p->block=0; p->within=1;
  return 0;
}

/* Each call performs two Ri rows, eight IDCT outputs, the bounded linear
 * interpolation reduction, or eight amplitude exponentials. Reductions retain
 * their original order; yields occur only between complete output elements. */
int umvoice_parameters_step(umvoice_parameter_work *p, umvoice_parms *cur_mp,
                           umvoice_parms *prev_mp)
{
  int L=cur_mp->L;
  if (L<9 || L>56) return 4;
  if (p->phase==0) {
    if (p->cursor<1 || p->cursor>8) return 4;
    int end=p->cursor+2; if(end>9)end=9;
    for(int i=p->cursor;i<end;++i) {
      float sum=0;
      for(int m=1;m<=8;++m) {
        int am=m==1?1:2;
        sum=sum+((float)am*p->scratch.early.Gm[m]*(m==1?1.0f:cosf((M_PI*(float)(m-1)*((float)i-(float)0.5f))/(float)8)));
      }
      p->scratch.early.Ri[i]=sum;
    }
    p->cursor=(uint8_t)end;
    if(end<9)return 5;
    float rconst=((float)1/((float)2*M_SQRT2));
    for(int i=0;i<4;++i) {
      p->Cik[i][0]=(float)0.5f*(p->scratch.early.Ri[2*i+1]+p->scratch.early.Ri[2*i+2]);
      p->Cik[i][1]=rconst*(p->scratch.early.Ri[2*i+1]-p->scratch.early.Ri[2*i+2]);
      int row=p->scratch.early.hoc[i];
      const float *values=i==0?AmbeHOCb5[row]:i==1?AmbeHOCb6[row]:i==2?AmbeHOCb7[row]:AmbeHOCb8[row];
      for(int k=3;k<=6;++k)p->Cik[i][k-1]=values[k-3];
    }
    p->phase=1; p->cursor=0;
    return 5;
  }
  if (p->phase==1) {
    if(p->cursor>=L || p->block>=4)return 4;
    int end=p->cursor+8; if(end>L)end=L;
    while(p->cursor<end) {
      int i=p->block,j=p->within,ji=p->Ji[i];
      if(ji<2 || ji>17 || j<1 || j>ji)return 4;
      float sum=0;
      for(int k=1;k<=ji && k<=6;++k) {
        int ak=k==1?1:2;
        sum=sum+((float)ak*p->Cik[i][k-1]*(k==1?1.0f:cosf((M_PI*(float)(k-1)*((float)j-(float)0.5f))/(float)ji)));
      }
      p->Tl[p->cursor++]=sum;
      if(j==ji) { ++p->block; p->within=1; } else ++p->within;
    }
    if(end==L)p->phase=2;
    return 5;
  }
  if(p->phase==2) {
    /* The early scratch values are dead before interpolation activates its
     * alternative union member. Store the original rounded delta and index. */
    if(L>prev_mp->L)for(int l=prev_mp->L+1;l<=L;++l) {
      prev_mp->Ml[l]=prev_mp->Ml[prev_mp->L];
      prev_mp->log2Ml[l]=prev_mp->log2Ml[prev_mp->L];
    }
    prev_mp->log2Ml[0]=prev_mp->log2Ml[1]; prev_mp->Ml[0]=prev_mp->Ml[1];
    float Sum43=0;
    for(int l=1;l<=L;++l) {
      float flokl=((float)prev_mp->L/(float)L)*(float)l;
      int index=(int)flokl; float delta=flokl-(float)index;
      p->scratch.interp.index[l-1]=(uint8_t)index;
      p->scratch.interp.delta[l-1]=delta;
      Sum43=Sum43+((((float)1-delta)*prev_mp->log2Ml[index])+(delta*prev_mp->log2Ml[index<56?index+1:56]));
    }
    p->Sum43=(((float)0.65f/(float)L)*Sum43);
    float Sum42=0;
    for(int l=1;l<=L;++l)Sum42+=p->Tl[l-1];
    Sum42=Sum42/(float)L;
    p->BigGamma=cur_mp->gamma-((float)0.5f*(logf((float)L)/logf((float)2)))-Sum42;
    p->phase=3; p->cursor=1;
    return 5;
  }
  if(p->phase==3) {
    if(p->cursor<1 || p->cursor>L)return 4;
    int end=p->cursor+8;if(end>L+1)end=L+1;
    for(int l=p->cursor;l<end;++l) {
      int index=p->scratch.interp.index[l-1];float delta=p->scratch.interp.delta[l-1];
      float c1=((float)0.65f*((float)1-delta)*prev_mp->log2Ml[index]);
      float c2=((float)0.65f*delta*prev_mp->log2Ml[index<56?index+1:56]);
      cur_mp->log2Ml[l]=p->Tl[l-1]+c1+c2-p->Sum43+p->BigGamma;
      if(cur_mp->Vl[l]==1)cur_mp->Ml[l]=expf((float)0.693f*cur_mp->log2Ml[l]);
      else cur_mp->Ml[l]=p->unvc*expf((float)0.693f*cur_mp->log2Ml[l]);
    }
    p->cursor=(uint8_t)end;
    return end==L+1?0:5;
  }
  return 4;
}

int umvoice_mbe_decodeAmbe2450Parms(char *bits, umvoice_parms *cur, umvoice_parms *prev)
{
  umvoice_parameter_work p;
  int status=umvoice_parameters_start(&p,bits,cur,prev);
  if(status)return status;
  do {status=umvoice_parameters_step(&p,cur,prev);} while(status==5);
  return status;
}
