//! The error bound of a number that rests on rounded transcendentals: the interval that holds its true real value, run through exact arithmetic and through L §7.3's functions.
//! Spec: L §7.3 (the error bound: each rounded value r widened to [r − u/2, r + u/2]; interval
//! arithmetic over the expression as written; a transcendental of an interval takes the hull of
//! its exact values over it, then its own ± u/2; two significant digits, rounded up), §7.1 (the
//! 4 096-digit cap is a value's, never an interval's end's).
//! Twin: engine/tools/refcore/evaluate.py (`enc_arith`, `enc_neg`, `enc_abs`, `enc_pow`,
//! `extreme`), eval2.py (`m_corner_hull`, `m_round_real`), values.py (`bound_of`, `fmt_bound`).
//! Invariants: a value's interval holds its true real value, or is unbounded, which every later
//! operation keeps; the ends are rationals the digit cap doesn't reach, every one held by one
//! function ([`Ends::kept`], pick P25); a value that rests on no rounded transcendental carries
//! none; an end is a function of the text alone, never of the precision a rounding was decided
//! at (#268 items 4, 5, 22).

use super::big::{Big, BigRat, Side};
use super::enclose::level;
use super::hull::{Family, Law, Reading};
use super::rational::{Num, NumError};
use super::real::{CAP_BITS, Place, Real, is_longer, size_order, two_to};
use super::series::{Budget, work_of};
use super::text::two_digits_up;
use core::cmp::Ordering;

/// The bits a hull's end is finer than the step of its `to` (pick P12, #268 item 22).
const FINER_BITS: u32 = 64;
/// The leading bits first tried for an end that isn't held exactly (pick P29); four times as
/// many are tried next, while its rounding isn't fine enough ([`Ends::around`]). An end costs a
/// logarithm and an exponential to 64 bits more, some microseconds at these. L §7.3.
const FEWEST_BITS: u32 = 128;
/// The most leading bits such an end takes (pick P25): more than the 13 607 that tell 10^−4 096
/// of a number, the finest step a value under the digit cap can be stated at, by over 2 700. An
/// end costs about 0.1 s at these. L §7.1, §7.3.
const LEADING_BITS: u32 = 16_384;
/// How far under the square of the interval's width an end's rounding is, in bits, both as parts
/// of the values' size (pick P29). The width alone isn't enough: (1 − ε)^k is 1 − kε but for
/// about (kε)² / 2, so a bound can stand that near a number of two digits, 5e-22 say, and a
/// rounding over it would print 5.1e-22. L §7.3.
const SPARE_BITS: u32 = 32;
/// The most decimal places a step is taken at. A finer 10^−N rounds every value as this one
/// does: a decimal under the digit cap has at most 13 606 places, and what isn't one is past
/// the cap, or undecided at [`CAP_BITS`] bits. L §7.1, §7.3.
const MOST_PLACES: u32 = 65_536;
/// The most bits either part of an end's fraction has where the end is held exactly (pick P25,
/// #268 item 5). The ends of the finest step, u = 10^−65 536 on the grid u / 2^64, have
/// 217 770 under the line. L §7.3.
const LONGEST_END: u32 = 262_144;

/// The interval that holds a number's true real value, or none that does. L §7.3.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bound(Option<Ends>);

/// The step u of a `to u`, a `solve`'s too, above 0 where it rounds: a rational the digit cap
/// doesn't reach, for no value stands at it (L §7.1; picks P17, P23, #268 item 25). L §7.1
/// precision steps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Precision(BigRat);

/// An interval's two ends, the low one first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Ends {
    /// The low end.
    pub(super) lo: BigRat,
    /// The high end.
    pub(super) hi: BigRat,
}

/// A value and the interval that holds its true real value, none for one that is exact. L §7.3.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Approx {
    /// The value, exact arithmetic on the rounded results.
    pub q: Num,
    /// Its bound.
    pub bound: Option<Box<Bound>>,
}

/// Which extreme `min` or `max` takes. L §5.11.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Extreme {
    /// `min`.
    Least,
    /// `max`.
    Greatest,
}

/// A function of L §7.3, §3.3 or §5.16 at its arguments, each a value with its bound.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Function {
    /// `exp(x)`.
    Exp(Approx),
    /// `ln(x)`.
    Ln(Approx),
    /// `sqrt(x)`.
    Sqrt(Approx),
    /// `base^power`: `pow`, `factor`.
    Power {
        /// The base.
        base: Approx,
        /// The power.
        power: Approx,
    },
    /// `of` × (`base^power` − 1): `accrue` on a principal, `periodic` on 1.
    Growth {
        /// The principal.
        of: Approx,
        /// The base.
        base: Approx,
        /// The power.
        power: Approx,
    },
    /// A value exact arithmetic gives: the rate built-ins under `simple`.
    Exact(Approx),
    /// A `cdf`, `pdf` or `pmf` of a family of the closed list.
    Law {
        /// Which function of which family.
        law: Law,
        /// The parameters in the order written, valid ones, then the point.
        args: Vec<Approx>,
    },
    /// A `cdf` or `pmf` of `discrete`: the share some of its weights are of all.
    Share {
        /// The weights, the ones counted first: none below 0, and not all 0.
        weights: Vec<Approx>,
        /// How many are counted.
        counted: usize,
    },
}

impl Precision {
    /// The step `u`. L §7.1.
    #[must_use]
    pub fn of(u: &Num) -> Precision {
        Precision(u.to_big())
    }

    /// The step 10^−`places`, finer than any a value under the digit cap can state. L §7.2
    /// (`UNIT`), §7.1.
    ///
    /// # Errors
    ///
    /// A number error of the kernel's own.
    pub fn tenth(places: u32) -> Result<Precision, NumError> {
        let ten = BigRat::from_reduced_i128(10, 1);
        Ok(Precision(ten.power(places.min(MOST_PLACES))?.recip()?))
    }

    /// The step times `by`, what one of a lone step's unit is in the value's: 1/100 for a step
    /// of per cent. L §7.1.
    ///
    /// # Errors
    ///
    /// A number error of the kernel's own.
    pub fn times(&self, by: &Num) -> Result<Precision, NumError> {
        Ok(Precision(self.0.mul(&by.to_big())?))
    }

    /// It as a refusal names it, `0.01`. L §8.4.
    ///
    /// # Errors
    ///
    /// `NumError::Digits` for one no number holds.
    pub fn text(&self) -> Result<String, NumError> {
        Num::from_big(self.0.clone())?.to_text()
    }

    /// Whether `low` and `high` are a whole number of steps apart. L §5.18 (the grid lo + i·u).
    ///
    /// # Errors
    ///
    /// `NumError::Div` for a step of 0.
    pub fn divides(&self, low: &Num, high: &Num) -> Result<bool, NumError> {
        let steps = apart(low, high)?.mul(&self.0.recip()?)?;
        Ok(steps.denom() == &Big::from_u128(1))
    }

    /// Whether `high` is more than one step above `low`. L §5.18 step 2.
    ///
    /// # Errors
    ///
    /// A number error of the kernel's own.
    pub fn is_under(&self, low: &Num, high: &Num) -> Result<bool, NumError> {
        Ok(apart(low, high)?.compare(&self.0)? == Ordering::Greater)
    }

    /// The grid's point at the middle or next below it, low + u × ⌊(high − low) / 2u⌋.
    /// L §5.18 step 2.
    ///
    /// # Errors
    ///
    /// `NumError::Digits` for a point past the cap, for a value stands at it.
    pub fn middle(&self, low: &Num, high: &Num) -> Result<Num, NumError> {
        let twice = self.0.add(&self.0)?;
        let steps = apart(low, high)?.mul(&twice.recip()?)?;
        let whole = steps.numer().div_floor(steps.denom())?;
        let up = self.0.mul(&BigRat::integer(whole))?;
        Num::from_big(low.to_big().add(&up)?)
    }

    /// low + u / 2, the middle of the last step. L §5.18 step 3.
    ///
    /// # Errors
    ///
    /// `NumError::Digits` for a point past the cap.
    pub fn centre(&self, low: &Num) -> Result<Num, NumError> {
        Num::from_big(low.to_big().add(&self.half()?)?)
    }

    /// The step itself. L §7.1.
    pub(super) fn value(&self) -> &BigRat {
        &self.0
    }

    /// `steps` of it as the rounding of a number that isn't there itself, with its bound ± u/2.
    /// L §7.3.
    ///
    /// # Errors
    ///
    /// `NumError::Digits` for a value past the cap.
    pub(super) fn rounding(&self, steps: Big) -> Result<Approx, NumError> {
        let at = self.0.mul(&BigRat::integer(steps))?;
        let ends = Ends::point(at.clone()).widened(&self.half()?)?;
        Approx::bounded(Num::from_big(at)?, Some(ends))
    }

