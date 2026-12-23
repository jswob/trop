//! The asks that read provenance: `explain`'s derivation, `inputs-of`'s rows with their sources, `readers-of`'s readers.
//! Spec: L §5.18 (`explain ref`, `inputs-of ref`, `readers-of x`; Explanation order: the
//! def's rules with their states, the winner's causes depth first, each cause printed once and
//! referenced by its line after, a row with its version, source, locator, governs span or
//! instant and known date), §3.7 (a row's provenance); E §10 (`explain` re-evaluates the
//! cell's cone with tracing on; `inputs-of` is the transitive read set with each row's source,
//! a walk read standing for the rows behind what it counts; `readers-of` is the inverse of
//! the item graph, the direct readers first), §3.2 (the read set's rows).
//! Twin: engine/tools/refcore/ask.py (`evaluate`'s explain and inputs-of arms, `print_line`,
//! `row_line`, `readers_of`, `explain_lines`, `explain_node`); check.py
//! (`Checker.readers_of`).
//! Invariants: an explanation prints from its trace in the order refcore prints it, each node
//! numbered where it first prints and a cause met again referenced by its number, a row by
//! its stable id, a balance by its read; nothing recurses (a worklist, R-16); a balance and a
//! projection are `walked.rs`'s, a balance among the causes prints in their balance form
//! (P63); a `to u` step inside an expression is a cause of its own, its label as written, and
//! a long derivation folds through it (#268 item 14, P18); a movement instance is
//! `instance.rs`'s, by its move's name alone or at keys; a walk-bound def is
//! `walkbound.rs`'s, at each walk point that read it; rows print in the text order of their
//! stable ids; readers by depth, each depth by id, an event kind's bindings first (P63).

use std::collections::{BTreeMap, BTreeSet};

use super::answer::unresolved_word;
use super::check::Printed;
use super::instance::instance_line;
use super::walked::balance_line;
use crate::base::{Code, Refusal, Run};
use crate::eval::{
    Collected, Ctx, Engine, Env, Item, RuleLine, Trace, TraceKind, TraceNode, TracedBalance,
    UNSET_AXIS, num_stop, partial_text,
};
use crate::model::{NameKind, Node, NodeKind, Reality, Value};
use crate::syntax::{Ask, Expr, PinForm, Postfix, Stop};

/// The line of `explain reference` of ask `ask` in scope `env` and context `ctx`: the value,
/// then its derivation, traced while the reference is evaluated again; under the ask's `with`
/// pins, the pins with their values, the derivation inside them and the one outside them
/// (refcore's `evaluate`, its explain arm, `explain_pins` and `print_line`). L §5.18, E §10.
///
/// # Errors
///
/// A load refusal met at run; `NotBuilt` for a cause the walk computes (a balance, a
/// projection, a movement), which E §10 prints in the walk's own form.
pub(super) fn explain_line(
    m: &Reality,
    (ask, reference): (&Ask, &Expr),
    engine: &mut Engine,
    env: &Env,
    ctx: Ctx,
) -> Result<Printed, Stop> {
    if let Expr::Bal(b) = reference {
        return balance_line(m, (ask, b, reference), engine, env, ctx);
    }
    match walk_form(m, reference) {
        Form::Instance => return instance_line(m, (ask, reference), engine, env, ctx),
        Form::WalkBound => {
            return super::walkbound::walk_bound_line(m, reference, engine, env, ctx);
        }
        Form::Traced => {}
    }
    let (item, met, trace) = traced(m, engine, reference, env, ctx)?;
    // a bare key literal no position resolved is refused where it is read (P39)
    if let Some(place) = m.asks_unresolved.get(&ask.id) {
        unresolved_word(core::slice::from_ref(&item), place)?;
    }
    let text = head_text(m, &item)?;
    // the line's register names the unknown days of its value's holes (L §8.2)
    let unknown = super::check::hole_days(&[&item]);
    let trace = match engine.unpinned {
        Some(unpinned) if !ask.pins.is_empty() => outside_pins(
            m,
            (ask, reference),
            engine,
            env,
            (unpinned, ctx),
            (item, trace),
        )?,
        _ => trace,
    };
    Ok(Printed {
        text,
        body: derivation(m, &trace)?,
        bare: false,
        whole: false,
        alone: false,
        met,
        sides: None,
        unknown,
    })
}

/// `reference` read in scope `env` and context `ctx` as an ask's line reads it, with tracing
/// on: its value, the register entries it met, and its trace (refcore's `evaluate`, its
/// explain arm). E §10.
fn traced(
    m: &Reality,
    engine: &mut Engine,
    reference: &Expr,
    env: &Env,
    ctx: Ctx,
) -> Result<(Item, Collected, Trace), Stop> {
    engine.begin_trace();
    let read = engine.line(m, core::slice::from_ref(reference), env, ctx);
    let trace = engine.end_trace()?;
    if trace.walked {
        // a balance, a projection or a movement among the causes prints in the walk's own
        // form (E §10), not built
        return Err(Stop::NotBuilt(
            "explain of a cause the walk computes: a balance, a projection, a movement",
        ));
    }
    let (items, met) = read?;
    let Ok([item]) = <[Item; 1]>::try_from(items) else {
        return Err(invariant("an explained line with other than one value"));
    };
    Ok((item, met, trace))
}

