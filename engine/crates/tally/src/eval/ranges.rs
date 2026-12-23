//! A binding's stepped ranges of numbers, money or days, counted against the key limit before a value is built, and the keys read at their positions.
//! Spec: L §5.6 and §5.11 (a stepped range's values: days stepped, integers, or quantities
//! `a + i·s ≤ b` in the first end's unit), §2.3 `bind` (`a .. b [step s]`), §2.5 (at a
//! position keyed by a stepped range a key is one of its values, `LOAD-KEY` for a literal
//! where the range's ends and step are literals, `RUN-KEY` at run), §4.2 (a day moved by its
//! step), §8.1 (an end that is a hole makes the range, and a read at it, that hole), §7.6 item
//! 2 (past 1 000 000 keys a range is `RUN-LIMIT`, `LOAD-LIMIT` for a range of literals).
//! Twin: engine/tools/refcore/evaluate.py (`range_values` with its `too_many` and
//! `date_arith`, `range_member`, `key_values` at a range's position, `check_range_lits`),
//! loader.py (`range_literal`) and check3.py (`m_check_literal_ranges`).
//! Invariants: which values a range has, and a key at its position, go by the stated numbers of
//! its ends and step; a value read as a number has the error bound of its start and of as many
//! steps as it is from it (L §7.3); a range is counted before any value is built; a range of literals past the
//! limit is refused at load with the bytes an ask that steps through it prints; a key at a
//! range's position is one of its values, the same key whether a row writes it or a read
//! computes it.

use super::aggregate::a_terms_refusal;
use super::arith::{Kind, Op, Operand, arith, currency_of, finish, int_of, operand};
use super::bindings::Values;
use super::expr::literal;
use super::keys::{Given, KeyFor};
use super::state::{
    Ctx, Engine, Env, Figures, invariant, num_stop, refuse, refuse_load, unit_stop,
};
use super::windows::{as_window, imprecise, one_day};
use crate::base::{Code, Load, Run};
use crate::hole::{Hole, spread};
use crate::load::literal_end;
use crate::model::{
    BindInfo, Class, KeyVal, Number, RangeValue, Reality, Shown, Unit, Value, currency,
    currency_id, num_money,
};
use crate::num::{Approx, Num, NumError};
use crate::syntax::{Domain as Written, Expr, Lit, Stop};
use crate::time::Day;
use core::cmp::Ordering;

/// The most keys a stepped range binds: past it, `RUN-LIMIT` (L §7.6 item 2).
const RANGE_LIMIT: i64 = 1_000_000;

/// A range's ends and step, evaluated: `a`, `b` and `s` of `a .. b [step s]` (L §2.3 `bind`).
type Ends = (Value, Value, Option<Value>);

impl Engine {
    /// A range whose ends and step are literals, counted at load and never built: past
    /// 1 000 000 keys it is `LOAD-LIMIT` with the bytes an ask that steps through it prints
    /// (refcore's `m_check_literal_ranges`, its `range_values` with `lit`). L §7.6 item 2.
    ///
    /// # Errors
    ///
    /// `LOAD-LIMIT <a> .. <b>[ step <s>] holds more than 1 000 000 keys`; any other stop the
    /// count meets, as at run.
    pub(crate) fn literal_range(
        &mut self,
        m: &Reality,
        parts: &(Expr, Expr, Option<Expr>),
    ) -> Result<(), Stop> {
        let ctx = Ctx::new(None, m.on);
        let Ok(ends) = self.range_ends(m, parts, &Env::empty(), ctx)? else {
            return Ok(());
        };
        if past_limit(m, &ends)? {
            return Err(refuse_load(Load::Limit, too_many_keys(m, &ends)?));
        }
        Ok(())
    }

    /// What load says of a key written at a stepped range's position once it is done, the
    /// range's ends and step literals: `<k> is not a value of <a> .. <b>[ step <s>]` where the
    /// range doesn't hold it, by arithmetic; none where it does, or where load can't tell, an
    /// end refused (refcore's `check_range_lits`, `range_member`, its
    /// `continue`). L §2.5, §5.6.
    ///
    /// # Errors
    ///
    /// `NotBuilt` for a range of days with no step; the key's literal's refusal; an
    /// invariant.
    pub(crate) fn range_key_missing(
        &mut self,
        m: &Reality,
        parts: &(Expr, Expr, Option<Expr>),
        key: &Lit,
    ) -> Result<Option<String>, Stop> {
        let ctx = Ctx::new(None, m.on);
        let ends = match self.range_ends(m, parts, &Env::empty(), ctx) {
            Ok(Ok(ends)) => ends,
            Ok(Err(_)) | Err(Stop::Refused(_)) => return Ok(None),
            Err(stop) => return Err(stop),
        };
        let value = written_value(m, key)?;
        match range_holds(m, &ends, &value) {
            Ok(true) | Err(Stop::Refused(_)) => Ok(None),
            Ok(false) => Ok(Some(format!(
                "{} is not a value of {}",
                value.text(m).map_err(num_stop)?,
                range_text(m, &ends)?
            ))),
            Err(stop) => Err(stop),
        }
    }

    /// The values of a range `a .. b [step s]`: days stepped, integers, or quantities `a + i·s
    /// ≤ b` in the first end's unit, counted before one is built, so past 1 000 000 keys it is
    /// `RUN-LIMIT` (refcore's `range_values`). L §5.6 (a stepped range), §7.6 item 2.
    pub(super) fn range_values(
        &mut self,
        m: &Reality,
        parts: &(Expr, Expr, Option<Expr>),
        env: &Env,
        ctx: Ctx,
    ) -> Result<Values, Stop> {
        let ends = match self.range_ends(m, parts, env, ctx)? {
            Ok(ends) => ends,
            Err(h) => return Ok(Values::Unknown(h)),
        };
        if past_limit(m, &ends)? {
            return Err(refuse(Run::Limit, too_many_keys(m, &ends)?));
        }
        let (first, last, by) = ends;
        if let Value::Day(start) = first {
            let Some(by) = by else {
                return Err(Stop::NotBuilt("a range of days with no step"));
            };
            return day_range(m, start, (&last, &by)).map(Values::Known);
        }
        Stepped::of(m, (&first, &last, by.as_ref()))?
            .values(m)
            .map(Values::Known)
    }

