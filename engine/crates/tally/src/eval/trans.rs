//! `f(…) to u`: the transcendental built-ins and the rate built-ins rounded correctly to a
//! step, and the same built-ins without one, where their value is exact.
//! Spec: L §7.3 (`exp`, `ln`, `sqrt`, `pow` and the rates to `u`, ties half-even; exact where
//! the power is an integer; the error bound), §7.1 (precision steps: a literal in the value's
//! unit, or one read at run; the 4 096-digit cap), §7.2 (`UNIT`), §3.3 (the rates, in
//! `rates.rs`), §4.4 (off the list: a ranged date is the hole), §8 and §8.4 (`none`, then a
//! hole, then the function's domain, then the step's own refusals and its hole).
//! Twin: engine/tools/refcore/eval2.py (`m_e_to`, `m_trans_call`, `m_real_of_call`,
//! `m_round_real`, `m_step_value`), check.py (`c_exp`, `c_sqrt`, `c_pow`, `step_check`).
//! Invariants: a value is correct to its step or refused, never approximate without its bound;
//! a function outside its domain is refused before its step is read; a value that isn't exact
//! is never given without a `to u` (`RUN-DOMAIN … needs to u`); the result is a `num`, never
//! money.

use super::arith::{currency_of, operand};
use super::builtin::{arity, int_power, power_past_64_bits};
use super::dists::quantile_word;
use super::scores::CRPS;
use super::solve::{converted, step_number};
use super::state::{Ctx, Engine, Env, num_stop, refuse, refuse_load, unit_stop};
use super::windows::{single, unlisted};
use crate::base::{Load, Run};
use crate::hole::{Hole, spread};
use crate::load::fn_word;
use crate::model::{Class, Number, Reality, Shown, Unit, Value};
use crate::num::{Approx, Function, Money, Num, NumError, Precision};
use crate::syntax::{Call, Expr, Step, Stop};

/// A call of L §7.3's functions or §3.3's rates at its known arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct RealCall {
    /// What it computes.
    pub(super) function: Function,
    /// The unit of its value.
    pub(super) unit: Unit,
}

impl Engine {
    /// `e to u`: the value of a call, of a distribution's function or of a normal forecast's
    /// `crps`, correctly rounded to the step, with its error bound; the hole of an argument or
    /// of the step (refcore's `m_e_to`). L §7.3, §7.1, §5.15, §5.16.
    ///
    /// # Errors
    ///
    /// The arguments' refusals; `RUN-DOMAIN` outside the function's domain or for a step that
    /// isn't positive; `RUN-UNDECIDED`, `RUN-DIGITS`; `NotBuilt` for a distribution or a
    /// query over one.
    pub(super) fn rounded_to(
        &mut self,
        m: &Reality,
        (e, step): (&Expr, &Step),
        env: &Env,
        ctx: Ctx,
    ) -> Result<Value, Stop> {
        let inner = unbracketed(e);
        let (made, name) = if let Expr::Call(call) = inner {
            (self.real_call(m, call, env, ctx)?, call.name.clone())
        } else if let Expr::DistFn(f) = inner {
            (self.dist_call(m, f, env, ctx)?, fn_word(f.func).to_owned())
        } else if let Expr::Query(query) = inner {
            let name = quantile_word(query);
            (self.quantile_call(m, query, env, ctx)?, name)
        } else if let Expr::Crps(c) = inner {
            (self.score_call(m, c, env, ctx)?, CRPS.to_owned())
        } else {
            return Err(Stop::NotBuilt("`to u` on what reads a distribution"));
        };
        let made = match made {
            Err(hole) => {
                self.known_step(m, step, env, ctx)?;
                return Ok(Value::Hole(hole));
            }
            Ok(made) => made,
        };
        let function = &made.function;
        let real = function.real().map_err(|error| outside(function, error))?;
        let u = match self.step_in(m, step, &made.unit, env, ctx)? {
            Err(hole) => return Ok(Value::Hole(hole)),
            Ok(u) => u,
        };
        match function.rounded(&real, &u) {
            Ok(value) => Ok(real_value(value, made.unit)),
            Err(NumError::Undecided) => Err(undecided(&name, step, &u)?),
            Err(error) => Err(num_stop(error)),
        }
    }

