"""launch: start one role session for a coordinator, in a titled Orca terminal tab or, by
exception, headless in the background; wait for it and read its result; close its tab; make
a run's worktree (the retro after M0, decision 4; the Orca study, 2026-11-25; tabs by
default, the user, 2026-12-21; the skill engine-coordinator).

    engine/tools/launch ROLE PROMPT-FILE WORKTREE --ids FILE [--job J] [--effort E]
                        [--model M] [--resume ID] [--headless [--max-usd N]] [--dry-run]
    engine/tools/launch --wait ID --ids FILE      until its turn ends: its result and its cost
    engine/tools/launch --close ID --ids FILE     its tab, by the session that opened it
    engine/tools/launch --worktree BRANCH [--base REF]
    engine/tools/launch --exec SPEC-FILE          the Orca tab's half (launch writes SPEC-FILE)
    engine/tools/launch --jobs

The Orca form, the default, opens a terminal tab titled `<run> · <job> · <n>` (the run is
the ids file's folder, n the session's place among that job's lines) in WORKTREE:

    orca terminal create --worktree path:WORKTREE --title "<title>" \\
      --command "<this tool> --exec <ids file's folder>/out/<id>.<n>.spec.json"

and `--exec` sets this environment and replaces itself with an interactive session:

    CARGO_BUILD_JOBS=6 NEXTEST_TEST_THREADS=6 TALLY_ROLE=ROLE TALLY_TURN_LOG=<turns> \\
      nice -n 10 claude --model M --effort E --permission-mode auto \\
      --add-dir <main>/tmp/active -n "<title>" --session-id <a new id> "<the prompt>"

(auto mode: the user, 2026-11-26, "always start sessions in AUTO mode!"; a tab in the
default mode sat on an approval for seven hours). It carries the caller's CLAUDE_CONFIG_DIR
too: Orca's worktrees lie outside the folder whose direnv sets it, and under another config
folder a session has other memory and settings. An interactive session took 14.4 k more
tokens a call than a headless one (2026-11-25); the user wants every session in sight
(2026-12-21).

The headless form (`--headless`) runs `claude -p "<the prompt>" … --output-format json` with
the same environment, detached, its JSON answer in <ids file's folder>/out/<id>.<n>.json and
its errors beside it. launch takes it by itself, and says so, when `orca status` fails
(`TALLY_ORCA` names another binary, for guard-test). `--max-usd` needs it: Claude Code's
budget stop works only with `-p`.

Either way the disk floor, the job table and the ids line come first; <ids file's
folder>/out/<id>.run.json records the launch (its form and time, the tab, the session that
opened it); and the Stop hook appends one line to <turns> (<ids file's folder>/turns.log)
when a turn ends (`engine/tools/stop-check`).

`--wait ID` returns once the turn log holds a turn's end since the session's last launch (0),
or its process is gone without one (1). It prints which, the session's cost so far and its
last message from its transcript, and the longest one too when the last is a short
afterthought (#221). Run it in the background: its exit is the news.

`--close ID` closes the tab of a session whose turn has ended or whose process is gone (one
opened less than a minute ago is still starting), for the session that opened it alone
(CLAUDE_CODE_SESSION_ID, recorded at the launch); the guard
refuses the lead a raw `orca terminal close`. `--resume` refuses a session that still runs,
since two processes would write one transcript: close its tab first.

`--worktree BRANCH` makes the new branch BRANCH, from REF (origin/master, fetched first), in
a worktree of its own through `orca worktree create`, its setup skipped, so Orca lists it;
when Orca doesn't answer, `git worktree add` makes it in `trop-worktrees/` beside the main
checkout, and a line says so. `engine/tools/worktree-done` removes either.

CARGO_INCREMENTAL is left out, the caller's too, so `check` chooses: incremental for
`quick`, `commit` and `fences`, not for `full` (R-82). M0's launches set it to 0, which kept
a builder's `check quick` at about 104 s after an edit against 37 s incremental (the process
step after tally 2.3, 2026-11-22; about 2.7 GB of caches a worktree).
The session id is fixed in advance (`--session-id`), so it is in the ids file before the
session starts; `--resume ID` answers that session instead, under the same id.

The model and the effort come from the session's job (`--job J`; `--jobs` prints the
table), which engine/PLAYBOOK.md decides (D2, D3) and guard-test holds equal to its table.
With no `--job` a role runs its default job: build the builder, tests T, rules a rules
step, spec the spec writer, lead a coordinator. `--model` and `--effort` override the job,
for a pick the coordinator logs; `--max-usd N` passes Claude Code's `--max-budget-usd N`, a
stop on a runaway session (its own estimate, at list price). The ids file's line is
`<id> <role> <job> <model>`, and the title after them in the Orca form; `usage` reads the
id.

It refuses:
  - outside the lead role and app work (the master), which are the coordinators;
  - a role the guard doesn't know, a job that isn't in the table or isn't that role's, a
    model id that isn't in MODELS (the master once sent a stale one, 2026-11-15), a
    missing prompt file, a worktree that isn't a checkout of this repo;
  - when fewer than 30 GB are free on the worktree's disk (a full disk lost M0 a builder
    turn);
  - `--exec` of a file that isn't a spec this tool wrote: under a run's `out/` folder in
    the main checkout's `tmp/`, a `nice -n 10 claude` command, only the environment above.
It warns when two heavy jobs already run (cargo builds and tests, or launched sessions:
`claude -p`, a terminal titled with a job, or a session the ids file names but a
coordinator's): the Mac takes two at most. `--dry-run` prints the command and the checks,
and starts nothing.
"""

