//! One timeline per (cut, world, pins): the walk's state kept apart per world and per pin set the walk reaches.
//! Spec: E §3.3 (a timeline per cut class, world and pin set the moves reach), §3.2 (a
//! timeline's contexts), §9 item 4 ("Moves inside `as if` are computed and never booked";
//! each timeline's walks keep their signatures until the ask ends or the scope that made them
//! is freed); L §5.11 ("`flows` inside sees the recomputed movements"), §6.4 (a scenario's
//! world: its moves, places and versions), §5.14.1 (a decision's running reads stay in its
//! own timeline); P §3.2 (a pin set's layer freed when its `as if` or `solve` step ends);
//! L §5.5 (a read outside its ask's fan-out that needs the walk reads each combination's of
//! the axes the walk reaches and its timeline sets none of, P48).
//! Twin: engine/tools/refcore/walk.py (`m_main_walk`, its walks keyed by `wkey(ctx)`),
//! moves.py (`wkey`: the cut, the pins, the world) and mreads.py (`leg_refused`).
//! Invariants: the engine's walk fields hold the timeline in force and every other one is
//! parked under its key; a key is a world and the pins of the reader's layer on items the
//! walk reaches, so a pin no move reaches shares its reader's timeline; a scope that changes
//! the key enters its timeline and leaving it brings the one before back; a decision's
//! running read never changes timeline; a parked timeline freed with its layer is checked
//! first (asks move no money); a walk is read only under the ask's cut it was walked under,
//! and what one other cut of the ask read waits for it to come back.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use super::context::Layer;
use super::memo::Cells;
use super::state::{Ctx, Engine, Legs, invariant};
use crate::base::{Refusal, Warn};
use crate::book::{Adjustment, Coverage, Linked, Measured, Obs};
use crate::model::{Reality, World};
use crate::syntax::Stop;
use crate::time::Day;
use crate::walk::{Bookings, CutPlans, Inst, Parked, ProjKey, Refused, Trees, Walk};

/// A timeline's key: the world its walks are walked in and the pins on items they reach
/// (E §3.3). It has no order of its own (R-47): timelines are found by equality.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimelineKey {
    /// The world (L §6.4).
    pub(crate) world: World,
    /// The pins and wording pins on items the walk reaches.
    pub(crate) pins: Layer,
}

impl TimelineKey {
    /// The reality's own timeline: its whole world, unpinned.
    pub(crate) const BASE: TimelineKey = TimelineKey {
        world: World::Whole,
        pins: Layer::BASE,
    };
}

/// What a timeline has in progress: the walks being walked, the lists of instances, the
/// decisions, the links and the adjustments being made. A cell past the counted depth waits
/// with it, since it is computed inside it (R-16). E §3.2, §3.3, §4.3 Nesting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct InProgress {
    /// The timeline.
    timeline: TimelineKey,
    /// The walks being walked.
    walking: BTreeSet<usize>,
    /// The moves whose instances are being computed.
    plan_active: BTreeSet<(String, Day)>,
    /// How many plan lists are being made.
    plans_making: usize,
    /// The decision instances whose bodies are being computed.
    deciding: BTreeSet<(String, Day)>,
    /// The moves whose adjustments are being computed.
    adjust_active: BTreeSet<(String, Day)>,
    /// The cuts whose adjustments are being measured.
    adjust_all_active: BTreeSet<Day>,
    /// The links being judged.
    link_active: BTreeSet<(Day, String)>,
}

