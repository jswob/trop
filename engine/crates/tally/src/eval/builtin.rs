//! The built-ins' dispatch, the number built-ins (`round`, `min`, `pow`, …) and `unit`, a key.
//! Spec: L §4.2 (the dates' and calendars' built-ins, in `dates.rs` and `business.rs`; `pos`),
//! §7.2 (`round` and the type of its result; a bare step takes the operand's unit), §5.11
//! (`min`, `max`, `missing`), §5.10 (`unit(x)`, a key of a unit kind), §3.3 (the rate
//! built-ins, in `rates.rs`), §7.1, §7.3 (`pow` by an integer, exact; a power that isn't one
//! needs `to u`), §4.4 (`min` and `max` of windows by their ends; `round`, `abs`, `pow` off
//! the list, a ranged date the hole).
//! Twin: engine/tools/refcore/evaluate.py (`e_call`, `c_min`, `c_abs`, `c_pow`,
//! `c_minor`, `c_round`, `c_pos`, `c_missing`) and mreads.py (`m_c_unit`).
//! Invariants: a hole argument makes the call that hole; a power by an integer is exact and
//! its unit raised to it; a power that isn't an integer stops `NotBuilt` (the transcendental
//! kernel is M6's); `unit` of a key of no unit kind is refused at the key, never guessed.

use super::arith::int_of;
use super::bindings::none_here;
use super::expr::{hole_of, key_index};
use super::extremes::min_max;
use super::keys::Given;
use super::state::{
    Ctx, Engine, Env, given, invariant, not_typed, num_stop, refuse, refuse_load, wrong_type,
};
use super::ty::sample;
use super::windows::{End, single, unlisted};
use crate::base::{Load, Run};
use crate::model::{
    BindInfo, Class, Code, KeyVal, Number, Reality, Shown, Unit, Value, currency_unit, money_num,
    num_money,
};
use crate::num::{Mode, Num, NumError};
use crate::read::{Asked, Found, read_input};
use crate::syntax::{Call, Expr, Key, Lit, Postfix, Stop, Value as Written};
use crate::walk::place_of;

impl Engine {
    /// A call: a band's, or a built-in's (refcore's `e_call`). L §4.2, §5.9, §5.11, §7.2.
    pub(super) fn call(
        &mut self,
        m: &Reality,
        call: &Call,
        env: &Env,
        ctx: Ctx,
    ) -> Result<Value, Stop> {
        if m.bands.get(&call.name).is_some() {
            return self.band_call(m, call, env, ctx);
        }
        match call.name.as_str() {
            "start_of" | "end_of" | "year_of" | "month_of" | "quarter_of" => {
                self.period_edge(m, call, env, ctx)
            }
            "day_of" => self.day_of(m, call, env, ctx),
            "days_between" | "add_days" | "add_months" | "add_years" | "age" | "age_months" => {
                self.day_count(m, call, env, ctx)
            }
            "overlap_days" => self.overlap(m, call, env, ctx),
            "weekday" => self.weekday(m, call, env, ctx),
            "dcf" => self.dcf(m, call, env, ctx),
            "window" => self.window_call(m, call, env, ctx),
            "is_business" => self.is_business(m, call, env, ctx),
            "add_business" => self.add_business(m, call, env, ctx),
            "last_business" => self.last_business(m, call, env, ctx),
            "schedule" => self.schedule(m, call, env, ctx),
            "round" => self.round(m, call, env, ctx),
            "min" | "max" => self.extreme(m, call, env, ctx),
            "abs" => self.abs(m, call, env, ctx),
            "pow" => self.pow(m, call, env, ctx),
            "minor" => minor_of(m, call),
            "marginal" => self.marginal(m, call, env, ctx),
            "band_lo" | "band_hi" => self.band_edge(m, call, env, ctx),
            "pos" => self.pos(m, call, env, ctx),
            "missing" => self.missing(m, call, env, ctx),
            "since" => self.since_read(m, call, env, ctx),
            "gap" => self.gap_call(m, call, env, ctx),
            "periodic" | "factor" => self.rate_call(m, call, env, ctx),
            "accrue" => self.accrue(m, call, env, ctx),
            "lifespan" => self.lifespan_of(m, call, env, ctx),
            "observed" => self.observed_call(m, call, env, ctx),
            "unit" => self.unit_call(m, call, env, ctx),
            _ => Err(Stop::NotBuilt("a built-in M1's realities don't call")),
        }
    }

    /// `unit(x)` of a place, `unit(q)` of a quantity: the unit as a key of the unit kind that
    /// holds it, `currencies` for a currency; a key of no unit kind (a place of unit `any`, a
    /// quantity unit, a compound unit, a plain number) is refused at the key, where load
    /// couldn't see it (refcore's `m_c_unit`). L §5.10 Kind and unit, §8.4.
    fn unit_call(&mut self, m: &Reality, call: &Call, env: &Env, ctx: Ctx) -> Result<Value, Stop> {
        let [arg] = call.args.as_slice() else {
            return Err(arity());
        };
        let v = self.ev(m, arg, env, ctx)?;
        if let Value::Hole(_) = v {
            return Ok(v);
        }
        let unit = if let Value::Money(money) = &v {
            currency_unit(m, money.currency()).map_err(num_stop)?
        } else if let Value::Number(n) = &v {
            n.unit()
        } else if v == Value::None && quantity_typed(m, arg, env, ctx)? {
            // the read with its keys' values, `q[k2]` (tally 2.2.1 235.6, P48 N2)
            return Err(refuse(
                Run::None,
                format!(
                    "{} is none here: a quantity",
                    super::bindings::written_bound(m, arg, env)?
                ),
            ));
        } else {
            return match place_of(m, (arg, env), v)? {
                Ok(place) => place_unit_key(m, &place),
                Err(hole) => Ok(Value::Hole(hole)),
            };
        };
        let single = match unit.terms() {
            [(u, 1)] => Some(u),
            _ => None,
        };
        if let Some(u) = single
            && (m.currencies.contains_key(u) || m.unit_kind_keys.contains_key(u))
        {
            return Ok(Value::Key(KeyVal::Thing(u.clone())));
        }
        // refused in load's words (L §8.4, 2.1.7's R5; 233.c on #241)
        let why = match single {
            Some(u) => format!("{u} is a quantity unit, a key of no unit kind"),
            None => "a plain number or a compound unit is a key of no unit kind".to_owned(),
        };
        let shown = v.text(m).map_err(num_stop)?;
        Err(refuse(Run::Domain, format!("unit of {shown}: {why}")))
    }

