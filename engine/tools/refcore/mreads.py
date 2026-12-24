"""Writer 3's reads (L §5.10, §5.14, §5.14.1, §5.19; E §4.2-§4.3, §6): places and movements as values, their
fields, bindings over event kinds and observed inputs, bal, flows, value, covered, gap, observed, unit.

Installed as Engine methods (`m_<name>` -> `<name>`).
"""
import copy
import datetime
from fractions import Fraction

from . import units as U
from . import hulls as H
from .dates import Period, ONE_DAY, next_day, END
from .errors import TallyError, NeedsAxis, Refusal, LoadError, Unspecified, NotYet, NotRun, load_now, at_run
from .evaluate import member_owns, member_moves, move_owner, carry_hole, imprecise_hole, env_txt
from .model import Span, _kv, key_text, Undecided
from .values import (Num, Money, Int, Hole, Thing, Mv, Iv, Rec, Text, Key, NONE, CURRENCIES, fmt,
                     fmt_hole, vkey, day_text)
from .moves import (item_in_world, Inst, ObsMv, AdjMv, PadMv, qty, unit_of_value, day_lo, day_hi, merge, order_key,
                    same_groups, same_lines, once_obs, same_obs_differ, day_set, as_planned, AS_PLANNED, unrun)
from .walk import K_end, K_start, K_before, kday, add_q, St, dec_move, moved_by
from .courses import on_course, last_of
from .openpay import due_days, way, without


def install(E):
    for name, fn in list(globals().items()):
        if name.startswith('m_'):
            setattr(E, name[2:], fn)


def refuse(code, msg):
    return at_run(code, msg)


def reads_var(node, var):
    from .node import walk
    for x in walk(node):
        if x.k == 'name' and getattr(x, '_r', None) == ('var', var):
            return True
        if x.k == 'name' and x.id == var and getattr(x, '_r', None) is None:
            return True
    return False


# -- places and movements as values ----------------------------------------------------------------------------------

def m_e_place(self, n, env, ctx):
    """A place by its id, or a keyed place at keys (L §5.10): its thing."""
    m = self.m
    pi = m.places[n._r[1]]
    if not pi.binds:
        return Thing(pi.things[()].name)
    keynodes = n.keys if n.k == 'index' else []
    keys, hole = self.key_values(pi, keynodes, n._convs, env, ctx)
    if hole is not None:
        return hole
    t = pi.things.get(tuple(_kv(k) for k in keys))
    if t is None:
        raise refuse('RUN-KEY', '%s[%s] is not a place' % (pi.id, ', '.join(key_text(k) for k in keys)))
    return Thing(t.name)


def m_e_moveref(self, n, env, ctx):
    """A movement instance by its move and keys (L §2.5)."""
    m = self.m
    mi = m.moves[n._r[1]]
    keys = self.move_keys(mi, n, n._convs, env, ctx)
    if isinstance(keys, Hole):
        return keys
    inst = self.find_inst(mi, keys, ctx)
    iid = '%s[%s]' % (mi.id, ', '.join(key_text(k) for k in keys)) if keys else mi.id
    if inst is None:
        return Mv(iid, None)
    return inst.mv()


def m_move_keys(self, mi, r, convs, env, ctx):
    """The keys a reference r to a move states, a hole where one is; one at a stepped range's position names the member
    it equals (L §2.5)."""
    keys = []
    benv = {}
    for kn, conv, b in zip(r.keys if r.k == 'index' else [], convs, mi.binds):
        if conv[0] == 'lit':
            k = conv[1]
        else:
            k = self.ev(kn, env, ctx)
            if isinstance(k, Hole):
                return k
            if not isinstance(k, Mv):
                k = self.to_key(k, conv, b.dom, kn)
        if b.dom[0] == 'range':
            k = self.range_member(k, b, benv, ctx, kn)
            if isinstance(k, Hole):
                return k
        benv[b.var] = k
        keys.append(k)
    return keys


def m_e_obsrow(self, n, env, ctx):
    qid, rid = n._r[1], n._r[2]
    for o in self.observations(ctx):
        if o.row.inf.id == qid and o.row.key == rid:
            self.cur.rows[o.row.sid] = o.row
            return o.mv()
    return NONE


def m_mv_record(self, v, ctx):
    """The record behind a movement value at the context's timeline: a decision's run in the walk. A movement named by
    its id only (a row's ref to a movement, a batch's label) is found by its id at the context's cut."""
    src = v.src
    if src is None:
        src = self.mv_by_id(v.id, ctx)
        if src is None:
            return None
    if isinstance(src, Inst) and src.decision and not getattr(src, 'ran', False) and isinstance(src.day, Hole):
        # a decision whose day is a hole never runs: never waited for, its fields read where the plan has them,
        # else its hole (hole_day_dec_body; E §4.2 step 3; tally 2.3, the lead's P10, H1)
        return src
    if isinstance(src, Inst) and src.decision and not getattr(src, 'ran', False):
        w = ctx.walk if ctx.walk is not None else None
        run = None
        while w is not None and run is None:
            run = w.decs.get(src.id)
            w = w.base
        if run is None:
            if ctx.walk is not None:
                raise refuse('RUN-ORDER', 'decision %s is read before it has run' % src.id)
            run = self.main_walk(ctx, last_of(src.day)).decs.get(src.id)
        if run is None:
            return src
        return run
    return src


def m_not_known_yet(self, v, src, ctx):
    """Whether an adjustment v is read at a cut that doesn't know its version: its reader, an ask or a movement that
    binds adjustments itself, finds no such instance (L §4.5, §5.14; tally 2.3.2, rulings 72 and 80). What the walk
    books for one, its settlement or a movement keyed by it, reads it from the walk's own list (Mv.listed)."""
    return isinstance(src, AdjMv) and not v.listed and isinstance(src.day, datetime.date) \
        and isinstance(ctx.cut, datetime.date) and src.day > ctx.cut


def m_mv_by_id(self, mid, ctx):
    """The record of the movement with id mid at the context's cut: a move's instance, or an observation; None when
    the cut sees none (writer 11: a row's ref to a movement, L §3.1 `key K` of an event kind)."""
    name = mid.split('[', 1)[0]
    mi = self.m.moves.get(name)
    if mi is not None:
        insts = self.decision_instances(mi, ctx) if mi.decision else self.move_instances(mi, ctx)
        for inst in insts:
            if inst.id == mid:
                return inst
        return None
    for o in self.observations(ctx):
        if o.id == mid:
            return o
    return None


def world_of(ctx):
    """What makes a context another world than a walk's: its pins, axes, wording and scenario, not its cut."""
    return ctx.pins, ctx.axes, ctx.wording, ctx.world


def m_refusals_seen(self, ctx, day=None):
    """Whose refused legs this evaluation sees (L §8 What a result reads; E §3.2, §3.3): (walk, point), the walk's
    refusals before the point, or all it has made so far (None). A running read sees its walk's; a movement the walk
    it is booked in, as far as its own booking (Engine.sees, which the walk sets); the plan pass none, (None, None); an
    ask the finished walk's. A movement that reads through another world's `as if` sees none: nothing of that world has
    been walked (tally 2.3.2, ruling 26)."""
    if ctx.walk is not None:
        w, point = ctx.walk, ctx.wp if ctx.wp is not None and ctx.wp[1] == 3 else None
    elif self.sees is not None:
        w, point = self.sees
    else:
        return self.ask_walk(ctx, day), None
    return (w, point) if w is None or world_of(w.tctx) == world_of(ctx) else (None, None)


def m_keep_legs(self, legs, ctx):
    """What the plan pass read as planned, for Walk.reread: the legs of the world it plans."""
    if self.sees is AS_PLANNED and world_of(ctx) == self.plan_world:
        self.cur.legs = (self.cur.legs or frozenset()).union(legs)


def m_sees_key(self, ctx):
    """What a cell that reaches a leg adds to its memo key: how many refused legs its reader sees, and in which walk.
    A walk only adds to them as it goes, so the count says which; the asks, which see them all, share one cell."""
    if ctx.walk is None and self.sees is None:
        return ()
    w, point = self.refusals_seen(ctx)
    n = w.refusals(point) if w is not None else 0
    return ('as booked', id(w), n) if n else ('as planned',)


def m_leg_refused(self, iid, leg, ctx, day=None):
    """The refusal of a leg the walk refused (RUN-PLACE, RUN-LIFESPAN), or None: "every read of the refused leg
    itself" is refused (E §4.2 step 5), for the readers that see it (m_refusals_seen). day: the movement's."""
    w, point = self.refusals_seen(ctx, last_of(day))
    if w is None:
        self.keep_legs({(iid, leg)}, ctx)
        return None
    err, c = w.refusal(iid, leg, point)
    if c is not None:
        # a read of the refused leg rests on what its refusal read (L §8.2 l.2248; tally 2.2.1 P35, B1)
        self.cur.merge(c)
    return err


def m_ask_walk(self, ctx, day=None):
    """The finished walk of an ask's timeline, or None where nothing moves; on a course, as far as day. A walk that
    failed on a day has refused what it refused before it."""
    if not self.m.places and not self.m.moves:
        return None
    self.fan_for(ctx, day)
    if on_course(ctx):
        return self.course_walk(ctx, day, failed=True)
    try:
        return self.main_walk(ctx)
    except TallyError:
        return self.walks.get(('walk',) + self.wkey(self.tctx(ctx)))


def m_fan_for(self, ctx, day):
    """The walk reads an axis this reader gives no option of, and refuses a leg under one: what is computed from a leg
    rests on the walk that books it, so the line is answered under each option (L §5.5, §8; tally 2.3.2). Where no
    option refuses a leg, what the reader takes is the plan's, the same under each."""
    ax = next((x for x in getattr(self.m, 'walk_axes', ()) if ctx.axis(x) is None), None)
    if ax is None:
        return
    key = ('option refuses', ax, self.wkey(self.tctx(ctx)), day if on_course(ctx) else None)
    out = self.run_cache.get(key)
    if out is None:
        out = False
        for o in self.m.axes[ax].options:
            c = ctx.but(axes=tuple(sorted(ctx.axes + ((ax, o),))))
            try:
                w = self.ask_walk(c, day)
                out = out or w is not None and w.refusals() > 0
            except NeedsAxis:
                out = True
        self.run_cache[key] = out
    if out:
        raise NeedsAxis(ax)


def m_walk_at(self, ctx, d, key):
    """The main walk for a balance at the instant key of day d. On a course the start of d is the walk through the day
    before, with d's start readings and the changes known on d, where it has any (L §5.16)."""
    from .walk import K_start
    if not on_course(ctx) or key != K_start(d):
        return self.main_walk(ctx, d)
    w = self.main_walk(ctx, d - ONE_DAY)
    if w.running or w.done >= d or not any(a[0][1] <= 0 for a in w.sched.get(d.toordinal(), ())) and \
            not any(c == d <= ctx.cut for c, _vs in self.known_dates()):
        return w
    w = self.prefix_walk(ctx, d - ONE_DAY, course=True, start=d)
    if w.failed is not None:
        raise w.failed
    return w


def m_prefix_walk(self, ctx, day, course=False, start=None):
    """The walk of a timeline from S up to `day`, booking only the plans dated on or before it (E §4.1, §4.2): what
    invariant 3 compares (walk.m_inv3), and a course's walk (courses.m_course_walk). Kept per day; a walk to a later
    day serves an earlier one. start: the next day, whose start readings alone it takes too, a walk of its own."""
    from .walk import Walk
    from .evaluate import Coll
    tctx = self.tctx(ctx)
    wk = own = ('walk',) + self.wkey(tctx)
    if start is not None:
        wk += ('start', start)
    pws = self.__dict__.setdefault('prefix_walks', {})
    best = None
    for (k, upto), pw in pws.items():
        if k == wk and upto >= day and (best is None or upto < best[0]):
            best = (upto, pw)
    if best is not None:
        return best[1]
    m = self.m
    end = min(day, m.E)
    # a course's walk reads a movement on its day, so it goes on from where an earlier read stopped
    old = next((x for x in pws.items() if x[0][0] == wk and x[1].failed is None), None) if course else None
    w = Walk(self, tctx, m.S, m.E if course else end) if old is None else pws.pop(old[0])
    prev = getattr(self, '_body_upto', None)
    self._body_upto = None if course else day
    c = Coll()
    self.stack.append(c)
    w.running = True
    if course:
        self.walks[own] = w     # a plan's body that reads the walk reads this one, as it does the main walk
    deciding, self.deciding = self.deciding, set()
    try:
        if old is None:
            w.prepare()
        w.run_to(end)
        if start is not None:
            w.start_day(start)
    except TallyError as e:
        w.failed = e
    finally:
        w.running = False
        self.stack.pop()
        self._body_upto, self.deciding = prev, deciding
        if course:
            del self.walks[own]
    pws[(wk, day)] = w
    return w


def _ntxt(n):
    from .evaluate import _ntxt as f
    return f(n)


