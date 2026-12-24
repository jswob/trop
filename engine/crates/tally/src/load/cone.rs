//! Load's random cone: the items that reach a sample, and each draw's slots, query, ask line, path clause and orientation checked against it.
//! Spec: E §3.1 step 10; L §5.16 (lifting, closed forms, a query over paths stands only in
//! an ask that states paths; a random number of items, a draw past its slots), §5.15
//! (`orient`), §5.18 (`paths N seed S [path P]`), §8.3 item 10 (`LOAD-RANDOM`, `-ASKONLY`,
//! `-ORIENT`, `-PARSE`, `-DOMAIN`).
//! Twin: engine/tools/refcore/check2.py (`m_random_cone`, `m_line_random`, `m_is_random`,
//! `m_adjusts_random`, `m_affine`, `m_closed_form`, `m_finish_random`, `m_check_draw_slots`,
//! `reads_balances`, `m_reaches_any`); eval2.py (`m_path_terms`, its `path p` refusal, at load by issue #83).
//! Invariants: the cone is a least fixed point over the graph's edges, read roles and marks;
//! every walk over an expression or the graph is an explicit stack; the affine form's
//! recursion is counted. The items stay in the reality (`Graph::random`), so the run knows
//! which cells rest on how the draws fall.

use super::check::{Files, Scope, Stands, invariant};
use super::random::{DrawKey, QueryAt, Support, strip, support_max};
use super::stepless::check_to;
use super::steps::refuse;
use super::targets::place_target;
use super::texts::text;
use super::types::refused;
use crate::base::Load;
use crate::eval::expr_parts;
use crate::model::{
    Graph, Mark, MoveInfo, NameKind, Node, NodeKind, ReadRole, Reality, Rel, Target, Ty,
};
use crate::syntax::{
    Ask, AskBody, Bind, DistFnKind, Domain, Expr, PinForm, Postfix, QueryFn, Stop,
};
use std::collections::BTreeSet;

/// How deep the affine form's recursion goes before it is an invariant (R-16).
const AFFINE_DEPTH: u32 = 64;

/// The random cone: its items, the places its random movements book into (`any` when one
/// is a place load can't see) and their kinds (refcore's `rand`, `rplaces`, `rkinds`).
#[derive(Debug, Default)]
struct Cone {
    /// The random items.
    items: BTreeSet<Node>,
    /// The places random movements book into, by their things.
    places: BTreeSet<String>,
    /// Whether one books into a place load can't see.
    any_place: bool,
    /// The kinds of the random movements.
    kinds: BTreeSet<String>,
    /// Whether a random plan is among them, so a binding over `adjustments` can hold a random
    /// change (refcore's `adjusts_random`).
    adjusts: bool,
}

impl Cone {
    /// Whether a running read of `target` reads a place a random movement books into
    /// (refcore's `place_hit`).
    fn place_hit(&self, target: &Target) -> bool {
        if self.places.is_empty() && !self.any_place {
            return false;
        }
        if let Target::Thing(thing) = target
            && !self.any_place
        {
            return self.places.contains(thing);
        }
        true
    }

    /// Whether a running read of `target` reaches the cone: a random move's movements, a
    /// kind holding a random movement's kind, a booked place (refcore's `hit`).
    fn hit(&self, m: &Reality, target: &Target) -> bool {
        match target {
            Target::Move(id) => {
                self.items.contains(&Node::new(NodeKind::Move, id))
                    || self.items.contains(&Node::new(NodeKind::MoveOn, id))
            }
            Target::Kind(kind) => m.subtree(kind).iter().any(|k| self.kinds.contains(k)),
            Target::Thing(_) | Target::PlaceSec(_) | Target::Unknown => self.place_hit(target),
        }
    }

    /// Adds `item`, booking a move's legs' places and its kind (refcore's `add`, `book`).
    fn add(&mut self, m: &Reality, item: &Node) -> Result<(), Stop> {
        self.items.insert(item.clone());
        if !matches!(item.kind, NodeKind::Move | NodeKind::MoveOn) {
            return Ok(());
        }
        let Some(mv) = m.moves.get(&item.id) else {
            return Ok(());
        };
        self.kinds.insert(mv.kind.clone());
        self.adjusts |= is_adjusted(m, mv)?;
        let scope = Scope::new(item.clone(), Stands::Rule, "", 0);
        for leg in &mv.decl.legs {
            for end in [&leg.from, &leg.to] {
                if let Target::Thing(thing) = place_target(m, &scope, end)? {
                    self.places.insert(thing);
                } else {
                    self.any_place = true;
                }
            }
        }
        Ok(())
    }
}