import datetime
import json
import os
import re
import shlex
import shutil
import subprocess
import sys
import time
import uuid

TOOLS = os.path.dirname(os.path.realpath(__file__))
sys.path.insert(0, TOOLS)
import usage  # noqa: E402  where the transcripts are, and what a call costs

ROLES = ("build", "tests", "rules", "spec", "lead")
# The ids the installed Claude Code knows (2.1.354 ran Opus 5.6 on 2026-12-21); a new model
# is a rules step that adds its id here, its prices to `usage`, and its jobs below. The jobs
# run on the first; the other two are for an explicit `--model`.
OPUS, OPUS_55, FABLE = "claude-opus-5-6", "claude-opus-5-5", "claude-fable-5-2"
MODELS = (OPUS, OPUS_55, FABLE)
EFFORTS = ("low", "medium", "high", "xhigh", "max")
# job: (role, model, effort), as engine/PLAYBOOK.md's table (D2, D3) has it: every job on
# Opus 5.6 (the user, 2026-12-21); Fable only when the user asks for it for a named task.
JOBS = {
    "builder": ("build", OPUS, "xhigh"),
    "tests": ("tests", OPUS, "xhigh"),
    "rules-step": ("rules", OPUS, "high"),
    "study": ("rules", OPUS, "high"),
    "spec-writer": ("spec", OPUS, "high"),
    "planner": ("spec", OPUS, "xhigh"),
    "critic": ("spec", OPUS, "high"),
    "paper-check": ("spec", OPUS, "high"),
    "coordinator": ("lead", OPUS, "high"),
    "round-lead": ("lead", OPUS, "high"),
    "group-review": ("lead", OPUS, "high"),
    "fix-review": ("lead", OPUS, "high"),
    "gate": ("lead", OPUS, "xhigh"),
    "gate-review": ("lead", OPUS, "high"),
}
DEFAULT_JOB = {"build": "builder", "tests": "tests", "rules": "rules-step", "spec": "spec-writer", "lead": "coordinator"}
# the coordinators' own sessions, which aren't heavy jobs
COORDINATORS = ("coordinator", "round-lead")
MIN_FREE_GB = 30
ENV = {"CARGO_BUILD_JOBS": "6", "NEXTEST_TEST_THREADS": "6"}
AUTO = ("--permission-mode", "auto")  # the Orca form's interactive session; `-p` doesn't prompt
LEFT_TO_CHECK = ("TALLY_ROLE", "CARGO_INCREMENTAL")  # the role is set here; check picks incremental
TURNS = "TALLY_TURN_LOG"
SPEC_ENV = (*ENV, "TALLY_ROLE", TURNS)
CONFIG = "CLAUDE_CONFIG_DIR"  # in the spec too, when the caller has one
OPENER = "CLAUDE_CODE_SESSION_ID"  # Claude Code sets it for the commands a session runs
HEAVY = ("cargo build", "cargo test", "cargo nextest", "cargo clippy", "cargo fuzz", "cargo mutants", "cargo-nextest",
         "cargo-mutants", "cargo-fuzz", "claude -p")
