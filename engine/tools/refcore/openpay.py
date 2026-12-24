"""What a payment asks for, and what of it is open (L §5.14.3, §5.14.4, §5.19; E §5; tally 2.4).

An instance of a plan is a payment. For one leg of it, `leg_pay` gives:

- the changes: what each version known after its due day added or took off (`m_changes_of`), and what a move over
  `adjustments` settles of them on a day of its own;
- its parts: the sum its rule asks for on its own day, and each settled change on its own;
- what the rows that name it have moved of them, earliest part first, and what they moved beyond (paid above);
- what the saying that holds answers of the rest;
- its pieces: each a sum with, for either end, the days on which it may still move (`When`).

`When.moved(d)` is how much of a piece had moved by the end of day d: nothing, all of it, or an unknown
(`ways.Unknown`), one for each open day. The walk adds these to the balances (walk.Walk.opens), a read takes the
difference between two days, so a reading ends what lies before it and equal unknowns cancel.
"""
import datetime
from fractions import Fraction

from .dates import ONE_DAY, next_day
from .errors import TallyError, LoadError, load_now
from .model import visible, _kv, key_text
from .values import Num, Hole, Thing, Mv, Iv, CURRENCIES, fmt, vkey

ZERO = Fraction(0)


def bind(E):
    for name, fn in list(globals().items()):
        if name.startswith('m_'):
            setattr(E, name[2:], fn)


def money(q, u):
    from .moves import qty
    return fmt(qty(q, u))


# -- sums of unknowns ------------------------------------------------------------------------------------------------

def const(q):
    from .ways import Sum
    return Sum(Fraction(q), {})


def unknown(name, instant):
    from .ways import Sum, Unknown
    return Sum(ZERO, {Unknown(name[0], name[1], name[2], instant): Fraction(1)})


class Size:
    """How much money a piece is: a figure, or a sum that hangs on what of other pieces had moved, or on a fact nobody
    told. most: the most it can be, None without a limit."""
    __slots__ = ('q', 'sum', 'most')

    def __init__(self, q, sum=None, most=None):
        self.q = q                  # the figure; the known part, where it hangs on unknowns
        self.sum = sum              # ways.Sum, or None for a figure
        self.most = q if sum is None else most

    @property
    def figure(self):
        return self.sum is None

    def value(self):
        return const(self.q) if self.sum is None else self.sum

    def tag(self):
        return str(self.q) if self.sum is None else 'of %s' % self.most


class When:
    """The days on which money moves at one end: `days`, the open ones as (first, last or None for no end), and `all`,
    the day from whose end on all of it has moved, or None where nobody says that it did."""
    __slots__ = ('days', 'all')

    def __init__(self, days, all):
        self.days = tuple(days)
        self.all = all

    def key(self):
        return self.days, self.all

    @property
    def fixed(self):
        """Whether it moves on one day and no other."""
        return self.all is not None and (not self.days or self.days == ((self.all, self.all),))

    def instant(self, d):
        """The last day by the end of d on which any of it may have moved, or None."""
        last = None
        for a, b in self.days:
            if a > d:
                break
            last = d if b is None or d <= b else b
        return last

    def moved(self, d, size, name):
        if self.all is not None and d >= self.all:
            return size.value()
        t = self.instant(d)
        return const(0) if t is None else unknown(name, t)


def fixed(d):
    return When(((d, d),), d)


def without(days, covered):
    """The days (first, last or None) less the covered stretches [(first, last)], as stretches in order."""
    out = list(days)
    for ca, cb in covered:
        new = []
        for a, b in out:
            if cb < a or b is not None and ca > b:
                new.append((a, b))
                continue
            if a < ca:
                new.append((a, ca - ONE_DAY))
            if b is None or cb < b:
                new.append((cb + ONE_DAY, b))
        out = new
    return sorted(out, key=lambda x: x[0])


# -- what is told of a place --------------------------------------------------------------------------------------

def m_listed(self, place, ctx):
    """The stretches of days listed for a place, joined, in order (L §5.19 Coverage)."""
    key = ('listed', place, self.wkey(ctx))
    out = self.run_cache.get(key)
    if out is None:
        spans = []
        for span, _v in self.coverage(ctx).get(place, ()):
            a = span.start if span.start is not None else self.m.S - ONE_DAY
            b = span.end - ONE_DAY if span.end is not None else self.m.E
            spans.append((a, b))
        out = []
        for a, b in sorted(spans):
            if out and a <= out[-1][1] + ONE_DAY:
                out[-1] = (out[-1][0], max(out[-1][1], b))
            else:
                out.append((a, b))
        self.run_cache[key] = out
    return out


def m_shown_to(self, place, ctx):
    """The last day listed or stated for a place (an opening is neither), or None."""
    key = ('shown', place, self.wkey(ctx))
    if key in self.run_cache:
        return self.run_cache[key]
    listed = self.listed(place, ctx)
    out = listed[-1][1] if listed else None
    for iid, p, _u, r in self.readings(ctx):
        if iid != 'stated' or p != place or not isinstance(r.val, Num):
            continue
        d, pos = r.instant
        d = d - ONE_DAY if pos == 'start' else d
        if out is None or d > out:
            out = d
    self.run_cache[key] = out
    return out


