//! The rate built-ins: `periodic`, `factor` and `accrue`, a rate's arithmetic through a period and a compounding code.
//! Spec: L §3.3 (`periodic`, `factor`, `accrue`: exact where the power is an integer, else
//! `to u`; a day's share of a longer period is a day count; `accrue` takes a yearly rate,
//! states `simple`, `effective` and `nominal m`, and rounds nothing), §7.3 (the error bound of
//! a rate that has one; the rounding itself is `trans.rs`'s), §8.4 (`RUN-DOMAIN` for an
//! argument outside a row's domain that load couldn't see), §4.4 (`accrue` off the list: a
//! ranged date is the hole).
//! Twin: engine/tools/refcore/eval2.py (`m_trans_call`, `m_rate_parts`, `m_periodic_real`,
//! `m_accrue_real`, `m_dcf_q`).
//! Invariants: a refusal outranks a hole: `none`, then each known argument's own refusal,
//! then a hole argument makes the call that hole (L §8); a call gives its function at its
//! arguments, which `trans.rs` computes, exactly or to a step; nothing here rounds.

use super::arith::operand;
use super::builtin::{arity, named_none};
use super::dates::{daycount_of, year_fraction_of};
use super::state::{
    Ctx, Engine, Env, day_given, given, invariant, num_stop, refuse, refuse_load, wrong_type,
};
use super::trans::RealCall;
use super::windows::{single, unlisted};
use crate::base::{Load, Run};
use crate::hole::{Hole, spread};
use crate::model::{Class, Code, Reality, Unit, Value};
use crate::num::{Approx, Function, Num};
use crate::syntax::{Call, Stop};

impl Engine {
    /// `periodic(r, P, c)`, the rate per period P under compounding c, and `factor(r, n, P,
    /// c)`, (1 + periodic)^n, each as the function of its known arguments (refcore's
    /// `rate_parts`, `periodic_real`). L §3.3.
    pub(super) fn rate_call(
        &mut self,
        m: &Reality,
        call: &Call,
        env: &Env,
        ctx: Ctx,
    ) -> Result<Result<RealCall, Hole>, Stop> {
        let vals = self.args(m, call, env, ctx)?;
        let (rate, count, period, code) = match vals.as_slice() {
            [rate, period, code] if call.name == "periodic" => (rate, None, period, code),
            [rate, count, period, code] => (rate, Some(count), period, code),
            _ => return Err(arity()),
        };
        let what = call.name.as_str();
        // refusals outrank holes (L §8; pick P12): each argument in written order, `none`
        // refused (named as written and by the built-in, R4), a known one's own check run, a
        // hole's waiting; the rate's check reads the period word, which load fixes
        named_none(m, call, (0, rate), env)?;
        let share = given(rate, what)?
            .then(|| rate_share(m, rate, period, what))
            .transpose()?;
        let times = match count {
            Some(n) => {
                named_none(m, call, (1, n), env)?;
                given(n, what)?.then(|| plain_count(m, n)).transpose()?
            }
            None => None,
        };
        let last = vals.len().checked_sub(1).ok_or_else(arity)?;
        named_none(m, call, (last, code), env)?;
        let how = given(code, what)?
            .then(|| compounding(m, what, code).and_then(nominal_positive))
            .transpose()?;
        let parts = match (share, how) {
            (Some((r, share)), Some(how)) => Some(parts_under(&r, share, how)?),
            _ => None,
        };
        let holes: Vec<Option<&Hole>> = vals.iter().map(Value::as_hole).collect();
        if let Some(hole) = spread(&holes) {
            return Ok(Err(hole));
        }
        let parts = parts.ok_or_else(|| invariant("a known rate's parts"))?;
        let function = match (parts, times) {
            (Parts::Linear(per), None) => Function::Exact(per),
            (Parts::Power(base, power), None) => Function::Growth {
                of: Approx::exact(Num::int(1)),
                base,
                power,
            },
            (Parts::Linear(per), Some(power)) => Function::Power {
                base: grown_by(&per)?,
                power,
            },
            (Parts::Power(base, power), Some(times)) => Function::Power {
                base,
                power: power.checked_mul(&times).map_err(num_stop)?,
            },
        };
        let unit = Unit::one();
        Ok(Ok(RealCall { function, unit }))
    }

