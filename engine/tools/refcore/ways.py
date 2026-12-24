"""Ranges by ways (L §8.1, §5.14.3; E §4.4; tally 2.4): the least and the greatest value of an amount that hangs on
money nobody has seen move.

How the plain part is used
--------------------------
- `Unknown(payment, leg, part, instant)` is how much of that part had moved by that instant: a running total, so what
  moved between two instants is a difference of two unknowns. The four are any values that hash; the instants of one part
  are of one kind, and sort in the order of time.
- `Sum(const, terms)` is an exact figure plus each unknown times its factor. `Sum.of(x)` makes one of a figure, an
  Unknown or a Sum. `+`, `-` and a product by a figure; equal unknowns cancel, so what is left is only what it hangs on.
  `s.known` is True where no unknown is left, and then `s.const` is the figure.
- `Bounds` holds what an unknown may be. `b.part(payment, leg, part, size)` opens a part, whose size is a figure or a
  Sum of unknowns that are there already; `b.at(payment, leg, part, instant)` gives its unknown at an instant, as a Sum,
  and notes the instant. Each is at least 0, at most the size, and never less than the instant before. Before the first
  open day the walk adds 0, from the last on the size itself: neither is an unknown. An amount nobody has told is
  `b.amount(name)`: at least 0, no greatest value.
- `limits(sum, bounds)` gives (low, high), exact, `None` for no limit.

    b = Bounds()
    b.part('rent[2026-01]', 'cash', 0, 700)
    end = Sum(6000) - b.at('rent[2026-01]', 'cash', 0, (date(2026, 1, 31), 'end'))
    limits(end, b)          # (5300, 6000)

How whole calculations are used
-------------------------------
`follow(calc)` gives what `calc(w)` gives over every way that things may have gone. `calc` is the walk, or a part of it,
written once: it reads its unknowns through `w` and compares through `w`. It gives an amount, or a dict of them by name;
`follow` then gives a `Range` (low, high, `wide`: which of the two may lie too far out) for each. A value that is no
amount comes back as it is where every way agrees, else as `Open`, the question.

- `w.part(payment, leg, part, size)` and `w.moved(payment, leg, part, instant)` are `Bounds.part` and `Bounds.at`;
  `w.amount(name)` is an amount nobody has told. A size may hang on what the calculation has made so far.
- `w.max_(a, …)`, `w.min_(a, …)`, `w.if_(test, yes, no)` (yes where test is above 0), `w.round_(x, unit, mode)`,
  `w.times(x, y)` give amounts.
- `w.holds(x)`, whether x is above 0, and `w.sign(x)` give a truth value and a sign.

What the walk must do for it (part 2 of tally 2.4):
1. Every balance, flow and decided amount that hangs on open money is a Sum, and nothing reads `const` of one that isn't
   `known`. What a decision gives is a Sum of the same unknowns, never a new one.
2. Amounts are compared by `max_`, `min_`, `if_`: a floor of 0, a `when` that moves all or nothing, a band (one `if_` an
   edge). They cost one comparison. `holds` parts the walk in two, and all after it is worked out twice; it is for what
   can't be an amount: which day, which key, whether a movement is there at all.
3. A calculation is worked out several times, once for each way that `holds` makes and once or twice a range for the
   witness, so it keeps nothing between two of them that hangs on an unknown. It asks the same comparisons in the same
   order each time.
4. A look ahead's guess of days after the decision's is a part of its own: its size is what is left at the decision's
   place, `size - w.moved(…, (day, place))`, its name says whose guess it is.
5. An instant is a day and a place in it, a tuple that sorts by time. Before the first open day the walk adds nothing,
   from the last on it adds the size; between, `w.moved`.
6. Where a calculation can be refused on some ways, it gives the refusal as a value on those, and doesn't raise.
7. All that one ask compares belongs in one calculation; asks that share a walk are best given together, as a dict.

How it works
------------
What `max_` and the others make of unknowns is one more unknown, tied to what it was made of (`Above`, `Gate`,
`Rounded`, `Times`): the walk goes on as one, and what two ways share is worked out once. To find a limit, a linear
program first lets each such value lie anywhere in the hull of what it can be. No way is left out, so its greatest value
is never too far in. Its point is made a way, by working every made value out from the unknowns; where that gives as
much, it is the limit. Else the way parts at the comparison that is farthest off, and each side is solved again, the
best first (`greatest`). A limit is unmarked only when the calculation itself, run once more with every unknown at the
point's figure (`Told`), gives it: the witness. A budget of steps, comparisons and pivots, ends it early; then the limit
is the best that no way passes, and is marked.

All figures are whole numbers and fractions. Money moves in whole steps, so a strict bound is the least step inside, and
a point between two steps parts the way there.
"""
from collections import namedtuple
from fractions import Fraction
from heapq import heappop, heappush
from math import gcd, lcm

ZERO, ONE = Fraction(0), Fraction(1)

Unknown = namedtuple('Unknown', 'payment leg part instant')
Unknown.__doc__ = "How much of a payment's part had moved by an instant."
Amount = namedtuple('Amount', 'name')
Amount.__doc__ = 'An amount nobody has told: the same one wherever its name is met.'


def exact(x):
    """x as a Fraction; a float is refused, since it isn't the figure somebody wrote."""
    if isinstance(x, Fraction):
        return x
    if isinstance(x, float):
        raise TypeError('a float is no exact figure: %r' % x)
    return Fraction(x)


