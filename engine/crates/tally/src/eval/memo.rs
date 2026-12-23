//! The memo: each def cell's and each input read's result and read set under a typed key, shared by every law date of the cell's class.
//! Spec: E §3.2 (cells and the memo; the clauses are in the context; the law date is a class:
//! the interval between consecutive boundaries of the governs spans of the rows and rules the
//! item reaches and of the lifespans of the things at the keys it reads, every law date inside
//! it giving the same value; a result keeps its read set, "the rows and cells it read, band
//! rows included"); P §3.1 (the memo key: key values, the context trimmed to what the item can
//! depend on), §3.2 (the law date class layer), §3.3 (the test a trimming must pass: two
//! contexts share a cell only where the cell's result, register included, is the same in
//! both), §3.4 (a read memo per input, keys, law date class and cut: cells of this memo), §4
//! (read sets on every memo cell, built now).
//! Twin: engine/tools/refcore/evaluate.py (`def_cell`, whose memo keys a cell by its exact law
//! date and cut).
//! Invariants: a cell kept for law date d holds for every law date of its class, and every
//! read that tests the law date narrows the class of the cell computing it: a row, a rule or
//! a band table chosen by its span to the side of each span boundary d is on, a row that may
//! be `held` to d's side of the ask's cut, and a text that names d (a hole's question, a
//! `held` entry, `RUN-CONFLICT`, `RUN-NO-RULE`), a reading, a calendar's days and a priced
//! figure to d alone; a cell read at the reader's own law date narrows the reader to the read
//! cell's class; a cycle met narrows every open cell to its own day; a window's law date read
//! outside a cell (a move's `at`, a def's window `at`) runs in a class of its own, which
//! narrows the cell around it as its reads would have; a walk-bound cell is kept at its exact
//! law date; under `Memo::Exact` every class is one day; a cell read under the
//! ask line's `with uncertain` is a cell of its own. An input's read is a cell of the cut and
//! the world alone, always an unpinned read that gave a value, a hole or `none` for more than
//! one law date, kept from the second read at its keys on (`Engine::kept_id`, `keep_read`); a
//! reader that meets it gets its register entries, its rows and its class, as from a fresh
//! read. A kept cell's read set holds the inputs it read itself at their keys, the rows, bands
//! and band rows it chose and the cells it read, never what those cells read, nor what a walk,
//! a plan, adjustments or links read while it first needed them: those are shared by every
//! reader.
//! PERF: P8-14 (def misses: the loan schedule's cells were each computed once per law date of
//! the instance that read them, 480 law dates for one class); plain twin: refcore, whose memo
//! keys each cell by its exact law date as `Memo::Exact` does here, which keeps no input's read
//! and computes each one; the equivalence test runs the kernel corpus under both
//! (crates/tally-cli/tests/walk_oracle.rs).

use core::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

use super::ids::{ContextId, Keys, TupleId};
use super::register::Collected;
use super::state::{Cell, Ctx, Engine, invariant};
use crate::base::Symbol;
use crate::model::{BandInfo, DefInfo, Reality, Row, RuleVer, Span, Value, World};
use crate::read::row_span;
use crate::syntax::Stop;
use crate::time::Day;

/// How the memo keeps a cell across law dates (E §3.2; the switch of P §3.3's on/off test).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Memo {
    /// Every law date of a cell's class shares its result.
    Classes,
    /// Each cell is kept at its exact law date, as refcore keeps it: the plain twin.
    Exact,
}

/// Law dates from a first day to the day before `until`, either end open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct LawClass {
    /// The first day, or none: from the start of time.
    from: Option<Day>,
    /// The first day after it, or none: open.
    until: Option<Day>,
}

impl LawClass {
    /// Every law date.
    pub(crate) fn all() -> LawClass {
        LawClass {
            from: None,
            until: None,
        }
    }

    /// Law date `day` alone; for the calendar's last day, `day..`, which holds it alone.
    pub(crate) fn day(day: Day) -> LawClass {
        LawClass {
            from: Some(day),
            until: day.next(),
        }
    }

    /// Whether it holds law date `day`.
    pub(crate) fn holds(self, day: Day) -> bool {
        self.from.is_none_or(|f| f <= day) && self.until.is_none_or(|u| day < u)
    }

