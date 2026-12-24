"""python -m refcore run <path ...> [--pin=bytes] [--ask id ...]   |   python -m refcore test [name ...]
   python -m refcore reprint <path ...>   (each file's canonical text, L §2.4, and the reality's sha256, E §3.1)
   python -m refcore check <path ...> [--pin=bytes]   (load without the run, OPERATIONS §2.3; no --ask)"""
import os
import sys
import threading

from .errors import TallyError, NotYet
from .evaluate import new_ask


def run_texts(texts, ids=None, options=None):
    """Load a reality from [(file name, source)] and answer its asks; returns the printed lines.  options: {'pin':
    'bytes'} takes a use line's sha256 over the member's file bytes instead of its canonical text (joint.py);
    {'mj': 'check'} (writer 10, not language) computes a path quantile's Maritz-Jarrett weights both ways (eval2)."""
    from . import eval2
    eval2.MJ_CHECK[0] = (options or {}).get('mj') == 'check'
    try:
        return _run_texts(texts, ids, options)
    finally:
        eval2.MJ_CHECK[0] = False


def place_key(a):
    """An ask's full path and line, by which asks of one id are ordered (OPERATIONS §2.3, L §8.3; R20 clause 2)."""
    s = str(getattr(a, 'loc', None) or '')
    f, _, line = s.rpartition(':')
    return (f, int(line) if line.isdigit() else 0)


def by_path(texts):
    """L §8.3 Which refusal prints (tally 2.1.1): a reality's files are taken in the order of their full paths, compared
    by code point (as E §3.1 step 1 takes them), whatever order they are given in."""
    return sorted(texts, key=lambda t: t[0])


def _run_texts(texts, ids=None, options=None):
    from .loader import scenario_header
    if (options or {}).get('reprint') is not None:
        return reprint_lines(texts, options=options)
    # options {'check': …}: `check` (OPERATIONS §2.3) takes run's own path through load below, every shape of reality
    # the same functions, and stops where run would answer its first ask (Asker.load_check, check_worlds); a joint
    # model's members never see the flag (their options are run's)
    options = dict(options or {})
    check = options.pop('check', None) is not None
    if check:
        ids = None
    texts = by_path(texts)
    try:
        heads = [(f, src, scenario_header(f, src)) for f, src in texts]
    except TallyError as e:
        return ['refused: %s' % e.text()]
    from .joint import split_reality, header_uses, header_has_sames
    root, own, roots = split_reality(texts)
    srcs = dict(texts)
    uses = header_uses(srcs[root]) if root is not None else []
    if uses or (root is not None and header_has_sames(srcs[root])):
        return joint(texts, uses, ids, options, check)
    if any(h is not None for f, src, h in heads):
        return run_worlds(heads, ids, check=check)
    return run_one(texts, ids, check=check)


def reprint_lines(texts, ordered=False, run_as=None, options=None):
    """Each file's canonical text (L §2.4) in the order of their paths, then the reality's hash (E §3.1 step 1): the
    sha256 of the texts printed, in the order printed.  texts are taken by their names, unless ordered: then in the
    order given (reprint_paths gives them in the order of their full paths, tally 2.1.3)."""
    from .canon import reprint, printed_hash
    from .joint import use_member_files, header_uses, pinned_members, MemberRefused, is_model, joint_texts
    files = list(texts) if ordered else sorted(texts, key=lambda f: f[0])
    # the files as run names them (reprint_paths: their paths), where a joint model's members are found
    load = list(run_as) if run_as is not None else files
    try:
        # a joint model's members, checked against their pins as `run` checks them, before anything prints (E §3.1
        # step 1, INTERFACE §1: reprint reads its files as run does; tally 2.1.6, issue #74: refcore 2.1.5 printed a
        # joint model whose member was absent or changed); and kept for the order of keys of their indexes
        # (canon.reprint)
        members = {}
        member_paths = {}
        on_disk = any(os.path.isfile(p) for p, src in load)
        for p, src in load:
            uses = header_uses(src)
            if uses and is_model(src):
                # reprint loads as run loads before it prints anything: its members found, pinned (a nested
                # member's own first) and each loaded in full, so it refuses what run refuses, first in run's order
                # (E §3.1 step 1, INTERFACE §1, CHANGES 2.1.6-14; tally 2.1.7 B4, #105)
                joint_texts(load, uses, dict(options or {}))
                for a, fs in pinned_members(p, uses, load, options).items():
                    member_paths[a] = set(f for f, rel, s in fs)
                members.update(use_member_files([(p, p, src)], load, on_disk))
        printed = reprint(files, members, member_paths)
        out = []
        for p, t in printed:
            out.append('--- ' + p)
            out.extend(t.rstrip('\n').split('\n'))
        out.append('sha256 ' + printed_hash(printed))
    except MemberRefused as e:
        return ['refused: member %s: %s' % (e.alias, e.err.text())]
    except TallyError as e:
        return ['refused: %s' % e.text()]
    except RecursionError:
        return ['refused: REFCORE-NOT-YET nesting deeper than this interpreter\'s stack']
    except Exception as e:
        # nothing may crash (INTERFACE §3; issue #59): an input this interpreter can't handle is a refusal, as in run
        if os.environ.get('REFCORE_DEBUG'):
            raise
        return ['refused: REFCORE-NOT-YET an input this interpreter can\'t handle (%s: %s)' % (type(e).__name__, e)]
    return out