    /// `accrue(p, r, a, b, dc, c)`: the interest on principal p at yearly rate r from day a
    /// to day b, of p's unit: p × r × dcf(a, b, dc) under `simple`, p × ((1 + r)^dcf − 1)
    /// under `effective`, p × ((1 + r/m)^(m·dcf) − 1) under `nominal m`, as the function of
    /// its known arguments; nothing rounds. `discount` is outside the row's codes,
    /// `RUN-DOMAIN` (refcore's `m_accrue_real`); a rate whose period isn't a year, met at run,
    /// is `RUN-DOMAIN` too (L §8.4: an argument outside the row's domain load couldn't see).
    /// Off the list, so a ranged date is the hole. L §3.3, §4.4, §7.3.
    pub(super) fn accrue(
        &mut self,
        m: &Reality,
        call: &Call,
        env: &Env,
        ctx: Ctx,
    ) -> Result<Result<RealCall, Hole>, Stop> {
        let vals = self.args(m, call, env, ctx)?;
        let [principal, rate, from, to, daycount, code] = vals.as_slice() else {
            return Err(arity());
        };
        let what = "accrue";
        // refusals outrank holes (L §8; pick P12): each argument in written order, `none`
        // refused (named as written and by the built-in, R4), a known one's own check run, a
        // hole's waiting
        named_none(m, call, (0, principal), env)?;
        let principal = given(principal, what)?
            .then(|| principal_of(m, principal))
            .transpose()?;
        named_none(m, call, (1, rate), env)?;
        let r = given(rate, what)?.then(|| yearly(m, rate)).transpose()?;
        named_none(m, call, (2, from), env)?;
        day_given(from, what)?;
        named_none(m, call, (3, to), env)?;
        day_given(to, what)?;
        named_none(m, call, (4, daycount), env)?;
        if given(daycount, what)? {
            daycount_of(m, daycount)?;
        }
        named_none(m, call, (5, code), env)?;
        let how = given(code, what)?
            .then(|| compounding(m, what, code).and_then(accrual))
            .transpose()?;
        let holes: Vec<Option<&Hole>> = vals.iter().map(Value::as_hole).collect();
        if let Some(hole) = spread(&holes) {
            return Ok(Err(hole));
        }
        if let Some(hole) = unlisted(&[from, to], "accrue") {
            return Ok(Err(hole));
        }
        let (Some((p, unit)), Some(r), Some(how)) = (principal, r, how) else {
            return Err(invariant("accrue's known arguments"));
        };
        let years = year_fraction_of(m, (&single(from), &single(to)), daycount)?;
        let function = accrued(p, &r, years, how)?;
        Ok(Ok(RealCall { function, unit }))
    }
}

/// `accrue`'s principal as a number with its unit: money in its currency's unit, a number
/// in its own, an int in none (refcore's `args[0].u`). L §3.3.
pub(super) fn principal_of(m: &Reality, p: &Value) -> Result<(Approx, Unit), Stop> {
    let Some(x) = operand(m, p)? else {
        return Err(wrong_type(m, "accrue: the principal is", p));
    };
    let unit = x.unit(m)?;
    Ok((x.value, unit))
}

/// A rate's figure and its unit; none for a value that is no rate. L §3.3.
fn rate_of(rate: &Value) -> Option<(Approx, &Unit)> {
    if let Value::Number(n) = rate
        && let Class::Rate(unit) = &n.class
    {
        return Some((n.approx(), unit));
    }
    None
}

/// `accrue`'s rate, a yearly rate's figure (refcore's `m_accrue_real`): another period met
/// at run is `RUN-DOMAIN`, an argument outside the row's domain load couldn't see. L §3.3,
/// §8.4.
fn yearly(m: &Reality, rate: &Value) -> Result<Approx, Stop> {
    let Some((r, unit)) = rate_of(rate) else {
        let shown = rate.text(m).map_err(num_stop)?;
        return Err(refuse_load(
            Load::Unit,
            format!("accrue: {shown} is not a rate"),
        ));
    };
    if unit.period_of() == Some("year") {
        return Ok(r);
    }
    let shown = rate.text(m).map_err(num_stop)?;
    Err(refuse(
        Run::Domain,
        format!("accrue takes a yearly rate, not {shown} (L §3.3)"),
    ))
}

/// The interest on `p` at yearly rate `r` over `years` under `how` (refcore's
/// `m_accrue_real`). L §3.3.
fn accrued(p: Approx, r: &Approx, years: Num, how: Accrual) -> Result<Function, Stop> {
    let years = Approx::exact(years);
    let (base, power) = match how {
        Accrual::Simple => {
            let interest = r.checked_mul(&years).and_then(|per| p.checked_mul(&per));
            return interest.map(Function::Exact).map_err(num_stop);
        }
        Accrual::Effective => (grown_by(r)?, years),
        Accrual::Nominal(times) => nominal(r, times, &years)?,
    };
    Ok(Function::Growth { of: p, base, power })
}

/// 1 + `per`: what 1 grows to in one period. L §3.3.
fn grown_by(per: &Approx) -> Result<Approx, Stop> {
    let one = Approx::exact(Num::int(1));
    one.checked_add(per).map_err(num_stop)
}