    /// The law dates both hold.
    fn and(self, other: LawClass) -> LawClass {
        let from = match (self.from, other.from) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (a, b) => a.or(b),
        };
        let until = match (self.until, other.until) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        LawClass { from, until }
    }

    /// The law dates on `day`'s side of boundary `at`, the first day of the later side.
    fn side(self, day: Day, at: Day) -> LawClass {
        let half = if day < at {
            LawClass {
                from: None,
                until: Some(at),
            }
        } else {
            LawClass {
                from: Some(at),
                until: None,
            }
        };
        self.and(half)
    }

    /// The law dates on `day`'s side of each end of `span`, where `span` holds a law date
    /// exactly when it holds `day` (L §4.6 step 1).
    fn by_span(self, day: Day, span: &Span) -> LawClass {
        let mut out = self;
        if let Some(start) = span.start() {
            out = out.side(day, start);
        }
        if let Some(end) = span.end() {
            out = out.side(day, end);
        }
        out
    }

    /// The law dates on `day`'s side of the ask's cut `ask_cut`: a row read for a later day
    /// is `held` (L §8.2).
    pub(super) fn by_ask_cut(self, day: Day, ask_cut: Day) -> LawClass {
        match ask_cut.next() {
            Some(after) => self.side(day, after),
            None => self,
        }
    }
}

/// A cell's key in the memo, its law date apart: the def, its keys, and its context, the cut,
/// for a walk-bound def the walk point, the ask line's clauses, the pins trimmed to those the
/// def reaches and the world (E §3.2: the clauses are in the context; P §3.1), each by its
/// number (`ids.rs`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CellKey {
    /// The def or the input: no two items share a name (L §2.5).
    item: Symbol,
    /// Its keys.
    keys: TupleId,
    /// The context the cell is read in.
    ctx: ContextId,
}

impl CellKey {
    /// Its numbers, by which only the memo looks up (R-47: no output is ordered by them).
    fn numbers(self) -> [u32; 3] {
        [self.item.number(), self.keys.number(), self.ctx.number()]
    }
}

/// One cell exactly, its law date included: what is in progress, or waits on the work stack
/// (E §3.2: a cell read while it is computed is `RUN-CYCLE`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CellId {
    /// The cell's key.
    pub(super) key: CellKey,
    /// Its law date's number, which starts at 1 (`Day::number`); 0 for none.
    law: u32,
}

impl CellId {
    /// The cell of `key` at law date `law`.
    pub(super) fn new(key: CellKey, law: Option<Day>) -> CellId {
        CellId {
            key,
            law: match law {
                Some(day) => day.number(),
                None => 0,
            },
        }
    }

    /// Its numbers, by which only the memo looks up (R-47: no output is ordered by them).
    fn numbers(self) -> [u32; 4] {
        let [def, keys, ctx] = self.key.numbers();
        [def, keys, ctx, self.law]
    }
}

impl Ord for CellId {
    /// The lookup's order, by the numbers. No output is ordered by it (R-47).
    fn cmp(&self, other: &CellId) -> Ordering {
        self.numbers().cmp(&other.numbers())
    }
}

impl PartialOrd for CellId {
    fn partial_cmp(&self, other: &CellId) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// One read a cell made (E §3.2: "the rows and cells it read, band rows included"), each
/// item, list of keys and row by its number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Read {
    /// An input read at its keys: a new candidate row or key there is what can change the
    /// cell (P §4.1 step 2).
    Input(Symbol, TupleId),
    /// A def's `given` rows read at its keys, whether or not one was chosen: a new given row
    /// there is what can change the cell (L §5.11 step 1, P §4.1 step 2).
    Givens(Symbol, TupleId),
    /// A row the read rule chose, an input's or a def's given: the item and the row's place
    /// among its rows.
    Row(Symbol, u32),
    /// A band read at its key, none for a band with no key: a new table or row there is what
    /// can change the cell.
    Band(Symbol, TupleId),
    /// A band row chosen: the band, its table's place among the band's, the row's in it.
    BandRow(Symbol, u32, u32),
    /// A cell read, a def's or an input's read, at the reader's law date.
    Cell(CellId),
}

impl Read {
    /// The read of the row of `item` at `place` among its rows.
    ///
    /// # Errors
    ///
    /// `ENGINE-INVARIANT` past 2^32 rows.
    pub(super) fn row(item: Symbol, place: usize) -> Result<Read, Stop> {
        Ok(Read::Row(item, row_number(place)?))
    }

    /// The read of row `row` of table `table` of `band`, each by its place.
    ///
    /// # Errors
    ///
    /// `ENGINE-INVARIANT` past 2^32 of either.
    pub(super) fn band_row(band: Symbol, table: usize, row: usize) -> Result<Read, Stop> {
        Ok(Read::BandRow(band, row_number(table)?, row_number(row)?))
    }

