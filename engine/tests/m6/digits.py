"""§ M6's property "every transcendental's printed digits are correct, checked against a second method at a higher
precision" (BUILD-ORDER § M6; issue #267). Standard library only.

Writes a seeded corpus of texts, one family of functions each, and proves every line refcore prints for them with
second.py's enclosures. m6/vectors.tsv holds the texts' asks (groups `digits-…`), so the engine is held to bytes a
second method has proven (runner/milestone/m6_digits.rs).

- **digits/<family>.tally**, 100 inputs of random size, step and digits: ask `q` (84, exact arguments) and ask `b` (16,
  one argument ≈: a multiple of `ln(2) to w`, so the bound needs the hull over its interval, L §7.3).
- **digits/<family>_edge.tally**, 20 inputs placed beside a rounding cell's edge on purpose: the argument whose value is
  (k + 1/2) steps, solved for with second.py and cut to 30, 120 or 600 digits, so the true value lies that close to
  the edge, on a side only that many digits show.
- **digits/exact.tally**, the discrete distributions and `uniform`, whose values are rational: exact fractions.
- **real.tsv**, the inputs of `exp`, `ln`, `sqrt`, `pow` and the rates as a table for a kernel called without a text:

      case  fn  x  q  a  b  step  value  exact  lo  hi

  the value is a * fn(x, q) + b (`fn` one of exp, ln, sqrt, pow; `q` is `-` but for pow), rounded to `step` half-even;
  `exact` is 1 where it is the value itself; lo / 2^256 <= a * fn(x, q) + b <= hi / 2^256 is second.py's enclosure.
  Its rows `ln/tail1` to `ln/tail4` are in no text: they are chosen for the kernel's own series (LN_TAIL).

A line refcore gets wrong is never changed: its vector is held "for #268" (a distribution function's or
`crps`'s ≈ argument, item 1), and the text's answer, refcore's output with the proven figures in its place, goes to
spec.tsv (`--spec`).

    python3 -I -B engine/tests/m6/digits.py            -> writes the texts and real.tsv from the seed (about a minute)
    python3 -I -B engine/tests/m6/digits.py --prove    -> proves the stored output (vectors.refcore, spec.vectors) line
                                                          by line; exit 1 on a line that isn't proven or is wrong
    python3 -I -B engine/tests/m6/digits.py --check    -> both: the files are what the seed gives, and --prove
    python3 -I -B engine/tests/m6/digits.py --spec     -> prints spec.tsv's rows for the held asks
"""
import functools
import importlib.util
import math
import os
import random
import re
import sys
from concurrent.futures import ProcessPoolExecutor
from fractions import Fraction as F

HERE = os.path.dirname(os.path.abspath(__file__))


def load(name):
    spec = importlib.util.spec_from_file_location('m6_' + name, os.path.join(HERE, name + '.py'))
    m = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(m)
    return m


S = load('second')
SEED = 20261222
# ln's arguments (k + 1) / (k - 1), k^3 just past 2^32 or 2^64: at that scale atanh(1/k) needs one term, and what it
# leaves out is up to a third of a unit, which only the series' tail bound covers (G1's review, non-blocking 7)
LN_TAIL = [(F(1719, 1717), F(1, 10 ** 6)), (F(865, 864), F(1, 10 ** 6)), (F(1322023, 1322022), F(1, 10 ** 12)),
           (F(2644285, 2644283), F(1, 10 ** 12))]
OUT = os.path.join(HERE, 'digits')
REL = 'engine/tests/m6/digits/'
RANDOM, WIDE, EDGE = 84, 16, 20
TOP = 1 << 14                       # bits: far more than any line here needs; past it a line is reported, not guessed


class Undecided(Exception):
    pass


# -- the families ------------------------------------------------------------------------------------------------------

class Family:
    """One function. `args`: name -> the input's type; `call`: the expression over them; `true(v, W)`: the value at the
    exact arguments v, enclosed; `draw(r)`: random arguments; `var`: the argument an edge is solved in, `span(v)` its
    range; `wide`: the argument that is ≈ in ask b; `peaks(v, name)`: where the function turns, as rationals; `alg(v)`:
    (x, q, a, b) when the value is a x^q + b, decided in whole numbers."""

    def __init__(self, name, args, call, true, draw, var, span, wide=None, peaks=None, alg=None, orient=False,
                 unit='', digits=(30, 120, 600)):
        self.name, self.args, self.call, self.true, self.draw = name, args, call, true, draw
        self.var, self.span, self.wide = var, span, wide or var
        self.peaks, self.alg, self.orient, self.unit = peaks or (lambda v, n: []), alg, orient, unit
        self.digits = digits


def dec(r, lo, hi, places):
    """A random decimal in [lo, hi] with `places` digits after the point."""
    return F(r.randint(math.ceil(lo * 10 ** places), math.floor(hi * 10 ** places)), 10 ** places)


def alg_true(alg):
    def true(v, W):
        x, q, a, b = alg(v)
        V = W + 8 + max(0, F(abs(a)).numerator.bit_length() - F(a).denominator.bit_length() + 1)
        return S.narrow(S.add(S.mul(S.iv(a, V), S.power(x, q, V), V), S.iv(b, V)), V, W)
    return true


def at(f, *names):
    return lambda v, W: f(*[v[n] for n in names], W)


def normal_z(v, x):
    return (v[x] - v['m']) / v['s']


