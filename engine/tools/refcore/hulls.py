"""The interval of an ≈ value (L §7.3 The error bound; E §3.2 An interval's end; tally 2.3.2, R1).

An interval is (lo, hi), two rationals, or UNB, which holds every number. `kept` holds any interval as a value carries
it; `settled` makes one of the points of a function's hull. The hulls: each function of L §5.15, §5.16 and §7.3 is
taken at the points of its arguments' box where its least and its greatest value stand, each found from the function's
own shape (its docstring says how), never by trying points."""
import math
from fractions import Fraction
from itertools import product
from statistics import NormalDist

from . import reals as R
from . import dists as D
from .errors import Refusal, NotYet

UNB = (None, None)
FAR = R.FAR                 # 2^-65536: nearer to 0 an end is 0 or ±2^-65536
CAP_BITS = 1 << 16          # an end past 2^65536 isn't held
LONG = 262144               # the bits of a part up to which an end is held exactly
FIRST, MOST = 128, 16384    # the leading bits a longer one is rounded to, four times as many each try
SPARE = 32                  # until the rounding is below 2^-32 of the width squared over the value's size
WHOLE = 4096                # the most (n, k) pairs a count's hull is worked out at


# -- one end -------------------------------------------------------------------------------------------

def size_of(q):
    """e with 2^(e-1) <= |q| < 2^(e+1), q not 0."""
    return abs(q.numerator).bit_length() - q.denominator.bit_length()


def scaled(q, s):
    return q * (1 << s) if s >= 0 else q / (1 << -s)


def outward(lo, hi, s):
    """lo down and hi up to a multiple of 2^-s."""
    a, b = scaled(lo, s), scaled(hi, s)
    return scaled(Fraction(math.floor(a)), -s), scaled(Fraction(math.ceil(b)), -s)


def top_of(q):
    """e with 2^(e-1) <= |q| < 2^e, q not 0."""
    e = size_of(q)
    return e + 1 if abs(q) >= scaled(Fraction(1), e) else e


def leading(lo, hi, bits):
    """lo down and hi up to `bits` leading bits, both on one side of 0."""
    return outward(lo, hi, bits - top_of(max(abs(lo), abs(hi))))


def real_at(x, bits):
    """`bits` leading bits around a real that isn't 0, for one no step rounds."""
    W = bits
    while True:
        try:
            lo, hi = x.bounds(W)
        except R.Undecided:
            lo = hi = Fraction(0)
        except Refusal:
            return UNB
        if W > 2 * CAP_BITS:
            return (Fraction(0), FAR) if hi > 0 else (-FAR, Fraction(0))
        if (lo > 0 or hi < 0) and W + size_of(max(abs(lo), abs(hi))) >= bits + 8:
            return leading(lo, hi, bits)
        W *= 2


class Power:
    """x^k, x not 0, k whole: worked out to as many leading bits as asked, for one too long to hold."""

    def __init__(self, x, k):
        self.x, self.k = (x, k) if k >= 0 else (1 / x, -k)
        self.neg = x < 0 and k % 2 == 1

    def leading(self, bits):
        """(lo, hi, e): |x^k| lies in [lo, hi] · 2^e, lo and hi whole numbers of about `bits` bits or more."""
        P = bits + 2 * self.k.bit_length() + 16
        x = abs(self.x)
        s = P - size_of(x)
        a, b = outward(x, x, s)
        base = (int(scaled(a, s)), int(scaled(b, s)), -s)
        out = (1, 1, 0)
        for bit in bin(self.k)[2:]:
            out = self.cut(out[0] * out[0], out[1] * out[1], 2 * out[2], P)
            if bit == '1':
                out = self.cut(out[0] * base[0], out[1] * base[1], out[2] + base[2], P)
        return out

    @staticmethod
    def cut(lo, hi, e, P):
        d = lo.bit_length() - P
        if d <= 0:
            return lo, hi, e
        return lo >> d, -((-hi) >> d), e + d

    def at(self, bits):
        """Two rationals around it, `bits` leading bits apart; UNB past 2^65536, 0 and 2^-65536 nearer 0 than that."""
        lo, hi, e = self.leading(bits)
        if lo.bit_length() + e > CAP_BITS:
            return UNB
        if hi.bit_length() + e <= -CAP_BITS:
            lo, hi = Fraction(0), FAR
        else:
            lo, hi = leading(scaled(Fraction(lo), e), scaled(Fraction(hi), e), bits)
        return (-hi, -lo) if self.neg else (lo, hi)

    def real(self):
        """It as a real of reals.py."""
        def f(W):
            bits = 64
            while True:
                lo, hi = self.at(bits)
                if lo is None:
                    raise R.too_long()
                need = W + 8 + max(size_of(hi) if hi else 0, size_of(lo) if lo else 0, 0)
                if bits >= need:
                    return math.floor(scaled(lo, W)), math.ceil(scaled(hi, W))
                bits = need
        return R.Real(f, None, 'pow')


