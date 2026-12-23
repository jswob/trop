//! Declarations and what versions state for them: inputs and their rows, defs and their rules, bands, places, moves, observations.
//! Spec: L §5.6 (key binds), §5.8 (inputs), §5.9 (bands), §5.10 (places), §5.11 (defs and
//! rules), §5.14 (moves), §5.19 (observations; balance readings, typed per place), §4.6 (rows:
//! pattern, span, known, instant).
//! Twin: engine/tools/refcore/model.py (`BindInfo`, `InputInfo`, `RuleVer`, `DefInfo`,
//! `Table`, `BandRow`, `BandInfo`, `PlaceInfo`, `MoveInfo`, `ObsRow`, `Row`).
//! Invariants: a row's pattern has one position per key bind of its target; a rule's
//! versions are kept in the order versions state them; a balance reading's row names its
//! place, a day's start or end, and its place's one unit.

use super::graph::Target;
use super::key::{KeyVal, Pat, Span, written_pattern_text};
use super::ty::Ty;
use crate::base::Symbol;
use crate::num::Num;
use crate::syntax::{
    Bind, Def, Edge, FieldValue, Instant, Lit, Move, Place, Price, Rule, RuleValue,
};
use crate::syntax::{LawDate, OfRow, Value};
use crate::time::{Day, Period};

/// What a key bind ranges over (refcore's `BindInfo.dom`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Domain {
    /// The keys of an index.
    Index(String),
    /// The things of a kind.
    Kind(String),
    /// The options of an axis.
    Axis(String),
    /// A written list of keys.
    List(Vec<Lit>),
    /// A stepped range, its bind as written.
    Range,
}

/// A key bind of a declaration (refcore's `BindInfo`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BindInfo {
    /// The bound variable.
    pub var: String,
    /// What it ranges over.
    pub domain: Domain,
    /// The bind as written.
    pub node: Bind,
}

/// Where a declaration's one period key is (refcore's `time_pos`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimePos {
    /// No key over a period index.
    None,
    /// One, at this position.
    At(usize),
    /// More than one.
    Multi,
}

/// A row a version states for an input, or a `given` for a def (refcore's `Row`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// The input or def it is a row of.
    pub target: String,
    /// One position per key bind.
    pub pattern: Vec<Pat>,
    /// How many positions it states.
    pub stated: usize,
    /// How many keys the text writes, a `*` among them (refcore's `nwritten`).
    pub written: usize,
    /// Its value, as written.
    pub value: Value,
    /// `assumed "…"`.
    pub assumed: Option<String>,
    /// The version that states it.
    pub version: String,
    /// Its own `governs` span.
    pub own_span: Option<Span>,
    /// Its own `known` date.
    pub own_known: Option<Day>,
    /// A reading's instant (L §4.6 Readings, §5.19).
    pub instant: Option<Instant>,
    /// Its locator text.
    pub locator: Option<String>,
    /// Whether it is a `given`.
    pub given: bool,
    /// Whether it is a `replace` line.
    pub replace: bool,
    /// Its line.
    pub line: u32,
    /// Its stable id, `v1:rent[2026-03]` (L §2.5), set once its target's rows are all read.
    pub sid: String,
    /// `of q`: a stated part of a balance reading, kept beside the readings and never a total
    /// (refcore's `row.of`). L §5.19.
    pub of: Option<OfRow>,
}

impl Row {
    /// Its keys as they print: as the text writes them, a written `*` kept, the positions it
    /// leaves out dropped (`given h[*] = …`; refcore's `Row.keys_text`). L §2.4 Values, §2.5
    /// (tally 2.3.1 R4, Q1.14), §8.2.
    #[must_use]
    pub fn keys_text(&self) -> String {
        written_pattern_text(&self.pattern, self.written)
    }
}

/// A place's balance readings, typed at load: the unit and type a reading of it states, and
/// its `opening` and `stated` rows, each with its day and edge. Load refuses a reading that
/// names no place, one at a place of unit `any`, and one at no start or end of a day, and a
/// place of the model holds one unit (L §5.19, §4.6 Readings, §5.10; tally 2.2, S-1, S-3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaceReadings {
    /// The place's unit.
    pub unit: String,
    /// A reading's type: money in a currency, else a quantity of the unit.
    pub ty: Ty,
    /// Its rows: the `opening` rows, then the `stated` rows, each in the order written.
    pub rows: Vec<BalanceRow>,
}

/// A balance reading's row with its input and its instant, a day's start or end (L §4.6
/// Readings, §5.19).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BalanceRow {
    /// Its input: `opening` or `stated`.
    pub input: String,
    /// Its day.
    pub day: Day,
    /// The start or the end of its day.
    pub edge: Edge,
    /// The row.
    pub row: Row,
}