def lognormal(v, W, density):
    V = W + 16 + max(0, int(-math.log2(float(v['s'] * v['x']))) + 1)
    lx = S.ln(v['x'], V + 8)
    ends = [(S.lower(lx, V + 8) - v['m']) / v['s'], (S.upper(lx, V + 8) - v['m']) / v['s']]
    if not density:
        return S.narrow((S.Phi(ends[0], V)[0], S.Phi(ends[1], V)[1]), V, W)
    d = [S.phi(e, V) for e in ends]
    if ends[0] < 0 < ends[1]:
        raise Undecided
    hull = min(d[0][0], d[1][0]), max(d[0][1], d[1][1])
    return S.narrow(S.div(hull, S.iv(v['s'] * v['x'], V), V), V, W)


def scaled(c, f):
    """c * f(W') with room for c."""
    def true(v, W):
        k = c(v)
        V = W + 8 + max(0, k.numerator.bit_length() - k.denominator.bit_length() + 1)
        return S.narrow(S.mul(S.iv(k, V), f(v, V), V), V, W)
    return true


def quantile_family(cdf, args, call, draw, digits, start):
    """`true` is None: a quantile is proven by its cdf at the cell's two edges."""
    f = Family(call[1], args, call[0], None, draw, 'q', None, digits=digits)
    f.cdf, f.start = cdf, start
    return f


def year_days(v):
    return F(v['d'], 365)


def draw_normal(r, z=6):
    m, s = dec(r, -50, 50, 3), dec(r, F(1, 10), 20, 2)
    return {'m': m, 's': s, 'x': m + s * dec(r, -z, z, 4)}


def draw_gamma(r):
    a, c = dec(r, F(1, 5), 12, 2), dec(r, F(1, 10), 5, 2)
    return {'a': a, 'c': c, 'x': a * c * dec(r, F(1, 10), 3, 4)}


NORMAL = {'m': 'num', 's': 'num', 'x': 'num'}
QNORMAL = {'m': 'num', 's': 'num', 'q': 'num'}
GAMMA = {'a': 'num', 'c': 'num', 'x': 'num'}


