"""Writer 3's plan pass (E §4.1, §5; L §5.14, §5.14.3, §5.19): move instances, their booking cuts and statuses,
observations and their links, balance readings, coverage, adjustments and their settlements.

Every movement of a timeline is one of the records below; the walk (walk.py) books them.  A timeline is keyed by
the context's cut, pins, axes, wording, path, world and random clause (E §3.3); its instances are
memoised per key in the engine's run cache.

Installed as Engine methods (`m_<name>` -> `<name>`), as eval2 is.
"""
import datetime
import functools

from .dates import Period, ONE_DAY, END, past_days
from .errors import TallyError, Refusal, LoadError, Unspecified, NotYet, load_now, RandomLine, at_run
from .model import visible, PlaceThing, _kv, key_text, in_world, _WSET, same_seen, same_key
from .courses import on_course
from .values import Num, Money, Hole, Thing, Mv, Iv, Rec, Text, NONE, NEVER, CURRENCIES, fmt, vkey

# the stratum a pad takes in the movement order: above every decision's, as observations and adjustments take -1,
# below every plan's 0 (E §4.1, tally 2.1.2; tally 2.1.1 wrote 9, which only text compare put after stratum 10)
PADS_STRATUM = 1 << 62


# what a plan is evaluated under: no leg is refused yet (E §4.1), whatever walks exist
AS_PLANNED = (None, None)


def as_planned(fn):
    """A method whose results are kept for the whole timeline: read as planned, whichever reader asks first."""
    @functools.wraps(fn)
    def run(self, *a, **kw):
        from .mreads import world_of
        prev = self.sees, self.plan_world
        self.sees, self.plan_world = AS_PLANNED, world_of(next(x for x in a if hasattr(x, 'wording')))
        try:
            return fn(self, *a, **kw)
        finally:
            self.sees, self.plan_world = prev
    return run


def install(E):
    orig = E.__init__

    def init(self, m):
        orig(self, m)
        self.run_cache = {}
        self.inst_active = set()
        self.walks = {}
        self.walk_warnings = []
        self.deciding = set()       # the decisions being evaluated (Walk.run_one_body)
        self.met = set()            # those of them that a chain of projections came back to (Walk.meeting)
        self.sees = None            # whose refused legs this evaluation sees (mreads.m_refusals_seen)
        self.plan_world = None      # as planned: the world whose movements are planned (mreads.m_keep_legs)
    E.__init__ = init
    for name, fn in list(globals().items()):
        if name.startswith('m_'):
            setattr(E, name[2:], fn)


def refuse(code, msg):
    # L §8.4 R-load (R5): a check met at run is RUN-* in load's words, as in evaluate, mreads and resid (SR-B1)
    return at_run(code, msg)


def merge(*vals):
    qs = set()
    for v in vals:
        if isinstance(v, Hole):
            qs |= v.qs
    return Hole(qs)


def _coll():
    from .evaluate import Coll
    return Coll()


# -- records ---------------------------------------------------------------------------------------------------

class Leg:
    __slots__ = ('name', 'frm', 'to', 'amount', 'unit', 'day', 'src', 'coll')

    def __init__(self, name, frm, to, amount, unit, day, src=None):
        self.coll = None      # what reading its amount read, where known: a read of that fact alone (P43 S3)
        self.src = src        # (amount expression, env, context) of a hole amount: a partial ask line reads it again
        #                       for the holes it is linear in (L §5.18 Partial answers; mreads.m_partial_bal)
        self.name = name
        self.frm = frm        # Thing, or a Hole (a place nobody has told us, L §5.14)
        self.to = to
        self.amount = amount  # Num >= 0, a Hole, or a TallyError (a refused amount)
        self.unit = unit      # the unit's name, or None
        self.day = day        # date, Iv or Hole

    def rec(self):
        return Rec([('from', self.frm), ('to', self.to), ('amount', self.amount), ('day', self.day)])


class Movement:
    """What every movement shares (E §1): id, kind, day, legs, for, attributes, fulfils, status."""
    decision = False
    settles = None
    modelled = False
    unread = by_row = False

    def mv(self):
        if self._mv is None:
            self._mv = Mv(self.id, self)
        return self._mv


# an instance's fields, by what reads them: its day, and all the rest of its move
DAY_FIELDS = frozenset(('law', 'day', 'day_coll'))
BODY_FIELDS = frozenset(('exists', 'legs', 'attrs', 'forp', 'fulfils', 'err', 'cut', 'coll', 'attr_legs', 'answered',
                         'when_coll'))


class Inst(Movement):
    """A move instance at one timeline (E §4.1). On a course it may be unread: a field it lacks is read, and the draws
    behind it made, when something asks for it (`_unread`: those fields, and what reads one; L §5.16)."""

    def __getattr__(self, name):
        u = self.__dict__.get('_unread')
        if u is None or name not in u[0]:
            raise AttributeError(name)
        u[1](self, name)
        if name not in self.__dict__:
            raise AttributeError(name)
        return self.__dict__[name]

    @property
    def unread(self):
        return '_unread' in self.__dict__

    @property
    def by_row(self):
        """Whether an observed row stands in for it and nothing has read it (L §5.19)."""
        return self.unread and 'day' not in self.__dict__

    def __init__(self, mi, keys, env):
        self.move = mi
        self.keys = keys
        self.env = env
        self.id = '%s[%s]' % (mi.id, ', '.join(key_text(k) for k in keys)) if keys else mi.id
        self.kind = mi.kind
        self.day = None
        self.law = None
        self.cut = None
        self.forp = None
        self.exists = True
        self.legs = []
        self.attrs = {}
        self.fulfils = None
        self.err = None
        self.coll = None
        self.status = None
        self.obs = []
        self.adjs = []
        self.decision = mi.decision
        self.order = None
        self.ran = False
        self.modelled = False
        self.point = None
        self._mv = None
        self.day_coll = None
        self.key_legs = None        # the legs its keys' where read (Walk.reread)
        self.attr_legs = {}         # attribute -> the legs it read as planned (Walk.attr)

    def __repr__(self):
        return 'Inst(%s)' % self.id


def _obs_attr(v, o):
    """An observed row's attribute as a value: a hole names the row (L §3.1, §5.19); a ref to a movement (a key of an
    event kind, L §3.1, §5.7) is that movement, its record found at the reader's cut (mreads.mv_record). Writer 11."""
    if isinstance(v, tuple) and v:
        if v[0] == 'hole':
            return Hole([(v[1], o.sid)])
        if v[0] == 'mvref':
            return Mv(v[1])
    return field_holes(v, o.sid, by_field=False) if isinstance(v, Rec) else v


class ObsMv(Movement):
    """An observation the cut sees (L §5.19)."""

    def __init__(self, o, legs):
        self.row = o
        self.id = o.sid
        self.kind = o.kind
        self.day = o.day
        self.legs = legs
        # a field that is a hole is read as that hole, naming the row; a ref as its movement (writer 11)
        self.attrs = {a: _obs_attr(v, o) for a, v in o.attrs.items()} if o.attrs else o.attrs
        self.fulfils = o.fulfils
        self.forp = None
        self.err = None
        self.status = 'observed'
        self.coll = None
        self.target = None
        self.exists = True
        self.order = (o.day, -1, o.inf.id, o.key)
        self._mv = None

    # its link's verdict (the instance it fulfils, or the refusal of its record) is judged when first read, the
    # target's links on their own (moves.obs_links_for; L §5.19)
    @property
    def target(self):
        self._judge_link()
        return self.__dict__.get('_target')

    @target.setter
    def target(self, v):
        self.__dict__['_target'] = v

    @property
    def err(self):
        self._judge_link()
        return self.__dict__.get('_err')

    @err.setter
    def err(self, v):
        self.__dict__['_err'] = v

    def _judge_link(self):
        j = self.__dict__.get('_judge')
        if j is None:
            return
        self.__dict__['_judge'] = None
        eng, tid, ctx = j
        try:
            if tid is None:
                eng.judge_adj_link(self, ctx)
            else:
                eng.obs_links_for(tid, ctx)
        except TallyError as e:
            if isinstance(e, LoadError) or load_now(e):
                raise
            self.__dict__['_judge'] = j


class AdjMv(Movement):
    """An adjustment (E §5 step 4): moves nothing."""

    def __init__(self, inst, leg, delta, day, vids):
        self.inst = inst
        self.leg = leg
        self.delta = delta
        self.day = day
        self.vids = vids
        # L §5.14.3 (round 12b): "Its name is adjustments[m[keys].leg, V], the adjusted leg and the version"
        # a step of several versions makes one adjustment, which each of them names, printed under the first in
        # ASCII order (E §5 step 4)
        self.id = 'adjustments[%s.%s, %s]' % (inst.id, leg.name, sorted(vids)[0] if vids else '')
        self.measured = ()     # the states it is measured between that read a leg: (cut, None the booking's; the legs)
        self.made = False      # this step made the instance exist (E §5 step 1: its places are this version's)
        self.kind = 'adjustments'
        self.legs = []
        self.fulfils = None
        self.forp = None
        self.status = 'adjustment'
        self.settled = []
        self.waived = False
        self.err = None
        self.exists = True
        self.coll = None
        self.order = (day, -1, inst.move.id, inst.id, leg.name)
        self._mv = None
        self.attrs = {'adjusts': inst.mv(), 'change': delta}

    def remainder(self):
        """δ less the settlements; None once waived (E §5 step 5). A refused adjustment refuses (tally 2.1.2, #34)."""
        if self.err is not None:
            raise self.err
        if self.waived:
            return None
        r = self.delta
        for s, sign, amt in self.settled:
            if isinstance(amt, Hole) or isinstance(r, Hole):
                r = merge(r, amt)
                continue
            if isinstance(amt, TallyError):
                raise amt
            r = Num(r.q - sign * amt.q, r.u, money=r.money)
        return r


class PadMv(Movement):
    """A pad (E §6.1): takes up a statement's gap."""

    def __init__(self, vid, place, itext, amount, frm, to, day, unit):
        self.id = 'pads:%s:%s@%s' % (vid, place, itext)
        self.kind = 'pads'
        self.day = day
        self.legs = [Leg('cash', frm, to, amount, unit, day)]
        self.attrs = {}
        self.fulfils = None
        self.forp = None
        self.status = 'pad'
        self.err = None
        self.exists = True
        self.coll = None
        # E §4.1 (tally 2.1.2, issue #39): a day's pads come after its plans and decisions, whatever the strata
        self.order = (day, PADS_STRATUM, 'pads', self.id)
        self._mv = None


# -- small helpers -----------------------------------------------------------------------------------------------

def unit_of_value(v):
    if isinstance(v, Num) and v.u and len(v.u) == 1 and v.u[0][1] == 1:
        return v.u[0][0]
    return None


def qty(q, u):
    if u in CURRENCIES:
        return Money(q, u)
    return Num(q, ((u, 1),))


def day_lo(d):
    return d if isinstance(d, datetime.date) else None


def day_hi(d):
    return d if isinstance(d, datetime.date) else None


def m_wkey(self, ctx):
    """The key of the timeline a context reads (E §3.3): its cut, pins, axes, wording, path, world and random
    clause.  `with uncertain` doesn't change the timeline: no decision sees it (L §5.14)."""
    return (ctx.cut, ctx.pins, ctx.axes, ctx.wording, ctx.path, ctx.world, ctx.rnd)


def m_tctx(self, ctx):
    return ctx.but(law=None, partial=False, walk=None, wp=None, dday=None, unc=False)


def m_kind_certainty(self, kid):
    m = self.m
    x = m.kinds[kid]
    while x.certainty is None and x.parent is not None:
        x = m.kinds[x.parent]
    return x.certainty


def m_key_sort(self, k, b):
    m = self.m
    d = getattr(b, 'mdom', None) or b.dom
    try:
        if d[0] == 'index':
            return (0, m.indexes[d[1]].pos(k) or 0, '')
        if d[0] == 'kind' and isinstance(k, Thing) and k.name in m.things:
            st = m.kind_order_key(m.things[k.name], d[1], self.ask_K)
            return (0, 0, st[0])
        if isinstance(k, Mv) and k.src is not None:
            o = getattr(k.src, 'order', None)
            dd = o[0] if o else None
            return (0, 0, '%s %s' % (dd.isoformat() if isinstance(dd, datetime.date) else '', k.id))
    except Exception:
        pass
    return (1, 0, key_text(k))


def m_inst_order(self, inst):
    # a hole day sorts after every day, 9999-12-31 included (E §4.1). tally 2.1.6 (issue #48): refcore 2.1.5 wrote it
    # as date.max, so it tied with a movement dated 9999-12-31
    d = day_lo(inst.day) or END
    ks = tuple(self.key_sort(k, b) for k, b in zip(inst.keys, inst.move.binds))
    return (d, inst.move.stratum, inst.move.id, ks)


def order_key(o):
    """The movement order (E §4.1) as a typed sort key, for the movements of a binding (L §2.5) and the residual
    ledger's last ties (E §6.3): days as dates, strata and key positions as numbers, ids and stable ids by code point;
    no order (a balance line) first. tally 2.1.2 (issues #33, #39): tally 2.1.1 compared the order's text, so a
    stratum or a key position of 10 sorted before 2."""
    if o is None:
        return (0,)
    if o is END:
        return (1, datetime.date.max, 1)
    if isinstance(o, datetime.date):
        return (1, o)
    if isinstance(o, int) and not isinstance(o, bool):
        return (2, o)
    if isinstance(o, str):
        return (3, o)
    if isinstance(o, tuple):
        return (4, tuple(order_key(x) for x in o))
    return (3, str(o))


# -- worlds, coverage, observations, readings (L §5.19, §6.4) ----------------------------------------------------------

def m_world_ok(self, version, ctx):
    """A scenario's version is seen in that scenario and those over it (L §6.4)."""
    return in_world(version)


def item_in_world(item):
    """An item declared in a scenario file exists only in that scenario and those over it (L §6.4)."""
    decl = getattr(item, 'decl', None)
    sc = getattr(decl, '_scen', None) if decl is not None else None
    return sc is None or sc in _WSET[0]


@as_planned
def m_coverage(self, ctx):
    """Place name -> [(span, version)] of the versions the cut sees that cover it (L §5.19)."""
    key = ('cov', self.wkey(ctx))
    hit = self.run_cache.get(key)
    if hit is not None:
        return hit
    out = {}
    for vid in sorted(self.m.versions):
        v = self.m.versions[vid]
        if not getattr(v, 'covers', None):
            continue
        if not self.world_ok(v, ctx):
            continue
        if not visible(v.known, ctx.cut):
            continue
        for th, sp in v.covers:
            span = sp if sp is not None else v.span_at(ctx.cut)
            if span is None:
                continue
            out.setdefault(th.name, []).append((span, v))
    self.run_cache[key] = out
    return out


def m_covering(self, place, day, ctx):
    return [v for span, v in self.coverage(ctx).get(place, ()) if span.contains(day)]


def m_covered_on(self, place, day, ctx):
    return bool(self.covering(place, day, ctx))