/// One timeline's walk state, as the engine's walk fields hold it while it is in force
/// (E §3.3, §4.1–§4.3, §5, §9 items 4 and 5).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Timeline {
    /// The walks, by their place in the list.
    walks: Vec<Walk>,
    /// The main walk of each cut.
    main_walks: BTreeMap<Day, usize>,
    /// The walks being walked.
    walking: BTreeSet<usize>,
    /// Each move's instances per cut.
    plans: BTreeMap<(String, Day), Rc<Vec<Inst>>>,
    /// The moves whose instances are being computed.
    plan_active: BTreeSet<(String, Day)>,
    /// The decision instances whose bodies are being computed.
    deciding: BTreeSet<(String, Day)>,
    /// How many plan lists are being made.
    plans_making: usize,
    /// Each plan move's measure per cut.
    adjustments: BTreeMap<(String, Day), Measured>,
    /// The moves whose adjustments are being computed.
    adjust_active: BTreeSet<(String, Day)>,
    /// The projections' walks.
    proj_walks: BTreeMap<ProjKey, usize>,
    /// Fence F5's trees.
    trees: Trees,
    /// The projections' walks kept past their reads, for fence F6.
    parked: Parked,
    /// The plans of the cuts walked.
    cut_plans: CutPlans,
    /// The observations each cut sees.
    observed: BTreeMap<Day, Vec<Obs>>,
    /// The versions each cut sees that cover each place.
    covered: BTreeMap<Day, Coverage>,
    /// Each instance's links per cut.
    links: BTreeMap<(Day, String), Linked>,
    /// The links being judged.
    link_active: BTreeSet<(Day, String)>,
    /// The refusals of observations' records per cut.
    obs_errs: BTreeMap<(Day, String), Refusal>,
    /// The refusal each instance's realised movement rests on, per cut.
    bad_links: BTreeMap<(Day, String), Refusal>,
    /// S1's refusal per cut, by instance and row.
    s1_links: BTreeMap<(Day, String), Refusal>,
    /// The cuts whose `same` classes' links are judged.
    s1_judged: BTreeSet<Day>,
    /// Each plan move's adjustments per cut, settled.
    settled: BTreeMap<(String, Day), Vec<Adjustment>>,
    /// Every adjustment per cut, unsettled.
    unsettled: BTreeMap<Day, Vec<Adjustment>>,
    /// The cuts whose adjustments are being measured.
    adjust_all_active: BTreeSet<Day>,
    /// Each booked plan instance's amount by (instance, booking cut).
    booked: Bookings,
    /// The keys the lists being made booked first.
    booked_open: Vec<(String, Day)>,
    /// Each main walk's signature once it is done.
    signatures: BTreeMap<usize, crate::invariant::Signature>,
    /// Each walk-bound def's cells a decision read at its point of a main walk.
    walk_cells: super::state::WalkCells,
    /// Fence F7's narrow reads.
    narrow_reads: super::state::NarrowReads,
    /// The legs each combination's main walk of a cut refused, where the main walk read an
    /// axis the timeline sets no option of.
    each_refused: BTreeMap<Day, Vec<LegRefusals>>,
}

/// The legs a walk refused, by (move, leg).
pub(crate) type LegRefusals = BTreeMap<(String, String), Refused>;

/// Every combination of positions in lists of `counts` options, the first list slowest
/// (refcore's `combos`); `None` past `cap` combinations, counted as they are made, so a
/// product past it is never built. L §5.5.
pub(crate) fn combinations(counts: &[usize], cap: usize) -> Option<Vec<Vec<usize>>> {
    let mut combos: Vec<Vec<usize>> = vec![Vec::new()];
    for count in counts {
        if combos.len().checked_mul(*count)? > cap {
            return None;
        }
        let mut next = Vec::with_capacity(combos.len().checked_mul(*count)?);
        for combo in &combos {
            for at in 0..*count {
                let mut longer = combo.clone();
                longer.push(at);
                next.push(longer);
            }
        }
        combos = next;
    }
    Some(combos)
}

/// The refusal of leg `wanted` in every walk of `each`, which is the same: a read of a leg at a
/// place the walk guards reaches the balances, so its ask fans out over their axes and reads
/// it inside its combination; a leg at unguarded places is refused alike in every walk (L §5.5,
/// tally 2.1.7 R8; P48).
///
/// # Errors
///
/// `NotBuilt` where two walks differ on it, which only a read outside its ask's line meets
/// (its `law`, `as known` or `with` pins), as an axis read there does (refcore's interpreter
/// guard).
fn agreed(each: &[LegRefusals], wanted: &(String, String)) -> Result<Option<Refused>, Stop> {
    let mut walks = each.iter().map(|legs| legs.get(wanted));
    let mut answer = walks.next().flatten().cloned();
    for got in walks {
        match (&mut answer, got) {
            (None, None) => {}
            // the answer rests on what each combination's walk read
            (Some(why), Some(other)) if why.refusal == other.refusal => {
                why.read.merge(&other.read);
            }
            (Some(_), _) | (None, Some(_)) => {
                return Err(Stop::NotBuilt(
                    "a leg's refusal that differs by an axis, read outside its ask's line",
                ));
            }
        }
    }
    Ok(answer)
}

