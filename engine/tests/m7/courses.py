"""The courses of a query, worked out apart from Tally (issue #289; L §5.16 "Courses"). Standard library only; exact
fractions only; no line of it comes from refcore or the engine.

A course is one way the draws a query reads can fall. The model is an ordinary Python function of a `Luck`, which it
asks for each draw it needs. `every` runs the function on what is known so far; when it asks for a draw that isn't
settled yet, the run stops there and is started again once for each value the draw can take. So what the function
never asks for is never drawn, as L §5.16 says, and the number of courses is the function's own.

A draw is a place on the line from 0 to 1 (the spec's uniform u), known only as finely as it has been read: a fact
read again under another distribution splits only where the two part.

`printed` reads one of Tally's output lines back into numbers.
"""
import functools
import re
from fractions import Fraction as F

CAP = 100000  # L §5.16: more courses than this is refused


class Need(Exception):
    """A draw that isn't settled: its address, and the pieces of the line it could lie on, each (from, to, the
    distribution it was read under, its value there)."""

    def __init__(self, at, pieces):
        super().__init__(at)
        self.at, self.pieces = at, pieces


class TooMany(Exception):
    """More courses than the cap: Tally refuses the query (RUN-COURSES)."""


class Refused(Exception):
    """A refusal on a course; its code is the message."""


class Hole(Exception):
    """A fact that is missing on a course (L §8.1)."""


class Empty(Exception):
    """`where` left no course (RUN-EMPTY)."""


class Luck:
    """What one course has settled so far, and the law dates at which it read a draw."""

    def __init__(self, piece):
        self.piece, self.days, self.memo = piece, set(), {}  # piece: address -> the one of Need's pieces it is on

    def draw(self, at, dist, day=None):
        """The value of the draw at address `at`; `dist` is its ((value, weight), ...) in the order of its quantiles,
        a tuple."""
        self.days.add(day)
        lo, hi, last, value = self.piece.get(at, (F(0), F(1), None, None))
        if last is dist:
            return value
        found = [(max(lo, a), min(hi, b), dist, v) for v, a, b in places(dist) if max(lo, a) < min(hi, b)]
        if len(found) > 1:
            raise Need(at, found)
        return found[0][3]

    def chance(self):
        w = F(1)
        for a, b, _, _ in self.piece.values():
            w *= b - a
        return w


@functools.lru_cache(maxsize=None)
def places(dist):
    """[(value, from, to)]: the piece of the line each value of the distribution has, those of no chance left out."""
    total, edge, out = sum(F(w) for _, w in dist), F(0), []
    for value, w in dist:
        if w:
            out.append((value, edge, edge + F(w) / total))
            edge += F(w) / total
    return out


def once(f):
    """A def of a model: worked out once a course for each key. The model's class keeps its Luck in `self.luck` and
    its own name, a string that tells two worlds on one Luck apart, in `self.world`."""
    def g(self, *keys):
        k = (self.world, f.__name__) + keys
        if k not in self.luck.memo:
            self.luck.memo[k] = f(self, *keys)
        return self.luck.memo[k]
    return g


@functools.lru_cache(maxsize=None)
def coin(p, n=1):
    """binomial(n, p) as ((value, chance), ...)."""
    p, out, c = F(p), [], F(1)
    for k in range(n + 1):
        out.append((k, c * p ** k * (1 - p) ** (n - k)))
        c = c * (n - k) / (k + 1)
    return tuple(out)


def every(f, cap=CAP):
    """[(chance, what f gave, its Luck)], one a course, in the order of each draw's own values."""
    out, todo = [], [{}]
    while todo:
        if len(out) + len(todo) > cap:
            raise TooMany()
        piece = todo.pop()
        luck = Luck(piece)
        try:
            got = f(luck)
        except Need as n:
            todo += [{**piece, n.at: p} for p in reversed(n.pieces)]
            continue
        out.append((luck.chance(), got, luck))
    if sum(c for c, _, _ in out) != 1:
        raise AssertionError('the chances of the courses don\'t sum to 1')
    return out


