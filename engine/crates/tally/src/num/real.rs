//! A transcendental value held as its closed form, and its correct rounding to a step.
//! Spec: L §7.3 (`to u`: the exact result correctly rounded, ties half-even; refused within
//! 2^−65536 of a cell's edge), §7.1 (the 4 096-digit cap), §3.3 (a rate's a × E + b).
//! Twin: engine/tools/refcore/reals.py (`Real`, `round_to`).
//! Invariants: a value that is a multiple of the step, exactly on a cell's edge, or more than
//! 2^−65536 from every edge of its cell, is rounded; any other is `NumError::Undecided` (only a
//! step finer than 2^−65535 tells the first kind from the rest). Either is given only when it is
//! proven: from the value itself where it is a known rational, else from an enclosure.
//!
//! Why no digit can be wrong: an enclosure holds the true value (`enclose.rs`, `series.rs`),
//! and the test of its two ends against the edges is exact arithmetic. Why the refusal can't
//! depend on how a value was computed: the limit is measured from the value, so an enclosure
//! that proves neither side of it is only refined, whatever its precision.

use super::big::{Big, BigRat, Side};
use super::discrete::Chance;
use super::enclose::{Enclosure, bits_of, level, total, whole_bits, words_for};
use super::exact::rational_power;
use super::gamma::Gamma;
use super::normal::Normal;
use super::quantile::Quantile;
use super::rational::{Num, NumError};
use super::series::{self, Budget};
use core::cmp::Ordering;

/// The limit in a run: a value off a cell's edge by at most 2^−65536 is refused. L §7.3.
pub const CAP_BITS: u32 = 65_536;
/// The first precision past the step's own bits. L §7.3.
const FIRST_BITS: u32 = 64;
/// The bits of a value that no step can round under the digit cap: at 2^13 611 or more, over
/// twice 10^4096, half of any step (a step is below 10^4096) still leaves more. L §7.1.
const PAST_CAP_BITS: i64 = 13_612;

/// A real value a × E + b: E one of L §7.3's functions of a rational, a and b rationals.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Real {
    /// The function and its argument.
    form: Form,
    /// The factor a.
    a: BigRat,
    /// The term b.
    b: BigRat,
}

/// A value rounded to a step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rounded {
    /// The multiple of the step nearest the value, a tie to the even one.
    pub q: Num,
    /// Whether the value itself is `q`: a known rational the step leaves unchanged.
    pub exact: bool,
}

/// Where a value stands, for an interval's end. L §7.3 (pick P25).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Place {
    /// Certain to pass 2^[`CAP_BITS`]; the caller judges one near it.
    Past,
    /// Between these two, and no more bits bring them closer: a rational held as it is, twice;
    /// or, where [`CAP_BITS`] bits after the point don't tell its size, that precision's ends,
    /// for the caller's floor.
    Between(BigRat, BigRat),
    /// On one side of 0, from 2^(size − 1) up to 2^size in size.
    Sized(i64),
}

/// The function E, its trivially rational values taken out.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Form {
    /// A rational known when the value was made: exp(0), ln(1), a power of 0 or of 1.
    Known(BigRat),
    /// ln x, x above 0 and not 1.
    Ln(BigRat),
    /// √x, x above 0.
    Sqrt(BigRat),
    /// e^y for the exponent y, never 0.
    Power {
        /// What y is.
        exponent: Exponent,
        /// The whole numbers around y.
        span: Span,
    },
    /// A normal's or a lognormal's, at no point where it is known to be rational.
    Normal(Normal),
    /// A gamma's or a Poisson's, at no point where it is known to be rational.
    Gamma(Gamma),
    /// A binomial's or a negative binomial's, a rational not worked out yet: its work is told
    /// first ([`Real::work`]).
    Chance(Chance),
    /// A standard normal's or a gamma's quantile, at no level where it is known to be rational.
    Quantile(Quantile),
}

/// The exponent y of a value e^y.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Exponent {
    /// y = x, for exp(x).
    Plain(BigRat),
    /// y = q × ln x, for x^q with x above 0 and not 1, q not 0.
    OfLog {
        /// The base.
        x: BigRat,
        /// The power.
        q: BigRat,
    },
    /// y = m + s × z, for a lognormal's quantile, z being the standard normal's.
    OfQuantile {
        /// z, boxed: every other value is two rationals at most.
        z: Box<Quantile>,
        /// The deviation of the log.
        s: BigRat,
        /// Its mean.
        m: BigRat,
    },
}

/// Two whole numbers with floor ≤ y ≤ ceil.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Span {
    /// The one below.
    floor: Big,
    /// The one above.
    ceil: Big,
}

impl Real {
    /// `exp(x)`. L §7.3.
    ///
    /// # Errors
    ///
    /// A number error of the kernel's own.
    pub fn exp(x: &Num) -> Result<Real, NumError> {
        Real::exp_at(&x.to_big())
    }

    /// [`Real::exp`] at an uncapped rational, an interval's end. L §7.3.
    pub(super) fn exp_at(x: &BigRat) -> Result<Real, NumError> {
        if x.numer().is_zero() {
            return Ok(Real::known(whole(1)));
        }
        Real::power(Exponent::Plain(x.clone()))
    }

    /// `ln(x)`; `RUN-DOMAIN` for an x of 0 or less. L §7.3.
    ///
    /// # Errors
    ///
    /// `NumError::Domain`.
    pub fn ln(x: &Num) -> Result<Real, NumError> {
        Real::ln_at(&x.to_big())
    }

    /// [`Real::ln`] at an uncapped rational, an interval's end. L §7.3.
    pub(super) fn ln_at(x: &BigRat) -> Result<Real, NumError> {
        if x.numer().is_zero() || x.numer().is_negative() {
            return Err(NumError::Domain);
        }
        if x == &whole(1) {
            return Ok(Real::known(whole(0)));
        }
        Ok(Real::plain(Form::Ln(x.clone())))
    }

    /// `sqrt(x)`; `RUN-DOMAIN` for an x below 0. L §7.3.
    ///
    /// # Errors
    ///
    /// `NumError::Domain`.
    pub fn sqrt(x: &Num) -> Result<Real, NumError> {
        Real::sqrt_at(&x.to_big())
    }

    /// [`Real::sqrt`] at an uncapped rational, an interval's end. L §7.3.
    pub(super) fn sqrt_at(x: &BigRat) -> Result<Real, NumError> {
        if x.numer().is_negative() {
            return Err(NumError::Domain);
        }
        if x.numer().is_zero() {
            return Ok(Real::known(whole(0)));
        }
        Ok(Real::plain(Form::Sqrt(x.clone())))
    }

    /// `pow(x, q)` for any rational q; a whole one takes an x below 0 too, whose power is its
    /// size's with the sign an odd q keeps. `RUN-DIV` for 0 to a power below 0, `RUN-DOMAIN`
    /// for an x below 0 to a power that isn't whole. L §7.3, §7.1.
    ///
    /// # Errors
    ///
    /// `NumError::Div`, `NumError::Domain`.
    pub fn pow(x: &Num, q: &Num) -> Result<Real, NumError> {
        Real::pow_at(&x.to_big(), &q.to_big())
    }

    /// [`Real::pow`] at uncapped rationals, intervals' ends. L §7.3.
    pub(super) fn pow_at(x: &BigRat, q: &BigRat) -> Result<Real, NumError> {
        if q.numer().is_zero() {
            return Ok(Real::known(whole(1)));
        }
        if x.numer().is_zero() {
            if q.numer().is_negative() {
                return Err(NumError::Div);
            }
            return Ok(Real::known(whole(0)));
        }
        if !x.numer().is_negative() {
            return Real::positive_power(x.clone(), q.clone());
        }
        if q.denom() != &Big::from_u128(1) {
            return Err(NumError::Domain);
        }
        let size = Real::positive_power(x.neg()?, q.clone())?;
        if is_odd(q.numer())? {
            return size.affine_at(&whole(1).neg()?, &whole(0));
        }
        Ok(size)
    }

