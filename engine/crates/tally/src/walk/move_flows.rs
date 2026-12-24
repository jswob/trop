//! A move's flows read by the walk: its movements dated in a span, a decision's as the walk ran them, its adjustments' settlements, and a leg the walk refused.
//! Spec: L §5.14.3 (`flows(m, span)`: its units, holes and refusals; a move's flows at some of
//! its keys or one leg; a modelled instance counted by the observations that stand in for it,
//! `open:` when none does; settlements dated in the span, `HOLE-CHANGED` where nothing
//! settles); §8.2 (the register: `unfulfilled:`, `left out:`, `adjustment:`, `open:`);
//! §8 (What a result reads: whose refusals a read of a leg meets); E §3.2 (the cells a leg's
//! refusal names), §4.2 step 5 (a refused leg refuses every read of it), §4.3 (a projection's
//! walk counts the runs of the walks it continues), §5 steps 5–6 (adjustments and their
//! settlements).
//! Twin: engine/tools/refcore/mreads.py (`flows_move`, `leg_refused`).
//! Invariants: a refused count keeps the register it met before the refusal, as refcore
//! registers while it counts; a leg refused by a walk a projection's walk continues is refused
//! in it too where it was refused before the projection's start, and a decision run there
//! counts in its `flows`; a movement as planned meets no refusal of a walk, so the walk's own
//! plan never turns on what it refuses; a place's flows are `flows.rs`'s.

use super::ends::{PADS, Refused, RefusedSet};
use super::flows::span_last;
use super::instance::{Amount, Dated, Exists, HoleSrc, Inst, Status};
use super::plan::{invariant, qty_value};
use super::point::{At, Step};
use super::reads::refuse;
use super::state::Walk;
use crate::base::{Refusal, Run};
use crate::book::{Adjustment, Fact, Obs, inst_side, once_obs, same_differ};
use crate::eval::{Collected, Ctx, Engine, Entries, Entry, Env, Legs, TraceKeep, UNSET_AXIS};
use crate::hole::{Hole, spread};
use crate::model::{Fulfils, KeyVal, MoveInfo, Node, NodeKind, Reality, Span, Target, Value};
use crate::num::Num;
use crate::syntax::{Expr, Key, Stop};
use crate::time::Day;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

impl Engine {
    /// A move's flows over a span: its movements dated in it, a decision's as the walk ran
    /// them, the adjustments nothing settles a hole (refcore's `flows_move`). What the count
    /// met reaches the reader even when the count is refused, as refcore registers while it
    /// counts. L §5.14.3, E §5, L §8.2.
    pub(super) fn flows_move(
        &mut self,
        m: &Reality,
        (mv, keys, leg): (&MoveInfo, &[Key], Option<&str>),
        (sp, fk): (&Span, Option<&Value>),
        env: &Env,
        ctx: Ctx,
    ) -> Result<Value, Stop> {
        let want = match self.move_keys(m, mv, keys, env, ctx)? {
            Err(h) => return Ok(Value::Hole(h)),
            Ok(k) => k,
        };
        let last = span_last(m, sp)?;
        self.trace_marks_forget();
        let insts = if mv.decision {
            Rc::new(self.decision_runs(m, mv, last, ctx)?)
        } else {
            // the instances at its keys, read narrowly at a past cut (fence F7)
            self.flows_instances(m, mv, (&want, sp), ctx.cut)?
        };
        self.trace_at_key(m, mv, (&want, sp), ctx)?;
        let mut acc = Counted::default();
        let counted = self.count_move(
            m,
            (mv, &want, leg, fk),
            (insts.as_slice(), sp, last),
            ctx,
            &mut acc,
        );
        self.absorb(&acc.met);
        counted?;
        let Counted {
            total,
            mut units,
            holes,
            legs,
            settle_unit,
            ..
        } = acc;
        if units.is_empty()
            && let Some(u) = settle_unit
        {
            units.insert(u);
        }
        if let Some(h) = spread(&holes.iter().map(Some).collect::<Vec<_>>()) {
            // a sum of its movements: under `partial`, linear in each hole leg's amount where
            // every hole is one, in one unit (L §5.18; tally 2.1.8 R15)
            let unit = match units.first() {
                Some(u) if units.len() == 1 => Some(u.clone()),
                Some(_) => None,
                None => static_unit(m, mv, leg),
            };
            if let Some(unit) = unit.filter(|_| ctx.partial && legs.len() == holes.len())
                && let Some(parts) = self.legs_linear(m, &legs)?
            {
                let sum = match &total {
                    Some(t) => t.clone(),
                    None => Num::zero(),
                };
                let known = qty_value(m, &sum, &unit)?;
                return crate::eval::lin_fold(m, &h, known, parts);
            }
            return Ok(Value::Hole(h));
        }
        if units.len() > 1 {
            let all: Vec<&str> = units.iter().map(String::as_str).collect();
            return Err(refuse(
                Run::Domain,
                format!("flows of {}: movements in {}", mv.id, all.join(" and ")),
            ));
        }
        let sum = match total {
            Some(t) => t,
            None => Num::zero(),
        };
        if let Some(u) = units.into_iter().next() {
            return qty_value(m, &sum, &u);
        }
        match static_unit(m, mv, leg) {
            Some(u) => qty_value(m, &sum, &u),
            None => Err(refuse(
                Run::Domain,
                format!(
                    "flows of {} over a span with no movement: its unit is unknown",
                    mv.id
                ),
            )),
        }
    }

    /// What a traced read of move `mv`'s flows at keys `want` over span `sp` prints of its
    /// instances' reads, the one read set (L §8.2 One read set; E §10; P20, P22): each one's
    /// at its key and in its span, or whose day is a hole, whole; one's at its key outside
    /// the span, its day's; none at another key ([`Engine::trace_keep`]).
    ///
    /// # Errors
    ///
    /// As [`Engine::move_instances`].
    fn trace_at_key(
        &mut self,
        m: &Reality,
        mv: &MoveInfo,
        (want, sp): (&[KeyVal], &Span),
        ctx: Ctx,
    ) -> Result<(), Stop> {
        if !self.tracing() || ctx.at.is_some() {
            return Ok(());
        }
        let insts = self.move_instances(m, mv, ctx.cut)?;
        let mut keep = Vec::with_capacity(insts.len());
        for i in insts.iter() {
            let part = if !i.keys.starts_with(want) {
                TraceKeep::Nothing
            } else if matches!(&i.day, Some(Dated::Day(d)) if !sp.contains(*d)) {
                TraceKeep::Day
            } else {
                TraceKeep::Whole
            };
            keep.push((i.id.clone(), part));
        }
        self.trace_keep((&mv.id, ctx.cut), &keep);
        Ok(())
    }

