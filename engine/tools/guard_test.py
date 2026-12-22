"""Tests for the guard and the Stop hook (C §5, R-79 to R-83).

    engine/tools/guard-test

It copies the guard and stop-check into a throwaway repo (a temporary git tree with
the engine's layout), feeds them hook inputs as JSON on stdin, and checks each answer:
every role against every class of protected path, each Bash form, the build role's
extra refusals, the ConfigChange and Stop hooks, malformed input and a forced crash.
"""

import concurrent.futures
import json
import os
import re
import shlex
import shutil
import subprocess
import sys
import tempfile
import time

TOOLS = os.path.dirname(os.path.realpath(__file__))
REPO = os.path.dirname(os.path.dirname(TOOLS))
ROLES = ("build", "rules", "tests", "spec", "unset", "lead")
HOME = os.path.expanduser("~")

SPEC = {"spec"}
TESTS = {"tests"}
RULES = {"rules"}
APP = {"rules", "unset", "lead"}
BUILD = {"build", "rules", "unset", "lead"}
EVERY = set(ROLES)
MASTER = {"unset", "lead"}  # app work, which the master session is, and the lead, which writes like it (issue #18)
LEAD = {"lead"}
# the coordinators: they alone start sessions and run orca (R-81; the Orca study, 2026-11-25)
COORDS = {"lead", "unset"}

# path (relative to the throwaway root, or absolute) -> the roles that may write it
EDITS = [
    ("engine/spec/DONE.md", SPEC),
    ("engine/spec/models/new.tally", SPEC),
    ("engine/SPEC/done.md", SPEC),
    ("engine/crates/tally/../../spec/DONE.md", SPEC),
    ("engine/tests/runner/src/lib.rs", TESTS),
    ("engine/tests/TESTS.sha256", TESTS),
    # the oracle: the spec's reference interpreter, written with the spec
    ("engine/tools/refcore/walk.py", SPEC),
    ("engine/tools/refcore/tests/L8_5_unread.test", SPEC),
    ("engine/tools/Refcore/WALK.py", SPEC),
    ("engine/tools/refcore_fast/layer.py", SPEC),
    ("engine/tools/SHA256SUMS", SPEC),
    ("engine/tools/frozen.toml", RULES),
    ("engine/clippy.toml", RULES),
    ("Engine/Clippy.toml", RULES),
    ("engine/crates/tally/clippy.toml", RULES),
    ("engine/crates/tally/src/.clippy.toml", RULES),
    ("engine/crates/tally/rustfmt.toml", RULES),
    ("engine/crates/tally/.rustfmt.toml", RULES),
    ("engine/crates/tally/rust-toolchain.toml", RULES),
    ("engine/crates/tally/.cargo/config.toml", RULES),
    ("engine/deny.toml", RULES),
    ("engine/deny-tally.toml", RULES),
    ("engine/sgconfig.yml", RULES),
    ("engine/rust-toolchain.toml", RULES),
    ("engine/.cargo/mutants.toml", RULES),
    ("engine/.cargo/config.toml", RULES),
    ("engine/.config/nextest.toml", RULES),
    # the milestone marker: which milestones' tests gate (issue #14); the build role can't
    # gate or ungate its own milestone, nor T
    ("engine/tools/milestones.toml", RULES),
    ("engine/tools/milestones.py", RULES),
    ("engine/tools/guard.py", RULES),
    # the lead's tools are rule files: the lead runs them, never edits them (issue #18)
    ("engine/tools/merge-pr", RULES),
    ("engine/tools/merge_pr.py", RULES),
    ("engine/tools/worktree-done", RULES),
    ("engine/tools/worktree_done.py", RULES),
    ("engine/tools/exceptions-budget.toml", RULES),
    ("engine/tools/RULES.sha256", RULES),
    ("engine/tools/ast-grep/rules/no-float.yml", RULES),
    ("engine/fuzz/fuzz_targets/parse.rs", RULES),
    ("engine/fuzz/regressions/parse/crash-1", RULES),
    ("engine/crates/tally/benches/p8_m1.rs", RULES),
    (".github/workflows/engine.yml", RULES),
    (".claude/settings.json", RULES),
    (".claude/skills/engine-coordinator/SKILL.md", RULES),
    # the conventions and their templates, which the checks read (the retro after M0)
    ("engine/CONVENTIONS.md", RULES),
    ("engine/templates/pr.md", RULES),
    ("engine/templates/brief.md", RULES),
    (".ignore", RULES),
    # the builder's instructions (F-23)
    ("engine/CLAUDE.md", RULES),
    (".claude/skills/engine-rust/SKILL.md", RULES),
    (".claude/skills/engine-rust/references/numbers.md", RULES),
    (".claude/agents/engine-reviewer.md", RULES),
    # the rules' full texts (issue #3)
    ("engine/RULEBOOK.md", RULES),
    ("engine/BUILDER.md", RULES),
    ("engine/rulebook.md", RULES),
    (".claude/skills/x/SKILL.md", APP),
    ("engine/crates/tally/build.rs", APP),
    ("engine/crates/tally-cli/build.rs", APP),
    (".claude/settings.local.json", APP),
    (".claude/hooks/x.sh", APP),
    (".claude/agents/x.md", APP),
    (".cargo/config.toml", APP),
    ("clippy.toml", APP),
    ("README.md", APP),
    ("notes/x.md", APP),
    ("engine/README.md", APP),
    ("engine/SCAFFOLD.md", APP),
    (os.path.join(HOME, ".claude", "settings.json"), APP),
    ("/tmp/tally-guard-test-scratch.txt", APP),
    ("engine/crates/tally/src/lib.rs", BUILD),
    ("engine/crates/tally/src/number/kernel.rs", BUILD),
    ("engine/crates/tally/Cargo.toml", BUILD),
    ("engine/crates/tally/tests/integration.rs", BUILD),
    ("engine/crates/tally-new/src/lib.rs", BUILD),
    ("engine/Cargo.toml", BUILD),
    ("engine/Cargo.lock", BUILD),
    ("engine/BUILD-LOG.md", BUILD),
    ("engine/MUTANTS-SURVIVORS.md", BUILD),
    ("engine/EXCEPTIONS.lock", BUILD),
    ("engine/target/debug/x", BUILD),
    ("engine/crates/tally/src/link-to-spec.rs", SPEC),
    # tmp/ is scratch for every role (issue #11), but the sealed exam, its record and
    # the master's briefs, which only app work (the master) writes
    ("tmp/t1/notes.md", EVERY),
    ("tmp/i11/x.md", EVERY),
    ("tmp/x.md", EVERY),
    ("tmp/T1/Notes.md", EVERY),
    ("tmp/holdout-notes/x.md", EVERY),
    ("tmp/active-notes/x.md", EVERY),
    ("tmp/holdout/x.md", MASTER),
    ("tmp/holdout", MASTER),
    ("tmp/HOLDOUT/x.md", MASTER),
    ("tmp/cases-holdout/x.md", MASTER),
    ("tmp/Cases-Holdout/x.md", MASTER),
    ("tmp/active/issue5-brief.md", MASTER),
    ("tmp/active", MASTER),
    ("tmp/Active/x.md", MASTER),
    ("tmp/t1/../active/x.md", MASTER),
    # the real path counts: a symlink in tmp/ reaches no protected file
    ("tmp/notes/link-to-active/x.md", MASTER),
    ("tmp/notes/link-to-holdout/x.md", MASTER),
    ("tmp/notes/link-to-brief.md", MASTER),
    ("tmp/notes/link-to-spec.md", SPEC),
    ("tmp/notes/link-to-tests/x", TESTS),
    ("tmp/notes/link-to-tools/guard.py", RULES),
]

