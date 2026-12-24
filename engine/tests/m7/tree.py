"""A small language of trees with two readings: Tally's text, and its value on one course (issue #289; PROPERTIES.md
§ M7). gen_m7.py makes the trees; `Text.tally` prints them, `Text.answer` works a question out with courses.py. What a
tree means is written here from LANGUAGE.md alone, and shares no line with refcore or the engine:

- L §5.16: one address is one draw, whatever reads it; what isn't read isn't drawn; `where` is read first.
- L §5.11: `and` and `or` read left to right and stop once decided: a refused left operand refuses them (#253's
  option B, #255's P12), a hole there leaves the right one to decide. `any` and `all` decide wherever one term does,
  whatever the others are. `if` reads the branch it takes; a rule's `when`s are read in label order; only the winner's
  value is read. A refusal goes before a hole.
- L §4.3: a def with `at` dates what it reads, else its reader's date holds. L §4.5, §4.6: a row counts from the day
  it is known, a row at a key beats one at `*`, a row in its span only.
- L §5.14: a balance on day d reads every movement's day at the ask's cut K, then books in order of days those up to
  d, each `when` and amount as known on min(its day, K) (§5.14.3); the plans of a day come before its decision.
- L §5.14.3: a version known after a plan's day and by K that changes what it moves makes the balances of its two
  places holes from the day it is known on, and so what a decision then makes of them.

A tree is a tuple. Months are numbers from 1, days `datetime.date`s, every figure an exact fraction. Expressions:

    ('c', name)                a known fact without keys
    ('v', name, key)           a fact or def at a key: ('m', 3), ('at', 'm', -1) for `m - 1`, or an expression
    ('v2', name, key, key)     one at two keys
    ('w', name)                a def or draw without keys
    ('lit', 0 or 1), ('zero',) 0 PLN, ('face', f) a key of `faces`
    ('+', a, b) ('-', a, b) ('*', a, b) ('/', a, b) ('max', a, b) ('min', a, b) ('round', a) to minor(PLN), half-up
    ('cmp', op, a, b) ('and', a, b) ('or', a, b) ('not', a) ('if', c, a, b)
    ('sum' | 'any' | 'all', var, first, last, body)   over months, or over days for a list: (…, var, days, None, body)
    ('pos', var, op, n)        `pos(m) == 1`, `pos(m) > 1`
    ('bal', place, day)        day a date or ('at', 'd', 0)
    ('asif', pins, a)          pins: ((name, key or None, value), …)
    ('query', kind, a, where or None, level or None)
"""
import datetime as dt
import re
from fractions import Fraction as F

try:
    from courses import Hole, Luck, Refused, coin, half_up, query
except ImportError:
    from m7.courses import Hole, Luck, Refused, coin, half_up, query

YEAR = 2030
CENT = F(1, 100)


def month(i):
    return '%d-%02d' % (YEAR, i)


def figure(x):
    """A fraction as a Tally literal; only decimals that end are made."""
    x = F(x)
    s = '%.6f' % float(x)
    if F(s) != x:
        raise ValueError('%s is no short decimal' % x)
    return s.rstrip('0').rstrip('.')


class Env:
    """What a read depends on beside its course: the law date, the cut, the pins around it, the bound keys."""
    __slots__ = ('law', 'cut', 'pins', 'samples', 'vars')

    def __init__(self, law, cut, pins=(), samples=(), names=()):
        self.law, self.cut, self.pins, self.samples, self.vars = law, cut, pins, samples, names

    def but(self, **new):
        got = {k: getattr(self, k) for k in ('law', 'cut', 'pins', 'samples')}
        got['names'] = self.vars
        got.update(new)
        return Env(**got)

    def bind(self, var, value):
        return self.but(names=((var, value),) + self.vars)

    def of(self, var):
        return dict(reversed(self.vars))[var]