    /// `periodic`, `factor` or `accrue` with no `to u`: its exact value, which it has where
    /// its power is an integer; load refuses the other functions first (refcore's
    /// `m_round_real` with no `to`). L §3.3, §7.3.
    ///
    /// # Errors
    ///
    /// The arguments' refusals; `RUN-DOMAIN <function> needs to u` where the value isn't
    /// exact (#256).
    pub(super) fn exact_call(
        &mut self,
        m: &Reality,
        call: &Call,
        env: &Env,
        ctx: Ctx,
    ) -> Result<Value, Stop> {
        let made = match self.real_call(m, call, env, ctx)? {
            Err(hole) => return Ok(Value::Hole(hole)),
            Ok(made) => made,
        };
        let q = match &made.function {
            Function::Power { base, power } => whole_power(&made.function, base, power, call)?,
            Function::Growth { of, base, power } => {
                let grown = whole_power(&made.function, base, power, call)?;
                let gained = grown.checked_sub(&Num::int(1)).map_err(num_stop)?;
                of.q.checked_mul(&gained).map_err(num_stop)?
            }
            Function::Exact(value) => value.q.clone(),
            // a distribution's functions are no calls (`dists.rs`)
            Function::Exp(_)
            | Function::Ln(_)
            | Function::Sqrt(_)
            | Function::Law { .. }
            | Function::Share { .. } => return Err(needs_step(&call.name)),
        };
        let value = made.function.unrounded(q).map_err(num_stop)?;
        Ok(real_value(value, made.unit))
    }

    /// `pow(x, n)` with no `to u`: x to the integer power n, exact, its unit to the n-th
    /// power, a `num`; a power that isn't an integer needs `to u`, a perfect root's too
    /// (refcore's `c_pow`, `pow_of`). L §3.3, §7.1, §7.3.
    ///
    /// # Errors
    ///
    /// The refusals of the power; `RUN-DOMAIN` for a power that isn't an integer.
    pub(super) fn pow(
        &mut self,
        m: &Reality,
        call: &Call,
        env: &Env,
        ctx: Ctx,
    ) -> Result<Value, Stop> {
        let [x, k] = match self.known_args(m, call, env, ctx)? {
            Err(hole) => return Ok(Value::Hole(hole)),
            Ok(vals) => vals.try_into().map_err(|_| arity())?,
        };
        let made = power_call(m, &x, &k)?;
        let Function::Power { base, power } = &made.function else {
            return Err(arity());
        };
        if !power.q.is_integer() {
            // the refusal says what to write (tally 2.3.2)
            return Err(match made.function.real() {
                Err(error) => outside(&made.function, error),
                Ok(_) => refuse(
                    Run::Domain,
                    "pow needs to u: write pow(x, h) to u".to_owned(),
                ),
            });
        }
        let q = int_power(m, (&x, &base.q), &power.q)?;
        let value = made.function.unrounded(q).map_err(num_stop)?;
        Ok(real_value(value, made.unit))
    }

    /// A call of L §7.3's functions or the rates at its arguments, or the hole one of them
    /// makes it (refcore's `m_trans_call`, `m_real_of_call`). L §7.3, §3.3, §4.4, §8.
    fn real_call(
        &mut self,
        m: &Reality,
        call: &Call,
        env: &Env,
        ctx: Ctx,
    ) -> Result<Result<RealCall, Hole>, Stop> {
        match call.name.as_str() {
            "periodic" | "factor" => return self.rate_call(m, call, env, ctx),
            "accrue" => return self.accrue(m, call, env, ctx),
            _ => {}
        }
        let vals = match self.known_args(m, call, env, ctx)? {
            Err(hole) => return Ok(Err(hole)),
            Ok(vals) => vals,
        };
        match (call.name.as_str(), vals.as_slice()) {
            ("pow", [x, k]) => power_call(m, x, k).map(Ok),
            ("exp", [x]) => Ok(Ok(unitless(Function::Exp(argument(m, x)?.0)))),
            ("ln", [x]) => Ok(Ok(unitless(Function::Ln(argument(m, x)?.0)))),
            ("sqrt", [x]) => {
                let (value, unit) = argument(m, x)?;
                let Some(unit) = unit.halved().map_err(num_stop)? else {
                    return Err(refuse_load(
                        Load::Unit,
                        format!(
                            "sqrt of {}: its unit has an odd power",
                            x.text(m).map_err(num_stop)?
                        ),
                    ));
                };
                let function = Function::Sqrt(value);
                Ok(Ok(RealCall { function, unit }))
            }
            _ => Err(arity()),
        }
    }

