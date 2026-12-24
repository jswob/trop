"""The six cases of m7/cases/ as Python models over courses.py's draws (issue #289), so that the number of courses a
Tally line prints has a witness too; the keys in keys/ give no counts. Each def here is named as the text's def and
reads what the text's def reads, in the text's order: what a def doesn't reach isn't drawn (L §5.16, §8).

ASKS maps `<case>/<ask>` to a function that gives courses.py's `query` for it, a list of them for an ask that prints
a line for each key.
"""
from fractions import Fraction as F

try:
    from courses import CAP, TooMany, coin, half_up, once, query
except ImportError:
    from m7.courses import CAP, TooMany, coin, half_up, once, query


class Model:
    def __init__(self, luck, world='', **pins):
        self.luck, self.world, self.p = luck, world, dict(self.FACTS, **pins)


class B16(Model):
    """Petra's job: months 1 to 24."""
    FACTS = {'cut': 3700, 'extra': {}}

    @once
    def since(s, m):
        if m > 1 and s.since(m - 1) > 0:
            return s.since(m - 1) + 1
        return 1 if s.luck.draw(('notice', m), coin(F(1, 40))) == 1 else 0

    @once
    def found(s, m):
        return m > 1 and (s.found(m - 1) or (s.since(m) > 3 and s.luck.draw(('job', m), coin(F(1, 5))) == 1))

    @once
    def petra(s, m):
        if s.since(m) <= 2:
            return 3100
        if s.found(m):
            return 2790
        return 1860 if s.since(m) - 2 <= 6 else 700

    @once
    def before(s, m):
        return 9000 if m == 1 else s.savings(m - 1)

    @once
    def savings(s, m):
        spending = s.p['cut'] if s.before(m) < 5000 else 4250
        return s.before(m) + s.petra(m) + 1450 - spending - s.p['extra'].get(m, 0)

    def ever_below(s):
        return any(s.savings(m) < 0 for m in range(1, 25))


class B17(Model):
    """The price of electricity: quarters 1 to 8."""
    FACTS = {'fixing': True}
    MOVES = (('up', F(3, 10)), ('same', F(45, 100)), ('down', F(1, 4)))
    CHANGE = {'up': F(12, 100), 'same': F(0), 'down': F(-8, 100)}

    def step(s, q):
        return s.luck.draw(('step_of_price', q), s.MOVES)

    @once
    def market(s, q):
        return F(32, 100) if q == 1 else half_up(s.market(q - 1) * (1 + s.CHANGE[s.step(q)]), F(1, 10000))

    @once
    def signs(s, q):
        return s.p['fixing'] and (q == 1 or s.left(q - 1) <= 1) and s.market(q) > F(38, 100)

    @once
    def left(s, q):
        if s.signs(q):
            return 4
        return 0 if q == 1 else max(0, s.left(q - 1) - 1)

    @once
    def fixed(s, q):
        return half_up(s.market(q) * F(97, 100), F(1, 10000)) if s.signs(q) else s.fixed(q - 1)

    def paid(s, q):
        return s.fixed(q) if s.left(q) > 0 else s.market(q)

    @once
    def cost(s, q):
        used = [3000, 1400, 600, 2500][(q - 1) % 4] * (F(9, 10) if s.paid(q) > F(36, 100) else 1)
        return half_up(s.paid(q) * used, F(1, 100)) + (45 if s.signs(q) else 0)

    def total(s, first=1, last=8):
        return sum(s.cost(q) for q in range(first, last + 1))


