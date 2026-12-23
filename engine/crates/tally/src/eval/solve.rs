//! `solve`, in an ask or as a rule's value: the grid point nearest the root of f − g by exact bisection, each step's pin a layer freed after it.
//! Spec: L §5.18 (`solve f == g for v in [lo, hi] to u`: v an input or a def, pinned at each
//! step, the pin replacing v's own row and listed nowhere; the grid lo + i·u holding lo and
//! hi; the bracket's literals and u in v's type, a rate solved over rates; a hole in F at any
//! point evaluated makes the result that hole; steps 1–3; `RUN-SOLVE` "no sign change on
//! [lo, hi]"; its cost ⌈log₂((hi − lo)/u)⌉ + 3 evaluations of F's cone), §8.4; P §3.2, §3.5
//! (a `solve` step's pin layer, freed when the step ends).
//! Twin: engine/tools/refcore/eval2.py (`m_solve_value`, its `F`); check2.py
//! (`m_check_solve`, whose refusals load makes first).
//! Invariants: every grid point is exact, and one past the digit cap is `RUN-DIGITS`, a value
//! like any other; the step is no value, so the cap doesn't reach it (L §7.1; pick P23); the
//! interval [low, high] holds a sign change and halves on the grid at each step, so the search
//! ends; each step's layer is freed before the next; a rule's solve searches inside its def's cell,
//! under the pins in force there.

use core::cmp::Ordering;

use super::arith::{Op, arith, currency_of};
use super::expr::literal;
use super::register::Collected;
use super::stack::Item;
use super::state::{Ctx, Engine, Env, invariant, num_stop, refuse, refuse_load, unit_stop};
use crate::base::{Code, Load, Run};
use crate::hole::{Hole, spread};
use crate::model::{
    Class, KeyVal, NameKind, Number, Reality, Shown, Ty, Unit, Value, currency_unit, money_num,
    num_money,
};
use crate::num::{Money, Num, NumError, Precision};
use crate::syntax::{Expr, Key, Lit, Postfix, Solve, Step, Stop};

/// The type of a solve's grid points, with the unit its numbers are in (L §5.18: "The
/// bracket's literals and u take v's type").
#[derive(Debug, Clone, PartialEq, Eq)]
enum Grid {
    /// Money of this currency, its numbers in its units.
    Money(String),
    /// A `num` of this unit, shown as its type shows it.
    Num(Unit, Shown),
    /// An `int`.
    Int,
    /// A rate, its numbers per the step's period, this unit (`1/year`).
    Rate(Unit),
}

impl Grid {
    /// The grid of v's type `ty`, a rate's period that of `step`, given where the step has a
    /// value; an invariant's break for a type load refuses.
    fn of(ty: &Ty, step: Option<&Value>) -> Result<Grid, Stop> {
        if let Ty::Money(cur) = ty {
            return Ok(Grid::Money(cur.clone()));
        }
        if let Ty::Num(unit, shown) = ty {
            return Ok(Grid::Num(unit.clone(), *shown));
        }
        if *ty == Ty::Int {
            return Ok(Grid::Int);
        }
        if *ty == Ty::Rate
            && let Some(Value::Number(n)) = step
        {
            return Ok(Grid::Rate(n.unit()));
        }
        Err(invariant("a solve's type or step load didn't check"))
    }

    /// The value at grid number `q` (refcore's `mk`); `RUN-DOMAIN` for money no whole
    /// number of its minor units (L §3.1).
    fn value(&self, m: &Reality, q: &Num) -> Result<Value, Stop> {
        match self {
            Grid::Money(cur) => {
                let id = currency_of(m, cur)?;
                match num_money(m, q, id) {
                    Ok(money) => Ok(Value::Money(money)),
                    // a step past the digit cap may land there (#268 items 12, 30)
                    Err(NumError::Domain) => Err(refuse(
                        Run::Domain,
                        format!(
                            "{} {cur} is finer than the minor unit",
                            q.to_text().map_err(num_stop)?
                        ),
                    )),
                    Err(error) => Err(num_stop(error)),
                }
            }
            Grid::Num(unit, shown) => Ok(Value::Number(Number {
                q: q.clone(),
                class: Class::Num(unit.clone(), *shown),
                bound: None,
            })),
            Grid::Int => Ok(Value::Number(Number {
                q: q.clone(),
                class: Class::Int,
                bound: None,
            })),
            Grid::Rate(per) => Ok(Value::Number(Number {
                q: q.clone(),
                class: Class::Rate(per.clone()),
                bound: None,
            })),
        }
    }

