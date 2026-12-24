# The engine's properties

DONE gate 6 holds the engine to laws, not to stored answers: things that must be true of every run. This page is the **kernel's part**, the laws milestone S must turn green (BUILD-ORDER § S, "the kernel's properties"), written by T1 (issue #5, 2026-10-31). The later parts land with the milestones that build their constructs (BUILD-ORDER § What T still writes): the parser's and the format's at M0 (`format(parse(x)) = x`, `format` idempotent), M1's and M2's (E §9.2–§9.6), and the worker sweep, 1 against 6 workers and reversed completion at M7 (D3-6).

**Restricted to S's forms**, household X's base: accounts and signed outside places, openings, transfers with stated amounts and days, a decision with declared reads, the written projection `bal(x, d) from t`, versions with their `known` dates, `as known` asks. No parts, fills, members, scenarios or random facts.

## How it runs

1. **The generator** `properties/gen.py` (standard library, seeded) writes `properties/kernel.corpus`: 24 small random realities per law, each in the variants its law compares. Every figure is a stated input (Tally explicit). `gen.py --check` (in `run.py --self-test`) fails when the file isn't what the seeds give.
2. **The proof on the oracle:** `properties/laws.py` runs every record on the frozen refcore through `run.py`'s own `run_one` (90 s budget, the watchdog) and checks each law on refcore's outputs. It writes them to `properties/kernel.refcore`. **Result, 2026-10-31: all 144 cases hold on refcore, 24 per law, and every control shows its law can fail.**
3. **The same laws in Rust:** `runner/src/laws.rs`. The runner's own tests (`every_law_holds_on_refcore`, `each_law_fails_on_a_planted_fault`) hold the Rust laws to refcore's outputs and to planted faults. They need no engine, so they run in `check full` now and stay green.
4. **On the engine:** `runner/milestone/s_properties.rs` runs every record through `tally_cli::run` in process (`INTERFACE.md` §4) and holds it to its law. It is red on the stub (7 of 7 fail, exit 69), so it is a test target with `test = false` until milestones are gated (`MILESTONE-S.md` § Keeping master green). Run it with `cargo nextest run -p tally-runner --test s_properties`.

No expected value is worked out by hand. Each law is a relation between runs, and refcore shows the relation holds on every generated reality. A control twin per case shows it isn't vacuous.

**No proptest:** proptest isn't on cargo-deny's allow-list, and adding it changes `engine/Cargo.lock`, which isn't T's. The generator is seeded and its corpus is checked in, so a run is the same everywhere; what proptest would add is shrinking, which a failure's small reality (one to six moves) mostly makes unneeded.

## The laws

| Test (`s_properties`) | Law | Source | Generator (`gen.py`) | Control |
|---|---|---|---|---|
| `s_determinism_files_and_sections_in_any_order` | the reality as one file and as the same sections spread over 2–3 files, in shuffled order, print the same bytes | L §9 (l.1784): "the order of files, and of sections in a file, changes nothing"; R-47; DONE gate 6 | `determinism`: 1–4 accounts, 1–2 outside places, 1–6 moves, half with a decision | — (equality) |
| `s_determinism_across_runs` | every record run twice prints the same bytes, and is answered (exit 0, as on refcore) | DONE gate 6 "across runs"; E §9 (l.432) | the whole corpus | an unanswered run fails |
| `s_money_conserved` | the flows of every place over the run, outside places included, sum to zero, and some aren't zero | E §9.1 | `conservation` | planted: one flow changed |
| `s_no_foresight_past_the_cut` | an ask `as known D` prints the same with and without a version known after D that replaces a move's amount | L §4.5 (l.699, the ask's cut K); DONE gate 6 "a cut never reads a version known after it" | `foresight-known` | the same ask at `on` sees the version and differs |
| `s_no_foresight_in_a_decision` | a movement into the decision's place dated after the decision's day changes nothing the decision moved | D-5; L §5.14.1 (l.1396), l.1439 "decisions are never re-measured"; DONE gate 6 | `foresight-decision`: a sweep `max(0, bal(x) - floor)` with `reads x` | the same movement dated before the decision changes it |
| `s_no_foresight_through_the_written_projection` | a decision reads `min(bal(x, d) from t for d in t .. reach)`; a movement out of x dated after the reach changes nothing it moved | L §5.14.1; D-6; DONE gate 6 "any row after the written projection's reach" | `foresight-projection` | the same movement the day after the decision, inside the reach, changes it |
| `s_a_hole_never_becomes_zero` | with one move's amount row left out, every value that read it prints a hole with the input's question, never a number; `x * 0`, `x - x` and `x + 0` stay holes | L §8.1: never 0, never a default; it stops propagating only where the outcome is decided without it | `hole` | with the row, every value is a number |

