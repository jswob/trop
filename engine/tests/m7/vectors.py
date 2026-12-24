"""Milestone M7's vectors: refcore's whole output for each (issue #289; MILESTONE-M7.md). Standard library only.

Reads vectors.tsv, one vector per row, in m4/vectors.tsv's columns:

    id  group  check  cwd  files  asks  options  for

The first seven columns are kernel/vectors.py's, read and run by its own functions (imported through m4/vectors.py,
with M4's file table): a vector names a check of checks.tsv (`check`; the other columns empty) or is a fixture of its
own. `group` is the runner test that holds it: `checks-…` in milestone/m7_checks.rs, 20 of BUILD-ORDER § M7's 21
checks; `light-asks` in milestone/m7_light.rs, the other, LH-17-mc-light, whose whole run passes refcore's 90 s, so it
is run ask by ask here and there, each ask's output in the text's order (it prints no warning, the one thing a run
writes once for all its asks); `cases-…` in milestone/m7_cases.rs, the 59 asks of cases/, whose
answers keys.py holds to their keys and twins; `constructs-…` in milestone/m7_constructs.rs, the asks of the small
texts of constructs/, one behaviour a text, whose answers constructs.py holds to models of its own; there too
`paper-…`, seven asks of M6's paper check that waited for a closed form, and `later-…`, two texts kept for M7 in
later/ until now. `for` is the
builder's group that turns the vector green (`G1` closed forms, `G2` courses over values, `G3` courses over balances,
`G4` pins and paths, `C` the clause and decisions; `M5a`, held until its fill is built), or `-` for a vector the engine already answers; it is the
builder's work list and is not stored.

Each vector is run on the frozen refcore (PyPy, plain refcore, never the fast layer: run.py's run_one, its 90 s
budget, its cache, the watchdog) and written to vectors.refcore in kernel/vectors.refcore's six netstrings, which
runner/src/m7.rs embeds. A vector that is a check of checks.tsv with a stored baseline is tied to it first by run.py's
own compare, so no expected byte is new. Every expected byte is refcore's; where the spec's text gives another answer,
the vector is held for its issue in held.tsv.

    python3 -I -B engine/tests/m7/vectors.py              -> writes vectors.refcore
    python3 -I -B engine/tests/m7/vectors.py --check      -> exit 1 if vectors.refcore isn't what refcore prints
    python3 -I -B engine/tests/m7/vectors.py --engine     -> the release binary's whole output against refcore's
    python3 -I -B engine/tests/m7/vectors.py --times      -> refcore's seconds per vector, slowest first
    python3 -I -B engine/tests/m7/vectors.py --fill GLOB  -> runs only the vectors whose id matches, into the cache:
                                                             a long store in short parts (a glob takes `.` for `/`)
    python3 -I -B engine/tests/m7/vectors.py --show GLOB  -> refcore's output for the vectors whose id matches

`--jobs N` (1 to 3, 3 when not given) goes before any of them.
"""
import csv
import fnmatch
import importlib.util
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
TESTS = os.path.dirname(HERE)

_spec = importlib.util.spec_from_file_location('m4_vectors', os.path.join(TESTS, 'm4', 'vectors.py'))
M4 = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(M4)  # kernel/vectors.py's functions with M4's file table, and `tie`
KV, R = M4.KV, M4.R

LIST = os.path.join(HERE, 'vectors.tsv')
STORED = os.path.join(HERE, 'vectors.refcore')
FOR = {'-', 'G1', 'G2', 'G3', 'G4', 'C', 'M5a'}
GROUPS = ('checks-', 'light-', 'cases-', 'constructs-', 'paper-', 'later-')
BY_ASK = 'light-asks'
USAGE = ('m7/vectors.py takes --check, --engine, --times, --fill GLOB or --show GLOB, after an optional --jobs N of 1 '
         'to 3; with none it writes vectors.refcore')