    /// The value pinned on v at point `q`, exactly, in v's type: step 3's centre a + u/2 is
    /// money that may hold a fraction of its minor unit, as refcore's `mk` pins it; only the
    /// answer is on the grid (L §5.18 step 3; pick P36).
    fn point(&self, m: &Reality, q: &Num) -> Result<Value, Stop> {
        if let Grid::Money(cur) = self {
            let minor = m
                .currencies
                .get(cur)
                .ok_or_else(|| invariant("a currency load didn't declare"))?;
            let money = q
                .to_money_part(minor, currency_of(m, cur)?)
                .map_err(num_stop)?;
            return Ok(Value::Money(money));
        }
        if *self == Grid::Int && !q.is_integer() {
            // an int's centre is the plain number it is, never an int (refcore's `mk`)
            return Ok(Value::Number(Number::plain(q.clone(), Unit::one())));
        }
        self.value(m, q)
    }

    /// The unit the grid's numbers are in.
    fn unit(&self, m: &Reality) -> Result<Unit, Stop> {
        match self {
            Grid::Money(cur) => currency_unit(m, currency_of(m, cur)?).map_err(num_stop),
            Grid::Num(unit, _) | Grid::Rate(unit) => Ok(unit.clone()),
            Grid::Int => Ok(Unit::one()),
        }
    }
}

/// What is solved for: its item, its keys, and v's type (L §5.18).
struct Aim {
    /// The input or def.
    item: String,
    /// Its keys.
    keys: Vec<KeyVal>,
    /// Its type.
    ty: Ty,
}

/// What is solved for, with its grid.
struct Target {
    /// The item and keys.
    aim: Aim,
    /// Its grid points' type.
    grid: Grid,
}

/// The sign of F at a grid point, or the hole F is there.
enum Sign {
    /// F's sign, as F compares with 0.
    Of(Ordering),
    /// F is a hole there.
    Hole(Hole),
}

impl Engine {
    /// An ask's `solve` line in scope `env`: its value, or the run-time refusal it met, with
    /// the register entries every step's reads met (refcore's `evaluate`, `one_solve`).
    /// L §5.18, §8.2.
    ///
    /// # Errors
    ///
    /// A load refusal met at run, which refuses the run; `NotBuilt` for a form not built yet.
    pub fn solve_line(
        &mut self,
        m: &Reality,
        form: &Solve,
        env: &Env,
        ctx: Ctx,
    ) -> Result<(Item, Collected), Stop> {
        self.push();
        let item = match self.solve(m, form, env, ctx) {
            Ok(v) => Ok(Item::Value(v)),
            Err(Stop::Refused(r)) if !matches!(r.code(), Code::Load(_)) => Ok(Item::Refused(r)),
            Err(stop) => Err(stop),
        };
        let met = self.pop_alone();
        Ok((item?, met))
    }