/// The trace of `explain reference` under ask `ask`'s `with` pins, `inside` its value and
/// trace in the line's context: the pins with their values, then `inside`, then the
/// reference traced again in `unpinned`, the line's context outside the pins with the axis
/// options the pins don't fix, which brings nothing to the line's register (refcore's
/// `explain_pins`). E §10.
fn outside_pins(
    m: &Reality,
    (ask, reference): (&Ask, &Expr),
    engine: &mut Engine,
    env: &Env,
    (unpinned, ctx): (Ctx, Ctx),
    (inside, trace): (Item, Trace),
) -> Result<Trace, Stop> {
    let fixed: BTreeSet<String> = ask
        .pins
        .iter()
        .filter_map(|pin| {
            if let PinForm::Set { target, .. } = &pin.form
                && m.names.kind(&target.id) == Some(NameKind::Axis)
            {
                Some(target.id.clone())
            } else {
                None
            }
        })
        .collect();
    let outside = engine.outside_pins((unpinned, ctx), &fixed)?;
    let pins = engine.pin_lines(m, outside, ctx)?;
    // outside the pins, an axis the ask pinned is read as any line reads an axis: the
    // derivation fans out over the options of each one it meets, in the order written, each
    // group named by the options it fixed (L §5.5, R8; refcore's `outside_of`); a worklist,
    // the first option's groups first (R-16)
    let mut groups = Vec::new();
    let mut work: Vec<Vec<(String, String)>> = vec![Vec::new()];
    while let Some(chosen) = work.pop() {
        let inside_options = engine.with_options(outside, &chosen)?;
        engine.open_layer(m, inside_options)?;
        // the derivation outside the pins is no read of the result (L §8.2 One read set; P42)
        let keeping = core::mem::replace(&mut engine.pins_read.keeping, false);
        engine.unset_axis = None;
        let read = traced(m, engine, reference, env, inside_options);
        engine.pins_read.keeping = keeping;
        engine.end_layer(inside_options.layer, read.as_ref().err())?;
        let met = engine.unset_axis.take();
        match read {
            Err(Stop::NotBuilt(why)) if why == UNSET_AXIS => {
                let axis = met
                    .filter(|a| fixed.contains(a))
                    .ok_or(Stop::NotBuilt(why))?;
                if chosen.iter().any(|(b, _)| *b == axis) {
                    return Err(Stop::NotBuilt(why));
                }
                let options = m
                    .axes
                    .get(&axis)
                    .ok_or_else(|| invariant("an axis load didn't build"))?;
                for (option, _) in options.options.iter().rev() {
                    let mut longer = chosen.clone();
                    longer.push((axis.clone(), option.clone()));
                    work.push(longer);
                }
            }
            read => {
                let (value, _, outside_trace) = read?;
                groups.push((options_tag(&chosen), outside_trace, value));
            }
        }
    }
    trace.beside_pins(groups, pins, inside)
}

/// The options an `explain`'s derivation outside its pins fixed, as its group names them:
/// ` [a = x, b = y]`, nothing when it fixed none (refcore's `outside_of`, its `tag`). E §10.
fn options_tag(chosen: &[(String, String)]) -> String {
    if chosen.is_empty() {
        return String::new();
    }
    let named: Vec<String> = chosen.iter().map(|(a, o)| format!("{a} = {o}")).collect();
    format!(" [{}]", named.join(", "))
}

/// The form `explain` gives a reference by what it names (refcore's `evaluate`, its explain
/// arms). E §10.
enum Form {
    /// A movement instance: a move's name, at its keys.
    Instance,
    /// A walk-bound def's cell: its name, at its keys.
    WalkBound,
    /// Anything else: its derivation, traced.
    Traced,
}

/// The form `explain` gives `reference`: a move's or a walk-bound def's name, alone or at
/// keys, is the walk's; anything else is traced (refcore's `evaluate`, its explain arms).
/// E §10.
fn walk_form(m: &Reality, reference: &Expr) -> Form {
    // a name, or a name at keys
    let named = if let Expr::Post(base, post) = reference
        && matches!(post.as_slice(), [Postfix::Keys(_)])
    {
        base.as_ref()
    } else {
        reference
    };
    let Expr::Name(id) = named else {
        return Form::Traced;
    };
    match m.names.kind(id) {
        Some(NameKind::Move) => Form::Instance,
        Some(NameKind::Def) if m.graph.walk_bound.contains(id) => Form::WalkBound,
        _ => Form::Traced,
    }
}

/// The line of `inputs-of reference`: its head alone, then every row its evaluation read,
/// with its source, by stable id (refcore's `evaluate`, its inputs-of arm, `row_line`).
/// L §5.18, E §10, §3.2.
///
/// # Errors
///
/// A load refusal met at run; `NotBuilt` for a node not built yet.
pub(super) fn inputs_line(
    m: &Reality,
    (ask, reference): (&Ask, &Expr),
    engine: &mut Engine,
    env: &Env,
    ctx: Ctx,
) -> Result<Printed, Stop> {
    let (items, met) = engine.line(m, core::slice::from_ref(reference), env, ctx)?;
    // a bare key literal no position resolved is refused where it is read (P39)
    if let Some(place) = m.asks_unresolved.get(&ask.id) {
        unresolved_word(&items, place)?;
    }
    Ok(Printed {
        text: String::new(),
        body: row_lines(m, &met)?,
        bare: true,
        whole: false,
        alone: false,
        met,
        sides: None,
        // the rows rest on the value read: its holes' unknown days (refcore's `RowSet.read`)
        unknown: super::check::hole_days(&items.iter().collect::<Vec<_>>()),
    })
}

