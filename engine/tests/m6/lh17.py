"""I:M:LH-17's whole output with the text's bounds (issue #267, pick P6; #268 item 1). Standard library only.

LH-17 asks for ruin probabilities, `cdf(gamma(alpha, beta), x) to 1e-9`, whose alpha and beta rest on `ln(2) to 1e-30`
under the reading `lam_round = exact`. L §7.3 gives such a line the hull of the exact values over those intervals, then
its own half step; refcore prints the half step alone. So each of those lines prints a wider bound, and a line refcore
merges over `lam_round` (`= *`) splits in two where the other reading's lam is a plain number.

This script works every ask of the text again, on second.py's functions and exact fractions, from the text's own rows:

1. with refcore's rule (an argument's interval dropped) it must give every figure and every bound of refcore's stored
   output (vectors.refcore), the merged lines included;
2. with the text's rule it writes the same output with the text's bounds, each merged line whose readings now print
   apart written once per reading, in the axis's order, with its `reading:` line.

spec.tsv holds the second (`spec/I:M:LH-17`, group `spec-checks`), which milestone/m6_fixes.rs holds the engine to.

    python3 -I -B engine/tests/m6/lh17.py --check   -> exit 1 if a figure isn't proven or spec.tsv's answer isn't this
                                                       one (the same with no option)
    python3 -I -B engine/tests/m6/lh17.py --print   -> the output with the text's bounds
"""
import functools
import importlib.util
import os
import re
import sys
from fractions import Fraction as F

HERE = os.path.dirname(os.path.abspath(__file__))
TESTS = os.path.dirname(HERE)
TEXT = os.path.join(TESTS, 'integration', 'models', 'LH-17.tally')
VID = 'I:M:LH-17'
W = 200                                              # second.py's scale: ends 2^-200 apart, near enough
NO_FIGURE = ('base_exact', 'base_gap', 'exact_40k', 'exact_50k', 'exact_90k')  # holes
AXES = {'gamma_form': ('scale_beta', 'rate_beta'), 'lam_round': ('exact', 'four_dp')}


def module(name):
    spec = importlib.util.spec_from_file_location(name, os.path.join(HERE, name + '.py'))
    m = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(m)
    return m


S, D, SPEC = module('second'), module('digits'), module('spec')


def rows():
    """The text's rows and givens: {(name, key or None): value}."""
    out = {}
    for line in open(TEXT, encoding='utf-8'):
        m = re.match(r'  (?:given )?(\w+)(?:\[(\w+)\])? = (-?[\d.]+) "', line)
        if m:
            assert (m.group(1), m.group(2)) not in out, line
            out[m.group(1), m.group(2)] = F(m.group(3))
    return out


ROW = rows()


def r(name, key=None):
    return x(ROW[name, key])


# -- a value with its interval, (value, low, high): each operation in its own order (L §7.3)
def x(v):
    return F(v), F(v), F(v)


def add(a, b):
    return a[0] + b[0], a[1] + b[1], a[2] + b[2]


def sub(a, b):
    return a[0] - b[0], a[1] - b[2], a[2] - b[1]


def mul(a, b):
    ends = [p * q for p in a[1:] for q in b[1:]]
    return a[0] * b[0], min(ends), max(ends)


def div(a, b):
    assert b[1] > 0 or b[2] < 0
    return mul(a, (1 / b[0], 1 / b[2], 1 / b[1]))


def powi(a, n):
    out = x(1)
    for _ in range(n):
        out = mul(out, a)
    return out


def exact(*args):
    return all(a[1] == a[2] for a in args)


def cell(ends, u):
    """The multiple of u nearest the true value, which lies between `ends` at 2^-W."""
    lo, hi = (((F(e, 1 << W) / u) + F(1, 2)).__floor__() for e in ends)
    assert lo == hi, 'not decided at 2^-%d' % W
    return lo * u


def rounded(at, low, high, u, plain):
    """`f to u`: f's enclosure at the arguments' values and at the two corners of their intervals. `plain`: the
    arguments are exact, or their intervals are dropped (refcore's rule)."""
    v = cell(at, u)
    if plain:
        return v, v - u / 2, v + u / 2
    return v, F(low[0], 1 << W) - u / 2, F(high[1], 1 << W) + u / 2


