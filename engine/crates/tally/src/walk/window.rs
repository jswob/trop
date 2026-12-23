//! A cut's plan, kept by its timeline: a walk takes the acts of its own days from it, the main walk's days the whole run's.
//! Spec: E §4.1 (the plan pass: every move's instances at the cut, their status, the movement
//! order that ranks a day's plans, what it hands the walk), §4.2 (a hole movement, a refused
//! one, a decision's day), §4.3 (a projection's walk counts the movements dated t through d,
//! those that depend on its holder left out and counted); L §5.14, §5.19 (the modelled past),
//! §6.4 (a scenario's move books nothing before its `from`), §8.2 (One read set: what decided
//! that a movement doesn't count; `left out:`), §8.4; P §2.3 (a projection walks its window),
//! §3.5 (the memory a walk holds).
//! Twin: engine/tools/refcore/walk.py (`Walk.prepare`, `plan_key`, `sched_leg`, `sched_hole`,
//! `sched_leg_hole`, `sched_refused`, `note_leftout`, `count_leftout`, `note_none`,
//! `dec_hole`), which makes each walk's plan anew.
//! Invariants: a plan is kept once its pass is done, and serves a walk only while every move's
//! list at its cut is still the one it was made from; one function puts an instance's acts on a
//! walk's days, whichever walk it is, and an instance a walk doesn't visit has none there; a
//! plan holds what is the same for every walk of its cut and moves left out, and what differs
//! (a main walk or a projection's, its days) is asked of the walk that reads it; a walk never
//! changes a plan.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use super::agenda::{Act, Mv, Planned, endings, left_out_day, one_more_left_out};
use super::instance::{Amount, Dated, End, Exists, Inst, LegVal, Order, Status};
use super::plan::{invariant, scenario_from};
use super::point::{At, Step};
use super::state::{ALL, Walk};
use super::tuples::Law;
use crate::base::{Code, Load};
use crate::eval::{Collected, Engine, Entries, Entry};
use crate::model::{KeyVal, MoveInfo, Reality, Value, World};
use crate::syntax::Stop;
use crate::time::Day;

/// The places a decision instance whose day is a hole makes holes, or none for every place
/// (refcore's `dec_hole`). E §4.2 Holes in the walk.
type HolePlaces = Option<BTreeSet<String>>;

/// What names a plan in its timeline: its cut, and the moves its projection leaves out, none
/// for a main walk's. E §4.1, §4.3.
type PlanKey = (Day, BTreeSet<String>);

/// The plans a timeline keeps, for as long as it keeps the lists they name: a plan holds an
/// instance by its place in its move's list, so the lists, kept for each cut read, outweigh it.
/// E §3.3, §4.1; P §3.5.
pub(crate) type CutPlans = BTreeMap<PlanKey, Rc<CutPlan>>;

/// What the plan pass at one cut, with some moves left out, hands every walk of it. E §4.1.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct CutPlan {
    /// Each move's list it was made from, the moves by id.
    lists: Vec<Rc<Vec<Inst>>>,
    /// The moves left out: those that depend on the projection's holder (L §5.14.1).
    without: BTreeSet<String>,
    /// Every plan instance of the cut, the left-out moves' among them, in the movement order.
    plans: Vec<Planned>,
    /// Every decision instance of the cut, in the movement order: with `plans`, the ranks of
    /// the day's plans.
    decided: Vec<Planned>,
    /// The decision moves not left out, by id.
    decisions: Vec<DecisionMove>,
    /// The refused and the hole instances, by their place in `plans`: each acts from a walk's
    /// start where its day is before it or not known.
    standing: Vec<usize>,
    /// The instances that put a register mark on their day, by their place in `plans`.
    marks: Vec<usize>,
    /// The places, each with its unit, where what decided a plan instance doesn't exist joins
    /// the read set, by its id: the instances of a key a list names twice share one.
    absent_at: BTreeMap<String, Vec<(String, String)>>,
    /// The places the legs of a decision's instance name where its day is a hole, early or
    /// decided by a pin or an assumption, by its id.
    hole_places: BTreeMap<String, HolePlaces>,
    /// The uncertain instances no observation fulfils, by their place in `plans`.
    uncertain: Vec<usize>,
    /// The modelled-past instances, by their place in `plans`.
    modelled: Vec<usize>,
    /// What decided that a movement doesn't count, by each place its legs name.
    uncounted: BTreeMap<String, Vec<Uncounted>>,
    /// The plan instances left out of the run.
    left_out: LeftOut,
    /// The decision instances left out of the run, which a main walk alone lists.
    decisions_out: LeftOut,
    /// The days of the left-out moves' instances, per move, sorted (L §8.2 `left out:`).
    counted: BTreeMap<String, Vec<Day>>,
    /// The places whose lifespan ends on each day, by its last day (E §9 item 6).
    endings: BTreeMap<Day, Vec<String>>,
}

/// A decision move of a plan. E §4.2 step 3.
#[derive(Debug, Clone, PartialEq, Eq)]
struct DecisionMove {
    /// Its id.
    move_id: String,
    /// Its stratum.
    stratum: u32,
    /// Its place among the cut's decision moves by id, the left-out ones counted.
    rank: u32,
    /// The `from` of the scenario that declares it (L §6.4).
    from: Option<Day>,
    /// Its instances, in the movement order.
    list: Rc<Vec<Inst>>,
}

/// The point at which the instances of move `mv` dated `day` act in a walk of `world`: with
/// the day's plans, or a decision at its stratum, then its place among the world's decision
/// moves by id, a [`DecisionMove`]'s `rank`. E §4.2 steps 2 and 3.
///
/// # Errors
///
/// `ENGINE-INVARIANT` for more moves than a rank counts.
pub(super) fn acts_at(m: &Reality, world: World, mv: &MoveInfo, day: Day) -> Result<At, Stop> {
    if !mv.decision {
        return Ok(At::of(day, Step::Plans));
    }
    let moves = m.moves_in(world);
    let before = moves
        .iter()
        .filter(|other| other.decision)
        .take_while(|other| other.id != mv.id)
        .count();
    Ok(At {
        stratum: mv.stratum,
        rank: u32::try_from(before).map_err(|_| invariant("a move's rank"))?,
        ..At::of(day, Step::Decisions)
    })
}

/// The instances left out of the run, for the `left out:` lines (refcore's `note_leftout`).
/// L §8.2.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct LeftOut {
    /// Per move: how many, and the first day, a hole until a dated one comes.
    moves: BTreeMap<String, (u32, Dated)>,
    /// The moves that touch each place.
    at: BTreeMap<String, BTreeSet<String>>,
}

impl LeftOut {
    /// One more instance left out, at the places its legs name and at `places`. E §4.1 step
    /// 3, L §8.2.
    ///
    /// # Errors
    ///
    /// As [`one_more_left_out`].
    fn add(&mut self, inst: &Inst, places: Option<&BTreeSet<String>>) -> Result<(), Stop> {
        one_more_left_out(&mut self.moves, inst)?;
        let legs = inst.legs.iter().flat_map(leg_places);
        let named = places.into_iter().flatten().map(String::as_str);
        for place in legs.chain(named) {
            self.at
                .entry(place.to_owned())
                .or_insert_with(BTreeSet::new)
                .insert(inst.move_id.clone());
        }
        Ok(())
    }
}

