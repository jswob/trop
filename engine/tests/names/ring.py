"""The right figures of the texts a rule's name decides (#296), by a second method: the words of ENGINE §4.2 and §4.3 alone,
never an interpreter's. Standard library only.

It reads the small part of Tally those texts use (accounts in PLN, inputs, defs, moves with `on`, `when`, one leg, `ties by`,
asks of balances, amounts and defs, `explain` of a def: its figure
where a rule first reads it) and walks the days:

- a day's plans first, then its rules, one that reads a place another moves after it, `ties by` between two of a family;
- a forecast `bal(x, d) from t` is a walk of its own from t. Inside a rule due on t it starts at that rule's point and counts
  what the day hasn't run yet: a rule whose turn has passed isn't counted again, whether it was booked or left out;
- it leaves out what depends on what holds it: the rule itself, or for a def every rule that reads it (LANGUAGE §5.14.1).

ring.tsv holds what it gives, a text, an ask and a figure a row; a refusal is named by its code and amount. A row of
m4/vectors.tsv held for #296 whose stored answer isn't that figure has it in m4/spec.tsv.

    python3 -I -B engine/tests/names/ring.py               -> writes ring.tsv, its texts' figures worked again
    python3 -I -B engine/tests/names/ring.py --check       -> exit 1 if a figure isn't as worked here
    python3 -I -B engine/tests/names/ring.py TEXT...       -> the asks of a text as worked here
"""
import calendar
import datetime
import os
import re
import sys
from fractions import Fraction as Q

HERE = os.path.dirname(os.path.abspath(__file__))
TESTS = os.path.dirname(HERE)
TOKEN = re.compile(r'\s*(\d{4}-\d\d-\d\d|\d{4}-\d\d|\d[\d ]*(?:\.\d+)?|\w+(?:\.\w+)*|\.\w+(?:\.\w+)*|[<>=!]=|\.\.|[-+*/()\[\],<>%])')
DAY = datetime.timedelta(days=1)


class Refused(Exception):
    pass


def month(m, dom=None):
    y, k = m
    return datetime.date(y, k, dom if dom else calendar.monthrange(y, k)[1])


class Parser:
    """An expression as a function of (the world, the keys); the whole text of a line."""

    def __init__(self, text):
        self.t = TOKEN.findall(text)
        self.i = 0

    def peek(self):
        return self.t[self.i] if self.i < len(self.t) else ''

    def take(self, want=None):
        got = self.peek()
        if want and got != want:
            raise SyntaxError('%s where %s is due in %s' % (got, want, self.t))
        self.i += 1
        return got

    def list(self, end):
        out = []
        while self.peek() != end:
            out.append(self.compare())
            if self.peek() == ',':
                self.take()
        self.take(end)
        return out

    def compare(self):
        a = self.sum()
        if self.peek() in ('>', '<', '>=', '<=', '=='):
            op, b = self.take(), self.sum()
            f = {'>': lambda x, y: x > y, '<': lambda x, y: x < y, '>=': lambda x, y: x >= y,
                 '<=': lambda x, y: x <= y, '==': lambda x, y: x == y}[op]
            return lambda w, k: f(a(w, k), b(w, k))
        return a

    def sum(self):
        a = self.product()
        while self.peek() in ('+', '-'):
            op, l, r = self.take(), a, self.product()
            a = (lambda w, k, l=l, r=r: l(w, k) + r(w, k)) if op == '+' else (lambda w, k, l=l, r=r: l(w, k) - r(w, k))
        return a

    def product(self):
        a = self.atom()
        while self.peek() in ('*', '/'):
            op, l, r = self.take(), a, self.atom()
            a = (lambda w, k, l=l, r=r: l(w, k) * r(w, k)) if op == '*' else (lambda w, k, l=l, r=r: l(w, k) / r(w, k))
        return a

    def atom(self):
        t = self.take()
        if t == '-':
            a = self.atom()
            return lambda w, k: -a(w, k)
        if t == '(':
            a = self.compare()
            self.take(')')
            return a
        if re.fullmatch(r'\d{4}-\d\d-\d\d', t):
            d = datetime.date.fromisoformat(t)
            return lambda w, k: d
        if re.fullmatch(r'\d{4}-\d\d', t):
            m = (int(t[:4]), int(t[5:]))
            return lambda w, k: m
        if t[0].isdigit():
            q = Q(t.replace(' ', ''))
            if self.peek() in ('PLN', '%'):
                q = q / 100 if self.take() == '%' else q
            return lambda w, k: q
        if self.peek() == '(':
            self.take()
            if t == 'bal':
                place = self.take()
                day = None
                if self.peek() == ',':
                    self.take()
                    day = self.sum()
                self.take(')')
                start = None
                if self.peek() == 'from':
                    self.take()
                    start = self.atom()
                return lambda w, k: w.bal(place, day and day(w, k), start and start(w, k))
            if t == 'round':
                a = self.sum()
                while self.take() != ')' or self.peek() == ',':
                    pass
                return lambda w, k: Q((a(w, k) * 100 + Q(1, 2)).__floor__(), 100)
            args = self.list(')')
            f = {'max': max, 'min': min, 'day_of': lambda m, d: month(m, int(d)), 'end_of': month,
                 'pos': lambda x: x}[t]
            return lambda w, k: f(*(a(w, k) for a in args))
        keys = []
        if self.peek() == '[':
            self.take()
            keys = self.list(']')
        field = ''
        if self.peek() == '.cash.amount':
            self.take()
            field = 'amount'
        if t.endswith('.cash.amount') and not keys:
            t, field = t[:-len('.cash.amount')], 'amount'
        return lambda w, k: w.name(t, tuple(a(w, k) for a in keys), k, field)


