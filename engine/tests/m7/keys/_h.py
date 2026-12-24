"""Shared helpers: exact numbers only."""
from fractions import Fraction as F
import math
def q(x, n=2):
    """round half away from zero to n decimals, exact"""
    x = F(x); s = 10**n
    v = math.floor(abs(x)*s + F(1,2))
    return F(v if x >= 0 else -v, s)
def cut(x, n=2):
    x = F(x); s = 10**n
    v = math.floor(abs(x)*s)
    return F(v if x >= 0 else -v, s)
def up(x, n=2):
    s = 10**n
    return F(math.ceil(F(x)*s), s)
def m(x, n=2):
    x = q(x, n); neg = x < 0; x = abs(x)
    i = int(x * 10**n)
    s = f"{i:0{n+1}d}"
    a, b = (s[:-n], s[-n:]) if n else (s, "")
    return ("-" if neg else "") + f"{int(a):,}" + ("." + b if n else "")
def head(code, title, level):
    print(f"# {code} key: {title}\n\nLevel: **{level}**. Computed by `{code}.py`.\n")
def tail(meets, why=""):
    print(f"\nDoes an answer depend on a planned payment meeting a real one: **{'yes' if meets else 'no'}**{'. ' + why if why else '.'}")