@as_planned
def m_observations(self, ctx):
    from .loader import row_layer
    """The observations the cut sees (L §5.19): each row id's latest restatement; `none` removes it."""
    key = ('obs', self.wkey(ctx))
    hit = self.run_cache.get(key)
    if hit is not None:
        return hit
    m = self.m
    out = []
    for qid in sorted(m.inputs):
        inf = m.inputs[qid]
        if not inf.observed:
            continue
        by = {}
        for o in getattr(inf, 'obs', []):
            if not self.world_ok(o.version, ctx):
                continue
            if not visible(o.known, ctx.cut):
                continue
            # the latest restatement; a scenario's stands above its base's whatever their known dates (L §4.6 step 2)
            cur = by.get(o.key)
            if cur is None or (row_layer(m, o), o.known) > (row_layer(m, cur), cur.known):
                by[o.key] = o
        for k in sorted(by):
            o = by[k]
            if o.removed:
                continue
            legs = [Leg(n, f, t, a, u, o.day) for n, f, t, a, u in o.legs]
            ob = ObsMv(o, legs)
            ob.coll = _coll()
            ob.coll.rows[o.sid] = o
            if ob.fulfils is not None and ob.fulfils[0] == 'inst':
                # its link is judged when its target or its record's refusal is first read (obs_links_for)
                _, mid, kv = ob.fulfils
                ob.__dict__['_judge'] = (self, '%s[%s]' % (mid, ', '.join(key_text(k) for k in kv)) if kv else mid,
                                         ctx)
            elif ob.fulfils is not None and ob.fulfils[0] == 'adj' and on_course(ctx):
                ob.__dict__['_judge'] = (self, None, ctx)       # it reads the change it names (judge_adj_link)
            out.append(ob)
    out.sort(key=lambda x: (x.day, x.id))
    self.run_cache[key] = out
    return out


def instant_text(r):
    ins = r.instant
    if ins[1] is None:
        # a reading at a bare day, `at D` (L §4.6 Readings): its instant is the day (L §2.5; tally 2.1.7 B6, R9, T's
        # SR-12); 2.1.7's first refcore printed `None` after it
        return ins[0].isoformat()
    return '%s %s' % (ins[0].isoformat(), ins[1])


@as_planned
def m_readings(self, ctx):
    """The balance readings the cut sees: (input id, place, unit, row), each restated reading replaced (L §5.19,
    §4.6)."""
    from .loader import row_layer
    key = ('rd', self.wkey(ctx))
    hit = self.run_cache.get(key)
    if hit is not None:
        return hit
    m = self.m
    keep = {}
    for iid in ('opening', 'stated'):
        for r in m.inputs[iid].rows:
            if not self.world_ok(r.version, ctx):
                continue
            if not visible(r.known, ctx.cut):
                continue
            place = r.pattern[0][1].name
            u = unit_of_value(r.val) if isinstance(r.val, Num) else m.place_unit(m.things[place])
            k = (iid, place, instant_text(r), u, row_owner(m, r))
            cur = keep.get(k)
            # L §4.6 steps 2 and 3 (tally 2.1.7 R4, #137): a scenario's reading stands above its base's whatever
            # their known dates; inside one layer the latest known restates
            if cur is None or (row_layer(m, r), r.known) > (row_layer(m, cur), cur.known):
                keep[k] = r
    # a place stated same in a joint model: its readings from the members are read together, a joint model's own
    # row settles them, and two that disagree are a hole naming both rows (L §6.1, HOLE-SAME)
    byk = {}
    for (iid, place, it, u, o), r in keep.items():
        byk.setdefault((iid, place, it, u), []).append((o, r))
    res = []
    for (iid, place, it, u), ors in sorted(byk.items(), key=lambda x: (x[0][1], x[0][2], x[0][0], str(x[0][3]))):
        if len(ors) == 1:
            res.append((iid, place, u, ors[0][1]))
            continue
        own = [r for o, r in ors if o == '']
        if own:
            res.append((iid, place, u, own[0]))
            continue
        ors.sort(key=lambda x: x[0])
        r0 = ors[0][1]
        if all(vkey(r.val) == vkey(r0.val) for o, r in ors):
            res.append((iid, place, u, r0))
            continue
        res.append((iid, place, u, same_hole_row(m, iid, place, it, [r for o, r in ors])))
    self.run_cache[key] = res
    return res


def row_owner(m, r):
    """The member a row comes from in a joint model ('' for the joint model's own, or any row elsewhere)."""
    if getattr(m, 'joint', None) is None or r.version is None:
        return ''
    from .joint import owner_of
    return owner_of(r.version.id)


def same_hole_row(m, iid, place, it, rows):
    """A reading standing for two rows of one place, stated same, that disagree: its value is the hole of L §8.1's
    HOLE-SAME, `<p> and <q> are one, but <x> differs on <d>: <a> (<row>) and <b> (<row>)`."""
    import copy
    from .joint import shown
    J = m.joint
    names = sorted((shown(n) for (o, n, out) in J.groups.get(place, ())), key=str) or [shown(place)] * 2
    rows = sorted(rows, key=lambda r: id_order(m, r.sid or ''))
    vals = ['%s (%s)' % (fmt(r.val) if not isinstance(r.val, tuple) else '?', shown(r.sid or '')) for r in rows]
    q = '%s are one, but %s differs on %s: %s' % (and_list(names), iid, it, and_list(vals))
    r = copy.copy(rows[0])
    r.val = ('hole', q)
    return r


def and_list(xs):
    """`a`, `a and b`, `a, b and c`: how L §8.1's HOLE-SAME names a class's rows and values (tally 2.1.8 S6)."""
    xs = list(xs)
    return xs[0] if len(xs) == 1 else '%s and %s' % (', '.join(xs[:-1]), xs[-1])


# -- move instances (E §4.1, §5 steps 0-1) -------------------------------------------------------------------------

def m_move_law(self, mi, env, ctx):
    """A move's law date `at e` (L §4.3) with the keys bound so far; None when there is none yet."""
    at = mi.decl.at
    if at is None:
        return None
    from .node import walk as nwalk
    keyvars = set(b.var for b in mi.binds)
    for x in nwalk(at):
        r = getattr(x, '_r', None)
        # the law date stands after the last key it names (L §4.3, R18 clause 2); a variable an aggregate in the at
        # binds is no key
        if x.k == 'name' and r and r[0] == 'var' and r[1] in keyvars and r[1] not in env:
            return None
    v = self.ev(at, env, ctx.but(law=None))
    if isinstance(v, Hole):
        return v
    if v is NONE:
        raise refuse('RUN-NONE', 'the law date of %s is none here' % mi.id)
    if isinstance(v, Iv):
        # an `at` that gives a window is a hole `at` (L §5.14 at e, §4.4 A movement takes a day; tally 2.3)
        v = hole_day(v, 'the law date of %s' % mi.id)
        if isinstance(v, Hole):
            return v
    return self.date_of(v, 'the law date of %s' % mi.id)


def hole_day(v, use):
    """A ranged day that reaches a move's `on` or `at` (L §4.4 A movement takes a day, §5.14; tally 2.3): a window of
    one day is that day; any other is the hole HOLE-IMPRECISE naming the day, and from there a hole day like any."""
    if not isinstance(v, Iv) or not isinstance(v.lo, datetime.date):
        return v
    if v.lo == v.hi:
        return v.lo
    from .evaluate import imprecise_hole
    return imprecise_hole(v, use)


def unrun(v):
    """Whether a movement value is a decision's instance as planned, which the walk runs on its day."""
    s = v.src if isinstance(v, Mv) else None
    return isinstance(s, Inst) and s.decision and not getattr(s, 'ran', False) and isinstance(s.day, datetime.date)


def at_point(v):
    """Whether a tuple keyed by v is settled at its point only: v is a decision's movement, or a row that fulfils one."""
    s = v.src if isinstance(v, Mv) else None
    return unrun(v) or isinstance(s, ObsMv) and s.target is not None and s.target.decision


@as_planned
def m_move_tuples(self, mi, ctx, only=None, point=None):
    """The binding tuples of a move at the cut (E §4.1 step 1): (env, keys, status, coll), status True, a Hole (an
    unknown member) or ('domainhole', Hole); coll what deciding that tuple read. With only (the keys of one tuple, _kv's),
    that tuple alone: the other members of each binding are never bound, so their wheres are never read.
    A decision keyed by a decision's movements (L §5.14 Postings) is listed before either runs: by their days as
    planned, the wheres of such a tuple unread. At its point, (walk, key), the tuple is read whole (tuple_at)."""
    out = []
    listing = point or ('plan' if mi.decision else None)
    wctx = (lambda c: c.but(walk=point[0], wp=point[1])) if point else (lambda c: c)
    waits_at = getattr(mi, 'dated_wheres', ())

    def go(i, env, keys, st, coll, waiting=()):
        if i == len(mi.binds):
            out.append((env, keys, st, coll))
            return
        b = mi.binds[i].node
        cd = _coll()
        cd.merge(coll)
        self.stack.append(cd)
        try:
            law = self.move_law(mi, env, ctx)
            if isinstance(law, Hole):
                out.append((env, keys, ('domainhole', law), cd))
                return
            bctx = ctx.but(law=law)
            self.listing = listing if b._dom[0] == 'event' else None
            res = self.bind_each(b, env, bctx)
            pc = getattr(b, '_colls', None)
            b._colls = None
        finally:
            self.listing = None
            self.stack.pop()
        late = listing == 'plan' and any(at_point(k) for k in keys)
        if isinstance(res, Hole):
            out.append((env, keys, ('domainhole', res), cd))
            return
        waits = b.where is not None and i in waits_at

        def refused(e2, err, cw, wt):
            # binding order (L §4.3, R18 clause 2; 235.5): an earlier where that waits is read first, once the at
            # has its keys; a false one drops the tuple, a refused one is the tuple's refusal. The tuple's existence
            # reads on: its later keys and their wheres, a false one ending the read (no instance), the first
            # refusal printing; then its day and when (L §5.14 existence; tally 2.3.1 R6, C-1: no list stops)
            if wt:
                self.stack.append(cw)
                try:
                    got = self.waiting_wheres(mi, wt, e2, wctx(ctx))
                finally:
                    self.stack.pop()
                if got is False:
                    return
                if isinstance(got, TallyError):
                    err = got
            if _refd(st):
                err = st[1]
            go(i + 1, e2, keys + [v], ('refused', err), cw)

        for v, s in res:
            if only is not None and _kv(v) != only[i]:
                continue
            if isinstance(v, Mv) and isinstance(v.src, AdjMv):
                v = Mv(v.id, v.src, True)
            e2 = dict(env)
            e2[b.var] = v
            if isinstance(s, TallyError):
                refused(e2, s, cd, waiting + ((i,) if waits else ()))
                continue
            s2 = st
            if isinstance(s, Hole) and not _refd(st):
                s2 = s if st is True else merge(st, s)
            cw = _coll()
            cw.merge(cd)
            if pc:
                mc = pc.get(v.id if isinstance(v, Mv) else getattr(v, 'name', None))
                if mc is not None:
                    cw.merge(mc)
            wt = waiting
            if late or listing == 'plan' and at_point(v):
                if b.where is None or waits or not self.false_as_planned(b.where, e2, bctx):
                    go(i + 1, e2, keys + [v], s2, cw, ())
                continue
            if waits:
                # L §4.3 (tally 2.2.1 R18 clause 2): a where that needs the law date while the at reads a key not yet
                # bound waits for its tuple's at, and is read there in binding order
                wt = waiting + (i,)
            elif b.where is not None:
                self.stack.append(cw)
                try:
                    w = self.ev(b.where, e2, wctx(bctx))
                except TallyError as e:
                    # tally 2.1.6 (issue #51): a refused `where` makes a refused instance at that tuple, which reaches
                    # as a hole movement does, its places from its day (L §8.4, §5.14 Keys; E §4.2); it no longer
                    # refuses the whole plan pass
                    if isinstance(e, LoadError) or load_now(e):
                        raise
                    refused(e2, e, cw, wt)
                    continue
                finally:
                    self.stack.pop()
                if w is False:
                    continue
                if w is NONE and not _refd(s2):
                    raise refuse('RUN-NONE', 'a where is none here')
                if isinstance(w, Hole) and not _refd(s2):
                    s2 = w if s2 is True else merge(s2, w)
            if wt:
                self.stack.append(cw)
                try:
                    got = self.waiting_wheres(mi, wt, e2, wctx(ctx))
                finally:
                    self.stack.pop()
                if got is False:
                    continue
                if isinstance(got, TallyError):
                    refused(e2, got, cw, ())
                    continue
                wt, h = got
                if h is not None and not _refd(s2):
                    s2 = h if s2 is True else merge(s2, h)
            go(i + 1, e2, keys + [v], s2, cw, wt)
    go(0, {}, [], True, _coll())
    return out


def m_false_as_planned(self, where, env, ctx):
    """Whether a where is false by what is planned: such a tuple waits for no decision's run."""
    self.stack.append(_coll())
    try:
        return self.ev(where, env, ctx) is False
    except TallyError as e:
        if isinstance(e, LoadError) or load_now(e):
            raise
        return False
    finally:
        self.stack.pop()


def m_tuple_at(self, inst, walk, key):
    """The existence a decision's tuple keyed by a decision's movements has at its point, those run: True, False, a hole
    or a refusal (L §5.14: one instance per movement reached; walk.run_one_body)."""
    for _env, _keys, st, c in self.move_tuples(inst.move, walk.tctx, only=[_kv(k) for k in inst.keys], point=(walk, key)):
        self.cur.merge(c)
        return st[1] if isinstance(st, tuple) else st
    return False


def _refd(st):
    return isinstance(st, tuple) and st[0] == 'refused'


def m_waiting_wheres(self, mi, waiting, env, ctx):
    """A tuple's waiting wheres, read once the keys its at reads are bound, each at the tuple's law date in binding
    order (L §4.3, tally 2.2.1 R18 clauses 2 and 3; E §4.1 step 1): False where one is false (the tuple dropped); a
    refusal where one is refused (a refused tuple); else (still waiting, a hole or None). A hole at makes the tuple
    that hole; a refused at leaves them unread, and the instance reads the at again and is refused alone."""
    try:
        law = self.move_law(mi, env, ctx)
    except TallyError as e:
        if isinstance(e, LoadError) or load_now(e):
            raise
        return ((), None)
    if law is None:
        return (waiting, None)
    hole = None
    for pos in waiting:
        if isinstance(law, Hole):
            hole = law if hole is None else merge(hole, law)
            continue
        b = mi.binds[pos].node
        try:
            w = self.ev(b.where, env, ctx.but(law=law))
        except TallyError as e:
            if isinstance(e, LoadError) or load_now(e):
                raise
            return e
        if w is False:
            return False
        if w is NONE:
            raise refuse('RUN-NONE', 'a where is none here')
        if isinstance(w, Hole):
            hole = w if hole is None else merge(hole, w)
    return ((), hole)


