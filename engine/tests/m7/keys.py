"""The six cases of m7/cases/ held to their keys (issue #289; MILESTONE-M7.md). Standard library only.

The cases are B16, B17, B18 (what-ifs of a household), C01, C02 (chance) and D01 (a rented van), 38 questions in 59
asks, written by a blind writer from the spec alone for tally 2.3.2. Each key in keys/ is a short Python program of
exact fractions, written before the texts and without them (`<case>.md`, for D01 `.txt`, is what it prints). They are
kept as they came: a key is never changed to agree.

Every answer in m7/vectors.refcore has three witnesses that share no code: refcore's bytes, the key's own fraction
(FIGURES names the expression in the key's program), and twins.py's model run over courses.py's enumeration, which
also witnesses the number of courses the line prints.

- An exact answer equals the key's fraction, digit for digit; its rounded twin beside it is the fraction rounded
  half-up to the step the ask states.
- An estimate (C02's questions 3 and 4) is judged by the exact chance p of the key: `n of N` is refused as wrong if a
  binomial(N, p) lies at least that far out with less than 1 in 100 000. Its fraction and its standard error follow
  from n and N to the last digit.
- The same two questions asked exactly are refused RUN-COURSES: the twin shows 2^36 courses.

    python3 -I -B engine/tests/m7/keys.py --check       -> exit 1 if an answer differs from its key or its twin, or a
                                                           key no longer prints its page (about half a minute)
    python3 -I -B engine/tests/m7/keys.py --self-test   -> plants a wrong last digit in every stored figure and one
                                                           course too many in every stored count: each must be caught
"""
import contextlib
import decimal
import io
import os
import re
import sys
from fractions import Fraction as F

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import courses as C  # noqa: E402
import twins as T  # noqa: E402

KEYS = os.path.join(HERE, 'keys')
STORED = os.path.join(HERE, 'vectors.refcore')
CHANCE, CENT = F(1, 10 ** 6), F(1, 100)
RARE = decimal.Decimal(1) / 10 ** 5

# ask -> (the key's expression, or one for each printed line; the step of the rounded figure the ask prints, or None;
# whether the exact figure is printed too)
FIGURES = {
    'B16/q1_2032': ('W(a)', CHANCE, True),
    'B16/q1_2033': ('W(b)', CHANCE, True),
    'B16/q2_2032': ('E_(a)', CENT, True),
    'B16/q2_2033': ('E_(b)', CENT, True),
    'B16/q3': ('NEG(b)', CHANCE, True),
    'B16/q4': ('sum(p for k, p in b.items() if k[2] >= 12000)', CHANCE, True),
    'B16/q5_below': ('NEG(c)', CHANCE, True),
    'B16/q5_mean': ('E_(c)', CENT, True),
    'B16/q6_below': ('NEG(e)', CHANCE, True),
    'B16/q6_mean': ('E_(e)', CENT, True),
    'B16/q7': ('NEG(f)', CHANCE, True),
    'B17/q1_chance': ('P(lambda x: x[2][0][3] == hi)', None, True),
    'B17/q1_price': ('hi', None, True),
    'B17/q2': (['e1', 'e2'], CENT, True),
    'B17/q3_2032': ('P(lambda x: x[2][2] is not None and x[2][2] < 4)', CHANCE, True),
    'B17/q3_2033': ('P(lambda x: x[2][2] is not None)', CHANCE, True),
    'B17/q4': ('P(lambda x: tot(x) > 5500)', CHANCE, True),
    'B17/q5': ('t', None, True),
    'B17/q6_higher': ('P(lambda x: tot(x) > x[3])', None, True),
    'B17/q6_higher_rounded': ('P(lambda x: tot(x) > x[3])', CHANCE, False),
    'B17/q6_lower': ('P(lambda x: tot(x) < x[3])', None, True),
    'B17/q6_lower_rounded': ('P(lambda x: tot(x) < x[3])', CHANCE, False),
    'B17/q6_mean': ('eb', CENT, True),
    'B17/q7': ('sum(x[0] * tot(x) for x in s) / w', CENT, True),
    'B18/q1': ('-loan(40200, r)', None, True),
    'B18/q2': (['X(C, lambda c: c[2])', 'X(C, lambda c: c[3])'], CENT, True),
    'B18/q3': ('P(C, lambda c: c[3] > c[2])', CHANCE, True),
    'B18/q4': ('P(C, lambda c: c[2] - c[3] > 5000)', CHANCE, True),
    'B18/q5': ('P(C, lambda c: c[1] is not None and c[3] > c[2]) / e', CHANCE, True),
    'B18/q6_better': ('P(G, lambda c: c[3] > c[2])', CHANCE, True),
    'B18/q6_gap': ('X(G, lambda c: c[3] - c[2])', CENT, True),
    'B18/q7_better': ('P(H, lambda c: c[3] > c[2])', CHANCE, True),
    'B18/q7_gap': ('X(H, lambda c: c[3] - c[2])', CENT, True),
    'C01/q1_current': ('sum(a[0] * a[2][0] for a in A)', CENT, False),
    'C01/q1_reserve': ('sum(a[0] * a[2][1] for a in A)', CENT, False),
    'C01/q2': ('P(lambda a: a[2][2])', None, True),
    'C01/q3': ('P(lambda a: any(a[2][3]))', None, True),
    'C01/q4_below': ('P(lambda a: any(a[3][3]))', None, True),
    'C01/q4_higher': ('P(lambda a: a[3][1] > a[2][1])', None, True),
    'C01/q5_below': ('sum(p for p, g in B if any(g[3][3:]))', None, True),
    'C01/q5_reserve': ('sum(p * g[1] for p, g in B)', CENT, False),
    'C02/q1': ('36 * Q * 340', None, True),
    'C02/q2': ('run(260, False, 12)[0]', None, True),
    'C02/q5_below': ('run(j, h, 12)[0]', None, True),
    'C02/q5_jar': ('j', None, True),
    'D01/q1': ('mean(lambda h: till(h)[-1])', None, True),
    'D01/q2': ("mean(lambda h: 'b' in h)", None, True),
    'D01/q3': ('mean(lambda h: min(till(h)) < 0)', None, True),
    'D01/q4': ('q', None, True),
    'D01/q5_gain': ('mean(lambda h: till(h, True)[-1] - till(h)[-1])', None, True),
    'D01/q5_higher': ('mean(lambda h: till(h, True)[-1] > till(h)[-1])', None, True),
    'D01/q6': ("mean(lambda h: till(h)[-1], [(p, h) for p, h in C if h[:2] == ('o', 'o')])", None, True),
    'D01/q7_below': ("mean(lambda h: min(till(h)) < 0, [(p, h) for p, h in C if h[0] == 'b'])", None, True),
    'D01/q7_mean': ("mean(lambda h: till(h)[-1], [(p, h) for p, h in C if h[0] == 'b'])", None, True),
    'D01/q7_mean_supposed': ("mean(lambda h: till(h)[-1], [(p, h) for p, h in C if h[0] == 'b'])", None, True),
}
ESTIMATES = {'C02/q3_estimate': 'a', 'C02/q4_estimate': 'b'}
REFUSED = {'C02/q3': 'RUN-COURSES', 'C02/q4': 'RUN-COURSES'}
NO_TWIN = {'C02/q1'}  # a sum of 36 closed forms, which prints no count
ALONE = {'D01/q4'}  # `-quantile(-e, q)`: a query inside a larger expression gives its value alone (L §5.16)
SAME_TWIN = {'B17/q6_higher_rounded': 'B17/q6_higher', 'B17/q6_lower_rounded': 'B17/q6_lower'}