class Text:
    def __init__(self, text):
        self.values, self.percent, self.index, self.defs, self.moves, self.open, self.asks = {}, set(), {}, {}, {}, {}, {}
        cur = None
        for line in re.sub(r'\n\n+', '\n', text).split('\n'):
            head, body = re.match(r'(\w*)(.*)', line).groups()
            if head == 'index':
                n, what = body.split('=')
                self.index[n.strip()] = self.members(what.strip())
            elif head == 'input':
                if body.rstrip().endswith('%'):
                    self.percent.add(re.match(r' (\w+)', body)[1])
            elif head == 'def':
                n, var, e = re.match(r' (\w+)(?:\[(\w+) in \w+\])?: .*? = (.*)', body).groups()
                self.defs[n] = (var, Parser(e).compare(), e)
            elif head == 'move':
                n, var, ix = re.match(r' (\w+)(?:\[(\w+) in (\w+)\])?', body).groups()
                cur = self.moves[n] = {'var': var, 'index': ix, 'reads': None, 'when': None, 'ties': None, 'text': ''}
            elif head == 'ask':
                n, e = re.match(r' (\w+): (.*)', body).groups()
                self.asks[n] = e
            elif head:
                cur = None
            elif cur is not None and line.strip():
                word, rest = line.split(None, 1)
                cur['text'] += rest + '\n'
                if word == 'on':
                    cur['on'] = Parser(rest).sum()
                elif word == 'when':
                    cur['when'] = Parser(rest).compare()
                elif word == 'reads':
                    cur['reads'] = [x.strip() for x in rest.split(',')]
                elif word == 'ties':
                    cur['ties'] = rest
                elif word == 'after':
                    cur['after'] = rest.strip()
                elif word == 'leg':
                    cur['from'], cur['to'], e = re.match(r'\w+ from (\w+) to (\w+) amount (.*)', rest).groups()
                    cur['amount'] = Parser(e).sum()
            elif line.startswith('  '):
                m = re.match(r'  opening\[(\w+)\] = (-?)([\d. ]+) PLN', line)
                v = re.match(r'  (\w+)(?:\[([\w-]+)\])? = ([^"]+)', line)
                if m:
                    self.open[m[1]] = Q(m[3].replace(' ', '')) * (-1 if m[2] else 1)
                elif v:
                    got = Parser(v[3]).sum()(None, {})
                    self.values[v[1], (self.key(v[2]),) if v[2] else ()] = got / 100 if v[1] in self.percent and '%' not in v[3] else got
        self.due = {}
        for n, m in self.moves.items():
            for key in self.index[m['index']] if m['index'] else [None]:
                k = {m['var']: key} if m['var'] else {}
                self.due.setdefault(m['on'](Walk(self, {}, None, 0, set()), k), []).append((n, key))
        self.order = {d: self.sort(ins) for d, ins in self.due.items()}

    @staticmethod
    def key(s):
        return Q(s) if s.isdigit() else (int(s[:4]), int(s[5:])) if re.fullmatch(r'\d{4}-\d\d', s) else s

    def members(self, what):
        if what.startswith('['):
            return [x.strip() for x in what[1:-1].split(',')]
        kind, span = what.split(None, 1)
        a, b = (self.key(x) for x in span.split('..'))
        if kind == 'int':
            return [Q(x) for x in range(int(a), int(b) + 1)]
        return [(a[0] + (a[1] - 1 + i) // 12, (a[1] - 1 + i) % 12 + 1)
                for i in range((b[0] - a[0]) * 12 + b[1] - a[1] + 1)]

    def sort(self, instances):
        """A day's plans, then its rules, one that reads what another moves after it; the text's place breaks no tie: two
        rules that read each other's place are refused."""
        plans = [i for i in instances if self.moves[i[0]]['reads'] is None]
        left, out = [i for i in instances if i not in plans], []
        after = {i: {j for j in left if j[0] not in self.follow([i[0]]) and
                     set(self.moves[i[0]]['reads']) & {j[0], self.moves[j[0]]['from'], self.moves[j[0]]['to']}} for i in left}
        for i in left:
            for j in left:
                if i != j and i[0] == j[0] and self.index[self.moves[i[0]]['index']].index(j[1]) < self.index[self.moves[i[0]]['index']].index(i[1]):
                    after[i].add(j)
        while left:
            free = [i for i in left if not after[i] & set(left)]
            if not free:
                raise Refused('RUN-ORDER')
            out.append(free[0])
            left.remove(free[0])
        return plans + out

    def follow(self, moves):
        """Those rules and every one that reads their legs, directly or through another."""
        out = set(moves)
        while True:
            more = {n for n, m in self.moves.items() if set(m['reads'] or ()) & out} - out
            if not more:
                return out
            out |= more

    def readers(self, name):
        """The rules that read def `name`."""
        return self.follow(n for n, m in self.moves.items() if re.search(r'\b%s\b' % name, m['text']))


class Walk:
    """A walk at a point: the balances there, the day, how many of the day's movements have had their turn, what it leaves
    out, and the main walk's changes."""

    def __init__(self, text, held, day, turn, out, holder=None):
        self.x, self.held, self.day, self.turn, self.out, self.holder = text, held, day, turn, out, holder
        self.amounts, self.past, self.seen = {}, [], {}

    def name(self, n, keys, k, field):
        if n in k and not keys:
            return k[n]
        if n in self.x.defs:
            var, e, _ = self.x.defs[n]
            key = keys[0] if keys else None
            old, self.holder = self.holder, self.x.readers(n)
            try:
                got = e(self, {var: key} if var else {})
                self.seen.setdefault((n, key), got)
                return got
            finally:
                self.holder = old
        if field == 'amount':
            return self.booked(n, keys[0] if keys else None)
        if (n, keys) in self.x.values:
            return self.x.values[n, keys]
        return n

    def booked(self, n, key):
        got = self.amounts[n, key]
        if isinstance(got, Refused):
            raise got
        return got

    def bal(self, place, day, start):
        if start is None:
            if day is None or self.day is None or day >= self.day:
                return self.known(self.held, place)
            return self.known([h for d, h in self.past if d <= day][-1], place)
        if start == self.day:
            w = Walk(self.x, dict(self.held), start, self.turn, set(self.holder or ()))
        else:
            before = [h for d, h in self.past if d < start]
            w = Walk(self.x, dict(before[-1] if before else self.x.open), start, 0, set(self.holder or ()))
        return w.go(day).known(w.held, place)

    @staticmethod
    def known(held, place):
        got = held.get(place, Q(0))
        if isinstance(got, Refused):
            raise got
        return got

    def go(self, last):
        first = self.day
        for d in sorted(x for x in self.x.order if (first is None or x >= first) and x <= last):
            if d != first:
                self.day, self.turn = d, 0
            for n, key in self.x.order[d][self.turn:]:
                self.turn += 1
                if n not in self.out:
                    self.book(n, key)
            self.past.append((d, dict(self.held)))
        self.day = None
        return self

    def book(self, n, key):
        m = self.x.moves[n]
        k = {m['var']: key} if m['var'] else {}
        self.holder = self.x.follow([n])
        try:
            if m['when'] and not m['when'](self, k):
                return
            a = m['amount'](self, k)
            if a < 0:
                raise Refused('RUN-NEG %.2f' % a)
        except Refused as e:
            a = e
        self.amounts[n, key] = a
        for place, sign in ((m['from'], -1), (m['to'], 1)):
            if place != 'world':
                old = self.held.get(place, Q(0))
                self.held[place] = a if isinstance(a, Refused) else old if isinstance(old, Refused) else old + sign * a


def shown(q):
    return q if isinstance(q, str) else '%s%s PLN' % ('-' if q < 0 else '', '{:,.2f}'.format(abs(q)).replace(',', ' '))


def work(path):
    """[(ask line's head, its figure)] of a text; an `explain` has the figure at the point of the first rule that reads it."""
    with open(path, encoding='utf-8') as f:
        x = Text(f.read())
    out = []
    for n, e in x.asks.items():
        if 'if ' in e:
            continue
        reader = Point if e.startswith('explain ') else Ask
        e = e.removeprefix('explain ')
        line, bind = re.fullmatch(r'(.*?)(?: for (.*))?', e).groups()
        keys = [('', {})]
        if bind:
            var, among = re.fullmatch(r'(\w+) in (.*)', bind).groups()
            members = [datetime.date.fromisoformat(d.strip()) for d in among[1:-1].split(',')] if among[0] == '[' else x.index[among]
            keys = [(' (%s = %s)' % (var, '%d-%02d' % m if isinstance(m, tuple) else m), {var: m}) for m in members]
        for head, k in keys:
            got = []
            for part in Parser('(' + line + ',)').parts():
                main = Walk(x, dict(x.open), None, 0, set())
                main.go(datetime.date(2026, 12, 1))
                try:
                    got.append(shown(part(reader(main), k)))
                except Refused as r:
                    got.append('refused: %s' % r)
            out.append((n + head, got[0] if len(got) == 1 else '(%s)' % ', '.join(got)))
    return sorted(out)


class Ask(Walk):
    """An ask's reads: balances of the main walk on their days, a forecast from the start of its day."""

    def __init__(self, main):
        super().__init__(main.x, main.held, None, 0, set())
        self.past, self.amounts = main.past, main.amounts

    def bal(self, place, day, start):
        if start is not None:
            return super().bal(place, day, start)
        before = [h for d, h in self.past if d <= day]
        return self.known(before[-1] if before else self.x.open, place)


class Point(Ask):
    """What the walk's rules saw: a def's figure at the point of the first that reads it."""

    def __init__(self, main):
        super().__init__(main)
        self.saw = main.seen

    def name(self, n, keys, k, field):
        if n in self.x.defs:
            return self.saw.get((n, keys[0] if keys else None), 'read by no rule')
        return super().name(n, keys, k, field)


def parts(self):
    self.take('(')
    return self.list(')')


Parser.parts = parts


TABLE = os.path.join(HERE, 'ring.tsv')


def table():
    with open(TABLE, encoding='utf-8') as f:
        return [line.split('\t') for line in f.read().splitlines()[1:]]


def main(args):
    if args and args != ['--check']:
        for path in args:
            for head, got in work(path):
                print('%s: %s' % (head, got))
        return 0
    old, texts = table(), []
    for text, _, _ in old:
        texts += [text] if text not in texts else []
    new = [[text, ask, got] for text in texts for ask, got in work(os.path.join(TESTS, text))]
    if not args:
        with open(TABLE, 'w', encoding='utf-8', newline='') as f:
            f.write(''.join('\t'.join(r) + '\n' for r in [['text', 'ask', 'figure'], *new]))
    bad = [r for r in new if r not in old] + [r for r in old if r not in new]
    for r in bad if args else []:
        print('  not in both:', *r)
    print('names/ring.py: %d texts, %d figures, %d not as worked' % (len(texts), len(new), len(bad) if args else 0))
    return 1 if args and bad else 0


if __name__ == '__main__':
    sys.setrecursionlimit(10000)
    sys.exit(main(sys.argv[1:]))