    /// A range's ends and step evaluated, or the hole one of them is (L §8.1). L §5.6.
    fn range_ends(
        &mut self,
        m: &Reality,
        (from, to, step): &(Expr, Expr, Option<Expr>),
        env: &Env,
        ctx: Ctx,
    ) -> Result<Result<Ends, Hole>, Stop> {
        let first = self.ev(m, from, env, ctx)?;
        let last = self.ev(m, to, env, ctx)?;
        let by = match step {
            None => None,
            Some(e) => Some(self.ev(m, e, env, ctx)?),
        };
        let holes = [
            first.as_hole(),
            last.as_hole(),
            by.as_ref().and_then(Value::as_hole),
        ];
        if let Some(h) = spread(&holes) {
            return Ok(Err(h));
        }
        for end in [&first, &last] {
            // a range end is one value: a window is the hole of its imprecision (L §4.4),
            // `never` no day (L §3.1; refcore's `date_of(z, 'a range end')`)
            if let Some(w) = as_window(end) {
                return Ok(Err(imprecise(w, "a range end")));
            }
            if *end == Value::Never {
                return Err(refuse(Run::None, "never in a range end".to_owned()));
            }
        }
        // and so is its step (tally 2.1.7 R3: a value needed whole)
        if let Some(w) = by.as_ref().and_then(as_window) {
            return Ok(Err(imprecise(w, "a range step")));
        }
        Ok(Ok((first, last, by)))
    }

    /// A key given at the position of `bind`, a stepped range: the value, written or computed,
    /// checked to be one of the range's values, its ends and step read in `ctx` with the read's
    /// earlier keys bound (`earlier`); a window is `HOLE-IMPRECISE`, an end that is a hole
    /// makes the read that hole (refcore's `key_values` and `range_member`). A pin's key is its
    /// value, whatever the range holds here (refcore's `pin_key`). L §2.5, §5.6, §8.1, §4.4,
    /// §5.11 A pin's keys.
    ///
    /// # Errors
    ///
    /// `RUN-NONE` for `none`; a read's as [`Engine::not_in_range`].
    pub(super) fn range_key(
        &mut self,
        m: &Reality,
        bind: &BindInfo,
        (given, whose): (Given, KeyFor),
        (earlier, ctx): (&Env, Ctx),
    ) -> Result<Result<KeyVal, Hole>, Stop> {
        let (value, written) = match given {
            Given::Value(v) => (v, false),
            Given::Literal(lit) => (written_value(m, &lit)?, key_literal(&lit)),
        };
        if value == Value::None {
            return Err(refuse(Run::None, "a key is none here: a key".to_owned()));
        }
        if let Some(w) = as_window(&value) {
            return Ok(Err(imprecise(w, "a key")));
        }
        match (
            self.not_in_range(m, bind, (&value, written), (earlier, ctx)),
            whose,
        ) {
            (Ok(None), KeyFor::Read) | (Ok(_), KeyFor::Pin) => {}
            (Ok(Some(hole)), KeyFor::Read) => return Ok(Err(hole)),
            (Err(Stop::Refused(refused)), KeyFor::Pin) if a_terms_refusal(&refused) => {}
            (Err(stop), KeyFor::Read | KeyFor::Pin) => return Err(stop),
        }
        value_key(m, &value)?
            .map(Ok)
            .ok_or_else(|| invariant("a range's value that is no key"))
    }

    /// The hole that leaves open whether the stepped range of `bind` holds key `value`, an end
    /// or its step; none where it holds it. L §2.5, §5.6, §8.1.
    ///
    /// # Errors
    ///
    /// `<k> is not a value of <a> .. <b>[ step <s>]`, `LOAD-KEY` for a key literal, `written`,
    /// where the range's ends and step are literals, else `RUN-KEY`; a range is never counted
    /// here (tally 2.1.7 B1).
    fn not_in_range(
        &mut self,
        m: &Reality,
        bind: &BindInfo,
        (value, written): (&Value, bool),
        (earlier, ctx): (&Env, Ctx),
    ) -> Result<Option<Hole>, Stop> {
        let Written::Range(parts) = &bind.node.domain else {
            return Err(invariant("a bind over a stepped range written otherwise"));
        };
        let ends = match self.range_ends(m, parts, earlier, ctx)? {
            Ok(ends) => ends,
            Err(hole) => return Ok(Some(hole)),
        };
        if !range_holds(m, &ends, value)? {
            let text = format!(
                "{} is not a value of {}",
                value.text(m).map_err(num_stop)?,
                range_text(m, &ends)?
            );
            let seen = written
                && literal_end(&parts.0)
                && literal_end(&parts.1)
                && parts.2.as_ref().is_none_or(literal_end);
            return Err(if seen {
                refuse_load(Load::Key, text)
            } else {
                refuse(Run::Key, text)
            });
        }
        Ok(None)
    }
}

/// A stepped range of numbers or money in its first end's unit: its values are `lo + i·step`
/// up to `stop` for a whole i ≥ 0 (refcore's `range_values`, its quantities). L §5.6, §2.5.
struct Stepped {
    /// The first end, with its error bound.
    lo: Approx,
    /// The last end, in the first end's unit.
    stop: Num,
    /// The step, in the first end's unit, with its error bound: 1 where none is written.
    step: Approx,
    /// The values' unit, the first end's (a currency's for money).
    unit: Unit,
    /// The values' class: an int's where the ends and the step are integers of no unit,
    /// else the first end's, a plain number's for an int or a bare figure.
    kind: Kind,
}