def families():
    out = [
        Family('exp', {'x': 'num'}, 'exp({x})', at(S.exp, 'x'), lambda r: {'x': dec(r, -45, 45, r.randint(1, 12))},
               'x', lambda v: (F(-100), F(100))),
        Family('ln', {'x': 'num'}, 'ln({x})', at(S.ln, 'x'),
               lambda r: {'x': dec(r, F(1, 1000), 10, 6) * F(10) ** r.randint(-12, 12)}, 'x',
               lambda v: (v['x'] / 10 ** 6, v['x'] * 10 ** 6)),
        Family('sqrt', {'x': 'num'}, 'sqrt({x})', None, lambda r: {'x': dec(r, F(1, 1000), 10, 7) * F(10) ** r.randint(-8, 12)},
               'x', lambda v: (v['x'] / 10 ** 6, v['x'] * 10 ** 6), alg=lambda v: (v['x'], F(1, 2), F(1), F(0))),
        Family('pow', {'x': 'num', 'p': 'num'}, 'pow({x}, {p})', None,
               lambda r: {'x': dec(r, F(1, 100), 30, 5),
                          'p': r.choice([F(1, 12), F(2, 3), F(-3, 7), F(5, 2), F(-1, 4), F(11, 10), dec(r, F(1, 10), 3, 2)])},
               'x', lambda v: (v['x'] / 10 ** 6, v['x'] * 10 ** 6), alg=lambda v: (v['x'], v['p'], F(1), F(0))),
        Family('factor', {'x': 'rate', 'n': 'num'}, 'factor({x}, {n}, year, nominal 4)', None,
               lambda r: {'x': dec(r, F(1, 1000), F(3, 10), 5), 'n': dec(r, F(1, 10), 25, 2)}, 'x',
               lambda v: (F(1, 10 ** 6), F(20)), alg=lambda v: (1 + v['x'] / 4, 4 * v['n'], F(1), F(0))),
        Family('periodic', {'x': 'rate'}, 'periodic({x}, month, effective)', None,
               lambda r: {'x': dec(r, F(-1, 5), F(6, 10), 6) or F(1, 10)}, 'x', lambda v: (F(-9, 10), F(20)),
               alg=lambda v: (1 + v['x'], F(1, 12), F(1), F(-1))),
        Family('accrue', {'p': 'money PLN', 'x': 'rate', 'd0': 'date', 'd': 'int'},
               'accrue({p}, {x}, {d0}, {d0} + {d}, act365, effective)', None,
               lambda r: {'p': dec(r, 100, 900000, 2), 'x': dec(r, F(1, 1000), F(3, 10), 5), 'd0': F(r.randint(0, 300)),
                          'd': F(r.choice([1, 28, 30, 31, 91, 182, 364, 366, 500]))}, 'x', lambda v: (F(1, 10 ** 7), F(50)),
               alg=lambda v: (1 + v['x'], year_days(v), v['p'], -v['p']), unit='PLN'),
        Family('cdf_normal', NORMAL, 'cdf(normal({m}, {s}), {x})', lambda v, W: S.Phi(normal_z(v, 'x'), W), draw_normal,
               'x', lambda v: (v['m'] - 40 * v['s'], v['m'] + 40 * v['s'])),
        Family('cdf_lognormal', NORMAL, 'cdf(lognormal({m}, {s}), {x})', lambda v, W: lognormal(v, W, False),
               lambda r: {'m': dec(r, -2, 3, 2), 's': dec(r, F(1, 5), 2, 2), 'x': dec(r, F(1, 100), 40, 4)}, 'x',
               lambda v: (F(1, 10 ** 9), F(10 ** 9))),
        Family('cdf_exponential', {'c': 'num', 'x': 'num'}, 'cdf(exponential({c}), {x})',
               lambda v, W: S.sub((1 << W, 1 << W), S.exp(-v['c'] * v['x'], W)),
               lambda r: {'c': dec(r, F(1, 50), 4, 3), 'x': dec(r, F(1, 100), 20, 4)}, 'x',
               lambda v: (F(1, 10 ** 9), F(10 ** 6))),
        Family('cdf_gamma', GAMMA, 'cdf(gamma({a}, {c}), {x})', lambda v, W: S.P(v['a'], v['x'] / v['c'], W), draw_gamma,
               'x', lambda v: (F(1, 10 ** 9), v['a'] * v['c'] * 50), wide='a', digits=(30, 120)),
        Family('cdf_poisson', {'c': 'num', 'k': 'int'}, 'cdf(poisson({c}), {k})',
               lambda v, W: S.poisson_cdf(int(v['k']), v['c'], W),
               lambda r: {'c': dec(r, F(1, 10), 30, 3), 'k': F(r.randint(0, 40))}, 'c',
               lambda v: (F(1, 10 ** 9), F(400)), digits=(30, 120)),
        Family('pdf_normal', NORMAL, 'pdf(normal({m}, {s}), {x})',
               scaled(lambda v: 1 / v['s'], lambda v, W: S.phi(normal_z(v, 'x'), W)), lambda r: draw_normal(r, 5), 'x',
               lambda v: (v['m'], v['m'] + 40 * v['s']) if v['x'] >= v['m'] else (v['m'] - 40 * v['s'], v['m']),
               peaks=lambda v, n: [v['m']], orient=True),
        Family('pdf_lognormal', NORMAL, 'pdf(lognormal({m}, {s}), {x})',
               lambda v, W: lognormal(v, W, True),
               lambda r: {'m': dec(r, -1, 1, 2), 's': dec(r, F(1, 5), 1, 2), 'x': dec(r, 4, 30, 4)}, 'x',
               lambda v: (F(3), F(10 ** 5)), orient=True, digits=(30, 120)),
        Family('pdf_exponential', {'c': 'num', 'x': 'num'}, 'pdf(exponential({c}), {x})',
               scaled(lambda v: v['c'], lambda v, W: S.exp(-v['c'] * v['x'], W)),
               lambda r: {'c': dec(r, F(1, 50), 4, 3), 'x': dec(r, F(1, 100), 20, 4)}, 'x',
               lambda v: (F(0), F(10 ** 6)), orient=True),
        Family('pdf_gamma', GAMMA, 'pdf(gamma({a}, {c}), {x})',
               scaled(lambda v: 1 / v['c'], lambda v, W: S.gamma_density(v['a'], v['x'] / v['c'], W)), draw_gamma, 'x',
               lambda v: ((v['a'] - 1) * v['c'], v['a'] * v['c'] * 60) if v['x'] > (v['a'] - 1) * v['c']
               else (F(1, 10 ** 9), (v['a'] - 1) * v['c']), peaks=lambda v, n: [(v['a'] - 1) * v['c']], orient=True,
               digits=(30, 120)),
        Family('pmf_poisson', {'c': 'num', 'k': 'int'}, 'pmf(poisson({c}), {k})',
               lambda v, W: S.poisson_mass(int(v['k']), v['c'], W),
               lambda r: {'c': dec(r, F(1, 10), 30, 3), 'k': F(r.randint(0, 40))}, 'c',
               lambda v: (max(v['k'], F(1, 10 ** 9)), F(400)) if v['c'] >= v['k'] else (F(1, 10 ** 9), v['k']),
               peaks=lambda v, n: [v['k']], digits=(30, 120), orient=True),
        Family('crps_normal', {'m': 'num', 's': 'num', 'x': 'num'}, 'crps(normal({m}, {s}), {x})',
               scaled(lambda v: v['s'], lambda v, W: S.crps_normal(normal_z(v, 'x'), W)), lambda r: draw_normal(r, 5), 'x',
               lambda v: (v['m'], v['m'] + 60 * v['s']) if v['x'] >= v['m'] else (v['m'] - 60 * v['s'], v['m']),
               peaks=lambda v, n: [v['m']], orient=True, digits=(30, 120)),
    ]
    by = {f.name: f for f in out}

    def quant(name, args, call, params, start):
        base = by['cdf_' + name]

        def draw(r):
            v = params(r)
            v['q'] = r.choice([dec(r, F(1, 1000), F(999, 1000), 4), dec(r, F(1, 10 ** 6), F(1, 1000), 9),
                               1 - dec(r, F(1, 10 ** 6), F(1, 1000), 9)])
            return v
        return quantile_family(lambda v, x, W: base.true(dict(v, x=x), W), args, (call, 'quantile_' + name), draw,
                               (30, 120), start)
    pick = lambda keys, f: lambda r: {k: x for k, x in f(r).items() if k in keys}
    out += [
        quant('normal', QNORMAL, 'quantile(normal({m}, {s}), {q})', pick('ms', draw_normal),
              lambda v: (v['m'] - 40 * v['s'], v['m'] + 40 * v['s'])),
        quant('lognormal', QNORMAL, 'quantile(lognormal({m}, {s}), {q})', pick('ms', by['cdf_lognormal'].draw),
              lambda v: (F(math.exp(v['m'] - 9 * v['s'])), F(math.exp(v['m'] + 9 * v['s'])))),
        quant('exponential', {'c': 'num', 'q': 'num'}, 'quantile(exponential({c}), {q})',
              pick('c', by['cdf_exponential'].draw), lambda v: (F(1, 10 ** 12), 50 / v['c'])),
        quant('gamma', {'a': 'num', 'c': 'num', 'q': 'num'}, 'quantile(gamma({a}, {c}), {q})', pick('ac', draw_gamma),
              lambda v: (F(1, 10 ** 60), (v['a'] + 5) * v['c'] * 12)),
    ]
    for f in out:
        if f.alg:
            f.true = alg_true(f.alg)
    return out


