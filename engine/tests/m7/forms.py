"""The forms where chance meets a bank row, a later change, a rule's own supposition and a forecast (issues #289, #290;
PROPERTIES.md § M7): tree.py's small language with a walk of its own. gen_m7.py makes the texts; what a form means is
written here from LANGUAGE.md alone, and shares no line with refcore or the engine:

- §5.19: a row stands in for the instance it fulfils, by the name alone; that instance isn't booked, and (§5.16) isn't
  drawn. A row that names a decision dated its own day is booked at that decision's point, any other in its day's
  first batch. `bal(…) modelled` counts no row, and every instance the rows stand in for at its booking cut; a
  decision's is computed against the booked balances less its own rows. A field read of the instance stays the plan's.
- §5.14.3: a version known after a plan's day changes it by an adjustment. A movement that fulfils it settles it, on
  whatever day it is dated, the change's day or any before it; unsettled, the places are holes from the version on. A
  row that settles a change its version doesn't make is refused (RUN-RECORD).
- §5.14.1: `bal(x, d) from t` starts from x's balance at the start of t in the walk at the ask's cut, and books what is
  dated t through d as known on t, rows after t unused, the movements that depend on its holder left out. §5.16: under
  `random at mean` an amount dated after t counts at its distribution's mean, one on or before t as drawn.
- §5.16: a leg reads the walk as far as its own booking: a day's rows, then its plans, then its decision, each in the
  order of their names. A decision reads an outcome only at a law date on or before its own day, through a plan's leg
  too (RUN-FUTURE).
- §5.11: a sample pin a rule writes holds inside that rule, in its queries too. §5.16: one from outside, the asker's,
  a decision knows from the day the outcome shows, and never in a query of its own.

More expressions:

    ('start', place, day)              bal(place, day start)
    ('modelled', place, day)           bal(place, day) modelled
    ('from', place, day, t, clause, left)   bal(place, day) from t [random at mean], the moves in `left` left out;
                                       a day is a date, ('dom', input, n) of m, or ('end',) of m
    ('leg', move, key)                 move[key].cash.amount
    ('flows', move, key, month)        flows(move[key], month)
    ('moved', month)                   sum(x.cash.amount for x in transfers over month)
    ('under', name, key, value, a)     (a as if {sample name[key] = value})
    ('change',)                        a.change, in a settlement

A move may be `{'settles': True, 'on': ('day', input, date) or ('its day',), 'amount'}`, one for each adjustment. A row is
{'id', 'on', 'from', 'to', 'amount', 'fulfils': ('move', name, month) or ('change', name, month, known), 'known'}.
"""
import datetime as dt
from fractions import Fraction as F

try:
    from courses import Hole, Refused, TooMany
    from tree import YEAR, Env, Text, fixed, month
except ImportError:
    from m7.courses import Hole, Refused, TooMany
    from m7.tree import YEAR, Env, Text, fixed, month

ROW, PLAN, DECISION = 0, 1, 2  # the order of a day's bookings (L §5.14.2)


class Open(AssertionError):
    """A draft that asks what the text leaves open, or whose decision would move less than nothing: gen_m7.py takes its
    next seed."""


class World(Env):
    """Beside Env's: `own`, the day of the decision whose rule is read; `asked`, whether inside a query of it; `inner`,
    the sample pins its own rule wrote; `mean`, whether an open amount counts at its mean."""
    __slots__ = ('own', 'asked', 'inner', 'mean', 'whole')

    def __init__(self, law, cut, pins=(), samples=(), names=(), own=None, asked=False, inner=(), mean=False, whole=None):
        super().__init__(law, cut, pins, samples, names)
        self.own, self.asked, self.inner, self.mean = own, asked, inner, mean
        self.whole = cut if whole is None else whole  # the ask's cut K, whatever cut a rule's facts are read at

    def but(self, **new):
        got = {k: getattr(self, k) for k in ('law', 'cut', 'pins', 'samples', 'own', 'asked', 'inner', 'mean', 'whole')}
        got['names'] = self.vars
        got.update(new)
        return World(**got)

    def key(self):
        return self.law, self.cut, self.pins, self.samples, self.own, self.asked, self.inner, self.mean, self.whole