    /// `solve f == g for v in [lo, hi] to u` (refcore's `m_solve_value`): F(lo) or F(hi)
    /// that is 0 is the answer; else F(lo) and F(hi) of one sign is `RUN-SOLVE`; else
    /// bisection on the grid lo + i·u, the result the grid point nearest the root, a tie going
    /// up. A key of v that is a hole, or a hole F at a point evaluated, is the result.
    /// L §5.18 steps 1–3.
    ///
    /// # Errors
    ///
    /// `RUN-SOLVE`; `LOAD-DOMAIN` for a bracket off its grid; `LOAD-UNIT` for a rate's
    /// bracket and step of different periods; `RUN-NONE` for a `none` side; what f and g meet.
    pub fn solve(&mut self, m: &Reality, form: &Solve, env: &Env, ctx: Ctx) -> Result<Value, Stop> {
        let aim = match self.solve_target(m, &form.target, env, ctx)? {
            Err(hole) => return Ok(Value::Hole(hole)),
            Ok(aim) => aim,
        };
        let (step, grid) = match self.solve_grid(m, form, &aim.ty, env, ctx)? {
            Err(hole) => return Ok(Value::Hole(hole)),
            Ok(made) => made,
        };
        let target = Target { aim, grid };
        let lo = literal(m, &form.lo, env.figures)?;
        let hi = literal(m, &form.hi, env.figures)?;
        let lq = grid_number(m, (&lo, bare(&form.lo)), &target.grid)?;
        let hq = grid_number(m, (&hi, bare(&form.hi)), &target.grid)?;
        let falls = hq.compare(&lq).map_err(num_stop)? == Ordering::Less;
        if falls || !step.divides(&lq, &hq).map_err(num_stop)? {
            return Err(refuse_load(
                Load::Domain,
                "solve: [lo, hi] is not on the grid lo + i u".to_owned(),
            ));
        }
        // step 1: an end at the root is the answer; else the ends' signs must differ
        let at_lo = match self.sign_at(m, form, &target, &lq, (env, ctx))? {
            Sign::Hole(hole) => return Ok(Value::Hole(hole)),
            Sign::Of(Ordering::Equal) => return target.grid.value(m, &lq),
            Sign::Of(sign) => sign,
        };
        let at_hi = match self.sign_at(m, form, &target, &hq, (env, ctx))? {
            Sign::Hole(hole) => return Ok(Value::Hole(hole)),
            Sign::Of(Ordering::Equal) => return target.grid.value(m, &hq),
            Sign::Of(sign) => sign,
        };
        if at_lo == at_hi {
            // each end as v's type takes it, a bare figure included, a rate's as a rate
            // (refcore's `fmt` of the typed literal; L §3.3), and in per cent where that is its
            // unit (L §2.4)
            let ends = [(&lo, &form.lo, &lq), (&hi, &form.hi, &hq)];
            let mut shown = Vec::with_capacity(ends.len());
            for (end, written, q) in ends {
                let typed = if bare(written) || matches!(target.grid, Grid::Rate(_)) {
                    target.grid.value(m, q)?
                } else {
                    end.clone()
                };
                shown.push(typed.typed_text(m).map_err(num_stop)?);
            }
            return Err(refuse(
                Run::Solve,
                format!("no sign change on [{}]", shown.join(", ")),
            ));
        }
        // step 2: halve [low, high] on the grid while it holds more than one step; F(low)
        // keeps F(lo)'s sign
        let (mut low, mut high) = (lq, hq);
        while step.is_under(&low, &high).map_err(num_stop)? {
            let mid = step.middle(&low, &high).map_err(num_stop)?;
            match self.sign_at(m, form, &target, &mid, (env, ctx))? {
                Sign::Hole(hole) => return Ok(Value::Hole(hole)),
                Sign::Of(Ordering::Equal) => return target.grid.value(m, &mid),
                Sign::Of(sign) if sign == at_lo => low = mid,
                Sign::Of(_) => high = mid,
            }
        }
        // step 3: the grid point nearer the root, a tie going up
        let centre = step.centre(&low).map_err(num_stop)?;
        match self.sign_at(m, form, &target, &centre, (env, ctx))? {
            Sign::Hole(hole) => Ok(Value::Hole(hole)),
            Sign::Of(sign) if sign == Ordering::Equal || sign == at_lo => {
                target.grid.value(m, &high)
            }
            Sign::Of(_) => target.grid.value(m, &low),
        }
    }

    /// The item and keys solved for, its keys evaluated as a read's, and its type; or the hole
    /// of a key that is one (refcore's `m_solve_value`, its keys). L §5.18.
    fn solve_target(
        &mut self,
        m: &Reality,
        target: &Expr,
        env: &Env,
        ctx: Ctx,
    ) -> Result<Result<Aim, Hole>, Stop> {
        let (item, written): (&str, &[Key]) = if let Expr::Name(id) = target {
            (id, &[])
        } else if let Expr::Post(base, posts) = target
            && let (Expr::Name(id), [Postfix::Keys(keys)]) = (base.as_ref(), posts.as_slice())
        {
            (id, keys)
        } else {
            return Err(invariant("a solve's target load didn't check"));
        };
        let (binds, ty) = if let Some(input) = m.inputs.get(item)
            && m.names.kind(item) == Some(NameKind::Input)
        {
            let ty = input
                .ty
                .clone()
                .ok_or_else(|| invariant("a solved input's type"))?;
            (&input.binds, ty)
        } else if let Some(def) = m.defs.get(item) {
            (&def.binds, def.ty.clone())
        } else {
            return Err(invariant("a solve's target load didn't check"));
        };
        let mut given = Vec::with_capacity(written.len());
        for key in written {
            let Key::Expr(e) = key else {
                return Err(invariant("a `*` in a solve's target, which load refuses"));
            };
            given.push(self.key_given(m, e, env, ctx)?);
        }
        Ok(match self.make_keys(m, item, binds, given, ctx)? {
            Err(hole) => Err(hole),
            Ok(keys) => Ok(Aim {
                item: item.to_owned(),
                keys,
                ty,
            }),
        })
    }