def m_mv_field(self, n, env, ctx):
    """`s.cash`, `s.day`, an attribute, `a.adjusts`, `a.change` (L §5.14, §5.14.3)."""
    v = self.ev(n.obj, env, ctx)
    if isinstance(v, Hole):
        return v
    if v is NONE:
        # the read that gave none, as an observed row's id (L §8.4; tally 2.1.8 #169-l)
        raise refuse('RUN-NONE', '%s is none here: a field read of it' % env_txt(n.obj, env))
    if not isinstance(v, Mv):
        raise refuse('LOAD-FIELD', '%s is not a field of %s' % (n.name, fmt(v)))
    src = self.mv_record(v, ctx)
    if src is None or self.not_known_yet(v, src, ctx):
        # a field read of an instance that doesn't exist is refused (L §5.14 existence, §8.4; tally 2.3.1 R6, C-2)
        raise refuse('RUN-NONE', '%s doesn\'t exist: a field read of it' % v.id)
    what = n._r[1]
    sh = None
    name = n.name
    if what != 'day' and unrun(v) and src is v.src and ctx.walk is None and self.main_walk(ctx, last_of(src.day)).running:
        # read where the walk is being laid out: a day, or a domain, that waits for what the decision does
        raise not_run(src.id)
    identity = isinstance(src, AdjMv) and (what == 'day' or (what == 'attr' and name == 'adjusts'))
    if identity:
        pass    # fixed by the adjustment's identity: V.known, the instance and its leg (E §5 step 4)
    elif what == 'day' and getattr(src, 'day_coll', None) is not None:
        self.cur.merge(src.day_coll)
    elif src.coll is not None:
        self.cur.merge(src.coll)
    if isinstance(src, (Inst, AdjMv)) and not src.decision and not identity:
        self.shown_by_now(src.day_coll if what == 'day' and isinstance(src, Inst) else src.coll, ctx)
    for r in getattr(src, 'reg', None) or ():
        # a binding that counts a pad lists it (L §8.2's `pad:` row; tally 2.2.1, #237)
        self.reg(r)
    if getattr(src, 'err', None) is not None and not identity:
        # a refused adjustment refuses its change and its remainder, never its identity, so a binding's `where` that
        # reads `a.adjusts` or `a.day` takes it or leaves it out (E §5 step 5; tally 2.1.2, issue #34, T's
        # STOP-REPORT on g11/adjust: the identity read refused, and with it every move bound over adjustments)
        raise src.err
    if what == 'leg' and isinstance(src, Inst) and ctx.walk is None and ctx.wp is None and self.sees is None and \
            getattr(src, 'status', None) in ('past', 'plan'):
        # a leg the walk books is read with the axes the walk read to book it, so the read fans out over them (L §5.5
        # Fan-out; tally 2.1.8 R13, #169-k); a leg the walk refused is refused below (leg_refused)
        # building the walk to learn its axes reads other movements' days and amounts, none of them the value's
        # (E §10; tally 2.1.8 P50: b2_reads c3 listed pay's v:dom under an explain of xs)
        saved_tr = (self.trace_stack, self.tracing)
        self.trace_stack, self.tracing = [], False
        try:
            w = self.ask_walk(ctx, last_of(src.day))
        finally:
            self.trace_stack, self.tracing = saved_tr
        for lg in (src.legs if w is not None else ()):
            if lg.name != name:
                continue
            for p in (lg.frm, lg.to):
                if not isinstance(p, Thing) or p.name not in self.m.things:
                    continue
                u = lg.unit or self.m.place_unit(self.m.things[p.name]) or '*'
                log = w.logs.get((p.name, u))
                if log is None:
                    continue
                at = [j for j, e in enumerate(log.ents) if getattr(e.mv, 'id', None) == src.id]
                if at:
                    # what the walk read to book it there: the axes only, not the place's register
                    c = w.cum(log, at[-1])
                    if c is not None:
                        self.cur.axes |= c.axes
    if what in ('day', 'leg') and isinstance(src, (ObsMv, Inst)):
        # L §5.19 One movement on two statements: where rows stated same disagree on an amount or a day, "a read of
        # the movement away from its places (its leg's amount ... through a binding) is the disagreement's hole,
        # HOLE-SAME, naming both rows"
        if what == 'day':
            h = self.same_rows_hole(src, None, ctx, 'day')
            if h is not None:
                return h
        else:
            # per fact (tally 2.2.1 P36, Q3): the leg's amount and its day, each its own hole where the rows differ
            sh = (self.same_rows_hole(src, name, ctx, 'amount'), self.same_rows_hole(src, name, ctx, 'day'))
    if what == 'day' and isinstance(src, Inst) and isinstance(src.exists, Hole):
        # an existence that is a hole: a field read of the instance is that hole (L §5.14; tally 2.3.1 statement F
        # (a), N5)
        return Hole(src.exists.qs)
    if what == 'day':
        if isinstance(src, Inst) and (src.exists is False or getattr(src, 'status', None) == 'none'):
            # `.day` included (L §5.14 existence; tally 2.3.1 R6, gate review 8); an instance a later version made
            # exist exists as known now, its day its own, as its legs read (made_to_exist_leg; E §5 step 1; one
            # instance, one answer: g2/i3_later d2 beside x2 false)
            if not src.decision and due_days(src) is not None and self.changes_of(src, ctx):
                return src.day
            raise refuse('RUN-NONE', '%s doesn\'t exist: a field read of it' % v.id)
        return src.day
    if what == 'fulfils':
        f = src.fulfils
        if f is None and isinstance(src, ObsMv):
            # rows stated same are one movement, its fulfils stated on either row (L §5.19, §6.1 "read from both
            # sides together"; tally 2.3.1 P32 N1: s1_same's n2)
            f = next((x.fulfils for x in self.same_others(src, ctx) if getattr(x, 'fulfils', None) is not None),
                     None)
        if f is None:
            return NONE
        if isinstance(f, tuple):
            # the name: its move and keys, never the instance's existence (L §5.19; tally 2.3.1 rulings 22, P1-C6): a
            # field read through it is a field read of the instance (§5.14), refused where it doesn't exist
            return Mv('%s[%s]' % (f[1], ', '.join(key_text(k) for k in f[2])) if f[2] else f[1])
        return f
    if what == 'leg':
        for lg in src.legs:
            if lg.name == name:
                if isinstance(lg.amount, TallyError):
                    raise lg.amount
                # whether the walk refused the leg is no read of its value: what building the walk reads (the plans'
                # amounts and days) isn't listed under an explain of it (E §10; tally 2.1.8 P50, group 4's fix
                # review: s6_reads_agree s4 listed d_p and amt)
                saved_tr = (self.trace_stack, self.tracing)
                self.trace_stack, self.tracing = [], False
                try:
                    err = self.leg_refused(src.id, name, ctx, src.day)
                finally:
                    self.trace_stack, self.tracing = saved_tr
                if err is not None:
                    raise err
                rec = lg.rec()
                if sh is not None and (sh[0] is not None or sh[1] is not None):
                    rec = Rec([(k, (sh[0] if k == 'amount' and sh[0] is not None else
                                    sh[1] if k == 'day' and sh[1] is not None else v)) for k, v in rec.fields])
                if isinstance(src, ObsMv):
                    # an observation's leg read through a binding prints as its row (E §10 l.472; P24 F-2, #169;
                    # tally 2.1.8 P42, group 4's review: whatever other asks run)
                    self.trace_obs_row(src.row, rec)
                return rec
        if src.exists is False or getattr(src, 'status', None) == 'none':
            for a in reversed(self.changes_of(src, ctx) if isinstance(src, Inst) and not src.decision and
                              due_days(src) is not None else ()):
                if a.leg.name == name:
                    # a payment its rule no longer makes asks for nothing, between the places it was for (L §5.14.3)
                    return Rec([('from', a.leg.frm), ('to', a.leg.to), ('amount', qty(0, a.leg.unit)), ('day', src.day)])
            raise refuse('RUN-NONE', '%s doesn\'t exist: a field read of it' % v.id)
        h = _body_hole(src)
        if h is not None:
            return h
        raise refuse('LOAD-FIELD', '%s is not a field of %s' % (name, v.id))
    if what == 'attr':
        if name in src.attrs:
            if isinstance(src.attrs[name], TallyError):
                # a refused adjustment's change (tally 2.1.2, issue #34)
                raise src.attrs[name]
            legs = getattr(src, 'attr_legs', {}).get(name)
            if on_course(ctx) and not legs and isinstance(src, (ObsMv, Inst)):
                self.refusals_seen(ctx, last_of(src.day))       # as a leg's read, so the two count alike (L §5.16)
            if legs:
                w, point = self.refusals_seen(ctx, last_of(src.day))
                if w is not None:
                    return w.attr(src, name, point)
                self.keep_legs(legs, ctx)
            return src.attrs[name]
        if src.exists is False or getattr(src, 'status', None) == 'none':
            # as a leg's read (L §5.14 existence: a field read of an instance that doesn't exist)
            raise refuse('RUN-NONE', '%s doesn\'t exist: a field read of it' % v.id)
        h = _body_hole(src)
        if h is not None:
            return h
        raise refuse('RUN-DOMAIN', '%s is not a field of %s' % (name, v.id))
    raise NotYet('the field %s of a movement' % name)


def m_shown_by_now(self, coll, ctx):
    """What a decision reads of a planned movement or a change rests on no outcome that shows after its day, but one its
    own rule supposes: refused where it is read, whatever way leads to it (L §5.16)."""
    dec = ctx.decision() if self.asking is None and coll is not None else None
    if dec is None:
        return
    late = [e[1:3] for e in coll.reg if e[0] == 'drawn' and e[1] > dec[0] and e[3] <= dec[1]]
    if late:
        law, org = min(late)
        raise refuse('RUN-FUTURE', 'a decision on %s reads the sample of %s at %s, after its day' % (dec[0], org, law))


def m_same_others(self, o, ctx):
    """The other movements of o's group stated same, observed rows and planned instances, in the group's order."""
    g = same_groups(self.m, ctx).get(getattr(o, 'id', None))
    if not g:
        return []
    idx = dict((x.id, x) for x in self.observations(ctx))
    if any(y not in idx for y in g):
        # a planned side: its instance (L §6.1, §8.1 HOLE-SAME `<row or instance>`; #219)
        for i in self.plan_insts(ctx):
            if i.id in g:
                idx.setdefault(i.id, i)
    return [idx[y] for y in g if y != o.id and y in idx]


def m_same_in_span(self, x, sp, ctx):
    """Whether a movement of a group stated same is in span sp, read from every side (L §6.1 l.1797, "by every read of
    either"; tally 2.2.1 P43 S2): the day is read for membership only. None where every day every side can take lies
    inside the span, or every one outside (x's own day decides; the other facts answer), else the day's hole by S1.
    Either way the read holds every side's day reads."""
    others = self.same_others(x, ctx)
    if not others:
        return None
    # every side's day reads, its own among them (L §8.2; P48: h10 f2d lists pinned: d2)
    for y in [x] + others:
        self.same_fact_reads(y, None, 'day')
    days = [x.day] + [y.day for y in others]
    if any(isinstance(d, Hole) for d in days):
        return self.same_rows_hole(x, None, ctx, 'day')
    sets = [day_set(d) for d in days]
    if any(z is None for z in sets):
        return None
    ins = set(sp.contains(d) for z in sets for d in z)
    if len(ins) == 1:
        return None
    h = self.same_rows_hole(x, None, ctx, 'day')
    if h is None:
        # one window on every side, across the span's end: that window's hole (L §4.4)
        w = next(d for d in days if isinstance(d, Iv))
        h = imprecise_hole(w, 'the day of %s' % x.id)
    return h


def m_same_fact_reads(self, y, leg, fact):
    """What another side gave for the one fact read (tally 2.2.1 P43 S3, the register per fact): its day's reads, its
    leg's amount's, or, for a read of the whole movement, all it read."""
    if self.cur is None:
        return
    c = None
    if fact == 'day':
        c = getattr(y, 'day_coll', None)
    elif fact == 'amount':
        lg = next((g for g in getattr(y, 'legs', ()) if g.name == leg), None)
        c = getattr(lg, 'coll', None) if lg is not None else None
    if c is None and (fact is None or not isinstance(y, Inst)):
        c = getattr(y, 'coll', None)
    if c is not None:
        self.cur.merge(c)


def m_same_rows_hole(self, o, leg, ctx, fact=None):
    """The HOLE-SAME of an observed row whose same group's other observed rows disagree with it on a leg's amount or
    day (on leg alone, where given; on fact alone, 'amount' or 'day', where given), else None (L §5.19, L §8.1's form;
    moves.same_obs_differ). The read is of both sides: it holds the other rows' reads for that fact (L §8.2; tally
    2.2.1 P35, B2; P43 S3)."""
    others = self.same_others(o, ctx)
    for x in others:
        self.same_fact_reads(x, leg, fact)
    return same_obs_differ(o, others, leg, m=self.m, fact=fact) if others else None


def _body_hole(src):
    """A hole movement whose body wasn't evaluated (its law date or its existence a hole, L §5.14): a read of its
    legs or attributes is that hole (L §5.14 "A hole day or when makes a hole movement")."""
    for x in (getattr(src, 'exists', None), getattr(src, 'law', None), getattr(src, 'day', None)):
        if isinstance(x, Hole):
            return Hole(x.qs)
    return None


def m_mv_kind_in(self, v, kind, ctx):
    src = v.src
    if src is None:
        # writer 12 (F-1): a movement value with no record (a row's attribute naming a movement, moves._obs_attr; a
        # batch label) is the movement of that id as an ask finds it, at the reader's cut (mv_by_id; L §3.1 `key K`, a
        # movement a thing of its event kind, §5.7); one the cut doesn't see is in no kind
        src = self.mv_by_id(v.id, ctx)
    if src is None:
        return False
    return src.kind in self.m.kinds[kind].subtree(self.m)


# -- bindings over kinds, event kinds and observed inputs (L §5.6, §5.7, §5.19) -------------------------------------

def m_bind_each(self, b, env, ctx):
    """The members of a binding with their status: [(value, True | Hole)], or a Hole (an unknown domain)."""
    m = self.m
    dom = b._dom
    if dom[0] in ('event', 'obs'):
        return self.movement_members(b, env, ctx, defer=True)
    if dom[0] == 'kind' and ((b.on is not None and reads_var(b.on, b.var)) or
                             (b.over is not None and reads_var(b.over, b.var))):
        kind = dom[1]
        things = [t for t in m.things.values() if m.thing_seen(t, ctx.cut) and m.thing_in(t.name, kind) and
                  member_owns(m, b, t)]
        things.sort(key=lambda t: self.safe_order_key(t, kind, ctx.cut))
        out = []
        colls = {}
        for t in things:
            e2 = dict(env)
            e2[b.var] = Thing(t.name)
            c = self.push()
            try:
                ok = self.alive_test(b, e2, ctx, t, kind)
            except Undecided as w:
                # L §5.11: a thing whose life the text leaves open: an unknown member
                ok = w.hole()
            except TallyError as e:
                # refused at this member only (L §8.4): its tuple is refused, the others stand
                if isinstance(e, LoadError) or load_now(e) or not isinstance(e, Refusal):
                    raise
                ok = e
            finally:
                self.stack.pop()
            if ok is False:
                self.cur.merge(c)
                continue
            colls[t.name] = c
            out.append((Thing(t.name), ok if isinstance(ok, (Hole, TallyError)) else True))
        b._colls = colls
        return out
    b._unknown = None
    vals, hole, past = self.bind_values(b, env, ctx)
    if hole is not None:
        return hole
    unknown = getattr(b, '_unknown', None) or {}
    return [(v, unknown.get(getattr(v, 'name', None), True)) for v in vals]


def m_alive_test(self, b, env, ctx, t, kind):
    m = self.m
    if b.on is not None:
        d = self.ev(b.on, env, ctx)
        if isinstance(d, Hole):
            return d
        if d is NONE:
            return False
        d = self.date_of(d, 'the day of a binding')
        return m.alive_on(t, kind, d, ctx.cut, getattr(b, '_owner', None))
    sp = self.span_value(b.over, env, ctx)
    if isinstance(sp, Hole):
        return sp
    return m.alive_over(t, kind, sp, ctx.cut, getattr(b, '_owner', None))


@as_planned
def m_movements_of(self, dom, ctx, owner=None, listing=None):
    """Every movement a binding over an event kind (or an observed input) ranges over at the timeline, in movement
    order: plans (left-out ones too, not the modelled past), observations, adjustments, pads, decisions. Inside a
    member (owner), that member's movements only, and the same lines it states (L §6.1: "A member is closed. A
    member's items mean what they mean alone"; the migrator's F-k)."""
    m = self.m
    restrict = getattr(self, '_adj_restrict', None)
    if restrict is not None and dom[0] == 'event' and 'adjustments' in m.kinds[dom[1]].subtree(m):
        # a settlement move's instances bound to the adjustments being settled (moves.settle_candidates)
        out = [a for a in restrict if a.kind in m.kinds[dom[1]].subtree(m)]
        out.sort(key=lambda x: (day_lo(x.day) or END, order_key(x.order)))
        return out
    lo, hi = span = self.day_span if self.day_span is not None and on_course(ctx) else (None, None)
    key = ('mvs', dom, self.wkey(ctx), ctx.unc, id(ctx.walk) if ctx.walk is not None else None, ctx.wp, owner, span,
           listing_tag(listing)) + self.upto_tag()     # a walk up to a day knows the changes up to it alone
    hit = self.run_cache.get(key)
    if hit is not None:
        for e in self.run_cache.get(('mvpins',) + key, ()):
            self.reg(e)
        return hit
    out = []
    if dom[0] == 'obs':
        for o in self.observations(ctx):
            if o.row.inf.id == dom[1]:
                out.append(o)
        # L §5.19 Bindings: "A binding over an observed input, `o in X over s`, ranges over X's rows dated in s, each
        # once, whether or not a version states two of them `same`, since an input's keys are its rows" (OQ-3)
        self.run_cache[key] = out
        return out
    sub = m.kinds[dom[1]].subtree(m)
    pins = set()
    stc = []
    self.run_cache[('mvstat',) + key] = stc
    for mi in self.plan_moves():
        if mi.kind not in sub:
            continue
        for i in self.move_instances(mi, ctx):
            if i.unread and not i.by_row and isinstance(i.day, datetime.date) and (
                    lo is not None and i.day < lo or hi is not None and i.day > hi):
                out.append(i)       # its day puts it outside the span, and nothing else of it is read (L §5.16)
                continue
            # judging its status reads its link: those reads are a reader's only where the instance's day can fall in
            # its span (movement_members; L §8.2, tally 2.3.1 R2 item 6, G2's review finding 4)
            c_st = self.push()
            try:
                st = self.status(i, ctx)
            finally:
                self.stack.pop()
            if st == 'none':
                # read to be left out: its `when`'s rows are the binding's where its day is in the span (as above)
                c_st.merge(_rows_only(getattr(i, 'coll', None)))
            stc.append((i, c_st))
            if st in ('none', 'modelled'):
                # the binding read its day to leave it out, so the pins that day took are the binding's reads too
                # (R7; item 9 of the follow-up: a count that finds none lists its pin)
                ic = None if i.unread else i.coll
                pins |= {e for e in (ic.reg if ic is not None else ()) if e[0] == 'pinned'}
                continue
            if st == 'uncertain' and not ctx.unc:
                continue
            if st == 'hole' and not ctx.unc and self.kind_certainty(i.kind) == 'maybe':
                # a binding counts an unfulfilled movement of a maybe kind only with `with uncertain`, whatever
                # its day (L §5.14 Certainty; tally 2.3.1 R1, N250.1)
                continue
            out.append(i)
    self.run_cache[('mvpins',) + key] = pins
    for e in sorted(pins, key=str):
        self.reg(e)
    for o in self.observations(ctx):
        if o.kind in sub:
            out.append(o)
    if 'adjustments' in sub:
        prev = self.__dict__.get('_body_upto')
        if on_course(ctx):
            # the changes known by the span's end, wherever the walk that lists them stands
            self._body_upto = None if hi is None else (None, hi)
        try:
            out.extend(self.adjustments(ctx))
        finally:
            self._body_upto = prev
    decs = [q for q in sorted(m.moves) if m.moves[q].decision and m.moves[q].kind in sub and
            item_in_world(m.moves[q])]
    if 'pads' in sub or decs:
        limit = None
        if ctx.walk is not None and ctx.wp is not None:
            # L §5.14.1 Running reads: "a binding over a decision's movements, or over pads: those booked up to this
            # point of the walk, as flows of a decision counts them" (writer 5's T-65)
            w = ctx.walk
            limit = ctx.wp
        elif listing is not None and listing != 'plan':
            w, limit = listing
        elif listing is not None and 'pads' not in sub:
            w = None        # by their days as planned: no walk is read
        else:
            w = self.main_walk(ctx, hi)
        if 'pads' in sub:
            seen = set()
            for ww, cut in w.chain():
                for p in ww.pads:
                    if p.id in seen or cut is not None and p.point is not None and p.point >= cut:
                        continue        # after the point this walk continues it from, the days are its own (E §4.3)
                    seen.add(p.id)
                    if limit is not None and (getattr(p, 'point', None) is None or p.point >= limit):
                        continue
                    out.append(p)
        for q in decs:
            for i in self.decision_instances(m.moves[q], ctx):
                if listing == 'plan' and isinstance(i.day, datetime.date):
                    if i.exists is not False:
                        out.append(i)
                    continue
                r = None
                ww = w
                while ww is not None and r is None:
                    r = ww.decs.get(i.id)
                    ww = getattr(ww, 'base', None)
                if listing is not None and isinstance(i.day, datetime.date) and q not in w.leftout and (
                        i.day.toordinal() > limit[0] or any(x.id == i.id for x in w.decday.get((q, i.day), ()))
                        if r is None else r.point is None or r.point[:3] >= limit[:3]):
                    # the tuple waits for a movement of a later point: its member, refused (L §5.14.2)
                    bad = copy.copy(i)
                    bad.err, bad._mv = not_run(i.id), None
                    out.append(bad)
                    continue
                if r is not None and limit is not None and (r.point is None or r.point >= limit):
                    continue
                if r is None and isinstance(i.day, Hole) and not ctx.unc and self.kind_certainty(i.kind) == 'maybe':
                    # an unfulfilled decision of a maybe kind, whatever its day (L §5.14 Certainty; N250.1)
                    continue
                if r is None and isinstance(i.day, Hole) and i.exists is not False and not getattr(i, 'err', None):
                    # a decision whose day is a hole is never walked, and is a member with its hole: "a movement whose
                    # day is a hole makes every flows and binding over a span it might fall in a hole" (L §5.14;
                    # tally 2.3 review of G1, B1); its legs are read as a plain hole day's are, so a `where` on its
                    # places is decided (a running read in its amount is the hole, its day being one)
                    self.hole_day_dec_body(m.moves[q], i, ctx)
                    out.append(i)
                    continue
                if r is None and i.err is not None and not isinstance(i.day, datetime.date):
                    out.append(i)       # refused before its day was known: a refused member, as a plan's (L §8.4)
                    continue
                if r is None and limit is None and w.running and i.exists is not False and q not in w.leftout and \
                        isinstance(i.day, datetime.date) and w.start <= i.day <= w.end:
                    # a list read while the walk is being laid out, or run, that would miss what it hasn't run
                    raise not_run(i.id)
                if r is not None and r.unread:
                    continue        # its rows are there in its place
                if r is not None and (r.exists is False or getattr(r, 'status', None) == 'none'):
                    # read to be left out: its reads' rows are the binding's where its day is in the span (the third
                    # mechanism; movement_members merges stc's by day)
                    rc = _rows_only(getattr(r, 'coll', None))
                    rc.merge(_rows_only(getattr(r, 'exist_coll', None)))
                    stc.append((r, rc))
                if r is None or r.exists is False or getattr(r, 'status', None) in ('modelled', 'none'):
                    continue
                if getattr(r, 'status', None) == 'uncertain' and not ctx.unc:
                    continue
                out.append(r)
    if owner is not None:
        from .joint import owns
        out = [x for x in out if owns(owner, move_owner(x))]
    out = once_by_same(m, out, ctx, owner)
    out.sort(key=lambda x: (day_lo(x.day) or END, order_key(x.order)))
    self.run_cache[key] = out
    return out


