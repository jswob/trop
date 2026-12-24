# Tally: the engine

How a Tally model runs. This document and `LANGUAGE.md` are the whole definition: a modeller writes models from them, and an evaluator works a model by hand from them. `LANGUAGE.md` says what each construct means. This document says how a run puts them together:
- in what order things are computed;
- what the past and the plan are;
- how observations are replayed;
- how paths run;
- what is checked;
- how a result is explained.

It names no technology. Costs per construct and the budgets are in `PERFORMANCE.md`, and the build milestones in `BUILD-ORDER.md`.

**Contents**
1. The run function
2. The four clocks, and the dates inside a run
3. Loading and evaluation order
4. The plan pass, the day walk and projections
5. Payments: the cut, the parts, the open days
6. Replay against reality and the residual ledger
7. Paths
8. The evaluation layer and its scores
9. Invariants checked on every run
10. Explanation and tracing
11. What the engine refuses

---

## 1. The run function

```
run(reality, request) → result

request = { asks:     the ids of the asks to answer, asks of the reality's files; none for every ask
            clocks:   S and E are always the header's start and end (§2); K comes from each ask }

result  = { timeline: per (cut class, world, pin set, clauses, axis options the moves reach, path): movements and end-of-day balances
            answers:  per ask, the printed result (LANGUAGE §5.18), its register (LANGUAGE §8.2) and warnings
            residuals: the residual ledger for the residual asks (§6) }
```

This is M-20's `run(model, history, clocks[, scenario]) → timeline`. The model and its history are one thing here, the reality: observations are rows in versions (LANGUAGE §5.19). Each ask is evaluated in its world (its `in s`, or, in a base file, the model's, LANGUAGE §5.18); the clauses are an ask line's `random` and `with uncertain` (LANGUAGE §5.18).

**Pure.** The run reads the reality's files and the request, and nothing else: no clock, environment, locale or network. The same reality and request give the same result to the last digit (LANGUAGE §7.5).

**What a timeline holds.** For every place and every day from S to E: its movements and its end-of-day balance. Each movement is:

```
{ id, kind, day, legs: [{ name, from, to, amount ≥ 0, unit }], for, attributes, fulfils, status }
```
- `id` is the movement's stable id (LANGUAGE §2.5): a move instance with its keys, an observation's row, a change, a pad.
- `kind` is its event kind; `for` the instance's period; its legs are on its day (LANGUAGE §5.14).
- `status` says how certain it is (N-1205):

| Status | Meaning |
|---|---|
| `observed` | it happened: a row tells it (§6.1) |
| `past` | a payment, or what rows left of one, that counts as planned and has passed (LANGUAGE §5.14.3) |
| `plan` | one still to come |
| `open` | one that isn't said, or is within its days: anything from nothing to all of it (§5) |
| `uncertain` | a payment of a `maybe` kind that no row pays: counted only under `with uncertain` (LANGUAGE §5.14.3) |
| `adjustment` | a change a later version made to a payment (§5); it moves nothing |
| `pad` | a movement that takes up a statement's gap (§6.1) |
| `hole` | a movement whose amount, day or existence is a hole |

The **modelled past** (§6.2) is computed for the residual ledger and for `modelled`; it isn't in the timeline's balances.

**Nothing is stored.** A caller may keep a printed result (`OPERATIONS.md` §5); a path is recomputed on demand (§7, N-2004).

---

## 2. The four clocks, and the dates inside a run

The four clocks (T-16, N-1219):

| Clock | Comes from | What it does |
|---|---|---|
| **S**, run start | the header's `start` | the first day walked. Balances open at S from `opening` readings (LANGUAGE §5.10). Nothing before S is walked: a walked value or a `flows` of a day before S is `HOLE-PRERUN` (LANGUAGE §8.1) |
| **K**, knowledge date | the ask's `as known D`, else the model's `on` | masks whatever a version or row known after K states (LANGUAGE §4.5). It splits the past (before K) from the plan (from K) |
| **[K, E]**, evaluation window | E is the header's `end` | the plan runs to E, and nothing after E is walked: a walked value of a day after E is `HOLE-POSTRUN` (LANGUAGE §8.1). What becomes known after K is never applied by the run at cut K; only the evaluation layer compares it (§8) |
| **R**, record time | the store: the reality's files as they stood at R | "what did we think in March?" is the reality at R = March, asked as known in March (N-1222). The language has no R; the store keeps the history of the files (`OPERATIONS.md` §4) |

- **A plain forecast** has K = `on`. S is the header's start. Rows and readings count on their own days, and a payment due on K is still to come.
- **A backtest** sets K in the past with `as known`. The run sees only what was known then, and the evaluation layer judges it against what happened in [K, E] (N-1218).
- **K before S** is allowed. The whole run is then plan.
- **K after E** is allowed. The whole run is then past.
- **Movements outside [S, E]** are bound and read by bindings like any other, those after E by `flows` too (a decision's instance as a hole movement, LANGUAGE §8.1 `HOLE-POSTRUN`), and not counted, unless a row or a saying puts them inside; the register lists them (`left out:`, LANGUAGE §5.14.3, D-13).

**Dates inside a run.** These aren't clocks of the run, but every evaluation carries them:

| Date | Of | Defined in |
|---|---|---|
| law date d | each def evaluation, each movement's `at` | LANGUAGE §4.3 |
| booking cut min(t, K) | each decision dated t; a plan is read at K | LANGUAGE §5.14.3, §5 below |
| walk point | the day walk: (day, stratum, movement, keys), the "now" of running reads | §4 |
| projection day t | each `bal(x, d) from t` | LANGUAGE §5.14.1, §4.3 below |
| scenario `from` D | each scenario | LANGUAGE §6.4 |

**Cut classes.** A cut matters only through the set of versions and rows it admits. Two cuts that admit the same ones give the same values. K's own date still decides what the register prints and which rows are `held` (LANGUAGE §8.2), and what is past and what is plan (§1's statuses); none of these is memoised. The distinct `known` dates of a reality, its versions' and its rows' own, split time into **cut classes**, and every memo is keyed by the class, not the date.

---

## 3. Loading and evaluation order

### 3.1 Loading

Loading happens once per call; load sees what LANGUAGE §8.3 lists. When it finishes, no failure of structure remains: everything left is a per-value refusal or a hole.

