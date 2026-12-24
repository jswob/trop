//! What load decides from the item graph: cycles, guarded recurrences, unread items, running reads, the decisions' reach, walk-bound defs, left-out moves, the strata.
//! Spec: E §3.1 steps 6–8; L §5.11 (a same-key cycle; a recurrence read guarded by a
//! condition on its key; reading itself both earlier and later), §5.14.1 (running reads
//! and `reads`, decisions, walk-bound defs, the movements a projection leaves out),
//! §5.14.2 (the order within a day: the decision graph, written `before` and `after`,
//! cycles), §8.3 (`LOAD-CYCLE`, `-GUARD`, `-READS`, `-ORDER`), §5.5 (`LOAD-FORKS`), §8.5
//! (`WARN-UNREAD`).
//! Twin: engine/tools/refcore/check.py (`Checker.run` from `check_graph` on, `check_graph`,
//! `_cycles`); check3.py (`_tname`, `_covers`, `m_check_moves_graph`, `m_strata`, `_meets`).
//! Invariants: every search of the graph is a loop over an explicit stack (R-16); cycles are
//! searched from sorted nodes over sorted reads, as refcore searches them, so a refusal names
//! the cycle refcore names; the moves' running reads are checked by id and their marks in
//! the order of refcore's `repr` of them, an explicit text key; the strata are the layers of
//! an acyclic graph once each cycle no written order breaks is one component.

use super::across::{
    check_literal_ranges, check_period_keys, check_proj_seen, check_scenario_moves,
    check_schedules, check_seen_day_limits, check_seen_days,
};
use super::check::{Files, ShiftRead, walk};
use super::cone::{check_path_lines, finish_random};
use super::lawdates::{check_lawdates, check_move_lawdates, dated_clauses, dated_wheres};
use super::parts::{arrival_reads, parts_walk_bound};
use super::pins::{ask_files, check_forks};
use super::srows::check_srow_reads;
use super::steps::{Loader, refuse};
use crate::base::{Code, Load, Refusal, Warn};
use crate::model::{
    Domain, Fulfils, GapRole, Graph, Mark, MoveInfo, Node, NodeKind, Reality, Rel, Shift, Target,
    Ty,
};
use crate::syntax::{AskBody, Field, Lit, Order, Section, Stop, Value as Written};
use std::collections::{BTreeMap, BTreeSet};

/// An invariant of the graph's own searches broken: a cycle or a layer that must exist.
fn broken(what: &str) -> Stop {
    Stop::Refused(Refusal::new(Code::EngineInvariant, what.to_owned()))
}

/// A node's state in a depth-first search.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Visit {
    /// On the current path.
    Open,
    /// Done with.
    Done,
}

impl Loader {
    /// The item graph and what load decides from it, in refcore's order (`Checker.run` from
    /// `check_graph` on): the walk; same-key cycles, recurrence reads and their guards, law
    /// dates, the asks' axis combinations, unread items; the running reads, the decisions' reach, walk-bound defs (an
    /// arrival rule's among them), left-out moves, the strata; an arrival rule's reads of its
    /// own day; a decision's balances of days load sees; periods
    /// across keys; moves' law dates; what a scenario's expression rows read; schedules that
    /// give no date (issue #72). A scenario's reality keeps only the asks its world evaluates.
    /// E §3.1 steps 5–8; L §4.2, §4.3, §5.11, §5.14.1, §5.14.2, §6.4.
    pub(super) fn build_graph(&mut self) -> Result<(), Stop> {
        let files = Files::of(&self.sections);
        let mut walked = walk(&self.m, &self.sections)?;
        self.m.asks.retain(|ask| !walked.dropped.contains(&ask.id));
        self.m.asks_alone = core::mem::take(&mut walked.alone);
        self.m.asks_unresolved = core::mem::take(&mut walked.unresolved);
        self.m.keyed_checks = core::mem::take(&mut walked.keyed_checks);
        self.m.list_keys = core::mem::take(&mut walked.list_keys);
        self.m.narrow_tests = core::mem::take(&mut walked.narrow_used);
        self.m.types = core::mem::take(&mut walked.types);
        // a literal read anywhere is load's to check, whatever the asks, after the rows' (R5)
        self.range_keys
            .extend(core::mem::take(&mut walked.range_keys));
        for fact in core::mem::take(&mut walked.facts) {
            if let Some(mv) = self.m.moves.get_mut(&fact.id) {
                mv.read_targets = fact.read_targets;
                mv.changes = fact.changes;
            }
        }
        same_key_cycles(&self.m, &self.sections, &walked.graph)?;
        recurrences(&self.m, &walked.graph, &walked.shifts)?;
        let dated = check_lawdates(&self.m, &walked, &files)?;
        (self.m.asks_dated_cut, self.m.asks_dated_where) = dated_clauses(&self.m, &walked, &dated);
        walked.graph.ask_axes = check_forks(&self.m, &walked.graph, &files)?;
        walked.graph.ask_files = ask_files(&self.m, &files)?;
        let unread_items = unread(&self.m, &walked.graph);
        self.m.warnings.extend(unread_items);
        let decided = from_decisions(&self.m, &walked.graph);
        walked.graph.marked = marked_decisions(&self.m, &walked.graph);
        running_reads(&self.m, &walked.graph, &decided, &files)?;
        let mut graph = core::mem::take(&mut walked.graph);
        graph.from_decisions = decided;
        let mut bound = walk_bound(&self.m, &graph);
        bound.extend(parts_walk_bound(&self.m, &graph));
        graph.walk_bound = bound;
        graph.left_out = left_out(&graph);
        self.m.graph = graph;
        self.m.graph.leg_attrs = crate::walk::leg_attrs(&self.m);
        self.members_fulfilled()?;
        self.strata()?;
        arrival_reads(&self.m, &self.m.graph, &files)?;
        check_seen_days(&self.m, &walked.day_reads, &files, self.how)?;
        check_seen_day_limits(&self.m, &files, self.how)?;
        check_literal_ranges(&self.m, &files, self.how)?;
        check_period_keys(&self.m, &walked.periods, self.how)?;
        check_move_lawdates(&self.m, &walked, &dated, &files)?;
        for (id, keys) in dated_wheres(&self.m, &walked, &dated) {
            if let Some(mv) = self.m.moves.get_mut(&id) {
                mv.dated_wheres = keys;
            }
        }
        let (random, formed) = finish_random(
            &self.m,
            &walked.queries,
            &walked.orient_items,
            &walked.draws,
            &files,
        )?;
        if let Some(stop) = walked.stepless.iter().chain(&formed.shares).next() {
            return Err(stop.clone());
        }
        self.m.queries = formed.forms;
        check_proj_seen(&self.m, &walked.projs, &random, self.how)?;
        self.m.graph.random = random;
        check_srow_reads(&self.m, &walked.srows, &walked.read_order)?;
        check_schedules(&self.m, &files, self.how)?;
        check_scenario_moves(&self.m, &files, self.how)?;
        check_path_lines(&self.m, &walked.queries, &files)
    }

