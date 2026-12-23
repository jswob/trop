//! The evaluator's state: a read's context, the variables in scope, the register entries a cell collects, and the engine that holds the memo.
//! Spec: E §3.2 (every value is a cell: an item, its keys and a context; the memo maps cells to
//! results, a value or a refusal, with the register entries the cell met and its read set);
//! L §4.3 (the law date), §4.5 (the cut), §5.18 (the ask line's `with uncertain`, in its own
//! reads' context only), §8.2 (the register); §7.6 items 1 and 4 (a day past the calendar and
//! the end of time read as a day, `past_days` and `a_day`; a unit's power past 64); §4.4 (a
//! read's world, `Ctx::world`: two reads of one item at the same keys in it are one value);
//! L §6.4 (the scenario world a read is in: the layers of the stack it sees).
//! Twin: engine/tools/refcore/evaluate.py (`Ctx`, `Coll`, `Engine` and its collector stack,
//! `past_days`).
//! Invariants: a cell is computed once per context and its result, refusal included, is kept;
//! a cell read while it is being computed is `RUN-CYCLE`; recursion through def cells is
//! counted, and past its limit the cell demanded waits on the work stack (R-16).

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use crate::Days;
use crate::base::{Code, Refusal, Run, Warn};
use crate::book::{Adjustment, Coverage, Linked, Measured, Obs};
use crate::model::{Domain, Node, NodeKind, Reality, Row, Thing, Ty, UnitError, Value, World};
use crate::num::NumError;
use crate::syntax::{Ask, AskBody, Expr, Stop};
use crate::time::Day;
use crate::walk::{At, Inst, ProjKey, Walk, WalkAt};

use super::register::{Collected, Entries, Entry, EntryId, RowSeen};

use super::arith::stated;
use super::bindings::{names_walked, reads_var};
use super::context::{Layer, Layers};
use super::ids::{Ids, KeyId, Keys};
use super::memo::{CellId, Cells, Frame, Memo, Open, Reads};
use super::timelines::{InProgress, TimelineKey, Timelines};

/// The deepest chain of def cells computed by plain calls; past it the cell demanded waits on
/// the work stack (R-16, BUILDER §4). U-15, measured at S: a debug build uses about 19 KB of
/// stack per def cell, so 32 cells take about 0.6 MB of the 2 MiB thread T's runner gives a
/// run, leaving the rest for expressions between cells and the walk's frames.
pub(super) const DEPTH_LIMIT: u32 = 32;

/// Whose refusals a read of a leg meets (L §8 What a result reads; E §3.2). It is part of the
/// name of a cell that reaches a leg, so a movement's cells are never the asks': a walk run
/// while an ask's cell is open meets none of the asks' (E §3.3 step 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Legs {
    /// The finished walk's: an ask's read.
    Finished,
    /// None: a movement's read as planned, nothing it reaches refused by then.
    Planned,
    /// Those of a walk so far: the read of a movement as it is booked there.
    Booked {
        /// The walk, by its place in its timeline's list.
        walk: usize,
        /// Its timeline: inside a scope that changes it, no walk books the movement, which is
        /// as planned there.
        timeline: TimelineKey,
        /// In a cell's name, which of the legs the cell reaches the walk has refused, by the
        /// set's number (`Engine::refused_no`); none in a read's own context.
        refused: Option<u32>,
        /// The point its refusals are read before; none for all it has made so far. An
        /// adjustment is read as of the booking it adjusts (L §8 What a result reads).
        before: Option<At>,
    },
}

impl Legs {
    /// What tells it from another in a cell's name: whether it is an ask's, or the walk and
    /// which legs it refused. The timeline is told by the context's layer and world, whose pins
    /// a cell that reaches a leg keeps ([`crate::walk::walk_reads`]). E §3.2.
    pub(super) fn named(self) -> LegsName {
        match self {
            Legs::Finished => (true, None),
            Legs::Planned => (false, None),
            Legs::Booked { walk, refused, .. } => (false, Some((walk, refused))),
        }
    }
}

/// Whose refusals a cell's legs meet, in its name: whether an ask's; a walk's, by its place in
/// its timeline's list, and which legs it refused, by their set's number. E §3.2.
pub(super) type LegsName = (bool, Option<(usize, Option<u32>)>);

/// A read's context (refcore's `Ctx`, the parts S builds).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ctx {
    /// The law date d; none for a read with no law date (L §4.3).
    pub law: Option<Day>,
    /// The cut K: what the read sees (L §4.5).
    pub cut: Day,
    /// The walk point of a running read, inside a decision (L §5.14.1); none at the cut.
    pub at: Option<WalkAt>,
    /// The ask line's `with uncertain`, which every projection and binding the line's own
    /// reads reach takes (L §5.18). A timeline's and a decision's contexts are made anew
    /// without it, so no decision sees it (L §5.14: "the clause is the read's").
    pub unc: bool,
    /// The ask line's `partial`: a hole carries its known part and the holes it is linear in
    /// (L §5.18). A timeline's and a decision's contexts are made anew without it.
    pub partial: bool,
    /// The pins and wording pins in force, as one interned layer (E §3.2; `context.rs`). A
    /// timeline's and a decision's contexts take the timeline's: the pins the walk reaches.
    pub layer: Layer,
    /// The world read in: the reality's whole stack of scenarios, or the layers under one of
    /// them (L §6.4; refcore's `Ctx.world`). A timeline's contexts take the timeline's.
    pub world: World,
    /// Whose refusals its reads of a leg meet, but in a decision, which reads the walk it runs
    /// in at its point (`at`). A timeline's contexts read as planned.
    pub legs: Legs,
}

/// A walk-bound def's cells by the walk that read them and the def at its keys as a figure
/// (`avail[2026-03]`), each by the decision's point that read it, a cycle's act for one judged
/// to be ordered: the point it was read at, and its value or refusal (refcore's `walk_cells`).
/// E §10, §3.2.
pub(crate) type WalkCells = BTreeMap<(usize, String), BTreeMap<At, (At, Result<Value, Refusal>)>>;

