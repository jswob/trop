//! A `diff` ask's result: its value in two worlds, key by key changed, added, removed or unchanged, then the register of both.
//! Spec: L §5.18 (`diff(e [for binds]) in S against B`: e evaluated in world S and in world B,
//! keyed by the binding tuple, a diff line in the world where its `where` is a hole printed as
//! that hole), §5.5 (tally 2.1.7 R8: an ask of any form fans out over the axes it reads, a
//! `diff`'s result being its set of lines, equal results under one head, no head when it reads
//! no axis), §6.4 (asking a scenario: a world below the reality's own hides the layers over
//! it; two worlds on two stacks, each side in the reality that holds its stack), §8.2 (the
//! register: `world: s` for each world evaluated), §8.4 (a run-time refusal prints in its
//! value's place); E §3.3.
//! Twin: engine/tools/refcore/ask.py (`answer_diff`, `diff_worlds`, `diff_lines`, `read_set`,
//! `diff_print`, `rkey`, `fmt_value`, `fmt_bind`), cli.py (`cross_stack_diff`) and check.py
//! (`_txt`, the key of a diff without bindings).
//! Invariants: a cell per combination, in refcore's order, each with its combination's layer
//! open only while it is evaluated (the ask's loop, `answer.rs` `tuple_lines`, or here for a
//! diff across two stacks); in a cell each world is evaluated in its own timeline,
//! entered and left around it, in the order written (S, then B); a key is its tuple's
//! variables, or the expression's text with no bindings; S's lines come in their order, then
//! B's keys that S lacks; two values are unchanged only when they are the same value, and a line
//! with a hole or a refusal only where what it read says the same in both worlds too, its rows
//! and rules by item, keys and value and its pins (tally 2.3.2, T2); a cell's register is the ask's pins' and both evaluations' entries;
//! a cell across two stacks is each side's at the options of the axes that side reads
//! (tally 2.1.8 R13, #186).

use std::collections::{BTreeMap, BTreeSet};

use super::answer::{Setting, item_text, tuple_key};
use super::axes::{Axes, Dated, result_lines};
use super::check::Printed;
use super::mentions::{Clauses, clause_read};
use super::register::{Dates, dated_lines, name_unknown_days};
use crate::eval::{Collected, Ctx, Engine, Entries, Entry, Env, Item, world_named};
use crate::hole::{Hole, spread};
use crate::model::{Reality, Value};
use crate::syntax::{Ask, Diff, Expr, Stop};
use crate::walk::invariant;

/// A world's side of a diff: its lines, each key with its value, in the order evaluated, and
/// the law date and cut the ask's clauses set there.
#[derive(Debug, Clone)]
struct Side {
    /// The lines.
    lines: Vec<Line>,
    /// The dates they are read at.
    dates: Dates,
}

/// A line of a world's side: its key, its value and what it read.
#[derive(Debug, Clone)]
struct Line {
    /// The key: its tuple's variables, or the expression's text.
    key: String,
    /// The value, or the refusal in its place.
    value: Item,
    /// What it read, its rows and rules with what each says.
    read: Collected,
}

/// The keys a diff counts by outcome.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Counts {
    /// In both worlds, with other values.
    changed: usize,
    /// Only in the world compared.
    added: usize,
    /// Only in the world compared against.
    removed: usize,
    /// In both worlds, with the same value.
    unchanged: usize,
}

/// One cell of a diff (refcore's `diff_worlds`): its combination of the axes the diff fans out
/// over, the lines of each world it evaluated, and what they read.
#[derive(Debug, Clone)]
struct Cell {
    /// Each axis's id with its option, the axes in id order; none when it fans out over none.
    options: Vec<(String, String)>,
    /// The lines of the world compared, where this cell evaluated it.
    ours: Option<Side>,
    /// The lines of the world compared against, where this cell evaluated it.
    theirs: Option<Side>,
    /// The register entries its evaluations met, the ask's clauses' in each world among them.
    met: Collected,
}

