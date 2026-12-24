# Migration from tally 1.0.1 to tally 2

Started in phase 3 of the design round (2026-10-25); this file is the one home of the old-to-new table. Each 1.0.1 construct that changes is sorted three ways (brief, phase 4): **automatic** (a rewrite rule that `tools/migrate.py` applies, with the same answers by construction), **warned** (automatic, but the writer checks one named thing), or **manual** (the meaning changed; the models and asks it reaches are listed). Reach is from `engine/spec/coverage.md` (the 79 models, the household, chg1–chg7). Constructs not listed are unchanged (`core.md`, "Kept unchanged").

| 1.0.1 construct | Tally 2 form | Class | Reaches | Record |
|---|---|---|---|---|
| comparison `=` in an expression | `==` | automatic | nearly every model | D-14 |
| `-` as a value or a test | `none` | automatic | 19 models (value), 16 (test) | D-7 |
| version or row without `governs` | `governs always` | automatic (the tie rule and `held` are unchanged for `always`) | 36 models | D-3 |
| def relying on L §4.3 rule 3 (the reader's law date) | `at reader` | automatic | most models (H-1: 1 092 of 1 454 defs) | D-4 |
| time-keyed def relying on rule 2 | `at start_of(k)` | automatic | models with time-keyed defs and no `at` | D-4 |
| ask relying on rule 4 (law date K) | `law <the model's on date>` | warned: the answers are the same today and stop moving when `on` advances; the writer checks this was meant | dateless asks | D-4 |
| `rule r excepts a, b` | `rule r beats` the transitive closure of `a, b` written as pairs | warned: every pair the closure adds (LC-2's chain links) is listed for the writer to check against the source | 67 models | D-12, C-19 |
| a later rule reusing a label | `replace rule d.r …` | automatic | models with rule versions | D-12 |
| version row aimed at a def | `given …` | automatic | 14 models | D-12 |
| rate type with a basis (`rate nominal 12/year`, …) | `rate` with a `compounding` code | automatic | LH-10, LH-11, CH-05, LH-18 | D-12 |
| `dcf` day-count words (`act365`, …) | `daycount` codes | automatic | none used (K1) | D-12 |
| record value (positional tuple) | named record | automatic, by the type's field order | LH-10, LH-13, LH-14, MP-13, RC-02, household, chg6 | D-14 |
| bare literal 100, 360, 365, 366 or 1000 in arithmetic | a unit, a code or a sourced input | manual, per occurrence (counted in phase 5) | to count | D-14 |
| any inline figure but 0, 1, −1 and key offsets in a def, rule, move, fill or band formula, day numbers and dates included (`day_of(m, 15)`) | an input with a row in the model's facts | warned: the script lifts each distinct figure into one input row per meaning, named from its use; the writer checks the name and merges figures that are one fact (the household's six 15s become one row) | most models; the household (LC-1) | D-14, C-3 |
| `bound X "…" because "…"` | an ordinary hole whose question is the reason | automatic | CH-03, LH-17, MP-15 | D-15, C-20 |
| `explain` order | the stated order | warned: printed lines may reorder | CB-07, household | D-15 |
| `place x: account|cash|holding|asset|debt|claim|outside …` | a thing of the prelude kind of that name, plural (`accounts`, `cash`, `holdings`, `assets`, `debts`, `claims`, `outside`; unit `one`), entered with its unit and a lifespan: `accounts + [konto] PLN lives …`, or a `place` section | automatic for the kind; manual for `holds` | CMP-01, household, chg5 | D-1, D-2 |
| `holds h`, `free(x)` | an owed place, a place of a kind with a sign rule (L §5.10) | manual | household (`free`: none) | D-2 |
| `worth(x, d)`, `kind(x)`, `currency(x)` | `value(x, d) in CUR by p`, `x in K`, `unit(x)` | automatic | household | D-1 |
| index addition `X + [k]` of things | `K + [k] lives span`, X becoming a kind | warned: the writer states the lifespan (1.0.1's "from the version's date" is offered) | chg1, chg4, chg5, chg6 | D-1 |
| zero rows that start or end a thing (L §6.5 change 1) | a lifespan | manual | household | D-1 |
| `pay` | a one-leg `move` of the prelude kind `transfers`, with `reads` where 1.0.1 inferred a state pay (a state pay becomes a decision) | automatic | CMP-01, household, chg5 | D-2, D-5 |
| several pays of one event | one `move` with several legs | manual | household | D-2 |
| `phase n` and pay id order | `before`/`after` only on same-day cycles | automatic (1.0.1's order is one valid order of the graph) | household, chg5 | D-5 |
| `argmin`/`argmax`, `prorata rest largest`, `fill` order with possible ties | `ties by` | warned: the writer checks the tie-break against the source | 5, 3 and 9 models | D-5 |
| `arrears on D` (or `none`) | a settlement move on D of every adjustment of the pay, each `fulfils` its adjustment, its leg against the adjusted leg; `none`: a move of a legless kind that fulfils (waives) each adjustment | automatic | models with arrears lines, household | D-6, C-17 |
| `correction` version | a later version with the same `governs` and a later `known`, and a settlement move per changed instance dated on the instance's day | automatic | models with correction versions | D-6, C-17 |
| `plan_low(x, a, b)` | `min(bal(x, d) from t for d in a .. b step 1 day)`, t the state pay's day (the written projection) | manual: the projection counts more than flow pays | household | D-6 |
| `promised` | a `maybe` event kind (`uncertain` before 2.4) | manual | household | D-6 |
| `next_on(p, d)` | `(first(m in K over d ..) ties by m.day)` | automatic | none used (K7) | D-6 |
| records (movement input), `explains` | `observed` input with named fields, `fulfils` | manual | household | D-8 |
| `stated[x]` with a span | a reading `at D end`, D the span's last day, in a version with `anchor x` (1.0.1 re-anchored) | manual | household | D-3, D-8 |
| `opening[x]` | a reading `at S start` (an opening always anchors) | warned: the writer checks the instant | household, chg6 | D-3 |
| `prices` and price inputs read on other days | `reading` input with a stated carry | warned: the writer checks whether the input is a reading | CH-05, household | D-3 |
| `dates` holiday lists, business-day functions | a `calendar` value with coverage | warned: the coverage is the list's years | household | D-13 |
| `scenario` file versions | ordinary versions with `known` and `governs` | warned: the writer checks the values taken from the old defaults | chg7 | D-10 |
| `draw r[p in path, …] ~ D to u plan v` | an input or def of type `dist` whose distribution states `to u`; the planning figure as a query at the read (`random at mean` or `quantile(q)`); items keyed `p in path` lose that key | manual | `montecarlo/` (two models) | D-11 |
| distributions in `cdf`, `pdf`, `pmf`, `crps` | the same over `dist` values | automatic | CH-01, CH-03, LH-17 | D-11 |
| `share` verdict | `share` prints n of N, its standard error and the horizon; no verdict and no carry (L §5.16, E §8) | manual for any ask that prints a verdict | LH-15, LH-16 | D-11 |
| rule line `rule L … when c = v` | `rule L … = v when c` | automatic (a reprint) | 511 rules | D-14, C-18 |
| short def `def x: T at E = v` | `def x: T = v at E` | automatic | 18 defs | D-14 |
| aggregate `sum(b : t)`, `argmin(b : t)`, … | `sum(t for b)`, `argmin(t for b)` | automatic | 376 uses in 64 files | D-14 |
| `solve x in [a, b] to u: l = r` | `solve l == r for x in [a, b] to u` | automatic | 18 uses | D-14 |
| a model with no `start`/`end` | `start` and `end` written | warned: the script writes the year of `on` as the frame; the writer checks it | 46 of the 79 | D-13, C-21 |
| a four-digit range `2026..2030` | `year 2026..2030` or an integer range, as the index says | warned where the index is untyped (LH-14's ambiguity A1) | LH-14 and any like it | D-14, C-21 |
| a statement version over a covered place | the same with `anchor x` (1.0.1 re-anchors) | automatic | household, chg6 | D-8, C-11 |
| a model using `PLN` (or any currency) without declaring it | `unit PLN: currency minor 0.01` | automatic | every model with money | D-12, C-31 |
| a total over places relying on `outside` being left out | the same with `where not x in outside` | automatic | household, CMP-01 | D-1, C-9 |
| reads of a movement's legs through defs (1.0.1 inferred) | `reads m` on the reader | automatic (computed from 1.0.1's inference) | household, chg5 | D-5, C-5 |
| `match_days[p]`, `match_amount[p]` keyed by pay | keyed by place (L §5.19); then dropped with the importer's other built-in ids (W-4, after G1): no text uses them | manual | household | D-8 (phase 4 log 21), W-4 |
| a base item naming a scenario's item, or a rule's `v` naming a scenario version (1.0.1's N-931/L-24 allowed it) | refused `LOAD-SCENARIO`: the base loads and answers without its scenarios, and an act not yet law brings its rules in the scenario's own version (L §6.4) | manual: **a change of meaning** | none of the 79 models, the household or its changes (none prints `LOAD-SCENARIO` in the snap12 reruns); the SCEN probes were written for it | A-36 (G2 list) |
| `crps(x for p in path, y)` | `crps(x, y)` in a paths ask | automatic | none of the 79 | D-11 |
| `with u(z[k]) = q`, `with z[k] = v` on a draw | `with sample z[k].u = q`, `with sample z[k] = v` | automatic | `montecarlo/` | D-11 |
| a `round` step other than 1 or a minor unit in a def (`round(x, 0.05, …)`) | `minor(CUR)` when it is the minor unit, else an input row | warned, as the literal rule's row above | to count | D-14 |
| a def keyed by a range that tally 1 wrote as an index of steps (`argmin` over an index of cents) | unchanged; `min(v for v in a .. b step s where c)` is offered | none (optional rewrite) | Q-B-07-like models | D-15 |
| a `regime R` block (a tally 2 design-round text; 1.0.1 has none) | its items at the top level: the `regime` line, its `export` line and its own notes go, the items are dedented one level, and `R.x` becomes `x`, or `R_x` where x clashes with a top-level id or another regime's item (`scratch/lead/round19/unbox.py`) | automatic | the blind texts I-6, I-9, I-10 and I-12 | GD-1 |
| a state pay ordered before a flow pay of its day, or a statement balance read right after a flow pay or an observation | refused (`LOAD-ORDER`): plans and observations come first on their day, so `before m` names only a decision (L §5.14.2); a statement balance is stated `at D end` (L §4.6); the start-of-day balance is `bal(x, d start)` | manual: **a change of meaning** | to count | GD-10, GD-11 |
| `flows` over a span that reaches before `start` | a hole, `HOLE-PRERUN`, whatever movements are dated there (L §4.1, E §2) | manual: **a change of meaning** | to count | GD-5 |
| a day a source fixes in every year (two int rows under A-49) | an input of type `monthday` (`MM-DD`), read in year y by `day_of(y, md)` (L §3.1, §4.2) | none (new form; the two int rows still work) | `Q:A-04` and any like it | GD-2 |
| `at k`, k a key of a range `by n` with n above 1 | refused, `LOAD-LAWPERIOD`: such a key is the n periods it stands for, not a day (L §4.2, §4.3); write `at start_of(k)` or another day | manual: **a change of meaning** | to count | GD-20 |

Every ask either prints the same or its change is listed in `regress.md` (phase 5).

## 2.0 → 2.1

tally 2.1 is opt-in (`CHANGES.md`, 2.0 → 2.1). A 2.0 text declares `tally 2`, as a 2.1 text does, and loads and means the same on 2.1, except as the rows below say.

| 2.0 construct | 2.1 form | Class | Reaches | Record |
|---|---|---|---|---|
| a text that declares an item named `parties` | renamed: `parties` is a prelude kind, a built-in id (`LOAD-DUP` otherwise) | manual | probes OWN-04 and OWN-05, and L §3.6's own example (a grep over every `.tally` under `engine/`) | R-2, G1 Q-1 |
| a kind named `owned`, `batched` or `takes` | renamed: kind clause words (`LOAD-RESERVED`'s positions, L §2.2) | manual | none found | R-1 |
| a subkind's field read where only a kind test says the variable is of that subkind, refused before (`LOAD-FIELD`) | loads, and reads the field (L §5.7) | none (a refusal becomes a value) | probes whose stored output is that refusal | R-17 |
| a day key where a date is expected, refused before (`LOAD-UNIT`) | loads, meaning `start_of(k)`; `start_of(k)` stays valid (L §3.1) | none | the visible cases write `start_of(k)` | R-14 |
| a one-line def followed by `note` lines, a parse failure before | loads, and prints as the long form (L §2.4) | none | none (the long form stays) | R-11 |
| a record row with a negative field, refused by the interpreter | loads, as the grammar always allowed | none (an interpreter fault) | none visible | R-12 |
| a house rounding written only to keep a path statistic under 4 096 digits | may be dropped (L §7.1) | manual, optional | D-13 | R-13 |
| a split by owner or by lot written by hand (`owns` rows per place, a fill per holding, a def that subtracts one party's money) | an `owned` or `batched` place kind with its arrival rule and `takes` clause; its `owns` rows go (L §3.6) | manual, optional, per text | households A and E1, in session 7b | R-1 to R-10 |

Every 2.0 text that uses none of these prints byte for byte as on 2.0 (the round's hard rule 5, checked by the suite).

## 2.1 → 2.2

tally 2.2 is a new version of the language (`CHANGES.md`, 2.1.8 → 2.2): the user cut nine forms on 2026-11-17. A 2.1 text declares `tally 2`, as a 2.2 text does, and loads and means the same on 2.2, except as the rows below say. A text that still writes a cut form is refused, by the grammar (`LOAD-PARSE`) unless its row names another form.

| 2.1 construct | 2.2 form | Class | Reaches | Record |
|---|---|---|---|---|
| a leg's own day, `leg l from A to B amount q on d`, in a move or an observed row | every leg is on its movement's day; cash that lands later is a second move keyed by the first, `move paid[x in sales over ..]: …` with `on add_days(x.day, lag)`; on a statement, its own row | manual | no household, model, blind text, amendment or probe card; T's vectors | 2.2-6 (S-6) |
| a converted total, `flows(x, span) in CUR at fx mode` | a def keyed by the movement that rounds it at its day, `def in_cur[t in K]: money CUR = round(t.l.amount * fx, minor(CUR), mode) at t.day`, summed: `sum(in_cur[t] for t in K over span where t.l.to == x) - sum(in_cur[t] for t in K over span where t.l.from == x)` | manual | model CMP-01 (`net_flow`) | 2.2-7 (S-7) |
| a place kind of unit `any` that isn't `outside`, `kind brokerages: place any min 0`, with readings keyed by unit and `bal(broker, n7, d)` | one place per unit under a kind of unit `one`: `kind brokerages: place one min 0`, `ordinary + [broker_n7] n7 lives …`, read `bal(broker_n7, d)`; a fill over the kind needs no unit test in its arc. The kind is refused `LOAD-PLACEKIND place kind <K> is of unit any and isn't outside`; a balance reading of an `outside` place of unit `any` is refused `LOAD-UNIT` (a reading of an `outside` place of a stated unit loads as before) | manual | no household, model, blind text, amendment or probe card (their broker accounts are of unit `one`); L §5.7's example; T's vectors | 2.2-1 (S-1) |
| a balance reading `after m`, `stated[konto] = 900.00 PLN after pay[2026-01] "s"` | `at D end` (`at D start` for the balance before the day's movements): a running balance printed row by row is stated once a day, as its last row's balance. `at D` alone is refused `LOAD-INSTANT … needs start or end` | manual | no household, model, blind text, amendment or probe card (all 336 real `stated` rows are `at D start` or `at D end`); T's vectors | 2.2-3 (S-3) |
| a `known` window, `known window(2026-10-15, 2026-11-01)` on a version or a row, read seen and unseen at a cut inside it | `known 2026-11-01`, the range's last day, with a note saying so (L §4.5: the latest it can be); the earlier reading is a scenario whose version is `known` on the range's first day, compared with `diff(e) in early against base`. A `known window` is `LOAD-PARSE cannot parse: expected a day, got window` | manual | no household, model, blind text, amendment or probe card; T's vectors | 2.2-2 (S-2) |
| a version's `same` line between two observed rows, known after the rows | the same text; the line has no day of its own and holds at every cut that sees both rows (L §5.19): asked between the rows' `known` and the line's, the two rows are one movement where 2.1 counted two, and a row whose twin the cut doesn't see is read alone where 2.1 refused (`RUN-RECORD same <p> = <q>: <q> doesn't exist`). A line with a planned instance on a side keeps its version's `known` | manual: **a change of meaning** | none: each of the 23 real lines sits in the version of one of its rows; T's vectors | 2.2-5 (S-5) |
| `same a.fee[2026-03] = b.fee_in[2026-03]`, two rows of an input, in a header or a version | inside one model, a def that reads both inputs and states their disagreement, `rule clash beats agreed = ?"…" when fee_bank != fee_broker`; in a joint model, a pin, `with a.fee[2026-03] = b.fee_in[2026-03]` on the ask or `as if {a.fee[2026-03] = b.fee_in[2026-03]}` in a def of the joint model (L §6.1, §5.18). The line is `LOAD-SAME same <p> = <q>: a row of an input and a row of an input` | manual | no household, model, blind text, amendment or probe card (PTY-05's line joins an observed row with a movement and stays); T's vectors | 2.2-8 (S-8) |
| `low(x, a .. b) [from t] [clauses]` and `next(K, d)`; `explain low(…)` | `min(bal(x, d) [from t] [clauses] for d in a .. b step 1 day)`, d a name the item doesn't use, the clauses on the `bal` read; `(first(m in K over d ..) ties by m.day)`; the lowest balance explained in two asks, its day by `argmin(bal(x, d) from t for d in a .. b step 1 day) ties by d` and then `explain bal(x, <that day>) from t`. Every value as before. A text that writes them: `low(…)` is `LOAD-PARSE cannot parse: expected ")", got ..`, `next(…)` is `LOAD-NAME unknown id next`, `explain low(…)` is `LOAD-PARSE cannot parse: expected end of line, got (` | automatic | the probe cards RULE-02, OWN-02 (`low`) and RULE-05 (`next`), byte-identical respelled; T's vectors and generator | 2.2-9 (S-9) |
| a line that states `windows each`, on an ask line or a projection read, `ask q: bal(konto, 2026-03-31) law 2026-03-31 windows each` | the plain line, whose answer is the hole `HOLE-IMPRECISE` where the day matters, its register naming each unknown day (`unknown day: w`); to take the window as one day, pin the cell that holds the unknown day itself, never a value computed from it, one ask per day: `ask q_d07: bal(konto, 2026-03-31) with w = 2026-03-07 law 2026-03-31`. A window in a calendar's `added` list is one scenario per choice (`replace holidays = calendar(…, added [2027-04-12])`). A window the caller is to pin is the value of a row or a def, so that it has a cell; a window written in place (`on window(a, b)`) becomes an input's row | manual | household A (A-05, A-13), B (B-07, B-12); T's vectors | D-7, SF-6, SF-23 |

Every 2.1.8 text that uses none of these prints byte for byte as on 2.1.8, but for the lines the round names: the register's `unknown day:` line under a hole that carries an unknown day (2.2-11), the `clauses:` line of a projection's `explain` (2.2-4), `LOAD-INSTANT`'s words (2.2-3), and the lines of a def keyed by a movement, which now split by an axis or take a pin (2.2-10).

## 2.2 → 2.2.1

tally 2.2.1 is a patch of `tally 2.2` (`CHANGES.md`, 2.2 → 2.2.1): a text that loaded under 2.2 loads and means the same, except where a row below refuses it. Each refusal names the line to change.

| 2.2 text | 2.2.1 form | Class | Reaches | Record |
|---|---|---|---|---|
| a `replace` of an observed row in a version that doesn't cover, on the row's day, a place its legs touch that the version of an earlier statement of the row covers there, in a world and at a cut where the correction stands | the correction in a version that `covers` that place there (or a `= none` and a new row) | manual | statements corrected out of their version | S-223, `LOAD-COVERS` |
| a move written `before` or `after` itself | the line dropped | manual | none known | S-221.9, `LOAD-ORDER` |
| a pin of `opening` or `stated`, `with stated[x] = …` | a reading in a scenario's version | manual | none known | S-231.Q2, `LOAD-INSTANT` |
| files that agree on `tally <N>` other than 2 | `tally 2`, or the engine of that version | manual | none known | S-224a, `LOAD-VERSION` |
| a command line with an option the command doesn't take (`--pin=zzz`, `--ask` on `check`) | the option dropped: exit 2, a usage error | manual | scripts | S-usage, `OPERATIONS.md` §2 |

## 2.2.1 → 2.3

tally 2.3 narrows a day not yet known (`CHANGES.md`, 2.2.1 → 2.3; LANGUAGE §4.4): a window that reaches a move's `on` or `at` makes the movement a hole day, and a text whose answers rested on the window's stretch reads the hole on every day of the places it books. A window is read by LANGUAGE §4.4's closed list, every other reader the hole; `one_of` and a window in a calendar's `added` are cut. Every row below is **manual**: no rewrite keeps a meaning the text no longer has.

| 2.2.1 text | 2.3 form | Class | Reaches | Record |
|---|---|---|---|---|
| a window that dates a movement, written in its `on` (`on window(a, b)`) or reached from a row (`on w`, `w = window(a, b)`) | a plain day in a row marked `assumed` (LANGUAGE §5.8), which an observation corrects (§5.19): the window's last day where the amount is known, its first where the amount is a question too (`gap_lag = 0 assumed "…"`, `on add_days(gap_from, gap_lag)`); the window stays a row where it is a fact the text keeps | manual | model CMP-01 (`debts_day`, `maint_day`); households A (`cards`, A-14, A-15) and B (the gap's two moves, `ord_day`, `ola_pay_on`); I-7, I-9; their cut copies; T's vectors | 2.3, `HOLE-IMPRECISE` |
| a window or `one_of` in a calendar's `added` list that dates a movement through a business-day function (`added [one_of([2027-04-05, 2027-04-12])]`) | the calendar's row states one day and is marked `assumed` (`added [2027-04-05]) assumed "…"`), or an axis keys the calendar where the options are wanted side by side (LANGUAGE §5.5) | manual | households B and C (Spring Day 2027 to 2029) and E1, E2 through them | 2.3, `LOAD-PARSE` (a window in `added`) |
| `one_of([d1, …, dn])` stating a fact (`ord_day = one_of([2027-04-05, 2027-04-12])`) | the stretch from its first day to its last (`window(d1, dn)`), whose readers are LANGUAGE §4.4's list; or one day in a row marked `assumed`, or an axis where the options are wanted side by side | manual | household B | 2.3: a leftover `one_of` prints what an unknown word prints where it stands: in an expression or a scenario's row `LOAD-NAME unknown id one_of`; in a model's row `LOAD-SCENARIO an expression row outside a scenario`; in an observation's `on`, an attribute or a record row's field `LOAD-UNIT a value of the wrong type`; in a calendar's `added` `LOAD-PARSE … expected a day or a hole, got one_of` (`got window` for a window there) |
| a test on a count of days of a ranged date (`days_between(a, b) <= n`, `overlap_days`) | the test on dates, which §4.4's list reads (`b <= add_days(a, n)`); an `age` or `age_months` test keeps its value only where both ends give one age and is otherwise the hole: move it to the test on dates (`add_years(born, n) <= d`), which differs from `age(born, d) >= n` on a birth of 29 February | manual | models LH-01, CB-07 | 2.3, `HOLE-IMPRECISE` |

## 2.3 → 2.3.1

tally 2.3.1 is a patch of `tally 2.3` (`CHANGES.md`, 2.3 → 2.3.1): a text that loaded under 2.3 loads under 2.3.1, except where a row below refuses it or reads it otherwise. The rules (R1 to R6) and statements A to G change some answers, never a text: an operation's refusal outranks its hole (2.3.1-1), and a link names its instance and reads none (2.3.1-29, held for the links design study under #262). Every row below is **manual**: each is one line the writer knows the meaning of.

| 2.3 text | 2.3.1 form | Class | Reaches | Record |
|---|---|---|---|---|
| two pins of the law date or of the cut on one line: `law D` with `with law D`, two `with law`, or two in one `as if` | one pin of each | manual | none known | 2.3.1-21, 2.3.1-30, `LOAD-OVERLAP` |
| a bare literal pinned on a `%` or rate target, meant in the base unit (`with g = 0.05` on `num %/year` for 5 %/year) | the literal in the target's unit (`with g = 5`), or written with its unit (`with g = 5 %/year`); a pin is read as its target's row | manual | none of the models (their pins are money) | 2.3.1-21, R3 |
| written orders that compose into a cycle (`a before b`, `b before a`) | one order dropped | manual | none known | 2.3.1-25, `LOAD-ORDER` |
| a script that matches a refusal's code: `nominal 0`, an `as if {known D}` after `on` | `RUN-DOMAIN` for `nominal 0` (was the engine's `RUN-DIV`); `REQ-CLOCK` for the cut after `on` (was `RUN-DOMAIN`) | manual | scripts | 2.3.1-6, 2.3.1-21 |

## 2.3.1 → 2.3.2

tally 2.3.2 is a patch of `tally 2.3.1` (`CHANGES.md`, 2.3.1 → 2.3.2): a text that loaded under 2.3.1 loads and means the same under 2.3.2, except where a row below says otherwise. Every row is **manual**: only the writer knows which meaning a line had. Where 2.3.1 simply gave a wrong figure (a forecast that read a past day, a figure beside a refused leg, a bound too narrow), the text stays as it is and `CHANGES.md` has the row. Of the 79 models, 75 print the same bytes on both versions' refcore and LH-17 prints wider bounds; LH-10, LH-15 and LH-16 were too large to compare.

**Refused now**

| 2.3.1 text | 2.3.2 form | Class | Reaches | Record |
|---|---|---|---|---|
| a bare 1 or −1 as the whole value of a rule of a `num %` def, an `if`'s branch included: `rule base = 1`, `if c then 1 else rise` | `100 %` or `1 %`, whichever is meant; 2.3.1 read 1 % | manual | none of the stored texts | 2.3.2-38, 2.3.2-53, `LOAD-LITERAL` |
| a lone year that a rule gives to a key, `(y: 2027, v: n)` with `y key yrs` | an input with a row, `y27 = 2027`, read by the rule; a row, a pin and an ask may write the year itself. As a rule's whole value, `rule base = 2027`, it was refused before too, under another code | manual | none known | 2.3.2-76, `LOAD-LITERAL` |
| a question about chance without `paths` that has neither a closed form nor a finite list of values: `share(z * x + y <= y)`, x a `normal` | `paths N seed S` on the line, which makes it an estimate. 2.3.1 refused such a line too, and the whole text with it (`LOAD-RANDOM`); now the text loads and the line alone is refused. A line whose draws have finite lists needs no `paths`, and without it is exact | manual | texts that ask about chance | 2.3.2-24, 2.3.2-65, 2.3.2-75, `RUN-COURSES` |
| in a def that an ask or a `check` reads, a query beside what a random movement books: `share(bal(konto, d) + gain * wet > goal)`. In the rule of a decision, a plan or an arrival, or a def only they read, it stays as it was | the form the refusal prints, put in the query's place as printed, what is booked outside the query: a `mean`, `(bal(konto, d) + mean(gain * wet))`; a product, `(bal(konto, d) * mean(wet))`; a `quantile`, `(bal(konto, d) + quantile(gain * wet, q))`; a `share`, `(1 - cdf(bal(konto, d) + gain * wet, goal))`, a leg or a sum of legs in it read through a def that states its unit, `def paid: money PLN = sale.cash.amount`. A `sample wet = …` pin doesn't move a `cdf`, so a `share` with one, in a def, a decision or an ask, has no such form: each reader gets a query of its own | manual | none known | 2.3.2-65, 2.3.2-84, 2.3.2-92, `LOAD-ASKONLY` |
| a line without a query over `adjustments` that a random movement can change: `sum(a.change for a in adjustments …)`, 0 before | a query around it, `mean(sum(…))` | manual | none known | 2.3.2-61, `LOAD-RANDOM` |
| two sample pins of one outcome on one line, a value and a uniform too: `with sample x[1] = 1, sample x[1] = 0`, where the last one held | one of them | manual | none known | 2.3.2-62, `LOAD-OVERLAP`, or `RUN-CONFLICT` where the run gives their keys |
| a decision that acts on a pinned outcome before the day it shows | the decision dated on that day or later, or the outcome supposed in its own rule (`as if {sample …}`) | manual | none known | 2.3.2-63, 2.3.2-73, `RUN-FUTURE` |
| a pin, a `given`, a scenario's row or a rule that gives a value its item can't hold: `with n = 4.5` on an `int`, a key outside its index | a value of the item's type | manual | none known | 2.3.2-10, `RUN-NOT-INT`, `RUN-KEY`; `LOAD-UNIT` where load sees it |
| a `solve` whose bracket holds a name, or whose step is finer than the money's minor unit: `in [low, 9]`, `to 0.001 PLN` | literals in the bracket; a step of the minor unit or more | manual | none known | 2.3.2-10, `LOAD-KEY`, `LOAD-PRECISION` |
| `x in [a, b]` with a member x can't be compared with (an `int` beside a money) | members of x's unit | manual | none known | 2.3.2-12, `LOAD-UNIT` |
| a key past its index's end tested against `none`: `nx + 1 == none` | a test on the key itself, before it is used | manual | none known | 2.3.2-10, `RUN-KEY` |
| a movement named by a key its stepped range lacks, `pay[0.50 PLN]` over `0 PLN .. 2 PLN step 1 PLN`, whose balance was 0.00 | a key the range has | manual | none known | 2.3.2-5, `RUN-KEY` |
| a move keyed by a decision's movements whose own day or list needs what the decision books, which booked nothing and said nothing | a day that comes from the movement's day, `on l.day`; what depends on the amount goes in `when` or the leg's `where` | manual | none known | 2.3.2-67, `RUN-ORDER` |
| `pow(x, h)` with h not whole and no `to`, where the root happened to be exact: `pow(four, half)` | `pow(x, h) to u`, u the step of the answer: `pow(four, half) to 1` | manual | none known | 2.3.2-7, 2.3.2-83, `RUN-DOMAIN` |
| `crps` with a negative weight, or weights that sum to 0 | weights that are chances | manual | none known | 2.3.2-9, `RUN-WEIGHTS` |

**Read otherwise now, with no refusal to point at the line**

| 2.3.1 text | 2.3.2 form | Class | Reaches | Record |
|---|---|---|---|---|
| a bare 1 or −1 beside a `num %`, meant as 1 %: `1 + rise`, `rise < 1`, `if c then 1 + rise else 1` | `1 %`; a bare 1 there is now 100 %, so `1 + rise` with `rise` 4.1 % is 104.1 %, not 5.1 % | manual | none of the models | 2.3.2-4 |
| a fraction written for a percentage in a record's field, a pin of a field, a pin by an `if`, a scenario's row of a record, a band over or of a `num %`, a `num %/year` field or a parameter of a `dist %`: `(r: 0.104)`, `normal(0.04, 0.09)` | the figure in per cent, `(r: 10.4)`, `normal(4, 9)`, or with its unit, `10.4 %`; 0.104 is now 0.104 %, where 2.3.1 read 10.4 % | manual | none of the models | 2.3.2-46 |
| `solve … to 1` over a `num %`, the step meant as 100 % | `to 100 %`; a bare step is now 1 % | manual | none known | 2.3.2-19 |
| `min`, `max` or an `if` of a `num %` and a plain `num`, rounded: `round(min(p, n), 1, half-up)` | the step written with its unit, `1 %`; the result is a plain number, so a step 1 is the whole | manual | none known | 2.3.2-41 |
| `n in [a, b]` where a member equals n under another type's name (an `int` 1 beside a `num` 1), `false` before | nothing where equality was meant, since it is `true` now; else a test that names the difference | manual | none known | 2.3.2-12 |
| rows of a range keyed by money, read by a `num PLN` key, that relied on the `*` row | the row the key should take; the key now takes the row of the member it equals | manual | none known | 2.3.2-5 |
| one `wording D` inside another, the inner meant to replace the outer | the inner one alone; now the row must be in force by both days | manual | none known | 2.3.2-16 |
| on an ask in a scenario, a pin whose value the scenario changes: `with fee = other`, meant as the base's `other` | the base's value written as a literal; the pin is now read in the scenario | manual | none known | 2.3.2-14, 2.3.2-15 |
| a script that reads printed lines | the new forms: `RUN-COURSES` for some of `LOAD-RANDOM`, `RUN-NONE` for `RUN-DOMAIN` on an attribute of a movement that doesn't exist; `(exact; 4 courses; horizon D)` and `(200 paths; horizon D)` after an answer about chance; `%` in a record's field and in a range's key, `fac[2 %]` | manual | scripts | 2.3.2-23, 2.3.2-24, 2.3.2-26, 2.3.2-47, 2.3.2-81 |

## 2.3.2 → 2.4

The kind of a planned payment says one of three words, and none is assumed (L §5.7, §5.14; issue #305):

- `owed`: what is owed until it is paid, such as wages, rents and debts. Once the bank is read past its day and no row pays it, it is not said to have moved, and a number that rests on it is a range with a question.
- `expected`: what is over once the bank lists its day without it.
- `maybe`: what may never come.

The script writes `expected` everywhere a word was missing or was `certain`, so that no number moves. It can't know what is owed: **look at each kind once, and change it to `owed` where it is.**

**How to run the script**, `move_words.py` (the standard library alone; `--help` says the rest). Give it every file that is read together:

```sh
python3 -I -B move_words.py --check PATH...              # says what it would do, writes nothing
python3 -I -B move_words.py PATH...                      # does it; a second run changes nothing
python3 -I -B move_words.py --back-pay kinds.tsv PATH... # lists the kinds a stored answer asks back pay for: look at these first
```

What it can't move it names, a line each. A joint model's pins need refcore of 2.4 (`--refcore DIR`).

| 2.3.2 text | 2.4 form | Class | Reaches | Record |
|---|---|---|---|---|
| `kind K: event certain`, `kind K: P certain` | `expected` for `certain`; `owed` where it is owed | automatic; `owed` by the writer | most texts with moves | `LOAD-KIND` |
| `kind K: event uncertain`, `kind K: P uncertain` | `maybe` for `uncertain` | automatic | the household; a Monte Carlo scenario | `LOAD-KIND` |
| a move on `transfers`, or on a kind of it that states no word | a kind that says one: `kind planned: transfers expected` and `move rent: planned`, or `expected` on the move's own kind; a kind only rows use needs none | automatic; `owed` or `maybe` by the writer | most texts with moves | `LOAD-KIND` |
| `with uncertain`, and the register's `uncertain:` | the same | none | none | L §5.14 |
| a declaration of `said`, a built-in id now | another name, `was_said`, with its uses | automatic | probe REC-04 | L §2.2 |
| a late version that changes a payment already due, with nothing that settles it: `HOLE-CHANGED` before | the same text answers: the payment asks for the new sum on its own day. Where the back pay has a day of its own, a move over `adjustments` with `fulfils a`; where none is due, one with no legs | manual: decide which it is | the household's changes 3 and 4 | L §5.14.3, §6.2 |
| a move over `adjustments` with `fulfils a` | the same form; it now says on which day the change is settled, the changed payment's own word counts, and what the change takes off takes first what hadn't moved yet | none | the household's changes 3 and 4 | L §5.14.3 |
| a row that names an adjustment | the same; it is read as naming the changed payment | none | tests | L §5.14.3 |
| a row that pays an instance, of another sum, day or place | the same; the row counts, and what is short of an `owed` payment is asked for | none | statements with links | L §5.19 |
| a plan's amount or a leg below 0, `RUN-NEG` before | the same text answers: it counts as 0 and says so (`counted as 0:`). Where money should run the other way, a second move | manual | probes | L §5.14.3 |
| a row or a reading dated on or after the cut, unused before | the same; it counts once it is known | none | statements read on their last day | L §4.5 |
| a plain `bal(x, d) from t` in an ask, as known on t before | the same reads what is known at the ask's cut; `as known t` gives the forecast as it stood | manual, where the old view was meant | asks of a past forecast | L §5.14.1 |
| `observed(m[k])` of a payment nobody has seen | `none` while the payment counts as planned; ranges once it isn't said | manual: a `!= none` test may now meet a range | defs over `observed` | L §5.19 |
| a script that reads printed lines | a range, `LO .. HI UNIT ?"…" (…)`; the lines `not said:`, `untold day:`, `said:`, `named:`, `counted as 0:`, and `unfulfilled:` with a sum; `open:` and `adjustment:` are gone; the ledger's `partly fulfilled` is `short` | manual | callers | L §8.1, §8.2; E §6.3 |
| the pin of a joint model's member whose text changed | the hash of its new text | automatic | joint models | L §2.6 |