    /// The rational `v` as a value: what exact arithmetic gives and a `to u` rounds. L §7.3.
    pub(super) fn known(v: BigRat) -> Real {
        Real::plain(Form::Known(v))
    }

    /// A normal's function, its value at 0 taken out by the caller. L §5.16, §7.3.
    pub(super) fn normal(v: Normal) -> Real {
        Real::plain(Form::Normal(v))
    }

    /// A gamma's function, its value at 0 taken out by the caller. L §5.16, §7.3.
    pub(super) fn gamma(v: Gamma) -> Real {
        Real::plain(Form::Gamma(v))
    }

    /// A binomial's or a negative binomial's chance, worked out by [`Real::worked_out`].
    /// L §5.16.
    pub(super) fn chance(v: Chance) -> Real {
        Real::plain(Form::Chance(v))
    }

    /// The value with its chance worked out, its work taken off `budget` first; any other as
    /// it is. L §5.16, §7.3.
    pub(super) fn worked_out(self, budget: &mut Budget) -> Result<Real, NumError> {
        let Form::Chance(chance) = &self.form else {
            return Ok(self);
        };
        budget.take(chance.work()?)?;
        let form = Form::Known(chance.value()?);
        Ok(Real { form, ..self })
    }

    /// The work of the value to `bits` bits: of a chance, whatever they are, and of a series
    /// of a distribution's function. The other forms are counted as none, whatever their
    /// arguments: a power, a root or a logarithm to all of [`CAP_BITS`] takes well under a
    /// call's [`series::MOST_WORK`], and a quantile tells its own at each enclosure, against
    /// the same limit ([`Quantile::enclosure`]). L §7.3 (which only sets what isn't built).
    pub(super) fn work(&self, bits: u32) -> Result<u64, NumError> {
        let finer = total(&[bits, whole_bits(&self.a)?])?;
        match &self.form {
            Form::Chance(v) => v.work(),
            Form::Normal(v) => v.work(finer),
            Form::Gamma(v) => v.work(finer),
            Form::Known(_)
            | Form::Ln(_)
            | Form::Sqrt(_)
            | Form::Power { .. }
            | Form::Quantile(_) => Ok(0),
        }
    }

    /// The work of the first enclosure that is judged against `step`, or put on it as a grid.
    /// L §7.3 (as [`Real::work`]).
    pub(super) fn first_work(&self, step: &BigRat) -> Result<u64, NumError> {
        self.work(first_bits(step, CAP_BITS)?)
    }

    /// Whether the value is a rational that needs no `to u`. L §5.16, §7.3.
    pub(super) fn is_known(&self) -> bool {
        matches!(self.form, Form::Known(_) | Form::Chance(_))
    }

    /// A standard quantile, its value at a level of ½ taken out by the caller. L §5.16, §7.3.
    pub(super) fn quantile(v: Quantile) -> Real {
        Real::plain(Form::Quantile(v))
    }

    /// e^(m + s × z) for the standard normal's quantile z: a lognormal's. L §5.16, §7.3.
    pub(super) fn exp_of_quantile(z: Quantile, s: &BigRat, m: &BigRat) -> Result<Real, NumError> {
        let (z, s, m) = (Box::new(z), s.clone(), m.clone());
        Real::power(Exponent::OfQuantile { z, s, m })
    }

    /// The value where it was a known rational when it was made, so that it needs no `to u`;
    /// none for another. L §5.16, §7.3.
    ///
    /// # Errors
    ///
    /// `NumError::Digits` for one past the 4 096-digit cap.
    pub fn exact(&self) -> Result<Option<Num>, NumError> {
        self.rational()?.map(Num::from_big).transpose()
    }

    /// [`Real::exact`]'s value, uncapped. L §5.16, §7.1 (a course's chance has no cap).
    pub(super) fn rational(&self) -> Result<Option<BigRat>, NumError> {
        let v = match &self.form {
            Form::Known(v) => v.clone(),
            Form::Chance(v) => v.value()?,
            Form::Ln(_)
            | Form::Sqrt(_)
            | Form::Power { .. }
            | Form::Normal(_)
            | Form::Gamma(_)
            | Form::Quantile(_) => return Ok(None),
        };
        v.mul(&self.a)?.add(&self.b).map(Some)
    }

    /// a × self + b, exactly: `periodic` is E − 1, `accrue` p × (E − 1). A tie is judged on
    /// this value, not on E. L §3.3, §7.3.
    ///
    /// # Errors
    ///
    /// A number error of the kernel's own.
    pub fn affine(self, a: &Num, b: &Num) -> Result<Real, NumError> {
        self.affine_at(&a.to_big(), &b.to_big())
    }

    /// [`Real::affine`] at uncapped rationals, an interval's ends. L §3.3, §7.3.
    pub(super) fn affine_at(self, a: &BigRat, b: &BigRat) -> Result<Real, NumError> {
        if a.numer().is_zero() {
            return Ok(Real::known(b.clone()));
        }
        Ok(Real {
            form: self.form,
            a: self.a.mul(a)?,
            b: self.b.mul(a)?.add(b)?,
        })
    }

    /// The value between two ends, for an interval: itself twice where it is a known rational of
    /// at most `longest` bits a part, else the two multiples of `grid` around it. None for a value certain to pass
    /// 2^[`CAP_BITS`]; the caller judges one near it (pick P25). An end is no value at a key, so
    /// the digit cap isn't asked (L §7.1; pick P16). L §7.3.
    ///
    /// # Errors
    ///
    /// A number error of the kernel's own.
    pub(super) fn between(
        &self,
        (grid, longest): (&BigRat, u32),
        budget: &mut Budget,
    ) -> Result<Option<(BigRat, BigRat)>, NumError> {
        if self.passes()? {
            return Ok(None);
        }
        if let Some(value) = self.known_rational(grid, 0)? {
            if is_longer(&value, longest) {
                let (below, above) =
                    multiples_around((value.numer(), value.numer()), value.denom(), grid)?;
                let low = BigRat::integer(below).mul(grid)?;
                return Ok(Some((low, BigRat::integer(above).mul(grid)?)));
            }
            return Ok(Some((value.clone(), value)));
        }
        self.around(grid, CAP_BITS, budget).map(Some)
    }

    /// Where the value stands, for an interval's end that no `to u` gives a grid; a rational of
    /// more than `longest` bits isn't held as it is. L §7.3 (pick P25).
    ///
    /// # Errors
    ///
    /// A number error of the kernel's own.
    pub(super) fn place(&self, longest: u32, budget: &mut Budget) -> Result<Place, NumError> {
        if self.passes()? {
            return Ok(Place::Past);
        }
        let finest = two_to(
            i64::from(longest)
                .checked_neg()
                .ok_or(NumError::Invariant)?,
        )?;
        if let Some(value) = self.known_rational(&finest, 0)? {
            if is_longer(&value, longest) {
                return rational_size(&value).map(Place::Sized);
            }
            return Ok(Place::Between(value.clone(), value));
        }
        let mut near = FIRST_BITS;
        loop {
            budget.take(self.work(near)?)?;
            let e = self.enclosure(near)?;
            if let Some(size) = size(&e)? {
                return Ok(Place::Sized(size));
            }
            if near == CAP_BITS {
                let one = e.one()?;
                let low = BigRat::new(e.lo(), &one)?;
                return Ok(Place::Between(low, BigRat::new(e.hi(), &one)?));
            }
            near = doubled(near, CAP_BITS)?;
        }
    }