    /// A move's movements and adjustments counted into `acc`, in refcore's order: each
    /// instance's register and `unfulfilled:` before its legs, so a refusal that stops the
    /// count leaves in `acc` what it met before (refcore's `flows_move`, its loop, which
    /// registers as it goes). L §5.14.3, E §5 steps 5–6, L §8.2.
    fn count_move(
        &mut self,
        m: &Reality,
        (mv, want, leg, fk): (&MoveInfo, &[KeyVal], Option<&str>, Option<&Value>),
        (insts, sp, last): (&[Inst], &Span, Day),
        ctx: Ctx,
        acc: &mut Counted,
    ) -> Result<(), Stop> {
        // the tuples rows name stand in for by the name in every read over movements: one the
        // model doesn't hold, one that is none here, or one with no day of its own, a hole or a
        // refusal, is counted by its rows, on their own days, whatever its existence, legs or
        // amounts (L §5.19 l.1718; tally 2.3.1 rulings 22 (1), P1-C7, rulings 23 (b))
        let named = self.named_tuples(m, mv, want, ctx.cut)?;
        let mut by_rows: BTreeSet<String> = named.clone();
        for i in insts {
            by_rows.remove(&i.id);
        }
        for i in insts {
            if !i.keys.starts_with(want) {
                continue;
            }
            let dayless = !matches!(i.day, Some(Dated::Day(_)));
            if named.contains(&i.id) && (dayless || i.status == Status::None) {
                by_rows.insert(i.id.clone());
                continue;
            }
            // a movement the span doesn't count: what decided it is in the read set (L §8.2
            // One read set; P35 on #241)
            if i.status == Status::None {
                // read to be left out: every entry its reads gave, `held:` lines too
                // (refcore's `flows_move`; P35, P48 on #241), or the day that put it outside
                // the span (P20)
                let reads = self.uncounted_reads(m, i, sp, ctx)?;
                acc.met.merge(&reads);
                continue;
            }
            if i.status == Status::Uncertain {
                continue;
            }
            // a movement stated same whose sides' days fall on both sides of the span (N4)
            if let Some(h) =
                self.same_member_hole(m, inst_side(i), (i.day.as_ref(), sp, ctx.cut))?
            {
                // the day's hole holds the day's reads, not the amounts' (S3, P43 on #241)
                acc.met.merge(&i.day_coll);
                acc.holes.push(h);
                continue;
            }
            let day = match &i.day {
                // a refused movement on a hole day reaches every span refused: a refusal
                // outranks a hole (L §8.4, §8 What an operation decides; tally 2.3.1 R6)
                Some(Dated::Hole(_)) if i.err.is_some() => {
                    acc.met.merge(&i.coll);
                    return Err(i
                        .err
                        .clone()
                        .map_or_else(|| invariant("a refused instance"), Stop::Refused));
                }
                Some(Dated::Hole(h)) => {
                    acc.holes.push(h.clone());
                    continue;
                }
                Some(Dated::Day(d)) if sp.contains(*d) => Some(*d),
                Some(Dated::Day(_)) => {
                    let reads = self.uncounted_reads(m, i, sp, ctx)?;
                    acc.met.merge(&reads);
                    continue;
                }
                None => {
                    return Err(i
                        .err
                        .clone()
                        .map_or_else(|| invariant("an instance with no day"), Stop::Refused));
                }
            };
            if let Some(k) = fk
                && !for_period_of(i, k, (acc, &mut self.entries))?
            {
                continue;
            }
            if mv.decision && day.is_some_and(|d| d > m.end) {
                // never walked, so its amount reads a walk that doesn't hold its day (E §2)
                acc.holes.push(Hole::after_run(&i.id));
                continue;
            }
            if let Some(e) = self.s1_refusal(m, &i.id, ctx.cut)? {
                // an instance a `same` class fulfils with another: what reads it is refused
                // (L §5.19 One movement on two statements, P42)
                return Err(Stop::Refused(e));
            }
            if i.status == Status::Modelled {
                // what decided a decision exists at its point rests under the rows that stand
                // in for it (refcore's `flows_move`; L §8.2 One read set; G2's review B3)
                if mv.decision
                    && let Some(ex) = &i.exist_coll
                {
                    acc.met.merge(ex);
                }
                self.count_standing_in(m, i, leg, ctx.cut, acc)?;
                continue;
            }
            acc.met.merge(&i.coll);
            // a decision's run counted prints what it read, explained (E §10, L §8.2)
            self.trace_counted(m, i, ctx)?;
            // a refused result lists what it read like a value (L §8.2 One read set; 208.2)
            if let Some(err) = &i.err {
                return Err(Stop::Refused(err.clone()));
            }
            if let Exists::Unknown(h) = &i.exists {
                self.no_leg_refused(m, i, leg, ctx)?;
                acc.holes.push(h.clone());
                continue;
            }
            if i.status == Status::Past {
                acc.met.note(self.entry_id(Entry {
                    word: "unfulfilled",
                    text: i.id.clone(),
                    figure: String::new(),
                })?);
            }
            // flows of a movement stated same reads it from both sides: where they disagree it
            // is HOLE-SAME, never one side's figure (L §6.1; N4, P36 on #241); the day only for
            // membership, above, so the amounts answer (S2, P42, P43 on #241)
            let fact = match leg {
                Some(name) => Fact::Leg(name.to_owned()),
                None => Fact::Amounts,
            };
            if let Some(h) = self.same_hole(m, inst_side(i), &fact, ctx.cut)? {
                acc.holes.push(h);
                continue;
            }
            for lg in i.legs.iter().filter(|lg| wanted(leg, &lg.name)) {
                let q = match &lg.amount {
                    Amount::Refused(r) => return Err(Stop::Refused(r.clone())),
                    Amount::Hole(h) => {
                        acc.hole_leg(h, lg.src.as_deref());
                        continue;
                    }
                    Amount::Qty(q) => q,
                };
                let out = if q.is_zero() {
                    None
                } else {
                    self.leg_refused(m, (&i.id, &lg.name), ctx)?
                };
                if let Some(err) = out {
                    return Err(Stop::Refused(err));
                }
                acc.add(q, lg.unit.as_ref())?;
            }
        }
        for tid in &by_rows {
            self.count_by_rows(m, (mv, tid), (leg, fk), (sp, ctx.cut), acc)?;
        }
        if !mv.decision {
            let before = self.trace_walked();
            let mut settling = Vec::new();
            for adj in self.settled_move(m, mv, ctx.cut)? {
                if leg.is_some_and(|l| l != adj.leg.name) || !adj.inst_keys.starts_with(want) {
                    continue;
                }
                // a span that ends before its day reads no change
                let adj = if last < adj.day {
                    adj
                } else {
                    self.change_as_read(m, adj, ctx)?
                };
                count_adjustment(m, &adj, (sp, last), (acc, &mut self.entries))?;
                settling.extend(settling_in(&adj, sp));
            }
            // the adjustments are measured apart, a structure no walk form prints: a traced
            // read holds their holes and the rows settling them in its span (E §10; P20, P37)
            self.trace_walked_back(before);
            self.trace_settling(m, &settling, ctx.cut)?;
        }
        Ok(())
    }

    /// Nothing, where no leg `leg` of instance `i`, whose existence is a hole, is refused: a
    /// refusal and a hole that both reach a sum refuse it (L §8 What an operation decides).
    /// E §4.2 step 5.
    ///
    /// # Errors
    ///
    /// The first such leg's refusal.
    fn no_leg_refused(
        &mut self,
        m: &Reality,
        i: &Inst,
        leg: Option<&str>,
        ctx: Ctx,
    ) -> Result<(), Stop> {
        for lg in i.legs.iter().filter(|lg| wanted(leg, &lg.name)) {
            if let Some(err) = self.refused_field(m, i, &lg.name, ctx)? {
                return Err(Stop::Refused(err));
            }
        }
        Ok(())
    }

    /// The instances of move `mv` at keys starting `want` that rows name under cut `cut`, by
    /// id, by the name alone (refcore's `flows_move`, its `named`). L §5.19 Links (tally 2.3.1
    /// rulings 22 (1)).
    ///
    /// # Errors
    ///
    /// As [`Engine::observations`].
    fn named_tuples(
        &mut self,
        m: &Reality,
        mv: &MoveInfo,
        want: &[KeyVal],
        cut: Day,
    ) -> Result<BTreeSet<String>, Stop> {
        let mut named = BTreeSet::new();
        for o in self.observations(m, cut)? {
            if let Some(Fulfils::Instance(mid, keys)) = &o.fulfils
                && *mid == mv.id
                && keys.starts_with(want)
            {
                named.insert(crate::book::inst_id(mid, keys));
            }
        }
        Ok(named)
    }

    /// The flows of tuple `tid` of move `mv`, counted by the rows that name it, each on its own
    /// day in span `sp`, for the named tuple's period under `for k`; rows stated `same` counted
    /// once, their disagreement on the leg its `HOLE-SAME` (refcore's `flows_move`, its
    /// `by_rows`). L §5.19 l.1718, §5.14.3 (tally 2.3.1 rulings 22 (1), P1-C6, P1-C7).
    ///
    /// # Errors
    ///
    /// As [`Engine::obs_links_for`]; a refused leg amount.
    fn count_by_rows(
        &mut self,
        m: &Reality,
        (mv, tid): (&MoveInfo, &str),
        (leg, fk): (Option<&str>, Option<&Value>),
        (sp, cut): (&Span, Day),
        acc: &mut Counted,
    ) -> Result<(), Stop> {
        let ids = self.obs_links_for(m, tid, cut)?;
        let all = self.observations(m, cut)?;
        let obs: Vec<Obs> = all
            .iter()
            .filter(|o| ids.contains(&o.id))
            .cloned()
            .collect();
        let Some(Fulfils::Instance(_, keys)) = obs.first().and_then(|o| o.fulfils.clone()) else {
            return Ok(());
        };
        let period = match fk {
            Some(_) => self.named_for(m, mv, &keys, cut)?,
            None => None,
        };
        let groups = self.same_groups(m, cut)?;
        for (first, rest) in once_obs(&groups, &obs) {
            let others: Vec<&Obs> = rest.iter().filter_map(|&k| obs.get(k)).collect();
            let Some(o) = obs.get(first) else {
                return Err(invariant("a same group with no first row"));
            };
            acc.met.merge(&o.coll);
            for x in &others {
                acc.met.merge(&x.coll);
            }
            if let Some(k) = fk {
                match &period {
                    Some(Value::Hole(h)) => {
                        acc.holes.push(h.clone());
                        continue;
                    }
                    Some(p) if p == k => {}
                    Some(_) | None => continue,
                }
            }
            if let Some(h) = same_differ(m, o, &others, leg)? {
                acc.holes.push(h);
                continue;
            }
            if !sp.contains(o.day) {
                continue;
            }
            for lg in o.legs.iter().filter(|lg| wanted(leg, &lg.name)) {
                match &lg.amount {
                    Amount::Qty(q) => acc.add(q, lg.unit.as_ref())?,
                    Amount::Hole(h) => acc.holes.push(h.clone()),
                    Amount::Refused(r) => return Err(Stop::Refused(r.clone())),
                }
            }
        }
        Ok(())
    }