/// Whether a later version can adjust a movement of `mv`: a plan's, since a decision's and a
/// settlement's have no adjustment (refcore's `m_adjusts_random`, its test). E §5 step 2,
/// L §5.14.3. A `fulfils` the settlements don't take yet counts as one that can.
fn is_adjusted(m: &Reality, mv: &MoveInfo) -> Result<bool, Stop> {
    if mv.decision {
        return Ok(false);
    }
    match crate::book::settlement_move(m, mv) {
        Ok(settles) => Ok(!settles),
        Err(Stop::NotBuilt(_)) => Ok(true),
        Err(stop) => Err(stop),
    }
}

/// Whether a binding over `id` can hold adjustments: over the kind `adjustments` or one above
/// it. L §5.14.3, §8.3 item 10.
fn holds_adjustments(m: &Reality, id: &str) -> bool {
    m.subtree(id).contains("adjustments")
}

/// The bindings an expression node writes itself.
fn binds_of(x: &Expr) -> &[Bind] {
    if let Expr::Agg(agg) = x {
        return &agg.binds;
    }
    if let Expr::Query(q) = x {
        return q.binds.as_deref().unwrap_or(&[]);
    }
    if let Expr::Crps(c) = x {
        return c.bind.as_slice();
    }
    if let Expr::Dist(d) = x {
        return d.bind.as_slice();
    }
    if let Expr::Prorata(p) = x {
        return &p.binds;
    }
    &[]
}

/// Whether node `x` binds the adjustments of random movements (refcore's `m_is_random`, its
/// `_dom`). L §5.16 Lifting, §8.3 item 10.
fn binds_changes(m: &Reality, cone: &Cone, x: &Expr) -> bool {
    cone.adjusts
        && binds_of(x)
            .iter()
            .any(|bind| matches!(&bind.domain, Domain::Name { id, .. } if holds_adjustments(m, id)))
}

/// Whether a node kind is an item the cone holds (refcore's `ITEMS`).
fn is_item(node: &Node) -> bool {
    matches!(
        node.kind,
        NodeKind::Input | NodeKind::Def | NodeKind::Fill | NodeKind::Move | NodeKind::MoveOn
    )
}

/// The items that reach a sample of a random fact, through a read role, an edge, a running
/// read of a place a random movement books into, or a binding over `adjustments` that can hold
/// a random movement's; `projections` says whether projections count (refcore's
/// `random_cone`). E §3.1 step 10; L §5.16, §8.3 item 10.
fn random_cone(m: &Reality, graph: &Graph, projections: Projections) -> Result<Cone, Stop> {
    let mut cone = Cone::default();
    let mut changed = true;
    while changed {
        changed = false;
        for (reader, reads) in &graph.rand_edges {
            if cone.items.contains(reader) || !is_item(reader) {
                continue;
            }
            let mut reaches = false;
            for (target, roles) in reads {
                let sample = roles.contains(&ReadRole::Sample);
                let live = roles.iter().any(|r| *r != ReadRole::Query);
                reaches |= live && (sample || cone.items.contains(target));
            }
            if reaches {
                cone.add(m, reader)?;
                changed = true;
            }
        }
        for (reader, reads) in &graph.edges {
            if cone.items.contains(reader) || !is_item(reader) {
                continue;
            }
            let roles = graph.rand_edges.get(reader);
            let mut reaches = false;
            for (target, rels) in reads {
                let only_query = roles
                    .and_then(|r| r.get(target))
                    .is_some_and(|r| only_queried(r));
                let read = rels.iter().any(|r| *r != Rel::Pin);
                reaches |= cone.items.contains(target) && read && !only_query;
            }
            if reaches {
                cone.add(m, reader)?;
                changed = true;
            }
        }
        if cone.adjusts {
            changed |= add_binders(m, graph, &mut cone)?;
        }
        if cone.places.is_empty() && !cone.any_place && cone.kinds.is_empty() {
            continue;
        }
        for (item, marks) in &graph.marks {
            if cone.items.contains(item) || !is_item(item) {
                continue;
            }
            let hit = marks.iter().any(|(mark, target)| match mark {
                Mark::Proj => projections == Projections::Counted && cone.place_hit(target),
                Mark::Bal | Mark::BalNow | Mark::Flows | Mark::Legs => {
                    if let Target::Move(id) = target {
                        cone.items.contains(&Node::new(NodeKind::Move, id))
                    } else {
                        cone.hit(m, target)
                    }
                }
                Mark::LegOf => false,
            });
            if hit {
                cone.add(m, item)?;
                changed = true;
            }
        }
    }
    Ok(cone)
}

