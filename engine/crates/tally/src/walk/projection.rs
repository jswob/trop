//! The written projection `bal(x, d) from t`, a walk of its own from day t without its holder's dependents, and the `min` of it read as one range minimum.
//! Spec: L §5.14.1 (The projection is written: its start at t, or at a decision's point on t;
//! the movements dated t through d counted as known on t; those that depend on the holder left
//! out and listed; `with uncertain`; `HOLE-PRERUN` before S; `RUN-FUTURE`; `RUN-DOMAIN` for a
//! day before t), E §4.3 (steps 1–3; Nesting: a chain that comes back to a movement still
//! being evaluated is `order.rs`'s circle; the projection's own walk is the plain twin of
//! fence F5; the common case offered to F5 first, `lows.rs`; the `min` of `bal(x, d) from t`
//! over the days a .. b a range minimum: its shape recognised here, `lowest_shape`, and read
//! by `range_minimum` with the fence on or off, from F5's tree or, F5's plain twin, one walk
//! read day by day; the aggregate `min`, its terms read one by one, eval/aggregate.rs, only on
//! a `partial` line or in a traced read), §3.2 (the projection in a cell's context), L §5.11
//! (`min`), §8.2 (`left out:`).
//! Twin: engine/tools/refcore/mreads.py (`proj_bal`, `proj_regs`, `proj_uncertain`,
//! `proj_clauses`), walk.py (`proj_walk`) and, for the recognised `min`, evaluate.py
//! (`e_agg`).
//! Invariants: a projection's walk starts each place as the walk it continues stood at its
//! point and books nothing of a move that depends on its holder; there is one walk per (walk
//! continued, point, cut, moves left out), walked only as far as a read needs; a decision
//! reads no projection from a day after its own; a read F5 answers is answered as this walk
//! would, and every read F5 leaves is read here unchanged; a recognised `min` gives the
//! aggregate's value, hole or refusal, and one `range_minimum` leaves is the aggregate's, read
//! from the same range's values.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

use super::agenda::left_out_lines;
use super::fork::{Forks, Held, horizon};
use super::lows::{Base, Lows};
use super::plan::invariant;
use super::point::At;
use super::reads::Sees;
use super::state::{Projected, St, Walk};
use crate::base::{Code, Load, Refusal, Run};
use crate::eval::{Ctx, Engine, Env, hole_of, min_max, reads_name};
use crate::hole::Hole;
use crate::model::{Reality, Value};
use crate::num::Num;
use crate::syntax::{Agg, AggFn, Bal, Domain, Expr, Lit, Stop};
use crate::time::Day;

/// A projection's walk by what makes it: the walk it continues, the point it starts after,
/// its cut, the moves it leaves out (refcore's `proj_walk` key).
pub type ProjKey = (usize, At, Day, BTreeSet<String>);

impl Engine {
    /// `bal(x, d) from t` at day `d`: x's balance at the end of d in the walk continued from
    /// day t (refcore's `proj_bal`). L §5.14.1, E §4.3.
    ///
    /// # Errors
    ///
    /// `RUN-DOMAIN` for a day before the projection's start or a start that isn't a day;
    /// `RUN-FUTURE` for a decision's projection from a later day; the refusals of its walk;
    /// `NotBuilt` for a projection whose holder S doesn't track.
    pub(crate) fn projection(
        &mut self,
        m: &Reality,
        read: &Bal,
        (place, unit): (&str, &str),
        day: Day,
        (env, ctx): (&Env, Ctx),
    ) -> Result<Value, Stop> {
        let from = read
            .proj
            .from
            .as_ref()
            .ok_or_else(|| invariant("a projection with no start"))?;
        let start = self.ev(m, from, env, ctx)?;
        if let Value::Hole(_) = start {
            return Ok(start);
        }
        let start = match crate::eval::one_day(m, &start, "the day of a projection")? {
            Ok(start) => start,
            Err(h) => return Ok(Value::Hole(h)),
        };
        if day < start {
            return Err(refuse(
                Run::Domain,
                format!(
                    "bal({place}, {}) from {}: the day is before the projection's start",
                    day.text(),
                    start.text()
                ),
            ));
        }
        if start < m.start {
            return Ok(Value::Hole(Hole::before_run(place)));
        }
        if read.start && day == start {
            // the start of t, before the projection counts anything: the walk it continues
            return self.bal_day(m, (place, unit), day, At::start(day), ctx);
        }
        // the start of a later day: a projection's walk books no reading, so what stands there
        // is the end of the day before (L §5.10, §5.14.1)
        let day = match day.previous() {
            Some(before) if read.start => before,
            Some(_) | None => day,
        };
        let uncertain = read.proj.uncertain || ctx.unc;
        // a `partial` line reads the projection's own walk, whose legs give its linear form
        if !ctx.partial
            && let Some(v) =
                self.common_case(m, (place, unit), (start, (day, day)), (uncertain, ctx))?
        {
            return Ok(v);
        }
        let left_out = self.holder_left_out(m)?;
        let id = self.proj_walk(m, ctx, (start, day), left_out)?;
        let value = self.projected_bal(m, id, (place, unit), (start, day), (read, ctx));
        self.end_projection(id, value.as_ref().err())?;
        value
    }

    /// [`Engine::projection`]'s read of its walk `id` from day `start`: x at the end of `day`,
    /// the moves it leaves out listed, its uncertain movements counted under `with uncertain`
    /// (refcore's `proj_bal`). L §5.14.1, E §4.3.
    fn projected_bal(
        &mut self,
        m: &Reality,
        id: usize,
        (place, unit): (&str, &str),
        (start, day): (Day, Day),
        (read, ctx): (&Bal, Ctx),
    ) -> Result<Value, Stop> {
        if let Some(at) = ctx.at {
            self.note_read(at.walk, place, Sees::AtPoint)?;
        }
        self.walk_projection(m, id, day)?;
        let mut value = self.read_state(m, id, place, unit, At::end(day))?;
        // a projection's balance is a sum as the plain one is (L §5.18; tally 2.1.8 R15)
        if ctx.partial
            && let Value::Hole(h) = value
        {
            value = self.partial_bal(m, id, (place, unit), At::end(day), h)?;
        }
        self.proj_regs(id, start, day)?;
        // the read's own clause, else the ask line's, which no decision's context carries; a
        // `partial` line's hole keeps the uncertain amounts in its known part (L §5.18, R15)
        if (read.proj.uncertain || ctx.unc) && (ctx.partial || !matches!(value, Value::Hole(_))) {
            return self.proj_uncertain(m, id, (place, unit), (day, &value), ctx);
        }
        Ok(value)
    }

