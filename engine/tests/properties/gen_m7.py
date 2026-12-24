"""M7's property generator (T, issue #289; PROPERTIES.md § M7). Standard library only.

Writes m7.corpus, in kernel.corpus's form (gen.py's netstrings: law, case, variant, argument words, file table): small
random realities whose asks are answered by their courses (L §5.16). Each is made as a tree (m7/tree.py) with two
readings, Tally's text and an enumeration in Python, so laws_m7.py can hold refcore's stored lines, and the runner
the engine's, to a second method: the value, how many courses `where` kept, how many there were, and the horizon.

The law `courses`, fifteen families of seven texts, each text with four asks or more. They lean on what can print a wrong
number:

- `twice`   a draw read in two terms of one figure, through two defs, and again in `where`;
- `dates`   one draw read at two or three law dates under different distributions, by defs and by a movement;
- `chain`   a draw whose distribution reads the draw before it: stages that end, a level that feeds the next;
- `where`   `where` read before the value: on another draw, on the same one, on a condition that keeps the refused
            courses out, on one that keeps nothing (RUN-EMPTY);
- `stops`   `any`, `all`, `or`, `and`, `if` that stop early, beside operands that are refused (RUN-DIV);
- `walk`    balances whose movements book draws, a sweep that reacts, one draw read beside its own balance;
- `days`    movements whose day is drawn, asked before, between and after;
- `cuts`    outcomes known at a later cut, asked at three cuts, with movements booked before the outcome was known;
- `worlds`  a draw under two distributions side by side (`as if`), pinned (`with`), and with its outcome or its uniform
            fixed (`with sample`).

Six more on m7/forms.py, where chance meets what the bank and the rules say (#290's fix review of 2026-12-23):

- `stood`   a bank row in a plan's or a decision's place, on an earlier day, its own or a later one: the balance, the
            model's own account beside it, a forecast from before and after, a cut that doesn't see the row yet;
- `settled` a change known later, settled on the change's day, the plan's own or one between, by a plan or a row;
- `supposed` a rule that supposes an outcome (`as if {sample …}`), itself or in a def, under the asker's pin of it;
- `future`  a decision that reads a later plan's leg, its outcome shown by then or not;
- `busy`    several movements on one day, each leg read as far as its own booking;
- `looked`  a def that looks ahead with a `random` clause, asked, and read by a decision.

    python3 -I -B engine/tests/properties/gen_m7.py            -> writes m7.corpus
    python3 -I -B engine/tests/properties/gen_m7.py --check    -> exit 1 if m7.corpus isn't what the seeds give
"""
import datetime as dt
import os
import random
import re
import sys
from fractions import Fraction as F

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.dirname(HERE))
import properties.gen as G  # noqa: E402
from m7.courses import Empty, Hole, Refused, TooMany  # noqa: E402
from m7.forms import Ledger, Open  # noqa: E402
from m7.tree import Text  # noqa: E402

CORPUS = os.path.join(HERE, 'm7.corpus')
SEED = 20261223
CASES = 7       # per family
MOST = 700      # courses an ask may have: refcore takes about a second for a hundred
FEWEST = 3      # courses all but one of a text's asks must have
OPS = ['<', '<=', '>', '>=', '==', '!=']


def day(m, d):
    return dt.date(2030, m, d)


def now():
    """The balance a decision reads at its own point."""
    return ('bal', 'konto', ('at', 'now', 0))


class B:
    """One random text being made: its facts, and trees over them of a wanted type."""

    def __init__(self, r, name):
        self.r = r
        self.t = Text(name, day(6, 30), day(6, 30))
        self.t.months = r.choice([3, 3, 4])
        self.count = 0

    # -- facts

    def fact(self, name, type_, keys, rows):
        self.t.facts[name] = {'type': type_, 'keys': keys, 'rows': rows}

    def const(self, v, type_='num'):
        """A known figure, as a fact of its own (a figure an ask compares with is a row)."""
        for n, x in self.t.facts.items():
            if n[0] == 'k' and x['type'] == type_ and x['rows'][0][1] == v:
                return ('c', n)
        self.count += 1
        n = 'k%d' % self.count
        self.fact(n, type_, '', [(None, F(v), day(1, 1), None)])
        return ('c', n)

    def num(self, lo=-3, hi=5):
        return self.const(self.r.choice([F(self.r.randint(lo, hi)), F(self.r.randint(2 * lo, 2 * hi), 2)]))

    def money(self, lo=5, hi=60):
        return self.const(F(self.r.randint(100 * lo, 100 * hi), 100) if self.r.random() < 0.4 else
                          F(self.r.randint(lo, hi)), 'money PLN')

    def p(self):
        return F(self.r.choice([5, 10, 12, 20, 25, 30, 37, 40, 50, 60, 75, 90]), 100)

    def coins(self, name='coin', n=1):
        rows = [('*', ('binomial', n, self.p()), day(1, 1), None)]
        if self.r.random() < 0.4:
            rows.append((self.r.randint(1, self.t.months), ('binomial', n, self.p()), day(1, 1), None))
        self.fact(name, 'dist', 'm', rows)

    def lots(self, name='lot'):
        """A draw among the faces, and what each is worth; two faces may be worth the same, one may have no chance."""
        r = self.r
        weights = r.choice([[1, 1, 1], [2, 1, 1], [1, 2, 3], [3, 0, 1], [1, 4, 5], [0, 1, 1]])
        self.fact(name + '_w', 'num', 'f', [(f, F(w), day(1, 1), None) for f, w in zip(self.t.faces, weights)])
        self.fact(name, 'dist', 'm', [('*', ('discrete', ('v', name + '_w', ('at', 'f', 0))), day(1, 1), None)])
        self.worth()

    def worth(self):
        if 'worth' not in self.t.facts:
            v = self.r.choice([[1, 2, 3], [2, 2, 5], [-1, 0, 4], [3, 1, 1], [0, 1, 2]])
            self.fact('worth', 'num', 'f', [(f, F(x), day(1, 1), None) for f, x in zip(self.t.faces, v)])

    def define(self, name, type_, keys, rules, at=None):
        self.t.defs[name] = {'type': type_, 'keys': keys, 'at': at, 'rules': rules if isinstance(rules, list) else
                             [('base', rules, None)]}

    # -- trees over the draws in `self.atoms` (key -> a tree of type num)

    def atom(self, key):
        return self.r.choice(self.atoms)(key)

    def test(self, key):
        """A condition on one draw."""
        a = self.atom(key)
        if a[0] == 'v' and a[1] == 'worth' and self.r.random() < 0.6:
            return ('cmp', self.r.choice(['==', '!=']), a[2], ('face', self.r.choice(self.t.faces)))
        return ('cmp', self.r.choice(['==', '>=', '<', '!=']), a, ('lit', self.r.choice([0, 1])))

    def figure(self, key, depth=2):
        r = self.r
        if depth == 0:
            return self.atom(key)
        k = r.random()
        if k < 0.25:
            return (r.choice(['+', '-']), self.figure(key, depth - 1), self.figure(key, depth - 1))
        if k < 0.45:
            return ('*', self.figure(key, depth - 1), self.num() if r.random() < 0.6 else self.atom(key))
        if k < 0.75:
            return ('if', self.cond(key, depth - 1), self.figure(key, depth - 1),
                    self.num() if r.random() < 0.5 else self.figure(key, depth - 1))
        return (r.choice(['max', 'min']), self.figure(key, depth - 1), self.num())

    def cond(self, key, depth=1):
        r = self.r
        if depth == 0:
            return self.test(key)
        k = r.random()
        if k < 0.3:
            return ('cmp', r.choice(OPS), self.figure(key, depth - 1), self.num())
        if k < 0.75:
            return (r.choice(['and', 'or']), self.cond(key, depth - 1), self.cond(key, depth - 1))
        return ('not', self.test(key)) if k < 0.85 else self.test(key)

    def some_month(self):
        return ('m', self.r.randint(1, self.t.months))

    def span(self):
        a = self.r.randint(1, self.t.months - 1)
        return a, self.r.randint(a + 1, self.t.months)

    # -- asks

    def ask(self, kind, a, where=None, law=None, cut=None, pins=(), sample=()):
        level = self.level() if kind == 'quantile' else None
        self.t.asks.append({'name': 'q%d' % (len(self.t.asks) + 1), 'q': ('query', kind, a, where, level), 'law': law,
                            'cut': cut, 'with': tuple(pins), 'sample': tuple(sample)})

    def level(self):
        return self.const(F(self.r.choice([10, 25, 40, 50, 75, 90, 100]), 100))

    def about(self, e, where=None, **kw):
        """One of the three questions about a figure."""
        k = self.r.choice(['mean', 'share', 'quantile', 'share'])
        if k == 'share':
            e = ('cmp', self.r.choice(OPS), e, self.num())
        self.ask(k, e, where, **kw)