def m_hole_day_dec_body(self, mi, i, ctx):
    """A hole-day decision's legs, read once outside the walk (B1): the walk never runs it, and a binding's `where`
    reads its places. Its places and amounts are its day's hole, by name and through a binding alike: a decision's
    legs are read in the walk at its day (E §4.2 step 3; tally 2.3.1 R1, N250.8, C-13.9)."""
    if getattr(i, '_hd_body', False):
        return
    i._hd_body = True
    # its reads are the member's, as a walked decision's are, not the binding's that met it
    from .evaluate import Coll
    self.stack.append(Coll())
    try:
        legs = self.refused_places(mi, i.env, i, self.tctx(ctx))
    finally:
        self.stack.pop()
    decl = {ln.name: d for ln, d in mi.legs}
    for lg in legs:
        lg.amount = i.day
        lg.unit = self.leg_unit_static(decl[lg.name], lg.frm, lg.to)
        lg.frm = lg.to = i.day
    i.legs = legs


def once_by_same(m, out, ctx, owner=None):
    """Two movements stated same are one: "a movement listed twice counts once" (L §6.1), so a binding over them
    binds the left one of the same line, of the lines seen at ctx (moves.same_lines, R12). Inside a member (owner),
    only the same lines of its own versions: a member is closed, so the joint model's lines change none of its
    answers (L §6.1)."""
    from .joint import owns
    sm = [(a, b, loc) for a, b, loc, o in same_lines(m, ctx) if owner is None or owns(owner, o)]
    if not sm:
        return out
    ids = set(getattr(x, 'id', None) for x in out)
    # same is an equivalence (L §6.1, round 14): a group counts once, by its first member in id order, as S6 names
    # its rows (L §6.1: section order changes nothing; tally 2.1.8 P42, group 4's review N2)
    parent = {}

    def find(x):
        while parent.get(x, x) != x:
            x = parent[x]
        return x
    order = []
    for a, b, loc in sm:
        for x in (a, b):
            if x not in order:
                order.append(x)
        ra, rb = find(a), find(b)
        if ra != rb:
            parent[rb] = ra
    drop = set()
    kept = set()
    from .moves import id_order
    for x in sorted(order, key=lambda y: id_order(m, y)):
        if x not in ids:
            continue
        r = find(x)
        if r in kept:
            drop.add(x)
        else:
            kept.add(r)
    return [x for x in out if getattr(x, 'id', None) not in drop]


def m_same_sides_reg(self, x, ctx):
    """The other sides of instance x's `same` group, each unfulfilled one registered: one movement, its register every
    side its line names (rulings 17 B)."""
    g = same_groups(self.m, ctx).get(x.id)
    if not g:
        return
    K = ctx.cut
    by_id = dict((i.id, i) for i in self.plan_insts(ctx))
    for y in g:
        i = by_id.get(y)
        if y == x.id or i is None or getattr(i, 'obs', None):
            continue
        if (not i.decision and self.status(i, ctx) == 'past') or (
                i.decision and day_lo(i.day) is not None and day_lo(i.day) < K):
            self.reg(('unfulfilled', y))


def m_same_kind_hole(self, x, kind, ctx):
    """L §6.1: "One movement has one base kind (P-2), so rows that state different kinds disagree: a binding over
    either kind that meets the movement is a HOLE-SAME hole naming both rows" (OQ-2).  A movement of a same group
    whose members state kinds not all inside the binding's kind is an unknown member of it; where every kind the
    group states is inside the binding's kind, the movement is a member either way (round 17: "A binding over a kind
    that holds both kinds meets the one movement once, whatever its kind")."""
    from .joint import shown
    m = self.m
    if not hasattr(x, 'id'):
        return None
    g = same_groups(m, ctx).get(x.id)
    if g is None:
        return None
    idx = {}
    for o in self.observations(ctx):
        idx[o.id] = o
    if any(y not in idx for y in g):
        for i in self.plan_insts(ctx):
            idx.setdefault(i.id, i)
    mem = [idx[y] for y in g if y in idx]
    kinds = []
    for o in mem:
        k = getattr(o, 'kind', None)
        if k is not None and k not in kinds:
            kinds.append(k)
    if len(kinds) < 2:
        return None
    sub = m.kinds[kind].subtree(m)
    if all(k in sub for k in kinds):
        return None
    from .moves import and_list
    mem = [o for o in mem if getattr(o, 'kind', None) is not None]
    a = mem[0]
    d = x.day if isinstance(x.day, datetime.date) else next(
        (o.day for o in mem if isinstance(o.day, datetime.date)), None)
    # L §8.1 HOLE-SAME, the rows in the order of their ids (same_groups'), each of a larger class named (tally 2.1.8 S6)
    q = '%s are one, but the kind differs on %s: %s' % (
        and_list(shown(o.id) for o in mem), d if isinstance(d, datetime.date) else 'every day',
        and_list('%s (%s)' % (o.kind, shown(o.id)) for o in mem))
    return Hole([(q, ', '.join(shown(o.id) for o in mem))])


def m_movement_members(self, b, env, ctx, defer=False):
    """A binding `x in K on d` / `over s` over an event kind or an observed input: the movements dated that day or
    in the span; one whose day is a hole, or a window across the span's end, is an unknown member (L §5.14, §4.4)."""
    from .evaluate import EMPTY_BIND
    listing, self.listing = self.listing, None
    if b.on is not None:
        d = self.bind_day(b, b.on, env, ctx)
        if d is EMPTY_BIND:
            if defer:
                b._colls = {}
            return []
        if isinstance(d, Hole):
            return d
        d = self.date_of(d, 'the day of a binding')
        sp = Span(d, next_day(d))
    else:
        sp = self.bind_day(b, b.over, env, ctx, span=True)
        if sp is EMPTY_BIND:
            if defer:
                b._colls = {}
            return []
        if isinstance(sp, Hole):
            return sp
    res, colls = self.span_members(b._dom, sp, ctx, getattr(b, '_owner', None), listing)
    if getattr(b, '_owner', None) is not None:
        res = [(v, s, x) for v, s, x in res if member_moves(self.m, b, x)]
    if defer:
        b._colls = colls
    else:
        for c in colls.values():
            self.cur.merge(c)
    return [(v, s) for v, s, x in res]


def not_run(iid):
    return NotRun('RUN-ORDER', 'decision %s is read before it has run' % iid)


def listing_tag(listing):
    return listing if listing is None or listing == 'plan' else (id(listing[0]), listing[1])


def m_span_members(self, dom, sp, ctx, owner=None, listing=None):
    """The movements of an event kind or an observed input dated in span sp, in movement order, each with its status
    (True, or a Hole for an unknown member) and the movement itself: ([(Mv, status, movement)], {id: Coll}), the
    Coll holding what the member brings to a reader (L §5.14, §4.4, §5.19)."""
    class _B:
        pass
    b = _B()
    b._dom = dom
    if ctx.walk is not None and ctx.wp is not None and b._dom[0] == 'event':
        # L §5.14.1 Running reads: "A span past the reader's day, in a binding or in flows, is its future, refused as
        # a plain bal(x, d) after its day is (LOAD-CYCLE where load sees the day, RUN-FUTURE otherwise)"
        m = self.m
        sub = m.kinds[b._dom[1]].subtree(m)
        t = kday(ctx.wp)
        arr = getattr(ctx.walk, 'in_arrival', None)
        if arr is not None and ('pads' in sub or any(mi.decision and mi.kind in sub for mi in m.moves.values())) and \
                (sp.end is None or sp.end > t):
            # an arrival rule's running read of its arrival's day's end or later is RUN-CYCLE (L §5.14.1, 2.1-C7b-3)
            raise arrival_span_cycle(arr, '%s over %s' % (b._dom[1], span_text(sp)))
        if ('pads' in sub or any(mi.decision and mi.kind in sub for mi in m.moves.values())) and \
                (sp.end is None or sp.end > next_day(t)):
            raise refuse('RUN-FUTURE', 'a decision on %s binds over %s through %s, after its day' % (
                t, b._dom[1], (sp.end - ONE_DAY) if sp.end is not None else 'the end'))
    out = []
    fulfilled = set()
    span = (sp.start, sp.end - ONE_DAY if sp.end is not None else None) if on_course(ctx) else None
    prev, self.day_span = self.day_span, span
    try:
        xs = self.movements_of(b._dom, ctx, owner, listing)
    finally:
        self.day_span = prev
    for i, c_st in self.run_cache.get(('mvstat', 'mvs', b._dom, self.wkey(ctx), ctx.unc, id(ctx.walk) if
                                       ctx.walk is not None else None, ctx.wp, owner, span or (None, None),
                                       listing_tag(listing)) + self.upto_tag(), ()):
        if not isinstance(i.order[0] if i.by_row else i.day, datetime.date) or sp.contains(
                i.order[0] if i.by_row else i.day):
            self.cur.merge(c_st)
            if not i.by_row:
                # whether and when it is there, which the binding asks
                self.shown_by_now(i.day_coll, ctx)
                self.shown_by_now(getattr(i, 'when_coll', None), ctx)
    # a refused instance a row names stands in by that row, by the name alone (L §5.19 l.1713, l.1718; tally 2.3.1
    # P32 B2): not a refused member
    named_ids = set(self.link_targets(ctx))
    for x in xs:
        if x.unread and isinstance(x.day, datetime.date) and not sp.contains(x.day):
            self.day_reads(x.day_coll)
            self.shown_by_now(x.day_coll, ctx)
            continue
        if isinstance(x, Inst) and x.err is not None and x.id in named_ids:
            continue
        e1 = self.s1_refusal(getattr(x, 'id', None), ctx)
        if e1 is not None and (sp.contains(x.day) if isinstance(x.day, datetime.date) else True):
            # a binding over movements rests on each it takes (L §5.19 S1, P42): a count or a sum is refused
            raise e1
        sh = self.same_in_span(x, sp, ctx) if b._dom[0] == 'event' else None
        d = x.day if sh is None else sh
        st = True
        if d is None and x.err is not None:
            # refused before its day was known: whether it is a member is refused with it (L §8.4), a refused member
            # (rulings 17 A: `any`/`all` decide past it; every other reader is refused by it)
            out.append((x.mv(), x.err, x))
            continue
        if isinstance(d, Hole):
            st = d
        elif isinstance(d, datetime.date):
            if not sp.contains(d):
                if getattr(x, 'day_coll', None) is not None:
                    # the reads that put its day outside the span (L §8.2; tally 2.2.1 P35, N1)
                    self.day_reads(x.day_coll)
                tsp = getattr(x, 'tspan', None)
                if tsp is not None and tsp[0] is not None and self.trace_stack:
                    # a decision run outside the binding's span is out of its read set: its traced reads go (L
                    # §8.2; tally 2.3.1 R2, P18, explain's second mechanism)
                    drop = set(tsp[1])
                    tsp[0].children = [c for c in tsp[0].children if id(c) not in drop]
                continue
        else:
            continue
        if isinstance(x, (Inst, AdjMv)) and isinstance(x.exists, Hole):
            # an adjustment of a hole-day instance: its existence is the day's hole (E §5 step 1; tally 2.3, C-4)
            st = x.exists if st is True else merge(st, x.exists)
        cq =getattr(x, 'class_member', False) if isinstance(x, Inst) else False
        if cq:
            # booked on some of its window's days, modelled or left out on the rest (moves.m_window_class_depends):
            # whether it is a member is the window's hole (E §4.1 step 2; item 10 of the follow-up)
            h = carry_hole(Hole([('date within %s not precise enough for a binding over %s' % (
                d.window_text(), b._dom[1]), x.id)]), d)
            st = h if st is True else merge(st, h)
        if isinstance(x, Inst) and x.err is not None:
            # a refused member (rulings 17 A)
            out.append((x.mv(), x.err, x))
            continue
        if isinstance(x, ObsMv) and x.target is not None:
            fulfilled.add(x.target.id)
        if b._dom[0] == 'event':
            kh = self.same_kind_hole(x, b._dom[1], ctx)
            if kh is not None:
                st = kh if st is True else merge(st, kh)
        out.append((x.mv(), st, x))
    ids = set(x.id for v, s, x in out if isinstance(x, Inst))
    if fulfilled & ids:
        # L §5.19: "a bind over an event kind includes the observations of that kind, counting a planned instance and
        # the observations that fulfil it once: by the observations where they are booked (Booking an observation),
        # otherwise by the instance"
        drop = set()
        for iid in fulfilled & ids:
            if listing == 'plan' and any(x.id == iid and x.decision for v, s, x in out if isinstance(x, Inst)):
                continue        # the row or the instance: the tuple's point settles it (moves.at_point)
            obs = [x for v, s, x in out if isinstance(x, ObsMv) and x.target is not None and x.target.id == iid]
            booked = [o for o in obs if self.obs_booked(o, ctx)]
            if booked:
                drop.add(iid)
                drop |= set(o.id for o in obs if o not in booked)
            else:
                drop |= set(o.id for o in obs)
        out = [(v, s, x) for v, s, x in out if x.id not in drop]
    res = []
    K = ctx.cut
    colls = {}
    for v, s, x in out:
        # what the member brings to a reader (its registers, what made it): merged by the binding's reader only when
        # the member passes the binding's where
        c = self.push()
        try:
            if isinstance(x, Inst) and not x.decision and x.status == 'past' and not x.obs:
                self.reg(('unfulfilled', x.id))
            elif isinstance(x, Inst) and x.decision and day_lo(x.day) is not None and day_lo(x.day) < K and \
                    not getattr(x, 'obs', None):
                self.reg(('unfulfilled', x.id))
            if isinstance(x, Inst):
                # a `same` group binds once, by its first side (once_by_same); its register lists every side its
                # line names, each unfulfilled one (rulings 17 B; p10 ny, p09 cnt)
                self.same_sides_reg(x, ctx)
            if isinstance(x, Inst) and getattr(x, 'status', None) == 'uncertain':
                self.reg(('uncertain', x.id))
            if x.coll is not None:
                self.cur.merge(x.coll)
            for r in getattr(x, 'reg', None) or ():
                # a binding that counts a pad movement lists it, whatever it reads of it (L §8.2's `pad:` row;
                # tally 2.2.1 P35, N3)
                self.reg(r)
        finally:
            self.stack.pop()
        colls[x.id] = c
        res.append((v, s, x))
    return res, colls