    /// Whether a `min` of [`lowest_shape`]'s shape is read as one range minimum: always, with
    /// the fence on or off, as `low` was (F5's tree under `Lows::Tree`, its plain twin's one
    /// walk read day by day under `Lows::Walk`); never on a `partial` line or in a traced
    /// read, which read each day's projection as the aggregate's terms do (L §5.18, E §10).
    /// E §4.3.
    pub(crate) fn reads_lowest(&self, ctx: Ctx) -> bool {
        !ctx.partial && !self.tracing()
    }

    /// A `min` of [`lowest_shape`]'s shape, its term `read`, read as one range minimum over
    /// its range's values `days`, read once as its binding reads them: its balances
    /// ([`Engine::lowest_balances`]) folded as the aggregate folds its terms, a hole where any
    /// is one. None where the aggregate reads it term by term from the same values: a range
    /// of no day or of other values, or what `lowest_balances` leaves. L §5.11, E §4.3.
    ///
    /// # Errors
    ///
    /// The refusals of [`Engine::lowest_balances`] and of the fold (L §5.11's `min`).
    pub(crate) fn range_minimum(
        &mut self,
        m: &Reality,
        read: &Bal,
        days: &[(Value, Option<Hole>)],
        (env, ctx): (&Env, Ctx),
    ) -> Result<Option<Value>, Stop> {
        let Some(ends) = first_and_last(days) else {
            return Ok(None);
        };
        let Some(balances) = self.lowest_balances(m, read, ends, (env, ctx))? else {
            return Ok(None);
        };
        let holes: Vec<Option<&Hole>> = balances
            .iter()
            .filter_map(Value::as_hole)
            .map(Some)
            .collect();
        if !holes.is_empty() {
            return hole_of(&holes).map(Some);
        }
        min_max(m, balances, crate::eval::End::Low).map(Some)
    }

    /// The end-of-day balances of a `min` of [`lowest_shape`]'s shape, its term `read`, on its
    /// days `first` through `last`, its place and start read once: in E §4.3's common case
    /// one balance, the least, from fence F5's tree; else each day's, from one walk continued
    /// from day t, walked day by day. None where the aggregate reads it day by day as
    /// written, so that every hole and refusal its days meet is the aggregate's own: a day
    /// outside the run, a place or a start that is a hole or a window, a start before the run
    /// or after the first day. L §5.14.1, E §4.3.
    ///
    /// # Errors
    ///
    /// The refusals the aggregate's first term meets: its place's, its unit's (`LOAD-UNIT`),
    /// its start's, `RUN-FUTURE` for a decision's projection from a later day; the refusals of
    /// the walk.
    fn lowest_balances(
        &mut self,
        m: &Reality,
        read: &Bal,
        (first, last): (Day, Day),
        (env, ctx): (&Env, Ctx),
    ) -> Result<Option<Vec<Value>>, Stop> {
        let Some(from) = &read.proj.from else {
            return Ok(None);
        };
        if first < m.start || last > m.end {
            return Ok(None);
        }
        let Ok(place) = self.place_arg(m, &read.place, env, ctx)? else {
            return Ok(None);
        };
        let unit = own_unit(m, &place)?;
        let start = self.ev(m, from, env, ctx)?;
        if let Value::Hole(_) = start {
            return Ok(None);
        }
        let Ok(start) = crate::eval::one_day(m, &start, "the day of a projection")? else {
            return Ok(None);
        };
        if first < start || start < m.start {
            return Ok(None);
        }
        let uncertain = read.proj.uncertain || ctx.unc;
        let window = (start, (first, last));
        if let Some(v) = self.common_case(m, (&place, &unit), window, (uncertain, ctx))? {
            return Ok(Some(vec![v]));
        }
        let left_out = self.holder_left_out(m)?;
        let id = self.proj_walk(m, ctx, (start, last), left_out)?;
        let balances = self.days_read(
            m,
            id,
            (&place, &unit),
            (start, (first, last)),
            (uncertain, ctx),
        );
        self.end_projection(id, balances.as_ref().err())?;
        balances.map(Some)
    }

    /// [`Engine::lowest_balances`]' read of its walk `id` from day `start`: each day's end
    /// balance from `first` through `last`, the walk walked through that day first, with that
    /// day's `left out:` lines, its uncertain movements counted under `with uncertain`, as the
    /// `min`'s terms read them one by one (refcore's `proj_bal`). L §5.14.1, E §4.3.
    fn days_read(
        &mut self,
        m: &Reality,
        id: usize,
        (place, unit): (&str, &str),
        (start, (first, last)): (Day, (Day, Day)),
        (uncertain, ctx): (bool, Ctx),
    ) -> Result<Vec<Value>, Stop> {
        if let Some(at) = ctx.at {
            self.note_read(at.walk, place, Sees::AtPoint)?;
        }
        // a day's balance reads the walk through that day (L §8, a scan; tally 2.1.7 R1, #127):
        // a walk that fails on a day refuses the `min` there, after the days before it are read
        let mut out = Vec::new();
        let mut day = Some(first);
        while let Some(d) = day.filter(|d| *d <= last) {
            self.walk_projection(m, id, d)?;
            self.proj_regs(id, start, d)?;
            let v = self.read_state(m, id, place, unit, At::end(d))?;
            out.push(if uncertain && !matches!(v, Value::Hole(_)) {
                self.proj_uncertain(m, id, (place, unit), (d, &v), ctx)?
            } else {
                v
            });
            day = d.next();
        }
        Ok(out)
    }

    /// The plain twin's walk of a projection from day `t`, as the item holding it now leaves
    /// moves out, walked through day `through`: what `explain` of a projection reads, never
    /// F5's tree (refcore's `_explain_projection`, its `proj_walk` and `run_to`). E §10,
    /// E §4.3, L §5.14.1.
    ///
    /// # Errors
    ///
    /// `RUN-FUTURE` for a decision's projection from a later day; the refusals of its walk.
    pub(crate) fn projection_walk(
        &mut self,
        m: &Reality,
        ctx: Ctx,
        t: Day,
        through: Day,
    ) -> Result<usize, Stop> {
        let left_out = self.holder_left_out(m)?;
        let id = self.proj_walk(m, ctx, (t, through), left_out)?;
        self.walk_projection(m, id, through)?;
        Ok(id)
    }

    /// The moves a projection leaves out: those that depend on the item holding it, none for
    /// an ask's line (refcore's `_leftout`, from the item graph). L §5.14.1, E §4.3 step 3.
    fn holder_left_out(&self, m: &Reality) -> Result<BTreeSet<String>, Stop> {
        let holder = self.holder.as_ref().ok_or(Stop::NotBuilt(
            "a projection outside a def, a band, a move or an ask",
        ))?;
        m.graph
            .left_out_of(holder)
            .cloned()
            .ok_or_else(|| invariant("a projection's holder the item graph lacks"))
    }