# an interactive session launched here: its title `-n <run> · <job> · <n>`, or its id
CLAUDE = re.compile(r"(?:^|/)claude\s")
TITLE = re.compile(r"\s-n\s+\S+ · ([\w-]+) · \S+")
SESSION = re.compile(r"--(?:session-id|resume)\s+([0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})")
ORCA_TIMEOUT = 30
CREATE_TIMEOUT = 300  # a whole checkout made, or removed
POLL = 5  # seconds between two looks of --wait
STARTING = 60  # seconds a new tab may take to start its process
AFTERTHOUGHT = 200  # characters: a last message under this may not be the report (#221)


class Refused(Exception):
    """A refusal, with its reason."""


def common_dir(folder):
    r = subprocess.run(["git", "-C", folder, "rev-parse", "--path-format=absolute", "--git-common-dir"],
                       capture_output=True, text=True, check=False)
    if r.returncode != 0:
        raise Refused(f"{folder} isn't a git checkout")
    return os.path.realpath(r.stdout.strip())


def main_checkout(worktree):
    """The main checkout of the repo `worktree` belongs to, which must be this tool's."""
    common = common_dir(worktree)
    if common != common_dir(TOOLS):
        raise Refused(f"{worktree} is a checkout of another repo")
    if os.path.basename(common) != ".git":
        raise Refused(f"{worktree}'s git folder {common} isn't a main checkout's .git")
    return os.path.dirname(common)


def ids_lines(ids):
    if not os.path.isfile(ids):
        return []
    with open(ids, encoding="utf-8") as f:
        return [line.split() for line in f if line.strip()]


def heavy_jobs(lines=()):
    """The heavy jobs running now: a cargo build or test, a headless session, an interactive
    one by its title or by an id of the ids file that isn't a coordinator's."""
    known = {w[0] for w in lines if len(w) < 3 or w[2] not in COORDINATORS}
    r = subprocess.run(["ps", "-axo", "command"], capture_output=True, text=True, check=False)
    found = []
    for line in r.stdout.splitlines()[1:]:
        cmd = line.strip()
        title = TITLE.search(cmd)
        if any(h in cmd for h in HEAVY) or CLAUDE.search(cmd) and (
                title and title.group(1) in JOBS or any(s in known for s in SESSION.findall(cmd))):
            found.append(cmd[:120])
    return found


def parse(argv):
    opts = {"--effort": None, "--model": None, "--resume": None, "--ids": None, "--job": None, "--max-usd": None}
    flags, words = {"--dry-run": False, "--headless": False}, []
    it = iter(argv)
    for a in it:
        if a in flags:
            flags[a] = True
        elif a in opts:
            opts[a] = next(it, None)
            if opts[a] is None:
                raise Refused(f"{a} needs a value")
        elif a.startswith("--") and a.partition("=")[0] in opts:
            opts[a.partition("=")[0]] = a.partition("=")[2]
        elif a.startswith("-"):
            raise Refused(f"unknown option {a}")
        else:
            words.append(a)
    if len(words) != 3 or not opts["--ids"]:
        raise Refused("usage: engine/tools/launch ROLE PROMPT-FILE WORKTREE --ids FILE [--job J] [--effort E] [--model M] "
                      "[--resume ID] [--headless [--max-usd N]] [--dry-run]")
    if opts["--max-usd"] and not flags["--headless"]:
        raise Refused("--max-usd needs the headless form (--headless): Claude Code's --max-budget-usd works only with -p")
    return words, opts, flags