def twice(b):
    b.coins('coin')
    b.coins('trio', b.r.choice([2, 3]))
    b.lots()
    b.atoms = [lambda k: ('v', 'coin', k), lambda k: ('v', 'trio', k), lambda k: ('v', 'worth', ('v', 'lot', k))]
    at = ('at', 'm', 0)
    a, c = b.atom(at), b.atom(at)
    b.define('gain', 'num', 'm', (b.r.choice(['+', '-', '*']), a, ('if', b.cond(at, 0), ('*', a, b.num()), c)))
    b.define('other', 'num', 'm', b.figure(at))
    lo, hi = b.span()
    total = ('sum', 'm', 1, 2, ('v', 'gain', at))
    b.about(total)
    k = b.some_month()
    b.about((b.r.choice(['+', '-', 'max']), ('v', 'gain', k), ('v', 'other', k)))
    b.about(('-', total, ('v', 'gain', ('m', 2))), b.test(('m', b.r.randint(1, 2))))
    b.ask('share', ('cmp', b.r.choice(['==', '>', '<=']), ('v', 'gain', k), ('v', 'other', b.r.choice([k, ('m', 1)]))))
    top = ('query', 'quantile', ('v', 'gain', k), None, b.level())
    b.ask('share', ('cmp', b.r.choice(['==', '>=', '<']), ('v', 'gain', k), top))
    b.ask('mean', ('v', 'gain', k), ('cmp', '>=', ('v', 'gain', k), top))
    b.ask('share', (b.r.choice(['any', 'all']), 'm', lo, min(hi, lo + 1), ('cmp', b.r.choice(OPS), ('v', 'gain', at),
                                                                              ('v', 'coin', at))))


def dates(b):
    r = b.r
    ends = [day(2, r.randint(5, 20)), day(4, r.randint(5, 20))]
    spans = [(day(1, 1), ends[0]), (ends[0] + dt.timedelta(1), ends[1]), (ends[1] + dt.timedelta(1), None)]
    n = r.choice([1, 2, 3])
    b.fact('rain', 'dist', '', [(None, ('binomial', r.choice([n, n, 1]), b.p()), day(1, 1), s) for s in spans])
    b.fact('odds', 'num', '', [(None, b.p(), day(1, 1), s) for s in spans])
    b.fact('dom', 'int', '', [(None, F(r.randint(3, 25)), day(1, 1), None)])
    b.define('hit', 'dist', 'm', ('binomial', 1, ('c', 'odds')), ('dom', 'dom', int(b.t.facts['dom']['rows'][0][1])))
    where = [day(1, 1 + r.randint(0, 27)), day(3, r.randint(1, 28)), day(5, r.randint(1, 28))]
    for name, d in zip(('early', 'middle', 'late'), where):
        b.fact(name + '_day', 'date', '', [(None, d, day(1, 1), None)])
        b.define(name, 'num', '', r.choice([('w', 'rain'), ('*', ('w', 'rain'), b.num(1, 4)),
                                            ('if', ('cmp', '>=', ('w', 'rain'), ('lit', 1)), b.num(), b.num())]),
                 ('c', name + '_day'))
    b.atoms = [lambda k: ('w', 'early'), lambda k: ('w', 'late'), lambda k: ('v', 'hit', k), lambda k: ('w', 'middle')]
    b.t.moves = [{'name': 'pay', 'keys': 'm', 'on': ('dom', 'dom', int(b.t.facts['dom']['rows'][0][1])),
                  'at': ('dom', 'dom', int(b.t.facts['dom']['rows'][0][1])), 'when': None, 'from': 'world', 'to': 'konto',
                  'amount': ('round', ('*', b.money(), ('w', 'rain'))), 'reads': False}]
    two = ('cmp', r.choice(['==', '>', '<', '!=']), ('w', 'early'), ('w', r.choice(['late', 'middle'])))
    b.ask('share', two)
    b.about(('-', ('*', ('w', 'late'), b.num(1, 3)), ('*', ('w', 'early'), ('w', 'middle'))))
    b.about(b.figure(b.some_month()), b.test(b.some_month()))
    b.ask('mean', ('bal', 'konto', r.choice([day(3, 31), day(4, 30)])), r.choice([None, two]))
    b.ask('share', ('cmp', '>', ('bal', 'konto', day(2, 28)), b.money()), ('cmp', '>=', ('w', 'late'), ('lit', 1)))
    b.about(('+', ('w', 'rain'), ('*', ('w', 'early'), b.num())), law=r.choice([day(2, 28), day(5, 31)]))


