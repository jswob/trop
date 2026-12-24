# Milestone M7: what must turn green

The checks M7 (Monte Carlo and parallel timelines) must turn green, from BUILD-ORDER § M7 ("Builds", "Green (21)", "Properties") and DONE gates 1, 3, 5, 6, 7, 8, with the paper check's cells and its open questions (issue #290). Written by T for issue #289 (2026-12-23) on refcore at d1291627 (tally 2.3.2's branch), stored again on tally 2.3.2 as merged (75faf0d3), from T's plan and the coordinator's picks P2 to P13. The builder reads this page; T changes it.

M7 is built after M6 and before M5a. A rules step moves it in `engine/tools/milestones.toml` and adds `m7_light` to `release_only`; until then `python3 -I -B engine/tests/m7/vectors.py --engine` says where M7 stands.

**The builder's groups,** as every table here names them: G1 closed forms, K samples and errors (the kernel), G2 courses over values, G3 courses over balances, G4 pins and paths, C the clause and decisions, G5 threads, G6 the rest.

## The list

"Today" is the engine of tally 2.3.2 as merged (75faf0d3), before M7, as the runner's tests count it. Every `m7_…` target has `test = false` until M7's marker commit, so T's commits stay green with no `Logged-Red:` line.

| # | What | Ids, vectors | Run by | Gate | Today |
|---|---|---|---|---|---|
| 1 | BUILD-ORDER § M7's 21 checks | in `m7/vectors.tsv`, groups `checks-…` 20 and `light-asks` 1 (§ Row 1); beside them P8-4's short run, `checks-load` 2 | `m7_checks` (6 tests), `m7_light` (1 test) | 1, 3 | 7 green, 12 red, 2 held for M5a; P8-4's two red |
| 2 | six households, 38 questions, their keys written blind | 59, groups `cases-…`: `m7/cases/`, `m7/keys/` (§ Row 2) | `m7_cases` (9 tests) | 1, 5 | 59 red |
| 3 | the corners of M7's constructs | 591: 582 of T's small texts in `m7/constructs/`, groups `constructs-…`; `paper-closed` 7; `later-…` 2 (§ Row 3) | `m7_constructs` (18 tests) | 1, 5 | 31 green, 519 red, 41 held |
| 4 | § M7's properties | law 6, `courses`: 119 texts, 920 asks in `properties/m7.corpus`; laws 1, 5, 7, 8: 237 texts in `properties/m7_chance.corpus` (§ Row 4). Laws 2, 3, 4 need the engine | `m7_laws` (7 tests) | 6 | red |
| 5 | where the text is clear and refcore differs or never ends: the text's answers | 47 in `m7/spec.tsv`, groups `spec-…` (§ Row 5) | `m7_spec` (10 tests) | 1, 8 | 47 red |
| 6 | earlier milestones' vectors held for M7 | 351, in their own stores (§ Row 6) | `m2_fixes`, `m4_checks`, `m4_fixes`, `m6_fixes` | 1 | held |
| 7 | the full-size runs, the budgets, the hindcasts H0, H6, H7 | P8-4, P8-6 and the floor's text in `m7/load/`; the rest is T's later chunk (§ Row 7) | by hand | 7 | not run |

**A test's name says its builder's group:** `m7_constructs_walks_g3` is folder `walks`, group G3. So a group is done when its tests are green, and K shows in `draws_g4`, once a path can print a sample.

## Row 1: the 21 checks

**The bytes.** `m7/vectors.py` runs each check's command line on plain refcore (run.py's `run_one`, PyPy, 90 s, the watchdog) and stores the whole output in `m7/vectors.refcore`. Before it writes, each output is tied to the check's stored baseline by run.py's own compare, so no expected byte is new.

