"""Names never decide (tally 2.3.2, ruling 83; #287): texts whose rules are due on one day and read each other, each run
under every order of its rules' names. The same amounts, whatever the names. Standard library only.

names.tsv, one text per row:

    text  names  held  note

`text` is a path under engine/tests/ (names/texts/, or a fixture of fixes-t232turned and fixes-t232ahead), `names` the rules
whose names are turned round, `held` the side a fault holds and its issue (`refcore #287, engine #297`), or nothing. No
answer is stored: a text's run under its own names is what every other order must print. There is one table of names,
`nma nmb nmc nmd`: each order gives the rules the first of them in another order, so each rule comes before and after each
other one (a name sorts where its last letter does), and the text is otherwise the same, line for line.

An output is read with its own names put back, as a set of answers: an ask's first line with its register lines as a set;
the words of a warning's or a refusal's line without their order, and a refusal without its line of the text, since of two
rules that read each other it names first the one whose name comes first.

This file runs the list on refcore, in process (`--check`; about half a minute), and writes runner/src/names_texts.rs, the
texts the engine's test (runner/milestone/names.rs, in `check quick`) embeds. A held row is run and reported, never failed.

    python3 -I -B engine/tests/names/names.py            -> writes runner/src/names_texts.rs
    python3 -I -B engine/tests/names/names.py --check    -> exit 1 if a text turns with its names on refcore, or the file is old
    python3 -I -B engine/tests/names/names.py --engine B -> the same on the binary B, each order a process
"""
import itertools
import os
import re
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
TESTS = os.path.dirname(HERE)
POOL = ['nma', 'nmb', 'nmc', 'nmd']
WORD = re.compile(r'"[^"]*"|\w+')
PLACE = re.compile(r'\(x\.tally:\d+\)')


def rows():
    with open(os.path.join(HERE, 'names.tsv'), encoding='utf-8', newline='') as f:
        lines = f.read().split('\n')
    if lines[0] != 'text\tnames\theld\tnote' or lines[-1]:
        sys.exit('names.tsv: the header is text, names, held, note, and the file ends with a line')
    return [line.split('\t') for line in lines[1:-1]]


def turned(text, new):
    """`text` with each rule's name replaced by its new one, outside a quoted string."""
    return WORD.sub(lambda m: new.get(m[0], m[0]), text)


def orders(text, names):
    """The text under each order of the names, with the table that puts its own names back."""
    if any(p in text for p in POOL):
        sys.exit('names: a text says one of the table\'s names itself')
    for given in itertools.permutations(POOL[:len(names)]):
        yield dict(zip(given, names)), turned(text, dict(zip(names, given)))


def read(out, back):
    """The answers, a set of lines and their register, the text's own names put back."""
    got = []
    for line in re.sub(r'\w+', lambda m: back.get(m[0], m[0]), out).splitlines():
        if line.startswith('warning') or 'refused: ' in line:
            line = line[:len(line) - len(line.lstrip())] + ' '.join(sorted(PLACE.sub('', line).replace(',', ' ').split()))
        if line.startswith(' ') and got:
            got[-1].append(line)
        else:
            got.append([line])
    return sorted([g[0]] + sorted(g[1:]) for g in got)


def refcore():
    sys.path.insert(0, os.path.join(os.path.dirname(TESTS), 'tools'))
    from refcore import cli
    return cli, lambda text: '\n'.join(cli.run_texts([('x.tally', text)]))


def binary(path):
    def run(text):
        with tempfile.TemporaryDirectory() as d:
            with open(os.path.join(d, 'x.tally'), 'w', encoding='utf-8', newline='') as f:
                f.write(text)
            p = subprocess.run([path, 'run', 'x.tally'], cwd=d, capture_output=True, text=True, timeout=30)
            return p.stdout + p.stderr
    return run


def judge(run, side):
    bad = runs = held = 0
    for path, names, holds, _ in rows():
        with open(os.path.join(TESTS, path), encoding='utf-8', newline='') as f:
            text = f.read()
        own, said = read(run(text), {}), []
        for back, t in orders(text, names.split()):
            runs += 1
            got = read(run(t), back)
            if got != own:
                said.append('%s: %s: %s, not %s' % (path, ' '.join('%s=%s' % (v, k) for k, v in back.items()),
                                                    [g for g in got if g not in own][:1], [g for g in own if g not in got][:1]))
        if side in holds:
            held += 1
            print('  held, %s: %s %s' % (holds, path, 'turns' if said else "doesn't turn any more: release it"))
        elif said:
            bad += 1
            print('  %d orders turn; %s' % (len(said), said[0][:600]))
    print('names: %d texts, %d orders on %s, %d turn, %d held by name' % (len(rows()), runs, side, bad, held))
    return bad


def texts():
    head = ('//! The texts of `names/names.tsv`, by their path under `engine/tests/`, in its order: generated by\n'
            '//! `names/names.py` (its `--check` holds this file to it), so the test reads no file\n'
            '//! (`INTERFACE.md` §4). Never edited by hand.\n\n'
            '/// Each text: its path under `engine/tests/` and its content.\n')
    out = ['pub static TEXTS: [(&str, &str); %d] = [\n' % len(rows())]
    for path, *_ in rows():
        out.append('    (\n        "%s",\n        include_str!("../../%s"),\n    ),\n' % (path, path))
    return head + ''.join(out) + '];\n'


def main(args):
    generated = os.path.join(TESTS, 'runner', 'src', 'names_texts.rs')
    if not args:
        with open(generated, 'w', encoding='utf-8', newline='') as f:
            f.write(texts())
        return 0
    if args[0] == '--engine':
        return 1 if judge(binary(os.path.abspath(args[1])), 'engine') else 0
    if args != ['--check']:
        sys.exit(__doc__)
    with open(generated, encoding='utf-8', newline='') as f:
        old = f.read() != texts()
    if old:
        print('  runner/src/names_texts.rs is not what names.tsv gives: run names/names.py')
    cli, run = refcore()
    got = []
    sys.setrecursionlimit(100000)
    cli.big_stack(lambda: got.append(judge(run, 'refcore')))
    return 1 if old or got != [0] else 0


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
