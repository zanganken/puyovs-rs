#include <stdio.h>
#include <stdint.h>
/* getRandom: (int)(n * genrand_real1()), genrand_real1 = y * (1.0/4294967295.0) */
int main(){
  const double c = 1.0/4294967295.0;
  long diff=0;
  for(int n=1;n<=64;n++) for(long k=0;k<=n;k++){
    long double centre = (long double)k*4294967295.0L/n;
    for(long y=(long)centre-4; y<=(long)centre+4; y++){
      if(y<0||y>4294967295L) continue;
      volatile double r64=(double)y*c; volatile double t64=(double)n*r64; int a=(int)t64;
      volatile long double r80=(long double)y*(long double)c; volatile long double t80=(long double)n*r80; int b=(int)t80;
      volatile double r80s=(double)r80; volatile long double t80s=(long double)n*(long double)r80s; int d=(int)t80s; /* real1 stored as double, product extended */
      if(a!=b||a!=d){ diff++; if(diff<=10) printf("n=%d y=%ld f64=%d x87=%d x87(stored real1)=%d\n",n,y,a,b,d); }
    }
  }
  printf("total differing (n,y) pairs for n<=64: %ld\n",diff);
}
