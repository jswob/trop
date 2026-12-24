"""What P8-4's text prints, worked out without refcore and without the engine's paths (issue #289, MILESTONE-M7.md).

p84.tally is R7 (../../m2/bank/) with drawn.tally's two draws. Everything of R7 that reads no draw (pay, rent, the daily
spending, the business, the returns) is taken as one change of konto a day, `p84_days.tsv`: written once by `--days` from
the deterministic R7's daily balances (the engine of M6, whose 2028 and 2036 figures the prototype's pins hold), with the
rule's own payments and OKI's tax taken back out. The rest is written again here from the text, in whole numbers: the
samples (a hash and a lognormal's quantile), the fund's price, the bills, the rule of the 15th, the units, OKI's tax and
net worth. Nothing here is refcore's code or the engine's.

What holds it: with the fixed factor and no bills it gives the deterministic run's own rule, tax and net worth, month by
month (`--check`); on the short horizon it gives refcore's paths (`p84_2028.tally`, held by m7/vectors.tsv).

    python3 -I -B engine/tests/m7/load/p84.py                -> the lines of p84, p86 and of the short twin (about 20 s)
    python3 -I -B engine/tests/m7/load/p84.py --check        -> exit 1 if p84.expected isn't that, or the fixed run differs
    python3 -I -B engine/tests/m7/load/p84.py --judge NAME FILE [--today]
                                                             -> the output in FILE of p84.tally or its twin NAME against it
    python3 -I -B engine/tests/m7/load/p84.py --days FILE    -> writes p84_days.tsv from the engine's answers in FILE
"""
import datetime
import decimal
import functools
import hashlib
import importlib.util
import math
import os
import re
import statistics
import sys
from fractions import Fraction as F

HERE = os.path.dirname(os.path.abspath(__file__))
DAYS, EXPECTED = os.path.join(HERE, 'p84_days.tsv'), os.path.join(HERE, 'p84.expected')
spec = importlib.util.spec_from_file_location('digits', os.path.join(HERE, '..', '..', 'm6', 'digits.py'))
DIGITS = importlib.util.module_from_spec(spec)
spec.loader.exec_module(DIGITS)
FAMILY = next(f for f in DIGITS.families() if f.name == 'quantile_lognormal')
NORM = statistics.NormalDist()
D = datetime.date
FIRST, LAST = D(2026, 10, 17), D(2056, 11, 14)       # after it the last 15th has no next pay, and konto is a hole
ONE = 10 ** 12                                       # a price in 1e-12 zl, a unit in 1e-12 units, a factor in 1e-12
FLOOR, IKE_LIMIT, SEEN_2026 = 100000, 2826000, 2826000        # grosz: floor_15, ike_limit from 2026, ike_seen[2026]
UNITS = 990389826996705 + 756678697232060             # the units of both accounts at 2026-10-31
PRICE = 126 * ONE                                     # etf_price[2026-10]
RATE = {2027: 85}                                     # oki_rate in 1e-4 (0.0085), 0.0071 after
FIXED = (1004867550565343, 10 ** 15)                  # etf_month_factor
QS = ((1, 10), (1, 2), (9, 10))


def half_even(n, d):
    q, r = divmod(n, d)
    return q + (2 * r > d or 2 * r == d and q % 2)


def month_after(y, m, n=1):
    k = y * 12 + m - 1 + n
    return k // 12, k % 12 + 1


MONTHS = [month_after(2026, 11, i) for i in range(361)]


# -- the days R7 fixes -----------------------------------------------------------------------------------------------

@functools.lru_cache(None)
def table():
    """({day: konto's change without a draw}, {month: the next pay's day}, {year: the day OKI's tax is paid}, konto on
    FIRST - 1, in grosz)."""
    change, pay, tax = {}, {}, {}
    for line in open(DAYS):
        kind, key, *rest = line.split()
        if kind == 'start':
            opening = int(key)
        elif kind == 'pay':
            pay[tuple(map(int, key.split('-')))] = D.fromisoformat(rest[0])
        elif kind == 'tax':
            tax[D.fromisoformat(rest[0])] = int(key)
        elif kind == 'days':
            y, m = map(int, key.split('-'))
            d = max(D(y, m, 1), FIRST)
            for i, x in enumerate(rest):
                change[d + datetime.timedelta(i)] = int(x)
    return change, pay, tax, opening


