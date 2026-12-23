//! Fence F6: a projection's walk read again through a later day is continued from where it stood, not walked again from its first day.
//! Spec: P §2.5 (timelines whose acts agree up to a day share the walk to it: the shared part
//! walked once, each timeline continued from the state before its first different day, which
//! comes from the plan pass's outputs; the unforked walk is its oracle; the counter "walks
//! shared"), §2.4 (a walk continued from the state it stood in), §3.5 (a projection's walk
//! freed when its scope ends); E §4.3 (a projection's walk from day t counts the movements
//! dated t through d as known on t: one walk of its window, steps 1–3), §4.1 (the plan pass
//! hands the walk its acts by day), §4.2 (the day walk).
//! Twin: the unforked walk, `Forks::Off`: projection.rs's `proj_walk` makes each read its own
//! walk, planned through the read's day, and `end_projection` frees it, so every read walks
//! its window from its first day (refcore's walk.py `proj_walk`, `run_to`, walk each read
//! anew too, but plan through E: the two part only where a plan-pass stop is dated after the
//! read's day, which spec question Q-3 of #231 asks).
//! Invariants: a walk is continued only where every act the read's plan pass puts on the days
//! it walked is the act it took there, and every other plan output it walks by is the same; it
//! keeps what it walked and takes the read's plan for the days after; any other read takes a
//! new walk, as the twin does; at most `PARKED` walks are kept past their reads in a timeline,
//! the one kept first freed first, with the walks that continue it; a walk a read holds is
//! never parked, continued or freed; a kept walk outlives its read under its key, so nothing
//! else may learn from that key what an ended read did (F5's tree asks the cap instead); a
//! walk that may hold a refusal for a decision still open (E §4.3 Nesting) ends with it.
//! PERF: P8-14 and the budget table's F6-c1 to F6-v4 and F6-X (X's repeated walks: a
//! projection read day by day, `min(bal(konto, d) from t … for d in t .. b step 1 day)`, walks
//! its window once, each read continued from the last, where a new walk per read walks t
//! through d for each d; at M2's G6 P8-14's check stepped 9 868 days in 605 walks; with F6,
//! 1 826), a new walk planned through its read's month end (`horizon`), so that such a read
//! plans once a month, not once a day;
//! plain twin: projection.rs (`Forks::Off`, each read's walk planned through its own day);
//! the equivalence test: tally-cli/tests/fork_oracle.rs, and this file's tests.
//!
//! The first different day of two plan passes of one projection, the walk through day d₁ and
//! the read through d₂ after it, is the first day on which the acts they put differ. Both take
//! their acts from one cut's plan by one function (`window.rs`): an instance the longer window
//! takes and the shorter leaves has its day and every leg after d₁, so the acts agree on every
//! day the shorter walk walked, and the walk goes on from its last day. That the plan is one is
//! checked, never assumed: the timeline gives both the plan it keeps, and where a move's list
//! was made anew in between, or where anything else handed to the walk differs, the read walks
//! anew.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use super::state::{Progress, Walk};
use crate::eval::Engine;
use crate::model::Reality;
use crate::syntax::Stop;
use crate::time::{Day, Period};

/// Whether a projection's walk read again through a later day is continued from where it
/// stood: the switch F6's equivalence test turns (P §2.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Forks {
    /// Continued, where its acts agree up to there: fence F6, as `run` walks.
    On,
    /// Walked again from its first day, each read its own walk: the plain twin.
    Off,
}

/// The most projections' walks a timeline keeps past their reads: past it the one kept first
/// is freed, so the memory held stays a few walks (P §3.5; pick P54).
const PARKED: usize = 4;