class B18(Model):
    """The loan or the fund: years 1 to 5, plan A (pay off) and plan B (invest)."""
    FACTS = {'loan_rate': F(5, 100)}
    OUTCOMES = (('bad', F(2, 10)), ('middling', F(5, 10)), ('good', F(3, 10)))
    RETURN = {'bad': F(-15, 100), 'middling': F(5, 100), 'good': F(18, 100)}

    def outcome(s, y):
        return s.luck.draw(('outcome', y), s.OUTCOMES)

    @once
    def struck_before(s, y):
        return y > 1 and (s.struck_before(y - 1) or s.emergency(y - 1))

    @once
    def emergency(s, y):
        return not s.struck_before(y) and s.luck.draw(('strike', y), coin(F(8, 100))) == 1

    @once
    def grown(s, y):
        b = 20000 if y == 1 else s.fund(y - 1)
        return b + half_up(b * s.RETURN[s.outcome(y)], F(1, 100))

    @once
    def taken(s, y):
        return min(12000, s.grown(y)) if s.emergency(y) else 0

    @once
    def fund(s, y):
        return s.grown(y) - s.taken(y)

    @once
    def loan(s, p, y):
        b = (60000 - (19800 if p == 'A' else 0)) if y == 1 else s.loan(p, y - 1)
        return b + half_up(b * s.p['loan_rate'], F(1, 100)) - 9000

    @once
    def borrowed(s, p, y):
        new = 0
        if s.emergency(y):
            new = 12000 if p == 'A' else 12000 - s.taken(y)
        if y == 1:
            return new
        b = s.borrowed(p, y - 1)
        return b + half_up(b * F(9, 100), F(1, 100)) + new

    def position(s, p):
        mine = 0
        if p == 'B':
            tax = half_up(F(2, 10) * max(0, s.fund(5) + sum(s.taken(y) for y in range(1, 6)) - 20000), F(1, 100))
            mine = s.fund(5) - tax
        return mine - s.loan(p, 5) - s.borrowed(p, 5)

    def struck(s):
        return any(s.emergency(y) for y in range(1, 6))

    def gap(s):
        return s.position('B') - s.position('A')

    def seen(s):
        return s.outcome(1) == 'bad' and s.outcome(2) == 'middling' and not s.emergency(1) and not s.emergency(2)


class C01(Model):
    """Two accounts over five months, day by day: a day is (month, day of the month)."""
    FACTS = {'fill_to': 1200}
    FEES = ((2100, F(5, 10)), (1100, F(3, 10)), (350, F(2, 10)))
    LAST = [30, 31, 31, 28, 31]

    def fee(s, m):
        return s.luck.draw(('fee_size', m), s.FEES, (m, 20))

    @once
    def after(s, m, k):
        """(current, reserve) after step k of month m: rent on the 1st, living the 10th, the fee the 20th, the rules
        of the 25th."""
        if k == 0:
            return (1500, 900) if m == 1 else s.after(m - 1, 4)
        c, r = s.after(m, k - 1)
        if k == 1:
            return c - 800, r
        if k == 2:
            return c - 400, r
        if k == 3:
            return c + s.fee(m), r
        if c > 2000:
            c, r = 2000, r + c - 2000
        if c < s.p['fill_to']:
            t = min(s.p['fill_to'] - c, r)
            c, r = c + t, r - t
        return c, r

    def at(s, m, d):
        return s.after(m, sum(d >= x for x in (1, 10, 20, 25)))

    def days(s, first, last):
        return [(m, d) for m in range(1, 6) for d in range(1, s.LAST[m - 1] + 1) if first <= (m, d) <= last]

    def empty(s):
        return any(s.at(*d)[1] == 0 for d in s.days((1, 25), (5, 25)))

    def below(s, first=(1, 1)):
        return any(s.at(*d)[0] < 0 for d in s.days(first, (5, 31)))

    def known(s):
        return s.fee(1) == 350 and s.fee(2) == 1100 and s.fee(3) == 1100


class C02(Model):
    """The jar: months 1 to 36."""
    FACTS = {'safe': 200}
    STORY = {3, 10, 18}

    def breaks(s, m):
        return s.luck.draw(('breaks', m), coin(F(1, 8)))

    @once
    def raised(s, m):
        if m == 1:
            return False
        j = s.jar(m - 1)
        return True if j < 0 else False if j >= s.p['safe'] else s.raised(m - 1)

    @once
    def jar(s, m):
        before = 260 if m == 1 else s.jar(m - 1)
        return before + (75 if s.raised(m) else 45) - (340 if s.breaks(m) == 1 else 0)

    def story(s):
        return all(s.breaks(m) == (1 if m in s.STORY else 0) for m in range(1, 25))