/// Fence F7's narrow reads in one timeline (P8-L10; `walk/narrow.rs`). E §4.1.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct NarrowReads {
    /// Each plan move's binding tuples at a past booking cut, with the instances and days read
    /// of them, by (move, cut), kept like the lists.
    pub(crate) tuples: BTreeMap<(String, Day), crate::walk::Narrowed>,
    /// At which cuts each move's cone lets a narrow read take it: none where it reaches the
    /// move's own plan, else those before the first link to another move in it is known.
    pub(crate) reach: BTreeMap<String, crate::walk::Narrows>,
}

impl Ctx {
    /// The context of law date `law` and cut `cut`, at no walk point, without `with
    /// uncertain`, unpinned, in the reality's whole world (L §5.14).
    #[must_use]
    pub fn new(law: Option<Day>, cut: Day) -> Ctx {
        Ctx {
            law,
            cut,
            at: None,
            unc: false,
            partial: false,
            layer: Layer::BASE,
            world: World::Whole,
            legs: Legs::Finished,
        }
    }

    /// The context at law date `law` and cut `cut`, all else as it is: what a movement's body
    /// reads in, at its booking cut (E §5 step 1).
    #[must_use]
    pub(crate) fn booked_at(self, law: Option<Day>, cut: Day) -> Ctx {
        Ctx { law, cut, ..self }
    }

    /// The context of a `partial` ask line (L §5.18 Partial answers).
    #[must_use]
    pub fn partial(self) -> Ctx {
        Ctx {
            partial: true,
            ..self
        }
    }

    /// The context in world `world` (L §6.4).
    #[must_use]
    pub fn in_world(self, world: World) -> Ctx {
        Ctx { world, ..self }
    }

    /// The context under the ask line's `with uncertain` (L §5.18).
    #[must_use]
    pub fn with_uncertain(self) -> Ctx {
        Ctx { unc: true, ..self }
    }

    /// The context with law date `law`.
    #[must_use]
    pub fn at_law(self, law: Option<Day>) -> Ctx {
        Ctx { law, ..self }
    }

    /// The context as a read's text in the counted build's distinct reads (P §1.1): a running
    /// read's cells are kept per walk point (E §3.2).
    #[cfg(feature = "counters")]
    pub(super) fn key(self) -> String {
        self.world()
    }

    /// The world a read is made in, as text: its law date, cut, walk point, `with
    /// uncertain`, pins and scenario world; two reads of one item at the same keys in one
    /// world are one value (L §4.4, §6.4).
    pub(super) fn world(self) -> String {
        let law = self.law.map_or_else(|| "-".to_owned(), Day::text);
        let unc = if self.unc { "|uncertain" } else { "" };
        let pins = if self.layer.is_base() {
            String::new()
        } else {
            format!("|pins {}", self.layer.number())
        };
        let pins = match self.world {
            World::Whole => pins,
            World::Lowest(depth) => format!("{pins}|world {depth}"),
        };
        match self.at {
            None => format!("{law}|{}{unc}{pins}", self.cut.text()),
            Some(at) => format!(
                "{law}|{}|{}@{}{unc}{pins}",
                self.cut.text(),
                at.walk,
                at.point.text()
            ),
        }
    }
}

/// What a binding binds, the same for every value it takes: the scopes of an aggregate's
/// members share one, up to 1 000 000 of them (L §7.6 item 2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Binding {
    /// The variable's name.
    pub name: String,
    /// The index or kind it is a key of (refcore's static `key ix` type of the variable).
    pub domain: Option<Domain>,
    /// The binding as written, an aggregate's, an ask's `for` or a def's key bind: what a pin
    /// formed per binding tuple prints beside itself (L §8.2); none for a band's argument.
    pub written: Option<String>,
}

/// What every read of one def shares, so a read makes none of it anew.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct DefShare {
    /// The def as the holder of the projections its expressions write (L §5.14.1).
    pub(super) node: Rc<Node>,
    /// What binds each of its keys, in their order (L §5.11).
    pub(super) bindings: Vec<Rc<Binding>>,
    /// Whether an index of its keys is `assumed`, which every read of it notes (L §5.6).
    pub(super) assumed: bool,
    /// What it reads of the walk: no leg for a def every reader shares the cells of (E §3.2).
    pub(super) walk: crate::walk::WalkReads,
}

/// A bound variable: its binding, and the value it has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Var {
    /// What binds it.
    pub binding: Rc<Binding>,
    /// The value.
    pub value: Value,
    /// Its key's number, where it is a key of the binding's domain wherever that domain is
    /// read: a read at it needs neither make nor check the key (`Engine::bound_keys`). None
    /// for any other.
    pub(crate) key: Option<KeyId>,
}

impl Var {
    /// Variable `name` with value `value`, a key of `domain` where it is one, by a binding
    /// that is written nowhere.
    fn unwritten(name: &str, value: Value, domain: Option<Domain>) -> Var {
        Var {
            binding: Rc::new(Binding {
                name: name.to_owned(),
                domain,
                written: None,
            }),
            value,
            key: None,
        }
    }
}

/// What a bare literal is where it stands: in a def, a rule or an ask only `0`, `1` and `-1`
/// are bare figures; in a band's row every bare literal is (L §3.2 Inline figures, §5.9).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Figures {
    /// A def, a rule, a move or an ask.
    Rule,
    /// A band's row.
    Band,
}

/// The variables in scope: each name with its value, the latest bound last.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Env {
    /// The bindings, the innermost last.
    vars: Vec<Var>,
    /// How bare literals read here.
    pub figures: Figures,
}

impl Env {
    /// No variables, in a def's scope.
    #[must_use]
    pub fn empty() -> Env {
        Env {
            vars: Vec::new(),
            figures: Figures::Rule,
        }
    }

    /// No variables, in a def's scope, with room for `count`.
    pub(super) fn with_room(count: usize) -> Env {
        Env {
            vars: Vec::with_capacity(count),
            figures: Figures::Rule,
        }
    }