    /// The size, as [`Place::Sized`] counts it, of the greater of a value of this `size` and its
    /// term b: E − 1 is small beside the E it is worked out from. L §3.3, §7.3 (pick P29).
    ///
    /// # Errors
    ///
    /// A number error of the kernel's own.
    pub(super) fn scale(&self, size: i64) -> Result<i64, NumError> {
        if self.b.numer().is_zero() {
            return Ok(size);
        }
        rational_size(&self.b).map(|of_b| of_b.max(size))
    }

    /// The two numbers of `bits` leading bits around a value [`Place::Sized`] at this `size`,
    /// exactly for a rational, and for any other worked out to 64 bits more than theirs. L §7.3
    /// (picks P25, P29).
    ///
    /// # Errors
    ///
    /// A number error of the kernel's own.
    pub(super) fn leading(
        &self,
        size: i64,
        bits: u32,
        budget: &mut Budget,
    ) -> Result<(BigRat, BigRat), NumError> {
        let grid = two_to(size.checked_sub(bits.into()).ok_or(NumError::Invariant)?)?;
        if let Some(value) = self.known_rational(&grid, 0)? {
            // too long to be held, so it stands on no multiple of the grid
            let below = floor_in(value.numer(), value.denom(), &grid)?;
            let low = BigRat::integer(below).mul(&grid)?;
            let high = low.add(&grid)?;
            return Ok((low, high));
        }
        // the grid is 2^−(CAP_BITS + bits) at the finest
        let last = CAP_BITS.checked_mul(2).ok_or(NumError::Invariant)?;
        self.around(&grid, last, budget)
    }

    /// The two multiples of `grid` around the value, found as [`Real::nearest`] finds a cell, so
    /// they are the value's and the grid's alone; where the precision `last` still leaves it on
    /// two sides of a multiple, those around its enclosure there. A value that isn't known as
    /// a rational is on no multiple, so an enclosure may end on one and still have a cell of
    /// its own: 1 less a far tail's. L §7.3.
    fn around(
        &self,
        grid: &BigRat,
        last: u32,
        budget: &mut Budget,
    ) -> Result<(BigRat, BigRat), NumError> {
        let one_more = Big::from_u128(1);
        let mut bits = first_bits(grid, last)?;
        loop {
            budget.take(self.work(bits)?)?;
            let e = self.enclosure(bits)?;
            let (below, above) = multiples_around((e.lo(), e.hi()), &e.one()?, grid)?;
            let next = below.add(&one_more)?;
            if above.order(&next) != Ordering::Greater || bits == last {
                let above = if above == below { next } else { above };
                let low = BigRat::integer(below).mul(grid)?;
                return Ok((low, BigRat::integer(above).mul(grid)?));
            }
            bits = doubled(bits, last)?;
        }
    }

    /// Whether the value is certain to pass 2^[`CAP_BITS`]. L §7.3.
    fn passes(&self) -> Result<bool, NumError> {
        let past = CAP_BITS.checked_add(1).ok_or(NumError::Invariant)?;
        self.at_least(past.into())
    }

    /// Two rationals around the value, at most 2^(3 − `bits`) apart, each a whole number of
    /// 2^−32w for the fewest words w that hold `bits`. L §7.3.
    ///
    /// # Errors
    ///
    /// `NumError::Digits` where the value or an end passes the 4 096-digit cap: an end does
    /// from about 13 600 `bits`.
    pub fn enclose(&self, bits: u32) -> Result<(Num, Num), NumError> {
        self.under_the_cap()?;
        let e = self.enclosure(bits)?.rescale(words_for(bits)?)?;
        let one = e.one()?;
        let low = Num::from_big(BigRat::new(e.lo(), &one)?)?;
        let high = Num::from_big(BigRat::new(e.hi(), &one)?)?;
        Ok((low, high))
    }

    /// The value correctly rounded to `step`, a tie to the even multiple, where it is a multiple
    /// of `step`, exactly on an edge of its cell, or more than the limit, 2^−`cap_bits`, from
    /// both ([`CAP_BITS`] in a run). L §7.3.
    ///
    /// 1. A value past the digit cap whatever its rounding is refused before any refining.
    /// 2. A value that is a known rational is judged by itself.
    /// 3. Any other is off every edge, and no multiple. Where half of `step` is at most the limit,
    ///    no point of a cell is farther than that from an edge: it is refused.
    /// 4. Else its enclosure at W bits is judged, W growing from 64 more than the step's own bits
    ///    (`finer`) until the enclosure proves on which side of the limit the value is. W passes
    ///    `cap_bits` only for a value nearer to the limit itself than the enclosure is wide.
    ///
    /// **That ends in a run.** A value exactly at the limit is a rational, looked for once W is
    /// `cap_bits`; any other is some way off it, and W stops about there. (A normal's or a
    /// gamma's value isn't known to be irrational; none is known at the limit.) The way would be
    /// as short as a × E can be only where b alone is at the limit, and then 2^65536 divides
    /// 2 × (the step's denominator) × (b's). In a run it can't: a step this far has fewer than
    /// 19 730 twos, and b fewer than 40 822 after two [`Real::affine`] calls. So no more than two
    /// on one value.
    ///
    /// # Errors
    ///
    /// `NumError::Domain` for a step that isn't positive, `NumError::Digits` for a result past
    /// the 4 096-digit cap, `NumError::Undecided` for a value off an edge by at most the limit.
    pub fn nearest(&self, step: &Num, cap_bits: u32) -> Result<Rounded, NumError> {
        self.nearest_at(&step.to_big(), cap_bits, &mut Budget::whole())
    }

    /// What refuses the value at `step` whatever it is, with nothing of it worked out: steps 1
    /// and 3 of [`Real::nearest`] and a step that isn't positive. L §7.3.
    pub(super) fn refused_at(&self, step: &BigRat, cap_bits: u32) -> Result<(), NumError> {
        if step.numer().is_zero() || step.numer().is_negative() {
            return Err(NumError::Domain);
        }
        self.under_the_cap()?;
        let off_every_edge = match &self.form {
            Form::Ln(_)
            | Form::Normal(_)
            | Form::Gamma(_)
            | Form::Quantile(_)
            | Form::Power {
                exponent: Exponent::Plain(_) | Exponent::OfQuantile { .. },
                ..
            } => true,
            Form::Known(_)
            | Form::Chance(_)
            | Form::Sqrt(_)
            | Form::Power {
                exponent: Exponent::OfLog { .. },
                ..
            } => false,
        };
        if off_every_edge && is_within(step, cap_bits)? {
            return Err(NumError::Undecided);
        }
        Ok(())
    }

    /// [`Real::nearest`] at an uncapped step, which is no value at a key (L §7.1; pick P17),
    /// each enclosure's work taken off `budget` first. L §7.3.
    pub(super) fn nearest_at(
        &self,
        step: &BigRat,
        cap_bits: u32,
        budget: &mut Budget,
    ) -> Result<Rounded, NumError> {
        self.refused_at(step, cap_bits)?;
        if let Some(value) = self.known_rational(step, 0)? {
            return rounded_exactly(&value, step, cap_bits);
        }
        if is_within(step, cap_bits)? {
            return Err(NumError::Undecided);
        }
        let mut bits = first_bits(step, cap_bits)?;
        loop {
            budget.take(self.work(bits)?)?;
            if let Some(k) = decided(&self.enclosure(bits)?, step, cap_bits)? {
                let q = Num::from_big(BigRat::integer(k).mul(step)?)?;
                return Ok(Rounded { q, exact: false });
            }
            if bits == cap_bits
                && let Some(value) = self.known_rational(step, cap_bits)?
            {
                return rounded_exactly(&value, step, cap_bits);
            }
            bits = finer(bits, cap_bits)?;
        }
    }