impl Stepped {
    /// The range `a .. b [step s]` of numbers, in refcore's order of checks: with no step,
    /// its ends' integers stepped by 1; with one, a step that isn't positive is `RUN-DOMAIN`,
    /// then the last end and the step are brought into the first end's unit (refcore's
    /// `range_values`). L §5.6, §5.11.
    ///
    /// # Errors
    ///
    /// `int_of`'s for an end with no step that isn't an integer; `RUN-DOMAIN`; `LOAD-UNIT`
    /// for units that can't be brought together; "not built" for a stepped range of other
    /// values.
    fn of(m: &Reality, (first, last, by): (&Value, &Value, Option<&Value>)) -> Result<Self, Stop> {
        let Some(by) = by else {
            return Ok(Stepped {
                lo: range_int(m, first)?,
                stop: range_int(m, last)?.q,
                step: Approx::exact(Num::int(1)),
                unit: Unit::one(),
                kind: Kind::Plain(Class::Int),
            });
        };
        let (Some(a), Some(b), Some(s)) = (operand(m, first)?, operand(m, last)?, operand(m, by)?)
        else {
            return Err(Stop::NotBuilt("a stepped range of values not numbers"));
        };
        if s.value.q.is_negative() || s.value.q.is_zero() {
            let step = by.text(m).map_err(num_stop)?;
            return Err(refuse(
                Run::Domain,
                format!("a stepped range whose step {step} is not positive"),
            ));
        }
        let unit = a.unit(m)?;
        let (stop, step) = (in_unit(m, &b, &unit)?.q, in_unit(m, &s, &unit)?);
        let kind = if [first, last, by].iter().all(|v| is_int(v)) {
            Kind::Plain(Class::Int)
        } else {
            values_kind(a.kind)
        };
        Ok(Stepped {
            lo: a.value,
            stop,
            step,
            unit,
            kind,
        })
    }

    /// Whether it holds more than `limit` values, counted and never stepped, as
    /// `⌊(b − a) ÷ s⌋ + 1 > limit` (refcore's `range_values`, before `too_many`). L §7.6 item 2.
    fn past(&self, limit: u64) -> Result<bool, Stop> {
        self.lo
            .q
            .range_past(&self.stop, &self.step.q, limit)
            .map_err(num_stop)
    }

    /// Its value `a + i·s`, `q` its stated number: a sum and a product, so with the error
    /// bound of the start and `i` times the step's; exact where both are. L §5.6, §7.3.
    fn value(&self, i: usize, q: Num) -> Result<Approx, Stop> {
        if !self.lo.is_approx() && !self.step.is_approx() {
            return Ok(Approx::exact(q));
        }
        if i == 0 {
            return Ok(self.lo.clone());
        }
        let steps = i64::try_from(i).map_err(|_| invariant("a range's position"))?;
        self.step
            .scaled(&Num::int(steps))
            .and_then(|along| self.lo.checked_add(&along))
            .map_err(num_stop)
    }

    /// Its values, a range counted within the key limit, in order (refcore's
    /// `range_values`). L §5.6.
    fn values(&self, m: &Reality) -> Result<Vec<(Value, Option<Hole>)>, Stop> {
        let limit = u64::try_from(RANGE_LIMIT).map_err(|_| invariant("the key limit"))?;
        if self.kind == Kind::Plain(Class::Int) {
            let Some(keys) = self
                .lo
                .q
                .range_keys(&self.stop, &self.step.q, limit)
                .map_err(num_stop)?
            else {
                return Err(invariant("a range counted within the key limit"));
            };
            let mut out = Vec::with_capacity(keys.len());
            for (i, key) in keys.into_iter().enumerate() {
                let value = Number::of(self.value(i, key)?, Class::Int);
                out.push((Value::Number(value), None));
            }
            return Ok(out);
        }
        let mut out = Vec::new();
        let mut value = self.lo.q.clone();
        while value.compare(&self.stop).map_err(num_stop)? != Ordering::Greater {
            let next = value.checked_add(&self.step.q).map_err(num_stop)?;
            let member = match &self.kind {
                // a value between two minor units: refcore has no form for it yet
                Kind::Money(cur) => match num_money(m, &value, *cur) {
                    Ok(money) => {
                        let member = self.value(out.len(), value)?;
                        if member.is_approx() {
                            finish(m, member, Kind::Money(*cur))?
                        } else {
                            Value::Money(money)
                        }
                    }
                    Err(NumError::Domain) => {
                        return Err(Stop::NotBuilt(
                            "a money range stepped finer than its minor unit",
                        ));
                    }
                    Err(other) => return Err(num_stop(other)),
                },
                Kind::Plain(_) => finish(m, self.value(out.len(), value)?, self.kind.clone())?,
            };
            out.push((member, None));
            value = next;
        }
        Ok(out)
    }

    /// Whether `key` is one of its values: a number or money of its unit that is `lo +
    /// i·step` up to `stop` for a whole i ≥ 0, a value of another kind never (refcore's
    /// `range_member`; an int is a value of a range of numbers, L §2.5).
    fn holds(&self, m: &Reality, key: &Value) -> Result<bool, Stop> {
        let Some(k) = operand(m, key)? else {
            return Ok(false);
        };
        if k.unit(m)? != self.unit {
            return Ok(false);
        }
        let offset = k.value.q.checked_sub(&self.lo.q).map_err(num_stop)?;
        if offset.is_negative()
            || k.value.q.compare(&self.stop).map_err(num_stop)? == Ordering::Greater
        {
            return Ok(false);
        }
        Ok(offset
            .checked_div(&self.step.q)
            .map_err(num_stop)?
            .is_integer())
    }
}