    /// `observed(m[k])`: its movement, a hole key's hole (refcore's `m_c_observed`).
    /// L §5.19 Realised amounts.
    fn observed_call(
        &mut self,
        m: &Reality,
        call: &Call,
        env: &Env,
        ctx: Ctx,
    ) -> Result<Value, Stop> {
        let [arg] = call.args.as_slice() else {
            return Err(arity());
        };
        let v = self.ev(m, arg, env, ctx)?;
        if let Value::Hole(h) = v {
            return Ok(Value::Hole(h));
        }
        let Value::Mv(mv) = v else {
            return Err(invariant(
                "observed of a value load let through that is no movement",
            ));
        };
        self.observed_of(m, &mv, ctx)
    }

    /// `gap(x, d)`: its two arguments, read by the walk (refcore's `m_c_gap`). L §5.19.
    fn gap_call(&mut self, m: &Reality, call: &Call, env: &Env, ctx: Ctx) -> Result<Value, Stop> {
        let [place, day] = call.args.as_slice() else {
            return Err(arity());
        };
        self.gap(m, (place, day), env, ctx)
    }

    /// The arguments of a call, evaluated in order.
    pub(super) fn args(
        &mut self,
        m: &Reality,
        call: &Call,
        env: &Env,
        ctx: Ctx,
    ) -> Result<Vec<Value>, Stop> {
        let mut out = Vec::with_capacity(call.args.len());
        for arg in &call.args {
            out.push(self.ev(m, arg, env, ctx)?);
        }
        Ok(out)
    }

    /// The arguments of a call of a date or number built-in, evaluated in order, the first
    /// `none` among them refused by its read and the built-in's name, ahead of any hole:
    /// a refusal outranks a hole (L §8.4 `RUN-NONE`'s row, E §8; tally 2.3.1 N256.8, P42).
    pub(super) fn args_named(
        &mut self,
        m: &Reality,
        call: &Call,
        env: &Env,
        ctx: Ctx,
    ) -> Result<Vec<Value>, Stop> {
        let vals = self.args(m, call, env, ctx)?;
        for (i, v) in vals.iter().enumerate() {
            named_none(m, call, (i, v), env)?;
        }
        Ok(vals)
    }

    /// `round(x, u, mode)`: the multiple of u the mode chooses, money when u is a whole
    /// number of minor units of x's currency, an int for `round(x, 1, m)` of a plain number
    /// (refcore's `c_round` and check.py's `c_round` for the result's type); a step written as
    /// a bare figure takes the operand's unit (check.py's `_stepflex`). L §7.1, §7.2, §4.4.
    fn round(&mut self, m: &Reality, call: &Call, env: &Env, ctx: Ctx) -> Result<Value, Stop> {
        let [x, u, mode] = self
            .args(m, call, env, ctx)?
            .try_into()
            .map_err(|_| arity())?;
        // refusals outrank holes (L §8; pick P12): each argument in written order, `none`
        // refused (named as written and by the built-in, R4), a known one's own check run, a
        // hole's waiting
        named_none(m, call, (0, &x), env)?;
        named_none(m, call, (1, &u), env)?;
        if given(&u, "round")? {
            positive_step(m, &u)?;
        }
        named_none(m, call, (2, &mode), env)?;
        if given(&mode, "round")? {
            rounding_mode(m, "round", &mode)?;
        }
        if x.as_hole().is_some() || u.as_hole().is_some() || mode.as_hole().is_some() {
            return hole_of(&[x.as_hole(), u.as_hole(), mode.as_hole()]);
        }
        // off the list: a ranged date is the hole (L §4.4)
        if let Some(hole) = unlisted(&[&x, &u, &mode], "round") {
            return Ok(Value::Hole(hole));
        }
        let step = bare_step(call.args.get(1), u);
        // a window of one day is that day (F3)
        round_values(m, &single(&x), &step, &mode)
    }

    /// `min(a, b, …)`, `max(a, b, …)`: a bare figure takes the unit of an argument with one;
    /// of windows, the window of the extremes of their ends (refcore's `c_min`, `coerce_flex`,
    /// `agg_minmax`, `extreme`). L §5.11, §4.4.
    fn extreme(&mut self, m: &Reality, call: &Call, env: &Env, ctx: Ctx) -> Result<Value, Stop> {
        let snap = self.trace_snap();
        let vals = self.args(m, call, env, ctx)?;
        let holes: Vec<Option<&crate::hole::Hole>> = vals.iter().map(Value::as_hole).collect();
        // a refusal outranks a hole, and a none beside a hole names its read and the
        // built-in too (L §8.4 `RUN-NONE`'s row; tally 2.3.1 R4, P31, P42 B1)
        if let Some(i) = vals.iter().position(|v| *v == Value::None) {
            return Err(none_arg(m, call, i, env, &call.name));
        }
        if holes.iter().any(Option::is_some) {
            return hole_of(&holes);
        }
        if vals.is_empty() {
            return Err(arity());
        }
        let pick = if call.name == "min" {
            End::Low
        } else {
            End::High
        };
        let vals = coerce_flex(m, vals)?;
        let Some(snap) = snap else {
            return min_max(m, vals, pick);
        };
        let extreme = min_max(m, vals.clone(), pick)?;
        // explained by its first winning term, the arguments in the order written (L §5.18)
        let terms: Vec<(&Expr, &Env, Value)> = call
            .args
            .iter()
            .zip(vals)
            .map(|(a, v)| (a, env, v))
            .collect();
        self.trace_winner(m, (snap, &extreme), &terms, ctx)?;
        Ok(extreme)
    }