def power(x, k):
    """x^k for a whole k: a rational while it is short, else a Power."""
    k = int(k)
    if x == 0 or k == 0:
        return x ** k
    n = max(abs(x.numerator).bit_length(), x.denominator.bit_length())
    if (n - 1) * abs(k) < LONG:
        q = x ** k              # its larger part has more than (n - 1)|k| bits and at most n|k|: measured
        if max(abs(q.numerator).bit_length(), q.denominator.bit_length()) <= LONG:
            return q
    return Power(x, k)


def kept(e):
    """An interval as a value carries it (E §3.2)."""
    lo, hi = e
    if lo is None or hi is None:
        return UNB
    if short(lo) and short(hi):
        return e
    return settled([lo, hi])


def short(q):
    n, d = abs(q.numerator).bit_length(), q.denominator.bit_length()
    return n <= CAP_BITS and d <= CAP_BITS or n == 0


def settled(points, step=None):
    """The hull of these points as a value carries it, ± step/2 where a `to u` gives the step. A point is a rational,
    a Power or a real; a real that isn't known exactly needs the step, and is taken outward on the grid step / 2^64."""
    held, sized = [], []
    grid = step / (1 << 64) if step is not None else None
    for p in points:
        if isinstance(p, R.Real):
            if p.ex is None and grid is None:
                sized.append(lambda bits, p=p: real_at(p, bits))
                continue
            if p.ex is None:
                e = on_grid(p, grid)
                if e[0] is None:
                    return UNB
                held.extend(e)
                continue
            p = p.ex
        if isinstance(p, Power):
            if grid is not None:
                e = on_grid(p.real(), grid)
                if e[0] is None:
                    return UNB
                held.extend(e)
                continue
            e = p.at(FIRST)
            if e[0] is None:
                return UNB
            if e[0] == 0 or e[1] == 0:
                held.extend(e)
            else:
                sized.append(p.at)
            continue
        if step is not None:
            held.append(p)
            continue
        if size_of(p) >= CAP_BITS and abs(p) > 1 << CAP_BITS:
            return UNB
        if p != 0 and abs(p) < FAR:
            held.extend((Fraction(0), FAR) if p > 0 else (-FAR, Fraction(0)))
        elif max(abs(p.numerator).bit_length(), p.denominator.bit_length()) <= LONG:
            held.append(p)
        else:
            sized.append(lambda bits, p=p: leading(p, p, bits))
    if step is not None:
        return kept((min(held) - step / 2, max(held) + step / 2))
    bits = FIRST
    while True:
        ends, coarsest = list(held), Fraction(0)
        for at in sized:
            lo, hi = at(bits)
            if lo is None:
                return UNB
            ends += [lo, hi]
            coarsest = max(coarsest, (hi - lo) * scaled(Fraction(1), top_of(max(abs(lo), abs(hi)))))
        lo, hi = min(ends), max(ends)
        if not sized or bits == MOST or coarsest <= (hi - lo) ** 2 / (1 << SPARE):
            return lo, hi
        bits = min(bits * 4, MOST)


def on_grid(x, g):
    """A real outward on the grid g; UNB where no interval's end is that far."""
    W = max(8, 2 - size_of(g))
    while True:
        try:
            lo, hi = x.bounds(W)
        except R.Undecided:
            W *= 2
            continue
        except Refusal:
            return UNB
        a, b = math.floor(lo / g), math.ceil(hi / g)
        if b - a <= 1 or W >= MOST:
            return a * g, b * g
        W *= 2


# -- arithmetic ----------------------------------------------------------------------------------------

def times(a, b):
    if a[0] is None or b[0] is None:
        return UNB
    ps = [x * y for x in a for y in b]
    return min(ps), max(ps)


def over(a, b):
    """a / b; no value where b may be 0."""
    if a[0] is None or b[0] is None or b[0] <= 0 <= b[1]:
        return UNB
    return times(a, (1 / b[1], 1 / b[0]))