/// The class of a stepped range's values that aren't all integers: the first end's, a plain
/// number's for an int or a bare figure (refcore's `Num(cur, a.u, money=a.money, isint=…)`).
/// L §5.6.
fn values_kind(first: Kind) -> Kind {
    match first {
        Kind::Plain(Class::Int | Class::Flex) => Kind::Plain(Class::Num(Unit::one(), Shown::Plain)),
        Kind::Plain(class @ (Class::Num(..) | Class::Rate(_))) => Kind::Plain(class),
        Kind::Money(currency) => Kind::Money(currency),
    }
}

/// A range end with no step as an integer with its error bound, whatever its unit, money's
/// amount among them (refcore's `int_of` in `range_values`). L §5.11, §7.3.
fn range_int(m: &Reality, v: &Value) -> Result<Approx, Stop> {
    match operand(m, v)? {
        Some(o) if o.value.q.is_integer() => Ok(o.value),
        Some(_) => Err(refuse(
            Run::NotInt,
            format!("{} is not an integer", v.text(m).map_err(num_stop)?),
        )),
        None => int_of(m, v).map(|n| Approx::exact(Num::int(n))),
    }
}

/// A range's last end or step in its first end's unit (refcore's `U.conv` in
/// `range_values`); `LOAD-UNIT` where they can't be brought together. L §3.2, §5.11.
fn in_unit(m: &Reality, o: &Operand, unit: &Unit) -> Result<Approx, Stop> {
    let own = o.unit(m)?;
    let factor = if own == *unit {
        Some(Num::int(1))
    } else {
        own.conv(unit).map_err(num_stop)?
    };
    let Some(factor) = factor else {
        return Err(refuse_load(
            Load::Unit,
            "a range of quantities in different units".to_owned(),
        ));
    };
    o.value.scaled(&factor).map_err(num_stop)
}

/// A value of a stepped range as a key: an integer of no unit an integer key, a day or a
/// period itself, any other number of its unit, or money, by its value and its text, the
/// error bound of either no part of the key; a `num CUR` whole in minor units is the money it
/// equals, one key, so one cell, row and pin (tally 2.3.2, N280); none for a value of another
/// kind (refcore's `range_key`, and `vkey` of a range's value). L §2.5, §5.6, §7.3.
///
/// # Errors
///
/// A number error from its text.
pub(crate) fn value_key(m: &Reality, v: &Value) -> Result<Option<KeyVal>, Stop> {
    let value = match v {
        Value::Day(day) => return Ok(Some(KeyVal::Day(*day))),
        Value::Period(period) => return Ok(Some(KeyVal::Period(*period))),
        Value::Money(money) => Value::Money(money.clone()),
        // money with an error bound, or picked beside a `num`, is money: its key is the exact
        // money's (refcore's `money` mark; L §3.2, §7.3)
        Value::Number(n) if n.is_money() => {
            let cur = currency_of(m, &n.unit().text())?;
            finish(m, Approx::exact(n.q.clone()), Kind::Money(cur))?
        }
        Value::Number(n) => {
            let unit = n.unit();
            let plain = matches!(n.class, Class::Int | Class::Flex | Class::Num(..));
            if plain
                && unit.is_one()
                && let Some(int) = n.q.to_i64().filter(|_| n.q.is_integer())
            {
                return Ok(Some(KeyVal::Int(int)));
            }
            // a rate is keyed as the number of its unit it equals, as a written `2 %/year`
            // is: a key at a stepped range is tested by its number (L §2.5, P65)
            unit_value(m, n.q.clone(), unit)?
        }
        Value::Bool(_)
        | Value::MonthDay(..)
        | Value::Key(_)
        | Value::Text(_)
        | Value::Code(_)
        | Value::Record(_)
        | Value::List(_)
        | Value::Tuple(_)
        | Value::Calendar(_)
        | Value::None
        | Value::Never
        | Value::Hole(_)
        | Value::Word(_)
        | Value::OutKey { .. }
        | Value::Mv(_)
        | Value::Window(_) => return Ok(None),
    };
    let text = value.text(m).map_err(num_stop)?;
    Ok(Some(KeyVal::Value(Box::new(RangeValue { value, text }))))
}

/// The quantity `q` of unit `unit` as a key's value: money where it is an amount of a currency
/// whole in minor units, else a number of its unit (refcore's `range_key`). L §2.5, §3.2.
fn unit_value(m: &Reality, q: Num, unit: Unit) -> Result<Value, Stop> {
    if unit.is_currency()
        && let [(name, _)] = unit.terms()
    {
        let id = currency_id(m, name).map_err(num_stop)?;
        let (_, minor) = currency(m, id).map_err(num_stop)?;
        if q.checked_div(minor).map_err(num_stop)?.is_integer() {
            return num_money(m, &q, id).map(Value::Money).map_err(num_stop);
        }
    }
    Ok(Value::Number(Number {
        q,
        class: Class::Num(unit, Shown::Plain),
        bound: None,
    }))
}

/// The place in key list `lits` of `key`, a key [`range_literal_key`] or a name gives one of
/// them: a number or a day by its value (`1.50` is the key 1.5), a name by its text; none
/// where the list lacks it (refcore's `key_order`). L §2.5, §4.6 step 1.
pub(crate) fn place_in_list(m: &Reality, lits: &[Lit], key: &KeyVal) -> Option<usize> {
    let text = key.text();
    lits.iter().position(|lit| match range_literal_key(m, lit) {
        Ok(Some(held)) => held == *key,
        Ok(None) | Err(_) => lit.text() == text,
    })
}

