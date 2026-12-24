"""The figures of `fixes-t232odds` (tally 2.3.2's closing turn, #287) by a second method: L §5.16's words alone, never refcore's.

Every row of the group is held for M7 (#267; the forms it isn't clear on, #290), so no engine checks it yet. Each figure here
is worked from the text of the fixture: `courses(fn)` replays `fn` once for each way its draws can fall, a draw read for the
first time splitting the course ("What isn't read isn't drawn"), in exact fractions; a row on a path is worked at the
outcome its `sample:` line names, or at 0 where it names none (a sale of 0 is not a sample that moved the result, #290 item 12).
The check reads the stored bytes of `vectors.refcore`: the figure, the count of courses, and that no row of the group is left out.
Refusals are named with the sentence they follow from.

    python3 -I -B engine/tests/m4/odds.py --check    -> exit 1 on a row that isn't as worked here
"""
import os
import re
import sys
from fractions import Fraction as Q

HERE = os.path.dirname(os.path.abspath(__file__))
FOLDER = 'fixes/t232c/chance/'


def courses(fn):
    """[(chance, value)] of fn(draw); draw(name, {outcome: chance}) splits the course where `name` is first read."""
    out, todo = [], [()]
    while todo:
        plan = todo.pop()
        path, got, p = [], {}, [Q(1)]

        def draw(name, dist):
            if name not in got:
                live = [(v, Q(w)) for v, w in dist.items() if w]
                at = plan[len(path)] if len(path) < len(plan) else 0
                if len(path) >= len(plan):
                    todo.extend(tuple(path) + (j,) for j in range(1, len(live)))
                path.append(at)
                got[name] = live[at][0]
                p[0] *= live[at][1]
            return got[name]
        out.append((p[0], None, fn(draw)))
        out[-1] = (p[0], out[-1][2])
    assert sum(c for c, _ in out) == 1
    return out


def coin(chance):
    return {0: 1 - Q(chance), 1: Q(chance)}


def mean(fn):
    c = courses(fn)
    return sum(p * v for p, v in c), len(c)


def share(fn):
    return mean(lambda d: Q(bool(fn(d))))


def quantile(fn, level):
    c, total = sorted(courses(fn), key=lambda x: x[1]), Q(0)
    for p, v in c:
        total += p
        if total >= level:
            return v, len(c)


QUARTER = Q(1, 4)
rain = lambda d, m, chance=QUARTER: d(('rain', m), coin(chance))  # noqa: E731


def konto(d, day):
    """konto of the review's household: 100 PLN; each 10th the sale's 100 PLN times its rain, each 25th a bill of 30."""
    b, (m, n) = Q(100), day
    for k in range(1, m + 1):
        if (k, 10) <= day:
            b += 100 * rain(d, k)
        if (k, 25) <= day:
            b -= 30
    return b


def leg(d, m):
    """The amount of month m's sale: the walk as far as its own booking, so each earlier sale is drawn (#290 item 6)."""
    for k in range(1, m):
        rain(d, k)
    return 100 * rain(d, m)


def stated(d, day):
    """The same konto with a statement of 150 PLN at the start of 20 January (its gap reads January's sale)."""
    if day < (1, 20):
        return konto(d, day)
    konto(d, (1, 19))
    b = Q(150)
    for k in range(1, day[0] + 1):
        if k > 1 and (k, 10) <= day:
            b += 100 * rain(d, k)
        if (k, 25) <= day:
            b -= 30
    return b


def bank(d, day):
    """The same konto where the bank's row of 100 PLN stands in for January's sale, which nothing draws (ruling 54)."""
    b = Q(200) if day >= (1, 10) else Q(100)
    for k in range(1, day[0] + 1):
        if k > 1 and (k, 10) <= day:
            b += 100 * rain(d, k)
        if (k, 25) <= day:
            b -= 30
    return b


def peek(d):
    """March's transfer of `pin_in_rule`: each 5th at most 40 PLN of what konto holds (the rule supposes the rain, ruling 55),
    each 10th 40 PLN more where it rained."""
    b = Q(100)
    for m in (1, 2, 3):
        moved = min(b, 40)
        b += (0 if m == 3 else 40 * rain(d, m)) - moved
    return moved