/// Adds each item that binds over `adjustments`, or a kind above it, to a cone that holds a
/// random plan; whether it added one (refcore's `random_cone`, its last arm). E §3.1 step 10,
/// L §8.3 item 10.
fn add_binders(m: &Reality, graph: &Graph, cone: &mut Cone) -> Result<bool, Stop> {
    let mut added = false;
    for (kind, items) in &graph.bound_kinds {
        if !holds_adjustments(m, kind) {
            continue;
        }
        for item in items {
            if is_item(item) && !cone.items.contains(item) {
                cone.add(m, item)?;
                added = true;
            }
        }
    }
    Ok(added)
}

/// Whether an item reads a target only inside queries.
fn only_queried(roles: &[ReadRole]) -> bool {
    roles.len() == 1 && roles.contains(&ReadRole::Query)
}

/// The input, def or fill a name reads, if it names one.
fn read_node(m: &Reality, name: &str) -> Option<Node> {
    let kind = m.names.kind(name)?;
    let node_kind = match kind {
        NameKind::Input => NodeKind::Input,
        NameKind::Def => NodeKind::Def,
        NameKind::Fill => NodeKind::Fill,
        NameKind::Unit
        | NameKind::Kind
        | NameKind::Index
        | NameKind::Axis
        | NameKind::Band
        | NameKind::Place
        | NameKind::Move
        | NameKind::Cut
        | NameKind::Version
        | NameKind::Ask
        | NameKind::Source => return None,
    };
    Some(Node::new(node_kind, name))
}

/// Whether a name reads an input or a def declared `dist`: its sample, outside a
/// distribution's role.
fn is_dist_fact(m: &Reality, name: &str) -> bool {
    m.inputs
        .get(name)
        .is_some_and(|i| matches!(i.ty, Some(Ty::Dist(_))))
        || m.defs
            .get(name)
            .is_some_and(|d| matches!(d.ty, Ty::Dist(_)))
}

/// Whether a query or a path score takes its argument over the paths, so a walk for
/// randomness skips it: a query over a random value, or `crps` of a random value.
fn over_paths(e: &Expr) -> bool {
    if let Expr::Query(q) = e {
        return q.binds.is_none();
    }
    if let Expr::Crps(c) = e {
        return c.bind.is_none() && !matches!(strip(strip_to(&c.forecast)), Expr::Dist(_));
    }
    false
}

/// The distribution inside a `to u`, or the expression itself.
fn strip_to(e: &Expr) -> &Expr {
    if let Expr::To(inner, _) = strip(e) {
        return inner;
    }
    e
}

/// Whether an expression's value changes with the path: a sample read, a read of a random
/// item, a binding over the adjustments of random movements, outside the queries and path
/// scores that take it over the paths (refcore's `is_random`). L §5.16, §8.3 item 10.
fn is_random(m: &Reality, cone: &Cone, e: &Expr) -> bool {
    let scope = Scope::new(Node::new(NodeKind::Ask, ""), Stands::Ask, "", 0);
    // The X of each affine form a `cdf`, `pdf`, `pmf` or pin reads as its distribution, not
    // its sample; each node of the walk carries the form whose value holds it, and a node of
    // that value equal to its X is X, as an affine form's value holds no other node equal
    // to X (refcore leaves the node's `_sample` unset).
    let mut exes: Vec<Expr> = Vec::new();
    let mut stack: Vec<(&Expr, Option<usize>)> = vec![(e, None)];
    while let Some((x, within)) = stack.pop() {
        if over_paths(x) {
            continue;
        }
        if binds_changes(m, cone, x) {
            return true;
        }
        let is_exempt = within
            .and_then(|at| exes.get(at))
            .is_some_and(|dist_x| dist_x == x);
        let mut name = None;
        if let Expr::Name(read) = x {
            name = Some(read);
        } else if is_exempt
            && let Expr::Post(base, _) = x
            && let Expr::Name(read) = &**base
        {
            name = Some(read);
        }
        if let Some(name) = name {
            if !is_exempt && is_dist_fact(m, name) {
                return true;
            }
            if read_node(m, name).is_some_and(|n| cone.items.contains(&n)) {
                return true;
            }
        }
        if is_exempt && let Expr::Post(_, posts) = x {
            stack.extend(post_keys(posts).into_iter().map(|key| (key, within)));
            continue;
        }
        let mut values: Vec<(&Expr, usize)> = Vec::new();
        for value in distributions(m, x) {
            if let Some(dist_x) = super::random::affine_x(m, &scope, value) {
                values.push((value, exes.len()));
                exes.push(dist_x);
            }
        }
        for child in expr_parts(x) {
            let own = values.iter().find(|(v, _)| core::ptr::eq(child, *v));
            stack.push((child, own.map(|(_, at)| *at).or(within)));
        }
    }
    false
}

