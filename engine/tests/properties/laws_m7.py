"""M7's laws, checked on refcore (T, issue #289; PROPERTIES.md § M7). Standard library only.

Runs every record of m7.corpus on the frozen refcore through run.py's run_one (its 90 s budget, its cache, the
watchdog it needs) and holds each ask's line to gen_m7.py's enumeration: the value as an exact fraction, how many
courses `where` kept, how many there were, the horizon; or the refusal's code; or that it is a hole. The runner holds
the engine to the same stored lines (runner/milestone/m7_laws.rs). A text on which refcore breaks inside a filed issue is held "for #n" in
held.tsv (target m7_laws, its case id); any other difference fails the run: read L §5.16 and report which is right,
never change either to agree.

    python3 -I -B engine/tests/properties/laws_m7.py [--verbose]   -> also writes m7.refcore
    python3 -I -B engine/tests/properties/laws_m7.py --check       -> exit 1 if m7.corpus or m7.refcore isn't what the
                                                                      seeds and refcore give, or a line differs
    python3 -I -B engine/tests/properties/laws_m7.py --fill GLOB   -> runs only the cases that match, into the cache,
                                                                      and says what differs: a long store in short parts
    python3 -I -B engine/tests/properties/laws_m7.py --self-test   -> no refcore: the stored lines against twenty-two faulty
                                                                      enumerations (FAULTS) and against themselves with
                                                                      a digit or a count changed; each must be caught

refcore runs one at a time. The files are unpacked under engine/tests/out/properties/ (run output, ignored by git and
by TESTS.sha256).
"""
import contextlib
import fnmatch
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.dirname(HERE))
import run as R  # noqa: E402
import m7.courses as C  # noqa: E402
import m7.forms as K  # noqa: E402
import m7.tree as T  # noqa: E402
import properties.gen_m7 as G  # noqa: E402

OUT = 'engine/tests/out/properties/'
REFCORE = os.path.join(HERE, 'm7.refcore')
TEXTS = os.path.join(HERE, 'm7.text')
HELD = os.path.join(os.path.dirname(HERE), 'held.tsv')
ENOUGH = 3  # texts that must catch each fault
SMALL = 3000  # courses a faulty enumeration may take: over it, it differs from every line stored (gen_m7.py's MOST)


def differences(t, got, out, asks=None):
    """What refcore's (or an engine's) output of text t says otherwise than the enumeration `got`: [(ask, words)]; `got`
    is of t's asks, or of `asks`."""
    bad = []
    for a, g in zip(asks or t.asks, got):
        lines = [x for x in out.split('\n') if x.startswith(a['name'] + ': ')]
        if len(lines) != 1:
            bad.append((a['name'], 'has %d lines' % len(lines)))
            continue
        p = C.printed(lines[0])
        if g[0] != 'value' or p['refused'] or p['hole']:
            if (p['refused'], p['hole']) != (g[1] if g[0] == 'refused' else None, g[0] == 'hole'):
                bad.append((a['name'], 'printed %s, enumerated %s' % (lines[0][:90], g)))
            continue
        _, value, kept, count, horizon = g
        want = 'none' if horizon is None else str(horizon)
        if p['values'] != [value]:
            bad.append((a['name'], 'value: printed %s, enumerated %s' % (p['values'][0], value)))
        if p['courses'] is not None and (p['kept'], p['courses']) != (kept, count):
            bad.append((a['name'], 'courses: printed %s of %s, enumerated %d of %d' % (p['kept'], p['courses'], kept, count)))
        if (p['courses'] is None) != closed(a):
            bad.append((a['name'], 'a closed form prints no count, and nothing else does: %s' % lines[0][:90]))
        if p['horizon'] != want:
            bad.append((a['name'], 'horizon: printed %s, enumerated %s' % (p['horizon'], want)))
    return bad


def closed(a):
    """Whether L §5.16's table gives the ask a closed form: no `where`, and one draw read directly, times and plus known
    figures (in a mean, a sum of such)."""
    _, kind, e, where, _ = a['q']
    if where is not None or a['sample']:
        return False
    if kind == 'share':
        return e[0] == 'cmp' and (affine(e[2]), affine(e[3])) in ((1, 0), (0, 1))
    n = affine(e)
    return n is not None and (n == 1 or kind == 'mean' and n > 0)


def affine(e):
    """How many draws a sum of known multiples of draws reads, or None for anything else."""
    if e[0] in ('c', 'lit', 'zero', 'face'):
        return 0
    if e[0] == 'v' and e[1] in ('coin', 'trio', 'wait', 'level', 'hit') or e == ('w', 'rain'):
        return 1
    if e[0] in ('+', '-'):
        a, b = affine(e[1]), affine(e[2])
        return None if None in (a, b) else a + b
    if e[0] == '*':
        a, b = affine(e[1]), affine(e[2])
        return None if None in (a, b) or a and b else a + b
    return None