def smallest(terms, q):
    """The type-1 quantile: the smallest value with at least q of the chance at or below it."""
    total, below = sum(c for c, _ in terms), F(0)
    for v in sorted({v for _, v in terms}):
        below += sum(c for c, x in terms if x == v)
        if below >= F(q) * total:
            return v
    raise AssertionError('no quantile')


def query(kind, value, where=None, q=None, cap=CAP):
    """(the answer, how many courses `where` kept, how many there were, the last law date that read a draw).

    `value` and `where` are functions of a Luck. `where` is read first, and a course it drops reads no more. A
    refusal on a course it keeps refuses the query; else a hole on one makes it a hole."""
    def one(luck):
        try:
            if where is not None and not where(luck):
                return None
            return ('value', value(luck))
        except Refused as r:
            return ('refused', str(r))
        except Hole:
            return ('hole', None)
    runs = every(one, cap)
    kept = [(c, got) for c, got, _ in runs if got is not None]
    days = [d for _, _, luck in runs for d in luck.days if d is not None]
    if not kept:
        raise Empty()
    for _, (how, what) in kept:
        if how == 'refused':
            raise Refused(what)
    if any(how == 'hole' for _, (how, _) in kept):
        raise Hole()
    terms = [(c, v) for c, (_, v) in kept]
    total = sum(c for c, _ in terms)
    if kind == 'share':
        answer = sum(c for c, v in terms if v) / total
    elif kind == 'mean':
        answer = sum(c * v for c, v in terms) / total
    else:
        answer = smallest(terms, q)
    return answer, len(kept), len(runs), max(days) if days else None


def half_up(x, step):
    """Tally's `round(x, step, half-up)`: a tie goes away from zero."""
    n = abs(F(x)) / F(step)
    n = (2 * n.numerator + n.denominator) // (2 * n.denominator)
    return (n if x >= 0 else -n) * F(step)


NUMBER = r'-?\d[\d \u00a0\u202f]*(?:\.\d+)?(?:/\d[\d \u00a0\u202f]*)?'
TAG = re.compile(r' \((?:(exact); (?:(?:(\d+) of )?(\d+) courses; )?|standard error ([\d.]+|none); (\d+) paths; |'
                 r'(\d+) paths; )?horizon (none|\d{4}-\d\d-\d\d)\)')
NEAR = re.compile(r' \(' + NUMBER + r'\)')


def number(s):
    s = re.sub(r'[ \u00a0\u202f]', '', s)
    top, _, under = s.partition('/')
    return F(top) / F(under or 1)


def printed(line):
    """One result line of Tally's output, taken apart: {'name', 'key', 'refused', 'hole', 'values', 'kept', 'courses',
    'horizon', 'of', 'se', 'paths'}. `values` are exact fractions; a decimal in brackets after a long figure is that
    figure rounded for the eye, and is left out."""
    head = re.match(r'(\w+)(?: \(([^)]*)\))?: (.*)$', line)
    if head is None:
        raise ValueError('not a result line: %r' % line)
    out = {'name': head.group(1), 'key': head.group(2), 'refused': None, 'hole': False, 'values': [], 'kept': None, 'courses': None,
           'horizon': None, 'of': None, 'se': None, 'paths': None}
    rest = head.group(3)
    if rest.startswith('refused: '):
        out['refused'] = rest.split()[1]
        return out
    if rest.startswith('?"'):
        out['hole'] = True
        return out
    tag = TAG.search(rest)
    if tag:
        out['courses'] = int(tag.group(3)) if tag.group(3) else None
        out['kept'] = int(tag.group(2)) if tag.group(2) else out['courses']
        out['se'] = tag.group(4)
        out['paths'] = int(tag.group(5) or tag.group(6) or 0) or None
        out['horizon'] = tag.group(7)
    rest = TAG.sub('', rest)
    of = re.match(r'(\d+) of (\d+), ', rest)
    if of:
        out['of'] = (int(of.group(1)), int(of.group(2)))
        rest = rest[of.end():]
    rest = NEAR.sub('', rest)
    if rest.startswith('(') and rest.endswith(')'):
        rest = rest[1:-1]
    for part in rest.split(', '):
        v = re.match(NUMBER, part)
        if v is None:
            raise ValueError('no figure in %r of %r' % (part, line))
        out['values'].append(number(v.group(0)))
    return out