    /// 1 × E + 0. L §7.3.
    fn plain(form: Form) -> Real {
        Real {
            form,
            a: whole(1),
            b: whole(0),
        }
    }

    /// e^y, with the whole numbers around y found once, from y to 64 bits. L §7.3.
    fn power(exponent: Exponent) -> Result<Real, NumError> {
        let y = exponent.enclosure(FIRST_BITS)?;
        let (floor, ceil) = y.whole_numbers()?;
        let span = Span { floor, ceil };
        Ok(Real::plain(Form::Power { exponent, span }))
    }

    /// x^q for an x above 0 and a q that isn't 0. L §7.3.
    fn positive_power(x: BigRat, q: BigRat) -> Result<Real, NumError> {
        if x == whole(1) {
            return Ok(Real::known(whole(1)));
        }
        Real::power(Exponent::OfLog { x, q })
    }

    /// `RUN-DIGITS` for a value certain to round past the cap, before it is computed: over
    /// 2^13 611, half a step less is still over 10^4096. L §7.1.
    fn under_the_cap(&self) -> Result<(), NumError> {
        if self.at_least(PAST_CAP_BITS)? {
            return Err(NumError::Digits);
        }
        Ok(())
    }

    /// Whether a power's value is certain to be over 2^(`bits` − 1), before it is computed, or
    /// a lognormal's greatest density over its point, e^(y − ln √(2π)), which is over e^(y − 1).
    /// From y ≥ floor and log₂ e > 36/25, |a × e^y| ≥ 2^p with p = 36/25 × floor + a whole
    /// number at most log₂|a|. Where p ≥ `bits` and |b| < 2^(p − 1), the value is over
    /// 2^(p − 1). L §7.1.
    fn at_least(&self, bits: i64) -> Result<bool, NumError> {
        let floor = match &self.form {
            Form::Power { span, .. } => span.floor.clone(),
            Form::Normal(Normal::Bell(y)) => {
                let below = y.numer().div_floor(y.denom())?;
                below.sub(&Big::from_u128(1))?
            }
            Form::Known(_)
            | Form::Chance(_)
            | Form::Ln(_)
            | Form::Sqrt(_)
            | Form::Normal(_)
            | Form::Gamma(_)
            | Form::Quantile(_) => return Ok(false),
        };
        if floor.is_negative() {
            return Ok(false);
        }
        // a floor too long for these products is past every size by itself
        let scaled = floor
            .to_i128()
            .and_then(|floor| i64::try_from(floor).ok())
            .and_then(|floor| floor.checked_mul(36))
            .and_then(|scaled| scaled.checked_div_euclid(25));
        let Some(e_least) = scaled else {
            return Ok(true);
        };
        let least = e_least
            .checked_add(level(&self.a)?)
            .and_then(|sum| sum.checked_sub(1));
        let Some(least) = least else {
            return Ok(true);
        };
        let past_b = i64::from(whole_bits(&self.b)?)
            .checked_add(1)
            .ok_or(NumError::Invariant)?;
        Ok(least >= past_b.max(bits))
    }

    /// The value where it is a rational that can stand on an edge or on a multiple of `step`,
    /// or off one by 2^−`off_bits`. Such a v = a × E + b has a denominator that divides
    /// 2^(1 + `off_bits`) × the step's, so E's divides that × (b's) × (a's numerator): a perfect
    /// power with a longer one is left to the enclosures, which decide it. L §7.3.
    fn known_rational(&self, step: &BigRat, off_bits: u32) -> Result<Option<BigRat>, NumError> {
        let longest = [step.denom(), self.b.denom(), self.a.numer()]
            .iter()
            .try_fold(1_u64, |sum, part| sum.checked_add(part.bits()))
            .and_then(|sum| sum.checked_add(off_bits.into()))
            .ok_or(NumError::Invariant)?;
        let e = match &self.form {
            Form::Known(v) => Some(v.clone()),
            Form::Chance(v) => Some(v.value()?),
            Form::Sqrt(x) => {
                let half = BigRat::from_reduced_i128(1, 2);
                rational_power(x, &half, longest)?
            }
            Form::Power {
                exponent: Exponent::OfLog { x, q },
                ..
            } => rational_power(x, q, longest)?,
            // e^x for x ≠ 0 and ln x for x ≠ 1 are transcendental (Lindemann); a normal's or a
            // gamma's value isn't known to be, and one on an edge ends refused, never guessed
            Form::Ln(_)
            | Form::Normal(_)
            | Form::Gamma(_)
            | Form::Quantile(_)
            | Form::Power {
                exponent: Exponent::Plain(_) | Exponent::OfQuantile { .. },
                ..
            } => None,
        };
        match e {
            Some(e) => Ok(Some(e.mul(&self.a)?.add(&self.b)?)),
            None => Ok(None),
        }
    }

    /// The value between two ends about 2^−`bits` apart: E's enclosure, finer by a's own bits,
    /// times a, plus b, each outward. L §7.3.
    fn enclosure(&self, bits: u32) -> Result<Enclosure, NumError> {
        let finer = total(&[bits, whole_bits(&self.a)?])?;
        let e = match &self.form {
            Form::Known(v) => Enclosure::rational(v, words_for(finer)?)?,
            Form::Chance(v) => Enclosure::rational(&v.value()?, words_for(finer)?)?,
            Form::Ln(x) => series::ln(x, finer)?,
            Form::Sqrt(x) => Enclosure::root(x, words_for(finer)?)?,
            Form::Power { exponent, span } => power_of_e(exponent, span, finer)?,
            Form::Normal(v) => v.enclosure(finer)?,
            Form::Gamma(v) => v.enclosure(finer)?,
            Form::Quantile(v) => v.enclosure(finer)?,
        };
        let b = Enclosure::rational(&self.b, e.words())?;
        e.times(&self.a)?.add(&b)
    }
}

impl Exponent {
    /// y between two ends about 2^−`bits` apart: for q × ln x, ln x finer by q's own bits, and
    /// for m + s × z, z by s's. L §7.3.
    fn enclosure(&self, bits: u32) -> Result<Enclosure, NumError> {
        match self {
            Exponent::Plain(x) => Enclosure::rational(x, words_for(bits)?),
            Exponent::OfLog { x, q } => series::ln(x, total(&[bits, whole_bits(q)?])?)?.times(q),
            Exponent::OfQuantile { z, s, m } => {
                let z = z.enclosure(total(&[bits, whole_bits(s)?])?)?;
                z.times(s)?.add(&Enclosure::rational(m, z.words())?)
            }
        }
    }
}

/// e^y between two ends about 2^−`bits` apart, from y ≤ ceil. L §7.3.
///
/// - Where y ≤ −V, V the scale, y itself isn't worked out: 0 < e^y < 2^−V, a value under a
///   unit.
/// - Else by [`series::power_of`], from a y finer by two bits and by those of e^y before the
///   point, for e^y < 2^(3/2 × ceil) multiplies y's own width.
fn power_of_e(exponent: &Exponent, span: &Span, bits: u32) -> Result<Enclosure, NumError> {
    let words = words_for(bits)?;
    let floor_of_scale = Big::from_i128(i128::from(bits_of(words)?)).neg()?;
    if span.ceil.order(&floor_of_scale) != Ordering::Greater {
        return Ok(Enclosure::under_a_unit(words));
    }
    let own = series::bits_before_point(&span.ceil)?;
    let y = exponent.enclosure(total(&[bits, own, 2])?)?;
    series::power_of(&y, bits)
}