def settings(role, opts):
    """The job, the model and the effort of this launch, and what it overrides of its job."""
    job = opts["--job"] or DEFAULT_JOB[role]
    if job not in JOBS:
        raise Refused(f"{job!r} isn't a job ({', '.join(JOBS)})")
    job_role, job_model, job_effort = JOBS[job]
    if job_role != role:
        raise Refused(f"the job {job} runs in the {job_role} role, not {role}")
    model, effort = opts["--model"] or job_model, opts["--effort"] or job_effort
    if model not in MODELS:
        raise Refused(f"{model!r} isn't a model id this tool knows ({', '.join(MODELS)}): check the installed Claude Code "
                      "before naming another, and add it in a rules step")
    if effort not in EFFORTS:
        raise Refused(f"{effort!r} isn't an effort ({', '.join(EFFORTS)})")
    over = [f"{what} {mine} for {its}" for what, mine, its in (("model", model, job_model), ("effort", effort, job_effort))
            if mine != its]
    return job, model, effort, over


def max_usd(text):
    try:
        usd = float(text)
    except ValueError:
        usd = 0.0
    if not 0 < usd < 100000:
        raise Refused(f"--max-usd {text!r} isn't an amount in dollars")
    return f"{usd:g}"


def orca_answers(env):
    """Whether Orca's CLI answers (`orca status`), and why not when it doesn't."""
    try:
        r = subprocess.run([env.get("TALLY_ORCA") or "orca", "status", "--json"], capture_output=True, text=True, env=env,
                           timeout=ORCA_TIMEOUT, check=False)
    except (OSError, subprocess.TimeoutExpired) as e:
        return False, str(e)
    try:
        result = json.loads(r.stdout)["result"]
        up = bool(result["app"]["running"]) and bool(result["runtime"]["reachable"])
    except (ValueError, KeyError, TypeError):
        up = False
    return r.returncode == 0 and up, (r.stderr or r.stdout).strip()[:200]


def ask_orca(env, timeout, *args):
    """The result of `orca <args> --json`, or a refusal with what it said."""
    what = f"`orca {' '.join(args[:2])}` failed"
    try:
        r = subprocess.run([env.get("TALLY_ORCA") or "orca", *args, "--json"], capture_output=True, text=True, env=env,
                           timeout=timeout, check=False)
    except (OSError, subprocess.TimeoutExpired) as e:
        raise Refused(f"{what} ({e})") from e
    try:
        answer = json.loads(r.stdout)
        result = answer["result"] if answer["ok"] else None
    except (ValueError, KeyError, TypeError):
        result = None
    if r.returncode != 0 or not isinstance(result, dict):
        raise Refused(f"{what} (exit {r.returncode}: {(r.stderr or r.stdout).strip()[:300]})")
    return result


def title_of(ids, lines, job, sid):
    """`<run> · <job> · <n>`: the run is the ids file's folder; n the session's place among
    that job's lines, a new session's the next."""
    run = os.path.basename(os.path.dirname(ids))
    mine = [w[0] for w in lines if len(w) > 2 and w[2] == job]
    n = mine.index(sid) + 1 if sid in mine else len(mine) + 1
    return f"{run} · {job} · {n}"


def config_folder(path):
    """Whether `path` is one of the home folder's Claude Code config folders."""
    return os.path.dirname(path) == os.path.expanduser("~") and os.path.basename(path).startswith(".claude")