    /// Half of it. L §7.3.
    fn half(&self) -> Result<BigRat, NumError> {
        self.0.mul(&BigRat::from_reduced_i128(1, 2))
    }

    /// The grid a hull's ends stand on: the step / 2^64 (pick P12). L §7.3.
    fn grid(&self) -> Result<BigRat, NumError> {
        finer(&self.0, FINER_BITS)
    }
}

impl Bound {
    /// The bound of an interval, or of none. L §7.3.
    pub(super) fn of(ends: Option<Ends>) -> Bound {
        Bound(ends)
    }

    /// Its interval, none where it is unbounded. L §7.3.
    pub(super) fn ends(&self) -> Option<&Ends> {
        self.0.as_ref()
    }

    /// How far the true value can be from the value `q`, each times `scale`, in two significant
    /// digits rounded up, with the value's `unit` after them, `0.05 PLN`; `unbounded` where no
    /// interval holds it, and none where the distance is 0: `q` is the true value. L §7.3.
    ///
    /// # Errors
    ///
    /// A number error of the kernel's own: the cap is never met, whatever the bound's digits.
    pub fn text(&self, q: &Num, scale: &Num, unit: &str) -> Result<Option<String>, NumError> {
        let Some(ends) = &self.0 else {
            return Ok(Some("unbounded".to_owned()));
        };
        let q = q.to_big();
        let below = q.add(&ends.lo.neg()?)?;
        let above = ends.hi.add(&q.neg()?)?;
        let farthest = greater(below, above)?.mul(&scale.to_big())?;
        if farthest.numer().is_zero() || farthest.numer().is_negative() {
            return Ok(None);
        }
        Ok(Some(format!("{}{unit}", two_digits_up(&farthest)?)))
    }
}

impl Ends {
    /// The interval of one point. L §7.3.
    pub(super) fn point(q: BigRat) -> Ends {
        Ends {
            lo: q.clone(),
            hi: q,
        }
    }

    /// The hull of these points, none for no point. L §7.3.
    fn hull(points: &[BigRat]) -> Result<Option<Ends>, NumError> {
        let Some((first, rest)) = points.split_first() else {
            return Ok(None);
        };
        let mut ends = Ends::point(first.clone());
        for p in rest {
            ends = Ends {
                lo: lesser(ends.lo, p.clone())?,
                hi: greater(ends.hi, p.clone())?,
            };
        }
        Ok(Some(ends))
    }

    /// The hull of the two intervals. L §7.3.
    fn both(&self, o: &Ends) -> Result<Option<Ends>, NumError> {
        let points = [&self.lo, &self.hi, &o.lo, &o.hi].map(Clone::clone);
        Ends::hull(&points)
    }

    /// [lo − `by`, hi + `by`], `by` not below 0. L §7.3.
    fn widened(&self, by: &BigRat) -> Result<Ends, NumError> {
        Ok(Ends {
            lo: self.lo.add(&by.neg()?)?,
            hi: self.hi.add(by)?,
        })
    }

    /// Whether 0 lies in it, its ends included. L §7.3.
    fn holds_zero(&self) -> bool {
        let low = self.lo.numer();
        let high = self.hi.numer();
        (low.is_zero() || low.is_negative()) && !high.is_negative()
    }

    /// Whether `v` lies in it, its ends included. L §7.3.
    pub(super) fn holds(&self, v: &BigRat) -> Result<bool, NumError> {
        Ok(self.lo.compare(v)? != Ordering::Greater && v.compare(&self.hi)? != Ordering::Greater)
    }

    /// The one point it is, if it is one. L §7.3.
    pub(super) fn as_point(&self) -> Option<&BigRat> {
        (self.lo == self.hi).then_some(&self.lo)
    }

    /// The two ends, or the one point it is: nothing is worked out twice at one number. L §7.3.
    fn points(&self) -> Vec<&BigRat> {
        match self.as_point() {
            Some(point) => vec![point],
            None => vec![&self.lo, &self.hi],
        }
    }

    /// The sums of a value of each. L §7.3.
    pub(super) fn plus(&self, o: &Ends) -> Result<Option<Ends>, NumError> {
        Ok(Some(Ends {
            lo: self.lo.add(&o.lo)?,
            hi: self.hi.add(&o.hi)?,
        }))
    }

    /// The products of a value of each: at the ends' four. L §7.3.
    pub(super) fn times(&self, o: &Ends) -> Result<Option<Ends>, NumError> {
        let mut products = Vec::with_capacity(4);
        for x in self.points() {
            for y in o.points() {
                products.push(x.mul(y)?);
            }
        }
        Ends::hull(&products)
    }

    /// The quotients of a value of each; none where the divisor may be 0, for there the
    /// operation has no value. L §7.3.
    pub(super) fn over(&self, o: &Ends) -> Result<Option<Ends>, NumError> {
        if o.holds_zero() {
            return Ok(None);
        }
        self.times(&Ends {
            lo: o.hi.recip()?,
            hi: o.lo.recip()?,
        })
    }

    /// The negations. L §7.3.
    pub(super) fn negated(&self) -> Result<Ends, NumError> {
        Ok(Ends {
            lo: self.hi.neg()?,
            hi: self.lo.neg()?,
        })
    }

    /// The sizes, 0 the least where it lies inside. L §7.3.
    fn sizes(&self) -> Result<Option<Ends>, NumError> {
        let mut points = Vec::with_capacity(3);
        for x in self.points() {
            points.push(if x.numer().is_negative() {
                x.neg()?
            } else {
                x.clone()
            });
        }
        if self.holds_zero() {
            points.push(zero());
        }
        Ends::hull(&points)
    }

    /// It as a value carries it, whatever made its ends; none where one isn't held. L §7.3 (pick
    /// P25).
    ///
    /// 1. An end past 2^[`CAP_BITS`] in size isn't held: the bound is unbounded.
    /// 2. One nearer to 0 than 2^−[`CAP_BITS`] is held as 0, or as ±2^−[`CAP_BITS`] where 0 is
    ///    inward.
    /// 3. Any other is held as it is while neither part of its fraction is past [`LONGEST_END`]
    ///    bits, and a longer one by its leading bits ([`Ends::around`]), so it is never 0 nor of
    ///    the other sign.
    fn kept(self) -> Result<Option<Ends>, NumError> {
        let ends = (
            in_range(self.lo, Side::Below)?,
            in_range(self.hi, Side::Above)?,
        );
        let (Some(lo), Some(hi)) = ends else {
            return Ok(None);
        };
        if is_longer(&lo, LONGEST_END) || is_longer(&hi, LONGEST_END) {
            let values = [Real::known(lo), Real::known(hi)];
            return Ends::around(&values, &mut Budget::whole());
        }
        Ok(Some(Ends { lo, hi }))
    }

    /// The hull of these values; none where one is certain to pass 2^[`CAP_BITS`]. One that
    /// isn't held exactly is rounded outward to the first of [`FEWEST_BITS`], four times as
    /// many, … [`LEADING_BITS`] leading bits whose rounding is at most 2^−[`SPARE_BITS`] × w² / m,
    /// w the hull's width and m the power of two over the value ([`Real::scale`]), or to the
    /// last; each is worked out no further than that, its work taken off `budget` first. L §7.3
    /// (picks P25, P29).
    fn around(values: &[Real], budget: &mut Budget) -> Result<Option<Ends>, NumError> {
        let mut held = Vec::with_capacity(values.len());
        let mut sized = Vec::with_capacity(values.len());
        for value in values {
            match value.place(LONGEST_END, budget)? {
                Place::Past => return Ok(None),
                Place::Between(lo, hi) => held.extend([lo, hi]),
                Place::Sized(size) => sized.push((value, size, two_to(value.scale(size)?)?)),
            }
        }
        let mut bits = FEWEST_BITS;
        loop {
            let mut points = held.clone();
            let mut coarsest = zero();
            for (value, size, scale) in &sized {
                let (lo, hi) = value.leading(*size, bits, budget)?;
                coarsest = greater(coarsest, hi.add(&lo.neg()?)?.mul(scale)?)?;
                points.extend([lo, hi]);
            }
            let Some(ends) = Ends::hull(&points)? else {
                return Ok(None);
            };
            let width = ends.hi.add(&ends.lo.neg()?)?;
            let spare = finer(&width.mul(&width)?, SPARE_BITS)?;
            if bits == LEADING_BITS || coarsest.compare(&spare)? != Ordering::Greater {
                return Ok(Some(ends));
            }
            let more = bits.checked_mul(4).ok_or(NumError::Invariant)?;
            bits = more.min(LEADING_BITS);
        }
    }
}

impl Approx {
    /// An exact value. L §7.3.
    #[must_use]
    pub fn exact(q: Num) -> Approx {
        Approx { q, bound: None }
    }

