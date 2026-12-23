//! The walk's agenda: the acts the plan pass hands the day walk, each at its point, and the days the walk steps through.
//! Spec: E §4.1 (what the plan pass hands the walk), §4.2 (the day walk's steps), §4.3 (a
//! projection's walk: no reading, observation or adjustment; read at a decision's point, only
//! the decisions after it that day; what it leaves out counted by day), §5 step 5
//! (`HOLE-CHANGED` from the day of an adjustment nothing settles); §6.1 (each observed leg on
//! its day before K, in the day's first batch; `WARN-LEGS`); L §5.19 (readings: an `opening`
//! at `t start` anchors with t before K or t = S, a `stated` one before K anchors or pads);
//! P §2.2 (the event-driven walk steps only days that hold an act, N-1 to N-14; the oracle
//! steps every day).
//! Twin: engine/tools/refcore/walk.py (`Walk.prepare`, its plans and decisions in `window.rs`;
//! `sched_adj`, `count_leftout`, `ending`, and `proj_walk`'s first day) and moves.py
//! (`readings`).
//! Invariants: every act is scheduled on its day at its point before the walk reaches that
//! day; the event walk steps the days with an act, the run's first day and each lifespan's
//! last; the oracle steps every day from S to E through the same steps; a walk reads each plan
//! instance where the plan pass keeps its move's list and never copies one, as it never
//! changes one.
//! PERF: P8-14 (days stepped: the event walk opens only the run's first day, the days with an
//! act and each lifespan's last, where refcore steps every day; X's replay steps 926 days in
//! 21 walks); plain twin: crates/tally/src/oracle.rs (`Days::Every`, every day from S to E
//! through the same step functions); the equivalence test: the walk oracle in the CLI's
//! tests, `crates/tally-cli/tests/walk_oracle.rs` (the kernel corpus and X's three S checks,
//! the same bytes under both).

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use super::instance::{Amount, Dated, End, Inst, LegVal, Order};
use super::point::{At, Step};
use super::state::{ALL, Change, Ent, Progress, Walk, WalkObs};
use crate::Days;
use crate::base::Refusal;
use crate::book::{Adjustment, Seen};
use crate::eval::{Collected, Engine, Entries, Entry, EntryId};
use crate::hole::Hole;
use crate::model::{Reality, World};
use crate::num::Num;
use crate::syntax::{Edge, Stop};
use crate::time::Day;

/// A movement the plan pass hands the walk: a plan instance, by its place in the movement order
/// of the cut's plan instances; a decision's run books its legs at its point (E §4.2 step 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mv(pub usize);

/// A plan instance the walk books, read where the plan pass keeps it: its move's list at the
/// walk's cut, shared with every other read of that plan, and its place there. The walk never
/// changes a plan instance, so it never copies one (E §4.1, §4.2 step 2; P §3.5, the memory a
/// walk holds).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Planned {
    /// The move's list, as the plan pass keeps it.
    list: Rc<Vec<Inst>>,
    /// The instance's place in it.
    ix: usize,
}

impl Planned {
    /// The instance at place `ix` of list `list`. E §4.1.
    pub(super) fn new(list: &Rc<Vec<Inst>>, ix: usize) -> Planned {
        Planned {
            list: Rc::clone(list),
            ix,
        }
    }

    /// The instance. E §4.1.
    #[must_use]
    pub(crate) fn inst(&self) -> Option<&Inst> {
        self.list.get(self.ix)
    }

    /// The instance's place in the movement order, which ranks it among the day's plans.
    /// E §4.1.
    pub(super) fn order(&self) -> Option<&Order> {
        self.inst().map(|i| &i.order)
    }

    /// The instance and its leg `leg`. E §4.2 step 2.
    ///
    /// # Errors
    ///
    /// `ENGINE-INVARIANT` for an instance or a leg its list lacks.
    pub(crate) fn leg(&self, leg: usize) -> Result<(&Inst, &LegVal), Stop> {
        let inst = self
            .inst()
            .ok_or_else(|| super::plan::invariant("an act of a movement the walk lacks"))?;
        let lg = inst
            .legs
            .get(leg)
            .ok_or_else(|| super::plan::invariant("an act of a leg the movement lacks"))?;
        Ok((inst, lg))
    }
}