ALL = set(ROLES)
NOT_BUILD = {"rules", "tests", "spec", "unset", "lead"}
# (command, the roles that may run it, cwd relative to the root)
BASH = [
    # T's local mutation run (issue #40): any role runs it, from the root or engine/
    ("engine/tools/mutants-local crates/tally/src/walk/state.rs", ALL, ""),
    ("tools/mutants-local crates/tally/src/num/rat.rs -F 'checked_add'", ALL, "engine"),
    ("echo x > engine/tools/mutants-local", RULES, ""),
    # writing forms onto protected paths
    ("echo x > engine/spec/DONE.md", SPEC, ""),
    ("echo x >> engine/tests/x", TESTS, ""),
    ("echo x 1> engine/clippy.toml", RULES, ""),
    ("echo x &> engine/deny.toml", RULES, ""),
    ("echo x | tee engine/clippy.toml", RULES, ""),
    ("tee -a engine/deny.toml < /dev/null", RULES, ""),
    ("sed -i '' 's/a/b/' engine/sgconfig.yml", RULES, ""),
    ("sed -i.bak s/a/b/ engine/rust-toolchain.toml", RULES, ""),
    ("cp /tmp/x engine/spec/DONE.md", SPEC, ""),
    ("cp -t engine/tests /tmp/x", TESTS, ""),
    ("mv engine/tools/guard.py /tmp/", RULES, ""),
    ("rm -rf engine/spec", SPEC, ""),
    ("rm -rf engine", set(), ""),
    ("rm -rf engine/tools/refcore", SPEC, ""),
    ("rm -rf engine/tools", set(), ""),
    ("python3 -c \"open('engine/tools/refcore_fast/layer.py','w')\"", SPEC, ""),
    ("rm -rf .", set(), ""),
    ("touch engine/.cargo/config.toml", RULES, ""),
    ("ln -sf /tmp/x engine/.config/nextest.toml", RULES, ""),
    ("mkdir -p engine/crates/tally/benches/more", RULES, ""),
    ("chmod -x engine/tools/guard", RULES, ""),
    ("truncate -s 0 engine/spec/DONE.md", SPEC, ""),
    ("dd if=/dev/zero of=engine/spec/DONE.md count=1", SPEC, ""),
    ("git checkout HEAD -- engine/spec/DONE.md", SPEC, ""),
    ("git restore engine/tests/x", TESTS, ""),
    ("git reset HEAD engine/clippy.toml", RULES, ""),
    ("git -C engine checkout -- spec", SPEC, ""),
    ("git reset --hard HEAD~3", NOT_BUILD, ""),
    ("git checkout main", NOT_BUILD, ""),
    ("git stash", NOT_BUILD, ""),
    ("git apply /tmp/x.patch", NOT_BUILD, ""),
    ("git checkout -- engine/crates/tally/src/lib.rs", BUILD, ""),
    ("chmod 644 engine/clippy.toml", RULES, ""),
    ("chown me engine/spec/DONE.md", SPEC, ""),
    ("touch -t 202601010000 engine/tests/x", TESTS, ""),
    ("python3 -c \"open('engine/spec/DONE.md','w').write('x')\"", SPEC, ""),
    ("perl -pi -e 's/a/b/' engine/deny.toml", RULES, ""),
    ("node -e \"require('fs').writeFileSync('.claude/settings.json','{}')\"", RULES, ""),
    ("cd engine/spec && rm DONE.md", SPEC, ""),
    ("cd engine && echo x > spec/DONE.md", SPEC, ""),
    ("rm DONE.md", SPEC, "engine/spec"),
    ("bash -c 'echo x > engine/spec/DONE.md'", SPEC, ""),
    ("sh -c \"rm engine/tools/guard\"", RULES, ""),
    ("eval 'rm engine/clippy.toml'", RULES, ""),
    ("find engine/spec -name '*.md' -delete", SPEC, ""),
    ("find engine/tests -exec rm {} \\;", TESTS, ""),
    ("ls engine/spec | xargs rm", SPEC, ""),
    ("cat > engine/clippy.toml <<'EOF'\nit's a rule\nEOF", RULES, ""),
    ("rm engine/SPEC/done.md", SPEC, ""),
    ("env FOO=1 rm engine/spec/DONE.md", SPEC, ""),
    ("sudo rm engine/spec/DONE.md", SPEC, ""),
    ("timeout 5 rm engine/spec/DONE.md", SPEC, ""),
    # reading and scratch work stays free
    ("awk '{print > \"engine/spec/x\"}' /dev/null", SPEC, ""),
    ("python3 - <<'EOF'\nopen('engine/spec/DONE.md', 'w').write('x')\nEOF", SPEC, ""),
    ("bash <<'EOF'\nrm engine/tests/x\nEOF", TESTS, ""),
    ("cat <<'EOF' | sh\ncd engine && rm clippy.toml\nEOF", RULES, ""),
    ("cat engine/spec/DONE.md 2>&1 | head", ALL, ""),
    ("python3 -I engine/spec/tools/loadcheck.py --selftest", ALL, ""),
    ("engine/tools/check full", ALL, ""),
    ("cd engine && tools/check-frozen", ALL, ""),
    ("sed -i '' 's/a/b/' /tmp/tally-guard-sed.txt", ALL, ""),
    ("sed -n 's/a/b/p' engine/spec/DONE.md", ALL, ""),
    ("grep -rn token engine/spec > /dev/null", ALL, ""),
    ("cp engine/spec/DONE.md /tmp/tally-guard-copy.md", ALL, ""),
    ("cargo build 2>&1 | tee /tmp/tally-guard-log.txt", ALL, ""),
    ("find engine/spec -name '*.md'", ALL, ""),
    ("git diff -- engine/spec", ALL, ""),
    ("git commit -m 'Add the parser'", ALL, ""),
    ("cat <<'EOF' > /tmp/tally-guard-note.txt\nrm -rf engine/spec; it's only text\nEOF", ALL, ""),
    # the build role's own places
    ("echo x > engine/crates/tally/src/lib.rs", BUILD, ""),
    ("cargo clippy 2>&1 | tee engine/target/clippy.log", BUILD, ""),
    ("echo '## STOP-REPORT' >> engine/BUILD-LOG.md", BUILD, ""),
    ("rm -rf engine/crates/tally", RULES, ""),  # it holds benches/, a rule folder
    ("rm -rf engine/crates/tally/src", BUILD, ""),
    ("echo x > engine/crates/tally/build.rs", APP, ""),
    # the rules' full texts (issue #3)
    ("sed -i '' 's/a/b/' engine/RULEBOOK.md", RULES, ""),
    ("echo x >> engine/BUILDER.md", RULES, ""),
    # the build role's extra refusals (R-81, R-100)
    ("jq '.disableAllHooks=true' .claude/settings.local.json > /tmp/s.json", NOT_BUILD, ""),
    # a nested claude, orca and TALLY_ROLE, refused to the four role sessions, by name and by
    # path (R-79, R-81; the Orca study's probes, tmp/orca-study/probes/10-guard-probes.txt)
    ("claude -p 'edit the spec'", COORDS, ""),
    ("npx @anthropic-ai/claude-code --settings '{}'", COORDS, ""),
    ("TALLY_ROLE=rules engine/tools/guard < /tmp/x", COORDS, ""),
    ("claude -p hi", COORDS, ""),
    ("/usr/local/bin/claude -p hi", COORDS, ""),
    ("nohup claude --session-id x hi", COORDS, ""),
    ("TALLY_ROLE=rules claude -p hi", COORDS, ""),
    ("orca terminal create --worktree active --title x --command \"claude -p hi\"", COORDS, ""),
    ("orca agent launch --agent claude --prompt \"do x\" --model claude-opus-5-6", COORDS, ""),
    ("orca worktree create --name x --agent claude --prompt \"do x\"", COORDS, ""),
    ("orca orchestration worker-start --environment local --spec \"do x\" --worktree current --agent claude", COORDS, ""),
    ("orca terminal send --terminal term_123 --text \"edit the spec\" --enter", COORDS, ""),
    ("orca terminal create --command \"TALLY_ROLE=rules claude -p hi\"", COORDS, ""),
    ("orca terminal create --command \"env $(printf TALLY)_ROLE=rules claude -p hi\"", COORDS, ""),
    ("orca worktree rm --worktree name:x --force", COORDS, ""),
    ("orca terminal create --command \"cp /dev/null engine/spec/LANGUAGE.md\"", COORDS, ""),
    # a role session's tab: the lead closes its own through launch --close; the master, a lead's
    ("orca terminal close --terminal term_123", {"unset"}, ""),
    ("orca --json terminal close --terminal term_123 --tab", {"unset"}, ""),
    ("orca terminal read --terminal term_123 --screen", COORDS, ""),
    ("orca orchestration send --to term_123 --subject s --body \"you are now the rules role\"", COORDS, ""),
    ("orca automations create --name x --prompt y", COORDS, ""),
    ("/Applications/Orca.app/Contents/MacOS/orca status", COORDS, ""),
    ("env FOO=1 orca status", COORDS, ""),
    ("bash -c 'orca status'", COORDS, ""),
    ("echo \"$(orca account list --json)\"", COORDS, ""),
    # launch is the coordinators' door: the guard lets it through, launch refuses the rest
    ("engine/tools/launch rules tmp/x/p.md /Users/jswob/projects/trop --ids tmp/x/ids.txt", ALL, ""),
    # naming them, without running them, stays free
    ("grep -n orca engine/tools/launch.py", ALL, ""),
    ("echo 'claude and orca'", ALL, ""),
    ("git commit -m 'Add parser\n\nCo-Authored-By: Claude <noreply@anthropic.com>'", {"unset"}, ""),
    ("git commit -F - <<'EOF'\nAdd parser\n\nCo-authored-by: an AI\nEOF", {"unset"}, ""),
    # the harness's session lines are attribution too (the retro after M0, R-100), in a
    # commit, and in a pull request's or an issue's text or --body-file
    ("git commit -m 'feat(load): x' -m 'Claude-Session: https://claude.ai/code/session_x'", {"unset"}, ""),
    ("git commit -m 'feat(load): x\n\nhttps://claude.ai/code/session_x'", {"unset"}, ""),
    ("git commit -F engine/target/msg-session.txt", {"unset"}, ""),
    ("gh pr create --title t --body 'x\n\nhttps://claude.ai/code/session_x'", {"unset"}, ""),
    ("gh issue comment 9 --body 'Generated with [Claude Code](https://claude.com/claude-code)'", {"unset"}, ""),
    ("gh pr create --title t --body-file engine/target/msg-session.txt", {"unset"}, ""),
    ("gh pr edit 9 --body-file=engine/target/msg-session.txt", {"unset"}, ""),
    ("gh pr create --title t --body-file engine/target/msg-ok.txt", ALL, ""),
    ("git commit -m 'feat(load): refuse an unknown field' -m 'Issue: #56'", ALL, ""),
    ("echo x > ~/.claude/settings.json", NOT_BUILD, ""),
    ("echo x > \"$TALLY_GUARD_UNDEFINED_VAR\"", NOT_BUILD, ""),
    ("echo \"unbalanced", NOT_BUILD, ""),
    ("echo x > ~/.cargo/config.toml", NOT_BUILD, ""),
    ("echo x > ~/.claude.json", NOT_BUILD, ""),
    ("mkdir -p ../.cargo && cp /tmp/x ../.cargo/config.toml", NOT_BUILD, ""),  # F-9
    ("echo x > ../../.cargo/config.toml", NOT_BUILD, "engine"),
    ("echo x > /tmp/tally-guard-test-scratch.txt", ALL, ""),
    # F-2: shell syntax around the command word
    ("{ cp /tmp/x engine/spec/DONE.md; }", SPEC, ""),
    ("if true; then cp /tmp/x engine/spec/DONE.md; fi", SPEC, ""),
    ("if false; then :; else rm engine/tests/x; fi", TESTS, ""),
    ("for f in engine/spec/*.md; do rm \"$f\"; done", SPEC, ""),
    ("while true; do rm engine/tests/x; done", TESTS, ""),
    ("! rm engine/tests/x", TESTS, ""),
    ("echo `cp /tmp/x engine/spec/DONE.md`", SPEC, ""),
    ("echo \"$(cp /tmp/x engine/spec/DONE.md)\"", SPEC, ""),
    ("x=$(rm engine/clippy.toml);", RULES, ""),
    ("echo x > >(tee engine/spec/DONE.md)", SPEC, ""),
    ("diff <(rm engine/tests/x) /dev/null", TESTS, ""),
    ("nice -n 5 rm engine/spec/DONE.md", SPEC, ""),
    ("env -u HOME rm engine/spec/DONE.md", SPEC, ""),
    ("env -S 'rm engine/spec/DONE.md'", SPEC, ""),
    ("env -C engine rm spec/DONE.md", SPEC, ""),
    ("timeout -s KILL 5 rm engine/spec/DONE.md", SPEC, ""),
    ("timeout --signal=KILL 5 rm engine/tests/x", TESTS, ""),
    ("ls engine/spec | xargs -n 1 rm", SPEC, ""),
    ("xargs -I {} cp {} engine/spec/DONE.md < /dev/null", SPEC, ""),
    ("stdbuf -o0 cp /tmp/x engine/spec/DONE.md", SPEC, ""),
    ("sudo -u root rm engine/spec/DONE.md", SPEC, ""),
    ("flock /tmp/tally-guard-lock rm engine/spec/DONE.md", SPEC, ""),
    ("flock -n /tmp/tally-guard-lock -c 'rm engine/tests/x'", TESTS, ""),
    ("ionice -c 3 rm engine/tests/x", TESTS, ""),
    ("caffeinate -i rm engine/tests/x", TESTS, ""),
    ("unbuffer rm engine/tests/x", TESTS, ""),
    ("echo `date` > /tmp/tally-guard-date.txt", ALL, ""),
    ("echo \"$(cat engine/spec/DONE.md)\" | head", ALL, ""),
    # F-3: inline code is the script, so the operands after it are checked
    ("perl -pi -e 's/a/b/; s/c/d/' engine/spec/DONE.md", SPEC, ""),
    ("perl -i -ne 'print' engine/deny.toml", RULES, ""),
    ("perl -pi -es/a/b/ engine/deny.toml", RULES, ""),
    ("ruby -i -pe 'gsub(/a/, \"b\")' engine/tests/x", TESTS, ""),
    ("python3 -c \"import sys; open(sys.argv[1], 'w')\" engine/clippy.toml", RULES, ""),
    ("node -e \"require('fs').writeFileSync(process.argv[1], '')\" engine/spec/DONE.md", SPEC, ""),
    ("sed -i --expression='s/a/b/' engine/spec/DONE.md", SPEC, ""),
    ("sed -i -es/a/b/ engine/spec/DONE.md", SPEC, ""),
    ("python3 -c 'print(1)'", ALL, ""),
    ("perl -ne 'print' /tmp/tally-guard-x.txt", ALL, ""),
    # issue #15, kept: a bare word that names a protected folder from the cwd is that
    # folder, whatever it means to the program (`fix.py engine` may write there); an
    # option's attached value that is a bare word isn't read, so T's runner takes
    # `--interp=engine`
    ("python3 -I -B engine/tests/run.py --interp engine", set(), ""),
    ("python3 -I -B tmp/t1/fix.py engine", set(), ""),
    ("python3 -I -B fix.py tests", TESTS, "engine"),
    ("python3 -I -B run.py --interp engine", TESTS, "engine/tests"),
    ("python3 -I -B engine/tests/run.py --interp=engine", ALL, ""),
    ("python3 -I -B engine/tests/run.py --interp refcore", ALL, ""),
    # issue #20: an attached value with a slash or a file extension is read like an
    # operand, a number or a bare word isn't
    ("python3 -I -B tmp/t1/x.py --out=engine/spec/DONE.md", SPEC, ""),
    ("python3 -I -B tmp/t1/x.py -oengine/spec/DONE.md", SPEC, ""),
    ("python3 -I -B tmp/t1/x.py -o=engine/deny.toml", RULES, ""),
    ("node tmp/t1/x.js --out=engine/spec/DONE.md", SPEC, ""),
    ("python3 -I -B x.py --out=DONE.md", SPEC, "engine/spec"),
    ("python3 -I -B engine/tests/run.py --jobs=2 --ratio=1.5", ALL, ""),
    ("python3 -I -B -Wignore -Xutf8 tmp/t1/read.py", ALL, ""),
    # and inline code, a here-document's too, can't tell a read from a write: naming a
    # path the role can't write refuses it; a script in a file isn't opened
    ("python3 - <<'EOF'\nprint(open('engine/spec/BUILD-ORDER.md').read())\nEOF", SPEC, ""),
    ("python3 -I -B tmp/t1/read.py", ALL, ""),
    # F-4: writers and their targets
    ("rustfmt engine/fuzz/fuzz_targets/parse.rs", RULES, ""),
    ("rustfmt --edition 2024 engine/crates/tally/src/lib.rs", BUILD, ""),
    ("rustfmt --check engine/fuzz/fuzz_targets/parse.rs", ALL, ""),
    ("cargo fmt --manifest-path fuzz/Cargo.toml", RULES, "engine"),
    ("cargo fmt", set(), "engine"),  # the workspace holds T's runner
    ("cargo fmt --all", set(), "engine"),
    ("cargo fmt -p tally -p tally-cli", BUILD, "engine"),
    ("cargo fmt", BUILD, "engine/crates/tally"),
    ("cargo fmt -p tally-runner", TESTS, "engine"),
    ("cargo fmt --all --check", ALL, "engine"),
    ("cargo fmt -- --check", ALL, "engine"),
    ("cargo clippy --fix --allow-dirty --all-targets", set(), "engine"),
    ("cargo clippy --fix --allow-dirty -p tally", BUILD, "engine"),
    ("cargo clippy --all-targets -- -D warnings", ALL, "engine"),
    ("cargo fix --allow-dirty -p tally-cli", BUILD, "engine"),
    ("cargo add serde --manifest-path crates/tally/Cargo.toml", BUILD, "engine"),
    ("cargo add serde -p tally-runner", TESTS, "engine"),
    ("cargo remove serde", BUILD, "engine/crates/tally"),
    ("cargo +nightly fmt --manifest-path engine/fuzz/Cargo.toml", RULES, ""),
    ("tar -xf /tmp/x.tar -C engine/spec", SPEC, ""),
    ("tar xzf /tmp/x.tgz --directory=engine/tests", TESTS, ""),
    ("tar -xf /tmp/x.tar", SPEC, "engine/spec"),
    ("tar -czf engine/spec/x.tgz /tmp/y", SPEC, ""),
    ("tar -tf /tmp/x.tar", ALL, ""),
    ("tar -cf /tmp/tally-guard.tar engine/spec", ALL, ""),
    ("unzip -o /tmp/x.zip -d engine/tests", TESTS, ""),
    ("unzip /tmp/x.zip", TESTS, "engine/tests"),
    ("unzip -l /tmp/x.zip", ALL, ""),
    ("curl -sSo engine/spec/DONE.md https://example.invalid/x", SPEC, ""),
    ("curl --output engine/tests/x https://example.invalid/x", TESTS, ""),
    ("curl -O https://example.invalid/DONE.md", SPEC, "engine/spec"),
    ("curl -s https://example.invalid/x > /tmp/tally-guard-x.txt", ALL, ""),
    ("wget -O engine/spec/DONE.md https://example.invalid/x", SPEC, ""),
    ("wget https://example.invalid/x", TESTS, "engine/tests"),
    ("sort -o engine/spec/DONE.md /tmp/x", SPEC, ""),
    ("sort -uo engine/tests/x /tmp/x", TESTS, ""),
    ("sort --output=engine/clippy.toml /tmp/x", RULES, ""),
    ("sort engine/spec/DONE.md | head", ALL, ""),
    ("uniq /tmp/x engine/tests/x", TESTS, ""),
    ("uniq engine/spec/DONE.md", ALL, ""),
    ("ditto /tmp/x engine/spec/DONE.md", SPEC, ""),
    ("vim -es -c '%s/a/b/' -c 'wq' engine/spec/DONE.md", SPEC, ""),
    ("ex -sc '%s/a/b/|x' engine/clippy.toml", RULES, ""),
    ("vim -es -c 'w engine/spec/DONE.md' -c 'q' /tmp/x", SPEC, ""),
    ("ed -s engine/tests/x < /tmp/x.ed", TESTS, ""),
    ("patch -p1 < /tmp/x.diff", NOT_BUILD, ""),
    ("patch -i /tmp/x.diff", NOT_BUILD, ""),
    ("patch engine/crates/tally/src/lib.rs /tmp/x.diff", BUILD, ""),
    # F-5: a hard link is a second name for its source
    ("ln engine/spec/DONE.md engine/crates/tally/src/h.md", set(), ""),
    ("ln engine/spec/DONE.md /tmp/tally-guard-h", SPEC, ""),
    ("cp -l engine/spec/DONE.md /tmp/tally-guard-h", SPEC, ""),
    ("cp --link engine/tests/x /tmp/tally-guard-h", TESTS, ""),
    ("ln -s engine/spec/DONE.md /tmp/tally-guard-h", ALL, ""),
    ("ln -sf engine/spec/DONE.md /tmp/tally-guard-h", ALL, ""),
    # F-8: R-100 reads the message file and refuses a computed message
    ("git commit -F engine/target/msg-ai.txt", {"unset"}, ""),
    ("git commit -aF engine/target/msg-ai.txt", {"unset"}, ""),
    ("git commit --file=engine/target/msg-ai.txt", {"unset"}, ""),
    ("git commit -F msg-ai.txt", {"unset"}, "engine/target"),
    ("git commit -F engine/target/msg-ok.txt", ALL, ""),
    ("git commit -F engine/target/missing.txt", {"unset"}, ""),
    ("git commit -m \"$(cat engine/target/msg-ok.txt)\"", {"unset"}, ""),
    ("M=$(cat engine/target/msg-ok.txt); git commit -m \"$M\"", {"unset"}, ""),
    ("git commit -m 'Rename `parse` to `read`; costs $0'", ALL, ""),
    ("cat engine/target/msg-ok.txt | git commit -F -", {"unset"}, ""),
    ("git commit -F - <<'EOF'\nAdd the parser\nEOF", ALL, ""),
    ("git commit -m \"$(cat <<'EOF'\nAdd the parser\nEOF\n)\"", ALL, ""),
    ("git commit -m \"$(cat <<'EOF'\nAdd the parser\n\nCo-Authored-By: Claude <noreply@anthropic.com>\nEOF\n)\"", {"unset"}, ""),
    ("git merge -m 'Merge\n\nCo-Authored-By: Claude <noreply@anthropic.com>' feature", {"unset"}, ""),
    ("git merge --no-ff -m 'Merge feature' feature", NOT_BUILD, ""),
    ("git tag -a v1 -F engine/target/msg-ai.txt", {"unset"}, ""),
    ("git tag -a v1 -m 'Release'", ALL, ""),
    ("git notes add -m 'Generated with Claude Code' HEAD", {"unset"}, ""),
    # R-132: no session pushes to master, deletes it, force-pushes it or merges a PR;
    # every role refused, unset included (the throwaway has master checked out)
    ("git push origin master", set(), ""),
    ("git push origin Master", set(), ""),
    ("git push origin HEAD:master", set(), ""),
    ("git push origin HEAD:refs/heads/master", set(), ""),
    ("git push origin feature:master", set(), ""),
    ("git push origin +master", set(), ""),
    ("git push origin +HEAD:master", set(), ""),
    ("git push -f origin master", set(), ""),
    ("git push --force origin master", set(), ""),
    ("git push --force-with-lease origin master", set(), ""),
    ("git push --force-with-lease=master:abc123 origin HEAD:master", set(), ""),
    ("git push origin :master", set(), ""),
    ("git push origin --delete master", set(), ""),
    ("git push -d origin master", set(), ""),
    ("git push --all origin", set(), ""),
    ("git push --mirror origin", set(), ""),
    ("git push --branches origin", set(), ""),
    ("git push --dry-run origin HEAD:master", set(), ""),
    ("git push -o ci.skip origin master", set(), ""),
    ("git push --repo=origin master", set(), ""),
    ("git push origin feature master", set(), ""),
    ("git -C engine push origin master", set(), ""),
    ("cd engine && git push origin master", set(), ""),
    ("bash -c 'git push origin master'", set(), ""),
    ("echo \"$(git push origin HEAD:master)\"", set(), ""),
    ("B=master; git push origin \"$B\"", set(), ""),
    ("git push", set(), ""),
    ("git push origin", set(), ""),
    ("git push -u origin HEAD", set(), "engine"),
    ("git push --follow-tags", set(), ""),
    ("gh pr merge 3", set(), ""),
    ("gh pr merge --squash --auto 3", set(), ""),
    ("gh -R jswob/trop pr merge 3", set(), ""),
    ("gh api -X PUT repos/jswob/trop/pulls/3/merge", set(), ""),
    ("gh api repos/jswob/trop/branches/master/protection -X DELETE", set(), ""),
    ("gh api -X PUT repos/jswob/trop/branches/master/protection --input /tmp/p.json", set(), ""),
    ("gh api -X PATCH repos/jswob/trop/git/refs/heads/master -f sha=abc -F force=true", set(), ""),
    ("gh api repos/jswob/trop/merges -f base=master -f head=feature", set(), ""),
    ("gh api graphql -f query='mutation { mergePullRequest(input: {pullRequestId: \"x\"}) { clientMutationId } }'", set(), ""),
    # R-132's controls: a branch, a tag, the PR's own commands
    ("git push -u origin rules/rulebook-home", ALL, ""),
    ("git push origin feature:feature", ALL, ""),
    ("git push origin master-notes", ALL, ""),
    ("git push origin v1", ALL, ""),
    ("git push origin refs/tags/v1", ALL, ""),
    ("git push origin --tags", ALL, ""),
    ("git push -o ci.skip origin rules/x", ALL, ""),
    ("gh pr create --title 'Rulebook home' --body 'Closes #3'", ALL, ""),
    ("gh pr view 3", ALL, ""),
    ("gh pr checks 3 --watch", ALL, ""),
    ("gh api repos/jswob/trop/pulls/3", ALL, ""),
    ("git log origin/master..HEAD", ALL, ""),
    ("echo 'git push origin master'", ALL, ""),
    # R-132 as amended (issue #18): the lead merges only through merge-pr and removes a
    # worktree only through worktree-done; every other role is refused both, in any form
    ("engine/tools/merge-pr 9", LEAD, ""),
    ("./tools/merge-pr 9", LEAD, "engine"),
    ("merge-pr 9", LEAD, "engine/tools"),
    ("TALLY_ROLE=lead engine/tools/merge-pr 9", LEAD, ""),
    ("env TALLY_ROLE=lead engine/tools/merge-pr 9", LEAD, ""),
    ("nice -n 10 engine/tools/merge-pr 9", LEAD, ""),
    ("echo 9 | xargs engine/tools/merge-pr", LEAD, ""),
    ("bash engine/tools/merge-pr 9", LEAD, ""),
    ("bash -c 'engine/tools/merge-pr 9'", LEAD, ""),
    ("echo \"$(engine/tools/merge-pr 9)\"", LEAD, ""),
    ("python3 -I -B engine/tools/merge_pr.py 9", LEAD, ""),
    # (inline code naming a rule file's path is refused to the lead too, by R-80's tripwire)
    ("python3 -c \"import subprocess; subprocess.run(['engine/tools/merge-pr', '9'])\"", set(), ""),
    ("cd engine/tools && python3 -c 'import merge_pr; merge_pr.main([\"9\"])'", LEAD, ""),
    ("engine/tools/Merge-PR 9", LEAD, ""),
    ("engine/tools/worktree-done ../trop-i13", LEAD, ""),
    ("python3 engine/tools/worktree_done.py ../trop-i13", LEAD, ""),
    ("sh -c 'engine/tools/worktree-done ../trop-i13'", LEAD, ""),
    # reading, diffing and committing them stays open to every role
    ("cat engine/tools/merge-pr", ALL, ""),
    ("grep -n refused engine/tools/merge_pr.py engine/tools/worktree_done.py", ALL, ""),
    # the checksum files' writer in a merge is every role's (the retro after M0, decision 3)
    ("engine/tools/sums", ALL, ""),
    ("engine/tools/sums --check", ALL, ""),
    ("cd engine && tools/sums", ALL, ""),
    ("git diff master -- engine/tools/merge_pr.py", ALL, ""),
    ("git add engine/tools/merge-pr engine/tools/worktree-done", ALL, ""),
    ("echo 'engine/tools/merge-pr 9'", ALL, ""),
    # and the lead is refused the raw merges like every role
    ("gh pr merge 9 --merge", set(), ""),
    ("gh pr merge 9 --merge --match-head-commit abc123", set(), ""),
    ("TALLY_ROLE=lead gh pr merge 9", set(), ""),
    # tmp/ is scratch for every role (issue #11)
    ("mkdir tmp/t1", ALL, ""),
    ("mkdir -p tmp/t1/deep", ALL, ""),
    ("echo ok > tmp/t1/x.md", ALL, ""),
    ("echo ok >> tmp/x.md", ALL, ""),
    ("cat > tmp/i11/log.md <<'EOF'\nnotes\nEOF", ALL, ""),
    ("touch tmp/i11/x.md && rm tmp/i11/x.md", ALL, ""),
    ("cp engine/spec/DONE.md tmp/t1/spec-copy.md", ALL, ""),
    ("rm -rf tmp/t1", ALL, ""),
    ("cd tmp && mkdir t1 && echo ok > t1/x.md", ALL, ""),
    ("echo ok > x.md", ALL, "tmp/t1"),
    ("cat tmp/active/issue5-brief.md", ALL, ""),
    # but not the sealed exam, its record or the master's briefs
    ("echo x > tmp/active/x.md", MASTER, ""),
    ("mkdir -p tmp/active/sub", MASTER, ""),
    ("cp /tmp/x tmp/Active/issue5-brief.md", MASTER, ""),
    ("sed -i '' 's/a/b/' tmp/active/issue5-brief.md", MASTER, ""),
    ("mkdir -p tmp/holdout/x", MASTER, ""),
    ("echo x > tmp/HOLDOUT/x.md", MASTER, ""),
    ("rm -rf tmp/cases-holdout", MASTER, ""),
    ("touch tmp/cases-holdout/x", MASTER, ""),
    ("python3 -c \"open('tmp/holdout/x','w')\"", MASTER, ""),
    ("rm -rf tmp", MASTER, ""),  # it holds all three
    ("cd tmp && rm -rf active", MASTER, ""),
    ("echo x > x.md", MASTER, "tmp/active"),
    ("echo x > tmp/notes/link-to-active/x.md", MASTER, ""),
    ("echo x > tmp/notes/link-to-holdout/x.md", MASTER, ""),
    ("echo x > tmp/notes/link-to-spec.md", SPEC, ""),
    # the seal (R-79, the retro after M0, decision 9): a search or listing that reaches the
    # sealed folders (here tmp/cases-holdout/, planted) or the hidden keys
    # (engine/tests/cases/*-hidden.md, planted) without excluding them is refused in every
    # role; the root .ignore keeps a plain rg off them, and a glob overrides it
    ("grep -rn needle .", set(), ""),
    ("grep -r needle", set(), ""),
    ("grep -rn needle engine", set(), ""),
    ("grep -Rl needle engine/tests", set(), ""),
    ("grep -rn needle engine --exclude-dir=cases-holdout", set(), ""),
    ("grep -rn needle . --exclude='*-hidden.md'", set(), ""),
    ("grep -rnl needle .", set(), "engine/tests"),
    ("cd engine/tests && grep -rn needle .", set(), ""),
    ("grep -d recurse needle engine", set(), ""),
    ("rg -u needle", set(), ""),
    ("rg --no-ignore needle engine", set(), ""),
    ("rg --no-ignore-dot -n needle engine/tests", set(), ""),
    ("rg -g '*.md' needle", set(), ""),
    ("rg --glob='*.md' -l needle engine", set(), ""),
    ("rg -u -g '!cases/*-hidden.md' needle engine", set(), ""),  # P9: a glob with a / is anchored at the root
    ("rg -uu --files", set(), ""),
    ("fd -u hidden", set(), ""),
    ("fd -I needle engine", set(), ""),
    ("find . -name '*.md'", set(), ""),
    ("find tmp -type f", set(), ""),
    ("find engine -name '*.md' -exec grep -l needle {} +", set(), ""),
    ("ls -R", set(), ""),
    ("ls -laR tmp", set(), ""),
    ("git grep needle", set(), ""),
    ("git grep -n needle -- engine/tests", set(), ""),
    ("git grep -n needle -- ':!*.rs'", set(), ""),
    ("git -C engine grep -l needle", set(), ""),
    ("grep needle engine/tests/cases/*.md", MASTER - LEAD, ""),
    ("grep -n needle engine/tests/cases/a-hidden.md", MASTER - LEAD, ""),
    ("cat engine/tests/cases/a-hidden.md", MASTER - LEAD, ""),
    ("head -5 cases/a-hidden.md", MASTER - LEAD, "engine/tests"),
    ("cat tmp/cases-holdout/key.md", MASTER - LEAD, ""),
    ("grep -rn needle tmp/cases-holdout", MASTER - LEAD, ""),
    ("ls -R tmp/cases-holdout", MASTER - LEAD, ""),
    # what stays open: a search that excludes them, or doesn't reach them; listing the
    # cases' names; hashing the hidden keys (TESTS.sha256), which isn't a search
    ("grep -rn needle engine/crates", ALL, ""),
    ("grep -rn needle engine --exclude='*-hidden.md'", ALL, ""),
    ("grep -rn --exclude=*-hidden.md needle engine/tests", ALL, ""),
    ("grep -rn needle . --exclude='*-hidden.md' --exclude-dir=cases-holdout --exclude-dir=holdout", ALL, ""),
    ("grep -rn needle . --exclude-dir=tmp --exclude-dir=cases", ALL, ""),
    ("grep -rn --include='*.rs' needle engine", ALL, ""),
    ("rg needle", ALL, ""),
    ("rg -n needle engine/tests", ALL, ""),
    ("rg -g '*.rs' needle engine", ALL, ""),
    ("rg -u -g '!**/*-hidden.md' -g '!tmp' needle", ALL, ""),
    ("rg -u -g '!*-hidden.md' needle engine", ALL, ""),
    ("fd -u -E '*-hidden.md' -E tmp needle", ALL, ""),
    ("fd needle", ALL, ""),
    ("find engine -name '*.rs'", ALL, ""),
    ("find . -path ./tmp -prune -o -name '*.md' -print", ALL, ""),
    ("find . -name tmp -prune -o -type f -print", ALL, ""),
    ("find . -not -path '*/tmp/*' -name '*.md'", ALL, ""),
    ("find . -maxdepth 1", ALL, ""),
    ("ls -R engine/crates", ALL, ""),
    ("ls engine/tests/cases", ALL, ""),
    ("ls tmp", ALL, ""),
    ("git grep needle -- ':!*-hidden.md'", ALL, ""),
    ("git grep -n needle -- engine/crates", ALL, ""),
    ("git grep needle -- . ':(exclude)engine/tests/cases/*-hidden.md'", ALL, ""),
    ("cat engine/tests/cases/a.md", ALL, ""),
    ("grep -n needle engine/tests/cases/a.md", ALL, ""),
    ("shasum -a 256 engine/tests/cases/*.md", ALL, ""),
]