    /// Whether the value rests on a rounded transcendental. L §7.3.
    #[must_use]
    pub fn is_approx(&self) -> bool {
        self.bound.is_some()
    }

    /// Its interval, one point for an exact value; none where it is unbounded. L §7.3.
    pub(super) fn held(&self) -> Option<Ends> {
        match &self.bound {
            None => Some(Ends::point(self.q.to_big())),
            Some(bound) => bound.0.clone(),
        }
    }

    /// `q`, the value an operation on `self` and `o` gives, with the interval `step` gives of
    /// theirs: none where both are exact, unbounded where either is. L §7.3.
    fn joined(
        &self,
        o: &Approx,
        q: Num,
        step: fn(&Ends, &Ends) -> Result<Option<Ends>, NumError>,
    ) -> Result<Approx, NumError> {
        if !self.is_approx() && !o.is_approx() {
            return Ok(Approx::exact(q));
        }
        let ends = match (self.held(), o.held()) {
            (Some(x), Some(y)) => step(&x, &y)?,
            (None, _) | (_, None) => None,
        };
        Approx::bounded(q, ends)
    }

    /// The value `q` within `ends`, held as [`Ends::kept`] holds them, or unbounded. L §7.3.
    pub(super) fn bounded(q: Num, ends: Option<Ends>) -> Result<Approx, NumError> {
        let kept = match ends {
            Some(ends) => ends.kept()?,
            None => None,
        };
        Ok(Approx {
            q,
            bound: Some(Box::new(Bound(kept))),
        })
    }

    /// `self + o`. L §7.1, §7.3.
    ///
    /// # Errors
    ///
    /// `NumError::Digits`, as every operation here, for a value past the cap.
    pub fn checked_add(&self, o: &Approx) -> Result<Approx, NumError> {
        self.joined(o, self.q.checked_add(&o.q)?, Ends::plus)
    }

    /// `self − o`. L §7.1, §7.3.
    ///
    /// # Errors
    ///
    /// `NumError::Digits`.
    pub fn checked_sub(&self, o: &Approx) -> Result<Approx, NumError> {
        self.joined(o, self.q.checked_sub(&o.q)?, |x, y| x.plus(&y.negated()?))
    }

    /// `self × o`. L §7.1, §7.3.
    ///
    /// # Errors
    ///
    /// `NumError::Digits`.
    pub fn checked_mul(&self, o: &Approx) -> Result<Approx, NumError> {
        self.joined(o, self.q.checked_mul(&o.q)?, Ends::times)
    }

    /// `self ÷ o`; `RUN-DIV` for an o of 0, unbounded for one that may be 0. L §7.1, §7.3.
    ///
    /// # Errors
    ///
    /// `NumError::Div`, `NumError::Digits`.
    pub fn checked_div(&self, o: &Approx) -> Result<Approx, NumError> {
        self.joined(o, self.q.checked_div(&o.q)?, Ends::over)
    }

    /// `self` where the value is `self` or its equal `o` and nothing decides which: the
    /// interval holds both of theirs, an exact one's point too. L §5.11 Logic, §7.3.
    ///
    /// # Errors
    ///
    /// A number error of the kernel's own.
    pub fn either(&self, o: &Approx) -> Result<Approx, NumError> {
        self.joined(o, self.q.clone(), Ends::both)
    }

    /// `self` × the exact `factor`, a unit's or a rate's. L §3.2, §7.3.
    ///
    /// # Errors
    ///
    /// `NumError::Digits`.
    pub fn scaled(&self, factor: &Num) -> Result<Approx, NumError> {
        self.checked_mul(&Approx::exact(factor.clone()))
    }

    /// `−self`. L §7.1, §7.3.
    ///
    /// # Errors
    ///
    /// A number error of the kernel's own.
    pub fn checked_neg(&self) -> Result<Approx, NumError> {
        self.mapped(self.q.checked_neg()?, |x| x.negated().map(Some))
    }

    /// `|self|`. L §5.11, §7.3.
    ///
    /// # Errors
    ///
    /// A number error of the kernel's own.
    pub fn checked_abs(&self) -> Result<Approx, NumError> {
        let q = if self.q.is_negative() {
            self.q.checked_neg()?
        } else {
            self.q.clone()
        };
        self.mapped(q, Ends::sizes)
    }

    /// `q`, the value an operation on `self` gives, with the interval `step` gives. L §7.3.
    fn mapped(
        &self,
        q: Num,
        step: fn(&Ends) -> Result<Option<Ends>, NumError>,
    ) -> Result<Approx, NumError> {
        if !self.is_approx() {
            return Ok(Approx::exact(q));
        }
        let ends = match self.held() {
            Some(ends) => step(&ends)?,
            None => None,
        };
        Approx::bounded(q, ends)
    }

    /// `q`, the least of `terms` (or the greatest), with the interval from the least of their
    /// low ends to the least of their high ones: an extreme is approximate where any of its
    /// terms is. L §5.11, §7.3.
    ///
    /// # Errors
    ///
    /// A number error of the kernel's own.
    pub fn extreme(q: Num, terms: &[Approx], side: Extreme) -> Result<Approx, NumError> {
        if !terms.iter().any(Approx::is_approx) {
            return Ok(Approx::exact(q));
        }
        let mut ends: Option<Ends> = None;
        for term in terms {
            let Some(next) = term.held() else {
                return Approx::bounded(q, None);
            };
            ends = Some(match ends {
                None => next,
                Some(held) if side == Extreme::Least => Ends {
                    lo: lesser(held.lo, next.lo)?,
                    hi: lesser(held.hi, next.hi)?,
                },
                Some(held) => Ends {
                    lo: greater(held.lo, next.lo)?,
                    hi: greater(held.hi, next.hi)?,
                },
            });
        }
        Approx::bounded(q, ends)
    }
}

impl Function {
    /// `real`, the function's own value ([`Function::real`]), correctly rounded to `step`, ties
    /// half-even, and its bound: none where the step leaves a known rational unchanged, [r −
    /// u/2, r + u/2] over exact arguments, and over approximate ones the hull of the exact
    /// values, then ± u/2. L §7.3.
    ///
    /// # Errors
    ///
    /// [`Real::nearest`]'s.
    pub fn rounded(&self, real: &Real, step: &Precision) -> Result<Approx, NumError> {
        real.refused_at(&step.0, CAP_BITS)?;
        let mut budget = Budget::whole();
        let mut all = real.first_work(&step.0)?;
        budget.holds(all)?;
        let is_approx = self.is_approx();
        let extremes = if is_approx { self.extremes()? } else { None };
        let grid = step.grid()?;
        for v in extremes.iter().flatten() {
            all = work_of(&[all, v.first_work(&grid)?])?;
            budget.holds(all)?;
        }
        let real = real.clone().worked_out(&mut budget)?;
        let at = real.nearest_at(&step.0, CAP_BITS, &mut budget)?;
        let hull = match extremes {
            Some(values) => on_grid(values, &grid, &mut budget)?,
            None if is_approx => None,
            None if at.exact => return Ok(Approx::exact(at.q)),
            None => Some(Ends::point(at.q.to_big())),
        };
        let ends = match hull {
            Some(ends) => Some(ends.widened(&step.half()?)?),
            None => None,
        };
        Approx::bounded(at.q, ends)
    }

    /// `q`, the function's exact value at its arguments, which needs no `to u`, with the hull
    /// alone. L §7.3.
    ///
    /// # Errors
    ///
    /// A number error of the kernel's own.
    pub fn unrounded(&self, q: Num) -> Result<Approx, NumError> {
        if !self.is_approx() {
            return Ok(Approx::exact(q));
        }
        with_hull(q, self.extremes()?, &mut Budget::whole())
    }

    /// `real`, the function's own value ([`Function::real`]), where it needs no `to u`, with
    /// the hull alone; none where it needs one. L §5.16, §7.3.
    ///
    /// # Errors
    ///
    /// `NumError::Digits` for a value past the 4 096-digit cap; `NumError::NotBuilt`.
    pub fn exact(&self, real: &Real) -> Result<Option<Approx>, NumError> {
        if !real.is_known() {
            return Ok(None);
        }
        let mut budget = Budget::whole();
        let mut all = real.work(FEWEST_BITS)?;
        budget.holds(all)?;
        let is_approx = self.is_approx();
        let extremes = if is_approx { self.extremes()? } else { None };
        for v in extremes.iter().flatten() {
            all = work_of(&[all, v.work(FEWEST_BITS)?])?;
            budget.holds(all)?;
        }
        let Some(q) = real.clone().worked_out(&mut budget)?.exact()? else {
            return Ok(None);
        };
        if !is_approx {
            return Ok(Some(Approx::exact(q)));
        }
        with_hull(q, extremes, &mut budget).map(Some)
    }

