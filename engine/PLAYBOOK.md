# The playbook: how engine sessions are run

One place for how we brief, staff, launch, pace and hand over the sessions that build the Tally engine. The master session and every coordinator read it whole at the start of a session and after a compaction; the SessionStart hook names it for them.

- **It holds decisions, not procedure.** The coordinator's steps are the skill `engine-coordinator`, the builder's rules are `engine/CLAUDE.md`, and the walls are `engine/RULEBOOK.md`. Where one of them and this file disagree on how sessions are run, one is wrong: fix it in the same pull request.
- **Each decision is one entry:** the pick, the options, why (our own evidence, or Anthropic's guidance), who decided and when, where it is enforced, and when to look again.
- **To change an approach,** edit its entry and the code it names, in one pull request the user merges. This file isn't a rule file, so the master, a coordinator or a rules session may edit it. The tools it names are rule files (R-80), so their half is a rules step. `guard-test` fails when the job table below and `launch`'s differ.
- **Evidence** is cited by pull request, issue and date. The run logs are in the main folder's `tmp/<run>/`, which worktrees can't see; nothing here needs them.

## 1. Who runs what

A **run** is one coordinator, one pull request: a milestone (M2), a spec round (tally 2.1.8), a rules step, a study.

- **The user** starts runs, raises limits and merges pull requests.
- **The master** (app work, no role) follows the runs, writes each brief, keeps the order of runs and reports to the user.
- **A coordinator** (the `lead` role) runs one run from its brief: it launches the role sessions, rules what the brief leaves open, measures, and opens the pull request. It never builds.
- **Role sessions** (`build`, `tests`, `spec`, `rules`) each write only their own files; the guard holds that (R-79).

**The job table** (D2, D3). A job is what a session is for; it fixes the role, the model and the effort. `engine/tools/launch ROLE … --job JOB` reads the same table (`launch --jobs` prints it).

| Job            | Role  | Model              | Effort | What it does                                                               |
| -------------- | ----- | ------------------ | ------ | -------------------------------------------------------------------------- |
| `builder`      | build | `claude-opus-5-6`  | xhigh  | its plan; then one group of a milestone per fresh session                  |
| `tests`        | tests | `claude-opus-5-6`  | xhigh  | T: the test plan, the tests in chunks, a vector per fix and per survivor   |
| `rules-step`   | rules | `claude-opus-5-6`  | high   | a tool, a check, the pin, a fence's wiring, between other sessions' turns  |
| `study`        | rules | `claude-opus-5-6`  | high   | a question about how we work, answered with measurements and one proposal  |
| `spec-writer`  | spec  | `claude-opus-5-6`  | high   | the spec text and refcore's change for rules already ruled; a patch case   |
| `planner`      | spec  | `claude-opus-5-6`  | xhigh  | a spec round's factoring: the open questions as a few general rules        |
| `critic`       | spec  | `claude-opus-5-6`  | high   | fresh and read-only: tries to break the planner's rules, once              |
| `paper-check`  | spec  | `claude-opus-5-6`  | high   | before every run's plan: each form it reaches, placed and crossed on paper |
| `coordinator`  | lead  | `claude-opus-5-6`  | high   | a milestone's or a rules run's coordinator                                 |
| `round-lead`   | lead  | `claude-opus-5-6`  | high   | a spec round's coordinator: it rules the factoring                         |
| `group-review` | lead  | `claude-opus-5-6`  | high   | `engine-reviewer` on one builder group's diff, by the gate review's method |
| `fix-review`   | lead  | `claude-opus-5-6`  | high   | `engine-reviewer` on a fix alone: what the fix brought in                  |
| `gate`         | lead  | `claude-opus-5-6`  | xhigh  | the gate's procedure: evidence, fuzz, the mutation run, timing, the report |
| `gate-review`  | lead  | `claude-opus-5-6`  | high   | the gate's one review of the whole diff                                    |

## 2. The decisions

### D1. Where this lives

- **Pick:** this file, tracked, plain Markdown. Three pointers reach it: the SessionStart hook's line for the lead, the rules role and app work, at the start and after every compaction; the first paragraph of the skill `engine-coordinator`; the first line of `engine/templates/brief.md`.
- **Options:** a skill (but `.claude/skills/engine-*` are rule files, so every edit would be a rules step with a checksum, and a skill is procedure, which the coordinator's already is); both (two texts to keep equal).
- **Decided:** the user, 2026-11-15: "in a single place that we can edit depending on what approach do we pick, and so it's not lost between different context compacts".
- **Enforced:** `engine/tools/session-start`; `guard-test`'s hook rows.

### D2. Which model runs which job

- **Pick:** Claude Opus 5.6 (`claude-opus-5-6`) for every job, a critic, the gate's whole-diff review and a study included. Claude Fable 5.2 only when the user asks for it for a named task: `--model claude-fable-5-2`, logged with the user's words. Opus 5.5 stays valid the same way.
- **Options:** all Opus 5.5 (until 2026-11-15); Fable for every judgment job (2026-11-15 to 11-22); Fable for the critic, the gate's review and studies (2026-11-22 to 12-21); Fable everywhere (twice the price per token on building and testing, most of a run's tokens).
- **Why:**
  - Anthropic (read 2026-12-21): "If you're unsure which model to use, start with Claude Opus 5.6 for most workloads", and "Use Claude Fable 5.2 for demanding reasoning and long-horizon agentic work, or when your evals on Claude Opus 5.6 at higher effort still fall short." Opus 5.6 costs what Opus 5.5 did, $4 / $20 per million tokens in and out, Fable $8 / $40; cache reads are $0.20 on all three. The evidence below is Opus 5.5's.
  - What it cost (every transcript of the account, by `usage`, % of a week): the weeks from 2026-10-26, 11-02, 11-09 and 11-16 took 92.2, 92.0, 93.6 and 133.7; Opus 91.2, 92.0, 91.3 and 94.8 of them. The rise is Fable's 38.9: round leads 18.0, planners 6.2, group reviews 4.3, critics 4.1, the master 3.2, paper checks 2.2, the gate review 0.8; the same calls as Opus's tokens about 29.
  - Where Fable found more: the gate review's blocking defects in code the group reviews had passed, M2 9 (Opus reviews), M3 3 (Fable), M4 2 (Opus; the review 1.26 %, fixing them 1.46 %) (PR #168, #227, #254); tally 2.3's critic, 6 blocking findings for 0.51 %, before any code.
  - Where no gain shows: the plan drew 8 blocking findings from its critic on an Opus planner (2.1.7) and 9, 8 and 6 on Fable (2.1.8, 2.2.1, 2.3). No run compares leads; M3 ran under an Opus coordinator for 14.7 %, and two of the four Fable-led rounds had their limit raised (2.1.8 from 28 to 40 %, 2.3 from 18 to 28 %). In tally 2.3, after three Fable group reviews and a fix review had passed the code, five more engine defects showed (D12).
  - The round's planner doesn't write its own patch: it factors, the lead rules, and a fresh spec writer writes text and refcore from the ruled plan. The critic never sees the planner's notes (D15).
- **Decided:** the user, 2026-11-15, on the master's proposal: "I like what you said let's incorporate this". The job names and `study` are this file's. Fix reviews in a job of their own: the user, 2026-11-19, "Yes to changes 5, 6 and 7, go ahead". The lead, the planner, the paper check and group reviews back to Opus: the user, 2026-11-22, "Yes I want this", on the master's measurements. Group reviews stay on Opus: the user, 2026-11-24, "Group reviews: keep on Opus", on M4's count below. Every job on Opus 5.6, Fable only on the user's request for a named task: the user, 2026-12-21.
- **Enforced:** `launch`'s `JOBS`; it refuses a model id outside its `MODELS`, and prints a note on an override. A coordinator takes the model from its brief's start command.
- **Revisit:**
  - After M4's group reviews others found more than the gate review's 2: the gate fix's review 3 blocking, the survivor sort 2 (P40), the coordinator's probes 6. Next look: the next milestone's gate, the first with an Opus 5.6 review, by the same count.
  - The critic's findings, total and blocking: 2.1.7 23 and 8, 2.1.8 15 and 9, 2.2.1 27 and 8, 2.3 10 and 6. Forms where refcore missed the new rules' own text: 14, about 50, about 20 (2.1.7, 2.1.8, 2.2.1). Words per question: about 4 added (2.1.8), 14 removed (2.2.1); 2.3 removed 259 words. Next look: the first round with its planner (xhigh) and its critic on Opus 5.6.

### D3. Effort per job

- **Pick:** builders, T, the gate and a round's planner at xhigh, but a builder group that changes no kernel file at high (`--effort high`, logged as this entry's pick); every other job at high; a Fable session the user asks for at high. `launch` always passes the effort.
- **Options:** builders at high; Fable at xhigh; `medium`, where Anthropic starts Opus 5.6.
- **Why:**
  - The move to Opus 5.6 kept the efforts (the user, 2026-12-21), which our runs measured on Opus 5.5. Anthropic's effort page says of Opus 5.6: "Start with `medium`, the default", and "A level doesn't produce the same amount of thinking as on Claude Opus 5.5" (read 2026-12-21).
  - Builders and T have run at xhigh since S. M3 tested high on one group (PR #227): G2, `check`, plain code, 0.6 k lines at 0.5 % per 1 000 with 0 blocking findings in its review and at the gate; G1 at xhigh 1.4 % per 1 000, 0 blocking; G3, kernel code at xhigh, about 1.2 % per 1 000, 10 blocking in its reviews and 3 at the gate. High held for plain code. M4's G3 `walked`, kernel code at high: 0.25 k lines, its build turn 2.6 % per 1 000, 5 blocking, then 2; its xhigh kernel neighbours G6a to G6c, 0.2 to 1.5 k lines at 0.7 to 2.2, 0 or 1 blocking (PR #254). G3 built new meaning and they planned restructuring, so the comparison shows nothing either way.
  - The planner at xhigh: one session whose plan every later session builds on; 2.1.7's ran at xhigh (the master's pick, 2026-11-22).
  - Fable at high: its prompting page says xhigh "raised scores slightly … and used many more tokens", and that at xhigh and max it reviews its own work with subagents, which D8 forbids.
  - Always passed, because defaults differ: the API's is high for Fable 5.2 and medium for Opus 5.6 and 5.5, and Claude Code's own default for each couldn't be confirmed.