def plus(a, b):
    if a[0] is None or b[0] is None:
        return UNB
    return a[0] + b[0], a[1] + b[1]


def neg(a):
    return UNB if a[0] is None else (-a[1], -a[0])


def size(a):
    if a[0] is None or a[0] >= 0:
        return a
    return neg(a) if a[1] <= 0 else (Fraction(0), max(-a[0], a[1]))


def whole_power(e, k):
    """x^k for a whole k over an interval: at the ends, and 0 where an even power's base may be 0."""
    if e[0] is None or k < 0 and e[0] <= 0 <= e[1]:
        return UNB
    ps = [power(e[0], k), power(e[1], k)]
    if k > 0 and k % 2 == 0 and e[0] <= 0 <= e[1]:
        ps.append(Fraction(0))
    return settled(ps)


def powers(b, k):
    """The points of b^k's hull over two intervals; None where some point has no value. Monotone in each for b >= 0, so
    at the corners; a whole exact k takes any base, 0 inside it for an even one."""
    if b[0] is None or k[0] is None:
        return None
    if k[0] == k[1] and k[0].denominator == 1:
        if k[0] < 0 and b[0] <= 0 <= b[1]:
            return None
        ps = [power(b[0], k[0]), power(b[1], k[0])]
        if k[0] > 0 and k[0] % 2 == 0 and b[0] <= 0 <= b[1]:
            ps.append(Fraction(0))
        return ps
    if b[0] < 0 or b[0] == 0 and k[0] < 0:
        return None
    return [power(x, q) if q.denominator == 1 else R.real_pow(x, q) for x in set(b) for q in set(k)]


def real(p):
    return p if isinstance(p, R.Real) else p.real() if isinstance(p, Power) else R.const(p)


# -- the distributions -----------------------------------------------------------------------------------

def wholes(e):
    """The whole numbers of an interval, as (first, last); None for none."""
    a, b = math.ceil(e[0]), math.floor(e[1])
    return (a, b) if a <= b else None


def valid(fn, box):
    """The box of a distribution's parameters, a count's interval at its whole numbers; None where some point of it is
    no distribution, or an end isn't held."""
    if any(e[0] is None for e in box):
        return None
    box = list(box)
    if fn in ('binomial', 'negbin'):
        i = 0 if fn == 'binomial' else 1
        w = wholes(box[i])
        if w is None:
            return None
        box[i] = (Fraction(w[0]), Fraction(w[1]))
    if fn == 'uniform':
        return box if box[0][1] < box[1][0] else None
    for e, (name, holds) in zip(box, D.PARAMS[fn]):
        if holds is not None and not (holds(e[0]) and holds(e[1])):
            return None
    return box


def corners(box):
    return product(*[sorted(set(e)) for e in box])


def sizes_too(fn, box):
    """The boxes a monotone function's hull is taken over: the negative binomial isn't monotone in its size, so each
    whole size of the interval is one."""
    if fn != 'negbin':
        return [box]
    a, b = box[1]
    if b - a > WHOLE:
        raise NotYet('the interval of a negbin over more than 4 096 sizes')
    return [[box[0], (s, s)] + box[2:] for s in (a + i for i in range(int(b - a) + 1))]


def monotone(fn, box, y, f):
    """The points of the hull of f(D, y), f monotone in each parameter and in y (a cdf and what is made of one: every
    family's F falls or rises in each parameter throughout, the negbin's size aside, `sizes_too`)."""
    box = valid(fn, box)
    if box is None or y[0] is None:
        return None
    return [f(D.Dist(fn, c[:-1], ()), c[-1]) for b in sizes_too(fn, box) for c in corners(b + [y])]


def clamp(x, e):
    return min(max(x, e[0]), e[1])


def close(x):
    """A rational within 2^-256 of a real: where a greatest value stands, it changes that value by about 2^-512."""
    if x.ex is not None:
        return x.ex
    lo, hi = x.bounds(256)
    return (lo + hi) / 2