    /// `pow(x, n)`: x to the integer power n, exact, its unit to the n-th power, a `num`; a
    /// power that isn't an integer needs the transcendental kernel (refcore's `c_pow`).
    /// L §3.3, §7.1, §7.3.
    fn pow(&mut self, m: &Reality, call: &Call, env: &Env, ctx: Ctx) -> Result<Value, Stop> {
        let [x, k] = self
            .args_named(m, call, env, ctx)?
            .try_into()
            .map_err(|_| arity())?;
        if x.as_hole().is_some() || k.as_hole().is_some() {
            return hole_of(&[x.as_hole(), k.as_hole()]);
        }
        // off the list: a ranged date is the hole (L §4.4)
        if let Some(hole) = unlisted(&[&x, &k], "pow") {
            return Ok(Value::Hole(hole));
        }
        // a window of one day is that day (F3)
        pow_value(m, &single(&x), &single(&k))
    }

    /// `lifespan(k)`: thing k's lifespan as the cut sees it, a record of its first day `from`
    /// and its last `to`, `never` for an open end and the stated hole for an end not yet known
    /// (`HOLE-STATED`); a thing added after the cut is `RUN-KEY` (refcore's `c_lifespan`).
    /// L §5.7.
    fn lifespan_of(
        &mut self,
        m: &Reality,
        call: &Call,
        env: &Env,
        ctx: Ctx,
    ) -> Result<Value, Stop> {
        let [v] = self
            .args(m, call, env, ctx)?
            .try_into()
            .map_err(|_| arity())?;
        if let Value::Hole(_) = v {
            return Ok(v);
        }
        if v == Value::None {
            return Err(refuse(
                Run::None,
                "a value is none here: lifespan".to_owned(),
            ));
        }
        let Value::Key(KeyVal::Thing(name)) = v else {
            // a movement bound over an event kind has no lifespan (L §5.7): load lets it
            // through, and neither the spec nor refcore gives its run's text
            return Err(Stop::NotBuilt(
                "lifespan of a value that is no thing, met at run",
            ));
        };
        let thing = m
            .things
            .get(&name)
            .ok_or_else(|| invariant("a thing load didn't build"))?;
        // a lifespan is a fact (L §5.7): its read is recorded, so a scenario that changes it
        // lists the movements before its `from` that read it (E §9 item 3)
        self.note_thing(m, thing, ctx.world, super::state::ThingRead::Lifespan);
        let Some(span) = m.lifespan(thing, (ctx.cut, ctx.world)) else {
            return Err(refuse(Run::Key, format!("{name} was added after the cut")));
        };
        let from = span
            .start()
            .ok_or_else(|| invariant("a lifespan with no start (LOAD-LIFESPAN)"))?;
        let to = match (span.end_question(), span.end()) {
            (Some(question), _) => Value::Hole(crate::hole::Hole::asked(question, &name)),
            (None, None) => Value::Never,
            (None, Some(end)) => Value::Day(
                end.previous()
                    .ok_or_else(|| invariant("a lifespan ending before the first day"))?,
            ),
        };
        Ok(Value::Record(vec![
            ("from".to_owned(), Value::Day(from)),
            ("to".to_owned(), to),
        ]))
    }

    /// `abs(x)` (refcore's `c_abs`). L §5.11.
    fn abs(&mut self, m: &Reality, call: &Call, env: &Env, ctx: Ctx) -> Result<Value, Stop> {
        let [v] = self
            .args(m, call, env, ctx)?
            .try_into()
            .map_err(|_| arity())?;
        if let Value::Hole(_) = v {
            return Ok(v);
        }
        // the read and the built-in's name (L §8.4 `RUN-NONE`'s row; tally 2.3.1 R4, P31)
        named_none(m, call, (0, &v), env)?;
        // off the list: a ranged date is the hole (L §4.4)
        if let Some(hole) = unlisted(&[&v], "abs") {
            return Ok(Value::Hole(hole));
        }
        // a window of one day is that day (F3)
        abs_value(&single(&v))
    }

    /// `pos(k)`: a key's place in its index, from 1 (refcore's `c_pos`). L §4.2.
    fn pos(&mut self, m: &Reality, call: &Call, env: &Env, ctx: Ctx) -> Result<Value, Stop> {
        let arg = call.args.first().ok_or_else(arity)?;
        let v = self.ev(m, arg, env, ctx)?;
        if let Value::Hole(_) = v {
            return Ok(v);
        }
        if let Value::OutKey { index, text } = &v {
            return Err(refuse(Run::Key, format!("{text} is outside {index}")));
        }
        let (index, key) = if let Some(ix) = written_index(m, arg, env) {
            (ix, pos_key(m, &v)?)
        } else if let Value::Key(KeyVal::Key { index, .. }) = &v {
            (index.clone(), pos_key(m, &v)?)
        } else if let Some(found) = literal_key(m, &v) {
            found
        } else {
            return Err(Stop::NotBuilt("pos of a key whose index the run can't see"));
        };
        let ix = m
            .indexes
            .get(&index)
            .ok_or_else(|| invariant("a key of an index load didn't build"))?;
        let at = ix
            .pos(&key)
            .ok_or_else(|| refuse(Run::Key, format!("{} is outside {}", key.text(), ix.id)))?;
        let at = i64::try_from(at)
            .map_err(|_| invariant("an index position"))?
            .checked_add(1)
            .ok_or_else(|| invariant("an index position"))?;
        Ok(Value::int(at))
    }