/// How a movement doesn't count where a read of its place reaches (L §8.2 One read set, E
/// §4.2). A pin or an assumption can move its day out of the read's days.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Noted {
    /// On no day: left out.
    Never,
    /// On no day of a main walk: a decision dated before its scenario's `from`.
    Early,
    /// Its leg's day: a read whose days leave it out lists it.
    Out(Day),
    /// The day of a refused or a hole movement: only a projection planned to an earlier day
    /// lists it, where the read's days leave it out.
    Stopped(Day),
    /// It doesn't exist from this day: a read whose days reach it lists it (S4 on #241).
    From(Day),
}

/// The movements at one place that don't count for one reason: what decided them and the days
/// that say which reads list it ([`Noted`]). L §8.2 One read set.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Uncounted {
    /// What decided them ([`Collected::deciding`]).
    read: Collected,
    /// Whether one counts on no day.
    never: bool,
    /// Whether one counts on no day of a main walk.
    early: bool,
    /// The first and the last of the days noted [`Noted::Out`].
    out: Option<(Day, Day)>,
    /// The days noted [`Noted::Stopped`], sorted.
    stopped: Vec<Day>,
    /// The days noted [`Noted::From`], sorted.
    absent: Vec<Day>,
}

/// The walk that reads what a plan noted: its first day, and for a projection's walk the day
/// its first plan pass planned through; none for a main walk. E §4.3.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Reader {
    /// Its first day.
    pub(super) start: Day,
    /// The day its first plan pass planned through, for a projection's walk.
    pub(super) planned: Option<Day>,
}

impl Uncounted {
    /// Nothing noted yet for what `read` decided. L §8.2.
    fn new(read: Collected) -> Uncounted {
        Uncounted {
            read,
            never: false,
            early: false,
            out: None,
            stopped: Vec::new(),
            absent: Vec::new(),
        }
    }

    /// One more movement, as `noted` says. L §8.2.
    fn add(&mut self, noted: Noted) {
        match noted {
            Noted::Never => self.never = true,
            Noted::Early => self.early = true,
            Noted::Out(d) => {
                self.out = Some(
                    self.out
                        .map_or((d, d), |(first, last)| (first.min(d), last.max(d))),
                );
            }
            Noted::Stopped(d) => self.stopped.push(d),
            Noted::From(d) => self.absent.push(d),
        }
    }

    /// Whether a read by `reader` over the days `first` to `last` lists what decided them.
    /// L §8.2 One read set (P35, S4 on #241), E §4.2.
    fn met(&self, (first, last): (Day, Day), reader: Reader) -> bool {
        self.never
            || (self.early && reader.planned.is_none())
            || self.out.is_some_and(|(a, b)| a < first || b > last)
            || reader
                .planned
                .is_some_and(|planned| self.stopped_met((first, last), planned))
            || self
                .absent
                .get(self.absent.partition_point(|d| *d < reader.start))
                .is_some_and(|d| *d <= last)
    }

    /// Whether a refused movement or a hole, dated after day `planned`, the last a projection's
    /// walk was planned through, is dated outside the days `first` to `last`. L §8.2 One read
    /// set, E §4.3 step 2.
    fn stopped_met(&self, (first, last): (Day, Day), planned: Day) -> bool {
        let past = self.stopped.partition_point(|d| *d <= planned);
        match (self.stopped.get(past), self.stopped.last()) {
            (Some(next), Some(latest)) => *next < first || *latest > last,
            _ => false,
        }
    }
}

impl CutPlan {
    /// Whether the plan leaves out the movements of move `move_id`: they depend on the
    /// projection's holder (L §5.14.1). E §4.3 step 3.
    fn leaves_out(&self, move_id: &str) -> bool {
        self.without.contains(move_id)
    }

    /// The plan instance `mv` names, where its move's list holds it. E §4.1.
    pub(super) fn planned(&self, mv: Mv) -> Option<&Planned> {
        self.plans.get(mv.0)
    }

    /// The places whose lifespan ends on each day. E §4.2 step 5.
    pub(super) fn endings(&self) -> &BTreeMap<Day, Vec<String>> {
        &self.endings
    }

    /// The days of the left-out moves' instances, per move, sorted. L §8.2, E §4.3 step 3.
    pub(crate) fn counted(&self) -> &BTreeMap<String, Vec<Day>> {
        &self.counted
    }

    /// The uncertain instances no observation fulfils. E §4.1 step 3.
    pub(super) fn uncertain(&self) -> Vec<&Inst> {
        self.insts_at(&self.uncertain)
    }

    /// The modelled-past instances. E §4.1 step 3, §6.2.
    pub(super) fn modelled(&self) -> Vec<&Inst> {
        self.insts_at(&self.modelled)
    }

    /// The plan instances at the places `at` of the movement order. E §4.1.
    fn insts_at(&self, at: &[usize]) -> Vec<&Inst> {
        at.iter()
            .filter_map(|ix| self.plans.get(*ix).and_then(Planned::inst))
            .collect()
    }

    /// The rank of movement order `order` among the cut's, each term typed (refcore's walk key
    /// compares `plan_key`): twice its place plus one for one of them, twice the place it
    /// would take otherwise. Of several refusals at one place on one day, the first in this
    /// order is the one its reads print (tally 2.1.6). E §4.1, §4.2.
    ///
    /// # Errors
    ///
    /// `ENGINE-INVARIANT` past two billion movements.
    pub(super) fn rank(&self, order: &Order) -> Result<u32, Stop> {
        let mut at: usize = 0;
        let mut found = false;
        for sorted in [&self.plans, &self.decided] {
            let before = sorted.partition_point(|p| p.order() < Some(order));
            found = found || sorted.get(before).and_then(Planned::order) == Some(order);
            at = at
                .checked_add(before)
                .ok_or_else(|| invariant("a movement's rank"))?;
        }
        let twice = u32::try_from(at)
            .map_err(|_| invariant("a movement's rank"))?
            .checked_mul(2)
            .ok_or_else(|| invariant("a movement's rank"))?;
        if !found {
            return Ok(twice);
        }
        twice
            .checked_add(1)
            .ok_or_else(|| invariant("a movement's rank"))
    }

    /// The point of plan instance `inst`'s acts on day `day`: among the day's plans, at its
    /// rank. E §4.1, §4.2 step 2.
    ///
    /// # Errors
    ///
    /// As [`CutPlan::rank`].
    fn point(&self, inst: &Inst, day: Day) -> Result<At, Stop> {
        Ok(At {
            rank: self.rank(&inst.order)?,
            ..At::of(day, Step::Plans)
        })
    }

    /// The instance named `id` that a walk of this plan books, holes or refuses: for a
    /// projection's walk, one it plans through day `through`. E §4.1 step 3, §4.3 step 2.
    pub(super) fn booked(&self, id: &str, through: Option<Day>) -> Option<&Inst> {
        let insts = self.plans.iter().filter_map(Planned::inst);
        for inst in insts.filter(|i| i.id == id) {
            if self.leaves_out(&inst.move_id) || through.is_some_and(|last| past(inst, last)) {
                continue;
            }
            match inst.status {
                Status::Refused | Status::Hole | Status::Past | Status::Plan => return Some(inst),
                Status::Open
                | Status::None
                | Status::LeftOut
                | Status::Decision
                | Status::Uncertain
                | Status::Modelled => {}
            }
        }
        None
    }

    /// What decided that a movement at `place` doesn't count in a read by `reader` over the
    /// days `first` to `last`: each one on a day outside them or on none, and each that
    /// doesn't exist from one of the walk's days on or before `last` (P35, S4 on #241).
    /// L §8.2 One read set, E §4.2.
    pub(super) fn uncounted_in(
        &self,
        place: &str,
        window: (Day, Day),
        reader: Reader,
    ) -> Collected {
        let mut out = Collected::default();
        for one in self.uncounted.get(place).into_iter().flatten() {
            if one.met(window, reader) {
                out.merge(&one.read);
            }
        }
        out
    }