/// The projections' walks a timeline keeps past their reads, the one kept first first, and
/// the kept walks waiting for a read's own walk to be planned (P §2.5, §3.5).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Parked {
    /// The walks kept, by their place in the timeline's list.
    ids: VecDeque<usize>,
    /// Each kept walk taken out of the list to be continued, by the place of the read's own
    /// walk, whose plan pass decides whether it is.
    waiting: BTreeMap<usize, Walk>,
    /// Each decision open now that a projection's walk came back to (`RUN-CYCLE`), by its
    /// instance and cut, with the walks that may hold that refusal, which stands only while the
    /// decision is open: those being walked then, and each that took from one of them since
    /// (E §4.3 Nesting; tally 2.3.2, ruling 64).
    met: BTreeMap<(String, Day), BTreeSet<usize>>,
}

impl Parked {
    /// The open decisions a projection's walk came back to. E §4.3 Nesting.
    pub(super) fn circles(&self) -> Vec<(String, Day)> {
        self.met.keys().cloned().collect()
    }
}

/// What a read of a projection does with the walk kept under its key (P §2.5).
#[derive(Debug)]
pub(crate) enum Held {
    /// Takes it as it is: it plans at least through the read's last day.
    Kept(usize),
    /// Takes a new walk, which continues this one once its plan pass agrees with it.
    Continue(Box<Walk>),
    /// Takes a new walk, walked from its first day.
    New,
}

impl Engine {
    /// Whether walk `id` is a projection's walk kept past its reads (P §2.5).
    pub(crate) fn is_parked(&self, id: usize) -> bool {
        self.parked.ids.contains(&id)
    }

    /// A projection's walk whose last read ended: freed with its key as its scope ends, the
    /// twin's; with forks on, kept for the next read of the same projection, and the one kept
    /// first freed once more than `PARKED` are kept. P §2.5, §3.5; E §4.3.
    ///
    /// # Errors
    ///
    /// `ENGINE-INVARIANT` for a walk the engine lacks.
    pub(crate) fn park_projection(&mut self, id: usize) -> Result<(), Stop> {
        self.parked.waiting.remove(&id);
        if self.forks == Forks::Off {
            return self.free_projection(id);
        }
        if !self.is_parked(id) {
            self.parked.ids.push_back(id);
        }
        while self.parked.ids.len() > PARKED {
            let Some(oldest) = self.parked.ids.pop_front() else {
                break;
            };
            self.free_projection(oldest)?;
        }
        Ok(())
    }

    /// Decision `key`, still open, met by a projection's walk: every walk being walked may hold
    /// its refusal, the one that met it and those whose decisions read that one. E §4.3 Nesting.
    pub(super) fn meet_circle(&mut self, key: (String, Day)) {
        if let Some(holding) = self.parked.met.get_mut(&key) {
            holding.extend(&self.walking);
        } else {
            self.parked.met.insert(key, self.walking.clone());
        }
    }

    /// A read takes walk `to`, which is walk `from` or goes on from it: where `from` may hold an
    /// open decision's refusal, so may `to`, and every walk being walked, whose decision reads
    /// it. E §4.3 Nesting; P §2.5.
    pub(crate) fn hand_on(&mut self, from: usize, to: usize) {
        for holding in self.parked.met.values_mut() {
            if holding.contains(&from) {
                holding.insert(to);
                holding.extend(&self.walking);
            }
        }
    }

    /// Decision `key` closed: the kept walks that may hold its refusal are freed, with those
    /// that continue them, as the twin's are at each read's end. A circle is refused only while
    /// the movement that closes it is being evaluated, so what was read inside it is handed to
    /// no read outside it, which walks anew; a walk that met none stays kept. E §4.3 Nesting
    /// (tally 2.3.2, ruling 64); P §2.5.
    ///
    /// # Errors
    ///
    /// `ENGINE-INVARIANT` for a walk the engine lacks.
    pub(super) fn close_circle(&mut self, key: &(String, Day)) -> Result<(), Stop> {
        let Some(holding) = self.parked.met.remove(key) else {
            return Ok(());
        };
        for id in holding {
            if self.is_parked(id) {
                self.free_projection(id)?;
            }
        }
        Ok(())
    }