1. **Parse** every file, and reprint it in the canonical format (LANGUAGE §2.4). The reality's hash is the sha256 of the UTF-8 bytes of its canonical text, its files reprinted and taken in the order of their paths in its directory tree (compared by code point), so spacing never changes a hash (a semantic hash: Dhall's is of a normal form, not of the text, D-9). A joint model's `use` line pins a member by this hash, written as 64 lower-case hexadecimal digits, so a member that is itself a joint model pins its own members through its `use` lines. A joint model's imports are checked against their hashes (`LOAD-PIN`) and loaded as closed members under their prefixes (LANGUAGE §6.1): a member's items are evaluated in its own namespace, as when it loads alone, its bindings over the prelude's kinds ranging over its own things. Only the joint model's own items range over every member's things, through the prelude's kinds, which all of them share, and through members' kinds stated `same`, which are one kind; a member's other kinds stay under its prefix. A movement of the joint model's own versions into a member's place is booked there only as LANGUAGE §6.1 says.
2. **Resolve** names in the one namespace, imports' as `a.item`, keys by position, and the visibility of scenario items (LANGUAGE §2.5, §6.4).
3. **Check types and units,** the literal rule and literal precision (LANGUAGE §3, §7.1).
4. **Build the kinds.** The kind each kind is a subkind of, its subkinds, and for each thing its base kind, its dated memberships and its lifespan, from the entries in versions and from `place` sections (LANGUAGE §5.7, §5.10). An entry at a kind with subkinds is refused (`LOAD-LEAF`), one without `lives` too (`LOAD-LIFESPAN`).
5. **Build the item graph.**
   - Its nodes are inputs, bands, defs (each rule separately), fills, moves, places, the observed inputs and asks.
   - Its edges are reads. Each edge records how the reader's keys relate to the read's: the same key, an earlier or a later key behind a guard, a computed key, a fixed key, or any key under an aggregate. **A binding over a kind** is an edge to every item that gives things or movements of that kind or its subkinds: the moves of an event kind, the observed inputs, the versions' entries. A posting (a move keyed by movements of a kind, LANGUAGE §5.14) therefore depends on every movement it binds over, and nothing names them. A def, a fill or an input keyed by a kind is a function of the thing or movement at its key, and its key bind is no binding (LANGUAGE §8.3, `LOAD-ALIVE`): what it reads of that key reaches the graph through whoever names or binds the key, with that reader's key relation, running-read mark and need of a law date.
6. **Check the graph:**
   - same-key cycles, and cycles in `beats` (`LOAD-CYCLE`);
   - guards on recurrence reads, a def's read of itself or of anything that depends on it at k ± n (`LOAD-GUARD`, LANGUAGE §5.11); any other shifted read is checked per key (`RUN-KEY`);
   - `beats` and `replace` labels (`LOAD-LABEL`);
   - inputs, defs and places nothing reads, and sources no version cites (`WARN-UNREAD`, LANGUAGE §8.5, decided here, whatever the asks reach).
7. **Classify the moves.** A move with `reads` is a decision, every other a plan (LANGUAGE §5.14.1). Mark every running read (`bal(x)`, `bal(x, d)` at any day, a projection `from t` at any t (the engine proves no day earlier than another, so a plan that reads a balance is written as a decision), `flows` of a place or a decision, a decision's legs, day or attributes, its existence where its `when` reads running state, a field of it read through a `fulfils` of any row of any version that names it, a binding over a decision's movements or over `pads`) and propagate the mark through defs. A plan that reaches a mark, a decision that reaches a running read or a projection of a place or movement it doesn't declare, a decision that declares a read it never makes, and a decision whose day reaches a mark are refused (`LOAD-READS`). A def that reaches a mark and that a decision reaches is **walk-bound**: its cells carry the walk point (§3.2); in an ask, or a def no movement reaches, a plain `bal(x, d)` is the balance on day d at the ask's cut and a projection is its own walk (LANGUAGE §5.14.1). For each def that holds a projection, record the movements that depend on it, which its projection leaves out (LANGUAGE §5.14.1).
8. **Stratify.** Build the decision graph: an edge from m to m′ when m reads a place m′ changes (for a leg whose place is an expression, every place it can give, LANGUAGE §5.14.2) or reads m′'s legs, day or attributes, and m′ doesn't depend on m. Its strongly connected components with more than one move need a written `before` or `after` that breaks every cycle, checked where the days and places are known at load (`LOAD-ORDER`, LANGUAGE §8.3) and in the walk otherwise (`RUN-ORDER`, §4.2 step 3), where a component no written order breaks is one stratum; a `before` that contradicts a read of legs, or names a plan or an observation, is `LOAD-ORDER` (LANGUAGE §5.14.2). The strata are the layers of the resulting acyclic graph, observations and plans below every decision, but for an observation that names a decision's tuple of its own day, which is booked at that tuple's point (LANGUAGE §5.14.2, §5.19).
9. **Index the rows.** For each target, rows are grouped by the keys they state and sorted by span, readings by instant. Versions and rows are sorted by `known`, which gives the cut classes. `replace` lines are attached to the rows they replace; an overlap without `replace` is refused (`LOAD-OVERLAP`, `LOAD-REPLACE`, LANGUAGE §4.6). A `moves` line gives the moved version one governs span per cut class: before the moving version's `known`, its own; from it, the moved one. Each version's `enters` is kept for the `wording` pin (LANGUAGE §4.3, §5.3). Band tables are checked per version (`LOAD-BAND`). A version that states balance readings of a place without a gap role is refused (`LOAD-GAPROLE`). This check and `LOAD-COVERS` are made on the rows that stand, per world and cut class (LANGUAGE §5.19).
10. **Mark the random cone.** Every item that reaches a `dist` fact in a world, on the item graph, or through a place a random movement books into or a binding over `adjustments` that can hold one of its, is random in that world (LANGUAGE §5.16, §8.3): a scenario's rule or row can make an item random there alone. Each ask line is checked in the worlds it is evaluated in (LANGUAGE §5.18), and in no other. An ask line whose value is random that neither applies a query nor replays a path, and a projection a decision reaches that reads a random fact after the decision's day with neither a `random` clause (on the read or the line) nor a query around the read, where load sees it (LANGUAGE §5.16, §8.3), are refused (`LOAD-RANDOM`; otherwise at the read, `RUN-FUTURE`).
11. **Check the asks,** each in the worlds its line is evaluated in (LANGUAGE §5.18): the axes each one reaches, statically (`LOAD-FORKS`); orientation (`LOAD-ORIENT`); ask-only functions (`LOAD-ASKONLY`); the world (`LOAD-WORLD`); the law date (`LOAD-LAWDATE`).