impl Timeline {
    /// A timeline no scope has entered yet: no walk walked, nothing planned or booked.
    fn fresh() -> Timeline {
        Timeline::default()
    }

    /// The timeline as no ask has walked it: only the booked amounts go on to it, as they do
    /// from one ask to the next, whatever the ask's cut (E §9 item 5).
    fn unwalked(&mut self) -> Timeline {
        Timeline {
            booked: core::mem::take(&mut self.booked),
            ..Timeline::fresh()
        }
    }
}

/// Puts timeline `walked` of key `key` back among `timelines`, with the amounts booked since
/// it was laid aside. E §3.3, §9 item 5.
fn walked_before(
    timelines: &mut Vec<(TimelineKey, Timeline)>,
    key: TimelineKey,
    mut walked: Timeline,
) {
    match timelines.iter_mut().find(|(k, _)| *k == key) {
        Some((_, now)) => {
            walked.booked = core::mem::take(&mut now.booked);
            *now = walked;
        }
        None => timelines.push((key, walked)),
    }
}

/// What an ask read under another of its cuts than the one in force: its memo and every
/// timeline with its key (L §5.18, §8.2 `held`; E §3.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Aside {
    /// The cut.
    cut: Day,
    /// The memo.
    cells: Cells,
    /// The timelines, the one in force then among them.
    timelines: Vec<(TimelineKey, Timeline)>,
}

/// The timeline in force, the keys of those the open scopes left, and the parked ones.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Timelines {
    /// The key of the timeline in force.
    now: TimelineKey,
    /// The keys in force before each open scope that entered a timeline, the innermost last.
    before: Vec<TimelineKey>,
    /// The timelines not in force, each with its key.
    parked: Vec<(TimelineKey, Timeline)>,
}

impl Default for Timelines {
    fn default() -> Timelines {
        Timelines {
            now: TimelineKey::BASE,
            before: Vec::new(),
            parked: Vec::new(),
        }
    }
}

impl Engine {
    /// A context of the timeline in force: law date `law`, cut `cut`, its world and the pins
    /// its walks reach, a leg read as planned (E §3.2, §3.3; L §6.4).
    #[must_use]
    pub(crate) fn timeline_ctx(&self, law: Option<Day>, cut: Day) -> Ctx {
        let key = self.timelines.now;
        Ctx {
            layer: key.pins,
            world: key.world,
            legs: Legs::Planned,
            ..Ctx::new(law, cut)
        }
    }

    /// The context of the timeline in force a movement is read in as walk `walk` books it: a
    /// leg that walk has refused by then is refused (L §8 What a result reads; E §3.2).
    #[must_use]
    pub(crate) fn walk_ctx(&self, walk: usize, law: Option<Day>, cut: Day) -> Ctx {
        Ctx {
            legs: Legs::Booked {
                walk,
                timeline: self.timelines.now,
                refused: None,
                before: None,
            },
            ..self.timeline_ctx(law, cut)
        }
    }

    /// The world of the timeline in force (L §6.4).
    #[must_use]
    pub(crate) fn timeline_world(&self) -> World {
        self.timelines.now.world
    }

    /// The key of the timeline in force: its world and pins (E §3.3).
    #[must_use]
    pub(crate) fn timeline_key(&self) -> TimelineKey {
        self.timelines.now
    }

    /// Enters the timeline of context `inside` for a scope: its world and the pins of its
    /// layer the walk reaches; the key in force before is kept for `leave_timeline`. A
    /// decision's running read stays in its own timeline (L §5.14.1), so a scope there that
    /// would change it stops `NotBuilt`. E §3.3.
    ///
    /// # Errors
    ///
    /// `NotBuilt` for a decision's running read whose scope changes the timeline;
    /// `ENGINE-INVARIANT` for a freed layer.
    pub(crate) fn enter_timeline(&mut self, m: &Reality, inside: Ctx) -> Result<(), Stop> {
        let key = TimelineKey {
            world: inside.world,
            pins: self.walk_pins(m, inside.layer)?,
        };
        if inside.at.is_some() && key != self.timelines.now {
            return Err(Stop::NotBuilt(
                "a decision's running read in another world or under a pin the moves reach",
            ));
        }
        self.timelines.before.push(self.timelines.now);
        self.use_timeline(key);
        Ok(())
    }