def m_upto_tag(self):
    """The cache tag of a walk up to a day (mreads.m_prefix_walk): () for the whole timeline."""
    u = getattr(self, '_body_upto', None)
    return () if u is None else (('upto', u),)


def m_places_of(self, i, ctx):
    """The names of the places an unread instance's legs give, read without its amounts; none where one can't be."""
    return sorted(set(p.name for lg in self.refused_places(i.move, i.env, i, ctx) for p in (lg.frm, lg.to)))


def m_may_exist(self, i):
    """Whether an unread instance may exist, for a line that lists it: read where its `when` decides, else as it is."""
    return not i.unread or i.move.decl.when is None or i.exists is not False


def m_draws(self, mi, ctx):
    """Whether a plan move's instances are read only as something asks for them: on a course, those of a move that
    may reach a draw (L §5.16)."""
    return on_course(ctx) and not mi.decision and mi.id in self.m.random_moves


@as_planned
def m_plan_list(self, mi, ctx):
    """A plan move's instances for the walk being built: all of them, or, for a walk up to a day, those dated on or
    before it (the others' bodies unevaluated)."""
    upto = getattr(self, '_body_upto', None)
    tctx = self.tctx(ctx)
    full = self.run_cache.get(('inst', mi.id, self.wkey(tctx)))
    if not isinstance(upto, datetime.date) or full is not None:
        return self.move_instances(mi, ctx)
    key = ('inst-upto', mi.id, self.wkey(tctx), upto)
    hit = self.run_cache.get(key)
    if hit is not None:
        return hit
    if key in self.inst_active:
        raise refuse('RUN-CYCLE', '%s reads its own instances' % mi.id)
    self.inst_active.add(key)
    try:
        out = self.insts_of_tuples(mi, self.move_tuples(mi, tctx), tctx, upto=upto)
    finally:
        self.inst_active.discard(key)
    self.run_cache[key] = out
    return out


@as_planned
def m_move_instances(self, mi, ctx):
    """Every instance of a plan move in the timeline, dated at cut K and evaluated at its booking cut (E §4.1)."""
    tctx = self.tctx(ctx)
    key = ('inst', mi.id, self.wkey(tctx))
    hit = self.run_cache.get(key)
    if hit is not None and not (key in self.inst_active and self.draws(mi, ctx)):
        return hit
    if key in self.inst_active:
        raise refuse('RUN-CYCLE', '%s reads its own instances' % mi.id)
    self.inst_active.add(key)
    try:
        tuples = self.move_tuples(mi, tctx)
        out = self.insts_of_tuples(mi, tuples, tctx)
        if tuples and tctx.cut == self.m.on and not mi.decision and not on_course(ctx):
            self.check_schedule(mi, out)
    finally:
        self.inst_active.discard(key)
    self.run_cache[key] = out
    return out


@as_planned
def m_tuple_inst(self, mi, keys, ctx):
    """One binding tuple's instance of a plan move, keys its keys' _kv, or None where it has none: its existence is a cell
    of its own (L §5.14; tally 2.3.1 R6), read once whichever reader asks first, so a tuple whose existence or amount
    reads another tuple of its move reads that tuple's cell, and only a tuple that reads itself is a cycle."""
    tctx = self.tctx(ctx)
    kk = tuple(keys)
    wk = self.wkey(tctx)
    key = ('tinst', mi.id, wk, kk)
    if key in self.run_cache:
        return self.run_cache[key]
    full = self.run_cache.get(('inst', mi.id, wk))
    if full is not None:
        hit = [i for i in full if tuple(_kv(k) for k in i.keys) == kk]
        self.run_cache[key] = hit[0] if hit else None
        return self.run_cache[key]
    if key in self.inst_active:
        raise refuse('RUN-CYCLE', '%s reads its own instances' % mi.id)
    self.inst_active.add(key)
    try:
        out = self.insts_of_tuples(mi, self.move_tuples(mi, tctx, only=kk), tctx)
    finally:
        self.inst_active.discard(key)
    r = out[0] if out else None
    self.run_cache[key] = r
    return r


def m_answer_booking(self, mi, i, tctx, upto=None):
    """E §5 step 1: "An A0 that is a hole, from its amounts or its when, stays a hole movement until a version answers
    it, with a value or with a refusal (LANGUAGE §8), under cuts from that version's known, and the answer is its
    booking from then on, so one answered by a refusal stays refused; a version under which the when is false answers
    it with 0, and nothing is booked."  The first later version known by the cut whose re-measurement is no hole
    answers it where the instance is made, so every read of it (the walk, a field, a binding, a settlement's link,
    explain) takes the answer, a settlement's included (tally 2.1.8 S9, §4, #179, #169-h); i.answered is (that cut, its
    versions), which explain prints (S4).  adjust_move_compute measures the steps after it; a refused answer, as a
    refused A0, none."""
    if not (isinstance(i.exists, Hole) or any(isinstance(lg.amount, Hole) for lg in i.legs)):
        return
    if not isinstance(i.day, datetime.date) or i.day >= tctx.cut:
        return
    if i.day < self.m.S or i.day > self.m.E or self.scen_early(i, i.day):
        # a left-out instance books nothing, so no later version answers it: its amounts are read at its booking cut
        # min(t, K), as every instance's are (E §4.1 step 2; L §4.3, §4.5, §5.14.3; item 12 of the third turn, P33)
        return
    for c, vids in self.known_dates():
        if not i.day < c <= tctx.cut:
            continue
        # its keys' where is read at the ask's cut K (E §4.1 step 1), so a hole it leaves (a window at whose law-date
        # classes disagree, #236) is no version's to answer
        j = self.eval_inst(mi, i.env, i.keys, tctx, exists0=getattr(i, 'exists0', True), at_cut=c, upto=upto)
        if j is None:
            continue
        if j.err is not None:
            i.err = j.err
        else:
            if not self.keys_seen(mi, i.keys, c):
                j.exists = False
            if isinstance(j.exists, Hole) or any(isinstance(lg.amount, Hole) for lg in j.legs):
                continue
            i.exists, i.legs = j.exists, j.legs
        i.coll.merge(j.coll)
        i.answered = (c, self.step_versions(j, vids))
        i.status = None
        return


def m_insts_of_tuples(self, mi, tuples, tctx, upto=None):
    one = self.unread_inst if self.draws(mi, tctx) else self.read_inst
    out = []
    for env, keys, st, c in tuples:
        inst = one(mi, env, keys, st, c, tctx, upto)
        if inst is not None:
            if inst.order is None:
                inst.order = self.inst_order(inst)
            out.append(inst)
    out.sort(key=lambda i: i.order)
    return out


def m_read_inst(self, mi, env, keys, st, c, tctx, upto=None):
    """One binding tuple's instance, read whole; None where the tuple has none."""
    if isinstance(st, tuple) and st[0] == 'refused':
        # tally 2.1.6 (issue #51): its day and its legs' places are read as for any instance (neither depends
        # on whether it exists), so the refusal reaches its places from its day (L §8.4, E §4.2); a false
        # `when` leaves no instance, as under a hole `where`
        inst = self.eval_inst(mi, env, keys, tctx, upto=upto)
        if inst is None or inst.exists is False:
            return None
        inst.err = st[1]
    elif isinstance(st, tuple):
        inst = Inst(mi, keys, env)
        inst.day = st[1]
        inst.exists = st[1]
        inst.coll = _coll()
    else:
        inst = self.eval_inst(mi, env, keys, tctx, exists0=st, upto=upto)
        if inst is None:
            return None
        if not mi.decision and inst.cut is not None and inst.err is None:
            self.inv5(inst, tctx, upto)
        if not mi.decision and inst.err is None:
            self.answer_booking(mi, inst, tctx, upto)
    inst.coll.merge(c)
    inst.key_legs = c.legs
    return inst


def m_unread_inst(self, mi, env, keys, st, c, tctx, _upto=None):
    """One binding tuple's instance on a course: its day read, to know which reads it is in, and nothing else of it; of
    one an observed row stands in for, by the name alone (L §5.19), not even that. The rest is read when something asks
    for it, and that read makes its draws (L §5.16)."""
    i = Inst(mi, keys, env)
    i.key_legs = c.legs
    fields = BODY_FIELDS
    rows = [o for o in self.link_targets(tctx).get(i.id, ()) if not (
        isinstance(o.day, datetime.date) and o.day >= tctx.cut)]
    if rows:
        i.obs = self.obs_links_for(i.id, tctx)
        i.status, i._skey = 'modelled', self.wkey(tctx)
        i.day = rows[0].day
        i.order = self.inst_order(i)
        fields |= DAY_FIELDS
    else:
        j = None if isinstance(st, tuple) and st[0] != 'refused' else self.eval_inst(mi, env, keys, tctx, days=True)
        if j is None or j.err is not None or isinstance(j.law, Hole):
            return self.read_inst(mi, env, keys, st, c, tctx)
        i.law, i.day, i.day_coll = j.law, j.day, j.day_coll
    for f in fields:
        i.__dict__.pop(f, None)
    held = self.course, self.__dict__.get('_adj_restrict'), _WSET[0]
    i._unread = fields, lambda i, name: self.draw_inst(i, name, st, c, tctx, held)
    return i


def m_draw_inst(self, i, name, st, c, tctx, held):
    """Read an unread instance: its day alone, or all of it. As the list it is in would have read it, on that list's
    course and in its world, whoever asks; one that asks for itself is a cycle, as is one that lists its own move."""
    from .mreads import world_of
    mi = i.move
    keys = {('inst', mi.id, self.wkey(tctx)), ('read', i.id, self.wkey(tctx))}
    if ('read', i.id, self.wkey(tctx)) in self.inst_active:
        raise refuse('RUN-CYCLE', '%s reads its own instances' % mi.id)
    keys -= self.inst_active
    prev = (self.course, self.__dict__.get('_adj_restrict'), _WSET[0], self.sees, self.plan_world, self.day_span,
            self.listing, self.__dict__.get('_body_upto'), self.deciding)
    (self.course, self._adj_restrict, _WSET[0]), self.sees, self.plan_world = held, AS_PLANNED, world_of(tctx)
    self.day_span = self.listing = self._body_upto = None
    self.deciding = set()
    self.inst_active |= keys
    try:
        if name in DAY_FIELDS:
            j = self.eval_inst(mi, i.env, i.keys, tctx, days=True)
            if j is not None and j.err is None and not isinstance(j.law, Hole):
                i.law, i.day, i.day_coll = j.law, j.day, j.day_coll
                return
        j = self.read_inst(mi, i.env, i.keys, st, c, tctx)
    finally:
        self.inst_active -= keys
        (self.course, self._adj_restrict, _WSET[0], self.sees, self.plan_world, self.day_span, self.listing,
         self._body_upto, self.deciding) = prev
    if j is None:
        # no instance after all: a day that is none, or a false `when` at a tuple its key's `where` refuses
        j = Inst(mi, i.keys, i.env)
        j.exists, j.coll = False, _coll()
    del i._unread
    for f in DAY_FIELDS | BODY_FIELDS:
        if f in j.__dict__:
            i.__dict__[f] = j.__dict__[f]
    if i.exists is False and i.status == 'modelled':
        i.status = 'none'       # its row stands in for no instance (status)


@as_planned
def m_settle_candidates(self, mi, adjs, ctx):
    """The instances of a settlement move that may settle `adjs` (E §5 step 5). When its `fulfils` is the variable
    of its one binding over adjustments (`move wv[a in adjustments ...]` ... `fulfils a`), an instance fulfils the
    adjustment it is bound to, so only the instances bound to `adjs` are made: a plan that reads `flows` of another
    plan then reads that plan's settlements without the other moves' adjustments (E §4.1: "Plans read other plans
    through flows(m[keys], span) ... The instance graph is acyclic"; L §5.14.3: flows counts the booked amount plus
    the settlements dated in its span)."""
    tctx = self.tctx(ctx)
    full = self.run_cache.get(('inst', mi.id, self.wkey(tctx)))
    if full is not None:
        return full
    m = self.m
    f = mi.decl.fulfils
    ab = [b for b in mi.binds if getattr(b, 'mdom', None) and b.mdom[0] == 'event' and
          'adjustments' in m.kinds[b.mdom[1]].subtree(m)]
    if f is None or f.k != 'name' or len(ab) != 1 or f.id != ab[0].node.var or \
            self.run_cache.get(('adjs', self.wkey(ctx))) is not None:
        return self.move_instances(mi, ctx)
    key = ('instr', mi.id, self.wkey(tctx), tuple(sorted(a.id for a in adjs)))
    hit = self.run_cache.get(key)
    if hit is not None:
        return hit
    if key in self.inst_active:
        raise refuse('RUN-CYCLE', '%s reads its own instances' % mi.id)
    self.inst_active.add(key)
    prev = getattr(self, '_adj_restrict', None)
    self._adj_restrict = list(adjs)
    try:
        out = self.insts_of_tuples(mi, self.move_tuples(mi, tctx), tctx)
    finally:
        self._adj_restrict = prev
        self.inst_active.discard(key)
    self.run_cache[key] = out
    return out


def m_check_schedule(self, mi, insts):
    """LOAD-SCHEDULE (L §4.2): a move whose day is a schedule that gives no date in the run, at any of its keys, as
    the reality is known at its `on`.  A hole or refused day might give one: not refused then."""
    from .eval2 import strip
    on = strip(mi.decl.on)
    if not (on.k == 'call' and on.name == 'schedule'):
        return
    # L §4.2 (round 19, C4-5): "A schedule that gives no date in the run is refused at load where load sees it
    # (LOAD-SCHEDULE, §8.3); where it doesn't, each period whose day doesn't exist gives none". Load sees p and e
    # where they are literals or keys of a declared index folded through built-ins that read no fact (L §8.3 item 9);
    # the calendar is a row, so a rolled day is never seen: refused only where no period has its day at all
    ch = getattr(self.m, 'checker', None)
    if ch is None or len(on.args) < 2 or not (ch.seen_day(on.args[0], mi) and ch.seen_day(on.args[1], mi)):
        return
    S, E = self.m.S, self.m.E
    for i in insts:
        d = i.day
        if isinstance(d, datetime.date) or i.err is not None or isinstance(d, Hole):
            return
    from .check import _txt
    raise LoadError('LOAD-SCHEDULE', 'schedule %s (the day of %s) gives no date in the run' % (_txt(on), mi.id),
                    mi.decl.loc)