def write_days(path):
    """p84_days.tsv from the engine's deterministic answers: konto a day, the rule, the next pay, OKI's tax and day."""
    got = {}
    for line in open(path):
        m = re.match(r'(\w+) \(\w = ([\d-]+)\): (.*)$', line)
        if m and not m[3].startswith('?'):
            got.setdefault(m[1], {})[m[2]] = m[3]
    grosz = lambda s: int(s.replace('\u00a0', '').replace('\u202f', '').replace(' ', '').replace('PLN', '').replace('.', ''))  # noqa: E731,E501
    konto = {D.fromisoformat(k): grosz(v) for k, v in got['d_konto'].items()}
    taken = {}
    for k, v in got['m_ike'].items():
        taken[D.fromisoformat(k + '-15')] = grosz(v) + grosz(got['m_rest'][k])
    paid = {D.fromisoformat(v): y for y, v in got['y_day'].items() if int(y) < 2056}
    for d, y in paid.items():
        taken[d] = taken.get(d, 0) + grosz(got['y_tax'][y])
    start = 1168567                                   # the anchor of 2026-10-16, 11 685.67
    lines, before, d = ['start %d' % start], start, FIRST
    lines += ['pay %s %s' % kv for kv in sorted(got['m_next'].items())]
    lines += ['tax %s %s' % (y, d_) for d_, y in sorted(paid.items())]
    month = {}
    while d <= LAST:
        month.setdefault(d.isoformat()[:7], []).append(str(konto[d] - before + taken.get(d, 0)))
        before, d = konto[d], d + datetime.timedelta(1)
    lines += ['days %s %s' % (k, ' '.join(v)) for k, v in sorted(month.items())]
    with open(DAYS, 'w') as f:
        f.write('\n'.join(lines) + '\n')


# -- the draws -------------------------------------------------------------------------------------------------------

def uniform_of(address, seed, path):
    k = int.from_bytes(hashlib.sha256(('%s|%d|%d' % (address, seed, path)).encode()).digest()[:8], 'big')
    return F(2 * k + 1, 2 ** 65)


def lognormal(mu, sigma, per, u):
    """The quantile in steps of 1 / per. The float is good to about 1e-14 of the value; near a tie the exact
    comparison of m6/digits.py decides."""
    x = math.exp(float(mu) + float(sigma) * NORM.inv_cdf(float(u))) * per
    n = math.floor(x + 0.5)
    if abs(x - n) > 0.5 - 1e-4:                       # m6's second method decides: cdf of the tie against u, proven
        n = math.floor(x)
        v = {'m': F(mu), 's': F(sigma), 'q': u}
        n += DIGITS.below(FAMILY, v, (n + F(1, 2)) / per, u)
    return n


def root12(y):
    """(y / 1e6)^(1/12) in 1e-12, correctly rounded: decided in whole numbers."""
    t = y * 10 ** 138
    m = round((y / 1e6) ** (1 / 12) * 1e12)
    while (2 * m - 1) ** 12 > t * 2 ** 12:
        m -= 1
    while (2 * m + 1) ** 12 < t * 2 ** 12:
        m += 1
    return m


class Path:
    def __init__(self, seed, path):
        self.at, self.seen = (seed, path), {}

    def bill(self, y, m):
        a = 'bill[%d-%02d]' % (y, m)
        u = uniform_of(a, *self.at)
        self.seen[a] = lognormal(6, 1, 100, u), 100, u
        return self.seen[a][0]

    def factor(self, y):
        a = 'year_factor[%d]' % y
        u = uniform_of(a, *self.at)
        self.seen[a] = lognormal(F('0.047'), F('0.15'), 10 ** 6, u), 10 ** 6, u
        return root12(self.seen[a][0]), ONE


