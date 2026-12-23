"""What LOAD-ASKONLY says of a query beside what is booked, in a def that an ask or a `check` reads too (tally 2.3.2,
rulings 69 and 77): who reads it, and the form that gives each reader the query's own figure, put in the query's place
as printed: what is booked stands outside the query. Where the text's own expression has no such form, or one that
can't be shown to load, a sentence says what to write."""
from .dists import CONTINUOUS
from .errors import LoadError
from .node import walk
from .values import CURRENCIES

FLIP = {'<': '>', '>': '<', '<=': '>=', '>=': '<=', '==': '==', '!=': '!='}
GENERAL = {'mean': 'bal(x, d) + mean(y)', 'quantile': 'bal(x, d) + quantile(y, q)'}
OWN = 'give each reader a query of its own'


class NoForm(Exception):
    """The text's own expression has no form to print; says what to write instead."""


def advice(ck, n, item):
    """`, and ask <id> reads <item>: write <form>` for query n of a def that an ask reads too, else nothing."""
    ask = reader(ck, item)
    if ask is None or n.where is not None or not known(ck, n):
        return ''
    old, ck.query_held = ck.query_held, False
    try:
        text = 'write ' + form(ck, n, item)
    except NoForm as e:
        text = str(e)
    finally:
        ck.query_held = old
    return ', and %s %s reads %s: %s' % ('check' if ask.form == 'check' else 'ask', ask.id, item[1], text)


def readers(ck, item):
    """A def or a fill, and all that read it, through others too."""
    seen, stack = {item}, [item]
    while stack:
        x = stack.pop()
        for r, ts in ck.edges.items():
            if r not in seen and ts.get(x, set()) - {'pin'} and r[0] in ('def', 'fill', 'ask'):
                seen.add(r)
                stack.append(r)
    return seen


def reader(ck, item):
    """The first ask, in the text's order, that reads a def or a fill."""
    seen = readers(ck, item)
    return next((a for a in ck.m.asks if ('ask', a.id) in seen), None)


def known(ck, n):
    """Whether query n has a closed form with what is booked known."""
    old, ck.query_held = ck.query_held, True
    try:
        ck.closed_form(n)
    except LoadError:
        return False
    finally:
        ck.query_held = old
    return True


def pinned(ck, n, item):
    """Whether a sample pin gives n's own draw for some reader: round n, round a read of its def, or in an ask, whose
    pins the walk sees. A pin gives a share the draw's value, and leaves a distribution's function as it is. A scenario
    file of the run may hold one, or another draw, which this load doesn't see: with any, it is so (ruling 82)."""
    if len(ck.m.all_worlds) > 1:
        return True
    facts = {(x._r[1], x._r[2]) for x in n._closed[1]}
    if any(getattr(p, 'sample', False) and (p.kindname, p.info.id) in facts for a in ck.m.asks for p in a.pins):
        return True
    seen = readers(ck, item)
    for fact, it, e in ck.sample_pins:
        if fact in facts and (it[0] == 'ask' or any(
                x is n or getattr(x, '_r', None) and x._r[0] == 'read' and tuple(x._r[1:3]) in seen for x in walk(e))):
            return True
    return False


def smooth(ck, n):
    """Whether the draw of a share can be of a continuous distribution, whose pmf no reader has."""
    fams, seen, stack = set(), set(), [n._closed[1][0]]
    while stack:
        x = stack.pop()
        while x.k in ('paren', 'to', 'asif'):
            x = x.e
        r = getattr(x, '_r', None)
        if x.k == 'dist':
            fams.add(x.fn)
        elif x.k == 'if':
            stack += [x.a, x.b]
        elif r is None or r[0] != 'read' or r[1] not in ('def', 'input') or r[2] in ck.pinned_defs:
            return True
        elif r[1:3] not in seen:
            seen.add(r[1:3])
            d = ck.m.defs[r[2]] if r[1] == 'def' else ck.m.inputs[r[2]]
            vals = [rv.node.value for vs in d.rules.values() for rv in vs] if r[1] == 'def' else \
                [w.val[1] if isinstance(w.val, tuple) and w.val and w.val[0] == 'node' else None for w in d.rows]
            if None in vals:
                return True
            stack += vals
    return not fams or any(f in CONTINUOUS for f in fams)