    /// The arguments of a call that reads each as it is: the first `none` among them refused,
    /// then the hole of any that is one or is a ranged date; a window of one day that day
    /// (refcore's `known_first`, `off_list`). L §8, §4.4.
    fn known_args(
        &mut self,
        m: &Reality,
        call: &Call,
        env: &Env,
        ctx: Ctx,
    ) -> Result<Result<Vec<Value>, Hole>, Stop> {
        let vals = self.args_named(m, call, env, ctx)?;
        let holes: Vec<Option<&Hole>> = vals.iter().map(Value::as_hole).collect();
        if let Some(hole) = spread(&holes) {
            return Ok(Err(hole));
        }
        let read: Vec<&Value> = vals.iter().collect();
        if let Some(hole) = unlisted(&read, &call.name) {
            return Ok(Err(hole));
        }
        Ok(Ok(vals.iter().map(|v| single(v).into_owned()).collect()))
    }

    /// The step of `to u` as a number of the value's unit `unit`; the hole of a read that is
    /// one (refcore's `m_step_value`). L §7.1, §7.2.
    pub(super) fn step_in(
        &mut self,
        m: &Reality,
        step: &Step,
        unit: &Unit,
        env: &Env,
        ctx: Ctx,
    ) -> Result<Result<Precision, Hole>, Stop> {
        let u = match step {
            Step::Fine { places, .. } => {
                return Precision::tenth(*places).map(Ok).map_err(num_stop);
            }
            Step::Number(n) => match &n.unit {
                None => n.value.clone(),
                Some(written) => {
                    let terms = written.terms.iter();
                    let terms = terms.map(|t| (t.base.clone(), t.power.clone())).collect();
                    let (own, factor) = Unit::from_syntax(terms).map_err(unit_stop)?;
                    let q = n.value.checked_mul(&factor).map_err(num_stop)?;
                    converted((&n.text, q, &own), unit)?
                }
            },
            Step::Minor(cur) => {
                let minor = Value::Money(Money::from_minor(1, currency_of(m, cur)?));
                step_value(m, &minor, unit)?
            }
            Step::Ref(e) => {
                let read = self.ev(m, e, env, ctx)?;
                if let Value::Hole(hole) = read {
                    return Ok(Err(hole));
                }
                step_value(m, &read, unit)?
            }
        };
        Ok(Ok(Precision::of(&u)))
    }

    /// Refuses the step of a value that is a hole, where the step is known to be none: a check
    /// on one operand refuses it whatever the others are (refcore stops at the hole: #268 item
    /// 33). Load has refused one that is written. A step that may stand decides nothing, so what
    /// its read met is neither listed nor explained. L §8 What an operation decides, §7.1.
    ///
    /// # Errors
    ///
    /// The step's own refusal; `RUN-DOMAIN to <v>: a step that is not positive`.
    pub(super) fn known_step(
        &mut self,
        m: &Reality,
        step: &Step,
        env: &Env,
        ctx: Ctx,
    ) -> Result<(), Stop> {
        let Step::Ref(e) = step else {
            return Ok(());
        };
        let snap = self.trace_snap();
        self.push();
        let read = self.ev(m, e, env, ctx);
        let met = self.pop_alone();
        let bad = match read {
            Ok(v) if v.as_hole().is_some() => None,
            Ok(v) => step_number(m, &v).err(),
            Err(stop) => Some(stop),
        };
        if let Some(stop) = bad {
            self.absorb(&met);
            return Err(stop);
        }
        if let Some(snap) = snap {
            self.trace_drop(snap);
        }
        Ok(())
    }
}

/// The expression inside any brackets (refcore's `strip`). L §7.3.
pub(super) fn unbracketed(e: &Expr) -> &Expr {
    let mut inner = e;
    while let Expr::Paren(x) = inner {
        inner = x;
    }
    inner
}

/// `RUN-UNDECIDED`: a rounding no precision within the cap decides, by its function and its
/// step u in the value's unit. L §7.3, §8.4.
fn undecided(what: &str, step: &Step, u: &Precision) -> Result<Stop, Stop> {
    let to = match step {
        Step::Fine { text, .. } => text.clone(),
        Step::Number(_) | Step::Minor(_) | Step::Ref(_) => u.text().map_err(num_stop)?,
    };
    let why = format!("{what} to {to} not decided within the precision cap");
    Ok(refuse(Run::Undecided, why))
}