    /// The decision graph and its layers: who acts after whom, the written orders, the
    /// cycles no order breaks, each decision's stratum (refcore's `m_strata`). E §3.1 step 8;
    /// L §5.14.2.
    fn strata(&mut self) -> Result<(), Stop> {
        let m = &self.m;
        let mut decisions: Vec<String> = m
            .moves
            .entries()
            .filter(|(_, mv)| mv.decision)
            .map(|(id, _)| id.clone())
            .collect();
        decisions.sort();
        let mut after = BTreeMap::new();
        for a in &decisions {
            let acts_after = decisions
                .iter()
                .filter(|b| *b != a && acts_after(m, a, b))
                .cloned()
                .collect();
            after.insert(a.clone(), acts_after);
        }
        let mut written = BTreeSet::new();
        for a in &decisions {
            let Some(mv) = m.moves.get(a) else {
                continue;
            };
            for (order, other) in &mv.decl.order {
                self.written_order(a, *order, other, &mut after, &mut written)?;
            }
        }
        if let Some(cycle) = written_cycle(&written)? {
            // a cycle of written orders is LOAD-ORDER, a move before itself its smallest
            // (L §5.14.2 Cycles; tally 2.3.1 S11, N245.8)
            let message = format!("{}: written orders form a cycle", cycle.join(" before "));
            let first = cycle
                .first()
                .ok_or_else(|| broken("a cycle of written orders with no move"))?;
            return Err(self.at_move(first, Load::Order, message));
        }
        self.composed_orders(&mut after, &mut written)?;
        let groups = match order_cycles(&self.m.graph, &after, &decisions) {
            Ok(groups) => merge(groups),
            Err(cycle) => return Err(self.unordered(&cycle)),
        };
        for group in &groups {
            join(group, &mut after);
        }
        let levels = levels(&self.m, &after)?;
        let mut classes = Vec::new();
        for (id, mv) in self.m.moves.entries() {
            let stratum = if mv.decision {
                *levels
                    .get(id)
                    .ok_or_else(|| broken("a decision has no stratum"))?
            } else {
                0
            };
            let reads_own = mv
                .read_targets
                .iter()
                .any(|read| !matches!(read, Target::Move(_)) && meets(&self.m, read, &mv.changes));
            classes.push((id.clone(), stratum, mv.decision && reads_own));
        }
        for (id, stratum, reads_own) in classes {
            if let Some(mv) = self.m.moves.get_mut(&id) {
                mv.stratum = stratum;
                mv.self_reads = reads_own;
            }
        }
        self.m.graph.after = after;
        self.m.graph.order_groups = groups;
        self.m.graph.written_order = written;
        Ok(())
    }

    /// `a before b` or `a after b`, a decision's written order against another decision
    /// (refcore's `m_strata`, its `before` and `after` lines). L §5.14.2.
    fn written_order(
        &self,
        a: &str,
        order: Order,
        b: &str,
        after: &mut BTreeMap<String, BTreeSet<String>>,
        written: &mut BTreeSet<(String, String)>,
    ) -> Result<(), Stop> {
        let word = match order {
            Order::Before => "before",
            Order::After => "after",
        };
        if !self.m.moves.contains(b) {
            return Err(self.at_move(a, Load::Name, format!("unknown move {b} ({word} {b})")));
        }
        if a == b {
            // L §8.3's one form, for `after` too: instances of one move go by `ties by` (§5.14.2).
            let message = format!("{a} before {a}: a move isn't ordered against itself");
            return Err(self.at_move(a, Load::Order, message));
        }
        if !after.contains_key(b) {
            if order == Order::Before {
                let message = format!("{a} before {b}: {b} is a plan or an observation");
                return Err(self.at_move(a, Load::Order, message));
            }
            return Ok(());
        }
        let reads_legs = self
            .m
            .moves
            .get(a)
            .is_some_and(|mv| mv.read_targets.contains(&Target::Move(b.to_owned())));
        let (later, earlier) = match order {
            Order::Before if reads_legs => {
                let message = format!("{a} before {b} contradicts a read of {b}'s legs");
                return Err(self.at_move(a, Load::Order, message));
            }
            Order::Before => (b, a),
            Order::After => (a, b),
        };
        if let Some(set) = after.get_mut(later) {
            set.insert(earlier.to_owned());
        }
        if let Some(set) = after.get_mut(earlier) {
            set.remove(later);
        }
        written.insert((later.to_owned(), earlier.to_owned()));
        Ok(())
    }

    /// Written orders compose: `save before spend` and `spend before top` order `save`
    /// before `top`, and a composed order stands for its pair in place of their read edges,
    /// as a written one does; orders written both ways stay as written, and a composed order
    /// against a read of the later one's legs is refused (refcore's `m_strata`). L §5.14.2.
    fn composed_orders(
        &self,
        after: &mut BTreeMap<String, BTreeSet<String>>,
        written: &mut BTreeSet<(String, String)>,
    ) -> Result<(), Stop> {
        let closure = closure(written);
        let composed: Vec<(String, String)> = closure.difference(written).cloned().collect();
        for (later, earlier) in composed {
            if closure.contains(&(earlier.clone(), later.clone())) {
                continue;
            }
            let reads_legs = self
                .m
                .moves
                .get(&earlier)
                .is_some_and(|mv| mv.read_targets.contains(&Target::Move(later.clone())));
            if reads_legs {
                let message =
                    format!("{earlier} before {later} contradicts a read of {later}'s legs");
                return Err(self.at_move(&earlier, Load::Order, message));
            }
            if let Some(set) = after.get_mut(&later) {
                set.insert(earlier.clone());
            }
            if let Some(set) = after.get_mut(&earlier) {
                set.remove(&later);
            }
            written.insert((later, earlier));
        }
        Ok(())
    }

    /// `LOAD-ORDER` for decisions that read each other on days load knows, with no
    /// written order. L §5.14.2.
    fn unordered(&self, cycle: &[String]) -> Stop {
        let Some(first) = cycle.first() else {
            return broken("an empty cycle of decisions");
        };
        let message = format!(
            "decisions {} read each other with no before or after",
            cycle.join(" and ")
        );
        self.at_move(first, Load::Order, message)
    }

    /// A refusal at the move `id`'s section.
    fn at_move(&self, id: &str, code: Load, message: String) -> Stop {
        let found = self.sections.iter().find_map(|(file, section)| {
            if let Section::Move(mv) = section
                && mv.id == id
            {
                Some((file.as_str(), mv.line))
            } else {
                None
            }
        });
        match found {
            Some((file, line)) => refuse(code, message, file, line),
            None => Stop::Refused(Refusal::new(Code::Load(code), message)),
        }
    }
}