# -- balances (L §5.10, §5.14.1; E §4.2) -----------------------------------------------------------------------------

def m_place_arg(self, node, env, ctx):
    p = self.ev(node, env, ctx)
    if isinstance(p, Hole):
        return p
    if p is NONE:
        raise refuse('RUN-NONE', '%s is none here: a place' % env_txt(node, env))
    if not isinstance(p, Thing) or p.name not in self.m.things or not self.m.is_place_thing(self.m.things[p.name]):
        raise refuse('RUN-DOMAIN', '%s is not a place' % fmt(p))
    return p


def fmt_node(n):
    from .check import _txt
    return _txt(n)


def m_bal_unit(self, n, place, env, ctx):
    m = self.m
    pu = m.place_unit(m.things[place])
    if getattr(n, '_unit', None) is not None:
        u = self.ev(n._unit, env, ctx)
        if isinstance(u, Hole):
            return u
        if isinstance(u, Thing):
            uname = u.name
        elif isinstance(u, Key):
            uname = u.name
        else:
            uname = getattr(u, 'v', None) or fmt(u)
        if pu not in (None, 'any') and uname != pu:
            raise refuse('LOAD-UNIT', 'bal(%s, %s, d): %s holds %s' % (place, uname, place, pu))
        return uname
    if pu in (None, 'any'):
        raise refuse('LOAD-UNIT', 'bal(%s, d) of a place of unit any states its unit: bal(x, u, d)' % place)
    return pu


def m_run_ends(self, place, d):
    """The walk holds the days S to E: a day outside them is a hole naming the end it passes, for every read of a
    balance (L §8.1 HOLE-PRERUN, HOLE-POSTRUN; E §2; tally 2.1.7 S1, #93), or None."""
    if d < self.m.S:
        return Hole([('before the run\'s start', place)])
    if d > self.m.E:
        return Hole([('after the run\'s end', place)])
    return None


def m_read_state(self, w, place, unit, key):
    """The balance of a place at an instant of a walk, with its register (L §8.2). The run's ends are tested here,
    once, so every walked read (bal, value, bal of, a running read) meets them alike (the review's finding 2)."""
    d = kday(key)
    out = self.run_ends(place, d)
    if out is not None:
        return out
    w, key = w.holding(key)
    st = w.pstate(place, unit, key, raw=True)
    self.merge_cum(w, place, unit, key)
    for ad, e in w.before_regs.get(place, ()):
        if ad <= d:
            self.reg(e)
    ww = w
    while ww is not None:
        for mid in sorted(getattr(ww, 'leftout_by_place', {}).get(place, ())):
            n, first = ww.leftout_regs[mid]
            from .ask import day_text
            self.reg(('left out', '%s, %d instances, first %s' % (mid, n, day_text(first))))
        ww = ww.base
    self.joint_left_out(w, place, key)
    self.later_reads(w, place, lambda ld: ld is None or ld > d)
    v = w.st_value(st, place, unit)
    o = w.open_since(place, unit, key)
    if isinstance(v, TallyError):
        raise v
    return self.with_open(v, o, unit)


def m_with_open(self, v, o, unit):
    """An amount and the open money beside it: the figure, the range, or the question they come to (L §8.1)."""
    from . import ranges
    if o is None or not (o.terms or o.const):
        return v
    book = self.m.__dict__.get('_open_bounds', {})
    if isinstance(v, Hole):
        return Hole(v.qs | ranges.questions(o, book))
    return ranges.make(ranges.as_sum(v) + o, v, book)


LATER_KINDS = ('pinned', 'assumed')


def _rows_only(c):
    """A collector holding c's rows and rules alone (no register line), for the read set."""
    from .evaluate import Coll
    out = Coll()
    if c is not None:
        out.rows.update(c.rows)
        out.rules = dict(c.rules) if c.rules else None
    return out


def m_day_reads(self, dc):
    """What the reads that put a movement's day outside a read list there: the pins and the assumed rows N1 names
    (a law date's held: rows are the statement's too, but 60 stored records would move: W8's hand-off)."""
    for r in (dc.reg if dc is not None else ()):
        if r[0] in LATER_KINDS:
            self.reg(r)
    if dc is not None and self.cur is not None:
        # the rows those reads read are the read set's, which inputs-of lists (L §8.2 One read set: "the reads that
        # decided a movement doesn't count"; tally 2.3.1 R2, explain's third mechanism); the register as above
        # (in place: a line of n days meets the movements after each of them, n² reads)
        self.cur.rows.update(dc.rows)
        if dc.rules:
            self.cur.add_rules(dc.rules)


def m_later_reads(self, w, place, outside):
    """The reads that decided a movement at place doesn't count (its day outside the read, outside(day) true; left
    out, day None): in the read set like any other (L §8.2 One read set; tally 2.2.1 P35, N1)."""
    for ld, dc in getattr(w, 'later_by_place', {}).get(place, ()):
        if outside(ld):
            self.day_reads(dc)


def m_joint_left_out(self, w, place, key):
    """L §6.1 (round 17b): "Every result that reads the place on or after the movement's day lists it under left
    out: (§8.2)": the joint model's own unlinked movements into the place dated at or before the read, though a
    reading of the member's since then states the balance (the walk's reset drops them from the balance's
    collector)."""
    lim = key
    ww = w
    while ww is not None:
        for k, r in getattr(ww, 'joint_lo', {}).get(place, ()):
            if k <= lim:
                self.reg(r)
        if ww.base is not None and ww.point is not None:
            lim = min(lim, ww.point)
        ww = ww.base


def m_merge_cum(self, w, place, unit, key):
    st, lg, i = w.state(place, unit, key)
    c = w.cum(lg, i)
    if c is not None:
        self.cur.merge(c)
    reset_seen = lg is not None and i >= 0 and st.rst >= 0
    if w.base is not None and not reset_seen:
        self.merge_cum(w.base, place, unit, w.point)


def m_e_bal(self, n, env, ctx):
    form = n._form
    p = self.place_arg(n.ref, env, ctx)
    if isinstance(p, Hole):
        return p
    place = p.name
    unit = self.bal_unit(n, place, env, ctx)
    if isinstance(unit, Hole):
        return unit
    if getattr(n, 'of', None) is not None:
        # tally 2.1 (L §5.10): bal(x, d) of q, bal(x, d start) of q, and in a decision the running bal(x) of q
        return self.e_bal_of(n, place, unit, env, ctx)
    if form == 'now':
        w = ctx.walk
        if w is None or ctx.wp is None:
            raise refuse('LOAD-READS', 'bal(%s) with no day outside a decision' % place)
        note_read(w, place, True)
        v = self.read_state(w, place, unit, ctx.wp)
        v = less_own_obs(w, place, unit, ctx.wp, v)
        if self.tracing and self.trace_stack:
            # E §10 (round 14): a walk-bound def's cell explained with "its running reads as balances up to that
            # point"
            from .evaluate import TraceNode
            from .ask import fmt_value
            self.trace_stack[-1].children.append(('node', TraceNode('group', 'running read bal(%s) = %s, the balance '
                                                                    'up to this point of %s' % (
                                                                        place, fmt_value(v), kday(ctx.wp)))))
        return v
    d = self.ev(n.args[-1], env, ctx)
    if isinstance(d, Hole):
        return d
    if isinstance(d, Iv) and isinstance(d.lo, datetime.date) and d.lo != d.hi:
        raise self.imprecise(d, 'the day of bal(%s, d)' % place)
    d = self.date_of(d, 'the day of bal')
    if self.tracing and self.trace_stack and form != 'proj' and getattr(self, 'explainer', None) is not None:
        # E §10, §3.2 (tally 2.1.7 R7, #132b): a cause that is a balance prints in the balance's own form, its last
        # reading or opening and the movements since, not the walk's own reads
        from .evaluate import TraceNode
        saved, self.trace_stack, self.tracing = self.trace_stack, [], False
        tn = TraceNode('balread', 'bal(%s, %s%s)' % (place, d, ' start' if getattr(n, 'start', False) else ''))
        try:
            tn.value = self.bal_at(n, place, unit, d, env, ctx)
            asker, a = self.explainer
            tn.lines = asker.balance_cause(self, a, n, env, ctx)
        except Refusal as e:
            # a refused balance prints its refusal, with no balance form under it
            tn.refused = e
            raise
        finally:
            self.trace_stack, self.tracing = saved, True
            saved[-1].children.append(('node', tn))
        return tn.value
    return self.bal_at(n, place, unit, d, env, ctx)


def m_bal_at(self, n, place, unit, d, env, ctx):
    """bal(x, d) with the read's own clauses (L §5.14.1). A day outside the run is its hole (run_ends) before the
    read's own forms: a projection's and the modelled walk's checks come after it."""
    if isinstance(d, datetime.date):
        out = self.run_ends(place, d)
        if out is not None:
            return out
    form = n._form
    if form == 'proj':
        return self.proj_bal(n, place, unit, d, env, ctx)
    if form == 'modelled':
        # bal(x, d) in the model's own account, at the plain read's instant (L §5.19; tally 2.1.8 R16, B5)
        return self.bal_modelled(place, unit, d, ctx, start=getattr(n, 'start', False))
    key = K_start(d) if getattr(n, 'start', False) else K_end(d)
    v = self.bal_day(place, unit, d, key, ctx)
    # a plain read counts uncertain movements only when it states the clause; the line's clause reaches
    # projections and bindings (L §5.14, §5.18)
    unc = n.proj.get('uncertain') if n.proj else False
    if unc and not isinstance(v, TallyError):
        v = self.with_uncertain(place, unit, d, v, ctx)
    return v


def note_read(w, place, live):
    """Record a running decision's read of a place (explain's "read at its walk point"), and, where the read sees the
    place at the decision's point (live), for the order of the day's decisions (walk.live)."""
    if w.reads is not None:
        w.reads.add(place)
    if live and getattr(w, 'live', None) is not None:
        w.live.add(place)


def less_own_obs(w, place, unit, key, v):
    """A modelled-past decision is computed against the booked balances less its own observations: one dated before
    its day was booked on its own day (E §4.2 step 3, L §5.19). w.less_obs holds those observations' legs while it
    runs."""
    legs = getattr(w, 'less_obs', None)
    if not legs or not isinstance(v, Num):
        return v
    delta = Fraction(0)
    for lg, frm_booked, to_booked in legs:
        o = lg.day.toordinal()
        if not (key[0] > o or (key[0] == o and key[1] > 1)):
            continue
        if not isinstance(lg.amount, Num):
            continue
        if unit not in (None, '*') and lg.unit not in (None, '*') and lg.unit != unit:
            continue
        # only the ends it booked: of two rows stated same, each books the end its statement covers (L §5.19)
        if frm_booked and isinstance(lg.frm, Thing) and lg.frm.name == place:
            delta += lg.amount.q
        if to_booked and isinstance(lg.to, Thing) and lg.to.name == place:
            delta -= lg.amount.q
    if delta == 0:
        return v
    return add_q(v, Num(delta, v.u, money=v.money), 1)


def span_text(sp):
    a = sp.start.isoformat() if sp.start is not None else ''
    b = (sp.end - ONE_DAY).isoformat() if sp.end is not None else ''
    return '%s..%s' % (a, b)


def arrival_span_cycle(arr, what):
    """L §5.14.1 (2.1-C7b-3): an arrival rule's running read of its arrival's day's end or later, reached through a
    computed day, is RUN-CYCLE (`<x>[k] reads itself through <path>`, L §8.4), never RUN-FUTURE, a decision's."""
    return refuse('RUN-CYCLE', '%s[%s, *] reads itself through %s: the end of its arrival\'s day or later' % (
        arr[0], arr[1], what))


def m_bal_day(self, place, unit, d, key, ctx):
    """A plain balance on a day: at the ask's cut, or a running read in a decision (L §5.14.1)."""
    w = ctx.walk
    if w is not None and ctx.wp is not None:
        t = kday(ctx.wp)
        note_read(w, place, False)
        if getattr(w, 'in_arrival', None) is not None:
            # tally 2.1 (L §5.14.1): the arrival rule's reads of its day's end or later (partswalk)
            from .partswalk import arrival_cycle
            arrival_cycle(w, ctx, key, place, d)
        if key[0] > ctx.wp[0] or (key[0] == ctx.wp[0] and key[1] >= 3):
            if d > t:
                raise refuse('RUN-FUTURE', 'a decision on %s reads %s at %s after its day' % (t, place, d))
            raise refuse('RUN-CYCLE', '%s reads itself through bal(%s, %s): a decision\'s plain read of its own day'
                         % (dec_move(ctx.wp[3]), place, d))
        return less_own_obs(w, place, unit, key, self.read_state(w, place, unit, key))
    w = self.walk_at(ctx, d, key)
    v = self.read_state(w, place, unit, key)
    if ctx.partial and isinstance(v, Hole):
        v = self.partial_bal(w, place, unit, key, v)
    return v


def m_partial_bal(self, w, place, unit, key, v):
    """A balance read by a partial ask line: "a balance means ... its opening plus what is booked since" (L §5.19,
    §5.10), a sum, so the line prints its known part and the holes it is linear in (L §5.18 Partial answers): the booked
    known part plus each hole leg's amount, signed by its direction at the place, as the line reads it (MC-B-F2). A
    hole of any other making (an anchor, a window, a hole movement's day, a sign rule) leaves the plain hole."""
    from .evaluate import lin_of, lin_add
    w, key = w.holding(key)
    st, lg, i = w.state(place, unit, key)
    if lg is None and w.base is not None and w.point is not None and st.hole and st.val is not None and \
            st.bad is None and not st.perm and not st.imp:
        # a projection that books nothing at the place: its start balance, the base's at the point (B9)
        return self.partial_bal(w.base, place, unit, w.base_point(), v)
    if st.bad is not None or st.val is None or st.perm or st.imp or lg is None:
        return v
    acc = lin_of(st.val)
    seen = frozenset()
    if st.rst < 0 and w.default(place, unit).hole:
        # a projection's walk starts from its base's balance at t (E §4.3): the start balance plus the counted legs,
        # so its hole terms are the base's at the point, read the same way (L §5.18; tally 2.1.8 R15, B9 of group
        # 3's review); its known part is already in this walk's value
        d0 = w.default(place, unit)
        if w.base is None or w.point is None:
            return v
        bv = self.partial_bal(w.base, place, unit, w.base_point(), Hole(d0.hole))
        if not isinstance(bv.lin, tuple) or bv.lin[0] is None:
            return v
        acc = lin_add(acc, (None, bv.lin[1]), 1)
        seen |= frozenset(d0.hole)
    for e in lg.ents[st.rst + 1:i + 1]:
        if e.kind != 'hole':
            continue
        lh = self.leg_lin(e.leg, e.sgn, e.qs)
        if lh is None:
            return v
        acc = lin_add(acc, lh, 1)
        seen |= e.qs
    # every hole the read carries is a leg's amount: a hole movement's day, which the walk carries beside them, is no
    # operand (L §5.18; tally 2.1.8 R15, #169-i)
    if not acc[1] or set(seen) != set(st.hole) or set(seen) != set(v.qs):
        return v
    return Hole(v.qs, acc)


def m_leg_lin(self, lgx, sgn, qs):
    """A hole leg's amount as its linear form, read again under partial and signed by its direction (L §5.18; tally
    2.1.8 R15), or None: a plain hole, or a form naming other holes than the leg's."""
    from .evaluate import lin_of, lin_scale
    src = getattr(lgx, 'src', None)
    if sgn is None or src is None:
        return None
    node, env, c = src
    h = self.ev(node, env, c.but(partial=True))
    lh = lin_of(h) if isinstance(h, Hole) else None
    if lh is None or set(a for a, _c in lh[1]) != set(qs):
        return None
    return lin_scale(lh, Num(sgn, (), isint=True))


def lin_fold(known, holes):
    """A walked sum under partial (L §5.18; tally 2.1.8 R15): its known part plus each hole's linear form; the plain
    hole unless every hole is one (h.lin a form) and the known part is a number."""
    from .evaluate import lin_add
    qs = set()
    for h in holes:
        qs |= h.qs
    if not isinstance(known, Num) or any(not isinstance(h.lin, tuple) for h in holes):
        return Hole(qs, False)
    acc = (known, ())
    for h in holes:
        acc = lin_add(acc, h.lin)
    return Hole(qs, acc)


