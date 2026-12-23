//! The item graph: who reads what, the running reads, the projections, and the order of decisions within a day.
//! Spec: E §3.1 steps 5–8 (the item graph, its checks, the classes of moves, the strata);
//! L §5.14.1 (plans and decisions, running reads, the written projection), §5.14.2 (order
//! within a day).
//! Twin: engine/tools/refcore/check.py (`Checker.edges`, `marks`, `balnow_items`, `projs`);
//! check3.py (`m_check_moves_graph`, `m_strata`, `_meets`).
//! Invariants: a node orders by its kind's word, then its id, as refcore's tuples sort, never
//! by a derived order (R-47); an edge's relations and an item's marks hold each value once;
//! what a projection leaves out depends only on the item that holds it.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

use super::ty::Ty;

/// What a node of the graph is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeKind {
    /// An input.
    Input,
    /// A def.
    Def,
    /// A band.
    Band,
    /// A move: its legs, amounts, `when` and attributes.
    Move,
    /// A move's day: its `on` and `at`.
    MoveOn,
    /// A place section.
    Place,
    /// An ask.
    Ask,
    /// A price clause, read where a place is valued.
    Price,
    /// The timeline's balances, which every move books into.
    Balances,
    /// A kind's parts clauses, read where the walk books an arrival or a take: their reads
    /// are kept apart from the graph's edges (refcore's `('parts', k)` pseudo-item).
    Parts,
    /// An axis, read by its id (L §5.5).
    Axis,
    /// A fill: its sides and its order (L §5.12).
    Fill,
    /// A scenario's expression row, by its stable id: what it reads are its own reads, and
    /// its input or def reads it (L §6.4; refcore's `('srow', …)` item).
    Srow,
}

impl NodeKind {
    /// The kind's word, which orders nodes (refcore's tuple heads).
    #[must_use]
    pub fn word(self) -> &'static str {
        match self {
            NodeKind::Input => "input",
            NodeKind::Def => "def",
            NodeKind::Band => "band",
            NodeKind::Move => "move",
            NodeKind::MoveOn => "moveon",
            NodeKind::Place => "place",
            NodeKind::Ask => "ask",
            NodeKind::Price => "price",
            NodeKind::Balances => "balances",
            NodeKind::Parts => "parts",
            NodeKind::Axis => "axis",
            NodeKind::Fill => "fill",
            NodeKind::Srow => "srow",
        }
    }
}

/// A node of the item graph: a kind and an id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    /// What it is.
    pub kind: NodeKind,
    /// Its id (empty for the balances).
    pub id: String,
}

impl Node {
    /// The node of `kind` named `id`.
    #[must_use]
    pub fn new(kind: NodeKind, id: &str) -> Node {
        Node {
            kind,
            id: id.to_owned(),
        }
    }

    /// The timeline's balances.
    #[must_use]
    pub fn balances() -> Node {
        Node::new(NodeKind::Balances, "")
    }

    /// The node as the builder's tests print it: its kind's word and its id.
    #[must_use]
    pub fn text(&self) -> String {
        format!("{} {}", self.kind.word(), self.id)
    }
}

impl Ord for Node {
    /// By the kind's word, then the id, both by code point: refcore's `sorted` on its
    /// `(kind, id)` tuples, which orders its cycle messages.
    fn cmp(&self, other: &Node) -> Ordering {
        (self.kind.word(), self.id.as_str()).cmp(&(other.kind.word(), other.id.as_str()))
    }
}

impl PartialOrd for Node {
    fn partial_cmp(&self, other: &Node) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Which way a shifted key reads: `k - n` or `k + n`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shift {
    /// `k - n`, an earlier key.
    Earlier,
    /// `k + n`, a later key.
    Later,
}

/// How a read's keys relate to its reader's (E §3.1 step 5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rel {
    /// At the reader's own keys.
    Same,
    /// At a key variable of the reader shifted by a number.
    Shifted(String, Shift),
    /// At a computed key.
    Computed,
    /// From a reader with no keys of its own to relate (a move, a band, an ask).
    Any,
    /// A binding over a kind or an observed input's rows.
    Bind,
    /// An observed input named by a binding.
    Named,
    /// `flows` of a move.
    Flows,
    /// A balance read.
    Bal,
    /// A price, or a read through `last` or `since`, at a day the reader states.
    Explicit,
    /// A calendar read at each day asked about.
    Calendar,
    /// `observed(m[k])`, over the observed inputs.
    Observed,
    /// A pin's target, set by an ask or an `as if` (L §5.11, §5.18).
    Pin,
    /// A read inside `as if {law D}`, at that law date (L §5.11).
    LawPin,
}

