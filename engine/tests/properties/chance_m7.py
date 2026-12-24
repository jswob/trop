"""M7's laws on a path (T, issue #289; PROPERTIES.md § M7, laws 1, 5, 7 and 8): the generator, the second methods and
the check on refcore. Standard library only; no code of refcore's or of the engine's.

    draws      a sample is its distribution's quantile at the address's u, correctly rounded (L §5.16): u from hashlib, the
               quantile proven by m6/second.py's enclosures or in whole numbers. Nine distributions, 55 inputs each, ten
               of them a u searched for beside the edge between two values.
    estimate   an answer over 2 000 paths lies where its exact answer over courses says it may: 180 of law 6's asks
               (m7.corpus), each with a seed of its own, fixed here. A share, a quantile and what `where` kept by the
               binomial's own tail, a mean by its exact variance and a normal tail; each fails below 1 in 100 000, and all
               together, a chi-square, below 1 in 10 000. A failing seed is a finding, never a reason for another seed.
    common     the same path draws the same u at the same address in every world: the model, a scenario, `as if`, and
               both options of an axis. Each world's outcome is its own distribution's quantile at that u.
    foresight  a decision on a path never sees a draw before its day: it counts an open one at its mean, also when a pin
               fixes the outcome, and a draw that changes after its day changes nothing in it.

    python3 -I -B engine/tests/properties/chance_m7.py              -> writes m7_chance.corpus and m7_chance.refcore
    python3 -I -B engine/tests/properties/chance_m7.py --check      -> exit 1 if either isn't what the seeds and refcore
                                                                       give, or a line breaks a law
    python3 -I -B engine/tests/properties/chance_m7.py --fill GLOB  -> only the cases that match, into the cache
    python3 -I -B engine/tests/properties/chance_m7.py --self-test  -> no refcore: the stored lines against planted faults
"""
import bisect
import datetime as dt
import fnmatch
import functools
import hashlib
import importlib.util
import math
import os
import random
import re
import statistics
import sys
from fractions import Fraction as F

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.dirname(HERE))
import m7.courses as C  # noqa: E402
import properties.gen_m7 as G  # noqa: E402
import properties.laws_m7 as L  # noqa: E402
R = L.R
spec = importlib.util.spec_from_file_location('digits', os.path.join(HERE, '..', 'm6', 'digits.py'))
DIGITS = importlib.util.module_from_spec(spec)
spec.loader.exec_module(DIGITS)
S = DIGITS.S
QUANTILE = {f.name[9:]: f for f in DIGITS.families() if f.name.startswith('quantile_')}

CORPUS, REFCORE = os.path.join(HERE, 'm7_chance.corpus'), os.path.join(HERE, 'm7_chance.refcore')
SEED = 20261223
PATHS = 2000
RARE, RARE_ALL = 1e-5, 1e-4
NORM = statistics.NormalDist()
ENOUGH = 3                                            # texts, or asks of `estimate`, that must catch each fault


# -- u, and the quantile of each distribution ---------------------------------------------------------------------------

def uniform_of(address, seed, path):
    k = int.from_bytes(hashlib.sha256(('%s|%d|%d' % (address, seed, path)).encode()).digest()[:8], 'big')
    return F(2 * k + 1, 2 ** 65)


def rounded(x, step):
    n = x / step
    if (2 * n).denominator == 1 and n.denominator != 1:
        raise AssertionError('a tie, which no u gives')
    return math.floor(n + F(1, 2)) * step


def least(at_most, guess, u):
    """The least k with P(X <= k) >= u; `at_most(k, W)` encloses the chance, and a wider W decides."""
    def reaches(k):
        if k < 0:
            return False
        for W in DIGITS.ladder(F(1, 2)):
            e = at_most(k, W)
            if S.lower(e, W) >= u:
                return True
            if S.upper(e, W) < u:
                return False
        raise DIGITS.Undecided
    k = max(0, guess)
    while reaches(k):
        k -= 1
    while not reaches(k):
        k += 1
    return F(k)


def binomial_mass(n, p, k):
    return math.comb(n, k) * p ** k * (1 - p) ** (n - k)


def negbin_mass(mean, size, k):
    p = F(size) / (size + mean)
    return math.comb(k + size - 1, k) * p ** size * (1 - p) ** k


def counted(mass):
    """The quantile of a count with exact chances: whole numbers alone."""
    def at(u):
        k, below = 0, mass(0)
        while below < u:
            k += 1
            below += mass(k)
        return F(k)
    return at


