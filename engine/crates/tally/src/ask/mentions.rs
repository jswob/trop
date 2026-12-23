//! An ask's clauses: which are set for each binding tuple, the order they are read in, and the world a line is evaluated in between setting them and leaving it.
//! Spec: L §5.18 (The world of an ask: `in`, `as known` read at `on`, `law` read at that cut,
//! the pins each at both without the others; a clause that names a key of the line, or is read
//! at a date or cut that does, is set per tuple, whose `where` reads it), §4.3, §4.5, §5.11 (a
//! clause that is a hole makes the line that hole), §5.5 (a clause reads the axis options of its
//! combination), §8.2 (a pin or a clause formed per binding tuple).
//! Twin: engine/tools/refcore/ask.py (`ClausePlan`, `line_world`, `set_clause`, `tuples`,
//! `where_in`); node.py (`names_var`, `names_keys_alone`).
//! Invariants: one walk says what an expression reads (`expr_parts`), so a clause that names a
//! key of the line anywhere is the tuple's and any other is read by the domains; a `where` is
//! asked once what it may read is bound, before the next domain; nothing recurses (a worklist,
//! R-16); a world is left in the order it was entered, its layers freed with it, and the world
//! around it holds again.

use std::collections::BTreeSet;

use super::answer::{Setting, form_line};
use super::check::Printed;
use super::register::{Dates, ask_pins_listed};
use crate::base::Code;
use crate::eval::{
    Collected, Ctx, Engine, Entry, Env, Item, Kept, Layer, Member, PinsRead, after_on, axis_pinned,
    expr_parts, may_read, one_day, reads_var, world_named,
};
use crate::hole::{Hole, spread};
use crate::model::{MvSrc, NameKind, Reality, Value};
use crate::syntax::{Ask, AskBody, Bind, Domain, Expr, Key, Pin, PinForm, Postfix, Stop};
use crate::walk::invariant;

/// Which of a line's two dates a clause sets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Which {
    /// The law date (L §4.3).
    Law,
    /// The cut (L §4.5).
    Known,
}

/// How a date clause is written.
#[derive(Debug, Clone, Copy)]
enum Written<'a> {
    /// `law e` or `as known e`, which the register doesn't list but as the line's own dates.
    Own(&'a Expr),
    /// `with law e` or `with known e`, which it lists under `pinned:`.
    Pin(&'a Pin),
}

/// A clause that sets the line's law date or its cut.
#[derive(Debug, Clone, Copy)]
struct DateClause<'a> {
    /// Which of them.
    which: Which,
    /// How it is written.
    written: Written<'a>,
    /// Whether it is set for each tuple.
    each: bool,
    /// Whether it holds literals and keys alone, so reads at no cut.
    plain: bool,
}

/// An ask's clauses in the order they are read (refcore's `ClausePlan`). L §5.18.
#[derive(Debug)]
pub(super) struct Clauses<'a> {
    /// The date clauses: the cut then the law date, or, where the cut needs a law date, the
    /// law date first.
    dates: Vec<DateClause<'a>>,
    /// Every clause, set for a tuple whose keys are all bound.
    all: Set,
    /// Those set before the tuples are bound.
    before: Set,
    /// The options its axis pins fix, in force as every clause is read (L §5.5).
    options: Vec<(String, String)>,
    /// Whether some clause is set for each tuple.
    each: bool,
    /// The `where`s of its bindings, each with the clauses it may read.
    filters: Vec<Filter<'a>>,
}

/// Which of an ask's clauses a world is made with: those set before the tuples are bound, and
/// of the others the dates and pins said here. L §5.18.
#[derive(Debug, Clone, Default)]
struct Set {
    /// Whether the tuple's own law date is.
    law: bool,
    /// Whether the tuple's own cut is.
    known: bool,
    /// The pins, those of the tuple's own among them, as written.
    pins: Vec<Pin>,
}

/// One binding's `where`, asked at its own binding or, where a clause it may read names a key
/// bound later, at that one: before the next binding's domain is read. L §5.6 ("each `where`
/// filters at its own bind"), §5.18.
#[derive(Debug)]
struct Filter<'a> {
    /// Its binding.
    bind: &'a Bind,
    /// How many of the ask's bindings are bound when it is asked.
    at: usize,
    /// The clauses it may read.
    reads: Set,
    /// Whether one of them is set for each tuple; none is, and it is read outside them all.
    own: bool,
}

/// The world a line is evaluated in, in force from [`Clauses::enter`] to [`Clauses::leave`].
#[derive(Debug, Clone)]
pub(super) struct LineWorld {
    /// The line's context, its clauses set.
    pub(super) ctx: Ctx,
    /// What the clauses register: `world:`, and each pin's entry with what it read.
    pub(super) clauses: Collected,
    /// The context before any clause: the world and the axis options.
    pub(super) base: Ctx,
    /// The context outside the `with` pins, where the ask has some (`explain`, E §10).
    unpinned: Option<Ctx>,
    /// The ask's pins, by their text, whose meeting a read records (L §8.2 One read set).
    asked: BTreeSet<String>,
}

/// One binding tuple of an ask: its scope, what its movements brought, and the hole or the
/// refusal that is its whole line, where its `where` is a hole or a clause of its own is one or
/// refused. L §5.18.
#[derive(Debug, Clone)]
pub(super) struct Tuple {
    /// Its scope.
    pub(super) env: Env,
    /// The registers of the movements it binds (L §8.2).
    pub(super) brought: Collected,
    /// What its line prints, its value unevaluated.
    pub(super) bad: Option<Item>,
}

/// A line's result, or the hole or the refusal of a clause set for it, which is its line.
pub(super) type Lined = Result<(Printed, [Dates; 2]), Item>;