/// The rows `met` read, one line each in their stable ids' order: `<sid> (source <s>
/// "<title>"[, locator "<l>"])` (refcore's `row_line`). L §5.18, §3.7.
fn row_lines(m: &Reality, met: &Collected) -> Result<Vec<String>, Stop> {
    let mut out = Vec::new();
    for (sid, seen) in met.rows().into_iter().flatten() {
        let cite = &m
            .versions
            .get(seen.stated_by()?)
            .ok_or_else(|| invariant("a row of a version load didn't build"))?
            .cite;
        let title = m
            .sources
            .get(cite)
            .map_or_else(String::new, |s| format!(" \"{}\"", s.title));
        let located = seen
            .locator
            .as_ref()
            .map_or_else(String::new, |l| format!(", locator \"{l}\""));
        out.push(format!("  {sid} (source {cite}{title}{located})"));
    }
    Ok(out)
}

/// The line of `readers-of reference`: every item with a path of edges to it in the item
/// graph, the direct readers first, then by depth, each depth by id; of an event kind, the
/// items holding a binding over it or over a kind it is a subkind of first, then their
/// readers so (a move of the kind is no reader: its kind is its type); `nothing reads x`
/// when none (refcore's `readers_of`, `Checker.readers_of`; ruling P63, #132). An index, a
/// kind of things, a unit, a version or a source is no node of the graph, so nothing reads
/// it. L §5.18, E §10, §3.1 step 5.
///
/// # Errors
///
/// `ENGINE-INVARIANT` for a reference that is no id.
pub(super) fn readers_line(m: &Reality, ask: &Ask, reference: &Expr) -> Result<String, Stop> {
    let Expr::Name(id) = reference else {
        return Err(invariant("readers-of of other than an id"));
    };
    let names = match node_of(m, id) {
        Of::Node(node) => readers(m, &[&node]),
        Of::Event => {
            let mut first: Vec<&Node> = m
                .graph
                .bound_kinds
                .iter()
                .filter(|(bound, _)| m.subtree(bound).contains(id.as_str()))
                .flat_map(|(_, items)| items.iter())
                .collect();
            first.sort_by(|a, b| by_id(a, b));
            first.dedup();
            let mut out: Vec<String> = first.iter().map(|n| n.id.clone()).collect();
            out.extend(readers(m, &first));
            out
        }
        Of::Nothing => Vec::new(),
    };
    if names.is_empty() {
        return Ok(format!("{}: nothing reads {id}", ask.id));
    }
    Ok(format!("{}: {}", ask.id, names.join(", ")))
}

/// What `readers-of` finds a name to be: a node of the graph, an event kind, or neither.
enum Of {
    /// A node of the item graph.
    Node(Node),
    /// An event kind: its readers are the items holding a binding over it.
    Event,
    /// No node: nothing reads it.
    Nothing,
}

/// What `id` names, for `readers-of`. E §10, §3.1 step 5.
fn node_of(m: &Reality, id: &str) -> Of {
    let kind = match m.names.kind(id) {
        Some(NameKind::Input) => NodeKind::Input,
        Some(NameKind::Def) => NodeKind::Def,
        Some(NameKind::Band) => NodeKind::Band,
        Some(NameKind::Place) => NodeKind::Place,
        Some(NameKind::Move) => NodeKind::Move,
        Some(NameKind::Axis) => NodeKind::Axis,
        Some(NameKind::Fill) => NodeKind::Fill,
        Some(NameKind::Ask) => NodeKind::Ask,
        Some(NameKind::Kind) if m.kinds.get(id).is_some_and(|k| k.certainty.is_some()) => {
            return Of::Event;
        }
        Some(
            NameKind::Kind
            | NameKind::Unit
            | NameKind::Index
            | NameKind::Version
            | NameKind::Source
            | NameKind::Cut,
        )
        | None => return Of::Nothing,
    };
    Of::Node(Node::new(kind, id))
}

/// Two nodes in the order a layer of readers prints: by id, then by their kinds' words.
fn by_id(a: &Node, b: &Node) -> core::cmp::Ordering {
    (a.id.as_str(), a.kind.word()).cmp(&(b.id.as_str(), b.kind.word()))
}

/// The ids of the items with a path of edges to one of `start`, by depth, each depth in the
/// order of its ids, then its kinds' words; `start` itself not among them. Each item prints
/// once, in the first depth that reaches one of its nodes: a move's day node is its move, and
/// a scenario's expression row its input or def (refcore's `Checker.readers_of`, which prints
/// nodes; ruling P64, #133). L §5.18 ("each once"), E §10, §3.1 step 5.
fn readers(m: &Reality, start: &[&Node]) -> Vec<String> {
    let mut inverse: BTreeMap<&Node, Vec<&Node>> = BTreeMap::new();
    for (reader, targets) in &m.graph.edges {
        for target in targets.keys() {
            match inverse.get_mut(target) {
                Some(readers) => readers.push(reader),
                None => {
                    inverse.insert(target, vec![reader]);
                }
            }
        }
    }
    let mut seen: BTreeSet<Node> = start.iter().map(|n| item_of(n, &inverse)).collect();
    let mut frontier: Vec<Node> = seen.iter().flat_map(|i| nodes_of(m, i)).collect();
    let mut out = Vec::new();
    while !frontier.is_empty() {
        let mut layer: Vec<Node> = Vec::new();
        for x in &frontier {
            for r in inverse.get(x).into_iter().flatten() {
                let item = item_of(r, &inverse);
                if !seen.contains(&item) {
                    seen.insert(item.clone());
                    layer.push(item);
                }
            }
        }
        layer.sort_by(by_id);
        out.extend(layer.iter().map(|n| n.id.clone()));
        frontier = layer.iter().flat_map(|i| nodes_of(m, i)).collect();
    }
    out
}

