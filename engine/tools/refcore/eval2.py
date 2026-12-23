"""Writer 2's evaluation, installed into evaluate.Engine.

`to u` and the transcendentals with their error bound (L §7.3), the rate built-ins (L §3.3),
distributions and random facts (L §5.16: samples, paths, closed forms, sample pins), the
statistics over paths, `crps` (L §5.15).  Each `m_<name>` function becomes the method `<name>`.
"""
import datetime
from fractions import Fraction

from . import units as U
from . import reals as R
from . import dists as D
from . import hulls as H
from .node import walk as _walk
from .errors import TallyError, Refusal, LoadError, Unspecified, NotYet, load_now, RandomLine, ZeroFactor, at_run
from .values import Num, Money, Hole, Key, Code, Special, NONE, NEVER, fmt, fmt_q, fmt_typed, CURRENCIES, Mv, Thing
from .dates import Period, last_day


def install(E):
    for name, fn in list(globals().items()):
        if name.startswith('m_'):
            setattr(E, name[2:], fn)
    E.xsub = None
    E.ask_paths = None
    E.path_cache = None


def _ev():
    from . import evaluate
    return evaluate


def refuse(code, msg):
    return at_run(code, msg)


def strip(n):
    while n.k == 'paren':
        n = n.e
    return n


PERIOD_MONTHS = {'year': 12, 'quarter': 3, 'month': 1}


# -- reals -----------------------------------------------------------------------------------------

def real_bounds(x):
    """Rigorous rational bounds of a real."""
    if x.ex is not None:
        return x.ex, x.ex
    W = 96
    while W <= R.CAP:
        try:
            return x.bounds(W)
        except R.Undecided:
            W *= 2
    raise refuse('RUN-UNDECIDED', '%s not decided within the precision cap' % x.name)


def real_affine(x, a, b):
    """a * x + b for a real x and rationals a, b."""
    a = Fraction(a)
    b = Fraction(b)
    ex = x.ex * a + b if x.ex is not None else None
    G = 8 + max(abs(a.numerator).bit_length() - a.denominator.bit_length(), 0)

    def f(W):
        V = W + G
        iv = x.enclose(V)
        iv = R.imulq(iv, a)
        iv = R.iadd(iv, R.fi(b, V))
        return iv[0] >> G, -((-iv[1]) >> G)
    return R.Real(f, ex, x.name)


def widened(v, x, step):
    """The enclosure of a value correctly rounded to step: [v - u/2, v + u/2], or none when the exact
    value is a rational on the cell edge, detected exactly (L §7.3)."""
    if x is not None and x.ex is not None and x.ex == v:
        return None
    return (v - step / 2, v + step / 2)


# -- expression substitution (the coefficients of an affine form) ------------------------------------

def m_ev_sub(self, node, env, ctx, subs):
    old = self.xsub
    d = dict(old) if old else {}
    d.update(subs)
    self.xsub = d
    try:
        return self.ev(node, env, ctx)
    finally:
        self.xsub = old


# -- to u --------------------------------------------------------------------------------------------

def m_step_value(self, unode, env, ctx, vu):
    """The step of `to u` in the value's unit vu (L §7.1 precision steps)."""
    if unode.k == 'num' and getattr(unode, '_val', None) is not None:
        return Fraction(unode._val)
    v = self.ev(unode, env, ctx)
    if isinstance(v, Hole):
        return v
    if not isinstance(v, Num):
        raise refuse('LOAD-UNIT', 'the step of to is %s' % fmt(v))
    if v.q <= 0:
        raise refuse('RUN-DOMAIN', 'to %s: a step that is not positive' % fmt(v))
    if not v.u:
        return v.q
    f = U.conv(v.u, vu)
    if f is None:
        raise refuse('LOAD-UNIT', 'to %s: the step and the value (%s) have different units' % (fmt(v), U.fmt(vu)))
    return v.q * f


def m_e_to(self, n, env, ctx):
    """A `to u`; under explain, one inside an expression is a cause of its own (L §5.18 Explanation order)."""
    if not (self.tracing and self.trace_stack) or n._form == 'dist' or id(n) in self.trace_whole:
        return self.to_value(n, env, ctx)
    from .evaluate import TraceNode
    from .check import whole_txt
    from .node import walk as nodes
    tn = TraceNode('to', whole_txt(n))
    tn._t = getattr(n, '_t', None)
    # the same step under the same names in one world is one cause, met again
    names = {x.id for x in nodes(n) if x.k == 'name'}
    tn.ident = ('to', tn.label, tuple(sorted((k, fmt(v)) for k, v in env.items() if k in names)), ctx.key())
    self.trace_stack[-1].children.append(('node', tn))
    self.trace_stack.append(tn)
    try:
        tn.value = self.to_value(n, env, ctx)
    except TallyError as e:
        tn.value = e
        raise
    finally:
        self.trace_stack.pop()
    return tn.value


def m_to_value(self, n, env, ctx):
    inner = strip(n.e)
    form = n._form
    if form == 'dist':
        d = self.ev(inner, env, ctx)
        if isinstance(d, Hole):
            return self.step_first(d, n, env, ctx)
        step = self.step_value(n.unit, env, ctx, d.unit)
        if isinstance(step, Hole):
            return step
        return d.with_step(step)
    if form == 'call':
        return self.trans_call(inner, self.call_args(inner, env, ctx), n, ctx, env)
    if form == 'distfn':
        return self.e_distfn(inner, env, ctx, to=n)
    if form == 'query':
        return self.e_query_random(inner, env, ctx, to=n)
    if form == 'crps':
        return self.e_crps(inner, env, ctx, to=n)
    raise NotYet('to u on %s' % form, n.loc)


def step_text(u):
    """A step written as a power of ten, as it is written (L §2.4); None for another."""
    return u.text if u.k == 'num' and getattr(u, 'step', False) else None


def m_round_real(self, x, to, env, ctx, uo, what, over=None):
    """A real correctly rounded to the step of `to` (L §7.3), with its interval. over: where an argument carries an
    interval, a function that gives the points of the hull over them, None where some point has no value."""
    if to is None:
        if x.ex is None:
            raise refuse('RUN-DOMAIN', '%s needs to u' % what)
        return Num(x.ex, uo, enc=over and hull_of(over(), None))
    step = self.step_value(to.unit, env, ctx, uo)
    if isinstance(step, Hole):
        return step
    v, _ = R.round_to(x, step, what, step_text(to.unit))
    return Num(v, uo, enc=hull_of(over(), step) if over else widened(v, x, step))


def hull_of(points, step):
    return H.UNB if points is None else H.settled(points, step)


def iv(v, u=None):
    """The interval of a number, one point for an exact one."""
    return _ev().enc_of(v, u)


def m_trans_call(self, n, vals, to, ctx, env=None):
    """A transcendental built-in: exp, ln, sqrt, pow, periodic, factor, accrue (L §7.3, §3.3)."""
    name = n.name
    h = self.known_first(vals, self.builtin_checks(name, vals), n, env)
    if h:
        return self.step_first(h, to, env, ctx)
    from .values import Iv
    # off L §4.4's list: a ranged argument is the hole (tally 2.3)
    vals = self.off_list(name, *vals)
    vals = vals if isinstance(vals, list) else [vals]
    idx = [i for i, v in enumerate(vals) if isinstance(v, Num)]

    def at(qs):
        args = list(vals)
        for i, q in qs.items():
            v = vals[i]
            args[i] = Num(q, v.u, money=v.money, isint=v.isint, rate=v.rate)
        return self.real_of_call(n, name, args)
    x, uo = at({i: vals[i].q for i in idx})
    if name == 'pow' and to is None and vals[1].q.denominator != 1:
        # a power that isn't whole needs its step, a root that comes out exact too (L §7.3)
        raise refuse('RUN-DOMAIN', 'pow needs to u: write pow(x, h) to u')
    ranged = any(vals[i].enc is not None for i in idx)
    return self.round_real(x, to, env, ctx, uo, name, (lambda: self.call_over(n, name, vals)) if ranged else None)


def m_call_over(self, n, name, vals):
    """The points of a built-in's hull over its arguments' intervals (L §7.3), None where some point has no value.
    exp, ln and sqrt rise; a power is at its corners (hulls.powers); a rate built-in is such a power, its base rising
    in the rate, and an accrued amount the principal's ends times the growth's."""
    e = iv(vals[0])
    if e[0] is None:
        return None
    if name in ('exp', 'ln', 'sqrt'):
        if name == 'ln' and e[0] <= 0 or name == 'sqrt' and e[0] < 0:
            return None
        return [{'exp': R.real_exp, 'ln': R.real_ln, 'sqrt': R.real_sqrt}[name](x) for x in sorted(set(e))]
    if name == 'pow':
        return H.powers(e, iv(vals[1]))
    r, c = (vals[1] if name == 'accrue' else vals[0]), vals[-1]
    re = iv(r)
    if re[0] is None or c.word == 'discount' and re[0] <= 1 <= re[1]:
        return None
    if name == 'accrue':
        t = self.dcf_q(vals[2], vals[3], vals[4])
        m = Fraction(c.n) if c.word == 'nominal' else 1
        parts = [('lin', x * t) if c.word == 'simple' else ('pow', 1 + x / m, m * t) for x in re]
    else:
        P = n.args[1 if name == 'periodic' else 2]._period
        parts = [self.rate_parts(Num(x, r.u, rate=True), P, c, name) for x in re]
    base = tuple(p[1] for p in parts)
    if base[0] > base[1]:
        base = base[::-1]
    t = (Fraction(1), Fraction(1)) if parts[0][0] == 'lin' else (Fraction(parts[0][2]),) * 2
    if name == 'factor':
        ke = iv(vals[1])
        if ke[0] is None:
            return None
        return H.powers(H.plus(base, (1, 1)) if parts[0][0] == 'lin' else base, H.times(t, ke))
    grown = [R.const(x) for x in base] if parts[0][0] == 'lin' else H.powers(base, t)
    if grown is None:
        return None
    if parts[0][0] == 'pow':
        grown = [real_affine(H.real(g), 1, -1) for g in grown]
    if name == 'periodic':
        return grown
    return [real_affine(g, p, 0) for g in grown for p in e]


