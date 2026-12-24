"""Milestone M7's vectors where refcore and the spec's text differ: the text's answer (issues #289, #290). Standard
library only.

A vector of m7/vectors.tsv holds refcore's bytes. Where the text gives another answer (#290's items, by the
coordinator's rulings), that vector stays, held "for #290" in held.tsv, and spec.tsv holds the text's answer, one vector
per row, in m4/spec.tsv's columns:

    id  group  check  cwd  files  asks  options  section  twin  code  out

`section` names the spec's section and #290's item. `twin` is always `-`: every answer is written, `code` the exit code
and `out` the whole output, `\\n` a new line and `\\\\` a backslash, from the text, never from an engine's run.
constructs.py holds each figure, count, horizon and sample in them to its own model of the text. A text refcore gives
no answer to (the edge of 100 000 courses, a quantile over keys on paths, a quantile of a thing) has its row here alone.

Stored in spec.vectors in vectors.refcore's six netstrings, which runner/src/m7.rs embeds (milestone/m7_spec.rs). No
refcore run is needed.

    python3 -I -B engine/tests/m7/spec.py            -> writes spec.vectors
    python3 -I -B engine/tests/m7/spec.py --check    -> exit 1 if spec.vectors isn't spec.tsv's
    python3 -I -B engine/tests/m7/spec.py --engine   -> the release binary's whole output against the text's answers
    python3 -I -B engine/tests/m7/spec.py --settled  -> the rows refcore now answers as the text does: drop each here
                                                        and in held.tsv (after a spec round mends refcore)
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


def rows():
    with open(LIST, encoding='utf-8', newline='') as f:
        r = csv.DictReader(f, delimiter='\t', quoting=csv.QUOTE_NONE)
        if r.fieldnames != S.COLUMNS:
            sys.exit('m7/spec.tsv: the columns are %s, not %s' % (r.fieldnames, S.COLUMNS))
        out = list(r)
    for v in out:
        if v['check'] or not v['section'] or not v['id'].startswith('spec/') or not v['group'].startswith('spec-'):
            sys.exit('m7/spec.tsv: %s names a check, no section, or no spec/ id and spec- group' % v['id'])
        if v['twin'] != '-' or not v['out'] or not v['code'].isdigit():
            sys.exit('m7/spec.tsv: %s has no written answer' % v['id'])
    return out


def settled(pairs, res):
    """Names the rows whose stored vector, refcore's bytes, now equals the text's answer."""
    with open(os.path.join(HERE, 'vectors.refcore'), 'rb') as f:
        data = f.read()
    n = 0
    for (v, _), e in zip(pairs, res):
        i = v['id'][len('spec/'):]
        if KV.ns(i) not in data:
            continue
        record = data[data.index(KV.ns(i)):]
        for _ in range(4):
            record = record[len(KV.ns('x' * int(record[:record.index(b':')]))):]
        if record.startswith(KV.ns(str(e['rc'])) + KV.ns(e['out'])):
            n += 1
            print('settled: %s' % i)
    print('m7/spec.tsv: %d of %d rows are refcore\'s answer too' % (n, len(pairs)))
    return 1 if n else 0


def main(argv):
    if argv not in ([], ['--check'], ['--engine'], ['--settled']):
        sys.exit('m7/spec.py takes --check, --engine or --settled, not %r; with none it writes spec.vectors' % ' '.join(argv))
    vs = rows()
    pairs = KV.checks_of(vs)
    res = [{'rc': int(v['code']), 'out': S.unescape(v['out'])} for v in vs]
    if '--engine' in argv:
        R.need_watchdog()
        return KV.engine_look(pairs, res)
    if '--settled' in argv:
        return settled(pairs, res)
    data = KV.stored_bytes(pairs, res)
    if '--check' in argv:
        old = open(STORED, 'rb').read() if os.path.exists(STORED) else b''
        if old != data:
            print('m7/spec.vectors is not spec.tsv\'s: run m7/spec.py')
            return 1
        print('m7/spec.vectors: %d vectors, the text\'s answers' % len(vs))
        return 0
    with open(STORED, 'wb') as f:
        f.write(data)
    print('m7/spec.vectors: %d vectors written' % len(vs))
    return 0


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