def m_inv5(self, inst, tctx, upto=None):
    """E §9 invariant 5: a plan instance's A0 is the same under every K class that books it at the same cut.  Kept
    across the asks of a run, per timeline apart from its cut, and per walk limit: a walk up to a day (m_prefix_walk)
    is the whole walk's prefix, not a second walk of the cut, so its bookings meet only its own (tally 2.1.7 R1: a
    read of day d reads the walk's prefix through d; G10, G16)."""
    if any(isinstance(lg.amount, TallyError) for lg in inst.legs):
        return      # a refused amount is none, and its refusal prints (tally 2.3.2, ruling 47)
    reg = self.m.__dict__.setdefault('_inv5', {}) if self.course is None else self.course.inv5
    wk = self.wkey(tctx)
    # a windowed instance's body joins every booking cut of its window up to K, so it is compared under that set of
    # cuts, not its first alone: asks at two cuts in one run give what each gives alone (L §8 order never changes a
    # result; tally 2.2.1, the first engine review's B5)
    cuts = getattr(inst, 'cuts', None) or (inst.cut,)
    k = (inst.id, cuts, upto, tuple(repr(q.key()) for q in wk[1])) + tuple(repr(x) for x in wk[2:])
    v = body_key((inst.exists, inst.legs, None, None, None))
    old = reg.get(k)
    if old is None:
        reg[k] = (v, tctx.cut)
    elif old[0] != v:
        raise refuse('ENGINE-INVARIANT', 'a booked plan amount changed: %s booked at %s differs between the cuts %s '
                                         'and %s (E §9 invariant 5)' % (inst.id, inst.cut, old[1], tctx.cut))


def m_eval_inst(self, mi, env, keys, tctx, exists0=True, at_cut=None, upto=None, sees=AS_PLANNED, days=False):
    """One instance: as planned, or, read again, with the refused legs that sees gives (Walk.reread); with days, its
    day alone."""
    from .mreads import world_of
    prev = self.sees, self.plan_world
    self.sees, self.plan_world = sees, world_of(tctx)
    try:
        return self.eval_inst_seen(mi, env, keys, tctx, exists0, at_cut, upto, days)
    finally:
        self.sees, self.plan_world = prev


def m_eval_inst_seen(self, mi, env, keys, tctx, exists0, at_cut, upto, days=False):
    """One instance: its day at cut K, then its when, legs and attributes at min(t, K) (E §5 steps 0-1).  None when
    its day is never.  A decision's body is evaluated in the walk."""
    inst = Inst(mi, keys, env)
    inst.coll = _coll()
    if FOUND[0]:
        inst.coll.found = frozenset([('movement', inst.id)])
    inst.exists0 = exists0
    self.stack.append(inst.coll)
    try:
        try:
            K = tctx.cut
            dc = _coll()
            self.stack.append(dc)
            law = None
            rline = None
            try:
                law = self.move_law(mi, env, tctx)
                inst.law = law
                if not isinstance(law, Hole):
                    day = self.ev(mi.decl.on, env, tctx.but(law=law))
            except RandomLine as e:
                if mi.decision or tctx.path is not None:
                    raise
                rline = e
            finally:
                self.stack.pop()
                inst.coll.merge(dc)
                inst.day_coll = dc
            if rline is not None:
                # a plan whose day reaches a sample, outside a path (E §7 step 1: "Cells that no random fact reaches
                # are computed once and shared by every path"): its day is the path's, so here the instance is
                # refused by the random line, but its legs' places are read as for a hole day, so that only the
                # balances of the places it books meet the refusal (walk.sched_refused), and a line that reads
                # another place, which no random fact reaches, is answered (W8-SEEN)
                if law is not None and not isinstance(law, Hole):
                    try:
                        b = self.inst_body(mi, env, inst, tctx.but(cut=K, law=law), exists0)
                        inst.exists, inst.legs, inst.attrs, inst.forp, inst.fulfils = b
                    except TallyError as e2:
                        if isinstance(e2, LoadError) or load_now(e2):
                            raise
                        inst.legs = []
                inst.err = rline
                return inst
            if isinstance(law, Hole):
                inst.day = law
                inst.exists = law
                return inst
            if day is NEVER or day is NONE:
                # "a move whose day is none has no instance at that key" (L §4.2 schedule)
                return None
            if isinstance(day, Period) and day.kind == 'day':
                day = day.start
            if isinstance(day, Iv) and day.origin is None and day.carry is None and isinstance(day.lo, datetime.date):
                # a window written in the move's own `on`, which no cell holds: its movement names the unknown day
                # (L §8.2 `unknown day:`, "where no cell does, its movement"; tally 2.2.1 R21)
                day = Iv(day.lo, day.hi, day.src, origin=('move ' + inst.id, inst.id), name=day.name)
            # a window that reaches `on` makes the movement a hole day (L §4.4 A movement takes a day; tally 2.3)
            day = hole_day(day, 'the day of %s' % inst.id)
            if day is END:
                # L §7.6 item 1 (tally 2.1.6, issue #89): the end of time is no day, so a movement dated there is
                # refused at its key (LOAD-LIMIT where load sees its day, check3.check_seen_day_limits)
                raise past_days()
            inst.day = day
            inst.exists = exists0
            if mi.decision or days:
                return inst
            if upto is not None and isinstance(day, datetime.date) and day > upto:
                # a walk up to a day books nothing after it (mreads.m_prefix_walk; MC-X-F11: its body was evaluated,
                # and an amount that reads the cell being evaluated made the answer depend on the order of the terms)
                return None
            pr = tctx.rnd
            if pr is not None and pr[0] == 'proj' and isinstance(day_lo(day), datetime.date) and \
                    mi.id in getattr(self.m, 'random_moves', ()):
                # a projection reads the instance's random amounts by its day (L §5.16, §5.14.1; #212); a move the
                # random cone doesn't hold reads none, and keeps the projection's own context (its cells shared)
                tctx = tctx.but(rnd=pr[:5] + (day_lo(day),))
            if at_cut is not None:
                cut = at_cut
            elif isinstance(day, datetime.date):
                cut = min(day, K)
            else:
                cut = K
            inst.cut = cut
            if not self.keys_seen(mi, keys, cut):
                # a key entered after the booking cut: the instance didn't exist then, A0 = 0 (E §5 steps 1-3)
                inst.exists = False
                return inst
            b0 = self.inst_body(mi, env, inst, tctx.but(cut=cut, law=law), exists0)
            inst.exists, inst.legs, inst.attrs, inst.forp, inst.fulfils = b0
        except TallyError as e:
            if isinstance(e, LoadError) or load_now(e):
                raise
            inst.err = e
            if not mi.decision and not inst.legs:
                # tally 2.1.6 (issue #51): a refused instance (its `when`, an attribute, its `for`) reaches as a hole
                # movement does: its legs' places are read, so it refuses those from its day, not every place
                inst.legs = self.refused_places(mi, env, inst, tctx)
    finally:
        self.stack.pop()
    return inst


def m_refused_places(self, mi, env, inst, tctx):
    """The legs of a refused instance, with their places and no amounts, read at its booking cut (L §8.4: a refusal
    propagates like a hole; E §4.2 Holes in the walk): none where a place can't be read, so the walk refuses every
    place (walk.sched_refused)."""
    d = day_lo(inst.day)
    c = tctx.but(cut=min(d, tctx.cut)) if isinstance(d, datetime.date) else tctx
    law = inst.law
    if law is not None and not isinstance(law, Hole):
        c = c.but(law=law)
    from .evaluate import HoleSignal
    legs = []
    try:
        for ln, _d in mi.legs:
            frm = self.ev(ln.frm, env, c)
            to = self.ev(ln.to, env, c)
            if not (isinstance(frm, Thing) and isinstance(to, Thing)):
                return []
            legs.append(Leg(ln.name, frm, to, None if inst.unread else inst.err, None, inst.day))
    except HoleSignal:
        return []
    except TallyError as e:
        if isinstance(e, LoadError) or load_now(e):
            raise
        return []
    return legs


def vkey_ex(x):
    return x if isinstance(x, bool) else vkey(x)


def body_key(b):
    ex, legs, attrs, forp, ful = b
    return (vkey_ex(ex),
            tuple((lg.name, vkey(lg.frm), vkey(lg.to), vkey(lg.amount) if not isinstance(lg.amount, TallyError)
                   else ('err', lg.amount.code, lg.amount.msg), vkey(lg.day) if lg.day is not None else None)
                  for lg in legs))


def m_inst_body(self, mi, env, inst, c1, exists0=True):
    """(exists, legs, attrs, for, fulfils) of an instance at the context's cut. A walk up to a day leaves out the later
    movements it would book, never those a body reads."""
    prev, self._body_upto = getattr(self, '_body_upto', None), None
    try:
        return self.inst_body_of(mi, env, inst, c1, exists0)
    finally:
        self._body_upto = prev


def m_inst_body_of(self, mi, env, inst, c1, exists0):
    ex = exists0
    if mi.decl.when is not None:
        # a decision's `when` read at its point: those reads decided its existence, the set its link stands for (L
        # §8.2 l.2252; tally 2.3.1 C-9, G2's review finding 3)
        cw = self.push()
        try:
            w = self.ev(mi.decl.when, env, c1)
        finally:
            self.stack.pop()
            self.cur.merge(cw)
            inst.when_coll = cw
            if mi.decision:
                inst.exist_coll = cw
        if w is NONE:
            raise refuse('RUN-NONE', 'the when of %s is none here' % inst.id)
        if w is False and isinstance(inst.day, Hole):
            # L §5.14 on d (TX2-F1, writer 10): "A day that is a hole and not a window has no bound, so that is every
            # span, earlier ones included, whatever the instance's `when` says: its booking cut min(t, K) is a hole
            # with it"; E §4.2 "every day, for a day that is a hole and not a window": the instance's existence is
            # the day's hole, and its legs are read as for any hole day
            ex = inst.day if ex is True else merge(ex, inst.day)
        elif w is False:
            return (False, [], {}, None, None)
        if isinstance(w, Hole):
            ex = w if ex is True else merge(ex, w)
    forp = self.ev(mi.decl.forp, env, c1) if mi.decl.forp is not None else None
    legs = [self.eval_leg(inst, ln, d, env, c1, inst.day) for ln, d in mi.legs]
    attrs = {}
    types = dict(self.m.kind_attrs(mi.kind)) if mi.decl.attrs else {}
    for a, e in mi.decl.attrs:
        ac = _coll()
        self.stack.append(ac)
        try:
            attrs[a] = self.ev(e, env, c1)
            try:
                attrs[a] = self.as_type(attrs[a], types.get(a), a)
            except TallyError as err:
                attrs[a] = err      # refused where it is read (L §5.11; tally 2.3.2, R4)
        finally:
            self.stack.pop()
            self.cur.merge(ac)
        if ac.legs:
            inst.attr_legs[a] = ac.legs
    ful = self.ev(mi.decl.fulfils, env, c1) if mi.decl.fulfils is not None else None
    return (ex, legs, attrs, forp, ful)


def m_eval_leg(self, inst, ln, d, env, ctx, day):
    m = self.m
    frm = self.ev(ln.frm, env, ctx)
    to = self.ev(ln.to, env, ctx)
    for side, p in (('from', frm), ('to', to)):
        if p is NONE:
            raise refuse('RUN-NONE', 'the %s place of leg %s of %s is none here' % (side, ln.name, inst.id))
        if isinstance(p, Hole):
            continue
        if not isinstance(p, Thing) or p.name not in m.things or not m.is_place_thing(m.things[p.name]):
            raise refuse('RUN-DOMAIN', 'the %s of leg %s of %s is %s, not a place' % (side, ln.name, inst.id,
                                                                                    fmt(p)))
        if m.things[p.name].base in m.kinds['assets'].subtree(m):
            raise LoadError('LOAD-KIND', 'a leg to or from an asset (%s of %s)' % (ln.name, inst.id))
    unit = None
    lc = self.push()
    try:
        amt = self.ev(ln.amount, env, ctx)
        if isinstance(amt, Hole):
            unit = self.leg_unit_static(d, frm, to)
        elif amt is NONE:
            raise refuse('RUN-NONE', 'the amount of leg %s of %s is none here' % (ln.name, inst.id))
        elif isinstance(amt, Num):
            amt, unit = self.leg_amount(inst, ln, d, amt, frm, to)
        elif isinstance(amt, Iv):
            raise self.imprecise(amt, 'the amount of leg %s of %s' % (ln.name, inst.id))
        else:
            raise refuse('RUN-DOMAIN', 'the amount of leg %s of %s is %s' % (ln.name, inst.id, fmt(amt)))
    except TallyError as e:
        if load_now(e):
            raise
        amt = e
    finally:
        self.stack.pop()
        self.cur.merge(lc)
    leg = Leg(ln.name, frm, to, amt, unit, day, (ln.amount, env, ctx) if isinstance(amt, Hole) else None)
    leg.coll = lc
    return leg


def m_leg_unit_static(self, d, frm, to):
    m = self.m
    if d.unit in CURRENCIES or d.unit in m.units:
        return d.unit
    for p in (frm, to):
        if isinstance(p, Thing):
            pu = m.place_unit(m.things[p.name])
            if pu not in (None, 'any'):
                return pu
    return None


def m_leg_amount(self, inst, ln, d, amt, frm, to):
    """A leg's amount in its unit: places of another unit are LOAD-UNIT's check, met at run so RUN-DOMAIN in its
    words (L §5.10, §8.4 R-load), a negative amount RUN-NEG."""
    m = self.m
    units = set()
    for p in (frm, to):
        if isinstance(p, Thing):
            pu = m.place_unit(m.things[p.name])
            if pu not in (None, 'any'):
                units.add(pu)
    au = unit_of_value(amt)
    if d.unit in CURRENCIES or d.unit in m.units:
        u = d.unit
    else:
        u = au
        if u is None and amt.q == 0 and len(units) == 1:
            u = list(units)[0]
        if u is None:
            raise refuse('LOAD-UNIT', 'the amount of leg %s of %s (%s) is in no unit of a place' % (
                ln.name, inst.id, fmt(amt)))
        if d.unit != 'any' and d.unit in m.kinds and m.unit_kind_keys.get(u) != d.unit and \
                not (d.unit == 'currencies' and u in CURRENCIES):
            raise refuse('LOAD-UNIT', 'the amount of leg %s of %s is in %s, not a unit of %s' % (
                ln.name, inst.id, u, d.unit))
    if units and units != {u}:
        raise refuse('LOAD-UNIT', 'leg %s of %s moves %s between places of %s' % (
            ln.name, inst.id, u, ', '.join(sorted(units))))
    if au is not None and au != u:
        raise refuse('LOAD-UNIT', 'the amount of leg %s of %s is in %s, not %s' % (ln.name, inst.id, au, u))
    if amt.q < 0:
        raise refuse('RUN-NEG', 'negative amount %s for leg %s of %s' % (fmt(amt), ln.name, inst.id))
    if u in CURRENCIES and (amt.q / CURRENCIES[u]).denominator != 1:
        raise refuse('LOAD-UNIT', 'the amount of leg %s of %s (%s) is not money of %s: round it' % (
            ln.name, inst.id, fmt(amt), u))
    return qty(amt.q, u), u


def m_find_inst(self, mi, keys, ctx):
    kk = tuple(_kv(k) for k in keys)
    if self.draws(mi, ctx):
        return self.tuple_inst(mi, kk, ctx)     # the others aren't read, so their days aren't drawn (L §5.16)
    insts = self.decision_instances(mi, ctx) if mi.decision else self.move_instances(mi, ctx)
    for inst in insts:
        if tuple(_kv(k) for k in inst.keys) == kk:
            return inst
    return None