def joint(texts, uses, ids=None, options=None, check=False):
    """A joint model (L §6.1): each member (a file or a directory tree of files) found relative to the joint model's
    file and checked against its pin (LOAD-PIN; the sha256 of its canonical text, E §3.1 step 1, canon.py, or of its
    bytes with options pin=bytes), loaded alone (its asks, a.q) and merged in under its prefix (joint.py), so the
    joint model reads its things, places and movements, and a binding over a prelude kind ranges over every
    member's.  check: OPERATIONS §2.3's lines in place of the answers (Asker.load_check, run_worlds)."""
    from .joint import joint_texts, MemberRefused, SEP
    from .loader import load_lines
    from .ask import Asker
    try:
        merged, alone, info = joint_texts(texts, uses, options or {})
    except MemberRefused as e:
        return ['refused: member %s: %s' % (e.alias, e.err.text())]
    except TallyError as e:
        return ['refused: %s' % e.text().replace(SEP, '.')]
    except RecursionError:
        return ['refused: REFCORE-NOT-YET nesting deeper than this interpreter\'s stack']
    except Exception as e:
        if os.environ.get('REFCORE_DEBUG'):
            raise
        return ['refused: REFCORE-NOT-YET an input this interpreter can\'t handle (%s: %s)' % (type(e).__name__, e)]

    def shown(lines):
        out = []
        for l in lines:
            if l.startswith('warning: WARN-UNREAD') and SEP in l:
                # a member's items unread in the joint model: each member warns alone (L §8.5)
                continue
            out.append(l.replace(SEP, '.'))
        return out
    from .loader import scenario_header
    srcs = dict(texts)
    heads = [(f, ls, scenario_header(f, srcs[f]) if f in srcs else None) for f, ls in merged]
    if any(h is not None for f, ls, h in heads):
        # L §6.1 Writes into members: "A scenario over a joint model (§6.4) may replace the members' rows too, named
        # with their prefixes": its files are the joint model's own, merged as they are, and run as worlds (§6.4)
        return shown(run_worlds(heads, ids, loader=lambda files, worlds, elsewhere=None: load_lines(
            files, worlds, members=alone, joint=info, elsewhere=elsewhere), srcs=srcs, check=check))
    try:
        m = load_lines(merged, members=alone, joint=info)
    except TallyError as e:
        return shown(['refused: %s' % e.text()])
    except RecursionError:
        return ['refused: REFCORE-NOT-YET nesting deeper than this interpreter\'s stack']
    except Exception as e:
        if os.environ.get('REFCORE_DEBUG'):
            raise
        return ['refused: REFCORE-NOT-YET an input this interpreter can\'t handle (%s: %s)' % (type(e).__name__, e)]
    try:
        return shown(Asker(m).load_check() if check else Asker(m).run(ids))
    except TallyError as e:
        return shown(['refused: %s' % e.text()])
    except Exception as e:
        if os.environ.get('REFCORE_DEBUG'):
            raise
        return ['refused: REFCORE-NOT-YET an input this interpreter can\'t handle (%s: %s)' % (type(e).__name__, e)]


def guarded(fn):
    """fn() or the refusal it ends in (nothing may crash)."""
    try:
        return fn(), None
    except TallyError as e:
        return None, e
    except RecursionError:
        from .errors import NotYet
        return None, NotYet('nesting deeper than this interpreter\'s stack')
    except Exception as e:
        if os.environ.get('REFCORE_DEBUG'):
            raise
        from .errors import NotYet
        return None, NotYet('an input this interpreter can\'t handle (%s: %s)' % (type(e).__name__, e))


def cross_stack_diff(aid, a, realities, chains, askers, mid):
    """A diff whose two worlds sit on two stacks of scenarios: each side answered by the reality holding its world,
    then printed as one diff (ask.Asker.diff_print), cell by cell over the axes either side reads (L §5.5)."""
    from .ask import Asker
    sw, bw = a.diff[2], a.diff[3]
    sides = {}
    asker0 = None
    for w in (sw, bw):
        if w == mid:
            x = None
        else:
            hit = sorted(s for s in chains if s is not None and w in chains[s])
            x = w if w in chains else (hit[0] if hit else None)
        r = realities[x]
        ra = [b for b in r.asks if b.id == aid]
        if not ra:
            # L §6.1: the reality is all its files; refcore loads one reality per stack, and the ask's text isn't
            # in the one that holds this side's stack
            return ['%s: refused: %s' % (aid, NotYet('a diff whose worlds (%s, %s) sit on different stacks, asked '
                                                     'where one of them is not loaded' % (sw, bw)).text())]
        asker = askers.get(x)
        if asker is None:
            asker = askers[x] = Asker(r)
        asker._diff_only = w
        asker._diff_side = None
        try:
            lines = asker.answer(ra[0])
        finally:
            asker._diff_only = None
        side = asker._diff_side
        if side is None or lines:
            # a side kept for the caller prints nothing; one that prints is refused, or a hole, as the line
            return lines
        sides[w] = side
        asker0 = asker0 or asker
    if sides[sw][0] == 'binds':
        # an ask-level for: each tuple's two sides combined, under the head naming it (L §5.18; item 17 of the
        # fourth turn: the tuple's own law date)
        out = []
        other = dict(sides[bw][1])
        for txt, s in sides[sw][1]:
            o = other.get(txt)
            if s[0] == 'line':
                out.extend(s[1])
                continue
            if o is None or o[0] == 'line':
                out.extend(o[1] if o is not None else ['%s%s: refused: %s' % (aid, txt, NotYet(
                    'a tuple of a diff over two stacks that one world binds and the other does not').text())])
                continue
            lines = cross_stack_cells(aid, a, {sw: s, bw: o}, sw, bw, asker0)
            out.extend(aid + txt + ln[len(aid):] if ln.startswith(aid) else ln for ln in lines)
        return out
    return cross_stack_cells(aid, a, sides, sw, bw, asker0)