/// `nominal m` over `share` of the rate's period: the base 1 + r/m and the power m × share.
/// L §3.3.
fn nominal(r: &Approx, times: i64, share: &Approx) -> Result<(Approx, Approx), Stop> {
    let times = Num::int(times);
    let part = Num::int(1).checked_div(&times).map_err(num_stop)?;
    let base = grown_by(&r.scaled(&part).map_err(num_stop)?)?;
    Ok((base, share.scaled(&times).map_err(num_stop)?))
}

/// The compounding codes `accrue`'s row states (L §3.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Accrual {
    /// `simple`.
    Simple,
    /// `effective`.
    Effective,
    /// `nominal m`, m a positive int.
    Nominal(i64),
}

/// The accrual compounding `how` gives: `discount` is outside `accrue`'s row, `RUN-DOMAIN`
/// (L §3.3, §8.4; refcore's `m_accrue_real`), and so is a `nominal m` with m below 1.
fn accrual(how: Compounding) -> Result<Accrual, Stop> {
    match nominal_positive(how)? {
        Compounding::Simple => Ok(Accrual::Simple),
        Compounding::Effective => Ok(Accrual::Effective),
        Compounding::Nominal(times) => Ok(Accrual::Nominal(times)),
        // accrue's row states simple, effective and nominal m (L §3.3); discount is
        // outside it (L §8.4)
        Compounding::Discount => Err(refuse(
            Run::Domain,
            "accrue under discount: its row states simple, effective and nominal m".to_owned(),
        )),
    }
}

/// Compounding `how`, unless it is a `nominal m` whose m is below 1: `nominal m` takes a
/// positive int, so the code is refused where it is read, `RUN-DOMAIN`, whatever the other
/// arguments are, a hole too (L §3.3, §8.4; L §8, a check on a code is made once the code is
/// known; tally 2.3.1 S16, N255.1).
fn nominal_positive(how: Compounding) -> Result<Compounding, Stop> {
    if let Compounding::Nominal(times) = how
        && times < 1
    {
        return Err(refuse(
            Run::Domain,
            format!("nominal {times}: m is a positive int"),
        ));
    }
    Ok(how)
}

/// A compounding code (L §3.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Compounding {
    /// `simple`.
    Simple,
    /// `effective`.
    Effective,
    /// `discount`.
    Discount,
    /// `nominal m`.
    Nominal(i64),
}

/// The compounding code `code` names, for built-in `what`: anything else is `LOAD-UNIT
/// <what>: <c> is not a compounding code` (refcore's `rate_parts`, `m_accrue_real`). L §3.3.
fn compounding(m: &Reality, what: &str, code: &Value) -> Result<Compounding, Stop> {
    if let Value::Code(Code::Nominal(times)) = code {
        return Ok(Compounding::Nominal(*times));
    }
    let (Value::Word(word) | Value::Code(Code::Word(word))) = code else {
        return Err(no_compounding(m, what, code)?);
    };
    match word.as_str() {
        "simple" => Ok(Compounding::Simple),
        "effective" => Ok(Compounding::Effective),
        "discount" => Ok(Compounding::Discount),
        _ => Err(no_compounding(m, what, code)?),
    }
}

/// The rate per period as a linear value or a power `base^e`, minus 1 (refcore's
/// `rate_parts`). L §3.3.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Parts {
    /// The rate per period itself.
    Linear(Approx),
    /// `base^e - 1`.
    Power(Approx, Approx),
}

/// The months of a period word of the one dimension (L §3.2).
fn period_months(word: &str) -> Option<i64> {
    match word {
        "year" => Some(12),
        "quarter" => Some(3),
        "month" => Some(1),
        _ => None,
    }
}

/// `<what>: <c> is not a compounding code` (refcore's `rate_parts`). L §3.3.
fn no_compounding(m: &Reality, what: &str, code: &Value) -> Result<Stop, Stop> {
    Ok(refuse_load(
        Load::Unit,
        format!(
            "{what}: {} is not a compounding code",
            code.text(m).map_err(num_stop)?
        ),
    ))
}

