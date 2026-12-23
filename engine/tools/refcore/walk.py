"""The day walk (E §4.2) and projections (E §4.3).

A walk keeps, per (place, unit), a log of entries in walk order, each with the balance state after it, so a
balance at any instant is a search.  An entry's key is (day, phase, ...): phase 0 the start of the day (readings
at `t start`), 1 observations, 2 plans, 3 decisions (by stratum), 4 readings at `t end`, 5 the close.  A state
is the known quantity (None before a place's first reading: HOLE-ANCHOR), the questions of the hole movements
since the last reading, the questions no reading answers (a hole day, HOLE-CHANGED), the windows a movement may
still fall in (HOLE-IMPRECISE), and the refusal that holds from a refused leg on.

Installed as Engine methods (`m_<name>` -> `<name>`).
"""
import bisect
import contextlib
import copy
import datetime
import functools

from .dates import ONE_DAY, next_day
from .moves import item_in_world, order_key, same_groups, at_point
from .errors import TallyError, Refusal, LoadError, Unspecified, NotYet, load_now, RandomLine
from .model import key_text, SameDiffers, in_world
from .values import Num, Money, Hole, Thing, Mv, Iv, Rec, Text, NONE, CURRENCIES, fmt, fmt_hole, vkey, nkey, day_text
from .evaluate import carry_hole, imprecise_hole
from .courses import on_course
from .moves import Leg, Inst, ObsMv, AdjMv, PadMv, qty, unit_of_value, day_lo, day_hi, instant_text, merge

EMPTY = frozenset()
# what a decision's run has once its move is read at its point (Walk.dec_body)
RUN_FIELDS = frozenset(('exists', 'legs', 'attrs', 'forp', 'fulfils', 'err', 'coll', 'attr_legs', 'when_coll', 'exist_coll',
                        'read_places', 'live_places', 'changed', 'tspan'))


def install(E):
    for name, fn in list(globals().items()):
        if name.startswith('m_'):
            setattr(E, name[2:], fn)


def refuse(code, msg):
    return Refusal(code, msg)


def _coll():
    from .evaluate import Coll
    return Coll()


def K_end(d):
    return (d.toordinal(), 9, 0, '', 0)


def K_start(d):
    return (d.toordinal(), 0, 9, '', 0)


def K_before(d):
    return (d.toordinal(), -1, 0, '', 0)


def kday(key):
    return datetime.date.fromordinal(key[0])


def booked_by(key):
    """The point up to which a plan booked at key reads the walk: its day's first batch, checked, included."""
    return key[0], 3


def seeing(fn):
    """A step of a walk: what it evaluates sees the refusals the walk has made so far (mreads.m_refusals_seen)."""
    @functools.wraps(fn)
    def step(self, *a):
        prev, self.eng.sees = self.eng.sees, (self, None)
        try:
            return fn(self, *a)
        finally:
            self.eng.sees = prev
    return step


# A decision's entry key holds its move id and its instance as two terms, compared each as its own type (E §4.1:
# "never as text"): joined by a character below every identifier's, the text sorts as the terms do, `feed` before
# `feed2`. tally 2.1.7 (the builder's SR-B4, pick P40): `|`, above them, put `feed2|000000` first.
DSEP = '\x1f'


def dec_text(*terms):
    return DSEP.join(terms)


def dec_head(t):
    """The first term of a decision's entry text: its move id, or its group's first."""
    return t.split(DSEP, 1)[0]


def dec_move(t):
    """The move id of a decision's entry text, inside a group too."""
    parts = t.split(DSEP)
    return parts[-1] if len(parts) > 2 else parts[0]


def plan_key(x):
    """A movement's place among its day's plans: the movement order of E §4.1, each term typed (#33's key), never its
    text. tally 2.1.6 (issue #57): refcore 2.1.5 took `<move>|<keys>` as text, so `ab` booked before `a` and a key
    place of 10 before 2, and a place kept the first refusal in that order."""
    o = getattr(x, 'order', None)
    return order_key(o if o is not None else x.id)


def leg_at(lg, place):
    """Whether a leg has an end at place."""
    return any(isinstance(p, Thing) and p.name == place for p in (lg.frm, lg.to))


def same_book_key(x, lg):
    """Where a movement's leg is booked in the day's order (Walk.prepare's keys): observations before plans, plans
    before decisions, a decision at its point (E §4.2 steps 1-3)."""
    d = lg.day if isinstance(lg.day, datetime.date) else day_lo(x.day)
    o = d.toordinal() if isinstance(d, datetime.date) else 0
    if getattr(x, 'status', None) == 'observed' or x.__class__.__name__ == 'ObsMv':
        return (o, 1, 0, '%s %s' % (x.id, lg.name), 0)
    if getattr(x, 'decision', False):
        pt = getattr(x, 'point', None)
        return pt if pt is not None and pt[0] == o else (o, 3, 0, x.id, 0)
    return (o, 2, 0, plan_key(x), 0)


class St:
    __slots__ = ('val', 'hole', 'perm', 'imp', 'bad', 'rst', 'pbad')

    def __init__(self, val, hole=EMPTY, perm=EMPTY, imp=(), bad=None, rst=-1, pbad=None):
        self.val = val          # Num, or None before the place's first reading (HOLE-ANCHOR)
        self.hole = hole        # questions of hole movements since the last reset
        self.perm = perm        # questions no reading answers
        self.imp = imp          # ((window id, questions, signed amount, other end), ...) of movements that may still
        #                         fall: the amount is None where it isn't a number
        self.bad = bad          # the refusal that holds from a refused leg on
        self.rst = rst          # index of the last reset entry in its log
        self.pbad = pbad        # the refusal no reading ends: a refused movement whose day is a hole or refused


class LeftHole(Hole):
    """A leg end the joint model's own movement would book in a member's place with no link (L §6.1 SF-32): a hole that
    also lists the movement (left out:)."""
    __slots__ = ('left_out',)


class Ent:
    __slots__ = ('key', 'kind', 'val', 'qs', 'err', 'wid', 'mv', 'flow', 'reg', 'coll', 'st', 'win', 'note', 'sgn',
                 'leg', 'row')

    def __init__(self, key, kind, val=None, qs=EMPTY, err=None, wid=None, mv=None, flow=None, reg=(), coll=None,
                 win=None, note=None, sgn=None, leg=None, row=None):
        self.row = row          # a reading's row (its stated parts, L §5.19, tally 2.1)
        self.sgn = sgn          # a hole leg's direction at the place (-1 out, +1 in) and the leg: a partial ask line
        self.leg = leg          # reads the balance as its known part plus the leg's holes (mreads.m_partial_bal)
        self.key = key
        self.kind = kind
        self.val = val
        self.qs = qs
        self.err = err
        self.wid = wid
        self.mv = mv
        self.flow = flow
        self.reg = reg
        self.coll = coll
        self.st = None
        self.win = win
        self.note = note


class Log:
    __slots__ = ('ents', 'keys', 'cum', 'wins')

    def __init__(self):
        self.ents = []
        self.keys = []
        self.cum = []
        self.wins = []


def add_q(a, b, sign=1):
    if a.money:
        return Money(a.q + sign * b.q, a.u[0][0])
    return Num(a.q + sign * b.q, a.u)


def zero_leg(lg):
    """A leg of known amount 0, which books nothing on whichever day (L §5.14; E §4.1 step 2)."""
    return isinstance(lg.amount, Num) and lg.amount.q == 0


def apply(st, e, idx):
    k = e.kind
    if k == 'reset':
        # a reading ends a dated refusal as it ends a hole (L §8 Refusals outrank holes, tally 2.1.8 R11): what is
        # left is the refusal of a movement that may fall after any reading, as perm is for holes
        return St(e.val, frozenset(e.qs), st.perm, st.imp, st.pbad, idx, st.pbad)
    if k == 'init':
        s = e.val
        return St(s.val, s.hole, s.perm, s.imp, s.bad, idx, s.pbad)
    if k == 'delta':
        v = st.val
        if v is not None:
            v = add_q(v, e.flow)
        imp = st.imp
        if e.wid is not None:
            imp = tuple(x for x in imp if x[0] != e.wid)
        return St(v, st.hole, st.perm, imp, st.bad, st.rst, st.pbad)
    if k == 'hole':
        imp = st.imp
        if e.wid is not None:
            imp = tuple(x for x in imp if x[0] != e.wid)
        return St(st.val, st.hole | e.qs, st.perm, imp, st.bad, st.rst, st.pbad)
    if k == 'perm':
        return St(st.val, st.hole, st.perm | e.qs, st.imp, st.bad, st.rst, st.pbad)
    if k == 'unsame':
        # the last of `same`'s two days ends the hole the first booked (tally 2.3.1 N245.21)
        return St(st.val, st.hole - e.qs, st.perm, st.imp, st.bad, st.rst, st.pbad)
    if k == 'unperm':
        # a hole movement that can no longer fall after a reading: its place-wide hole becomes each unit's, which the
        # next reading ends (dec_win_end)
        return St(st.val, st.hole, st.perm - e.qs, st.imp, st.bad, st.rst, st.pbad)
    if k == 'bad':
        return St(st.val, st.hole, st.perm, st.imp, st.bad or e.err, st.rst, st.pbad)
    if k == 'pbad':
        return St(st.val, st.hole, st.perm, st.imp, st.bad or e.err, st.rst, st.pbad or e.err)
    return st