/// A reading the cut sees, as the walk applies it (refcore's `readings` entries). L §5.19.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reading {
    /// The input: `opening` or `stated`.
    pub input: String,
    /// The place.
    pub place: String,
    /// Its unit.
    pub unit: String,
    /// Its value, or the hole it states.
    pub value: Result<Num, Hole>,
    /// What reading it met: its version, its `assumed`.
    pub coll: Collected,
    /// The version that states it.
    pub version: String,
    /// Its instant as text, `2026-09-30 end` (refcore's `instant_text`).
    pub instant: String,
}

/// One act of the walk on a day (refcore's scheduled acts).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Act {
    /// A reading at the start of the day (E §4.2 step 0).
    Read(Box<Reading>),
    /// A booked leg (E §4.2 step 2).
    Leg(Mv, usize),
    /// A leg of a movement whose existence is a hole, with that hole (E §4.2 Holes).
    LegHole(Mv, usize, Option<Hole>),
    /// A booked movement's attributes that reach a leg, read as it is booked (L §8 What a
    /// result reads).
    Attrs(Mv),
    /// A leg of a refused instance (E §4.2 step 5).
    LegBad(Mv, usize, Refusal),
    /// A leg whose day is a hole: a hole no reading answers, from the walk's start.
    Perm(Mv, usize, Hole),
    /// What an adjustment makes of a place in a unit from its day: `HOLE-CHANGED` where nothing
    /// settles it, or its change's refusal (E §5 step 5, tally 2.1.2).
    Changed(String, String, Box<Ent>),
    /// An adjustment whose change may read a leg the walk has refused by its day: what it makes
    /// of its places, once that is known (L §8 What a result reads; tally 2.3.2).
    Change(Box<Adjustment>),
    /// A hole at one place in every unit from the walk's start, by a decision instance whose
    /// day is a hole, with its id and what it met (refcore's `placehole`).
    PlaceHole(String, Hole, String, Collected),
    /// A hole that holds for every place.
    GlobalHole(Hole),
    /// A refusal that holds for every place.
    GlobalBad(Refusal),
    /// The decisions of a move due that day (E §4.2 step 3).
    Decide(String, Day),
    /// An observed leg, by the observation's place in the walk's list and the leg's (E §4.2
    /// step 1).
    Obs(usize, usize),
    /// A register entry at a place, with what its movement met: a modelled-past instance
    /// nothing fulfils is `open` (L §5.19); with no entry, what decided an instance doesn't
    /// exist (L §8.2).
    Mark(String, String, Option<EntryId>, Collected),
}

impl Act {
    /// The planned movement it books and which leg of it, whole or as a hole, or none for its
    /// attributes; none for any other act. E §4.2 step 2.
    pub(super) fn planned(&self) -> Option<(Mv, Option<usize>)> {
        match self {
            Act::Leg(mv, leg) | Act::LegHole(mv, leg, _) => Some((*mv, Some(*leg))),
            Act::Attrs(mv) => Some((*mv, None)),
            Act::Read(_)
            | Act::LegBad(..)
            | Act::Perm(..)
            | Act::Changed(..)
            | Act::Change(_)
            | Act::PlaceHole(..)
            | Act::GlobalHole(_)
            | Act::GlobalBad(_)
            | Act::Decide(..)
            | Act::Obs(..)
            | Act::Mark(..) => None,
        }
    }
}

impl Walk {
    /// Puts an act on its day's agenda. E §4.2.
    pub(crate) fn at(&mut self, at: At, act: Act) {
        self.agenda
            .entry(at.day)
            .or_insert_with(Vec::new)
            .push((at, act));
    }

