"""The tests of refcore's ranges by ways (ways.py; L §8.1, E §4.4). Run:  python3 -I -B engine/tools/refcore/tests/ways_test.py"""
import os
import random
import sys
import unittest
from fractions import Fraction as F
from itertools import product

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))

from refcore.ways import Amount, Bounds, Open, Sum, Told, Unknown, follow, limits  # noqa: E402


class PlainSums(unittest.TestCase):

    def test_equal_unknowns_cancel(self):
        b = Bounds()
        b.part('rent', 'cash', 0, 700)
        u = b.at('rent', 'cash', 0, 5)
        self.assertEqual(u, Sum.of(Unknown('rent', 'cash', 0, 5)))
        self.assertEqual((6000 - u) + u, 6000)
        self.assertTrue(((6000 - u) + u).known)
        self.assertEqual(3 * u - u - u, u)
        self.assertEqual(u * 0, 0)
        self.assertEqual(hash(u + 1 - u), hash(Sum(1)))
        self.assertRaises(TypeError, lambda: u * u)
        self.assertRaises(TypeError, lambda: Sum(0.5))

    def test_a_rent_nobody_saw(self):
        """L §5.14.3: 5 300.00 .. 6 000.00."""
        b = Bounds()
        b.part('rent', 'cash', 0, 700)
        self.assertEqual(limits(6000 - b.at('rent', 'cash', 0, 31), b), (5300, 6000))

    def test_it_moves_once(self):
        """Sentence 5: March -400 to 0, April the same, both together too; March less April -400 to 400."""
        b = Bounds()
        b.part('rent', 'cash', 0, 400)
        march = -b.at('rent', 'cash', 0, 'm')
        b.at('rent', 'cash', 0, 'z')
        april = -(b.at('rent', 'cash', 0, 'z') + march)
        self.assertEqual(limits(march, b), (-400, 0))
        self.assertEqual(limits(april, b), (-400, 0))
        self.assertEqual(limits(march + april, b), (-400, 0))
        self.assertEqual(limits(march - april, b), (-400, 400))

    def test_a_missing_amount(self):
        b = Bounds()
        x = b.amount('bill?')
        self.assertEqual(limits(1000 - x, b), (None, 1000))
        self.assertEqual(limits(x, b), (0, None))
        self.assertEqual(limits(x - b.amount('bill?'), b), (0, 0))
        b.part('bill', 'cash', 0, x + 5)
        u = b.at('bill', 'cash', 0, 1)
        self.assertEqual(limits(u, b), (0, None))
        self.assertEqual(limits(x - u, b), (-5, None))
        self.assertEqual(list(x.terms), [Amount('bill?')])

    def test_a_size_below_0_is_refused(self):
        b = Bounds()
        b.part('a', 'cash', 0, 5)
        u = b.at('a', 'cash', 0, 1)
        self.assertRaises(ValueError, b.part, 'b', 'cash', 0, 4 - u)
        b.part('c', 'cash', 0, 5 - u)
        self.assertRaises(ValueError, b.part, 'c', 'cash', 0, 5)
        self.assertRaises(KeyError, limits, Sum.of(Unknown('b', 'cash', 0, 1)), b)

    def test_brute_force(self):
        """Every value tried: parts of whole steps, the later ones' sizes hanging on the earlier ones."""
        rnd = random.Random(1)
        for _ in range(1500):
            b, ways, seen = Bounds(step=1), [{}], []
            for p in range(rnd.randint(1, 3)):
                size = Sum(rnd.randint(0, 3))
                if seen and rnd.random() < .5:
                    u = rnd.choice(seen)
                    size = size + u if rnd.random() < .5 else size + max(at(u, w) for w in ways) - u
                b.part(p, 'x', 0, size)
                n = rnd.randint(1, 3)
                us = [b.at(p, 'x', 0, t) for t in range(n)]
                new = []
                for w in ways:
                    top = int(at(size, w))
                    for v in product(range(top + 1), repeat=n):
                        if all(x <= y for x, y in zip(v, v[1:])):
                            new.append(dict(w, **{str(next(iter(u.terms))): x for u, x in zip(us, v)}))
                ways, seen = new if len(new) < 3000 else rnd.sample(new, 3000), seen + us
                if len(new) >= 3000:
                    break
            else:
                s = sum((rnd.randint(-3, 3) * F(1, rnd.randint(1, 2)) * u for u in seen), Sum(rnd.randint(-5, 5)))
                got = [at(s, w) for w in ways]
                self.assertEqual(limits(s, b), (min(got), max(got)))


