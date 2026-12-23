//! An ask's clauses: which are set for each binding tuple, the order they are read in, and the world a line is evaluated in between setting them and leaving it.
//! Spec: L §5.18 (The world of an ask: `in`, `as known` read at `on`, `law` read at that cut,
//! the pins each at both without the others; a clause that names a key of the line, or is read
//! at a date or cut that does, is set per tuple, whose `where` reads it), §4.3, §4.5, §5.11 (a
//! clause that is a hole makes the line that hole), §5.5 (a clause reads the axis options of its
//! combination), §8.2 (a pin or a clause formed per binding tuple).
//! Twin: engine/tools/refcore/ask.py (`ClausePlan`, `line_world`, `set_clause`, `tuples`,
//! `where_in`); node.py (`names_var`, `names_keys_alone`).
//! Invariants: the walk of a clause's names is conservative: a form whose parts it doesn't
//! follow may name any variable, so a clause is taken as formed per tuple rather than its
//! variable read as a key literal; nothing recurses (a worklist, R-16); a world is left in the
//! order it was entered, its layers freed with it, and the world around it holds again.

use std::collections::BTreeSet;

use super::answer::{Setting, form_line};
use super::check::Printed;
use super::register::{Dates, ask_pins_listed};
use crate::base::Code;
use crate::eval::{
    Collected, Ctx, Engine, Entry, Env, Item, Kept, Layer, Member, PinsRead, after_on, axis_pinned,
    names_in, one_day, world_named,
};
use crate::hole::{Hole, spread};
use crate::load::expr_children;
use crate::model::{MvSrc, NameKind, Reality, Value};
use crate::syntax::{Ask, AskBody, Bind, Domain, Expr, Key, OfQ, Pin, PinForm, Step, Stop};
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
    /// The other pins, as written.
    pins: Vec<Pin>,
    /// Those of `pins` set before the tuples are bound.
    before: Vec<Pin>,
    /// The options its axis pins fix, in force as every clause is read (L §5.5).
    options: Vec<(String, String)>,
    /// Whether some clause is set for each tuple.
    each: bool,
    /// Whether the tuple's law date is all that is set for it: a `where` that needs none is
    /// then the tuple's own before the clause is read.
    law_alone: bool,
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
        let known_each = dates.iter().any(|d| d.each && d.which == Which::Known);
        let (mut pins, mut before, mut options) = (Vec::new(), Vec::new(), Vec::new());
        for pin in &ask.pins {
            if matches!(pin.form, PinForm::Law(_) | PinForm::Known(_)) {
                continue;
            }
            pins.push(pin.clone());
            let axis = axis_of(m, pin)?;
            let set_each = axis.is_none() && !matches!(pin.form, PinForm::Scenario(_)) && {
                let parts = pin_parts(pin);
                parts.iter().any(|e| names_a_for(ask, e))
                    || dated_each && !parts.iter().all(|e| keys_alone(m, ask, e))
            };
            options.extend(axis);
            if !set_each {
                before.push(pin.clone());
            }
        }
        let pins_each = before.len() != pins.len();
        Ok(Clauses {
            dates,
            pins,
            before,
            options,
            each: !ask.binds.is_empty() && (dated_each || pins_each),
            law_alone: !pins_each && !known_each,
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
        engine.open_layer(m, base)?;
        engine.pins_read = PinsRead::default();
        let set = self.set(m, (ask, engine), base, env);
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
        env: Option<&Env>,
    ) -> Result<Result<LineWorld, Hole>, Stop> {
        let scope = env.cloned().unwrap_or_else(Env::empty);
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
            if env.is_none() && date.each {
                continue;
            }
            // what it reads is held as its own cut says (L §8.2 `held`)
            if !date.plain {
                engine.move_ask_cut(ctx.cut)?;
            }
            engine.push();
            let read = date.read(m, engine, (&scope, ctx));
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
        let pins = if env.is_none() {
            &self.before
        } else {
            &self.pins
        };
        if !pins.is_empty() {
            engine.push();
            let read = engine.with_pins(m, pins, &scope, ctx);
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
        let members = match self.members(m, (ask, engine), outer)? {
            Ok(members) => members,
            Err(hole) => return Ok(Err(hole)),
        };
        let mut out = Vec::with_capacity(members.len());
        for member in members {
            out.extend(self.tuple(m, (ask, engine), outer, member)?);
        }
        Ok(Ok(out))
    }

    /// The members of the ask's bindings in binding order, no `where` read: each tuple's is
    /// read in its own world. A domain that is a hole is the ask's line, unless a `where` that
    /// needs no clause leaves its tuple out before it (refcore's `members` with `defer`).
    /// L §5.18, §5.11.
    fn members(
        &self,
        m: &Reality,
        (ask, engine): (&Ask, &mut Engine),
        outer: &LineWorld,
    ) -> Result<Result<Vec<Member>, Hole>, Stop> {
        let mut out = Vec::new();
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
                out.push(member);
                continue;
            };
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
                    let bound = ask
                        .binds
                        .get(..level)
                        .ok_or_else(|| invariant("a binding past the list"))?;
                    if self.out_before(m, (ask, engine), (bound, &member.env), outer)? {
                        continue;
                    }
                    return Ok(Err(hole));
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
        Ok(Ok(out))
    }

    /// The tuple of `member`, its clauses set for it and its `where` read in its own world;
    /// none where the `where` leaves it out. A clause that is a hole or refused is the tuple's
    /// line, unless a `where` that needs none of its clauses leaves the tuple out (refcore's
    /// `tuples`, its loop). L §5.18.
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
        if self.out_before(m, (ask, engine), (&ask.binds, &member.env), outer)? {
            return Ok(None);
        }
        Ok(Some(Tuple {
            bad: Some(bad),
            ..Tuple::of(member)
        }))
    }

    /// Whether a `where` of `binds` that needs none of its clauses leaves the tuple of scope
    /// `env` out in the world before them: one that names keys alone, or, where its law date
    /// alone is missing, any if none needs one. Each is read by itself: another binding's that
    /// reads a clause doesn't bring back a tuple this one leaves out (refcore's `tuples` asks
    /// it of all of them). L §5.18.
    fn out_before(
        &self,
        m: &Reality,
        (ask, engine): (&Ask, &mut Engine),
        (binds, env): (&[Bind], &Env),
        outer: &LineWorld,
    ) -> Result<bool, Stop> {
        let undated = self.law_alone && !m.asks_dated_where.contains(&ask.id);
        for bind in binds {
            let filter = bind.filter.as_ref();
            if !filter.is_some_and(|w| undated || keys_alone(m, ask, w)) {
                continue;
            }
            match wheres_keep(m, engine, (core::slice::from_ref(bind), env), outer.ctx) {
                Err(Stop::Refused(r)) if !stops_the_run(r.code()) => return Ok(false),
                kept => {
                    if matches!(kept?, Kept::Out) {
                        return Ok(true);
                    }
                }
            }
        }
        Ok(false)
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

impl DateClause<'_> {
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
        if let Expr::Name(n) = x {
            if m.names.kind(n).is_some() && !ask.binds.iter().any(|b| b.var == *n) {
                return false;
            }
        } else if !matches!(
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
        ) {
            return false;
        }
        work.extend(expr_children(x));
    }
    true
}