    /// A band row's scope: its argument bound, every bare literal a figure (L §5.9).
    #[must_use]
    pub fn band(arg: &str, x: Value) -> Env {
        Env {
            vars: vec![Var::unwritten(arg, x, None)],
            figures: Figures::Band,
        }
    }

    /// The variable `name`, the innermost binding first.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&Var> {
        self.vars.iter().rev().find(|v| v.binding.name == name)
    }

    /// Each variable's name with its value's text, the innermost binding's where two share a
    /// name: what a message prints for a name node a binding gave, a member by its stated
    /// number (refcore's `env_txt`; tally 2.2.1 235.6, L §2.5).
    ///
    /// # Errors
    ///
    /// A number error printing a value.
    pub(crate) fn bound_texts(&self, m: &Reality) -> Result<crate::load::Bound, Stop> {
        let mut out = crate::load::Bound::new();
        for var in &self.vars {
            let value = match var.binding.written {
                Some(_) => stated(m, var.value.clone())?,
                None => var.value.clone(),
            };
            let name = var.binding.name.clone();
            out.insert(name, value.typed_text(m).map_err(num_stop)?);
        }
        Ok(out)
    }

    /// This scope with `name` bound to `value` too.
    #[must_use]
    pub fn with(&self, name: &str, value: Value, domain: Option<Domain>) -> Env {
        self.and(Var::unwritten(name, value, domain))
    }

    /// This scope with `var` bound too, holding room for its bindings and no more: an
    /// aggregate keeps each member's scope while it runs, a list of up to 1 000 000 keys as
    /// many scopes (L §7.6 item 2).
    #[must_use]
    pub(super) fn and(&self, var: Var) -> Env {
        Env {
            vars: self
                .vars
                .iter()
                .cloned()
                .chain(core::iter::once(var))
                .collect(),
            figures: self.figures,
        }
    }

    /// This scope as binding `name` leaves it: its variable and those bound before it, which
    /// are what its `where` may read. L §5.6.
    #[must_use]
    pub(crate) fn through(&self, name: &str) -> Env {
        let mut out = self.clone();
        while out.vars.last().is_some_and(|v| v.binding.name != name) {
            out.vars.pop();
        }
        out
    }

    /// Whether expression `e` may read a variable of this scope (refcore's `_pertuple`'s
    /// test: a binding in scope whose variable the expression names).
    #[must_use]
    pub(crate) fn read_by(&self, e: &Expr) -> bool {
        self.vars.iter().any(|v| reads_var(e, &v.binding.name))
    }

    /// The written bindings in scope that `parts`, a pin's value then its keys, name, each
    /// once, in the order refcore's walk meets their names (refcore's `_pertuple`, its
    /// `used`). L §8.2.
    #[must_use]
    pub(crate) fn binds_named(&self, parts: &[&Expr]) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for name in parts.iter().flat_map(|part| names_walked(part)) {
            let var = self.get(name);
            let Some(text) = var.and_then(|v| v.binding.written.as_deref()) else {
                continue;
            };
            if !out.iter().any(|o| o == text) {
                out.push(text.to_owned());
            }
        }
        out
    }

    /// Binds `name` to `value` in this scope.
    pub fn bind(&mut self, name: &str, value: Value, domain: Option<Domain>) {
        self.push(Var::unwritten(name, value, domain));
    }

    /// Binds `var` in this scope.
    pub(super) fn push(&mut self, var: Var) {
        self.vars.push(var);
    }

    /// How many variables this scope binds.
    pub(super) fn len(&self) -> usize {
        self.vars.len()
    }

    /// Takes the variables bound after the first `kept` out again.
    pub(super) fn unbind_past(&mut self, kept: usize) {
        self.vars.truncate(kept);
    }
}

/// How a read met a thing: its `lifespan` read, which a movement before a scenario's `from`
/// lists, or its membership tested or bound, which only explains it (L §8.2 `before from:`;
/// E §9 item 3; tally 2.1.7 R7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ThingRead {
    /// `lifespan(x)`.
    Lifespan,
    /// A membership test or a binding over its kind.
    Member,
}

/// Whether the collectors keep the rows read: an engine answering `inputs-of` keeps them, one
/// answering a `diff` with what each says, any other doesn't (E §10, L §5.18).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rows {
    /// The rows read are kept with what each read met.
    Kept,
    /// They are, each with what it says, and the rules read among them.
    Said,
    /// They aren't.
    Unkept,
}

/// A memo cell: the result of a def at its keys in one context, with what it met and what it
/// read (E §3.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Cell {
    /// The value, or the refusal.
    pub result: Result<Value, Stop>,
    /// What its evaluation met.
    pub met: Collected,
    /// Its read set: the inputs, rows, band rows and cells it read.
    pub reads: Reads,
}

/// A def cell waiting on the work stack: demanded past the counted depth, it is computed from
/// the outermost read, with the cells that were being computed above it still in progress.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Task {
    /// The def.
    pub def: String,
    /// Its keys.
    pub keys: Keys,
    /// The cell's context, its law date set by the def's `at`.
    pub ctx: Ctx,
    /// What its timeline had in progress when it was demanded.
    pub inside: InProgress,
    /// The cells in progress that unwound so it could be computed from depth 0: they stay in
    /// progress until it is, then the read waiting on it replays them.
    pub unwound: Vec<CellId>,
}

/// An ask's `with` pins, by their text as the register prints them, whose meeting a read
/// records in its own set: a read that met one under an inner or narrower claim of the cell
/// (L §4.6's cascade) notes `pin met`, which prints nothing and travels with the result's
/// reads, a memo cell's and each line's alike. Not while `explain` derives a comparison
/// outside the result, which is no read of it (refcore's `ask_pin_cells`, `pin_record`).
/// L §8.2 One read set.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct PinsRead {
    /// Whether the reads record them now.
    pub(crate) keeping: bool,
    /// The ask's pins.
    pub(crate) ask: BTreeSet<String>,
}

impl PinsRead {
    /// Whether a read that met pin `text` under another claim records it.
    #[must_use]
    pub(crate) fn records(&self, text: &str) -> bool {
        self.keeping && self.ask.contains(text)
    }
}

