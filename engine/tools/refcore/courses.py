"""A query answered by its courses (L §5.16 Courses, E §7; tally 2.3.2, R8), installed into evaluate.Engine.

A course is one way the draws a query reads can fall. The argument is evaluated once a course, on a context whose path
is the course's tag, so a random fact's sample asks `Course.draw`; each draw goes on once for each value whose chance
is above 0. `every_course` walks that tree in depth-first order and keeps each course's value with its exact chance.
"""
import copy
import datetime
import random
from fractions import Fraction

from . import dists as D
from . import hulls as H
from .errors import TallyError, load_now
from .values import Num, Hole, NONE, fmt_q
from . import units as U

CAP = 100000            # L §5.16: more courses than this is refused
ZERO, ONE = Fraction(0), Fraction(1)
FIRST = 256             # the courses run before the query is asked whether it is far past the cap
SURE = 10 ** 24         # past_cap's certainty: one wrong refusal in so many
_tags = [0]


def install(E):
    for name, fn in list(globals().items()):
        if name.startswith('m_'):
            setattr(E, name[2:], fn)
    E.course = None         # the course being run
    E.course_cache = None
    E.asking = None         # on the courses of a decision's own query: Ctx.decision's depth (eval2.m_exact_query)
    E.listing = None        # a decision's binding being listed (moves.m_move_tuples), taken by mreads.m_movement_members
    E.day_span = None       # on a course, the days a binding over movements takes (mreads.span_members)


def refuse(code, msg):
    from .eval2 import refuse as f
    return f(code, msg)


def on_course(ctx):
    return ctx.path is not None and ctx.path[0] == 'course'


class NoList(Exception):
    """The course read a draw without a finite list of values."""


_atoms = {}


def atoms(d):
    """[(value, chance, the chance's interval or None)] of a distribution with a finite list, its chances above 0."""
    k = d.key()
    hit = _atoms.get(k)
    if hit is not None:
        return hit
    if d.fn == 'discrete':
        tot = sum(Fraction(w) for _k, w in d.items)
        out = [(v, w / tot, None if d.encs is None else H.shares(d.encs, [j == i for j in range(len(d.items))]))
               for i, (v, w) in enumerate(d.items) if w]
    elif d.params[1] in (0, 1) and d.encs is None:
        out = [(Fraction(d.params[0] * d.params[1]), ONE, None)]
    else:
        out = []
        for v in range(int(d.params[0]) + 1):
            p = D.pmf(d, v).ex
            if p:
                ps = None
                if d.encs is not None:
                    pts = H.chance(d.fn, d.box(), '==', (Fraction(v), Fraction(v)))
                    ps = (ZERO, ONE) if pts is None else (min(x.ex for x in pts), max(x.ex for x in pts))
                out.append((Fraction(v), p, ps))
    if len(_atoms) > 100000:
        _atoms.clear()
    _atoms[k] = out
    return out


class Course:
    """One course: the choices it follows (`pre`, the first of each later draw), and what it drew."""

    def __init__(self, pre, pick=None):
        _tags[0] += 1
        self.tag = ('course', _tags[0])
        self.pre = pre
        self.pick = pick            # past_cap's dives choose at random
        self.log = []               # (the choice, how many there were)
        self.seen = {}              # address -> [its place on the line from 0 to 1, that place's interval, its order]
        self.leaves = 1
        self.nolist = None          # (the draw's canonical place, its name): it has no finite list
        self.inv5 = {}

    def draw(self, org, d, order):
        """The value of the draw at address org. A draw is a place on the line from 0 to 1, known only as finely as
        the course has read it: one read under two distributions (a what-if on its chances) stays one draw."""
        at = self.seen.get(org)
        if at is None:
            at = self.seen[org] = [(ZERO, ONE), None, order]
        elif order < at[2]:
            at[2] = order
        if d.fn not in ('discrete', 'binomial'):
            self.nolist = (at[2], org)
            raise NoList()
        if d.fn == 'binomial' and d.params[0] > CAP and d.params[1] not in (0, 1):
            self.leaves = CAP + 1
            raise NoList()
        (lo, hi), enc, _o = at
        edge, parts = ZERO, []
        for v, w, e in atoms(d):
            a, b = max(lo, edge), min(hi, edge + w)
            edge += w
            if a < b:
                parts.append((v, a, b, e))
        j = 0
        if len(parts) > 1:
            i = len(self.log)
            j = self.pick(len(parts)) if self.pick else self.pre[i] if i < len(self.pre) else 0
            self.log.append((j, len(parts)))
            self.leaves *= len(parts)
        v, a, b, e = parts[j]
        if (a, b) != (lo, hi):
            # the first reading's chance has its own interval; a split between two readings has only their widths'
            at[0], at[1] = (a, b), e if (lo, hi) == (ZERO, ONE) else None if e is None and enc is None else (ZERO, ONE)
        elif e is not None and at[1] is None:
            at[1] = e
        return v if d.fn == 'discrete' else Num(v, d.unit)

    def chance(self):
        w = ONE
        for (a, b), _e, _o in self.seen.values():
            w *= b - a
        return w

    def chance_iv(self):
        """The chance's interval where a distribution's figures have one (L §7.3), else None."""
        if all(e is None for _p, e, _o in self.seen.values()):
            return None
        out = (ONE, ONE)
        for (a, b), e, _o in self.seen.values():
            out = H.times(out, e if e is not None else (b - a, b - a))
        return out

    def place(self):
        """Where the course stands among the others: by its draws in canonical order, each draw's values in the order
        of its list (L §5.16 Canonical order)."""
        return sorted((o, p[0]) for p, _e, o in self.seen.values())