    /// The moves left out of the run that touch `place`, each with how many instances and the
    /// first day: a main walk's with its decisions. L §8.2 `left out:`, E §4.1 step 3.
    ///
    /// # Errors
    ///
    /// `ENGINE-INVARIANT` for a move at a place with no count.
    pub(super) fn left_out_at(
        &self,
        place: &str,
        reader: Reader,
    ) -> Result<Vec<(&str, u32, &Dated)>, Stop> {
        let decisions = reader.planned.is_none().then_some(&self.decisions_out);
        let mut out = Vec::new();
        for held in [Some(&self.left_out), decisions].into_iter().flatten() {
            for mid in held.at.get(place).into_iter().flatten() {
                let (n, first) = held
                    .moves
                    .get(mid)
                    .ok_or_else(|| invariant("a move left out with no count"))?;
                out.push((mid.as_str(), *n, first));
            }
        }
        Ok(out)
    }

    /// Keeps `read`'s deciding entries at `places` as `noted` says they join a read, none kept
    /// where it has none (P35 on #241). L §8.2.
    fn note(&mut self, places: &[&str], noted: Noted, read: &Collected) {
        if !read.decides() {
            return;
        }
        let deciding = read.deciding();
        for place in places {
            let held = self
                .uncounted
                .entry((*place).to_owned())
                .or_insert_with(Vec::new);
            if let Some(one) = held.iter_mut().find(|u| u.read == deciding) {
                one.add(noted);
                continue;
            }
            let mut one = Uncounted::new(deciding.clone());
            one.add(noted);
            held.push(one);
        }
    }

    /// Plan instance `inst`, at place `ix` of the movement order: what every walk of the plan
    /// reads of it, whatever its days, and where a walk finds it (refcore's `prepare`, its
    /// plans). E §4.1 step 3, §4.3 step 3; L §8.2.
    ///
    /// # Errors
    ///
    /// As [`one_more_left_out`].
    fn add_plan(&mut self, ix: usize, inst: &Inst) -> Result<(), Stop> {
        if self.leaves_out(&inst.move_id) {
            if inst.status != Status::None {
                left_out_day(&mut self.counted, inst);
            }
            return Ok(());
        }
        match inst.status {
            Status::LeftOut => {
                for lg in &inst.legs {
                    self.note(&leg_places(lg), Noted::Never, &inst.day_coll);
                }
                self.left_out.add(inst, None)?;
            }
            Status::None => self.add_absent(ix, inst)?,
            Status::Modelled => {
                self.note_legs(inst, Noted::Out);
                self.modelled.push(ix);
                // where nothing fulfils it, it marks its places `open` on its day (L §5.19)
                if inst.obs.is_empty() && inst.legs.iter().any(|lg| !leg_places(lg).is_empty()) {
                    self.marks.push(ix);
                }
            }
            Status::Uncertain => self.uncertain.push(ix),
            Status::Refused | Status::Hole => {
                if known_day(inst).is_some() {
                    self.note_legs(inst, Noted::Stopped);
                }
                self.standing.push(ix);
            }
            // a read whose span leaves a leg's day out doesn't count it (221.1)
            Status::Past | Status::Plan => self.note_legs(inst, Noted::Out),
            Status::Decision | Status::Open => {}
        }
        Ok(())
    }

    /// What decided instance `inst`'s legs don't count where a read leaves their day out, kept
    /// at each place they name, each leg on its day as `noted` keeps it (a hole day holes the
    /// read itself), with what its day read (refcore's `sched_leg`, `later_by_place`). The
    /// leg's own day, never the instance's: an instance refused before it has a day has its
    /// legs at the end of time, and where a row stands in for it, every read of their places
    /// lists what decided it (held under #262). L §8.2 One read set (221.1, N1, B3 and P35 on
    /// #241).
    fn note_legs(&mut self, inst: &Inst, noted: fn(Day) -> Noted) {
        for lg in &inst.legs {
            if let Some(day) = lg.day.day() {
                self.note(&leg_places(lg), noted(day), &inst.day_coll);
            }
        }
    }

    /// Instance `inst`, which doesn't exist (a false `when` or key `where`): it books nothing,
    /// but the reads that decided it join the read set of a balance of each place its legs
    /// give, from its day: one whose days reach it, whatever the line's form (refcore's
    /// `note_none`; P35, S4 on #241). L §8.2 One read set (tally 2.1.7 R7, T's SR-8).
    ///
    /// # Errors
    ///
    /// As [`CutPlan::absent_places`].
    fn add_absent(&mut self, ix: usize, inst: &Inst) -> Result<(), Stop> {
        let Some(day) = known_day(inst) else {
            return Ok(());
        };
        let places = self.absent_places(inst)?.clone();
        let named: Vec<&str> = places.iter().map(|(p, _)| p.as_str()).collect();
        self.note(&named, Noted::From(day), &inst.coll);
        if !named.is_empty() {
            self.marks.push(ix);
        }
        Ok(())
    }

    /// The places, each with its unit, that instance `inst`, which doesn't exist, marks.
    /// L §8.2 One read set.
    ///
    /// # Errors
    ///
    /// `ENGINE-INVARIANT` where the plan pass read none for it.
    fn absent_places(&self, inst: &Inst) -> Result<&Vec<(String, String)>, Stop> {
        let read = self.absent_at.get(&inst.id);
        read.ok_or_else(|| invariant("an instance that doesn't exist with no places read"))
    }

    /// The instances of decision move `mv`, not left out: what decided that one doesn't count,
    /// and those left out of the run, dated outside it or before the scenario's `from`
    /// (refcore's `prepare`, its decisions). E §4.1 step 3; L §6.4, §8.2 (N1 on #241).
    ///
    /// # Errors
    ///
    /// As [`one_more_left_out`].
    fn add_decisions(&mut self, m: &Reality, mv: &DecisionMove) -> Result<(), Stop> {
        for inst in mv.list.iter().filter(|i| i.exists != Exists::No) {
            let Some(day) = known_day(inst) else {
                continue;
            };
            let places = self.hole_places.get(&inst.id).cloned().flatten();
            let named: Vec<&str> = places.iter().flatten().map(String::as_str).collect();
            if mv.from.is_some_and(|from| day < from) {
                // a scenario's move books nothing before its from (L §6.4): left out, at the
                // places its legs name
                self.note(&named, Noted::Early, &inst.day_coll);
                self.decisions_out.add(inst, places.as_ref())?;
                continue;
            }
            self.note(&named, Noted::Out(day), &inst.day_coll);
            if day < m.start || day > m.end {
                self.decisions_out.add(inst, None)?;
            }
        }
        Ok(())
    }

    /// The instances `list` of a decision move left out, each counted on its day, one that
    /// doesn't exist among them (refcore's `prepare`, its decisions). E §4.3 step 3, L §8.2.
    fn count_decisions(&mut self, list: &[Inst]) {
        for inst in list {
            left_out_day(&mut self.counted, inst);
        }
    }

    /// Every list of days sorted, so a read finds its window's by halving. L §8.2.
    fn sort_days(&mut self) {
        for days in self.counted.values_mut() {
            days.sort();
        }
        for one in self.uncounted.values_mut().flatten() {
            one.stopped.sort();
            one.absent.sort();
        }
    }