    /// `missing(r)`: whether the read r is a hole because no row gives it, or its row is a
    /// stated `?`; never itself a hole (refcore's `c_missing`). L §5.11.
    fn missing(&mut self, m: &Reality, call: &Call, env: &Env, ctx: Ctx) -> Result<Value, Stop> {
        let arg = call.args.first().ok_or_else(arity)?;
        let not_read = || Stop::NotBuilt("missing of a value that is not an input's read");
        let (name, written) = read_parts(arg).ok_or_else(not_read)?;
        let input = m.inputs.get(name).ok_or_else(not_read)?;
        let given = self.given_keys(m, written, env, ctx)?;
        let Ok(keys) = self.make_keys(m, name, &input.binds, given, ctx)? else {
            return Ok(Value::Bool(false));
        };
        self.movement_keys(m, &input.binds, &keys, ctx)?;
        let value = self.read_input_at(m, input, &keys, ctx, Asked::Plain)?;
        if value.as_hole().is_none() {
            return Ok(Value::Bool(false));
        }
        let clocks = self.clocks(ctx, &input.id)?;
        let held = match read_input(m, input, &keys, clocks, Asked::Plain)? {
            Found::Hole(_) => true,
            Found::Row(at) => input
                .rows
                .get(at)
                .is_some_and(|row| matches!(row.value, Written::Hole(_))),
            Found::None => false,
        };
        if held {
            self.note_missing();
        }
        Ok(Value::Bool(held))
    }

    /// The keys of a read as written, each a value or a key literal (L §2.5).
    pub(super) fn given_keys(
        &mut self,
        m: &Reality,
        keys: &[Key],
        env: &Env,
        ctx: Ctx,
    ) -> Result<Vec<Given>, Stop> {
        let mut given: Vec<Given> = Vec::with_capacity(keys.len());
        for key in keys {
            let Key::Expr(e) = key else {
                return Err(Stop::NotBuilt("`*` in a read's keys"));
            };
            given.push(self.given_key(m, e, env, ctx)?);
        }
        Ok(given)
    }

    /// The keys of a read of `item` written `keys`, made keys of its binds' domains, or the
    /// hole a key is, carrying the keys' questions (refcore's `key_values`). L §2.5, §8.1.
    ///
    /// # Errors
    ///
    /// `RUN-KEY`, `RUN-NONE` and the refusals of the keys' evaluation.
    pub(crate) fn read_keys(
        &mut self,
        m: &Reality,
        (item, binds): (&str, &[BindInfo]),
        keys: &[Key],
        env: &Env,
        ctx: Ctx,
    ) -> Result<Result<Vec<KeyVal>, crate::hole::Hole>, Stop> {
        let given = self.given_keys(m, keys, env, ctx)?;
        self.make_keys(m, item, binds, given, ctx)
    }
}

/// The refusal of argument `i` of `call`, which is `none`, to `use_word`: the argument as
/// written, each variable by its value (`rate[k2] is none here: arithmetic`). L §8.4
/// `RUN-NONE`'s row, §3.1 (pick P3).
fn none_arg(m: &Reality, call: &Call, i: usize, env: &Env, use_word: &str) -> Stop {
    match call.args.get(i) {
        Some(e) => none_here(m, e, env, use_word),
        None => invariant("a value of an argument the call doesn't hold"),
    }
}

/// Argument `i` of built-in `call`, `v`, where it is `none`: refused by its read as written
/// and the built-in's name (`rate[k2] is none here: accrue`), before that argument's own
/// check runs; nothing for another value (refcore's `known_first`). L §8.4 `RUN-NONE`'s row
/// (tally 2.3.1 R4, N256.8, Q1.13), §8 What an operation decides.
///
/// # Errors
///
/// `RUN-NONE` for `none`.
pub(super) fn named_none(
    m: &Reality,
    call: &Call,
    (i, v): (usize, &Value),
    env: &Env,
) -> Result<(), Stop> {
    if *v == Value::None {
        return Err(none_arg(m, call, i, env, &call.name));
    }
    Ok(())
}

/// A call with the wrong number of arguments: load refuses it, so here it is an invariant.
fn arity() -> Stop {
    invariant("a built-in called with the wrong number of arguments")
}

/// `unit(x)` of a place: its unit as a key of the unit kind that holds it, refused where it
/// has none, a place of unit `any` or one of a quantity unit (refcore's `m_c_unit`, its
/// place's half). L §5.10 Kind and unit, §8.4.
fn place_unit_key(m: &Reality, place: &str) -> Result<Value, Stop> {
    let Some(unit) = m
        .things
        .get(place)
        .and_then(|t| m.place_unit(t))
        .filter(|u| u != "any")
    else {
        return Err(refuse(
            Run::Domain,
            format!("unit({place}) of a place of unit any: it has no one unit"),
        ));
    };
    if m.currencies.contains_key(&unit) || m.unit_kind_keys.contains_key(&unit) {
        return Ok(Value::Key(KeyVal::Thing(unit)));
    }
    Err(refuse(
        Run::Domain,
        format!("unit({place}): its unit {unit} is a quantity unit, a key of no unit kind"),
    ))
}