    /// The step u as a number of the grid's unit, and the grid: v's type, a rate's period the
    /// step's (refcore's `m_solve_value`, its step); the hole of a read that is one. A bare
    /// step takes v's unit, one finer than the digit cap holds too (L §7.1; pick P23).
    /// L §5.18, §7.2.
    fn solve_grid(
        &mut self,
        m: &Reality,
        form: &Solve,
        ty: &Ty,
        env: &Env,
        ctx: Ctx,
    ) -> Result<Result<(Precision, Grid), Hole>, Stop> {
        let (written, is_bare) = match &form.unit {
            Step::Number(n) => (written_step(n)?, n.unit.is_none()),
            Step::Minor(cur) => (
                Value::Money(Money::from_minor(1, currency_of(m, cur)?)),
                false,
            ),
            Step::Fine { places, .. } => {
                let grid = Grid::of(ty, None)?;
                // a step of per cent is two places finer (L §7.1)
                let places = if let Grid::Num(_, Shown::Percent) = grid {
                    places
                        .checked_add(2)
                        .ok_or_else(|| num_stop(NumError::Digits))?
                } else {
                    *places
                };
                let step = Precision::tenth(places).map_err(num_stop)?;
                return Ok(Ok((step, grid)));
            }
            Step::Ref(e) => {
                let read = self.value(m, e, env, ctx)?;
                if let Value::Hole(hole) = read {
                    return Ok(Err(hole));
                }
                let (q, unit) = step_number(m, &read)?;
                let grid = Grid::of(ty, Some(&read))?;
                let step = step_in_grid(m, (&read, q, unit), &grid)?;
                minor_step(m, (&read, &step), &grid)?;
                return Ok(Ok((Precision::of(&step), grid)));
            }
        };
        let grid = Grid::of(ty, Some(&written))?;
        let step = grid_number(m, (&written, is_bare), &grid)?;
        Ok(Ok((Precision::of(&step), grid)))
    }

    /// F's sign at grid number `point`: f and g read in a layer pinning v there, freed after
    /// (refcore's `F`); a hole side is the hole of both sides' questions. L §5.18, P §3.5.
    fn sign_at(
        &mut self,
        m: &Reality,
        form: &Solve,
        target: &Target,
        point: &Num,
        (env, ctx): (&Env, Ctx),
    ) -> Result<Sign, Stop> {
        let value = target.grid.point(m, point)?;
        let step = self.solve_step((&target.aim.item, &target.aim.keys), value, ctx)?;
        self.open_layer(m, step)?;
        let sides = self.sides(m, form, env, step);
        self.end_layer(step.layer, sides.as_ref().err())?;
        let (left, right) = sides?;
        if left.as_hole().is_some() || right.as_hole().is_some() {
            let hole = spread(&[left.as_hole(), right.as_hole()])
                .ok_or_else(|| invariant("a hole side with no hole"))?;
            return Ok(Sign::Hole(hole));
        }
        if left == Value::None || right == Value::None {
            return Err(refuse(Run::None, "a value is none here: solve".to_owned()));
        }
        let gap = arith(m, Op::Sub, &left, &right)?;
        let q = if let Value::Money(money) = &gap {
            money_num(m, money).map_err(num_stop)?
        } else if let Value::Number(n) = gap {
            n.q
        } else {
            return Err(invariant(
                "F of a solve that isn't a number, which load refuses",
            ));
        };
        Ok(Sign::Of(q.compare(&Num::zero()).map_err(num_stop)?))
    }

    /// f and g read in the step's context, each as an ask's line reads it.
    fn sides(
        &mut self,
        m: &Reality,
        form: &Solve,
        env: &Env,
        ctx: Ctx,
    ) -> Result<(Value, Value), Stop> {
        let left = self.value(m, &form.left, env, ctx)?;
        let right = self.value(m, &form.right, env, ctx)?;
        Ok((left, right))
    }
}