**The order of the checks** (tally 2.1.2). Load stops at the first refusal it meets (LANGUAGE §8.3), and meets them in this order. It reads, splits and parses the files first, as LANGUAGE §8.3 says; a joint model's members are then read, pinned (`LOAD-PIN`) and loaded, each by these rules as a reality of its own, in the order of the `use` lines. Then five passes, each finished before the next:
1. **The headers:** one model header (`LOAD-HEADER`), one `tally` version (`LOAD-VERSION`), each scenario's `over` (`LOAD-SCENARIO`).
2. **The declarations,** one sort at a time in this order: the names (`LOAD-DUP`), the units, the kinds and their subkinds, the indexes, the axes, the versions' own lines (`known`, `moves`), the entries of things and keys, the declared types of inputs, bands, defs, fills and moves, the `place` sections, and a joint model's `same` lines between places (steps 2–4).
3. **The rows:** a key that is also an id; each version's `covers` and gap roles, its rows, readings and observed rows; their overlaps and `replace` lines; a joint model's other `same` lines; the scenarios' rows and lifespans; the band tables; each thing's price input (steps 2, 4, 9).
4. **The items' own checks:** the parts clauses and the priced kinds, with their price inputs' keys and units (LANGUAGE §5.10); then the moves, the fills, the defs, the bands and the asks, one sort at a time in that order, each item whole: its names, types, units and literals (steps 2–3), and the reads it records for the item graph (step 5).
5. **The checks across items:** the price inputs, the random rows and a scenario's expression rows; the literal rule on four-digit literals and the key lists; the item graph (step 6); the decisions' graph and its strata (steps 7–8); the days and periods load sees, the law dates; the random cone (step 10); what a scenario's items reach.

A pass that walks the sections or the items takes them by full path and line (the files in step 1's order, a scenario's own files after its base's), one item whole before the next. Two refusals in one item print in the order its check meets them, and so do the refusals of a pass that walks something else (the rows of one input, the item graph, the decisions' graph, the random cone): this definition fixes neither order further.

### 3.2 Cells and the memo

Every value is a **cell**: an item at keys, in a context.

```
cell    = (item, keys, context)
context = (law date class, cut class, axis options, pin set, world, clauses, path [, reader] [, walk point] [, projection])
```

The **walk point** (day, stratum, movement, keys) is in the context only of a walk-bound def, one that reaches a running read (LANGUAGE §5.14.1). Each decision that reads it gets a cell of its own at its point of the walk, so two decisions on one day never share a value computed before the first of them booked. The **projection** (holder, day t) is in the context of a cell evaluated inside a projection's walk (§4.3).

- **The context is trimmed** to what the item can depend on, which the item graph tells statically:
  - an item that no random fact reaches has no path in its context, so all paths share it;
  - an item that reaches no axis has no axis options, and one that reaches no random fact or `maybe` kind has no clauses;
  - an item that no pin reaches shares the unpinned cell. A pin set is keyed by the pins' **values**: a pin given by an expression (LANGUAGE §5.11) is evaluated first, without that `as if`, and its value enters the key, an ≈ value with its interval, so two expressions with one value share their cells. The register of a pin's expression goes on the ask's `pinned:` entry, not on the cells (LANGUAGE §8.2);
  - an item that reads no scenario's versions shares the base's cell;
  - an item's cut class is the interval between the `known` dates of the versions and rows in its cone, so a version that the item's cone doesn't read doesn't divide its cells (`PERFORMANCE.md` §3);
  - an item that reaches no leg has no reader; any other's is the movement, as of its booking, or the asks.
- **The law date is a class.** It is the interval between consecutive boundaries of the governs spans of the rows and rules the item reaches and of the lifespans of the things at the keys it reads (LANGUAGE §4.6 step 5), with the spans in force at the cell's cut (after `moves` and `replace`). Every law date inside one interval gives the same value. A stretch of law dates over which the rows and rules the item reaches don't change is one class even where no row covers it, so a window `at` inside such a stretch is read once, at its first day inside the window, and gives one hole, which names that day (LANGUAGE §4.6 step 5).
- **The memo maps cells to results.** A result is a value, a hole or a refusal, with its register and its **read set**: every read its value depends on, each named by what can change it (tally 2.1.6). The read set is what makes changes (§5), invalidation (`PERFORMANCE.md` §4), `inputs-of` and `readers-of` exact, so it leaves out no read:
  - **rows:** each row it read (an input's row, a reading, an observed row, by version and row id), each band row, each entry of a thing that a `lifespan` read takes (LANGUAGE §5.7), and each input read at keys where no row was chosen (the gap rule's read, LANGUAGE §4.6);
  - **rules:** each rule whose `when` or value it evaluated, by its id and the version that holds it, as a row is;
  - **cells:** each cell it read, by its key; that cell's own reads stay in its own set;
  - **walk reads:** each balance or `flows` of a place, and each `flows` of a decision, by (place or move, unit, day or span, cut, and the walk point of a walk-bound cell), and each projection by (holder, place, t, d, clauses) (§4.2, §4.3);
  - **movement reads:** each movement instance it read, by (move, keys) and what it read of it (a leg, its day, an attribute, whether it exists), and each `flows(m[keys], span)` by (move, span) (§4.1);
  - **bindings:** each binding or aggregate over a kind, an event kind or an index, by (kind or index, day or span), which an entry, a movement or a key added there changes.

  What the walk, the plan pass, changes, links or sayings read for a movement is that movement's, whichever cell first needed it: a walk read names the walk, and the walk's own reads are those of the movements it books.
- **An interval's end** (LANGUAGE §7.3) is held exactly while neither part of its fraction passes 262 144 bits, else rounded outward by less than 2^−32 of the width squared over the value's size (16 384 leading bits at most); nearer to 0 than 2^−65536, as 0 or ±2^−65536.
- **Evaluation is demand-driven.** A cell is computed the first time something needs it. A recurrence is computed iteratively in key order (from the last key for reads at later keys, LANGUAGE §5.11), never by recursion on a stack, so a 12 000-day index needs no deep stack.

### 3.3 The order of a run