/// The first cycle the written orders `(later, earlier)` form, as refcore's `m_strata` walks
/// them: from each earlier move by name, through the moves it is written before, by name; the
/// cycle's moves in order from the one met again, that one again at its end. L §5.14.2 Cycles
/// (tally 2.3.1 S11).
///
/// # Errors
///
/// `ENGINE-INVARIANT` where the walk's own path breaks (G3's review N9).
fn written_cycle(written: &BTreeSet<(String, String)>) -> Result<Option<Vec<String>>, Stop> {
    // each earlier move's later ones, by name: the pairs ordered by the earlier move, then
    // grouped, so every list is built from its members
    let ordered: BTreeSet<(&str, &str)> = written
        .iter()
        .map(|(later, earlier)| (earlier.as_str(), later.as_str()))
        .collect();
    let pairs: Vec<(&str, &str)> = ordered.into_iter().collect();
    let mut before: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for group in pairs.chunk_by(|one, two| one.0 == two.0) {
        let &(earlier, _) = group
            .first()
            .ok_or_else(|| broken("an empty group of written orders"))?;
        before.insert(earlier, group.iter().map(|&(_, later)| later).collect());
    }
    // a move on the walk's path is `false`, one whose walk is done `true`
    let mut done: BTreeMap<&str, bool> = BTreeMap::new();
    for start in before.keys() {
        if done.contains_key(start) {
            continue;
        }
        done.insert(start, false);
        let mut path: Vec<(&str, usize)> = vec![(start, 0)];
        while let Some(&(node, next)) = path.last() {
            let later = before.get(node).and_then(|ls| ls.get(next)).copied();
            if let Some(top) = path.last_mut() {
                top.1 = next
                    .checked_add(1)
                    .ok_or_else(|| broken("a move written before more moves than there are"))?;
            }
            let Some(later) = later else {
                done.insert(node, true);
                path.pop();
                continue;
            };
            match done.get(later) {
                Some(false) => {
                    // a move on the path is marked `false`, so the path holds it
                    let from = path
                        .iter()
                        .position(|(n, _)| *n == later)
                        .ok_or_else(|| broken("a move on the walk's path that the path lacks"))?;
                    let mut cycle: Vec<String> = path
                        .iter()
                        .skip(from)
                        .map(|(n, _)| (*n).to_owned())
                        .collect();
                    cycle.push(later.to_owned());
                    return Ok(Some(cycle));
                }
                Some(true) => {}
                None => {
                    done.insert(later, false);
                    path.push((later, 0));
                }
            }
        }
    }
    Ok(None)
}

/// The written orders composed: a pair `(later, earlier)` with `later` after `x` and `x`
/// after `earlier` puts `later` after `earlier`, never a decision after itself
/// (refcore's `m_strata`). L §5.14.2.
fn closure(written: &BTreeSet<(String, String)>) -> BTreeSet<(String, String)> {
    let mut closure = written.clone();
    loop {
        let mut grown = Vec::new();
        for (later, middle) in &closure {
            for (from, earlier) in closure.range((middle.clone(), String::new())..) {
                if from != middle {
                    break;
                }
                let pair = (later.clone(), earlier.clone());
                if later != earlier && !closure.contains(&pair) {
                    grown.push(pair);
                }
            }
        }
        if grown.is_empty() {
            return closure;
        }
        closure.extend(grown);
    }
}

/// Same-key cycles among defs and bands: a read at the reader's own key, or a band's read
/// of an unkeyed def, refused at the line of the def (or band) the cycle comes back to
/// (refcore's `check_graph`, `_cycles`). L §5.11, §8.3; E §3.1 step 6.
fn same_key_cycles(m: &Reality, sections: &[(String, Section)], graph: &Graph) -> Result<(), Stop> {
    let mut same: BTreeMap<Node, BTreeSet<Node>> = BTreeMap::new();
    for (reader, reads) in &graph.edges {
        if !is_def_or_band(reader) {
            continue;
        }
        for (target, rels) in reads {
            let unkeyed_def = reader.kind == NodeKind::Band
                && target.kind == NodeKind::Def
                && m.defs
                    .get(&target.id)
                    .is_some_and(|def| def.binds.is_empty());
            if is_def_or_band(target) && (rels.contains(&Rel::Same) || unkeyed_def) {
                same.entry(reader.clone())
                    .or_insert_with(BTreeSet::new)
                    .insert(target.clone());
            }
        }
    }
    let Some(cycle) = first_cycle(&same) else {
        return Ok(());
    };
    let Some(again) = cycle.last() else {
        return Err(broken("an empty same-key cycle"));
    };
    let ids: Vec<&str> = cycle.iter().map(|node| node.id.as_str()).collect();
    let message = format!(
        "{} depends on itself at the same key: {}",
        again.id,
        ids.join(" -> ")
    );
    for (file, section) in sections {
        if let Some(line) = declares(section, again) {
            return Err(refuse(Load::Cycle, message, file, line));
        }
    }
    Err(Stop::Refused(Refusal::new(
        Code::Load(Load::Cycle),
        message,
    )))
}

/// The line of `section` where it declares the def or the band `node`, if it does.
fn declares(section: &Section, node: &Node) -> Option<u32> {
    if let Section::Def(def) = section
        && node.kind == NodeKind::Def
        && def.id == node.id
    {
        return Some(def.line);
    }
    if let Section::Band(band) = section
        && node.kind == NodeKind::Band
        && band.id == node.id
    {
        return Some(band.line);
    }
    None
}

/// The recurrence reads: a def's read at a shifted key of a def that reads it back is
/// `LOAD-GUARD` unless a condition on the key variable guards it, its offset as written, and
/// `LOAD-CYCLE` when it reads itself both earlier and later on one variable, naming the
/// variable's index, at the first such read (refcore's `check_graph`, its `shift_reads` loop,
/// `dirs` and `locs`). L §5.11, §8.3.
fn recurrences(m: &Reality, graph: &Graph, shifts: &[ShiftRead]) -> Result<(), Stop> {
    // (the first read of a reader's variable, whether it reads earlier, later), in the
    // order first met
    let mut ways: Vec<(&ShiftRead, bool, bool)> = Vec::new();
    for read in shifts {
        if read.target != read.reader && !graph.reaches(&read.target, &read.reader) {
            continue;
        }
        if !read.guarded {
            let var = &read.var;
            let sign = match read.shift {
                Shift::Earlier => "-",
                Shift::Later => "+",
            };
            let message = format!(
                "{}[{var} {sign} {}] is a recurrence read with no condition on {var} or pos({var}) guarding it",
                read.target.id, read.offset
            );
            return Err(refuse(Load::Guard, message, &read.at.0, read.at.1));
        }
        let earlier = read.shift == Shift::Earlier;
        match ways
            .iter_mut()
            .find(|(first, ..)| first.reader == read.reader && first.var == read.var)
        {
            Some(way) => {
                way.1 = way.1 || earlier;
                way.2 = way.2 || !earlier;
            }
            None => ways.push((read, earlier, !earlier)),
        }
    }
    let Some((first, ..)) = ways.iter().find(|(_, earlier, later)| *earlier && *later) else {
        return Ok(());
    };
    let message = format!(
        "{} reads itself both earlier and later on {}",
        first.reader.id,
        var_index(m, &first.reader, &first.var)
    );
    Err(refuse(Load::Cycle, message, &first.at.0, first.at.1))
}

/// The index a def's key variable ranges over, its kind or axis; else, a key list's or a
/// range's variable, or a fill's, the variable (refcore's `var_index`). L §8.3 `LOAD-CYCLE`.
fn var_index(m: &Reality, reader: &Node, var: &str) -> String {
    let binds = match m.defs.get(&reader.id) {
        Some(def) if reader.kind == NodeKind::Def => def.binds.as_slice(),
        Some(_) | None => &[],
    };
    match binds
        .iter()
        .find(|bind| bind.var == var)
        .map(|bind| &bind.domain)
    {
        Some(Domain::Index(id) | Domain::Kind(id) | Domain::Axis(id)) => id.clone(),
        Some(Domain::List(_) | Domain::Range) | None => var.to_owned(),
    }
}

