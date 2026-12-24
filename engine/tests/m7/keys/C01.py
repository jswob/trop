from _h import *
from itertools import product
FEE=[(2100,F(1,2)),(1100,F(3,10)),(350,F(1,5))]
def go(fees,top=2000,floor=1200):
    c,r=1500,900; empty=False; low=[]
    for x in fees:
        c-=800; l=c<0; c-=400; l|=c<0; c+=x; l|=c<0
        if c>top: r+=c-top; c=top
        elif c<floor: t=min(r,floor-c); r-=t; c+=t
        empty|=r==0; low.append(l or c<0)
    return c,r,empty,low
def over(first=()):
    for v in product(FEE,repeat=5-len(first)):
        p=F(1)
        for x,q_ in v: p*=q_
        yield p,tuple(first)+tuple(x for x,_ in v)
A=[(p,f,go(f),go(f,2000,900)) for p,f in over()]; assert sum(a[0] for a in A)==1
pc=lambda p:m(p*100,4)+" %"; P=lambda f:sum(a[0] for a in A if f(a))
head("C01","five uncertain winter months","hard")
print(f"1. Current account **{m(sum(a[0]*a[2][0] for a in A))}**, reserve **{m(sum(a[0]*a[2][1] for a in A))}**.")
print(f"2. **{pc(P(lambda a:a[2][2]))}**."); print(f"3. **{pc(P(lambda a:any(a[2][3])))}**.")
print(f"4. Below zero **{pc(P(lambda a:any(a[3][3])))}**; the reserve is higher in **{pc(P(lambda a:a[3][1]>a[2][1]))}**.")
B=[(p,go(f)) for p,f in over((350,1100,1100))]; c,r=1500,900
for x in (350,1100,1100):
    c+=x-1200
    if c>2000: r+=c-2000; c=2000
    elif c<1200: t=min(r,1200-c); r-=t; c+=t
print(f"5. That day {m(c)} in the current account and {m(r)} in the reserve. Expected reserve **{m(sum(p*g[1] for p,g in B))}**, chance **{pc(sum(p for p,g in B if any(g[3][3:])))}**.")
tail(False)