- **Decided:** the retro after M0 (the user's "Accept", 2026-11-05) for the Opus jobs; the master and this file, 2026-11-15, for Fable; the planner's xhigh with D2's move, 2026-11-22; efforts unchanged on Opus 5.6, 2026-12-21.
- **Enforced:** `launch`'s `JOBS`; an override prints a note to log as a pick.
- **Revisit:** a milestone with two kernel groups of new forms, one at each effort; it measures Opus 5.6's levels too.

### D4. The shape of a brief

- **Pick:** one brief a run, from `engine/templates/brief.md`, holding only what this run adds to the skill; written for the kind of job that reads it (§3).
- **Why:** M0's coordinator worked from a 2 500-word brief and wrote 57 prompt files, 27 000 words, by hand, relearning lessons on the way (the retro after M0, blocker 4).
- **Decided:** the retro's decision 4 (2026-11-05); §3's second column is this file's, 2026-11-15, written for Fable and unmeasured.
- **Enforced:** the template; the skill's list of what every start message names.
- **Revisit:** the rounds briefed for Fable leads: 2.1.8 ruled 77 items with six rules, its limit 28 raised to 40 % (PR #209); 2.2.1 ruled 112 questions, estimate 18 to 27 %, limit 30 raised to 40, took 30.3 (PR #242); in 2.3 the brief's closed form held, no pick reopened it, but its estimate left out the hole day's own rule and review loops, limit 18 raised to 28, took 21.1 (PR #249). Next look: the first round whose lead and planner are briefed for Opus (§3).

### D5. Who decides

- **Pick:** a session takes the option it would mark recommended, logs it and goes on. Four things wait for the user: a limit raise, a merge, a force-push, a new language construct.
- **Decided:** the user, 2026-11-04: "I would prefer if the session would just pick the recommended. It should just note what it picked so I can inspect it later, it shouldn't stop to ask me questions. I only sign on limit changes + I merge ready PR's".
- **And a fifth:** removing or narrowing an ability of the language waits for the user, whatever a study, a round or a review recommends. The user, 2026-11-25: "We should never lose a capability unless it's in some extreme case. That should be our rule, and it should be always run by me."
- **Enforced:** the skill's §5: `auto-picks.md`, a comment on the issue, the pull request's "Decisions taken for you", which CI's `pr body` job checks for. Installs are never a pick: take a path that needs none, or log it as blocked.

### D6. How a session is started

- **Pick:** the master runs in an Orca terminal tab in the main folder, started once by the user with `claude`. Every session appears in Orca as its own clearly named tab, and a session that changes code works in an Orca worktree. The master starts each coordinator itself, with one `orca terminal create` whose command is the brief's start command (the role, the model, the effort, a session id fixed in advance, the title `<run> · lead`, `--permission-mode auto`, and `CLAUDE_CONFIG_DIR` when the tab opens outside `~/projects`, whose direnv sets it), and reads the tab's screen once after starting it, to see that it isn't waiting on a prompt; the user pastes nothing. A coordinator starts role sessions with `engine/tools/launch`, which opens a terminal tab titled `<run> · <job> · <n>`, in auto mode; `--headless` is the exception, for a session that needs `--max-usd`, and what `launch` takes by itself, saying so, when `orca status` fails. `launch --wait` tells it that the session's turn ended, with its result and cost; `launch --close` closes the tab, for the session that opened it and no other. `launch --worktree` makes a code-writing job's worktree through Orca, and `worktree-done` removes it. A question for the user is `tmp/<run>/ask-<n>.md` (one question, its numbers, the recommendation), and it ends the session's turn; the master tells the user, and writes the answer to `tmp/active/<run>-answers.md`, which it alone writes. A run ends with `tmp/<run>/final.md`, and its last message is the same text. Every start message says "run no `orca` command". Every prompt sent is saved in the run's `notes/`. A resume says what changed since the session's last turn, then the next step.
- **Options:** a role per folder (rejected 2026-10-31: it brings back several checkouts); everything headless (the user had a headless T killed on 2026-10-31 to watch it instead); role sessions headless unless a brief asks for a tab (2026-11-25 to 12-21: an interactive one took 14.4 k more tokens a call, about 1.1 % of an M4-sized run, which the user now pays for the sight of every session); the user pasting each coordinator's start line (until 2026-11-25: "Current flow is really painful to me"); Orca chats and `orca agent launch` (they run under `~/.claude`, in bypass mode, with no way to set a role: the Orca study, 2026-11-25).
- **Why:** the role is set by whoever launches, never by the session, or a session could make itself `rules`. Anthropic, on resuming Fable: "say exactly what you want rather than sending a simple 'continue.'" A headless session stays open while a background process it started runs (a memory watchdog held tally 2.2's spec writer 35 minutes, #221), so every start message has it stop its own; and its `result` can be a one-line afterthought, so the report is the transcript's last long message. Files carry the state and Orca the window: an answer that counts is a file in `tmp/active/`, which no role session writes; mail or typed text from another session never is (the study's §4: a session could type into another's prompt as if it were the user). The Stop hook appends a line to `<run>/turns.log` when a turn ends, which `launch --wait` reads (Orca's `tui-idle` misread our sessions). An interactive session doesn't exit when its turn ends, so its tab is closed: an open one holds 0.4 to 0.8 GB, and `--resume` beside it would have two processes write one transcript.
- **Decided:** the user, 2026-11-25, on the Orca study (`tmp/orca-study/REPORT.md`): "Current flow is really painful to me"; the rules step in the purge's pull request, "I'm fine with your recommendation, start that session"; auto mode for every session started in a tab, the user, 2026-11-26: "always start sessions in AUTO mode! In mode you started I have to approve everything" (a rules step started in the default mode waited on an approval from 01:00 to 08:24); every session in a clearly named tab of its own, and code-writing sessions in Orca worktrees, the user, 2026-12-21.
- **Enforced:** `launch` (only the lead and app work run it; its Orca form passes `--permission-mode auto`, the headless form needs none, since `-p` doesn't prompt; it fixes the session id first, writes the ids file, sets the turn log, records which session opened each tab; `--exec` runs only a spec it wrote; `--resume` refuses a session that still runs); the guard refuses the lead a raw `orca terminal close`; the guard refuses `orca` and a nested `claude`, by name or path, and any command naming `TALLY_ROLE`, in the build, tests, spec and rules roles (R-81, R-79), and `tmp/active/` to them (R-79).
- **Revisit:** the first run with every session in a tab: what an interactive role session cost a call against a headless one, and whether auto mode holds one that would stop on a prompt.

### D7. What runs beside what

- **Pick:** one writer in a worktree at a time, and the build worktree never waits. Group N+1's builder starts with group N's review, in the same minute; if it lacks T's vectors or a patch, it starts on the part of its plan that needs neither. T writes in its own worktree and branch from its first chunk, and the coordinator merges it in between builder turns. A plan-only session never shares a worktree with a writer. Two heavy jobs at most (D18).
- **Why:** M1's builders sat idle through each review until the overlap (the user's "Yes", 2026-11-08). In M2 a plan-only builder's Stop hook went red on T's uncommitted edits in the same worktree (pick P10), and T's long ledger work blocked the next group until T moved to its own worktree (P39). In M2 the build worktree stood idle 2.8 hours for reviews from G4 on, and 27 minutes for a turn of T's inside it.
- **Decided:** the user, 2026-11-16, on the process study after M2: "I agree to chagnes 1,2 and 3".
- **Enforced:** the skill's §3; `launch` warns when two heavy jobs already run.

### D8. Sub-agents

- **Pick:** none. Every start message says so. Two exceptions: a review's single `engine-reviewer`, told to spawn none; a study's page fetches.
- **Why:** on 2026-10-24 three agents spawned 11 of their own under open-ended scopes and used about 15 % of the week; the user: "I can't afford this". Anthropic, for Fable: "subagents can account for a large part of what a session costs".
- **Enforced:** by the prompt only.
- **Revisit:** the installed Claude Code knows `CLAUDE_CODE_MAX_SUBAGENT_SPAWN_DEPTH`, and its docs say `1` turns nesting off. Untested here; if a run shows it holds, `launch` sets it and the prompt line goes.

### D9. Budget

- **Pick:** a limit is a safety stop, never a target to save against.
  - A brief gives the estimate with its basis, the limit, and a wind-down line one point under it. A small session gives a plan, a stop and a hard stop (1.5, 2.5 and 3 % for a study). A brief for a run with a Fable session (one the user asked for, D2) gives the Fable meter's estimate beside the week's (D10): Fable's part fills the Fable meter about four times as fast, and the week meter about twice.
  - When the plans' re-estimate passes the limit, the coordinator asks then, in one question with the numbers.
  - At the wind-down: finish the green step, push, write `RESUME.md`, ask for the new limit.
  - Approved quality work is never cut to fit.
- **Decided:** the user, 2026-11-04: "I don't care about budget to be honest I just want to have a limt to not wake up to 0% left. I'm fine with raising it if necessary to deliver good results, just always run the ask through me".
- **Why:** every limit so far was raised: M0's four times, M1's to 40, 48 and 55 %, 2.1.7's from 20 to 25 %. M2's went from 30 to 50 % at plan time, before any code: the early ask working.
- **The account's limit is not the run's.** On 2026-10-26 the account hit its weekly limit while the session measured its own share at 22 %. When the week's meter is high before its reset (Mondays 16:00, Warsaw), the user sets an earlier wind-down (2026-11-08). After a limit error, resume the stopped sessions by id; never start new ones for the same work.
- **Enforced:** by the coordinator measuring after every chunk (the skill's §5), which is a prompt, so a runaway inside one chunk isn't caught. `launch --max-usd N` passes Claude Code's `--max-budget-usd`, a hard stop for one headless session by its own estimate; 1 % of the week is about $34 at Opus's list price. It works only in the headless form (Claude Code: "only works with --print"). It is optional and untried: use it first on a review session, at twice its stated stop, since it ends a turn where it stands.

### D10. Measuring cost

- **Pick:** `engine/tools/usage <the run's ids file>` after every chunk, logged in `progress.md`. Its figure is a share of the week (8.6 million weighted tokens to 1 %, calibrated on Opus). A Fable call counts inside it at Fable's list price beside Opus's: twice on input, output and cache writes, the same on cache reads. One ids file a run holds every session, whatever its model; a block by model shows each model's part, and Fable's tokens as Opus's and in dollars. After the total, the run's share, two lines estimate the account's own meters in points, each marked as no run's share: the week meter, for every model, Opus's part plus twice Fable's; and the Fable meter, a second weekly meter for Fable alone, about 4.2 times Fable's part.
- **The weekly limit doubled in December 2026,** so a meter point is expected to be about two of `usage`'s old points; `usage`'s own unit doesn't change, so past runs stay comparable, and the first run measures it.
- **Why:** three all-Opus weeks of 92 to 94 % by `usage` each filled one week, so Opus's factor is about 1. With it, three stretches, each the tool's Opus and Fable parts against the week meter's rise, put Fable's factor at 1.7 (2026-11-17 22:00 to 11-18 08:40, clean: 15.06 and 5.18 against 24 points; the Fable meter rose 22), at least 2.1 (2026-11-21 14:48 to 11-22 about 08:00: about 10.3 and 7.0 against 25 or more) and at most 2.2 (2026-11-16 16:00 to 11-18 08:40, other work inside: about 43.5 and 15.0 against 76 or fewer). One factor of 1.2 on the total, read on a quarter-Fable stretch, read low on tally 2.3's 40 %. In tally 2.2.1 two sessions logged the week meter's line as their share (T 5.3 for 4.41); the lines now say which is the share.
- **Decided:** the user, 2026-11-15: a run's budget and its stops count Fable. The two meter lines: taken by the user after M3 (2026-11-19, the brief of the process step after M3); the week meter by model, with D2's move (2026-11-22).
- **Options:** Fable apart from the week's share, in a second ids file (the master's first practice, when the metering wasn't known); Fable in dollars only (if it billed to usage credits, as Claude Code's docs say it can).
- **Enforced:** `usage`'s `PRICED` and `METERS` tables; `guard-test`'s planted transcripts.
- **Revisit:** the user's count by resets would put Fable's factor near 4, which no reading confirms. One pair of `/usage` screenshots at a run's start and end, beside `usage`'s two parts for the run, settles it.

### D11. Estimating size and cost

- **Pick:** a group's size comes from the measured lines of the nearest group already built (BUILD-LOG's size lines), its cost from the last run's measured rates (§4). Never from refcore's length, never from a fresh guess. The overrun is reported after each group.
- **Why:** M0's plan priced a builder at 0.22 % per 1 000 lines, and it measured 0.6. M1's plan expected 10 600 lines, and M1 built 24 000 (PR #110). 2.1.7's planner said 880 engine lines, and the builder changed 2 800 (PR #157). Under this rule, M2's first four groups landed at 0.86, 0.63, 0.9 and 1.2 times their plan (PR #168). In 2.1.8 each group's review loop cost about as much as the group, and the estimate hadn't counted it (#208): a plan prices the loop with its group.
- **Decided:** the retro's blocker 8 (2026-11-05); the nearest-group rule is the M2 brief's, 2026-11-14.
- **Enforced:** the template's §5; the skill's §3 and §5.
- **Revisit:** M4's plan said four groups, about 2.3 k lines and 20 to 24 %; M4 took 25.4 %, about 6 of it a performance round no plan held (#256). Tally 2.3's study estimated 9 to 16 % and the round took 21.1: it left out the review loops of the rule the cut handed its cases to (5 blocking findings, 11 of 22 picks), so an estimate prices the rule a change leans on, with its loops.

### D12. The review loop

- **Pick:** after each builder group, a fresh session reviews that group's diff with `engine-reviewer`, in its own worktree, writing nothing but its probes. It puts the group's new forms through each form already built, on both engines, on texts of about ten lines, and reads the spec where the two agree. Blocking findings go back to the group's builder. One review of the fix follows, which blocks only on a defect the fix introduced. A last fix is checked by the coordinator's own probes against refcore. There is no third review. The gate reviews the whole diff once.
- **Why:** M0 reviewed only at the gate: 5.1 % and 8 hours, in rounds of 6, 1, 3 and 0 blocking findings. Since then, fix reviews keep finding defects the fixes brought in: M1's groups 2, 3, 5 and 7 (2, 2, 1, 2), 2.1.7 (2), M2's groups 2, 3, 4 and 6 (2, 3, 1, 3). So the fix review stays, and a builder sweeps the engine against refcore over the probe files before each fix commit: every line that turns from same to different is explained. Refcore and the engine can be wrong alike (eight of nine findings in one 2.1.8 review, #208): matching them doesn't stand in for reading the spec. The pin oracle accepts a hole wherever the hole names the day, so in tally 2.3 three engine defects showed only when T compared the two interpreters' outputs on its texts line by line: that comparison is T's turn on the engine once the last group is merged into T's branch, before the gate's review (#250 proposes a standing check).
- **When to stop patching:** when a fix review finds a blocking defect in a form the last fix mended, the coordinator rules the one statement that decides every case of it, and the next fix builds that (M3's #235 drew findings from four reviews in a row until the gate's fix did, PR #227). A fix at a fault's cause gives way to the narrow fix when it moves another answer (tally 2.2's moved three, #221).
- **Decided:** the retro's decision 1 (2026-11-05); the bound, M1's pick P37; the method, the user's "Yes to changes 5, 6 and 7, go ahead" (2026-11-19), on the process study after M2.
- **Enforced:** the skill's §3 and §8; `.claude/agents/engine-reviewer.md`.

### D13. Mutation runs

- **Pick:** on GitHub only, one whole run for each run that changes kernel files (a milestone, a spec round), dispatched when the last group's fixes are merged, beside the gate review, so nobody waits for it at the end. A second whole run only when the score misses the floor, or when the gate's fixes change kernel files. No dispatch per group, none nightly. The floor between milestones: the score is in the gate's report and may be no more than 2 points under the last tagged milestone's (M3: 90.9 %); the final engine's gate keeps 90 %. After the run, the builder sorts the survivors (an input for each row a test could kill), T takes one turn with the sort in hand, and the builder lists the rest. On the Mac, only a proof of one mutant, a few minutes. Never a re-run for test times.
- **Decided:** the user, 2026-11-12: "Why on earth are we running this locally instead of on github?"; 2026-11-14: "I don't want to wait an hour for full mutation run again"; 2026-11-19, "Do so", to the master's proposal (one whole run per milestone, at the gate; a softer bar between milestones; R-88 quotes it).
- **Why:**
  - Since M1 about 40 dispatches and 60 hours on GitHub, 11 of them with no score. The gate waited 2.7 hours in M3, about 5 in M2 and most of 33 in M1. The work per run doubled in M2 (824 runner-minutes at M1's end, 1 668 at M2's, 1 680 to 1 967 in M3).
  - What the runs found: one wrong number (#137), four dead checks, the tests thinned by tally 2.2's cuts (87.5 %), and a few hundred corner tests. M3's reviews found about 20 blocking defects for 2.7 % of the week. In 2.2.1, T's first pass without the sort stopped with 29 rows unsorted; the sort made the second work. Tally 2.3: one whole run, 89.9 %, 148 minutes, no second run.
  - M4: 88.2 % first, under the 88.9 % floor; the survivor sort (0.63 %) found two engine defects (P40); 90.2 % second. Two dispatches died at their baseline on a test over its cap (P35, P45); `mutants-gate slow` names each cap and warns first (the skill's §8).
  - The shard job has 90 minutes since 4fa66bfd: GitHub shows a job's timeout as `cancelled`, and three whole runs were lost to the 45-minute cap.
  - Local batches cost M1's gate three runs of over 3 hours and left a mutant in the tree. A check that guards a stand-in for what another measures directly, and flaps, goes: the per-test 20 s check was red in 4 of 5 runs on runner noise (PR #166).
- **Enforced:** R-87 and R-88; `.github/workflows/engine.yml`, whose baseline and coverage jobs run on a dispatch alone (rules-selftest's clean run holds it); DONE gate 8; the skill's §3 and §8; `engine/CLAUDE.md` §3.
- **Revisit:** if the score falls at two milestones in a row, the master raises the floor with the user.

### D14. The check loops

- **Pick:** `check quick` after an edit, `check commit` before a commit, the full check on GitHub for every push. The two local checks stop at the first red step and say which steps didn't run. `quick` runs the lints, the unit tests and the next milestone's report; `commit` adds T's gating vectors and the fences' equivalence suites, which `quick` leaves out. Targets: `quick` 45 s, `commit` 3 min, a pull request's CI 12 min with no gate-8 run beside it. A check's time is a requirement with a target: `engine/tools/timeline` prints each loop's median and its red-run minutes at every gate, beside the cost. A change to a tool or to CI is proven by its selftest case and the pull request's own CI.
- **Decided:** the user, 2026-11-11: "it's impossible to develop anything with checks so slow." The stop, the suites out of `quick` and T's vectors in `commit`: the user, 2026-11-16, "I agree to chagnes 1,2 and 3", on the process study after M2.
- **Why:** at M1 the local full check took 15 to 47 minutes and builders waited 54 % of their active time. PR #139 brought the loops to 32 s, 59 s and 8.5 minutes. In M2 the loops grew back unseen: `quick` ran at a median 109 s over 189 runs and builders spent 7.4 of 32.5 hours in checks; 65 red runs failed on a lint and still ran every test; three fence suites were 97 % of `quick`'s test time, and no local check ran T's vectors (pick P53). In 2.2.1 and 2.3 a builder's green `quick` still took a median 82 and 81 s: `launch` passed `CARGO_INCREMENTAL=0`, which overrode `check`'s incremental builds; without it, 37 s after a change (2026-11-22).
- **The engine's own speed,** beside the checks': the manifest's floors (`engine/MANIFEST.md` §3: a document checked in 5 s, a 30-year forecast in 2 min, five scenarios in 10 min, 300 futures in 30 min, 8 GB) are the gates from now on, at every milestone, on documents of a real household's size, on the reference Mac. `engine/spec/PERFORMANCE.md` and `DONE.md` still hold the earlier P8 numbers as gates, which become aims for the last milestone; the performance run's brief carries that change, by the spec role (the user, 2026-11-26: "yes, change it and I approve changed veersion").
- **Enforced:** `engine/tools/check`'s modes, `check fences` for a builder on a fence, and `engine/tools/milestones.toml`'s `quick_leaves_out`; R-77 and R-82, with R-82's selftest cases; the Stop hook; `timeline`'s tables in the gate's report (the skill's §8; the user, 2026-11-19: "Yes to changes 5, 6 and 7, go ahead").

### D15. Spec questions and spec rounds

- **Pick, mid-build:** where the spec is clear the engine follows it, T holds the vector, and refcore waits for the round. The coordinator rules a spec question at once and sorts it: settled by an existing rule (cited), or new (an issue for the next round, labelled with its class). A patch release mid-build only for a wrong number or an unsound rule. A patch never holds a builder: the builder starts on the spec's text, and the patch and its pin merge at the next turn boundary.
- **Pick, the paper check (rule 1: place it before it is built):** every run has one, before its plan, not only a big milestone. It has a row for each built form the run reaches, not only those its "Builds" names, crossed with the forms it meets. Each new form's place is named: core, a translation into core text, or a view behind an edge that nothing in the model reads back. Each state it meets is given its carrier: the context (it varies around a value: the law date, the cut, pins, the world, the axis, the path), the result (it stands in a value's place or sits inside one: a hole, a refusal, a window), or membership (it says whether a movement counts). A meeting no general rule answers is listed as a sentence of its own, with its reason, for the plan's critic.
- **Pick, the round:** factoring before any text. Questions are grouped into classes, each given one rule in a named solved form. A rule passes only if it decides 3 or more items across 2 or more features with no exception, replaces case text and adds no construct. A fresh read-only critic tries to break the plan, and the planner answers once. The round closes whole: spec, refcore, tests and engine agree when it merges. The spec, counted in words, doesn't grow.
- **Decided:** the user, 2026-11-10: "we should think about general rules our engine could follow so we hit a lot of birds with one stone"; 2026-11-13: "I just don't want spec rounds to produce more edge cases. The point is that they make spec simpler and cleaner." The paper check in every run: the user, 2026-11-26, "Yes", to the language research's three rules (`tmp/lang-research/REPORT.md`).
- **Why:** M0's three mid-build patches cost the builder about 3.5 hours of waiting, six steps each. 2.1.6 ruled case by case: 1 918 words for 24 issues. 2.1.7 factored: 361 words for 84 questions. M2's first patch took 10 minutes to write and 60 to re-run the stored baselines, and G4's builder waited 86 minutes for it.
- **The tripwire for 2.1.8** (the master, 2026-11-15: about 5 rules and no longer a spec, or the language simplified before M4) was met, and the engine still built about 8 300 lines against a plan of 4 900 (PR #209). The user had the language simplified before M3: nine cuts, tally 2.2 (2026-11-17). A **cuts round** removes the forms the user picks from a simplification review, whole, in the spec, refcore, the tests and the engine; removing costs about two fifths of building (§4). M4's paper check took 0.26 % for 80 cells: 15 of the run's 55 spec questions and 3 of its 31 blocking findings were on its list (PR #254).
- **Why the paper check is every run's** (the language research, 2026-11-25, §1 and §3): a feature's general rule was written after its cases, at a build's price, on two interpreters, twelve times in the rounds 2.1.7 to 2.3.1; until it is written, each form times each state is a cell built path by path. What protected a feature was a carrier stated before it was built: pins had one, written after their cases, and came back in three runs; the cut, passed and never matched, never came back. In M4, 40 of the 55 spec questions sat outside the check's rows; of the 15 inside, it raised 8 before the build. It settles questions, not engine faults. Its price: M4's 80 cells took 0.26 %; with M4's four reached families as rows and columns, 168 cells, about 0.55 % of a week.
- **Lessons (#221):** when the spec writer runs ahead of T, one pin and one proof serve the groups that follow. After a spec edit, a fresh reader takes the whole document: in tally 2.2 one found 16 leftovers that the edit tables, the critic, the writer's greps and three reviews had passed.
- **Enforced:** the skill's §4; the round's brief; the word counts in the pull request's "How it was checked".

### D16. Git

- **Pick:** one session, one role, one branch, one pull request into `master`. Sessions push and open pull requests; the user merges; Claude tags after the merge. Merge commits, never a squash or a rebase. A dependent pull request is stacked: built on its parent, base `master`, its body starting "Stacked on #X: merge that first". A wrong commit already pushed gets a new branch, not a force-push. Nothing under `tmp/` is tracked. No AI attribution anywhere. One `Closes #n` per line.
- **Decided:** the user, 2026-10-31 ("I could do merging but you should create tags") and 2026-11-01: "Instead of merging PR's on your own just make sure they are green and stack the ones that depnd on others."
- **Why, the newest lessons:** in M2, T pushed a commit whose scope `commit-check` refuses, then one with a 73-character subject, because its check ran through a pipe that hid the exit code (picks P56, P64). Read a check's own exit code. In 2.1.8 the local spec tag, one for every worktree, moved while T worked elsewhere and turned T's check-frozen red for a night: move it only between turns. And `commit-check` wants an engine commit after T's last logged-red commit, so a round where the two work side by side ends on the builder's closing commit (#208).
- **Enforced:** the guard (R-132, and `commit-check` before every push, R-100); `merge-pr`; `worktree-done`; `engine.yml`'s `changes` job, which fails on a tracked `tmp/` file (in `ci.yml` until the purge, 2026-11-25).

### D17. Hand-offs and compaction

- **Pick:** state lives in files, never only in a context.
  - A run's folder `tmp/<run>/` in the main checkout: `progress.md` (one line a step, timed from `date`), `auto-picks.md`, `ids.txt`, `notes/` (every prompt), `RESUME.md` before any pause.
  - The builder's `engine/BUILD-LOG.md`. What must outlast the run goes in the pull request and its issues.
  - A worktree can't see the main folder's `tmp/`: a brief names such files by absolute path, and the coordinator copies in what a role session needs.
  - After a compaction, read this file, the brief, then `RESUME.md` or `progress.md`. Never read the big inputs whole again; write each deliverable to disk as soon as its inputs are read.
  - A brief names the form of the session's last message, in lines.
- **Why:** on 2026-10-22 a session re-read 400 KB of reports after every compaction and looped. M0's restart wiped a worktree kept in a scratchpad. Practices kept only in the master's memory were lost between compactions, which is why this file exists.
- **Enforced:** the SessionStart hook, at startup and after a compaction; the skill's §7; R-79 lets every role write `tmp/`.

### D18. The Mac

- **Pick:** two heavy jobs at most, niced, across every session. Each process within 8 GB. 30 GB of disk free before a launch. The user's own processes are never stopped, and stopping them is never suggested: shrink the engine's side. A session stops only a process whose pid it started, never by a name pattern.
- **Decided:** the user, 2026-10-31: "could we limit it so we don't cross 60%?"; 2026-11-06: "Why would I stop it, it's my work".
- **Why:** on 2026-10-27 one run reached 83 GB and filled the disk with swap. A full disk lost M0 a builder turn. In M2 a spec session's `pkill -f` killed the rules step running beside it (2026-11-15). "Keep refcore runs to one process at a time" was read as one job and cost tally 2.2 an hour: the rule is one heavy command at a time, at the suite's own job count (#221).
- **Enforced:** `launch` (the 30 GB floor, the job counts, `nice`, the warning at two heavy jobs); the watchdog `engine/tests/tools/memcap.py`; the skill's §9. The kill rule is a prompt line.

### D19. Talking to the user

- **Pick:** about 5 plain lines a message, about 8 for a run's final report; details go to files. Numbers before adjectives. A pull request's title is the outcome, its description the six sections of `engine/CONVENTIONS.md`. Every brief says how long the answer it wants back is.
- **Decided:** the user, 2026-10-23: "speak simpler to me. to be one-tenth of this text to answer my question."
- **Why, for Fable:** "Effort has little effect on the length of assistant turn responses. Use prompting to change the length and tone of replies", and "Write for an intelligent but low-context reader."
- **Enforced:** CI's `pr body` job; the skill's §9.

### D20. Facts about models

- **Pick:** before a brief or a message names a model id, a price or a default, check the installed Claude Code and Anthropic's pages, not memory. A new model is a rules step: its id in `launch`, its prices in `usage`, its jobs in the table above.
- **Why:** on 2026-11-15 the master sent `claude-fable-5-1` and a price of $10 / $50 from a stale cache; the user: "You told it to use Fable 5.1 when 5.2 is out for some time already".
- **Enforced:** `launch` refuses an id outside `MODELS` (`claude-opus-5-6` checked against Claude Code 2.1.354, which ran it, and its price against Anthropic's pricing page, 2026-12-21; `claude-opus-5-5` and `claude-fable-5-2` stay for overrides and old transcripts).

### D21. The freeze, and a redesign between runs

- **Pick:**
  - **Signal A freezes.** After D12's one statement on a feature, each new blocking defect on it, whoever finds it (a review, the gate, the coordinator's probes), is ruled one of two ways, and the pick says which: the statement decides it, and the builder builds that; or it doesn't. The first the statement doesn't decide freezes the feature: no second statement is ruled in that run. Its rows are held under one issue; no fix is built; the run closes without it; the pull request names the feature. Only the user's decision on the redesign lifts the freeze. No held row is dropped: the redesign's build answers each.
  - **The freeze's bound:** a frozen feature keeps its known wrong answers until its redesign is built, and no run that builds on that feature starts first.
  - **Signal B asks.** A feature with 15 % or more of a run's blocking review findings, and at least three, in two of the last three runs that touched it since its design last changed, is named at the close with its numbers. It freezes nothing; the user says whether it gets a study.
  - **A feature label on every finding,** from this list, so B can be counted: `windows` (windows and the hole day), `links` (links, `fulfils`, existence), `read-set` (`explain`, `inputs-of`, the register: what a result read), `pins`, `same`, `keys`, `joint` (joint models), `scenarios`, `messages`, `operations`, `rates`, `calendar`, `aggregates`, `bounds` (the `≈` mark: how a bound's end is held, where a bound is kept, money and `int` with one), `distributions` (`cdf`, `pdf`, `pmf`, `quantile`, `crps`, `LOAD-TO`, the limit of work), `iteration` (`solve`, a recurrence by name), `other`. A feature built later gets its label in the run that builds it, as M6 gave the last three before `other` (issue #267, 2026-12-22): by them its 28 blocking findings are `bounds` 13, `distributions` 9 (`LOAD-TO` 5, the limit of work 3, a quantile 1), `iteration` 2, and `keys`, `messages`, `pins` and `other` 1 each, so `bounds` and `distributions` pass B's mark in their first run.
  - **A redesign is a study between runs,** in eight steps. (1) Frozen first. (2) Between runs, as a study. (3) From the abilities: each one the feature gives is listed and shown on a text that runs today; a narrowing goes on the user's list, with the variant that keeps it and its price (D5). (4) Placed: each construct's place and its state's carrier named (D15's paper check), and every sentence of its own listed with the reason no general rule decides it. (5) Three candidates or more, today's among them, each reduced to a form solved elsewhere. (6) On real texts, by machine: every case, integration and ledger text that writes the feature rewritten and run on a scratch refcore, and each held row re-read: can't arise, or answered by the rule; a count of real use prices a candidate and excuses no gap. (7) A fresh critic, once; then the user decides. (8) Built as a run of its own, with a mechanical translation of the old texts; the old form goes at once. No design is adopted inside a running round.
- **Options:** the windows review's drafted rule (2026-11-21, not taken): three signals, both A and B to freeze, B feeding a watch list. A third signal, three sentences of a feature's own in a plan's table: dropped, since on today's text it fails the window redesign the user took and passes links' plan, which claimed one statement. A fourth rule, a fix's statement and its readers at the first sibling: withdrawn, since 2.2.1's lead ruled statements at the first review and the fix reviews still found 7 and 10.
- **Why** (the language research, `tmp/lang-research/REPORT.md` §2 and §3, 2026-11-25):
  - The test on the record: A, over every D12 statement in five runs, fires on five of thirteen, in windows (2.2.1), `same` (2.2.1), the read set (M4) and links (M4, 2.3.1). It is quiet on eight, where the statement decided what came after or nothing came: M3's law dates, M4's built-ins, pin literals and type sampler, 2.3's hole day, 2.3.1's pins twice and `same`. For links A fires at M4's gate, before 2.3.1 was planned; for windows, 2.7 hours before the user stopped 2.2.1's window work. B names windows at M2's close, `same` at 2.1.8's and the read set at M4's.
  - What it would have saved: on links, 11 to 12 points of 2.3.1 (group 2's 7.1, which also built two other items, and 4 to 5 after the design taken inside the round); on windows, by B, about 24. **The savings are gross:** a redesign fired earlier is still paid for (the windows review's 1.5 and tally 2.3's 21.1 came anyway); the record gives no net figure.
  - What it costs: a run that closes with held rows; a study each time A fires, 1.5 to 2.5 % with its critic 0.3 to 0.5; the redesign's build, a run of its own (tally 2.3 took 21.1 % against an estimate of 9 to 16, D11).
  - Between runs, because in 2.3.1 a design study ran beside the round and its design was taken within 25 minutes of a 15-minute critic. The manifest (`engine/MANIFEST.md` §6): redesign beats patching, and a feature that keeps producing edge cases is probably wrongly designed at heart.
- **Decided:** the user, 2026-11-26, on the research: "Yes" to the three rules, and "Yes" to the freeze as a standing rule with its bound. D12 stays as it is; D5 holds the rule on abilities.
- **Enforced:** the skill's §3 and §4 (the freeze, the labels); `engine/templates/pr.md`'s "Frozen in this run"; otherwise by prompt.
- **Revisit:** B's labels rest on one session's sort of 300 items, whose counts on the read set and `same` disagree with the windows review's. The first run under this rule reports what A and B named, with B's numbers by these labels.

## 3. Writing a brief

**Every brief has these parts,** in this order, and nothing a skill already says:

1. Who the session is: its job, role, model and effort; the command the master starts it with, and its tab's title (D6).
2. The goal, and what done means, as things that can be checked.
3. Why, in the user's words, with the date.
4. What is in scope, as a closed list; what isn't, and where each goes.
5. What differs in this run. Only that: the procedure is the skill's.
6. What waits for the user, as a closed list (D5). Everything else is the session's.
7. The budget: the estimate with its basis, the limit, the wind-down (D9).
8. The walls: the seal, the Mac, git. Each is held by a tool, so each is short.
9. What comes back: the files, and the last message's form in lines.

Measured sizes, in words: M1's brief 2 247, 2.1.7's 2 978, M2's 2 291; a rules session's 1 400 to 1 800; the brief this file came from, written for Fable, 1 314.

**Two forms of the same brief.** The first is every run's and every builder's, a round lead's and a planner's too. The second is a critic's, the gate review's and a study's: it was written for Fable (2026-11-15), and those jobs keep it on Opus 5.6 (2026-12-21; the core study's brief is the first), as does a Fable session the user asks for.

|                 | For a run, a build, a round                                         | For a critic, the gate's review, a study                                                           |
| --------------- | ------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------- |
| It gives        | the scope and the order of steps; the method by pointing at a skill | the goal, the bar, the inputs and the form of the output; the method is the session's              |
| Steps           | named and ordered wherever order matters                            | only the constraints that are real: the critic never sees the planner's notes; one answer, bounded |
| Prior art       | may be given as forms to try first                                  | given as inputs, never as a script                                                                 |
| Open choices    | "take the recommended option and log it"                            | named one by one ("you choose where it lives"), beside the closed list of what waits               |
| Rules           | a closed list, verbatim in every start message                      | the same walls, each with its reason; "never" only where a tool also refuses                       |
| Old cautions    | kept while the failure they answer still happens                    | removed once it doesn't                                                                            |
| The budget line | the estimate, the limit, the wind-down                              | the stop alone; no running count shown to the session                                              |
| Length          | 2 000 to 3 000 words a run; a start message 150 to 400              | 600 to 1 400 words                                                                                 |

**Why the second column reads so,** from Anthropic's page on prompting Fable 5.2; none of it is measured on Opus 5.6:

- "The model treats an instruction that contains 'never' as absolute." A rule that has a condition is written with it: "ask before deleting", not "never delete".
- Cautions pile up: "Remove notes you no longer need", and "Name the steps that need no approval". A listed approval made the model hold back about half of routine requests in Anthropic's tests.
- Removing a large token budget shown to the model lowered cost at equal results.
- A line that makes the session the owner of a design ("its design is up to you") raised consolidation from under 10 % of runs to about 75 %, and output tokens by 70 to 80 %, with more unrequested changes. Use it for a study's proposal. Leave it out of every job that should change little.
- An example: 2.1.7's factoring section was seven numbered steps in about 900 words. For the Fable planners of 2.1.8 to 2.3 it was the inventory, the five-part bar, the core's principles, what each rule's entry must hold, and the counts on top. Restating, sorting and grouping are method, and go.

**What isn't known yet:** no run of ours has compared a short brief with a long one, on Fable or on Opus. Anthropic's page says that "some instructions and interventions designed for earlier models raised cost, caused side effects, or no longer had an effect"; it doesn't say "too prescriptive" in those words. 2.1.8 to 2.3 were its tests (D4).

**A start message** for a role session is the skill's §2 list, plus one line since M2: stop only processes whose pid you started (D18).

## 4. The numbers a plan uses

| Run                         | Cost, % of the week | Changed lines in `engine/crates` | % per 1 000 lines | Note                                                                                        |
| --------------------------- | ------------------- | -------------------------------- | ----------------- | ------------------------------------------------------------------------------------------- |
| M0 (PR #70)                 | 26.4                | 32 800 added                     | about 1.05        | the builder alone 0.6; the gate about 20 % on top                                           |
| M1 (PR #110)                | 49.9                | 24 000                           | 2.1               | three limit raises; gate 8's method changed mid-gate                                        |
| 2.1.7 (PR #157)             | 20.2                | 2 800                            | not comparable    | 84 questions, 10 rules; the planner 6.5 of it                                               |
| M2 (PR #168)                | 37.6                | 17 300                           | 2.2               | 1.66 after group 5; the Fable gate review 1.2 of it                                         |
| 2.1.8 (PR #209)             | 34.3                | 6 211, and about 3 000 of fixes  | not comparable    | 77 items, 6 rules; each review loop cost about its group                                    |
| Simplification review       | 1.96                | none                             |                   | a Fable study: 10 proposals, 9 taken                                                        |
| 2.2 (PR #215)               | 22.6                | 9 229 out, 2 127 in              | 0.82 all-in       | builders 0.79 per 1 000 removed, 1.01 with reviews; T 0.82 per 100 texts                    |
| Operations (PR #225)        | 1.88                | none                             |                   | `OPERATIONS.md` rewritten                                                                   |
| M3 (PR #227)                | 14.7                | +5 070 −2 560                    | 1.9               | 12.5 h: T 3.9, builders 5.3, reviews 2.7, gate 0.8, rules and spec 0.6, coordinator 1.4     |
| Process after M3 (PR #240)  | 1.06                | none                             |                   | a rules step: five changes                                                                  |
| 2.2.1 (PR #242)             | 30.3                | 4 046 in, 923 out                | about 6 all-in    | 112 questions, 3 rules and 23 rulings; each review loop cost about its group                |
| Windows review              | 1.5                 | none                             |                   | a Fable study: the paper check, a critic; M recommended and taken                           |
| 2.3 (PR #249)               | 21.1                | 5 459 out, 3 162 in              | 0.78 removed      | builders 0.78 per 1 000 removed, 1.17 with reviews; T 2.6 per 100 texts; lead 4.3           |
| Process after 2.3 (PR #251) | 0.44                | none                             |                   | a rules step: four changes                                                                  |
| M4 (PR #254)                | 25.4                | +5 958 −1 267                    | 3.5 all-in        | 35.6 h, 5.8 idle; the performance groups 5.3 for 3.7 k (1.4), the rest 20.1 for 3.5 k (5.7) |
| Purge (PR #264)             | 0.6                 | none                             |                   | a rules step: the app side out, the Orca form, the guard's holes shut                       |
| Language research           | 1.66                | none                             |                   | Fable: three studies, a synthesis, a critic; 3 rules taken (D15, D21)                       |

- **One session:** a group's builder 0.5 to 3 %, a build turn alone 0.3 to 0.75 (M4); a group review 0.14 to 0.41 % on Opus (M4), 0.43 to 0.73 % on Fable (2.2.1, 2.3); a fix review 0.14 to 0.4 %; a turn of T 0.2 to 1.4 %; a study or a rules session 0.25 to 1.1 %; inside a research run, a study 0.3 to 0.5 % and its critic about 0.1 to 0.2 (the language research).
- **A headless study has no page fetch:** the project's settings allow Edit, Write and Bash alone, so WebFetch and WebSearch are refused; the language research fetched its pages with `curl` into its notes, read as data (its pick P3, 2026-11-25).
- **A group's builder and review together,** M2: 0.85 to 1.85 % per 1 000 lines; the highest was a small group of corner cases.
- **Wall time:** a group with its fix loop 2.5 to 5 hours, about 38 % of a builder's time inside checks at M2; a gate-8 dispatch 56 to 129 minutes, its runner-minutes over 20; a pull request's CI 11 minutes alone, 18.5 beside a gate-8 run.
- A Fable session costs 1.3 to 1.6 times the same tokens on Opus by `usage`'s figure, not twice: twice on what it writes and reads fresh, the same on cache reads (D10). M2's gate review was 0.95 % as Opus's tokens and 1.22 % as Fable's; this file's own session 0.22 % and 0.34 %.

## 5. Sources

- **Anthropic, read 2026-11-15** on `platform.claude.com/docs/en/`: `models/fable-5-2/overview`, `models/fable-5-2/whats-new-fable-5-2`, `models/fable-5-2/migration-guide` (its second half only as a summary), `about-claude/models/overview`, `build-with-claude/effort`, `build-with-claude/prompt-engineering/prompting-claude-fable-5-2`.
- **Anthropic, read 2026-12-21** there: `about-claude/pricing`, `about-claude/models/overview`, `models/opus-5-6/overview`, `models/opus-5-6/whats-new-opus-5-6`, `build-with-claude/effort`, `build-with-claude/prompt-engineering/prompting-claude-opus-5-6`.
- **Claude Code, read 2026-11-15** on `code.claude.com/docs/en/`: `model-config`, `cli-reference`, `headless`, `sub-agents`, `skills`, `costs`, `settings`. The installed version is 2.1.354 (2026-12-21), and runs `claude-opus-5-6`.
- **Not confirmed:** Claude Code's default effort for each model; how a Pro or Max plan meters Fable, and what a "reset" is; whether `--max-budget-usd` and `CLAUDE_CODE_MAX_SUBAGENT_SPAWN_DEPTH` behave as their docs say on our runs; any guidance from Anthropic on emphasis words, examples, or step scripts against goals for Fable.
- **Ours:** PR #70 (M0) and the retro after it, PR #92 (the process round), #110 (M1), #139 (the check loops), #157 (2.1.7), #166 (the slow-test check), #168 (M2), #194 (the process study after M2), #209 (2.1.8), #215 (2.2), #225 (operations), #227 (M3), #240 (the process step after M3), #242 (2.2.1), #249 (2.3), #251 (the process step after 2.3), #254 (M4); issues #208 and #221 (the rounds' process notes).