@functools.lru_cache(maxsize=None)
def gamma_cdf(shape, scale, at):
    return S.P(shape, at / scale, W)


def cdf_gamma(shape, scale, at, u, text):
    """It falls as the shape or the scale grows; `at` is exact."""
    assert exact(at)
    plain = exact(shape, scale) or not text
    corner = [None, None] if plain else [gamma_cdf(shape[2], scale[2], at[0]), gamma_cdf(shape[1], scale[1], at[0])]
    return rounded(gamma_cdf(shape[0], scale[0], at[0]), corner[0], corner[1], u, plain)


def cdf_normal(mean, sd, at, u):
    assert exact(mean, sd, at)
    return rounded(S.Phi((at[0] - mean[0]) / sd[0], W), None, None, u, True)


def ln(a, u):
    assert exact(a)
    return rounded(S.ln(a[0], W), None, None, u, True)


def exp(a, u):
    assert exact(a)
    return rounded(S.exp(a[0], W), None, None, u, True)


# -- LH-17's defs, one world: gamma_form g, lam_round m, `text` the text's rule for an interval argument
class World:
    def __init__(self, g, m, text):
        self.g, self.m, self.text = g, m, text

    def med_rem(self, l):
        return r('med_rem', l) if ('med_rem', l) in ROW else sub(r('med_death', l), r('age_at', l))

    def lam(self, l):
        if ('lam', l) in ROW:
            return r('lam', l)
        v = div(ln(r('lam_2'), F(1, 10 ** 30)), self.med_rem(l))
        if self.m == 'exact':
            return v
        u = ROW['lam_0_0001', None]
        lo, hi = (((e / u) + F(1, 2)).__floor__() * u for e in v[1:])
        assert lo == hi, 'round: not decided'
        return x(lo)

    def alpha(self, p, l):
        top = add(mul(r('alpha_2'), r('mu', p)), mul(r('alpha_4'), self.lam(l)))
        return sub(div(top, add(powi(r('sigma', p), 2), self.lam(l))), x(1))

    def beta(self, p, l):
        return div(add(powi(r('sigma', p), 2), self.lam(l)), r('beta_2'))

    def avg_spend(self, p, l):
        return add(sub(r('mu', p), powi(r('sigma', p), 2)), self.lam(l))

    def inv_w(self, s):
        return div(r('spend_amt', s), r('wealth', s))

    def ruin_at(self, p, l, at):
        b = self.beta(p, l)
        return cdf_gamma(self.alpha(p, l), b if self.g == 'scale_beta' else div(x(1), b), at, F(1, 10 ** 9), self.text)

    def ruin(self, p, l, s):
        return self.ruin_at(p, l, self.inv_w(s))

    def eventual(self, p, s):
        two, var = r('eventual_2'), powi(r('sigma', p), 2)
        scale = div(var, two) if self.g == 'scale_beta' else div(two, var)
        return cdf_gamma(sub(div(mul(two, r('mu', p)), var), x(1)), scale, self.inv_w(s), F(1, 10 ** 9), self.text)

    def solved(self, p, l, lvl):
        """The multiple of 0.01 in [0, 20] nearest the root, a tie going up (L §5.18); None: no sign change."""
        u, target = F(1, 100), ROW['ruin_lvl', lvl]

        def f(i):
            return self.ruin_at(p, l, x(i * u / 100))[0] - target
        a, b = 0, 2000
        fa, fb = f(a), f(b)
        if fa == 0 or fb == 0:
            return x((a if fa == 0 else b) * u)
        if (fa > 0) == (fb > 0):
            return None
        while b - a > 1:
            mid = a + (b - a) // 2
            fm = f(mid)
            if fm == 0:
                return x(mid * u)
            if (fm > 0) == (fa > 0):
                a, fa = mid, fm
            else:
                b, fb = mid, fm
        return x((a if abs(fa) < abs(fb) else b) * u)


def geo(p, two):
    return sub(r('mu', p), div(powi(r('sigma', p), 2), r(two)))


def least(vs, pick):
    return tuple(pick(v[i] for v in vs) for i in range(3))