    /// A projection's walk freed, its key with it, and every kept walk that continues it, whose
    /// key no read can name again (P §3.5, D1-6; E §4.3 step 1).
    ///
    /// # Errors
    ///
    /// `ENGINE-INVARIANT` for a walk the engine lacks.
    pub(crate) fn free_projection(&mut self, id: usize) -> Result<(), Stop> {
        let mut gone = vec![id];
        while let Some(next) = gone.pop() {
            self.parked.ids.retain(|kept| *kept != next);
            self.parked.waiting.remove(&next);
            let walk = self.walk_mut(next)?;
            *walk = walk.freed();
            self.proj_walks.retain(|_, held| *held != next);
            for kept in &self.parked.ids {
                let base = self.walk(*kept)?.proj.as_ref().map(|p| p.base);
                if base == Some(next) {
                    gone.push(*kept);
                }
            }
        }
        Ok(())
    }

    /// Kept walk `id`, met by a read of its projection through day `through`: taken as it is
    /// where it plans through that day or further, as an open walk is (a read through a day
    /// it walked past reads its log, one through a later day walks on); taken out of the list
    /// to be continued where it plans less far and stands between two days; freed otherwise,
    /// the read walking anew as the twin does (P §2.5, §3.5; pick P73). E §4.3.
    ///
    /// Taken as it is, it is not checked with `agrees`: its key, `ProjKey` (the walk it
    /// continues, its point, its cut and the moves it leaves out), names everything its plan
    /// pass read, so within one engine, and so one timeline, the read's plan through its day
    /// is the plan the walk already holds. What its days read beside it, the decisions open
    /// then, the key doesn't name: a walk that may hold a refusal for one is freed as that one
    /// closes ([`Engine::close_circle`]).
    ///
    /// # Errors
    ///
    /// `ENGINE-INVARIANT` for a walk the engine lacks.
    pub(crate) fn meet_parked(&mut self, id: usize, through: Day) -> Result<Held, Stop> {
        self.parked.ids.retain(|kept| *kept != id);
        let kept = self.walk(id)?;
        if kept.plans_through() >= through {
            // the twin walks this read's days again; here the days walked are shared, whether
            // the read is served from the walk's log or walks on past them (P §1.1)
            if kept.done.is_some() {
                self.count_shared();
            }
            return Ok(Held::Kept(id));
        }
        if !paused(kept) {
            self.free_projection(id)?;
            return Ok(Held::New);
        }
        let stub = kept.freed();
        let walk = core::mem::replace(self.walk_mut(id)?, stub);
        self.free_projection(id)?;
        Ok(Held::Continue(Box::new(walk)))
    }

    /// Kept walk `kept` waits for new walk `id`'s plan pass, which decides whether `id`
    /// continues it (P §2.5).
    pub(crate) fn wait_to_continue(&mut self, id: usize, kept: Walk) {
        self.parked.waiting.insert(id, kept);
    }

    /// Walk `id`, held under a key, planned less far than a read of that key needs: the read
    /// takes a new walk, and a kept walk waiting for `id`'s plan pass is dropped. That pass,
    /// cut short past the counted depth, may never run again, and nothing else would take the
    /// kept walk; where it does run, `id` is walked from its first day, as the twin walks it
    /// (P §2.5, §3.5).
    pub(crate) fn outgrown(&mut self, id: usize) -> Held {
        self.parked.waiting.remove(&id);
        Held::New
    }

    /// Walk `id`'s plan pass done: where a kept walk waits for it and agrees with it on every
    /// day it walked, walk `id` becomes that walk, continued with this plan pass's acts from
    /// the day after its last walked day; otherwise it walks from its first day, as the twin's
    /// (P §2.5). Walk `id` has walked no day yet: its plan pass has just ended. E §4.1, §4.3.
    ///
    /// # Errors
    ///
    /// `ENGINE-INVARIANT` for a walk the engine lacks, or one with no day walked or no
    /// projection.
    pub(crate) fn continue_planned(&mut self, id: usize) -> Result<(), Stop> {
        let Some(mut kept) = self.parked.waiting.remove(&id) else {
            return Ok(());
        };
        let planned = self.walk(id)?;
        if !agrees(&kept, planned) {
            return Ok(());
        }
        let stub = planned.freed();
        let fresh = core::mem::replace(self.walk_mut(id)?, stub);
        continue_with(&mut kept, fresh)?;
        *self.walk_mut(id)? = kept;
        self.count_shared();
        Ok(())
    }

