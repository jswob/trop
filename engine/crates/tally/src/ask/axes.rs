//! An ask's fan-out over the axes it reaches: every combination of their options evaluated, the combinations that give one result printed as one line, each line a product of options.
//! Spec: L §5.5 (Fan-out: an ask evaluates every combination of the axes it reaches, one line
//! per distinct result; an axis prints `*` when every option of it gives the line's result with
//! the line's other options held, else the options that give it joined by ` | `, with its
//! `reading:` entry; a set that isn't a product is split by the axes in id order; `with a =
//! opt` fixes an axis, which then doesn't fan out), §5.18 (one line per binding tuple and per
//! distinct result across the combinations where the tuple is bound; a tuple whose `where` is
//! a hole prints its line as that hole, its value unevaluated), §8.2 (`reading:`); E §3.2 (the
//! axis options in a cell's context, trimmed to the axes the item reaches), §3.3 (a timeline
//! per combination of the axes the moves reach).
//! Twin: engine/tools/refcore/ask.py (`_answer_in` with axes, `binds_over_axes`, `group`,
//! `split`, `print_line`).
//! Invariants: the combinations run in refcore's order, the first axis slowest; two
//! combinations give one result when their lines print the same text; a tuple first bound in a
//! later combination stands after the tuple bound before it there; every line names a product
//! of options, and the lines of a tuple are sorted by each axis's first option, `*` first,
//! ties in the order made; the split is a loop over an explicit stack (R-16); a combination's
//! layer is open only while its combination is evaluated.

use std::collections::BTreeSet;

use super::answer::{bad_text, env_text, hole_line};
use super::check::Printed;
use super::mentions::{Clauses, LineWorld, Tuple};
use super::register::{Dates, dated_lines, name_unknown_days};
use crate::base::{Code, Refusal};
use crate::eval::{Collected, Engine, Entries, Entry, Env, Item, combinations, stated};
use crate::hole::{Hole, spread};
use crate::model::{Reality, Value};
use crate::syntax::{Ask, Stop};

/// The axes an ask fans out over, in id order, each with its options' names in the order
/// written (refcore's `a._axes` and `m.axes[ax].options`). L §5.5.
#[derive(Debug)]
pub(super) struct Axes {
    /// Each axis's id and its options.
    axes: Vec<(String, Vec<String>)>,
}

/// One combination of the axes' options: each axis's option by its position, the axes in id
/// order.
pub(super) type Combo = Vec<usize>;

/// Each axis's options a line names, by their positions, the axes in id order: one product.
type Product = Vec<BTreeSet<usize>>;

impl Axes {
    /// The axes ask `ask` reaches that its pins don't fix, as load counted them (`LOAD-FORKS`);
    /// none when it reaches none. L §5.5.
    ///
    /// # Errors
    ///
    /// `ENGINE-INVARIANT` for an axis load didn't build.
    pub(super) fn of(m: &Reality, ask: &Ask) -> Result<Option<Axes>, Stop> {
        let Some(ids) = m.graph.ask_axes.get(&ask.id) else {
            return Ok(None);
        };
        Axes::named(m, ids)
    }

    /// The axes of ids `ids`, in id order, each with its options; none when `ids` is empty.
    /// L §5.5.
    ///
    /// # Errors
    ///
    /// `ENGINE-INVARIANT` for an axis load didn't build.
    pub(super) fn named(m: &Reality, ids: &BTreeSet<String>) -> Result<Option<Axes>, Stop> {
        if ids.is_empty() {
            return Ok(None);
        }
        let mut axes = Vec::with_capacity(ids.len());
        for id in ids {
            let axis = m
                .axes
                .get(id)
                .ok_or_else(|| invariant("an axis load didn't build"))?;
            let options = axis.options.iter().map(|(name, _)| name.clone()).collect();
            axes.push((id.clone(), options));
        }
        Ok(Some(Axes { axes }))
    }

    /// Every combination of the options, the first axis slowest (refcore's `combos`), at most
    /// load's 64 (`LOAD-FORKS`).
    ///
    /// # Errors
    ///
    /// `ENGINE-INVARIANT` for more combinations than load lets through.
    pub(super) fn combinations(&self) -> Result<Vec<Combo>, Stop> {
        let counts: Vec<usize> = self.axes.iter().map(|(_, options)| options.len()).collect();
        combinations(&counts, 64).ok_or_else(|| invariant("more combinations than load's 64"))
    }