impl Rel {
    /// The relation's word, as refcore writes it.
    #[must_use]
    pub fn text(&self) -> String {
        match self {
            Rel::Same => "same".to_owned(),
            Rel::Shifted(var, Shift::Earlier) => format!("shift:{var}:-"),
            Rel::Shifted(var, Shift::Later) => format!("shift:{var}:+"),
            Rel::Computed => "computed".to_owned(),
            Rel::Any => "any".to_owned(),
            Rel::Bind => "bind".to_owned(),
            Rel::Named => "named".to_owned(),
            Rel::Flows => "flows".to_owned(),
            Rel::Bal => "bal".to_owned(),
            Rel::Explicit => "explicit".to_owned(),
            Rel::Calendar => "calendar".to_owned(),
            Rel::Observed => "observed".to_owned(),
            Rel::Pin => "pin".to_owned(),
            Rel::LawPin => "lawpin".to_owned(),
        }
    }
}

/// How an item reads a random fact or another item, for the random cone (refcore's
/// `rand_edges` roles). L §5.16.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadRole {
    /// A sample of a random fact, on the path.
    Sample,
    /// A random fact's distribution, the same on every path.
    Dist,
    /// A read inside a query over random values, taken over the paths.
    Query,
    /// A plain read of an input or a def.
    Value,
}

/// A running read or a projection, the mark E §3.1 step 7 propagates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    /// `bal(x)`, with no day.
    BalNow,
    /// `bal(x, d)`, or `value(x, d)`.
    Bal,
    /// `bal(x, d) from t`.
    Proj,
    /// `flows` of a place or a decision.
    Flows,
    /// A decision's legs, day or attributes, or a binding over its movements or over `pads`.
    Legs,
    /// A leg's amount read of a party or batch.
    LegOf,
}

impl Mark {
    /// The mark's word, as refcore writes it.
    #[must_use]
    pub fn word(self) -> &'static str {
        match self {
            Mark::BalNow => "balnow",
            Mark::Bal => "bal",
            Mark::Proj => "proj",
            Mark::Flows => "flows",
            Mark::Legs => "legs",
            Mark::LegOf => "legof",
        }
    }
}

/// What a running read, a declared read or a leg names: a place, all of a keyed place, a
/// move, a kind, or a place load can't see.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// One place, by its thing's name.
    Thing(String),
    /// Every instance of a keyed place.
    PlaceSec(String),
    /// A move's movements.
    Move(String),
    /// The things or movements of a kind.
    Kind(String),
    /// A place given by an expression load doesn't see.
    Unknown,
}

impl Target {
    /// The target as refcore writes it.
    #[must_use]
    pub fn text(&self) -> String {
        match self {
            Target::Thing(name) => format!("thing {name}"),
            Target::PlaceSec(id) => format!("placesec {id}"),
            Target::Move(id) => format!("move {id}"),
            Target::Kind(id) => format!("kind {id}"),
            Target::Unknown => "unknown".to_owned(),
        }
    }
}

/// What one part of a move reads, its existence or an attribute: its own running reads and
/// projections, and the items it reads (E §3.1 step 7; tally 2.3.1 rulings 19 D).
pub type PartReads = (Vec<(Mark, Target)>, BTreeSet<Node>);