def density(fn, box, y):
    """The points of the hull of a pdf. It rises then falls in each argument alone, so its least value is at a corner of
    the box, or 0 where y may be outside the support; the greatest is found family by family."""
    box = valid(fn, box)
    if box is None or y[0] is None:
        return None
    f = lambda ps, t: D.pdf(D.Dist(fn, ps, ()), t)
    zero = R.const(0)
    if fn == 'normal':
        # phi(d / s) / s with d = |y - m|: falls in d; at one d greatest at s = d
        m, s = box
        d = size(plus(y, neg(m)))
        return [f((Fraction(0), t), d[0]) for t in {clamp(d[0], s), s[0], s[1]}] + \
               [f((Fraction(0), t), d[1]) for t in set(s)]
    if fn == 'uniform':
        a, b = box
        out = [zero] if y[0] < a[1] or y[1] > b[0] else [R.const(1 / (b[1] - a[0]))]
        if y[1] >= a[0] and y[0] <= b[1]:
            # the narrowest one that holds some y
            out.append(R.const(1 / (max(b[0], y[0]) - min(a[1], y[1]))))
        return out
    out = [zero] if y[0] < 0 or y[0] == 0 and fn == 'lognormal' else []
    if y[1] < 0 or y[1] == 0 and fn == 'lognormal':
        return out
    lo = max(y[0], Fraction(0))
    if fn == 'exponential':
        # r e^(-r y): falls in y; at one y greatest at r = 1 / y
        r = box[0]
        return out + [f((t,), lo) for t in {r[0], r[1], clamp(1 / lo, r) if lo else r[1]}] + \
            [f((t,), y[1]) for t in set(r)]
    if fn == 'lognormal':
        # with x = ln y, exp(-(x - m)^2 / 2s^2 - x) / s: at one x greatest at m = x and at s = |x - m|; at one m and s,
        # at x = m - s^2. Both at once only where one of them is an end
        m, s = box
        ys = {y[1]} | ({lo} if lo else set())
        out += [f(c[:2], c[2]) for c in product(sorted(set(m)), sorted(set(s)), sorted(ys))]
        for x in {m[0], m[1]} | {m[0] - t * t for t in set(s)}:
            t = close(R.real_exp(x))
            if lo < t < y[1]:
                ys.add(t)
        for t in sorted(ys):
            x = close(R.real_ln(t))
            c = clamp(x, m)
            out += [f((c, v), t) for v in {s[0], s[1], clamp(abs(x - c), s)}]
        return out
    # gamma: y^(k-1) e^(-y/h) / (G(k) h^k). At one k the greatest is at y = (k-1)h with h least, or at h = y/k with y
    # least. The first falls and the second rises in k, and at one y and h it rises then falls in k (ln G is convex)
    k, h = box
    if lo == 0 and k[0] < 1:
        return None
    out += [f(c[:2], c[2]) for c in corners([k, h, (lo, y[1])])]
    lines = {(lo, h[0]), (y[1], h[0]), (lo, h[1])}
    for t, v in lines:
        if t and k[0] < k[1]:
            out.append(f((clamp(shape_at(t / v), k), v), t))
    out.append(f((k[1], clamp(lo / k[1], h)), lo))
    if k[0] >= 1:
        out.append(f((k[0], h[0]), clamp((k[0] - 1) * h[0], (lo, y[1]))))
    return out


def shape_at(r):
    """The k at which y^(k-1) e^(-y/h) / (G(k) h^k) is greatest, r = y / h: digamma(k) = ln r, by Newton's steps."""
    goal = math.log(r.numerator) - math.log(r.denominator)

    def psi(x):
        s = t = 0.0
        while x < 12:
            s -= 1 / x
            t += 1 / (x * x)
            x += 1
        i = 1 / (x * x)
        s += math.log(x) - 0.5 / x - i * (1 / 12 - i * (1 / 120 - i * (1 / 252 - i * (1 / 240 - i / 132))))
        t += 1 / x + i / 2 + i / x * (1 / 6 - i * (1 / 30 - i * (1 / 42 - i / 30)))
        return s, t
    x = math.exp(goal) + 0.5 if goal > -2 else -1 / (goal + 0.5772156649015329)
    if not 1e-300 < x < 1e300:
        return Fraction(1) if x < 1 else r
    for _ in range(60):
        s, t = psi(x)
        n = x - (s - goal) / t
        n = n if n > 0 else x / 2
        if abs(n - x) <= 1e-15 * x:
            break
        x = n
    return Fraction(x)