class Sum:
    """An exact figure and a map from unknown to its factor (none is 0)."""
    __slots__ = ('const', 'terms', '_hash')

    def __init__(self, const=0, terms=()):
        self.const = exact(const)
        self.terms = {u: f for u, f in ((u, exact(f)) for u, f in dict(terms).items()) if f}
        self._hash = None

    @staticmethod
    def of(x):
        if isinstance(x, Sum):
            return x
        if isinstance(x, (Unknown, Amount)):
            return Sum(0, {x: ONE})
        return Sum(x)

    @staticmethod
    def _made(const, terms):
        s = Sum.__new__(Sum)
        s.const, s.terms, s._hash = const, terms, None
        return s

    @property
    def known(self):
        return not self.terms

    def _plus(self, o, sign):
        o = Sum.of(o)
        if not o.terms:
            return Sum._made(self.const + sign * o.const, self.terms)
        terms = dict(self.terms)
        for u, f in o.terms.items():
            g = terms.get(u, 0) + sign * f
            if g:
                terms[u] = g
            else:
                del terms[u]
        return Sum._made(self.const + sign * o.const, terms)

    def __add__(self, o):
        return self._plus(o, 1)

    __radd__ = __add__

    def __sub__(self, o):
        return self._plus(o, -1)

    def __rsub__(self, o):
        return Sum.of(o)._plus(self, -1)

    def __neg__(self):
        return self * -1

    def __mul__(self, x):
        """By a figure, or by a Sum that is one."""
        if isinstance(x, Sum):
            if not x.known and not self.known:
                raise TypeError('a product of two unknowns is Ways.times')
            if not x.known:
                return x * self.const
            x = x.const
        x = exact(x)
        if not x:
            return Sum()
        return Sum._made(self.const * x, {u: f * x for u, f in self.terms.items()})

    __rmul__ = __mul__

    def __eq__(self, o):
        if not isinstance(o, Sum):
            if not isinstance(o, (int, Fraction)):
                return NotImplemented
            return not self.terms and self.const == o
        return self.const == o.const and self.terms == o.terms

    def __hash__(self):
        if self._hash is None:
            self._hash = hash((self.const, frozenset(self.terms.items()))) if self.terms else hash(self.const)
        return self._hash

    def __repr__(self):
        return 'Sum(%s%s)' % (self.const, ''.join(' %s %s·%s' % ('-' if f < 0 else '+', abs(f), u)
                                                  for u, f in self.terms.items()))


class Part:
    """One part of a payment's leg: its size, and the instants at which it is read, in order."""
    __slots__ = ('key', 'size', 'step', 'instants')

    def __init__(self, key, size, step):
        self.key, self.size, self.step, self.instants = key, size, step, []


class Bounds:
    """What each unknown may be. A part's size may hang on parts and amounts opened before it, so `order` has every
    unknown after those its limits hang on."""

    def __init__(self, step=Fraction(1, 100)):
        self.step = exact(step)         # the smallest amount that moves, where a part doesn't say its own
        self.parts = {}                 # (payment, leg, part) -> Part
        self.amounts = {}               # Amount -> (low, high or None, step)
        self.order = []                 # the keys of both, as opened

    def part(self, payment, leg, part, size, instants=(), step=None):
        """Open a part. Its size is at least 0 whichever way things went, or this is refused: a size that may be below
        0 would rule out the ways that make it so, and a limit would lie too far in."""
        key = (payment, leg, part)
        if key in self.parts:
            raise ValueError('the part %r is there already' % (key,))
        size = Sum.of(size)
        low = limits(size, self)[0]
        if low is None or low < 0:
            raise ValueError('the size of %r may be below 0: %s' % (key, low))
        self.parts[key] = Part(key, size, self.step if step is None else exact(step))
        self.order.append(key)
        for t in instants:
            self.at(payment, leg, part, t)
        return key

    def at(self, payment, leg, part, instant):
        """How much of the part had moved by the instant, as a Sum."""
        p = self.parts[(payment, leg, part)]
        if instant not in p.instants:
            p.instants.append(instant)
            p.instants.sort()
        return Sum._made(ZERO, {Unknown(payment, leg, part, instant): ONE})

    def amount(self, name, low=0, high=None, step=None):
        """An amount nobody has told, as a Sum; asked for twice, it is the same one."""
        a = Amount(name)
        low, high, step = exact(low), None if high is None else exact(high), self.step if step is None else exact(step)
        if self.amounts.setdefault(a, (low, high, step)) != (low, high, step):
            raise ValueError('%r has other limits already' % name)
        if a not in self.order:
            self.order.append(a)
        return Sum._made(ZERO, {a: ONE})


def limits(s, bounds):
    """(low, high) of a plain sum: its least and greatest value, None for no limit. Both are reached."""
    s = Sum.of(s)
    if s.known:
        return s.const, s.const
    high = _greatest(-s, bounds)
    return (None if high is None else -high), _greatest(s, bounds)


def _greatest(s, bounds):
    """From the last part opened to the first, each at its best. A part's unknowns rise from 0 to its size, so the sum
    of factor times unknown is greatest where all of it moves at one instant (or never): the size times the greatest
    sum of the factors from an instant on. The size, never below 0, then stands in the sum in their place."""
    const, terms = s.const, dict(s.terms)
    for key in reversed(bounds.order):
        if not terms:
            break
        if isinstance(key, Amount):
            f = terms.pop(key, 0)
            if f:
                low, high, _step = bounds.amounts[key]
                if f > 0 and high is None:
                    return None
                const += f * (high if f > 0 else low)
            continue
        p = bounds.parts[key]
        best = tail = ZERO
        for t in reversed(p.instants):
            tail += terms.pop(Unknown(*key, t), 0)
            best = max(best, tail)
        if best:
            const += best * p.size.const
            for u, f in p.size.terms.items():
                terms[u] = terms.get(u, 0) + best * f
    if terms:
        raise KeyError('no bounds for %r' % (next(iter(terms)),))
    return const


# -- the exact linear program -------------------------------------------------------------------------------------------

class Spent(Exception):
    """The budget of steps is used up."""


