"""Milestone M6's vectors where refcore and the spec's text differ: the text's answer (issues #267, #268). Standard
library only.

A vector of m6/vectors.tsv holds refcore's bytes. Where the text gives another answer (#268's items, by the
coordinator's picks P1, P6 and P8), that vector stays, held "for #268" in held.tsv, and spec.tsv holds the text's
answer, one vector per row, in m4/spec.tsv's columns:

    id  group  check  cwd  files  asks  options  section  twin  code  out

`section` names the spec's section and #268's item, and says how the answer was worked. `twin` is always `-`: every
answer is written, `code` the exit code and `out` the whole output, `\\n` a new line and `\\\\` a backslash, by hand
from the text, never from an engine's run. A text that hangs refcore (#268 item 6) has its row here alone. The rows of
group `spec-digits` are digits.py's (`--spec`): refcore's output with each bound it gets wrong replaced by the one
second.py proves (#268 item 1); `digits.py --prove` holds them to it. Group `spec-checks` is lh17.py's: the whole output
of I:M:LH-17 with the text's bounds, which it proves and rebuilds.

Stored in spec.vectors in vectors.refcore's six netstrings, which runner/src/m6.rs embeds (milestone/m6_fixes.rs).
No refcore run is needed.

    python3 -I -B engine/tests/m6/spec.py            -> writes spec.vectors
    python3 -I -B engine/tests/m6/spec.py --check    -> exit 1 if spec.vectors isn't spec.tsv's
    python3 -I -B engine/tests/m6/spec.py --engine   -> the release binary's whole output against the text's answers
"""
import csv
import importlib.util
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
TESTS = os.path.dirname(HERE)

_spec = importlib.util.spec_from_file_location('m4_spec', os.path.join(TESTS, 'm4', 'spec.py'))
S = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(S)  # its columns and `unescape`, and kernel/vectors.py's functions with M4's file table
KV, R = S.KV, S.R

LIST = os.path.join(HERE, 'spec.tsv')
STORED = os.path.join(HERE, 'spec.vectors')


csv.field_size_limit(1 << 20)  # LH-17's whole output is one field


def rows():
    with open(LIST, encoding='utf-8', newline='') as f:
        r = csv.DictReader(f, delimiter='\t', quoting=csv.QUOTE_NONE)
        if r.fieldnames != S.COLUMNS:
            sys.exit('m6/spec.tsv: the columns are %s, not %s' % (r.fieldnames, S.COLUMNS))
        out = list(r)
    for v in out:
        if v['check'] or not v['section'] or not v['id'].startswith('spec/') or not v['group'].startswith('spec-'):
            sys.exit('m6/spec.tsv: %s names a check, no section, or no spec/ id and spec- group' % v['id'])
        if v['twin'] != '-' or not v['out'] or not v['code'].isdigit():
            sys.exit('m6/spec.tsv: %s has no written answer' % v['id'])
    return out


def main(argv):
    if argv not in ([], ['--check'], ['--engine']):
        sys.exit('m6/spec.py takes --check or --engine, not %r; with none it writes spec.vectors' % ' '.join(argv))
    vs = rows()
    pairs = KV.checks_of(vs)
    res = [{'rc': int(v['code']), 'out': S.unescape(v['out'])} for v in vs]
    if '--engine' in argv:
        R.need_watchdog()
        return KV.engine_look(pairs, res)
    data = KV.stored_bytes(pairs, res)
    if '--check' in argv:
        old = open(STORED, 'rb').read() if os.path.exists(STORED) else b''
        if old != data:
            print('m6/spec.vectors is not spec.tsv\'s: run m6/spec.py')
            return 1
        print('m6/spec.vectors: %d vectors, the text\'s answers' % len(vs))
        return 0
    with open(STORED, 'wb') as f:
        f.write(data)
    print('m6/spec.vectors: %d vectors written' % len(vs))
    return 0


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