def chain(b):
    r = b.r
    b.worth()
    f = b.t.faces
    shapes = [[[F(2, 10), F(7, 10), F(1, 10)], [0, F(4, 10), F(6, 10)], [0, 0, 1]],
              [[F(1, 2), F(1, 2), 0], [F(1, 4), F(1, 4), F(1, 2)], [F(3, 10), 0, F(7, 10)]],
              [[0, 1, 0], [F(3, 10), F(3, 10), F(4, 10)], [1, 0, 0]],
              [[F(6, 10), F(2, 10), F(2, 10)], [0, 1, 0], [F(1, 10), 0, F(9, 10)]]]
    go = r.choice(shapes)
    b.fact('go_to', 'num', 'ab', [('*', F(0), day(1, 1), None)] + [
        ((x, y), F(go[i][j]), day(1, 1), None) for i, x in enumerate(f) for j, y in enumerate(f) if go[i][j]])
    b.fact('begin', 'num', 'f', [(x, F(w), day(1, 1), None) for x, w in zip(f, r.choice([[1, 0, 0], [2, 1, 0], [1, 1, 1]]))])
    b.fact('dom', 'int', '', [(None, F(r.randint(1, 28)), day(1, 1), None)])
    before = ('at', 'm', -1)
    at = r.choice([None, ('dom', 'dom', int(b.t.facts['dom']['rows'][0][1]))])
    b.define('stage', 'dist', 'm', [
        ('first', ('discrete', ('v', 'begin', ('at', 'f', 0))), ('pos', 'm', '==', 1)),
        ('later', ('discrete', ('v2', 'go_to', ('v', 'stage', before), ('at', 'f', 0))), ('pos', 'm', '>', 1))], at)
    hi, lo = b.const(b.p()), b.const(b.p())
    b.define('level', 'dist', 'm', [
        ('first', ('binomial', b.const(2, 'int'), b.const(b.p())), ('pos', 'm', '==', 1)),
        ('later', ('binomial', b.const(r.choice([1, 2]), 'int'), ('if', ('cmp', '>=', ('v', 'level', before), ('lit', 1)), hi, lo)),
         ('pos', 'm', '>', 1))], at)
    here, n = ('at', 'm', 0), b.t.months
    is_ = lambda k, x: ('cmp', '==', ('v', 'stage', k), ('face', x))  # noqa: E731
    b.atoms = [lambda k: ('v', 'worth', ('v', 'stage', k)), lambda k: ('v', 'level', k)]
    b.ask('share', is_(('m', n), r.choice(f)))
    b.about(('sum', 'm', 1, n, ('v', 'worth', ('v', 'stage', here))), r.choice([None, is_(('m', 2), r.choice(f[:2]))]))
    b.ask('share', (r.choice(['any', 'all']), 'm', 1, n, is_(here, r.choice(f))))
    b.about(('-', ('sum', 'm', 1, n, ('v', 'level', here)), ('v', 'level', ('m', 1))))
    b.about(('*', ('v', 'level', ('m', 2)), ('v', 'level', ('m', 1))), ('cmp', '>=', ('v', 'level', ('m', 3)), ('lit', 1)))
    b.about(b.figure(('m', 2), 1), b.cond(('m', r.randint(1, 3)), 1))


def where(b):
    b.coins('coin')
    b.coins('trio', 2)
    b.lots()
    b.atoms = [lambda k: ('v', 'coin', k), lambda k: ('v', 'trio', k), lambda k: ('v', 'worth', ('v', 'lot', k))]
    one, two, three = ('m', 1), ('m', 2), ('m', 3)
    b.define('gain', 'num', 'm', b.figure(('at', 'm', 0)))
    b.about(('v', 'gain', one), b.cond(two))
    b.about(('v', 'gain', one), b.cond(one))
    b.about(('+', ('v', 'gain', one), ('v', 'gain', two)), ('and', b.test(one), b.cond(three, 1)))
    b.ask('mean', ('/', b.num(1, 5), ('v', 'coin', one)), ('and', ('cmp', '==', ('v', 'coin', one), ('lit', 1)),
                                                         b.test(two)))
    b.ask('mean', ('/', b.num(1, 4), ('v', 'coin', two)), ('cmp', b.r.choice(['==', '<']), ('v', 'coin', two), ('lit', 1)))
    b.about(('v', 'gain', two), ('cmp', '>', ('v', 'coin', one), b.const(b.r.choice([0, 0, 1]))))


def stops(b):
    r = b.r
    b.coins('coin')
    b.coins('trio', 2)
    b.atoms = [lambda k: ('v', 'coin', k), lambda k: ('v', 'trio', k)]
    here = ('at', 'm', 0)
    bad = ('cmp', r.choice(['>', '==', '>=']), ('/', b.num(1, 3), ('v', 'coin', here)), b.num(1, 3))
    b.define('broken', 'bool', 'm', bad)
    b.define('seen', 'bool', 'm', [
        ('first', b.test(here), ('pos', 'm', '==', 1)),
        ('later', ('or', ('v', 'seen', ('at', 'm', -1)), b.cond(here, 1)), ('pos', 'm', '>', 1))])
    n = b.t.months
    b.ask('share', (r.choice(['any', 'all']), 'm', 1, n, b.cond(here, 1)))
    b.ask('share', ('v', 'seen', ('m', n)))
    b.ask('share', ('or', ('v', 'broken', ('m', 1)), ('cmp', '<=', ('v', 'trio', ('m', 1)), ('lit', 1))),
          ('cmp', '<', ('v', 'trio', ('m', 1)), b.const(2)))
    b.ask('share', ('and', ('cmp', '>=', ('v', 'trio', ('m', 2)), ('lit', 1)), ('v', 'seen', ('m', 2))))
    # 0 refuses a term, 1 makes it true, 2 false: where one of the two is 1, `any` is true past a refused first term
    k = b.num(1, 3)
    b.define('one', 'bool', 'm', ('cmp', '>=', ('/', k, ('v', 'trio', here)), k))
    either = ('or', *(('cmp', '==', ('v', 'trio', ('m', i)), ('lit', 1)) for i in (1, 2)))
    b.ask('mean', ('if', ('any', 'm', 1, 2, ('v', 'one', here)), ('v', 'trio', ('m', 1)), b.num()), either)
    b.ask('mean', ('if', ('all', 'm', 1, 2, ('not', ('v', 'one', here))), b.num(), ('v', 'trio', ('m', 2))), either)
    b.ask('share', ('or', ('cmp', '==', ('v', 'coin', ('m', 1)), ('lit', 0)), ('v', 'broken', ('m', 1))))
    b.ask('share', ('or', ('v', 'broken', ('m', 1)), ('cmp', '==', ('v', 'coin', ('m', 1)), ('lit', 0))))
    b.ask('mean', ('if', ('v', 'seen', ('m', 2)), ('v', 'trio', ('m', 3)), b.num()))
    b.ask('share', ('all', 'm', 1, n, ('or', ('cmp', '==', ('v', 'trio', here), ('lit', 0)), b.test(here))))