/// Whether load typed `arg` a quantity, by the sample of its type (refcore's `_uq`, which the
/// checker sets). L §5.10 Kind and unit.
///
/// # Errors
///
/// The stop the sample meets: a class the run can't see stops, never guessed a place.
fn quantity_typed(m: &Reality, arg: &Expr, env: &Env, ctx: Ctx) -> Result<bool, Stop> {
    Ok(matches!(
        sample(m, arg, env, ctx)?,
        Some(Value::Money(_) | Value::Number(_))
    ))
}

/// `round`'s step as its operand meets it: a figure written bare, with no unit and not as a
/// fraction, takes the operand's unit (check.py's `_stepflex`). L §7.1, §7.2.
fn bare_step(written: Option<&Expr>, u: Value) -> Value {
    if let (Some(Expr::Lit(Lit::Num(n))), Value::Number(step)) = (written, &u)
        && n.unit.is_none()
        && !n.fraction
    {
        return Value::Number(Number {
            q: step.q.clone(),
            class: Class::Flex,
            bound: None,
        });
    }
    u
}

/// `abs(x)` of a value that is no window (refcore's `c_abs`, its lambda). L §5.11.
///
/// # Errors
///
/// A number error; `NotBuilt` for a value that is no number.
fn abs_value(v: &Value) -> Result<Value, Stop> {
    if let Value::Money(money) = v {
        if money.is_negative() {
            return Ok(Value::Money(money.checked_neg().map_err(num_stop)?));
        }
        return Ok(v.clone());
    }
    let Value::Number(n) = v else {
        return Err(Stop::NotBuilt(
            "abs of a value that is no number, met at run",
        ));
    };
    if n.q.is_negative() {
        return Ok(Value::Number(Number {
            q: n.q.checked_neg().map_err(num_stop)?,
            class: n.class.clone(),
            bound: None,
        }));
    }
    Ok(v.clone())
}

/// `pow(x, n)` of two values that are no windows: x to the integer power n, exact, its unit
/// to the n-th power, a `num` (refcore's `pow_of`). L §3.3, §7.1, §7.3.
///
/// # Errors
///
/// The refusals of the power; `NotBuilt` for a value that is no number or a power that isn't
/// an integer (the transcendental kernel).
fn pow_value(m: &Reality, x: &Value, k: &Value) -> Result<Value, Stop> {
    let not_number = || Stop::NotBuilt("pow of a value that is no number, met at run");
    let (base, unit) = if let Value::Money(money) = x {
        (
            money_num(m, money).map_err(num_stop)?,
            currency_unit(m, money.currency()).map_err(num_stop)?,
        )
    } else if let Value::Number(n) = x {
        (n.q.clone(), n.unit())
    } else {
        return Err(not_number());
    };
    let Value::Number(power) = k else {
        return Err(not_number());
    };
    if !power.q.is_integer() {
        return Err(Stop::NotBuilt(
            "a power that isn't an integer (the transcendental kernel)",
        ));
    }
    let q = int_power(m, (x, &base), &power.q)?;
    let unit = if unit.is_one() {
        unit
    } else {
        unit.power(&power.q)
            .map_err(|e| e.refusal(num_stop, None))?
    };
    Ok(Value::Number(Number::plain(q, unit)))
}

/// `base^k` for a whole `k`, as refcore's `c_pow` screens and computes it: past the digits its
/// parts' bits promise, `RUN-DIGITS` before the power; 0 to a power below 0 `RUN-DIV`; 1, 0
/// and -1 to a power past 64 bits by their closed forms. L §3.3, §7.1.
fn int_power(m: &Reality, (x, base): (&Value, &Num), k: &Num) -> Result<Num, Stop> {
    let k_text = k.integer_text().ok_or_else(|| invariant("a whole power"))?;
    let bits = base.bits();
    if bits > 1 && passes_cap(bits, k)? {
        let x_text = x.text(m).map_err(num_stop)?;
        return Err(refuse(
            Run::Digits,
            format!("pow({x_text}, {k_text}) passes 4 096 digits; round where the law rounds"),
        ));
    }
    if base.is_zero() && k.is_negative() {
        return Err(refuse(
            Run::Div,
            format!("division by zero: pow(0, {k_text})"),
        ));
    }
    match k.to_i64() {
        Some(whole) => base.checked_pow(whole).map_err(num_stop),
        None => power_past_64_bits(base, k),
    }
}

/// Whether `(bits - 1) × |k| × log₁₀ 2` passes 4 096 + 10 digits, log₁₀ 2 as refcore's
/// 0.30102999 (refcore's `c_pow`, its screen); a screen past the cap itself passes. L §7.1.
fn passes_cap(bits: u64, k: &Num) -> Result<bool, Stop> {
    let below = bits
        .checked_sub(1)
        .and_then(|b| i64::try_from(b).ok())
        .ok_or_else(|| invariant("a part's bits"))?;
    let size = if k.is_negative() {
        k.checked_neg().map_err(num_stop)?
    } else {
        k.clone()
    };
    let log2 = Num::ratio(30_102_999, 100_000_000).map_err(num_stop)?;
    let digits = Num::int(below)
        .checked_mul(&size)
        .and_then(|d| d.checked_mul(&log2));
    match digits {
        Ok(d) => Ok(d.compare(&Num::int(4_106)).map_err(num_stop)? == core::cmp::Ordering::Greater),
        Err(NumError::Digits) => Ok(true),
        Err(other) => Err(num_stop(other)),
    }
}

/// The keys a read of an input has when none are written.
const NO_KEYS: &[Key] = &[];