@as_planned
def m_decision_instances(self, mi, ctx):
    """A decision's instances with their days at cut K (its day reads no running state, L §5.14.1); its when,
    legs and attributes are evaluated in the walk."""
    tctx = self.tctx(ctx)
    key = ('dinst', mi.id, self.wkey(tctx))
    hit = self.run_cache.get(key)
    if hit is not None:
        return hit
    tuples = self.move_tuples(mi, tctx)
    out = []
    for env, keys, st, c in tuples:
        if isinstance(st, tuple) and st[0] == 'refused':
            # tally 2.1.7 R2 (#104): a refusal is the instance's status, not a way of reading it: an instance its
            # key's `where` refuses is kept, with its day, and refused for every read of it (L §8, §8.4), as a plan's
            # is (insts_of_tuples); the walk refuses the places its legs give from its day (Walk dec_bad)
            inst = self.eval_inst(mi, env, keys, tctx)
            if inst is None:
                continue
            inst.err = st[1]
        elif isinstance(st, tuple):
            inst = Inst(mi, keys, env)
            inst.day = st[1]
            inst.exists = st[1]
            inst.coll = _coll()
        else:
            inst = self.eval_inst(mi, env, keys, tctx, exists0=st)
            if inst is None:
                continue
        inst.coll.merge(c)
        out.append(inst)
    for inst in out:
        inst.order = self.inst_order(inst)
    out.sort(key=lambda i: i.order)
    self.run_cache[key] = out
    return out


# -- statuses (E §4.1 step 3) -----------------------------------------------------------------------------------

@as_planned
def m_obs_links(self, ctx):
    """Instance id -> the observations whose fulfils names it (L §5.19: a link names; it reads no instance)."""
    key = ('links', self.wkey(ctx))
    hit = self.run_cache.get(key)
    if hit is not None:
        # the table hands no link's reads to the reader that asked for it: each observation carries its own link's
        # reads, which go to the readers that rest on that link (L §8.2 one read set, §5.19; tally 2.3.1 R2, item 6)
        return hit[0]
    links = {}
    c = _coll()
    self.stack.append(c)
    try:
        for tid in self.link_targets(ctx):
            r = self.obs_links_for(tid, ctx)
            if r:
                links[tid] = r
    finally:
        self.stack.pop()
    self.run_cache[key] = (links, c)
    return links


@as_planned
def m_link_targets(self, ctx):
    """Instance id -> the observations whose fulfils names it, in the observations' order."""
    key = ('linkt', self.wkey(ctx))
    hit = self.run_cache.get(key)
    if hit is not None:
        return hit
    out = {}
    for o in self.observations(ctx):
        if o.fulfils is None or o.fulfils[0] != 'inst':
            continue
        _, mid, kv = o.fulfils
        tid = '%s[%s]' % (mid, ', '.join(key_text(k) for k in kv)) if kv else mid
        out.setdefault(tid, []).append(o)
    self.run_cache[key] = out
    return out


@as_planned
def m_obs_links_for(self, tid, ctx):
    """The observations whose fulfils names instance tid, each standing in for it by the name (L §5.19; tally 2.3.1
    rulings 22): only rows stated `same` that disagree, or unjoined rows of one transfer, are refused here."""
    wk = self.wkey(ctx)
    key = ('link1', wk, tid)
    hit = self.run_cache.get(key)
    if hit is not None:
        # what judging the links read (the target's when, its places) is carried to every reader (L §8.2: "each
        # `when` it tested")
        res, c = hit
        self.cur.merge(c)
        return res
    if key in self.inst_active:
        raise refuse('RUN-CYCLE', 'the link to %s reads its own observations' % tid)
    m = self.m
    res = []
    c = _coll()
    self.inst_active.add(key)
    self.stack.append(c)
    try:
        for o in self.link_targets(ctx).get(tid, []):
            o.__dict__['_judge'] = None
            _, mid, kv = o.fulfils
            # the row stands in for the instance its fulfils names, by the name alone: the name's move, keys and
            # `for`, never the instance's existence, day, legs or amounts; a name the model doesn't hold is the
            # residual ledger's to report (L §5.19; tally 2.3.1 rulings 22, the critic's P1-C2, P1-C5); a missing
            # leg is load's (check3.check_link_legs)
            o.target = _LinkTarget(tid, self, m.moves[mid], list(kv), ctx)
            res.append(o)
        res = self.same_fulfils_differ(tid, res, ctx)
        res = self.unjoined_refused(tid, res, ctx)
        # rows stated same are one movement, "its fulfils ... stated on either row" (L §5.19 One movement on two
        # statements): a row with no fulfils of its own stated same as one that fulfils tid fulfils it too, so which
        # row carries the link changes no answer (a decision's own observations, its point, the walk's booking)
        groups = same_groups(m, ctx)
        if res and any(o.id in groups for o in res):
            by_id = dict((x.id, x) for x in self.observations(ctx))
            for o in list(res):
                for y in groups.get(o.id, ()):
                    x = by_id.get(y)
                    if x is None or x.fulfils is not None or x.err is not None or any(z is x for z in res):
                        continue
                    if x.target is None:
                        x.target = o.target
                    res.append(x)
    finally:
        self.stack.pop()
        self.inst_active.discard(key)
    # each observation carries what judging its link read, so whatever counts it lists that too (L §8.2: the register
    # is transitive, "each `when` it tested")
    for o in self.link_targets(ctx).get(tid, []):
        if o.coll is not None:
            o.coll.merge(c)
    self.cur.merge(c)
    self.run_cache[key] = (res, c)
    return res


def same_lines(m, ctx):
    """[(a, b, loc, owner)] of the movements' same lines seen at ctx's cut in the world it reads (L §4.5 Whatever a
    version states is read as its rows are, tally 2.1.8 R12): a version's line only when known by the cut and in the
    worlds its file is in (§6.4); the header's always. A version's line between two observed rows has no day of its
    own: in the worlds its file is in it holds at every cut that sees both rows (L §5.19; tally 2.2, S-5). ctx None:
    every line (load's own reads)."""
    sm = getattr(m, 'same_moves', None) or ()
    vs = getattr(m, 'same_versions', None) or [None] * len(sm)
    ows = getattr(m, 'same_owners', None) or [''] * len(sm)
    obs = getattr(m, 'same_obs', None) or [False] * len(sm)
    if ctx is None:
        return [(a, b, loc, o) for (a, b, loc), o in zip(sm, ows)]
    key = same_key(ctx)
    cache = m.__dict__.setdefault('_same_lines', {})
    hit = cache.get(key)
    if hit is not None:
        return hit
    out = []
    for (a, b, loc), v, o, ob in zip(sm, vs, ows, obs):
        if v is not None and ob:
            if not (in_world(v) and obs_row_seen(m, a, ctx) and obs_row_seen(m, b, ctx)):
                continue
        elif not same_seen(v, ctx):
            continue
        out.append((a, b, loc, o))
    cache[key] = out
    return out


def obs_row_seen(m, sid, ctx):
    """Whether the cut sees observed row sid as the observations do (m_observations: in its world, known by the cut,
    the latest restatement not a removal). A row no version states is seen: the line stands, and its side is refused
    where it is read (RUN-RECORD `same <p> = <q>: <q> doesn't exist`, L §8.4)."""
    from .loader import row_layer
    inf = m.inputs.get(sid[:sid.index('[')]) if '[' in sid else None
    rows = [o for o in getattr(inf, 'obs', ()) if o.sid == sid]
    if not rows:
        return True
    cur = None
    for o in rows:
        if in_world(o.version) and visible(o.known, ctx.cut) and \
                (cur is None or (row_layer(m, o), o.known) > (row_layer(m, cur), cur.known)):
            cur = o
    return cur is not None and not cur.removed


def id_order(m, sid):
    """An id as a sort key in id order (L §2.5; tally 2.1.8 P50): the item's name by code point, then each key by its
    position in its index, a list or range keeping its own order (pay[9] before pay[10]; on [zz, aa, mm] zz first); an
    open index's keys, things and what isn't an item's key go by code point. A row's version prefix (`v:`) goes
    first."""
    from .joint import shown
    from .model import key_text as ktext
    txt = shown(sid)
    if ':' in txt and '[' not in txt.split(':', 1)[0]:
        pre, rest = txt.split(':', 1)
        return ((0, pre),) + id_order(m, rest)
    if not txt.endswith(']') or '[' not in txt:
        return ((1, txt),)
    name, ks = txt[:-1].split('[', 1)
    item = m.moves.get(name) or m.inputs.get(name)
    binds = list(getattr(item, 'binds', None) or ())
    parts = [k.strip() for k in ks.split(',')]
    out = [(1, name)]
    for i, kt in enumerate(parts):
        dom = getattr(binds[i], 'dom', None) if i < len(binds) else None
        pos = None
        if isinstance(dom, tuple) and dom[0] == 'index' and dom[1] in m.indexes:
            idx = m.indexes[dom[1]]
            if idx.form in ('list', 'range', 'builtin'):
                cache = m.__dict__.setdefault('_id_order_pos', {})
                tab = cache.get(idx.id)
                if tab is None:
                    tab = cache[idx.id] = dict((ktext(k), j) for j, k in enumerate(idx.keys))
                pos = tab.get(kt)
        out.append((0, pos, '') if pos is not None else (1, 0, kt))
    return tuple(out)


def same_groups(m, ctx):
    """{movement id: its group, in the order of the members' ids compared by code point (L §2.5; tally 2.1.8 S6, #177:
    a class joined by lines in two files has no written order)} (L §6.1, round 14: "same is an equivalence: lines
    that share a side make one group"; "A group of movements is one movement"), of the lines seen at ctx
    (same_lines)."""
    lines = same_lines(m, ctx)
    key = None if ctx is None else same_key(ctx)
    cache = m.__dict__.setdefault('_same_groups', {})
    groups = cache.get(key)
    if groups is not None:
        return groups
    parent = {}

    def find(a):
        while parent.get(a, a) != a:
            a = parent[a]
        return a
    order = []
    for a, b, loc, _o in lines:
        for y in (a, b):
            if y not in order:
                order.append(y)
        ra, rb = find(a), find(b)
        if ra != rb:
            parent[rb] = ra
    by = {}
    from .joint import shown
    for y in sorted(order, key=lambda y: id_order(m, y)):
        by.setdefault(find(y), []).append(y)
    groups = dict((y, g) for g in by.values() for y in g)
    cache[key] = groups
    return groups


def same_pairs(m, ctx):
    """{movement id: (group, the same line naming it)} from the same lines seen at ctx (same_lines). L §6.1 (round 14):
    "same is an equivalence: lines that share a side make one group"; "A group of movements is one movement"."""
    key = None if ctx is None else same_key(ctx)
    cache = m.__dict__.setdefault('_same_pairs', {})
    sp = cache.get(key)
    if sp is not None:
        return sp
    parent = {}

    def find(x):
        while parent.get(x, x) != x:
            x = parent[x]
        return x
    lines = {}
    order = []
    for a, b, loc, _o in same_lines(m, ctx):
        for x in (a, b):
            if x not in order:
                order.append(x)
        ra, rb = find(a), find(b)
        if ra != rb:
            parent[rb] = ra
        lines.setdefault(a, (a, b))
        lines.setdefault(b, (a, b))
    groups = {}
    from .joint import shown
    for x in sorted(order, key=lambda y: id_order(m, y)):
        groups.setdefault(find(x), []).append(x)
    sp = {}
    for g in groups.values():
        for x in g:
            sp[x] = (g, lines[x])
    cache[key] = sp
    return sp


def once_obs(m, obs, ctx):
    """The observations that fulfil one instance, a group stated same counted once (L §5.19 One movement on two
    statements: "the movement is ... counted once by observed(m[k]) and flows"): [(the group's first row, the group's
    other rows)], in the order given."""
    groups = same_groups(m, ctx)
    out = []
    at = {}
    for o in obs:
        g = groups.get(o.id)
        r = g[0] if g else o.id
        if r in at:
            out[at[r]][1].append(o)
            continue
        at[r] = len(out)
        out.append((o, []))
    return out


def day_set(x):
    """The days a side's statement of a day can take (P43 S1): a day, one; else None (a hole day)."""
    if isinstance(x, datetime.date):
        return {x}
    return None


def same_days(xs):
    """Whether the days sides stated same give agree, the one comparison every read and the booking take (L §4.4
    l.669; tally 2.2.1 P43 S1): None where they do (every side one day and all equal, a one-day window against its
    day, or one named window on every side), 'differ' where no day is common to every side, else the indexes of the
    sides whose windows leave it undecided."""
    sets = [day_set(x) for x in xs]
    if any(z is None for z in sets):
        return 'differ' if len(set(vkey(y) for y in xs)) > 1 else None
    if not set.intersection(*sets):
        return 'differ'
    if all(len(z) == 1 for z in sets):
        return None
    return [k for k, z in enumerate(sets) if len(z) > 1]