    /// One more walk shared: a read that took a kept walk's days where the twin walks them
    /// again (P §1.1, P §2.5, the counter "walks shared").
    fn count_shared(&mut self) {
        #[cfg(feature = "counters")]
        self.counts.add(crate::Unit::WalkShared);
    }
}

/// The day a projection's walk read through `through` is planned through with forks on: on
/// to the last day of that day's month (P §2.4's interval), within the run, while its walk
/// stays within a month of its window (P §3.5, pick P54). Planned further, a walk walks no
/// further than a read asks and books the same through it: past the window only instances
/// the walk never reaches change (E §4.1, §4.3; pick P73).
pub(super) fn horizon(m: &Reality, through: Day) -> Day {
    match Period::month_of(through).and_then(|month| month.end().previous()) {
        Some(last) => last.min(m.end).max(through),
        None => through,
    }
}

/// Whether a kept walk can be continued: walking, between two days, not refused, with a day
/// walked. E §4.2.
fn paused(walk: &Walk) -> bool {
    walk.progress == Progress::Walking && walk.today.is_none() && walk.done.is_some()
}

/// Whether kept walk `kept` and the read's own walk `fresh` agree on every day `kept` walked,
/// and on everything else their plan pass hands them: one plan of one cut puts the same acts
/// on a day both plan through (`window.rs`), so they agree where their plan is one, and their
/// days, cut and world, each place's first reading, and what the projection continues and
/// leaves out are (P §2.5, the first different day from the plan pass's outputs). E §4.1, §4.3.
fn agrees(kept: &Walk, fresh: &Walk) -> bool {
    let (Some(a), Some(b)) = (&kept.proj, &fresh.proj) else {
        return false;
    };
    let same_projection = a.base == b.base
        && a.point == b.point
        && a.left_out == b.left_out
        && a.levels == b.levels
        && a.root == b.root
        && a.world == b.world
        && a.through < b.through;
    let same_plan = kept.cut == fresh.cut
        && kept.world == fresh.world
        && (kept.start, kept.end) == (fresh.start, fresh.end)
        && kept.first_reading == fresh.first_reading
        && kept.plan == fresh.plan;
    same_projection && same_plan
}