def quantile(d, u):
    """The sample of the distribution `d` = (name, parameters, step) at u; a `discrete`'s is a key."""
    name, a, step = d
    if name in QUANTILE:
        keys = {'normal': 'ms', 'lognormal': 'ms', 'exponential': 'c', 'gamma': 'ac'}[name]
        return DIGITS.quantile_cell(QUANTILE[name], dict(zip(keys, a), q=u), step)[0]
    if name == 'uniform':
        return rounded(a[0] + (a[1] - a[0]) * u, step)
    if name == 'poisson':
        guess = round(float(a[0]) + math.sqrt(a[0]) * NORM.inv_cdf(min(max(float(u), 1e-12), 1 - 1e-12)))
        return least(lambda k, W: S.poisson_cdf(k, a[0], W), guess, u)
    if name == 'binomial':
        return counted(lambda k: binomial_mass(a[0], a[1], k))(u)
    if name == 'negbin':
        return counted(lambda k: negbin_mass(a[0], a[1], k))(u)
    total, below = sum(a), F(0)
    for i, w in enumerate(a):
        below += F(w) / total
        if w and u <= below:
            return FACES[i]
    raise AssertionError('u past the last key')


FACES = ['a', 'b', 'c', 'd']


def say(x):
    return DIGITS.num(x) if isinstance(x, F) else str(x)


def written(d, name):
    """The rows of the draw `name`: (its value, the rows of its weights)."""
    kind, a, step = d
    if kind == 'discrete':
        return 'discrete(w_%s[f] for f in faces)' % name, ['  w_%s[%s] = %s' % (name, f, say(w)) for f, w in zip(FACES, a)]
    return '%s(%s)%s' % (kind, ', '.join(say(x) for x in a), '' if step is None else ' to ' + say(step)), []


def head(name, asks_source='generated by engine/tests/properties/chance_m7.py'):
    return ['model %s' % name, '  tally 2', '  on 2030-06-30', '  start 2030-01-01', '  end 2030-12-31', '',
            'source card "%s"' % asks_source, '']


# -- law 8: draws ----------------------------------------------------------------------------------------------------

def dec(r, lo, hi, places):
    return F(r.randint(math.ceil(lo * 10 ** places), math.floor(hi * 10 ** places)), 10 ** places)


STEPS = [F(1, 100), F(1, 1000), F(1, 10 ** 6), F(1, 10 ** 9), F(1, 10 ** 12), F(1, 20), F(1, 4), F(1)]
KINDS = ('normal', 'lognormal', 'exponential', 'gamma', 'uniform', 'poisson', 'binomial', 'negbin', 'discrete')


def some(r, kind, edge):
    """A random distribution of the kind; for an edge input one whose values are few enough to have edges at hand."""
    if kind == 'normal':
        s = dec(r, F(1, 10), 100, 3) if edge else dec(r, F(1, 1000), 100, 3)
        return kind, (dec(r, -1000, 1000, 3), s), (F(1, 10) if s > 3 else F(1, 100)) if edge else r.choice(STEPS)
    if kind == 'lognormal':
        return kind, (dec(r, -2, 3, 2), dec(r, F(1, 5), F(3, 2), 2)), F(1, 100) if edge else r.choice(STEPS[:5])
    if kind == 'exponential':
        return kind, (dec(r, F(1, 50), 4, 3),), F(1, 100) if edge else r.choice(STEPS[:6])
    if kind == 'gamma':
        return kind, (dec(r, F(1, 4), 12, 2), dec(r, F(1, 10), 20, 2)), F(1, 10) if edge else r.choice(STEPS[:6])
    if kind == 'uniform':
        a = dec(r, -100, 100, 2)
        return kind, (a, a + dec(r, F(1, 10), 200, 2)), F(1, 100) if edge else r.choice(STEPS)
    if kind == 'poisson':
        return kind, (dec(r, F(1, 10), 60, 3),), None
    if kind == 'binomial':
        return kind, (r.randint(1, 60), dec(r, F(1, 1000), F(999, 1000), 3)), None
    if kind == 'negbin':
        return kind, (dec(r, F(1, 10), 30, 2), r.randint(1, 9)), None
    while True:
        w = tuple(F(r.choice([0, 1, 2, 3, 7, 10])) if r.random() < 0.6 else dec(r, 0, 5, 3) for _ in FACES)
        if sum(w) and max(w) != sum(w):
            return kind, w, None