    /// The function's value where it is the chance of one value of a finite list, a key's share
    /// of the weights or a binomial's `pmf`, uncapped, with its hull: none for exact arguments,
    /// unbounded where it has no value somewhere in theirs. L §5.16 (Courses), §7.1, §7.3.
    ///
    /// # Errors
    ///
    /// `NumError::Invariant` for any other function; `NumError::NotBuilt`.
    pub(super) fn chance(&self) -> Result<(BigRat, Option<Bound>), NumError> {
        let binomial = Law {
            reading: Reading::Pmf,
            family: Family::Binomial,
        };
        let is_key = matches!(self, Function::Share { .. });
        let is_count = matches!(self, Function::Law { law, .. } if *law == binomial);
        if !is_key && !is_count {
            return Err(NumError::Invariant);
        }
        let mut budget = Budget::whole();
        let mut rational = |v: Real| {
            let v = v.worked_out(&mut budget)?.rational()?;
            v.ok_or(NumError::Invariant)
        };
        let q = rational(self.real()?)?;
        if !self.is_approx() {
            return Ok((q, None));
        }
        let Some(extremes) = self.extremes()? else {
            return Ok((q, Some(Bound(None))));
        };
        let mut points = Vec::with_capacity(extremes.len());
        for v in extremes {
            points.push(rational(v)?);
        }
        Ok((q, Some(Bound(Ends::hull(&points)?))))
    }

    /// Whether an argument rests on a rounded transcendental. L §7.3.
    fn is_approx(&self) -> bool {
        self.arguments().iter().any(|x| x.is_approx())
    }

    /// The function's real value at its arguments. L §7.3.
    ///
    /// # Errors
    ///
    /// `NumError::Domain`, `NumError::Div` where it has none.
    pub fn real(&self) -> Result<Real, NumError> {
        match self {
            Function::Exp(x) => Real::exp(&x.q),
            Function::Ln(x) => Real::ln(&x.q),
            Function::Sqrt(x) => Real::sqrt(&x.q),
            Function::Power { base, power } => Real::pow(&base.q, &power.q),
            Function::Growth { of, base, power } => {
                Real::pow(&base.q, &power.q)?.affine(&of.q, &of.q.checked_neg()?)
            }
            Function::Exact(v) => Ok(Real::known(v.q.to_big())),
            Function::Law { law, args } => law.value(args),
            Function::Share { weights, counted } => {
                let weights: Vec<BigRat> = weights.iter().map(|w| w.q.to_big()).collect();
                let split = weights.split_at_checked(*counted);
                let (of, others) = split.ok_or(NumError::Invariant)?;
                share(&sum(of)?, &sum(others)?).map(Real::known)
            }
        }
    }

    /// The arguments. L §7.3.
    fn arguments(&self) -> Vec<&Approx> {
        match self {
            Function::Exp(x) | Function::Ln(x) | Function::Sqrt(x) | Function::Exact(x) => {
                vec![x]
            }
            Function::Power { base, power } => vec![base, power],
            Function::Growth { of, base, power } => vec![of, base, power],
            Function::Law { args, .. } | Function::Share { weights: args, .. } => {
                args.iter().collect()
            }
        }
    }

    /// Values that hold the extremes of the function over its arguments' intervals, none where
    /// it has no value somewhere in them. L §7.3.
    ///
    /// Each function but a distribution's ([`Law::extremes`]) is monotone in each argument, so
    /// its extremes stand at the intervals' ends; a whole power's stands at a base of 0 too,
    /// where that lies inside.
    fn extremes(&self) -> Result<Option<Vec<Real>>, NumError> {
        let mut held = Vec::with_capacity(3);
        for x in self.arguments() {
            let Some(ends) = x.held() else {
                return Ok(None);
            };
            held.push(ends);
        }
        let corners = match (self, held.as_slice()) {
            (Function::Exact(_), [v]) => at_ends(v, |end| Ok(Real::known(end.clone())))?,
            (Function::Law { law, .. }, held) => return law.extremes(held),
            (Function::Share { counted, .. }, held) => return shares(held, *counted),
            (Function::Exp(_), [x]) => at_ends(x, Real::exp_at)?,
            (Function::Ln(_), [x]) if above_zero(&x.lo) => at_ends(x, Real::ln_at)?,
            (Function::Sqrt(_), [x]) if !x.lo.numer().is_negative() => at_ends(x, Real::sqrt_at)?,
            (Function::Ln(_) | Function::Sqrt(_), [_]) => return Ok(None),
            (Function::Power { .. }, [base, power]) => return powers(base, power),
            (Function::Growth { .. }, [of, base, power]) => match powers(base, power)? {
                Some(corners) => grown(of, &corners)?,
                None => return Ok(None),
            },
            _ => return Err(NumError::Invariant),
        };
        Ok(Some(corners))
    }
}

/// `q` with the hull of a function's `extremes`, each that isn't a known rational rounded
/// outward to its leading bits ([`Ends::around`]); unbounded for none. L §7.3.
fn with_hull(q: Num, extremes: Option<Vec<Real>>, budget: &mut Budget) -> Result<Approx, NumError> {
    let Some(values) = extremes else {
        return Approx::bounded(q, None);
    };
    let mut known = Vec::with_capacity(values.len());
    for v in values {
        known.push(v.worked_out(budget)?);
    }
    Approx::bounded(q, Ends::around(&known, budget)?)
}

/// The hull of these values, each rounded outward to `grid`, a `to u`'s own (pick P12), but
/// for a known rational of at most [`LONGEST_END`] bits a part; none where one is certain to
/// pass 2^[`CAP_BITS`]. A longer one wouldn't be held as it is either ([`Ends::kept`]), and
/// comparing two costs more than working them out. L §7.3.
fn on_grid(
    values: Vec<Real>,
    grid: &BigRat,
    budget: &mut Budget,
) -> Result<Option<Ends>, NumError> {
    let mut points = Vec::with_capacity(values.len());
    for v in values {
        let Some((lo, hi)) = v.worked_out(budget)?.between((grid, LONGEST_END), budget)? else {
            return Ok(None);
        };
        points.push(lo);
        points.push(hi);
    }
    Ends::hull(&points)
}

/// `f` at the interval's two ends. L §7.3.
fn at_ends(x: &Ends, f: fn(&BigRat) -> Result<Real, NumError>) -> Result<Vec<Real>, NumError> {
    x.points().into_iter().map(f).collect()
}

/// The powers that hold the extremes of base^power over the two intervals; none where a base
/// inside has no power inside: a base below 0 with a power that may not be whole, a base of 0
/// with one below 0. L §7.3.
///
/// Above 0 the power is monotone in each argument, so the four corners do. One whole power
/// takes a base below 0 too, and turns, if it does, at 0.
fn powers(base: &Ends, power: &Ends) -> Result<Option<Vec<Real>>, NumError> {
    let whole = power
        .as_point()
        .is_some_and(|k| k.denom() == &Big::from_u128(1));
    if base.lo.numer().is_negative() && !whole {
        return Ok(None);
    }
    if base.holds_zero() && power.lo.numer().is_negative() {
        return Ok(None);
    }
    let mut corners = Vec::with_capacity(5);
    for x in base.points() {
        for q in power.points() {
            corners.push(Real::pow_at(x, q)?);
        }
    }
    if base.holds_zero() {
        corners.push(Real::pow_at(&zero(), &power.lo)?);
    }
    Ok(Some(corners))
}

/// p × (E − 1) for each end p of the principal and each power E. L §3.3, §7.3.
fn grown(of: &Ends, corners: &[Real]) -> Result<Vec<Real>, NumError> {
    let mut out = Vec::with_capacity(corners.len());
    for p in of.points() {
        for e in corners {
            out.push(e.clone().affine_at(p, &p.neg()?)?);
        }
    }
    Ok(out)
}

/// The least and the greatest share of the first `counted` weights: a share rises with a
/// weight counted and falls with another, so the ones stand at one end and the others at the
/// other. None where a weight may be below 0 or all of them may be 0. L §5.16, §7.3.
fn shares(held: &[Ends], counted: usize) -> Result<Option<Vec<Real>>, NumError> {
    let split = held.split_at_checked(counted);
    let (of, others) = split.ok_or(NumError::Invariant)?;
    let (of, others) = (total_of(of)?, total_of(others)?);
    if held.iter().any(|w| w.lo.numer().is_negative()) {
        return Ok(None);
    }
    let ends = share_between(&of, &others)?;
    Ok(ends.map(|ends| vec![Real::known(ends.lo), Real::known(ends.hi)]))
}

/// The interval of `of`'s share of itself and `others`, sums of values of 0 or more; none where
/// all may be 0. L §5.16, §7.3.
pub(super) fn share_between(of: &Ends, others: &Ends) -> Result<Option<Ends>, NumError> {
    if !above_zero(&of.lo.add(&others.lo)?) {
        return Ok(None);
    }
    Ok(Some(Ends {
        lo: share(&of.lo, &others.hi)?,
        hi: share(&of.hi, &others.lo)?,
    }))
}