def same_obs_differ(a, others, leg=None, m=None, fact=None):
    """Where rows stated same disagree on a leg's amount or day (L §5.19: "a read of the movement away from its places
    (its leg's amount in observed, in flows of a move or through a binding) is the disagreement's hole, HOLE-SAME,
    naming both rows"): that hole, in L §8.1's form, else None.  leg, where given, is the one leg read; fact, where
    given ('amount' or 'day'), the one fact read: HOLE-SAME is per fact (tally 2.2.1 P36, Q3). The day by P43 S1:
    a side's hole day is the read's hole; a decided disagreement HOLE-SAME "differs on <the first side's day as
    stated>"; undecided, HOLE-IMPRECISE "for the day of <side> and <side>", one question per unknown day, each
    labelled by its own side."""
    from .joint import shown
    from .evaluate import carry_hole
    from .values import day_text
    for g in a.legs:
        if leg is not None and g.name != leg:
            continue
        # legs pair by name, then by order among the unpaired; a leg with no partner is HOLE-SAME, its missing side
        # none (tally 2.3.1 rulings 25, P42 B2 and note 5, P43)
        mem = [(a, g)]
        for b in others:
            hs = [h for h in b.legs if h.name == g.name]
            if not hs:
                a_un = [x for x in a.legs if not any(y.name == x.name for y in b.legs)]
                b_un = [y for y in b.legs if not any(x.name == y.name for x in a.legs)]
                ku = next((j for j, x in enumerate(a_un) if x is g), None)
                hs = b_un[ku:ku + 1] if ku is not None else []
                if not hs and b.legs:
                    hs = [None]
            mem.extend((b, h) for h in hs)
        if len(mem) < 2:
            continue
        if any(h is None for o, h in mem) and fact != 'day':
            d = day_text(g.day if isinstance(g.day, datetime.date) else a.day)
            q = '%s are one, but %s differs on %s: %s' % (
                and_list(shown(o.id) for o, h in mem), 'leg %s' % g.name, d,
                and_list('%s (%s)' % ('none' if h is None else fmt(h.amount), shown(o.id)) for o, h in mem))
            return Hole([(q, ', '.join(shown(o.id) for o, h in mem))])
        mem = [(o, h) for o, h in mem if h is not None]
        if len(mem) < 2:
            continue
        mem.sort(key=lambda t: id_order(m, t[0].id) if m is not None else shown(t[0].id))
        # one form for a leg's disagreement, the leg's, whichever fact and reader (L §8.1 HOLE-SAME; tally 2.3.1
        # N245.20: a balance and a sum print one question), once per fact (P36, Q3)
        what = 'leg %s' % g.name
        for fk, get in (('amount', lambda h: h.amount), ('day', lambda h: h.day)):
            if fact is not None and fk != fact:
                continue
            xs = [get(h) for o, h in mem]
            day = fk == 'day'
            if any(isinstance(x, Hole) for x in xs):
                if day:
                    # a side whose day is a hole: the read carries that hole's question (P43 S1 a)
                    return merge(*[x for x in xs if isinstance(x, Hole)])
                continue
            if day:
                cmp = same_days(xs)
                if cmp is None:
                    continue
                if cmp != 'differ':
                    # undecided: one question per unknown day, each labelled by its own side (P43 S1 d, P42)
                    sides = and_list(shown(o.id) for o, h in mem)
                    qs, seen = [], set()
                    for k in cmp:
                        w = xs[k]
                        nm = repr(w.name) if w.name is not None else id(w)
                        if nm in seen:
                            continue
                        seen.add(nm)
                        qs.append(carry_hole(Hole([('date within %s not precise enough for the day of %s' % (
                            w.window_text(), sides), shown(mem[k][0].id))]), w))
                    return merge(*qs)
                d = day_text(xs[0])
            else:
                if len(set(vkey(x) for x in xs)) == 1:
                    continue
                # every side's day, merged as a list (tally 2.3.1 N245.3: L §8.1, a hole carries every question)
                ds = sorted(set(h.day if isinstance(h.day, datetime.date) else o.day for o, h in mem
                                if isinstance(h.day, datetime.date) or isinstance(o.day, datetime.date)))
                if ds:
                    d = ', '.join(str(day_text(x)) for x in ds)
                else:
                    # no side's day known: the day prints as its hole prints (L §8.1; G5's builder, d5)
                    from .values import fmt_hole
                    d = fmt_hole(a.day) if isinstance(a.day, Hole) else day_text(a.day)
            # L §8.1 HOLE-SAME, the rows in the order of their ids, each of a larger class named (tally 2.1.8 S6)
            q = '%s are one, but %s differs on %s: %s' % (
                and_list(shown(o.id) for o, h in mem), what, d,
                and_list('%s (%s)' % (fmt(get(h)), shown(o.id)) for o, h in mem))
            return Hole([(q, ', '.join(shown(o.id) for o, h in mem))])
    return None


@as_planned
def m_s1_refusal(self, mid, ctx):
    """S1's refusal that a read of movement or instance mid rests on, or None (L §5.19 One movement on two statements,
    S1 with R11's reach; tally 2.1.8 P42): every link is judged once, so a class's two instances and its rows are all
    known before any read takes one."""
    wk = self.wkey(ctx)
    if ('s1done', wk) not in self.run_cache:
        self.run_cache[('s1done', wk)] = True
        groups = same_groups(self.m, ctx)
        if groups:
            # only the links a class's rows make can differ; what judging them reads is the refusal's, not the
            # reader's register
            c = self.push()
            try:
                for t2, os in list(self.link_targets(ctx).items()):
                    if any(o.id in groups for o in os):
                        self.obs_links_for(t2, ctx)
            finally:
                self.stack.pop()
    return self.run_cache.get(('s1links', wk), {}).get(mid)


def m_same_fulfils_differ(self, tid, res, ctx):
    """L §5.19 One movement on two statements (tally 2.1.8 S1, #177): rows stated same whose fulfils name different
    instances are refused, RUN-RECORD `<r> and <r'> are stated same and fulfil <a> and <b>`, the rows in id order, each
    with its own. Returns the links left."""
    groups = same_groups(self.m, ctx)
    if not res or not any(o.id in groups for o in res):
        return res
    from .joint import shown
    tid_of = {}
    for t2, os in self.link_targets(ctx).items():
        for o in os:
            tid_of[o.id] = t2
    by_id = dict((x.id, x) for x in self.observations(ctx))
    bad = set()
    for o in res:
        for y in groups.get(o.id, ()):
            x = by_id.get(y)
            t2 = tid_of.get(y)
            if x is None or x.fulfils is None or t2 is None or t2 == tid:
                continue
            (a, ta), (b, tb) = sorted([(o, tid), (x, t2)], key=lambda p: p[0].id)
            e = refuse('RUN-RECORD', '%s and %s are stated same and fulfil %s and %s' % (
                shown(a.id), shown(b.id), shown(ta), shown(tb)))
            for z in (o, x):
                if z.err is None:
                    z.err = e
            bad.add(id(o))
            # what reads either instance's realised movement rests on the refused records (L §8.4)
            badl = self.run_cache.setdefault(('badlinks', self.wkey(ctx)), {})
            badl.setdefault(tid, e)
            badl.setdefault(t2, e)
            # S1's reach (P42): every read whose answer rests on the class or on either instance (s1_refusal)
            s1 = self.run_cache.setdefault(('s1links', self.wkey(ctx)), {})
            for k in (tid, t2, a.id, b.id):
                s1.setdefault(k, e)
    if not bad:
        return res
    return [o for o in res if id(o) not in bad]


def m_unjoined_refused(self, tid, res, ctx):
    """L §5.19 One movement on two statements: "Two unjoined rows of one transfer that both fulfil one instance, their
    legs naming the same two places and their versions each covering a different one of them, would each book one end
    and count the whole: they are refused (RUN-RECORD)"; L §8.4 `<r> and <r'> state one transfer and both fulfil
    <instance>: state them same`.  Returns the links left."""
    if len(res) < 2:
        return res
    from .joint import shown
    groups = same_groups(self.m, ctx)

    def ends(o):
        ps = set()
        for g in o.legs:
            for p in (g.frm, g.to):
                if isinstance(p, Thing):
                    ps.add(p.name)
        return ps

    def covered(o, ps):
        out = set()
        for g in o.legs:
            d = g.day if isinstance(g.day, datetime.date) else o.day
            if not isinstance(d, datetime.date):
                continue
            for p in ps:
                if o.row.version in self.covering(p, d, ctx):
                    out.add(p)
        return out
    bad = set()
    for i, a in enumerate(res):
        for b in res[i + 1:]:
            if a.row.version is b.row.version:
                continue
            ga = groups.get(a.id)
            if ga is not None and b.id in ga:
                continue
            ps = ends(a)
            if len(ps) != 2 or ends(b) != ps:
                continue
            ca, cb = covered(a, ps), covered(b, ps)
            if not any(x != y for x in ca for y in cb):
                continue
            e = refuse('RUN-RECORD', '%s and %s state one transfer and both fulfil %s: state them same' % (
                shown(a.id), shown(b.id), shown(tid)))
            for o in (a, b):
                if o.err is None:
                    o.err = e
                bad.add(id(o))
            # what reads the instance's realised movement rests on the refused records (L §8.4)
            self.run_cache.setdefault(('badlinks', self.wkey(ctx)), {}).setdefault(tid, e)
    if not bad:
        return res
    return [o for o in res if id(o) not in bad]


class _LinkTarget:
    """The instance a link names: its id at once; the instance itself only when a reader asks for more, so the link
    alone reads no amount. Its `for` is the named tuple's, read from its keys whether or not it exists (L §5.14
    `for k`; tally 2.3.1 rulings 22, the critic's P1-C6)."""

    def __init__(self, iid, eng, mi, keys, ctx):
        self.id = iid
        self._src = (eng, mi, keys, ctx)
        self._inst = None
        self.decision = mi.decision

    def __getattr__(self, name):
        if name.startswith('_'):
            raise AttributeError(name)
        if self._inst is None:
            eng, mi, keys, ctx = self._src
            self._inst = eng.find_inst(mi, keys, ctx)
        if self._inst is None:
            if name == 'forp':
                eng, mi, keys, ctx = self._src
                return eng.named_for(mi, keys, ctx)
            raise AttributeError(name)
        return getattr(self._inst, name)


@as_planned
def m_named_for(self, mi, keys, ctx):
    """The `for` of move mi's binding tuple at these keys, its existence unread (L §5.14 `for k`, §5.19)."""
    if mi.decl.forp is None:
        return None
    tctx = self.tctx(ctx)
    kk = tuple(_kv(k) for k in keys)
    for env, ks, st, c in self.move_tuples(mi, tctx, only=kk):
        if tuple(_kv(k) for k in ks) == kk:
            return self.ev(mi.decl.forp, env, tctx)
    return None


@as_planned
def m_status(self, i, ctx):
    """The status of a plan instance in the timeline (E §4.1 step 3, E §1)."""
    wk = self.wkey(ctx)
    if i.status is not None and getattr(i, '_skey', None) == wk:
        return i.status
    m = self.m
    S, E, K = m.S, m.E, ctx.cut
    i.obs = self.obs_links_for(i.id, ctx)
    # an observation dated on K or later is seen but not applied, and nor is the link it states, so the instance it
    # fulfils stays in the plan (L §4.5, L §5.19 Coverage, E §4.1 step 3; tally 2.1.8 R12, #182)
    applied = [o for o in i.obs if not (isinstance(o.day, datetime.date) and o.day >= K)]
    d = i.day
    lo, hi = day_lo(d), day_hi(d)
    if i.unread and not i.decision and lo is not None and (hi < S or lo > E or self.scen_early(i, lo)):
        st = 'leftout'      # by its day, whatever else it is
    elif i.exists is False:
        st = 'none'
    elif lo is not None and (hi < S or lo > E):
        st = 'leftout'
    elif self.scen_early(i, lo):
        # L §6.4: "A move the scenario declares books nothing before D: an instance whose day falls before D is left
        # out"
        st = 'leftout'
    elif applied and not i.decision:
        # on any day, an instance that an observation the cut applies fulfils is modelled past: its observations stand
        # in for it by the name alone, its refusal too (E §4.1 step 3, L §5.19; tally 2.3.1 rulings 22, P32 B2); one
        # fulfilling a hole movement answers it
        st = 'modelled'
    elif applied and (isinstance(d, Hole) or day_lo(d) is None):
        # a decision tuple whose day is a hole or refused has no point to be booked at: a row that names it stands in
        # for it, by the name alone, and the hole or refusal is its own reads' alone (L §5.19; tally 2.3.1 P32 B3,
        # statement F (a), (b): d3_holeday, b3_refday_min)
        st = 'modelled'
    elif i.err is not None:
        st = 'refused'
    elif isinstance(d, Hole) or isinstance(i.exists, Hole):
        st = 'hole'
    elif i.decision:
        st = 'decision'
    elif self.kind_certainty(i.kind) == 'uncertain' and not applied:
        st = 'uncertain'
    elif lo < K and self.touches_covered(i, ctx):
        st = 'modelled'
    elif lo < K:
        st = 'past'
    else:
        st = 'plan'
    i.status = st
    i._skey = wk
    return st


def m_scen_early(self, i, lo):
    """L §6.4: an instance of a move a scenario declares whose day falls before the scenario's from."""
    return lo is not None and self.before_scen_from(i, lo)


def m_scen_from(self, i):
    """The from of the scenario that declares i's move, or None (L §6.4)."""
    mi = getattr(i, 'move', None)
    sc = getattr(mi.decl, '_scen', None) if mi is not None and mi.decl is not None else None
    return None if sc is None else getattr(self.m, 'scen_from', {}).get(sc)


def m_before_scen_from(self, i, day):
    """Whether i is an instance of a move a scenario declares, dated before that scenario's from (L §6.4)."""
    mi = getattr(i, 'move', None)
    sc = getattr(mi.decl, '_scen', None) if mi is not None and mi.decl is not None else None
    if sc is None:
        return False
    frm = getattr(self.m, 'scen_from', {}).get(sc)
    if frm is None or not day < frm:
        return False
    ch = getattr(self.m, 'checker', None)
    if ch is not None and not ch.edges.get(('moveon', mi.id)) and ch.existence_seen(mi):
        # its day reads nothing but its keys, and it has no when and no where reading values: load sees the day and
        # that the instance exists (LOAD-SCENARIO where load sees the day, L §6.4; P29); else it is left out
        # L §8.3 (round 9): "move <m> of <s> books on <d>, before <from>"
        raise LoadError('LOAD-SCENARIO', 'move %s of %s books on %s, before %s' % (mi.id, sc, day, frm), mi.decl.loc)
    return True


def m_touches_covered(self, i, ctx, day=None):
    for lg in i.legs:
        ld = lg.day if isinstance(lg.day, datetime.date) else (day or day_lo(i.day))
        if ld is None:
            continue
        for p in (lg.frm, lg.to):
            if isinstance(p, Thing) and self.covered_on(p.name, ld, ctx):
                return True
    return False


def m_plan_moves(self):
    return [self.m.moves[q] for q in sorted(self.m.moves) if not self.m.moves[q].decision and
            item_in_world(self.m.moves[q])]


def m_settlement_move(self, mi):
    """E §5 step 2 (round 19, GD-17): "A movement whose fulfils names an adjustment (a settlement) isn't measured";
    L §5.14.3 "Settlements are never measured". snap14 took a move that binds over adjustments as the settlement."""
    return bool(getattr(mi, 'fulfils_adj', False))


@as_planned
def m_plan_insts(self, ctx):
    """Every plan instance of the timeline with its status, in movement order (for a walk up to a day,
    mreads.m_prefix_walk, the ones dated on or before it)."""
    key = ('plans', self.wkey(ctx)) + self.upto_tag()
    hit = self.run_cache.get(key)
    if hit is not None:
        return hit
    out = []
    for mi in self.plan_moves():
        for i in self.plan_list(mi, ctx):
            if not i.unread:
                self.status(i, ctx)
            out.append(i)
    out.sort(key=lambda i: i.order)
    self.run_cache[key] = out
    return out


# -- adjustments (E §5 steps 2-5) ----------------------------------------------------------------------------------

def leg_refusal(prev, j, name):
    """The refusal of leg `name`'s amount in the state measured against (prev) or in this step's (j), j's first; none
    when both are a number or a hole (E §5 step 3: "a leg's amount on either side")."""
    for st in (j, prev):
        if st is None:
            continue
        for x in st.legs:
            if x.name == name and isinstance(x.amount, TallyError):
                return x.amount
    return None


def m_known_dates(self):
    m = self.m
    kd = getattr(m, '_known_dates', None)
    if kd is not None:
        return kd
    ds = {}
    for v in m.versions.values():
        ds.setdefault(v.known, set()).add(v.id)
    for inf in m.inputs.values():
        for r in inf.rows:
            if r.own_known is not None:
                ds.setdefault(r.own_known, set()).add(r.version.id)
        for o in getattr(inf, 'obs', []):
            if o.own_known is not None:
                ds.setdefault(o.own_known, set()).add(o.version.id)
    m._known_dates = sorted(ds.items())
    return m._known_dates


