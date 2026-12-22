# Milestone M4p, the performance run: the gate's report

Issue #270, branch `build/m4p` at **7a91c1fc**, 2026-12-22, with M6 merged in; the engine's code is eef8724b's, for only
`ARCHITECTURE.md` and one instruction limit came after it. Gate 8's run is **51089847239** on eef8724b.
Written by the M4p gate session (R-129, BUILDER §13.3). The evidence table is in `tmp/m4p/gate-evidence.md`, the logs in
the worktree's `tmp/m4p/gate/`; the gate's review in `tmp/m4p/gate-review.md`, the groups' in `tmp/m4p/review-g*.md`; the
coordinator's picks in `tmp/m4p/auto-picks.md`.

**In one sentence:** a long run gives the same answers in a fifth to two thirds of the steps and a third to two
thirds of the memory; all 17 stage runs to 2059 now finish, where M4 saw none finish, but **none is within 10 s** (154 to
397 s of processor time each), and **the run's green line, each inside 4 GB, is missed by six of the 17**.

## What was promised, and what came

BUILD-ORDER § M4p asks for the 17 stage runs "each inside 4 GB, each run's time reported against 10 s", and for every
check green at M4 to stay green with its bytes unchanged. Four of its five builds are in; the fifth waits with the links.

| | Promised or expected | Came |
|---|---|---|
| The same answers | every byte | **yes,** but for three printed forms that move no number (below) |
| Each stage run inside 4 GB | all 17; the build plan expected `b5` to miss without build 5 | **11 of 17;** six are over, two of them by under 0.5 % |
| Time against 10 s | reported; no row promised | **none within 10 s** |
| One ask of `b1` to 2059 | 300 to 420 G, 22 to 31 s, 3 to 4 GB (the build plan) | 450.9 G, 28.3 s, 2.65 GB |
| One ask of `b5` to 2059 | 30 to 50 s, 4 to 6 GB (the build plan) | 869.8 G, 53.7 s, 5.57 GB |

**Two reasons in plain words why no run is near 10 s:**