    /// E §4.3's common case read from fence F5's tree (`lows.rs`), where the engine reads it
    /// so and the read takes no `with uncertain`; none for the projection's own walk to read
    /// (P §2.3). E §4.3, L §5.14.1.
    fn common_case(
        &mut self,
        m: &Reality,
        (place, unit): (&str, &str),
        window: (Day, (Day, Day)),
        (uncertain, ctx): (bool, Ctx),
    ) -> Result<Option<Value>, Stop> {
        if uncertain || self.lows == Lows::Walk {
            return Ok(None);
        }
        let left_out = self.holder_left_out(m)?;
        let base = self.proj_base(m, ctx, window.0)?;
        if let Some(at) = ctx.at {
            self.note_read(at.walk, place, Sees::AtPoint)?;
        }
        let value = self.common_low(m, (place, unit), window, base, &left_out)?;
        if value.is_some() {
            // a movement after the first day read isn't counted: what decided it is read from
            // the walk the projection starts in, as its own walk lists it (L §8.2 One read
            // set, "a day outside the span"; B3 on #241)
            let walk = self.walk(base.1)?;
            let met = walk.uncounted_in(place, (walk.start, window.1.0));
            self.absorb(&met);
        }
        Ok(value)
    }

    /// Where the projection from day `t` starts: the main walk at the start of t, or the
    /// reading decision's walk, at its point on t or at the start of an earlier t, with that
    /// walk's cut (refcore's `proj_walk`, its start). An earlier t before the start of the
    /// projection's walk the decision runs in is a day that walk takes from the walk it
    /// continues, so the projection starts there, up the chain (E §4.3 step 1: "a read in it
    /// of days before its start … takes those days from that walk"). E §4.3 step 1,
    /// L §5.14.1.
    fn proj_base(&mut self, m: &Reality, ctx: Ctx, t: Day) -> Result<Base, Stop> {
        let Some(at) = ctx.at else {
            return Ok((ctx.cut, self.main_walk(m, ctx.cut)?, At::start(t)));
        };
        let day = at.point.day;
        if t > day {
            return Err(refuse(
                Run::Future,
                format!(
                    "a decision on {} reads a projection from {}, after its day",
                    day.text(),
                    t.text()
                ),
            ));
        }
        if t == day {
            return Ok((self.walk(at.walk)?.cut, at.walk, at.point));
        }
        let id = self.walk_with(at.walk, At::start(t))?;
        Ok((self.walk(id)?.cut, id, At::start(t)))
    }

    /// The day a new projection's walk read through day `through` is planned through: with
    /// forks on, the fence's month end (`fork.rs`'s `horizon`), so that a projection read day
    /// by day plans once a month and its walk is continued; the twin plans each read's walk
    /// through its own day (refcore's `proj_walk` plans through E: spec question Q-3 of #231)
    /// (P §2.4, §2.5, §3.5; picks P54, P73). E §4.1, §4.3.
    pub(super) fn planned_through(&self, m: &Reality, through: Day) -> Day {
        match self.forks {
            Forks::On => horizon(m, through),
            Forks::Off => through,
        }
    }

    /// The walk of a projection from day `t` through day `through`, from where
    /// [`Engine::proj_base`] starts it; its cut min(t, K): one a read holds now that plans
    /// that far, or with forks on one kept past its reads (`fork.rs`), else a new one; taken
    /// by the read until [`Engine::end_projection`] (refcore's `proj_walk`). E §4.3 step 1,
    /// L §5.14.1; P §2.3, §2.5, §3.5.
    fn proj_walk(
        &mut self,
        m: &Reality,
        ctx: Ctx,
        (t, through): (Day, Day),
        left_out: BTreeSet<String>,
    ) -> Result<usize, Stop> {
        let (cut, base, point) = self.proj_base(m, ctx, t)?;
        let c = t.min(cut);
        let key: ProjKey = (base, point, c, left_out);
        let held = self.proj_walks.get(&key).copied();
        let found = match held {
            Some(id) if self.is_parked(id) => self.meet_parked(id, through)?,
            Some(id) if self.walk(id)?.plans_through() >= through => Held::Kept(id),
            Some(id) => self.outgrown(id),
            None => Held::New,
        };
        let id = match found {
            Held::Kept(id) => {
                self.hand_on(id, id);
                id
            }
            Held::New => self.new_proj_walk(m, key, t, self.planned_through(m, through))?,
            Held::Continue(kept) => {
                let id = self.new_proj_walk(m, key, t, self.planned_through(m, through))?;
                self.wait_to_continue(id, *kept);
                if let Some(old) = held {
                    self.hand_on(old, id);
                }
                id
            }
        };
        let p = self
            .walk_mut(id)?
            .proj
            .as_mut()
            .ok_or_else(|| invariant("a projection's walk with no projection"))?;
        p.readers = p
            .readers
            .checked_add(1)
            .ok_or_else(|| invariant("a projection's readers past 32 bits"))?;
        Ok(id)
    }

    /// A new walk of projection `key` from day `t`, planned through day `through`, put under
    /// its key (refcore's `proj_walk`, its new `Walk`). E §4.3 step 1.
    ///
    /// # Errors
    ///
    /// The refusals the walk's first readings meet; `ENGINE-INVARIANT` for a walk the engine
    /// lacks.
    fn new_proj_walk(
        &mut self,
        m: &Reality,
        key: ProjKey,
        t: Day,
        through: Day,
    ) -> Result<usize, Stop> {
        let (base, point, c) = (key.0, key.1, key.2);
        let walk = self.continued(m, (base, point), (c, t, through), &key.3)?;
        let id = self.walks.len();
        self.walks.push(walk);
        #[cfg(feature = "counters")]
        self.counts.add(crate::Unit::Walk);
        self.proj_walks.insert(key, id);
        Ok(id)
    }

    /// A projection's read of walk `id` ended, with `stop` if it stopped: when no other read
    /// holds the walk it is freed, and its key with it, its memory released as its scope ends,
    /// or with forks on kept for the projection's next read (`fork.rs`, P §2.5); a read cut
    /// short past the counted depth keeps it, to walk on when read again (P §3.5, §1 item 9,
    /// D1-6; E §4.3; R-16).
    fn end_projection(&mut self, id: usize, stop: Option<&Stop>) -> Result<(), Stop> {
        let walk = self.walk_mut(id)?;
        let p = walk
            .proj
            .as_mut()
            .ok_or_else(|| invariant("a projection's walk with no projection"))?;
        p.readers = p
            .readers
            .checked_sub(1)
            .ok_or_else(|| invariant("a projection's read ended twice"))?;
        // a walk being walked has a reader still: every walk of a projection's walk is a
        // read's (`projected_bal`, explain's `projection_walk`), which holds it
        if stop == Some(&Stop::Deep) || p.readers > 0 {
            return Ok(());
        }
        self.park_projection(id)
    }