    /// Its kind and its numbers, by which only the set sorts (R-47: no output is ordered by
    /// them).
    fn numbers(self) -> [u32; 5] {
        match self {
            Read::Input(item, keys) => [0, item.number(), keys.number(), 0, 0],
            Read::Givens(def, keys) => [1, def.number(), keys.number(), 0, 0],
            Read::Row(item, row) => [2, item.number(), row, 0, 0],
            Read::Band(band, key) => [3, band.number(), key.number(), 0, 0],
            Read::BandRow(band, table, row) => [4, band.number(), table, row, 0],
            Read::Cell(id) => {
                let [def, keys, ctx, law] = id.numbers();
                [5, def, keys, ctx, law]
            }
        }
    }
}

/// A row's or a table's place as a read keeps it.
fn row_number(place: usize) -> Result<u32, Stop> {
    u32::try_from(place).map_err(|_| invariant("a row past 2^32 in its item"))
}

/// A cell's read set: what its own evaluation read, the cells it read included but not
/// what they read (E §3.2, P §4). A walk, a plan, adjustments and links are shared by every
/// cell that reads them, so what they read is theirs, not the cell's that first needed them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Reads {
    /// The reads: in the order made while the cell is open; once kept, sorted, each once,
    /// with no spare room (a cell keeps a handful, P §3.5).
    list: Vec<Read>,
}

impl Reads {
    /// The set as a cell keeps it: sorted, each read once, no spare room.
    fn closed(mut self) -> Reads {
        self.list.sort_by_key(|read| read.numbers());
        self.list.dedup();
        self.list.shrink_to_fit();
        self
    }
}

/// A read set open now: a cell's, or a shared structure's (a walk, a plan, adjustments,
/// links), which keeps none, since what it reads is no reading cell's (E §3.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Open {
    /// A cell's, a def's or an input's read, gathering.
    Cell(Reads),
    /// A shared structure's: its reads aren't kept.
    Apart,
}

/// A kept cell: the law date it was computed at, the class it holds for, its result.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Kept {
    /// The law date it was computed at; none for a cell with no law date.
    law: Option<Day>,
    /// The law dates it holds for.
    class: LawClass,
    /// The result and what it met.
    cell: Cell,
}

/// The memo: each key's kept cells, one per law date class reached (E §3.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Cells {
    /// How cells are shared across law dates.
    memo: Memo,
    /// The kept cells by their key's numbers.
    kept: BTreeMap<[u32; 3], Vec<Kept>>,
}

impl Cells {
    /// An empty memo sharing cells as `memo` says.
    pub(super) fn new(memo: Memo) -> Cells {
        Cells {
            memo,
            kept: BTreeMap::new(),
        }
    }

    /// An empty memo sharing cells as this one does: a trace's own (E §10).
    pub(super) fn emptied(&self) -> Cells {
        Cells::new(self.memo)
    }

    /// The cell kept for `key` that holds law date `law`, with its class.
    pub(super) fn get(&self, key: CellKey, law: Option<Day>) -> Option<(&Cell, LawClass)> {
        let kept = self.kept.get(&key.numbers())?;
        kept.iter()
            .find(|k| match (k.law, law) {
                (None, None) => true,
                (Some(_), Some(day)) => k.class.holds(day),
                (None, Some(_)) | (Some(_), None) => false,
            })
            .map(|k| (&k.cell, k.class))
    }

    /// Keeps `cell`, computed at law date `law`, for the law dates of `class`; under
    /// `Memo::Exact` for `law` alone. Returns the class kept.
    ///
    /// # Errors
    ///
    /// `ENGINE-INVARIANT` for a class that doesn't hold the law date it was computed at.
    pub(super) fn keep(
        &mut self,
        key: CellKey,
        law: Option<Day>,
        class: LawClass,
        cell: Cell,
    ) -> Result<LawClass, Stop> {
        let class = match (self.memo, law) {
            (Memo::Exact, Some(day)) => LawClass::day(day),
            (Memo::Exact | Memo::Classes, _) => class,
        };
        if law.is_some_and(|day| !class.holds(day)) {
            return Err(invariant(
                "a cell's law date class doesn't hold its own day",
            ));
        }
        let kept = Kept { law, class, cell };
        match self.kept.get_mut(&key.numbers()) {
            Some(cells) => cells.push(kept),
            None => {
                self.kept.insert(key.numbers(), vec![kept]);
            }
        }
        Ok(class)
    }

    /// Frees the cells read in the contexts numbered in `freed`, whose scopes have ended
    /// (P §3.5).
    pub(super) fn free(&mut self, freed: &BTreeSet<u32>) {
        self.kept.retain(|[_, _, ctx], _| !freed.contains(ctx));
    }
}