class Walk:
    """One walk of a timeline: the main walk from S to E, or a projection's from day t (E §4.3)."""

    def __init__(self, eng, tctx, start, end, base=None, point=None, leftout=frozenset(), proj=False, unc=False):
        self.eng = eng
        self.m = eng.m
        self.tctx = tctx
        self.K = tctx.cut
        self.start = start
        self.end = end
        self.base = base
        self.point = point          # the base point a projection starts after
        self.leftout = leftout
        self.only = None            # the decisions it runs, where one place is read of it (m_proj_walk); None: all
        self.proj = proj
        self.unc = unc
        self.logs = {}
        self.joint_lo = {}          # place -> [(key, register entry)]: the joint model's own unlinked movements there
        self.failed = None
        self.due = {}               # on a course, day -> the plans its walk reads there (Walk.wait_plan)
        self.changes_to = start - ONE_DAY   # on a course, the day through which the changes are read (read_changes)
        self.done = start - ONE_DAY
        self.sched = {}
        self.decs = {}              # decision instance id -> its run in this walk
        self.wp = None              # the walk point being evaluated
        self.gaps = {}
        self.pads = []
        self.cons = {}              # (unit) -> the day's booked flows, summed over every place (E §9 invariant 1)
        self.inv2 = {}              # (unit) -> [inside change, boundary + gaps], or None when unknown (invariant 2)
        self._inside = {}
        self.modelled = []
        self.warnings = []
        self.neg = {}
        self.touched = set()
        self.adj_regs = {}
        self.adj_ents = {}          # adjustment id -> its lines in adj_regs, (place, line)
        self.adj_bad = set()        # the adjustments the walk refused (adj_refusal)
        self.leftout_regs = {}
        self.leftout_by_place = {}
        self.later_by_place = {}
        self.decday = {}
        self.uncertain = []
        self.reads = None
        # the places the running decision reads as they stand at its point, which another decision of its day can
        # change (bal(x), flows through its day, a projection); a plain bal(x, d) reads a point before the day's
        # decisions (a later one is refused), so it orders nothing (E §4.2 step 3, L §5.14.2)
        self.live = None
        self.counted_leftout = {}
        self.passed = frozenset()   # the decisions of its first day it starts after (due_on)
        self.leftout_insts = []     # (day, instance id) of the movements a projection leaves out (E §10)
        self.post_e = []            # the instances dated after E, which flows counts (E §2; tally 2.1.7 S1, #93)
        self.bad_legs = {}          # (movement id, leg) -> the refusal of a leg the walk refused (E §4.2 step 5)
        self.bad_reads = {}         # (movement id, leg) -> what the sign rule's refusal of it rests on (P35)
        self.bad_at = {}            # (movement id, leg) -> the point of the walk it was refused at
        self.bad_points = []        # those points, in order
        self.rereads = {}           # (instance id, refusals seen) -> a plan read again as of its booking
        self.running = False
        self.met = set()            # the open decisions its days came back to (Walk.meeting; tally 2.3.2, ruling 64)
        self.busy = 0

    @contextlib.contextmanager
    def meeting(self):
        """Keep which open decisions the walk comes back to while it is walked: what it holds then is right only for a
        reader inside them (E §4.3 Nesting is finite: "still being evaluated"; tally 2.3.2, ruling 64)."""
        eng = self.eng
        outer, eng.met = eng.met, self.met
        self.busy += 1
        try:
            yield
        finally:
            self.busy -= 1
            eng.met = outer
            outer |= self.met

    # -- E §9 invariant 2: worth moves only at the boundary or at an anchor ---------------------------------------
    def inside(self, place):
        """Whether a place counts in the household's worth: every place that isn't outside (E §9 invariant 2)."""
        hit = self._inside.get(place)
        if hit is None:
            m = self.m
            th = m.things.get(place)
            hit = th is not None and th.base not in m.kinds['outside'].subtree(m)
            self._inside[place] = hit
        return hit

    def inv2_add(self, unit, expected):
        """Add to the day's expected change in worth in a unit (None: unknown that day)."""
        if unit in self.inv2 and self.inv2[unit] is None:
            return
        if expected is None:
            self.inv2[unit] = None
            return
        self.inv2[unit] = self.inv2.get(unit, 0) + expected

    def inv2_check(self, d):
        """E §9 invariant 2, per unit (so no price is needed): the day's change in the balances of the places that
        aren't outside equals the movements across the boundary, the pads from outside and the anchors' and
        openings' gaps (legs booked by their ends left out, as from invariant 1)."""
        exp = self.inv2
        self.inv2 = {}
        if self.proj:
            return
        actual = {}
        ke, kp = K_end(d), K_end(d - ONE_DAY)
        for place in self.touched:
            if not self.inside(place):
                continue
            for (p, u) in self.logs:
                if p != place or u == '*':
                    continue
                a = self.pstate(place, u, ke, raw=True)
                b = self.pstate(place, u, kp, raw=True)
                bad = lambda st: st.val is None or st.hole or st.perm or st.imp or st.bad
                if bad(a) or bad(b):
                    actual[u] = None
                    continue
                if actual.get(u, 0) is None:
                    continue
                actual[u] = actual.get(u, 0) + a.val.q - b.val.q
        for u in set(actual) | set(k for k in exp):
            x, y = actual.get(u, 0), exp.get(u, 0)
            if x is None or y is None:
                continue
            if x != y:
                raise refuse('ENGINE-INVARIANT', 'net worth: the places that aren\'t outside change by %s in %s on %s, '
                                                 'and the boundary, pads and gaps by %s (E §9 invariant 2)' % (
                                                     fmt(qty(x, u)), u, d, fmt(qty(y, u))))

    def signature(self):
        """The timeline's hash (E §9 invariant 4): every booked entry of every place."""
        parts = []
        for k in sorted(self.logs, key=repr):
            lg = self.logs[k]
            parts.append((repr(k), tuple((e.key, e.kind, repr(vkey(e.val)) if e.val is not None else None,
                                          repr(vkey(e.flow)) if isinstance(e.flow, Num) else None,
                                          getattr(e.mv, 'id', None)) for e in lg.ents)))
        return hash(tuple(parts))

    # -- logs ------------------------------------------------------------------------------------------------
    def log(self, place, unit):
        k = (place, unit)
        lg = self.logs.get(k)
        if lg is None:
            lg = Log()
            self.logs[k] = lg
        return lg

    def default(self, place, unit):
        if self.base is not None:
            b = self.base.pstate(place, unit, self.base_point(), raw=True)
            return St(b.val, b.hole, b.perm, b.imp, b.bad, -1, b.pbad)
        if place == '*' or unit == '*':
            return St(Num(0), rst=-1) if place == '*' else St(None)
        m = self.m
        th = m.things.get(place)
        zero = qty(0, unit) if unit not in (None, '*') else Num(0)
        try:
            sp = m.lifespan(th, self.K) if th is not None else None
        except SameDiffers as e:
            # a place stated same whose sides' lifespans differ (L §6.1): its balance is zero at its lifespan's start,
            # or needs an anchor reading when it lives before S (L §5.10 Balances); where the sides disagree on which,
            # the balance depends on the place being alive, a HOLE-SAME hole until a reading
            zs = set(sp.start is not None and sp.start >= self.start for sp in self.side_spans(th))
            if zs == set([True]):
                return St(zero)
            if zs == set([False]):
                return St(None)
            return St(zero, hole=frozenset(e.hole().qs))
        if sp is not None and sp.start is not None and sp.start >= self.start:
            return St(zero)
        return St(None)

    def side_spans(self, th):
        """The lifespans each side of a place stated same states under the walk's cut (the ones it sees)."""
        m = self.m
        sub = set([th.base])
        return [sp for sp in (th.span_in(th.base, self.K, o) for o in (m.same_sides(th, sub) or [None]))
                if sp is not None]

    def alive_day(self, th, day):
        """Whether a place is alive on day; for a place stated same whose sides' lifespans disagree on that day, the
        HOLE-SAME hole (L §6.1 What same does: "whatever depends on the thing being alive there is a HOLE-SAME
        hole")."""
        m = self.m
        try:
            sp = m.lifespan(th, self.K)
        except SameDiffers:
            try:
                return m.alive_on(th, th.base, day, self.K)
            except SameDiffers as e:
                return e.hole()
        if sp is not None and sp.end_q is not None and sp.contains(day):
            # a lifespan whose end is a stated hole: alive on a day after its start is that hole (L §5.7, round 18)
            return Hole([(sp.end_q, th.name)])
        return sp is not None and sp.contains(day)

    def add(self, place, unit, e):
        lg = self.log(place, unit)
        if e.kind == 'bad' and e.coll is None and getattr(e.mv, 'coll', None) is not None:
            # a refusal rests on the reads that refused it: the movement's pins are listed under it, a pin nothing it
            # read isn't (L §8.2 One read set; tally 2.2.1, #208)
            # tally 2.2.1 P35: every entry its reads gave, `assumed:` included, as a value lists them
            if e.mv.coll.reg:
                e.coll = _coll()
                e.coll.merge(e.mv.coll)
        prev = lg.ents[-1].st if lg.ents else self.default(place, unit)
        e.st = apply(prev, e, len(lg.ents))
        lg.ents.append(e)
        lg.keys.append(e.key)
        # tally 2.1: an entry at a place that keeps parts waits for its point's group (partswalk)
        self.padd(place, unit, e)
        for r in e.reg or ():
            if r and r[0] == 'left out joint':
                # L §6.1 (round 17b): "Every result that reads the place on or after the movement's day lists it
                # under left out:" (mreads.read_state, flows)
                self.joint_lo.setdefault(place, []).append((e.key, r))
        if place not in ('*',):
            self.touched.add(place)
        return e

    def state(self, place, unit, key):
        lg = self.logs.get((place, unit))
        if lg is None:
            return self.default(place, unit), None, -1
        i = bisect.bisect_right(lg.keys, key) - 1
        if i < 0:
            return self.default(place, unit), lg, -1
        e = lg.ents[i]
        return e.st, lg, i

    def pstate(self, place, unit, key, raw=False):
        """The state of a place's position in a unit at an instant, with what holds for all its units and for the
        whole walk."""
        st, lg, i = self.state(place, unit, key)
        if raw:
            a, _, _ = self.state(place, '*', key)
            g, _, _ = self.state('*', '*', key)
            if a.hole or a.perm or a.imp or a.bad or g.hole or g.perm or g.imp or g.bad:
                return St(st.val, st.hole | a.hole | g.hole, st.perm | a.perm | g.perm, st.imp + a.imp + g.imp,
                          st.bad or a.bad or g.bad, st.rst, st.pbad or a.pbad or g.pbad)
            return st
        return st

    def cum(self, lg, i):
        """The collector of every entry since the last reset through entry i."""
        if lg is None or i < 0:
            return None
        while len(lg.cum) <= i:
            j = len(lg.cum)
            e = lg.ents[j]
            c = _coll()
            if j > 0 and e.st.rst < j and lg.cum[j - 1] is not None and e.kind not in ('reset', 'init'):
                c.merge(lg.cum[j - 1])
            if e.coll is not None:
                c.merge(e.coll)
            for r in e.reg:
                c.reg.add(r)
            lg.cum.append(c)
        return lg.cum[i]

    # -- scheduling (E §4.1, §4.2) --------------------------------------------------------------------------------
    def at(self, key, kind, obj):
        self.sched.setdefault(key[0], []).append((key, kind, obj))

    @seeing

    def prepare(self):
        eng = self.eng
        m = self.m
        ctx = self.tctx
        S = self.start
        K = self.K
        if not self.proj:
            for iid, place, unit, r in eng.readings(ctx):
                d, pos = r.instant
                if d < S or d > self.end:
                    if iid == 'opening' and d < S and d < K:
                        # E §4.2 step 0 (round 19, GD-21): an opening at t start anchors "with t before K or t = S"
                        self.at(K_before(S), 'read', (iid, place, unit, r))
                    continue
                ph = 0 if pos == 'start' else 4
                if iid == 'opening' and not (d == S and pos == 'start') and not d < K:
                    # "Like an observation, a reading applies only before the cut K" (L §5.19); E §4.2 steps 0 and 4
                    # (round 18, C2-2): an opening at t start, or t end, "with t before K". The walk "starts at S
                    # from the opening readings" (E §4.2; L §5.19 "gives its balance where the walk starts"); round 19
                    # (GD-21) states it: step 0 anchors an opening at t start "with t before K or t = S", L §5.19
                    # "except an opening reading at S start, which anchors whatever K"
                    continue
                self.at((d.toordinal(), ph, 1, place + ' ' + instant_text(r), 0), 'read', (iid, place, unit, r))
            for o in eng.observations(ctx):
                for lg in o.legs:
                    d = lg.day
                    if not isinstance(d, datetime.date) or d < S or d > self.end:
                        continue
                    self.at((d.toordinal(), 1, 0, o.id + ' ' + lg.name, 0), 'obs', (o, lg))
            links = eng.obs_links(ctx)
            # two observations of versions covering the two ends that fulfil one instance and disagree (E §6.1); a row
            # stated same as one that fulfils it is one of them, its fulfils "stated on either row" (L §5.19)
            groups = same_groups(m, ctx)
            obs_by_id = None
            def legs_warn(name, os):
                for a_i in range(len(os)):
                    for b_i in range(a_i + 1, len(os)):
                        oa, ob = os[a_i], os[b_i]
                        if oa.row.version is ob.row.version and ob.id not in groups.get(oa.id, ()):
                            # two rows of one version stated same warn too (L §5.19 l.1717, "the sentence names no
                            # version"; tally 2.2.1 P36, B5); unjoined rows of one version are pieces of a payment
                            continue
                        from .moves import id_order
                        if id_order(self.m, ob.id) < id_order(self.m, oa.id):
                            # the two observations in id order, as S6 names a class's rows (tally 2.1.8 P54)
                            oa, ob = ob, oa
                        la = {g.name: g.amount for g in oa.legs}
                        lb = {g.name: g.amount for g in ob.legs}
                        da = {g.name: g.day for g in oa.legs}
                        db = {g.name: g.day for g in ob.legs}
                        if not any(n in lb and vkey(la[n]) != vkey(lb[n]) for n in la if not isinstance(la[n], Hole)):
                            # a disagreement on a day alone warns too, naming the days (L §5.19 l.1717, "an amount or
                            # a day"; tally 2.2.1 P36, B5 and Q7)
                            if not any(n in db and vkey(da[n]) != vkey(db[n]) for n in da
                                       if not isinstance(da[n], Hole)):
                                continue
                            la, lb = da, db
                        txt = 'the two observations of %s disagree: %s (%s) and %s (%s)' % (
                            name, oa.id, ', '.join(fmt(la[n]) for n in sorted(la)), ob.id,
                            ', '.join(fmt(lb[n]) for n in sorted(lb)))
                        if ('WARN-LEGS', txt) not in self.warnings:
                            self.warnings.append(('WARN-LEGS', txt))
            linked = set()
            for tid in sorted(links):
                os = list(links[tid])
                for o in links[tid]:
                    for x in groups.get(o.id, ()):
                        if x != o.id and all(y.id != x for y in os):
                            if obs_by_id is None:
                                obs_by_id = dict((y.id, y) for y in eng.observations(ctx))
                            if x in obs_by_id:
                                os.append(obs_by_id[x])
                linked.update(o.id for o in os)
                legs_warn(tid, os)
            # two observed rows stated same that disagree warn with no instance they fulfil (L §5.19; tally 2.2.1,
            # #219): the movement is named by its first row in id order
            seen_g = set()
            for x in sorted(groups):
                g = groups[x]
                if id(g) in seen_g or any(y in linked for y in g):
                    continue
                seen_g.add(id(g))
                if obs_by_id is None:
                    obs_by_id = dict((y.id, y) for y in eng.observations(ctx))
                os = [obs_by_id[y] for y in g if y in obs_by_id]
                if len(os) > 1:
                    legs_warn(os[0].id, os)
        # a decision stating `before m` of a plan m runs ahead of m's legs on its days: "the decision then reads the
        # balance before m" (L §5.14.2 A written order outside a cycle, SF-15). Those legs are booked right after it.
        self.defer = {}
        for pid, decs in sorted(getattr(m, 'deferred_plans', {}).items()):
            for a in sorted(decs):
                mi = m.moves[a]
                if not item_in_world(mi):
                    continue
                for di in eng.decision_instances(mi, ctx):
                    if isinstance(di.day, datetime.date) and di.exists is not False:
                        o = di.day.toordinal()
                        cur = self.defer.setdefault(pid, {}).get(o)
                        k = (mi.stratum, a)
                        if cur is None or k > cur:
                            self.defer[pid][o] = k
        # plans
        for i in eng.plan_insts(ctx):
            if i.unread:
                self.wait_plan(i)
            else:
                self.plan(i)
        # decisions
        for qid in sorted(m.moves):
            mi = m.moves[qid]
            if not mi.decision or not item_in_world(mi):
                continue
            if qid in self.leftout:
                for i in eng.decision_instances(mi, ctx):
                    self.count_leftout(i)
                continue
            for i in eng.decision_instances(mi, ctx):
                d = i.day
                if i.exists is False:
                    continue
                if self.only is not None and qid not in self.only and isinstance(d, datetime.date):
                    continue
                # tally 2.1.7 R2 (#104): a decision instance refused before its point (its key's `where`) is scheduled
                # at its point like any other, where run_one_body reads its legs' places and refuses those from there
                # (L §8, §8.4; E §4.2 step 3: its places are read at its point, its law date and min(t, K))
                if isinstance(d, datetime.date):
                    if eng.before_scen_from(i, d):
                        # a scenario's move books nothing before its from (L §6.4): left out
                        if not self.proj:
                            self.note_leftout(i, scen=True)
                        continue
                    if d < S or d > self.end:
                        if not self.proj and (d < m.S or d > m.E):
                            self.note_leftout(i)
                            self.note_post_e(i, d)
                        continue
                    if getattr(i, 'day_coll', None) is not None:
                        # a balance before its day doesn't count it: the reads that decided its day are in that
                        # balance's read set, as a plan's are (L §8.2; tally 2.2.1 P35, N1)
                        for pn in self.dec_places(i, ctx):
                            self.later_by_place.setdefault(pn, []).append((d, i.day_coll))
                    k = (qid, d)
                    if k not in self.decday:
                        self.decday[k] = []
                        self.at((d.toordinal(), 3, mi.stratum, qid, 0), 'decday', (mi, d))
                    self.decday[k].append(i)
                elif isinstance(d, Hole):
                    if eng.status(i, ctx) == 'modelled':
                        # a row that names it stands in for it, by the name alone: never booked (L §5.19; tally
                        # 2.3.1 P32 B3, d3_holeday)
                        continue
                    self.dec_hole(i, K_before(S), d, ctx)
                elif isinstance(i.err, RandomLine) and ctx.path is None:
                    # a decision whose day reaches a sample, outside a path: refused at the places it books only
                    # (E §7 step 1; moves.eval_inst, W8-SEEN)
                    self.dec_bad(i, K_before(S), i.err, ctx)
                elif i.err is not None:
                    if eng.status(i, ctx) == 'modelled':
                        # a refused day a row's tuple has: the row stands in by the name alone (statement F (b))
                        continue
                    self.at(K_before(S), 'global_bad', i.err)
        # adjustments: HOLE-CHANGED and remainders (E §5 step 5)
        if not self.proj and not on_course(ctx):
            for a in eng.adjustments(ctx):
                if isinstance(a.exists, Hole):
                    # a hole-day instance's adjustment (E §5 step 1, C-4): its places are the hole on every day
                    # already; only a binding over adjustments reads it
                    continue
                self.sched_adj(a)

    def plan(self, i):
        """Put a plan's instance in the walk by its status (E §4.2 step 2)."""
        if i.move.id in self.leftout:
            if i.status not in ('none',):
                self.count_leftout(i)
            return
        eng, ctx, S = self.eng, self.tctx, self.start
        st = eng.status(i, ctx) if i.status is None else i.status
        if st == 'leftout':
            self.note_leftout(i)
            self.note_post_e(i, day_lo(i.day))
            return
        if st in ('none', 'modelled'):
            if st == 'none':
                self.note_none(i, ctx, S)
            if st == 'modelled':
                self.modelled.append(i)
                if getattr(i, 'day_coll', None) is not None:
                    # a covered leg: a balance before its day doesn't count it either, so the reads that decided
                    # its day are in that balance's read set (L §8.2; tally 2.2.1 P35, N1)
                    for lg in i.legs:
                        if isinstance(lg.day, datetime.date):
                            for p in (lg.frm, lg.to):
                                if isinstance(p, Thing):
                                    self.later_by_place.setdefault(p.name, []).append((lg.day, i.day_coll))
                if not i.obs and not self.same_observed(i):
                    # a planned instance in a covered span that nothing fulfils: open (L §5.19); one stated same
                    # as an observed row is that observed movement (L §6.1), as for unfulfilled (TX-F1)
                    for lg in i.legs:
                        if isinstance(lg.day, datetime.date) and lg.day >= S:
                            for p in (lg.frm, lg.to):
                                if isinstance(p, Thing):
                                    self.at((lg.day.toordinal(), 2, 0, plan_key(i), 0), 'mark',
                                            (p.name, lg.unit, ('open', i.id), i.coll))
            return
        if st == 'uncertain':
            self.uncertain.append(i)
            return
        # a projection counts each leg by its own day, t through d, whatever the movement's (L §5.14.1, E §4.3
        # step 2; tally 2.1.8 R16, #183): sched_leg leaves out the legs dated before its start
        if st == 'refused':
            self.sched_refused(i)
            return
        if st == 'hole':
            self.sched_hole(i)
            return
        for lg in i.legs:
            self.sched_leg(i, lg, 2)

    def wait_plan(self, i):
        """On a course, a plan not read yet: read when the walk comes to its day, which makes its draws (L §5.16), so one
        dated outside the days walked makes none. One whose day the walk doesn't come to is read at once."""
        eng, ctx = self.eng, self.tctx
        if i.move.id in self.leftout:
            if eng.may_exist(i):
                self.count_leftout(i)
            return
        if i.by_row:
            self.modelled.append(i)
            return
        d = i.day
        if not isinstance(d, datetime.date) or d < self.start and not self.proj:
            self.plan(i)
            return
        if d < self.start:
            return      # booked before the projection starts, which reads it in its starting balance alone
        self.due.setdefault(d.toordinal(), []).append(i)
        if any(r[0] == 'pinned' or r[0] == 'assumed' for r in i.day_coll.reg):
            # a balance before its day reads what placed it there (L §8.2)
            for pn in eng.places_of(i, ctx):
                self.later_by_place.setdefault(pn, []).append((d, i.day_coll))

    def read_plans(self, days):
        """Read the plans that wait for these days, no reader's reads."""
        for o in days:
            for i in self.due.pop(o, ()):
                self.eng.stack.append(_coll())
                try:
                    self.plan(i)
                finally:
                    self.eng.stack.pop()

    def read_changes(self, day):
        """On a course, read the changes known after the last day read, through `day` (E §5 step 5)."""
        eng = self.eng
        last = min(day, self.K)
        if self.proj or not on_course(self.tctx) or \
                not any(self.changes_to < c <= last for c, _vs in eng.known_dates()):
            return
        prev, eng._body_upto = eng.__dict__.get('_body_upto'), (None, last)
        eng.stack.append(_coll())
        try:
            for a in eng.adjustments(self.tctx):
                if a.day > self.changes_to and not isinstance(a.exists, Hole):
                    self.sched_adj(a)
        finally:
            eng.stack.pop()
            eng._body_upto = prev
        self.changes_to = last

    def dec_hole(self, i, key, h, ctx):
        """A decision instance whose day is a hole (or a window no clause fixes) is a hole movement: both ends of its
        legs are holes from the first day it may fall on (L §5.14, E §4.1 step 2, E §4.2 Holes in the walk); other
        places stand ("Results about earlier days, and about other places, stand"). Its legs' places are read at the
        cut K, as its day is; a leg whose place is itself a hole books nothing known, and where the places can't be
        read here every place is a hole."""
        from .evaluate import HoleSignal
        eng = self.eng
        places = set()
        if any(b.node.var not in i.env for b in i.move.binds):
            # writer 12 (A2): a binding tuple left unknown by a hole (its `on`, or the move's `at`, moves.move_tuples'
            # 'domainhole') binds none of its later keys, so its places can't be read: every place is a hole, as for
            # the plan twin (walk.sched_hole); refcore had crashed with a KeyError on the unbound key
            self.at(key, 'global_hole', h)
            return
        try:
            for ln, _d in i.move.legs:
                for e in (ln.frm, ln.to):
                    p = eng.ev(e, i.env, ctx)
                    if isinstance(p, Thing):
                        places.add(p.name)
                    elif not isinstance(p, Hole):
                        raise ValueError
        except (TallyError, ValueError, HoleSignal):
            self.at(key, 'global_hole', h)
            return
        for p in sorted(places):
            self.at(key, 'placehole', (p, frozenset(h.qs), i))

    def dec_places(self, i, ctx):
        """The places a decision instance's legs name, where they read as things here; none where they don't."""
        from .evaluate import HoleSignal
        out = set()
        for ln, _d in i.move.legs:
            for e in (ln.frm, ln.to):
                try:
                    p = self.eng.ev(e, i.env, ctx)
                except (TallyError, HoleSignal):
                    continue
                if isinstance(p, Thing):
                    out.add(p.name)
        return sorted(out)

    def dec_bad(self, i, key, err, ctx):
        """A decision instance refused for its day (a random day outside a path): every end of its legs is refused from
        the walk's start, at the places its legs name, read at the cut as dec_hole reads them; other places stand (E §7
        step 1: cells no random fact reaches are shared). Where the places can't be read here, every place is."""
        from .evaluate import HoleSignal
        eng = self.eng
        places = set()
        try:
            for ln, _d in i.move.legs:
                for e in (ln.frm, ln.to):
                    p = eng.ev(e, i.env, ctx)
                    if isinstance(p, Thing):
                        places.add(p.name)
                    else:
                        raise ValueError
        except (TallyError, ValueError, HoleSignal):
            self.at(key, 'global_bad', err)
            return
        for p in sorted(places):
            self.at(key, 'placebad', (p, err, i))

    def note_none(self, i, ctx, S):
        """An instance that doesn't exist (a false `when` or key `where`) books nothing, but the reads that decided it
        are in the read set of a balance of the places its legs give from its day (L §8.2 One read set: "the reads
        that decided that a movement doesn't count (a false when, …)"; tally 2.1.7 R7, T's SR-8)."""
        d = day_lo(i.day)
        if i.coll is None or not isinstance(d, datetime.date) or d < S:
            return
        legs = i.legs or self.eng.refused_places(i.move, i.env, i, ctx)
        for lg in legs:
            for p in (lg.frm, lg.to):
                if isinstance(p, Thing):
                    u = lg.unit or self.m.place_unit(self.m.things[p.name])
                    self.at((d.toordinal(), 2, 0, plan_key(i), 0), 'decided', (p.name, u, i.coll))

    def note_leftout(self, i, scen=False):
        mid = i.move.id
        n, first = self.leftout_regs.get(mid, (0, None))
        d = day_lo(i.day)
        if d is None:
            # a day that is a hole: the first instance's, printed as that hole, until a dated one comes (L §2.4
            # Values, tally 2.1.7, R9; F17)
            d = i.day if isinstance(i.day, Hole) else None
        known = isinstance(first, datetime.date)
        if first is None or (isinstance(d, datetime.date) and (not known or d < first)):
            first = d
        self.leftout_regs[mid] = (n + 1, first)
        if i.unread and not i.decision:
            places = self.eng.places_of(i, self.tctx) if self.eng.may_exist(i) else ()
        else:
            places = [p.name for lg in i.legs for p in (lg.frm, lg.to) if isinstance(p, Thing)]
        if scen and not i.legs and getattr(i.move, 'decision', False):
            # a decision left out never runs, so its legs are the places they name: a scenario's decision before its
            # from is left out like any move (L §6.4; tally 2.2.1 P39)
            places = self.dec_places(i, self.tctx)
        for pn in places:
            self.leftout_by_place.setdefault(pn, set()).add(mid)
            if getattr(i, 'day_coll', None) is not None:
                # the reads that left it out are in every read set that lists it (L §8.2; tally 2.2.1 P35)
                self.later_by_place.setdefault(pn, []).append((None, i.day_coll))

    def note_post_e(self, i, d):
        """An instance dated after E: never booked, counted by flows (E §2 Movements outside [S, E]; tally 2.1.7 S1,
        #93), a plan's with its amount and a decision's as a hole movement (mreads.flows_post_e)."""
        if not self.proj and isinstance(d, datetime.date) and d > self.m.E:
            self.post_e.append(i)

    def count_leftout(self, i):
        """A movement a projection leaves out (L §5.14.1): listed when dated in its window."""
        d = day_lo(i.day)
        if d is None:
            return
        self.counted_leftout.setdefault(i.move.id, []).append(d)
        self.leftout_insts.append((d, i.id))

    def sched_leg(self, i, lg, phase):
        d = lg.day
        osort = plan_key(i)
        if isinstance(d, datetime.date):
            if d < self.start:
                return
            if getattr(i, 'day_coll', None) is not None:
                # a balance before the leg's day doesn't count it: the reads that decided its day are in that
                # balance's read set (L §8.2 One read set: "a day outside the span"; tally 2.2.1, #221)
                for p in (lg.frm, lg.to):
                    if isinstance(p, Thing):
                        self.later_by_place.setdefault(p.name, []).append((d, i.day_coll))
            dk = getattr(self, 'defer', {}).get(i.move.id, {}).get(d.toordinal()) if phase == 2 else None
            if dk is not None:
                # after the decision that states `before` it (L §5.14.2)
                self.at((d.toordinal(), 3, dk[0], dk[1], 1, osort), 'leg', (i, lg))
                return
            self.at((d.toordinal(), phase, 0, osort, 0), 'leg', (i, lg))
        elif isinstance(d, Hole):
            self.at(K_before(self.start), 'perm', (i, lg, frozenset(d.qs)))

    def sched_hole(self, i):
        d = i.day
        if isinstance(d, Hole):
            qs = frozenset(d.qs)
            for lg in i.legs:
                self.at(K_before(self.start), 'perm', (i, lg, qs))
            if not i.legs:
                self.at(K_before(self.start), 'global_hole', d)
            return
        qs = frozenset(i.exists.qs) if isinstance(i.exists, Hole) else EMPTY
        for lg in i.legs:
            self.sched_leg_hole(i, lg, qs)

    def sched_leg_hole(self, i, lg, qs):
        if zero_leg(lg) and not isinstance(i.exists, Hole):
            return
        d = lg.day if isinstance(lg.day, datetime.date) else day_lo(i.day)
        if d is None or d < self.start:
            d = self.start
        self.at((d.toordinal(), 2, 0, plan_key(i), 0), 'legq', (i, lg, qs))

    def sched_refused(self, i):
        d = day_lo(i.day)
        if d is None or d < self.start:
            d = self.start
        known = [lg for lg in i.legs if isinstance(lg.frm, Thing) or isinstance(lg.to, Thing)]
        # a leg whose place is itself refused could book into any place, so no read of a balance or a flows may
        # leave it out in silence: it refuses every one (L §8.4; a refused place is not a hole place, L §5.14 Legs)
        whole = all(isinstance(lg.frm, Thing) and isinstance(lg.to, Thing) for lg in i.legs)
        if known and whole:
            for lg in known:
                self.at((d.toordinal(), 2, 0, plan_key(i), 0), 'legbad', (i, lg, i.err))
        else:
            self.at(K_before(d), 'global_bad', i.err)

    def sched_adj(self, a):
        if a.measured:
            # a state it is measured between read a leg, which the walk may refuse by then (adj_refusal)
            self.at(K_before(max(a.day, self.start)), 'adjread', a)
        if a.err is not None:
            # tally 2.1.2 (issue #34): a refused adjustment refuses the adjusted leg's places from V.known, where an
            # unsettled one makes them the HOLE-CHANGED hole (L §5.14.3 Detection, L §8.4 a refusal outranks a hole)
            for p in (a.leg.frm, a.leg.to):
                if isinstance(p, Thing):
                    self.at(K_before(max(a.day, self.start)), 'placebad', (p.name, a.err, a))
            return
        r = a.remainder()
        txt = None
        if r is not None and not (isinstance(r, Num) and r.q == 0):
            txt = 'adjustment: %s by %s on %s (version %s), remaining %s' % (
                a.inst.id, fmt(a.delta), a.day, ', '.join(a.vids), fmt(r) if not isinstance(r, Hole) else fmt_hole(r))
        # the adjusted leg's places: for a change of places, those it had before V and those V gives it (L §5.14.3)
        ends = []
        for p in tuple((a.leg.frm, a.leg.to)) + tuple(getattr(a, 'new_ends', ())):
            if isinstance(p, Thing) and p.name not in [x.name for x in ends]:
                ends.append(p)
        if not a.settled:
            q = frozenset([('%s on %s changed after it was paid (version %s); is back pay due, and when?' % (
                a.inst.id, day_text(a.inst.day), ', '.join(a.vids)), a.inst.id)])
            d = max(a.day, self.start)
            for p in ends:
                self.at(K_before(d), 'changed', (p.name, a.leg.unit, q, a))
        if txt is not None:
            for p in ends:
                ent = (a.day, ('adjustment', txt[len('adjustment: '):]))
                self.adj_regs.setdefault(p.name, []).append(ent)
                self.adj_ents.setdefault(a.id, []).append((p.name, ent))

    # -- the walk ---------------------------------------------------------------------------------------------------
    @seeing
    def run_to(self, day):
        """Walk through `day`. A walk that failed on day D refuses the reads of D or later and answers an earlier
        day's from the days it walked (tally 2.1.7 R1, #127: a read of day d reads the walk's prefix through d, so the
        order of the reads never changes an answer); a walk that failed before its first day (its plan pass) refuses
        every read."""
        if day > self.end:
            day = self.end
        if getattr(self, 'failed', None) is not None:
            fd = getattr(self, 'failed_day', None)
            if fd is None or day >= fd:
                raise self.failed
            return
        d = self.done + ONE_DAY
        try:
            with self.meeting():
                if self.done < day:
                    self.read_changes(day)
                while self.done < day:
                    d = self.done + ONE_DAY
                    self.walk_day(d)
                    self.done = d
        except TallyError as e:
            self.failed = e
            self.failed_day = d
            raise

    def start_day(self, d):
        """What stands at the start of d, its start readings, and nothing d books (mreads.m_walk_at)."""
        self.touched, self.batch_legs = set(), {}
        self.read_changes(d)
        for key, kind, obj in sorted(self.sched.pop(d.toordinal(), []), key=lambda a: a[0]):
            if key[1] <= 0:
                self.act(key, kind, obj)
        self.parts_flush((d.toordinal(), 0, 999))

    def walk_day(self, d):
        self.read_plans([d.toordinal()])
        acts = self.sched.pop(d.toordinal(), [])
        acts.sort(key=lambda a: a[0])
        # the day's plans, read as of their booking: what earlier days refused, then what the batch itself does
        plans = [(k, obj[0], obj[1]) for k, kind, obj in acts if kind in ('leg', 'legq') and k[1] <= 2]
        for k, i, lg, err in [(k, i, lg, self.reread(i, lg, k)) for k, i, lg in plans]:
            if err is not None:
                self.refuse_leg(i, lg, err, k)
        self.touched = set()
        self.batch_legs = {}
        batch_open = True
        i = 0
        closing = None
        o_ = d.toordinal()
        start_open = True
        while i < len(acts):
            key, kind, obj = acts[i]
            if start_open and key[1] >= 1:
                # tally 2.1: the start readings' parts before the day's first batch (partswalk)
                start_open = False
                self.parts_flush((o_, 0, 999))
            if batch_open and key[1] > 2:
                # the day's first batch ends: its sign rule, taken together (L §5.10 point 1)
                batch_open = False
                self.check_batch(d, (d.toordinal(), 2, 9, '\uffff', 9))
                self.settle_batch(plans, (d.toordinal(), 2, 9, '\uffff', 9))
                self.parts_flush((o_, 2, 999))
            if closing is None and key[1] >= 4:
                # the readings at the day's end: their pads are tested together (L §5.10 point 3; E §4.2 step 5)
                closing = self.grp_legs = {}
            if kind == 'decday':
                # every decision of this move due today, in this stratum
                mi, dd = obj
                self.run_decisions(mi, dd, key)
            else:
                self.act(key, kind, obj)
            i += 1
        if start_open:
            self.parts_flush((o_, 0, 999))
        if batch_open:
            self.check_batch(d, (d.toordinal(), 2, 9, '\uffff', 9))
            self.settle_batch(plans, (d.toordinal(), 2, 9, '\uffff', 9))
            self.parts_flush((o_, 2, 999))
        if closing is not None:
            self.grp_legs = None
            o = d.toordinal()
            self.check_group(closing, (o, 4, 9, '\uffff', 9), lambda k: k[0] == o and k[1] == 4,
                             lambda place, b, legs: '%s takes %s %s' % (
                                 ', '.join(sorted(set(mv.id for mv, lg in legs))), place,
                                 'below 0' if self.m.kind_sign(self.m.things[place].base) == 'min0' else 'above 0'))
        self.parts_flush((o_, 99))
        self.close_day(d)
        self.parts_close(d)

    def check_batch(self, d, key):
        """L §5.10 The sign rule, point 1: after the day's first batch, taken together (its readings at the start,
        its observations but those booked at a decision's point, and its plans). A balance that breaks it is refused
        from there (RUN-PLACE `<place> is <b> after the day's observations and plans of <d>`), with the batch's legs at
        the place (E §4.2 step 5: each leg of that batch at the place; a refused leg isn't booked, and every read of
        it is refused)."""
        bl = self.batch_legs
        self.batch_legs = {}
        o = d.toordinal()
        self.check_group(bl, key, lambda k: k[0] == o and k[1] <= 2,
                         lambda place, b, legs: '%s is %s after the day\'s observations and plans of %s' % (place, b, d))

    def check_group(self, bl, key, match, msg):
        """The sign rule at one of its points (L §5.10; E §4.2 step 5, round 18 C2-1): bl {(place, unit): [(movement,
        leg)]} the legs booked together, key the point. Each place is tested against the balance the group leaves,
        all of its legs booked; a place that breaks its kind's sign rule is refused from there with the group's legs
        at it (RUN-PLACE), which aren't booked (match picks their entries); every place a refused leg touches is
        refused from there, so taking the legs back leaves no other balance of the group to test. Every place is
        tested before any leg is taken back, so the order of places changes nothing (snap11 tested them one by one
        in name order, taking back as it went)."""

        def broken(place, u):
            st = self.pstate(place, u, key, raw=True)
            if st.val is None or st.hole or st.perm or st.bad:
                return None
            return st.val.q if self.sign_breaks(place, st.val.q) else None

        def words(place, u, nv):
            # the bytes the refusal at place prints for the balance nv (below)
            if not bl[(place, u)]:
                return '%s is %s after its reading at %s' % (
                    place, fmt(qty(nv, u)), self.__dict__.get('anchor_at', {}).get((place, u)))
            return msg(place, fmt(qty(nv, u)), bl[(place, u)])
        places = sorted(bl, key=str)
        bad = [(pu, nv) for pu in places for nv in [broken(*pu)] if nv is not None]
        for (place, u), nv in bad:
            # the sign rule's refusal reads the place's balance: it rests on every entry that balance rests on (L §8.2
            # l.2248; tally 2.2.1 P35, B1's second form)
            plg = self.logs.get((place, u))
            rc = self.cum(plg, len(plg.ents) - 1) if plg is not None and plg.ents else None
            if not bl[(place, u)]:
                # an anchored place (an opening included) with no leg of the group at it: refused from here, with the
                # reading's own message (L §8.4; tally 2.1.2, issue #46)
                at = self.__dict__.get('anchor_at', {}).get((place, u))
                self.add(place, u, Ent(key, 'bad', err=refuse('RUN-PLACE', words(place, u, nv)), coll=rc))
                continue
            err = refuse('RUN-PLACE', words(place, u, nv))
            for mv, lg in bl[(place, u)]:
                if (mv.id, lg.name) in self.bad_legs:
                    continue
                self.refuse_leg(mv, lg, err, key)
                c = _coll()
                if rc is not None:
                    c.merge(rc)
                if getattr(mv, 'coll', None) is not None:
                    c.merge(mv.coll)
                self.bad_reads[(mv.id, lg.name)] = c
                for p in (lg.frm, lg.to):
                    if isinstance(p, Thing):
                        self.unbook(p.name, u, mv, lg, match)
                for p in (lg.frm, lg.to):
                    if isinstance(p, Thing):
                        self.add(p.name, u, Ent(key, 'bad', err=err, mv=mv, coll=c))

    def reading_group(self, key):
        """The sign rule's group a reading at key joins (L §5.10), as book_leg picks it for the reading's pad: the
        day's first batch (point 1) or the closing readings' (point 3)."""
        if key[1] <= 2 and getattr(self, 'batch_legs', None) is not None:
            return self.batch_legs
        return getattr(self, 'grp_legs', None)

    def sign_breaks(self, place, nv):
        sign = self.m.kind_sign(self.m.things[place].base)
        return (sign == 'min0' and nv < 0) or (sign == 'max0' and nv > 0)

    def sign_anchor(self, key, place, unit, rv, it):
        """L §5.10, E §4.2 step 5 (tally 2.1.2, issue #46, the user's "2: spec wins, refused"): an anchor, an opening
        included, books no leg; its place is tested at the reading's point like any balance, and one beyond its kind's
        sign rule is refused from there (RUN-PLACE `<place> is <b> after its reading at <instant>`). tally 2.1.1 tested
        a reading's other place only."""
        if not isinstance(rv, Num) or self.m.kind_sign(self.m.things[place].base) not in ('min0', 'max0'):
            return
        grp = self.reading_group(key)
        if grp is not None:
            grp.setdefault((place, unit), [])
            self.__dict__.setdefault('anchor_at', {})[(place, unit)] = it
        elif self.sign_breaks(place, rv.q):
            self.add(place, unit, Ent(key, 'bad', err=refuse('RUN-PLACE', '%s is %s after its reading at %s' % (
                place, fmt(rv), it))))

    def unbook(self, place, u, mv, lg, match):
        """Take back a leg the sign rule refuses at a check of a group: "A refused leg isn't booked" (E §4.2 step 5);
        match picks the group's entries by key."""
        log = self.logs.get((place, u))
        if log is None:
            return
        drop = [j for j, e in enumerate(log.ents) if e.kind == 'delta' and e.mv is mv and e.note == lg.name and
                match(e.key)]
        if not drop:
            return
        for j in drop:
            e = log.ents[j]
            if self.inside(place) and e.flow is not None and isinstance(e.flow, Num):
                other = lg.to if lg.frm is not None and isinstance(lg.frm, Thing) and lg.frm.name == place else lg.frm
                if not (isinstance(other, Thing) and self.inside(other.name)):
                    self.inv2_add(u, -e.flow.q)
        i0 = drop[0]
        kept = log.ents[:i0] + [e for j, e in enumerate(log.ents) if j >= i0 and j not in drop]
        prev = kept[i0 - 1].st if i0 > 0 else self.default(place, u)
        for j in range(i0, len(kept)):
            kept[j].st = apply(prev, kept[j], j)
            prev = kept[j].st
        log.ents = kept
        log.keys = [e.key for e in kept]
        del log.cum[i0:]

    def act(self, key, kind, obj):
        eng = self.eng
        if kind == 'read':
            self.apply_reading(key, *obj)
        elif kind == 'obs':
            o, lg = obj
            self.book_obs_leg(o, lg, key)
        elif kind == 'leg':
            i, lg = obj
            if (i.id, lg.name) in self.bad_legs:
                # it read a leg an earlier day refused (reread)
                self.leg_bad(i, lg, self.bad_legs[(i.id, lg.name)], key)
                return
            reg = ()
            if i.status == 'past' and not i.obs and not self.same_observed(i):
                reg = (('unfulfilled', i.id),)
            self.book_leg(i, lg, key, reg=reg, coll=i.coll)
        elif kind == 'legq':
            i, lg, qs = obj
            if (i.id, lg.name) in self.bad_legs:
                self.leg_bad(i, lg, self.bad_legs[(i.id, lg.name)], key)
                return
            q = set(qs)
            if isinstance(lg.amount, Hole):
                q |= lg.amount.qs
            if isinstance(lg.amount, TallyError):
                self.leg_bad(i, lg, lg.amount, key)
                return
            for p in (lg.frm, lg.to):
                if isinstance(p, Thing):
                    self.add(p.name, lg.unit or '*', Ent(key, 'hole', qs=frozenset(q), mv=i, coll=i.coll,
                                                         flow=Hole(q)))
        elif kind == 'legbad':
            i, lg, err = obj
            # a refused movement whose day is a hole or refused may fall after any reading, so no reading ends its
            # refusal (tally 2.1.8 R11; its hole twin is sched_hole's perm)
            self.leg_bad(i, lg, err, key, 'pbad' if day_lo(i.day) is None else 'bad')
        elif kind == 'perm':
            i, lg, qs = obj
            for p in (lg.frm, lg.to):
                if isinstance(p, Thing):
                    self.add(p.name, lg.unit or '*', Ent(key, 'perm', qs=qs, mv=i, coll=i.coll, flow=Hole(qs)))
        elif kind == 'adjread':
            err = self.adj_refusal(obj) if obj.err is None else None
            if err is not None:
                # as sched_adj's refused one: no hole beside it, and no remainder to list
                self.adj_bad.add(obj.id)
                for p, ent in self.adj_ents.get(obj.id, ()):
                    self.adj_regs[p].remove(ent)
                for p in (obj.leg.frm, obj.leg.to):
                    if isinstance(p, Thing):
                        self.add(p.name, '*', Ent(key, 'bad', err=err, mv=obj))
        elif kind == 'changed':
            place, unit, q, a = obj
            if a.id in self.adj_bad:
                return
            self.add(place, unit or '*', Ent(key, 'perm', qs=q, mv=a, coll=a.coll, note='changed'))
        elif kind == 'mark':
            place, unit, r, c = obj
            self.add(place, unit or '*', Ent(key, 'mark', reg=(r,), coll=c))
        elif kind == 'decided':
            place, unit, c = obj
            self.add(place, unit or '*', Ent(key, 'mark', reg=(), coll=c))
        elif kind == 'placehole':
            place, qs, i = obj
            self.add(place, '*', Ent(key, 'perm', qs=qs, mv=i, coll=i.coll, flow=Hole(qs)))
        elif kind == 'global_hole':
            self.add('*', '*', Ent(key, 'perm', qs=frozenset(obj.qs)))
        elif kind == 'global_bad':
            self.add('*', '*', Ent(key, 'bad', err=obj))
        elif kind == 'placebad':
            place, err, i = obj
            self.add(place, '*', Ent(key, 'bad', err=err, mv=i))

    # -- the refused legs, and the movements that read them (L §8 What a result reads; E §4.2 step 5) -------------
    def refuse_leg(self, mv, lg, err, key):
        """Keep a leg's refusal, with the point of the walk that made it."""
        self.bad_legs[(mv.id, lg.name)] = err
        self.bad_at[(mv.id, lg.name)] = key
        bisect.insort(self.bad_points, key)

    def base_point(self):
        """The point up to which a projection reads the walk it continues: a decision's, before its own legs."""
        p = self.point
        return p[:4] + (p[4] - 1,) if p is not None and p[1] == 3 else p

    def holding(self, key):
        """The walk that holds an instant, and the instant there (E §4.3 step 1; tally 2.3.2, ruling 60): a
        projection's walk holds what follows the point it starts after, the walk it continues everything up to it. Every
        read of a day's state asks it; a walk's own booking doesn't, which starts from the balance at that point."""
        w = self
        while w.base is not None and w.point is not None and (key[0] < w.point[0] or key <= w.point):
            key = min(key, w.base_point())
            w = w.base
        return w, key

    def chain(self):
        """This walk and those it continues, each with the point up to which it is read (None: all of it)."""
        w, cut = self, None
        while w is not None:
            yield w, cut
            if w.point is not None:
                cut = w.point if cut is None else min(cut, w.point)
            w = w.base

    def before_start(self, point):
        """Of the walk a projection continues, a reader takes only the refusals before the projection's start."""
        return self.point if point is None or self.point is None else min(point, self.point)

    def refusal(self, mid, leg, point=None):
        """A leg's refusal made before point (None: so far), here or in the walk this one continues, and its reads."""
        w = self
        while w is not None:
            at = w.bad_at.get((mid, leg))
            if at is not None and (point is None or at < point):
                return w.bad_legs[(mid, leg)], w.bad_reads.get((mid, leg))
            point = w.before_start(point)
            w = w.base
        return None, None

    def refusals(self, point=None):
        """How many legs are refused before point (None: so far), in the walk this one continues too."""
        n = len(self.bad_points) if point is None else bisect.bisect_left(self.bad_points, point)
        return n + (self.base.refusals(self.before_start(point)) if self.base is not None else 0)

    def reread(self, i, lg, key):
        """The refusal of a plan's leg once the plan is read again as of its booking, or None: refused where its amount
        reads a leg this walk has refused, or where anything else of the plan does. Its day and existence stay as
        planned."""
        legs = i.coll.legs if i.coll is not None else None
        point = booked_by(key)
        if not legs or isinstance(lg.amount, TallyError) or not self.refusals(point):
            return None
        if not any(self.refusal(mid, x, point)[0] is not None for mid, x in legs):
            return None
        for mid, x in sorted(i.key_legs or ()):
            # its keys' where, which decided that it exists, isn't read again: a leg it read refuses it
            err, c = self.refusal(mid, x, point)
            if err is not None:
                self.bad_reads[(i.id, lg.name)] = c
                return err
        j = self.read_again(i, point)
        err = j.err if j.err is not None else next(
            (x.amount for x in j.legs if x.name == lg.name and isinstance(x.amount, TallyError)), None)
        if err is not None:
            self.bad_reads[(i.id, lg.name)] = j.coll        # what it rests on, for a read of the leg (E §8.2)
        return err

    def read_again(self, i, point, cut=None):
        """Plan i evaluated with the refusals before point, at its booking cut, or at a later version's (adj_refusal)."""
        k = (i.id, self.refusals(point), cut)
        if k not in self.rereads:
            ans = getattr(i, 'answered', None)
            exists0 = getattr(i, 'exists0', True) if cut is None else True
            at_cut = cut if cut is not None else ans[0] if ans is not None else None
            self.rereads[k] = self.eng.eval_inst(i.move, i.env, i.keys, self.tctx, exists0, at_cut=at_cut,
                                                 sees=(self, point))
        return self.rereads[k]

    def attr(self, i, name, point):
        """An attribute of plan i, which read a leg, for a reader that sees the refusals before point (None: all): as
        planned until i is booked, from then on read as of its booking. At a past booking's own cut i has no status yet.
        One whose existence is a hole has its day, and a refusal outranks its hole (L §8.4; ruling 42)."""
        if not isinstance(i.day, datetime.date) or i.status not in (None, 'past', 'plan', 'hole') or i.day > self.end:
            return i.attrs[name]
        at = booked_by(K_start(i.day))
        if (point is not None and point < at) or \
                not any(self.refusal(mid, x, at)[0] is not None for mid, x in i.attr_legs[name]):
            return i.attrs[name]
        j = self.read_again(i, at)
        if j.coll is not None:
            self.eng.cur.merge(j.coll)      # what the refusal it met read, too (E §8.2; as a refused leg's read)
        if name not in j.attrs:
            raise j.err
        return j.attrs[name]

    def adj_refusal(self, a, point=None):
        """The refusal of an adjustment's change for a reader that sees the refusals before point (None: all), or None:
        each state it is measured between is read as of the adjusted booking (L §8 What a result reads), and one whose
        leg's amount is refused there refuses the change (L §5.14.3 Detection; tally 2.3.2)."""
        i = a.inst
        if not a.measured or not isinstance(i.day, datetime.date):
            return None
        at = booked_by(K_start(i.day))
        if point is not None and point < at:
            return None
        for mid, x in sorted(i.key_legs or ()):
            err, c = self.refusal(mid, x, at)
            if err is not None:
                if c is not None:
                    self.eng.cur.merge(c)
                return err
        for cut, legs in a.measured:
            if any(self.refusal(mid, x, at)[0] is not None for mid, x in legs):
                j = self.read_again(i, at, cut)
                if j is None:
                    continue
                err = j.err if j.err is not None else next(
                    (x.amount for x in j.legs if x.name == a.leg.name and isinstance(x.amount, TallyError)), None)
                if err is not None:
                    if j.coll is not None:
                        self.eng.cur.merge(j.coll)
                    return err
        return None

    def settle_batch(self, plans, key):
        """After the day's first batch is checked: a leg it refused is refused for every read of it, the batch's own
        amounts included, until no more is (E §4.2 step 5). The day's plans that read one aren't booked either."""
        o = key[0]
        while True:
            new = [(i, lg, err) for k, i, lg in plans if (i.id, lg.name) not in self.bad_legs
                   for err in [self.reread(i, lg, k)] if err is not None]
            if not new:
                return
            for i, lg, err in new:
                self.refuse_leg(i, lg, err, key)
                for p in (lg.frm, lg.to):
                    if isinstance(p, Thing):
                        self.unbook(p.name, lg.unit, i, lg, lambda k: k[0] == o and k[1] <= 2)
            for i, lg, err in new:
                self.leg_bad(i, lg, err, key)

    def leg_bad(self, mv, lg, err, key, kind='bad'):
        """A refused leg refuses its places from key; a leg whose amount is refused has no unit of its own, so it is
        kept at its place's unit, where the place's next reading ends it (tally 2.1.8 R11), or at every unit of a
        place of unit any."""
        for p in (lg.frm, lg.to):
            if isinstance(p, Thing):
                u = lg.unit or (self.m.place_unit(self.m.things[p.name]) if p.name in self.m.things else None)
                self.add(p.name, u or '*', Ent(key, kind, err=err, mv=mv, coll=self.bad_reads.get((mv.id, lg.name))))

    # -- same lines and consolidation (L §6.1, §5.19 SF-25) -----------------------------------------------------
    def same_pairs(self):
        """{movement id: (group, the same line naming it)} of the lines the walk's cut sees (moves.same_pairs)."""
        from .moves import same_pairs
        return same_pairs(self.m, self.tctx)

    def as_written(self, x, y):
        """x and y in the order a same line naming both writes them (2.1.7's R9: a same line named in a message prints
        its sides as written; tally 2.2.1, 230.Q-5a), else as given."""
        from .moves import same_lines
        for a, b, _l, _o in same_lines(self.m, self.tctx):
            if (a, b) == (y, x):
                return (y, x)
            if (a, b) == (x, y):
                return (x, y)
        return (x, y)

    def line_naming(self, x, y):
        """The same line, as written, that a refusal of x's end for y names: one naming both, else the first that names y
        with a side in x's group (a chain); None if none does (tally 2.2.1 P48, N4: no invented line)."""
        from .moves import same_lines
        ls = [(a, b) for a, b, _l, _o in same_lines(self.m, self.tctx)]
        for a, b in ls:
            if set((a, b)) == set((x, y)):
                return (a, b)
        grp = set(self.same_pairs().get(x, ((x,), None))[0])
        for a, b in ls:
            if y in (a, b) and (b if a == y else a) in grp:
                return (a, b)
        return None

    def same_observed(self, i):
        """Whether a plan instance is stated same as an observation (L §6.1: the group is one movement, and it was
        observed), so it is no unfulfilled instance."""
        pr = self.same_pairs().get(getattr(i, 'id', None))
        if pr is None:
            return False
        for x in pr[0]:
            o = self.movement(x)
            if o is not None and o is not i and isinstance(o, ObsMv):
                return True
        return False

    def movement(self, mid):
        """A plan instance or an observation of this timeline by id (for a same line's partner)."""
        idx = getattr(self, '_mv_index', None)
        if idx is None:
            idx = {}
            for i in self.eng.plan_insts(self.tctx):
                idx[i.id] = i
            for o in self.eng.observations(self.tctx):
                idx[o.id] = o
            for q in sorted(self.m.moves):
                mi = self.m.moves[q]
                if mi.decision:
                    for i in self.eng.decision_instances(mi, self.tctx):
                        idx.setdefault(i.id, i)
            self._mv_index = idx
        return idx.get(mid)

    def consol(self, mv, lg):
        """What each end of a leg books under the same lines (L §6.1): None (as usual), 'skip' (counted once, by the
        movement it is the same as), or a Hole (HOLE-SAME)."""
        from .joint import owner_of, shown
        m = self.m
        J = getattr(m, 'joint', None)
        pairs = self.same_pairs()
        if J is None and not pairs:
            return (None, None)
        if isinstance(mv, PadMv) or getattr(mv, 'kind', None) == 'adjustments' or not hasattr(mv, 'id'):
            return (None, None)
        sides = (lg.frm, lg.to)
        pr = pairs.get(mv.id)
        if pr is not None:
            group, line = pr
            others = []
            waiting = []
            for x in group:
                if x == mv.id:
                    continue
                o = self.decs.get(x) or self.movement(x)
                if o is None:
                    # L §6.1 (round 14): "A side that names an instance that doesn't exist is refused, as a fulfils
                    # that names one is (RUN-RECORD)"; L §8.4 "same <p> = <q>: <p> doesn't exist"
                    ln = pairs.get(x, (None, (x, mv.id)))[1]
                    raise refuse('RUN-RECORD', 'same %s = %s: %s doesn\'t exist' % (shown(ln[0]), shown(ln[1]),
                                                                                  shown(x)))
                if getattr(o, 'decision', False) and not getattr(o, 'ran', False) and (
                        not getattr(mv, 'decision', False) or (
                            isinstance(lg.day, datetime.date) and day_lo(o.day) is not None and
                            day_lo(o.day) > lg.day)):
                    # a decision side waits for a later one too: their two days bound it, the hole from the first
                    # (B5 for decision sides, rulings 14 and 17 B; f12 b6)
                    waiting.append(o)
                    continue
                others.append(o)
            out = []
            for si, p in enumerate(sides):
                if not isinstance(p, Thing):
                    out.append(None)
                    continue
                w = self.same_wait_for(mv, lg, p, waiting)
                if w is not None:
                    out.append(w)
                    continue
                # the members that book p in this unit, with the leg and side that touch it. L §6.1: "A place one of
                # them books (an observed row books where its statement covers, §5.19) takes that one's legs"; a plan
                # instance modelled past is never booked (L §5.19 Coverage, "its observations stand in for it where
                # they are booked"), so it books no place here (TX-F1, writer 10: snap14 let it take acc, then booked it
                # nowhere), and an observation books an end another version covers from that version's row
                touch = [(mv, lg, si)]

                def at_p(legs):
                    return [g for g in legs if (g.unit or '*') == (lg.unit or '*') and
                            any(isinstance(q, Thing) and q.name == p.name for q in (g.frm, g.to))]
                mine = at_p(mv.legs)
                lonely = []
                for o in others:
                    if getattr(o, 'status', None) == 'modelled' and not getattr(o, 'decision', False):
                        continue
                    # a row with a leg of this one's name is one fact with it: that leg alone is compared (HOLE-SAME's
                    # row, "one fact, each row once"; tally 2.2.1, 237.2)
                    named = [g for g in o.legs if g.name == lg.name]
                    if not named:
                        # legs pair by name, then by order among the unpaired at p; a leg with no partner where the
                        # other books p is HOLE-SAME, its missing side none (tally 2.3.1 rulings 25, P42 B2, P43)
                        theirs = at_p(o.legs)
                        mine_un = [g for g in mine if not any(h.name == g.name for h in o.legs)]
                        theirs_un = [h for h in theirs if not any(g.name == h.name for g in mv.legs)]
                        ku = next((j for j, g in enumerate(mine_un) if g is lg), None)
                        named = theirs_un[ku:ku + 1] if ku is not None else []
                        if not named and theirs:
                            lonely.append(o)
                    for g in named:
                        for sj, q in enumerate((g.frm, g.to)):
                            if isinstance(q, Thing) and q.name == p.name and (g.unit or '*') == (lg.unit or '*'):
                                if isinstance(o, ObsMv):
                                    gd = g.day if isinstance(g.day, datetime.date) else o.day
                                    if isinstance(gd, datetime.date) and not self.obs_end_on(o, q, gd):
                                        continue
                                touch.append((o, g, sj))
                if lonely:
                    out.append(self.same_hole(touch + [(o, None, si) for o in lonely], lg, p))
                    continue
                if len(set(id(x[0]) for x in touch)) < 2:
                    if J is not None and owner_of(mv.id) == '' and owner_of(p.name) != '':
                        # the joint model's own movement into a member's place that no same links to that member's
                        # own movement there (L §6.1 SF-32): not booked, a hole naming it, listed
                        q = '%s crosses to %s with no link' % (shown(mv.id), owner_of(p.name))
                        h = LeftHole([(q, shown(mv.id))])
                        h.left_out = (getattr(getattr(mv, 'move', None), 'id', None) or mv.id, lg.day)
                        out.append(h)
                        continue
                    out.append(None)      # "At a place only one of them touches, that one books as written"
                    continue
                agree = all(sj == si and vkey(g.amount) == vkey(lg.amount) and g.day == lg.day
                            for o, g, sj in touch[1:])
                from .moves import same_days, id_order as _ido
                if not agree and all(sj == si and vkey(g.amount) == vkey(lg.amount) for o, g, sj in touch[1:]):
                    # the booking takes the reads' comparison of days (tally 2.2.1 P43 S1): agreed (a one-day window
                    # against its day) or undecided, the movement is booked once, by its first window side in id
                    # order, so a balance carries the window's hole and no HOLE-SAME of equal amounts (F9)
                    hs = [t for t in touch if isinstance(t[1].day, Hole)]
                    if hs:
                        # a side whose day is a hole gives its question and no HOLE-SAME of equal amounts beside it
                        # (tally 2.2.1 P45 (e)): the movement is booked once, by that side
                        first = min(hs, key=lambda t: _ido(self.m, t[0].id))
                        out.append(None if first[0] is mv else 'skip')
                        continue
                    dc = same_days([g.day for o, g, sj in touch])
                    if dc is None:
                        ws = [t for t in touch if isinstance(t[1].day, Iv)] or touch
                        first = min(ws, key=lambda t: _ido(self.m, t[0].id))
                        out.append(None if first[0] is mv else 'skip')
                        continue
                    if dc != 'differ':
                        # undecided: which balance holds depends on the day the window leaves open, also after the
                        # window's end, since a pin on days that disagree gives HOLE-SAME (P43, a decided
                        # disagreement stays the hole; P45 (d)): the window's hole of each undecided side, labelled so
                        from .joint import shown as _sh
                        from .evaluate import carry_hole as _ch
                        qs = []
                        for k in dc:
                            o, g = touch[k][0], touch[k][1]
                            qs.append(_ch(Hole([('date within %s not precise enough for a balance' %
                                                 g.day.window_text(), _sh(o.id))]), g.day))
                        out.append(merge(*qs) if len(qs) > 1 else qs[0])
                        continue
                    if all(isinstance(g.day, datetime.date) for o, g, sj in touch):
                        # equal amounts on two known days: `same`'s two days are its bounds, a reader by its ends (L
                        # §4.4, §5.14 l.1361; tally 2.3.1 R1, N245.21): the hole from the first day, the amount on the
                        # last, booked once, by the first in id order among those on the last day
                        last = max(g.day for o, g, sj in touch)
                        if lg.day == last:
                            lasts = [t for t in touch if t[1].day == last]
                            first = min(lasts, key=lambda t: _ido(self.m, t[0].id))
                            # a hole a side opened waiting for this decision is the one its point ends (same_wait_for)
                            sh = getattr(self, 'same_open', {}).get((mv.id, p.name)) or self.same_hole(touch, lg, p)
                            out.append(('unsame', sh) if first[0] is mv else 'skip')
                            continue
                        out.append(self.same_hole(touch, lg, p))
                        continue
                if agree:
                    # L §6.1 (round 14): "it is booked once, at the point in the day's order of the latest of them"
                    latest = max(touch, key=lambda t: same_book_key(t[0], t[1]))
                    out.append(None if latest[0] is mv else 'skip')
                    continue
                out.append(self.same_hole(touch, lg, p))
            return tuple(out)
        if J is None:
            return (None, None)
        x = owner_of(mv.id)
        out = []
        for p in sides:
            if not isinstance(p, Thing):
                out.append(None)
                continue
            rep = p.name
            if x == '' and owner_of(rep) != '':
                # L §6.1 The joint model's own movements (OQ-7, SF-32): "A movement of the joint model's own versions
                # into a member's place changes no member's answer, since the member is closed: it is booked there
                # only where same or fulfils links it to the member's own movement. Otherwise it is listed in the
                # joint model's register (left out:, §8.2), and a joint total over that place is a hole naming it";
                # L §8.1 HOLE-SAME `<movement> crosses to <member> with no link`. (A same line naming it is handled
                # above; a fulfils of a member's instance books as an observation does.)
                mem = owner_of(rep)
                q = '%s crosses to %s with no link' % (shown(mv.id), mem)
                h = LeftHole([(q, shown(mv.id))])
                h.left_out = (getattr(getattr(mv, 'move', None), 'id', None) or mv.id, lg.day)
                out.append(h)
                continue
            if rep not in J.groups:
                out.append(None)
                continue
            ys = sorted(set(o for (o, r) in J.owner_place if r == rep and o != x))
            if not ys:
                out.append(None)
                continue
            q = '%s crosses to %s with no link' % (shown(mv.id), ', '.join(y or m.header.id for y in ys))
            out.append(Hole([(q, shown(mv.id))]))
        return tuple(out)

    def same_hole(self, touch, lg, p):
        """"where they give that place different amounts or days, it is a hole movement there (HOLE-SAME) that may fall
        on either day": each member's end there is that hole. L §8.1 HOLE-SAME: "<p> and <q> are one, but <x> differs
        on <d>: <a> (<row>) and <b> (<row>)", the members in the order of their ids, each of a larger class named
        (tally 2.1.8 S6, #177)."""
        from .joint import shown
        from .moves import and_list
        from .moves import id_order
        touch = sorted(touch, key=lambda t: id_order(self.m, t[0].id))
        names = and_list(shown(t[0].id) for t in touch)
        days = sorted(set(g.day for o, g, sj in touch if g is not None and isinstance(g.day, datetime.date)))
        # a side with no partner leg prints `none` (tally 2.3.1 rulings 25, P43)
        parts = and_list('%s (%s)' % ('none' if g is None else fmt(g.amount) if not isinstance(g.amount, TallyError)
                                      else 'refused', shown(o.id)) for o, g, sj in touch)
        what = ('leg %s' % lg.name) if all(g is None or g.name == lg.name for o, g, sj in touch) else \
            ('the leg at %s' % shown(p.name))
        q = '%s are one, but %s differs on %s: %s' % (
            names, what, ', '.join(str(d) for d in days), parts)
        return Hole([(q, ', '.join(shown(t[0].id) for t in touch))])

    def same_wait_for(self, mv, lg, p, waiting):
        """An end at place p of a movement stated same as a decision instance not yet run (L §6.1: "a place two of them
        book ... takes it at the point of the last of them in the day's order (§5.14.2), since a decision's amount is
        known only at its point, and where they give it different amounts or days it is a hole movement there
        (HOLE-SAME) that may fall on either day"): ('wait', decision) to book it at the decision's point, a Hole where
        their days differ, None where the decision doesn't book p."""
        from .joint import shown
        for dec in waiting:
            dday = day_lo(dec.day)
            if dday is None:
                return None
            changes = self.inst_places(dec, dday)[0]
            if changes is not None and p.name not in changes:
                continue
            if isinstance(lg.day, datetime.date) and lg.day == dday:
                return ('wait', dec)
            n1, n2 = self.as_written(mv.id, dec.id)
            q = '%s and %s are one, but the leg at %s differs on %s: %s (%s) and its day %s (%s)' % (
                shown(n1), shown(n2), shown(p.name), lg.day,
                fmt(lg.amount) if not isinstance(lg.amount, TallyError) else 'refused', shown(mv.id), dday,
                shown(dec.id))
            h = Hole([(q, '%s, %s' % (shown(mv.id), shown(dec.id)))])
            if isinstance(lg.day, datetime.date) and dday > lg.day:
                # the hole from this side's day, which the decision's point closes where their amounts agree
                # (rulings 17 B: booked from the latest on; f12 b8, c8)
                self.__dict__.setdefault('same_open', {})[(dec.id, p.name)] = h
            return h
        return None

    def same_release(self, run, key):
        """At a decision's point, the ends that waited for it (same_wait_for): booked by the decision where it books
        the place (once, at the latest point, or the HOLE-SAME hole its booking found), else by their own movement
        now; refused where the instance doesn't exist (L §6.1 RUN-RECORD)."""
        from .joint import shown
        pend = getattr(self, 'same_waiting', {}).pop(run.id, [])
        for mv, lg, si, reg, coll in pend:
            p = (lg.frm, lg.to)[si]
            if run.exists is False:
                ln = self.line_naming(mv.id, run.id)
                if ln is None:
                    raise refuse('ENGINE-INVARIANT', 'no same line names %s and %s' % (shown(mv.id), shown(run.id)))
                n1, n2 = ln
                self.leg_bad(mv, lg, refuse('RUN-RECORD', 'same %s = %s: %s doesn\'t exist' % (
                    shown(n1), shown(n2), shown(run.id))), key)
                continue
            hit = any(isinstance(q, Thing) and q.name == p.name and (g.unit or '*') == (lg.unit or '*')
                      for g in (run.legs or ()) for q in (g.frm, g.to)) and not getattr(run, 'modelled', False)
            if hit:
                continue
            ends = (si == 0, si == 1)
            self.book_leg(mv, lg, key[:4] + (key[4] + 1,), reg=reg, coll=coll, ends=ends)

    # -- booking (E §4.2 step 5) -----------------------------------------------------------------------------------
    def before_from(self, mv, lg, coll, day=None):
        """E §9 item 3, L §8.2 `before from:` (tally 2.1.7 R7, #121): a movement booked before a scenario's from that
        read that scenario's facts (its rows, a lifespan its entries change) is listed under each result whose reads
        reach it, in that branch and every branch over it; None for any other."""
        if coll is None or not getattr(self.m, 'scen_from', None):
            return None
        if day is None:
            day = lg.day if isinstance(lg.day, datetime.date) else getattr(mv, 'day', None)
        if not isinstance(day, datetime.date):
            return None
        froms = self.m.scen_from

        def changed(v):
            sc = getattr(v, 'scenario', None) if v is not None else None
            return sc is not None and in_world(v) and froms.get(sc) is not None and day < froms[sc]
        items = set(getattr(r.target, 'id', r.target) for r in coll.rows.values()
                    if changed(getattr(r, 'version', None)))
        # a rule by its id, a fact of the version that holds it (L §8.2; tally 2.3.2, R5)
        items |= set(i for (i, _v), r in (coll.rules or {}).items()
                     if changed(r.version if r.version is not None else r.v))
        for e in coll.reg:
            if e[0] == 'lifeof' and e[1] in self.m.things and \
                    any(changed(getattr(x, 'version', None)) for x in self.m.things[e[1]].entries):
                items.add(e[1])
        if not items:
            return None
        self.__dict__.setdefault('before_places', set()).update(
            p.name for p in (lg.frm, lg.to) if isinstance(p, Thing))
        name = getattr(getattr(mv, 'move', None), 'id', None) or getattr(mv, 'id', '?')
        return '%s on %s reads %s' % (name, day, ', '.join(sorted(items)))

    def book_leg(self, mv, lg, key, reg=(), coll=None, ends=(True, True)):
        """Book a leg's two ends (or the ends asked for); RUN-LIFESPAN, RUN-PLACE refuse it from that point."""
        m = self.m
        amt = lg.amount
        if isinstance(amt, TallyError):
            self.leg_bad(mv, lg, amt, key)
            return
        bf = self.before_from(mv, lg, coll)
        if bf is not None:
            reg = tuple(reg) + (('before from', bf),)
        cs = self.consol(mv, lg)
        if cs != (None, None):
            ends = list(ends)
            for si, (p, c) in enumerate(zip((lg.frm, lg.to), cs)):
                if c == 'skip':
                    ends[si] = False
                    if isinstance(lg.day, Iv) and isinstance(p, Thing):
                        # a window side counted by another ends its window here, booking nothing (P43 S1, F9)
                        u0 = lg.unit or self.m.place_unit(self.m.things[p.name]) or '*'
                        self.add(p.name, u0, Ent(key, 'hole', qs=EMPTY, wid='%s.%s' % (mv.id, lg.name)))
                elif isinstance(c, tuple) and c[0] == 'unsame':
                    if ends[si] and isinstance(p, Thing):
                        u0 = lg.unit or '*'
                        if c[1].qs <= self.pstate(p.name, u0, key).hole:
                            # the last of `same`'s two days: the hole of the first ends, and the leg books as written
                            self.add(p.name, u0, Ent(key, 'unsame', qs=frozenset(c[1].qs)))
                        else:
                            # a reading between the two days: the movement may fall on either side of it
                            self.inv2_add(u0, None)
                            self.add(p.name, u0, Ent(key, 'hole', qs=frozenset(c[1].qs), mv=mv, coll=coll,
                                                     flow=c[1], reg=reg, note=lg.name))
                            ends[si] = False
                elif isinstance(c, tuple) and c[0] == 'wait':
                    if ends[si]:
                        self.__dict__.setdefault('same_waiting', {}).setdefault(c[1].id, []).append(
                            (mv, lg, si, reg, coll))
                    ends[si] = False
                elif isinstance(c, Hole) and ends[si] and isinstance(p, Thing):
                    # the end is a hole naming the link that is missing, or the two rows that disagree (HOLE-SAME)
                    self.inv2_add(lg.unit or '*', None)
                    r2 = reg
                    lo = getattr(c, 'left_out', None)
                    if lo is not None:
                        # listed under every result that reads the place (L §8.2 left out:, §6.1)
                        r2 = tuple(reg) + (('left out joint', lo[0], str(lo[1])),)
                    self.add(p.name, lg.unit or '*', Ent(key, 'hole', qs=frozenset(c.qs), mv=mv, coll=coll, flow=c,
                                                         reg=r2, note=lg.name))
                    ends[si] = False
            ends = tuple(ends)
            if not any(ends):
                return
        sides = [(lg.frm, -1, ends[0]), (lg.to, 1, ends[1])]
        wid = '%s.%s' % (mv.id, lg.name) if isinstance(lg.day, Iv) else None
        if isinstance(amt, Hole):
            self.inv2_add(lg.unit or '*', None)
            for p, s, on in sides:
                if on and isinstance(p, Thing):
                    self.add(p.name, lg.unit or '*', Ent(key, 'hole', qs=frozenset(amt.qs), mv=mv, coll=coll,
                                                         flow=amt, reg=reg, wid=wid, win=lg.day if wid else None,
                                                         note=lg.name, sgn=s, leg=lg))
            return
        if amt.q == 0:
            return
        day = kday(key)
        u = lg.unit
        err = None
        for si, (p, s, on) in enumerate(sides):
            if not on or not isinstance(p, Thing):
                continue
            th = m.things[p.name]
            al = self.alive_day(th, day)
            if isinstance(al, Hole):
                # a leg into or out of a place stated same on a day its sides' lifespans disagree on: RUN-LIFESPAN on
                # one side, booked on the other, so the place takes a hole movement there (L §6.1, HOLE-SAME)
                self.inv2_add(u or '*', None)
                self.add(p.name, u or '*', Ent(key, 'hole', qs=frozenset(al.qs), mv=mv, coll=coll, flow=al, reg=reg,
                                               note=lg.name))
                sides[si] = (p, s, False)
                continue
            if not al:
                err = refuse('RUN-LIFESPAN', '%s moves into or out of %s outside its lifespan' % (
                    '%s.%s' % (mv.id, lg.name), p.name))
                break
        if not any(on for p, s, on in sides):
            return
        batch = key[1] <= 2 and getattr(self, 'batch_legs', None) is not None
        # in the day's first batch the sign rule waits for the whole batch (L §5.10 point 1); a decision's legs, with
        # the observations booked at its point, wait for one another, as the closing readings' pads do (L §5.10 points
        # 2 and 3; E §4.2 step 5, round 18 C2-1)
        grp = self.batch_legs if batch else getattr(self, 'grp_legs', None)
        if err is None and grp is not None:
            for p, s, on in sides:
                if on and isinstance(p, Thing):
                    grp.setdefault((p.name, u), []).append((mv, lg))
        if err is None and grp is None:
            for p, s, on in sides:
                if not on or not isinstance(p, Thing):
                    continue
                st = self.pstate(p.name, u, key, raw=True)
                if st.val is None or st.hole or st.perm or st.bad:
                    continue
                nv = st.val.q + s * amt.q
                sign = m.kind_sign(m.things[p.name].base)
                if sign == 'min0' and nv < 0:
                    hold = m.things[p.name].base in m.kinds['holdings'].subtree(m)
                    err = refuse('RUN-PLACE', '%s takes %s below 0%s' % (mv.id, p.name, ' units' if hold else ''))
                    break
                if sign == 'max0' and nv > 0:
                    err = refuse('RUN-PLACE', '%s takes %s above 0' % (mv.id, p.name))
                    break
        if err is not None:
            # "the place's balance is refused from that point ... and so is every read of the refused leg itself
            # (flows of its move over a span that holds it)" (E §4.2 step 5, round 10)
            self.refuse_leg(mv, lg, err, key)
            # a lifespan's refusal reads no balance, so it stands beside a window's hole; the sign rule's reads the
            # balance and stays the hole (tally 2.2.1 P41, F6)
            life = 'own' if getattr(err, 'code', None) == 'RUN-LIFESPAN' else None
            for p, s, on in sides:
                if isinstance(p, Thing):
                    self.add(p.name, u, Ent(key, 'bad', err=err, mv=mv, note=life))
            return
        # conservation (E §9 invariant 1): a leg booked whole adds its two ends; a pad's other end is its reading's
        # reset; an observed leg booked end by end from two statements is the WARN-LEGS case (E §6.1), left out; so is
        # a leg whose place is a hole, which books its known side only (L §5.14; tally 2.1.2, issue #31: a hole end
        # counted as booked, and the run refused ENGINE-INVARIANT)
        whole = all(on and isinstance(p, Thing) for p, s, on in sides) or isinstance(mv, PadMv)
        drop = self.labels_drop(lg)
        for i_, (p, s, on) in enumerate(sides):
            if on and isinstance(p, Thing):
                f = qty(s * amt.q, u)
                r_ = reg
                if drop and s == 1:
                    # tally 2.1 (L §3.6, §8.2, §8.5): WARN-LABELS, listed in the register of every result whose reads
                    # reach the receiving place from that leg on
                    r_ = tuple(reg) + (('labels', p.name, str(kday(key)), mv.id),)
                self.add(p.name, u, Ent(key, 'delta', mv=mv, flow=f, reg=r_, coll=coll, wid=wid,
                                        win=lg.day if wid else None, note=lg.name))
                if whole:
                    self.cons[u] = self.cons.get(u, 0) + s * amt.q
                if self.inside(p.name):
                    # invariant 2: a whole leg changes worth only across the boundary; a leg booked by its ends is
                    # left out, as from invariant 1
                    other = sides[1 - i_][0]
                    crosses = isinstance(other, Thing) and not self.inside(other.name)
                    if crosses or not whole:
                        self.inv2_add(u, s * amt.q)

    def own_obs(self, iid, t):
        """A decision's own observations booked before its day t (E §4.2 step 1), which its computation doesn't see
        (step 3), with the ends each booked (an end another version's row books, as a row stated same, isn't its own;
        L §5.19); None for none. Its run and its explain's trace (E §10 l.472) both read them."""
        own = [] if self.proj else [(lg, isinstance(lg.frm, Thing) and self.obs_end_on(o, lg.frm, lg.day),
                                     isinstance(lg.to, Thing) and self.obs_end_on(o, lg.to, lg.day))
                                    for o in self.eng.obs_links_for(iid, self.tctx) if o.err is None
                                    for lg in o.legs
                                    if isinstance(lg.day, datetime.date) and lg.day < t and lg.day < self.K and
                                    lg.day >= self.start]
        return own or None

    def book_obs_leg(self, o, lg, key):
        """Each end of an observed leg is booked from the observation of the version that covers its place that day;
        an end no version covers, from the observation itself; a leg with no covered end isn't booked (E §6.1)."""
        eng = self.eng
        d = lg.day
        if not d < self.K:
            return
        dd = getattr(o.target, 'day', None) if o.err is None and o.target is not None and o.target.decision else None
        if dd is not None and day_lo(dd) is not None and d == day_lo(dd):
            # one that names a decision's tuple dated its day is booked at that tuple's point, whether or not the
            # tuple exists there; every other on its own day (E §4.2 step 1, L §5.19; tally 2.3.1 rulings 22, P1-C1)
            return
        self.book_obs_now(o, lg, key)

    def book_obs_now(self, o, lg, key):
        eng = self.eng
        d = lg.day
        if o.err is not None:
            self.leg_bad(o, lg, o.err, key)
        else:
            # every observation is booked on its own day (L §5.19, E §4.2 step 1): each end of each leg from the
            # observation of the version that covers its place that day, an end no version covers from this one
            # (E §6.1)
            ends = tuple(self.obs_end_on(o, p, d) for p in (lg.frm, lg.to))
            self.book_leg(o, lg, key, coll=o.coll, ends=ends)

    def obs_end_on(self, o, p, d, ctx=None):
        """Whether observation o books its end at place p on day d (L §5.19 Booking an observation): "from the
        observation of the version that covers that place on that day; an end at a place no version covers ... from
        the observation itself". The joint model's own row into a member's place that only members' versions cover
        is the joint's own movement there, booked only where same or fulfils links it, else a hole naming it until the
        member's next reading, listed under left out: (L §6.1 SF-32, consol; the migrator's F-j)."""
        from .joint import owner_of
        cov = self.eng.covering(p.name, d, ctx if ctx is not None else self.tctx)
        if not cov or o.row.version in cov:
            return True
        return getattr(self.m, 'joint', None) is not None and isinstance(p, Thing) and \
            owner_of(o.row.version.id) == '' and owner_of(p.name) != '' and all(owner_of(v.id) != '' for v in cov)

    # -- readings (E §6.1) -----------------------------------------------------------------------------------------
    def apply_reading(self, key, iid, place, unit, r):
        m = self.m
        val = r.val
        c = _coll()
        c.rows[r.sid] = r
        if r.assumed is not None:
            c.reg.add(('assumed', r.assumed, ''))
        it = instant_text(r)
        if isinstance(val, tuple) and val[0] == 'hole':
            rv = Hole([(val[1], '%s[%s]' % (iid, place))])
        elif val is NONE:
            # L §5.19: "A reading whose value is none states no balance: it neither pads nor anchors, and with replace
            # it removes the reading it replaces"
            return
        else:
            rv = val
        if iid == 'opening':
            # invariant 2: an opening states the place's worth; its change counts as stated
            if not isinstance(rv, Hole) and self.inside(place):
                prev = self.pstate(place, unit, key, raw=True)
                if prev.val is None:
                    self.inv2_add(unit, rv.q)
                elif not (prev.hole or prev.perm or prev.imp or prev.bad):
                    self.inv2_add(unit, rv.q - prev.val.q)
                else:
                    self.inv2_add(unit, None)
            elif self.inside(place):
                self.inv2_add(unit, None)
            if isinstance(rv, Hole):
                self.add(place, unit, Ent(key, 'reset', val=qty(0, unit), qs=frozenset(rv.qs), coll=c,
                                          note='opening', row=r))
            else:
                self.add(place, unit, Ent(key, 'reset', val=rv, coll=c, note='opening', row=r))
                # an opening always anchors (L §5.19): its place is tested at its point (tally 2.1.2, issue #46)
                self.sign_anchor(key, place, unit, rv, it)
            return
        day = kday(key)
        if not day < self.K:
            return
        role = r.version.gap_roles.get(place)
        if role is None:
            raise LoadError('LOAD-GAPROLE', '%s states balance readings of %s with neither pad nor anchor'
                            % (r.version.id, place))
        before = self.pstate(place, unit, key, raw=True)
        booked = self.st_value(before, place, unit)
        gap = self.sub(rv, booked)
        # the gap is the reading less the booked balance at its instant (L §5.19), so it rests on what that balance
        # rests on (L §8.2: the register is transitive), and so does a pad, whose amount is the gap
        bc = self.booked_coll(place, unit, key)
        bc.merge(c)
        self.gaps.setdefault((place, day), []).append((key, gap, r, role, unit, bc))
        if self.inside(place):
            # invariant 2: an anchor's gap, or a pad's from outside, moves worth (a pad from an inside place moves it
            # between two inside places)
            if role[0] == 'anchor' or not self.inside(role[1].name):
                self.inv2_add(unit, gap.q if isinstance(gap, Num) else None)
        if role[0] == 'anchor':
            txt = 'anchor: %s %s, stated %s, difference %s' % (place, it, fmt(rv) if not isinstance(rv, Hole)
                                                               else fmt_hole(rv), gtext(gap))
            self.add(place, unit, Ent(key, 'reset', val=rv if not isinstance(rv, Hole) else qty(0, unit),
                                      qs=frozenset(rv.qs) if isinstance(rv, Hole) else EMPTY,
                                      # its difference is carried like every entry, as a pad's (L §8.2 the `open:`
                                      # row; tally 2.2.1 P35, N5)
                                      coll=self.open_kept(place, unit, key, c),
                                      reg=(('anchor', txt[len('anchor: '):]),), note='anchor', row=r))
            self.sign_anchor(key, place, unit, rv, it)
            return
        y = role[1]
        if isinstance(gap, TallyError):
            amt = gap
        elif isinstance(gap, Hole):
            amt = gap
        else:
            amt = qty(abs(gap.q), unit)
        positive = isinstance(gap, Num) and gap.q > 0
        frm, to = (Thing(y.name), Thing(place)) if (positive or not isinstance(gap, Num)) else \
            (Thing(place), Thing(y.name))
        pad = PadMv(r.version.id, place, it, amt, frm, to, day, unit)
        pad.coll = bc
        pad.point = key
        self.pads.append(pad)
        txt = 'pad: %s %s, %s of %s' % (place, it, pad.id, gtext(gap))
        reg = (('pad', txt[len('pad: '):]),)
        pad.reg = reg
        lg = pad.legs[0]
        # the other side: an ordinary leg
        yi = 0 if frm.name == y.name else 1
        ends = (yi == 0, yi == 1)
        # the reading's own place is tested at its point too, against the balance it states (L §5.10, E §4.2 step 5;
        # tally 2.1.2, issue #46, the user's "2: spec wins, refused"): in its point's group with the pad, or, after a
        # decision, as it is booked, the pad refused before anything is booked, as book_leg refuses; tally 2.1.1
        # tested the pad's other place only
        grp = self.reading_group(key)
        if grp is None and isinstance(gap, Num) and isinstance(rv, Num) and self.sign_breaks(place, rv.q):
            hold = m.things[place].base in m.kinds['holdings'].subtree(m)
            err = refuse('RUN-PLACE', '%s takes %s %s' % (pad.id, place, 'above 0' if m.kind_sign(
                m.things[place].base) == 'max0' else 'below 0' + (' units' if hold else '')))
            self.refuse_leg(pad, lg, err, key)
            for p in (frm, to):
                self.add(p.name, unit, Ent(key, 'bad', err=err, mv=pad))
        else:
            self.book_leg(pad, lg, key, reg=reg, coll=bc, ends=ends)
            if grp is not None and isinstance(gap, Num) and (pad.id, lg.name) not in self.bad_legs:
                grp.setdefault((place, unit), []).append((pad, lg))
        # x's balance after the instant is the reading
        flow = gap if not isinstance(gap, TallyError) else None
        if isinstance(gap, Num) and (pad.id, lg.name) not in self.bad_legs:
            # the reading's end of the pad, beside its other end; a pad refused as it is booked (RUN-PLACE, "that
            # reading's pad", E §4.2 step 5) books neither (writer 8, sixth pass: was ENGINE-INVARIANT)
            self.cons[unit] = self.cons.get(unit, 0) + gap.q
        self.add(place, unit, Ent(key[:4] + (key[4] + 1,), 'reset',
                                  val=rv if not isinstance(rv, Hole) else qty(0, unit),
                                  qs=frozenset(rv.qs) if isinstance(rv, Hole) else EMPTY, coll=self.open_kept(
                                      place, unit, key, c), reg=reg,
                                  mv=pad, flow=flow, note='pad', row=r))
        if grp is None and (pad.id, lg.name) in self.bad_legs and isinstance(rv, Num) and \
                self.sign_breaks(place, rv.q):
            # the balance the reading states breaks its place's sign rule: refused from there to the place's next
            # reading, as an anchor's is (L §5.10, E §4.2 step 5; tally 2.1.8 R11), not ended by its own reading
            self.add(place, unit, Ent(key[:4] + (key[4] + 1,), 'bad', err=self.bad_legs[(pad.id, lg.name)], mv=pad))

    def open_kept(self, place, unit, key, c):
        """The reads a pad's reading rests on, with each open instance's since the place's last reset: the pad's
        size is the gap a movement left unbooked leaves, so what decided it doesn't count stays in the read set
        after the reading (L §8.2 One read set, the `open:` row; tally 2.2.1, #220)."""
        out = None
        for u in (unit, '*'):
            st, lg, i = self.state(place, u, key)
            if lg is None or i < 0:
                continue
            for e in lg.ents[max(st.rst, 0):i + 1]:
                if e.kind == 'mark' and any(r[0] == 'open' for r in e.reg):
                    if out is None:
                        out = _coll()
                        out.merge(c)
                    if e.coll is not None:
                        out.merge(e.coll)
                    out.reg.update(e.reg)
        return c if out is None else out

    def booked_coll(self, place, unit, key):
        """The register of a place's booked balance at an instant (as a balance read gathers it, mreads.read_state)."""
        eng = self.eng
        c = eng.push()
        try:
            eng.merge_cum(self, place, unit, key)
            d = kday(key)
            for (ad, e) in self.adj_regs.get(place, ()):
                if ad <= d:
                    eng.reg(e)
        finally:
            eng.stack.pop()
        return c

    def sub(self, a, b):
        if isinstance(b, TallyError):
            return b
        if isinstance(a, Hole) or isinstance(b, Hole):
            return merge(a, b)
        return add_q(a, b, -1)

    def st_value(self, st, place, unit):
        """A state's value: the quantity, a hole with its questions, or the refusal (as a value)."""
        if st.bad is not None:
            return st.bad
        qs = set(st.hole) | set(st.perm)
        for x in st.imp:
            qs |= x[1]
        if st.val is None:
            qs.add(self.anchor_question(place))
        if qs:
            return Hole(qs)
        return st.val

    def anchor_question(self, place):
        """HOLE-ANCHOR (L §8.1): `<place> has no balance before <d>`, d the day of its first reading."""
        days = []
        for iid, p, u, r in self.eng.readings(self.tctx):
            if p == place:
                days.append(r.instant[0])
        if not days:
            base = self.base
            while base is not None and not days:
                days = [r.instant[0] for iid, p, u, r in self.eng.readings(base.tctx) if p == place]
                base = base.base
        if not days:
            # L §8.1 HOLE-ANCHOR: "with no reading at all, <place> has no opening or stated reading"
            return ('%s has no opening or stated reading' % place, place)
        return ('%s has no balance before %s' % (place, min(days)), place)

    # -- decisions (E §4.2 step 3) -------------------------------------------------------------------------------
    def due_on(self, q, d):
        """A decision's instances due on d that this walk runs: a projection from a point of the day counts "only the
        movements not yet booked there" (E §4.3 step 1), so none whose own point the walks it continues had reached."""
        return [i for i in self.decday.get((q, d), ()) if d != self.start or not {i.id, q} & self.passed]

    def dec_point(self, key, n, mid, group=None):
        """The point of the n-th decision run at a day's entry, move mid, in its group or alone: after the point this walk
        starts from, whatever the names."""
        p, t = self.point, dec_text(mid, '%06d' % n) if group is None else dec_text(group, '%06d' % n, mid)
        if p is not None and p[:3] == key[:3] and dec_head(t) <= dec_head(p[3]):
            seq = p[3].split(DSEP)[1:2] or ['-1']       # none yet: read to order the day
            t = dec_text(dec_head(p[3]), '%06d' % (int(seq[0]) + 1 + n), mid)
        return key[:3] + (t, 0)

    def run_decisions(self, mi, d, key):
        eng = self.eng
        m = self.m
        insts = self.due_on(mi.id, d)
        if not insts:
            return
        # decisions of an unordered cycle due on one day: ordered by the places their legs give that day (E §4.2
        # step 3, L §5.14.2), RUN-ORDER only between instances that read what each other changes there
        for g in getattr(m, 'order_groups', []):
            if mi.id in g:
                others = [q for q in g if q != mi.id and self.due_on(q, d)]
                if others:
                    self.run_group(sorted(g), d, key)
                    return
        if len(insts) > 1 and mi.decl.tie:
            insts = self.tie_order(mi, insts, d)
        group = []
        for n, i in enumerate(insts):
            k = self.dec_point(key, n, mi.id)
            run = self.run_one(i, k)
            group.append(run)
        if len(group) > 1 and not mi.decl.tie and mi.self_reads:
            # instances of one move that read each other's places: their order is a tie (L §5.14.2)
            for a in range(len(group)):
                for b in range(a + 1, len(group)):
                    ra, rb = group[a], group[b]
                    if (rb.live_places & ra.changed) or (ra.live_places & rb.changed):
                        err = refuse('RUN-TIE', '%s has a tie at %s that changes the result, and no ties by' % (
                            mi.id, ', '.join(r.id for r in group)))
                        k = key[:3] + (dec_text(mi.id, '999999'), 9)
                        for r in group:
                            for p in r.changed:
                                self.add(p, m.place_unit(m.things[p]) or '*', Ent(k, 'bad', err=err))
                            # tally 2.1.7 R2 (G7): the tie refuses each tied instance, so every read of it is
                            # refused (its legs, its flows), not only the balances it changes (L §8, §5.14.2)
                            r.err = err
                            r.status = 'refused'
                            for lg in r.legs:
                                self.leg_bad(r, lg, err, k)
                        return

    def refused_run(self, i, key, err):
        """A decision instance refused before it runs (RUN-ORDER): every read of it is refused too, flows of its move
        over a span that holds it included (E §4.2 step 5; L §8.4 a refusal spreads to what reads it)."""
        run = copy.copy(i)
        run._mv = None
        run.legs = []
        run.attrs = {}
        run.ran = True
        run.point = key
        run.read_places = set()
        run.live_places = set()
        run.changed = set()
        run.err = err
        run.status = 'refused'
        self.decs[i.id] = run
        return run

    def inst_places(self, i, d):
        """(the places i's legs give on d, the places it declares it reads, the decisions whose legs it reads): None
        for a set that can't be read here (a hole, a refusal), which then meets every place."""
        from .evaluate import HoleSignal
        eng = self.eng
        m = self.m
        mi = i.move
        ctx = self.tctx.but(cut=min(d, self.K), law=i.law)
        changes = set()
        try:
            for ln, _d in mi.legs:
                for e in (ln.frm, ln.to):
                    p = eng.ev(e, i.env, ctx)
                    if isinstance(p, Thing):
                        changes.add(p.name)
                    elif not isinstance(p, Hole):
                        changes = None
                        break
                if changes is None:
                    break
        except (TallyError, HoleSignal):
            changes = None
        reads = set()
        moves = set()
        for r in mi.decl.reads:
            rr = getattr(r, '_r', None)
            if rr is not None and rr[0] == 'move':
                moves.add(rr[1])
                continue
            if rr is not None and rr[0] == 'kind':
                moves |= set(q for q, x in m.moves.items() if x.decision and x.kind in m.kinds[rr[1]].subtree(m))
                continue
            if rr is not None and rr[0] == 'placesec':
                reads |= set(n for n, t in m.things.items() if getattr(getattr(t, 'place', None), 'id', None) ==
                             rr[1])
                continue
            try:
                p = eng.ev(r, i.env, ctx)
            except (TallyError, HoleSignal):
                p = None
            if isinstance(p, Thing):
                reads.add(p.name)
            else:
                reads = None
                break
        return changes, reads, moves

    def run_group(self, g, d, key):
        """The instances of an unordered cycle's decisions due on d (E §4.2 step 3): an instance whose `when` is false
        orders nothing; one that reads a place another changes that day runs after it, and one that reads another's
        legs; two that read what each other changes there are refused (`RUN-ORDER`), or, of one move, go by its
        `ties by` (`RUN-TIE` without one); the others are independent and run in the text order of their ids."""
        done = getattr(self, 'groups_done', None)
        if done is None:
            done = self.groups_done = set()
        tag = (tuple(g), d)
        if tag in done:
            return
        done.add(tag)
        eng = self.eng
        m = self.m
        insts = []
        for q in g:
            mq = m.moves[q]
            qi = self.due_on(q, d)
            if len(qi) > 1 and mq.decl.tie:
                qi = self.tie_order(mq, qi, d)
            insts.extend(qi)
        # when, read before any of them runs; a when whose reads meet what another changes isn't settled before the
        # other runs, and orders as true
        info = []
        ord_reads = []      # what each instance's places and when read here: a refusal of the order rests on it
        for i in insts:
            rc = _coll()
            rc.merge(i.coll)
            eng.stack.append(rc)
            try:
                ch, rd, mv = self.inst_places(i, d)
            finally:
                eng.stack.pop()
            wf, seen = False, set()
            mi = i.move
            if mi.decl.when is not None:
                ctx = self.tctx.but(cut=min(d, self.K), walk=self, wp=key, law=i.law)
                old = self.wp, self.reads, self.live
                self.wp = key
                self.reads = set()
                self.live = set()
                eng.stack.append(rc)
                try:
                    wf = eng.ev(mi.decl.when, i.env, ctx) is False
                    seen = set(self.live)
                except TallyError:
                    wf = False
                finally:
                    eng.stack.pop()
                    self.wp, self.reads, self.live = old
            info.append((i, ch, rd, mv, wf, seen))
            ord_reads.append(rc)
        n = len(info)
        off = []
        for x in range(n):
            ok = info[x][4]
            for y in range(n):
                if y != x and ok and (info[y][1] is None or info[x][5] & info[y][1]):
                    ok = False
            off.append(ok)

        def reads_of(x, y):
            # x reads what y changes there, or y's legs
            ix, chx, rdx, mvx, _, _ = info[x]
            iy, chy, rdy, mvy, _, _ = info[y]
            if iy.move.id in mvx:
                return True
            if rdx is None or chy is None:
                return True
            return bool(rdx & chy)
        after = {x: set() for x in range(n)}
        for x in range(n):
            for y in range(n):
                if x != y and not off[x] and not off[y] and reads_of(x, y):
                    after[x].add(y)
        # a before or after line between two members orders their instances (L §5.14.2 Cycles: "the writer states
        # before m or after m on one of them"); the component only lifts the order the reads alone don't give
        wo = getattr(m, 'written_order', ())
        for x in range(n):
            for y in range(n):
                if x != y and not off[x] and not off[y] and (info[x][0].move.id, info[y][0].move.id) in wo:
                    after[x].add(y)
                    after[y].discard(x)
        bad = {}
        for x in range(n):
            for y in sorted(after[x]):
                if x not in after[y] or y < x:
                    continue
                ix, iy = info[x][0], info[y][0]
                if ix.move.id == iy.move.id:
                    if ix.move.decl.tie:
                        # one move's instances go by its ties by
                        if insts.index(ix) < insts.index(iy):
                            after[x].discard(y)
                        else:
                            after[y].discard(x)
                        continue
                    err = refuse('RUN-TIE', '%s has a tie at %s that changes the result, and no ties by' % (
                        ix.move.id, d))
                else:
                    err = refuse('RUN-ORDER', 'decisions %s read each other on %s' % (
                        ' and '.join(sorted([ix.move.id, iy.move.id])), d))
                bad.setdefault(x, err)
                bad.setdefault(y, err)

        def rank(x):
            return (info[x][0].move.id, insts.index(info[x][0]))
        order = []
        left = set(range(n)) - set(bad)
        while left:
            ready = [x for x in sorted(left, key=rank) if not (after[x] & left)]
            if not ready:
                err = refuse('RUN-ORDER', 'decisions %s read each other on %s' % (
                    ' and '.join(sorted(set(info[y][0].move.id for y in left))), d))
                for x in left:
                    bad[x] = err
                break
            order.append(ready[0])
            left.discard(ready[0])
        seq = 0
        for x in sorted(bad, key=rank):
            # an instance the order refuses: a link to it is refused with it (moves' fulfils read; rulings 15, 16 Q1)
            self.__dict__.setdefault('order_bad', {})[info[x][0].id] = bad[x]
            k = self.dec_point(key, seq, info[x][0].move.id, g[0])
            seq += 1
            ch = info[x][1]
            # the refusal rests on what the decisions due that day read to be ordered (their days, keys, places and
            # whens): their read sets, so a pin those reads took is listed with the refused result (L §8.2 One read
            # set; tally 2.1.8 §4, #161)
            rc = _coll()
            for y in range(n):
                rc.merge(ord_reads[y])
            if ch:
                for p in sorted(ch):
                    self.add(p, m.place_unit(m.things[p]) or '*', Ent(k, 'bad', err=bad[x], coll=rc))
            else:
                self.add('*', '*', Ent(k, 'bad', err=bad[x], coll=rc))
            self.refused_run(info[x][0], k, bad[x])
        for x in order:
            k = self.dec_point(key, seq, info[x][0].move.id, g[0])
            seq += 1
            self.run_one(info[x][0], k)

    def tie_order(self, mi, insts, d):
        eng = self.eng
        scored = []
        for i in insts:
            ctx = self.tctx.but(cut=min(d, self.K), law=i.law)
            vals = [eng.ev(x, i.env, ctx) for x in mi.decl.tie]
            scored.append((vals, i))
        out = []
        for vals, i in scored:
            out.append((vals, i))

        def cmpkey(x):
            ks = []
            for v in x[0]:
                if isinstance(v, Hole):
                    raise refuse('RUN-TIE', '%s: its ties by is a hole' % mi.id)
                ks.append(nkey(v))
            return ks
        out.sort(key=cmpkey)
        for a, b in zip(out, out[1:]):
            if cmpkey(a) == cmpkey(b):
                raise refuse('RUN-TIE', '%s has a tie at %s that changes the result, and its ties by doesn\'t break '
                             'it' % (mi.id, d))
        return [i for v, i in out]

    def run_one(self, inst, key):
        """Run a decision instance at its point (E §4.2 step 3), then test the sign rule after its legs together (or
        the observations booked at its point), "that decision's legs at the place" refused (L §5.10 point 2; E §4.2
        step 5, round 18 C2-1)."""
        prev = getattr(self, 'grp_legs', None)
        self.grp_legs = None
        try:
            run = self.run_one_body(inst, key)
            grp = self.grp_legs
        finally:
            self.grp_legs = prev
        if grp:
            self.check_group(grp, key[:4] + (2,), lambda k: k[:4] == key[:4],
                             lambda place, b, legs: '%s takes %s %s' % (
                                 run.id, place, 'below 0' + (' units' if self.m.things[place].base in
                                                             self.m.kinds['holdings'].subtree(self.m) else '')
                                 if self.m.kind_sign(self.m.things[place].base) == 'min0' else 'above 0'))
        # tally 2.1: the decision's takes and arrivals at its point (E §4.2 step 3, partswalk)
        self.parts_flush(tuple(key[:4]) + (999,))
        return run

    def run_one_body(self, inst, key):
        """Run a decision instance at its point (E §4.2 step 3): its when and legs with running reads here."""
        eng = self.eng
        m = self.m
        mi = inst.move
        t = inst.day
        run = copy.copy(inst)
        run._mv = None
        run.ran = True
        run.point = key
        if not self.proj and on_course(self.tctx) and mi.id in m.random_moves:
            run.obs = eng.obs_links_for(inst.id, self.tctx)
            if run.obs:
                # its rows are booked in its place, by the name alone, so on a course it isn't read, nor drawn, unless
                # something else reads it (L §5.19, §5.16)
                for f in RUN_FIELDS:
                    run.__dict__.pop(f, None)
                held = eng.course, eng.plan_world
                run._unread = RUN_FIELDS, lambda r, _name: self.draw_run(inst, r, key, held)
                self.decs[inst.id] = run
                run.status, run.modelled = 'modelled', True
                self.modelled.append(run)
                self.book_own_obs(run, key)
                self.same_release(run, key)
                return run
        self.dec_body(inst, run, key)
        # what this decision books at its point from here is one group for the sign rule (L §5.10 point 2)
        self.grp_legs = {}
        run.obs = eng.obs_links_for(inst.id, self.tctx)
        if run.obs and (run.err is not None or run.exists is False):
            # the rows that name its tuple stand in for it by the name, booked at this point from their own fields,
            # whether or not the tuple exists or is refused here: the instance is never booked (L §5.19, E §4.2 steps
            # 1 and 3; tally 2.3.1 rulings 22, the critic's P1-C1)
            run.status = 'none' if run.exists is False else run.status
            self.book_own_obs(run, key)
            self.same_release(run, key)
            return run
        if run.err is not None:
            known = [lg for lg in run.legs if isinstance(lg.frm, Thing) or isinstance(lg.to, Thing)]
            if known:
                for lg in known:
                    self.leg_bad(run, lg, run.err, key)
            elif mi.legs:
                # a leg whose place can't be read could book anywhere: every place (L §8.4)
                self.add('*', '*', Ent(key, 'bad', err=run.err))
            self.same_release(run, key)
            return run
        if run.exists is False:
            run.status = 'none'
            self.book_own_obs(run, key)
            self.same_release(run, key)
            return run
        for lg in run.legs:
            for p in (lg.frm, lg.to):
                if isinstance(p, Thing):
                    run.changed.add(p.name)
        # a decision on a covered day before K, or one an observation the cut sees fulfils, is modelled past (E §4.2
        # step 3)
        if not self.proj and ((t < self.K and eng.touches_covered(run, self.tctx)) or run.obs):
            run.status = 'modelled'
            run.modelled = True
            self.modelled.append(run)
            self.book_own_obs(run, key)
            self.same_release(run, key)
            return run
        if isinstance(run.exists, Hole):
            run.status = 'hole'
            for lg in run.legs:
                q = set(run.exists.qs)
                if isinstance(lg.amount, Hole):
                    q |= lg.amount.qs
                for p in (lg.frm, lg.to):
                    if isinstance(p, Thing):
                        self.add(p.name, lg.unit or '*', Ent(key, 'hole', qs=frozenset(q), mv=run, coll=run.coll,
                                                             flow=Hole(q)))
            self.same_release(run, key)
            return run
        if self.m.kinds[run.kind].certainty == 'uncertain' and not run.obs:
            run.status = 'uncertain'
            self.uncertain.append(run)
            self.same_release(run, key)
            return run
        run.status = 'past' if t < self.K else 'plan'
        # an instance stated same as an observation was observed: the group is one movement (L §6.1)
        reg = (('unfulfilled', run.id),) if (t < self.K and not run.obs and not self.same_observed(run)) else ()
        for lg in run.legs:
            self.book_leg(run, lg, key, reg=reg, coll=run.coll)
        self.book_own_obs(run, key)
        self.same_release(run, key)
        return run

    def draw_run(self, inst, run, key, held):
        """Read a decision its rows stand in for, as it would have run at its point: the walk keeps every balance by its
        point, so it reads what it would have read then (E §4.2 step 3)."""
        eng = self.eng
        if ('run', id(self), inst.id) in eng.inst_active:
            raise refuse('RUN-CYCLE', '%s reads its own instances' % inst.move.id)
        prev = eng.course, eng.plan_world, eng.day_span, eng.listing, eng.__dict__.get('_body_upto'), eng.deciding, \
            getattr(self, 'cur_dec', None), self.decs[inst.id]
        (eng.course, eng.plan_world), eng.day_span, eng.listing, eng._body_upto = held, None, None, None
        eng.deciding = set()
        eng.inst_active.add(('run', id(self), inst.id))
        new = copy.copy(inst)
        new.ran, new.point = True, key
        try:
            self.dec_body(inst, new, key)
        finally:
            eng.inst_active.discard(('run', id(self), inst.id))
            (eng.course, eng.plan_world, eng.day_span, eng.listing, eng._body_upto, eng.deciding, self.cur_dec,
             self.decs[inst.id]) = prev
        for lg in new.legs if new.err is None else ():
            new.changed |= set(p.name for p in (lg.frm, lg.to) if isinstance(p, Thing))
        del run._unread
        for f in RUN_FIELDS:
            if f in new.__dict__:
                run.__dict__[f] = new.__dict__[f]
        if run.exists is False:
            run.status = 'none'

    def dec_body(self, inst, run, key):
        """What a decision's instance gives at its point: its when and legs with running reads there."""
        eng, m, mi, t = self.eng, self.m, inst.move, inst.day
        run.legs = []
        run.attrs = {}
        run.read_places = set()
        run.live_places = set()
        run.changed = set()
        run.coll = _coll()
        run.coll.merge(inst.coll)
        # a chain of projections that comes back to a decision still being evaluated at the same cut and pins (L §5.14.1,
        # E §4.3 Nesting is finite)
        open_ = (inst.id,) + eng.wkey(self.tctx)[:2]
        back = open_ in eng.deciding
        self.decs[inst.id] = run
        self.cur_dec = mi.id
        ctx = self.tctx.but(cut=min(t, self.K), walk=self, wp=key)
        if back:
            eng.met.add(open_)
        eng.deciding.add(open_)
        sees, eng.sees = eng.sees, (self, key)
        old = self.wp, self.reads, getattr(self, 'less_obs', None), self.live
        self.wp = key
        self.reads = run.read_places
        self.live = run.live_places
        # its own observations booked before its day (step 1), which its computation doesn't see (E §4.2 step 3)
        # with the ends each booked (an end another version's row books, as a row stated same, isn't its own; L §5.19)
        self.less_obs = self.own_obs(inst.id, t)
        eng.stack.append(run.coll)
        # its reads are traced where the walk is built; their span is kept, so a decision's flows lists only the runs
        # it counts (L §8.2 One read set; tally 2.3.1 R2, P18)
        tpar = eng.trace_stack[-1] if eng.trace_stack else None
        t0 = len(tpar.children) if tpar is not None else 0
        try:
            try:
                if inst.err is not None:
                    # refused before its point (its key's `where`): nothing of its body is read but its places
                    raise inst.err
                if back:
                    # this movement alone is refused, so its places are, and no other place of the walk (tally 2.3.2,
                    # ruling 64)
                    raise refuse('RUN-CYCLE', '%s reads itself through a projection' % inst.id)
                ex = inst.exists
                if any(at_point(k) for k in inst.keys):
                    ex = eng.tuple_at(inst, self, key)
                    if isinstance(ex, TallyError):
                        raise ex
                b = eng.inst_body(mi, inst.env, run, ctx.but(law=inst.law), ex)
                run.exists, run.legs, run.attrs, run.forp, run.fulfils = b
            except TallyError as e:
                if load_now(e):
                    raise
                run.err = e
                if not run.legs and mi.legs:
                    # tally 2.1.7 R2 (#104): a refused instance's day and legs' places are still read, at its point
                    # (L §8.4), so the refusal reaches the places its legs give
                    run.legs = eng.refused_places(mi, inst.env, run, ctx)
        finally:
            # the trace children this run added, so a flows that doesn't count it can drop them (mreads.flows_move)
            run.tspan = (tpar, [id(c) for c in tpar.children[t0:]]) if tpar is not None else None
            eng.stack.pop()
            if not back:
                eng.deciding.discard(open_)
                eng.met.discard(open_)
            eng.sees = sees
            self.wp, self.reads, self.less_obs, self.live = old

    def book_own_obs(self, run, key):
        if self.proj:
            return
        for o in run.obs:
            for lg in o.legs:
                if isinstance(lg.day, datetime.date) and lg.day == run.day and lg.day < self.K:
                    self.book_obs_now(o, lg, key[:4] + (key[4] + 1,))

    # -- the close (E §4.2 steps 4-5) ----------------------------------------------------------------------------
    def close_day(self, d):
        m = self.m
        key = (d.toordinal(), 5, 0, '', 0)
        for u in sorted(self.cons, key=str):
            if self.cons[u] != 0:
                raise refuse('ENGINE-INVARIANT', 'conservation: the legs booked on %s in %s sum to %s, not 0 (E §9 '
                                                 'invariant 1)' % (d, u, fmt(qty(self.cons[u], u))))
        self.cons = {}
        self.inv2_check(d)
        acc = m.kinds['accounts'].subtree(m) | m.kinds['cash'].subtree(m)
        for place in sorted(self.touched):
            th = m.things.get(place)
            if th is None:
                continue
            units = [u for (p, u) in self.logs if p == place and u != '*']
            if th.base in acc and not self.proj:
                for u in units:
                    st = self.pstate(place, u, key, raw=True)
                    if st.val is None or st.hole or st.perm or st.imp or st.bad:
                        continue
                    neg = st.val.q < 0
                    if neg and not self.neg.get((place, u)):
                        self.warnings.append(('WARN-NEGATIVE', '%s is below zero from %s' % (place, d)))
                    self.neg[(place, u)] = neg
        # a place whose lifespan ends today ends empty (RUN-LIFESPAN)
        for place, th in self.ending(d):
            # a place stated same that one side ends today and the other doesn't (L §6.1): the refusal depends on the
            # place being alive tomorrow, a HOLE-SAME hole
            nxt = self.alive_day(th, next_day(d)) if getattr(th, 'same_others', None) else False
            for (p, u) in list(self.logs):
                if p != place or u == '*':
                    continue
                st = self.pstate(place, u, key, raw=True)
                if st.val is not None and st.val.q != 0 and not st.bad:
                    if (st.hole or st.perm) and not isinstance(nxt, Hole):
                        # the check isn't made on a hole balance: the balance's own hole stands (L §8, what an
                        # operation decides; tally 2.3.1 R1, #248 face (b))
                        qs = frozenset(st.hole) | frozenset(st.perm)
                        self.add(place, u, Ent(key, 'hole', qs=qs, flow=Hole(qs)))
                        continue
                    if isinstance(nxt, Hole):
                        self.add(place, u, Ent(key, 'hole', qs=frozenset(nxt.qs), flow=nxt))
                    else:
                        self.add(place, u, Ent(key, 'bad', err=refuse('RUN-LIFESPAN', '%s ends on %s holding %s' % (
                            place, d, fmt(st.val)))))

    def ending(self, d):
        m = self.m
        out = getattr(self, '_ending', None)
        if out is None:
            out = {}
            for name, th in m.things.items():
                if th.base is None or not m.is_place_thing(th):
                    continue
                try:
                    sps = [m.lifespan(th, self.K)]
                except SameDiffers:
                    # each side's end (L §6.1)
                    sps = self.side_spans(th)
                for end in sorted(set(sp.end for sp in sps if sp is not None and sp.end is not None)):
                    out.setdefault(end - ONE_DAY, []).append((name, th))
            self._ending = out
        return out.get(d, [])