/// An input (refcore's `InputInfo`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputInfo {
    /// Its name's symbol, its number in the memo (E §3.2).
    pub symbol: Symbol,
    /// Its id.
    pub id: String,
    /// Its key binds.
    pub binds: Vec<BindInfo>,
    /// Its type; none for an observed input.
    pub ty: Option<Ty>,
    /// The factor a `%` in its unit brings.
    pub unit_factor: Num,
    /// Whether it is a reading.
    pub reading: bool,
    /// Whether it is observed.
    pub observed: bool,
    /// `question "…"`.
    pub question: Option<String>,
    /// Its rows, in the order versions state them.
    pub rows: Vec<Row>,
    /// Where its one period key is.
    pub time_pos: TimePos,
    /// Whether the language declares it (`opening`, `stated`, `account_place`).
    pub builtin: bool,
    /// `prices Y`.
    pub prices: Option<i64>,
    /// `by ix`.
    pub prices_by: Option<String>,
    /// An observed input's rows.
    pub observations: Vec<Observation>,
    /// A balance reading's stated parts, its rows with `of`, in the order versions state them
    /// (refcore's `part_rows`). L §5.19.
    pub part_rows: Vec<Row>,
    /// Its line.
    pub line: Option<u32>,
}

impl InputInfo {
    /// An input with no key, type or row yet, its name interned as `symbol`.
    #[must_use]
    pub fn new((id, symbol): (&str, Symbol), line: Option<u32>) -> InputInfo {
        InputInfo {
            symbol,
            id: id.to_owned(),
            binds: Vec::new(),
            ty: None,
            unit_factor: Num::int(1),
            reading: false,
            observed: false,
            question: None,
            rows: Vec::new(),
            time_pos: TimePos::None,
            builtin: line.is_none(),
            prices: None,
            prices_by: None,
            observations: Vec::new(),
            part_rows: Vec::new(),
            line,
        }
    }
}

/// A rule of a def as one version states it (refcore's `RuleVer`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleVer {
    /// The rule's label.
    pub label: String,
    /// The rule as written.
    pub rule: Rule,
    /// The version whose `replace rule` line states it.
    pub version: Option<String>,
    /// The version `v V` names.
    pub v: Option<String>,
    /// Its own `governs` span.
    pub span: Option<Span>,
    /// Whether it replaces an earlier one.
    pub replace: bool,
}

impl RuleVer {
    /// The version that holds it: the one whose `replace rule` line states it, else its `v`.
    /// E §3.2 (`rules`), L §5.11.
    #[must_use]
    pub fn holder(&self) -> Option<&String> {
        self.version.as_ref().or(self.v.as_ref())
    }
}

/// A def (refcore's `DefInfo`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DefInfo {
    /// Its name's symbol, its number in the memo (E §3.2).
    pub symbol: Symbol,
    /// Its id.
    pub id: String,
    /// Its key binds.
    pub binds: Vec<BindInfo>,
    /// Its type.
    pub ty: Ty,
    /// The factor a `%` in its unit brings.
    pub unit_factor: Num,
    /// `at reader` or `at e`.
    pub at: Option<LawDate>,
    /// Its rules by label, in the order written; each label's versions in order.
    pub rules: Vec<(String, Vec<RuleVer>)>,
    /// Its `given` rows.
    pub givens: Vec<Row>,
    /// Where its one period key is.
    pub time_pos: TimePos,
    /// The def as written.
    pub decl: Def,
}

/// An end of a band row's interval, a value of the band's argument type (refcore's
/// `order_key`): a number in its unit, a date, a period, or a key at its place in its
/// index's order (L §5.9).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BandEnd {
    /// A number, money's in its currency's units.
    Num(Num),
    /// A date.
    Day(Day),
    /// A period, ordered by its first day, then its end.
    Period(Period),
    /// A key of a list or range index: its position in the index's order, and the key.
    Key(usize, KeyVal),
}

/// A row of a band table (refcore's `BandRow`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BandRow {
    /// The low end; none for `-inf`.
    pub lo: Option<BandEnd>,
    /// Whether the low end is in.
    pub lo_closed: bool,
    /// The high end; none for `inf`.
    pub hi: Option<BandEnd>,
    /// Whether the high end is in.
    pub hi_closed: bool,
    /// Its value.
    pub value: RuleValue,
    /// Its locator text.
    pub locator: Option<String>,
    /// Whether it is a `replace` line.
    pub replace: bool,
    /// Its line.
    pub line: u32,
}