/// An open cell's class, a def's or an input's read's: the law date it is computed at and the
/// law dates its reads so far hold for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Frame {
    /// The law date.
    law: Option<Day>,
    /// The class so far.
    class: LawClass,
}

impl Engine {
    /// The key of the cell of `item`, a def or an input, at `keys` in context `ctx`, its law
    /// date apart (E §3.2).
    ///
    /// # Errors
    ///
    /// `ENGINE-INVARIANT` past 2^32 contexts.
    pub(super) fn cell_key(
        &mut self,
        item: Symbol,
        keys: &Keys,
        ctx: Ctx,
    ) -> Result<CellKey, Stop> {
        Ok(CellKey {
            item,
            keys: keys.tuple(),
            ctx: self.ids.context(ctx)?,
        })
    }

    /// Whether an input's read may be a cell now: the memo's plain twin keeps none, and a
    /// trace meets each row again (E §3.2, §10; P §3.3's on/off test).
    pub(super) fn keeps_reads(&self) -> bool {
        self.cells.memo == Memo::Classes && self.trace.is_none()
    }

    /// The input's read kept as cell `id` for law date `law`, handed to the reader as a fresh
    /// read would: its register entries and rows, its law dates, itself in the read set
    /// (E §3.2, L §8.2).
    pub(super) fn kept_read(
        &mut self,
        id: CellId,
        law: Option<Day>,
    ) -> Option<Result<Value, Stop>> {
        let (cell, class) = self.cells.get(id.key, law)?;
        let (result, met) = (cell.result.clone(), cell.met.clone());
        self.absorb(&met);
        self.narrow(law, class);
        self.read(Read::Cell(id));
        Some(result)
    }

    /// Closes the input's read `id`, which gave `result` at law date `law`, and hands the
    /// reader what it met. It is kept unless it is refused, or holds for its law date alone,
    /// as a `held` row's does, whose entry names the day: then what it read is the reader's
    /// own (E §3.2, L §8.2).
    ///
    /// # Errors
    ///
    /// The read's own refusal; `ENGINE-INVARIANT` with no cell's open innermost.
    pub(super) fn keep_read(
        &mut self,
        id: CellId,
        law: Option<Day>,
        result: Result<Value, Stop>,
    ) -> Result<Value, Stop> {
        let (met, class, reads) = self.close_met()?;
        self.absorb(&met);
        self.narrow(law, class);
        if result.is_err() || law.is_some_and(|day| class == LawClass::day(day)) {
            for read in reads.list {
                self.read(read);
            }
            return result;
        }
        let cell = Cell {
            result: result.clone(),
            met,
            reads,
        };
        self.cells.keep(id.key, law, class, cell)?;
        self.read(Read::Cell(id));
        result
    }

    /// Opens what a cell computed at law date `law` gathers: its register entries, its class
    /// and its read set (E §3.2).
    pub(super) fn open_met(&mut self, law: Option<Day>) {
        self.push();
        self.open_class(law);
        self.open_reads();
    }

    /// Opens a cell's read set (E §3.2).
    pub(super) fn open_reads(&mut self) {
        self.reads.push(Open::Cell(Reads::default()));
    }

    /// Closes what [`Engine::open_met`] opened, and returns it.
    ///
    /// # Errors
    ///
    /// `ENGINE-INVARIANT` with no cell's open innermost.
    pub(super) fn close_met(&mut self) -> Result<(Collected, LawClass, Reads), Stop> {
        let reads = self.close_reads();
        let class = self.close_class();
        let met = self.pop_alone();
        Ok((met, class?, reads?))
    }

    /// Closes the innermost read set, a cell's, and returns it as the cell keeps it.
    ///
    /// # Errors
    ///
    /// `ENGINE-INVARIANT` with no cell's open innermost.
    pub(super) fn close_reads(&mut self) -> Result<Reads, Stop> {
        match self.reads.pop() {
            Some(Open::Cell(reads)) => Ok(reads.closed()),
            Some(Open::Apart) | None => Err(invariant("a cell's read set closed with none open")),
        }
    }

    /// Opens a shared structure's read set (a walk, a plan, adjustments, links), which keeps
    /// nothing, so its reads aren't the reading cell's; returns the mark
    /// [`Engine::reads_back`] takes (E §3.2, P §4).
    pub(crate) fn reads_apart(&mut self) -> usize {
        self.trace_walk();
        let mark = self.reads.len();
        self.reads.push(Open::Apart);
        mark
    }

    /// Closes the read sets opened since `mark`, a shared structure's and any a refusal left
    /// open inside it.
    pub(crate) fn reads_back(&mut self, mark: usize) {
        self.reads.truncate(mark);
    }