/// The parts of `x` read as a distribution, not a sample: the value of its `cdf`, `pdf` or
/// `pmf`, and each value a pin of its `as if` gives a random fact. L §5.16, §5.11.
fn distributions<'a>(m: &Reality, x: &'a Expr) -> Vec<&'a Expr> {
    if let Expr::DistFn(f) = x {
        return vec![&f.value];
    }
    let Expr::AsIf(_, pins) = x else {
        return Vec::new();
    };
    let given = pins.iter().filter_map(|pin| match &pin.form {
        PinForm::Set { target, value, .. } if is_dist_fact(m, &target.id) => Some(value),
        PinForm::Set { .. }
        | PinForm::Law(_)
        | PinForm::Known(_)
        | PinForm::Wording(..)
        | PinForm::Scenario(_) => None,
    });
    given.collect()
}

/// The key expressions of a read's postfixes.
fn post_keys(posts: &[Postfix]) -> Vec<&Expr> {
    let mut out = Vec::new();
    for post in posts {
        if let Postfix::Keys(keys) = post {
            for key in keys {
                if let crate::syntax::Key::Expr(key) = key {
                    out.push(key);
                }
            }
        }
    }
    out
}

/// Whether an expression reads a balance, flows or a value (refcore's `reads_balances`).
fn reads_balances(e: &Expr) -> bool {
    let mut stack = vec![e];
    while let Some(x) = stack.pop() {
        if matches!(x, Expr::Bal(_) | Expr::Flows(_) | Expr::Value(_)) {
            return true;
        }
        stack.extend(expr_parts(x));
    }
    false
}

/// The random fact `e` reads directly, its sample (refcore's `is_fact`).
fn fact_read(m: &Reality, e: &Expr) -> Option<String> {
    let x = strip(e);
    let base = if let Expr::Post(base, posts) = x
        && posts.iter().all(|p| matches!(p, Postfix::Keys(_)))
    {
        &**base
    } else {
        x
    };
    let Expr::Name(name) = base else {
        return None;
    };
    is_dist_fact(m, name).then(|| name.clone())
}

/// The random facts read directly in an affine form, a sum of known multiples of them
/// plus a known constant; `None` when it isn't one (refcore's `affine`). L §5.16.
fn affine(m: &Reality, cone: &Cone, e: &Expr, depth: u32) -> Result<Option<Vec<String>>, Stop> {
    let depth = depth
        .checked_add(1)
        .filter(|d| *d <= AFFINE_DEPTH)
        .ok_or_else(|| invariant("an affine form nested past its count".to_owned()))?;
    let x = strip(e);
    if let Some(name) = fact_read(m, x) {
        return Ok(Some(vec![name]));
    }
    if !is_random(m, cone, x) {
        return Ok(Some(Vec::new()));
    }
    if let Expr::Neg(inner) = x {
        return affine(m, cone, inner, depth);
    }
    if let Expr::Sum(first, rest) = x {
        let mut out = Vec::new();
        for term in core::iter::once(&**first).chain(rest.iter().map(|(_, t)| t)) {
            let Some(found) = affine(m, cone, term, depth)? else {
                return Ok(None);
            };
            out.extend(found);
        }
        return Ok(Some(out));
    }
    if let Expr::Prod(first, rest) = x {
        let mut k = rest.len();
        while let Some(at) = k.checked_sub(1) {
            let Some((op, factor)) = rest.get(at) else {
                return Err(invariant("a product's factor out of range".to_owned()));
            };
            let prefix_random = is_random(m, cone, first)
                || rest.iter().take(at).any(|(_, f)| is_random(m, cone, f));
            let factor_random = is_random(m, cone, factor);
            if *op == crate::syntax::MulOp::Mul {
                if !prefix_random {
                    return affine(m, cone, factor, depth);
                }
                if factor_random {
                    return Ok(None);
                }
            } else if factor_random {
                return Ok(None);
            }
            k = at;
        }
        return affine(m, cone, first, depth);
    }
    Ok(None)
}

/// `LOAD-RANDOM`: a query with no closed form needs `paths N seed S`.
fn no_closed(q: &str, why: &str) -> Stop {
    refused(
        Load::Random,
        format!("{q} has no closed form{why}; state paths N seed S"),
    )
}

