#include <stdio.h>
static int f32(int q,float P,int D){volatile float a=(float)q*P; a=a*3.f; a=a/(float)D; return (int)a;}
static int f64(int q,float P,int D){volatile double a=(double)q*P; a=a*3.0; a=a/(double)D; return (int)a;}
static int f80(int q,float P,int D){volatile long double a=(long double)q*P; a=a*3.0L; a=a/(long double)D; return (int)a;}
int main(){
  long dr=0, m53_64=0, any=0, pcts=0;
  for(int pct=1;pct<=1000;pct++){
    volatile float a=(float)pct/100.0f; volatile float b=(float)((long double)pct/100.0L); volatile float c=(float)((double)pct/100.0);
    if(a!=b||a!=c) dr++;
    int hit=0;
    for(int D=3;D<=11;D++) for(int q=1;q<=2000;q++){
      int x=f32(q,a,D),y=f64(q,a,D),z=f80(q,a,D);
      if(y!=z) m53_64++;
      if(x!=z){any++;hit=1;}
    }
    pcts+=hit;
  }
  /* sign of every difference */
  long lower=0,higher=0;
  for(int pct=1;pct<=1000;pct++){float P=(float)pct/100.0f; for(int D=3;D<=11;D++) for(int q=1;q<=2000;q++){int x=f32(q,P,D),z=f80(q,P,D); if(z<x)lower++; else if(z>x)higher++;}}
  printf("P double-rounding mismatches=%ld  pc53!=pc64=%ld  f32!=x87 cases=%ld over %ld pct values  x87 lower=%ld higher=%ld\n",dr,m53_64,any,pcts,lower,higher);
  int d1=0; for(int pct=1;pct<=1000;pct++){ if(pct%100==0||pct==50||pct==25||pct==75) continue; } 
  for(int pct=100;pct<=1000;pct+=100){float P=(float)pct/100.0f; int h=0; for(int D=3;D<=11;D++) for(int q=1;q<=2000;q++) if(f32(q,P,D)!=f80(q,P,D)) h++; printf("pct=%d diffs=%d\n",pct,h);}
}
