//! `cdf`, `pdf`, `pmf` and `quantile` of a written distribution: its parameters read and checked,
//! the point or the level read, and the function they make.
//! Spec: L §5.16 (the closed list, its parameters and their refusals, the functions of a
//! distribution; `discrete` over an index's keys in index order), §7.3 (exact, or to a step),
//! §8 and §8.4 (a refusal before a hole; `RUN-PARAM`, `RUN-NONE`, `RUN-DOMAIN`).
//! Twin: engine/tools/refcore/eval2.py (`m_e_dist`, `m_e_distfn`, `m_dist_value_quantile`),
//! dists.py (`validate_known`, `cdf_key`, `pmf_key`, `_qcheck`).
//! Invariants: a parameter known to be invalid is refused though another is a hole; a
//! distribution isn't a value here: one read from a random fact, or an affine form of it, is
//! not built (M7).

use super::aggregate::Brings;
use super::arith::operand;
use super::bindings::{bind_domain, none_here};
use super::keys::{literal_key, to_key};
use super::state::{Ctx, Engine, Env, invariant, num_stop, refuse, refuse_load};
use super::trans::{RealCall, needs_step, outside, real_value, unbracketed};
use super::years::year_literal;
use crate::base::{Load, Run};
use crate::hole::{Hole, spread};
use crate::load::{dist_word, fn_word};
use crate::model::{Domain, KeyVal, Reality, Unit, Value};
use crate::num::{Approx, Family, Function, Law, NoQuantile, Num, Reading};
use crate::syntax::{Dist, DistFn, DistFnKind, DistKind, Expr, Lit, Query, Step, Stop};
use core::cmp::Ordering;

/// A quantile's level as its refusals name it. L §8.4 (`RUN-NONE`'s row).
const LEVEL: &str = "the level of quantile";

/// A parameter or a point as it was read.
pub(super) type Read = Result<(Approx, Unit), Hole>;

/// A distribution of the closed list, `discrete` apart, at its known parameters.
struct Known {
    /// Which.
    family: Family,
    /// Its parameters in the order written, each in the unit it takes.
    params: Vec<Approx>,
    /// The unit of its values.
    unit: Unit,
}

impl Engine {
    /// `cdf(D, y)`, `pdf(D, y)` or `pmf(D, y)` with no `to u`: its exact value. Load refuses
    /// the functions that have none; a point where one has none is refused here. L §5.16, §7.3.
    ///
    /// # Errors
    ///
    /// The refusals of [`Engine::dist_call`]; `RUN-DOMAIN <function> needs to u`.
    pub(super) fn dist_value(
        &mut self,
        m: &Reality,
        f: &DistFn,
        env: &Env,
        ctx: Ctx,
    ) -> Result<Value, Stop> {
        let made = self.dist_call(m, f, env, ctx)?;
        unstepped(made, fn_word(f.func))
    }

    /// `quantile(D, q)` with no `to u`: a uniform's and a count's exact value, a `discrete`'s
    /// key. Load refuses the families that have none. L §5.16, §7.3.
    ///
    /// # Errors
    ///
    /// The refusals of [`Engine::quantile_call`]; `NotBuilt` for a query over a random value.
    pub(super) fn quantile_value(
        &mut self,
        m: &Reality,
        query: &Query,
        env: &Env,
        ctx: Ctx,
    ) -> Result<Value, Stop> {
        if let (Expr::Dist(dist), Some(level)) = (stated(&query.arg).0, &query.level)
            && dist.func == DistKind::Discrete
        {
            return self.key_reaching(m, (dist, level), env, ctx);
        }
        let made = self.quantile_call(m, query, env, ctx)?;
        unstepped(made, &quantile_word(query))
    }