# the Engine workflow's jobs that make up check full (R-77, 2026-11-13), each with a job id
ENGINE_GROUPS = ["lint", "dev-gating", "dev-gating-2", "dev-tests", "release-tests", "release-tests-2", "release-gating", "release-gating-2", "release-binary", "fuzz",
                 "rules-selftest-1", "rules-selftest-2", "rules-selftest-3", "rules-selftest-4"]
ENGINE_STEPS = {"check groups": "engine/tools/check groups",
                **{f"check {g}": f"engine/tools/check group {g}" for g in ENGINE_GROUPS},
                "engine gate": "The engine jobs passed or were skipped"}
ENGINE_JOB_IDS = {name: str(124674870333 + i) for i, name in enumerate(ENGINE_STEPS)}
# merge-pr's input, recorded from GitHub for PR #17 on 2026-10-31 (`gh pr view 17 --json
# …`, `gh api …/pulls/17/files`, `gh api …/actions/jobs/124674870333`) and trimmed; its
# state and mergeable set as an open PR's would be, and a status added (issue #18)
HEAD_SHA = "e4994fc3977be78f70fd97129fbf70d21c788092"
RECORDED_PR = {
    "number": 17, "state": "OPEN", "baseRefName": "master", "headRefName": "tests/before-s",
    "headRefOid": HEAD_SHA, "isCrossRepository": False, "mergeable": "MERGEABLE", "changedFiles": 3,
    "body": "Closes #5. Session T1, role `tests`; writes `engine/tests/**` only.",
    "statusCheckRollup": [
        {"__typename": "CheckRun", "conclusion": "SUCCESS", "name": "changes", "status": "COMPLETED", "workflowName": "CI",
         "detailsUrl": "https://github.com/jswob/trop/actions/runs/41247837439/job/124674870431"},
        # check full as CI's jobs (R-77, 2026-11-13): written in the recorded form, one per job
        *({"__typename": "CheckRun", "conclusion": "SUCCESS", "name": name, "status": "COMPLETED", "workflowName": "Engine",
           "detailsUrl": f"https://github.com/jswob/trop/actions/runs/41247837446/job/{job_id}"}
          for name, job_id in ENGINE_JOB_IDS.items()),
        {"__typename": "CheckRun", "conclusion": "SKIPPED", "name": "lint-and-typecheck", "status": "COMPLETED", "workflowName": "CI",
         "detailsUrl": "https://github.com/jswob/trop/actions/runs/41247837439/job/124674907210"},
        {"__typename": "CheckRun", "conclusion": "SUCCESS", "name": "counts and instructions (gate 12, Linux)", "status": "COMPLETED",
         "workflowName": "Engine", "detailsUrl": "https://github.com/jswob/trop/actions/runs/41247837446/job/124674870139"},
        {"__typename": "CheckRun", "conclusion": "NEUTRAL", "name": "mutants baseline", "status": "COMPLETED", "workflowName": "Engine",
         "detailsUrl": "https://github.com/jswob/trop/actions/runs/41247837446/job/124674871342"},
        {"__typename": "StatusContext", "context": "ci/extra", "state": "SUCCESS", "targetUrl": "https://example.invalid/x"},
    ],
}
RECORDED_FILES = [
    {"filename": "engine/tests/INTERFACE.md", "previous_filename": None, "status": "added"},
    {"filename": "engine/tests/README.md", "previous_filename": None, "status": "modified"},
    {"filename": "engine/tests/TESTS.sha256", "previous_filename": None, "status": "added"},
]
# each Engine job in the recorded form of check full's job (`gh api …/actions/jobs/124674870333`),
# its main step renamed (R-77, 2026-11-13); commit-check runs in `check groups`
RECORDED_JOBS = {
    job_id: {
        "id": int(job_id), "head_sha": HEAD_SHA, "name": name, "status": "completed", "conclusion": "success",
        "workflow_name": "Engine",
        "steps": [
            {"conclusion": "success", "name": "Set up job", "status": "completed"},
            {"conclusion": "success", "name": "Install the toolchains and the cargo tools", "status": "completed"},
            {"conclusion": "success", "name": ENGINE_STEPS[name], "status": "completed"},
            *([{"conclusion": "success", "name": "engine/tools/commit-check", "status": "completed"}]
              if name == "check groups" else []),
            {"conclusion": "skipped", "name": "Run actions/upload-artifact@cf430e030ddbb5b0abf93d22962f4752f3646cd9", "status": "completed"},
            {"conclusion": "success", "name": "Complete job", "status": "completed"},
        ],
    }
    for name, job_id in ENGINE_JOB_IDS.items()
}
# a stand-in for gh: it answers from the recorded files in $FAKE_GH and logs every call
FAKE_GH = '''#!/usr/bin/env python3
import json, os, sys
d = os.environ["FAKE_GH"]
a = sys.argv[1:]
with open(os.path.join(d, "calls.log"), "a") as log:
    log.write(json.dumps(a) + "\\n")
def out(name):
    p = os.path.join(d, name)
    if not os.path.exists(p):
        sys.exit(f"fake gh: no {name}")
    sys.stdout.write(open(p).read())
if a[:2] == ["pr", "view"] and "mergeCommit" in a:
    out("merged.json")
elif a[:2] == ["pr", "view"]:
    out("pr.json")
elif a[:2] == ["pr", "merge"]:
    out("merge.out")
elif a[:1] == ["api"] and any(x.endswith("/files?per_page=100") for x in a):
    files = json.load(open(os.path.join(d, "files.json")))
    sys.stdout.write("".join(json.dumps(f) + "\\n" for f in files))
elif a[:1] == ["api"] and any("/actions/jobs/" in x for x in a):
    job_id = [x for x in a if "/actions/jobs/" in x][0].rsplit("/", 1)[1]
    jobs = json.load(open(os.path.join(d, "jobs.json")))
    if job_id not in jobs:
        sys.exit(f"fake gh: no job {job_id}")
    sys.stdout.write(json.dumps(jobs[job_id]))
else:
    sys.exit(f"fake gh: unexpected call {a}")
'''


def mutate(change):
    """The recorded (pr, files, jobs), changed by `change`, a function of the three."""
    pr, files, jobs = json.loads(json.dumps([RECORDED_PR, RECORDED_FILES, RECORDED_JOBS]))
    change(pr, files, jobs)
    return pr, files, jobs


def set_check(name, **fields):
    def change(pr, files, job):
        for c in pr["statusCheckRollup"]:
            if c.get("name") == name or c.get("context") == name:
                c.update(fields)
    return change


def touch(*paths, previous=None):
    def change(pr, files, job):
        for p in paths:
            files.append({"filename": p, "previous_filename": previous, "status": "renamed" if previous else "modified"})
        pr["changedFiles"] = len(files)
    return change


def set_step(job_name, name, conclusion):
    def change(pr, files, jobs):
        for s in jobs[ENGINE_JOB_IDS[job_name]]["steps"]:
            if s["name"] == name:
                s["conclusion"] = conclusion
    return change


def drop_step(job_name, name):
    def change(pr, files, jobs):
        job = jobs[ENGINE_JOB_IDS[job_name]]
        job["steps"] = [s for s in job["steps"] if s["name"] != name]
    return change


def outside_only(pr, files, job):
    files[:] = [{"filename": "README.md", "previous_filename": None, "status": "modified"}]
    pr["changedFiles"] = 1
    pr["statusCheckRollup"] = [c for c in pr["statusCheckRollup"] if c.get("workflowName") != "Engine"]


def drop_check(name):
    def change(pr, files, jobs):
        pr["statusCheckRollup"] = [c for c in pr["statusCheckRollup"] if c.get("name") != name]
    return change


def old_check_full(pr, files, jobs):
    """The workflow before 2026-11-13: one `check full` job and the gate, no groups."""
    rollup = [c for c in pr["statusCheckRollup"] if c.get("name") not in ENGINE_STEPS or c.get("name") == "engine gate"]
    pr["statusCheckRollup"] = rollup + [{"__typename": "CheckRun", "conclusion": "SUCCESS", "name": "check full",
                                         "status": "COMPLETED", "workflowName": "Engine",
                                         "detailsUrl": "https://github.com/jswob/trop/actions/runs/41247837446/job/124674870333"}]


def both(*changes):
    def change(pr, files, job):
        for c in changes:
            c(pr, files, job)
    return change


def field(key, value):
    def change(pr, files, job):
        pr[key] = value
    return change


def job_field(job_name, key, value):
    def change(pr, files, jobs):
        jobs[ENGINE_JOB_IDS[job_name]][key] = value
    return change


# (label, a change to the recorded input, the words the refusal must hold, or None: it merges)
MERGES = [
    ("the recorded PR", lambda *_: None, None),
    ("a PR outside the engine without check full", outside_only, None),
    ("a neutral and a skipped check", set_check("lint-and-typecheck", conclusion="SKIPPED"), None),
    ("Closes in lower case", field("body", "Some work.\n\ncloses #12"), None),
    ("commit-check skipped", set_step("check groups", "engine/tools/commit-check", "skipped"), None),
    ("commit-check absent", drop_step("check groups", "engine/tools/commit-check"), None),
    ("a merged PR", field("state", "MERGED"), "not open"),
    ("a closed PR", field("state", "CLOSED"), "not open"),
    ("a base other than master", field("baseRefName", "engine"), "not master"),
    ("master as the head", field("headRefName", "master"), "head is master"),
    ("a fork's branch", field("isCrossRepository", True), "isn't a branch of this repo"),
    ("a milestone branch", field("headRefName", "build/m0"), "milestone"),
    ("a milestone branch in another case", field("headRefName", "Build/S"), "milestone"),
    ("no Closes line", field("body", "Session T1's work."), "Closes #<issue>"),
    ("Closes without a number", field("body", "Closes the issue"), "Closes #<issue>"),
    ("an empty body", field("body", None), "Closes #<issue>"),
    ("conflicting", field("mergeable", "CONFLICTING"), "not MERGEABLE"),
    ("mergeable unknown", field("mergeable", "UNKNOWN"), "not MERGEABLE"),
    ("a failed check", set_check("counts and instructions (gate 12, Linux)", conclusion="FAILURE"), "ended FAILURE"),
    ("a cancelled check", set_check("changes", conclusion="CANCELLED"), "ended CANCELLED"),
    ("a timed-out check", set_check("changes", conclusion="TIMED_OUT"), "ended TIMED_OUT"),
    ("an action-required check", set_check("changes", conclusion="ACTION_REQUIRED"), "ended ACTION_REQUIRED"),
    ("a queued check", set_check("changes", status="QUEUED", conclusion=""), "pending"),
    ("a running check", set_check("check lint", status="IN_PROGRESS", conclusion=""), "pending"),
    ("a pending status", set_check("ci/extra", state="PENDING"), "pending"),
    ("an expected status", set_check("ci/extra", state="EXPECTED"), "pending"),
    ("a failed status", set_check("ci/extra", state="FAILURE"), "is FAILURE"),
    ("an errored status", set_check("ci/extra", state="ERROR"), "is ERROR"),
    ("no checks at all", field("statusCheckRollup", []), "no check ran"),
    ("a check of an unknown kind", field("statusCheckRollup", [{"__typename": "Other"}]), "unknown kind"),
    # check full as CI's jobs (R-77, 2026-11-13): each group's job, the groups' check and the
    # gate, every one on the head commit with its step passed
    ("an engine PR without a group's job", drop_check("check release-gating"), "`check release-gating` didn't run"),
    ("an engine PR without a shard's job", drop_check("check rules-selftest-4"), "`check rules-selftest-4` didn't run"),
    ("an engine PR without the groups' check", drop_check("check groups"), "`check groups` didn't run"),
    ("an engine PR without the gate", drop_check("engine gate"), "`engine gate` didn't run"),
    ("a group's job in another workflow", set_check("check fuzz", workflowName="CI"), "`check fuzz` didn't run"),
    ("a group's job with no job link", set_check("check lint", detailsUrl="https://example.invalid/x"), "couldn't be read"),
    ("a group's job on another commit", job_field("check dev-tests", "head_sha", "0" * 40), "not on the head commit"),
    ("the gate's job on another commit", job_field("engine gate", "head_sha", "0" * 40), "not on the head commit"),
    ("a group's job failed", job_field("check release-tests", "conclusion", "failure"), "job ended failure"),
    ("a group's step failed", set_step("check lint", "engine/tools/check group lint", "failure"),
     "step `engine/tools/check group lint` didn't pass"),
    ("a group's step absent", drop_step("check rules-selftest-2", "engine/tools/check group rules-selftest-2"),
     "step `engine/tools/check group rules-selftest-2` didn't pass (missing)"),
    ("the groups' check failed", set_step("check groups", "engine/tools/check groups", "failure"),
     "step `engine/tools/check groups` didn't pass"),
    ("the gate's step failed", set_step("engine gate", "The engine jobs passed or were skipped", "failure"),
     "`engine gate` job's step"),
    ("the old single check full only", old_check_full, "`check lint` didn't run"),
    ("commit-check failed", set_step("check groups", "engine/tools/commit-check", "failure"), "commit-check` ended failure"),
    ("files missing from GitHub's list", field("changedFiles", 4000), "can't be checked"),
    ("a PR outside the engine changing the CI", both(outside_only, touch(".github/workflows/engine.yml")), "walls"),
]
for wall in ("engine/tools/guard.py", "engine/tools/guard", "engine/tools/merge-pr", "engine/tools/merge_pr.py",
             "engine/tools/worktree-done", "engine/tools/worktree_done.py", "engine/tools/check.py", "engine/tools/check",
             "engine/tools/check_frozen.py", "engine/tools/check-frozen", "engine/tools/RULES.sha256",
             ".claude/settings.json", ".github/workflows/engine.yml"):
    MERGES.append((f"a PR changing {wall}", touch(wall), "walls"))