/// A query's closed form, decided at load: the random facts it reads; `LOAD-RANDOM` when
/// there is none (refcore's `closed_form`). L §5.16, its table.
fn closed_form(m: &Reality, cone: &Cone, form: &Expr) -> Result<Vec<String>, Stop> {
    let q = text(form);
    let Expr::Query(query) = form else {
        return Err(no_closed(&q, ""));
    };
    if query.filter.is_some() {
        return Err(no_closed(&q, " (a query with where)"));
    }
    let arg = strip(&query.arg);
    let xs = if query.func == QueryFn::Share {
        let Expr::Cmp(cmp) = arg else {
            return Err(no_closed(&q, ""));
        };
        let (left, _, right, _) = &**cmp;
        let lr = is_random(m, cone, left);
        let rr = is_random(m, cone, right);
        if lr && rr {
            return Err(no_closed(&q, " (random values on both sides)"));
        }
        let side = if lr { left } else { right };
        match affine(m, cone, side, 0)? {
            Some(xs) if xs.len() == 1 => xs,
            Some(_) | None => {
                return Err(no_closed(
                    &q,
                    " (one random fact, read directly, in an affine form, is needed)",
                ));
            }
        }
    } else {
        let Some(xs) = affine(m, cone, arg, 0)?.filter(|xs| !xs.is_empty()) else {
            return Err(no_closed(&q, ""));
        };
        if query.func == QueryFn::Quantile && xs.len() != 1 {
            return Err(no_closed(&q, " (a quantile of more than one random fact)"));
        }
        xs
    };
    for name in &xs {
        if read_node(m, name).is_some_and(|n| cone.items.contains(&n)) {
            return Err(no_closed(&q, &format!(" ({name} has a random parameter)")));
        }
    }
    Ok(xs)
}

/// The refusal of a `share` at `at` of one of `facts` that needs `to u` and hasn't one
/// (`stepless.rs`), at its line. L §5.16.
fn stepless(m: &Reality, at: &QueryAt, facts: &[String]) -> Option<Stop> {
    if !matches!(&at.form, Expr::Query(q) if q.func == QueryFn::Share) {
        return None;
    }
    let scope = Scope::new(at.item.clone(), at.stands, &at.at.0, at.at.1);
    let mut checks = facts
        .iter()
        .map(|def| check_to(m, def, DistFnKind::Cdf, ("share", at.under)));
    checks.find_map(Result::err).map(|stop| scope.place(stop))
}

/// Whether an ask line's value is random: it reaches the cone outside a query, or its own
/// balance, flows or projection reads a place a random movement books into (refcore's
/// `line_random`). E §3.1 step 10; L §8.3 item 10.
fn line_random(m: &Reality, cone: &Cone, ask: &Ask, e: &Expr) -> Result<bool, Stop> {
    if is_random(m, cone, e) {
        return Ok(true);
    }
    let scope = Scope::new(Node::new(NodeKind::Ask, &ask.id), Stands::Ask, "", 0);
    let mut stack = vec![e];
    while let Some(x) = stack.pop() {
        if over_paths(x) {
            continue;
        }
        let mut read = None;
        if let Expr::Bal(bal) = x {
            read = Some((
                bal.proj.from.is_some(),
                place_target(m, &scope, &bal.place)?,
            ));
        } else if let Expr::Flows(flows) = x {
            read = Some((false, flows_target(m, &scope, &flows.target)?));
        }
        if let Some((proj, target)) = read
            && (!proj || ask.random.is_none())
            && cone.hit(m, &target)
        {
            return Ok(true);
        }
        stack.extend(expr_parts(x));
    }
    Ok(false)
}

/// What `flows(x, …)` marks: a decision's movements, or a place.
fn flows_target(m: &Reality, scope: &Scope, target: &Expr) -> Result<Target, Stop> {
    if let Expr::Name(id) = strip(target)
        && let Some(mv) = m.moves.get(id)
    {
        if mv.decision {
            return Ok(Target::Move(id.clone()));
        }
        return Ok(Target::Unknown);
    }
    place_target(m, scope, target)
}

/// Whether `start` reaches one of `targets` over the edges and the read roles (refcore's
/// `reaches_any`).
fn reaches_any(graph: &Graph, start: &Node, targets: &BTreeSet<Node>) -> bool {
    let mut seen = BTreeSet::new();
    let mut stack = vec![start.clone()];
    while let Some(x) = stack.pop() {
        if !seen.insert(x.clone()) {
            continue;
        }
        if targets.contains(&x) {
            return true;
        }
        if let Some(reads) = graph.edges.get(&x) {
            stack.extend(reads.keys().cloned());
        }
        if let Some(reads) = graph.rand_edges.get(&x) {
            stack.extend(reads.keys().cloned());
        }
    }
    false
}