class D01(Model):
    """The camper van: weeks 1 to 6. `week_known` is the later cut, which has the first week's two outcomes."""
    FACTS = {'insured': False, 'week_known': False}

    def lets(s, w):
        return s.luck.draw(('lets', w), coin(1 if s.p['week_known'] and w == 1 else F(7, 10)))

    def breaks(s, w):
        return s.luck.draw(('breaks', w), coin(1 if s.p['week_known'] and w == 1 else F(1, 10)))

    @once
    def let_out(s, w):
        return not (w > 1 and s.broken(w - 1)) and s.lets(w) == 1

    @once
    def broken(s, w):
        return s.let_out(w) and s.breaks(w) == 1

    @once
    def till(s, w):
        before = 500 - (150 if s.p['insured'] else 0) if w == 1 else s.till(w - 1)
        return before + (620 if s.let_out(w) else 0) - (900 if s.broken(w) and not s.p['insured'] else 0)


def on(model, f, world='', **pins):
    return lambda luck: f(model(luck, world, **pins))


def pair(model, f, one, two):
    """f of two worlds on one course's draws: `… as if {…}` beside the plain reading."""
    return lambda luck: f(model(luck, 'one', **one), model(luck, 'two', **two))


def jar_at_36(**pins):
    """The jar after 36 months. Every month reads its own draw on every course, so month n has 2^n courses: counted
    here for the short chains, and 2^36 is past the cap (running them up to the cap takes minutes)."""
    for n in (1, 2, 5, 10):
        if query('share', on(C02, lambda s, n=n: s.jar(n) < 0, **pins))[2] != 2 ** n:
            raise AssertionError('month %d has not 2^%d courses' % (n, n))
    if 2 ** 36 > CAP:
        raise TooMany()


HIGHEST = on(B17, lambda s: s.market(4))
REPAIR = {'extra': {11: 6000}}
NOTICE = on(B16, lambda s: s.since(14) == 1, **REPAIR)
FEBRUARY = (4, 1)