    /// The function a `cdf`, `pdf` or `pmf` is at its known distribution and point, or the
    /// hole of the two: the distribution first, then the point (refcore's `m_e_distfn`).
    /// L §5.16, §8.
    ///
    /// # Errors
    ///
    /// The refusals of the parameters and of the point; `NotBuilt` for a random fact's read
    /// and an affine form.
    pub(super) fn dist_call(
        &mut self,
        m: &Reality,
        f: &DistFn,
        env: &Env,
        ctx: Ctx,
    ) -> Result<Result<RealCall, Hole>, Stop> {
        let (written, step) = stated(&f.value);
        let Expr::Dist(dist) = written else {
            return Err(Stop::NotBuilt(
                "`cdf`, `pdf` or `pmf` of a random fact or an affine form of one",
            ));
        };
        if dist.func == DistKind::Discrete {
            return self.share_call(m, (f, dist), env, ctx);
        }
        let reading = match f.func {
            DistFnKind::Cdf => Reading::Cdf,
            DistFnKind::Pdf => Reading::Pdf,
            DistFnKind::Pmf => Reading::Pmf,
        };
        let at = (&f.at, fn_word(f.func));
        self.law_call(m, (dist, step), reading, at, (env, ctx))
    }

    /// The function `quantile(D, q)` is at its known distribution and level, or the hole of the
    /// two (refcore's `m_dist_value_quantile`). L §5.16, §8.
    ///
    /// # Errors
    ///
    /// The refusals of the parameters and of the level; `NotBuilt` for a query over a random
    /// value.
    pub(super) fn quantile_call(
        &mut self,
        m: &Reality,
        query: &Query,
        env: &Env,
        ctx: Ctx,
    ) -> Result<Result<RealCall, Hole>, Stop> {
        let (written, step) = stated(&query.arg);
        let (Expr::Dist(dist), Some(level)) = (written, &query.level) else {
            return Err(Stop::NotBuilt("a query over a random value"));
        };
        let at = (level, LEVEL);
        self.law_call(m, (dist, step), Reading::Quantile, at, (env, ctx))
    }

    /// The function `reading` is of the written distribution `dist`, stated with `step`, at what
    /// `at` gives to its use `what`, or the hole of the two: the distribution first, then the
    /// point. A level is checked once it is known, whatever the distribution is. L §5.15,
    /// §5.16, §8.
    ///
    /// # Errors
    ///
    /// The refusals of the parameters, of the point and of a level with no quantile.
    pub(super) fn law_call(
        &mut self,
        m: &Reality,
        (dist, step): (&Dist, Option<&Step>),
        reading: Reading,
        (at, what): (&Expr, &str),
        (env, ctx): (&Env, Ctx),
    ) -> Result<Result<RealCall, Hole>, Stop> {
        let known = match self.known_dist(m, dist, env, ctx)? {
            Err(hole) => {
                if let Some(step) = step {
                    self.known_step(m, step, env, ctx)?;
                }
                Err(hole)
            }
            Ok(known) => self.at_step(m, known, step, env, ctx)?,
        };
        let point = self.number(m, at, what, env, ctx)?;
        if let (Reading::Quantile, Ok((level, _))) = (reading, &point) {
            level_with_a_quantile(dist.func, Some(family_of(dist.func)?), &level.q)?;
        }
        let (known, (y, own)) = match (known, point) {
            (Ok(known), Ok(point)) => (known, point),
            (known, point) => {
                return hole_of_two(known.as_ref().err(), point.as_ref().err()).map(Err);
            }
        };
        let y = in_unit(what, y, &own, &known.unit)?;
        let unit = match reading {
            Reading::Pdf => known.unit.inv().map_err(num_stop)?,
            Reading::Cdf | Reading::Pmf => Unit::one(),
            Reading::Quantile | Reading::Crps => known.unit,
        };
        let mut args = known.params;
        args.push(y);
        let law = Law {
            reading,
            family: known.family,
        };
        let function = Function::Law { law, args };
        Ok(Ok(RealCall { function, unit }))
    }

    /// The distribution at its parameters, each read and checked in the order written, before
    /// the next is read: the first refusal stands, a read's or an invalid value's. A hole
    /// refuses nothing, so the next is read all the same. A check that needs two, a uniform's
    /// b, waits for the second. (refcore's `m_e_dist` and `validate_known` read them all
    /// first: #268 item 33.) L §5.16, §8, §8.4.
    ///
    /// # Errors
    ///
    /// `RUN-NONE`, `LOAD-UNIT`; `RUN-PARAM <function> parameter <name> = <v> is invalid`.
    fn known_dist(
        &mut self,
        m: &Reality,
        dist: &Dist,
        env: &Env,
        ctx: Ctx,
    ) -> Result<Result<Known, Hole>, Stop> {
        let name = dist_word(dist.func);
        let family = family_of(dist.func)?;
        let mut reads: Vec<Read> = Vec::with_capacity(dist.args.len());
        let mut params: Vec<Option<Approx>> = Vec::with_capacity(dist.args.len());
        let mut unit = Unit::one();
        for arg in &dist.args {
            reads.push(self.number(m, arg, name, env, ctx)?);
            unit = unit_of(family, &reads)?;
            params = in_units((family, name), &reads, &unit)?;
            valid((family, name), &params)?;
        }
        let holes: Vec<Option<&Hole>> = reads.iter().map(|r| r.as_ref().err()).collect();
        if let Some(hole) = spread(&holes) {
            return Ok(Err(hole));
        }
        Ok(Ok(Known {
            family,
            params: params.into_iter().flatten().collect(),
            unit,
        }))
    }

