"""The small texts of m7/constructs/ answered a second time (issue #289; MILESTONE-M7.md). Standard library only.

Each text of constructs/ is written here again as a short Python model, from L §5.16 and the text itself, never from an
engine's run; courses.py enumerates its courses and this file draws its paths (SHA-256 of `address|seed|path`). An ask
is one of:

    mean, share, quant      a query by its courses: the figure, `n of m courses`, the horizon
    Closed(figure)          a query in closed form: the figure alone, and its horizon
    Paths(...)              an estimate: the figure, its standard error, the paths `where` left, the horizon
    Replay(...)             a `path p` line: its value and every sample it read, each with its u, in canonical order
    Refused(code), HOLE     what the line prints in place of a figure
    a number, a key, a day  a figure of its own; a list, a line of several

`--check` holds every figure, count, horizon, standard error and sample the stored vectors print to these: a vector of
vectors.refcore, or where the text says otherwise its answer in spec.vectors. An ask that isn't here (`explain`,
`diff`, `solve`, a load refusal, a bound) is counted: refcore's bytes and T's reading of the text are its witnesses.

    python3 -I -B engine/tests/m7/constructs.py --check       -> exit 1 if a stored answer isn't its model's
    python3 -I -B engine/tests/m7/constructs.py --self-test   -> plants a wrong digit in every stored figure, one course
                                                                 too many, a horizon a day late: each must be caught
"""
import collections
import datetime
import functools
import hashlib
import math
import os
import re
import statistics
import sys
from fractions import Fraction as F

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import courses as C  # noqa: E402

Key = collections.namedtuple('Key', 'pos name')
HOLE = 'a hole'
NORM = statistics.NormalDist()


class Closed:
    def __init__(self, value, horizon=None):
        self.value, self.horizon = value, horizon


class Refused:
    def __init__(self, code):
        self.code = code


class Courses:
    def __init__(self, kind, value, where=None, q=None):
        self.kind, self.value, self.where, self.q = kind, value, where, q


class Paths:
    def __init__(self, query, n, seed):
        self.query, self.n, self.seed = query, n, seed


class Replay:
    def __init__(self, value, seed, path):
        self.value, self.seed, self.path = value, seed, path


def mean(value, where=None):
    return Courses('mean', value, where)


def share(value, where=None):
    return Courses('share', value, where)


def quant(value, q, where=None):
    return Courses('quantile', value, where, q)


def figure(query):
    """The figure of a query alone, as a query inside a larger expression gives it."""
    return C.query(query.kind, query.value, query.where, query.q)[0]


# -- the draws of a path ---------------------------------------------------------------------------------------------

def uniform_of(address, seed, path):
    k = int.from_bytes(hashlib.sha256(('%s|%s|%s' % (address, seed, path)).encode()).digest()[:8], 'big')
    return F(2 * k + 1, 2 ** 65)


class Path(C.Luck):
    """One path: a draw is its distribution's quantile at the address's u."""

    def __init__(self, seed, path):
        super().__init__({})
        self.seed, self.path, self.seen = seed, path, {}

    def draw(self, at, dist, day=None):
        self.days.add(day)
        u = uniform_of(at, self.seed, self.path)
        value = dist(u) if callable(dist) else next(v for v, a, b in C.places(dist) if a < u <= b)
        self.seen.setdefault((at, value), (day, u))
        return value


def near(x, step):
    """x rounded to the step, a decimal of a function no fraction gives (x is a float, never within 1e-9 of a tie)."""
    n = x / step
    if abs(n - math.floor(n) - 0.5) < 1e-7:
        raise AssertionError('too near a tie: %r' % x)
    return F(math.floor(n + 0.5)) * F(str(step))


def cumulated(chance):
    """The quantile function of a count from its chances."""
    def at(u):
        k, below = 0, chance(0)
        while below < u:
            k += 1
            below += chance(k)
        return k
    return at


def bisect(cdf, u, hi=200.0):
    lo = 0.0
    for _ in range(200):
        mid = (lo + hi) / 2
        lo, hi = (mid, hi) if cdf(mid) < u else (lo, mid)
    return (lo + hi) / 2


normal = lambda m, sd, step: lambda u: near(m + sd * NORM.inv_cdf(float(u)), step)  # noqa: E731
lognormal = lambda m, sd, step: lambda u: near(math.exp(m + sd * NORM.inv_cdf(float(u))), step)  # noqa: E731
even = lambda a, b, step: lambda u: C.half_up(a + (b - a) * u, F(str(step)))  # noqa: E731
exponential = lambda rate, step: lambda u: near(-math.log(1 - float(u)) / rate, step)  # noqa: E731
gamma2 = lambda scale, step: lambda u: near(  # noqa: E731  (shape 2)
    bisect(lambda x: 1 - math.exp(-x) * (1 + x), float(u)) * scale, step)
poisson = lambda rate: cumulated(lambda k: math.exp(-rate) * rate ** k / math.factorial(k))  # noqa: E731
negbin = lambda mean_, size: cumulated(  # noqa: E731  (mean, dispersion: variance mean + mean²/size)
    lambda k: float(math.gamma(k + size) / (math.factorial(k) * math.gamma(size))) * (size / (size + mean_)) ** size
    * (mean_ / (size + mean_)) ** k)