/// A step `to u` read at run, its number and unit (refcore's `m_step_value`): a value that
/// isn't a number or money is `LOAD-UNIT the step of to is <v>`; one that isn't positive is
/// `RUN-DOMAIN to <v>: a step that is not positive` (L §7.1 precision steps, §8.4).
///
/// # Errors
///
/// `LOAD-UNIT`, `RUN-DOMAIN`, as above.
pub(super) fn step_number(m: &Reality, v: &Value) -> Result<(Num, Unit), Stop> {
    let (q, unit) = if let Value::Money(money) = v {
        (
            money_num(m, money).map_err(num_stop)?,
            currency_unit(m, money.currency()).map_err(num_stop)?,
        )
    } else if let Value::Number(n) = v {
        (n.q.clone(), n.unit())
    } else {
        let text = v.text(m).map_err(num_stop)?;
        return Err(refuse_load(Load::Unit, format!("the step of to is {text}")));
    };
    if q.compare(&Num::zero()).map_err(num_stop)? != Ordering::Greater {
        let text = v.text(m).map_err(num_stop)?;
        return Err(refuse(
            Run::Domain,
            format!("to {text}: a step that is not positive"),
        ));
    }
    Ok((q, unit))
}

/// A step read at run as a number of the grid's unit (refcore's `m_step_value`): a number
/// with no unit as it is, a rate as its grid takes it, else converted to v's unit, or
/// `LOAD-UNIT to <v>: the step and the value (<unit>) have different units`. L §7.1.
///
/// # Errors
///
/// `LOAD-UNIT`, as above.
fn step_in_grid(m: &Reality, (v, q, unit): (&Value, Num, Unit), grid: &Grid) -> Result<Num, Stop> {
    if let Grid::Rate(_) = grid {
        return grid_number(m, (v, false), grid);
    }
    converted((&v.text(m).map_err(num_stop)?, q, &unit), &grid.unit(m)?)
}

/// A step `n` as written, a number of its own unit: a step in a currency is no money, so it may
/// be finer than the minor unit where v is a `num` (L §7.1 precision steps, §5.18).
///
/// # Errors
///
/// The unit's or the number's.
fn written_step(n: &crate::syntax::Number) -> Result<Value, Stop> {
    let Some(unit) = &n.unit else {
        return Ok(Value::Number(Number::plain(n.value.clone(), Unit::one())));
    };
    let terms = unit.terms.iter();
    let terms = terms.map(|t| (t.base.clone(), t.power.clone())).collect();
    let (own, factor) = Unit::from_syntax(terms).map_err(unit_stop)?;
    let q = n.value.checked_mul(&factor).map_err(num_stop)?;
    Ok(Value::Number(Number::plain(q, own)))
}

/// `RUN-DOMAIN` for a step read at run, `read`, no whole number of a money grid's minor
/// units, in load's words (L §5.18 "u take v's type", §3.1, §8.4; #268 item 12).
///
/// # Errors
///
/// That refusal, for a money grid alone.
fn minor_step(m: &Reality, (read, step): (&Value, &Num), grid: &Grid) -> Result<(), Stop> {
    let Grid::Money(cur) = grid else {
        return Ok(());
    };
    let minor = m
        .currencies
        .get(cur)
        .ok_or_else(|| invariant("a currency load didn't declare"))?;
    if step.checked_div(minor).map_err(num_stop)?.is_integer() {
        return Ok(());
    }
    let text = read.text(m).map_err(num_stop)?;
    Err(refuse(
        Run::Domain,
        format!("{text} is finer than the minor unit"),
    ))
}

/// A step `q` of `unit`, written or printed as `text`, as a number of the value's unit `to`: a
/// step with no unit as it is (refcore's `m_step_value`). L §7.1.
///
/// # Errors
///
/// `LOAD-UNIT to <v>: the step and the value (<unit>) have different units`.
pub(super) fn converted((text, q, unit): (&str, Num, &Unit), to: &Unit) -> Result<Num, Stop> {
    if unit.is_one() || unit == to {
        return Ok(q);
    }
    let Some(factor) = unit.conv(to).map_err(num_stop)? else {
        return Err(refuse_load(
            Load::Unit,
            format!(
                "to {text}: the step and the value ({}) have different units",
                to.text()
            ),
        ));
    };
    q.checked_mul(&factor).map_err(num_stop)
}