    /// A new projection's walk of cut `c` from day `t`, continuing walk `base` after `point`:
    /// each place starts as that walk stood there, and a place's first reading is the one its
    /// cut sees, else the walk's it continues (refcore's `Walk(base=…, point=…)` and
    /// `anchor_question`). E §4.3 step 1, L §8.1.
    fn continued(
        &mut self,
        m: &Reality,
        (base, point): (usize, At),
        (c, t, through): (Day, Day, Day),
        left_out: &BTreeSet<String>,
    ) -> Result<Walk, Stop> {
        let world = self.walk(base)?.world;
        let mut first_reading = crate::book::first_readings(m, (c, world), &mut self.entries)?;
        let from = self.walk(base)?;
        let mut states: BTreeMap<(String, String), St> = BTreeMap::new();
        for (place, unit) in from.logs.keys() {
            let (st, _) = from.state(m, place, unit, point);
            states.insert((place.clone(), unit.clone()), st);
        }
        let mut levels = vec![states];
        let root = match &from.proj {
            None => (from.cut, from.start),
            Some(p) => {
                levels.extend(p.levels.iter().cloned());
                p.root
            }
        };
        for (place, day) in &from.first_reading {
            first_reading.entry(place.clone()).or_insert(*day);
        }
        let projected = Projected {
            base,
            point,
            left_out: left_out.clone(),
            levels,
            root,
            world: from.world,
            through,
            readers: 0,
        };
        Ok(Walk::projection(c, (t, m.end), projected, first_reading))
    }

    /// A projection's walk walked through day `d` (refcore's `run_to`). E §4.3.
    ///
    /// # Errors
    ///
    /// The refusal the walk met; `Deep` while a cell it needs waits on the work stack;
    /// `NotBuilt` for a read of the walk while it is walked.
    fn walk_projection(&mut self, m: &Reality, id: usize, d: Day) -> Result<(), Stop> {
        if self.walking.contains(&id) {
            return Err(Stop::NotBuilt("a read of a walk while it is walked"));
        }
        self.walking.insert(id);
        let walked = self.advance_to(m, id, Some(d));
        self.walking.remove(&id);
        walked
    }

    /// The `left out:` line of each move the projection leaves out with an instance dated in
    /// its window t through d (refcore's `proj_regs`). L §5.14.1, §8.2; E §4.3 step 3.
    fn proj_regs(&mut self, id: usize, t: Day, d: Day) -> Result<(), Stop> {
        let lines = left_out_lines(self.walk(id)?.plan.counted(), (t, (d, d)))?;
        for line in lines {
            self.note("left out", line, String::new())?;
        }
        Ok(())
    }
}

/// A range's ends and step as written, `a .. b step s` (L §2.3 `bind`).
pub(crate) type RangeText = (Expr, Expr, Option<Expr>);

/// The range and the term of a `min` E §4.3 reads as one range minimum, `min(bal(x, d) from
/// t [with uncertain] for d in a .. b step 1 day)`: one binding, a range of days stepped by
/// one day with no `where`, `on` or `over`; its term the projection's balance of the bound
/// day at its end, whose place and start don't read the bound day; no `ties by` or `random
/// at`. None for any other `min`, which is the aggregate, term by term (L §5.11). L §5.14.1,
/// E §4.3.
pub(crate) fn lowest_shape(agg: &Agg) -> Option<(&RangeText, &Bal)> {
    let (AggFn::Min, [bind], Some(Expr::Bal(read)), None) =
        (agg.func, agg.binds.as_slice(), &agg.term, &agg.ties)
    else {
        return None;
    };
    let (Domain::Range(range), None, None, None) =
        (&bind.domain, &bind.on, &bind.over, &bind.filter)
    else {
        return None;
    };
    let ([Expr::Name(day)], Some(from), None) = (read.args.as_slice(), &read.proj.from, &read.of)
    else {
        return None;
    };
    let clauses = !read.start && !read.modelled && read.proj.random.is_none();
    let free = !reads_name(&read.place, &bind.var) && !reads_name(from, &bind.var);
    let shape = *day == bind.var && clauses && free && one_day_step(range.2.as_ref());
    shape.then_some((&**range, &**read))
}

/// Whether a range's step is written `1 day`. L §2.3 `bind`, §5.6.
fn one_day_step(step: Option<&Expr>) -> bool {
    let Some(Expr::Lit(Lit::Num(n))) = step else {
        return false;
    };
    let one = |q: &Num| q.compare(&Num::int(1)) == Ok(Ordering::Equal);
    let day = n.unit.as_ref().is_some_and(
        |u| matches!(u.terms.as_slice(), [term] if term.base == "day" && one(&term.power)),
    );
    day && one(&n.value)
}

/// The first and last of a range's days, where every value is a day with no hole of its own;
/// none for a range of no day or of other values. L §5.6.
fn first_and_last(values: &[(Value, Option<Hole>)]) -> Option<(Day, Day)> {
    let mut days = values.iter().map(|value| match value {
        (Value::Day(d), None) => Some(*d),
        _ => None,
    });
    let first = days.next()??;
    let mut last = first;
    for d in days {
        last = d?;
    }
    Some((first, last))
}

/// A place's own unit, for a read that names none: `LOAD-UNIT` for a place of unit `any`
/// (refcore's `m_bal_unit`, with no unit written). L §5.10.
pub(crate) fn own_unit(m: &Reality, place: &str) -> Result<String, Stop> {
    m.things
        .get(place)
        .and_then(|t| m.place_unit(t))
        .filter(|u| u != "any")
        .ok_or_else(|| {
            Stop::Refused(Refusal::new(
                Load::Unit.at_run(),
                format!("bal({place}, d) of a place of unit any states its unit: bal(x, u, d)"),
            ))
        })
}

/// A run-time refusal (L §8.4).
fn refuse(code: Run, message: String) -> Stop {
    Stop::Refused(Refusal::new(Code::Run(code), message))
}

#[cfg(test)]
mod tests {
    use crate::api::{Asks, Files, Given, Request, run};