    /// A modelled instance's flows: the observations that stand in for it on its covered
    /// day, `open:` when none does; rows stated `same` are one movement, counted once, and
    /// where they disagree on the leg read its `HOLE-SAME` (refcore's `flows_move`, its
    /// modelled past). L §5.14.3, §5.19, §6.1.
    fn count_standing_in(
        &mut self,
        m: &Reality,
        i: &Inst,
        leg: Option<&str>,
        cut: Day,
        acc: &mut Counted,
    ) -> Result<(), Stop> {
        let obs = self.standing_in(m, i, cut)?;
        if let Some(bad) = self.bad_links.get(&(cut, i.id.clone())) {
            // its realised movement rests on a refused record (L §5.19, §8.4)
            return Err(Stop::Refused(bad.clone()));
        }
        if obs.is_empty() {
            acc.met.note(self.entry_id(Entry {
                word: "open",
                text: i.id.clone(),
                figure: String::new(),
            })?);
            // what the balance lists of it: its reads, as its mark carries them (S5, P43 on
            // #241; L §8.2 One read set)
            acc.met.merge(&i.coll);
        }
        let groups = self.same_groups(m, cut)?;
        for (first, rest) in once_obs(&groups, &obs) {
            let others: Vec<&Obs> = rest.iter().filter_map(|&k| obs.get(k)).collect();
            let Some(o) = obs.get(first) else {
                return Err(invariant("a same group with no first row"));
            };
            acc.met.merge(&o.coll);
            for x in &others {
                acc.met.merge(&x.coll);
            }
            if let Some(h) = same_differ(m, o, &others, leg)? {
                acc.holes.push(h);
                continue;
            }
            for lg in o.legs.iter().filter(|lg| wanted(leg, &lg.name)) {
                // a leg whose amount is a hole adds that hole to the sum
                match &lg.amount {
                    Amount::Qty(q) => acc.add(q, lg.unit.as_ref())?,
                    Amount::Hole(h) => acc.holes.push(h.clone()),
                    Amount::Refused(r) => return Err(Stop::Refused(r.clone())),
                }
            }
        }
        Ok(())
    }

    /// A move's keys as written in a flows read: all of them, or none (refcore's
    /// `flows_move`, its keys). L §5.14.3.
    fn move_keys(
        &mut self,
        m: &Reality,
        mv: &MoveInfo,
        keys: &[Key],
        env: &Env,
        ctx: Ctx,
    ) -> Result<Result<Vec<KeyVal>, Hole>, Stop> {
        if keys.is_empty() {
            return Ok(Ok(Vec::new()));
        }
        let Some(binds) = mv.binds.get(..keys.len()) else {
            return Err(Stop::NotBuilt("flows of a move at more keys than it binds"));
        };
        let mut given = Vec::with_capacity(keys.len());
        for key in keys {
            let Key::Expr(e) = key else {
                return Err(Stop::NotBuilt("`*` in a move's keys"));
            };
            given.push(self.given_key(m, e, env, ctx)?);
        }
        self.make_keys(m, &mv.id, binds, given, ctx)
    }

    /// A decision move's runs a flows read counts: the main walk's, or inside a decision the
    /// running walk's and the walks' it continues, before its point; an instance whose day is
    /// a hole counted as that hole, and one whose day is refused as its refusal, in any span
    /// (L §8.4, tally 2.1.6); one refused by its key's `where` is a run (refcore's
    /// `flows_move`, its decisions). L §5.14.1, §5.14.3, E §4.3.
    fn decision_runs(
        &mut self,
        m: &Reality,
        mv: &MoveInfo,
        last: Day,
        ctx: Ctx,
    ) -> Result<Vec<Inst>, Stop> {
        let (id, limit) = match ctx.at {
            Some(at) => {
                let t = at.point.day;
                if last > t {
                    return Err(refuse(
                        Run::Future,
                        format!(
                            "a decision on {} reads flows of {} through {}, after its day",
                            t.text(),
                            mv.id,
                            last.text()
                        ),
                    ));
                }
                (at.walk, (last == t).then_some(at.point))
            }
            // a traced read prints what the runs read, not the walk (E §10)
            None => (self.decided_walk(m, ctx.cut, &[mv])?, None),
        };
        let mut out = Vec::new();
        for i in self.move_instances(m, mv, ctx.cut)?.iter() {
            let Some(run) = self.chain_run(id, &i.id)? else {
                // an instance no walk ran: its day a hole, or after the run's end (E §2)
                let unwalked = match i.day {
                    Some(Dated::Day(d)) => d > m.end,
                    Some(Dated::Hole(_)) | None => true,
                };
                if unwalked && i.exists != Exists::No {
                    out.push(i.clone());
                }
                continue;
            };
            if limit.is_some_and(|l| run.point >= l) {
                continue;
            }
            out.push(run.inst.clone());
        }
        Ok(out)
    }

    /// The refusal a read in `ctx` meets of leg `leg` of movement `movement` (L §8 What a result
    /// reads): an ask's, the finished walk's, or where that walk reads an axis the timeline sets
    /// no option of, each combination's walk's; a decision's, what the walk it runs in and those
    /// it continues refused so far; a movement's read again as a walk books it, that walk's so
    /// far; none for a movement as planned. A load refusal met at run and `ENGINE-INVARIANT`
    /// stop the read (R-66). Refcore's `leg_refused`. E §3.2, §3.3, §4.2 step 5, §4.3.
    pub(crate) fn leg_refused(
        &mut self,
        m: &Reality,
        (movement, leg): (&str, &str),
        ctx: Ctx,
    ) -> Result<Option<Refusal>, Stop> {
        // an explanation prints the leg as its instance's, traced as the instance was, refused or
        // not: the walk that refused it is named by the refusal and the register (E §10)
        let back = self.trace_walked();
        let read = self.leg_refusal(m, &(movement.to_owned(), leg.to_owned()), ctx);
        self.trace_walked_back(back);
        read
    }

    /// [`Engine::leg_refused`]'s read, the walk noted as a cause of what is traced. E §3.2, §3.3,
    /// §4.2 step 5, §4.3.
    fn leg_refusal(
        &mut self,
        m: &Reality,
        wanted: &(String, String),
        ctx: Ctx,
    ) -> Result<Option<Refusal>, Stop> {
        let walk = if ctx.at.is_none() && ctx.legs == Legs::Finished {
            if let Some(each) = self.refused_by_each(wanted, ctx.cut) {
                return Ok(self.refusal_taken(each?));
            }
            match self.walk_or_failed(m, ctx.cut) {
                Err(Stop::NotBuilt(why)) if why == UNSET_AXIS => {
                    let each = self.refused_in_each(m, wanted, ctx.cut, Stop::NotBuilt(why))?;
                    return Ok(self.refusal_taken(each));
                }
                walked => walked?,
            }
        } else {
            match self.booked_in(ctx) {
                Some(seen) => return self.chain_refusal(seen, wanted),
                None => return Ok(None),
            }
        };
        self.chain_refusal((walk, None), wanted)
    }

    /// The refusal a read takes, with what it rests on, which the read lists as its own: a leg,
    /// an attribute, a balance or a later movement it reaches alike (tally 2.3.2, ruling 43).
    /// L §8.2 One read set; E §4.2 step 5.
    fn refusal_taken(&mut self, why: Option<Refused>) -> Option<Refusal> {
        let Refused { refusal, read } = why?;
        self.absorb(&read);
        Some(refusal)
    }

    /// The walk a read in `ctx` is booked in, whose refusals it meets, those before a point or
    /// all so far with none: the walk a decision runs in, or the one a movement read again is
    /// booked in; none in a scope that changed that walk's timeline, and none for a movement
    /// as planned. E §3.2, §3.3.
    fn booked_in(&self, ctx: Ctx) -> Option<Seen> {
        match (ctx.at, ctx.legs) {
            (Some(at), _) => Some((at.walk, None)),
            (
                None,
                Legs::Booked {
                    walk,
                    timeline,
                    before,
                    ..
                },
            ) if timeline == self.timeline_key() => Some((walk, before)),
            (None, Legs::Booked { .. } | Legs::Planned | Legs::Finished) => None,
        }
    }