class Steps:
    """A budget: a comparison and a pivot are one step each."""
    __slots__ = ('left', 'used')

    def __init__(self, n):
        self.left, self.used = n, 0

    def take(self):
        self.used += 1
        self.left -= 1
        if self.left < 0:
            raise Spent()


def _whole(const, terms, den=1):
    """den, const and terms as whole numbers without a common divisor, den above 0."""
    m = lcm(den.denominator, const.denominator, *[f.denominator for f in terms.values()])
    d, c = int(den * m), int(const * m)
    t = {j: int(f * m) for j, f in terms.items() if f}
    return _less(d, c, t)


def _less(d, c, t):
    g = gcd(d, c)
    if g != 1:
        g = gcd(g, *t.values())
        if g > 1:
            return d // g, c // g, {j: f // g for j, f in t.items()}
    return d, c, t


class Table:
    """The simplex method's dictionary, in whole numbers. Every variable is at least 0; one with a row stands for
    (const + sum of factor times free variable) / den, a free one is 0 at the point the table is at. `goal` is the row
    to make as great as can be. Rows are never changed in place, so a copy of a table is a copy of its lists."""
    __slots__ = ('rows', 'goal', 'new', 'steps')

    def __init__(self, steps):
        self.rows, self.goal, self.new, self.steps = {}, (1, 0, {}), 0, steps

    def copy(self, steps):
        t = Table(steps)
        t.rows, t.goal, t.new = dict(self.rows), self.goal, self.new
        return t

    def column(self):
        self.new += 1
        return self.new

    def inline(self, const, terms):
        """A linear expression over variables, over the free ones."""
        out = {}
        for j, f in terms.items():
            row = self.rows.get(j)
            if row is None:
                out[j] = out.get(j, ZERO) + f
            else:
                f = f / row[0]
                const += f * row[1]
                for k, a in row[2].items():
                    out[k] = out.get(k, ZERO) + f * a
        return _whole(const, out)

    def hold(self, const, terms):
        """From now on the expression is at least 0."""
        self.rows[self.column()] = self.inline(const, terms)

    def pivot(self, leave, enter):
        self.steps.take()
        d, c, t = self.rows.pop(leave)
        a = t[enter]
        s = -1 if a > 0 else 1
        nd, nc = abs(a), s * c
        nt = {j: s * f for j, f in t.items() if j != enter}
        nt[leave] = -s * d
        nd, nc, nt = _less(nd, nc, nt)
        for b, row in self.rows.items():
            if enter in row[2]:
                self.rows[b] = _swap(row, enter, nd, nc, nt)
        if enter in self.goal[2]:
            self.goal = _swap(self.goal, enter, nd, nc, nt)
        self.rows[enter] = (nd, nc, nt)

    def mend(self):
        """The dual method: from a goal that no free variable betters to a point where every variable is at least 0.
        False where there is none."""
        still = 0
        while True:
            out = None
            for b, row in self.rows.items():
                if row[1] < 0 and (out is None or (b < out if still > STILL else
                                                   (row[1], b) < (self.rows[out][1], out))):
                    out = b
            if out is None:
                return True
            goal, best, n, m = self.goal[2], None, 0, 1
            for j, a in self.rows[out][2].items():
                if a > 0:
                    c = -goal.get(j, 0)
                    x = c * m - n * a
                    if best is None or x < 0 or x == 0 and j < best:
                        best, n, m = j, c, a
            if best is None:
                return False
            still = 0 if n and still <= STILL else still + 1
            self.pivot(out, best)

    def climb(self):
        """The primal method, from a point where every variable is at least 0: None at the greatest value, or the free
        variable along which the goal has no limit."""
        still = 0
        while True:
            enter = None
            for j, c in self.goal[2].items():
                if c > 0 and (enter is None or (j < enter if still > STILL else (-c, j) < (-self.goal[2][enter], enter))):
                    enter = j
            if enter is None:
                return None
            out, n, m = None, 0, 1
            for b, row in self.rows.items():
                a = -row[2].get(enter, 0)
                if a > 0:
                    x = row[1] * m - n * a
                    if out is None or x < 0 or x == 0 and b < out:
                        out, n, m = b, row[1], a
            if out is None:
                return enter
            still = 0 if n and still <= STILL else still + 1
            self.pivot(out, enter)

    def start(self):
        """To any point where every variable is at least 0; False where there is none. It makes the free variables' sum
        small on the way, a goal that nothing betters at the start."""
        free = set()
        for row in self.rows.values():
            free.update(row[2])
        self.goal = (1, 0, dict.fromkeys(sorted(free), -1))
        return self.mend()

    def aim(self, const, terms):
        self.goal = self.inline(const, terms)


STILL = 40      # so many steps in place, and the least variable goes first, which can't go round in a ring (Bland)


def _swap(row, enter, nd, nc, nt):
    """The row with the free variable `enter` written as (nc + nt) / nd."""
    d, c, t = row
    e = t[enter]
    if nd != 1:
        g = gcd(nd, e)
        k, e = nd // g, e // g
    else:
        k = 1
    if k == 1:
        t = dict(t)
    else:
        d, c, t = d * k, c * k, {j: f * k for j, f in t.items()}
    del t[enter]
    for j, f in nt.items():
        x = t.get(j, 0) + e * f
        if x:
            t[j] = x
        else:
            del t[j]
    c += e * nc
    return _less(d, c, t) if d != 1 else (d, c, t)


# -- what a comparison, a rounding and a product make of unknowns -------------------------------------------------------

class Made:
    """The n-th value that a calculation worked out of unknowns: an unknown itself, tied to what made it."""
    __slots__ = ('n',)

    def __init__(self, n):
        self.n = n

    def __repr__(self):
        return 'Made(%d)' % self.n


class Opening:
    """The name of the unknown between 0 and 1 that says how far a gate is open."""
    __slots__ = ()