/// The item node `node` stands for: a move's day is its move, a scenario's expression row the
/// input or def that reads it, alone (`inverse`, the graph's readers), any other node itself
/// (ruling P64, #133). E §3.1 step 5, L §6.4.
fn item_of(node: &Node, inverse: &BTreeMap<&Node, Vec<&Node>>) -> Node {
    match node.kind {
        NodeKind::MoveOn => Node::new(NodeKind::Move, &node.id),
        NodeKind::Srow => inverse
            .get(node)
            .and_then(|readers| readers.first())
            .map_or_else(|| node.clone(), |n| (*n).clone()),
        NodeKind::Input
        | NodeKind::Def
        | NodeKind::Band
        | NodeKind::Move
        | NodeKind::Place
        | NodeKind::Ask
        | NodeKind::Price
        | NodeKind::Balances
        | NodeKind::Parts
        | NodeKind::Axis
        | NodeKind::Fill => node.clone(),
    }
}

/// The nodes of the graph that stand for `item`: itself, a move's day node, and the
/// expression rows an input or def reads. E §3.1 step 5, L §6.4.
fn nodes_of(m: &Reality, item: &Node) -> Vec<Node> {
    let mut nodes = vec![item.clone()];
    if item.kind == NodeKind::Move {
        nodes.push(Node::new(NodeKind::MoveOn, &item.id));
    }
    let rows = m
        .graph
        .edges
        .get(item)
        .into_iter()
        .flat_map(|targets| targets.keys());
    nodes.extend(rows.filter(|n| n.kind == NodeKind::Srow).cloned());
    nodes
}

/// One step of printing a derivation: a node at its depth, a def cell's cause, or a line
/// made already.
enum Step {
    /// The node at this place, printed at this depth, under the line numbered third.
    Node(usize, usize, usize),
    /// A cause of the def cell at the first place, the node at the second, printed at this
    /// depth, or folded with the chain it starts (refcore's `explain_step`), under the line
    /// numbered fourth.
    Cause(usize, usize, usize, usize),
    /// A line, printed as it is.
    Line(String),
}

/// A def cell's causes in the order they print: each shown rule's `when`, the winner's
/// value, then what it read beside its rules (refcore's `def_causes`), each `to u` step
/// followed by what it read, so a chain is seen through it. E §10.
fn def_causes(trace: &Trace, at: usize) -> Result<Vec<usize>, Stop> {
    let node = trace.node(at)?;
    let mut out = Vec::new();
    for (rule, state) in node
        .rules
        .values()
        .filter_map(RuleLine::stated)
        .filter(|_| node.shown)
    {
        let groups = [rule.when, rule.value.filter(|_| state.won())];
        for group in groups.into_iter().flatten() {
            out.extend(trace.node(group)?.children.iter().copied());
        }
    }
    out.extend(node.children.iter().copied());
    through_steps(trace, out)
}

/// `causes` in order, each `to u` step among them followed by what it read. E §10.
fn through_steps(trace: &Trace, causes: Vec<usize>) -> Result<Vec<usize>, Stop> {
    let mut out = Vec::with_capacity(causes.len());
    let mut work: Vec<usize> = causes.into_iter().rev().collect();
    while let Some(at) = work.pop() {
        out.push(at);
        let node = trace.node(at)?;
        if node.kind == TraceKind::Step {
            work.extend(node.children.iter().rev().copied());
        }
    }
    Ok(out)
}

/// The def of the cell at `at`, none for another node.
fn cell_def(trace: &Trace, at: usize) -> Result<Option<&str>, Stop> {
    Ok(trace.node(at)?.cell.as_ref().map(|(def, _)| def.as_str()))
}

/// Cause `child` of def cell `parent` folded where it starts a chain of more than 3 cells of
/// one def, each read by the one before it and none printed yet: `… <n> more steps of <x>,
/// <k₂> .. <kₙ₋₁> …` at `depth`, then the chain's last cell; none where it doesn't fold
/// (refcore's `explain_step`, `chain_next`). E §10 Long derivations fold (tally 2.1.7 S4).
fn folded(
    trace: &Trace,
    numbered: &BTreeMap<usize, usize>,
    (parent, child): (usize, usize),
    depth: usize,
) -> Result<Option<(String, usize)>, Stop> {
    let Some(def) = cell_def(trace, parent)? else {
        return Ok(None);
    };
    if cell_def(trace, child)? != Some(def) || numbered.contains_key(&child) {
        return Ok(None);
    }
    let mut rest = vec![child];
    let mut taken: BTreeSet<usize> = BTreeSet::from([parent, child]);
    while let Some(last) = rest.last().copied() {
        let mut next = None;
        for cause in def_causes(trace, last)? {
            let fresh = !numbered.contains_key(&cause) && !taken.contains(&cause);
            if fresh && cell_def(trace, cause)? == Some(def) {
                next = Some(cause);
                break;
            }
        }
        let Some(cause) = next else {
            break;
        };
        rest.push(cause);
        taken.insert(cause);
    }
    let [first, .., before_last, last] = rest.as_slice() else {
        return Ok(None);
    };
    let more = rest
        .len()
        .checked_sub(1)
        .ok_or_else(|| invariant("a chain's length"))?;
    let line = format!(
        "{}\u{2026} {more} more steps of {def}, {} .. {} \u{2026}",
        indent(depth),
        cell_keys(trace, *first)?,
        cell_keys(trace, *before_last)?
    );
    Ok(Some((line, *last)))
}