def key_of(case):
    """The key's program run: its names, and what it printed."""
    with open(os.path.join(KEYS, case + '.py'), encoding='utf-8') as f:
        code = compile(f.read(), case + '.py', 'exec')
    names, said = {'__name__': case}, io.StringIO()
    sys.path.insert(0, KEYS)
    try:
        with contextlib.redirect_stdout(said):
            exec(code, names)
    finally:
        sys.path.remove(KEYS)
    return names, said.getvalue()


def stored():
    """{ask id: refcore's output} of the group `cases-…` in m7/vectors.refcore."""
    with open(STORED, 'rb') as f:
        b = f.read()
    fields, i = [], 0
    while i < len(b):
        j = b.index(b':', i)
        n = int(b[i:j])
        fields.append(b[j + 1:j + 1 + n])
        i = j + 2 + n
    out = {}
    for k in range(0, len(fields), 6):
        if fields[k + 1].startswith(b'cases-'):
            out[fields[k].decode()[len('cases/'):]] = fields[k + 5].decode('utf-8')
    return out


def results(ask, out):
    """The ask's own result lines, the listings under them left out."""
    name = ask.split('/')[1]
    return [line for line in out.split('\n') if re.match(r'%s(?: \([^)]*\))?: ' % re.escape(name), line)]


def tail(n, of, p):
    """How likely a binomial(of, p) lies at least as far from its mean as n, on n's side, to 50 digits."""
    with decimal.localcontext() as c:
        c.prec = 50
        p = decimal.Decimal(p.numerator) / decimal.Decimal(p.denominator)
        term, total, low = (1 - p) ** of, decimal.Decimal(0), n <= of * p
        for k in range(of + 1):
            if (k <= n) if low else (k >= n):
                total += term
            term = term * (of - k) / (k + 1) * p / (1 - p)
        return total


def root(x, step):
    """√x rounded half-even to `step`, x a fraction."""
    with decimal.localcontext() as c:
        c.prec = 50
        r = (decimal.Decimal(x.numerator) / decimal.Decimal(x.denominator)).sqrt()
        return F(r.quantize(decimal.Decimal(step)))