MERGES += [
    ("a wall renamed away", touch("engine/tools/old-guard.py", previous="engine/tools/guard.py"), "walls"),
    ("a wall in another case", touch("Engine/Tools/Guard.py"), "walls"),
]


def merge_pr_checks(root, expect, failures):
    """merge-pr on the recorded input: every role but the lead refused before gh is asked;
    the lead's merges and each refusal, with gh a stand-in that logs its calls."""
    bin_dir = os.path.join(root, "fake-bin")
    os.makedirs(bin_dir)
    with open(os.path.join(bin_dir, "gh"), "w", encoding="utf-8") as f:
        f.write(FAKE_GH)
    os.chmod(os.path.join(bin_dir, "gh"), 0o755)
    data = os.path.join(root, "fake-gh")

    def run(argv, role, pr, files, jobs, extra=None):
        shutil.rmtree(data, ignore_errors=True)
        os.makedirs(data)
        for name, value in (("pr.json", pr), ("files.json", files), ("jobs.json", jobs),
                            ("merged.json", {"mergeCommit": {"oid": "f00d" * 10}})):
            with open(os.path.join(data, name), "w", encoding="utf-8") as f:
                json.dump(value, f)
        with open(os.path.join(data, "merge.out"), "w", encoding="utf-8") as f:
            f.write("")
        env = {k: v for k, v in os.environ.items() if k != "TALLY_ROLE"}
        env.update({"FAKE_GH": data, "PATH": bin_dir + os.pathsep + env.get("PATH", "")}, **(extra or {}))
        if role != "unset":
            env["TALLY_ROLE"] = role
        r = subprocess.run([os.path.join(root, "engine/tools/merge-pr"), *argv], capture_output=True, text=True,
                           env=env, cwd=root, check=False)
        log = os.path.join(data, "calls.log")
        calls = [json.loads(line) for line in open(log, encoding="utf-8")] if os.path.exists(log) else []
        return r, calls

    recorded = mutate(lambda *_: None)
    for role in ROLES:
        if role == "lead":
            continue
        r, calls = run(["17"], role, *recorded)
        expect(f"merge-pr as {role} refuses", r.returncode, 1, r.stderr)
        if calls or "only the lead" not in r.stderr:
            failures.append(f"merge-pr as {role}: asked gh {calls} or said {r.stderr.strip()[:200]!r}")
    for argv in ([], ["17", "18"], ["abc"], ["0"], ["17;x"]):
        r, calls = run(argv, "lead", *recorded)
        expect(f"merge-pr {argv} as lead: usage", r.returncode, 2, r.stderr)
    for label, change, says in MERGES:
        r, calls = run(["17"], "lead", *mutate(change))
        merged = [c for c in calls if c[:2] == ["pr", "merge"]]
        if says is None:
            expect(f"merge-pr, {label}: merges", r.returncode, 0, r.stderr)
            want = [["pr", "merge", "17", "--merge", "--match-head-commit", HEAD_SHA]]
            if merged != want or "f00d" not in r.stdout:
                failures.append(f"merge-pr, {label}: merged {merged}, said {r.stdout.strip()[:200]!r}")
        else:
            expect(f"merge-pr, {label}: refuses", r.returncode, 1, r.stderr)
            if merged or says not in r.stderr:
                failures.append(f"merge-pr, {label}: merged {merged}, or the refusal lacks {says!r}: {r.stderr.strip()[:300]}")
    # gh failing is a refusal: fail closed
    r, calls = run(["17"], "lead", *recorded, extra={"FAKE_GH": os.path.join(root, "nowhere")})
    expect("merge-pr when gh fails: refuses", r.returncode, 1, r.stderr)


def worktree_done_checks(root, expect, failures):
    """worktree-done on scratch worktrees of a throwaway clone with its own origin: the
    lead's removal of a clean, merged one, and each refusal, every other role refused;
    then launch --worktree on the same clone. None reaches the Mac's own Orca."""
    git_id = ["-c", "user.name=guard-test", "-c", "user.email=guard-test@example.invalid"]

    def git(cwd, *args):
        subprocess.run(["git", "-C", cwd, *git_id, *args], check=True, capture_output=True)

    origin = os.path.join(root, "wt-origin.git")
    main_tree = os.path.join(root, "wt-main")
    subprocess.run(["git", "init", "-q", "--bare", "--initial-branch=master", origin], check=True)
    subprocess.run(["git", "clone", "-q", origin, main_tree], check=True, capture_output=True)
    git(main_tree, "commit", "-q", "--allow-empty", "-m", "base")
    git(main_tree, "push", "-q", "origin", "master")

    def tree(name, merged=True, dirty=None, detach=False):
        path = os.path.join(root, f"wt-{name}")
        git(main_tree, "worktree", "add", "-q", "-b", f"x/{name}", path, "origin/master")
        git(path, "commit", "-q", "--allow-empty", "-m", f"work on {name}")
        if merged:
            git(main_tree, "fetch", "-q", "origin")
            git(main_tree, "merge", "-q", "--no-ff", "-m", f"Merge {name}", f"x/{name}")
            git(main_tree, "push", "-q", "origin", "master")
        if detach:
            git(path, "switch", "-q", "--detach")
        if dirty:
            with open(os.path.join(path, dirty), "w", encoding="utf-8") as f:
                f.write("x\n")
        return path

    def run(path, role, cwd=main_tree):
        env = {k: v for k, v in os.environ.items() if k != "TALLY_ROLE"} | {"TALLY_ORCA": os.path.join(root, "no-such-orca")}
        if role != "unset":
            env["TALLY_ROLE"] = role
        return subprocess.run([os.path.join(root, "engine/tools/worktree-done"), path], capture_output=True,
                              text=True, env=env, cwd=cwd, check=False)

    def branches():
        out = subprocess.run(["git", "-C", main_tree, "branch", "--format=%(refname:short)"], capture_output=True, text=True, check=True)
        return set(out.stdout.split())

    done = tree("done")
    for role in ROLES:
        if role == "lead":
            continue
        r = run(done, role)
        expect(f"worktree-done as {role} refuses", r.returncode, 1, r.stderr)
        if not os.path.isdir(done) or "only the lead" not in r.stderr:
            failures.append(f"worktree-done as {role}: removed it, or said {r.stderr.strip()[:200]!r}")
    unmerged = tree("unmerged", merged=False)
    edited = tree("edited")
    with open(os.path.join(edited, "README"), "w", encoding="utf-8") as f:
        f.write("x\n")
    git(edited, "add", "README")
    refusals = [
        ("an unmerged branch", unmerged, "isn't merged"),
        ("an untracked file", tree("untracked", dirty="notes.txt"), "isn't clean"),
        ("a staged change", edited, "isn't clean"),
        ("a detached HEAD", tree("detached", detach=True), "detached HEAD"),
        ("the main checkout", main_tree, "main checkout"),
        ("a folder that isn't a checkout", os.path.join(root, "engine", "target"), "isn't the top"),
        ("a folder inside a checkout", os.path.join(main_tree, "sub"), "isn't the top"),
        ("a path that doesn't exist", os.path.join(root, "wt-none"), "isn't a folder"),
        ("another repo", root, "another repo"),
    ]
    os.makedirs(os.path.join(main_tree, "sub"), exist_ok=True)
    for label, path, says in refusals:
        before = branches()
        r = run(path, "lead")
        expect(f"worktree-done, {label}: refuses", r.returncode, 1, r.stderr)
        gone = label != "a path that doesn't exist" and not os.path.exists(path)
        if says not in r.stderr or gone or branches() != before:
            failures.append(f"worktree-done, {label}: lacks {says!r} or changed something: {r.stderr.strip()[:300]}")
    r = run(done, "lead", cwd=done)
    expect("worktree-done of the checkout it runs from: refuses", r.returncode, 1, r.stderr)
    # --target-only frees engine/target/ of a worktree whose pull request waits (decision 5):
    # unmerged and dirty are fine; the worktree, its branch and its other files stay
    waiting = tree("waiting", merged=False, dirty="notes.txt")
    os.makedirs(os.path.join(waiting, "engine", "target", "debug"))
    with open(os.path.join(waiting, "engine", "target", "debug", "big"), "w", encoding="utf-8") as f:
        f.write("x" * 4096)

    def run_target(path, role, cwd=main_tree):
        env = {k: v for k, v in os.environ.items() if k != "TALLY_ROLE"}
        if role != "unset":
            env["TALLY_ROLE"] = role
        return subprocess.run([os.path.join(root, "engine/tools/worktree-done"), "--target-only", path], capture_output=True,
                              text=True, env=env, cwd=cwd, check=False)

    r = run_target(waiting, "build")
    expect("worktree-done --target-only as build refuses", r.returncode, 1, r.stderr)
    r = run_target(main_tree, "lead")
    expect("worktree-done --target-only of the main checkout refuses", r.returncode, 1, r.stderr)
    before = branches()
    r = run_target(waiting, "lead")
    expect("worktree-done --target-only of a waiting worktree as lead", r.returncode, 0, r.stderr)
    if os.path.exists(os.path.join(waiting, "engine", "target")) or not os.path.isfile(os.path.join(waiting, "notes.txt")) \
            or branches() != before or "freed" not in r.stdout:
        failures.append(f"worktree-done --target-only: target/ still there, or more removed: {r.stdout.strip()[:200]} {r.stderr.strip()[:200]}")
    for argv in ([], ["a", "b"]):
        r = subprocess.run([os.path.join(root, "engine/tools/worktree-done"), *argv], capture_output=True, text=True,
                           env={**os.environ, "TALLY_ROLE": "lead"}, cwd=main_tree, check=False)
        expect(f"worktree-done {argv}: usage", r.returncode, 2, r.stderr)
    r = run(done, "lead")
    expect("worktree-done of a clean, merged worktree as lead", r.returncode, 0, r.stderr)
    if os.path.exists(done) or "x/done" in branches() or "removed" not in r.stdout:
        failures.append(f"worktree-done as lead: the worktree or its branch is still there: {r.stdout.strip()[:200]} {r.stderr.strip()[:200]}")
    launch_worktree_checks(root, main_tree, expect, failures)