def launch(argv, env_in):
    if argv == ["--jobs"]:
        for job, (job_role, model, effort) in JOBS.items():
            print(f"{job} {job_role} {model} {effort}")
        return 0
    me = env_in.get("TALLY_ROLE") or "unset"
    if me not in ("lead", "unset"):
        raise Refused(f"only a coordinator (the lead role, or app work) launches sessions, and this is {me}")
    if argv[:1] == ["--exec"]:
        return run_spec(argv[1:], env_in)
    if argv[:1] == ["--worktree"]:
        return new_worktree(argv[1:], env_in)
    if argv[:1] == ["--wait"]:
        return wait(*one_session(argv))
    if argv[:1] == ["--close"]:
        return close(*one_session(argv), env_in)
    words, opts, flags = parse(argv)
    dry = flags["--dry-run"]
    role, prompt_file, worktree = words
    if role not in ROLES:
        raise Refused(f"{role!r} isn't a role ({', '.join(ROLES)})")
    job, model, effort, over = settings(role, opts)
    budget = ["--max-budget-usd", max_usd(opts["--max-usd"])] if opts["--max-usd"] else []
    if not os.path.isfile(prompt_file):
        raise Refused(f"{prompt_file} isn't a file")
    worktree = os.path.realpath(worktree)
    if not os.path.isdir(worktree):
        raise Refused(f"{worktree} isn't a folder")
    main = main_checkout(worktree)
    ids = os.path.realpath(opts["--ids"])
    if opts["--resume"]:
        try:
            sid = str(uuid.UUID(opts["--resume"]))
        except ValueError as e:
            raise Refused(f"--resume {opts['--resume']!r} isn't a session id") from e
        if alive(sid, record_of(ids, sid)):
            raise Refused(f"{sid} still runs, and two processes would write one transcript: once its turn has ended, "
                          f"`engine/tools/launch --close {sid} --ids {opts['--ids']}`, then resume it")
    else:
        sid = str(uuid.uuid4())
    free_gb = shutil.disk_usage(worktree).free / 2**30
    floor = float(env_in.get("TALLY_LAUNCH_MIN_FREE_GB") or MIN_FREE_GB)
    if free_gb < floor:
        raise Refused(f"{free_gb:.1f} GB free on {worktree}'s disk, under {floor:g} GB: free a worktree's "
                      "target first (`engine/tools/worktree-done --target-only`)")
    with open(prompt_file, encoding="utf-8") as f:
        prompt = f.read()
    run_dir = os.path.dirname(ids)
    out_dir = os.path.join(run_dir, "out")
    turns = os.path.join(run_dir, "turns.log")
    active = os.path.join(main, "tmp", "active")
    in_tab = not flags["--headless"]
    if in_tab:
        ok, why = orca_answers(env_in)
        if not ok:
            print(f"launch: `orca status` failed ({why or 'no answer'}): the headless form instead (--headless)")
            in_tab = False
    lines = ids_lines(ids)
    title = title_of(ids, lines, job, sid) if in_tab else None
    resume = ["--resume", sid] if opts["--resume"] else ["--session-id", sid]
    if in_tab:
        claude = ["claude", "--model", model, "--effort", effort, *AUTO, "--add-dir", active, "-n", title, *resume, prompt]
    else:
        claude = ["claude", "-p", prompt, "--model", model, "--effort", effort, "--output-format", "json", *budget,
                  "--add-dir", active, *resume]
    argv_ = ["nice", "-n", "10", *claude]
    set_env = {**ENV, "TALLY_ROLE": role, TURNS: turns}
    if in_tab and env_in.get(CONFIG):
        if not config_folder(env_in[CONFIG]):
            raise Refused(f"{CONFIG}={env_in[CONFIG]} isn't one of the home folder's .claude folders")
        set_env[CONFIG] = env_in[CONFIG]
    env = {k: v for k, v in env_in.items() if k not in LEFT_TO_CHECK} | set_env
    jobs = heavy_jobs(lines)
    shown = " ".join(f"{k}={v}" for k, v in set_env.items())
    print(f"launch: {role} session {sid} in {worktree} (job {job}, {model}, effort {effort}, {free_gb:.0f} GB free)")
    if in_tab:
        print(f"launch: orca terminal create --worktree path:{worktree} --title {shlex.quote(title)} --command "
              f"\"{os.path.join(TOOLS, 'launch')} --exec <spec>\"; the spec: {shown} nice -n 10 claude --model {model} "
              f"--effort {effort} {' '.join(AUTO)} --add-dir {active} -n {shlex.quote(title)} {' '.join(resume)} "
              f"<{prompt_file}, {len(prompt)} chars>")
    else:
        print(f"launch: {shown} nice -n 10 claude -p <{prompt_file}, {len(prompt)} chars> --model {model} "
              f"--effort {effort} --output-format json {' '.join(budget) + ' ' if budget else ''}"
              f"--add-dir {active} {' '.join(resume)} < /dev/null")
    if over:
        print(f"launch: note: {'; '.join(over)}, the job {job}'s in engine/PLAYBOOK.md (D2, D3): log it as a pick")
    if len(jobs) >= 2:
        print(f"launch: warning: {len(jobs)} heavy jobs already run (the Mac takes two at most): " + "; ".join(jobs[:4]))
    if dry:
        print("launch: dry run: nothing started, the ids file unchanged")
        return 0
    os.makedirs(out_dir, exist_ok=True)
    if sid not in {w[0] for w in lines}:
        with open(ids, "a", encoding="utf-8") as f:
            f.write(f"{sid} {role} {job} {model}" + (f" {title}" if title else "") + "\n")
    stamp = len([n for n in os.listdir(out_dir) if n.startswith(sid) and not n.endswith((".spec.json", ".run.json"))])
    out = os.path.join(out_dir, f"{sid}.{stamp}.json")
    record = {"opened": now(), "opener": env_in.get(OPENER), "turns": turns}
    if in_tab:
        spec = out[:-5] + ".spec.json"
        handle = open_tab(spec, worktree, set_env, argv_, title, env_in)
        write_record(ids, sid, {**record, "form": "tab", "terminal": handle, "title": title})
        print(json.dumps({"session_id": sid, "terminal": handle, "title": title, "spec": spec, "turns": turns}))
        return 0
    with open(out, "wb") as o, open(out[:-5] + ".err", "wb") as e, open(os.devnull, "rb") as i:
        p = subprocess.Popen(argv_, cwd=worktree, env=env, stdin=i, stdout=o, stderr=e, start_new_session=True)
    write_record(ids, sid, {**record, "form": "headless", "pid": p.pid, "out": out})
    print(json.dumps({"session_id": sid, "pid": p.pid, "out": out, "turns": turns}))
    return 0