/// The interval of the sum of the values held. L §7.3.
fn total_of(held: &[Ends]) -> Result<Ends, NumError> {
    let (mut lo, mut hi) = (zero(), zero());
    for ends in held {
        lo = lo.add(&ends.lo)?;
        hi = hi.add(&ends.hi)?;
    }
    Ok(Ends { lo, hi })
}

/// `of` / (`of` + `others`). L §5.16.
fn share(of: &BigRat, others: &BigRat) -> Result<BigRat, NumError> {
    of.mul(&of.add(others)?.recip()?)
}

/// The sum of the values. L §5.16.
fn sum(values: &[BigRat]) -> Result<BigRat, NumError> {
    values.iter().try_fold(zero(), |sum, v| sum.add(v))
}

/// high − low, uncapped. L §5.18.
fn apart(low: &Num, high: &Num) -> Result<BigRat, NumError> {
    high.to_big().add(&low.to_big().neg()?)
}

/// An end held by its size, rules 1 and 2 of [`Ends::kept`]; `side` is outward for it. L §7.3
/// (pick P25).
fn in_range(end: BigRat, side: Side) -> Result<Option<BigRat>, NumError> {
    if end.numer().is_zero() {
        return Ok(Some(end));
    }
    // 2^(about − 1) < |end| < 2^(about + 1): the lengths alone settle all but the outermost
    let (about, most) = (level(&end)?, i64::from(CAP_BITS));
    let least = most.checked_neg().ok_or(NumError::Invariant)?;
    if about >= most && size_order(&end, most)? == Ordering::Greater {
        return Ok(None);
    }
    if about <= least && size_order(&end, least)? == Ordering::Less {
        return floored(&end, side, two_to(least)?).map(Some);
    }
    Ok(Some(end))
}

/// 0, or `least` with the sign of `end`: whichever is on `side` of an end between them.
/// L §7.3 (pick P25).
fn floored(end: &BigRat, side: Side, least: BigRat) -> Result<BigRat, NumError> {
    match (side, end.numer().is_negative()) {
        (Side::Below, true) => least.neg(),
        (Side::Above, false) => Ok(least),
        (Side::Below, false) | (Side::Above, true) => Ok(zero()),
    }
}

/// 0 as a fraction. L §7.1.
fn zero() -> BigRat {
    BigRat::from_reduced_i128(0, 1)
}

/// Whether `q` is above 0. L §7.1.
fn above_zero(q: &BigRat) -> bool {
    !q.numer().is_zero() && !q.numer().is_negative()
}

/// `step` / 2^`bits`. L §7.3.
fn finer(step: &BigRat, bits: u32) -> Result<BigRat, NumError> {
    step.mul(&BigRat::from_reduced_i128(2, 1).power(bits)?.recip()?)
}

/// The lesser of two, the first of equals. L §7.1.
pub(super) fn lesser(a: BigRat, b: BigRat) -> Result<BigRat, NumError> {
    Ok(if a.compare(&b)? == Ordering::Greater {
        b
    } else {
        a
    })
}

/// The greater of two, the first of equals. L §7.1.
pub(super) fn greater(a: BigRat, b: BigRat) -> Result<BigRat, NumError> {
    Ok(if a.compare(&b)? == Ordering::Less {
        b
    } else {
        a
    })
}

#[cfg(test)]
mod tests {
    use super::{Approx, Bound, Ends, Extreme, Function, LEADING_BITS, Precision, zero};
    use crate::num::big::{Big, BigRat};
    use crate::num::hull::{Family, Law, Reading};
    use crate::num::series::MOST_WORK;
    use crate::num::{Num, NumError};

    /// A test's number: `2.5`, `1/3` or `1e-60`, exactly.
    fn n(text: &str) -> Num {
        if let Some((top, bottom)) = text.split_once('/') {
            return n(top).checked_div(&n(bottom)).expect("a fraction");
        }
        if let Some((lead, places)) = text.split_once("e-") {
            let k = places.parse::<i64>().expect("a count of places");
            let unit = Num::int(10).checked_pow(k).expect("a power of ten");
            return n(lead).checked_div(&unit).expect("a small number");
        }
        Num::parse_decimal(text).expect("a decimal")
    }

    /// An exact value.
    fn x(text: &str) -> Approx {
        Approx::exact(n(text))
    }

    /// The value `q` in [`lo`, `hi`].
    fn within(q: &str, lo: &str, hi: &str) -> Approx {
        let ends = Ends {
            lo: n(lo).to_big(),
            hi: n(hi).to_big(),
        };
        Approx::bounded(n(q), Some(ends)).expect("ends")
    }

    /// The value `q` within `by` of it.
    fn near(q: &str, by: &str) -> Approx {
        let (q, by) = (n(q), n(by));
        let ends = Ends {
            lo: q.checked_sub(&by).expect("the low end").to_big(),
            hi: q.checked_add(&by).expect("the high end").to_big(),
        };
        Approx::bounded(q, Some(ends)).expect("ends")
    }

    /// The value `q` that no interval holds.
    fn unbounded(q: &str) -> Approx {
        Approx::bounded(n(q), None).expect("no ends")
    }

    /// `q`, the exact whole `k`-th power of `base`, with no `to u`.
    fn raised(base: &Approx, q: &str, k: &str) -> Result<Approx, NumError> {
        let power = Function::Power {
            base: base.clone(),
            power: x(k),
        };
        power.unrounded(n(q))
    }

    /// A value as it prints, `2.718 ± 0.0005`.
    fn shown(v: &Approx) -> String {
        let q = v.q.to_text().expect("digits");
        let bound = v.bound.as_ref();
        match bound.and_then(|b| b.text(&v.q, &Num::int(1), "").expect("a bound")) {
            Some(b) => format!("{q} ± {b}"),
            None => q,
        }
    }

    /// The function's value to the step `to`, with its bound.
    fn rounded(function: &Function, to: &str) -> Approx {
        let real = function.real().expect("a value");
        let step = Precision::of(&n(to));
        function.rounded(&real, &step).expect("rounded")
    }

    #[test]
    fn exact_values_carry_no_bound() {
        let (a, b) = (x("7"), x("-2"));
        let all = [
            a.checked_add(&b),
            a.checked_sub(&b),
            a.checked_mul(&b),
            a.checked_div(&b),
            b.checked_neg(),
            b.checked_abs(),
            raised(&a, "49", "2"),
            Approx::extreme(n("-2"), &[a.clone(), b.clone()], Extreme::Least),
        ];
        let figures = ["5", "9", "-14", "-3.5", "2", "2", "49", "-2"];
        for (got, want) in all.into_iter().zip(figures) {
            assert_eq!(got, Ok(x(want)), "{want}");
        }
    }

    #[test]
    fn arithmetic_runs_on_the_ends() {
        // L §7.3, by hand: a in [1, 3], b in [-1, 2]
        let (a, b) = (within("2", "1", "3"), within("0.5", "-1", "2"));
        let rows = [
            (a.checked_add(&b), within("2.5", "0", "5")),
            (a.checked_sub(&b), within("1.5", "-1", "4")),
            (a.checked_mul(&b), within("1", "-3", "6")),
            (b.checked_div(&a), within("0.25", "-1", "2")),
            (a.checked_div(&b), unbounded("4")),
            (b.checked_neg(), within("-0.5", "-2", "1")),
            (b.checked_abs(), within("0.5", "0", "2")),
            (b.scaled(&n("-4")), within("-2", "-8", "4")),
            (a.checked_add(&x("1")), within("3", "2", "4")),
            (x("1").checked_div(&a), within("0.5", "1/3", "1")),
            (raised(&b, "0.25", "2"), within("0.25", "0", "4")),
            (raised(&b, "0.125", "3"), within("0.125", "-1", "8")),
            (raised(&b, "2", "-1"), unbounded("2")),
            (raised(&a, "0.25", "-2"), within("0.25", "1/9", "1")),
            (raised(&b, "1", "0"), within("1", "1", "1")),
        ];
        for (at, (got, want)) in rows.into_iter().enumerate() {
            assert_eq!(got, Ok(want), "row {at}");
        }
    }

    #[test]
    fn an_unbounded_value_stays_so() {
        // L §7.3: an operation with no value in an operand's interval, and what follows it
        let u = unbounded("2");
        let all = [
            (u.checked_add(&x("1")), "3"),
            (x("1").checked_sub(&u), "-1"),
            (u.checked_mul(&x("0")), "0"),
            (u.checked_neg(), "-2"),
            (u.checked_abs(), "2"),
            (raised(&u, "4", "2"), "4"),
            (
                Approx::extreme(n("1"), &[x("1"), u.clone()], Extreme::Least),
                "1",
            ),
        ];
        for (got, q) in all {
            assert_eq!(got, Ok(unbounded(q)), "{q}");
        }
        assert_eq!(shown(&u), "2 ± unbounded", "it says so");
    }