/// A read of an item as written, `x` or `x[k, …]`: its id and its keys.
pub(super) fn read_parts(e: &Expr) -> Option<(&str, &[Key])> {
    if let Expr::Name(name) = e {
        return Some((name.as_str(), NO_KEYS));
    }
    if let Expr::Post(base, posts) = e
        && let (Expr::Name(name), [Postfix::Keys(keys)]) = (base.as_ref(), posts.as_slice())
    {
        return Some((name.as_str(), keys.as_slice()));
    }
    None
}

/// The index of `pos`'s argument as written: a variable bound over an index, an input or def
/// typed `key ix`, or a key moved by steps from one, `k ± n`, which keeps its index's type
/// (refcore's `n.args[0]._t.ix`; check.py types `k + n` as k's key). L §4.2, §5.11
/// Recurrences.
fn written_index(m: &Reality, arg: &Expr, env: &Env) -> Option<String> {
    let mut at = arg;
    while let Expr::Paren(x) | Expr::Sum(x, _) = at {
        at = x;
    }
    key_index(m, at, env)
}

/// A bare key literal's index and key, `pos(b)`: the one list index holding its text, as
/// load resolves it (refcore's `c_pos`; two holding it is `LOAD-KEY` at load); none for a
/// text no list index or more than one holds. L §2.5, §4.2.
fn literal_key(m: &Reality, v: &Value) -> Option<(String, KeyVal)> {
    let (Value::Word(text) | Value::Key(KeyVal::Thing(text))) = v else {
        return None;
    };
    let mut found = None;
    for (id, ix) in m.indexes.entries() {
        let key = KeyVal::Key {
            index: id.clone(),
            name: text.clone(),
        };
        if ix.pos(&key).is_some() {
            if found.is_some() {
                return None;
            }
            found = Some((id.clone(), key));
        }
    }
    found
}

/// A value `pos` reads as a key of its index (refcore's `c_pos`). L §4.2.
fn pos_key(m: &Reality, v: &Value) -> Result<KeyVal, Stop> {
    if let Value::Number(_) = v {
        return Ok(KeyVal::Int(int_of(m, v)?));
    }
    if let Value::Day(d) = v {
        return Ok(KeyVal::Day(*d));
    }
    if let Value::Period(p) = v {
        return Ok(KeyVal::Period(*p));
    }
    if let Value::Key(k) = v {
        return Ok(k.clone());
    }
    Err(not_typed())
}

/// `minor(CUR)`: the currency's minor unit as money (refcore's `c_minor`). L §7.2.
pub(super) fn minor_of(m: &Reality, call: &Call) -> Result<Value, Stop> {
    let Some(Expr::Name(cur) | Expr::Lit(Lit::Cur(cur) | Lit::Name(cur))) = call.args.first()
    else {
        return Err(arity());
    };
    let id = super::arith::currency_of(m, cur)?;
    Ok(Value::Money(crate::num::Money::from_minor(1, id)))
}

/// `round(x, u, mode)` of values that are neither holes nor `none` (refcore's `c_round`;
/// check.py's `c_round` for the result's type). L §7.2.
///
/// # Errors
///
/// `LOAD-UNIT` for a mode that isn't a rounding code or a step of another unit; `RUN-DOMAIN`
/// for a step that isn't positive.
pub(super) fn round_values(m: &Reality, x: &Value, u: &Value, mode: &Value) -> Result<Value, Stop> {
    let mode = rounding_mode(m, "round", mode)?;
    let xs = Scalar::of(m, x)?;
    let us = positive_step(m, u)?;
    let (step_q, step_unit) = match &us.class {
        Some(Class::Flex) if xs.percent() => (
            us.q.checked_mul(&Num::ratio(1, 100).map_err(num_stop)?)
                .map_err(num_stop)?,
            xs.unit.clone(),
        ),
        Some(Class::Flex) => (us.q.clone(), xs.unit.clone()),
        Some(Class::Int | Class::Num(..) | Class::Rate(_)) | None => {
            (us.q.clone(), us.unit.clone())
        }
    };
    let factor = if step_unit == xs.unit {
        Num::int(1)
    } else if let Some(f) = step_unit.conv(&xs.unit).map_err(num_stop)? {
        f
    } else {
        return Err(refuse_load(
            Load::Unit,
            format!(
                "round: the step {} and {} have different units",
                u.text(m).map_err(num_stop)?,
                x.text(m).map_err(num_stop)?
            ),
        ));
    };
    let step = step_q.checked_mul(&factor).map_err(num_stop)?;
    let q = xs.q.round(&step, mode).map_err(num_stop)?;
    round_result(m, &xs, &us, u, q)
}

/// `round`'s step `u` as a number: one that isn't positive is `RUN-DOMAIN round with a step
/// <u> that is not positive` (L §7.2, §8.4; refcore's `c_round`).
fn positive_step(m: &Reality, u: &Value) -> Result<Scalar, Stop> {
    let us = Scalar::of(m, u)?;
    if us.q.compare(&Num::zero()).map_err(num_stop)? != core::cmp::Ordering::Greater {
        return Err(refuse(
            Run::Domain,
            format!(
                "round with a step {} that is not positive",
                u.text(m).map_err(num_stop)?
            ),
        ));
    }
    Ok(us)
}

/// A rounding mode of function `what` (`round`, `prorata`): a code word of the rounding
/// family, or an axis at its option where every option is one (L §7.2, §5.13, §5.5).
pub(super) fn rounding_mode(m: &Reality, what: &str, v: &Value) -> Result<Mode, Stop> {
    let word = if let Value::Word(word) | Value::Code(Code::Word(word)) = v {
        word
    } else if let Value::Key(KeyVal::Key { index, name }) = v
        && m.axes.contains(index)
    {
        name
    } else {
        return Err(wrong_type(m, &format!("{what}: the mode is"), v));
    };
    Mode::from_word(word)
        .ok_or_else(|| refuse_load(Load::Unit, format!("{what}: the mode is {word}")))
}