class Fixed:
    """R7 as the prototype has it: the fixed factor, no bill."""
    seen = {}

    def bill(self, y, m):
        return 0

    def factor(self, y):
        return FIXED


# -- R7's rule of the 15th, its units, OKI's tax --------------------------------------------------------------------

@functools.lru_cache(None)
def window(y, m):
    """(konto's change from the 16th of the month before to the 15th, the days of OKI's tax in it; the lowest running
    change from the 15th to the day before the next pay, for a window without a tax day; its days)."""
    change, pay, tax, _ = table()
    d = D(*month_after(y, m, -1), 16) if (y, m) != MONTHS[0] else FIRST
    total, taxes = 0, []
    while d <= D(y, m, 15):
        total += change[d]
        if d in tax:
            taxes.append(tax[d])
        d += datetime.timedelta(1)
    low, run, days = 0, 0, []
    while d < pay[y, m] and d <= LAST:
        run += change[d]
        low = min(low, run)
        days.append((change[d], tax.get(d)))
        d += datetime.timedelta(1)
    return total, taxes, low, days if any(t for _, t in days) else None


def tax_of(unit_days, days, year):
    """round(avg * rate, 1 zl, half-up) in grosz: `unit_days` the year's days' price times units, summed."""
    n, d = 2 * unit_days * RATE.get(year, 71), 10 ** 24 * days * 10 ** 4
    return (n + d) // (2 * d) * 100


def walk(luck, until, watch=None, today=False):
    """(net worth, konto) in grosz at the end of day `until`; `watch` collects each month's rule and each year's tax.
    `today`: a projection reads a balance of a day before its start as its start's, which ENGINE §4.3 step 1 forbids and
    both engines do (t-chunks/news-d1291627.md): so the rule of May sees OKI's tax on the units of May."""
    change, pay, tax, konto = table()
    price, held, oki, oki_days, taxes, ike_in, price_days, seen = PRICE, UNITS, 0, 0, {}, SEEN_2026, 0, {}
    factor, year = luck.factor(2026), 2026
    for y, m in MONTHS:
        if D(y, m, 1) > until:
            break
        if y != year:
            days = (D(y, 1, 1) - D(year, 1, 1)).days
            if year >= 2027:                          # round(avg * rate, 1 zl, half-up)
                taxes[year], seen[year] = tax_of(oki_days, days, year), (price_days, days)
                if watch is not None:
                    watch['tax', year] = taxes[year]
            factor, year, oki_days, ike_in, price_days = luck.factor(y), y, 0, 0, 0
        price = half_even(price * factor[0], factor[1])
        price_days += price * (D(*month_after(y, m), 1) - D(y, m, 1)).days
        month = (D(*month_after(y, m), 1) - D(y, m, 1)).days
        if until < D(y, m, 15):
            bill = luck.bill(y, m) if until >= D(y, m, 12) else 0
            d = D(*month_after(y, m, -1), 16)
            while d <= until:
                konto += change[d] - (taxes[tax[d]] if d in tax else 0)
                d += datetime.timedelta(1)
            konto -= bill
            break
        total, due, low, days = window(y, m)
        konto += total - sum(taxes[t] for t in due) - luck.bill(y, m)
        if days is not None:
            low = run = 0
            for x, t in days:
                run += x - (0 if not t else tax_of(oki * seen[t][0], seen[t][1], t) if today else taxes[t])
                low = min(low, run)
        surplus = max(0, konto + low - FLOOR)
        to_ike = min(surplus, max(0, IKE_LIMIT - ike_in))
        rest = surplus - to_ike
        ike_in += to_ike
        konto -= surplus
        if watch is not None:
            watch['rule', y, m] = surplus, to_ike, rest
        held += half_even(to_ike * 10 ** 22, price)
        more = half_even(rest * 10 ** 22, price)
        if y < 2027:
            held += more
        else:
            oki_days += price * (oki * 14 + (oki + more) * (month - 14))
            oki += more
        d = D(y, m, 16)
        if until < D(*month_after(y, m), 1):
            while d <= until:
                konto += change[d] - (taxes[tax[d]] if d in tax else 0)
                d += datetime.timedelta(1)
            break
    n, d = 2 * price * (held + oki), 10 ** 22
    return konto + (n + d) // (2 * d), konto