/// A key literal written at a stepped range's position, or in a key list, as the key of its
/// value: a number, money, a day, a month or a quarter (refcore's `range_literal`); none for a
/// literal that is no value of a range, which its caller refuses. L §2.5.
///
/// # Errors
///
/// The literal's unit's refusal; a number error.
pub(crate) fn range_literal_key(m: &Reality, lit: &Lit) -> Result<Option<KeyVal>, Stop> {
    match lit {
        Lit::Num(_) | Lit::Day(_) | Lit::Month(..) | Lit::Quarter(..) => {
            value_key(m, &written_value(m, lit)?)
        }
        Lit::MonthDay(..)
        | Lit::Key(_)
        | Lit::Cur(_)
        | Lit::Bool(_)
        | Lit::Inf { .. }
        | Lit::Nominal(_)
        | Lit::Name(_) => Ok(None),
    }
}

/// A key literal at a stepped range's position as a value: a whole figure of no unit an int,
/// money finer than its minor unit a figure of the currency's unit, which no range of money
/// holds (refcore's `range_literal`, its `Int` and `Num(q, u, money=True)`). L §2.5, §3.2.
fn written_value(m: &Reality, lit: &Lit) -> Result<Value, Stop> {
    let Lit::Num(n) = lit else {
        return literal(m, lit, Figures::Rule);
    };
    let Some(unit) = &n.unit else {
        let class = if n.whole {
            Class::Int
        } else {
            Class::Num(Unit::one(), Shown::Plain)
        };
        return Ok(Value::Number(Number {
            q: n.value.clone(),
            class,
            bound: None,
        }));
    };
    let terms: Vec<(String, Num)> = unit
        .terms
        .iter()
        .map(|t| (t.base.clone(), t.power.clone()))
        .collect();
    let (u, factor) = Unit::from_syntax(terms).map_err(unit_stop)?;
    let q = n.value.checked_mul(&factor).map_err(num_stop)?;
    unit_value(m, q, u)
}

/// Whether a key literal is one refcore's `is_keylit_node` reads as a key at a range's
/// position (its `_rangelit`): a day, a month, a month-day, a key, a currency, a name, or an
/// integer of no unit; a quarter and other figures are values. L §2.5.
fn key_literal(lit: &Lit) -> bool {
    match lit {
        Lit::Num(n) => n.whole && n.unit.is_none(),
        Lit::Day(_)
        | Lit::Month(..)
        | Lit::MonthDay(..)
        | Lit::Key(_)
        | Lit::Cur(_)
        | Lit::Name(_) => true,
        Lit::Quarter(..) | Lit::Bool(_) | Lit::Inf { .. } | Lit::Nominal(_) => false,
    }
}

/// Whether a value is an integer of no unit: an `int`, or a whole inline figure, which takes
/// the type of what it meets (L §3.2).
fn is_int(v: &Value) -> bool {
    matches!(v, Value::Number(n) if n.q.is_integer()
        && matches!(n.class, Class::Int | Class::Flex))
}

/// Whether a range holds more than 1 000 000 keys, counted and never built (refcore's
/// `range_values`, its checks before `too_many`, in its order): days by their step, numbers
/// by `(b − a) ÷ s`. L §5.6, §7.6 item 2.
fn past_limit(m: &Reality, (first, last, by): &Ends) -> Result<bool, Stop> {
    if let Value::Day(start) = first {
        return days_past(m, *start, last, by.as_ref());
    }
    for v in [first, last] {
        if *v == Value::None {
            return Err(refuse(
                Run::None,
                "a value is none here: a range end".to_owned(),
            ));
        }
    }
    let limit = u64::try_from(RANGE_LIMIT).map_err(|_| invariant("the key limit"))?;
    Stepped::of(m, (first, last, by.as_ref()))?.past(limit)
}

/// Whether the days `start .. end step s` are more than 1 000 000, counted and never stepped:
/// the 1 000 001st, `start + 1 000 000·s`, is on or before the end; then the next is computed,
/// refused past 9999-12-31 as refcore's loop computes it before it counts. A day past
/// 9999-12-31 among the first million leaves the count to the values, which refuse it
/// (refcore's `range_values` for days; tally 2.1.7 B1, T's SR-2). L §4.2, §5.6, §7.6.
fn days_past(m: &Reality, start: Day, end: &Value, by: Option<&Value>) -> Result<bool, Stop> {
    let Some(by) = by else {
        return Err(Stop::NotBuilt("a range of days with no step"));
    };
    let last = range_last(m, end)?;
    if start > last {
        return Ok(false);
    }
    forward(m, start, by)?;
    let Some(far) = day_at(m, start, by, RANGE_LIMIT)? else {
        return Ok(false);
    };
    if far > last {
        return Ok(false);
    }
    let after = RANGE_LIMIT
        .checked_add(1)
        .ok_or_else(|| invariant("the key limit"))?;
    nth_day(m, start, by, after)?;
    Ok(true)
}

/// `<a> .. <b> [step <s>] holds more than 1 000 000 keys`, the ends and step as the range's
/// values print (refcore's `too_many`). L §7.6 item 2.
fn too_many_keys(m: &Reality, ends: &Ends) -> Result<String, Stop> {
    Ok(format!(
        "{} holds more than 1 000 000 keys",
        range_text(m, ends)?
    ))
}

/// `<a> .. <b>[ step <s>]`, the ends and step as the range's values print. L §2.3 `bind`.
fn range_text(m: &Reality, (a, b, s): &Ends) -> Result<String, Stop> {
    let step = match s {
        Some(s) => format!(" step {}", s.text(m).map_err(num_stop)?),
        None => String::new(),
    };
    let (a, b) = (a.text(m).map_err(num_stop)?, b.text(m).map_err(num_stop)?);
    Ok(format!("{a} .. {b}{step}"))
}

