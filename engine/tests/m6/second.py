"""The second method for § M6's property "every transcendental's printed digits are correct" (BUILD-ORDER § M6; issue
#267). Standard library only; no code and no series of refcore's (tools/refcore/reals.py) or of the engine's kernel.

An enclosure is a pair (lo, hi) of integers at the scale 2^W: lo / 2^W <= the true value <= hi / 2^W. Every operation
rounds outward, so an enclosure holds whatever the precision; a W too small only makes it wide, and the caller doubles
W until it decides. What proves each function:

    exp     Lambert's continued fraction tanh y = y/(1 + y^2/(3 + y^2/(5 + ...))), cut at a level n whose rest lies in
            [2n+1, 2n+1 + y^2] (its elements are positive), and e^(2y) = (1 + tanh y)/(1 - tanh y). No reduction of
            the argument, no squaring, no Taylor series.
    ln      a guess g (from decimal, trusted for nothing), accepted only if e^(g-d) < x < e^(g+d), from e^g.
    pi      the Bailey-Borwein-Plouffe sum: positive terms, the rest below 16^-n.
    Phi     for |z| < 6 the alternating series of the integral of e^(-t^2/2): from the term where its terms fall, the
            rest lies within the next one; from 6 on, Laplace's continued fraction of (1 - Phi)/phi, positive elements.
    P(a,x)  the regularized lower gamma: x^-a times the lower integral is the alternating series sum (-1)^n x^n/(n!(a+n)),
            the rest within the next term once n > x; Gamma(a) is that integral to a far X plus an upper one bounded
            by X^a e^-X / (X - a + 1), or X^(a-1) e^-X for a < 1.
    x^(p/q) decided in whole numbers alone: (v - u/2)^q < x^p < (v + u/2)^q (`power_side`); exp(q ln x) only where an
            enclosure is wanted.

refcore uses Taylor with squaring, the atanh series, Machin's arctangents, the all-positive series for Phi and for the
gamma, and Stirling; the engine's kernel likewise (its G1 plan, 2026-12-21).

    python3 -I -B engine/tests/m6/second.py    -> its self-check: known values, and enclosures at two precisions meet
"""
import functools
import math
import sys
from decimal import Decimal, localcontext
from fractions import Fraction as F

sys.set_int_max_str_digits(0)


def iv(q, W):
    """The rational q enclosed."""
    q = F(q)
    a, r = divmod(q.numerator << W, q.denominator)
    return a, a + (1 if r else 0)


def lower(a, W):
    return F(a[0], 1 << W)


def upper(a, W):
    return F(a[1], 1 << W)


def add(a, b):
    return a[0] + b[0], a[1] + b[1]


def sub(a, b):
    return a[0] - b[1], a[1] - b[0]


def mul(a, b, W):
    p = (a[0] * b[0], a[0] * b[1], a[1] * b[0], a[1] * b[1])
    return min(p) >> W, -((-max(p)) >> W)