    /// The ids of the axes, in id order.
    pub(super) fn ids(&self) -> BTreeSet<String> {
        self.axes.iter().map(|(id, _)| id.clone()).collect()
    }

    /// Combination `combo` as each axis's id with its option's name.
    pub(super) fn options_of(&self, combo: &[usize]) -> Result<Vec<(String, String)>, Stop> {
        let mut out = Vec::with_capacity(combo.len());
        for ((id, options), at) in self.axes.iter().zip(combo) {
            let option = options
                .get(*at)
                .ok_or_else(|| invariant("a combination's option its axis lacks"))?;
            out.push((id.clone(), option.clone()));
        }
        Ok(out)
    }

    /// A line's options as its head prints them, `a = *, b = x | y` (refcore's `print_line`).
    /// L §5.5.
    pub(super) fn head(&self, product: &[BTreeSet<usize>]) -> Result<String, Stop> {
        let mut parts = Vec::with_capacity(product.len());
        for ((id, options), named) in self.axes.iter().zip(product) {
            let shown = if named.len() == options.len() {
                "*".to_owned()
            } else {
                names(options, named)?
            };
            parts.push(format!("{id} = {shown}"));
        }
        Ok(parts.join(", "))
    }

    /// A line's `reading:` entries: each axis it doesn't print `*`, with the options it
    /// names, in id order (refcore's `group`, its `reading`). L §5.5, §8.2.
    pub(super) fn readings(&self, product: &[BTreeSet<usize>]) -> Result<Vec<String>, Stop> {
        let mut out = Vec::new();
        for ((id, options), named) in self.axes.iter().zip(product) {
            if named.len() != options.len() {
                out.push(format!("{id} = {}", names(options, named)?));
            }
        }
        Ok(out)
    }

    /// The key a tuple's lines are sorted by: for each axis, none for `*`, else its first
    /// option's position (refcore's `group`, its `sk`). L §5.5.
    fn order_key(&self, product: &[BTreeSet<usize>]) -> Vec<Option<usize>> {
        let mut out = Vec::with_capacity(product.len());
        for ((_, options), named) in self.axes.iter().zip(product) {
            if named.len() == options.len() {
                out.push(None);
            } else {
                out.push(named.first().copied());
            }
        }
        out
    }
}

/// The names of the options at `named` of an axis whose options are `options`, in the order
/// written, joined by ` | `.
fn names(options: &[String], named: &BTreeSet<usize>) -> Result<String, Stop> {
    let mut out = Vec::with_capacity(named.len());
    for at in named {
        let name = options
            .get(*at)
            .ok_or_else(|| invariant("a line's option its axis lacks"))?;
        out.push(name.as_str());
    }
    Ok(out.join(" | "))
}

/// A result with the law date and cut of each side it was read at.
pub(super) type Dated = (Printed, [Dates; 2]);

/// One binding tuple of an ask that fans out (refcore's `per[key]`): its key and scope, the
/// combinations it is bound in, the holes and refusals that are its line where its `where` or a
/// clause of its own is one, and its line in each combination once evaluated.
struct Bound {
    /// The values of its variables, in the order bound, a stepped range's by their stated
    /// numbers (refcore's `vkey`s).
    key: Vec<Value>,
    /// Its scope, as the first combination binding it made it: its lines' head.
    env: Env,
    /// The combinations it is bound in, by their place, each with the registers of the
    /// movements it binds there and its scope there: a range's member may have an error bound
    /// in one combination and none in another (L §5.6, §7.3).
    combos: Vec<(usize, Collected, Env)>,
    /// What is its whole line, in the combinations where its `where` or a clause is no value.
    bad: Vec<Item>,
    /// Its line in each combination it is bound in, by the combination's place.
    results: Vec<(usize, Dated)>,
}

impl Bound {
    /// A tuple of key `key` and scope `env`, bound in no combination yet.
    fn new(key: Vec<Value>, env: Env) -> Bound {
        Bound {
            key,
            env,
            combos: Vec::new(),
            bad: Vec::new(),
            results: Vec::new(),
        }
    }
}