    /// `known`, once the step a distribution is stated with is read: it rounds samples and
    /// quantiles, not these functions, but its hole and its refusal are the distribution's
    /// (refcore's `m_e_to`, its `dist` form). L §5.16, §7.1.
    fn at_step(
        &mut self,
        m: &Reality,
        known: Known,
        step: Option<&Step>,
        env: &Env,
        ctx: Ctx,
    ) -> Result<Result<Known, Hole>, Stop> {
        let Some(step) = step else {
            return Ok(Ok(known));
        };
        let read = self.step_in(m, step, &known.unit, env, ctx)?;
        Ok(read.map(|_| known))
    }

    /// `cdf(discrete(w for k in I), y)`, the weights of the keys up to y in index order as a
    /// share of all, and its `pmf`, the weight of y itself (refcore's `cdf_key`, `pmf_key`).
    /// L §5.16.
    ///
    /// # Errors
    ///
    /// `RUN-PARAM discrete parameter w = [...] is invalid` for a weight below 0 or weights
    /// that sum to 0; `RUN-KEY` for a point outside the index.
    fn share_call(
        &mut self,
        m: &Reality,
        (f, dist): (&DistFn, &Dist),
        env: &Env,
        ctx: Ctx,
    ) -> Result<Result<RealCall, Hole>, Stop> {
        let domain = &domain_of(m, dist)?;
        let weights = self.weights(m, (dist, domain), env, ctx)?;
        let name = fn_word(f.func);
        let y = self.ev(m, &f.at, env, ctx)?;
        if y == Value::None {
            return Err(none_here(m, &f.at, env, name));
        }
        let weights = match (weights, y.as_hole()) {
            (Ok(weights), None) => weights,
            (weights, y) => return hole_of_two(weights.as_ref().err(), y).map(Err),
        };
        // a key or a year written there is the index's key of that text (L §2.5)
        let written = if let Value::Word(word) = &y {
            Some(Lit::Key(word.clone()))
        } else {
            year_literal(&f.at, &y)?
        };
        let y = match written {
            Some(lit) => literal_key(m, &lit, domain)?
                .as_ref()
                .map_or(y, Value::of_key),
            None => y,
        };
        let y = to_key(m, name, &y, domain)?;
        let last = place(m, domain, &y)?;
        let (mut counted, mut others) = (Vec::new(), Vec::new());
        for (key, w) in weights {
            let at = place(m, domain, &key)?;
            if at == last || (f.func == DistFnKind::Cdf && at < last) {
                counted.push(w);
            } else {
                others.push(w);
            }
        }
        let function = Function::Share {
            counted: counted.len(),
            weights: counted.into_iter().chain(others).collect(),
        };
        let unit = Unit::one();
        Ok(Ok(RealCall { function, unit }))
    }