| Group (`for`) | Checks | Today | What turns it green |
|---|---|---|---|
| `checks-green` (`-`) | `U:rand/RAND-04/RAND-04`, `U:rule/RULE-09/RULE-09`, `U:set/rule/RULE-09/RULE-09`, `I:D:d10_closed`, `I:D:d10_stream`, `I:D:D-13~D2`, `I:C:C-12~c12` | green | kept green: no draw in any |
| `checks-average` (G1) | `I:B:o3_jan@k5`, `I:B:o3_feb@k5` | stopped "not implemented" | no draw: a plain average in a text that holds a `fill`. The engine refuses every ask of such a text; the stop becomes per ask (pick P2) |
| `checks-paths` (G4) | `U:rand/RAND-01`, `U:rand/RAND-03`, `U:surf/SURF-03`, `U:set/rand/RAND-04/RAND-04`, `I:D:d10_bands`, `I:D:d10_paths`, `I:D:D-13~D1`, `U:pairs/CUR-01+RAND-01~P1`, `~P2` | stopped "not implemented" | `paths N seed S`, `path p`: 200 to 60 000 paths |
| `checks-load` (G4) | `load/p84_2028/p84`, `/p86`: beside the 21, P8-4's text on a horizon refcore can run (§ Row 7) | stopped "not implemented" | two paths of R7 with two draws, and one replayed |
| `light-asks` (G4) | `I:light/LH-17-mc-light` | stopped "not implemented" | exponential and normal draws, pins of a sample and of `.u`, `check` on estimates, 100 and 256 paths |
| `checks-fill` (M5a) | `I:B:b12_zero_tax@k5`, `I:B:b12_tax@k5` | held for M5a by name | their tax reads the keyed fill `pit_ded` (pick P2) |

- **LH-17's twin runs ask by ask** (pick P9): the whole takes refcore more than its 90 s. `m7/vectors.py` runs its 21 asks each alone and joins them in the text's order, and `m7_light` does the same on the engine, four at a time. That can be exact because the twin prints no warning, the one thing a run writes once for all its asks; `vectors.py` stops if one ever does. Its joined bytes are tied to the check's baseline.
- **Its baseline moved at tally 2.3.2:** a line that read an estimate names its paths. This page's store waits for that round's own baseline.
- **Nothing runs `m7_light` until M7 gates.** By hand: `cargo nextest run --release -p tally-runner --test m7_light`, from `engine/`.

## Row 2: the household questions

Six households written for M7 by a writer who saw no answer: B16, B17 and B18 (values), C01 (balances), C02 (values, and two questions past the limit of courses) and D01 (values). Each question has a key in exact fractions (`m7/keys/<case>.py`), worked out before any Tally text was run.

| Group (`for`) | Asks | What turns it green |
|---|---|---|
| `cases-b16-g2`, `-b17-g2`, `-b18-g2`, `-d01-g2` (G2) | 11, 13, 9, 10 | courses over values |
| `cases-c01-g3` (G3) | 8 | courses over the walk |
| `cases-c02-g1` (G1), `cases-c02-g2` (G2) | 1, 5 | a closed form; courses |
| `cases-c02-g4` (G4) | 2 | estimates on 2 000 paths |

- **Two witnesses for every figure.** `m7/keys.py --check` compares each printed figure with its key: equal where exact, equal after rounding where rounded. For the two estimates it takes the exact binomial tail at the key's own chance and fails below 1 in 100 000.
- **A second model of each case** (`m7/twins.py`, run by the enumerator `m7/courses.py`) gives the counts of courses and the horizons too, for all but C02's closed form and its two estimates.
- `m7/keys.py --self-test` changes one digit and one count of courses, and each must be caught.

## Row 3: the constructs' corners

Every text is invented, about ten lines, and shows one behaviour; its note says which. One vector is one ask; a file refused whole is one vector.

**The second answer.** `m7/constructs.py` answers 476 of these asks from models of T's own (exact fractions over `m7/courses.py`'s enumeration, and hashed paths), row 5's among them, and all agree with the vector or, where refcore is wrong, with the text's answer. The other 112 rest on refcore and the text alone. Row 3's seven from the paper check and two from `later/` have no model here. Its self-test plants 988 faults and misses none.