/// The running reads and projections an item reaches through defs and its moves' days,
/// each once, ordered as refcore sorts them (by `repr` of its `(mark, target)` tuple;
/// refcore's `reached`). E §3.1 step 7.
fn reached_marks(graph: &Graph, item: &Node) -> Vec<(Mark, Target)> {
    let mut found: Vec<(String, Mark, Target)> = Vec::new();
    let mut seen = BTreeSet::new();
    let mut stack = vec![item.clone()];
    while let Some(next) = stack.pop() {
        if !seen.insert(next.clone()) {
            continue;
        }
        for (mark, target) in graph.marks.get(&next).into_iter().flatten() {
            let text = format!("('{}', {})", mark.word(), target_repr(target));
            if !found.iter().any(|(old, ..)| *old == text) {
                found.push((text, *mark, target.clone()));
            }
        }
        for target in graph.reads(&next).into_iter().flat_map(BTreeMap::keys) {
            if carries_marks(target) {
                stack.push(target.clone());
            }
        }
    }
    found.sort_by(|a, b| a.0.cmp(&b.0));
    found
        .into_iter()
        .map(|(_, mark, target)| (mark, target))
        .collect()
}

/// The first, in refcore's order, of the `bal(x, d) modelled` reads move `id` reaches, its
/// legs and its day, through the defs, fills and days they read (refcore's
/// `reached_modelled`). L §5.19 (tally 2.1.8 R16, #176).
fn reached_modelled(graph: &Graph, id: &str) -> Option<Target> {
    let mut found: BTreeMap<String, Target> = BTreeMap::new();
    let mut seen = BTreeSet::new();
    let mut stack = vec![
        Node::new(NodeKind::Move, id),
        Node::new(NodeKind::MoveOn, id),
    ];
    while let Some(next) = stack.pop() {
        if !seen.insert(next.clone()) {
            continue;
        }
        for target in graph.modelled.get(&next).into_iter().flatten() {
            found.insert(target_repr(target), target.clone());
        }
        for read in graph.reads(&next).into_iter().flat_map(BTreeMap::keys) {
            if matches!(read.kind, NodeKind::Def | NodeKind::Fill | NodeKind::MoveOn) {
                stack.push(read.clone());
            }
        }
    }
    found.into_values().next()
}

/// A target as Python's `repr` prints refcore's tuple for it, which orders refcore's sort.
fn target_repr(target: &Target) -> String {
    match target {
        Target::Thing(name) => format!("('thing', '{name}')"),
        Target::PlaceSec(id) => format!("('placesec', '{id}')"),
        Target::Move(id) => format!("('move', '{id}')"),
        Target::Kind(id) => format!("('kind', '{id}')"),
        Target::Unknown => "('unknown',)".to_owned(),
    }
}

/// What a target names in a refusal (refcore's `_tname`).
fn target_name(target: &Target) -> &str {
    match target {
        Target::Thing(id) | Target::PlaceSec(id) | Target::Move(id) | Target::Kind(id) => id,
        Target::Unknown => "a place",
    }
}

/// Whether a declared read covers a running read's target: the same, a keyed place and one
/// of its instances, an event kind and its moves or subkinds, or anything load can't see
/// (refcore's `_covers`). L §5.14.1.
fn covers(m: &Reality, declared: &[Target], target: &Target) -> bool {
    *target == Target::Unknown || declared.iter().any(|d| covers_one(m, d, target))
}

/// Whether one declared read covers a running read's target.
fn covers_one(m: &Reality, declared: &Target, target: &Target) -> bool {
    if *declared == Target::Unknown || declared == target {
        return true;
    }
    if let (Target::PlaceSec(section), Target::Thing(thing)) = (declared, target) {
        return section_holds(m, section, thing);
    }
    let Target::Kind(kind) = declared else {
        return false;
    };
    if !m.kinds.contains(kind) {
        return false;
    }
    let sub = m.subtree(kind);
    match target {
        Target::Kind(other) => sub.contains(other),
        Target::Move(id) => m.moves.get(id).is_some_and(|mv| sub.contains(&mv.kind)),
        Target::Thing(_) | Target::PlaceSec(_) | Target::Unknown => false,
    }
}

/// `LOAD-READS`: a plan that reaches a running read or a projection; a decision whose day
/// reads running state, that reaches one of a place it doesn't declare, or that declares a
/// read it never makes; then `bal(x)` with no day outside a decision and the defs it reaches
/// (refcore's `m_check_moves_graph`, its `LOAD-READS` and `balnow_items`). L §5.14.1; E §3.1
/// step 7.
fn running_reads(
    m: &Reality,
    graph: &Graph,
    decided: &BTreeSet<Node>,
    files: &Files,
) -> Result<(), Stop> {
    let mut ids: Vec<&String> = m.moves.entries().map(|(id, _)| id).collect();
    ids.sort();
    for id in ids {
        let Some(mv) = m.moves.get(id) else {
            continue;
        };
        if let Some(message) = move_reads(m, graph, id, mv) {
            return Err(refuse(
                Load::Reads,
                message,
                files.get("move", id)?,
                mv.decl.line,
            ));
        }
    }
    if let Some((item, (file, line))) = graph
        .balnow
        .iter()
        .find(|(item, _)| !decided.contains(*item))
    {
        // at the read's line, as every load refusal (L §8.3; tally 2.1.7 S9)
        let message = format!(
            "{} holds bal(x) with no day: a running read outside a decision and its defs",
            item.id
        );
        return Err(refuse(Load::Reads, message, file, *line));
    }
    ask_running_reads(m, graph)
}

/// The place an item's `bal(x)` with no day reads, the first by name among its marks; the
/// item's own id where no mark names one (refcore's `check3`, its asks' loop). L §5.14.1.
fn balnow_place(graph: &Graph, x: &Node) -> String {
    let mut place: Option<&str> = None;
    for (mark, target) in graph.marks.get(x).into_iter().flatten() {
        if *mark != Mark::BalNow {
            continue;
        }
        let name = target_name(target);
        if place.is_none_or(|p| name < p) {
            place = Some(name);
        }
    }
    place.unwrap_or(x.id.as_str()).to_owned()
}

/// `LOAD-READS` for an ask whose value reaches `bal(x)` with no day through its defs and
/// fills: it reads it outside a decision, which load sees, in the words run gave it; an
/// `explain`, `inputs-of` or `readers-of` reads a walk-bound def at its walk points (refcore's
/// `check3`, its asks' loop; tally 2.1.8 #162, pick P29). L §5.14.1, §8.4 (R5).
fn ask_running_reads(m: &Reality, graph: &Graph) -> Result<(), Stop> {
    for ask in &m.asks {
        if matches!(
            ask.body,
            AskBody::Explain(_) | AskBody::InputsOf(_) | AskBody::ReadersOf(_)
        ) {
            continue;
        }
        let mut seen: BTreeSet<Node> = BTreeSet::new();
        let mut stack = vec![Node::new(NodeKind::Ask, &ask.id)];
        while let Some(x) = stack.pop() {
            if !seen.insert(x.clone()) {
                continue;
            }
            if graph.balnow.contains_key(&x) {
                let place = balnow_place(graph, &x);
                return Err(Stop::Refused(Refusal::new(
                    Code::Load(Load::Reads),
                    format!("bal({place}) with no day outside a decision"),
                )));
            }
            let reads = graph.edges.get(&x).into_iter().flat_map(BTreeMap::keys);
            stack.extend(
                reads
                    .filter(|t| matches!(t.kind, NodeKind::Def | NodeKind::Fill))
                    .cloned(),
            );
        }
    }
    Ok(())
}