def is_listed(listed, d):
    return any(a <= d <= b for a, b in listed)


def m_life_of(self, place, ctx):
    """(first day, last day) a place lives, None for a side without one."""
    th = self.m.things.get(place)
    try:
        sp = self.m.lifespan(th, ctx.cut) if th is not None else None
    except TallyError:
        sp = None
    if sp is None:
        return None, None
    return sp.start, sp.end - ONE_DAY if sp.end is not None else None


# -- changes: what a version known after the due day adds or takes off (L §5.14.3) ------------------------------------

def due_days(i):
    """(first, last) of the days a payment's rule gives, or None where the day is a question."""
    d = i.day
    if isinstance(d, Iv) and isinstance(d.lo, datetime.date):
        return d.lo, d.hi
    return (d, d) if isinstance(d, datetime.date) else None


def m_payment_states(self, i, ctx):
    """[(None or the day known, its versions, the instance as told then)]: what the payment asked for by the end of its
    last due day, and after each version known later that may bear on it."""
    key = ('pstates', i.id, self.wkey(ctx))
    out = self.run_cache.get(key)
    if out is not None:
        return out
    if key in self.inst_active:
        raise refuse('RUN-CYCLE', '%s reads its own changes' % i.id)
    mi, tctx, K = i.move, self.tctx(ctx), ctx.cut
    days = due_days(i)
    steps = []
    if days is not None and days[1] < K and not mi.decision:
        reads = self.move_read_items(mi)
        any_ = ('balances',) in reads
        steps = [(c, vs) for c, vs in self.known_dates() if days[1] < c <= K and
                 (any_ or any(self.version_items(v) & reads for v in vs))]
    if not steps:
        out = [(None, (), i)]
    else:
        self.inst_active.add(key)
        try:
            out = []
            for c, vs in [(None, ())] + steps:
                j = i if c is not None and c == steps[-1][0] else \
                    self.eval_inst(mi, i.env, i.keys, tctx, at_cut=c if c is not None else days[1])
                if j is None or j.err is not None:
                    continue
                if not self.keys_seen(mi, i.keys, c if c is not None else days[1]):
                    j.exists = False
                out.append((c, vs, j))
        finally:
            self.inst_active.discard(key)
    self.run_cache[key] = out
    return out


def refuse(code, msg):
    from .moves import refuse as f
    return f(code, msg)


def asked(j, name):
    """What the instance as told asks for on a leg: (the leg or None, its amount, never below 0)."""
    if j.exists is False:
        return None, ZERO
    for lg in j.legs:
        if lg.name == name:
            a = lg.amount
            return lg, max(a.q, ZERO) if isinstance(a, Num) else a
    return None, ZERO


def m_changes_of(self, i, ctx):
    """The changes of a payment, per leg, in the order they were known (AdjMv): one a version's day."""
    from .moves import AdjMv, qty
    key = ('changes', i.id, self.wkey(ctx))
    out = self.run_cache.get(key)
    if out is not None:
        return out
    out = []
    states = self.payment_states(i, ctx)
    names = []
    for _c, _vs, j in states:
        for lg in j.legs:
            if lg.name not in names:
                names.append(lg.name)
    for name in names:
        prev = None
        for c, vs, j in states:
            lg, q = asked(j, name)
            if not isinstance(q, Fraction):
                prev = None
                continue
            if prev is not None and q != prev[1]:
                leg = lg or prev[0]
                a = AdjMv(i, leg, qty(q - prev[1], leg.unit), c, self.step_versions(j, vs))
                a.coll = j.coll
                out.append(a)
            if prev is None and c is not None and lg is None:
                continue
            prev = (lg or (prev[0] if prev else None), q)
    out.sort(key=lambda a: a.order)
    self.run_cache[key] = out
    return out


def m_adjustments(self, ctx):
    """Every change of the timeline, for a binding over `adjustments` (L §5.14.3)."""
    key = ('adjs', self.wkey(ctx))
    out = self.run_cache.get(key)
    if out is not None:
        return out
    if key in self.inst_active:
        raise refuse('RUN-CYCLE', 'the adjustments read themselves (a measured move reads adjustments)')
    self.inst_active.add(key)
    try:
        out = []
        for mi in self.plan_moves():
            if self.settlement_move(mi):
                continue
            for i in self.plan_list(mi, ctx):
                if not i.unread and not self.m_left_out(i):
                    out.extend(self.changes_of(i, ctx))
        out.sort(key=lambda a: a.order)
    finally:
        self.inst_active.discard(key)
    self.run_cache[key] = out
    return out


def m_m_left_out(self, i):
    """Whether a payment is outside the run by its day (L §5.14.3; a scenario's `from`, §6.4)."""
    days = due_days(i)
    return days is not None and (days[1] < self.m.S or days[0] > self.m.E or self.scen_early(i, days[0]))


