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
"""
from collections import namedtuple
from fractions import Fraction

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