def m_with_uncertain(self, place, unit, d, v, ctx):
    """bal(x, d) with uncertain: plus the unfulfilled movements of maybe kinds dated through d (L §5.14)."""
    w = self.main_walk(ctx, d)
    st, lg, i = w.state(place, unit, K_end(d))
    since = lg.ents[st.rst].key if (lg is not None and st.rst >= 0) else None
    add = Fraction(0)
    hs = []
    for x in w.uncertain:
        for g in x.legs:
            gd = g.day if isinstance(g.day, datetime.date) else day_lo(x.day)
            if gd is None or gd > d or (since is not None and K_end(gd) <= since):
                continue
            for p, s in ((g.frm, -1), (g.to, 1)):
                if isinstance(p, Thing) and p.name == place:
                    self.reg(('uncertain', x.id))
                    if x.coll is not None:
                        self.cur.merge(x.coll)
                    if isinstance(g.amount, Hole):
                        hs.append(self.partial_leg(g, s, ctx))
                    elif isinstance(g.amount, TallyError):
                        raise g.amount
                    else:
                        add += s * g.amount.q
    if ctx.partial and (isinstance(v, Hole) or hs):
        # L §5.18 (tally 2.1.8 R15): the total is a sum, linear in the balance and the uncertain legs
        if isinstance(v, Hole):
            if not isinstance(v.lin, tuple) or v.lin[0] is None:
                return merge(v, *hs)
            k, parts = v.lin[0], [Hole(v.qs, (None, v.lin[1]))]
        else:
            k, parts = v, []
        known = qty(k.q + add, unit) if k.money or k.u else Num(k.q + add, k.u)
        return lin_fold(known, parts + hs)
    if isinstance(v, Hole) or hs:
        return merge(v, *hs)
    return qty(v.q + add, unit) if v.money or v.u else Num(v.q + add, v.u)


def m_partial_leg(self, g, sgn, ctx):
    """A hole leg's amount as an operand of a walked sum: under partial, its linear form signed (leg_lin)."""
    a = g.amount
    if not ctx.partial:
        return a
    lh = self.leg_lin(g, sgn, a.qs)
    return Hole(a.qs, lh if lh is not None else False)


def m_proj_clauses(self, proj, ctx):
    rnd = ctx.rnd
    if proj.get('random') is not None:
        rnd = self.rnd_clause(proj['random'], ctx)
    unc = proj.get('uncertain', ctx.unc)
    return rnd, unc


def m_rnd_clause(self, r, ctx):
    """A `random at mean|quantile(q)` clause as (mode, q)."""
    if r[0] == 'quantile':
        q = self.ev(r[1], {}, ctx)
        if not isinstance(q, Num):
            raise refuse('RUN-DOMAIN', 'the level of random at quantile is %s' % fmt(q))
        return ('quantile', q.q)
    return ('mean', None)


def m_proj_bal(self, n, place, unit, d, env, ctx):
    """`bal(x, d) from t` (L §5.14.1, E §4.3)."""
    t = self.ev(n.proj['frm'], env, ctx)
    if isinstance(t, Hole):
        return t
    t = self.date_of(t, 'the day of a projection')
    if d < t:
        raise refuse('RUN-DOMAIN', 'bal(%s, %s) from %s: the day is before the projection\'s start' % (place, d, t))
    if t < self.m.S:
        # L §5.14.1 (round 12): "a t before S is a hole, HOLE-PRERUN: nothing before S is walked"
        return Hole([('before the run\'s start', place)])
    if getattr(n, 'start', False) and d == t:
        return self.bal_day(place, unit, d, K_start(d), ctx)        # before the projection counts anything
    clauses = self.proj_clauses(n.proj, ctx)
    key = K_end(d)
    if getattr(n, 'start', False):
        # at the start of d: through the day before, with what stands at that instant (L §5.14.1, §5.16)
        key = K_start(d)
        if not any(r[3].instant == (d, 'start') for r in self.readings(ctx)):
            d -= ONE_DAY
    w = self.proj_walk(ctx, t, n._leftout, clauses, place)
    if ctx.walk is not None:
        note_read(ctx.walk, place, True)
    w.run_to(d)
    v = self.read_state(w, place, unit, key)
    if ctx.partial and isinstance(v, Hole):
        # a projection's balance is a sum as the plain one is (L §5.18; tally 2.1.8 R15)
        v = self.partial_bal(w, place, unit, key, v)
    d = kday(key) if key == K_end(d) else kday(key) - ONE_DAY
    self.proj_regs(w, t, d)
    if clauses[1] and (not isinstance(v, Hole) or ctx.partial):
        # with uncertain partial: the uncertain amounts join the known part of a hole's linear form (L §5.18, §5.14;
        # tally 2.1.8 R15, B3 of group 3's review)
        v = self.proj_uncertain(w, place, unit, d, v, ctx)
    return v


def m_proj_regs(self, w, t, d):
    for mid in sorted(w.counted_leftout):
        days = [x for x in w.counted_leftout[mid] if t <= x <= d]
        if days:
            self.reg(('left out', '%s, %d instances, first %s' % (mid, len(days), min(days))))


def m_proj_uncertain(self, w, place, unit, d, v, ctx=None):
    add = Fraction(0)
    hs = []
    for x in w.uncertain:
        for g in x.legs:
            gd = g.day if isinstance(g.day, datetime.date) else day_lo(x.day)
            if gd is None or gd > d or gd < w.start:
                continue
            for p, s in ((g.frm, -1), (g.to, 1)):
                if isinstance(p, Thing) and p.name == place:
                    self.reg(('uncertain', x.id))
                    if x.coll is not None:
                        self.cur.merge(x.coll)
                    if isinstance(g.amount, Hole):
                        hs.append(self.partial_leg(g, s, ctx) if ctx is not None else g.amount)
                    elif isinstance(g.amount, TallyError):
                        raise g.amount
                    else:
                        add += s * g.amount.q
    if hs and ctx is not None and ctx.partial and not isinstance(v, Hole):
        return lin_fold(qty(v.q + add, unit), hs)
    if ctx is not None and ctx.partial and isinstance(v, Hole) and isinstance(v.lin, tuple) and v.lin[0] is not None:
        # the start balance plus the counted legs, linear in its hole terms and the uncertain legs (R15)
        k = v.lin[0]
        known = qty(k.q + add, unit) if k.money or k.u else Num(k.q + add, k.u)
        return lin_fold(known, [Hole(v.qs, (None, v.lin[1]))] + hs)
    if hs or isinstance(v, Hole):
        return merge(v, *hs)
    return qty(v.q + add, unit)


def m_modelled_account(self, w, place, unit, key, d):
    """`bal(x, d) modelled` is bal(x, d) in the model's own account (L §5.19; tally 2.1.8 R16): from x's last reading
    before day d (the opening, before the first; a reading on day d is what it is compared with), every booked movement
    of x since that is no observation, with every instance the observations stand in for (the modelled past) at the
    point its walk books it, up to the read's instant.
    Returns (lg, r0, ents, legs): r0 the start reading's index in lg (-1: the place's default), ents the log entries
    counted, legs the modelled instances' legs, (x, g, sign, key) or (x, None, err or hole, None) for an instance whose
    day is refused or a hole, which may fall anywhere."""
    from .walk import same_book_key
    st, lg, i = w.state(place, unit, key)
    r0 = -1
    if lg is not None:
        st0, _, i0 = w.state(place, unit, (d.toordinal(), -2, 0, '', 0))
        r0 = st0.rst if i0 >= 0 else -1
        if r0 < 0:
            r0 = next((j for j in range(i, -1, -1) if lg.ents[j].kind == 'reset' and
                       lg.ents[j].note == 'opening' and lg.ents[j].key[0] == d.toordinal()), -1)
    since = lg.ents[r0].key if (lg is not None and r0 >= 0) else None
    ents = []
    if lg is not None:
        for e in lg.ents[r0 + 1:i + 1]:
            if isinstance(e.mv, ObsMv) or e.kind == 'reset':
                # an observation is the reality the model is compared with; a reading on day d its comparison
                continue
            ents.append(e)
    legs = []
    for x in w.modelled:
        if x.unread:
            # on a course, read where it can count: dated since that reading, by the read's day, at the place (L §5.16)
            o = x.day.toordinal() if isinstance(x.day, datetime.date) else None
            ps = self.places_of(x, w.tctx)
            if o is not None and (o > key[0] or since is not None and o < since[0]) or ps and place not in ps:
                continue
        for g in x.legs:
            if not any(isinstance(p, Thing) and p.name == place for p in (g.frm, g.to)):
                continue
            if not isinstance(g.day, datetime.date) and day_lo(x.day) is None:
                bad = x.err if getattr(x, 'err', None) is not None else x.day if isinstance(x.day, Hole) else None
                if bad is not None:
                    legs.append((x, None, bad, None))
                continue
            bk = same_book_key(x, g)
            if bk > key or (since is not None and bk <= since):
                continue
            for p, s in ((g.frm, -1), (g.to, 1)):
                if isinstance(p, Thing) and p.name == place:
                    legs.append((x, g, s, bk))
    return lg, r0, ents, legs


def m_bal_modelled(self, place, unit, d, ctx, start=False):
    """`bal(x, d) modelled` (L §5.19; tally 2.1.8 R16): the account modelled_account gives, at the plain read's
    instant (`start` included), with its holes and refusals."""
    key = K_start(d) if start else K_end(d)
    w = self.walk_at(ctx, d, key)
    lg, r0, ents, legs = self.modelled_account(w, place, unit, key, d)
    if lg is None or r0 < 0:
        v = w.default(place, unit).val
    else:
        e = lg.ents[r0]
        v = e.val
        if e.qs:
            return Hole(e.qs)
    if v is None:
        return Hole([w.anchor_question(place)])
    q = v.q
    hs = []
    for e in ents:
        if e.kind in ('bad', 'pbad'):
            raise e.err
        if e.kind == 'delta':
            q += e.flow.q
        elif e.kind in ('hole', 'perm') and e.qs:
            hs.append(Hole(e.qs))
        if e.coll is not None:
            self.cur.merge(e.coll)
    for x, g, s, _bk in legs:
        if g is None:
            # an instance whose day is refused or a hole may fall on any day (L §8.4, §5.14 `on d`)
            if isinstance(s, TallyError):
                raise s
            hs.append(s)
            continue
        if x.coll is not None:
            self.cur.merge(x.coll)
        if isinstance(g.amount, Hole):
            hs.append(g.amount)
        elif isinstance(g.amount, TallyError):
            raise g.amount
        else:
            q += s * g.amount.q
    if hs:
        return merge(*hs)
    return qty(q, unit)


# -- flows (L §5.14.3) --------------------------------------------------------------------------------------------

def m_e_flows(self, n, env, ctx):
    sp = self.span_value(n.span, env, ctx)
    if isinstance(sp, Hole):
        return sp
    if sp.start is None or sp.start < self.m.S:
        # the read with its keys' values (L §8.1; tally 2.2.1, 235.6)
        from .evaluate import env_txt
        return Hole([('before the run\'s start', env_txt(n.ref, env))])
    fk = None
    if n.forkey is not None:
        fk = self.ev(n.forkey, env, ctx)
        if isinstance(fk, Hole):
            return fk
    if n._form == 'move':
        return self.flows_move(n, sp, fk, env, ctx)
    p = self.place_arg(n.ref, env, ctx)
    if isinstance(p, Hole):
        return p
    return self.flows_place(p.name, sp, env, ctx, fk=fk)


def mv_for(mv):
    """The period a movement is for (L §5.14.3, round 12): "A movement with no for (of a move without one, a pad, an
    observation that fulfils nothing) is for no period ...; an observation that fulfils an instance is for the
    instance's period"."""
    if mv is None:
        return None
    if getattr(mv, 'status', None) == 'observed':
        t = getattr(mv, 'target', None)
        return getattr(t, 'forp', None) if t is not None else None
    return getattr(mv, 'forp', None)


def m_flows_place(self, place, sp, env, ctx, fk=None):
    m = self.m

    def other_for(e):
        # `, for k` keeps only the movements for period k (L §5.14.3)
        if fk is None or e.mv is None:
            return False
        fp = mv_for(e.mv)
        t = getattr(e.mv, 'target', None) if getattr(e.mv, 'status', None) == 'observed' else None
        if fp is None and t is not None and getattr(t, 'decision', False):
            # a decision tuple's `for` is evaluated with its body, at its run: the row is for that period (L §5.14
            # `for k`; tally 2.3.1 statement F (c), P36 R3)
            ww = ctx.walk if ctx.walk is not None else self.main_walk(ctx, last)
            run = None
            while ww is not None and run is None:
                run = ww.decs.get(t.id)
                ww = ww.base
            fp = getattr(run, 'forp', None)
        if isinstance(fp, Hole):
            # a movement for a hole period: whether it counts is that hole (L §8.1; tally 2.3.1 P32 B5)
            holes.append(fp)
            return True
        return fp is None or vkey(fp) != vkey(fk)
    last = sp.end - ONE_DAY if sp.end is not None else m.E
    w = ctx.walk
    limit = K_end(last)
    if w is not None and ctx.wp is not None:
        t = kday(ctx.wp)
        note_read(w, place, last >= t)
        arr = getattr(w, 'in_arrival', None)
        if arr is not None and last >= t:
            # an arrival rule's running read of its arrival's day's end or later is RUN-CYCLE (L §5.14.1, 2.1-C7b-3)
            raise arrival_span_cycle(arr, 'flows(%s, %s)' % (place, span_text(sp)))
        if last > t:
            raise refuse('RUN-FUTURE', 'a decision on %s reads flows of %s through %s, after its day' % (
                t, place, last))
        if last == t:
            limit = ctx.wp
    else:
        w = self.main_walk(ctx, last)
    lo = K_before(sp.start)
    # E §4.3 step 1 (tally 2.1.2, issue #38): a projection's walk continues the walk it starts from, so the days up to
    # its start point are that walk's, as a balance reads them (Walk.default) and flows of a decision move do
    # (m_flows_move): each walk of the chain gives its entries up to the point the walk after it starts after
    chain = [(w, limit)]
    while chain[-1][0].base is not None:
        ww, cut = chain[-1]
        chain.append((ww.base, min(cut, ww.point)))
    units = sorted(set(u for ww, cut in chain for (p, u) in ww.logs if p == place and u != '*'))
    pu = m.place_unit(m.things[place])
    if pu not in (None, 'any'):
        units = [pu]
    totals = {}
    holes = []
    for w, limit in chain:
        self.flows_place_walk(w, limit, place, units, lo, sp, last, env, ctx, fk, other_for, totals, holes)
    if last > m.E:
        self.flows_post_e(chain[-1][0], place, sp, last, env, ctx, fk, totals, holes)
    # the money that may have moved there within the span (L §5.14.3)
    opened = {}
    for n, (ww, cut) in enumerate(chain):
        d1 = moved_by(cut)
        d0 = max(sp.start - ONE_DAY if sp.start is not None else ww.start - ONE_DAY,
                 moved_by(ww.point) if ww.base is not None else ww.start - ONE_DAY)
        if d0 >= d1:
            continue
        for u in [u for (p, u) in ww.opens if p == place] or [None]:
            x = ww.open_since(place, u, cut, d0)
            if x is not None and (x.terms or x.const):
                opened[u] = x if u not in opened else opened[u] + x
    w, limit = chain[0]
    for ad, e in w.before_regs.get(place, ()):
        if ad <= last:
            self.reg(e)
    # the joint model's own unlinked movements into the place on or before the span's last day (L §6.1, round 17b)
    self.joint_left_out(w, place, limit)
    if holes and ctx.partial and pu != 'any' and len(totals) <= 1 and (totals or units or pu):
        # flows is a sum of its movements (L §5.18; tally 2.1.8 R15): linear in each hole leg's amount
        if totals:
            u, q = list(totals.items())[0]
        else:
            u, q = (units[0] if len(units) == 1 else pu), 0
        if u is not None:
            return lin_fold(qty(q, u), holes)
    if holes:
        return merge(*holes)
    if opened:
        for u in opened:
            totals.setdefault(u, Fraction(0))
        if len(totals) == 1:
            u, q = list(totals.items())[0]
            return self.with_open(qty(q, u), opened[u], u)
    # L §5.14.3 (round 12): "Its unit is that of the places it reads ...; a place of unit any, movements in two
    # units, or an empty span whose unit load can't see is refused (LOAD-UNIT where load sees it, RUN-DOMAIN
    # otherwise)"
    if pu == 'any':
        raise refuse('RUN-DOMAIN', 'flows of %s, a place of unit any: it sums no one unit' % place)
    if len(totals) > 1:
        raise refuse('RUN-DOMAIN', 'flows of %s: movements in %s' % (place, ' and '.join(sorted(totals))))
    if not totals:
        if len(units) == 1:
            return qty(0, units[0])
        if pu not in (None, 'any'):
            return qty(0, pu)
        raise refuse('RUN-DOMAIN', 'flows of %s over a span with no movement: its unit is unknown' % place)
    u, q = list(totals.items())[0]
    return qty(q, u)


def m_refuse_ent(self, e):
    """A refused entry a read meets: its refusal, with the entries its reads gave (L §8.2 l.2248: a refusal lists them
    like a value; tally 2.2.1 P35, B1)."""
    for r in e.reg:
        self.reg(r)
    if e.coll is not None:
        self.cur.merge(e.coll)
    raise e.err