/// Whether a bracket's literal is a bare figure, which takes v's type (L §5.18, §7.1).
fn bare(lit: &Lit) -> bool {
    matches!(lit, Lit::Num(n) if n.unit.is_none())
}

/// A bracket end or a step as a number of the grid's unit: a bare figure in v's unit, per cent
/// where v is a `num %` (tally 2.3.2 rulings 22), money in its currency's units, a number
/// converted to the grid's unit; a rate's period must be the grid's (L §5.18, §3.2, §7.1).
///
/// # Errors
///
/// `LOAD-UNIT` for a rate of another period, or a unit that doesn't convert.
fn grid_number(m: &Reality, (v, is_bare): (&Value, bool), grid: &Grid) -> Result<Num, Stop> {
    let (q, unit) = if let Value::Money(money) = v {
        (
            money_num(m, money).map_err(num_stop)?,
            currency_unit(m, money.currency()).map_err(num_stop)?,
        )
    } else if let Value::Number(n) = v {
        (n.q.clone(), n.unit())
    } else {
        return Err(invariant("a solve's bracket load didn't type"));
    };
    if is_bare {
        if let Grid::Num(_, Shown::Percent) = grid {
            let hundredth = Num::ratio(1, 100).map_err(num_stop)?;
            return q.checked_mul(&hundredth).map_err(num_stop);
        }
        return Ok(q);
    }
    let to = grid.unit(m)?;
    if unit == to {
        return Ok(q);
    }
    if let Grid::Rate(_) = grid {
        return Err(refuse_load(
            Load::Unit,
            "solve: the bracket and the step are rates of different periods".to_owned(),
        ));
    }
    let factor = unit.conv(&to).map_err(num_stop)?.ok_or_else(|| {
        refuse_load(
            Load::Unit,
            "solve: the bracket and the step are of different units".to_owned(),
        )
    })?;
    q.checked_mul(&factor).map_err(num_stop)
}

#[cfg(test)]
mod tests {
    use crate::api::{Asks, Files, Given, Request, run};

    /// A `solve` a rule states, one a later version replaces, and money and a `num` solved for.
    const SOLVED: &str = r#"model solved
  tally 2
  on 2026-06-30
  start 2026-01-01
  end 2027-12-31

source s "invented"
source act "invented act"
unit PLN: currency minor 0.01

input x: num
input lo: num
input want: num
input kept: num
input amount: money PLN
input figure: num PLN
input total: money PLN
input fine: num PLN
input m: dist
input piece: num %
input most: num %
input least: num %

def net: num = x * kept at reader
def twice: num % = piece + piece * lo at reader
def gross: num at reader
  rule law v old = solve net == want for x in [0, 1000] to 0.01
def half: money PLN at reader
  rule law v old = solve amount + amount == total for amount in [0 PLN, 1000 PLN] to fine
def odds: dist = normal(want, kept) to 0.001 at reader

ask q: ASK

version v
  cite s
  governs always
  known 2026-01-01
  x = ?"solved for" "s"
  lo = 0 "s"
  want = 68 "s"
  kept = 0.68 "s"
  amount = ?"solved for" "s"
  figure = ?"solved for" "s"
  total = 107.25 PLN "s"
  fine = 0.01 PLN "s"
  m = binomial(2000, 0.5) "s"
  piece = ?"solved for" "s"
  most = 19 % "s"
  least = 0.5 % "s"

version old
  cite act
  governs 2026..
  known 2026-01-01

version new
  cite act
  governs 2027..
  known 2026-01-01
  replace rule gross.law = solve net == want for x in [0, 1000] to 8
"#;

    /// A `solve` whose bracket's high end is on no step from its low one.
    const OFF: &str =
        "refused: LOAD-DOMAIN solve: hi is not on the grid lo + i u (solved.tally:32)";

    /// The first line of an ask of `SOLVED`.
    fn asked(what: &str) -> String {
        let given = vec![Given {
            path: "solved.tally".to_owned(),
            bytes: Some(SOLVED.replace("ASK", what).into_bytes()),
        }];
        let ran = run(Files::new(given), &Request::new(Asks::Every)).expect("an answer");
        ran.lines().first().expect("a line").clone()
    }

