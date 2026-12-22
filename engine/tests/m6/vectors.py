"""Milestone M6's vectors: refcore's whole output for each (issue #267; MILESTONE-M6.md). Standard library only.

Reads vectors.tsv, one vector per row, in m4/vectors.tsv's columns:

    id  group  check  cwd  files  asks  options  for

The first seven columns are kernel/vectors.py's, read and run by its own functions (imported through m4/vectors.py,
with M4's file table): a vector names a check of checks.tsv (`check`; the other columns empty) or is a fixture of its
own. `group` is the runner test that holds it: `checks-…` in milestone/m6_checks.rs, `light-…` in
milestone/m6_light.rs (the two light models, and LH-10 run ask by ask, a target of their own because they are slow), `constructs-…` in
milestone/m6_constructs.rs (the corners of M6's constructs: the paper check's probes in paper/, unchanged, and T's
own in constructs/), `digits-…` in milestone/m6_digits.rs (digits.py's corpus, each figure proven by second.py),
`fixes-…` in milestone/m6_fixes.rs (the group reviews' findings, fixes/<group>/), one test per group. `for` is the construct that turns the vector green (`to`, `bound`, `rates`,
`dists`, `quantile`, `scores`, `solve`, `key` for a def typed as an index's key, #275, `gate` for the gate review's findings, pick P41), `M5c` or `M7` for one held to
that milestone by name, or `-` for a vector the engine already answers; it is the builder's work list and is not stored.

Each vector is run on the frozen refcore (PyPy, plain refcore, never the fast layer: run.py's run_one, its 90 s
budget, its cache, the watchdog) and written to vectors.refcore in kernel/vectors.refcore's six netstrings, which
runner/src/m6.rs embeds. Before anything is written, a vector that is a check of checks.tsv with a stored baseline is
tied to it by run.py's own compare, so no expected byte is new. Every expected byte is refcore's; where the spec's
text gives another answer, the vector is held "for #268" in held.tsv and spec.py stores the text's answer.

    python3 -I -B engine/tests/m6/vectors.py              -> writes vectors.refcore
    python3 -I -B engine/tests/m6/vectors.py --check      -> exit 1 if vectors.refcore isn't what refcore prints
    python3 -I -B engine/tests/m6/vectors.py --engine     -> the release binary's whole output against refcore's
    python3 -I -B engine/tests/m6/vectors.py --times      -> refcore's seconds per vector, slowest first
    python3 -I -B engine/tests/m6/vectors.py --show GLOB  -> refcore's output for the vectors whose id matches
"""
import csv
import fnmatch
import importlib.util
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
TESTS = os.path.dirname(HERE)

_spec = importlib.util.spec_from_file_location('m4_vectors', os.path.join(TESTS, 'm4', 'vectors.py'))
M4 = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(M4)  # kernel/vectors.py's functions with M4's file table, and `tie`
KV, R = M4.KV, M4.R

LIST = os.path.join(HERE, 'vectors.tsv')
STORED = os.path.join(HERE, 'vectors.refcore')
FOR = {'-', 'to', 'bound', 'rates', 'dists', 'quantile', 'scores', 'solve', 'key', 'gate', 'M5c', 'M7'}
GROUPS = ('checks-', 'light-', 'constructs-', 'digits-', 'fixes-')


def rows():
    with open(LIST, encoding='utf-8', newline='') as f:
        r = csv.DictReader(f, delimiter='\t', quoting=csv.QUOTE_NONE)
        if r.fieldnames != M4.COLUMNS:
            sys.exit('m6/vectors.tsv: the columns are %s, not %s' % (r.fieldnames, M4.COLUMNS))
        out = list(r)
    for v in out:
        if v['for'] not in FOR:
            sys.exit('m6/vectors.tsv: %s is for %r, not one of %s' % (v['id'], v['for'], ', '.join(sorted(FOR))))
        if not v['group'].startswith(GROUPS):
            sys.exit('m6/vectors.tsv: %s has the group %s, no M6 target\'s' % (v['id'], v['group']))
    return out


def main(argv):
    if argv[:1] not in ([], ['--check'], ['--engine'], ['--times'], ['--show']) or len(argv) > 1 + (argv[:1] == ['--show']):
        sys.exit('m6/vectors.py takes --check, --engine, --times or --show GLOB, not %r; with none it writes '
                 'vectors.refcore' % ' '.join(argv))
    R.need_watchdog()
    pairs = KV.checks_of(rows())
    if '--show' in argv:
        i = argv.index('--show') + 1
        glob = argv[i] if i < len(argv) else '*'
        pairs = [p for p in pairs if fnmatch.fnmatchcase(p[0]['id'], glob)]
        for (v, _), e in zip(pairs, KV.refcore_runs(pairs)):
            print('=== %s (exit %s)\n%s' % (v['id'], e['rc'], e['out']), end='')
        return 0
    res = KV.refcore_runs(pairs)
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
            print('m6/vectors.refcore is not what refcore prints for m6/vectors.tsv: run m6/vectors.py')
            return 1
        print('m6/vectors.refcore: %d vectors, refcore\'s bytes' % len(pairs))
        return 0
    with open(STORED, 'wb') as f:
        f.write(data)
    print('m6/vectors.refcore: %d vectors written' % len(pairs))
    return 0


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