/// The `LOAD-READS` message for one move, where it needs one (refcore's
/// `m_check_moves_graph`, its loop body). L §5.14.1.
fn move_reads(m: &Reality, graph: &Graph, id: &str, mv: &MoveInfo) -> Option<String> {
    // the model's account exists after the walk, so no movement reads it (L §5.19; tally
    // 2.1.8 R16, #176)
    if let Some(target) = reached_modelled(graph, id) {
        return Some(format!(
            "{id} reaches bal({}) modelled",
            target_name(&target)
        ));
    }
    let reached = reached_marks(graph, &Node::new(NodeKind::Move, id));
    let without = |target: &Target| {
        let name = target_name(target);
        format!("{id} reaches a running read or projection of {name} without reads {name}")
    };
    // a field read through a row's `fulfils` is a read of the moves its rows name, for the
    // mark and for `reads` alike (tally 2.3.1 rulings 23 (d))
    let linked: Vec<Target> = linked_moves(m, graph, id)
        .into_iter()
        .map(Target::Move)
        .collect();
    let marked = |target: &Target| matches!(target, Target::Move(d) if graph.marked.contains(d));
    if !mv.decision {
        if let Some((_, target)) = reached.first() {
            return Some(without(target));
        }
        return linked.iter().find(|t| marked(t)).map(without);
    }
    if let Some((_, target)) = reached_marks(graph, &Node::new(NodeKind::MoveOn, id)).first() {
        return Some(format!(
            "{id}: its day reads running state ({}); a decision's day reads no running state",
            target_name(target)
        ));
    }
    if let Some((_, target)) = reached
        .iter()
        .find(|(_, target)| !covers(m, &mv.read_targets, target))
    {
        return Some(without(target));
    }
    if let Some(target) = linked
        .iter()
        .find(|t| marked(t) && !covers(m, &mv.read_targets, t))
    {
        return Some(without(target));
    }
    if reached.iter().any(|(_, target)| *target == Target::Unknown) {
        return None;
    }
    for declared in &mv.read_targets {
        let read = reached
            .iter()
            .map(|(_, target)| target)
            .chain(&linked)
            .any(|target| covers_one(m, declared, target));
        if !read {
            let name = target_name(declared);
            return Some(format!("{id} declares reads {name} and never reads it"));
        }
    }
    None
}

/// The moves whose instances move `id` reaches through a field read of a
/// row's `fulfils`: the plan, its day and the defs they read read a field through `.fulfils`
/// of rows of an observed input, by their id or bound, over every version's rows, and one of
/// those rows names an instance of a marked decision. That read is a field read of the
/// instance, whose existence reads a running read (E §3.1 step 7, a decision's existence a
/// mark; L §5.19 Links; tally 2.3.1 rulings 19 D, rulings 22 (6)). The moves those rows
/// name, by id: each is read, for the mark and for `reads` alike (rulings 23 (d)).
fn linked_moves(m: &Reality, graph: &Graph, id: &str) -> BTreeSet<String> {
    let rows = rows_read(graph, id);
    let mut named = BTreeSet::new();
    for (input, which) in &rows {
        let Some(info) = m.inputs.get(input).filter(|info| info.observed) else {
            continue;
        };
        for row in &info.observations {
            let read = which.as_ref().is_none_or(|by_id| by_id.contains(&row.key));
            if let (true, Some(Fulfils::Instance(d, _))) = (read, &row.fulfils) {
                named.insert(d.clone());
            }
        }
    }
    named
}

/// The rows of each observed input plan `id`, its day and the defs they read read, where the
/// item reading them reads a field through `.fulfils`: those an item names by their id,
/// `bank[r2]`, where it reads the input no other way, else every row (`None`) (E §3.1 step
/// 7; tally 2.3.1 rulings 19 D: the mark is row-precise; rulings 22 (6): for that read only).
fn rows_read(graph: &Graph, id: &str) -> BTreeMap<String, Option<BTreeSet<String>>> {
    let readers = fulfils_readers(graph);
    let mut rows: BTreeMap<String, Option<BTreeSet<String>>> = BTreeMap::new();
    let mut seen = BTreeSet::new();
    let mut stack = vec![
        Node::new(NodeKind::Move, id),
        Node::new(NodeKind::MoveOn, id),
    ];
    while let Some(next) = stack.pop() {
        if !seen.insert(next.clone()) {
            continue;
        }
        for (target, rels) in graph.reads(&next).into_iter().flatten() {
            if target.kind != NodeKind::Input {
                if carries_marks(target) {
                    stack.push(target.clone());
                }
                continue;
            }
            if !readers.contains(&next) {
                continue;
            }
            let only_by_id = rels.iter().all(|rel| *rel == Rel::Any);
            let by_id = graph
                .named_rows
                .get(&next)
                .and_then(|by_input| by_input.get(&target.id))
                .filter(|_| only_by_id);
            let held = rows
                .entry(target.id.clone())
                .or_insert_with(|| Some(BTreeSet::new()));
            match (held.as_mut(), by_id) {
                (Some(old), Some(new)) => old.extend(new.iter().cloned()),
                (Some(_), None) => *held = None,
                (None, _) => {}
            }
        }
    }
    rows
}

/// The items that read a field through `.fulfils`: written so, or reading at a key `.fulfils`
/// gives an item keyed by a kind that reads a field of its key, itself or through the items it
/// passes its key to (E §3.1 steps 5 and 7; tally 2.3.1 rulings 22 (6), part 1's review B1).
fn fulfils_readers(graph: &Graph) -> BTreeSet<Node> {
    // by key position: a def over two transfers that reads a field of one only reaches
    // through that one (rulings 23 (d))
    let mut fields = graph.key_fields.clone();
    loop {
        let more: Vec<(Node, usize)> = graph
            .key_passes
            .iter()
            .filter(|(own, to)| !fields.contains(*own) && !to.is_disjoint(&fields))
            .map(|(own, _)| own.clone())
            .collect();
        if more.is_empty() {
            break;
        }
        fields.extend(more);
    }
    let mut readers = graph.fulfils_fields.clone();
    let keyed = graph.fulfils_keyed.iter();
    readers.extend(
        keyed
            .filter(|(_, to)| !to.is_disjoint(&fields))
            .map(|(item, _)| item.clone()),
    );
    readers
}

