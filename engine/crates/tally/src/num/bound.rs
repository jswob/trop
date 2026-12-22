//! The error bound of a number that rests on rounded transcendentals: the interval that holds its true real value, run through exact arithmetic and through L §7.3's functions.
//! Spec: L §7.3 (the error bound: each rounded value r widened to [r − u/2, r + u/2]; interval
//! arithmetic over the expression as written; a transcendental of an interval takes the hull of
//! its exact values over it, then its own ± u/2; two significant digits, rounded up), §7.1 (the
//! 4 096-digit cap is a value's, never an interval's end's).
//! Twin: engine/tools/refcore/evaluate.py (`enc_arith`, `enc_neg`, `enc_abs`, `enc_pow`,
//! `extreme`), eval2.py (`m_corner_hull`, `m_round_real`), values.py (`bound_of`, `fmt_bound`).
//! Invariants: a value's interval holds its true real value, or is unbounded, which every later
//! operation keeps; the ends are rationals the digit cap doesn't reach, held by one rule
//! ([`Ends::kept`], pick P23); a value that rests on no rounded transcendental carries none; an
//! end is a function of the text alone, never of the precision a rounding was decided at (#268
//! items 4, 5, 22).

use super::big::{Big, BigRat};
use super::enclose::{Enclosure, level, words_for};
use super::rational::{Num, NumError};
use super::real::{CAP_BITS, Real};
use super::text::two_digits_up;
use core::cmp::Ordering;