def m_real_of_call(self, n, name, args):
    if name == 'exp':
        return R.real_exp(args[0].q), ()
    if name == 'ln':
        return R.real_ln(args[0].q), ()
    if name == 'sqrt':
        x = args[0]
        return R.real_sqrt(x.q), U.make([(b, e // 2) for b, e in x.u])
    if name == 'pow':
        x, k = args
        if k.q.denominator == 1 and x.u:
            return R.real_pow(x.q, k.q), U.power(x.u, int(k.q))
        return R.real_pow(x.q, k.q), ()
    if name == 'periodic':
        r, _, c = args
        return self.periodic_real(r, n.args[1]._period, c, None), ()
    if name == 'factor':
        r, k, _, c = args
        return self.periodic_real(r, n.args[2]._period, c, k), ()
    if name == 'accrue':
        return self.accrue_real(*args), (args[0].u if not args[0].isint else ())
    raise NotYet(name, n.loc)


# -- rates (L §3.3) ------------------------------------------------------------------------------------

def m_rate_parts(self, r, P, c, what):
    """periodic(r, P, c) as ('lin', value) or ('pow', base, exponent): the rate per period P is value,
    or base^exponent - 1."""
    if not isinstance(r, Num) or not r.rate:
        raise refuse('LOAD-UNIT', '%s: %s is not a rate' % (what, fmt(r)))
    per = U.period_of(r.u)
    if per is None:
        raise refuse('LOAD-UNIT', '%s: %s states no period' % (what, fmt(r)))
    if P == 'day' or per == 'day':
        if not (P == 'day' and per == 'day'):
            # "LOAD-UNIT where load sees the rate's period, RUN-DOMAIN otherwise" (L §3.3, round 6)
            raise refuse('RUN-DOMAIN', '%s: a %s rate over a %s: a day\'s share of a longer period is a day count '
                         '(dcf), never a default (L §3.3)' % (what, per, P))
        t = Fraction(1)
    else:
        t = Fraction(PERIOD_MONTHS[P], PERIOD_MONTHS[per])
    if not isinstance(c, Code) or c.kind != 'compounding':
        raise refuse('LOAD-UNIT', '%s: %s is not a compounding code' % (what, fmt(c)))
    w = c.word
    rq = r.q
    if w == 'simple':
        return ('lin', rq * t)
    if w == 'effective':
        return ('pow', 1 + rq, t)
    if w == 'discount':
        if rq == 1:
            raise refuse('RUN-DIV', 'division by zero: a rate of discount of 1')
        return ('pow', 1 + rq / (1 - rq), t)
    if w == 'nominal':
        m = Fraction(c.n)
        return ('pow', 1 + rq / m, m * t)
    raise refuse('LOAD-UNIT', '%s: %s is not a compounding code' % (what, w))


def m_periodic_real(self, r, P, c, k):
    """periodic(r, P, c), or factor(r, k, P, c) = (1 + periodic)^k when k is given."""
    what = 'periodic' if k is None else 'factor'
    parts = self.rate_parts(r, P, c, what)
    if k is not None:
        if not isinstance(k, Num) or k.u:
            raise refuse('LOAD-UNIT', 'factor: n is %s' % fmt(k))
        if parts[0] == 'lin':
            return R.real_pow(1 + parts[1], k.q)
        return R.real_pow(parts[1], parts[2] * k.q)
    if parts[0] == 'lin':
        return R.const(parts[1])
    return real_affine(R.real_pow(parts[1], parts[2]), 1, -1)


def m_accrue_real(self, p, r, a, b, dc, c):
    if not isinstance(r, Num) or not r.rate:
        raise refuse('LOAD-UNIT', 'accrue: %s is not a rate' % fmt(r))
    if U.period_of(r.u) != 'year':
        raise refuse('LOAD-UNIT', 'accrue takes a yearly rate, not %s (L §3.3)' % fmt(r))
    y = self.dcf_q(a, b, dc)
    if not isinstance(c, Code) or c.kind != 'compounding':
        raise refuse('LOAD-UNIT', 'accrue: %s is not a compounding code' % fmt(c))
    w = c.word
    rq = r.q
    pq = p.q
    if w == 'simple':
        return R.const(pq * rq * y)
    if w == 'effective':
        return real_affine(R.real_pow(1 + rq, y), pq, -pq)
    if w == 'nominal':
        m = Fraction(c.n)
        return real_affine(R.real_pow(1 + rq / m, m * y), pq, -pq)
    # accrue's row gives simple, effective and nominal m (L §3.3); discount is outside it (L §8.4)
    raise refuse('RUN-DOMAIN', 'accrue under %s: its row states simple, effective and nominal m' % w)


def m_dcf_q(self, a, b, dc):
    """The year fraction from a to b under the day count (L §3.3)."""
    a = self.as_day(a, 'dcf')
    b = self.as_day(b, 'dcf')
    if not isinstance(dc, Code) or dc.kind != 'daycount':
        raise refuse('LOAD-UNIT', 'dcf: %s is not a daycount code' % fmt(dc))
    w = dc.word
    if b < a:
        # L §3.3: "b before a gives the negative of dcf(b, a)"
        return -self.dcf_q(b, a, dc)
    if w == 'act365':
        # L §3.3: "With n the days from a to b, a counted and b not, act365 gives n/365"; the review removed the
        # other day counts ("A text that needs another day count writes a def over the two dates")
        return Fraction((b - a).days, 365)
    raise refuse('LOAD-UNIT', 'dcf: %s is not a daycount code' % w)


def m_as_day(self, v, what):
    from .values import Iv
    if isinstance(v, Iv):
        raise self.imprecise(v, what)
    if isinstance(v, Period) and v.kind == 'day':
        return v.start
    if isinstance(v, datetime.date):
        return v
    if v is NONE:
        raise refuse('RUN-NONE', 'a value is none here: %s' % what)
    raise refuse('LOAD-UNIT', '%s: %s is not a date' % (what, fmt(v)))


def m_c_dcf(self, n, env, ctx):
    vals = self.args(n, env, ctx)
    h = self.known_first(vals, [self.ck_day('dcf'), self.ck_day('dcf'), self.ck_daycount('dcf')], n, env)
    if h:
        return h
    # off L §4.4's list (tally 2.3, C3): its ends never agree, so a ranged argument is the hole
    vals = self.off_list('dcf', *vals)
    return Num(self.dcf_q(*vals), ())


def m_call_args(self, n, env, ctx):
    """A call's arguments; a period word (periodic, factor) stands for itself."""
    return [a._period if getattr(a, '_period', None) else self.ev(a, env, ctx) for a in n.args]


def m_c_exp(self, n, env, ctx):
    return self.trans_call(n, self.call_args(n, env, ctx), None, ctx, env)


m_c_ln = m_c_exp
m_c_sqrt = m_c_exp
m_c_periodic = m_c_exp
m_c_factor = m_c_exp
m_c_accrue = m_c_exp


# -- distributions (L §5.16) -------------------------------------------------------------------------

def m_e_dist(self, n, env, ctx):
    fn = n.fn
    unit = n._unit
    if fn == 'discrete':
        rows, holes = self.weights([n.bind], n.term, env, ctx, 'discrete', lambda ws: refuse(
            'RUN-PARAM', 'discrete parameter w = [%s] is invalid' % ', '.join(ws)))
        if holes:
            return _ev().merge(*holes)
        return D.Dist('discrete', (), (), None, [(e2[n.bind.var], w.q) for e2, x, w in rows],
                      encs=tuple(iv(w) for e2, x, w in rows) if any(w.enc is not None for e2, x, w in rows) else None)

    def inu(v, u):
        if not v.u:
            return v.q
        f = U.conv(v.u, u)
        if f is None:
            raise refuse('LOAD-UNIT', '%s: %s is not of unit %s' % (fn, fmt(v), U.fmt(u) or 'num'))
        return v.q * f
    units = {'normal': (unit, unit), 'uniform': (unit, unit), 'exponential': (U.inv(unit),),
             'gamma': ((), unit)}.get(fn, ((), ()))
    # each parameter read and checked in the order written, whatever the others are (L §8, what an operation decides)
    ps, holes, encs = [], [], []
    for i, a in enumerate(n.args):
        v = self.ev(a, env, ctx)
        if isinstance(v, Hole):
            ps.append(None)
            holes.append(v)
            continue
        self.no_none(v, fn, a, env)
        if not isinstance(v, Num):
            raise refuse('LOAD-UNIT', '%s: %s is not a number' % (fn, fmt(v)))
        ps.append(inu(v, units[i]))
        encs.append(v.enc and iv(v, units[i] if v.u else None))
        D.check_param(fn, i, ps)
    if holes:
        return _ev().merge(*holes)
    return D.Dist(fn, ps, unit, encs=tuple(e or (p, p) for e, p in zip(encs, ps)) if any(encs) else None)


def m_weights(self, binds, node, env, ctx, what, bad, member=None):
    """The weights of `discrete`, `crps` and `prorata` in binding order, a member's value (crps) before its weight:
    [(env, value, weight)] and the holes met. A weight below 0 is refused once it is known and a sum of 0 once all of
    them are, whatever the values and the outcome are (L §8, what an operation decides); bad(texts) is that refusal,
    of the weights as far as they are read, a hole as ?."""
    from .evaluate import enc_of
    rows, holes, open_, below = [], [], False, False

    def read(x, e2):
        v = self.ev(x, e2, ctx)
        if isinstance(v, Hole):
            holes.append(v)
            return v
        self.no_none(v, what, x, e2)
        if not isinstance(v, Num):
            raise refuse('LOAD-UNIT', '%s of %s' % (what, fmt(v)))
        return v
    try:
        mem = list(self.members(binds, env, ctx, refused=True))
        for e2, st in mem:
            if isinstance(st, tuple) and st[0] == 'domainhole':
                return [], [st[1]]
        for e2, st in self.refused_turn(mem, [x for x in (member, node) if x is not None], ctx)[0]:
            if isinstance(st, Hole):
                holes.append(st)
            x = read(member, e2) if member is not None else None
            w = read(node, e2) if node is not None else None
            rows.append((e2, x, w))
            open_ = open_ or isinstance(st, Hole) or isinstance(w, Hole)
            below = below or isinstance(w, Num) and w.q < 0 and not isinstance(st, Hole)
    except TallyError:
        if not below:
            raise
    if node is not None and (below or not open_ and (rows or member is None) and sum(
            enc_of(w.but(), rows[0][2].u)[0] for e2, x, w in rows) <= 0):
        u0 = next((w.u for e2, x, w in rows if isinstance(w, Num)), ())
        raise bad(['?' if isinstance(w, Hole) else fmt_q(enc_of(w.but(), u0)[0]) for e2, x, w in rows])
    return rows, holes


def m_step_first(self, h, to, env, ctx):
    """A hole operand before a `to u`: the step is checked all the same (L §8, what an operation decides)."""
    if to is not None and not (to.unit.k == 'num' and getattr(to.unit, '_val', None) is not None):
        s = self.ev(to.unit, env, ctx)
        if isinstance(s, Num) and s.q <= 0:
            raise refuse('RUN-DOMAIN', 'to %s: a step that is not positive' % fmt(s))
    return h


def m_level_of(self, n, d, env, ctx):
    """A quantile's level, checked once it is known, whatever the distribution d is (L §8): a hole one joins d's."""
    q = self.ev(n.q, env, ctx)
    if isinstance(q, Hole):
        return q
    self.level_none(q, n, env)
    if isinstance(d, Hole):
        x = strip(n.arg)
        if x.k == 'to':
            x = strip(x.e)
        D.check_level(x.fn if x.k == 'dist' else None, q.q)
    return q


def m_address_law(self, info, keys, ctx):
    """The law date a random fact is read at (L §5.16 Order; the horizon)."""
    if hasattr(info, 'rules'):
        at = info.at
        if at is None:
            return None
        if at.k == 'law_expr':
            env = {b.var: self.keyval(k, b.dom) for b, k in zip(info.binds, keys)}
            try:
                v = self.law_value(at.e, env, ctx, info)
            except TallyError:
                return None
            return v if isinstance(v, datetime.date) else None
        return ctx.law
    if info.timeless():
        return None
    return ctx.law


def m_dist_value(self, info, keys, ctx):
    if hasattr(info, 'rules'):
        return self.read_def(info, keys, ctx)
    return self.read_input(info, keys, ctx)


def m_sample_read(self, info, keys, ctx):
    """The sample of a random fact on the path (L §5.16 Samples)."""
    from .model import _kv, key_text
    org = self.origin(info, keys)
    law = self.address_law(info, keys, ctx)
    self.reg(('hz', law))
    unit = info.type.u or ()
    r = ctx.rnd
    proj = r is not None and r[0] == 'proj'
    # a projection from t reads a random amount of a movement dated after t by its clause, whatever its fact's law
    # date: the amount's day decides (L §5.16 Decisions and projections, §5.14.1; #212); another read, by the law date
    mday = r[5] if proj and len(r) > 5 else None
    after = proj and (mday > r[3] if mday is not None else law is not None and law > r[3])
    # on the courses of a decision's own query nothing is the decision's to know: it asks the distribution
    dec = None if self.asking is not None else ctx.decision()
    future = dec is not None and law is not None and law > dec[0]
    upin = None
    # a decision doesn't know what is supposed outside it, in its query, by its projection's clause, or before the
    # outcome's day; what its own rule supposes, in a deeper layer, holds (L §5.16 Pins)
    outside = self.asking if self.asking is not None else dec[1] if future else \
        r[4][1] if after and r[4] is not None else None
    p = self.sample_claim(info, keys, ctx, outside)
    if p is not None:
        if isinstance(p.value, TallyError):
            raise p.value
        self.reg(('pinned sample', p.text))
        if law is not None:
            self.reg(('drawn', law, org, p.layer))
        if p.kind == 'sample':
            v = p.value
            if isinstance(v, Num) and v.u and unit and v.u != unit:
                f = U.conv(v.u, unit)
                v = Num(v.q * f, unit, enc=v.enc)
            elif isinstance(v, Num) and not v.u:
                v = Num(v.q, unit, enc=v.enc)
            return v
        upin = p.value.q
    d = self.dist_value(info, keys, ctx)
    if isinstance(d, Hole):
        return d
    if not isinstance(d, D.Dist):
        raise refuse('LOAD-UNIT', '%s is not a distribution' % org)
    if future and p is None:
        # on a path a decision reads a sample only at a law date on or before its own day (L §5.16)
        raise refuse('RUN-FUTURE', 'a decision on %s reads the sample of %s at %s, after its day' % (dec[0], org, law))
    if upin is None and after:
        # a projection from t reads a fact after t at its random clause's value, the same on every path (L §5.16
        # Decisions and projections); without a clause it is refused
        if r[1] is None and r[4] is not None:
            # L §5.16: a decision's projection with neither a random clause nor a query around the read "is refused:
            # at load where load sees the projection reach the random fact after the decision's day (LOAD-RANDOM),
            # otherwise at the read (RUN-FUTURE)"; L §8.4 `<decision> on <d> reads <x> at <d'> after its day`
            raise refuse('RUN-FUTURE', 'a decision on %s reads %s at %s after its day (a projection from %s with no '
                                       'random clause or query)' % (r[4][0], org, law, r[3]))
        if r[1] is None and ctx.path is None:
            # L §5.16: "An ask line's own projection is no decision: it reads an amount after t by its random clause,
            # by the line's query, or on a path by that path's sample"; with none of them the line is random with no
            # query (L §8.3 LOAD-RANDOM `<projection> reaches random <x> after <t> with no random clause or query`;
            # refcore's load doesn't see which movements a projection reaches, so it refuses at the read)
            raise RandomLine('a projection from %s reaches random %s at %s, after %s, with no random clause or '
                             'query' % (r[3], org, law, r[3]))
    if upin is None and after and r[1] is not None:
        if d.fn == 'discrete':
            if r[1] == 'mean':
                raise refuse('RUN-DOMAIN', 'random at mean of %s, a draw of keys (L §5.16)' % org)
            k, _ = D.quantile(d, r[2])
            return k
        if r[1] == 'mean':
            if D.mean(d).ex is None and d.step is None:
                raise refuse('RUN-DOMAIN', 'random at mean of %s needs its distribution\'s to u' % org)
            return self.mean_num(d)
        return self.sample_value(d, r[2])
    if upin is not None:
        u = upin
    else:
        if ctx.path is None:
            # E §3.1 step 10: "An ask line whose value is random that neither applies a query nor replays a path
            # ... [is] refused (LOAD-RANDOM)"; L §8.3 `<line> is random; apply a query`. refcore's load marks the
            # random cone through moves into the defs, fills and decisions that read the balances they book
            # (check2.random_cone), not into an ask line's own balance read, so such a line is refused at the read;
            # outside a path, a plan or decision whose day reaches a sample refuses only the places it books
            # (moves.eval_inst, walk.dec_bad; E §7 step 1).
            raise RandomLine('the line is random (it reaches the sample of %s); apply a query' % org)
        if ctx.path[0] == 'course':
            order = tuple(self.key_ord(k, b.dom) for b, k in zip(info.binds, keys)) if keys else ()
            from .moves import order_key
            if d.encs is not None:
                self.reg(('approx',))
            if law is not None:
                self.reg(('drawn', law, org, 0))
            return self.course.draw(org, d, (law is not None, law or datetime.date.min, info.id, order_key(order)))
        seed, path = ctx.path
        u = D.uniform_of(org, seed, path)
        if law is not None:
            self.reg(('drawn', law, org, 0))
    v = self.sample_value(d, u)
    if upin is None:
        tx = fmt(Num(v.q, v.u)) if isinstance(v, Num) else fmt(v)
        order = tuple(self.key_ord(k, b.dom) for b, k in zip(info.binds, keys)) if keys else ()
        # the keys' order typed (moves.order_key), so position 2 sorts before 10 (L §8.2 "in canonical order", L §5.16;
        # tally 2.1.6, issue #49: refcore 2.1.5 sorted the order's text, as #33 found for the ledger)
        from .moves import order_key
        self.reg(('sample', (law is not None, law or datetime.date.min, info.id, order_key(order)),
                  '%s = %s (u = %s)' % (org, tx, fmt_q(u))))
    return v


def m_sample_claim(self, info, keys, ctx, outside=None):
    """The sample pin that holds for a random fact's address, or None: a claim of L §4.6 like any other. With outside,
    of the layers deeper than it alone."""
    from .model import _kv
    from .evaluate import SAMPLES
    hits = [p for p in ctx.pins if p.kind in SAMPLES and p.item == info.id and p.layer > (outside or 0) and (
        p.keys is None or all(pk is None or pk == _kv(k) for pk, k in zip(p.keys, keys)))]
    return self.best_pin(info, keys, hits) if hits else None


def m_mean_num(self, d):
    """The mean of a distribution as a value: exact, else correctly rounded to its own step, with its interval."""
    mr = D.mean(d)
    v = mr.ex
    over = H.means(d.fn, d.box()) if d.encs is not None else None
    if v is None:
        v, _ = R.round_to(mr, d.step, 'mean of %s' % d.fn)
        return Num(v, d.unit, enc=widened(v, mr, d.step) if d.encs is None else hull_of(over, d.step))
    return Num(v, d.unit, enc=None if d.encs is None else hull_of(over, None))


def m_sample_value(self, d, u):
    r, enc = D.sample(d, u)
    if d.fn == 'discrete':
        return r
    if d.encs is not None:
        return Num(r, d.unit, enc=H.quantiles(d.fn, d.box(), (u, u), d.step if d.fn in D.CONTINUOUS else None))
    if d.fn in D.CONTINUOUS:
        x = R.const(enc[0]) if enc is not None and enc[0] == enc[1] else None
        return Num(r, d.unit, enc=widened(r, x, d.step) if x is not None else (r - d.step / 2, r + d.step / 2))
    return Num(r, d.unit)


# -- cdf, pdf, pmf ------------------------------------------------------------------------------------

def m_affine_coef(self, node, x, env, ctx, unit):
    """a and b of the affine form node = a * X + b, by evaluating it at X = 0 and X = 1 (exact)."""
    f0 = self.ev_sub(node, env, ctx, {id(x): Num(0, unit)})
    f1 = self.ev_sub(node, env, ctx, {id(x): Num(1, unit)})
    for v in (f0, f1):
        if isinstance(v, Hole):
            return v, None
    a = Num(f1.q - f0.q * (U.conv(f0.u, f1.u) or 1), f1.u)
    if f0.enc is None and f1.enc is None:
        return a, f0

    def go(e):
        """The form's a and b with their intervals, through its own operations; X alone is 1 · X + 0."""
        e = strip(e)
        if e is x:
            return Num(1, ()), None
        if e.k == 'neg':
            return tuple(v and Num(-v.q, v.u, enc=_ev().enc_neg(v.enc)) for v in go(e.e))
        left = any(y is x for y in _walk(e.l))
        p, q = go(e.l if left else e.r)
        k = self.ev(e.r if left else e.l, env, ctx)
        k = k if k.enc is None else Num(k.q, k.u, enc=k.enc)
        op = lambda o, s, t: _ev().arith(o, s, t, None, None, None)
        if e.op in '*/':
            return (op(e.op, p, k), q and op(e.op, q, k)) if left else (op('*', k, p), q and op('*', k, q))
        if not left and e.op == '-':
            p, q = (v and Num(-v.q, v.u, enc=_ev().enc_neg(v.enc)) for v in (p, q))
            return p, k if q is None else op('+', k, q)
        if left and e.op == '-':
            k = Num(-k.q, k.u, enc=_ev().enc_neg(k.enc))
        return p, k if q is None else op('+', q, k)
    p, q = go(node)
    if p.enc is not None:
        f = a.q / p.q if p.q else Fraction(1)
        a = Num(a.q, a.u, enc=H.times(p.enc, (f, f)))
    return a, f0 if q is None or q.enc is None else f0.but(iv(q, f0.u))


def m_prob(self, d, op, t, what):
    """P(X op t) as a real (L §5.16 share's closed form)."""
    if op == '<=':
        return D.cdf(d, t)
    cont = d.fn in D.CONTINUOUS
    if op == '<':
        if cont:
            return D.cdf(d, t)
        return self.real_sub(D.cdf(d, t), self.pmf_real(d, t))
    if op == '>':
        return real_affine(D.cdf(d, t), -1, 1)
    if op == '>=':
        return real_affine(self.prob(d, '<', t, what), -1, 1)
    if op == '==':
        return R.const(0) if cont else self.pmf_real(d, t)
    if op == '!=':
        return R.const(1) if cont else real_affine(self.pmf_real(d, t), -1, 1)
    raise refuse('LOAD-UNIT', '%s: no closed form for %s' % (what, op))


def m_pmf_real(self, d, t):
    return D.pmf(d, t)


def m_real_sub(self, x, y):
    ex = x.ex - y.ex if x.ex is not None and y.ex is not None else None

    def f(W):
        return R.isub(x.enclose(W + 2), y.enclose(W + 2))[0] >> 2, -((-R.isub(x.enclose(W + 2),
                                                                             y.enclose(W + 2))[1]) >> 2)
    return R.Real(f, ex, x.name)


def m_e_distfn(self, n, env, ctx, to=None):
    fn = n.fn
    x = n._x
    dn, yn = n.args
    d = self.ev(x, env, ctx)
    y = n._yconv[1] if n._keys is not None and n._yconv[0] == 'lit' else self.ev(yn, env, ctx)
    # both operands are evaluated: a refusal of either outranks a hole of the other (L §5.11, §8.4)
    if not isinstance(y, Hole):
        self.no_none(y, fn, yn, env)
    if isinstance(d, Hole) or isinstance(y, Hole):
        return self.step_first(_ev().merge(*[h for h in (d, y) if isinstance(h, Hole)]), to, env, ctx)
    if not isinstance(d, D.Dist):
        raise refuse('LOAD-UNIT', '%s of %s' % (fn, fmt(d)))
    if n._keys is not None:
        if n._yconv[0] != 'lit':
            y = self.to_key(y, n._yconv, ('index', n._keys), yn)
            if type(y).__name__ == 'OutKey' or self.key_ord(y, ('index', n._keys)) is None:
                raise refuse('RUN-KEY', '%s is outside %s' % (getattr(y, 'text', None) or fmt(y), n._keys))
        order = lambda k: self.key_ord(k, ('index', n._keys))
        in_ = (lambda k: order(k) <= order(y)) if fn == 'cdf' else (lambda k: order(k) == order(y))
        return self.share_of(d, D.cdf_key(d, y, order) if fn == 'cdf' else D.pmf_key(d, y, order), in_)
    unit = d.unit
    keys = d.fn == 'discrete' and refuse('LOAD-UNIT', '%s of a draw of keys: its values are keys, not numbers (L §5.16)' % fn)
    if strip(dn) is strip(x):
        if keys:
            raise keys
        a, b = Num(1, ()), None
        yq = y.q * (U.conv(y.u, unit) if y.u and unit and y.u != unit else 1)
        t = yq
        au = Fraction(1)
    else:
        a, b = self.affine_coef(dn, x, env, ctx, unit)
        if isinstance(a, Hole):
            return a
        if a.q == 0 and fn == 'pdf':
            raise refuse('RUN-DOMAIN', 'pdf of a * X + b with a = 0: it has no density (L §5.16: a is not 0)')
        if a.q == 0:
            from .check import whole_txt
            # no form: by the courses X falls into, which all give b (L §5.16; ruling 56)
            if d.fn in D.CONTINUOUS or d.fn in ('poisson', 'negbin') or d.fn == 'binomial' and d.params[0] >= 100000:
                raise refuse('RUN-COURSES', '%s: %s has no finite list of values' % (whole_txt(n), whole_txt(x)))
            hit = self.compare('<=' if fn == 'cdf' else '==', b, y, n, ctx)
            v = hit if isinstance(hit, Hole) else Num(1 if hit else 0, ())
            return self.round_exactish(v, to, env, ctx, fn) if to is not None and isinstance(v, Num) else v
        if keys:
            raise keys
        f = U.conv(y.u, b.u) if y.u != b.u and y.u and b.u else Fraction(1)
        t = (y.q * (f or 1) - b.q) / a.q
        au = abs(a.q)
    te = self.point_iv(y, a, b, unit)
    over = None
    if to is None and d.fn in {'cdf': D.NEEDS_TO_CDF, 'pdf': D.NEEDS_TO_PDF, 'pmf': D.NEEDS_TO_PMF}[fn]:
        # load's check where a row or a text of the run gives the family (L §8.3 LOAD-TO; tally 2.3.2, N268.17)
        raise refuse('RUN-DOMAIN', '%s needs to u' % fn)
    if fn == 'cdf':
        if a.q > 0:
            r = D.cdf(d, t)
        else:
            r = real_affine(self.prob(d, '<', t, fn), -1, 1)
        uo = ()
        over = lambda: H.chance(d.fn, d.box(), '<=' if a.q > 0 else '>=', te)
    elif fn == 'pmf':
        r = self.pmf_real(d, t)
        uo = ()
        over = lambda: H.chance(d.fn, d.box(), '==', te)
    else:
        r = D.pdf(d, t)
        if au != 1:
            r = real_affine(r, 1 / au, 0)
        yu = y.u if y.u else (b.u if b is not None else unit)
        uo = U.inv(yu or unit)

        def over():
            ps = H.density(d.fn, d.box(), te)
            ae = H.size(iv(a))
            if ps is None or ae[0] is None or ae[0] == 0:
                return None
            return ps if ae == (1, 1) else [real_affine(p, 1 / x, 0) for p in ps for x in set(ae)]
    ranged = d.encs is not None or any(v is not None and v.enc is not None for v in (y, a, b))
    return self.round_real(r, to, env, ctx, uo, fn, over if ranged else None)


def m_point_iv(self, y, a, b, unit):
    """The interval of the point t = (y - b) / a at which X is read for a · X + b at y."""
    if b is None:
        return iv(y, unit if y.u else None)
    return H.over(H.plus(iv(y, b.u if y.u and b.u else None), H.neg(iv(b))), iv(a))


def m_share_of(self, d, q, in_):
    """The share the keys of a `discrete` for which in_ holds have, with its interval over the weights' (L §7.3)."""
    return Num(q, (), enc=None if d.encs is None else H.shares(d.encs, [in_(k) for k, w in d.items]))


# -- queries over random values (L §5.16) ------------------------------------------------------------

def m_e_query_random(self, n, env, ctx, to=None):
    if getattr(n, '_dfn', False):
        return self.dist_value_quantile(n, env, ctx, to)
    if getattr(n, '_qmode', 'closed') == 'paths' and ctx.path is None:
        st = self.path_stat(n, env, ctx, to)
        return st['value']
    return self.exact_query(n, env, ctx, to)[0]


def m_exact_query(self, n, env, ctx, to=None):
    """A query that states no `paths`, or one inside another, a number of its own (L §5.16): from its closed form, else
    by its courses. Returns (value, how many courses `where` kept, how many there were), None, None for a form."""
    line, ctx = ctx, ctx.but(path=None)
    from .evaluate import SAMPLES
    # a decision's query asks the distribution, whatever is supposed outside the decision, as it does under `where`
    # (L §5.16 Pins); a projection of its rule is its too
    dec = ctx.decision()
    if dec is None and ctx.rnd is not None and ctx.rnd[0] == 'proj':
        dec = ctx.rnd[4]
    outside = None if dec is None else dec[1]
    closed = getattr(n, '_closed', None) is not None
    form = closed and not any(
        p.kind in SAMPLES and p.item == x._r[2] and p.layer > (outside or 0) for p in ctx.pins for x in n._closed[1])
    held = closed and getattr(n, '_held', False)
    if form:
        try:
            # what the walk reads beside the fact was drawn by then (check2.unknown): it reads that on its own path
            return self.closed_query(n, env, line if held else ctx, to)[0], None, None
        except ZeroFactor:
            pass    # no form: a factor of 0
        except RandomLine:
            if held:
                raise
            # nor with a term load took for known (a projection's start) that reads a draw
    if held:
        v = self.held_stat(n, env, line, to, outside)
        if v is not None:
            return v, None, None
    self.asking, old = outside, self.asking
    try:
        return self.course_stat(n, env, ctx, to)
    finally:
        self.asking = old


def m_held_stat(self, n, env, ctx, to, outside):
    """The walk's query (a decision's, an arrival rule's) by its facts' own courses, all else as the path drew it (L
    §5.16: what has been booked by then has been drawn): each fact is the value of a pin of the rule, one deeper than
    outside, or runs through its list. None where a fact has no finite list."""
    from .courses import atoms, Term
    kind, xs = n._closed[0], n._closed[1]
    subs = {}
    for x in xs:
        info = self.m.inputs[x._r[2]] if x._r[1] == 'input' else self.m.defs[x._r[2]]
        keys, hole = self.key_values(info, x.keys if x.k == 'index' else [], x._convs, env, ctx)
        if hole is None and self.sample_claim(info, keys, ctx, outside) is not None:
            self.asking, old = outside, self.asking
            try:
                subs[id(x)] = [(self.ev(x, env, ctx), Fraction(1), None)]
            finally:
                self.asking = old
            continue
        d, _info = self.fact_dist(x, env, ctx)
        if isinstance(d, Hole):
            subs[id(x)] = [(d, Fraction(1), None)]
        elif d.fn not in ('discrete', 'binomial'):
            return None
        elif kind == 'mean':
            subs[id(x)] = [(self.mean_num(d), Fraction(1), None)]
        else:
            subs[id(x)] = [(v if d.fn == 'discrete' else Num(v, d.unit), w, e) for v, w, e in atoms(d)]
    terms = []
    for i in range(max(len(s) for s in subs.values())):
        t = Term()
        t.keep, t.err, t.at = True, None, i
        t.v = self.ev_sub(n.arg, env, ctx, {k: s[min(i, len(s) - 1)][0] for k, s in subs.items()})
        _v, t.w, t.we = next(iter(subs.values()))[i]
        terms.append(t)
    return self.course_stat(n, env, ctx, to, terms)[0]


def m_dist_value_quantile(self, n, env, ctx, to):
    """quantile(d, q) of a distribution value: type 1, the smallest x with cdf(x) >= q (L §5.16)."""
    d = self.ev(n.arg, env, ctx)
    q = self.level_of(n, d, env, ctx)
    if isinstance(d, Hole) or isinstance(q, Hole):
        return self.step_first(_ev().merge(d, q), to, env, ctx)
    if not isinstance(d, D.Dist):
        raise refuse('LOAD-UNIT', 'quantile of %s, which is not a distribution' % fmt(d))
    if d.fn == 'discrete':
        k, _ = D.quantile(d, q.q)
        return k
    ranged = d.encs is not None or q.enc is not None
    if d.fn in D.CONTINUOUS:
        if d.fn == 'uniform' and to is None:
            D._qcheck(d, q.q)
            return Num(d.params[0] + q.q * (d.params[1] - d.params[0]), d.unit,
                       enc=H.quantiles(d.fn, d.box(), iv(q), None) if ranged else None)
        if to is None:
            raise refuse('RUN-DOMAIN', 'quantile of %s needs to u' % d.fn)
        step = self.step_value(to.unit, env, ctx, d.unit)
        if isinstance(step, Hole):
            return step
        v, enc = D.quantile(d, q.q, step, step_text(to.unit))
        x0 = R.const(enc[0]) if enc is not None and enc[0] == enc[1] else None
        return Num(v, d.unit, enc=H.quantiles(d.fn, d.box(), iv(q), step) if ranged else
                   widened(v, x0, step) if x0 is not None else (v - step / 2, v + step / 2))
    v, _ = D.quantile(d, q.q)
    Q = Num(v, d.unit, enc=H.quantiles(d.fn, d.box(), iv(q), None) if ranged else None)
    if to is not None:
        return self.round_exactish(Q, to, env, ctx, 'quantile')
    return Q


def m_fact_dist(self, x, env, ctx):
    """The distribution of a random fact read directly (a closed form's X)."""
    r = x._r
    info = self.m.inputs[r[2]] if r[1] == 'input' else self.m.defs[r[2]]
    keynodes = x.keys if x.k == 'index' else []
    keys, hole = self.key_values(info, keynodes, x._convs, env, ctx)
    if hole is not None:
        return hole, None
    self.reg(('hz', self.address_law(info, keys, ctx)))
    d = self.dist_value(info, keys, ctx)
    return d, info


def m_closed_query(self, n, env, ctx, to=None):
    """A query without paths, from the distributions' own functions (L §5.16 Closed forms).
    Returns (value, horizon facts)."""
    kind = n._closed[0]
    xs = n._closed[1]
    ds = []
    for x in xs:
        d, info = self.fact_dist(x, env, ctx)
        if isinstance(d, Hole):
            q = self.level_of(n, d, env, ctx) if kind == 'quantile' else d
            return self.step_first(_ev().merge(d, q), to, env, ctx), None
        if not isinstance(d, D.Dist):
            raise refuse('LOAD-UNIT', 'a query of %s, which is not a distribution' % fmt(d))
        ds.append(d)
    arg = n.arg
    if kind == 'mean' and to is not None and any(D.mean(d).ex is None for d in ds):
        # L §5.16 Closed forms: "the same sum of their means ..., exact or correctly rounded": with the line's to u,
        # Σ a_i · mean_i + b rounded once, from the means as reals (not each mean rounded first)
        zero = {id(x): Num(0, d.unit) for x, d in zip(xs, ds)}
        b0 = self.ev_sub(arg, env, ctx, zero)
        if isinstance(b0, Hole):
            return b0, None
        terms = []
        for x, d in zip(xs, ds):
            one = dict(zero)
            one[id(x)] = Num(1, d.unit)
            f1 = self.ev_sub(arg, env, ctx, one)
            if isinstance(f1, Hole):
                return f1, None
            terms.append((f1.q - b0.q * (U.conv(b0.u, f1.u) or 1), D.mean(d)))
        bq = b0.q

        def fsum(W):
            G = 16 + len(terms).bit_length()
            V = W + G
            lo, hi = R.fi(bq, V)
            for a_, mr in terms:
                e = R.imulq(mr.enclose(V), a_)
                lo += e[0]
                hi += e[1]
            return lo >> G, -((-hi) >> G)
        ystep = self.step_value(to.unit, env, ctx, b0.u)
        if isinstance(ystep, Hole):
            return ystep, None
        real = R.Real(fsum, None, 'mean')
        v, _ = R.round_to(real, ystep, 'mean')
        if b0.enc is not None or any(d.encs is not None for d in ds):
            # the form over each mean's hull, those of a mean that isn't rational on a grid 2^-64 of the step finer
            subs, fine = {}, ystep / (1 << 64)
            for x, d in zip(xs, ds):
                e = H.settled(H.means(d.fn, d.box()), fine) if H.means(d.fn, d.box()) is not None else H.UNB
                subs[id(x)] = Num(R.round_to(D.mean(d), fine, 'mean')[0], d.unit, enc=e)
            e = iv(self.ev_sub(arg, env, ctx, subs), b0.u)
            return Num(v, b0.u, enc=H.plus(e, (-ystep / 2, ystep / 2))), None
        return Num(v, b0.u, enc=widened(v, real, ystep)), None
    if kind == 'mean':
        subs = {}
        for x, d in zip(xs, ds):
            if D.mean(d).ex is None and d.step is None:
                raise refuse('RUN-DOMAIN', 'mean of %s needs to u' % d.fn)
            subs[id(x)] = self.mean_num(d)
        v = self.ev_sub(arg, env, ctx, subs)
        if to is not None and isinstance(v, Num):
            return self.round_exactish(v, to, env, ctx, 'mean'), None
        return v, None
    if kind == 'quantile':
        x, d = xs[0], ds[0]
        q = self.level_of(n, d, env, ctx)
        if isinstance(q, Hole):
            return self.step_first(q, to, env, ctx), None
        trivial = strip(arg) is x
        if trivial:
            a = Num(1, ())
        else:
            a, b = self.affine_coef(arg, x, env, ctx, d.unit)
            if isinstance(a, Hole):
                return a, None
            if a.q == 0:
                raise ZeroFactor()
        qq = q.q if a.q > 0 else 1 - q.q
        ranged = d.encs is not None or q.enc is not None
        qe = iv(q) if a.q > 0 or q.enc is None else H.plus((1, 1), H.neg(q.enc))
        if a.q <= 0 and q.enc is None:
            qe = (qq, qq)
        if d.fn == 'discrete':
            if not trivial:
                raise refuse('LOAD-UNIT', 'quantile of an affine form of a draw of keys')
            k, _ = D.quantile(d, qq)
            return k, None
        if d.fn in D.CONTINUOUS:
            step = d.step
            if to is not None:
                if not trivial:
                    # L §5.16 Closed forms: quantile(a * X + b, q) = a · quantile(D, q) + b (a > 0), a · quantile(D,
                    # 1 - q) + b (a < 0), "correctly rounded" to the line's to u: the cells of Y's step, each edge
                    # compared through F
                    ystep = self.step_value(to.unit, env, ctx, b.u)
                    if isinstance(ystep, Hole):
                        return ystep, None
                    v, enc = D.quantile_affine(d, q.q, ystep, a.q, b.q, step_text(to.unit))
                    x0 = R.const(enc[0]) if enc is not None and enc[0] == enc[1] else None
                    if ranged or a.enc is not None or b.enc is not None:
                        return Num(v, b.u, enc=H.quantiles(d.fn, d.box(), iv(q), ystep, iv(a), iv(b))), None
                    return Num(v, b.u, enc=widened(v, x0, ystep) if x0 is not None else
                               (v - ystep / 2, v + ystep / 2)), None
                step = self.step_value(to.unit, env, ctx, d.unit)
            if d.fn == 'uniform' and to is None:
                D._qcheck(d, qq)
                Q = Num(d.params[0] + qq * (d.params[1] - d.params[0]), d.unit,
                        enc=H.quantiles(d.fn, d.box(), qe, None) if ranged else None)
            else:
                if step is None:
                    raise refuse('RUN-DOMAIN', 'quantile of %s needs to u' % d.fn)
                v, enc = D.quantile(d, qq, step, step_text(to.unit) if to is not None else None)
                x0 = R.const(enc[0]) if enc is not None and enc[0] == enc[1] else None
                Q = Num(v, d.unit, enc=H.quantiles(d.fn, d.box(), qe, step) if ranged else
                        widened(v, x0, step) if x0 is not None else (v - step / 2, v + step / 2))
        else:
            # a discrete fact times a negative number: v is the largest value with P(D >= v) >= q (L §5.16; tally
            # 2.3.2, N268.10)
            v, _ = D.quantile(d, qq) if a.q > 0 else D.quantile_above(d, q.q)
            enc = None
            if ranged:
                s = Fraction(1 if a.q > 0 else -1)
                enc = H.times((s, s), H.quantiles(d.fn, d.box(), iv(q), None, (s, s)))
            Q = Num(v, d.unit, enc=enc)
            if to is not None and trivial:
                return self.round_exactish(Q, to, env, ctx, 'quantile'), None
        if trivial:
            return Q, None
        return self.ev_sub(arg, env, ctx, {id(x): Q}), None
    # share
    x, d = xs[0], ds[0]
    c = strip(arg)
    side = n._closed[2]
    S = c.l if side == 'l' else c.r
    other = c.r if side == 'l' else c.l
    y = self.ev(other, env, ctx)
    if isinstance(y, Hole):
        return y, None
    self.no_none(y, 'share')
    op = c.op
    flip = {'<': '>', '>': '<', '<=': '>=', '>=': '<=', '==': '==', '!=': '!='}
    if side == 'r':
        op = flip[op]
    if d.fn == 'discrete':
        if strip(S) is not x:
            raise refuse('LOAD-UNIT', 'share of an affine form of a draw of keys')
        ixid = x._t.ix
        order = lambda k: self.key_ord(k, ('index', ixid))
        pk = D.pmf_key(d, y, order)
        le = D.cdf_key(d, y, order)
        p = {'<=': le, '<': le - pk, '>': 1 - le, '>=': 1 - le + pk, '==': pk, '!=': 1 - pk}[op]
        o = order(y)
        in_ = {'<=': lambda k: order(k) <= o, '<': lambda k: order(k) < o, '>': lambda k: order(k) > o,
               '>=': lambda k: order(k) >= o, '==': lambda k: order(k) == o, '!=': lambda k: order(k) != o}[op]
        return self.share_of(d, p, in_), None
    if strip(S) is x:
        f = U.conv(y.u, d.unit) if y.u and d.unit and y.u != d.unit else Fraction(1)
        t = y.q * (f or 1)
        a = b = None
    else:
        a, b = self.affine_coef(S, x, env, ctx, d.unit)
        if isinstance(a, Hole):
            return a, None
        if a.q == 0:
            raise ZeroFactor()
        f = U.conv(y.u, b.u) if y.u and b.u and y.u != b.u else Fraction(1)
        t = (y.q * (f or 1) - b.q) / a.q
        if a.q < 0:
            op = flip[op]
    if to is None and d.fn in D.NEEDS_TO_CDF:
        raise refuse('RUN-DOMAIN', 'share needs to u')
    r = self.prob(d, op, t, 'share')
    ranged = d.encs is not None or any(v is not None and v.enc is not None for v in (y, a, b))
    return self.round_real(r, to, env, ctx, (), 'share', (lambda: H.chance(
        d.fn, d.box(), op, self.point_iv(y, a, b, d.unit))) if ranged else None), None


def m_round_exactish(self, v, to, env, ctx, what):
    """`to u` on an exact value, or on one that rests on one rounded value: correctly rounded."""
    return self.round_real(R.const(v.q), to, env, ctx, v.u, what, (lambda: None if v.enc[0] is None else [
        R.const(x) for x in v.enc]) if v.enc is not None else None)


# -- paths (L §5.16; E §7) -----------------------------------------------------------------------------

def m_path_terms(self, n, env, ctx):
    """The query's argument (and where) on every path: [(kept, value)]."""
    from .evaluate import Coll
    N, S = self.ask_paths
    key = (id(n), tuple(sorted((k, repr(v)) for k, v in env.items())), ctx.key())
    if self.path_cache is None:
        self.path_cache = {}
    hit = self.path_cache.get(key)
    if hit is not None:
        terms, coll = hit
        self.cur.merge(coll)
        return terms
    terms = []
    coll = Coll()
    self.stack.append(coll)
    try:
        for p in range(1, N + 1):
            pctx = ctx.but(path=(S, p))
            c = Coll()
            self.stack.append(c)
            try:
                keep = True
                if getattr(n, 'where', None) is not None:
                    w = self.ev(n.where, env, pctx)
                    if isinstance(w, Hole):
                        keep = w
                    elif w is NONE:
                        raise refuse('RUN-NONE', 'a where is none here')
                    else:
                        keep = bool(w)
                v = self.ev(n.arg if n.k == 'query' else n.e, env, pctx) if keep is not False else None
            finally:
                self.stack.pop()
            c.reg = set(e for e in c.reg if e[0] not in ('sample', 'drawn'))
            coll.merge(c)
            terms.append((keep, v))
    finally:
        self.stack.pop()
    self.path_cache[key] = (terms, coll)
    self.cur.merge(coll)
    return terms


def in_one_unit(vals):
    """A statistic's terms, one per course or path: a sum of no changes is a plain 0 and takes the unit the others have
    (L §7.2: the unit is part of the answer); two that no conversion joins are refused as + refuses them."""
    if not all(isinstance(v, Num) for v in vals):
        return vals
    base = next((v for v in vals if v.u or v.q != 0), None)
    if base is None:
        return vals
    out = []
    for v in vals:
        if v.u != base.u and U.conv(v.u, base.u) is None:
            if v.u or v.q != 0:
                _ev().arith('+', base, v, None, None, None)
            v = Num(v.q, base.u, money=base.money, rate=base.rate, enc=v.enc)
        out.append(v)
    return out


def m_path_stat(self, n, env, ctx, to=None):
    """share, mean or quantile over the paths, with the counts and standard errors (L §5.16)."""
    terms = self.path_terms(n, env, ctx)
    N = len(terms)
    holes = [k for k, v in terms if isinstance(k, Hole)] + [v for k, v in terms if k is True and isinstance(v, Hole)]
    if holes:
        h = _ev().merge(*holes)
        return {'value': h, 'hole': True}
    kept = [v for k, v in terms if k is True]
    M = len(kept)
    if M == 0:
        raise refuse('RUN-EMPTY', '%s over no paths: the where leaves none' % n.fn)
    for v in kept:
        if v is NONE:
            raise refuse('RUN-NONE', 'a term of %s is none on a path' % n.fn)
    kept = in_one_unit(kept)
    self.reg(('paths', N))      # whatever reads the estimate names its paths (L §5.16 Estimated; ask.print_line)
    st = {'fn': n.fn, 'N': N, 'M': M, 'where': getattr(n, 'where', None) is not None}
    if n.fn == 'share':
        cnt = sum(1 for v in kept if v is True)
        s = Fraction(cnt, M)
        st.update(count=cnt, value=Num(s, ()), se=self.se_share(s, M))
        return st
    if n.fn == 'mean':
        # L §5.16 (tally 2.1, 2.1-15): "The sums under them aren't values at a key, so the 4 096-digit cap doesn't
        # reach them (§7.1)": the sum is kept as a fraction (a Num is capped where it is made), in the first term's
        # unit as + takes it; the mean itself is the line's value, capped as any
        for v in kept:
            if not isinstance(v, Num):
                raise refuse('LOAD-UNIT', 'mean of %s' % fmt(v))
        v0 = kept[0]
        if all(v.u == v0.u and not v.rate for v in kept):
            tot = sum((v.q for v in kept), Fraction(0))
            any_enc = any(v.enc is not None for v in kept)
            encs = [v.enc if v.enc is not None else (v.q, v.q) for v in kept]
            enc = None if any(x[0] is None for x in encs) else (sum((x[0] for x in encs), Fraction(0)),
                                                                sum((x[1] for x in encs), Fraction(0)))
            acc = Num(v0.q, v0.u)       # the unit the sum is in, for the standard error
            mean_q = tot / M
        else:
            # terms in units + converts, a rate: summed as + sums them (each partial sum a value, as on 2.0)
            acc = None
            for v in kept:
                acc = v if acc is None else _ev().arith('+', acc, v, None, None, None)
            any_enc = acc.enc is not None
            enc = acc.enc if any_enc else None
            mean_q = acc.q / M
        _ev().check_digits(mean_q)
        mean = Num(mean_q, acc.u, enc=None if not any_enc else
                   ((None, None) if enc is None or enc[0] is None else (enc[0] / M, enc[1] / M)))
        st.update(value=mean, se=lambda: self.se_mean([v.q * (U.conv(v.u, acc.u) or 1) for v in kept], mean.q))
        return st
    q = self.ev(n.q, env, ctx)
    if isinstance(q, Hole):
        return {'value': q, 'hole': True}
    self.no_none(q, 'quantile')
    if q.q <= 0 or q.q > 1:
        raise refuse('RUN-DOMAIN', 'quantile at %s: no smallest value with at least %s of the samples at or '
                     'below it' % (fmt_q(q.q), fmt_q(q.q)))
    if all(isinstance(v, Num) for v in kept):
        srt = sorted(kept, key=lambda v: v.q * (U.conv(v.u, kept[0].u) or 1))
    else:
        srt = sorted(kept, key=lambda v: self.cmp_key(v))
    need = q.q * M
    rank = M
    for i, v in enumerate(srt, 1):
        if i >= need:
            rank = i
            break
    st.update(value=srt[rank - 1])
    # L §5.16 (round 19, GD-3): the standard error by the Maritz–Jarrett method, over the kept samples (E §7 step 4);
    # m = ⌈q·N⌉ is the rank of the type-1 value
    if all(isinstance(v, Num) for v in srt):
        xs = [v.q * (U.conv(v.u, srt[0].u) or 1) for v in srt]
        st.update(se=lambda: self.se_quantile(xs, rank))
    else:
        st.update(se=lambda: _mj_unspecified(srt))
    return st


def _mj_unspecified(srt):
    raise Unspecified('§5.16', 'the Maritz-Jarrett standard error of a quantile over paths whose samples are no numbers '
                      '(%s): C_k = sum W_i x(i)^k has no meaning for them, and L §5.16 states no other' % fmt(srt[0]))


# Writer 10, GD-3: a test may run with `=== options mj=check` (not language): the weights are then also computed as
# the binomial tail, compared with the Beta distribution function's polynomial, their sum checked to be 1 exactly,
# and the line prints them.
MJ_CHECK = [False]


def mj_beta_S(N, m):
    """S(i) = N^N · I(i/N), i = 0..N, I the distribution function of Beta(m, N - m + 1) as its polynomial
    I(x) = sum_{k=m..N} (-1)^(k-m) C(N, k) C(k-1, m-1) x^k (integers: Horner in i with r_k = p_k N^(N-k))."""
    from math import comb
    r = [0] * (N + 1)
    for k in range(m, N + 1):
        r[k] = (-1) ** (k - m) * comb(N, k) * comb(k - 1, m - 1) * N ** (N - k)
    out = []
    for i in range(N + 1):
        acc = r[N]
        for k in range(N - 1, m - 1, -1):
            acc = acc * i + r[k]
        out.append(acc * i ** m)
    return out


def mj_tail_S(N, m):
    """S(i) = N^N · P(Binomial(N, i/N) >= m) = sum_{j=m..N} C(N, j) i^j (N - i)^(N - j), i = 0..N."""
    from math import comb
    return [sum(comb(N, j) * i ** j * (N - i) ** (N - j) for j in range(m, N + 1)) for i in range(N + 1)]


def m_se_quantile(self, xs, m):
    """L §5.16 (round 19): with x(1) <= ... <= x(N) and m the rank of the type-1 value, W_i = I(i/N) - I((i-1)/N), I
    the distribution function of Beta(m, N - m + 1) (equivalently the binomial tail, exact for whole N), C_k =
    sum W_i x(i)^k, the standard error sqrt(C2 - C1^2), correctly rounded to 1e-6 as mean's; none with N = 1."""
    N = len(xs)
    if N < 2:
        return None
    S = mj_beta_S(N, m)
    D = N ** N
    if MJ_CHECK[0]:
        T = mj_tail_S(N, m)
        if T != S:
            raise AssertionError('Maritz-Jarrett: the binomial tail and the Beta polynomial differ (N %d, m %d)' % (N, m))
    W = [Fraction(S[i] - S[i - 1], D) for i in range(1, N + 1)]
    if MJ_CHECK[0]:
        if sum(W) != 1:
            raise AssertionError('Maritz-Jarrett: the weights sum to %s' % sum(W))
        self.mj_seen.append('N %d, m %d, weights [%s] (binomial tail = Beta polynomial), sum %s' % (
            N, m, ', '.join(fmt_q(w) for w in W), fmt_q(sum(W))))
    c1 = sum(w * x for w, x in zip(W, xs))
    c2 = sum(w * x * x for w, x in zip(W, xs))
    var = c2 - c1 * c1
    if var < 0:
        raise AssertionError('Maritz-Jarrett: a negative variance')
    x = R.real_sqrt(var)
    v, _ = R.round_to(x, Fraction(1, 10 ** 6), 'the standard error')
    return v


def m_cmp_key(self, v):
    if isinstance(v, Key):
        ix = v.index
        return self.key_ord(v, ('index', ix))
    return v


def m_se_share(self, s, M):
    """sqrt(s(1 - s)/N), correctly rounded to 1e-6 (L §5.16)."""
    x = R.real_sqrt(s * (1 - s) / M)
    v, _ = R.round_to(x, Fraction(1, 10 ** 6), 'the standard error')
    return v


def m_se_mean(self, xs, mean):
    """s / sqrt(N), s^2 the sample variance over N - 1, correctly rounded to 1e-6 (L §5.16)."""
    N = len(xs)
    if N < 2:
        # L §5.16 (round 12): "with N = 1 the standard error is none"
        return None
    var = sum((x - mean) ** 2 for x in xs) / (N - 1)
    x = R.real_sqrt(var / N)
    v, _ = R.round_to(x, Fraction(1, 10 ** 6), 'the standard error')
    return v


# -- the printed form of a query on an ask line ----------------------------------------------------------

class QOut:
    """A query printed with its figures (L §5.16): this interpreter's layout."""

    def __init__(self, text):
        self.text = text

    def key(self):
        return ('qout', self.text)


def _horizon(coll):
    ds = [e[1] for e in coll.reg if e[0] == 'hz' and e[1] is not None]
    return max(ds).isoformat() if ds else 'none'


def m_query_line(self, e, env, ctx):
    """An ask line's expression that is a query over random values, printed with its figures."""
    from .evaluate import Coll
    x = strip(e)
    to = None
    if x.k == 'to' and getattr(x, '_form', None) in ('query', 'crps'):
        to = x
        x = strip(x.e)
    c = Coll()
    self.stack.append(c)
    st = all_ = None
    try:
        if x.k == 'crps' and x._qmode == 'courses':
            v, kept, all_ = self.course_stat(x, env, ctx, to)
        elif x.k == 'crps':
            v = self.e_crps(x, env, ctx, to)
        elif getattr(x, '_qmode', None) == 'paths':
            st = self.path_stat(x, env, ctx, to)
            v = st['value']
            if to is not None and isinstance(v, Num) and not st.get('hole'):
                v = self.round_exactish(v, to, env, ctx, x.fn)
        else:
            v, kept, all_ = self.exact_query(x, env, ctx, to)
    finally:
        self.stack.pop()
    hz = _horizon(c)
    sure = ('approx',) not in c.reg and getattr(v, 'enc', None) is None
    est = [r[1] for r in c.reg if r[0] == 'paths']
    c.reg = set(r for r in c.reg if r[0] not in ('hz', 'paths', 'drawn'))
    self.cur.merge(c)
    if isinstance(v, Hole):
        return v
    vt = fmt_typed(v, getattr(x, '_t', None)) if not isinstance(v, Key) else fmt(v)
    if all_ is not None:
        return QOut('%s (%s%s courses; horizon %s)' % (
            vt, 'exact; ' if sure else '', all_ if kept == all_ else '%d of %d' % (kept, all_), hz))
    if est and st is None:
        return QOut('%s (%d paths; horizon %s)' % (vt, est[0], hz))     # crps over the paths (L §5.16 Estimated)
    if st is None or st.get('hole'):
        return QOut('%s (horizon %s)' % (vt, hz))
    kept = '%d paths' % st['N'] if not st['where'] else '%d of %d paths' % (st['M'], st['N'])
    if st['fn'] == 'share':
        return QOut('%d of %d, %s (standard error %s; %s; horizon %s)' % (
            st['count'], st['M'], vt, fmt_q(st['se']), kept, hz))
    if st['fn'] in ('mean', 'quantile'):
        # L §5.16: mean's standard error; quantile's by the Maritz-Jarrett method (round 19, GD-3), printed as mean's
        self.mj_seen = []
        se = st['se']()
        extra = ''.join('; maritz-jarrett %s' % t for t in self.mj_seen)
        return QOut('%s (standard error %s; %s; horizon %s%s)' % (vt, 'none' if se is None else fmt_q(se), kept, hz,
                                                                 extra))
    return QOut('%s (%s; horizon %s)' % (vt, kept, hz))


# -- crps (L §5.15) ----------------------------------------------------------------------------------

def m_e_crps(self, n, env, ctx, to=None):
    form = n._form

    def outcome():
        """The outcome, read after the forecast (L §8, what an operation decides)."""
        y = self.ev(n.y, env, ctx)
        if not isinstance(y, Hole):
            self.no_none(y, 'crps', n.y, env)
        return y
    if form == 'normal':
        d = self.ev(strip(n.e), env, ctx)
        y = outcome()
        if isinstance(d, Hole) or isinstance(y, Hole):
            return self.step_first(_ev().merge(d, y), to, env, ctx)
        m, s = d.params
        f = U.conv(y.u, d.unit) if y.u and d.unit and y.u != d.unit else Fraction(1)
        z = (y.q * (f or 1) - m) / s
        r = crps_normal_real(z, s)
        over = None
        if d.encs is not None or y.enc is not None:
            over = lambda: H.score(*d.box(), iv(y, d.unit if y.u else None), lambda t, v: crps_normal_real(t / v, v))
        return self.round_real(r, to, env, ctx, d.unit, 'crps', over)
    if form == 'paths' and (n._qmode == 'courses' or ctx.path is not None):
        return self.course_stat(n, env, ctx, to)[0]
    if form == 'paths':
        terms = self.path_terms(n, env, ctx)
        vals = [v for k, v in terms]
        ws = None
        for v in vals:
            if not isinstance(v, Hole):
                self.no_none(v, 'crps')
        holes = [v for v in vals if isinstance(v, Hole)]
    else:
        rows, holes = self.weights([n.bind], n.weight if form == 'weighted' else None, env, ctx, 'crps', lambda ts: refuse(
            'RUN-WEIGHTS', 'crps weights [%s] are negative or sum to 0' % ', '.join(ts)), member=n.e)
        vals = [x for e2, x, w in rows]
        wvals = [w for e2, x, w in rows]
        ws = None if form != 'weighted' or holes else [w.q for w in wvals]
    if not vals and not holes:
        raise refuse('RUN-EMPTY', 'crps over no keys')
    y = outcome()
    if holes or isinstance(y, Hole):
        return self.step_first(_ev().merge(y, *holes), to, env, ctx)
    if form == 'paths':
        self.reg(('paths', len(terms)))
    u = None
    xs = []
    for v in vals:
        if not isinstance(v, Num):
            raise refuse('LOAD-UNIT', 'crps of %s' % fmt(v))
        if u is None:
            u = v.u
        xs.append(v.q * (U.conv(v.u, u) or 1))
    yq = y.q * (U.conv(y.u, u) if y.u and u and y.u != u else 1)
    if ws is None:
        val = crps_sample(xs, yq)
    else:
        tot = sum(ws)
        val = crps_weighted(xs, [w / tot for w in ws], yq)
    # the error bound (L §7.3): a crps over values or weights that rest on rounded transcendentals is computed by
    # interval arithmetic over L §5.15's formula, each rounded value widened to its enclosure
    xe = [_ev().enc_of(v, u) for v in vals]
    we = [_ev().enc_of(w) for w in wvals] if ws is not None else None
    ye = _ev().enc_of(y, u)
    enc = None
    if any(v.enc is not None for v in vals) or y.enc is not None or (
            ws is not None and any(w.enc is not None for w in wvals)):
        enc = crps_enclosure(xe, we, ye)
    out = Num(val, u or (), enc=enc)
    if to is not None:
        return self.round_exactish(out, to, env, ctx, 'crps')
    return out


def _iv_abs(a):
    lo, hi = a
    if lo >= 0:
        return a
    if hi <= 0:
        return (-hi, -lo)
    return (Fraction(0), max(-lo, hi))


def _iv_sub(a, b):
    return (a[0] - b[1], a[1] - b[0])


def _iv_mul(a, b):
    ps = [a[0] * b[0], a[0] * b[1], a[1] * b[0], a[1] * b[1]]
    return (min(ps), max(ps))


def crps_enclosure(xe, we, ye):
    """The enclosure of L §5.15's crps, by interval arithmetic over its formula as written (L §7.3): xe, we, ye the
    enclosures of the values, the weights (None: unweighted) and the observation. A term |x_i - x_i| is 0 (a value
    compared with itself, L §4.4). (None, None) when unbounded (weights whose sum may be 0)."""
    n = len(xe)
    if n * n > 16000000:
        raise NotYet('the error bound of a crps over more than 4 000 values that rest on rounded values')
    if we is None:
        a = (Fraction(0), Fraction(0))
        for x in xe:
            t = _iv_abs(_iv_sub(x, ye))
            a = (a[0] + t[0], a[1] + t[1])
        p = (Fraction(0), Fraction(0))
        for i in range(n):
            for j in range(n):
                if i != j:
                    t = _iv_abs(_iv_sub(xe[i], xe[j]))
                    p = (p[0] + t[0], p[1] + t[1])
        return (a[0] / n - p[1] / (2 * n * n), a[1] / n - p[0] / (2 * n * n))
    W = (sum(w[0] for w in we), sum(w[1] for w in we))
    if W[0] <= 0 <= W[1]:
        return (None, None)
    hw = []
    for w in we:
        ps = [w[0] / W[0], w[0] / W[1], w[1] / W[0], w[1] / W[1]]
        hw.append((min(ps), max(ps)))
    a = (Fraction(0), Fraction(0))
    for x, h in zip(xe, hw):
        t = _iv_mul(h, _iv_abs(_iv_sub(x, ye)))
        a = (a[0] + t[0], a[1] + t[1])
    p = (Fraction(0), Fraction(0))
    for i in range(n):
        for j in range(n):
            if i != j:
                t = _iv_mul(_iv_mul(hw[i], hw[j]), _iv_abs(_iv_sub(xe[i], xe[j])))
                p = (p[0] + t[0], p[1] + t[1])
    return (a[0] - p[1] / 2, a[1] - p[0] / 2)


def crps_sample(xs, y):
    """(1/n) sum |x_i - y| - (1/(2n^2)) sum sum |x_i - x_j|, exact, through order statistics (L §5.15)."""
    n = len(xs)
    s = sorted(xs)
    a = sum(abs(x - y) for x in s)
    # sum_{i,j} |x_i - x_j| = 2 * sum_i (2i - n - 1) x_(i), i from 1
    pair = 2 * sum((2 * i - n - 1) * x for i, x in enumerate(s, 1))
    return Fraction(a, 1) / n - Fraction(pair, 1) / (2 * n * n)


def crps_weighted(xs, ws, y):
    """sum w_i |x_i - y| - 1/2 sum sum w_i w_j |x_i - x_j| with normalised weights (L §5.15)."""
    a = sum(w * abs(x - y) for x, w in zip(xs, ws))
    s = sorted(zip(xs, ws))
    W = Fraction(0)
    S = Fraction(0)
    pair = Fraction(0)
    for x, w in s:
        pair += w * (x * W - S)
        W += w
        S += w * x
    return a - pair     # 1/2 * 2 * sum_{i<j}


def crps_normal_real(z, s):
    """s [z (2 Phi(z) - 1) + 2 phi(z) - 1/sqrt(pi)] (L §5.15)."""
    z = Fraction(z)
    s = Fraction(s)

    def f(W):
        G = 16 + max(abs(z.numerator).bit_length() - z.denominator.bit_length(), 0) + \
            max(abs(s.numerator).bit_length() - s.denominator.bit_length(), 0)
        V = W + G
        P = R.Phi_q(z, V)
        p = R.phi_q(z, V)
        sp = R.sqrtpi(V)
        t = R.imulq(R.isub(R.imulq(P, 2), R.fi(1, V)), z)
        t = R.iadd(t, R.imulq(p, 2))
        inv = R.idiv(R.fi(1, V), sp, V)
        t = R.isub(t, inv)
        t = R.imulq(t, s)
        return t[0] >> G, -((-t[1]) >> G)
    return R.Real(f, None, 'crps')


# -- sample pins (L §5.16 Pins) ----------------------------------------------------------------------------

def m_sample_pin(self, p, env, ctx, pinsv, layer):
    """with sample x[k] = v, x[*] = e, x[k].u = 0.37: the pinned expression is evaluated unpinned and must be
    known (L §5.16)."""
    from .model import _kv, key_text
    from .evaluate import PinVal, Coll, SAMPLES
    info = p.info
    keys = []
    ktexts = []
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
                # L §5.11: "A pin whose key is a hole ... make[s] the value inside the as if, or the ask line, a hole
                # carrying their questions, and nothing inside is evaluated"
                from .evaluate import HoleSignal
                raise HoleSignal(kv)
            from .evaluate import NO_CELL
            k = self.pin_to_key(kv, conv, b.dom, kn)
            if k is NO_CELL:
                return pinsv
        k = benv[b.var] = self.pin_key(k, b, benv, ctx, kn)
        keys.append(_kv(k))
        ktexts.append(key_text(k))
    c = Coll()
    self.stack.append(c)
    try:
        v = self.ev(p.value, env, ctx)
        if p.ufield and not isinstance(v, Hole) and not (isinstance(v, Num) and 0 < v.q < 1):
            raise refuse('RUN-DOMAIN', 'sample %s%s.u = %s: a uniform lies strictly between 0 and 1 (L §5.16 step 3)'
                         % (info.id, ('[%s]' % ', '.join(ktexts)) if ktexts else '', fmt(v)))
    except TallyError as e:
        # a refusal is pinned, as a hole is (L §5.11; tally 2.3.2, R4)
        if isinstance(e, LoadError) or load_now(e):
            raise
        v = e
    finally:
        self.stack.pop()
    self.cur.merge(c)
    addr = '%s%s' % (info.id, ('[%s]' % ', '.join(ktexts)) if ktexts else '')
    pk = tuple(keys) if p.target.keys is not None else None

    def put(kind, text):
        # two of one set on one cell, their keys given by the run (load refuses the ones it sees, check.pin_ties):
        # refused where the outcome is read (L §4.6 step 4)
        same = [q for q in pinsv if q.kind in SAMPLES and q.item == info.id and q.keys == pk and q.layer == layer]
        if same:
            pair = ('sample ' + same[0].text, 'sample ' + text)
            return [q for q in pinsv if q not in same] + [PinVal('sampleconflict', info.id, pk, (), pair, text, layer)]
        return pinsv + [PinVal(kind, info.id, pk, (), v, text, layer)]
    if isinstance(v, (Hole, TallyError)):
        # L §5.16 Pins: "The pinned expression is evaluated unpinned; a hole pins the hole (§5.11)"; L §5.11: "A value
        # or sample pin whose value is a hole pins that hole" (a uniform that is a hole makes the sample that hole)
        from .values import fmt_hole
        text = '%s%s = %s' % (addr, '.u' if p.ufield else '', fmt_hole(v) if isinstance(v, Hole) else v.code)
        if isinstance(v, Hole):
            self.reg(('pinned sample', text))
        return put('sample', text)
    if p.ufield:
        text = '%s.u = %s' % (addr, fmt_q(v.q))
        kind = 'sampleu'
    else:
        text = '%s = %s' % (addr, fmt_typed(v, p.ty))
        kind = 'sample'
    self.reg(('pinned sample', text))
    return put(kind, text)


# -- solve (L §5.18) ------------------------------------------------------------------------------------

def m_e_solve(self, n, env, ctx):
    return self.solve_value(n, env, ctx)


def m_solve_value(self, s, env, ctx):
    """The grid point nearest the root of F(v) = f - g, a tie going up (L §5.18 steps 1-3)."""
    from .model import _kv
    from .evaluate import PinVal, arith
    kind, info, keyconv = s._target
    vt = s._vt
    keys = []
    benv = {}
    for kn, conv, b in zip(s.ref.keys if s.ref.k == 'index' else [], keyconv, info.binds):
        if conv[0] == 'lit':
            k = conv[1]
        elif conv[0] == 'axis':
            k = Key(conv[1], self.axis_option(conv[1], ctx))
        else:
            kv = self.ev(kn, env, ctx)
            if isinstance(kv, Hole):
                return kv
            k = self.to_key(kv, conv, b.dom, kn)
        k = benv[b.var] = self.pin_key(k, b, benv, ctx, kn)
        keys.append(_kv(k))
    lo = self.ev(s.lo, env, ctx)
    hi = self.ev(s.hi, env, ctx)
    for v in (lo, hi):
        if isinstance(v, Hole):
            return v
        self.no_none(v, 'solve')
    if vt.k == 'rate':
        uu = s.unit._u
        if lo.u != uu or hi.u != uu:
            raise refuse('LOAD-UNIT', 'solve: the bracket and the step are rates of different periods')
        step = s.unit._val
        unit = uu
    else:
        unit = vt.u if vt.k in ('num', 'money') else ()
        step = self.step_value(s.unit, env, ctx, unit)
        if isinstance(step, Hole):
            return step
    lq = lo.q * (U.conv(lo.u, unit) if lo.u and lo.u != unit else 1)
    hq = hi.q * (U.conv(hi.u, unit) if hi.u and hi.u != unit else 1)
    if hq < lq or ((hq - lq) / step).denominator != 1:
        raise refuse('LOAD-DOMAIN', 'solve: [lo, hi] is not on the grid lo + i u')

    def mk(q):
        if vt.k == 'rate':
            return Num(q, unit, rate=True)
        if vt.k == 'money':
            return Num(q, unit, money=True)
        if vt.k == 'int':
            return Num(q, (), isint=q.denominator == 1)
        return Num(q, unit)
    holes = []

    def F(q):
        # the variable is a claim on its one cell (L §5.18), in a layer inside the ask's pins and outside every pin
        # written in F (L §4.6 step 2, tally 2.1.7 R4, #120): the other pins of the item still hold
        pv = PinVal('solve', info.id, tuple(keys), (), mk(q), '', 1 + max((p.layer for p in ctx.pins), default=0))
        pins = tuple(sorted(list(ctx.pins) + [pv], key=lambda p: repr(p.key())))
        c2 = ctx.but(pins=pins)
        fv = self.ev(s.f, env, c2)
        gv = self.ev(s.g, env, c2)
        if isinstance(fv, Hole) or isinstance(gv, Hole):
            holes.append(_ev().merge(fv, gv))
            raise _SolveHole()
        self.no_none(fv, 'solve')
        self.no_none(gv, 'solve')
        d = arith('-', fv, gv, None, s.f._t, s.g._t)
        return (d.q > 0) - (d.q < 0)
    try:
        flo = F(lq)
        if flo == 0:
            return mk(lq)
        fhi = F(hq)
        if fhi == 0:
            return mk(hq)
        if flo == fhi:
            raise refuse('RUN-SOLVE', 'no sign change on [%s, %s]' % (fmt_typed(lo, vt), fmt_typed(hi, vt)))
        a, b = lq, hq
        fa = flo
        while b - a > step:
            mid = a + step * ((b - a) // (2 * step))
            fm = F(mid)
            if fm == 0:
                return mk(mid)
            if fm == fa:
                a, fa = mid, fm
            else:
                b = mid
        c = a + step / 2
        fc = F(c)
        if fc == 0 or fc == fa:
            return mk(b)
        return mk(a)
    except _SolveHole:
        return _ev().merge(*holes)


class _SolveHole(Exception):
    pass


# -- prorata (L §5.13) -------------------------------------------------------------------------------------

def m_e_prorata(self, n, env, ctx):
    from .evaluate import round_mode, merge
    # the operands in the order written, each check made once its own is known (L §8, what an operation decides); the
    # first that is a hole is the answer
    total = self.ev(n.total, env, ctx)
    if not isinstance(total, Hole):
        self.no_none(total, 'prorata', n.total, env)
    b = n.binds[0]
    rows, holes = self.weights([b], n.w, env, ctx, 'prorata', lambda ts: refuse(
        'RUN-WEIGHTS', 'prorata weights [%s] are negative or sum to 0' % ', '.join(ts)))
    k = self.ev(n.key, env, ctx)
    u = self.ev(n.u, env, ctx)
    if not isinstance(u, Hole):
        self.no_none(u, 'prorata', n.u, env)
        if u.q <= 0:
            raise refuse('RUN-DOMAIN', 'prorata with a step %s that is not positive' % fmt(u))
    # the mode is an operand like the others: read, and refused where it is no mode, before a hole of another prints
    mode = None
    if n.rest in ('none', 'last'):
        mn = n.mode
        if getattr(mn, '_r', None) and mn._r[0] == 'axismode':
            mode = Code('rounding', self.axis_option(mn._r[1], ctx))
        else:
            mode = self.ev(mn, env, ctx)
        if not isinstance(mode, Hole):
            self.no_none(mode, 'prorata', mn, env)
            if not isinstance(mode, Code) or mode.kind != 'rounding':
                raise refuse('LOAD-UNIT', 'prorata: the mode is %s' % fmt(mode))
    for h in (total, merge(*holes) if holes else None, k, u, mode):
        if isinstance(h, Hole):
            return h
    keys = [e2[b.var] for e2, x, w in rows]
    ws = [w for e2, x, w in rows]
    from .values import vkey
    pos = [i for i, x in enumerate(keys) if vkey(x) == vkey(k)]
    # L §5.13 step 1: "A key k that the binding leaves out (its where false) has share 0"; the split is still made, so
    # its refusals stand
    out_k = not pos
    i_k = pos[0] if pos else 0
    u0 = ws[0].u if ws else ()
    wq = []
    for w in ws:
        f = U.conv(w.u, u0) if w.u != u0 else Fraction(1)
        if f is None:
            raise refuse('LOAD-UNIT', 'prorata: weights of different units')
        wq.append(w.q * f)
    tot_w = sum(wq)
    if getattr(n.u, '_stepflex', False):
        u = Num(u.q, total.u)
    f = U.conv(u.u, total.u) if u.u != total.u else Fraction(1)
    if f is None:
        raise refuse('LOAD-UNIT', 'prorata: the step %s and the total %s have different units' % (fmt(u), fmt(total)))
    step = u.q * f
    enc = None
    T_ = total.q
    raw = [T_ * w / tot_w for w in wq]
    if n.rest in ('none', 'last'):
        if n.rest == 'none' or i_k != len(raw) - 1:
            q = round_mode(raw[i_k] / step, mode.word) * step
        else:
            # what the rounded shares leave of the total: it carries the total's interval (L §7.3)
            rest = sum(round_mode(r / step, mode.word) * step for r in raw[:-1])
            q = T_ - rest
            enc = total.enc and H.plus(total.enc, (-rest, -rest))
    else:
        if (T_ / step).denominator != 1:
            raise refuse('RUN-PRORATA', '%s isn\'t a whole number of %s' % (fmt(total), fmt(u)))
        # L §5.13 rest largest: each raw share "rounded toward zero to u (down)"; the leftover units "each of the
        # total's sign" go to the largest remainders |raw_j - share_j|, "so a negative total's shares are the negatives
        # of its absolute value's": split |total| and give back the sign
        sign = -1 if T_ < 0 else 1
        T_ = abs(T_)
        raw = [T_ * w / tot_w for w in wq]
        import math
        down = [math.floor(r / step) for r in raw]
        rems = [r - d * step for r, d in zip(raw, down)]
        left = int(T_ / step) - sum(down)
        order = sorted(range(len(raw)), key=lambda i: -rems[i])
        give = set(order[:left])
        if 0 < left < len(raw):
            edge = rems[order[left - 1]]
            tied = [i for i in range(len(raw)) if rems[i] == edge]
            inside = [i for i in tied if i in give]
            if len(inside) != len(tied):
                # the tie changes which keys take a unit: ties by decides it (D-5)
                if not n.tie:
                    raise refuse('RUN-TIE', 'prorata has a tie at %s that changes the result, and no ties by' %
                                 ', '.join(fmt(keys[i]) for i in tied))
                def term(i, j):
                    e2 = dict(env)
                    e2[b.var] = keys[i]
                    return self.ev(n.tie[j], e2, ctx)
                # the ties by's order, a later term read only among the keys still tied (tally 2.1.7 R1, #116)
                need = len(inside)
                taken = []
                for g in self.tie_order('prorata', tied, term, len(n.tie)):
                    if isinstance(g, Hole):
                        return g
                    if len(taken) < need < len(taken) + len(g):
                        raise refuse('RUN-TIE', 'prorata has a tie at %s that changes the result, and its ties by '
                                     'doesn\'t break it' % ', '.join(fmt(keys[i]) for i in tied))
                    if len(taken) >= need:
                        break
                    taken.extend(g)
                give = (give - set(tied)) | set(taken)
        q = sign * (down[i_k] + (1 if i_k in give else 0)) * step
    if out_k:
        q = Fraction(0)
    cur = n._money
    if cur is not None:
        if (q / CURRENCIES[cur]).denominator != 1:
            raise refuse('LOAD-UNIT', 'prorata to money: the step %s is not a whole number of minor units' % fmt(u))
        return Money(q, cur, enc)
    return Num(q, total.u, enc=enc)


# -- fill (L §5.12) -----------------------------------------------------------------------------------------

def m_fill_keys(self, nodes, convs, doms, env, ctx):
    keys = []
    for kn, conv, dom in zip(nodes, convs, doms):
        if conv[0] == 'lit':
            k = conv[1]
        elif conv[0] == 'axis':
            k = Key(conv[1], self.axis_option(conv[1], ctx))
        else:
            kv = self.ev(kn, env, ctx)
            if isinstance(kv, Hole):
                return None, kv
            if kv is NONE:
                raise refuse('RUN-NONE', 'a key is none here')
            k = self.to_key(kv, conv, dom, kn)
        keys.append(k)
    return keys, None


def m_e_fillread(self, n, env, ctx):
    from .model import _kv
    qid = n._r[1]
    fi = self.m.checker.fill_infos[qid]
    fkeys, h = self.fill_keys(n._fkeys, n._fconvs, fi['fdoms'], env, ctx)
    if h is not None:
        return h
    tkeys, h = self.fill_keys(n._tkeys, n._convs, fi['sdoms'] + fi['ddoms'], env, ctx)
    if h is not None:
        return h
    takes = self.fill_cell(qid, fkeys, ctx)
    hit = takes.get(tuple(_kv(k) for k in tkeys))
    if hit is None:
        t = fi['taken']
        return Money(0, t.cur) if t.k == 'money' else Num(0, t.u or ())
    v, coll = hit
    self.cur.merge(coll)
    return v


def m_fill_cell(self, qid, fkeys, ctx):
    from .model import _kv
    from .evaluate import Coll
    if ctx.path is not None and qid not in getattr(self.m, 'random_fills', ()):
        ctx = ctx.but(path=None)
    ck = ('fill', qid, tuple(_kv(k) for k in fkeys), ctx.key()) + self.sees_key(ctx)
    hit = self.memo.get(ck)
    if hit is not None:
        v, err, coll = hit
        if err is not None:
            self.cur.merge(coll)
            raise err
        return v
    if ck in self.active:
        raise refuse('RUN-CYCLE', 'fill %s reads itself through a computed key' % qid)
    self.active.add(ck)
    c = Coll()
    self.stack.append(c)
    err = None
    v = None
    try:
        v = self.fill_compute(qid, fkeys, ctx)
    except TallyError as e:
        err = e
    finally:
        self.stack.pop()
        self.active.discard(ck)
    self.memo[ck] = (v, err, c)
    if err is not None:
        self.cur.merge(c)
        raise err
    return v


def m_lots_holes(self, sups, dems, s, ctx):
    """{supply key: HOLE-LOTS hole} for the lots held before the run (observed acquisitions dated before S that the
    fill binds and nothing books) at a place whose opening reading at S states another sum (L §5.17 Lots, §8.1:
    `<place>: the lots held before <S> sum to <a>, the opening reading states <b>`). The lots held are the pre-run
    observations a side binds, into the place less out of it, unit by unit."""
    from .model import _kv
    from .values import Thing
    S = self.m.S
    pre = {}
    members = []
    for k, e2, v, c in sups:
        members.append(('supply', k, e2))
    for k, e2, v, c in dems:
        members.append(('demand', k, e2))
    seen = set()
    by_key = {}
    for what, k, e2, in members:
        for var, x in e2.items():
            if not isinstance(x, Mv):
                continue
            src = x.src if x.src is not None else None
            if src is None:
                try:
                    src = self.mv_record(x, ctx)
                except TallyError:
                    continue
            if getattr(src, 'status', None) != 'observed' or not isinstance(getattr(src, 'day', None), datetime.date) \
                    or not src.day < S:
                continue
            for lg in src.legs:
                for p, sg in ((lg.to, 1), (lg.frm, -1)):
                    if not isinstance(p, Thing) or not isinstance(lg.amount, Num):
                        continue
                    if what == 'supply':
                        by_key.setdefault(k, set()).add(p.name)
                    if (src.id, lg.name, p.name) in seen:
                        continue
                    seen.add((src.id, lg.name, p.name))
                    u = lg.unit or '*'
                    pre[(p.name, u)] = pre.get((p.name, u), Fraction(0)) + sg * lg.amount.q
    if not pre:
        return {}
    opening = {}
    for iid, place, unit, r in self.readings(self.tctx(ctx)):
        if iid != 'opening' or r.instant[0] != S:
            continue
        val = r.val
        if isinstance(val, Num):
            u = unit or '*'
            opening[(place, u)] = val
    bad = {}
    for (place, u), a in sorted(pre.items()):
        ov = opening.get((place, u))
        if ov is None and u != '*':
            ov = opening.get((place, '*'))
        if ov is None:
            continue
        if ov.q != a:
            unit = u if u != '*' else None
            atxt = fmt(Num(a, ov.u, money=ov.money)) if ov.money else fmt(Num(a, ov.u))
            q = ('%s: the lots held before %s sum to %s, the opening reading states %s' % (place, S, atxt, fmt(ov)),
                 place)
            bad[place] = q
    out = {}
    for k, places in by_key.items():
        qs = [bad[p] for p in sorted(places) if p in bad]
        if qs:
            out[k] = Hole(qs)
    return out


def m_fill_compute(self, qid, fkeys, ctx):
    """The procedure of L §5.12: arcs, sort, start, take; with the holes rule."""
    import functools
    from .model import _kv
    from .evaluate import Coll, merge
    s = self.m.fills[qid]
    fi = self.m.checker.fill_infos[qid]
    env0 = {b.var: self.keyval(k) for b, k in zip(s.binds, fkeys)}

    def run(fn):
        c = Coll()
        self.stack.append(c)
        try:
            v = fn()
        finally:
            self.stack.pop()
        return v, c

    def side(expr, binds, what):
        out = []
        if binds:
            # L §5.12 Sides: "A key whose membership in a side is a hole (its binding's day, span or where a hole,
            # §5.7) takes part with every arc of it a hole condition carrying those questions"
            mem = list(self.members(binds, env0, ctx, possible=True))
        else:
            mem = [(env0, True)]
        for e2, st in mem:
            if isinstance(st, tuple) and st[0] == 'domainhole':
                raise NotYet('fill %s: a side whose binding over an index has a hole span' % qid)
            v, c = run(lambda: self.ev(expr, e2, ctx))
            if v is NONE and isinstance(st, Hole):
                v = st
            if v is NONE:
                raise refuse('RUN-NONE', 'a %s of fill %s is none here' % (what, qid))
            if isinstance(v, Num) and v.q < 0:
                raise refuse('RUN-NEG', 'negative amount %s for fill %s' % (fmt(v), qid))
            key = tuple(_kv(e2[b.var]) for b in binds)
            out.append((key, e2, v, c))
            if isinstance(st, Hole):
                held[key, what] = st
        return out
    held = {}
    sups = side(s.supply, s.sbinds, 'supply')
    dems = side(s.demand, s.dbinds, 'demand')
    lots = self.lots_holes(sups, dems, s, ctx)
    if lots:
        # HOLE-LOTS (L §5.17 Lots, §8.1): the lots held before the run disagree with the opening reading that anchors
        # their sum: each such lot is a hole carrying the question
        sups = [(k, e2, lots.get(k, v) if not isinstance(v, Hole) else v, c) for k, e2, v, c in sups]
    tt = fi['taken']
    unit = tt.u or ()
    arcs = []
    takes = {}
    for sk, se, sv, sc_ in sups:
        for dk, de, dv, dc_ in dems:
            env = dict(se)
            env.update(de)

            def arc_eval():
                try:
                    return self.ev(s.arc, env, ctx)
                except TallyError as e:
                    if load_now(e):
                        raise
                    raise refuse(e.code, 'fill %s, the arc of (%s; %s): %s' % (
                        qid, ', '.join(fmt(se[b.var]) for b in s.sbinds), ', '.join(fmt(de[b.var]) for b in s.dbinds),
                        e.msg))
            a, ac = run(arc_eval)
            if a is False:
                takes[sk + dk] = (Num(0, unit, money=tt.k == 'money'), ac)
                continue
            if a is NONE:
                raise refuse('RUN-NONE', 'the arc of fill %s is none here' % qid)
            hm = [h for h in (held.get((sk, 'supply')), held.get((dk, 'demand'))) if h is not None]
            if hm:
                # a key whose membership is a hole: every arc of it is a hole condition (L §5.12 Sides)
                a = merge(*(hm + ([a] if isinstance(a, Hole) else [])))
            ords, oc = run(lambda: [self.ev(o, env, ctx) for o in s.order])
            for o in ords:
                if isinstance(o, Hole):
                    from .evaluate import CARRY, HoleSignal
                    if o.qs and all(CARRY.get(q) for q in o.qs):
                        # only a window leaves the order open, through a reader that asks for one day: HOLE-IMPRECISE
                        # (L §5.12 step 2, §4.4's list; tally 2.3)
                        raise HoleSignal(o)
                    raise refuse('RUN-ORDER', 'fill %s: the order of the arc (%s; %s) is a hole' % (
                        qid, ', '.join(fmt(se[b.var]) for b in s.sbinds), ', '.join(fmt(de[b.var]) for b in s.dbinds)))
            ties, tc = run(lambda: [self.ev(o, env, ctx) for o in (s.tie or [])])
            for o in ties:
                if isinstance(o, Hole):
                    raise refuse('RUN-ORDER', 'fill %s: the ties by of an arc is a hole' % qid)
            ac.merge(oc)
            ac.merge(tc)
            arcs.append({'sk': sk, 'dk': dk, 'se': se, 'de': de, 'sv': sv, 'dv': dv, 'a': a, 'ord': ords,
                         'tie': ties, 'c': ac, 'sc': sc_, 'dc': dc_})

    def cmp1(a, b, arc):
        # L §4.4: a comparison on a window "is decided when the whole interval lies on one side", and "a value
        # compared with itself is decided" (x <= x even for a window); L §5.12 Sort: "An order that can't be decided
        # (a hole) is refused (RUN-ORDER)"
        from .values import Iv
        if isinstance(a, Iv) or isinstance(b, Iv):
            lt = self.iv_compare('<', a, b, None)
            gt = self.iv_compare('>', a, b, None)
            if lt is True:
                return -1
            if gt is True:
                return 1
            if lt is False and gt is False:
                return 0
            # only a window leaves the order open: no day of it gives the refusal (L §5.12 step 2, #213)
            raise _OpenOrder(a if isinstance(a, Iv) else b)
        return self.cmp3(a, b, None)

    def cmpv(x, y, k):
        for a, b in zip(x[k], y[k]):
            r = cmp1(a, b, x)
            if r:
                return r
        return 0
    def sort_groups(arcs):
        arcs = sorted(arcs, key=functools.cmp_to_key(lambda x, y: cmpv(x, y, 'ord') or cmpv(x, y, 'tie')))
        groups = []
        for x in arcs:
            if groups and cmpv(groups[-1][0], x, 'ord') == 0 and cmpv(groups[-1][0], x, 'tie') == 0:
                groups[-1].append(x)
            else:
                groups.append([x])
        return groups

    def simulate(seq, log=None):
        R = {sk: (sv, sc_) for sk, se, sv, sc_ in sups}
        Q = {dk: (dv, dc_) for dk, de, dv, dc_ in dems}
        out = {}

        def step(x):
            (r, rc), (q, qc) = R[x['sk']], Q[x['dk']]
            c = Coll()
            c.merge(x['c'])
            c.merge(rc)
            c.merge(qc)
            zero = lambda v: isinstance(v, Num) and v.q == 0
            if any(zero(v) and v.enc is None for v in (r, q)):
                out[x['sk'] + x['dk']] = (Num(0, unit, money=tt.k == 'money'), c)
                return
            if (zero(r) or zero(q)) and any(isinstance(v, Hole) for v in (r, q, x['a'])):
                # a side ≈ 0 decides the take on its number; the take has its interval, and leaves the known sides
                # with it (L §7.3)
                e = [_ev().enc_of(v, unit) for v in (r, q) if isinstance(v, Num)]
                e = (None, None) if any(p[0] is None for p in e) else (min(p[0] for p in e), min(p[1] for p in e))
                t = Num(0, unit, money=tt.k == 'money', enc=e)
                out[x['sk'] + x['dk']] = (t, c)
                for side, k, v in ((R, x['sk'], r), (Q, x['dk'], q)):
                    if isinstance(v, Num):
                        side[k] = (_ev().arith('-', v, t, None, None, None), c)
                return
            if isinstance(r, Hole) or isinstance(q, Hole) or isinstance(x['a'], Hole):
                h = merge(*[v for v in (r, q, x['a']) if isinstance(v, Hole)])
                out[x['sk'] + x['dk']] = (h, c)
                R[x['sk']] = (h, c)
                Q[x['dk']] = (h, c)
                return
            f = U.conv(q.u, r.u) if q.u != r.u else Fraction(1)
            if f is None:
                # supply and demand "share one unit" (L §5.12); one load couldn't see is checked here, value by value
                # (L §3.2, §8.4: RUN-DOMAIN) (MC-X-F10)
                raise refuse('RUN-DOMAIN', 'fill %s: the supply %s and the demand %s of the arc (%s; %s) have '
                                           'different units' % (
                                               qid, fmt(r), fmt(q), ', '.join(fmt(x['se'][b.var]) for b in s.sbinds),
                                               ', '.join(fmt(x['de'][b.var]) for b in s.dbinds)))
            qq = q.q * f
            t = min(r.q, qq)
            enc = renc = qenc = None
            if r.enc is not None or q.enc is not None:
                # min(R_s, Q_d) and the two subtractions pass the interval on (L §7.3)
                re_, qe = _ev().enc_of(r), _ev().enc_of(q, r.u)
                enc = renc = qenc = (None, None)
                if re_[0] is not None and qe[0] is not None:
                    enc = tuple(min(a, b) for a, b in zip(re_, qe))
                    renc = (re_[0] - enc[1], re_[1] - enc[0])
                    qenc = ((qe[0] - enc[1]) / f, (qe[1] - enc[0]) / f)
            tv = Num(t, r.u, money=r.money, enc=enc)
            out[x['sk'] + x['dk']] = (tv, c)
            R[x['sk']] = (Num(r.q - t, r.u, money=r.money, enc=renc), c)
            Q[x['dk']] = (Num(q.q - t / f, q.u, money=q.money, enc=qenc), c)
        for x in seq:
            before = (R[x['sk']][0], Q[x['dk']][0])
            step(x)
            if log is not None:
                log.append((x, before[0], before[1], out[x['sk'] + x['dk']][0], R[x['sk']][0], Q[x['dk']][0]))
        return out
    import itertools

    def ordered_takes(arcs, log=None, every=False):
        """every: a tie is tested in every order of its arcs (up to 6), not only reversed (the open order's days)."""
        groups = sort_groups(arcs)
        seq = [x for g in groups for x in g]
        res = simulate(seq, log)
        for i, g in enumerate(groups):
            if len(g) < 2:
                continue
            orders = itertools.permutations(g) if every and len(g) <= 6 else [reversed(g)]
            alts = [simulate([x for gg in groups[:i] for x in gg] + list(o) + [x for gg in groups[i + 1:] for x in gg])
                    for o in orders]
            if any(_vk(res[k][0]) != _vk(alt[k][0]) for alt in alts for k in res):
                raise refuse('RUN-TIE', 'fill %s has a tie at %s that changes the result, and %s' % (
                    qid, '; '.join('(%s; %s)' % (', '.join(fmt(x['se'][b.var]) for b in s.sbinds),
                                                 ', '.join(fmt(x['de'][b.var]) for b in s.dbinds)) for x in g),
                    'its ties by doesn\'t break it' if s.tie else 'no ties by'))
        return res

    log = [] if getattr(self, 'fill_trace', None) is not None else None
    try:
        res = ordered_takes(arcs, log)
    except _OpenOrder as e:
        res = self.open_order_takes(qid, arcs, ordered_takes, e.iv)
    if log is not None:
        # explain of a fill take (E §10): the arcs in order, the remaining supply and demand before and after each
        self.fill_trace.append((qid, tuple(_kv(k) for k in fkeys), s, log))
    takes.update(res)
    return takes


class _OpenOrder(Exception):
    """An order term a window leaves undecided (L §5.12 step 2)."""

    def __init__(self, iv):
        Exception.__init__(self)
        self.iv = iv


def m_open_order_takes(self, qid, arcs, ordered_takes, iv):
    """A fill whose order only a window leaves open (L §5.12 step 2, #213): every take is the window's hole
    (HOLE-IMPRECISE, L §4.4), carrying every unknown day the order rests on; no pass per day (tally 2.3, G3)."""
    from .values import Iv
    from .evaluate import carry_hole, iv_carry

    def unknown(v):
        return (v.window_text(), tuple(sorted(str(w) for w in iv_carry(v))))
    names = sorted(set(unknown(v) for x in arcs for v in x['ord'] + x['tie'] if isinstance(v, Iv)))
    first = {}
    for x in arcs:
        for v in x['ord'] + x['tie']:
            if isinstance(v, Iv):
                first.setdefault(unknown(v), v)
    # the question the sort met, carrying every unknown day the order rests on
    hole = carry_hole(Hole([('date within %s not precise enough for the order of fill %s' % (iv.window_text(), qid),
                             iv.origin[1] if iv.origin else qid)]), iv, *[first[n] for n in names])
    # the arcs in a fixed order of their own, so no tie is asked: every take is the hole whatever the order (an
    # undecided comparison is no tie; the reader's finding 2)
    return dict((k, (hole, c)) for k, (v, c) in
                ordered_takes([dict(x, ord=[Num(j, ())], tie=[]) for j, x in enumerate(arcs)]).items())


def _vk(v):
    from .values import vkey
    return vkey(v)