    /// Adds `read` to the innermost read set, when it is a cell's (E §3.2).
    pub(super) fn read(&mut self, read: Read) {
        if let Some(Open::Cell(top)) = self.reads.last_mut() {
            top.list.push(read);
        }
    }

    /// Opens the class of a cell computed at law date `law` (E §3.2).
    fn open_class(&mut self, law: Option<Day>) {
        self.frames.push(Frame {
            law,
            class: LawClass::all(),
        });
    }

    /// Opens the class of a computation at law date `day` that is no cell (a window's
    /// law dates read once per class, L §4.4's cost line; E §3.2); returns the mark
    /// [`Engine::close_law_class`] takes.
    pub(crate) fn open_law_class(&mut self, day: Day) -> usize {
        let mark = self.frames.len();
        self.open_class(Some(day));
        mark
    }

    /// Closes the class opened at `mark` for law date `day`, and every class a refusal left
    /// open inside it, and returns it: the law dates that give what the computation gave.
    /// The cell that holds the computation is narrowed by it where its own law date is
    /// `day`, as the computation's reads would have narrowed it (E §3.2).
    ///
    /// # Errors
    ///
    /// `ENGINE-INVARIANT` for a class closed with none open at `mark`.
    pub(crate) fn close_law_class(&mut self, mark: usize, day: Day) -> Result<LawClass, Stop> {
        let class = self
            .frames
            .get(mark)
            .map(|f| f.class)
            .ok_or_else(|| invariant("a law date class closed with none open"))?;
        self.frames.truncate(mark);
        self.narrow(Some(day), class);
        // the plain twin reads every law date of a window, each its own (P §3.3's on/off
        // test)
        Ok(match self.cells.memo {
            Memo::Classes => class,
            Memo::Exact => LawClass::day(day),
        })
    }

    /// Closes the innermost cell's class and returns it.
    fn close_class(&mut self) -> Result<LawClass, Stop> {
        self.frames
            .pop()
            .map(|f| f.class)
            .ok_or_else(|| invariant("a cell's law date class closed with none open"))
    }

    /// Narrows the class of the innermost cell to `class`, when it is computed at law
    /// date `law`: a read at another law date tells nothing of its own (E §3.2).
    pub(super) fn narrow(&mut self, law: Option<Day>, class: LawClass) {
        if law.is_none() {
            return;
        }
        if let Some(top) = self.frames.last_mut()
            && top.law == law
        {
            top.class = top.class.and(class);
        }
    }

    /// Narrows the class of the innermost cell to law date `law` alone: what it read
    /// names the day, or turns on it beyond a span (E §3.2).
    pub(super) fn narrow_to_day(&mut self, law: Option<Day>) {
        if let Some(day) = law {
            self.narrow(law, LawClass::day(day));
        }
    }

    /// A cycle met, of cells, a plan, links or adjustments: every open cell is kept at its
    /// own law date alone, since what it gives turns on what is in progress (E §3.2, L §5.11
    /// `RUN-CYCLE`).
    pub(crate) fn narrow_open_to_days(&mut self) {
        for frame in &mut self.frames {
            if let Some(day) = frame.law {
                frame.class = LawClass::day(day);
            }
        }
    }
}

/// The law dates on `day`'s side of every span of `rows` under cut `cut`: those where each
/// row's span holds the read's day exactly when it holds `day` (L §4.6 step 1, E §3.2).
///
/// # Errors
///
/// `ENGINE-INVARIANT` for a row whose version load didn't build.
pub(super) fn rows_class(
    m: &Reality,
    rows: &[Row],
    seen: (Day, World),
    day: Day,
) -> Result<LawClass, Stop> {
    let mut class = LawClass::all();
    for row in rows {
        if row.instant.is_some() {
            continue;
        }
        if let Some(span) = row_span(m, row, seen)? {
            class = class.by_span(day, &span);
        }
    }
    Ok(class)
}

/// The governs span of version `id` under the cut of `seen`, in its world (L §6.4).
fn version_span(m: &Reality, id: &str, seen: (Day, World)) -> Result<Option<Span>, Stop> {
    m.versions
        .get(id)
        .map(|v| v.span_at(&m.scenarios, seen).cloned())
        .ok_or_else(|| invariant("a version load didn't build"))
}

/// The law dates on `day`'s side of every span a version of a rule of `def` is tested by
/// under cut `cut`: its version's, its `v` version's and its own (L §5.11 step 2, E §3.2).
///
/// # Errors
///
/// `ENGINE-INVARIANT` for a rule whose version load didn't build.
pub(super) fn rules_class(
    m: &Reality,
    def: &DefInfo,
    seen: (Day, World),
    day: Day,
) -> Result<LawClass, Stop> {
    let mut class = LawClass::all();
    for (_, versions) in &def.rules {
        for rule in versions {
            class = rule_class(m, rule, seen, day, class)?;
        }
    }
    Ok(class)
}