/// The bits a hull's end is finer than the step of its `to` (pick P12, #268 item 22).
const FINER_BITS: u32 = 64;
/// The bits after the point of a hull's end where no `to` gives a step: refcore's first
/// precision. L §7.3.
const BARE_BITS: u32 = 96;
/// The most decimal places a step is taken at. A finer 10^−N rounds every value as this one
/// does: a decimal under the digit cap has at most 13 606 places, and what isn't one is past
/// the cap, or undecided at [`CAP_BITS`] bits. L §7.1, §7.3.
const MOST_PLACES: u32 = 65_536;
/// The most bits the denominator of an end that is held exactly has; a longer end is rounded
/// outward to a multiple of 2^−[`CAP_BITS`] (pick P23, #268 item 5). The ends of the finest
/// step, u = 10^−65 536 on the grid u / 2^64, have 217 770. L §7.3.
const LONGEST_END: u64 = 262_144;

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
struct Ends {
    /// The low end.
    lo: BigRat,
    /// The high end.
    hi: BigRat,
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

/// A function of L §7.3 or §3.3 at its arguments, each a value with its bound.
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
    fn point(q: BigRat) -> Ends {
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

    /// The one point it is, if it is one. L §7.3.
    fn as_point(&self) -> Option<&BigRat> {
        (self.lo == self.hi).then_some(&self.lo)
    }

    /// The two ends. L §7.3.
    fn both(&self) -> [&BigRat; 2] {
        [&self.lo, &self.hi]
    }

    /// The sums of a value of each. L §7.3.
    fn plus(&self, o: &Ends) -> Result<Option<Ends>, NumError> {
        Ok(Some(Ends {
            lo: self.lo.add(&o.lo)?,
            hi: self.hi.add(&o.hi)?,
        }))
    }

    /// The products of a value of each: at the ends' four. L §7.3.
    fn times(&self, o: &Ends) -> Result<Option<Ends>, NumError> {
        let mut products = Vec::with_capacity(4);
        for x in self.both() {
            for y in o.both() {
                products.push(x.mul(y)?);
            }
        }
        Ends::hull(&products)
    }

    /// The quotients of a value of each; none where the divisor may be 0, for there the
    /// operation has no value. L §7.3.
    fn over(&self, o: &Ends) -> Result<Option<Ends>, NumError> {
        match o.inverses()? {
            Some(inverses) => self.times(&inverses),
            None => Ok(None),
        }
    }

    /// The reciprocals; none where 0 lies in it. L §7.3.
    fn inverses(&self) -> Result<Option<Ends>, NumError> {
        if self.holds_zero() {
            return Ok(None);
        }
        Ok(Some(Ends {
            lo: self.hi.recip()?,
            hi: self.lo.recip()?,
        }))
    }

    /// Each value less 1. L §3.3, §7.3.
    fn less_one(&self) -> Result<Ends, NumError> {
        let less = one().neg()?;
        Ok(Ends {
            lo: self.lo.add(&less)?,
            hi: self.hi.add(&less)?,
        })
    }

    /// The negations. L §7.3.
    fn negated(&self) -> Result<Ends, NumError> {
        Ok(Ends {
            lo: self.hi.neg()?,
            hi: self.lo.neg()?,
        })
    }

    /// The sizes, 0 the least where it lies inside. L §7.3.
    fn sizes(&self) -> Result<Option<Ends>, NumError> {
        let mut points = Vec::with_capacity(3);
        for x in self.both() {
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

    /// The `k`-th powers, k whole: at the ends, and at 0 where it lies inside; none for a power
    /// below 0 of an interval holding 0, or for one past every size ([`raised_end`]). L §7.3.
    fn raised(&self, k: &Big) -> Result<Option<Ends>, NumError> {
        let base = if k.is_negative() {
            self.inverses()?
        } else {
            Some(self.clone())
        };
        let Some(base) = base else {
            return Ok(None);
        };
        let times = k.abs();
        let mut points = Vec::with_capacity(5);
        for x in base.both() {
            let Some((below, above)) = raised_end(x, &times)? else {
                return Ok(None);
            };
            points.push(below);
            points.push(above);
        }
        if base.holds_zero() && !times.is_zero() {
            points.push(zero());
        }
        Ends::hull(&points)
    }

    /// It as a value carries it, by one rule that reads each end alone (pick P23, #268 item 5):
    /// none where an end passes 2^[`CAP_BITS`] in size, and an end that is only long, past
    /// [`LONGEST_END`], rounded outward. L §7.3.
    fn kept(self) -> Result<Option<Ends>, NumError> {
        if passes(&self.lo)? || passes(&self.hi)? {
            return Ok(None);
        }
        let (lo, _) = around(self.lo)?;
        let (_, hi) = around(self.hi)?;
        Ok(Some(Ends { lo, hi }))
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
    fn held(&self) -> Option<Ends> {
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
    fn bounded(q: Num, ends: Option<Ends>) -> Result<Approx, NumError> {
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

    /// The interval of its powers to the exact whole `k`. L §7.1, §7.3.
    fn powers(&self, k: &Num) -> Result<Option<Ends>, NumError> {
        match self.held() {
            Some(ends) => ends.raised(k.to_big().numer()),
            None => Ok(None),
        }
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
        let at = real.nearest_at(&step.0, CAP_BITS)?;
        let hull = if self.arguments().iter().any(|x| x.is_approx()) {
            self.hull(&step.grid()?)?
        } else if at.exact {
            return Ok(Approx::exact(at.q));
        } else {
            Some(Ends::point(at.q.to_big()))
        };
        let ends = match hull {
            Some(ends) => Some(ends.widened(&step.half()?)?),
            None => None,
        };
        Approx::bounded(at.q, ends)
    }

    /// `q`, the function's exact value at its arguments, which needs no `to u`, with the hull
    /// alone: under one exact whole power its ends are rationals, taken as they are (pick P23);
    /// under an approximate power they stand on the grid 2^−96. L §7.3.
    ///
    /// # Errors
    ///
    /// A number error of the kernel's own.
    pub fn unrounded(&self, q: Num) -> Result<Approx, NumError> {
        if !self.arguments().iter().any(|x| x.is_approx()) {
            return Ok(Approx::exact(q));
        }
        let ends = match self {
            Function::Power { base, power } if is_whole(power) => base.powers(&power.q)?,
            Function::Growth { of, base, power } if is_whole(power) => {
                match (of.held(), base.powers(&power.q)?) {
                    (Some(of), Some(grown)) => of.times(&grown.less_one()?)?,
                    (None, _) | (_, None) => None,
                }
            }
            Function::Exp(_)
            | Function::Ln(_)
            | Function::Sqrt(_)
            | Function::Power { .. }
            | Function::Growth { .. }
            | Function::Exact(_) => self.hull(&finer(&one(), BARE_BITS)?)?,
        };
        Approx::bounded(q, ends)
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
        }
    }

    /// The hull of the function's exact values over its arguments' intervals, each end that
    /// isn't a known rational rounded outward to `grid` (pick P12); none where the function
    /// has no value somewhere in them. L §7.3.
    ///
    /// Each function is monotone in each argument, so its extremes stand at the intervals'
    /// ends; a whole power's stands at a base of 0 too, where that lies inside.
    fn hull(&self, grid: &BigRat) -> Result<Option<Ends>, NumError> {
        let mut held = Vec::with_capacity(3);
        for x in self.arguments() {
            let Some(ends) = x.held() else {
                return Ok(None);
            };
            held.push(ends);
        }
        let corners = match (self, held.as_slice()) {
            (Function::Exact(_), [v]) => return Ok(Some(v.clone())),
            (Function::Exp(_), [x]) => at_ends(x, Real::exp_at)?,
            (Function::Ln(_), [x]) if above_zero(&x.lo) => at_ends(x, Real::ln_at)?,
            (Function::Sqrt(_), [x]) if !x.lo.numer().is_negative() => at_ends(x, Real::sqrt_at)?,
            (Function::Ln(_) | Function::Sqrt(_), [_]) => return Ok(None),
            (Function::Power { .. }, [base, power]) => match powers(base, power)? {
                Some(corners) => corners,
                None => return Ok(None),
            },
            (Function::Growth { .. }, [of, base, power]) => match powers(base, power)? {
                Some(corners) => grown(of, &corners)?,
                None => return Ok(None),
            },
            _ => return Err(NumError::Invariant),
        };
        let mut points = Vec::with_capacity(corners.len());
        for corner in &corners {
            let Some((lo, hi)) = corner.between(grid)? else {
                return Ok(None);
            };
            points.push(lo);
            points.push(hi);
        }
        Ends::hull(&points)
    }
}

/// `f` at the interval's two ends. L §7.3.
fn at_ends(x: &Ends, f: fn(&BigRat) -> Result<Real, NumError>) -> Result<Vec<Real>, NumError> {
    Ok(vec![f(&x.lo)?, f(&x.hi)?])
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
    for x in base.both() {
        for q in power.both() {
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
    for p in of.both() {
        for e in corners {
            out.push(e.clone().affine_at(p, &p.neg()?)?);
        }
    }
    Ok(out)
}

/// high − low, uncapped. L §5.18.
fn apart(low: &Num, high: &Num) -> Result<BigRat, NumError> {
    high.to_big().add(&low.to_big().neg()?)
}

/// Whether a power is one exact whole number. L §7.3.
fn is_whole(power: &Approx) -> bool {
    !power.is_approx() && power.q.is_integer()
}

/// Whether an end passes 2^[`CAP_BITS`] in size. L §7.3 (pick P23).
fn passes(end: &BigRat) -> Result<bool, NumError> {
    // |end| < 2^(level + 1), so the lengths alone settle all but the largest
    if level(end)? < i64::from(CAP_BITS) {
        return Ok(false);
    }
    let most = end.denom().raise(words_for(CAP_BITS)?)?;
    Ok(end.numer().abs().order(&most) == Ordering::Greater)
}

/// An end twice, as it is; one whose denominator is past [`LONGEST_END`] bits, the multiples of
/// 2^−[`CAP_BITS`] around it. L §7.3 (pick P23).
fn around(end: BigRat) -> Result<(BigRat, BigRat), NumError> {
    if end.denom().bits() <= LONGEST_END {
        return Ok((end.clone(), end));
    }
    fractions(&Enclosure::rational(&end, words_for(CAP_BITS)?)?)
}

/// An enclosure's two ends as fractions. L §7.3.
fn fractions(e: &Enclosure) -> Result<(BigRat, BigRat), NumError> {
    let unit = e.one()?;
    Ok((BigRat::new(e.lo(), &unit)?, BigRat::new(e.hi(), &unit)?))
}

/// x^`times`, `times` 0 or more, between two ends: itself twice where its parts stay within
/// [`LONGEST_END`] bits, else by squarings on the grid 2^−[`CAP_BITS`], each outward. None for
/// a power certain to pass 2^[`LONGEST_END`], which no principal a number holds brings back
/// under 2^[`CAP_BITS`]. L §7.3 (pick P23).
fn raised_end(x: &BigRat, times: &Big) -> Result<Option<(BigRat, BigRat)>, NumError> {
    let longest = x.numer().bits().max(x.denom().bits());
    let bits = times.to_u64().and_then(|k| longest.checked_mul(k));
    if bits.is_some_and(|bits| bits <= LONGEST_END) {
        let exp = times.to_u64().and_then(|k| u32::try_from(k).ok());
        let power = x.power(exp.ok_or(NumError::Invariant)?)?;
        return Ok(Some((power.clone(), power)));
    }
    let words = words_for(CAP_BITS)?;
    let most = LONGEST_END
        .checked_add(CAP_BITS.into())
        .ok_or(NumError::Invariant)?;
    let two = Big::from_u128(2);
    let mut power = Enclosure::rational(&one(), words)?;
    let mut square = Enclosure::quotient(&x.numer().abs(), x.denom(), words)?;
    let mut rest = times.clone();
    while !rest.is_zero() {
        // where the square is over 1, the power is at least the square
        if square.lo().bits() > most {
            return Ok(None);
        }
        if !rest.rem_floor(&two)?.is_zero() {
            power = power.mul(&square)?;
        }
        rest = rest.div_floor(&two)?;
        if !rest.is_zero() {
            square = square.mul(&square)?;
        }
    }
    if x.numer().is_negative() && !times.rem_floor(&two)?.is_zero() {
        power = power.neg()?;
    }
    fractions(&power).map(Some)
}

/// 0 as a fraction. L §7.1.
fn zero() -> BigRat {
    BigRat::from_reduced_i128(0, 1)
}

/// 1 as a fraction. L §7.1.
fn one() -> BigRat {
    BigRat::from_reduced_i128(1, 1)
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
fn lesser(a: BigRat, b: BigRat) -> Result<BigRat, NumError> {
    Ok(if a.compare(&b)? == Ordering::Greater {
        b
    } else {
        a
    })
}

/// The greater of two, the first of equals. L §7.1.
fn greater(a: BigRat, b: BigRat) -> Result<BigRat, NumError> {
    Ok(if a.compare(&b)? == Ordering::Less {
        b
    } else {
        a
    })
}

#[cfg(test)]
mod tests {
    use super::{Approx, Bound, Ends, Extreme, Function, Precision, one, zero};
    use crate::num::big::{Big, BigRat};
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
        // pick P23 (#268 item 5): unbounded past 2^65 536; a denominator past 2^18 bits outward
        let two = |bits: u32| BigRat::integer(Big::pow(2, bits).expect("a power of two"));
        let part = |bits: u32| two(bits).recip().expect("its reciprocal");
        let plus = |a: &BigRat, b: &BigRat| a.add(b).expect("a sum");
        let held = |lo: &BigRat, hi: &BigRat| {
            let ends = Ends {
                lo: lo.clone(),
                hi: hi.clone(),
            };
            Approx::bounded(n("0"), Some(ends)).expect("held").held()
        };
        let (none, most) = (zero(), two(65_536));
        let as_is = |lo: &BigRat, hi: &BigRat| {
            Some(Ends {
                lo: lo.clone(),
                hi: hi.clone(),
            })
        };
        assert_eq!(held(&none, &most), as_is(&none, &most), "2^65 536 itself");
        assert_eq!(held(&none, &plus(&most, &part(1))), None, "past it");
        let least = most.neg().expect("its negative");
        assert_eq!(held(&least, &none), as_is(&least, &none), "−2^65 536");
        let under = plus(&least, &part(1).neg().expect("−1/2"));
        assert_eq!(held(&under, &none), None, "past it below 0");
        let long = part(262_143);
        assert_eq!(held(&long, &long), as_is(&long, &long), "2^18 bits");
        let longer = plus(&one(), &part(262_144));
        assert_eq!(
            held(&longer, &longer),
            as_is(&one(), &plus(&one(), &part(65_536))),
            "longer: outward"
        );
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
        // pick P23: only a size past 2^65 536 takes it, never a length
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