def cross_stack_cells(aid, a, sides, sw, bw, asker0):
    """The two sides' cells of a diff over two stacks, printed as one diff."""
    from .ask import Coll
    axes = sorted(set(sides[sw][0]) | set(sides[bw][0]))
    cells = {}
    for c in asker0.combos(axes):
        d = dict(c)
        # a side's cell is the one at the options of the axes that side reads
        cell = {w: sides[w][1][tuple((ax, d[ax]) for ax in sides[w][0])] for w in (sw, bw)}
        coll = Coll()
        for w in (sw, bw):
            coll.merge(cell[w][1])
        cells[c] = ({sw: cell[sw][0][sw], bw: cell[bw][0][bw]}, coll, {sw: cell[sw][2][sw], bw: cell[bw][2][bw]},
                    cell[sw][3])
    return asker0.diff_print(a, axes, cells)


def cross_world_forks(realities):
    """L §5.5 (LOAD-FORKS at 64, counted at load) with L §5.18 Every clause stands on every form (tally 2.1.8 R13,
    #169-k): a diff's cells are read in its two worlds, so the axes it reaches are those it reaches in either; each
    world's own load counts its side only. The LoadError of the first base ask past 64 combinations, or None."""
    from .errors import LoadError
    base = realities.get(None)
    if base is None:
        return None
    for a in base.asks:
        dw = getattr(a, 'diff', None)
        if not dw:
            continue
        axes = set(getattr(a, '_axes', ()))
        for w in (dw[2], dw[3]):
            r = realities.get(w)
            if r is None:
                continue
            for b in r.asks:
                if b.id == a.id:
                    axes |= set(getattr(b, '_axes', ()))
        n = 1
        for ax in axes:
            n *= len(base.axes[ax].options)
        if n > 64:
            return LoadError('LOAD-FORKS', 'ask %s reaches %d axis combinations; the cap is 64' % (a.id, n), a.loc)
    return None