/// A band's table as one version states it (refcore's `Table`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Table {
    /// The version.
    pub version: String,
    /// A keyed band's key.
    pub key: Option<KeyVal>,
    /// Its rows.
    pub rows: Vec<BandRow>,
    /// Whether its rows are all `replace` and form a whole table, which then replaces the
    /// table under it wholly where they don't all match its intervals; set by load's band
    /// checks (refcore's `whole_ok`; L §5.9 Rows replaced).
    pub whole: bool,
}

/// A band (refcore's `BandInfo`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BandInfo {
    /// Its name's symbol, its number in the memo (E §3.2).
    pub symbol: Symbol,
    /// Its id.
    pub id: String,
    /// Its key binds (at most one).
    pub binds: Vec<BindInfo>,
    /// Its argument's name.
    pub arg: String,
    /// Its argument's type.
    pub arg_type: Ty,
    /// Its value's type.
    pub ty: Ty,
    /// The factor a `%` in its unit brings.
    pub unit_factor: Num,
    /// Its tables, one per version and key.
    pub tables: Vec<Table>,
}

/// A `place` section (refcore's `PlaceInfo`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaceInfo {
    /// Its id.
    pub id: String,
    /// Its kind.
    pub kind: String,
    /// Its key binds.
    pub binds: Vec<BindInfo>,
    /// The unit it states.
    pub unit: Option<String>,
    /// The price input it states.
    pub priced: Option<Price>,
    /// Its lifespan.
    pub lives: Span,
    /// Its things: the key values of each binding tuple, and the thing's name.
    pub things: Vec<(Vec<KeyVal>, String)>,
    /// The section as written.
    pub decl: Place,
}

/// A `move` section (refcore's `MoveInfo`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MoveInfo {
    /// Its id.
    pub id: String,
    /// Its event kind.
    pub kind: String,
    /// Its key binds.
    pub binds: Vec<BindInfo>,
    /// Whether it is a decision (it states `reads`).
    pub decision: bool,
    /// Its stratum (E §3.1 step 8): 0 for a plan, from 1 for a decision.
    pub stratum: u32,
    /// What its `reads` declares, in the order written (L §5.14.1).
    pub read_targets: Vec<Target>,
    /// The places its legs change, as load sees them (L §5.14.2).
    pub changes: Vec<Target>,
    /// Whether it is a decision that reads a place it changes itself.
    pub self_reads: bool,
    /// The positions of its keys whose `where` reads a law-dated fact, as load's law-date
    /// check finds them: each is read at its tuple's `at` (L §4.3, E §4.1 step 1; #235's P30).
    pub dated_wheres: Vec<usize>,
    /// The section as written.
    pub decl: Move,
}

/// An observed leg: its name, places and amount; it is on its observation's day.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObsLeg {
    /// The leg's name.
    pub name: String,
    /// The place it leaves.
    pub from: String,
    /// The place it enters.
    pub to: String,
    /// Its amount, exact, in its unit.
    pub amount: Num,
    /// Its unit: a currency or a unit.
    pub unit: String,
}

/// What an observation fulfils.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fulfils {
    /// A planned instance: the move and its keys.
    Instance(String, Vec<KeyVal>),
    /// An adjustment: the move, its keys, the leg and the version.
    Adjustment(String, Vec<KeyVal>, String, String),
}

/// A row of an observed input: a real movement (refcore's `ObsRow`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Observation {
    /// The observed input.
    pub input: String,
    /// The row's id.
    pub key: String,
    /// The version that states it.
    pub version: String,
    /// Its own `known` date.
    pub own_known: Option<Day>,
    /// Its locator text.
    pub locator: Option<String>,
    /// Whether it is a `replace` line.
    pub replace: bool,
    /// Whether it is `none`: a removed observation.
    pub removed: bool,
    /// `assumed "…"`.
    pub assumed: Option<String>,
    /// Its day.
    pub day: Option<Day>,
    /// Its event kind.
    pub kind: Option<String>,
    /// Its legs, in the kind's order.
    pub legs: Vec<ObsLeg>,
    /// Its attributes, as written.
    pub attrs: Vec<(String, FieldValue)>,
    /// Its attributes as values of their types, a stated hole naming the row (refcore's
    /// `convert_value`, `_obs_attr`).
    pub values: Vec<(String, super::value::Value)>,
    /// Its attributes that name a movement (a key of an event kind), each with the
    /// movement's id: `bank[r1]`, `rent[a1]` (refcore's `mvref`). L §3.1, §5.19.
    pub moves_named: Vec<(String, String)>,
    /// What it fulfils.
    pub fulfils: Option<Fulfils>,
    /// Its line.
    pub line: u32,
}

impl Observation {
    /// Its stable id, `bank[r20260901a]`.
    #[must_use]
    pub fn sid(&self) -> String {
        format!("{}[{}]", self.input, self.key)
    }
}
