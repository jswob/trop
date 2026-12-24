//! `crps`: the forecast read first, a written normal or a sample's members with their weights,
//! then the outcome; `num/score.rs` computes it.
//! Spec: L §5.15 (`crps` of a normal forecast, of a sample, of a weighted one), §5.11 (over no
//! keys `RUN-EMPTY`), §7.3 (a normal's to a step, a sample's exact), §8, §8.1 and §8.4 (the
//! forecast's refusals before the outcome's, either before a hole).
//! Twin: engine/tools/refcore/eval2.py (`m_e_crps`), which reads the outcome first (#268
//! item 15).
//! Invariants: every member is read, though one is a hole; a sample's values stand in one unit,
//! the score's; `crps` of a random value over paths isn't built (M7).

use super::aggregate::Brings;
use super::dists::{Read, WeightsRead, first_unit, hole_of_two, in_unit, stated};
use super::state::{Ctx, Engine, Env, invariant, num_stop, refuse};
use super::trans::{RealCall, needs_step, real_value};
use crate::base::Run;
use crate::hole::{Hole, spread};
use crate::model::{Reality, Unit, Value};
use crate::num::{Approx, Num, Reading, crps};
use crate::syntax::{Bind, Crps, Expr, Stop};

/// The built-in's name, as its refusals give it. L §8.4.
pub(super) const CRPS: &str = "crps";

/// A sample as it was read: each member's weight and value, in one unit.
struct Sample {
    /// The weight, 1 where none is stated, and the value of each member.
    members: Vec<(Approx, Approx)>,
    /// The values' unit.
    unit: Unit,
}

impl Engine {
    /// `crps(…)` with no `to u`: a sample's exact value (refcore's `m_e_crps`). Load refuses a
    /// normal forecast's. L §5.15.
    ///
    /// # Errors
    ///
    /// The refusals of the forecast, then of the outcome; `NotBuilt` for a random value's.
    pub(super) fn score(
        &mut self,
        m: &Reality,
        c: &Crps,
        env: &Env,
        ctx: Ctx,
    ) -> Result<Value, Stop> {
        let Some(bind) = &c.bind else {
            return match self.score_call(m, c, env, ctx)? {
                Err(hole) => Ok(Value::Hole(hole)),
                Ok(_) => Err(needs_step(CRPS)),
            };
        };
        let sample = self.sample(m, (c, bind), env, ctx)?;
        let outcome = self.number(m, &c.outcome, CRPS, env, ctx)?;
        let (sample, (y, own)) = match (sample, outcome) {
            (Ok(sample), Ok(outcome)) => (sample, outcome),
            (sample, outcome) => {
                return hole_of_two(sample.as_ref().err(), outcome.as_ref().err()).map(Value::Hole);
            }
        };
        let y = in_unit(CRPS, y, &own, &sample.unit)?;
        let value = crps(&sample.members, &y).map_err(num_stop)?;
        Ok(real_value(value, sample.unit))
    }

    /// The function `crps(normal(m, s), y)` is at its known forecast and outcome, or the hole
    /// of the two. L §5.15, §8.
    ///
    /// # Errors
    ///
    /// The refusals of the parameters and of the outcome; `NotBuilt` for a random value's.
    pub(super) fn score_call(
        &mut self,
        m: &Reality,
        c: &Crps,
        env: &Env,
        ctx: Ctx,
    ) -> Result<Result<RealCall, Hole>, Stop> {
        let (Expr::Dist(dist), step) = stated(&c.forecast) else {
            return Err(Stop::NotBuilt("`crps` of a random value over paths"));
        };
        let at = (&c.outcome, CRPS);
        self.law_call(m, (dist, step), Reading::Crps, at, (env, ctx))
    }

    /// The sample `c`'s forecast is over `bind`, or the hole of its members: in binding order
    /// each one's `where`, its value and its weight. L §5.15, §5.11, §8.
    ///
    /// # Errors
    ///
    /// `RUN-EMPTY crps over no keys`; `RUN-WEIGHTS` for a weight below 0 or a sum of 0.
    fn sample(
        &mut self,
        m: &Reality,
        (c, bind): (&Crps, &Bind),
        env: &Env,
        ctx: Ctx,
    ) -> Result<Result<Sample, Hole>, Stop> {
        let binds = core::slice::from_ref(bind);
        let bound = match self.members(m, binds, env, ctx, Brings::ToReader)? {
            Err(hole) => return Ok(Err(hole)),
            Ok(bound) => bound,
        };
        if bound.is_empty() {
            return Err(refuse(Run::Empty, format!("{CRPS} over no keys")));
        }
        let mut values: Vec<Read> = Vec::with_capacity(bound.len());
        let mut weights: Vec<Approx> = Vec::with_capacity(bound.len());
        let mut holes: Vec<Hole> = Vec::new();
        let mut weighed = WeightsRead::default();
        for member in &bound {
            holes.extend(member.unknown.clone());
            let value = self.number(m, &c.forecast, CRPS, &member.env, ctx);
            if weighed.outranks(value.as_ref().err()) {
                break;
            }
            let value = value?;
            holes.extend(value.as_ref().err().cloned());
            values.push(value);
            let Some(weight) = &c.weight else {
                weights.push(Approx::exact(Num::int(1)));
                continue;
            };
            let read = self.number(m, weight, CRPS, &member.env, ctx);
            if weighed.outranks(read.as_ref().err()) {
                break;
            }
            match read? {
                Ok((w, _)) => {
                    weighed.add(Some(&w.q), member.unknown.as_ref());
                    weights.push(w);
                }
                Err(hole) => {
                    weighed.add(None, None);
                    holes.push(hole);
                }
            }
        }
        if c.weight.is_some()
            && let Some(texts) = weighed.invalid()?
        {
            let why = format!("{CRPS} weights [{texts}] are negative or sum to 0");
            return Err(refuse(Run::Weights, why));
        }
        let read: Vec<Option<&Hole>> = holes.iter().map(Some).collect();
        if let Some(hole) = spread(&read) {
            return Ok(Err(hole));
        }
        let unit = first_unit(&values);
        let mut members = Vec::with_capacity(values.len());
        for (value, w) in values.into_iter().zip(weights) {
            let (x, own) = value.map_err(|_| invariant("a sample's hole not spread"))?;
            members.push((w, in_unit(CRPS, x, &own, &unit)?));
        }
        Ok(Ok(Sample { members, unit }))
    }
}