/// A number or money as `round` reads it: its value, unit and class (none for money).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Scalar {
    /// The value in its unit.
    q: Num,
    /// Its unit.
    unit: Unit,
    /// Its class; none for money.
    class: Option<Class>,
}

impl Scalar {
    /// The scalar of a number or money.
    fn of(m: &Reality, v: &Value) -> Result<Scalar, Stop> {
        if let Value::Money(money) = v {
            return Ok(Scalar {
                q: money_num(m, money).map_err(num_stop)?,
                unit: currency_unit(m, money.currency()).map_err(num_stop)?,
                class: None,
            });
        }
        let Value::Number(n) = v else {
            return Err(not_typed());
        };
        Ok(Scalar {
            q: n.q.clone(),
            unit: n.unit(),
            class: Some(n.class.clone()),
        })
    }

    /// Whether it is a `num %`.
    fn percent(&self) -> bool {
        matches!(self.class, Some(Class::Num(_, Shown::Percent)))
    }

    /// Whether it is an int or a bare figure.
    fn int_like(&self) -> bool {
        matches!(self.class, Some(Class::Int | Class::Flex))
    }
}

/// The class of `round`'s result (check.py's `c_round`). L §7.2 Its type.
fn round_result(
    m: &Reality,
    x: &Scalar,
    u: &Scalar,
    written: &Value,
    q: Num,
) -> Result<Value, Stop> {
    let currency = if let [(cur, 1)] = x.unit.terms()
        && m.currencies.contains_key(cur)
    {
        Some(cur.clone())
    } else {
        None
    };
    let step_flex = u.class == Some(Class::Flex);
    if let Some(cur) = &currency
        && (u.class.is_none() || (step_flex && whole_minor(m, &u.q, cur)?))
    {
        let id = super::arith::currency_of(m, cur)?;
        return match num_money(m, &q, id) {
            Ok(money) => Ok(Value::Money(money)),
            Err(_) => Err(refuse_load(
                Load::Unit,
                format!(
                    "round to money: the step {} is not a whole number of minor units",
                    written.text(m).map_err(num_stop)?
                ),
            )),
        };
    }
    if step_flex
        && u.q == Num::int(1)
        && x.unit.is_one()
        && !x.percent()
        && matches!(x.class, Some(Class::Num(..) | Class::Int | Class::Flex))
    {
        return Ok(Value::Number(Number {
            q,
            class: Class::Int,
            bound: None,
        }));
    }
    let unit = if x.int_like() {
        Unit::one()
    } else {
        x.unit.clone()
    };
    Ok(Value::Number(Number::plain(q, unit)))
}

/// Whether step `step` is a whole number of currency `cur`'s minor units (L §7.2 Its type).
fn whole_minor(m: &Reality, step: &Num, cur: &str) -> Result<bool, Stop> {
    let minor = m
        .currencies
        .get(cur)
        .ok_or_else(|| invariant("a currency load didn't declare"))?;
    Ok(step.checked_div(minor).map_err(num_stop)?.is_integer())
}

/// `min`'s and `max`'s bare figures in the class of an argument with a unit or money, else
/// of any other number (refcore's `coerce_flex`, check.py's `flex_to`). L §3.2.
fn coerce_flex(m: &Reality, vals: Vec<Value>) -> Result<Vec<Value>, Stop> {
    let model = vals
        .iter()
        .find_map(unit_model)
        .or_else(|| vals.iter().find_map(number_model));
    let Some(model) = model else {
        return Ok(vals);
    };
    let mut out = Vec::with_capacity(vals.len());
    for v in vals {
        let Value::Number(Number {
            q,
            class: Class::Flex,
            ..
        }) = v
        else {
            out.push(v);
            continue;
        };
        out.push(match &model {
            Model::Money(cur) => Value::Money(num_money(m, &q, *cur).map_err(num_stop)?),
            Model::Class(class) => Value::Number(Number {
                q,
                class: class.clone(),
                bound: None,
            }),
        });
    }
    Ok(out)
}

/// The class of an argument with money or a unit, which a bare figure beside it takes.
fn unit_model(v: &Value) -> Option<Model> {
    if let Value::Money(money) = v {
        return Some(Model::Money(money.currency()));
    }
    if let Value::Number(n) = v
        && (matches!(n.class, Class::Rate(_))
            || (!matches!(n.class, Class::Flex | Class::Int) && !n.unit().is_one()))
    {
        return Some(Model::Class(n.class.clone()));
    }
    None
}

/// The class of a number that isn't a bare figure.
fn number_model(v: &Value) -> Option<Model> {
    if let Value::Number(n) = v
        && n.class != Class::Flex
    {
        return Some(Model::Class(n.class.clone()));
    }
    None
}

/// The class a bare figure takes beside other arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Model {
    /// Money of a currency.
    Money(crate::num::Currency),
    /// A number's class.
    Class(Class),
}

/// `base^e` for a whole `e` past 64 bits, as refcore's Python integers: 1, 0 and -1 keep their
/// size; any other base has a part of 2 or more, which such a power takes past the 4 096-digit
/// cap, `RUN-DIGITS`. L §3.3, §7.1.
pub(super) fn power_past_64_bits(base: &Num, e: &Num) -> Result<Num, Stop> {
    let one = Num::int(1);
    if *base == one {
        return Ok(one);
    }
    if base.is_zero() {
        if e.is_negative() {
            return Err(refuse(Run::Div, "division by zero".to_owned()));
        }
        return Ok(Num::zero());
    }
    if *base == Num::int(-1) {
        let even = e.checked_div(&Num::int(2)).map_err(num_stop)?.is_integer();
        return Ok(if even { one } else { Num::int(-1) });
    }
    Err(num_stop(NumError::Digits))
}