/// A diff's cells: the axes they fan out over and one cell per combination in refcore's order
/// (refcore's `answer_diff`, its `cells`). L §5.5.
#[derive(Debug)]
pub(super) struct Cells {
    /// The axes the cells fan out over; none when the diff reads none.
    axes: Option<Axes>,
    /// The cells, one per combination.
    each: Vec<Cell>,
}

/// A `diff` ask's result in `setting` (refcore's `answer_diff`, `diff_print`): the counts, a
/// line per key changed, added or removed, the register of both worlds, each with the ask's
/// clauses set in it; or the hole or the refusal of a clause there; the ask's loop fans it out
/// over the axes it reads, one combination's cell each. L §5.18, §5.5, §6.4.
///
/// # Errors
///
/// A refusal met at run; `NotBuilt` past what the engine builds.
pub(super) fn diff_result(
    m: &Reality,
    (ask, diff): (&Ask, &Diff),
    engine: &mut Engine,
    setting: &Setting<'_>,
) -> Result<Result<Printed, Item>, Stop> {
    let base = setting.world.base;
    match cell(m, (ask, diff), engine, (setting, base), (Vec::new(), None))? {
        Ok(made) => result(m, diff, &made, engine.entries()).map(Ok),
        Err(bad) => Ok(Err(bad)),
    }
}

/// A diff's cells, one per combination of the axes the ask fans out over: in each, the
/// diff's value in world `only` alone, the side this reality's stack holds; or the hole or the
/// refusal of a clause in one (refcore's `answer_diff`, `diff_worlds`, `_diff_only`). L §5.5,
/// §5.18, §6.4.
///
/// # Errors
///
/// A load refusal met at run; `NotBuilt` past what the engine builds.
pub(super) fn diff_cells(
    m: &Reality,
    (ask, diff): (&Ask, &Diff),
    engine: &mut Engine,
    setting: &Setting<'_>,
    only: &str,
) -> Result<Result<Cells, Item>, Stop> {
    let axes = Axes::of(m, ask)?;
    let combos = match &axes {
        None => vec![Vec::new()],
        Some(fanned) => fanned.combinations()?,
    };
    let mut each = Vec::with_capacity(combos.len());
    for combo in &combos {
        let options = match &axes {
            None => Vec::new(),
            Some(fanned) => fanned.options_of(combo)?,
        };
        let base = setting.clauses.base(m, (ask, engine), &options)?;
        engine.open_layer(m, base)?;
        let made = cell(
            m,
            (ask, diff),
            engine,
            (setting, base),
            (options, Some(only)),
        );
        engine.end_layer(base.layer, made.as_ref().err())?;
        match made? {
            Ok(made) => each.push(made),
            Err(bad) => return Ok(Err(bad)),
        }
    }
    Ok(Ok(Cells { axes, each }))
}

/// The cells of a diff whose two worlds sit on two stacks of scenarios, from `ours`, the side
/// of the world compared, and `theirs`, the other's, each answered in the reality that holds
/// its stack: one cell per combination of the axes either side reads, each side's at the
/// options of the axes it reads, the register both sides' (refcore's `cross_stack_diff`).
/// L §5.5, §6.4.
///
/// # Errors
///
/// `ENGINE-INVARIANT` for a side with no cell at a combination's options.
pub(super) fn crossed(m: &Reality, (ours, theirs): (&Cells, &Cells)) -> Result<Cells, Stop> {
    let mut ids: BTreeSet<String> = BTreeSet::new();
    for side in [ours, theirs] {
        ids.extend(side.axes.iter().flat_map(Axes::ids));
    }
    let axes = Axes::named(m, &ids)?;
    let every = match &axes {
        None => vec![Vec::new()],
        Some(fanned) => {
            let combos = fanned.combinations()?;
            let mut out = Vec::with_capacity(combos.len());
            for combo in &combos {
                out.push(fanned.options_of(combo)?);
            }
            out
        }
    };
    let mut each = Vec::with_capacity(every.len());
    for options in every {
        let left = ours.at(&options)?;
        let right = theirs.at(&options)?;
        let mut met = left.met.clone();
        met.merge(&right.met);
        each.push(Cell {
            options,
            ours: left.ours.clone(),
            theirs: right.theirs.clone(),
            met,
        });
    }
    Ok(Cells { axes, each })
}