def answer(ask, key, w):
    """The figures of one ask's line in world w, each (value, low, high); None for no sign change."""
    one = x(1)
    ruins = {'bal_40k': ('balanced', 'a65', 'b40k'), 'bal_60k': ('balanced', 'a65', 'b60k'),
             'bal_70_60k': ('balanced', 'a70', 'b60k'), 'base_erg': ('eq', 'a65', 'b60k'),
             'endow_high': ('eq', 'endow', 'k10'), 'endow_low': ('eq', 'endow', 'k2'), 'erg_40k': ('eq', 'a65', 'b40k'),
             'erg_50k': ('eq', 'a65', 'b50k'), 'erg_90k': ('eq', 'a65', 'b90k'), 'hi_4': ('hi', 'endow', 'k4'),
             'hi_5': ('hi', 'endow', 'k5'), 'hi_6': ('hi', 'endow', 'k6'), 'mass_ruin': ('eq', 'a50', 'w20'),
             'ruin_ex': ('eq', 'a50', 'w20')}
    if ask in ruins:
        return [w.ruin(*ruins[ask])]
    m = re.fullmatch(r't([23])_(a\d\d|endow)', ask)
    if m:
        return [w.ruin('eq' if m.group(1) == '2' else 'balanced', m.group(2), key)]
    m = re.fullmatch(r't5([ab])_(p\d00)', ask)
    if m:
        return [w.solved(m.group(2), 'endow', 'r10' if m.group(1) == 'a' else 'r05')]
    m = re.fullmatch(r'extra_(\d0)', ask)
    if m:
        return [sub(w.avg_spend('eq', 'm' + m.group(1)), w.avg_spend('eq', 'endow'))]
    if ask == 'endow_range':
        all_ = [w.ruin(p, 'endow', s) for p in ('eq', 'balanced') for s in ('k4', 'k5', 'k6')]
        return [least(all_, min), least(all_, max)]
    if ask in ('neg_ret_10', 'neg_ret_7'):
        p = 'mu10' if ask == 'neg_ret_10' else 'eq'
        return [cdf_normal(geo(p, ask + '_2'), r('sigma', p), x(0), F(1, 10 ** 9))]
    det_r, u12 = r('det_r'), F(1, 10 ** 12)
    plain = {
        'avg_sust': lambda: w.avg_spend('eq', 'endow'),
        'e_life': lambda: div(one, r('bb_lam')),
        'lam_50': lambda: w.lam('a50'),
        'lam_65': lambda: w.lam('a65'),
        'mass_sust': lambda: sub(one, w.ruin('eq', 'a50', 'w20')),
        'med_life': lambda: div(ln(r('med_life_2'), F(1, 10 ** 30)), r('bb_lam')),
        'perp': lambda: div(one, det_r),
        'pv_25': lambda: div(sub(one, div(one, powi(add(one, det_r), int(ROW['det_t', None])))), det_r),
        'rg_mean': lambda: div(one, mul(r('rg_beta'), sub(r('rg_alpha'), one))),
        'runout_years': lambda: div(ln(div(one, sub(one, mul(r('det_w'), det_r))), u12), ln(add(one, det_r), u12)),
        'spv_mean': lambda: div(one, w.avg_spend('eq', 'a65')),
        'ss_10': lambda: w.solved('balanced', 'a65', 'r10'),
        'ss_5': lambda: w.solved('balanced', 'a65', 'r05'),
        'surv_25': lambda: exp(mul(x(-1), mul(r('bb_lam'), r('bb_s1'))), F(1, 10 ** 9)),
        'surv_40': lambda: exp(mul(x(-1), mul(r('bb_lam'), r('bb_s2'))), F(1, 10 ** 9)),
        't2_endow_diff': lambda: sub(w.eventual('eq', key), w.ruin('eq', 'endow', key)),
        't2_endow_exact': lambda: w.eventual('eq', key),
        't2_geo': lambda: geo('eq', 't2_geo_2'),
        't2_lam': lambda: w.lam(key),
        't3_geo': lambda: geo('balanced', 't3_geo_2'),
        't5_geo': lambda: geo(key, 't5_geo_2'),
    }
    return [plain[ask]()]