/// `class` on `day`'s side of the spans one rule version is tested by (L §5.11 step 2).
fn rule_class(
    m: &Reality,
    rule: &RuleVer,
    seen: (Day, World),
    day: Day,
    class: LawClass,
) -> Result<LawClass, Stop> {
    let mut out = class;
    for id in [&rule.version, &rule.v].into_iter().flatten() {
        if let Some(span) = version_span(m, id, seen)? {
            out = out.by_span(day, &span);
        }
    }
    if let Some(own) = &rule.span {
        out = out.by_span(day, own);
    }
    Ok(out)
}

/// The law dates on `day`'s side of every band table's governs span under cut `cut` (L
/// §5.9, §4.6 step 1, E §3.2).
///
/// # Errors
///
/// `ENGINE-INVARIANT` for a table whose version load didn't build.
pub(super) fn tables_class(
    m: &Reality,
    band: &BandInfo,
    seen: (Day, World),
    day: Day,
) -> Result<LawClass, Stop> {
    let mut class = LawClass::all();
    for table in &band.tables {
        if let Some(span) = version_span(m, &table.version, seen)? {
            class = class.by_span(day, &span);
        }
    }
    Ok(class)
}

/// Whether a state with span `span` may be `held`: it is dated, with a start and no end, so
/// a read for a day past the ask's cut is held (L §8.2).
pub(super) fn may_hold(span: &Span) -> bool {
    !span.is_always() && span.start().is_some() && span.end().is_none()
}

#[cfg(test)]
mod tests {
    use super::{CellId, CellKey, Cells, LawClass, Memo, Read, Reads};
    use crate::base::Interner;
    use crate::eval::Collected;
    use crate::eval::ids::{Ids, Keys, TupleId};
    use crate::eval::state::{Cell, Ctx, Legs};
    use crate::model::{KeyVal, Span, Value};
    use crate::time::Day;

    fn day(y: u16, m: u8, d: u8) -> Day {
        Day::from_ymd(y, m, d).expect("a day")
    }

    fn cell(n: i64) -> Cell {
        Cell {
            result: Ok(Value::int(n)),
            met: Collected::default(),
            reads: Reads::default(),
        }
    }

    #[test]
    fn a_span_splits_the_law_dates_at_its_ends() {
        let span = Span::between(Some(day(2026, 1, 1)), Some(day(2027, 1, 1)));
        let inside = LawClass::all().by_span(day(2026, 6, 1), &span);
        assert_eq!(
            inside,
            LawClass {
                from: Some(day(2026, 1, 1)),
                until: Some(day(2027, 1, 1)),
            },
            "inside the span"
        );
        let before = LawClass::all().by_span(day(2025, 6, 1), &span);
        assert_eq!(
            before,
            LawClass {
                from: None,
                until: Some(day(2026, 1, 1)),
            },
            "before it"
        );
        let after = LawClass::all().by_span(day(2027, 1, 1), &span);
        assert_eq!(
            after,
            LawClass {
                from: Some(day(2027, 1, 1)),
                until: None,
            },
            "from its end on"
        );
        let always = LawClass::all().by_span(day(2025, 6, 1), &Span::always());
        assert_eq!(always, LawClass::all(), "always splits nothing");
    }

    #[test]
    fn a_class_holds_what_every_span_keeps_alike() {
        let a = Span::between(Some(day(2026, 1, 1)), None);
        let b = Span::between(None, Some(day(2026, 7, 1)));
        let class = LawClass::all()
            .by_span(day(2026, 3, 1), &a)
            .by_span(day(2026, 3, 1), &b);
        for (d, inside) in [
            (day(2025, 12, 31), false),
            (day(2026, 1, 1), true),
            (day(2026, 6, 30), true),
            (day(2026, 7, 1), false),
        ] {
            assert_eq!(class.holds(d), inside, "{}", d.text());
            let same = a.contains(d) == a.contains(day(2026, 3, 1))
                && b.contains(d) == b.contains(day(2026, 3, 1));
            assert_eq!(class.holds(d), same, "the twin's test at {}", d.text());
        }
        assert!(
            LawClass::day(day(2026, 3, 1)).holds(day(2026, 3, 1)),
            "a day"
        );
        assert!(
            !LawClass::day(day(2026, 3, 1)).holds(day(2026, 3, 2)),
            "alone"
        );
    }