def text_line(t, a, g, line):
    """The ask's line as the text has it: refcore's, with the enumeration's value, courses and horizon in it."""
    _, value, kept, count, horizon = g
    head, rest = line[:len(a['name']) + 2], line[len(a['name']) + 2:]
    was = re.match(C.NUMBER, rest).group(0).rstrip()
    if C.printed(line)['values'] != [value]:
        whole, _, part = ('%.12f' % abs(value)).partition('.')
        assert C.F(whole + '.' + part) == abs(value), 'a value with more digits than are written here'
        part = part.rstrip('0')
        if a['q'][1] == 'quantile' and re.search(r'\.\d\d$', was):
            part = part.ljust(2, '0')  # one of the amounts themselves, printed as money
        rest = '%s%s%s' % ('-' if value < 0 else '', '{:,}'.format(int(whole)).replace(',', ' '), '.' + part if part else '') + rest[len(was):]
    courses = '%d of %d courses' % (kept, count) if ' of ' in rest.split(' courses')[0] else '%d courses' % count
    rest = re.sub(r'(\d+ of )?\d+ courses', courses, rest, count=1)
    rest = re.sub(r'horizon (none|[\d-]+)', 'horizon %s' % ('none' if horizon is None else horizon), rest, count=1)
    assert not differences(t, [g], head + rest, [a]), (head + rest, g)
    return head + rest


def text_lines(made, outs):
    """m7.text: for each held case, the lines of refcore's that differ from the text's, and the text's in their place."""
    rows, hold = [], held()
    for case, t, got in made:
        for a, g in zip(t.asks, got) if case in hold else ():
            line = next(x for x in outs[case].split('\n') if x.startswith(a['name'] + ': '))
            if differences(t, [g], line, [a]):
                rows.append('%s\t%s\t%s\n' % (case, line, text_line(t, a, g, line)))
    return ''.join(rows).encode()


def held():
    with open(HELD, encoding='utf-8') as f:
        rows = [line.split('\t') for line in f.read().split('\n')]
    return {r[0]: r[2] for r in rows if len(r) >= 3 and r[1] == 'm7_laws'}


def unpack(case, text):
    d = OUT + 'm7/%s/' % case
    os.makedirs(R.ROOT + d, exist_ok=True)
    with open(R.ROOT + d + 'm.tally', 'w', encoding='utf-8') as f:
        f.write(text)
    return {'id': 'P:%s' % case, 'layer': 'unit', 'cwd': d, 'files': d + 'm.tally', 'asks': '', 'options': '',
            'baseline': '', 'block': '', 'note': '', 'baseline_s': ''}


def refcore_run(case, text, rc_hash):
    e = R.run_one(unpack(case, text), 'pypy', R.BUDGET, False, rc_hash, R.T + 'cache')
    if e['over'] or e['rc'] is None or e['rc'] < 0:
        sys.exit('%s: over the budget or killed; refcore must answer every record' % case)
    if 'Traceback' in e['out']:
        sys.exit('%s: refcore crashes: %s' % (case, e['out'][-300:]))
    return e


def stored():
    """{case: refcore's output} of m7.refcore."""
    with open(REFCORE, 'rb') as f:
        b = f.read()
    fields, i = [], 0
    while i < len(b):
        j = b.index(b':', i)
        n = int(b[i:j])
        fields.append(b[j + 1:j + 1 + n].decode('utf-8'))
        i = j + 2 + n
    return {fields[k]: fields[k + 3] for k in range(0, len(fields), 4)}


# -- the planted faults: each a way an engine could print a wrong number ------------------------------------------------

@contextlib.contextmanager
def instead(patches):
    old = [(owner, name, owner.__dict__[name]) for owner, name, _ in patches]
    for owner, name, new in patches:
        setattr(owner, name, staticmethod(new) if name in STATIC else new)
    try:
        yield
    finally:
        for owner, name, was in old:
            setattr(owner, name, was)


def drawn_again(luck, at, dist, day=None):
    """A repeated read is a new draw."""
    luck.reads = getattr(luck, 'reads', 0) + 1
    return DRAW(luck, (at, luck.reads), dist, day)


def read_again(self, name, key, env, luck):
    """A drawn input isn't kept on its course: each expression that reads it asks for it anew. (A def's draw is kept:
    the weights of a stage read the stage before once each, and must read one.)"""
    if name in self.facts and self.facts[name]['type'] == 'dist':
        luck.memo.pop((name, key, env.law, env.cut, env.pins), None)
    return READ(self, name, key, env, luck)


def by_law_date(luck, at, dist, day=None):
    """The law date is part of the address."""
    return DRAW(luck, (at, day), dist, day)