    /// The values ask `name` of `text` prints, each row of an ask over keys its own.
    fn values(text: &str, name: &str) -> Vec<String> {
        let given = vec![Given {
            path: "g6.tally".to_owned(),
            bytes: Some(text.as_bytes().to_vec()),
        }];
        let request = Request::new(Asks::Named(vec![name.to_owned()]));
        let answer = run(Files::new(given), &request).expect("an answer");
        let lines = answer.lines();
        let said = lines.iter().filter(|line| line.starts_with(name));
        said.filter_map(|line| line.split_once(": "))
            .map(|(_, value)| value.to_owned())
            .collect()
    }

    /// The head of each text here: k buys 20.00 PLN of units a month through May, its cash at
    /// a broker.
    const HEAD: &str = r#"model g6
  tally 2
  on 2026-06-30
  start 2026-01-01
  end 2026-12-31
source s "invented"
unit PLN: currency minor 0.01
unit etf "a unit"
kind brokers: place any signed outside
kind buys: event certain
  leg cash: PLN
  leg units: etf
place k: accounts PLN lives 2026-01-01..
place sav: accounts PLN lives 2026-01-01..
place u: holdings etf lives 2026-01-01..
place bro: brokers lives 2026-01-01..
place world: outside lives 1900-01-01..
input price: num PLN/etf
input each: money PLN
input half: num
input dom: int
input a: date
input b: date
input c: date
input last: month
move buy[m in months where m <= last]: buys
  on day_of(m, dom)
  leg cash from k to bro amount each
  leg units from world to u amount each / price
version v
  cite s
  governs always
  known 2026-01-01
  opening[k] = 1000 PLN at 2026-01-01 start
  opening[sav] = 100 PLN at 2026-01-01 start
  opening[u] = 0 at 2026-01-01 start
  price = 10
  each = 20 PLN
  half = 0.5
  dom = 10
  last = 2026-05
  a = 2026-01-31
  b = 2026-06-20
  c = 2026-07-20
"#;

    /// `HEAD` with a fee on b paid out of k: `before` its text, `line` one of its own, the
    /// places it reads, its amount; the plan's balance, and the forecast's from every day.
    fn fee((before, line): (&str, &str), reads: &str, amount: &str) -> String {
        format!(
            "{HEAD}{before}move fee: transfers\n  on b\n{line}  reads {reads}\n  leg cash from k \
             to world amount {amount}\nask plan: bal(k, 2026-12-31)\nask fore: \
             bal(k, 2026-12-31) from t for t in 2026-01-01 .. 2026-06-20 step 1 day\n"
        )
    }

    #[test]
    fn a_forecast_that_leaves_nothing_out_equals_the_plan_it_continues() {
        // E §4.3 step 1: a rule on 2026-06-20 that reads January's end, 20.00 PLN, however it
        // reads it; the judge is the plan, and the forecast starts on every day before
        let none = ("", "");
        let by_def = ("def seen: money PLN = bal(bro, PLN, a)\n", "");
        let by_law = ("def seen: money PLN = bal(bro, PLN, a) at a\n", "");
        let by_when = ("", "  when bal(bro, PLN, a) == each\n");
        let whole = |read: &str| format!("round({read}, minor(PLN), half-up)");
        let mean = whole("mean(bal(bro, PLN, d) for d in a .. a step 1 day)");
        let low = "min(bal(bro, PLN, d) for d in a .. b - 1 step 1 day)";
        let ahead = "min(bal(bro, PLN, d) from a for d in a .. b step 1 day)";
        for (way, text) in [
            ("a day's end", fee(none, "u", &whole("bal(u, a) * price"))),
            (
                "its start",
                fee(none, "u", &whole("bal(u, a start) * price")),
            ),
            (
                "a value",
                fee(none, "u", &whole("(value(u, a) in PLN by price)")),
            ),
            (
                "each unit",
                fee(none, "bro", &whole("(value(bro, a) in PLN by price)")),
            ),
            ("a mean", fee(none, "bro", &mean)),
            ("a lowest", fee(none, "bro", low)),
            ("a def", fee(by_def, "bro", "seen")),
            ("a def at a law date", fee(by_law, "bro", "seen")),
            ("a when", fee(by_when, "bro", "each")),
            ("a projection", fee(none, "bro", ahead)),
        ] {
            assert_eq!(values(&text, "plan"), ["880.00 PLN"], "{way}: the plan");
            let fore = values(&text, "fore");
            assert_eq!(fore.len(), 171, "{way}: one a start");
            assert!(fore.iter().all(|v| v == "880.00 PLN"), "{way}: {fore:?}");
        }
    }

    #[test]
    fn a_projections_balance_at_the_start_of_a_day_counts_the_days_before_it() {
        // L §5.10: before day d's movements; the start of t is the starting balance. May's buy
        // is on the 10th, and the rule on b reads its start through its own projection
        let asks = "ask later: bal(k, 2026-05-10 start) from 2026-04-20\n\
                    ask first: bal(k, 2026-05-10 start) from 2026-05-10\n\
                    ask whole: bal(k, 2026-05-10) from 2026-05-10\n\
                    ask booked: bal(k, 2026-05-10 start)\n";
        let amount = "bal(bro, PLN, day_of(last, dom) start) from a";
        let text = format!("{}{asks}", fee(("", ""), "bro", amount));
        assert_eq!(values(&text, "later"), ["920.00 PLN"], "four buys");
        assert_eq!(values(&text, "first"), ["920.00 PLN"], "the start of t");
        assert_eq!(values(&text, "whole"), ["900.00 PLN"], "the day's own too");
        assert_eq!(values(&text, "booked"), ["920.00 PLN"], "the plan's");
        assert_eq!(values(&text, "plan"), ["820.00 PLN"], "a rule's");
    }

    #[test]
    fn a_projection_inside_one_from_the_same_day_counts_that_day_once() {
        // E §4.3 step 1: `first` runs after b's salary, and in its projection `late` projects
        // from b's start, which the main walk holds: the 20.00 PLN come in once, so `late` pays
        // half of 120.00
        let text = format!(
            "{HEAD}move salary: transfers\n  on b\n  leg cash from world to sav amount each\n\
             move late: transfers\n  on c\n  reads sav\n  leg cash from sav to bro amount \
             round((bal(sav, c) from b) * half, minor(PLN), half-up)\nmove first: transfers\n  \
             on b\n  reads bro\n  leg cash from k to world amount bal(bro, PLN, c) from b\n\
             ask paid: first.cash.amount, late.cash.amount\nask ends: \
             bal(k, 2026-12-31) from 2026-06-01, bal(k, 2026-12-31)\n"
        );
        assert_eq!(
            values(&text, "paid"),
            ["(160.00 PLN, 60.00 PLN)"],
            "half of 120.00"
        );
        assert_eq!(
            values(&text, "ends"),
            ["(740.00 PLN, 740.00 PLN)"],
            "forecast and plan"
        );
    }

