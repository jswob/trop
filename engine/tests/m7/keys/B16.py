from _h import *
from collections import defaultdict
def step(dist,cut_,first=None):
    """state: (kind,k,savings,ever below). W working, N second notice month next, U k months already without work, J new job"""
    out=defaultdict(F)
    for (s,k,b,neg),p in dist.items():
        if s=="W": nx=[(F(39,40),"W",0,3100),(F(1,40),"N",0,3100)] if first is None else [(F(1),"N",0,3100)]
        elif s=="N": nx=[(F(1),"U",0,3100)]
        elif s=="U":
            pay=1860 if k<6 else 700
            nx=[(F(1),"U",1,pay)] if k==0 else [(F(1,5),"J",0,2790),(F(4,5),"U",k+1,pay)]
        else: nx=[(F(1),"J",0,2790)]
        sp=3700 if cut_ and b<5000 else 4250
        for q_,s2,k2,pay in nx:
            b2=b+pay+1450-sp; out[(s2,k2,b2,neg or b2<0)]+=p*q_
    return out
def run(d,n,c=True): 
    for _ in range(n): d=step(d,c)
    assert sum(d.values())==1; return d
E_=lambda d:sum(p*k[2] for k,p in d.items()); NEG=lambda d:sum(p for k,p in d.items() if k[3]); pc=lambda p:m(p*100,4)+" %"
S={("W",0,9000,False):F(1)}
head("B16","if Petra loses her job","hard")
a=run(S,12); b=run(a,12)
W=lambda d:sum(p for k,p in d.items() if k[0]=="W")
print(f"1. (39/40)^12 = **{pc(W(a))}**, (39/40)^24 = **{pc(W(b))}**.")
print(f"2. **{m(E_(a))}** and **{m(E_(b))}** (without notice 12,600 and 16,200).")
print(f"3. **{pc(NEG(b))}**."); print(f"4. **{pc(sum(p for k,p in b.items() if k[2]>=12000))}**.")
c=run(S,24,False); print(f"5. **{pc(NEG(c))}**, expected savings **{m(E_(c))}**.")
sv=9000+13*300-6000
d=step({("W",0,sv,False):F(1)},True,first=True); e=run(d,10)
print(f"6. Savings that day {m(sv)}; February and March paid, without work from April. Expected **{m(E_(e))}**, chance **{pc(NEG(e))}**.")
# through June without work: Feb,Mar notice; Apr,May,Jun without work; July not found
x=dict(d)
def only(dd,k): z={s:p for s,p in dd.items() if s[0]=="U" and s[1]==k}; t=sum(z.values()); return {s:p/t for s,p in z.items()}
x=run(x,1)
for k in(1,2,3,4): x=only(step(x,True),k)
(st,)=x; f=run(x,5)
print(f"7. July is the fourth month without work and is lived through ({m(st[2])} at its end); then five open months: **{pc(NEG(f))}**.")
tail(False)