def at(s, way):
    return s.const + sum(f * way[str(u)] for u, f in s.terms.items())




# -- whole calculations ----------------------------------------------------------------------------------------------------

RULE, END = 0, 1        # an instant is (day, RULE), before the day's rule, or (day, END)


class Moved:
    """A payment's one part, read by days."""

    def __init__(self, w, name, size, key=0):
        self.w, self.at = w, (name, 'cash', key)
        w.part(*self.at, size)

    def __call__(self, day, place=END):
        return self.w.moved(*self.at, (day, place))


def ex36(w):
    """3 000; a bill of 300 not said from the 16th on; on the 20th a rule sends away all above 1 000."""
    bill = Moved(w, 'bill', 300)
    said = w.max_(0, 3000 - bill(20, RULE) - 1000)
    return {'said': said, 'a19': 3000 - bill(19), 'a28': 3000 - bill(28) - said, 's28': said,
            'both': (3000 - bill(28) - said) + said}


def ex59(w):
    """3 000; a bill of 700 not said from the 4th on, but listed days: 1 to 3 and 5 to 10. Nobody wrote the bill in
    the day's order, so on the 4th it moves before the rule, which thinks of the 5th and the 6th for itself."""
    bill = Moved(w, 'bill', 700)
    now = bill(4, RULE)
    guess = Moved(w, 'bill', 700 - now, 'save thinks')
    ahead = w.min_(*[3000 - now - guess(d) for d in (4, 5, 6)])
    said = w.max_(0, ahead - 2000)
    return {'said': said, 'a3': Sum(3000), 'a10': 3000 - now - said, 'a11': 3000 - bill(11) - said}


def ex69(w):
    """900; a bill of 300 on a day from the 5th to the 9th; the rule of the 3rd thinks of the days to the 7th."""
    bill, guess = Moved(w, 'bill', 300), Moved(w, 'bill', 300, 'low thinks')
    ahead = w.min_(900, *[900 - guess(d) for d in (5, 6, 7)])
    said = w.max_(0, ahead - 300)
    return {'said': said, 'a7': 900 - said - bill(7), 'a9': 900 - said - 300}


def ex88(w):
    """A fee of 200 not said from the 10th on, on the card; the rule of the 10th sees the card paid off on the 25th."""
    fee = Moved(w, 'fee', 200)
    now = fee(10, RULE)
    guess = Moved(w, 'fee', 200 - now, 'save thinks')
    card = -700 - 500 - now - guess(25, RULE)
    ahead = w.min_(6000, 6000 + card)
    return {'said': w.max_(0, ahead - 1000)}


def ex112(w):
    """Two rules of the 5th that look ahead, each with its own guess; a bill of 700 not said from the 4th on."""
    bill, sent, out = Moved(w, 'bill', 700), Sum(), {}
    now = bill(5, RULE)
    for name, keep in (('a', 2000), ('b', 500)):
        guess = Moved(w, 'bill', 700 - now, name + ' thinks')
        ahead = w.min_(*[3000 - now - guess(d) - sent for d in (5, 10, 31)])
        out[name] = w.max_(0, ahead - keep)
        sent = sent + out[name]
    return out


EXAMPLES = [
    (ex36, dict(said=(1700, 2000), a19=(2700, 3000), a28=(700, 1000), s28=(1700, 2000), both=(2700, 3000))),
    (ex59, dict(said=(300, 1000), a3=(3000, 3000), a10=(2000, 2700), a11=(1300, 2700))),
    (ex69, dict(said=(300, 600), a7=(0, 600), a9=(0, 300))),
    (ex88, dict(said=(3600, 3800))),
    (ex112, dict(a=(300, 1000), b=(800, 2200))),
]