    /// The plan instances with an act on a walk's days from `start` through `through`, by
    /// their place in the movement order: those dated on one of them; the refused and the
    /// holes dated before them or on no known day, which act from the walk's start; and the
    /// first mark after them, so a walk knows that a day is still to come. E §4.2, §4.3 step 2;
    /// P §2.2, §2.3.
    fn acting(&self, (start, through): (Day, Day)) -> BTreeSet<usize> {
        let plans = &self.plans;
        let first = plans.partition_point(|p| dated_before(p.order(), start));
        let end = plans.partition_point(|p| dated_by(p.order(), through));
        let undated = plans.partition_point(|p| p.order().and_then(Order::day).is_some());
        let mut acting: BTreeSet<usize> = (first..end).collect();
        let before = self.standing.partition_point(|ix| *ix < first);
        let after = self.standing.partition_point(|ix| *ix < undated);
        acting.extend(self.standing.iter().take(before));
        acting.extend(self.standing.iter().skip(after));
        let later = self.marks.partition_point(|ix| *ix < end);
        acting.extend(self.marks.get(later));
        acting
    }
}

impl Engine {
    /// The plan of cut `cut` in world `world` for a walk that leaves the moves `without` out:
    /// the one the timeline keeps while every move's list is still the one it was made from,
    /// else a new one, kept once its pass is done. A list still being made, or answered since,
    /// is another list, so a plan made in between serves no later walk (refcore's `prepare`
    /// makes it for each walk). E §4.1, §4.3, P §2.3.
    ///
    /// # Errors
    ///
    /// The refusals the plan pass meets; `Deep` while a cell it needs waits on the work stack.
    pub(super) fn cut_plan(
        &mut self,
        m: &Reality,
        seen: (Day, World),
        without: BTreeSet<String>,
    ) -> Result<Rc<CutPlan>, Stop> {
        let key = (seen.0, without);
        if let Some(kept) = self.cut_plans.get(&key).map(Rc::clone)
            && self.lists_stand(m, seen, &kept)?
        {
            return Ok(kept);
        }
        let plan = Rc::new(self.make_cut_plan(m, seen, &key.1)?);
        self.cut_plans.insert(key, Rc::clone(&plan));
        Ok(plan)
    }