def gtext(gap):
    if isinstance(gap, TallyError):
        return 'refused: %s %s' % (gap.code, gap.msg)
    if isinstance(gap, Hole):
        return fmt_hole(gap)
    return fmt(gap)


# -- engine side: timelines and walks ---------------------------------------------------------------------------------

def m_main_walk(self, ctx, day=None):
    """The main walk of a context's timeline, from S to E (E §3.3, §4.2); on a course, as far as `day`, the last day
    its reader reads (L §5.16)."""
    if on_course(ctx):
        return self.course_walk(ctx, day)
    tctx = self.tctx(ctx)
    wk = ('walk',) + self.wkey(tctx)
    w = self.walks.get(wk)
    if w is not None:
        if getattr(w, 'failed', None) is not None:
            raise w.failed
        if not w.running and w.done < w.end:
            w.running = True
            try:
                w.run_to(w.end)
            except TallyError as e:
                w.failed = e
                raise
            finally:
                w.running = False
        return w
    m = self.m
    w = Walk(self, tctx, m.S, m.E)
    self.walks[wk] = w
    c = _coll()
    self.stack.append(c)
    w.running = True
    # the main walk is no projection: what is open where it is first read isn't open for it (E §4.3 Nesting is finite)
    deciding, self.deciding = self.deciding, set()
    upto, self._body_upto = getattr(self, '_body_upto', None), None
    try:
        w.prepare()
        w.run_to(m.E)
    except TallyError as e:
        # a refusal the walk needs refuses every read of it (L §8.4), not a walk cut short
        w.failed = e
        raise
    finally:
        self.deciding, self._body_upto = deciding, upto
        w.running = False
        self.stack.pop()
    for x in w.warnings:
        if x not in self.walk_warnings:
            self.walk_warnings.append(x)
    w.sig = w.signature()
    if tctx.world is not None:
        self.inv3(w, tctx)
    return w