def moves(b, drawn_day=False):
    """A world with income that draws its amount (and its day), bills some of which depend on a draw, and a sweep."""
    r = b.r
    b.coins('coin')
    b.lots()
    b.fact('face', 'money PLN', 'f', [(f, F(x), day(1, 1), None) for f, x in zip(
        b.t.faces, r.choice([[20, 60, 110], [15, 15, 90], [0, 40, 75]]))])
    doms = {'pay_dom': r.randint(2, 8), 'bill_dom': r.randint(10, 18), 'sweep_dom': 27}
    for n, x in doms.items():
        b.fact(n, 'int', '', [(None, F(x), day(1, 1), None)])
    on = ('dom', 'pay_dom', doms['pay_dom'])
    if drawn_day:
        b.coins('wait', r.choice([1, 2]))
        b.fact('gap', 'int', '', [(None, F(r.choice([9, 16, 33, 41])), day(1, 1), None)])
        on = ('shifted', 'pay_dom', ('*', ('v', 'wait', ('at', 'm', 0)), ('c', 'gap')), doms['pay_dom'])
    here = ('at', 'm', 0)
    b.t.moves = [
        {'name': 'pay', 'on': on, 'at': None, 'when': None, 'from': 'world', 'to': 'konto',
         'amount': r.choice([('v', 'face', ('v', 'lot', here)), ('round', ('*', b.money(20, 90), ('v', 'coin', here)))]),
         'reads': False},
        {'name': 'bill', 'on': ('dom', 'bill_dom', doms['bill_dom']), 'at': None,
         'when': r.choice([None, ('cmp', '==', ('v', 'coin', here), ('lit', r.choice([0, 1])))]), 'from': 'konto',
         'to': 'world', 'amount': b.money(5, 40), 'reads': False}]
    cap = b.money(20, 70)
    b.t.moves.append({'name': 'sweep', 'on': ('dom', 'sweep_dom', 27), 'at': None, 'when': ('cmp', '>', now(), cap),
                      'from': 'konto', 'to': 'inne', 'amount': ('-', now(), cap), 'reads': True})
    b.atoms = [lambda k: ('v', 'coin', k), lambda k: ('v', 'worth', ('v', 'lot', k))]


def bal(b, place=None, d=None):
    m = b.r.randint(1, 3)
    return ('bal', place or b.r.choice(['konto', 'inne']), d or day(m, b.r.choice([1, 9, 20, 28])))


def about_money(b, e, where=None, **kw):
    k = b.r.choice(['mean', 'share', 'quantile'])
    if k == 'share':
        e = ('cmp', b.r.choice(['<', '<=', '>', '>=']), e, b.r.choice([('zero',), b.money()]))
    b.ask(k, e, where, **kw)


def walk(b):
    b.t.months = 3
    moves(b)
    r = b.r
    about_money(b, bal(b, 'konto', day(3, r.choice([5, 20, 28]))))
    b.ask('mean', ('+', bal(b, 'konto', day(2, 20)), bal(b, 'inne', day(2, 20))), b.test(('m', r.randint(1, 2))))
    b.about(('if', ('cmp', '>', bal(b, 'konto', day(2, 9)), b.money()), b.atom(('m', 2)), b.atom(('m', 1))))
    ds = [day(3, 28), day(2, 20), day(1, 20), day(2, 9)]
    r.shuffle(ds)
    low = ('cmp', '<', ('bal', 'konto', ('at', 'd', 0)), r.choice([('zero',), b.money(5, 40)]))
    b.ask('share', ('any', 'd', ds, None, low))
    b.ask('share', ('all', 'd', sorted(ds), None, ('not', low)))
    about_money(b, bal(b, 'inne', day(3, 28)), ('cmp', r.choice(['<', '>=']), bal(b, 'konto', day(1, 20)), b.money()))


def days(b):
    b.t.months = 2
    moves(b, True)
    r = b.r
    about_money(b, bal(b, 'konto', day(1, 9)))
    about_money(b, bal(b, 'konto', day(2, r.choice([9, 20, 28]))))
    about_money(b, bal(b, 'inne', day(4, 1)))
    b.ask('mean', ('if', ('cmp', '==', ('v', 'wait', ('m', 1)), ('lit', 0)), bal(b, 'konto', day(2, 20)),
                   bal(b, 'inne', day(1, 20))))
    b.ask('mean', bal(b, 'konto', day(3, 1)), ('cmp', '>=', ('v', 'wait', ('m', 2)), ('lit', 1)))
    b.ask('share', ('cmp', '>', bal(b, 'konto', day(4, 1)), bal(b, 'konto', day(1, 20))))
    ds = [day(1, 9), day(2, 9), day(3, 9)]
    r.shuffle(ds)
    b.ask('share', ('any', 'd', ds, None, ('cmp', '>', ('bal', 'konto', ('at', 'd', 0)), b.money())))


def cuts(b):
    r = b.r
    b.t.months = 3
    moves(b, r.random() < 0.4)
    pay = int(b.t.facts['pay_dom']['rows'][0][1])
    shown = [day(1, r.choice([1, pay, pay + 1, 25])), day(2, r.choice([1, pay, 26]))]
    rows = b.t.facts['coin']['rows']
    rows[:] = rows[:1]
    for m, d in zip((1, 2), shown):
        rows.append((m, ('binomial', 1, F(r.choice([0, 1]))), d, None))
    f = r.choice([x for x in b.t.faces if b.t.facts['lot_w']['rows'][b.t.faces.index(x)][1]])
    b.fact('sure_w', 'num', 'f', [(x, F(int(x == f)), day(1, 1), None) for x in b.t.faces])
    b.t.facts['lot']['rows'].append((1, ('discrete', ('v', 'sure_w', ('at', 'f', 0))), day(1, r.choice([pay, 21, 29])), None))
    ks = [day(1, 1), day(1, 30), day(3, 1)]
    e = b.figure(('m', 1), 1)
    for k in ks:
        b.about(e, cut=k)
    # a movement booked before its outcome was known keeps its draw, though what is read beside it knows the outcome
    # (L §5.14.3); from the day the outcome is known the balance is a hole where it changes what was moved
    learnt = sorted(x[2] for n in ('coin', 'lot') for x in b.t.facts[n]['rows'] if x[2] > day(1, pay))
    before = learnt[0] - dt.timedelta(1) if learnt else day(2, 9)
    about_money(b, bal(b, 'konto', before), cut=ks[2])
    b.about(('if', ('cmp', '>', bal(b, 'konto', before), b.money()), b.atom(('m', 1)), b.atom(('m', 2))), cut=ks[2])
    about_money(b, bal(b, None, day(3, 20)), cut=r.choice(ks[1:]))
    about_money(b, bal(b, 'inne', day(3, 28)), cut=ks[0])
    b.ask('share', ('cmp', '>', bal(b, 'konto', day(2, 28)), b.money()), ('cmp', '==', ('v', 'coin', ('m', 1)),
                                                                         ('lit', 1)), cut=r.choice(ks))