def run_worlds(heads, ids=None, loader=None, srcs=None, check=False):
    """A reality with scenarios (L §6.4): the base loads alone, and each scenario with the base and the scenarios it
    stacks on, so a load refusal in a scenario file refuses only that scenario and those over it.  Each ask is
    answered in the deepest world it names (its file's scenario, its `in`, diff's worlds, its scenario pins); the
    worlds below it are evaluated in the same reality with the higher layers hidden.  check: the same load, then
    OPERATIONS §2.3's lines (check_worlds) in place of the answers."""
    from .loader import load_texts
    from .ask import Asker, LoadAtRun, alone_line, emit_warnings
    from .errors import LoadError, Unspecified
    base = [(f, src) for f, src, h in heads if h is None]
    # all files of a reality declare one N (L §6.1): a base that agrees on a version with a scenario file on another
    # is the disagreement, not the base's version (tally 2.2.1 P50, the review's Q5)
    from .joint import header_tally
    from .lexer import split_lines as _sl
    def _tl(f, src):
        return header_tally(src if isinstance(src, list) else _sl(src, f))
    tb = set(_tl(f, src) for f, src in base)
    ta = set(_tl(f, src) for f, src, h in heads)
    if len(tb) == 1 and tb != {2} and len(ta) > 1:
        return ['refused: %s' % LoadError('LOAD-VERSION', 'files declare different tally versions').text()]
    scen = {}
    dup = set()
    first = {}
    for f, src, h in heads:
        if h is not None:
            if h[0] in scen:
                dup.add(h[0])
            scen[h[0]] = (f, src, h[1], h[2])
            # a scenario declared twice is placed by its first file (OPERATIONS §2.3, R20 clause 2; P12)
            first.setdefault(h[0], f)
    worlds = set(scen)
    if loader is None:
        loader = load_texts
    # the ids the scenarios' files declare, each with the first scenario by id: the base, whole without them, refuses
    # a read of one at load (L §6.4, tally 2.1.6, #75)
    elsewhere = {}
    for sid in sorted(scen, reverse=True):
        for name in declared_ids(scen[sid][1] if srcs is None else srcs[scen[sid][0]]):
            elsewhere[name] = sid
    # and the defs they give or replace a rule of: what such a def is, the run says (L §8.3 LOAD-TO)
    replaced = {('replaced', name): sid for sid in scen
                for name in replaced_ids(scen[sid][1] if srcs is None else srcs[scen[sid][0]])}
    elsewhere.update(replaced)
    m0, err = guarded(lambda: loader(base, worlds, elsewhere=elsewhere))
    if err is not None:
        # a base item or ask that names an item declared only in a scenario file (L §6.4, LOAD-SCENARIO)
        name = None
        if err.code == 'LOAD-NAME' and err.msg.startswith('unknown id '):
            name = err.msg[len('unknown id '):].split(' ')[0]
        elif err.code == 'LOAD-KEY' and err.msg.startswith('ambiguous key '):
            # an unknown bare name reads as a key literal
            name = err.msg[len('ambiguous key '):].split(' ')[0].rstrip(':')
        if name is not None:
            for sid in sorted(scen):
                if name in declared_ids(scen[sid][1] if srcs is None else srcs[scen[sid][0]]):
                    err = LoadError('LOAD-SCENARIO', '%s of scenario %s is read outside it' % (name, sid), err.loc)
                    break
        return ['refused: %s' % err.text()]
    mid = m0.header.id
    realities = {None: m0}
    errs = {}
    chains = {None: []}
    for sid in sorted(scen):
        chain = []
        w = sid
        e = None
        while w != mid:
            if w in chain:
                e = LoadError('LOAD-SCENARIO', 'over cycle or deeper than 4 (scenario %s)' % sid, scen[sid][3])
                break
            if w not in scen:
                e = LoadError('LOAD-SCENARIO', 'scenario %s is over %s, neither the model nor a scenario' % (
                    chain[-1] if chain else sid, w), scen[sid][3])
                break
            chain.append(w)
            w = scen[w][2]
        if e is None and len(chain) > 4:
            e = LoadError('LOAD-SCENARIO', 'over cycle or deeper than 4 (scenario %s)' % sid, scen[sid][3])
        if e is None and any(c in dup for c in chain):
            e = LoadError('LOAD-SCENARIO', 'scenario %s declared twice' % [c for c in chain if c in dup][0],
                          scen[sid][3])
        if e is None:
            files = base + [(scen[c][0], scen[c][1]) for c in reversed(chain)]
            r, e = guarded(lambda: loader(files, worlds, elsewhere=replaced))
            if e is None:
                realities[sid] = r
                chains[sid] = chain
        if e is not None:
            if getattr(e, 'base_file', False):
                return ['refused: %s' % e.text()]
            errs[sid] = e
    forks = cross_world_forks(realities)
    if forks is not None:
        return ['refused: %s' % forks.text()]
    # load's last check, a literal key at a literal stepped range (L §2.5, §8.4), on every reality before anything is
    # answered, in run as in check (L §8.3; tally 2.2.1, 229.2): the base's refusal is the run's one line, a
    # scenario's refuses that scenario (L §6.4)
    from .evaluate import Engine
    _, err = guarded(lambda: Engine(m0).check_range_lits())
    if err is not None:
        return ['refused: %s' % err.text()]
    for sid in sorted(k for k in realities if k is not None):
        r = realities[sid]
        _, err = guarded(lambda: Engine(r).check_range_lits())
        if err is not None:
            errs[sid] = err
            del realities[sid]
    # a scenario file that doesn't load refuses that scenario and those over it, with its message (OPERATIONS §2.1;
    # tally 2.2.1, 236.3: a scenario's own refusal, LOAD-WORLD among them, is found loading its own stack only)
    for sid in sorted(k for k in realities if k is not None):
        below = [c for c in chains.get(sid, ())[1:] if c in errs]
        if below:
            errs[sid] = errs[below[0]]
            del realities[sid]
    if check:
        return check_worlds(scen, realities, errs, first)
    if ids:
        # E §11 (tally 2.1.3, issue #58): after load (the base's refusal has printed above; a scenario's refuses only
        # that scenario, L §8), the first id of the request that names no ask of any world, no member's ask (L §6.1)
        # and no ask of a scenario file whose load was refused (that ask exists, refused with its scenario) refuses
        # the request: its one line, nothing else. Was skipped silently, and a member's a.q crashed
        from .ask import knows_ask, req_ask
        known = set(a.id for r in realities.values() for a in list(r.asks) + list(getattr(r, 'asks_alone', ())))
        for sid in errs:
            known |= declared_asks(scen[sid][1] if srcs is None else srcs[scen[sid][0]])
        for i in ids:
            if i not in known and not knows_ask(m0, i):
                return ['refused: %s' % req_ask(i).text()]
    # the asks: the base's from the base, a scenario's from its own reality
    # L §6.4 Its items: "Two scenarios over one base never meet, so each may declare an id the other declares": an
    # ask is known by its id and the file's world
    asks = {}
    for a in m0.asks:
        asks[(a.id, '')] = (a, None)
    # L §6.4, §8.3 (GD-18): an ask whose world isn't loaded is refused alone (LOAD-SCENARIO), in a reality with
    # scenarios as in a plain one. tally 2.1.6 (issues #73, #62): refcore 2.1.5 left these out here, so they printed
    # nothing
    for a in getattr(m0, 'asks_alone', ()):
        asks[(a.id, '')] = (a, None)
    for sid, r in realities.items():
        if sid is None:
            continue
        for a in list(r.asks) + list(getattr(r, 'asks_alone', ())):
            # a scenario file's own ask refused alone prints its line as the base's does (OPERATIONS §2.1; 229.1)
            if getattr(a, '_scen', None) == sid:
                asks[(a.id, sid)] = (a, sid)
    # asks of one id by full path, then line (OPERATIONS §2.3, L §8.3; R20 clause 2)
    keyed = sorted(asks, key=lambda k: (k[0], place_key(asks[k][0])))
    # the refused scenarios' lines, once, before every result, in check's order (OPERATIONS §2.1; R20 clause 1)
    out = ['scenario %s: refused: %s' % (sid, errs[sid].text()) for sid in sorted(errs, key=lambda s: (first[s], s))]
    head = len(out)
    askers = {}
    members = getattr(m0, 'joint_members', None) or {}
    if ids:
        order = []
        for i in ids:
            if '.' in i and i.split('.', 1)[0] in members:
                order.append(i)      # a member's ask a.q (L §6.1), answered by the member alone
            else:
                order.extend(k for k in keyed if k[0] == i)
    else:
        order = keyed
    try:
        clock_check(order, asks, errs, scen, chains, m0, mid)
    except TallyError as e:
        # the request's one result (E §11)
        return ['refused: %s' % e.text()]
    for akey in order:
        new_ask()
        if isinstance(akey, str):
            asker = askers.get(None)
            if asker is None:
                asker = askers[None] = Asker(m0)
            out.extend(asker.member_ask(akey))
            continue
        aid = akey[0]
        a, sf = asks[akey]
        if getattr(a, 'refused_alone', None) is not None:
            out.append(alone_line(a))
            continue
        need = set()
        if sf is not None:
            need.add(sf)
        if a.world is not None and a.world != mid:
            need.add(a.world)
        if a.form == 'diff':
            need |= set(w for w in a.diff[2:] if w != mid)
        for p in a.pins:
            if p.kind == 'scenario' and p.id != mid:
                need.add(p.id)
        # `x as if {scenario s}` is x in s (L §6.4 Asking): in the ask's line or a def it reaches
        need |= set(w for w in asif_worlds(m0, a) if w != mid and w in scen)
        if any(w in errs for w in need):
            w = sorted(w for w in need if w in errs)[0]
            out.append('%s: refused: %s' % (aid, errs[w].text()))
            continue
        x = None
        ok = True
        cross = None
        if need:
            cands = [w for w in need if need <= set(chains.get(w, ()))]
            if not cands and a.form == 'diff' and sf is None:
                # L §5.18 "diff(e) in S against B: e evaluated in world S and in world B"; L §6.1 the reality is all
                # its files: each side in the reality that holds its stack (writer 5's T-96, stated)
                out.extend(cross_stack_diff(aid, a, realities, chains, askers, mid))
                continue
            if not cands:
                # L §5.18: "an ask is checked and answered only in the worlds its line is evaluated in (its in, both
                # worlds of a diff, each as if {scenario s} in it)": the line in the reality of its own world, each as
                # if {scenario s} of another stack in the reality that holds s (Engine.e_asif)
                own = sf if sf is not None else (a.world if a.world is not None and a.world != mid else None)
                for p in a.pins:
                    if p.kind == 'scenario':
                        own = None if p.id == mid else p.id
                cands = [own]
                if own not in realities:
                    out.append('%s: refused: %s' % (aid, NotYet('an ask whose worlds (%s) are on different stacks '
                                                                'of scenarios' % ', '.join(sorted(need))).text()))
                    continue
                cross = make_cross(aid, sf, realities, chains)
            x = cands[0]
        r = realities[x]
        ra = [b for b in r.asks if b.id == aid and getattr(b, '_scen', None) == sf] or \
            [b for b in r.asks if b.id == aid]
        ra = ra[0]
        asker = askers.get(x)
        if asker is None:
            asker = askers[x] = Asker(r)
        asker.cross = cross
        try:
            out.extend(asker.answer(ra))
        except LoadAtRun as lx:
            if x is None:
                return ['refused: %s' % lx.err.text()]
            out.append('%s: refused: %s' % (aid, lx.err.text()))
    warned = load_warned(realities)
    seen = set(warned)
    lifted = []
    if None in askers:
        # a member's ask's run-level lines: its scenarios' with the run's, before every result; its walk's
        # warnings with the run's (L §6.1, R20 clause 3)
        out[head:head] = [l for l in askers[None].level if l not in out[:head]]
        lifted = askers[None].lifted_warnings()
    for x in [None] + sorted(k for k in askers if k is not None):
        if x not in askers:
            continue
        for code, msg in list(askers[x].walk_warnings) + (lifted if x is None else []):
            if (code, msg) not in seen:
                seen.add((code, msg))
                warned.append((code, msg))
    return emit_warnings(out, warned)