    #[test]
    fn a_division_by_zero_is_refused_before_its_bound() {
        assert_eq!(
            within("1", "0", "2").checked_div(&within("0", "-1", "1")),
            Err(NumError::Div),
            "the value itself divides by 0"
        );
    }

    #[test]
    fn an_extreme_takes_the_extremes_of_the_ends() {
        // D-25: min(e, 2.7) is 2.7 at every point of e's interval, so it prints plain
        let e = within("2.718", "2.7175", "2.7185");
        let least = Approx::extreme(n("2.7"), &[e.clone(), x("2.7")], Extreme::Least).expect("min");
        assert_eq!(least, within("2.7", "2.7", "2.7"), "the least");
        assert_eq!(shown(&least), "2.7", "a distance of 0 prints plain");
        let most = Approx::extreme(n("2.718"), &[e, x("2.718")], Extreme::Greatest).expect("max");
        assert_eq!(shown(&most), "2.718 ± 0.0005", "the greatest");
    }

    #[test]
    fn a_bound_prints_two_digits_rounded_up() {
        // L §7.3: the farther end, up to two significant digits; #268 item 8's scale
        let at = |lo: &str, hi: &str, scale: &str| {
            let v = within("10", lo, hi);
            let bound = v.bound.expect("a bound");
            bound.text(&v.q, &n(scale), " %").expect("a bound's text")
        };
        let rows = [
            ("9.9995", "10.0005", "1", "0.0005"),
            ("9.99949999", "10", "1", "0.00051"),
            ("10", "10.0000000001001", "1", "0.00000000011"),
            ("9", "37.01", "1", "28"),
            ("-90", "10", "1", "100"),
            ("-89.5", "10", "1", "100"),
            ("-2805", "10", "1", "2 900"),
            ("9.9995", "10", "100", "0.05"),
        ];
        for (lo, hi, scale, want) in rows {
            assert_eq!(at(lo, hi, scale), Some(format!("{want} %")), "[{lo}, {hi}]");
        }
    }

    #[test]
    fn a_rounded_value_is_widened_by_half_its_step() {
        // L §7.3: exp(1) to 0.001 is 2.718 in [2.7175, 2.7185]; √2.25 is 1.5 itself, and to 1
        // it is a rounded 2 (#268 item 7)
        let e = rounded(&Function::Exp(x("1")), "0.001");
        assert_eq!(e, within("2.718", "2.7175", "2.7185"), "exp(1)");
        let root = Function::Sqrt(x("2.25"));
        assert_eq!(rounded(&root, "0.1"), x("1.5"), "a known rational");
        assert_eq!(
            rounded(&root, "1"),
            within("2", "1.5", "2.5"),
            "a rounded one"
        );
        assert_eq!(
            rounded(&Function::Exact(x("24.93150")), "0.01"),
            within("24.93", "24.925", "24.935"),
            "simple interest"
        );
    }

    #[test]
    fn an_approximate_argument_takes_the_hull() {
        // the paper check's D-23 to D-25 and item 1's qf: e in [2.7175, 2.7185]
        let e = within("2.718", "2.7175", "2.7185");
        let growth = |of: &Approx, base: Approx, power: &str| Function::Growth {
            of: of.clone(),
            base,
            power: x(power),
        };
        let power = |base: &Approx, power: &Approx| Function::Power {
            base: base.clone(),
            power: power.clone(),
        };
        let rows = [
            (Function::Ln(e.clone()), "1e-3", "1 ± 0.00079"),
            (Function::Exp(e.clone()), "1e-6", "15.149992 ± 0.0076"),
            (power(&e, &e), "1e-6", "15.145723 ± 0.016"),
            (power(&e, &x("2")), "1e-3", "7.388 ± 0.0037"),
            (power(&within("0", "-1", "2"), &x("2")), "1", "0 ± 4.5"),
            (
                growth(&within("100", "99", "101"), x("4"), "0.5"),
                "1",
                "100 ± 1.5",
            ),
            (
                growth(&x("-100"), within("4", "1", "9"), "0.5"),
                "1",
                "-100 ± 110",
            ),
            (Function::Exact(e.clone()), "0.01", "2.72 ± 0.0075"),
        ];
        for (at, (function, step, want)) in rows.into_iter().enumerate() {
            assert_eq!(shown(&rounded(&function, step)), want, "row {at}");
        }
    }

    /// The function of the family at these arguments, the point last.
    fn law(reading: Reading, family: Family, args: &[Approx]) -> Function {
        Function::Law {
            law: Law { reading, family },
            args: args.to_vec(),
        }
    }

    #[test]
    fn what_needs_no_sum_is_given_whatever_the_size() {
        // L §5.16, pick P31: a far tail and a p of 0 or 1 at counts past 64 bits; a lognormal's
        // greatest density, e^(s² / 2) / (s × √(2π)), is past 2^65536 at an s of 1 000
        let most = "1000000000000000000000000000000";
        let near_0 = within("0.5", "0", "1");
        let rows = [
            (Reading::Cdf, Family::Gamma, [x(most), x("1"), x("1")], "0"),
            (Reading::Pdf, Family::Gamma, [x(most), x("1"), x("1")], "0"),
            (Reading::Cdf, Family::Gamma, [x("1"), x("1"), x(most)], "1"),
            (Reading::Cdf, Family::Normal, [x("0"), x("1"), x(most)], "1"),
        ];
        for (reading, family, args, q) in rows {
            let got = shown(&rounded(&law(reading, family, &args), "1e-6"));
            assert_eq!(got, format!("{q} ± 0.0000005"), "{reading:?} {family:?}");
        }
        let sure = law(Reading::Pmf, Family::Binomial, &[x(most), x("1"), x(most)]);
        assert_eq!(rounded(&sure, "1e-6"), x("1"), "every trial a success");
        let peak = law(
            Reading::Pdf,
            Family::Lognormal,
            &[x("0"), x("1000"), near_0],
        );
        let got = shown(&rounded(&peak, "1e-6"));
        assert_eq!(got, "0.000798 ± unbounded", "a peak past every size");
    }

    #[test]
    fn one_limit_holds_a_distribution_s_whole_call() {
        // pick P31: a value under the limit is refused with the two ends of its bound, and a
        // bound over many sizes, each cheap, with all of them; nothing is worked out first
        let step = Precision::of(&n("1e-9"));
        let mean = x("10000000000");
        let one = law(Reading::Cdf, Family::Poisson, &[mean.clone(), mean.clone()]);
        let work = one.real().and_then(|real| real.first_work(&step.0));
        let work = work.expect("its work");
        assert!(work <= MOST_WORK, "a mean of 10^10: {work}");
        let near = within("10000000000", "9999998500", "10000001500");
        let sizes = within("10000", "9500", "10500");
        let many = within("200000", "50000", "350000");
        let refused = [
            law(Reading::Cdf, Family::Poisson, &[near, mean]),
            law(Reading::Cdf, Family::Negbin, &[x("5000"), sizes, x("5000")]),
            law(Reading::Pmf, Family::Negbin, &[x("5"), many, x("2")]),
            law(
                Reading::Cdf,
                Family::Binomial,
                &[x("4000000"), x("0.5"), x("2000000")],
            ),
        ];
        for (at, function) in refused.iter().enumerate() {
            let real = function.real().expect("a value");
            let got = function.rounded(&real, &step);
            assert!(matches!(got, Err(NumError::NotBuilt(_))), "row {at}");
        }
    }

    #[test]
    fn an_exact_chance_needs_no_step() {
        // L §5.16, by hand: C(4, 2) / 16; at a size of 1 and a mean of 2, up to 1 failure:
        // 1 − (2/3)² = 5/9, the only whole number in 1 ± 0.5
        let exact = |function: &Function| {
            let real = function.real().expect("a value");
            function.exact(&real).expect("built")
        };
        let two = law(Reading::Pmf, Family::Binomial, &[x("4"), x("0.5"), x("2")]);
        assert_eq!(exact(&two), Some(x("0.375")), "2 of 4");
        let size = within("1", "0.5", "1.5");
        let few = law(Reading::Cdf, Family::Negbin, &[x("2"), size, x("1")]);
        let got = exact(&few).map(|v| shown(&v));
        assert_eq!(got.as_deref(), Some("5/9 (0.555555555555556)"), "a size");
        let far = law(Reading::Cdf, Family::Normal, &[x("0"), x("1"), x("1")]);
        assert_eq!(exact(&far), None, "no rational");
        let digits = law(
            Reading::Pmf,
            Family::Binomial,
            &[x("20000"), x("0.5"), x("0")],
        );
        let real = digits.real().expect("a value");
        assert_eq!(digits.exact(&real), Err(NumError::Digits), "1 / 2^20000");
    }