    /// Adjustment `adj` as a reader in `ctx` meets it: its change refused where one of the two
    /// states it is measured between reads a leg that the reader's walk refused by the booking
    /// it adjusts, else as measured (refcore's `m_adj_refusal`, `Walk.adj_refusal`). L §8 What a
    /// result reads, §5.14.3 Detection; E §5 steps 3 and 5.
    ///
    /// # Errors
    ///
    /// A load refusal met at run; what stops the walk an ask reads, but a refusal.
    pub(crate) fn change_as_read(
        &mut self,
        m: &Reality,
        adj: Adjustment,
        ctx: Ctx,
    ) -> Result<Adjustment, Stop> {
        let reached = self.legs_behind(m, &adj.move_id);
        if reached.is_empty() || matches!(adj.delta, Amount::Refused(_)) {
            return Ok(adj);
        }
        let seen = if ctx.at.is_none() && ctx.legs == Legs::Finished {
            Some((self.walk_or_failed(m, ctx.cut)?, None))
        } else {
            self.booked_in(ctx)
        };
        // an instance whose day is a hole is booked on no day of the walk
        let (Some((walk, before)), Some(day)) = (seen, adj.inst_day) else {
            return Ok(adj);
        };
        // a reader before that day, under a later cut's `as if`: it isn't booked yet
        if matches!(&self.walk(walk)?.today, Some(today) if today.day < day) {
            return Ok(adj);
        }
        let booked = At::of(day, Step::Decisions);
        let by = before.map_or(booked, |b| b.min(booked));
        if self.refused_among((walk, Some(by)), &reached)?.is_empty() {
            return Ok(adj);
        }
        let refusal = self.refused_change(m, &adj, (walk, Some(by)))?;
        Ok(match refusal {
            Some(err) => Adjustment {
                delta: Amount::Refused(err),
                ..adj
            },
            None => adj,
        })
    }

    /// The refusal of adjustment `adj`'s change under the refusals `seen`, a walk's before a
    /// point: the state before its step, then the step's own, each read again under them, a
    /// refused one giving what it read to the reader. L §8 What a result reads; E §5 step 3.
    ///
    /// # Errors
    ///
    /// A load refusal met at run.
    fn refused_change(
        &mut self,
        m: &Reality,
        adj: &Adjustment,
        (walk, before): Seen,
    ) -> Result<Option<Refusal>, Stop> {
        let mv = m
            .moves
            .get(&adj.move_id)
            .ok_or_else(|| invariant("an adjustment of a move load didn't build"))?;
        let ctx = Ctx {
            legs: Legs::Booked {
                walk,
                timeline: self.timeline_key(),
                refused: None,
                before,
            },
            ..self.timeline_ctx(None, adj.cut)
        };
        let booking = adj.of.answered.as_ref().map(|(at, _)| *at);
        for cut in [adj.since.or(booking), Some(adj.day)] {
            let read = self.leg_read_again(m, mv, (&adj.of, &adj.leg.name), (ctx, cut))?;
            if let Some((err, met)) = read {
                self.absorb(&met);
                return Ok(Some(err));
            }
        }
        Ok(None)
    }

    /// Whose refusals the name of a cell read in `ctx` holds, the cell reading a leg of what
    /// `reached` names: a movement's cells are shared as planned while none of those legs is
    /// refused, and by which of them are after; the asks' are their own; one that reads no leg
    /// is every reader's (refcore's `mv_tag`). E §3.2; L §8 What a result reads.
    pub(crate) fn legs_named(
        &mut self,
        reached: &BTreeSet<String>,
        ctx: Ctx,
    ) -> Result<Legs, Stop> {
        if reached.is_empty() {
            return Ok(Legs::Planned);
        }
        if ctx.at.is_none() && ctx.legs == Legs::Finished {
            return Ok(Legs::Finished);
        }
        let Some((walk, before)) = self.booked_in(ctx) else {
            return Ok(Legs::Planned);
        };
        let refused = self.refused_among((walk, before), reached)?;
        if refused.is_empty() {
            return Ok(Legs::Planned);
        }
        Ok(Legs::Booked {
            walk,
            timeline: self.timeline_key(),
            refused: Some(self.refused_no(refused)?),
            before,
        })
    }

    /// Which legs of what `of` names walk `seen` refused before its point, or so far with
    /// none, and the walks it continues before the point each is continued from (refcore's
    /// `refusals`, which names them by their number). L §8 What a result reads; E §4.3 step 1.
    pub(super) fn refused_among(
        &self,
        seen: Seen,
        of: &BTreeSet<String>,
    ) -> Result<RefusedSet, Stop> {
        let mut found = RefusedSet::new();
        let mut next = Some(seen);
        while let Some((wid, until)) = next {
            let walk = self.walk(wid)?;
            found.extend(walk.refused.among(of, until));
            next = continued(walk, until);
        }
        Ok(found)
    }

    /// The refusal of leg `wanted` in walk `seen` or in a walk it continues, the nearest first: a
    /// projection's walk takes from the walk it continues only the refusals before its start,
    /// since it books what comes after itself (refcore's `leg_refused`, its loop over
    /// `w.base`). E §4.2 step 5, §4.3 step 1; L §8 What a result reads.
    fn chain_refusal(
        &mut self,
        seen: Seen,
        wanted: &(String, String),
    ) -> Result<Option<Refusal>, Stop> {
        let mut next = Some(seen);
        while let Some((wid, before)) = next {
            let walk = self.walk(wid)?;
            if let Some(why) = walk.refused.before(wanted, before) {
                // the refusal is read with what it rests on, wherever it reaches (L §8.2; B1 on
                // #241; tally 2.3.2, ruling 43)
                let why = why.clone();
                return Ok(self.refusal_taken(Some(why)));
            }
            next = continued(walk, before);
        }
        Ok(None)
    }

    /// Whether move `mv` itself reads a leg or an attribute of what `movers` names, through the
    /// defs, bands and inputs it reads and no other movement. L §8 What a result reads.
    pub(super) fn reads_a_leg_of(
        &mut self,
        m: &Reality,
        mv: &str,
        movers: &BTreeSet<String>,
    ) -> bool {
        // what it reaches at all is kept, so most moves are left here
        if self.legs_behind(m, mv).is_disjoint(movers) {
            return false;
        }
        let own = walk_reads(m, &Node::new(NodeKind::Move, mv));
        !own.legs.is_disjoint(movers)
    }

    /// What plan move `mv` reads a leg of, itself or through what it reads, and what those moves
    /// read a leg of in turn: a leg among them refused may refuse its own. Made at the first
    /// read. L §8 What a result reads.
    pub(super) fn legs_behind(&mut self, m: &Reality, mv: &str) -> Rc<BTreeSet<String>> {
        if let Some(known) = self.legs_behind.get(mv) {
            return Rc::clone(known);
        }
        let mut found = BTreeSet::new();
        let mut moves = vec![mv.to_owned()];
        while let Some(next) = moves.pop() {
            for id in walk_reads(m, &Node::new(NodeKind::Move, &next)).legs {
                if found.insert(id.clone()) && m.moves.get(&id).is_some() {
                    moves.push(id);
                }
            }
        }
        let found = Rc::new(found);
        self.legs_behind.insert(mv.to_owned(), Rc::clone(&found));
        found
    }
}

/// A walk whose refusals a read meets, by its place in its timeline's list, and the point they
/// are read before; all it has made so far with none. L §8 What a result reads.
type Seen = (usize, Option<At>);

/// The walk `walk` continues, its refusals read before the point it is continued from, and
/// before `until` where that is earlier. E §4.3 step 1; L §8 What a result reads.
fn continued(walk: &Walk, until: Option<At>) -> Option<Seen> {
    let base = walk.proj.as_ref()?;
    let point = until.map_or(base.point, |at| at.min(base.point));
    Some((base.base, Some(point)))
}

/// What an item reads of the walk, itself or through the defs, bands and inputs it reads
/// ([`walk_reads`]). E §3.2, §3.3; L §8 What a result reads.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct WalkReads {
    /// Whether it reads the timeline: the balances, a move, a move's day, a place, a price,
    /// parts, a fill or any leg, so a cell of it is its timeline's alone.
    pub(crate) timeline: bool,
    /// What it reads a leg of: moves, observed inputs and the pads, by their ids. Every leg
    /// counts, whatever could refuse it; so does every movement for an item that reads a field
    /// of a movement its key or a row's `fulfils` names.
    pub(crate) legs: BTreeSet<String>,
}

/// What `item` reads of the walk: one closure, so a cell that meets a leg's refusal is always
/// one of the timeline whose walk refused it. A balance or a place's section is no leg: what it
/// reads is the walk's. L §8 What a result reads; E §3.2, §3.3.
pub(crate) fn walk_reads(m: &Reality, item: &Node) -> WalkReads {
    let mut items = vec![item.clone()];
    if item.kind == NodeKind::Move {
        items.push(Node::new(NodeKind::MoveOn, &item.id));
    }
    let mut found = WalkReads::default();
    found.follow(m, items);
    found
}

/// The attributes of each plan move that reach a leg, by the move: read again as the movement
/// is booked, a leg among those refused by then refusing them. A decision's are read at its
/// point. L §8 What a result reads.
pub(crate) fn leg_attrs(m: &Reality) -> BTreeMap<String, BTreeSet<String>> {
    let mut out = BTreeMap::new();
    for ((id, attr), (marks, reads)) in &m.graph.attr_reads {
        if m.moves.get(id).is_none_or(|mv| mv.decision) {
            continue;
        }
        let mut found = WalkReads::default();
        let mut items: Vec<Node> = reads.iter().cloned().collect();
        items.retain(|read| found.meet(m, read));
        found.follow(m, items);
        let body = Node::new(NodeKind::Move, id);
        let own = names_movements(m, &body) || binds_changes(m, &body);
        if own || !found.legs.is_empty() || marks.iter().any(|(_, to)| *to == pads()) {
            let attrs = out.entry(id.clone()).or_insert_with(BTreeSet::new);
            attrs.insert(attr.clone());
        }
    }
    out
}