class Calculations(unittest.TestCase):

    def same(self, got, want):
        self.assertEqual({n: (r.low, r.high, r.wide) for n, r in got.items()},
                         {n: (a, b, ()) for n, (a, b) in want.items()})

    def test_the_approved_examples(self):
        """Examples 36, 59, 69, 88 and 112: their limits, exactly, and none marked."""
        for calc, want in EXAMPLES:
            with self.subTest(calc.__name__):
                self.same(follow(calc), want)

    def test_the_point_gives_the_limit(self):
        for calc, _want in EXAMPLES:
            for name, r in follow(calc).items():
                if not r.figure:
                    self.assertEqual(calc(Told(r.at_low))[name], r.low)
                    self.assertEqual(calc(Told(r.at_high))[name], r.high)

    def test_a_strict_bound_is_one_step_inside(self):
        def calc(w):
            u = Moved(w, 'a', 10)(1)
            return {'if': w.if_(u, 100 - u, 0), 'fork': 100 - u if w.holds(u) else Sum(0)}
        self.same(follow(calc), {'if': (0, F('99.99')), 'fork': (0, F('99.99'))})
        self.same(follow(calc, step=1), {'if': (0, 99), 'fork': (0, 99)})

    def test_one_comparison_is_one(self):
        """What is assumed decides the next one: 400 above 1 000 can't be both sent and not."""
        def calc(w):
            a = 1200 - Moved(w, 'a', 400)(1)
            m = w.max_(a, 1000)
            return {'zero': m - w.max_(1000, a), 'min': w.min_(a, 1000) + m - a, 'if': w.if_(a - 1000, m - a, 0)}
        self.same(follow(calc), {'zero': (0, 0), 'min': (1000, 1000), 'if': (0, 0)})

    def test_no_limit(self):
        def calc(w):
            x = w.amount('bill?')
            return {'min': w.min_(x, 1000), 'max': w.max_(x, 1000), 'x-min': x - w.min_(x, 1000), 'minus': -x,
                    'both': x - 2 * w.min_(x, 7)}
        self.same(follow(calc), {'min': (0, 1000), 'max': (1000, None), 'x-min': (0, None), 'minus': (None, 0),
                                 'both': (-7, None)})

    def test_whole_steps(self):
        """Half of a bill of 5 whole pieces, rounded; and the most of u where 3u is below 8."""
        def calc(w):
            u = Moved(w, 'a', 5)(1)
            return {n: w.round_(u * F(1, 2), 1, n) - u * F(1, 2) for n in
                    ('floor', 'ceil', 'half-up', 'half-down', 'half-even', 'up', 'down')}
        h = F(1, 2)
        self.same(follow(calc, step=1), {'floor': (-h, 0), 'ceil': (0, h), 'half-up': (0, h), 'half-down': (-h, 0),
                                         'half-even': (-h, h), 'up': (0, h), 'down': (-h, 0)})

        def third(w):
            u = Moved(w, 'a', 5)(1)
            return u if w.holds(8 - 3 * u) else -u
        r = follow(third, step=1)
        self.assertEqual((r.low, r.high, r.wide), (-5, 2, ()))

    def test_a_product(self):
        def calc(w):
            u, v = Moved(w, 'a', 5)(1), Moved(w, 'b', 7)(1)
            return {'uv': w.times(u, v), 'top': w.times(u, 5 - u), 'cancel': w.times(u, v) - w.times(v, u)}
        self.same(follow(calc, step=1), {'uv': (0, 35), 'top': (0, 6), 'cancel': (0, 0)})

    def test_a_value_that_is_no_amount(self):
        def calc(w):
            u = Moved(w, 'a', 5)(1)
            return {'sure': w.holds(6 - u), 'open': w.holds(u - 2), 'sign': w.sign(u + 1),
                    'never': 'x' if w.holds(u - 2) and w.holds(2 - u) else 'y', 'mixed': u if w.holds(u) else 'refused'}
        self.assertEqual(follow(calc), {'sure': True, 'open': Open(False), 'sign': 1, 'never': 'y', 'mixed': Open(False)})

    def test_what_it_hangs_on(self):
        def calc(w):
            u, x = Moved(w, 'a', 5)(1), w.amount('b?')
            return {'u': 3 + u, 'x': w.min_(x, 4), 'none': u - u}
        r = follow(calc)
        self.assertEqual((r['u'].on, r['x'].on, r['none'].on), ((('a', 'cash', 0),), ('b?',), ()))

    def test_the_budget(self):
        """With too few steps the limits lie farther out, and say so."""
        def calc(w):
            a, bills = Sum(), []
            for m in range(6):
                bills.append(Moved(w, ('bill', m), 400))
                a = a + 1000 - w.max_(0, a - sum((b(m) for b in bills), Sum()) - 500)
            return a
        sure, short = follow(calc), follow(calc, steps=12)
        self.assertEqual(sure.wide, ())
        self.assertTrue(short.wide)
        self.assertTrue(short.low is None or short.low <= sure.low)
        self.assertTrue(short.high is None or short.high >= sure.high)

        def forks(w):
            return sum((1 if w.holds(Moved(w, i, 1)(1)) else 0 for i in range(8)), Sum())
        r = follow(forks, step=1)
        self.assertEqual((r.low, r.high, r.wide), (0, 8, ()))
        r = follow(forks, step=1, ways=100)
        self.assertEqual((r.low, r.high, r.wide), (None, None, ('low', 'high')))