    #[test]
    fn a_function_with_no_value_inside_leaves_it_unbounded() {
        // L §7.3, #268 item 5: ln at 0, a root below 0, a power of a base below 0, 1 / 0
        let near = within("1", "0", "2");
        let under = within("1", "-0.5", "2.5");
        let power = |base: &Approx, power: &Approx| Function::Power {
            base: base.clone(),
            power: power.clone(),
        };
        let all = [
            Function::Ln(near.clone()),
            Function::Sqrt(under.clone()),
            power(&under, &x("0.5")),
            power(&under, &within("2", "1.5", "2.5")),
            power(&near, &x("-1")),
            power(&near, &within("1", "-1", "3")),
            Function::Exp(unbounded("1")),
        ];
        for (at, function) in all.into_iter().enumerate() {
            let got = rounded(&function, "0.5");
            assert_eq!(got.bound, unbounded("0").bound, "row {at}");
        }
        let root = rounded(&Function::Sqrt(near), "0.5");
        assert_eq!(shown(&root), "1 ± 1.3", "√0 is 0: [-0.25, 1.67]");
    }

    #[test]
    fn an_end_past_the_cap_is_held() {
        // pick P16 (#268 item 5): exp(9431) has 4 096 digits; its interval's end 4 097
        let big = rounded(&Function::Exp(x("9431")), "1");
        let back = rounded(&Function::Ln(big), "1e-3");
        assert_eq!(shown(&back), "9 431 ± 0.00051", "ln(exp(9431))");
        let past = rounded(&Function::Exp(within("0", "-1", "50000")), "1");
        assert_eq!(past.bound, unbounded("0").bound, "an end past 2^65 536");
    }

    #[test]
    fn an_end_is_held_by_its_size_and_its_length() {
        // pick P25 (#268 item 5), each rule at its edge, on both sides of 0
        let two = |bits: u32| BigRat::integer(Big::pow(2, bits).expect("a power of two"));
        let part = |bits: u32| two(bits).recip().expect("its reciprocal");
        let plus = |a: &BigRat, b: &BigRat| a.add(b).expect("a sum");
        let less = |a: &BigRat| a.neg().expect("its negative");
        // what the end holds as a low one and as a high one, and its negative's the other way
        let held = |end: &BigRat| {
            let at = |q: &BigRat| {
                let ends = Approx::bounded(n("0"), Some(Ends::point(q.clone())));
                ends.expect("held").held().map(|ends| (ends.lo, ends.hi))
            };
            let back = at(&less(end)).map(|(lo, hi)| (less(&hi), less(&lo)));
            assert_eq!(at(end), back, "the two sides of 0");
            at(end)
        };
        let as_is = |q: &BigRat| Some((q.clone(), q.clone()));
        let one = two(0);
        assert_eq!(held(&zero()), as_is(&zero()), "0");
        // rule 1
        let most = two(65_536);
        assert_eq!(held(&most), as_is(&most), "2^65 536 itself");
        assert_eq!(held(&plus(&most, &part(1))), None, "past it");
        assert_eq!(held(&two(65_537)), None, "twice it");
        // rule 2
        let least = part(65_536);
        assert_eq!(held(&least), as_is(&least), "2^−65 536 itself");
        let floor = Some((zero(), least.clone()));
        let under = plus(&least, &less(&part(70_000)));
        assert_eq!(held(&under), floor, "next below it");
        assert_eq!(held(&part(65_537)), floor, "half of it");
        assert_eq!(held(&part(300_000)), floor, "a long way below it");
        // rule 3: 2^262 143 has 2^18 bits
        let long = plus(&one, &part(262_143));
        assert_eq!(held(&long), as_is(&long), "2^18 bits");
        let last = LEADING_BITS.checked_sub(1).expect("a last bit");
        let longer = plus(&one, &part(262_144));
        let next = plus(&one, &part(last));
        assert_eq!(held(&longer), Some((one.clone(), next.clone())), "from 1");
        let small = part(65_000);
        let at = |q: &BigRat| q.mul(&small).expect("a product");
        assert_eq!(
            held(&at(&longer)),
            Some((at(&one), at(&next))),
            "a small one"
        );
        let below = plus(&one, &less(&part(262_144)));
        let before = plus(&one, &less(&part(LEADING_BITS)));
        assert_eq!(held(&below), Some((before, one)), "under 1, a bit finer");
    }

    #[test]
    fn an_end_takes_only_the_bits_its_interval_needs() {
        // pick P29, the cost as a count: 1.07 to [2 − w, 2 + w] is 0.155 × w wide and under 2,
        // so its ends have the first b of 128, 512, 2 048, 8 192, 16 384 leading bits with
        // 2^(1 − b) × 2 ≤ 2^−32 × (0.155 × w)²
        let square = |w: &str| {
            let power = Function::Power {
                base: x("1.07"),
                power: near("2", w),
            };
            power.unrounded(n("1.1449")).expect("a power")
        };
        let rows = [
            ("0.5", 128),
            ("5e-14", 128),
            ("4e-14", 512),
            ("8e-72", 512),
            ("7e-72", 2_048),
            ("5e-303", 2_048),
            ("4e-303", 8_192),
            ("1e-600", 8_192),
            ("1e-1400", 16_384),
        ];
        for (w, most) in rows {
            let ends = square(w).held().expect("ends");
            let bits = ends.lo.numer().bits().max(ends.hi.numer().bits());
            assert!(bits <= most, "{w}: {bits} bits");
            assert!(bits.checked_add(32) > Some(most), "{w}: {bits} bits");
        }
        // 1.1449 × ln 1.07 is 0.07746
        let narrow = format!("1.1449 ± 0.{:0>603}", 78);
        assert_eq!(shown(&square("1e-600")), narrow, "two digits all the same");
    }

    #[test]
    fn a_bound_next_to_two_digits_keeps_them() {
        // pick P29: (1 − ε)^k is k × ε under 1 but for about (kε)² / 2, so its bound is a hair
        // under 5e-22, and 5e-92 for the growth E − 1, whose own size is as small
        let count = x("1000000000");
        let under = |by: &str| {
            let low = n("1").checked_sub(&n(by)).expect("a low end").to_big();
            let ends = Ends {
                lo: low,
                hi: n("1").to_big(),
            };
            Approx::bounded(n("1"), Some(ends)).expect("ends")
        };
        let power = Function::Power {
            base: under("5e-31"),
            power: count.clone(),
        };
        let got = power.unrounded(n("1")).expect("a power");
        assert_eq!(shown(&got), format!("1 ± 0.{:0>22}", 5), "E");
        let growth = Function::Growth {
            of: x("1"),
            base: under("5e-101"),
            power: count,
        };
        let grown = growth.unrounded(n("0")).expect("a growth");
        assert_eq!(shown(&grown), format!("0 ± 0.{:0>92}", 5), "E − 1");
    }

    #[test]
    fn a_long_end_takes_only_the_bits_its_interval_needs() {
        // picks P25 and P29: 1 + 2^−262 144 in an interval 1 wide, and in one 2^−100 wide
        let part = |bits: u32| {
            let two = BigRat::integer(Big::pow(2, bits).expect("a power of two"));
            two.recip().expect("its reciprocal")
        };
        let one = n("1").to_big();
        let past = |by: &BigRat| one.add(by).expect("a sum");
        for (wide, bits) in [(one.clone(), 127), (part(100), 511)] {
            let lo = one.add(&wide.neg().expect("its negative")).expect("a sum");
            let hi = past(&part(262_144));
            let ends = Approx::bounded(n("1"), Some(Ends { lo: lo.clone(), hi })).expect("ends");
            let want = Ends {
                lo,
                hi: past(&part(bits)),
            };
            assert_eq!(ends.held(), Some(want), "{bits} bits after the point");
        }
    }

    #[test]
    fn a_small_end_keeps_its_side_of_zero() {
        // F1 of the fix's review, pick P25. 10^−15 to a power in [1.5, 2.5]: the reciprocal
        // reaches 10^37.5, and its own reciprocal is the power again
        let small = Function::Power {
            base: x("1e-15"),
            power: within("2", "1.5", "2.5"),
        };
        let small = small.unrounded(n("1e-30")).expect("a power");
        let over = x("1").checked_div(&small).expect("its reciprocal");
        let shown_over = "1 000 000 000 000 000 000 000 000 000 000 ± \
                          32 000 000 000 000 000 000 000 000 000 000 000 000";
        assert_eq!(shown(&over), shown_over, "10^37.5 is 3.16e37");
        let log = |of: Approx| shown(&rounded(&Function::Ln(of), "1"));
        assert_eq!(log(small), "-69 ± 18", "[−86.35, −51.80], then ± 0.5");
        // 0.5^65 536 is the floor itself, and one more halving is under it: held as 0
        let half = within("1", "0.5", "1");
        let last = raised(&half, "1", "65536").expect("a power");
        assert_eq!(log(last), "0 ± 46 000", "65 536 × ln 2 is 45 426.09");
        let under = raised(&half, "1", "65537").expect("a power");
        assert_eq!(under, within("1", "0", "1"), "the floor");
        assert_eq!(log(under), "0 ± unbounded", "ln at the 0 it holds");
    }