def _gcd(a, b):
    return Fraction(gcd(a.numerator * b.denominator, b.numerator * a.denominator), a.denominator * b.denominator)


def _value(s, val):
    return s.const + sum([f * val[u] for u, f in s.terms.items()], ZERO)


class Above:
    """max(0, d), where d may be above 0 and may be below."""

    def __init__(self, way, d):
        self.d, self.reads = d, (d,)
        self.dl, self.dh = way.span(d)
        self.low, self.high = ZERO, self.dh
        self.step = way.measure(d)
        self.least = way.least_above(d)

    def value(self, val):
        return max(ZERO, _value(self.d, val))

    def line(self, up):
        """A sum of what it reads that is never below it (`up`), or never above it."""
        if up:
            if self.dl is None:
                return None if self.dh is None else Sum(self.dh)
            if self.dh is None:
                return self.d - self.dl
            return (self.d - self.dl) * (self.dh / (self.dh - self.dl))
        return self.d if self.dl is not None and (self.dh is None or self.dh > -self.dl) else Sum()

    def rows(self, z, box):
        top = self.line(True)
        return [z - self.d] + ([] if top is None else [top - z])

    def split(self, z, val, box):
        return [([self.d - self.least, self.d - z], box), ([-self.d, -z], box)]


class Gate:
    """v where t is above 0, else 0."""

    def __init__(self, way, t, v):
        self.t, self.v, self.reads = t, v, (t, v)
        self.tl, self.th = way.span(t)
        self.vl, self.vh = way.span(v)
        self.low = None if self.vl is None else min(ZERO, self.vl)
        self.high = None if self.vh is None else max(ZERO, self.vh)
        self.step = way.measure(v)
        self.least = way.least_above(t)
        self.on = None          # the unknown between 0 and 1 that says how far the gate is open; way.gate sets it

    def value(self, val):
        return _value(self.v, val) if _value(self.t, val) > 0 else ZERO

    def line(self, up):
        x = self.high if up else self.low
        return None if x is None else Sum(x)

    def rows(self, z, box):
        a, out = self.on, []
        if self.th is not None:
            out.append(a * self.th - self.t)
        if self.tl is not None:
            out.append(self.t - self.tl - a * (self.least - self.tl))
        if self.vh is not None:
            out += [a * self.vh - z, z - self.v + (1 - a) * self.vh]
        if self.vl is not None:
            out += [z - a * self.vl, self.v - (1 - a) * self.vl - z]
        return out

    def split(self, z, val, box):
        return [([self.t - self.least, z - self.v, self.v - z], box), ([-self.t, z, -z], box)]


class Rounded:
    """d rounded to a multiple of `unit` (L §7.2)."""

    def __init__(self, way, d, unit, mode):
        self.d, self.reads, self.unit, self.mode, self.step = d, (d,), unit, mode, unit
        dl, dh = way.span(d)
        self.low = None if dl is None else rounded(dl, unit, mode)
        self.high = None if dh is None else rounded(dh, unit, mode)
        up, down = {'ceil': (1, 0), 'floor': (0, 1), 'up': (1, 1), 'down': (1, 1)}.get(mode, (HALF, HALF))
        if dl is not None and dl >= 0 or dh is not None and dh <= 0:
            if mode in ('up', 'down'):
                up, down = (1, 0) if (mode == 'up') == (dl is not None and dl >= 0) else (0, 1)
        self.up, self.down = up * unit, down * unit
        self.way = way

    def value(self, val):
        return rounded(_value(self.d, val), self.unit, self.mode)

    def line(self, up):
        return self.d + self.up if up else self.d - self.down

    def rows(self, z, box):
        return ([self.d + self.up - z, z - self.d + self.down] + ([] if self.low is None else [z - self.low])
                + ([] if self.high is None else [self.high - z]))

    def split(self, z, val, box):
        """Between two multiples: those up to k with every d that goes there, and those from k + 1 on."""
        r = self.value(val)
        k = r / self.unit - (0 if _value(z, val) > r else 1)
        edge, up = _edge(int(k), self.mode)
        edge *= self.unit
        below, above = edge - self.d, self.d - edge
        if up:
            below = below - self.way.least_above(below)
        else:
            above = above - self.way.least_above(above)
        return [([k * self.unit - z, below], box), ([z - (k + 1) * self.unit, above], box)]


class Times:
    """x times y, both unknown."""

    def __init__(self, way, x, y):
        self.x, self.y, self.reads = x, y, (x, y)
        self.box, (self.yl, self.yh) = way.span(x), way.span(y)
        ends = [None if a is None or b is None else a * b for a in self.box for b in (self.yl, self.yh)]
        self.low, self.high = (None, None) if None in ends else (min(ends), max(ends))
        self.step = way.measure(x) * way.measure(y)
        self.of, self.gap = way.lattice(x)

    def value(self, val):
        return _value(self.x, val) * _value(self.y, val)

    line = Gate.line

    def rows(self, z, box):
        """No way leaves the hull of the product over the box (McCormick)."""
        xl, xh = box
        x, y, yl, yh, out = self.x, self.y, self.yl, self.yh, []
        if xl == xh and xl is not None:
            return [y * xl - z, z - y * xl]
        if xl is not None and yl is not None:
            out.append(z - y * xl - x * yl + xl * yl)
        if xh is not None and yh is not None:
            out.append(z - y * xh - x * yh + xh * yh)
        if xh is not None and yl is not None:
            out.append(y * xh + x * yl - xh * yl - z)
        if xl is not None and yh is not None:
            out.append(y * xl + x * yh - xl * yh - z)
        return out

    def split(self, z, val, box):
        xl, xh = box
        m = _value(self.x, val)
        m = self.of + (m - self.of) // self.gap * self.gap
        if xh is not None and m >= xh:
            m = xh - self.gap
        more = m + self.gap
        return [([m - self.x] + self.rows(z, (xl, m)), (xl, m)),
                ([self.x - more] + self.rows(z, (more, xh)), (more, xh))]