impl Cells {
    /// Merges `brought`, what a binding tuple brought (the movements it binds), into every
    /// cell's register (L §8.2).
    pub(super) fn bring(&mut self, brought: &Collected) {
        for cell in &mut self.each {
            cell.met.merge(brought);
        }
    }

    /// The cell at the options of `options` of the axes this side reads.
    fn at(&self, options: &[(String, String)]) -> Result<&Cell, Stop> {
        let ids: BTreeSet<String> = self.axes.iter().flat_map(Axes::ids).collect();
        let wanted: Vec<(String, String)> = options
            .iter()
            .filter(|(axis, _)| ids.contains(axis))
            .cloned()
            .collect();
        self.each
            .iter()
            .find(|c| c.options == wanted)
            .ok_or_else(|| invariant("a diff's side with no cell at a combination"))
    }
}

/// A diff's lines from its cells under head `head`, the ask's id and a tuple's binding part:
/// its one result with no axis part when it reads no axis, else one line per distinct result
/// under a head naming its options, as a value's lines are (refcore's `diff_print`).
/// L §5.5, §5.18.
///
/// # Errors
///
/// `ENGINE-INVARIANT` for a cell with a side unevaluated.
pub(super) fn cells_lines(
    m: &Reality,
    (diff, head): (&Diff, &str),
    cells: &Cells,
    entries: &mut Entries,
) -> Result<Vec<String>, Stop> {
    let mut results: Vec<(usize, Dated)> = Vec::with_capacity(cells.each.len());
    for (at, cell) in cells.each.iter().enumerate() {
        let printed = result(m, diff, cell, entries)?;
        let dates = printed
            .sides
            .ok_or_else(|| invariant("a diff's result with no dates"))?;
        results.push((at, (printed, dates)));
    }
    if let Some(axes) = &cells.axes {
        let combos = axes.combinations()?;
        return result_lines((axes, &combos), head, &results, entries);
    }
    let [(_, (only, dates))] = results.as_slice() else {
        return Err(invariant(
            "a diff that reads no axis with other than one cell",
        ));
    };
    let mut out = only.lines(head);
    let mut met = only.met.clone();
    name_unknown_days((&mut met, entries), &only.unknown)?;
    let register = dated_lines((&met, entries), *dates)?;
    out.extend(register.into_iter().map(|l| format!("  {l}")));
    Ok(out)
}