    #[test]
    fn the_ask_cut_splits_the_held_days_off() {
        let cut = day(2026, 9, 30);
        let class = LawClass::all().by_ask_cut(day(2026, 6, 5), cut);
        assert!(class.holds(cut), "the cut's own day is not held");
        assert!(!class.holds(day(2026, 10, 1)), "the day after is");
    }

    #[test]
    fn a_kept_cell_answers_every_law_date_of_its_class_and_no_other() {
        let mut memo = Cells::new(Memo::Classes);
        let mut ids = Ids::new();
        let key = CellKey {
            item: Interner::new().intern("debt").expect("a name"),
            keys: TupleId::EMPTY,
            ctx: ids
                .context(Ctx::new(None, day(2026, 9, 30)))
                .expect("a context"),
        };
        let class = LawClass {
            from: Some(day(2026, 1, 1)),
            until: Some(day(2027, 1, 1)),
        };
        memo.keep(key, Some(day(2026, 6, 5)), class, cell(7))
            .expect("kept");
        let at = |d: Day| memo.get(key, Some(d)).map(|(c, _)| c.result.clone());
        assert_eq!(
            at(day(2026, 12, 5)),
            Some(Ok(Value::int(7))),
            "in the class"
        );
        assert_eq!(at(day(2027, 1, 5)), None, "outside it");
        assert!(memo.get(key, None).is_none(), "no law date is another cell");
        let mut exact = Cells::new(Memo::Exact);
        exact
            .keep(key, Some(day(2026, 6, 5)), class, cell(7))
            .expect("kept");
        assert!(
            exact.get(key, Some(day(2026, 6, 5))).is_some(),
            "its own day"
        );
        assert!(
            exact.get(key, Some(day(2026, 12, 5))).is_none(),
            "the twin keeps the day"
        );
        let elsewhere = LawClass {
            from: Some(day(2027, 1, 1)),
            until: None,
        };
        assert!(
            memo.keep(key, Some(day(2026, 6, 5)), elsewhere, cell(1))
                .is_err(),
            "a class that doesn't hold its own day is an invariant break"
        );
    }

    /// A def reading an input, a def reading that def and a band.
    const READS: &str = r#"model rs
  tally 2
  on 2026-06-30
  start 2026-01-01
  end 2026-12-31

source card "a card"

unit PLN: currency minor 0.01

input fee: money PLN

band tax(v: money PLN): money PLN

def base: money PLN at reader
  rule base = fee

def total: money PLN at reader
  rule sum = base + tax(base)

version v26
  cite card
  governs 2026
  known 2026-01-01
  fee = 10.00
  tax: [0, inf) = round(v * 0.1, 0.01, half-up)

ask t: total law 2026-03-01
"#;

    #[test]
    fn a_cells_read_set_holds_what_it_read_and_not_what_its_cells_read() {
        let files = crate::syntax::parse_reality(&[crate::api::Source {
            path: "rs.tally".to_owned(),
            text: READS.to_owned(),
        }])
        .expect("parses");
        let m = crate::load::load(files).expect("loads");
        let ask = m.asks.first().expect("an ask");
        let crate::syntax::AskBody::Exprs(exprs) = &ask.body else {
            panic!("an ask of values");
        };
        let e = exprs.first().expect("an expression");
        let law = day(2026, 3, 1);
        let ctx = Ctx::new(Some(law), m.on);
        let mut engine = crate::eval::Engine::new(m.on);
        let v = engine
            .value(&m, e, &crate::eval::Env::empty(), ctx)
            .expect("a value");
        assert_eq!(v.text(&m).expect("prints"), "11.00 PLN", "fee and its tax");
        let mut key_of = |item, seen| {
            let keys = engine.ids.keys(&m, &[], Vec::new()).expect("no key");
            engine.cell_key(item, &keys, seen).expect("its cell's key")
        };
        let def = |name: &str| m.defs.get(name).expect("the def").symbol;
        // a def that reads no leg has one cell for the asks and the movements (E §3.2)
        let named = Ctx {
            legs: Legs::Planned,
            ..ctx
        };
        let (base_key, total_key) = (key_of(def("base"), named), key_of(def("total"), named));
        let input = m.inputs.get("fee").expect("the input");
        let fee_key = key_of(input.symbol, ctx);
        let reads_of = |key: CellKey| {
            let (cell, _) = engine.cells.get(key, Some(law)).expect("a kept cell");
            cell.reads.list.clone()
        };
        let band = m.bands.get("tax").expect("the band");
        assert_eq!(input.rows.len(), 1, "one row, of v26");
        let fee = Read::Input(input.symbol, TupleId::EMPTY);
        let fee_row = Read::row(input.symbol, 0).expect("a row");
        let base = Read::Cell(CellId::new(base_key, Some(law)));
        let tax = Read::Band(band.symbol, TupleId::EMPTY);
        let tax_row = Read::band_row(band.symbol, 0, 0).expect("a row");
        let fee_read = Read::Cell(CellId::new(fee_key, Some(law)));
        assert_eq!(reads_of(base_key), [fee_read], "base read fee's cell");
        let of_fee = reads_of(fee_key);
        assert!(of_fee.contains(&fee), "which read fee");
        assert!(of_fee.contains(&fee_row), "and its row of v26");
        assert_eq!(of_fee.len(), 2, "and nothing else");
        let of_total = reads_of(total_key);
        assert!(of_total.contains(&base), "total read base's cell");
        assert!(of_total.contains(&tax), "the band tax");
        assert!(of_total.contains(&tax_row), "and its row");
        assert_eq!(of_total.len(), 3, "base read once, at one law date");
        assert!(!of_total.contains(&fee_read), "what base read is base's");
    }