def open_tab(spec, worktree, set_env, argv_, title, env_in):
    """Writes the spec, opens the tab that runs it, and returns the terminal's handle."""
    with open(spec, "w", encoding="utf-8") as f:
        json.dump({"worktree": worktree, "env": set_env, "argv": argv_}, f, indent=1)
    command = f"{shlex.quote(os.path.join(TOOLS, 'launch'))} --exec {shlex.quote(spec)}"
    try:
        made = ask_orca(env_in, ORCA_TIMEOUT, "terminal", "create", "--worktree", f"path:{worktree}", "--title", title,
                        "--command", command)
        handle = made["terminal"]["handle"]
    except (Refused, KeyError, TypeError) as e:
        why = str(e) if isinstance(e, Refused) else "`orca terminal create` named no terminal"
        raise Refused(f"{why}; its id stays in the ids file, and no tab is recorded: look in Orca, then launch it anew") from e
    return handle


def now():
    return datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def seconds_since(stamp):
    return time.time() - datetime.datetime.fromisoformat(stamp.replace("Z", "+00:00")).timestamp()


def record_path(ids, sid):
    return os.path.join(os.path.dirname(ids), "out", f"{sid}.run.json")


def record_of(ids, sid):
    """The record of the session's last launch, or None."""
    try:
        with open(record_path(ids, sid), encoding="utf-8") as f:
            record = json.load(f)
    except (OSError, ValueError):
        return None
    return record if isinstance(record, dict) and record.get("opened") and record.get("form") else None


def write_record(ids, sid, record):
    with open(record_path(ids, sid), "w", encoding="utf-8") as f:
        json.dump(record, f, indent=1)


def running(sid, record):
    """Whether the session's process runs: a headless one by its pid, any other by the id in
    its command."""
    if record and record["form"] == "headless":
        try:
            os.kill(record["pid"], 0)
        except OSError:
            return False
        return True
    r = subprocess.run(["ps", "-axo", "command"], capture_output=True, text=True, check=False)
    return any(CLAUDE.search(line) and sid in SESSION.findall(line) for line in r.stdout.splitlines())


def alive(sid, record):
    """Whether the session runs, or is still starting: a new tab's process takes seconds to
    show, and `--close` took a session 4 s old for a dead one (the live check, 2026-12-21)."""
    if running(sid, record):
        return True
    return bool(record) and record["form"] == "tab" and not record.get("closed") \
        and seconds_since(record["opened"]) < STARTING


def turn_end(sid, record):
    """When the session's last logged turn since its last launch ended, or None."""
    try:
        with open(record["turns"], encoding="utf-8") as f:
            ends = [w[0] for w in map(str.split, f) if len(w) == 4 and w[1] == sid and w[3] == "turn-end"]
    except OSError:
        return None
    return ends[-1] if ends and ends[-1] >= record["opened"] else None