/// `LOAD-RANDOM` for a query of a value that is not random.
fn not_random(q: &crate::syntax::Query) -> Stop {
    let word = match q.func {
        QueryFn::Mean => "mean",
        QueryFn::Share => "share",
        QueryFn::Quantile => "quantile",
    };
    refused(
        Load::Random,
        format!(
            "{word} of a value that is not random: a query is asked of a random value (L §5.16)"
        ),
    )
}

/// Whether a query's argument and `where` read nothing random and no balance (refcore's
/// `finish_random`, its first test).
fn unrandom(m: &Reality, cone: &Cone, q: &crate::syntax::Query) -> bool {
    let filter_random = match &q.filter {
        Some(f) => is_random(m, cone, f),
        None => false,
    };
    !is_random(m, cone, &q.arg) && !filter_random && !reads_balances(&q.arg)
}

/// A whole number as refcore's `%d` prints it, of any size; an ask's path counts are parsed
/// integers (L §2.3 `INT`).
fn int_text(n: &crate::num::Num) -> Result<String, Stop> {
    n.integer_text()
        .ok_or_else(|| invariant("a path count that isn't an integer".to_owned()))
}

/// `LOAD-RANDOM a query over paths on a path p line`: an ask that states `paths N seed S`
/// evaluates the queries and path scores its line holds over its paths, and a `path p` line
/// holds none (L §5.16). Load refuses it whatever the asks (issue #83, the coordinator's
/// ruling), last in load, as the run would after it, at the ask's file and line, as every
/// load refusal (refcore's `check_path_line`). L §8.3.
///
/// # Errors
///
/// That refusal, for the first such query.
pub(super) fn check_path_lines(
    m: &Reality,
    queries: &[QueryAt],
    files: &Files,
) -> Result<(), Stop> {
    for at in queries {
        if at.item.kind != NodeKind::Ask || m.asks_alone.contains_key(&at.item.id) {
            continue;
        }
        let Some(ask) = m.asks.iter().find(|ask| ask.id == at.item.id) else {
            continue;
        };
        if ask.paths.is_some() && ask.path.is_some() {
            let message = "a query over paths on a path p line".to_owned();
            return Err(refuse(
                Load::Random,
                message,
                files.get("ask", &ask.id)?,
                ask.line,
            ));
        }
    }
    Ok(())
}

/// `LOAD-RANDOM` for a slot key whose range ends at a random input or def, at a key of an
/// integer index, when a distribution its rows or rules write can draw past the index's last
/// key (refcore's `m_check_draw_slots`, with `discrete`'s keys seen, issue #75). L §5.16
/// (a random number of items), §8.3.
///
/// # Errors
///
/// `LOAD-RANDOM the draw <x> can exceed the last slot of <index>`, at the key's line.
fn check_draw_slots(m: &Reality, cone: &Cone, draws: &[DrawKey]) -> Result<(), Stop> {
    for draw in draws {
        if !is_random(m, cone, &draw.end) {
            continue;
        }
        let Some(index) = m.indexes.get(&draw.index).filter(|index| index.is_int) else {
            continue;
        };
        let mut last: Option<i64> = None;
        for key in index.keys() {
            if let crate::model::KeyVal::Int(k) = key {
                last = Some(last.map_or(*k, |top| top.max(*k)));
            }
        }
        let Some(last) = last else {
            continue;
        };
        for value in drawn_values(m, &draw.end) {
            let past = match support_max(m, &value) {
                Support::Unbounded => true,
                Support::UpTo(top) => top
                    .compare(&crate::num::Num::int(last))
                    .map_err(|_| invariant("a draw's support compared".to_owned()))?
                    .is_gt(),
                Support::Unseen => false,
            };
            if past {
                let message = format!(
                    "the draw {} can exceed the last slot of {}",
                    text(&draw.end),
                    draw.index
                );
                let scope = Scope::new(
                    Node::new(NodeKind::Ask, ""),
                    Stands::Ask,
                    &draw.at.0,
                    draw.at.1,
                );
                return Err(scope.place(refused(Load::Random, message)));
            }
        }
    }
    Ok(())
}

/// The values a read of an input or a def is written as: the input's rows, the def's rules
/// (refcore's `row.value` and `rv.node.value`). L §5.16.
fn drawn_values(m: &Reality, end: &Expr) -> Vec<Expr> {
    let name = if let Expr::Name(name) = end {
        name
    } else if let Expr::Post(base, posts) = end
        && let (Expr::Name(name), [Postfix::Keys(_)]) = (&**base, posts.as_slice())
    {
        name
    } else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if let Some(input) = m.inputs.get(name) {
        for row in &input.rows {
            if let crate::syntax::Value::Dist(node) = &row.value {
                out.push(node.clone());
            }
        }
    } else if let Some(def) = m.defs.get(name) {
        for (_, versions) in &def.rules {
            for rule in versions {
                if let crate::syntax::RuleValue::Expr(value) = &rule.rule.value {
                    out.push(value.clone());
                }
            }
        }
    }
    out
}