def worlds(b):
    r = b.r
    b.t.months = 3
    moves(b)
    b.coins('trio', 2)
    b.atoms.append(lambda k: ('v', 'trio', k))
    one = ('m', 1)
    e = b.figure(one, 1)
    other = ('trio', 1, ('binomial', r.choice([1, b.const(2, 'int'), b.const(3, 'int')]), b.const(b.p())))
    b.ask('share', ('cmp', r.choice(['==', '>', '<', '!=']), ('v', 'trio', one), ('asif', [other], ('v', 'trio', one))))
    b.ask('mean', ('*', ('v', 'trio', one), ('asif', [other], ('v', 'trio', one))))
    pin = ('coin', 1, ('binomial', 1, b.const(b.p())))
    there = bal(b, 'konto', day(2, 28))
    b.ask('share', ('cmp', r.choice(['>', '==', '<']), ('asif', [pin], there), there))
    b.ask('mean', ('-', ('asif', [pin], bal(b, 'inne', day(2, 28))), bal(b, 'inne', day(2, 28))),
          b.test(('m', r.randint(1, 2))))
    b.about(e, pins=[other, pin])
    about_money(b, bal(b, 'konto', day(3, 1)), sample=[(('coin', r.randint(1, 2)), ('value', F(r.choice([0, 1]))))])
    b.about(('+', ('v', 'trio', one), ('v', 'trio', ('m', 2))), ('cmp', '>=', ('v', 'trio', ('m', 2)), ('lit', 1)),
            sample=[(('trio', 1), ('u', F(r.randint(1, 98) * 10 + 7, 1000)))])
    b.about(('v', 'worth', ('v', 'lot', one)), sample=[(('lot', 1), ('value', r.choice(b.t.faces)))],
            pins=[pin])


# -- on forms.py: rows, changes, suppositions, forecasts -----------------------------------------------------------------

HERE = ('at', 'm', 0)


def ledger(b, months=2, base=None, rain=True):
    """A world of money that starts with some, a drawn plan's figures, and the number of the text in its family."""
    r = b.r
    turn = int(b.t.name[-2:])
    b.t = Ledger(b.t.name, b.t.on, b.t.end)
    b.t.months = months
    b.t.opening['konto'] = F(r.choice([60, 100, 150]))
    b.fact('gain', 'money PLN', '', [(None, F(r.choice([40, 60, 80, 90])), day(1, 1), None)])
    if base is not None:
        b.fact('base', 'num', '', [(None, F(base), day(1, 1), None)])
    if rain:
        b.coins('rain')
    return turn


def dom(b, name, n):
    b.fact(name, 'int', '', [(None, F(n), day(1, 1), None)])
    return ('dom', name, n)


def wet(b, on):
    """A draw that shows on its own day."""
    b.fact('chance', 'num', '', [(None, b.p(), day(1, 1), None)])
    b.define('wet', 'dist', 'm', ('binomial', 1, ('c', 'chance')), on)


def takes(b, draw):
    """What a plan moves: gain times a draw, or times one more than it."""
    x = ('v', draw, HERE)
    return ('round', ('*', ('c', 'gain'), ('+', ('c', 'base'), x) if 'base' in b.t.facts and draw == 'rain' else x))


def add(b, name, on, amount, reads=False, src='world', to='konto', **more):
    b.t.moves.append({'name': name, 'on': on, 'at': None, 'when': None, 'from': src, 'to': to, 'amount': amount,
                      'reads': reads, **more})


def row(b, fulfils, on, known, src='world', to='konto', amount=None):
    b.t.rows.append({'id': 'b%d' % (len(b.t.rows) + 1), 'on': on, 'from': src, 'to': to, 'known': known, 'fulfils': fulfils,
                     'amount': F(amount or b.r.choice([25, 45, 70]))})


def starts(b, month_, behind):
    """The days of a month a forecast may start on: every row and its instance on one side of it, the stood-in ones all
    behind it, or (behind False) all ahead."""
    out = []
    for d in range(2, 27):
        t = day(month_, d)
        ends = [(r['on'], b.t.day_in(b.t.move(r['fulfils'][1]), r['fulfils'][2])) for r in b.t.rows
                if r['fulfils'][0] == 'move' and r['fulfils'][2] == month_]
        if ends and all(max(e) < t if behind else min(e) > t for e in ends):
            out.append(t)
    return out


def stood(b):
    turn = ledger(b, base=0)
    r, d = b.r, b.r.randint(6, 10)
    e = d + r.randint(2, 6)
    b.coins('cost', r.choice([1, 1, 2]))
    b.fact('fee', 'money PLN', '', [(None, F(r.choice([20, 35, 50])), day(1, 1), None)])
    add(b, 'pay', dom(b, 'dom', d), takes(b, 'rain'))
    add(b, 'tip', dom(b, 'later', e), ('min', now(), ('round', ('*', ('c', 'fee'), ('v', 'cost', HERE)))), True, 'konto', 'inne')
    which = [[('pay', 1)], [('tip', 1)], [('pay', 1), ('tip', 1)], [('tip', 1), ('pay', 2)], [('pay', 1)], [('tip', 1)],
             [('pay', 1), ('tip', 2)]][turn]
    for name, k in which:
        on = day(k, {'pay': d, 'tip': e}[name] + r.choice([-2, 0, 1, 3] if name == 'pay' else [-1, 0, 0, 2]))
        row(b, ('move', name, k), on, day(k + 1, r.randint(12, 20)), *(('world', 'konto') if name == 'pay' else ('konto', 'inne')))
    if turn in (4, 5):  # a draw with no finite list: read, it refuses the query; not read, it doesn't
        b.t.facts[{4: 'rain', 5: 'cost'}[turn]]['rows'].append((1, ('poisson', 2), day(1, 1), None))
    jan, feb = day(1, 31), day(2, 28)
    about_money(b, ('bal', 'konto', jan))
    b.ask('mean', ('modelled', 'konto', jan))
    b.ask('mean', ('-', ('modelled', 'konto', feb), ('bal', 'konto', feb)))
    b.ask('share', ('cmp', r.choice(['>', '<', '==']), ('modelled', 'inne', jan), ('bal', 'inne', jan)))
    month_ = which[0][1]
    for behind in (True, False):
        t = starts(b, month_, behind)
        if t:
            about_money(b, ('from', 'konto', day(month_, 28), r.choice(t), False, ()))
    b.ask('mean', ('leg',) + (which[0][0], ('m', which[0][1])))
    about_money(b, ('bal', 'konto', jan), cut=day(2, 1))
    b.ask('mean', ('bal', 'inne', feb), ('cmp', '==', ('v', 'rain', ('m', 2)), ('lit', r.choice([0, 1]))))