# -- the lines -------------------------------------------------------------------------------------------------------

def grouped(x, places=None):
    """A decimal as Tally prints it: a space between thousands, no trailing zeros unless `places` are asked for."""
    s = format(x, 'f') if isinstance(x, decimal.Decimal) else str(x)
    whole, _, part = s.partition('.')
    part = part.rstrip('0') if places is None else part.ljust(places, '0')
    sign, whole = ('-', whole[1:]) if whole.startswith('-') else ('', whole)
    return sign + re.sub(r'(?<=\d)(?=(\d{3})+$)', ' ', whole) + ('.' + part if part else '')


def money(g, places=2):
    return grouped(decimal.Decimal(g) / 100, places) + ' PLN'


def error(x):
    return grouped(x.quantize(decimal.Decimal('0.000001')))


def mean_line(values, unit=100):
    n = len(values)
    s2 = F(n * sum(v * v for v in values) - sum(values) ** 2, n * (n - 1) * n)
    return grouped(decimal.Decimal(sum(values)) / (n * unit)) + ' PLN', \
        (decimal.Decimal(s2.numerator) / s2.denominator).sqrt() / unit


def edges(n, m):
    """I(i / n) of Beta(m, n - m + 1) for i = 0..n: at least m of n uniforms at or below i / n."""
    out = [decimal.Decimal(0)]
    for i in range(1, n):
        x = decimal.Decimal(i) / n
        ratio, t = x / (1 - x), math.comb(n, m) * x ** m * (1 - x) ** (n - m)
        total = t
        for k in range(m, n):
            t = t * ratio * (n - k) / (k + 1)
            total += t
        out.append(total)
    return out + [decimal.Decimal(1)]