For each distinct (cut class, world, pin set, clauses, axis options) the asks need, where the axis options are those of the axes the moves reach (an axis no move reaches doesn't split the timeline, trimmed as cells are, §3.2):
1. **The plan pass** (§4.1): every payment of a plan, its parts, the rows and sayings that answer them, and the days of what is left (§5), in dependency order.
2. **The day walk** (§4.2): readings, observations, plans and decisions, day by day, from S to E.
3. **The asks:** each reads cells and the finished walk; no read starts another.

The plan pass and the day walk run only if something the asks need reaches a place, a move or a balance. A model with no places, such as most law cases, runs only its asks. An ask of any form fans out as LANGUAGE §5.5 says, under the cap of `LOAD-FORKS`.

---

## 4. The plan pass, the day walk and projections

### 4.1 The plan pass

For each plan move m, in the dependency order of the item graph:
1. **Enumerate** its instances over its binding tuples. A binding over a kind gives the things alive on the bind's day or span, a binding over an event kind the movements dated in its span, observed and planned (LANGUAGE §5.7). Each binding's `where` is read for its tuple at the move's `at`, at the ask's cut K, as `on` is (§5 step 1) (LANGUAGE §5.14).
2. **For each instance,** read its existence (LANGUAGE §5.14), then the legs' amounts and places and the attributes at K (§5, LANGUAGE §5.14.3). A hole day, `when` or `at` makes a hole movement (LANGUAGE §5.14); a refused key's `where`, `when`, attribute or `for`, its `at` or a domain that keeps it unread (LANGUAGE §4.3), makes a refused movement, whose day and legs' places are still read (LANGUAGE §8.4, tally 2.1.6). An amount of 0 moves nothing, and one below 0 counts as 0.
3. **Classify** the instance:
   - dated outside [S, E]: kept for bindings, and after E for `flows` (`flows` over days before S is `HOLE-PRERUN`, §2), not counted unless a row or a saying puts it inside, listed (`left out:`);
   - of a `maybe` kind that no row names: kept as `uncertain` (§1);
   - otherwise what its rows moved is theirs, and what is left counts on its open days (§5).

Plans read other plans through `flows(m[keys], span)`, their legs and attributes, and bindings over their kinds; never a place's running balance (`LOAD-READS`). The instance graph is acyclic, by the item graph's check plus the guard on time keys. Movements are sorted by (day, stratum, move id, keys in index order, things and an open index's keys in the text order of their stable ids, LANGUAGE §2.5), each term compared as its own type, never as text: a day as a date (a hole day after every day, 9999-12-31 included, tally 2.1.6), a stratum and a key position as numbers (tally 2.1.2). A day's observations and changes come before its plans, by their input's or move's id and then their row's id or the changed payment and leg, and its pads after its decisions; the order changes no balance and no set of refused places, since a day's plans read nothing running and a place's sign rule is checked after them all (§4.2 step 5); of several refusals at one place on one day, the first in this order, each term typed, is the one its reads print (tally 2.1.6).

### 4.2 The day walk

The walk is a fold over days. It starts at S from the opening readings (LANGUAGE §5.10, §5.19). For each day t from S to E:
0. **Readings at the start of the day.** Each `opening` reading at `t start` that the cut sees anchors its place, and each `stated` reading there pads or anchors it (LANGUAGE §5.10, §5.19; §6.1).
1. **Observations.** Book the ends of observations dated t (LANGUAGE §5.19), except of one that names a decision's tuple dated t: it is booked at that tuple's point in step 3, whether or not the tuple exists there, so the decisions before it that day see the balance without it. Every other observation is booked here.
2. **Plans.** Book what of the plan pass's payments moves on t, a figure or, within the open days, an unknown (§5). Each leg moves its unit from its `from` to its `to`.
3. **Decisions.** Run the decision instances due on t, stratum by stratum (§3.1 step 8): inside a stratum, the instances due on t are ordered by the places their legs give on t (LANGUAGE §5.14.2): one that reads a place another changes runs after it, and two that read what each other changes run in the `before`/`after` order or the move's `ties by` (`RUN-ORDER`, `RUN-TIE` otherwise); the others are independent, and an instance whose `when` is false orders nothing. An instance whose day is a hole doesn't run and is never waited for: a read of its legs is that hole (LANGUAGE §5.14). The rows that name a tuple due on t, dated t, are booked at its point, whether or not it exists or is refused there. Each one:
   - evaluates its `when` and amounts with running reads at this point of the walk, its law and facts at cut min(t, K) and its projections as of day t (§4.3);
   - books its legs at once, so the next decision sees them;
   - where its payment is over or its rows pay it (LANGUAGE §5.14.3), is worked out all the same, against the balances less its own rows (one dated before t was booked on its own day, step 1), and what its rows moved is what is booked, those dated t at this point ("did we follow the rule?", N-1221).
4. **Close the day.** The day's readings at `t end` that the cut sees pad or anchor their places (§6.1). Then each place's end-of-day balance is stored as a change point. Balances are step functions, so only days with movements or readings cost anything.
5. **Check the places.**
   - The sign rule is checked at the points LANGUAGE §5.10 states, which fall in these steps so: the legs of steps 0–2 (pads at the start, observations, plans) together, against the balance they leave; then, in step 3, each decision's legs together (or the observations booked at its point), as they are booked; then, in step 4, the closing readings together. A balance that breaks its kind's sign rule refuses the legs at the place that brought it there (`RUN-PLACE`): in steps 0–2, each leg of that batch at the place; in step 3, that decision's legs at the place; in step 4, the closing pads at the place. A reading's own place and a thing outside its lifespan are tested as LANGUAGE §5.10 and §5.7 say. A refused leg isn't booked, so no later movement or decision that day sees it. A batch is checked on its amounts as if none were refused; a leg it refuses is then refused for every read of it, the batch's own amounts included. The place's balance is refused from that point up to its next reading, whether a leg, a reading's pad or an anchor broke the rule (tally 2.1.8), and the refused leg reaches as LANGUAGE §8 says.
   - A place whose lifespan ends on t and whose positions aren't all zero at the close is refused from t on (`RUN-LIFESPAN`).
   - Each check is made only where the balance is known; a hole balance prints its hole when asked.

**Parts in the walk** (tally 2.1, LANGUAGE §3.6, §5.14). A place whose kind keeps parts carries them in the walk's state, per (place, unit), beside its balance; a place whose kind keeps none carries nothing more.
- **Steps 0–2 are one batch** at each such place: its pads at the start, observations and plans take from its parts together, one take per place over every outflow of the batch there (LANGUAGE §5.14), the batch's arrivals among its supplies; the takes are computed in the order of the reads among them, a cycle broken or refused as LANGUAGE §5.14.2 says. Each arrival is labelled when it is booked: the walk runs the place kind's arrival rule there, its law at its movement's day (`at m.day`, LANGUAGE §3.6) and the cut K, its parts read at the start of the day or earlier (LANGUAGE §5.14.1).
- **In step 3** a decision's legs take and arrive at its point, against the parts as they stand then, and so do the observations booked at its point.
- **In step 5** a part labelled to a party on a day outside its lifespan refuses the leg that brought it (`RUN-LIFESPAN`), and a party whose lifespan ends on t and that holds a part at the close of t refuses that part's place from t on (`RUN-LIFESPAN`), after the day's whole order.
- **Holes.** An undecided take merges what it could reach into one hole part, its total known (LANGUAGE §8.1); a read of parts that a hole part may hold is a hole, and the total is not.

**Holes in the walk.** A movement whose amount or `when` is a hole makes both ends' balances ranges from the first day it may fall on (LANGUAGE §8.1), one whose day is a hole makes them holes on every day (LANGUAGE §5.14), with its questions, up to the place's next reading as §6.1 says. A leg whose place is a hole books its known side, and every read of the unknown side is a hole naming it (LANGUAGE §5.14). Decisions that read a hole balance are holes in turn. A refused movement reaches as a hole movement does, the refusal in place of the hole (LANGUAGE §8, §8.4). Results about earlier days, and about other places, stand.

**Running reads in the walk** are LANGUAGE §5.14.1's table, read at this point of the day; `bal(x, d)` for d < t reads the stored change points.

**There is no fixed point and no iteration.** A decision never sees its own result or a later decision's that depends on it. The only iteration is one the law names, written as a bounded recurrence (LANGUAGE §5.11).

### 4.3 Projections

`bal(x, d) from t`, held by item P (a def, a decision's own expression, or an ask line), is computed as a walk of its own from day t to day d (LANGUAGE §5.14.1):
1. **Start** from x's balance at the start of day t in the main walk at cut K; read at a point of the walk on day t (a decision's read), from x's balance at that point, and count in step 2 only the movements not yet booked there (LANGUAGE §5.14.1). The projection's walk continues the walk it starts from: a read in it of days before its start (`bal(x, d)`, `flows` of a place or a decision over a span that starts before t, a binding over a decision's movements, a projection from an earlier day) takes those days from that walk, up to the point it starts after, and the rest from its own (tally 2.1.2).
2. **Count** every movement dated t through d whose instance doesn't depend on P: in an ask as known at K, in a decision, or a def one reaches, as known on t (its keys, `when`, day and amounts at cut min(t, K)). A random amount dated after t counts at the `random` clause's value, the read's or the ask line's, or under a closed-form query around the read; else a projection a decision reaches is refused, and an ask line's own projection counts its path's or course's draw (LANGUAGE §5.16). Uncertain movements count only under `with uncertain`. Rows and readings dated after t are unused, and a list ends at t. Decisions in the window run in the projection's own walk, stratum by stratum, reading its balances.
3. **Leave out,** in a decision's, the movements that depend on P (§3.1 step 7), and list those dated in the window in the register (`left out:`). An ask's leaves out none.

**Nesting is finite.** A chain of nested projections that comes back to a movement still being evaluated at the same cut and pins is refused (`RUN-CYCLE`).

**The common case is cheap.** When the window holds no decision that the projection counts, the projection is the start balance plus a prefix sum F of the plan movements as known on t, and the `min` of `bal(x, d) from t` over the days a .. b is a range minimum over F. F changes only as the cut min(t, K) rises with t, so one structure is updated in place, in walk order (`PERFORMANCE.md` §2.3). On a path, a projection that reaches random facts only through its clause is the same on every path, so F is computed once, in the shared layer (§7).

### 4.4 Ranges

A number that rests on open money is worked out over every way in which it may have gone (LANGUAGE §8.1). How is the interpreter's own: no method is laid down. What it owes is that each limit is proved: some way gives exactly it, and none goes beyond. So the limits are the same bytes from every interpreter. Open money moves in whole steps of its unit, so a strict bound is one step inside.

---

## 5. Payments: the cut, the parts, the open days

The rules are LANGUAGE §5.14.3 and §5.14.4. For a payment under an ask with cut K:
1. **Date it and work it out at K:** its `on`, giving t, then its `when` and its legs. A decision's `when`, law, facts and projections are read at κ = min(t, K), a hole where t is one; its balances and parts are those of its point of the walk at K (§4.2), so a row or a reading that a later cut sees can change what it decides (§9 invariant 5).
2. **Find what changed it.** Only a plan's payment is measured. Its **changes** come from the versions and rows V known after its due day (of a window, the last) and by K; those with one `known` are one step, and one that touches nothing in the payment's read set (§3.2), at any cut between, is skipped. In `known` order, each step's δ for a leg is the sum with V less the sum before it, an amount nobody told cancelling against itself; a payment that isn't there counts as 0. A δ other than 0 is the movement `adjustments[<move>[keys].<leg>, <V>]`, dated V.known, printed with the ids of all of the step's versions that touch the read set, in ASCII order. A sum that was a hole and is told makes none. A sum that is refused on either side makes δ refused (LANGUAGE §8).
3. **Cut it into parts.** Without a settling movement a leg is one part: the sum at K, on the payment's day. With some, the sum known on the due day, and whatever of the changes no movement settles, stay on that day, and each planned movement whose `fulfils` names a change is a part on its own day, between its own places. One with no legs settles the whole change with nothing. A δ below 0 first takes off what of the parts hadn't moved by the end of V.known, the latest first; only the rest is given back, on the settling movement's day. Where that hangs on open money, so does the size of the part.
4. **Fill it from its rows** (LANGUAGE §5.19), those known by K, by day and then id. Each fills the parts, first what no saying has moved, the earliest first; one that runs against the payment takes back from the latest. What is more than the parts hold was paid above, by the last row, or, of rows of one day, by any of them.
5. **Apply its saying,** the one that holds (LANGUAGE §5.14.4): it shares its sums over what is left of the parts, the earliest first, and over what was paid above, the latest first.
6. **What is left of each part is open.** Its open days and its kind's word give, for each instant of the walk, how much of it has moved: nothing, all of it, or an unknown, at least what had moved at the instant before and at most the part; up to the end of V.known, at most what was asked before a V that took off, and what had then moved beyond the part was paid above. It is one unknown under every reader, and in every world in which the part asks for the same.

A payment reads others through `flows`, their legs and `observed`; load has checked that these reads make no circle (§3.1 step 6).

**Example (synthetic).** A move of an `owed` kind pays a fixed sum monthly through 2027; a version known 2028-03-01 governs 2027 and cuts the sum to 0. Rows paid every month.
- Each 2027 payment now asks for nothing, and has a change of −amount dated 2028-03-01. What its row paid was paid above, and isn't said to have come back: a range, with its question.
- Where the source waives repayment, a move with no legs fulfils each change, and the payments stand.
- Where it claws the sum back in four instalments, a move keyed by the change and the instalment, its legs turned round, fulfils each change; each instalment is a part that gives back on its own day.

---

## 6. Replay against reality and the residual ledger

### 6.1 The past

What moves a place's money on a day is LANGUAGE §5.19's: its rows, and on a day no list holds what is open besides (§5).

The balance at S comes from `opening`, and from each `stated` reading on, by its version's gap role (below). Observed rows dated before S are seen by bindings and fills and booked by none, so history before the run is given without being walked (LANGUAGE §5.19). So the past is real wherever a statement lists it, elsewhere it is what rows tell and the plan asks for, and every movement says which it is (N-1201).

**Booking observations** (LANGUAGE §5.19).
- A transfer on two statements is two rows stated `same`, one movement, which books each end once, from its own statement.
- An observation pays the payment its `fulfils` names, by the name alone; a name the model doesn't hold is the residual ledger's alone to report (§6.3).
- An observation that names a payment of a `maybe` kind makes it count.

**Readings** (LANGUAGE §5.19). A `stated[x]` reading that the cut K sees is applied at its instant in the walk (§4.2): at the start of its day or at the close. Its **gap** is the reading less the balance the walk reached at that instant, had nothing moved that isn't said. Its version's gap role says what follows:
- **`pad x from y`:** a movement of the prelude kind `pads` (into x when the gap is positive), with id `pads:<version>:<x>@<instant>` and status `pad`, as LANGUAGE §5.19 says.
- **`anchor x`:** x's balance is set to the reading, and no other place changes; the gap is an `anchor:` entry too (LANGUAGE §8.2).

- **What isn't known** before the instant stops there, or not, as LANGUAGE §5.19 says. An amount nobody told, or a refused movement, that counts before it makes the gap, and so a pad's amount, unknown or refused too.
- **Decisions.** A reading at the close of D is applied after D's decisions, so it never changes a decision dated on or before D; a decision after it reads the stated balance through the walk, under every cut that sees the row (§9 invariant 5).
- **Cuts:** LANGUAGE §4.5.

### 6.2 The modelled past

In the modelled past every payment counts whole, as its rule says at K (a decision's at its own cut), on its rule's day, and no row does (N-1202). A decision's is computed against the real balances less its own rows (§4.2 step 3). It is kept beside the timeline and never booked, so the model's version of the past can't double the real one.

**`bal(x, d) modelled`** (LANGUAGE §5.19) is x's balance in that account.

Law for the past reads observations and facts, not the modelled past (N-1203):
- A def that needs what was really paid reads `flows` of a place, or `observed(m[k])`.
- A def that needs a payslip reads the payslip's rows.

### 6.3 The residual ledger

`ask q: residuals x span [by f]` compares, for place x over the span, the model at the ask's cut K with the observations as known on the model's `on` date, their `same` lines, links and covers with them. A place of unit `any` gives one ledger per unit, in the order of the units' ids. The model there is the modelled past (§6.2), with each part that a settled change made (§5) on its own day.
- When K = `on`, this is the replay.
- When K is earlier, it is the backtest of the forecast over [K, E] (§8).
- A day no statement covers for x prints no line, since nothing states x's observations there complete (LANGUAGE §5.19); a payment dated there that an observation names is compared all the same, its matched line on the payment's day.
- A pair of rows stated `same` is one movement (LANGUAGE §5.19): the ledger lists it once, on one line; an unexplained line names both rows.
- A period that E cuts holds its days through E; the days after E are one line, a hole `after the run's end` (`HOLE-POSTRUN`, §2; tally 2.1.7).

Each line of the ledger is one of:

| Line | When | Shows |
|---|---|---|
| **matched** | a payment that one or more observations pay, unless it is short | the amount difference (observed − model) and the timing difference (observation day − the payment's day); for a converted movement, the rate and both amounts |
| **expected but missing** | a payment in the span that no observation pays | its amounts and day |
| **unexplained** | an observation that names no payment, or one the model at K doesn't hold (one that only a version known after K makes: the forecast didn't expect it) | the observation |
| **short** | a payment whose observations sum to less than its amount | the amount difference (observed − model, as a matched line's), the remainder and a question: `when does the rest arrive, or is it written off?` (N-1206) |
| **balance** | every `stated` reading of x, at its instant, whatever its gap (0.00 included; a hole when the gap is one), marked `padded` or `anchored` | the gap, stated − booked: a gap or a duplicate in the import, or, where days nobody listed lie between the last reading and this one, the plan of those days against the real one. Each reading gives its own line, so drift points at its period; the pad or the anchor then makes x's balance the statement's, so the gap isn't carried into later lines. At a place that keeps parts (tally 2.1), a reading that states parts also shows each stated part's gap, `of <q>`, and the unstated rest's, `rest`, each stated − booked, in the order of the reading's rows (LANGUAGE §5.19) |

- **Grouping.** Lines are grouped by month and by move id, or with `by f` by a field of the observed input (a category, a counterparty). A line's month is its own day's: the payment's day for a matched, expected-but-missing or short line (for one whose day is a hole, the day of the last observation that pays it, `observed(m[k]).day`), the observation's day for an unexplained one, the reading's for a balance line. A payment that no observation pays whose day is a hole prints an expected-but-missing line in a group of its own named `?`, first among the groups, with its day's questions; it counts in no month's totals. Unexplained observations form one group per month named `unexplained`; with `by f`, they go by the field's value, in a group printed `<f> <value>`, and so does a matched line whose observations agree on it; a line with no observation, or whose observations disagree on f or lack it, goes by its move id, in a group printed `move <id>`. Balance lines form one group per month named `balance`.
- **Zero lines.** A matched line and a balance line print whatever their difference, 0.00 included. An instance of amount 0 with no observation moves nothing and prints no line, though it exists (LANGUAGE §5.14).
- **Signs.** Every amount is signed as a flow into x: in +, out −. A matched or short line's difference is observed − model; an expected but missing line's is − model; an unexplained line's is the observation; a balance line's is stated − booked. A hole on either side makes the difference a hole; a hole day of a payment that observations pay is answered by them.
- **Totals.** Each group gives the model's total, the observations' total and the difference, so a caller's "pay in December 2025: model 13 611.54, bank 16 611.54" is one group line. A balance group gives the booked balances as its model total and the stated ones as its observed total.
- **Order.** Groups are sorted by the absolute value of their total difference, and lines in a group by their own, biggest first (N-1223). Holes come first, since a hole may be any size, among themselves by their first question (LANGUAGE §8.1). Remaining ties go by month, then group name, then the movement order of §4.1, each term compared as its own type (tally 2.1.2).
- **Cost.** It is computed from the timeline and the modelled past, with no re-evaluation.

### 6.4 The fitting loop

A caller fits a parameter by replaying history many times (N-2005). Each step is:
1. pin one input with `with`;
2. replay;
3. read the residuals.

The pin's cone is the only thing recomputed:
- cells outside it keep their memo;
- the observations' booking is shared, since observations are inputs that no pin reaches;
- the day walk restarts at the first day whose movements changed.

`PERFORMANCE.md` §4 gives the cost.

---

## 7. Paths

An ask with `paths N seed S` runs N paths (N ≤ 100 000, `REQ-PATHS`).

1. **The shared part.** Cells that no random fact reaches are computed once and shared by every path: the brackets, the indexation, every input, every plan that no random fact reaches, and the projections that reach random facts only through their `random` clause (§4.3).
2. **Per path p,** in its own memo layer over the shared one:
   - each random fact's sample is the value at its address (LANGUAGE §5.16);
   - the random-dependent plan instances are recomputed;
   - the day walk runs if any balance or decision depends on a sample;
   - the ask's per-path terms are evaluated.

   **Law per path** is just this: law defs in the random cone are cells of the path's layer (E-R-20).
3. **Keep the terms, drop the path.** Each path's ask terms are kept (N values per term), with the `where` of each query; its timeline is dropped. A path is recomputed alone on demand, because it is a pure function of its seed and number (`path p`, N-1406).
4. **Statistics.** `share`, `mean` and `quantile`, the standard errors of `share`, `mean` and `quantile`, the count of paths a `where` leaves, and the horizon, are computed over the kept terms as LANGUAGE §5.16 says. There is no verdict (D-11).
5. **Workers.** Paths are split into contiguous blocks, one per worker, and merged in path order. The number of workers changes nothing (LANGUAGE §7.1).

**Closed forms.** A query without `paths` that LANGUAGE §5.16's table gives reads the distribution's own functions, exact or correctly rounded.

**Courses.** Any other query without `paths` is answered by its courses (LANGUAGE §5.16). Each has a memo layer as a path has, its draws chosen and not sampled, and its day walk, unlike §3.3's, goes only as far as the last day the argument reads. The terms are kept with their chances, exact rationals, so they add up in any order; the count is decided before a hole or a refusal prints.

**Scenarios and `as if` share paths.** Addresses don't name the world or the pins, so a scenario and its base see the same uniforms on every path, and their difference has low variance (common random numbers, N-1302).

**Lifetimes** (E-CHG-08) need nothing special:
- an age at death is a random fact per person, `input death_age[p in persons]: dist year`;
- `alive[p, m]` is a def that compares it with the person's age;
- the instances that end at death have `when alive[p, m]`.

The address is keyed by the person, so it is the same in every scenario. The person's lifespan stays a fact: a thing's existence is never sampled (LANGUAGE §10).

**By hand.** Sample pins make a path exact (LANGUAGE §5.16). A pinned path is a plain deterministic run.

---

## 8. The evaluation layer and its scores

The evaluation layer judges forecasts against what happened. It is not a separate mode. It is a set of asks that evaluate a forecast inside `as if {known K}` and the outcome outside it:

```
ask crps_sep: crps(bal(wallet, 2026-09-30) as if {known 2026-03-31}, bal(wallet, 2026-09-30)) law 2026-09-30 paths 1000 seed 7 orient lower
```

- Inside `as if {known K}`, versions and rows known after K are masked, observations in [K, E] included. **The evaluation window can't leak into the forecast;** the language enforces it, not a convention (T-16).
- Outside, the outcome is read at the ask's own cut (the run's stated cut, `on`, or the one its `as known` states), from the observations.
- **Rolling origins** are an index of cut dates. The pin takes an expression, `as if {known origin_day[o]}`, and an aggregate runs over the origins. Each origin is one cut class (`PERFORMANCE.md` §3).

**Scores** are the built-ins and expressions of LANGUAGE §5.15, each ask stating its direction as LANGUAGE §5.15 requires (`orient`):
- the CRPS of samples, path values included, is exact, and that of normal forecasts closed-form;
- interval scores, weighted interval scores and skill scores are expressions;
- coverage is judged against exact binomial ranges, through `binomial`'s exact `cdf` and `quantile`;
- actual-to-expected ratios are counts and amounts with their ranges (E-CHG-10).

**Oracle tests** for path statistics (E-CHG-13) are `check` asks:
- the statistic is an ask term, written inline in the `check`: n/N for a `share`, the value for a `mean` or a `quantile`;
- its standard error, the oracle and the tolerance (4·SE plus the step bias plus the oracle's own error) are each a def or a row, with the standard error taken at the oracle. The **step bias** is a figure, stated by the model, on how far the scheme's time step moves the statistic's mean from the oracle;
- a parameter's sample pinned for the test is listed in the register (`pinned sample:`), so a forecast can't carry it unseen.

**What the layer can't do:** the log score of paths, which the model writes as a hole with its reason (LANGUAGE §5.15).

**When "n in N futures" may be said**. Tally prints the figures a verdict needs, "n of N", the standard error and the horizon, and no verdict of its own (D-11, LC-28): whether a frequency may be said is a rule the model or its reader writes over those figures, as a `check` whose ask term is the statistic, its bound a def or a row (a statistic over paths stands only in an ask, LANGUAGE §5.16), and the caller words its result. A precision test (Agresti–Coull, two standard errors at most 0.05) is an expression over n and N that any model can write.

---

## 9. Invariants checked on every run

These hold by construction. The engine checks them anyway, cheaply, on every run, because a failure means an engine bug. A failure refuses the whole result with `ENGINE-INVARIANT`, the invariant and the first day and place where it fails. It is never printed as an answer.

1. **Conservation.** For each unit, on each day, the two ends of each leg that moves on one day sum to zero, outside places and pads included; a leg whose ends have days or amounts of their own (LANGUAGE §5.19) is left out, and `WARN-LEGS` prints an amount unmatched; so is a leg whose place is a hole, which books its known side only (LANGUAGE §5.14; tally 2.1.2). So the balances sum to the openings plus the anchors' gaps (§6.1) wherever these are known; a place with no `opening` reading breaks nothing.
2. **Net worth moves only at the boundary, with a price, or at an anchor.** For the set of all places that aren't outside, the day's change in total worth equals the movements across the boundary (pads from an outside place included) plus the revaluation of positions that day, plus that day's anchor gaps, stated − booked (§6.1), which the ledger shows as balance lines.
3. **A scenario changes nothing before its `from` that it doesn't list.** Every movement and balance before D equals the base run's, except the movements that read the scenario's facts (a decision's projection over a scenario row known by its day, a read at a law date from D, `lifespan(k)` of a thing whose lifespan the scenario changes, a binding over a span that reaches D; LANGUAGE §6.4), listed (LANGUAGE §8.2 `before from:`), and what follows from them (LANGUAGE §6.4).
4. **Asks move no money.** The timeline is the same before and after the asks are answered. Moves inside `as if` are computed and never booked.
5. **A decision keeps its law.** The law, facts and projections a decision reads are those of its day, under every K (§5). Its balances and parts are the walk's of its cut K, so observations and readings that a later cut sees, and a later version that changes whose past money was, can change what it reads and books (§4.2, §6.1); a reading never changes a decision dated on or before its instant.
6. **Things hold nothing outside their lifespans.** Every position of a place is zero before its lifespan starts and after it ends (LANGUAGE §5.7).

The test suite adds **determinism**: every case is run twice, with 1 and with 6 workers, and the results must be the same (E-R-16, N-1401).

---

## 10. Explanation and tracing

**`explain ref`** prints the derivation in the order of LANGUAGE §5.18 (N-1701):

| Of | It prints |
|---|---|
| a def cell | its rules and causes in LANGUAGE §5.18's explanation order, the winner with its `v` version and source; the register |
| a movement instance | its class (plan or decision), its day, the cut it is read at and leg derivations; a cause that is its day prints its day's derivation; for a decision, its stratum and what it read at its walk point; for a plan's payment, each later version with its δ, the change it made and what settles it; the rows and the saying that answer it, and what is open |
| a balance | its last reading with its gap role, version, source and gap (§6.1, §6.3), or the opening, and every movement since, up to that day, grouped by day, with each movement's status and id |
| a projection | its holder and day t, the start balance, the movements it counted with the clauses applied, and the movements it left out (§4.3) |
| a path value | the seed and path number, the samples it reached in canonical order, and the derivation on that path |
| a fill take | the fill's `v` version if it has one, the arcs in order, the remaining supply and demand before and after each take |
| a walk-bound def | the cell at each walk point where a decision read it, in walk order, each with its point (day, stratum, movement, keys) and explained as a def cell (above), its running reads as balances up to that point; with none, that nothing read it at those keys |
| an `as if` | the pins with their values (a pin given by an expression, with its derivation outside the `as if`), and the derivation inside them beside the one outside |

**Tracing isn't recorded during bulk runs.**
- `explain` re-evaluates the cell's cone with tracing on. The run is deterministic, so the traced value equals the stored one, and the memo supplies the cells it read.
- A path is replayed alone (N-2004).

**Long derivations fold.** A cause that is a chain of more than 3 cells of one def, each read by the one before it (a recurrence), prints its first step, then one line `… <n> more steps of <x>, <k₂> .. <kₙ₋₁> …` where its second step would print, then its last step there; a cause only the folded steps read prints where it is next met. A chain of different defs doesn't fold (tally 2.1.7). Any step can be asked for with `explain x[k]`. A cause met again is referenced by its line, once under each line that reads it.

**`inputs-of ref`** (LANGUAGE §5.18) gives the rows of the read set; a walk or movement read in it stands for the rows behind what it counts: the openings, readings and observed rows of the places it reads, and the rows the movements it counts read for their days, `when`s and amounts (§3.2).

**`readers-of x`** is the inverse of the item graph (§3.1), static: every item with a path of edges to x, the direct readers first.

**The register** (LANGUAGE §8.2) is computed with each value, as the union of the registers of what it read. Sets are shared, so the union is cheap.

**Words for people.** The engine returns structured results: codes, values with units, source tags and the holes' questions, which are Polish in the household's model. A ready Polish sentence per result is made by the caller from these; the engine has no prose.

---

## 11. What the engine refuses

| Refusal | When | What happens |
|---|---|---|
| **Load refusals** (LANGUAGE §8.3) | the reality doesn't load | nothing runs. A broken reality never runs in part. `check` finds it before a caller keeps a change (`OPERATIONS.md` §2.3). A load error in a scenario file, or an ask's `LOAD-SCENARIO`, refuses only what `OPERATIONS.md` §2.1 says (LANGUAGE §6.4) |
| **Per-value refusals** (LANGUAGE §8.4) | a value can't be computed | printed at its key; it propagates and outranks holes |
| **Holes** (LANGUAGE §8.1) | a fact is missing | printed with their questions; other results stand |
| `REQ-ASK` | the request names an ask that doesn't exist (an ask in a file handed over with the reality that doesn't load is refused at load, LANGUAGE §8.3; `OPERATIONS.md` §3.1) | the request is refused, after load (a load refusal outranks it), in every shape of reality: `no ask <q>`, q the first such ask in the request's order, a member's ask named as asked (`a.q`, LANGUAGE §6.1), is the run's one result; nothing else prints (tally 2.1.3) |
| `REQ-CLOCK` | a cut an ask's literal states after `on` (in any form, LANGUAGE §5.11), in an ask load left standing | the request is refused, checked after load, which it doesn't outrank: `as known <D> is after the model's on <on>` (`with known <D> …` likewise) is the run's one result, as `REQ-ASK`'s |
| `REQ-PATHS` | more than 100 000 paths for one ask | the request is refused |
| `ENGINE-INVARIANT` | §9 fails | the whole result is refused, with the evidence |

**What the engine never does:**
- choose an option for the caller by a measure it wasn't given; a choice is an `argmin` over a finite set with a stated cost and tie-break, written by the household or the law, and a root is a `solve` (LANGUAGE §10);
- read a clock, or anything outside the reality and the request;
- write anything: the caller writes a reality's files and the store keeps them (`OPERATIONS.md` §1, §4);
- approximate without a stated precision;
- infer a link between an observation and a plan, or an identity between two things (LANGUAGE §5.19, §6.1);
- book a question's moves.