def load_warned(realities):
    """The warnings the load of a reality with scenarios decides (WARN-UNREAD, L §8.5), each once: the base's, then
    each scenario's by id; run_worlds adds the walks' after them, check_worlds prints them alone."""
    seen = set()

    def unread_everywhere(msg):
        # WARN-UNREAD is decided on the item graph of the reality, scenario files included: a source that only a
        # scenario's version cites is cited (L §5.2 "a source that no version cites"), an item only a scenario reads
        # is read (L §8.5): kept only where every reality that declares the item warns it
        ws = msg.split(' ')
        if len(ws) < 2:
            return True
        kind, iid = ws[0], ws[1]
        for r in realities.values():
            table = {'source': getattr(r, 'sources', {}), 'input': r.inputs, 'def': r.defs,
                     'place': r.places}.get(kind)
            if table is None:
                return True
            if iid in table and ('WARN-UNREAD', msg) not in r.warnings:
                return False
        return True
    warned = []
    for x in [None] + sorted(k for k in realities if k is not None):
        for code, msg in realities[x].warnings:
            if code == 'WARN-UNREAD' and not unread_everywhere(msg):
                continue
            if (code, msg) not in seen:
                seen.add((code, msg))
                warned.append((code, msg))
    return warned


def check_worlds(scen, realities, errs, first=None):
    """`check` (OPERATIONS §2.3) on a reality with scenarios, once run_worlds has loaded the base (its refusal has
    printed as run prints it) and each scenario: each refused scenario file's `scenario <s>: refused: …` line in the
    order of the files' full paths (E §3.1 step 1), then each ask refused alone by id (alone_line), the base's and a
    scenario file's own, then the warnings load decides (load_warned); `ok` alone first when nothing is refused.
    Load's last check (a literal key at a literal stepped range, L §2.5, §8.4), which run makes when an ask is
    answered, is made here on every reality: the base's refusal is the run's one line, a scenario's refuses that
    scenario (L §6.4)."""
    from .ask import alone_line, emit_warnings
    realities = dict(realities)
    errs = dict(errs)
    m0 = realities[None]
    first = first or {}
    out = ['scenario %s: refused: %s' % (sid, errs[sid].text())
           for sid in sorted(errs, key=lambda s: (first.get(s, scen[s][0]), s))]
    alone = {}
    for a in getattr(m0, 'asks_alone', ()):
        alone[(a.id, '')] = a
    for sid, r in realities.items():
        if sid is None:
            continue
        for a in getattr(r, 'asks_alone', ()):
            if getattr(a, '_scen', None) == sid:
                alone[(a.id, sid)] = a
    # by id, then full path, then line (OPERATIONS §2.3; R20 clause 2, P5)
    out.extend(alone_line(alone[k]) for k in sorted(alone, key=lambda k: (k[0], place_key(alone[k]))))
    return emit_warnings(out or ['ok'], load_warned(realities))