impl WalkReads {
    /// Adds what items `stack` read, themselves and through what they read. E §3.2.
    fn follow(&mut self, m: &Reality, mut stack: Vec<Node>) {
        let mut seen: BTreeSet<Node> = stack.iter().cloned().collect();
        while let Some(next) = stack.pop() {
            if names_movements(m, &next) {
                self.legs
                    .extend(m.moves.entries().map(|(id, _)| id.clone()));
                self.legs.extend(observed(m));
                self.legs.insert(PADS.to_owned());
            }
            if reads_pads(m, &next) {
                self.legs.insert(PADS.to_owned());
            }
            if binds_changes(m, &next) {
                self.timeline = true;
                for (id, _) in m.moves.entries().filter(|(_, mv)| !mv.decision) {
                    let parts = [NodeKind::Move, NodeKind::MoveOn].map(|kind| Node::new(kind, id));
                    stack.extend(parts.into_iter().filter(|part| seen.insert(part.clone())));
                }
            }
            for read in m.graph.reads(&next).into_iter().flat_map(BTreeMap::keys) {
                if self.meet(m, read) && seen.insert(read.clone()) {
                    stack.push(read.clone());
                }
            }
        }
        self.timeline = self.timeline || !self.legs.is_empty();
    }

    /// Adds item `read`, read by one of the closure's; whether what it reads is the closure's
    /// too: not a movement's, whose legs are its own to refuse, nor a balance's. E §3.2.
    fn meet(&mut self, m: &Reality, read: &Node) -> bool {
        self.timeline = self.timeline || crate::eval::of_the_walk(read.kind);
        match read.kind {
            NodeKind::Move => {
                self.legs.insert(read.id.clone());
                false
            }
            NodeKind::Balances | NodeKind::Place | NodeKind::MoveOn => false,
            NodeKind::Input
            | NodeKind::Def
            | NodeKind::Band
            | NodeKind::Ask
            | NodeKind::Price
            | NodeKind::Parts
            | NodeKind::Axis
            | NodeKind::Fill
            | NodeKind::Srow => {
                if m.inputs.get(&read.id).is_some_and(|i| i.observed) {
                    self.legs.insert(read.id.clone());
                }
                true
            }
        }
    }
}

/// Whether `item` reads a field of a movement no edge of the graph names: its own key's, or one
/// a row's `fulfils` names (E §3.1 step 5; L §5.19 Links).
fn names_movements(m: &Reality, item: &Node) -> bool {
    m.graph.fulfils_fields.contains(item)
        || m.graph
            .key_fields
            .range((item.clone(), 0)..)
            .next()
            .is_some_and(|(by, _)| by == item)
}

/// Whether `item` binds movements of a kind the adjustments are of: a change it reads rests on
/// what the plan it adjusts reads, whichever that is (L §5.14.3, §8 What a result reads).
fn binds_changes(m: &Reality, item: &Node) -> bool {
    let mut kinds = m.graph.bound_kinds.iter();
    kinds.any(|(kind, items)| items.contains(item) && m.subtree(kind).contains("adjustments"))
}

/// Whether `item` binds movements of a kind the pads are of (L §5.14.1, §6.1).
fn reads_pads(m: &Reality, item: &Node) -> bool {
    let mut marks = m.graph.marks.get(item).into_iter().flatten();
    marks.any(|(_, target)| *target == pads())
}

/// The pads as what a binding ranges over (L §6.1).
fn pads() -> Target {
    Target::Kind(PADS.to_owned())
}

/// The observed inputs' ids (L §5.19).
fn observed(m: &Reality) -> impl Iterator<Item = String> {
    m.inputs
        .entries()
        .filter(|(_, input)| input.observed)
        .map(|(id, _)| id.clone())
}

/// Whether instance `i` is for period `k` under `flows(…, for k)`: its period equal to `k`;
/// a period that is a hole is that hole in
/// `acc`, the instance unfulfilled where it is past (L §8.1, §8.2; P64). L §5.14.3.
///
/// # Errors
///
/// `ENGINE-INVARIANT` past 2^31 register entries in one run.
fn for_period_of(
    i: &Inst,
    k: &Value,
    (acc, entries): (&mut Counted, &mut Entries),
) -> Result<bool, Stop> {
    let Some(period) = &i.for_period else {
        return Ok(false);
    };
    if let Value::Hole(h) = period {
        if i.status == Status::Past {
            acc.met.note(entries.intern(Entry {
                word: "unfulfilled",
                text: i.id.clone(),
                figure: String::new(),
            })?);
        }
        acc.holes.push(h.clone());
        return Ok(false);
    }
    Ok(period == k)
}

/// What a move's flows gather: the total, the units its legs are in, the holes, the
/// register, the unit of the first settlement counted.
#[derive(Default)]
struct Counted {
    /// The total, once a leg is counted.
    total: Option<Num>,
    /// The units of the legs counted.
    units: BTreeSet<String>,
    /// The holes met.
    holes: Vec<Hole>,
    /// The holes of them that are a leg's amount, each with where it was read, which a
    /// `partial` line reads again (L §5.18; tally 2.1.8 R15).
    legs: Vec<(Hole, bool, HoleSrc)>,
    /// The register met.
    met: Collected,
    /// The unit of the first settlement leg counted.
    settle_unit: Option<String>,
}

impl Counted {
    /// A leg's amount that is a hole, kept with where it was read where it was (L §5.18;
    /// tally 2.1.8 R15).
    fn hole_leg(&mut self, h: &Hole, src: Option<&HoleSrc>) {
        if let Some(src) = src {
            self.legs.push((h.clone(), true, src.clone()));
        }
        self.holes.push(h.clone());
    }

    /// A leg's amount counted, its unit noted. L §5.14.3.
    fn add(&mut self, q: &Num, unit: Option<&String>) -> Result<(), Stop> {
        self.total = Some(add_to(self.total.take(), q)?);
        if let Some(u) = unit {
            self.units.insert(u.clone());
        }
        Ok(())
    }
}

/// One adjustment of a move's flows: refused over a span reaching its day when its change
/// is; `HOLE-CHANGED` from its day when nothing settles it; else its remainder in the
/// register and its settlements dated in the span, each signed by the way it runs
/// (refcore's `flows_move`, its adjustments). E §5 steps 5–6, L §5.14.3.
fn count_adjustment(
    m: &Reality,
    adj: &Adjustment,
    (sp, last): (&Span, Day),
    (acc, entries): (&mut Counted, &mut Entries),
) -> Result<(), Stop> {
    if let Amount::Refused(err) = &adj.delta {
        // tally 2.1.2: settled or not, as an unsettled one is the HOLE-CHANGED hole
        if last >= adj.day {
            return Err(Stop::Refused(err.clone()));
        }
        return Ok(());
    }
    if adj.settled.is_empty() {
        if last >= adj.day {
            acc.holes.push(adj.question());
        }
        return Ok(());
    }
    if last >= adj.day
        && let Some(text) = adj.remainder_text(m)?
    {
        acc.met.note(entries.intern(Entry {
            word: "adjustment",
            text,
            figure: String::new(),
        })?);
    }
    for s in &adj.settled {
        if s.sign == 0 || !s.day.is_some_and(|d| sp.contains(d)) {
            continue;
        }
        let q = match &s.amount {
            Amount::Refused(r) => return Err(Stop::Refused(r.clone())),
            Amount::Hole(h) => {
                acc.holes.push(h.clone());
                continue;
            }
            Amount::Qty(q) => q
                .checked_mul(&Num::int(s.sign))
                .map_err(crate::eval::num_stop)?,
        };
        acc.total = Some(add_to(acc.total.take(), &q)?);
        if acc.settle_unit.is_none() {
            acc.settle_unit.clone_from(&adj.leg.unit);
        }
    }
    Ok(())
}

/// The movements settling adjustment `adj` dated in span `sp`, waivers too: what a read of
/// the span counts of its settlement (L §5.14.3; E §10, P37).
fn settling_in(adj: &Adjustment, sp: &Span) -> Vec<String> {
    let mut out = Vec::new();
    for s in &adj.settled {
        if let Some(day) = s.day
            && sp.contains(day)
        {
            out.push(s.by.clone());
        }
    }
    out
}

/// A running total with `q` added. L §5.14.3.
fn add_to(total: Option<Num>, q: &Num) -> Result<Num, Stop> {
    match total {
        None => Ok(q.clone()),
        Some(t) => t.checked_add(q).map_err(crate::eval::num_stop),
    }
}

