from _h import *
from itertools import product
MV=[(F(112,100),F(30,100)),(F(1),F(45,100)),(F(92,100),F(25,100))]; USE=[3000,1400,600,2500]
def path(ix,fix=True):
    pr=[F(32,100)]
    for i in ix: pr.append(q(pr[-1]*MV[i][0],4))
    left=0; cost=[]; signed=None
    for t,p in enumerate(pr):
        fee=0
        if fix and not left and p>F(38,100):
            left=4; fp=q(p*F(97,100),4); fee=45; signed=t if signed is None else signed
        pay=fp if left else p; left=max(0,left-1)
        u=F(USE[t%4]); u=u*F(9,10) if pay>F(36,100) else u
        cost.append(q(u*pay)+fee)
    return pr,cost,signed
A=[]
for ix in product(range(3),repeat=7):
    p=F(1)
    for i in ix: p*=MV[i][1]
    a=path(ix); b=path(ix,False); A.append((p,ix,a,sum(b[1])))
assert sum(x[0] for x in A)==1
pc=lambda p:m(p*100,4)+" %"; P=lambda f:sum(x[0] for x in A if f(x)); tot=lambda x:sum(x[2][1])
head("B17","a price that moves and a rule that answers","nasty")
hi=max(x[2][0][3] for x in A); print(f"1. **{m(hi,4)}** (0.3584, 0.4014, 0.4496), chance **{pc(P(lambda x:x[2][0][3]==hi))}**.")
e1=sum(x[0]*sum(x[2][1][:4]) for x in A); e2=sum(x[0]*sum(x[2][1][4:]) for x in A)
print(f"2. **{m(e1)}** and **{m(e2)}** (together {m(e1+e2)}).")
print(f"3. **{pc(P(lambda x:x[2][2] is not None and x[2][2]<4))}** and **{pc(P(lambda x:x[2][2] is not None))}**.")
print(f"4. **{pc(P(lambda x:tot(x)>5500))}**.")
c=F(0)
for t in sorted({tot(x) for x in A}):
    c=P(lambda x:tot(x)<=t)
    if c>=F(9,10): break
print(f"5. **{m(t)}** (not exceeded with {pc(c)}).")
eb=sum(x[0]*x[3] for x in A)
print(f"6. Expected **{m(eb)}** ({m(abs(eb-e1-e2))} {'more' if eb>e1+e2 else 'less'} than with both rules). With both rules lower in **{pc(P(lambda x:tot(x)<x[3]))}**, higher in **{pc(P(lambda x:tot(x)>x[3]))}**, the same otherwise.")
s=[x for x in A if x[1][:2]==(0,0)]; w=sum(x[0] for x in s)
print(f"7. The price is 0.4014, so they fix on that day at {m(q(F('0.4014')*F('0.97'),4),4)} up to the second quarter of 2033. Paid before: {m(sum(s[0][2][1][:2]))}. Expected total **{m(sum(x[0]*tot(x) for x in s)/w)}**.")
tail(False)
