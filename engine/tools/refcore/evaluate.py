"""Evaluation (L §4, §5.11, §7, §8; E §3.2).

Every value is a cell (item, keys, context).  A context is the law date,
the cut K, the pins, the axis options, the wording pins and whether
the line is partial.  The memo maps cells to results; a result
is a value or a refusal, with its collector: the register entries, the rows
read (inputs-of) and the axes
read.  Refusals are exceptions (TallyError); holes are values.
"""
import datetime
import re
from fractions import Fraction

from . import units as U
from . import ty as T
from .dates import (Period, day_period, month_period, quarter_period, year_period, month_of, quarter_of, year_of,
                    add_days, add_months, age, age_months, overlap_days, last_day, WEEKDAYS, ONE_DAY, next_day,
                    end_months, END, past_days)
from .loader import key_order, resolve_key_literal, resolve_text, list_value
from .errors import TallyError, LoadError, Refusal, Unspecified, NotYet, NotRun, load_now, at_run
from .node import names_var, reads_nothing
from .values import vkey
from .model import (in_world, set_world, Span, visible, InputInfo, DefInfo, BandInfo, key_text, _kv,
                    Undecided)
from .values import MonthDay, range_num  # noqa: E402 (GD-2; B1)
from .values import (fmt_typed, Num, Int, Money, Text, Key, Thing, Code, Rec, Lst, Tup, Iv, Cal, Hole, NONE, NEVER,
                     Special, CURRENCIES, vkey, fmt, fmt_q, Mv, fmt_hole)


def refuse(code, msg):
    return at_run(code, msg)


def after_on(m, d):
    """A cut after the model's on, met at a value: refused there (L §8.4 RUN-DOMAIN, E §11; tally 2.1.7 R5, #112).
    An ask line's literal cut is the request's REQ-CLOCK, checked before any ask is answered (ask.Asker.run)."""
    if d > m.on:
        raise refuse('RUN-DOMAIN', "known %s is after the model's on %s" % (d, m.on))



# L §4.3 rule 1 and 3: a def, an ask line or a move that reads law-dated facts states at or law (LOAD-LAWDATE, checked at
# load); a read with no law date that reaches one is an interpreter fault, never an open edge of the text
LAWGUARD = '%s read with no law date, which L §4.3 refuses at load (LOAD-LAWDATE): an interpreter guard'

class Ctx:
    __slots__ = ('law', 'cut', 'pins', 'axes', 'wording', 'partial', 'path', 'world', 'unc', 'rnd', 'walk', 'wp',
                 'dday')

    def __init__(self, law, cut, pins=(), axes=(), wording=(), partial=False, path=None, world=None, unc=False,
                 rnd=None, walk=None, wp=None, dday=None):
        self.law = law
        self.cut = cut
        self.pins = pins
        self.axes = axes
        self.wording = wording
        self.partial = partial
        self.path = path           # (seed, p): the path of a paths ask (L §5.16), or None
        self.world = world         # the scenario the ask is in (L §6.4), or None for the model
        self.unc = unc             # the line's with uncertain (L §5.18)
        self.rnd = rnd             # the line's random at clause: ('mean', None) or ('quantile', q)
        self.walk = walk           # the walk a running read reads (E §4.2), or None
        self.wp = wp               # the walk point of a decision's evaluation (E §3.2), or None
        self.dday = dday           # in a cell a decision reads that carries no walk point, what decision() gives there

    def key(self):
        return (self.law, self.cut, self.pins, self.axes, self.wording, self.partial, self.path, self.world,
                self.unc, self.rnd, id(self.walk) if self.walk is not None else None, self.wp, self.dday)

    def decision(self):
        """The decision that reads here, itself or through a def (L §5.16): its day, and how deep the pins it is run
        under go; a pin of a deeper layer is its own rule's. None outside one."""
        if self.wp is None:
            return self.dday
        return datetime.date.fromordinal(self.wp[0]), max((p.layer for p in self.walk.tctx.pins), default=0)

    def tkey(self):
        """The key of the timeline this context reads: everything but the law date, partial, the walk point."""
        return (self.cut, self.pins, self.axes, self.wording, self.path, self.world, self.unc, self.rnd)

    def but(self, **kw):
        c = Ctx(self.law, self.cut, self.pins, self.axes, self.wording, self.partial, self.path, self.world,
                self.unc, self.rnd, self.walk, self.wp, self.dday)
        for a, b in kw.items():
            setattr(c, a, b)
        return c

    def axis(self, a):
        for x, o in self.axes:
            if x == a:
                return o
        return None


EMPTY_BIND = object()     # a binding that binds nothing (L §5.7 Bindings: a hole day no member could take)


FOUND = [False]     # a diff is asked: a collector keeps the members its bindings found (Coll.found; ruling 71)


class Coll:
    __slots__ = ('reg', 'rows', 'rules', 'axes', 'missing', 'trace', 'legs', 'found')

    def __init__(self):
        self.reg = set()
        self.rows = {}
        self.rules = None           # the rules whose when or value was evaluated: (<def>.<label>, the id of the
        #                             version that holds it) -> RuleVer (E §3.2 rules; tally 2.3.2, R5)
        self.axes = set()
        self.missing = []
        self.trace = None
        self.legs = None            # the legs an as-planned evaluation read, (movement id, leg) (Walk.reread)
        self.found = None           # the members its bindings found, and the movements it read (E §3.2 bindings;
        #                             tally 2.3.2, ruling 71): only while a diff is asked (FOUND)

    def merge(self, o):
        self.reg |= o.reg
        self.rows.update(o.rows)
        if o.rules:
            self.add_rules(o.rules)
        self.axes |= o.axes
        if o.legs:
            self.legs = self.legs | o.legs if self.legs else o.legs
        if o.found:
            self.found = self.found | o.found if self.found else o.found

    def add_rules(self, rules):
        if self.rules is None:
            self.rules = {}
        self.rules.update(rules)


SAMPLES = ('sample', 'sampleu', 'sampleconflict')     # the kinds of a sample pin: its value, its uniform, two that tie


class PinVal:
    """A pin with its value (L §5.11 as if)."""
    __slots__ = ('kind', 'item', 'keys', 'fields', 'value', 'text', 'layer')

    def __init__(self, kind, item, keys, fields, value, text, layer=0):
        self.kind = kind
        self.item = item
        self.keys = keys          # tuple of key kv or None (*)
        self.fields = fields
        self.value = value
        self.text = text
        self.layer = layer        # its scope: deeper pins are written inside (L §4.6 step 2, tally 2.1.7 R4)

    def key(self):
        if self.kind in ('conflict', 'sampleconflict'):
            return (self.kind, self.item, self.keys, self.fields, self.value, self.layer)
        # two pins are two entries, as two rows are, even where one hole is both values (L §5.11 A pin is a row,
        # tally 2.3.1 R3, Q2.2): each is memoised and listed as its own
        return (self.kind, self.item, self.keys, self.fields, vkey(self.value), self.layer, self.text)

    def __hash__(self):
        return hash(self.key())

    def __eq__(self, o):
        return self.key() == o.key()


class TraceNode:
    def __init__(self, kind, label, value=None):
        self.kind = kind
        self.label = label
        self.value = value
        self.lines = []           # text lines about the node itself
        self.children = []
        self.when_children = []
        self.line_no = None

    def carry_vals(self):
        """What the node prints, for the unknown days it carries (tally 2.1.8 R13)."""
        # a row prints what it states: a window there is the row's, no unknown day of the answer
        out = [None if self.kind == 'row' else self.value, getattr(self, 'carry_v', None)]
        out += [ch for _k, ch in self.children]
        out += [w for _k, w in self.when_children]
        vc = getattr(self, 'value_children', None)
        if vc is not None:
            out.append(vc)
        return out


NOPIN = object()
NO_CELL = object()      # what a pin's key that is no key of its index names


UNIT_KIND_KEYS = {}   # key -> unit kind, of every reality loaded (keys of unit kinds are units, L §3.2)


def key_clash(a, b):
    """L §3.2 A key that load can't see: values in two keys of one unit kind K meeting where load saw only K are
    refused at run, RUN-DOMAIN `<a> and <b> are in different keys <u> and <u'> of <K>`; None when the units aren't
    two keys of one unit kind."""
    ka = [x for x, e in (a.u or ()) if x in UNIT_KIND_KEYS]
    kb = [x for x, e in (b.u or ()) if x in UNIT_KIND_KEYS]
    for x in ka:
        for y in kb:
            if x != y and UNIT_KIND_KEYS[x] == UNIT_KIND_KEYS[y]:
                return refuse('RUN-DOMAIN', '%s and %s are in different keys %s and %s of %s' % (
                    fmt(a), fmt(b), x, y, UNIT_KIND_KEYS[x]))
    return None