def one_session(argv):
    """The id, the ids file and the launch's record of `--wait` and `--close`."""
    if len(argv) != 4 or argv[2] != "--ids":
        raise Refused(f"usage: engine/tools/launch {argv[0]} ID --ids FILE")
    sid, ids = argv[1], os.path.realpath(argv[3])
    if sid not in {w[0] for w in ids_lines(ids)}:
        raise Refused(f"{sid} isn't a session of {argv[3]}")
    record = record_of(ids, sid)
    if not record:
        raise Refused(f"{sid} has no launch recorded beside {argv[3]} (out/{sid}.run.json)")
    return sid, ids, record


def wait(sid, _ids, record):
    while True:
        # the process first: it logs its turn's end before it exits
        gone = not alive(sid, record)
        ended = turn_end(sid, record)
        if ended or gone:
            break
        time.sleep(POLL)
    if ended and seconds_since(ended) < POLL:
        time.sleep(2)  # the hook runs as the transcript's last lines are being written
    print(f"launch: {record.get('title') or sid}: " + (f"its turn ended at {ended}" if ended else
          f"its process is gone, with no turn's end logged since {record['opened']}"))
    bases = usage.folders()
    calls = usage.calls_of(sid, bases)
    cost = sum(usage.weighted(u) for u in calls.values()) / usage.PER_PERCENT
    print(f"launch: its cost so far: {len(calls)} calls, about {cost:.2f} % of the week (engine/tools/usage {sid})")
    said = messages(sid, bases, record["opened"])
    if not said:
        print("launch: no message of it since it was opened")
        return 0 if ended else 1
    longest = max(said, key=len)
    if len(said[-1]) < AFTERTHOUGHT and longest != said[-1]:
        print(f"launch: its longest message since it was opened:\n{longest}")
    print(f"launch: its last message:\n{said[-1]}")
    return 0 if ended else 1


def messages(sid, bases, since):
    """What the session itself wrote since `since`, in order, from its transcript."""
    said = []
    for path in (os.path.join(b, sid + ".jsonl") for b in bases):
        if not os.path.isfile(path):
            continue
        with open(path, encoding="utf-8", errors="replace") as f:
            for line in f:
                try:
                    entry = json.loads(line)
                except ValueError:
                    continue
                if entry.get("type") != "assistant" or (entry.get("timestamp") or "")[:19] < since[:19]:
                    continue
                content = (entry.get("message") or {}).get("content")
                for part in content if isinstance(content, list) else []:
                    if isinstance(part, dict) and part.get("type") == "text" and (part.get("text") or "").strip():
                        said.append(part["text"].strip())
    return said


def close(sid, ids, record, env):
    if record["form"] != "tab":
        raise Refused(f"{sid} was started headless: it has no tab")
    title, me = record["title"], env.get(OPENER)
    if not me or me != record.get("opener"):
        raise Refused(f"only the session that opened the tab `{title}` closes it ({record.get('opener') or 'none recorded'}), "
                      f"and this is {me or 'no Claude session'}")
    if record.get("closed"):
        print(f"launch: the tab `{title}` was closed at {record['closed']}")
        return 0
    if alive(sid, record) and not turn_end(sid, record):
        raise Refused(f"`{title}` still works: no turn of it has ended since {record['opened']}")
    ask_orca(env, ORCA_TIMEOUT, "terminal", "close", "--terminal", record["terminal"])
    for _ in range(20):
        if not running(sid, record):
            write_record(ids, sid, {**record, "closed": now()})
            print(f"launch: closed the tab `{title}`")
            return 0
        time.sleep(0.5)
    raise Refused(f"Orca closed {record['terminal']}, but the process of {sid} still runs")


def git(cwd, *args):
    r = subprocess.run(["git", "-C", cwd, *args], capture_output=True, text=True, check=False)
    return r.returncode, r.stdout.strip(), r.stderr.strip()