def m_inv3(self, w, tctx):
    """E §9 invariant 3: a scenario changes nothing before its from that it doesn't list.  Every balance at the end of
    the day before D equals the base run's, unless a decision ran before D (the ones whose projection read a scenario
    row, which the engine lists; this interpreter doesn't tell them apart and checks nothing then)."""
    m = self.m
    sc = tctx.world
    D = m.scen_from.get(sc)
    if D is None or D <= m.S:
        return
    base = m.scenario_over.get(sc)
    last = min(D - ONE_DAY, m.E)
    from .model import set_world
    old = set_world(self.world_chain(base))
    try:
        # mreads.m_prefix_walk: the base walked only through the day before D, all invariant 3 reads (T's SR-14)
        bw = self.prefix_walk(tctx.but(world=base), last)
    except TallyError:
        return
    finally:
        set_world(old)
    if getattr(bw, 'failed', None) is not None:
        # the prefix walk was refused: nothing to list or check
        return
    key = K_end(last)
    # L §8.2 before from: (tally 2.1.7 R7, #121; P46): a movement of the base booked before from that this branch
    # doesn't book is listed, removed by the branch, under each read of the places it touched from its day on
    mine = set(getattr(e.mv, 'id', None) for lg in w.logs.values() for e in lg.ents
               if e.mv is not None and kday(e.key) < D)
    for (place, unit), lg in sorted(bw.logs.items(), key=repr):
        for e in lg.ents:
            mid = getattr(e.mv, 'id', None)
            if e.mv is None or mid is None or not kday(e.key) < D or mid in mine:
                continue
            ent = (kday(e.key), ('before from', '%s on %s removed by %s' % (mid, kday(e.key), sc)))
            if ent not in w.adj_regs.get(place, ()):
                w.adj_regs.setdefault(place, []).append(ent)
            w.__dict__.setdefault('before_places', set()).add(place)
    if any(getattr(r, 'point', None) is not None and kday(r.point) < D for r in w.decs.values()):
        # a decision ran before D: the ones whose projection read a scenario row are listed (above); this
        # interpreter checks no balance then
        return
    for (place, unit) in sorted(set(w.logs) | set(bw.logs), key=repr):
        if place == '*' or unit == '*':
            continue
        sa = w.pstate(place, unit, key, raw=True)
        sb = bw.pstate(place, unit, key, raw=True)
        a, b = sa.val, sb.val
        if place not in m.things or not (isinstance(a, Num) and isinstance(b, Num)) or a.q == b.q:
            continue
        if place in getattr(w, 'before_places', ()):
            # a listed movement before from changed it (L §8.2 before from:)
            continue
        if any((x.hole or x.perm or x.imp or x.bad) for x in (sa, sb)):
            continue
        # an instance of a scenario's move whose day, a window's first day, or a leg's own day falls before from
        # is left out (L §6.4), so nothing of the scenario books before from
        raise refuse('ENGINE-INVARIANT', 'scenario %s: %s holds %s at the end of %s, the base %s (E §9 invariant 3)' % (
            sc, place, fmt(a), last, fmt(b)))