def _edge(k, mode):
    """Where the numbers that go to k end and those that go to k + 1 begin, in units, and whether the edge itself goes
    up."""
    if mode == 'floor' or mode == 'down' and k >= 0 or mode == 'up' and k < 0:
        return Fraction(k + 1), True
    if mode in ('ceil', 'up', 'down'):
        return Fraction(k), False
    if mode not in ('half-up', 'half-down', 'half-even'):
        raise ValueError('%s is not a rounding mode' % mode)
    return k + HALF, k % 2 == 1 if mode == 'half-even' else (k >= 0) == (mode == 'half-up')


def rounded(x, unit, mode):
    k = x // unit
    if k * unit == x:
        return x
    edge, up = _edge(k, mode)
    return (k + (x >= edge * unit if up else x > edge * unit)) * unit


# -- the two objects a calculation reads from ----------------------------------------------------------------------------

class Reads:
    """What a calculation does with amounts, whichever object it reads from."""

    def max_(self, *xs):
        m = Sum.of(xs[0])
        for x in xs[1:]:
            m = m + self.above(x - m)
        return m

    def min_(self, *xs):
        m = Sum.of(xs[0])
        for x in xs[1:]:
            m = m - self.above(m - x)
        return m

    def if_(self, test, yes, no):
        """`yes` where test is above 0, else `no`."""
        return no + self.gate(test, yes - Sum.of(no))

    def sign(self, x):
        return 1 if self.holds(x) else -1 if self.holds(-Sum.of(x)) else 0


class Told(Reads):
    """A calculation read with every unknown at a figure: one way that things may have gone, whatever the figures. An
    unknown that the point doesn't have stands at the last one of its part before it."""

    def __init__(self, point):
        self.point, self.sizes, self.at_ = point, {}, {}
        for u, x in point.items():
            if isinstance(u, Unknown):
                self.at_.setdefault(u[:3], []).append((u.instant, x))

    def part(self, payment, leg, part, size, step=None):
        self.sizes[(payment, leg, part)] = max(ZERO, Sum.of(size).const)

    def moved(self, payment, leg, part, instant):
        key = (payment, leg, part)
        return Sum(min(self.sizes[key], max([x for t, x in self.at_.get(key, ()) if t <= instant], default=ZERO)))

    def amount(self, name, low=0, high=None, step=None):
        return Sum(self.point.get(Amount(name), low))

    def above(self, d):
        return Sum(max(ZERO, Sum.of(d).const))

    def gate(self, t, v):
        return Sum.of(v) if Sum.of(t).const > 0 else Sum()

    def round_(self, x, unit, mode):
        return Sum(rounded(Sum.of(x).const, exact(unit), mode))

    def times(self, x, y):
        return Sum.of(x) * Sum.of(y)

    def holds(self, x):
        return Sum.of(x).const > 0