/// The item graph and what load decides from it (refcore's `Checker` graph and the
/// reality's `from_decisions`, `walk_bound`, `after`, `order_groups`, `written_order`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Graph {
    /// Each reader's reads, with their relations.
    pub edges: BTreeMap<Node, BTreeMap<Node, Vec<Rel>>>,
    /// Each item's own running reads and projections, with what they read.
    pub marks: BTreeMap<Node, Vec<(Mark, Target)>>,
    /// The items that hold `bal(x)` with no day, each with the file and line of its first.
    pub balnow: BTreeMap<Node, (String, u32)>,
    /// Each item's own `bal(x, d) modelled` reads, by what they read: the model's account
    /// exists after the walk, so no movement may reach one (L §5.19; tally 2.1.8 R16, #176).
    pub modelled: BTreeMap<Node, Vec<Target>>,
    /// The items that hold a written projection.
    pub holders: BTreeSet<Node>,
    /// Each holder's left-out moves: those that depend on it (L §5.14.1).
    pub left_out: BTreeMap<Node, BTreeSet<String>>,
    /// The decisions and the defs and days they reach.
    pub from_decisions: BTreeSet<Node>,
    /// The walk-bound defs: they reach a mark and a decision reaches them (E §3.1 step 7).
    pub walk_bound: BTreeSet<String>,
    /// Each decision's decisions to act after (E §3.1 step 8).
    pub after: BTreeMap<String, BTreeSet<String>>,
    /// The cycles of decisions no written order breaks, each one stratum, ordered at run.
    pub order_groups: Vec<BTreeSet<String>>,
    /// The orders `before` and `after` write: `(a, b)` is a after b.
    pub written_order: BTreeSet<(String, String)>,
    /// What the parts clauses read: each arrival rule, and what an `owned` clause's `ties by`,
    /// a `takes` order and its `ties by` and a `step` read. They are read (`WARN-UNREAD`), but
    /// no edge of the graph (refcore's `parts_reads`). L §3.6, §8.5.
    pub parts_reads: BTreeSet<Node>,
    /// The kinds that keep parts, in id order, once their clauses are checked (refcore's
    /// `parts_kinds`). L §3.6, §5.7.
    pub parts_kinds: Vec<String>,
    /// The axes each item reads directly: by its id, in a key position or as a mode
    /// (refcore's `axes_of`). L §5.5.
    pub axes_of: BTreeMap<Node, BTreeSet<String>>,
    /// The axes each ask reaches that its pins don't fix: each one forks its answer
    /// (refcore's `a._axes`). L §5.5.
    pub ask_axes: BTreeMap<String, BTreeSet<String>>,
    /// Each ask's file, for a refusal at its line met when the run plans its worlds (a diff
    /// across two stacks, `LOAD-FORKS`). L §5.5, §6.4.
    pub ask_files: BTreeMap<String, String>,
    /// Each item's reads of inputs and defs by role: a sample, a distribution, a read in a
    /// query, a plain value, each role once (refcore's `rand_edges`). L §5.16.
    pub rand_edges: BTreeMap<Node, BTreeMap<Node, Vec<ReadRole>>>,
    /// The items holding a binding over each event kind, by the kind bound: `readers-of` an
    /// event kind's first layer (E §10, ruling P63, #132).
    pub bound_kinds: BTreeMap<String, BTreeSet<Node>>,
    /// What each move's existence reads, its keys' `where`s and its `when`: its own running
    /// reads and projections, and the items it reads (L §5.14 An instance's existence is a
    /// cell; E §3.1 step 7; tally 2.3.1 rulings 19 D).
    pub existence: BTreeMap<String, PartReads>,
    /// The type of each key of a move, by the move, in its binds' order (L §2.5 Keys).
    pub key_types: BTreeMap<String, Vec<Ty>>,
    /// What each attribute of a move reads, by the move and the attribute (L §8 What a result
    /// reads: one that reads a refused leg is refused).
    pub attr_reads: BTreeMap<(String, String), PartReads>,
    /// The attributes of each plan move that reach a leg, by the move, once the graph is
    /// whole. L §8 What a result reads.
    pub leg_attrs: BTreeMap<String, BTreeSet<String>>,
    /// The rows of an observed input each item reads by their id, `bank[r2]`, by the input
    /// (L §5.19; tally 2.3.1 rulings 19 D: step 7's mark is row-precise).
    pub named_rows: BTreeMap<Node, BTreeMap<String, BTreeSet<String>>>,
    /// The decisions whose existence reads a running read or a projection: a field read of
    /// one of their instances through a row's `fulfils` reaches it (E §3.1 step 7; tally
    /// 2.3.1 rulings 19 D, rulings 22 (6)).
    pub marked: BTreeSet<String>,
    /// The items that read a field through `.fulfils`, `o.fulfils.day`: a field read of the
    /// instance the row names (L §5.19 Links; tally 2.3.1 rulings 22 (6)).
    pub fulfils_fields: BTreeSet<Node>,
    /// The items keyed by a kind that each item reads at a key `.fulfils` gives, with that
    /// key's position, `amt_of[o.fulfils]` (E §3.1 step 5; tally 2.3.1 part 1's review B1,
    /// rulings 23 (d)).
    pub fulfils_keyed: BTreeMap<Node, BTreeSet<(Node, usize)>>,
    /// The items keyed by a kind and the positions of the keys they read a field of,
    /// `t.cash.amount` (E §3.1 step 5: what such an item reads of its key reaches through
    /// whoever names the key).
    pub key_fields: BTreeSet<(Node, usize)>,
    /// By an item and one of its own key positions, the items keyed by a kind it reads at
    /// that key variable, with the position, `amt[t]` (E §3.1 step 5).
    pub key_passes: BTreeMap<(Node, usize), BTreeSet<(Node, usize)>>,
}

impl Graph {
    /// Records that `reader` reads `target` in `role` (refcore's `rand_edges`). L §5.16.
    pub fn rand_edge(&mut self, reader: &Node, target: &Node, role: ReadRole) {
        let roles = self
            .rand_edges
            .entry(reader.clone())
            .or_insert_with(BTreeMap::new)
            .entry(target.clone())
            .or_insert_with(Vec::new);
        if !roles.contains(&role) {
            roles.push(role);
        }
    }