/// Whether expression `e` names a variable of ask `ask`'s own `for`, by the walk of the names
/// it reads; a form whose names that walk doesn't follow (an aggregate, a walk's read) is
/// walked by [`mentions`]. L §8.2.
pub(crate) fn names_a_for(ask: &Ask, e: &Expr) -> bool {
    let Some(names) = names_in(e) else {
        return ask.binds.iter().any(|b| mentions(e, &b.var));
    };
    for name in names {
        if ask.binds.iter().any(|b| b.var == name) {
            return true;
        }
    }
    false
}

/// Whether expression `e` may name variable `var`: every part walked, those [`extra_parts`]
/// adds to the walk's children included, a binding of its own of that name too; a form whose
/// parts aren't walked here may (a conservative test: such a pin stops "not implemented"
/// rather than read the variable as a key literal). L §8.2.
fn mentions(e: &Expr, var: &str) -> bool {
    let mut work = vec![e];
    while let Some(x) = work.pop() {
        if let Expr::Name(n) = x
            && n == var
        {
            return true;
        }
        if matches!(
            x,
            Expr::Calendar(_)
                | Expr::Query(_)
                | Expr::Crps(_)
                | Expr::DistFn(_)
                | Expr::Dist(_)
                | Expr::Prorata(_)
        ) {
            return true;
        }
        work.extend(extra_parts(x));
        work.extend(expr_children(x));
    }
    false
}