class Term:
    """What one course gave: whether `where` keeps it, its value, a refusal, its chance and where it stands."""
    __slots__ = ('keep', 'v', 'err', 'w', 'we', 'at')


# -- the tree of courses ------------------------------------------------------------------------------------------------

def m_every_course(self, n, env, ctx):
    """Every course of a query's argument, in canonical order (L §5.16). Kept a line: a query inside a query is one
    number, whatever the outer one has drawn."""
    from .evaluate import Coll
    ctx = ctx.but(path=None)
    key = (id(n), tuple(sorted((k, repr(v)) for k, v in env.items())), ctx.key()) + self.sees_key(ctx)
    if self.course_cache is None:
        self.course_cache = {}
    hit = self.course_cache.get(key)
    if hit is None:
        coll = Coll()
        try:
            hit = (self.follow(n, env, ctx, coll), None, coll)
        except TallyError as e:
            if load_now(e):
                raise
            hit = (None, e, coll)
        self.course_cache[key] = hit
    terms, err, coll = hit
    self.cur.merge(coll)
    if err is not None:
        raise err
    return terms


def m_follow(self, n, env, ctx, coll):
    q = _txt(n)
    more = '%s: more than 100 000 courses; state paths N seed S' % q
    terms, nolist, pre = [], None, []
    while pre is not None:
        c = Course(pre)
        t = self.one_course(c, n, env, ctx, coll)
        if c.nolist is not None and (nolist is None or c.nolist < nolist):
            nolist = c.nolist
        terms.append(t)
        if len(terms) > CAP or c.leaves > CAP and c.nolist is None and t is None:
            raise refuse('RUN-COURSES', more)
        pre = [j for j, _k in c.log]
        while pre and pre[-1] + 1 >= c.log[len(pre) - 1][1]:
            pre.pop()
        if pre:
            pre[-1] += 1
        else:
            pre = None
        if len(terms) == FIRST and pre is not None and self.past_cap(n, env, ctx):
            raise refuse('RUN-COURSES', more)
    if nolist is not None:
        raise refuse('RUN-COURSES', '%s: %s has no finite list of values; state paths N seed S' % (q, nolist[1]))
    if sum(t.w for t in terms) != 1:
        raise refuse('ENGINE-INVARIANT', 'the chances of the courses of %s sum to %s' % (
            q, fmt_q(sum(t.w for t in terms))))
    terms.sort(key=lambda t: t.at)
    return terms


def m_past_cap(self, n, env, ctx):
    """Whether the query has more courses than the cap, asked before all are run. A dive follows one course, choosing
    among each draw's values evenly; the product of how many there were is, on average over dives, the number of
    courses (Knuth). So for a query within the cap the product over dives of that figure / CAP averages at most 1, and
    passes SURE for one query in SURE, whenever the dives stop (Ville). Not sure: every course is run."""
    from .evaluate import Coll
    pick = random.Random(1).randrange
    p = Fraction(1)
    for i in range(400):
        c = Course([], pick)
        self.one_course(c, n, env, ctx, Coll())
        p *= Fraction(c.leaves, CAP)
        if p >= SURE:
            return True
        if i >= 20 and p < 1:
            return False
    return False


