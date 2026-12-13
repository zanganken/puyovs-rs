#include <stdio.h>
#include <stdint.h>
int main(){
  const double c = 1.0/4294967295.0; const uint64_t M=4294967295ULL; long bad64=0,bad80=0,checked=0;
  for(int n=1;n<=64;n++) for(long k=0;k<=n;k++){
    long double centre=(long double)k*M/n;
    for(long y=(long)centre-50; y<=(long)centre+50; y++){
      if(y<0||y>(long)M) continue; checked++;
      volatile double r64=(double)y*c; volatile double t64=(double)n*r64; long a=(long)t64;
      volatile long double r80=(long double)y*(long double)c; volatile long double t80=(long double)n*r80; long b=(long)t80;
      uint64_t prod=(uint64_t)y*n; long fl=prod/M; long x87rule = fl - ((prod%M==0 && y>0)?1:0);
      if(a!=fl){ bad64++; printf("f64 off: n=%d y=%ld f64=%ld floor=%ld\n",n,y,a,fl);} if(b!=x87rule) bad80++;
    }
  }
  printf("checked=%ld  f64!=exact_floor:%ld  x87(pc64)!=floor-minus-1-on-exact:%ld\n",checked,bad64,bad80);
}