# -- proving -----------------------------------------------------------------------------------------------------------

def bits_of(u):
    return max(0, u.denominator.bit_length() - u.numerator.bit_length() + 1)


def ladder(u):
    W = 64 + bits_of(u)
    while W <= TOP:
        yield W
        W *= 2


def cell_of(f, v, u):
    """(the multiple of u the value rounds to, half-even, is it the value itself), proven."""
    if f.true is None:
        return quantile_cell(f, v, u)
    for W in ladder(u):
        e = f.true(v, W)
        k = math.floor(S.lower(e, W) / u + F(1, 2))
        inside = (k - F(1, 2)) * u < S.lower(e, W) and S.upper(e, W) < (k + F(1, 2)) * u
        if inside and not (f.alg and S.lower(e, W) <= k * u <= S.upper(e, W)):
            return k * u, False
        if f.alg and W > 4096:
            break
    if f.alg:
        x, q, a, b = f.alg(v)
        mid = f.true(v, 64 + bits_of(u))
        k = math.floor(F(mid[0] + mid[1], 2 << (64 + bits_of(u))) / u + F(1, 2))
        for k in (k, k - 1, k + 1):
            low, high = (S.power_side(x, q, ((k + h) * u - b) / a) for h in (F(-1, 2), F(1, 2)))   # a > 0
            if low > 0 > high or (low == 0 or high == 0) and k % 2 == 0:
                return k * u, S.power_side(x, q, (k * u - b) / a) == 0
    raise Undecided


def below(f, v, x, q):
    """Is cdf(x) < q, proven (never equal here: the value is transcendental)."""
    for W in ladder(F(1, 2)):
        e = f.cdf(v, x, W) if x > 0 or f.name == 'quantile_normal' else (0, 0)
        if S.upper(e, W) < q:
            return True
        if S.lower(e, W) > q:
            return False
    raise Undecided


def near_quantile(f, v, u):
    """About where cdf is q: at a low precision, false position from the family's range, halving the end that stays;
    from there a secant at the step's own."""
    a, b = (F(x) for x in f.start(v))
    g = lambda x, W=80: F(sum(f.cdf(v, x, W)), 2 << W) - v['q']
    ga, gb, kept = g(a), g(b), 0
    for i in range(200):
        if a > 0 and b > 4 * a:
            m = F(math.sqrt(float(a)) * math.sqrt(float(b)))
        else:
            m = (a + b) / 2 if i % 4 == 3 or ga == gb else b - gb * (b - a) / (gb - ga)
            m = F(math.floor(m * 2 ** 80), 2 ** 80)
        if not a < m < b or b - a < abs(b) / 10 ** 6:
            break
        gm = g(m)
        if gm > 0:
            b, gb = m, gm
            ga, kept = (ga / 2 if kept == 1 else ga), 1
        else:
            a, ga = m, gm
            gb, kept = (gb / 2 if kept == 2 else gb), 2
    W = 96 + bits_of(u)
    ga, gb = g(a, W), g(b, W)
    for _ in range(12):
        if ga == gb:
            break
        m = b - gb * (b - a) / (gb - ga)
        m = math.floor(m / u * 64) * u / 64
        if abs(m - b) < u / 8 or not f.start(v)[0] < m < f.start(v)[1]:
            break
        a, ga, b, gb = b, gb, m, g(m, W)
    return b


def quantile_cell(f, v, u):
    """The multiple of u nearest the quantile, proven: cdf((hi - 1/2) u) < q <= cdf((hi + 1/2) u)."""
    hi = round(near_quantile(f, v, u) / u)          # a guess, trusted for nothing
    lo, far = hi - 1, 1
    while not below(f, v, (lo + F(1, 2)) * u, v['q']):
        lo, far = lo - far, 2 * far
    while below(f, v, (hi + F(1, 2)) * u, v['q']):
        hi, far = hi + far, 2 * far
    while hi - lo > 1:
        k = (lo + hi) // 2
        if below(f, v, (k + F(1, 2)) * u, v['q']):
            lo = k
        else:
            hi = k
    return hi * u, False