# -- refcore's lines
FIGURE = re.compile(r'(≈ )?(-?\d+(?:/\d+|\.\d+)?)(?: \(-?[\d.]+\))?(?: ± (\d+(?:\.\d+)?))?')
HEAD = re.compile(r'(\w+)(?: \(\w+ = (\w+)\))?(?: \[([^\]]*)\])?: (.*)')


def bound(v):
    """A figure's bound as printed: two significant digits, rounded up; None for an exact figure."""
    d = max(v[0] - v[1], v[2] - v[0])
    return D.two_up(d) if d else None


def printed(rest):
    """The figures of a printed line, as (value, bound or None)."""
    if rest.startswith('refused: RUN-SOLVE'):
        return [None]
    return [(F(m.group(2)), F(m.group(3)) if m.group(3) else None) for m in FIGURE.finditer(rest)]


def shown(vs):
    return [None if v is None else (v[0], bound(v)) for v in vs]


def with_bounds(rest, figures):
    """`rest` with each figure's bound replaced."""
    todo = iter(figures)

    def one(m):
        v = next(todo)
        assert (m.group(3) is None) == (v[1] is None)
        return m.group(0) if v[1] is None else m.group(0)[:m.start(3) - m.start(0)] + D.num(v[1])
    return FIGURE.sub(one, rest)


def build(out):
    """(the output with the text's bounds, figures worked, lines the text widens, lines it splits, what differs)."""
    lines, made, bad = out.split('\n'), [], []
    figures = wider = split = 0
    i = 0
    while i < len(lines):
        head, i = lines[i], i + 1
        foot = []
        while i < len(lines) and lines[i].startswith('  '):
            foot.append(lines[i])
            i += 1
        m = HEAD.fullmatch(head)
        if not m or m.group(1) in NO_FIGURE or head.startswith('warning: '):
            made += [head] + foot
            continue
        ask, key, given, rest = m.groups()
        axes = dict(a.split(' = ') for a in given.split(', ')) if given else {}
        worlds = [(g, l) for g in AXES['gamma_form'] for l in AXES['lam_round']
                  if axes.get('gamma_form', '*') in ('*', g) and axes.get('lam_round', '*') in ('*', l)]
        want = printed(rest)
        for g, l in worlds:
            got = shown(answer(ask, key, World(g, l, False)))
            figures += len(got)
            if got != want:
                bad.append('%s under %s, %s: worked %s' % (head, g, l, got))
        text = {gl: shown(answer(ask, key, World(gl[0], gl[1], True))) for gl in worlds}
        if all(t == want for t in text.values()):
            made += [head] + foot
            continue
        if axes.get('gamma_form', '*') == '*' or 'lam_round' not in axes:
            bad.append('%s: a split this script does not write' % head)
            continue
        wider += 1
        prefix = head[:len(head) - len(rest)]
        if axes['lam_round'] != '*':
            made += [prefix + with_bounds(rest, text[worlds[0]])] + foot
            continue
        assert text[worlds[0]] != text[worlds[1]]
        split += 1
        at = foot.index('  reading: gamma_form = %s' % axes['gamma_form']) + 1
        for gl in worlds:
            made += [prefix.replace('lam_round = *', 'lam_round = ' + gl[1]) + with_bounds(rest, text[gl])]
            made += foot[:at] + ['  reading: lam_round = ' + gl[1]] + foot[at:]
    return '\n'.join(made), figures, wider, split, bad


def main(argv):
    if argv not in ([], ['--check'], ['--print']):
        sys.exit('m6/lh17.py takes --check or --print, not %r' % ' '.join(argv))
    made, figures, wider, split, bad = build(D.stored('vectors.refcore')[VID])
    if '--print' in argv:
        sys.stdout.write(made)
        return 0
    for b in bad:
        print('WRONG ' + b)
    held = [v for v in SPEC.rows() if v['id'] == 'spec/' + VID]
    same = len(held) == 1 and SPEC.S.unescape(held[0]['out']) == made
    print("m6/lh17.py: %d figures worked, %d lines not refcore's; the text widens %d of refcore's lines and splits %d of "
          "them in two; spec.tsv's answer is %sthis one" % (figures, len(bad), wider, split, '' if same else 'NOT '))
    return 0 if same and not bad else 1


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