def m_settling(self, i, ctx):
    """{change id: (its settling instances, whether one says that it never moves)} of one payment (L §5.14.3)."""
    adjs = self.changes_of(i, ctx)
    out = {}
    if not adjs:
        return out
    byid = {a.id: a for a in adjs}
    for mi in self.plan_moves():
        if not self.settlement_move(mi):
            continue
        for s in self.settle_candidates(mi, adjs, ctx):
            f = s.fulfils
            if s.exists is False or not isinstance(f, Mv) or f.id not in byid:
                continue
            if s.err is not None:
                raise s.err
            got, never = out.get(f.id, ([], False))
            if self.m.kind_legs(s.kind):
                got.append(s)
            else:
                never = True
            out[f.id] = got, never
    return out


def way(frm, to, lg, what):
    """+1 where a movement between frm and to runs the leg's way, -1 where it runs against it (L §5.19)."""
    f, t, lf, lt = vkey(frm), vkey(to), vkey(lg.frm), vkey(lg.to)
    if f == lf or t == lt:
        return 1
    if f == lt or t == lf:
        return -1
    if what is None:
        return 1            # it pays from another place, whichever (L §5.19)
    raise refuse('RUN-RECORD', '%s touches neither place of its leg' % what)


# -- sayings (L §5.14.4) ---------------------------------------------------------------------------------------------

WIDTH = {'leg': 0, 'pay': 1, 'move': 2, 'place': 3}


def m_sayings(self, ctx):
    """The rows of `said` the cut sees, the latest restatement of each, by what they are about."""
    key = ('said', self.wkey(ctx))
    out = self.run_cache.get(key)
    if out is not None:
        return out
    from .loader import row_layer
    m = self.m
    by = {}
    for r in getattr(m, 'said_rows', ()):
        if not self.world_ok(r.version, ctx) or not visible(r.known, ctx.cut):
            continue
        cur = by.get(r.key)
        if cur is None or (row_layer(m, r), r.known) > (row_layer(m, cur), cur.known):
            by[r.key] = r
    out = {}
    for k in sorted(by):
        r = by[k]
        if r.about is not None:
            out.setdefault((r.about[0], r.about[1]), []).append(r)
    self.run_cache[key] = out
    return out


def m_said_of(self, i, lg, above, ctx, places=()):
    """The sayings about one leg of a payment by width, narrowest first, each the latest whole: [[rows]]."""
    says = self.sayings(ctx)
    if not says:
        return []
    days = due_days(i)
    out = []
    ends = [p.name for p in (lg.frm, lg.to) if isinstance(p, Thing)] + [p for p in places if p]
    for w, ids in (('leg', ['%s.%s' % (i.id, lg.name)]), ('pay', [i.id]), ('move', [i.move.id]), ('place', ends)):
        rs = [r for x in ids for r in says.get((w, x), ()) if r.above == above and
              (r.over is None or days is not None and r.over.contains(days[0]))]
        if rs:
            top = max((r.known, r.version.id) for r in rs)
            out.append(sorted((r for r in rs if (r.known, r.version.id) == top), key=lambda r: r.key))
    return out


ORDER = {'never': 0, 'moved': 1, 'comes': 2}


def say_order(rows):
    """`never` first, then `moved`, then `comes`, each by day, the one without a sum last (L §5.14.4)."""
    return sorted(rows, key=lambda r: (r.amount is None, ORDER[r.answer],
                                       r.day if isinstance(r.day, datetime.date) else datetime.date.min, r.key))


def said_text(r):
    """`rent[2026-01] comes 2026-01-27` … (forms.md §4): of, span, answer, day or `planned`, sum, `, above`."""
    s = r.of_text
    if r.over_text:
        s += ' over %s' % r.over_text
    s += ' ' + r.answer
    if r.answer != 'never':
        s += ' ' + (r.day.isoformat() if isinstance(r.day, datetime.date) else 'planned')
        if r.amount is not None:
            s += ' ' + fmt(r.amount)
    else:
        s += ' ' + ('all' if r.amount is None else fmt(r.amount))
    if r.above:
        s += ', above'
    return s


def said_reg(r, iid):
    src = r.version.cite
    return ('said', '%s (version %s, source %s)' % (said_text(r), r.version.id, src),
            iid if r.about[0] in ('move', 'place') else None)


# -- a payment's leg -------------------------------------------------------------------------------------------------

class Piece:
    """A sum of a leg's money and the days on which it may still move, at either end."""
    __slots__ = ('inst', 'leg', 'name', 'frm', 'to', 'unit', 'size', 'out', 'in_', 'regs', 'q', 'state', 'part')

    def __init__(self, inst, leg, label, frm, to, size, out, in_, state, regs=(), q=None, part=None):
        self.inst = inst
        self.leg = leg
        self.name = (inst.id, leg.name, '%s %s %s' % (label, size.tag(), day_tag(out or in_)))
        self.frm = frm
        self.to = to
        self.unit = leg.unit
        self.size = size
        self.out = out              # When at frm, None where it is over there
        self.in_ = in_              # When at to
        self.state = state          # 'plan', 'moved' (a saying's) or 'not said'
        self.regs = tuple(regs)     # ((first day it may be otherwise, register entry), ...)
        self.q = q                  # the question of what of it is open: (text, item)
        self.part = part

    def ends(self):
        """[(place, sign, When, the unknown's name)] of its two ends."""
        n = self.name
        n2 = n if self.out is None or self.in_ is None or self.out.key() == self.in_.key() else \
            (n[0], n[1], n[2] + ' at its end')
        return [(p, s, w, x) for p, s, w, x in ((self.frm, -1, self.out, n), (self.to, 1, self.in_, n2))
                if w is not None and isinstance(p, Thing)]