    #[test]
    fn a_forecast_counts_no_pad_of_a_reading_after_its_start() {
        // L §5.14.1: observations and anchors after t unused; E §4.3 step 1: the walk behind is
        // read up to the point the forecast starts after. The rule on b counts the pads by then
        let read = |day: &str, left: &str| {
            format!(
                "version w{left}\n  cite s\n  governs always\n  known 2026-{day}\n  pad k from \
                 world\n  stated[k] = {left} PLN at 2026-{day} end\n"
            )
        };
        let text = format!(
            "{HEAD}move counted: transfers\n  on b\n  reads pads\n  leg cash from sav to world \
             amount each * count(p in pads over a .. b)\n{}{}ask plan: bal(sav, 2026-12-31)\n\
             ask feb: bal(sav, 2026-12-31) from 2026-02-10\n\
             ask mar: bal(sav, 2026-12-31) from 2026-03-15\n",
            read("02-27", "970"),
            read("04-30", "930")
        );
        assert_eq!(values(&text, "plan"), ["60.00 PLN"], "two pads");
        assert_eq!(values(&text, "feb"), ["100.00 PLN"], "none known yet");
        assert_eq!(values(&text, "mar"), ["80.00 PLN"], "February's");
    }

    #[test]
    fn a_place_that_ends_in_a_forecast_is_tested_as_the_plan_tests_it() {
        // E §4.2 step 5 in a projection's walk (ruling 61): `old` and `two` end on 2026-06-30
        // holding what nothing moved since the forecast's start, `void` ends empty, `late` ends
        // after it; each read in the plan, then from 2026-05-01. The rule on b reads `old` too
        let june = "lives 2026-01-01..2026-06-30\n";
        let places = format!(
            "unit EUR: currency minor 0.01\nplace old: accounts PLN {june}place void: accounts PLN \
             {june}place late: accounts PLN lives 2026-01-01..2026-09-30\nplace two: brokers \
             {june}input euro: money EUR\nplace world:"
        );
        let base = format!(
            "{}  opening[old] = 50 PLN at 2026-01-01 start\n  opening[void] = 20 PLN at 2026-01-01 \
             start\n  opening[late] = 50 PLN at 2026-01-01 start\n  euro = 7 EUR\nmove paid: \
             transfers\n  on a\n  leg cash from world to two amount euro\nmove through: transfers\n  \
             on a\n  leg cash from world to two amount each\nmove back: transfers\n  on b\n  leg cash \
             from two to world amount each\nmove swept: transfers\n  on b\n  leg cash from void to \
             world amount each\n",
            HEAD.replace("place world:", &places)
        );
        let ended = "refused: RUN-LIFESPAN old ends on 2026-06-30 holding 50.00 PLN";
        let euros = "refused: RUN-LIFESPAN two ends on 2026-06-30 holding 7.00 EUR";
        let may = " from 2026-05-01";
        let sum = |from: &str| format!("bal(sav, 2026-06-30){from} + bal(old, 2026-06-30){from}");
        let low = |from: &str| {
            format!("min(bal(old, d){from} for d in 2026-06-28 .. 2026-06-30 step 1 day)")
        };
        let one = |read: &str| (format!("bal({read})"), format!("bal({read}){may}"));
        for (what, (plan, fore), said) in [
            ("alone", one("old, 2026-06-30"), ended),
            ("in a sum", (sum(""), sum(may)), ended),
            ("in a lowest", (low(""), low(may)), ended),
            ("the unit it holds", one("two, EUR, 2026-06-30"), euros),
            ("the unit at zero", one("two, PLN, 2026-06-30"), "0.00 PLN"),
            ("empty at its end", one("void, 2026-06-30"), "0.00 PLN"),
            ("it ends later", one("late, 2026-06-30"), "50.00 PLN"),
            ("the day before", one("old, 2026-06-29"), "50.00 PLN"),
        ] {
            let text =
                format!("{base}ask plan: {plan}\nask fore: bal(sav, 2026-08-31){may}, {fore}\n");
            assert_eq!(values(&text, "plan"), [said], "{what}: the plan");
            let both = format!("(100.00 PLN, {said})");
            assert_eq!(values(&text, "fore"), [both], "{what}: past the end");
        }
        let rule = fee(("", ""), "old", "bal(old, end_of(last + 1)) from b").replace(HEAD, &base);
        assert_eq!(values(&rule, "plan"), [ended], "a decision's: the plan");
        let fore = values(&rule, "fore");
        assert_eq!(fore.len(), 171, "a decision's: one a start");
        assert!(fore.iter().all(|v| v == ended), "a decision's: {fore:?}");
    }

    /// `HEAD` with places that end on b: `old`, holding 60.00 then, `box[p1]` 30.00 and
    /// `box[p2]` nothing; `rule`, and the ends of sav and `place` in the plan and from three days.
    fn ending(rule: &str, place: &str) -> String {
        let places = "place old: accounts PLN lives 2026-01-01..2026-06-20\nindex ns = [p1, \
                      p2]\nplace box[n in ns]: accounts PLN lives 2026-01-01..2026-06-20\ninput \
                      cent: money PLN\ninput came: date\ninput on_day[n in ns]: date\nplace world:";
        let read = |from: &str| format!("bal(sav, 2026-12-31){from}, bal({place}, b){from}");
        format!(
            "{}  opening[old] = 40 PLN at 2026-01-01 start\n  opening[box[p1]] = 30 PLN at \
             2026-01-01 start\n  opening[box[p2]] = 0 PLN at 2026-01-01 start\n  cent = 0.01 PLN\n  \
             came = 2026-06-10\n  on_day[p1] = 2026-06-10\n  on_day[p2] = 2026-06-20\nmove inn: \
             transfers\n  on came\n  leg cash from world to old amount each\n{rule}ask plan: \
             {}\nask fore: {} for t in [2026-01-01, 2026-06-10, 2026-06-20]\n",
            HEAD.replace("place world:", places),
            read(""),
            read(" from t")
        )
    }