    /// What the timeline in force has in progress now, for a cell that waits on the work stack
    /// (R-16). E §3.2, §3.3.
    pub(super) fn in_progress(&self) -> InProgress {
        InProgress {
            timeline: self.timelines.now,
            walking: self.walking.clone(),
            plan_active: self.plan_active.clone(),
            plans_making: self.plans_making,
            deciding: self.deciding.clone(),
            adjust_active: self.adjust_active.clone(),
            adjust_all_active: self.adjust_all_active.clone(),
            link_active: self.link_active.clone(),
        }
    }

    /// Enters the timeline of a task replayed from the work stack, with what it had in progress
    /// when the task was demanded; what it has in progress now, for `come_back` (R-16).
    /// E §3.2, §3.3.
    pub(super) fn go_inside(&mut self, inside: InProgress) -> InProgress {
        self.timelines.before.push(self.timelines.now);
        self.use_timeline(inside.timeline);
        self.put_in_progress(inside)
    }

    /// Leaves the timeline a task was replayed in, `outside` in progress there again (R-16).
    /// E §3.3.
    ///
    /// # Errors
    ///
    /// As [`Engine::leave_timeline`].
    pub(super) fn come_back(&mut self, outside: InProgress) -> Result<(), Stop> {
        self.put_in_progress(outside);
        self.leave_timeline()
    }

    /// Puts `next` in progress in the timeline in force; what was. E §3.2.
    fn put_in_progress(&mut self, next: InProgress) -> InProgress {
        InProgress {
            timeline: self.timelines.now,
            walking: core::mem::replace(&mut self.walking, next.walking),
            plan_active: core::mem::replace(&mut self.plan_active, next.plan_active),
            plans_making: core::mem::replace(&mut self.plans_making, next.plans_making),
            deciding: core::mem::replace(&mut self.deciding, next.deciding),
            adjust_active: core::mem::replace(&mut self.adjust_active, next.adjust_active),
            adjust_all_active: core::mem::replace(
                &mut self.adjust_all_active,
                next.adjust_all_active,
            ),
            link_active: core::mem::replace(&mut self.link_active, next.link_active),
        }
    }

    /// Leaves the timeline the innermost scope entered: the one in force before it is back.
    ///
    /// # Errors
    ///
    /// `ENGINE-INVARIANT` for a timeline left that no scope entered.
    pub(crate) fn leave_timeline(&mut self) -> Result<(), Stop> {
        let key = self
            .timelines
            .before
            .pop()
            .ok_or_else(|| invariant("a timeline left that no scope entered"))?;
        self.use_timeline(key);
        Ok(())
    }

    /// The refusal of leg `wanted` in the walks of cut `cut` of each combination of the axes
    /// the walk reaches and the timeline in force sets no option of, once they are walked for
    /// it (`refused_in_each`); `None` before. E §3.3, §4.2 step 5; L §5.5.
    pub(crate) fn refused_by_each(
        &self,
        wanted: &(String, String),
        cut: Day,
    ) -> Option<Result<Option<Refused>, Stop>> {
        Some(agreed(self.each_refused.get(&cut)?, wanted))
    }