ASKS = {
    'B16/q1_2032': lambda: query('share', on(B16, lambda s: s.since(12) == 0)),
    'B16/q1_2033': lambda: query('share', on(B16, lambda s: s.since(24) == 0)),
    'B16/q2_2032': lambda: query('mean', on(B16, lambda s: s.savings(12))),
    'B16/q2_2033': lambda: query('mean', on(B16, lambda s: s.savings(24))),
    'B16/q3': lambda: query('share', on(B16, lambda s: s.ever_below())),
    'B16/q4': lambda: query('share', on(B16, lambda s: s.savings(24) >= 12000)),
    'B16/q5_below': lambda: query('share', on(B16, lambda s: s.ever_below(), cut=4250)),
    'B16/q5_mean': lambda: query('mean', on(B16, lambda s: s.savings(24), cut=4250)),
    'B16/q6_below': lambda: query('share', on(B16, lambda s: s.ever_below(), **REPAIR), NOTICE),
    'B16/q6_mean': lambda: query('mean', on(B16, lambda s: s.savings(24), **REPAIR), NOTICE),
    'B16/q7': lambda: query('share', on(B16, lambda s: s.ever_below(), **REPAIR),
                            on(B16, lambda s: s.since(14) == 1 and not s.found(19), **REPAIR)),
    'B17/q1_chance': lambda: (lambda top: query('share', lambda k: HIGHEST(k) == top))(
        query('quantile', HIGHEST, q=1)[0]),
    'B17/q1_price': lambda: query('quantile', HIGHEST, q=1),
    'B17/q2': lambda: [query('mean', on(B17, lambda s: s.total(1, 4))), query('mean', on(B17, lambda s: s.total(5, 8)))],
    'B17/q3_2032': lambda: query('share', on(B17, lambda s: any(s.signs(q) for q in range(1, 5)))),
    'B17/q3_2033': lambda: query('share', on(B17, lambda s: any(s.signs(q) for q in range(1, 9)))),
    'B17/q4': lambda: query('share', on(B17, lambda s: s.total() > 5500)),
    'B17/q5': lambda: query('quantile', on(B17, lambda s: s.total()), q=F(9, 10)),
    'B17/q6_higher': lambda: query('share', pair(B17, lambda a, b: a.total() > b.total(), {}, {'fixing': False})),
    'B17/q6_lower': lambda: query('share', pair(B17, lambda a, b: a.total() < b.total(), {}, {'fixing': False})),
    'B17/q6_mean': lambda: query('mean', on(B17, lambda s: s.total(), fixing=False)),
    'B17/q7': lambda: query('mean', on(B17, lambda s: s.total()),
                            on(B17, lambda s: s.step(2) == 'up' and s.step(3) == 'up')),
    'B18/q1': lambda: query('mean', on(B18, lambda s: s.position('A')), on(B18, lambda s: not s.struck())),
    'B18/q2': lambda: [query('mean', on(B18, lambda s: s.position('A'))), query('mean', on(B18, lambda s: s.position('B')))],
    'B18/q3': lambda: query('share', on(B18, lambda s: s.position('B') > s.position('A'))),
    'B18/q4': lambda: query('share', on(B18, lambda s: s.gap() < -5000)),
    'B18/q5': lambda: query('share', on(B18, lambda s: s.position('B') > s.position('A')), on(B18, lambda s: s.struck())),
    'B18/q6_better': lambda: query('share', on(B18, lambda s: s.position('B') > s.position('A'), loan_rate=F(65, 1000))),
    'B18/q6_gap': lambda: query('mean', on(B18, lambda s: s.gap(), loan_rate=F(65, 1000))),
    'B18/q7_better': lambda: query('share', on(B18, lambda s: s.position('B') > s.position('A')), on(B18, B18.seen)),
    'B18/q7_gap': lambda: query('mean', on(B18, lambda s: s.gap()), on(B18, B18.seen)),
    'C01/q1_current': lambda: query('mean', on(C01, lambda s: s.at(5, 31)[0])),
    'C01/q1_reserve': lambda: query('mean', on(C01, lambda s: s.at(5, 31)[1])),
    'C01/q2': lambda: query('share', on(C01, lambda s: s.empty())),
    'C01/q3': lambda: query('share', on(C01, lambda s: s.below())),
    'C01/q4_below': lambda: query('share', on(C01, lambda s: s.below(), fill_to=900)),
    'C01/q4_higher': lambda: query('share', pair(C01, lambda a, b: b.at(5, 31)[1] > a.at(5, 31)[1], {},
                                                 {'fill_to': 900})),
    'C01/q5_below': lambda: query('share', on(C01, lambda s: s.below(FEBRUARY)), on(C01, C01.known)),
    'C01/q5_reserve': lambda: query('mean', on(C01, lambda s: s.at(5, 31)[1]), on(C01, C01.known)),
    'C02/q2': lambda: query('share', on(C02, lambda s: any(s.jar(m) < 0 for m in range(1, 13)))),
    'C02/q3': lambda: jar_at_36(),
    'C02/q4': lambda: jar_at_36(safe=500),
    'C02/q5_below': lambda: query('share', on(C02, lambda s: any(s.jar(m) < 0 for m in range(25, 37))),
                                  on(C02, C02.story)),
    'C02/q5_jar': lambda: query('mean', on(C02, lambda s: s.jar(24)), on(C02, C02.story)),
    'D01/q1': lambda: query('mean', on(D01, lambda s: s.till(6))),
    'D01/q2': lambda: query('share', on(D01, lambda s: any(s.broken(w) for w in range(1, 7)))),
    'D01/q3': lambda: query('share', on(D01, lambda s: any(s.till(w) < 0 for w in range(1, 7)))),
    'D01/q4': lambda: (lambda g: (-g[0],) + g[1:])(query('quantile', on(D01, lambda s: -s.till(6)), q=F(9, 10))),
    'D01/q5_gain': lambda: query('mean', pair(D01, lambda a, b: b.till(6) - a.till(6), {}, {'insured': True})),
    'D01/q5_higher': lambda: query('share', pair(D01, lambda a, b: b.till(6) > a.till(6), {}, {'insured': True})),
    'D01/q6': lambda: query('mean', on(D01, lambda s: s.till(6)),
                            on(D01, lambda s: s.let_out(1) and s.let_out(2) and not s.broken(1) and not s.broken(2))),
    'D01/q7_below': lambda: query('share', on(D01, lambda s: any(s.till(w) < 0 for w in range(1, 7)), week_known=True)),
    'D01/q7_mean': lambda: query('mean', on(D01, lambda s: s.till(6), week_known=True)),
    'D01/q7_mean_supposed': lambda: query('mean', on(D01, lambda s: s.till(6)), on(D01, lambda s: s.broken(1))),
}