def settled(b):
    turn = ledger(b, base=1)
    r, d = b.r, b.r.randint(6, 10)
    if turn in (3, 4):
        b.t.facts['base']['rows'][0] = (None, F(0), day(1, 1), None)
    add(b, 'pay', dom(b, 'dom', d), takes(b, 'rain'))
    last = 2 if turn in (5, 6) else 1
    v = day(3, r.randint(2, 6)) if turn == 6 else day(last, r.randint(d + 9, 27)) if turn in (0, 2, 3, 5) else day(
        2, r.randint(1, d - 3))
    was = b.t.facts['gain']['rows'][0][1]
    b.t.facts['gain']['rows'].append((None, was + r.choice([10, 25, 50]), v, None))
    if turn % 2:
        add(b, 'put', dom(b, 'later', d + 5), ('min', now(), b.money()), True, 'konto', 'inne')
    paid = day(last, d + r.choice([0, 1, 3]))
    if turn in (0, 4, 5):
        if turn == 0:
            paid = r.choice([paid, v])
        b.fact('paid_day', 'date', '', [(None, paid, day(1, 1), None)])
        b.fact('fee', 'money PLN', '', [(None, F(r.choice([10, 15])), day(1, 1), None)])
        add(b, 'settle', ('day', 'paid_day', paid), ('c', 'fee'), settles=True)
    elif turn == 2:
        paid = v
        add(b, 'settle', ('its day',), ('change',), settles=True)
    else:
        row(b, ('change', 'pay', last, v), paid, v + dt.timedelta(r.randint(0, 2)), amount=r.choice([10, 30]))
    if turn in (0, 2, 4, 5):
        b.fact('yr', 'year', '', [(None, F(2030), day(1, 1), None)])
    end = day(last, 31 if last == 1 else 28)
    about_money(b, ('bal', 'konto', end))
    b.ask('mean', ('modelled', 'konto', end))
    b.ask('mean', ('-', ('bal', 'konto', end), ('modelled', 'konto', end)))
    b.ask('mean', ('bal', 'konto', end), ('cmp', '==', ('v', 'rain', ('m', last)), ('lit', 1)))
    after = [t for t in (day(last, x) for x in range(d + 1, 28)) if t > paid and t != v]
    if after:
        b.ask('mean', ('from', 'konto', end, r.choice(after), False, ()))
    if paid > day(last, d + 1) and v > day(last, d + 1):
        b.ask('mean', ('from', 'konto', end, day(last, d + 1), False, ()))
    if last == 1:
        if turn != 3:  # there the row settles a change that isn't one on every course: whether `flows` meets it isn't said
            b.ask('mean', ('flows', 'pay', 1, 1))
        b.ask('mean', ('moved', 1))
    b.ask('mean', ('bal', 'konto', end), cut=v - dt.timedelta(1))
    if b.t.rows and b.t.rows[0]['known'] > v:
        b.ask('mean', ('bal', 'konto', day(last + 1, 1)), cut=v)
    if turn % 2:
        about_money(b, ('bal', 'inne', end))


def first(b):
    """A row or a settlement on the first day of a forecast: it counts if it is known by then."""
    turn = ledger(b, base=1)
    r, d = b.r, b.r.randint(6, 9)
    ahead = turn in (1, 2)  # the plan falls after the day its row states
    t = day(1, d - r.randint(1, 3) if ahead else d + r.randint(4, 8))
    add(b, 'pay', dom(b, 'dom', d), takes(b, 'rain'))
    if turn % 2:
        add(b, 'put', dom(b, 'later', t.day + 4 if not ahead else d + 4), ('min', now(), b.money()), True, 'konto', 'inne')
    if turn < 3:
        row(b, ('move', 'pay', 1), t, t + dt.timedelta(5 if turn == 2 else 0))
    else:
        v = {3: t - dt.timedelta(r.randint(1, 2)), 4: t + dt.timedelta(r.randint(2, 6)), 5: t, 6: t - dt.timedelta(1)}[turn]
        was = b.t.facts['gain']['rows'][0][1]
        b.t.facts['gain']['rows'].append((None, was + r.choice([10, 25, 50]), v, None))
        if turn == 6:
            row(b, ('change', 'pay', 1, v), t, t, amount=r.choice([10, 30]))
        else:
            b.fact('yr', 'year', '', [(None, F(2030), day(1, 1), None)])
        if turn in (3, 4):
            b.fact('paid_day', 'date', '', [(None, t, day(1, 1), None)])
            b.fact('fee', 'money PLN', '', [(None, F(r.choice([10, 15])), day(1, 1), None)])
            add(b, 'settle', ('day', 'paid_day', t), ('c', 'fee'), settles=True)
        elif turn == 5:
            add(b, 'settle', ('its day',), ('change',), settles=True)
    end, far = day(1, 31), day(2, 28)
    look = lambda to, start: ('from', 'konto', to, start, False, ())  # noqa: E731
    b.ask('mean', look(end, t))
    b.ask('mean', look(t, t))
    b.ask('mean', ('-', look(far, t), ('bal', 'konto', far)))
    b.ask('mean', look(end, t), ('cmp', '==', ('v', 'rain', ('m', 1)), ('lit', 1)))
    b.ask('mean', look(end, t + dt.timedelta(1)) if turn not in (1, 2) else ('bal', 'konto', end))
    b.ask('quantile', look(far, t))
    about_money(b, look(end, t))
    b.ask('mean', ('from', 'konto', far, t, True, ()))


