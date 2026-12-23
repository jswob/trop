"""Chance's long runs, for the milestone that builds it (M7): the asks of `m4/fixes/t232g4/chance/` refcore takes more than
10 s on (issue #287, tally 2.3.2). Standard library only.

A course costs what a path costs (LANGUAGE §5.16), so these belong to the load tier and not beside the group's other
asks in m4/vectors.tsv: `limit16` (16 yes-or-no draws, 65 536 courses, the largest number of such draws under the limit of
100 000) and the long questions of the six stories. Writes chance.tsv in runs.tsv's columns:

    row  run  cwd  files  asks  sha256

`row` is `M7`, since PERFORMANCE §8 has no row for chance yet; `sha256` is the digest of the expected output (stdout then
stderr), refcore's. Their numbers are the stories' own keys, worked out by separate programs, or for `limit16` by hand (the
mean of 16 fair draws is 8), but for the estimates by paths, whose draws are refcore's generator's alone. Unread by any tool
until M7's run list takes them, as stages.tsv is until its milestone.

    python3 -I -B engine/tests/m4/load/chance.py            -> writes chance.tsv (15 runs of refcore; about 5 minutes)
    python3 -I -B engine/tests/m4/load/chance.py --check    -> exit 1 if chance.tsv isn't what those runs give
"""
import hashlib
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
TESTS = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, TESTS)
import run as R  # noqa: E402

OUT = os.path.join(HERE, 'chance.tsv')
FOLDER = 'engine/tests/m4/fixes/t232g4/chance'
RUNS = [('limit16', 'a'), ('q_B17', 'q6'), ('q_C02', 'q3_est'), ('q_C02', 'q4_est'), ('story_B17', 'q4'),
        ('story_B17', 'q6_higher'), ('story_B17', 'q6_higher_rounded'), ('story_B17', 'q6_lower'),
        ('story_B17', 'q6_lower_rounded'), ('story_B17', 'q6_mean'), ('story_B18', 'q2'), ('story_B18', 'q3'),
        ('story_B18', 'q4'), ('story_C02', 'q3_estimate'), ('story_C02', 'q4_estimate')]
BUDGET = 400.0


def main(argv):
    R.need_watchdog()
    rows = []
    for name, ask in RUNS:
        c = {'id': name + '/' + ask, 'layer': 'load', 'cwd': FOLDER, 'files': FOLDER + '/' + name + '.tally', 'asks': ask,
             'options': '', 'baseline': '', 'block': '', 'note': ''}
        e = R.execute(c, 'pypy', BUDGET)
        if e['over'] or e['rc'] != 0:
            sys.exit('%s: refcore gives no answer in %d s (exit %s)' % (c['id'], BUDGET, e['rc']))
        rows.append(['M7', c['id'], FOLDER, name + '.tally', ask, hashlib.sha256(e['out'].encode('utf-8')).hexdigest()])
        if '--show' in argv:
            print(e['out'].split('\n')[0][:200], flush=True)
    text = '\t'.join(['row', 'run', 'cwd', 'files', 'asks', 'sha256']) + '\n' + ''.join('\t'.join(r) + '\n' for r in rows)
    if '--check' in argv:
        if open(OUT, encoding='utf-8').read() != text:
            print('m4/load/chance.tsv is not what chance.py writes: run m4/load/chance.py')
            return 1
        print('m4/load/chance.tsv: %d runs, refcore\'s digests' % len(rows))
        return 0
    with open(OUT, 'w', encoding='utf-8') as f:
        f.write(text)
    print('m4/load/chance.tsv: %d runs written' % len(rows))
    return 0


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