    /// The next day to walk after the last one walked, by the day source: the event walk's
    /// next day with an act (the run's first day and each lifespan's last are acts too), or
    /// the oracle's next day (P §2.2).
    #[must_use]
    pub fn next_day(&self, days: Days) -> Option<Day> {
        if days == Days::Every {
            return crate::oracle::every_day(self.done, self.start, self.end);
        }
        let first = match self.done {
            None => return Some(self.start),
            Some(d) => d.next()?,
        };
        let act = self.agenda.range(first..).next().map(|(d, _)| *d);
        let ending = self.plan.endings().range(first..).next();
        let end = ending.map(|(d, _)| *d);
        let next = match (act, end) {
            (Some(a), Some(b)) => a.min(b),
            (Some(a), None) => a,
            (None, Some(b)) => b,
            (None, None) => return None,
        };
        (next <= self.end).then_some(next)
    }

    /// Whether the walk has walked every day through `last` that holds an act: no day is
    /// open and its next day is later (refcore's `run_to`, which stops at its day). E §4.3.
    #[must_use]
    pub fn paused_after(&self, days: Days, last: Option<Day>) -> bool {
        let Some(last) = last else {
            return false;
        };
        self.today.is_none() && self.next_day(days).is_some_and(|d| d > last)
    }
}

impl Engine {
    /// The plan pass of a walk and its agenda: the readings the cut sees, the acts its days
    /// take from the cut's plan (`window.rs`), the adjustments nothing settles (refcore's
    /// `prepare`). E §4.1, §4.2, §5 step 5.
    ///
    /// # Errors
    ///
    /// The refusals the plan pass meets; `NotBuilt` for a reading at a day with no edge. A
    /// written order never names a plan here: load refuses `before` a plan and drops `after`
    /// one, as plans come first (L §5.14.2).
    pub(crate) fn plan_walk(&mut self, m: &Reality, id: usize) -> Result<(), Stop> {
        let (cut, main, world, without) = {
            let walk = self.walk(id)?;
            let left_out = walk.proj.as_ref().map(|p| p.left_out.clone());
            (
                walk.cut,
                left_out.is_none(),
                walk.world,
                left_out.unwrap_or_else(BTreeSet::new),
            )
        };
        let readings = if main {
            crate::book::readings(m, (cut, world), (self.keep_rows, &mut self.entries))?
        } else {
            Vec::new()
        };
        let mut observed = Vec::new();
        let mut legs_warned = Vec::new();
        if main {
            legs_warned = self.disagreeing_links(m, cut)?;
            for obs in self.observations(m, cut)?.to_vec() {
                let decision_day = self.decision_fulfilled(m, &obs, cut)?;
                observed.push(WalkObs {
                    obs,
                    err: None,
                    decision_day,
                });
            }
        }
        let plan = self.cut_plan(m, (cut, world), without)?;
        let adjustments = if main {
            self.all_adjustments(m, cut)?
        } else {
            Vec::new()
        };
        for wo in &mut observed {
            wo.err = self.obs_err(m, &wo.obs, cut)?;
        }
        // the walk and the run's register entries, apart, so a scheduled act notes its own
        let entries = &mut self.entries;
        let walk = self
            .walks
            .get_mut(id)
            .ok_or_else(|| super::plan::invariant("a walk the engine lacks"))?;
        for w in legs_warned {
            if !walk.warnings.contains(&w) {
                walk.warnings.push(w);
            }
        }
        schedule_readings(walk, &readings)?;
        schedule_observations(walk, observed)?;
        walk.take_plan(m, &plan, entries)?;
        self.schedule_adjustments(m, id, adjustments)?;
        let planned = self.walk_mut(id)?;
        // the legs of day t the start state already holds go with the point's filter
        after_the_point(planned)?;
        planned.progress = Progress::Walking;
        Ok(())
    }
}

/// A left-out instance's day kept among its move's, for the `left out:` line of a read whose
/// window holds it; none for an instance with no day (refcore's `count_leftout`). Shared by
/// the projection's walk and fence F5 (`lows.rs`). E §4.3 step 3, L §8.2.
pub(super) fn left_out_day(counted: &mut BTreeMap<String, Vec<Day>>, inst: &Inst) {
    if let Some(day) = inst.day.as_ref().and_then(Dated::day) {
        counted
            .entry(inst.move_id.clone())
            .or_insert_with(Vec::new)
            .push(day);
    }
}