def edges(d):
    """The places on the line of u where one value ends and the next starts, as floats: to search with, never to judge."""
    kind, a, step = d
    if kind in ('poisson', 'binomial', 'negbin', 'discrete'):
        if kind == 'poisson':
            mass = lambda k: math.exp(k * math.log(a[0]) - float(a[0]) - math.lgamma(k + 1))  # noqa: E731
        elif kind == 'binomial':
            mass = lambda k: float(binomial_mass(a[0], a[1], k)) if k <= a[0] else 0.0  # noqa: E731
        elif kind == 'negbin':
            mass = lambda k: float(negbin_mass(a[0], a[1], k))  # noqa: E731
        else:
            mass = lambda k: float(a[k] / sum(a)) if k < len(a) else 0.0  # noqa: E731
        out, below = [], 0.0
        for k in range(400):
            below += mass(k)
            if below > 1 - 1e-9:
                break
            out.append(below)
        return out
    if kind == 'uniform':
        lo, n = math.ceil(a[0] / step), int((a[1] - a[0]) / step)
        return [float(((lo + i + F(1, 2)) * step - a[0]) / (a[1] - a[0])) for i in range(max(0, n - 1))]
    if kind == 'gamma':
        at = lambda x: float(S.upper(S.P(a[0], x / a[1], 80), 80))  # noqa: E731
        mid = a[0] * a[1]
        return [at((math.floor(mid / step) + i + F(1, 2)) * step) for i in range(-3, 4) if mid / step + i > 1]
    n0 = NormalPlace(kind, a)
    out, x = [], n0.start(step)
    for i in range(400):
        out.append(n0.at(float((x + i + F(1, 2)) * step)))
    return sorted(e for e in out if 0.0 < e < 1.0)


class NormalPlace:
    """The cdf in floats of a normal, a lognormal or an exponential, and the first cell of a stretch of 400 to search."""

    def __init__(self, kind, a):
        self.kind, self.a = kind, [float(x) for x in a]

    def at(self, x):
        if self.kind == 'exponential':
            return 1 - math.exp(-self.a[0] * x)
        return NORM.cdf(((math.log(x) if self.kind == 'lognormal' else x) - self.a[0]) / self.a[1])

    def start(self, step):
        middle = {'normal': self.a[0], 'lognormal': 0.0, 'exponential': 0.0}[self.kind]
        return max(0, math.floor(middle / float(step)) - 200) if self.kind != 'normal' else math.floor(middle / float(step)) - 200


def beside(r, name, d):
    """(seed, path): of 4 000 tried, the one whose u lies nearest an edge of d."""
    marks, best, seed = edges(d), None, r.randint(1, 10 ** 6)
    for i in range(4000):
        s, p = seed + i // 100, 1 + i % 100
        u = float(uniform_of(name, s, p))
        k = bisect.bisect(marks, u)
        gap = min(abs(u - e) for e in marks[max(0, k - 1):k + 1])
        if best is None or gap < best[0]:
            best = gap, s, p
    return best[1:]


def draws():
    for kind in KINDS:
        r = random.Random('%d/draws/%s' % (SEED, kind))
        facts, asks = {}, []
        for q in range(9):
            names = ['x%02d' % (5 * q + i) for i in range(5)]
            facts.update((n, some(r, kind, False)) for n in names)
            asks.append((names, r.randint(0, 10 ** 9), r.randint(1, 1000)))
        for i in range(10):
            n = 'e%02d' % i
            facts[n] = some(r, kind, True)
            asks.append(([n],) + beside(r, n, facts[n]))
        t = head('draws_%s' % kind) + ['index faces = [%s]' % ', '.join(FACES), ''] * (kind == 'discrete')
        rows = []
        for n, d in facts.items():
            t.append('input %s: dist' % n)
            value, weights = written(d, n)
            t += ['input w_%s[f in faces]: num' % n] if weights else []
            rows += ['  %s = %s' % (n, value)] + weights
        t += ['', 'version v', '  cite card', '  governs always', '  known 2030-01-01'] + rows + ['']
        t += ['ask q%d: %s paths %d seed %d path %d' % (i + 1, ', '.join(names), max(1000, p), s, p)
              for i, (names, s, p) in enumerate(asks)]
        yield 'draws', 'draws-%s' % kind, [('m.tally', '\n'.join(t) + '\n')], (facts, asks)


SAMPLE = re.compile(r'^  sample: (.+?) = (.+?) \(u = ([\d.]+)', re.M)


def blocks(out):
    """{an ask's name, or `name [option]`: (its first line's text, {address: (value, u)})}."""
    got = {}
    for b in re.split(r'^(?=\w+(?: \[[^\]]*\])?: )', out, flags=re.M):
        m = re.match(r'(\w+(?: \[[^\]]*\])?): (.*)$', b, re.M)
        if m:
            got[m[1]] = m[2], {a: (value_of(v), F(u)) for a, v, u in SAMPLE.findall(b)}
    return got


def value_of(s):
    s = s.replace('\u202f', '').replace('\u00a0', '').replace(' PLN', '').replace(' ', '')
    return F(s) if re.fullmatch(r'-?\d+(\.\d+)?', s) else s