def changes(b):
    """Two versions, each changing one plan: a settlement for each, or one row each."""
    turn = ledger(b, base=0 if int(b.t.name[-2:]) == 4 else 1)
    r, d = b.r, b.r.randint(5, 8)
    add(b, 'pay', dom(b, 'dom', d), takes(b, 'rain'))
    v = day(1, d + r.randint(2, 5))
    w = v + dt.timedelta(r.randint(4, 7))
    was = b.t.facts['gain']['rows'][0][1]
    up = was + r.choice([10, 25, 50])
    b.t.facts['gain']['rows'] += [(None, up, v, None), (None, was if turn == 5 else up + r.choice([-5, 20]) if turn in (0, 2, 3) else up + 20, w, None)]
    if turn in (1, 3):
        add(b, 'put', dom(b, 'later', w.day + 3), ('min', now(), b.money()), True, 'konto', 'inne')
    if turn in (2, 3):
        for known in (v, w):
            row(b, ('change', 'pay', 1, known), known - dt.timedelta(r.choice([0, 1])), known, amount=r.choice([10, 30]))
    else:
        b.fact('yr', 'year', '', [(None, F(2030), day(1, 1), None)])
        if turn in (0, 5):  # a fee each: the change itself, paid out, may not be less than nothing
            paid = day(1, d + 1)
            b.fact('paid_day', 'date', '', [(None, paid, day(1, 1), None)])
            b.fact('fee', 'money PLN', '', [(None, F(r.choice([10, 15])), day(1, 1), None)])
            add(b, 'settle', ('day', 'paid_day', paid), ('c', 'fee'), settles=True)
        else:
            add(b, 'settle', ('its day',), ('change',), settles=True)
    end, between = day(1, 31), v + dt.timedelta(2)
    b.ask('mean', ('bal', 'konto', end))
    b.ask('mean', ('bal', 'konto', between))
    b.ask('mean', ('modelled', 'konto', end))
    b.ask('mean', ('bal', 'konto', end), ('cmp', '==', ('v', 'rain', ('m', 1)), ('lit', 1)))
    b.ask('mean', ('from', 'konto', end, w + dt.timedelta(1), False, ()))
    b.ask('mean', ('from', 'konto', end, between, False, ()))
    b.ask('mean', ('bal', 'konto', end), cut=between)
    b.ask('mean', ('flows', 'pay', 1, 1))
    b.ask('mean', ('moved', 1))
    about_money(b, ('bal', 'konto', end))


def supposed(b):
    turn = ledger(b, rain=False)
    r, d = b.r, b.r.randint(8, 12)
    on = dom(b, 'dom', d)
    wet(b, on)
    add(b, 'pay', on, takes(b, 'wet'))
    value = 0 if turn == 3 else 1
    e = ('query', 'mean', ('*', ('c', 'gain'), ('v', 'wet', HERE)), None, None)
    if turn != 6:  # the last supposes nothing: the control
        e = ('under', 'wet', HERE, value, e)
    e = ('round', e)
    if turn % 2:
        b.define('guess', 'money PLN', 'm', e)
        e = ('v', 'guess', HERE)
    add(b, 'put', dom(b, 'later', 5 if turn < 4 else d + 3), ('min', now(), e), True, 'konto', 'inne')
    feb, two = day(2, 28), ('m', 2)
    about_money(b, ('bal', 'inne', feb))
    b.ask('mean', ('bal', 'inne', feb), sample=[(('wet', 2), ('value', F(value)))])
    b.ask('mean', ('bal', 'inne', feb), sample=[(('wet', 2), ('value', F(1 - value)))])
    b.ask('mean', ('bal', 'inne', feb), sample=[(('wet', 1), ('u', F(r.randint(1, 98) * 10 + 7, 1000)))])
    b.ask('mean', ('under', 'wet', two, value, ('bal', 'inne', feb)))
    b.ask('share', ('cmp', r.choice(['>', '==', '<=']), ('under', 'wet', two, 1, ('bal', 'konto', feb)), ('bal', 'konto', feb)))
    b.ask('mean', ('bal', 'inne', feb), ('cmp', '==', ('v', 'wet', ('m', 1)), ('lit', value)))


def future(b):
    turn = ledger(b, rain=int(b.t.name[-2:]) == 6)
    r, d = b.r, b.r.randint(9, 12)
    on = dom(b, 'dom', d)
    b.coins('coin')
    shown = turn in (3, 6)  # the leg's outcome has come, or has no day: the decision may read it
    if turn != 6:
        wet(b, on)
    add(b, 'pay', on, takes(b, 'rain' if turn == 6 else 'wet'))
    leg = ('leg', 'pay', HERE)
    if turn in (1, 4, 5):  # only where the coin says so
        leg = ('if', ('cmp', '==', ('v', 'coin', HERE), ('lit', 1)), leg, b.money())
    if turn == 5:
        b.define('due', 'money PLN', 'm', leg)
        leg = ('v', 'due', HERE)
    add(b, 'put', dom(b, 'later', d + 4 if turn == 3 else r.randint(3, 7)), ('min', now(), leg), True, 'konto', 'inne')
    jan, feb, one = day(1, 31), day(2, 28), ('m', 1)
    # but for one text, beside what the plan left: both places' movements are read, so the horizon is no question
    got = lambda d: ('bal', 'inne', d) if turn == 1 else ('-', ('bal', 'inne', d), ('bal', 'konto', d))  # noqa: E731
    coin = lambda k, x: ('cmp', '==', ('v', 'coin', ('m', k)), ('lit', x))  # noqa: E731
    b.ask('mean', ('+', ('bal', 'konto', day(1, 2)), ('*', ('c', 'gain'), ('*', ('v', 'coin', one), ('v', 'coin', ('m', 2))))))
    b.ask('mean', ('*', ('v', 'rain' if turn == 6 else 'wet', one), ('v', 'coin', one)))
    about_money(b, ('bal', 'inne', jan))
    b.ask('mean', got(jan), coin(1, 0))
    b.ask('mean', ('bal', 'konto', jan), coin(1, 1))
    b.ask('share', ('cmp', '>', got(feb), ('-', b.money(), ('c', 'gain'))), ('and', coin(1, 0), coin(2, 0)))
    if shown:
        b.ask('mean', ('leg', 'put', one))
        about_money(b, ('bal', 'konto', feb))
    else:
        b.ask('mean', ('bal', 'inne', jan), sample=[(('wet', 1), ('value', F(1)))])
        b.ask('mean', ('leg', 'pay', one), coin(1, 0))
    b.ask('mean', ('if', coin(1, 0), got(jan), b.money()))