    /// `quantile(discrete(w for k in I), q)`: the first key in index order at which the weights so
    /// far are q of all or more (refcore's `quantile`, its `discrete`). L §5.16.
    ///
    /// # Errors
    ///
    /// The weights' refusals; `RUN-DOMAIN` for a level with no quantile.
    fn key_reaching(
        &mut self,
        m: &Reality,
        (dist, level): (&Dist, &Expr),
        env: &Env,
        ctx: Ctx,
    ) -> Result<Value, Stop> {
        let domain = &domain_of(m, dist)?;
        let weights = self.weights(m, (dist, domain), env, ctx)?;
        let level = self.number(m, level, LEVEL, env, ctx)?;
        if let Ok((q, _)) = &level {
            level_with_a_quantile(dist.func, None, &q.q)?;
        }
        let (weights, (q, _)) = match (weights, level) {
            (Ok(weights), Ok(level)) => (weights, level),
            (weights, level) => {
                return hole_of_two(weights.as_ref().err(), level.as_ref().err()).map(Value::Hole);
            }
        };
        let mut all = Num::zero();
        let mut placed = Vec::with_capacity(weights.len());
        for (key, w) in weights {
            all = all.checked_add(&w.q).map_err(num_stop)?;
            placed.push((place(m, domain, &key)?, key, w.q));
        }
        placed.sort_by_key(|(at, _, _)| *at);
        let need = q.q.checked_mul(&all).map_err(num_stop)?;
        let mut so_far = Num::zero();
        for (_, key, w) in &placed {
            so_far = so_far.checked_add(w).map_err(num_stop)?;
            if so_far.compare(&need).map_err(num_stop)? != Ordering::Less {
                return Ok(Value::of_key(key));
            }
        }
        Err(invariant("weights that don't reach their own sum"))
    }

    /// The keys a `discrete` is over with their weights, valid ones, or the hole of a key's
    /// `where` or weight (refcore's `m_e_dist`, its `discrete`). L §5.16, §5.11.
    fn weights(
        &mut self,
        m: &Reality,
        (dist, domain): (&Dist, &Domain),
        env: &Env,
        ctx: Ctx,
    ) -> Result<Result<Vec<(KeyVal, Approx)>, Hole>, Stop> {
        let (Some(bind), Some(term)) = (&dist.bind, &dist.term) else {
            return Err(invariant("a discrete with no binding"));
        };
        let binds = core::slice::from_ref(bind);
        let members = match self.members(m, binds, env, ctx, Brings::ToReader)? {
            Err(hole) => return Ok(Err(hole)),
            Ok(members) => members,
        };
        let mut out = Vec::with_capacity(members.len());
        let mut holes: Vec<Hole> = Vec::new();
        for member in &members {
            holes.extend(member.unknown.clone());
            match self.number(m, term, "discrete", &member.env, ctx)? {
                Err(hole) => holes.push(hole),
                Ok((w, _)) => {
                    let bound = member.env.get(&bind.var).map(|var| &var.value);
                    let bound = bound.ok_or_else(|| invariant("a discrete's variable unbound"))?;
                    out.push((to_key(m, "discrete", bound, domain)?, w));
                }
            }
        }
        let read: Vec<Option<&Hole>> = holes.iter().map(Some).collect();
        if let Some(hole) = spread(&read) {
            return Ok(Err(hole));
        }
        let mut sum = Num::zero();
        for (_, w) in &out {
            sum = sum.checked_add(&w.q).map_err(num_stop)?;
        }
        let below = out.iter().any(|(_, w)| w.q.is_negative());
        if below || sum.is_zero() {
            let mut texts = Vec::with_capacity(out.len());
            for (_, w) in &out {
                texts.push(w.q.to_text().map_err(num_stop)?);
            }
            let why = format!("discrete parameter w = [{}] is invalid", texts.join(", "));
            return Err(refuse(Run::Param, why));
        }
        Ok(Ok(out))
    }

    /// The number `e` gives to `what`, with its unit, or its hole. L §5.16, §8.
    ///
    /// # Errors
    ///
    /// `RUN-NONE <x> is none here: <what>`; `LOAD-UNIT <what>: <v> is not a number`.
    pub(super) fn number(
        &mut self,
        m: &Reality,
        e: &Expr,
        what: &str,
        env: &Env,
        ctx: Ctx,
    ) -> Result<Read, Stop> {
        let v = self.ev(m, e, env, ctx)?;
        if let Value::Hole(hole) = v {
            return Ok(Err(hole));
        }
        if v == Value::None {
            return Err(none_here(m, e, env, what));
        }
        let Some(x) = operand(m, &v)? else {
            let shown = v.text(m).map_err(num_stop)?;
            let why = format!("{what}: {shown} is not a number");
            return Err(refuse_load(Load::Unit, why));
        };
        let unit = x.unit(m)?;
        Ok(Ok((x.value, unit)))
    }
}