    #[test]
    fn a_place_whose_movement_a_forecast_leaves_out_is_not_tested_in_it() {
        // E §4.3 step 3, §4.2 step 5 (ruling 65): `sweep` on b empties `old` by its own forecast,
        // which leaves `sweep` out; the plan tests `old`, and so does every forecast that leaves
        // out nothing of it
        let sweep = |line: &str, reads: &str, amount: &str| {
            format!(
                "move sweep: transfers\n  on b\n{line}  reads {reads}\n  leg cash from old to sav \
                 amount {amount}\n"
            )
        };
        let old = |amount: &str| sweep("", "old", amount);
        let boxes = |day: &str, reads: &str, amount: &str| {
            format!(
                "move sweep[n in ns]: transfers\n  on {day}\n  reads {reads}\n  ties by \
                 pos(n)\n  leg cash from box[n] to sav amount {amount}\n"
            )
        };
        let own = "bal(old, b) from b";
        let when = format!("  when ({own}) > each\n");
        let some = "move some: transfers\n  on b\n  leg cash from old to k amount each\n";
        let all = ["160.00 PLN", "0.00 PLN"];
        let left = "refused: RUN-LIFESPAN old ends on 2026-06-20 holding 20.00 PLN";
        let grosz = "refused: RUN-LIFESPAN old ends on 2026-06-20 holding 0.01 PLN";
        let full = "refused: RUN-LIFESPAN old ends on 2026-06-20 holding 60.00 PLN";
        let boxed = "refused: RUN-LIFESPAN box[p1] ends on 2026-06-20 holding 10.00 PLN";
        let other = sweep("", "old, k", &format!("({own}) + (bal(k, b) from b)"));
        for (way, rule, place, said) in [
            ("its own day", old(own), "old", all),
            ("before an arrival", old("bal(old, b) from a"), "old", all),
            (
                "the day's start",
                old("bal(old, b start) from a"),
                "old",
                all,
            ),
            ("no forecast", old("bal(old)"), "old", all),
            (
                "a def",
                format!("def rest: money PLN = {own}\n{}", old("rest")),
                "old",
                all,
            ),
            ("a when", sweep(&when, "old", own), "old", all),
            (
                "after another took a part",
                format!("{some}{}", old(own)),
                "old",
                ["140.00 PLN", "0.00 PLN"],
            ),
            (
                "a part of it",
                old(&format!("({own}) - each")),
                "old",
                ["140.00 PLN", left],
            ),
            (
                "all but a grosz",
                old(&format!("({own}) - cent")),
                "old",
                ["159.99 PLN", grosz],
            ),
            (
                "a rule of another place",
                other.replace("from old to", "from k to"),
                "old",
                [full, full],
            ),
            (
                "a place by its key",
                boxes("b", "box[n]", "bal(box[n], b) from b"),
                "box[p1]",
                ["130.00 PLN", "0.00 PLN"],
            ),
            (
                "its movement before the window",
                boxes(
                    "on_day[n]",
                    "box[n], box[p1]",
                    "min(each, bal(box[p1], b) from on_day[n])",
                ),
                "box[p1]",
                [boxed, boxed],
            ),
        ] {
            let text = ending(&rule, place);
            let said = format!("({})", said.join(", "));
            assert_eq!(
                values(&text, "plan"),
                std::slice::from_ref(&said),
                "{way}: the plan"
            );
            assert_eq!(values(&text, "fore"), vec![said; 3], "{way}: from each day");
        }
    }

    #[test]
    fn a_forecast_inside_one_that_leaves_a_place_out_does_not_test_its_end() {
        // E §4.3 steps 1 and 3, §4.2 step 5 (ruling 74): `close` on a empties `box[p1]` and
        // watches k, so its forecast leaves `close` out and runs `fee`, whose own forecast
        // starts from that walk, where the box still holds 30.00
        let close = |key: &str, day: &str, when: &str, reads: &str, leg: &str| {
            format!(
                "move close{key}: transfers\n  on {day}\n  when {when}\n  reads {reads}\n  leg cash \
                 from {leg}\n"
            )
        };
        let fee = |place: &str, through: &str| {
            format!(
                "move fee: transfers\n  on on_day[p1]\n  reads {place}\n  leg cash from world to k \
                 amount bal({place}, {through}) from on_day[p1]\n"
            )
        };
        let paid = "(bal(k, b) from a) > cent";
        let own = "box[p1] to sav amount bal(box[p1], b) from a";
        let sweep = close("", "a", paid, "box[p1], k", own);
        let other = close("", "a", paid, "k", "k to sav amount each");
        let later = close(
            "[n in ns]",
            "if n == p1 then a else b",
            &format!("if n == p1 then {paid} else each > cent"),
            "k\n  ties by pos(n)",
            "(if n == p1 then k else box[p1]) to sav amount if n == p1 then each else cent",
        );
        let tip = "move tip: transfers\n  on b\n  reads box[p1]\n  leg cash from world to sav \
                   amount bal(box[p1], b) from b\n";
        let all = ["130.00 PLN", "0.00 PLN"];
        let held = "refused: RUN-LIFESPAN box[p1] ends on 2026-06-20 holding 30.00 PLN";
        let less = "refused: RUN-LIFESPAN box[p1] ends on 2026-06-20 holding 29.99 PLN";
        for (way, rules, said) in [
            ("two deep", format!("{sweep}{}", fee("box[p1]", "b")), all),
            (
                "three deep",
                format!("{sweep}{}{tip}", fee("sav", "b")),
                all,
            ),
            (
                "the inner one stops before the end",
                format!("{sweep}{}", fee("box[p1]", "b - 1")),
                all,
            ),
            (
                "the outer one leaves out another place's movement",
                format!("{other}{}", fee("box[p1]", "b")),
                [held, held],
            ),
            (
                "the outer one's movement of it comes after the inner one's start, and runs there",
                format!("{later}{}", fee("box[p1]", "b")),
                [less, less],
            ),
        ] {
            let text = ending(&rules, "box[p1]");
            let said = format!("({})", said.join(", "));
            let plan = values(&text, "plan");
            assert_eq!(plan, std::slice::from_ref(&said), "{way}: the plan");
            assert_eq!(values(&text, "fore"), vec![said; 3], "{way}: from each day");
        }
    }