def shown(line):
    """[(value, its bound, 0 where it is exact)] of a first line."""
    out = []
    for x in line.strip('()').split(', '):
        near = re.match(r'\u2248 (.+) \u00b1 (.+)$', x)
        out.append((value_of(near[1]), value_of(near[2])) if near else (value_of(x), 0))
    return out


def bounded(value, d):
    """A sample as an ask prints it: half its step is its bound, to two digits, upwards (L §7.3)."""
    return value, 0 if d[2] is None else DIGITS.two_up(d[2] / 2)


def judge_draws(told, out, faulty=None):
    facts, asks = told
    got, bad = blocks(out), []
    uni, quant = (faulty or {}).get('uniform_of', uniform_of), (faulty or {}).get('quantile', quantile)
    for i, (names, s, p) in enumerate(asks):
        first, seen = got.get('q%d' % (i + 1), ('nothing', {}))
        want = {n: (known(quant, facts[n], uni(n, s, p)), uni(n, s, p)) for n in names}
        if seen != want:
            for n in names:
                if seen.get(n) != want[n]:
                    bad.append(('q%d' % (i + 1), '%s: printed %s, by the second method %s' % (n, seen.get(n), want[n][0])))
        if shown(first) != [bounded(want[n][0], facts[n]) for n in names] and seen == want:
            bad.append(('q%d' % (i + 1), 'its line %s is not its samples' % first))
    return bad


@functools.lru_cache(maxsize=None)
def known(quant, d, u):
    return quant(d, u)


def other_bytes(address, seed, path):
    k = int.from_bytes(hashlib.sha256(('%s|%d|%d' % (address, seed, path)).encode()).digest()[:8], 'little')
    return F(2 * k + 1, 2 ** 65)


def path_first(address, seed, path):
    return uniform_of(address, path, seed)


def twice_rounded(d, u):
    """A sample worked out to three digits below its step, then rounded again; a count's from a chance to 1e-4."""
    if d[2] is None:
        return quantile(d, F(round(u * 10 ** 4), 10 ** 4) if 0 < round(u * 10 ** 4) < 10 ** 4 else u)
    x = quantile((d[0], d[1], d[2] / 1000), u) / d[2]
    return math.floor(x + F(1, 2)) * d[2]


# -- law 7: an estimate against the courses ----------------------------------------------------------------------------

@functools.lru_cache(maxsize=None)
def law6():
    return G.texts()


def estimate():
    n = 0
    for case, t, got in law6():
        keep = [a for a, g in zip(t.asks, got) if g[0] == 'value' and case not in L.held()][:3]
        keep = keep[:180 - n]
        for a in keep:                                # one ask a record: 2 000 paths take refcore seconds each
            lines = []
            for line in t.tally().split('\n'):
                m = re.match(r'ask (\w+): ', line)
                if m is None:
                    lines.append(line)
                elif m[1] == a['name']:
                    lines.append('%s paths %d seed %d' % (line, PATHS, 7000 + n))
            n += 1
            yield 'estimate', '%s-%s' % (case.replace('courses', 'estimate'), a['name']), [('m.tally', '\n'.join(lines))], (t, [a])


def spread(t, a):
    """([(chance, value)] of the courses `where` keeps, over the chance it keeps; that chance; the kind; the level)."""
    held = {}

    def capture(kind, value, where=None, q=None, cap=C.CAP):
        L.T.query = old                               # a query inside this one is worked out as ever
        held.update(kind=kind, q=q, runs=C.every(lambda k: None if where is not None and not where(k) else (value(k),), cap))
        return F(0), 1, 1, None
    old, L.T.query = L.T.query, capture
    try:
        t.answer(a)
    finally:
        L.T.query = old
    kept = {}
    for chance, got, _ in held['runs']:
        if got is not None:
            kept[got[0]] = kept.get(got[0], F(0)) + chance
    all_ = sum(kept.values())
    return {v: c / all_ for v, c in kept.items()}, all_, held['kind'], held['q']


def below(n, p, k):
    """P(at most k of n) of a binomial, in floats good to about 1e-12."""
    if k < 0:
        return 0.0
    if k >= n or p <= 0:
        return 1.0
    if p >= 1:
        return 0.0
    lp, lq, top = math.log(p), math.log1p(-p), math.lgamma(n + 1)
    return min(1.0, math.fsum(math.exp(top - math.lgamma(i + 1) - math.lgamma(n - i + 1) + i * lp + (n - i) * lq)
                              for i in range(k + 1)))


def rare(n, p, k):
    """How rare `k of n` is, both ways: 1 where it is as likely as anything."""
    p = float(p)
    return min(1.0, 2 * min(below(n, p, k), 1 - below(n, p, k - 1)))


