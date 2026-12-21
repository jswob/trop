"""Remove a finished worktree and its branch: the lead's clean-up (R-132, issue #18).

    engine/tools/worktree-done <path>
    engine/tools/worktree-done --target-only <path>

`engine/tools/launch --worktree` makes them in Orca's folder for the repo, or in
~/projects/trop-worktrees/<branch, with / as -> when Orca doesn't answer, both permanent
folders (the retro after M0, decision 5; the user, 2026-12-21). `--target-only` frees a worktree's
build outputs (engine/target/) while its pull request waits: the same checks of what
<path> is, but neither clean nor merged is needed, and nothing else is touched.

Only the lead role runs it (TALLY_ROLE=lead): the guard refuses it to every other role,
and it refuses itself too. The guard refuses a raw `git worktree remove`, since every
worktree holds the spec, so this is the one way a session removes one. It removes the
worktree at <path> only when:

  - <path> is the top of a linked worktree of this repo: not the main checkout, and not
    the checkout it is run from;
  - a branch is checked out there (not a detached HEAD), and it isn't master;
  - `git status` there is empty: nothing changed, nothing untracked;
  - the branch's commit is in origin/master, fetched first: its pull request merged.

Then it runs `orca worktree rm` (never --force), so Orca's list follows, or `git worktree
remove <path>` when Orca doesn't answer or leaves the folder, and deletes the local branch.
Each refusal names its reason and exits 1.
"""

import os
import shutil
import subprocess
import sys

sys.path.insert(0, os.path.dirname(os.path.realpath(__file__)))
import launch  # noqa: E402  how Orca is asked

MASTER = "master"


class Refused(Exception):
    """A refusal, with its reason."""


def git(*args, cwd):
    """(exit code, stdout, stderr) of a git command run in `cwd`."""
    try:
        r = subprocess.run(["git", *args], cwd=cwd, capture_output=True, text=True, check=False)
    except OSError as e:
        raise Refused(f"can't run git ({e})") from e
    return r.returncode, r.stdout.strip(), r.stderr.strip()


def must(*args, cwd):
    code, out, err = git(*args, cwd=cwd)
    if code != 0:
        raise Refused(f"`git {' '.join(args)}` failed in {cwd} (exit {code}): {err[:300]}")
    return out


def worktrees(cwd):
    """The repo's worktrees' paths, realpaths, the main checkout first."""
    out = must("worktree", "list", "--porcelain", cwd=cwd)
    return [os.path.realpath(line[len("worktree ") :]) for line in out.splitlines() if line.startswith("worktree ")]


def size_of(folder):
    total = 0
    for top, _dirs, files in os.walk(folder):
        for name in files:
            try:
                total += os.lstat(os.path.join(top, name)).st_size
            except OSError:
                pass
    return total


def remove(path, home):
    """Removes the worktree, through Orca when it answers; returns which of the two did."""
    env = dict(os.environ)
    if launch.orca_answers(env)[0]:
        try:
            launch.ask_orca(env, launch.CREATE_TIMEOUT, "worktree", "rm", "--worktree", f"path:{path}")
            why = "its folder is still there"
        except launch.Refused as r:
            why = str(r)
        if not os.path.exists(path) and path not in worktrees(home):
            return "Orca"
        print(f"worktree-done: Orca left {path} ({why}): git removes it")
    must("worktree", "remove", path, cwd=home)
    return "git"


def done(path, here, target_only=False):
    """Removes the worktree at `path`, judged from the checkout `here`, or with
    `target_only` its engine/target/ alone; returns what it did."""
    if not os.path.isdir(path):
        raise Refused(f"{path} isn't a folder")
    path = os.path.realpath(path)
    home = os.path.realpath(must("rev-parse", "--show-toplevel", cwd=here))
    common = os.path.realpath(os.path.join(home, must("rev-parse", "--git-common-dir", cwd=home)))
    code, top, _ = git("rev-parse", "--show-toplevel", cwd=path)
    if code != 0 or os.path.realpath(top) != path:
        raise Refused(f"{path} isn't the top of a git checkout")
    theirs = os.path.realpath(os.path.join(path, must("rev-parse", "--git-common-dir", cwd=path)))
    if theirs != common:
        raise Refused(f"{path} is a checkout of another repo")
    trees = worktrees(home)
    if path not in trees:
        raise Refused(f"{path} isn't one of this repo's worktrees")
    if path == trees[0]:
        raise Refused(f"{path} is the main checkout, which is never removed")
    if path == home:
        raise Refused(f"{path} is the checkout this runs from")
    if target_only:
        target = os.path.join(path, "engine", "target")
        if os.path.islink(target) or not os.path.isdir(target):
            return f"{path} has no engine/target/ to free"
        freed = size_of(target)
        shutil.rmtree(target)
        return f"freed {path}/engine/target ({freed / 2**30:.1f} GB); the worktree and its branch stay"
    code, branch, _ = git("symbolic-ref", "-q", "--short", "HEAD", cwd=path)
    if code != 0 or not branch:
        raise Refused(f"{path} has a detached HEAD, so no branch says what was merged")
    if branch.casefold() == MASTER:
        raise Refused(f"{path} has master checked out")
    status = must("status", "--porcelain", cwd=path)
    if status:
        first = status.splitlines()[0]
        raise Refused(f"{path} isn't clean: `git status` lists {len(status.splitlines())} paths ({first.strip()}, …)")
    tip = must("rev-parse", "--verify", f"refs/heads/{branch}^{{commit}}", cwd=home)
    must("fetch", "-q", "origin", MASTER, cwd=home)
    code, _, err = git("merge-base", "--is-ancestor", tip, f"refs/remotes/origin/{MASTER}", cwd=home)
    if code == 1:
        raise Refused(f"its branch {branch} ({tip[:12]}) isn't merged into origin/master")
    if code != 0:
        raise Refused(f"can't tell whether {branch} is merged into origin/master: {err[:300]}")
    by = remove(path, home)
    if git("show-ref", "--verify", "-q", f"refs/heads/{branch}", cwd=home)[0] == 0:  # Orca keeps it, or not
        must("branch", "-D", branch, cwd=home)
    return f"removed {path} (through {by}) and deleted its branch {branch} ({tip[:12]}, merged into origin/master)"


def main(argv):
    target_only = bool(argv) and argv[0] == "--target-only"
    if target_only:
        argv = argv[1:]
    if len(argv) != 1 or not argv[0] or argv[0].startswith("-"):
        print("usage: engine/tools/worktree-done [--target-only] <worktree path>", file=sys.stderr)
        return 2
    role = os.environ.get("TALLY_ROLE") or "unset"
    try:
        if role != "lead":
            raise Refused(f"only the lead role runs it, and this is {role} (R-132)")
        what = done(os.path.abspath(argv[0]), os.getcwd(), target_only)
    except Refused as r:
        print(f"worktree-done: refused {argv[0]}: {r}.", file=sys.stderr)
        return 1
    print(f"worktree-done: {what}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