def busy(b):
    turn = ledger(b, months=b.r.choice([1, 2]))
    r, d = b.r, b.r.randint(6, 20)
    on = dom(b, 'dom', d)
    names = ['apay', 'bpay', 'cpay']
    for n, f in zip(names, ('rain', 'coin', 'trio')):
        if f != 'rain':
            b.coins(f, 2 if f == 'trio' else 1)
        add(b, n, on, takes(b, f))
    r.shuffle(b.t.moves)  # their names order the day, not where they are written
    if turn % 2:
        b.coins('cost')
        b.fact('fee', 'money PLN', '', [(None, F(r.choice([20, 35, 50])), day(1, 1), None)])
        add(b, 'put', on, ('min', now(), ('round', ('*', ('c', 'fee'), ('v', 'cost', HERE)))), True, 'konto', 'inne')
    gone = names[turn % 3] if turn in (1, 2, 4) else None
    if gone:
        row(b, ('move', gone, 1), day(1, d + r.choice([0, 0, -1, 1])), day(1, 28))
    last = ('m', b.t.months)
    for n in names:
        b.ask('mean', ('leg', n, ('m', 1) if n == gone else last))
    b.ask('share', ('cmp', r.choice(['>', '>=', '==']), ('leg', 'bpay', last), ('leg', 'apay', last)))
    b.ask('mean', ('+', ('leg', 'apay', last), ('bal', 'konto', day(b.t.months, d - 1))))
    about_money(b, ('start', 'konto', day(b.t.months, d)))
    about_money(b, ('bal', 'konto', day(b.t.months, d)))
    b.ask('mean', ('leg', 'apay', last), ('cmp', '==', ('v', 'trio', last), ('lit', 1)))
    if turn % 2:
        b.ask('mean', ('leg', 'put', last))


def looked(b):
    turn = ledger(b, base=b.r.choice([0, 1]) if int(b.t.name[-2:]) != 5 else 1)
    r, d = b.r, 20 if turn in (0, 3, 6) else 4 if turn == 5 else b.r.choice([3, 4, 24])  # the 20th: the forecast's first day
    add(b, 'pay', dom(b, 'dom', d), takes(b, 'rain'))
    on = dom(b, 'later', 20)
    b.define('ahead', 'num PLN', 'm', ('from', 'konto', ('end',), on, True, ('put',)))
    if turn != 6:
        keep = b.money(20, 120)
        add(b, 'put', on, ('max', ('zero',), ('-', ('round', ('v', 'ahead', HERE)), keep)), True, 'konto', 'inne')
    if turn in (1, 4):
        row(b, ('move', 'pay', 1), day(1, d + r.choice([-1, 0, 2])), day(2, 1))
    if turn == 5:
        b.t.facts['gain']['rows'].append((None, F(120), day(1, 27), None))
        b.fact('paid_day', 'date', '', [(None, day(1, d + r.choice([0, 2])), day(1, 1), None)])
        b.fact('fee', 'money PLN', '', [(None, F(10), day(1, 1), None)])
        b.fact('yr', 'year', '', [(None, F(2030), day(1, 1), None)])
        add(b, 'settle', ('day', 'paid_day', b.t.facts['paid_day']['rows'][0][1]), ('c', 'fee'), settles=True)
    feb, two = day(2, 28), ('v', 'ahead', ('m', 2))
    b.ask('mean', two)
    if turn not in (1, 4):  # with January's plan stood in for, whether the look ahead is a known term isn't said
        b.ask('mean', ('+', two, ('*', ('c', 'gain'), ('v', 'rain', ('m', 1)))))
    b.ask('share', ('cmp', r.choice(['>', '<=']), two, b.money(60, 200)))
    b.ask('mean', ('-', two, ('bal', 'konto', feb)))
    b.ask('mean', two, ('cmp', '==', ('v', 'rain', ('m', 1)), ('lit', 1)))
    b.ask('mean', two, sample=[(('rain', 1), ('value', F(1)))])
    b.ask('quantile', two)
    if turn != 6:
        about_money(b, ('bal', 'inne', feb))


FAMILIES = [twice, dates, chain, where, stops, walk, days, cuts, worlds, stood, settled, supposed, future, busy, looked, first, changes]
FORMS = (stood, settled, supposed, future, busy, looked, first, changes)  # on forms.py: a course or two, and refusals, are their point


def outcome(t, a):
    """What the enumeration says of ask `a`: ('value', answer, kept, courses, horizon), ('refused', code) or
    ('hole',)."""
    try:
        return ('value',) + t.answer(a)
    except Refused as r:
        return ('refused', str(r))
    except Hole:
        return ('hole',)
    except Empty:
        return ('refused', 'RUN-EMPTY')
    except TooMany:
        return ('refused', 'RUN-COURSES')


def unread(t):
    """The facts no def, movement or ask reads: they'd only add a warning, so they are left out."""
    body = t.tally().split('\nask ')
    text = '\n'.join(line for line in body[0].split('\n') if not line.startswith('input ')) + '\n'.join(
        'ask ' + x for x in body[1:])
    names = set(re.findall(r'[a-z_][a-z_0-9]*', re.sub(r'(?m)^  [a-z_0-9]+(\[[^\]]*\])? = (?!binomial|discrete).*$', '', text)))
    return [n for n in t.facts if n not in names]


def make(family, i):
    """The first text of the family's i-th seed whose asks all stay small and, but for one, aren't trivial."""
    for tries in range(200):
        b = B(random.Random('%d/%s/%d/%d' % (SEED, family.__name__, i, tries)), '%s%02d' % (family.__name__, i))
        family(b)
        try:
            got = [outcome(b.t, a) for a in b.t.asks]
        except Open:
            continue
        big = [g for g in got if g[0] == 'value' and g[3] > MOST or g == ('refused', 'RUN-COURSES')]
        flat = [a for a, g in zip(b.t.asks, got) if g[0] == 'value' and a['q'][1] == 'share' and g[1] in (0, 1)]
        few = [g for g in got if g[0] == 'value' and g[3] < FEWEST]
        refused = [g for g in got if g[0] != 'value']
        if family in FORMS and len(flat) <= 2 and len(refused) < len(got) - 1:
            for n in unread(b.t):
                del b.t.facts[n]
            return b.t, got
        if not big and len(flat) <= len(got) // 5 and len(few) <= len(got) // 3 and len(refused) <= len(got) // 3:
            for n in unread(b.t):
                del b.t.facts[n]
            return b.t, got
    raise AssertionError('no text for %s %d' % (family.__name__, i))


def texts():
    """[(case, text, what the enumeration says of each ask)]."""
    return [('courses-%s-%02d' % (f.__name__, i),) + make(f, i) for f in FAMILIES for i in range(CASES)]


def corpus(made):
    return b''.join(G.record('courses', case, 'text', [('m.tally', t.tally())]) for case, t, _ in made)


def main(argv):
    b = corpus(texts())
    if '--check' in argv:
        same = os.path.exists(CORPUS) and open(CORPUS, 'rb').read() == b
        print('m7.corpus %s the seeds (%d records)' % ('matches' if same else 'DIFFERS from', len(G.records(b))))
        return 0 if same else 1
    with open(CORPUS, 'wb') as f:
        f.write(b)
    print('wrote m7.corpus: %d records, %d bytes' % (len(G.records(b)), len(b)))
    return 0


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