    #[test]
    fn a_power_of_one_point_is_an_exact_power() {
        // F3 of the fix's review, pick P25: the interval decides, not where the power is from
        let base = near("3", "5e-61");
        let two = Approx::extreme(n("2"), &[within("2", "1.5", "2.5"), x("2")], Extreme::Least);
        let point = within("2", "2", "2");
        let want = raised(&base, "9", "2").expect("3²");
        let square = |power: Approx| Function::Power {
            base: base.clone(),
            power,
        };
        assert_eq!(
            square(point.clone()).unrounded(n("9")),
            Ok(want.clone()),
            "3²"
        );
        assert_eq!(shown(&want), format!("9 ± 0.{:0>61}", 31), "6 × 5e-61");
        let cut = square(two.expect("min"))
            .unrounded(n("9"))
            .expect("a power");
        assert!(
            cut.held().is_some_and(|ends| ends.lo != ends.hi),
            "[1.5, 2]"
        );
        let grown = |power: Approx| Function::Growth {
            of: x("2"),
            base: base.clone(),
            power,
        };
        let exact = grown(x("2")).unrounded(n("16"));
        assert_eq!(grown(point).unrounded(n("16")), exact, "2 × (3² − 1)");
    }

    #[test]
    fn a_bound_of_any_length_prints() {
        // F2 of the fix's review: 65 537 decimals. √1 to 10^−65 536, over the one point 1
        let root = Function::Sqrt(within("1", "1", "1"));
        let real = root.real().expect("√1");
        let step = Precision::tenth(65_536).expect("a step");
        let got = root.rounded(&real, &step).expect("rounded");
        let text = shown(&got);
        let zeros = text
            .strip_prefix("1 ± 0.")
            .and_then(|s| s.strip_suffix('5'));
        let zeros = zeros.expect("one digit, after zeros alone");
        assert_eq!(zeros.len(), 65_536, "their count");
        assert!(zeros.bytes().all(|b| b == b'0'), "0 each");
    }

    #[test]
    fn a_hull_finer_than_the_last_precision_is_held() {
        // pick P23: √1 is 1 at any step; the hull over [0.5, 1.5] is [0.707…, 1.224…]
        let root = Function::Sqrt(within("1", "0.5", "1.5"));
        let real = root.real().expect("√1");
        let step = Precision::tenth(30_000).expect("a step");
        let got = root.rounded(&real, &step).expect("rounded");
        assert_eq!(shown(&got), "1 ± 0.3", "1 − √0.5 is 0.2929");
    }

    #[test]
    fn a_step_past_the_cap_rounds() {
        // pick P17 (#268 item 25): the cap is the result's, never the step's
        let to = |function: &Function, places: u32| {
            let real = function.real().expect("a value");
            let step = Precision::tenth(places).expect("a step");
            function.rounded(&real, &step)
        };
        let one = Function::Exp(x("0"));
        assert_eq!(to(&one, 4200), Ok(x("1")), "exp(0) is 1");
        assert_eq!(to(&one, u32::MAX), Ok(x("1")), "whatever the step");
        let two = Function::Ln(x("2"));
        assert_eq!(
            to(&two, 4200),
            Err(NumError::Digits),
            "ln(2) has the digits"
        );
        assert!(to(&two, 4096).is_ok(), "reduced, it has 4 096 of them");
        assert_eq!(
            to(&two, u32::MAX),
            Err(NumError::Undecided),
            "past the bits"
        );
    }

    #[test]
    fn a_long_power_keeps_its_bound() {
        // pick P25: only a size past 2^65 536 takes it, never a length
        let wide = within("1", "0.5", "1.5");
        let (under, over) = (within("1", "0.5", "1"), within("1", "1", "1.5"));
        let below = within("-1", "-1", "-0.5");
        for k in ["1000001", "100000000001", "1000000000000000000001"] {
            let back = format!("-{k}");
            let rows = [
                (raised(&wide, "1", k), "1 ± unbounded"),
                (raised(&under, "1", k), "1 ± 1"),
                (raised(&under, "1", &back), "1 ± unbounded"),
                (raised(&over, "1", &back), "1 ± 1"),
                (raised(&below, "-1", k), "-1 ± 1"),
            ];
            for (at, (got, want)) in rows.into_iter().enumerate() {
                assert_eq!(shown(&got.expect("a power")), want, "row {at}, {k}");
            }
        }
        // s = 2 to 1e-100: s^3500 / s^3500 is 1 within 3500 × 1e-100 / 2, by decimal's own sum
        let two = n("2").checked_pow(3500).expect("2^3500");
        let far = Function::Power {
            base: near("2", "5e-101"),
            power: x("3500"),
        };
        let far = far.unrounded(two).expect("s^3500");
        let ratio = far.checked_div(&far).expect("a ratio");
        assert_eq!(shown(&ratio), format!("1 ± 0.{:0>98}", 18), "1.75e-97");
    }

    #[test]
    fn a_rate_with_no_step_is_as_fine_as_its_argument() {
        // pick P23: 0.05 e with e to 1e-30 is within 0.05 × 0.5e-30, no grid under it
        let grown = Function::Growth {
            of: x("-0.05"),
            base: near("3", "5e-31"),
            power: x("1"),
        };
        let got = grown.unrounded(n("-0.1")).expect("a rate");
        let want = format!("-0.1 ± 0.{:0>33}", 25);
        assert_eq!(shown(&got), want, "0.05 × 5e-31");
        let square = Function::Growth {
            of: within("2", "1", "3"),
            base: within("1", "-1", "2"),
            power: x("2"),
        };
        // (b² − 1) in [−1, 3], times [1, 3]
        assert_eq!(
            square.unrounded(n("0")),
            Ok(within("0", "-3", "9")),
            "a hull"
        );
    }

    #[test]
    fn a_grid_finer_than_the_cap_is_walked() {
        // L §5.18 step 2, pick P23: m = a + u × ⌊(b − a) / 2u⌋, whatever the digits of u
        let coarse = Precision::of(&n("0.3"));
        assert_eq!(coarse.divides(&n("1"), &n("2.2")), Ok(true), "four steps");
        assert_eq!(coarse.divides(&n("1"), &n("2")), Ok(false), "3 and a third");
        assert_eq!(coarse.middle(&n("1"), &n("2.5")), Ok(n("1.6")), "⌊2.5⌋");
        assert_eq!(coarse.is_under(&n("1"), &n("1.3")), Ok(false), "one step");
        assert_eq!(coarse.is_under(&n("1"), &n("1.6")), Ok(true), "two");
        assert_eq!(coarse.centre(&n("1")), Ok(n("1.15")), "half a step on");
        let fine = Precision::tenth(4200).expect("a step");
        assert_eq!(fine.divides(&n("0"), &n("1")), Ok(true), "1 is on its grid");
        assert_eq!(fine.divides(&n("0"), &n("1/3")), Ok(false), "1/3 isn't");
        assert_eq!(fine.middle(&n("0"), &n("1")), Ok(n("0.5")), "a short point");
        assert_eq!(
            fine.middle(&n("0"), &n("1/3")),
            Err(NumError::Digits),
            "a long one"
        );
        assert_eq!(fine.centre(&n("0")), Err(NumError::Digits), "u / 2");
    }

    #[test]
    fn a_whole_value_needs_no_step() {
        // L §7.3: pow(y, nn) with nn ≈ 2: the hull alone, no ± u/2
        let square = Function::Power {
            base: x("4"),
            power: within("2", "1.5", "2.5"),
        };
        assert_eq!(
            square.unrounded(n("16")),
            Ok(within("16", "8", "32")),
            "[8, 32]"
        );
        let plain = Function::Power {
            base: x("4"),
            power: x("2"),
        };
        assert_eq!(plain.unrounded(n("16")), Ok(x("16")), "exact arguments");
    }

    #[test]
    fn two_bounds_alike_are_one() {
        // #268 item 9: a pin's key tells ≈ from exact, and one interval from another
        let a = within("2", "1", "3");
        assert_eq!(a, within("2", "1", "3"), "the same interval");
        assert_ne!(a, within("2", "1", "4"), "another");
        assert_ne!(a, x("2"), "an exact value");
        assert_ne!(
            Bound(None),
            Bound(Some(Ends::point(n("2").to_big()))),
            "none"
        );
    }
}