@as_planned
def m_adjustments(self, ctx, settled=True):
    """Every adjustment of the timeline (E §5): per booked plan instance and changed leg, per later step.  With
    settled, its settlements and waivers linked (step 5); a binding over adjustments needs only the records, so a
    settlement move that binds over them doesn't read itself."""
    key = ('adjs', self.wkey(ctx)) + self.upto_tag()
    out = self.run_cache.get(key)
    if out is None:
        if key in self.inst_active:
            raise refuse('RUN-CYCLE', 'the adjustments read themselves (a measured move reads adjustments)')
        self.inst_active.add(key)
        try:
            out = self.adjust_all(ctx)
        finally:
            self.inst_active.discard(key)
        self.run_cache[key] = out
    skey = ('settled',) + key[1:]
    if settled and skey not in self.run_cache:
        self.run_cache[skey] = True
        try:
            self.settle(out, ctx)
        except Exception:
            # tally 2.1.2 (issue #44): a refused settlement links nothing, and the next read settles again
            del self.run_cache[skey]
            raise
        if on_course(ctx):
            return out      # a row that names a change reads it itself (judge_adj_link)
        names = set()
        for a in out:
            for vid in a.vids:
                names.add((a.inst.id, a.leg.name, vid))
        for o in self.observations(ctx):
            f = o.fulfils
            if isinstance(f, tuple) and f[0] == 'adj':
                _, mid, kv, leg, vid = f
                iid = '%s[%s]' % (mid, ', '.join(key_text(k) for k in kv)) if kv else mid
                if (iid, leg, vid) not in names and o.err is None:
                    # L §5.19 A link is judged by existence: "a fulfils, an observation's or a settling move's, naming
                    # an adjustment that no version made by that cut, or whose version makes no change to that leg
                    # there" is refused (RUN-RECORD); L §8.4 "<movement> fulfils <adjustment>, which no version made
                    # by the cut"
                    o.err = refuse('RUN-RECORD', '%s fulfils adjustments[%s.%s, %s], which no version made by the cut'
                                   % (o.id, iid, leg, vid))
    return out


@as_planned
def m_judge_adj_link(self, o, ctx):
    """On a course, whether the change an observed row names is there, read where the row is: that movement's, under
    every version known by the cut, whatever day the reader stops at (L §5.19 A link is judged by existence)."""
    _, mid, kv, leg, vid = o.fulfils
    mi = self.m.moves[mid]
    prev, self._body_upto = self.__dict__.get('_body_upto'), None
    try:
        i = self.find_inst(mi, list(kv), ctx)
        own = self.adjust_move(mi, ctx, one=i) if i is not None else ()
    finally:
        self._body_upto = prev
    if not any(a.leg.name == leg and vid in a.vids for a in own):
        iid = '%s[%s]' % (mid, ', '.join(key_text(k) for k in kv)) if kv else mid
        o.err = refuse('RUN-RECORD', '%s fulfils adjustments[%s.%s, %s], which no version made by the cut'
                       % (o.id, iid, leg, vid))


@as_planned
def m_hole_adjustments(self, ctx):
    """C-4's adjustments (E §5 step 1, "t a hole"): those of every hole-day instance, each existing as its hole,
    measured only for a read of `adjustments` (a binding over them), never by the walk (moves.hole_day_steps)."""
    key = ('hadjs', self.wkey(ctx)) + self.upto_tag()
    out = self.run_cache.get(key)
    if out is not None:
        return out
    if key in self.inst_active:
        raise refuse('RUN-CYCLE', 'the adjustments read themselves (a measured move reads adjustments)')
    self.inst_active.add(key)
    tracing, self.tracing = self.tracing, False
    try:
        out = []
        tctx = self.tctx(ctx)
        kds = self.known_dates()
        for mi in self.plan_moves():
            if self.settlement_move(mi):
                continue
            for i in self.plan_list(mi, ctx):
                if not i.by_row and isinstance(i.day, Hole) and self.status(i, ctx) == 'hole':
                    self.hole_day_steps(mi, i, tctx, kds, ctx.cut, out)
        out.sort(key=lambda a: a.order)
    finally:
        self.inst_active.discard(key)
        self.tracing = tracing
    self.run_cache[key] = out
    return out


@as_planned
def m_hole_inst_adjustments(self, i, ctx):
    """hole_adjustments' measure for one hole-day instance, for a read of its fields (tally 2.3, the lead's P12, N1):
    none where no version known after S and by the cut states an item its move reads (E §5 step 2); a move that reads
    balances may read any version's rows, so it is measured."""
    mi = i.move
    S, K = self.m.S, ctx.cut
    reads = self.move_read_items(mi)
    if ('balances',) not in reads and \
            not any(self.version_items(v) & reads for c, vs in self.known_dates() if S < c <= K for v in vs):
        return []
    key = ('hiadjs', i.id, self.wkey(ctx)) + self.upto_tag()
    out = self.run_cache.get(key)
    if out is not None:
        return out
    if key in self.inst_active:
        return []
    self.inst_active.add(key)
    tracing, self.tracing = self.tracing, False
    try:
        out = []
        if self.status(i, ctx) == 'hole':
            self.hole_day_steps(mi, i, self.tctx(ctx), self.known_dates(), K, out)
    finally:
        self.inst_active.discard(key)
        self.tracing = tracing
    self.run_cache[key] = out
    return out


def m_adjust_all(self, ctx):
    out = []
    for mi in self.plan_moves():
        if self.settlement_move(mi):
            continue
        out.extend(self.adjust_move(mi, ctx))
    out.sort(key=lambda a: a.order)
    return out


@as_planned
def m_adjust_move(self, mi, ctx, one=None):
    """The adjustments of one plan move's instances (E §5 steps 1-4), kept per move, so a plan that reads another
    plan's flows measures that plan only (E §4.1: the instance graph is acyclic); with one, that instance's alone
    (a flows of one instance reads its cell, L §5.14 existence; tally 2.3.1 R6)."""
    key = ('adjm', mi.id, self.wkey(ctx)) + self.upto_tag() + ((('one', one.id),) if one is not None else ())
    out = self.run_cache.get(key)
    if out is not None:
        return out
    if self.settlement_move(mi):
        self.run_cache[key] = []
        return []
    if key in self.inst_active:
        raise refuse('RUN-CYCLE', 'the adjustments of %s read themselves' % mi.id)
    self.inst_active.add(key)
    # the re-measurements are the adjustments' own reads, not the instance's: a trace of a read of it (a field read,
    # a balance) prints the rows its value reads (E §10 l.472; R1; tally 2.1.8 #169-g)
    tracing, self.tracing = self.tracing, False
    try:
        out = self.adjust_move_compute(mi, ctx, one)
    finally:
        self.inst_active.discard(key)
        self.tracing = tracing
    self.run_cache[key] = out
    return out


def m_adjust_move_compute(self, mi, ctx, one=None):
    m = self.m
    K = ctx.cut
    tctx = self.tctx(ctx)
    out = []
    kds = self.known_dates()
    upto = self.__dict__.get('_body_upto')
    if isinstance(upto, tuple):
        # on a course, the changes known by the last day its reader reads: a walk that goes on reads the later ones
        # then (Walk.read_changes)
        kds = [(c, vs) for c, vs in kds if c <= upto[1]]
    insts = self.plan_list(mi, ctx) if one is None else [one]
    if True:
        for i in insts:
            if i.unread and not i.by_row and isinstance(i.day, datetime.date) and \
                    not any(i.day < c <= K for c, _vs in kds):
                continue        # no version can have changed it, so it isn't read
            st = self.status(i, ctx)
            if st not in ('past', 'hole', 'none'):
                continue
            if isinstance(i.day, Hole):
                # C-4's adjustments are measured only where a read of `adjustments` asks (hole_adjustments): the
                # instance's places are its day's hole already, so the walk needs none of them
                continue
            if isinstance(i.day, Iv) and isinstance(i.day.lo, datetime.date):
                # a window: every day of it is paid by a version known after its last day, which makes its
                # adjustment (E §5 step 2; tally 2.2.1 P32, N4); one known inside it is the booking cut's hole
                t = i.day.hi
                if t >= K:
                    continue
            elif not isinstance(i.day, datetime.date) or i.day >= K:
                continue
            else:
                t = i.day
            ans = getattr(i, 'answered', None)
            # a hole booking a version answered is measured from that version's known on (E §5 step 1, answer_booking)
            steps = [(c, vs) for c, vs in kds if t < c <= K and (ans is None or c > ans[0])]
            if not steps:
                continue
            prev = i
            prev_ex = i.exists is True
            hole0 = isinstance(i.exists, Hole) or any(isinstance(lg.amount, Hole) for lg in i.legs)
            if any(isinstance(lg.amount, TallyError) for lg in i.legs):
                # E §5 step 1 (tally 2.1.2, issue #34, the user's "1: refused stays refused"): a booking refused at
                # κ₀ stays refused, and its later re-measurements record nothing, as one refused at its `when` (status
                # refused) and as a hole booking's refused steps
                continue
            # E §5 step 3 (tally 2.1.2, issue #34, the user's "A: the refusal spreads"): the state the next step
            # measures against may be refused, or its existence a hole; then that step's δ is too
            if hole0:
                # no version known by the cut answers it (answer_booking): every step re-measures a hole, and a hole
                # booking records no adjustment (E §5 step 1)
                continue
            prev_bad = None
            prev_hole = None
            states = [(None, i)]
            made = len(out)
            for c, vids in steps:
                j = self.eval_inst(mi, i.env, i.keys, tctx, at_cut=c)
                if j is None:
                    continue
                states.append((c, j))
                if j.err is not None:
                    # tally 2.1.7 R2 (#94): a booking that had a value re-measured and refused (its day, `when` or a
                    # place): each leg's adjustment is refused, and so is the next step's, measured against it; tally
                    # 2.1.1 skipped the step. A hole booking answered by a refusal is refused (answer_booking)
                    for lg in self.step_legs(i, prev, j):
                        self.adjust_made(i, lg, j.err, c, j, vids, out, err=j.err)
                    prev_bad, prev_hole = j.err, None
                    continue
                if not self.keys_seen(mi, i.keys, c):
                    j.exists = False
                if prev_bad is not None or prev_hole is not None:
                    # measured against a refused state, or one whose existence is a hole
                    for lg in self.step_legs(i, prev, j):
                        bad = prev_bad if prev_bad is not None else leg_refusal(prev, j, lg.name)
                        if bad is not None:
                            # tally 2.1.6 (issue #52): a leg whose amount is refused on either side has its δ
                            # refused, against a hole state too (E §5 step 3; L §8.4 a refusal outranks a hole)
                            self.adjust_made(i, lg, bad, c, j, vids, out, err=bad)
                        else:
                            now = [x.amount for x in j.legs if x.name == lg.name and isinstance(x.amount, Hole)]
                            if isinstance(j.exists, Hole):
                                now.append(j.exists)
                            self.adjust_made(i, lg, merge(prev_hole, *now), c, j, vids, out)
                    prev_bad = None
                    prev_hole = j.exists if isinstance(j.exists, Hole) else None
                    prev, prev_ex = j, j.exists is True
                    continue
                if isinstance(j.exists, Hole):
                    # tally 2.1.2 (issue #34): a `when` that is a hole at this step makes each leg's adjustment a hole,
                    # as a hole amount does, and the next step measures against it; tally 2.1.1 skipped the step
                    for lg in self.step_legs(i, prev, j):
                        bad = leg_refusal(prev if prev_ex else None, j, lg.name)
                        if bad is not None:
                            # tally 2.1.6 (issue #52): a leg whose amount is refused at this step, or was before it,
                            # has its δ refused, whatever the `when` (E §5 step 3; L §8.4)
                            self.adjust_made(i, lg, bad, c, j, vids, out, err=bad)
                        else:
                            self.adjust_made(i, lg, j.exists, c, j, vids, out)
                    prev_hole = j.exists
                    prev, prev_ex = j, False
                    continue
                ex = j.exists is True
                legs_prev = {lg.name: lg for lg in prev.legs} if prev_ex else {}
                legs_new = {lg.name: lg for lg in j.legs} if ex else {}
                # E §5 step 3: "for each leg let δ = Aᵥ − A_previous ... when V ends one, δ = −A_previous": the legs
                # are those of the two states compared, the previous step's (when it existed) and this one's. Writer 9,
                # MC-X-F13: snap13 took them from the booked instance, else this step's, so an instance that a step
                # made exist and a later step ended (no legs at κ₀, none now) lost its ending adjustment
                names = []
                for lg in list(i.legs) + list(legs_prev.values()) + list(legs_new.values()):
                    if lg.name not in names:
                        names.append(lg.name)
                pool = list(i.legs or j.legs) + list(legs_prev.values())
                for ln in names:
                    a = legs_prev.get(ln)
                    b = legs_new.get(ln)
                    qa = a.amount if a is not None else None
                    qb = b.amount if b is not None else None
                    if isinstance(qa, TallyError) or isinstance(qb, TallyError):
                        # tally 2.1.2 (issue #34): a leg's amount refused on either side refuses its adjustment; the
                        # next step measures against this state, so its own is refused too
                        err = qb if isinstance(qb, TallyError) else qa
                        self.adjust_made(i, [x for x in pool if x.name == ln][0], err, c, j, vids, out, err=err)
                        continue
                    if a is None and b is None:
                        # the instance exists neither before this step nor after it (V neither makes nor ends it):
                        # both count as 0 (E §5 step 1), so δ = 0, and no leg has places V changes: nothing to
                        # record (E §5 steps 3-4). Writer 9, MC-X-F13: snap13 read the unit of neither leg
                        # (AttributeError) when a step after one that ended the instance found it still ended
                        continue
                    u = (b or a).unit
                    if isinstance(qa, Hole) or isinstance(qb, Hole):
                        lg = [x for x in pool if x.name == ln][0]
                        adj = AdjMv(i, lg, merge(qa, qb), c, self.step_versions(j, vids))
                        adj.coll = j.coll
                        i.adjs.append(adj)
                        out.append(adj)
                        continue
                    if u is None:
                        continue
                    da = qa.q if qa is not None else 0
                    db = qb.q if qb is not None else 0
                    # L §5.14.3 (round 12b): a version that changes "the places of one of its legs (then even with
                    # δ = 0: the booked movement stays where it was booked, and the change is never silent)"; E §5
                    # step 4 "Record δ ≠ 0, or a leg whose places V changes (δ may be 0)"
                    moved = a is not None and b is not None and \
                        (vkey(a.frm), vkey(a.to)) != (vkey(b.frm), vkey(b.to))
                    if db != da or moved:
                        lg = [x for x in pool if x.name == ln][0]
                        adj = AdjMv(i, lg, qty(db - da, u), c, self.step_versions(j, vids))
                        adj.coll = j.coll
                        adj.made = not prev_ex and ex
                        adj.moved = moved
                        if moved:
                            # the leg's places before V and those V gives it (L §5.14.3 How a settlement leg counts)
                            adj.froms = (vkey(a.frm), vkey(b.frm))
                            adj.tos = (vkey(a.to), vkey(b.to))
                            adj.new_ends = (b.frm, b.to)
                        i.adjs.append(adj)
                        out.append(adj)
                prev, prev_ex = j, ex
            for a in out[made:]:
                at = [c for c, _j in states].index(a.day)
                a.measured = [(c, j.coll.legs) for c, j in states[at - 1:at + 1] if j.coll is not None and j.coll.legs]
    out.sort(key=lambda a: a.order)
    return out