def clock_check(order, asks, errs, scen, chains, m0, mid):
    """E §11 REQ-CLOCK on a reality with scenarios: each ask load left standing (not refused alone, its worlds
    loaded; 233.5) whose literal cut is after `on` refuses the request, before any ask is answered (233.4); a
    member's against its member's `on` (233.3)."""
    from .ask import req_clock, member_ask_node
    for akey in order:
        if isinstance(akey, str):
            hit = member_ask_node(m0, akey)
            if hit is not None and getattr(hit[1], 'refused_alone', None) is None:
                req_clock(hit[0], hit[1])
            continue
        a, sf = asks[akey]
        if getattr(a, 'refused_alone', None) is not None:
            continue
        need = set([sf]) if sf is not None else set()
        if a.world is not None and a.world != mid:
            need.add(a.world)
        if a.form == 'diff':
            need |= set(w for w in a.diff[2:] if w != mid)
        need |= set(p.id for p in a.pins if p.kind == 'scenario' and p.id != mid)
        need |= set(w for w in asif_worlds(m0, a) if w != mid and w in scen)
        if any(w in errs for w in need):
            continue
        req_clock(m0, a)


def make_cross(aid, sf, realities, chains):
    """An ask's evaluator of an `as if {scenario s}` whose s sits on another stack of scenarios (L §6.4, §5.18): the
    same node of the same ask line, in the reality that holds s."""
    from .evaluate import Engine
    engines = {}

    def holder(w):
        if w in chains:
            return w
        hit = sorted(s for s in chains if s is not None and w in chains[s])
        return hit[0] if hit else None

    def cross(eng, n, env, ctx):
        w = [p.id for p in n.pins if p.kind == 'scenario'][-1]
        x = holder(w)
        r = realities.get(x)
        ra = [b for b in r.asks if b.id == aid and getattr(b, '_scen', None) == sf] if r is not None else []
        if not ra:
            raise NotYet('an as if {scenario %s} of an ask whose line the reality holding %s doesn\'t load (an ask in '
                         'a scenario file of another stack)' % (w, w))
        path = node_path(eng.cross_ask, n)
        if path is None:
            raise NotYet('an as if {scenario %s} reached through a def from another stack' % w)
        n2 = follow_path(ra[0], path)
        e2 = engines.get(x)
        if e2 is None:
            e2 = engines[x] = Engine(r)
            e2.check_range_lits()
            e2.cross = cross
            e2.cross_ask = ra[0]
        e2.ask_K = getattr(eng, 'ask_K', None)
        e2.ask_paths = getattr(eng, 'ask_paths', None)
        return e2.ev(n2, env, ctx)
    return cross