    /// The refusal of leg `wanted` read outside its ask's fan-out, where the main walk of cut
    /// `cut` in the timeline in force stopped at `stop`, an axis it sets no option of: the
    /// main walk of each combination of the axes the walk reaches and it sets none of, each
    /// walked once for every leg read here, their refused legs kept with the timeline. They
    /// must agree, so the line reads no option (P48); a walk that refuses gives the legs it
    /// refused before it stopped, as at the ask's own timeline (refcore's `leg_refused`). These
    /// walks are a check, not the line's: a warning every combination's walk gives reads none of
    /// the axes and is the run's; one that only some give is dropped. Their timelines are freed
    /// with their layers.
    /// E §3.3, §4.2 step 5; L §5.5, §8.5.
    ///
    /// # Errors
    ///
    /// `stop` where the walk reaches no such axis; `NotBuilt` past 64 combinations
    /// (`LOAD-FORKS`'s) and where two combinations' walks differ on the leg, the line being
    /// then one per combination; the stops of each walk but a refusal.
    pub(crate) fn refused_in_each(
        &mut self,
        m: &Reality,
        wanted: &(String, String),
        cut: Day,
        stop: Stop,
    ) -> Result<Option<Refused>, Stop> {
        let unset = self.unset_walk_axes(m, self.timelines.now.pins)?;
        if unset.is_empty() {
            return Err(stop);
        }
        let mut options: Vec<Vec<String>> = Vec::with_capacity(unset.len());
        for id in &unset {
            let axis = m
                .axes
                .get(id)
                .ok_or_else(|| invariant("an axis load didn't build"))?;
            options.push(axis.options.iter().map(|(name, _)| name.clone()).collect());
        }
        let counts: Vec<usize> = options.iter().map(Vec::len).collect();
        let combos = combinations(&counts, 64).ok_or(Stop::NotBuilt(
            "a leg's refusal over more combinations of the walk's axes than an ask's 64",
        ))?;
        let here = self.timeline_ctx(None, cut);
        let warned = self.walk_warnings.len();
        let mut common: Option<Vec<(Warn, String)>> = None;
        let mut each = Vec::with_capacity(combos.len());
        for combo in &combos {
            let mut named = Vec::with_capacity(combo.len());
            for ((id, names), at) in unset.iter().zip(&options).zip(combo) {
                let name: &String = names
                    .get(*at)
                    .ok_or_else(|| invariant("a combination's option its axis lacks"))?;
                named.push((id.clone(), name.clone()));
            }
            let inside = self.with_options(here, &named)?;
            self.open_layer(m, inside)?;
            // a main walk continues no other walk: its own refused legs are its chain's
            let legs = self
                .walk_or_failed(m, cut)
                .and_then(|id| Ok(self.walk(id)?.refused.by_leg()));
            self.end_layer(inside.layer, legs.as_ref().err())?;
            let met: Vec<(Warn, String)> =
                self.walk_warnings.iter().skip(warned).cloned().collect();
            self.walk_warnings.truncate(warned);
            common = Some(match common {
                None => met,
                Some(before) => before.into_iter().filter(|w| met.contains(w)).collect(),
            });
            each.push(legs?);
        }
        for w in common.into_iter().flatten() {
            if !self.walk_warnings.contains(&w) {
                self.walk_warnings.push(w);
            }
        }
        let read = agreed(&each, wanted);
        self.each_refused.insert(cut, each);
        read
    }

    /// Drops each parked timeline whose pins are a layer freed (numbered in `freed`), its
    /// walks checked first: asks move no money (E §9 item 4; P §3.2).
    ///
    /// # Errors
    ///
    /// `ENGINE-INVARIANT asks move no money: …` for a walk of one whose entries changed.
    pub(crate) fn free_timelines(&mut self, freed: &BTreeSet<u32>) -> Result<(), Stop> {
        let mut kept = Vec::with_capacity(self.timelines.parked.len());
        for (key, timeline) in core::mem::take(&mut self.timelines.parked) {
            if freed.contains(&key.pins.number()) {
                crate::invariant::unmoved(&timeline.walks, &timeline.signatures)?;
            } else {
                kept.push((key, timeline));
            }
        }
        self.timelines.parked = kept;
        Ok(())
    }

    /// Asks move no money in every timeline the engine holds: the one in force and each
    /// parked (E §9 item 4).
    ///
    /// # Errors
    ///
    /// `ENGINE-INVARIANT asks move no money: …` for the first walk whose entries changed.
    pub(crate) fn asks_moved_no_money(&self) -> Result<(), Stop> {
        crate::invariant::unmoved(&self.walks, &self.signatures)?;
        for (_, timeline) in &self.timelines.parked {
            crate::invariant::unmoved(&timeline.walks, &timeline.signatures)?;
        }
        Ok(())
    }