/// The `left out:` lines of the reads from day t through each day of `first` through `last`:
/// for each left-out move, one line per count of its instances dated t through such a day,
/// each move's days sorted, so a read finds its own by halving (refcore's `proj_regs`, read
/// for each day). A balance's read is the window of one day; a `min` over days reads each.
/// Shared by the projection's walk and fence F5. L §5.14.1, §8.2; E §4.3 step 3; P §2.3.
///
/// # Errors
///
/// `ENGINE-INVARIANT` where a window's days can't be taken from a move's.
pub(super) fn left_out_lines(
    counted: &BTreeMap<String, Vec<Day>>,
    (t, (first, last)): (Day, (Day, Day)),
) -> Result<Vec<String>, Stop> {
    let mut lines = Vec::new();
    for (mid, days) in counted {
        let from = days.partition_point(|d| *d < t);
        let Some(earliest) = days.get(from) else {
            continue;
        };
        // the instances through `first`, then one more count after each later day that
        // holds any, through `last`
        let mut through = days.partition_point(|d| *d <= first);
        let to = days.partition_point(|d| *d <= last);
        let later = days
            .get(through..to.max(through))
            .ok_or_else(|| super::plan::invariant("a left-out move's days in a window"))?;
        let mut ends = vec![through];
        for one_day in later.chunk_by(|a, b| a == b) {
            through = through
                .checked_add(one_day.len())
                .ok_or_else(|| super::plan::invariant("a left-out move's count"))?;
            ends.push(through);
        }
        // none where t is past the day, as no day lies in t through it then
        for n in ends.iter().filter_map(|end| end.checked_sub(from)) {
            if n > 0 {
                lines.push(format!("{mid}, {n} instances, first {}", earliest.text()));
            }
        }
    }
    Ok(lines)
}

/// A projection's walk read at a decision's point: on its first day only the decisions after
/// that point are left, since what the day booked before it is in the start (refcore's
/// `proj_walk`). Inside an unordered cycle's run they are its instances whose turn hasn't
/// come, whatever their moves' names, ordered among themselves at an act of their own right
/// after the point. L §5.14.1, §5.14.2; E §4.3 step 1.
fn after_the_point(walk: &mut Walk) -> Result<(), Stop> {
    let Some(p) = &walk.proj else {
        return Ok(());
    };
    let (point, first) = (p.point, walk.start);
    if point <= At::start(first) {
        return Ok(());
    }
    let passed = &walk.passed;
    for ((_, day), insts) in &mut walk.due {
        if *day == first {
            insts.retain(|inst| !passed.contains(&inst.id));
        }
    }
    walk.due.retain(|_, insts| !insts.is_empty());
    let (due, ring) = (&walk.due, &walk.ring);
    if let Some(acts) = walk.agenda.get_mut(&first) {
        let still = |q: &String, day: Day| due.contains_key(&(q.clone(), day));
        acts.retain(|(at, act)| {
            *at > point && matches!(act, Act::Decide(q, day) if !ring.contains(q) && still(q, *day))
        });
    }
    let mut left = ring.iter().map(|q| (q.clone(), first));
    if let Some((q, day)) = left.find(|key| due.contains_key(key)) {
        let next = point.turn(1);
        let next = next.ok_or_else(|| super::plan::invariant("an instance's rank"))?;
        walk.at(next, Act::Decide(q, day));
    }
    Ok(())
}