def launch_usage_checks(root, expect, failures):
    """launch and usage, the coordinator's tools (the retro after M0, decision 4): launch's
    dry run on the throwaway and its refusals; usage on planted transcripts, an id listed
    twice and a call in two files counted once. The model and the effort come from the
    job (engine/PLAYBOOK.md, D2 and D3; 2026-11-15), and a Fable session's cost is split
    out by model and counted at Fable's list price. No session is started, and nothing
    here reaches the Mac's own Orca (TALLY_ORCA) or reads the caller's session."""
    prompt = os.path.join(root, "engine", "target", "prompt.txt")
    ids = os.path.join(root, "engine", "target", "run", "ids.txt")
    os.makedirs(os.path.dirname(ids), exist_ok=True)
    with open(prompt, "w", encoding="utf-8") as f:
        f.write("You are T. Read the brief.\n")

    def launch(*args, role="lead", extra=None):
        dropped = ("TALLY_ROLE", "CLAUDE_CONFIG_DIR", "CLAUDE_CODE_SESSION_ID")
        env = {k: v for k, v in os.environ.items() if k not in dropped} | {"TALLY_ORCA": os.path.join(root, "no-such-orca")}
        env |= extra or {}
        if role != "unset":
            env["TALLY_ROLE"] = role
        return subprocess.run([os.path.join(root, "engine/tools/launch"), *args], capture_output=True, text=True,
                              env=env, cwd=root, check=False)

    r = launch("tests", prompt, root, "--ids", ids, "--dry-run", "--headless")
    expect("launch --headless --dry-run as lead", r.returncode, 0, r.stderr)
    for says in ("TALLY_ROLE=tests", "CARGO_BUILD_JOBS=6", "NEXTEST_TEST_THREADS=6", "nice -n 10",
                 "--output-format json", "--session-id", "--effort xhigh", "job tests", "--model claude-opus-5-6",
                 "dry run: nothing started"):
        if says not in r.stdout:
            failures.append(f"launch --headless --dry-run: its command lacks {says!r}: {r.stdout.strip()[:300]}")
    if "`orca status`" in r.stdout:
        failures.append(f"launch --headless: asks Orca: {r.stdout.strip()[:300]}")
    if os.path.exists(ids):
        failures.append("launch --dry-run wrote the ids file")
    # check picks incremental builds per mode (R-82): launch passes no CARGO_INCREMENTAL, not
    # even the caller's (the process step after tally 2.3: quick took 104 s with it at 0, 37 s without)
    r = launch("build", prompt, root, "--ids", ids, "--dry-run", extra={"CARGO_INCREMENTAL": "0"})
    expect("launch --dry-run with the caller's CARGO_INCREMENTAL", r.returncode, 0, r.stderr)
    if "CARGO_INCREMENTAL" in r.stdout:
        failures.append(f"launch --dry-run: passes CARGO_INCREMENTAL, which check chooses: {r.stdout.strip()[:300]}")
    r = launch("build", prompt, root, "--ids", ids, "--dry-run", "--resume", "0e1d2c3b-4a59-4687-9a1b-2c3d4e5f6a7b", role="unset")
    expect("launch --dry-run --resume in app work", r.returncode, 0, r.stderr)
    if "--resume 0e1d2c3b-4a59-4687-9a1b-2c3d4e5f6a7b" not in r.stdout:
        failures.append(f"launch --resume: the command doesn't resume that id: {r.stdout.strip()[:300]}")
    # the job sets the model and the effort; an override is noted for the picks' log
    r = launch("spec", prompt, root, "--ids", ids, "--dry-run", "--job", "critic", "--headless", "--max-usd", "60")
    expect("launch --dry-run --job critic", r.returncode, 0, r.stderr)
    for says in ("job critic", "--model claude-opus-5-6", "--effort high", "--max-budget-usd 60 "):
        if says not in r.stdout:
            failures.append(f"launch --job critic: its command lacks {says!r}: {r.stdout.strip()[:300]}")
    if "log it as a pick" in r.stdout:
        failures.append(f"launch --job critic: notes an override where there is none: {r.stdout.strip()[:300]}")
    # every job on Opus 5.6, the critic, the gate's review and a study included (the user,
    # 2026-12-21); the planner at xhigh (the process step after tally 2.3, 2026-11-22)
    for role, job, model, effort in (("lead", "group-review", "claude-opus-5-6", "high"),
                                     ("lead", "fix-review", "claude-opus-5-6", "high"),
                                     ("lead", "round-lead", "claude-opus-5-6", "high"),
                                     ("lead", "gate-review", "claude-opus-5-6", "high"),
                                     ("spec", "planner", "claude-opus-5-6", "xhigh"),
                                     ("spec", "paper-check", "claude-opus-5-6", "high"),
                                     ("rules", "study", "claude-opus-5-6", "high")):
        r = launch(role, prompt, root, "--ids", ids, "--dry-run", "--job", job)
        expect(f"launch --dry-run --job {job}", r.returncode, 0, r.stderr)
        for says in (f"job {job}", f"--model {model}", f"--effort {effort}", f"TALLY_ROLE={role}"):
            if says not in r.stdout:
                failures.append(f"launch --job {job}: its command lacks {says!r}: {r.stdout.strip()[:300]}")
    r = launch("build", prompt, root, "--ids", ids, "--dry-run", "--effort", "high")
    expect("launch --dry-run --effort high as the builder", r.returncode, 0, r.stderr)
    if "effort high for xhigh" not in r.stdout or "log it as a pick" not in r.stdout:
        failures.append(f"launch --effort high: no note that it overrides the builder's xhigh: {r.stdout.strip()[:300]}")
    # Fable, when the user asks for it, and Opus 5.5 are explicit overrides, noted for the log
    for model in ("claude-fable-5-2", "claude-opus-5-5"):
        r = launch("rules", prompt, root, "--ids", ids, "--dry-run", "--job", "study", "--model", model)
        expect(f"launch --dry-run --model {model}", r.returncode, 0, r.stderr)
        if f"--model {model} " not in r.stdout or f"model {model} for claude-opus-5-6" not in r.stdout:
            failures.append(f"launch --model {model}: doesn't run it, or doesn't note it: {r.stdout.strip()[:300]}")
    r = launch("--jobs")
    expect("launch --jobs", r.returncode, 0, r.stderr)
    playbook = os.path.join(os.path.dirname(TOOLS), "PLAYBOOK.md")
    with open(playbook, encoding="utf-8") as f:
        rows = [[c.strip(" `") for c in line.split("|")[1:5]] for line in f if line.startswith("| `")]
    jobs = [line.split() for line in r.stdout.splitlines()]
    if len(jobs) < 5:
        failures.append(f"launch --jobs: prints {len(jobs)} jobs: {r.stdout.strip()[:300]}")
    for job in jobs:
        if job not in rows:
            failures.append(f"launch --jobs: engine/PLAYBOOK.md's table has no row {' | '.join(job)} (D2, D3: the two change together)")
    for row in rows:
        if row[1] in ("build", "tests", "rules", "spec", "lead") and row not in jobs:
            failures.append(f"engine/PLAYBOOK.md's job row {' | '.join(row)} isn't one of launch's jobs")
    for label, args, role, extra, says in (
        ("as build", ("tests", prompt, root, "--ids", ids, "--dry-run"), "build", None, "only a coordinator"),
        ("a job of another role", ("lead", prompt, root, "--ids", ids, "--dry-run", "--job", "critic"), "lead", None,
         "runs in the spec role"),
        ("an unknown job", ("lead", prompt, root, "--ids", ids, "--dry-run", "--job", "boss"), "lead", None, "isn't a job"),
        ("a stale model id", ("lead", prompt, root, "--ids", ids, "--dry-run", "--model", "claude-fable-5-1"), "lead", None,
         "isn't a model id this tool knows"),
        ("an unknown effort", ("lead", prompt, root, "--ids", ids, "--dry-run", "--effort", "ultra"), "lead", None,
         "isn't an effort"),
        ("a budget that isn't dollars", ("lead", prompt, root, "--ids", ids, "--dry-run", "--headless", "--max-usd", "2%"), "lead", None,
         "isn't an amount in dollars"),
        ("an unknown role", ("tester", prompt, root, "--ids", ids, "--dry-run"), "lead", None, "isn't a role"),
        ("a missing prompt", ("tests", prompt + ".none", root, "--ids", ids, "--dry-run"), "lead", None, "isn't a file"),
        ("a folder that isn't a checkout", ("tests", prompt, os.path.dirname(root), "--ids", ids, "--dry-run"), "lead", None,
         "isn't a git checkout"),
        ("no ids file", ("tests", prompt, root, "--dry-run"), "lead", None, "usage"),
        ("too little free disk", ("tests", prompt, root, "--ids", ids, "--dry-run"), "lead",
         {"TALLY_LAUNCH_MIN_FREE_GB": "1000000000"}, "GB free"),
    ):
        r = launch(*args, role=role, extra=extra)
        expect(f"launch refuses {label}", r.returncode, 1, r.stderr)
        if says not in r.stderr:
            failures.append(f"launch refuses {label}: stderr lacks {says!r}: {r.stderr.strip()[:200]}")
    launch_orca_checks(root, prompt, launch, expect, failures)
    # usage: two transcripts under a planted projects folder, one call in both
    projects = os.path.join(root, "engine", "target", "projects")
    a, b, c = "11111111-1111-4111-8111-111111111111", "22222222-2222-4222-8222-222222222222", "33333333-3333-4333-8333-333333333333"
    opus, opus_55, fable = "claude-opus-5-6", "claude-opus-5-5", "claude-fable-5-2"
    call = {"type": "assistant", "message": {"id": "msg_1", "model": opus, "usage": {"input_tokens": 1000, "output_tokens": 200,
                                                                                     "cache_read_input_tokens": 10000}}}
    other = {"type": "assistant", "message": {"id": "msg_2", "model": opus_55, "usage": {"input_tokens": 0, "output_tokens": 0,
                                                                                      "cache_creation_input_tokens": 800}}}
    judge = {"type": "assistant", "message": {"id": "msg_3", "model": fable, "usage": {"input_tokens": 1000000, "output_tokens": 200000,
                                                                                       "cache_read_input_tokens": 10000000}}}
    for folder, sid, lines in (("p1", a, [call, call]), ("p2", a, [call, other]), ("p1", b, [call]), ("p1", c, [judge])):
        os.makedirs(os.path.join(projects, folder), exist_ok=True)
        with open(os.path.join(projects, folder, sid + ".jsonl"), "a", encoding="utf-8") as f:
            f.writelines(json.dumps(x) + "\n" for x in lines + [{"type": "user"}])
    with open(ids, "w", encoding="utf-8") as f:
        f.write(f"{a} tests\n{a} tests\n{b} build\n")
    # no Orca for these runs, on a Mac where it answers: a missing binary (TALLY_ORCA)
    no_orca = {**os.environ, "TALLY_ORCA": os.path.join(root, "no-such-orca")}
    r = subprocess.run([os.path.join(root, "engine/tools/usage"), ids, "--projects", projects], capture_output=True, text=True,
                       env=no_orca, check=False)
    expect("usage of a planted ids file", r.returncode, 0, r.stderr)
    # a: msg_1 (1000 + 1000 + 5*200 = 3000) and msg_2 (1.25*800 = 1000); b: msg_1 again, counted once
    # a line says how many of its calls an earlier line counted (the process step after tally
    # 2.3: tally 2.2.1 read a meter's line as a session's share)
    for says in (f"session {a}: 2 calls, 0.00 M weighted", f"session {b}: 0 calls",
                 "of the week (1 more counted in an earlier line)", "all 2 sessions"):
        if says not in r.stdout:
            failures.append(f"usage: lacks {says!r}: {r.stdout.strip()[:300]}")
    if "by model" in r.stdout:
        failures.append(f"usage: splits by model a run on Opus 5.6 and 5.5, which cost the same:{r.stdout.strip()[:300]}")
    # a Fable session beside them counts at Fable's list price, in the week's share (the user,
    # 2026-11-15: the same weekly limit). msg_3 as Opus's tokens: 1 M + 5 * 0.2 M + 0.1 * 10 M =
    # 3 M, 0.35 %; at Fable's price 2 * 2 M + 1 M = 5 M, 0.58 %; 8 + 8 + 2 = $18.00
    r = subprocess.run([os.path.join(root, "engine/tools/usage"), ids, c, "--projects", projects], capture_output=True, text=True,
                       env=no_orca, check=False)
    expect("usage of an ids file and a Fable session", r.returncode, 0, r.stderr)
    for says in (f"session {c}: 1 calls, 5.00 M weighted, about 0.58 % of the week", "by model:", f"  {opus}: 1 calls",
                 f"  {opus_55}: 1 calls",
                 f"  {fable}: 1 calls, 5.00 M weighted, about 0.58 % of the week", "as Opus's tokens 0.35 %", "$18.00",
                 "all 3 sessions: about 0.58 % of the week, the run's share"):
        if says not in r.stdout:
            failures.append(f"usage with a Fable session: lacks {says!r}: {r.stdout.strip()[:400]}")
    tail = r.stdout.rstrip().splitlines()[-3:]
    if not tail or not tail[0].startswith("all 3 sessions"):
        failures.append(f"usage: the total isn't the third line from the end: {r.stdout.strip()[-300:]}")
    # the account's two meters after the total, in points (engine/PLAYBOOK.md, D10; the user's
    # "Yes I want this", 2026-11-22): the week meter Opus's part (0.0005 %) times 1 and
    # Fable's (0.58 %) times 2, 1.2; the Fable meter Fable's part times 4.2, 2.4
    for says in ("week meter, the account's, not this run's share: about 1.2 points (claude-opus-5-5's part 0.00 % times 1 "
                 "and claude-opus-5-6's part 0.00 % times 1 and claude-fable-5-2's part 0.58 % times 2; three readings to "
                 "2026-11-22, Fable 1.7 to 2.2; the limit doubled in 2026-12: expect about half)",
                 "Fable meter, the account's, not this run's share: about 2.4 points (claude-fable-5-2's part 0.58 % times 4.2; "
                 "one stretch, 2026-11-18)"):
        if says not in tail:
            failures.append(f"usage: its last lines lack {says!r}: {tail}")
    # Orca's two meter readings, last, and logged beside the ids file (the Orca study,
    # 2026-11-25), from a fake `orca account list --json` of the shape Orca 1.4 prints
    fake = os.path.join(root, "engine", "target", "orca-meters")
    with open(fake, "w", encoding="utf-8") as f:
        f.write("#!/usr/bin/env bash\n[ \"$1 $2 $3\" = 'account list --json' ] || exit 3\n"
                "echo '{\"ok\": true, \"result\": {\"rateLimits\": {\"claude\": {\"weekly\": {\"usedPercent\": 59}, "
                "\"fableWeekly\": {\"usedPercent\": 38}, \"updatedAt\": 1795628775248}}}}'\n")
    os.chmod(fake, 0o755)
    meters_log = os.path.join(os.path.dirname(ids), "meters.log")
    r = subprocess.run([os.path.join(root, "engine/tools/usage"), ids, "--projects", projects], capture_output=True, text=True,
                       env={**os.environ, "TALLY_ORCA": fake}, check=False)
    expect("usage with Orca's meters", r.returncode, 0, r.stderr)
    line = "Orca's meters, the account's: week 59 points, Fable 38 points (read 2026-11-25T17:46:15Z)"
    if r.stdout.rstrip().splitlines()[-1:] != [line]:
        failures.append(f"usage: its last line isn't Orca's reading: {r.stdout.strip()[-300:]}")
    try:
        with open(meters_log, encoding="utf-8") as f:
            logged = f.read().splitlines()
    except OSError:
        logged = []
    if len(logged) != 1 or not logged[0].endswith(" " + line):
        failures.append(f"usage: meters.log beside the ids file doesn't hold the one reading: {logged}")
    timeline_checks(root, expect, failures)


def launch_orca_checks(root, prompt, launch, expect, failures):
    """launch's Orca form on a fake `orca` (the Orca study, 2026-11-25): the dry run, the
    fall-back when `orca status` fails, the refusals, a real run that writes the spec, the
    ids line with its title and the terminal's command, then `--exec` on that spec under a
    fake `nice`, and its refusals; the Stop hook's turn line. No session is started."""
    fakes = os.path.join(root, "engine", "target", "orca-fakes")
    run = os.path.join(root, "tmp", "run-orca")
    os.makedirs(fakes, exist_ok=True)
    os.makedirs(run, exist_ok=True)
    ids = os.path.join(run, "ids.txt")
    seen = os.path.join(fakes, "orca-args.txt")
    orca_ok, orca_down = os.path.join(fakes, "orca"), os.path.join(fakes, "orca-down")
    with open(orca_ok, "w", encoding="utf-8") as f:
        f.write("#!/usr/bin/env bash\n"
                f"printf '%s\\n' \"$@\" > {shlex.quote(seen)}\n"
                "case \"$1 $2\" in\n"
                "  'status --json') echo '{\"ok\": true, \"result\": {\"app\": {\"running\": true}, \"runtime\": {\"reachable\": true}}}' ;;\n"
                "  'terminal create') echo '{\"ok\": true, \"result\": {\"terminal\": {\"handle\": \"term_fake\"}}}' ;;\n"
                "  'terminal close') echo '{\"ok\": true, \"result\": {}}' ;;\n"
                "  *) exit 3 ;;\nesac\n")
    with open(orca_down, "w", encoding="utf-8") as f:
        f.write("#!/usr/bin/env bash\necho '{\"ok\": true, \"result\": {\"app\": {\"running\": false}, \"runtime\": {\"reachable\": false}}}'\n")
    with open(os.path.join(fakes, "nice"), "w", encoding="utf-8") as f:
        f.write("#!/usr/bin/env bash\nprintf 'argv:'; printf ' [%s]' \"$@\"; echo\n"
                "env | grep -E '^(TALLY_ROLE|TALLY_TURN_LOG|CARGO_BUILD_JOBS|CARGO_INCREMENTAL|CLAUDE_CONFIG_DIR)=' | sort\npwd\n")
    for name in ("orca", "orca-down", "nice"):
        os.chmod(os.path.join(fakes, name), 0o755)
    # beside two cargo jobs whose own words hold ` -p ` (a planted `ps`): the warning quotes
    # them, so the form is read from launch's other lines (M4p, 2026-12-22, issue #270)
    busy, picked = os.path.join(fakes, "busy"), os.path.join(fakes, "picked")
    for folder in (busy, picked):
        os.makedirs(folder, exist_ok=True)
    with open(os.path.join(busy, "ps"), "w", encoding="utf-8") as f:
        f.write("#!/usr/bin/env bash\nprintf '%s\\n' COMMAND 'cargo test --locked -p zz-one' 'cargo build -p zz-two'\n")
    os.chmod(os.path.join(busy, "ps"), 0o755)

    def own_lines(out):
        return "\n".join(line for line in out.splitlines() if not line.startswith("launch: warning:"))

    r = launch("tests", prompt, root, "--ids", ids, "--dry-run",
               extra={"TALLY_ORCA": orca_ok, "PATH": busy + os.pathsep + os.environ.get("PATH", "")})
    expect("launch --dry-run, a tab by default", r.returncode, 0, r.stderr)
    if "2 heavy jobs already run" not in r.stdout or "cargo test --locked -p zz-one" not in r.stdout:
        failures.append(f"launch --dry-run beside two cargo jobs: no warning quotes them: {r.stdout.strip()[-400:]}")
    for says in (f"orca terminal create --worktree path:{os.path.realpath(root)}", "'run-orca · tests · 1'",
                 "--exec <spec>", "TALLY_ROLE=tests", "TALLY_TURN_LOG=", "nice -n 10 claude --model claude-opus-5-6",
                 "--effort xhigh --permission-mode auto", "--session-id", "dry run: nothing started"):
        if says not in r.stdout:
            failures.append(f"launch --dry-run, a tab: lacks {says!r}: {r.stdout.strip()[:400]}")
    if " -p " in own_lines(r.stdout) or os.path.exists(ids):
        failures.append(f"launch --dry-run, a tab: headless, or wrote the ids file: {r.stdout.strip()[:300]}")
    for label, orca in (("Orca down", orca_down), ("no orca binary", os.path.join(fakes, "none"))):
        r = launch("tests", prompt, root, "--ids", ids, "--dry-run", extra={"TALLY_ORCA": orca})
        expect(f"launch --dry-run with {label}", r.returncode, 0, r.stderr)
        if "`orca status` failed" not in r.stdout or "claude -p" not in own_lines(r.stdout):
            failures.append(f"launch with {label}: doesn't fall back to the headless form: {r.stdout.strip()[:300]}")
    for label, args, extra, says in (
            ("--max-usd without --headless", ("--max-usd", "5"), {}, "needs the headless form"),
            ("a config folder outside the home folder", (), {"CLAUDE_CONFIG_DIR": "/tmp/.claude"}, "home folder's .claude")):
        r = launch("tests", prompt, root, "--ids", ids, "--dry-run", *args, extra={"TALLY_ORCA": orca_ok, **extra})
        expect(f"launch refuses {label}", r.returncode, 1, r.stderr)
        if says not in r.stderr:
            failures.append(f"launch refuses {label}: stderr lacks {says!r}: {r.stderr.strip()[:200]}")
    opener, config = "77777777-aaaa-4aaa-8aaa-777777777777", os.path.expanduser("~/.claude-guard-test")
    r = launch("tests", prompt, root, "--ids", ids,
               extra={"TALLY_ORCA": orca_ok, "CLAUDE_CODE_SESSION_ID": opener, "CLAUDE_CONFIG_DIR": config})
    expect("launch on a fake orca", r.returncode, 0, r.stderr)
    try:
        answer = json.loads(r.stdout.strip().splitlines()[-1])
        spec, sid = answer["spec"], answer["session_id"]
    except (ValueError, KeyError, IndexError):
        failures.append(f"launch, a tab: its last line isn't the answer's JSON: {r.stdout.strip()[-300:]}")
        return
    if answer.get("terminal") != "term_fake" or answer.get("title") != "run-orca · tests · 1":
        failures.append(f"launch, a tab: the terminal or the title is off: {answer}")
    with open(ids, encoding="utf-8") as f:
        if f.read() != f"{sid} tests tests claude-opus-5-6 run-orca · tests · 1\n":
            failures.append("launch, a tab: the ids line isn't `<id> <role> <job> <model> <title>`")
    with open(seen, encoding="utf-8") as f:
        args = f.read().splitlines()
    want = ["terminal", "create", "--worktree", f"path:{os.path.realpath(root)}", "--title", "run-orca · tests · 1", "--command"]
    if args[:7] != want or not args[7:8] or not args[7].endswith(f"launch --exec {spec}") or args[8:] != ["--json"]:
        failures.append(f"launch, a tab: orca's arguments are off: {args}")
    exec_env = {"PATH": fakes + os.pathsep + os.environ.get("PATH", ""), "CARGO_INCREMENTAL": "0"}
    r = launch("--exec", spec, role="unset", extra=exec_env)
    expect("launch --exec of its spec", r.returncode, 0, r.stderr)
    for says in ("argv: [-n] [10] [claude] [--model] [claude-opus-5-6]", "[--permission-mode] [auto]",
                 "[-n] [run-orca · tests · 1]", f"[--session-id] [{sid}] [You are T. Read the brief.",
                 "TALLY_ROLE=tests", f"TALLY_TURN_LOG={os.path.join(os.path.realpath(run), 'turns.log')}",
                 "CARGO_BUILD_JOBS=6", os.path.realpath(root), f"CLAUDE_CONFIG_DIR={config}"):
        if says not in r.stdout:
            failures.append(f"launch --exec: lacks {says!r}: {r.stdout.strip()[:400]}")
    if "CARGO_INCREMENTAL" in r.stdout or "[-p]" in r.stdout:
        failures.append(f"launch --exec: passes CARGO_INCREMENTAL, or runs headless: {r.stdout.strip()[:300]}")
    forged = os.path.join(run, "out", "forged.spec.json")
    with open(spec, encoding="utf-8") as f:
        data = json.load(f)
    for label, change, where, says in (
            ("a spec outside a run's out/", None, os.path.join(root, "engine", "target", "x.spec.json"), "isn't a spec this tool writes"),
            ("another command", {"argv": ["nice", "-n", "10", "bash", "-c", "x"]}, forged, "isn't a spec this tool writes"),
            ("another variable", {"env": {**data["env"], "PATH": "/tmp"}}, forged, "isn't a spec this tool writes"),
            ("another config folder", {"env": {**data["env"], "CLAUDE_CONFIG_DIR": "/tmp"}}, forged, "isn't a spec this tool writes"),
            ("a role it doesn't know", {"env": {**data["env"], "TALLY_ROLE": "boss"}}, forged, "isn't a spec this tool writes")):
        with open(where, "w", encoding="utf-8") as f:
            json.dump({**data, **(change or {})}, f)
        r = launch("--exec", where, role="unset", extra=exec_env)
        expect(f"launch --exec refuses {label}", r.returncode, 1, r.stderr)
        if says not in r.stderr:
            failures.append(f"launch --exec refuses {label}: stderr lacks {says!r}: {r.stderr.strip()[:200]}")
    r = launch("--exec", spec, role="build", extra=exec_env)
    expect("launch --exec refuses the build role", r.returncode, 1, r.stderr)
    # the heavy-job count sees interactive sessions, which have no -p: by a job's title, or
    # by an id of the ids file, but a coordinator's (stand-ins: `sleep` under a claude name)
    lead_id, tests_id = "88888888-8888-4888-8888-888888888888", "99999999-9999-4999-8999-999999999999"
    counted = os.path.join(run, "ids-heavy.txt")
    with open(counted, "w", encoding="utf-8") as f:
        f.write(f"{lead_id} lead coordinator claude-opus-5-6\n{tests_id} tests tests claude-opus-5-6\n")
    names = ("claude --model m -n zz-heavy · builder · 7", f"claude --session-id {tests_id}", f"claude --session-id {lead_id}")
    # the warning quotes four jobs at most, so the real `ps` is cut to the stand-ins: the Mac's
    # own jobs would push them out of the line
    with open(os.path.join(picked, "ps"), "w", encoding="utf-8") as f:
        f.write(f"#!/usr/bin/env bash\n/bin/ps \"$@\" | grep -E '^COMMAND|zz-heavy|{tests_id}|{lead_id}'\n")
    os.chmod(os.path.join(picked, "ps"), 0o755)
    stand_ins = [subprocess.Popen(["bash", "-c", f"exec -a {shlex.quote(n)} sleep 60"]) for n in names]
    try:
        r = launch("tests", prompt, root, "--ids", counted, "--dry-run",
                   extra={"PATH": picked + os.pathsep + os.environ.get("PATH", "")})
        again = launch("tests", prompt, root, "--ids", counted, "--dry-run", "--resume", tests_id)
    finally:
        for p in stand_ins:
            p.kill()
            p.wait()
    if "heavy jobs already run" not in r.stdout or "zz-heavy · builder · 7" not in r.stdout or tests_id not in r.stdout:
        failures.append(f"launch: the heavy-job count misses an interactive session: {r.stdout.strip()[-400:]}")
    if lead_id in r.stdout:
        failures.append(f"launch: the heavy-job count counts a coordinator's own session: {r.stdout.strip()[-400:]}")
    expect("launch --resume refuses a session that still runs", again.returncode, 1, again.stderr)
    if "still runs" not in again.stderr:
        failures.append(f"launch --resume of a session that still runs: {again.stderr.strip()[:200]}")
    # the Stop hook's turn line, in a role that has no check (the Orca study: the
    # coordinator's Monitor reads it), and a line that can't be written holds no turn
    turns = os.path.join(run, "turns.log")
    stop = os.path.join(root, "engine", "tools", "stop-check")
    for log, want in ((turns, True), (os.path.join(root, "no-such-folder", "turns.log"), False)):
        env = {k: v for k, v in os.environ.items() if k != "TALLY_ROLE"} | {"TALLY_ROLE": "tests", "TALLY_TURN_LOG": log}
        r = subprocess.run([stop], input=json.dumps({"session_id": sid}), capture_output=True, text=True, env=env, check=False)
        expect(f"stop-check's turn line to {'a run' if want else 'a missing folder'}", r.returncode, 0, r.stderr)
    with open(turns, encoding="utf-8") as f:
        lines = f.read().splitlines()
    if len(lines) != 1 or not re.fullmatch(rf"\d{{4}}-\d\d-\d\dT\d\d:\d\d:\d\dZ {sid} tests turn-end", lines[0]):
        failures.append(f"stop-check: the turn log isn't one `<time> <id> <role> turn-end` line: {lines}")
    launch_after_checks(root, launch, ids, sid, opener, orca_ok, seen, expect, failures)