/// A step read as `v`, in the value's unit `unit`. L §7.1 precision steps.
fn step_value(m: &Reality, v: &Value, unit: &Unit) -> Result<Num, Stop> {
    let (q, own) = step_number(m, v)?;
    converted((&v.text(m).map_err(num_stop)?, q, &own), unit)
}

/// A call whose value has no unit. L §7.3.
fn unitless(function: Function) -> RealCall {
    let unit = Unit::one();
    RealCall { function, unit }
}

/// `pow(x, n)`: x's unit to the n-th power for a whole n, none for another, which load gives
/// only a plain x (refcore's `m_real_of_call`, its `pow`). L §3.3, §7.3.
fn power_call(m: &Reality, x: &Value, k: &Value) -> Result<RealCall, Stop> {
    let (base, unit) = argument(m, x)?;
    let (power, _) = argument(m, k)?;
    let unit = if unit.is_one() || !power.q.is_integer() {
        Unit::one()
    } else {
        unit.power(&power.q).map_err(unit_stop)?
    };
    let function = Function::Power { base, power };
    Ok(RealCall { function, unit })
}

/// An argument's value and unit. L §7.3.
///
/// # Errors
///
/// `NotBuilt` for a value that is no number.
fn argument(m: &Reality, v: &Value) -> Result<(Approx, Unit), Stop> {
    let Some(x) = operand(m, v)? else {
        return Err(Stop::NotBuilt(
            "a transcendental of a value that is no number, met at run",
        ));
    };
    let unit = x.unit(m)?;
    Ok((x.value, unit))
}

/// `base^power` exactly, for a whole power. L §3.3, §7.3.
fn whole_power(
    function: &Function,
    base: &Approx,
    power: &Approx,
    call: &Call,
) -> Result<Num, Stop> {
    if !power.q.is_integer() {
        return Err(inexact(function, &call.name));
    }
    match power.q.to_i64() {
        Some(k) => base.q.checked_pow(k).map_err(num_stop),
        None => power_past_64_bits(&base.q, &power.q),
    }
}

/// The refusal of a function by a power that isn't an integer, with no `to u`: outside its
/// domain where it is, else in want of a step (refcore's `m_round_real`). L §7.3, §8.4.
fn inexact(function: &Function, what: &str) -> Stop {
    match function.real() {
        Err(error) => outside(function, error),
        Ok(_) => needs_step(what),
    }
}

/// `RUN-DOMAIN <function> needs to u`: a value that isn't exact, with no step. L §7.3, §8.4
/// (#256).
pub(super) fn needs_step(what: &str) -> Stop {
    refuse(Run::Domain, format!("{what} needs to u"))
}

/// A function's refusal at arguments where it has no value: `ln(0) outside its domain`,
/// `RUN-DIV` for 0 to a power below 0 (refcore's `real_ln`, `real_sqrt`, `real_pow`); of the
/// distributions' functions a gamma's `pdf` alone has such a point, 0 (its `pdf`). L §7.3,
/// §5.16, §8.4.
pub(super) fn outside(function: &Function, error: NumError) -> Stop {
    if error != NumError::Domain {
        return num_stop(error);
    }
    let written = match function {
        Function::Exp(x) => named("exp", &[x]),
        Function::Ln(x) => named("ln", &[x]),
        Function::Sqrt(x) => named("sqrt", &[x]),
        Function::Power { base, power } | Function::Growth { base, power, .. } => {
            named("pow", &[base, power])
        }
        Function::Exact(x) => named("a value", &[x]),
        Function::Law { args, .. } | Function::Share { weights: args, .. } => {
            // the shape is above 0 and below 1: a fraction, written as one
            let Some(shape) = args.first() else {
                return arity();
            };
            let (over, under) = shape.q.fraction_parts();
            let why = format!("pdf of gamma with shape {over}/{under} at 0");
            return refuse(Run::Domain, why);
        }
    };
    match written {
        Ok(written) => refuse(Run::Domain, format!("{written} outside its domain")),
        Err(unwritten) => num_stop(unwritten),
    }
}

/// `name(x, …)`, each argument by its number alone (refcore's `_q`). L §8.4.
fn named(name: &str, args: &[&Approx]) -> Result<String, NumError> {
    let mut texts = Vec::with_capacity(args.len());
    for x in args {
        texts.push(x.q.to_text()?);
    }
    Ok(format!("{name}({})", texts.join(", ")))
}