def rows():
    with open(LIST, encoding='utf-8', newline='') as f:
        r = csv.DictReader(f, delimiter='\t', quoting=csv.QUOTE_NONE)
        if r.fieldnames != M4.COLUMNS:
            sys.exit('m7/vectors.tsv: the columns are %s, not %s' % (r.fieldnames, M4.COLUMNS))
        out = list(r)
    for v in out:
        if v['for'] not in FOR:
            sys.exit('m7/vectors.tsv: %s is for %r, not one of %s' % (v['id'], v['for'], ', '.join(sorted(FOR))))
        if not v['group'].startswith(GROUPS):
            sys.exit('m7/vectors.tsv: %s has the group %s, no M7 target\'s' % (v['id'], v['group']))
    return out


def refcore_runs(pairs):
    """kernel/vectors.py's runs, with a vector of the group BY_ASK run once an ask and joined: its code the highest."""
    whole = [p for p in pairs if p[0]['group'] != BY_ASK]
    parts = [(v, dict(c, id='%s~%s' % (c['id'], a), asks=a)) for v, c in pairs if v['group'] == BY_ASK for a in asks_of(c)]
    runs = KV.refcore_runs(whole + parts)
    done = {v['id']: e for (v, _), e in zip(whole, runs)}
    for (v, _), e in zip(parts, runs[len(whole):]):
        if 'warning: ' in e['out']:
            sys.exit('%s: an ask prints a warning, so its asks can\'t be joined' % v['id'])
        d = done.setdefault(v['id'], {'rc': 0, 'out': '', 'seconds': 0.0, 'cached': True})
        d.update(rc=max(d['rc'], e['rc']), out=d['out'] + e['out'], seconds=d['seconds'] + e['seconds'],
                 cached=d['cached'] and e['cached'])
    return [done[v['id']] for v, _ in pairs]


def asks_of(c):
    """The names of a check's asks, in the order written; its text is one file."""
    with open(R.ROOT + c['files'], encoding='utf-8') as f:
        return re.findall(r'^ask (\w+):', f.read(), re.M)


def main(argv):
    if argv[:1] == ['--jobs']:
        if argv[1:2] not in (['1'], ['2'], ['3']):
            sys.exit(USAGE)
        KV.JOBS = int(argv[1])
        argv = argv[2:]
    globbed = argv[:1] in (['--fill'], ['--show'])
    if argv[:1] not in ([], ['--check'], ['--engine'], ['--times'], ['--fill'], ['--show']) or len(argv) != (
            2 if globbed else len(argv[:1])):
        sys.exit('%s; not %r' % (USAGE, ' '.join(argv)))
    R.need_watchdog()
    pairs = KV.checks_of(rows())
    if globbed:
        pairs = [p for p in pairs if fnmatch.fnmatchcase(p[0]['id'].replace('/', '.'), argv[1].replace('/', '.'))]
        res = refcore_runs(pairs)
        for (v, _), e in zip(pairs, res):
            if argv[0] == '--show':
                print('=== %s (exit %s)\n%s' % (v['id'], e['rc'], e['out']), end='')
            else:
                print('%8.2f s  %s%s' % (e['seconds'], v['id'], ' (cached)' if e['cached'] else ''))
        return 0
    res = refcore_runs(pairs)
    M4.tie(pairs, res)
    if '--times' in argv:
        for (v, _), e in sorted(zip(pairs, res), key=lambda p: -p[1]['seconds']):
            print('%8.2f s  %s' % (e['seconds'], v['id']))
        return 0
    if '--engine' in argv:
        return KV.engine_look(pairs, res)
    data = KV.stored_bytes(pairs, res)
    if '--check' in argv:
        old = open(STORED, 'rb').read() if os.path.exists(STORED) else b''
        if old != data:
            print('m7/vectors.refcore is not what refcore prints for m7/vectors.tsv: run m7/vectors.py')
            return 1
        print('m7/vectors.refcore: %d vectors, refcore\'s bytes' % len(pairs))
        return 0
    with open(STORED, 'wb') as f:
        f.write(data)
    print('m7/vectors.refcore: %d vectors written' % len(pairs))
    return 0


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