/// The exact value of a function that needs no `to u`, or the hole it is. L §7.3.
///
/// # Errors
///
/// `RUN-DOMAIN <what> needs to u` for a value that isn't exact.
fn unstepped(made: Result<RealCall, Hole>, what: &str) -> Result<Value, Stop> {
    let made = match made {
        Err(hole) => return Ok(Value::Hole(hole)),
        Ok(made) => made,
    };
    let real = made.function.real();
    let real = real.map_err(|error| outside(&made.function, error))?;
    match made.function.exact(&real).map_err(num_stop)? {
        Some(value) => Ok(real_value(value, made.unit)),
        None => Err(needs_step(what)),
    }
}

/// The hole of two operands of which one is a hole, their questions in the order read. L §8.1.
pub(super) fn hole_of_two(one: Option<&Hole>, other: Option<&Hole>) -> Result<Hole, Stop> {
    spread(&[one, other]).ok_or_else(|| invariant("no hole of the two"))
}

/// Refuses a quantile's level `q` that has none, by its distribution's name and the level: no
/// value is the smallest where it isn't above 0 and at most 1, and at 1 an unbounded support has
/// none (refcore's `_qcheck`). L §5.16, §8.4 (`RUN-DOMAIN`).
fn level_with_a_quantile(kind: DistKind, family: Option<Family>, q: &Num) -> Result<(), Stop> {
    let name = dist_word(kind);
    let why = match NoQuantile::of(family, q).map_err(num_stop)? {
        None => return Ok(()),
        Some(NoQuantile::NoSmallest) => {
            let q = q.to_text().map_err(num_stop)?;
            format!("quantile of {name} at {q}: no smallest value with cdf at least {q}")
        }
        Some(NoQuantile::Unbounded) => {
            format!("quantile of {name} at 1: its support is unbounded")
        }
    };
    Err(refuse(Run::Domain, why))
}

/// `quantile of <function>`, as a refusal names a written distribution's. L §8.4.
pub(super) fn quantile_word(query: &Query) -> String {
    if let Expr::Dist(dist) = stated(&query.arg).0 {
        return format!("quantile of {}", dist_word(dist.func));
    }
    "quantile".to_owned()
}

/// The index a `discrete` is over, as a domain. L §5.16.
fn domain_of(m: &Reality, dist: &Dist) -> Result<Domain, Stop> {
    let domain = dist.bind.as_ref().and_then(|bind| bind_domain(m, bind));
    domain.ok_or_else(|| invariant("a discrete with no domain"))
}

/// A written distribution and the step stated with it, their brackets taken off. L §5.16.
pub(super) fn stated(e: &Expr) -> (&Expr, Option<&Step>) {
    let inner = unbracketed(e);
    if let Expr::To(x, u) = inner {
        return (unbracketed(x), Some(u.as_ref()));
    }
    (inner, None)
}

/// The family of a written distribution. L §5.16.
fn family_of(kind: DistKind) -> Result<Family, Stop> {
    Ok(match kind {
        DistKind::Normal => Family::Normal,
        DistKind::Lognormal => Family::Lognormal,
        DistKind::Exponential => Family::Exponential,
        DistKind::Gamma => Family::Gamma,
        DistKind::Uniform => Family::Uniform,
        DistKind::Poisson => Family::Poisson,
        DistKind::Binomial => Family::Binomial,
        DistKind::Negbin => Family::Negbin,
        DistKind::Discrete => return Err(invariant("a discrete taken by its parameters")),
    })
}

/// The unit of a distribution's values: a normal's and a uniform's the first of their known
/// parameters' that is one, a gamma's its scale's, an exponential's its rate's inverse; the
/// others are counts or plain numbers. L §5.16.
fn unit_of(family: Family, params: &[Read]) -> Result<Unit, Stop> {
    match (family, params) {
        (Family::Normal | Family::Uniform, _) => Ok(first_unit(params)),
        (Family::Gamma, [_, scale @ ..]) => Ok(first_unit(scale)),
        (Family::Exponential, _) => first_unit(params).inv().map_err(num_stop),
        (
            Family::Gamma | Family::Lognormal | Family::Poisson | Family::Binomial | Family::Negbin,
            _,
        ) => Ok(Unit::one()),
    }
}

/// The first unit other than a plain number's among the known ones of `params`, a plain
/// number's where there is none. L §5.15, §5.16.
pub(super) fn first_unit(params: &[Read]) -> Unit {
    for (_, unit) in params.iter().flatten() {
        if !unit.is_one() {
            return unit.clone();
        }
    }
    Unit::one()
}