/// The keys of the cell at `at` as its label writes them; none for a keyless one.
fn cell_keys(trace: &Trace, at: usize) -> Result<String, Stop> {
    Ok(trace
        .node(at)?
        .cell
        .as_ref()
        .map_or_else(String::new, |(_, keys)| keys.clone()))
}

/// The lines of a trace's derivation, as refcore prints them (`explain_lines`,
/// `explain_node`): each node numbered `[n]` where it first prints, its depth two spaces a
/// level; a def cell with its value and law date, its lines, each rule in its labels' order
/// with its state, under the rule the causes its `when` and, for the winner, its value read,
/// then what the cell read beside its rules; a row with its value and provenance; a balance
/// in the balance form, from the walk it read (P63); a node met again as `(<label>: see
/// [n])`, a row by its stable id, a balance by its read. L §5.18, E §10.
pub(super) fn derivation(m: &Reality, trace: &Trace) -> Result<Vec<String>, Stop> {
    let mut out = Vec::new();
    let mut numbered: BTreeMap<usize, usize> = BTreeMap::new();
    let mut rows: BTreeMap<String, usize> = BTreeMap::new();
    // the balances printed, by their read: a timeline has no order (R-47), so they're found
    // by equality
    let mut balances: Vec<(&TracedBalance, usize)> = Vec::new();
    // the `to u` steps printed, by their labels: one met again is the same expression with the
    // same value and causes
    let mut steps: BTreeMap<&str, Vec<(usize, usize)>> = BTreeMap::new();
    let mut count: usize = 0;
    // the causes printed so far under each line that reads them, the ask's line first, each
    // by its node in the trace
    let mut unders: Vec<Vec<usize>> = vec![Vec::new()];
    let top = trace.top()?;
    let mut todo: Vec<Step> = top.iter().rev().map(|c| Step::Node(*c, 1, 0)).collect();
    while let Some(step) = todo.pop() {
        let (at, owner, depth, line) = match step {
            Step::Line(text) => {
                out.push(text);
                continue;
            }
            Step::Node(at, depth, line) => (at, None, depth, line),
            Step::Cause(parent, at, depth, line) => {
                match folded(trace, &numbered, (parent, at), depth)? {
                    Some((text, last)) => {
                        out.push(text);
                        (last, Some(parent), depth, line)
                    }
                    None => (at, Some(parent), depth, line),
                }
            }
        };
        let node = trace.node(at)?;
        let ind = indent(depth);
        // a cause met again under the line that reads it prints nothing more there: one
        // reference under each line, whatever order the cells were computed in (E §10; tally
        // 2.1.8 S8)
        let under = unders
            .get_mut(line)
            .ok_or_else(|| invariant("a derivation's line"))?;
        if met_under(trace, under, at)? {
            continue;
        }
        under.push(at);
        // a row is met again by its stable id; a balance only as the same read, its unit, cut
        // and timeline too, since its label has none of them (P63)
        let met = match &node.kind {
            TraceKind::Row | TraceKind::BandRow => rows.get(&node.label).copied(),
            TraceKind::Balance(read) => balances.iter().find(|(b, _)| *b == read).map(|(_, n)| *n),
            TraceKind::Step => match steps.get(node.label.as_str()) {
                Some(printed) => step_met(trace, printed, at)?,
                None => None,
            },
            TraceKind::Def(_) | TraceKind::Root | TraceKind::Group | TraceKind::Side => {
                numbered.get(&at).copied()
            }
        };
        if let Some(no) = met {
            out.push(format!("{ind}({}: see [{no}])", node.label));
            continue;
        }
        count = count
            .checked_add(1)
            .ok_or_else(|| invariant("a count of a derivation's lines"))?;
        match &node.kind {
            TraceKind::Row | TraceKind::BandRow => {
                rows.insert(node.label.clone(), count);
            }
            TraceKind::Balance(read) => balances.push((read, count)),
            TraceKind::Step => match steps.get_mut(node.label.as_str()) {
                Some(printed) => printed.push((at, count)),
                None => {
                    steps.insert(&node.label, vec![(at, count)]);
                }
            },
            TraceKind::Def(_) | TraceKind::Root | TraceKind::Group | TraceKind::Side => {
                numbered.insert(at, count);
            }
        }
        let mut lines = unders.len();
        let (head, below) = node_lines(m, trace, (at, owner, depth), count, &mut lines)?;
        unders.resize_with(lines, Vec::new);
        out.extend(head);
        todo.extend(below.into_iter().rev());
    }
    Ok(out)
}

