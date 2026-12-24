"""A range: an amount that hangs on what is open, with its limits and its questions (L §8.1; forms.md §3; tally 2.4).

A range is a hole that also knows the sum of unknowns it is (`ways.Sum`). `+`, `-`, and a product or a quotient by a
figure keep the sum; whatever else meets one takes it for the hole it is: its questions, with no limits.
"""
from fractions import Fraction

from .values import Num, Hole, fmt


class Range(Hole):
    """An amount within limits. sum: ways.Sum; like: a Num that gives its unit; book: what is known of each unknown,
    {(payment, leg, part): (Size or None, its questions)} (openpay.m_open_bound)."""
    __slots__ = ('sum', 'like', 'book', '_lim')

    def __init__(self, sum, like, book):
        self.sum = sum
        self.like = like
        self.book = book
        self._lim = None
        Hole.__init__(self, questions(sum, book))

    def limits(self):
        if self._lim is None:
            self._lim = limits_of(self.sum, self.book)
        return self._lim


def name_of(x):
    return (x.payment, x.leg, x.part)


def reach(sum, book):
    """The names of the unknowns a sum hangs on, those that a size of one of them hangs on included."""
    out, stack = [], [name_of(x) for x in sum.terms]
    while stack:
        n = stack.pop()
        if n in out:
            continue
        out.append(n)
        size = book[n][0]
        if size is not None and size.sum is not None:
            stack.extend(name_of(x) for x in size.sum.terms)
    return out


def questions(sum, book):
    qs = set()
    for n in reach(sum, book):
        qs |= book[n][1]
    return qs


def num(q, like):
    return Num(q, like.u, money=like.money, isint=like.isint and Fraction(q).denominator == 1)


def make(sum, like, book):
    """The figure a sum comes to, or the range it is."""
    if not sum.terms:
        return num(sum.const, like)
    r = Range(sum, like, book)
    lo, hi = r.limits()
    if lo is not None and lo == hi:
        return num(lo, like)
    return r


def limits_of(sum, book):
    from .ways import Bounds, limits
    b = Bounds()
    for n in reach(sum, book):
        size = book[n][0]
        b.add(n[0], n[1], n[2], None if size is None else size.value())
    return limits(sum, b)


def as_sum(v):
    from .ways import Sum
    return v.sum if isinstance(v, Range) else Sum(v.q, {})


def arith(op, a, b):
    """a op b where one is a range and the other a range or an amount of the same unit, or, for a product or a
    quotient, a figure: the range it is; None where the sum is lost."""
    if op in '+-':
        if not all(isinstance(x, Range) or isinstance(x, Num) and x.enc is None for x in (a, b)):
            return None
        la, lb = (x.like if isinstance(x, Range) else x for x in (a, b))
        if la.u != lb.u:
            return None
        r = a if isinstance(a, Range) else b
        s = as_sum(a) + as_sum(b) if op == '+' else as_sum(a) - as_sum(b)
        return make(s, Num(0, la.u, money=la.money and lb.money), r.book)
    if op == '*' and isinstance(b, Range):
        a, b = b, a
    if op not in '*/' or not isinstance(a, Range) or not isinstance(b, Num) or b.enc is not None or b.u or \
            op == '/' and b.q == 0:
        return None
    k = b.q if op == '*' else 1 / b.q
    return make(a.sum * k, Num(0, a.like.u, money=a.like.money and op == '*' and k.denominator == 1), a.book)


def fmt_range(r):
    """`5 300.00 .. 6 000.00 PLN ?"…" (…)`: the unit once, after the second (forms.md §3)."""
    from .values import fmt_hole
    lo, hi = r.limits()
    if lo is None and hi is None:
        return fmt_hole(r)
    unit = fmt(num(hi if hi is not None else lo, r.like))
    head, sep, u = unit.partition(' ')
    head, u = unit, ''
    if r.like.u:
        head, _sep, u = unit.rpartition(' ')
    los = '' if lo is None else fmt(num(lo, r.like)).rpartition(' ')[0] if r.like.u else fmt(num(lo, r.like))
    his = '' if hi is None else head
    return ' '.join(x for x in (los, '..', his, u, fmt_hole(r)) if x)