def running(r):
    """`running_balance_known`: the seven amounts of 20 January at konto's 100 or 140 PLN (ruling 62)."""
    b = 100 + 40 * r
    wet = lambda d: d('wet', coin(QUARTER))  # noqa: E731
    odds = 40 * share(lambda d: b + 40 * wet(d) > 150)[0]
    return [odds, odds, mean(lambda d: b + 40 * wet(d))[0], mean(lambda d: b * wet(d))[0],
            quantile(lambda d: b + 40 * wet(d), Q(8, 10))[0], 40 * share(lambda d: b + 40 * wet(d) <= 150)[0], odds]


def over(b, goal, factor):
    """40 PLN times the chance that b, and `factor` PLN more where wet is 1, is over `goal`."""
    return 40 * share(lambda d: b + factor * d('wet', coin(QUARTER)) > goal)[0]


half = coin(Q(1, 2))
ONE = lambda d, i: d(('coin', i), half)  # noqa: E731
r1 = lambda d: d('r1', half)  # noqa: E731
# text/ask -> (value, courses) of an exact query, a value on a path or in a closed form (courses None), a list, or a refusal's words
ROWS = {
    # #290 item 1: January's sale, booked 0 or 100 PLN, is known to be 100 from 10 February, so its change is random
    'adjust/a1': mean(lambda d: 100 - 100 * rain(d, 1)),
    'adjust_mixed/a1': mean(lambda d: 100 * ONE(d, 1) + 100 - 100 * rain(d, 1)),
    # item 2: the innermost layer holds, then the narrower key inside one layer (L §4.6 step 2)
    'layer/a1': (1, 1), 'layer/a3': (1, 1), 'layer/a5': (0 + 10 * 1, 1), 'layer/a7': (1 + 10 * 0, 1),
    # item 3: two pins of one cell (L §4.6 Ties)
    'overlap/a1': 'LOAD-OVERLAP',
    # item 4: a decision of the 5th expects 25 PLN of the 10th's sale: 125 - 30 - 50 = 45, whatever the ask supposes; with the
    # distribution pinned it expects 100, and its lowest day is the 5th itself: 100 - 50 = 50
    'pinned/a1': (min(Q(100), 100 + 25 - 30) - 50, 1), 'pinned/a2': (45, 1),
    'pinned/a4': (min(Q(100), 100 + 100 - 30) - 50, 1),
    # item 6
    'leg_read/a1': mean(lambda d: leg(d, 1)), 'leg_read/a2': mean(lambda d: leg(d, 2)),
    # item 7: a balance at the start of d reads the walk through the day before
    'day_start/a1': mean(lambda d: stated(d, (1, 9))),
    'day_start/a5': mean(lambda d: stated(d, (3, 9))),
    # item 8
    'stood_in/a1': mean(lambda d: bank(d, (1, 31))),
    'stood_in/a4': 'RUN-COURSES', 'stood_in/a5': (100 + 30, 1),
    # item 9
    'known_terms/a5': share(lambda d: 100 * ONE(d, 1) < konto(d, (1, 31))),
    'known_terms/a6': quantile(lambda d: 100 * ONE(d, 1) + konto(d, (1, 31)), Q(9, 10)),
    # item 10
    'zero_factor/a1': quantile(lambda d: 0 * ONE(d, 1), Q(1, 2)),
    'zero_factor/a7': mean(lambda d: min(konto(d, (1, 24)), 2)),
    # ruling 54: a draw is made where it is read
    'settled/a': mean(lambda d: 100 + 100 * (1 + rain(d, 1)) + 90), 'settled_plan/qa': mean(lambda d: 100 + 100 * (1 + rain(d, 1)) + 10),
    'modelled/a': mean(lambda d: 100 + 100 * rain(d, 1)), 'modelled/b': (100 + 90, 1), 'projection/a': (100 + 90, 1),
    'decision/a': mean(lambda d: 100 + 100 * rain(d, 1) - 90),
    # ruling 55
    'pin_in_rule/a1': mean(peek), 'pin_in_rule/a4': mean(peek), 'future_by_leg/a1': 'RUN-FUTURE',
    # ruling 56: with a = 0 a mean by its form is b, every other form goes by courses (binomial(2, 0.5) has 3)
    'zero_form/mn': (5, None), 'zero_form/c5': (1, None), 'zero_form/s5': (1, 3),
    # ruling 62 (ask-6): the three rows and their kin at 100 and at 140 PLN, their mean, and the two that stay refused
    'running/lo': running(0), 'running/hi': running(1), 'running/c1': share(lambda d: 100 + 40 * r1(d) + 40 * d('wet', coin(QUARTER)) > 150),
    'running/c3': 'RUN-COURSES', 'later_day/a': 'RUN-FUTURE',
    # ruling 68: a plan's query, and a decision's beside `adjustments`; on path 2 the sale changed after it was paid
    'loss_plan/p1': (0 + 10, None), 'loss_plan/p2': (40 + 10, None), 'loss_adj/p1': (100 + 0 + 80 * QUARTER, None), 'loss_adj/p2': 'is back pay due',
    # a query whose factor is 0 in a decision: the balance alone decides
    'zero_in_rule/lo': (500 + over(100, 120, 0), None), 'zero_in_rule/hi': (500 + over(140, 120, 0), None),
    'zero_in_rule/ex': mean(lambda d: 500 + over(100 + 40 * r1(d), 120, 0)),
    # ruling 69: a def an ask reads too is refused, and its printed form answers for both readers
    'shared/ex': 'LOAD-ASKONLY', 'shared_form/hi': (140 + 10, None), 'shared_form/lo': (100 + 10, None),
    'shared_form/avg': mean(lambda d: 100 + 40 * r1(d) + 10),
    # a share and its cdf form; with a scenario that pins the share's draw no form is every reader's (ruling 82)
    'share/lo': 'LOAD-ASKONLY', 'share_form/lo': (500 + over(100, 150, 40), None), 'share_form/hi': (500 + over(140, 150, 40), None),
    'share_form/zx': mean(lambda d: over(100 + 40 * r1(d), 150, 40)), 'share_scenario/lo': 'give each reader a query of its own',
}