def by_distribution(luck, at, dist, day=None):
    """The distribution is part of the address: a what-if draws its own luck."""
    return DRAW(luck, (at, dist), dist, day)


def settle_all(terms, stop):
    """`any` and `all` read every term."""
    got, refused, hole = [], None, None
    for t in terms:
        try:
            got.append(t())
        except C.Refused as r:
            refused = refused or r
        except C.Hole as h:
            hole = h
    if stop in got:
        return stop
    if refused or hole:
        raise refused or hole
    return not stop


def logic_all(left, right, stop):
    """`or` and `and` read both operands."""
    a = left()
    try:
        b = right()
    except (C.Refused, C.Hole):
        if a == stop:
            return stop
        raise
    return stop if stop in (a, b) else not stop


def settle_strict(terms, stop):
    """A refused term refuses `any` and `all`, whatever a later one decides."""
    for t in terms:
        if t() == stop:
            return stop
    return not stop


def logic_loose(left, right, stop):
    """`or` and `and` decide as `any` and `all` do, over a refused left operand too."""
    return T.Text.settle([left, right], stop)


def capped(kind, value, where=None, q=None):
    return QUERY(kind, value, where, q, SMALL)


def nothing_changed(self, n, env, luck):
    """A change known after a movement's day passes in silence."""
    return {}


def not_weighed_again(kind, value, where=None, q=None, cap=SMALL):
    """`where` drops courses without weighing the rest again."""
    answer, kept, count, day = QUERY(kind, value, where, q, cap)
    if where is not None and kind != 'quantile':
        answer *= QUERY('share', where)[0]
    return answer, kept, count, day


def where_last(kind, value, where=None, q=None, cap=SMALL):
    """`where` is read after the value."""
    if where is None:
        return QUERY(kind, value, None, q, cap)

    def both(luck):
        luck.value = value(luck)
        return where(luck)
    return QUERY(kind, value, both, q, cap)


def booked_at_the_cut(self, m, k, cut, now, env, luck):
    """A movement moves what is known at the ask's cut, not on its own day."""
    return MOVED(self, m, k, env.cut, now, env, luck)


def whole_walk(self, place, day, env, luck):
    """A balance on a day reads the walk to its end."""
    if isinstance(day, T.dt.date):
        self.after(len(self.due(env, luck)), env, luck)
    return BALANCE(self, place, day, env, luck)


DRAW, QUERY, READ = C.Luck.draw, C.query, T.Text.read
MOVED, BALANCE = T.Text.moved, T.Text.balance
STATIC = {'settle', 'logic'}
FAULTS = [
    ('a repeated read draws again', [(C.Luck, 'draw', drawn_again), (T.Text, 'read', read_again)]),
    ('the law date is in the address', [(C.Luck, 'draw', by_law_date)]),
    ('a what-if draws its own luck', [(C.Luck, 'draw', by_distribution)]),
    ('what needn\'t be read is drawn', [(T.Text, 'settle', settle_all), (T.Text, 'logic', logic_all)]),
    ('a refused term refuses what another decides', [(T.Text, 'settle', settle_strict)]),
    ('`or` decides over a refused left operand', [(T.Text, 'logic', logic_loose)]),
    ('`where` doesn\'t weigh again', [(T, 'query', not_weighed_again)]),
    ('`where` is read after the value', [(T, 'query', where_last)]),
    ('a movement is booked as known at the cut', [(T.Text, 'moved', booked_at_the_cut)]),
    ('a later-known change passes in silence', [(T.Text, 'changed', nothing_changed)]),
    ('a balance reads the walk to its end', [(T.Text, 'balance', whole_walk)]),
] + [(what, [(K.Ledger, 'wrong', word)]) for what, word in (
    ('the model\'s own account loses what a row stands in for', 'modelled'),
    ('a settlement is unseen before the change it settles', 'early'),
    ('a rule\'s own sample pin is thrown away in its query', 'pin'),
    ('the asker\'s sample pin throws away the rule\'s own', 'pinned'),
    ('a forecast draws what lies before its start', 'window'),
    ('a decision a row stands in for is drawn', 'decision'),
    ('a decision sees an outcome before it shows', 'future'),
    ('a leg reads the rest of its day', 'day'),
    ('a look ahead counts what has come at its mean', 'clause'),
    ('a forecast leaves out a row of its first day', 'first'),
    ('a plan\'s second change is lost', 'second'))]