def m_flows_post_e(self, w, place, sp, last, env, ctx, fk, totals, holes):
    """flows of a place over days after E (E §2 Movements outside [S, E]; tally 2.1.7 S1, #93): the walk books none
    of them (walk.note_post_e), and flows counts them, a plan's instance with its amount and a decision's instance as
    a hole movement, HOLE-POSTRUN, since its amount reads a walk that doesn't hold its day (L §8.1)."""
    from .evaluate import HoleSignal
    w.read_plans(o for o in sorted(w.due) if max(sp.start, w.end + ONE_DAY).toordinal() <= o <= last.toordinal())
    for i in w.post_e:
        fp = mv_for(i) if fk is not None else None
        # a hole period reaches a `, for k` read after the run's end too: whether it counts is that hole (L §8.1;
        # tally 2.3.1 statement F (c), gap 1)
        fh = fp if isinstance(fp, Hole) else None
        if fk is not None and fh is None and (fp is None or vkey(fp) != vkey(fk)):
            continue
        if i.decision:
            if not sp.contains(i.day):
                continue
            try:
                ps = set()
                for ln, _d in i.move.legs:
                    for e in (ln.frm, ln.to):
                        p = self.ev(e, i.env, ctx)
                        ps.add(p.name if isinstance(p, Thing) else None)
            except (TallyError, HoleSignal):
                ps = {None}
            if place in ps or None in ps:
                holes.append(fh if fh is not None else Hole([('after the run\'s end', i.id)]))
            continue
        for lg in i.legs or ():
            lo, hi = day_lo(lg.day), day_hi(lg.day)
            if not isinstance(lo, datetime.date) or hi < sp.start or lo > last:
                continue
            sides = [s for q, s in ((lg.frm, -1), (lg.to, 1)) if isinstance(q, Thing) and q.name == place]
            if not sides:
                continue
            if i.err is not None:
                raise i.err
            if i.coll is not None:
                self.cur.merge(i.coll)
            if fh is not None:
                holes.append(fh)
                continue
            if isinstance(i.exists, Hole):
                holes.append(i.exists)
                continue
            if lo != hi and not (sp.contains(lo) and hi <= last):
                holes.append(carry_hole(Hole([('date within %s not precise enough for flows of %s' % (
                    lg.day.window_text(), place), i.id)]), lg.day))
                continue
            a = lg.amount
            if isinstance(a, TallyError):
                raise a
            if isinstance(a, Hole):
                holes.append(a)
                continue
            u = unit_of_value(a)
            for s in sides:
                totals[u] = totals.get(u, Fraction(0)) + s * a.q


def _reask(h, what):
    """A window's hole the walk worded for a balance, asked as the read's own question (§14: the printed question of
    a hole is the read's), each question carrying the days the walk's did."""
    from .evaluate import CARRY
    tail = ' not precise enough for a balance'
    qs = []
    for q in h.qs:
        t, nm = q
        if isinstance(t, str) and t.startswith('date within ') and t.endswith(tail):
            q2 = (t[:-len(tail)] + ' not precise enough for ' + what, nm)
            if q in CARRY and q2 not in CARRY:
                CARRY[q2] = CARRY[q]
            qs.append(q2)
        else:
            qs.append(q)
    return Hole(qs, h.lin)


def _zero_flow(f):
    """A window day's movement of a known amount 0 adds 0 to flows on whichever day it falls, so its value doesn't
    depend on the day (L §4.4; tally 2.1.8 P50, group 4's fix review: m2_g3_fix2_r3 fa, m2_gate8_window_moves)."""
    return f is not None and not isinstance(f, Hole) and getattr(f, 'q', None) == 0


def _zero_at(mv, place):
    """Whether every leg of mv at place is of a known amount 0 (_zero_flow)."""
    legs = [lg for lg in getattr(mv, 'legs', None) or ()
            if any(getattr(x, 'name', None) == place for x in (lg.frm, lg.to))]
    return bool(legs) and all(_zero_flow(lg.amount) for lg in legs)


def m_flows_place_walk(self, w, limit, place, units, lo, sp, last, env, ctx, fk, other_for, totals, holes):
    """One walk's part of flows of a place: its entries in (lo, limit], added to totals and holes."""
    # a movement at the place its day keeps outside the span: the reads that decided it (L §8.2 "a day outside the
    # span"; tally 2.2.1 P35, N1)
    st0 = getattr(sp, 'start', None)
    self.later_reads(w, place, lambda ld: ld is None or ld > last or (st0 is not None and ld < st0))
    # what holds for the whole walk (a refused movement whose places aren't known, a decision refused, a movement
    # whose day is a hole): a balance reads it (Walk.pstate), and so does a place's flows, which could count it
    # (L §8.4, L §5.14 `on d`: "a movement whose day is a hole makes every flows ... over a span it might fall in a
    # hole"); without this, such a movement was left out of flows in silence
    glog = w.logs.get(('*', '*'))
    if glog is not None:
        k0 = K_before(w.start) if getattr(w, 'start', None) is not None else None
        for e in glog.ents:
            if e.key > limit:
                continue
            if e.kind in ('bad', 'pbad') and (e.key >= lo or e.key == k0):
                # tally 2.1.7 R2 (#107): a refusal keyed before a day's first event is the refusal "from its day"
                # (K_before): a span that starts on that day may hold the movement, so its flows is refused too
                self.refuse_ent(e)
            if e.kind in ('perm', 'hole') and e.qs:
                holes.append(Hole(e.qs))
                if e.coll is not None:
                    self.cur.merge(e.coll)
    for u in units + ['*']:
        lg = w.logs.get((place, u))
        if lg is None:
            continue
        wins = {}
        closed = set()
        # a perm before the span is a hole of the span unless its window ended before it (an unperm: the decision has
        # fallen, walk.dec_win_end; B5 of group 3's review)
        perms = []
        # a `same` group is one movement, its day a hole bounded by its sides' days (rulings 17 B; L l.1359): a span
        # holding the first and the last counts it known (the first's hole and the last's `unsame` both inside), one
        # holding the last alone is its hole (G1's review, N9: p09 f_a, f_b)
        in_sp = [e for e in lg.ents if lo < e.key <= limit]
        before = set(e.qs for e in lg.ents if e.key <= lo and e.kind == 'hole' and e.qs)
        opened = set(e.qs for e in in_sp if e.kind == 'hole' and e.qs) - before
        closing = set(e.qs for e in in_sp if e.kind == 'unsame' and e.qs in opened)
        # a group opened before the span and closed after it may fall in it: the hole (p09 f_6)
        uns = {}
        for e in lg.ents:
            if e.kind == 'unsame' and e.qs:
                uns.setdefault(e.qs, []).append(e.key)
        for q in sorted(before, key=str):
            if q in uns and all(k > limit for k in uns[q]):
                holes.append(_reask(Hole(q), 'flows of %s' % place))
        prev_unsame = None
        for e in lg.ents:
            if prev_unsame is not None and e.kind == 'delta' and e.key == prev_unsame.key:
                # the leg the late `unsame` books: its group may have fallen before the span, so the hole stands; the
                # side is still the read's, listed (rulings 17 B: every side its line names, p10 fa)
                prev_unsame = None
                for r in e.reg:
                    self.reg(r)
                if e.coll is not None:
                    self.cur.merge(e.coll)
                continue
            prev_unsame = None
            if lo < e.key <= limit and e.kind == 'hole' and e.qs in closing:
                # the group's first side, counted known at its last: its register is still the read's (N1)
                for r in e.reg:
                    self.reg(r)
                if e.coll is not None:
                    self.cur.merge(e.coll)
                continue
            if lo < e.key <= limit and e.kind == 'unsame' and e.qs and e.qs not in opened:
                holes.append(_reask(Hole(e.qs), 'flows of %s' % place))
                prev_unsame = e
                continue
            if e.kind == 'delta' and e.wid is not None:
                closed.add(e.wid)
            if e.key <= lo:
                if e.kind == 'perm' and e.key <= limit:
                    perms.append(e)
                if e.kind == 'unperm':
                    perms = [x for x in perms if x.mv is not e.mv]
                if e.kind == 'pbad' and e.key <= limit:
                    # a refused movement whose day is a hole or refused may fall in the span, as perm's (R11)
                    self.refuse_ent(e)
                if e.kind == 'imp_on':
                    wins[e.wid] = e.win
                continue
            if perms:
                holes.extend(Hole(x.qs) for x in perms)
                perms = []
            if e.key > limit:
                if e.kind == 'delta' and e.wid is not None and e.wid in wins and not _zero_flow(e.flow):
                    holes.append(carry_hole(Hole([('date within %s not precise enough for flows of %s' % (
                        e.win.window_text(), place), e.mv.id)]), e.win))
                continue
            if e.kind in ('bad', 'pbad'):
                self.refuse_ent(e)
            if e.kind == 'imp_on':
                wins[e.wid] = e.win
                continue
            if other_for(e) or (fk is not None and e.kind == 'reset'):
                continue
            if e.kind == 'hole' and not e.qs:
                # a window side counted by another, ended here (Walk.book_leg): nothing to count
                continue
            if e.kind == 'mark':
                # a covered movement nothing fulfils: flows lists what the balance lists (P35; tally 2.2.1 P43 S5)
                for r in e.reg:
                    self.reg(r)
                if e.coll is not None:
                    self.cur.merge(e.coll)
                continue
            if e.kind in ('hole', 'perm'):
                lh = self.leg_lin(e.leg, e.sgn, e.qs) if ctx.partial and e.kind == 'hole' else None
                holes.append(_reask(Hole(e.qs, lh if lh is not None else False), 'flows of %s' % place))
                # its register too, as a balance takes it (Walk.cum): the joint model's own movement into a member's
                # place, a hole there, is listed under every result that reads the place (L §6.1, round 17; §8.2
                # left out:)
                for r in e.reg:
                    self.reg(r)
                if e.coll is not None:
                    self.cur.merge(e.coll)
                continue
            f = e.flow
            if f is None or e.kind not in ('delta', 'reset'):
                continue
            if e.kind == 'delta' and e.wid is not None:
                win = e.win
                if not (sp.contains(win.lo) and win.hi <= last):
                    if not _zero_flow(f):
                        holes.append(carry_hole(Hole([('date within %s not precise enough for flows of %s' % (
                            win.window_text(), place), e.mv.id)]), win))
                    continue
            for r in e.reg:
                self.reg(r)
            if e.coll is not None:
                self.cur.merge(e.coll)
            if isinstance(f, Hole):
                holes.append(f)
                continue
            totals[u] = totals.get(u, Fraction(0)) + f.q
        holes.extend(Hole(x.qs) for x in perms)
        # a movement whose window opened by the span's end and closes after the walk's end books no delta in this walk:
        # whether it falls in the span is the window's hole, as for one that closes after the span (L §4.4; tally
        # 2.1.8 §4, #169-e: a window crossing the run's end)
        for wid, win in sorted(wins.items(), key=lambda x: str(x[0])):
            overlaps = win.lo <= last and (sp.start is None or win.hi >= sp.start) if isinstance(win, Iv) else False
            if wid not in closed and overlaps and not (sp.contains(win.lo) and win.hi <= last):
                mv = next((e.mv for e in lg.ents if e.kind == 'imp_on' and e.wid == wid), None)
                if _zero_at(mv, place):
                    continue
                holes.append(carry_hole(Hole([('date within %s not precise enough for flows of %s' % (
                    win.window_text(), place), mv.id if mv is not None else place)]), win))


def m_flows_payments(self, n, mi, leg, keys, sp, last, fk, ctx):
    """flows(m[keys], span) of a plan: what its payments moved in the span, whichever place it left (L §5.14.3): the
    rows that name them, and of what is open the part that falls, or may fall, in the span."""
    from . import ranges
    if keys and len(keys) == len(mi.binds):
        one = self.tuple_inst(mi, keys, ctx)
        insts = [one] if one is not None else []
    else:
        insts = self.move_instances(mi, ctx)
    named = {}
    for tid, obs_ in self.link_targets(ctx).items():
        f0 = obs_[0].fulfils
        if f0[1] == mi.id and (not keys or tuple(_kv(k) for k in f0[2][:len(keys)]) == tuple(keys)):
            named[tid] = obs_
    d0 = (sp.start if sp.start is not None else self.m.S) - ONE_DAY
    total, u, holes, units = None, None, [], set()

    def count(a, sign):
        nonlocal total, u
        if isinstance(a, TallyError):
            raise a
        if isinstance(a, Hole):
            holes.append(a)
            return
        total = sign * a.q if total is None else total + sign * a.q
        u = unit_of_value(a)
        units.add(u)

    def for_it(i):
        # whether a movement is for the period asked for: a hole period is that hole
        if fk is None:
            return True
        if isinstance(i.forp, Hole):
            holes.append(i.forp)
            return False
        return i.forp is not None and vkey(i.forp) == vkey(fk)
    opened = None
    by_rows = set(named) - set(i.id for i in insts)
    for i in insts:
        if keys and tuple(_kv(k) for k in i.keys[:len(keys)]) != tuple(keys):
            continue
        if i.unread and isinstance(i.day, datetime.date) and i.day > last and i.id not in named:
            self.day_reads(i.day_coll)
            self.shown_by_now(i.day_coll, ctx)
            continue
        days = due_days(i)
        if i.id in named and (days is None or i.err is not None):
            by_rows.add(i.id)       # the rows answer a day that is a question, and a refusal
            continue
        if days is None:
            if i.exists is False:
                continue
            if i.err is not None:
                raise i.err
            holes.append(i.day)
            continue
        early = days[0] > last and i.id not in named
        c = self.push()
        try:
            st = self.status(i, ctx)
        finally:
            self.stack.pop()
        if early:
            self.day_reads(i.day_coll)
            continue
        self.cur.merge(c)
        self.shown_by_now(i.day_coll, ctx)
        e1 = self.s1_refusal(i.id, ctx)
        if e1 is not None:
            raise e1
        if st == 'none' and i.id not in named and sp.contains(days[1]) and i.coll is not None:
            self.cur.merge(i.coll)
        if st == 'refused' or i.err is not None:
            raise i.err
        sh = self.same_in_span(i, sp, ctx) if i.id not in named and st != 'none' else None
        if sh is not None:
            holes.append(sh)
            continue
        if isinstance(i.exists, Hole):
            holes.append(i.exists)
            continue
        if not for_it(i):
            continue
        pay = self.payment(i, ctx)
        for name in sorted(pay):
            lp = pay[name]
            if leg is not None and name != leg:
                continue
            self.payment_reads(i, lp, d0, last, ctx)
            for o, g, sign in lp.rows:
                self.count_row(o, g, name, sign, sp, ctx, count, holes)
            if lp.murky is not None:
                holes.append(lp.murky)
                continue
            for pc in lp.pieces:
                w, nm = (pc.out, pc.name) if pc.out is not None else (pc.in_, pc.ends()[0][3] if pc.ends() else pc.name)
                if w is None:
                    continue
                x = w.moved(last, pc.size, nm) - w.moved(d0, pc.size, nm)
                if not (x.terms or x.const):
                    continue
                if w.all is not None and pc.size.figure and sp.contains(w.all):
                    ha = self.same_rows_hole(i, name, ctx, 'amount')
                    if ha is not None:
                        holes.append(ha)
                        continue
                    err = self.leg_refused(i.id, name, ctx, i.day)
                    if err is not None:
                        raise err
                if i.coll is not None:
                    self.cur.merge(i.coll)
                units.add(pc.unit)
                u = pc.unit
                sign = way(pc.frm, pc.to, lp.leg, None)
                x = x * sign
                opened = x if opened is None else opened + x
    for tid in sorted(by_rows):
        for o, others in once_obs(self.m, self.obs_links_for(tid, ctx), ctx):
            if o.target is not None and fk is not None and not for_it(o.target):
                continue
            for g in o.legs:
                if leg is None or g.name == leg:
                    self.count_row(o, g, g.name, 1, sp, ctx, count, holes)
    if len(units) > 1:
        raise refuse('RUN-DOMAIN', 'flows of %s: movements in %s' % (mi.id, ' and '.join(sorted(units))))
    lt = getattr(n, '_t', None)
    if u is not None:
        known = qty(total or 0, u)
    elif lt is not None and lt.k == 'money':
        known = Money(total or 0, lt.cur)
    elif lt is not None and lt.k == 'num' and lt.u:
        known = Num(total or 0, lt.u)
    elif getattr(n, '_leg_unit', None) is not None:
        known = qty(total or 0, n._leg_unit)
    else:
        known = None
    if holes:
        if ctx.partial and known is not None and opened is None:
            return lin_fold(known, holes)
        return merge(*holes)
    if known is None:
        raise refuse('RUN-DOMAIN', 'flows of %s over a span with no movement: its unit is unknown' % mi.id)
    return self.with_open(known, opened, u)