def judge(ask, out, key, twin):
    """What is wrong with the stored output of `ask`, as a list of sentences. `key` is the key's names, `twin` what
    courses.py gives."""
    lines = [C.printed(line) for line in results(ask, out)]
    if ask in REFUSED:
        good = len(lines) == 1 and lines[0]['refused'] == REFUSED[ask] and twin == REFUSED[ask]
        return [] if good else ['not refused %s by both' % REFUSED[ask]]
    if ask in ESTIMATES:
        return estimate(lines, eval(ESTIMATES[ask], key))
    figure, step, exact = FIGURES[ask]
    figures = figure if isinstance(figure, list) else [figure]
    if len(lines) != len(figures):
        return ['%d result lines, not %d' % (len(lines), len(figures))]
    twins = twin if isinstance(twin, list) else [twin]
    bad = []
    for line, expr, t in zip(lines, figures, twins * len(lines) if len(twins) == 1 else twins):
        true = F(eval(expr, key))
        want = ([true] if exact else []) + ([C.half_up(true, step)] if step else [])
        if line['values'] != want:
            bad.append('prints %s, the key gives %s' % (line['values'], want))
        if t is not None:
            value, kept, count, _ = t
            if value != true:
                bad.append('the twin gives %s, the key %s' % (value, true))
            if ask in ALONE:
                if line['courses'] is not None or line['horizon'] is not None:
                    bad.append('prints more than its value')
            elif exact and (line['kept'], line['courses']) != (kept, count):
                bad.append('prints %s of %s courses, the twin has %d of %d' % (line['kept'], line['courses'], kept, count))
    return bad


def estimate(lines, p):
    if len(lines) != 1 or lines[0]['of'] is None:
        return ['no estimate printed']
    line = lines[0]
    n, of = line['of']
    bad = []
    if line['paths'] != of or line['values'] != [F(n, of)]:
        bad.append('%s of %s, %s and %s paths don\'t agree' % (n, of, line['values'], line['paths']))
    if F(line['se'] or 0) != root(F(n, of) * (1 - F(n, of)) / of, '0.000001'):
        bad.append('the standard error %s doesn\'t follow from %d of %d' % (line['se'], n, of))
    if tail(n, of, F(p)) < RARE:
        bad.append('%d of %d is too far from the key\'s chance %.6f' % (n, of, float(p)))
    return bad


def twin_of(ask):
    ask = SAME_TWIN.get(ask, ask)
    if ask in NO_TWIN or ask in ESTIMATES:
        return None
    try:
        return T.ASKS[ask]()
    except C.TooMany:
        return 'RUN-COURSES'


def everything():
    outs = stored()
    names = set(FIGURES) | set(ESTIMATES) | set(REFUSED)
    if set(outs) != names:
        sys.exit('m7/keys.py: the stored asks and the table differ: %s' % ' '.join(sorted(set(outs) ^ names)))
    keys, bad = {}, []
    for case in sorted({a.split('/')[0] for a in names}):
        keys[case], said = key_of(case)
        page = os.path.join(KEYS, case + ('.txt' if case == 'D01' else '.md'))
        with open(page, encoding='utf-8') as f:
            if f.read() != said:
                bad.append('%s: the key no longer prints its page' % case)
    return outs, keys, {a: twin_of(a) for a in sorted(names)}, bad


def plants(ask, out):
    """The stored output with one fault each: (what, the changed output)."""
    line = results(ask, out)[0]

    def swap(new):
        return out.replace(line, new, 1)
    if ask in REFUSED:
        yield 'another refusal', swap(line.replace('RUN-COURSES', 'RUN-EMPTY'))
        return
    head = line.index(': ') + 2
    m = re.compile(r'\d+ of \d+, ' if ask in ESTIMATES else r'(?=-?\d)').search(line, head)
    fig = re.compile(C.NUMBER).search(line, m.end())
    at = fig.start() + len(fig.group(0).rstrip()) - 1
    yield 'a wrong last digit', swap(line[:at] + str((int(line[at]) + 1) % 10) + line[at + 1:])
    count = re.search(r'(\d+) courses', line)
    if count:
        yield 'one course too many', swap(line[:count.start(1)] + str(int(count.group(1)) + 1) + line[count.end(1):])


def main(argv):
    if argv not in (['--check'], ['--self-test']):
        sys.exit('m7/keys.py takes --check or --self-test, not %r' % ' '.join(argv))
    outs, keys, twins, bad = everything()
    for ask in sorted(outs):
        bad += ['%s: %s' % (ask, b) for b in judge(ask, outs[ask], keys[ask.split('/')[0]], twins[ask])]
    for b in bad:
        print('WRONG ' + b)
    counts = sum(1 for a in outs for line in results(a, outs[a]) if C.printed(line)['courses'])
    print('m7/keys.py: %d asks held to their keys, %d counts of courses to the twins, %d wrong' % (
        len(outs), counts, len(bad)))
    if argv == ['--check'] or bad:
        return 1 if bad else 0
    tried, missed = {}, []
    for ask in sorted(outs):
        for what, planted in plants(ask, outs[ask]):
            tried[what] = tried.get(what, 0) + 1
            if planted == outs[ask] or not judge(ask, planted, keys[ask.split('/')[0]], twins[ask]):
                missed.append('%s: %s' % (ask, what))
    for m in missed:
        print('NOT CAUGHT ' + m)
    print('m7/keys.py --self-test: %s; %d not caught' % (', '.join('%d with %s' % (n, w) for w, n in tried.items()),
                                                        len(missed)))
    return 1 if missed else 0


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