/// Whether the cause at trace node `at` is one a line already printed under it, among the
/// nodes `under` (refcore's `ident` in its set). E §10.
fn met_under(trace: &Trace, under: &[usize], at: usize) -> Result<bool, Stop> {
    for seen in under {
        if one_cause(trace, *seen, at)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The line of the `to u` step among `printed`, each with its line's number, that the step at
/// `at` is; none where no line printed it. E §10.
fn step_met(trace: &Trace, printed: &[(usize, usize)], at: usize) -> Result<Option<usize>, Stop> {
    for (seen, no) in printed {
        if one_cause(trace, *seen, at)? {
            return Ok(Some(*no));
        }
    }
    Ok(None)
}

/// Whether trace nodes `a` and `b` are one cause as a line that reads them knows it: two
/// `to u` steps by their label, their value and their causes, any other two by [`one_read`].
/// E §10.
fn one_cause(trace: &Trace, a: usize, b: usize) -> Result<bool, Stop> {
    let mut work = vec![(a, b)];
    while let Some((one, other)) = work.pop() {
        let (x, y) = (trace.node(one)?, trace.node(other)?);
        if one == other || one_read(x, y) {
            continue;
        }
        let steps = x.kind == TraceKind::Step && y.kind == TraceKind::Step;
        let alike = x.label == y.label && x.value == y.value;
        if !steps || !alike || x.children.len() != y.children.len() {
            return Ok(false);
        }
        work.extend(x.children.iter().copied().zip(y.children.iter().copied()));
    }
    Ok(true)
}

/// Whether trace nodes `x` and `y`, at two places in the trace, are one read: two rows (or
/// band rows) by their stable id, two balances by their read; no other two (refcore's
/// `ident`). E §10.
fn one_read(x: &TraceNode, y: &TraceNode) -> bool {
    if let (TraceKind::Row | TraceKind::BandRow, TraceKind::Row | TraceKind::BandRow) =
        (&x.kind, &y.kind)
    {
        return x.label == y.label;
    }
    if let (TraceKind::Balance(p), TraceKind::Balance(q)) = (&x.kind, &y.kind) {
        return p == q;
    }
    false
}

/// The indent of a line at depth `depth`: two spaces a level.
fn indent(depth: usize) -> String {
    core::iter::repeat_n("  ", depth).collect()
}

/// A node's own lines, numbered `no` at its depth, and the steps that print under it in
/// order (refcore's `explain_node`); a balance's in the balance form, from the walk it read,
/// but for a refused one (ruling P63, #132). Each line its causes print under (a rule's, a
/// def's beside its rules, a group's) takes the next number from `lines` (tally 2.1.8 S8). A
/// `to u` step's causes are those of `owner`, the def cell that holds it, where one does.
/// L §5.18, E §10.
fn node_lines(
    m: &Reality,
    trace: &Trace,
    (at, owner, depth): (usize, Option<usize>, usize),
    no: usize,
    lines: &mut usize,
) -> Result<(Vec<String>, Vec<Step>), Stop> {
    let node = trace.node(at)?;
    let ind = indent(depth);
    let mut head = Vec::new();
    let mut below = Vec::new();
    match &node.kind {
        TraceKind::Row => {
            // a row prints in its item's declared type (L §2.4 Values; tally 2.3.1 R4, Q2.16)
            head.push(format!(
                "{ind}[{no}] row {} = {}",
                node.label,
                typed_value_text(m, node.value.as_ref())?
            ));
            head.extend(node.lines.iter().map(|l| format!("{ind}    {l}")));
        }
        TraceKind::Balance(_) => {
            head.push(format!(
                "{ind}[{no}] {} = {}",
                node.label,
                value_text(m, node.value.as_ref())?
            ));
            // its balance form, rendered from the walk it read when it was read
            head.extend(node.lines.iter().map(|l| format!("{ind}    {l}")));
            // a refused projection's: what the refused balance rests on (P31)
            if !node.children.is_empty() {
                let beside = depth
                    .checked_add(2)
                    .ok_or_else(|| invariant("a derivation's depth"))?;
                let line = next_line(lines)?;
                below.extend(
                    node.children
                        .iter()
                        .map(|c| Step::Cause(at, *c, beside, line)),
                );
            }
        }
        TraceKind::BandRow => head.push(format!("{ind}[{no}] band row {}", node.label)),
        TraceKind::Def(law) => {
            let law = law.map_or_else(String::new, |d| format!(", law date {}", d.text()));
            head.push(format!(
                "{ind}[{no}] {} = {}{law}",
                node.label,
                typed_value_text(m, node.value.as_ref())?
            ));
            head.extend(node.lines.iter().map(|l| format!("{ind}    {l}")));
            let inner = depth
                .checked_add(3)
                .ok_or_else(|| invariant("a derivation's depth"))?;
            // a def cell's rules show once its candidates are known, each with its state
            let shown = node
                .rules
                .values()
                .filter_map(RuleLine::stated)
                .filter(|_| node.shown);
            for (rule, state) in shown {
                below.push(Step::Line(format!(
                    "{ind}    rule {}: {}",
                    rule.label,
                    state.text()
                )));
                // the rule's line reads its `when` and, the winner's, its value
                let line = next_line(lines)?;
                let groups = [rule.when, rule.value.filter(|_| state.won())];
                for group in groups.into_iter().flatten() {
                    let children = &trace.node(group)?.children;
                    below.extend(children.iter().map(|c| Step::Cause(at, *c, inner, line)));
                }
            }
            let beside = depth
                .checked_add(2)
                .ok_or_else(|| invariant("a derivation's depth"))?;
            let line = next_line(lines)?;
            below.extend(
                node.children
                    .iter()
                    .map(|c| Step::Cause(at, *c, beside, line)),
            );
        }
        TraceKind::Step => {
            head.push(format!(
                "{ind}[{no}] {} = {}",
                node.label,
                typed_value_text(m, node.value.as_ref())?
            ));
            let inner = depth
                .checked_add(1)
                .ok_or_else(|| invariant("a derivation's depth"))?;
            let line = next_line(lines)?;
            below.extend(node.children.iter().map(|c| match owner {
                Some(cell) => Step::Cause(cell, *c, inner, line),
                None => Step::Node(*c, inner, line),
            }));
        }
        TraceKind::Root | TraceKind::Group | TraceKind::Side => {
            let value = match (&node.kind, &node.value) {
                (TraceKind::Side, Some(item)) => format!(": {}", side_text(m, item)?),
                _ => String::new(),
            };
            head.push(format!("{ind}[{no}] {}{value}", node.label));
            let inner = depth
                .checked_add(1)
                .ok_or_else(|| invariant("a derivation's depth"))?;
            let line = next_line(lines)?;
            below.extend(node.children.iter().map(|c| Step::Node(*c, inner, line)));
        }
    }
    Ok((head, below))
}

/// The next line's number from `lines`, the count of lines numbered so far (tally 2.1.8 S8).
fn next_line(lines: &mut usize) -> Result<usize, Stop> {
    let line = *lines;
    *lines = line
        .checked_add(1)
        .ok_or_else(|| invariant("a count of a derivation's lines"))?;
    Ok(line)
}

/// A traced value as `explain` prints it, by no static type (refcore's `fmt_value` with
/// none): a value, a hole with its questions, a refusal; `?` where none was kept.
fn value_text(m: &Reality, item: Option<&Item>) -> Result<String, Stop> {
    match item {
        Some(item) => plain_text(m, item),
        None => Ok("?".to_owned()),
    }
}

/// A row's, a def's or a `to` step's value as its derivation prints it, in its type: a `num %`
/// with its `%` (refcore's `fmt_value` with the node's `_t`); `?` where none came. L §2.4
/// Values (tally 2.3.1 R4, Q2.16), E §10.
fn typed_value_text(m: &Reality, item: Option<&Item>) -> Result<String, Stop> {
    match item {
        Some(Item::Value(v)) => v.typed_text(m).map_err(num_stop),
        Some(item) => plain_text(m, item),
        None => Ok("?".to_owned()),
    }
}

/// A line's value as `explain` prints its head: under `partial` a hole in its linear form, as
/// a value line prints it, the derivation below keeping the plain hole; a value in the
/// explained item's type; else [`plain_text`] (refcore's `print_line`, `fmt_value` with the
/// line's `partial` and the ref's static type). L §5.18 Partial answers (tally 2.1.8 R15),
/// §2.4 Values (tally 2.3.1 R4, Q2.16).
///
/// # Errors
///
/// A number's printing error.
pub(super) fn head_text(m: &Reality, item: &Item) -> Result<String, Stop> {
    if let Item::Value(Value::Hole(h)) = item
        && let Some(text) = partial_text(m, h)?
    {
        return Ok(text);
    }
    // in the explained item's type, as a plain ask's line (L §2.4 Values; tally 2.3.1 R4,
    // Q2.16)
    if let Item::Value(v) = item {
        return v.typed_text(m).map_err(num_stop);
    }
    plain_text(m, item)
}

/// A line's value by no static type, as `explain` prints its head (refcore's `fmt_value`
/// with none): a key outside its index and a refusal as `refused: <code> <message>`.
/// L §5.18, §8.4.
pub(super) fn plain_text(m: &Reality, item: &Item) -> Result<String, Stop> {
    match item {
        Item::Refused(r) => Ok(format!("refused: {}", r.text())),
        Item::Value(Value::OutKey { index, text }) => Ok(format!(
            "refused: {} {text} is outside {index}",
            Code::Run(Run::Key).as_str()
        )),
        Item::Value(v) => v.text(m).map_err(num_stop),
    }
}

/// An `as if`'s value inside or outside its pins as `explain` prints it beside its label: a
/// refusal as `refused: <code> <message>`, a hole with its questions, any other value in its type, as
/// L §5.18 prints it (refcore's `_tfmt`). E §10.
fn side_text(m: &Reality, item: &Item) -> Result<String, Stop> {
    match item {
        Item::Refused(r) => Ok(format!("refused: {}", r.text())),
        Item::Value(v) => v.typed_text(m).map_err(num_stop),
    }
}

/// An `ENGINE-INVARIANT` refusal: an explanation's own structure broke.
pub(super) fn invariant(what: &str) -> Stop {
    Stop::Refused(Refusal::new(Code::EngineInvariant, what.to_owned()))
}

#[cfg(test)]
mod tests {
    use crate::api::{Asks, Files, Given, Request, run};

    /// A declared `num %` input and a `num %` def built from a plain number.
    const PCT: &str = r#"model explain_pct
  tally 2
  on 2026-06-30
  start 2026-01-01
  end 2026-12-31

source s "invented"
input p: num %
input n: num

def dp: num % = n

ask e_p: explain p
ask e_dp: explain dp

version v
  cite s
  governs always
  known 2026-01-01
  p = 1 % "s"
  n = 0.1 "s"
"#;

    #[test]
    fn a_declared_items_head_and_rows_print_in_its_type() {
        // L §2.4 Values (tally 2.3.1 R4, Q2.16): the head in the explained item's type, a row
        // and a def in its item's declared type
        let given = vec![Given {
            path: "pct.tally".to_owned(),
            bytes: Some(PCT.as_bytes().to_vec()),
        }];
        let lines = run(Files::new(given), &Request::new(Asks::Every))
            .expect("an answer")
            .lines()
            .to_vec();
        let provenance =
            "version v, source s, \"invented\", locator \"s\", governs always, known 2026-01-01";
        assert_eq!(
            lines,
            [
                "e_dp: 10 %".to_owned(),
                "  [1] dp = 10 %".to_owned(),
                "      rule base: won".to_owned(),
                "        [2] row v:n = 0.1".to_owned(),
                format!("            {provenance}"),
                "  cut 2026-06-30".to_owned(),
                "e_p: 1 %".to_owned(),
                "  [1] row v:p = 1 %".to_owned(),
                format!("      {provenance}"),
                "  cut 2026-06-30".to_owned(),
            ],
            "refcore's bytes"
        );
    }

    /// `to u` steps inside expressions, one a def's whole expression, and a chain through one.
    const STEPS: &str = r#"model steps
  tally 2
  on 2026-06-30
  start 2026-01-01
  end 2026-12-31

source s "invented"
index ns = 1..6

input x: num
input c: num

def twice: num = c + (exp(x) to 1e-3) + (exp(x) to 1e-3)
def whole: num = (ln((exp(x) to 1e-3)) to 1e-2)
def chain[n in ns]: num
  rule base = 1
  rule next beats base = c + (exp(chain[n - 1] / c) to 1e-3) when pos(n) > 1

ask q: ASK

version v
  cite s
  governs always
  known 2026-01-01
  x = 0 "s"
  c = 100 "s"
"#;

    /// The lines of an ask of `STEPS`, provenance and warnings left out.
    fn stepped(what: &str) -> Vec<String> {
        let given = vec![Given {
            path: "steps.tally".to_owned(),
            bytes: Some(STEPS.replace("ASK", what).into_bytes()),
        }];
        let ran = run(Files::new(given), &Request::new(Asks::Every)).expect("an answer");
        let shown = ran.lines().iter();
        let shown = shown.filter(|l| {
            !l.contains("version v") && !l.contains("WARN-") && !l.starts_with("  cut")
        });
        shown.cloned().collect()
    }

    #[test]
    fn a_step_is_a_cause_of_its_own() {
        // L §7.3 "`explain` shows the `to u` steps", §5.18 (#268 item 14, pick P18): at its
        // term's place, as written, once under a line
        assert_eq!(
            stepped("explain twice"),
            [
                "q: 102",
                "  [1] twice = 102",
                "      rule base: won",
                "        [2] row v:c = 100",
                "        [3] exp(x) to 1e-3 = 1",
                "          [4] row v:x = 0",
            ],
            "a step met again under its line prints once"
        );
        assert_eq!(
            stepped("explain whole"),
            [
                "q: 0",
                "  [1] whole = 0",
                "      rule base: won",
                "        [2] exp(x) to 1e-3 = 1",
                "          [3] row v:x = 0",
            ],
            "a def's whole step is the def's own line"
        );
    }

    #[test]
    fn a_long_derivation_folds_through_its_steps() {
        // E §10 Long derivations fold: each cell reads the one before it inside a step
        let lines = stepped("explain chain[6]");
        assert!(
            lines.contains(&"          \u{2026} 4 more steps of chain, 5 .. 2 \u{2026}".to_owned()),
            "{lines:?}"
        );
        assert!(
            lines.contains(&"          [4] chain[1] = 1".to_owned()),
            "{lines:?}"
        );
    }

    /// A payment its walk refuses: the pot holds 20 of the 50 it takes.
    const REFUSED_LEG: &str = r#"model refused_leg
  tally 2
  on 2026-06-30
  start 2026-01-01
  end 2026-12-31

source s "invented"
unit PLN: currency minor 0.01
kind pot: place PLN min 0

input take: money PLN
input d1: date

place acct: accounts PLN lives 2026-01-01..
place sava: pot lives 2026-01-01..

move opa: transfers
  on d1
  leg cash from sava to acct amount take

ask a: explain opa.cash.amount

version v
  cite s
  governs always
  known 2026-01-01
  take = 50.00 PLN
  d1 = 2026-02-10
  opening[acct] = 500.00 PLN at 2026-01-01 start
  opening[sava] = 20.00 PLN at 2026-01-01 start
"#;

    #[test]
    fn a_refused_leg_explains_as_a_refused_cell() {
        // E §10, L §8.2 (tally 2.3.2): its rows, then what it lists, as any refused result
        let given = vec![Given {
            path: "leg.tally".to_owned(),
            bytes: Some(REFUSED_LEG.as_bytes().to_vec()),
        }];
        let answer = run(Files::new(given), &Request::new(Asks::Every)).expect("an answer");
        assert_eq!(
            answer.lines(),
            [
                "a: refused: RUN-PLACE sava is -30.00 PLN after the day's observations and plans of 2026-02-10",
                "  [1] row v:d1 = 2026-02-10",
                "      version v, source s, \"invented\", governs always, known 2026-01-01",
                "  [2] row v:take = 50.00 PLN",
                "      version v, source s, \"invented\", governs always, known 2026-01-01",
                "  unfulfilled: opa",
                "  cut 2026-06-30",
            ],
            "the leg's rows and its refusal"
        );
    }

    #[test]
    fn a_checks_side_prints_its_step_as_written() {
        // L §5.18, §2.4 (#268 item 19)
        assert_eq!(
            stepped("check ln(x) to 1e-3 == whole"),
            ["q: ln(x) to 1e-3 = refused: RUN-DOMAIN ln(0) outside its domain, whole = 0"],
            "the step"
        );
    }
}