def m_count_row(self, o, g, name, sign, sp, ctx, count, holes):
    """One row's leg in a sum of what its payment moved: on its own day, its disagreement with a row stated same a
    question (L §5.19)."""
    h = self.same_rows_hole(o, g.name, ctx)
    if h is not None and any(sp.contains(x.day) for x in [o] + self.same_others(o, ctx)
                             if isinstance(x.day, datetime.date)):
        holes.append(h)
        return
    if not (isinstance(g.day, datetime.date) and sp.contains(g.day)):
        return
    if o.coll is not None:
        self.cur.merge(o.coll)
    count(g.amount, sign)


def m_payment_reads(self, i, lp, d0, d1, ctx):
    """List what of a payment's leg may have gone otherwise on a day after d0 and by the end of d1 (L §8.2)."""
    for pc in lp.pieces:
        ps = [p.name for p in (pc.frm, pc.to) if isinstance(p, Thing)]
        cov = [x for p in ps for x in self.listed(p, ctx)] if len(set(ps)) > 1 else []
        for day, reg in pc.regs:
            a = max(day, d0 + ONE_DAY)
            if a <= d1 and without([(a, d1)], cov):
                self.reg(reg)
                if i.coll is not None:
                    self.cur.merge(i.coll)
    if lp.zero is not None and d0 < due_days(i)[0] <= d1:
        self.reg(('counted as 0', lp.zero))


def m_flows_move(self, n, sp, fk, env, ctx):
    """flows(m[keys], span [, for k]): the move's movements in the span, settlements included (L §5.14.3)."""
    m = self.m
    mi = m.moves[n._move]
    leg = getattr(n, '_leg', None)
    keys = self.move_keys(mi, getattr(n, '_mref', n.ref), n._convs, env, ctx)
    if isinstance(keys, Hole):
        return keys
    keys = [_kv(k) for k in keys]
    last = sp.end - ONE_DAY if sp.end is not None else m.E
    if not mi.decision:
        return self.flows_payments(n, mi, leg, keys, sp, last, fk, ctx)
    pre_holes = []
    if mi.decision:
        w = ctx.walk
        limit = None
        if w is not None and ctx.wp is not None:
            t = kday(ctx.wp)
            arr = getattr(w, 'in_arrival', None)
            if arr is not None and last >= t:
                # an arrival rule's running read of its arrival's day's end or later (L §5.14.1, 2.1-C7b-3)
                raise arrival_span_cycle(arr, 'flows(%s, %s)' % (mi.id, span_text(sp)))
            if last > t:
                raise refuse('RUN-FUTURE', 'a decision on %s reads flows of %s through %s, after its day' % (
                    t, mi.id, last))
            if last == t:
                limit = ctx.wp
        else:
            w = self.main_walk(ctx, last)
        insts = []
        for i in self.decision_instances(mi, ctx):
            run = None
            ww = w
            while ww is not None and run is None:
                run = ww.decs.get(i.id)
                ww = ww.base
            if run is None:
                if isinstance(i.day, datetime.date) and i.day > m.E and i.exists is not False:
                    # a decision instance after E: never walked, so its amount is a hole flows counts (E §2 Movements
                    # outside [S, E], HOLE-POSTRUN; tally 2.1.7 S1, #93), as a place's flows does (flows_post_e)
                    i._postrun = True
                    insts.append(i)
                    continue
                if isinstance(i.day, Hole) and i.exists is not False:
                    # L §5.14 on d (TX2-F2, writer 10): "A movement whose day is a hole makes every flows and binding
                    # over a span it might fall in a hole (G-MP-2). A day that is a hole and not a window has no
                    # bound, so that is every span": a decision instance with such a day has no walk point, and is
                    # counted as the hole it is
                    i._rawhole = True
                    insts.append(i)
                elif i.err is not None and day_lo(i.day) is None and i.exists is not False:
                    # a refused day may fall in any span: read below, its rows standing in where the cut applies one,
                    # else its refusal (L §8.4; tally 2.3.1 statement F, P36 R2)
                    insts.append(i)
                continue
            if limit is not None and run.point is not None and run.point >= limit:
                continue
            insts.append(run)
    elif keys and len(keys) == len(mi.binds):
        # one instance: its own cell, so a tuple that reads another of its move is no cycle (L §5.14 existence;
        # tally 2.3.1 R6, C-13.10)
        one = self.tuple_inst(mi, keys, ctx)
        insts = [one] if one is not None else []
    else:
        insts = self.move_instances(mi, ctx)
    total = None
    holes = list(pre_holes)
    u = None
    seen_units = set()
    counted = set()
    # the rows that name a tuple of this move stand in for it by the name in every read over movements (L §5.19
    # l.1718; tally 2.3.1 rulings 22, the critic's P1-C7): a tuple the model doesn't hold, one that is none here, or
    # one whose day is a hole is counted by its rows, on their own days
    named = {}
    for tid, obs_ in self.link_targets(ctx).items():
        f0 = obs_[0].fulfils
        if obs_ and f0[1] == mi.id and (not keys or tuple(_kv(k) for k in f0[2][:len(keys)]) == tuple(keys)):
            named[tid] = obs_
    by_rows = set(named) - set(i.id for i in insts)
    for i in insts:
        if keys and tuple(_kv(k) for k in i.keys[:len(keys)]) != tuple(keys):
            continue
        if i.unread and isinstance(i.day, datetime.date):
            if i.id not in named:
                if not sp.contains(i.day):
                    self.day_reads(i.day_coll)
                    self.shown_by_now(i.day_coll, ctx)
                    continue
            elif all(sp.contains(o.day) == sp.contains(i.day) for o in named[i.id]):
                # whether it is there decides only between its own day and its rows'
                by_rows.add(i.id)
                continue
            else:
                i.exists        # read: its row is there on its own day where it isn't (its status, once read)
        if i.id in named and (getattr(i, '_rawhole', False) or isinstance(i.day, Hole) or i.err is not None or
                              (mi.decision and getattr(i, 'status', None) == 'refused')):
            # a refused one too: the rows stand in by the name alone (tally 2.3.1 P32 B2)
            by_rows.add(i.id)
            continue
        if getattr(i, '_rawhole', False):
            if i.err is not None:
                raise i.err
            holes.append(i.day)
            continue
        if getattr(i, '_postrun', False):
            if sp.contains(i.day) and (fk is None or (i.forp is not None and vkey(i.forp) == vkey(fk))):
                holes.append(Hole([('after the run\'s end', i.id)]))
            continue
        if mi.decision and i.id not in named and i.err is not None and day_lo(i.day) is None and \
                not hasattr(i, 'point'):
            # a refused-day tuple, never run, that no row at this cut stands in for: its own state at this cut
            # (tally 2.3.1 P36 R2)
            st = self.status(i, ctx)
        elif mi.decision:
            st = i.status
        else:
            # judging its status reads its link; that read is this reader's only where the instance's day can fall in
            # the span: one out of it by its day rests on no link here (L §8.2, §5.19; tally 2.3.1 R2, item 6)
            c_st = self.push()
            try:
                st = self.status(i, ctx)
            finally:
                self.stack.pop()
            if not (isinstance(i.day, datetime.date) and not sp.contains(i.day)):
                self.cur.merge(c_st)
        if st == 'none' and i.id in named:
            by_rows.add(i.id)
            continue
        if st in ('none', 'uncertain'):
            if st == 'none' and not (isinstance(i.day, datetime.date) and not sp.contains(i.day)):
                # an observation fulfils it, so the link is refused: what rests on it is refused (L §8.4; tally 2.3.1
                # R6, C-13.6)
                bad = self.run_cache.get(('badlinks', self.wkey(ctx)), {}).get(i.id)
                if bad is not None:
                    if getattr(i, 'exist_coll', None) is not None:
                        self.cur.merge(i.exist_coll)
                    raise bad
            if st == 'none' and isinstance(i.day, datetime.date) and sp.contains(i.day) and \
                    getattr(i, 'coll', None) is not None and self.cur is not None:
                # an instance in the span whose when is false is read to be left out: its reads are the line's, as a
                # binding's (L §8.2; P48, r1_when f_mv: pinned: on_)
                self.cur.merge(i.coll)
            continue
        d = i.day
        if d is None and i.err is not None:
            # a movement whose day is refused may fall in any span: its refusal (L §8.4, tally 2.1.6)
            raise i.err
        if not mi.decision and i.day_coll is not None:
            self.shown_by_now(i.day_coll, ctx)
        if not mi.decision and st != 'modelled':
            # a movement stated same is in the span by every side's day (L §6.1 l.1797; tally 2.2.1 P36, N4)
            sh = self.same_in_span(i, sp, ctx)
            if sh is not None:
                holes.append(sh)
                continue
        if isinstance(d, Hole):
            if i.err is not None:
                # a refused movement whose day is a hole reaches every span as a hole day does, refused (L §8.4 "a
                # refused day as a hole one"; §8: a refusal outranks a hole; tally 2.3.1 R6, w3)
                raise i.err
            holes.append(d)
            continue
        if not sp.contains(d):
            if getattr(i, 'day_coll', None) is not None:
                # the reads that put its day outside the span (L §8.2; tally 2.2.1 P35, N1)
                self.day_reads(i.day_coll)
            continue
        if st == 'hole' and getattr(i, 'class_q', None):
            # booked on some of its window's days, modelled or left out on the rest (E §4.1 step 2, L §4.4)
            holes.append(carry_hole(Hole([('date within %s not precise enough for flows of %s' % (
                d.window_text(), mi.id), i.id)]), d))
            continue
        if fk is not None and not isinstance(i.forp, Hole) and (i.forp is None or vkey(i.forp) != vkey(fk)):
            continue
        if fk is not None and isinstance(i.forp, Hole) and st == 'modelled':
            # its rows are for the hole period: whether they count is that hole (L §8.1; tally 2.3.1 P32 N3)
            holes.append(i.forp)
            continue
        counted.add(id(i))
        e1 = self.s1_refusal(i.id, ctx)
        if e1 is not None:
            # an instance a class of rows stated same fulfils with another: what reads it is refused (S1, P42)
            raise e1
        if st == 'modelled':
            if mi.decision and getattr(i, 'exist_coll', None) is not None:
                # what decided the decision exists at its point rests under its link (G2's review finding 3)
                self.cur.merge(i.exist_coll)
            # on a day a statement covers, the observations that fulfil the instance stand in for it (L §5.14.3)
            obs = getattr(i, 'obs', None) or self.obs_links_for(i.id, ctx)
            bad = self.run_cache.get(('badlinks', self.wkey(ctx)), {}).get(i.id)
            if bad is not None:
                # its realised movement rests on a refused record (L §5.19, §8.4: a refusal propagates like a hole)
                raise bad
            if not obs:
                self.reg(('open', i.id))
                if i.coll is not None:
                    # what decided it, as the balance's open: entry carries it (P35; tally 2.2.1 P43 S5)
                    self.cur.merge(i.coll)
            # rows stated same are one movement, counted once by flows, their disagreement a HOLE-SAME (L §5.19)
            for o, others in once_obs(m, obs, ctx):
                for x in [o] + others:
                    if x.coll is not None:
                        self.cur.merge(x.coll)
                # the group's every row, its fulfils "stated on either row" (L §5.19)
                h = self.same_rows_hole(o, leg, ctx)
                if h is not None:
                    holes.append(h)
                    continue
                for lg in o.legs:
                    if leg is not None and lg.name != leg:
                        continue
                    a = lg.amount
                    if isinstance(a, Hole):
                        holes.append(a)
                        continue
                    total = a.q if total is None else total + a.q
                    u = unit_of_value(a)
                    seen_units.add(u)
            continue
        if i.coll is not None:
            # a refused result lists what it read like a value (L §8.2 One read set; tally 2.2.1, #208)
            self.cur.merge(i.coll)
        if not mi.decision:
            self.shown_by_now(i.coll, ctx)
        if st == 'refused' or i.err is not None:
            raise i.err
        if isinstance(i.exists, Hole):
            holes.append(i.exists)
            continue
        if st == 'past' and not getattr(i, 'obs', None):
            self.reg(('unfulfilled', i.id))
        if fk is not None and isinstance(i.forp, Hole):
            # a for the window doesn't decide (moves.body_over_law; L §4.4, #169-e): whether it counts is its hole
            holes.append(i.forp)
            continue
        for lg in i.legs:
            if leg is not None and lg.name != leg:
                continue
            a = lg.amount
            if isinstance(a, TallyError):
                raise a
            if isinstance(a, Hole):
                holes.append(self.partial_leg(lg, 1, ctx))
                continue
            ha = self.same_rows_hole(i, lg.name, ctx, 'amount') if not mi.decision else None
            if ha is not None:
                # its amount read from both sides: never one side's figure (L §6.1 l.1797; tally 2.2.1 P36, N4)
                holes.append(ha)
                continue
            err = self.leg_refused(i.id, lg.name, ctx, i.day) if a.q != 0 else None
            if err is not None:
                raise err
            total = a.q if total is None else total + a.q
            u = unit_of_value(a)
            seen_units.add(u)
    for tid in sorted(by_rows):
        for o, others in once_obs(m, self.obs_links_for(tid, ctx), ctx):
            for x in [o] + others:
                if x.coll is not None:
                    self.cur.merge(x.coll)
            if fk is not None:
                # the row is for the named tuple's period (L §5.14 `for k`)
                fp = o.target.forp if o.target is not None else None
                if isinstance(fp, Hole):
                    holes.append(fp)
                    continue
                if fp is None or vkey(fp) != vkey(fk):
                    continue
            h = self.same_rows_hole(o, leg, ctx)
            if h is not None:
                holes.append(h)
                continue
            for lg in o.legs:
                if leg is not None and lg.name != leg:
                    continue
                if not (isinstance(lg.day, datetime.date) and sp.contains(lg.day)):
                    continue
                a = lg.amount
                if isinstance(a, Hole):
                    holes.append(a)
                    continue
                total = a.q if total is None else total + a.q
                u = unit_of_value(a)
                seen_units.add(u)
    if mi.decision and self.trace_stack:
        # the runs of the walk this flows doesn't count are out of its read set: their traced reads go (L §8.2 One
        # read set: "nothing a list or a walk read for another reader"; tally 2.3.1 R2, P18)
        for i in insts:
            tsp = getattr(i, 'tspan', None)
            if tsp is not None and tsp[0] is not None and id(i) not in counted:
                drop = set(tsp[1])
                tsp[0].children = [c for c in tsp[0].children if id(c) not in drop]
    if holes and ctx.partial and len(seen_units) <= 1:
        # flows of a move is a sum of its movements (L §5.18; tally 2.1.8 R15)
        lt = getattr(n, '_t', None)
        known = qty(total or 0, u) if u is not None else (
            Money(total or 0, lt.cur) if lt is not None and lt.k == 'money' else
            Num(total or 0, lt.u) if lt is not None and lt.k == 'num' and lt.u else
            qty(total or 0, n._leg_unit) if getattr(n, '_leg_unit', None) is not None else None)
        if known is not None:
            return lin_fold(known, holes)
    if holes:
        return merge(*holes)
    # L §5.14.3 (round 12): the unit of flows of a move is its leg's places', known at load where they have one fixed
    # unit, otherwise taken from the movements it counts; movements in two units, or an empty span whose unit load
    # can't see, are refused (RUN-DOMAIN here)
    if len(seen_units) > 1:
        raise refuse('RUN-DOMAIN', 'flows of %s: movements in %s' % (mi.id, ' and '.join(sorted(
            str(x) for x in seen_units))))
    if u is None:
        lt = getattr(n, '_t', None)
        if lt is not None and lt.k == 'money':
            return Money(total or 0, lt.cur)
        if lt is not None and lt.k == 'num' and lt.u:
            return Num(total or 0, lt.u)
        pu = getattr(n, '_leg_unit', None)
        if pu is not None:
            return qty(total or 0, pu)
        raise refuse('RUN-DOMAIN', 'flows of %s over a span with no movement: its unit is unknown' % mi.id)
    return qty(total or 0, u)


# -- value (L §5.10) -----------------------------------------------------------------------------------------------