def masses(fn, box, y):
    """The points of the hull of a pmf: 0 where y may be no count, and over the counts k of y's interval a function that
    rises then falls in each argument alone, so least at a corner."""
    box = valid(fn, box)
    if box is None or y[0] is None:
        return None
    zero = [R.const(0)]
    w = wholes(y)
    out = zero if y[0] != y[1] or w is None else []
    if w is None or w[1] < 0:
        return zero
    if w[0] < 0:
        out, w = zero, (0, w[1])
    f = lambda ps, k: D.pmf(D.Dist(fn, ps, ()), k)
    if fn == 'poisson':
        # at one k greatest at mean = k, at one mean at k = its whole part; e^-k k^k / k! falls in k
        lam = box[0]
        ks = {w[0], w[1]} | {k for e in lam for k in (math.floor(e), math.ceil(e)) if w[0] <= k <= w[1]}
        return out + [f((t,), k) for k in sorted(ks) for t in {lam[0], lam[1], clamp(Fraction(k), lam)}]
    # each count of the interval, each k: at one of both the greatest is at p = k / n, or at mean = k
    (c, free) = (box[0], box[1]) if fn == 'binomial' else (box[1], box[0])
    if (c[1] - c[0] + 1) * (w[1] - w[0] + 1) > WHOLE:
        raise NotYet('the interval of a %s pmf over more than 4 096 pairs of counts' % fn)
    for i in range(int(c[1] - c[0]) + 1):
        n = c[0] + i
        for k in range(w[0], w[1] + 1):
            top = Fraction(k) if fn == 'negbin' else clamp(k / n, (Fraction(0), Fraction(1))) if n else free[0]
            for t in {free[0], free[1], clamp(top, free)}:
                out.append(f((n, t) if fn == 'binomial' else (t, n), k))
    return out


def chance(fn, box, op, t):
    """The points of the hull of P(X op t)."""
    from .eval2 import real_affine, m_prob
    if t[0] is None or valid(fn, box) is None:
        return None
    if op in ('==', '!='):
        if fn in D.CONTINUOUS:
            return [R.const(op == '!=')]
        ps = masses(fn, box, t)
        return ps if op == '==' else [real_affine(p, -1, 1) for p in ps]
    return monotone(fn, box, t, lambda d, y: _Prob.prob(d, op, y, 'share'))


class _Prob:
    """eval2's P(X op t), which needs no engine."""
    @staticmethod
    def prob(d, op, t, what):
        from . import eval2
        return eval2.m_prob(_Prob, d, op, t, what)

    @staticmethod
    def pmf_real(d, t):
        return D.pmf(d, t)

    @staticmethod
    def real_sub(x, y):
        from . import eval2
        return eval2.m_real_sub(None, x, y)


def means(fn, box):
    """The points of the hull of the mean: monotone in each parameter for every family."""
    box = valid(fn, box)
    return None if box is None else [D.mean(D.Dist(fn, c, ())) for c in corners(box)]


STANDARD = D.Dist('normal', (Fraction(0), Fraction(1)), ())
_normal = {}        # q below 1/2 -> (bits, z), z within 2^-bits of the standard normal's q-quantile