def standard_error(query, values):
    """The standard error of an estimate over the paths' values (L §5.16), a float, or None for `none`."""
    n = len(values)
    if query.kind == 'share':
        s = F(sum(1 for v in values if v), n)
        return math.sqrt(s * (1 - s) / n)
    if n == 1 or not isinstance(values[0], (int, F)):
        return None
    if query.kind == 'mean':
        m = F(sum(values)) / n
        return math.sqrt(sum((v - m) ** 2 for v in values) / (n - 1) / n)
    m = -(-F(query.q) * n // 1)  # ⌈q·N⌉

    def below(x):  # I_x(m, N − m + 1): at least m of N uniforms at or below x
        return sum(math.comb(n, k) * x ** k * (1 - x) ** (n - k) for k in range(int(m), n + 1))
    edge = [below(F(i, n)) for i in range(n + 1)]
    xs = sorted(values)
    c1 = sum((edge[i + 1] - edge[i]) * xs[i] for i in range(n))
    c2 = sum((edge[i + 1] - edge[i]) * xs[i] ** 2 for i in range(n))
    return math.sqrt(c2 - c1 ** 2)


# -- a walk ----------------------------------------------------------------------------------------------------------

def plus(day, n):
    return (datetime.date.fromisoformat(day) + datetime.timedelta(n)).isoformat()


class Walk:
    """The movements of one course in booking order: `moves` is [(name, day, what)], in the order of a day's bookings;
    `day` a day or a function that draws it, `what(balances)` the changes [(place, amount)] it books, or None where
    the movement doesn't exist."""

    def __init__(self, opening, moves):
        self.opening, self.moves, self.known = opening, moves, {}

    def run(self, until=None, name=None):
        """(balances, {name: changes}) after day `until`, or as far as the booking of `name`."""
        if (until, name) in self.known:
            return self.known[until, name]
        dated = [(d() if callable(d) else d, i, n, what) for i, (n, d, what) in enumerate(self.moves)
                 if callable(d) or until is None or d <= until]
        held, booked = dict(self.opening), {}
        for day, _, n, what in sorted(dated, key=lambda m: m[:2]):
            if until is not None and day > until:
                break
            booked[n] = what(held)
            for place, amount in booked[n] or ():
                held[place] = held.get(place, F(0)) + amount
            if n == name:
                break
        self.known[until, name] = held, booked
        return held, booked

    def bal(self, place, day):
        return self.run(until=day)[0][place]

    def flows(self, place, first, last):
        held, booked = self.run(until=last)
        return sum(a for n, d, _ in self.moves for p, a in (booked.get(n) or ())
                   if p == place and first <= (d() if callable(d) else d) <= last)

    def leg(self, name):
        return self.run(name=name)[1][name]


# -- the texts -------------------------------------------------------------------------------------------------------

TEXTS = {}


def text(name):
    def keep(f):
        TEXTS[name] = f
        return f
    return keep


Q = C.coin('0.25')
H2 = C.coin('0.5')
SURE = C.coin(1)
DIE = C.coin('0.5', 2)
E = F('2.718')
MONTHS = ['2026-%02d' % m for m in range(1, 13)]


def drawn(name, dist, day=None):
    """`name[key]` as a function of a course and a key."""
    return lambda k, *key: k.draw(name + ('[%s]' % ', '.join(map(str, key)) if key else ''), dist, day)


def need(x):
    if x is None:
        raise C.Hole()
    return x


def over(a, b):
    if b == 0:
        raise C.Refused('RUN-DIV')
    return F(a) / b


def fail(code):
    raise C.Refused(code)


@text('closed/mean')
def _():
    c, d = drawn('coin', Q), drawn('die', C.coin('0.4', 5))
    m = lambda f: Closed(figure(mean(f)))  # noqa: E731
    return {'a_sum': m(lambda k: 2 * c(k, 1) - c(k, 2) + 1), 'b_twice': m(lambda k: 2 * c(k, 1)),
            'c_minus': m(lambda k: -d(k)), 'd_over': m(lambda k: F(d(k), 2)), 'e_zero': Closed(0), 'f_hole': HOLE,
            'g_div': Refused('RUN-DIV'), 'h_terms': F(3, 4), 'i_inside': 2, 'j_pair': [Closed(2), Closed(F(1, 4))],
            'k_plus': HOLE}


@text('closed/quantile')
def _():
    c = drawn('coin', Q)
    lot = ((Key(1, 'low'), 3), (Key(2, 'high'), 1))
    fails = lambda q: negbin(4, 2)(float(q))  # noqa: E731
    top = lambda q: next(-k for k in range(400, -1, -1)  # noqa: E731  (the smallest -k with P(-X <= -k) >= q)
                         if sum(negative(4, 2, j) for j in range(k)) <= 1 - F(q))
    z = NORM.inv_cdf(0.9)
    return {'a_at': Closed(figure(quant(c, '0.75'))), 'b_past': Closed(figure(quant(c, '0.76'))),
            'c_top': Closed(1), 'd_zero': Refused('RUN-DOMAIN'), 'e_over': Refused('RUN-DOMAIN'), 'f_hole': HOLE,
            'g_count': Closed(fails('0.9')), 'h_minus': Closed(top('0.9')), 'i_minusat': Closed(top(F(8, 9))),
            'j_twice': Closed(2 * next(k for k in range(400) if sum(negative(4, 2, j) for j in range(k + 1)) >= F(8, 9))
                              + 1), 'k_norm': Closed(z), 'l_normminus': Closed(z), 'm_normform': Closed(2 * z + 1),
            'n_key': [Closed(figure(quant(lambda k: k.draw('lot', lot), q))) for q in ('0.75', '0.8')],
            'o_notop': Refused('RUN-DOMAIN'), 'p_minustop': Closed(0)}


def negative(mean_, size, k):
    """P(negbin(mean, size) = k), exact, for a whole size."""
    p = F(size, size + mean_)
    return math.comb(k + size - 1, k) * p ** size * (1 - p) ** k


@text('closed/share')
def _():
    n = [negative(4, 2, k) for k in range(3)]
    most = lambda x: NORM.cdf(x)  # noqa: E731
    s = lambda *x: [Closed(v) for v in x]  # noqa: E731
    return {'a_eq': s(F(1, 4), F(3, 4)), 'b_least': s(1 - n[0] - n[1], 1 - sum(n)), 'c_most': s(sum(n), n[0] + n[1]),
            'd_minus': s(1 - n[0] - n[1], 1 - sum(n)), 'e_turned': s(1 - sum(n), sum(n)), 'f_mass': Closed(float(n[2])),
            'g_between': Closed(0), 'h_form': Closed(F(1, 4)), 'i_norm': Closed(1 - most(2)), 'j_half': Closed(0.5),
            'k_point': Closed(0.0), 'l_hole': HOLE}


@text('closed/forms')
def _():
    return {'a_cdf': [F(3, 4), F(3, 4)], 'b_minus': [F(1, 4), 1], 'c_pmf': [F(3, 4), 0], 'd_pdf': [F(1, 8), 0],
            'e_pdfnorm': NORM.pdf(0) / 2, 'f_def': F(3, 4), 'g_zero': F(1), 'i_known': NORM.cdf(2)}


@text('closed/dates')
def _():
    a, b = '2026-03-31', '2026-09-30'
    return {'a_first': Closed(F(1, 4), a), 'b_second': Closed(F(1, 2), b),
            'c_def': mean(lambda k: k.draw('dated', H2, b)),
            'd_def': mean(lambda k: k.draw('dated', H2, b) + k.draw('coin[1]', Q)),
            'e_seen': [Closed(1), Closed(F(1, 4))], 'f_before': Closed(F(1, 4)), 'g_onday': Closed(1),
            'h_asif': F(3, 4)}


@text('closed/worlds')
def _():
    noon = '2026-06-30'
    return {'a_axis': {'tight': Closed(F(1, 4)), 'loose': Closed(F(1, 2))},
            'b_sum': {'tight': Closed(F(1, 2)), 'loose': Closed(F(3, 4))}, 'c_one': Closed(F(1, 2)),
            'd_dist': Closed(F(1, 2)), 'e_unread': Closed(F(1, 4)), 'f_scenario': Closed(F(1, 2), noon),
            'i_def': mean(lambda k: k.draw('sco', H2, noon)), 'h_cond': Closed(F(1, 2))}


@text('closed/missing')
def _():
    bad = Refused('RUN-PARAM')
    return {'a_mean': HOLE, 'b_share': HOLE, 'c_quantile': HOLE, 'd_sum': HOLE, 'e_zero': HOLE, 'f_wrong': bad,
            'g_wrongshare': bad, 'h_both': bad, 'i_cdf': HOLE, 'j_bothturned': bad, 'k_plain': Refused('RUN-DIV'),
            'l_courses': bad}


@text('closed/units')
def _():
    z = NORM.inv_cdf(0.9)
    m = lambda x: Closed(F(x))  # noqa: E731
    return {'a_mean': m(100), 'b_quantile': Closed(100 + 10 * z), 'c_rate': [m(4), m(7)],
            'd_share': Closed(NORM.cdf(1)), 'e_times': m('2.5'), 'f_top': m(10), 'g_against': m('0.25'),
            'h_money': m(110)}


@text('closed/rounded')
def _():
    p = 1 / math.e
    m = math.exp(0.5)
    return {'a_mean': Closed(p), 'b_sum': Closed(p + 0.25), 'c_share': Closed(p), 'd_times': Closed(math.e / 4),
            'e_against': Closed(F(1, 4)), 'f_logn': Closed(m), 'g_logntwice': Closed(2 * m)}


@text('closed/views')
def _():
    return {'a_ok': 'ok', 'j_clause': Closed(F(1, 4))}


@text('closed/nested')
def _():
    c, d = drawn('coin', Q), drawn('die', C.coin('0.4', 5))
    return {'a_off': Closed(0), 'b_times': Closed(F(1, 2)), 'c_above': Closed(F(1, 4)), 'd_same': Closed(F(1, 4)),
            'e_level': Closed(figure(quant(d, '0.25'))), 'f_two': Closed(F(1, 4) + figure(quant(lambda k: c(k, 2), '0.8')))}


@text('courses/count')
def _():
    c, d = drawn('coin', Q), drawn('die', DIE)
    three = (1, 2, 3)
    return {
        'a_and': share(lambda k: c(k, 1) == 1 and c(k, 2) == 1), 'b_or': share(lambda k: c(k, 1) == 1 or c(k, 2) == 1),
        'c_any': share(lambda k: any(c(k, i) == 1 for i in three)),
        'd_all': share(lambda k: all(c(k, i) == 1 for i in three)),
        'e_if': mean(lambda k: d(k) if c(k, 1) == 1 else c(k, 2)), 'f_same': mean(lambda k: c(k, 1) * c(k, 1)),
        'g_times': mean(lambda k: c(k, 1) * c(k, 2)), 'h_max': mean(lambda k: max(c(k, 1), c(k, 2), d(k))),
        'i_sum': mean(lambda k: sum([c(k, i) for i in three])), 'j_count': mean(lambda k: sum([c(k, i) == 1 for i in three])),
        'k_two': share(lambda k: c(k, 1) > c(k, 2)), 'l_ifhole': mean(lambda k: c(k, 1) * 1),
        'm_not': share(lambda k: not (c(k, 1) == 1 and d(k) == 2)), 'n_in': share(lambda k: d(k) in (1, 2)),
        'o_sumwhere': mean(lambda k: sum([d(k) for i in three if c(k, i) == 1 and i < 2]))}


@text('courses/where')
def _():
    c, d = drawn('coin', Q), drawn('die', DIE)
    total = lambda k: c(k, 1) + c(k, 2) + d(k)  # noqa: E731
    one = lambda k: c(k, 1) == 1  # noqa: E731
    return {
        'a_one': mean(total, one), 'b_both': mean(total, lambda k: one(k) and c(k, 2) == 1),
        'c_either': mean(total, lambda k: c(k, 2) == 1 or one(k)), 'd_quantile': quant(total, '0.75', one),
        'e_turned': share(one, lambda k: total(k) > 2), 'f_self': mean(lambda k: c(k, 1), one),
        'g_known': mean(lambda k: c(k, 1), lambda k: True), 'h_plain': [mean(lambda k: 2, one), share(lambda k: True, one)],
        'i_empty': Refused('RUN-EMPTY'), 'j_never': Refused('RUN-EMPTY'), 'k_hole': HOLE, 'l_holelate': HOLE,
        'm_refused': Refused('RUN-DIV'),
        'n_spared': mean(lambda k: over(1, 0) if one(k) else d(k), lambda k: c(k, 1) == 0),
        'o_sparedhole': mean(lambda k: need(None) if one(k) else d(k), lambda k: c(k, 1) == 0)}


@text('courses/faults')
def _():
    c = drawn('coin', Q)
    bad = lambda k: fail('RUN-PARAM') if c(k, 1) == 1 else k.draw('bad', C.coin(0))  # noqa: E731
    return {
        'a_first': Refused('RUN-DOMAIN'), 'b_turned': Refused('RUN-DOMAIN'), 'c_holes': HOLE, 'd_both': Refused('RUN-DIV'),
        'e_bothturned': Refused('RUN-DIV'), 'f_param': Refused('RUN-PARAM'),
        'g_paramspared': mean(bad, lambda k: c(k, 1) == 0), 'h_or': share(lambda k: c(k, 1) == 1 or bad(k) == 1),
        'i_orturned': Refused('RUN-PARAM'), 'j_none': Refused('RUN-NONE'),
        'k_any': 'by hand', 'l_all': 'by hand'}


@text('courses/dates')
def _():
    a, b = '2026-03-31', '2026-09-30'
    keys = [Key(i + 1, n) for i, n in enumerate(('low', 'mid', 'high'))]
    first, second = tuple(zip(keys, (1, 2, 1))), tuple(zip(keys, (0, 0, 1)))
    a26, a27 = drawn('dated', Q, a), drawn('dated', H2, b)
    k26, k27 = drawn('keyed', first, a), drawn('keyed', second, b)
    return {
        'a_above': share(lambda k: a27(k) > a26(k)), 'b_below': share(lambda k: a26(k) > a27(k)),
        'c_sum': mean(lambda k: a26(k) + a27(k)), 'd_times': mean(lambda k: a27(k) * a26(k)),
        'e_one': mean(lambda k: a26(k) * a26(k)), 'f_law': mean(lambda k: a27(k) + a26(k)),
        'g_keys': mean(lambda k: k27(k).pos - k26(k).pos), 'k_keysame': share(lambda k: k27(k) == k26(k)),
        'h_where': share(lambda k: a26(k) == 1, lambda k: a27(k) == 1),
        'i_first': share(lambda k: a26(k) == 1 or a27(k) == 1), 'j_never': share(lambda k: a27(k) == 1 or a26(k) == 1)}


@text('courses/cuts')
def _():
    up, down = Key(1, 'up'), Key(2, 'down')
    dists = {'start': ((up, 1), (down, 0)), 'down': ((up, 0), (down, 1)),
             up: ((up, 7), (down, 3)), down: ((up, 4), (down, 6))}
    c1, c2 = drawn('coin[1]', SURE), drawn('coin[2]', Q)
    was = drawn('coin[1]', Q)

    def chain(k, y, seen):
        d = dists['start'] if y == 2026 else dists['down'] if seen and y == 2027 else dists[chain(k, y - 1, seen)]
        return k.draw('chain[%d]' % y, d, '%d-01-01' % y)
    is_up = lambda y, seen: share(lambda k: chain(k, y, seen) == up)  # noqa: E731
    return {
        'a_sum': mean(lambda k: c1(k) + was(k)), 'b_more': share(lambda k: c1(k) > was(k)),
        'c_known': mean(lambda k: c1(k) * c2(k)), 'd_then': mean(lambda k: was(k) * c2(k)), 'e_chain': is_up(2028, True),
        'f_chainthen': is_up(2028, False), 'h_onday': is_up(2028, True), 'i_start': is_up(2026, True),
        'g_agree': share(lambda k: chain(k, 2028, True) == chain(k, 2028, False))}


@text('courses/worlds')
def _():
    noon = '2026-06-30'
    was, new, c = drawn('sco', Q, noon), drawn('sco', H2, noon), drawn('coin', Q)
    tight, loose = drawn('ax', Q), drawn('ax', H2)
    key = lambda r, d: drawn('byax[%s]' % r, d)  # noqa: E731
    return {
        'a_more': share(lambda k: new(k) > was(k)), 'b_sum': mean(lambda k: was(k) + new(k)),
        'c_in': mean(lambda k: new(k) * c(k)), 'e_readings': share(lambda k: loose(k) > tight(k)),
        'f_keyed': share(lambda k: key('loose', H2)(k) > key('tight', Q)(k)),
        'g_pin': mean(lambda k: c(k) + k.draw('coin', H2)), 'h_pinned': share(lambda k: c(k) > k.draw('coin', SURE)),
        'i_param': share(lambda k: loose(k) > tight(k)), 'j_with': mean(lambda k: k.draw('coin', H2) ** 2),
        'k_axis': {'tight': mean(lambda k: tight(k) ** 2), 'loose': mean(lambda k: loose(k) ** 2)}}


@text('courses/nested')
def _():
    c, d = drawn('coin', Q), drawn('die', DIE)
    total = lambda k: c(k, 1) + c(k, 2) + d(k)  # noqa: E731
    one = lambda k: c(k, 1) == 1  # noqa: E731
    m, top = figure(mean(total)), figure(quant(total, 1))
    m1, pair = figure(mean(total, one)), figure(mean(lambda k: c(k, 1) * c(k, 2)))
    level = figure(share(lambda k: c(k, 1) * c(k, 2) == 0))
    half = figure(share(lambda k: total(k) > F(1, 2)))
    deep = figure(mean(lambda k: total(k) * half))
    return {
        'a_above': share(lambda k: total(k) > m), 'b_apart': mean(lambda k: c(k, 1) if d(k) > pair else 0),
        'c_inner': mean(total, lambda k: total(k) > m1), 'd_outer': share(lambda k: total(k) == top, one),
        'e_level': quant(total, level), 'f_deep': share(lambda k: total(k) > deep),
        'g_plus': figure(mean(lambda k: total(k) ** 2)) - m * m, 'h_hole': HOLE,
        'i_unread': HOLE, 'j_refused': Refused('RUN-DIV'), 'k_empty': Refused('RUN-EMPTY')}


@text('courses/chain')
def _():
    dist = {1: Q, 2: Q, 3: SURE}
    c = lambda k, i: k.draw('coin[%d]' % i, dist[i])  # noqa: E731
    size, n = drawn('size', H2), drawn('n', DIE)

    def grown(k, i):
        return F(c(k, 1)) if i == 1 else grown(k, i - 1) / 2 + c(k, i)
    slots = lambda k: sum([size(k, s) for s in range(1, n(k) + 1)])  # noqa: E731
    return {'a_first': mean(lambda k: next(i for i in (1, 2, 3) if c(k, i) == 1)), 'b_grown': mean(lambda k: grown(k, 3)),
            'c_slots': mean(slots), 'd_least': share(lambda k: slots(k) == n(k))}


@text('courses/order')
def _():
    late, early = drawn('a_late', H2, '2026-09-30'), drawn('b_early', H2, '2026-03-31')
    none = drawn('c_none', H2)
    return {'a_dates': Refused('RUN-DIV'), 'b_turned': Refused('RUN-DIV'), 'c_undated': Refused('RUN-DIV'),
            'd_count': mean(lambda k: max(late(k), early(k), none(k)))}


@text('courses/keys')
def _():
    keys = [Key(i + 1, n) for i, n in enumerate(('low', 'mid', 'high'))]
    lot, c = drawn('lot', tuple(zip(keys, (3, 1, 1)))), drawn('coin', Q)
    worth = {'low': 1, 'mid': 2, 'high': 5}
    m = figure(mean(lambda k: worth[lot(k).name]))
    return {'a_worth': mean(lambda k: worth[lot(k).name]),
            'b_key': [quant(lot, q, lambda k: c(k) == 1) for q in ('0.6', '0.61')],
            'c_above': Closed(F(2, 5)), 'd_same': share(lambda k: worth[lot(k).name] > m)}


@text('courses/datevals')
def _():
    keys = [Key(i + 1, n) for i, n in enumerate(('low', 'mid', 'high'))]
    lot, day = drawn('lot', tuple(zip(keys, (3, 1, 1)))), {'low': '2026-09-01', 'mid': '2026-03-01', 'high': '2026-05-01'}
    told = lambda k: day[lot(k).name]  # noqa: E731
    return {'a_before': share(lambda k: told(k) < '2026-06-01'), 'b_dates': quant(told, '0.4'),
            'c_past': quant(told, '0.41'), 'd_top': quant(told, 1)}


def crps(value, y):
    """The weighted sample's score, E|X − y| − E|X − X'|/2, over the courses."""
    runs = C.every(value)
    return Tagged(sum(c * abs(v - y) for c, v, _ in runs) -
                  sum(c * d * abs(v - w) for c, v, _ in runs for d, w, _ in runs) / 2, len(runs))


Tagged = collections.namedtuple('Tagged', 'value courses horizon', defaults=(None,))


@text('courses/score')
def _():
    c, d = drawn('coin', Q), drawn('die', DIE)
    return {'a_fact': crps(d, 1), 'b_sum': crps(lambda k: c(k) + d(k), 2), 'c_norm': Refused('RUN-COURSES')}


@text('courses/zero')
def _():
    c = drawn('coin', Q)
    return {'a_quantile': quant(lambda k: 0 * c(k), '0.5'), 'b_share': share(lambda k: 0 * c(k) >= 0),
            'c_def': share(lambda k: 0 * c(k) >= 0), 'd_defq': quant(lambda k: 0 * c(k) + 1, '0.5'),
            'e_norm': Refused('RUN-COURSES'), 'f_literal': share(lambda k: 0 * c(k) >= 0)}


@text('courses/edge')
def _():
    mean_square = lambda n: F((n + 1) * (2 * n + 1), 6)  # noqa: E731
    top = F(sum(max(a, b) for a in range(1, 1001) for b in range(1, 101)), 100000)
    return {'a_edge': Tagged(mean_square(100000), 100000), 'b_past': Refused('RUN-COURSES'),
            'c_two': Tagged(top, 100000), 'd_twopast': Refused('RUN-COURSES')}


@text('courses/limit')
def _():
    big, coin = drawn('big', H2), drawn('coin', H2)
    past = Refused('RUN-COURSES')
    return {'a_many': past, 'b_hole': past, 'c_where': past, 'g_named': past, 'h_turned': past, 'l_inner': past,
            'd_sure': Tagged(20, 1), 'e_any': share(lambda k: any(big(k, i) == 1 for i in range(1, 21))),
            'f_seventeen': 'by hand', 'i_beforefault': past, 'j_afterfault': past, 'k_spared': mean(lambda k: 0, lambda k: coin(k) == 0),
            'm_closed': 'by hand'}


@text('courses/money')
def _():
    c = drawn('coin', Q)
    cost = lambda k: C.half_up(F('10.01') * (c(k, 1) + c(k, 2)) / 2, F('0.01'))  # noqa: E731
    top = figure(quant(cost, 1))
    return {'a_mean': mean(cost), 'b_quantile': quant(cost, '0.9'), 'd_share': share(lambda k: cost(k) > 0),
            'f_top': share(lambda k: cost(k) == top)}


# -- walks

def sales(k, days, amount, name='rain', dist=Q, dated=False, target='konto'):
    """[(sale, its day, what it books)] for months in order: `amount * rain[m]` to the target."""
    def one(m, day):
        d = dist[m] if isinstance(dist, dict) else dist
        return ('sale[%s]' % m, day, lambda held: [(target, F(amount) * k.draw('%s[%s]' % (name, m), d, day if dated else None))])
    return [one(day[:7], day) for day in days]


def on(day, months=12):
    return ['%s-%02d' % (m, day) for m in MONTHS[:months]]


@text('walks/balance')
def _():
    def book(k, bill=30):
        def sweep(day):
            return ('sweep[%s]' % day[:7], day,
                    lambda h: [('konto', 220 - h['konto']), ('sav', h['konto'] - 220)] if h['konto'] > 220 else None)
        return Walk({'konto': F(200), 'sav': F(0), 'tin': F(50)}, sales(k, on(10, 4), 100) + [sweep(d) for d in on(20, 4)] +
                    [('bills[%s]' % d[:7], d, lambda h: [('konto', F(-bill))]) for d in on(25, 4)])
    b = lambda place, day: lambda k: k_walk(k, book).bal(place, day)  # noqa: E731
    rain = drawn('rain', Q)
    konto, sav = lambda d: b('konto', d), lambda d: b('sav', d)
    span = [plus('2026-01-01', i) for i in range(90)]
    mid = figure(quant(sav('2026-02-28'), '0.5'))

    def moved(k):
        booked = k_walk(k, book).run(until='2026-02-28')[1]
        return sum(max(a for _, a in booked[n]) if len(booked[n]) > 1 else abs(booked[n][0][1])
                   for n in booked if n.endswith('2026-02]') and booked[n])

    def counted(k):
        booked = k_walk(k, book).run(until='2026-01-31')[1]
        return sum(1 for n in booked if booked[n] and any(a != 0 for _, a in booked[n]))
    return {
        'a_before': mean(konto('2026-01-09')), 'b_day': mean(konto('2026-01-10')),
        'c_march': [mean(konto('2026-03-31')), mean(sav('2026-03-31'))],
        'd_share': share(lambda k: sav('2026-03-31')(k) > 0), 'e_quantile': quant(konto('2026-03-31'), '0.9'),
        'f_off': mean(lambda k: konto('2026-03-24')(k) - konto('2026-02-28')(k)),
        'g_flows': mean(lambda k: k_walk(k, book).flows('sav', '2026-02-01', '2026-02-28')),
        'h_where': mean(konto('2026-02-28'), lambda k: rain(k, '2026-01') == 1),
        'i_wherebal': share(lambda k: konto('2026-04-30')(k) < 170, lambda k: konto('2026-01-31')(k) < 180),
        'j_other': mean(b('tin', '2026-02-28')), 'k_any': share(lambda k: any(konto(d)(k) < 170 for d in span)),
        'l_least': mean(lambda k: min(konto(d)(k) for d in span)),
        'm_level': share(lambda k: sav('2026-02-28')(k) > mid),
        'n_if': mean(lambda k: konto('2026-04-30')(k) if rain(k, '2026-01') == 1 else 0),
        'o_later': mean(lambda k: konto('2026-01-31')(k) if rain(k, '2026-04') == 1 else 0),
        'p_asif': mean(lambda k: konto('2026-02-28')(k) - book(k, 0).bal('konto', '2026-02-28')),
        'q_moves': mean(moved), 'r_count': mean(counted), 's_nofield': 'by hand', 't_field': 'by hand'}


def k_walk(k, book):
    """The course's one walk, made once."""
    return k.memo.setdefault(book, book(k))


@text('walks/start')
def _():
    def book(k):
        return Walk({'konto': F(100)}, sales(k, on(10, 2), 100))
    b = lambda day: mean(lambda k: k_walk(k, book).bal('konto', day))  # noqa: E731
    return {'a_first': b('2026-01-09'), 'b_end': b('2026-01-10'), 'c_second': b('2026-02-09'), 'd_eve': b('2026-02-09'),
            'e_nolist': b('2026-03-09'), 'f_nolistend': Refused('RUN-COURSES'), 'g_eve': b('2026-03-09')}


@text('walks/leg')
def _():
    def book(k):
        return Walk({'konto': F(100)}, sales(k, on(10, 3), 100))
    leg = lambda m: lambda k: k_walk(k, book).leg('sale[%s]' % m)[0][1]  # noqa: E731
    jan = mean(lambda k: k_walk(k, book).flows('konto', '2026-01-01', '2026-01-31'))
    return {'a_first': mean(leg('2026-01')), 'b_second': mean(leg('2026-02')),
            'c_share': share(lambda k: leg('2026-01')(k) > 0), 'd_flows': jan, 'e_sum': jan, 'f_last': Refused('RUN-COURSES')}


@text('walks/dayread')
def _():
    slip = drawn('slip', Q)
    day = lambda k: plus('2026-01-05', 30 * slip(k))  # noqa: E731
    return {'a_day': share(lambda k: day(k) > '2026-01-31'), 'b_leg': mean(lambda k: 8 + 8 * slip(k)),
            'c_balance': mean(lambda k: 100 - (8 if day(k) <= '2026-01-31' else 0)), 'd_replay': Replay(day, 1, 2)}


@text('walks/busy')
def _():
    def book(k):
        fair = '2026-01-10'
        one = lambda i: lambda h: [('konto', F(100) * k.draw('coin[%d]' % i, Q))]  # noqa: E731
        return Walk({'konto': F(100)}, [(n, fair, one(i + 1)) for i, n in enumerate(('first', 'second', 'third'))])
    leg = lambda n: mean(lambda k: k_walk(k, book).leg(n)[0][1])  # noqa: E731
    return {'a_first': leg('first'), 'b_second': leg('second'), 'c_third': leg('third'),
            'd_day': mean(lambda k: k_walk(k, book).bal('konto', '2026-01-10'))}


@text('walks/observed')
def _():
    def book(k):
        return Walk({'konto': F(100)}, [('b1', '2026-01-10', lambda h: [('konto', F(70))])] + sales(k, on(10, 3)[1:], 100))
    b = lambda day: lambda k: k_walk(k, book).bal('konto', day)  # noqa: E731
    return {'a_january': mean(b('2026-01-31')), 'b_february': mean(b('2026-02-28')),
            'c_flows': mean(lambda k: k_walk(k, book).flows('konto', '2026-01-01', '2026-01-31') +
                            100 * k.draw('rain[2026-03]', Q)), 'd_path': Replay(b('2026-02-28'), 1, 4)}


@text('walks/beside')
def _():
    def book(k):
        return Walk({'konto': F(100)}, sales(k, on(10, 2), 100))
    b = lambda k, day='2026-01-31': k_walk(k, book).bal('konto', day)  # noqa: E731
    c = drawn('coin', H2)
    return {'a_def': mean(lambda k: b(k) + 100 * c(k)), 'bal': mean(lambda k: b(k) + 100 * c(k)),
            'flows': mean(lambda k: 100 * c(k) + b(k) - 100), 'share': share(lambda k: 100 * c(k) < b(k)),
            'quantile': quant(lambda k: 100 * c(k) + b(k), '0.9'),
            'count': mean(lambda k: c(k) + (1 if b(k) > 100 else 0)), 'known': mean(lambda k: 100 * c(k) + b(k, '2026-01-09'))}


@text('walks/day')
def _():
    slip, coin = drawn('slip', DIE), drawn('coin', H2)

    def book(k):
        return Walk({'konto': F(100)}, [('late', lambda: plus('2026-01-10', 30 * slip(k)), lambda h: [('konto', F(-8) * (coin(k) + 1))])])
    b = lambda day: mean(lambda k: k_walk(k, book).bal('konto', day))  # noqa: E731
    due = lambda k: plus('2026-01-10', 30 * slip(k))  # noqa: E731
    return {'a_before': b('2026-01-09'), 'b_first': b('2026-01-10'), 'c_second': b('2026-02-09'), 'd_all': b('2026-03-31'),
            'f_flows': 'by hand', 'g_count': 'by hand', 'h_pinned': Tagged(100, 1), 'i_replay': Replay(due, 1, 2)}


@text('walks/exists')
def _():
    c = drawn('coin', H2)
    day = lambda i: plus('2026-01-01', 10 * i)  # noqa: E731
    came = lambda k: [day(i) for i in (1, 2, 3) if c(k, i) == 1]  # noqa: E731
    first = lambda k: (datetime.date.fromisoformat(min(came(k))) - datetime.date(2026, 1, 1)).days if came(k) else 0  # noqa: E731
    return {'a_count': mean(lambda k: len(came(k))), 'b_part': mean(lambda k: c(k, 1)),
            'c_def': mean(lambda k: len(came(k)) + c(k, 2)), 'd_wait': mean(first),
            'e_any': share(lambda k: any(d > '2026-01-15' for d in came(k))), 'f_replay': Replay(lambda k: len(came(k)), 1, 2)}


@text('walks/floor')
def _():
    r = drawn('rain', Q)

    def tin(k, n):
        held = F(50)
        for m in MONTHS[:n]:
            held -= 30 * r(k, m)
            if held < 0:
                raise C.Refused('RUN-PLACE')
        return held
    both = lambda k: tin(k, 2)  # noqa: E731
    return {'a_january': mean(lambda k: tin(k, 1)), 'b_february': Refused('RUN-PLACE'),
            'c_dry': mean(both, lambda k: r(k, '2026-01') == 0),
            'd_once': mean(both, lambda k: r(k, '2026-01') + r(k, '2026-02') <= 1),
            'e_other': mean(lambda k: 10 + 30 * r(k, '2026-01') * r(k, '2026-02')), 'f_leg': mean(lambda k: 30 * r(k, '2026-01')),
            'g_paths': Paths(mean(both), 3, 2), 'h_refusedpath': Refused('RUN-PLACE')}


@text('walks/holeday')
def _():
    c = drawn('coin', Q)
    return {'a_mean': HOLE, 'b_never': HOLE, 'c_pinned': mean(lambda k: 100 - c(k)), 'd_path': HOLE,
            'e_other': mean(lambda k: 100 + c(k))}


@text('walks/known')
def _():
    jan, feb = drawn('rain[2026-01]', Q), drawn('rain[2026-02]', Q)
    early = lambda k: 100 + 100 * jan(k)  # noqa: E731
    return {'a_before': mean(early), 'b_after': HOLE, 'c_january': mean(early), 'd_fact': [Closed(1), Closed(0)],
            'e_then': mean(lambda k: early(k) + 100 * feb(k)), 'f_later': HOLE, 'g_paths': HOLE,
            'h_both': share(lambda k: k.draw('rain[2026-01]', SURE) > jan(k))}


@text('walks/adjust')
def _():
    r, c = drawn('rain[2026-01]', Q), drawn('coin', H2)
    owed = lambda k: 100 - 100 * r(k)  # noqa: E731  (what it is by then, less what was booked)
    both = lambda k: owed(k) + 100 * c(k)  # noqa: E731
    return {'a_alone': mean(owed), 'b_beside': mean(both), 'c_def': mean(both), 'd_count': mean(lambda k: 1 - r(k)),
            'e_share': share(lambda k: owed(k) > 0), 'f_path': 'by hand', 'g_defpath': 'by hand',
            'h_paths': Paths(mean(both), 40, 1), 'defmean': mean(owed)}


@text('walks/react')
def _():
    def book(k):
        react = lambda m, day: ('react', day, lambda h: [('tin', F(20))] if k.draw('rain[%s]' % m, H2, m + '-10') == 1 else None)  # noqa: E731,E501
        return Walk({'tin': F(0)}, [react(m, m + '-10') for m in MONTHS[:2]])
    b = lambda day: lambda k: k_walk(k, book).bal('tin', day)  # noqa: E731
    return {'a_onday': mean(b('2026-02-28')), 'b_early': Refused('RUN-FUTURE'), 'c_none': Tagged(0, 1),
            'd_path': Refused('RUN-FUTURE'), 'e_replay': Replay(b('2026-02-28'), 1, 1), 'f_later': mean(b('2026-01-31'))}


@text('walks/horizon')
def _():
    def book(k):
        return Walk({'konto': F(100)}, sales(k, on(10, 4), 100, dist=H2, dated=True))
    b = lambda day: lambda k: k_walk(k, book).bal('konto', day)  # noqa: E731
    r = lambda k, m: k.draw('rain[%s]' % m, H2, m + '-10')  # noqa: E731
    return {'a_march': mean(b('2026-03-31')), 'b_early': mean(b('2026-01-05')),
            'c_if': mean(lambda k: b('2026-01-31' if r(k, '2026-01') == 1 else '2026-04-30')(k)),
            'd_where': mean(lambda k: r(k, '2026-02'), lambda k: r(k, '2026-04') == 1),
            'e_two': [Closed(F(1, 2), '2026-03-10'), Closed(F(1, 2), '2026-04-10')], 'f_paths': Paths(mean(b('2026-03-31')), 9, 1),
            'g_pinned': Tagged(100, 1, '2026-03-10')}


@text('walks/loads')
def _():
    return {'a_untouched': 50}


# -- draws, paths and pins

@text('draws/each')
def _():
    keys = [Key(i + 1, n) for i, n in enumerate(('low', 'mid', 'high'))]
    d = {'a_norm': normal(3, 2, 0.001), 'b_logn': lognormal(0, 1, 0.001), 'c_unif': even(-1, 1, '0.001'),
         'd_expo': exponential(2, 0.001), 'e_gamm': gamma2(3, 0.001), 'f_pois': poisson(2.5), 'g_bino': C.coin('0.25', 5),
         'h_negb': negbin(3, 2), 'i_disc': tuple(zip(keys, (1, 0, 2)))}
    one = lambda *names: lambda k: [k.draw(n, d[n]) for n in names] if len(names) > 1 else k.draw(names[0], d[names[0]])  # noqa: E731,E501
    out = {'only_' + n[2:]: Replay(one(n), 3, 4) for n in d}
    out.update({'j_other': Replay(one(*d), 3, 5), 'k_seed': Replay(one(*d), 4, 4),
                'l_far': Replay(one('a_norm', 'c_unif', 'g_bino', 'i_disc'), 0, 100000),
                'm_mean': [Paths(mean(one(n)), 25, 7) for n in ('a_norm', 'c_unif', 'f_pois', 'h_negb')]})
    return out


@text('draws/address')
def _():
    u = even(0, 1, '0.01')
    r = lambda *at: Replay((lambda k: [k.draw(a, u) for a in at]) if len(at) > 1 else (lambda k: k.draw(at[0], u)), 3, 4)  # noqa: E731,E501
    return {'a_plain': r('k_plain', 'k_int[2]'), 'b_dates': r('k_day[2026-02-03]', 'k_mon[2026-02]', 'k_fis[2026]'),
            'c_money': r('k_mny[1.00 PLN]'), 'd_two': r('k_two[2, high]', 'k_two[2, low]'), 'e_thing': r('k_thing[ann]'),
            'f_open': r('k_open[f1]')}


def three_draws():
    """The texts paths/stats and paths/replay: two coins and a lot of two keys."""
    lot = ((Key(1, 'low'), 3), (Key(2, 'high'), 1))
    c, l_ = drawn('coin', Q), drawn('lot', lot)
    return c, l_, lambda k: c(k, 1) + c(k, 2) + l_(k).pos


@text('paths/stats')
def _():
    c, lot, total = three_draws()
    one = lambda k: c(k, 1) == 1  # noqa: E731
    p = lambda q, n=7, s=5: Paths(q, n, s)  # noqa: E731
    big = share(lambda k: total(k) > 2)
    m = figure(mean(total))
    return {
        'a_mean': p(mean(total)), 'b_quantile': p(quant(total, '0.5')), 'c_share': p(big),
        'd_where': [p(mean(total, one)), p(share(lambda k: c(k, 2) == 1, one))],
        'e_wherequantile': p(quant(total, '0.5', one)), 'f_one': [p(mean(total), 1), p(quant(total, '0.5'), 1), p(big, 1)],
        'g_empty': Refused('RUN-EMPTY'), 'h_ends': [p(quant(total, 1)), p(quant(total, '0.01'))],
        'i_rounded': 'by hand', 'j_level': Refused('RUN-DOMAIN'), 'k_levelhole': HOLE, 'l_known': 3, 'm_sum': 'by hand',
        'n_nested': p(share(lambda k: total(k) > m), 30, 1), 'o_check': 'by hand', 'p_same': p(mean(lambda k: 2, one)),
        'q_key': p(quant(lot, '0.5'))}


@text('paths/error')
def _():
    u, price = drawn('unif', even(0, 1, '0.01')), drawn('price', normal(100, 10, 0.01))
    q = lambda f, level, n, s=1: Paths(quant(f, level), n, s)  # noqa: E731
    return {'a_two': q(u, '0.5', 2), 'b_twenty': [q(u, x, 20) for x in ('0.05', '0.5', '0.95')], 'c_forty': q(u, '0.25', 40, 2),
            'd_money': [q(price, '0.9', 20), Paths(mean(price), 20, 1)], 'e_all': q(u, 1, 20)}


@text('paths/faults')
def _():
    c = drawn('coin', Q)
    one = lambda k, i=1: c(k, i) == 1  # noqa: E731
    hole = lambda k: need(None) if one(k) else need(None) if one(k, 2) else 0  # noqa: E731
    both = lambda k: need(None) if one(k) else over(1, 0) if one(k, 2) else 0  # noqa: E731
    two = lambda k: fail('RUN-DOMAIN') if one(k) else over(1, 0)  # noqa: E731
    p = lambda f, s=3, w=None: Paths(mean(f, w), 9, s)  # noqa: E731
    return {'a_holes': p(hole), 'b_both': p(both), 'c_lowest': p(two), 'd_lowestother': p(two, 8), 'e_pair': [p(both), p(hole)],
            'f_spared': p(hole, 3, lambda k: c(k, 1) == 0), 'g_none': p(lambda k: fail('RUN-NONE') if one(k) else 0),
            'h_replay': Replay(two, 8, 1), 'i_replayhole': Replay(hole, 3, 1), 'j_replaynext': Replay(hole, 3, 2)}


@text('paths/replay')
def _():
    c, lot, total = three_draws()
    a, b = '2026-03-31', '2026-09-30'
    r = lambda f: Replay(f, 3, 4)  # noqa: E731
    return {
        'a_total': r(total), 'b_parts': r(lambda k: [lot(k), c(k, 2), total(k), c(k, 1)]),
        'c_order': r(lambda k: [k.draw('dated', H2, b), k.draw('z_early', H2, a), c(k, 1)]),
        'e_unread': r(lambda k: c(k, 1) == 1 and c(k, 2) == 1), 'h_known': r(lambda k: 4),
        'k_percent': r(lambda k: k.draw('rate', normal(4, 1, 0.01)))}


@text('paths/walk')
def _():
    def book(k):
        def sweep(day):
            return ('sweep[%s]' % day[:7], day,
                    lambda h: [('konto', 120 - h['konto']), ('sav', h['konto'] - 120)] if h['konto'] > 120 else None)
        return Walk({'konto': F(100), 'sav': F(0)}, sales(k, on(10, 3), 100) + [sweep(d) for d in on(20, 3)])
    b = lambda place, day: lambda k: k_walk(k, book).bal(place, day)  # noqa: E731
    p = lambda q: Paths(q, 50, 1)  # noqa: E731
    sav = b('sav', '2026-03-31')
    r = lambda k: k.draw('rain[2026-01]', Q)  # noqa: E731
    return {
        'a_pair': [p(mean(b('konto', '2026-03-31'))), p(mean(sav))], 'b_share': p(share(lambda k: sav(k) >= 150)),
        'c_where': p(mean(b('sav', '2026-02-28'), lambda k: r(k) == 1)), 'd_replay': Replay(sav, 1, 3),
        'e_replayone': Replay(b('konto', '2026-01-15'), 1, 1),
        'f_flows': Replay(lambda k: k_walk(k, book).flows('konto', '2026-02-01', '2026-02-28'), 1, 3),
        'g_leg': Replay(lambda k: k_walk(k, book).leg('sale[2026-01]')[0][1], 1, 1),
        'h_count': Replay(lambda k: sum(1 for w in k_walk(k, book).run(until='2026-01-31')[1].values() if w), 1, 1)}


@text('paths/worlds')
def _():
    noon = '2026-06-30'
    was, new = drawn('sco', Q, noon), drawn('sco', H2, noon)
    tight, loose = drawn('ax', Q), drawn('ax', H2)
    return {
        'a_axis': {'tight': Paths(mean(tight), 100, 1), 'loose': Paths(mean(loose), 100, 1)},
        'b_replay': {'tight': Replay(tight, 1, 2), 'loose': Replay(loose, 1, 2)},
        'c_never': Paths(share(lambda k: was(k) > new(k)), 100, 1), 'd_more': Paths(share(lambda k: new(k) > was(k)), 100, 1),
        'g_cuts': Paths(share(lambda k: k.draw('coin[1]', SURE) > k.draw('coin[1]', Q)), 40, 1), 'h_in': Paths(mean(new), 40, 1)}


def at_u(dist, u):
    """The outcome a pinned uniform picks."""
    return next(v for v, a, b in C.places(dist) if a < F(u) <= b)


@text('pins/sample')
def _():
    c = drawn('coin', Q)
    m = figure(mean(lambda k: c(k, 1)))
    one = lambda x: Tagged(x, 1)  # noqa: E731
    return {
        'a_one': mean(lambda k: 1 + c(k, 2)), 'b_star': one(1), 'c_starlast': one(1), 'd_both': mean(lambda k: c(k, 1) + 1),
        'e_u': one(at_u(Q, '0.6')), 'f_udist': one(at_u(H2, '0.6')), 'g_uedge': one(at_u(Q, '0.75')),
        'h_upast': one(at_u(Q, '0.7500001')), 'i_utwo': one(0), 'j_norm': one(0), 'k_normu': 'by hand',
        'l_paths': Paths(mean(lambda k: 1 + c(k, 2)), 9, 1), 'm_replay': Replay(lambda k: 1 + c(k, 2), 1, 2),
        'n_unread': mean(lambda k: c(k, 2) * 1), 'o_hole': HOLE, 'p_refused': Refused('RUN-DIV'),
        'q_refusedunread': mean(lambda k: c(k, 2)), 'r_key': [one(0), one(1)], 's_nested': one(2), 't_dist': one(1),
        'u_outside': one(7), 'v_mean': mean(lambda k: m + c(k, 2)), 'w_holeunread': mean(lambda k: c(k, 2))}


@text('pins/layers')
def _():
    one = Tagged(1, 1)
    return {'a_innerwide': one, 'b_plain': one, 'c_with': one, 'd_innernarrow': one, 'e_u': one, 'f_mixed': Tagged(0, 1),
            'g_other': one}


@text('pins/worlds')
def _():
    b = '2026-09-30'
    up = {'up': 7, 'down': 4}
    y = lambda k, last: k.draw('chain[2028]', ((1, up[last]), (0, 10 - up[last])), '2028-01-01')  # noqa: E731
    first = lambda k: k.draw('chain[2027]', (('up', 7), ('down', 3)), '2027-01-01')  # noqa: E731
    return {'a_known': Tagged(0, 1), 'b_cuts': Tagged(1 + at_u(Q, '0.8'), 1), 'c_cutsu': Tagged(1 + at_u(Q, '0.7'), 1),
            'd_chain': share(lambda k: y(k, 'down') == 1), 'e_dates': 'by hand', 'f_datesu': 'by hand',
            'g_axis': {'tight': Tagged(at_u(Q, '0.6'), 1), 'loose': Tagged(at_u(H2, '0.6'), 1)},
            'h_where': share(lambda k: y(k, first(k)) == 1, lambda k: first(k) == 'down')}


@text('pins/decision')
def _():
    keep, start, half = 180, 200, 50

    def run(pin=None, chance=half):
        def book(k):
            r = lambda m: pin if pin is not None and m == '2026-01' else k.draw('rain[%s]' % m, H2, m + '-10')  # noqa: E731
            put = lambda m, more: lambda h: [('konto', -(h['konto'] + more - keep)), ('sav', h['konto'] + more - keep)]  # noqa: E731
            sale = lambda m: lambda h: [('konto', F(100) * r(m))]  # noqa: E731
            return Walk({'konto': F(start), 'sav': F(0)}, [
                ('put1', '2026-01-05', put('2026-01', chance)), ('sale1', '2026-01-10', sale('2026-01')),
                ('put2', '2026-02-05', put('2026-02', half)), ('sale2', '2026-02-10', sale('2026-02'))])
        return book
    b = lambda place, day, *w: lambda k, bk=run(*w): k_walk(k, bk).bal(place, day)  # noqa: E731
    jan, seen = '2026-01-31', '2026-01-10'
    return {'a_free': mean(b('sav', jan)), 'b_pinned': Tagged(figure(mean(b('sav', jan, 1))), 1, seen),
            'c_where': mean(b('sav', jan), lambda k: k.draw('rain[2026-01]', H2, '2026-01-10') == 1),
            'd_u': Tagged(70, 1, seen), 'e_dist': Tagged(figure(mean(b('sav', jan, 1, 100))), 1, seen),
            'f_sale': Tagged(figure(mean(b('konto', jan, 1))), 1, seen), 'g_after': mean(b('sav', '2026-02-28', 1)),
            'h_path': Replay(lambda k: 70, 1, 1)}


@text('pins/future')
def _():
    return {'a_free': Refused('RUN-FUTURE'), 'b_pinned': Refused('RUN-FUTURE'), 'c_onday': Tagged(20, 1, '2026-01-10')}


# -- the clause

@text('clause/line')
def _():
    r = drawn('rain', Q)
    three = MONTHS[:3]

    def p(k, opened, each):
        """konto at the end of March: a sale before the projection's day as drawn, one on it or after by the clause."""
        return 200 + sum([100 * (r(k, m) if m + '-10' < opened else each) for m in three])
    m, top = F(1, 4), 1
    free = lambda k: p(k, '2027', 0)  # noqa: E731
    late, year = '2026-02-15', '2026-01-01'
    return {
        'a_mean': 275, 'b_high': 500, 'c_low': 200, 'd_free': mean(free), 'e_known': mean(lambda k: p(k, year, m)),
        'f_later': mean(lambda k: p(k, late, m)), 'g_onday': 'by hand', 'h_dayafter': mean(lambda k: p(k, '2026-01-11', m)),
        'i_online': mean(lambda k: p(k, late, m)), 'j_both': mean(lambda k: p(k, late, top)), 'k_nolook': mean(free),
        'l_beside': share(lambda k: p(k, late, m) >= free(k)), 'm_level': HOLE, 'n_zero': Refused('RUN-DOMAIN'),
        'p_check': 'ok', 'q_pinned': 350, 'r_paths': Paths(mean(lambda k: p(k, late, m)), 40, 1),
        's_replay': Replay(lambda k: p(k, late, m), 1, 3), 't_sample': 'by hand'}


@text('clause/decision')
def _():
    def run(at, first=Q):
        """`at` the day of the month `put_by` looks ahead from: 20 (the sale has come) or 1 (it is open)."""
        def book(k):
            r = lambda m: k.draw('rain[%s]' % m, first if m == '2026-01' else Q)  # noqa: E731
            chance = lambda m: sum(F(v) * w for v, w in (first if m == '2026-01' else Q))  # noqa: E731

            def put(m):
                def what(h):
                    now = h['konto']
                    least = now if at > 3 else min(now, now + 100 * chance(m))
                    x = max(F(0), C.half_up(least, F('0.01')) - 150)
                    return [('konto', -x), ('sav', x)]
                return what
            sale = lambda m: lambda h: [('konto', F(100) * r(m))]  # noqa: E731
            return Walk({'konto': F(200), 'sav': F(0)},
                        [('put' + m, '%s-%02d' % (m, at), put(m)) for m in MONTHS[:3]] +
                        [('sale' + m, m + '-03', sale(m)) for m in MONTHS[:3]])
        return book
    b = lambda place, day, *w: lambda k, bk=run(*w): k_walk(k, bk).bal(place, day)  # noqa: E731
    feb = '2026-02-28'
    late = b('sav', feb, 20)

    def h_def(k):
        h = k_walk(k, late.__defaults__[0]).run(until='2026-02-20')
        return h[0]['konto'] - sum(a for p, a in h[1]['put2026-02'] if p == 'konto') + 100 * k.draw('rain[2026-01]', Q)
    return {'a_first': mean(b('sav', '2026-01-31', 20)), 'b_second': [mean(late), mean(b('konto', feb, 20))],
            'c_early': mean(b('sav', feb, 1)), 'd_top': quant(b('sav', '2026-03-31', 20), 1), 'e_paths': Paths(mean(late), 40, 1),
            'f_replay': Replay(lambda k: [late(k), 150], 1, 2), 'g_dist': mean(b('sav', feb, 20, SURE)), 'h_def': mean(h_def)}


@text('clause/around')
def _():
    return {'a_neither': Refused('RUN-FUTURE'), 'b_online': 'by hand', 'c_level': 'by hand', 'd_plain': 70,
            'e_path': Refused('RUN-FUTURE')}


@text('clause/missing')
def _():
    r = lambda k, m, d=Q: k.draw('rain[%s]' % m, d, m + '-10')  # noqa: E731
    jan, mar = '2026-01', '2026-03'
    none = C.coin(0)
    whole = lambda k: 100 + 100 * (r(k, jan) + r(k, '2026-02', none) + r(k, mar))  # noqa: E731
    return {'a_clause': HOLE, 'b_before': 125, 'c_mean': HOLE, 'd_meanbefore': mean(lambda k: 100 + 100 * r(k, jan)),
            'e_filled': mean(whole), 'f_wrong': Refused('RUN-PARAM'), 'g_wrongmean': Refused('RUN-PARAM'),
            'h_horizon': 'by hand'}


# -- against the stored vectors --------------------------------------------------------------------------------------

NUM = r'-?\d[\d \u00a0\u202f]*(?:\.\d+)?(?:/\d[\d \u00a0\u202f]*)?'
ONE = re.compile(r'(?:(?P<n>\d+) of (?P<of>\d+), )?(?P<about>≈ )?(?P<v>' + NUM + r'|[a-z_]\w*|\d{4}-\d\d-\d\d)(?: (?:PLN|%))?'
                 r'(?: \(' + NUM + r'\)(?: PLN| %)?)?(?: ± (?P<e>' + NUM + r')(?: (?:PLN|%))?)?(?: \((?P<tag>[^()]*)\))?$')
TAG = re.compile(r'(?:(?:exact; )?(?:(?P<kept>\d+) of )?(?P<all>\d+) courses; |standard error (?P<se>[\d.]+|none); '
                 r'(?:(?P<left>\d+) of )?(?P<paths>\d+) paths; |(?P<only>\d+) paths; )?horizon (?P<h>none|\d{4}-\d\d-\d\d)$')
SAMPLE = re.compile(r'  sample: (?P<at>[^=]+) = (?P<v>.*?) \(u = (?P<u>[\d.]+)(?: \([\d.]+\))?\)$')


class Wrong(Exception):
    pass


def want(ok, what):
    if not ok:
        raise Wrong(what)


def split(s):
    """The members of a printed tuple."""
    if not s.startswith('('):
        return [s]
    out, depth, word = [], 0, ''
    for ch in s[1:-1]:
        depth += (ch == '(') - (ch == ')')
        word += ch
        if ch == ' ' and depth == 0 and word.endswith(', ') and not re.fullmatch(r'\d+ of \d+, ', word):
            out.append(word[:-2])
            word = ''
    return out + [word]


def same_value(m, x):
    """Whether the printed value is x: equal, or for a rounded one or a float, within its bound."""
    v = m.group('v')
    if isinstance(x, bool):
        return v == ('true' if x else 'false')
    if isinstance(x, Key):
        return v == x.name
    if isinstance(x, str):
        return v == x
    if not re.fullmatch(NUM, v):
        return False
    v = C.number(v)
    if isinstance(x, float):
        return abs(float(v) - x) <= float(C.number(m.group('e') or '0')) * 1.0001 + 1e-9
    return v == x


def hold(printed, x):
    """One printed member against what the model gives."""
    if isinstance(x, Refused):
        return want(printed.startswith('refused: ' + x.code), 'refused %s' % x.code)
    if x is HOLE:
        return want(printed.startswith('?"'), 'a hole')
    want(not printed.startswith(('refused', '?"')), 'an answer')
    m = ONE.match(printed)
    want(m is not None, 'a figure I can read')
    tag = TAG.match(m.group('tag') or '') if m.group('tag') else None
    want(not m.group('tag') or tag is not None, 'a tag I can read')
    if isinstance(x, Courses):
        try:
            value, kept, count, horizon = C.query(x.kind, x.value, x.where, x.q)
        except C.TooMany:
            raise Wrong('RUN-COURSES')
        want(tag and tag.group('all'), 'a count of courses')
        want(same_value(m, value), 'the value %s' % (value,))
        want(int(tag.group('all')) == count and int(tag.group('kept') or count) == kept, '%d of %d courses' % (kept, count))
        return want(tag.group('h') == (horizon or 'none'), 'horizon %s' % horizon)
    if isinstance(x, Tagged):
        want(tag and tag.group('all') == str(x.courses) and not tag.group('kept'), '%d courses' % x.courses)
        want(same_value(m, x.value), 'the value %s' % (x.value,))
        return want(tag.group('h') == (x.horizon or 'none'), 'horizon %s' % x.horizon)
    if isinstance(x, Closed):
        want(tag and not tag.group('all') and not tag.group('paths'), 'a closed form')
        want(same_value(m, x.value), 'the value %s' % (x.value,))
        return want(tag.group('h') == (x.horizon or 'none'), 'horizon %s' % x.horizon)
    want(tag is None, 'no tag')
    want(same_value(m, x), 'the value %s' % (x,))


def hold_paths(printed, x):
    q, got, days = x.query, [], set()
    for p in range(1, x.n + 1):
        k = Path(x.seed, p)
        try:
            if q.where is None or q.where(k):
                got.append(q.value(k))
        except C.Refused as r:
            return want(printed.startswith('refused: ' + str(r)), 'refused %s, by path %d' % (r, p))
        except C.Hole:
            got.append(HOLE)
        days |= {d for d in k.days if d}
    if HOLE in got:
        return want(printed.startswith('?"'), 'a hole')
    m = ONE.match(printed)
    want(m is not None and m.group('tag'), 'an estimate')
    tag = TAG.match(m.group('tag'))
    want(tag is not None and tag.group('paths'), 'the paths')
    if q.kind == 'share':
        value = F(sum(1 for v in got if v), len(got))
        want(int(m.group('n')) == value * len(got) and int(m.group('of')) == len(got), 'n of N')
    elif q.kind == 'mean':
        value = F(sum(got)) / len(got)
    else:
        value = C.smallest([(F(1), v) for v in got], q.q)
    want(same_value(m, value), 'the value %s' % (value,))
    want(int(tag.group('paths')) == x.n and int(tag.group('left') or x.n) == len(got), '%d of %d paths' % (len(got), x.n))
    want(tag.group('h') == (max(days) if days else 'none'), 'horizon %s' % (max(days) if days else None))
    se = standard_error(q, got)
    if se is None:
        return want(tag.group('se') == 'none', 'standard error none')
    want(tag.group('se') != 'none' and abs(float(tag.group('se')) - se) <= 5.01e-7, 'standard error %.6f' % se)


def hold_replay(printed, lines, x):
    k = Path(x.seed, x.path)
    try:
        value = x.value(k)
    except C.Refused as r:
        value = Refused(str(r))
    except C.Hole:
        value = HOLE
    parts = split(printed) if isinstance(value, list) else [printed]
    for one, v in zip(parts, value if isinstance(value, list) else [value], strict=True):
        hold(one, v)
    seen = [SAMPLE.match(s) for s in lines if s.startswith('  sample: ')]
    want(all(seen), 'samples I can read')
    order = sorted(k.seen.items(), key=lambda e: (e[1][0] or '', e[0][0].replace('low', '1').replace('high', '2')))
    want(len(seen) == len(order), 'the samples %s' % ', '.join(at for (at, _), _ in order))
    for s, ((at, v), (_, u)) in zip(seen, order):
        want(s.group('at') == at, 'the sample %s' % at)
        want(C.number(s.group('u')) == u, 'u = %s of %s' % (float(u), at))
        want(s.group('v').split(' ')[0] == v.name if isinstance(v, Key) else C.number(s.group('v').split(' ')[0]) == v,
             '%s = %s' % (at, v))


def records():
    """{ask's id: its stored output}, the text's answer before refcore's bytes."""
    out = {}
    for name in ('vectors.refcore', 'spec.vectors'):
        path = os.path.join(HERE, name)
        data = open(path, 'rb').read() if os.path.exists(path) else b''
        words, at = [], 0
        while at < len(data):
            colon = data.index(b':', at)
            end = colon + 1 + int(data[at:colon])
            words.append(data[colon + 1:end].decode())
            at = end + (data[end:end + 1] in (b',', b'\n'))
        for i in range(0, len(words), 6):
            key = words[i].removeprefix('spec/')
            if key.startswith('constructs/'):
                out[key.removeprefix('constructs/')] = words[i + 5]
    return out


def judge(ask, output, x):
    """None, or what is wrong with one ask's whole output."""
    name = ask.rsplit('/', 1)[1]
    lines = output.split('\n')
    heads = [i for i, s in enumerate(lines) if re.match(r'%s(?: [(\[][^)\]]*[)\]])?: |x: |refused: ' % re.escape(name), s)]
    try:
        want(heads, 'a result line')
        rows = [(lines[i].split(': ', 1)[1] if not lines[i].startswith('refused: ') else lines[i], lines[i:j])
                for i, j in zip(heads, heads[1:] + [len(lines)])]
        if isinstance(x, dict):
            want(len(rows) == len(x), '%d readings' % len(x))
            for (printed, part), (reading, y) in zip(rows, x.items()):
                want('= %s]' % reading in part[0], 'the reading %s' % reading)
                one(printed, part, y)
        elif isinstance(x, list) and len(rows) == len(x) > 1:
            for (printed, part), y in zip(rows, x):
                one(printed, part, y)
        else:
            one(rows[0][0], rows[0][1], x)
    except Wrong as w:
        return '%s: %r; the model says %s' % (ask, lines[heads[0]] if heads else output[:80], w)
    return None


def one(printed, part, x):
    if isinstance(x, list):
        for p, y in zip(split(printed), x, strict=True):
            one(p, part, y)
    elif x == 'by hand' or x == 'ok':
        want(x != 'ok' or printed == 'ok', 'ok')
    elif isinstance(x, Paths):
        hold_paths(printed, x)
    elif isinstance(x, Replay):
        hold_replay(printed, part, x)
    else:
        hold(printed, x)


@functools.lru_cache(maxsize=None)
def model(name):
    return TEXTS[name]() if name in TEXTS else {}


def answers(stored):
    """[(ask, its stored output, the model's answer)], and the asks no model answers."""
    out, left = [], []
    for ask, output in stored.items():
        text_, name = ask.rsplit('/', 1)
        x = model(text_).get(name)
        if x is None or isinstance(x, str) and x == 'by hand':
            left.append(ask)
        else:
            out.append((ask, output, x))
    return out, left


def later(text_):
    """The last digit of a figure five on: past every bound; of a count or a day, the next one."""
    return text_[:-1] + str((int(text_[-1]) + 5) % 10)


def planted(output, name):
    """The output with one thing wrong, once for each figure, count, horizon, standard error and sample it prints."""
    lines = output.split('\n')
    for i, line in enumerate(lines):
        parts = []
        if SAMPLE.match(line):
            m = SAMPLE.match(line)
            parts = [m.span('u')] + ([m.span('v')] if re.fullmatch(NUM, m.group('v')) else [])
        elif re.match(r'(%s|x)(?: [(\[][^)\]]*[)\]])?: ' % re.escape(name), line):
            start = line.index(': ') + 2
            for member in split(line[start:]):
                at = line.index(member, start)
                m = ONE.match(member)
                if m is None:
                    continue
                if re.fullmatch(NUM, m.group('v')) or re.fullmatch(r'\d{4}-\d\d-\d\d', m.group('v')):
                    parts.append((at + m.start('v'), at + m.end('v')))
                tag = TAG.match(m.group('tag') or '')
                if tag:
                    off = at + m.start('tag')
                    parts += [(off + tag.start(g), off + tag.end(g)) for g in ('kept', 'all', 'left', 'paths', 'se', 'h')
                              if tag.group(g) and tag.group(g) != 'none']
                start = at + len(member)
        for a, b in parts:
            yield '\n'.join(lines[:i] + [line[:a] + later(line[a:b]) + line[b:]] + lines[i + 1:]), line[a:b], line


def main(argv):
    if argv not in (['--check'], ['--self-test']):
        sys.exit('m7/constructs.py takes --check or --self-test, not %r' % ' '.join(argv))
    pairs, left = answers(records())
    if argv == ['--self-test']:
        n, missed = 0, 0
        for ask, output, x in pairs:
            for wrong, what, line in planted(output, ask.rsplit('/', 1)[1]):
                n += 1
                if judge(ask, wrong, x) is None:
                    missed += 1
                    print('MISSED %s: %s in %r' % (ask, what, line[:120]))
        print('m7/constructs.py: %d faults planted, %d missed' % (n, missed))
        return 1 if missed or not n else 0
    bad = [w for w in (judge(*p) for p in pairs) if w]
    for w in bad:
        print(w)
    print('m7/constructs.py: %d answers, %d of them not their model\'s; %d witnessed by refcore and the text alone' % (
        len(pairs), len(bad), len(left)))
    return 1 if bad or not pairs else 0


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