**What the kernel's list leaves for later, and why:**
- **1 against 6 workers:** the thread module is M7's (D3-6).
- **Changing a random fact's value, a decision's later result:** random facts are M7's. A decision's later result is covered here only through the movement it books.
- **A version known after a decision's day changing what it read** (l.1439): needs a back-pay hole in X's forms. `foresight-known` covers the cut, but not this case. The first cut, if the budget needs one, is more generators beyond X's base; this one is a candidate for M1's list.

## Files

| File | What |
|---|---|
| `properties/gen.py` | the generator, seeded (`SEED = 20261031`, 24 cases per law) |
| `properties/kernel.corpus` | its output: 312 records, netstrings (law, case, variant, args, file table) |
| `properties/laws.py` | the laws on refcore; writes `properties/kernel.refcore` |
| `properties/kernel.refcore` | refcore's output and exit code per record |
| `runner/src/{corpus,output,laws,engine}.rs` | the runner's library: reading, the laws, the in-process call |
| `runner/milestone/s_properties.rs` | S's tests on the engine |
| `properties/gen_m0.py`, `properties/m0.corpus` | M0's generator (`SEED = 20261104`) and its 285 records |
| `properties/laws_m0.py`, `properties/m0.refcore` | M0's laws on refcore, and its 570 runs (the probe and the reprint of each record) |
| `runner/src/laws_m0.rs`, `runner/milestone/m0_properties.rs` | M0's laws in Rust, and M0's tests on the engine |
| `properties/gen_m1.py`, `properties/m1.corpus` | M1's generator (`SEED = 20261109`) and its 648 records |
| `properties/laws_m1.py`, `properties/m1.refcore` | M1's laws on refcore, and its 648 runs |
| `runner/src/laws_m1.rs`, `runner/milestone/m1_properties.rs` | M1's laws in Rust, and M1's tests on the engine |
| `properties/gen_m2.py`, `properties/m2.corpus` | M2's generator (`SEED = 20261115`) and its 168 records |
| `properties/laws_m2.py`, `properties/m2.refcore` | M2's laws on refcore, and its 168 runs |
| `runner/src/laws_m2.rs`, `runner/milestone/m2_properties.rs` | M2's laws in Rust, and M2's tests on the engine |
| `properties/gen_m7.py`, `properties/m7.corpus` | M7's generator (`SEED = 20261223`) and its 63 records, each a tree of `m7/tree.py` |
| `properties/laws_m7.py`, `properties/m7.refcore` | M7's law `courses` on refcore, and its 63 runs |
| `properties/chance_m7.py`, `m7_chance.corpus`, `m7_chance.refcore` | M7's four laws on a path (`draws`, `estimate`, `common`, `foresight`): the generator, the second methods, 237 records and refcore's runs |
| `m7/courses.py`, `m7/tree.py` | the second method: courses enumerated in exact fractions, and what a tree means on one of them |

## § M0: the parser's and the format's laws

Milestone M0's part (BUILD-ORDER § M0, "the parser's and the formatter's properties"; `MILESTONE-M0.md` row 7), written by T for issue #56, 2026-11-04. It runs as the kernel's part does: a seeded generator, the proof on refcore, the same laws in Rust held to refcore's runs by the runner's own tests, and a milestone target on the engine.