/// The precision after `bits`: twice it, up to `cap_bits` itself; then, for a value beside the
/// limit, a quarter of `cap_bits` more, and again, and from there as much more as it is past.
/// A rung past the cap costs at least the cap's own, seconds for long arguments, so a few long
/// rungs are cheaper than many short ones: values of 4 000 digits a side that a text can put
/// nearest the limit are settled by the second. L §7.3 (which only sets the time).
fn finer(bits: u32, cap_bits: u32) -> Result<u32, NumError> {
    let quarter = cap_bits.checked_div(4).ok_or(NumError::Invariant)?;
    let next = match bits.checked_sub(cap_bits) {
        Some(past) => bits.checked_add(past.max(quarter).max(FIRST_BITS)),
        None => bits.checked_mul(2).map(|twice| twice.min(cap_bits)),
    };
    next.ok_or(NumError::Invariant)
}

/// What an enclosure proves of its value: the k of its cell, where every value enclosed is in
/// that cell and past the limit from both its edges; `Undecided`, where one edge is within the
/// limit of both ends, so of every value between them; else nothing, `None`. L §7.3.
fn decided(e: &Enclosure, step: &BigRat, cap_bits: u32) -> Result<Option<Big>, NumError> {
    let one = e.one()?;
    let low = cell(e.lo(), &one, step, cap_bits)?;
    let high = cell(e.hi(), &one, step, cap_bits)?;
    let refused = if low.k == high.k {
        if !low.near_low && !high.near_high {
            return Ok(Some(low.k));
        }
        high.near_low || low.near_high
    } else {
        // the one edge between two neighbours
        low.near_high && high.near_low && low.k.add(&Big::from_u128(1))? == high.k
    };
    if refused {
        return Err(NumError::Undecided);
    }
    Ok(None)
}

/// A rational value rounded to `step`, a tie to the even multiple; `Undecided` where it is off
/// an edge by at most the limit. A multiple of the step is itself, however near a step finer
/// than the limit puts its cell's edges: nothing is rounded. L §7.3.
fn rounded_exactly(value: &BigRat, step: &BigRat, cap_bits: u32) -> Result<Rounded, NumError> {
    let at = cell(value.numer(), value.denom(), step, cap_bits)?;
    let k = if at.on_edge && is_odd(&at.k)? {
        at.k.sub(&Big::from_u128(1))?
    } else {
        at.k
    };
    let nearest = BigRat::integer(k).mul(step)?;
    let exact = &nearest == value;
    if !exact && !at.on_edge && (at.near_low || at.near_high) {
        return Err(NumError::Undecided);
    }
    let q = Num::from_big(nearest)?;
    Ok(Rounded { q, exact })
}

/// The cell a rational stands in, counted in steps: from (k − ½) steps to (k + ½) steps.
struct Cell {
    /// The multiple of the step it is nearest to; on an edge, the higher of the two.
    k: Big,
    /// Whether it is on the low edge.
    on_edge: bool,
    /// Whether the low edge is at most the limit away.
    near_low: bool,
    /// Whether the high edge is at most the limit away.
    near_high: bool,
}

/// The cell of n / d, d positive: k = ⌊(n/d) / `step` + ½⌋. What is left over, `past_low` of
/// `two`, is that part of one step, so the low edge is `past_low` / `whole` away, and the high
/// one `to_high` / `whole`. L §7.3.
fn cell(n: &Big, d: &Big, step: &BigRat, cap_bits: u32) -> Result<Cell, NumError> {
    let twice = step.denom().mul(&Big::from_u128(2))?;
    let whole = d.mul(&twice)?;
    let one = d.mul(step.numer())?;
    let (shifted, two) = (n.mul(&twice)?.add(&one)?, one.add(&one)?);
    let k = shifted.div_floor(&two)?;
    let past_low = shifted.sub(&k.mul(&two)?)?;
    let to_high = two.sub(&past_low)?;
    Ok(Cell {
        k,
        on_edge: past_low.is_zero(),
        near_low: within_limit(&past_low, &whole, cap_bits)?,
        near_high: within_limit(&to_high, &whole, cap_bits)?,
    })
}

/// Whether r / `whole` ≤ 2^−`cap_bits`, for an r of 0 or more: above 0, that is
/// ⌊`whole` / r⌋ ≥ 2^`cap_bits`, a whole number of more than `cap_bits` bits. L §7.3.
fn within_limit(r: &Big, whole: &Big, cap_bits: u32) -> Result<bool, NumError> {
    Ok(r.is_zero() || whole.div_floor(r)?.bits() > u64::from(cap_bits))
}

/// The whole numbers of `grid`s at or below lo / d and at or above hi / d, d positive. L §7.3.
fn multiples_around(
    (lo, hi): (&Big, &Big),
    d: &Big,
    grid: &BigRat,
) -> Result<(Big, Big), NumError> {
    let unit = d.mul(grid.numer())?;
    let below = lo.mul(grid.denom())?.div_floor(&unit)?;
    let above = hi.mul(grid.denom())?.div_to(&unit, Side::Above)?;
    Ok((below, above))
}

/// The whole number of `grid`s at or below n / d, d positive. L §7.3.
fn floor_in(n: &Big, d: &Big, grid: &BigRat) -> Result<Big, NumError> {
    n.mul(grid.denom())?.div_floor(&d.mul(grid.numer())?)
}

/// Whether no point of a cell of `step` is farther than 2^−`cap_bits` from an edge. L §7.3.
fn is_within(step: &BigRat, cap_bits: u32) -> Result<bool, NumError> {
    let twice = step.denom().mul(&Big::from_u128(2))?;
    within_limit(step.numer(), &twice, cap_bits)
}

/// The precision first tried against `step`: [`FIRST_BITS`] more than its own bits, at most
/// `last`. L §7.3.
fn first_bits(step: &BigRat, last: u32) -> Result<u32, NumError> {
    Ok(total(&[FIRST_BITS, whole_bits(&step.recip()?)?])?.min(last))
}

/// The precision tried after `bits`: twice it, at most `last`. L §7.3.
fn doubled(bits: u32, last: u32) -> Result<u32, NumError> {
    let twice = bits.checked_mul(2).ok_or(NumError::Invariant)?;
    Ok(twice.min(last))
}

/// The e with 2^(e − 1) ≤ |v| < 2^e for every v the enclosure holds; none where it holds 0 or
/// reaches over a power of two. L §7.3 (pick P25).
fn size(e: &Enclosure) -> Result<Option<i64>, NumError> {
    let bits = e.lo().bits();
    let one_side = e.lo().is_negative() == e.hi().is_negative();
    if bits == 0 || bits != e.hi().bits() || !one_side {
        return Ok(None);
    }
    let bits = i64::try_from(bits).map_err(|_| NumError::Invariant)?;
    let after = i64::from(bits_of(e.words())?);
    bits.checked_sub(after).map(Some).ok_or(NumError::Invariant)
}

/// The e with 2^(e − 1) ≤ |v| < 2^e, v not 0. L §7.3 (pick P25).
fn rational_size(v: &BigRat) -> Result<i64, NumError> {
    // 2^(about − 1) < |v| < 2^(about + 1)
    let about = level(v)?;
    match size_order(v, about)? {
        Ordering::Less => Ok(about),
        Ordering::Equal | Ordering::Greater => about.checked_add(1).ok_or(NumError::Invariant),
    }
}