def m_e_value(self, n, env, ctx):
    from .evaluate import lin_of
    m = self.m
    p = self.place_arg(n.ref, env, ctx)
    if isinstance(p, Hole):
        return p
    place = p.name
    th = m.things[place]
    d = self.ev(n.d, env, ctx)
    if isinstance(d, Hole):
        return d
    d = self.date_of(d, 'the day of value')
    cur = n.cur
    priced = m.price_of(th)
    if th.base in m.kinds['assets'].subtree(m) and priced is None:
        # refused at load (check3.check_priced, L §5.10: LOAD-PRICE "asset <x> names no price input")
        raise refuse('LOAD-PRICE', 'asset %s names no price input' % place)
    if priced is not None and priced._mode == 'whole':
        # `priced p` with p a value in CUR: "priced p values a place whose single position is valued by the price
        # input p (tally 1's asset)" (L §5.7); `value` = p at d (L §5.10)
        v = self.priced_read(priced, th, None, d, n, env, ctx)
        if isinstance(v, Hole):
            if ctx.partial and priced._cur == cur and lin_of(v) is not None:
                # value passes its price on unchanged, so under partial its hole stays linear (L §5.18, tally 2.1.8
                # R15; T's STOP-REPORT 7, ASK-02)
                return Hole(v.qs, lin_of(v))
            return v
        amt, enc = v.q, v.enc
        if priced._cur != cur:
            pr = self.by_price(n, place, priced._cur, cur, d, env, ctx)
            if pr is None:
                raise refuse('LOAD-PRICE', 'value(%s) in %s holds units in %s and states no by' % (place, cur,
                                                                                                 priced._cur))
            if isinstance(pr, Hole):
                return pr
            if enc is not None or pr.enc is not None:
                enc = H.times(enc_of(v), enc_of(pr))
            amt = amt * pr.q
        return Num(amt, ((cur, 1),), enc=enc)
    pu = m.place_unit(th)
    if pu in (None, 'any'):
        w = self.main_walk(ctx, d) if ctx.walk is None else ctx.walk
        units = sorted(set(u for ww, _cut in w.chain() for (pp, u) in ww.logs if pp == place and u != '*'))
    else:
        units = [pu]
    if n.by is not None and priced is not None and priced._mode == 'unit' and priced._per != cur:
        # L §5.10 Value, §4.6 step 4 (tally 2.1.7 R4, F11a): a priced place's price has one home, so a `by` for a
        # position it already prices is a second claim on that price, tied (load refuses it for a place it sees)
        raise refuse('LOAD-PRICE', value_by_twice(n, place, priced._per))
    total, enc = Fraction(0), None
    holes = []
    ofq = None
    if getattr(n, 'of', None) is not None:
        # tally 2.1 (L §5.10): "value(x, d) in C [by p] of q is those parts at their prices"
        ofq = self.of_value(n.of, env, ctx)
        if isinstance(ofq, Hole):
            return ofq
    def price(u):
        pr = self.by_price(n, place, u, cur, d, env, ctx)
        if pr is None and priced is not None:
            per = self.priced_per(priced, th, u)
            if priced._cur != cur or per != u:
                raise refuse('LOAD-UNIT', 'value(%s) in %s: %s is priced in %s/%s, not %s/%s' % (
                    place, cur, place, priced._cur, per, cur, u))
            pr = self.priced_read(priced, th, u, d, n, env, ctx)
        elif pr is None:
            raise refuse('LOAD-PRICE', 'value(%s) in %s holds units in %s and states no by' % (place, cur, u))
        return pr
    from .evaluate import lin_of, lin_scale, lin_add
    # under partial, each hole position's term as a linear form (L §5.18; tally 2.1.8 R15): a hole number of units
    # at a known price, or a known number of units at a hole price; both holes, the plain hole
    lins = []
    for u in units:
        q = self.bal_day(place, u, d, K_end(d), ctx) if ofq is None else self.bal_of_day(place, u, d, K_end(d), ctx,
                                                                                         ofq)
        if isinstance(q, Hole):
            holes.append(q)
            if ctx.partial:
                pr = price(u) if u != cur else Num(1, (), isint=True)
                if isinstance(pr, Hole):
                    holes.append(pr)
                    lins.append(None)
                else:
                    lins.append(lin_scale(q.lin, pr) if isinstance(q.lin, tuple) else None)
            continue
        if u == cur:
            total += q.q
            continue
        if q.q == 0:
            continue
        pr = price(u)
        if isinstance(pr, Hole):
            holes.append(pr)
            if ctx.partial:
                lp = lin_of(pr)
                lins.append(lin_scale(lp, q) if lp is not None else None)
            continue
        total += q.q * pr.q
        if pr.enc is not None or q.enc is not None:
            # the price's interval, times the units held (L §7.3)
            enc = H.plus(enc or (Fraction(0), Fraction(0)), H.plus(H.times(enc_of(q), enc_of(pr)),
                                                                  (-q.q * pr.q, -q.q * pr.q)))
    if holes and ctx.partial and lins and all(lx is not None for lx in lins):
        acc = (Num(total, ((cur, 1),)), ())
        for lx in lins:
            acc = lin_add(acc, lx)
        return Hole(set().union(*[h.qs for h in holes]), acc)
    if holes:
        return merge(*holes)
    return Num(total, ((cur, 1),), enc=None if enc is None else H.plus(enc, (total, total)))


def enc_of(v):
    from .evaluate import enc_of
    return enc_of(v)


def value_by_twice(n, place, u):
    """LOAD-PRICE's form for a `by` that prices a position its place's price already gives (L §8.3)."""
    from .check import _txt
    by = ('last(%s)' % _txt(n.by)) if getattr(n, 'bylast', False) else _txt(n.by)
    return "value(%s) by %s: %s's price already gives its %s" % (place, by, place, u)


def m_by_price(self, n, place, u, cur, d, env, ctx):
    """The price of unit u in cur that value's `by` gives on day d (L §5.10): a named price read at the unit, or an
    expression with its keys (`by last(ref)` with keys is last(ref, d)), one path for every position, a place valued
    whole included (tally 2.1.7 R6, #126c); None when the read states no by. A unit that comes with the value is
    checked here, in load's words (L §8.4; tally 2.1.7 R5)."""
    if getattr(n, '_price_expr', False):
        pr = self.ev(getattr(n, '_by_expr', None) or n.by, env, ctx.but(law=d))
        if pr is NONE:
            raise refuse('RUN-NONE', 'the price of %s in %s on %s is none here' % (u, cur, d))
    elif getattr(n, '_price', None):
        pr = self.price_read(n._price, [Thing(u)], d, n, env, ctx, place, u)
    else:
        return None
    if isinstance(pr, Hole):
        return pr
    want = tuple(sorted([(cur, 1), (u, -1)]))
    if not isinstance(pr, Num) or tuple(sorted(pr.u)) != want:
        raise refuse('RUN-DOMAIN', 'value(%s) in %s: the price %s is not in %s/%s' % (place, cur, fmt(pr), cur, u))
    return pr


def m_priced_per(self, pn, th, u):
    """The unit a place's price is per at a position of unit u (L §3.2 `num CUR/u` with u the key; tally 2.1.7 B3):
    a price keyed by unit is per the key it is read at, the position's unit, or the place's own where it is keyed by
    the place."""
    per = pn._per
    if per is None or not per.startswith('$'):
        return per
    m = self.m
    kind, pid = pn._r
    info = m.inputs[pid] if kind == 'input' else m.defs[pid]
    dom = info.binds[0].dom if info.binds else None
    if dom is not None and dom[0] == 'kind' and m.thing_in(th.name, dom[1]):
        return m.place_unit(th)
    return u


def m_priced_read(self, pn, th, u, d, n, env, ctx):
    """The price a place is stated `priced` by, at the value's day d (L §5.10, round 10): `priced last(p)`
    reads p with its carry, last(p[k], d) (L §4.6); a plain `priced p` reads p as any reading is read (a
    hole on a day with no reading). p is keyed by nothing, by the place's kind, or by its positions' unit."""
    m = self.m
    kind, pid = pn._r
    info = m.inputs[pid] if kind == 'input' else m.defs[pid]
    ks = []
    ex = getattr(pn, '_expr', None)
    if ex is not None:
        # a reference with its keys (L §2.3 price), the place section's key variables bound to the place's keys
        pi, r = ex
        e2 = dict(env)
        if pi is not None and getattr(th, 'place', None) is pi:
            for b, k in zip(pi.binds, th.keys):
                e2[b.var] = k
        ks, hole = self.key_values(info, r.keys, r._convs, e2, ctx.but(law=d))
        if hole is not None:
            return hole
    elif info.binds:
        b = info.binds[0]
        dom = b.dom
        if dom[0] == 'kind' and m.thing_in(th.name, dom[1]):
            ks = [Thing(th.name)]
        elif dom[0] == 'kind' and u is not None and u in m.things and m.thing_in(u, dom[1]):
            ks = [Thing(u)]
        else:
            raise refuse('LOAD-KEY', '%s is priced by %s, keyed by %s, which holds neither %s nor its unit' % (
                th.name, pid, dom[1], th.name))
    c = ctx.but(law=d)
    if kind == 'def':
        v = self.read_def(info, ks, c)
    elif pn.last:
        v = self.last_of(info, ks, d, env, c)
    else:
        v = self.read_input(info, ks, c)
    if v is NONE:
        return Hole([('%s has no price in %s on %s' % (u or th.name, n.cur, d), '%s[%s]' % (
            pid, ', '.join(key_text(k) for k in ks)))])
    for f in getattr(pn, '_fields', ()):
        # `priced p.f`: the field of the record read (L §2.3 ref, §5.10; tally 2.1.7 S2, #101)
        if isinstance(v, Hole):
            return v
        v = v.get(f)
    return v


def m_price_read(self, pid, keys, d, n, env, ctx, place, u):
    m = self.m
    if getattr(n, '_price_kind', 'input') == 'def':
        # a price def keyed by unit (L §5.10), read at the value's day
        info = m.defs[pid]
        v = self.read_def(info, keys, ctx.but(law=d))
        if v is NONE:
            return Hole([('%s has no price in %s on %s' % (u or place, n.cur, d), '%s[%s]' % (
                pid, ', '.join(key_text(k) for k in keys)))])
        return v
    inf = m.inputs[pid]
    ks = keys if inf.binds else []
    if inf.binds:
        b = inf.binds[0]
        if b.dom[0] == 'kind' and keys and not m.thing_in(keys[0].name, b.dom[1]):
            ks = keys
    c = ctx.but(law=d)
    if getattr(n, 'bylast', False):
        v = self.last_of(inf, ks, d, env, c)
    else:
        v = self.read_input(inf, ks, c)
    if isinstance(v, Hole) or v is NONE:
        if v is NONE or isinstance(v, Hole):
            return Hole([('%s has no price in %s on %s' % (u or place, n.cur, d), '%s[%s]' % (
                pid, ', '.join(key_text(k) for k in ks)))]) if v is NONE else v
    return v


# -- covered, gap, observed, unit (L §5.19, §5.10) ----------------------------------------------------------------

def m_c_covered(self, n, env, ctx):
    """covered(x, span): versions known by the cut cover x on every day of the span (L §5.19); never a hole (L §8.1)."""
    p = self.ev(n.args[0], env, ctx)
    if isinstance(p, Hole) or p is NONE:
        return False
    from .evaluate import HoleSignal
    try:
        sp = self.span_value(n.args[1], env, ctx)
    except HoleSignal:
        # a span whose end is a window isn't known to be covered, as one whose end is a `?` isn't: false, never the
        # window's hole (L §8.1; tally 2.3, the lead's P7, rulings item 12)
        return False
    if isinstance(sp, Hole):
        return False
    if sp.start is None or sp.end is None:
        return False
    return covers_all([s for s, v in self.coverage(ctx).get(p.name, ())], sp)


def covers_all(spans, sp):
    """Whether the spans cover every day of span sp."""
    spans = sorted(spans, key=lambda s: s.start or datetime.date.min)
    d = sp.start
    while d < sp.end:
        nxt = None
        for s in spans:
            if s.contains(d):
                e = s.end
                if e is None:
                    return True
                if nxt is None or e > nxt:
                    nxt = e
        if nxt is None:
            return False
        d = nxt
    return True


def m_c_gap(self, n, env, ctx):
    """gap(x, d): the gap at the last stated reading of x on day d (L §5.19)."""
    m = self.m
    p = self.place_arg(n.args[0], env, ctx)
    if isinstance(p, Hole):
        return p
    d = self.ev(n.args[1], env, ctx)
    if isinstance(d, Hole):
        return d
    d = self.date_of(d, 'the day of gap')
    w = self.main_walk(ctx, d)
    gs = w.gaps.get((p.name, d))
    if not gs:
        ends = self.run_ends(p.name, d)
        if ends is not None and any(iid == 'stated' and pl == p.name and r.instant[0] == d
                                    for iid, pl, u, r in self.readings(ctx)):
            # a reading at an instant outside [S, E]: the booked balance it is less is the run's hole there, so the
            # gap is too (L §5.19 gap, L §8.1 HOLE-PRERUN, HOLE-POSTRUN; tally 2.1.8 #159)
            return ends
        return Hole([('stated[%s] has no reading at %s' % (p.name, d), 'stated[%s]' % p.name)])
    gs = sorted(gs, key=lambda x: x[0])
    key, gap, r, role, unit, bc = gs[-1]
    self.cur.merge(bc)
    self.cur.rows[r.sid] = r
    if isinstance(gap, TallyError):
        raise gap
    return gap


def m_c_observed(self, n, env, ctx):
    """observed(m[k]): the realised movement of a planned instance, or none (L §5.19)."""
    m = self.m
    a = n.args[0]
    v = self.e_moveref(a, env, ctx)
    if isinstance(v, Hole):
        return v
    mi = m.moves[a._r[1]]
    obs = self.obs_links_for(v.id, ctx)
    # the rows that name it, by the name alone, whatever its existence (L §5.19; tally 2.3.1 rulings 22)
    bad = self.run_cache.get(('badlinks', self.wkey(ctx)), {}).get(v.id)
    if bad is not None:
        raise bad
    if not obs:
        return NONE
    legs = []
    # rows stated same are one movement, counted once (L §5.19: "counted once by observed(m[k])"); where they
    # disagree, the leg's amount is the disagreement's hole, HOLE-SAME
    once = once_obs(m, obs, ctx)
    for o in obs:
        self.cur.rows[o.row.sid] = o.row
    for ld in m.kind_legs(mi.kind):
        tot = None
        frm = to = None
        day = None
        hole = dhole = None
        for o, others in once:
            # per fact (tally 2.2.1 P36; P48, the tests session's F-C): the amount's hole where the rows' amounts
            # differ, the day's where their days do; a fact they agree on is its value
            h = self.same_rows_hole(o, ld.name, ctx, 'amount')
            if hole is None:
                hole = h
            hd = self.same_rows_hole(o, ld.name, ctx, 'day')
            if dhole is None:
                dhole = hd
            for lg in o.legs:
                if lg.name != ld.name:
                    continue
                # L §5.19: "a leg's from or to is none where their legs name different places"
                if tot is None:
                    frm, to = lg.frm, lg.to
                else:
                    if frm is not NONE and vkey(frm) != vkey(lg.frm):
                        frm = NONE
                    if to is not NONE and vkey(to) != vkey(lg.to):
                        to = NONE
                tot = lg.amount if tot is None else Num(tot.q + lg.amount.q, tot.u, money=tot.money)
                day = lg.day if day is None or lg.day > day else day
        if tot is None:
            # unreachable: an observation that lacks a leg of the instance it fulfils is RUN-RECORD (L §5.19)
            raise refuse('RUN-RECORD', 'the observations fulfilling %s lack its leg %s' % (v.id, ld.name))
        if hole is not None:
            tot = hole
        if dhole is not None:
            day = dhole
        legs.append((ld.name, Rec([('from', frm), ('to', to), ('amount', tot), ('day', day)])))
    day = max(o.day for o in obs)
    return Rec(legs + [('day', day)])


def m_c_unit(self, n, env, ctx):
    if getattr(n, '_uq', False):
        # unit(q) of a quantity: the unit as a key of the unit kind that holds it (L §5.10 Kind and unit)
        v = self.ev(n.args[0], env, ctx)
        if isinstance(v, Hole):
            return v
        if v is NONE:
            raise refuse('RUN-NONE', '%s is none here: a quantity' % env_txt(n.args[0], env))
        us = list(getattr(v, 'u', None) or ())
        # in load's words (L §8.4 R-load, 2.1.7's R5; tally 2.2.1, 233.c)
        if not isinstance(v, Num) or len(us) != 1 or us[0][1] != 1:
            raise refuse('RUN-DOMAIN', 'unit of %s: a plain number or a compound unit is a key of no unit kind'
                         % fmt(v))
        if us[0][0] not in CURRENCIES and us[0][0] not in self.m.unit_kind_keys:
            raise refuse('RUN-DOMAIN', 'unit of %s: %s is a quantity unit, a key of no unit kind' % (fmt(v), us[0][0]))
        return Thing(us[0][0])
    p = self.place_arg(n.args[0], env, ctx)
    if isinstance(p, Hole):
        return p
    u = self.m.place_unit(self.m.things[p.name])
    if u in (None, 'any'):
        # a place of unit any has no one unit (L §5.10 Kind and unit, round 7c; §8.4)
        raise refuse('RUN-DOMAIN', 'unit(%s) of a place of unit any: it has no one unit' % p.name)
    if u not in CURRENCIES and u not in self.m.unit_kind_keys:
        # L §5.10 (round 12): "a quantity unit (unit hour …, §5.4) is a key of no unit kind, so unit(x) of either place
        # is refused (§8.4)"
        raise refuse('RUN-DOMAIN', 'unit(%s): its unit %s is a quantity unit, a key of no unit kind' % (p.name, u))
    return Thing(u)


def m_last_of(self, info, keys, d, env, ctx):
    """last(p[k], d) (L §4.6), for value(...) by last(p) and priced last(p) (L §5.10): last's own carry, its held
    mark with it (tally 2.1.7 R6, #123); NONE where no row began, the price's hole (HOLE-PRICE) at its reader."""
    return self.last_value(info, keys, d, ctx)
