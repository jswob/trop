# The Tally engine's architecture

The map of `engine/crates/`, for the owner, who audits the engine through this page, each
file's `//!` header and the trace from code to spec (`engine/tools/trace --map`). It names
modules and never links them. Written at milestone S (2026-11-02), brought to M0
(2026-11-05), to M1 (2026-11-11), to M2 (2026-11-15), to tally 2.2's nine cuts
(2026-11-18), to M3 (2026-11-19), to tally 2.3's windows (2026-11-22), to M4 (2026-11-23),
to M6 (2026-12-22, built before M5) and to M4p, the performance run (2026-12-22); updated only
at a milestone (R-119). The spec is the authority: L is `spec/LANGUAGE.md`, E `spec/ENGINE.md`,
P `spec/PERFORMANCE.md`. The twin of each file, refcore's file and functions it mirrors, is on
its header's `Twin:` line; the load tables below repeat the main ones.

## Bird's-eye view

The engine is a pure function. A reality (Tally text files) and a request go in, as bytes;
the printed answer comes out, the same bytes refcore prints (DONE gate 10). Think of it as
a compiler and an interpreter in one, with one twist: time. Every value is read "as known
at a cut, under the law of a law date", and the world moves day by day.

A run is a pipeline:

1. **read** the files, in the order of their full paths;
2. **split** them into lines and read each file's header first: is this one model, a model
   with scenarios (each loads as its own *world*), or a *joint model* whose `use` lines name
   member models (each found, pinned by a hash and loaded alone, then merged);
3. **parse** each file into a tree (`syntax`);
4. **load** the trees into one resolved, checked reality (`load` building `model`): names,
   units, kinds, indexes, versions, declarations, rows, then **the checker**, which types
   every expression and records who reads what, then the checks over that graph. A load
   refusal is printed and the run stops; in a reality with scenarios, a scenario's refusal
   stops only that scenario;
5. **answer** each ask (`ask`), which pulls values on demand: the evaluator (`eval`)
   computes def cells into the memo, reads inputs through the read rule (`read`), and asks
   the walk (`walk`) for balances, flows, values and projections; the walk books legs,
   observations and readings (`book`); numbers are exact (`num`); a missing fact is a hole
   (`hole`). Every value is computed in a *context*: a law date, a cut, the pins in force,
   the world the ask is in and, for an ask over axes, one combination of their options;
6. **print** the lines, the register under each, then the warnings.

That pipeline is **the run function** (E §1): the reality's files and a request of asks go
in, the printed lines come out, and nothing is stored; each ask's clocks come from the text,
never from the request. Two more entries stop earlier. **`check`** (`OPERATIONS.md` §2.3)
stops after step 4: it prints `ok`, or what load refused (the base's one refusal, or each
refused scenario's line and each ask refused alone), then load's warnings; it evaluates and
walks nothing. **`reprint`** stops after step 3: it prints each file in the canonical format
(L §2.4), the one spelling every reality has, then the reality's hash, the sha256 of those
texts in path order. A joint model's members are pinned by that hash.

Nothing is computed ahead of a read: an ask reads a def, the def reads a balance, the
balance needs the walk up to its day, the walk needs the plan's amounts, which are defs
again. The memo and the walk's own caches make each piece computed once per context.

**What M0 changed:** at S, load did only what the evaluator needed to run X's base and
answered "not implemented" on any refusal; at M0, load is the whole of L §8.3's catalogue,
in refcore's order, and the parser and the formatter cover all of L §2.

**What M1 changed:** at M0, the run past load was S's. At M1 it answers the household
forecast: the asks of L §5.18 but the random ones (values, `check`, `diff`, `solve`,
`explain`, `inputs-of`, `readers-of`); pins, `as if`, worlds and axes as layers of one
context; the written projections (`bal(x, d) from t`, `value`, `flows`);
decisions in their written order; windows and the calendar built-ins at run; `prorata`.
Between the two, the pre-M1 run gave names one interner and tables typed ids, and split the
longest files along the spec's steps; the map below names the parts.

**What M2 changed:** at M1, the past was what the plan said: records loaded, but a run that
met one stopped "not built". At M2 the engine replays the plan against the records (L §5.19,
E §5, §6): observations are booked at the cut as the past, readings set a place's balance at
their instants (an anchor or a pad), a movement written on two statements counts once
(`same`), `bal(x, d) modelled` gives the model's own account of the days the statements
cover, and the residual ledger lines the two up, with `residuals` asks. Prices and figures
are read from records; a `partial` line names the holes its value is linear in; `mean`, `share`
and `quantile` take `for`; `explain` follows a def the walk reads. Last came fence F6: a
projection's walk read again through a later day is continued instead of walked again,
within one timeline (forks across timelines wait for issue #188, at M5b).

**What M3 changed:** at M2, the library had one entry for the command line, one for each
fence's twin and one for the planted fault, and the request carried the pin and the walk's
days beside the asks. At M3 the run function is the library's one entry and
the command line's (`run`, with `run_with_how` as the one hook of the equivalence tests), the
request is the asks alone, and `check` is the third operation beside `run` and `reprint`. A
member's ask (`a.q`) is answered at run, by the member alone. Load refuses three more texts it
used to let through to a crash or a wrong answer (a diff's axes over both its worlds, a move's
key that reads a law-dated fact before its `at`, a scenario over a refused one), and reads a
key's `where` at its tuple's `at` where the spec says so. Three long kernel files were split
along the spec's steps, and #192's backlog of M2 review notes was checked against the code.

**What M4 changed:** at M3, the law's own forms ran as far as household X needed them. At M4
the engine runs the law that households C and D are written in, each of their law parts in
full: `accrue` (interest over a span of days), a pin formed for each binding tuple whose
value names several bindings, a `check` of two keys that prints how far apart they are,
`argmax` over two bindings returning a pair, a bare figure in a pin read as the same figure
in a row, and `explain` of a def that reads a decision's `flows` or `count`. Most of the
other law forms (`beats`, `given`, Kleene logic, rounding, currencies, calendars) already
answered as refcore does; M4 proved it on BUILD-ORDER's 77 checks (one, a path's ask, held
to M7) and the paper check's 52 cells, and fixed the corners where a hole met a refusal.
The other half of M4 was speed: the long walks of X's seven changes (P8-L10) copied each
register, each plan list and each move's whole list at every past day, so three
performance groups now share what they used to copy, and a new fence, F7, reads at a past
day only the instances a read names. The 17 stage runs to 2059 missed their budget at M4 and
waited for M4p (the user's U2; its report, `perf/M4p.md`); P8-L10 is judged on `c1_r2`.

**What M6 changed:** at M4, a value no fraction can write stopped the run "not implemented":
`exp(1)`, a square root of 2, a month's rate taken from a yearly one, the chance that a normal
amount stays under 100. At M6 the text says how fine it wants such a value, `to u`, and the
engine gives it rounded correctly to the step u, every printed digit proven, with a mark that
says how far the figure can stand from the truth: `≈ 1.64872 ± 0.000005`. That covers `exp`,
`ln`, `sqrt` and `pow`; `periodic`, `factor` and `accrue` where the power isn't whole; `cdf`,
`pdf`, `pmf` and `quantile` of a distribution written in the expression; and `crps`, the score
of a forecast, with its `orient` line. A rule's whole value may be a `solve`. `explain` prints
each `to u` step as a line of its own. Load refuses a missing `to u` (`LOAD-TO`) where it can
see that one is needed. BUILD-ORDER's 36 checks are green: one, LH-17, by the text, because
refcore's bounds are false there (#268 item 1). A fact that is itself random still waits for
paths (M7).

## Codemap, by pipeline stage

Paths are under `crates/tally/src/` unless they say otherwise. **K** marks the kernel, the
code DONE gate 8's mutation score covers (`tools/kernel.toml`: `num/`, `read/`, `walk/`,
`book/`, `hole/`). Pre-M1 split `walk/plan.rs` and `walk/reads.rs` into five files; M1 added
three kernel files: `num/split.rs`, `walk/value.rs` and `walk/lows.rs`. M2 added six: three
new (`walk/modelled.rs`, `walk/fork.rs`, `book/same.rs`) and three split off a longer file
along the spec's steps (`walk/move_flows.rs` from `walk/flows.rs`, `walk/readings.rs` from
`walk/day.rs`, `book/ledger_order.rs` from `book/ledger.rs`). M3 added four, each split off a
file past R-127's 1 000 code lines, a pure move with its mutation rows (pick P14):
`walk/instance.rs` and `walk/body.rs` from `walk/plan.rs`, `walk/ends.rs` from `walk/day.rs`,
`book/same_booking.rs` from `book/same.rs`; and one file outside the kernel, `ask/members.rs`.
M4 added one kernel file, `walk/narrow.rs` (fence F7, new), and three outside the kernel:
`eval/rates.rs` (the rate built-ins, split off `eval/builtin.rs` before `accrue` would pass
1 000 lines), `eval/register.rs` (the register, moved out of `eval/state.rs` and shared
instead of copied) and `eval/trace/parts.rs` (what a traced plan pass keeps for each read,
new). M6 added eleven kernel files, all in `num/` and all new: `enclose.rs`, `series.rs`,
`exact.rs`, `real.rs`, `bound.rs`, `normal.rs`, `gamma.rs`, `discrete.rs`, `hull.rs`,
`quantile.rs` and `score.rs`; and five outside the kernel: `eval/trans.rs`, `eval/dists.rs`,
`eval/scores.rs`, `load/stepless.rs`, and `ask/mentions.rs` (split off `ask/answer.rs`). It
changed nothing in `read/`, `walk/` or `book/`.

**The way in.**
- `lib.rs`: the library's face; each module block names its files and its spec section.
  Three entry points for the fuzz targets: `parse` (one file's bytes to trees) and
  `format_file` (one file reprinted) here, `load_report` (load alone) from `api.rs`.
- `api.rs`: the run function (E §1, M3). What goes in is two values. `Files`: the files
  given, the file table where a joint model's members not among them are found (INTERFACE
  §2, §4), and how a `use` line's pin is taken (the canonical text, or `--pin=bytes`).
  `Request`: the asks, and nothing else (each ask's clocks come from the text). Three
  operations take them: `run(files, request)`, with every fence on, the library's one entry;
  `check(files)`, load alone (OPERATIONS §2.3); `reprint`. Each reads, splits, loads the
  reality or its worlds, then answers, prints `check`'s lines or reprints (L §8.3 for which
  refusal prints first). `run_with_how(files, request, how)` is the one hook beside `run`:
  `How` (`eval/state.rs`) says how each ask computes, each fence's form or its plain twin and
  which days the walk steps, and in the `fault-injection` build a planted fault, so gate 5's
  `ENGINE-INVARIANT` fixture has a text that reaches it. The command line and the
  equivalence tests call it; `run` is `run_with_how` with `How::FENCES`. `load_report` (what
  load prints when no ask is answered) is the `load` fuzz target's.
- `oracle.rs`: the walk's day source: the event walk, or every day (the test oracle).
- `counters.rs`: the `--stats` counts, in the `counters` build only (BUILDER §13.2); since M2
  also the walks shared, F6's count.
- `invariant.rs`: E §9 items 3 and 4: a scenario changes nothing before its `from`, and asks
  move no money (each main walk's signature, kept once it is walked and checked again after
  each ask).