/// A call's value, a `num` of its unit. L §7.3.
pub(super) fn real_value(value: Approx, unit: Unit) -> Value {
    Value::Number(Number::of(value, Class::Num(unit, Shown::Plain)))
}

#[cfg(test)]
mod tests {
    use crate::api::{Asks, Files, Given, Request, run};

    /// Values rounded to a step, and what reads them (§7.3).
    const TO_U: &str = r#"model tou
  tally 2
  on 2026-06-30
  start 2026-01-01
  end 2026-12-31

source s "probe"
unit PLN: currency minor 0.01
unit hour "an hour"
index ks = [k1, k2]

input x: num
input nought: num
input half: num
input two: num
input lost: num
input r: rate
input area: num hour^2
input amt: money PLN
input day0: date
input day1: date
input w[k in ks]: num
input steps[k in ks]: num

band scale(v: num): num

def e: num = exp(x) to 0.001 at reader
def es[k in ks]: num = exp(w[k]) to steps[k] at reader
def piece: num % = ln(two) to 0.001 at reader
def due: num PLN = amt * e at reader

ask q: ASK law 2026-06-30

version v
  cite s
  governs always
  known 2026-01-01
  x = 1 "s"
  nought = 0 "s"
  half = 0.5 "s"
  two = 2 "s"
  lost = ?"how much is lost?" "s"
  r = 5 %/year "s"
  area = 9 hour^2 "s"
  amt = 100 PLN "s"
  day0 = 2026-01-15 "s"
  day1 = 2026-07-15 "s"
  w[k1] = 1 "s"
  w[k2] = 2 "s"
  steps[k1] = 0.1 "s"
  steps[k2] = 0.01 "s"
  scale: [0, 1) = 0.1 * v "s"
  scale: [1, inf) = 0.2 * v "s"
"#;

    /// The first line of an ask of `TO_U`.
    fn asked(what: &str) -> String {
        let given = vec![Given {
            path: "tou.tally".to_owned(),
            bytes: Some(TO_U.replace("ASK", what).into_bytes()),
        }];
        let ran = run(Files::new(given), &Request::new(Asks::Every)).expect("an answer");
        ran.lines().first().expect("a line").clone()
    }

    /// Each ask of `rows` prints its line.
    fn all_print(rows: &[(&str, &str)]) {
        for (what, line) in rows {
            assert_eq!(asked(what), format!("q: {line}"), "{what}");
        }
    }

    #[test]
    fn a_bound_runs_through_what_reads_the_value() {
        // L §7.3 the error bound, by interval arithmetic; §2.4 a `num %` prints with its unit
        all_print(&[
            (
                "due, due / amt",
                "(≈ 271.8 PLN ± 0.05 PLN, ≈ 2.718 ± 0.0005)",
            ),
            (
                "-due, abs(-due)",
                "(≈ -271.8 PLN ± 0.05 PLN, ≈ 271.8 PLN ± 0.05 PLN)",
            ),
            (
                "min(due, amt), max(due, amt)",
                "(100 PLN, ≈ 271.8 PLN ± 0.05 PLN)",
            ),
            ("due > amt", "true"),
            (
                "round(due, minor(PLN), half-up), round(e, 1, half-up)",
                "(271.80 PLN, 3)",
            ),
            ("es[k1], es[k2]", "(≈ 2.7 ± 0.05, ≈ 7.39 ± 0.005)"),
            (
                "sum(es[k] for k in ks), mean(es[k] for k in ks)",
                "(≈ 10.09 ± 0.055, ≈ 5.045 ± 0.028)",
            ),
            (
                "piece, piece + piece",
                "(≈ 69.3 % ± 0.05 %, ≈ 138.6 % ± 0.1 %)",
            ),
            (
                "scale(e), marginal(scale, e)",
                "(≈ 0.5436 ± 0.0001, ≈ 1.2057048 ± 0.0005)",
            ),
            ("pow(two, two), pow(e, two)", "(4, ≈ 7.387524 ± 0.0028)"),
        ]);
    }