/// Puts each reading on its day: an opening at the run's start, or before it and before the
/// cut, at the start of the walk; one at another start or end only before the cut (refcore's
/// `prepare`, its readings; a `stated` one at or after the cut changes nothing, so it isn't
/// put on the walk). E §4.2 step 0, L §5.19.
fn schedule_readings(walk: &mut Walk, readings: &[Seen]) -> Result<(), Stop> {
    let (start, end, cut) = (walk.start, walk.end, walk.cut);
    for (rank, seen) in readings.iter().enumerate() {
        let day = &seen.day;
        let first = walk.first_reading.entry(seen.place.clone()).or_insert(*day);
        *first = (*first).min(*day);
        let Some(reading) = &seen.reading else {
            continue;
        };
        let rank = u32::try_from(rank).map_err(|_| super::plan::invariant("a reading's rank"))?;
        let opening = reading.input == "opening";
        if *day < start || *day > end {
            if opening && *day < start && *day < cut {
                walk.at(At::before(start), Act::Read(Box::new(reading.clone())));
            }
            continue;
        }
        let at_start = seen.edge == Edge::Start;
        if !(opening && *day == start && at_start) && *day >= cut {
            continue;
        }
        walk.at(
            reading_point(*day, seen.edge, rank),
            Act::Read(Box::new(reading.clone())),
        );
    }
    Ok(())
}

/// The point of a reading at the start or the end of `day`, `rank` its place among the
/// readings the cut sees (refcore's walk key of a reading). E §4.2 steps 0 and 4.
#[must_use]
pub fn reading_point(day: Day, edge: Edge, rank: u32) -> At {
    let step = match edge {
        Edge::Start => Step::Start,
        Edge::End => Step::End,
    };
    At {
        stratum: 1,
        rank,
        ..At::of(day, step)
    }
}

/// Puts each observed leg dated before the cut on its day, in the day's first batch, ordered
/// by `<id> <leg>` (refcore's `prepare`, its observations; one dated at or after the cut books
/// nothing, so it isn't put on the walk). E §4.2 step 1, L §5.19.
fn schedule_observations(walk: &mut Walk, observed: Vec<WalkObs>) -> Result<(), Stop> {
    let mut texts: BTreeSet<String> = BTreeSet::new();
    for wo in &observed {
        texts.extend(wo.obs.legs.iter().map(|lg| leg_text(&wo.obs.id, &lg.name)));
    }
    walk.obs_texts = texts.into_iter().collect();
    for wo in observed {
        let ix = walk.obs.len();
        for (li, lg) in wo.obs.legs.iter().enumerate() {
            let Some(d) = lg.day.day() else {
                continue;
            };
            if d < walk.start || d > walk.end || d >= walk.cut {
                continue;
            }
            let rank = walk.obs_rank(&leg_text(&wo.obs.id, &lg.name))?;
            let at = At {
                rank,
                ..At::of(d, Step::Observations)
            };
            walk.at(at, Act::Obs(ix, li));
        }
        walk.obs.push(wo);
    }
    Ok(())
}

/// An observed leg's text among a day's observations, `<id> <leg>` (refcore's walk key).
/// E §4.2 step 1.
fn leg_text(id: &str, leg: &str) -> String {
    format!("{id} {leg}")
}

/// An adjustment on the walk, from its day: what it makes of its leg's places and its register
/// lines ([`marks_of`]) (refcore's `sched_adj`). E §5 step 5, L §8.2.
fn schedule_adjustment(
    m: &Reality,
    walk: &mut Walk,
    adj: &Adjustment,
    entries: &mut Entries,
) -> Result<(), Stop> {
    let at = At::before(adj.day.max(walk.start));
    let marks = marks_of(m, adj, at, entries)?;
    for (place, unit, ent) in marks.made {
        walk.at(at, Act::Changed(place, unit, Box::new(ent)));
    }
    walk.list_changes(marks.listed);
    Ok(())
}

/// What an adjustment makes of its leg's places, and what their reads list of it. E §5 step 5.
#[derive(Default)]
struct Marks {
    /// Each place and unit with its entry.
    made: Vec<(String, String, Ent)>,
    /// Each place with the adjustment's day and register line.
    listed: Vec<(String, (Day, EntryId))>,
}