def self_test(made, outs, apart):
    missed = 0
    for what, patches in FAULTS:  # a fault in forms.py's walk is tried on its texts, another on the rest
        its = [m for m in made if isinstance(m[1], K.Ledger) == (patches[0][0] is K.Ledger)]
        with instead([(T, 'query', capped)] + patches):
            caught = []
            for case, t, got in its:
                if case in apart:  # refcore's lines are wrong there: held to the sound enumeration instead
                    wrong = any(G.outcome(t, a) != g for a, g in zip(t.asks, got))
                else:
                    wrong = any(differences(t, [G.outcome(t, a)], outs[case], [a]) for a in t.asks)
                if wrong:
                    caught.append(case)
        ok = len(caught) >= ENOUGH
        missed += not ok
        print('%s %-56s caught by %d of %d texts' % ('ok  ' if ok else 'MISS', what, len(caught), len(its)), flush=True)
    for what, change in (('a wrong last digit', digit), ('one course too many', course)):
        tried, passed = 0, []
        for case, t, got in made:
            for a in t.asks if case not in apart else ():
                planted = change(a['name'], outs[case])
                if planted is not None:
                    tried += 1
                    if not any(n == a['name'] for n, _ in differences(t, got, planted)):
                        passed.append('%s %s' % (case, a['name']))
        missed += len(passed)
        print('%s %-50s caught in %d of %d lines %s' % ('MISS' if passed else 'ok  ', what, tried - len(passed), tried,
                                                       ' '.join(passed)))
    return missed


def digit(name, out):
    """The output with the last digit of the ask's figure changed, None for a refusal."""
    m = re.search(r'^%s: (?!refused)(%s)' % (name, C.NUMBER), out, re.M)
    if m is None:
        return None
    at = m.start(1) + len(m.group(1).rstrip()) - 1
    new = '1' if out[at] == '9' else str(int(out[at]) + 1)
    return out[:at] + new + out[at + 1:]


def course(name, out):
    m = re.search(r'^%s: .*?(\d+) courses' % name, out, re.M)
    return None if m is None else out[:m.start(1)] + str(int(m.group(1)) + 1) + out[m.end(1):]


def main(argv):
    if argv not in ([], ['--check'], ['--verbose'], ['--self-test']) and not (argv[:1] == ['--fill'] and len(argv) == 2):
        sys.exit('m7: laws_m7.py takes --check, --verbose, --fill GLOB or --self-test, not %r' % ' '.join(argv))
    made = G.texts()
    if not os.path.exists(G.CORPUS) or open(G.CORPUS, 'rb').read() != G.corpus(made):
        sys.exit('m7.corpus is not what gen_m7.py\'s seeds give: run gen_m7.py first')
    if argv == ['--self-test']:
        outs = stored()
        apart = [case for case, t, got in made if differences(t, got, outs[case])]
        for case in apart:
            print('held to the enumeration alone: %s, where refcore differs without a fault (%s)' % (
                case, held().get(case, 'not held: --check fails')))
        missed = self_test(made, outs, apart)
        print('m7 --self-test: %d faults, %d not caught' % (len(FAULTS) + 2, missed))
        return 1 if missed else 0
    R.need_watchdog()
    rc_hash = R.refcore_hash()
    if argv[:1] == ['--fill']:
        made = [m for m in made if fnmatch.fnmatchcase(m[0], argv[1])]
    hold, parts, failed, lines, kept_back, outs = held(), [], 0, 0, 0, {}
    for case, t, got in made:
        e = refcore_run(case, t.tally(), rc_hash)
        parts.append(b''.join(G.G.ns(x) for x in (case, 'text', str(e['rc']), e['out'])))
        outs[case] = e['out']
        bad = differences(t, got, e['out'])
        lines += len(t.asks)
        if case in hold:
            kept_back += 1
            if not bad:
                print('UNHELD %s holds on refcore: drop its held.tsv row (%s)' % (case, hold[case]))
                failed += 1
            continue
        failed += bool(bad)
        if bad or argv[:1] in (['--verbose'], ['--fill']):
            print('%s %s %.1f s%s' % ('FAIL' if bad else 'ok  ', case, e['seconds'], ''.join(
                '\n       %s %s' % d for d in bad)), flush=True)
    print('m7 courses: %d texts, %d asks; %d differ, %d held' % (len(made), lines, failed, kept_back))
    if argv[:1] == ['--fill']:
        return 1 if failed else 0
    if argv == ['--check']:
        if not os.path.exists(REFCORE) or open(REFCORE, 'rb').read() != b''.join(parts):
            print('m7.refcore is not refcore\'s runs of m7.corpus: run properties/laws_m7.py')
            return 1
        if not os.path.exists(TEXTS) or open(TEXTS, 'rb').read() != text_lines(made, outs):
            print('m7.text is not the held cases\' lines by the enumeration: run properties/laws_m7.py')
            return 1
    else:
        with open(REFCORE, 'wb') as f:
            f.write(b''.join(parts))
        with open(TEXTS, 'wb') as f:
            f.write(text_lines(made, outs))
    return 1 if failed else 0


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