/// Rate `r`'s figure and the share of its period that period `p` is, a day only over a day
/// (refcore's `rate_parts`, its rate and period checks). L §3.3.
fn rate_share(
    m: &Reality,
    rate: &Value,
    period: &Value,
    what: &str,
) -> Result<(Approx, Num), Stop> {
    let Some((r, unit)) = rate_of(rate) else {
        return Err(refuse_load(
            Load::Unit,
            format!("{what}: {} is not a rate", rate.text(m).map_err(num_stop)?),
        ));
    };
    let Some(per) = unit.period_of() else {
        let shown = rate.text(m).map_err(num_stop)?;
        return Err(refuse_load(
            Load::Unit,
            format!("{what}: {shown} states no period"),
        ));
    };
    let Value::Word(target) = period else {
        return Err(invariant(
            "a period argument that isn't a period word: load's types refuse it first (LOAD-UNIT)",
        ));
    };
    let share = if target == "day" || per == "day" {
        if target != per {
            return Err(refuse(
                Run::Domain,
                format!(
                    "{what}: a {per} rate over a {target}: a day's share of a longer period is a day count (dcf), never a default (L §3.3)"
                ),
            ));
        }
        Num::int(1)
    } else {
        let months = period_months(target).ok_or_else(|| {
            invariant("a period word that is no period: load takes only day, month, quarter, year")
        })?;
        let per_months = period_months(per).ok_or_else(|| invariant("a rate's period"))?;
        Num::ratio(months, per_months).map_err(num_stop)?
    };
    Ok((r, share))
}

/// `periodic`'s parts of rate `r` over `share` of its period under compounding `how`
/// (refcore's `rate_parts`, its compounding): a discount rate of 1 divides by zero. L §3.3.
fn parts_under(r: &Approx, share: Num, how: Compounding) -> Result<Parts, Stop> {
    let one = Approx::exact(Num::int(1));
    let share = Approx::exact(share);
    match how {
        Compounding::Nominal(times) => {
            let (base, power) = nominal(r, times, &share)?;
            Ok(Parts::Power(base, power))
        }
        Compounding::Simple => Ok(Parts::Linear(r.checked_mul(&share).map_err(num_stop)?)),
        Compounding::Effective => Ok(Parts::Power(grown_by(r)?, share)),
        Compounding::Discount => {
            if r.q == one.q {
                return Err(refuse(
                    Run::Div,
                    "division by zero: a rate of discount of 1".to_owned(),
                ));
            }
            // 1 + r/(1 − r), written with r once, so its interval is met once (L §7.3)
            let left = one.checked_sub(r).map_err(num_stop)?;
            let base = one.checked_div(&left).map_err(num_stop)?;
            Ok(Parts::Power(base, share))
        }
    }
}

/// `factor`'s n: a number with no unit (L §3.3).
fn plain_count(m: &Reality, n: &Value) -> Result<Approx, Stop> {
    if let Value::Number(x) = n
        && x.unit().is_one()
        && !matches!(x.class, Class::Rate(_))
    {
        return Ok(x.approx());
    }
    Err(wrong_type(m, "factor: n is", n))
}

#[cfg(test)]
mod tests {
    use crate::api::{Asks, Files, Given, Request, run};

    /// `accrue` and `periodic` under `nominal 0`, its principal a hole too, and under
    /// `nominal 4` (`fixes/g1/a9_nominal`'s twin, N255.1).
    const NOMINAL: &str = r#"model nominal
  tally 2
  on 2026-10-25
  start 2026-01-01
  end 2027-12-31

source s "invented values"

input r: rate

input d0: date

input d1: date

input p: num

input ph: num

input c0: compounding

input cn: compounding

ask q_0: accrue(p, r, d0, d1, act365, c0)

ask q_h: accrue(ph, r, d0, d1, act365, c0)

ask q_p: periodic(r, month, c0)

ask q_n: accrue(p, r, d0, d1, act365, cn)

version v
  cite s
  governs always
  known 2026-01-01
  r = 10 %/year "s"
  p = 1000 "s"
  ph = ?"which principal?" "s"
  d0 = 2026-01-01 "s"
  d1 = 2027-01-01 "s"
  c0 = nominal 0 "s"
  cn = nominal 4 "s"
"#;

    #[test]
    fn a_nominal_code_below_one_is_refused_where_it_is_read() {
        // L §3.3 "m a positive int", §8.4 (tally 2.3.1 S16, N255.1): RUN-DOMAIN, whatever
        // the other arguments are, a hole too; nominal 4 computes
        let given = vec![Given {
            path: "nominal.tally".to_owned(),
            bytes: Some(NOMINAL.as_bytes().to_vec()),
        }];
        let request = Request::new(Asks::Every);
        let answer = run(Files::new(given), &request).expect("an answer");
        let values: Vec<&str> = answer
            .lines()
            .iter()
            .filter(|line| line.starts_with("q_"))
            .map(String::as_str)
            .collect();
        let refused = "refused: RUN-DOMAIN nominal 0: m is a positive int";
        assert_eq!(
            values,
            [
                format!("q_0: {refused}"),
                format!("q_h: {refused}"),
                "q_n: 103.812890625".to_owned(),
                format!("q_p: {refused}")
            ],
            "nominal 0 refused, nominal 4 computed"
        );
    }
}