    /// Whether every move's list at the cut is still the one `kept` was made from, the same
    /// list and not a like one. E §4.1.
    ///
    /// # Errors
    ///
    /// As [`Engine::move_instances`].
    fn lists_stand(
        &mut self,
        m: &Reality,
        (cut, world): (Day, World),
        kept: &CutPlan,
    ) -> Result<bool, Stop> {
        let moves = m.moves_in(world);
        if moves.len() != kept.lists.len() {
            return Ok(false);
        }
        for (mv, list) in moves.into_iter().zip(&kept.lists) {
            if !Rc::ptr_eq(&self.move_instances(m, mv, cut)?, list) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// The plan [`Engine::cut_plan`] keeps: every move's instances in the movement order, and
    /// what each hands the walks (refcore's `prepare`). E §4.1.
    ///
    /// # Errors
    ///
    /// As [`Engine::cut_plan`].
    fn make_cut_plan(
        &mut self,
        m: &Reality,
        (cut, world): (Day, World),
        without: &BTreeSet<String>,
    ) -> Result<CutPlan, Stop> {
        let mut plan = CutPlan {
            without: without.clone(),
            endings: endings(m, (cut, world)),
            ..CutPlan::default()
        };
        let mut rank: u32 = 0;
        for mv in m.moves_in(world) {
            // the list the plan pass keeps, shared, never copied (P §3.5)
            let list = self.move_instances(m, mv, cut)?;
            let every = (0..list.len()).map(|ix| Planned::new(&list, ix));
            if mv.decision {
                plan.decided.extend(every);
                if plan.leaves_out(&mv.id) {
                    plan.count_decisions(&list);
                } else {
                    let read = self.hole_days(m, mv, &list, cut)?;
                    plan.hole_places.extend(read);
                    plan.decisions.push(DecisionMove {
                        move_id: mv.id.clone(),
                        stratum: mv.stratum,
                        rank,
                        from: scenario_from(m, &mv.id),
                        list: Rc::clone(&list),
                    });
                }
                rank = rank
                    .checked_add(1)
                    .ok_or_else(|| invariant("a move's rank"))?;
            } else {
                for inst in list.iter().filter(|i| i.status == Status::None) {
                    let places = self.decided_places(m, mv, inst, cut)?;
                    plan.absent_at.insert(inst.id.clone(), places);
                }
                plan.plans.extend(every);
            }
            plan.lists.push(list);
        }
        plan.plans.sort_by(|a, b| a.order().cmp(&b.order()));
        plan.decided.sort_by(|a, b| a.order().cmp(&b.order()));
        let plans = core::mem::take(&mut plan.plans);
        for (ix, planned) in plans.iter().enumerate() {
            let inst = planned
                .inst()
                .ok_or_else(|| invariant("a plan instance its list lacks"))?;
            plan.add_plan(ix, inst)?;
        }
        plan.plans = plans;
        let decisions = core::mem::take(&mut plan.decisions);
        for mv in &decisions {
            plan.add_decisions(m, mv)?;
        }
        plan.decisions = decisions;
        plan.sort_days();
        Ok(plan)
    }

    /// The decision instances of `insts` whose day is a hole, early or decided by a pin or an
    /// assumption, each with the places its legs name (refcore's `prepare`, its decisions).
    /// E §4.2 Holes in the walk, L §5.14.
    fn hole_days(
        &mut self,
        m: &Reality,
        mv: &MoveInfo,
        insts: &[Inst],
        cut: Day,
    ) -> Result<Vec<(String, HolePlaces)>, Stop> {
        let mut out = Vec::new();
        let from = scenario_from(m, &mv.id);
        for inst in insts {
            // a day before its scenario's from: left out, listed at the places its legs name
            // as a move's instance is (L §6.4 l.1867, §8.2)
            let early = matches!((&inst.day, from), (Some(Dated::Day(d)), Some(f)) if *d < f);
            // a day a pin or an assumption decided: a read its span leaves out lists them at
            // the places its legs name (L §8.2 One read set; N1 on #241)
            let decided = inst.day_coll.decides();
            if inst.exists != Exists::No
                && (early || decided || matches!(inst.day, Some(Dated::Hole(_))))
            {
                out.push((inst.id.clone(), self.hole_places(m, mv, inst, cut)?));
            }
        }
        Ok(out)
    }

    /// The places the legs of decision instance `inst`, whose day is a hole, name, read at the
    /// cut and at its law date as its day is: each a hole from the walk's start, the others
    /// standing; a leg whose place is itself a hole books nothing known. None where they can't
    /// be read here: a key the hole left unbound, a place that is refused or no thing, one read
    /// at a law date that is a hole (refcore's `dec_hole`, which reads them at no law date).
    /// E §4.2 Holes in the walk, L §5.14, §4.3.
    fn hole_places(
        &mut self,
        m: &Reality,
        mv: &MoveInfo,
        inst: &Inst,
        cut: Day,
    ) -> Result<HolePlaces, Stop> {
        if mv.decl.binds.iter().any(|b| inst.env.get(&b.var).is_none()) {
            return Ok(None);
        }
        let ctx = self.timeline_ctx(inst.law.day(), cut);
        let mut places = BTreeSet::new();
        for leg in &mv.decl.legs {
            for end in [&leg.from, &leg.to] {
                let read = match self.read_or_refused(m, end, &inst.env, ctx) {
                    Err(Stop::Refused(r))
                        if matches!(inst.law, Law::Hole(_))
                            && r.code() == Code::Load(Load::LawDate) =>
                    {
                        return Ok(None);
                    }
                    read => read?,
                };
                match read {
                    Some(Value::Key(KeyVal::Thing(p))) => {
                        places.insert(p);
                    }
                    Some(Value::Hole(_)) => {}
                    Some(_) | None => return Ok(None),
                }
            }
        }
        Ok(Some(places))
    }
}

impl Walk {
    /// Takes plan `plan` as the walk's: the acts of its instances on the walk's days, from its
    /// first through the last it plans, put on its agenda, the plans' in the movement order,
    /// then the decisions' by move (refcore's `prepare`). E §4.1, §4.2, §4.3 step 2.
    ///
    /// # Errors
    ///
    /// `ENGINE-INVARIANT` for an instance its plan lacks.
    pub(super) fn take_plan(
        &mut self,
        m: &Reality,
        plan: &Rc<CutPlan>,
        entries: &mut Entries,
    ) -> Result<(), Stop> {
        self.plan = Rc::clone(plan);
        self.noted_past = self.proj.is_some().then(|| self.plans_through());
        for ix in plan.acting((self.start, self.plans_through())) {
            let inst = plan
                .planned(Mv(ix))
                .and_then(Planned::inst)
                .ok_or_else(|| invariant("a plan instance its list lacks"))?;
            if !plan.leaves_out(&inst.move_id) {
                self.put_plan((m, plan), (Mv(ix), inst), entries)?;
            }
        }
        for mv in &plan.decisions {
            self.put_decisions(plan, mv)?;
        }
        Ok(())
    }

    /// Plan instance `inst`'s acts on the walk's days, by its status: refused, a hole,
    /// modelled past, absent or booked, each at its rank in the typed movement order
    /// (refcore's `prepare`, its plans; tally 2.1.6, #57); a projection books none dated after
    /// the last day it plans. E §4.1 step 3, §4.2, §4.3 step 2.
    fn put_plan(
        &mut self,
        (m, plan): (&Reality, &CutPlan),
        (mv, inst): (Mv, &Inst),
        entries: &mut Entries,
    ) -> Result<(), Stop> {
        let outside = self.proj.is_some() && past(inst, self.plans_through());
        match inst.status {
            Status::None => self.put_absent(plan, inst),
            Status::Modelled => self.put_open(plan, inst, entries),
            Status::Refused if !outside => self.put_refused(plan, mv, inst),
            Status::Hole if !outside => self.put_hole((m, plan), mv, inst),
            Status::Past | Status::Plan if !outside => self.put_legs((m, plan), mv, inst),
            Status::Refused
            | Status::Hole
            | Status::Past
            | Status::Plan
            | Status::LeftOut
            | Status::Uncertain
            | Status::Decision
            | Status::Open => Ok(()),
        }
    }

    /// The marks of an instance that doesn't exist, from its day at the places its legs give
    /// (refcore's `note_none`, its `decided` act). L §8.2 One read set (tally 2.1.7 R7, T's
    /// SR-8).
    fn put_absent(&mut self, plan: &CutPlan, inst: &Inst) -> Result<(), Stop> {
        let Some(day) = known_day(inst).filter(|d| *d >= self.start) else {
            return Ok(());
        };
        let at = plan.point(inst, day)?;
        for (place, unit) in plan.absent_places(inst)? {
            let act = Act::Mark(place.clone(), unit.clone(), None, inst.coll.clone());
            self.at(at, act);
        }
        Ok(())
    }

    /// A modelled-past instance nothing fulfils marks its places `open` from its day (refcore's
    /// `prepare`, its modelled plans; its `same_observed` clause serves a joint model's lines,
    /// M5c). E §4.1 step 3, L §5.19, §6.1.
    fn put_open(&mut self, plan: &CutPlan, inst: &Inst, entries: &mut Entries) -> Result<(), Stop> {
        let Some(day) = known_day(inst).filter(|d| *d >= self.start) else {
            return Ok(());
        };
        if !inst.obs.is_empty() {
            return Ok(());
        }
        let at = plan.point(inst, day)?;
        for lg in &inst.legs {
            let unit = lg.unit.clone().unwrap_or_else(|| ALL.to_owned());
            for place in leg_places(lg) {
                let entry = entries.intern(Entry {
                    word: "open",
                    text: inst.id.clone(),
                    figure: String::new(),
                })?;
                let coll = inst.coll.clone();
                self.at(
                    at,
                    Act::Mark(place.to_owned(), unit.clone(), Some(entry), coll),
                );
            }
        }
        Ok(())
    }

    /// A refused instance refuses the places its legs give from its day, and every place where
    /// a leg's place can't be read (refcore's `sched_refused`; L §8.4). E §4.2 step 5.
    fn put_refused(&mut self, plan: &CutPlan, mv: Mv, inst: &Inst) -> Result<(), Stop> {
        let day = known_day(inst).map_or(self.start, |d| d.max(self.start));
        let whole = inst
            .legs
            .iter()
            .all(|lg| lg.from.place().is_some() && lg.to.place().is_some());
        let err = inst
            .err
            .clone()
            .ok_or_else(|| invariant("a refused instance with no refusal"))?;
        if !whole || inst.legs.is_empty() {
            self.at(At::before(day), Act::GlobalBad(err));
            return Ok(());
        }
        let at = plan.point(inst, day)?;
        for leg in 0..inst.legs.len() {
            self.at(at, Act::LegBad(mv, leg, err.clone()));
        }
        Ok(())
    }

    /// A hole instance's legs: from the walk's start where its day is the hole, every place's
    /// where it has no leg; else on its day, then its attributes where any reaches a leg
    /// (refcore's `sched_hole`, `sched_leg_hole`). E §4.2 Holes in the walk.
    fn put_hole(
        &mut self,
        (m, plan): (&Reality, &CutPlan),
        mv: Mv,
        inst: &Inst,
    ) -> Result<(), Stop> {
        if let Some(Dated::Hole(h)) = &inst.day {
            let at = At::before(self.start);
            for leg in 0..inst.legs.len() {
                self.at(at, Act::Perm(mv, leg, h.clone()));
            }
            if inst.legs.is_empty() {
                self.at(at, Act::GlobalHole(h.clone()));
            }
            return Ok(());
        }
        let unknown = match &inst.exists {
            Exists::Unknown(h) => Some(h.clone()),
            Exists::Yes | Exists::No => None,
        };
        let day = known_day(inst).map_or(self.start, |d| d.max(self.start));
        let at = plan.point(inst, day)?;
        for (leg, lg) in inst.legs.iter().enumerate() {
            // a leg of amount 0 of a movement that exists books nothing on any day (L §5.14;
            // refcore's `sched_leg_hole`; #214)
            if unknown.is_none() && zero_leg(lg) {
                continue;
            }
            self.at(at, Act::LegHole(mv, leg, unknown.clone()));
        }
        // a refusal reaches an attribute where a hole does too (L §8 What an operation decides)
        if m.graph.leg_attrs.contains_key(&inst.move_id) {
            self.at(at, Act::Attrs(mv));
        }
        Ok(())
    }

    /// A booked instance's legs on its day, a known one, where the walk reaches it, then its
    /// attributes where any reaches a leg; before the walk's start they are in the state a
    /// projection's walk starts from (refcore's `sched_leg`). E §4.2 step 2, §4.3 step 1;
    /// L §8 What a result reads.
    fn put_legs(
        &mut self,
        (m, plan): (&Reality, &CutPlan),
        mv: Mv,
        inst: &Inst,
    ) -> Result<(), Stop> {
        let Some(day) = known_day(inst).filter(|d| *d >= self.start) else {
            return Ok(());
        };
        let at = plan.point(inst, day)?;
        for leg in 0..inst.legs.len() {
            self.at(at, Act::Leg(mv, leg));
        }
        if m.graph.leg_attrs.contains_key(&inst.move_id) {
            self.at(at, Act::Attrs(mv));
        }
        Ok(())
    }

    /// Decision move `mv`'s instances on the walk's days, each on its day at the move's
    /// stratum, and those with no known day from the walk's start (refcore's `prepare`, its
    /// decisions). E §4.2 step 3, Holes in the walk.
    fn put_decisions(&mut self, plan: &CutPlan, mv: &DecisionMove) -> Result<(), Stop> {
        let through = self.plans_through();
        let list = &mv.list;
        let first = list.partition_point(|i| dated_before(Some(&i.order), self.start));
        let end = list.partition_point(|i| dated_by(Some(&i.order), through));
        let dated = list.partition_point(|i| i.order.day().is_some());
        let undated = list.iter().skip(dated);
        let due = list.iter().take(end).skip(first);
        for inst in due.chain(undated).filter(|i| i.exists != Exists::No) {
            match known_day(inst) {
                Some(d) => self.put_due(mv, inst, d),
                None => self.put_undated(plan, inst)?,
            }
        }
        Ok(())
    }

    /// Decision instance `inst` due on `day`, one of the walk's; one of a move a scenario
    /// declares, dated before the scenario's `from`, books nothing (L §6.4); one refused
    /// before its point (its key's `where`) is put on its day as any instance is, so its
    /// refusal takes its place in the day's movement order (E §4.1; L §8.4, tally 2.1.6), the
    /// scenario's rule first. E §4.2 step 3.
    fn put_due(&mut self, mv: &DecisionMove, inst: &Inst, day: Day) {
        if mv.from.is_some_and(|from| day < from) {
            return;
        }
        let key = (mv.move_id.clone(), day);
        if !self.due.contains_key(&key) {
            let at = At {
                stratum: mv.stratum,
                rank: mv.rank,
                ..At::of(day, Step::Decisions)
            };
            self.at(at, Act::Decide(mv.move_id.clone(), day));
        }
        // the one copy of a decision's instance a walk makes: it runs from it
        self.due
            .entry(key)
            .or_insert_with(Vec::new)
            .push(inst.clone());
    }

    /// Decision instance `inst` with no known day: its hole at each place its legs name from
    /// the walk's start, at every place where they can't be read; its refusal at every place
    /// (refcore's `dec_hole`, `prepare`). E §4.2 Holes in the walk, L §8.4.
    ///
    /// # Errors
    ///
    /// `ENGINE-INVARIANT` for a hole day whose places weren't read, or for an instance with
    /// neither a day nor a refusal.
    fn put_undated(&mut self, plan: &CutPlan, inst: &Inst) -> Result<(), Stop> {
        // no day of its own, a hole or a refusal, and a row names it: the row stands in, booked
        // from its own fields, and the instance is never booked (L §5.19 l.1713, l.1723, §8.4
        // l.2355; tally 2.3.1 part 1's review B3, rulings 23 (b))
        if inst.status == Status::Modelled {
            return Ok(());
        }
        let at = At::before(self.start);
        let Some(Dated::Hole(h)) = &inst.day else {
            let err = inst
                .err
                .clone()
                .ok_or_else(|| invariant("an instance with no day and no refusal"))?;
            self.at(at, Act::GlobalBad(err));
            return Ok(());
        };
        let places = plan
            .hole_places
            .get(&inst.id)
            .ok_or_else(|| invariant("a decision's hole day with no places read"))?;
        let Some(places) = places else {
            self.at(at, Act::GlobalHole(h.clone()));
            return Ok(());
        };
        for place in places {
            let act = Act::PlaceHole(place.clone(), h.clone(), inst.id.clone(), inst.coll.clone());
            self.at(at, act);
        }
        Ok(())
    }
}

/// Instance `inst`'s day, where it is known. E §4.1 step 1.
fn known_day(inst: &Inst) -> Option<Day> {
    inst.day.as_ref().and_then(Dated::day)
}

/// Whether plan instance `inst` is dated after day `last`, on a known day; its legs are on its
/// day (E §4.2 step 2). E §4.3 step 2.
fn past(inst: &Inst, last: Day) -> bool {
    known_day(inst).is_some_and(|d| d > last)
}

/// Whether movement order `order` has a known day before `day`. E §4.1.
fn dated_before(order: Option<&Order>, day: Day) -> bool {
    order.and_then(Order::day).is_some_and(|d| d < day)
}

/// Whether movement order `order` has a known day, `last` or before it. E §4.1.
fn dated_by(order: Option<&Order>, last: Day) -> bool {
    order.and_then(Order::day).is_some_and(|d| d <= last)
}

/// The places leg `lg` names, its from and its to. E §4.1 step 2.
fn leg_places(lg: &LegVal) -> Vec<&str> {
    [&lg.from, &lg.to]
        .into_iter()
        .filter_map(End::place)
        .collect()
}

/// Whether leg `lg` has a known amount of 0, which books nothing on whichever day (refcore's
/// `zero_leg`). L §5.14 ("an amount of 0 books nothing"), E §4.1 step 2.
fn zero_leg(lg: &LegVal) -> bool {
    matches!(&lg.amount, Amount::Qty(q) if q.is_zero())
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};
    use std::rc::Rc;

    use super::{CutPlan, Noted, Reader, Uncounted, known_day};
    use crate::api::Source;
    use crate::eval::{Collected, Engine, Entries};
    use crate::load::load;
    use crate::model::{Reality, World};
    use crate::syntax::parse_reality;
    use crate::time::Day;
    use crate::walk::{Act, At, Exists, Mv, Projected, Walk};

    /// A walk's acts by day.
    type Acts = BTreeMap<Day, Vec<(At, Act)>>;

    /// A pay on each kind of day and with each status a plan instance can have: on the run's
    /// first day and its last, before it and after it, on a hole; a hole's amount, a refused
    /// one, a `when` that is false, falsely assumed and a hole; February covered by a
    /// statement no observation answers. A sweep on some of those days.
    const REALITY: &str = r#"model windows
  tally 2
  on 2026-04-10
  start 2026-01-01
  end 2026-12-31

source card "a card"

unit DUK: currency minor 0.01

index month = month 2026-01..2026-12

place konto: accounts DUK lives 2026-01-01..

place save: accounts DUK lives 2026-01-01..

place far: outside lives 1900-01-01..

input d[m in month]: date

input a[m in month]: money DUK

input q[m in month]: int

input w[m in month]: bool

input s[m in month]: date

input x[m in month]: bool

move pay[m in month]: transfers
  on d[m]
  when w[m] == (q[m] / q[m] == q[m])
  leg cash from far to konto amount a[m]

move sweep[m in month]: transfers
  on s[m]
  when x[m]
  reads konto
  leg cash from konto to save amount max(0, bal(konto))

version facts
  cite card
  governs always
  known 2026-01-01
  opening[konto] = 0.00 at 2026-01-01 start
  opening[save] = 0.00 at 2026-01-01 start
  a = 10.00
  a[2026-04] = ? "how much in April?"
  q = 1
  q[2026-07] = 0
  w = true
  w[2026-05] = false assumed "no pay in May"
  w[2026-09] = ? "any pay in September?"
  w[2026-10] = false
  d[2026-01] = 2026-01-01
  d[2026-02] = 2026-02-10 assumed "about the tenth"
  d[2026-03] = ? "which day in March?"
  d[2026-04] = 2026-04-20
  d[2026-05] = 2026-05-10
  d[2026-06] = 2026-06-30
  d[2026-07] = 2026-07-31
  d[2026-08] = 2025-12-05
  d[2026-09] = 2026-09-10
  d[2026-10] = 2026-10-10
  d[2026-11] = 2026-12-31
  d[2026-12] = 2027-02-01 assumed "next year"
  x = true
  x[2026-06] = false
  s[2026-01] = 2026-01-01
  s[2026-02] = 2025-12-31
  s[2026-03] = 2026-04-20
  s[2026-04] = 2026-04-20
  s[2026-05] = ? "which day in May?"
  s[2026-06] = 2026-06-15
  s[2026-07] = 2026-07-31 assumed "the last day"
  s[2026-08] = 2026-08-30
  s[2026-09] = 2026-09-30
  s[2026-10] = 2026-10-30
  s[2026-11] = 2026-12-31
  s[2026-12] = 2027-01-02

version february
  cite card
  governs 2026-02
  known 2026-03-01
  covers konto
  anchor konto
  stated[konto] = 10.00 at 2026-02-28 end

ask q_end: bal(konto, 2026-12-31)
"#;

    fn reality() -> Reality {
        loaded(REALITY.to_owned())
    }

    fn loaded(text: String) -> Reality {
        let files = parse_reality(&[Source {
            path: "windows.tally".to_owned(),
            text,
        }])
        .expect("parses");
        load(files).expect("loads")
    }

    fn day(month: u8, d: u8) -> Day {
        Day::from_ymd(2026, month, d).expect("a day")
    }

    /// The plan of the ask's cut with the moves `without` left out.
    fn plan(engine: &mut Engine, m: &Reality, without: &[&str]) -> Rc<CutPlan> {
        let left_out = without.iter().map(|id| (*id).to_owned()).collect();
        engine
            .cut_plan(m, (m.on, World::Whole), left_out)
            .expect("a plan")
    }

    /// A projection's walk from `start` read through `through`, nothing planned.
    fn projection(m: &Reality, (start, through): (Day, Day)) -> Walk {
        let projected = Projected {
            base: 0,
            point: At::start(start),
            left_out: BTreeSet::new(),
            levels: Vec::new(),
            root: (m.on, m.start),
            world: World::Whole,
            through,
            readers: 0,
        };
        Walk::projection(m.on, (start, m.end), projected, BTreeMap::new())
    }

    /// `walk` with the acts of every instance of `plan`, each asked for its own, as a walk
    /// that sorts nothing out beforehand puts them.
    fn visiting_all(
        m: &Reality,
        mut walk: Walk,
        plan: &Rc<CutPlan>,
        entries: &mut Entries,
    ) -> Walk {
        for (ix, planned) in plan.plans.iter().enumerate() {
            let inst = planned.inst().expect("an instance");
            if !plan.leaves_out(&inst.move_id) {
                walk.put_plan((m, plan), (Mv(ix), inst), entries)
                    .expect("put");
            }
        }
        let (first, last) = (walk.start, walk.plans_through());
        for mv in &plan.decisions {
            for inst in mv.list.iter().filter(|i| i.exists != Exists::No) {
                match known_day(inst) {
                    Some(d) if d < first || d > last => {}
                    Some(d) => walk.put_due(mv, inst, d),
                    None => walk.put_undated(plan, inst).expect("put"),
                }
            }
        }
        walk
    }

    /// The acts `walk` holds on its days through `last`, and the next day it holds one on.
    fn acts(walk: &Walk, last: Day) -> (Acts, Option<Day>) {
        let mut held = walk.agenda.clone();
        let later = held.split_off(&last.next().expect("a day"));
        (held, later.first_key_value().map(|(d, _)| *d))
    }

    #[test]
    fn a_window_takes_the_acts_a_visit_to_every_instance_puts_there() {
        let m = reality();
        let mut engine = Engine::new(m.on);
        let days = [
            day(1, 1),
            day(1, 2),
            day(2, 10),
            day(4, 19),
            day(4, 20),
            day(5, 10),
            day(7, 31),
            day(9, 9),
            day(10, 11),
            day(12, 31),
        ];
        for without in [&[][..], &["sweep"][..], &["pay"][..]] {
            let plan = plan(&mut engine, &m, without);
            let mut entries = Entries::default();
            let mut check = |walk: Walk| {
                let window = (walk.start, walk.plans_through());
                let all = visiting_all(&m, walk.clone(), &plan, &mut entries);
                let mut sliced = walk;
                sliced.take_plan(&m, &plan, &mut entries).expect("taken");
                let last = window.1;
                assert_eq!(
                    acts(&sliced, last),
                    acts(&all, last),
                    "{window:?} {without:?}"
                );
                assert_eq!(sliced.due, all.due, "due in {window:?} {without:?}");
            };
            check(Walk::new(m.on, (m.start, m.end), World::Whole));
            for start in days {
                for through in days.into_iter().filter(|d| *d >= start) {
                    check(projection(&m, (start, through)));
                }
            }
        }
    }

    #[test]
    fn a_window_visits_its_own_instances_and_those_that_reach_it() {
        let m = reality();
        let plan = plan(&mut Engine::new(m.on), &m, &[]);
        let visited = |window: (Day, Day)| -> Vec<&str> {
            plan.insts_at(&plan.acting(window).into_iter().collect::<Vec<usize>>())
                .into_iter()
                .map(|i| i.id.as_str())
                .collect()
        };
        // March's hole and what is refused or a hole before the window act from its first day;
        // October's mark says that a day is still to come
        assert_eq!(
            visited((day(6, 1), day(6, 30))),
            ["pay[2026-06]", "pay[2026-10]", "pay[2026-03]"],
            "June"
        );
        assert_eq!(
            visited((day(11, 1), day(11, 30))),
            ["pay[2026-07]", "pay[2026-09]", "pay[2026-03]"],
            "November, no mark after it"
        );
        // a window is found by halving the order, whose days are the instances' own
        for planned in plan.plans.iter().chain(&plan.decided) {
            let inst = planned.inst().expect("an instance");
            assert_eq!(inst.order.day(), known_day(inst), "{}", inst.id);
        }
    }

    #[test]
    fn two_instances_of_a_key_written_twice_each_mark_their_place() {
        const TWIN: &str = "input td: date

input tw: bool

input ta: money DUK

move twin[n in [1, 1]]: transfers
  on td
  when tw
  leg cash from far to konto amount ta

version facts";
        const ROWS: &str = "  a = 10.00\n  td = 2026-06-30\n  tw = false\n  ta = 1.00\n";
        let text = REALITY.replace("version facts", TWIN);
        let m = loaded(text.replace("  a = 10.00\n", ROWS));
        let plan = plan(&mut Engine::new(m.on), &m, &[]);
        let mut walk = Walk::new(m.on, (m.start, m.end), World::Whole);
        walk.take_plan(&m, &plan, &mut Entries::default())
            .expect("taken");
        let june = walk.agenda.get(&day(6, 30)).expect("June's last day");
        let at_konto = |act: &Act| matches!(act, Act::Mark(place, ..) if place == "konto");
        let marks = june.iter().filter(|(_, act)| at_konto(act)).count();
        assert_eq!(marks, 2, "neither instance exists, and both mark konto");
    }

    #[test]
    fn a_refused_day_a_row_stands_in_for_lists_what_decided_it() {
        const GIFT: &str = "place gifts: accounts DUK lives 2026-01-01..

input bank: observed

input td: date

input tn: int

input tz: int

input ta: money DUK

move gift: transfers
  on if tn / tz == 1 then td else td
  leg cash from far to gifts amount ta

version facts";
        const ROWS: &str = r#"  a = 10.00
  td = 2026-03-10
  tn = 3 assumed "a guess"
  tz = 0
  ta = 1.00
  bank[b1] = (on: 2026-03-12, kind: transfers, leg cash from far to gifts amount 2.00 DUK, fulfils: gift)
"#;
        // a main walk's read of June, and a projection's
        let listed = |rows: &str| {
            let text = REALITY.replace("version facts", GIFT);
            let m = loaded(text.replace("  a = 10.00\n", rows));
            let plan = plan(&mut Engine::new(m.on), &m, &[]);
            let june = (day(6, 1), day(6, 30));
            [None, Some(june.1)].map(|planned| {
                let start = june.0;
                let read = plan.uncounted_in("gifts", june, Reader { start, planned });
                read.decides()
            })
        };
        assert_eq!(listed(ROWS), [true, true], "the row stands in for it");
        let alone = ROWS.replace(", fulfils: gift", "");
        assert_eq!(listed(&alone), [false, false], "it refuses its place");
    }

    #[test]
    fn a_projection_books_the_instances_of_its_window() {
        let m = reality();
        let plan = plan(&mut Engine::new(m.on), &m, &["sweep"]);
        let booked = |id: &str, through| plan.booked(id, through).is_some();
        assert!(booked("pay[2026-06]", None), "a main walk's");
        assert!(booked("pay[2026-06]", Some(day(6, 30))), "on its last day");
        assert!(!booked("pay[2026-06]", Some(day(6, 29))), "after it");
        assert!(booked("pay[2026-03]", Some(day(1, 1))), "a hole day");
        assert!(!booked("pay[2026-10]", None), "one that doesn't exist");
        // each left-out decision is counted on its day, June's too, which doesn't exist
        let counted = plan.counted().get("sweep").expect("the sweeps");
        assert_eq!(counted.len(), 11, "all but May's, which has no day");
        assert!(counted.is_sorted(), "sorted: {counted:?}");
    }

    #[test]
    fn a_read_lists_what_its_days_leave_out() {
        // L §8.2 One read set (221.1, N1, P35 and S4 on #241): each way a movement doesn't
        // count, one by one, against every window and reader of a few days
        let few: Vec<Day> = (1..=6).map(|d| day(3, d)).collect();
        let lists = |noted: Noted, (first, last): (Day, Day), reader: Reader| match noted {
            Noted::Never => true,
            Noted::Early => reader.planned.is_none(),
            Noted::Out(d) => d < first || d > last,
            Noted::Stopped(d) => reader.planned.is_some_and(|p| d > p) && (d < first || d > last),
            Noted::From(d) => d >= reader.start && d <= last,
        };
        let mut all = vec![Noted::Never, Noted::Early];
        for d in &few {
            all.extend([Noted::Out(*d), Noted::Stopped(*d), Noted::From(*d)]);
        }
        let to_each = |first: Day| {
            few.iter()
                .filter(move |d| **d >= first)
                .map(move |d| (first, *d))
        };
        let windows: Vec<(Day, Day)> = few.iter().flat_map(|d| to_each(*d)).collect();
        let mut readers = Vec::new();
        for start in &few {
            readers.push((*start, None));
            readers.extend(few.iter().map(|p| (*start, Some(*p))));
        }
        for (one, other) in all.iter().flat_map(|a| all.iter().map(move |b| (*a, *b))) {
            let mut held = Uncounted::new(Collected::default());
            held.add(one);
            held.add(other);
            held.stopped.sort();
            held.absent.sort();
            for (start, planned) in readers.iter().copied() {
                let reader = Reader { start, planned };
                for window in &windows {
                    let expected = lists(one, *window, reader) || lists(other, *window, reader);
                    let met = held.met(*window, reader);
                    assert_eq!(met, expected, "{one:?} {other:?} {window:?} {reader:?}");
                }
            }
        }
    }

    #[test]
    fn a_kept_plan_serves_while_every_list_is_the_one_it_was_made_from() {
        let m = reality();
        let mut engine = Engine::new(m.on);
        let first = plan(&mut engine, &m, &[]);
        assert!(Rc::ptr_eq(&first, &plan(&mut engine, &m, &[])), "kept");
        // other moves left out: another plan, beside it
        let apart = plan(&mut engine, &m, &["sweep"]);
        assert_ne!(first, apart, "the sweeps left out");
        assert!(
            Rc::ptr_eq(&first, &plan(&mut engine, &m, &[])),
            "still kept"
        );
        // a list made again since, though it reads the same: the plan is made again
        let key = ("pay".to_owned(), m.on);
        let list = engine.plans.get(&key).expect("the pays").as_ref().clone();
        engine.plans.insert(key, Rc::new(list));
        let anew = plan(&mut engine, &m, &[]);
        assert!(!Rc::ptr_eq(&first, &anew), "made again");
        assert_eq!(engine.cut_plans.len(), 2, "in the old one's place");
    }

    /// A sweep whose day is a hole and whose place is a def read at its law date.
    const LAWED: &str = r#"model holeday
  tally 2
  on 2026-12-01
  start 2026-01-01
  end 2026-12-31

source s "invented"

unit PLN: currency minor 0.01

index ks = [k1, k2]

input top: money PLN

input dd: date

input next[k in ks]: key ks

input lawd: date

input nov: date

place konto: accounts PLN lives 2026-01-01..

place third: accounts PLN lives 2026-01-01..

place jar[k in ks]: accounts PLN lives 2026-01-01..

def nxt[k in ks]: key ks = next[k] at reader

move save: transfers
  on dd
  at lawd
  reads konto
  leg cash from konto to jar[nxt[k1]] amount min(top, bal(konto))

move late: transfers
  on nov
  at nov
  reads konto
  leg cash from konto to third amount min(top, bal(konto))

version v
  cite s
  governs 2026-01-01..
  known 2026-01-01
  top = 5.00 PLN
  next[k1] = k2
  next[k2] = k1

version w
  cite s
  governs always
  known 2026-01-01
  lawd = 2026-02-01
  nov = 2026-11-01
  dd = ? "which day"
  opening[konto] = 100.00 PLN at 2026-01-01 start
  opening[third] = 1.00 PLN at 2026-01-01 start
  opening[jar[k1]] = 10.00 PLN at 2026-01-01 start
  opening[jar[k2]] = 20.00 PLN at 2026-01-01 start
"#;

    #[test]
    fn a_decision_of_an_unknown_day_names_its_places_at_its_law_date() {
        // E §4.2 Holes in the walk: its places are holes from the walk's start, the others
        // stand; they're read at its law date, and where that is a hole every place is one
        let known = LAWED.to_owned();
        let unknown = LAWED.replace("lawd = 2026-02-01", "lawd = ? \"which law\"");
        for (model, q2) in [
            (known, "q2: 10.00 PLN"),
            (unknown, "q2: ?\"which law\" (lawd)"),
        ] {
            let asks = "ask q1: bal(jar[k2], 2026-06-30)\n\nask q2: bal(jar[k1], 2026-06-30)\n";
            let given = crate::api::Given {
                path: "lawed.tally".to_owned(),
                bytes: Some(format!("{model}\n{asks}").into_bytes()),
            };
            let every = crate::api::Request::new(crate::api::Asks::Every);
            let answer = crate::api::run(crate::api::Files::new(vec![given]), &every);
            let answer = answer.expect("an answer");
            let heads: Vec<&str> = answer
                .lines()
                .iter()
                .map(String::as_str)
                .filter(|l| l.starts_with('q'))
                .collect();
            let [first, second] = heads.as_slice() else {
                panic!("two answers: {heads:?}");
            };
            assert!(first.starts_with("q1: ?"), "the place it names: {first}");
            assert_eq!(*second, q2, "the other place");
        }
    }
}