    /// Moves the ask's cut to `cut`, its `as known` or `with known`, or back to the cut the
    /// clauses are read at: the memo and every timeline's walks are laid aside, since what they
    /// keep was read under the cut before, whose `held` entries are that cut's (L §8.2 `held`:
    /// "K is the ask's cut, also for a read made at an earlier cut"); the walks are checked
    /// first, as when the ask ends (E §9 item 4). What one other cut read is kept, the model's
    /// `on` before any: an ask whose cut names a key of the line reads its clauses there for
    /// each tuple (L §5.18), and tuples of one cut come one after another. The booked amounts
    /// go on, whatever the cut (E §9 item 5).
    ///
    /// # Errors
    ///
    /// `ENGINE-INVARIANT asks move no money: …` for a walk whose entries changed.
    pub(crate) fn move_ask_cut(&mut self, cut: Day) -> Result<(), Stop> {
        if cut == self.ask_cut {
            return Ok(());
        }
        self.asks_moved_no_money()?;
        let fresh = self.cells.emptied();
        let mut read = Aside {
            cut: self.ask_cut,
            cells: core::mem::replace(&mut self.cells, fresh),
            timelines: core::mem::take(&mut self.timelines.parked),
        };
        let now = self.timelines.now;
        let in_force = self.park();
        read.timelines.push((now, in_force));
        let mut next: Vec<(TimelineKey, Timeline)> = read
            .timelines
            .iter_mut()
            .map(|(key, timeline)| (*key, timeline.unwalked()))
            .collect();
        self.aside = match self.aside.take() {
            Some(kept) if kept.cut == cut => {
                self.cells = kept.cells;
                for (key, timeline) in kept.timelines {
                    walked_before(&mut next, key, timeline);
                }
                Some(read)
            }
            Some(kept) if read.cut != self.on => Some(kept),
            Some(_) | None => Some(read),
        };
        self.ask_cut = cut;
        let (current, parked) = next.into_iter().partition(|(key, _)| *key == now);
        self.timelines.parked = parked;
        for (_, timeline) in current {
            self.unpark(timeline);
        }
        Ok(())
    }

    /// Lets go of what the cut laid aside read in the layers numbered in `freed`, whose
    /// contexts are numbered in `contexts` (P §3.5); its walks were checked as they were laid
    /// aside.
    pub(super) fn free_aside(&mut self, freed: &BTreeSet<u32>, contexts: &BTreeSet<u32>) {
        if let Some(aside) = &mut self.aside {
            aside.cells.free(contexts);
            aside
                .timelines
                .retain(|(key, _)| !freed.contains(&key.pins.number()));
        }
    }

    /// The booked plan amounts of the reality's own timeline, handed on to the run's next ask
    /// (E §9 item 5): the timelines of another world or of pins are its ask's alone.
    pub fn take_booked(&mut self) -> Bookings {
        if self.timelines.now == TimelineKey::BASE {
            return core::mem::take(&mut self.booked);
        }
        let own = self
            .timelines
            .parked
            .iter_mut()
            .find(|(key, _)| *key == TimelineKey::BASE);
        match own {
            Some((_, timeline)) => core::mem::take(&mut timeline.booked),
            // the reality's own timeline was never walked by this ask: nothing it booked
            None => BTreeMap::new(),
        }
    }

    /// Puts the timeline of `key` in force, the one in force parked under its own key.
    fn use_timeline(&mut self, key: TimelineKey) {
        if key == self.timelines.now {
            return;
        }
        let out = self.park();
        let held = self.timelines.now;
        let mut next = None;
        let mut kept = Vec::with_capacity(self.timelines.parked.len());
        for (k, t) in core::mem::take(&mut self.timelines.parked) {
            if next.is_none() && k == key {
                next = Some(t);
            } else {
                kept.push((k, t));
            }
        }
        kept.push((held, out));
        self.timelines.parked = kept;
        self.unpark(next.unwrap_or_else(Timeline::fresh));
        self.timelines.now = key;
    }

    /// The walk fields' state as a timeline, the fields left empty.
    fn park(&mut self) -> Timeline {
        Timeline {
            each_refused: core::mem::take(&mut self.each_refused),
            walks: core::mem::take(&mut self.walks),
            main_walks: core::mem::take(&mut self.main_walks),
            walking: core::mem::take(&mut self.walking),
            plans: core::mem::take(&mut self.plans),
            plan_active: core::mem::take(&mut self.plan_active),
            deciding: core::mem::take(&mut self.deciding),
            plans_making: core::mem::take(&mut self.plans_making),
            adjustments: core::mem::take(&mut self.adjustments),
            adjust_active: core::mem::take(&mut self.adjust_active),
            proj_walks: core::mem::take(&mut self.proj_walks),
            trees: core::mem::take(&mut self.trees),
            parked: core::mem::take(&mut self.parked),
            cut_plans: core::mem::take(&mut self.cut_plans),
            observed: core::mem::take(&mut self.observed),
            covered: core::mem::take(&mut self.covered),
            links: core::mem::take(&mut self.links),
            link_active: core::mem::take(&mut self.link_active),
            obs_errs: core::mem::take(&mut self.obs_errs),
            bad_links: core::mem::take(&mut self.bad_links),
            s1_links: core::mem::take(&mut self.s1_links),
            s1_judged: core::mem::take(&mut self.s1_judged),
            settled: core::mem::take(&mut self.settled),
            unsettled: core::mem::take(&mut self.unsettled),
            adjust_all_active: core::mem::take(&mut self.adjust_all_active),
            booked: core::mem::take(&mut self.booked),
            booked_open: core::mem::take(&mut self.booked_open),
            signatures: core::mem::take(&mut self.signatures),
            walk_cells: core::mem::take(&mut self.walk_cells),
            narrow_reads: core::mem::take(&mut self.narrow_reads),
        }
    }