#[cfg(test)]
mod tests {
    use crate::api::{Asks, Files, Given, Request, run};

    /// `none` met by a condition, a membership test and the built-ins whose checks read one
    /// argument (tally 2.3.1 R4).
    const NONE_WORDS: &str = r#"model none_words
  tally 2
  on 2026-06-30
  start 2026-01-01
  end 2026-12-31

source s "invented"
unit PLN: currency minor 0.01
index ks = [a, b]
input ok[k in ks]: bool
input st[k in ks]: key ks
input r[k in ks]: rate
input p: money PLN
input d0: date
input d1: date
input dn: date
input kn: int
input mn: month
input md: rounding
input cal: calendar
input xn: num
input x1: num
input tn[k in ks]: num
input xh: num
input mz: month
input kk: key ks

ask c_if: if ok[b] then d0 else d1
ask c_and: ok[a] and ok[b]
ask c_or: ok[b] or ok[a]
ask c_not: not ok[b]
ask c_in: count(k in ks where st[k] in [a])
ask c_acc: accrue(p, r[k], d0, d1, act365, effective) for k in ks
ask c_per: periodic(r[b], year, effective)
ask c_dcf: dcf(d0, dn, act365)
ask c_rnd: round(p, p, md)
ask c_bus: add_business(d0, kn, cal)
ask c_lst: last_business(mn, kn, cal)
ask c_min: min(xn, x1)
ask c_max: max(x1, xn)
ask c_abs: abs(xn)
ask c_age: age_months(d0, dn)
ask c_sum: sum(tn[k] for k in ks)
ask c_agm: max(tn[k] for k in ks)
ask c_lt: xn < x1
ask c_mh: min(xn, xh)
ask c_st: start_of(mz)
ask c_am: add_months(d0, kn)
ask c_pw: pow(xn, x1)
ask c_wd: weekday(dn)
ask c_ib: is_business(dn, cal)
ask c_win: window(d0, dn)
ask c_key: tn[kk]

version v
  cite s
  governs always
  known 2026-01-01
  ok[a] = true "s"
  ok[b] = none "s"
  st[a] = a "s"
  st[b] = none "s"
  r[a] = 5 %/year "s"
  r[b] = none "s"
  p = 100.00 PLN "s"
  d0 = 2026-01-01 "s"
  d1 = 2027-01-01 "s"
  dn = none "s"
  kn = none "s"
  mn = 2026-03 "s"
  md = none "s"
  cal = calendar(weekends [sat, sun], added []) "s"
  xn = none "s"
  x1 = 1 "s"
  tn[a] = 1 "s"
  tn[b] = none "s"
  xh = ?"xh" "s"
  mz = none "s"
  kk = none "s"
"#;

    #[test]
    fn none_is_refused_by_its_read_and_its_use() {
        // L §8.4 `RUN-NONE`'s row (tally 2.3.1 R4, Q2.37, N256.8, Q1.13, P31): `if`, `and`,
        // `or` and `not` are a condition, a membership test is one, `<` an ordering, a
        // built-in and an aggregate's term name the built-in, and each names the read that
        // gave none
        let given = vec![Given {
            path: "none.tally".to_owned(),
            bytes: Some(NONE_WORDS.as_bytes().to_vec()),
        }];
        let lines: Vec<String> = run(Files::new(given), &Request::new(Asks::Every))
            .expect("an answer")
            .lines()
            .iter()
            .filter(|l| !l.starts_with(' '))
            .cloned()
            .collect();
        assert_eq!(
            lines,
            [
                "c_abs: refused: RUN-NONE xn is none here: abs",
                "c_acc (k = a): 5 PLN",
                "c_acc (k = b): refused: RUN-NONE r[b] is none here: accrue",
                "c_age: refused: RUN-NONE dn is none here: age_months",
                "c_agm: refused: RUN-NONE tn[b] is none here: max",
                "c_am: refused: RUN-NONE kn is none here: add_months",
                "c_and: refused: RUN-NONE ok[b] is none here: a condition",
                "c_bus: refused: RUN-NONE kn is none here: add_business",
                "c_dcf: refused: RUN-NONE dn is none here: dcf",
                "c_ib: refused: RUN-NONE dn is none here: is_business",
                "c_if: refused: RUN-NONE ok[b] is none here: a condition",
                "c_in: refused: RUN-NONE st[b] is none here: a membership test",
                "c_key: refused: RUN-NONE kk is none here: a key",
                "c_lst: refused: RUN-NONE kn is none here: last_business",
                "c_lt: refused: RUN-NONE xn is none here: ordering",
                "c_max: refused: RUN-NONE xn is none here: max",
                "c_mh: refused: RUN-NONE xn is none here: min",
                "c_min: refused: RUN-NONE xn is none here: min",
                "c_not: refused: RUN-NONE ok[b] is none here: a condition",
                "c_or: refused: RUN-NONE ok[b] is none here: a condition",
                "c_per: refused: RUN-NONE r[b] is none here: periodic",
                "c_pw: refused: RUN-NONE xn is none here: pow",
                "c_rnd: refused: RUN-NONE md is none here: round",
                "c_st: refused: RUN-NONE mz is none here: start_of",
                "c_sum: refused: RUN-NONE tn[b] is none here: sum",
                "c_wd: refused: RUN-NONE dn is none here: weekday",
                "c_win: refused: RUN-NONE dn is none here: window",
            ],
            "refcore's bytes, and L §8.4's for the rows refcore lags on (P42)"
        );
    }
}