1. **The generator** `properties/gen_m0.py` (`SEED = 20261104`) writes `properties/m0.corpus` in `kernel.corpus`'s form. Its sources are real texts, not new ones: `checks.tsv`'s one-file sets (unit probes) that load clean on refcore (their `m0/load.refcore` probe prints the REQ-ASK line alone), at most 70 lines, no joint model (a one-file record lacks its members). Left out: any text with `schedule(`, `fulfils:` or `settles`, whose probe bytes hang on issue #72 (refcore makes those load checks only where an ask reaches the item): `U:law/LAW-04`, `U:law/LAW-10`, `U:rule/RULE-07`, `U:time/TIME-02`. No record asks a scenario's ask, so none hangs on #73. `gen_m0.py --check` fails when the file isn't what the seeds give.
2. **Each record runs three ways:** the load probe, `run <files> --ask zz_m0_probe` (`INTERFACE.md` § The load probe); `reprint <files>`; and, when that exits 0, `reprint` of the canonical sections it printed, each under the path it printed (`again`).
3. **The proof on the oracle:** `properties/laws_m0.py` runs every record on refcore 2.1.3 through `run.py`'s `run_one` and checks each law, writing the runs to `properties/m0.refcore` (four netstrings per run: case, `<variant>:probe|reprint|again`, exit code, output). `laws_m0.py --check` (`run.py --self-test` 8i) re-runs it from the cache and fails when a byte or a law differs. **Result, 2026-11-04: all 150 cases hold on refcore** (spelling 16, order 10, total 119, depth 5; each canonical text reprints as itself), from 285 records and 570 stored runs. Of total's 119 probes, 18 still load and 101 are refused: `LOAD-PARSE` 88, `-HEADER` 3, `-NAME` 3, `-DUP` 2, `-GOVERNS` 2, `-OVERLAP` 2, `-KNOWN` 1. Depth's limits fall where L §2.3 puts them: d = 8 loads, 9 is `LOAD-DEPTH expression nested deeper than 8`; `as if` 4 loads, 5 is `LOAD-ASIF as if deeper than 4`.
4. **The same laws in Rust:** `runner/src/laws_m0.rs`; its own tests (`every_m0_law_holds_on_refcore`, `each_m0_law_fails_on_a_planted_fault`, `a_mutant_agrees_by_its_code`) run in `check full` now.
5. **On the engine:** `runner/milestone/m0_properties.rs` (5 tests, `test = false` until M0 is tagged; all 5 red on S's engine, 2026-11-04: `not implemented`) runs every record in process, holds each case to its law and each run to refcore's: byte for byte, but a mutant's refusal, which agrees by its exit and code. Which check meets a broken text first is the spec's (E §3.1's passes, E §11); the words of a refusal on a random break are rows 1, 2 and 5's to pin (`m0_load`, `m0_codes`), not this law's.

| Test (`m0_properties`) | Law | Source | Generator (`gen_m0.py`) | Control |
|---|---|---|---|---|
| `m0_format_equal_models_print_identically` | a text and its rewrites that the grammar allows and L §2.4 makes equal reprint the same bytes and load clean | L §2.4 (l.329): "equal models print identically" (N-1902); L §2 (l.31) | `spelling`: 16 texts × the rewrites that change them: sections shuffled (header first), two blank lines between sections, a version's one-line items shuffled, a def's rules shuffled, `beats` lists reversed, a one-line def written long with `rule base` | one row's figure changed reprints otherwise |
| `m0_load_file_order_changes_nothing` | a text split over a model file and a `part`, in either order, loads as the whole text, and both orders reprint the same | L §9: "the order of files … changes nothing"; E §3.1 step 1 (files in path order) | `order`: 10 texts of 4 sections or more, split at a random section | a figure changed in the part reprints otherwise |
| `m0_parser_total` | a text broken by one operator gives exit 1 and one `LOAD-*` refusal line (after any warnings; the probe's REQ-ASK line if it still loads), or a reprint's sections and `sha256` line; a refused reprint (the parse, step 1) is the probe's refusal | L §8 "a load refusal stops the model before anything runs"; E §3.1; E §11 | `total`: 10 texts × 12 operators: a line deleted, duplicated, swapped with the next; a token deleted, duplicated, made the keyword `rule`; a tab; an indent off by one; the text cut short; a byte that isn't UTF-8; a bracket left open; CRLF line ends | planted: a panic's exit 101 |
| `m0_depth_stops_at_8` | an expression nested d deep loads for d ≤ 8 and is refused `LOAD-DEPTH` past it; `as if` nested d deep, `LOAD-ASIF` past 4; a chain of operators at one level never adds depth | L §2.3 (l.325) | `depth`: an invented model of three inputs; parentheses, `max(…, b)` calls and `if c then … else b`, d = 1–12; `(… as if {a = b})`, d = 1–6; chains of 2–60 terms | the variants past the limit |
| `m0_format_idempotent` | every canonical text reprints as itself | L §2 (l.31) "one canonical form"; BUILD-ORDER § M0 "`format` idempotent" | every record whose reprint exits 0; one refcore reprints, the engine must too (no vacuous pass) | planted: a changed byte |

**Not here, and why:** `format(parse(x)) = x` on every text set is row 4's (`m0_format`, the round trip of 337 texts); this part adds the texts that aren't canonical. The fuzz targets `parse`, `format` and `load` are row 8's.

## § M1: the walk's laws, the scenario's, the asks' and #98's

Milestone M1's part (BUILD-ORDER § M1, "the properties"; DONE gate 6; `MILESTONE-M1.md` row 4), written by T for issue #108, chunk C6, 2026-11-09 (the coordinator's pick P10 for #98's law, P43 and P45 for E §9 item 3's listed movements). It runs as the kernel's part does: a seeded generator, the proof on refcore, the same laws in Rust held to refcore's runs by the runner's own tests, and a milestone target on the engine.

1. **The generator** `properties/gen_m1.py` (`SEED = 20261109`, 24 cases per law) writes `properties/m1.corpus` in `kernel.corpus`'s form: 648 records, 312 cases. Its realities hold M1's forms on top of the kernel's base: a plan over a month index (`move plan[m in month]`, `at start_of(m)`), a prorata split over a list booked by a keyed move, a fee def with a rule `when` and a band, a decision with declared reads and its keyed twin (`move ksweep[m in month]`), a place with a lifespan, a scenario `from D`, and asks of every kind. Every figure is a stated row; a band's rows stay in order (`LOAD-BAND`). `gen_m1.py --check` fails when the file isn't what the seeds give.
2. **The proof on the oracle:** `properties/laws_m1.py` runs every record on refcore 2.1.6 through `run.py`'s `run_one` and checks each law, writing the runs to `properties/m1.refcore`; `--check` (`run.py --self-test` 8l) re-runs it from the cache. **Result, 2026-11-09: all 312 cases hold on refcore but 11, each inside a filed issue and held in `held.tsv` (target `m1_properties`):** `scenario-before` 6 for #121 (a movement before `from` read at a law date after it: refcore refuses `ENGINE-INVARIANT`, or books it and lists nothing, where E §9 item 3 lists it, P43, P45), `steps` 5 for #98 (a year index `by n` moved by a duration: refcore moves it one year a step). Every control shows its law can fail.
3. **The same laws in Rust:** `runner/src/laws_m1.rs`; its own tests (`every_m1_law_holds_on_refcore`, which also fails a held case that holds; `each_m1_law_fails_on_a_planted_fault`) run in `check full` now.
4. **On the engine:** `runner/milestone/m1_properties.rs` (14 tests, `test = false` until M1's marker, pick P4) runs every record in process and holds each case to its law, the held ones too (the engine follows the spec). **2026-11-09, the engine at `b304591`: 8 of 14 green**, #98's law among them (24 of 24, the 5 that refcore breaks included). Red: the four laws over `low` and `explain`, which stop "not implemented" (exit 69; G8 builds `low`, G11 `explain`), `m1_determinism_across_runs` for the same 168 records only (every pair of runs is byte-equal), and `scenario-before-19`: a decision before `from` turns E §9 item 3's check off, so a movement before `from` that reads the scenario's row is booked with its amount and listed nowhere (G6; its BUILD-LOG entry names the gap: "a decision before `from` still passes the whole check").

| Test (`m1_properties`) | Law | Source | Generator (`gen_m1.py`) | Control |
|---|---|---|---|---|
| `m1_determinism_files_and_sections_in_any_order` | the reality as one file and as its sections over 2–3 files in shuffled order (the scenario's file beside them) print the same bytes | L §9; R-47 | `determinism`: every M1 form, the decisions at random | — (equality) |
| `m1_determinism_across_runs` | every record run twice prints the same bytes, and the engine answers every record refcore answers | DONE gate 6; E §9 (P8-9's one worker; 6 workers are M7's) | the whole corpus | an unanswered run fails |
| `m1_money_conserved` | every place's flows over the run, outside places included, sum to 0 | E §9.1 | `conservation`: plans over keys, prorata splits, decisions | planted: one flow changed |
| `m1_net_worth_moves_only_at_the_boundary` | an inside transfer changes the worth of the places that aren't outside on no day; a movement across the boundary changes it by one amount from its day on | E §9.2 (the boundary term; revaluation needs `value`, G8, and anchors readings, both left out) | `networth`: the decisions move money between accounts only; the base holds the extra move at 0 | planted: an inside worth changed |
| `m1_a_scenario_changes_nothing_before_its_from_it_doesnt_list` | every balance and flow before D prints as the base's, unless the case plants a movement before D read at a law date after it, which is listed (`before from: mv_l on <day> reads amt_mv_l`, P43); after D the scenario changes something | E §9.3; L §6.4 | `scenario-before`: a scenario `from D` replacing a plan's amount and a later one-off's; every fourth case plants `mv_l` | after D (in the law); planted: a value before D changed |
| `m1_asks_move_no_money` | the projection asks (P6: every place's balance on three pinned days and its flows per month) print the same alone and beside an `as if`, a `with`, a `solve` and a `diff` against a scenario | E §9.4 | `asks-no-money` | a planted move (not an ask) changes them |
| `m1_asks_move_no_money_beside_explain` | the same beside `explain` | E §9.4; L §5.18 | `asks-no-money-explain` | planted: a projection value changed |
| `m1_things_hold_nothing_outside_their_lifespans` | a place living A..B, filled inside and emptied before B, holds 0 before A and after B; a leg before A or after B is refused (`RUN-LIFESPAN`) wherever its balance is read | E §9.6; L §5.7 | `lifespans`: `inside`, `early`, `late` | the money is there inside the lifespan |
| `m1_no_foresight_in_a_keyed_decision` | a movement into a keyed decision's place dated after instance j changes no instance up to j | D-5; L §5.14.1 | `foresight-keyed` | the same movement before instance j changes it |
| `m1_no_foresight_through_low` | a decision reading `min(bal(x, d) from t for d in t .. reach step 1 day)` (`low(x, t .. reach) from t` until tally 2.2, S-9): a movement after the reach changes nothing it moved | D-6; L §5.14.1 | `foresight-low` | the same movement inside the reach changes it |
| `m1_a_hole_never_becomes_zero` | one row left out (a fee's base, a split's amount, a plan's amount): every value that changed is a hole, through rules with `when`, a band, prorata, round, `sum`, `max`, `if` and comparisons; `x * 0`, `x - x`, `x + 0` stay holes | L §8.1 | `hole` | with the row, every value is a number |
| `m1_a_hole_never_becomes_zero_through_explain` | the explained balance prints the hole | L §8.1, §5.18 | `hole-explain` | with the row, a number |
| `m1_a_key_moved_by_whole_steps_lands_on_a_key` | #98's class, below | L §4.1, §4.2, §5.6, l.623, l.2110 | `steps` | the oracle, by datetime |
| `m1_low_is_the_minimum_of_the_daily_balances` | `min(bal(x, d) from t for d in a .. b step 1 day)`, the form an engine may recognise, prints what the same `min` with `where d >= a`, a `where` every day meets, prints (S-9: `low` cut in tally 2.2; the name kept) | L §5.14.1's table; F5's correctness side | `low-min` | planted: the recognised form a cent off |

**#98's law, checked without trusting refcore.** Each `steps` case declares one index of a kind in turn (`year`, `month`, `day`, an anchored `year … from MM-DD`, an anchored `month … from DD`, `int`), with a random start, 4–9 keys and a step `by n` (years 1, 2, 3, 5; months 1, 2, 3, 6, 12; days 1, 2, 7, 14; anchored 1–3; ints 1, 2, 3, 5), a key k and a move m from −3 to 3. Its defs, keyed by the index, are read at k: (a) `v[q + mm]` (a def keyed by the index, read at the moved key) is pos(k) + m inside the index and `RUN-KEY` outside it; (b) `pos(q + mm)` the same; (c) the duration form `v[q + mn * 1 <period>]`, mn = m·n, agrees with (a); (d) a duration that isn't a whole number of steps, `start_of(q + mx * 1 <period>)` with mx = m·n + 1, is `RUN-DOMAIN`; (e) `start_of(q + mm)` and its duration twin are the key at position pos(k) + m of the grid start + i·n periods, anchored by `from`, past the index's ends too (`start_of` takes a value, not a key, l.623). On an integer index a key in a value position is an int, so a whole step is `q + mn`, and `q + mx` is `RUN-KEY`. The generator computes what each must print with Python's `datetime` from the declaration alone and writes it into the model's note (`steps oracle: …`); the law reads the note, never refcore. `pos` is 1-based.

**Not here, and why (M1):** a scenario's movement listed through `lifespan(k)` or a binding over a span reaching D (E §9 item 3's other two kinds; P45 leaves `lifespan(k)` "not implemented" in M1); a decision's projection over a scenario row; revaluation and anchor gaps in E §9.2; `next(K, d)` against its `first` form; 1 against 6 workers (M7).

## § M2: masking at K, the replay's split, the fixed past

Milestone M2's part (BUILD-ORDER § M2, "the properties"; DONE gate 6; `MILESTONE-M2.md` row 5), written by T for issue #167, chunk C7, 2026-11-15 (T's plan §2.4). It runs as M1's part does.

1. **The generator** `properties/gen_m2.py` (`SEED = 20261115`, 24 cases per law) writes `properties/m2.corpus`: 168 records, 72 cases. A reality is a household month by month in M2's forms: `konto` covered by monthly statements (`covers konto`, `pad konto from unexplained`, each row linked by `fulfils:` to the instance it realises, an unlinked row in about a third of the months, `stated[konto]` at each month's end), a savings account, pay from a flat tax law over the month's payslip where one is known and the contract's gross otherwise (a cited `missing()` rule, L §5.11), rent and a monthly saving. Every figure is a stated row.
2. **The proof on the oracle:** `properties/laws_m2.py` (`--check` in `run.py --self-test`, 8l2). **Result, 2026-11-15, refcore 2.1.7 with P35, P42, P46 and P50's patches: all 72 cases hold, every control fails its law, and none of the 480 reads the laws compare is a hole.**
3. **The same laws in Rust:** `runner/src/laws_m2.rs`; its own tests (`every_m2_law_holds_on_refcore`, `each_m2_law_fails_on_a_planted_fault`) run in `check`.
4. **On the engine:** `runner/milestone/m2_properties.rs` (4 tests, `test = false` until M2's marker). **2026-11-15, the engine at 33abaf56: 4 of 4 green.**

| Test (`m2_properties`) | Law | Source | Generator (`gen_m2.py`) | Control |
|---|---|---|---|---|
| `m2_masking_at_k` | an ask `as known K` prints the same bytes with and without one row known after K, of a random kind: an observed row in the first statement known after K, a version changing rent's amount, a payslip (`k_` asks: balances before and after K, the savings, a net pay after K, the run's flows) | E §2; L §4.5, §4.6; hindcast H8 | `masking`: K in 2025-02-03 .. 03-30, the late row known in (K, `on`] | the same reads at `on` (`o_` asks) see it |
| `m2_the_replay_shows_no_law_difference` | in the replay (`residuals` at K = `on`, the law reading the payslips), every matched line of pay, a law-computed instance, has amount difference 0.00 | E §6.2, §6.3; hindcast.md §4 (the three-way split) | `split`: six months of payslips whose tax rounds differently half-up and down in at least one | the twin whose law rounds down (`law_truncates`), as H3 |
| `m2_the_past_is_fixed` | a version known on D changing a plan's amount leaves every balance and flow before D as without it | L §5.14.3; E §5 | `fixed-past`: D in 2025-02-10 .. 05-25, three balances and the flows before D | the same version known before the first booking moves them |
| `m2_determinism_across_runs` | every record run twice prints the same bytes, and the engine answers every record refcore answers | DONE gate 6 | the whole corpus | an unanswered run fails |

**The hindcasts** (`m2/hindcast/`, `MILESTONE-M2.md` row 3) are the split's and masking's fixed cases: `judge.py` checks that only H3's replay shows a law line and that H8's `as known` K reads equal H0's.

**Not here, and why (M2):** a reading `after m` or a `stated` reading as the late row (E §2 holds them, but a reading's day is #169's ground on refcore, P43); forks on and off (C8, with the forks group's switch).

## § M7: a question about chance, answered twice

Milestone M7's part (BUILD-ORDER § M7; DONE gate 6), written by T for issue #289, chunk C4, 2026-12-23. The law `courses`: an answer over courses (L §5.16) is the one a plain enumeration gives, and so are how many courses `where` kept, how many there were, and the horizon; a refusal has the enumeration's code, and a hole is a hole. The other laws weigh the engine against refcore or against itself. This one holds both to a second method, since a wrong figure here is a chance somebody acts on.

1. **The generator** `properties/gen_m7.py` (`SEED = 20261223`, seventeen families of seven texts) writes `properties/m7.corpus`: 119 records, 920 asks of at most 700 courses. A text is made as a tree with two readings, Tally's words and a value on one course (`m7/tree.py`, written from `LANGUAGE.md` alone). It shares no line with refcore or the engine. Eight of the families are on `m7/forms.py`. Six are what the review of #290's mends found missing: a bank row that stands in for a movement or a decision (`stood`), a change settled on or before its own day, as a plan and as a row (`settled`), a sample pin inside a rule's def, alone and under the asker's (`supposed`), a decision that reads a later plan's leg (`future`), several movements on one day (`busy`), a def that looks ahead with a `random` clause (`looked`). Two more: a row or a settlement on a forecast's first day (`first`), and two changes to one plan (`changes`).
2. **The proof on the oracle:** `properties/laws_m7.py`. **Result, 2026-12-24, refcore of tally 2.3.2 as merged (75faf0d3): 851 of 920 asks agree, 0 differ unheld, 13 texts are held.** The other 69 lines, by cause: 38 in the seven `busy` texts count the draws of the whole day for a leg that is read as far as its own booking (#290 item 6; the figures agree); 10 in `dates-05`, `future-01` and `supposed-03` leave the draw of another place, or of an amount that comes to 0, out of a balance's horizon (#290 item 12; L §5.16, "every movement by then, at any place"); 21 in `first-00`, `-01` and `-06` are wrong figures: a forecast that starts on the day of a bank row leaves the row out (#293; L §5.14.1: only observations "after t" are unused; both engines). `m7.text` holds each of the 69 as the enumeration has it, written by `laws_m7.py`, whose `--check` ties the file to it.
3. **The law can fall:** `laws_m7.py --self-test` holds refcore's stored lines to twenty-two faulty enumerations, each a way to print a wrong number, and to themselves with a digit or a count changed. Each faulty enumeration must be caught by 3 texts or more; the fewest is 3. Where refcore's line is wrong without a fault, the faulty enumeration is held to the sound one.
4. **On the engine:** `runner/milestone/m7_laws.rs` holds the engine's lines to `m7.refcore`, and for the held cases to the text's lines (`m7.text`, read by `runner/src/laws_m7.rs`): the families with no movement for the builder's G2, those with one and those beside bank rows for G3, those on what a rule may know for C. `test = false` until M7's marker.

| Family | What it leans on |
|---|---|
| `twice` | a draw read in two terms, through two defs, and again in `where`; a query inside a query |
| `dates` | one draw at two or three law dates under different distributions, by defs and by a movement |
| `chain` | a draw whose distribution reads the draw before it |
| `where` | `where` read before the value: another draw, the same one, one that keeps the refused courses out, one that keeps nothing |
| `stops` | `any`, `all`, `or`, `and`, `if` that stop early, beside refused operands |
| `walk` | balances whose movements book draws, a sweep that reacts, a draw beside its own balance |
| `days` | movements whose day is drawn, asked before, between and after |
| `cuts` | outcomes known at a later cut, movements booked before that, and the back-pay hole that follows (L §5.14.3) |
| `worlds` | a draw under two distributions side by side, pinned, and with its outcome or its uniform fixed |

| Planted fault | Texts that catch it, of 62 |
|---|---|
| a repeated read draws again | 55 |
| the law date is in the address | 6 |
| a what-if draws its own luck | 13 |
| what needn't be read is drawn | 39 |
| a refused term refuses what another decides (`any`, `all`) | 7 |
| `or`, `and` decide over a refused left operand | 7 |
| `where` doesn't weigh again | 51 |
| `where` is read after the value | 47 |
| a movement is booked as known at the cut, not on its day | 6 |
| a later-known change passes in silence | 6 |
| a balance reads the walk to its end | 30 |

### The laws on a path

`properties/chance_m7.py` (`SEED = 20261223`) makes the texts, holds refcore's lines to a second method, and stores them; `m7_laws` holds the engine to the same lines. **Result, 2026-12-24, refcore of tally 2.3.2 as merged (75faf0d3): 237 texts, 0 break a law.** None of it uses refcore's code or the engine's.

| Law | What must be true | The second method | Texts |
|---|---|---|---|
| `draws` | a sample is `quantile(D, u)` at the address's own u, correctly rounded to its step (L §5.16) | u from `hashlib`; the quantile of a normal, lognormal, exponential, gamma and poisson proven by `m6/second.py`'s outward-rounded enclosures; the others in whole numbers. Nine distributions, 45 random inputs each and 10 whose u lies beside an edge, the nearest of 4 000 seeds | 9 texts, 495 samples |
| `estimate` | an answer over 2 000 paths lies where the exact answer over courses says it may | 180 of law 6's asks, its own enumeration. A share, a quantile and what `where` kept by the binomial's tail; a mean by its exact variance; each fails below 1 in 100 000. All 105 scores of a mean or a share together: chi-square 117.6, chance 0.378, which fails below 1 in 10 000 | 180 |
| `common` | the same path draws the same u at the same address in the model, a scenario, under `as if` and at each option of an axis | each listed u against the hash, each value against that world's own distribution | 24 texts, 480 replays |
| `foresight` | a decision on a path sees no draw before its day: it counts an open one at its mean, a pinned one too, and a later pin moves nothing earlier | the household's four months worked out by hand in 15 lines | 24 texts, 72 runs |

**The seeds of `estimate` are fixed.** A seed that fails is a finding, never a reason to take another.

| Planted fault | Law | Caught by |
|---|---|---|
| the hash's eight bytes read from the wrong end | `draws` | 9 |
| the seed and the path change places in the address | `draws` | 9 |
| a sample worked out to too few digits, then rounded | `draws` | 9 |
| a path draws with other weights than a course | `estimate` | 19 |
| two addresses of one distribution share a draw | `estimate` | 21 |
| the world's name enters the address | `common` | 24 |
| a decision reads the draw of the day after it | `foresight` | 18 |
| a decision knows a pinned outcome before it shows | `foresight` | 18 |

**Not here, and why (M7):** in `courses`: continuous draws and `negbin`, `poisson` (no finite list: the closed forms' vectors, and `draws`); a draw's day that decides the order of two decisions (L §5.14.2 orders them, and a text here has one decision a day); parts, fills and members under chance.