def m_one_course(self, c, n, env, ctx, coll):
    """The argument on course c: its `where` first (L §5.16). None where a draw has no finite list."""
    from .evaluate import Coll, HoleSignal
    t = Term()
    t.keep, t.v, t.err = True, None, None
    cc = Coll()
    held = self.course, self.sees, self.plan_world, self.day_span, self.__dict__.get('_body_upto')
    self.course, self.day_span, self._body_upto = c, None, None
    caches = self.course_caches()
    before = [len(x) for x in caches]
    depth = len(self.stack)
    self.stack.append(cc)
    pctx = ctx.but(path=c.tag)
    try:
        where = getattr(n, 'where', None)
        if where is not None:
            t.keep = self.ev(where, env, pctx)
            if t.keep is NONE:
                raise refuse('RUN-NONE', 'a where is none here')
        if t.keep is True:
            t.v = self.ev(n.arg if n.k == 'query' else n.e, env, pctx)
            if t.v is NONE:
                raise refuse('RUN-NONE', 'a term of %s is none on a course' % (n.fn if n.k == 'query' else 'crps'))
    except NoList:
        t = None
    except HoleSignal as h:
        t.v = h.hole
    except TallyError as e:
        if load_now(e):
            raise
        t.err = e
    finally:
        del self.stack[depth:]
        self.course, self.sees, self.plan_world, self.day_span, self._body_upto = held
        self.drop_course(c, caches, before)
    cc.reg = set(e for e in cc.reg if e[0] not in ('sample', 'drawn'))
    coll.merge(cc)
    if t is not None:
        t.w, t.we, t.at = c.chance(), c.chance_iv(), c.place()
    return t


def m_course_caches(self):
    return [self.memo, self.run_cache, self.walks, self.walk_cells, self.__dict__.setdefault('prefix_walks', {})]


def m_drop_course(self, c, caches, before):
    """Forget the cells of a course that is done; one that no draw reaches is kept for the others (E §7)."""
    dead = set()
    for x in (self.walks, self.prefix_walks):
        for w in x.values():
            if w.tctx.path is c.tag:
                dead.add(id(w))

    def of_course(k):
        for x in k:
            if x is c.tag or type(x) is int and x in dead or type(x) is tuple and of_course(x):
                return True
        return False
    for x, n in zip(caches, before):
        kept = []
        while len(x) > n:
            k, v = x.popitem()
            if not (type(k) is tuple and of_course(k)):
                kept.append((k, v))
        x.update(reversed(kept))


# -- the statistics -------------------------------------------------------------------------------------------------------

def m_course_stat(self, n, env, ctx, to=None, terms=None):
    """share, mean, quantile or crps over the courses, or over the terms given: (value, how many `where` kept, how many
    there were)."""
    from .eval2 import in_one_unit
    if terms is None:
        terms = self.every_course(n, env, ctx)
    fn = n.fn if n.k == 'query' else 'crps'
    for t in terms:
        if t.err is not None:
            raise t.err
    holes = [x for t in terms for x in (t.keep, t.v) if isinstance(x, Hole)]
    if holes and fn != 'crps':
        from .evaluate import merge
        return self.step_first(merge(*holes), to, env, ctx) if to is not None else merge(*holes), None, None
    kept = [t for t in terms if t.keep is True]
    if not kept:
        raise refuse('RUN-EMPTY', '%s over no courses: the where leaves none' % fn)
    vals = [t.v for t in kept]
    one = in_one_unit(vals)
    if any(x is not y for x, y in zip(vals, one)):
        kept = [copy.copy(t) for t in kept]
        for t, v in zip(kept, one):
            t.v = v
    if fn == 'crps':
        return self.course_crps(n, kept, env, ctx, to), len(kept), len(terms)
    tot = sum(t.w for t in kept)
    wes = [t.we if t.we is not None else (t.w, t.w) for t in kept] if any(t.we is not None for t in terms) else None
    if wes is not None:
        self.reg(('approx',))
    if fn == 'share':
        v = Num(sum((t.w for t in kept if t.v is True), ZERO) / tot, (),
                enc=None if wes is None else H.shares(wes, [t.v is True for t in kept]))
    elif fn == 'mean':
        v = self.course_mean(kept, tot, wes)
    else:
        q = self.level_of(n, None, env, ctx)
        if isinstance(q, Hole):
            return q, None, None
        if q.q <= 0 or q.q > 1:
            raise refuse('RUN-DOMAIN', 'quantile at %s: no smallest value with at least %s of the chance at or '
                         'below it' % (fmt_q(q.q), fmt_q(q.q)))
        if any(isinstance(t.v, Num) and t.v.enc is not None for t in kept) or q.enc is not None:
            self.reg(('approx',))
        u = kept[0].v.u if isinstance(kept[0].v, Num) else None
        rank = (lambda t: t.v.q * (U.conv(t.v.u, u) or 1)) if u is not None else (lambda t: self.cmp_key(t.v))
        acc = ZERO
        for t in sorted(kept, key=rank):
            acc += t.w
            v = t.v
            if acc >= q.q * tot:
                break
    if to is not None and isinstance(v, Num):
        v = self.round_exactish(v, to, env, ctx, fn)
    return v, len(kept), len(terms)