/// The decisions whose existence, their keys' `where`s and their `when`, reads a running
/// read or a projection by E §3.1 step 7's whole list, itself or through the defs it reads:
/// a balance at any day, `flows` of a place or a decision, a projection, a decision's legs,
/// day or attributes; one with no such read is not marked (tally 2.3.1 rulings 19 D).
fn marked_decisions(m: &Reality, graph: &Graph) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for (id, mv) in m.moves.entries() {
        let Some((marks, reads)) = graph.existence.get(id).filter(|_| mv.decision) else {
            continue;
        };
        let reached = reads
            .iter()
            .filter(|node| carries_marks(node))
            .flat_map(|node| reached_marks(graph, node));
        if marks
            .iter()
            .cloned()
            .chain(reached)
            .any(|(mark, _)| running_mark(mark))
        {
            out.insert(id.clone());
        }
    }
    out
}

/// Whether a mark is one of E §3.1 step 7's running reads: every one but a leg's amount read
/// of a party or batch.
fn running_mark(mark: Mark) -> bool {
    match mark {
        Mark::BalNow | Mark::Bal | Mark::Proj | Mark::Flows | Mark::Legs => true,
        Mark::LegOf => false,
    }
}

/// Whether a node is a def or a band.
fn is_def_or_band(node: &Node) -> bool {
    matches!(node.kind, NodeKind::Def | NodeKind::Band)
}

/// The first cycle a depth-first search meets, from each node in order over its sorted
/// reads, closed by its first node (refcore's `_cycles`).
fn first_cycle(graph: &BTreeMap<Node, BTreeSet<Node>>) -> Option<Vec<Node>> {
    let mut state: BTreeMap<Node, Visit> = BTreeMap::new();
    for start in graph.keys() {
        if state.contains_key(start) {
            continue;
        }
        state.insert(start.clone(), Visit::Open);
        let mut stack = vec![(start.clone(), pending(graph.get(start)))];
        while let Some((node, reads)) = stack.last_mut() {
            let Some(next) = reads.pop() else {
                state.insert(node.clone(), Visit::Done);
                stack.pop();
                continue;
            };
            match state.get(&next) {
                Some(Visit::Open) => return Some(closed_cycle(&stack, next)),
                Some(Visit::Done) => {}
                None => {
                    state.insert(next.clone(), Visit::Open);
                    let next_reads = pending(graph.get(&next));
                    stack.push((next, next_reads));
                }
            }
        }
    }
    None
}

/// A node's reads still to visit, the first last, so `pop` takes them in order.
fn pending(reads: Option<&BTreeSet<Node>>) -> Vec<Node> {
    reads.map_or_else(Vec::new, |reads| reads.iter().rev().cloned().collect())
}

/// The cycle from `again`'s place on the path back to it, `again` written at both ends.
fn closed_cycle(stack: &[(Node, Vec<Node>)], again: Node) -> Vec<Node> {
    let path = stack.iter().map(|(node, _)| node);
    let mut cycle: Vec<Node> = path.skip_while(|node| **node != again).cloned().collect();
    cycle.push(again);
    cycle
}

/// `input x is read by nothing` for an input that isn't built in or observed, `def d is read
/// by nothing`, and `place p is read by nothing` for a `place` section no line names, for
/// each nothing reads (refcore's `check_graph`, its end). L §8.5; E §3.1 step 6.
fn unread(m: &Reality, graph: &Graph) -> Vec<(Warn, String)> {
    // A def an arrival rule or a takes clause reads is read (tally 2.1, refcore's
    // `parts_reads`).
    let read: BTreeSet<&Node> = graph
        .edges
        .values()
        .flat_map(BTreeMap::keys)
        .chain(&graph.parts_reads)
        .collect();
    let mut out = Vec::new();
    for (id, input) in m.inputs.entries() {
        let unread = !read.contains(&Node::new(NodeKind::Input, id));
        if unread && !input.builtin && !input.observed {
            out.push((Warn::Unread, format!("input {id} is read by nothing")));
        }
    }
    for (id, _) in m.defs.entries() {
        if !read.contains(&Node::new(NodeKind::Def, id)) {
            out.push((Warn::Unread, format!("def {id} is read by nothing")));
        }
    }
    let named = named_places(m, &read);
    for (id, _) in m.places.entries() {
        if !named.contains(id) {
            out.push((Warn::Unread, format!("place {id} is read by nothing")));
        }
    }
    out
}

/// The `place` sections some line names (tally 2.1.2): a read, a leg or a binding over its
/// kind (a `Place` node among the graph's targets), a row whose value is one of its things,
/// an end of an observed row's leg, either place of a version's `pad x from y`. A row keyed
/// by the place (`opening`, a reading), an `anchor` and a `covers` line name none (refcore's
/// `check_graph`, `values_naming`). L §8.5; E §3.1 step 6.
fn named_places(m: &Reality, read: &BTreeSet<&Node>) -> BTreeSet<String> {
    let mut owner: BTreeMap<&str, &str> = BTreeMap::new();
    for (id, place) in m.places.entries() {
        for (_, name) in &place.things {
            owner.insert(name.as_str(), id.as_str());
        }
    }
    let mut things: Vec<String> = Vec::new();
    for (_, input) in m.inputs.entries() {
        if let Some(ty) = &input.ty {
            for row in &input.rows {
                row_things(m, &row.value, ty, &mut things);
            }
        }
        for leg in input.observations.iter().flat_map(|o| &o.legs) {
            things.push(leg.from.clone());
            things.push(leg.to.clone());
        }
    }
    for (_, def) in m.defs.entries() {
        for row in &def.givens {
            row_things(m, &row.value, &def.ty, &mut things);
        }
    }
    for (_, version) in m.versions.entries() {
        for (place, role) in &version.gap_roles {
            if let GapRole::Pad(from) = role {
                things.push(place.clone());
                things.push(from.clone());
            }
        }
    }
    let mut named: BTreeSet<String> = read
        .iter()
        .filter(|node| node.kind == NodeKind::Place)
        .map(|node| node.id.clone())
        .collect();
    named.extend(
        things
            .iter()
            .filter_map(|thing| owner.get(thing.as_str()))
            .map(|id| (*id).to_owned()),
    );
    named
}

/// The things a row's written value names where its type takes a thing of a kind: the value
/// itself or a record's fields, each literal read as a read converts it, never refused here
/// (refcore's `values_naming` over `convert_value`). A list row is a `dates` value, its
/// items days, so it names none. L §8.5, §4.2, §3.1.
fn row_things(m: &Reality, value: &Written, ty: &Ty, out: &mut Vec<String>) {
    match value {
        Written::Lit(lit) => out.extend(thing_of(m, lit, ty)),
        Written::Record(fields) => {
            let Ty::Record(types) = ty else {
                return;
            };
            for (name, field_ty) in types {
                let lit = fields.iter().find_map(|f| match f {
                    Field::Named(n, v) if n == name => crate::eval::field_literal(v),
                    Field::Named(..) | Field::Leg(_) => None,
                });
                out.extend(lit.and_then(|lit| thing_of(m, &lit, field_ty)));
            }
        }
        Written::List(_)
        | Written::Hole(_)
        | Written::Never
        | Written::None
        | Written::Str(_)
        | Written::Calendar(_)
        | Written::Window(..)
        | Written::Expr(_)
        | Written::Dist(_) => {}
    }
}