# -- against every value tried -----------------------------------------------------------------------------------------------

class Tried(Told):
    """Reads whole figures, each time the next choice of them: every way that things may have gone, one at a time."""

    def __init__(self, pre):
        Told.__init__(self, {})
        self.pre, self.log, self.was = pre, [], {}

    def pick(self, low, high):
        i = len(self.log)
        x = self.pre[i] if i < len(self.pre) else low
        self.log.append((x, high))
        return x

    def moved(self, payment, leg, part, instant):
        key = (payment, leg, part)
        size = self.sizes[key]
        assert size.denominator == 1
        seen = self.was.setdefault(key, {})
        if instant not in seen:
            assert all(t < instant for t in seen)
            seen[instant] = self.pick(max(seen.values(), default=0), int(size))
        return Sum(seen[instant])

    def amount(self, name, low=0, high=None, step=None):
        if name not in self.was:
            self.was[name] = self.pick(low, high)
        return Sum(self.was[name])


def every(calc, most):
    """What calc gives on every way, or None past `most` of them."""
    pre, out = [], []
    while pre is not None:
        w = Tried(pre)
        out.append(calc(w))
        if len(out) > most:
            return None
        log = w.log
        while log and log[-1][0] >= log[-1][1]:
            log.pop()
        pre = [x for x, _h in log[:-1]] + [log[-1][0] + 1] if log else None
    return out


MODES = ('floor', 'ceil', 'half-up', 'half-down', 'half-even', 'up', 'down')


def program(rnd):
    """A random small calculation, as a list of steps over the values made so far."""
    steps, whole, parts = [('figure', rnd.randint(-3, 6))], [0], 0

    def add(step, is_whole):
        if is_whole:
            whole.append(len(steps))
        steps.append(step)
    kinds = rnd.choice([('max', 'min', 'max', 'sum'), ('max', 'min', 'if', 'sum', 'sum'),
                        ('max', 'if', 'round', 'sum', 'fork'), ('max', 'min', 'if', 'times', 'round', 'sum', 'fork')])
    length = rnd.randint(4, 11)
    while len(steps) < length:
        if parts < 4 and (parts == 0 or rnd.random() < .3):
            r = rnd.random()
            if r < .15:
                add(('amount', parts, rnd.randint(0, 3)), True)
            else:
                add(('part', parts, rnd.choice(whole) if r < .45 else None, rnd.randint(1, 4)), True)
                for _ in range(rnd.randint(0, 2)):
                    add(('again', parts), True)
            parts += 1
            continue
        k, i, j, t = rnd.choice(kinds), rnd.randrange(len(steps)), rnd.randrange(len(steps)), rnd.randrange(len(steps))
        both = i in whole and j in whole
        if k == 'sum':
            f = [rnd.choice((1, -1, 1, -1, 2, F(1, 2), F(1, 3))) for _ in 'ab']
            add((k, i, j, f[0], f[1], rnd.randint(-3, 3)), both and all(x in (1, -1, 2) for x in f))
        elif k in ('max', 'min', 'times'):
            add((k, i, j), both)
        elif k in ('if', 'fork'):
            add((k, t, i, j), both)
        else:
            add((k, i, rnd.choice((1, 1, 2, F(1, 2))), rnd.choice(MODES)), False)
    return steps