def m_course_mean(self, kept, tot, wes):
    """The chances' average of the values, in the first one's unit, its interval from theirs and the chances'."""
    for t in kept:
        if not isinstance(t.v, Num):
            from .values import fmt
            raise refuse('LOAD-UNIT', 'mean of %s' % fmt(t.v))
    u = kept[0].v.u
    f = [U.conv(t.v.u, u) or 1 if t.v.u != u else 1 for t in kept]
    m = sum((t.w * t.v.q * x for t, x in zip(kept, f)), ZERO) / tot
    enc = None
    if wes is not None or any(t.v.enc is not None for t in kept):
        ws = [(t.w, t.w) for t in kept] if wes is None else wes
        parts = [H.times(w, H.times(t.v.enc if t.v.enc is not None else (t.v.q, t.v.q), (Fraction(x), Fraction(x))))
                 for w, t, x in zip(ws, kept, f)]
        enc = (None, None)
        if all(p[0] is not None for p in parts):
            enc = H.over(tuple(sum((p[i] for p in parts), ZERO) for i in (0, 1)),
                         tuple(sum((w[i] for w in ws), ZERO) for i in (0, 1)) if wes is not None else (tot, tot))
    return Num(m, u, rate=all(t.v.rate for t in kept), enc=enc)


def _txt(n):
    from .check import _txt as f
    return f(n)


# -- the walk of a course -----------------------------------------------------------------------------------------------

def last_of(d):
    return d if isinstance(d, datetime.date) else None


def m_course_walk(self, ctx, day, failed=False):
    """A course's walk through `day`: every movement by then, at any place, and none after, so none of a later one's
    draws (L §5.16; E §7). Kept a course; a read of a later day walks again, its draws already made."""
    tctx = self.tctx(ctx)
    wk = ('walk',) + self.wkey(tctx)
    w = self.walks.get(wk)
    if w is None or not w.running:
        w = self.prefix_walk(ctx, min(day, self.m.E) if day is not None else self.m.E, course=True)
    if w.failed is not None and not failed:
        fd = getattr(w, 'failed_day', None)
        if fd is None or day is None or day >= fd:
            raise w.failed
    return w


def m_course_crps(self, n, kept, env, ctx, to):
    """crps(e, y), e by its courses: §5.15's weighted row, each course's value with its chance."""
    from .evaluate import merge, enc_of
    from .eval2 import crps_weighted, crps_enclosure
    y = self.ev(n.y, env, ctx)
    if not isinstance(y, Hole):
        self.no_none(y, 'crps', n.y, env)
    holes = [x for x in [y] + [t.v for t in kept] if isinstance(x, Hole)]
    if holes:
        return self.step_first(merge(*holes), to, env, ctx)
    u = kept[0].v.u
    f = lambda v: v.q * (U.conv(v.u, u) or 1)
    enc = None
    if y.enc is not None or any(t.v.enc is not None or t.we is not None for t in kept):
        enc = crps_enclosure([enc_of(t.v, u) for t in kept], [t.we or (t.w, t.w) for t in kept], enc_of(y, u))
    v = Num(crps_weighted([f(t.v) for t in kept], [t.w for t in kept], y.q * (U.conv(y.u, u) if y.u and u else 1)), u,
            enc=enc)
    return self.round_exactish(v, to, env, ctx, 'crps') if to is not None else v