impl<'a> Clauses<'a> {
    /// The clauses of ask `ask`, in the order they are read. L §5.18.
    ///
    /// # Errors
    ///
    /// `ENGINE-INVARIANT` for an axis pin that names no option.
    pub(super) fn of(m: &Reality, ask: &'a Ask) -> Result<Clauses<'a>, Stop> {
        let law_pin = ask.pins.iter().find(|p| matches!(p.form, PinForm::Law(_)));
        let known_pin = ask
            .pins
            .iter()
            .find(|p| matches!(p.form, PinForm::Known(_)));
        let own = |e: &'a Option<Expr>, pin: Option<&'a Pin>| match e {
            Some(e) => Some(Written::Own(e)),
            None => pin.map(Written::Pin),
        };
        let law = own(&ask.law, law_pin).map(|w| (Which::Law, w));
        let known = own(&ask.known, known_pin).map(|w| (Which::Known, w));
        // a cut that needs a law date takes the line's, read at `on`
        let order = if m.asks_dated_cut.contains(&ask.id) {
            [law, known]
        } else {
            [known, law]
        };
        let mut dates: Vec<DateClause<'a>> = Vec::new();
        for (which, written) in order.into_iter().flatten() {
            let parts = match written {
                Written::Own(e) => vec![e],
                Written::Pin(pin) => pin_parts(pin),
            };
            let plain = parts.iter().all(|e| keys_alone(m, ask, e));
            // a date read at another that is each tuple's is each tuple's too
            let after_each = dates.last().is_some_and(|d| d.each) && !plain;
            dates.push(DateClause {
                which,
                written,
                each: after_each || parts.iter().any(|e| names_a_for(ask, e)),
                plain,
            });
        }
        let dated_each = dates.iter().any(|d| d.each);
        let mut options = Vec::new();
        // each pin, with whether it is set for each tuple
        let mut pins: Vec<(&Pin, bool)> = Vec::new();
        for pin in &ask.pins {
            if matches!(pin.form, PinForm::Law(_) | PinForm::Known(_)) {
                continue;
            }
            let axis = axis_of(m, pin)?;
            let set_each = axis.is_none() && !matches!(pin.form, PinForm::Scenario(_)) && {
                let parts = pin_parts(pin);
                parts.iter().any(|e| names_a_for(ask, e))
                    || dated_each && !parts.iter().all(|e| keys_alone(m, ask, e))
            };
            options.extend(axis);
            pins.push((pin, set_each));
        }
        let mut filters = Vec::new();
        for (n, bind) in ask.binds.iter().enumerate() {
            if let Some(e) = &bind.filter {
                filters.push(Filter::of(m, ask, (bind, e, n), (&dates, &pins))?);
            }
        }
        let picked = |all: bool| Set {
            law: all,
            known: all,
            pins: pins
                .iter()
                .filter(|(_, each)| all || !each)
                .map(|(pin, _)| Pin::clone(pin))
                .collect(),
        };
        Ok(Clauses {
            each: !ask.binds.is_empty() && (dated_each || pins.iter().any(|(_, each)| *each)),
            all: picked(true),
            before: picked(false),
            dates,
            options,
            filters,
        })
    }

    /// The context ask `ask`'s clauses are read from, in world `world`: the model's `on`, no
    /// law date, the options its axis pins fix and those of the combination `options`, and what
    /// the line's `with uncertain` and `partial` say (refcore's `_answer`, its `base`).
    /// L §5.18, §5.5.
    ///
    /// # Errors
    ///
    /// `ENGINE-INVARIANT` for a freed layer.
    pub(super) fn base(
        &self,
        m: &Reality,
        (ask, engine): (&Ask, &mut Engine),
        options: &[(String, String)],
    ) -> Result<Ctx, Stop> {
        // `in s` names the line's world, the model's when it names none; a world under the
        // reality's own hides the layers over it (L §6.4)
        let world = match &ask.world {
            Some(id) => world_named(m, id)?,
            None => m.scenarios.model_world(),
        };
        let mut ctx = Ctx::new(None, m.on).in_world(world);
        if ask.uncertain {
            ctx = ctx.with_uncertain();
        }
        if ask.partial {
            ctx = ctx.partial();
        }
        let mut all = self.options.clone();
        all.extend(options.iter().cloned());
        engine.with_options(ctx, &all)
    }

    /// The world outside every tuple, entered: the clauses set before the tuples are bound,
    /// which their domains read; for a `diff` that binds nothing, whose clauses are set in each
    /// of its worlds, the base alone (refcore's `line_world` with no scope). L §5.18.
    ///
    /// # Errors
    ///
    /// As [`Clauses::enter`].
    pub(super) fn outer(
        &self,
        m: &Reality,
        (ask, engine): (&Ask, &mut Engine),
        base: Ctx,
    ) -> Result<Result<LineWorld, Hole>, Stop> {
        if ask.binds.is_empty() && matches!(ask.body, AskBody::Diff(_)) {
            engine.open_layer(m, base)?;
            engine.open_layer(m, base)?;
            return Ok(Ok(LineWorld {
                ctx: base,
                clauses: Collected::default(),
                base,
                unpinned: None,
                asked: BTreeSet::new(),
            }));
        }
        self.enter(m, (ask, engine), base, None)
    }

    /// Enters the world a line is evaluated in from `base`, its clauses set in their order: in
    /// a tuple's scope `env` all of them, with none those set before the tuples are bound; or
    /// the hole of the first that is one (refcore's `line_world`). L §5.18, §5.11.
    ///
    /// # Errors
    ///
    /// The refusals the clauses meet.
    pub(super) fn enter(
        &self,
        m: &Reality,
        (ask, engine): (&Ask, &mut Engine),
        base: Ctx,
        env: Option<&Env>,
    ) -> Result<Result<LineWorld, Hole>, Stop> {
        match env {
            Some(env) => self.enter_with(m, (ask, engine), base, (env, &self.all)),
            None => self.enter_with(m, (ask, engine), base, (&Env::empty(), &self.before)),
        }
    }

    /// As [`Clauses::enter`], with the clauses `which` says alone set, read in scope `env`.
    /// L §5.18.
    fn enter_with(
        &self,
        m: &Reality,
        (ask, engine): (&Ask, &mut Engine),
        base: Ctx,
        (env, which): (&Env, &Set),
    ) -> Result<Result<LineWorld, Hole>, Stop> {
        engine.open_layer(m, base)?;
        engine.pins_read = PinsRead::default();
        let set = self.set(m, (ask, engine), base, (env, which));
        if let Ok(Ok(world)) = &set {
            engine.open_layer(m, world.ctx)?;
            world.hold(engine)?;
        } else {
            engine.close_layer(base.layer)?;
        }
        set
    }

    /// The world the clauses make from `base`, each read at what the ones before it set.
    /// L §5.18.
    fn set(
        &self,
        m: &Reality,
        (ask, engine): (&Ask, &mut Engine),
        base: Ctx,
        (scope, which): (&Env, &Set),
    ) -> Result<Result<LineWorld, Hole>, Stop> {
        let mut clauses = Collected::default();
        if let Some(id) = &ask.world {
            clauses.note(engine.entry_id(Entry {
                word: "world",
                text: id.clone(),
                figure: String::new(),
            })?);
        }
        let mut ctx = base;
        for date in &self.dates {
            if date.each && !which.has(date.which) {
                continue;
            }
            // what it reads is held as its own cut says (L §8.2 `held`)
            if !date.plain {
                engine.move_ask_cut(ctx.cut)?;
            }
            engine.push();
            let read = date.read(m, engine, (scope, ctx));
            let met = engine.pop_alone();
            if matches!(date.written, Written::Pin(_)) {
                clauses.merge(&met);
            }
            match read? {
                Ok(inside) => ctx = inside,
                Err(hole) => return Ok(Err(hole)),
            }
        }
        engine.move_ask_cut(ctx.cut)?;
        let outside = Ctx {
            layer: Layer::BASE,
            law: ctx.law.filter(|_| ask.law.is_some()),
            cut: if ask.known.is_some() { ctx.cut } else { m.on },
            ..ctx
        };
        if !which.pins.is_empty() {
            engine.push();
            let read = engine.with_pins(m, &which.pins, scope, ctx);
            clauses.merge(&engine.pop_alone());
            match read? {
                Ok(inside) => ctx = inside,
                Err(hole) => return Ok(Err(hole)),
            }
        }
        let mut asked = BTreeSet::new();
        for id in clauses.ids() {
            let entry = engine.entries.entry(*id)?;
            if entry.word == "pinned" {
                asked.insert(entry.text.clone());
            }
        }
        Ok(Ok(LineWorld {
            ctx,
            clauses,
            base,
            unpinned: (!ask.pins.is_empty()).then_some(outside),
            asked,
        }))
    }

    /// Leaves `world`: its layers are freed with what was read in them, and `around`, the
    /// world it was entered in, holds again. L §5.18.
    ///
    /// # Errors
    ///
    /// `ENGINE-INVARIANT` for a world left out of order.
    pub(super) fn leave(
        engine: &mut Engine,
        world: &LineWorld,
        around: Option<&LineWorld>,
    ) -> Result<(), Stop> {
        engine.close_layer(world.ctx.layer)?;
        engine.close_layer(world.base.layer)?;
        around.map_or(Ok(()), |outer| outer.hold(engine))
    }

    /// The binding tuples of ask `ask`, read in `outer`, the world in force: where a clause is
    /// set for each, its `where` in the tuple's own world; or the hole of a domain that is one,
    /// the ask's line (refcore's `tuples`). An ask that binds nothing has one tuple. L §5.18.
    ///
    /// # Errors
    ///
    /// The refusals the domains and `where`s meet.
    pub(super) fn tuples(
        &self,
        m: &Reality,
        (ask, engine): (&Ask, &mut Engine),
        outer: &LineWorld,
    ) -> Result<Result<Vec<Tuple>, Hole>, Stop> {
        if ask.binds.is_empty() {
            return Ok(Ok(vec![Tuple {
                env: Env::empty(),
                brought: Collected::default(),
                bad: None,
            }]));
        }
        if !self.each {
            let read = engine.tuples(m, &ask.binds, (&Env::empty(), outer.ctx))?;
            return Ok(read.map(|members| members.into_iter().map(Tuple::of).collect()));
        }
        self.own_tuples(m, (ask, engine), outer)
    }

    /// The binding tuples of an ask with a clause set for each, depth first as an aggregate
    /// binds its own: a `where` is asked as soon as what it may read is bound, so a tuple it
    /// leaves out reads no later domain and no clause; a domain of a tuple that stays is the
    /// ask's line where it is a hole, once no other refuses. L §5.6, §5.18, §5.11.
    fn own_tuples(
        &self,
        m: &Reality,
        (ask, engine): (&Ask, &mut Engine),
        outer: &LineWorld,
    ) -> Result<Result<Vec<Tuple>, Hole>, Stop> {
        let mut out = Vec::new();
        let mut domain_hole: Option<Hole> = None;
        let mut work = vec![(
            0_usize,
            Member {
                env: Env::empty(),
                unknown: None,
                brought: Collected::default(),
            },
        )];
        while let Some((level, member)) = work.pop() {
            let Some(bind) = ask.binds.get(level) else {
                out.extend(self.tuple(m, (ask, engine), outer, member)?);
                continue;
            };
            let mut left_out = false;
            for filter in self.filters.iter().filter(|f| f.at == level) {
                left_out =
                    left_out || self.leaves_out(m, (ask, engine), (filter, &member.env), outer)?;
            }
            if left_out {
                continue;
            }
            let next_level = level
                .checked_add(1)
                .ok_or_else(|| invariant("a binding's position"))?;
            let open = Bind {
                filter: None,
                ..bind.clone()
            };
            let scope = (&member.env, outer.ctx);
            let inner = match engine.tuples(m, core::slice::from_ref(&open), scope)? {
                Ok(inner) => inner,
                Err(hole) => {
                    domain_hole.get_or_insert(hole);
                    continue;
                }
            };
            for next in inner.into_iter().rev() {
                let mut brought = member.brought.clone();
                brought.merge(&next.brought);
                work.push((
                    next_level,
                    Member {
                        env: next.env,
                        unknown: spread(&[member.unknown.as_ref(), next.unknown.as_ref()]),
                        brought,
                    },
                ));
            }
        }
        Ok(domain_hole.map_or(Ok(out), Err))
    }

    /// The tuple of `member`, its clauses set for it and its `where`s read in its own world;
    /// none where one leaves it out. A clause that is a hole or refused is the tuple's line,
    /// unless a `where` that may not read it leaves the tuple out (refcore's `tuples`, its
    /// loop). L §5.18.
    fn tuple(
        &self,
        m: &Reality,
        (ask, engine): (&Ask, &mut Engine),
        outer: &LineWorld,
        member: Member,
    ) -> Result<Option<Tuple>, Stop> {
        let entered = self.enter(m, (ask, engine), outer.base, Some(&member.env));
        let bad = match clause_read(entered)? {
            Ok(world) => {
                let kept = wheres_keep(m, engine, (&ask.binds, &member.env), world.ctx)?;
                Clauses::leave(engine, &world, Some(outer))?;
                let Kept::In(hole) = kept else {
                    return Ok(None);
                };
                return Ok(Some(Tuple::of(Member {
                    unknown: spread(&[member.unknown.as_ref(), hole.as_ref()]),
                    ..member
                })));
            }
            Err(bad) => bad,
        };
        outer.hold(engine)?;
        for filter in &self.filters {
            match self.leaves_out(m, (ask, engine), (filter, &member.env), outer) {
                Err(Stop::Refused(r)) if !stops_the_run(r.code()) => break,
                left_out => {
                    if left_out? {
                        return Ok(None);
                    }
                }
            }
        }
        Ok(Some(Tuple {
            bad: Some(bad),
            ..Tuple::of(member)
        }))
    }

    /// Whether `filter`, a `where` of the ask, leaves the tuple of scope `env` out, read by
    /// itself in the world the clauses it may read make, `outer` where none is the tuple's own;
    /// one of them that is a hole or refused leaves it undecided, for the whole tuple. L §5.6,
    /// §5.18.
    fn leaves_out(
        &self,
        m: &Reality,
        (ask, engine): (&Ask, &mut Engine),
        (filter, env): (&Filter<'_>, &Env),
        outer: &LineWorld,
    ) -> Result<bool, Stop> {
        let bind = core::slice::from_ref(filter.bind);
        if !filter.own {
            let kept = wheres_keep(m, engine, (bind, env), outer.ctx)?;
            return Ok(matches!(kept, Kept::Out));
        }
        let entered = self.enter_with(m, (ask, engine), outer.base, (env, &filter.reads));
        let Ok(world) = clause_read(entered)? else {
            outer.hold(engine)?;
            return Ok(false);
        };
        let kept = wheres_keep(m, engine, (bind, env), world.ctx);
        Clauses::leave(engine, &world, Some(outer))?;
        Ok(matches!(kept?, Kept::Out))
    }

    /// One tuple's line in scope `env`, in its own world where a clause is set for it, else in
    /// `outer`, which is in force: its result with the clauses it read and the dates it was read
    /// at (refcore's `answer_lines`, its loop over the combinations). A `diff` sets its clauses
    /// in each of its worlds. L §5.18, §8.2.
    ///
    /// # Errors
    ///
    /// The stops its evaluation meets.
    pub(super) fn line(
        &self,
        m: &Reality,
        (ask, engine): (&Ask, &mut Engine),
        outer: &LineWorld,
        (env, brought): (&Env, &Collected),
    ) -> Result<Lined, Stop> {
        let diff = matches!(ask.body, AskBody::Diff(_));
        let own = if self.each && !diff {
            let entered = self.enter(m, (ask, engine), outer.base, Some(env));
            match clause_read(entered)? {
                Ok(world) => Some(world),
                Err(bad) => {
                    outer.hold(engine)?;
                    return Ok(Err(bad));
                }
            }
        } else {
            None
        };
        let world = own.as_ref().unwrap_or(outer);
        if own.is_some() && matches!(ask.body, AskBody::Explain(_)) {
            for ctx in [Some(world.ctx), world.unpinned].into_iter().flatten() {
                meet_bound(m, engine, (&ask.binds, env), ctx)?;
            }
        }
        let setting = Setting {
            clauses: self,
            world,
            env,
        };
        let mut printed = match form_line(m, ask, engine, &setting)? {
            Ok(printed) => printed,
            Err(bad) => return Ok(Err(bad)),
        };
        printed.met.merge(brought);
        if !diff && !printed.alone {
            let listed = ask_pins_listed((&world.clauses, &printed.met), &engine.entries)?;
            printed.met.merge(&listed);
        }
        let dates = printed.sides.unwrap_or([Dates::of(world.ctx); 2]);
        if let Some(entered) = &own {
            Clauses::leave(engine, entered, Some(outer))?;
        }
        Ok(Ok((printed, dates)))
    }
}

impl Set {
    /// Whether the tuple's own date `which` is set.
    fn has(&self, which: Which) -> bool {
        match which {
            Which::Law => self.law,
            Which::Known => self.known,
        }
    }
}

impl<'a> Filter<'a> {
    /// The `where` `e` of binding `bind`, the ask's at place `n`, with the clauses of `dates`
    /// and `pins` it may read: a pin of an item it reaches; the law date, where it needs one;
    /// the cut, unless it reads no fact; and what each of those is read at. L §5.18, §4.3, §4.5.
    fn of(
        m: &Reality,
        ask: &Ask,
        (bind, e, n): (&'a Bind, &Expr, usize),
        (dates, pins): (&[DateClause<'a>], &[(&Pin, bool)]),
    ) -> Result<Filter<'a>, Stop> {
        let plain = |pin: &Pin| pin_parts(pin).iter().all(|part| keys_alone(m, ask, part));
        let mut parts: Vec<&Expr> = Vec::new();
        let mut own_pin = false;
        let mut reads = Set {
            law: m
                .asks_dated_where
                .contains(&(ask.id.clone(), bind.var.clone())),
            known: !reads_no_fact(m, ask, e),
            pins: Vec::new(),
        };
        for (pin, each) in pins {
            let met = match &pin.form {
                PinForm::Set { target, .. } => may_read(m, e, &target.id),
                PinForm::Law(_)
                | PinForm::Known(_)
                | PinForm::Wording(..)
                | PinForm::Scenario(_) => true,
            };
            if *each && !met {
                continue;
            }
            if *each {
                own_pin = true;
                parts.extend(pin_parts(pin));
                let dated = !plain(pin);
                reads.law |= dated;
                reads.known |= dated;
            }
            reads.pins.push(Pin::clone(pin));
        }
        // the second date is read at the first
        if let [first, second] = dates
            && reads.has(second.which)
            && !second.plain
        {
            match first.which {
                Which::Law => reads.law = true,
                Which::Known => reads.known = true,
            }
        }
        let mut own_date = false;
        for date in dates.iter().filter(|d| d.each && reads.has(d.which)) {
            own_date = true;
            parts.extend(date.parts());
        }
        let named = |b: &Bind| parts.iter().any(|part| reads_var(part, &b.var));
        let last = ask.binds.iter().rposition(named).map_or(n, |at| at.max(n));
        Ok(Filter {
            bind,
            at: last
                .checked_add(1)
                .ok_or_else(|| invariant("a binding's position"))?,
            reads,
            own: own_pin || own_date,
        })
    }
}

impl LineWorld {
    /// The engine set to answer in this world, its layers open: the cut its reads are held at,
    /// the ask's pins it lists, and the context outside them. L §8.2.
    ///
    /// # Errors
    ///
    /// `ENGINE-INVARIANT asks move no money: …` for a walk whose entries changed.
    pub(super) fn hold(&self, engine: &mut Engine) -> Result<(), Stop> {
        engine.move_ask_cut(self.ctx.cut)?;
        engine.unpinned = self.unpinned;
        engine.pins_read = PinsRead {
            keeping: self.unpinned.is_some(),
            ask: self.asked.clone(),
        };
        Ok(())
    }
}

impl Tuple {
    /// The tuple `member` binds, the hole of its `where` its line. L §5.18.
    fn of(member: Member) -> Tuple {
        Tuple {
            env: member.env,
            brought: member.brought,
            bad: member.unknown.map(|hole| Item::Value(Value::Hole(hole))),
        }
    }
}

impl<'a> DateClause<'a> {
    /// The expressions it is written with.
    fn parts(&self) -> Vec<&'a Expr> {
        match self.written {
            Written::Own(e) => vec![e],
            Written::Pin(pin) => pin_parts(pin),
        }
    }

    /// The context `ctx` with this clause's date set, read in it in scope `env`; or the hole
    /// it is (refcore's `set_clause`). L §5.18, §4.3, §4.5.
    fn read(
        &self,
        m: &Reality,
        engine: &mut Engine,
        (env, ctx): (&Env, Ctx),
    ) -> Result<Result<Ctx, Hole>, Stop> {
        let e = match self.written {
            Written::Pin(pin) => {
                return engine.with_pins(m, core::slice::from_ref(pin), env, ctx);
            }
            Written::Own(e) => e,
        };
        let v = engine.value(m, e, env, ctx)?;
        if let Value::Hole(hole) = v {
            return Ok(Err(hole));
        }
        let what = match self.which {
            Which::Law => "the law of an ask",
            Which::Known => "as known",
        };
        let day = match one_day(m, &v, what)? {
            Ok(day) => day,
            Err(hole) => return Ok(Err(hole)),
        };
        Ok(Ok(match self.which {
            Which::Law => Ctx {
                law: Some(day),
                ..ctx
            },
            Which::Known => Ctx {
                cut: after_on(m, day)?,
                ..ctx
            },
        }))
    }
}

/// A world entered for one line, or what is its line: a clause's hole, or its run-time refusal
/// (L §5.18, §8.4); a load or request refusal and a broken invariant stay the run's.
///
/// # Errors
///
/// Those.
pub(super) fn clause_read(
    entered: Result<Result<LineWorld, Hole>, Stop>,
) -> Result<Result<LineWorld, Item>, Stop> {
    match entered {
        Ok(Ok(world)) => Ok(Ok(world)),
        Ok(Err(hole)) => Ok(Err(Item::Value(Value::Hole(hole)))),
        Err(Stop::Refused(r)) if !stops_the_run(r.code()) => Ok(Err(Item::Refused(r))),
        Err(stop) => Err(stop),
    }
}

/// Whether a refusal of code `code` met in a clause stops more than its line. L §8.3, §8.4;
/// E §11.
fn stops_the_run(code: Code) -> bool {
    matches!(code, Code::Load(_) | Code::Req(_) | Code::EngineInvariant)
}

/// Whether the `where`s of `binds`, in binding order, keep the tuple of scope `env` in context
/// `ctx`, with the holes of those that are one; stopping at a false one (refcore's
/// `where_status`). Each reads its own variable and those bound before it: a later binding's
/// name still means there what the model gives it. L §5.18, §5.6.
fn wheres_keep(
    m: &Reality,
    engine: &mut Engine,
    (binds, env): (&[Bind], &Env),
    ctx: Ctx,
) -> Result<Kept, Stop> {
    let mut met: Option<Hole> = None;
    for bind in binds {
        engine.push();
        let kept = engine.where_holds(m, bind, &env.through(&bind.var), ctx);
        engine.pop_alone();
        match kept? {
            Kept::Out => return Ok(Kept::Out),
            Kept::In(hole) => met = spread(&[met.as_ref(), hole.as_ref()]),
        }
    }
    Ok(Kept::In(met))
}

/// Finds the planned movements and the adjustments the tuple of scope `env` binds in its own
/// world, or in the one outside its pins, `ctx`, before its line is explained there: the tuple
/// holds them, so what planning them read is no cause of what the line explains (refcore's
/// tuple holds its instance). A refusal met so is the line's to meet. L §5.18 Explanation
/// order; E §10.
fn meet_bound(
    m: &Reality,
    engine: &mut Engine,
    (binds, env): (&[Bind], &Env),
    ctx: Ctx,
) -> Result<(), Stop> {
    for bind in binds {
        let Some(Value::Mv(movement)) = env.get(&bind.var).map(|v| &v.value) else {
            continue;
        };
        // a decision is read as its walk ran it, which an explanation prints itself
        if matches!(&movement.src, MvSrc::Inst(id, _) if m.moves.get(id).is_none_or(|mv| mv.decision))
        {
            continue;
        }
        engine.push();
        let met = engine.mv_record(m, movement, ctx);
        engine.pop_alone();
        match met {
            Err(Stop::Refused(r)) if !stops_the_run(r.code()) => {}
            found => {
                found?;
            }
        }
    }
    Ok(())
}

/// The axis an axis pin fixes, with its option; none for another pin. L §5.5.
fn axis_of(m: &Reality, pin: &Pin) -> Result<Option<(String, String)>, Stop> {
    let PinForm::Set { target, value, .. } = &pin.form else {
        return Ok(None);
    };
    if m.names.kind(&target.id) != Some(NameKind::Axis) {
        return Ok(None);
    }
    Ok(Some((target.id.clone(), axis_pinned(value)?)))
}

/// Whether expression `e` of ask `ask` holds literals and keys alone, the line's own among
/// them: it reads no fact, so no law date and no cut (refcore's `names_keys_alone`). L §5.18.
fn keys_alone(m: &Reality, ask: &Ask, e: &Expr) -> bool {
    let mut work = vec![e];
    while let Some(x) = work.pop() {
        if !plain_node(m, ask, x) {
            return false;
        }
        work.extend(expr_parts(x));
    }
    true
}

/// Whether node `x` is a literal, a key of ask `ask`'s line, or a test or list of its parts.
/// L §5.18.
fn plain_node(m: &Reality, ask: &Ask, x: &Expr) -> bool {
    if let Expr::Name(n) = x {
        return m.names.kind(n).is_none() || ask.binds.iter().any(|b| b.var == *n);
    }
    matches!(
        x,
        Expr::Lit(_)
            | Expr::Str(_)
            | Expr::List(_)
            | Expr::Paren(_)
            | Expr::Cmp(_)
            | Expr::And(_)
            | Expr::Or(_)
            | Expr::Not(_)
            | Expr::Neg(_)
            | Expr::In(_)
    )
}

/// The built-ins whose value follows from their arguments alone, so that of keys and literals
/// they give one value at every cut. Not among them: an aggregate, a balance, a reading and what
/// reads a table, a place's life or a row's day (`band_lo`, `band_hi`, `marginal`, `lifespan`,
/// `since`, `gap`, `observed`, `missing`). L §5.7, §7.2.
const FACTLESS: [&str; 34] = [
    "pos",
    "round",
    "min",
    "max",
    "abs",
    "pow",
    "exp",
    "ln",
    "sqrt",
    "periodic",
    "factor",
    "accrue",
    "dcf",
    "minor",
    "unit",
    "overlap_days",
    "age",
    "age_months",
    "window",
    "is_business",
    "add_business",
    "last_business",
    "schedule",
    "days_between",
    "add_days",
    "add_months",
    "add_years",
    "start_of",
    "end_of",
    "year_of",
    "quarter_of",
    "month_of",
    "day_of",
    "weekday",
];

/// Whether expression `e` of ask `ask` reads no fact, so says the same at every cut: literals,
/// `never` among them, the line's keys and the units' names, their arithmetic, a `to`, a
/// period's fields and the built-ins of [`FACTLESS`]. L §5.18, §4.5.
fn reads_no_fact(m: &Reality, ask: &Ask, e: &Expr) -> bool {
    let mut work = vec![e];
    while let Some(x) = work.pop() {
        let counted = matches!(
            x,
            Expr::Sum(..) | Expr::Prod(..) | Expr::If(..) | Expr::To(..) | Expr::None | Expr::Never
        ) || matches!(x, Expr::Name(n) if m.names.kind(n) == Some(NameKind::Unit));
        let called = matches!(x, Expr::Call(call) if FACTLESS.contains(&call.name.as_str()) && !m.bands.contains(&call.name));
        let field = matches!(x, Expr::Post(base, posts) if posts.iter().all(|p| matches!(p, Postfix::Field(_)))
            && matches!(&**base, Expr::Name(n) if ask.binds.iter().any(|b| b.var == *n && by_index(m, b))));
        if !counted && !called && !field && !plain_node(m, ask, x) {
            return false;
        }
        work.extend(expr_parts(x));
    }
    true
}

/// Whether binding `bind` ranges over an index, a list or a range: its key's fields, a
/// period's, are read of no fact. L §2.5.
fn by_index(m: &Reality, bind: &Bind) -> bool {
    match &bind.domain {
        Domain::Name { id, .. } => m.indexes.place(id).is_some(),
        Domain::List(_) | Domain::Range(_) => true,
    }
}

/// Whether expression `e` names a key of ask `ask`'s line, a variable of its own `for`, wherever
/// in it the name stands: under a query, a score or a split, or as a keyed band's key. The
/// variables `e` binds itself are its own, and none has a name of the line (L §2.5). L §5.18.
pub(crate) fn names_a_for(ask: &Ask, e: &Expr) -> bool {
    ask.binds.iter().any(|b| reads_var(e, &b.var))
}

/// The expressions of pin `pin`: a value pin's value and keys, a date pin's date.
pub(crate) fn pin_parts(pin: &Pin) -> Vec<&Expr> {
    match &pin.form {
        PinForm::Set { target, value, .. } => {
            let mut out = vec![value];
            for key in target.keys.iter().flatten() {
                if let Key::Expr(e) = key {
                    out.push(e);
                }
            }
            out
        }
        PinForm::Law(e) | PinForm::Known(e) | PinForm::Wording(e, _) => vec![e],
        PinForm::Scenario(_) => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use crate::api::{Asks, Files, Given, Request, run};

    /// A fee of 1.00 PLN known from January, 2.00 PLN from June in law, known in May; a law
    /// date `d` and a cut `kd` per key; a scenario `sc` whose own `other` is 30.00 PLN.
    const MODEL: &str = "model o\n  tally 2\n  on 2026-12-31\n  start 2026-01-01\n  end \
        2026-12-31\n\nsource s \"s\"\n\nunit PLN: currency minor 0.01\n\naxis plan\n  lo \"l\"\n  \
        hi \"h\"\n\nindex ks = int 1..3\n\ninput fee: money PLN\ninput other: money PLN\ninput \
        d[k in ks]: date\ninput pd[p in plan]: date\ninput kd[k in ks]: date\ninput dd: \
        date\ninput dh: date\ninput cap: int\ninput m15: money PLN\n\nversion v\n  cite s\n  \
        governs always\n  known 2026-01-01\n  d[1] = 2026-02-01\n  d[2] = 2026-08-01\n  d[3] = ? \
        \"which law\"\n  pd[lo] = 2026-07-01\n  pd[hi] = 2026-08-01\n  kd[1] = 2026-02-01\n  \
        kd[2] = 2026-06-01\n  kd[3] = 2026-06-01\n  dh = ? \"which cap\"\n  m15 = 1.50 \
        PLN\n\nversion v1\n  cite s\n  governs 2026-01-01..\n  known 2026-01-01\n  fee = 1.00 \
        PLN\n  other = 10.00 PLN\n  dd = 2026-03-01\n  cap = 2\n\nversion v2\n  cite s\n  governs \
        2026-06-01..\n  known 2026-05-01\n  replace fee = 2.00 PLN\n  replace other = 20.00 \
        PLN\n  replace cap = 3\n\n";

    const SCENARIO: &str = "scenario sc over o\n  tally 2\n  from 2026-03-01\n\nversion sv\n  \
        cite s\n  governs 2026-03-01..\n  known 2026-02-01\n  replace other = 30.00 PLN\n";

    /// The lines of `ask` on the model, but its warnings.
    fn lines(ask: &str) -> Vec<String> {
        lines_of(MODEL, ask)
    }

    /// The lines of `ask` on model text `model`, but its warnings.
    fn lines_of(model: &str, ask: &str) -> Vec<String> {
        let given = [
            ("o.tally", format!("{model}ask q: {ask}\n")),
            ("sc.tally", SCENARIO.to_owned()),
        ]
        .into_iter()
        .map(|(path, text)| Given {
            path: path.to_owned(),
            bytes: Some(text.into_bytes()),
        })
        .collect();
        run(Files::new(given), &Request::new(Asks::Every))
            .expect("an answer")
            .lines()
            .iter()
            .filter(|l| !l.starts_with("warning: "))
            .cloned()
            .collect()
    }

    /// Those of `ask` that head a result.
    fn heads(ask: &str) -> Vec<String> {
        let mut out = lines(ask);
        out.retain(|l| !l.starts_with(' '));
        out
    }

    #[test]
    fn the_cut_is_set_first_unless_it_needs_a_law_date() {
        // L §5.18: `law cut` reads the cut `as known` set; a cut read from a law-dated row is
        // read at the line's law date, whichever is written first
        assert_eq!(
            lines("fee law cut as known 2026-04-01"),
            ["q: 1.00 PLN", "  law date 2026-04-01, cut 2026-04-01"],
            "the law at the cut"
        );
        for ask in [
            "fee law 2026-08-01 as known dd",
            "fee with known dd, law 2026-08-01",
        ] {
            assert_eq!(heads(ask), ["q: 1.00 PLN"], "{ask}");
        }
    }

    #[test]
    fn a_pin_that_sums_movements_over_a_day_of_the_key_is_set_for_each_tuple() {
        // L §5.11, a pin's keys; §5.18: the span an aggregate's binding states is read in the
        // tuple too, its `from` as its `to`
        let moves = "place world: outside lives 1900-01-01..\n\nplace c: accounts PLN lives \
            2026-01-01..\n\nkind pays: transfers\n\nmove pay: pays\n  on dp\n  leg cash from world \
            to c amount m15\n\ninput dp: date\n\nversion vp\n  cite s\n  governs always\n  known \
            2026-01-01\n  dp = 2026-05-05\n  opening[c] = 0.00 PLN at 2026-01-01 start\n\n";
        for (span, first, second) in [
            ("d[k] .. 2026-12-31", "1.50", "0.00"),
            ("2026-01-01 .. d[k]", "0.00", "1.50"),
        ] {
            let sum = format!("sum(p.cash.amount for p in pays over {span})");
            let ask = format!("m15 for k in ks where k <= 2 with m15 = ({sum})");
            let mut got = lines_of(&format!("{MODEL}{moves}"), &ask);
            got.retain(|l| !l.starts_with(' '));
            let lines = [
                format!("q (k = 1): {first} PLN"),
                format!("q (k = 2): {second} PLN"),
            ];
            assert_eq!(got, lines, "{ask}");
        }
    }

    #[test]
    fn a_clause_that_names_a_key_is_set_for_each_tuple() {
        // the pin is read at each tuple's law date, the `where` in each tuple's own world
        assert_eq!(
            heads("fee for k in [1, 2] with fee = other law d[k]"),
            ["q (k = 1): 10.00 PLN", "q (k = 2): 20.00 PLN"],
            "the pin at each law date"
        );
        assert_eq!(
            heads("fee for k in [1, 2] where fee > m15 law d[k]"),
            ["q (k = 2): 2.00 PLN"],
            "the where at each law date"
        );
        assert_eq!(
            heads("fee for k in ks law 2026-08-01 as known kd[k]"),
            [
                "q (k = 1): 1.00 PLN",
                "q (k = 2): 2.00 PLN",
                "q (k = 3): 2.00 PLN"
            ],
            "the fee at each cut"
        );
    }

    #[test]
    fn a_clause_that_names_no_key_is_read_by_the_domains() {
        assert_eq!(
            heads("k for k in 1 .. cap step 1 law 2026-02-01"),
            ["q (k = 1): 1", "q (k = 2): 2"],
            "cap is 2 in February"
        );
        assert_eq!(
            heads("k for k in 1 .. cap step 1 law 2026-08-01"),
            ["q (k = 1): 1", "q (k = 2): 2", "q (k = 3): 3"],
            "cap is 3 in August"
        );
    }

    #[test]
    fn a_tuples_clause_that_is_a_hole_is_its_line() {
        // the tuples after it are read in their own worlds
        assert_eq!(
            heads("fee for k in [3, 2] law d[k]"),
            ["q (k = 3): ?\"which law\" (d[3])", "q (k = 2): 2.00 PLN"],
            "the hole, then the next tuple in its own world"
        );
        // a `where` that needs no law date leaves the tuple out whatever the law is: one of
        // keys alone, or one a pin gives
        for (ask, kept) in [
            ("fee for k in ks where k < 3 law d[k]", 2),
            (
                "fee for k in ks where fee < m15 with fee = other law d[k]",
                1,
            ),
            (
                "fee for k in ks where fee < m15 with fee = 5.00 PLN law d[k]",
                0,
            ),
        ] {
            assert_eq!(heads(ask).len(), kept, "{ask}");
        }
        // one of keys alone does so beside another binding's that reads a clause
        assert_eq!(
            heads("fee for k in ks where k < 3, j in [1] where fee < m15 law d[k]"),
            ["q (k = 1, j = 1): 1.00 PLN"],
            "k = 3 is left out by its own `where`, whatever `j`'s would read"
        );
        assert_eq!(
            heads("fee for k in ks law dh"),
            ["q: ?\"which cap\" (dh)"],
            "one set for every line is the ask's one line"
        );
    }

    #[test]
    fn two_pins_of_one_cell_refuse_the_tuple_that_ties_them() {
        // L §4.6 step 4: refused at the cell, not in the tuples whose pins part; the world
        // before the tuples pins d[2] alone, which isn't the tie's
        assert_eq!(
            heads("d[2] for k in [1, 2] with d[k] = 2026-03-03, d[2] = 2026-04-04"),
            [
                "q (k = 1): 2026-04-04",
                "q (k = 2): refused: RUN-CONFLICT pins d[2] = 2026-03-03 and d[2] = 2026-04-04 \
                 both hold for d[2]",
            ],
            "the tie refused, and only there"
        );
    }

    #[test]
    fn a_diff_sets_the_clauses_in_each_of_its_worlds() {
        assert_eq!(
            lines("diff(fee) in sc against o with fee = other law 2026-08-01"),
            [
                "q: diff in sc against o: 1 changed, 0 added, 0 removed, 0 unchanged",
                "  changed fee: 30.00 PLN against 20.00 PLN",
                "  pinned: fee = 20.00 PLN",
                "  pinned: fee = 30.00 PLN",
                "  world: o",
                "  world: sc",
                "  law date 2026-08-01, cut 2026-12-31",
            ],
            "the pin read in each world"
        );
    }

    #[test]
    fn options_read_at_other_dates_print_apart() {
        // 2.00 PLN at both law dates, which the line under each result states
        assert_eq!(
            lines("fee law pd[plan]"),
            [
                "q [plan = lo]: 2.00 PLN",
                "  reading: plan = lo",
                "  law date 2026-07-01, cut 2026-12-31",
                "q [plan = hi]: 2.00 PLN",
                "  reading: plan = hi",
                "  law date 2026-08-01, cut 2026-12-31",
            ],
            "a line for each law date"
        );
    }

    #[test]
    fn a_law_that_needs_a_law_date_is_refused_at_load() {
        // the law itself, and the domain of a key it names
        for (ask, input) in [
            ("fee law dd", "dd"),
            ("fee for k in 1 .. cap step 1 law d[k]", "cap"),
        ] {
            assert_eq!(
                lines(ask),
                [format!(
                    "refused: LOAD-LAWDATE ask q reads law-dated {input} directly, without law \
                     (o.tally:59)"
                )],
                "{ask}"
            );
        }
    }

    #[test]
    fn a_tuples_where_reads_no_later_bindings_name() {
        // L §5.6: a `where` may read the binds before it, so `j` in the first is the member of
        // `names`, not the number the second binding gives; in the tuple's world as in the
        // one before its clauses (`d[3]` is a hole, and so is its law date)
        let names = "index names = [j, n]\n\ninput r[a in names]: int\n\nversion vr\n  cite s\n  \
            governs always\n  known 2026-01-01\n  r[j] = 5\n  r[n] = 1\n\n";
        let model = format!("{MODEL}{names}");
        for (ask, kept) in [
            (
                "m15 for k in ks where r[j] > 1, j in 1 .. 2 step 1 law d[k]",
                6,
            ),
            (
                "m15 for k in ks where r[j] < 1, j in 1 .. 2 step 1 law d[k]",
                0,
            ),
        ] {
            let mut out = lines_of(&model, ask);
            out.retain(|l| !l.starts_with(' '));
            assert_eq!(out.len(), kept, "{ask}: {out:?}");
            assert!(!out.iter().any(|l| l.contains("RUN-KEY")), "{ask}: {out:?}");
        }
    }

    #[test]
    fn an_explained_tuples_movement_brings_no_cause_of_its_own() {
        // L §5.18 Explanation order, E §10: the tuple holds its movement, so the rows it was
        // planned from are no cause of `tag`, in the first tuple at its cut as in the next
        let moves = "place world: outside lives 1900-01-01..\n\nplace c: accounts PLN lives \
            2026-01-01..\n\nmove pay[k in ks]: transfers\n  on kd[k]\n  leg cash from world to \
            c amount m15\n\ninput tag[e in transfers]: int\n\n";
        let outside = "explain tag[e] for e in transfers over 2026-02 with known e.day";
        let body = lines_of(&format!("{MODEL}{moves}"), outside);
        assert!(
            !body.iter().any(|l| l.contains("row v:")),
            "inside the pins and outside them: {body:?}"
        );
        let ask = "explain tag[e] for e in transfers over 2026-02, k in [1, 2] as known e.day";
        let line = |k: u8| {
            [
                format!("q (e = pay[1], k = {k}): ?\"tag at pay[1]: no value\" (tag[pay[1]])"),
                "  unfulfilled: pay[1]".to_owned(),
                "  cut 2026-02-01".to_owned(),
            ]
        };
        assert_eq!(
            lines_of(&format!("{MODEL}{moves}"), ask),
            [line(1), line(2)].concat(),
            "no row of its day or its amount"
        );
    }

    /// Two keys, the first of whose rows is a hole or divides by nothing, whatever reads it.
    const ROWS: &str = "index ks = int 1..2\n\nkind crew: parties\n\ninput w[k in ks]: \
        num\ninput ok[k in ks]: bool\ninput n[k in ks]: num\ninput d[k in ks]: date\ninput \
        c: num\ninput lo: int\ninput other: money PLN\n\nband tar[k in ks](x: num): num\n\ndef top[k in ks]: num\n  rule \
        base = 1 / n[k]\n\nversion v\n  cite s\n  governs always\n  known 2026-01-01\n  w[1] = \
        1\n  w[2] = 3\n  ok = true\n  ok[1] = false\n  other = 1.00 PLN\n  n[1] = 0\n  n[2] = 1\n  c = 1\n  lo = \
        1\n  d[1] = ? \"no day yet\"\n  d[2] = 2026-02-01\n  tar[1]: [0, inf) = 100\n  \
        tar[2]: [0, inf) = 200\n  crew + [ola] lives 2026-01-01..\n\n";

    /// The heads of `ask` on [`ROWS`].
    fn rows(ask: &str) -> Vec<String> {
        let head = MODEL.split("axis plan").next().expect("the model's head");
        let mut out = lines_of(&format!("{head}{ROWS}"), ask);
        out.retain(|l| !l.starts_with(' '));
        out
    }

    #[test]
    fn a_clause_is_looked_into_whatever_form_holds_its_names() {
        // L §5.18: a clause that names no key of the line is read by the domains, its own
        // variables aside; one that names a key anywhere is the tuple's
        for (form, count) in [
            ("sum(w[j] for j in ks) / 2", 2),
            ("mean(w[j] for j in ks)", 2),
            ("quantile(w[j] for j in ks, 1)", 3),
            ("share(w[j] > 0 for j in ks) + 1", 2),
            ("crps(w[j] for j in ks, 1) * 4 orient lower", 2),
        ] {
            let ask = format!("k for k in 1 .. c step 1 with c = {form}");
            assert_eq!(rows(&ask).len(), count, "{ask}: {:?}", rows(&ask));
        }
        for (form, first, second) in [
            ("sum(tar[k](w[j]) for j in ks)", "200", "400"),
            ("tar[k](1) + sum(w[j] for j in ks)", "104", "204"),
            ("mean(tar[k](w[j]) for j in ks)", "100", "200"),
        ] {
            let lines = [
                format!("q (k = 1): {first}"),
                format!("q (k = 2): {second}"),
            ];
            assert_eq!(
                rows(&format!("c for k in ks with c = {form}")),
                lines,
                "{form}"
            );
        }
    }

    #[test]
    fn every_check_of_what_an_ask_reads_looks_into_every_form() {
        // a cut after `on` stated in any form is the request's (E §11 `REQ-CLOCK`)
        for ask in [
            "mean(w[j] as if {known 2030-01-01} for j in ks)",
            "c for k in 1 .. (c as if {known 2030-01-01}) step 1",
        ] {
            let clock = "refused: REQ-CLOCK known 2030-01-01 is after the model's on 2026-12-31";
            assert_eq!(rows(ask), [clock], "{ask}");
        }
        // two pins of one cell, its key an aggregate of the text alone (L §4.6 step 4)
        let tied = rows("w[1] with w[max(j for j in ks)] = 1, w[max(j for j in ks)] = 2");
        assert!(
            tied.len() == 1 && tied.iter().all(|l| l.starts_with("refused: LOAD-OVERLAP ")),
            "{tied:?}"
        );
        // a binding's day that an aggregate gives reads no variable of the binding (L §5.7)
        let day = "count(p in crew on max(d[j] for j in ks where j > 1))";
        assert_eq!(rows(day), ["q: 1"], "{day}");
    }

    #[test]
    fn a_tuple_a_where_leaves_out_gives_nothing_of_its_later_domains_or_clauses() {
        // L §5.6, each `where` filters at its own bind: whatever key 1's rows would give a
        // later domain or a clause. A `where` that reads a fact reads it at the tuple's cut,
        // so the cut's own hole is its line; one of keys alone, however written, doesn't: every
        // built-in whose value follows from its arguments alone (ruling 81)
        let keyed = [
            "pos(k) > 1",
            "k + 0 > 1",
            "k > 1",
            "max(k, 1) > 1",
            "min(k, k + 1) > 1",
            "abs(round(k, 1, down)) > 1",
            "(sqrt(pow(k, 1)) to 0.01) > 1",
            "(exp(k - 1) to 0.01) > 1 and (ln(k) to 0.01) > 0",
            "k * minor(PLN) > minor(PLN)",
            "k > 1 and unit(k * minor(PLN)) == PLN",
            "age(2020-01-01, add_years(2020-01-01, k)) > 1",
            "age_months(2020-01-01, add_months(2020-01-01, k)) > 1",
            "dcf(2026-01-01, add_days(2026-01-01, k - 1), act365) > 0",
            "overlap_days(2026-01-01, add_days(2026-01-01, k - 1), 2026-01) > 1",
            "k > 1 and window(2026-01-01, 2026-01-02) < never",
        ];
        let facts = ["ok[k]", "k > lo", "pos(k) > 1", "k + 0 > 1", "k > 1"];
        let pins: &[&str] = &["with c = n[k]", "with c = 1 / n[k]"];
        let cuts: &[&str] = &["as known d[k]", "with known d[k], c = 1 / n[k]"];
        for (filters, clauses) in [(&facts[..], pins), (&keyed[..], cuts)] {
            for (filter, clause) in filters
                .iter()
                .flat_map(|f| clauses.iter().map(move |c| (f, c)))
            {
                let alone = format!("w[k] for k in ks where {filter} {clause}");
                assert_eq!(rows(&alone), ["q (k = 2): 3"], "{alone}");
                let ask =
                    format!("w[k] for k in ks where {filter}, j in 1 .. top[k] step 1 {clause}");
                assert_eq!(rows(&ask), ["q (k = 2, j = 1): 3"], "{ask}");
                let lives = format!("w[k] for k in ks where {filter}, p in crew on d[k] {clause}");
                assert_eq!(rows(&lives), ["q (k = 2, p = ola): 3"], "{lives}");
            }
        }
        // what reads a world is that hole: an aggregate, though of keys, and a built-in of a fact
        for filter in [
            "count(j in ks where j < k) > 0",
            "max(j for j in ks where j <= k) > 1",
            "max(k, lo) > 1",
        ] {
            let ask = format!("w[k] for k in ks where {filter} as known d[k]");
            let found = rows(&ask);
            let hole = found.first().is_some_and(|line| line.contains("?\""));
            assert!(hole, "{ask}: {found:?}");
        }
        // a tuple that stays gives its domain's refusal and its clause's
        for (ask, line) in [
            (
                "w[k] for k in ks where k < 2, j in 1 .. top[k] step 1 with c = n[k]",
                "q: refused: RUN-DIV division by zero",
            ),
            (
                "c for k in ks where k < 2 with c = 1 / n[k]",
                "q (k = 1): refused: RUN-DIV division by zero",
            ),
        ] {
            assert_eq!(rows(ask), [line], "{ask}");
        }
    }
}