    #[test]
    fn a_rule_solves_by_the_version_that_states_it() {
        // L §5.18, §5.11 step 2: a `replace rule` line points at the version that holds it, so
        // its `solve` loads with no `v` (#268 item 11)
        for (what, line) in [
            ("gross law 2026-06-30", "q: 100"),
            ("gross law 2027-06-30", "q: 104"),
            ("gross as if {kept = 0.5} law 2026-06-30", "q: 136"),
            (
                "gross with want = 5000 law 2026-06-30",
                "q: refused: RUN-SOLVE no sign change on [0, 1 000]",
            ),
        ] {
            assert_eq!(asked(what), line, "{what}");
        }
    }

    #[test]
    fn money_is_solved_on_whole_minor_units() {
        // L §5.18 "u take v's type", §3.1: load refuses a literal step, the run a row's (#268
        // item 12); a `num` of a currency has no minor unit
        for (what, line) in [
            ("half law 2026-06-30", "q: 53.63 PLN"),
            (
                "half with fine = 0.001 PLN law 2026-06-30",
                "q: refused: RUN-DOMAIN 0.001 PLN is finer than the minor unit",
            ),
            (
                "solve amount + amount == total for amount in [0, 1024] to 1e-4200 law 2026-06-30",
                "q: refused: RUN-DOMAIN 53.625 PLN is finer than the minor unit",
            ),
            (
                "solve amount + amount == total for amount in [0, 1000] to 0.025 law 2026-06-30",
                "refused: LOAD-PRECISION 0.025 is finer than the minor unit (solved.tally:32)",
            ),
            (
                "solve figure + figure == total for figure in [0 PLN, 1000 PLN] to 0.001 PLN law 2026-06-30",
                "q: 53.625 PLN",
            ),
        ] {
            assert_eq!(asked(what), line, "{what}");
        }
    }

    #[test]
    fn a_lone_figure_in_a_bracket_and_a_step_is_in_the_declared_unit() {
        // L §5.18 "The bracket's literals and u take v's type", §7.1: over a `num %`, 0 to
        // 100 % by 1 % (tally 2.3.2 rulings 22); over a `num`, as written
        for (what, line) in [
            ("twice == most for piece in [0, 100] to 1", "q: 19 %"),
            ("twice == most for piece in [0 %, 100 %] to 1 %", "q: 19 %"),
            ("twice == most for piece in [0, 100] to 1 %", "q: 19 %"),
            ("twice == most for piece in [0 %, 100 %] to 1", "q: 19 %"),
            ("twice == least for piece in [0, 1] to 0.5", "q: 0.5 %"),
            ("twice == least for piece in [0, 1] to 0.3", OFF),
            (
                "twice == most for piece in [0, 1] to 1",
                "q: refused: RUN-SOLVE no sign change on [0 %, 1 %]",
            ),
            // a step past the digit cap, which no number holds, is of per cent too: 2^-1 of
            // the bracket's 1 % is on its grid
            ("twice == least for piece in [0, 1] to 1e-4200", "q: 0.5 %"),
            ("x == lo + kept for x in [0, 1] to 0.01", "q: 0.68"),
        ] {
            assert_eq!(
                asked(&format!("solve {what} law 2026-06-30")),
                line,
                "{what}"
            );
        }
    }

    #[test]
    fn a_name_is_no_bracket() {
        // L §2.3 `slit`: a name is a literal only as a key (#268 item 29)
        assert_eq!(
            asked("solve net == want for x in [lo, 1000] to 1 law 2026-06-30"),
            "refused: LOAD-KEY ambiguous key lo for the bracket of solve (solved.tally:32)",
            "an input's name"
        );
    }

    #[test]
    fn load_sees_the_step_a_rules_family_needs() {
        // L §5.16, §8.4 (#268 item 17): the rule of `odds` names a normal
        for (what, function) in [
            ("share(odds > want)", "share"),
            ("share(odds * kept - want > want)", "share"),
            ("cdf(odds, want)", "cdf"),
        ] {
            assert_eq!(
                asked(&format!("{what} law 2026-06-30")),
                format!("refused: LOAD-TO {function} needs to u (solved.tally:32)"),
                "{what}"
            );
        }
    }
}