def quantile_line(values, q):
    n, xs = len(values), sorted(values)
    m = -(-q[0] * n // q[1])
    e = edges(n, m)
    c1 = sum((e[i + 1] - e[i]) * xs[i] for i in range(n))
    c2 = sum((e[i + 1] - e[i]) * xs[i] ** 2 for i in range(n))
    return money(xs[m - 1]), (c2 - c1 * c1).sqrt() / 100


def p84(until, goal, n, today, seed=7):
    """The first line of `p84` as the text says it prints. The horizon is the last bill's day."""
    got = [walk(Path(seed, p), until, None, today) for p in range(1, n + 1)]
    worth, konto = [w for w, _ in got], [k for _, k in got]
    out = [mean_line(worth)] + [quantile_line(worth, q) for q in QS]
    k = sum(w >= goal for w in worth)
    s = F(k, n)
    out.append(('%d of %d, %s' % (k, n, grouped(decimal.Decimal(k) / n)),
                (decimal.Decimal((s * (1 - s) / n).numerator) / (s * (1 - s) / n).denominator).sqrt()))
    out.append(mean_line(konto))
    last = month_after(until.year, until.month, 0 if until.day >= 12 else -1)
    return ['p84: (%s)' % ', '.join('%s (standard error %s; %d paths; horizon %d-%02d-12)' % ((v, error(e), n) + last)
                                    for v, e in out)]


def p86(until, seed, path, today):
    luck = Path(seed, path)
    worth, konto = walk(luck, until, None, today)
    return ['p86: (%s, %s)' % (money(worth), money(konto))] + [
        '  sample: %s = %s (u = %s)' % (a, grouped(decimal.Decimal(v) / per), drawn(u)) for a, (v, per, u) in luck.seen.items()]


def drawn(u):
    """u whole and to 15 digits, as a sample prints it."""
    whole = decimal.Decimal('0.' + str(u.numerator * 5 ** 65).rjust(65, '0'))      # u is odd over 2^65
    return '%s (%s)' % (format(whole, 'f').rstrip('0'), format(decimal.Context(prec=15).create_decimal(whole), 'f').rstrip('0'))


def lines():
    out = []
    for name, until, goal, n, path in (('p84', D(2056, 10, 17), 800000000, 1000, 7),
                                       ('p84_2028', D(2028, 6, 6), 36000000, 2, 2)):
        for today in (False, True):
            how = ', with a projection that reads a past balance as its start\'s (both engines at d1291627)' if today else ''
            out.append('== %s p84%s' % (name, how))
            out += p84(until, goal, n, today)
            out.append('== %s p86%s' % (name, how))
            out += p86(until, 7, path, today)[:1 if today else None]
    return '\n'.join(out) + '\n'


def judge(name, out, today):
    """Each line of p84.expected for `name` stands in the output, and every `sample:` line of the output is one of them."""
    parts = re.split(r'^== ', open(EXPECTED).read(), flags=re.M)[1:]
    asked, missing, want = set(re.findall(r'^(p8[46]): ', out, re.M)), 0, set()
    for part in parts:
        head, *body = part.rstrip('\n').split('\n')
        if head.split(',')[0].split()[0] != name or head.split(',')[0].split()[1] not in asked:
            continue
        if (', with' in head) == today:
            want |= set(body)
        elif not today:
            continue
        else:
            want |= set(body[1:])                     # the samples are the same either way
    for line in sorted(want):
        if line not in out.split('\n'):
            missing += 1
            print('not printed: %s' % line[:300])
    more = [l for l in out.split('\n') if l.startswith('  sample: ') and l not in want]
    print('p84: %d lines asked for, %d not printed, %d samples too many' % (len(want), missing, len(more)))
    return 1 if missing or more or not want else 0


def fixed_run(path=None):
    """The run without a draw against the engine's deterministic answers, month by month: its differences. The engine
    those answers came from reads a past balance wrong in a projection, so this run does too (`today`)."""
    watch = {}
    worth, konto = walk(Fixed(), D(2056, 10, 17), watch, True)
    bad = [] if (worth, konto) == (994408223, 2261379) else ['net worth %s, konto %s' % (money(worth), money(konto))]
    for line in open(path) if path else ():
        m = re.match(r'(m_ike|m_rest|y_tax) \(\w = ([\d-]+)\): ([^?]*) PLN$', line.replace('\u202f', '').replace('\u00a0', ''))
        if not m:
            continue
        key = tuple(map(int, m[2].split('-')))
        want = int(m[3].replace(' ', '').replace('.', ''))
        have = watch.get(('tax',) + key) if m[1] == 'y_tax' else watch.get(('rule',) + key, (None,) * 3)[1 + (m[1] == 'm_rest')]
        if have is not None and have != want:
            bad.append('%s %s: %s, the engine %s' % (m[1], m[2], have, want))
    return bad


def main(argv):
    decimal.getcontext().prec = 60
    if len(argv) == 2 and argv[0] == '--days':
        write_days(argv[1])
        table.cache_clear()
        bad = fixed_run(argv[1])
        print('\n'.join(bad[:20] + ['%d differ from the deterministic run' % len(bad)]))
        return 1 if bad else 0
    if len(argv) in (3, 4) and argv[0] == '--judge' and argv[3:] in ([], ['--today']):
        return judge(argv[1], open(argv[2]).read(), bool(argv[3:]))
    if argv not in ([], ['--check']):
        sys.exit('p84.py takes nothing, --check, --judge NAME FILE [--today] or --days FILE')
    bad = fixed_run()
    text = lines()
    if argv:
        if open(EXPECTED).read() != text:
            bad.append('p84.expected is not what p84.py gives')
    else:
        with open(EXPECTED, 'w') as f:
            f.write(text)
        print(text, end='')
    print('\n'.join(bad + ['p84: %d wrong' % len(bad)]))
    return 1 if bad else 0


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