def div(a, b, W):
    if b[0] <= 0:
        raise ArithmeticError('a divisor not shown positive')
    p = ((a[0] << W, b[0]), (a[0] << W, b[1]), (a[1] << W, b[0]), (a[1] << W, b[1]))
    return min(n // d for n, d in p), max(-((-n) // d) for n, d in p)


def narrow(a, V, W):
    """An enclosure at the scale 2^V, at the coarser 2^W."""
    return a[0] >> (V - W), -((-a[1]) >> (V - W))


def exp(x, W):
    x = F(x)
    if x == 0:
        return 1 << W, 1 << W
    size = abs(x)
    if x <= -W:                                 # 0 < e^x <= e^-W < 2^-W
        return 0, 1
    V = W + 24 + (0 if x < 0 else 3 * math.ceil(size))
    one = 1 << V
    y = iv(size / 2, V)
    y2 = mul(y, y, V)
    top = float(size) / 2
    n, bits = 1, 0.0
    while bits < V + 3 * float(size) + 8:       # where to cut: it decides the width alone, the rest is enclosed
        n += 1
        bits += max(0.0, 2 * (math.log2(2 * n + 1) - math.log2(max(top, 1e-300))))
    k = (2 * n + 1) * one, (2 * n + 1) * one + y2[1]
    for j in range(n - 1, -1, -1):
        odd = (2 * j + 1) * one
        k = odd + (y2[0] << V) // k[1], odd - (-(y2[1] << V) // k[0])       # both positive
    t = div(y, k, V)
    above, below = (one + t[0], one + t[1]), (one - t[1], one - t[0])
    return narrow(div(above, below, V) if x > 0 else div(below, above, V), V, W)


def ln(x, W):
    x = F(x)
    if x <= 0:
        raise ValueError('ln of a number not above 0')
    if x == 1:
        return 0, 0
    with localcontext() as c:
        c.prec = W // 3 + 24
        c.Emax, c.Emin = 10 ** 9, -10 ** 9
        g = F(Decimal(x.numerator).ln() - Decimal(x.denominator).ln())
    d = F(1, 1 << (W + 2))
    B = W + 16 + max(0, x.denominator.bit_length() - x.numerator.bit_length() + 1)
    e = exp(g, B)                               # e^(g-d) < e^g (1 - d/2) and e^g (1 + d) < e^(g+d), for 0 < d < 1
    if not (upper(e, B) * (1 - d / 2) < x < lower(e, B) * (1 + d)):
        raise ArithmeticError('the guess for ln isn\'t proven')
    return iv(g - d, W)[0], iv(g + d, W)[1]


def ln_of(a, W):
    """ln of an enclosure of a positive number."""
    return ln(lower(a, W), W)[0], ln(upper(a, W), W)[1]


def exp_of(a, W):
    lo, hi = exp(lower(a, W), W)
    w = a[1] - a[0]
    if w > 1 << W:
        return lo, exp(upper(a, W), W)[1]
    return lo, hi + ((hi * w) >> (W - 1)) + 1   # e^w <= 1 + 2w for 0 <= w <= 1


_PI = {}


def pi(W):
    if W not in _PI:
        V = W + 16
        lo = hi = 0
        n = V // 4 + 2
        for k in range(n):
            t = iv((F(4, 8 * k + 1) - F(2, 8 * k + 4) - F(1, 8 * k + 5) - F(1, 8 * k + 6)) / 16 ** k, V)
            lo, hi = lo + t[0], hi + t[1]
        _PI[W] = narrow((lo, hi + 1), V, W)
    return _PI[W]


def sqrt(a, W):
    """The root of an enclosure."""
    return math.isqrt(a[0] << W), math.isqrt(a[1] << W) + 1


def phi(z, W):
    """The normal density."""
    z = F(z)
    return div(exp(-z * z / 2, W), sqrt(add(pi(W), pi(W)), W), W)


def Phi(z, W):
    z = F(z)
    if z == 0:
        return 1 << (W - 1), 1 << (W - 1)
    if z < 0:
        p = Phi(-z, W)
        return (1 << W) - p[1], (1 << W) - p[0]
    if z >= 6:
        V = W + 16
        n = int((V * 0.7 / float(z)) ** 2 / 8) + 20
        zi = iv(z, V)
        k = zi[0], zi[1] + div(((n + 1) << V, (n + 1) << V), zi, V)[1]
        for j in range(n, 0, -1):
            k = add(zi, div((j << V, j << V), k, V))
        q = div(phi(z, V), k, V)
        return narrow(((1 << V) - q[1], (1 << V) - q[0]), V, W)
    V = W + 24 + int(float(z) ** 2)
    t = s = iv(z, V)
    z2 = iv(z * z / 2, V)
    n = 0
    while True:
        n += 1
        t = mul(t, z2, V)
        t = t[0] // n, -((-t[1]) // n)
        u = t[0] // (2 * n + 1), -((-t[1]) // (2 * n + 1))
        s = add(s, u) if n % 2 == 0 else sub(s, u)
        if n > z * z and u[1] <= 2:
            break
    q = div((s[0] - 2, s[1] + 2), sqrt(add(pi(V), pi(V)), V), V)
    return narrow(((1 << (V - 1)) + q[0], (1 << (V - 1)) + q[1]), V, W)


def _lower_sum(a, x, V):
    """x^-a times the integral of t^(a-1) e^-t from 0 to x."""
    t = 1 << V, 1 << V
    xi = iv(x, V)
    s = iv(1 / a, V)
    n = 0
    while True:
        n += 1
        t = mul(t, xi, V)
        t = t[0] // n, -((-t[1]) // n)
        d = a + n
        u = t[0] * d.denominator // d.numerator, -((-t[1] * d.denominator) // d.numerator)
        s = add(s, u) if n % 2 == 0 else sub(s, u)
        if n > x and u[1] <= 2:
            return s[0] - 2, s[1] + 2


@functools.lru_cache(maxsize=256)
def _gamma_far(a, W):
    """(X, V, X^-a Gamma(a) enclosed at 2^V)."""
    X = F(max(int(W * 0.7) + 10, int(2 * a) + 10))
    V = W + 40 + int(3.2 * X) + int(abs(float(a)) * max(1.0, math.log2(float(X))))
    s = _lower_sum(a, X, V)
    rest = upper(exp(-X, V), V) / (X - a + 1 if a >= 1 else X)
    return X, V, (s[0], s[1] + iv(rest, V)[1])


def P(a, x, W):
    a, x = F(a), F(x)
    if x <= 0:
        return 0, 0
    X, V, whole = _gamma_far(a, W)
    if x > X:                                    # 1 - P = Gamma(a, x)/Gamma(a), bounded above, by 0 below
        q = div(iv(upper(exp(a * F(math.ceil(x / X)) - x, V), V), V), whole, V)
        return narrow((max(0, (1 << V) - q[1]), 1 << V), V, W)
    V2 = V + int(3 * float(x))
    part = narrow(_lower_sum(a, x, V2), V2, V)
    e = exp_of(mul(iv(a, V), ln(x / X, V), V), V)
    return narrow(div(mul(e, part, V), whole, V), V, W)


def gamma_density(a, x, W):
    """x^(a-1) e^-x / Gamma(a), at x > 0."""
    a, x = F(a), F(x)
    X, V, whole = _gamma_far(a, W)
    e = exp_of(sub(mul(iv(a - 1, V), ln(x, V), V), add(mul(iv(a, V), ln(X, V), V), iv(x, V))), V)
    return narrow(div(e, whole, V), V, W)


def poisson_mass(k, m, W):
    """e^-m m^k / k!: a rational times e^-m."""
    c = F(m) ** k / math.factorial(k)
    V = W + max(0, c.numerator.bit_length() - c.denominator.bit_length()) + 8
    return narrow(mul(exp(-F(m), V), iv(c, V), V), V, W)


def poisson_cdf(k, m, W):
    c = sum((F(m) ** j / math.factorial(j) for j in range(k + 1)), F(0))
    V = W + max(0, c.numerator.bit_length() - c.denominator.bit_length()) + 8
    return narrow(mul(exp(-F(m), V), iv(c, V), V), V, W)


def crps_normal(z, W):
    """The score of a standard normal forecast at the outcome z: z(2 Phi - 1) + 2 phi - 1/sqrt(pi)."""
    V = W + 8 + max(0, int(math.log2(abs(float(z)) + 1)) + 1)
    one = 1 << V
    p = Phi(z, V)
    t = mul(iv(z, V), (2 * p[0] - one, 2 * p[1] - one), V)
    f = phi(z, V)
    return narrow(sub(add(t, (2 * f[0], 2 * f[1])), div((one, one), sqrt(pi(V), V), V)), V, W)


def power(x, q, W):
    """x^q at rationals x > 0 and q, an enclosure."""
    V = W + 16 + max(0, int(float(q) * math.log2(float(x))) + 1)
    return narrow(exp_of(mul(iv(q, V), ln(x, V), V), V), V, W)


def power_side(x, q, t):
    """The sign of x^q - t for x > 0, in whole numbers alone."""
    q, t = F(q), F(t)
    if t <= 0:
        return 1
    if q < 0:
        return power_side(1 / F(x), -q, t)
    a, b = F(x) ** q.numerator, t ** q.denominator
    return (a > b) - (a < b)


def self_check():
    known = {
        'exp 1': (exp(1, 200), '2.718281828459045235360287471352662497757247093699959574966967'),
        'ln 2': (ln(2, 200), '0.693147180559945309417232121458176568075500134360255254120680'),
        'pi': (pi(200), '3.141592653589793238462643383279502884197169399375105820974944'),
        'Phi 1.96': (Phi(F(196, 100), 200), None),
        'P(2, 1) = 1 - 2/e': (P(2, 1, 200), sub((1 << 200, 1 << 200), mul((2 << 200, 2 << 200), exp(-1, 200), 200))),
        'P(1/2, 2) = 2 Phi(2) - 1': (P(F(1, 2), 2, 200), tuple(2 * v - (1 << 200) for v in Phi(2, 200))),
        'poisson_cdf(3, 2) = 1 - P(4, 2)': (poisson_cdf(3, 2, 200), sub((1 << 200, 1 << 200), P(4, 2, 200))),
    }
    bad = 0
    for name, (got, want) in known.items():
        ok = got[0] <= got[1] and got[1] - got[0] < 1 << 40
        if isinstance(want, str):
            w = F(want)
            ok = ok and lower(got, 200) <= w + F(1, 10 ** 59) and upper(got, 200) >= w - F(1, 10 ** 59)
        elif want is not None:
            ok = ok and got[0] <= want[1] and want[0] <= got[1]
        bad += not ok
        if not ok:
            print('FAIL %s' % name)
    calls = {
        'exp': lambda i, W: exp(F(i * 37 - 900, 41), W), 'ln': lambda i, W: ln(F(i * 37, 41), W),
        'Phi': lambda i, W: Phi(F(i * 9 - 200, 41), W), 'phi': lambda i, W: phi(F(i * 7, 41), W),
        'P': lambda i, W: P(F(i * 13, 41), F(i * 11, 41), W), 'crps': lambda i, W: crps_normal(F(i * 7 - 90, 41), W),
        'gamma_density': lambda i, W: gamma_density(F(i * 13, 41), F(i * 11, 41), W),
        'poisson_mass': lambda i, W: poisson_mass(i, F(i * 17, 13), W),
        'power': lambda i, W: power(F(i * 37, 41), F(i - 20, 7), W),
    }
    n = 0
    for name, f in calls.items():
        for i in range(1, 41):
            a, b = f(i, 100), f(i, 260)             # the finer lies in the coarser's reach, both hold the value
            fine = narrow(b, 260, 100)
            n += 1
            if not (a[0] <= fine[1] and fine[0] <= a[1]) or b[1] - b[0] > 1 << 90:
                bad += 1
                print('FAIL %s at %d: %s bits wide' % (name, i, (b[1] - b[0]).bit_length()))
    print('m6/second.py: %d known values, %d enclosures at two precisions, %d wrong' % (len(known), n, bad))
    return 1 if bad else 0


if __name__ == '__main__':
    sys.exit(self_check())