/// The thing a key literal is under `key k` of a kind: an index's key names none (refcore's
/// `key_value`, its index before its kind). L §4.2.
fn thing_of(m: &Reality, lit: &Lit, ty: &Ty) -> Option<String> {
    let Ty::Key(kind) = ty else {
        return None;
    };
    if m.indexes.get(kind).is_some() {
        return None;
    }
    let text = lit.text();
    m.thing_in(&text, kind).then_some(text)
}

/// Whether a mark travels along a read of `target`: through defs and a move's day, never a
/// band, a move or a place (refcore's `reached`).
fn carries_marks(target: &Node) -> bool {
    matches!(target.kind, NodeKind::Def | NodeKind::MoveOn)
}

/// The decisions, and the defs and days they reach (refcore's `from_decisions`). E §3.1
/// step 7.
fn from_decisions(m: &Reality, graph: &Graph) -> BTreeSet<Node> {
    let mut out = BTreeSet::new();
    for (id, mv) in m.moves.entries() {
        if !mv.decision {
            continue;
        }
        let mut stack = vec![Node::new(NodeKind::Move, id)];
        while let Some(next) = stack.pop() {
            if let Some(reads) = graph.reads(&next)
                && !out.contains(&next)
            {
                stack.extend(reads.keys().filter(|t| carries_marks(t)).cloned());
            }
            out.insert(next);
        }
    }
    out
}

/// Whether `item` reaches a running read or a projection through defs and days (refcore's
/// `reached`, non-empty).
pub(super) fn reaches_mark(graph: &Graph, item: &Node) -> bool {
    let mut seen = BTreeSet::new();
    let mut stack = vec![item.clone()];
    while let Some(next) = stack.pop() {
        if graph
            .marks
            .get(&next)
            .is_some_and(|marks| !marks.is_empty())
        {
            return true;
        }
        if let Some(reads) = graph.reads(&next)
            && seen.insert(next)
        {
            stack.extend(reads.keys().filter(|t| carries_marks(t)).cloned());
        }
    }
    false
}

/// The walk-bound defs: each reaches a mark and a decision reaches it. E §3.1 step 7.
fn walk_bound(m: &Reality, graph: &Graph) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for (id, _) in m.defs.entries() {
        let def = Node::new(NodeKind::Def, id);
        if graph.from_decisions.contains(&def) && reaches_mark(graph, &def) {
            out.insert(def.id);
        }
    }
    out
}

/// For each holder of a projection, the moves that depend on it, which its projection
/// leaves out; an ask's leaves out none (refcore's `m_check_moves_graph`, `lo_memo`).
/// L §5.14.1.
fn left_out(graph: &Graph) -> BTreeMap<Node, BTreeSet<String>> {
    let mut readers: BTreeMap<&Node, Vec<&Node>> = BTreeMap::new();
    for (reader, reads) in &graph.edges {
        for target in reads.keys() {
            readers.entry(target).or_insert_with(Vec::new).push(reader);
        }
    }
    let mut out = BTreeMap::new();
    for holder in &graph.holders {
        let start = match holder.kind {
            NodeKind::Ask => {
                out.insert(holder.clone(), BTreeSet::new());
                continue;
            }
            NodeKind::MoveOn => Node::new(NodeKind::Move, &holder.id),
            NodeKind::Input
            | NodeKind::Def
            | NodeKind::Band
            | NodeKind::Move
            | NodeKind::Place
            | NodeKind::Price
            | NodeKind::Balances
            | NodeKind::Parts
            | NodeKind::Axis
            | NodeKind::Fill
            | NodeKind::Srow => holder.clone(),
        };
        out.insert(holder.clone(), dependent_moves(&readers, start));
    }
    out
}

/// The moves that read `start`, directly or through other items.
fn dependent_moves(readers: &BTreeMap<&Node, Vec<&Node>>, start: Node) -> BTreeSet<String> {
    let mut seen = BTreeSet::new();
    let mut moves = BTreeSet::new();
    let mut stack = vec![start];
    while let Some(next) = stack.pop() {
        if !seen.insert(next.clone()) {
            continue;
        }
        if next.kind == NodeKind::Move {
            moves.insert(next.id.clone());
        }
        if let Some(found) = readers.get(&next) {
            stack.extend(found.iter().map(|node| (*node).clone()));
        }
    }
    moves
}

/// Whether decision `a` acts after decision `b`: it reads a place `b` changes, or `b`'s
/// legs, and `b` doesn't depend on it (refcore's `m_strata`). E §3.1 step 8.
fn acts_after(m: &Reality, a: &str, b: &str) -> bool {
    let (Some(reader), Some(changer)) = (m.moves.get(a), m.moves.get(b)) else {
        return false;
    };
    let reads_legs = reader.read_targets.contains(&Target::Move(b.to_owned()));
    let reads_place = reader
        .read_targets
        .iter()
        .any(|read| !matches!(read, Target::Move(_)) && meets(m, read, &changer.changes));
    let depends = m
        .graph
        .reaches(&Node::new(NodeKind::Move, b), &Node::new(NodeKind::Move, a));
    (reads_legs || reads_place) && !depends
}

/// Whether a read meets one of a move's changes: the same place, a keyed place and one of
/// its instances, a kind and a place of it, or a place load can't see (refcore's `_meets`).
/// L §5.14.2.
fn meets(m: &Reality, read: &Target, changes: &[Target]) -> bool {
    changes.iter().any(|change| meets_one(m, read, change))
}

/// Whether a read meets one change.
fn meets_one(m: &Reality, read: &Target, change: &Target) -> bool {
    if change == read || *change == Target::Unknown || *read == Target::Unknown {
        return true;
    }
    if let (Target::PlaceSec(section), Target::Thing(thing))
    | (Target::Thing(thing), Target::PlaceSec(section)) = (change, read)
    {
        return section_holds(m, section, thing);
    }
    if let Target::Kind(kind) = change {
        let sub = m.subtree(kind);
        if let Target::Thing(thing) = read {
            let base = m.things.get(thing).and_then(|t| t.base.as_ref());
            return base.is_some_and(|base| sub.contains(base));
        }
        if let Target::PlaceSec(section) = read {
            return m
                .places
                .get(section)
                .is_some_and(|place| sub.contains(&place.kind));
        }
    }
    false
}

/// Whether `thing` is an instance of the keyed place `section`.
fn section_holds(m: &Reality, section: &str, thing: &str) -> bool {
    m.things
        .get(thing)
        .and_then(|t| t.place.as_ref())
        .is_some_and(|keys| keys.place == section)
}