/// The unit of a move's flows load can see: its legs' kind unit when it is one, else their
/// places' one fixed unit (refcore's `_t`, `_leg_unit`). L §5.14.3.
fn static_unit(m: &Reality, mv: &MoveInfo, leg: Option<&str>) -> Option<String> {
    let kind_legs = m.kind_legs(&mv.kind);
    let mut found = BTreeSet::new();
    for lg in mv.decl.legs.iter().filter(|lg| wanted(leg, &lg.name)) {
        let unit = kind_legs
            .iter()
            .find(|(name, _, _)| *name == lg.name)
            .map(|(_, unit, _)| unit.clone());
        if let Some(u) = unit.filter(|u| m.currencies.contains_key(u) || m.units.contains(u)) {
            found.insert(u);
            continue;
        }
        for end in [&lg.from, &lg.to] {
            if let Expr::Name(p) = end
                && let Some(u) = m.things.get(p).and_then(|t| m.place_unit(t))
                && u != "any"
            {
                found.insert(u);
            }
        }
    }
    if found.len() == 1 {
        return found.into_iter().next();
    }
    None
}

/// Whether a leg's movement wanted by a flows read: every leg, or the one it names
/// (L §5.14.3). L §5.14.3.
fn wanted(leg: Option<&str>, name: &str) -> bool {
    match leg {
        None => true,
        Some(l) => l == name,
    }
}

#[cfg(test)]
mod tests {
    use super::{PADS, walk_reads};
    use crate::api::{Asks, Files, Given, Request, Source, run};
    use crate::model::{Node, NodeKind, Reality};
    use std::collections::BTreeSet;

    /// The savings can't go below zero, so February's 20.00 out of its 25.00 less January's is
    /// refused: read by a def at a movement's key, by a planned amount of the same day (through
    /// a chain of defs past the counted depth), by one of a later day, and by that one's reader.
    const REFUSED_LEG: &str = r#"model refused_leg
  tally 2
  on 2027-01-01
  start 2022-01-01
  end 2027-12-31

source s "invented"

unit PLN: currency minor 0.01

kind pot: place PLN min 0

kind ovs: event certain
  leg cash: PLN

input q[m in months]: money PLN

input step: money PLN

input mm: month

input far: month

input d_same: date

input d_near: date

input d_after: date

input d_then: date

place acct: accounts PLN lives 2022-01-01..

place sav: pot lives 2022-01-01..

place shop: accounts PLN lives 2022-01-01..

place kiosk: accounts PLN lives 2022-01-01..

place bank: accounts PLN lives 2022-01-01..

def amt[t in ovs]: money PLN = t.cash.amount

def total: money PLN = sum(amt[t] for t in ovs over mm)

def chain[m in months]: money PLN = if pos(m) == 1 then total else chain[m - 1] + step

move op[m in months where m >= mm - 1]: ovs
  on start_of(m)
  leg cash from sav to acct amount q[m]

move same: transfers
  on d_same
  leg cash from acct to shop amount chain[far]

move near: transfers
  on d_near
  leg cash from acct to kiosk amount same.cash.amount

move after: transfers
  on d_after
  leg cash from acct to bank amount total

move follow: transfers
  on d_then
  leg cash from acct to bank amount after.cash.amount

ask summed: total

ask at_key: amt[op[2027-02]], amt[op[2027-01]]

ask order_a: bal(sav, 2027-06-30), total, after.cash.amount

ask order_b: after.cash.amount, total, bal(sav, 2027-06-30)

ask batch: bal(shop, 2027-02-28), bal(kiosk, 2027-02-28)

ask batch_leg: same.cash.amount, near.cash.amount

ask low: min(bal(acct, d) from 2027-03-01 for d in 2027-03-01 .. 2027-06-30 step 1 day)

ask in_may: bal(bank, 2027-05-31) from 2027-03-01

ask in_july: bal(bank, 2027-07-30) from 2027-06-15

ask scoped: op[2027-02].cash.amount as if {known 2026-06-01}, total as if {known 2026-06-01}

ask pinned: op[2027-02].cash.amount, total with known 2026-06-01

version v
  cite s
  governs always
  known 2022-01-01
  q = 20.00 PLN
  step = 1.00 PLN
  mm = 2027-02
  far = 2027-12
  d_same = 2027-02-01
  d_near = 2027-02-01
  d_after = 2027-06-10
  d_then = 2027-07-10
  opening[acct] = 5000.00 PLN at 2022-01-01 start
  opening[shop] = 0.00 PLN at 2022-01-01 start
  opening[kiosk] = 0.00 PLN at 2022-01-01 start
  opening[bank] = 0.00 PLN at 2022-01-01 start
  opening[sav] = 25.00 PLN at 2022-01-01 start
"#;

    /// A pad out of savings that can't give it, refused, and a def that sums the pads.
    const REFUSED_PAD: &str = r#"model refused_pad
  tally 2
  on 2026-04-10
  start 2026-03-01
  end 2026-04-30

source s "s"

unit PLN: currency minor 0.01

kind savings: place PLN min 0

input pm: month

place konto: accounts PLN lives 2026-01-01..

place sav: savings lives 2026-01-01..

def padded: money PLN = sum(p.cash.amount for p in pads over pm)

ask first: padded

ask later: bal(konto, 2026-03-31), padded

version v
  cite s
  governs always
  known 2026-01-01
  pm = 2026-03
  opening[konto] = 100.00 PLN at 2026-03-01 start "s"
  opening[sav] = 50.00 PLN at 2026-03-01 start "s"

version rd
  cite s
  governs 2026-03..2026-04
  known 2026-04-04
  pad konto from sav
  stated[konto] = 400.00 PLN at 2026-03-15 end "saldo"
"#;

    /// The first line ask `name` of `text` prints.
    fn first_line(text: &str, name: &str) -> String {
        let given = vec![Given {
            path: "r7.tally".to_owned(),
            bytes: Some(text.as_bytes().to_vec()),
        }];
        let request = Request::new(Asks::Named(vec![name.to_owned()]));
        let answer = run(Files::new(given), &request).expect("an answer");
        answer.lines().first().cloned().expect("a line")
    }

    /// `text` as a reality.
    fn loaded(text: &str) -> Reality {
        let files = crate::syntax::parse_reality(&[Source {
            path: "r7.tally".to_owned(),
            text: text.to_owned(),
        }])
        .expect("parses");
        crate::load::load(files).expect("loads")
    }

    /// February's leg refused, as every read of it says.
    const NO: &str =
        "refused: RUN-PLACE sav is -15.00 PLN after the day's observations and plans of 2027-02-01";

    #[test]
    fn a_leg_the_walk_refuses_is_refused_whatever_line_reads_it_and_in_every_order() {
        // L §8 What a result reads: a def, a def at the movement's key, a later movement's
        // amount and the asks' own reads each meet the walk's refusal, whichever is read first
        let line = |name| first_line(REFUSED_LEG, name);
        assert_eq!(line("summed"), format!("summed: {NO}"), "through a def");
        assert_eq!(
            line("at_key"),
            format!("at_key: ({NO}, 20.00 PLN)"),
            "February's, not January's"
        );
        assert_eq!(
            line("order_a"),
            format!("order_a: ({NO}, {NO}, {NO})"),
            "the balance first"
        );
        assert_eq!(
            line("order_b"),
            format!("order_b: ({NO}, {NO}, {NO})"),
            "the movement first"
        );
    }

    #[test]
    fn a_batchs_own_amounts_read_the_leg_it_refuses_past_the_counted_depth_too() {
        // E §4.2 step 5: the batch is checked as if none were refused, then its own amounts read
        // the refusal; `chain` runs 72 defs deep, so the day is cut short and read on (R-16)
        let line = |name| first_line(REFUSED_LEG, name);
        assert_eq!(line("batch"), format!("batch: ({NO}, {NO})"), "both places");
        assert_eq!(
            line("batch_leg"),
            format!("batch_leg: ({NO}, {NO})"),
            "both amounts"
        );
    }

    /// A kind with observed rows only: a movement that reads their sum, and two planned ones
    /// whose legs, by their amounts, refuse one row or the other.
    const OBSERVED: &str = r#"model observed_only
  tally 2
  on 2027-06-01
  start 2027-01-01
  end 2027-12-31

source s "invented"

unit PLN: currency minor 0.01

kind pot: place PLN min 0

kind outs: transfers

input bank: observed

input early: money PLN

input late: money PLN

input feb: month

input mar: month

input d_early: date

input d_late: date

input d_pay: date

input d_after: date

place sav: pot lives 2027-01-01..

place side: accounts PLN lives 2027-01-01..

place shop: accounts PLN lives 2027-01-01..

place bar: accounts PLN lives 2027-01-01..

def seen: money PLN = sum(e.cash.amount for e in outs over feb)

def seen_after: money PLN = sum(e.cash.amount for e in outs over mar)

move drain: transfers
  on d_early
  leg cash from sav to side amount early

move drain_after: transfers
  on d_late
  leg cash from sav to side amount late

move pay: transfers
  on d_pay
  leg cash from side to shop amount seen

move pay_after: transfers
  on d_after
  leg cash from side to bar amount seen_after

version v
  cite s
  governs always
  known 2027-01-01
  feb = 2027-02
  mar = 2027-03
  d_early = 2027-02-10
  d_late = 2027-03-10
  d_pay = 2027-07-10
  d_after = 2027-07-11
  early = 10.00 PLN
  late = 0.00 PLN
  opening[sav] = 20.00 PLN at 2027-01-01 start
  opening[side] = 0.00 PLN at 2027-01-01 start
  opening[shop] = 0.00 PLN at 2027-01-01 start
  opening[bar] = 0.00 PLN at 2027-01-01 start

version r
  cite s
  known 2027-04-01
  bank[r1] = (on: 2027-02-10, kind: outs, leg cash from sav to side amount 15.00 PLN)
  bank[r2] = (on: 2027-03-10, kind: outs, leg cash from sav to side amount 1.00 PLN)
"#;

