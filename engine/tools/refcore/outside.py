"""What LOAD-ASKONLY says of a query beside what is booked, in a def that an ask or a `check` reads too (tally 2.3.2,
ruling 69): who reads it, and the form in which the walk and that reader get one figure, what is booked outside the
query. The text's own expression where one side of each sum or product is what is booked; else the general form."""
from .errors import LoadError
from .node import walk

FLIP = {'<': '>', '>': '<', '<=': '>=', '>=': '<=', '==': '==', '!=': '!='}
GENERAL = {'mean': 'bal(x, d) + mean(y)', 'quantile': 'bal(x, d) + quantile(y, q)'}


class Long(Exception):
    """The text's own expression has no short form."""


def advice(ck, n, item):
    """`, and ask <id> reads <item>: write <form>` for query n of a def that an ask reads too, else nothing."""
    ask = reader(ck, item)
    if ask is None or n.where is not None or not known(ck, n):
        return ''
    old, ck.query_held = ck.query_held, False
    try:
        text = form(ck, n, item)
    except Long:
        text = 'what is booked outside the query, as %s' % GENERAL[n.fn]
    finally:
        ck.query_held = old
    return ', and %s %s reads %s: write %s' % ('check' if ask.form == 'check' else 'ask', ask.id, item[1], text)


def reader(ck, item):
    """The first ask, in the text's order, that reads a def or a fill, through others too."""
    seen, stack = {item}, [item]
    while stack:
        x = stack.pop()
        for r, ts in ck.edges.items():
            if r not in seen and ts.get(x, set()) - {'pin'} and r[0] in ('def', 'fill', 'ask'):
                seen.add(r)
                stack.append(r)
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
    """Whether an `as if` of n's own def pins a sample around it."""
    info = ck.m.defs.get(item[1]) if item[0] == 'def' else None
    return info is not None and any(
        x.k == 'asif' and any(getattr(p, 'sample', False) for p in x.pins) and any(y is n for y in walk(x.e))
        for vers in info.rules.values() for rv in vers for x in walk(rv.node))


def form(ck, n, item):
    from .check import form_txt as txt
    drawn = lambda x: ck.is_random(x, booked=False)
    to = getattr(n, '_to', None)
    whole = lambda q: q if to is None else '(%s to %s)' % (q, txt(to))

    def strip(x):
        while x.k == 'paren':
            x = x.e
        return x

    def out(x, fn, last=''):
        """fn(x) with what is booked beside the draw outside it."""
        x = strip(x)
        ask = lambda t: whole('%s(%s%s)' % (fn, t, last))
        if ck.affine(x) is not None:
            return ask(txt(x))
        if x.k != 'bin' or x.op not in ('+', '-', '*', '/') or drawn(x.l) and drawn(x.r):
            raise Long()
        left = drawn(x.l)
        d, o = (x.l, x.r) if left else (x.r, x.l)
        put = lambda t: '%s %s %s' % ((t, x.op, txt(o)) if left else (txt(o), x.op, t))
        if fn == 'quantile' and (x.op in '*/' or x.op == '-' and not left):
            # it turns over where a factor is below 0, and under a minus
            if ck.affine(d) is None:
                raise Long()
            turned = ask('-(%s)' % txt(strip(d)))
            if x.op == '-':
                return '%s + %s' % (txt(o), turned)
            return '(if %s >= 0 * %s then %s else -(%s))' % (txt(o), txt(o), put(ask(txt(strip(d)))), put(turned))
        inner = out(d, fn, last)
        return put('(%s)' % inner if d.k == 'paren' and ck.affine(d) is None else inner)

    if n.fn != 'share':
        return out(n.arg, n.fn, '' if n.q is None else ', ' + txt(n.q))
    c = strip(n.arg)
    x, y, op = (c.l, c.r, c.op) if drawn(c.l) else (c.r, c.l, FLIP[c.op])
    if pinned(ck, n, item):     # a pin gives a mean the sample's value, and leaves a distribution's function as it is
        return '(if %s %s %s then 1 else 0)' % (out(x, 'mean'), op, txt(y))
    a, b = txt(x), txt(y)
    if op in ('<', '>='):
        a, b, op = '-(%s)' % a, '-(%s)' % b, FLIP[op]
    text = whole('%s(%s, %s)' % ('pmf' if op in ('==', '!=') else 'cdf', a, b))
    if op in ('>', '!='):
        text = '1 - ' + text
    if any(ck.numcls(s._t) == 'dyn' for s in (x, y)):
        text += ', with an amount whose unit only a run knows (a leg, a sum of legs) in a def that states its unit'
    return text