    #[test]
    fn a_place_that_rests_on_what_a_forecast_leaves_out_is_not_tested_in_it() {
        // E §4.3 step 3, §4.2 step 5 (ruling 76): `put` on a books its own forecast of `box[p1]`,
        // which leaves `put` out; `close` empties the box on its last day only once it was paid
        let put = |to: &str| {
            format!(
                "move put: transfers\n  on a\n  reads box[p1]\n  leg cash from world to {to} amount \
                 bal(box[p1], b) from a\n"
            )
        };
        let close = |when: &str, reads: &str| {
            format!(
                "move close: transfers\n  on b\n  when {when} > cent\n  reads box[p1], {reads}\n  \
                 leg cash from box[p1] to sav amount bal(box[p1])\n"
            )
        };
        let legs = "move close: transfers\n  on b\n  reads put\n  leg cash from box[p1] to sav \
                    amount put.cash.amount\n";
        let pass = "move pass: transfers\n  on on_day[p1]\n  when bal(jar) > cent\n  reads jar\n  \
                    leg cash from world to jug amount each\n";
        let early = "move early: transfers\n  on a\n  when (bal(sav, b) from a) > cent\n  reads \
                     sav\n  leg cash from box[p1] to k amount cent\nmove late: transfers\n  on \
                     on_day[p1]\n  reads box[p1]\n  leg cash from world to sav amount bal(box[p1], \
                     b) from on_day[p1]\n";
        let kind = "sum(bal(q) for q in jars over ..)";
        let all = ["130.00 PLN", "0.00 PLN"];
        let held = "refused: RUN-LIFESPAN box[p1] ends on 2026-06-20 holding 30.00 PLN";
        let less = "refused: RUN-LIFESPAN box[p1] ends on 2026-06-20 holding 29.99 PLN";
        for (way, rules, said) in [
            (
                "a when on the place paid",
                format!("{}{}", put("jar"), close("bal(jar)", "jar")),
                all,
            ),
            (
                "through a def",
                format!(
                    "def seen: money PLN = bal(jar)\n{}{}",
                    put("jar"),
                    close("seen", "jar")
                ),
                all,
            ),
            (
                "a sum over a kind, one place of it declared",
                format!("{}{}", put("jar"), close(kind, "jug")),
                all,
            ),
            ("its leg's amount", format!("{}{legs}", put("jar")), all),
            (
                "three rules in a row",
                format!("{}{pass}{}", put("jar"), close("bal(jug)", "jug")),
                all,
            ),
            (
                "waiting for a place no movement left out touches",
                format!("{}{}", put("sav"), close("bal(jug)", "jug")),
                [held, held],
            ),
            (
                "a rule before the forecast reads what the forecast leaves out",
                early.to_owned(),
                [less, less],
            ),
        ] {
            let text = ending(&rules, "box[p1]")
                .replace(
                    "kind brokers:",
                    "kind jars: place PLN signed\nkind brokers:",
                )
                .replace(
                    "place world:",
                    "place jar: jars lives 2026-01-01..\nplace jug: jars lives \
                     2026-01-01..\nplace world:",
                )
                .replace(
                    "  cent = 0.01 PLN\n",
                    "  cent = 0.01 PLN\n  opening[jar] = 0 PLN at 2026-01-01 start\n  \
                     opening[jug] = 0 PLN at 2026-01-01 start\n",
                );
            let said = format!("({})", said.join(", "));
            let plan = values(&text, "plan");
            assert_eq!(plan, std::slice::from_ref(&said), "{way}: the plan");
            assert_eq!(values(&text, "fore"), vec![said; 3], "{way}: from each day");
        }
    }

    /// `HEAD` with a decision `first` on b, k's from what bro holds on c, and `late` on c, sav's
    /// from `amount`, `before` its defs; the plan's two balances, and the forecasts' from six
    /// days, the two of a day inside one ask.
    fn chain(before: &str, amount: &str) -> String {
        format!(
            "{HEAD}{before}move first: transfers\n  on b\n  reads bro\n  leg cash from k to world \
             amount bal(bro, PLN, c) from b\nmove late: transfers\n  on c\n  reads k\n  leg cash \
             from world to sav amount {amount}\nask plan: bal(k, 2026-12-31), \
             bal(sav, 2026-12-31)\nask back: bal(sav, 2026-12-31), bal(k, 2026-12-31)\nask fore: \
             bal(k, 2026-12-31) from t, bal(sav, 2026-12-31) from t for t in \
             [2026-01-01, 2026-01-31, 2026-02-01, 2026-06-19, 2026-06-20, 2026-06-30]\n"
        )
    }

    #[test]
    fn a_circle_met_while_a_decision_is_open_ends_with_it() {
        // E §4.3 Nesting: `first`'s forecast runs `late`, whose own starts before `first`, which
        // is being evaluated; `late` itself, a month later, reads a `first` that is done. Neither
        // reads what itself or a later one moves, so the plan holds no circle, from any day
        let low = "min(bal(k, d) from b for d in b .. c step 1 day)";
        let def = |read: &str| format!("def seen: money PLN = {read}\n");
        for (way, text) in [
            ("from the day of first", chain("", "bal(k, c) from b")),
            ("from a day before both", chain("", "bal(k, c) from a")),
            ("the lowest", chain("", low)),
            ("a def", chain(&def("bal(k, c) from b"), "seen")),
            (
                "a def at an earlier day",
                chain(&def("bal(k, c) from b at a"), "seen"),
            ),
            (
                "two days with first",
                chain("", "max(bal(k, c) from b, bal(k, c) from a)"),
            ),
        ] {
            let plan = ["(800.00 PLN, 900.00 PLN)"];
            assert_eq!(values(&text, "plan"), plan, "{way}: the plan");
            let back = ["(900.00 PLN, 800.00 PLN)"];
            assert_eq!(values(&text, "back"), back, "{way}: read the other way");
            let fore = values(&text, "fore");
            assert_eq!(fore, vec![plan[0]; 6], "{way}: from each day");
        }
    }

    #[test]
    fn two_decisions_that_read_each_other_are_refused_each_by_a_name() {
        // E §4.3 Nesting: at the cut of a forecast from b it is the inner one that comes back to
        // itself first, so each line names the other, and neither takes the first one's refusal
        let text = format!(
            "{HEAD}move first: transfers\n  on b\n  reads sav\n  leg cash from k to world amount \
             bal(sav, c) from b\nmove late: transfers\n  on c\n  reads k\n  leg cash from sav to \
             world amount bal(k, c) from b\nask plan: bal(k, 2026-12-31), bal(sav, 2026-12-31)\n"
        );
        assert_eq!(
            values(&text, "plan"),
            [
                "(refused: RUN-CYCLE late reads itself through a projection, refused: RUN-CYCLE \
              first reads itself through a projection)"
            ],
            "a true circle"
        );
    }

    #[test]
    fn a_when_read_in_a_days_circle_holds_its_move() {
        // L §5.14.1: the projection a `when` reads is its move's, in the look at the day's circle
        // too; an ask with no projection of its own holds none
        let text = format!(
            "{HEAD}move one: transfers\n  on b\n  reads k\n  leg cash from k to sav amount \
             round(bal(k) * half, minor(PLN), half-up)\nmove two: transfers\n  on b\n  \
             when bal(k, b) from b > each\n  reads k\n  leg cash from k to world amount each\n\
             ask plan: bal(k, 2026-12-31)\n"
        );
        assert_eq!(
            values(&text, "plan"),
            ["refused: RUN-ORDER decisions one and two read each other on 2026-06-20"],
            "the circle's own refusal"
        );
    }
}