/// How the size of `v` compares with 2^`power`. L §7.3.
pub(super) fn size_order(v: &BigRat, power: i64) -> Result<Ordering, NumError> {
    let limit = two_to(power)?;
    if v.numer().is_negative() {
        return v.neg()?.compare(&limit);
    }
    v.compare(&limit)
}

/// Whether either part of a fraction has more than `bits` bits. L §7.3 (pick P25).
pub(super) fn is_longer(v: &BigRat, bits: u32) -> bool {
    v.numer().bits().max(v.denom().bits()) > u64::from(bits)
}

/// 2^`power`, `power` of either sign. L §7.1.
pub(super) fn two_to(power: i64) -> Result<BigRat, NumError> {
    let size = u32::try_from(power.unsigned_abs()).map_err(|_| NumError::Invariant)?;
    let whole = BigRat::integer(Big::pow(2, size)?);
    if power < 0 { whole.recip() } else { Ok(whole) }
}

/// Whether a whole number is odd. L §7.3 (ties half-even).
fn is_odd(k: &Big) -> Result<bool, NumError> {
    Ok(!k.rem_floor(&Big::from_u128(2))?.is_zero())
}

/// The whole number `v` as a fraction. L §7.1.
fn whole(v: u128) -> BigRat {
    BigRat::integer(Big::from_u128(v))
}

#[cfg(test)]
mod tests {
    use super::{Big, BigRat, Budget, CAP_BITS, Real, Rounded, finer};
    use crate::num::{Num, NumError};
    use core::cmp::Ordering;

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

    fn to(real: &Real, step: &str) -> Result<Rounded, NumError> {
        real.nearest(&n(step), CAP_BITS)
    }

    fn exp(x: &str) -> Real {
        Real::exp(&n(x)).expect("exp")
    }

    fn ln(x: &str) -> Real {
        Real::ln(&n(x)).expect("ln")
    }

    fn sqrt(x: &str) -> Real {
        Real::sqrt(&n(x)).expect("sqrt")
    }

    fn pow(x: &str, q: &str) -> Real {
        Real::pow(&n(x), &n(q)).expect("pow")
    }

    #[test]
    fn known_digits() {
        // L §7.3; the constants' published digits, each cut and rounded at the 30th
        let rows = [
            (exp("1"), "2.718281828459045235360287471353"),
            (exp("-1"), "0.367879441171442321595523770161"),
            (ln("2"), "0.693147180559945309417232121458"),
            (ln("10"), "2.302585092994045684017991454684"),
            (ln("0.1"), "-2.302585092994045684017991454684"),
            (sqrt("2"), "1.414213562373095048801688724210"),
            (pow("2", "1/3"), "1.259921049894873164767210607278"),
            (pow("10", "1/2"), "3.162277660168379331998893544433"),
        ];
        for (real, digits) in rows {
            let got = to(&real, "1e-30").expect("decided");
            assert_eq!(got.q, n(digits), "{digits}");
            assert!(!got.exact, "{digits} isn't the value itself");
        }
    }

    #[test]
    fn a_value_on_an_edge_goes_to_the_even_multiple() {
        // L §7.3 (perfect powers, exp(0), ln(1)): each exact value worked by hand
        let rate =
            |x: &str, q: &str, a: &str, b: &str| pow(x, q).affine(&n(a), &n(b)).expect("a rate");
        let rows = [
            (exp("0"), "1", "1", true),
            (exp("0"), "2", "0", false),
            (exp("0"), "0.4", "0.8", false),
            (exp("0"), "0.08", "0.96", false),
            (exp("0"), "3", "0", false),
            (ln("1"), "0.3", "0", true),
            (sqrt("2.25"), "1", "2", false),
            (sqrt("6.25"), "1", "2", false),
            (sqrt("0.0225"), "0.1", "0.2", false),
            (sqrt("1/9"), "0.1", "0.3", false),
            (sqrt("2.25"), "0.1", "1.5", true),
            (sqrt("0"), "1", "0", true),
            (pow("6.25", "0.5"), "0.2", "2.4", false),
            (pow("15.625", "1/3"), "1", "2", false),
            (pow("15.625", "1/3"), "0.2", "2.4", false),
            (pow("2.25", "-1.5"), "0.01", "0.3", false),
            (pow("0", "0.5"), "1", "0", true),
            (pow("1", "0.5"), "1", "1", true),
            (pow("0", "0"), "1", "1", true),
            (pow("-2", "3"), "1", "-8", true),
            (pow("-2", "2"), "8", "0", false),
            (pow("-1", "3"), "2", "0", false),
            (pow("1.21", "0.5"), "0.2", "1.2", false),
            (pow("1.61051", "0.2"), "1e-9", "1.1", true),
            (rate("1.4641", "0.25", "1", "-1"), "0.04", "0.08", false),
            (rate("1.4641", "0.25", "1", "-1"), "0.2", "0", false),
            (rate("1.4641", "0.25", "1", "-1"), "1e-9", "0.1", true),
            (rate("1.771561", "1/6", "1", "-1"), "0.04", "0.08", false),
            (rate("1.61051", "73/365", "100", "-100"), "4", "8", false),
            (rate("1.61051", "73/365", "100", "-100"), "20", "0", false),
            (rate("1.61051", "73/365", "-100", "100"), "4", "-8", false),
            (rate("1.21", "1", "100", "-100"), "2", "20", false),
            (rate("1.21", "1", "100", "-100"), "6", "24", false),
            (rate("2", "0.5", "0", "3"), "1", "3", true),
        ];
        for (at, (real, step, q, exact)) in rows.into_iter().enumerate() {
            let want = Rounded { q: n(q), exact };
            assert_eq!(to(&real, step), Ok(want), "row {at}, to {step}");
        }
    }

    #[test]
    fn a_value_beside_an_edge_falls_on_its_own_side() {
        // L §7.3: 1e-60 beside an exact value, and texts on which refcore never ends (#268)
        let beside = |text: &str, off: &str| n(text).checked_add(&n(off)).expect("beside");
        let root = |off: &str| Real::sqrt(&beside("6.25", off)).expect("sqrt");
        let half = |off: &str| Real::pow(&beside("6.25", off), &n("0.5")).expect("pow");
        let power = |off: &str| Real::pow(&n("1.21"), &beside("0.5", off)).expect("pow");
        let rows = [
            (exp("1e-60"), "2", "2"),
            (exp("-1e-60"), "2", "0"),
            (Real::ln(&beside("1", "1e-60")).expect("ln"), "0.001", "0"),
            (root("1e-60"), "1", "3"),
            (root("-1e-60"), "1", "2"),
            (half("1e-60"), "1", "3"),
            (half("-1e-60"), "1", "2"),
            (power("1e-60"), "0.2", "1.2"),
            (power("-1e-60"), "0.2", "1"),
            (
                Real::pow(&beside("1", "1e-60"), &n("0.5")).expect("pow"),
                "2",
                "2",
            ),
            (
                Real::pow(&beside("1", "-1e-60"), &n("0.5")).expect("pow"),
                "2",
                "0",
            ),
            (pow("3", "1e-10"), "1e-12", "1.00000000011"),
            (sqrt("2e-4000"), "1", "0"),
            (ln("1e-4000"), "1000", "-9000"),
        ];
        for (at, (real, step, q)) in rows.into_iter().enumerate() {
            let want = Rounded {
                q: n(q),
                exact: false,
            };
            assert_eq!(to(&real, step), Ok(want), "row {at}, to {step}");
        }
    }