/// The cycles of the decision graph, each recorded where the walk orders it (a day load
/// can't see), or the first on days load knows, which no written order breaks (refcore's
/// `m_strata`, its `visit`). L §5.14.2.
fn order_cycles(
    graph: &Graph,
    after: &BTreeMap<String, BTreeSet<String>>,
    decisions: &[String],
) -> Result<Vec<BTreeSet<String>>, Vec<String>> {
    let mut state: BTreeMap<String, Visit> = BTreeMap::new();
    let mut groups = Vec::new();
    for start in decisions {
        if state.contains_key(start) {
            continue;
        }
        state.insert(start.clone(), Visit::Open);
        let mut stack = vec![(start.clone(), pending_ids(after.get(start)))];
        while let Some((node, reads)) = stack.last_mut() {
            let Some(next) = reads.pop() else {
                state.insert(node.clone(), Visit::Done);
                stack.pop();
                continue;
            };
            match state.get(&next) {
                Some(Visit::Open) => groups.push(open_cycle(graph, &stack, &next)?),
                Some(Visit::Done) => {}
                None => {
                    state.insert(next.clone(), Visit::Open);
                    let next_reads = pending_ids(after.get(&next));
                    stack.push((next, next_reads));
                }
            }
        }
    }
    Ok(groups)
}

/// A decision's decisions still to visit, the first last.
fn pending_ids(after: Option<&BTreeSet<String>>) -> Vec<String> {
    after.map_or_else(Vec::new, |set| set.iter().rev().cloned().collect())
}

/// The cycle from `again` on the path: a group the walk orders, or, where every member's
/// day reads nothing (load knows the days), the cycle refused.
fn open_cycle(
    graph: &Graph,
    stack: &[(String, Vec<String>)],
    again: &str,
) -> Result<BTreeSet<String>, Vec<String>> {
    let path = stack.iter().map(|(id, _)| id);
    let cycle: Vec<String> = path.skip_while(|id| *id != again).cloned().collect();
    let known = cycle.iter().all(|id| {
        graph
            .reads(&Node::new(NodeKind::MoveOn, id))
            .is_none_or(BTreeMap::is_empty)
    });
    if known {
        return Err(cycle);
    }
    Ok(cycle.into_iter().collect())
}

/// The cycles that share a decision, merged into one component (refcore's `merged`).
fn merge(groups: Vec<BTreeSet<String>>) -> Vec<BTreeSet<String>> {
    let mut merged: Vec<BTreeSet<String>> = Vec::new();
    for group in groups {
        let mut joined = group;
        let (meeting, apart): (Vec<_>, Vec<_>) = merged
            .into_iter()
            .partition(|held| !held.is_disjoint(&joined));
        for held in meeting {
            joined.extend(held);
        }
        merged = apart;
        merged.push(joined);
    }
    merged
}

/// A component as one stratum: its members act after what any of them acts after, outside
/// it (refcore's `m_strata`). E §3.1 step 8.
fn join(group: &BTreeSet<String>, after: &mut BTreeMap<String, BTreeSet<String>>) {
    let mut outside = BTreeSet::new();
    for member in group {
        if let Some(set) = after.get(member) {
            outside.extend(set.iter().filter(|id| !group.contains(*id)).cloned());
        }
    }
    for member in group {
        after.insert(member.clone(), outside.clone());
    }
}

/// Each decision's layer: one more than the highest it acts after, 1 for none; a decision
/// met again on the path counts 1 (refcore's `lev`), in the order of the moves.
fn levels(
    m: &Reality,
    after: &BTreeMap<String, BTreeSet<String>>,
) -> Result<BTreeMap<String, u32>, Stop> {
    let mut level: BTreeMap<String, u32> = BTreeMap::new();
    for (id, mv) in m.moves.entries() {
        if mv.decision && !level.contains_key(id) {
            level_of(id, after, &mut level)?;
        }
    }
    Ok(level)
}

/// `start`'s layer, with those of the decisions under it, into `level`.
fn level_of(
    start: &str,
    after: &BTreeMap<String, BTreeSet<String>>,
    level: &mut BTreeMap<String, u32>,
) -> Result<(), Stop> {
    let mut path: BTreeSet<String> = BTreeSet::from([start.to_owned()]);
    let mut stack = vec![(start.to_owned(), pending_ids(after.get(start)), 0_u32)];
    while let Some((node, below, highest)) = stack.last_mut() {
        let Some(next) = below.pop() else {
            let own = highest
                .checked_add(1)
                .ok_or_else(|| broken("a stratum past the count"))?;
            level.insert(node.clone(), own);
            path.remove(node.as_str());
            stack.pop();
            if let Some((_, _, parent)) = stack.last_mut() {
                *parent = (*parent).max(own);
            }
            continue;
        };
        if let Some(known) = level.get(&next) {
            *highest = (*highest).max(*known);
        } else if path.contains(&next) {
            *highest = (*highest).max(1);
        } else {
            path.insert(next.clone());
            let next_below = pending_ids(after.get(&next));
            stack.push((next, next_below, 0));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{first_cycle, merge, written_cycle};
    use crate::model::{Node, NodeKind};
    use std::collections::{BTreeMap, BTreeSet};

    fn def(id: &str) -> Node {
        Node::new(NodeKind::Def, id)
    }

    fn ids(words: &[&str]) -> BTreeSet<String> {
        words.iter().map(|w| (*w).to_owned()).collect()
    }

    #[test]
    fn the_first_cycle_is_closed_by_the_node_met_again() {
        let mut graph: BTreeMap<Node, BTreeSet<Node>> = BTreeMap::new();
        graph.insert(def("a"), BTreeSet::from([def("b")]));
        graph.insert(def("b"), BTreeSet::from([def("c")]));
        graph.insert(def("c"), BTreeSet::from([def("b")]));
        let cycle: Vec<String> = first_cycle(&graph)
            .expect("b and c read each other")
            .iter()
            .map(|n| n.id.clone())
            .collect();
        assert_eq!(cycle, ["b", "c", "b"], "a is on the path, not in the cycle");
        graph.remove(&def("c"));
        assert!(first_cycle(&graph).is_none(), "no cycle left");
    }

    /// Written orders as (later, earlier) pairs.
    fn orders(pairs: &[(&str, &str)]) -> BTreeSet<(String, String)> {
        pairs
            .iter()
            .map(|(later, earlier)| ((*later).to_owned(), (*earlier).to_owned()))
            .collect()
    }

    #[test]
    fn written_orders_that_compose_into_a_cycle_are_found() {
        // L §5.14.2 (tally 2.3.1 S11): save before spend, spend before top, top before save
        let three = orders(&[("spend", "save"), ("top", "spend"), ("save", "top")]);
        assert_eq!(
            written_cycle(&three),
            Ok(Some(vec![
                "save".to_owned(),
                "spend".to_owned(),
                "top".to_owned(),
                "save".to_owned()
            ])),
            "from the first earlier move by name, along `before`"
        );
        let chain = orders(&[("spend", "save"), ("top", "spend"), ("top", "save")]);
        assert_eq!(
            written_cycle(&chain),
            Ok(None),
            "composed orders with no cycle"
        );
        let both = orders(&[("a", "b"), ("b", "a"), ("c", "a")]);
        assert_eq!(
            written_cycle(&both),
            Ok(Some(vec!["a".to_owned(), "b".to_owned(), "a".to_owned()])),
            "an order written both ways"
        );
    }

    #[test]
    fn cycles_sharing_a_decision_merge_in_place() {
        let merged = merge(vec![ids(&["a", "b"]), ids(&["x", "y"]), ids(&["b", "c"])]);
        assert_eq!(
            merged,
            [ids(&["x", "y"]), ids(&["a", "b", "c"])],
            "the joined group goes last, the others keep their order"
        );
    }
}