def m_proj_walk(self, ctx, t, leftout, clauses, place=None):
    """The walk of a projection from day t (E §4.3): from the main walk's state at the start of t, or at the reading
    decision's point on t; every movement as known on t, those that depend on the holder left out. One a decision reads
    runs the decisions its place rests on alone: another could change nothing there, and would forecast in its turn
    (tally 2.3.2, ruling 64)."""
    from .check3 import feeding
    K0 = ctx.walk.K if ctx.walk is not None else ctx.cut
    c = min(t, K0)
    base = ctx.walk
    if base is not None and base.proj and ctx.wp is None:
        base = None
    point = None
    if base is not None and ctx.wp is not None and kday(ctx.wp) == t:
        point = ctx.wp
    elif base is not None and ctx.wp is not None:
        if t > kday(ctx.wp):
            raise refuse('RUN-FUTURE', 'a decision on %s reads a projection from %s, after its day' % (kday(ctx.wp), t))
        while base.proj and base.base is not None and K_start(t) < base.point:
            # a projection from before the point where the one it is read in starts: that walk "continues the walk it
            # starts from", and what precedes its start is that walk's (E §4.3 step 1; tally 2.2.1, #206), on its first
            # day too, or what that day had booked by then is counted twice (tally 2.3.2, ruling 64)
            base = base.base
        point = K_start(t)
    else:
        base = self.main_walk(ctx.but(cut=K0), t)
        point = K_start(t)
    if t < self.m.S:
        # L §5.14.1 (round 12): "a t before S is a hole, HOLE-PRERUN: nothing before S is walked"
        from .evaluate import HoleSignal
        raise HoleSignal(Hole([('before the run\'s start', 'from %s' % t)]))
    rnd, unc = clauses
    if rnd and rnd[0] == 'proj':
        # a projection inside a projection's walk: the outer read's clause still holds (L §5.18 "every projection
        # the line reaches")
        rnd = (rnd[1], rnd[2]) if rnd[1] is not None else None
    # the projection's start rides with its clause: facts after t read at the clause (L §5.16); a decision's
    # projection carries the decision's day, since "An ask line's own projection is no decision" (L §5.16)
    dec = kday(ctx.wp) if (ctx.walk is not None and ctx.wp is not None) else None
    # with how deep the pins it is run under go: those are supposed outside it (L §5.16 Pins)
    prnd = ('proj', rnd[0] if rnd else None, rnd[1] if rnd else None, t, None if dec is None else ctx.decision())
    tctx = self.tctx(ctx).but(cut=c, rnd=prnd)
    only = feeding(self.m, place) if place is not None and ctx.walk is not None and ctx.wp is not None else None
    wk = ('proj', id(base), point, c, leftout, rnd, unc, only) + self.wkey(tctx)
    w = self.walks.get(wk)
    if w is not None and not w.busy and not w.met <= self.deciding:
        # walked inside a decision that has ended since, which it came back to: walked anew for this reader, and the
        # old one stays under a key of its own, since cells are keyed by their walk (tally 2.3.2, ruling 64)
        self.walks[('left', id(w)) + wk] = w
        w = None
    if w is not None:
        self.met |= w.met
    if w is not None and getattr(w, 'failed', None) is not None and getattr(w, 'failed_day', None) is None:
        # its plan pass failed: every read of it is refused; a failure on a day refuses only the reads from that day
        # (Walk.run_to)
        raise w.failed
    if w is None:
        w = Walk(self, tctx, t, self.m.E, base=base, point=point, leftout=leftout, proj=True, unc=unc)
        w.only = only
        self.walks[wk] = w
        cc = _coll()
        self.stack.append(cc)
        upto, self._body_upto = getattr(self, '_body_upto', None), None
        try:
            with w.meeting():
                w.prepare()
            if point is not None and point[1] >= 1:
                # read at a point of the walk: what that day has booked so far is in the start; only what follows
                # it counts (L §5.14.1)
                w.passed = set(r.id for x, cut in w.chain() if cut is not None for r in x.decs.values()
                               if r.point is not None and kday(r.point) == t and r.point[:4] <= cut[:4])
                for x, cut in w.chain():
                    if x.point is not None and kday(x.point) == t and DSEP not in str(x.point[3]):
                        w.passed |= x.leftout       # read to order the day, before any of it has run
                acts = w.sched.get(t.toordinal(), [])
                w.due.pop(t.toordinal(), None)
                w.sched[t.toordinal()] = [a for a in acts if _act_after(a[0], point, self.m) and a[1] in ('decday',)]
        except TallyError as e:
            w.failed = e
            raise
        finally:
            self.stack.pop()
            self._body_upto = upto
    return w


def _act_after(k, point, m):
    """Whether a day's decision act, keyed (day, 3, stratum, move id, 0), runs after a walk point: by (day, step,
    stratum), then by move id (E §4.1), the point's own move id taken apart from its instance number (dec_head).
    tally 2.1.2 (issue #32): the two were compared as one text, so `sw_b`, whose `_` sorts before `|`, counted as
    booked at sw's point and a projection read there left its act out (L §5.14.1: "counts only the movements not yet
    booked")."""
    head = dec_head(point[3]) if isinstance(point[3], str) else point[3]
    if k[:3] == tuple(point[:3]) and isinstance(point[3], str) and any(
            k[3] in g and dec_move(point[3]) in g for g in getattr(m, 'order_groups', [])):
        return True     # of one unordered cycle, whose order the day gives: what has run is `passed`
    return (k[:3], k[3]) > (tuple(point[:3]), head)


from . import partswalk as _partswalk  # noqa: E402