/// Whether a range holds `key`, by arithmetic on the value (refcore's `range_has`; tally
/// 2.1.7 B1): a day is `a + i·s ≤ b` for a whole `i ≥ 0`, each `a + i·s` computed from a,
/// found by bisection, a day past 9999-12-31 past every key; numbers by `a + i·s` up to `b`;
/// a value of another kind never. L §2.5, §5.6, §4.2.
fn range_holds(m: &Reality, (first, last, by): &Ends, key: &Value) -> Result<bool, Stop> {
    if let Value::Day(start) = first {
        let Some(by) = by else {
            return Err(Stop::NotBuilt("a range of days with no step"));
        };
        let Value::Day(day) = key else {
            return Ok(false);
        };
        let last = range_last(m, last)?;
        if *day < *start || *day > last {
            return Ok(false);
        }
        if *day == *start {
            return Ok(true);
        }
        return holds_day(m, (*start, by), *day);
    }
    Stepped::of(m, (first, last, by.as_ref()))?.holds(m, key)
}

/// Whether `day`, after `start`, is `start + i·s` for a whole i: the step's first value must
/// move forward; the values rise with i, so the first at or after `day` is found by doubling
/// then bisection, never by stepping from the start (refcore's `range_has`; T's SR-11). L
/// §2.5, §4.2.
fn holds_day(m: &Reality, (start, by): (Day, &Value), day: Day) -> Result<bool, Stop> {
    if day_at(m, start, by, 1)?.is_some_and(|first| first <= start) {
        return Err(not_positive(m, by)?);
    }
    let bad = || invariant("a range's index past the integers");
    let (mut lo, mut hi) = (0_i64, 1_i64);
    while day_at(m, start, by, hi)?.is_some_and(|v| v < day) {
        lo = hi;
        hi = hi.checked_mul(2).ok_or_else(bad)?;
    }
    while hi.checked_sub(lo).ok_or_else(bad)? > 1 {
        let half = hi
            .checked_sub(lo)
            .and_then(|gap| gap.checked_div_euclid(2))
            .ok_or_else(bad)?;
        let mid = lo.checked_add(half).ok_or_else(bad)?;
        if day_at(m, start, by, mid)?.is_none_or(|v| v >= day) {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    Ok(day_at(m, start, by, hi)? == Some(day))
}

/// The days from `start` to `end`, each `start + i·s` computed from the start, a range
/// counted within the key limit: the next day past 9999-12-31 is refused, `RUN-LIMIT`, and a
/// step that doesn't move forward `RUN-DOMAIN` (refcore's `range_values` for days; tally
/// 2.1.7 B1, SR-2). L §2.5, §5.11.
fn day_range(
    m: &Reality,
    start: Day,
    (end, step): (&Value, &Value),
) -> Result<Vec<(Value, Option<Hole>)>, Stop> {
    let last = range_last(m, end)?;
    let mut out = Vec::new();
    let (mut current, mut i) = (start, 0_i64);
    while current <= last {
        out.push((Value::Day(current), None));
        i = i
            .checked_add(1)
            .ok_or_else(|| invariant("a range's index past the integers"))?;
        let next = nth_day(m, start, step, i)?;
        if next <= current {
            return Err(not_positive(m, step)?);
        }
        current = next;
    }
    Ok(out)
}

/// The first value after the start moves forward, refused as stepping refuses it (no
/// duration, past 9999-12-31, `RUN-DOMAIN` for a step that isn't positive). L §4.2, §8.4.
fn forward(m: &Reality, start: Day, by: &Value) -> Result<(), Stop> {
    if nth_day(m, start, by, 1)? <= start {
        return Err(not_positive(m, by)?);
    }
    Ok(())
}

/// `RUN-DOMAIN a stepped range whose step <s> is not positive`. L §8.4.
fn not_positive(m: &Reality, by: &Value) -> Result<Stop, Stop> {
    let shown = by.text(m).map_err(num_stop)?;
    Ok(refuse(
        Run::Domain,
        format!("a stepped range whose step {shown} is not positive"),
    ))
}

/// The i-th day of a range from `start` stepped by `by`, `start + i·s`, computed from the
/// start, so a month step from the 31st keeps the 31st where the month has it; refused as
/// day arithmetic refuses it, `RUN-LIMIT` past 9999-12-31 (refcore's `day_step`); a ranged
/// step is its hole before it gets here (L §4.4: no number is a range). L §2.5, §4.2.
fn nth_day(m: &Reality, start: Day, by: &Value, i: i64) -> Result<Day, Stop> {
    let scaled = if let Value::Number(n) = by {
        Value::Number(Number {
            q: n.q.checked_mul(&Num::int(i)).map_err(num_stop)?,
            class: n.class.clone(),
            bound: None,
        })
    } else {
        by.clone()
    };
    let Value::Day(day) = arith(m, Op::Add, &Value::Day(start), &scaled)? else {
        return Err(invariant(
            "a day stepped to no day: `arith` refuses a step that isn't a duration first",
        ));
    };
    Ok(day)
}

/// [`nth_day`], or none past 9999-12-31, past every key (refcore's `range_has`, its `at`).
/// L §7.6 item 1.
fn day_at(m: &Reality, start: Day, by: &Value, i: i64) -> Result<Option<Day>, Stop> {
    match nth_day(m, start, by, i) {
        Ok(day) => Ok(Some(day)),
        Err(Stop::Refused(r)) if r.code() == Code::Run(Run::Limit) => Ok(None),
        Err(stop) => Err(stop),
    }
}

/// A day range's last day (refcore's `date_of(z, 'a range end')`): `never` is `RUN-NONE`; a
/// window `range_ends` made the read's hole first. L §5.6.
fn range_last(m: &Reality, end: &Value) -> Result<Day, Stop> {
    one_day(m, end, "a range end")?
        .map_err(|_| invariant("a window as a range end, which `range_ends` makes a hole first"))
}

#[cfg(test)]
mod tests {
    use crate::api::{Asks, Files, Given, Request, run};

    /// A price list and a def keyed by a money range, read at `lim`, ≈ 200 ± 50 PLN.
    const MONEY_KEYS: &str = r#"model money_keys
  tally 2
  on 2026-06-30
  start 2026-01-01
  end 2026-12-31

source s "invented"
unit PLN: currency minor 0.01

input five: num
input p: money PLN
input cap: money PLN
input pn: num PLN
input fee[g in 0 PLN .. cap step 1 PLN]: num

def cnt: int = sqrt(five) to 1
def lim: money PLN = p * cnt
def nr[g in 0 PLN .. cap step 1 PLN]: num = g / p

ask exact: fee[p + p], nr[p + p]
ask bounded: fee[lim], nr[lim], fee[lim - lim]
ask picked: fee[max(pn, p)], fee[max(p + p, pn)], fee[if cnt > 1 then lim else pn]
ask pinned: nr[p + p] with nr[lim] = 0

version v
  cite s
  governs always
  known 2026-01-01
  five = 5 "s"
  p = 100.00 PLN "s"
  cap = 300.00 PLN "s"
  pn = 100 PLN "s"
  fee[*] = 10 "s"
  fee[0 PLN] = 7 "s"
  fee[100 PLN] = 11 "s"
  fee[200 PLN] = 12 "s"
"#;

    #[test]
    fn money_with_an_error_bound_reads_the_key_of_its_value() {
        // L §2.5, §3.2, §7.3: a key at a money range names the money it equals, with a bound or
        // without, a `num PLN` too, so `fee[lim]` is the row of 200.00 PLN (the gate's review
        // B3) and `fee[max(pn, p)]` that of 100.00 PLN (N280)
        let given = vec![Given {
            path: "keys.tally".to_owned(),
            bytes: Some(MONEY_KEYS.as_bytes().to_vec()),
        }];
        let answer = run(Files::new(given), &Request::new(Asks::Every)).expect("an answer");
        let lines: Vec<&str> = answer
            .lines()
            .iter()
            .filter(|line| !line.starts_with("  cut"))
            .map(String::as_str)
            .collect();
        assert_eq!(
            lines,
            [
                "bounded: (12, 2, 7)",
                "exact: (12, 2)",
                "picked: (11, 12, 12)",
                "pinned: 0",
                "  pinned: nr[200.00 PLN] = 0"
            ],
            "each key the exact money's"
        );
    }

    /// Inputs keyed by a range from money, a range from a `num PLN` and a list of figures not
    /// whole, of money and of days, each with a row at some of its keys.
    const KEYS_BY_VALUE: &str = r#"model keys_by_value
  tally 2
  on 2026-06-30
  start 2026-01-01
  end 2026-12-31

source s "invented"
unit PLN: currency minor 0.01

input none_yet: num PLN
input pn: num PLN
input pm: money PLN
input fine: num PLN
input half: num
input mid: num
input day: date
input fee[g in 0 PLN .. 4 PLN step 1 PLN]: num
input num_fee[g in none_yet .. 4 PLN step 1 PLN]: num
input tier[t in [0.5, 1, 1.50, 2]]: num
input span[t in [0.5, 1, 1.50, 2]]: num
input coin[g in [1 PLN, 2.50 PLN]]: num
input dues[d in [2026-01-05, 2026-02-05]]: num

ask range: fee[pn], fee[pm], num_fee[pn], num_fee[pm], fee[pn + pn]
ask off: fee[fine]
ask pinned: fee[pm], num_fee[pn] with fee[pn] = 5, num_fee[pm] = 6
ask member: g, num_fee[g] for g in none_yet .. pm step pm
ask list: tier[half], tier[mid], sum(tier[t] for t in [0.5, 1, 1.50, 2]), dues[day]
ask money: coin[half * pn], coin[mid * pn - half * half * pn]
ask spans: span[half], span[mid], span[2]
ask not_in: tier[mid - half * half]

version v
  cite s
  governs always
  known 2026-01-01
  none_yet = 0 PLN
  pn = 2 PLN
  pm = 2 PLN
  fine = 1/3 PLN
  half = 0.5
  mid = 1.5
  day = 2026-02-05
  fee[*] = 10
  fee[2 PLN] = 12
  num_fee[*] = 20
  num_fee[2 PLN] = 22
  tier[0.5] = 3
  tier[1] = 4
  tier[1.50] = 5
  tier[2] = 6
  span[0.5..1.50] = 7
  span[2] = 8
  coin[1 PLN] = 40
  coin[2.50 PLN] = 42
  dues[2026-01-05] = 50
  dues[2026-02-05] = 52
"#;

    #[test]
    fn a_key_names_the_member_it_equals() {
        // L §2.5 Keys: a money and its `num CUR` alike are one key at a range, with one row,
        // cell and pin (N280, N273.7), and a key of a list of figures, money or days is read
        // where its row is written (N273.10); a range keeps its own values' type, that of a + s
        let given = vec![Given {
            path: "keys.tally".to_owned(),
            bytes: Some(KEYS_BY_VALUE.as_bytes().to_vec()),
        }];
        let answer = run(Files::new(given), &Request::new(Asks::Every)).expect("an answer");
        let lines: Vec<&str> = answer
            .lines()
            .iter()
            .filter(|line| !line.starts_with("  cut"))
            .map(String::as_str)
            .collect();
        assert_eq!(
            lines,
            [
                "list: (3, 5, 18, 52)",
                "member (g = 0 PLN): (0 PLN, 20)",
                "member (g = 2 PLN): (2 PLN, 22)",
                "money: (40, 42)",
                "not_in: refused: RUN-KEY 1.25 is not a key of its list",
                "off: refused: RUN-KEY 1/3 (0.333333333333333) PLN is not a value of 0.00 PLN .. 4.00 PLN step 1.00 PLN",
                "pinned: (5, 6)",
                "  pinned: fee[2.00 PLN] = 5",
                "  pinned: num_fee[2.00 PLN] = 6",
                "range: (12, 12, 22, 22, 10)",
                "spans: (7, 7, 8)"
            ],
            "each key by its value"
        );
    }

    /// Ranges whose start or step has an error bound, `lim` ≈ 200 ± 50 PLN and `cnt` ≈ 2 ± 0.5,
    /// each read beside the same members written out; and one whose start has a bound under
    /// one option of an axis only.
    const BOUNDED: &str = r#"model bounded
  tally 2
  on 2026-06-30
  start 2026-01-01
  end 2026-12-31

source s "invented"
unit PLN: currency minor 0.01
axis how
  low "four"
  high "five"

place konto: accounts PLN lives 2026-01-01..
place work: accounts PLN lives 2026-01-01..
kind pays: event certain
  leg cash: PLN
  attr amt: money PLN

input d0: date
input unset[g in lim .. cap step p]: num
input four: num
input five: num
input three: int
input p: money PLN
input cap: money PLN
input year_: num year
input half: num month
input fee[g in 0 PLN .. cap step 1 PLN]: num

def cnt: int = sqrt(five) to 1
def lim: money PLN = p * cnt
def own[g in lim .. cap step p]: money PLN = g + p
def c: num
  rule base = four
  rule hi beats base = five when how == high
def rc: int = sqrt(c) to 1
def either: money PLN = p * rc

ask sums: sum(g for g in lim .. cap step p), lim + (lim + p), sum(j for j in cnt .. three), cnt + (cnt + 1)
ask picks: min(g for g in lim .. cap step p), max(g for g in 0 PLN .. cap step lim), first(g in lim .. cap step p where g > p)
ask units: sum(t for t in year_ .. (year_ + year_) step (half * cnt)), mean(j for j in cnt .. three)
ask keys: fee[g], own[g], g == lim, g for g in lim .. cap step p
ask counts: count(g in lim .. cap step p), sum(fee[g] for g in lim .. cap step p), sum(p for j in cnt .. three)
ask shares: prorata(p, g for g in lim .. cap step p, k, minor(PLN), half-up, rest last) for k in lim .. cap step p
move one[g in lim .. cap step p]: pays
  on d0
  leg cash from konto to work amount g
  attr amt = g

ask moved: one[p + p].amt, bal(work, 2026-03-01)
ask named: sum(unset[g] for g in lim .. cap step p)
ask tie_: prorata(p, 1 for g in lim .. (cap + p) step p, lim, minor(PLN), rest largest)
ask tie: argmin(1 for g in lim .. cap step p, j in cnt .. three)
ask exact: sum(z for z in p .. cap step p), sum(j for j in 1 .. three), g for g in p .. p step p
ask axis_: g for g in either .. cap step cap

version v
  cite s
  governs always
  known 2026-01-01
  d0 = 2026-02-01 "s"
  unset[*] = none "s"
  opening[konto] = 1000 PLN at 2026-01-01 start "s"
  opening[work] = 0 PLN at 2026-01-01 start "s"
  four = 4 "s"
  five = 5 "s"
  three = 3 "s"
  p = 100.00 PLN "s"
  cap = 300.00 PLN "s"
  year_ = 1 year "s"
  half = 6 month "s"
  fee[*] = 10 "s"
  fee[200 PLN] = 12 "s"
"#;

    #[test]
    fn a_ranges_member_keeps_the_bound_of_its_start_and_step() {
        // L §5.6, §7.3: member i is a + i·s, a sum and a product, so it has the start's bound
        // and i times the step's; which members there are, their labels and a member as a key
        // go by the stated number (pick P43, #268 items 2 and 39)
        let given = vec![Given {
            path: "bounded.tally".to_owned(),
            bytes: Some(BOUNDED.as_bytes().to_vec()),
        }];
        let answer = run(Files::new(given), &Request::new(Asks::Every)).expect("an answer");
        let lines: Vec<&str> = answer
            .lines()
            .iter()
            .filter(|line| !line.starts_with("  "))
            .map(String::as_str)
            .collect();
        assert_eq!(
            lines,
            [
                "axis_ (g = 200.00 PLN) [how = low]: 200.00 PLN",
                "axis_ (g = 200.00 PLN) [how = high]: ≈ 200.00 PLN ± 50 PLN",
                "counts: (2, 22, 200.00 PLN)",
                "exact (g = 100.00 PLN): (600.00 PLN, 6, 100.00 PLN)",
                "keys (g = 200.00 PLN): (12, 300.00 PLN, true, ≈ 200.00 PLN ± 50 PLN)",
                "keys (g = 300.00 PLN): (10, 400.00 PLN, false, ≈ 300.00 PLN ± 50 PLN)",
                "moved: (200.00 PLN, 500.00 PLN)",
                "named: refused: RUN-NONE unset[200.00 PLN] is none here: sum",
                "picks: (≈ 200.00 PLN ± 50 PLN, ≈ 200.00 PLN ± 50 PLN, ≈ 200.00 PLN ± 50 PLN)",
                "shares (k = 200.00 PLN): 40.00 PLN",
                "shares (k = 300.00 PLN): 60.00 PLN",
                "sums: (≈ 500.00 PLN ± 100 PLN, ≈ 500.00 PLN ± 100 PLN, ≈ 5 ± 1, ≈ 5 ± 1)",
                "tie: refused: RUN-TIE argmin has a tie at [200.00 PLN, 2], [200.00 PLN, 3], [300.00 PLN, 2], [300.00 PLN, 3] that changes the result, and no ties by",
                "tie_: refused: RUN-TIE prorata has a tie at 200.00 PLN, 300.00 PLN, 400.00 PLN that changes the result, and no ties by",
                "units: (≈ 3 year ± 0.25 year, ≈ 2.5 ± 0.5)"
            ],
            "each range beside its members written out"
        );
    }
}