| Group (`for`) | Vectors | The texts | What turns it green |
|---|---|---|---|
| `constructs-closed-g1` (G1) | 122 | `closed/`: `mean`, `share`, `quantile`, `forms`, `units`, `rounded`, `missing`, `nested`, `dates`, `worlds`, `views`, `loads` | L §5.16's table: `mean`, `share`, `quantile` of a × E + b; `cdf`, `pmf`, `pdf` of a form; the horizon; every refusal of load |
| `constructs-courses-g1`, `-walks-g1`, `-pins-g1` (G1) | 3, 13, 2 | asks of the other folders that have a closed form or that load refuses | as above; a uniform pinned at 0 or 1 |
| `paper-closed` (G1) | 7 | asks of `m6/paper/` that M6 left (its page, "Asks with no vector here") | a query or an explanation of a random fact |
| `constructs-courses-g2`, `-closed-g2` (G2) | 142, 4 | `courses/`: `count`, `where`, `dates`, `chain`, `cuts`, `worlds`, `nested`, `keys`, `datevals`, `faults`, `order`, `limit`, `money`, `rounded`, `score`, `views`, `zero` | courses over values |
| `constructs-walks-g3` (G3) | 93 | `walks/`: `balance`, `start`, `leg`, `busy`, `beside`, `day`, `dayread`, `exists`, `floor`, `holeday`, `horizon`, `known`, `observed`, `adjust`, `react`, `loads` | courses over the walk |
| `constructs-draws-g4` (G4, from K) | 19 | `draws/`: `each` (one sample a distribution), `address` (each kind of key) | the samples and their addresses |
| `constructs-paths-g4`, `-pins-g4`, `-walks-g4`, `-closed-g4` (G4) | 67, 45, 16, 2 | `paths/`: `stats`, `error`, `faults`, `walk`, `replay`, `worlds`; `pins/`: `sample`, `layers`, `worlds` | estimates, their errors, one path replayed, samples pinned |
| `later-paths` (G4) | 1 | `later/sample_order` (#49), kept in `later/` for M7 until now | samples in the index's order |
| `constructs-clause-c`, `-pins-c` (C) | 43, 11 | `clause/`: `line`, `decision`, `around`, `missing`; `pins/`: `decision`, `future` | `open … at …`, and what a decision may know |
| `later-clause` (C) | 1 | `later/t221_random_proj` (#241) | a projection reads a random amount by the amount's day |

- **G1's texts hold asks of later groups** (`closed/dates`, `/missing`, `/worlds`, `courses/chain`, `/keys`, `/limit`, `walks/horizon`, `/known`). Today's engine refuses such a text whole (`LOAD-RANDOM … has no closed form`). From G1 on, load takes a line that goes by courses, and that ask alone stops "not implemented"; else G1's asks beside it stay red until G2.
- **The limit's edge** (`courses/edge`): 100 000 courses are answered and one more is refused. refcore can't reach it in 90 s, or only on a quiet Mac, so its four asks stand in row 5 alone, their answers by hand.

## Row 4: the properties

**Law 6, a query is its courses enumerated** (`PROPERTIES.md` § M7). `properties/gen_m7.py` writes 119 texts in seventeen families from a seed, each beside a small tree of the same model; `m7/courses.py` walks the tree in exact fractions and splits only where a draw is read. `properties/laws_m7.py` holds refcore's lines to it: value, courses kept and made, horizon, refusal or hole. 920 asks, 69 of them in the 13 texts held.

| Test (`m7_laws`) | Families | For |
|---|---|---|
| `m7_courses_over_values_are_their_enumeration` | `twice`, `chain`, `where`, `stops`: no movement in the text | G2 |
| `m7_courses_over_balances_are_their_enumeration` | `dates`, `walk`, `days`, `cuts`, `worlds` | G3 |
| `m7_courses_beside_bank_rows_are_their_enumeration` | `stood`, `settled`, `busy`, `first`, `changes` | G3 |
| `m7_courses_of_rules_are_their_enumeration` | `supposed`, `future`, `looked` | C |

Held, each line as the text has it in `properties/m7.text`: the seven `busy` texts (#290 item 6), `dates-05`, `future-01` and `supposed-03` (#290 item 12, pick P14), and `first-00`, `-01`, `-06` (a forecast that starts on the day of a bank row; `t-chunks/news-c6d5a2e6.md`, its issue still to be filed). The engine is held to those lines.

**The laws on a path** (`properties/chance_m7.py`, corpus `m7_chance`): 237 texts on refcore, each line held to a second method, 0 breaking a law. Eight planted faults, each caught.

| Test (`m7_laws`) | Law | For |
|---|---|---|
| `m7_draws_are_their_quantile_at_u` | 8: 495 samples of the nine distributions, 90 of them a u searched for beside an edge | G4, from K |
| `m7_estimates_lie_around_their_courses` | 7: 180 of law 6's asks over 2 000 paths, against their exact answer | G4 |
| `m7_paths_draw_alike_in_every_world` | 1: 480 replays, the model, a scenario, `as if` and an axis | G4 |
| `m7_decisions_on_a_path_do_not_look_ahead` | 5: 72 runs, a decision with a draw open, with one come, and with a pin | C |

**Still to come:** 2 the worker sweep, 3 reversed completion, 4 the deep stack (G5). They hold the engine to itself, so they need it.

## Row 5: the text's answers (`m7/spec.tsv`)

Where the text is clear and refcore differs, refcore's bytes stay in `m7/vectors.refcore`, held "#290" in `held.tsv`, and the text's answer is a vector here; `section` says which sentence gives it. The engine builds the text (the coordinator's ruling), so it is red on refcore's bytes and green here.

| #290 | Rows | The text's answer |
|---|---|---|
| 6, a leg read at its own booking | 2: `walks/busy` | on a day with two bookings the walk goes as far as the leg's own; refcore draws the whole day |
| 11, a clause whose level is a hole | 1: `clause/line/m_level` | the projection is that hole |
| 12, what counts as read | 11: `paths/walk`, `/replay`, `/worlds`, `walks/…`, `clause/…` | a sample is listed, and counts for the horizon, where its amount is 0, in a `where` and in a `diff` |
| 13, 14, how a sample and a row print | 2: `paths/replay` | in the fact's unit; as written |
| 15, a pin nothing reads | 7: `pins/layers`, `pins/sample` | it isn't listed |
| 16, `mean … partial` by courses | 3: `courses/views` | it keeps the part it knows |
| 17, what `quantile` takes | 5: `courses/datevals`, `closed/loads/thing` | what `<=` takes: a date; not a thing |
| 18, the standard error over keys | 1: `paths/stats/q_key` | `none` |
| 19, tied values with two bounds | 1: `courses/rounded/f_tied` | the widest prints |
| 20, one sample at two law dates | 1: `paths/replay/m_twodates` | one line a date, ascending, each with its date |
| 21, a refusal's words | 5: `walks/loads`, `clause/line/random` | it names the ask and what in it is random |
| 22, `.u = 0` or `1` | 2: `pins/sample` | `LOAD-DOMAIN` at load |
| 29, a refusal beside a hole | 1: `closed/missing/h_both` | the refusal wins, whichever stands first; refcore prints the hole |
| 30, a balance no random movement reaches | 1: `walks/loads/query` | `LOAD-RANDOM`: a query is asked of a random value |
| none: refcore's time | 4: `courses/edge` | 100 000 courses are allowed, 100 001 are not |

- **Mended since this list was first written** (tally 2.3.2 as merged): items 1 to 4, 7 to 10, all but two rows of 6, and #292, a forecast that reads a balance of a day before its start (`load/p84_2028`). Those 39 rows left this store; refcore's bytes are the text's answers now.
- **Words T chose,** where the text fixes none: item 21's for a `diff` and a `where`, item 22's, item 17's for a thing. If the text settles others, these rows change.
- **Item 20's date** stands at the sample line's end, `, read for 2026-03-31`, in the words `held:` uses for the same thing. No sentence fixes its place: T's choice.
- **After the next spec round** `m7/spec.py --settled` names the rows refcore then answers as the text does; they leave this store and `held.tsv`, and their vectors gate as ordinary ones.

## Row 6: earlier vectors held for M7

351 rows of `held.tsv` as tally 2.3.2 leaves it. They stay in their own stores; T deletes each row when the engine prints its bytes, and nothing is copied. The groups of the first two kinds go by their form, as in § Row 3.

| Rows | Target | What they ask | For |
|---|---|---|---|
| 239 | `m4_fixes` | `fixes/t232g4/chance/`: 2.3.2's texts about chance: closed forms, courses, estimates, pins, refusals | G1 to G4 |
| 54 | `m4_fixes` | `fixes/t232c/chance/`: a query beside what the walk has booked, in a rule, a def and a forecast; each figure is `m4/odds.py`'s too | G2, G3 |
| 31 | `m4_fixes` | `fixes/t232g2/`, `bound/` and `types/`: a query's bound and its value's type | G1 |
| 19 | `m6_fixes` | `fixes/g5/`, `fixes/g5b/` and one text's answer of theirs: a query over a pin, a scenario, a fitted number | G1, `fixes/g5/sample` G2 |
| 4 | `m4_fixes` | `fixes/t232g2/bound/gamma/` g3, g4, g6, g8 (#268 item 23) | K |
| 2 | `m4_fixes` | `fixes/t232g2/given/no_cell/`: a sample pin | G4 |
| 2 | `m2_fixes`, `m4_checks` | `fixes/t22/fault_paths` (#211), `I:D:d11_not_follows_fund` (#252) | G4 |

Two more rows filed under #267, `fixes/g5b/member_in/qa` and `member_asif/qa`, run a joint model and stay held for M5c.

## Row 7: the load texts, and what is still to come

- **Gate 7:** LH-17 against its exact closed form and the household's bands, at full size.
- **The load rows** P8-L1, L11, L12, L13. P8-L3 and P8-L5 wait for M5a, by name. A row counts the years its ask reads (pick P5).
- **P8-4 and P8-6 are written** (`m7/load/`): R7 with two draws, the fund's year and a bill a month, to 2056-11-30. `p84` runs 1 000 paths, `p86` replays path 7. Reports, not gates (pick P7).
  - **What they print is known.** `m7/load/p84.py` works R7's forward half out again without refcore or the engine's paths: every figure and standard error of `p84`, and both figures and the 391 samples of `p86`, in `p84.expected`. `p84.py --judge p84 FILE` holds an output to it.
  - **The engine's answer for now:** it reads a balance of a day before a projection's start as its start's, against ENGINE §4.3 step 1, as refcore did until #292. `--today` holds an output to that until the engine is mended.
  - Its short run to 2028, two paths, is in `m7/vectors.tsv` (`checks-load`): refcore's bytes, which are `p84.py`'s answer.
- **The floor** (300 futures over 30 years in 30 minutes within 8 GB) is measured on `b1_drawn.tally`: M4p's heaviest text, `b1`, with the rent's rise drawn once. Path 1 prints `(6 719 767.05 PLN, -725 115.62 PLN)`, from a run of today's engine with the draw written as a figure.
- `m7/load/runs.tsv` lists the four runs in `m4/load/runs.tsv`'s columns, timed only.
- **H0, H6 and H7** as plain asks on one origin (pick P4); their pooled verdict is M8's.

## Who tests what the layer could get wrong

The builder's plan (§ 1.3) lists eleven ways its layer of futures can break. The builder tests those that show only from inside; T those that show in an answer.

| # | What could go wrong | Tested by |
|---|---|---|
| 1 | load's cone misses an item, so a draw is asked for where no future is open | the builder: a unit test of `Stop::Fault` |
| 2 | load's cone misses a reader, so a number comes out | the builder: `How::futures = Always` over T's texts. T: `walks/adjust`, a miss of refcore's until #290 item 1 was mended |
| 3 | two futures share a layer, so path p of N isn't path p alone | T: `paths/replay` now, laws 2 and 3 later |
| 4 | state no context names leaks into the next future | the builder: `How::futures = Apart` over T's texts |
| 5 | a draw's value is kept by its address while its chance changes: two worlds, two dates, two cuts | T: `courses/worlds`, `/dates`, `/cuts`, `paths/worlds` |
| 6 | a course cut short logs a choice twice: the chances must sum to 1, also in a query as deep as the limit | the builder: an assertion and a unit test |
| 7 | an inner query sees the outer draws | T: `courses/nested`, `closed/nested` |
| 8 | a sample pin is trimmed off: one line that reads a fact pinned and unpinned | T: `pins/sample/d_both`, `pins/layers/g_other` |
| 9 | a cell answers for another law date: one fact at two dates, in either order | T: `courses/dates` `i_first` and `j_never`, `paths/replay` `c_order` and `m_twodates` |
| 10 | a clause's value is met as a sample: a look ahead beside the path's own balance | T: `clause/line/l_beside`, `clause/decision` |
| 11 | a course's walk ends before a movement the read needs | T: law 6's counts and `courses/count`; the builder: `How::through = Whole` |