def day_tag(w):
    if w is None:
        return ''
    return ' '.join('%s..%s' % (a, b or '') for a, b in w.days) + (' all %s' % w.all if w.all else '')


class Part:
    """What a payment asks for on one day, or range of days."""
    __slots__ = ('size', 'days', 'frm', 'to', 'known', 'label', 'left', 'inst')

    def __init__(self, size, days, frm, to, known, label):
        self.size = size            # Fraction, or a Size where a fact nobody told decides it
        self.days = days
        self.frm = frm
        self.to = to
        self.known = known          # the day its change was known; None for the payment's own day
        self.label = label
        self.left = size


class Tail:
    """What a cut took of money that may have moved by then: asked for up to the day the cut was known."""
    __slots__ = ('part', 'size', 'known', 'days', 'piece', 'gone', 'short')

    def __init__(self, part, size, known, piece, short):
        self.part = part
        self.size = size
        self.known = known
        self.piece = piece          # the piece it was cut from, for its open days
        self.gone = ZERO            # what a row or a saying has answered of it since
        self.short = short


class LegPay:
    """What openpay knows of one leg."""

    def __init__(self, inst, leg):
        self.inst = inst
        self.leg = leg
        self.pieces = []
        self.rows = []              # [(row, its leg, +1 or -1)]: what the rows that name it moved
        self.left = ZERO            # what is short: what the payment still asks for
        self.asked = ZERO
        self.zero = None            # the amount below 0 that counts as 0
        self.murky = None           # the question, where this can't tell the parts apart