def calculation(steps):
    def calc(w):
        vs, reads = [], {}
        for s in steps:
            k = s[0]
            if k == 'figure':
                v = Sum(s[1])
            elif k == 'amount':
                v = w.amount(s[1], 0, s[2])
            elif k == 'part':
                w.part(s[1], 'x', 0, s[3] if s[2] is None else vs[s[2]] if s[3] == 4 else w.min_(vs[s[2]], s[3]))
                v, reads[s[1]] = w.moved(s[1], 'x', 0, 0), 0
            elif k == 'again':
                reads[s[1]] += 1
                v = w.moved(s[1], 'x', 0, reads[s[1]])
            elif k == 'sum':
                v = vs[s[1]] * s[3] + vs[s[2]] * s[4] + s[5]
            elif k == 'max':
                v = w.max_(vs[s[1]], vs[s[2]])
            elif k == 'min':
                v = w.min_(vs[s[1]], vs[s[2]])
            elif k == 'times':
                v = w.times(vs[s[1]], vs[s[2]])
            elif k == 'if':
                v = w.if_(vs[s[1]], vs[s[2]], vs[s[3]])
            elif k == 'fork':
                v = vs[s[2]] if w.holds(vs[s[1]]) else vs[s[3]]
            else:
                v = w.round_(vs[s[1]], s[2], s[3])
            vs.append(v)
        return {'last': vs[-1], 'before': vs[-2], 'both': vs[-1] - vs[-2] + vs[len(vs) // 2], 'sign': w.sign(vs[-1])}
    return calc


class BruteForce(unittest.TestCase):
    MANY, SEED = 6000, 1

    def test_every_value_tried(self):
        """No limit too far in, and no unmarked one too far out; the same with a few steps only."""
        ran = marked = ranges = tight = 0
        for i in range(self.MANY):
            steps = program(random.Random('%d %d' % (self.SEED, i)))
            calc = calculation(steps)
            told = every(calc, 400)
            if told is None:
                continue
            ran += 1
            for few in (None, random.Random(i).choice((1, 3, 6, 10, 20, 40))):
                got = follow(calc, step=1) if few is None else follow(calc, step=1, steps=few, ways=max(1, few // 3))
                for name in ('last', 'before', 'both'):
                    vals, r = [t[name].const for t in told], got[name]
                    say = 'seed %d %d, %s steps, %s: %r, tried %s .. %s\n%s' % (
                        self.SEED, i, few, name, r, min(vals), max(vals), steps)
                    self.assertTrue(r.low is None or r.low <= min(vals), 'too far in: ' + say)
                    self.assertTrue(r.high is None or r.high >= max(vals), 'too far in: ' + say)
                    self.assertTrue('low' in r.wide or r.low == min(vals), 'unmarked: ' + say)
                    self.assertTrue('high' in r.wide or r.high == max(vals), 'unmarked: ' + say)
                    if few is None:
                        ranges += not r.figure
                        marked += bool(r.wide)
                    else:
                        tight += bool(r.wide)
                vals, x = set(t['sign'] for t in told), got['sign']
                say = 'seed %d %d, %s steps, sign: %r, tried %s\n%s' % (self.SEED, i, few, x, vals, steps)
                if isinstance(x, Open):
                    self.assertTrue(x.wide or len(vals) > 1, say)
                    self.assertFalse(few is None and x.wide, say)
                else:
                    self.assertEqual({x}, vals, say)
        print('%d calculations, %d ranges, %d marked; %d marked with few steps' % (ran, ranges, marked, tight))
        self.assertGreater(ran, self.MANY // 2)


if __name__ == '__main__':
    if len(sys.argv) > 3 and sys.argv[1] == '--brute':      # --brute SEED MANY: more of the same
        BruteForce.SEED, BruteForce.MANY = int(sys.argv[2]), int(sys.argv[3])
        sys.argv[1:] = ['BruteForce']
    unittest.main()