def step(to):
    """The step of `to u` as a number, None where only a run knows it."""
    if to.k == 'call' and to.name == 'minor':
        return CURRENCIES.get(to.args[0].v)
    return getattr(to, '_val', None) if to.k == 'num' else None


def form(ck, n, item):
    """The form, in parentheses where its outer sign is one of `+ - * /`."""
    from .check import form_txt as txt
    drawn = lambda x: ck.is_random(x, booked=False)
    dyn = lambda x: ck.numcls(x._t) == 'dyn'
    to = getattr(n, '_to', None)
    whole = lambda q: q if to is None else '(%s to %s)' % (q, txt(to))
    u = None if to is None else step(to)

    def strip(x):
        while x.k == 'paren':
            x = x.e
        return x

    def general():
        raise NoForm(OWN if to is not None else 'write what is booked outside the query, as ' + GENERAL[n.fn])

    def out(x, fn, last=''):
        """fn(x) with what is booked beside the draw outside it, and whether an outer sign is left bare."""
        x = strip(x)
        ask = lambda t: whole('%s(%s%s)' % (fn, t, last))
        if ck.affine(x) is not None:
            return ask(txt(x)), False
        if x.k != 'bin' or x.op not in ('+', '-', '*', '/') or drawn(x.l) and drawn(x.r):
            general()
        left = drawn(x.l)
        d, o = (x.l, x.r) if left else (x.r, x.l)
        if x.op == '/' and not left:
            general()
        if to is not None and not (x.op in '+-' and o._t.k == 'money' and u and
                                   (CURRENCIES[o._t.cur] / u).denominator == 1):
            raise NoForm(OWN)       # the query rounds the whole: only an amount on its step can leave it
        put = lambda t: '%s %s %s' % ((t, x.op, txt(o)) if left else (txt(o), x.op, t))
        if fn == 'quantile' and (x.op in '*/' or x.op == '-' and not left):
            # it turns over where a factor is below 0, and under a minus
            if ck.affine(d) is None:
                general()
            turned = ask('-(%s)' % txt(strip(d)))
            if x.op == '-':
                return '%s + %s' % (txt(o), turned), True
            return '(if %s >= 0 * %s then %s else -(%s))' % (
                txt(o), txt(o), put(ask(txt(strip(d)))), put(turned)), False
        inner, bare = out(d, fn, last)
        return put('(%s)' % inner if bare and d.k == 'paren' else inner), True

    if n.fn != 'share':
        t, bare = out(n.arg, n.fn, '' if n.q is None else ', ' + txt(n.q))
        return '(%s)' % t if bare else t
    c = strip(n.arg)
    x, y, op = (c.l, c.r, c.op) if drawn(c.l) else (c.r, c.l, FLIP[c.op])
    if pinned(ck, n, item) or op in ('==', '!=') and smooth(ck, n):
        raise NoForm(OWN)
    own_def = dyn(x) or dyn(y)      # a leg, a sum of legs: a unit only a run knows, which cdf refuses
    a, b = ('x + y', 'z') if own_def else (txt(x), txt(y))
    if op in ('<', '>='):
        a, b, op = '-(%s)' % a, '-(%s)' % b, FLIP[op]
    text = whole('%s(%s, %s)' % ('pmf' if op in ('==', '!=') else 'cdf', a, b))
    if op in ('>', '!='):
        if to is not None and (not u or (1 / (2 * u)).denominator != 1):
            raise NoForm(OWN)       # 1 less the rounded chance is the chance rounded only where 1 is an even step
        text = '(1 - %s)' % text
    if own_def:
        raise NoForm('write what is booked in a def that states its unit, x, as ' + text)
    return text