    /// Two arguments on both sides of the one where a function meets an edge, about
    /// 10^−`digits` from it: the ends of the inverse function's enclosure there.
    fn both_sides(inverse: &Real, digits: u32) -> (Num, Num) {
        let bits = digits
            .checked_mul(10)
            .and_then(|b| b.checked_div(3))
            .expect("bits");
        inverse.enclose(bits).expect("two arguments")
    }

    /// Holds a growing function to its two sides of the edge between 7 and 8 times `step`.
    fn on_both_sides(of: fn(&Num) -> Real, inverse: &Real, step: &Num, digits: u32) {
        let (low, high) = both_sides(inverse, digits);
        let times = |k| step.checked_mul(&Num::int(k)).expect("a multiple");
        for (x, k) in [(&low, 7), (&high, 8)] {
            let got = of(x).nearest(step, CAP_BITS).expect("decided");
            assert_eq!(
                got.q,
                times(k),
                "{digits} digits beside the edge at 7.5 steps"
            );
            assert!(!got.exact, "beside, not on");
        }
    }

    #[test]
    fn an_edge_is_told_apart_at_30_120_and_600_digits() {
        // L §7.3: f(x) is on the edge 7.5 u for no rational x here; the two arguments differ
        // from that x at the last of the digits, so f differs from the edge no sooner
        for step in ["0.01", "1/3", "4"] {
            let step = n(step);
            let edge = step.checked_mul(&n("7.5")).expect("7.5 u");
            let near_edge = |k| edge.checked_pow(k).expect("a power");
            for digits in [30, 120, 600] {
                on_both_sides(
                    |x| Real::exp(x).expect("exp"),
                    &Real::ln(&edge).expect("the inverse"),
                    &step,
                    digits,
                );
                on_both_sides(
                    |x| Real::ln(x).expect("ln"),
                    &Real::exp(&edge).expect("the inverse"),
                    &step,
                    digits,
                );
                // x^(2/3) = edge at √(edge³), and 100 × (x^(2/3) − 1) = edge at the shifted one
                on_both_sides(
                    |x| Real::pow(x, &n("2/3")).expect("pow"),
                    &Real::sqrt(&near_edge(3)).expect("the inverse"),
                    &step,
                    digits,
                );
                let shifted = edge
                    .checked_div(&Num::int(100))
                    .and_then(|v| v.checked_add(&Num::int(1)))
                    .and_then(|v| v.checked_pow(3))
                    .expect("(edge/100 + 1)³");
                on_both_sides(
                    |x| {
                        Real::pow(x, &n("2/3"))
                            .and_then(|e| e.affine(&n("100"), &n("-100")))
                            .expect("a rate")
                    },
                    &Real::sqrt(&shifted).expect("the inverse"),
                    &step,
                    digits,
                );
                // √x is on the edge itself at edge²: one unit of the last digit to each side
                let off = Num::int(10)
                    .checked_pow(-i64::from(digits))
                    .expect("10^-digits");
                let square = near_edge(2);
                let below = square.checked_sub(&off).expect("below");
                let above = square.checked_add(&off).expect("above");
                for (x, k) in [(below, 7), (above, 8)] {
                    let got = Real::sqrt(&x).and_then(|r| r.nearest(&step, CAP_BITS));
                    let want = step.checked_mul(&Num::int(k)).expect("a multiple");
                    assert_eq!(got.expect("decided").q, want, "√ at {digits} digits");
                }
            }
        }
    }

    #[test]
    fn an_enclosure_is_as_narrow_as_asked_and_holds_the_finer_ones() {
        let rows = [
            exp("1"),
            exp("-37.5"),
            exp("700"),
            exp("1e-50"),
            exp("-9000"),
            ln("2"),
            ln("1/3"),
            ln("123456789012345678901234567890"),
            ln("1.0000000001"),
            sqrt("2"),
            sqrt("1/7"),
            sqrt("98765432109876543210"),
            pow("1.05", "31/365"),
            pow("0.5", "1234.5"),
            pow("7/3", "-211/12"),
            pow("1.0000000001", "10000000000.5"),
            pow("2", "0.5")
                .affine(&n("-1000000"), &n("1/3"))
                .expect("a"),
            exp("0"),
        ];
        for (at, real) in rows.iter().enumerate() {
            let (finest_low, finest_high) = real.enclose(1_500).expect("the finest");
            for bits in [1_u32, 8, 31, 32, 33, 64, 100, 257, 1_000] {
                let (low, high) = real.enclose(bits).expect("an enclosure");
                let most = Num::int(2)
                    .checked_pow(3_i64.checked_sub(bits.into()).expect("an exponent"))
                    .expect("2^(3 - bits)");
                let wide = high.checked_sub(&low).expect("its width");
                assert_ne!(
                    wide.compare(&most),
                    Ok(Ordering::Greater),
                    "row {at} at {bits} bits is at most 2^(3 - bits) wide"
                );
                assert_ne!(
                    low.compare(&finest_low),
                    Ok(Ordering::Greater),
                    "row {at} at {bits} bits, the low end"
                );
                assert_ne!(
                    high.compare(&finest_high),
                    Ok(Ordering::Less),
                    "row {at} at {bits} bits, the high end"
                );
            }
        }
    }

    #[test]
    fn a_long_rational_s_end_goes_on_the_grid() {
        // L §7.3: 1/3 to a grid of 1/8 is itself while its two parts are short enough, else
        // from 2/8 to 3/8; one on a multiple stands there
        let third = BigRat::from_reduced_i128(1, 3);
        let grid = BigRat::from_reduced_i128(1, 8);
        let ends = |v: &BigRat, longest: u32| {
            let mut budget = Budget::whole();
            let ends = Real::known(v.clone()).between((&grid, longest), &mut budget);
            ends.expect("ends").expect("held")
        };
        let eighths = |k: i128| {
            let whole = BigRat::integer(Big::from_i128(k));
            whole.mul(&grid).expect("k eighths")
        };
        assert_eq!(ends(&third, 2), (third.clone(), third.clone()), "short");
        assert_eq!(ends(&third, 1), (eighths(2), eighths(3)), "long");
        assert_eq!(ends(&grid, 1), (eighths(1), eighths(1)), "on a multiple");
    }

    #[test]
    fn a_value_past_the_digit_cap_is_refused_before_it_is_refined() {
        // L §7.1: exp(9 431) has 4 096 digits, exp(9 432) one more
        assert!(to(&exp("9431"), "1").is_ok(), "4 096 digits");
        for x in ["9432", "9453", "45426", "1000000"] {
            assert_eq!(to(&exp(x), "1"), Err(NumError::Digits), "exp({x})");
        }
        let huge = Num::int(10).checked_pow(4_000).expect("10^4000");
        let tiny = huge.checked_neg().expect("-10^4000");
        let real = |x: &Num| Real::exp(x).expect("exp");
        assert_eq!(to(&real(&huge), "1"), Err(NumError::Digits), "e^(10^4000)");
        assert_eq!(real(&huge).enclose(64), Err(NumError::Digits), "its ends");
        let none = Rounded {
            q: Num::zero(),
            exact: false,
        };
        assert_eq!(to(&real(&tiny), "1e-9"), Ok(none), "e^(-10^4000)");
        assert_eq!(
            to(&pow("10", "5000.5"), "1"),
            Err(NumError::Digits),
            "10^5000.5"
        );
        assert_eq!(
            to(&pow("10", "5000"), "1"),
            Err(NumError::Digits),
            "10^5000"
        );
        assert_eq!(
            to(&exp("700"), "1e-4000"),
            Err(NumError::Digits),
            "305 digits before the point and 4 000 after"
        );
        // the cap is the value's, not e^y's: e^9500 × 10^-4000 has 126 digits
        let scaled = exp("9500").affine(&n("1e-4000"), &n("0")).expect("scaled");
        let q = to(&scaled, "1").expect("under the cap").q;
        assert_eq!(q.integer_text().map(|t| t.len()), Some(126), "its digits");
        // a step near the cap may take a value past it back under
        let nines = Num::int(10)
            .checked_pow(4_095)
            .and_then(|v| v.checked_mul(&Num::int(9)))
            .expect("9 × 10^4095");
        let taken = exp("9431.5").nearest(&nines, CAP_BITS).map(|r| r.q);
        assert_eq!(taken, Ok(nines), "e^9431.5 is nearest to one step");
    }