/// The unit parameter `at` takes in a distribution of unit `unit`. L §5.16.
fn takes(family: Family, at: usize, unit: &Unit) -> Result<Unit, Stop> {
    match (family, at) {
        (Family::Normal | Family::Uniform, _) | (Family::Gamma, 1) => Ok(unit.clone()),
        (Family::Exponential, _) => unit.inv().map_err(num_stop),
        (
            Family::Gamma | Family::Lognormal | Family::Poisson | Family::Binomial | Family::Negbin,
            _,
        ) => Ok(Unit::one()),
    }
}

/// The parameters read so far, each in the unit it takes in a distribution of unit `unit`,
/// none for a hole. L §5.16.
fn in_units(
    (family, name): (Family, &str),
    reads: &[Read],
    unit: &Unit,
) -> Result<Vec<Option<Approx>>, Stop> {
    let mut params = Vec::with_capacity(reads.len());
    for (at, read) in reads.iter().enumerate() {
        params.push(match read {
            Err(_) => None,
            Ok((v, own)) => {
                let to = takes(family, at, unit)?;
                Some(in_unit(name, v.clone(), own, &to)?)
            }
        });
    }
    Ok(params)
}

/// Refuses the first of the parameters read so far that is invalid. L §5.16, §8.4.
///
/// # Errors
///
/// `RUN-PARAM <function> parameter <name> = <v> is invalid`.
fn valid((family, name): (Family, &str), params: &[Option<Approx>]) -> Result<(), Stop> {
    let mut values = Vec::with_capacity(params.len());
    for param in params {
        values.push(param.as_ref().map(|v| v.q.clone()));
    }
    let Some((at, param)) = family.invalid(&values).map_err(num_stop)? else {
        return Ok(());
    };
    let v = values.get(at).and_then(Option::as_ref);
    let v = v.ok_or_else(|| invariant("an invalid parameter that isn't known"))?;
    let v = v.to_text().map_err(num_stop)?;
    let why = format!("{name} parameter {param} = {v} is invalid");
    Err(refuse(Run::Param, why))
}

/// `v` of unit `own` as a number of the unit `to`; a plain one as it is (refcore's `inu`).
/// L §5.16, §3.2.
///
/// # Errors
///
/// `LOAD-UNIT <what>: <unit> is not of unit <unit>`, which load refuses first.
pub(super) fn in_unit(what: &str, v: Approx, own: &Unit, to: &Unit) -> Result<Approx, Stop> {
    if own.is_one() || own == to {
        return Ok(v);
    }
    let Some(factor) = own.conv(to).map_err(num_stop)? else {
        let why = format!("{what}: {} is not of unit {}", own.text(), to.text());
        return Err(refuse_load(Load::Unit, why));
    };
    v.scaled(&factor).map_err(num_stop)
}

/// A key's place in its index. L §5.16 (`discrete`, in index order).
fn place(m: &Reality, domain: &Domain, key: &KeyVal) -> Result<usize, Stop> {
    let Domain::Index(index) = domain else {
        return Err(invariant("a discrete over what is no index"));
    };
    let ix = m.indexes.get(index);
    let ix = ix.ok_or_else(|| invariant("a discrete over an index load didn't build"))?;
    ix.pos(key)
        .ok_or_else(|| refuse(Run::Key, format!("{} is outside {}", key.text(), ix.id)))
}

#[cfg(test)]
mod tests {
    use crate::api::{Asks, Files, Given, Request, run};

    /// Distributions at inputs, exact and ≈, known, missing and none (L §5.16).
    const DISTS: &str = r#"model dists
  tally 2
  on 2026-06-30
  start 2026-01-01
  end 2026-12-31

source s "probe"
unit PLN: currency minor 0.01
unit hour "an hour"
index ks = [k1, k2, k3]
index ys = year 2024..2026

input nought: num
input one: num
input two: num
input neg: num
input lost: num
input amt: money PLN
input time: num hour
input w[k in ks]: num
input v[y in ys]: num

band top(v: num): num

def e: num = exp(one) to 1 at reader
def near[k in ks]: num = exp(w[k]) to 1 at reader

ask q: ASK law 2026-06-30 orient lower

version v1
  cite s
  governs always
  known 2026-01-01
  nought = 0 "s"
  one = 1 "s"
  two = 2 "s"
  neg = -1 "s"
  lost = ?"how much is lost?" "s"
  top: [0, inf) = v "s"
  amt = 2 PLN "s"
  time = 2 hour "s"
  w[k1] = 1 "s"
  w[k2] = 0 "s"
  w[k3] = 3 "s"
  v[2024] = 1 "s"
  v[2025] = 2 "s"
  v[2026] = 5 "s"
"#;