def m_hole_day_steps(self, mi, i, tctx, kds, K, out):
    """E §5 step 1 (tally 2.3, C-4's clause): with t a hole, κ₀ is that hole: a later version that changes the
    instance makes an adjustment whose existence is the hole, and so is a binding over `adjustments` that could hold
    it. The instance's day may be any day of the run, so each version known after S and by K is a step that may fall
    after it: the instance is measured once at S and once at each such step, and a step that changes it (its existence,
    a leg's amount or places) records each changed leg's adjustment, δ where both states are values, its existence
    the day's hole. A hole booking (an amount, a `when` or a refusal) records none, as at a plain day. Under a hole
    law date, the read set decides (law_hole_steps)."""
    S = self.m.S
    steps = [(c, vs) for c, vs in kds if S < c <= K]
    law = getattr(i, 'law', None)
    if isinstance(law, Hole):
        self.law_hole_steps(mi, i, tctx, steps, law, out)
        return
    if any(isinstance(lg.amount, (Hole, TallyError)) for lg in i.legs) or i.err is not None or not steps:
        return
    prev = self.eval_inst(mi, i.env, i.keys, tctx, at_cut=S)
    for c, vids in steps:
        j = self.eval_inst(mi, i.env, i.keys, tctx, at_cut=c)
        if j is None or j.err is not None or prev is None or prev.err is not None:
            prev = j
            continue
        if not self.keys_seen(mi, i.keys, c):
            j.exists = False
        for x in (prev, j):
            if x.exists is x.day:
                # a `when` false at a hole day leaves the day's hole as its existence (inst_body); measured at a step,
                # that state doesn't exist (tally 2.3 review of G1, Q3: a removal)
                x.exists = False
        if isinstance(prev.exists, Hole) or isinstance(j.exists, Hole) or \
                any(isinstance(lg.amount, (Hole, TallyError)) for lg in list(prev.legs) + list(j.legs)):
            prev = j
            continue
        pa = {lg.name: lg for lg in prev.legs} if prev.exists is True else {}
        pb = {lg.name: lg for lg in j.legs} if j.exists is True else {}
        for ln in sorted(set(pa) | set(pb)):
            a, b = pa.get(ln), pb.get(ln)
            da = a.amount.q if a is not None else 0
            db = b.amount.q if b is not None else 0
            moved = a is not None and b is not None and (vkey(a.frm), vkey(a.to)) != (vkey(b.frm), vkey(b.to))
            if da == db and not moved:
                continue
            lg = b or a
            adj = AdjMv(i, lg, qty(db - da, lg.unit), c, self.step_versions(j, vids))
            adj.coll = j.coll
            adj.exists = i.day
            adj.made = a is None
            adj.moved = moved
            if moved:
                adj.froms = (vkey(a.frm), vkey(b.frm))
                adj.tos = (vkey(a.to), vkey(b.to))
                adj.new_ends = (b.frm, b.to)
            # not the instance's own (i.adjs): flows of the move and the walk already read its day's hole
            out.append(adj)
        prev = j


def m_move_read_items(self, mi):
    """The items a move names (its `on`, `at`, `when`, legs, attributes and key domain, through the defs they name):
    the item graph's reach from the move (E §3.1 step 5), the read set of an instance whose law date is a hole (E §5
    step 1; tally 2.3, the lead's P10, H2)."""
    memo = self.m.__dict__.setdefault('_move_reads', {})
    out = memo.get(mi.id)
    if out is not None:
        return out
    E = self.m.checker.edges
    # its key domain too: a key a version enters makes an instance exist (E §5 step 2; n7)
    doms = [getattr(b, 'dom', None) for b in getattr(mi, 'binds', ()) or ()]
    out, stack = set(), [('move', mi.id)] + [
        (d[0], d[1]) if d[0] in ('index', 'kind', 'axis') else ('index', d[2])
        for d in doms if isinstance(d, tuple) and (d[0] in ('index', 'kind', 'axis') or
                                                   (d[0] == 'list' and len(d) > 2 and isinstance(d[2], str)))]
    while stack:
        x = stack.pop()
        if x in out:
            continue
        out.add(x)
        stack.extend(E.get(x, {}))
    memo[mi.id] = out
    return out


def m_version_items(self, vid):
    """The items a version's rows, rules and tables state (an input, a def, a band)."""
    vi = self.m.__dict__.get('_version_items')
    if vi is None:
        vi = {}
        m = self.m
        for qid, inf in m.inputs.items():
            for r in list(inf.rows) + list(getattr(inf, 'part_rows', ())):
                vi.setdefault(r.version.id, set()).add(('input', qid))
        for qid, d in m.defs.items():
            for r in d.givens:
                vi.setdefault(r.version.id, set()).add(('def', qid))
            for vers in d.rules.values():
                for rv in vers:
                    for v in (rv.v, rv.version):
                        if v is not None:
                            vi.setdefault(v.id, set()).add(('def', qid))
        for bid, b in m.bands.items():
            for t in b.tables:
                vi.setdefault(t.version.id, set()).add(('band', bid))
        # a key a version enters into an index or a kind: what makes an instance over it exist (E §5 step 2; tally
        # 2.3, the lead's N1 for an instance a later version brings into being, n7)
        for iid, ix in m.indexes.items():
            for v in getattr(ix, 'added', {}).values():
                if v is not None:
                    vi.setdefault(v.id, set()).add(('index', iid))
        for th in m.things.values():
            for e in th.entries:
                if e.version is not None:
                    vi.setdefault(e.version.id, set()).add(('kind', e.kind))
        m._version_items = vi
    return vi.get(vid, set())


def m_law_hole_steps(self, mi, i, tctx, steps, law, out):
    """E §5 step 1 under a hole law date (tally 2.3, the lead's P10, H2): the instance's read set is the items its
    move names (move_read_items), and a later version makes an adjustment only if it states one of them (E §5 step
    2); then whether it changes the instance isn't known, so each leg's adjustment is the hole, its δ and its
    existence; a version that states none makes none. A booking whose hole isn't the law date's (an amount, a `when`
    or a refusal) records none, as at a plain day."""
    if i.err is not None or any(isinstance(lg.amount, TallyError) or
                                (isinstance(lg.amount, Hole) and not set(lg.amount.qs) <= set(law.qs))
                                for lg in i.legs):
        return
    reads = self.move_read_items(mi)
    for c, vids in steps:
        hit = sorted(v for v in vids if self.version_items(v) & reads)
        if not hit or not self.keys_seen(mi, i.keys, c):
            continue
        j = self.law_hole_inst(mi, i, tctx, c)
        if j is None or j.err is not None or j.exists is False:
            continue
        for lg in j.legs:
            adj = AdjMv(i, lg, law, c, hit)
            adj.coll = j.coll
            adj.exists = i.day
            out.append(adj)


def m_law_hole_inst(self, mi, i, tctx, c):
    """A hole `at`'s instance measured at cut c (C-4's clause): its body with the law date's hole, which the
    instance's existence is."""
    inst = Inst(mi, i.keys, i.env)
    inst.coll = _coll()
    inst.law = i.law
    inst.day = i.law
    self.stack.append(inst.coll)
    try:
        try:
            if not self.keys_seen(mi, i.keys, c):
                inst.exists = False
                inst.legs = []
                return inst
            b = self.inst_body(mi, i.env, inst, tctx.but(cut=c, law=i.law), True)
            inst.exists, inst.legs, inst.attrs, inst.forp, inst.fulfils = b
        except TallyError as e:
            if isinstance(e, LoadError) or load_now(e):
                raise
            inst.err = e
    finally:
        self.stack.pop()
    return inst


def m_step_legs(self, i, prev, j):
    """The legs a step re-measures, one per name: the booked instance's, the previous state's and this step's, each
    taken where its places are first known. A state that didn't exist has none; one whose `when` is a hole has its
    legs, so the step that ends it records its hole (E §5 step 3: δ = −A_previous)."""
    out = {}
    for lg in list(i.legs or ()) + list(prev.legs or ()) + list(j.legs or ()):
        if lg.name not in out:
            out[lg.name] = lg
    return list(out.values())


def m_adjust_made(self, i, lg, delta, c, j, vids, out, err=None):
    """An adjustment of leg lg at step c whose δ is unknown (a hole) or refused (err) (E §5 steps 3-4, tally 2.1.2)."""
    adj = AdjMv(i, lg, delta, c, self.step_versions(j, vids) if j.coll is not None else sorted(vids))
    adj.coll = j.coll
    adj.err = err
    i.adjs.append(adj)
    out.append(adj)


def m_keys_seen(self, mi, keys, c):
    m = self.m
    for b, k in zip(mi.binds, keys):
        d = b.dom
        if d[0] == 'index':
            if not m.indexes[d[1]].visible(k, c):
                return False
        elif d[0] == 'kind' and isinstance(k, Thing) and k.name in m.things:
            if not m.thing_seen(m.things[k.name], c):
                return False
    return True


def m_step_versions(self, j, vids):
    read = set()
    for r in j.coll.rows.values():
        v = getattr(r, 'version', None)
        if v is not None:
            read.add(v.id)
    # a rule is a fact of the version that holds it, as a row is (E §3.2; tally 2.3.2, R5)
    read.update(v for _i, v in j.coll.rules or ())
    hit = sorted(v for v in vids if v in read)
    return hit or sorted(vids)


def m_settle(self, adjs, ctx):
    """Link settlements and waivers to their adjustments (E §5 step 5)."""
    # each adjustment is linked once, whether by a move's own flows (its adjustments only) or by the whole pass
    adjs = [a for a in adjs if not getattr(a, '_linked', False)]
    if not adjs:
        return
    # marked first, so a settlement whose own reads settle these adjustments doesn't link them again
    for a in adjs:
        a._linked = True
    # tally 2.1.2 (issue #44): every link and its sign first, then the links, all or nothing: a settlement leg refused
    # (RUN-RECORD) links none and leaves the adjustments unlinked, so every read that settles them meets the same
    # refusal (E §3.2: a read's answer doesn't depend on the read before it); they were left linked with no settlement,
    # and a later read took the HOLE-CHANGED hole
    try:
        links = self.settle_links(adjs, ctx)
    except Exception:
        for a in adjs:
            a._linked = False
        raise
    for a, s, legs in links:
        s.settles = a
        if legs is None:
            a.waived = True
            a.settled.append((s, 0, Num(0)))
            continue
        for sign, amt in legs:
            a.settled.append((s, sign, amt))


def m_settle_links(self, adjs, ctx):
    """(adjustment, settling movement, [(sign, amount)] per leg, or None for a waiver), for each settlement and waiver
    of adjs (E §5 step 5)."""
    m = self.m
    byid = {a.id: a for a in adjs}
    links = []
    for mi in self.plan_moves():
        if mi.decl.fulfils is None:
            continue
        for s in self.settle_candidates(mi, adjs, ctx):
            if s.exists is not True or s.err is not None:
                continue
            f = s.fulfils
            if not isinstance(f, Mv) or f.id not in byid:
                continue
            a = byid[f.id]
            if not m.kind_legs(s.kind):
                links.append((a, s, None))
                continue
            links.append((a, s, [(settle_sign(lg, a, s), lg.amount) for lg in s.legs]))
    # observed rows that settle an adjustment, named adjustments[m[keys].leg, V] (L §5.14.3, §5.19)
    named = {}
    for o in self.observations(ctx):
        f = o.fulfils
        if isinstance(f, tuple) and f[0] == 'adj':
            _, mid, kv, leg, vid = f
            iid = '%s[%s]' % (mid, ', '.join(key_text(k) for k in kv)) if kv else mid
            named.setdefault((iid, leg, vid), []).append(o)
    if named:
        groups = same_groups(m, ctx)
        by_id = None
        for a in adjs:
            for vid in a.vids:
                # rows stated same are one movement (L §5.19 One movement on two statements), so one settlement:
                # counted once, its amount the disagreement's hole (HOLE-SAME) where the rows disagree
                for o, _ in once_obs(m, named.get((a.inst.id, a.leg.name, vid), ()), ctx):
                    # one adjustment of a step of several versions, named by each of them (E §5 step 4)
                    if not o.legs:
                        links.append((a, o, None))
                        continue
                    h = None
                    if o.id in groups:
                        if by_id is None:
                            by_id = dict((x.id, x) for x in self.observations(ctx))
                        others = [by_id[y] for y in groups[o.id] if y != o.id and y in by_id]
                        h = same_obs_differ(o, others, m=self.m)
                    links.append((a, o, [(settle_sign(lg, a, o), h if h is not None else lg.amount)
                                         for lg in o.legs]))
    return links


def settle_sign(lg, a, s):
    """The sign of a settlement leg (E §5 step 5, round 12): +amount "when it runs the adjusted leg's way, out of its
    from or into its to", -amount "when it runs the other way, out of its to or into its from"; "a settlement leg that
    touches neither of the adjusted leg's places is refused (RUN-RECORD)"."""
    if lg.unit is not None and a.leg.unit is not None and lg.unit != a.leg.unit:
        raise LoadError('LOAD-UNIT', 'settlement %s of %s is in %s, not %s' % (s.id, a.id, lg.unit, a.leg.unit),
                        getattr(getattr(s, 'row', None), 'loc', None))
    if getattr(a, 'moved', False):
        # L §5.14.3 How a settlement leg counts: "For a change of places, the leg's places are both those it had
        # before V and those V gives it, so a settlement leg between two of its `to` places, or between two of its
        # `from` places, runs both ways and counts 0 ... A version that turns a leg round, a place its `from` on one
        # side and its `to` on the other, gives settlement legs no sign: they are refused (RUN-RECORD)"
        froms, tos = set(a.froms), set(a.tos)
        if froms & tos:
            raise refuse('RUN-RECORD', 'settlement %s of %s: the leg is turned round' % (s.id, a.id))
        f, t = vkey(lg.frm), vkey(lg.to)
        fwd = f in froms or t in tos
        back = f in tos or t in froms
        if fwd and back:
            return 0
        if fwd:
            return 1
        if back:
            return -1
        raise refuse('RUN-RECORD', 'settlement %s of %s touches neither place of its leg' % (s.id, a.id))
    f, t = vkey(lg.frm), vkey(lg.to)
    af, at = vkey(a.leg.frm), vkey(a.leg.to)
    if f == af or t == at:
        return 1
    if f == at or t == af:
        return -1
    raise refuse('RUN-RECORD', 'settlement %s of %s touches neither place of its leg' % (s.id, a.id))


# last, so that walk, which evaluate imports, finds this module whole when moves is imported first (a joint
# model's member load reaches it through loader.check_part_rows; STOP-REPORT 1 of T's re-run, pick P37)
from .evaluate import carry_hole, field_holes, FOUND  # noqa: E402