1. **A run's asks don't share their work.** A stage run has seven asks, and each is worked out from nothing, so a run costs
   about as much as its asks one by one: `b1` takes 28 s for one and 176 s for seven. Sharing was tried and left out (the
   user's Answer 2): 21 of 1 772 texts then printed something else, for an older fault the spec has to settle first (#279).
2. **One balance to 2059 alone is already past 10 s,** 26 s at best (`b7`). What is left in it is below, under build 5. (The
   lightest asks aren't: `pit28` takes 9.6 s in `c7`.)

## The 17 stage runs

The seven changes' walks over the amendments household, 34 years of days (`tests/m4/load/stages.tsv`). The release binary,
two runs side by side, niced, 17:30 to 18:06 on 2026-12-22; each run whole, all exit 0. `explain_room` is left out of every
run, for no engine can answer it yet (#277, pick P24); seven asks remain, eight in `c4b`. 4 GB is 4 096 MiB, 4 295 MB here.

| Run | Instructions | Processor time | Against 10 s | Peak, two runs at once | Inside 4 GB | Peak, one ask with the Mac to itself |
|---|---|---|---|---|---|---|
| `b1` | 2 728 G | 182 s | 18× | 3 651 MB | yes | 2 654 MB |
| `c1` | 3 349 G | 225 s | 22× | 3 563 MB | yes | 2 919 MB |
| `b2` | 2 543 G | 168 s | 17× | 2 548 MB | yes |  |
| `c2` | 2 536 G | 167 s | 17× | 2 567 MB | yes |  |
| `b3` | 3 688 G | 244 s | 24× | 3 093 MB | yes |  |
| `c3` | 3 043 G | 202 s | 20× | 3 112 MB | yes |  |
| `b4a` | 4 818 G | 313 s | 31× | 4 530 MB | **no:** lists at past cuts | 4 299 MB (**over**) |
| `c4a` | 3 899 G | 253 s | 25× | 4 335 MB | **no:** lists at past cuts | 4 313 MB (**over**) |
| `b4b` | 4 984 G | 324 s | 32× | 4 646 MB | **no:** lists at past cuts | 4 409 MB (**over**) |
| `c4b` | 5 165 G | 332 s | 33× | 5 313 MB | **no:** lists at past cuts | 4 576 MB (**over**) |
| `b5` | 6 090 G | 397 s | 40× | 6 281 MB | **no:** lists at past cuts | 5 573 MB (**over**) |
| `b6a` | 2 951 G | 197 s | 20× | 2 880 MB | yes |  |
| `c6a` | 2 960 G | 198 s | 20× | 2 862 MB | yes |  |
| `b6b` | 4 386 G | 286 s | 29× | 4 121 MB | yes | 3 871 MB |
| `c6b` | 3 569 G | 233 s | 23× | 3 891 MB | yes |  |
| `b7` | 2 332 G | 154 s | 15× | 2 334 MB | yes |  |
| `c7` | 3 974 G | 258 s | 26× | 4 700 MB | **no:** two worlds held | 4 697 MB (**over**) |

- **M4 saw none of them finish:** ten stopped at 90 s, seven passed 8 GB after 38 to 70 s. M4's fit for `b1` was 125 s and
  10.5 GB; the study after it, 163 to 211 s and 10 to 21 GB, each for one ask.
- **The slowest and the largest is `b5`,** the household's latest cut (2029-05-01): with the Mac to itself 380.9 s of
  processor time and 384 s on the clock, 6 077.9 G. `b1` with the Mac to itself: 176.1 s and 177 s, 2 727.5 G.
- **Why five of the six are over 4 GB:** each asks from a cut in 2028 or 2029, and every past cut between the household's
  start and that day makes its own lists of movements to 2059, which are kept. That is build 5's work, held with #262.
- **Why `c7` is over:** it asks inside a scenario. The engine checks that a scenario changes nothing before its `from`, so it
  walks the base world too and holds both: 49.7 % of its time is that walk (`base_before`, `invariant.rs`; a profile). Its asks in the
  scenario take 818 G and 4 700 MB against 407 G and 2 331 MB for the same asks in `b7`; its one ask of the base takes what
  `b7`'s does. Neither the study nor the plan foresaw it, and build 5 isn't aimed at it.
- **One ask beside seven, in memory** (Answer 2 asks for both): **the same.** With the Mac to itself `b1` peaks at 2 654 MB for
  one ask and 2 651 MB for all seven, `b5` at 5 573 and 5 571 MB: an ask's memory is given back before the next.
- **Two runs side by side raise the peak,** by 0.7 to 1.0 GB in those two (`b1` 3 651 MB, `b5` 6 281 MB), for the same bytes
  and the same instructions within 0.2 %; `c4a` and `c7` hardly move. Why wasn't traced. **The six are over either way:** with
  the Mac to themselves, on one ask, `b4a` by 0.1 % and `c4a` by 0.4 %, `b4b` by 3 %, `c4b` by 7 %, `c7` by 9 %, `b5` by 30 %.

**Are the answers right?** Nothing stores the answers at this length, so the check is partial:

- **Compared, and equal:** `b1`'s first ask, `konto_balance`, against the engine before the run (09d57418): every byte, 4 041 lines
  with its 64 warnings. `b1` and `b5` print the same bytes at every run, in a pair or alone.
- **Not compared at 2059:** the other six asks of `b1` and the 16 other runs. The engine before the run took 159 s and
  9 GB for `b1`'s one ask and was stopped at 13 GB on `b5`'s, with nothing printed, so it wasn't run on the rest; refcore's
  walks passed 8 GB on far shorter texts at M3. **These are held by the shorter horizons only:** three of the households cut
  short (`b1` to 2026, 2030, 2032, 2034 and 2038, `b5` to 2034 and 2038, `c4` to 2030), one balance each, equal byte for
  byte before the run and now; and the comparisons below.
- **Seen in the outputs:** no engine fault. Each run prints one refusal, the same one: `net_worth` on 2059-12-31 reads a
  day after the reality's last (`RUN-KEY 2060-01-01`), which is the text's own.

## Before and after

The same text on the engine before the run (09d57418) and now, instructions and peak memory:

| Text | Before | Now | Instructions | Memory |
|---|---|---|---|---|
| `b1`, one ask, to 2030 | 61.3 G, 560 MB | 27.1 G, 303 MB | 2.3× fewer | 1.8× less |
| `b1`, one ask, to 2034 | 155.7 G, 1 166 MB | 53.6 G, 541 MB | 2.9× | 2.2× |
| `b1`, one ask, to 2038 | 307.2 G, 1 905 MB | 90.6 G, 817 MB | 3.4× | 2.3× |
| **`b1`, one ask, to 2059** | 2 342.7 G, 8 995 MB, 158.8 s | **450.9 G, 2 654 MB, 28.3 s** | **5.2×** | **3.4×** |
| `c4`, one ask, to 2030 | 122.6 G, 1 038 MB | 75.5 G, 657 MB | 1.6× | 1.6× |
| `b5`, one ask, to 2034 | 283.5 G, 2 326 MB | 145.9 G, 1 388 MB | 1.9× | 1.7× |
| `b5`, one ask, to 2038 | 500.6 G, 3 554 MB | 220.8 G, 2 005 MB | 2.3× | 1.8× |
| **`b5`, one ask, to 2059** | stopped at 3 069 G, 13 184 MB, 203 s, unfinished | **869.8 G, 5 573 MB, 53.7 s** | over 3.5× | over 2.4× |

The ask is a balance on 2026-10-31 in the shorter texts and `konto_balance` to 2059. The gain grows with the horizon, for the run took out work that grew with its square. The 12 short runs kept from before the
run (six cut-short households, six micro models) print the same bytes on the gate's binary, all 12.

**The price of a step** (the study's micro model, instructions; the run's own logs):

| Step | Before | Now | The run would stop at |
|---|---|---|---|
| a `where` test whose reads are kept | 79.5 k | 16.7 k | |
| two kept def reads (group G1) | 25.1 k | 7.8 k, and 5.4 k after G3 | 13 k |
| one input read (group G2) | 38.5 k | 6.4 k | 7 k |
| a projection read in a run to 2046 (group G4) | 17.3 M | 2.4 M | |

**The bytes are the same but for three printed forms, and no number moved by any:** a `held:` line that was lost under
`with known` is there again (#271); `explain` under it gains its `see [n]` lines (pick P13); a hole, or the text's own
refusal, prints where an `ENGINE-INVARIANT` did (pick P23). The comparisons: 4 160 texts and 193 315 lines on the engine
before the run; after M6's merge, on origin/master, 1 452 of M6's 1 453 texts (LH-10 takes over 40 s), 3 250 of M4's and
34 494 random asks; and the gate review's own (below). M4's vectors, cases and expected values: not one line changed.

## The P8 rows (gate 12)

`nice -n 10 engine/tools/perf row P8-1 P8-2 P8-14 P8-L2 P8-L10 F6-c7`, 18:18 to 18:19, the release binary of 7a91c1fc, no other
engine job on the Mac. `fingerprint: Mac14,9; macOS 26.6.2 25G83; rustc 1.99.1 (58cf8f9c3 2026-10-13); power: AC Power;
lowpowermode 0`. Load average 3.29 before and 3.76 after: a macOS daemon held one core all day and the user's own applications ran,
so the times are fair, not best; the instructions don't depend on it.

| Row | Budget | Now | At M6's gate | Instructions | State |
|---|---|---|---|---|---|
| **P8-L10** `c1_r2` | ≤ 10.00 s; ≤ 4 096 MB | **3.53 s**, 146.5 MB, 57.07 G | 5.35 s, 196.9 MB, 81.80 G | −30 % | met |
| **P8-2** R7 to 2056 | a report, beside 1.00 s and 1 024 MB | **1.81 s**, 173.7 MB, 30.10 G | 3.88 s, 209.8 MB, 57.53 G | −48 % | over in time, 1.8× |
| P8-14 `replay_september@b_r1` | ≤ 1.00 s; ≤ 512 MB | 366.2 ms, 66.3 MB, 5.546 G | 574.1 ms, 102.9 MB, 8.351 G | −34 % | met |
| P8-L2 `d11_full` | ≤ 10.00 s; ≤ 4 096 MB | 0.20 s, 32.0 MB, 2.751 G | 0.38 s, 36.4 MB, 4.716 G | −42 % | met |
| P8-1 a conversation turn | ≤ 2.00 s; ≤ 1 024 MB | 171.1 ms, 13.0 MB, 2.002 G | 333.5 ms, 14.3 MB, 4.602 G | −57 % | met |
| F6-c7 change 7's check | ≤ 1.00 s; ≤ 512 MB | 47.5 ms, 12.7 MB, 0.607 G | 84.2 ms, 13.6 MB, 1.190 G | −49 % | met |

- **P8-11 is M5a's:** it stops "not implemented" (exit 69), as it did before the run.
- **P8-2's budget** is still open: `perf-budgets.toml` says this run sets it and moves the row's blocking back to "tag". That
  is a rule file, so it waits for a rules step.
- **P8-L10's bytes** have no stored digest. `c1_r2` prints the same bytes (sha `518b3a95989f`) on the engine before the run,
  81.5 G and 206 MB there against 57.0 G and 154 MB now, side by side. M4's report has another digest (`9defd731bf0f`); it had
  changed before this run began, and the spec round tally 2.3.1 lies between.
- **The counts on Linux** (CI, green on 7a91c1fc, run 51100441946): `b1_list` 2.285 G (2.463 G on master), the projection bench
  1.355 G (2.467 G), its plain twin 1.310 G (2.425 G), `B2` 2.098 G (3.066 G before group G3) under its new limit of 2.517 G;
  P8-14 22 744 def misses (limit 30 400); `c1_r2` 180 970 (limit 226 609).

## Growth with the horizon

`engine/tools/perf growth`, 18:19, 10 runs after 2 warm-ups each. R7 (`engine/tests/m2/bank/`), one net worth asked:

| Horizon | Span | Days | Wall, median | Peak | Instructions |
|---|---|---|---|---|---|
| short: `r7/to2028.tally` | 2024-01-01 .. 2028-06-30 | 1 643 | 196.8 ms | 51.5 MB | 2.99 G |
| long: `r7/to2050.tally` | 2024-01-01 .. 2050-03-31 | 9 587 | 1.34 s | 138.2 MB | 22.73 G |

| Over a span 5.84 times as long | M4p | M6 | M4 |
|---|---|---|---|
| Instructions | **7.60×, exponent 1.15** | 10.58×, 1.34 | 10.5×, 1.33 |
| Time | 6.82×, 1.09 | 10.60×, 1.34 | |
| Memory | 2.68×, 0.56 | 2.87×, 0.60 | |

An exponent of 1 is a cost in step with the span. **On the stage runs the cost still bends upward:** `b1`'s one ask takes 90.6 G to
2038 and 450.9 G to 2059, 5.0 times the steps for 2.6 times the years, an exponent of about 1.7 (about 2.1 before the run),
for a `where` in the household's law is tested for every day against every month.

## What build 5 would still bring

**Measured,** one samply profile each of the ask `konto_balance` over the whole horizon to 2059 (the release binary; `b5` 55 772
samples, `b1` 30 763, `c7` 56 299), by the study's own patterns:

| Where the time goes | `b5` | `b1` | `c7` |
|---|---|---|---|
| **lists of movements made at past cuts** (F5's tree, `flows`, links) | **64.5 %** | **36.4 %** | 29.8 % |
| `where` tests outside those lists | 26.1 % | 49.3 % | 55.2 % |
| a projection's own walk | 3.4 % | 6.0 % | 6.5 % |
| the main walk's lists at the ask's own cut | 2.0 % | 2.0 % | 2.0 % |
| the rest | 4.0 % | 6.3 % | 6.5 % |

Pick P20 had 73 to 80 % for `b5` and `c4` from early samples at 2038; over the whole of `b5` it is less, for the `where` tests grow
faster. The study had about 30 % for `b5` and 10 % for `b1` at 2059, on the engine before the run: the lists are now a larger
part of a smaller whole.

**Judged, not measured:** the study put what build 5 leaves of the lists at 20 to 80 G. They are about 560 G of `b5`'s 870 G and
164 G of `b1`'s 451 G, so one ask would come to about 330 to 390 G for `b5` and 310 to 370 G for `b1`: **about 20 to 24 s each,
instead of 54 s and 28 s.** `b5`'s seven asks would take about 2.5 minutes instead of 6.3. So build 5 alone doesn't bring 10 s
either; the `where` tests are what is left then. It is also the only build named that takes `b5`'s memory down, for the lists are
what is kept; by how much isn't measured. `c7`'s second world stays. No link was touched (#262).

**For whoever takes the design up:** the study left cut classes (one structure for a run of past cuts) out because most of the
work was at one cut, the ask's own. For `b5` that no longer holds: 64.5 % of its time is now at past cuts. Whether classes
would help it wasn't looked at.

## The builds

| Build | State |
|---|---|
| 1. Ids (G1, `eval/ids.rs`): the memo finds a cell by three numbers, not by its text | built |
| 2. An input's read kept (G2, fence F3 in F2's module) | built |
| 3. Names as slots (G3): a loop has one scope, a name is looked up once | **built in part:** a name is still its text; the rest would save at most 12 % of a micro test, 1.5 to 3.7 % of `b1` at 2030 (pick P18) |
| 4. A projection's walk over its window (G4, `walk/window.rs`): one plan a cut, a walk takes its days | built |
| 5. Narrow reads (F7) at every past cut | **held with the links** (#262): it rests on whose reads a link's are |
| Beside the plan: a long register copied in runs (G5, pick P19) | built |
| Beside the plan: a run's asks sharing one engine (ask 1, Answer 2) | **tried, not built** (#279) |

**T's rows** (`MILESTONE-M4.md` § M4p): 162 of refcore's vectors and 7 of the text's answers, 143 gating and 26 held, in
`m4_fixes` and under F7's two forms in `m4_narrow`. Each is a text that prints a stale value if something kept is read past
what it was kept for, or one that catches a survivor of gate 8.

**Held rows this run adds, 26:** #273 18 (what the text doesn't settle, or refcore's fault), #262 2 (a row standing in for
a movement whose day is refused), #277 2 (`explain` of a def over a projection isn't built), #279 2 (an earlier read of a
line changes a later value, on both engines), #284 2 (a doubt that a statement closed comes back in a later projection).
Not storable: #276, a text that overflows the engine's stack.

## Gate 8, mutation (the kernel as it stands)

- **The floor is 87.9 %** (R-88: no more than 2 points under tally 2.3's 89.9 %). M6's was 88.3 %.
- **Run 51089847239** on eef8724b, the code that merges: **88.0 %,** caught 3 279 /
  (3 279 + missed 630 + timed out 2 − equivalent 183), unviable 922: 0.1 points over the floor, 0.3 under M6, so no
  second run. Its job is red all the same: it compares with the final 90 %, and 78 survivors have no row in
  `MUTANTS-SURVIVORS.md`: they are older than the run, in files it didn't change (#281).
- **This run's own survivors,** 48 new names and 2 of M6's in `walk/modelled.rs`, are sorted. T's new rows catch 13 of them. The
  other 37 have a row: 12 equivalent, 11 held for #273 and 1 for #284, 2 of `zero_leg`'s that T's vectors cover though the
  gate's map misses the function, and 11 open. `walk/window.rs`, the run's new kernel file, had 117 of its 169 viable mutants caught (69 %)
  in that run. 40 rows for code that is gone, or now caught, are out. No whole run came after these rows, so the score doesn't
  count them.

## The advisory fuzz (gate 9's PR part; the skill's §8 step 3)

Three 30-minute runs of `load`, niced, under ASan (`quarantine_size_mb=64`), each from a fresh corpus of the 642 seeds and
the regressions, with its own seed, on eef8724b's code:

| Seed | Runs | exec/s | Peak RSS | Crashes, hangs |
|---|---|---|---|---|
| 1 | 2 144 266 | 1 190 | 872 MB | none |
| 2 | 1 758 423 | 976 | 1 082 MB | none |
| 3 | 2 221 560 | 1 233 | 1 014 MB | none |

**They say little about what this run changed.** `load` reads a text and refuses or accepts it; it runs no ask, and no
fuzz target does. It reaches the changed scopes, keys and expressions through the days and keys load works out from
literals, never a kept read, a register's merge or a plan's window. `parse` and `format` reach the parser and the printer
and `real` the exact maths, which the run didn't touch. What covers the evaluator and the walk is the comparison of random
texts, old engine against new (above and below). A fuzz target that runs asks is for the follow-up list.

## The reviews

Each group's diff had a fresh `engine-reviewer` review beside the next group's builder, then a review of its fix. Sizes are
of `engine/crates/`, tests and docs included.

| Group | Built | Blocking | Its fix |
|---|---|---|---|
| G1 `ids` | +1 101 −590 | 1: B1, a key's number read in another engine, a wrong number | +359 −145, reviewed: 0 |
| G2 `reads` | +504 −96 | 1: F1, a kept read answers for another key of the same number, a wrong number | +157 −25, reviewed: 0 |
| G3 `slots` | +441 −378 | 0 | |
| G4 `window` | +1 675 −892 | 0; its trim (+140 −155) 1: F1, register lines lost where a row stands in for a movement with a refused day | +76 −12, reviewed: 0 |
| G5 `registers` | +106 −47 | 0 | |
| the merge of M6 | | no review of its own; its builder's comparisons, then the gate's | |

**The gate's review** (the whole diff, `origin/master...eef8724b`): **approve, 0 blocking,** 4 others. It compared old and
new over about 1 200 crossed texts (21 600 asks), 972 mutated or generated ones, the household to 2027 (204 asks) and its
second reader's 559: one text differed, of the third form above. It planted eight faults: six moved a byte, three of them
through one hand-written text alone, so random texts say little about those three kinds; two never did (`stated` in
`eval/aggregate.rs`, `lists_stand` in `walk/window.rs`, which a unit test covers).

**D2's count:** none; no blocking finding sat in code a group's review and its fix review had passed.

**Signal B** (D21), the 3 by label: `keys` 2 (67 %), `links` 1 (33 %). None has three findings, so none counts. Non-blocking:
21 (`other` 13, `keys` 4, `messages` 2, `windows` 2). **Signal A didn't fire.**

## What M4p added and removed (R-129)

- **Modules:** 2 new library files, none deleted: `eval/ids.rs` (the numbers the memo finds a cell by) and the kernel's
  `walk/window.rs` (a cut's plan and a walk's window of it); one new crate test file, `bind_cases.rs`. The library has 186
  source files and 127 114 lines, inline tests and docs included (184 and 125 206 at M6's gate). `engine/ARCHITECTURE.md` has "The ideas
  M4p added".
- **Removed, each with nothing left beside it:** the memo's five text orders; the evaluator's two copies of the scope a
  tuple, and the lookups that found a name's item again; F6's comparison of two walks' acts, day by day (it compares one
  plan now); the plan pass's sorting and notes made anew for each projection.
- **Size against the plan:** `engine/crates/` +4 270 −1 864 over 40 files, 6.1 k changed lines against 3.7 to 5.4 k. The
  excess is G4 (2.6 k against 0.5 to 0.8 k) and G5, which no plan held.
- **Fences:** **F3** opened (R-130), inside F2's module: a kept input's read, its twin `Memo::Exact`, which keeps none, its suites
  `memo_cases` and `walk_oracle`. F6's test is now whether both walks hold one plan of the cut (`m2_forks`, `fork_oracle`). F5
  and F7 are as at M4: neither file is in the run's diff. One new bench, `B2`.
- **Exceptions:** **+0**; the count stays 6. Report-only hits 8, as at M4 and M6.
- **Size, nesting, clones** (`tools/advisory` at 7a91c1fc): no function is over the complexity limit; 18 functions are over 100
  lines (20 at M6), the longest `load/exact.rs:577` (145), `book/reading.rs:268` (140) and `walk/move_flows.rs:162` (137), none
  in a file the run added; 11 files are over 1 000 code lines (R-127; 12 at M6), of which the run changed one,
  `eval/expr.rs` (1 225); no kernel function lacks its spec citation (R-75).

## "Not built": what M4p leaves, by owner

| Owner | What is left |
|---|---|
| **The links' decision** (#262) | build 5, F7 at every past cut, and F5's tree at a projection's cut |
| **The next spec round** | #273's open questions; #279, a wrong number older than the run, on both engines; #280 |
| **Before a run's asks can share their work** | #279 and #273's two keys in one cell: 21 of 1 772 texts print something else when they share (`tmp/m4p/share/RESULT.md`) |
| **The milestone that owns `I:X:explain_room`** | `explain` of a def over a projection (#277); all 17 stage runs ask it |
| **M5a** | an input's rows gone through for each key (a `sum` over n rows costs n², pick P21) |

## Open issues M4p leaves

- **The six stage runs over 4 GB** hold nothing back: the run's brief takes a run over it when it is named with its reason (pick
  P30). Five wait for build 5 (#262), `c7` for a build of its own (#285).
- **For the links' design** (#262): build 5, and the two rows this run adds to those held there.
- **For the next spec round:** #273 (the text's open questions), #279 (an earlier read of a line can change a later value, on both
  engines; until it is settled a run's asks can't share work), #280 (a table keyed by money reads the wrong row), #284 (a doubt
  that a statement closed comes back), #286 (a decision after the run's end gets no `left out:` line).
- **To build:** #277 (`explain` of a def over a projection), #276 (a payment that reads its own balance overflows the stack,
  also without `partial`), #283 (a pin's sum can't see the ask's `for` variable).
- **To test:** #281; this run's 11 open survivors, in `MUTANTS-SURVIVORS.md`; the rest in #285.
- **For the user:** P8-2's budget (#285): the row stays a report at 1.00 s, since a higher limit is the user's to set (pick P29).
- **Small:** #285, which lists them.

## The run's time and cost

As `engine/tools/timeline tmp/m4p/ids.txt` printed them after the last builder's turn; the coordinator's closing is missing.
`timeline: 18 sessions (0 with no transcript) from tmp/m4p/ids.txt; 12-22 01:48 to 12-22 19:54, 18.1 h, local time`

**The builders' turns, by kind**

| Turn | Turns | Wall, h | In checks, h | Cost, % |
| --- | --- | --- | --- | --- |
| plan | 3 | 0.2 | 0.0 (0%) | 0.38 |
| build | 13 | 4.0 | 0.8 (21%) | 2.25 |
| fix | 5 | 1.2 | 0.5 (38%) | 0.43 |
| last fix | 1 | 0.7 | 0.1 (10%) | 0.12 |
| gate | 4 | 0.6 | 0.1 (17%) | 0.43 |
| other | 5 | 1.7 | 0.0 (2%) | 0.71 |
| all | 31 | 8.4 | 1.5 (18%) | 4.31 |

**The checks inside builder turns**

| Check | Runs | Median, s | Red runs | Red, min |
| --- | --- | --- | --- | --- |
| `check quick` | 38 | 41 | 24 | 15 |
| `check commit` | 12 | 268 | 2 | 4 |

**The build worktree's gaps over 10 minutes** (no builder turn running)

| From | To | Min | Other jobs' turns in it, min |
| --- | --- | --- | --- |
| 12-22 07:51 | 08:07 | 16 | tests 15, group-review 14, unknown 3 |
| 12-22 08:47 | 09:48 | 61 | fix-review 38, unknown 24, tests 5 |
| 12-22 11:00 | 15:29 | 269 | unknown 14, rules-step 10, tests 9 |
| 12-22 16:01 | 18:11 | 131 | gate 53, gate-review 25, unknown 14, rules-step 11 |
| 12-22 18:25 | 19:05 | 40 | tests 36, gate 10, unknown 3 |
| 12-22 19:21 | 19:48 | 27 | tests 26, unknown 1 |

6 gaps, 545 min; 325 min of them with no session but the coordinator's running (a gate-8 run, CI, the user); after the last builder turn, 0 min to the run's last entry

**The cost by job**

| Job | Sessions | Cost, % | Share |
| --- | --- | --- | --- |
| builder: build | 4 | 2.25 | 21.1% |
| tests | 1 | 1.63 | 15.2% |
| unknown | 1 | 1.39 | 13.0% |
| group-review | 5 | 1.34 | 12.5% |
| builder: other | 1 | 0.71 | 6.6% |
| gate | 1 | 0.66 | 6.1% |
| gate-review | 1 | 0.57 | 5.4% |
| fix-review | 2 | 0.57 | 5.3% |
| builder: gate | 1 | 0.43 | 4.0% |
| builder: fix | 3 | 0.43 | 4.0% |
| builder: plan | 1 | 0.38 | 3.5% |
| rules-step | 2 | 0.23 | 2.1% |
| builder: last fix | 1 | 0.12 | 1.1% |
| all | 18 | 10.70 | 100 % |