/// The evaluator: the memo, the collector stack and the work stack (refcore's `Engine`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Engine {
    /// The memo: each cell's result, kept for the law dates of its class (E §3.2).
    pub(super) cells: Cells,
    /// The numbers of the keys, lists of keys and contexts the memo's cells are read at, kept
    /// while a trace's own memo stands in and when `move_ask_cut` empties it, so a cell in
    /// progress keeps its name (E §3.2; `ids.rs`).
    pub(super) ids: Ids,
    /// The classes of the def cells open now, the innermost last (E §3.2).
    pub(super) frames: Vec<Frame>,
    /// The read sets open now, the innermost last: each open def cell's, and a shared
    /// structure's whose reads are its own (E §3.2).
    pub(super) reads: Vec<Open>,
    /// The cells being computed.
    pub(crate) active: BTreeSet<CellId>,
    /// The collectors, the innermost last; never empty.
    pub(super) stack: Vec<Collected>,
    /// The def cells open now.
    pub(super) depth: u32,
    /// The cells demanded past the counted depth, the latest last (R-16).
    pub(super) work: Vec<Task>,
    /// The ask's cut, past which a row read for a later day is `held` (L §8.2). No cell's key
    /// names it: `move_ask_cut`, the one place it changes, lays aside all that is kept.
    pub(crate) ask_cut: Day,
    /// The cut the engine was made for: the model's `on`, at which an ask's clauses are read
    /// (L §5.18).
    pub(super) on: Day,
    /// What the ask read under one other cut (`move_ask_cut`).
    pub(super) aside: Option<super::timelines::Aside>,
    /// The walks, by their place in the list (E §3.3).
    pub(crate) walks: Vec<Walk>,
    /// The main walk of each cut's timeline, by its place in `walks`.
    pub(crate) main_walks: BTreeMap<Day, usize>,
    /// The walks being walked now: a read of one of them is a read of a walk under
    /// construction.
    pub(crate) walking: BTreeSet<usize>,
    /// The day source: the event walk, or the oracle's every day (P §2.2).
    pub(crate) days: Days,
    /// Each move's instances per cut (E §4.1).
    pub(crate) plans: BTreeMap<(String, Day), Rc<Vec<Inst>>>,
    /// The moves whose instances are being computed (RUN-CYCLE).
    pub(crate) plan_active: BTreeSet<(String, Day)>,
    /// The decision instances whose bodies are being computed in the main walk or the chain of
    /// projections being walked, by their walk's cut: a projection that comes back to one is a
    /// circle (RUN-CYCLE; E §4.3 Nesting).
    pub(crate) deciding: BTreeSet<(String, Day)>,
    /// Each plan move's measure per cut: its adjustments and the hole bookings answered (E §5,
    /// §3.2).
    pub(crate) adjustments: BTreeMap<(String, Day), Measured>,
    /// The moves whose adjustments are being computed, by cut (RUN-CYCLE).
    pub(crate) adjust_active: BTreeSet<(String, Day)>,
    /// What each plan move reads a leg of, itself or through what it reads, and the moves
    /// among those in turn (`Engine::legs_behind`).
    pub(crate) legs_behind: BTreeMap<String, Rc<BTreeSet<String>>>,
    /// Fence F7's narrow reads in the timeline in force (`walk/narrow.rs`).
    pub(crate) narrow_reads: NarrowReads,
    /// The warnings of the walks done, in the order met (L §8.5).
    pub(crate) walk_warnings: Vec<(Warn, String)>,
    /// The projections' walks, by what makes each (E §4.3).
    pub(crate) proj_walks: BTreeMap<ProjKey, usize>,
    /// How a written projection's common case is read: fence F5's tree, or its plain twin,
    /// the projection's own walk (E §4.3, P §2.3).
    pub(crate) lows: crate::walk::Lows,
    /// Whether a projection's walk read again through a later day continues from where it
    /// stood: fence F6, or its plain twin, a new walk per read (P §2.5; `walk/fork.rs`).
    pub(crate) forks: crate::walk::Forks,
    /// Whether a read at a past booking cut evaluates only the instances it names: fence F7,
    /// or its plain twin, the move's whole list at that cut (P8-L10; `walk/narrow.rs`).
    pub(crate) plan_reads: crate::walk::Plans,
    /// The projections' walks the timeline in force keeps past their reads, for fence F6
    /// (P §2.5, §3.5; `walk/fork.rs`).
    pub(crate) parked: crate::walk::Parked,
    /// The plans of the cuts walked in the timeline in force (E §4.1; `walk/window.rs`).
    pub(crate) cut_plans: crate::walk::CutPlans,
    /// The fault planted in the run, while it waits for its day: none once planted, and
    /// always none without it (INTERFACE §4, pick P8).
    #[cfg(feature = "fault-injection")]
    pub(crate) plant: Option<crate::walk::Fault>,
    /// Fence F5's trees in the timeline in force (E §4.3, P §2.3; `walk/lows.rs`).
    pub(crate) trees: crate::walk::Trees,
    /// The item whose expression is evaluated now: a projection's holder, whose dependents
    /// it leaves out (L §5.14.1).
    pub(crate) holder: Option<Rc<Node>>,
    /// The observations each cut sees (L §5.19).
    pub(crate) observed: BTreeMap<Day, Vec<Obs>>,
    /// The versions each cut sees that cover each place (L §5.19 Coverage).
    pub(crate) covered: BTreeMap<Day, Coverage>,
    /// Each instance's links, judged per cut (L §5.19 Links).
    pub(crate) links: BTreeMap<(Day, String), Linked>,
    /// The links being judged (`RUN-CYCLE`).
    pub(crate) link_active: BTreeSet<(Day, String)>,
    /// How many plan lists are being made, any phase: a decision's existence traced inside
    /// one is a plan reaching a running read (E §3.1 step 7; tally 2.3.1 R6, P43).
    pub(crate) plans_making: usize,
    /// The refusals of observations' records, per cut, by observation (L §5.19 Links).
    pub(crate) obs_errs: BTreeMap<(Day, String), Refusal>,
    /// The refusal an instance's realised movement rests on, per cut, by instance: a record
    /// its link refused (refcore's `badlinks`; L §5.19, §8.4).
    pub(crate) bad_links: BTreeMap<(Day, String), Refusal>,
    /// S1's refusal, per cut, by each instance and row a `same` class whose `fulfils` differ
    /// names: what every read resting on either rests on (refcore's `s1links`; L §5.19, P42).
    pub(crate) s1_links: BTreeMap<(Day, String), Refusal>,
    /// The cuts whose `same` classes' links are judged, every one (refcore's `s1done`).
    pub(crate) s1_judged: BTreeSet<Day>,
    /// The adjustments a settlement move's binding over adjustments is held to while its
    /// candidates are made (refcore's `_adj_restrict`, E §5 step 5).
    pub(crate) adj_restrict: Option<Vec<Adjustment>>,
    /// Each plan move's adjustments per cut with their settlements linked (E §5 step 5).
    pub(crate) settled: BTreeMap<(String, Day), Vec<Adjustment>>,
    /// Every adjustment per cut, unsettled: what a binding over adjustments ranges over (E §5).
    pub(crate) unsettled: BTreeMap<Day, Vec<Adjustment>>,
    /// The cuts whose adjustments are being measured (RUN-CYCLE).
    pub(crate) adjust_all_active: BTreeSet<Day>,
    /// Each booked plan instance's amount A₀ by (instance, booking cut, a walk's limit), kept
    /// across a run's asks (E §9 item 5).
    pub(crate) booked: crate::walk::Bookings,
    /// The keys among `booked` that the lists still being made booked first, in the order
    /// booked: a list that stops takes back its own, so nothing booked from a list that stopped
    /// stays in the walk (E §9 item 5, §4.1; P40).
    pub(crate) booked_open: Vec<(String, Day)>,
    /// Each main walk's signature once it is done, by its place in `walks` (E §9 item 4).
    pub(crate) signatures: BTreeMap<usize, crate::invariant::Signature>,
    /// Each walk-bound def's cells a decision read at its point of a main walk (E §10).
    pub(crate) walk_cells: WalkCells,
    /// Whether the walks keep those cells: an engine answering `explain`, the one ask that
    /// prints them (E §10; `ask/walkbound.rs`).
    pub(crate) keep_walk_cells: bool,
    /// Whether `explain` reads a walk-bound def's cell again at a walk point, a read the walk
    /// didn't make, so not kept in `walk_cells` (refcore's `_explaining_wb`). E §10.
    pub(crate) rereading: bool,
    /// The legs each combination's main walk of a cut refused, where the main walk read an
    /// axis the timeline sets no option of (E §3.3, §4.2 step 5).
    pub(crate) each_refused: BTreeMap<Day, Vec<super::timelines::LegRefusals>>,
    /// The splits `prorata`'s `rest largest` made, once per total, step and weights (L §5.13
    /// Cost).
    pub(super) splits: super::prorata::Splits,
    /// The context's interned layers: the pin sets and wording pins met, the open scopes
    /// (E §3.2, P §3.1, §3.5).
    pub(super) layers: Layers,
    /// The timeline in force, and the others parked: one per world and pins the walk reaches
    /// (E §3.3; `timelines.rs`). The walk fields above hold the one in force.
    pub(super) timelines: Timelines,
    /// The base a scenario's expression row being evaluated names by its prefix, and the
    /// world it is read in (L §6.4; `read.rs` `row_expr`).
    pub(super) row_base: Option<(String, World)>,
    /// The expression rows being evaluated, by row, the read's figure and its law date: one met
    /// again reads itself (refcore's `_sexpr_active`, `RUN-CYCLE`).
    pub(super) rows_active: BTreeSet<(String, String, Option<Day>)>,
    /// Whether the collectors keep the rows read: an engine answering `inputs-of` (E §10).
    pub(crate) keep_rows: Rows,
    /// The explanation being traced: an engine answering `explain` while its cone is
    /// evaluated again (E §10; `trace.rs`).
    pub(super) trace: Option<super::trace::Trace>,
    /// The ask line's context outside its `with` pins, where it has any: an `explain`'s
    /// derivation outside them (E §10; refcore's `_outside_ctx`).
    pub(crate) unpinned: Option<Ctx>,
    /// The axis whose option the last read of an axis found unset, which stopped it
    /// (`UNSET_AXIS`; refcore's guard's `axis`): an `explain` outside its pins fans out over
    /// it (E §10, L §5.5).
    pub(crate) unset_axis: Option<String>,
    /// The pins the ask's reads took, and those they met under an inner or narrower claim:
    /// an ask's `with` pin is listed where a read takes it (L §8.2 One read set).
    pub(crate) pins_read: PinsRead,
    /// What every read of a def shares, by the def's symbol, made at its first read (L §5.11).
    pub(super) def_shares: BTreeMap<u32, Rc<DefShare>>,
    /// The run's register entries, each once: lent to this engine by the run and handed back
    /// after its ask (E §1; `eval/register.rs`).
    pub(crate) entries: Entries,
    /// What this engine did, in P §1.1's units: the `counters` build only (BUILDER §13.2).
    #[cfg(feature = "counters")]
    pub(crate) counts: crate::Counters,
}