    /// The first line an ask prints.
    fn first_line(what: &str) -> String {
        let given = vec![Given {
            path: "dists.tally".to_owned(),
            bytes: Some(DISTS.replace("ASK", what).into_bytes()),
        }];
        let ran = run(Files::new(given), &Request::new(Asks::Every)).expect("an answer");
        ran.lines().first().expect("a line").clone()
    }

    /// Each ask of `rows` prints its line first.
    fn all_print(rows: &[(&str, &str)]) {
        for (what, line) in rows {
            assert_eq!(first_line(what), format!("q: {line}"), "{what}");
        }
    }

    #[test]
    fn a_year_that_is_no_key_of_the_index_is_refused_at_load() {
        // L §2.1, §2.5 Keys: a four-digit literal is a year where the index is of years, a
        // key of it or not; an index of names holds no year
        let share = |at: &str, over: &str| format!("cdf(discrete({over}), {at})");
        let years = "v[y] for y in ys";
        let rows = [
            (share("2030", years), "2030 is not a key of ys"),
            (
                share("if one > two then 2030 else 2025", years),
                "2030 is not a key of ys",
            ),
            (
                share("2025", "w[k] for k in ks"),
                "the point of cdf is year4, not a key of ks",
            ),
        ];
        for (what, why) in rows {
            let refused = format!("refused: LOAD-KEY {why} (dists.tally:28)");
            assert_eq!(first_line(&what), refused, "{what}");
        }
        assert_eq!(
            first_line(&share("(if one > two then 2026 else 2025)", years)),
            "q: 0.375",
            "an if's arms"
        );
    }

    #[test]
    fn a_share_of_an_index_s_weights() {
        // L §5.16 `discrete`: in index order; a key and a year as they are written, and a key a
        // call gives. §7.3: e and e^3 to 1 are 3 and 20, each ± ½, and e^0 is 1, so the share
        // 1/24 lies between 1/25 and 1/23
        all_print(&[
            (
                "cdf(discrete(w[k] for k in ks), k2), pmf(discrete(w[k] for k in ks), argmax(w[k] for k in ks))",
                "(0.25, 0.75)",
            ),
            (
                "cdf(discrete(v[y] for y in ys), 2025), pmf(discrete(v[y] for y in ys), 2026)",
                "(0.375, 0.625)",
            ),
            (
                "pmf(discrete(near[k] for k in ks), k2)",
                "≈ 1/24 (0.0416666666666667) ± 0.0019",
            ),
            (
                "pmf(discrete(w[k] - 1 for k in ks), k1)",
                "refused: RUN-PARAM discrete parameter w = [0, -1, 2] is invalid",
            ),
            (
                "pmf(discrete(w[k] - w[k] for k in ks), k1)",
                "refused: RUN-PARAM discrete parameter w = [0, 0, 0] is invalid",
            ),
        ]);
    }

    #[test]
    fn a_parameter_or_a_point_that_gives_no_value() {
        // L §5.16, §8, §8.4: an invalid parameter and a none before a hole
        let hole = "?\"how much is lost?\" (lost)";
        all_print(&[
            ("cdf(normal(lost, one), one) to 0.1", hole),
            ("cdf(normal(one, one), lost) to 0.1", hole),
            (
                "cdf(normal(lost, neg), one) to 0.1",
                "refused: RUN-PARAM normal parameter s = -1 is invalid",
            ),
            (
                "pmf(poisson(lost), band_hi(top, one)) to 0.1",
                "refused: RUN-NONE band_hi(top, one) is none here: pmf",
            ),
            (
                "cdf(uniform(nought, band_hi(top, one)), one)",
                "refused: RUN-NONE band_hi(top, one) is none here: uniform",
            ),
        ]);
    }

