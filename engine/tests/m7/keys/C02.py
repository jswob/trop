from _h import *
from collections import defaultdict
Q=F(1,8)
def run(jar,high,months,stop=200,low=False):
    """adds up the courses that reach the same jar; exact"""
    d={(jar,high,low):F(1)}
    for _ in range(months):
        n=defaultdict(F)
        for (j,h,l),p in d.items():
            j+=75 if h else 45
            for q_,x in((Q,340),(1-Q,0)):
                k=j-x; n[(k,k<0 or (h and k<stop),l or k<0)]+=p*q_
        d=n
    assert sum(d.values())==1; return sum(p for (j,h,l),p in d.items() if l),sum(p for (j,h,l),p in d.items() if j<0)
pc=lambda p:m(p*100,4)+" %"
head("C02","the jar for things that break","nasty")
print(f"1. 36 x 1/8 x 340 = **{m(36*Q*340)}**, exact.")
print(f"2. **{pc(run(260,False,12)[0])}**, exact.")
a=run(260,False,36)[1]; b=run(260,False,36,500)[1]
print(f"3. True value **{pc(a)}**. A course is one of 2^36, so by courses this can only be refused or sampled. Right: an estimate, called one, with a stated error, within four standard errors of the true value (with 1,000 futures one standard error is {m(100*F(math.isqrt(int(a*(1-a)*10**9)),10**6),2)} points).")
print(f"4. True value **{pc(b)}**; judged as question 3.")
j,h=260,False
for t in range(24):
    j+=75 if h else 45; j-=340 if t in(2,9,17) else 0; h=j<0 or (h and j<200)
print(f"5. **{m(j)}** in the jar, putting in {75 if h else 45}. **{pc(run(j,h,12)[0])}**, exact: only twelve months are open.")
tail(False)