- `crates/tally-cli/src/lib.rs`: the `tally` command as a function, `run(args, files)`:
  arguments, paths, exit codes 0/1/2 (INTERFACE §1–§4); it builds `Files` and calls the
  library's `run_with_how`, `check` or `reprint`. `tally check <path>… [--pin=bytes]` exits 0
  only when its first line is `ok`, else 1, and an `--ask` is a usage error, exit 2 (INTERFACE
  §9, pick P3); `tally reprint`, its files named as given and taken by full path (INTERFACE
  §1, issue #60). It re-exports the library, so T's tests can call `run_with_how`; its own
  `run_faulted` (the `fault-injection` build) plants the fault through `How`.
- `crates/tally-cli/src/main.rs`: the binary; the one file that reads files and writes
  output. It also reads a joint model's members from the disk, beside the files it is given,
  round by round (INTERFACE §2): the library never touches the disk.

**Foundations** (`base/`). `code.rs`: the catalogue's 101 codes (L §8's 97 and E §11's
four), one enum. `refusal.rs`: a refusal carries its code, message and place, and its
*reach*: what it names that a later load rule acts on. That is an ask naming a world the run
doesn't load, which is refused alone, or the id an `unknown id` or `ambiguous key` refusal names,
which a scenario's id read outside it renames `LOAD-SCENARIO` (L §6.4). The reach is set where
the refusal is made, so no rule reads it back from the message's words. A member's refusal is
printed `member a: …`. `symbol.rs`: the interner, each distinct name's text kept once as a
small number; nothing is ever ordered by that number. `table.rs`: the one store of items,
`Table<I, T>`: items in the order they were added (the reality's section order), found by
their typed id or their name with a checked lookup, never by indexing.

**Text** (`syntax/`, the lexer-parser area, exception budget 0).
- The parser: `lex.rs` (lines, indent levels, tokens; each token keeps the role the parser
  gave it, for the formatter), `parse.rs` (the cursor over one line; nesting counted to
  L §2.3's depth of 8), `expr.rs` (expressions by precedence climbing: postfixes,
  references, atoms, records, legs, types), `binds.rs` (spans, bindings, `ties by`),
  `calls.rs` (the built-in calls and the reads with clauses: `bal`, `value`, `flows`,
  `covered`, the aggregates, `calendar`, a row's window, `price`), `reads.rs` (`crps`,
  queries, distributions), `ask.rs` (ask lines, pins, `as if`, `solve`), `item.rs` (the
  file: header, sections, a version's items and rows; `as if` nested at most 4 deep),
  `decls.rs` (the declaring sections, `source` to `move`), `tree.rs` (the tree, one type
  per production). The parser reads every form of L §2.3; a text it can't read is a coded
  load refusal (`LOAD-PARSE`, `LOAD-DEPTH`, `LOAD-ASIF`, `LOAD-RESERVED`, …), never a crash.
- The formatter: `canon.rs` (each file reprinted: header first, sections in kind order,
  kinds in tree order, versions last by `known`; the reality's hash), `canon_order.rs` (the
  sort keys: an index's keys in order, keys of different literal kinds by kind first, a
  version's items by target and keys, ties by the canonical line), `spacing.rs` (a line's
  tokens and the spaces between them; numbers in their canonical spelling), `parens.rs` (a
  pair of parentheses stays only where the parse needs it: the section is parsed again
  without it and compared).

**Time** (`time/`). `day.rs`: a checked calendar day. `period.rs`: months, quarters, years,
their steps; `age_months` (since M4 0 in the calendar's last month, where a month further is
no day, #250). `calendar.rs`: business days, and a calendar's `added` days, each a day or a
hole.

**The model** (`model/`): what load leaves. `reality.rs` holds the whole: the namespace,
the `same` pairs, a joint model's members (since M3 each also kept loaded alone, with its
files and scenarios, which answers its asks: `Joint.alone`), the priced places, each place's
balance readings typed at load (`balance_readings`, M3); `ids.rs` the typed ids and
the namespace that gives them (each name with its sort and its id); kinds and things
(`kind.rs`), indexes and versions (`index.rs`, a version's `known` day), keys,
spans and a stepped range's values as keys (`key.rs`), declarations and what versions state
for them (`decl.rs`; since M3 also `PlaceReadings` and `BalanceRow`: a place's `opening` and
`stated` rows with its unit, type, day and edge, every part load has already checked, so the
walk's and the book's reads of a reading have no "not built" arm left: #221), units
(`unit.rs`), static types (`ty.rs`), runtime values (`value.rs`;
a window keeps the read it is the value of, so two reads of one item compare as one value;
since M4 a tuple, `(k1, 1)`, which `argmin` and `argmax` over several bindings return and
which only prints: load refuses one compared, used as a key or held by a def; since M6 a
number may carry a `bound`, the interval its true value lies in, and may be shown as money,
since money itself, whole minor units, can't hold a bound),
the scenarios a reality loads (`world.rs`), and the item graph (`graph.rs`: who reads what,
with how the keys relate; the running reads; the random reads by role; what each projection
leaves out; the decisions' strata; the kinds a binding ranges over).

**Load** (`load/`, E §3.1): see the next section, pass by pass.

**The read rule** (`read/`, K, L §4.6). `rows.rs`: the candidate rows of a read and the one
it takes. `gap.rs`: the gap rule, `none` outside a lifespan, the hole's question. `rules.rs`:
the rule version in force at a law date. `bands.rs`: a band's table and row. A plain scan
of the input's rows: an input's read met again is taken from the memo instead (fence F3,
`eval/memo.rs`).

**The evaluator** (`eval/`, E §3.2), in six parts.
- *The core.* `expr.rs`: one arm per node kind; since M4p a name is looked up by its text once
  in the scope and once in the namespace, which gives the item's id (`Item`). `rules.rs`: a def
  cell, its law date set by `at`, its value from a given or the winning rule (since M4 a `given` row lists its
  `assumed:` and `held:` lines as an input's row does). `memo.rs`: the memo (fence F2), which
  since M4p keeps an input's read too (fence F3). `ids.rs` (M4p): the small numbers the memo
  finds a cell by, one per key, per list of keys and per context (below, "The ideas M4p added").
  `stack.rs`: the outermost reads; past the counted depth a cell waits on the work stack and
  the read is replayed. `state.rs`: the context (law date, cut, walk point, the line's
  `with uncertain`, the layer, the world), scopes (since M4p a variable, `Var`, carries its
  key's number beside its value), the `Engine` of one ask, the walks up to
  a day it keeps, the fences' switches it runs with and, for F6, the projection walks it
  keeps past their reads; since M4 also `given`, the one step every built-in takes for each
  argument in written order (a `none` refuses, a hole waits, a known value runs its own
  check: pick P12). `How` lives here since M3: each fence's form or its twin (since M4 F7's
  `plans` too), the walk's days and the planted fault, which the run function's hook takes
  and load's own evaluations receive too, so a run on a twin uses the twin everywhere (#192
  row 64).
- *Exact functions* (M6; L §5.15, §5.16, §7.3). These files read the arguments, in written
  order and each checked before the next, and the step; `num/` computes. `trans.rs`: `… to u`
  itself, for `exp`, `ln`, `sqrt`, `pow` and the rates, and the same calls without a step where
  their value is exact; a value that isn't is `RUN-DOMAIN … needs to u`. `dists.rs`: `cdf`,
  `pdf`, `pmf` and `quantile` of a distribution written in the expression, its parameters, and
  a `discrete`'s keys. `scores.rs`: `crps`, its forecast read before its outcome.
- *The register* (M4, `register.rs`; L §8.2, E §3.2). What a read met (its entries, the
  versions, scenario facts and rows): `Collected`, moved out of `state.rs`. Each entry's text
  is kept once per run in the run's table (`Entries`), under an id that is never an order: a
  register prints its entries sorted by their text (`Entries::sorted`). A register's ids are
  one sorted list that registers equal to it share, so a merge keeps or takes a list where
  one holds the other and makes one new list otherwise; the deciding entries (pins, `pin
  met`, assumptions) are a second list beside it. Before M4 every register was copied at
  every merge, which grew with the square of a long walk's horizon (P8-L10). Since M4p a few
  ids go into a long list with the runs around them copied whole (`with`), never id by id.
- *The context's layers* (E §3.2, §3.3; L §5.5, §5.11, §5.18, §6.4). `context.rs`: a layer,
  the pins, wording pins and axis options in force, interned as one small id, and trimmed
  for each def to what it can depend on, but for a def keyed by a movement, which keeps every
  axis and pin of its context (`trimmed`, `keyed_by_movement`). Since M6 a step's pin of a
  `solve` is trimmed away too where the def reads the solved item only inside a `solve` of its
  own for it (`reads_past_solves`, `solved_only`), so a chain of `solve`s computes each link
  once (below, "The ideas M6 added"); and the layers are a map by number, a freed one gone from
  it, so the end of a scope compares its own layer alone with the open ones (`free_layers`) and
  a recurrence under a `solve`'s pin costs what its length does. `pins.rs`: `as if` and an
  ask's `with` applied, each pin's keys, date and value, and the `pinned:` lines. Since M4 a
  pin is formed per binding tuple whatever its value names (several bindings, an aggregate's
  bound variable, a walk's read), its `for` list in refcore's walk order (`bindings.rs`
  `walk_order`); and a bare literal in a pin is read exactly as the same literal written in
  a row of its target (`written_typed`, `pinned_key`; pick P16): a key of its index, a year,
  a figure on `num %` or `num %/year` taken as hundredths, and refused (`LOAD-KEY`,
  `LOAD-UNIT`) where a row would be.
  `timelines.rs`: one timeline per cut, world and pin set the moves reach, parked and swapped
  at a scope's edge with the projection walks and, since M4p, the plans it keeps; and
  `move_ask_cut`, the one place an ask's cut moves (`with known`), which lets go of the memo,
  the walks and the plans, so nothing kept outlives the cut it was read under (#271).
  `srows.rs`: a scenario's expression
  row at run, the base's items it names read in the base.
  `solve.rs`: `solve`'s exact bisection on its grid, each step a pin layer freed after it;
  since the gate's fix its centre a + u/2 is exact, a money e there may hold part of a minor
  unit, and only the answer is on the grid (L §5.18 step 3; pick P36). Since M6 `rules.rs`
  calls it for a rule whose whole value is a `solve`, its answer in the def's type.
- *Reads and keys.* `read.rs`: an input read, the row the read rule takes and its value with
  its register entries, `last` and `since`; since M4p `kept_id` says which reads the memo may
  keep, every other one computed each time. `keys.rs`: a read's keys, each made a key of its
  position's index, kind, axis, list or range, and checked against what the cut and the
  world see; since M4p a read whose keys are all variables takes the numbers they were bound
  with (`bound_keys`), so nothing is made or checked twice;
  since M6 also `held_key`: a def or a pin of type `key IDX` that works out a value
  outside its index is `RUN-KEY` where the value is given, not where it is used (#275).
  `convert.rs`: a row's value converted to its target's type; since M6 also `int_given`, the
  one place where a value an expression works out is given to an `int`, by a rule, a pin, a
  scenario's row, a band's argument or row, an attribute or a record's field: a whole number is
  that int, any other is `RUN-NOT-INT` (P41, P42). `ranges.rs`: a binding's stepped ranges of
  numbers, money or days, counted against the key limit before a value is built; since M6 a
  member of a range whose start or step is approximate carries their bound as a value, while
  which members there are, a member as a key and its label go by the stated number (P43).
  `bindings.rs`: what a binding ranges over (an index's keys the cut sees, a key list's, a
  kind's things alive on a day or over a span); since M4 also the order a pin's bindings print
  in (`walk_order`) and `none_here`, the `RUN-NONE` line that names the read that gave the
  `none` (`rate[k2] is none here: aggregate`, L §8.4's bare words; picks P3, P29). `years.rs`: a
  four-digit figure the checker read as a year, met at run as that year. `windows.rs`: a day not
  yet known (a window, two days) and `READERS`, the one closed table of the readers that take
  it, each by its class (by the ends, by order, a value every combination of ends agrees on, a
  def's `at`, a print, a `with` pin); each reader's site asks the table (`listed`), and every
  other read is `HOLE-IMPRECISE` (`unlisted`). No number is a range. A window a read gives
  carries its unknown day, named by that read, for the register's `unknown day:`.
- *Operations.* `arith.rs` (arithmetic and units at run; since M6 `measured`, a number or money
  with its bound and unit as the walk multiplies or orders it, and `stated`, a member without
  its bound as a key or a label reads it), `time_arith.rs` (date, period and
  key arithmetic: a day moved by days or a duration, a period by its periods, a key by
  positions, and the difference of two; split from `arith.rs` at M2), `aggregate.rs` (`sum`,
  `count`, `any`, `all`, the unknown members a hole `where` makes; since M4p its loop holds one
  scope and puts each value in place of the last, `Walk::bind`; a `min` of a projection
  over days handed to the range minimum, `walk/projection.rs`'s `range_minimum`, and read
  term by term where that leaves it), `queries.rs` (`mean`,
  `share` and `quantile` over keys with `for`: the exact average, the exact fraction, the
  type-1 quantile), `extremes.rs` (`min` to `last`, and the `ties by` that breaks a tie),
  `band.rs` (bands), `builtin.rs` (the built-ins' dispatch and the number built-ins; since
  M3 `unit(x)` at run: a place's unit as a key, `currencies` for a currency, L §5.10),
  `rates.rs` (M4, split off `builtin.rs`: `periodic`, `factor` and `accrue`, a rate carried
  through a period or a span of days by a compounding code, exact where the power is an
  integer, otherwise rounded by `trans.rs` under a `to u`), `dates.rs` (the date built-ins,
  dispatched on `READERS`), `business.rs` (the calendar built-ins, off that list: business days,
  rolls, a period's n-th last; a shift that may pass the calendar's edge reads it once per
  law-date class of its rows, not day by day, where no hole is on the way; a calendar read at a
  day the line doesn't know waits, so its hole stands: P13), `prorata.rs` (`prorata`'s reading;
  each share from `num/split.rs`; money by its type, with a bound or without, and since M6 the
  last share under `rest last` keeps the total's bound), `ty.rs` (a sample of a read's class,
  made without reading, for a `partial` line's coefficient and `unit(x)`'s operand; an empty
  sum's 0 and a bare figure
  in an `if`'s branch take the type load's checker gave them instead, since the gate's fix: pick
  P36), `partial.rs` (a `partial` ask line: when its value is a hole, the known part and each
  named hole's coefficient, carried through sums, differences, products and quotients by known
  numbers, `sum` and a balance; any other operation makes it a plain hole naming every hole, L
  §5.18).
- *Explanation.* `trace.rs`: the derivation `explain` prints, recorded while the value's
  cone is evaluated again with tracing on (E §10). Since M4 a read of a decision's `flows`
  or `count` prints, under its node, the runs that decided it, each read again where it ran
  (`walk/body.rs` `trace_counted`, `trace_ran`); and `trace/parts.rs` (new) keeps a traced
  plan pass's reads in parts, one per instance and cut, so a read that counts an instance
  takes that instance's part where it reads and no other: the one read set of picks P20 and
  P22 (below, "The ideas M4 added"). Since M6 a `to u` step inside an expression is a node of
  its own, with what it read under it.

**Holes** (`hole/`, K, L §8.1). `questions.rs`: a hole is its set of questions, each with the
unknown days it carries; the one per-operator rule. Holes are built only here (R-116). Since
M6 a question is made once and shared by every hole it spreads to, never copied: one ask over
hundreds of cohorts fell from 9.7 GB to 0.6 GB.

**Numbers** (`num/`, K, L §7). `rational.rs`: `Num`, a reduced fraction, small or big, 16
bytes. `small.rs`: the small tier (fence F4). `big.rs`: the big tier, the one file that
names the big-integer crate. `gcd.rs`: Euclid, big by small, Lehmer (fence F4). `money.rs`:
whole minor units, but at `solve`'s centre, the one place an amount holds a fraction of one
(a `Part`, P36). `round.rs`: the seven modes. `text.rs`: literals read and values printed.
`split.rs`: a total split by weights to a step, `prorata`'s three rests; the
largest-remainder split is written here once, for every later split that takes it (R-114).

The real numbers (M6, L §7.3), from the ground up; the ideas behind them are below ("The
ideas M6 added"):
- *The ruler.* `enclose.rs`: a real number held as two whole numbers at a binary scale, one
  at or below it and one at or above it; every operation rounds the low end down and the high
  end up. `series.rs`: `exp`, `ln`, π and the two series the normal and the gamma rest on, each
  a sum cut short with the most the rest can add put on its high end; also the one limit of
  work, `MOST_WORK`. `exact.rs`: a power that is a fraction after all (the root of 9/4), found
  exactly.
- *The value.* `real.rs`: `Real`, a value kept as its formula (`exp` of this, `cdf` of that,
  times a, plus b), and its rounding to a step: ever finer enclosures until both ends round to
  one figure, or the limit is proven.
- *The mark.* `bound.rs`: the interval behind `≈ v ± b`, carried through arithmetic and
  through every function above, and how an interval's end is held.
- *The distributions* (L §5.16). `normal.rs` (normal, lognormal), `gamma.rs` (gamma, Poisson)
  and `discrete.rs` (binomial, negative binomial, exact fractions) compute; uniform and
  exponential are one-line formulas. `hull.rs` is their one entry, `Law`: a family and a
  reading of it, its value at a point, and where its least and greatest values stand when an
  argument is only known to an interval. `quantile.rs`: the least x whose `cdf` reaches a
  level, by a formula where there is one, else by a search, proven by the `cdf` on both sides.
- *The scores* (L §5.15). `score.rs`: `crps` of a normal forecast, and of a sample with
  weights or without.

**The walk** (`walk/`, K, E §4).
- *The plan pass* (E §4.1). `plan.rs`: the pass itself, each move's instances made over
  its binding tuples, dated at the cut, valued at their booking cut, classified (past, plan,
  hole, uncertain) or refused; invariant 5 across asks. The one place a window meets the walk:
  `inst_parts` makes a day that is a window a hole day (a one-day window is its day), as
  `tuples.rs` `move_law` makes an `at` that gives a window a hole law date; past them,
  nothing knows a window. `instance.rs` (split from `plan.rs` at M3): an instance, its day,
  legs, existence and status, its place in the movement order (day, stratum, move, keys),
  the amount a booked plan gives again. `body.rs` (split from `plan.rs` at M3): an
  instance's body (existence, legs, attributes, period, what it fulfils) read with its law
  date in one frame (`law_and_day`); an attribute typed `int` takes a whole number (M6,
  `convert.rs` `int_given`). Since M4 a move's list is made once per cut and shared
  (`Rc`), never copied, by the walks that read it (G6a), and its loop body is one step,
  `tuple_instance`, which F7's narrow reads take too. `tuples.rs`: a move's binding tuples,
  bound depth first at its law date;
  since M3 a key whose `where` reads a law-dated fact while the move's `at` still needs that
  key waits, and is read at its tuple's own `at` once the tuple has one (L §4.3, picks P30,
  P31). `legs.rs`: each leg's two places, its day (its
  instance's) and its amount as a quantity of its unit.
- *The cut's plan* (M4p, `window.rs`; E §4.1, §4.3). `CutPlan`: every move's instances at one
  cut in the movement order, with what each hands a walk (the refusals and holes, the marks,
  what decided that a movement doesn't count, the days left out), made once for each cut and set
  of moves left out (and, for a walk up to a day, that day), and kept by the timeline. `take_plan` puts on a walk's agenda the acts of
  the walk's own days, a projection's window or the main walk's whole run, by one function; the
  instances and their legs were `agenda.rs`'s to put before.
- *The day walk* (E §4.2). `agenda.rs`: the plan pass (`plan_walk`) and the acts it hands the
  day walk, each at its point: the plan's from `window.rs`, the readings, observations and
  adjustments its own; the next day to step (fence F1: only days with an act).
  Since M4 a walk holds each plan instance as a handle into the shared list (`Planned`), not
  a copy; since M4p those handles are in the plan it shares, and only a decision's instances,
  due and run, are the walk's own.
  `point.rs`: a point of the walk's order (day, step, stratum, rank, instance; since M3 an
  unordered cycle's instances each at its own point after the act's, as E §4.2 step 3 says).
  `day.rs`: one day: acts in order, legs booked at both ends, the close with invariants 1, 2
  and 6; in the `fault-injection` build, the planted fault. `ends.rs` (split from `day.rs` at
  M3): a leg's ends that a refusal, a hole or a lifespan keeps at each place it names, until
  the place's next reading (E §4.2 step 5). `readings.rs` (split from `day.rs` at M2): a
  reading applied at its instant (the day's start or end), as an anchor where a statement
  covers the day or a pad (a movement of the built-in place `pads`) where none does; and the
  sign rule's groups: the places a batch of legs touches tested together, a refused leg
  taken back at both its ends (E §4.2, §6.1; L §5.10). `order.rs`: a day's decisions, each
  run at its point against the balances as they stand, in their order: strata, `before` and
  `after`, `ties by` (since M6 exact money and money with a bound compare by value), a cycle no
  written order breaks refused.
  `state.rs`: each place's log of entries and the state after each; the monthly checkpoints
  (P §2.4).
- *The reads.* `reads.rs`: `bal` (plain, running, `with uncertain`) with its register, and
  the walk up to a day that a decision's leg read needs while the main walk is still being
  computed; since M4, under `explain`, a written projection the walk refuses is a balance
  node with the runs that led to the refusal (`trace_refused_proj`, P31). `flows.rs`: `flows`
  of a place. `move_flows.rs` (split from `flows.rs` at M2): `flows` of a move: its
  movements dated in a span, a decision's as the walk ran it (`decision_runs`, which M4's
  `explain` reads again), a modelled-past instance counted by the observations that stand in
  for it, the settlements of its adjustments, a leg the walk refused; at a past cut, through
  F7, only the instances the span counts. `modelled.rs`: `bal(x, d) modelled`, the
  model's own balance of the days a statement covers: x's last reading before d, plus every
  booked movement since, with the modelled-past instances in place of the observations
  (E §6.2); never booked. `value.rs`: `value(x, d) in CUR [by p]`, a place's positions at
  the end of a day, each at its price, a price read from a record's field included; nothing in
  it rounds, so since M6 the worth keeps the bound of a price, a rate or a `priced` value.
- *The written projection* (E §4.3). `projection.rs`: `bal(x, d) from t`, a walk of its own
  from day t without its holder's dependents; and the `min` of it over a range of days
  (`min(bal(x, d) from t for d in a .. b step 1 day)`), its shape recognised by
  `lowest_shape` and read as one range minimum by `range_minimum`, from F5 or one walk read
  day by day. `lows.rs`: fence F5, the same answers in the common case (no decision the
  projection counts) read from running sums of x's counted plan legs kept in a tree; since M2 only
  where no number on the way can pass the digit cap, the walk answering otherwise.
  `fork.rs`: fence F6 (M2): a timeline keeps its last four projection walks past their
  reads; a read of the same projection through a later day continues the kept walk from
  where it stood, if both hold one plan of the cut (until M4p their acts were compared, day by
  day), and walks anew otherwise; since M3 it also holds the month-end horizon a kept walk plans to
  (`planned_through`) and counts a read served from a kept walk's log as a walk shared
  (P §1.1). The twin, `Forks::Off`, gives every read a walk of its own, planned through that
  read's day (P §2.5); since M4 `planned_through` is the twin's, in `projection.rs` (#238
  A-2), so the twin stands alone.
- *The narrow reads* (M4, `narrow.rs`, fence F7; E §5 step 1, E §4.1; P8-L10). Every day
  before the ask's cut K is a booking cut, and a read made there of a move's `flows`, of an
  adjustment's measure or of the tuples a link judges used to build the move's whole list at
  that cut, out to the horizon. `narrow.rs` builds only what the read names: the instances in
  the span (`flows_instances`), the instances dated before the cut that an adjustment measures
  (`measured_list`), and the move's tuples once per (move, cut) (`kept_tuple`), each instance
  by the list's own step, so it gets what the list would give it. Where an instance it skips
  could stop the whole list, or under `explain` and `inputs-of`, it reads the whole list
  (below, Fences).

**The book** (`book/`, K, E §5, §6). `observe.rs`: observations the cut sees (each row's latest
restatement, a scenario's first), coverage, links to the instances they fulfil.
`reading.rs`: `opening` and `stated` readings, the anchor and the pad; `last` and `since`
of a reading; since M3 read from load's typed table (`model/decl.rs` `PlaceReadings`).
`adjust.rs`: a booked instance measured again at each later version; one that touches a
hole-day or hole-`at` instance's read set makes an adjustment whose existence is that hole
(`measure_hole_day`, `law_hole_adjustments`); since M4 the instances it measures at a past
cut come from F7's `measured_list`. `settle.rs`: settlements and waivers.
`members.rs`: movements as values in bindings (a decision's movements, the pads); a leg read
by name; `o.fulfils` (`fulfils_of`), since tally 2.3.1 the name alone; a
binding over a kind with decision members (`decided_members`), which `count(m in transfers
over …)` reads and, under `explain`, prints with the runs that decided it. A hole-day
instance is never waited for: a hole-day decision is a member of a binding over its kind,
with its hole (`hole_day_member`), and a leg of it reads as that hole, through the binding as
by its name; so does a leg a later version changes (`changed_leg`).
`same.rs` (M2): movements stated `same`, one movement on two statements: counted and bound
once, each end booked once, the two rows' disagreement a `HOLE-SAME` naming both; a line
between two observed rows held at every cut that sees both; `RUN-RECORD` for a `same` side
that doesn't exist and for two rows of one transfer left unjoined; `observed(m[k])`; one
line in the ledger (L §5.19, §6.1; E §6.3). `same_booking.rs` (split from `same.rs` at
M3): the walk's side of it, each end of a leg stated `same` booked once, by the group's
latest member in the day's order, waiting for a decision's point where a member is one, or
the members' `HOLE-SAME` where they disagree.
`ledger.rs`: the residual ledger in full: for each instance, adjustment and balance at a
place over a span, the model's figure against the observed one, and `unexplained` for what
no plan explains (E §6.3); a hole-day instance that observations fulfil is matched once, on
the last of their days (`last_fulfilled`). `ledger_order.rs` (split from `ledger.rs` at
M2): its groups (a month and a move, a field's value under `by f`, `unexplained`, `?`),
their totals and their order.

**The asks** (`ask/`, L §5.18).
- `answer.rs`: each ask's cut, law date and `with` pins (formed per binding tuple where the
  ask's own `for` names them), its binding tuples, its lines' values (a `partial` line's
  too), `check` or `solve`, and each line's register; `REQ-ASK` for an ask no world has.
  Since M3 the run's asks are first laid out as turns in the run's order, and `REQ-CLOCK`
  (an ask's `as known` after the model's `on`, E §11) is checked once over all of them,
  members' asks and both sides of a diff included, before any ask is answered: the request
  is refused whole, never one ask. Since M6 `oriented` prints an ask's `orient` line under
  every answer of every form of ask, a hole and a refusal included.
- `mentions.rs` (M6, split off `answer.rs`): which variables a clause or a pin of an ask may
  name, so whether it is formed once or for each binding tuple.
- `worlds.rs`: the asks of a reality with scenarios: each ask in the world it names (`in s`,
  `diff … in s against b`, a `{scenario s}` pin); each refused scenario's line first, the
  worlds' warnings merged. `check`'s lines too (M3, OPERATIONS §2.3): `ok`, or each refused
  scenario's line in its file's full-path order, then each ask refused alone by id, file and
  line, then the warnings (picks P4, P5, P12, P13). A `diff` whose two worlds' axes together
  pass 64 combinations is now load's (`load/worlds.rs`), refused whatever is asked. Since
  M4 `REQ-CLOCK` is checked here, turn by turn in the run's order (`req_clocks`,
  `req_clock_turn`, moved from `answer.rs`), so no member runs alone after a turn that
  refuses the request (#238's G3 fix review N3 to N5).
- `members.rs` (M3): a member's ask at run, `a.q` or `a.b.q` (L §6.1, OPERATIONS §2.1),
  answered by the member alone under its prefix: a plain ask of the member's base in the
  member's own world, any other (one of its scenarios, or in one) by a run of the member alone
  with all its files, printed at its turn. A member is found by a loop over the aliases,
  never by recursion (R-16). A joint model's own asks that read a member's items are M5c's.
- `axes.rs`: an ask's fan-out over the axes it reaches: every combination of their options
  evaluated, the combinations that give one result printed as one line, each line a product
  of options (`*` for an axis whose every option gives it). Since M6 each combination's line
  is read in its own scope, for a range's member may have a bound in one and none in another.
- `check.rs`: `check e == f`: `ok`, or `differs` with both sides and the difference. Since
  M4 two sides that load typed as keys of one index (`Reality::keyed_checks`, filled by
  `load/check.rs` from the sides' static types, as refcore decides it; an open index left
  out, L §5.6) differ by their positions or periods; a `none` side prints no difference.
- `diff.rs`: a `diff` ask's lines, key by key changed, added, removed or unchanged.
- `explain.rs`: `explain`'s derivation, `inputs-of`'s rows with their sources,
  `readers-of`'s readers; it dispatches `explain`'s other forms to `walked.rs` (a balance, a
  projection; a balance's last reading, its pads and anchors), `instance.rs` (a
  movement instance: class, day, booking cut, legs, a decision's walk point and reads,
  adjustments) and `walkbound.rs` (M2: a def the walk reads, explained at each walk point
  where a decision read it, E §10).
- `register.rs`: the register under a line (since M4 its entries sorted through the run's
  table, `eval/register.rs` `Entries::sorted`), then the warnings; `name_unknown_days`, an
  `unknown day:` line for each unknown day a line's hole carries, by its name, called from
  `answer.rs`, `axes.rs` and `diff.rs`. `residuals.rs`: a `residuals`
  ask's groups and lines, `by f` and over an axis's options.

## Load, pass by pass

Load is a list of steps run in one order, refcore's (`load/steps.rs`, E §3.1 "The order of
the checks"). The order matters as much as the checks: a text with two faults must print the
same first refusal refcore prints, so each step is the twin of a refcore function, met in
the same sequence. Each step reads only what earlier steps built.

**Before load: worlds and members** (E §3.1 step 1).

| Step | Files | refcore twin |
|---|---|---|
| every file split, headers read, by full path | `load/worlds.rs` | `cli.py` `_run_texts`, `run_worlds` |
| a joint model: members found (the files given, then the disk), pinned, each loaded alone as a frame of a worklist, never by recursion | `load/joint.rs` | `joint.py` `split_reality`, `member_texts`, `pin_check`, `member_hash` |
| the members merged: their declarations, shared law, the header's clauses | `load/merge.rs` | `joint.py` `joint_texts`, `collect_decls` |
| each member's lines under its prefix (`a.x` becomes one name), its currencies and calendar | `load/prefixed.rs` | `joint.py` `member_lines`, `drop_blocks`, `dedupe_units`, `rename_tokens`, `rewrite_member_refs` |
| the header's `same` lines of kinds, places and things, grouped and planned as one item each | `load/joins.rs` | `joint.py` `same_joins`, `plan_joins` |
| scenarios: the base alone, then each scenario with the base and its stack (at most 4 deep); a scenario over a refused one refused with it (M3); each scenario's first file kept, for `check`'s order | `load/worlds.rs` | `cli.py` `run_worlds`; `loader.py` `load_texts` |
| a base diff's axes over both its worlds, counted at load whatever is asked (`LOAD-FORKS`, L §5.5; M3) | `load/worlds.rs` | `cli.py` `cross_world_forks` |
| each member kept loaded alone, with its files and scenarios, for its asks (M3) | `load/joint.rs` | the model's `joint_members`; `ask.py` `Asker.member_alone` |

**Passes 1 and 2: what the reality declares** (E §3.1 steps 1–3).

| Step | Files | refcore twin (`loader.py` unless named) |
|---|---|---|
| one model header, one `tally`, the scenarios' `over` | `load/steps.rs`, `model/world.rs` | `Loader.build` pass 1, `scenario_over` |
| the one namespace: the built-in ids (`parties` among them), every section's id once (`LOAD-DUP`, `LOAD-RESERVED`) | `load/names.rs`, `model/ids.rs` | `register_builtins`, `register_names` |
| units and currencies | `load/steps.rs` | `build_units` |
| kinds, subkinds, the prelude | `load/kinds.rs` | `build_kinds` |
| indexes: built-in periods, lists, ranges; then the axes | `load/indexes.rs`, `load/steps.rs` | `build_indexes`, `build_range` |
| versions: spans, `known` days, `moves`, sources | `load/spans.rs` | `model.py` `lit_period`, `lspan_to_span`, `VersionInfo` |
| things entering kinds, with their lifespans | `load/kinds.rs` | `build_entries`, `entry` |
| declarations: inputs, defs, bands, moves, their binds, types and units | `load/decls.rs` | `build_decls` |
| open indexes' keys, then places | `load/indexes.rs`, `load/places.rs` | `prescan_open_keys`, `build_places` |
| a joint model's places stated `same`; keys that are also ids | `load/same.rs`, `load/names.rs` | `joint_sames`, `check_key_ids` |

**Pass 3: what versions state** (E §3.1 step 4).

| Step | Files | refcore twin (`loader.py`) |
|---|---|---|
| rows, givens, band rows, replaced rules, `covers`, gap roles; keys resolved; each place's balance readings typed (M3, `type_readings`) | `load/rows.rs`, `load/keys.rs` | `build_items`, `row_item`, `band_item`, `rule_item`, `resolve_key_literal` |
| observations as real movements, their legs, attributes and what they fulfil | `load/observed.rs` | `obs_item`, `obs_fields`, `check_mv_refs` |
| every row's value converted to its target's type (the conversion is `eval/convert.rs`, which the run shares) | `load/values.rs` | `check_rows` |
| overlaps and `replace`; each observation one movement on a covered day, checked in a scenario only for the rows that stand in its world (M3, pick P19; refcore differs, #232) | `load/overlap.rs` | `check_overlap`, `check_obs` |
| `same` lines of movements, a row of an input refused | `load/same.rs` | `joint_sames`, `sref` |
| scenario rows against `from`; lifespans a scenario changes | `load/scenarios.rs` | `check_scenarios`, `check_scenario_lifespans` |
| band tables whole and in order | `load/bands.rs` | `check_bands` |

**Pass 4: the checker** (E §3.1 step 5). One walk over every expression: the parts clauses
and price clauses first, then one sort at a time (moves, fills, defs, bands, asks), each in
section order, then `prices … by`, the random rows and a scenario's expression rows. Each
expression is **typed** (a static type: money in a currency, a number with a unit, a date, a
key of an index, a record, …) and each **read recorded** as an edge of the item graph, with
how the reader's keys relate to the read's. Types and edges come from the same walk, as in
refcore's `Checker.tc`, so within one item the first refusal is refcore's.

| Part | Files | refcore twin |
|---|---|---|
| the walk, its scopes and variables, edges and marks; bands; asks; prices | `load/check.rs` | `check.py` `Checker.run`, `check_band`, `check_ask`, `check_prices` |
| a def's rules: `when`, the value (since M6 a `solve` too, its type the def's), labels, `beats` (never in a cycle), the key offsets of its arithmetic | `load/defs.rs` | `check.py` `check_def`, `_beats_cycle`, `item_offsets` |
| names and literals | `load/types.rs` | `check.py` `tc`, `t_name`, `keylit` |
| an input, a def, a place or a move read at keys, each key at its position; a postfix's index or field; a prefix that names nothing, a member's ask read as a value | `load/keyed.rs` | `check.py` `read`, `key_pos`, `key_conv`, `t_index`, `t_field` |
| an expression as a load refusal names it | `load/texts.rs` | `check.py` `_txt`; `check3.py` `span_txt` |
| arithmetic and the unit algebra, `if`, `and`, `or`, `not`, aggregates | `load/ops.rs` | `check.py` `_arith`, `fx_check`, `unify`, `t_agg` |
| comparisons with their guards, key-list variables and period literals as keys, membership; since M4 a `check` whose two sides are keys of one index, recorded for its difference (`keyed_checks`, in `load/check.rs`) | `load/compare.rs` | `check.py` `t_cmp`, `kl_value`, `compare`, `t_in`, `_check` |
| built-in calls, bands | `load/calls.rs` | `check.py` `t_call`, `c_*`, `band_call`, `prefixed_call` |
| bindings, a value assigned to a declared type | `load/binds.rs` | `check.py` `bind`, `assign` |
| a move's day, legs and attributes against its kind's, and the place or read each target names | `load/targets.rs` | `check3.py` `m_check_move`, `m_read_target`, `m_place_target`, `m_move_changes` |
| a leg's places, kinds, units and amount | `load/moves.rs` | `check3.py` `m_check_leg` |
| `bal`, `flows`, `gap`, `observed`, projections | `load/reads.rs` | `check3.py` `m_t_bal` and its siblings |
| priced places, `value(x, d) in CUR` | `load/prices.rs` | `check3.py` `m_check_priced`, `m_t_value` |
| fills and `prorata` | `load/fills.rs` | `check2.py` `m_check_fill`, `m_t_prorata` |
| distributions, queries, `crps`, `cdf`/`pdf`/`pmf` | `load/random.rs` | `check2.py` `m_tc_dist`, `m_t_query_random`, `m_check_dist_rows` |
| a function of a distribution that needs `to u` and hasn't one, by the rules of the def it reads (`LOAD-TO`; M6): refused only where no text of the run replaces that distribution | `load/stepless.rs` | none: refcore meets it at run (#268 item 17) |
| `to u`, the transcendental and rate built-ins | `load/exact.rs` | `check2.py` `m_t_to`, `m_c_exp`, … |
| pins, `as if`, an ask's axes; since M4 a pin's bare literal refused where the same literal in a row of its target would be (`LOAD-KEY`, `LOAD-UNIT`; pick P16) | `load/pins.rs`, `load/binds.rs` | `check.py` `pin`, `pin_literal` |
| parts clauses, arrival and leaving rules, stated parts | `load/parts.rs` | `parts.py` `chk_check_parts` and its siblings |
| a scenario's expression rows; which asks a scenario's reality checks | `load/srows.rs` | `check2.py` `m_check_scen_rows`; `check.py` `ask_worlds` |

**Pass 5: the checks over the graph** (E §3.1 steps 6–10), run by `build_graph` in
`load/strata.rs`, in this order, refcore's:

| Check | Files | refcore twin |
|---|---|---|
| same-key cycles, recurrence reads and their guards (`LOAD-CYCLE`, `LOAD-GUARD`) | `load/strata.rs` | `check.py` `check_graph`, `_cycles` |
| law dates (`LOAD-LAWDATE`, `LOAD-LAWPERIOD`) | `load/lawdates.rs` | `check.py` `check_lawdates` |
| an ask's axis combinations, at most 64 (`LOAD-FORKS`) | `load/pins.rs` | `check_graph`'s forks |
| unread items (`WARN-UNREAD`) | `load/strata.rs` | `check_graph`'s end |
| running reads, declared reads, the decisions' reach, walk-bound defs, left-out moves, the strata (`LOAD-READS`, `LOAD-ORDER`) | `load/strata.rs`, `load/parts.rs` | `check3.py` `m_check_moves_graph`, `m_strata`; `parts.py` `chk_parts_walk_bound` |
| an arrival rule's reads of its own day | `load/parts.rs` | `parts.py` `chk_check_arrival_reads` |
| days and periods load sees; periods across keys | `load/across.rs` | `check3.py` `m_check_seen_days`, `m_check_period_keys` |
| moves' law dates; since M3 a move's key whose domain, `on` or span reads a law-dated fact while the move's `at` reads that key (`LOAD-LAWDATE`, #235), and the keys whose `where` waits for the tuple's `at` (`dated_wheres`, P30) | `load/lawdates.rs` | `check3.py` `m_check_move_lawdates`; the key's check has none (refcore stops at run, #235) |
| the random cone, draws, queries, orientation (`LOAD-RANDOM`, `LOAD-ORIENT`, `LOAD-ASKONLY`); projections that reach a random amount | `load/cone.rs`, `load/across.rs` | `check2.py` `m_random_cone`, `m_finish_random`; `check3.py` `m_check_proj_seen` |
| what a scenario's expression row reads (`LOAD-SCENARIO`) | `load/srows.rs` | `check2.py` `m_check_srow_reads` |
| schedules that give no date; a scenario's move before its `from`; a query over paths on a `path p` line | `load/across.rs`, `load/cone.rs` | `moves.py` `m_check_schedule`; none; `eval2.py` `m_path_terms` |

Where the spec and refcore disagreed, the spec won and the engine refuses at load what refcore
refuses later, with another code or not at all (issues #72, #73, #75, and at M1 #130 and
#136): those checks have no twin, or a twin outside refcore's load, and their headers say so.

## The ideas M0 added

- **The symbol table** is the reality's one namespace (`Reality.names`, `model/ids.rs`):
  every id once, each with its sort (input, def, band, place, kind, index, unit, …). A joint
  model's member items enter it under their prefix as one name (`a·x`, printed `a.x`).
  Since pre-M1 each name is interned once (`base/symbol.rs`) and every table is found by a
  typed id of its sort, so an id of one sort can't find an item of another.
- **Spans and versions.** A version states rows for a span of days (`governs`) and is known
  from a day; a row may carry its own span and known date. Load
  resolves every span to days, groups rows by target and keys, and refuses overlaps that no
  `replace` explains. The read rule (`read/`, S's) then picks the row at a read.
- **Worlds.** A reality with scenarios loads several times: the base alone, then each
  scenario with the base's files and the scenarios under it. Each is a full reality. A
  scenario's reality keeps only the asks its world evaluates (L §6.4).
- **Joint models.** A member is a closed model, found by path, pinned by the hash of its
  canonical text, loaded alone first (its own refusals print `member a: …`), then merged
  into the joint model under its prefix. Nesting is a worklist, never recursion (R-16).
- **The item graph** is built by the checker: nodes are items (an input, a def, a band, a
  move, a move's day, a place, an ask, a price, a fill, an axis, a scenario's expression
  row, …), edges are reads with how their keys relate (same key, a shifted key, a computed
  key, …). Every check of pass 5 is a search over it, each an explicit stack.
- **The canonical format** is computed on tokens, as refcore's `canon.py` does: blocks of
  lines reordered by the keys L §2.4 states, each line's tokens respaced, each pair of
  parentheses kept only where taking it out changes the parse.

## The ideas M1 added

- **One context, in layers** (E §3.2, D1-3). What a value depends on beyond its law date and
  cut is one small interned id, a *layer*: the pins in force (`with`, `as if`, `law`,
  `wording`) and the options of the axes it reaches (`eval/context.rs`). Each def keeps
  only the part of a layer it can reach, so a cell that no pin reaches is shared with the
  unpinned run instead of computed again. A layer made for one scope (an `as if`, a step of
  `solve`) is freed at its end.
- **Worlds at run.** The world an ask is in (its scenario stack, or one under it) is part of
  every cell's key and is never trimmed: no value is shared across worlds. `in s`,
  `diff … in s against b` and `as if {scenario s}` read through it (`ask/worlds.rs`,
  `ask/diff.rs`).
- **Timelines.** The walk's state is kept apart per (cut, world, pin set) that the moves
  reach (`eval/timelines.rs`, E §3.3): a pin that changes a plan's amount gets a walk of its
  own; one that doesn't shares the main walk. Moves inside `as if` are computed and never
  booked; each timeline's signature is checked after the asks (E §9 item 4).
- **Fan-out over axes** (`ask/axes.rs`, L §5.5). An ask evaluates every combination of the
  axes it reaches (at most 64, `LOAD-FORKS` at load) and prints one line per distinct
  result, each line naming the options that give it.
- **Windows at run** (`eval/windows.rs`, L §4.4). A day not yet known is a stretch of days.
  Since tally 2.3 only the readers `READERS` lists take it, each at its ends (a comparison
  decided where it holds for every day, a window against its own read one day), and every
  other read is `HOLE-IMPRECISE`; on a move's `on` or `at` it makes a hole day (`walk/plan.rs`).
- **The written projections** (`walk/projection.rs`, E §4.3). `bal(x, d) from t` walks its
  own window from day t, counting what is known on t and leaving out the movements that
  depend on x (listed `left out:`), so a decision never sees its own future. In the common
  case fence F5 (`walk/lows.rs`) answers the same from a tree of running sums (O(log n) per
  read, P8-5); since tally 2.2 the spelled `min` of such a projection over days is read as
  one range minimum (E §4.3).
- **Decisions in their order** (`walk/order.rs`, L §5.14.2). A day's decisions run by
  stratum, then by their written `before` and `after`, then by `ties by`; a cycle that no
  written order breaks is refused. A decision's leg read that needs the walk up to its own
  day, while the main walk is still being computed, gets a walk up to that day of its own
  (`walk/reads.rs`).
- **Provenance.** `explain` evaluates the value's cone again with tracing on and prints the
  derivation (`eval/trace.rs`, `ask/explain.rs`, `ask/walked.rs`, `ask/instance.rs`;
  E §10). `inputs-of` and `readers-of` read the cells' read sets and the item graph.
- **One split** (`num/split.rs`, R-114): `prorata`'s three rests, and the largest-remainder
  split written once for every later split.
- **A planted fault** (`fault-injection` build only): one minor unit added to a day's
  conservation sum, so the `ENGINE-INVARIANT` path has a fixture (gate 5). The feature
  exists only in builds with debug assertions (R-51): a release build with it doesn't
  compile, which `check full`'s `fault-injection-probe` step shows.

## The ideas M2 added

- **The records are the past** (L §5.19, E §5, §6.1). An observation is a real movement with
  its legs, from a bank statement's row. At an ask's cut K a covered day is what the
  statements say: the plan's instance on it is stood in for by the observations that fulfil
  it, a planned amount once booked never changes, and a later version's change (back pay, a
  law changed "as if since January") comes as an adjustment, an ordinary movement
  (`book/observe.rs`, `book/adjust.rs`, `walk/move_flows.rs`).
- **The four clocks** (E §2): S, the first day walked; K, the cut, which hides every
  version, row, record and reading known after it; (K, E], the plan's days; R, the store's
  record time, which the language doesn't have. An ask's `as known D` moves K for that ask.
  "Masking at K" is a property test: a record known after K changes no answer as of K.
- **Readings** (`walk/readings.rs`, `book/reading.rs`; E §4.2, §6.1). A reading states a
  place's balance at an instant. Where a statement covers the day it is an *anchor*: the
  balance is set to it. Where none does, the difference is booked as a *pad*, a movement of
  the built-in place `pads`, so the gap is visible and money is still conserved. The sign
  rule (a place's declared sign, say an account that may not go below zero) is tested on
  each group of legs together.
- **One movement on two statements** (`book/same.rs`, L §5.19, §6.1). A transfer between two
  of the household's accounts appears on both banks' statements; a `same` line says the two
  rows are one movement. It is counted, bound and booked once; where the rows disagree on a
  leg both state, reading it is `HOLE-SAME`, naming both rows.
- **The modelled past and the residual ledger** (`walk/modelled.rs`, `book/ledger.rs`,
  `book/ledger_order.rs`; E §6.2, §6.3). `bal(x, d) modelled` recomputes what the model says
  the covered days would have been, from the last reading before them, and is never booked.
  The residual ledger sets the model's figure against the records line by line (per
  instance, adjustment and balance, grouped by month and move), so a cause the model doesn't
  know about (a bonus, a raise) shows as a difference on the line it touches. The hindcast
  fixtures (`tests/m2/hindcast/`) plant such causes and check they land on their line.
- **Partial answers** (`eval/partial.rs`, L §5.18). A `partial` line whose value is a hole
  prints its known part and how much each named hole adds, where the value is linear in
  them; otherwise the plain hole.
- **Forks within one timeline** (fence F6, `walk/fork.rs`, P §2.5). A decision that reads a
  projection day by day read the same walk again for every day, each from its first day.
  Since tally 2.2 that holds for a `min(bal(konto, d) from t for d in …)` outside the
  recognised shape (another step, a `where`, `ties by`) and under `Lows::Walk`, a `partial`
  line or a traced read; with F5 on, the shape `… for d in a .. b step 1 day` is read as one
  range minimum instead (`aggregate` decides by `lowest_shape` and `reads_lowest`, and
  `range_minimum` reads F5's tree, or one walk day by day where F5 declines). A timeline
  now keeps its last four projection walks; the next read of the same projection through a
  later day continues the kept walk, if both walks hold one plan of the cut, compared whole
  (since M4p; until then their acts were compared on every day already walked). Both take
  their acts from that plan by one function, so on the days walked the acts are the same. On
  X's September replay (P8-14's check) the days
  stepped fell from 9 868 to 1 826, with 534 walks shared and the same bytes. Forks across
  timelines (scenario worlds, axis options, pins, `as known` cuts) aren't built: P §2.5's
  first different day, taken from the plan pass, misses a decision's amount computed in the
  walk (issue #188); they come with P8-10 at M5b.
- **A projection's walk freed at its scope's end** (P §3.5). R7, the prototype's reality,
  runs to 2056 with a monthly rule that reads a projection; keeping each month's walk grew
  memory with the square of the horizon (12.5 GB). Freed at its scope's end, and at most
  four kept for F6, the run to 2056 stays under 4 GB.

## The ideas M3 added

- **The run function** (`api.rs`, E §1). A run is a function of two values, `Files` (the
  bytes, where members are found, how a pin is taken) and `Request` (the asks), to the
  printed lines. Like a compiler, it takes no clock and no setting from outside: S and E come
  from the header, each cut K from its ask, and a clock that contradicts the text is refused
  (`REQ-CLOCK`, E §11). It stores nothing: no file, no cache, no global state; T's
  `m3/purity.py` runs the binary under another time zone, locale, home and working folder and
  checks the bytes and the tree. Every way a test runs the engine on a twin goes through one
  hook, `run_with_how`, so there is one path to keep equal to `run`.
- **`check`** (`api.rs` `check`, `ask/worlds.rs` `check_lines`, OPERATIONS §2.3). The
  conversation's first step: load the reality as `run` would, every ask's own load checks
  included, and say whether it loads, without evaluating anything. It shares load whole with
  `run`, so what `check` accepts `run` loads; what only a value can show (a hole, a per-value
  refusal, a clock) is left to `run`.
- **A member's ask at run** (`ask/members.rs`, L §6.1). A joint model holds its members
  merged under their prefixes, which answers the joint model's own items; a member's own ask
  is answered by the member alone, as if it were run by itself, so joining never changes a
  member's answer. Load therefore keeps each member's own loaded reality beside the merged
  one (`Joint.alone`).
- **Load proves, the run trusts** (#221). Where the walk used to stop "not built" on a
  balance reading whose place, edge or unit it couldn't find, load now hands it a typed table
  (`PlaceReadings`) whose every part load has already checked, so those arms are gone rather
  than guarded.
- **A key's `where` read at its tuple's own law date** (`walk/tuples.rs`, L §4.3, E §4.1
  step 1; picks P30, P31). A move's key may be filtered by a fact that depends on the law
  date, while the law date itself comes from the `at`, which reads that key: the filter
  waits, and is read once the tuple has its `at`, in binding order. Where the `at` can't be
  formed that way (the key's domain itself reads the law-dated fact), load refuses the text
  (`LOAD-LAWDATE`, #235).

## The ideas M4 added

- **A refusal outranks a hole, argument by argument** (pick P12; L §8, "Refusals outrank
  holes"). A built-in such as `accrue`, `round` or `add_business` takes its arguments in
  written order. Each known argument runs its own check at once (a `none`, a monthly rate
  where a yearly one is due, a step of 0, a `never` day); a hole argument only waits. So the
  call is refused when a known argument alone forces a refusal, else it is a hole when an
  argument it reads is one, else it is computed; of two refusals, the first argument's
  prints. Think of a type checker that still rejects `f(?, "text")` when the second argument
  can't be right whatever the first turns out to be. A calendar read at a day the line
  doesn't know isn't a known argument: its hole stands (P13). Refcore returns the hole first
  in every built-in, so its answers are held for #255. Where: `eval/state.rs` `given`, then
  each built-in in `eval/rates.rs`, `eval/dates.rs`, `eval/business.rs`, `eval/builtin.rs`.
- **One read set** (picks P20, P22, P31; L §8.2, E §3.2, §4.2). What `explain` prints and
  `inputs-of` lists for a read of a move's `flows` or `count` is the same set: for each
  instance due at the cell's key and in its span, every read that decided whether it counts
  and how much (each `when` it tested, true or false, and each amount it read), the day that
  put an instance outside the span, and, when the walk refuses an order (`RUN-ORDER`,
  `RUN-TIE`), the reads of each instance the refusal tested; nothing at another key. A
  refused projection prints as a balance node with the runs that led to its refusal. Refcore
  lists every run of the walk instead; its lines are held for #255. Where: `eval/trace.rs`
  and `eval/trace/parts.rs` (each instance's reads kept apart, taken only by a read that
  counts it), `walk/body.rs` (a run read again where it ran), `walk/order.rs` (what an order
  tested).
- **A link is a name** (picks P22, P30, P32; since tally 2.3.1 as it stands here; L §5.19
  Links). M4 made `o.fulfils` a read of whether the named instance exists, and of nothing else.
  Tally 2.3.1 went one step further: `o.fulfils` is the name the observation writes, its move and
  its keys, and nothing is read for it. So a plan may read the observations that name its own
  instances without waiting for itself. A field read through it takes the instance at the
  reader's cut, and is `RUN-NONE` where there is none. Where: `book/members.rs` `fulfils_of`.
- **The shared register** (group G6b; the perf plan's cause 1). Every value carries the
  register of what it read (the `held:`, `assumed:`, `pinned:` lines). It was a set of
  strings copied into each reader, so a monthly read of 30 balances over a 34-year walk kept
  each month's growing set again and again, quadratic in memory. Now it works like string
  interning with copy-on-write lists: each entry's text is kept once per run, a register is
  a shared, sorted list of small ids, and a union reuses a list where one side already holds
  the other. The printed order is by the entries' text, never by an id, so no byte moved.
  Where: `eval/register.rs`.
- **Read what is named, share what is built** (groups G6a and G6c; fence F7; P8-L10). A walk
  holds each plan instance by reference into the move's list instead of a copy, and a read at
  a past booking cut builds only the instances it names rather than the move's whole list
  out to the horizon. Both change no printed byte: F7's twin is the whole list, compared on
  every store by T's `m4_narrow`.

## The ideas M6 added

- **An answer proven between two ends** (L §7.3). The engine has no floating point, and it
  never needs a guess of how wrong a number may be. It holds `exp(1)` as a ruler does: "at
  least 2.718, at most 2.719". Every operation keeps that promise by rounding the low end down
  and the high end up, so an operation that loses detail gives a wider pair, never a wrong one.
  To round to a step u, compute a pair: where both ends round to the same figure, that figure
  is proven. Where they don't, compute again with twice the bits, from about 64 up to 65 536. One
  kind of value would never settle that way and is looked for first: one that is a fraction
  after all, as the root of 9/4 is, for it can stand exactly half-way between two figures (the
  tie goes to the even one). T proves 2 740 printed figures of 23 families by a second method
  that shares no series with the engine (`tests/m6/second.py`, `digits.py`). Where:
  `num/enclose.rs`, `num/series.rs`, `num/exact.rs`, `num/real.rs`.
- **The limit, 2^−65536** (L §7.3; picks P19, P32). A true value can lie so near the border
  between two figures that no reasonable number of bits tells which side it is on. The rule is
  about the value, not about the computation: a value on the border, or more than 2^−65536
  from it, is answered; one nearer than that is refused, `RUN-UNDECIDED`. So the answer can't
  depend on which formula the engine used or how many bits it started with, and another engine
  that follows the text refuses the same texts. A fraction that is itself a multiple of the
  step is given at any step, however fine.
- **The ≈ mark, and where it ends** (L §7.3; picks P4, P21). `≈ v ± b` says: the true value
  lies within b of v. Behind it the number carries its interval, and arithmetic, `min`, `sum`,
  a band's `marginal`, a def, a pin, `value`, a stepped range's member, each function above hand
  it on, taken over the expression as it is written. It ends in two ways only: where something
  *rounds* (`round`, a new `to u`, a share of `prorata`, a `solve`'s answer at its step), and
  where an amount is *booked*, since what a bank moves is the rounded amount. The last share
  under `rest last` isn't rounded, it is what the others leave of the total, so it keeps the
  mark (P41). A comparison, an `if`, a key and a band's row go by the printed figure v, never by
  the interval; and money with a mark is money like any other, at a key, in `prorata` and in a
  move's `ties by`. Where a mark was lost at the gate, the cause was the same each time: code
  that matched the exact form of money, one of the two forms it has now. An
  approximate argument of a function gives the interval of all its answers over that argument
  (its *hull*), which `num/hull.rs` finds from where the function turns; refcore takes the
  argument as exact there, so its bounds are too small (#268 item 1). Where the function has no
  value, or no greatest one, somewhere in the interval, the mark says so: `± unbounded`.
- **How an interval's end is held** (picks P12, P25, P29). An end is a fraction, and a long
  expression makes its fractions long. One function decides for every end (`kept` in
  `num/bound.rs`): it stays exact while neither part of the fraction passes 2^18 bits, and a
  longer one is rounded outward to its leading digits, as many as keep the rounding far below
  what `± b` prints. An end nearer to 0 than 2^−65536 becomes 0 or that limit, outward; one past
  2^65536 makes the mark `± unbounded`. An end that is itself a transcendental is no
  fraction, so it first goes outward to the grid u/2^64. Always outward, so the promise holds;
  and always from the text alone, so two runs print the same bound.
- **One limit of work** (picks P31, P36). Some calls are right but endless: the chance of at
  most k successes in a billion trials is an exact fraction of a billion digits. A call of a
  distribution's function is measured before it is computed, from the lengths and sizes of its
  arguments, its value's work and its bound's together. Past `MOST_WORK` (`num/series.rs`; about
  10 s on the reference Mac) it stops "not implemented" (exit 69). What needs no series and no
  sum is given at any size. The limit is the engine's own; the spec sets none. The measure is an
  estimate, and the reviews found its edges:
  - It can be about 2 times too low: a gamma whose shape has 11 to 13 decimals took up to
    17.3 s and was answered.
  - It is too high for a binomial with p = 0.5 far from its middle, and for a negative binomial
    whose mean equals its size (the same sum): `cdf(negbin(1, 1), 100000000) to 1e-9` is
    refused though it would take 0.35 s.
  - A refusal is nearly always at once, but a value within 2^−64 of a border needs a finer look,
    counted only when it is reached: `cdf(poisson(10^10), 10^10)` to a step of twice its value,
    written to 60 places, works 6.9 s and then stops.
  - No family is free of it: a normal or a lognormal with three approximate arguments at a step
    of 10^−19000 is refused too.
  - It is a limit of one call, not of an ask that makes many.
- **A chain of `solve`s, each link once** (E §3.2; L §4.6 step 2, §5.18). A yearly plan may
  `solve` each year's payment from the year before's. A `solve` tries values of x, each try a pin
  of x, and the memo keeps an answer by the pins in force: so the year before was solved anew
  for every try of the year after, a dozen tries a link in the reviews' text and so a dozen times
  the work for each link more, though its answer never saw those pins, for its own `solve` sets
  x itself. Now such a pin is left out of the key. Five links took 2.3 s; a hundred now take
  0.01 s. A chain whose def also reads x outside its `solve`, in a `when` for one, does depend
  on the outer try, so it still grows a dozen times a link, and is left to the performance
  work. Under `explain` the pin stays, for each try's cells are listed. Where:
  `eval/context.rs`.
- **`LOAD-TO` by names** (pick P33; #268 item 17). `cdf(x, 100)` needs a `to u` if x is normal
  and none if x is binomial. Load can see the family in the def's rules, but a pin, an `as if`, a
  scenario's `given` or a `replace rule` may put another distribution there. The first form
  followed the ways one can reach a read, and the fifth group's fix review found four it had
  missed, each a valid text refused. So load
  doesn't follow anything: it gathers, from every file of the run, the names that any text
  replaces, and refuses only where the def's name isn't among them. Otherwise the run decides,
  at the read that needs the step (`RUN-DOMAIN … needs to u`). Like a linter that stays silent
  about a function somebody monkey-patches: it can miss an early warning, never refuse a valid
  text. Where: `load/stepless.rs`.

## The ideas M4p added

M4p makes long runs take fewer steps and less memory. It adds no meaning, and each idea takes
the slower form away rather than standing beside it; only a kept input's read is a fence with a
plain twin (F3). To 2059, one ask of change 1's household took 2 343 G instructions and
9.0 GB before the run, 449 G and 2.7 GB after it, with the same bytes. Three printed forms did
change, none of them a number: a `held:` line lost under `with known` is there again, `explain`
under it gains its `see [n]` lines, and one hole prints where an engine fault did.

- **A value kept under a number, and what the number must say** (group G1; picks P9, P11;
  E §3.2, P §3.1, §3.4). The memo is a table of values already worked out. Its key was text: the
  def's name, each key's index and name, the cut, the pins; so each lookup copied and compared
  text, though most lookups find what they want. Now each list of keys and each context gets a
  small number the first time it is met, a def has its own from load, and the memo's key is those
  three numbers. It is string interning. The danger is interning's too: a number says nothing by
  itself, so what it stands for must be the same wherever it is read. Two rules hold that, each
  written after a review found a wrong answer without it:
  - *A number that travels means one key everywhere.* A bound variable carries its key's number
    into every read of it, and an ask whose law date differs per line answers each line in an
    engine of its own. So that number (`KeyId`) is the key's place in the reality, "the third
    key of the second index", which every engine reads alike. Any other number means something
    only to the engine that gave it, and has a type a variable can't hold. In the first form the
    engines numbered keys as they met them, and `x[m]` read March's row for January.
  - *What is found by a number alone must hold for every key that has it.* A few keys share a
    number without being equal: 1.25 PLN as money and 1.25 as a plain number of PLN print alike,
    and the memo's order joins them. So an input's read is kept only where its keys are the only
    ones of their number (`Keys::alone`). A def's own cell still joins such a pair, as before
    the run: a wrong number, held on #273.

  No output is ordered by a number (R-47), and a number is never given twice, so one kept too long
  finds nothing instead of something else. Where: `eval/ids.rs`; the key itself, `CellKey` in
  `eval/memo.rs`.
- **An input's read is a cell of the memo** (group G2; fence F3; P §3.4). To read an input at a
  key, the engine goes through the input's rows for the one in force. That answer is now kept as
  a def's is, in the same table: with its register lines, the rows it took and the law dates it
  holds for, so a reader that finds it kept gets what a fresh read would give. One store and one
  lifetime, not a second cache with rules of its own.
  - *Kept from the second read at its keys on:* a text that reads each value once pays nothing.
  - *Computed each time:* a pinned read (the pin is looked at first), a read under `explain`, one
    that is refused, a reading, a calendar's days, a figure in a year's prices, a scenario's row
    that is an expression, and an answer that holds for one law date alone.
  - *Let go when the ask's cut moves:* a `held:` line is measured from that cut, so `with known`
    empties the memo and the walks. The engine before M4p kept them there and could lose the
    line (#271).

  Where: `eval/read.rs` (`kept_id`), `eval/memo.rs` (`kept_read`, `keep_read`),
  `eval/timelines.rs` (`move_ask_cut`).
- **A place found once, when it is bound** (group G3; P §1.2 item 2). A sum over clients and
  months visits every pair. For each pair the engine copied every variable in scope twice, and
  each name in the body was looked up by its text up to nine times. Now the loop has one scope of
  its own: a value is put in its binding's place, and is cut off again before the next value
  comes, as a loop variable is in any language. The value comes with its key's number, set where
  the domain's values are made, so a read at it neither makes the key nor checks it again. A name
  is looked up once in the scope and once in the namespace, and its item is taken by id. A name is
  still its text, not a slot number: the rest of that change would save about an eighth of such a
  test at most, and was left (pick P18). Where: `eval/aggregate.rs` (`Walk::bind`),
  `eval/state.rs` (`Var`, `Binding`), `eval/keys.rs` (`bound_keys`), `eval/expr.rs` (`Item`).
- **One plan per cut, and a projection's window of it** (group G4; E §4.1, §4.3, P §2.3). A
  cut's plan is every movement the moves give as known that day, sorted. `bal(x, d) from t` is a
  walk of its own from t to d, and each one built that whole plan, out to the run's last day, to
  use a month of it. Now the plan is made once for each cut and set of moves left out, and a walk
  finds its own days in it by halving, as one opens a sorted list at the right page. The main walk
  takes the whole run by the same function, so there is one path. Three things outside the window
  come with it: a refused movement or a hole dated before it or on no day, which acts from its
  start; one mark past its end, so the walk knows that more is to come and a later read can go
  on with it (F6); and what decided that a movement doesn't count, which each read lists by its
  own days. A kept plan serves only while every move's list is the very list it was made from.
  Where: `walk/window.rs` (`CutPlan`, `acting`, `take_plan`), `walk/agenda.rs` (`plan_walk`).
- **A long list copied in runs** (group G5; pick P19; P §3.5). A register is a sorted list of
  ids that its readers share, so it is copied before it changes. In a long sum each read brings
  one to three new ids into a list of hundreds, and the list was written out again id by id: that
  was 44 % of the time of the stage run `b1` cut at 2046. Now the stretches between the new ids
  are copied whole, as memory: the same list for a small part of the price. It still grows with
  the list. Where: `eval/register.rs` (`with`, `Ids::add`).

## Cross-cutting ideas

- **Contexts.** Every value is computed in a context: a law date, a cut, inside the walk a
  walk and a point, the layer of pins and axis options, and the world; an ask line's own
  reads also carry its `with uncertain`, which no decision or timeline sees (L §5.14). The
  memo keys a def cell by (def, keys, cut, walk point, `with uncertain`, layer, world), since
  M4p as three numbers (the def, the keys, the rest), and
  keeps one cell per law-date class: the law dates whose answer can't differ, found from the
  spans of the rows and rules the cell actually read (E §3.2). A text that names the day (a
  hole's question, a `held` entry) keeps the cell at its own day.
- **Read sets.** Each def cell records what it read: the inputs, rows, a def's givens at its
  keys, bands, band rows and cells (E §3.2, P §4). What a walk, a plan, an adjustment or a
  link reads is shared by every reader and is not in a cell's set. `explain`, `inputs-of`
  and `readers-of` read them; nothing skips work by them yet: they are the seam for P §4,
  a change that costs what it touches.
- **The walk is a fold over days,** stepped only on days with an act (P §2.2). One main
  walk per cut and timeline; a projection walks its own window from the state of the walk it
  continues, and a read of it through a later day continues that walk (F6). Balances are
  logs of change points, so `bal(x, d)` is a binary search.
- **Checkpoints.** At each month's start a main walk keeps every place's state, shared
  with the month before where it didn't change; since tally 2.2 no leg is booked ahead of
  its movement's day, so a checkpoint holds none. They are for the walk restart (P §4.2);
  nothing starts from one yet. M2's forks continue a kept walk itself, with its `same`
  groups and its answered holes, so the checkpoints don't carry that state yet (G4's
  review, NB-9): whatever first starts from a checkpoint adds it.
- **Holes are values,** carried by every operator by one rule, and printed with their
  questions. A missing value is never 0.
- **Refusals** are values too: a code from the catalogue and a message; a broken
  invariant is `ENGINE-INVARIANT`, never a crash. A load refusal names its file and line; a
  refusal met inside an expression takes the line its check names.
- **Recursion** is counted: `DEPTH_LIMIT` 32 in the evaluator, 512 in the checker's walk
  (far above the parser's depth of 8, which every input meets first); deeper chains wait on
  an explicit work stack.
- **"Not built."** A form the engine doesn't build stops the run with "not implemented"
  (exit 69), never a guess. At M6 that is the run of forms later milestones build (below), and
  a distribution's call past the one limit of work.
  Load itself stops so only where the spec and refcore disagree and a STOP-REPORT is open, at
  a capacity limit the spec doesn't state, or at a form a later milestone owns. Each site and
  its owner is in `BUILD-LOG.md`'s entries ("M0 built", M1's G13, M2's census in G6's: 147
  sites). M3 removed four more and made a fifth an `ENGINE-INVARIANT`: the balance
  readings' arms, which load's typed table now rules out (#221).

## Invariants, and what is deliberately absent

- **Exact.** No floating point anywhere (R-18). Integers only through checked calls; an
  overflow or the 4 096-digit cap is a refusal with its code.
- **Deterministic.** No hash map or set (B-trees, sorted slices, dense vectors); no clock,
  environment, file or network in the library; output ordered by explicit keys, never by
  an address, an interned number or insertion order; paths sorted by code point. Where
  refcore's order is a dict's insertion order (the reads an item made first, the asks'
  reads), the engine keeps that order in an explicit list beside the sorted map.
- **Never a crash.** No `unsafe`, `unwrap`, `expect`, `panic!`, indexing or slicing in
  the library; `ENGINE-INVARIANT` where the engine finds itself wrong. Checked after each
  day: money conserved (E §9 item 1), net worth explained (item 2), nothing held outside a
  lifespan (item 6); a plan instance the same under every cut that books it (item 5); asks
  move no money (item 4) and a scenario changes nothing before its `from` (item 3), both in
  `invariant.rs`, after the asks. The parser is total: the `parse`, `format` and `load` fuzz
  targets hold every input to a result or a coded refusal.
- **A small Rust.** No `dyn`, no `impl Trait` arguments, no macros of our own, no own
  generics, nesting at most 5 (R-122 to R-125, R-73, R-74). Enums and exhaustive `match`.
- **No threads yet.** The run happens on the caller's thread. The thread module comes
  with Monte Carlo (M7): scoped threads, explicit stack size, merge in task order.
- **Absent at M6, on purpose,** each stopping "not implemented": forks across timelines
  (#188; with P8-10 at M5b); a past decision that reads parts (L §5.14.3's one exception,
  M5b); a joint model's header `same` (M5c); a joint model's own ask that reads a member's
  item, and a member's ask when the member is itself a joint model (M5c, pick P21); an `explain`
  whose cause the walk computes and that has no node of its own yet (`ask/explain.rs`'s
  `trace.walked`; the reviews met a def that reads a projection; a `flows` read through a past
  cut's adjustment or its settling movement is explained since the gate's fixes X3 and P37). Not
  built and not printed: the result's `hash` and `version` (E §1), which nothing prints until
  VER-1 (pick P11, #224). Not built in M4 by its picks: `held:` lines merged into runs (P2, for
  the spec round). Not built in M4p: F7 at every past cut, the fifth of its builds
  (`BUILD-ORDER.md` § M4p), which rests on whose reads a link's are and waits with the links
  (#262); and a run's asks sharing one engine, tried and left out, since 21 of 1 772 texts
  printed something else (#279 is the older fault it showed). So the 17 stage runs of P8-L10
  (the seven changes' walks to 2059, `tests/m4/load/stages.tsv`) still pass 10 s; the gate's
  report, `perf/M4p.md`, has each one's time and memory. M5a: fills, holdings,
  ownership. M5b: parts and labels at run. M5c: joint models' asks and a member's reads at run.
  M7: a fact that is itself a distribution (its `cdf`, `quantile`, `mean`, `share` or `crps`,
  with paths or without: M6's pick P3), random asks, paths and timelines of paths. From M6,
  waiting for the spec (#268 item 23) or for a budget: the bound of a `pdf` or `pmf` with two or
  more approximate arguments (a normal's `pdf` is built) or of a gamma with an approximate shape
  (P13); the bound of a sample's `crps` past 2 000 members where a weight may be below 0; a call
  past the limit of work, the median of `negbin(n, n)` past n of about 23 580 among them (P36).
  Fence F2's dense columns stay closed until a budget row asks (R-130).

## Boundaries

- **Library against CLI.** `crates/tally` is pure: bytes in, lines out. `crates/tally-cli`
  turns arguments and files into a `Given` list and the answer into stdout and an exit
  code. Only `crates/tally-cli/src/main.rs` reads files, arguments and writes output (R-39,
  R-108), a joint model's member files included; it holds the CLI's three exceptions.
- **The kernel** (`num`, `read`, `walk`, `book`, `hole`): the code gate 8's mutants run
  over, with an exception budget of its own; one exception (the big-integer wrapper in
  `num/big.rs`, R-29). M1 to M3 added thirteen kernel files and no exception; tally 2.3 none.
  M4 added one, `walk/narrow.rs` (fence F7, group G6c; R-85's record, under `walk/**`),
  counted by the gate's mutation run, and no exception (`EXCEPTIONS.lock` unchanged). M6
  added eleven, all under `num/`, and no exception.
  M4p adds one, `walk/window.rs` (group G4, a projection's walk over its window; R-85's
  record, 2026-12-22, issue #270, under `walk/**`), written by its group.
- **The parser and the library** have an exception budget of 0, kept at 0 through M6.
- **The big-integer crate** is named in one file, `num/big.rs`; the hash uses the `sha2`
  crate, already a dependency, in `syntax/canon.rs`.
- **Features.** `counters` (the `--stats` counts) and `fault-injection` (the planted fault)
  are test and measurement builds, never the shipped CLI (R-51).
- **The thread file:** none yet.
- **Fences** (R-130): optimised code only where a budget row asked, each with a `PERF:`
  line, a plain twin and an equivalence test:
  - F1 the event walk (`walk/agenda.rs`, P8-14): twin `oracle.rs`'s every-day walk;
    checkpoints in `walk/state.rs`, twin the log itself;
  - F2 the memo's law-date classes (`eval/memo.rs`, P8-14): twin `Memo::Exact`, refcore's
    keying;
  - F3 an input's read kept (P8-L10), opened at M4p (issue #270, group G2) as part of F2's
    module, not as an index of rows: a read met again is a cell of the same memo
    (`eval/memo.rs`, `keep_read` and its callers in `eval/read.rs`). Its twin is F2's
    `Memo::Exact`, which keeps no input's read, held by F2's suites
    (`tally/tests/memo_cases.rs`, `tally-cli/tests/walk_oracle.rs`); its benchmark is the
    budget table's row `B2`, a `where` test read again and again;
  - F4 the number tiers (`num/small.rs`, P8-M1; `num/gcd.rs`, P8-M2): twins the big tier
    and Euclid;
  - F5 the written projection's common case (`walk/lows.rs`, P8-5, P8-M4), opened at M1:
    twin the projection's own walk (`Lows::Walk`), compared with the tree (`Lows::Tree`) on
    T's corpora by `m1_lows` and on F5's realities by `tally-cli/tests/walk_oracle.rs`
    (since M2 the tree only where no number can pass the digit cap). Since tally 2.2 its
    entry also takes the spelled `min` of a projection over days (`walk/projection.rs`
    `lowest_shape` and the switch `reads_lowest`, read by `range_minimum`): twin the
    aggregate `min`, its terms read one by one (`eval/aggregate.rs`, as `Lows::Walk` reads
    it), compared by `walk_oracle.rs` on the kernel and M1 corpora, M1's `low-min` and
    `foresight-low` among them, under the tree and under the walk.
  - F6 the forks (`walk/fork.rs`, PERFORMANCE §2.5; P8-14 and the budget table's `F6-*`
    rows, X's repeated walks and forks' counts), wired by M2's rules step before group G7
    built it, and opened there for one timeline's repeated projection walks (pick P69;
    across timelines, #188 at M5b): twin the unforked walk (`Forks::Off`), compared on
    every vector of the kernel, M1 and M2 stores and every record of the four corpora by
    `m2_forks` (214 tests), and by `tally-cli/tests/fork_oracle.rs` on T's corpora, X's
    P8-14 check and F6's own realities (`tally-cli/tests/forks/`), each under F5's tree and
    under the projection's own walk. Since M4p it asks whether the two walks hold one plan of
    the cut (`walk/window.rs`), where it compared their acts one by one, and the functions that
    did are gone; the plan itself is no fence, it is the only form there is. A local
    single-mutant proof in `walk/fork.rs` counts
    both (`fence_catchers` in `tools/milestones.toml`). Its benchmark is X end to end, the
    `F6-*` rows through `tools/perf`; the counter "walks shared" shows it at work.
  - F7 the narrow reads (`walk/narrow.rs`, P8-L10; the user's U1 and pick P17 on #252),
    wired by M4's rules step before group G6c built it, and widened by the user's U2: at a
    past booking cut a read of a move's `flows` over a span builds the span's instances, the
    measure of its adjustments the instances dated before the cut, and a link's judgement
    the move's tuples once per (move, cut), instead of the move's whole list at that cut. It
    declines under a trace (`explain`, `inputs-of`), at the ask's cut K or later, and for a
    move whose skipped instances could stop the whole list (a refused tuple whose later keys
    are unbound, a hole booking, a decision, an uncertain kind, a cut on or after the first
    day a link to another move in its cone is known: G6c's review B1). `o.fulfils` is no
    fence's: in both forms it is a name and reads no list (above, "The ideas M4
    added"). A third site, F5's tree at a projection's cut, was built, measured slower and
    not kept (G6c's widened entry). The switch is `How`'s `plans` (`Plans::Narrow` in
    `How::FENCES`), the twin `Plans::Whole`, the whole list (`move_instances`, `plan_list`,
    refcore's `flows_move`), compared by T's `m4_narrow`, its one
    equivalence suite (294 tests: every `run` store and corpus, F7's own realities in both ask
    orders, `c1_r2` and P8-14, each under both; pick P27, no CLI `narrow_oracle`), with
    `walk::narrow::tests` (`tools/milestones.toml`'s `quick_leaves_out` and `fence_catchers`).
    Its benchmark is P8-L10 through `tools/perf` (`load:`, judged on `c1_r2` by the user's U2);
    its count row `F7-c1r2` holds `c1_r2`'s def misses to 226 609 (1.2 × G6c's final 188 841).

## Where the next milestones plug in

- **M3, the operations,** is built (above). The store, `plan` and the gate on a law part are
  the store's or wait (`OPERATIONS.md` §4, §5); the result's `hash` and `version`, VER-1.
- **M4, law breadth,** is built (above).
- **M4p, the performance run,** built four of its five steps (above). What is left of a long
  run's cost: the whole lists of moves made at past cuts (64.5 % of the time of change 5's walk
  to 2059), which the fifth step takes out once the links are settled (#262), F5's tree at a
  projection's cut (site iii) with it; the tests of a `where`, whose number grows with the
  square of the horizon; each ask of a run starting from nothing (#279); and, in a scenario, the
  base world walked beside it (`invariant.rs`). The study after M4 found that P §3.2's cut
  classes would not help: they share work between past cuts, and most of the work was then at
  one cut, the ask's.
- **M6, exact functions and iteration,** is built (above), before M5. M7 finds the kernel's
  side of its closed forms done: `hull.rs`'s `Law` answers for a distribution, whoever read it.
  LH-10 is right but slow, over a minute of CPU for its 38 asks, in exact fractions that grow
  along its schedules; it is left to the performance work (#256).
- **Later milestones** find their load side done too: fills (M5a) are typed with their
  sides and arcs, parts clauses (M5b) checked, joint models (M5c) merged with their members
  loaded alone and their asks known, distributions and queries (M7) typed and their
  random cone computed. Their run is theirs. The forks across timelines come with P8-10 at
  M5b, once #188 rules where two timelines first differ.

## Tests, and who decides "done"

- **T's tests** in `engine/tests/` decide: the checks against refcore's bytes, the
  household vectors, the kernel's properties. For M0: `m0_format`, `m0_load`, `m0_codes`,
  `m0_loadcheck`, `m0_properties`. For M1 (`tests/MILESTONE-M1.md`): `m1_checks` (the 90
  checks, X's forecast and changes among them), `m1_goldens` (the goldens and pins),
  `m1_codes` and `m1_invariant` (a fixture per code, `ENGINE-INVARIANT` under the planted
  fault), `m1_properties` (the laws of gate 6), `m1_carried` (what pre-M1 left), `m1_fixes`
  (a vector per review fix and per mutant left for T), `m1_format` (#109), `m1_lows` (F5
  against its twin). For M2 (`tests/MILESTONE-M2.md`): `m2_checks` (the 26 checks, three of
  them held in `s_kernel`), `m2_goldens` (G4, G5 and the halves of G1, G2 and G3 over the
  prototype's synthetic bank history, tracked in `tests/m2/bank/`, issue #114), `m2_hindcasts`
  (the fixtures H0–H5, H8, H9), `m2_codes` (`HOLE-SAME`, `RUN-RECORD`), `m2_items` (the
  run's in-scope items), `m2_fixes` (a vector per review fix and per mutant left for T;
  refcore's misses held for their issue, with the spec's answers), `m2_properties` (masking
  at K, the three-way split, the fixed past, determinism), `m2_forks` (F6 against its twin).
  For M3 (`tests/MILESTONE-M3.md`): `m3_check` (`check` over M0's 315 text sets, the line
  kinds they don't reach, OPERATIONS' examples and the seven changes), `m3_run` (the
  request's forms, OPERATIONS' runs, and the library's entry printing what the CLI prints),
  `m3_changes` (the seven changes through OPERATIONS §6.1), `m3_fixes` (a vector per review
  fix, #192's standing items, `net_worth`'s binding); `m3/purity.py` at the gate. For M4
  (`tests/MILESTONE-M4.md`): `m4_checks` (73 of the 77 checks; `s_kernel` has held the other
  four since S), `m4_constructs` (the corners of M4's forms and the paper check's 139 probes),
  `m4_items` (#238's, #245's and #250's in-scope items), `m4_fixes` (a vector per review fix
  and per ruling; refcore's misses held for their issue, the spec's answers beside them),
  `m4_narrow` (F7 against its twin); `m4/load/runs.tsv`, the load rows' run list. For M4p, in
  the same targets (`tests/MILESTONE-M4.md` § M4p): a text for each way a kept value could be
  read past what it was kept for, chosen by planting such a fault. For M6
  (`tests/MILESTONE-M6.md`): `m6_checks` and `m6_light` (the 36 checks but two; `m6_light` the
  slow ones, in the release run alone), `m6_constructs` (the corners of M6's forms and the paper
  check's probes), `m6_digits` (the figures proven by a second method, `m6/second.py`), `m6_real`
  (the kernel's rounding itself), `m6_fixes` (a vector per review fix and per ruling). The
  engine never reads them (R-93).
- **The builder's tests** make the internals easy to get right and count toward no gate:
  inline `tests` modules, `crates/tally/tests/*_cases.rs` (small realities, refcore's lines),
  `crates/tally/tests/catalogue.rs` (the codes against the spec's tables),
  `crates/tally-cli/tests/walk_oracle.rs` (the twins compared on the kernel corpus, on X's
  checks and on F5's realities in `tally-cli/tests/lows/`),
  `crates/tally-cli/tests/fork_oracle.rs` (F6 on and off on T's corpora, X's P8-14 check and
  F6's realities in `tally-cli/tests/forks/`, whose lines are refcore's) and
  `crates/tally-cli/tests/fault.rs` (the planted fault).
- **The benches** (`crates/tally/benches/`): `p8_m1` to `p8_m4`, the micro rows; `p8_m6`, a
  transcendental to a step; `p8_5`, a read of a written projection; `b1_list`, a 100 000-key
  list; under gungraun alone (`tools/gungraun/benches/`), `b2_where_test`, a `where` test met again (F3).
- **The fuzz targets** (`engine/fuzz/`): `parse`, `format` (a text it prints reprints as
  itself) and `load` (one to three files): every input a result or a coded refusal, never a
  crash, a hang or `ENGINE-INVARIANT`; since M6 also `real` (a transcendental's rounding at
  arguments and steps of any size). Each crash found is kept in `fuzz/regressions/`.
- **refcore** (`engine/tools/refcore/`) is the oracle of last resort, byte for byte.

## Where the engine does X

| To find | Look in |
|---|---|
| the run function, `check`, what a run is given | `api.rs` (`Files`, `Request`, `run`, `run_with_how`, `check`); `How`, `eval/state.rs`; the command line, `crates/tally-cli/src/lib.rs` |
| `check`'s lines and their order | `ask/worlds.rs` (`check_lines`); a scenario's file, `load/worlds.rs` |
| how a file is split into lines and tokens | `syntax/lex.rs` |
| how an expression parses | `syntax/expr.rs`, `syntax/calls.rs`, `syntax/binds.rs`, `syntax/reads.rs`, `syntax/ask.rs` |
| how a section parses | `syntax/item.rs`, `syntax/decls.rs` |
| the canonical format and the hash | `syntax/canon.rs`, `syntax/canon_order.rs`, `syntax/spacing.rs`, `syntax/parens.rs` |
| the order of load's steps | `load/steps.rs` (`load_among`), then `load/strata.rs` (`build_graph`) |
| scenarios as worlds; joint models | `load/worlds.rs`; `load/joint.rs`, `load/merge.rs`, `load/prefixed.rs`, `load/joins.rs` |
| a member's ask, `a.q` | `ask/members.rs`; the member loaded alone, `load/joint.rs` |
| a law date's check on a move's keys | `load/lawdates.rs`; a `where` read at the tuple's `at`, `walk/tuples.rs` |
| the namespace, `LOAD-DUP` | `load/names.rs`, `model/ids.rs` |
| an expression's type, a load refusal inside it | `load/types.rs`, `load/keyed.rs`, `load/ops.rs`, `load/compare.rs`, `load/calls.rs`; its text, `load/texts.rs` |
| who reads what | `load/check.rs` (`edge`), `model/graph.rs` |
| a load refusal's text | the check's file in the tables above; the code in `base/code.rs` |
| which row a read takes | `read/rows.rs`, `read/gap.rs` |
| which rule version is in force | `read/rules.rs`, then `eval/rules.rs` |
| a def's value and its memo cell | `eval/rules.rs`, `eval/memo.rs`; the numbers a cell is found by, `eval/ids.rs` |
| whether an input's read is kept (F3) | `eval/read.rs` (`kept_id`); its twin, `Memo::Exact` in `eval/memo.rs` |
| what is let go when an ask's cut moves | `eval/timelines.rs` (`move_ask_cut`) |
| a loop's variable, bound and taken out | `eval/aggregate.rs` (`Walk::bind`), `eval/state.rs` (`Var`, `unbind_past`) |
| a read's keys | `eval/keys.rs`, `eval/ranges.rs`, `eval/bindings.rs` |
| a pin, `as if`, `with` | `eval/pins.rs`, `eval/context.rs`; a pin's bindings in order, `eval/bindings.rs` (`walk_order`) |
| `accrue`, `periodic`, `factor` | `eval/rates.rs`; a power that isn't whole, `eval/trans.rs` |
| `… to u`, `exp`, `ln`, `sqrt`, `pow` | `eval/trans.rs`; the rounding, `num/real.rs`; the series, `num/series.rs` |
| `≈ v ± b`, `± unbounded` | `num/bound.rs`; carried in `model/value.rs` (`Number.bound`); a function's, `num/hull.rs` |
| `cdf`, `pdf`, `pmf`, `quantile` of a distribution | `eval/dists.rs`, then `num/hull.rs` (`Law`) and its family's file |
| `crps`, `orient` | `eval/scores.rs`, `num/score.rs`; the `orient` line, `ask/answer.rs` (`oriented`) |
| `RUN-UNDECIDED`; a call "not implemented" for its work | `num/real.rs`; `num/series.rs` (`MOST_WORK`) |
| `LOAD-TO` | `load/exact.rs`, `load/random.rs`; by the names a text replaces, `load/stepless.rs` |
| a key outside its def's index | `eval/keys.rs` (`held_key`) |
| which of a built-in's refusals or holes wins | `eval/state.rs` (`given`), then the built-in's own file |
| `RUN-NONE`'s line naming its read | `eval/bindings.rs` (`none_here`), its callers in `eval/aggregate.rs`, `eval/builtin.rs` |
| `argmin`/`argmax` over several bindings, the tuple | `eval/extremes.rs`, `model/value.rs` |
| a `check`'s difference of two keys | `ask/check.rs`; which checks are keyed, `load/check.rs` (`keyed_checks`) |
| the register's entries and their order | `eval/register.rs` (`Entries`, `Collected`); printed by `ask/register.rs` |
| `o.fulfils`, the movement a row names | `book/members.rs` (`fulfils_of`) |
| a read at a past booking cut (F7) | `walk/narrow.rs`; its twin, `walk/plan.rs` (`move_instances`) |
| a scenario's world at run | `ask/worlds.rs`, `eval/srows.rs`; the timeline, `eval/timelines.rs` |
| an ask over axes | `ask/axes.rs`, `eval/context.rs` |
| a window and its readers | `eval/windows.rs` (`READERS`), `eval/dates.rs`; on a move's day or `at`, `walk/plan.rs` (`inst_parts`), `walk/tuples.rs` (`move_law`) |
| a hole-day instance in a binding, an adjustment, the ledger | `book/members.rs`, `book/adjust.rs`, `book/ledger.rs` |
| date and key arithmetic | `eval/time_arith.rs` |
| `mean`, `share`, `quantile` with `for` | `eval/queries.rs` |
| a `partial` line | `eval/partial.rs` |
| `prorata` | `eval/prorata.rs`, `num/split.rs` |
| `solve` (an ask's or a rule's), `check`, `diff` | `eval/solve.rs`, `ask/check.rs`, `ask/diff.rs` |
| a hole's question | `hole/questions.rs`; where it is made, `read/gap.rs` |
| a plan instance's day and amount | `walk/plan.rs`, `walk/instance.rs`, `walk/body.rs`, `walk/tuples.rs`, `walk/legs.rs` |
| the acts a walk takes from its cut's plan; a movement that doesn't count, for the register | `walk/window.rs` |
| the movement order | `walk/instance.rs` |
| what happens on a day | `walk/day.rs`, `walk/order.rs`; a refused or hole leg's kept ends, `walk/ends.rs` |
| the order of a day's decisions | `walk/order.rs` |
| a balance or a flow | `walk/reads.rs`, `walk/flows.rs`, `walk/move_flows.rs`, `walk/state.rs` |
| `bal(x, d) modelled` | `walk/modelled.rs` |
| `value(x, d) in CUR` | `walk/value.rs` |
| a projection `from t`, the `min` of one over days | `walk/projection.rs` (`lowest_shape`, `range_minimum`; the dispatch, `eval/aggregate.rs`), `walk/lows.rs` (F5), `walk/fork.rs` (F6) |
| observations, readings, anchors | `book/observe.rs`, `book/reading.rs`; applied in the walk, `walk/readings.rs` |
| the sign rule, a pad | `walk/readings.rs` |
| movements stated `same`, `HOLE-SAME` | `book/same.rs`; booked in the walk, `book/same_booking.rs` |
| adjustments and settlements | `book/adjust.rs`, `book/settle.rs` |
| movements in a binding | `book/members.rs` |
| the residual ledger | `book/ledger.rs`, its groups and order `book/ledger_order.rs`, printed by `ask/residuals.rs` |
| `explain`, `inputs-of`, `readers-of` | `ask/explain.rs`, `ask/walked.rs`, `ask/instance.rs`, `ask/walkbound.rs`; the trace, `eval/trace.rs`; a decision's runs under it, `walk/body.rs`; one read set per instance, `eval/trace/parts.rs` |
| the register under a line, `unknown day:` | `ask/register.rs`; the days a hole carries, `hole/questions.rs`, `eval/windows.rs` |
| an ask in a reality with scenarios | `ask/worlds.rs` |
| rounding, money, printing a number | `num/round.rs`, `num/money.rs`, `num/text.rs` |
| an error code's text | `base/code.rs` |