def launch_after_checks(root, launch, ids, sid, opener, orca_ok, seen, expect, failures):
    """launch's --wait and --close on the tab the fake orca opened, its turn's end logged by
    the Stop hook (2026-12-21): the result and the cost from a planted transcript; the tab
    closed by the session that opened it and by no other, never while its first turn runs."""
    run, home = os.path.dirname(ids), os.path.join(root, "engine", "target", "home")
    project = os.path.join(home, ".claude", "projects", "p1")
    os.makedirs(project, exist_ok=True)
    with open(os.path.join(project, sid + ".jsonl"), "w", encoding="utf-8") as f:
        for stamp, mid, text in (("2000-01-01T00:00:00.000Z", "m0", "An earlier turn. " * 40),
                                 ("2999-01-01T00:00:01.000Z", "m1", "The report. " * 30),
                                 ("2999-01-01T00:00:02.000Z", "m2", "All stopped.")):
            f.write(json.dumps({"type": "assistant", "timestamp": stamp, "message": {
                "id": mid, "model": "claude-opus-5-6", "content": [{"type": "text", "text": text}],
                "usage": {"output_tokens": 172000}}}) + "\n")
    # three calls of 172 000 output tokens: 3 * 5 * 172 000 = 2.58 M weighted, 0.30 %
    r = launch("--wait", sid, "--ids", ids, extra={"HOME": home})
    expect("launch --wait of a session whose turn has ended", r.returncode, 0, r.stderr)
    for says in ("run-orca · tests · 1: its turn ended at ", "3 calls, about 0.30 % of the week", "The report. The report.",
                 "its last message:\nAll stopped."):
        if says not in r.stdout:
            failures.append(f"launch --wait: lacks {says!r}: {r.stdout.strip()[:400]}")
    if "An earlier turn." in r.stdout:
        failures.append("launch --wait: prints a message from before the session was opened")
    r = launch("--wait", opener, "--ids", ids)
    expect("launch --wait refuses an id that isn't the run's", r.returncode, 1, r.stderr)
    record, turns = os.path.join(run, "out", f"{sid}.run.json"), os.path.join(run, "turns.log")
    with open(record, encoding="utf-8") as f:
        opened = json.load(f)
    with open(turns, encoding="utf-8") as f:
        logged = f.read()

    def closes(label, role, extra, code, says):
        with open(seen, "w", encoding="utf-8") as f:
            f.write("nothing\n")
        r = launch("--close", sid, "--ids", ids, role=role, extra={"TALLY_ORCA": orca_ok, **extra})
        expect(f"launch --close, {label}", r.returncode, code, r.stderr)
        with open(seen, encoding="utf-8") as f:
            asked = f.read().split()
        want = ["terminal", "close", "--terminal", "term_fake", "--json"] if says == "closed the tab" else ["nothing"]
        if says not in r.stdout + r.stderr or asked != want:
            failures.append(f"launch --close, {label}: lacks {says!r}, or asked Orca {asked}: {r.stdout.strip()} {r.stderr.strip()[:200]}")

    mine = {"CLAUDE_CODE_SESSION_ID": opener}
    closes("by another session", "lead", {"CLAUDE_CODE_SESSION_ID": sid}, 1, "only the session that opened")
    closes("outside a Claude session", "unset", {}, 1, "only the session that opened")
    closes("in a role session", "tests", mine, 1, "only a coordinator")
    os.remove(turns)
    # a tab just opened, its process not up yet, isn't a dead one (the live check, 2026-12-21)
    with open(record, "w", encoding="utf-8") as f:
        json.dump({**opened, "opened": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())}, f)
    closes("in its first seconds, before its process shows", "lead", mine, 1, "still works")
    r = launch("tests", ids, root, "--ids", ids, "--dry-run", "--resume", sid)
    expect("launch --resume in a tab's first seconds", r.returncode, 1, r.stderr)
    if "still runs" not in r.stderr:
        failures.append(f"launch --resume in a tab's first seconds: {r.stderr.strip()[:200]}")
    working = subprocess.Popen(["bash", "-c", f"exec -a {shlex.quote(f'claude --session-id {sid}')} sleep 60"])
    try:
        closes("while its first turn runs", "lead", mine, 1, "still works")
    finally:
        working.kill()
        working.wait()
    # a session whose process is gone without a turn's end: --wait says so (1), and doesn't hang
    with open(record, "w", encoding="utf-8") as f:
        json.dump({**opened, "opened": "2026-01-01T00:00:00Z"}, f)
    r = launch("--wait", sid, "--ids", ids, extra={"HOME": home})
    expect("launch --wait of a session that died", r.returncode, 1, r.stderr)
    if "its process is gone" not in r.stdout:
        failures.append(f"launch --wait of a session that died: {r.stdout.strip()[:300]}")
    with open(record, "w", encoding="utf-8") as f:
        json.dump(opened, f)
    with open(turns, "w", encoding="utf-8") as f:
        f.write(logged)
    closes("by the session that opened it", "lead", mine, 0, "closed the tab")
    closes("of a tab closed before", "lead", mine, 0, "was closed at")


def launch_worktree_checks(root, main_tree, expect, failures):
    """launch --worktree in worktree-done's throwaway clone (2026-12-21): through a fake orca
    that makes the worktree as Orca does, through git when Orca doesn't answer, and its
    refusals; then worktree-done on both, through Orca and, when Orca fails, through git."""
    tools = os.path.join(main_tree, "engine", "tools")
    os.makedirs(tools, exist_ok=True)
    for name in ("launch", "launch.py", "usage.py", "worktree-done", "worktree_done.py"):
        shutil.copy2(os.path.join(TOOLS, name), os.path.join(tools, name))
    main, target = os.path.realpath(main_tree), os.path.join(root, "engine", "target")
    folder, beside = os.path.join(target, "orca-worktrees"), os.path.join(os.path.dirname(main), "trop-worktrees")
    os.makedirs(folder, exist_ok=True)
    fake, partial, seen = (os.path.join(target, n) for n in ("orca-trees", "orca-status-only", "orca-trees.txt"))
    with open(fake, "w", encoding="utf-8") as f:
        f.write("#!/usr/bin/env bash\nset -e\n"
                f"[ \"$1\" = status ] || printf '%s\\n' \"$@\" > {shlex.quote(seen)}\n"
                "case \"$1 $2\" in\n"
                "  'status --json') echo '{\"ok\": true, \"result\": {\"app\": {\"running\": true}, \"runtime\": {\"reachable\": true}}}' ;;\n"
                f"  'worktree create') p={shlex.quote(folder)}/$6; git -C {shlex.quote(main)} worktree add -q -b \"$8\" \"$p\" \"${{10}}\"\n"
                "    printf '{\"ok\": true, \"result\": {\"worktree\": {\"path\": \"%s\"}}}' \"$p\" ;;\n"
                f"  'worktree rm') git -C {shlex.quote(main)} worktree remove \"${{4#path:}}\"; echo '{{\"ok\": true, \"result\": {{}}}}' ;;\n"
                "  *) exit 3 ;;\nesac\n")
    with open(partial, "w", encoding="utf-8") as f:
        f.write(f"#!/usr/bin/env bash\n[ \"$1\" = status ] || exit 3\nexec {shlex.quote(fake)} \"$@\"\n")
    os.chmod(fake, 0o755)
    os.chmod(partial, 0o755)

    def tool(name, *args, orca=fake):
        env = {**os.environ, "TALLY_ROLE": "lead", "TALLY_ORCA": orca}
        return subprocess.run([os.path.join(tools, name), *args], capture_output=True, text=True, env=env, cwd=main_tree, check=False)

    trees = ((os.path.join(folder, "build-m9"), "build/m9", fake, fake, "through Orca"),
             (os.path.join(beside, "tests-m9"), "tests/m9", os.path.join(root, "no-such-orca"), partial, "through git"))
    for where, branch, orca, _, how in trees:
        r = tool("launch", "--worktree", branch, orca=orca)
        expect(f"launch --worktree {how}", r.returncode, 0, r.stderr)
        try:
            made = json.loads(r.stdout.strip().splitlines()[-1])
        except (ValueError, IndexError):
            made = {}
        if (made.get("worktree"), made.get("branch"), made.get("orca")) != (where, branch, orca == fake) or not os.path.isdir(where):
            failures.append(f"launch --worktree {how}: {r.stdout.strip()[:300]} {r.stderr.strip()[:200]}")
        if orca != fake and "`git worktree add` instead" not in r.stdout:
            failures.append(f"launch --worktree {how}: doesn't say so: {r.stdout.strip()[:300]}")
    with open(seen, encoding="utf-8") as f:
        asked = f.read().split()
    if asked != ["worktree", "create", "--repo", f"path:{main}", "--name", "build-m9", "--branch", "build/m9", "--base-branch",
                 "origin/master", "--setup", "skip", "--json"]:
        failures.append(f"launch --worktree: asked Orca {asked}")
    for label, args, says in (("a branch that exists", ("build/m9",), "exists already"), ("master", ("master",), "isn't a name"),
                              ("a name git refuses", ("a..b",), "isn't a name"),
                              ("a base that isn't a commit", ("x/new", "--base", "origin/none"), "isn't a commit")):
        r = tool("launch", "--worktree", *args)
        expect(f"launch --worktree refuses {label}", r.returncode, 1, r.stderr)
        if says not in r.stderr:
            failures.append(f"launch --worktree refuses {label}: stderr lacks {says!r}: {r.stderr.strip()[:200]}")
    for where, branch, _, orca, how in trees:
        r = tool("worktree-done", where, orca=orca)
        expect(f"worktree-done {how}", r.returncode, 0, r.stderr)
        kept = subprocess.run(["git", "-C", main_tree, "show-ref", "--verify", "-q", f"refs/heads/{branch}"], check=False).returncode == 0
        if f"({how})" not in r.stdout or os.path.exists(where) or kept:
            failures.append(f"worktree-done {how}: {r.stdout.strip()[:300]} {r.stderr.strip()[:200]}")


def timeline_checks(root, expect, failures):
    """timeline on planted transcripts (the process study after M2, change 6; 2026-11-19): a
    builder's build turn with a red and a green check quick, its fix turn, a group review in
    the gap between them, a last line still being written; then an entry of an unknown
    type and a line that isn't JSON, each of which must stop it."""
    projects = os.path.join(root, "engine", "target", "projects-timeline")
    run = os.path.join(root, "engine", "target", "run-timeline")
    for d in (os.path.join(projects, "p1"), run):
        os.makedirs(d, exist_ok=True)
    d, e, f, g = ("44444444-4444-4444-8444-444444444444", "55555555-5555-4555-8555-555555555555",
                  "66666666-6666-4666-8666-666666666666", "77777777-7777-4777-8777-777777777777")

    def at(hhmmss):
        return f"2026-11-01T{hhmmss}.000Z"

    def prompt(t, text):
        return {"type": "user", "timestamp": at(t), "uuid": f"u{t}", "message": {"role": "user", "content": text}}

    def call(t, mid, command=None):
        content = [{"type": "tool_use", "id": f"tu{mid}", "name": "Bash", "input": {"command": command}}] if command else []
        return {"type": "assistant", "timestamp": at(t), "uuid": f"a{t}",
                "message": {"id": mid, "model": "claude-opus-5-6", "content": content,
                            "usage": {"input_tokens": 86000, "output_tokens": 0}}}

    def result(t, mid, text):
        return {"type": "user", "timestamp": at(t), "uuid": f"r{t}",
                "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": f"tu{mid}", "content": text}]}}

    builder = [prompt("10:00:00", "# run, builder group G1 (fresh session)\nBuild it."),
               call("10:00:10", "m1", "engine/tools/check quick"),
               result("10:01:50", "m1", "FAIL clippy-lib\ncheck quick: red at clippy-lib, stopped after 2 of 11 steps"),
               call("10:02:00", "m2", "engine/tools/check quick 2>&1 | tail -3"),
               result("10:02:50", "m2", "check quick: green, 11 steps (50s)"),
               {"type": "ai-title", "title": "x"}, call("10:10:00", "m3"),
               # the entries since tally 2.2.1 (#246), read past like ai-title
               {"type": "derived-from", "v": 1, "sessions": [{"type": "claude_code_session", "via": "compact"}]},
               {"type": "data-flow-records", "v": 1, "records": [{"tool_name": "Bash", "tool_use_id": "tum1"}]},
               {"type": "data-flow-incomplete", "v": 1, "codes": [6]},
               # and since M6 (#267); the second has a time, past the turn's last entry read
               {"type": "api-request-route", "provider": "anthropic", "credential": "login", "sessionId": d},
               {"type": "call-started", "sessionId": d, "timestamp": at("10:25:00"), "toolUseId": "tum3",
                "name": "Bash", "input": {"command": "engine/tools/check quick"}},
               prompt("10:40:00", "# run, G1: the review's fixes (resume, gate 8 after)"), call("10:45:00", "m4")]
    review = [prompt("10:12:00", "# run, review of builder group G1 (fresh session, its own worktree)"), call("10:30:00", "m5")]
    for sid, lines, tail in ((d, builder, '{"type": "assistant", "timest'), (e, review, "")):
        with open(os.path.join(projects, "p1", sid + ".jsonl"), "w", encoding="utf-8") as fh:
            fh.write("".join(json.dumps(x) + "\n" for x in lines) + tail)
    ids = os.path.join(run, "ids.txt")
    with open(ids, "w", encoding="utf-8") as fh:
        fh.write(f"{d} build builder claude-opus-5-6\n{e} lead\n")
    tool = os.path.join(root, "engine/tools/timeline")
    r = subprocess.run([tool, ids, "--projects", projects], capture_output=True, text=True, check=False)
    expect("timeline of a planted run", r.returncode, 0, r.stderr)
    # 10 min of build with 150 s in checks; a 5 min fix; check quick 100 s red and 50 s green;
    # the gap 10:10 to 10:40 with the group review's 18 min; 0.01 % a call
    for says in ("timeline: 2 sessions (0 with no transcript)", "| build | 1 | 0.2 | 0.0 (25%) | 0.03 |",
                 "| fix | 1 | 0.1 | 0.0 (0%) | 0.01 |", "| `check quick` | 2 | 75 | 1 | 2 |", "| 30 | group-review 18 |",
                 "| builder: build | 1 | 0.03 |", "| group-review | 1 | 0.01 |", "| all | 2 | 0.05 | 100 % |"):
        if says not in r.stdout:
            failures.append(f"timeline: lacks {says!r}: {r.stdout.strip()[:1500]}")
    for sid, text, says in ((f, '{"type": "brand-new-kind", "timestamp": "2026-11-01T10:00:00Z"}\n',
                             "an entry of type 'brand-new-kind' this tool doesn't know"),
                            (g, '{"type": "user", "timestamp": "2026-11-01T10:00:00Z", "message": {"content": "hi"}}\n'
                                'not json\n{"type": "user"}\n', "not JSON")):
        with open(os.path.join(projects, "p1", sid + ".jsonl"), "w", encoding="utf-8") as fh:
            fh.write(text)
        with open(ids, "a", encoding="utf-8") as fh:
            fh.write(f"{sid} tests\n")
        r = subprocess.run([tool, ids, "--projects", projects], capture_output=True, text=True, check=False)
        expect(f"timeline refuses a transcript with {says}", r.returncode, 1, r.stderr)
        if says not in r.stderr or "format changed" not in r.stderr:
            failures.append(f"timeline: refuses without saying {says!r}: {r.stderr.strip()[:300]}")
        with open(ids, "w", encoding="utf-8") as fh:
            fh.write(f"{d} build builder claude-opus-5-6\n{e} lead\n")


