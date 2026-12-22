//! A transcendental value held as its closed form, and its correct rounding to a step.
//! Spec: L §7.3 (`to u`: the exact result correctly rounded, ties half-even; refined until it
//! is decided, refused past 2^16 bits), §7.1 (the 4 096-digit cap), §3.3 (a rate's a × E + b).
//! Twin: engine/tools/refcore/reals.py (`Real`, `round_to`).
//! Invariants: a rounded value is given only when it is proven: from the value itself where it
//! is a known rational, else from an enclosure that lies strictly inside one rounding cell; a
//! rounding not decided at the last precision is `NumError::Undecided`, never a guess.
//!
//! Why no digit can be wrong: an enclosure holds the true value (`enclose.rs`, `series.rs`),
//! and the cell's test is exact arithmetic on its two ends. A rational value the exact path
//! doesn't know can't slip through either: on an edge, no enclosure of it lies strictly inside
//! a cell, so it ends refused.

use super::big::{Big, BigRat};
use super::enclose::{Enclosure, bits_of, length, level, total, whole_bits, words_for};
use super::exact::rational_power;
use super::rational::{Num, NumError};
use super::series;
use core::cmp::Ordering;

/// The precision past which a rounding is refused, in bits after the point. L §7.3.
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

    /// The value between two ends, for an interval: itself twice where it is a known rational,
    /// else the two multiples of `grid` around it. None for a value certain to pass
    /// 2^[`CAP_BITS`]; the caller judges one near it (pick P25). An end is no value at a key, so
    /// the digit cap isn't asked (L §7.1; pick P16). L §7.3.
    ///
    /// # Errors
    ///
    /// A number error of the kernel's own.
    pub(super) fn between(&self, grid: &BigRat) -> Result<Option<(BigRat, BigRat)>, NumError> {
        if self.passes()? {
            return Ok(None);
        }
        if let Some(value) = self.known_rational(grid)? {
            return Ok(Some((value.clone(), value)));
        }
        self.around(grid, CAP_BITS).map(Some)
    }

    /// Where the value stands, for an interval's end that no `to u` gives a grid; a rational of
    /// more than `longest` bits isn't held as it is. L §7.3 (pick P25).
    ///
    /// # Errors
    ///
    /// A number error of the kernel's own.
    pub(super) fn place(&self, longest: u32) -> Result<Place, NumError> {
        if self.passes()? {
            return Ok(Place::Past);
        }
        let finest = two_to(
            i64::from(longest)
                .checked_neg()
                .ok_or(NumError::Invariant)?,
        )?;
        if let Some(value) = self.known_rational(&finest)? {
            if is_longer(&value, longest) {
                return rational_size(&value).map(Place::Sized);
            }
            return Ok(Place::Between(value.clone(), value));
        }
        let mut near = FIRST_BITS;
        loop {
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
    pub(super) fn leading(&self, size: i64, bits: u32) -> Result<(BigRat, BigRat), NumError> {
        let grid = two_to(size.checked_sub(bits.into()).ok_or(NumError::Invariant)?)?;
        if let Some(value) = self.known_rational(&grid)? {
            // too long to be held, so it stands on no multiple of the grid
            let below = floor_in(value.numer(), value.denom(), &grid)?;
            let low = BigRat::integer(below).mul(&grid)?;
            let high = low.add(&grid)?;
            return Ok((low, high));
        }
        // the grid is 2^−(CAP_BITS + bits) at the finest
        self.around(&grid, CAP_BITS.checked_mul(2).ok_or(NumError::Invariant)?)
    }

    /// The two multiples of `grid` around the value, found as [`Real::nearest`] finds a cell, so
    /// they are the value's and the grid's alone; where the precision `last` still leaves it on
    /// two sides of a multiple, those around its enclosure there. L §7.3.
    fn around(&self, grid: &BigRat, last: u32) -> Result<(BigRat, BigRat), NumError> {
        let own = whole_bits(&grid.recip()?)?;
        let mut bits = total(&[FIRST_BITS, own])?.min(last);
        loop {
            let e = self.enclosure(bits)?;
            let one = e.one()?;
            let below = floor_in(e.lo(), &one, grid)?;
            let top = floor_in(e.hi(), &one, grid)?;
            if below == top || bits == last {
                let above = top.add(&Big::from_u128(1))?;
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

    /// The value correctly rounded to `step`, a tie to the even multiple, decided within
    /// `cap_bits` bits after the point ([`CAP_BITS`] in a run). L §7.3.
    ///
    /// 1. A value past the digit cap whatever its rounding is refused before any refining.
    /// 2. A value that is a known rational is rounded exactly.
    /// 3. Else its enclosure at W bits is tested against the step's cells, W doubling from 64
    ///    more than the step's own bits to `cap_bits` itself, the last. W is at least 64 or
    ///    already the last, so the roundings tried are at most the doublings between.
    ///
    /// # Errors
    ///
    /// `NumError::Domain` for a step that isn't positive, `NumError::Digits` for a result past
    /// the 4 096-digit cap, `NumError::Undecided` past `cap_bits`.
    pub fn nearest(&self, step: &Num, cap_bits: u32) -> Result<Rounded, NumError> {
        self.nearest_at(&step.to_big(), cap_bits)
    }

    /// [`Real::nearest`] at an uncapped step, which is no value at a key (L §7.1; pick P17).
    /// L §7.3.
    pub(super) fn nearest_at(&self, step: &BigRat, cap_bits: u32) -> Result<Rounded, NumError> {
        if step.numer().is_zero() || step.numer().is_negative() {
            return Err(NumError::Domain);
        }
        self.under_the_cap()?;
        if let Some(value) = self.known_rational(step)? {
            return rounded_exactly(&value, step);
        }
        let own = whole_bits(&step.recip()?)?;
        let mut bits = total(&[FIRST_BITS, own])?.min(cap_bits);
        loop {
            if let Some(k) = decided(&self.enclosure(bits)?, step)? {
                let q = Num::from_big(BigRat::integer(k).mul(step)?)?;
                return Ok(Rounded { q, exact: false });
            }
            if bits == cap_bits {
                return Err(NumError::Undecided);
            }
            bits = bits
                .checked_mul(2)
                .ok_or(NumError::Invariant)?
                .min(cap_bits);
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

    /// Whether a power's value is certain to be over 2^(`bits` − 1), before it is computed.
    /// From y ≥ floor and log₂ e > 36/25, |a × e^y| ≥ 2^p with p = 36/25 × floor + a whole
    /// number at most log₂|a|. Where p ≥ `bits` and |b| < 2^(p − 1), the value is over
    /// 2^(p − 1). L §7.1.
    fn at_least(&self, bits: i64) -> Result<bool, NumError> {
        let Form::Power { span, .. } = &self.form else {
            return Ok(false);
        };
        if span.floor.is_negative() {
            return Ok(false);
        }
        // a floor too long for these products is past every size by itself
        let scaled = span
            .floor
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

    /// The value where it is a rational that can stand on an edge or on a multiple of `step`.
    /// Such a v = a × E + b has a denominator that divides twice the step's, so E's divides
    /// 2 × (the step's) × (b's) × (a's numerator): a perfect power with a longer one is left
    /// to the enclosures, which decide it. L §7.3.
    fn known_rational(&self, step: &BigRat) -> Result<Option<BigRat>, NumError> {
        let longest = [step.denom(), self.b.denom(), self.a.numer()]
            .iter()
            .try_fold(1_u64, |sum, part| sum.checked_add(part.bits()))
            .ok_or(NumError::Invariant)?;
        let e = match &self.form {
            Form::Known(v) => Some(v.clone()),
            Form::Sqrt(x) => {
                let half = BigRat::from_reduced_i128(1, 2);
                rational_power(x, &half, longest)?
            }
            Form::Power {
                exponent: Exponent::OfLog { x, q },
                ..
            } => rational_power(x, q, longest)?,
            // e^x for x ≠ 0 and ln x for x ≠ 1 are transcendental (Lindemann)
            Form::Ln(_)
            | Form::Power {
                exponent: Exponent::Plain(_),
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
            Form::Ln(x) => series::ln(x, finer)?,
            Form::Sqrt(x) => Enclosure::root(x, words_for(finer)?)?,
            Form::Power { exponent, span } => exponential(exponent, span, finer)?,
        };
        let b = Enclosure::rational(&self.b, e.words())?;
        e.times(&self.a)?.add(&b)
    }
}

impl Exponent {
    /// y between two ends about 2^−`bits` apart: for q × ln x, ln x finer by q's own bits.
    /// L §7.3.
    fn enclosure(&self, bits: u32) -> Result<Enclosure, NumError> {
        match self {
            Exponent::Plain(x) => Enclosure::rational(x, words_for(bits)?),
            Exponent::OfLog { x, q } => series::ln(x, total(&[bits, whole_bits(q)?])?)?.times(q),
        }
    }
}

/// e^y between two ends about 2^−`bits` apart, from y ≤ ceil and |y| ≤ the larger size.
///
/// - Where y ≤ −V, V the scale, no series: 0 < e^y < 2^−V, a value under a unit.
/// - Else y is halved until |y| / 2^s ≤ 2^−√W, which makes the terms and the squarings about
///   as many, about √W each.
/// - **The guard:** e^y < 2^(3/2 × ceil) multiplies y's own width, and each of the s squarings
///   doubles the series' width, some units a term. L §7.3.
fn exponential(exponent: &Exponent, span: &Span, bits: u32) -> Result<Enclosure, NumError> {
    let words = words_for(bits)?;
    let floor_of_scale = Big::from_i128(i128::from(bits_of(words)?)).neg()?;
    if span.ceil.order(&floor_of_scale) != Ordering::Greater {
        return Ok(Enclosure::under_a_unit(words));
    }
    let size = |end: &Big| end.abs().to_u64().ok_or(NumError::Invariant);
    let farthest = size(&span.floor)?.max(size(&span.ceil)?);
    let own = if span.ceil.is_negative() {
        0
    } else {
        length_of_power(size(&span.ceil)?)?
    };
    let halvings = total(&[length(farthest)?, bits.isqrt(), 1])?;
    let y = exponent.enclosure(total(&[bits, own, 2])?)?;
    let working = total(&[bits, own, halvings, length(bits.into())?, 2])?;
    series::exp(&y.rescale(words_for(working)?)?, halvings)
}

/// The bits of e^y before the point for 0 ≤ y ≤ `ceil`: at most 3/2 × `ceil`, rounded up,
/// since log₂ e < 3/2. L §7.3.
fn length_of_power(ceil: u64) -> Result<u32, NumError> {
    let half = ceil
        .checked_add(1)
        .and_then(|up| up.checked_div(2))
        .ok_or(NumError::Invariant)?;
    let bits = ceil.checked_add(half).ok_or(NumError::Invariant)?;
    u32::try_from(bits).map_err(|_| NumError::Invariant)
}

/// The k of the one cell the whole enclosure lies strictly inside, or `None`. The cell of k
/// runs from (k − ½) × `step` to (k + ½) × `step`: both ends in cell k, and the low one not on
/// its edge (a high end on an edge is in the next cell already). L §7.3.
fn decided(e: &Enclosure, step: &BigRat) -> Result<Option<Big>, NumError> {
    let one = e.one()?;
    let (low, high) = (cell(e.lo(), &one, step)?, cell(e.hi(), &one, step)?);
    if low.k != high.k || low.on_edge {
        return Ok(None);
    }
    Ok(Some(low.k))
}

/// A rational value rounded to `step`, a tie to the even multiple. L §7.3.
fn rounded_exactly(value: &BigRat, step: &BigRat) -> Result<Rounded, NumError> {
    let at = cell(value.numer(), value.denom(), step)?;
    let k = if at.on_edge && is_odd(&at.k)? {
        at.k.sub(&Big::from_u128(1))?
    } else {
        at.k
    };
    let nearest = BigRat::integer(k).mul(step)?;
    let exact = &nearest == value;
    let q = Num::from_big(nearest)?;
    Ok(Rounded { q, exact })
}

/// The cell a rational stands in, counted in steps.
struct Cell {
    /// The multiple of the step it is nearest to; on an edge, the higher of the two.
    k: Big,
    /// Whether it is on the edge between k − 1 and k.
    on_edge: bool,
}

/// The cell of n / d, d positive: k = ⌊(n/d) / `step` + ½⌋, on its low edge when nothing is
/// left over. L §7.3.
fn cell(n: &Big, d: &Big, step: &BigRat) -> Result<Cell, NumError> {
    let in_halves = n.mul(step.denom())?.mul(&Big::from_u128(2))?;
    let one = d.mul(step.numer())?;
    let (shifted, two) = (in_halves.add(&one)?, one.add(&one)?);
    let k = shifted.div_floor(&two)?;
    let on_edge = k.mul(&two)? == shifted;
    Ok(Cell { k, on_edge })
}

/// The whole number of `grid`s at or below n / d, d positive. L §7.3.
fn floor_in(n: &Big, d: &Big, grid: &BigRat) -> Result<Big, NumError> {
    n.mul(grid.denom())?.div_floor(&d.mul(grid.numer())?)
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
    use super::{CAP_BITS, Real, Rounded};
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
        // the paper check's edge table (tmp/m6/paper-check.md §5): exact values by hand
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
        // the same table's near rows, and the four texts that hang refcore's root (item 6)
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
    fn a_value_past_the_digit_cap_is_refused_before_it_is_refined() {
        // L §7.1; the paper check's item 6: exp(9 431) has 4 096 digits, exp(9 432) one more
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
    fn a_rounding_not_decided_at_the_last_precision_is_refused() {
        // L §7.3: never a guess; with more precision the same input is decided
        let near = exp("1e-60");
        assert_eq!(
            near.nearest(&n("2"), 128),
            Err(NumError::Undecided),
            "128 bits"
        );
        assert_eq!(near.nearest(&n("2"), 0), Err(NumError::Undecided), "0 bits");
        assert!(near.nearest(&n("2"), 256).is_ok(), "256 bits");
        // -1 + e^-50000 stands within 2^-65536 of the edge at -1, whatever is computed
        let close = exp("-50000").affine(&n("1"), &n("-1")).expect("e - 1");
        assert_eq!(to(&close, "2"), Err(NumError::Undecided), "past the cap");
        let apart = exp("-40000").affine(&n("1"), &n("-1")).expect("e - 1");
        assert_eq!(to(&apart, "2").map(|r| r.q), Ok(Num::zero()), "within it");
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