class Way(Reads):
    """A calculation read with its unknowns open. What a comparison of amounts makes is one more unknown, tied to what
    it was made of, so the calculation goes on as one; only `holds` parts it, and `pre` says which side to take."""

    def __init__(self, pre, steps, step):
        self.b = Bounds(step)
        self.pre, self.steps = pre, steps
        self.log = []               # what each fork chose
        self.made, self.memo = [], {}
        self.sizes = {}             # a part's key -> its size, as the calculation gave it
        self.assumed = {}           # Sum -> whether it is above 0 on this way
        self.held = []              # the same as sums that are at least 0

    # -- unknowns
    def part(self, payment, leg, part, size, step=None):
        """Open a part (Bounds.part). A size that may be below 0 counts as 0 there."""
        key, size = (payment, leg, part), Sum.of(size)
        old = self.sizes.get(key)
        if old is not None:
            if old != size:
                raise ValueError('the part %r has another size already' % (key,))
            return
        self.sizes[key] = size
        size = self.above(size)
        step = self.b.step if step is None else exact(step)
        self.b.parts[key] = Part(key, size, _gcd(step, self.measure(size)) if size != 0 else step)
        self.b.order.append(key)

    def moved(self, payment, leg, part, instant):
        return self.b.at(payment, leg, part, instant)

    def amount(self, name, low=0, high=None, step=None):
        return self.b.amount(name, low, high, step)

    # -- what is known of a sum
    def lattice(self, s):
        """(c, g): the sum is c and some whole multiple of g, whichever way things went."""
        g = ZERO
        for u, f in s.terms.items():
            g = _gcd(g, f * self.step_of(u))
        return s.const, g

    def step_of(self, u):
        if isinstance(u, Unknown):
            return self.b.parts[u[:3]].step
        return self.b.amounts[u][2] if isinstance(u, Amount) else self.made[u.n].step

    def measure(self, s):
        """The sum is a whole multiple of this."""
        c, g = self.lattice(s)
        return _gcd(c, g)

    def least_above(self, s):
        """The least figure above 0 that the sum may be: a strict bound is this step inside."""
        c, g = self.lattice(s)
        return c % g or g

    def span(self, s):
        """(low, high) of a sum, neither too far in: what each made value reads is put in its place by a line that it
        never passes."""
        low = self._top(-s)
        return None if low is None else -low, self._top(s)

    def _top(self, s):
        const, terms = s.const, dict(s.terms)
        for key in reversed(self.b.order):
            if not terms:
                break
            if type(key) is tuple:
                p = self.b.parts[key]
                best = tail = ZERO
                for t in reversed(p.instants):
                    tail += terms.pop(Unknown(*key, t), 0)
                    best = max(best, tail)
                f, by = best, p.size
            else:
                f = terms.pop(key, 0)
                if not f:
                    continue
                if type(key) is Amount:
                    by = self.b.amounts[key][f > 0]
                    by = None if by is None else Sum(by)
                else:
                    by = self.made[key.n].line(f > 0)
            if not f:
                continue
            if by is None:
                return None
            const += f * by.const
            for u, a in by.terms.items():
                x = terms.get(u, 0) + f * a
                if x:
                    terms[u] = x
                else:
                    del terms[u]
        return const

    # -- what makes a value
    def _make(self, key, kind, *args):
        hit = self.memo.get(key)
        if hit is None:
            self.steps.take()
            m = Made(len(self.made))
            d = kind(self, *args)
            if kind is Gate:
                d.on = self.b.amount(Opening(), 0, 1, 1)
            self.made.append(d)
            self.b.order.append(m)
            hit = self.memo[key] = Sum._made(ZERO, {m: ONE})
        return hit

    def above(self, d):
        """max(0, d)."""
        d = Sum.of(d)
        side = self.side(d)
        if side is not None:
            return d if side else Sum()
        if ('above', -d) in self.memo:
            return self.memo[('above', -d)] + d
        return self._make(('above', d), Above, d)

    def side(self, d):
        """Whether d is above 0, where what is assumed so far decides it, else None. One that is 0 or more is True:
        for `above` the two are the same."""
        if d.known:
            return d.const > 0
        if d in self.assumed:
            return self.assumed[d]
        if self.assumed.get(-d):
            return False
        low, high = self.span(d)
        return True if low is not None and low >= 0 else False if high is not None and high <= 0 else None

    def gate(self, t, v):
        """v where t is above 0, else 0."""
        t, v = Sum.of(t), Sum.of(v)
        if t.known or v == 0 or t in self.assumed or self.assumed.get(-t):
            return v if v != 0 and (t.const > 0 if t.known else self.assumed.get(t, False)) else Sum()
        if v == t:
            return self.above(t)
        if v == -t:
            return -self.above(t)
        low, high = self.span(t)
        if low is not None and low > 0:
            return v
        if high is not None and high <= 0:
            return Sum()
        return self._make(('gate', t, v), Gate, t, v)

    def round_(self, x, unit, mode):
        x, unit = Sum.of(x), exact(unit)
        c, g = self.lattice(x)
        if (c / unit).denominator == 1 and (g / unit).denominator == 1:
            return x
        if x.known:
            return Sum(rounded(x.const, unit, mode))
        return self._make(('round', x, unit, mode), Rounded, x, unit, mode)

    def times(self, x, y):
        x, y = Sum.of(x), Sum.of(y)
        if x.known or y.known:
            return x * y
        if ('times', y, x) in self.memo:
            return self.memo[('times', y, x)]
        return self._make(('times', x, y), Times, x, y)

    # -- the fork
    def holds(self, x):
        """Whether x is above 0: a truth value, so the calculation parts here unless what is assumed decides it."""
        x = Sum.of(x)
        if x.known:
            return x.const > 0
        if x in self.assumed:
            return self.assumed[x]
        if self.assumed.get(-x):
            return False
        self.steps.take()
        low, high = self.span(x)
        if low is not None and low > 0:
            return True
        if high is not None and high <= 0:
            return False
        i = len(self.log)
        yes, no = x - self.least_above(x), -x
        if i < len(self.pre):
            side, both = self.pre[i]
        else:
            f = Frame(self, [x])
            can = [f.fits([s], self.steps) for s in (yes, no)]
            side, both = can[0] or not can[1], all(can)
        self.log.append((side, both))
        self.assumed[x] = side
        self.held.append(yes if side else no)
        return side


HALF = Fraction(1, 2)


# -- the search --------------------------------------------------------------------------------------------------------------