/// The parts of read form `x` the walk's children leave out: an aggregate's bindings' ranges,
/// `on`, `over` and `where` and its `ties by`; a balance's `from` and `of`; a value's `by` and `of`;
/// a leg's `of`; a step read from an expression; a span's ends; an `as if`'s pins. L §8.2.
pub(crate) fn extra_parts(x: &Expr) -> Vec<&Expr> {
    let mut out: Vec<&Expr> = Vec::new();
    match x {
        Expr::Agg(agg) => {
            for bind in &agg.binds {
                if let Domain::Range(ends) = &bind.domain {
                    out.extend([&ends.0, &ends.1]);
                    out.extend(ends.2.iter());
                }
                out.extend(bind.on.iter());
                let span = bind.over.iter().flat_map(|over| [&over.from, &over.to]);
                out.extend(span.flatten());
                out.extend(bind.filter.iter());
            }
            out.extend(agg.ties.iter().flatten());
        }
        Expr::Bal(bal) => {
            out.extend(bal.proj.from.iter());
            out.extend(bal.of.iter().flat_map(of_parts));
        }
        Expr::Value(v) => {
            out.extend(v.by.iter().map(|p| &p.input));
            out.extend(v.of.iter().flat_map(of_parts));
        }
        Expr::LegOf(_, of) => out.extend(of_parts(of)),
        Expr::To(_, step) => {
            if let Step::Ref(e) = step.as_ref() {
                out.push(e);
            }
        }
        Expr::Flows(flows) => {
            out.extend([&flows.span.from, &flows.span.to].into_iter().flatten());
            out.extend(flows.for_key.iter());
        }
        Expr::Covered(pair) => out.extend([&pair.1.from, &pair.1.to].into_iter().flatten()),
        Expr::AsIf(_, pins) => {
            for pin in pins {
                out.extend(pin_parts(pin));
            }
        }
        Expr::Last(_)
        | Expr::Calendar(_)
        | Expr::Query(_)
        | Expr::Crps(_)
        | Expr::DistFn(_)
        | Expr::Dist(_)
        | Expr::Prorata(_)
        | Expr::Lit(_)
        | Expr::Str(_)
        | Expr::Name(_)
        | Expr::None
        | Expr::Never
        | Expr::Cut
        | Expr::List(_)
        | Expr::If(..)
        | Expr::Or(_)
        | Expr::And(_)
        | Expr::Not(_)
        | Expr::Neg(_)
        | Expr::Paren(_)
        | Expr::Cmp(_)
        | Expr::In(_)
        | Expr::Sum(..)
        | Expr::Prod(..)
        | Expr::Post(..)
        | Expr::Call(_)
        | Expr::Record(_) => {}
    }
    out
}

/// The expressions of an `of q`: one reference, or a pair's two.
fn of_parts(of: &OfQ) -> Vec<&Expr> {
    match of {
        OfQ::Ref(e) => vec![e],
        OfQ::Pair(a, b) => vec![a, b],
    }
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
}