    /// The first line of an ask of `value` added to `text`, its name left out.
    fn asked(text: &str, value: &str) -> String {
        let line = first_line(&format!("{text}\nask q: {value}\n"), "q");
        line.strip_prefix("q: ").unwrap_or(&line).to_owned()
    }

    /// `text` answers `reads` with `values`: each alone, together, and together in reverse.
    fn in_every_order(text: &str, reads: &[&str], values: &[&str]) {
        for (read, value) in reads.iter().zip(values) {
            assert_eq!(asked(text, read), *value, "{read} alone");
        }
        assert_eq!(
            asked(text, &reads.join(", ")),
            format!("({})", values.join(", ")),
            "{reads:?} together"
        );
        let back = |list: &[&str]| -> Vec<String> {
            list.iter().rev().map(|one| (*one).to_owned()).collect()
        };
        assert_eq!(
            asked(text, &back(reads).join(", ")),
            format!("({})", back(values).join(", ")),
            "{reads:?} in reverse"
        );
    }

    #[test]
    fn a_cell_that_reaches_an_observed_leg_is_its_own_worlds() {
        // L §8 What a result reads; E §3.2, §3.3: the row of 15.00 PLN is refused where 10.00
        // PLN leaves the savings the same day, and stands where 1.00 PLN does; there the later
        // row is the one refused, one leg in each world
        let no = "refused: RUN-PLACE sav is -5.00 PLN after the day's observations and plans of \
                  2027-02-10";
        let after = "refused: RUN-PLACE sav is -17.00 PLN after the day's observations and plans \
                     of 2027-03-10";
        in_every_order(
            OBSERVED,
            &[
                "bal(shop, 2027-07-30)",
                "bal(shop, 2027-07-30) as if {early = 1.00 PLN, late = 20.00 PLN}",
                "bal(bar, 2027-07-30) as if {early = 1.00 PLN, late = 20.00 PLN}",
                "bal(bar, 2027-07-30)",
            ],
            &[no, "15.00 PLN", after, "1.00 PLN"],
        );
        in_every_order(
            OBSERVED,
            &["seen", "seen as if {early = 1.00 PLN}"],
            &[no, "15.00 PLN"],
        );
    }

    /// A decision that reads the gap of a reading two days before a projection's start: the
    /// projection's own walk books it while the main walk of its cut stands at that start.
    const GAP_READ: &str = r#"model gap_read
  tally 2
  on 2027-06-01
  start 2027-01-01
  end 2027-12-31

source s "invented"

unit PLN: currency minor 0.01

input d_read: date

input d_dec: date

place acct: accounts PLN lives 2027-01-01..

place shop: accounts PLN lives 2027-01-01..

move dec: transfers
  on d_dec
  reads acct
  leg cash from acct to shop amount min(bal(acct), gap(acct, d_read))

version v
  cite s
  governs always
  known 2027-01-01
  d_read = 2027-02-10
  d_dec = 2027-03-10
  opening[acct] = 500.00 PLN at 2027-01-01 start
  opening[shop] = 0.00 PLN at 2027-01-01 start

version w
  cite s
  governs always
  known 2027-02-10
  anchor acct
  stated[acct] = 510.00 PLN at 2027-02-10 end
"#;

    #[test]
    fn a_main_walk_started_inside_a_projections_decision_books_that_decision_too() {
        // E §4.3 Nesting: a circle is a chain of projections that comes back to a movement still
        // being evaluated; the main walk the gap is read in stands in no projection
        in_every_order(
            GAP_READ,
            &[
                "bal(shop, 2027-08-10) from 2027-02-12",
                "bal(shop, 2027-08-10) as if {known 2027-02-12}",
                "dec.cash.amount as if {known 2027-02-12}",
                "bal(shop, 2027-08-10)",
            ],
            &["10.00 PLN", "10.00 PLN", "10.00 PLN", "10.00 PLN"],
        );
    }

    /// The savings refuse February's leg. March's movement has an attribute that reads it and
    /// one that doesn't; the same of a movement with no leg; readers of both before it is
    /// booked, on its day and after.
    const ATTRIBUTE: &str = r#"model attribute
  tally 2
  on 2027-01-01
  start 2027-01-01
  end 2027-12-31

source s "invented"

unit PLN: currency minor 0.01

kind pot: place PLN min 0

kind outs: event certain
  leg cash: PLN
  attr amt: money PLN
  attr tag: money PLN

kind notes: event certain
  attr amt: money PLN

input take: money PLN

input fee: money PLN

input d1: date

input d2: date

input d3: date

input yy: year

place acct: accounts PLN lives 2027-01-01..

place sav: pot lives 2027-01-01..

place shop: accounts PLN lives 2027-01-01..

def told: money PLN = pay.amt

move op: transfers
  on d1
  leg cash from sav to acct amount take

move pay: outs
  on d2
  attr amt = op.cash.amount
  attr tag = fee
  leg cash from acct to shop amount fee

move memo: notes
  on d2
  attr amt = op.cash.amount

move early: transfers
  on d1
  leg cash from acct to shop amount pay.amt

move same: transfers
  on d2
  leg cash from acct to shop amount pay.amt

move echo: transfers
  on d3
  leg cash from acct to shop amount memo.amt

version v
  cite s
  governs always
  known 2027-01-01
  take = 50.00 PLN
  fee = 7.00 PLN
  d1 = 2027-02-10
  d2 = 2027-03-10
  d3 = 2027-04-10
  yy = 2027
  opening[acct] = 500.00 PLN at 2027-01-01 start
  opening[sav] = 20.00 PLN at 2027-01-01 start
  opening[shop] = 0.00 PLN at 2027-01-01 start
"#;

    #[test]
    fn an_attribute_that_reads_a_refused_leg_is_refused_for_every_reader() {
        // L §8 What a result reads: only a movement's day and existence stay as planned; an
        // attribute is read as of its movement's booking, and as planned before it, as a leg is
        let no = "refused: RUN-PLACE sav is -30.00 PLN after the day's observations and plans of \
                  2027-02-10";
        in_every_order(
            ATTRIBUTE,
            &["pay.amt", "pay.tag", "pay.day", "pay.cash.amount"],
            &[no, "7.00 PLN", "2027-03-10", no],
        );
        in_every_order(
            ATTRIBUTE,
            &["told", "sum(o.amt for o in outs over yy)", "memo.amt"],
            &[no, no, no],
        );
        in_every_order(
            ATTRIBUTE,
            &[
                "early.cash.amount",
                "same.cash.amount",
                "echo.cash.amount",
                "pay.amt",
            ],
            &["50.00 PLN", no, no, no],
        );
        assert_eq!(
            asked(ATTRIBUTE, "pay.amt with take = 5.00 PLN"),
            "5.00 PLN",
            "nothing refused"
        );
    }

    #[test]
    fn a_refused_read_lists_the_plan_its_refusal_rests_on_wherever_it_reaches() {
        // L §8.2 One read set (tally 2.3.2, ruling 43): `op` broke the savings and nothing
        // fulfils it, so it is listed under its own leg, an attribute that reads it, a later
        // movement whose leg reads that, a balance it changes, a sum over members it refuses and
        // a balance they book
        let text = ATTRIBUTE.replace("  on 2027-01-01\n  start", "  on 2027-07-31\n  start");
        let listed = |value: &str| -> Vec<String> {
            let given = vec![Given {
                path: "r7.tally".to_owned(),
                bytes: Some(format!("{text}\nask q: {value}\n").into_bytes()),
            }];
            let request = Request::new(Asks::Named(vec!["q".to_owned()]));
            let answer = run(Files::new(given), &request).expect("an answer");
            let lines = answer.lines().iter();
            lines
                .filter_map(|line| line.strip_prefix("  unfulfilled: "))
                .map(str::to_owned)
                .collect()
        };
        for value in [
            "op.cash.amount",
            "pay.amt",
            "pay.cash.amount",
            "echo.cash.amount",
            "bal(sav, 2027-03-01)",
        ] {
            assert_eq!(listed(value), ["op"], "{value}");
        }
        assert_eq!(
            listed("sum(o.amt for o in outs over yy)"),
            ["op", "pay"],
            "and the member read"
        );
        assert!(
            listed("bal(shop, 2027-07-30)").contains(&"op".to_owned()),
            "a balance they book"
        );
    }