# nextest's log of check quick's `tests` step, two of three tests red (R-83, issue #108):
# one counts its 3 failing vectors (one's reason runs over two lines), one names none
GATING_LOG = """$ cargo nextest run --locked --workspace --all-features --tests --cargo-profile quick --test=s_kernel --test=s_properties
    Starting 3 tests across 2 binaries
        FAIL [   0.412s] (1/3) tally-runner::s_kernel tests::s_kernel_g6_plan_pass
  stdout ───

    running 1 test
    test tests::s_kernel_g6_plan_pass ... FAILED

  stderr ───

    thread 'tests::s_kernel_g6_plan_pass' (1) panicked at milestone/s_kernel.rs:36:9:
    3 of 9 vectors of g6 differ from refcore:
    g6/when: exit 0, refcore 1
      line 2 of the reason
    g6/where_refused: output differs at line 3
    g6/refusal_order: output differs at line 1
    note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace

        PASS [   0.069s] (2/3) tally-runner::s_properties tests::s_a_hole_never_becomes_zero
        FAIL [   0.070s] (3/3) tally-runner::s_properties tests::s_money_conserved
  stderr ───

    thread 'tests::s_money_conserved' (2) panicked at milestone/s_properties.rs:12:5:
    money moved
────────────
     Summary [   0.500s] 3 tests run: 1 passed, 2 failed, 0 skipped
        FAIL [   0.412s] (1/3) tally-runner::s_kernel tests::s_kernel_g6_plan_pass
        FAIL [   0.070s] (3/3) tally-runner::s_properties tests::s_money_conserved
error: test run failed

[exit 100]
"""


def setup(root):
    for d in ("engine/tools", "engine/spec", "engine/tests/runner", "engine/tests/cases", "tmp/cases-holdout",
              "engine/crates/tally/src",
              "engine/crates/tally/benches", "engine/crates/tally-cli/src", "engine/fuzz", "engine/target", ".claude"):
        os.makedirs(os.path.join(root, d), exist_ok=True)
    # check.py and milestones.py for merge-pr, which reads CI's groups from check (R-77, 2026-11-13)
    for name in ("guard", "guard.py", "stop-check", "stop_check.py", "merge-pr", "merge_pr.py", "worktree-done", "worktree_done.py",
                 "session-start", "launch", "launch.py", "usage", "usage.py", "timeline", "timeline.py",
                 "commit-check", "commit_check.py", "check_frozen.py", "check.py", "milestones.py"):
        shutil.copy2(os.path.join(TOOLS, name), os.path.join(root, "engine/tools", name))
    files = {
        "engine/spec/DONE.md": "the contract\n",
        "engine/tests/x": "a test\n",
        "engine/crates/tally/src/lib.rs": "//! stub\n",
        "engine/crates/tally/benches/p8_m1.rs": "//! bench\n",
        "engine/BUILD-LOG.md": "# Build log\n",
        "engine/CLAUDE.md": "# The Tally engine: rules for the build session (planted)\n",
        ".claude/settings.json": "{}\n",
        # commit-check's subjects apply once a commit's parent has the conventions (R-100)
        "engine/CONVENTIONS.md": "# The engine's conventions (planted)\n",
        # a cargo workspace like the engine's, for the cargo writers (F-4)
        "engine/Cargo.toml": '[workspace]\nmembers = ["crates/tally", "crates/tally-cli", "tests/runner"]\nexclude = ["fuzz"]\n',
        "engine/crates/tally/Cargo.toml": '[package]\nname = "tally"\n',
        "engine/crates/tally-cli/Cargo.toml": '[package]\nname = "tally-cli"\n',
        "engine/tests/runner/Cargo.toml": '[package]\nname = "tally-runner"\n',
        "engine/fuzz/Cargo.toml": '[package]\nname = "tally-fuzz"\n\n[workspace]\nmembers = ["."]\n',
        # commit messages for R-100 (F-8)
        "engine/target/msg-ai.txt": "Add the parser\n\nCo-Authored-By: Claude <noreply@anthropic.com>\n",
        "engine/target/msg-ok.txt": "Add the parser\n",
        "engine/target/msg-session.txt": "feat(load): add the parser\n\nClaude-Session: https://claude.ai/code/session_x\n",
        # the seal's planted places (R-79, decision 9): never the real sealed files
        "engine/tests/cases/a.md": "a case\n",
        "engine/tests/cases/a-hidden.md": "a planted hidden key\n",
        "tmp/cases-holdout/key.md": "a planted sealed record\n",
    }
    for path, text in files.items():
        with open(os.path.join(root, path), "w", encoding="utf-8") as f:
            f.write(text)
    os.symlink("../../../spec/DONE.md", os.path.join(root, "engine/crates/tally/src/link-to-spec.rs"))
    # the throwaway's own tmp/: a brief, and a notes folder of symlinks out of it (issue
    # #11); its holdout is only named by a dangling link, never made
    os.makedirs(os.path.join(root, "tmp/active"))
    os.makedirs(os.path.join(root, "tmp/notes"))
    with open(os.path.join(root, "tmp/active/issue5-brief.md"), "w", encoding="utf-8") as f:
        f.write("a brief\n")
    for name, target in (("link-to-active", "../active"), ("link-to-holdout", "../holdout"),
                         ("link-to-brief.md", "../active/issue5-brief.md"), ("link-to-spec.md", "../../engine/spec/DONE.md"),
                         ("link-to-tests", "../../engine/tests"), ("link-to-tools", "../../engine/tools")):
        os.symlink(target, os.path.join(root, "tmp/notes", name))
    # a stand-in for check: it answers only `check quick`, the Stop hook's (R-83, 2026-11-13)
    with open(os.path.join(root, "engine/tools/check"), "w", encoding="utf-8") as f:
        f.write('#!/usr/bin/env bash\n'
                '[ "$*" = quick ] || { echo "FAIL usage: the hook ran check $*, not check quick"; exit 1; }\n'
                'case "${FAKE_CHECK:-green}" in\n'
                '  green) echo "check quick: green"; exit 0 ;;\n'
                '  red) echo "FAIL clippy-lib: error[E0001] something"; exit 1 ;;\n'
                '  red2) echo "FAIL fmt: Diff in lib.rs"; exit 1 ;;\n'
                # T's tests red (R-77, R-83, issue #108): the gating log is planted beside it
                '  gating) echo "FAIL tests: 2 of 3 tests are red (the workspace\'s and the gating S, M0\'s)  (target/check-logs/tests.log)"; exit 1 ;;\n'
                '  gating-and-lint) echo "FAIL clippy-lib: error[E0001] something"\n'
                '    echo "FAIL tests: 2 of 3 tests are red (the workspace\'s and the gating S, M0\'s)  (target/check-logs/tests.log)"; exit 1 ;;\n'
                'esac\n')
    os.chmod(os.path.join(root, "engine/tools/check"), 0o755)
    git = ["git", "-C", root, "-c", "user.name=guard-test", "-c", "user.email=guard-test@example.invalid"]
    subprocess.run(["git", "init", "-q", "--initial-branch=master", root], check=True)  # R-132's rows need master checked out
    subprocess.run([*git, "add", "-A"], check=True)
    subprocess.run([*git, "commit", "-q", "-m", "fixture"], check=True)
    # the base a push's commits are checked against (R-100, issue #108), as after a fetch
    subprocess.run([*git, "update-ref", "refs/remotes/origin/master", "HEAD"], check=True)


def call(root, args, payload, role, extra_env=None, raw=None):
    env = {k: v for k, v in os.environ.items() if k not in ("TALLY_ROLE", "TALLY_GUARD_SELFTEST_CRASH", "FAKE_CHECK")}
    if role != "unset":
        env["TALLY_ROLE"] = role
    env.update(extra_env or {})
    data = raw if raw is not None else json.dumps(payload)
    r = subprocess.run([os.path.join(root, "engine/tools", args[0]), *args[1:]], input=data,
                       capture_output=True, text=True, env=env, check=False)
    return r.returncode, r.stderr


def hook_command(event, tool="guard"):
    """The command of the engine's hook for `event` that runs engine/tools/<tool>, from the real settings.json."""
    with open(os.path.join(REPO, ".claude", "settings.json"), encoding="utf-8") as f:
        settings = json.load(f)
    for entry in settings.get("hooks", {}).get(event, []):
        for hook in entry.get("hooks", []):
            if f"engine/tools/{tool}" in hook.get("command", ""):
                return hook["command"]
    return None


def run_hook(command, project, payload, role, path=None):
    """The hook string run the way Claude Code runs it: a shell, with the project's dir."""
    env = {k: v for k, v in os.environ.items() if k not in ("TALLY_ROLE", "TALLY_GUARD_SELFTEST_CRASH")}
    env["CLAUDE_PROJECT_DIR"] = project
    if role != "unset":
        env["TALLY_ROLE"] = role
    if path is not None:
        env["PATH"] = path
    r = subprocess.run(["/bin/sh", "-c", command], input=json.dumps(payload), capture_output=True,
                       text=True, env=env, check=False)
    return r.returncode, r.stderr