/// The lines of ask `ask`, which fans out over `axes`: every combination evaluated in the world
/// the ask's clauses set at its options, each binding tuple's lines in turn (refcore's
/// `answer_lines` with axes). L §5.5, §5.18.
///
/// # Errors
///
/// A load refusal met at run; `NotBuilt` for a construct not built yet.
pub(super) fn fanned_lines(
    m: &Reality,
    ask: &Ask,
    engine: &mut Engine,
    clauses: &Clauses<'_>,
    axes: &Axes,
) -> Result<Vec<String>, Stop> {
    let combos = axes.combinations()?;
    let mut options = Vec::with_capacity(combos.len());
    for combo in &combos {
        options.push(axes.options_of(combo)?);
    }
    let fan = (ask, clauses, options.as_slice());
    // the first combination's world stays open over them all: what reads no axis is read once
    let held = match combination(m, fan, engine, 0)? {
        Err(hole) => return Ok(vec![hole_line(ask, &hole)]),
        Ok(held) => held,
    };
    let mut bound = match bind_tuples(m, fan, engine)? {
        Err(hole) => return Ok(vec![hole_line(ask, &hole)]),
        Ok(bound) => bound,
    };
    for at in 0..options.len() {
        let outer = match combination(m, fan, engine, at)? {
            Err(hole) => return Ok(vec![hole_line(ask, &hole)]),
            Ok(outer) => outer,
        };
        evaluate_tuples(m, (ask, clauses), engine, (&outer, at), &mut bound)?;
        Clauses::leave(engine, &outer, None)?;
    }
    Clauses::leave(engine, &held, None)?;
    let mut out = Vec::new();
    for tuple in &bound {
        out.extend(tuple_lines(
            m,
            (ask, axes, &combos),
            tuple,
            &mut engine.entries,
        )?);
    }
    Ok(out)
}