class Payer:
    """Works out one leg of one payment."""

    def __init__(self, eng, i, lg, ctx, multi):
        self.eng, self.i, self.lg, self.ctx = eng, i, lg, ctx
        self.K = ctx.cut
        self.word = eng.kind_certainty(i.kind)
        self.item = '%s.%s' % (i.id, lg.name) if multi else i.id
        self.out = LegPay(i, lg)
        self.tails = []
        self.backs = []             # settled changes that take off: [size, tails, settling leg, days, known]
        self.extra = []             # pieces fixed at a cut: money a saying moved, too much since
        self.multi = multi
        self.today = []             # (known day, sum): a cut of what merely counted as planned
        self.rows = self.naming_rows()

    # -- the rows that name it --------------------------------------------------------------------------------
    def naming_rows(self):
        """[(day, amount, +1 or -1, from, to, id)] of the rows that name this leg, by day and id."""
        from .moves import once_obs, unit_of_value
        eng, lg = self.eng, self.lg
        obs = eng.obs_links_for(self.i.id, self.ctx)
        out = []
        for o, _others in once_obs(eng.m, obs, self.ctx):
            only = getattr(o.row, 'fulfils_leg', None)
            for g in o.legs:
                if only is not None:
                    if only != lg.name:
                        continue
                elif self.multi and g.name != lg.name:
                    continue
                sign = way(g.frm, g.to, lg, None)
                self.out.rows.append((o, g, sign))
                if not isinstance(g.amount, Num) or unit_of_value(g.amount) != lg.unit:
                    continue
                out.append((g.day if isinstance(g.day, datetime.date) else o.day, g.amount.q, sign, g.frm, g.to, o.id))
        out.sort(key=lambda r: (r[0], r[5]))
        return out

    def paid(self, upto=None):
        """(what the rows moved the payment's way, less what they gave back; [(day, sum, from, to)] in order)."""
        ways = []
        for d, a, s, f, t, _id in self.rows:
            if upto is not None and d > upto:
                continue
            if s > 0:
                ways.append([d, a, f, t])
                continue
            # what goes back was paid last, from the place it goes back to first (R5)
            for same in (True, False):
                for w in reversed(ways):
                    if a > 0 and w[1] > 0 and (not same or vkey(w[2]) == vkey(t)):
                        x = min(a, w[1])
                        w[1] -= x
                        a -= x
        ways = [w for w in ways if w[1] > 0]
        return sum((w[1] for w in ways), ZERO), ways

    def fill(self, parts, upto=None):
        """Fill the parts from the rows, the earliest first; returns the surplus."""
        q, _ways = self.paid(upto)
        for p in parts:
            p.left = p.size
        order = sorted(parts, key=lambda p: (p.days[0], p.known or datetime.date.min))
        fig = [p for p in order if isinstance(p.size, Fraction)]
        for p in fig:
            x = min(q, p.left)
            p.left -= x
            q -= x
        return q

    # -- open days --------------------------------------------------------------------------------------------
    def places(self, frm, to):
        ps = [p.name for p in (frm, to) if isinstance(p, Thing)]
        return [] if len(ps) == 2 and ps[0] == ps[1] else ps

    def lives(self, frm, to, days):
        """The days cut to those on which both places live."""
        out = list(days)
        for p in (frm, to):
            if not isinstance(p, Thing):
                continue
            a, b = self.eng.life_of(p.name, self.ctx)
            out = [(x if a is None or x >= a else a, y if b is None or y is not None and y <= b else b)
                   for x, y in out if (a is None or y is None or y >= a) and (b is None or x <= b)]
        return out

    def sum_text(self, size):
        return None if size.most is None else money(size.most, self.lg.unit)

    def leg(self, frm, to):
        return self.lg

    def owed(self, label, size, frm, to, days, say, short, last_row, above=False, planned=None):
        """The piece of a sum that is asked for until it is answered. days: its (first, last) day; say: the row of
        `said` that answers for it, or None."""
        eng, ctx, K = self.eng, self.ctx, self.K
        ps = self.places(frm, to)
        cov = [x for p in ps for x in eng.listed(p, ctx)]
        shown = [x for x in [eng.shown_to(p, ctx) for p in ps] + [last_row] if x is not None]
        last = max(shown) if shown else None
        a, b = days
        regs = []
        due = days
        flag = ' above' if above else ' short' if short else ''
        amt = self.sum_text(size)
        if say is not None:
            to_day = say.day if isinstance(say.day, datetime.date) else None
            if to_day is not None:
                a = b = to_day
            regs.append((min(a, due[0]), said_reg(say, self.i.id)))
            if say.answer == 'moved':
                if to_day is None and planned is not None:
                    a = b = planned
                elif to_day is None and say.known < b:
                    b = max(a, say.known) if a < b else b
                free = without(self.lives(frm, to, [(a, b)]), cov)
                if free:
                    return Piece(self.i, self.lg, label, frm, to, size, *[When(free, free[-1][1])] * 2, 'moved', regs,
                                 (WHICH_DAY, self.item))
        free = without(self.lives(frm, to, [(a, b)]), cov)
        unsaid = last is not None and b <= last or not free
        if above and (say is None or say.answer == 'comes' and say.day is None):
            unsaid = True
        if unsaid:
            free = without(self.lives(frm, to, [(a, None)]), cov)
            regs.append((free[0][0] if free else a, ('not said', '%s, %s%s since %s' % (self.item, amt, flag, a)
                                                     if amt else '%s since %s' % (self.item, a))))
            w = When(free, None)
            return Piece(self.i, self.lg, label, frm, to, size, w, w, 'not said', regs,
                         (question(amt, a, short=short, above=above), self.item))
        w = When(free, free[-1][1])
        regs.extend(self.passed(size, w.all, due, flag))
        return Piece(self.i, self.lg, label, frm, to, size, w, w, 'plan', regs, (WHICH_DAY, self.item))

    def passed(self, size, day, due, flag):
        """The line of money that counts whole on a day that has passed and nobody said has moved (forms.md §4)."""
        if day >= self.K:
            return []
        amt = self.sum_text(size)
        txt = self.item
        if day != due[0] or flag == ' above':
            txt += '%s, on %s' % (', %s%s' % (amt, flag) if amt else '', day)
        elif flag and amt:
            txt += ', %s%s' % (amt, flag)
        return [(day, ('unfulfilled', txt))]

    def expected(self, label, size, frm, to, days, say, short, last_row):
        """The piece of a sum that is over, in each place, once that place has listed its days."""
        ends = []
        regs = []
        due = days
        if say is not None:
            if isinstance(say.day, datetime.date):
                days = (say.day, say.day)
            elif say.answer == 'moved' and say.known < days[1]:
                days = (days[0], max(days[0], say.known))
            regs.append((min(days[0], due[0]), said_reg(say, self.i.id)))
        ps = self.places(frm, to)
        for p in (frm, to):
            w = None
            if isinstance(p, Thing):
                cov = self.eng.listed(p.name, self.ctx) if ps else []
                free = without(self.lives(frm, to, [days]), cov)
                w = When(free, free[-1][1]) if free else None
            ends.append(w)
        o, n = ends
        if o is None and n is None:
            return Piece(self.i, self.lg, label, frm, to, size, None, None, 'over', regs)
        if o is not None and n is not None and n.all < o.all:
            # it never arrives before it left (L §5.19)
            n = o
        if say is None or say.answer != 'moved':
            regs.extend(self.passed(size, (o or n).all, due, ' short' if short else ''))
        return Piece(self.i, self.lg, label, frm, to, size, o, n, 'plan' if say is None or say.answer != 'moved' else
                     'moved', regs, (WHICH_DAY, self.item))

    def piece(self, *a, **k):
        return self.owed(*a, **k) if self.word == 'owed' else self.expected(*a, **k)

    # -- sayings over the parts --------------------------------------------------------------------------------
    def shares(self, parts, before=None):
        """What is left of each part, shared among the parts of the saying that holds: [(part, sum, row or None,
        the day it was promised or None)]. before: only sayings known before that day."""
        lg = self.lg
        says = [g for g in self.eng.said_of(self.i, lg, False, self.ctx) if before is None or g[0].known < before]
        left = [[p, p.left] for p in sorted(parts, key=lambda p: (p.days[0], p.known or datetime.date.min))
                if not isinstance(p.left, Fraction) or p.left > 0]
        out = []
        if self.word == 'maybe':
            return out
        if says:
            rows = say_order(says[0])
            wider = next((g for g in says[1:] if g[0].known >= says[0][0].known), None)
            for r in rows:
                planned = None
                use = r
                if r.answer == 'comes' and r.day is not None and r.day < self.K and wider is not None:
                    use, planned = wider[0], r.day
                want = None if r.amount is None else r.amount.q
                if use.answer == 'never' and want is not None and before is None:
                    for t in self.tails:
                        x = min(want, t.size - t.gone)
                        t.gone += x
                        want -= x
                for e in left:
                    p, q = e
                    if p.known is not None and p.known > r.known:
                        continue        # a saying older than a change isn't about it
                    if not isinstance(q, Fraction):
                        out.append((p, q, use, planned))
                        e[1] = ZERO
                        continue
                    x = q if want is None else min(want, q)
                    if x > 0:
                        out.append((p, x, use, planned))
                        e[1] -= x
                        if want is not None:
                            want -= x
        out.extend((p, q, None, None) for p, q in left if not isinstance(q, Fraction) or q > 0)
        return out

    def check_sums(self, asked_most):
        """A sum over what the payment asks for, or asked for before a cut, is refused (L §5.14.4)."""
        for above in (False, True):
            for g in self.eng.said_of(self.i, self.lg, above, self.ctx):
                named = sum((r.amount.q for r in g if r.amount is not None), ZERO)
                paid = self.paid()[0]
                most = max(asked_most - paid, ZERO) if not above else max(paid - self.now, ZERO) + \
                    sum((t.size for t in self.tails), ZERO)
                if named > most and g[0].about[0] in ('leg', 'pay'):
                    r = g[0]
                    raise refuse('RUN-RECORD', 'said[%s] names %s of %s, of which %s is left' % (
                        r.key, money(named, self.lg.unit), r.of_text, money(most, self.lg.unit)))

    # -- a cut ------------------------------------------------------------------------------------------------
    def make(self, p, q, say, planned, short, last_row):
        size = q if isinstance(q, Size) else Size(q)
        return self.piece(p.label, size, p.frm, p.to, p.days, say, short, last_row,
                          **({'planned': planned} if self.word == 'owed' and planned is not None else {}))

    def cut(self, parts, c, V, settle, never):
        """A version known on V takes c off (L §5.14.3): first, latest first, what hadn't moved by the end of V."""
        self.fill(parts, V)
        paid, ways = self.paid(V)
        last_row = ways[-1][0] if ways else None
        short = paid > 0
        ended = self.word == 'expected' and bool(self.rows)
        tails = []
        got = {}
        for p, q, say, planned in self.shares(parts, V):
            if not isinstance(q, Fraction):
                raise Murky()
            if say is not None and say.answer == 'never' or ended and p.known is None:
                got.setdefault(id(p), []).append((q, 'not', None, None))
                continue
            pc = self.make(p, q, say, planned, short, last_row)
            w = pc.out if pc.out is not None else pc.in_
            if w is None or w.all is None and w.instant(V) is None or w.all is not None and V < w.all and \
                    w.instant(V) is None:
                st = 'not'
            elif w.all is not None and w.all <= V:
                st = 'all'
            else:
                st = 'some'
            got.setdefault(id(p), []).append((q, st, pc, say))
        order = sorted(parts, key=lambda p: (p.days[0], p.known or datetime.date.min), reverse=True)
        for p in order:
            for q, st, pc, say in sorted(got.get(id(p), ()), key=lambda x: ('not', 'some', 'all').index(x[1])):
                if st == 'all' or c <= 0:
                    continue
                x = min(c, q)
                c -= x
                p.size -= x
                if st == 'some':
                    t = Tail(p, x, V, pc, short)
                    tails.append(t)
                    self.tails.append(t)
        if never and not settle:
            # it says that the change never moves: what had moved stays where it is
            for p in order:
                pass
            return
        if settle:
            rest = c
            for s, lg, q in settle:
                x = min(q, rest) if not tails else rest
                if x <= 0 and not tails:
                    continue
                self.backs.append([x, tails, lg, s, V])
                rest -= x
                tails = []
            c = rest
        for p in order:
            for q, st, pc, say in got.get(id(p), ()):
                if st != 'all' or c <= 0:
                    continue
                x = min(c, q)
                c -= x
                p.size -= x
                if say is not None:
                    self.extra.append((x, pc, V))
                else:
                    self.today.append((x, pc, V, short))
            # what rows moved is too much from now on: paid above
            x = min(c, p.size) if c > 0 else ZERO
            p.size -= x
            c -= x

    # -- the whole --------------------------------------------------------------------------------------------
    def work(self):
        eng, i, lg, ctx = self.eng, self.i, self.lg, self.ctx
        out = self.out
        days = due_days(i)
        if days is None:
            return out
        states = eng.payment_states(i, ctx)
        chg = [a for a in eng.changes_of(i, ctx) if a.leg.name == lg.name]
        first = states[0][2] if states else i
        last_lg, now = asked(i, lg.name)
        if last_lg is not None and isinstance(last_lg.amount, Num) and last_lg.amount.q < 0:
            out.zero = '%s, %s' % (self.item, fmt(last_lg.amount))
        if chg:
            _l, base = asked(first, lg.name)
            if not isinstance(base, Fraction):
                base = now - sum((a.delta.q for a in chg), ZERO)
        else:
            base = now
        if isinstance(base, TallyError):
            raise base
        if isinstance(base, Hole):
            base = self.fact_size(last_lg, base)
        self.now = now if isinstance(now, Fraction) else ZERO
        parts = [Part(base, days, lg.frm, lg.to, None, 'due')]
        most = base if isinstance(base, Fraction) else ZERO
        total = most
        settling = eng.settling(i, ctx) if chg else {}
        for a in chg:
            sets, never = settling.get(a.id, ([], False))
            d = a.delta.q
            total += d
            most = max(most, total)
            legs = []
            for s in sets:
                sd = due_days(s)
                for g in s.legs:
                    if isinstance(g.amount, TallyError):
                        raise g.amount
                    if not isinstance(g.amount, Num) or sd is None:
                        raise Murky(g.amount if isinstance(g.amount, Hole) else s.day)
                    sg = way(g.frm, g.to, a.leg, 'settlement %s of %s' % (s.id, a.id))
                    if (sg > 0) == (d > 0):
                        legs.append((s, g, max(g.amount.q, ZERO)))
            if d > 0:
                rest = d
                for s, g, q in legs:
                    parts.append(Part(q, due_days(s), g.frm, g.to, a.day, 'change %s' % a.day))
                    rest -= q
                if not never:
                    parts[0].size += max(rest, ZERO)
            else:
                self.cut(parts, -d, a.day, legs, never)
        if self.word != 'maybe':
            self.check_sums(most)
        # the rows, then the sayings, then what is open
        over = self.fill(parts)
        paid, ways = self.paid()
        last_row = max((w[0] for w in ways), default=None)
        short = paid > 0
        out.asked = sum((p.size for p in parts if isinstance(p.size, Fraction)), ZERO)
        sur = over
        for t in reversed(self.tails):
            x = min(sur, t.size)
            t.gone += x
            sur -= x
        if self.word == 'maybe':
            return self.uncertain(out)
        ended = self.word == 'expected' and bool(self.rows)
        for p, q, say, planned in self.shares(parts):
            if isinstance(q, Fraction):
                out.left += q
            if say is not None and say.answer == 'never':
                out.pieces.append(Piece(i, lg, p.label, p.frm, p.to, Size(ZERO), None, None, 'never',
                                        [(p.days[0], said_reg(say, i.id))]))
                continue
            if ended and p.known is None:
                continue
            out.pieces.append(self.make(p, q, say, planned, short, last_row))
        self.closed_tails(out)
        self.settled_back(out)
        if self.word == 'owed':
            self.above(out, over, ways)
        out.pieces = [p for p in out.pieces if p.state != 'over' or p.regs]
        return out

    def uncertain(self, out):
        """A `maybe` payment counts only by its row; a saying about it doesn't count it, and is named (L §5.14.3)."""
        for g in self.eng.said_of(self.i, self.lg, False, self.ctx):
            for r in g:
                out.pieces.append(Piece(self.i, self.lg, 'maybe', self.lg.frm, self.lg.to, Size(ZERO), None, None,
                                        'never', [(due_days(self.i)[0], said_reg(r, self.i.id))]))
        return out

    def fact_size(self, lg, h):
        """The size of an amount that a fact nobody told decides: linear in the facts, each 0 or more, or, of any other
        making, an unknown of its own, 0 or more (L §8.1)."""
        lin = self.eng.leg_lin(lg, 1, h.qs)
        if lin is not None and lin[1] and all(c.q >= 0 for _a, c in lin[1]) and (lin[0] is None or lin[0].q >= 0):
            s = const(lin[0].q if lin[0] is not None else 0)
            for atom, c in lin[1]:
                n = ('?', '', atom[0] + '\n' + (atom[1] or ''))
                self.eng.open_bound(n, None, atom)
                s = s + unknown(n, None) * c.q
            return Size(lin[0].q if lin[0] is not None else ZERO, s, None)
        n = (self.i.id, lg.name, 'amount')
        self.eng.open_bound(n, None, *sorted(h.qs))
        return Size(ZERO, unknown(n, None), None)

    def closed_tails(self, out):
        """What the payment asked for before a cut or a cancellation, and may have moved by the day that was known."""
        for t in self.tails:
            q = t.size - t.gone
            if q <= 0:
                continue
            w0 = t.piece.out if t.piece.out is not None else t.piece.in_
            days = [(a, t.known if b is None or b > t.known else b) for a, b in w0.days if a <= t.known]
            w = When(days, None)
            a = t.piece.part[0] if t.piece.part else t.part.days[0]
            amt = money(q, self.lg.unit)
            p = t.piece
            regs = [(days[0][0], ('not said', '%s, %s%s between %s and %s' % (
                self.item, amt, ' short' if t.short else '', a, t.known)))] if days else []
            qn = ('did %s%s move between %s and %s?' % (amt, ' more' if t.short else '', a, t.known), self.item)
            pc = Piece(self.i, self.lg, 'cut %s' % t.known, p.frm, p.to, Size(q), w, w, 'not said', regs, qn)
            out.pieces.append(pc)
            t.piece = pc
            if self.word == 'owed' and not any(t in b[1] for b in self.backs):
                # what of it had moved is too much from then on, and may have come back since
                back = without(self.lives(p.frm, p.to, [(next_day(t.known), None)]),
                               [x for y in self.places(p.frm, p.to) for x in self.eng.listed(y, self.ctx)])
                size = Size(ZERO, pc.out.moved(t.known, pc.size, pc.name), q)
                bw = When(back, None)
                out.pieces.append(Piece(self.i, self.lg, 'back of cut %s' % t.known, p.to, p.frm, size, bw, bw,
                                        'not said', regs, qn))
        for x, pc, V, short in self.today:
            a = pc.out.all if pc.out is not None else pc.in_.all
            out.pieces.append(Piece(self.i, self.lg, 'today', pc.frm, pc.to, Size(ZERO), None, None, 'never', [
                (a, ('unfulfilled', '%s, %s%s between %s and %s' % (
                    self.item, money(x, self.lg.unit), ' short' if short else '', a, V)))]))

    def settled_back(self, out):
        """The settled changes that take off: each goes back on the day its move gives (L §5.14.3)."""
        given = sum((a for _d, a, s, _f, _t, _i in self.rows if s < 0), ZERO)
        for x, tails, g, s, V in self.backs:
            live = [t for t in tails if t.size > t.gone]
            y = min(given, x)
            given -= y
            x -= y
            size = Size(x)
            if live:
                v = const(x)
                for t in live:
                    v = v + t.piece.out.moved(V, t.piece.size, t.piece.name)
                size = Size(x, v, x + sum((t.size - t.gone for t in live), ZERO))
            elif x <= 0:
                continue
            out.pieces.append(self.piece('back %s' % V, size, g.frm, g.to, due_days(s), None, False, None))

    def above(self, out, over, ways):
        """What rows, or a saying, moved beyond what is asked for: it may come back, to the place that paid it last."""
        got = []
        settled = sum((x for x, _t, _g, _s, _v in self.backs), ZERO)
        over = max(over - settled, ZERO) if settled and over else over
        for d, a, f, t in reversed(ways):
            x = min(a, over)
            if x > 0:
                got.append((x, d, t, f))
                over -= x
        for x, pc, _v in self.extra:
            w = pc.out if pc.out is not None else pc.in_
            out.pieces.append(Piece(self.i, self.lg, 'said', pc.frm, pc.to, Size(x), pc.out, pc.in_, 'moved',
                                    [r for r in pc.regs]))
            got.append((x, w.all, pc.to, pc.frm))
        says = self.eng.said_of(self.i, self.lg, True, self.ctx)
        rows = say_order(says[0]) if says else []
        for n, (x, d, f, t) in enumerate(got):
            for r in rows:
                if x <= 0:
                    break
                y = x if r.amount is None else min(x, r.amount.q)
                x -= y
                if r.answer == 'never':
                    out.pieces.append(Piece(self.i, self.lg, 'above', f, t, Size(ZERO), None, None, 'never',
                                            [(d, said_reg(r, self.i.id))]))
                else:
                    out.pieces.append(self.owed('above %d %s' % (n, r.key), Size(y), f, t, (d, d), r, False, None,
                                                above=True))
            if x > 0:
                out.pieces.append(self.owed('above %d' % n, Size(x), f, t, (d, d), None, False, None, above=True))