/// One cell: the diff's value in each world it compares, or in `only` alone, with the
/// combination `options` it is evaluated in, whose clauses are read from `base`; or what a
/// clause is where it is no value in a world, a refusal before a hole (refcore's
/// `diff_worlds`). L §5.18, §6.4.
fn cell(
    m: &Reality,
    (ask, diff): (&Ask, &Diff),
    engine: &mut Engine,
    (setting, base): (&Setting<'_>, Ctx),
    (options, only): (Vec<(String, String)>, Option<&str>),
) -> Result<Result<Cell, Item>, Stop> {
    let mut met = Collected::default();
    let mut sides = [None, None];
    let mut holes: Vec<Hole> = Vec::new();
    for (slot, world) in sides.iter_mut().zip([&diff.world, &diff.against]) {
        if only.is_some_and(|w| w != world.as_str()) {
            continue;
        }
        let inside = base.in_world(world_named(m, world)?);
        let entered = setting
            .clauses
            .enter(m, (ask, engine), inside, Some(setting.env));
        let line = match clause_read(entered)? {
            Ok(line) => line,
            Err(Item::Value(Value::Hole(hole))) => {
                holes.push(hole);
                continue;
            }
            Err(refused) => return Ok(Err(refused)),
        };
        met.merge(&line.clauses);
        met.note(engine.entry_id(Entry {
            word: "world",
            text: world.to_owned(),
            figure: String::new(),
        })?);
        let lines = side_lines(m, diff, engine, (setting.env, line.ctx, &mut met))?;
        Clauses::leave(engine, &line, None)?;
        *slot = Some(Side {
            lines,
            dates: Dates::of(line.ctx),
        });
    }
    if let Some(hole) = spread(&holes.iter().map(Some).collect::<Vec<_>>()) {
        return Ok(Err(Item::Value(Value::Hole(hole))));
    }
    let [ours, theirs] = sides;
    Ok(Ok(Cell {
        options,
        ours,
        theirs,
        met,
    }))
}

/// A cell's result: its set of lines, the counts as its text and the lines `changed`,
/// `added` and `removed` under it (refcore's `diff_lines`). L §5.18, §5.5.
fn result(m: &Reality, diff: &Diff, cell: &Cell, entries: &Entries) -> Result<Printed, Stop> {
    let (Some(our_side), Some(their_side)) = (&cell.ours, &cell.theirs) else {
        return Err(invariant("a diff's cell with a world unevaluated"));
    };
    let (ours, theirs) = (&our_side.lines, &their_side.lines);
    // a key met twice in a world keeps its last value, as a dict of the lines does
    let ours_by: BTreeMap<&str, &Line> = ours.iter().map(|l| (l.key.as_str(), l)).collect();
    let theirs_by: BTreeMap<&str, &Line> = theirs.iter().map(|l| (l.key.as_str(), l)).collect();
    let mut counts = Counts::default();
    let mut lines = Vec::new();
    for line in ours {
        let (key, v) = (&line.key, &line.value);
        match theirs_by.get(key.as_str()) {
            Some(b) if unchanged(m, (line, b), entries)? => {
                counts.unchanged = one_more(counts.unchanged)?;
            }
            Some(b) => {
                counts.changed = one_more(counts.changed)?;
                lines.push(format!(
                    "  changed {key}: {} against {}",
                    item_text(m, v)?,
                    item_text(m, &b.value)?
                ));
            }
            None => {
                counts.added = one_more(counts.added)?;
                lines.push(format!("  added {key}: {}", item_text(m, v)?));
            }
        }
    }
    for Line { key, value: v, .. } in theirs {
        if !ours_by.contains_key(key.as_str()) {
            counts.removed = one_more(counts.removed)?;
            lines.push(format!("  removed {key}: {}", item_text(m, v)?));
        }
    }
    let text = format!(
        "diff in {} against {}: {} changed, {} added, {} removed, {} unchanged",
        diff.world, diff.against, counts.changed, counts.added, counts.removed, counts.unchanged
    );
    Ok(Printed {
        text,
        body: lines,
        bare: false,
        whole: true,
        alone: false,
        met: cell.met.clone(),
        sides: Some([our_side.dates, their_side.dates]),
        // the unknown days of the holes in both worlds' values (refcore's `diff_days`)
        unknown: super::check::hole_days(
            &ours
                .iter()
                .chain(theirs)
                .map(|line| &line.value)
                .collect::<Vec<_>>(),
        ),
    })
}

/// Whether a key's lines in the two worlds are one: the same value, and where it is a refusal
/// or prints a hole, what a `partial` line knows of it is the same too, and each row, rule, pin
/// and member the line read says the same in both, for two unknowns that print alike needn't be
/// one (refcore's `diff_lines`, `read_set`). L §5.18 (tally 2.3.2, T2), E §3.2.
fn unchanged(m: &Reality, (ours, theirs): (&Line, &Line), entries: &Entries) -> Result<bool, Stop> {
    if ours.value != theirs.value {
        return Ok(false);
    }
    let known = match &ours.value {
        Item::Refused(_) => false,
        Item::Value(v) => !v.holds_a_hole(),
    };
    Ok(known
        || (item_text(m, &ours.value)? == item_text(m, &theirs.value)?
            && ours.read.rows_say_the_same(&theirs.read)
            && pins(&ours.read, entries)? == pins(&theirs.read, entries)?))
}

/// The pins `read` met, each entry's text naming the pin and its value. L §8.2.
fn pins(read: &Collected, entries: &Entries) -> Result<BTreeSet<String>, Stop> {
    let mut out = BTreeSet::new();
    for id in read.ids() {
        let entry = entries.entry(*id)?;
        if entry.word == "pinned" {
            out.insert(entry.text.clone());
        }
    }
    Ok(out)
}

/// The lines of one world's side: the expression's text and its value with no bindings, else
/// a key per binding tuple, a tuple whose `where` is a hole printed as that hole, a domain that
/// is a hole one line of it, each of those two with what the `where`s or the domains read
/// (refcore's `answer_diff`, its loop; it keeps no read set for them). L §5.18.
fn side_lines(
    m: &Reality,
    diff: &Diff,
    engine: &mut Engine,
    (env, ctx, met): (&Env, Ctx, &mut Collected),
) -> Result<Vec<Line>, Stop> {
    let text = crate::load::expr_text(&diff.expr);
    // a world that doesn't declare a thing the expression names has no line for it, nor for
    // any tuple of its binding: those lines are `added` (231.R2, B4 and Q6, P37 on #241)
    if !declared_in(m, &diff.expr, ctx) {
        return Ok(Vec::new());
    }
    if diff.binds.is_empty() {
        return Ok(vec![one(m, (diff, text), engine, (env, ctx), met)?]);
    }
    // the diff's own binding, inside the ask's tuple (L §5.18, tally 2.1.8 R13)
    let (bound, read) = engine.tuples_read(m, &diff.binds, (env, ctx))?;
    let tuples = match bound {
        Err(hole) => {
            return Ok(vec![Line {
                key: text,
                value: Item::Value(Value::Hole(hole)),
                read,
            }]);
        }
        Ok(tuples) => tuples,
    };
    let filters: Vec<Expr> = diff.binds.iter().filter_map(|b| b.filter.clone()).collect();
    let mut lines = Vec::with_capacity(tuples.len());
    for tuple in tuples {
        met.merge(&tuple.brought);
        let key = tuple_key(m, &diff.binds, &tuple.env)?;
        let Some(hole) = tuple.unknown else {
            lines.push(one(m, (diff, key), engine, (&tuple.env, ctx), met)?);
            continue;
        };
        let (_, mut tested) = engine.line(m, &filters, &tuple.env, ctx)?;
        tested.merge(&tuple.brought);
        lines.push(Line {
            key,
            value: Item::Value(Value::Hole(hole)),
            read: tested,
        });
    }
    Ok(lines)
}

/// Whether world `ctx` declares every def and input expression `e` names: one a scenario's file
/// declares exists only in that scenario and those over it, so a world below it has no line
/// for the expression, and the diff's line is `added` (refcore's `declared_in_world`; L §6.4,
/// §5.18's diff row; 231.R2 on #241).
fn declared_in(m: &Reality, e: &Expr, ctx: Ctx) -> bool {
    let mut work = vec![e];
    while let Some(x) = work.pop() {
        if let Expr::Name(n) = x {
            let item = (m.defs.contains(n) || m.inputs.contains(n))
                && !m.scenarios.sees(ctx.world, Some(n));
            if item || !thing_declared(m, n, ctx) {
                return false;
            }
        }
        work.extend(crate::eval::expr_parts(x));
    }
    true
}

/// Whether world `ctx` declares thing `name` (a place, a kind's entry): its own section seen,
/// and an entry of it that world's versions state, or none of its entries a version's; a name
/// that is no thing is declared (L §6.4; B4, P37 on #241).
fn thing_declared(m: &Reality, name: &str, ctx: Ctx) -> bool {
    let Some(thing) = m.things.get(name) else {
        return true;
    };
    if !m.scenarios.sees(ctx.world, Some(name)) {
        return false;
    }
    if thing.entries.is_empty() {
        return true;
    }
    for entry in &thing.entries {
        match &entry.version {
            None => return true,
            Some(v) if m.scenarios.sees(ctx.world, Some(v)) => return true,
            Some(_) => {}
        }
    }
    false
}

/// The line `key` of the diff's expression at one tuple: its value or the run-time refusal it
/// met, what it read into `met` too (refcore's `one`). L §5.18, §8.4.
fn one(
    m: &Reality,
    (diff, key): (&Diff, String),
    engine: &mut Engine,
    (env, ctx): (&Env, Ctx),
    met: &mut Collected,
) -> Result<Line, Stop> {
    let (items, read) = engine.line(m, core::slice::from_ref(&diff.expr), env, ctx)?;
    met.merge(&read);
    let mut items = items.into_iter();
    match (items.next(), items.next()) {
        (Some(value), None) => Ok(Line { key, value, read }),
        _ => Err(invariant("a diff's value as other than one item")),
    }
}

/// One more key of an outcome.
fn one_more(n: usize) -> Result<usize, Stop> {
    n.checked_add(1)
        .ok_or_else(|| invariant("a count of a diff's keys"))
}

#[cfg(test)]
mod tests {
    use crate::api::{Asks, Files, Given, Request, run};

    /// A base whose unknown is `h`: what reads it beside other rows, bands, rules, movements.
    const BASE: &str = r#"model base
  tally 2
  on 2026-12-31
  start 2026-01-01
  end 2026-12-31

source s "invented"

unit PLN: currency minor 0.01

index ks = [k1, k2]

index tags = [t1, t2]

kind crew: parties

place konto: accounts PLN lives 2026-01-01..

place shop: accounts PLN lives 2026-01-01..

input h: money PLN

input x: money PLN

input lim[k in ks]: money PLN

input pct: num %

input low: money PLN

input high: money PLN

input bank: observed

band fee(x: money PLN): money PLN

def ruled: money PLN at reader
  rule a = h when x > low
  rule b beats a = low when x > high

def through: money PLN at reader
  rule base = h + x

version v
  cite s
  governs always
  known 2026-01-01
  h = ? "h"
  x = 5 PLN
  lim[k1] = 1 PLN
  lim[k2] = 2 PLN
  pct = 5 %
  low = 1 PLN
  high = 100 PLN
  fee: [0 PLN, 6 PLN) = 1 PLN
  fee: [6 PLN, inf) = 2 PLN
  opening[konto] = 10 PLN at 2026-01-01 start
  opening[shop] = 10 PLN at 2026-01-01 start
  bank[r1] = (on: 2026-02-01, kind: transfers, leg cash from konto to shop amount 4 PLN) "r1"
  crew + [ola] lives 2026-01-01..
"#;

    /// Scenario `name` over the base with `rows` replaced.
    fn scenario(name: &str, rows: &str) -> String {
        format!(
            "scenario {name} over base\n  tally 2\n  from 2026-01-01\n\nversion v{name}\n  \
             cite s\n  governs 2026-01-01..\n  known 2026-01-01\n{rows}"
        )
    }

    /// The head of `diff(e) in sa against <against>` and the lines under it that changed, `sa`
    /// and `sb` each the base with their rows; `against` may end in `partial`.
    fn compared((e, against): (&str, &str), (sa, sb): (&str, &str)) -> Vec<String> {
        let (world, partial) = against.split_once(' ').unwrap_or((against, ""));
        let given = [
            (
                "base.tally",
                format!(
                    "{BASE}\nask q: diff({e}) in sa against {world} law 2026-06-30 {partial}\n"
                ),
            ),
            ("sa.tally", scenario("sa", sa)),
            ("sb.tally", scenario("sb", sb)),
        ]
        .into_iter()
        .map(|(path, text)| Given {
            path: path.to_owned(),
            bytes: Some(text.into_bytes()),
        })
        .collect();
        run(Files::new(given), &Request::new(Asks::Every))
            .expect("an answer")
            .lines()
            .iter()
            .filter(|l| l.starts_with("q: ") || l.starts_with("  changed "))
            .map(|l| {
                l.replace("q: diff in sa against ", "")
                    .replace(", 0 added, 0 removed", "")
            })
            .collect()
    }

    /// Those of a single line `e` against the base, whose `h` is what both sides print.
    fn against_base(e: &str, rows: &str) -> String {
        let found = compared((e, "base"), (rows, "  replace high = 100 PLN\n"));
        let end = ": ?\"h\" (h) against ?\"h\" (h)";
        match found
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["base: 0 changed, 1 unchanged"] => "unchanged".to_owned(),
            ["base: 1 changed, 0 unchanged", line] if line.ends_with(end) => "changed".to_owned(),
            other => format!("{other:?}"),
        }
    }

    #[test]
    fn two_unknowns_are_one_only_where_what_they_read_says_the_same() {
        // L §5.18 (tally 2.3.2, T2): each side prints the hole of h; what else the line read
        // decides, by its item, keys and value, never by the version that states it
        for (e, rows, expected) in [
            ("h + x", "  replace x = 7 PLN\n", "changed"),
            ("h + x", "  replace x = 5.00 PLN\n", "unchanged"),
            ("h", "  replace x = 7 PLN\n", "unchanged"),
            ("through + h", "  replace x = 7 PLN\n", "changed"),
            ("h + low * pct", "  replace pct = 6 %\n", "changed"),
            ("h + low * pct", "  replace pct = 5.0 %\n", "unchanged"),
            ("h + lim[k1]", "  replace lim[k2] = 9 PLN\n", "unchanged"),
            ("ruled", "  replace x = 7 PLN\n", "changed"),
            (
                "ruled",
                "  replace rule ruled.a = h + low when x > low\n",
                "changed",
            ),
        ] {
            assert_eq!(against_base(e, rows), expected, "{e} with {rows}");
        }
    }

    #[test]
    fn a_counted_leg_and_a_band_row_are_among_what_a_line_reads() {
        // L §5.18: "through cells and counted legs": shop holds r1's leg, 4 PLN in the base
        let leg = |amount: &str| {
            format!(
                "  replace bank[r1] = (on: 2026-02-01, kind: transfers, leg cash from konto to \
                 shop amount {amount}) \"r1\"\n"
            )
        };
        let shop = "h + bal(shop, 2026-06-30)";
        assert_eq!(against_base(shop, &leg("6 PLN")), "changed", "another leg");
        assert_eq!(against_base(shop, &leg("4 PLN")), "unchanged", "restated");
        let fee = "h + fee(low)";
        let one = "  fee: [0 PLN, 6 PLN) = 1 PLN\n  fee: [6 PLN, inf) = 3 PLN\n";
        let two = "  fee: [0 PLN, 6 PLN) = 2 PLN\n  fee: [6 PLN, inf) = 2 PLN\n";
        assert_eq!(against_base(fee, one), "unchanged", "another row's value");
        assert_eq!(against_base(fee, two), "changed", "the row's own");
    }

    #[test]
    fn two_worlds_on_two_stacks_are_compared_by_what_each_read() {
        // §6.4: each side is answered in the reality that holds its stack
        let sides = |x: &str| {
            let rows = format!("  replace x = {x}\n");
            compared(("h + x", "sb"), ("  replace x = 7 PLN\n", &rows))
        };
        assert_eq!(sides("7.00 PLN"), ["sb: 0 changed, 1 unchanged"], "alike");
        assert_eq!(
            sides("8 PLN"),
            [
                "sb: 1 changed, 0 unchanged",
                "  changed h + x: ?\"h\" (h) against ?\"h\" (h)"
            ],
            "another x"
        );
    }

    #[test]
    fn a_line_that_is_its_wheres_hole_is_compared_by_what_the_where_read() {
        // L §5.18: "a diff line in the world where its where is a hole" prints that hole, and
        // its read set is the where's at its own tuple: only k2's reads another figure
        let found = compared(
            ("lim[k] for k in ks where h + lim[k] > low", "base"),
            ("  replace lim[k2] = 3 PLN\n", "  replace low = 1 PLN\n"),
        );
        assert_eq!(
            found,
            [
                "base: 1 changed, 1 unchanged",
                "  changed (k = k2): ?\"h\" (h) against ?\"h\" (h)"
            ],
            "by tuple"
        );
    }

    #[test]
    fn a_refusal_is_compared_by_what_it_read() {
        // L §5.18: "a hole or a refusal on a side": low over a difference that is 0 in both
        let rows = |figures: &str| {
            compared(
                ("low / (x - lim[k1])", "base"),
                (figures, "  replace high = 100 PLN\n"),
            )
        };
        let zero = "refused: RUN-DIV division by zero";
        let moved = "  replace x = 1 PLN\n";
        assert_eq!(
            compared(
                ("low / (x - x)", "base"),
                (moved, "  replace high = 100 PLN\n")
            ),
            [
                "base: 1 changed, 0 unchanged".to_owned(),
                format!("  changed low / (x - x): {zero} against {zero}")
            ],
            "another x under the refusal"
        );
        assert_eq!(
            rows("  replace high = 90 PLN\n"),
            ["base: 0 changed, 1 unchanged"],
            "known and alike"
        );
    }

    #[test]
    fn a_member_found_in_one_world_alone_is_a_difference_the_line_read() {
        // L §5.18, E §3.2 (bindings in the read set): the version adds jan to crew and t3 to
        // tags, the same figures beside them; a line that binds neither reads neither
        let jan = "  crew + [jan] lives 2026-05-01..\n";
        let tag = "  tags + [t3]\n";
        let within = "h + (if ola in crew on 2026-02-01 then low else low)";
        let later = "  replace crew + [ola] lives 2026-03-01..\n";
        for (e, rows, expected) in [
            ("h + sum(low for p in crew on 2026-06-01)", jan, "changed"),
            ("h + sum(low for p in crew on 2026-04-01)", jan, "unchanged"),
            ("h + sum(low for t in tags)", jan, "unchanged"),
            ("h + sum(low for t in tags)", tag, "changed"),
            ("h + sum(low for p in crew on 2026-06-01)", tag, "unchanged"),
            ("h + sum(low for k in ks)", tag, "unchanged"),
            (
                "h + sum(low for p in crew on 2026-06-01) + sum(low for p in crew on 2026-02-01)",
                later,
                "changed",
            ),
            (within, later, "changed"),
            (within, jan, "unchanged"),
        ] {
            assert_eq!(against_base(e, rows), expected, "{e} with {rows}");
        }
    }

    #[test]
    fn what_a_partial_line_knows_is_compared_too() {
        // L §5.18: "`changed` with both values": one question, another known part
        let lives = "  replace crew + [ola] lives 2026-03-01..\n";
        let days = "h + low * days_between(lifespan(ola).from, 2026-04-01)";
        for (e, rows, known) in [
            (
                "h + sum(low for p in crew on 2026-06-01)",
                "  crew + [jan] lives 2026-05-01..\n",
                "2.00 PLN",
            ),
            (days, lives, "31.00 PLN"),
        ] {
            let found = compared((e, "base partial"), (rows, "  replace high = 100 PLN\n"));
            let head = found.first().map(String::as_str);
            assert_eq!(head, Some("base: 1 changed, 0 unchanged"), "{e}");
            let side = found.get(1).expect("the changed line");
            let ours = format!(": {known} + 1 × ?\"h\" (h) against ");
            assert!(side.contains(&ours), "{side}");
        }
        assert_eq!(against_base(days, lives), "changed", "its lifespan is read");
    }

    #[test]
    fn a_band_row_counts_by_its_typed_value() {
        // L §5.18, §5.9: restated in another print, the row says the same; an expression of the
        // band's argument is compared as written
        for (row, expected) in [
            ("1.00 PLN", "unchanged"),
            ("1 PLN", "unchanged"),
            ("1.01 PLN", "changed"),
            ("x", "changed"),
        ] {
            let rows = format!("  fee: [0 PLN, 6 PLN) = {row}\n  fee: [6 PLN, inf) = 2 PLN\n");
            assert_eq!(against_base("h + fee(low)", &rows), expected, "{row}");
        }
    }
}
