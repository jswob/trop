from _h import *
from itertools import product
RT=[(F(-15,100),F(2,10)),(F(5,100),F(5,10)),(F(18,100),F(3,10))]
def loan(L,r):
    L=F(L)
    for _ in range(5): L=L+q(L*r)-9000
    assert L>0; return L
def debt(x,t):
    x=F(x)
    for _ in range(4-t): x+=q(x*F(9,100))
    return x
def cases(r,pre=()):
    lA,lB=loan(40200,r),loan(60000,r); out=[]
    for ix in product(range(3),repeat=5):
        if ix[:len(pre)]!=pre: continue
        pr=F(1)
        for i in ix[len(pre):]: pr*=RT[i][1]
        for e in [None]+list(range(len(pre),5)):
            n=5-len(pre)
            pe=F(92,100)**n if e is None else F(92,100)**(e-len(pre))*F(8,100)
            f=F(20000); tk=F(0); b=F(0)
            for t,i in enumerate(ix):
                f+=q(f*RT[i][0])
                if e==t: tk=min(f,F(12000)); f-=tk; b=debt(12000-tk,t)
            tx=q(F(2,10)*max(F(0),f+tk-20000))
            out.append((pr*pe,e,-lA-(debt(12000,e) if e is not None else 0),f-tx-lB-b))
    assert sum(o[0] for o in out)==1; return out
pc=lambda p:m(p*100,4)+" %"; P=lambda C,f:sum(c[0] for c in C if f(c)); X=lambda C,f:sum(c[0]*f(c) for c in C)
head("B18","pay off the loan or invest","hard")
C=cases(F(5,100)); r=F(5,100)
print(f"1. The loan left is {m(loan(40200,r))}: position **{m(-loan(40200,r))}**. (In plan B {m(loan(60000,r))} is left.)")
print(f"2. A **{m(X(C,lambda c:c[2]))}**, B **{m(X(C,lambda c:c[3]))}** (B less A {m(X(C,lambda c:c[3]-c[2]))}).")
print(f"3. **{pc(P(C,lambda c:c[3]>c[2]))}**."); print(f"4. **{pc(P(C,lambda c:c[2]-c[3]>5000))}**.")
e=P(C,lambda c:c[1] is not None); print(f"5. An emergency has chance {pc(e)}; then B is better with **{pc(P(C,lambda c:c[1] is not None and c[3]>c[2])/e)}**.")
G=cases(F(65,1000)); print(f"6. **{m(X(G,lambda c:c[3]-c[2]))}**, **{pc(P(G,lambda c:c[3]>c[2]))}**.")
H=cases(r,(0,1)); print(f"7. The fund stands at 17,850.00. **{pc(P(H,lambda c:c[3]>c[2]))}**, **{m(X(H,lambda c:c[3]-c[2]))}**.")
tail(False)