    /// The walk fields set to timeline `t`'s state.
    fn unpark(&mut self, t: Timeline) {
        self.each_refused = t.each_refused;
        self.walks = t.walks;
        self.main_walks = t.main_walks;
        self.walking = t.walking;
        self.plans = t.plans;
        self.plan_active = t.plan_active;
        self.deciding = t.deciding;
        self.plans_making = t.plans_making;
        self.adjustments = t.adjustments;
        self.adjust_active = t.adjust_active;
        self.proj_walks = t.proj_walks;
        self.trees = t.trees;
        self.parked = t.parked;
        self.cut_plans = t.cut_plans;
        self.observed = t.observed;
        self.covered = t.covered;
        self.links = t.links;
        self.link_active = t.link_active;
        self.obs_errs = t.obs_errs;
        self.bad_links = t.bad_links;
        self.s1_links = t.s1_links;
        self.s1_judged = t.s1_judged;
        self.settled = t.settled;
        self.unsettled = t.unsettled;
        self.adjust_all_active = t.adjust_all_active;
        self.booked = t.booked;
        self.booked_open = t.booked_open;
        self.signatures = t.signatures;
        self.walk_cells = t.walk_cells;
        self.narrow_reads = t.narrow_reads;
    }
}

#[cfg(test)]
mod tests {
    use super::super::state::Engine;
    use crate::time::Day;

    /// One payment of 5.00 PLN on 2026-03-01.
    const ONE: &str = r#"model one
  tally 2
  on 2026-12-01
  start 2026-01-01
  end 2026-12-31

source s "invented"

unit PLN: currency minor 0.01

input dd: date

place world: outside lives 1900-01-01..

place a: accounts PLN lives 2026-01-01..

move pay: transfers
  on dd
  leg cash from world to a amount fee

input fee: money PLN

version v
  cite s
  governs always
  known 2026-01-01
  dd = 2026-03-01
  fee = 5.00 PLN
  opening[a] = 0.00 PLN at 2026-01-01 start
"#;

    /// The cuts whose main walk engine `engine` holds, in force.
    fn walked(engine: &Engine) -> Vec<Day> {
        engine.main_walks.keys().copied().collect()
    }

    #[test]
    fn a_cut_come_back_to_finds_what_it_read() {
        // L §5.18: an ask whose cut names a key of the line reads its clauses at `on` for each
        // tuple, and its line at the tuple's own cut; nothing read at one is seen at the other
        let files = crate::syntax::parse_reality(&[crate::api::Source {
            path: "one.tally".to_owned(),
            text: ONE.to_owned(),
        }])
        .expect("parses");
        let m = crate::load::load(files).expect("loads");
        let cut = |month| Day::from_ymd(2026, month, 1).expect("a day");
        let (june, july) = (cut(6), cut(7));
        let mut engine = Engine::new(m.on);
        engine.main_walk(&m, m.on).expect("a walk");
        for (to, held) in [
            (june, vec![]),
            (m.on, vec![m.on]),
            // the next tuple of the same cut
            (june, vec![june]),
            // another tuple's cut met while the clauses' waits: theirs goes on waiting
            (july, vec![]),
            (m.on, vec![m.on]),
            (june, vec![]),
        ] {
            engine.move_ask_cut(to).expect("moves");
            assert_eq!(walked(&engine), held, "at {to:?}");
            engine.main_walk(&m, to).expect("a walk");
            assert_eq!(walked(&engine), [to], "walked at {to:?}");
        }
    }
}