/// How a run's engines compute: keeping their cells as `memo` says, reading a written
/// projection's common case as `lows` says and continuing a projection's walk read again as
/// `forks` says, the fences' forms or their plain twins (E §3.2, §4.3, P §2.3, §2.5, §3.3),
/// and walking `days`, the event walk's or the oracle's every day (P §2.2); with the
/// `fault-injection` feature, the fault planted in the run (INTERFACE §4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct How {
    /// How the engines keep their cells across law dates.
    pub memo: Memo,
    /// Which days the walks step: the event walk's, or the oracle's every day.
    pub days: Days,
    /// How the engines read a written projection's common case.
    pub lows: crate::walk::Lows,
    /// Whether the engines continue a projection's walk read again through a later day.
    pub forks: crate::walk::Forks,
    /// Whether a read at a past booking cut evaluates only the instances it names.
    pub plans: crate::walk::Plans,
    /// The fault planted, if any.
    #[cfg(feature = "fault-injection")]
    pub fault: Option<crate::walk::Fault>,
}

impl How {
    /// How `run` computes: every fence's form, the cells shared by a law date class (E §3.2),
    /// a projection's common case from F5's tree (P §2.3), a projection's walk read again
    /// continued by F6 (P §2.5), a past booking cut's reads narrowed by F7 (P8-L10), the event
    /// walk's days (P §2.2).
    pub const FENCES: How = How::new(
        Memo::Classes,
        crate::walk::Lows::Tree,
        crate::walk::Forks::On,
    );