ESTIMATE = re.compile(r'\(standard error (?:[\d. \u00a0\u202f]+|none); (?:(\d+) of )?(\d+) paths; horizon')


def judge_estimate(told, out, faulty=None, scores=None):
    t, asks = told
    bad = []
    for a in asks:
        lines = [x for x in out.split('\n') if x.startswith(a['name'] + ': ')]
        tag = ESTIMATE.search(lines[0]) if len(lines) == 1 else None
        if tag is None:
            bad.append((a['name'], 'no estimate: %s' % lines[:1]))
            continue
        paths, kept = int(tag[2]), int(tag[1] or tag[2])
        with L.instead((faulty or {}).get('patches', [])):
            chances, share_kept, kind, q = spread(t, a)
        value = C.printed(lines[0])['values'][0]
        tests = [('kept', rare(PATHS, share_kept, kept), None)] if share_kept != 1 else []
        if paths != PATHS or share_kept == 1 and kept != PATHS:
            tests.append(('kept', 0.0, None))
        if kind == 'share':
            s = chances.get(True, F(0))
            k = int(value * kept)
            z = None if s in (0, 1) else float(k - kept * s) / math.sqrt(kept * s * (1 - s))
            tests.append(('share', rare(kept, s, k), z))
        elif kind == 'mean':
            m = sum(v * c for v, c in chances.items())
            var = sum((v - m) ** 2 * c for v, c in chances.items())
            if not var:
                tests.append(('mean', 1.0 if value == m else 0.0, None))
            else:
                z = float(value - m) / math.sqrt(var / kept)
                tests.append(('mean', 2 * NORM.cdf(-abs(z)), z))
        else:
            m = -(-F(q) * kept // 1)                  # the m-th smallest of the kept paths
            at_or_below = float(sum(c for v, c in chances.items() if v <= value))
            under = float(sum(c for v, c in chances.items() if v < value))
            low, high = 1 - below(kept, at_or_below, m - 1), below(kept, under, m - 1)
            tests.append(('quantile', 0.0 if value not in chances else min(1.0, 2 * low, 2 * high), None))
        for what, p, z in tests:
            if p < RARE:
                bad.append((a['name'], '%s: %s, whose chance is %.1e' % (what, lines[0][:80], p)))
            if scores is not None and z is not None:
                scores.append(z)
    return bad


def pooled(scores):
    """The chance of a sum of squares as far out as this one, either way (Wilson and Hilferty's cube root)."""
    n, x = len(scores), sum(z * z for z in scores)
    z = ((x / n) ** (1 / 3) - (1 - 2 / (9 * n))) / math.sqrt(2 / (9 * n))
    return n, x, 2 * NORM.cdf(-abs(z))


def heavier(self, at, dist, day=None):
    """A path that draws with weights of its own: each a tenth nearer to even."""
    w = [F(x) for _, x in dist]
    mid = sum(w) / len(w)
    return DRAW(self, at, tuple((v, x + (mid - x) / 10 if x else x) for (v, _), x in zip(dist, w)), day)


DRAW = C.Luck.draw


# -- law 1: the same draws in every world ----------------------------------------------------------------------------------

def common():
    for i in range(24):
        r = random.Random('%d/common/%d' % (SEED, i))
        n, p, q = r.randint(1, 4), dec(r, F(5, 100), F(1, 2), 2), dec(r, F(1, 2), F(95, 100), 2)
        w, w2 = [tuple(F(r.randint(1, 9)) for _ in FACES[:3]) for _ in range(2)]
        lev = [('normal', (dec(r, -20, 20, 1), dec(r, 1, 9, 1)), F(1, 100)) for _ in range(2)]
        months = r.sample(['2030-01', '2030-02', '2030-03', '2030-04'], 2)
        months.sort()
        seed, first = r.randint(0, 10 ** 6), r.randint(1, 95)
        name = 'common%02d' % i
        t = head(name) + ['axis rd', '  dry "one reading"', '  wet "the other"', 'index ms = month 2030-01..2030-04',
                          'index faces = [a, b, c]', '', 'input rain[m in ms]: dist', 'input lot: dist', 'input level: dist',
                          'input w_lot[f in faces]: num', 'input num_of: int', 'input p_dry: num', 'input p_wet: num', '',
                          'def ax[m in ms]: dist', '  rule dry = binomial(num_of, p_dry) when rd == dry',
                          '  rule wet = binomial(num_of, p_wet) when rd == wet', '', 'version v', '  cite card', '  governs always',
                          '  known 2030-01-01', '  rain[*] = binomial(%d, %s)' % (n, say(p)), '  lot = discrete(w_lot[f] for f in faces)']
        t += ['  w_lot[%s] = %s' % (f, say(x)) for f, x in zip(FACES, w)]
        t += ['  level = %s' % written(lev[0], '')[0], '  num_of = %d' % n, '  p_dry = %s' % say(p), '  p_wet = %s' % say(q), '']
        plain = ['rain[%s]' % m for m in months] + ['lot', 'level']
        tail = lambda k: ' law cut paths %d seed %d path %d' % (100, seed, k)  # noqa: E731
        asks = {}
        base = {'rain[%s]' % m: ('binomial', (n, p), None) for m in months}
        base.update(lot=('discrete', w, None), level=lev[0])
        there = {'rain[%s]' % m: ('binomial', (n, q), None) for m in months}
        there.update(lot=('discrete', w2, None), level=lev[1])
        for k in range(first, first + 5):
            asks['b%d' % k] = ', '.join(plain) + tail(k), {'': base}, k
            asks['s%d' % k] = ', '.join(plain) + ' in other' + tail(k), {'': there}, k
            asks['a%d' % k] = ', '.join('(%s as if {scenario other})' % x for x in plain) + tail(k), {'': there}, k
            ax = lambda z: {'ax[%s]' % m: ('binomial', (n, z), None) for m in months}  # noqa: E731
            asks['x%d' % k] = ', '.join('ax[%s]' % m for m in months) + tail(k), {' [rd = dry]': ax(p), ' [rd = wet]': ax(q)}, k
        t += ['ask %s: %s' % (a, x[0]) for a, x in asks.items()]
        sc = ['scenario other over %s' % name, '  tally 2', '  from 2030-01-01', '', 'version sv', '  cite card',
              '  governs 2030-01-01..', '  known 2030-01-01', '  replace rain[*] = binomial(%d, %s)' % (n, say(q))]
        sc += ['  replace w_lot[%s] = %s' % (f, say(x)) for f, x in zip(FACES, w2)] + ['  replace level = %s' % written(lev[1], '')[0]]
        yield 'common', 'common-%02d' % i, [('m.tally', '\n'.join(t) + '\n'), ('other.tally', '\n'.join(sc) + '\n')], (seed, asks)


def judge_common(told, out, faulty=None):
    seed, asks = told
    got, bad = blocks(out), []
    uni = (faulty or {}).get('uniform_of', uniform_of)
    for a, (_, worlds, path) in asks.items():
        ends = [[known(quantile, d, uni(x, seed, path)) for x, d in facts.items()] for facts in worlds.values()]
        if len(ends) == 2 and ends[0] == ends[1] and not (faulty or {}).get('world'):
            worlds = {' [rd = *]': next(iter(worlds.values()))}     # both options give the line, so it prints once
        for option, facts in worlds.items():
            first, seen = got.get(a + option, ('nothing', {}))
            address = (lambda x: a[0] + option + x) if (faulty or {}).get('world') else (lambda x: x)
            want = {}
            for x, d in facts.items():
                u = uni(address(x), seed, path)
                want[x] = known(quantile, d, u), u
            if seen != want:
                bad.append((a + option, 'samples %s, by the hash %s' % (
                    {x: v for x, v in seen.items() if want.get(x) != v} or 'missing', {x: v[0] for x, v in want.items() if seen.get(x) != v})))
            elif shown(first) != [bounded(want[x][0], d) for x, d in facts.items()]:
                bad.append((a + option, 'its line %s is not its samples' % first))
    return bad


# -- law 5: a decision doesn't look ahead -------------------------------------------------------------------------------

MONTHS = ['2030-%02d' % m for m in range(1, 5)]


def foresight():
    for i in range(24):
        r = random.Random('%d/foresight/%d' % (SEED, i))
        dom = r.randint(6, 12)
        x = {'opening': F(r.randint(0, 300)), 'pay': F(r.randint(200, 500)), 'bill': F(r.randint(50, 200)), 'keep': F(r.randint(0, 150)),
             'n': r.randint(1, 3), 'p': dec(r, F(1, 10), F(9, 10), 2), 'dom': dom, 'sdom': r.choice([dom - 1, dom - 1, 2, dom + 1, dom + 9]),
             'seed': r.randint(0, 10 ** 6), 'path': r.randint(1, 50)}
        d = ('binomial', (x['n'], x['p']), None)
        drawn = {m: quantile(d, uniform_of('hit[%s]' % m, x['seed'], x['path'])) for m in MONTHS}
        pins = [{}]
        for m in (MONTHS[2], MONTHS[0]):              # after the first two decisions; before all but the first
            pins.append({m: F(r.choice([k for k in range(x['n'] + 1) if k != drawn[m]]))})
        name = 'foresight%02d' % i
        t = head(name) + ['unit PLN: currency minor 0.01', 'index ms = month 2030-01..2030-04', 'place konto: accounts PLN lives 2030-01-01..',
                          'place sav: accounts PLN lives 2030-01-01..', 'place world: outside lives 1900-01-01..', '',
                          'input hit[m in ms]: dist', 'input pay: money PLN', 'input bill: money PLN', 'input keep: money PLN',
                          'input dom: int', 'input sdom: int', '',
                          'def least[m in ms]: num PLN = min(bal(konto, d) from day_of(m, sdom) random at mean for d in day_of(m, sdom) .. '
                          'end_of(m) - 1 day step 1 day)', '',
                          'move earn[m in ms]: transfers', '  on start_of(m)', '  leg cash from world to konto amount pay',
                          'move cost[m in ms]: transfers', '  on day_of(m, dom)',
                          '  leg cash from konto to world amount round(bill * hit[m], minor(PLN), half-up)',
                          'move put_by[m in ms]: transfers', '  on day_of(m, sdom)', '  reads konto',
                          '  leg cash from konto to sav amount max(0 PLN, round(least[m], minor(PLN), half-up) - keep)', '',
                          'version v', '  cite card', '  governs always', '  known 2030-01-01',
                          '  opening[konto] = %s PLN at 2030-01-01 start' % say(x['opening']), '  opening[sav] = 0 PLN at 2030-01-01 start',
                          '  hit[*] = binomial(%d, %s)' % (x['n'], say(x['p'])), '  pay = %s PLN' % say(x['pay']),
                          '  bill = %s PLN' % say(x['bill']), '  keep = %s PLN' % say(x['keep']), '  dom = %d' % dom, '  sdom = %d' % x['sdom'], '']
        what = ', '.join('put_by[%s].cash.amount' % m for m in MONTHS) + ', bal(konto, 2030-04-30)'
        for k, pin in enumerate(pins):
            t.append('ask %s: %s%s paths 50 seed %d path %d' % (
                ('plain', 'after', 'before')[k], what, ''.join(' with sample hit[%s] = %s' % (m, say(v)) for m, v in pin.items()), x['seed'], x['path']))
        yield 'foresight', 'foresight-%02d' % i, [('m.tally', '\n'.join(t) + '\n')], (x, drawn, pins)


def decided(x, hits, sees=False):
    """[what each month's decision puts by, ..., konto at the end]: it knows the bills booked by its day, and counts an open
    one at its mean, or with the fault `sees` at its own draw."""
    konto, out = x['opening'], []
    for m in MONTHS:
        konto += x['pay']
        cost = x['bill'] * hits[m]
        open_ = x['sdom'] < x['dom']
        if not open_:
            konto -= cost
        ahead = (cost if sees else C.half_up(x['bill'] * x['n'] * x['p'], F(1, 100))) if open_ else F(0)
        put = max(F(0), min(konto, konto - ahead) - x['keep'])
        konto -= put
        if open_:
            konto -= cost
        out.append(put)
    return out + [konto]


def judge_foresight(told, out, faulty=None):
    x, drawn, pins = told
    got, bad, seen = blocks(out), [], {}
    for name, pin in zip(('plain', 'after', 'before'), pins):
        first = got.get(name, ('nothing', {}))[0]
        seen[name] = [value_of(v) for v in first.strip('()').split(', ')]
        want = decided(x, {**drawn, **pin}, (faulty or {}).get('sees') and ((faulty or {}).get('sees') != 'pin' or bool(pin)))
        if seen[name] != want:
            bad.append((name, 'printed %s, by hand %s' % (first, ', '.join(map(say, want)))))
    if seen['plain'][:2] != seen['after'][:2]:
        bad.append(('after', 'a pin of March moved a decision of January or February'))
    return bad


# -- the store, the check, the self-test ----------------------------------------------------------------------------------

LAWS = {'draws': (draws, judge_draws), 'estimate': (estimate, judge_estimate), 'common': (common, judge_common),
        'foresight': (foresight, judge_foresight)}
FAULTS = [
    ('the hash\'s eight bytes read from the wrong end', 'draws', {'uniform_of': other_bytes}),
    ('the seed and the path change places in the address', 'draws', {'uniform_of': path_first}),
    ('a sample worked out to too few digits, then rounded', 'draws', {'quantile': twice_rounded}),
    ('a path draws with other weights than a course', 'estimate', {'patches': [(C.Luck, 'draw', heavier)]}),
    ('two addresses of one distribution share a draw', 'estimate', {'patches': [(C.Luck, 'draw', L.by_distribution)]}),
    ('the world\'s name enters the address', 'common', {'world': True}),
    ('a decision reads the draw of the day after it', 'foresight', {'sees': True}),
    ('a decision knows a pinned outcome before it shows', 'foresight', {'sees': 'pin'}),
]


def made():
    return [x for make, _ in LAWS.values() for x in make()]


def corpus(texts):
    return b''.join(G.G.record(law, case, 'text', files) for law, case, files, _ in texts)


def refcore_run(case, files, rc_hash):
    d = L.OUT + 'm7/%s/' % case
    os.makedirs(R.ROOT + d, exist_ok=True)
    for name, text in files:
        with open(R.ROOT + d + name, 'w', encoding='utf-8') as f:
            f.write(text)
    c = {'id': 'P:%s' % case, 'layer': 'unit', 'cwd': d, 'files': ' '.join(d + n for n, _ in files), 'asks': '', 'options': '',
         'baseline': '', 'block': '', 'note': '', 'baseline_s': ''}
    e = R.run_one(c, 'pypy', R.BUDGET, False, rc_hash, R.T + 'cache')
    if e['over'] or e['rc'] is None or e['rc'] < 0 or 'Traceback' in e['out']:
        sys.exit('%s: refcore must answer every record: over the budget, killed or crashed (%s)' % (case, e['out'][-200:]))
    return e


def self_test(texts, outs):
    missed = 0
    for words, law, faulty in FAULTS:
        caught = 0
        for law_, case, _, told in texts:
            if law_ == law:
                bad = LAWS[law][1](told, outs[case], faulty)
                caught += len(bad) if law == 'estimate' else bool(bad)
        if law == 'estimate' and caught < ENOUGH:
            scores = []
            for law_, case, _, told in texts:
                if law_ == law:
                    judge_estimate(told, outs[case], faulty, scores)
            caught = ENOUGH if pooled(scores)[2] < RARE_ALL else caught
        print('%s %-58s %s' % ('ok  ' if caught >= ENOUGH else 'MISS', words, caught))
        missed += caught < ENOUGH
    return missed


def main(argv):
    if argv not in ([], ['--check'], ['--self-test']) and not (argv[:1] == ['--fill'] and len(argv) == 2):
        sys.exit('chance_m7.py takes --check, --fill GLOB or --self-test, not %r' % ' '.join(argv))
    texts = made()
    b = corpus(texts)
    if argv == ['--self-test']:
        with open(REFCORE, 'rb') as f:
            fields = L.G.G.fields(f.read()) if hasattr(L.G.G, 'fields') else netstrings(f.read())
        missed = self_test(texts, {fields[k]: fields[k + 3] for k in range(0, len(fields), 4)})
        print('m7 chance --self-test: %d faults, %d not caught' % (len(FAULTS), missed))
        return 1 if missed else 0
    if argv == ['--check'] and (not os.path.exists(CORPUS) or open(CORPUS, 'rb').read() != b):
        sys.exit('m7_chance.corpus is not what chance_m7.py\'s seeds give: run chance_m7.py')
    R.need_watchdog()
    rc_hash, parts, failed, scores, count = R.refcore_hash(), [], 0, [], {}
    for law, case, files, told in texts:
        if argv[:1] == ['--fill'] and not fnmatch.fnmatchcase(case, argv[1]):
            continue
        e = refcore_run(case, files, rc_hash)
        parts.append(b''.join(G.G.ns(x) for x in (case, 'text', str(e['rc']), e['out'])))
        bad = judge_estimate(told, e['out'], None, scores) if law == 'estimate' else LAWS[law][1](told, e['out'])
        count[law] = count.get(law, 0) + 1
        failed += bool(bad)
        if bad or argv[:1] == ['--fill']:
            print('%s %s %.1f s%s' % ('FAIL' if bad else 'ok  ', case, e['seconds'], ''.join('\n       %s %s' % d for d in bad[:6])), flush=True)
    if len(scores) > 100:
        n, x, p = pooled(scores)
        print('estimate: %d scores together, chi-square %.1f, chance %.3f' % (n, x, p))
        failed += p < RARE_ALL
    print('m7 chance: %s; %d break a law' % (', '.join('%d %s' % (n, k) for k, n in count.items()), failed))
    if argv[:1] == ['--fill']:
        return 1 if failed else 0
    if argv == ['--check']:
        if not os.path.exists(REFCORE) or open(REFCORE, 'rb').read() != b''.join(parts):
            print('m7_chance.refcore is not refcore\'s runs of m7_chance.corpus: run properties/chance_m7.py')
            return 1
    else:
        for path, data in ((CORPUS, b), (REFCORE, b''.join(parts))):
            with open(path, 'wb') as f:
                f.write(data)
    return 1 if failed else 0


def netstrings(b):
    out, i = [], 0
    while i < len(b):
        j = b.index(b':', i)
        n = int(b[i:j])
        out.append(b[j + 1:j + 1 + n].decode('utf-8'))
        i = j + 2 + n
    return out


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