class Frame:
    """The linear program of some sums on one way: every unknown they hang on, what each may be, and what the way
    assumes."""

    def __init__(self, way, sums):
        self.way = way
        self.instants, self.keys, todo = {}, set(), list(sums) + way.held
        while todo:
            for u in todo.pop().terms:
                if isinstance(u, Unknown):
                    key = u[:3]
                    if key not in self.instants:
                        self.instants[key] = set()
                        self.keys.add(key)
                        todo.append(way.b.parts[key].size)
                    self.instants[key].add(u.instant)
                elif u not in self.keys:
                    self.keys.add(u)
                    if isinstance(u, Made):
                        d = way.made[u.n]
                        todo += d.reads
                        if isinstance(d, Gate):
                            todo.append(d.on)
        self.instants = {k: sorted(v) for k, v in self.instants.items()}
        self.order = [k for k in way.b.order if k in self.keys]
        self.made = [k for k in self.order if type(k) is Made]
        self.cols = {}      # Unknown's (part key, place), Amount or Made -> its columns
        self.root = None

    def build(self, steps):
        """The table at a point that fits, or None where there is none."""
        t, way = Table(steps), self.way
        for key in self.order:
            if type(key) is tuple:
                self.cols[key] = [t.column() for _ in self.instants[key]]
            elif type(key) is Amount:
                self.cols[key] = (t.column(), way.b.amounts[key][0])
            else:
                low = way.made[key.n].low
                self.cols[key] = (t.column(), low) if low is not None else (t.column(), ZERO, t.column())
        for key in self.order:
            if type(key) is tuple:
                size = way.b.parts[key].size
                c, terms = self.over(size)
                for j in self.cols[key]:
                    terms[j] = terms.get(j, ZERO) - 1
                t.hold(c, terms)
            elif type(key) is Amount:
                low, high, _step = way.b.amounts[key]
                if high is not None:
                    t.hold(high - low, {self.cols[key][0]: -ONE})
            else:
                d = way.made[key.n]
                for s in d.rows(Sum._made(ZERO, {key: ONE}), getattr(d, 'box', None)):
                    t.hold(*self.over(s))
        for s in way.held:
            t.hold(*self.over(s))
        self.root = t if t.start() else None
        return self.root

    def over(self, s):
        """A sum over the table's columns. What moved by an instant is the sum of what moved at each up to it."""
        const, out, parts = s.const, {}, {}
        for u, f in s.terms.items():
            if isinstance(u, Unknown):
                parts.setdefault(u[:3], {})[u.instant] = f
                continue
            c = self.cols[u]
            out[c[0]] = f
            const += f * c[1]
            if len(c) > 2:
                out[c[2]] = -f
        for key, at in parts.items():
            tail = ZERO
            for t, j in zip(reversed(self.instants[key]), reversed(self.cols[key])):
                tail += at.get(t, 0)
                if tail:
                    out[j] = tail
        return const, out

    def fits(self, more, steps):
        """Whether the way's program has a point where these are at least 0 too."""
        t = self.root or self.build(steps)
        if t is None:
            return False
        t = t.copy(steps)
        for s in more:
            t.hold(*self.over(s))
        return t.start()

    def point(self, table, ray=None, far=0):
        """Each unknown's figure at the table's point, or so far along a free variable from there."""
        def col(j):
            row = table.rows.get(j)
            if row is None:
                return Fraction(far if j == ray else 0)
            return Fraction(row[1] + (row[2].get(ray, 0) * far if ray is not None else 0), row[0])
        val = {}
        for key in self.order:
            c = self.cols[key]
            if type(key) is tuple:
                x = ZERO
                for t, j in zip(self.instants[key], c):
                    x += col(j)
                    val[Unknown(*key, t)] = x
            else:
                val[key] = c[1] + col(c[0]) - (col(c[2]) if len(c) > 2 else 0)
        return val

    def settle(self, val):
        """A way that may have been, next to the program's point: whole steps, and every made value as it is made.
        None where it leaves what the way assumes."""
        way, out = self.way, {}
        for key in self.order:
            if type(key) is tuple:
                p = way.b.parts[key]
                size = max(ZERO, _value(p.size, out))
                for t in self.instants[key]:
                    u = Unknown(*key, t)
                    out[u] = min(size, val[u] // p.step * p.step)
            elif type(key) is Amount:
                low, high, step = way.b.amounts[key]
                out[key] = low + (val[key] - low) // step * step
            else:
                out[key] = way.made[key.n].value(out)
        return None if any(_value(s, out) < 0 for s in way.held) else out

    def split(self, val, box):
        """Two halves that hold every way and not this point: [(rows to add, the products' boxes)]."""
        worst, at = ZERO, None
        for m in self.made:
            off = abs(val[m] - self.way.made[m.n].value(val))
            if off > worst:
                worst, at = off, m
        if at is not None:
            d = self.way.made[at.n]
            halves = d.split(Sum._made(ZERO, {at: ONE}), val, box.get(at, getattr(d, 'box', None)))
            return [(rows, box if b is None else {**box, at: b}) for rows, b in halves]
        for key in self.order:
            if type(key) is tuple:
                p = self.way.b.parts[key]
                size = _value(p.size, val)
                us = [(Unknown(*key, t), p.step, size) for t in self.instants[key]]
                low = ZERO
            elif type(key) is Amount and not isinstance(key.name, Opening):
                low, high, step = self.way.b.amounts[key]
                us = [(key, step, high)]
            else:
                continue
            for u, step, size in us:
                k = (val[u] - low) / step
                if k.denominator != 1 and val[u] != size:
                    s = Sum._made(ZERO, {u: ONE})
                    k = low + k // 1 * step
                    return [([k - s], box), ([s - k - step], box)]
        raise AssertionError('a point with nothing to part')


FAR = 10 ** 40      # farther than any figure of a text


def greatest(ways, steps):
    """The greatest value over [(Way, Sum)]: (limit or None, whether a way gives it, that way's point, tables made).

    Best first: a program that lets a made value lie anywhere in its hull has a greatest value no way passes. Its
    point, settled, is a way; where that gives as much, it is the limit. Else the program is parted at the made value
    that is farthest from what it is made of, and the two halves wait in line by their greatest values. So a comparison
    is followed both ways only where the limit hangs on it, and two ways are never followed apart for one that it
    doesn't hang on. When the steps are used up, the line's first value is a limit too far out at most."""
    line, best, at, n, tables = [], None, None, 0, 0
    for way, s in ways:
        c, g = way.lattice(s)
        n -= 1
        heappush(line, (_first(way._top(s)), n, way, s, c, g, None, None, (), {}))
    while line:
        item = heappop(line)
        bound = None if item[0][0] == 0 else -item[0][1]
        if best is not None and bound is not None and bound <= best:
            return best, True, at, tables
        _f, _n, way, s, c, g, frame, table, rows, box = item
        try:
            if frame is None:
                frame = Frame(way, [s])
                table = frame.build(steps)
                tables += 1
                if table is None:
                    continue
                table = table.copy(steps)
                table.aim(*frame.over(s))
                ray = table.climb()
            elif rows:
                table, ray = table.copy(steps), None
                goal = table.goal
                solved = all(x <= 0 for x in goal[2].values())
                for r in rows:
                    table.hold(*frame.over(r))
                tables += 1
                if solved:
                    if not table.mend():
                        continue
                else:
                    if not table.start():
                        continue
                    table.aim(*frame.over(s))
                    ray = table.climb()
            else:
                ray = next((j for j, x in table.goal[2].items() if x > 0), None)
        except Spent:
            return (None if bound is None else bound if best is None else max(bound, best)), False, at, tables
        if ray is not None:
            val = frame.point(table, ray, FAR)
            out, far = frame.settle(val), frame.settle(frame.point(table, ray, 2 * FAR))
            if out is not None and far is not None and _value(s, far) - _value(s, out) >= FAR // 10 ** 20:
                return None, True, out, tables
            new = None
        else:
            new = Fraction(table.goal[1], table.goal[0])
            if g:
                new = c + (new - c) // g * g
            if bound is not None:
                new = min(new, bound)
            if best is not None and new <= best:
                continue
            if line and _first(new) > line[0][0]:
                heappush(line, (_first(new), item[1], way, s, c, g, frame, table, (), box))
                continue
            val = frame.point(table)
            out = frame.settle(val)
            if out is not None:
                x = _value(s, out)
                if best is None or x > best:
                    best, at = x, out
                if x == new:
                    # nothing in the line passes it once those above it are done
                    heappush(line, (_first(new), item[1], way, s, c, g, frame, table, (), box))
                    continue
        for more, b in frame.split(val, box):
            n -= 1
            heappush(line, (_first(new), n, way, s, c, g, frame, table, more, b))
    return best, True, at, tables


def _first(bound):
    """The place in the line: no limit first, then the greatest."""
    return (0, 0) if bound is None else (1, -bound)


# -- the answers -------------------------------------------------------------------------------------------------------------

STEPS = 20000       # the steps of one limit
WAYS = 2000         # how many ways `holds` may part a calculation into

Open = namedtuple('Open', 'wide')
Open.__doc__ = 'No amount, and not the same on every way: the question. `wide`: the budget ended before it was sure.'


class Range:
    """An amount's limits: None for no limit. `wide` names those that may lie too far out ('low', 'high'); every other
    one is what the calculation gives with the unknowns at `at_low` or `at_high`."""
    __slots__ = ('low', 'high', 'wide', 'at_low', 'at_high', 'steps', 'tables', 'on')

    def __init__(self, low, high, wide=(), at_low=None, at_high=None, steps=0, tables=0, on=()):
        self.low, self.high, self.wide, self.at_low, self.at_high = low, high, tuple(wide), at_low, at_high
        self.steps, self.tables, self.on = steps, tables, on

    @property
    def figure(self):
        """The two limits meet: a figure, which asks nothing."""
        return self.low is not None and self.low == self.high

    def __repr__(self):
        return 'Range(%s .. %s%s)' % (self.low, self.high, ', wide: ' + ' '.join(self.wide) if self.wide else '')


def follow(calc, steps=STEPS, ways=WAYS, step=Fraction(1, 100)):
    """What the calculation gives over every way: a Range for an amount (a Sum), the value itself for anything else that
    is the same on every way, else Open. Where calc gives a dict, a dict of these by its names."""
    done, pre, cut = [], [], False
    while pre is not None:
        if len(done) == ways:
            cut = True
            break
        w = Way(pre, Steps(steps), step)
        try:
            out = calc(w)
        except Spent:
            cut = True
            break
        done.append((w, out if isinstance(out, dict) else {None: out}))
        pre = list(w.log)
        while pre and not (pre[-1][0] and pre[-1][1]):
            pre.pop()
        if pre:
            pre[-1] = (False, True)
        else:
            pre = None
    names, told = [], {}
    for _w, out in done:
        names += [n for n in out if n not in names]
    ans = {n: _answer(n, [(w, out.get(n)) for w, out in done], cut, calc, steps, told) for n in names}
    return ans[None] if names == [None] else ans


def _amount(x):
    return isinstance(x, (Sum, Unknown, Amount))


def _answer(name, outs, cut, calc, steps, told):
    if not all(_amount(x) for _w, x in outs):
        return _value_of(outs, cut, steps)
    if cut:
        return Range(None, None, ('low', 'high'))
    outs = [(w, Sum.of(x)) for w, x in outs]
    if all(s.known for _w, s in outs) and len(set(s.const for _w, s in outs)) == 1:
        return Range(outs[0][1].const, outs[0][1].const)
    ends, wide, used, tables = [], [], 0, 0
    for side, word in ((-1, 'low'), (1, 'high')):
        count = Steps(steps)
        x, proved, at, n = greatest([(w, s * side) for w, s in outs], count)
        used, tables = used + count.used, tables + n
        if proved and at is None:
            raise AssertionError('no way at all: %r' % (name,))
        if proved and x is not None:
            # the witness: the calculation itself, with every unknown at the point's figure
            point = {u: v for u, v in at.items() if not isinstance(u, Made)}
            key = frozenset(point.items())
            if key not in told:
                got = calc(Told(point))
                told[key] = got if isinstance(got, dict) else {None: got}
            got = told[key].get(name)
            proved = _amount(got) and Sum.of(got) == x * side
        if not proved:
            wide.append(word)
        ends.append((None if x is None else x * side, at if proved else None))
    return Range(ends[0][0], ends[1][0], wide, ends[0][1], ends[1][1], used, tables,
                 _hangs_on(outs))


def _hangs_on(outs):
    """The parts (their keys) and the untold amounts (their names) that the amount was worked out of, in order."""
    on = {}
    for w, s in outs:
        for key in Frame(w, [s]).order:
            if type(key) is tuple:
                on[key] = 1
            elif type(key) is Amount and not isinstance(key.name, Opening):
                on[key.name] = 1
    return tuple(on)


def _value_of(outs, cut, steps):
    """A value that is no amount: the same on every way that can be, or the question."""
    seen, sure = [], True
    for w, x in outs:
        if any(x == y for y, _s in seen):
            continue
        x_there = not w.held
        if not x_there:
            best, proved, at, _n = greatest([(w, Sum())], Steps(steps))
            if best is None and proved:
                continue            # no way goes here
            x_there = proved and at is not None
        seen.append((x, x_there))
    if len(seen) == 1 and not cut:
        return seen[0][0]
    return Open(cut or sum(s for _x, s in seen) < 2)