/// Whether the cone counts projections: an ask line with its own random clause gives each
/// projection it reaches that clause, so its cone leaves them out (refcore's `with_proj`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Projections {
    /// Projections count.
    Counted,
    /// Projections are left out.
    Left,
}

/// The cone marked, then each query (a closed form, or an ask's paths), each ask line (no
/// random value outside a query), each ask's paths clause, and each ask that reaches `crps`
/// or `pdf` (`orient`) checked (refcore's `finish_random`). E §3.1 step 10; L §5.16, §5.15,
/// §5.18. Returns the random items, and the refusals of a `share` with no `to u`, which come
/// after every one made here.
///
/// # Errors
///
/// `LOAD-RANDOM`, `-ASKONLY`, `-PARSE`, `-DOMAIN` or `-ORIENT` at its line.
pub(super) fn finish_random(
    m: &Reality,
    queries: &[QueryAt],
    orient_items: &BTreeSet<Node>,
    draws: &[DrawKey],
    files: &Files,
) -> Result<(BTreeSet<Node>, Vec<Stop>), Stop> {
    let mut shares = Vec::new();
    let cone = random_cone(m, &m.graph, Projections::Counted)?;
    check_draw_slots(m, &cone, draws)?;
    let asks: Vec<&Ask> = m
        .asks
        .iter()
        .filter(|a| !m.asks_alone.contains_key(&a.id))
        .collect();
    for at in queries {
        let place =
            |stop: Stop| Scope::new(at.item.clone(), at.stands, &at.at.0, at.at.1).place(stop);
        let ask = if at.item.kind == NodeKind::Ask {
            asks.iter().find(|a| a.id == at.item.id)
        } else {
            None
        };
        let query = if let Expr::Query(q) = &at.form {
            Some(q)
        } else {
            None
        };
        let flat = query.is_some_and(|q| unrandom(m, &cone, q));
        if ask.is_none()
            && let Some(q) = query
        {
            if flat {
                return Err(place(not_random(q)));
            }
            match closed_form(m, &cone, &at.form) {
                Err(Stop::Refused(r)) if r.code() == crate::base::Code::Load(Load::Random) => {
                    let message = format!("{} has no closed form outside an ask", text(&at.form));
                    return Err(place(refused(Load::AskOnly, message)));
                }
                other => shares.extend(stepless(m, at, &other.map_err(place)?)),
            }
            continue;
        }
        if ask.is_some_and(|a| a.paths.is_some()) {
            continue;
        }
        if at.item.kind != NodeKind::Ask && matches!(at.form, Expr::Crps(_)) {
            let message = "crps of a random value outside a paths ask".to_owned();
            return Err(place(refused(Load::Random, message)));
        }
        if flat && let Some(q) = query {
            return Err(place(not_random(q)));
        }
        let facts = closed_form(m, &cone, &at.form).map_err(place)?;
        shares.extend(stepless(m, at, &facts));
    }
    let base_cone = random_cone(m, &m.graph, Projections::Left)?;
    for ask in &asks {
        let file = files.get("ask", &ask.id)?;
        let place = |stop: Stop| {
            Scope::new(
                Node::new(NodeKind::Ask, &ask.id),
                Stands::Ask,
                file,
                ask.line,
            )
            .place(stop)
        };
        let exprs: Vec<&Expr> = match &ask.body {
            AskBody::Exprs(es) => es.iter().collect(),
            AskBody::Check(l, r, _) => vec![l, r],
            AskBody::Explain(e) | AskBody::InputsOf(e) => vec![e],
            AskBody::Solve(s) => vec![&s.left, &s.right],
            AskBody::Residuals(_) | AskBody::ReadersOf(_) | AskBody::Diff(_) => Vec::new(),
        };
        let used = if ask.random.is_some() {
            &base_cone
        } else {
            &cone
        };
        for e in exprs {
            if ask.path.is_none() && line_random(m, used, ask, e).map_err(place)? {
                let message = format!("ask {}: {} is random; apply a query", ask.id, text(e));
                return Err(place(refused(Load::Random, message)));
            }
        }
        if let (Some(p), None) = (&ask.path, &ask.paths) {
            let message = format!("cannot parse: path {} without paths N seed S", int_text(p)?);
            return Err(place(refused(Load::Parse, message)));
        }
        if let Some((n, _)) = &ask.paths {
            let one = crate::num::Num::int(1);
            if n.compare(&one).map_err(super::steps::num_stop)? == core::cmp::Ordering::Less {
                let message = format!("paths {}: N is at least 1", int_text(n)?);
                return Err(place(refused(Load::Domain, message)));
            }
            if let Some(p) = &ask.path {
                let below = p.compare(&one).map_err(super::steps::num_stop)?;
                let above = p.compare(n).map_err(super::steps::num_stop)?;
                if below == core::cmp::Ordering::Less || above == core::cmp::Ordering::Greater {
                    let message = format!("path {} is outside 1..{}", int_text(p)?, int_text(n)?);
                    return Err(place(refused(Load::Domain, message)));
                }
            }
        }
    }
    for ask in &asks {
        if ask.orient.is_some() {
            continue;
        }
        let node = Node::new(NodeKind::Ask, &ask.id);
        if reaches_any(&m.graph, &node, orient_items) {
            let file = files.get("ask", &ask.id)?;
            let message = format!("ask {} reaches crps or pdf without orient", ask.id);
            let scope = Scope::new(node, Stands::Ask, file, ask.line);
            return Err(scope.place(refused(Load::Orient, message)));
        }
    }
    Ok((cone.items, shares))
}