    #[test]
    fn a_value_within_the_limit_of_an_edge_is_refused() {
        // L §7.3: never a guess; under a smaller limit the same input is rounded
        let near = exp("1e-60");
        assert_eq!(
            near.nearest(&n("2"), 128),
            Err(NumError::Undecided),
            "128 bits"
        );
        assert_eq!(near.nearest(&n("2"), 0), Err(NumError::Undecided), "0 bits");
        assert!(near.nearest(&n("2"), 256).is_ok(), "256 bits");
        // an edge of 1's cell to 0.3 is 0.05 away, at 1.05: within 1/16, not within 1/32
        let one = |step, cap_bits| exp("0").nearest(&n(step), cap_bits).map(|r| r.exact);
        assert_eq!(
            one("0.3", 4),
            Err(NumError::Undecided),
            "a known rational, 1/16"
        );
        assert_eq!(one("0.3", 5), Ok(false), "a known rational, 1/32");
        // to 0.1 both edges are as near, but 1 is a multiple of it: nothing is rounded
        assert_eq!(one("0.1", 4), Ok(true), "a multiple of the step");
    }

    #[test]
    fn a_step_of_twice_the_limit_or_less_decides_nothing_but_exact_values() {
        // L §7.3: half of 2^-15 is the limit of 16 bits, so every point of a cell is that near
        // an edge. e is 27 182.818… steps of 1e-4, 3.2e-5 or more from both: over 1.5e-5
        let least = |x: &str, step: &str| to_limit(&exp(x), step, 16);
        assert_eq!(least("1", "1/32768"), Err(NumError::Undecided), "e");
        assert_eq!(least("1", "1/50000"), Err(NumError::Undecided), "finer yet");
        assert_eq!(least("1", "1/10000"), Ok(n("2.7183")), "e, coarser");
        assert_eq!(least("0", "1/50000"), Ok(n("1")), "a multiple");
        let tie = |step: &str| to_limit(&sqrt("0.25"), step, 0);
        assert_eq!(tie("1"), Ok(n("0")), "an edge, to the even step");
        assert_eq!(tie("0.9"), Err(NumError::Undecided), "beside one");
    }

    /// The value to `step` under the limit 2^-`cap_bits`.
    fn to_limit(real: &Real, step: &str, cap_bits: u32) -> Result<Num, NumError> {
        real.nearest(&n(step), cap_bits).map(|r| r.q)
    }

    #[test]
    fn past_the_cap_a_rung_is_a_quarter_of_it() {
        // L §7.3 only sets the time: 65 536, 81 920, 98 304, 131 072; 64 bits at least
        let after = |bits, cap_bits| finer(bits, cap_bits).expect("a precision");
        assert_eq!(after(40_000, CAP_BITS), CAP_BITS, "up to the cap");
        assert_eq!(after(CAP_BITS, CAP_BITS), 81_920, "a quarter");
        assert_eq!(after(81_920, CAP_BITS), 98_304, "another");
        assert_eq!(after(98_304, CAP_BITS), 131_072, "as much as it is past");
        assert_eq!(after(0, 0), 64, "a low cap");
    }

    /// Rounds each value of the cell from -1 to 1 to 2, under its limit 2^-`cap_bits`: 0 where
    /// `answered`, else refused.
    fn holds_the_limit(rows: Vec<(Real, u32, bool)>) {
        let zero = Rounded {
            q: Num::zero(),
            exact: false,
        };
        for (at, (real, cap_bits, answered)) in rows.into_iter().enumerate() {
            let got = real.nearest(&n("2"), cap_bits);
            let want = if answered {
                Ok(zero.clone())
            } else {
                Err(NumError::Undecided)
            };
            assert_eq!(got, want, "row {at}, the limit 2^-{cap_bits}");
        }
    }

    /// 1 − E, which is E from the edge at 1.
    fn one_less(e: &Real) -> Real {
        e.clone().affine(&n("-1"), &n("1")).expect("1 - E")
    }

    #[test]
    fn the_limit_is_the_value_s_not_the_precision_s() {
        // L §7.3: e^-y is 2^-65536 at y = 45 426.1, 2^-100 at 69.3 and 2^-80 at 55.5; under the
        // last limit the first precision, 64 bits and its guard, settles both rows
        let e = |y: &str| one_less(&exp(y));
        holds_the_limit(vec![
            (e("-45420"), CAP_BITS, true),
            (e("-45426"), CAP_BITS, true),
            (e("-45427"), CAP_BITS, false),
            (e("-45500"), CAP_BITS, false),
            (e("-69"), 100, true),
            (e("-70"), 100, false),
            (e("-55"), 80, true),
            (e("-56"), 80, false),
        ]);
    }

    #[test]
    fn a_value_at_the_limit_or_beside_it_is_settled() {
        // L §7.3: 2^-k is the limit itself where k is cap_bits, and refused; 1e-20000 is known
        // exactly, and refused as any other value that near
        let power = |x: &str, q: &str| one_less(&pow(x, q));
        // √((1 - 2^-64)² ± 2^-200) is about 2^-201 off the limit: no 64 bits settle it
        let two = |k: i64| Num::int(2).checked_pow(k).expect("a power of 2");
        let at_limit = Num::int(1).checked_sub(&two(-64)).expect("1 - 2^-64");
        let square = at_limit.checked_pow(2).expect("its square");
        let farther = square.checked_sub(&two(-200)).expect("below");
        let nearer = square.checked_add(&two(-200)).expect("above");
        holds_the_limit(vec![
            (power("2", "-65535"), CAP_BITS, true),
            (power("2", "-65536"), CAP_BITS, false),
            (power("1e-100", "200"), CAP_BITS, false),
            (power("2", "-99"), 100, true),
            (power("2", "-99.5"), 100, true),
            (power("2", "-100"), 100, false),
            (power("2", "-100.5"), 100, false),
            (Real::sqrt(&farther).expect("sqrt"), 64, true),
            (Real::sqrt(&nearer).expect("sqrt"), 64, false),
        ]);
    }

    #[test]
    fn an_argument_outside_the_domain_is_refused() {
        // L §7.3: RUN-DOMAIN; pow(0, q) with q < 0 is RUN-DIV
        assert_eq!(Real::ln(&Num::zero()), Err(NumError::Domain), "ln(0)");
        assert_eq!(Real::ln(&n("-1")), Err(NumError::Domain), "ln(-1)");
        assert_eq!(Real::sqrt(&n("-1")), Err(NumError::Domain), "sqrt(-1)");
        assert_eq!(
            Real::pow(&n("-8"), &n("1/3")),
            Err(NumError::Domain),
            "(-8)^(1/3)"
        );
        assert_eq!(
            Real::pow(&n("0"), &n("-0.5")),
            Err(NumError::Div),
            "0^(-0.5)"
        );
        assert_eq!(to(&exp("1"), "0"), Err(NumError::Domain), "a step of 0");
        assert_eq!(to(&exp("1"), "-1"), Err(NumError::Domain), "a step below 0");
    }
}