def newton(q, bits, z):
    """The standard normal's q-quantile, q below 1/2, to within 2^-bits: Newton's steps, each doubling the bits, then
    two comparisons that prove it."""
    far, v = max(0, -size_of(q)), bits + 8
    while v > 100:
        # the first guess is a double's: about 50 bits, and a step doubles them
        v = v // 2 + 4
    if z is None:
        z = Fraction(NormalDist().inv_cdf(float(q)) if far < 1000 else -math.sqrt(1.3863 * far))
    one = Fraction(1, 1 << bits)
    while True:
        s = v + far + 16
        lo, hi = R.Phi_q(z, s)
        slope = R.phi_q(z, s)
        gap = Fraction(lo + hi - 2 * round(q * (1 << s)), slope[0] + slope[1])
        z = Fraction(round((z - gap) * (1 << v + 8)), 1 << v + 8)
        if abs(gap) * (1 << v // 2) < 1:
            if v >= bits + 8 and R.compare(D.cdf(STANDARD, z - one), q) < 0 < R.compare(D.cdf(STANDARD, z + one), q):
                return z
            v = max(v, min(2 * v, bits + 8))


def normal_quantile(q):
    """The standard normal's q-quantile as a real."""
    if q == Fraction(1, 2):
        return R.const(0)
    low = min(q, 1 - q)

    def f(W):
        bits, z = _normal.get(low, (0, None))
        if bits < W + 2:
            bits = (W + 65) // 64 * 64
            if len(_normal) > 200000:
                _normal.clear()
            z = newton(low, bits, z)
            _normal[low] = bits, z
        z = z if low == q else -z
        d = Fraction(1, 1 << bits)
        return math.floor((z - d) * (1 << W)), math.ceil((z + d) * (1 << W))
    return R.Real(f, None, 'quantile of normal')


def quantile_real(d, q):
    """quantile(d, q) of a normal, a lognormal or an exponential."""
    from .eval2 import real_affine
    p = d.params
    if d.fn == 'exponential':
        return real_affine(R.real_ln(1 - q), -1 / p[0], 0)
    z = normal_quantile(q)
    if d.fn == 'normal':
        return real_affine(z, p[1], p[0])
    if z.ex is not None:
        return R.real_exp(p[0])

    def f(W):
        V = W + 16
        while True:
            lo, hi = z.bounds(V)
            lo, hi = R.exp_q(p[0] + p[1] * lo, W + 8)[0], R.exp_q(p[0] + p[1] * hi, W + 8)[1]
            if hi - lo < 1 << 9:
                return lo >> 8, -(-hi >> 8)
            V += (hi - lo).bit_length()
    return R.Real(f, None, 'quantile of lognormal')


def quantiles(fn, box, q, step, a=None, b=None):
    """The hull of quantile(a * X + b, q), a not 0: monotone in each parameter, in q, and in a and b, so at the corners.
    A count's quantile is exact; another's is found on the grid step / 2^64, then ± step / 2."""
    from .eval2 import real_affine
    one = (Fraction(1), Fraction(1))
    a, b = a or one, b or (Fraction(0), Fraction(0))
    box = valid(fn, box)
    if box is None or None in (q[0], a[0], b[0]) or a[0] <= 0 <= a[1]:
        return UNB
    ends_at_1 = fn in ("uniform", "binomial") if a[0] > 0 else fn in D.DISCRETE
    if q[0] <= 0 or q[1] > 1 or q[1] == 1 and not ends_at_1:
        return UNB
    counts = fn in D.DISCRETE
    if step is None and not counts and fn != 'uniform':
        raise NotYet('the interval of a quantile of %s with no step' % fn)
    grid = step / (1 << 64) if step is not None else None
    ends = []
    for bx in sizes_too(fn, box):
        for c in corners(bx + [q, a, b]):
            d, qq, x, y = D.Dist(fn, c[:-3], ()), c[-3], c[-2], c[-1]
            if counts:
                ends.append(x * (D.quantile(d, qq) if x > 0 else D.quantile_above(d, qq))[0] + y)
            elif fn == 'uniform':
                p = d.params
                ends.append(x * (p[0] + (qq if x > 0 else 1 - qq) * (p[1] - p[0])) + y)
            elif fn == 'gamma':
                v, e = D.quantile_affine(d, qq, grid, x, y)
                ends += list(e)
            else:
                e = on_grid(real_affine(quantile_real(d, qq if x > 0 else 1 - qq), x, y), grid)
                if e[0] is None:
                    return UNB
                ends += list(e)
    half = step / 2 if step is not None else 0
    return kept((min(ends) - half, max(ends) + half))


def shares(weights, counted):
    """The hull of the sum of the counted weights over the sum of all: rises in each counted one, falls in each other.
    UNB where a weight may be below 0, or all of them 0."""
    if any(w[0] is None or w[0] < 0 for w in weights) or sum(w[0] for w in weights) == 0:
        return UNB
    A = [sum(w[i] for w, c in zip(weights, counted) if c) for i in (0, 1)]
    B = [sum(w[i] for w, c in zip(weights, counted) if not c) for i in (0, 1)]
    return Fraction(A[0], 1) / (A[0] + B[1]) if A[0] else Fraction(0), \
        Fraction(A[1], 1) / (A[1] + B[0]) if A[1] else Fraction(0)


def score(m, s, y, f):
    """The points of the hull of a normal forecast's crps, f(d, s) = s h(d / s), d = |y - m|: it rises in d
    (its slope is 2 Phi(d / s) - 1); at one d its slope in s is 2 phi(d / s) - 1 / sqrt(pi), below 0 then above, 0 at
    s = d / sqrt(ln 2)."""
    if None in (m[0], s[0], y[0]) or s[0] <= 0:
        return None
    d = size(plus(y, neg(m)))
    low = clamp(d[0] / close(R.real_sqrt(close(R.real_ln(Fraction(2))))), s)
    return [f(d[0], t) for t in {low, s[0], s[1]}] + [f(d[1], t) for t in set(s)]