/// Kept walk `walk` continued with the read's own `fresh`: what it walked kept, `fresh`'s acts
/// of the days after its last walked day taken, with the decisions due, the last planned day,
/// and the reads that hold it now. P §2.5; E §4.2, §4.3.
///
/// # Errors
///
/// `ENGINE-INVARIANT` for a walk with no day walked or no projection.
fn continue_with(walk: &mut Walk, fresh: Walk) -> Result<(), Stop> {
    let done = walk
        .done
        .ok_or_else(|| super::plan::invariant("a walk continued with no day walked"))?;
    let mut agenda = fresh.agenda;
    walk.agenda = match done.next() {
        Some(first) => agenda.split_off(&first),
        None => BTreeMap::new(),
    };
    walk.due = fresh.due;
    let (through, readers) = fresh
        .proj
        .as_ref()
        .map(|p| (p.through, p.readers))
        .ok_or_else(|| super::plan::invariant("a projection's walk with no projection"))?;
    let p = walk
        .proj
        .as_mut()
        .ok_or_else(|| super::plan::invariant("a projection's walk with no projection"))?;
    p.through = through;
    p.readers = readers;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use super::{Forks, Held, PARKED, agrees, continue_with};
    use crate::eval::{Collected, Engine};
    use crate::model::World;
    use crate::time::Day;
    use crate::walk::{Act, At, Progress, Projected, Step, Walk};

    fn day(d: u8) -> Day {
        Day::from_ymd(2026, 2, d).expect("a day")
    }

    /// A projection's walk from Feb 1st, continuing walk 0 from that day's start, planned
    /// through day `through` of February, nothing walked.
    fn projection(through: u8) -> Walk {
        let projected = Projected {
            base: 0,
            point: At::start(day(1)),
            left_out: BTreeSet::new(),
            levels: Vec::new(),
            root: (day(1), day(1)),
            world: World::Whole,
            through: day(through),
            readers: 0,
        };
        let mut walk = Walk::projection(day(1), (day(1), day(28)), projected, BTreeMap::new());
        walk.progress = Progress::Walking;
        walk
    }

    /// A register mark at konto on day `d`: an act no index names.
    fn mark(d: u8, place: &str) -> (At, Act) {
        let act = Act::Mark(
            place.to_owned(),
            "DUK".to_owned(),
            None,
            Collected::default(),
        );
        (At::of(day(d), Step::Plans), act)
    }

    /// An act put on its day of `walk`'s agenda.
    fn put(walk: &mut Walk, (at, act): (At, Act)) {
        walk.at(at, act);
    }

    /// `kept` walked through day `done`, taking the acts its agenda holds there.
    fn walked_through(kept: &mut Walk, done: u8) {
        kept.agenda.retain(|d, _| *d > day(done));
        kept.done = Some(day(done));
    }

    /// One wage on 9 February, which a version known from the 5th moves to the 21st: a cut's
    /// plan is another from that day.
    const MOVED: &str = r#"model moved
  tally 2
  on 2026-02-06
  start 2026-02-01
  end 2026-02-28

source card "a card"

unit DUK: currency minor 0.01

place konto: accounts DUK lives 2026-02-01..

place far: outside lives 1900-01-01..

input pay: money DUK

input pay_day: date

move wage: transfers
  on pay_day
  leg cash from far to konto amount pay

version facts
  cite card
  governs always
  known 2026-01-01
  pay = 10.00
  pay_day = 2026-02-09
  opening[konto] = 0.00 at 2026-02-01 start

version later
  cite card
  governs always
  known 2026-02-05
  replace pay_day = 2026-02-21

ask q: bal(konto, 2026-02-03)
"#;

    #[test]
    fn a_walk_whose_plan_is_the_reads_is_continued() {
        let files = crate::syntax::parse_reality(&[crate::api::Source {
            path: "moved.tally".to_owned(),
            text: MOVED.to_owned(),
        }]);
        let m = crate::load::load(files.expect("parses")).expect("loads");
        let mut engine = Engine::new(day(1));
        let mut plan = |cut: u8| {
            engine
                .cut_plan(&m, (day(cut), World::Whole), BTreeSet::new())
                .expect("a plan")
        };
        let mut kept = projection(5);
        kept.plan = plan(1);
        walked_through(&mut kept, 5);
        let mut fresh = projection(10);
        fresh.plan = plan(1);
        assert!(agrees(&kept, &fresh), "one plan");
        // what the plan pass hands the read's walk is another plan: the read walks anew
        let mut other = fresh.clone();
        other.plan = plan(6);
        assert!(!agrees(&kept, &other), "the wage on another day");
        // anything else it hands the walk
        let mut read = fresh.clone();
        read.first_reading.insert("konto".to_owned(), day(20));
        assert!(!agrees(&kept, &read), "another first reading");
        let mut left = fresh;
        left.proj.as_mut().expect("a projection").left_out = [String::from("rent")].into();
        assert!(!agrees(&kept, &left), "another move left out");
        // a read the walk already plans for takes it as it is, never as a continued one
        assert!(!agrees(&kept, &projection(5)), "no later day");
    }

    #[test]
    fn a_continued_walk_takes_the_plans_acts_after_its_last_walked_day() {
        let mut kept = projection(5);
        for item in [mark(2, "konto"), mark(8, "konto")] {
            put(&mut kept, item);
        }
        walked_through(&mut kept, 5);
        let mut fresh = projection(10);
        for item in [mark(2, "konto"), mark(9, "konto")] {
            put(&mut fresh, item);
        }
        fresh.proj.as_mut().expect("a projection").readers = 1;
        assert!(agrees(&kept, &fresh), "the same act on the 2nd");
        continue_with(&mut kept, fresh).expect("continued");
        let days: Vec<(Day, usize)> = kept.agenda.iter().map(|(d, a)| (*d, a.len())).collect();
        assert_eq!(days, [(day(9), 1)], "the plan's days after the 5th only");
        let p = kept.proj.as_ref().expect("a projection");
        assert_eq!(
            (p.through, p.readers),
            (day(10), 1),
            "the read's day and readers"
        );
        assert_eq!(kept.done, Some(day(5)), "walked as it was");
    }

    /// An engine holding walk 0 and `n` projections' walks continuing it, each under a key of
    /// its own, every read of them ended.
    fn engine_with(n: usize, forks: Forks) -> Engine {
        let mut engine = Engine::new(day(1)).with_how((
            crate::eval::Memo::Classes,
            crate::walk::Lows::Tree,
            forks,
        ));
        engine
            .walks
            .push(Walk::new(day(1), (day(1), day(28)), World::Whole));
        for k in 1..=n {
            engine.walks.push(projection(5));
            let left: BTreeSet<String> = [format!("m{k}")].into();
            engine
                .proj_walks
                .insert((0, At::start(day(1)), day(1), left), k);
        }
        engine
    }

    #[test]
    fn a_timeline_keeps_a_few_walks_past_their_reads_the_first_freed_first() {
        let mut engine = engine_with(PARKED + 2, Forks::On);
        for k in 1..=PARKED + 2 {
            engine.park_projection(k).expect("parked");
        }
        let kept: Vec<usize> = (1..=PARKED + 2).filter(|k| engine.is_parked(*k)).collect();
        assert_eq!(
            kept,
            (3..=PARKED + 2).collect::<Vec<_>>(),
            "the last ones kept"
        );
        assert_eq!(
            engine.proj_walks.len(),
            PARKED,
            "the freed walks' keys gone"
        );
        assert!(
            matches!(
                engine.walks.get(1).map(|w| &w.progress),
                Some(Progress::Failed(..))
            ),
            "the first freed"
        );
        let mut twin = engine_with(2, Forks::Off);
        twin.park_projection(1).expect("freed");
        assert!(
            !twin.is_parked(1) && twin.proj_walks.len() == 1,
            "the twin frees at once"
        );
    }

    #[test]
    fn a_walk_that_met_an_open_decision_goes_as_it_closes() {
        // E §4.3 Nesting: walk 1 meets no circle; 2 is walked as a walk comes back to `late`,
        // 3 as one comes back to `first`, 4 as its decision reads 3
        let first = (String::from("first"), day(1));
        let late = (String::from("late"), day(1));
        let mut engine = engine_with(4, Forks::On);
        engine.walking = [2].into();
        engine.meet_circle(late.clone());
        engine.walking = [3].into();
        engine.meet_circle(first.clone());
        engine.walking = [4].into();
        engine.hand_on(1, 1);
        engine.hand_on(3, 3);
        engine.walking.clear();
        for k in 1..=4 {
            engine.park_projection(k).expect("parked");
        }
        let kept = |e: &Engine| -> Vec<usize> { (1..=4).filter(|k| e.is_parked(*k)).collect() };
        engine.close_circle(&late).expect("closed");
        assert_eq!(kept(&engine), [1, 3, 4], "late's goes");
        assert_eq!(engine.parked.circles().len(), 1, "first is open");
        engine.close_circle(&first).expect("closed");
        assert_eq!(kept(&engine), [1], "first's go, the one read from it too");
        assert!(engine.parked.circles().is_empty(), "none is open");
    }

    #[test]
    fn a_walk_that_goes_on_from_one_that_met_a_circle_holds_it() {
        // P §2.5: walk 2 goes on from 1's days, the refusal among them
        let first = (String::from("first"), day(1));
        let mut engine = engine_with(2, Forks::On);
        engine.walking = [1].into();
        engine.meet_circle(first.clone());
        engine.walking.clear();
        engine.hand_on(1, 2);
        engine.park_projection(2).expect("parked");
        engine.close_circle(&first).expect("closed");
        assert!(!engine.is_parked(2), "freed as the decision closes");
    }

    #[test]
    fn a_decision_run_again_in_a_main_walk_stays_met_outside_it() {
        // E §4.3 Nesting: a main walk is no link of the chain outside it, so `first`, open and
        // met there, runs in it and closes, and is open and met there still
        let text = "model m\n  tally 2\n  on 2026-02-28\n  start 2026-02-01\n  end 2026-02-28\n\
                    source s \"x\"\nunit DUK: currency minor 0.01\n\
                    place konto: accounts DUK lives 2026-02-01..\n\
                    place world: outside lives 1900-01-01..\ninput pay_day: date\n\
                    move first: transfers\n  on pay_day\n  reads konto\n  \
                    leg cash from konto to world amount bal(konto)\nversion v\n  cite s\n  \
                    governs always\n  known 2026-02-01\n  \
                    opening[konto] = 5.00 DUK at 2026-02-01 start\n  pay_day = 2026-02-10\n\
                    ask q: bal(konto, 2026-02-28)\n";
        let files = crate::syntax::parse_reality(&[crate::api::Source {
            path: "m.tally".to_owned(),
            text: text.to_owned(),
        }]);
        let m = crate::load::load(files.expect("parses")).expect("loads");
        let first = (String::from("first"), day(28));
        let mut engine = Engine::new(day(28));
        engine.deciding.insert(first.clone());
        engine.meet_circle(first.clone());
        let id = engine.main_walk(&m, day(28)).expect("walked");
        let ran = engine.walks.get(id).map(|w| w.done);
        assert_eq!(ran, Some(Some(day(10))), "walked through its last work");
        assert_eq!(engine.parked.circles(), [first], "met outside it still");
    }

    #[test]
    fn a_walk_its_key_outgrew_lets_the_walk_waiting_for_it_go() {
        let mut engine = engine_with(2, Forks::On);
        engine.wait_to_continue(1, projection(5));
        engine.wait_to_continue(2, projection(5));
        assert!(
            matches!(engine.outgrown(1), Held::New),
            "the read takes a new walk"
        );
        let waiting: Vec<usize> = engine.parked.waiting.keys().copied().collect();
        assert_eq!(waiting, [2], "1's waiting walk dropped, 2's kept");
    }

    #[test]
    fn a_new_walk_is_planned_to_its_reads_month_end_with_forks_on_only() {
        let text = "model m\n  tally 2\n  on 2026-02-01\n  start 2026-01-01\n  end 2026-02-20\n";
        let file = crate::syntax::parse_reality(&[crate::api::Source {
            path: "m.tally".to_owned(),
            text: text.to_owned(),
        }])
        .expect("parsed");
        let m = crate::load::load(file).expect("loaded");
        let on = engine_with(0, Forks::On);
        let off = engine_with(0, Forks::Off);
        let jan = Day::from_ymd(2026, 1, 10).expect("a day");
        let jan_end = Day::from_ymd(2026, 1, 31).expect("a day");
        assert_eq!(on.planned_through(&m, jan), jan_end, "on: January's end");
        assert_eq!(on.planned_through(&m, day(5)), day(20), "on: the run's end");
        assert_eq!(off.planned_through(&m, jan), jan, "off: the read's day");
    }

    #[test]
    fn a_walk_freed_frees_the_kept_walks_that_continue_it() {
        let mut engine = engine_with(3, Forks::On);
        if let Some(p) = engine.walks.get_mut(3).and_then(|w| w.proj.as_mut()) {
            p.base = 2;
        }
        for k in [2, 3, 1] {
            engine.park_projection(k).expect("parked");
        }
        engine.free_projection(2).expect("freed");
        assert!(
            !engine.is_parked(2) && !engine.is_parked(3),
            "2 and the walk continuing it"
        );
        assert!(engine.is_parked(1), "1 kept");
    }
}