    /// The engines computing as `memo`, `lows` and `forks` say, a past booking cut's reads
    /// narrowed by F7, walking the event walk's days, no fault planted.
    #[must_use]
    pub const fn new(memo: Memo, lows: crate::walk::Lows, forks: crate::walk::Forks) -> How {
        How {
            memo,
            days: Days::Events,
            lows,
            forks,
            plans: crate::walk::Plans::Narrow,
            #[cfg(feature = "fault-injection")]
            fault: None,
        }
    }

    /// An engine with an empty memo for cut `ask_cut`, computing as this says and walking its
    /// days, no fault planted: a load's engine, so a run's plain twins and the oracle's every
    /// day reach what load evaluates too (E §3.1, R-130, P §2.2).
    #[must_use]
    pub(crate) fn engine(self, ask_cut: Day) -> Engine {
        Engine::new(ask_cut)
            .with_how((self.memo, self.lows, self.forks))
            .with_plans(self.plans)
            .with_days(self.days)
    }
}

impl Engine {
    /// An engine with an empty memo, for an ask whose cut is `ask_cut`, walking the event
    /// walk's days.
    #[must_use]
    pub fn new(ask_cut: Day) -> Engine {
        Engine {
            cells: Cells::new(Memo::Classes),
            ids: Ids::new(),
            frames: Vec::new(),
            reads: Vec::new(),
            active: BTreeSet::new(),
            stack: vec![Collected::default()],
            depth: 0,
            work: Vec::new(),
            ask_cut,
            on: ask_cut,
            aside: None,
            walks: Vec::new(),
            main_walks: BTreeMap::new(),
            walking: BTreeSet::new(),
            days: Days::Events,
            plans: BTreeMap::new(),
            plan_active: BTreeSet::new(),
            deciding: BTreeSet::new(),
            adjustments: BTreeMap::new(),
            adjust_active: BTreeSet::new(),
            legs_behind: BTreeMap::new(),
            narrow_reads: NarrowReads::default(),
            walk_warnings: Vec::new(),
            proj_walks: BTreeMap::new(),
            lows: crate::walk::Lows::Tree,
            forks: crate::walk::Forks::On,
            plan_reads: crate::walk::Plans::Narrow,
            parked: crate::walk::Parked::default(),
            cut_plans: crate::walk::CutPlans::default(),
            #[cfg(feature = "fault-injection")]
            plant: None,
            trees: crate::walk::Trees::default(),
            holder: None,
            observed: BTreeMap::new(),
            covered: BTreeMap::new(),
            links: BTreeMap::new(),
            link_active: BTreeSet::new(),
            plans_making: 0,
            obs_errs: BTreeMap::new(),
            bad_links: BTreeMap::new(),
            s1_links: BTreeMap::new(),
            s1_judged: BTreeSet::new(),
            adj_restrict: None,
            settled: BTreeMap::new(),
            unsettled: BTreeMap::new(),
            adjust_all_active: BTreeSet::new(),
            booked: BTreeMap::new(),
            booked_open: Vec::new(),
            signatures: BTreeMap::new(),
            walk_cells: WalkCells::new(),
            keep_walk_cells: false,
            rereading: false,
            each_refused: BTreeMap::new(),
            splits: super::prorata::Splits::default(),
            layers: Layers::default(),
            timelines: Timelines::default(),
            row_base: None,
            rows_active: BTreeSet::new(),
            keep_rows: Rows::Unkept,
            trace: None,
            unpinned: None,
            unset_axis: None,
            pins_read: PinsRead::default(),
            def_shares: BTreeMap::new(),
            entries: Entries::default(),
            #[cfg(feature = "counters")]
            counts: crate::Counters::default(),
        }
    }

    /// What this engine did, in P §1.1's units: the `counters` build only (BUILDER §13.2).
    #[cfg(feature = "counters")]
    #[must_use]
    pub fn counters(&self) -> &crate::Counters {
        &self.counts
    }

    /// The engine walking the days of `days`.
    #[must_use]
    pub fn with_days(self, days: Days) -> Engine {
        Engine { days, ..self }
    }

    /// The engine reading a move's instances at a past booking cut as `plans` says: only the
    /// instances a read names, fence F7, or the move's whole list at that cut, the plain twin
    /// (P8-L10).
    #[must_use]
    pub fn with_plans(self, plans: crate::walk::Plans) -> Engine {
        Engine {
            plan_reads: plans,
            ..self
        }
    }

    /// The engine computing as its fences say: keeping its cells as `memo` says, shared by a
    /// law date class or at each exact law date, the plain twin (E §3.2, P §3.3); and reading
    /// a written projection's common case as `lows` says, from fence F5's tree or through the
    /// projection's own walk, the plain twin (E §4.3, P §2.3); and continuing a projection's
    /// walk read again through a later day as `forks` says, fence F6, or walking it anew, the
    /// plain twin (P §2.5).
    #[must_use]
    pub fn with_how(
        self,
        (memo, lows, forks): (Memo, crate::walk::Lows, crate::walk::Forks),
    ) -> Engine {
        Engine {
            cells: Cells::new(memo),
            lows,
            forks,
            ..self
        }
    }