def node_path(root, target):
    """The steps (field, index) from root to the node target, or None."""
    from .node import Node
    stack = [(root, [])]
    while stack:
        n, path = stack.pop()
        if n is target:
            return path
        if isinstance(n, Node):
            for a in sorted(n.__dict__):
                if a == 'loc' or a.startswith('_'):
                    continue
                stack.append((n.__dict__[a], path + [a]))
        elif isinstance(n, (list, tuple)):
            for i, x in enumerate(n):
                stack.append((x, path + [i]))
    return None


def follow_path(root, path):
    n = root
    for step in path:
        n = n.__dict__[step] if isinstance(step, str) else n[step]
    return n


def asif_worlds(m, a):
    """The scenarios an ask names in an `as if {scenario s}`, in its line or in a def it reaches (the item graph)."""
    from .node import walk
    out = set()

    def scan(node):
        if node is None:
            return
        for x in walk(node):
            if getattr(x, 'k', None) == 'asif':
                for p in x.pins or ():
                    if getattr(p, 'kind', None) == 'scenario':
                        out.add(p.id)
    scan(a)
    ch = getattr(m, 'checker', None)
    if ch is None:
        return out
    seen = set()
    stack = [('ask', a.id)]
    while stack:
        x = stack.pop()
        if x in seen:
            continue
        seen.add(x)
        if x[0] == 'def' and x[1] in m.defs:
            d = m.defs[x[1]]
            scan(getattr(d, 'decl', None))
        stack.extend(ch.edges.get(x, {}).keys())
    return out


def declared_ids(src):
    """The ids a file's sections declare (the word after the section keyword), for naming a refusal."""
    out = set()
    for line in src.split('\n'):
        ws = line.split()
        if len(ws) >= 2 and not line.startswith((' ', '\t')) and ws[0] in (
                'def', 'input', 'band', 'fill', 'move', 'place', 'kind', 'index', 'unit', 'axis', 'source',
                'version'):
            out.add(ws[1].split('[')[0].split(':')[0].split('(')[0])
    return out


def replaced_ids(src):
    """The names in a scenario file's `replace rule d.r` and `given d`, read from its text."""
    import re
    hits = re.findall(r'^\s+(?:replace\s+rule|given)\s+([a-z]\w*(?:\.\w+)*)', src, re.M)
    return set(x for h in hits for x in h.split('.'))


def declared_asks(src):
    """The ids of the asks a file declares (`ask <id>:` at the start of a line, as joint.py reads a member's scenario
    files), read from its text: a scenario file whose load was refused still declares them (E §11 `REQ-ASK`)."""
    import re
    return set(re.findall(r'^ask ([a-z][a-z0-9_]*)\s*:', src, re.M))


def run_one(texts, ids=None, members=None, check=False):
    """A model with no scenario file: load, then its asks answered (Asker.run), or with check OPERATIONS §2.3's lines
    (Asker.load_check), each refusal through the same handlers."""
    from .loader import load_texts
    from .ask import Asker
    try:
        m = load_texts(texts, members=members)
    except TallyError as e:
        return ['refused: %s' % e.text()]
    except RecursionError:
        return ['refused: REFCORE-NOT-YET nesting deeper than this interpreter\'s stack']
    except Exception as e:
        # nothing may crash: an input this interpreter can't handle is a refusal
        if os.environ.get('REFCORE_DEBUG'):
            raise
        return ['refused: REFCORE-NOT-YET an input this interpreter can\'t handle (%s: %s)' % (type(e).__name__, e)]
    try:
        return Asker(m).load_check() if check else Asker(m).run(ids)
    except TallyError as e:
        return ['refused: %s' % e.text()]
    except Exception as e:
        if os.environ.get('REFCORE_DEBUG'):
            raise
        return ['refused: REFCORE-NOT-YET an input this interpreter can\'t handle (%s: %s)' % (type(e).__name__, e)]


def read_files(pairs):
    """[(path, name)] -> ([(name, source)], None), or (None, the refusal's line).  L §8.3 Which refusal prints (tally
    2.1.1): load reads every file before it splits any into tokens, the files in the order of their full paths
    (code point); the first path that doesn't exist is refused (LOAD-PATH), as the first file that isn't UTF-8 is
    (LOAD-PARSE), each named as the run is given it."""
    texts = []
    for f, name in sorted(pairs):
        if not os.path.exists(f):
            return None, 'refused: LOAD-PATH %s doesn\'t exist' % f
        with open(f, 'rb') as fh:
            raw = fh.read()
        try:
            texts.append((name, raw.decode('utf-8')))
        except UnicodeDecodeError:
            return None, 'refused: LOAD-PARSE cannot parse: file is not UTF-8 (%s)' % f
    return texts, None