#[cfg(test)]
mod tests {
    use crate::Source;
    use crate::base::{Code, Load};
    use crate::load::load;
    use crate::model::{Node, NodeKind, Reality};
    use crate::syntax::{Stop, parse_reality};

    /// A model with a drawn fact and a stated one; the tests add a payment of either amount.
    const HEAD: &str = r#"model changes
  tally 2
  on 2026-03-01
  start 2026-01-01
  end 2026-06-30

source s "invented values"

unit PLN: currency minor 0.01

place konto: accounts PLN lives 2026-01-01..

place world: outside lives 1900-01-01..

input rain[m in months]: dist

input gain: money PLN

input dom: int

input yr: year

"#;

    /// A payment of a drawn amount.
    const DRAWN: &str = r"move sale[m in months]: transfers
  on day_of(m, dom)
  leg cash from world to konto amount round(gain * rain[m], minor(PLN), half-up)

";

    /// A payment of a stated amount.
    const STATED: &str = r"move bill[m in months]: transfers
  on day_of(m, dom)
  leg cash from konto to world amount gain

";

    const ROWS: &str = r"version v
  cite s
  governs always
  known 2026-01-01
  opening[konto] = 100 PLN at 2026-01-01 start
  rain[*] = binomial(1, 0.25)
  gain = 100 PLN
  dom = 10
  yr = 2026
";

    fn loaded(payment: &str, reads: &str) -> Result<Reality, Stop> {
        let files = parse_reality(&[Source {
            path: "changes.tally".to_owned(),
            text: format!("{HEAD}{payment}{reads}{ROWS}"),
        }])
        .expect("parses");
        load(files)
    }

    #[test]
    fn a_binding_over_the_changes_of_a_drawn_payment_is_random() {
        // L §8.3 item 10, #290 item 1: and so is what reads it, and a binding over a kind above
        let defs = r"def by_adj: money PLN = sum(a.change for a in adjustments over yr)

def twice: money PLN = by_adj + by_adj

def all: int = count(e in events over yr)

";
        let m = loaded(DRAWN, defs).expect("loads");
        for id in ["by_adj", "twice", "all"] {
            let def = Node::new(NodeKind::Def, id);
            assert!(m.graph.random.contains(&def), "{id}, of a drawn payment");
        }
        let sale = Node::new(NodeKind::Move, "sale");
        assert!(m.graph.random.contains(&sale), "the payment itself");
        let stated = loaded(STATED, defs).expect("loads");
        for id in ["by_adj", "twice", "all"] {
            let def = Node::new(NodeKind::Def, id);
            assert!(
                !stated.graph.random.contains(&def),
                "{id}, of a stated payment"
            );
        }
    }

    #[test]
    fn an_ask_of_a_random_change_needs_a_query() {
        let ask = "ask q: sum(a.change for a in adjustments over 2026)\n\n";
        let code = match loaded(DRAWN, ask) {
            Err(Stop::Refused(refusal)) => Some(refusal.code()),
            _ => None,
        };
        assert_eq!(code, Some(Code::Load(Load::Random)), "a drawn payment's");
        assert!(loaded(STATED, ask).is_ok(), "a stated payment's");
    }
}