/// What adjustment `adj` makes of its leg's places at `at`, its day's start: `HOLE-CHANGED`
/// when nothing settles it, or its change's refusal, settled or not (tally 2.1.2: L §5.14.3,
/// §8.4); and its remainder, listed by every read of them (refcore's `sched_adj`, `adjread`).
/// E §5 step 5, L §8.2.
fn marks_of(m: &Reality, adj: &Adjustment, at: At, entries: &mut Entries) -> Result<Marks, Stop> {
    let mut marks = Marks::default();
    let ends = [&adj.leg.from, &adj.leg.to].into_iter();
    if let Amount::Refused(err) = &adj.delta {
        for place in ends.filter_map(End::place) {
            let mut ent = Ent::new(at, Change::Bad(err.clone()));
            ent.mv = Some(adj.id.clone());
            marks.made.push((place.to_owned(), ALL.to_owned(), ent));
        }
        return Ok(marks);
    }
    let text = adj.remainder_text(m)?;
    let mut places: Vec<&str> = Vec::new();
    for place in ends.chain(adj.new_ends.iter()).filter_map(End::place) {
        if !places.contains(&place) {
            places.push(place);
        }
    }
    let unit = adj.leg.unit.clone().unwrap_or_else(|| ALL.to_owned());
    for place in places.iter().filter(|_| adj.settled.is_empty()) {
        let mut ent = Ent::new(at, Change::Perm(adj.question()));
        ent.coll = Some(adj.coll.clone());
        marks.made.push(((*place).to_owned(), unit.clone(), ent));
    }
    let Some(text) = text else {
        return Ok(marks);
    };
    for place in places {
        let entry = entries.intern(Entry {
            word: "adjustment",
            text: text.clone(),
            figure: String::new(),
        })?;
        marks.listed.push((place.to_owned(), (adj.day, entry)));
    }
    Ok(marks)
}

impl Engine {
    /// The adjustments of walk `id`'s cut `cut` put on it: one whose move reaches a leg, which
    /// the walk may refuse, is judged when the walk comes to its day; one it doesn't walk to is
    /// as measured. E §5 step 5; L §8 What a result reads.
    fn schedule_adjustments(
        &mut self,
        m: &Reality,
        id: usize,
        adjustments: Vec<Adjustment>,
    ) -> Result<(), Stop> {
        for adj in adjustments {
            let refused = matches!(adj.delta, Amount::Refused(_));
            let walked =
                !refused && adj.day <= m.end && !self.legs_behind(m, &adj.move_id).is_empty();
            if walked {
                // a settlement whose own amount is refused stops the walk before its first
                // day, as it does for a change that reads no leg (E §5 step 5)
                adj.remainder()?;
            }
            let entries = &mut self.entries;
            let walk = self
                .walks
                .get_mut(id)
                .ok_or_else(|| super::plan::invariant("a walk the engine lacks"))?;
            if walked {
                let at = At::before(adj.day.max(walk.start));
                walk.at(at, Act::Change(Box::new(adj)));
            } else {
                schedule_adjustment(m, walk, &adj, entries)?;
            }
        }
        Ok(())
    }

    /// Adjustment `adj` at its day's start in walk `id`: its change refused where the walk has
    /// refused, by the booking it adjusts, a leg one of its states reads; what it then makes of
    /// its leg's places, and their reads' lines of it (refcore's `adjread`). E §5 step 5; L §8
    /// What a result reads.
    ///
    /// # Errors
    ///
    /// A load refusal met at run.
    pub(super) fn book_change(
        &mut self,
        m: &Reality,
        id: usize,
        at: At,
        adj: Adjustment,
    ) -> Result<(), Stop> {
        let ctx = self.walk_ctx(id, None, self.walk(id)?.cut);
        self.push();
        let read = self.change_as_read(m, adj, ctx);
        self.pop_alone();
        let marks = marks_of(m, &read?, at, &mut self.entries)?;
        let walk = self.walk_mut(id)?;
        for (place, unit, ent) in marks.made {
            walk.add(m, &place, &unit, ent)?;
        }
        walk.list_changes(marks.listed);
        Ok(())
    }
}