    /// Adds the edge `reader` → `target` with `rel` (refcore's `Checker.edge`).
    pub fn edge(&mut self, reader: &Node, target: Node, rel: Rel) {
        let reads = self
            .edges
            .entry(reader.clone())
            .or_insert_with(BTreeMap::new);
        let rels = reads.entry(target).or_insert_with(Vec::new);
        if !rels.contains(&rel) {
            rels.push(rel);
        }
    }

    /// Marks `item` with a running read or a projection of `target` (refcore's `mark`).
    pub fn mark(&mut self, item: &Node, mark: Mark, target: Target) {
        let marks = self.marks.entry(item.clone()).or_insert_with(Vec::new);
        let pair = (mark, target);
        if !marks.contains(&pair) {
            marks.push(pair);
        }
    }

    /// What `reader` reads, with the relations.
    #[must_use]
    pub fn reads(&self, reader: &Node) -> Option<&BTreeMap<Node, Vec<Rel>>> {
        self.edges.get(reader)
    }

    /// Whether `from` reaches `to` along the edges (refcore's `reaches`).
    #[must_use]
    pub fn reaches(&self, from: &Node, to: &Node) -> bool {
        let mut seen = BTreeSet::new();
        let mut stack = vec![from.clone()];
        while let Some(next) = stack.pop() {
            if next == *to {
                return true;
            }
            if let Some(reads) = self.edges.get(&next)
                && seen.insert(next)
            {
                stack.extend(reads.keys().cloned());
            }
        }
        false
    }

    /// The unordered cycle decision `mv` is in, if any. E §3.1 step 8.
    #[must_use]
    pub fn order_group(&self, mv: &str) -> Option<&BTreeSet<String>> {
        self.order_groups.iter().find(|group| group.contains(mv))
    }

    /// The moves a projection held by `holder` leaves out, if it holds one.
    #[must_use]
    pub fn left_out_of(&self, holder: &Node) -> Option<&BTreeSet<String>> {
        self.left_out.get(holder)
    }
}

#[cfg(test)]
mod tests {
    use super::{Graph, Mark, Node, NodeKind, Rel, Shift, Target};

    #[test]
    fn nodes_order_by_their_kind_word_then_id() {
        let mut nodes = [
            Node::new(NodeKind::Def, "b"),
            Node::new(NodeKind::Band, "z"),
            Node::new(NodeKind::Def, "a"),
            Node::new(NodeKind::MoveOn, "a"),
            Node::new(NodeKind::Move, "a"),
        ];
        nodes.sort();
        let texts: Vec<String> = nodes.iter().map(Node::text).collect();
        assert_eq!(
            texts,
            ["band z", "def a", "def b", "move a", "moveon a"],
            "refcore's tuple order"
        );
    }

    #[test]
    fn an_edge_keeps_each_relation_once() {
        let mut graph = Graph::default();
        let reader = Node::new(NodeKind::Def, "d");
        graph.edge(&reader, Node::new(NodeKind::Input, "x"), Rel::Same);
        graph.edge(&reader, Node::new(NodeKind::Input, "x"), Rel::Same);
        graph.edge(
            &reader,
            Node::new(NodeKind::Input, "x"),
            Rel::Shifted("k".to_owned(), Shift::Earlier),
        );
        let input = Node::new(NodeKind::Input, "x");
        let rels = graph.reads(&reader).and_then(|reads| reads.get(&input));
        let texts: Option<Vec<String>> = rels.map(|rels| rels.iter().map(Rel::text).collect());
        assert_eq!(
            texts,
            Some(vec!["same".to_owned(), "shift:k:-".to_owned()]),
            "one of each"
        );
        graph.mark(&reader, Mark::Bal, Target::Thing("konto".to_owned()));
        graph.mark(&reader, Mark::Bal, Target::Thing("konto".to_owned()));
        assert_eq!(graph.marks.get(&reader).map(Vec::len), Some(1), "one mark");
    }

    #[test]
    fn reaches_follows_every_edge() {
        let mut graph = Graph::default();
        let a = Node::new(NodeKind::Move, "a");
        let b = Node::new(NodeKind::Def, "b");
        let c = Node::new(NodeKind::Input, "c");
        graph.edge(&a, b.clone(), Rel::Any);
        graph.edge(&b, c.clone(), Rel::Same);
        assert!(graph.reaches(&a, &c), "a reads b, b reads c");
        assert!(!graph.reaches(&c, &a), "c reads nothing");
    }
}