    /// [`ATTRIBUTE`] with, on one day, three links of a chain, each reading the one before it: an
    /// attribute and a leg of the refused payment, then two movements more; a movement that may
    /// not exist; and one booked where a dead place refuses it.
    fn chained([first, next, last]: [&str; 3]) -> String {
        let more = format!(
            "place dead: accounts PLN lives 2027-01-01..2027-01-31\n\n\
             input ukb: bool\n\n\
             move {first}: outs\n  on d2\n  attr amt = op.cash.amount\n  attr tag = fee\n  \
             leg cash from acct to shop amount op.cash.amount\n\n\
             move {next}: outs\n  on d2\n  attr amt = {first}.amt\n  attr tag = fee\n  \
             leg cash from acct to shop amount {first}.cash.amount\n\n\
             move {last}: outs\n  on d2\n  attr amt = {next}.amt\n  attr tag = fee\n  \
             leg cash from acct to shop amount {next}.cash.amount\n\n\
             move maybe: outs\n  when ukb\n  on d2\n  attr amt = op.cash.amount\n  \
             attr tag = fee\n  leg cash from acct to shop amount op.cash.amount\n\n\
             move lost: transfers\n  on d2\n  leg cash from dead to acct amount fee\n\n\
             move after: transfers\n  on d2\n  leg cash from acct to shop amount lost.cash.amount\n\n\
             move a_after: transfers\n  on d2\n  leg cash from acct to shop amount after.cash.amount\n\n\
             version v\n"
        );
        ATTRIBUTE.replace("version v\n", &more)
    }

    #[test]
    fn a_days_batch_is_read_until_nothing_more_is_refused_whatever_its_movements_are_called() {
        // L §8 What a result reads, §5 (ids never order what a rule computes); E §4.2 step 5: the
        // payment of the month before is refused, so each link of the chain is, one behind another
        let no = "refused: RUN-PLACE sav is -30.00 PLN after the day's observations and plans of \
                  2027-02-10";
        for names in [["m1", "m2", "m3"], ["m3", "m2", "m1"], ["m2", "m3", "m1"]] {
            let text = chained(names);
            let [_, _, last] = names;
            let amount = format!("{last}.cash.amount");
            let attr = format!("{last}.amt");
            let tag = format!("{last}.tag");
            in_every_order(
                &text,
                &[&amount, &attr, &tag, "bal(shop, 2027-05-31)"],
                &[no, no, "7.00 PLN", no],
            );
        }
    }

    #[test]
    fn a_leg_its_own_booking_refuses_is_refused_for_the_days_other_plans() {
        // E §4.2 step 5: the booking refuses it, so its reader is refused before the day is
        // checked, whichever is booked first
        let no = "refused: RUN-LIFESPAN lost.cash moves into or out of dead outside its lifespan";
        in_every_order(
            &chained(["m1", "m2", "m3"]),
            &[
                "lost.cash.amount",
                "after.cash.amount",
                "a_after.cash.amount",
            ],
            &[no, no, no],
        );
    }

    #[test]
    fn a_movement_a_refusal_and_a_hole_both_reach_is_refused() {
        // L §8 What an operation decides: whether it exists is a hole, and what it reads is
        // refused; its day and its other attribute are reached by the hole alone
        let no = "refused: RUN-PLACE sav is -30.00 PLN after the day's observations and plans of \
                  2027-02-10";
        let hole = "?\"ukb: no value\" (ukb)";
        in_every_order(
            &chained(["m1", "m2", "m3"]),
            &["maybe.cash.amount", "maybe.amt", "maybe.tag", "maybe.day"],
            &[no, no, hole, hole],
        );
    }

    #[test]
    fn a_projection_takes_the_refusals_before_its_start_and_gives_what_its_walk_books() {
        // E §4.3 step 1: February's refusal is before March, so June's movement is refused in
        // the projection too, and the tree of the plans' sums (fence F5) leaves the read to it
        let line = |name| first_line(REFUSED_LEG, name);
        assert_eq!(line("low"), format!("low: {NO}"), "June's leg");
        assert_eq!(line("in_may"), "in_may: 0.00 PLN", "no leg of it in May");
        assert_eq!(
            line("in_july"),
            format!("in_july: {NO}"),
            "July's leg reads June's"
        );
    }

    #[test]
    fn a_leg_read_in_another_timeline_meets_that_timelines_walk() {
        // L §8 What a result reads, §5.12: `as if {known d}` and `with known d` read one walk,
        // the one as known on d, which refuses February's leg as the ask's own does
        let line = |name| first_line(REFUSED_LEG, name);
        assert_eq!(line("pinned"), format!("pinned: ({NO}, {NO})"), "pinned");
        assert_eq!(line("scoped"), format!("scoped: ({NO}, {NO})"), "in scope");
    }

    #[test]
    fn a_refused_pad_is_refused_through_a_def_in_every_order() {
        // L §6.1, §8 What a result reads: a pad is a movement of `pads`
        let no = "refused: RUN-PLACE pads:rd:konto@2026-03-15 end takes sav below 0";
        assert_eq!(
            first_line(REFUSED_PAD, "first"),
            format!("first: {no}"),
            "the def first"
        );
        assert_eq!(
            first_line(REFUSED_PAD, "later"),
            format!("later: ({no}, {no})"),
            "the balance first"
        );
    }

    #[test]
    fn what_an_item_reads_a_leg_of_follows_its_defs_and_stops_at_a_movement() {
        let m = loaded(REFUSED_LEG);
        let reached = |kind, id: &str| walk_reads(&m, &Node::new(kind, id)).legs;
        let named =
            |ids: &[&str]| -> BTreeSet<String> { ids.iter().map(|id| (*id).to_owned()).collect() };
        assert_eq!(reached(NodeKind::Move, "op"), named(&[]), "an input alone");
        assert_eq!(
            reached(NodeKind::Move, "follow"),
            named(&["after"]),
            "a leg's own reads are its movement's"
        );
        assert!(
            reached(NodeKind::Def, "total").contains("op"),
            "through a def at the movement's key"
        );
        let pads = loaded(REFUSED_PAD);
        assert_eq!(
            walk_reads(&pads, &Node::new(NodeKind::Def, "padded")).legs,
            named(&[PADS]),
            "the pads"
        );
    }

    /// A decision over three months whose day is refused in February (a division by zero),
    /// its flows read over January and over February.
    const REFUSED_DAY: &str = r#"model refused_day
  tally 2
  on 2026-02-15
  start 2026-01-01
  end 2026-03-31

source fixture "invented values"

unit PLN: currency minor 0.01

index month = month 2026-01..2026-03

place box: accounts PLN lives 2026-01-01..

place world: outside lives 2026-01-01..

input dec_dom: int

input fee_amt: money PLN

input small_put: money PLN

input divisor[m in month]: num

move split[m in month]: transfers
  on day_of(m, dec_dom * divisor[m] / divisor[m])
  at start_of(m)
  reads box
  leg cash from world to box amount if bal(box) >= small_put then small_put else fee_amt

ask q_fl: flows(split, 2026-01-01 .. 2026-01-31), flows(split, 2026-02-01 .. 2026-02-28) law cut

version facts
  cite fixture
  governs always
  known 2025-12-01
  dec_dom = 20 "the decision's day of the month"
  fee_amt = 3.00 "a fee"
  small_put = 1.00 "a small amount"
  divisor[2026-01] = 1 "answered"
  divisor[2026-02] = 0 "a division by zero, refused"
  divisor[2026-03] = 2 "answered"

version openings
  cite fixture
  governs always
  known 2025-12-31
  opening[box] = 0 at 2026-01-01 start
"#;

    #[test]
    fn flows_of_a_decision_whose_day_is_refused_is_refused_over_any_span() {
        // L §8.4 (tally 2.1.6): split[2026-02]'s day is refused, so it may fall in any span,
        // and every flows of its move is that refusal; refcore prints 0.00 PLN for February
        // (#104, refcore's flows_move counts an unrun instance only for a hole day)
        let given = vec![Given {
            path: "refused_day.tally".to_owned(),
            bytes: Some(REFUSED_DAY.as_bytes().to_vec()),
        }];
        let request = Request::new(Asks::Named(vec!["q_fl".to_owned()]));
        let answer = run(Files::new(given), &request).expect("an answer");
        assert_eq!(
            answer.lines(),
            [
                "q_fl: (refused: RUN-DIV division by zero, refused: RUN-DIV division by zero)",
                "  unfulfilled: split[2026-01]",
                "  law date 2026-02-15, cut 2026-02-15"
            ],
            "both spans refused"
        );
    }
}