def new_worktree(args, env):
    """A new branch in a worktree of its own, through Orca, or git when Orca doesn't answer."""
    if len(args) not in (1, 3) or args[0].startswith("-") or args[1:2] not in ([], ["--base"]):
        raise Refused("usage: engine/tools/launch --worktree BRANCH [--base REF]")
    branch, base = args[0], args[2] if len(args) == 3 else "origin/master"
    main = main_checkout(TOOLS)
    if git(main, "check-ref-format", "--branch", branch)[0] != 0 or branch.casefold() == "master":
        raise Refused(f"{branch!r} isn't a name for a new branch")
    code, _, err = git(main, "fetch", "-q", "origin")
    if code != 0:
        raise Refused(f"`git fetch origin` failed: {err[:300]}")
    for ref in (f"refs/heads/{branch}", f"refs/remotes/origin/{branch}"):
        if git(main, "show-ref", "--verify", "-q", ref)[0] == 0:
            raise Refused(f"the branch {branch} exists already ({ref})")
    code, tip, _ = git(main, "rev-parse", "--verify", "-q", f"{base}^{{commit}}")
    if code != 0:
        raise Refused(f"{base} isn't a commit here")
    name = branch.replace("/", "-")
    ok, why = orca_answers(env)
    if ok:
        made = ask_orca(env, CREATE_TIMEOUT, "worktree", "create", "--repo", f"path:{main}", "--name", name, "--branch", branch,
                        "--base-branch", base, "--setup", "skip")
        path = (made.get("worktree") or {}).get("path") or ""
    else:
        path = os.path.join(os.path.dirname(main), "trop-worktrees", name)
        print(f"launch: `orca status` failed ({why or 'no answer'}): `git worktree add` instead")
        code, _, err = git(main, "worktree", "add", "-q", "-b", branch, path, base)
        if code != 0:
            raise Refused(f"`git worktree add` failed: {err[:300]}")
    if not os.path.isdir(path):
        raise Refused(f"Orca named no worktree folder ({path!r}): see `git worktree list`")
    on, at = git(path, "symbolic-ref", "-q", "--short", "HEAD")[1], git(path, "rev-parse", "HEAD")[1]
    if (on, at) != (branch, tip):
        raise Refused(f"{path} was made on {on or 'no branch'} at {at[:12]}, not on {branch} at {tip[:12]}")
    print(json.dumps({"worktree": path, "branch": branch, "base": base, "head": tip, "orca": ok}))
    return 0


def run_spec(args, env_in):
    """The Orca tab's half: check the spec, set its environment, become the session."""
    if len(args) != 1:
        raise Refused("usage: engine/tools/launch --exec SPEC-FILE")
    spec = os.path.realpath(args[0])
    parts = spec.split(os.sep)
    if not spec.endswith(".spec.json") or len(parts) < 5 or parts[-2] != "out" or parts[-4] != "tmp":
        raise Refused(f"{spec} isn't a spec this tool writes (tmp/<run>/out/<id>.<n>.spec.json)")
    main = os.sep.join(parts[:-4])
    if main_checkout(main) != main:
        raise Refused(f"{spec} isn't in the main checkout's tmp/")
    try:
        with open(spec, encoding="utf-8") as f:
            data = json.load(f)
        worktree, set_env, argv_ = data["worktree"], data["env"], data["argv"]
    except (OSError, ValueError, KeyError, TypeError) as e:
        raise Refused(f"{spec} can't be read as a spec ({e})") from e
    if not (isinstance(argv_, list) and all(isinstance(a, str) for a in argv_) and argv_[:4] == ["nice", "-n", "10", "claude"]
            and isinstance(set_env, dict) and set(set_env) - {CONFIG} == set(SPEC_ENV) and set_env.get("TALLY_ROLE") in ROLES
            and all(isinstance(v, str) for v in set_env.values()) and (CONFIG not in set_env or config_folder(set_env[CONFIG]))):
        raise Refused(f"{spec} isn't a spec this tool writes: a `nice -n 10 claude` command, {', '.join(SPEC_ENV)}, "
                      f"and a {CONFIG} in the home folder, only")
    worktree = os.path.realpath(worktree)
    if main_checkout(worktree) != main:
        raise Refused(f"{worktree} isn't a checkout of this repo")
    env = {k: v for k, v in env_in.items() if k not in LEFT_TO_CHECK} | set_env
    os.chdir(worktree)
    os.execvpe("nice", argv_, env)
    return 1  # not reached: exec replaces this process


def main(argv):
    try:
        return launch(argv, dict(os.environ))
    except (Refused, OSError) as r:
        print(f"launch: refused: {r}.", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