class Engine:
    def __init__(self, m):
        self.m = m
        UNIT_KIND_KEYS.update(getattr(m, 'unit_kind_keys', None) or {})
        self.memo = {}
        self.fill_trace = None      # explain of a fill take: the fills computed, with their takes (E §10)
        self.walk_cells = {}        # (walk, def, keys) -> {walk point: value}: a walk-bound def's cells (E §10)
        self.member_engines = {}    # a joint model's members (L §6.1), one engine each
        self.stack = [Coll()]
        self.active = set()
        self.ask_K = m.on
        self.ask_pin_cells = {}     # an ask's with value pin's text -> the cell it pins, as printed (ask.print_line)
        self.pin_record = True          # off while explain derives a comparison outside the result (P42)
        self.tracing = False
        self.asked = None       # the field the read being started asks for (read_cell, pin_value)
        self.trace_whole = set()
        self.trace_stack = []
        self.trace_cells = {}

    # -- collectors ---------------------------------------------------------
    @property
    def cur(self):
        return self.stack[-1]

    def reg(self, entry):
        self.cur.reg.add(entry)

    def push(self):
        c = Coll()
        self.stack.append(c)
        return c

    def pop(self):
        c = self.stack.pop()
        self.stack[-1].merge(c)
        return c

    def isolated(self, fn):
        """Run fn in a fresh collector that is not merged; return (value or exception, coll)."""
        c = Coll()
        self.stack.append(c)
        try:
            v = fn()
            err = None
        except TallyError as e:
            v = None
            err = e
        finally:
            self.stack.pop()
        return v, err, c

    # -- expressions ----------------------------------------------------------
    def ev(self, n, env, ctx):
        if self.xsub is not None:
            v = self.xsub.get(id(n))
            if v is not None:
                return v
        f = getattr(self, 'e_' + n.k, None)
        if f is None:
            raise NotYet('evaluation of %s' % n.k, n.loc)
        try:
            v = f(n, env, ctx)
            if ctx.partial and isinstance(v, Hole) and v.lin is not False and \
                    (plain_node(n) or (v.lin is None and not lin_passes(n))):
                # L §5.18 (tally 2.1.8 R15): a value is linear only through what adds, scales by a known number or
                # passes one on unchanged; a hole met any other way makes the value a plain hole naming every hole
                return Hole(v.qs, False)
            return v
        except HoleSignal as h:
            # one value needed from an undecided interval: the operation is the hole (L §4.4)
            return Hole(h.hole.qs, False) if ctx.partial else h.hole
        except Undecided as w:
            # whether a thing is alive, left open by the text: its hole (L §5.7, §6.1)
            return Hole(w.hole().qs, False) if ctx.partial else w.hole()

    def e_paren(self, n, env, ctx):
        fields_of(n.e, getattr(n, '_fieldof', None))
        return self.ev(n.e, env, ctx)

    def e_tupitem(self, n, env, ctx):
        """One key of the tuple argmin, argmax, first or last returns, at its position (L §5.11; tally 2.3.1 S6)."""
        v = self.ev(n.e, env, ctx)
        return v.items[n.i] if isinstance(v, Tup) else v

    def e_num(self, n, env, ctx):
        t = n._t
        if t.k == 'flex':
            target = getattr(n, '_flexto', None)
            if target is not None:
                return self.typed(Fraction(n._val), target)
            return Num(Fraction(n._val), (), isint=(Fraction(n._val).denominator == 1))
        if t.k == 'money':
            return Money(n._val, t.cur)
        if t.k == 'rate':
            return Num(n._val, n._u, rate=True)
        if t.k == 'int':
            return Int(n.v)
        if t.k == 'key':
            return self.keyval(n._r[1])
        if t.k == 'period':
            return year_period(int(n.v))
        if getattr(n, '_year', None):
            return year_period(int(n.v))
        return Num(n._val, n._u)

    def typed(self, q, target):
        """A lone figure as the value of what it is given to (T.bare)."""
        if target.k == 'money':
            return Money(q, target.cur)
        if target.k == 'int':
            return Int(q)
        if target.k == 'num':
            return Num(T.bare(q, target), target.u)
        if target.k == 'rate':
            raise refuse('LOAD-UNIT', 'a bare figure as a rate: a rate states its period (L §3.3)')
        return Num(q, ())

    def e_neg(self, n, env, ctx):
        if n._t.k == 'flex':
            v = self.ev(n.e, env, ctx)
            return Num(-v.q, v.u, money=v.money, isint=v.isint, rate=v.rate)
        v = self.ev(n.e, env, ctx)
        if isinstance(v, Hole):
            if ctx.partial and lin_of(v) is not None:
                return Hole(v.qs, lin_scale(lin_of(v), Num(-1, (), isint=True)))
            return in_range('*', v, Num(-1, (), isint=True)) or Hole(v.qs)
        if v is NONE:
            # unary minus is arithmetic, and names the read (233.7; P48, N2)
            raise refuse('RUN-NONE', '%s is none here: arithmetic' % env_txt(n.e, env))
        if isinstance(v, Num):
            return Num(-v.q, v.u, money=v.money, isint=v.isint, rate=v.rate, enc=enc_neg(v.enc))
        if isinstance(v, Iv):
            raise self.imprecise(v, 'arithmetic')
        raise refuse('LOAD-UNIT', 'unary minus on %s' % fmt(v))

    def neg1(self, x):
        return Num(-x.q, x.u, money=x.money, isint=x.isint, rate=x.rate)

    def e_date(self, n, env, ctx):
        r = getattr(n, '_r', None)
        if r is not None and r[0] == 'key':
            return self.keyval(r[1])
        return n.v

    def e_month(self, n, env, ctx):
        r = getattr(n, '_r', None)
        if r is not None and r[0] == 'key':
            return self.keyval(r[1])
        return month_period(*n.v)

    def e_quarter(self, n, env, ctx):
        r = getattr(n, '_r', None)
        if r is not None and r[0] == 'key':
            return self.keyval(r[1])
        return quarter_period(*n.v)

    def e_mmdd(self, n, env, ctx):
        return MonthDay(*n.v)

    def e_bool(self, n, env, ctx):
        return n.v

    def e_str(self, n, env, ctx):
        return Text(n.v)

    def e_none(self, n, env, ctx):
        return NONE

    def e_never(self, n, env, ctx):
        return NEVER

    def e_cut(self, n, env, ctx):
        return ctx.cut

    def e_code(self, n, env, ctx):
        return n._r[1]

    def e_cur(self, n, env, ctx):
        return Thing(n.v)

    def e_key(self, n, env, ctx):
        r = n._r
        if r[0] == 'key':
            return self.keyval(r[1])
        if r[0] == 'code':
            return r[1]
        raise LoadError('LOAD-KEY', 'ambiguous key %s' % r[1], n.loc)

    def keyval(self, k, dom=None):
        """A key as a value (L §4.2 Keys as values): a number or a day written in a key list is that number or day."""
        if isinstance(k, int) and not isinstance(k, bool):
            return Int(k)
        if dom is not None and dom[0] == 'list' and isinstance(k, Key):
            for kn in list_nodes(dom):
                if resolve_text(kn) == k.name:
                    x = list_value(self.m, kn)
                    return k if x is None else x
        return k

    def e_record(self, n, env, ctx):
        out = []
        for f, v in n.fields:
            if v.k == 'hole':
                out.append((f, Hole([(v.text, '')])))
            else:
                out.append((f, self.ev(v, env, ctx)))
        return Rec(out)

    def e_list(self, n, env, ctx):
        return Lst([self.ev(x, env, ctx) for x in n.items])

    def e_name(self, n, env, ctx):
        r = n._r
        k = r[0]
        if k == 'var':
            v = env[r[1]]
            if type(v) is ListKey:
                x = list_value(self.m, v.node)
                return v if x is None else x
            return v
        if k == 'read':
            return self.read(n, r, [], env, ctx)
        if k == 'axisval':
            return Key(r[1], self.axis_option(r[1], ctx))
        if k == 'key':
            return self.keyval(r[1])
        if k == 'code':
            return r[1]
        if k == 'cut':
            return ctx.cut
        if k == 'keylit':
            raise LoadError('LOAD-KEY', 'ambiguous key %s' % r[1], n.loc)
        if k == 'place':
            return self.e_place(n, env, ctx)
        if k == 'moveref':
            return self.e_moveref(n, env, ctx)
        raise NotYet('the name %s' % n.id, n.loc)

    def axis_option(self, a, ctx):
        o = ctx.axis(a)
        if o is None:
            e = NotYet('axis %s read outside the axes the ask reaches: an interpreter guard (L §5.5: the cone holds every '
                       'axis a run reads)' % a)
            e.axis = a     # explain outside an axis pin fans out over it (ask.explain_pins)
            raise e
        self.cur.axes.add(a)
        return o

    def member_read(self, n, env, ctx):
        """a.item[keys] in a joint model: the member's item, evaluated in the member at the reader's law date and cut
        (L §6.1 Joint models: the member is read as it is, unchanged)."""
        _, alias, kind, iid = n._r
        mm = self.m.joint_members[alias]
        me = self.member_engines.get(alias)
        if me is None:
            me = self.member_engines[alias] = Engine(mm)
        me.ask_K = self.ask_K
        info = mm.inputs[iid] if kind == 'input' else mm.defs[iid]
        keynodes = n.keys if n.k == 'index' else []
        keys = []
        benv = {}
        for kn, conv, b in zip(keynodes, n._convs, info.binds):
            k = conv[1]
            if conv[0] != 'lit':
                v = self.ev(kn, env, ctx)
                if isinstance(v, Hole):
                    return v
                k = me.to_key(v, conv, b.dom, kn)
            if b.dom[0] == 'range':
                k = me.range_member(k, b, benv, Ctx(ctx.law, ctx.cut), kn)
                if isinstance(k, Hole):
                    return k
            benv[b.var] = k
            keys.append(k)
        c = Coll()
        me.stack.append(c)
        try:
            mctx = Ctx(ctx.law, ctx.cut)
            v = me.read_input(info, keys, mctx) if kind == 'input' else me.read_def(info, keys, mctx)
        finally:
            me.stack.pop()
            # the member's register, its items named a.item (L §6.1: they are read as a.item)
            c2 = Coll()
            for e in c.reg:
                if e[0] == 'assumed' and len(e) > 2 and e[2]:
                    c2.reg.add((e[0], e[1], '%s.%s' % (alias, e[2])))
                elif e[0] in ('held', 'unfulfilled', 'open', 'uncertain', 'anchor', 'pad', 'adjustment', 'left out',
                              'missing') and isinstance(e[1], str):
                    c2.reg.add((e[0], '%s.%s' % (alias, e[1])) + tuple(e[2:]))
                else:
                    c2.reg.add(e)
            for sid, r in c.rows.items():
                c2.rows['%s.%s' % (alias, sid)] = r
            c2.add_rules({('%s.%s' % (alias, i), v): r for (i, v), r in (c.rules or {}).items()})
            self.cur.merge(c2)
        return v

    def member_band(self, n, env, ctx):
        """a.b(x) in a joint model: the member's band, read in the member at the reader's law date and cut."""
        _, alias, bid = n._r
        mm = self.m.joint_members[alias]
        me = self.member_engines.get(alias)
        if me is None:
            me = self.member_engines[alias] = Engine(mm)
        me.ask_K = self.ask_K
        info = mm.bands[bid]
        x = self.ev(n.args[0], env, ctx)
        if isinstance(x, Hole):
            return Hole(x.qs)
        self.no_none(x, 'a band argument')
        c = Coll()
        me.stack.append(c)
        try:
            mctx = Ctx(ctx.law, ctx.cut)
            rows, hole = me.band_rows(info, None, mctx)
            if hole is not None:
                v = hole
            else:
                self.decides_on(x)
                xk = band_x(x, mm)
                v = None
                for r, t in rows:
                    if r.holds(xk):
                        v = me.band_value(info, None, r, t, x, mctx)
                        break
                if v is None:
                    v = me.band_no_row(info, None, x, mctx)
        finally:
            me.stack.pop()
            c2 = Coll()
            for sid, r in c.rows.items():
                c2.rows['%s.%s' % (alias, sid)] = r
            c2.add_rules({('%s.%s' % (alias, i), v): r for (i, v), r in (c.rules or {}).items()})
            c2.reg = set(c.reg)
            self.cur.merge(c2)
        return v

    def e_index(self, n, env, ctx):
        k = n._r[0]
        if k == 'member':
            return self.member_read(n, env, ctx)
        if k == 'fillread':
            return self.e_fillread(n, env, ctx)
        if k == 'place':
            return self.e_place(n, env, ctx)
        if k == 'moveref':
            return self.e_moveref(n, env, ctx)
        if k == 'obsrow':
            return self.e_obsrow(n, env, ctx)
        return self.read(n, n._r, n.keys, env, ctx)

    def e_field(self, n, env, ctx):
        r = getattr(n, '_r', None)
        if r is not None and r[0] == 'member':
            return self.member_read(n, env, ctx)
        if r is not None and r[0] == 'read':
            return self.read(n, r, [], env, ctx)
        if r is not None and r[0] == 'fillread':
            return self.e_fillread(n, env, ctx)
        if r is not None and r[0] == 'mvfield':
            return self.mv_field(n, env, ctx)
        if r is not None and r[0] == 'place':
            return self.e_place(n, env, ctx)
        if r is not None and r[0] == 'moveref':
            return self.e_moveref(n, env, ctx)
        up = getattr(n, '_fieldof', None)
        fields_of(n.obj, ((n.name,) + up[0], up[1]) if up is not None else ((n.name,), False))
        v = self.ev(n.obj, env, ctx)
        if isinstance(v, Hole):
            return v
        if v is NONE:
            raise refuse('RUN-NONE', '%s is none here: a field read of it' % env_txt(n.obj, env))
        if isinstance(v, Rec):
            v = v.get(n.name)
            if isinstance(v, TallyError):
                raise v
            return v if up is not None else sound(v)
        raise refuse('LOAD-FIELD', '%s is not a field of %s' % (n.name, fmt(v)))

    # -- reads ------------------------------------------------------------------
    def key_values(self, info, keynodes, convs, env, ctx):
        """Evaluate a read's keys; a hole key makes the read a hole."""
        keys = []
        holes = []
        benv = {}
        for kn, conv, b in zip(keynodes, convs, info.binds):
            if conv[0] == 'lit':
                k = conv[1]
            elif conv[0] == 'axis':
                k = Key(conv[1], self.axis_option(conv[1], ctx))
            else:
                v = self.ev(kn, env, ctx)
                if isinstance(v, Hole):
                    holes.append(v)
                    keys.append(None)
                    continue
                try:
                    k = self.to_key(v, conv, b.dom, kn)
                except TallyError as e:
                    if e.code != 'RUN-KEY':
                        raise
                    dr = getattr(kn, '_draw', None)
                    if dr is not None:
                        # L §5.16, §8.4: "draw <n> of <x> passes the last slot of <index>"
                        n = self.ev(dr[0], env, ctx)
                        raise refuse('RUN-KEY', 'draw %s of %s passes the last slot of %s' % (fmt(n), dr[1], dr[2]))
                    if info.__class__.__name__ == 'DefInfo' and b.dom[0] == 'index' and \
                            self.m.indexes[b.dom[1]].pk == 'day' and isinstance(v, datetime.date):
                        # L §8.4: "<d> is outside the days of <def>" (a def keyed by an index of days, read at a
                        # computed day, §5.11)
                        raise refuse('RUN-KEY', '%s is outside the days of %s' % (v, info.id))
                    raise
            if b.dom[0] == 'range':
                d = b.dom[1] if len(b.dom) > 1 else b.node.dom
                if holes and any(range_open(e, benv) for e in (d.a, d.b, d.step)):
                    # an earlier key is a hole, and so is the read, whatever this key is
                    keys.append(None)
                    continue
                k = self.range_member(k, b, benv, ctx, kn)
                if isinstance(k, Hole):
                    holes.append(k)
                    keys.append(None)
                    continue
            else:
                try:
                    self.check_key(k, b.dom, ctx)
                except TallyError as e:
                    dr = getattr(kn, '_draw', None)
                    if e.code != 'RUN-KEY' or dr is None:
                        raise
                    # L §5.16, §8.4: "draw <n> of <x> passes the last slot of <index>"
                    n = self.ev(dr[0], env, ctx)
                    raise refuse('RUN-KEY', 'draw %s of %s passes the last slot of %s' % (fmt(n), dr[1], dr[2]))
            benv[b.var] = k
            keys.append(k)
        if holes:
            return None, Hole(set().union(*[h.qs for h in holes]))
        return keys, None

    def check_range_lits(self):
        """The keys written at a stepped range's position in rows, fulfils and same lines (loader.register_range_lit):
        each "must be one of the range's values ... (LOAD-KEY for a literal)" (L §2.5). Checked once, at the model's
        on date; ends that can't be read there (a hole, a law-dated row) leave the check to the key's own read."""
        m = self.m
        lits = getattr(m, 'range_lits', None)
        if not lits or getattr(m, '_range_lits_done', False):
            return
        m._range_lits_done = True
        ctx = Ctx(None, m.on)
        for b, value, kn, loc, earlier in lits:
            d = b.dom[1] if len(b.dom) > 1 else b.node.dom
            if not range_is_literal(d):
                # L §2.5 (round 14): LOAD-KEY "for a literal where the range's ends and step are literals, which load
                # sees; otherwise RUN-KEY where the key is read, and a fulfils or a same side at a key the range
                # doesn't hold names an instance that doesn't exist, RUN-RECORD"
                continue
            try:
                self.range_member(value, b, dict(earlier), ctx, kn)
            except TallyError as e:
                # a key check made here is load's, whatever code the read it borrows prints at run (L §8.4, R5)
                if e.code in ('LOAD-KEY', 'RUN-KEY'):
                    raise LoadError('LOAD-KEY', e.msg, loc)
                continue

    def range_member(self, k, b, benv, ctx, kn):
        """The member a key at a position keyed by a stepped range names: the one it equals, a + i·s <= b for a whole
        number i >= 0, its cell, row and pin the member's; none is LOAD-KEY for a literal, RUN-KEY at run (L §2.5). A
        hole end makes the read that hole."""
        # a move's bind keeps the range node on its syntax (check3 sets its dom to ('range',))
        d = b.dom[1] if len(b.dom) > 1 else b.node.dom
        a = self.ev(d.a, benv, ctx)
        # an end that hangs on an earlier key a pin leaves open (`*`) bounds nothing yet: each read checks its own
        z = self.ev(d.b, benv, ctx) if not range_open(d.b, benv) else k
        s = self.ev(d.step, benv, ctx) if d.step is not None else None
        hs = [x for x in (a, z, s) if isinstance(x, Hole)]
        if hs:
            return merge(*hs)
        kk = Int(k) if isinstance(k, int) and not isinstance(k, bool) else k
        if isinstance(kk, Num) and kk.enc is not None:
            self.decides_on(kk)
            kk = kk.but()       # which member it names is decided on its number (L §7.3)
        if not self.range_has(kk, a, z, s):
            code = 'LOAD-KEY' if getattr(kn, '_rangelit', False) and range_is_literal(d) else 'RUN-KEY'
            t = getattr(d, '_range_type', None)
            raise refuse(code, '%s is not a value of %s .. %s%s' % ((fmt_typed(kk, t),) + range_txt(a, z, s, t)))
        if isinstance(kk, Num):
            return range_num(kk.q if kk.u == a.u else kk.q * U.conv(kk.u, a.u), a, s)
        return kk

    def pin_key(self, k, b, benv, ctx, kn):
        """A pin's key: the member of a stepped range it equals, whose cell it pins (L §2.5). A key that equals none
        pins no cell, and is refused where one is read."""
        if b.dom[0] != 'range':
            return k
        d = b.dom[1] if len(b.dom) > 1 else b.node.dom
        if range_open(d.a, benv) or range_open(d.step, benv):
            # the start or the step hangs on an earlier key left open: the cells whose key equals this one
            t = getattr(d.a, '_t', None)
            return Money(k.q * U.conv(k.u, t.u), t.cur) if t is not None and t.k == 'money' and isinstance(
                k, Num) and U.conv(k.u, t.u) is not None else k
        # what the range's ends read names the pin's cell and nothing more: no result rests on it (L §8.2)
        self.stack.append(Coll())
        try:
            m = self.range_member(k, b, benv, ctx, kn)
        except Refusal:
            return k
        finally:
            self.stack.pop()
        return k if isinstance(m, Hole) else m

    def pin_to_key(self, v, conv, dom, kn):
        """A pin's computed key: a value that is no key of the index (a fraction at an int, a month outside) names no
        cell, so nothing reads the pin and it refuses nothing (L §5.11; tally 2.3.2)."""
        try:
            return self.to_key(v, conv, dom, kn)
        except Refusal as e:
            if e.code in ('RUN-KEY', 'RUN-NOT-INT'):
                return NO_CELL
            raise

    def to_key(self, v, conv, dom, kn):
        m = self.m
        c = conv[0]
        if v is NONE:
            raise refuse('RUN-NONE', '%s is none here: a key' % _ntxt(kn))
        if isinstance(v, Iv):
            if (c == 'holding' or c == 'period') and isinstance(v.lo, datetime.date):
                # a period's key that holds the whole window is decided and read; a day's key is the hole (L §4.6
                # Reading at a date, §4.4 l.668 and l.669; the round's S-window-key, option A)
                ix = m.indexes[dom[1]]
                k = ix.holding(v.lo)
                if k is not None and k == ix.holding(v.hi):
                    return k
            raise self.imprecise(v, 'a key')
        if dom is not None and dom[0] == 'range':
            return v        # range_member finds the member it names
        if c == 'same':
            if dom is not None and dom[0] == 'list' and isinstance(v, (Num, datetime.date, Period)):
                return self.list_key(v, dom)
            if isinstance(v, Num):
                return self.int_of(v)
            if isinstance(v, OutKey):
                raise refuse('RUN-KEY', '%s is outside %s' % (v.text, v.index))
            return v
        if c == 'int':
            if isinstance(v, OutKey):
                return v.value
            return self.int_of(v)
        if c == 'holding' or c == 'period':
            ix = m.indexes[dom[1]]
            if isinstance(v, OutKey):
                v = v.value
            if isinstance(v, datetime.date):
                k = ix.holding(v)
                if k is None:
                    raise refuse('RUN-KEY', '%s is outside %s' % (v, ix.id))
                return k
            if isinstance(v, Period):
                for k in ix.keys:
                    if isinstance(k, datetime.date):
                        if v.kind == 'day' and k == v.start:
                            return k
                        continue
                    if k == v:
                        return k
                    if k.start <= v.start and v.end <= k.end:
                        return k
                if ix.keys and any(isinstance(k, Period) and k.start < v.end and v.start < k.end for k in ix.keys):
                    if all(isinstance(k, Period) and (k.end - k.start) < (v.end - v.start) for k in ix.keys):
                        raise refuse('LOAD-KEY', 'the period %s is longer than the keys of %s: it holds no key'
                                     % (fmt(v), ix.id))
                    # L §4.6 Reading at a date (round 19, GD-24, GD-27): "A period no longer than the keys that no
                    # key's period holds (it lies across two keys, ...) is refused at load where load sees the period
                    # and the keys (LOAD-KEY, §8.3), and otherwise at that value (RUN-DOMAIN)": what load sees is
                    # refused there (check3.m_check_period_keys), the rest here
                    raise refuse('RUN-DOMAIN', 'the period %s lies across two keys of %s: no key\'s period holds it'
                                 % (fmt(v), ix.id))
                raise refuse('RUN-KEY', '%s is outside %s' % (fmt(v), ix.id))
        if c == 'thing':
            if isinstance(v, Mv) and conv[1] in m.kinds and m.kinds[conv[1]].spec == 'event':
                # a movement as the key of an event kind (L §5.7: a movement is a thing)
                return v
            if not isinstance(v, Thing):
                raise refuse('RUN-KEY', '%s is not a key of %s' % (fmt(v), conv[1]))
            if not m.thing_in(v.name, conv[1]):
                raise refuse('RUN-KEY', '%s is not a key of %s' % (v.name, conv[1]))
            return v
        if c == 'keylist':
            node = v.node if isinstance(v, ListKey) else None
            if node is None:
                # a key-list variable bound to an integer key takes the index where it is used (L §2.5)
                if conv[1][0] == 'list' and isinstance(v, (Num, datetime.date, Period)):
                    return self.list_key(v, conv[1])
                if isinstance(v, Num):
                    return self.int_of(v)
                return v
            return resolve_key_literal(m, node, conv[1], None)
        if c == 'value':
            return v
        raise NotYet('key conversion %s' % c)

    def list_key(self, v, dom):
        """The key of a key list that a number, a day or a period equals (L §2.5; tally 2.3.2, N273.10): a list may hold
        decimals."""
        for kn in list_nodes(dom):
            x = list_value(self.m, kn)
            if x is not None and _kv(x) == _kv(v):
                return resolve_key_literal(self.m, kn, ('list', list_nodes(dom)), None)
        raise refuse('RUN-KEY', '%s is not a key of its list' % fmt(v))

    def list_num(self, x, v):
        """The number a key of a list of numbers is, the list a binding v writes or the one its position gives."""
        if isinstance(x, ListKey):
            return list_value(self.m, x.node)
        if isinstance(x, Key):
            for kn in list(v.keylist) + (list_nodes(v.fixed) if v.fixed is not None and v.fixed[0] == 'list' else []):
                if resolve_text(kn) == x.name:
                    return list_value(self.m, kn)
        return x

    def int_of(self, v):
        if v is NONE:
            # none can only be tested (L §3.1)
            raise refuse('RUN-NONE', 'a value is none here: an integer argument')
        if isinstance(v, Num):
            if v.q.denominator != 1:
                raise refuse('RUN-NOT-INT', '%s is not an integer' % fmt(v))
            return int(v.q)
        return v

    def check_key(self, k, dom, ctx):
        m = self.m
        if dom[0] == 'index':
            ix = m.indexes[dom[1]]
            if not ix.has(k):
                raise refuse('RUN-KEY', '%s is outside %s' % (key_text(k), ix.id))
            if not ix.visible(k, ctx.cut):
                raise refuse('RUN-KEY', '%s was added after the cut' % key_text(k))
        elif dom[0] == 'kind' and isinstance(k, Mv):
            # a key of an event kind is a movement (L §5.7, §5.11): one of the kind or its subkinds
            src = self.mv_record(k, ctx) if k.src is None else k.src
            # at the cut (L §4.4: a thing not yet entered; ruling 80)
            if src is None or src.kind not in m.kinds[dom[1]].subtree(m) or self.not_known_yet(k, src, ctx):
                raise refuse('RUN-KEY', '%s is not a movement of %s' % (k.id, dom[1]))
        elif dom[0] == 'kind':
            t = m.things.get(k.name) if isinstance(k, Thing) else None
            if t is None:
                raise refuse('RUN-KEY', '%s is not a key of %s' % (key_text(k), dom[1]))
            if not m.thing_seen(t, ctx.cut):
                raise refuse('RUN-KEY', '%s was added after the cut' % k.name)
        elif dom[0] == 'axis':
            pass

    def read(self, n, r, keynodes, env, ctx):
        asked = getattr(n, '_fieldof', None)
        v = self.read_cell(n, r, keynodes, env, ctx, asked)
        return v if asked is not None else sound(v)

    def read_cell(self, n, r, keynodes, env, ctx, asked=None):
        kind, iid = r[1], r[2]
        info = self.m.inputs[iid] if kind == 'input' else self.m.defs[iid]
        keys, hole = self.key_values(info, keynodes, n._convs, env, ctx)
        if hole is not None:
            # a key that is a hole: the value is no linear form of it (L §5.18; tally 2.1.8 R15)
            return Hole(hole.qs, False) if ctx.partial else hole
        if getattr(n, '_sample', False):
            return self.sample_read(info, keys, ctx)
        bw = getattr(n, '_world', None)
        if bw is None and n.k == 'index':
            bw = getattr(n.obj, '_world', None)
        if bw is not None and bw[1] != ctx.world:
            # a scenario row's prefixed name is read in the base (L §6.4); its keys were evaluated here
            ctx = ctx.but(world=bw[1])
            old = set_world(self.world_chain(bw[1]))
            self.asked = asked
            try:
                if kind == 'input':
                    return self.read_input(info, keys, ctx)
                return self.read_def(info, keys, ctx)
            finally:
                set_world(old)
        self.asked = asked
        if kind == 'input':
            return self.read_input(info, keys, ctx)
        return self.read_def(info, keys, ctx)

    def origin(self, info, keys):
        if not keys:
            return info.id
        ts = [getattr(getattr(b, 'node', None), '_range_type', None) for b in getattr(info, 'binds', None) or ()]
        # a key of a range of per cents prints as one: `fac[2 %]` (L §2.4)
        return '%s[%s]' % (info.id, ', '.join(
            fmt_typed(k, ts[i]) if i < len(ts) and ts[i] is not None and isinstance(k, Num) else key_text(k)
            for i, k in enumerate(keys)))

    def pin_value(self, info, keys, ctx):
        """The pin that holds for a cell, by L §4.6's cascade (tally 2.1.7 R4): the innermost layer (a pin written
        inside an as if or a solve's F over the ones around it), then the narrower pin; two still tied hold at once,
        refused at the cell (RUN-CONFLICT), as two pins whose keys only the run gives can be."""
        # the field this one read asks for (read_cell); a read of any other form asks for the whole
        asked, self.asked = self.asked, None
        hits = []
        for p in ctx.pins:
            if p.kind not in ('set', 'solve', 'conflict') or p.item != info.id:
                continue
            if p.keys is not None:
                ok = True
                for pk, k in zip(p.keys, keys):
                    if pk is not None and pk != _kv(k):
                        ok = False
                        break
                if not ok:
                    continue
            hits.append(p)
        if not hits:
            return NOPIN
        met = list(hits)

        def stronger(p, q):
            return p.layer > q.layer or p.layer == q.layer and pin_inside(p, q) and not pin_inside(q, p)
        hits = [q for q in hits if not q.fields or not any(not p.fields and stronger(p, q) for p in hits)]
        if any(p.fields for p in hits):
            return ('fields', hits, asked)
        p = self.best_pin(info, keys, hits)
        if self.ask_pin_cells and self.pin_record:
            # L §8.2 One read set (R7; the review's finding 4): an ask's with pin is listed where a read takes it (its
            # `pinned:` entry, below), not where an inner or narrower claim of the cell (an as if, a solve's variable;
            # R4's cascade) gave the read: that read's set records the pin it met, `pin met`, which prints nothing and
            # travels with the result's reads, a memo cell's and each fan-out line's alike (P45)
            for q in met:
                if q is not p and q.kind == 'set' and q.text in self.ask_pin_cells:
                    self.reg(('pin met', q.text))
        if isinstance(p.value, TallyError):
            raise p.value
        if p.kind == 'set':
            self.reg(('pinned', p.text))
        return p.value

    def best_pin(self, info, keys, hits):
        """The one of hits that holds: the innermost layer's, then the narrower."""
        top = max(p.layer for p in hits)
        hits = [p for p in hits if p.layer == top]
        best = [p for p in hits if all(pin_inside(p, q) for q in hits)]
        if len(best) != 1 or best[0].kind in ('conflict', 'sampleconflict'):
            pair = best[0].value if best and best[0].kind in ('conflict', 'sampleconflict') else tuple('%s%s' % (
                'sample ' if p.kind in SAMPLES else '', p.text) for p in hits[:2])
            raise refuse('RUN-CONFLICT', 'pins %s and %s both hold for %s' % (pair[0], pair[1],
                                                                                self.origin(info, keys)))
        return best[0]

    def field_pins(self, info, keys, hits, asked, base):
        """A pin on a record field pins that field (L §5.11): each field takes the pin that holds for it, a pin of the
        whole record holding for all of them, else what base() gives, read only where a field needs it. A field whose
        pin, or conflict, is a refusal holds that refusal, which refuses only the reads that take it (Rec.get, sound;
        tally 2.3.2, ruling 31). A field read asks for its path alone, so the fields beside it are neither read nor
        listed (rulings 44 and 46): asked is fields_of's mark, None for a read of the whole."""
        got, used = [], []
        want = asked[0] if asked is not None and not asked[1] else ()

        def field(v, f):
            if isinstance(v, Rec):
                return dict(v.fields)[f]
            if v is NONE:
                return refuse('RUN-NONE', '%s is none here: a field read of it' % self.origin(info, keys))
            return v

        def build(ty, path):
            if any(len(p.fields) > len(path) and p.fields[:len(path)] == path for p in hits):
                return Rec([(f, build(t, path + (f,))) for f, t in ty.fields
                            if len(path) >= len(want) or f == want[len(path)]])
            holding = [p for p in hits if p.fields == path[:len(p.fields)]]
            if not holding:
                if not got:
                    try:
                        got.append(base())
                    except Refusal as e:
                        if asked is None:
                            raise
                        got.append(e)       # it refuses the fields no pin gives, never one a pin gives
                v, rest = got[0], path
                if isinstance(v, TallyError):
                    return v
            else:
                try:
                    p = self.best_pin(info, keys, holding)
                except Refusal as e:
                    return e
                if p not in used:
                    used.append(p)
                v, rest = p.value, path[len(p.fields):]
            for f in rest:
                v = field(v, f)
            return v
        v = build(info.type, ())
        for p in hits:
            if p.kind == 'set' and p in used and not isinstance(p.value, TallyError):
                self.reg(('pinned', p.text))
            elif p.kind == 'set' and self.pin_record and p.text in self.ask_pin_cells:
                self.reg(('pin met', p.text))
        return v

    def time_point(self, info, keys, ctx):
        """The day a read's spans are tested at: the first day of the period of the time
        key (L §4.6 step 1), else the law date."""
        tp = info.time_pos
        # L §4.6 step 1 (round 8b): "the period of x's time key when x is an input keyed by one period index, or d
        # otherwise (a rule, a band, and an input keyed by no period index or by more than one, are tested at the law
        # date d)": a def's givens and rules, and an input keyed by two period indexes, are tested at d
        from .model import InputInfo
        if tp == 'multi' or not isinstance(info, InputInfo):
            return ctx.law, None
        if tp is not None:
            k = keys[tp]
            if isinstance(k, datetime.date):
                return k, k
            return k.start, k
        return ctx.law, None

    def need_law(self, d, info):
        if d is None and not info.lawless():
            raise NotYet(LAWGUARD % ('a read of %s' % info.id))

    # -- the read rule (L §4.6) --------------------------------------------------------
    def row_matches(self, r, keys, info):
        for p, k, b in zip(r.pattern, keys, info.binds):
            if p[0] == '*':
                continue
            if p[0] == 'k':
                if _kv(p[1]) != _kv(k):
                    return False
            else:
                lo, hi = self.key_ord(p[1], b.dom), self.key_ord(p[2], b.dom)
                x = self.key_ord(k, b.dom)
                if not (lo <= x <= hi):
                    return False
        return True

    def key_ord(self, k, dom):
        m = self.m
        if dom[0] == 'index':
            return m.indexes[dom[1]].pos(k)
        if dom[0] == 'axis':
            return m.axes[dom[1]].options.index(k.name)
        if dom[0] == 'kind':
            return m.kind_order_key(m.things[k.name], dom[1], self.ask_K)
        return key_order(m, k, dom)

    def unstated_ok(self, r, keys, info):
        """A key a row leaves unstated, or covers with *, is one its index or kind had on the
        row's known date (L §4.6 step 1, §6.2)."""
        m = self.m
        rk = r.known
        for p, k, b in zip(r.pattern, keys, info.binds):
            if p[0] != '*':
                continue
            dom = b.dom
            if dom[0] == 'index':
                ix = m.indexes[dom[1]]
                v = ix.added.get(_kv(k))
                if v is not None and v.known > rk:
                    return False
            elif dom[0] == 'kind':
                t = m.things.get(k.name)
                if t is None:
                    return False
                fk = None
                sub = m.kinds[dom[1]].subtree(m)
                for e in t.entries:
                    if e.kind in sub and not e.replace:
                        kk = e.version.known if e.version is not None else datetime.date.min
                        fk = kk if fk is None else min(fk, kk)
                if fk is None or fk > rk:
                    return False
        return True

    def row_visible(self, r, ctx):
        if not in_world(r.version):
            return False
        return visible(r.known, ctx.cut)

    def wording_ok(self, version, item, ctx, own=None):
        """Inside a `wording D for [...]` pin naming the item: the candidate entered into force by D (L §4.3), row
        by row (L §5.3: from the row's own time where it states one), each pin around the read a test of its own (L §4.6
        step 1; tally 2.3.2, N273.1)."""
        return all(version.enters_at(ctx.cut, own) <= d for it, d in ctx.wording if it == item)

    def choose(self, cands, info, what):
        """Replacement and precedence among candidates (L §4.6 steps 2-4)."""
        if not cands:
            return None
        if getattr(self.m, 'joint', None) is not None:
            from .moves import row_owner
            owners = sorted(set(row_owner(self.m, c) for c in cands))
            if len(owners) > 1:
                # facts about one thing from two members are read together; the joint model's own row settles
                # them; two that disagree are a hole naming both rows (L §6.1, HOLE-SAME)
                if '' in owners:
                    return self.choose([c for c in cands if row_owner(self.m, c) == ''], info, what)
                wins = [self.choose([c for c in cands if row_owner(self.m, c) == o], info, what) for o in owners]
                if all(vkey_row(w) == vkey_row(wins[0]) for w in wins):
                    return wins[0]
                import copy
                from .joint import shown
                from .moves import and_list
                # L §8.1 HOLE-SAME, the rows in the order of their ids, each of a larger class (tally 2.1.8 S6)
                from .moves import id_order
                wins = sorted(wins, key=lambda w: id_order(self.m, w.sid or ''))
                q = '%s are one, but %s differs: %s' % (
                    and_list(shown(w.sid or '') for w in wins), shown(info.id),
                    and_list('%s (%s)' % (fmt_rowval(w, info.type), shown(w.sid or '')) for w in wins))
                r = copy.copy(wins[0])
                r.val = ('hole', q)
                return r
        from .loader import pattern_norm, row_layer
        keep = []
        for c in cands:
            pc = pattern_norm(c.pattern)
            beaten = False
            for o in cands:
                if o is not c and o.replace and pattern_norm(o.pattern) == pc and \
                        (row_layer(self.m, o) > row_layer(self.m, c) or (row_layer(self.m, o) == row_layer(self.m, c)
                                                                         and o.known > c.known)):
                    # in a scenario, its replace beats the base's row whatever their known dates (L §4.6 step 2)
                    beaten = True
                    break
            if not beaten:
                keep.append(c)
        from .loader import narrower, row_layer
        # 3.1 inside a scenario, the row from the higher layer (L §4.6)
        top = max(row_layer(self.m, c) for c in keep)
        keep = [c for c in keep if row_layer(self.m, c) == top]
        # 3.2 the narrower row (round 11b): a row another remaining row is narrower than drops out
        if len(keep) > 1 and not isinstance(info, BandInfo):
            keep = [c for c in keep if not any(o is not c and narrower(self.m, info, o.pattern, c.pattern)
                                               for o in keep)]
        if len(keep) > 1:
            spans = [c for c in keep if c.instant is not None or not c.span(self._K).always]
            if spans:
                keep = spans
        if len(keep) > 1:
            raise refuse('LOAD-OVERLAP', 'rows %s and %s of %s tie' % (keep[0].loc, keep[1].loc, info.id))
        return keep[0]

    def candidates(self, rows, keys, d, ctx, info, instant=None, last_before=None):
        out = []
        self._K = ctx.cut
        for r in rows:
            if not self.row_matches(r, keys, info):
                continue
            if not self.unstated_ok(r, keys, info):
                continue
            if not self.row_visible(r, ctx):
                continue
            own = r.own_span if r.own_span is not None else (r.instant[0] if r.instant is not None and
                                                                 isinstance(r.instant[0], datetime.date) else None)
            if not self.wording_ok(r.version, info.id, ctx, own):
                continue
            if r.instant is not None:
                rd = r.instant[0]
                if instant is not None and rd != instant:
                    continue
                if last_before is not None and not (isinstance(rd, datetime.date) and rd <= last_before):
                    continue
            else:
                sp = r.span(ctx.cut)
                if sp is None:
                    continue
                if d is None and last_before is None:
                    if not sp.always:
                        raise NotYet(LAWGUARD % ('a read of %s' % info.id))
                    out.append(r)
                    continue
                if last_before is not None:
                    # L §4.6 Past the last row: the rows whose span began on or before d, one with no start or that
                    # governs always included (tally 2.1.7 R6, #118)
                    if not sp.always and sp.start is not None and sp.start > last_before:
                        continue
                elif not sp.contains(d):
                    continue
            out.append(r)
        return out

    def row_value(self, r, info, keys, ctx, d, period):
        """A chosen row's value, with its register entries (L §8.2)."""
        self.cur.rows[r.sid] = r
        if self.tracing:
            self.trace_row(r, info, keys)
        v = r.val
        org = self.origin(info, keys)
        reason = r.assumed
        if reason is not None:
            self.reg(('assumed', reason, org))
        if r.version.assumed is not None:
            self.reg(('assumed', r.version.assumed, org))
        for b, k in zip(info.binds, keys):
            if b.dom[0] == 'index':
                ix = self.m.indexes[b.dom[1]]
                if ix.assumed is not None:
                    self.reg(('assumed', '%s: %s' % (ix.id, ix.assumed), ''))  # L §5.6: assumed: <index>: <reason>
        row_hole = False
        if isinstance(v, tuple) and v and v[0] == 'hole':
            # a hole row carried past the cut is listed like a value, in the hole's own form (L §8.2, R7, R9; tally
            # 2.1.8 P54)
            v = Hole([(v[1], org)])
            row_hole = True
        elif isinstance(v, Rec):
            v = field_holes(v, org)
        elif isinstance(v, tuple) and v and v[0] == 'node':
            # a dist row gives the distribution by an expression (L §5.16)
            v = self.ev(v[1], {}, ctx)
        elif isinstance(v, tuple) and v and v[0] == 'sexpr':
            # a scenario row over the base's facts, evaluated at the row's keys and law date (L §6.4)
            ak = ('sexpr', r.sid, tuple(vkey(k) for k in keys), d, ctx.key()) + self.sees_key(ctx)
            act = self.__dict__.setdefault('_sexpr_active', set())
            if ak in act:
                raise refuse('RUN-CYCLE', '%s reads itself through its scenario row %s' % (org, r.sid))
            act.add(ak)
            try:
                v = self.ev(v[1], {}, ctx.but(law=d) if d is not None else ctx)
            finally:
                act.discard(ak)
            if isinstance(v, TallyError):
                raise v
            v = self.as_type(v, info.type, org)
        # held (L §8.2): a row whose span has a start and no end, read at a law date after K
        if r.instant is None and d is not None:
            sp = r.span(ctx.cut)
            if not sp.always and sp.start is not None and sp.end is None and d > self.ask_K:
                per = fmt(period) if period is not None else d.isoformat()
                self.reg(('held', '%s = %s (%s), read for %s' % (org, fmt_hole(v) if row_hole else '?' if isinstance(v, Hole) else fmt_typed(
                    v, info.type), r.version.id, per)))
        if isinstance(v, Hole):
            # a computed value that comes out a hole names what its read met, never one value: `?` (P32)
            return v
        if isinstance(v, Iv):
            # the read names the unknown day (tally 2.1.7 R3, L §4.4): its row and cell
            v = Iv(v.lo, v.hi, v.src, origin=(r.sid, org), name=('row', r.sid, org))
        if isinstance(v, Num) and any(b.startswith('$') for b, e in v.u):
            # a per-unit price num PLN/u takes the key it is read at (L §3.2)
            env = {b.var: key_text(k) for b, k in zip(info.binds, keys)}
            v = Num(v.q, U.subst(v.u, env), money=v.money, isint=v.isint, rate=v.rate)
        return v

    def no_candidate(self, info, keys, ctx, d, period, calendar=False):
        """The gap rule: a hole, or none outside a lifespan (L §4.6 step 5)."""
        m = self.m
        for b, k in zip(info.binds, keys):
            if b.dom[0] == 'kind' and isinstance(k, Thing):
                t = m.things.get(k.name)
                if t is None:
                    continue
                if d is not None and m.same_sides(t, m.kinds[b.dom[1]].subtree(m)) is not None:
                    # a thing stated same (L §6.1): outside the lifespan both sides state, none; where they disagree,
                    # HOLE-SAME (raised by alive_on, a hole at the read)
                    if not m.alive_on(t, b.dom[1], d, ctx.cut, getattr(b, '_owner', None)):
                        return NONE
                    continue
                sp = m.member_span(t, b.dom[1], ctx.cut)
                if d is not None and (sp is None or not sp.contains(d)):
                    return NONE
        org = self.origin(info, keys)
        if calendar:
            return Hole([('calendar %s doesn\'t cover %s' % (info.id, d.year), org)])
        if info.question:
            return Hole([(info.question, org)])
        ks = ', '.join(key_text(k) for k in keys)
        if period is None and d is None:
            # "Read with no law date (an input whose rows all govern always, §4.3 rule 2), the question ends at no
            # value: x at k: no value, x: no value" (L §4.6 step 5)
            if keys:
                return Hole([('%s at %s: no value' % (info.id, ks), org)])
            return Hole([('%s: no value' % info.id, org)])
        if period is not None:
            return Hole([('%s at %s: no value for %s' % (info.id, ks, fmt(period)), org)])
        if keys:
            return Hole([('%s at %s: no value at %s' % (info.id, ks, d), org)])
        return Hole([('%s: no value at %s' % (info.id, d), org)])

    def index_assumed(self, info):
        """An index with `assumed`: every figure keyed by it, and every result that reaches one, lists
        `assumed: <index>: <reason>` (L §5.6, §8.2), whatever the figure's value (a hole included)."""
        for b in info.binds:
            dom = b.dom
            if dom[0] == 'index':
                ix = self.m.indexes.get(dom[1])
                if ix is not None and ix.assumed is not None:
                    self.reg(('assumed', '%s: %s' % (ix.id, ix.assumed), ''))

    def read_input(self, info, keys, ctx, calendar=False, probe=False):
        self.index_assumed(info)
        pv = self.pin_value(info, keys, ctx)
        if isinstance(pv, tuple) and pv[0] == 'fields':
            return self.field_pins(info, keys, pv[1], pv[2],
                                   lambda: self.input_rows(info, keys, ctx, calendar, False))
        if pv is not NOPIN:
            return self.pinned_read(pv, info, keys)
        return self.input_rows(info, keys, ctx, calendar, probe)

    def input_rows(self, info, keys, ctx, calendar, probe):
        """An input read from its rows, no pin holding."""
        d, period = self.time_point(info, keys, ctx)
        if info.reading:
            return self.read_reading(info, keys, ctx, probe)
        if isinstance(d, Hole):
            return self.read_at_hole_law(info, keys, ctx, d, calendar, probe)
        self.need_law(d, info)
        try:
            cands = self.candidates(info.rows, keys, d, ctx, info)
        except HoleSignal as h:
            return h.hole
        r = self.choose(cands, info, 'input')
        if r is None:
            v = self.no_candidate(info, keys, ctx, d, period, calendar)
            if probe and isinstance(v, Hole):
                return ('missing',)
            return v
        v = self.row_value(r, info, keys, ctx, d, period)
        if probe and isinstance(v, Hole) and isinstance(r.val, tuple) and r.val[0] == 'hole':
            return ('missing',)
        if info.prices is not None:
            v = self.prices(info, keys, ctx, v, d)
        return v

    def read_at_hole_law(self, info, keys, ctx, d, calendar, probe):
        """An input read at a law date that is a hole (a hole `at` measured for C-4's clause, moves.law_hole_inst):
        the value every day the hole may be gives, else the hole; a hole with no days it carries may be any day, so
        it is the hole (L §5.14: "a day that is a hole … has no bound"; tally 2.3 review of G1, B2)."""
        days = []
        for q in d.qs:
            ws = CARRY.get(q)
            if not ws:
                # a `?` law date may be any day: the read is its hole, and the rows it may take are its reads, so a
                # later version that changes them changes what was measured (moves.hole_day_steps; the lead's P8)
                self.law_hole_rows(info, keys, ctx)
                return d
            for w in ws:
                days.extend(w[2])
        out = None
        if not days:
            self.law_hole_rows(info, keys, ctx)
            return d
        for x in sorted(set(days)):
            v = self.read_input(info, keys, ctx.but(law=x), calendar, probe)
            if isinstance(v, (Hole, tuple, TallyError)) or (out is not None and vkey(v) != vkey(out)):
                return d
            out = v
        return d if out is None else out

    def law_hole_rows(self, info, keys, ctx):
        """The rows a read at a law date that is a hole may take: every visible row at its keys."""
        for r in info.rows:
            if self.row_matches(r, keys, info) and self.unstated_ok(r, keys, info) and self.row_visible(r, ctx):
                self.cur.rows[r.sid] = r

    def prices(self, info, keys, ctx, v, d):
        """A figure in Y prices (L §3.4)."""
        if isinstance(v, Hole) or v is NONE:
            return v
        Y = info.prices
        if info.prices_by is None:
            if d.year == Y:
                return v
            return Hole([('%s is in %d prices; no index moves it to %s' % (info.id, Y, d), self.origin(info, keys))])
        hit = self.m.lookup(info.prices_by, info.regime)
        if hit is None or hit[0] not in ('input', 'def') or len(hit[1].binds) != 1:
            raise LoadError('LOAD-NAME', 'prices by %s: not an input or a def keyed by one time index' %
                            info.prices_by)
        idx = hit[1]
        b = idx.binds[0]
        if b.dom[0] != 'index' or self.m.indexes[b.dom[1]].pk is None:
            raise LoadError('LOAD-KEY', 'prices by %s: not keyed by a time index' % idx.id)
        ix = self.m.indexes[b.dom[1]]
        ky = None
        for k in ix.keys:
            if isinstance(k, Period) and k.kind == 'year' and k.label() == '%04d' % Y:
                ky = k
        if ky is None:
            raise LoadError('LOAD-KEY', 'prices %d by %s needs an index with a key for the year %d' % (Y, idx.id, Y))
        kd = ix.holding(d)
        if kd is None:
            raise refuse('RUN-KEY', '%s is outside %s' % (d, ix.id))
        if hit[0] == 'def':
            # a level built from an inflation row is a def (L §3.4)
            a = self.read_def(idx, [kd], ctx)
            bb = self.read_def(idx, [ky], ctx)
        else:
            a = self.read_input(idx, [kd], ctx)
            bb = self.read_input(idx, [ky], ctx)
        if isinstance(a, Hole) or isinstance(bb, Hole):
            for x in (a, bb):
                if not isinstance(x, Hole):
                    self.no_none(x, 'arithmetic')
            return merge(v, a, bb)
        self.no_none(a, 'arithmetic')
        self.no_none(bb, 'arithmetic')
        if bb.q == 0:
            raise refuse('RUN-DIV', 'division by zero')
        # value x idx[d] / idx[Y], exactly, as num CUR (L §3.4); an enclosure rides with it (L §7.3)
        num = arith('*', Num(v.q, v.u), a, None, None, None)
        r = arith('/', num, bb, None, None, None)
        return Num(r.q, v.u, enc=r.enc)

    def read_reading(self, info, keys, ctx, probe=False):
        """A plain read of a reading takes the reading at that instant (L §4.6 Readings); a reading replaced by `none`
        is removed (carry_latest; #169-c)."""
        d = ctx.law
        self.need_law(d, info)
        try:
            r = self.choose(self.candidates(info.rows, keys, d, ctx, info, instant=d), info, 'reading')
            v = self.row_value(r, info, keys, ctx, None, None) if r is not None else NONE
        except HoleSignal as h:
            return h.hole
        if v is NONE:
            if probe:
                return ('missing',)
            org = self.origin(info, keys)
            return Hole([('%s has no reading at %s' % (org, d), org)])
        if probe and isinstance(v, Hole):
            return ('missing',)
        return v

    def e_lastx(self, n, env, ctx):
        """last(x[k], d): the written carry (L §4.6)."""
        r = n.ref
        info = self.m.inputs[r._r[2]]
        keys, hole = self.key_values(info, r.keys if r.k == 'index' else [], r._convs, env, ctx)
        if hole is not None:
            return hole
        dv = self.ev(n.d, env, ctx)
        if isinstance(dv, Hole):
            return dv
        d = self.date_of(dv, 'the day of last')
        v = self.last_value(info, keys, d, ctx)
        if v is NONE:
            org = self.origin(info, keys)
            if info.reading:
                # L §4.6 Readings: "With no reading on or before d, last and since are holes (HOLE-NOREADING)"; L §8.1:
                # "<x>[k] has no reading on or before <d>"
                return Hole([('%s has no reading on or before %s' % (org, d), org)])
            return self.no_candidate(info, keys, ctx, d, None)
        return v

    def pinned_read(self, pv, info, keys):
        """A pin's value as the read of the cell it pins: a window written there is an unknown day named by that
        read, as an input's, a def's or a `last` read names it (L §4.4: a copy keeps the name, a pin whose value is
        the read; §8.2 `unknown day:`; P30; tally 2.2, pick P26)."""
        if isinstance(pv, Iv) and pv.origin is None and pv.carry is None and isinstance(pv.lo, datetime.date):
            # a computed window keeps the names it was computed from (L §4.4 l.667; tally 2.2.1, 221.C1)
            org = self.origin(info, keys)
            return Iv(pv.lo, pv.hi, pv.src, origin=('pin %s' % org, org),
                      name=('pin', info.id, tuple(_kv(k) for k in keys)))
        return pv

    def last_value(self, info, keys, d, ctx):
        """last(x[k], d), the one carry every form defined by it reads (L §4.6; `by last(p)`, `priced last(p)`,
        L §5.10; tally 2.1.7 R6, #118, #123): the latest row whose span began on or before d (the latest reading for
        a reading), marked held unless it governs always; NONE where no row began."""
        pv = self.pin_value(info, keys, ctx)
        if isinstance(pv, tuple) and pv[0] == 'fields':
            return self.field_pins(info, keys, pv[1], pv[2], lambda: self.last_row(info, keys, d, ctx))
        if pv is not NOPIN:
            return self.pinned_read(pv, info, keys)
        return self.last_row(info, keys, d, ctx)

    def last_row(self, info, keys, d, ctx):
        """last(x[k], d) from the rows, no pin holding."""
        try:
            cands = self.candidates(info.rows, keys, d, ctx, info, last_before=d)
        except HoleSignal as h:
            return h.hole
        hit = self.carry_latest(info, keys, cands, ctx)
        if hit is None:
            return NONE
        latest, v, row = hit
        sp = row.span(ctx.cut)
        # held where it is read past its row's span (L §4.6, §8.2; tally 2.1.7 R7, P31): a reading past its instant's
        # day, a state row past its span's end; a row that governs always is timeless
        past = (d > self.reading_on(row, info, ctx)) if info.reading else (
            not sp.always and sp.end is not None and d >= sp.end)
        if past:
            self.reg(('held', '%s = %s (%s), read for %s' % (self.origin(info, keys), fmt_typed(v, info.type),
                                                              row.version.id, d)))
        return v

    def carry_began(self, c, inf, ctx):
        """The day a row carries from: a reading's instant (reading_on), a state row's span start."""
        if inf.reading:
            return self.reading_on(c, inf, ctx)
        sp = c.span(ctx.cut)
        return datetime.date.min if sp.always or sp.start is None else sp.start

    def carry_latest(self, info, keys, cands, ctx):
        """The latest day a row of cands began on, with that row's value and the row; None when none began.  A
        reading replaced by `none` is removed, so the instant before it is the last (L §4.6 Readings, L §5.19 l.1728;
        tally 2.1.8 §4, #169-c, P24): last, since and a plain read skip it."""
        days = sorted(set(self.carry_began(c, info, ctx) for c in cands), reverse=True)
        for day in days:
            row = self.choose([c for c in cands if self.carry_began(c, info, ctx) == day], info, 'last')
            v = self.row_value(row, info, keys, ctx, None, None)
            if info.reading and v is NONE:
                continue
            return day, v, row
        return None

    def e_call_since(self, n, env, ctx):
        r = n.args[0]
        info = self.m.inputs[r._r[2]]
        keys, hole = self.key_values(info, r.keys if r.k == 'index' else [], r._convs, env, ctx)
        if hole is not None:
            return hole
        dv = self.ev(n.args[1], env, ctx)
        if isinstance(dv, Hole):
            return dv
        d = self.date_of(dv, 'the day of since')
        try:
            cands = self.candidates(info.rows, keys, d, ctx, info, last_before=d)
        except HoleSignal as h:
            return h.hole
        # the latest reading not removed by a replace to none (carry_latest; #169-c); with none, L §4.6 Readings /
        # L §8.1 HOLE-NOREADING: "<x>[k] has no reading on or before <d>"
        hit = self.carry_latest(info, keys, cands, ctx)
        if hit is None:
            org = self.origin(info, keys)
            return Hole([('%s has no reading on or before %s' % (org, d), org)])
        return Int((d - hit[0]).days)

    def reading_on(self, r, info, ctx):
        """A reading's day: its instant's."""
        return r.instant[0]

    # -- defs (L §5.11) ----------------------------------------------------------------
    def def_axes(self, qid):
        """The axes a def's cone reaches, or None when the cone reaches movements or balances (whose timeline
        carries every axis): E §3.2, the context is trimmed to what the item can depend on. A cone that holds a def
        keyed by a movement reads the movements its key ranges over, which the dependency graph doesn't record, so
        it is no plain cone (tally 2.2, 2.2-10)."""
        cache = self.m.__dict__.setdefault('_def_axes', {})
        if qid in cache:
            return cache[qid]
        ch = getattr(self.m, 'checker', None)
        out = None
        if ch is not None and not self.movement_keyed_cone(qid):
            seen = set()
            stack = [('def', qid)]
            axes = set()
            plain = True
            while stack and plain:
                x = stack.pop()
                if x in seen:
                    continue
                seen.add(x)
                if x[0] not in ('def', 'input', 'band', 'axis'):
                    plain = False
                    break
                if x[0] == 'input':
                    inf = self.m.inputs.get(x[1])
                    if inf is None or inf.observed or inf.reading or getattr(inf, 'builtin', False):
                        plain = False
                        break
                axes |= ch.axes_of.get(x, set())
                if x[0] == 'axis':
                    axes.add(x[1])
                for t in ch.edges.get(x, {}):
                    stack.append(t)
            if plain:
                out = frozenset(axes)
        cache[qid] = out
        return out

    def movement_keyed_cone(self, qid):
        """Whether def qid's cone holds a def whose header key ranges over an event kind (a subkind's included): its
        cell reads those movements (tally 2.2, 2.2-10; E §3.2, §7 step 1)."""
        cache = self.m.__dict__.setdefault('_movement_keyed_cone', {})
        if qid in cache:
            return cache[qid]
        ch = getattr(self.m, 'checker', None)
        edges = ch.edges if ch is not None else {}
        seen = set()
        stack = [('def', qid)]
        out = False
        while stack and not out:
            x = stack.pop()
            if x in seen:
                continue
            seen.add(x)
            if x[0] == 'def' and self.keyed_by_movement(x[1]):
                out = True
            stack.extend(edges.get(x, {}))
        cache[qid] = out
        return out

    def keyed_by_movement(self, qid):
        """Whether def qid's header key ranges over an event kind, a subkind's included (L §5.6, §5.19). A def's key
        can't range over an observed input's rows (LOAD-KEY), so a kind is the one case."""
        d = self.m.defs.get(qid)
        for b in (d.binds if d is not None else ()):
            k = b.dom[1] if b.dom[0] == 'kind' else None
            seen = set()
            while k in self.m.kinds and k not in seen:
                seen.add(k)
                kn = self.m.kinds[k]
                if kn.spec == 'event':
                    return True
                k = kn.parent if kn.spec == 'sub' else None
        return False

    def read_def(self, info, keys, ctx):
        w = ctx.walk
        if ctx.wp is not None and w is not None and not w.proj and info.id in getattr(self.m, 'walk_bound', ()) and \
                not getattr(self, '_explaining_wb', False):
            # a walk-bound def's cell at each walk point of the main walk, kept for explain (E §10)
            rec = self.walk_cells.setdefault((id(w), info.id, tuple(_kv(k) for k in keys)), {})
            try:
                v = self._read_def(info, keys, ctx)
            except TallyError as e:
                rec[ctx.wp] = e
                raise
            rec[ctx.wp] = v
            return v
        return self._read_def(info, keys, ctx)

    def _read_def(self, info, keys, ctx):
        self.index_assumed(info)
        if ctx.path is not None and info.id not in self.m.random_items and not self.movement_keyed_cone(info.id):
            # a cell no random fact reaches is shared by every path (E §7 step 1); one whose cone holds a def keyed by
            # a movement reads that movement, which a path may draw (tally 2.2, 2.2-10)
            ctx = ctx.but(path=None)
        if ctx.axes:
            # an item that reaches no axis has no axis options in its context (E §3.2)
            ra = self.def_axes(info.id)
            if ra is not None and any(a not in ra for a, o in ctx.axes):
                ctx = ctx.but(axes=tuple((a, o) for a, o in ctx.axes if a in ra))
        if ctx.wp is not None and info.id not in getattr(self.m, 'walk_bound', ()):
            # only a walk-bound def carries the walk point (E §3.2); one that may read an outcome, its reader's day
            ctx = ctx.but(walk=None, wp=None, dday=ctx.decision())
        if ctx.dday is not None and info.id not in self.m.random_items and not any(p.kind in SAMPLES for p in ctx.pins):
            ctx = ctx.but(dday=None)
        pv = self.pin_value(info, keys, ctx)
        if isinstance(pv, tuple) and pv[0] == 'fields':
            return self.field_pins(info, keys, pv[1], pv[2], lambda: self.def_rules(info, keys, ctx))
        if pv is not NOPIN:
            return self.pinned_read(pv, info, keys)
        return self.def_rules(info, keys, ctx)

    def def_rules(self, info, keys, ctx):
        """A def read from its rules, no pin holding."""
        env = {b.var: self.keyval(k, b.dom) for b, k in zip(info.binds, keys)}
        for b in info.binds:
            if b.node.where is not None:
                w = self.ev(b.node.where, env, ctx.but(law=None))
                if w is not True:
                    # the def is defined where its key bind's where holds (L §5.6) (L §8.4 What isn't defined is refused)
                    raise refuse('RUN-DOMAIN', '%s read at a key its key bind\'s where leaves out' % info.id)
        at = info.at
        if at is None:
            lctx = ctx.but(law=None)
            return self.def_cell(info, keys, env, lctx)
        if at.k == 'law_reader':
            if ctx.law is None:
                raise refuse('LOAD-LAWDATE', 'ask reaches an at reader def (%s) without law' % info.id)
            return self.def_cell(info, keys, env, ctx)
        if at.k == 'law_expr':
            lv = self.law_value(at.e, env, ctx, info)
            if isinstance(lv, Hole):
                return lv
            if isinstance(lv, Iv):
                return self.def_window(info, keys, env, ctx, lv)
            return self.def_cell(info, keys, env, ctx.but(law=lv))
        raise NotYet('a law date of the form %s' % at.k)

    def law_value(self, e, env, ctx, info):
        # the reads inside `at e` are made at the law date of the read that asks for the def: its reader's,
        # or the ask's `law` (L §4.3)
        v = self.ev(e, env, ctx)
        if isinstance(v, Hole):
            return v
        if isinstance(v, datetime.date):
            return v
        if isinstance(v, Iv):
            return v
        if v is NONE:
            raise refuse('RUN-NONE', 'the law date of %s is none here' % info.id)
        if v is NEVER:
            # never is later than every date (L §3.1): no law governs it (L §8.4 What isn't defined is refused)
            raise refuse('RUN-DOMAIN', 'the law date of %s is never' % info.id)
        if isinstance(v, Period):
            raise LoadError('LOAD-LAWPERIOD', 'at %s: a period is not a law date' % fmt(v))
        raise refuse('LOAD-UNIT', 'the law date of %s is %s' % (info.id, fmt(v)))

    def def_window(self, info, keys, env, ctx, w):
        """An at that gives a window reads the def once per law-date class the window overlaps
        (L §4.3); every day of the window gives the same values as its classes."""
        days = [w.lo + datetime.timedelta(days=i) for i in range((w.hi - w.lo).days + 1)]

        def same(a, b):
            if isinstance(a, Hole) or isinstance(b, Hole):
                return isinstance(a, Hole) and isinstance(b, Hole) and set(a.qs) == set(b.qs)
            return vkey(a) == vkey(b)
        vals = []
        tracing, self.tracing = self.tracing, False
        try:
            for dd in days:
                vals.append(self.def_cell(info, keys, env, ctx.but(law=dd)))
        finally:
            self.tracing = tracing
        if tracing:
            # `explain` shows one step per law-date class, at its first day inside the window (L §4.4, E §10; tally
            # 2.3, the lead's P9, Q5): refcore takes a class to start where the value or a span of the reality does
            starts = self.span_bounds()
            for k, dd in enumerate(days):
                if k == 0 or dd in starts or not same(vals[k], vals[k - 1]):
                    vals[k] = self.def_cell(info, keys, env, ctx.but(law=dd))
        imprecise = carry_hole(Hole([('date within %s not precise enough for the law date of %s' % (
            w.window_text(), info.id), self.origin(info, keys))]), w)

        if all(same(v, vals[0]) for v in vals):
            return vals[0]
        # L §4.3: "If all give one value, that is the value; otherwise it is HOLE-IMPRECISE" (round 18, C3-7: the
        # classes are bounded by lifespans too, E §3.2). refcore reads every day of the window, so every boundary is
        # one; a day whose value is no hole and differs from another day's lies in another class, so the classes
        # differ (snap11 let any hole win over HOLE-IMPRECISE)
        if not all(isinstance(v, Hole) for v in vals):
            return imprecise
        # every day a hole, not all alike: holes of rows or questions that differ lie in different classes; but the
        # gap rule's hole names its law date (L §4.6 step 5, `no value at <law date>`), which E §3.2 says is the same
        # value on every day of a class, and the class's extent ("the rows and rules the item reaches") then decides
        # whether the window holds one class or two
        dated = re.compile(r': no value at \d{4}-\d{2}-\d{2}$')
        if any(dated.search(q[0]) for v in vals for q in v.qs):
            # E §3.2 (round 19, GD-22): "A stretch of law dates over which the rows and rules the item reaches don't
            # change is one class even where no row covers it, so a window at inside such a stretch is read once, at
            # its first day inside the window, and gives one hole, which names that day". refcore has no class
            # computation: it takes the window as one stretch where no span of the reality (a version's governs, a
            # row's or rule's own span, a lifespan or membership) starts or ends inside it, a superset of the item's
            # boundaries, and the days' holes agree but for the dates they name
            def norm(v):
                return frozenset((dated.sub(': no value at D', q[0]),) + tuple(q[1:]) for q in v.qs)
            if all(norm(v) == norm(vals[0]) for v in vals):
                if not self.window_bounded(days):
                    return vals[0]
                raise NotYet('the law-date classes of a window at (%s) whose days give the gap rule\'s holes, with a '
                             'span boundary of the reality inside it (E §3.2)' % w.window_text())
        return imprecise

    def window_bounded(self, days):
        """Whether a span boundary of the reality falls inside the days (after the first): a version's governs, a row's
        or a rule's own span, a thing's entry (lifespan or membership)."""
        lo, hi = days[0], days[-1]
        return any(lo < b <= hi for b in self.span_bounds())

    def span_bounds(self):
        """The days a span of the reality starts on or ends before (a span's end is its first day after): a version's
        governs, a row's or a rule's own span, a thing's entry (lifespan or membership)."""
        m = self.m
        bs = set()

        def add(sp):
            if sp is None or getattr(sp, 'always', False):
                return
            for d in (sp.start, sp.end):
                if isinstance(d, datetime.date):
                    bs.add(d)
        for v in m.versions.values():
            add(getattr(v, 'governs', None))
            for mv, sp in getattr(v, 'moved_by', ()):
                add(sp)
        for inf in m.inputs.values():
            for r in getattr(inf, 'rows', ()):
                add(getattr(r, 'own_span', None))
        for d in m.defs.values():
            for rvs in getattr(d, 'rules', {}).values():
                for rv in rvs:
                    add(getattr(rv, 'span', None))
        for th in m.things.values():
            for e in th.entries:
                add(getattr(e, 'span', None))
        return bs

    def def_cell(self, info, keys, env, ctx):
        ck = ('def', info.id, tuple(_kv(k) for k in keys), ctx.key())
        if any(isinstance(k, Mv) and k.listed for k in keys):
            ck += ('listed',)       # the walk's own reading of an adjustment, apart from an ask's (ruling 80)
        if self.def_axes(info.id) is None:
            # its cone reaches a leg: one cell per movement, as of its booking, and one for the asks (E §3.2)
            ck += self.sees_key(ctx)
        hit = self.memo.get(ck)
        if hit is not None and not self.tracing:
            v, err, coll = hit
            self.cur.merge(coll)
            if err is not None:
                raise err
            return self.named(v, info, keys, ctx)
        if ck in self.active:
            e = refuse('RUN-CYCLE', '%s reads itself through a computed key' % self.origin(info, keys))
            # the cell the cycle closes at: an existence cell it runs through names its move (moves.m_link_tuple)
            e.cycle_key = ck
            raise e
        self.active.add(ck)
        tn = None
        if self.tracing:
            if ck in self.trace_cells:
                prev = self.trace_cells[ck]
                if self.trace_stack:
                    self.trace_stack[-1].children.append(('ref', prev))
                self.active.discard(ck)
                hit = self.memo.get(ck)
                if hit is not None:
                    v, err, coll = hit
                    self.cur.merge(coll)
                    if err is not None:
                        raise err
                    return v
            tn = TraceNode('def', self.origin(info, keys))
            tn.law = ctx.law
            tn._t = info.type
            tn.def_id = info.id     # the fold of a chain of one def's cells (E §10; tally 2.1.7 S4, #131)
            tn.keys = keys
            if self.trace_stack:
                self.trace_stack[-1].children.append(('node', tn))
            self.trace_cells[ck] = tn
            self.trace_stack.append(tn)
        c = Coll()
        self.stack.append(c)
        err = None
        v = None
        try:
            v = self.as_type(self.eval_rules(info, keys, env, ctx, tn), info.type, info.id)
        except TallyError as e:
            err = e
        finally:
            self.stack.pop()
            self.active.discard(ck)
            if tn is not None:
                self.trace_stack.pop()
                tn.value = v if err is None else err
        if not isinstance(err, NotRun):
            self.memo[ck] = (v, err, c)
        self.cur.merge(c)
        if err is not None:
            raise err
        return self.named(v, info, keys, ctx)

    def named(self, v, info, keys, ctx):
        """A def's read names the unknown day its value is (tally 2.1.7 R3, L §4.4): a copy keeps the name of the read
        it copies; a computed window, which has none, takes the def's cell, its keys and the law date, cut and pins it
        depends on (E §3.2: the context trimmed to the def's cone), so two reads of one cell are one value and a pin the
        def doesn't read doesn't rename it (F8)."""
        if not isinstance(v, Iv):
            return v
        if v.origin is None and v.carry is None and isinstance(v.lo, datetime.date):
            # a window no cell holds yet (written in the rule, or an observed row's field, which no pin reaches): the
            # def's cell is the one a caller pins (L §8.2 `unknown day:`; tally 2.2.1 R21, 221.4)
            cell = info.id + ('[%s]' % ', '.join(key_text(k) for k in keys) if keys else '')
            org = ('def ' + cell, cell)
            if v.name is not None:
                return Iv(v.lo, v.hi, v.src, origin=org, name=v.name, carry=None)
        else:
            org = v.origin
            if v.name is not None:
                return v
        cone = self.def_cone(info.id)
        pins = ctx.pins if cone is None else tuple(q for q in ctx.pins if getattr(q, 'item', None) in cone)
        nm = ('def', info.id, tuple(_kv(k) for k in keys), ctx.law, ctx.cut, tuple(repr(q.key()) for q in pins),
              ctx.axes, ctx.world, ctx.path)
        # the unknown days it was computed from travel with it (L §4.4 l.668, X2; item 11 of the follow-up)
        return Iv(v.lo, v.hi, v.src, origin=org, name=nm, carry=getattr(v, 'carry', None))

    def def_cone(self, qid):
        """The ids of the items a def's cone reaches, or None when it reaches movements or balances (whose walk any pin
        may reach)."""
        cache = self.m.__dict__.setdefault('_def_cone', {})
        if qid in cache:
            return cache[qid]
        ch = getattr(self.m, 'checker', None)
        out = None
        if ch is not None:
            seen = set()
            stack = [('def', qid)]
            plain = True
            while stack and plain:
                x = stack.pop()
                if x in seen:
                    continue
                seen.add(x)
                if x[0] not in ('def', 'input', 'band', 'axis'):
                    plain = False
                    break
                for t in ch.edges.get(x, {}):
                    stack.append(t)
            if plain:
                out = frozenset(x[1] for x in seen)
        cache[qid] = out
        return out

    def as_type(self, v, t, what):
        """A value as the type t of what it is given to has it, whatever gives it: a rule, a pin, a scenario's row, a
        band's row or argument, an attribute, a record's field (L §5.11; tally 2.3.2, R4)."""
        if isinstance(v, OutKey):
            raise refuse('RUN-KEY', '%s is outside %s' % (v.text, v.index))
        if t is None or isinstance(v, (Hole, Special)):
            return v
        if t.k == 'record' and isinstance(v, Rec):
            typed = [(f, self.as_type(x, t.field(f), what)) for f, x in v.fields]
            return Rec(typed) if any(y is not x for (_, y), (_, x) in zip(typed, v.fields)) else v
        if t.k == 'int' and isinstance(v, Num):
            if v.q.denominator != 1:
                raise refuse('RUN-NOT-INT', '%s is not an integer' % fmt(v))
            return v if v.isint else Num(v.q, (), isint=True, enc=v.enc)
        if t.k == 'num' and isinstance(v, Num) and (v.money or v.isint):
            return Num(v.q, v.u or (t.u if v.isint else ()), enc=v.enc)
        if t.k == 'money' and isinstance(v, Num) and not v.money:
            if v.isint and (v.q == 0):
                return Money(0, t.cur)
            raise refuse('LOAD-UNIT', 'a num stored as money in %s' % what)
        if t.k == 'key' and isinstance(v, (Period, datetime.date)):
            ix = self.m.indexes.get(t.ix)
            if ix is not None and ix.pk is None and fmt(v) in ix.texts:
                return ix.texts[fmt(v)]     # a month or a day a list names is that key of it, as the list writes it
            if ix is not None and not ix.has(v):
                raise refuse('RUN-KEY', '%s is outside %s' % (fmt(v), ix.id))
            return v
        if t.k == 'key' and isinstance(v, Num) and v.isint:
            ix = self.m.indexes.get(t.ix)
            if ix is not None and ix.isint:
                k = int(v.q)
                if not ix.has(k):
                    raise refuse('RUN-KEY', '%d is outside %s' % (k, ix.id))
                return v
        return v

    def rule_exists(self, rv, p, ctx, info):
        """Whether a version of a rule exists at day p under the cut (L §5.11 step 2)."""
        K = ctx.cut
        if rv.version is not None and not in_world(rv.version):
            return False
        if rv.v is not None and not in_world(rv.v):
            # pointing at a scenario version: outside the scenario the rule is never a candidate (L §6.4)
            return False
        if rv.version is not None:
            vis = visible(rv.version.known, ctx.cut)
            if not vis:
                return False
            if not self.wording_ok(rv.version, info.id, ctx, rv.span):
                return False
            sp = rv.span if rv.span is not None else rv.version.span_at(K)
            if sp is None:
                return False
            if p is None:
                if sp.always:
                    # a rule whose version governs always isn't law-dated (L §4.3 rule 1)
                    return True
                raise NotYet(LAWGUARD % ('a dated rule of %s' % info.id))
            return sp.contains(p)
        ok = True
        if rv.v is not None:
            vis = visible(rv.v.known, ctx.cut)
            if not vis:
                return False
            if not self.wording_ok(rv.v, info.id, ctx, rv.span):
                return False
            sp = rv.v.span_at(K)
            if sp is None:
                return False
            if p is None and sp.always:
                # its version governs always: the rule's value doesn't change with the law date (L §4.3 rules 1-2)
                ok = True
            elif p is None:
                raise NotYet(LAWGUARD % ('a rule with v of %s' % info.id))
            else:
                ok = sp.contains(p)
        if ok and rv.span is not None:
            if p is None:
                raise NotYet(LAWGUARD % 'a rule with its own governs')
            ok = rv.span.contains(p)
        return ok

    def rule_in_force(self, info, label, p, ctx):
        vers = [rv for rv in info.rules[label] if self.rule_exists(rv, p, ctx, info)]
        if not vers:
            return None
        reps = [rv for rv in vers if rv.replace]
        if reps:
            best = max(reps, key=lambda rv: rv.known())
            same = [rv for rv in reps if rv.known() == best.known()]
            if len(same) > 1:
                # two versions of the rule known the same day whose spans both hold p: neither replaces the other, a
                # tie (L §4.6 steps 2 and 4; round 18 C1-11)
                vs = ' and '.join(sorted(rv.version.id if rv.version is not None else '?' for rv in same))
                raise refuse('LOAD-OVERLAP', 'rules %s.%s of %s overlap, neither replacing the other' % (
                    info.id, label, vs))
            return best
        if len(vers) > 1:
            raise refuse('LOAD-LABEL', 'rule %s already exists in %s' % (label, info.id))
        return vers[0]

    def beats_order(self, info, labels, live=None):
        """L §5.11 step 3's order: a rule after those that beat it, by label among the rest; the beats of the rules
        in force (a replaced rule's own, tally 2.2.1 S-231.Q1a), else the def's."""
        done = []
        left = set(labels)
        if live is not None:
            beaters = dict((l, set(o for o in labels if l in live[o].node.beats)) for l in labels)
        else:
            beaters = info.beaters
        while left:
            ready = sorted(l for l in left if not (beaters.get(l, set()) & left))
            if not ready:
                raise LoadError('LOAD-CYCLE', 'a beats cycle in %s' % info.id)
            for l in ready:
                done.append(l)
                left.discard(l)
        return done

    def eval_rules(self, info, keys, env, ctx, tn):
        m = self.m
        org = self.origin(info, keys)
        d, period = self.time_point(info, keys, ctx)
        # 1. givens
        if info.givens:
            try:
                cands = self.candidates(info.givens, keys, d, ctx, info)
            except HoleSignal as h:
                return h.hole
            g = self.choose(cands, info, 'given')
            if g is not None:
                v = self.row_value(g, info, keys, ctx, d, period)
                # as written, a record's field that is a hole too; a worked-out one its value, a hole `?` (L §8.2 `given:`)
                self.reg(('given', '%s%s = %s (%s)' % (info.id, g.keys_text(), '?' if isinstance(v, Hole) else fmt_typed(
                    v if isinstance(g.val, tuple) else field_holes(g.val, '', False) if isinstance(g.val, Rec) else g.val,
                    info.type), g.version.id)))
                if tn is not None:
                    tn.lines.append('given %s%s (version %s)' % (info.id, g.keys_text(), g.version.id))
                return v
        # 2. the versions of each rule in force at the law date d (L §5.11 step 2: "Among the versions of one
        # rule that exist at d and K"; L §4.3: the written `at` sets it, a time key doesn't)
        d = ctx.law
        live = {}
        for lab in info.labels:
            rv = self.rule_in_force(info, lab, d, ctx)
            if rv is not None:
                live[lab] = rv
        order = self.beats_order(info, list(live), live)
        applicable = []
        unknown = {}
        state = {}
        missing_true = {}
        for lab in order:
            rv = live[lab]
            beaters = info.beaters.get(lab, set())
            by = sorted(b for b in beaters if b in applicable and lab in live[b].node.beats)
            if by:
                state[lab] = 'beaten by %s' % ', '.join(by)
                continue
            w = rv.node.when
            if w is None:
                applicable.append(lab)
                continue
            self.read_rule(info, lab, rv)
            if tn is not None:
                sub = TraceNode('when', lab)
                self.trace_stack.append(sub)
            c = Coll()
            self.stack.append(c)
            try:
                wv = self.ev(w, env, ctx)
            finally:
                self.stack.pop()
                if tn is not None:
                    self.trace_stack.pop()
                    tn.when_children.append((lab, sub))
            self.cur.merge(c)
            if c.missing:
                missing_true[lab] = list(c.missing)
            if wv is True:
                applicable.append(lab)
            elif wv is False:
                state[lab] = 'not applicable'
            elif isinstance(wv, Hole):
                unknown[lab] = wv
                state[lab] = 'unknown'
            elif wv is NONE:
                raise refuse('RUN-NONE', 'the when of %s.%s is none here' % (info.id, lab))
            else:
                raise refuse('LOAD-UNIT', 'the when of %s.%s is not bool' % (info.id, lab))
        # L §5.11 step 4: "The candidates are the applicable rules that no applicable rule beats"
        cands = [l for l in applicable if not any(l in live[o].node.beats for o in applicable if o != l)]
        for l in applicable:
            if l not in cands:
                state[l] = 'beaten by %s' % ', '.join(sorted(o for o in applicable if l in live[o].node.beats))
        relevant = []
        for u, h in unknown.items():
            beats_cand = any(c in live[u].node.beats for c in cands)
            beaten_by_cand = any(u in live[c].node.beats for c in cands)
            # L §5.11 step 5: "when it would beat a candidate, be a candidate beside the winner, or be the only rule
            # left"
            if beats_cand or not beaten_by_cand or not cands:
                relevant.append(h)
        if len(cands) >= 2 and not relevant:
            # the conflict is a check on the winners, made once no rule of unknown applicability could change them
            # (L §5.11 step 5, §8 what an operation decides; tally 2.3.1 R1, N256.3)
            raise refuse('RUN-CONFLICT', 'rules %s and %s both win for %s on %s' % (
                cands[0], cands[1], org, d if d is not None else 'no law date'))
        if tn is not None:
            tn.rule_states = dict(state)
            tn.rule_vers = live
        if relevant:
            for c in (cands if tn is not None else ()):
                tn.rule_states[c] = 'candidate'
            return merge(*relevant)
        if not cands:
            raise refuse('RUN-NO-RULE', 'no rule applies to %s on %s' % (org, d if d is not None else 'no law date'))
        win = cands[0]
        rv = live[win]
        self.read_rule(info, win, rv)
        if tn is not None:
            tn.rule_states[win] = 'won'
        val = rv.node.value
        for vv in (rv.v, rv.version):
            if vv is not None and vv.assumed is not None:
                self.reg(('assumed', vv.assumed, '%s.%s' % (info.id, win)))
        if win in missing_true and (rv.version or rv.v) is not None:
            self.reg(('missing', (rv.version or rv.v).id))
        if val.k == 'hole':
            return Hole([(val.text, org)])
        if tn is not None:
            sub = TraceNode('value', win)
            self.trace_stack.append(sub)
            whole = val
            while whole.k == 'paren':
                whole = whole.e
            self.trace_whole.add(id(whole))     # a def's whole `to u` is the def's line (L §5.18 Explanation order)
            try:
                v = self.ev(val, env, ctx)
            finally:
                self.trace_stack.pop()
                tn.value_children = sub
            return v
        return self.ev(val, env, ctx)

    def read_rule(self, info, lab, rv):
        """A rule whose `when` or value is evaluated is a read, by its id and the version that holds it (E §3.2)."""
        v = rv.version if rv.version is not None else rv.v
        self.cur.add_rules({('%s.%s' % (info.id, lab), v.id if v is not None else None): rv})

    # -- bands (L §5.9) -------------------------------------------------------------------
    def band_table(self, info, key, ctx):
        """Choose the table by the read rule, a version's table as one row (L §5.9)."""
        d = ctx.law
        cands = []
        for t in info.tables:
            if key is not None and _kv(t.key) != _kv(key):
                continue
            if key is None and t.key is not None:
                continue
            if not in_world(t.version):
                continue
            vis = visible(t.version.known, ctx.cut)
            if not vis or not self.wording_ok(t.version, info.id, ctx):
                continue
            sp = t.version.span_at(ctx.cut)
            if sp is None:
                continue
            if d is None:
                # read with no law date: a band whose every table governs always isn't law-dated (L §4.3, MC-X-F12),
                # so each of its tables governs whatever day; a dated table here is refused at load (LOAD-LAWDATE)
                if not sp.always:
                    raise NotYet(LAWGUARD % ('a read of band %s' % info.id))
            elif not sp.contains(d):
                continue
            cands.append(t)
        return self._table_of(cands, info, key, d)

    def _table_of(self, cands, info, key, d):
        if not cands:
            return None
        # L §4.6 steps 2 to 4 (tally 2.1.7 R4): the innermost layer's tables stand above the layers below, whatever
        # their known dates; inside the layer, known dates and replace decide
        from .loader import version_layer
        top_l = max(version_layer(self.m, t.version) for t in cands)
        lay = [t for t in cands if version_layer(self.m, t.version) == top_l]
        below = [t for t in cands if version_layer(self.m, t.version) < top_l]
        best = max(lay, key=lambda t: t.version.known)
        top = [t for t in lay if t.version.known == best.version.known]
        if len(top) > 1:
            raise refuse('LOAD-OVERLAP', 'band %s: two tables known the same day' % info.id)
        t = top[0]
        if not t.replace:
            others = [o for o in lay if o is not t]
            if others:
                raise refuse('LOAD-OVERLAP', 'band %s: tables overlap without replace' % info.id)
            return [(r, t) for r in t.rows]
        base = self._table_of([o for o in lay if o.version.known < t.version.known]
                              + below, info, key, d)
        if base is None:
            # L §5.9 Rows replaced: "On a day of its span where no table is in force, only a whole table stands, as an
            # input's replace row is its value where no earlier row governs; a patch there is refused (LOAD-REPLACE)"
            # (a whole table that replaces no table on any day of its span is refused at load, round 18 C3-16)
            if getattr(t, 'whole_ok', False):
                return [(r, t) for r in t.rows]
            raise refuse('LOAD-REPLACE', 'replace rows of %s in %s patch no table on %s' % (info.id, t.version.id, d))
        # L §5.9 Rows replaced: the earlier table with the matching rows' values replaced, when every replace row's
        # interval is one of its; otherwise the replace rows form a whole table that replaces it wholly
        if all(any(x.same_interval(r) for r, src in base) for x in t.rows):
            out = []
            for r, src in base:
                rep = [x for x in t.rows if x.same_interval(r)]
                out.append((rep[0], t) if rep else (r, src))
            return out
        if getattr(t, 'whole_ok', False):
            return [(r, t) for r in t.rows]
        raise refuse('LOAD-BAND', 'band %s in %s: the replace rows neither match the earlier table\'s intervals nor '
                     'form a whole table' % (info.id, t.version.id))

    def band_key(self, n, info, env, ctx):
        if not info.binds:
            return None, None
        conv = n._bconv
        kn = n.bkey
        b = info.binds[0]
        if conv[0] == 'lit':
            k = conv[1]
        elif conv[0] == 'axis':
            k = Key(conv[1], self.axis_option(conv[1], ctx))
        else:
            v = self.ev(kn, env, ctx)
            if isinstance(v, Hole):
                return None, v
            k = self.to_key(v, conv, b.dom, kn)
        self.check_key(k, b.dom, ctx)
        return k, None

    def band_origin(self, info, key):
        return info.id if key is None else '%s[%s]' % (info.id, key_text(key))

    def band_rows(self, info, key, ctx):
        rows = self.band_table(info, key, ctx)
        if rows is None:
            org = self.band_origin(info, key)
            # L §4.6 step 5 (an input or a band): "Read with no law date ..., the question ends at no value"
            at = '' if ctx.law is None else ' at %s' % ctx.law
            if key is None:
                return None, Hole([('%s: no value%s' % (info.id, at), org)])
            return None, Hole([('%s at %s: no value%s' % (info.id, key_text(key), at), org)])
        return rows, None

    def call_band(self, n, env, ctx):
        info = self.m.bands[n._r[1]]
        key, hk = self.band_key(n, info, env, ctx)
        if hk is not None:
            return hk
        x = self.ev(n.args[0], env, ctx)
        if isinstance(x, Hole):
            return Hole(x.qs)
        self.no_none(x, 'a band argument')
        if info.argtype.k == 'int':
            x = self.as_type(x, info.argtype, info.id)
        rows, hole = self.band_rows(info, key, ctx)
        if hole is not None:
            return hole
        self.decides_on(x)
        xk = band_x(x, self.m)
        for r, t in rows:
            if r.holds(xk):
                return self.band_value(info, key, r, t, x, ctx)
        return self.band_no_row(info, key, x, ctx)

    def band_no_row(self, info, key, x, ctx):
        """L §8.1 HOLE-UNGOVERNED: "no row of the band's table holds its argument (§5.9)", question "<b>: no row holds
        <x> at <law date>"."""
        org = self.band_origin(info, key)
        if ctx.law is None:
            # a band whose every table governs always is read with no law date (L §4.3, MC-X-F12); L §5.9 and §8.1
            # (round 19, GD-24): "`<b>: no row holds <x>` read with no law date"
            return Hole([('%s: no row holds %s' % (org, fmt(x)), org)])
        return Hole([('%s: no row holds %s at %s' % (org, fmt(x), ctx.law), org)])

    def band_value(self, info, key, r, t, x, ctx):
        org = self.band_origin(info, key)
        if self.tracing and self.trace_stack:
            tn = TraceNode('bandrow', '%s: row %s (version %s%s)' % (
                org, interval_text(r), t.version.id, (', "%s"' % r.locator) if r.locator else ''))
            self.trace_stack[-1].children.append(('node', tn))
        ref = self.cur.rows['%s:%s %s' % (t.version.id, org, interval_text(r))] = BandRowRef(t, r, org)
        if t.version.assumed is not None:
            self.reg(('assumed', t.version.assumed, org))
        sp = t.version.span_at(ctx.cut)
        if sp is not None and not sp.always and sp.start is not None and sp.end is None and ctx.law > self.ask_K:
            self.reg(('held', '%s row %s (%s), read for %s' % (org, interval_text(r), t.version.id, ctx.law)))
        if r.value.k == 'hole':
            return Hole([(r.value.text, org)])
        env = {info.decl.arg: x}
        v = self.as_type(self.ev(r.value, env, ctx), info.type, 'band %s' % info.id)
        if reads_nothing(r.value):
            ref.val = v         # what the row says, typed: `1 PLN` is `1.00 PLN` (ruling 71)
        return v

    def band_ref_key(self, n, env, ctx):
        bid, kn, conv = n._band
        info = self.m.bands[bid]
        if kn is None:
            return info, None, None
        b = info.binds[0]
        if conv[0] == 'lit':
            k = conv[1]
        elif conv[0] == 'axis':
            k = Key(conv[1], self.axis_option(conv[1], ctx))
        else:
            v = self.ev(kn, env, ctx)
            if isinstance(v, Hole):
                return info, None, v
            k = self.to_key(v, conv, b.dom, kn)
        self.check_key(k, b.dom, ctx)
        return info, k, None

    def c_band_lo(self, n, env, ctx):
        info, key, hk = self.band_ref_key(n, env, ctx)
        if hk is not None:
            return hk
        x = self.ev(n.args[1], env, ctx)
        if isinstance(x, Hole):
            return Hole(x.qs)
        self.no_none(x, 'a band argument')
        rows, hole = self.band_rows(info, key, ctx)
        if hole is not None:
            return hole
        self.decides_on(x)
        xk = band_x(x, self.m)
        for r, t in rows:
            if r.holds(xk):
                end = r.lo if n.name == 'band_lo' else r.hi
                if end is None:
                    return NONE
                return self.band_end_value(info, end)
        return self.band_no_row(info, key, x, ctx)

    c_band_hi = c_band_lo

    def band_end_value(self, info, end):
        at = info.argtype
        if isinstance(end, datetime.date):
            return end
        if hasattr(end, 'orig'):
            return end.orig
        if at.k == 'money':
            return Money(end, at.cur)
        if at.k == 'int':
            return Int(end)
        return Num(end, at.u)

    def c_marginal(self, n, env, ctx):
        """marginal(b, x): the sum over rows whose lower end is below x of value × (min(x, hi) − lo)."""
        info, key, hk = self.band_ref_key(n, env, ctx)
        if hk is not None:
            return hk
        x = self.ev(n.args[1], env, ctx)
        if isinstance(x, Hole):
            return Hole(x.qs)
        self.no_none(x, 'a band argument')
        rows, hole = self.band_rows(info, key, ctx)
        if hole is not None:
            return hole
        if rows and rows[0][0].lo is None:
            raise refuse('LOAD-BAND', 'marginal(%s, x) over a first row from -inf' % info.id)
        self.decides_on(x)
        xk = band_x(x, self.m)
        if hasattr(xk, 'orig'):
            # keys and periods are ordered, not measured: a row's width is no quantity (L §8.4)
            raise refuse('LOAD-UNIT', 'marginal(%s, x) over keys: a row\'s width is no quantity' % info.id)
        if not any(r.holds(xk) for r, t in rows):
            return self.band_no_row(info, key, x, ctx)
        from . import hulls as H
        acc = None
        holes = []
        xu = x.u if isinstance(x, Num) else ()
        enc = None
        for r, t in rows:
            if r.lo is None or not (r.lo < xk):
                continue
            hi = xk if r.hi is None or xk < r.hi else r.hi
            width = hi - r.lo
            v = self.band_value(info, key, r, t, x, ctx)
            if isinstance(v, Hole):
                holes.append(v)
                continue
            self.no_none(v, 'marginal')
            if not isinstance(v, Num):
                raise refuse('LOAD-UNIT', 'marginal over rows that are not numbers')
            u, f = U.mul(xu, v.u)
            term = v.q * width * f
            if v.enc is not None or isinstance(x, Num) and x.enc is not None:
                # which rows x passes is decided on its number; min(x, hi) − lo carries its interval (L §7.3)
                w = enc_of(x)
                if w[0] is not None:
                    w = tuple((e if r.hi is None else min(e, r.hi)) - r.lo for e in w)
                enc = H.plus(enc or (acc or 0, acc or 0), H.times(H.times(enc_of(v), w), (f, f)))
            elif enc is not None:
                enc = H.plus(enc, (term, term))
            acc = term if acc is None else acc + term
            ures = u
        if holes:
            return merge(*holes)
        if acc is None:
            u, f = U.mul(xu, info.type.u if info.type.k in ('num', 'money') else ())
            return Num(0, u)
        return Num(acc, ures, enc=enc)

    # -- operators ------------------------------------------------------------------------
    def no_none(self, v, what, node=None, env=None):
        """none is refused where it is used (L §3.1), by the read that gave it, or the expression as written (L §8.4's
        `RUN-NONE` row; tally 2.3.1 R4, Q2.37: `if`, `and`, `or` and `not` are a condition)."""
        if v is NONE:
            raise refuse('RUN-NONE', '%s is none here: %s' % ('a value' if node is None else env_txt(node, env), what))

    def e_bin(self, n, env, ctx):
        a = self.ev(n.l, env, ctx)
        b = self.ev(n.r, env, ctx)
        if (a is NONE or b is NONE) and getattr(n, 'op', None) in ('+', '-', '*', '/') and NEVER not in (a, b):
            # RUN-NONE names the read that gave none (L §8.4's row, `<x>[k] is none here: …`; tally 2.2.1, 233.7)
            raise refuse('RUN-NONE', '%s is none here: arithmetic' % env_txt(n.l if a is NONE else n.r, env))
        return self.binop(n, a, b, ctx)

    def binop(self, n, a, b, ctx):
        op = n.op
        if isinstance(a, Hole) or isinstance(b, Hole):
            # a refusal outranks a hole (L §8.4): none or never in arithmetic is refused whatever the hole holds
            for v in (a, b):
                if v is NEVER:
                    raise refuse('RUN-NONE', 'never in arithmetic')
                if not isinstance(v, Hole):
                    self.no_none(v, 'arithmetic')
            if op == '/' and isinstance(b, Num) and b.q == 0:
                # x / 0 is refused whatever x is: the outcome is decided without the hole (L §8.1), and the refusal
                # outranks it (L §8; tally 2.1.8 R11, #169-a)
                raise refuse('RUN-DIV', 'division by zero')
            if ctx.partial:
                return lin_bin(op, a, b, n)
            return in_range(op, a, b) or merge(a, b)
        if a is NEVER or b is NEVER:
            raise refuse('RUN-NONE', 'never in arithmetic')
        self.no_none(a, 'arithmetic')
        self.no_none(b, 'arithmetic')
        if getattr(n, '_keyarith', False):
            return self.key_arith(n, a, b)
        if getattr(n, '_keydiff', False):
            return self.key_diff(n, a, b)
        if isinstance(a, Iv) or isinstance(b, Iv):
            return self.iv_arith(n, a, b, ctx)
        da = getattr(n, '_datearith', None)
        if da is not None:
            return self.date_arith(n, a, b)
        if isinstance(a, (datetime.date, Period)) or isinstance(b, (datetime.date, Period)):
            return self.date_arith(n, a, b)
        v = arith(op, a, b, n._t, n.l._t, n.r._t)
        if getattr(n, '_rate_duration', False) and v.u:
            raise refuse('LOAD-UNIT', '%s %s %s: a rate times a duration of another period dimension (%s)'
                         % (fmt(a), op, fmt(b), U.fmt(v.u)))
        return v

    def key_arith(self, n, a, b):
        ix_id = n._t.ix
        ix = self.m.indexes[ix_id]
        k = b if isinstance(b, int) else self.int_of(b)
        if n.op == '-':
            k = -k
        if isinstance(a, OutKey):
            raise refuse('RUN-KEY', '%s is outside %s' % (a.text, a.index))
        if ix.isint:
            return Int(self.int_of(a) + k)
        if ix.pk is not None:
            if isinstance(a, datetime.date):
                return add_days(a, k)
            return a.shift(k)
        p = ix.pos(a)
        q = p + k
        if 0 <= q < len(ix.keys):
            return ix.keys[q]
        return OutKey(ix_id, '%s %s %d' % (key_text(a), n.op, abs(k)), None)

    def key_diff(self, n, a, b):
        ix = self.m.indexes.get(n.l._t.ix)
        if ix is None:
            raise refuse('LOAD-UNIT', 'the difference of two things of a kind')
        if isinstance(a, OutKey) or isinstance(b, OutKey):
            # L §3.2 Differences: two keys differ by their positions; key arithmetic outside the index has none, and
            # in a value position it is no key, so the difference has no meaning for its values: load's check met at
            # run, RUN-DOMAIN in the operands' words (§8.4 R-load), as `0.1 + q1` is (SR-B2)
            raise refuse('LOAD-UNIT', '%s %s %s' % (a.text if isinstance(a, OutKey) else fmt(a), n.op,
                                                    b.text if isinstance(b, OutKey) else fmt(b)))
        if ix.isint:
            return Int(self.int_of(a) - self.int_of(b))
        if ix.pk is not None:
            if isinstance(a, datetime.date):
                return Int((a - b).days)
            s = b.steps_to(a)
            if s is None:
                # the difference of two keys of one index is defined (L §4.2); these periods are off its grid
                raise refuse('RUN-DOMAIN', 'the difference of periods %s and %s' % (fmt(a), fmt(b)))
            return Int(s)
        return Int(ix.pos(a) - ix.pos(b))

    def date_arith(self, n, a, b):
        op = n.op
        sign = 1 if op == '+' else -1
        if getattr(n, '_datearith', None) == 'pdiff' and isinstance(a, Period) and isinstance(b, Period):
            # L §4.2 Differences: the int number of periods from b to a (a key of an anchored index is the period
            # in which it starts, L §4.1)
            months = (a.start.year * 12 + a.start.month) - (b.start.year * 12 + b.start.month)
            if a.kind == 'year':
                return Int(a.start.year - b.start.year)
            if a.kind == 'quarter':
                return Int(months // 3)
            return Int(months)
        if isinstance(a, datetime.date):
            if isinstance(b, Num):
                if b.u:
                    if len(b.u) != 1 or b.u[0][1] != 1:
                        raise refuse('LOAD-UNIT', 'a date moves by an int or a duration')
                    per = b.u[0][0]
                    k = b.q * sign
                    if k.denominator != 1:
                        raise refuse('RUN-NOT-INT', '%s is not an integer' % fmt(b))
                    k = int(k)
                    if per == 'day':
                        return add_days(a, k)
                    if per == 'month':
                        return add_months(a, k)
                    if per == 'quarter':
                        return add_months(a, 3 * k)
                    return add_months(a, 12 * k)
                k = self.int_of(b) * sign
                return add_days(a, k)
        if isinstance(a, Period) and isinstance(b, Num) and b.u and len(b.u) == 1 and b.u[0][1] == 1 and \
                b.u[0][0] in ('day', 'month', 'quarter', 'year'):
            # a duration that is a whole number of the period's own periods (L §4.2 Date arithmetic: `y + 5 years`
            # is `y + 5`, `m + 1 year` is `m + 12`); any other is refused at the key (L §8.4)
            per = b.u[0][0]
            q = b.q
            if q.denominator != 1:
                raise refuse('RUN-NOT-INT', '%s is not an integer' % fmt(b))
            unit, amount = ('day', int(q)) if per == 'day' else ('month', int(q) * {'month': 1, 'quarter': 3,
                                                                                     'year': 12}[per])
            if unit != a.unit or amount % a.n:
                raise refuse('RUN-DOMAIN', '%s %s %s: not a whole number of its periods (L §4.2)' % (
                    fmt(a), op, fmt(b)))
            b = Int(amount // a.n)
        if isinstance(a, Period) and isinstance(b, Num) and not b.u:
            k = self.int_of(b) * sign
            if a.kind == 'day':
                return a.shift(k)
            if a.kind == 'month':
                s = add_months(a.start, k)
                return Period(a.kind, s, end_months(s, 1), 'month', a.n) if a.n == 1 else a.shift(k)
            # a quarter or a year moves by whole keys of its index, k steps of n months (L §4.2; tally 2.1.7 B5, #98:
            # a key of a year index by 2 plus 2 years is the next key)
            return a.shift(k)
        raise refuse('LOAD-UNIT', '%s %s %s' % (fmt(a), op, fmt(b)))

    def iv_arith(self, n, a, b, ctx):
        """`date ± duration` on a window: by the ends, a stretch (L §4.4's list); any other arithmetic is the hole."""
        return self.ends(lambda x, y: self.binop_plain(n, x, y, ctx), a, b, what='arithmetic', stretch=True)

    def binop_plain(self, n, a, b, ctx):
        da = getattr(n, '_datearith', None)
        if getattr(n, '_keyarith', False):
            return self.key_arith(n, a, b)
        if da is not None or isinstance(a, (datetime.date, Period)) or isinstance(b, (datetime.date, Period)):
            return self.date_arith(n, a, b)
        return arith(n.op, a, b, n._t, n.l._t, n.r._t)

    def imprecise(self, v, use):
        return HoleSignal(imprecise_hole(v, use))

    def e_not(self, n, env, ctx):
        v = self.ev(n.e, env, ctx)
        if isinstance(v, Hole):
            return Hole(v.qs)
        self.no_none(v, 'a condition', n.e, env)
        return not v

    def e_and(self, n, env, ctx):
        nar = getattr(n, '_narrow', None)
        if nar:
            # L §5.7 (tally 2.1, R-17): "A conjunct that reads them is evaluated only where the test holds, and the
            # conjunction is false where it doesn't"
            for t in nar:
                if self.ev(t, env, ctx) is False:
                    return False
        a = self.ev(n.l, env, ctx)
        self.no_none(a, 'a condition', n.l, env)
        if a is False:
            return False
        b = self.ev(n.r, env, ctx)
        self.no_none(b, 'a condition', n.r, env)
        if b is False:
            return False
        if isinstance(a, Hole) or isinstance(b, Hole):
            return merge(a, b)
        return True

    def e_or(self, n, env, ctx):
        a = self.ev(n.l, env, ctx)
        self.no_none(a, 'a condition', n.l, env)
        if a is True:
            return True
        b = self.ev(n.r, env, ctx)
        self.no_none(b, 'a condition', n.r, env)
        if b is True:
            return True
        if isinstance(a, Hole) or isinstance(b, Hole):
            return merge(a, b)
        return False

    def e_if(self, n, env, ctx):
        asked = getattr(n, '_fieldof', None)
        c = self.ev(n.c, env, ctx)
        if c is True:
            fields_of(n.a, asked)
            return self.ev(n.a, env, ctx)
        if c is False:
            fields_of(n.b, asked)
            return self.ev(n.b, env, ctx)
        self.no_none(c, 'a condition', n.c, env)
        if asked is not None:
            return self.open_if_of(n, asked[0], c, env, ctx)
        # a hole condition: both branches are evaluated, and the if is a hole unless they are equal
        # (L §5.11 Logic, §8.1).  Equal is equal as values: a bare 0 branch takes the type of the whole
        # (L §3.2 Inline figures), so 0 and a num 0 are equal.
        a = self.ev(n.a, env, ctx)
        b = self.ev(n.b, env, ctx)
        if not isinstance(a, Hole) and not isinstance(b, Hole):
            fa = getattr(n.a, '_t', None) is not None and n.a._t.k == 'flex'
            v = equal_but_refused(b, a) if fa else equal_but_refused(a, b)
            if v is not None:
                return v
        return merge(c, a, b)

    def open_if_of(self, n, path, c, env, ctx):
        """An if whose condition is a hole, read for one field: a hole unless its records are equal, whichever field is
        read, a refused field nobody takes left out (L §5.11 Logic; tally 2.3.2, ruling 44). Where the field taken is
        refused in a branch, it is refused: a refusal and a hole both reach it (L §8, What an operation decides)."""
        got = []
        for x in (n.a, n.b):
            fields_of(x, (path, True))
            got.append(self.ev(x, env, ctx))
        for v in got:
            for f in path:
                if isinstance(v, Rec):
                    v = v.get(f)
            e = refused_field(v) if isinstance(v, Rec) else v if isinstance(v, TallyError) else None
            if e is not None:
                raise e
        a, b = got
        if not isinstance(a, Hole) and not isinstance(b, Hole):
            v = equal_but_refused(a, b)
            if v is not None:
                return v
        return merge(c, a, b)

    def e_cmp(self, n, env, ctx):
        return self.cmp_values(n, self.ev(n.l, env, ctx), self.ev(n.r, env, ctx), env, ctx)

    def cmp_values(self, n, a, b, env, ctx):
        """The comparison n of its two sides' values."""
        v = getattr(n, '_keycmp', None)
        if v is not None:
            a, b = self.list_num(a, v), self.list_num(b, v)
            if n.op in ('==', '!=') and isinstance(a, Num) and isinstance(b, Num) and key_clash(a, b) is not None:
                return n.op == '!='     # two keys of one list, 1 PLN and 1 EUR (L §7.1; tally 2.3.2, ruling 58)
        if n.op in ('==', '!=') and (a is NONE) != (b is NONE):
            # `m[k] == none` of a refused movement is refused (L §3.1, §8.4; tally 2.3.1 R1, rulings 16 Q3)
            x = b if a is NONE else a
            src = getattr(x, 'src', None) if isinstance(x, Mv) else None
            if src is not None and getattr(src, 'err', None) is not None and \
                    getattr(src, 'exists', True) is not False:
                raise src.err
            # the existence test is `m[k] == none` with `none` written: a name compared with a row's link is no read of
            # the instance (L §5.19 l.1713; tally 2.3.1 P30, statement F (a))
            lit = getattr(n.l if a is NONE else n.r, 'k', None) == 'none'
            if lit and src is not None and getattr(src, 'decision', False) and ctx.walk is None and src.err is None:
                # a decision tuple's existence is its run's (its `when` read at its point): its refusal as it stands
                # (L §5.14, §8.4; tally 2.3.1 statement F (a), N4)
                run = self.mv_record(x, ctx)
                if run is not None and getattr(run, 'err', None) is not None:
                    raise run.err
            if lit and src is not None and isinstance(getattr(src, 'exists', None), Hole):
                # its existence a hole: the test is that hole (L §5.14; tally 2.3.1 statement F (a), N5)
                return Hole(src.exists.qs)
        if n.op not in ('==', '!=') and (a is NONE or b is NONE):
            # an ordering names the read that gave none (L §8.4's row; P48, N2)
            raise refuse('RUN-NONE', '%s is none here: ordering' % env_txt(n.l if a is NONE else n.r, env))
        return self.compare(n.op, a, b, n, ctx)

    def compare(self, op, a, b, n, ctx):
        eq = op in ('==', '!=')
        # none can only be tested (L §3.1)
        for x in (a, b):
            if x is NONE:
                if not eq:
                    raise refuse('RUN-NONE', 'a value is %s here: an ordering' % x.name)
                same = (a is b)
                other = b if x is a else a
                t = (n.r if x is a else n.l)._t if getattr(n, 'op', None) in ('==', '!=') else None
                if isinstance(other, OutKey) or t is not None and t.k == 'key':
                    # past the index's end there is no key: `nx + 1 == none` isn't false (L §4.2; tally 2.3.2, R4)
                    self.as_type(other, t, 'a key')
                if isinstance(other, Hole):
                    return Hole(other.qs)
                return same if op == '==' else not same
        if isinstance(a, Hole) or isinstance(b, Hole):
            return merge(a, b)
        if a is NEVER or b is NEVER:
            if eq:
                return (a is b) == (op == '==')
            if a is NEVER and b is NEVER:
                return op in ('<=', '>=')
            x = 1 if a is NEVER else -1
            return {'<': x < 0, '<=': x < 0, '>': x > 0, '>=': x > 0}[op]
        if isinstance(a, Iv) or isinstance(b, Iv):
            return self.iv_compare(op, a, b, n)
        if isinstance(a, MonthDay) and isinstance(b, MonthDay):
            # L §3.1 monthday (GD-2): == and != only (an order is refused at load, L §8.4)
            if not eq:
                raise refuse('RUN-DOMAIN', 'an order on month-days')
            return (a == b) == (op == '==')
        if eq and ((isinstance(a, Thing) and isinstance(b, Thing)) or (isinstance(a, Key) and isinstance(b, Key)) or
                   (isinstance(a, Mv) and isinstance(b, Mv))):
            # things and keys compare by == and != whatever their order (L §5.7, §5.6); a movement is a thing of its
            # kind (L §1, §5.14: "A movement ... is a thing of its kind"), one by its stable id (L §2.5) (MC-X-F9)
            return (a.key() == b.key()) == (op == '==')
        if eq and isinstance(a, Tup) and isinstance(b, Tup):
            # a returned tuple is its keys: equal where every key is (L §5.11's aggregate paragraph; tally 2.3.1 S6)
            return (a.key() == b.key()) == (op == '==')
        c = self.cmp3(a, b, n)
        return {'==': c == 0, '!=': c != 0, '<': c < 0, '<=': c <= 0, '>': c > 0, '>=': c >= 0}[op]

    def decides_on(self, *vs):
        """Marks what is decided on an ≈ value (L §7.3): a query with a course that did isn't `exact` (L §5.16)."""
        if any(isinstance(v, Num) and v.enc is not None for v in vs) and self.stack:
            self.reg(('approx',))

    def cmp3(self, a, b, n):
        """-1, 0 or 1: numbers by value (one unit), dates, periods, keys in index order, bools (false < true), text
        and codes by equality; things and an open index's keys only by equality (L §5.7, §5.6)."""
        if isinstance(a, Num) and isinstance(b, Num):
            self.decides_on(a, b)
            if a.rate and b.rate and a.u != b.u:
                raise refuse('LOAD-UNIT', 'rates of different periods compared')
            f = U.conv(b.u, a.u) if a.u != b.u else Fraction(1)
            if f is None:
                if not a.u or not b.u:
                    f = Fraction(1)
                else:
                    kc = key_clash(a, b)
                    if kc is not None:
                        raise kc
                    raise refuse('LOAD-UNIT', '%s and %s have different units' % (fmt(a), fmt(b)))
            x, y = a.q, b.q * f
            return (x > y) - (x < y)
        if isinstance(a, bool) and isinstance(b, bool):
            return (a > b) - (a < b)
        if isinstance(a, datetime.date) and isinstance(b, datetime.date):
            return (a > b) - (a < b)
        if (a is NEVER or isinstance(a, datetime.date)) and (b is NEVER or isinstance(b, datetime.date)):
            # never is later than every date, in `min`, `max`, `argmin` and `argmax` too (L §3.1; tally 2.3.1 S9)
            return (a is NEVER) - (b is NEVER)
        if isinstance(a, Period) and isinstance(b, Period):
            if a == b:
                return 0
            return (a.start > b.start) - (a.start < b.start) or (a.end > b.end) - (a.end < b.end)
        if isinstance(a, Key) and isinstance(b, Key):
            if a.key() == b.key():
                return 0
            nl = getattr(n, 'l', None)
            ixid = nl._t.ix if nl is not None and nl._t.k == 'key' else a.index
            if ixid in self.m.indexes and self.m.indexes[ixid].form == 'open':
                # L §5.6: an open index has no order a rule can read; L §8.4: refused at the key (RUN-DOMAIN)
                raise refuse('RUN-DOMAIN', 'an order on keys of the open index %s has no meaning' % ixid)
            if ixid in self.m.indexes:
                ix = self.m.indexes[ixid]
                pa, pb = ix.pos(a), ix.pos(b)
            elif ixid in self.m.axes:
                ax = self.m.axes[ixid]
                pa, pb = ax.options.index(a.name), ax.options.index(b.name)
            else:
                return 0 if a.name == b.name else 1
            return (pa > pb) - (pa < pb)
        if isinstance(a, Thing) and isinstance(b, Thing):
            if a.name == b.name:
                return 0
            # L §5.7 Things have no order a rule can read; L §8.4: refused at the key (RUN-DOMAIN)
            raise refuse('RUN-DOMAIN', 'an order on things (%s, %s) has no meaning' % (a.name, b.name))
        if isinstance(a, Mv) and isinstance(b, Mv):
            if a.id == b.id:
                return 0
            # a movement is a thing (L §5.14), and things have no order a rule can read (L §5.7; L §8.4: RUN-DOMAIN)
            raise refuse('RUN-DOMAIN', 'an order on movements (%s, %s) has no meaning' % (a.id, b.id))
        if isinstance(a, Text) and isinstance(b, Text):
            return 0 if a.s == b.s else 1
        if isinstance(a, Code) and isinstance(b, Code):
            return 0 if a.key() == b.key() else 1
        if isinstance(a, OutKey) or isinstance(b, OutKey):
            o = a if isinstance(a, OutKey) else b
            raise refuse('RUN-KEY', '%s is outside %s' % (o.text, o.index))
        if isinstance(a, Rec) or isinstance(b, Rec):
            # L §3.1 (round 12): "Two records are never compared" (L §8.4: RUN-DOMAIN at run)
            raise refuse('RUN-DOMAIN', 'a comparison of two records has no meaning (compare their fields)')
        # a key-list binding's key prints by its name, never as an object (tally 2.3, the lead's P9)
        raise refuse('LOAD-UNIT', '%s and %s compared' % tuple(x.text if isinstance(x, ListKey) else fmt(x)
                                                               for x in (a, b)))

    def iv_compare(self, op, a, b, n):
        """A comparison on a window is decided when the whole interval lies on one side;
        a value compared with itself is decided (L §4.4)."""
        if isinstance(a, Iv) and isinstance(b, Iv) and a.name is not None and a.name == b.name:
            # a window taken with its own name: one unknown day (tally 2.1.7 R3: only a copy is the same unknown)
            return {'==': True, '!=': False, '<': False, '<=': True, '>': False, '>=': True}[op]
        a, b = one_day(a), one_day(b)
        if not isinstance(a, Iv) and not isinstance(b, Iv):
            # a window of one day is that day (tally 2.1.7 R3, F3)
            c = self.cmp3(a, b, None)
            return {'==': c == 0, '!=': c != 0, '<': c < 0, '<=': c <= 0, '>': c > 0, '>=': c >= 0}[op]
        alo, ahi = (a.lo, a.hi) if isinstance(a, Iv) else (a, a)
        blo, bhi = (b.lo, b.hi) if isinstance(b, Iv) else (b, b)
        # outcomes at the extremes
        res = set()
        if op in ('<', '<='):
            strict = op == '<'
            if (self.cmp3(ahi, blo, None) < 0) or (not strict and self.cmp3(ahi, blo, None) <= 0):
                return True
            if (self.cmp3(alo, bhi, None) >= 0) if strict else (self.cmp3(alo, bhi, None) > 0):
                return False
        elif op in ('>', '>='):
            strict = op == '>'
            if (self.cmp3(alo, bhi, None) > 0) or (not strict and self.cmp3(alo, bhi, None) >= 0):
                return True
            if (self.cmp3(ahi, blo, None) <= 0) if strict else (self.cmp3(ahi, blo, None) < 0):
                return False
        else:
            disjoint = self.cmp3(ahi, blo, None) < 0 or self.cmp3(bhi, alo, None) < 0
            if disjoint:
                return op == '!='
        use = _ntxt(n) if n else 'a comparison'
        if isinstance(a, Iv) and isinstance(b, Iv):
            # a hole carries the questions of every operand it evaluated: both days (L §4.4, §8.1; tally 2.3.1 Q1.15)
            return merge(imprecise_hole(a, use), imprecise_hole(b, use))
        return imprecise_hole(a if isinstance(a, Iv) else b, use)

    def e_in(self, n, env, ctx):
        r = n.r
        eqs = getattr(n, '_eqs', None)
        if eqs is None and getattr(r, '_t', None) is not None and r._t.k in ('dates', 'list'):
            return self.in_dates(n, env, ctx)
        x = self.ev(n.l, env, ctx)
        if eqs is not None:
            if not isinstance(x, Hole):
                self.no_none(x, 'a membership test', n.l, env)
            return in_list(lambda c: self.cmp_values(c, x, self.ev(c.r, env, ctx), env, ctx), eqs)
        if isinstance(x, Hole):
            return Hole(x.qs)
        self.no_none(x, 'a membership test', n.l, env)
        if getattr(r, '_r', None) and r._r[0] == 'kind':
            kind = r._r[1]
            if isinstance(x, Mv):
                return self.mv_kind_in(x, kind, ctx)
            if not isinstance(x, Thing):
                raise refuse('LOAD-UNIT', 'membership of %s in a kind' % fmt(x))
            t = self.m.things.get(x.name)
            if t is None:
                return False
            if n.on is not None:
                d = self.ev(n.on, env, ctx)
                if isinstance(d, Hole):
                    return Hole(d.qs)
                d = self.date_of(d, 'the day of a membership test')
                return self.m.alive_on(t, kind, d, ctx.cut)
            base = t.base
            chain = [base] + self.m.kinds[base].ancestors(self.m)
            if kind in chain:
                return True
            sub = self.m.kinds[kind].subtree(self.m)
            if any(e.kind in sub for e in t.entries):
                # "x in K tests membership of a kind whose memberships aren't dated"; a dated one needs `on d`
                # (L §5.7) (L §8.4 What isn't defined is refused)
                raise refuse('RUN-DOMAIN', '%s in %s with no on: a membership with a lifespan tested without a day'
                             % (x.name, kind))
            return False
        raise refuse('LOAD-UNIT', 'membership in %s' % fmt(self.ev(r, env, ctx)))

    def in_dates(self, n, env, ctx):
        """`d in s`, s a `dates`: `any` over the days of s (L §5.11 Logic; tally 2.3.2, ruling 30), so s is read first,
        and over no days it is false."""
        coll = self.ev(n.r, env, ctx)
        if isinstance(coll, Hole):
            return Hole(coll.qs)
        self.no_none(coll, 'a membership test', n.r, env)
        if not coll.items:
            return False
        x = self.ev(n.l, env, ctx)
        if not isinstance(x, Hole):
            self.no_none(x, 'a membership test', n.l, env)
        return in_list(lambda y: self.compare('==', x, y, n, ctx), coll.items)

    def date_of(self, v, what):
        if v is END:
            # L §7.6 item 1 (tally 2.1.6, issue #89): the end of time is no day, so where a day is read it is refused
            raise past_days()
        if isinstance(v, datetime.date):
            return v
        if isinstance(v, Iv):
            if isinstance(v.lo, datetime.date) and v.lo == v.hi:
                # a window of one day is that day (L §4.4; tally 2.3, the review of G3, N6)
                return v.lo
            raise self.imprecise(v, what)
        if v is NONE:
            raise refuse('RUN-NONE', 'a value is none here: %s' % what)
        if v is NEVER:
            raise refuse('RUN-NONE', 'never in %s' % what)
        if isinstance(v, Period) and v.kind == 'day':
            return v.start
        raise refuse('LOAD-UNIT', '%s is %s, not a date' % (what, fmt(v)))

    def pin_lines(self, ctx, ctx2):
        """What a set of pins changed, as text: each pin with its value (E §10 an as if)."""
        out = []
        old = set(q.key() for q in ctx.pins)
        for q in ctx2.pins:
            if q.key() not in old:
                out.append(getattr(q, 'text', None) or repr(q.key()))
        if ctx2.law != ctx.law:
            out.append('law %s' % ctx2.law)
        if ctx2.cut != ctx.cut:
            out.append('known %s' % ctx2.cut)
        for it, d in ctx2.wording:
            if (it, d) not in ctx.wording:
                out.append('wording %s for %s' % (d, it))
        for ax, o in ctx2.axes:
            if (ax, o) not in ctx.axes:
                out.append('%s = %s' % (ax, o))
        if ctx2.world != ctx.world:
            out.append('scenario %s' % (ctx2.world or self.m.header.id))
        return out

    def eval_in(self, e, env, ctx, ctx2):
        """e evaluated in ctx2, the world switched when ctx2 names another (L §6.4)."""
        if ctx2.world != ctx.world:
            old = set_world(self.world_chain(ctx2.world))
            try:
                return self.ev(e, env, ctx2)
            finally:
                set_world(old)
        return self.ev(e, env, ctx2)

    def met_in(self, env, bound, ctx, e=None, first=None):
        """The movements of env (with e, those it names) as the world of ctx holds them, found by their ids (ask.met_in);
        first runs before any is looked for."""
        def world(c):
            return c.pins, c.cut, c.axes, c.wording, c.world
        from .moves import Inst, ObsMv
        mvs = [k for k, v in env.items() if isinstance(v, Mv) and isinstance(v.src, (Inst, ObsMv)) and (
            e is None or names_var(e, (k,)))]
        if not mvs or bound is not None and world(bound) == world(ctx):
            return env
        env = dict(env)
        if first is not None:
            first()
        old = set_world(self.world_chain(ctx.world))
        trace, depth = (self.trace_stack, self.tracing), len(self.stack)
        self.trace_stack, self.tracing = [], False
        try:
            for k in mvs:
                self.stack.append(Coll())
                try:
                    env[k] = Mv(env[k].id, self.mv_by_id(env[k].id, ctx))
                except (TallyError, HoleSignal, NeedsAxis):
                    env[k] = Mv(env[k].id)
                finally:
                    del self.stack[depth:]
        finally:
            self.trace_stack, self.tracing = trace
            set_world(old)
        return env

    def asif_traced(self, n, env, ctx):
        """explain of an as if (E §10): the pins with their values (a pin given by an expression with its derivation
        outside the as if), and the derivation inside them beside the one outside."""
        fields_of(n.e, getattr(n, '_fieldof', None))
        tn = TraceNode('asif', 'as if {...}')
        self.trace_stack[-1].children.append(('node', tn))
        pn = TraceNode('group', 'the pins, evaluated outside the as if')
        tn.children.append(('node', pn))
        self.trace_stack.append(pn)
        try:
            ctx2 = self.apply_pins(n.pins, env, ctx)
        except HoleSignal as h:
            return h.hole
        finally:
            self.trace_stack.pop()
        for line in self.pin_lines(ctx, ctx2):
            pn.children.append(('node', TraceNode('group', 'pin ' + line)))
        inside = TraceNode('group', 'inside the as if')
        tn.children.append(('node', inside))
        self.trace_stack.append(inside)
        try:
            v = self.eval_in(n.e, self.met_in(env, ctx, ctx2, n.e), ctx, ctx2)
        finally:
            self.trace_stack.pop()
        inside.label = 'inside the as if: %s' % _tfmt(v, getattr(n.e, '_t', None))
        outside = TraceNode('group', 'outside the as if')
        tn.children.append(('node', outside))
        self.trace_stack.append(outside)
        self.stack.append(Coll())   # the outside derivation adds nothing to the result's register
        # nor to the ask pins its reads took (L §8.2 One read set; T's SR-C1, P42: explain lists what the result read)
        record, self.pin_record = self.pin_record, False
        try:
            try:
                vo = self.ev(n.e, env, ctx)
            except HoleSignal as h:
                vo = h.hole
            except TallyError as e:
                if load_now(e):
                    raise
                vo = e
        finally:
            self.pin_record = record
            self.stack.pop()
            self.trace_stack.pop()
        outside.label = 'outside the as if: %s' % _tfmt(vo, getattr(n.e, '_t', None))
        return v

    def e_asif(self, n, env, ctx):
        """e as if {pins}: the pins' values are evaluated first, without that as if (L §5.11)."""
        if self.tracing and self.trace_stack:
            return self.asif_traced(n, env, ctx)
        asked = getattr(n, '_fieldof', None)
        try:
            ctx2 = self.apply_pins(n.pins, env, ctx, foreign_ok=True)
        except HoleSignal as h:
            return h.hole
        fields_of(n.e, asked)
        if ctx2.world != ctx.world:
            # x as if {scenario s} is x in s (L §6.4)
            chain = self.world_chain(ctx2.world, foreign_ok=True)
            if chain is None:
                # s sits on another stack of scenarios: the as if is evaluated in the reality that holds it (L §5.18
                # "an ask is checked and answered only in the worlds its line is evaluated in (... each as if
                # {scenario s} in it)"; cli.run_worlds)
                return self.cross(self, n, env, ctx)
            old = set_world(chain)
            try:
                return self.ev(n.e, self.met_in(env, ctx, ctx2, n.e), ctx2)
            finally:
                set_world(old)
        return self.ev(n.e, self.met_in(env, ctx, ctx2, n.e), ctx2)

    def world_chain(self, w, foreign_ok=False):
        """The scenarios seen in world w: w and the scenarios it stacks on (L §6.4); None for a world of another stack
        an ask's as if reaches (foreign_ok, with a cross evaluator)."""
        over = getattr(self.m, 'scenario_over', {})
        out = []
        while w is not None:
            if w not in over:
                if foreign_ok and getattr(self, 'cross', None) is not None and w in getattr(self.m, 'all_worlds', ()):
                    return None
                raise NotYet('the world %s from a reality that doesn\'t load it (an as if {scenario} reached from '
                             'another stack)' % w)
            out.append(w)
            w = over[w]
        return out

    def apply_pins(self, pins, env, ctx, ask=False, foreign_ok=False):
        """The context inside pins (L §5.11).  "A pin whose key is a hole, a law, known or wording pin whose date is a
        hole ... make the value inside the as if, or the ask line, a hole carrying their questions, and nothing inside
        is evaluated": HoleSignal with their holes."""
        holes = []
        old = getattr(self, '_foreign_ok', False)
        self._foreign_ok = foreign_ok
        try:
            out = self.apply_pins_(pins, env, ctx, ask, holes)
        finally:
            self._foreign_ok = old
        if holes:
            raise HoleSignal(merge(*holes))
        return out

    def apply_pins_(self, pins, env, ctx, ask, holes):
        pinsv = list(ctx.pins)
        # this set's scope: inside every pin already in force (L §4.6 step 2, tally 2.1.7 R4)
        layer = 1 + max((q.layer for q in pinsv), default=0)
        law = ctx.law
        cut = ctx.cut
        axes = dict(ctx.axes)
        wording = list(ctx.wording)
        world = ctx.world
        for p in pins:
            if p.kind == 'scenario':
                world = None if p.id == self.m.header.id else p.id
                self.world_chain(world, foreign_ok=getattr(self, '_foreign_ok', False))
                self.reg(('world', p.id))
                continue
            if p.kind in ('law', 'known', 'wording'):
                # L §8.2 pinned: "A pin given by an expression prints its value, pinned: <pin> = v, and with it the
                # register of what the expression read" (a literal pin prints as written)
                c = Coll()
                self.stack.append(c)
                try:
                    v = self.ev(p.value, env, ctx)
                finally:
                    self.stack.pop()
                if isinstance(v, Hole):
                    holes.append(v)
                    continue
                d = self.date_of(v, 'the %s pin' % p.kind)
                expr = p.value.k not in ('date', 'month', 'quarter', 'year', 'num')
                if expr:
                    self.cur.merge(c)
                if p.kind == 'law':
                    law = d
                elif p.kind == 'known':
                    after_on(self.m, d)
                    cut = d
                else:
                    for i in p.ids:
                        item = self.qualify_id(i)
                        wording.append((item, d))
                if p.kind == 'wording':
                    written = 'wording %s for [%s]' % (_ntxt(p.value) if expr else d, ', '.join(p.ids))
                else:
                    written = '%s %s' % (p.kind, _ntxt(p.value) if expr else d)
                self.reg(('pinned', ('%s = %s' % (written, d)) if expr else written))
            elif getattr(p, 'pkind', None) == 'axis':
                axes[p.axis] = p.option
                self.reg(('pinned', '%s = %s' % (p.axis, p.option)))
            elif getattr(p, 'pkind', None) == 'sample':
                try:
                    pinsv = self.sample_pin(p, env, ctx, pinsv, layer)
                except HoleSignal as h:
                    holes.append(h.hole)
            else:
                info = p.info
                keys = []
                ktexts = []
                keyhole = False
                benv = {}
                for kn, conv, b in zip(p.target.keys or [], p.keyconv, info.binds):
                    if conv is None:
                        keys.append(None)
                        ktexts.append('*')
                        continue
                    if conv[0] == 'lit':
                        k = conv[1]
                    elif conv[0] == 'axis':
                        k = Key(conv[1], self.axis_option(conv[1], ctx))
                    else:
                        kv = self.ev(kn, env, ctx)
                        if isinstance(kv, Hole):
                            holes.append(kv)
                            keyhole = True
                            break
                        k = self.pin_to_key(kv, conv, b.dom, kn)
                        if k is NO_CELL:
                            keyhole = True
                            break
                    k = benv[b.var] = self.pin_key(k, b, benv, ctx, kn)
                    keys.append(_kv(k))
                    # a stepped range's key by its type: `fac[2 %]` (L §2.4)
                    ktexts.append(fmt_typed(k, getattr(b.node, '_range_type', None)) if b.dom[0] == 'range' and
                                  isinstance(k, Num) else key_text(k))
                if keyhole:
                    continue
                c = Coll()
                self.stack.append(c)
                try:
                    # a literal pin is a row of its target, read at load (L §5.11 A pin is a row, check.pin_row)
                    v = p._rowval if getattr(p, '_rowval', None) is not None else self.as_type(
                        self.ev(p.value, env, ctx), p.ty, info.id)
                except TallyError as e:
                    # a refusal is pinned, as a hole is, and refuses what reads it (L §5.11; tally 2.3.2, R4)
                    if isinstance(e, LoadError) or load_now(e):
                        raise
                    v = e
                finally:
                    self.stack.pop()
                text = '%s%s%s' % (info.id, ('[%s]' % ', '.join(ktexts)) if ktexts else '',
                                   ''.join('.' + f for f in p.fields))
                if p.value.k not in ('num', 'neg', 'date', 'month', 'str', 'bool', 'key', 'name') or (
                        p.value.k == 'name' and p.value._r[0] == 'read'):
                    self.cur.merge(c)
                text = '%s = %s' % (text, v.code if isinstance(v, TallyError) else fmt_typed(v, p.ty))
                if getattr(p, '_pertuple', None) and not ask:
                    # L §8.2 (round 11b): a pin formed per binding tuple prints once, as written, with its binding
                    # (`pinned: gross = g for g in gross_lo .. gross_hi step minor(DUK)`), never one line per tuple. A
                    # line's own with pin has one value on it: each tuple is a line of its own (tally 2.3.2, R6)
                    text = '%s for %s' % (p._src, ', '.join(b._src for b in p._pertuple))
                pv = PinVal('set', info.id, tuple(keys) if p.target.keys is not None else None, tuple(p.fields), v,
                            text, layer)
                same = [q for q in pinsv if q.key()[:4] == pv.key()[:4] and q.layer == layer]
                if same:
                    # two pins of this set on one cell, their keys given by the run (load refuses the ones it sees,
                    # check.pin_ties): the cell is refused where it is read (tally 2.1.7 R4, L §4.6 step 4)
                    pv = PinVal('conflict', info.id, pv.keys, pv.fields, (same[0].text, text), text, layer)
                pinsv = [q for q in pinsv if q.key()[:4] != pv.key()[:4] or q.layer != layer]
                pinsv.append(pv)
                if ask and not isinstance(v, TallyError):
                    # an ask's with pins are listed with its lines (L §5.18, §8.2), but not where every read of the
                    # cell an ask's reads met took an inner or narrower claim (R7, R4; ask.print_line, pin_value)
                    self.reg(('pinned', text))
                    self.ask_pin_cells[text] = text.split(' = ')[0]
        return ctx.but(law=law, cut=cut, pins=tuple(sorted(pinsv, key=lambda q: repr(q.key()))),
                       axes=tuple(sorted(axes.items())), wording=tuple(wording), world=world)

    def qualify_id(self, i):
        if '.' in i:
            return i
        hit = self.m.lookup(i)
        if hit is not None and hit[1] is not None and hasattr(hit[1], 'id'):
            return hit[1].id
        return i

    # -- aggregates (L §5.11) ---------------------------------------------------------------
    def bind_day(self, b, node, env, ctx, span=False):
        """The day (or span) of a binding `on d` / `over s` over a kind. A day that is a hole binds nothing where no
        thing of the kind, known at the cut, could be alive on one of its possible days (L §5.7 Bindings, round 8: "a
        binding over `adjustments` before any adjustment exists"); a hole is unconstrained, so that is where the kind
        has no member at the cut. Returns EMPTY_BIND then."""
        try:
            v = self.span_value(node, env, ctx) if span else self.ev(node, env, ctx)
        except Unspecified as e:
            if not getattr(e, 'hole_like', False):
                raise
            if not self.kind_has_member(b, ctx, env):
                return EMPTY_BIND
            raise
        if isinstance(v, Hole) and not self.kind_has_member(b, ctx, env):
            return EMPTY_BIND
        return v

    def kind_has_member(self, b, ctx, env=None):
        """Whether any thing or movement of the binding's kind, known at the cut, could be in it on some day: one its
        `where` doesn't rule out (a member whose `where` is false is outside the binding whatever its day, so the
        domain is then decided without the day, L §8.1 "It stops propagating")."""
        m = self.m
        dom = b._dom
        if dom[0] in ('event', 'obs'):
            xs = [x for x in self.movements_of(dom, ctx, getattr(b, '_owner', None)) if member_moves(m, b, x)]
            for x in xs:
                e = self.s1_refusal(getattr(x, 'id', None), ctx)
                if e is not None:
                    # a movement the binding could meet on the day is refused (S1), and a refusal outranks the day's
                    # hole (L §8; tally 2.1.8 R11, #180; P50, group 4's fix review G2)
                    raise e
            cands = [x.mv() for x in xs]
        elif dom[0] == 'kind':
            cands = [Thing(t.name) for t in m.things.values() if m.thing_seen(t, ctx.cut) and m.thing_in(t.name, dom[1])
                     and member_owns(m, b, t)]
        else:
            return True
        if b.where is None or env is None:
            return bool(cands)
        for v in cands:
            e2 = dict(env)
            e2[b.var] = v
            self.push()
            try:
                # a where that refuses is read on the hole day too, so its refusal reaches the binding and outranks
                # the day's hole (L §8 R1 and Refusals outrank holes; tally 2.1.8 R11, #180)
                w = self.ev(b.where, e2, ctx)
            finally:
                self.stack.pop()
            if w is not False:
                return True
        return False

    def bind_values(self, b, env, ctx):
        """The values a binding ranges over, in binding order, and whether its span reaches
        past the cut."""
        m = self.m
        dom = b._dom
        past = False
        if dom[0] == 'index':
            ix = m.indexes[dom[1]]
            vals = [self.keyval(k) for k in ix.keys_at(ctx.cut)]
        elif dom[0] in ('event', 'obs'):
            res = self.movement_members(b, env, ctx)
            if isinstance(res, Hole):
                return None, res, False
            holes = [st for v, st in res if isinstance(st, Hole)]
            if holes:
                # L §5.14 "A movement whose day is a hole makes every flows and binding over a span it might fall in
                # a hole"; L §5.11 "A key whose where is a hole is an unknown member". Readers that keep each
                # member's status go through bind_each; here, with none kept, the unknown member leaves the
                # binding's values a hole (writer 5's T-59).
                return None, merge(*holes), False
            vals = [v for v, st in res]
        elif dom[0] == 'kind':
            kind = dom[1]
            things = [t for t in m.things.values() if m.thing_seen(t, ctx.cut) and member_owns(m, b, t)]
            unknown = {}

            def alive(t, test):
                # L §5.11: a thing whose life the text leaves open is an unknown member, a key whose where is a hole
                try:
                    return test(t)
                except Undecided as w:
                    unknown[t.name] = w.hole()
                    return True
            if b.on is not None:
                d = self.bind_day(b, b.on, env, ctx)
                if d is EMPTY_BIND:
                    return [], None, False
                if isinstance(d, Hole):
                    return None, d, False
                d = self.date_of(d, 'the day of a binding')
                ow = getattr(b, '_owner', None)
                sel = [t for t in things if alive(t, lambda t: m.alive_on(t, kind, d, ctx.cut, ow))]
                past = d > ctx.cut
            else:
                sp = self.bind_day(b, b.over, env, ctx, span=True)
                if sp is EMPTY_BIND:
                    return [], None, False
                if isinstance(sp, Hole):
                    return None, sp, False
                ow = getattr(b, '_owner', None)
                sel = [t for t in things if alive(t, lambda t: m.alive_over(t, kind, sp, ctx.cut, ow))]
                past = sp.end is None or sp.end > next_day(ctx.cut)
            sel.sort(key=lambda t: self.safe_order_key(t, kind, ctx.cut))
            vals = [Thing(t.name) for t in sel]
            b._unknown = unknown
        elif dom[0] == 'list':
            fixed = b._var.fixed if b._var.fixed is not None and b._var.fixed[0] != 'list' else None
            vals = []
            for txt, kn in zip(dom[1], dom[2]):
                if fixed is not None:
                    vals.append(self.keyval(resolve_key_literal(m, kn, fixed, b.loc)))
                elif kn.k == 'num' and kn.isint and not kn.unit:
                    vals.append(Int(int(kn.v)))
                elif kn.k == 'date':
                    vals.append(kn.v)
                elif kn.k == 'month':
                    vals.append(month_period(*kn.v))
                elif kn.k == 'quarter':
                    vals.append(quarter_period(*kn.v))
                else:
                    vals.append(ListKey(txt, kn))
        else:
            d = b.dom
            a = self.ev(d.a, env, ctx)
            z = self.ev(d.b, env, ctx)
            s = self.ev(d.step, env, ctx) if d.step is not None else None
            hs = [x for x in (a, z, s) if isinstance(x, Hole)]
            if hs:
                return None, merge(*hs), False
            vals = self.range_values(a, z, s, b, range_is_literal(d) and d)
        return vals, None, past

    def range_one_value(self, a, z, s):
        """A range's ends and step each need one value (L §4.4, Only a comparison decides an interval; tally 2.1.7
        R3, T's SR-9): an undecided interval there is HOLE-IMPRECISE; 2.1.7's first refcore stepped by it and
        crashed."""
        for v, what in ((a, 'a range end'), (z, 'a range end'), (s, 'a range step')):
            if isinstance(v, Iv):
                raise self.imprecise(v, what)

    def day_step(self, a, s, i):
        """A day range's i-th value, a + i·s (L §2.5), computed from a, so a month step from the 31st keeps the 31st
        where the month has it."""
        fake = type('N', (), {})()
        fake.op = '+'
        return self.date_arith(fake, a, Num(s.q * i, s.u, isint=s.isint))

    def range_has(self, k, a, z, s):
        """Whether k is one of a stepped range's values, a + i·s <= z for a whole i >= 0 (L §2.5), by arithmetic on
        the value (tally 2.1.7, B1; #134a, F19, G12): a number compared by value in a's unit, so 2 is the value 2.0; a
        day stepped from a only up to k, so a range near 9999-12-31 is never stepped past it."""
        self.range_one_value(a, z, s)
        if isinstance(a, datetime.date):
            if not isinstance(k, datetime.date):
                return False
            z = self.date_of(z, 'a range end')
            if k < a or k > z:
                return False
            if k == a:
                return True

            def at(i):
                # a + i·s, or None past 9999-12-31 (so past z too)
                try:
                    return self.day_step(a, s, i)
                except TallyError as e:
                    if e.code == 'RUN-LIMIT':
                        return None
                    raise
            first = at(1)
            if first is not None and first <= a:
                # L §8.4 RUN-DOMAIN `a stepped range whose step <s> is not positive` (tally 2.1.7 S7, X1)
                raise refuse('RUN-DOMAIN', 'a stepped range whose step %s is not positive' % fmt(s))
            # a positive step's values rise with i, so the first at or after k is found by bisection, not by stepping
            # from a (tally 2.1.7, T's SR-11: a count over 20 years of days stepped 26 million times, 0.8 s -> 329 s)
            lo, hi = 0, 1
            while True:
                v = at(hi)
                if v is None or v >= k:
                    break
                lo, hi = hi, hi * 2
            while hi - lo > 1:
                mid = (lo + hi) // 2
                v = at(mid)
                if v is None or v >= k:
                    hi = mid
                else:
                    lo = mid
            return at(hi) == k
        self.no_none(a, 'a range end')
        self.no_none(z, 'a range end')
        if not isinstance(k, Num) or isinstance(k, bool):
            return False
        if s is None:
            lo, hi = self.int_of(a), self.int_of(z)
            return k.q.denominator == 1 and not k.u and lo <= k.q <= hi
        if s.q <= 0:
            raise refuse('RUN-DOMAIN', 'a stepped range whose step %s is not positive' % fmt(s))
        f = U.conv(z.u, a.u) if a.u != z.u else Fraction(1)
        g = U.conv(s.u, a.u) if a.u != s.u else Fraction(1)
        h = U.conv(k.u, a.u) if a.u != k.u else Fraction(1)
        if f is None or g is None:
            raise refuse('LOAD-UNIT', 'a range of quantities in different units')
        if h is None:
            return False
        kq = k.q * h
        i = (kq - a.q) / (s.q * g)
        return i >= 0 and i.denominator == 1 and kq <= z.q * f

    def range_values(self, a, z, s, b, lit=None):
        """A stepped range's values, a + i·s <= z (L §2.5). L §7.6 item 2 (tally 2.1.6, issue #89): at most 1 000 000
        of them, LOAD-LIMIT where its ends and step are literals (lit, the range's node), which load sees, RUN-LIMIT
        otherwise; refcore 2.1.5 stopped past a million as its own guard (REFCORE-NOT-YET), and a range with no step
        had none."""
        def too_many():
            msg = '%s .. %s%s holds more than 1 000 000 keys' % range_txt(a, z, s)
            if lit:
                return LoadError('LOAD-LIMIT', msg, getattr(lit, 'loc', None))
            return Refusal('RUN-LIMIT', msg)
        self.range_one_value(a, z, s)
        self.decides_on(a, z, s)
        out = []
        if isinstance(a, datetime.date):
            z = self.date_of(z, 'a range end')
            cur, i = a, 0
            while cur <= z:
                out.append(cur)
                i += 1
                # L §7.6 item 1 (tally 2.1.7 B1, T's SR-2): a range's next key past 9999-12-31 is refused (RUN-LIMIT),
                # as every day computed outside Tally's is, before its keys are counted (item 2); 2.1.7's first
                # refcore stopped there and answered
                nxt = self.day_step(a, s, i)
                if nxt <= cur:
                    # L §8.4 RUN-DOMAIN `a stepped range whose step <s> is not positive` (tally 2.1.7 S7, X1)
                    raise refuse('RUN-DOMAIN', 'a stepped range whose step %s is not positive' % fmt(s))
                cur = nxt
                if len(out) > 1000000:
                    raise too_many()
            return out
        self.no_none(a, 'a range end')
        self.no_none(z, 'a range end')
        if s is None:
            lo, hi = self.int_of(a), self.int_of(z)
            if hi - lo + 1 > 1000000:
                raise too_many()
            return [Int(i) for i in range(lo, hi + 1)]
        if s.q <= 0:
            # "a step or a count that isn't positive" (L §8.4 What isn't defined is refused)
            raise refuse('RUN-DOMAIN', 'a stepped range whose step %s is not positive' % fmt(s))
        f = U.conv(z.u, a.u) if a.u != z.u else Fraction(1)
        g = U.conv(s.u, a.u) if a.u != s.u else Fraction(1)
        if f is None or g is None:
            raise refuse('LOAD-UNIT', 'a range of quantities in different units')
        cur = a.q
        stop = z.q * f
        step = s.q * g
        if cur <= stop and (stop - cur) // step + 1 > 1000000:
            raise too_many()
        n = 0
        while cur <= stop:
            out.append(range_num(cur, a, s))
            cur += step
            n += 1
            if n > 1000000:
                raise too_many()
        return out

    def span_value(self, sp, env, ctx):
        a = b = None
        if sp.a is not None:
            a = self.ev(sp.a, env, ctx)
            if isinstance(a, Hole):
                return a
            if getattr(sp.a, '_year', False) and isinstance(a, Num):
                # a key-list variable of four-digit keys where a period is expected is a year (L §2.1, §2.5)
                a = year_period(int(a.q))
        if sp.b is not None:
            b = self.ev(sp.b, env, ctx)
            if isinstance(b, Hole):
                return b
            if getattr(sp.b, '_year', False) and isinstance(b, Num):
                b = year_period(int(b.q))
        start = None if a is None else self.span_start(a)
        if not sp.dots:
            return Span(start, self.span_end(a))
        end = None if b is None else self.span_end(b)
        return Span(start, end)

    def span_start(self, v):
        if isinstance(v, datetime.date):
            return v
        if isinstance(v, Period):
            return v.start
        if isinstance(v, Iv):
            raise self.imprecise(v, 'a span end')
        raise refuse('LOAD-UNIT', 'a span end is %s' % fmt(v))

    def span_end(self, v):
        if isinstance(v, datetime.date):
            return next_day(v)
        if isinstance(v, Period):
            return v.end
        if isinstance(v, Iv):
            raise self.imprecise(v, 'a span end')
        raise refuse('LOAD-UNIT', 'a span end is %s' % fmt(v))

    def members(self, binds, env, ctx, i=0, status=None, possible=False, regs=None, reverse=False, defer=None,
                refused=False, gone=None):
        """Yield (env, status) over the binding tuples in binding order; status is True, or a
        Hole when a where is a hole (an unknown member). With possible, a binding whose day or span is a hole
        yields every member it could hold, each an unknown member carrying that hole (a fill side, L §5.12). With
        regs (a list), each tuple's members' registers are kept for it, not merged: (env, status, [Coll]) (an ask's
        for, one line per tuple, L §8.2). The tuples are yielded lazily, each where read when its tuple is reached
        (tally 2.1.7 R1: a value reads only what its definition reads); with reverse, from the last tuple (each
        binding's members from its last); with defer (a list), the wheres aren't read: each tuple carries the list of
        its wheres, (env, status, [Coll], [where]), for a reader that orders the tuples first (where_status), and
        gone(env, where) tells at its own bind that one leaves the tuple out, before the next domain (L §5.6). With
        refused, a member whose where or existence is refused is yielded with the status ('refused', the refusal),
        for `any` and `all`, which a deciding term decides whatever the others are (L §5.11; tally 2.3.1 R1)."""
        if i == len(binds):
            if defer is not None:
                yield env, (status if status is not None else True), regs, defer
            elif regs is not None:
                yield env, (status if status is not None else True), regs
            else:
                yield env, (status if status is not None else True)
            return
        b = binds[i]
        res = self.bind_each(b, env, ctx)
        pc = getattr(b, '_colls', None)
        b._colls = None
        if isinstance(res, Hole):
            cands = self.possible_members(b, ctx) if possible else None
            if cands is None:
                if defer is not None:
                    yield env, ('domainhole', res), regs, defer
                elif regs is not None:
                    yield env, ('domainhole', res), regs
                else:
                    yield env, ('domainhole', res)
                return
            res = [(v, res) for v in cands]
        for v, s0 in (list(res)[::-1] if reverse else res):
            e2 = dict(env)
            e2[b.var] = v
            if isinstance(s0, TallyError):
                if refused and isinstance(s0, Refusal):
                    yield e2, ('refused', s0)
                    continue
                raise s0
            st = status
            if isinstance(s0, Hole):
                st = s0 if st is None or st is True else merge(st, s0)
            d2 = defer
            if b.where is not None and defer is not None:
                if gone is not None and gone(e2, b.where):
                    continue
                d2 = defer + [b.where]
            elif b.where is not None:
                try:
                    w = self.ev(b.where, e2, ctx)
                    if w is NONE:
                        raise refuse('RUN-NONE', 'a where is none here')
                except Refusal as e:
                    if not refused:
                        raise
                    yield e2, ('refused', e)
                    continue
                if w is False:
                    continue
                if isinstance(w, Hole):
                    st = w if st is None or st is True else merge(st, w)
            if FOUND[0]:
                self.cur.found = (self.cur.found or frozenset()) | {(getattr(b, '_src', b.var), vkey(v))}
            r2 = regs
            if pc:
                mc = pc.get(v.id if isinstance(v, Mv) else getattr(v, 'name', None))
                if mc is not None:
                    if regs is not None:
                        r2 = regs + [mc]
                    else:
                        self.cur.merge(mc)
            for x in self.members(binds, e2, ctx, i + 1, st, possible, r2, reverse, d2, refused, gone):
                yield x

    def safe_order_key(self, t, kind, K):
        """A thing's place in binding order: the text order of its stable id (L §2.5)."""
        return self.m.kind_order_key(t, kind, K)

    def possible_members(self, b, ctx):
        """Every member a binding over a kind, an event kind or an observed input could hold whatever its day or span:
        the things of the kind known at the cut, or the timeline's movements of the kind; None for another domain."""
        m = self.m
        dom = b._dom
        if dom[0] == 'kind':
            things = [t for t in m.things.values() if m.thing_seen(t, ctx.cut) and m.thing_in(t.name, dom[1]) and
                      member_owns(m, b, t)]
            things.sort(key=lambda t: m.kind_order_key(t, dom[1], ctx.cut))
            return [Thing(t.name) for t in things]
        if dom[0] in ('event', 'obs'):
            out = [x for x in self.movements_of(dom, ctx, getattr(b, '_owner', None)) if member_moves(m, b, x)]
            for x in out:
                e = self.s1_refusal(getattr(x, 'id', None), ctx)
                if e is not None:
                    # a binding over movements rests on each (L §5.19 S1, P42): a count or sum is refused
                    raise e
            return [x.mv() for x in out]
        return None

    def sum_terms(self, n, terms):
        rest = terms
        if n._t.k == 'rate' and terms:
            acc, rest = terms[0][1], terms[1:]      # no 0 of a rate stands without a period
        else:
            acc = self.zero_of(n._t)
        for e2, t in rest:
            acc = arith('+', acc, t, n._t, n._t, n.term._t)
        return acc

    def zero_of(self, t):
        if t.k == 'dyn':
            # 0 of a unit known only at run: it takes its unit from the terms, or its target's (L §7.1 bare 0)
            return Int(0)
        if t.k == 'money':
            return Money(0, t.cur)
        if t.k in ('int', 'flex', 'key'):
            return Int(0)
        if t.k == 'rate':
            # 0 in the term's type (L §5.11): a rate's period is in its value, and there is none (L §8.4 What isn't defined is refused)
            raise refuse('RUN-DOMAIN', 'the sum of rates over no keys (a rate carries its period)')
        m = self.m
        if any(b in m.kinds and m.kinds[b].spec == 'unit' for b, e in (t.u or ())):
            # L §3.2 A key that load can't see: "A 0 with no key (a bare 0, a sum over no keys, ...) takes the key of
            # what it meets" (fault F1)
            return Int(0)
        return Num(0, t.u or ())

    def refused_turn(self, mem, terms, ctx, zero=False):
        """An aggregate's members, a refused one at its turn (L §8.4: its bindings in binding order; tally 2.3.2): it
        refuses the aggregate unless a term before it does, whose refusal the reader then meets as it goes. What is read
        to see that is no part of the answer (ruling 43). With zero (a sum), a refused member whose term is known 0 adds
        0 (rulings 17 A; G1's fix review: f02 sr, sr0), and its reads are the sum's. Returns (the members, those zeros)."""
        kept, zeros = [], []
        if not any(isinstance(st, tuple) and st[0] == 'refused' for e2, st in mem):
            return mem, zeros
        for e2, st in mem:
            bad = st[1] if isinstance(st, tuple) and st[0] == 'refused' else None
            if bad is not None and not zero:
                raise bad
            c0 = self.push()
            saved_tr = (self.trace_stack, self.tracing)
            self.trace_stack, self.tracing = [], False
            t = None
            try:
                for x in terms:
                    t = self.ev(x, e2, ctx)
                    if t is NONE:
                        break
            except Refusal:
                t = NONE
            finally:
                self.stack.pop()
                self.trace_stack, self.tracing = saved_tr
            if bad is None:
                kept.append((e2, st))
                if t is NONE and not isinstance(st, Hole):
                    return kept, zeros
            elif t is None or t is NONE or not _known_zero(t):
                raise bad
            else:
                self.cur.merge(c0)
                if t.enc is not None:
                    zeros.append((e2, t))   # a term ≈ 0 decides its key on its number, and brings its interval (L §7.3)
        return kept, zeros

    def e_agg(self, n, env, ctx):
        fn = n.fn
        if fn in ('first', 'last'):
            return self.agg_first(n, env, ctx)
        # a refused member keeps its turn: the first refusal in binding order is the aggregate's (L §8.4; tally 2.3.2)
        mem = list(self.members(n.binds, env, ctx, refused=fn in ('any', 'all', 'sum') or n.term is not None))
        if fn in ('any', 'all'):
            # each tuple one member, its status the first of its domain, `where` and term not plainly known: a domain
            # hole is a hole member, and a deciding member still decides (rulings 17 A; G1's fix review N6)
            return self.agg_anyall(n, mem, ctx)
        for e2, st in mem:
            if isinstance(st, tuple) and st[0] == 'domainhole':
                return st[1]
        mem, zeros = self.refused_turn(mem, [n.term] if n.term is not None else [], ctx, fn == 'sum')
        if fn == 'count' and n.term is None:
            holes = [st for e2, st in mem if isinstance(st, Hole)]
            if holes:
                return merge(*holes)
            return Int(len(mem))
        if fn in ('any', 'all'):
            return self.agg_anyall(n, mem, ctx)
        terms = zeros
        holes = []
        picked = True       # every member picked by a known where (L §5.18; tally 2.1.8 R15)
        snap = self.trace_snap() if fn in ('min', 'max', 'argmin', 'argmax') and n.term is not None else None
        for e2, st in mem:
            if n.term is None:
                t = self.bare_key(n, e2)
            else:
                try:
                    t = self.ev(n.term, e2, ctx)
                except Refusal:
                    if not isinstance(st, Hole):
                        raise
                    # a member's status is the first of its where and its term not plainly known (L §5.11): the hole
                    picked = False
                    holes.append(st)
                    continue
            if isinstance(st, Hole):
                if fn == 'sum' and isinstance(t, Num) and t.q == 0:
                    if t.enc is not None:
                        terms.append((e2, t))
                    continue
                picked = False
                holes.append(Hole(st.qs))
                if isinstance(t, Hole):
                    holes.append(t)
                continue
            if isinstance(t, Hole):
                holes.append(t)
                continue
            if fn == 'sum' and isinstance(t, Iv):
                holes.append(self.window_term(t, fn))
                continue
            if t is NONE:
                raise refuse('RUN-NONE', '%s is none here: %s' % (env_txt(n.term, e2), fn))
            terms.append((e2, t))
        if fn == 'count':
            if holes:
                return merge(*holes)
            return Int(sum(1 for e2, t in terms if t is True))
        if fn == 'sum' and holes and ctx.partial:
            # L §5.18 (tally 2.1.8 R15): a sum is linear in its terms; a member's where that is a hole makes the plain
            # hole
            acc = self.sum_terms(n, terms)
            lin = (acc, ())
            ok = picked
            for h in holes:
                lh = lin_of(h)
                if lh is None:
                    ok = False
                else:
                    lin = lin_add(lin, lh)
            qs = set().union(*[h.qs for h in holes])
            return Hole(qs, lin if ok else False)
        if fn == 'sum':
            if holes and not all(hasattr(h, 'limits') for h in holes):
                return merge(*holes)
            acc = self.sum_terms(n, terms)
            if holes:
                like = holes[0].like
                acc = Num(acc.q, like.u, money=like.money) if not acc.u else acc
                for h in holes:
                    if isinstance(acc, (Num, Hole)):
                        acc = in_range('+', acc, h) or merge(*holes)
                return acc
            if n._t.k == 'money' and not acc.money:
                acc = Money(acc.q, n._t.cur)
            return acc
        if holes:
            return merge(*holes)
        if not terms:
            raise refuse('RUN-EMPTY', '%s over no keys' % fn)
        if fn in ('min', 'max'):
            res = self.agg_minmax(fn, [t for e2, t in terms], n)
            if snap is not None:
                self.trace_winner(snap, res, [(lambda e2=e2: self.ev(n.term, e2, ctx), t) for e2, t in terms])
            if isinstance(res, Num) and res.money and n._t is not None and n._t.k == 'num':
                res = Num(res.q, res.u, enc=res.enc)        # money beside a num CUR gives a num CUR (L §3.2)
            return res
        if fn in ('argmin', 'argmax'):
            res = self.agg_arg(n, terms, ctx)
            if snap is not None:
                self.trace_winner(snap, res, [(lambda e2=e2: self.ev(n.term, e2, ctx), self.bare_key(n, e2))
                                              for e2, t in terms])
            return res
        raise NotYet(fn)

    def trace_snap(self):
        """Where the trace stands before a min, max, argmin or argmax evaluates its terms (explain only)."""
        if not self.tracing or not self.trace_stack:
            return None
        parent = self.trace_stack[-1]
        return (parent, len(parent.children), set(self.trace_cells))

    def trace_winner(self, snap, res, terms):
        """L §5.18 Explanation order: "A min, max, argmin or argmax is explained by its first winning term in
        binding order" (E §10). terms: [(re-evaluate the term, what it gives the result: its value, or its key for
        argmin/argmax)], in binding order. The causes the terms traced are dropped and the first term whose value is
        the result is traced again, alone."""
        if snap is None or isinstance(res, (Hole, Iv, TallyError)):
            return
        win = None
        for f, v in terms:
            if not isinstance(v, (Hole, Iv)) and vkey(v) == vkey(res):
                win = f
                break
        if win is None:
            return
        parent, n0, cells0 = snap
        del parent.children[n0:]
        for k in [k for k in self.trace_cells if k not in cells0]:
            del self.trace_cells[k]
        try:
            win()
        except (TallyError, HoleSignal):
            pass

    def level_none(self, q, n, env=None):
        """A quantile's level that is none is refused, beside hole terms too: refusals outrank holes (L §8, §8.4
        RUN-NONE; #208, 208.10)."""
        if q is NONE:
            raise refuse('RUN-NONE', '%s is none here: the level of quantile' % env_txt(n.q, env))

    def window_term(self, t, fn):
        """A term a window leaves open: an aggregate other than min, max, argmin and argmax needs one value of it
        (L §4.4; tally 2.1.8 §4, #169-e; #221, 221.10), so it is the window's hole, named by the day it comes from."""
        return carry_hole(Hole([('date within %s not precise enough for a term of %s' % (
            t.window_text(), fn), t.origin[1] if t.origin else '')]), t)

    def bare_key(self, n, e2):
        vs = [e2[b.var] for b in n.binds]
        return vs[0] if len(vs) == 1 else Tup(vs)

    def agg_minmax(self, fn, ts, n):
        best = ts[0]
        anyiv = any(isinstance(t, Iv) for t in ts)
        if anyiv:
            los = [t.lo if isinstance(t, Iv) else t for t in ts]
            his = [t.hi if isinstance(t, Iv) else t for t in ts]
            pick = (lambda xs: self.extreme(xs, fn))
            lo, hi = pick(los), pick(his)
            first = [t for t in ts if isinstance(t, Iv)][0]
            if self.cmp3(lo, hi, None) == 0:
                return lo
            # a computed interval has no name, but its questions name the read it came from (L §8.1; tally 2.1.7
            # R3, T's SR-5): the first window's
            return Iv(lo, hi, first.src, origin=first.origin, carry=carry_union(*ts))
        return self.extreme(ts, fn, n)

    def extreme(self, ts, fn, n=None):
        best = ts[0]
        for t in ts[1:]:
            c = self.cmp3(t, best, n if n is not None and getattr(n, 'term', None) is None else None)
            if (fn == 'min' and c < 0) or (fn == 'max' and c > 0):
                best = t
        if isinstance(best, Num) and any(isinstance(t, Num) and t.enc is not None for t in ts):
            # the interval of a min or max (L §7.3 The error bound)
            encs = [enc_of(t, best.u) for t in ts if isinstance(t, Num)]
            if any(e[0] is None for e in encs):
                e = (None, None)
            elif fn == 'min':
                e = (min(a for a, b in encs), min(b for a, b in encs))
            else:
                e = (max(a for a, b in encs), max(b for a, b in encs))
            best = Num(best.q, best.u, best.money, best.isint, best.rate, enc=e)
        return best

    def agg_arg(self, n, terms, ctx):
        fn = n.fn
        best = None
        ivs = [t for e2, t in terms if isinstance(t, Iv)]
        if ivs:
            # windows (tally 2.1.7 R3, L §4.4): the key least (greatest) for every day the windows can take; the
            # candidates equal there on every day (one name, or one known value) are a tie, which ties by breaks
            # (P32); otherwise HOLE-IMPRECISE
            sign = -1 if fn == 'argmin' else 1
            best = None
            for i, (e2, t) in enumerate(terms):
                group = [(e2, t)]
                ok = True
                for j, (e3, u) in enumerate(terms):
                    if i == j:
                        continue
                    try:
                        c = self.win_cmp(t, u, fn)
                    except HoleSignal:
                        ok = False
                        break
                    if c == 0:
                        group.append((e3, u))
                    elif c != sign:
                        ok = False
                        break
                if ok:
                    best = group
                    break
            if best is None:
                raise self.imprecise(ivs[0], fn)
            if len(best) > 1:
                best = self.tie_break(n, best, ctx)
                if isinstance(best, Hole):
                    return best
            return self.bare_key(n, best[0][0])
        for e2, t in terms:
            if best is None:
                best = [(e2, t)]
                continue
            c = self.cmp3(t, best[0][1], None)
            if (fn == 'argmin' and c < 0) or (fn == 'argmax' and c > 0):
                best = [(e2, t)]
            elif c == 0:
                best.append((e2, t))
        if len(best) > 1:
            best = self.tie_break(n, best, ctx)
            if isinstance(best, Hole):
                return best
        return self.bare_key(n, best[0][0])

    def tie_order(self, fn, cands, term, n_terms, j=0, desc=False):
        """The order `ties by (e1, e2, …)` gives (L §5.11; tally 2.1.7 R1, #116; R3): e1 is read for every candidate,
        and each later term only among the candidates the terms before it leave tied. A generator of groups, least
        first (greatest with desc), those still tied after the last term together, each group found only when it is
        needed, by L §4.4's comparisons (win_cmp: windows by their names and ends); it yields a Hole, and stops, where
        a term read is one or the next group is undecided (the least of a hole is a hole). term(c, j) reads term j."""
        if j > 0 and len(cands) <= 1:
            yield list(cands)
            return
        vals = []
        holes = []
        for c in cands:
            v = term(c, j)
            if isinstance(v, Hole):
                holes.append(v)
                continue
            if v is NONE:
                raise refuse('RUN-NONE', 'the ties by of %s is none here' % fn)
            vals.append((v, c))
        if holes:
            yield merge(*holes)
            return
        what = 'the ties by of %s' % fn
        rest = vals
        while rest:
            pick = None
            undecided = None
            for v, c in rest:
                grp = []
                ok = True
                for x in rest:
                    try:
                        k = self.win_cmp(v, x[0], what)
                    except HoleSignal as hs:
                        undecided = undecided or hs.hole
                        ok = False
                        break
                    if (k > 0 and not desc) or (k < 0 and desc):
                        ok = False
                        break
                    if k == 0:
                        grp.append(x)
                if ok:
                    pick = grp
                    break
            if pick is None:
                yield undecided if undecided is not None else Hole([('%s: no least candidate' % what, fn)])
                return
            taken = set(id(x) for x in pick)
            rest = [x for x in rest if id(x) not in taken]
            sub = [d for u, d in pick]
            if len(sub) > 1 and j + 1 < n_terms:
                for g in self.tie_order(fn, sub, term, n_terms, j + 1, desc):
                    yield g
                    if isinstance(g, Hole):
                        return
            else:
                yield sub

    def win_cmp(self, a, b, what):
        """Two values ordered by L §4.4's comparisons (tally 2.1.7 R3): a window with its own name is equal to it, one
        wholly below another is less, a window of one day is that day; otherwise HOLE-IMPRECISE (a HoleSignal)."""
        a, b = one_day(a), one_day(b)
        if not isinstance(a, Iv) and not isinstance(b, Iv):
            return self.cmp3(a, b, None)
        if isinstance(a, Iv) and isinstance(b, Iv) and a.name is not None and a.name == b.name:
            return 0
        alo, ahi = (a.lo, a.hi) if isinstance(a, Iv) else (a, a)
        blo, bhi = (b.lo, b.hi) if isinstance(b, Iv) else (b, b)
        if self.cmp3(ahi, blo, None) < 0:
            return -1
        if self.cmp3(alo, bhi, None) > 0:
            return 1
        raise self.imprecise(b if isinstance(b, Iv) else a, what)

    def tie_break(self, n, tied, ctx):
        """argmin and argmax among tied candidates: the one with the least ties by term (L §5.11), read as tie_order
        reads it; a Hole when a term it reads is one."""
        if not n.tie:
            raise refuse('RUN-TIE', '%s has a tie at %s that changes the result, and no ties by' % (
                n.fn, ', '.join(fmt(self.bare_key(n, e2)) for e2, t in tied)))
        g = next(self.tie_order(n.fn, tied, lambda c, j: self.ev(n.tie[j], c[0], ctx), len(n.tie)))
        if isinstance(g, Hole):
            return g
        if len(g) > 1:
            raise refuse('RUN-TIE', '%s has a tie at %s that changes the result, and its ties by doesn\'t break it' % (
                n.fn, ', '.join(fmt(self.bare_key(n, e2)) for e2, t in g)))
        return g

    def unordered_what(self, b):
        """What a binding ranges over when it has no order a rule can read (L §5.7, §5.6): 'things', 'movements',
        'open-index keys', else None."""
        dom = b._dom
        if dom[0] == 'kind':
            return 'things'
        if dom[0] in ('event', 'obs'):
            return 'movements'
        if dom[0] == 'index' and self.m.indexes[dom[1]].form == 'open':
            return 'open-index keys'
        return None

    def agg_first(self, n, env, ctx):
        """first and last (L §5.11): the first (last) binding tuple whose where is true, in binding order; over things,
        movements or an open index's keys in the order of their ties by, without which they are refused (RUN-TIE).
        Empty: HOLE-NOTYET when a binding of things or movements reaches past the cut (L §3.1), else RUN-EMPTY."""
        assert n.term is None   # refused at load, LOAD-PARSE (L §5.11)
        un = [w for w in (self.unordered_what(b) for b in n.binds) if w]
        if un and not n.tie:
            # L §5.11 Ties are stated; L §8.4 RUN-TIE: "<first or last> over <things, movements or open-index keys>
            # has no ties by"
            raise refuse('RUN-TIE', '%s over %s has no ties by' % (n.fn, un[0]))
        # tally 2.1.7 R1 (#117): the wheres are read in the order first and last run in, stopping at the first key
        # whose where is true; over things, movements or an open index's keys that order is the ties by term's, read
        # for every member first (tie_order), and then their wheres in it
        if un:
            mem = list(self.members(n.binds, env, ctx, regs=[], defer=[]))
            for e2, st, rg, ws in mem:
                if isinstance(st, tuple) and st[0] == 'domainhole':
                    return st[1]
            groups = self.tie_order(n.fn, mem, lambda c, j: self.ev(n.tie[j], c[0], ctx), len(n.tie),
                                    desc=(n.fn == 'last'))
        else:
            groups = ([x] for x in self.members(n.binds, env, ctx, regs=[], reverse=(n.fn == 'last')))
        holes = []
        for g in groups:
            if isinstance(g, Hole):
                # the order is unknown from here (a hole term, an undecided window): so is the result
                return merge(*(holes + [g]))
            trues = []
            for x in g:
                e2, st, rg = x[0], x[1], x[2]
                if isinstance(st, tuple) and st[0] == 'domainhole':
                    return st[1]
                for c in rg:
                    self.cur.merge(c)
                if un:
                    st = self.where_status(x[3], e2, st, ctx)
                if st is True:
                    trues.append(e2)
                elif isinstance(st, Hole):
                    holes.append(st)
            if not trues:
                continue
            if holes:
                return merge(*holes)
            if len(trues) > 1:
                raise refuse('RUN-TIE', "%s has a tie at %s that changes the result, and its ties by doesn't break it" % (
                    n.fn, ', '.join(fmt(self.bare_key(n, e2)) for e2 in trues)))
            return self.bare_key(n, trues[0])
        if holes:
            return merge(*holes)
        b = self.notyet_bind(n.binds, env, ctx)
        if b is not None:
            # L §3.1, §5.11, §8.1 HOLE-NOTYET
            return Hole([('%s: no %s yet, and its span reaches past the cut' % (b.var, b._dom[1]), b._dom[1])])
        raise refuse('RUN-EMPTY', '%s over no keys' % n.fn)

    def where_status(self, wheres, e2, st, ctx):
        """A deferred tuple's status (members with defer): its wheres read in binding order, stopping at a false one:
        False, or True, or a Hole (an unknown member)."""
        for w0 in wheres:
            w = self.ev(w0, e2, ctx)
            if w is False:
                return False
            if w is NONE:
                raise refuse('RUN-NONE', 'a where is none here')
            if isinstance(w, Hole):
                st = w if st is None or st is True else merge(st, w)
        return st

    def notyet_bind(self, binds, env, ctx):
        """The first binding of things or movements whose day or span reaches past the cut (L §3.1), or None."""
        from .mreads import reads_var
        earlier = []
        for b in binds:
            dep = any(reads_var(x, v) for v in earlier for x in (b.on, b.over) if x is not None)
            earlier.append(b.var)
            if dep or b._dom[0] not in ('kind', 'event', 'obs'):
                continue
            if b.on is not None:
                d = self.bind_day(b, b.on, env, ctx)
                if d is EMPTY_BIND or isinstance(d, Hole) or d is NONE:
                    continue
                if self.date_of(d, 'the day of a binding') > ctx.cut:
                    return b
            elif b.over is not None:
                sp = self.bind_day(b, b.over, env, ctx, span=True)
                if sp is EMPTY_BIND or isinstance(sp, Hole):
                    continue
                if sp.end is None or sp.end > next_day(ctx.cut):
                    return b
        return None

    def agg_anyall(self, n, mem, ctx):
        """`any` is true where a term is true and `all` false where one is false, whatever the others are, refused ones
        included (L §5.11, #253's option B: no binding order decides it, L §2.5); else the first refusal in binding
        order, else the hole (L §8, what an operation decides)."""
        fn = n.fn
        holes = []
        first = None
        for e2, st in mem:
            if isinstance(st, tuple) and st[0] == 'refused':
                first = first or st[1]
                continue
            if isinstance(st, tuple) and st[0] == 'domainhole':
                holes.append(st[1])
                continue
            try:
                t = self.ev(n.term, e2, ctx)
                if t is NONE:
                    raise refuse('RUN-NONE', '%s is none here: %s' % (env_txt(n.term, e2), fn))
            except Refusal as e:
                first = first or e
                continue
            if isinstance(st, Hole):
                holes.append(st)
                if isinstance(t, Hole):
                    holes.append(t)
                continue
            if isinstance(t, Hole):
                holes.append(t)
                continue
            if fn == 'any' and t is True:
                return True
            if fn == 'all' and t is False:
                return False
        if first is not None:
            raise first
        if holes:
            return merge(*holes)
        return fn == 'all'

    def e_query(self, n, env, ctx):
        if n.binds is None:
            return self.e_query_random(n, env, ctx)
        mem = list(self.members(n.binds, env, ctx, refused=True))
        for e2, st in mem:
            if isinstance(st, tuple) and st[0] == 'domainhole':
                return st[1]
        mem, _z = self.refused_turn(mem, [n.arg], ctx)
        holes = []
        terms = []
        for e2, st in mem:
            t = self.ev(n.arg, e2, ctx)
            if isinstance(st, Hole):
                holes.append(st)
            if isinstance(t, Hole):
                holes.append(t)
                continue
            if t is NONE:
                raise refuse('RUN-NONE', '%s is none here: %s' % (env_txt(n.arg, e2), n.fn))
            if isinstance(t, Iv):
                holes.append(self.window_term(t, n.fn))
                continue
            terms.append(t)
        if holes and ctx.partial and n.fn == 'mean' and not any(isinstance(st, Hole) for e2, st in mem):
            # L §5.18 (tally 2.1.8 R15): a mean over a known count is its sum scaled by the count, linear in its terms
            lin = (None, ())
            for t in terms:
                lin = lin_add(lin, (t, ()))
            for h in holes:
                lh = lin_of(h)
                if lh is None:
                    return merge(*holes)
                lin = lin_add(lin, lh)
            return Hole(set().union(*[h.qs for h in holes]), lin_scale(lin, Num(len(mem), (), isint=True), div=True))
        if holes and n.fn == 'quantile' and terms is not None:
            # a level that is refused refuses before the hole terms: refusals outrank holes (L §8; tally 2.1.8 R16(c),
            # #171; B7 of group 3's review)
            q = self.ev(n.q, env, ctx)
            self.level_none(q, n, env)
            if not isinstance(q, Hole) and (q.q <= 0 or q.q > 1):
                from .values import fmt_q
                raise refuse('RUN-DOMAIN', 'quantile has no meaning for the level %s' % fmt_q(q.q))
            if isinstance(q, Hole):
                holes.append(q)
        if holes:
            return merge(*holes)
        if not terms:
            raise refuse('RUN-EMPTY', '%s over no keys' % n.fn)
        if n.fn == 'share':
            return Num(Fraction(sum(1 for t in terms if t is True), len(terms)), ())
        if n.fn == 'mean':
            acc = terms[0]
            for t in terms[1:]:
                acc = arith('+', acc, t, n.arg._t, n.arg._t, n.arg._t)
            # the enclosure rides with the value (L §7.3 The error bound)
            nn = Num(len(terms), (), isint=True)
            # mean keeps its terms' unit, a rate's class included (L §5.11, §3.3; tally 2.3.1 S17, P22 B3)
            return Num(acc.q / len(terms), acc.u, enc=enc_arith('/', acc, nn, 1) if acc.enc is not None else None,
                       rate=all(getattr(t, 'rate', False) for t in terms))
        q = self.ev(n.q, env, ctx)
        self.level_none(q, n, env)
        if isinstance(q, Hole):
            return q
        if q.q <= 0 or q.q > 1:
            # type 1 over its terms has no smallest term for such a level (L §5.11, §5.16; tally 2.1.8 R16, #171)
            from .values import fmt_q
            raise refuse('RUN-DOMAIN', 'quantile has no meaning for the level %s' % fmt_q(q.q))
        srt = sorted(terms, key=lambda t: t.q if isinstance(t, Num) else t)
        need = q.q * len(srt)
        for i, t in enumerate(srt, 1):
            if i >= need:
                return t
        return srt[-1]

    # -- calls ----------------------------------------------------------------------------------
    def e_call(self, n, env, ctx):
        r = n._r
        if r[0] == 'band':
            return self.call_band(n, env, ctx)
        if r[0] == 'memberband':
            return self.member_band(n, env, ctx)
        name = r[1]
        f = getattr(self, 'c_' + name, None)
        if f is None:
            if name == 'since':
                return self.e_call_since(n, env, ctx)
            raise NotYet(name, n.loc)
        try:
            return f(n, env, ctx)
        except Refusal as e:
            # a built-in's none argument is named by its read and the built-in, the date and number built-ins too
            # (L §8.4's RUN-NONE row; tally 2.3.1 P42, N256.8): the first argument that reads none
            if e.code == 'RUN-NONE' and e.msg.startswith('a value is none here: ') and getattr(n, 'args', None):
                for a in n.args:
                    try:
                        v = self.ev(a, env, ctx)
                    except (TallyError, HoleSignal):
                        continue
                    if v is NONE:
                        e.msg = '%s is none here: %s' % (env_txt(a, env), name)
                        break
            raise

    def args(self, n, env, ctx):
        return [self.ev(a, env, ctx) for a in n.args]

    def hole_args(self, vals, strict=None):
        hs = [v for v in vals if isinstance(v, Hole)]
        if hs:
            if strict is not None:
                # a refusal outranks a hole (L §8.4): a none argument is refused whatever the hole holds
                for v in vals:
                    if not isinstance(v, Hole):
                        self.no_none(v, strict)
            return merge(*hs)
        return None

    def known_first(self, vals, checks, n=None, env=None):
        """L §8, what an operation decides (tally 2.3.1, R1): a built-in makes each check on one argument once that
        argument is known, in argument order, whatever the others are; on a hole, or a window off §4.4's list, it
        isn't made. Then a hole argument makes the result that hole. checks[i] is argument i's check, or None. Given
        the call n, an argument that is none is refused by its read and the built-in's name (L §8.4's `RUN-NONE` row,
        `rate[k2] is none here: accrue`; tally 2.3.1 R4, N256.8, Q1.13)."""
        for i, (v, chk) in enumerate(zip(vals, checks)):
            v = one_day(v)
            if chk is None or isinstance(v, (Hole, Iv)):
                continue
            try:
                chk(v)
            except TallyError as e:
                if n is None or v is not NONE or e.code != 'RUN-NONE' or i >= len(n.args):
                    raise
                raise refuse('RUN-NONE', '%s is none here: %s' % (env_txt(n.args[i], env), n.name)) from None
        return self.hole_args(vals)

    def ck_none(self, what):
        return lambda v: self.no_none(v, what)

    def ck_day(self, what):
        """A date argument of arithmetic: `none` and `never` are refused (L §3.1; tally 2.3.1 S9)."""
        def f(v):
            self.no_none(v, what)
            if v is NEVER:
                raise refuse('RUN-NONE', 'never in %s' % what)
        return f

    def ck_int(self, least=None, what=None, zero=None):
        """An int argument: `none` refused; below `least`, RUN-DOMAIN; 0, the `zero` refusal (L §4.2, §8.4)."""
        def f(v):
            k = self.int_of(v)
            if zero is not None and k == 0:
                raise zero()
            if least is not None and isinstance(k, int) and k < least:
                raise refuse('RUN-DOMAIN', '%s with n = %d below %d' % (what, k, least))
        return f

    def ck_rate(self, what, period=None):
        """A rate argument (L §3.3): a rate, of a period; over the day, only a day rate; accrue's, yearly."""
        def f(r):
            self.no_none(r, what)
            if not isinstance(r, Num) or not r.rate:
                raise refuse('LOAD-UNIT', '%s: %s is not a rate' % (what, fmt(r)))
            per = U.period_of(r.u)
            if what == 'accrue':
                if per != 'year':
                    raise refuse('LOAD-UNIT', 'accrue takes a yearly rate, not %s (L §3.3)' % fmt(r))
                return
            if per is None:
                raise refuse('LOAD-UNIT', '%s: %s states no period' % (what, fmt(r)))
            if (period == 'day' or per == 'day') and period != per:
                # "LOAD-UNIT where load sees the rate's period, RUN-DOMAIN otherwise" (L §3.3, round 6)
                raise refuse('RUN-DOMAIN', '%s: a %s rate over a %s: a day\'s share of a longer period is a day count '
                             '(dcf), never a default (L §3.3)' % (what, per, period))
        return f

    def ck_compounding(self, what):
        """A compounding code (L §3.3): `nominal m` needs m a positive int (tally 2.3.1 S16); accrue's row states
        simple, effective and nominal m."""
        def f(c):
            self.no_none(c, what)
            if not isinstance(c, Code) or c.kind != 'compounding':
                raise refuse('LOAD-UNIT', '%s: %s is not a compounding code' % (what, fmt(c)))
            if c.word == 'nominal' and c.n < 1:
                raise refuse('RUN-DOMAIN', 'nominal %d: m is a positive int' % c.n)
            if what == 'accrue' and c.word == 'discount':
                raise refuse('RUN-DOMAIN', 'accrue under %s: its row states simple, effective and nominal m' % c.word)
        return f

    def ck_daycount(self, what):
        def f(dc):
            if what != 'dcf':
                self.no_none(dc, what)
            if not isinstance(dc, Code) or dc.kind != 'daycount':
                raise refuse('LOAD-UNIT', 'dcf: %s is not a daycount code' % fmt(dc))
        return f

    def ck_period(self, what):
        return lambda v: self.period_arg(v, what)

    def builtin_checks(self, name, vals):
        """Each argument's check, for the built-ins whose checks read one argument (L §8, what an operation decides)."""
        if name == 'accrue':
            return [self.ck_none(name), self.ck_rate(name), self.ck_day(name), self.ck_day(name),
                    self.ck_daycount(name), self.ck_compounding(name)]
        if name == 'periodic':
            return [self.ck_rate(name, vals[1]), None, self.ck_compounding(name)]
        if name == 'factor':
            def n_ck(k):
                self.no_none(k, name)
                if not isinstance(k, Num) or k.u:
                    raise refuse('LOAD-UNIT', 'factor: n is %s' % fmt(k))
            return [self.ck_rate(name, vals[2]), n_ck, None, self.ck_compounding(name)]
        return [self.ck_none(name)] * len(vals)

    def as_date_or_iv(self, v, what):
        if isinstance(v, (datetime.date, Iv)):
            return v
        if isinstance(v, Period) and v.kind == 'day':
            return v.start
        if v is NONE:
            raise refuse('RUN-NONE', 'a value is none here: %s' % what)
        if v is NEVER:
            raise refuse('RUN-NONE', 'never in %s' % what)
        raise refuse('LOAD-UNIT', '%s is %s' % (what, fmt(v)))

    def ends(self, fn, *vals, what='a built-in', stretch=False):
        """A listed reader of a window (L §4.4's list; tally 2.3): each ranged argument at its first and last day,
        whatever names they carry (S5). With `stretch` (add_days, add_months, add_years, date ± duration, min, max),
        by the ends, a stretch: from the least result to the greatest, one day where they agree. Otherwise (year_of,
        quarter_of, month_of, age, age_months, overlap_days), the value where every combination of ends gives the
        same, `none` too, else the hole. Refused at every combination, the first's refusal; at some, the hole."""
        vals = [one_day(v) for v in vals]
        ivs = [v for v in vals if isinstance(v, Iv)]
        if not ivs:
            return fn(*vals)
        hw = self.carrier(ivs)
        if any(not isinstance(v.lo, datetime.date) for v in ivs):
            raise self.imprecise(hw, what)
        import itertools
        outs, errs = [], []
        for c in itertools.product(*[[v.lo, v.hi] if isinstance(v, Iv) else [v] for v in vals]):
            try:
                outs.append(fn(*c))
            except Refusal as e:
                errs.append(e)
        if errs and not outs:
            raise errs[0]
        if errs or any(isinstance(r, (Iv, Hole)) for r in outs):
            raise self.imprecise(hw, what)
        if stretch:
            if not all(isinstance(r, datetime.date) for r in outs):
                raise self.imprecise(hw, what)
            return self.interval_of(outs, ivs[0], carry_union(*ivs))
        first = outs[0]
        for r in outs[1:]:
            if (r is NONE) != (first is NONE) or (r is not NONE and self.cmp3(r, first, None) != 0):
                raise self.imprecise(hw, what)
        return first

    def carrier(self, ivs):
        """The window a hole made of several ranged arguments names: every unknown day they carry."""
        if len(ivs) == 1:
            return ivs[0]
        return Iv(ivs[0].lo, ivs[0].hi, ivs[0].src, origin=ivs[0].origin, carry=carry_union(*ivs))

    def off_list(self, what, *vals):
        """A reader off L §4.4's list: a ranged argument makes it the hole naming each unknown day (tally 2.3, S4)."""
        vals = [one_day(x) for x in vals]
        ivs = [v for v in vals if isinstance(v, Iv)]
        if ivs:
            raise self.imprecise(self.carrier(ivs), what)
        return vals[0] if len(vals) == 1 else vals

    def interval_of(self, outs, iv, carry=None):
        """The values an operation takes over a window's days: one value when they agree, else their interval (a
        computed window, no name)."""
        a = b = outs[0]
        for r in outs[1:]:
            if order_lt(r, a):
                a = r
            if order_lt(b, r):
                b = r
        if self.cmp3(a, b, None) == 0:
            return a
        return Iv(a, b, iv.src, origin=iv.origin, carry=carry if carry is not None else iv_carry(iv))

    def period_arg(self, v, what):
        if isinstance(v, Iv):
            # a span or period read from a ranged date is off L §4.4's list (it can turn back across the window): the
            # hole naming the day; a window of one day is that day (tally 2.3, the lead's P19)
            v = self.off_list(what, v)
        if isinstance(v, Period):
            return v
        if isinstance(v, datetime.date):
            return day_period(v)
        if v is NONE:
            raise refuse('RUN-NONE', 'a value is none here: %s' % what)
        raise refuse('LOAD-UNIT', '%s is %s, not a period' % (what, fmt(v)))

    def c_start_of(self, n, env, ctx):
        v, = self.args(n, env, ctx)
        if isinstance(v, Hole):
            return v
        v = self.off_list('start_of', v)
        p = self.period_arg(v, 'start_of')
        return p.start

    def c_end_of(self, n, env, ctx):
        v, = self.args(n, env, ctx)
        if isinstance(v, Hole):
            return v
        v = self.off_list('end_of', v)
        p = self.period_arg(v, 'end_of')
        return p.end

    def _of(self, n, env, ctx, f):
        v, = self.args(n, env, ctx)
        if isinstance(v, Hole):
            return v
        if isinstance(v, Iv):
            return self.ends(f, v, what=f.__name__)
        if isinstance(v, Period):
            return f(v.start)
        return f(self.date_of(v, n.name))

    def c_year_of(self, n, env, ctx):
        return self._of(n, env, ctx, year_of)

    def c_quarter_of(self, n, env, ctx):
        return self._of(n, env, ctx, quarter_of)

    def c_month_of(self, n, env, ctx):
        return self._of(n, env, ctx, month_of)

    def c_day_of(self, n, env, ctx):
        a, b = self.args(n, env, ctx)
        h = self.hole_args([a, b])
        if h:
            return h
        a, b = self.off_list('day_of', a, b)
        if n._form == 'month':
            return self.day_of_month(a, b)
        p = self.period_arg(a, 'day_of')
        if p.kind == 'year' and (p.start.month, p.start.day) != (1, 1):
            # L §4.2: "Of a key of an anchored index (§4.1) it is refused (RUN-DOMAIN)"
            raise refuse('RUN-DOMAIN', 'day_of of %s, a key of an anchored index' % fmt(p))
        mm, dd = b.m, b.d
        try:
            return datetime.date(p.start.year, mm, dd)
        except ValueError:
            # only day_of(m, n) clamps (L §4.2) (L §8.4 What isn't defined is refused)
            raise refuse('RUN-DOMAIN', 'day_of(y, %02d-%02d) in a year without that day' % (mm, dd))

    def day_of_month(self, a, b):
        p = self.period_arg(a, 'day_of')
        k = self.int_of(b)
        y, mo = p.start.year, p.start.month
        if p.kind != 'month' or p.start.day != 1:
            # L §4.2: "Of a key of an anchored index (§4.1) it is refused (RUN-DOMAIN)"
            raise refuse('RUN-DOMAIN', 'day_of of %s, a key of an anchored index' % fmt(p))
        return datetime.date(y, mo, max(1, min(k, last_day(y, mo)))) if k >= 1 else self._bad_day(k)

    def _bad_day(self, k):
        raise refuse('RUN-DOMAIN', 'day_of(m, %d): a day number below 1' % k)

    def c_days_between(self, n, env, ctx):
        a, b = self.args(n, env, ctx)
        h = self.hole_args([a, b])
        if h:
            return h
        a = self.as_date_or_iv(a, 'days_between')
        b = self.as_date_or_iv(b, 'days_between')
        # off L §4.4's list (tally 2.3, C3): its ends never agree, so a ranged argument is the hole
        a, b = self.off_list('days_between', a, b)
        return Int((b - a).days)

    def c_add_days(self, n, env, ctx):
        a, k = self.args(n, env, ctx)
        h = self.hole_args([a, k])
        if h:
            return h
        a = self.as_date_or_iv(a, 'add_days')
        k = self.off_list('add_days', k)
        return self.ends(lambda x: add_days(x, self.int_of(k)), a, what='add_days', stretch=True)

    def months_arg(self, k, per, mult):
        if isinstance(k, Num) and k.u:
            if k.u != ((per, 1),):
                raise refuse('LOAD-UNIT', 'a duration of %s for add_%ss' % (U.fmt(k.u), per))
            return self.int_of(Num(k.q, ())) * mult
        return self.int_of(k) * mult

    def c_add_months(self, n, env, ctx):
        a, k = self.args(n, env, ctx)
        h = self.hole_args([a, k])
        if h:
            return h
        a = self.as_date_or_iv(a, 'add_months')
        k = self.off_list('add_months', k)
        return self.ends(lambda x: add_months(x, self.months_arg(k, 'month', 1)), a, what='add_months', stretch=True)

    def c_add_years(self, n, env, ctx):
        a, k = self.args(n, env, ctx)
        h = self.hole_args([a, k])
        if h:
            return h
        a = self.as_date_or_iv(a, 'add_years')
        k = self.off_list('add_years', k)
        return self.ends(lambda x: add_months(x, self.months_arg(k, 'year', 12)), a, what='add_years', stretch=True)

    def c_overlap_days(self, n, env, ctx):
        a, b, k = self.args(n, env, ctx)
        h = self.hole_args([a, b, k])
        if h:
            return h
        a = self.as_date_or_iv(a, 'overlap_days')
        b = self.as_date_or_iv(b, 'overlap_days')
        # its span is off L §4.4's list (period_arg): the count turns back across a window (0 at both ends, 1 between)
        p = self.period_arg(k, 'overlap_days')
        # on L §4.4's list for its two days: the value where every combination of their ends agrees (tally 2.3)
        return self.ends(lambda x, y: Int(overlap_days(x, y, p)), a, b, what='overlap_days')

    def c_age(self, n, env, ctx):
        b, d = self.args(n, env, ctx)
        for a, v in zip(n.args, (b, d)):
            # the read and the built-in's name, a hole beside it too (L §8.4; tally 2.3.1 P42 B1, note 8)
            self.no_none(v, n.name, a, env)
        h = self.hole_args([b, d])
        if h:
            return h
        b = self.as_date_or_iv(b, n.name)
        d = self.as_date_or_iv(d, n.name)
        fn = age if n.name == 'age' else age_months

        def f(x, y):
            r = fn(x, y)
            return NONE if r is None else Int(r)
        if not isinstance(b, Iv) and not isinstance(d, Iv):
            return f(b, d)
        return self.ends(f, b, d, what=n.name)

    c_age_months = c_age

    def c_weekday(self, n, env, ctx):
        d, = self.args(n, env, ctx)
        if isinstance(d, Hole):
            return d
        d = self.as_date_or_iv(d, 'weekday')
        # off L §4.4's list: 1 at both ends of a Monday-to-Monday window, 6 inside (tally 2.3)
        d = self.off_list('weekday', d)
        return Int(d.isoweekday())

    def c_pos(self, n, env, ctx):
        v, = self.args(n, env, ctx)
        if isinstance(v, Hole):
            return v
        ix = self.m.indexes.get(n.args[0]._t.ix) or (self.m.axes.get(n.args[0]._t.ix))
        if isinstance(v, OutKey):
            raise refuse('RUN-KEY', '%s is outside %s' % (v.text, v.index))
        if hasattr(ix, 'pos'):
            k = self.int_of(v) if isinstance(v, Num) else v
            p = ix.pos(k)
            if p is None:
                raise refuse('RUN-KEY', '%s is outside %s' % (key_text(k), ix.id))
            return Int(p + 1)
        return Int(ix.options.index(v.name) + 1)

    def c_window(self, n, env, ctx):
        a, b = self.args(n, env, ctx)
        h = self.hole_args([a, b])
        if h:
            return h
        a, b = self.date_of(a, 'window'), self.date_of(b, 'window')
        if a > b:
            # named in L §8.4 What isn't defined is refused
            raise refuse('RUN-DOMAIN', 'window(%s, %s) with a after b' % (a, b))
        return Iv(a, b, 'window(%s, %s)' % (a, b))

    def c_min(self, n, env, ctx):
        snap = self.trace_snap()
        vals = self.args(n, env, ctx)
        for a, v in zip(n.args, vals):
            # the read and the built-in's name (L §8.4's RUN-NONE row; tally 2.3.1 R4, P31), a hole beside it too
            # (a refusal outranks a hole, §8; P42 B1)
            self.no_none(v, n.name, a, env)
        h = self.hole_args(vals, strict=n.name)
        if h:
            return h
        vals = [coerce_flex(v, a._t, vals, n) for v, a in zip(vals, n.args)]
        res = self.agg_minmax(n.name, vals, None)
        if snap is not None:
            # L §5.18: explained by its first winning term, the arguments in the order written
            self.trace_winner(snap, res, [(lambda a=a: self.ev(a, env, ctx), v) for a, v in zip(n.args, vals)])
        if isinstance(res, Num) and res.money and n._t is not None and n._t.k == 'num':
            # money beside a num CUR gives a num CUR (L §3.2)
            res = Num(res.q, res.u, enc=res.enc)
        return res

    c_max = c_min

    def c_abs(self, n, env, ctx):
        v, = self.args(n, env, ctx)
        if isinstance(v, Hole):
            return v
        self.no_none(v, 'abs', n.args[0], env)
        v = self.off_list('abs', v)
        return Num(abs(v.q), v.u, money=v.money, isint=v.isint, rate=v.rate, enc=enc_abs(v.enc))

    def c_pow(self, n, env, ctx):
        x, k = self.args(n, env, ctx)
        h = self.hole_args([x, k], strict='pow')
        if h:
            return h
        self.no_none(x, 'pow')
        self.no_none(k, 'pow')
        x, k = self.off_list('pow', x, k)
        return self.pow_of(n, x, k, ctx)

    def pow_of(self, n, x, k, ctx):
        if k.enc is not None or getattr(n, '_realpow', False) and k.q.denominator != 1:
            return self.trans_call(n, [x, k], None, ctx)
        kk = self.int_of(k)
        big = max(abs(x.q.numerator).bit_length(), x.q.denominator.bit_length())
        if big > 1 and (big - 1) * abs(kk) * 0.30102999 > DIGIT_CAP + 10:
            raise refuse('RUN-DIGITS', 'pow(%s, %d) passes 4 096 digits; round where the law rounds' % (fmt(x), kk))
        if x.q == 0 and kk < 0:
            raise refuse('RUN-DIV', 'division by zero: pow(0, %d)' % kk)
        q = x.q ** kk
        check_digits(q)
        return Num(q, U.power(x.u, kk) if x.u else (), isint=(x.isint and kk >= 0) and False,
                   enc=enc_pow(x.enc, kk))

    def c_minor(self, n, env, ctx):
        c = n.args[0].v
        return Money(CURRENCIES[c], c)

    def c_round(self, n, env, ctx):
        """round(x, u, mode): the multiple of u the mode chooses (L §7.2)."""
        x = self.ev(n.args[0], env, ctx)
        u = self.ev(n.args[1], env, ctx)
        mn = n.args[2]
        if getattr(mn, '_r', None) and mn._r[0] == 'axismode':
            mode = Code('rounding', self.axis_option(mn._r[1], ctx))
        else:
            mode = self.ev(mn, env, ctx)
        def step_ck(u):
            self.no_none(u, 'round')
            if isinstance(u, Num) and u.q <= 0:
                # "a step or a count that isn't positive" is refused (L §8.4 What isn't defined is refused)
                raise refuse('RUN-DOMAIN', 'round with a step %s that is not positive' % fmt(u))

        def mode_ck(mode):
            self.no_none(mode, 'round')
            if not isinstance(mode, Code) or mode.kind != 'rounding':
                raise refuse('LOAD-UNIT', 'round: the mode is %s' % fmt(mode))
        h = self.known_first([x, u, mode], [self.ck_none('round'), step_ck, mode_ck], n, env)
        if h:
            return h
        x = self.off_list('round', x)
        return self.round_one(n, x, u, mode)

    def round_one(self, n, x, u, mode):
        if not isinstance(mode, Code) or mode.kind != 'rounding':
            raise refuse('LOAD-UNIT', 'round: the mode is %s' % fmt(mode))
        if u.q <= 0:
            # "a step or a count that isn't positive" is refused (L §8.4 What isn't defined is refused)
            raise refuse('RUN-DOMAIN', 'round with a step %s that is not positive' % fmt(u))
        if getattr(n.args[1], '_stepflex', False):
            u = Num(u.q, x.u)
        f = U.conv(u.u, x.u) if u.u != x.u else Fraction(1)
        if f is None:
            if getattr(n, '_dyn', False):
                # a unit load couldn't show differs at this key (L §3.2, §8.4)
                raise refuse('RUN-DOMAIN', 'round: the step %s and %s have different units' % (fmt(u), fmt(x)))
            raise refuse('LOAD-UNIT', 'round: the step %s and %s have different units' % (fmt(u), fmt(x)))
        step = u.q * f
        self.decides_on(x, u)
        k = round_mode(x.q / step, mode.word)
        q = k * step
        cur = getattr(n, '_money', None)
        if cur is not None:
            minor = CURRENCIES[cur]
            if (q / minor).denominator != 1:
                raise refuse('LOAD-UNIT', 'round to money: the step %s is not a whole number of minor units' % fmt(u))
            return Money(q, cur)
        if getattr(n, '_int', False):
            # round(x, 1, mode) of a dimensionless num is an int (L §7.2 Its type)
            return Int(q)
        return Num(q, x.u)

    def c_lifespan(self, n, env, ctx):
        v, = self.args(n, env, ctx)
        if isinstance(v, Hole):
            return v
        self.no_none(v, 'lifespan')
        t = self.m.things.get(v.name)
        # a lifespan read is in the read set: the entries that state it (E §3.2; tally 2.1.7 R7, F15)
        self.reg(('lifeof', v.name))
        sp = self.m.lifespan(t, ctx.cut)
        if sp is None:
            raise refuse('RUN-KEY', '%s was added after the cut' % v.name)
        if sp.start is None:
            # unreachable: a lifespan has a start (L §5.7, LOAD-LIFESPAN at load)
            raise NotYet('lifespan(%s) of a lifespan with no start' % v.name)
        to = NEVER if sp.end is None else sp.end - ONE_DAY
        if sp.end_q is not None:
            # an end not yet known: the stated hole (L §5.7, round 18 C1-8; HOLE-STATED)
            to = Hole([(sp.end_q, v.name)])
        return Rec([('from', sp.start), ('to', to)])

    def c_missing(self, n, env, ctx):
        """missing(r): true when r is a hole because no row gives it, or its row is a stated ?;
        never itself a hole (L §5.11)."""
        r = n.args[0]
        info = self.m.inputs[r._r[2]]
        c = Coll()
        self.stack.append(c)
        try:
            try:
                keys, hole = self.key_values(info, r.keys if r.k == 'index' else [], r._convs, env, ctx)
            except HoleSignal as e:
                # a key that is a window is a hole key: false, never the window's hole (L §8.1; tally 2.3, P7)
                keys, hole = None, e
            if hole is not None:
                res = False
            else:
                v = self.read_input(info, keys, ctx, probe=True)
                res = isinstance(v, tuple) and v[0] == 'missing'
        finally:
            self.stack.pop()
        self.cur.merge(c)
        if res:
            self.cur.missing.append(info.id)
        return res

    # -- calendars (L §4.2) -------------------------------------------------------------------------
    def cal_at(self, node, env, ctx, day):
        """Read the calendar input at the day asked about."""
        r = node._r
        info = self.m.inputs[r[2]]
        keys, hole = self.key_values(info, node.keys if node.k == 'index' else [], node._convs, env, ctx)
        if hole is not None:
            return hole
        return self.read_input(info, keys, ctx.but(law=day), calendar=True)

    def business(self, node, env, ctx, day, seek=False):
        cal = self.cal_at(node, env, ctx, day)
        if isinstance(cal, Hole):
            return cal
        if cal is NONE:
            raise refuse('RUN-NONE', 'the calendar is none here')
        if seek and len(set(cal.weekends)) == 7:
            # L §4.2, §7.6 item 5 (tally 2.1.6, issue #89): add_business and schedule seek a business day, and a
            # calendar whose weekends name all seven days has none; refcore 2.1.5 walked to 9999-12-31. Yearly days
            # never empty a year: 02-29 is no month-day (L §3.1), so tally 2.1.7 dropped their clause (P33, #155)
            raise refuse('RUN-DOMAIN', 'calendar %s has no business day' % node._r[2])
        wd = day.isoweekday()
        if any(WEEKDAYS[w] == wd for w in cal.weekends):
            return False
        if (day.month, day.day) in cal.yearly and (cal.yfrom is None or day.year >= cal.yfrom):
            return False
        unknown = []
        for ai, a in enumerate(cal.added):
            if a[0] == 'day' and a[1] == day:
                return False
            if a[0] == 'hole':
                unknown.append(Hole([(a[1], node._r[2])]))
        if unknown:
            return merge(*unknown)
        return True

    def c_is_business(self, n, env, ctx):
        d = self.ev(n.args[0], env, ctx)
        if isinstance(d, Hole):
            return d
        d = one_day(d)
        d = self.off_list('is_business', d)
        d = self.date_of(d, 'is_business')
        return self.business(n.args[1], env, ctx, d)

    def c_add_business(self, n, env, ctx):
        d = self.ev(n.args[0], env, ctx)
        k = self.ev(n.args[1], env, ctx)

        def zero():
            return refuse('RUN-ZERO', 'add_business(%s, 0, %s)' % (fmt(d), _ntxt(n.args[2])))
        h = self.known_first([d, k], [self.ck_day('add_business'), self.ck_int(zero=zero)], n, env)
        if h:
            return h
        d = one_day(d)
        d, k = self.off_list('add_business', d, k)
        return self.add_business_at(n, d, k, env, ctx)

    def add_business_at(self, n, d, k, env, ctx):
        d = self.date_of(d, 'add_business')
        k = self.int_of(k)
        if k == 0:
            raise refuse('RUN-ZERO', 'add_business(%s, 0, %s)' % (d, _ntxt(n.args[2])))
        step = 1 if k > 0 else -1
        try:
            add_days(d, k)
        except TallyError as edge:
            self.edge_first(n, d, step, env, ctx, edge)

        def count():
            left = abs(k)
            cur = d
            while left:
                cur = add_days(cur, step)
                b = self.business(n.args[2], env, ctx, cur, seek=True)
                if isinstance(b, Hole):
                    # k business days move at least k days: past the day range that is refused whatever the hole on
                    # the way says, since a refusal the outcome meets outranks the hole (L §8, §8.1; tally 2.1.8 R11,
                    # #169-a); a refusal met first in day order stands before it (pick P26, g1_none)
                    add_days(d, k)
                    return b
                if b:
                    left -= 1
            return cur
        return count()

    def edge_first(self, n, d, step, env, ctx, edge):
        """add_business whose count passes the day range: the count can't end before the edge, so the outcome is the
        first refusal or hole the walk meets in day order, else the edge's RUN-LIMIT (R11, pick P26). Both change only
        where a calendar row's span starts or ends, so the walk visits those days: a refusal there stands; a hole, or
        a row with a window or a hole among its added days, is met first, and the edge's refusal outranks it."""
        r = getattr(n.args[2], '_r', None)
        inf = self.m.inputs.get(r[2]) if r is not None and r[0] == 'read' and r[1] == 'input' else None
        bounds = {d + datetime.timedelta(days=step)}
        for row in (inf.rows if inf is not None else ()):
            sp = row.version.span_at(ctx.cut) if hasattr(row.version, 'span_at') else None
            for x in ((sp.start, sp.end) if sp is not None else ()):
                if x is not None:
                    bounds |= {x, x - ONE_DAY}
        days = sorted((x for x in bounds if (x > d if step > 0 else x < d)), reverse=step < 0)
        for x in days:
            b = self.business(n.args[2], env, ctx, x, seek=True)
            cal = self.cal_at(n.args[2], env, ctx, x)
            if isinstance(b, Hole) or any(a[0] == 'hole' for a in getattr(cal, 'added', ())):
                raise edge
        raise edge

    def c_last_business(self, n, env, ctx):
        """the n-th last business day of period p (L §4.2)"""
        p = self.ev(n.args[0], env, ctx)
        k = self.ev(n.args[1], env, ctx)
        h = self.known_first([p, k], [self.ck_period(n.name), self.ck_int(1, n.name)], n, env)
        if h:
            return h
        p = self.period_arg(p, n.name)
        k = self.int_of(k)
        if k < 1:
            # "a step or a count that isn't positive" (L §8.4 What isn't defined is refused)
            raise refuse('RUN-DOMAIN', '%s with n = %d below 1' % (n.name, k))

        def count():
            cur, step = p.end - ONE_DAY, -1
            left = k
            while p.contains(cur):
                b = self.business(n.args[2], env, ctx, cur)
                if isinstance(b, Hole):
                    return b
                if b:
                    left -= 1
                    if left == 0:
                        return cur
                cur = cur + datetime.timedelta(days=step)
            # an argument outside the domain its row states (L §8.4 What isn't defined is refused)
            raise refuse('RUN-DOMAIN', '%s(%s, %d): the period has fewer business days' % (n.name, fmt(p), k))
        return count()

    def c_schedule(self, n, env, ctx):
        p = self.ev(n.args[0], env, ctx)
        e = self.ev(n.args[1], env, ctx)
        roll = self.ev(n.args[2], env, ctx)

        def roll_ck(r):
            self.no_none(r, 'schedule')
            if not isinstance(r, Code) or r.word not in ('unadjusted', 'following', 'preceding', 'modified_following'):
                raise refuse('LOAD-UNIT', 'schedule: %s is not a roll' % fmt(r))
        h = self.known_first([p, e, roll], [self.ck_period('schedule'), self.ck_int(), roll_ck], n, env)
        if h:
            return h
        p = self.period_arg(p, 'schedule')
        # L §4.2 schedule (round 19): p is a month and e an int day of the month (a year's form went with A-49)
        k = self.int_of(e)
        y, mo = p.start.year, p.start.month
        if k < 1 or k > last_day(y, mo):
            return NONE
        day = datetime.date(y, mo, k)
        if not p.contains(day):
            return NONE
        w = roll.word
        if w == 'unadjusted':
            return day
        if w not in ('following', 'preceding', 'modified_following'):
            raise refuse('LOAD-UNIT', 'schedule: %s is not a roll' % w)
        return self.rolled(n, env, ctx, day, w)

    def rolled(self, n, env, ctx, day, w):
        """schedule's day moved by its roll (L §4.2, ISDA 2006 section 4.12)."""
        b = self.business(n.args[3], env, ctx, day, seek=True)
        if isinstance(b, Hole):
            return b
        if b:
            return day

        def walk(start, step):
            cur = start
            while True:
                cur = add_days(cur, step)
                bb = self.business(n.args[3], env, ctx, cur, seek=True)
                if isinstance(bb, Hole):
                    return bb
                if bb:
                    return cur
        if w == 'following':
            return walk(day, 1)
        if w == 'preceding':
            return walk(day, -1)
        if w == 'modified_following':
            f = walk(day, 1)
            if isinstance(f, Hole):
                return f
            if f.month != day.month:
                return walk(day, -1)
            return f
        raise refuse('LOAD-UNIT', 'schedule: %s is not a roll' % w)

    # -- tracing for explain ---------------------------------------------------------------------
    def trace_obs_row(self, r, rec):
        """An observed row read through a movement (E §10): its sid, the leg it states, its version, source, locator,
        day and known."""
        if not self.trace_stack:
            return
        tn = TraceNode('row', r.sid if ':' in r.sid else '%s:%s' % (r.version.id, r.sid))
        src = self.m.sources.get(r.version.cite)
        bits = ['version %s' % r.version.id, 'source %s' % r.version.cite]
        if src is not None:
            bits.append('"%s"' % src.title)
        if r.locator:
            bits.append('locator "%s"' % r.locator)
        day = rec.get('day')
        if isinstance(day, datetime.date):
            bits.append('on %s' % day)
        bits.append('known %s' % r.known)
        tn.lines.append(', '.join(bits))
        tn.value = rec
        self.trace_stack[-1].children.append(('node', tn))

    def trace_row(self, r, info, keys):
        if not self.trace_stack:
            return
        tn = TraceNode('row', r.sid)
        src = self.m.sources.get(r.version.cite)
        bits = ['version %s' % r.version.id, 'source %s' % r.version.cite]
        if src is not None:
            bits.append('"%s"' % src.title)
        if r.locator:
            bits.append('locator "%s"' % r.locator)
        if r.instant is not None:
            bits.append('at %s%s' % (r.instant[0], (' ' + r.instant[1]) if r.instant[1] else ''))
        else:
            sp = r.span(self.ask_K)
            bits.append('governs %s' % (sp.text() if sp is not None else '?'))
        bits.append('known %s' % r.known)
        tn.lines.append(', '.join(bits))
        val = r.val
        org = self.origin(info, keys)
        tn.value = Hole([(val[1], org)]) if isinstance(val, tuple) and val[0] == 'hole' else \
            field_holes(val, org) if isinstance(val, Rec) else val
        # a declared item's row prints in its declared type (L §2.4 Values; tally 2.3.1 R4, Q2.16)
        tn._t = getattr(info, 'type', None)
        self.trace_stack[-1].children.append(('node', tn))



def _known_zero(v):
    """A sum term known to be 0 (rulings 17 A)."""
    q = getattr(v, 'q', None)
    if q is None:
        q = getattr(v, 'v', None)
    return not isinstance(v, (Hole, bool)) and q is not None and q == 0


def range_txt(a, z, s, t=None):
    """A stepped range as a message shows it: its ends and its step in the type t its values print in (L §2.4 Values)."""
    def one(x):
        f = U.conv(x.u, a.u) if isinstance(x, Num) and isinstance(a, Num) and a.u else None
        return fmt_typed(x if f is None else range_num(x.q * f, a, s).but(enc=x.enc), t)
    return one(a), one(z), '' if s is None else ' step %s' % one(s)


def range_is_literal(d):
    """Whether a stepped range's ends and step are literals (L §2.5, round 14: then load sees its values)."""
    def lit(n):
        if n is None:
            return True
        if n.k == 'neg':
            return lit(n.e)
        if n.k == 'paren':
            return lit(n.e)
        return n.k in ('num', 'date', 'month', 'quarter', 'year', 'dur', 'duration') or (
            n.k == 'num' and not getattr(n, 'unit', None))
    return lit(d.a) and lit(d.b) and lit(getattr(d, 'step', None))

# The unknown days a hole carries (tally 2.1.8 R13, L §4.4: "a hole made of either carries them too"): each question
# of a HOLE-IMPRECISE, keyed as the hole holds it, to the windows it was made of, (id, label, days) in the order the
# line's reads met them. A hole made of others keeps their questions, so it carries their windows.
CARRY = {}


def new_ask():
    """Each ask starts with no carried names: CARRY's entries are those its own reads made, as its Engine's memo is
    (an ask's output doesn't depend on the asks before it; tally 2.2, pick P26)."""
    CARRY.clear()


def cal_at_text(cal):
    """The row a calendar's entries belong to, for their identity (Cal.at)."""
    at = getattr(cal, 'at', None)
    return ' @%s' % at if at else ''


def added_carry(k, days):
    """The unknown day of a calendar's added entry k = (calendar, text, index), as window_id names it."""
    cal, wt, ai = k
    name, _sep, at = cal.partition(' @')
    # `added <entry> of <calendar>` (L §8.2 `unknown day:`; tally 2.2.1 R21): two calendars' equal entries are two lines
    return (('row', 'calendar %s#%d%s' % (name, ai, (' @' + at) if at else ''), 'added %s' % wt),
            'added %s of %s' % (wt, name), list(days), wt)


def iv_carry(v):
    """The unknown days a window value carries: a computed one's, or a read's own."""
    if getattr(v, 'carry', None) is not None:
        return v.carry
    wi = window_id(v) if isinstance(v, Iv) else None
    return (wi,) if wi is not None else ()


def carry_union(*vals):
    """The unknown days of several operands, in order, each once."""
    out = []
    seen = set()
    for v in vals:
        if isinstance(v, Iv):
            for w in iv_carry(v):
                if w[0] not in seen:
                    seen.add(w[0])
                    out.append(w)
    return tuple(out)


def carry_hole(h, *vals, ids=None):
    """h, recorded as carrying the unknown days of vals (window values), or ids ((id, label, days) triples)."""
    ws = tuple(ids) if ids is not None else carry_union(*vals)
    if ws:
        for q in h.qs:
            # one question's text may come from two windows (a shifted window prints as another: STOP-REPORT 4 of
            # T's re-run, i2's qs), so it carries the days of each
            old = CARRY.get(q, ())
            CARRY[q] = old + tuple(w for w in ws if w[0] not in set(x[0] for x in old))
    return h


def carried(v):
    """The unknown days an answer carries: its holes' and its window values', each once (L §4.4)."""
    out = []
    seen = set()

    def add(ws):
        for w in ws:
            if w[0] not in seen:
                seen.add(w[0])
                out.append(w)

    def walk(x, depth=0):
        if depth > 50:
            return
        if isinstance(x, Hole):
            for q in sorted(x.qs, key=repr):
                add(CARRY.get(q, ()))
        elif isinstance(x, Iv):
            add(iv_carry(x))
        elif isinstance(x, (tuple, list, frozenset, set)):
            for y in x:
                walk(y, depth + 1)
        elif hasattr(x, 'carry_vals'):
            for y in x.carry_vals():
                walk(y, depth + 1)
    walk(v)
    return out


def window_id(v):
    """A window's identity: its row (or its written text), its label and its days (the label is the name a
    register line prints, L §8.2 `unknown day:`)."""
    if not isinstance(v.lo, datetime.date):
        return None
    days = [v.lo + datetime.timedelta(days=i) for i in range((v.hi - v.lo).days + 1)]
    if v.origin:
        return ('row',) + tuple(str(x) for x in v.origin), str(v.origin[1]), days, v.window_text()
    return ('src', v.src), str(v.src), days, v.window_text()


def imprecise_hole(v, use, label=None):
    """The HOLE-IMPRECISE of a window value v for a use: "one question per unknown day" (L §8.4's row; tally 2.2.1
    R21), each naming its own window and carrying its own day; a read's own window is one question, as before."""
    ws = iv_carry(v)
    if len(ws) > 1:
        return merge(*[carry_hole(Hole([('date within %s not precise enough for %s' % (w[3], use),
                                         label if label is not None else w[1])]), ids=(w,)) for w in ws])
    lab = label if label is not None else (v.origin[1] if v.origin else '')
    return carry_hole(Hole([('date within %s not precise enough for %s' % (v.window_text(), use), lab)]), v)


def _tfmt(v, t):
    if isinstance(v, TallyError):
        return 'refused: %s %s' % (v.code, v.msg)
    if isinstance(v, Hole):
        return fmt_hole(v)
    return fmt_typed(v, t)


def vkey_row(r):
    from .values import vkey
    v = r.val
    if isinstance(v, tuple):
        return repr(v)
    return vkey(v)


def field_holes(v, org, by_field=True):
    """A row's record, a field stated as a hole read as one, named by the field, or in an observed row by the row
    (L §5.3: "or a field of it")."""
    def of(f):
        return '%s.%s' % (org, f) if by_field else org
    out = [(f, field_holes(x, of(f), by_field) if isinstance(x, Rec) else
            Hole([(x[1], of(f))]) if isinstance(x, tuple) and x and x[0] == 'hole' else x) for f, x in v.fields]
    return Rec(out) if any(y is not x for (_, y), (_, x) in zip(out, v.fields)) else v


def fmt_rowval(r, t):
    v = r.val
    if isinstance(v, tuple):
        return '?'
    return fmt_typed(field_holes(v, '', False) if isinstance(v, Rec) else v, t)


def thing_owners(m, t):
    """The members whose things t is (L §6.1): the owners of the versions that enter it, of its name, and of the places
    joined into it; None for a thing every member has (a currency, an unowned prelude thing)."""
    from .joint import owner_deep
    J = getattr(m, 'joint', None)
    cache = m.__dict__.setdefault('_thing_owners', {})
    if t.name in cache:
        return cache[t.name]
    owners = set(owner_deep(e.version.id) for e in t.entries if getattr(e, 'version', None) is not None)
    if SEP_CHAR in t.name:
        owners.add(owner_deep(t.name))
    for (o, n, out) in (J.groups.get(t.name, ()) if J is not None else ()):
        owners.add(o)
    if not owners or owners == {''}:
        owners = None if not owners else owners
    cache[t.name] = owners
    return owners


SEP_CHAR = '\ue0b7'  # joint.SEP


def member_owns(m, b, t):
    """Whether a binding b over a kind holds thing t: a binding inside a member ranges over that member's things only
    (L §6.1, OQ-5)."""
    ow = getattr(b, '_owner', None)
    if ow is None:
        return True
    from .joint import owns
    owners = thing_owners(m, t)
    return owners is None or any(owns(ow, o) for o in owners)


def move_owner(x):
    """The member whose movement x is ('' for the joint model's own; the innermost one of a nested member)."""
    from .joint import owner_deep as owner_of
    mv = getattr(x, 'move', None)
    if mv is not None and getattr(mv, 'id', None):
        return owner_of(mv.id)
    row = getattr(x, 'row', None)
    if row is not None and getattr(row, 'inf', None) is not None:
        return owner_of(row.inf.id)
    inst = getattr(x, 'inst', None)
    if inst is not None:
        return move_owner(inst)
    xid = getattr(x, 'id', '') or ''
    if xid.startswith('pads:'):
        return owner_of(xid[5:].split(':', 1)[0])
    return owner_of(xid)


def member_moves(m, b, x):
    """Whether a binding b over an event kind holds movement x: inside a member, that member's movements only (L
    §6.1, OQ-5: a member's items mean what they mean alone)."""
    ow = getattr(b, '_owner', None)
    if ow is None:
        return True
    from .joint import owns
    return owns(ow, move_owner(x))


class HoleSignal(Exception):
    """Raised inside a read to return a hole at once (an imprecise visibility)."""

    def __init__(self, hole):
        Exception.__init__(self)
        self.hole = hole


class OutKey:
    """A key arithmetic result outside its index: RUN-KEY where it stands in a key position."""

    def __init__(self, index, text, value):
        self.index = index
        self.text = text
        self.value = value

    def key(self):
        return ('outkey', self.index, self.text)


def same_value(a, b):
    """Equal as values: two numbers of one quantity are equal whatever their int or money mark."""
    if isinstance(a, Num) and isinstance(b, Num):
        f = U.conv(a.u, b.u)
        return f is not None and a.q * f == b.q and a.rate == b.rate
    return vkey(a) == vkey(b)


def list_nodes(dom):
    """The written keys of a key list's domain, a declaration's or a binding's."""
    return dom[2] if len(dom) > 2 and isinstance(dom[2], (list, tuple)) else dom[1]


class ListKey:
    """A key of a key-list binding whose index no key position fixed."""

    def __init__(self, text, node):
        self.text = text
        self.node = node
        self.name = text

    def key(self):
        return ('listkey', self.text)


class IRef:
    def __init__(self, kind, id):
        self.kind = kind
        self.id = id

    def key(self):
        return ('iref', self.kind, self.id)


class BandRowRef:
    def __init__(self, table, row, origin):
        self.table = table
        self.row = row
        self.origin = origin
        self.version = table.version
        self.val = None
        self.sid = '%s:%s %s' % (table.version.id, origin, interval_text(row))
        self.locator = row.locator


def interval_text(r):
    def e(x, inf):
        if x is None:
            return inf
        if isinstance(x, Fraction):
            return fmt_q(x)
        if hasattr(x, 'orig'):
            return key_text(x.orig) if not isinstance(x.orig, Period) else fmt(x.orig)
        return str(x)
    return '%s%s, %s%s' % ('[' if r.lo_closed else '(', e(r.lo, '-inf'), e(r.hi, 'inf'), ']' if r.hi_closed else ')')


def band_x(x, m=None):
    x = one_day(x)
    if isinstance(x, Iv):
        # a band's argument isn't on L §4.4's list: a ranged one is the hole (tally 2.3, C-5)
        raise HoleSignal(imprecise_hole(x, 'a band argument'))
    if isinstance(x, Num):
        return x.q
    if isinstance(x, datetime.date):
        return x
    if isinstance(x, (Period, Key)):
        from .loader import order_key
        return order_key(x, m)
    raise refuse('LOAD-UNIT', 'a band argument %s' % fmt(x))


def one_day(v):
    """A window of one day is that day (tally 2.1.7 R3, L §4.4; F3)."""
    if isinstance(v, Iv) and not order_lt(v.lo, v.hi) and \
            not order_lt(v.hi, v.lo):
        return v.lo
    return v


def order_lt(a, b):
    if isinstance(a, Num) and isinstance(b, Num):
        return a.q < b.q
    if isinstance(a, datetime.date) and isinstance(b, datetime.date):
        return a < b
    if isinstance(a, Period) and isinstance(b, Period):
        return a.start < b.start
    return False


def range_open(e, benv):
    """A stepped range's end or step e reads an earlier key that isn't known here."""
    from .node import walk
    return e is not None and any(x.k == 'name' and getattr(x, '_r', None) and x._r[0] == 'var' and x._r[1] not in benv
                                 for x in walk(e))


def pin_inside(p, q):
    """p's keys are q's or lie inside them at every position (a key inside *)."""
    if q.keys is None:
        return True
    if p.keys is None:
        return False
    return all(qk is None or pk == qk for pk, qk in zip(p.keys, q.keys))


def fields_of(n, asked):
    """n is about to be evaluated for the field asked, (path, whole): the path of names under n, and whether the rest of
    the record is compared too (a branch of an open `if`); None where its whole value is taken. Each form that passes a
    record on (brackets, an if, an as if) marks what it evaluates in turn."""
    if asked is not None or getattr(n, '_fieldof', None) is not None:
        n._fieldof = asked


def sound(v):
    """v, read as a whole: a record that holds a refused field is refused."""
    if isinstance(v, Rec):
        e = refused_field(v)
        if e is not None:
            raise e
    return v


def equal_but_refused(a, b):
    """The one value of two that are equal but for fields refused in either, which it holds refused; None if none is."""
    if isinstance(a, TallyError) or isinstance(b, TallyError):
        return a if isinstance(a, TallyError) else b
    if isinstance(a, Rec) and isinstance(b, Rec) and [f for f, _ in a.fields] == [f for f, _ in b.fields]:
        out = [(f, equal_but_refused(x, y)) for (f, x), (_, y) in zip(a.fields, b.fields)]
        return None if any(v is None for _, v in out) else Rec(out)
    if not same_value(a, b):
        return None
    if isinstance(a, Num) and isinstance(b, Num) and (a.enc is not None or b.enc is not None):
        # neither branch is decided, so the real value may be either's (L §7.3)
        x, y = enc_of(a), enc_of(b)
        enc = x if x[0] is None else y if y[0] is None else (min(x[0], y[0]), max(x[1], y[1]))
        return Num(a.q, a.u, money=a.money, isint=a.isint, rate=a.rate, enc=enc)
    return a


def refused_field(rec):
    for f, b in rec.fields:
        e = refused_field(b) if isinstance(b, Rec) else b if isinstance(b, TallyError) else None
        if e is not None:
            return e
    return None


def in_list(eq, members):
    """`x in [e1, …]`, eq(e) telling whether x equals the member e: decided as `any` is (L §5.11 Logic), true where one
    is equal, whatever the others are, else the first refusal, else the hole."""
    holes, first = [], None
    for e in members:
        try:
            t = eq(e)
        except Refusal as r:
            first = first or r
            continue
        if t is True:
            return True
        if isinstance(t, Hole):
            holes.append(t)
    if first is not None:
        raise first
    return merge(*holes) if holes else False


def merge(*vals):
    # an operation that met a hole: under partial, a plain hole (L §5.18 Partial answers)
    qs = set()
    for v in vals:
        if isinstance(v, Hole):
            qs |= v.qs
    return Hole(qs, False)


DIGIT_CAP = 4096
DIGIT_LIMIT = 10 ** DIGIT_CAP     # a value with more than 4 096 decimal digits is at least this


def check_digits(q):
    """RUN-DIGITS: an exact value capped at 4 096 decimal digits (L §7.1)."""
    if abs(q.numerator) >= DIGIT_LIMIT or q.denominator >= DIGIT_LIMIT:
        raise refuse('RUN-DIGITS', 'a value passes 4 096 digits; round where the law rounds')



def coerce_flex(v, t, vals, n):
    if t.k != 'flex' or not isinstance(v, Num):
        return v
    for o in vals:
        if isinstance(o, Num) and o is not v and (o.u or o.money):
            return Num(v.q, o.u, money=o.money, rate=o.rate, enc=v.enc)
    return v


def round_mode(x, mode):
    """The integer multiple the mode chooses (L §7.2)."""
    import math
    fl = math.floor(x)
    ce = math.ceil(x)
    if fl == ce:
        return Fraction(fl)
    if mode == 'down':
        return Fraction(fl if x > 0 else ce)
    if mode == 'up':
        return Fraction(ce if x > 0 else fl)
    if mode == 'floor':
        return Fraction(fl)
    if mode == 'ceil':
        return Fraction(ce)
    frac = x - fl
    half = Fraction(1, 2)
    if frac < half:
        return Fraction(fl)
    if frac > half:
        return Fraction(ce)
    if mode == 'half-up':
        return Fraction(ce if x > 0 else fl)
    if mode == 'half-down':
        return Fraction(fl if x > 0 else ce)
    if mode == 'half-even':
        return Fraction(fl if fl % 2 == 0 else ce)
    raise refuse('LOAD-UNIT', '%s is not a rounding mode' % mode)


def keyless_zero(x):
    """A 0 in a unit kind K with no key, as a fill's taken of a pair it never matched is: its unit names K itself."""
    return x.q == 0 and any(n in UNIT_KIND_KEYS.values() for n, e in (x.u or ()))


def adopt_key(z, other):
    """L §3.2: "A 0 with no key (a bare 0, a sum over no keys, a fill's taken of a pair it never matched) takes the key
    of what it meets": each unit kind K in z's unit becomes the key of K in other's unit."""
    u = []
    for n, e in z.u:
        if n in UNIT_KIND_KEYS.values():
            ks = [k for k, f in (other.u or ()) if UNIT_KIND_KEYS.get(k) == n]
            if len(ks) == 1:
                n = ks[0]
        u.append((n, e))
    return Num(0, tuple(u), money=z.money, isint=z.isint, rate=z.rate)


def cancel_kind(u):
    """A product or quotient of a keyless 0 (its unit names a unit kind K) and a quantity in a key k of K: the 0 takes
    k, so K^e and k^-e cancel (L §3.2)."""
    u = list(u)
    for i, (n, e) in enumerate(u):
        if n in UNIT_KIND_KEYS.values():
            for j, (k, f) in enumerate(u):
                if UNIT_KIND_KEYS.get(k) == n and f == -e:
                    return cancel_kind(tuple(x for t, x in enumerate(u) if t not in (i, j)))
    return tuple(u)


def arith(op, a, b, rt, lt, rtt):
    """Exact arithmetic on numbers (L §3.2, §7.1); rt is the static result type."""
    if not isinstance(a, Num) or not isinstance(b, Num):
        raise refuse('LOAD-UNIT', '%s %s %s' % (fmt(a), op, fmt(b)))
    if op in '+-':
        if keyless_zero(a) and not keyless_zero(b):
            a = adopt_key(a, b)
        elif keyless_zero(b) and not keyless_zero(a):
            b = adopt_key(b, a)
    if lt is not None and lt.k == 'flex':
        a = Num(a.q, b.u, money=b.money, isint=b.isint, rate=b.rate) if op in '+-' else Num(a.q, (), isint=True)
    if rtt is not None and rtt.k == 'flex':
        b = Num(b.q, a.u, money=a.money, isint=a.isint, rate=a.rate) if op in '+-' else Num(b.q, (), isint=True)
    if op in '+-':
        if a.rate or b.rate:
            if a.u != b.u:
                raise refuse('LOAD-UNIT', 'rates of different periods: %s %s %s' % (fmt(a), op, fmt(b)))
        f = U.conv(b.u, a.u) if a.u != b.u else Fraction(1)
        if f is None:
            if not a.u and a.q == 0:
                a, f = Num(0, b.u), Fraction(1)
            elif not b.u and b.q == 0:
                f = Fraction(1)
            else:
                kc = key_clash(a, b)
                if kc is not None:
                    raise kc
                raise refuse('LOAD-UNIT', '%s and %s have different units' % (fmt(a), fmt(b)))
        q = a.q + b.q * f if op == '+' else a.q - b.q * f
        u = a.u
    elif op == '*':
        u, f = U.mul(a.u, b.u)
        q = a.q * b.q * f
        if keyless_zero(a) or keyless_zero(b):
            u = cancel_kind(u)
    else:
        if b.q == 0:
            raise refuse('RUN-DIV', 'division by zero')
        u, f = U.div(a.u, b.u)
        q = a.q / b.q * f
        if keyless_zero(a):
            u = cancel_kind(u)
    check_digits(q)
    e = enc_arith(op, a, b, f) if (a.enc is not None or b.enc is not None) else None
    k = rt.k if rt is not None else 'num'
    if k == 'money':
        return Num(q, u if u else ((rt.cur, 1),), money=True, enc=e)
    if k == 'int':
        return Num(q, (), isint=True, enc=e)
    if k == 'rate' or (op in '+-' and a.rate and b.rate):
        # rate ± rate of one period is a rate, 0 included: `r - r` prints `0 /year` (L §3.3, §2.4; tally 2.3.1 R4)
        return Num(q, a.u if a.rate else b.u, rate=True, enc=e)
    if k == 'dyn' and (a.money or b.money) and len(u) == 1 and u[0][1] == 1 and u[0][0] in CURRENCIES and \
            not (op in '+-' and not (a.money and b.money) and (b if a.money else a).q != 0):
        # a quantity of a unit known only at run (a leg of unit any): money stays money (L §3.2), but money with
        # num CUR gives num CUR (L §3.2's table; tally 2.2.1 234.1)
        return Num(q, u, money=True, enc=e)
    return Num(q, u, enc=e)


# -- the error bound (L §7.3): interval arithmetic over the enclosures of rounded values ------------

def enc_of(x, u=None):
    """The enclosure of a Num (a point when it rests on no rounded transcendental), in unit u."""
    e = x.enc if x.enc is not None else (x.q, x.q)
    if u is not None and u != x.u and e[0] is not None:
        f = U.conv(x.u, u)
        if f is not None:
            e = (e[0] * f, e[1] * f)
    return e


def enc_neg(e):
    if e is None:
        return None
    if e[0] is None:
        return e
    return (-e[1], -e[0])


def enc_abs(e):
    if e is None or e[0] is None:
        return e
    lo, hi = e
    if lo >= 0:
        return e
    if hi <= 0:
        return (-hi, -lo)
    return (Fraction(0), max(-lo, hi))


def enc_pow(e, k):
    from .hulls import whole_power
    return e if e is None else whole_power(e, k)


def enc_arith(op, a, b, f):
    ea = a.enc if a.enc is not None else (a.q, a.q)
    eb = b.enc if b.enc is not None else (b.q, b.q)
    if ea[0] is None or eb[0] is None:
        return (None, None)
    if op == '+':
        return (ea[0] + eb[0] * f, ea[1] + eb[1] * f)
    if op == '-':
        return (ea[0] - eb[1] * f, ea[1] - eb[0] * f)
    if op == '*':
        ps = [x * y * f for x in ea for y in eb]
        return (min(ps), max(ps))
    if eb[0] <= 0 <= eb[1]:
        return (None, None)
    ps = [x / y * f for x in ea for y in eb]
    return (min(ps), max(ps))


# -- partial answers (L §5.18 Partial answers) --------------------------------------------------

# the operations a partial answer can't see through (L §5.18 Partial answers): a rounding, min, max, a band, a comparison
_PLAIN_CALLS = frozenset(('round', 'min', 'max', 'abs', 'pow', 'marginal', 'band_lo'))
_PLAIN_AGGS = frozenset(('min', 'max', 'argmin', 'argmax', 'count', 'all', 'any'))


def lin_passes(n):
    """The forms that pass a value on unchanged (L §5.18; tally 2.1.8 R15): a read of a number (an input, a def, a
    binding), a field, a taken branch, a carried read. Any other form returns its own linear form or none."""
    k = n.k
    if k in ('paren', 'if', 'lastx'):
        return True
    if k in ('name', 'index', 'field'):
        # a number of a unit known only at run (`dyn`: a leg's amount, `t.cash.amount`) passes as one known at load
        # (gate_a3 b8)
        t = getattr(n, '_t', None)
        return t is not None and t.k in ('money', 'num', 'int', 'flex', 'rate', 'dyn')
    return False


def plain_node(n):
    k = n.k
    if k in ('cmp', 'not', 'and', 'or', 'in'):
        return True
    if k == 'call':
        r = getattr(n, '_r', None)
        if r is not None and r[0] in ('band', 'memberband'):
            return True
        return getattr(n, 'name', None) in _PLAIN_CALLS
    if k == 'agg':
        return n.fn in _PLAIN_AGGS
    return False


def lin_of(v):
    if isinstance(v, Hole):
        if v.lin is False:
            # a plain hole (L §5.18)
            return None
        if v.lin is not None:
            return v.lin
        if len(v.qs) == 1:
            atom = list(v.qs)[0]
            return (None, ((atom, Num(1, (), isint=True)),))
        return None
    return (v, ())


def lin_add(a, b, sign=1):
    ka, ta = a
    kb, tb = b
    if ka is None:
        k = kb if sign == 1 or kb is None else Num(-kb.q, kb.u, money=kb.money, isint=kb.isint, enc=enc_neg(kb.enc))
    elif kb is None:
        k = ka
    else:
        k = arith('+' if sign == 1 else '-', ka, kb, None, None, None)
        if ka.money and kb.money:
            k = Num(k.q, k.u, money=True, enc=k.enc)
    terms = dict(ta)
    for atom, c in tb:
        c2 = c if sign == 1 else Num(-c.q, c.u, isint=c.isint, enc=enc_neg(c.enc))
        if atom in terms:
            t = terms[atom]
            terms[atom] = Num(t.q + c2.q, t.u, isint=t.isint and c2.isint,
                              enc=enc_arith('+', t, c2, 1) if t.enc is not None or c2.enc is not None else None)
        else:
            terms[atom] = c2
    return (k, tuple(sorted(terms.items(), key=lambda x: x[0])))


def lin_scale(l, s, div=False):
    k, ts = l
    def sc(x):
        if div:
            if s.q == 0:
                raise refuse('RUN-DIV', 'division by zero')
            return arith('/', x, s, None, None, None)
        return arith('*', x, s, None, None, None)
    def money(x, y):
        # money times a whole number stays money, printed with its minor unit's digits (L §2.4; tally 2.1.8 R9, the
        # gate's rest 3): a known part and a coefficient alike
        y2 = sc(x)
        if not div and ((x.money and s.isint) or (x.isint and s.money)):
            return Num(y2.q, y2.u, money=True, enc=y2.enc)
        return y2
    k2 = None if k is None else money(k, s)
    return (k2, tuple((atom, money(c, s)) for atom, c in ts))


def in_range(op, a, b):
    """a op b where one of them is a range that keeps its sum (ranges.arith), else None."""
    if not (hasattr(a, 'limits') or hasattr(b, 'limits')):
        return None
    from .ranges import arith as range_arith
    return range_arith(op, a, b)


def lin_bin(op, a, b, n):
    qs = set()
    for v in (a, b):
        if isinstance(v, Hole):
            qs |= v.qs
    if any(not isinstance(v, (Hole, Num)) for v in (a, b)):
        # a day, a period or a key is no coefficient's operand (L §5.18; tally 2.1.8 R15)
        return Hole(qs, False)
    la, lb = lin_of(a), lin_of(b)
    if la is None or lb is None:
        return Hole(qs, False)
    if op in '+-':
        return Hole(qs, lin_add(la, lb, 1 if op == '+' else -1))
    if op == '*':
        if isinstance(a, Hole) and isinstance(b, Hole):
            return Hole(qs, False)
        known, l = (b, la) if isinstance(a, Hole) else (a, lb)
        if not isinstance(known, Num):
            return Hole(qs, False)
        return Hole(qs, lin_scale(l, known))
    if op == '/':
        if isinstance(b, Hole):
            return Hole(qs, False)
        if not isinstance(b, Num):
            return Hole(qs, False)
        return Hole(qs, lin_scale(la, b, div=True))
    return Hole(qs, False)


def _ntxt(n):
    from .check import _txt
    try:
        return _txt(n)
    except Exception:
        return n.k


def env_txt(n, env):
    """The expression n as written, each variable a binding gave in env printed as its key's value (L §8.1: "with the
    item and keys each came from"; tally 2.2.1, 235.6): `rent[2026-02]`, never `rent[m]`."""
    from .node import walk as nodes
    hit = [x for x in nodes(n) if x.k == 'name' and getattr(x, 'id', None) in (env or {})]
    old = [x.id for x in hit]
    try:
        for x in hit:
            x.id = key_text(env[x.id])
        return _ntxt(n)
    finally:
        for x, i in zip(hit, old):
            x.id = i


from . import eval2 as _eval2  # noqa: E402
_eval2.install(Engine)
from . import courses as _courses  # noqa: E402
_courses.install(Engine)
from . import moves as _moves  # noqa: E402
from . import walk as _walk  # noqa: E402
from . import mreads as _mreads  # noqa: E402
_moves.install(Engine)
from . import openpay as _openpay  # noqa: E402
_openpay.bind(Engine)
_walk.install(Engine)
_mreads.install(Engine)
from . import resid as _resid  # noqa: E402
_resid.install(Engine)
from . import partswalk as _partswalk  # noqa: E402
_partswalk.install(_walk.Walk, Engine)