WHICH_DAY = 'on which day does it move?'


def question(amt, a, short=False, above=False):
    what = 'come back' if above else 'move'
    if amt is None:
        return 'did it %s since %s?' % (what, a)
    return 'did %s%s %s since %s?' % (amt, ' more' if short else '', what, a)


class Murky(Exception):
    """A payment whose parts this can't yet tell apart: a question without limits, never a guess."""

    def __init__(self, hole=None):
        Exception.__init__(self)
        self.hole = hole


def m_open_bound(self, name, size, *qs):
    """Keep what is known of an unknown: its size (a Size, None without a limit) and its questions."""
    self.m.__dict__.setdefault('_open_bounds', {})[name] = (size, frozenset(qs))


def m_payment(self, i, ctx):
    """{leg name: LegPay} of a plan's payment at the ask's cut (L §5.14.3)."""
    key = ('payment', i.id, self.wkey(ctx), ctx.unc)
    out = self.run_cache.get(key)
    if out is not None:
        return out
    if key in self.inst_active:
        raise refuse('RUN-CYCLE', '%s reads its own payment' % i.id)
    self.inst_active.add(key)
    try:
        legs = {}
        for _c, _vs, j in self.payment_states(i, ctx):
            for lg in j.legs:
                legs[lg.name] = lg
        multi = len(self.m.kind_legs(i.kind)) > 1
        out = {n: self.pay_leg(i, lg, ctx, multi) for n, lg in legs.items()}
    finally:
        self.inst_active.discard(key)
    self.run_cache[key] = out
    return out


def m_pay_leg(self, i, lg, ctx, multi):
    p = Payer(self, i, lg, ctx, multi)
    try:
        out = p.work()
    except Murky as e:
        out = p.out
        out.murky = e.hole if isinstance(e.hole, Hole) else Hole([('did it move since %s?' % due_days(i)[0], p.item)])
        out.pieces = []
    for pc in out.pieces:
        for _pl, _s, w, name in pc.ends():
            if w.days:
                self.open_bound(name, pc.size, *([pc.q] if pc.q else ()))
    return out