    #[test]
    fn a_slice_and_a_rate_take_the_interval_of_their_argument() {
        // picks P21, P23. √0.5 to 1 is 1 in [0.5, 1.5], and the row [0, 1) is 0.1 v: over v,
        // times min(v, 1), [0.05 × 0.5, 0.15 × 1]. The rate's bound is 0.05 × 0.5e-30
        all_print(&[
            ("marginal(scale, sqrt(half) to 1)", "≈ 0.1 ± 0.075"),
            (
                "periodic(r * (exp(x) to 1e-30), year, effective)",
                "≈ 0.13591409142295226176801437356765 (0.135914091422952) ± \
                 0.000000000000000000000000000000025",
            ),
        ]);
    }

    #[test]
    fn a_solve_takes_a_step_past_the_cap() {
        // L §5.18 step 2, picks P23 and P25's R1: the cap is a midpoint's, never the step's, so a
        // short root is found where a midpoint lands on it: 1 on [0, 8], and not on [0, 3]
        let digits = "RUN-DIGITS a value passes 4 096 digits; round where the law rounds";
        all_print(&[
            ("solve half == x for half in [0, 8] to 1e-4200", "1"),
            (
                "solve half == x for half in [0, 3] to 1e-4200",
                &format!("refused: {digits}"),
            ),
            ("solve half == two for half in [0, 4] to 1e-4095", "2"),
            (
                "solve amt == two * (1 PLN) for amt in [0 PLN, 64 PLN] to 1e-4200",
                "2.00 PLN",
            ),
            (
                "solve half * (two + x) == x for half in [0, 1] to 1e-4200",
                &format!("refused: {digits}"),
            ),
            (
                "solve half == two for half in [0, 1] to 1e-4200",
                "refused: RUN-SOLVE no sign change on [0, 1]",
            ),
        ]);
    }

    #[test]
    fn a_step_rounds_or_the_call_refuses() {
        // L §7.3 correct rounding, exact values plain; §3.3 the rates; #256 no step
        all_print(&[
            ("pow(two, half) to 0.01", "≈ 1.41 ± 0.005"),
            (
                "pow(two, half)",
                "refused: RUN-DOMAIN pow needs to u: write pow(x, h) to u",
            ),
            (
                "pow(-two, half)",
                "refused: RUN-DOMAIN pow(-2, 0.5) outside its domain",
            ),
            (
                "sqrt(two + two) to 0.01, sqrt(area) to 0.1 hour",
                "(2, 3 hour)",
            ),
            (
                "factor(r, half, year, effective) to 0.0001",
                "≈ 1.0247 ± 0.00005",
            ),
            (
                "accrue(amt, r, day0, day1, act365, simple) to 0.01",
                "≈ 2.48 PLN ± 0.005 PLN",
            ),
            (
                "accrue(amt, r, day0, day1, act365, simple)",
                "181/73 (2.47945205479452) PLN",
            ),
            (
                "accrue(amt, r, day0, day1, act365, effective)",
                "refused: RUN-DOMAIN accrue needs to u",
            ),
            (
                "ln(nought) to 0.01",
                "refused: RUN-DOMAIN ln(0) outside its domain",
            ),
            (
                "sqrt(-two) to 0.01",
                "refused: RUN-DOMAIN sqrt(-2) outside its domain",
            ),
            (
                "pow(-two, half) to 0.01",
                "refused: RUN-DOMAIN pow(-2, 0.5) outside its domain",
            ),
            (
                "pow(nought, -half) to 0.01",
                "refused: RUN-DIV division by zero",
            ),
        ]);
    }

    #[test]
    fn a_step_is_read_after_the_domain() {
        // §7.1 a precision step, §8 a hole of the argument or the step; P9: a step no number
        // holds refuses at its own key alone
        all_print(&[
            (
                "exp(x) to nought",
                "refused: RUN-DOMAIN to 0: a step that is not positive",
            ),
            ("exp(lost) to 0.01", "?\"how much is lost?\" (lost)"),
            ("exp(x) to lost", "?\"how much is lost?\" (lost)"),
            (
                "ln(nought) to lost",
                "refused: RUN-DOMAIN ln(0) outside its domain",
            ),
            (
                "ln(x) to 1e-4200, ln(two) to 1e-4200, x",
                "(0, refused: RUN-DIGITS a value passes 4 096 digits; round where the law \
                 rounds, 1)",
            ),
            (
                "ln(two) to 1e-20000",
                "refused: RUN-UNDECIDED ln to 1e-20000 not decided within the precision cap",
            ),
        ]);
    }
}