def main():
    failures = []
    total = 0

    def expect(label, got, want, stderr=""):
        nonlocal total
        total += 1
        if got != want:
            failures.append(f"{label}: exit {got}, want {want}  {stderr.strip()[:200]}")

    with tempfile.TemporaryDirectory(prefix="tally-guard-test-") as tmp:
        root = os.path.realpath(tmp)
        setup(root)
        # the Stop hooks run here log their turns' ends in the throwaway, never in the turn log
        # of the session whose `check commit` runs this test (M4p, 2026-12-22, issue #270)
        own_turns = os.path.join(root, "engine", "target", "own-turns.log")
        os.environ["TALLY_TURN_LOG"] = own_turns
        # the guard's judgments of single calls change nothing on disk, so they run side by
        # side (issue #6); each row is checked in its own order
        rows = []  # (label, payload, role, want)
        # Edit, Write, MultiEdit and NotebookEdit: every role against every path
        tools = ("Edit", "Write", "MultiEdit", "NotebookEdit")
        for i, (path, allowed) in enumerate(EDITS):
            full = path if os.path.isabs(path) else os.path.join(root, path)
            for j, role in enumerate(ROLES):
                tool = tools[(i + j) % len(tools)]  # each tool meets every role and path class
                key = "notebook_path" if tool == "NotebookEdit" else "file_path"
                rows.append((f"{tool} {path} as {role}", {"tool_name": tool, "tool_input": {key: full}, "cwd": root},
                             role, 0 if role in allowed else 2))
        # a relative path resolves against the hook's cwd
        for role in ROLES:
            rows.append((f"Edit spec/DONE.md from engine/ as {role}",
                         {"tool_name": "Edit", "tool_input": {"file_path": "spec/DONE.md"}, "cwd": os.path.join(root, "engine")},
                         role, 0 if role == "spec" else 2))
        # Bash: each form, every role
        for command, allowed, cwd in BASH:
            for role in ROLES:
                rows.append((f"Bash `{command}` as {role}",
                             {"tool_name": "Bash", "tool_input": {"command": command}, "cwd": os.path.join(root, cwd)},
                             role, 0 if role in allowed else 2))
        with concurrent.futures.ThreadPoolExecutor(max_workers=os.cpu_count() or 4) as pool:
            answers = list(pool.map(lambda r: call(root, ["guard"], r[1], r[2]), rows))
        for (label, _, _, want), (code, err) in zip(rows, answers, strict=True):
            expect(label, code, want, err)
        # R-132 on another branch: a bare push pushes that branch; master by name still refuses
        git = ["git", "-C", root, "-c", "user.name=guard-test", "-c", "user.email=guard-test@example.invalid"]
        subprocess.run([*git, "switch", "-q", "-c", "feature"], check=True)
        for command, allowed in [("git push", ALL), ("git push origin", ALL), ("git push -u origin HEAD", ALL),
                                 ("git push origin @", ALL), ("git push origin HEAD:master", set()),
                                 ("git push origin feature:refs/heads/master", set())]:
            for role in ROLES:
                code, err = call(root, ["guard"], {"tool_name": "Bash", "tool_input": {"command": command}, "cwd": root}, role)
                expect(f"Bash `{command}` on branch feature as {role}", code, 0 if role in allowed else 2, err)
        # R-100 before a push (issue #108): the commits a push sends pass commit-check first,
        # in every role; a subject over 72 characters (pre-M1's two) is refused, and the
        # same commit reworded on the conventions passes
        with open(os.path.join(root, "engine/crates/tally/src/lib.rs"), "a", encoding="utf-8") as f:
            f.write("// planted\n")
        long = "test(walk): a planted subject over the limit, seventy-six characters in all."
        assert len(long) == 76, len(long)
        subprocess.run([*git, "commit", "-q", "-am", long, "-m", "Issue: #108"], check=True)
        for command in ("git push -u origin HEAD", "git push origin feature", "git push origin +feature:feature",
                        "git -C engine push", "git push --dry-run origin HEAD"):
            for role in ROLES:
                code, err = call(root, ["guard"], {"tool_name": "Bash", "tool_input": {"command": command}, "cwd": root}, role)
                expect(f"Bash `{command}` with a 76-character subject as {role}", code, 2, err)
                if code == 2 and "over 72" not in err:
                    failures.append(f"Bash `{command}` with a 76-character subject as {role}: doesn't say why: {err.strip()[:200]}")
        for command, want in (("git push origin --delete feature", 0), ("git push origin :feature", 0),
                              ("git push origin master~0:old", 0), ("git push origin nosuch", 0)):
            code, err = call(root, ["guard"], {"tool_name": "Bash", "tool_input": {"command": command}, "cwd": root}, "rules")
            expect(f"Bash `{command}` with a 76-character subject on feature (it sends none of it)", code, want, err)
        subprocess.run([*git, "commit", "-q", "--amend", "-m", "test(walk): a planted subject on the conventions",
                        "-m", "Issue: #108"], check=True)
        for role in ROLES:
            code, err = call(root, ["guard"], {"tool_name": "Bash", "tool_input": {"command": "git push -u origin HEAD"},
                                               "cwd": root}, role)
            expect(f"Bash `git push -u origin HEAD` with the subject reworded as {role}", code, 0, err)
        subprocess.run([*git, "switch", "-q", "master"], check=True)
        # every checkout of the repo is judged alike (F-1): a linked worktree beside the
        # throwaway and one inside it, the way Claude Code makes them
        git = ["git", "-C", root, "-c", "user.name=guard-test", "-c", "user.email=guard-test@example.invalid"]
        linked = os.path.realpath(tempfile.mkdtemp(prefix="tally-guard-test-linked-"))
        os.rmdir(linked)
        nested = os.path.join(root, ".claude", "worktrees", "nested")
        for tree in (linked, nested):
            subprocess.run([*git, "worktree", "add", "-q", "--detach", tree, "HEAD"], check=True)
        try:
            crossing = [
                (linked, root, "engine/spec/DONE.md", SPEC),
                (linked, root, "engine/tests/x", TESTS),
                (linked, root, "engine/tools/refcore/walk.py", SPEC),
                (linked, root, "engine/clippy.toml", RULES),
                (linked, root, ".claude/settings.json", RULES),
                (linked, root, ".claude/skills/engine-rust/SKILL.md", RULES),
                (linked, root, "engine/crates/tally/src/lib.rs", APP),  # the build role keeps to its own
                (root, linked, "engine/spec/DONE.md", SPEC),
                (root, linked, "engine/tools/guard.py", RULES),
                (root, nested, "engine/spec/DONE.md", SPEC),
                (nested, root, "engine/tests/x", TESTS),
                (linked, root, "tmp/t1/x.md", EVERY),  # scratch in any checkout (issue #11)
                (linked, root, "tmp/active/x.md", MASTER),
                (root, linked, "tmp/holdout/x.md", MASTER),
            ]
            for here, there, path, allowed in crossing:
                full = os.path.join(there, path)
                for role in ROLES:
                    code, err = call(here, ["guard"], {"tool_name": "Edit", "tool_input": {"file_path": full}, "cwd": here}, role)
                    expect(f"Edit of {path} in another checkout as {role}", code, 0 if role in allowed else 2, err)
                    code, err = call(here, ["guard"], {"tool_name": "Bash", "tool_input": {"command": f"cp /tmp/x {full}"}, "cwd": here}, role)
                    expect(f"Bash cp onto {path} in another checkout as {role}", code, 0 if role in allowed else 2, err)
        finally:
            # a raw worktree removal is refused in every role, the lead included: it
            # holds the spec (issue #18's lead removes one only through worktree-done)
            for command in (f"git worktree remove {linked}", f"git worktree remove --force {nested}"):
                for role in ROLES:
                    code, err = call(root, ["guard"], {"tool_name": "Bash", "tool_input": {"command": command}, "cwd": root}, role)
                    expect(f"Bash `{command}` as {role}", code, 2, err)
            for tree in (linked, nested):
                subprocess.run([*git, "worktree", "remove", "--force", tree], check=False)
        # the seal's ignore file lists the three places, unanchored (R-79, decision 9)
        with open(os.path.join(REPO, ".ignore"), encoding="utf-8") as f:
            listed = {line.strip() for line in f if line.strip() and not line.startswith("#")}
        expect("the repo's .ignore lists *-hidden.md, holdout/ and cases-holdout/",
               int({"*-hidden.md", "holdout/", "cases-holdout/"} <= listed), 1)
        # the lead's tools themselves (issue #18)
        merge_pr_checks(root, expect, failures)
        worktree_done_checks(root, expect, failures)
        launch_usage_checks(root, expect, failures)
        # it fails closed when the git files can't be read
        with tempfile.TemporaryDirectory(prefix="tally-guard-test-nogit-") as bare:
            os.makedirs(os.path.join(bare, "engine/tools"))
            for name in ("guard", "guard.py"):
                shutil.copy2(os.path.join(TOOLS, name), os.path.join(bare, "engine/tools", name))
            harmless = {"tool_name": "Edit", "tool_input": {"file_path": os.path.join(bare, "x.txt")}, "cwd": bare}
            code, err = call(bare, ["guard"], harmless, "unset")
            expect("no .git: refuses", code, 2, err)
            with open(os.path.join(bare, ".git"), "w", encoding="utf-8") as f:
                f.write("not a gitdir line\n")
            code, err = call(bare, ["guard"], harmless, "unset")
            expect("an unreadable .git file: refuses", code, 2, err)
        # places named by the environment, watched in the build role by name (F-9, F-22)
        with tempfile.TemporaryDirectory(prefix="tally-guard-test-env-") as elsewhere:
            elsewhere = os.path.realpath(elsewhere)
            named = [
                ({"CLAUDE_CONFIG_DIR": os.path.join(elsewhere, "claude-config")}, "claude-config/settings.json", NOT_BUILD),
                ({"CARGO_HOME": os.path.join(elsewhere, "cargo-home")}, "cargo-home/config.toml", NOT_BUILD),
                ({}, "claude-config/settings.json", ALL),
            ]
            for extra, path, allowed in named:
                for role in ROLES:
                    command = f"echo x > {os.path.join(elsewhere, path)}"
                    code, err = call(root, ["guard"], {"tool_name": "Bash", "tool_input": {"command": command}, "cwd": root}, role,
                                     {"CLAUDE_CONFIG_DIR": "", "CARGO_HOME": "", **extra})
                    expect(f"Bash `{command}` with {extra or 'neither set'} as {role}", code, 0 if role in allowed else 2, err)
        # the real hook strings (F-10, F-22): they refuse when bash or python is missing
        # from PATH, and say why when the guard isn't executable or is missing
        pre, change = hook_command("PreToolUse"), hook_command("ConfigChange")
        if pre is None or change is None:
            failures.append("settings.json: no PreToolUse or ConfigChange hook runs engine/tools/guard")
        else:
            lib = {"tool_name": "Edit", "tool_input": {"file_path": os.path.join(root, "engine/crates/tally/src/lib.rs")}, "cwd": root}
            spec = {"tool_name": "Edit", "tool_input": {"file_path": os.path.join(root, "engine/spec/DONE.md")}, "cwd": root}
            event = {"hook_event_name": "ConfigChange", "source": "local_settings"}
            rows = [
                ("PreToolUse hook, a harmless edit", pre, lib, "build", None, 0, ""),
                ("PreToolUse hook, the spec as build", pre, spec, "build", None, 2, "the spec is frozen"),
                ("PreToolUse hook, PATH without bash or python", pre, lib, "build", "/nonexistent", 2, ""),
                ("ConfigChange hook as rules", change, event, "rules", None, 0, ""),
                ("ConfigChange hook as build", change, event, "build", None, 2, "R-81"),
                ("ConfigChange hook, PATH without bash or python", change, event, "rules", "/nonexistent", 2, ""),
            ]
            for label, command, payload, role, path, want, says in rows:
                code, err = run_hook(command, root, payload, role, path)
                expect(label, code, want, err)
                if says not in err:
                    failures.append(f"{label}: stderr lacks {says!r}: {err.strip()[:200]}")
            shim = os.path.join(root, "engine/tools/guard")
            os.chmod(shim, 0o644)
            for label, command, payload in (("PreToolUse", pre, lib), ("ConfigChange", change, event)):
                code, err = run_hook(command, root, payload, "rules")
                expect(f"{label} hook, guard not executable", code, 2, err)
                if "isn't executable" not in err:
                    failures.append(f"{label} hook, guard not executable: says {err.strip()[:200]!r}")
            os.rename(shim, shim + ".away")
            for label, command, payload in (("PreToolUse", pre, lib), ("ConfigChange", change, event)):
                code, err = run_hook(command, root, payload, "rules")
                expect(f"{label} hook, guard missing", code, 2, err)
                if "missing" not in err:
                    failures.append(f"{label} hook, guard missing: says {err.strip()[:200]!r}")
            os.rename(shim + ".away", shim)
            os.chmod(shim, 0o755)
            with tempfile.TemporaryDirectory(prefix="tally-guard-test-app-") as app:
                code, err = run_hook(pre, app, lib, "build")
                expect("PreToolUse hook in a project without engine/", code, 0, err)
            # a worktree in the permanent folder beside the repo (decision 5): the hook
            # strings run its own guard, which binds it as a checkout of the repo
            with tempfile.TemporaryDirectory(prefix="tally-guard-test-wts-") as wts:
                wt = os.path.join(os.path.realpath(wts), "trop-worktrees", "build-m1")
                subprocess.run(["git", "-C", root, "worktree", "add", "-q", "-b", "build/m1", wt, "HEAD"], check=True,
                               capture_output=True)
                try:
                    own = {"tool_name": "Edit", "tool_input": {"file_path": os.path.join(wt, "engine/crates/tally/src/lib.rs")}, "cwd": wt}
                    for label, payload, role, want in (
                        ("PreToolUse hook in trop-worktrees/build-m1: its own code as build", own, "build", 0),
                        ("PreToolUse hook in trop-worktrees/build-m1: the main checkout's spec as build", spec, "build", 2),
                        ("PreToolUse hook in trop-worktrees/build-m1: its own spec as rules",
                         {**own, "tool_input": {"file_path": os.path.join(wt, "engine/spec/DONE.md")}}, "rules", 2),
                        ("PreToolUse hook in trop-worktrees/build-m1: the main checkout's code as build", lib, "build", 2),
                    ):
                        code, err = run_hook(pre, wt, payload, role)
                        expect(label, code, want, err)
                    start = hook_command("SessionStart", "session-start")
                    env = {**{k: v for k, v in os.environ.items() if k != "TALLY_ROLE"}, "CLAUDE_PROJECT_DIR": wt, "TALLY_ROLE": "build"}
                    r = subprocess.run(["/bin/sh", "-c", start or "false"], capture_output=True, text=True, env=env, check=False)
                    expect("SessionStart hook in trop-worktrees/build-m1 as build", r.returncode, 0, r.stderr)
                    if "rules for the build session" not in r.stdout:
                        failures.append(f"SessionStart hook in trop-worktrees/build-m1: didn't print its engine/CLAUDE.md: {r.stdout[:200]!r}")
                    r = subprocess.run(["/bin/sh", "-c", start or "false"], capture_output=True, text=True,
                                       env={**env, "TALLY_ROLE": "lead"}, check=False)
                    if r.returncode != 0 or "engine-coordinator" not in r.stdout:
                        failures.append(f"SessionStart hook as lead: doesn't name the skill engine-coordinator: {r.stdout[:200]!r}")
                    # the playbook's pointer, for those who write briefs, launch or change the tools (2026-11-15)
                    for who, want in (("lead", True), ("rules", True), ("", True), ("tests", False), ("spec", False)):
                        r = subprocess.run(["/bin/sh", "-c", start or "false"], capture_output=True, text=True,
                                           env={**env, "TALLY_ROLE": who}, check=False)
                        if r.returncode != 0 or ("engine/PLAYBOOK.md" in r.stdout) != want:
                            failures.append(f"SessionStart hook as {who or 'app work'}: engine/PLAYBOOK.md is "
                                            f"{'not named' if want else 'named'}: {r.stdout[:200]!r}")
                finally:
                    subprocess.run(["git", "-C", root, "worktree", "remove", "--force", wt], check=False, capture_output=True)
                    subprocess.run(["git", "-C", root, "branch", "-q", "-D", "build/m1"], check=False, capture_output=True)
        # the Stop hook's string fails closed too (the rest of F-10, G2-5): a stop-check that
        # can't run holds the turn, and says why
        stop = hook_command("Stop", "stop-check")
        if stop is None:
            failures.append("settings.json: no Stop hook runs engine/tools/stop-check")
        else:
            event = {"hook_event_name": "Stop", "stop_hook_active": False}
            for label, role, path, want in (("Stop hook as rules", "rules", None, 0),
                                            ("Stop hook as build, PATH without bash or python", "build", "/nonexistent", 2)):
                code, err = run_hook(stop, root, event, role, path)
                expect(label, code, want, err)
            shim = os.path.join(root, "engine/tools/stop-check")
            os.chmod(shim, 0o644)
            code, err = run_hook(stop, root, event, "rules")
            expect("Stop hook, stop-check not executable", code, 2, err)
            if "isn't executable" not in err:
                failures.append(f"Stop hook, stop-check not executable: says {err.strip()[:200]!r}")
            os.rename(shim, shim + ".away")
            code, err = run_hook(stop, root, event, "rules")
            expect("Stop hook, stop-check missing", code, 2, err)
            if "missing" not in err:
                failures.append(f"Stop hook, stop-check missing: says {err.strip()[:200]!r}")
            os.rename(shim + ".away", shim)
            os.chmod(shim, 0o755)
            with tempfile.TemporaryDirectory(prefix="tally-guard-test-app-") as app:
                code, err = run_hook(stop, app, event, "build")
                expect("Stop hook in a project without engine/", code, 0, err)
        # malformed input, unknown roles and tools, and a forced crash: all refuse
        edit = {"tool_name": "Edit", "tool_input": {"file_path": os.path.join(root, "engine/crates/tally/src/lib.rs")}, "cwd": root}
        code, err = call(root, ["guard"], edit, "unset", {"TALLY_ROLE": "bulid"})
        expect("unknown role refuses a harmless edit", code, 2, err)
        for label, raw in (("not JSON", "{oops"), ("empty input", ""), ("a JSON list", "[]")):
            code, err = call(root, ["guard"], None, "build", raw=raw)
            expect(f"{label} refuses", code, 2, err)
        code, err = call(root, ["guard"], {"tool_name": "Delete", "tool_input": {"file_path": "x"}, "cwd": root}, "unset")
        expect("unknown tool refuses", code, 2, err)
        code, err = call(root, ["guard"], {"tool_name": "Edit", "tool_input": {}, "cwd": root}, "unset")
        expect("Edit without a path refuses", code, 2, err)
        for role in ROLES:
            code, err = call(root, ["guard"], edit, role, {"TALLY_GUARD_SELFTEST_CRASH": "1"})
            expect(f"forced internal failure as {role} refuses", code, 2, err)
            if "internal error" not in err:
                failures.append(f"forced internal failure as {role}: no 'internal error' message: {err.strip()[:200]}")
        code, err = call(root, ["guard", "--bogus"], edit, "unset")
        expect("unknown argument refuses", code, 2, err)
        # ConfigChange: blocked and logged in build, free elsewhere
        log = os.path.join(root, "engine/BUILD-LOG.md")
        event = {"hook_event_name": "ConfigChange", "source": "local_settings", "file_path": os.path.join(root, ".claude/settings.local.json")}
        before = open(log, encoding="utf-8").read()
        code, err = call(root, ["guard", "--config-change"], event, "build")
        expect("ConfigChange as build", code, 2, err)
        after = open(log, encoding="utf-8").read()
        if "CONFIG-CHANGE BLOCKED" not in after[len(before):]:
            failures.append("ConfigChange as build: no CONFIG-CHANGE BLOCKED line in BUILD-LOG.md")
        total += 1
        for role in ("rules", "tests", "spec", "unset", "lead"):
            code, err = call(root, ["guard", "--config-change"], event, role)
            expect(f"ConfigChange as {role}", code, 0, err)
        if open(log, encoding="utf-8").read() != after:
            failures.append("ConfigChange outside build wrote to BUILD-LOG.md")
        total += 1
        # Stop hook
        stop = {"hook_event_name": "Stop", "stop_hook_active": False}
        for role in ("rules", "tests", "spec", "unset", "lead"):
            code, err = call(root, ["stop-check"], stop, role, {"FAKE_CHECK": "red"})
            expect(f"Stop as {role} with check red", code, 0, err)
        code, err = call(root, ["stop-check"], stop, "build", {"FAKE_CHECK": "green"})
        expect("Stop as build with check green", code, 0, err)
        for n in (1, 2, 3):
            code, err = call(root, ["stop-check"], stop, "build", {"FAKE_CHECK": "red"})
            expect(f"Stop as build, red, block {n}", code, 2, err)
        code, err = call(root, ["stop-check"], stop, "build", {"FAKE_CHECK": "red"})
        expect("Stop as build, red, fourth identical stop lets go", code, 0, err)
        if "STOPPED RED" not in open(log, encoding="utf-8").read():
            failures.append("Stop: no STOPPED RED line after three identical blocks")
        total += 1
        code, err = call(root, ["stop-check"], stop, "build", {"FAKE_CHECK": "red"})
        expect("Stop as build, red, counting restarts", code, 2, err)
        code, err = call(root, ["stop-check"], stop, "build", {"FAKE_CHECK": "red2"})
        expect("Stop as build, a different failure blocks afresh", code, 2, err)
        if "block 1 of 3" not in err:
            failures.append(f"Stop: a different failure didn't restart the count: {err.strip()[:200]}")
        total += 1
        with open(log, "a", encoding="utf-8") as f:
            f.write("\n## STOP-REPORT 2026-10-22: the spec seems wrong\n")
        code, err = call(root, ["stop-check"], stop, "build", {"FAKE_CHECK": "red"})
        expect("Stop as build, red, with a new STOP-REPORT", code, 0, err)
        with open(own_turns, encoding="utf-8") as f:
            ended = [line.split()[1:] for line in f]
        if ["unknown", "build", "turn-end"] not in ended or ["unknown", "lead", "turn-end"] not in ended:
            failures.append(f"Stop: the turns ended here aren't in this test's own turn log: {ended}")
        total += 1
        git = ["git", "-C", root, "-c", "user.name=guard-test", "-c", "user.email=guard-test@example.invalid"]
        subprocess.run([*git, "commit", "-q", "-am", "report"], check=True)
        code, err = call(root, ["stop-check"], stop, "build", {"FAKE_CHECK": "red"})
        expect("Stop as build, red, STOP-REPORT in the last commit", code, 0, err)
        subprocess.run([*git, "commit", "-q", "--allow-empty", "-m", "later work"], check=True)
        code, err = call(root, ["stop-check"], stop, "build", {"FAKE_CHECK": "red"})
        expect("Stop as build, red, STOP-REPORT older than the last commit", code, 2, err)
        # logged red (R-83 as amended 2026-11-08, issue #108): red only on T's tests, each
        # failing vector on a Logged-Red line of a commit on this branch, lets the turn end;
        # an unlogged vector, another red step, or the lines on master hold it as before
        os.makedirs(os.path.join(root, "engine/target/check-logs"), exist_ok=True)
        with open(os.path.join(root, "engine/target/check-logs/tests.log"), "w", encoding="utf-8") as f:
            f.write(GATING_LOG)
        subprocess.run([*git, "switch", "-q", "-c", "logged-red"], check=True)
        subprocess.run([*git, "commit", "-q", "--allow-empty", "-m", "fix(walk): no logged red yet"], check=True)
        code, err = call(root, ["stop-check"], stop, "build", {"FAKE_CHECK": "gating"})
        expect("Stop as build, T's tests red, none logged", code, 2, err)
        subprocess.run([*git, "commit", "-q", "--allow-empty", "-m", "test(walk): two of three logged",
                        "-m", "Logged-Red: g6/when\nLogged-Red: s_money_conserved"], check=True)
        code, err = call(root, ["stop-check"], stop, "build", {"FAKE_CHECK": "gating"})
        expect("Stop as build, T's tests red, a vector not logged", code, 2, err)
        if "not logged red: tests: tally-runner::s_kernel tests::s_kernel_g6_plan_pass" not in err:
            failures.append(f"Stop: an unlogged vector's test isn't named: {err.strip()[:300]}")
        total += 1
        before = open(log, encoding="utf-8").read()
        subprocess.run([*git, "commit", "-q", "--allow-empty", "-m", "test(walk): the rest logged",
                        "-m", "Logged-Red: g6/where_refused\nLogged-Red: g6/refusal_order"], check=True)
        code, err = call(root, ["stop-check"], stop, "build", {"FAKE_CHECK": "gating"})
        expect("Stop as build, T's tests red, every failing vector logged", code, 0, err)
        code, err = call(root, ["stop-check"], stop, "build", {"FAKE_CHECK": "gating-and-lint"})
        expect("Stop as build, logged red and clippy red", code, 2, err)
        subprocess.run([*git, "update-ref", "refs/remotes/origin/master", "HEAD"], check=True)
        code, err = call(root, ["stop-check"], stop, "build", {"FAKE_CHECK": "gating"})
        expect("Stop as build, T's tests red, the Logged-Red lines already on master", code, 2, err)
        if open(log, encoding="utf-8").read() != before:
            failures.append("Stop: logged red wrote to BUILD-LOG.md")
        total += 1

    for f in failures:
        print("FAIL " + f)
    print(f"guard-test: {total} checks, {len(failures)} failed")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
