from fractions import Fraction as F
L,B=F(7,10),F(1,10)
def courses(n=6):
    # (chance, tuple of 'n' not let,'o' let,'b' let and broken,'w' workshop)
    out=[(F(1),())]
    for _ in range(n):
        new=[]
        for p,h in out:
            if h and h[-1]=='b': new.append((p,h+('w',)))
            else: new+=[(p*(1-L),h+('n',)),(p*L*(1-B),h+('o',)),(p*L*B,h+('b',))]
        out=new
    return out
C=courses(); assert sum(p for p,_ in C)==1
def till(h,ins=False):
    t=500-(150 if ins else 0); r=[]
    for x in h:
        t+={'n':0,'w':0,'o':620,'b':620-(0 if ins else 900)}[x]; r.append(t)
    return r
mean=lambda f,S=C: sum(p*f(h) for p,h in S)/sum(p for p,_ in S)
print(len(C),'courses')
print(1,float(mean(lambda h:till(h)[-1])))
print(2,float(mean(lambda h:'b' in h)))
print(3,float(mean(lambda h:min(till(h))<0)))
vals=sorted({till(h)[-1] for _,h in C})
q=min(v for v in vals if mean(lambda h:till(h)[-1]<=v)>=F(1,10)); q2=max(v for v in vals if mean(lambda h:till(h)[-1]>=v)>=F(9,10)); print(4,q,q2,float(mean(lambda h:till(h)[-1]>=q)))
print(5,float(mean(lambda h:till(h,True)[-1]>till(h)[-1])),float(mean(lambda h:till(h,True)[-1]-till(h)[-1])))
S=[(p,h) for p,h in C if h[:2]==('o','o')]; print(6,float(mean(lambda h:till(h)[-1],S)))
S=[(p,h) for p,h in C if h[0]=='b']; print(7,float(mean(lambda h:till(h)[-1],S)),float(mean(lambda h:min(till(h))<0,S)))