/// One more instance of a move left out of the run, counted with its first day, for its
/// `left out:` line: the earliest date, or the first instance's hole until a dated one comes
/// (refcore's `note_leftout`). Shared by the walk and fence F5 (`lows.rs`). L §8.2, §2.4
/// Values, E §4.1 step 3.
///
/// # Errors
///
/// `ENGINE-INVARIANT` for a count past what a `u32` holds, or for an instance left out with no
/// day: only an instance refused before its day has none, and its legs fall on the end of
/// time (`refused_places`), so its status is never left out (`status`, `scenario_early`).
pub(super) fn one_more_left_out(
    left_out: &mut BTreeMap<String, (u32, Dated)>,
    inst: &Inst,
) -> Result<(), Stop> {
    let Some(day) = inst.day.clone() else {
        return Err(super::plan::invariant("an instance left out with no day"));
    };
    let entry = left_out
        .entry(inst.move_id.clone())
        .or_insert_with(|| (0, day.clone()));
    entry.0 = entry
        .0
        .checked_add(1)
        .ok_or_else(|| super::plan::invariant("a count of instances"))?;
    if let Dated::Day(d) = day
        && entry.1.day().is_none_or(|first| d < first)
    {
        entry.1 = Dated::Day(d);
    }
    Ok(())
}

/// Each place's last day of its lifespan, as `seen`, a cut in a world, sees it (refcore's
/// `ending`). E §4.2 step 5.
#[must_use]
pub(super) fn endings(m: &Reality, seen: (Day, World)) -> BTreeMap<Day, Vec<String>> {
    let mut out: BTreeMap<Day, Vec<String>> = BTreeMap::new();
    for (_, thing) in m.things.entries().filter(|(_, t)| m.is_place(t)) {
        let Some(end) = m.lifespan(thing, seen).and_then(|sp| sp.end()) else {
            continue;
        };
        let Some(last) = end.previous() else {
            continue;
        };
        out.entry(last)
            .or_insert_with(Vec::new)
            .push(thing.name.clone());
    }
    for names in out.values_mut() {
        names.sort();
    }
    out
}

#[cfg(test)]
mod tests {
    use crate::api::{Asks, Files, Given, Request, run};

    /// The printed lines of ask `ask` over `files`, under the event walk.
    fn answer(files: &[(&str, &str)], ask: &str) -> Vec<String> {
        let given = files
            .iter()
            .map(|(path, text)| Given {
                path: (*path).to_owned(),
                bytes: Some(text.as_bytes().to_vec()),
            })
            .collect();
        let request = Request::new(Asks::Named(vec![ask.to_owned()]));
        run(Files::new(given), &request)
            .expect("an answer")
            .lines()
            .to_vec()
    }

    /// The base of a scenario whose two decisions are dated on its `from` and after it.
    const BASE: &str = r#"model hh
  tally 2
  on 2025-12-31
  start 2025-12-30
  end 2026-01-05

source s "a card"

unit PLN: currency minor 0.01

place konto: accounts PLN lives 2025-01-01..

place world: outside lives 1900-01-01..

input from_day: date

input late_day: date

input top_amt: money PLN

input lift_amt: money PLN

ask q: bal(konto, 2026-01-05)

version v
  cite s
  governs always
  known 2025-12-01
  from_day = 2026-01-01
  late_day = 2026-01-03
  top_amt = 1.00 PLN
  lift_amt = 2.00 PLN
  opening[konto] = 10.00 PLN at 2025-12-30 start
"#;

    const SCENARIO: &str = r"scenario boost over hh
  tally 2
  from 2026-01-01

move top: transfers
  on from_day
  reads konto
  leg cash from world to konto amount min(top_amt, bal(konto))

move lift: transfers
  on late_day
  reads konto
  leg cash from world to konto amount min(lift_amt, bal(konto))

ask q_boost: bal(konto, 2026-01-05) in boost
";

    #[test]
    fn a_scenarios_decision_books_on_its_from_and_after_it() {
        // L §6.4: a move a scenario declares books nothing before its from, and books on the
        // from itself and after it: 10.00 + 1.00 (on the from) + 2.00 (two days after)
        assert_eq!(
            answer(
                &[("model.tally", BASE), ("scen.tally", SCENARIO)],
                "q_boost"
            ),
            ["q_boost: 13.00 PLN", "  world: boost", "  cut 2025-12-31"],
            "both decisions booked"
        );
    }
}