    /// The engine answering `ask`: the holder of the projections its lines write (L §5.14.1).
    /// Its `with uncertain` is in the line's context, not here (L §5.18, [`Ctx::with_uncertain`]).
    #[must_use]
    pub fn for_ask(self, ask: &Ask) -> Engine {
        Engine {
            holder: Some(Rc::new(Node::new(NodeKind::Ask, &ask.id))),
            // `explain` prints the row a balance's reading came from (E §10)
            keep_rows: match ask.body {
                AskBody::InputsOf(_) | AskBody::Explain(_) => Rows::Kept,
                AskBody::Exprs(_)
                | AskBody::Residuals(_)
                | AskBody::ReadersOf(_)
                | AskBody::Check(..)
                | AskBody::Solve(_) => Rows::Unkept,
                // two unknowns are one only where what they read says the same (L §5.18)
                AskBody::Diff(_) => Rows::Said,
            },
            keep_walk_cells: matches!(ask.body, AskBody::Explain(_)),
            ..self
        }
    }

    /// Evaluates with `item` as the holder of the projections met, the outer holder back
    /// after (L §5.14.1: a projection leaves out what depends on the item holding it).
    pub(crate) fn holding(&mut self, item: Node) -> Option<Rc<Node>> {
        self.holder.replace(Rc::new(item))
    }

    /// The warnings the walks met, in the order met (L §8.5).
    #[must_use]
    pub fn walk_warnings(&self) -> &[(Warn, String)] {
        &self.walk_warnings
    }

    /// Walk `id`.
    pub(crate) fn walk(&self, id: usize) -> Result<&Walk, Stop> {
        self.walks
            .get(id)
            .ok_or_else(|| invariant("a walk the engine lacks"))
    }

    /// Walk `id`, to change.
    pub(crate) fn walk_mut(&mut self, id: usize) -> Result<&mut Walk, Stop> {
        self.walks
            .get_mut(id)
            .ok_or_else(|| invariant("a walk the engine lacks"))
    }

    /// Records a register entry in the innermost collector (L §8.2).
    ///
    /// # Errors
    ///
    /// `ENGINE-INVARIANT` past 2^31 entries in one run.
    pub(crate) fn note(
        &mut self,
        word: &'static str,
        text: String,
        figure: String,
    ) -> Result<(), Stop> {
        let id = self.entries.intern(Entry { word, text, figure })?;
        if let Some(top) = self.stack.last_mut() {
            top.note(id);
        }
        Ok(())
    }

    /// The id of register entry `entry` in the run's table (L §8.2).
    ///
    /// # Errors
    ///
    /// `ENGINE-INVARIANT` past 2^31 entries in one run.
    pub(crate) fn entry_id(&mut self, entry: Entry) -> Result<EntryId, Stop> {
        self.entries.intern(entry)
    }

    /// The run's register entries this engine holds, where a register's ids are found (E §1).
    #[must_use]
    pub fn entries(&self) -> &Entries {
        &self.entries
    }

    /// The run's register entries, handed back after this engine's ask, which every ask's
    /// engine adds to in turn (E §1).
    pub(crate) fn take_entries(&mut self) -> Entries {
        core::mem::take(&mut self.entries)
    }

    /// Records that a scenario's fact was read, its section and its item, in the innermost
    /// collector: the read set E §9 item 3 lists a movement by (L §6.4, ruling P45).
    pub(crate) fn note_scenario(&mut self, section: &str, item: &str) {
        if let Some(top) = self.stack.last_mut() {
            top.note_scenario((section, item));
        }
    }

    /// Records a scenario's fact a movement booked before the scenario's `from` lists when it
    /// reads it, in the read set too: a row of a scenario's version, a thing's entry a
    /// `lifespan` read met (refcore's `Coll.rows`, `lifeof`; L §8.2 `before from:`, tally
    /// 2.1.7 R7). E §9 item 3.
    pub(crate) fn note_listed(&mut self, section: &str, item: &str) {
        if let Some(top) = self.stack.last_mut() {
            top.note_listed((section, item));
        }
    }

    /// Records the scenarios' facts of thing `thing` a read in world `world` met: the
    /// sections of its entries, its place and its key things a scenario states (L §5.7: a
    /// lifespan is a fact; §6.4); listed where `lifespan` read them. E §9 item 3.
    pub(crate) fn note_thing(&mut self, m: &Reality, thing: &Thing, world: World, read: ThingRead) {
        for section in m.thing_scenario_sections(thing, world) {
            match read {
                ThingRead::Lifespan => self.note_listed(&section, &thing.name),
                ThingRead::Member => self.note_scenario(&section, &thing.name),
            }
        }
    }

    /// Records that a row of version `version` was read, in the innermost collector (E §5
    /// step 4: the versions an adjustment names).
    pub(super) fn note_version(&mut self, version: &str) {
        if let Some(top) = self.stack.last_mut() {
            top.note_version(version);
        }
    }

    /// Records that row `sid`, `seen`, was read, in the innermost collector of an engine that
    /// keeps its rows (E §10).
    pub(super) fn note_row(&mut self, sid: &str, seen: RowSeen) {
        if let Some(top) = self.stack.last_mut() {
            top.note_row(sid, seen);
        }
    }

    /// Records what `found` names as read, where the engine answers a `diff`: a key or a thing
    /// a binding or a membership test found, a thing's lifespan. L §5.18; E §3.2.
    pub(super) fn note_found(&mut self, found: &[&str]) {
        if self.keep_rows == Rows::Said {
            let item = found.join(" ");
            self.note_row(&item, RowSeen::of_member(&item));
        }
    }

    /// Records that row `row` of an input or a def's givens, of type `ty`, was read, where the
    /// engine keeps its rows (E §10).
    ///
    /// # Errors
    ///
    /// As [`RowSeen::of_row`].
    pub(super) fn note_stated(
        &mut self,
        m: &Reality,
        (row, ty): (&Row, Option<&Ty>),
    ) -> Result<(), Stop> {
        if self.keep_rows != Rows::Unkept {
            let seen = RowSeen::of_row(m, (row, ty), self.keep_rows)?;
            self.note_row(&row.sid, seen);
        }
        Ok(())
    }