class Text:
    """One generated reality. Facts: name -> {'type', 'keys', 'rows': [(key, value, known, (first, last) or None)]};
    a row's key is None, '*', a number or a tuple. Defs: name -> {'type', 'keys', 'at', 'rules': [(label, value,
    when)]}. Moves: [{'name', 'keys', 'on', 'at', 'when', 'from', 'to', 'amount', 'reads'}]. Asks: [{'name', 'q', 'law',
    'cut', 'with', 'sample'}]."""

    def __init__(self, name, on, end):
        self.name, self.on, self.start, self.end = name, on, dt.date(YEAR, 1, 1), end
        self.months, self.faces = 4, ['f1', 'f2', 'f3']
        self.facts, self.defs, self.moves, self.asks, self.versions = {}, {}, [], [], []

    # -- as Tally --------------------------------------------------------------------------------------------------

    def key(self, k):
        if k[0] == 'm':
            return month(k[1])
        if k[0] == 'at':
            return k[1] if k[2] == 0 else '%s %s %d' % (k[1], '-' if k[2] < 0 else '+', abs(k[2]))
        return self.say(k)

    def say(self, e, tight=False):
        k = e[0]
        if k in ('c', 'w'):
            return e[1]
        if k == 'v':
            return '%s[%s]' % (e[1], self.key(e[2]))
        if k == 'v2':
            return '%s[%s, %s]' % (e[1], self.key(e[2]), self.key(e[3]))
        if k == 'lit':
            return str(e[1])
        if k == 'zero':
            return '0 PLN'
        if k == 'face':
            return e[1]
        if k in ('max', 'min'):
            return '%s(%s, %s)' % (k, self.say(e[1]), self.say(e[2]))
        if k == 'round':
            return 'round(%s, minor(PLN), half-up)' % self.say(e[1])
        if k == 'bal':
            return 'bal(%s, %s)' % (e[1], e[2] if isinstance(e[2], dt.date) else e[2][1])
        if k in ('sum', 'any', 'all'):
            if isinstance(e[2], list):
                return '%s(%s for %s in [%s])' % (k, self.say(e[4]), e[1], ', '.join(str(d) for d in e[2]))
            if (e[2], e[3]) == (1, self.months):
                return '%s(%s for %s in ms)' % (k, self.say(e[4]), e[1])
            return '%s(%s for %s in ms where %s >= %s and %s <= %s)' % (
                k, self.say(e[4]), e[1], e[1], month(e[2]), e[1], month(e[3]))
        if k == 'query':
            return '%s(%s%s%s)' % (e[1], self.say(e[2]), '' if e[3] is None else ' where ' + self.say(e[3]),
                                   '' if e[4] is None else ', ' + self.say(e[4]))
        if k == 'pos':
            return 'pos(%s) %s %d' % e[1:]
        if k in ('+', '-', '*', '/'):
            s = '%s %s %s' % (self.say(e[1], True), k, self.say(e[2], True))
        elif k == 'cmp':
            s = '%s %s %s' % (self.say(e[2], True), e[1], self.say(e[3], True))
        elif k in ('and', 'or'):
            s = '%s %s %s' % (self.say(e[1], True), k, self.say(e[2], True))
        elif k == 'not':
            s = 'not %s' % self.say(e[1], True)
        elif k == 'if':
            s = 'if %s then %s else %s' % (self.say(e[1]), self.say(e[2], True), self.say(e[3], True))
        elif k == 'asif':
            s = '%s as if {%s}' % (self.say(e[2], True), ', '.join(self.pin(p) for p in e[1]))
        else:
            raise ValueError(e)
        return '(%s)' % s if tight else s

    def pin(self, p):
        name, key, value = p
        return '%s%s = %s' % (name, '' if key is None else '[%s]' % month(key), self.value(name, value))

    def value(self, name, v):
        """A row's value as text: a figure, money, a day, a distribution."""
        if isinstance(v, tuple) and v[0] == 'binomial':
            p = v[2] if isinstance(v[2], tuple) else ('num', v[2])
            return 'binomial(%s, %s)' % (self.say(v[1]) if isinstance(v[1], tuple) else v[1], figure(p[1]) if p[0] == 'num' else self.say(p))
        if isinstance(v, tuple) and v[0] == 'poisson':
            return 'poisson(%s)' % v[1]
        if isinstance(v, tuple) and v[0] == 'discrete':
            return 'discrete(%s for f in faces)' % self.say(v[1])
        if isinstance(v, dt.date):
            return str(v)
        return figure(v) + (' PLN' if self.facts[name]['type'] == 'money PLN' else '')

    def tally(self):
        t = ['model %s' % self.name, '  tally 2', '  on %s' % self.on, '  start %s' % self.start, '  end %s' % self.end,
             '', 'source card "generated by engine/tests/properties/gen_m7.py"', 'unit PLN: currency minor 0.01',
             'index ms = month %s..%s' % (month(1), month(self.months)), 'index faces = [%s]' % ', '.join(self.faces), '']
        if self.moves:
            t += ['place %s: accounts PLN lives 2030-01-01..' % p for p in ('konto', 'inne')]
            t += ['place world: outside lives 1900-01-01..', '']
        names = {'m': 'm in ms', 'f': 'f in faces', 'ab': 'a in faces, f in faces', '': ''}

        def head(x):
            return '[%s]' % names[x['keys']] if x['keys'] else ''
        for n, x in sorted(self.facts.items()):
            t.append('input %s%s: %s' % (n, head(x), x['type']))
        t += self.inputs() + ['']
        for n, x in sorted(self.defs.items()):
            at = '' if x['at'] is None else ' at %s' % self.day(x['at'])
            if len(x['rules']) == 1 and x['rules'][0][2] is None:
                t.append('def %s%s: %s = %s%s' % (n, head(x), x['type'], self.rule(x, x['rules'][0][1]), at))
                continue
            t.append('def %s%s: %s%s' % (n, head(x), x['type'], at))
            t += ['  rule %s = %s when %s' % (label, self.rule(x, v), self.say(w)) for label, v, w in x['rules']]
        t.append('')
        for m in self.moves:
            t += self.write(m)
        t.append('')
        for a in self.asks:
            pins = [self.pin(p) for p in a['with']] + [
                'sample %s%s = %s' % (n + ('' if k is None else '[%s]' % month(k)), '.u' if how == 'u' else '',
                                      v if isinstance(v, str) else figure(v)) for (n, k), (how, v) in a['sample']]
            t.append('ask %s: %s%s%s%s' % (a['name'], self.say(a['q']), ' with ' + ', '.join(pins) if pins else '',
                                           '' if a['law'] is None else ' law %s' % a['law'],
                                           '' if a['cut'] is None else ' as known %s' % a['cut']))
        rows = {}
        for n, x in sorted(self.facts.items()):
            for key, v, known, span in x['rows']:
                rows.setdefault((known, span), []).append('  %s%s%s = %s' % (
                    'replace ' if any(r[0] == key and r[3] == span and r[2] < known for r in x['rows']) else '',
                    n, self.row_key(x, key), self.value(n, v)))
        for known, line in self.more_rows():
            rows.setdefault((known, None), []).append('  ' + line)
        label = {}
        for i, ((known, span), lines) in enumerate(sorted(rows.items(), key=lambda r: (r[0][0], str(r[0][1])))):
            t += ['', 'version v%d' % i, '  cite card',
                  '  governs %s' % ('always' if span is None else '%s..%s' % (span[0], span[1] or '')), '  known %s' % known]
            t += lines
            label['@%s' % known] = 'v%d' % i if span is None else None
        return re.sub(r'@\d{4}-\d\d-\d\d', lambda m: label[m.group(0)], '\n'.join(t) + '\n')

    def inputs(self):
        """Inputs forms.py's texts have besides."""
        return []

    def more_rows(self):
        """Rows forms.py's texts have besides, each (the day it is known, its line); `@` and a day is the version
        known then."""
        return []

    def write(self, m):
        """A move's lines."""
        t = ['move %s[m in ms]: transfers' % m['name'], '  on %s' % self.day(m['on'])]
        t += ['  at %s' % self.day(m['at'])] if m['at'] is not None else []
        t += ['  when %s' % self.say(m['when']).replace('bal(konto, now)', 'bal(konto)')] if m['when'] else []
        t += ['  reads konto'] if m['reads'] else []
        return t + ['  leg cash from %s to %s amount %s' % (
            m['from'], m['to'], self.say(m['amount']).replace('bal(konto, now)', 'bal(konto)'))]

    def rule(self, d, v):
        return self.value('', v) if v[0] in ('binomial', 'discrete') else self.say(v)

    def day(self, e):
        if isinstance(e, dt.date):
            return str(e)
        if e[0] == 'dom':
            return 'day_of(m, %s)' % e[1]
        if e[0] == 'start':
            return 'start_of(m)'
        if e[0] == 'shifted':
            return 'add_days(day_of(m, %s), %s)' % (e[1], self.say(e[2]))
        return self.say(e)

    @staticmethod
    def row_key(x, key):
        if key is None:
            return ''
        if key == '*':
            return '[*, *]' if x['keys'] == 'ab' else '[*]'
        if isinstance(key, tuple):
            return '[%s]' % ', '.join(key)
        return '[%s]' % (month(key) if isinstance(key, int) else key)

    # -- on one course ---------------------------------------------------------------------------------------------

    def ev(self, e, env, luck):
        k = e[0]
        if k in ('c', 'w'):
            return self.read(e[1], None, env, luck)
        if k == 'v':
            return self.read(e[1], self.at_key(e[2], env, luck), env, luck)
        if k == 'v2':
            return self.read(e[1], (self.at_key(e[2], env, luck), self.at_key(e[3], env, luck)), env, luck)
        if k == 'lit':
            return F(e[1])
        if k == 'zero':
            return F(0)
        if k == 'face':
            return e[1]
        if k in ('+', '-', '*', '/', 'max', 'min'):
            a, b = self.both(e[1], e[2], env, luck)
            if k == '/' and b == 0:
                raise Refused('RUN-DIV')
            return (a + b if k == '+' else a - b if k == '-' else a * b if k == '*' else F(a) / b if k == '/' else
                    max(a, b) if k == 'max' else min(a, b))
        if k == 'round':
            return half_up(self.ev(e[1], env, luck), CENT)
        if k == 'cmp':
            a, b = self.both(e[2], e[3], env, luck)
            return {'==': a == b, '!=': a != b}[e[1]] if e[1] in ('==', '!=') else {
                '<': a < b, '<=': a <= b, '>': a > b, '>=': a >= b}[e[1]]
        if k in ('and', 'or'):
            return self.logic(lambda: self.ev(e[1], env, luck), lambda: self.ev(e[2], env, luck), k == 'or')
        if k == 'not':
            return not self.ev(e[1], env, luck)
        if k == 'if':
            try:
                c = self.ev(e[1], env, luck)
            except Hole:
                a, b = self.both(e[2], e[3], env, luck)
                if a == b:
                    return a
                raise
            return self.ev(e[2] if c else e[3], env, luck)
        if k == 'pos':
            at = env.of(e[1])
            return at == e[3] if e[2] == '==' else at > e[3]
        if k in ('sum', 'any', 'all'):
            keys = e[2] if isinstance(e[2], list) else range(e[2], e[3] + 1)
            terms = [lambda i=i: self.ev(e[4], env.bind(e[1], i), luck) for i in keys]
            return sum(self.each(terms)) if k == 'sum' else self.settle(terms, k == 'any')
        if k == 'bal':
            return self.balance(e[1], e[2] if isinstance(e[2], dt.date) else env.of(e[2][1]), env, luck)
        if k == 'asif':
            return self.ev(e[2], env.but(pins=tuple(e[1]) + env.pins), luck)
        if k == 'query':
            return self.query(e, env)[0]
        raise ValueError(e)

    @staticmethod
    def each(terms):
        """Every term's value, read in order; a refusal goes before a hole."""
        got, hole = [], None
        for t in terms:
            try:
                got.append(t())
            except Hole as h:
                hole = h
        if hole is not None:
            raise hole
        return got

    def both(self, a, b, env, luck):
        return self.each([lambda: self.ev(a, env, luck), lambda: self.ev(b, env, luck)])

    @staticmethod
    def settle(terms, stop):
        """`any` (stop is True) and `all` (False): the first term equal to `stop` decides, whatever a refused one or a
        hole before it says; else the first refusal stands, else a hole."""
        refused = hole = None
        for t in terms:
            try:
                if t() == stop:
                    return stop
            except Refused as r:
                refused = refused or r
            except Hole as h:
                hole = h
        if refused or hole:
            raise refused or hole
        return not stop

    @staticmethod
    def logic(left, right, stop):
        """`or` (stop is True) and `and` (False), left to right: a refused left operand refuses."""
        try:
            if left() == stop:
                return stop
        except Hole:
            if right() == stop:
                return stop
            raise
        return right()

    def at_key(self, k, env, luck):
        if k[0] == 'm':
            return k[1]
        if k[0] == 'at':
            return env.of(k[1]) + k[2] if k[2] else env.of(k[1])
        return self.ev(k, env, luck)

    def read(self, name, key, env, luck):
        """A fact, a draw or a def at a key: once a course for each law date, cut and set of pins."""
        d = self.defs.get(name)
        if d is not None and d['at'] is not None:
            env = env.but(law=self.date(d['at'], key))
        memo = (name, key, env.law, env.cut, env.pins)
        if memo in luck.memo:
            if isinstance(luck.memo[memo], (Refused, Hole)):
                raise luck.memo[memo]
            return luck.memo[memo]
        try:
            got = self.fresh(name, key, d, env, luck)
        except (Refused, Hole) as r:
            luck.memo[memo] = r
            raise
        luck.memo[memo] = got
        return got

    def fresh(self, name, key, d, env, luck):
        for n, k, v in env.pins:
            if n == name and k in (key, None):
                return self.sample(name, key, v, env, luck) if isinstance(v, tuple) else v
        if d is None:
            v = self.row(name, key, env)
            return self.sample(name, key, v, env, luck) if isinstance(v, tuple) else v
        inside = env.but(names=(('m', key),) if d['keys'] else ())
        chosen = []
        for label, value, when in sorted(d['rules'], key=lambda r: r[0]):
            if when is None or self.ev(when, inside, luck):
                chosen.append(value)
        if len(chosen) != 1:
            raise AssertionError('%s: %d rules apply' % (name, len(chosen)))
        v = chosen[0]
        return self.sample(name, key, v, inside, luck) if v[0] in ('binomial', 'discrete') else self.ev(v, inside, luck)

    def row(self, name, key, env):
        x, best = self.facts[name], None
        for k, v, known, span in x['rows']:
            if known > env.cut or (span is not None and not (span[0] <= env.law and (span[1] is None or env.law <= span[1]))):
                continue
            if k in (key, None, '*') and (best is None or best[0] in (None, '*')):
                best = (k, v)
        if best is None:
            raise AssertionError('no row for %s at %s' % (name, key))
        return best[1]

    def sample(self, name, key, v, env, luck):
        """The value of the draw at `name[key]` under the distribution v."""
        if v[0] == 'binomial':
            p = self.ev(v[2], env, luck) if isinstance(v[2], tuple) else v[2]
            dist = coin(p, int(self.ev(v[1], env, luck)) if isinstance(v[1], tuple) else v[1])
        else:
            dist = tuple((f, self.ev(v[1], env.bind('f', f), luck)) for f in self.faces)
        luck.days.add(env.law)
        for at, (how, x) in env.samples:
            if at == (name, key):
                return x if how == 'value' else fixed(dist, x)
        return luck.draw((name, key), dist, env.law)

    def date(self, e, key):
        if e[0] == 'c':
            return self.facts[e[1]]['rows'][0][1]
        return dt.date(YEAR, key, 1 if e[0] == 'start' else e[2])

    # -- the walk ---------------------------------------------------------------------------------------------------

    def due(self, env, luck):
        """Every movement as (day, whether it is a decision, its move, its month), in the order they book. The days
        are read at the ask's cut; those that are drawn are drawn, to know."""
        memo = ('due', env.cut, env.pins)
        if memo not in luck.memo:
            out = []
            for i, m in enumerate(self.moves):
                for k in range(1, self.months + 1):
                    on = m['on']
                    day = dt.date(YEAR, k, on[-1])
                    if on[0] == 'shifted':
                        day = dt.date(YEAR, k, on[3]) + dt.timedelta(
                            int(self.ev(on[2], env.but(law=None, names=(('m', k),)), luck)))
                    out.append((day, m['reads'], i, k))
            luck.memo[memo] = sorted(out)
        return luck.memo[memo]

    def moved(self, m, k, cut, now, env, luck):
        """What movement k of m moves as known on `cut`, 0 where its `when` is false."""
        then = env.but(law=self.date(m['at'], k) if m['at'] is not None else None, cut=cut,
                       names=(('m', k), ('now', now)))
        if m['when'] is not None and not self.ev(m['when'], then, luck):
            return F(0)
        x = self.ev(m['amount'], then, luck)
        if x < 0:
            raise AssertionError('a negative amount')
        return x

    def changed(self, n, env, luck):
        """{place: the first day a later version leaves it a hole} by the first n movements: the plans among them that
        a version known after their day, and by the cut, makes move another amount."""
        memo = ('changed', n, env.cut, env.pins)
        if memo not in luck.memo:
            out = {}
            known = sorted({r[2] for x in self.facts.values() for r in x['rows'] if r[2] <= env.cut})
            for day, decides, i, k in self.due(env, luck)[:n]:
                m = self.moves[i]
                if decides or day > env.cut:
                    continue
                was = self.moved(m, k, day, None, env, luck)
                for v in known:
                    if v > day and self.moved(m, k, v, None, env, luck) != was:
                        for p in (m['from'], m['to']):
                            out[p] = min(v, out.get(p, v))
                        break
            luck.memo[memo] = out
        return luck.memo[memo]

    def after(self, n, env, luck):
        """{place: balance} once the first n movements are booked; None where a decision's hole left it unknown."""
        if n == 0:
            return {'konto': F(0), 'inne': F(0), 'world': F(0)}
        memo = ('after', n, env.cut, env.pins)
        if memo not in luck.memo:
            was = self.after(n - 1, env, luck)
            day, decides, i, k = self.due(env, luck)[n - 1]
            m, now = self.moves[i], dict(was)
            if decides and (was['konto'] is None or self.changed(n - 1, env, luck).get('konto', dt.date.max) <= day):
                now[m['from']] = now[m['to']] = None
            else:
                x = self.moved(m, k, min(day, env.cut), was['konto'], env, luck)
                for p, s in ((m['from'], -x), (m['to'], x)):
                    now[p] = None if now[p] is None else now[p] + s
            luck.memo[memo] = now
        return luck.memo[memo]

    def balance(self, place, day, env, luck):
        if not isinstance(day, dt.date):
            return day  # `bal(konto)` inside a decision: the balance at its point
        n = sum(1 for due in self.due(env, luck) if due[0] <= day)
        x = self.after(n, env, luck)[place]
        if x is None or self.changed(n, env, luck).get(place, dt.date.max) <= day:
            raise Hole()
        return x

    # -- a question -------------------------------------------------------------------------------------------------

    def query(self, q, env):
        _, kind, a, where, level = q
        lvl = None if level is None else self.ev(level, env, Luck({}))
        return query(kind, lambda luck: self.ev(a, env, luck),
                     None if where is None else lambda luck: self.ev(where, env, luck), lvl)

    def answer(self, a):
        """(value, kept, courses, horizon) of an ask that is one query."""
        env = Env(a['law'], a['cut'] or self.on, tuple(a['with']), tuple(a['sample']))
        return self.query(a['q'], env)


def fixed(dist, u):
    """The quantile of `dist` at a uniform u that lies on no edge."""
    total, below = sum(F(w) for _, w in dist), F(0)
    for v, w in dist:
        below += F(w) / total
        if w and u < below:
            return v
    raise AssertionError('u past the last value')