def point(f, v, W):
    """The value at exact arguments, enclosed; a quantile's by bisection on its proven cdf."""
    if f.true:
        return f.true(v, W)
    r = quantile_cell(f, v, F(1, 1 << W))[0]
    n = r.numerator * ((1 << W) // r.denominator)
    return n - 1, n + 1


def two_up(b):
    """b > 0 rounded up to two significant digits."""
    e = math.floor(math.log10(float(b))) if float(b) > 0 else -400
    while F(10) ** (e + 1) <= b:
        e += 1
    while F(10) ** e > b:
        e -= 1
    s = F(10) ** (e - 1)
    return math.ceil(b / s) * s


def bound_of(f, v, name, ends, u, r):
    """The text's bound (L §7.3): the hull of the exact values over the argument's interval, then u/2, about r. The
    hull's ends are known within an enclosure: `inner` takes the narrowest hull it allows, `outer` the widest, and the
    bound is proven where both round up to the same two digits."""
    spots = list(ends) + [p for p in f.peaks(v, name) if name == f.var and ends[0] < p < ends[1]]
    W = 96 + bits_of(u)
    while W <= TOP:
        e = [point(f, dict(v, **{name: s}), W) for s in spots]
        inner = max(r - (F(min(x[1] for x in e), 1 << W) - u / 2), F(max(x[0] for x in e), 1 << W) + u / 2 - r)
        outer = max(r - (F(min(x[0] for x in e), 1 << W) - u / 2), F(max(x[1] for x in e), 1 << W) + u / 2 - r)
        if two_up(inner) == two_up(outer):
            return two_up(outer)
        W *= 2
    raise Undecided


# -- the inputs --------------------------------------------------------------------------------------------------------

def step_for(r, size, fine):
    """A step `fine` digits below a value of about `size`."""
    e = math.floor(math.log10(size)) - fine if size > 0 else -fine
    m = r.choice([F(1)] * 6 + [F(5), F(2), F(1, 4), F(1, 3), F(3, 7)])
    return m * F(10) ** e


def size_of(f, v):
    if f.true is None:
        return abs(float(quantile_cell(f, v, F(1, 1 << 20))[0])) or 1e-6
    e = f.true(v, 80)
    return abs(float(S.lower(e, 80))) or 1e-20


def solve(f, v, t, digits):
    """The argument f.var at which the value is t, cut to `digits` digits after the point (a secant on enclosures)."""
    n = f.var
    g = lambda x, W: F(sum(f.true(dict(v, **{n: x}), W)), 2 << W) - t
    lo, hi = f.span(v)
    x0 = v[n]
    d = abs(x0) / 1000 + F(1, 1000)
    a = b = x0
    sa = g(x0, 96)
    while True:                                     # a bracket around the drawn argument
        a, b = max(lo, x0 - d), min(hi, x0 + d)
        ga, gb = g(a, 96), g(b, 96)
        if ga * gb < 0:
            break
        if a == lo and b == hi:
            raise Undecided
        d *= 4
    cut = lambda x, p: F(math.floor(x * 10 ** p), 10 ** p)
    kept = 0
    for i in range(80):                             # false position, halving the end that stays; each fourth a bisection
        m = cut((a + b) / 2 if i % 4 == 3 else b - gb * (b - a) / (gb - ga), 40)
        gm = g(m, 128)
        if ga * gm <= 0:
            b, gb = m, gm
            ga, kept = (ga / 2 if kept == 1 else ga), 1
        else:
            a, ga = m, gm
            gb, kept = (gb / 2 if kept == 2 else gb), 2
        if abs(gm) < abs(t) * F(1, 10 ** 12) or b - a < F(1, 10 ** 12) * max(1, abs(a)):
            break
    last = int(digits * 3.33) + 96
    W = 192
    xa, xb, ga, gb = a, b, g(a, W), g(b, W)
    for _ in range(40):                             # a secant's digits grow 1.6-fold a step, the precision 2-fold
        if gb == ga:
            break
        xc = cut(xb - gb * (xb - xa) / (gb - ga), digits + 12)
        if xc == xb and W == last:
            break
        W = min(last, 2 * W)
        xa, ga, xb, gb = xb, gb, xc, g(xc, W)
    return cut(xb, digits)


def edge_case(f, r, digits):
    while True:
        v = f.draw(r)
        u = step_for(r, size_of(f, v), r.randint(1, 6))
        if f.true is None:                          # a quantile's: q is the cdf at the edge, cut
            k = math.floor(quantile_cell(f, v, u)[0] / u)
            t = (k + F(1, 2)) * u
            if t <= 0 and f.name != 'quantile_normal':
                continue
            W = int(digits * 3.33) + 96
            q = F(math.floor(S.lower(f.cdf(v, t, W), W) * 10 ** digits), 10 ** digits)
            if not 0 < q < 1:
                continue
            return dict(v, q=q), u
        k = math.floor(S.lower(f.true(v, 200), 200) / u)
        try:
            x = solve(f, v, (k + F(1, 2)) * u, digits)
        except (Undecided, ArithmeticError, ValueError):
            continue
        lo, hi = f.span(v)
        if lo < x < hi:
            return dict(v, **{f.var: x}), u


@functools.lru_cache(maxsize=None)
def built(name):
    return build(next(g for g in families() if g.name == name))


def build(f):
    """Its random cases, its ≈ cases and its edge cases, from the seed and its name."""
    r = random.Random('%d/%s' % (SEED, f.name))
    q, b, e = [], [], []
    while len(q) < RANDOM:
        v = f.draw(r)
        q.append((v, step_for(r, size_of(f, v), r.choice([0, 1, 2, 3, 4, 6, 8, 10, 12, 15, 20, 25]))))
    while len(b) < WIDE:
        v = f.draw(r)
        w = F(1, 10 ** r.choice([3, 4, 6, 9]))
        l2 = round(F(S.ln(2, 128)[0], 1 << 128) / w) * w
        c = F(math.floor(v[f.wide] / l2 * 10 ** 6), 10 ** 6)
        if len(b) == 0 and f.peaks(v, f.wide) and f.wide == f.var:
            c = F(round(f.peaks(v, f.wide)[0] / l2 * 10 ** 12), 10 ** 12)       # the interval holds the turning point
        ends = sorted((c * (l2 - w / 2), c * (l2 + w / 2)))
        v[f.wide] = c * l2
        if c == 0 or f.wide in ('q',) and not 0 < ends[0] <= ends[1] < 1 or f.wide in 'ac' and ends[0] <= 0:
            continue
        if f.wide == 'x' and f.name not in ('exp', 'cdf_normal', 'pdf_normal', 'crps_normal', 'periodic') and ends[0] <= 0:
            continue
        u = step_for(r, size_of(f, v), r.choice([1, 2, 3, 4, 6, 9, 12]))
        b.append((v, u, c, w, ends))
    for i in range(EDGE):
        e.append(edge_case(f, r, f.digits[i % len(f.digits)]))
    return q, b, e


# -- the texts ---------------------------------------------------------------------------------------------------------

def num(q):
    """A rational as a row writes it: a decimal where it has one, else p/q."""
    d, twos, fives = q.denominator, 0, 0
    while d % 2 == 0:
        d, twos = d // 2, twos + 1
    while d % 5 == 0:
        d, fives = d // 5, fives + 1
    if d != 1:
        return '%d/%d' % (q.numerator, q.denominator)
    n = max(twos, fives)
    s = str(abs(q.numerator) * 10 ** n // q.denominator).rjust(n + 1, '0')
    return ('-' if q < 0 else '') + (s[:-n] + '.' + s[-n:] if n else s)


def written(kind, q):
    if kind == 'rate':
        return num(q * 100) + ' %/year'
    if kind == 'money PLN':
        return num(q) + ' PLN'
    if kind == 'date':
        import datetime
        return (datetime.date(2026, 1, 1) + datetime.timedelta(days=int(q))).isoformat()
    return num(q)


HEAD = '''model %s
  tally 2
  on 2026-10-25
  start 2026-01-01
  end 2028-12-31

source s "invented: seed %d, m6/digits.py"

unit PLN: currency minor 0.01
'''
VERSION = '''
version v
  cite s
  governs always
  known 2026-01-01
'''


def text(f, model, asks):
    """asks: [(ask's name, its index, its cases)], a case (v, u) or (v, u, c, w, ends)."""
    head, rows, lines = HEAD % (model, SEED), '', ''
    if any(len(c) == 5 for _, _, cs in asks for c in cs):
        head += '\ninput two: num\n'
        rows += '  two = 2 "s"\n'
    unit = ' ' + f.unit if f.unit else ''
    for ask, ix, cases in asks:
        keys = ['%s%d' % (ix, i + 1) for i in range(len(cases))]
        head += '\nindex %ss = [%s]\n' % (ix, ', '.join(keys))
        names = {}
        for n, kind in f.args.items():
            wide = len(cases[0]) == 5 and n == f.wide
            names[n] = '%s_%s[%s]' % (n, ask, ix) if not wide else '%s_%s[%s] * (ln(two) to w_%s[%s])' % (n, ask, ix, ask, ix)
            head += '\ninput %s_%s[%s in %ss]: %s\n' % (n, ask, ix, ix, kind)
            for key, c in zip(keys, cases):
                rows += '  %s_%s[%s] = %s "s"\n' % (n, ask, key, written(kind, c[2] if wide else c[0][n]))
        head += '\ninput u_%s[%s in %ss]: num%s\n' % (ask, ix, ix, unit)
        for key, c in zip(keys, cases):
            rows += '  u_%s[%s] = %s%s "s"\n' % (ask, key, num(c[1]), unit)
        if len(cases[0]) == 5:
            head += '\ninput w_%s[%s in %ss]: num\n' % (ask, ix, ix)
            for key, c in zip(keys, cases):
                rows += '  w_%s[%s] = %s "s"\n' % (ask, key, num(c[3]))
        lines += '\nask %s: %s to u_%s[%s] for %s in %ss%s\n' % (
            ask, f.call.format(**names), ask, ix, ix, ix, ' orient lower' if f.orient else '')
    return head + VERSION + rows + lines


def exact_cases():
    """The discrete distributions and `uniform`: [(ask, call, inputs, [(arguments, the exact value)])]."""
    r = random.Random('%d/exact' % SEED)
    out = []

    def binom(n, p):
        return [math.comb(n, k) * p ** k * (1 - p) ** (n - k) for k in range(n + 1)]

    def negbin(m, z, top):
        p = F(z) / (z + m)
        return [math.comb(k + z - 1, k) * p ** z * (1 - p) ** k for k in range(top + 1)]
    nb = [(r.randint(1, 30), dec(r, F(1, 100), F(99, 100), 2)) for _ in range(34)]
    ks = [r.randint(-1, n + 1) for n, _ in nb]
    inp = {'n': 'int', 'p': 'num', 'k': 'int'}
    out.append(('bc', 'cdf(binomial({n}, {p}), {k})', inp, [
        ({'n': F(n), 'p': p, 'k': F(k)}, sum(binom(n, p)[:max(0, k + 1)], F(0))) for (n, p), k in list(zip(nb, ks))[:17]]))
    out.append(('bm', 'pmf(binomial({n}, {p}), {k})', inp, [
        ({'n': F(n), 'p': p, 'k': F(k)}, binom(n, p)[k] if 0 <= k <= n else F(0)) for (n, p), k in list(zip(nb, ks))[17:]]))
    nn = [(dec(r, F(1, 10), 12, 1), r.randint(1, 8), r.randint(0, 20)) for _ in range(34)]
    inp = {'m': 'num', 'z': 'int', 'k': 'int'}
    out.append(('nc', 'cdf(negbin({m}, {z}), {k})', inp, [
        ({'m': m, 'z': F(z), 'k': F(k)}, sum(negbin(m, z, k), F(0))) for m, z, k in nn[:17]]))
    out.append(('nm', 'pmf(negbin({m}, {z}), {k})', inp, [
        ({'m': m, 'z': F(z), 'k': F(k)}, negbin(m, z, k)[k]) for m, z, k in nn[17:]]))
    un = [(dec(r, -9, 5, 2), dec(r, F(1, 10), 9, 2), dec(r, F(-1, 10), F(11, 10), 3)) for _ in range(16)]
    out.append(('uc', 'cdf(uniform({a}, {b}), {x})', {'a': 'num', 'b': 'num', 'x': 'num'}, [
        ({'a': a, 'b': a + w, 'x': a + w * t}, min(max(t, F(0)), F(1))) for a, w, t in un]))
    qs = []
    for n, p in nb[:16]:
        c, q, k = binom(n, p), dec(r, F(1, 1000), F(999, 1000), 3), 0
        if r.random() < 0.3:
            q = sum(c[:r.randint(1, n)], F(0))       # hit exactly: the smallest k with cdf(k) >= q
        while sum(c[:k + 1], F(0)) < q:
            k += 1
        qs.append(({'n': F(n), 'p': p, 'q': q}, F(k)))
    out.append(('bq', 'quantile(binomial({n}, {p}), {q})', {'n': 'int', 'p': 'num', 'q': 'num'}, qs))
    return out


def exact_text():
    head, rows, lines = HEAD % ('d_exact', SEED), '', ''
    for ask, call, inputs, cases in exact_cases():
        keys = ['%s%d' % (ask, i + 1) for i in range(len(cases))]
        head += '\nindex %ss = [%s]\n' % (ask, ', '.join(keys))
        for n, kind in inputs.items():
            head += '\ninput %s_%s[k in %ss]: %s\n' % (n, ask, ask, kind)
            rows += ''.join('  %s_%s[%s] = %s "s"\n' % (n, ask, key, num(v[n])) for key, (v, _) in zip(keys, cases))
        names = {n: '%s_%s[k]' % (n, ask) for n in inputs}
        lines += '\nask %s: %s for k in %ss%s\n' % (ask, call.format(**names), ask,
                                                    ' orient lower' if ask in ('bm', 'nm') else '')
    return head + VERSION + rows + lines


def real_rows(f, cases):
    """real.tsv's rows of an algebraic family, exp or ln."""
    for name, (v, u) in cases:
        if f.alg:
            x, q, a, b = f.alg(v)
            fn = 'sqrt' if f.name == 'sqrt' else 'pow'
        else:
            x, q, a, b, fn = v['x'], None, F(1), F(0), f.name
        value, exact = cell_of(f, v, u)
        lo, hi = f.true(v, 256)
        yield '\t'.join([name, fn, str(x), '-' if q is None or fn == 'sqrt' else str(q), str(a), str(b), str(u),
                         str(value), str(int(exact)), str(lo), str(hi)])


def make(name):
    """{path: content} of one family's files, and its real.tsv rows."""
    if name == 'exact':
        return {'exact.tally': exact_text()}, []
    f = next(g for g in families() if g.name == name)
    q, b, e = built(name)
    files = {name + '.tally': text(f, 'd_' + name, [('q', 'k', q), ('b', 'j', b)]),
             name + '_edge.tally': text(f, 'd_%s_edge' % name, [('e', 'k', e)])}
    real = []
    if f.alg or name in ('exp', 'ln'):
        named = [('%s/q%d' % (name, i + 1), c) for i, c in enumerate(q)] + \
                [('%s/e%d' % (name, i + 1), c) for i, c in enumerate(e)]
        if name == 'ln':
            named += [('ln/tail%d' % (i + 1), ({'x': x}, u)) for i, (x, u) in enumerate(LN_TAIL)]
        real = list(real_rows(f, named))
    return files, real


NAMES = [f.name for f in families()] + ['exact']
REAL_HEAD = '\t'.join(['case', 'fn', 'x', 'q', 'a', 'b', 'step', 'value', 'exact', 'lo', 'hi'])


SLOW = ('quantile_gamma', 'pdf_gamma', 'cdf_gamma', 'factor', 'quantile_lognormal', 'cdf_lognormal')


def each(job):
    """[job(name)] over NAMES, four at a time, the slow families first."""
    order = sorted(NAMES, key=lambda n: SLOW.index(n) if n in SLOW else len(SLOW))
    with ProcessPoolExecutor(4) as ex:
        done = dict(zip(order, ex.map(job, order)))
    return [done[n] for n in NAMES]


def both(name):
    return make(name), prove(name)


def files_of(parts):
    files = {}
    for fs, _ in parts:
        files.update(('digits/' + k, v) for k, v in fs.items())
    files['real.tsv'] = REAL_HEAD + '\n' + ''.join(r + '\n' for _, rs in parts for r in rs)
    return files


# -- the stored output -------------------------------------------------------------------------------------------------

LINE = re.compile(r'^([a-z]+) \([a-z]+ = ([a-z]+[0-9]+)\): (.*)$', re.M)


def stored(path):
    data = open(os.path.join(HERE, path), 'rb').read()
    i, out = 0, []
    while i < len(data):
        j = data.index(b':', i)
        n = int(data[i:j])
        out.append(data[j + 1:j + 1 + n].decode('utf-8'))
        i = j + 2 + n
    return {out[k]: out[k + 5] for k in range(0, len(out), 6)}


def read(s, unit):
    """A printed figure: (value, bound or None); its digits past 15 repeat in parentheses, which are left out."""
    s = re.sub(r' \([^)]*\)', '', s.replace(' (horizon none)', ''))
    m = re.fullmatch(r'(≈ )?(.*?)( ± (.*))?', s)
    if bool(m.group(1)) != bool(m.group(3)):
        raise ValueError(s)
    take = lambda t: F((t[:-len(unit) - 1] if unit and t.endswith(' ' + unit) else t).replace(' ', ''))
    return take(m.group(2)), take(m.group(4)) if m.group(3) else None


def grouped(q):
    """A decimal as Tally prints it: its whole part in groups of three (L §5.18)."""
    s = num(q)
    whole, _, rest = s.partition('.')
    if len(whole) > 3:
        whole = ' '.join(whole[max(0, i - 3):i] for i in range(len(whole) % 3 or 3, len(whole) + 3, 3) if i <= len(whole))
    return whole + ('.' + rest if rest else '')


def wanted(f, c):
    """(value, bound or None) the text gives a case, proven."""
    value, exact = cell_of(f, c[0], c[1])
    if len(c) == 5:
        return value, bound_of(f, c[0], f.wide, c[4], c[1], value)
    return value, None if exact else two_up(c[1] / 2)


def with_bound(out, key, s, bound, unit):
    """refcore's output `out` with the proven bound in the line of `key`, whose figure is `s`."""
    head, tail = s.rsplit(' ± ', 1)
    end = ' (horizon none)' if tail.endswith(' (horizon none)') else ''
    old = ' %s): %s\n' % (key, s)
    assert out.count(old) == 1
    return out.replace(old, ' %s): %s ± %s%s%s\n' % (key, head, grouped(bound), ' ' + unit if unit else '', end))


def prove(name):
    """(figures proven, [what is wrong], {ask: (its figures refcore gets wrong, the text's output)}) of one family."""
    refcore, spec = stored('vectors.refcore'), stored('spec.vectors')
    n, bad, fixed = 0, [], {}
    if name == 'exact':
        for ask, _, _, cases in exact_cases():
            got = LINE.findall(refcore['digits/exact/' + ask])
            if len(got) != len(cases):
                bad.append('exact/%s: %d lines, not %d' % (ask, len(got), len(cases)))
            for (_, key, s), (_, want) in zip(got, cases):
                n += 1
                if read(s, '') != (want, None):
                    bad.append('exact/%s %s: %s, the exact value is %s' % (ask, key, s[:60], want))
        return n, bad, fixed
    f = next(g for g in families() if g.name == name)
    q, b, e = built(name)
    for stem, ask, cases in ((name, 'q', q), (name, 'b', b), (name + '_edge', 'e', e)):
        vid = 'digits/%s/%s' % (stem, ask)
        out = refcore[vid]
        got, answer = LINE.findall(out), LINE.findall(spec.get('spec/' + vid, out))
        if not len(got) == len(answer) == len(cases):
            bad.append('%s: %d lines, not %d' % (vid, len(got), len(cases)))
            continue
        for (_, key, s), (_, _, t), c in zip(got, answer, cases):
            n += 1
            try:
                want, have, told = wanted(f, c), read(s, f.unit), read(t, f.unit)
            except (Undecided, ValueError, ArithmeticError) as x:
                bad.append('%s %s: %s, not decided (%s)' % (vid, key, t[:80], type(x).__name__))
                continue
            if told != want:
                bad.append('%s %s: %s; proven %s ± %s' % (vid, key, t[:90], num(want[0]), want[1] and num(want[1])))
            if have != want and have[0] == want[0] and have[1] and want[1]:
                k, so_far = fixed.get(vid, (0, out))
                fixed[vid] = k + 1, with_bound(so_far, key, s, want[1], f.unit)
        if vid in fixed and fixed[vid][1] != spec.get('spec/' + vid, fixed[vid][1]):
            bad.append('%s: spec.vectors holds another output' % vid)
    return n, bad, fixed


def main(argv):
    if argv not in ([], ['--check'], ['--prove'], ['--spec']):
        sys.exit('m6/digits.py takes --check, --prove or --spec, not %r; with none it writes the texts and real.tsv'
                 % ' '.join(argv))
    if '--check' in argv:
        parts = each(both)
        files, res = files_of([m for m, _ in parts]), [p for _, p in parts]
        differ = [p for p, s in files.items() if not os.path.exists(os.path.join(HERE, p)) or
                  open(os.path.join(HERE, p), encoding='utf-8').read() != s]
        if differ:
            print('m6/digits.py: not what the seed gives: %s' % ' '.join(sorted(differ)))
            return 1
    elif '--prove' in argv or '--spec' in argv:
        res = each(prove)
    else:
        files = files_of(each(make))
        os.makedirs(OUT, exist_ok=True)
        for p, s in files.items():
            with open(os.path.join(HERE, p), 'w', encoding='utf-8') as fh:
                fh.write(s)
        print('m6/digits.py: %d files written' % len(files))
        return 0
    if '--spec' in argv:
        for _, _, fixed in res:
            for vid, (_, out) in fixed.items():
                print('%s\t%s' % (vid, out.replace('\\', '\\\\').replace('\n', '\\n')))
        return 0
    bad = [b for _, bs, _ in res for b in bs]
    for b in bad:
        print('WRONG ' + b)
    held = [k for _, _, fixed in res for k, _ in fixed.values()]
    print("m6/digits.py: %d printed figures of %d families, %d not proven; %d of refcore's bounds, in %d asks, are wrong "
          "and spec.tsv holds the proven ones" % (sum(n for n, _, _ in res), len(NAMES), len(bad), sum(held), len(held)))
    return 1 if bad else 0


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