class Ledger(Text):
    wrong = ''  # the fault laws_m7.py plants (FAULTS): one word, read where the rule it breaks is written

    def __init__(self, name, on, end):
        super().__init__(name, on, end)
        self.opening, self.rows = {'konto': F(0), 'inne': F(0)}, []

    # -- as Tally --------------------------------------------------------------------------------------------------

    def say(self, e, tight=False):
        k = e[0]
        if k == 'start':
            return 'bal(%s, %s start)' % (e[1], e[2])
        if k == 'leg':
            return '%s[%s].cash.amount' % (e[1], self.key(e[2]))
        if k == 'flows':
            return 'flows(%s[%s], %s)' % (e[1], month(e[2]), month(e[3]))
        if k == 'moved':
            return 'sum(x.cash.amount for x in transfers over %s)' % month(e[1])
        if k == 'change':
            return 'a.change'
        if k == 'modelled':
            s = 'bal(%s, %s) modelled' % (e[1], e[2])
        elif k == 'from':
            s = 'bal(%s, %s) from %s%s' % (e[1], self.when(e[2]), self.when(e[3]), ' random at mean' if e[4] else '')
        elif k == 'under':
            s = '%s as if {sample %s[%s] = %s}' % (self.say(e[4], True), e[1], self.key(e[2]), e[3])
        else:
            return super().say(e, tight)
        return '(%s)' % s if tight else s

    @staticmethod
    def when(d):
        return str(d) if isinstance(d, dt.date) else 'end_of(m)' if d[0] == 'end' else 'day_of(m, %s)' % d[1]

    def inputs(self):
        return ['input bank: observed'] if self.rows else []

    def more_rows(self):
        out = [(self.start, 'opening[%s] = %s PLN at %s start' % (p, float(x) if x % 1 else int(x), self.start))
               for p, x in sorted(self.opening.items())]
        for r in self.rows:
            f = r['fulfils']
            what = '%s[%s]' % (f[1], month(f[2])) if f[0] == 'move' else 'adjustments[%s[%s].cash, @%s]' % (
                f[1], month(f[2]), f[3])
            out.append((r['known'], 'bank[%s] = (on: %s, kind: transfers, leg cash from %s to %s amount %.2f PLN, fulfils: %s)' % (
                r['id'], r['on'], r['from'], r['to'], float(r['amount']), what)))
        return out

    def write(self, m):
        if not m.get('settles'):
            return super().write(m)
        return ['move %s[a in adjustments over yr]: transfers' % m['name'],
                '  on %s' % ('a.day' if m['on'][0] == 'its day' else m['on'][1]),
                '  leg cash from %s to %s amount %s' % (m['from'], m['to'], self.say(m['amount'])), '  fulfils a']

    # -- on one course ---------------------------------------------------------------------------------------------

    def ev(self, e, env, luck):
        k = e[0]
        if k == 'start':
            return self.balance(e[1], e[2] - dt.timedelta(1), env, luck)
        if k == 'modelled':
            return self.modelled(e[1], e[2], env, luck)
        if k == 'from':
            return self.forecast(e, env, luck)
        if k == 'leg':
            return self.leg(e[1], self.at_key(e[2], env, luck), env, luck)
        if k == 'flows':
            return self.flows(e[1], e[2], e[3], env, luck)
        if k == 'moved':
            return self.moved_in(e[1], env, luck)
        if k == 'change':
            return env.of('change')
        if k == 'under':
            pin = (((e[1], self.at_key(e[2], env, luck)), ('value', F(e[3]))),)
            if env.own is None:
                return self.ev(e[4], env.but(samples=pin + env.samples), luck)
            return self.ev(e[4], env.but(inner=pin + env.inner), luck)
        if k == 'query':
            return self.query(e, env.but(asked=True))[0]
        return super().ev(e, env, luck)

    def read(self, name, key, env, luck):
        d = self.defs.get(name)
        if d is not None and d['at'] is not None:
            env = env.but(law=self.date(d['at'], key))
        memo = ('read', name, key) + env.key()
        if memo not in luck.memo:
            try:
                luck.memo[memo] = self.fresh(name, key, d, env, luck)
            except (Refused, Hole) as r:
                luck.memo[memo] = r
        if isinstance(luck.memo[memo], (Refused, Hole)):
            raise luck.memo[memo]
        return luck.memo[memo]

    def sample(self, name, key, v, env, luck):
        if v[0] == 'binomial':
            n, p = (self.ev(x, env, luck) if isinstance(x, tuple) else x for x in v[1:])
        luck.days.add(env.law)
        if env.mean:
            return F(n) * p if v[0] == 'binomial' else F(v[1])
        own = env.own is not None
        lost = own and env.asked and (self.wrong == 'pin' or self.wrong == 'pinned' and env.samples)
        pins = () if lost else env.inner
        if not (own and env.asked):
            if own and env.law is not None and env.law > env.own and self.wrong != 'future':
                raise Refused('RUN-FUTURE')
            pins += env.samples
        for at, (how, x) in pins:
            if at == (name, key):
                return x if how == 'value' else fixed(self.dist(n, p), x)
        if v[0] == 'poisson':
            raise TooMany()  # no finite list of values
        return luck.draw((name, key), self.dist(n, p), env.law)

    @staticmethod
    def dist(n, p):
        from m7.courses import coin
        return coin(F(p), int(n))

    # -- the movements ----------------------------------------------------------------------------------------------

    def move(self, name):
        return next(m for m in self.moves if m['name'] == name)

    @staticmethod
    def day_in(m, k):
        return dt.date(YEAR, k, m['on'][2])

    def stood(self, env):
        """{(move, month): the rows the cut sees that stand in for it}."""
        out = {}
        for r in self.rows:
            if r['known'] <= env.cut and r['fulfils'][0] == 'move':
                out.setdefault(r['fulfils'][1:], []).append(r)
        return out

    def instances(self):
        """(day, class, name, month, move) of every plan and decision, stood in for or not."""
        return sorted(((self.day_in(m, k), DECISION if m['reads'] else PLAN, m['name'], '%02d' % k, m)
                       for m in self.moves if not m.get('settles') for k in range(1, self.months + 1)), key=lambda x: x[:4])

    def adjusted(self, env, luck):
        """[(move, month, known, the change)]: what each later version makes of a booked plan, known by the cut."""
        memo = ('adjusted',) + env.key()
        if memo not in luck.memo:
            out, stood = [], self.stood(env)
            known = sorted({r[2] for x in self.facts.values() for r in x['rows'] if r[2] <= env.cut})
            for day, cls, name, k, m in self.instances():
                if cls == DECISION or (name, int(k)) in stood or day > env.cut:
                    continue
                later = [v for v in known if v > day][:1 if self.wrong == 'second' else None]
                was = self.plan(m, int(k), day, env, luck) if later else None
                for v in later:
                    new = self.plan(m, int(k), v, env, luck)
                    if new != was:
                        out.append((m, int(k), v, new - was))
                    was = new
            luck.memo[memo] = out
        return luck.memo[memo]

    def entries(self, env, luck):
        """What the walk at the cut books, in its order: [(day, class, name, key, move or None, row or None, change)]."""
        memo = ('entries',) + env.key()
        if memo not in luck.memo:
            out, stood = [], self.stood(env)
            for day, cls, name, k, m in self.instances():
                if (name, int(k)) not in stood:
                    out.append((day, cls, name, k, m, None, None))
                elif self.wrong == 'decision' and cls == DECISION:
                    self.decide(m, int(k), day, F(10 ** 6), min(day, env.cut), env, luck)
            for r in self.rows:
                if r['known'] <= env.cut:
                    f, cls, name = r['fulfils'], ROW, 'bank'
                    if f[0] == 'move' and self.move(f[1])['reads'] and self.day_in(self.move(f[1]), f[2]) == r['on']:
                        cls, name = DECISION, f[1]
                    out.append((r['on'], cls, name, r['id'], None, r, None))
            for s in self.moves:
                if s.get('settles'):
                    for m, k, v, change in self.adjusted(env, luck):
                        out.append((v if s['on'][0] == 'its day' else s['on'][2], PLAN, s['name'], '%s%02d%s' % (m['name'], k, v),
                                    s, None, change))
            luck.memo[memo] = sorted(out, key=lambda x: x[:4])
        return luck.memo[memo]

    def plan(self, m, k, cut, env, luck):
        """What plan k of m moves as known on `cut`."""
        return self.ev(m['amount'], env.but(law=None, cut=cut, names=(('m', k),)), luck)

    def decide(self, m, k, day, konto, cut, env, luck):
        """What a decision taken on `day` moves, konto standing at `konto` at its point."""
        x = self.ev(m['amount'], env.but(law=None, cut=cut, own=day, inner=(), names=(('m', k), ('now', konto))), luck)
        if x < 0:
            raise Open('a negative amount')
        return x

    def state(self, n, env, luck):
        """({place: balance}, the last one's amount) once the first n entries are booked; None for a hole."""
        if n == 0:
            return {'world': F(0), **self.opening}, None
        memo = ('state', n) + env.key()
        if memo not in luck.memo:
            now = dict(self.state(n - 1, env, luck)[0])
            day, cls, name, k, m, row, change = self.entries(env, luck)[n - 1]
            if row is not None:
                f = row['fulfils']
                if f[0] == 'change' and not any((a['name'], i, v) == f[1:] for a, i, v, _ in self.adjusted(env, luck)):
                    raise Refused('RUN-RECORD')
                m, x = row, row['amount']
            elif change is not None:
                x = self.ev(m['amount'], env.but(law=None, names=(('change', change),)), luck)
            elif cls == PLAN:
                x = self.plan(m, int(k), min(day, env.cut), env, luck)
            else:
                konto = None if self.holes(n - 1, env, luck).get('konto', dt.date.max) <= day else now['konto']
                x = None if konto is None else self.decide(m, int(k), day, konto, min(day, env.cut), env, luck)
            for p, s in ((m['from'], -1), (m['to'], 1)):
                now[p] = None if now[p] is None or x is None else now[p] + s * x
            luck.memo[memo] = now, x
        return luck.memo[memo]

    def holes(self, n, env, luck):
        """{place: the day from which a change nothing settles leaves it a hole}, by the first n entries' plans."""
        if any(m.get('settles') for m in self.moves):
            return {}
        booked = {(e[2], int(e[3])) for e in self.entries(env, luck)[:n] if e[1] == PLAN}
        if not any(r[2] > self.start for x in self.facts.values() for r in x['rows'] if r[2] <= env.cut):
            return {}
        paid = {r['fulfils'][1:] for r in self.rows if r['known'] <= env.cut and r['fulfils'][0] == 'change'}
        out = {}
        for m, k, v, _ in self.adjusted(env, luck):
            if (m['name'], k) in booked and (m['name'], k, v) not in paid:
                for p in (m['from'], m['to']):
                    out[p] = min(v, out.get(p, v))
        return out

    def by(self, day, env, luck, strictly=False):
        """How many entries are dated by `day`."""
        return sum(1 for e in self.entries(env, luck) if (e[0] < day if strictly else e[0] <= day))

    # -- the reads --------------------------------------------------------------------------------------------------

    def early(self, day, env, luck):
        """The planted fault 'early': a read by `day` doesn't see the settlement of a change known later, and refuses its row."""
        if self.wrong == 'early':
            for e in self.entries(env, luck):
                if e[5] is not None and e[5]['fulfils'][0] == 'change' and e[0] <= day < e[5]['fulfils'][3]:
                    raise Refused('RUN-RECORD')
            if any(e[6] is not None and e[0] <= day for e in self.entries(env, luck)):
                return env.but(cut=min(env.cut, day))
        return env

    def balance(self, place, day, env, luck):
        if not isinstance(day, dt.date):
            return day  # `bal(konto)` in a decision: the balance at its point
        env = self.early(day, env, luck)
        n = self.by(day, env, luck)
        x = self.state(n, env, luck)[0][place]
        if x is None or self.holes(n, env, luck).get(place, dt.date.max) <= day:
            raise Hole()
        return x

    def amount(self, m, k, env, luck):
        """An instance's own amount at its booking cut, stood in for or not."""
        day, stood = self.day_in(m, k), self.stood(env).get((m['name'], k))
        if not m['reads']:
            return self.plan(m, k, min(day, env.cut), env, luck)
        n = sum(1 for e in self.entries(env, luck) if e[:3] < (day, DECISION, m['name']))
        konto = self.state(n, env, luck)[0]['konto']
        if konto is None or self.holes(n, env, luck).get('konto', dt.date.max) <= day:
            raise Hole()
        for r in stood or ():
            if r['on'] < day:  # it was booked on its own day: the rule is computed as if it weren't
                konto += r['amount'] * ((r['from'] == 'konto') - (r['to'] == 'konto'))
        return self.decide(m, k, day, konto, min(day, env.cut), env, luck)

    def modelled(self, place, day, env, luck):
        env = self.early(day, env, luck)
        n = self.by(day, env, luck)
        if self.holes(n, env, luck).get(place, dt.date.max) <= day:
            raise Hole()
        self.state(n, env, luck)  # it reads the days the plain balance reads, and the stood-in movements of its own place
        total, stood = self.opening[place], self.stood(env)
        for on, cls, name, k, m in self.instances():
            lost = self.wrong == 'modelled' and cls == PLAN and (name, int(k)) in stood
            if on <= day and place in (m['from'], m['to']) and not lost:
                total += self.amount(m, int(k), env, luck) * ((m['to'] == place) - (m['from'] == place))
        for i, e in enumerate(self.entries(env, luck)[:n]):
            if e[6] is not None:
                total += self.state(i + 1, env, luck)[1] * ((e[4]['to'] == place) - (e[4]['from'] == place))
        return total

    def leg(self, name, k, env, luck):
        m = self.move(name)
        day = self.day_in(m, k)
        if env.own is not None:  # a decision reads a plan's leg, at the plan's own booking cut
            return self.ev(m['amount'], env.but(law=None, names=(('m', k),)), luck)
        here = (day, DECISION if m['reads'] else PLAN, name, '%02d' % k)
        n = sum(1 for e in self.entries(env, luck) if e[:4] < here)
        try:
            self.state(self.by(day, env, luck) if self.wrong == 'day' else n, env, luck)
        except Refused:
            pass  # another movement's refusal: this leg doesn't read that amount (L §8, what a result reads)
        return self.amount(m, k, env, luck)

    def flows(self, name, k, span, env, luck):
        """The instance's own movement in the month, or its rows', with what settles its changes there."""
        m, total = self.move(name), F(0)
        if self.day_in(m, k).month == span and (name, k) not in self.stood(env):
            total += self.amount(m, k, env, luck)
        adjusted = [a for a in self.adjusted(env, luck) if (a[0]['name'], a[1]) == (name, k)]
        paid = any(s.get('settles') for s in self.moves)
        for i, (day, _, _, key, move, row, change) in enumerate(self.entries(env, luck)):
            mine = row is not None and row['fulfils'][1:3] == (name, k) or change is not None and key.startswith('%s%02d' % (name, k))
            if mine and row is not None and row['fulfils'][0] == 'change':
                paid = True
            if mine and day.month == span:
                total += self.state(i + 1, env, luck)[1] * (1 if (move or row)['to'] == m['to'] else -1)
        if any(a[2] < dt.date(YEAR, span + 1, 1) for a in adjusted) and not paid:
            raise Hole()
        return total

    def moved_in(self, span, env, luck):
        env = self.early(dt.date(YEAR, span + 1, 1) - dt.timedelta(1), env, luck)
        return sum(self.state(i + 1, env, luck)[1] for i, e in enumerate(self.entries(env, luck)) if e[0].month == span)

    def forecast(self, e, env, luck):
        _, place, to, t, clause, left = e
        to, t = (d if isinstance(d, dt.date) else dt.date(YEAR, env.of('m') + 1, 1) - dt.timedelta(1) if d[0] == 'end' else
                 dt.date(YEAR, env.of('m'), d[2]) for d in (to, t))
        # it starts in the main walk at the ask's cut, a rule's own forecast too (ENGINE §4.3 step 1)
        main = env.but(law=None, own=None, inner=(), mean=False, names=(), asked=False, cut=env.whole)
        main = self.early(t, main, luck)
        n = self.by(t, main, luck, strictly=True)
        now = dict(self.state(n, main, luck)[0])
        if self.holes(n, main, luck).get(place, dt.date.max) < t:
            raise Hole()
        gone = {key for key, rows in self.stood(env).items() if all(r['on'] < t for r in rows)}
        seen = main.but(cut=min(t, main.cut))  # what falls on or after t counts as known on t (L §5.14.1)
        booked, stood = [], set()
        for r in self.rows:
            if r['on'] != t or self.wrong == 'first':
                continue  # before t it is in the start; after t it is unused
            f = r['fulfils']
            if env.own is not None:
                raise Open('a row on the day of a decision that looks ahead')
            if r['known'] > seen.cut:
                if f[0] == 'move' and self.day_in(self.move(f[1]), f[2]) < t or f[0] == 'change' and f[3] <= t:
                    raise Open('what a row not yet known on the first day leaves of what came before')
                continue
            if f[0] == 'change' and not any((a['name'], i, v) == f[1:] for a, i, v, _ in self.adjusted(seen, luck)):
                raise Refused('RUN-RECORD')
            stood.add(f[1:] if f[0] == 'move' else None)
            booked.append((t, ROW, 'bank', r['id'], r, r['amount']))
        for s in self.moves:
            for a, i, v, change in self.adjusted(seen, luck) if s.get('settles') else ():
                on = v if s['on'][0] == 'its day' else s['on'][2]
                if t <= on <= to:
                    if env.own is not None:
                        raise Open('a settlement ahead of a decision that looks ahead')
                    booked.append((on, PLAN, s['name'], '%s%02d%s' % (a['name'], i, v), s,
                                   self.ev(s['amount'], seen.but(names=(('change', change),)), luck)))
        for day, cls, name, k, m in self.instances():
            if self.wrong == 'window' and cls == PLAN and day < t:
                self.plan(m, int(k), min(day, env.cut), main, luck)
            if not t <= day <= to or name in left or (name, int(k)) in stood:
                continue
            if (name, int(k)) in gone:
                raise Open('a plan in the window whose row came before it')
            booked.append((day, cls, name, k, m, None))
        for day, cls, name, k, m, x in sorted(booked, key=lambda e: e[:4]):
            if x is None and cls == PLAN:
                x = self.plan(m, int(k), seen.cut, seen.but(mean=clause and (day > t or self.wrong == 'clause')), luck)
            elif x is None:
                x = self.decide(m, int(k), day, now['konto'], seen.cut, seen, luck)
            now[m['from']], now[m['to']] = now[m['from']] - x, now[m['to']] + x
        return now[place]

    def answer(self, a):
        env = World(a['law'], a['cut'] or self.on, tuple(a['with']), tuple(a['sample']))
        return self.query(a['q'], env)