def run_paths(paths, ids=None, options=None):
    from .loader import collect
    texts, refused = read_files([(f, f) for f in collect(paths)])
    if refused is not None:
        return [refused]
    return run_texts(texts, ids, options)


def reprint_paths(paths, options=None):
    """`reprint` (tally 2.1.3, issue #60): a loose file named as `run` names it, the path as given; a directory's files
    relative to the directory given (INTERFACE gap I-3). The files are read, printed and hashed in the order of their
    full paths, compared by code point (L §8.3, E §3.1 step 1), as `run` takes them (read_files): they were named by
    their base names and printed and hashed in the order of those."""
    from .loader import collect
    pairs = []
    for a in paths:
        for f in collect([a]):
            pairs.append((f, os.path.relpath(f, a).replace(os.sep, '/') if os.path.isdir(a) else f))
    texts, refused = read_files(pairs)
    if refused is not None:
        return [refused]
    by_name = dict((name, f) for f, name in pairs)
    return reprint_lines(texts, ordered=True, run_as=[(by_name[n], src) for n, src in texts], options=options)


def command_lines(argv):
    """The lines `run`, `reprint` or `check` prints (argv as main takes it, a usage error excluded; testrun's
    `=== options disk` calls it too).  `check` reads its words as `run` does (OPERATIONS §2.3: inputs as run's)."""
    if argv[0] == 'reprint':
        # --pin=bytes is read as run reads it (OPERATIONS §2.2: "Inputs. As run"; tally 2.2.1 P50, B3)
        return reprint_paths([a for a in argv[1:] if a != '--pin=bytes'],
                             {'pin': 'bytes'} if '--pin=bytes' in argv[1:] else None)
    paths = []
    ids = []
    mode = 'paths'
    options = {'check': '1'} if argv[0] == 'check' else {}
    for a in argv[1:]:
        if a == '--ask':
            mode = 'ask'
        elif a == '--pin=bytes':
            # --pin=bytes: a use line's sha256 over the member's bytes, not its canonical text (E §3.1 step 1)
            options['pin'] = 'bytes'
        elif mode == 'ask':
            ids.append(a)
        else:
            paths.append(a)
    return run_paths(paths, ids or None, options)


def big_stack(fn):
    """Run fn in a thread with a large stack (deep recurrences)."""
    sys.setrecursionlimit(200000)
    threading.stack_size(512 * 1024 * 1024)
    box = {}

    def target():
        try:
            box['v'] = fn()
        except BaseException as e:  # re-raised in the caller
            box['e'] = e
    t = threading.Thread(target=target)
    t.start()
    t.join()
    if 'e' in box:
        raise box['e']
    return box['v']


# the options each command takes (OPERATIONS §2: `--ask` is run's, `--pin=bytes` all three's; tally 2.2.1 S-usage)
OPTIONS = {'run': ('--ask', '--pin=bytes'), 'check': ('--pin=bytes',), 'reprint': ('--pin=bytes',)}


def usage_error(argv):
    """No command, an unknown one, or an option, a word that starts with `--`, that the command doesn't take
    (OPERATIONS §2 For all three; tally 2.2.1 S-usage): exit 2. refcore's own `test` takes its names as they come."""
    if not argv or argv[0] not in ('run', 'test', 'reprint', 'check'):
        return True
    if argv[0] == 'test':
        return False
    if any(a.startswith('--') and a not in OPTIONS[argv[0]] for a in argv[1:]):
        return True
    # a missing operand (OPERATIONS §2 For all three; tally 2.3.1 S12, N245.11, N245.12): no path, or `--ask` with no
    # id after it
    words = argv[1:]
    paths = [a for i, a in enumerate(words) if not a.startswith('--') and '--ask' not in words[:i]]
    if not paths:
        return True
    return '--ask' in words and not [a for a in words[words.index('--ask') + 1:] if not a.startswith('--')]


def exit_code(command, lines):
    """OPERATIONS §2: `run` and `reprint` exit 1 when the first line is a refusal, else 0; `check`'s exit is its own
    (§2.3): 0 only when the first line is `ok`, else 1."""
    if command == 'check':
        return 0 if lines and lines[0] == 'ok' else 1
    return 1 if lines and lines[0].startswith('refused: ') else 0


def command(argv):
    """(the lines printed, the exit code) of `run`, `reprint` or `check`, or of a usage error (the usage text, 2)."""
    if usage_error(argv):
        return __doc__.split('\n'), 2
    lines = command_lines(argv)
    return lines, exit_code(argv[0], lines)


def main(argv):
    if argv and argv[0] == 'test' and not usage_error(argv):
        from .testrun import run_tests
        return big_stack(lambda: run_tests(argv[1:]))
    # check loads as run loads, on the same stack
    lines, code = big_stack(lambda: command(argv)) if argv and argv[0] in ('run', 'check') else command(argv)
    for l in lines:
        print(l)
    return code