    #[test]
    fn a_check_on_one_operand_beside_a_hole() {
        // L §8, What an operation decides: made once that operand is known, whatever the others
        // are: a level, and the sum of a score's weights, which needs every weight and no value
        let hole = "?\"how much is lost?\" (lost)";
        let none_under = "no smallest value with cdf at least";
        all_print(&[
            (
                "quantile(normal(one, lost), nought) to 0.1",
                &format!("refused: RUN-DOMAIN quantile of normal at 0: {none_under} 0"),
            ),
            (
                "quantile(poisson(lost), one)",
                "refused: RUN-DOMAIN quantile of poisson at 1: its support is unbounded",
            ),
            (
                "quantile(discrete((if w[k] > one then lost else w[k]) for k in ks), two)",
                &format!("refused: RUN-DOMAIN quantile of discrete at 2: {none_under} 2"),
            ),
            ("quantile(binomial(lost, one), one)", hole),
            ("quantile(normal(one, lost), one / two) to 0.1", hole),
            (
                "quantile(normal(one, neg), lost) to 0.1",
                "refused: RUN-PARAM normal parameter s = -1 is invalid",
            ),
            (
                "crps((if w[k] > one then lost else w[k]) weight w[k] - w[k] for k in ks, one)",
                "refused: RUN-DIV division by zero: crps weights that sum to 0",
            ),
            (
                "crps(w[k] weight (if w[k] > one then lost else nought) for k in ks, one)",
                hole,
            ),
            (
                "crps(w[k] weight w[k] - w[k] for k in ks where w[k] < lost, one)",
                hole,
            ),
        ]);
    }

    #[test]
    fn a_step_known_to_be_bad_is_refused_beside_a_hole() {
        // L §8 What an operation decides, whose list names a step (#268 item 33)
        let bad = "refused: RUN-DOMAIN to 0: a step that is not positive";
        let hole = "?\"how much is lost?\" (lost)";
        all_print(&[
            ("exp(lost) to nought", bad),
            ("pow(one, lost) to nought", bad),
            ("cdf(normal(one, lost), two) to nought", bad),
            ("cdf(normal(one, lost) to nought, two) to 0.1", bad),
            ("quantile(normal(one, lost), one / two) to nought", bad),
            ("crps(normal(one, lost), two) to nought", bad),
            ("cdf(normal(one, two), lost) to nought", bad),
            (
                "exp(lost) to one / nought",
                "refused: RUN-DIV division by zero",
            ),
            // nothing is known to be bad
            ("exp(lost) to one", hole),
            ("exp(lost) to lost", hole),
            ("exp(lost) to 0.1", hole),
            ("cdf(normal(one, lost) to two, two) to 0.1", hole),
        ]);
    }

    #[test]
    fn a_far_tail_and_the_edge_of_a_coarse_step() {
        // L §7.3: 1 less a tail, against half of a step just under 2. The tails: 7.6e-24 of
        // Φ(10); e^−64 = 1.6e-28 of a gamma of shape 1; e^−1 / 24! × 1.04 = 6.2e-25 of 24
        // arrivals or more at a mean of 1. The halves: 1 less 1e-25, 1e-23, 5e-29, 1e-26
        let ten = "two * two * two + two";
        let phi = |step: &str| format!("cdf(normal(nought, one), {ten}) to {step}");
        let gamma = "cdf(gamma(one, one), two * two * two * two * two * two) to 1.9999999999999999999999999999";
        let arrivals = "cdf(poisson(one), two * two * two * two + two * two + two + one) to 1.99999999999999999999999998";
        all_print(&[
            (&phi("1.9999999999999999999999998"), "≈ 0 ± 1"),
            (
                &phi("1.99999999999999999999998"),
                "≈ 1.99999999999999999999998 (2) ± 1",
            ),
            (gamma, "≈ 0 ± 1"),
            (arrivals, "≈ 0 ± 1"),
        ]);
    }

    #[test]
    fn a_density_is_per_unit_of_its_values() {
        // L §5.16, §3.2: 1/2 over [0, 2 PLN], none past it, and a plain ≈ point's
        all_print(&[
            (
                "pdf(uniform(amt - amt, amt), amt), pdf(uniform(amt - amt, amt), amt + amt)",
                "(0.5 1/PLN, 0 1/PLN)",
            ),
            ("cdf(uniform(time - time, time), time / two)", "0.5"),
            ("cdf(uniform(neg, e), one)", "≈ 0.5 ± 0.072"),
        ]);
    }
}