    /// A def keyed by tenant with a given row for one tenant only.
    const GIVENS: &str = r#"model gv
  tally 2
  on 2026-06-30
  start 2026-01-01
  end 2026-12-31

source card "a card"

unit PLN: currency minor 0.01

index tenant = [a, b]

input fee: money PLN

def cap[t in tenant]: money PLN at reader
  rule base = fee

version v26
  cite card
  governs 2026
  known 2026-01-01
  fee = 10.00
  given cap[a] = 3.00

ask qa: cap[a] law 2026-03-01

ask qb: cap[b] law 2026-03-01
"#;

    #[test]
    fn a_defs_givens_are_in_its_read_set_whether_or_not_one_is_chosen() {
        let files = crate::syntax::parse_reality(&[crate::api::Source {
            path: "gv.tally".to_owned(),
            text: GIVENS.to_owned(),
        }])
        .expect("parses");
        let m = crate::load::load(files).expect("loads");
        let law = day(2026, 3, 1);
        let ctx = Ctx::new(Some(law), m.on);
        let mut engine = crate::eval::Engine::new(m.on);
        let mut values = Vec::new();
        for ask in &m.asks {
            let crate::syntax::AskBody::Exprs(exprs) = &ask.body else {
                panic!("an ask of values");
            };
            let e = exprs.first().expect("an expression");
            let v = engine
                .value(&m, e, &crate::eval::Env::empty(), ctx)
                .expect("a value");
            values.push(v.text(&m).expect("prints"));
        }
        assert_eq!(values, ["3.00 PLN", "10.00 PLN"], "a's given, b's rule");
        let tenant = |name: &str| KeyVal::Key {
            index: "tenant".to_owned(),
            name: name.to_owned(),
        };
        let cap = m.defs.get("cap").expect("the def");
        let mut keys_of = |name: &str| {
            let made = vec![tenant(name)];
            engine.ids.keys(&m, &cap.binds, made).expect("a key")
        };
        let (keys_a, keys_b) = (keys_of("a"), keys_of("b"));
        let input = m.inputs.get("fee").expect("the input");
        let no_keys = engine.ids.keys(&m, &[], Vec::new()).expect("no key");
        let fee_key = engine
            .cell_key(input.symbol, &no_keys, ctx)
            .expect("its cell's key");
        let named = Ctx {
            legs: Legs::Planned,
            ..ctx
        };
        let mut reads_of = |keys: &Keys| {
            let key = engine
                .cell_key(cap.symbol, keys, named)
                .expect("its cell's key");
            let (cell, _) = engine.cells.get(key, Some(law)).expect("a kept cell");
            cell.reads.list.clone()
        };
        let givens = |keys: &Keys| Read::Givens(cap.symbol, keys.tuple());
        let fee = Read::Cell(CellId::new(fee_key, Some(law)));
        assert_eq!(cap.givens.len(), 1, "a's given row alone");
        let given_row = Read::row(cap.symbol, 0).expect("a row");
        let of_a = reads_of(&keys_a);
        assert!(of_a.contains(&givens(&keys_a)), "a's givens");
        assert!(of_a.contains(&given_row), "and the given row chosen");
        assert!(!of_a.contains(&fee), "the rule isn't read past a given");
        let of_b = reads_of(&keys_b);
        assert!(
            of_b.contains(&givens(&keys_b)),
            "b's givens, though none was chosen"
        );
        assert!(!of_b.contains(&given_row), "a's row isn't b's");
        assert!(of_b.contains(&fee), "then the rule read fee");
    }
}