/// The world outside the tuples at combination `at` of `options`, entered, or the hole a clause
/// is there. L §5.5, §5.18.
fn combination(
    m: &Reality,
    (ask, clauses, options): (&Ask, &Clauses<'_>, &[Vec<(String, String)>]),
    engine: &mut Engine,
    at: usize,
) -> Result<Result<LineWorld, Hole>, Stop> {
    let set = options
        .get(at)
        .ok_or_else(|| invariant("a combination past the combinations"))?;
    let base = clauses.base(m, (ask, engine), set)?;
    clauses.outer(m, (ask, engine), base)
}

/// The binding tuples of the ask's `for` across the combinations of `options`: a tuple first
/// bound in a later combination stands after the tuple bound before it there (refcore's
/// `answer_lines`, its `order.insert(prev + 1, key)`); or the hole of the first clause or domain
/// that is one, the ask's one line. L §5.5, §5.18.
fn bind_tuples(
    m: &Reality,
    (ask, clauses, options): (&Ask, &Clauses<'_>, &[Vec<(String, String)>]),
    engine: &mut Engine,
) -> Result<Result<Vec<Bound>, Hole>, Stop> {
    let mut bound: Vec<Bound> = Vec::new();
    for at in 0..options.len() {
        let outer = match combination(m, (ask, clauses, options), engine, at)? {
            Err(hole) => return Ok(Err(hole)),
            Ok(outer) => outer,
        };
        let tuples = match clauses.tuples(m, (ask, engine), &outer)? {
            Err(hole) => return Ok(Err(hole)),
            Ok(tuples) => tuples,
        };
        Clauses::leave(engine, &outer, None)?;
        let mut before: Option<usize> = None;
        for read in tuples {
            let place = tuple_place(m, (ask, &read.env), &mut bound, before)?;
            let tuple = bound
                .get_mut(place)
                .ok_or_else(|| invariant("a tuple's place past the tuples"))?;
            bound_in(tuple, at, read);
            before = Some(place);
        }
    }
    Ok(Ok(bound))
}

/// The place among `bound` of the tuple of scope `env`: where it stands, or, new, right after
/// the tuple at `before`, the first place when none (refcore's `order.insert(prev + 1, key)`).
fn tuple_place(
    m: &Reality,
    (ask, env): (&Ask, &Env),
    bound: &mut Vec<Bound>,
    before: Option<usize>,
) -> Result<usize, Stop> {
    let mut key = Vec::with_capacity(ask.binds.len());
    for bind in &ask.binds {
        let var = env
            .get(&bind.var)
            .ok_or_else(|| invariant("an ask's tuple without one of its variables"))?;
        key.push(stated(m, var.value.clone())?);
    }
    if let Some(place) = bound.iter().position(|b| b.key == key) {
        return Ok(place);
    }
    let place = match before {
        Some(at) => at
            .checked_add(1)
            .ok_or_else(|| invariant("a count of tuples"))?,
        None => 0,
    };
    let mut new = Some(Bound::new(key, env.clone()));
    for (at, tuple) in core::mem::take(bound).into_iter().enumerate() {
        if at == place
            && let Some(first) = new.take()
        {
            bound.push(first);
        }
        bound.push(tuple);
    }
    if let Some(last) = new {
        bound.push(last);
    }
    Ok(place)
}

/// Notes that `tuple` is bound in combination `at` as `read` binds it: what is its whole line
/// there, if anything is, and what its movements brought.
fn bound_in(tuple: &mut Bound, at: usize, read: Tuple) {
    tuple.bad.extend(read.bad);
    tuple.combos.push((at, read.brought, read.env));
}

/// Each tuple's line in the combination at `at`, whose world `outer` is in force; a tuple whose
/// `where` or a clause is no value in some combination is left unevaluated, its line that
/// (refcore's `answer_lines`). L §5.18.
fn evaluate_tuples(
    m: &Reality,
    (ask, clauses): (&Ask, &Clauses<'_>),
    engine: &mut Engine,
    (outer, at): (&LineWorld, usize),
    bound: &mut [Bound],
) -> Result<(), Stop> {
    for tuple in bound.iter_mut().filter(|t| t.bad.is_empty()) {
        let Some((_, brought, scope)) = tuple.combos.iter().find(|(combo, ..)| *combo == at) else {
            continue;
        };
        match clauses.line(m, (ask, engine), outer, (scope, brought))? {
            Ok(line) => tuple.results.push((at, line)),
            Err(bad) => tuple.bad.push(bad),
        }
    }
    Ok(())
}

/// A tuple's lines: what is its whole line, a refusal before a hole, every question once; or
/// one line per product of options that give one result, the register under it with the line's
/// `reading:` entries (refcore's `answer_lines`, `print_line`). L §5.5, §5.18, §8.2.
fn tuple_lines(
    m: &Reality,
    (ask, axes, combos): (&Ask, &Axes, &[Combo]),
    tuple: &Bound,
    entries: &mut Entries,
) -> Result<Vec<String>, Stop> {
    let head = format!("{}{}", ask.id, env_text(m, &ask.binds, &tuple.env)?);
    if tuple.bad.is_empty() {
        return result_lines((axes, combos), &head, &tuple.results, entries);
    }
    let refused = tuple.bad.iter().find(|b| matches!(b, Item::Refused(_)));
    if let Some(refused) = refused {
        return Ok(vec![format!("{head}: {}", bad_text(refused))]);
    }
    let mut holes: Vec<Option<&Hole>> = Vec::with_capacity(tuple.bad.len());
    for bad in &tuple.bad {
        if let Item::Value(Value::Hole(hole)) = bad {
            holes.push(Some(hole));
        }
    }
    let hole = spread(&holes).ok_or_else(|| invariant("a where's hole that is none"))?;
    Ok(vec![format!("{head}: {}", hole.text())])
}

/// The lines of one head's `results`, each by its combination's place in `combos`: one line
/// per product of options that give one result, the register under it with the line's `reading:`
/// entries, at the dates that result was read at (refcore's `group`, `print_line`,
/// `diff_print`).
/// L §5.5, §8.2.
///
/// # Errors
///
/// `ENGINE-INVARIANT` for a result past the combinations, or an entry the run's table
/// `entries` lacks.
pub(super) fn result_lines(
    (axes, combos): (&Axes, &[Combo]),
    head: &str,
    results: &[(usize, Dated)],
    entries: &mut Entries,
) -> Result<Vec<String>, Stop> {
    let mut out = Vec::new();
    for line in grouped((axes, combos), results, entries)? {
        let (_, (first, dates)) = results
            .get(line.first)
            .ok_or_else(|| invariant("a line's result past the results"))?;
        out.extend(first.lines(&format!("{head} [{}]", axes.head(&line.product)?)));
        // a ledger's hole or refusal prints alone, with no register (refcore's `one`)
        if first.alone {
            continue;
        }
        let mut met = line.met;
        for reading in axes.readings(&line.product)? {
            met.note(entries.intern(Entry {
                word: "reading",
                text: reading,
                figure: String::new(),
            })?);
        }
        let register = dated_lines((&met, entries), *dates)?;
        out.extend(register.into_iter().map(|l| format!("  {l}")));
    }
    Ok(out)
}

/// One line of a fan-out: the product of options it names and the result they give.
struct Grouped {
    /// Each axis's options the line names.
    product: Product,
    /// The first combination's result, by its place among the tuple's results: its text
    /// after the line's head, the lines under it.
    first: usize,
    /// What the line's combinations met, together, and the unknown days their holes carry.
    met: Collected,
}

/// The lines of one tuple's `results`, each by its combination's place in `combos`: the
/// combinations that give one result, the results in the order first met, each set split into
/// products by the axes in id order; then every line sorted by each axis's first option, `*`
/// first, the sort keeping the order made between equal keys (refcore's `group`). L §5.5.
fn grouped(
    (axes, combos): (&Axes, &[Combo]),
    results: &[(usize, Dated)],
    entries: &mut Entries,
) -> Result<Vec<Grouped>, Stop> {
    let mut by_text: Vec<(&Dated, Vec<String>, Vec<usize>)> = Vec::new();
    for (at, (_, dated)) in results.iter().enumerate() {
        let (printed, dates) = dated;
        let pins = pinned_texts(printed, entries)?;
        let found = by_text
            .iter_mut()
            .find(|((seen, seen_dates), seen_pins, _)| {
                seen.same(printed) && seen_dates == dates && *seen_pins == pins
            });
        match found {
            Some((_, _, members)) => members.push(at),
            None => by_text.push((dated, pins, vec![at])),
        }
    }
    let mut lines = Vec::new();
    for (_, _, members) in &by_text {
        let mut given = Vec::with_capacity(members.len());
        for at in members {
            given.push(combo_of(combos, results, *at)?);
        }
        for product in split(axes, given) {
            lines.push(product_line(product, members, (combos, results), entries)?);
        }
    }
    lines.sort_by_key(|line| axes.order_key(&line.product));
    Ok(lines)
}

/// The `pinned:` entries result `printed` met, their texts sorted: options give the line's
/// result together only where these are one too, its register being part of the result
/// (refcore's `Result.key`; tally 2.3.1 S8, Q2.7). L §5.5, §8.2.
fn pinned_texts(printed: &Printed, entries: &Entries) -> Result<Vec<String>, Stop> {
    let mut out = Vec::new();
    for id in printed.met.ids() {
        let entry = entries.entry(*id)?;
        if entry.word == "pinned" {
            out.push(entry.text.clone());
        }
    }
    out.sort();
    Ok(out)
}

/// The combination of the result at `at` of `results`.
fn combo_of(combos: &[Combo], results: &[(usize, Dated)], at: usize) -> Result<Combo, Stop> {
    let (combo, _) = results
        .get(at)
        .ok_or_else(|| invariant("a result past the results"))?;
    combos
        .get(*combo)
        .cloned()
        .ok_or_else(|| invariant("a result's combination past the combinations"))
}

/// The line of `product`, whose combinations are those of `members` (places in `results`)
/// inside it: the first one's result, every one's register together (refcore's `group`, its
/// `coll` and `first`). L §5.5.
fn product_line(
    product: Product,
    members: &[usize],
    (combos, results): (&[Combo], &[(usize, Dated)]),
    entries: &mut Entries,
) -> Result<Grouped, Stop> {
    let mut met = Collected::default();
    let mut first: Option<usize> = None;
    for at in members {
        let combo = combo_of(combos, results, *at)?;
        if !product
            .iter()
            .zip(&combo)
            .all(|(named, o)| named.contains(o))
        {
            continue;
        }
        let (_, (printed, _)) = results
            .get(*at)
            .ok_or_else(|| invariant("a result past the results"))?;
        met.merge(&printed.met);
        // each combination's holes name their unknown days (refcore's `diff_print`, its
        // `days`; L §8.2)
        name_unknown_days((&mut met, entries), &printed.unknown)?;
        first.get_or_insert(*at);
    }
    let first = first.ok_or_else(|| invariant("a product of options no combination gives"))?;
    Ok(Grouped {
        product,
        first,
        met,
    })
}

/// The combinations `given` split into products by the axes in id order: the first axis's
/// options grouped by the set of the other axes' combinations they give the result with, in
/// the options' order, each group a product's first set, each split again on the next axis
/// (refcore's `split`; L §5.5 "A set that isn't a product"). A loop over an explicit stack,
/// the first group's products first (R-16).
fn split(axes: &Axes, given: Vec<Combo>) -> Vec<Product> {
    let mut out = Vec::new();
    let mut stack: Vec<(Product, Vec<Combo>)> = vec![(Vec::new(), given)];
    while let Some((named, rests)) = stack.pop() {
        let Some((_, options)) = axes.axes.get(named.len()) else {
            out.push(named);
            continue;
        };
        for (tails, opts) in by_rest(options.len(), &rests).into_iter().rev() {
            let mut longer = named.clone();
            longer.push(opts);
            stack.push((longer, tails.into_iter().collect()));
        }
    }
    out
}

/// The options of the next axis, positions below `count`, grouped by the set of the rests of
/// the combinations `rests` they head; the groups in the order of their first option
/// (refcore's `split`, its `groups` and `order`).
fn by_rest(count: usize, rests: &[Combo]) -> Vec<(BTreeSet<Combo>, BTreeSet<usize>)> {
    let mut groups: Vec<(BTreeSet<Combo>, BTreeSet<usize>)> = Vec::new();
    for option in 0..count {
        let mut tails = BTreeSet::new();
        for combo in rests {
            if let [head, tail @ ..] = combo.as_slice()
                && *head == option
            {
                tails.insert(tail.to_vec());
            }
        }
        if tails.is_empty() {
            continue;
        }
        match groups.iter_mut().find(|(seen, _)| *seen == tails) {
            Some((_, opts)) => {
                opts.insert(option);
            }
            None => groups.push((tails, BTreeSet::from([option]))),
        }
    }
    groups
}

/// `ENGINE-INVARIANT` for a fan-out's broken invariant.
fn invariant(what: &str) -> Stop {
    Stop::Refused(Refusal::new(Code::EngineInvariant, what.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::{Axes, split};
    use crate::api::{Asks, Files, Given, Request, run};
    use std::collections::BTreeSet;

    fn axes(counts: &[usize]) -> Axes {
        Axes {
            axes: counts
                .iter()
                .enumerate()
                .map(|(i, n)| (format!("a{i}"), (0..*n).map(|o| format!("o{o}")).collect()))
                .collect(),
        }
    }

    fn set(xs: &[usize]) -> BTreeSet<usize> {
        xs.iter().copied().collect()
    }

    #[test]
    fn options_with_other_pins_print_apart() {
        // L §5.5, §8.2 (tally 2.3.1 S8): 5 under both options, but only ma's line pins k
        let text = "model axis_pins\n  tally 2\n  on 2026-10-18\n  start 2026-01-01\n  end \
                    2026-12-31\n\nsource s \"s\"\naxis mode\n  ma \"a\"\n  mb \"b\"\ninput \
                    k: int\ninput j: int\n\ndef d: int = if mode == ma then (k as if {k = j}) \
                    else k\n\nask q1: d\n\nversion ver\n  cite s\n  governs always\n  known \
                    2026-01-01\n  k = 5 \"s\"\n  j = 5 \"s\"\n";
        let given = vec![Given {
            path: "axis_pins.tally".to_owned(),
            bytes: Some(text.as_bytes().to_vec()),
        }];
        let lines = run(Files::new(given), &Request::new(Asks::Every))
            .expect("an answer")
            .lines()
            .to_vec();
        assert_eq!(
            lines,
            [
                "q1 [mode = ma]: 5",
                "  pinned: k = 5",
                "  reading: mode = ma",
                "  cut 2026-10-18",
                "q1 [mode = mb]: 5",
                "  reading: mode = mb",
                "  cut 2026-10-18",
            ],
            "two lines, not [mode = *]"
        );
    }

    #[test]
    fn a_product_stays_one_line() {
        let two = axes(&[2, 3]);
        let all = two.combinations().expect("six combinations");
        assert_eq!(all.len(), 6, "every combination");
        assert_eq!(all.first(), Some(&vec![0, 0]), "the first axis slowest");
        assert_eq!(all.get(1), Some(&vec![0, 1]), "the last axis fastest");
        let lines = split(&two, all);
        assert_eq!(
            lines,
            vec![vec![set(&[0, 1]), set(&[0, 1, 2])]],
            "one product"
        );
    }

    #[test]
    fn a_set_that_isnt_a_product_splits_by_the_first_axis() {
        // (x1, y1) and (x2, y2) give A; the split groups x by the y's it comes with
        let two = axes(&[2, 2]);
        let lines = split(&two, vec![vec![0, 0], vec![1, 1]]);
        assert_eq!(
            lines,
            vec![vec![set(&[0]), set(&[0])], vec![set(&[1]), set(&[1])]],
            "two lines, x1's first"
        );
    }
}