    /// Marks that a `missing(…)` read in the innermost collector held (L §8.2 `missing`).
    pub(super) fn note_missing(&mut self) {
        if let Some(top) = self.stack.last_mut() {
            top.note_missing();
        }
    }

    /// Opens a collector.
    pub(crate) fn push(&mut self) {
        self.stack.push(Collected::default());
    }

    /// Closes the innermost collector and returns what it met, without adding it to the one
    /// outside.
    pub(crate) fn pop_alone(&mut self) -> Collected {
        if self.stack.len() > 1
            && let Some(top) = self.stack.pop()
        {
            return top;
        }
        Collected::default()
    }

    /// Adds what a closed collector met to the innermost one.
    pub(crate) fn absorb(&mut self, met: &Collected) {
        if let Some(top) = self.stack.last_mut() {
            top.merge(met);
        }
    }

    /// What the innermost collector has met so far, left open: the reads a later part of the
    /// same evaluation doesn't add to (L §8.2 One read set).
    #[must_use]
    pub(crate) fn met_here(&self) -> Collected {
        match self.stack.last() {
            Some(top) => top.clone(),
            None => Collected::default(),
        }
    }

    /// What the outermost collector has met so far: the register of the reads made.
    #[must_use]
    pub fn collected(&self) -> Collected {
        match self.stack.first() {
            Some(outer) => outer.clone(),
            None => Collected::default(),
        }
    }
}

/// Whether argument `v` of built-in `what`, taken in written order, is known, so its own
/// check runs now (L §8 "Refusals outrank holes"; pick P12): `none` refuses, `RUN-NONE a
/// value is none here: <what>`; a hole isn't, so its check waits and the hole stands if no
/// later argument refuses.
///
/// # Errors
///
/// `RUN-NONE` for `none`.
pub(super) fn given(v: &Value, what: &str) -> Result<bool, Stop> {
    if *v == Value::None {
        return Err(refuse(Run::None, format!("a value is none here: {what}")));
    }
    Ok(v.as_hole().is_none())
}

/// A day argument [`given`]: `never` refused `RUN-NONE` too, as `none` is, whatever the other
/// arguments are (P12, P16). L §3.1, §8.
pub(super) fn day_given(v: &Value, what: &str) -> Result<bool, Stop> {
    if *v == Value::Never {
        return Err(refuse(Run::None, format!("never in {what}")));
    }
    given(v, what)
}

/// A refusal with its code and message (L §8.4).
pub(super) fn refuse(code: Run, message: String) -> Stop {
    Stop::Refused(Refusal::new(Code::Run(code), message))
}

/// A check of load's met at run, on a value load couldn't see: refused at that value in
/// load's words, a unit's or a domain's `RUN-DOMAIN`, a key's `RUN-KEY` (L §8.4, R5).
pub(super) fn refuse_load(code: crate::base::Load, message: String) -> Stop {
    Stop::Refused(Refusal::new(code.at_run(), message))
}

/// A value of a type its place doesn't take, at a place whose every run-time value load
/// types: a test (a bool, a hole, `none`; a window's comparison is a hole), a date
/// `date_or_window` checked, the number `round` takes, `pos`'s key, a schedule's roll code.
/// Load refuses it first (`LOAD-UNIT`, L §8.4). A place that `never` or a window can reach
/// answers them itself (L §3.1, §4.4), or stops "not implemented".
pub(super) fn not_typed() -> Stop {
    invariant("a value of a type its place doesn't take: load's types refuse it first (LOAD-UNIT)")
}

/// A value of a type its place doesn't take: `LOAD-UNIT` with `what` and the value as it
/// prints (refcore raises it where load's checker would have).
pub(super) fn wrong_type(m: &Reality, what: &str, v: &Value) -> Stop {
    match v.text(m) {
        Ok(text) => refuse_load(crate::base::Load::Unit, format!("{what} {text}")),
        Err(error) => num_stop(error),
    }
}

/// `RUN-LIMIT` for a day computed by a step of sign `toward` past 9999-12-31, or before
/// 0001-01-01 (refcore's `past_days`). L §7.6 item 1, §8.4.
pub(crate) fn past_days(toward: i64) -> Stop {
    let message = if toward > 0 {
        "a day passes 9999-12-31"
    } else {
        "a day comes before 0001-01-01"
    };
    refuse(Run::Limit, message.to_owned())
}

/// A day read as a day: the end of time is none, `RUN-LIMIT`. L §7.6 item 1.
pub(crate) fn a_day(day: Day) -> Result<Day, Stop> {
    if day.is_end() {
        return Err(past_days(1));
    }
    Ok(day)
}

/// A broken promise of load's or the evaluator's: `ENGINE-INVARIANT` (E §11).
pub(super) fn invariant(what: &str) -> Stop {
    Stop::Refused(Refusal::new(Code::EngineInvariant, what.to_owned()))
}

/// A number error as the refusal refcore raises (L §7.1, §8.4).
pub(crate) fn num_stop(error: NumError) -> Stop {
    match error {
        NumError::Div => refuse(Run::Div, "division by zero".to_owned()),
        NumError::Digits => refuse(
            Run::Digits,
            "a value passes 4 096 digits; round where the law rounds".to_owned(),
        ),
        NumError::Domain => refuse(Run::Domain, "outside its operation's domain".to_owned()),
        NumError::Undecided => refuse(
            Run::Undecided,
            "not decided within the precision cap".to_owned(),
        ),
        NumError::NotBuilt(what) => Stop::NotBuilt(what),
        NumError::Invariant => invariant("the number kernel's invariant"),
    }
}

/// A unit operation's error met at run (`UnitError::refusal`): a power past 64 in size is the
/// load refusal refcore's `power_limit` raises where it meets it (a unit a key gives,
/// L §3.2); a number error is `num_stop`'s. L §7.6 item 4.
pub(crate) fn unit_stop(error: UnitError) -> Stop {
    error.refusal(num_stop, None)
}
