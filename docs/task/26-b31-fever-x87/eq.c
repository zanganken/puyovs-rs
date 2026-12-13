#include <stdio.h>
#include <stdlib.h>
/* m_eq = trunc(q * P * 3 / D), P = (float)pct/100.0f, as Build 31 evaluates it */
static int f32(int q,float P,int D){volatile float a=(float)q*P; a=a*3.f; a=a/(float)D; return (int)a;}
static int f64(int q,float P,int D){volatile double a=(double)q*P; a=a*3.0; a=a/(double)D; return (int)a;}
static int f80(int q,float P,int D){volatile long double a=(long double)q*P; a=a*3.0L; a=a/(long double)D; return (int)a;}
int main(int argc,char**argv){
  int qmax=atoi(argv[1]), pmin=atoi(argv[2]), pmax=atoi(argv[3]);
  for(int pct=pmin;pct<=pmax;pct++){
    float P=(float)pct/100.0f;
    long n=0,d64=0,d80=0; int ex_q=-1,ex_D=-1;
    for(int D=3;D<=11;D++) for(int q=1;q<=qmax;q++){
      int a=f32(q,P,D), b=f64(q,P,D), c=f80(q,P,D); n++;
      if(a!=b) d64++;
      if(a!=c){ d80++; if(ex_q<0){ex_q=q;ex_D=D;} }
    }
    if(d64||d80) printf("pct=%d cases=%ld diff_pc53=%ld diff_pc64=%ld first_pc64(q=%d,D=%d)\n",pct,n,d64,d80,ex_q,ex_D);
  }
}