def strings(b):
    i, out = 0, []
    while i < len(b):
        j = b.index(b':', i)
        n = int(b[i:j])
        out.append(b[j + 1:j + 1 + n].decode())
        i = j + n + 2
    return out


def figures(line):
    """The figures of an ask's first line, and its count of courses (None where it gives none)."""
    said = line.split(': ', 1)[-1]
    n = re.search(r'\(exact; (\d+)(?: of \d+)? courses;', said)
    plain = re.sub(r' \([^()]*\)', '', said).strip('()')
    return [Q(x.replace(' PLN', '').replace(' ', '')) for x in plain.split(', ')], int(n[1]) if n else None


def holds(want, line):
    """Whether a stored line is what the row was worked as; a refusal by its words, never read as a figure."""
    if isinstance(want, str):
        return want in line
    if 'refused' in line or '?' in line or ': ' not in line:
        return False
    said, n = figures(line)
    return said == want if isinstance(want, list) else (said, n) == ([Q(want[0])], want[1])


def main():
    s = strings(open(os.path.join(HERE, 'vectors.refcore'), 'rb').read())
    got = {s[i][len(FOLDER):]: s[i + 5] for i in range(0, len(s), 6) if s[i].startswith(FOLDER)}
    bad = sorted(set(got) ^ set(ROWS))
    for i, want in ROWS.items():
        line = next((x for x in got.get(i, '').splitlines() if not x.startswith(('warning', ' '))), '')
        if not holds(want, line):
            bad.append('%s: worked %s, stored %s' % (i, want, line[:160]))
    for b in bad:
        print('  ' + b)
    print('m4/odds.py: %d rows, %d not as worked' % (len(ROWS), len(bad)))
    return 1 if bad else 0


if __name__ == '__main__':
    sys.exit(main())
