//! `quantile(D, q)`: the least value at which a distribution's `cdf` reaches q, by its own
//! formula where it has one, else found through the `cdf` and proven by it.
//! Spec: L §5.16 (`quantile` of a distribution: type 1, the smallest x with cdf(x) ≥ q), §7.3
//! (correctly rounded; the median of a symmetric distribution is exact).
//! Twin: engine/tools/refcore/dists.py (`quantile`, `_qcheck`).
//! Invariants: the two ends an enclosure gives are a point where the `cdf` is proven below q
//! and one where it is proven to reach it, so the quantile lies between them; the guess the
//! search starts from costs time where it is poor, never a digit.
//!
//! The proof is the definition's own. F rises, so F(x₀) < q ≤ F(x₁) puts the quantile above x₀
//! and at most at x₁, and both are read off F's enclosures. The ladder of `real.rs` then takes
//! x₀ and x₁ as it takes any value's two ends: it rounds where both lie inside one cell of the
//! step, so F is below q at that cell's low edge and has reached it at its high one.

use super::big::{Big, BigRat};
use super::discrete::{binomial_reaching, negbin_reaching};
use super::enclose::{Enclosure, bits_of, level, total, whole_bits, words_for};
use super::gamma::{Gamma, one_less};
use super::hull::{Family, count, rat};
use super::normal::{Normal, Score};
use super::rational::{Num, NumError};
use super::real::Real;
use core::cmp::Ordering;

/// The bits F is first looked at with. L §7.3 (which only sets the time).
const FIRST_BITS: u32 = 64;
/// The bits past which F isn't told from q: four times the digit cap's, for F is off q by the
/// density times the distance, and a level of 4 096 digits stands where a density is over
/// 2^−13 700. L §7.1, §7.3.
const LAST_BITS: u32 = 262_144;
/// The bits a density's low end holds before its size is used. L §7.3 (which only sets the
/// time).
const SLOPE_BITS: u64 = 16;

/// Why a level has no quantile. L §5.16, §8.4 (`RUN-DOMAIN`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoQuantile {
    /// It isn't above 0 and at most 1: no value is the smallest with that much at or below it.
    NoSmallest,
    /// It is 1, which a distribution of unbounded support never reaches.
    Unbounded,
}

/// The quantile of a standard distribution, at a level above 0 and below 1.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Quantile {
    /// The distribution function.
    of: Rise,
    /// The level q.
    level: BigRat,
}

/// A distribution function F that rises from 0 to 1.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Rise {
    /// Φ.
    Normal,
    /// P(a, ·), a gamma's of this shape and scale 1.
    Gamma(BigRat),
    /// A poisson's of this mean, which steps up at the whole numbers.
    Poisson(BigRat),
}

/// The points a search looks at, each by a whole number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Points {
    /// j / 2^(32 × this many words).
    Grid(u32),
    /// 2^j.
    Powers,
}

/// A point near a quantile.
struct Near {
    /// It, in units of 1 / 2^(32 × `words`).
    units: Big,
    /// The words after the point.
    words: u32,
    /// The bits F was last read with.
    bits: u32,
}

impl NoQuantile {
    /// Why the level `q` has no quantile in a distribution of `family`, none standing for a
    /// `discrete`; none where it has one. L §5.16, §8.4.
    ///
    /// # Errors
    ///
    /// A number error of the kernel's own.
    pub fn of(family: Option<Family>, q: &Num) -> Result<Option<NoQuantile>, NumError> {
        NoQuantile::at(family, &q.to_big())
    }

    /// [`NoQuantile::of`] at an uncapped rational, an interval's end. L §5.16, §7.3.
    pub(super) fn at(family: Option<Family>, q: &BigRat) -> Result<Option<NoQuantile>, NumError> {
        let against_one = q.compare(&rat(1))?;
        if q.numer().is_zero() || q.numer().is_negative() || against_one == Ordering::Greater {
            return Ok(Some(NoQuantile::NoSmallest));
        }
        let bounded = matches!(family, None | Some(Family::Uniform | Family::Binomial));
        Ok((against_one == Ordering::Equal && !bounded).then_some(NoQuantile::Unbounded))
    }
}

impl Family {
    /// The quantile at a level `q` that has one, these parameters valid. L §5.16.
    ///
    /// - **By a formula:** a uniform's a + q(b − a), exact; an exponential's −ln(1 − q) / rate;
    ///   a normal's median m and a lognormal's e^m, for Φ(0) = ½.
    /// - **Through a standard one's:** a normal's m + s·z and a lognormal's e^(m + s·z), z being
    ///   Φ's quantile, and a gamma's scale × P(a, ·)'s.
    /// - **A count,** exact: the least whole number at which the sum reaches q.
    ///
    /// # Errors
    ///
    /// `NumError::NotBuilt` for a sum too long.
    pub(super) fn quantile(self, params: &[BigRat], q: &BigRat) -> Result<Real, NumError> {
        let standard = |of: Rise| Quantile {
            of,
            level: q.clone(),
        };
        let median = q == &BigRat::from_reduced_i128(1, 2);
        match (self, params) {
            (Family::Normal, [m, _]) if median => Ok(Real::known(m.clone())),
            (Family::Normal, [m, s]) => Real::quantile(standard(Rise::Normal)).affine_at(s, m),
            (Family::Lognormal, [m, _]) if median => Real::exp_at(m),
            (Family::Lognormal, [m, s]) => Real::exp_of_quantile(standard(Rise::Normal), s, m),
            (Family::Exponential, [rate]) => {
                Real::ln_at(&less(&rat(1), q)?)?.affine_at(&rate.recip()?.neg()?, &rat(0))
            }
            (Family::Gamma, [a, scale]) => {
                Real::quantile(standard(Rise::Gamma(a.clone()))).affine_at(scale, &rat(0))
            }
            (Family::Uniform, [a, b]) => Ok(Real::known(less(b, a)?.mul(q)?.add(a)?)),
            (Family::Poisson, [mean]) => {
                let about = mean.numer().div_floor(mean.denom())?;
                let of = standard(Rise::Poisson(mean.clone()));
                let least = of.least(Points::Grid(0), about, FIRST_BITS)?;
                Ok(Real::known(BigRat::integer(least)))
            }
            (Family::Binomial, [n, p]) => binomial_reaching(count(n)?, p, q).map(Real::known),
            (Family::Negbin, [mean, size]) => {
                negbin_reaching(mean, count(size)?, q).map(Real::known)
            }
            _ => Err(NumError::Invariant),
        }
    }
}

impl Quantile {
    /// It between two points under 2^−`bits` apart, F below q at the low one and at least q at
    /// the high one. L §5.16, §7.3.
    pub(super) fn enclosure(&self, bits: u32) -> Result<Enclosure, NumError> {
        let words = words_for(total(&[bits, 1])?)?;
        let near = self.near(bits_of(words)?)?;
        let finer = words.checked_sub(near.words).ok_or(NumError::Invariant)?;
        let one = Big::from_u128(1);
        let above = near.units.raise(finer)?.add(&one)?;
        let high = self.least(Points::Grid(words), above, near.bits)?;
        let unit = one.raise(words)?;
        let low = Enclosure::quotient(&high.sub(&one)?, &unit, words)?;
        low.up_to(&Enclosure::quotient(&high, &unit, words)?)
    }

    /// The least j whose point F reaches q at, from `guess` on: up or down in steps that
    /// double until F has crossed q, then by halves. F is read with `bits` bits first.
    /// L §5.16, §7.3.
    ///
    /// It ends: far enough down F is under q, which is above 0, and far enough up over it.
    fn least(&self, points: Points, guess: Big, bits: u32) -> Result<Big, NumError> {
        let mut step = Big::from_u128(1);
        let (mut below, mut at);
        if self.is_reached(&points.at(&guess)?, bits)? {
            below = guess.sub(&step)?;
            at = guess;
            while self.is_reached(&points.at(&below)?, bits)? {
                at = below;
                step = step.add(&step)?;
                below = at.sub(&step)?;
            }
        } else {
            at = guess.add(&step)?;
            below = guess;
            while !self.is_reached(&points.at(&at)?, bits)? {
                below = at;
                step = step.add(&step)?;
                at = below.add(&step)?;
            }
        }
        let two = Big::from_u128(2);
        loop {
            let middle = below.add(&at)?.div_floor(&two)?;
            if middle == below {
                return Ok(at);
            }
            if self.is_reached(&points.at(&middle)?, bits)? {
                at = middle;
            } else {
                below = middle;
            }
        }
    }

    /// Whether F(`x`) ≥ q, proven: F's enclosure stands on one side of q, looked at with
    /// `bits` bits and then twice as many. L §5.16, §7.3.
    ///
    /// # Errors
    ///
    /// `NumError::Undecided` past [`LAST_BITS`].
    fn is_reached(&self, x: &BigRat, bits: u32) -> Result<bool, NumError> {
        let mut bits = bits.min(LAST_BITS);
        loop {
            let f = self.of.at(x, bits)?;
            let q = f.one()?.mul(self.level.numer())?;
            if f.lo().mul(self.level.denom())?.order(&q) != Ordering::Less {
                return Ok(true);
            }
            if f.hi().mul(self.level.denom())?.order(&q) == Ordering::Less {
                return Ok(false);
            }
            if bits == LAST_BITS {
                return Err(NumError::Undecided);
            }
            bits = bits
                .checked_mul(2)
                .ok_or(NumError::Invariant)?
                .min(LAST_BITS);
        }
    }

    /// A point about 2^−`bits` from the quantile: halves until F is nearly straight, then
    /// Newton's x − (F(x) − q) / f(x), f the density, which doubles the bits that are right
    /// each time. L §7.3 (which only sets the time: [`Quantile::least`] proves what it ends
    /// at).
    ///
    /// Newton's next error is at most about the last one's square times |f′ / f|, the
    /// [`Rise::bend`]; halving stops where the interval times that is at most 1/64, which leaves
    /// room for the bits a point loses to its own scale.
    fn near(&self, bits: u32) -> Result<Near, NumError> {
        let target = i64::from(bits);
        let Some((mut lo, mut hi)) = self.bracket(bits)? else {
            return Ok(Near {
                units: Big::zero(),
                words: 0,
                bits: FIRST_BITS,
            });
        };
        let half = BigRat::from_reduced_i128(1, 2);
        let (mut wide, mut bend);
        loop {
            wide = less(&hi, &lo)?;
            bend = greater(self.of.bend(&lo)?, self.of.bend(&hi)?)?;
            let bent = wide.mul(&bend)?.mul(&rat(64))?;
            if bent.compare(&rat(1))? != Ordering::Greater {
                break;
            }
            let middle = lo.add(&hi)?.mul(&half)?;
            if self.is_reached(&middle, FIRST_BITS)? {
                hi = middle;
            } else {
                lo = middle;
            }
        }
        let mut right = minus(0, level(&wide)?)?;
        let words = words_after(right.min(target))?;
        let middle = lo.add(&hi)?.mul(&half)?;
        let mut near = Near {
            units: middle.numer().raise(words)?.div_floor(middle.denom())?,
            words,
            bits: FIRST_BITS,
        };
        let bent = level(&bend)?.checked_add(3).ok_or(NumError::Invariant)?;
        while right < target {
            let twice = right.checked_mul(2).ok_or(NumError::Invariant)?;
            let next = minus(twice, bent)?.min(target);
            near = self.closer(&near, minus(next, right)?, next)?;
            right = next;
        }
        Ok(near)
    }

    /// Two points, F below q at the first and at least q at the second: whole numbers one
    /// apart for Φ, powers of 2 for a gamma; none where the quantile is under 2^−`bits`.
    /// L §7.3.
    fn bracket(&self, bits: u32) -> Result<Option<(BigRat, BigRat)>, NumError> {
        let (points, guess) = match &self.of {
            Rise::Normal | Rise::Poisson(_) => (Points::Grid(0), Big::zero()),
            Rise::Gamma(a) => {
                let least = Big::from_i128(i128::from(bits)).neg()?;
                if self.is_reached(&Points::Powers.at(&least)?, FIRST_BITS)? {
                    return Ok(None);
                }
                (Points::Powers, Big::from_i128(i128::from(level(a)?)))
            }
        };
        let high = self.least(points, guess, FIRST_BITS)?;
        let low = high.sub(&Big::from_u128(1))?;
        Ok(Some((points.at(&low)?, points.at(&high)?)))
    }

    /// Newton's point after `near`, to `to` bits after the point, `gained` more than it had.
    /// With the density at least 2^p, F is read to `to` − p bits, and the density to the
    /// bits gained. L §7.3 (which only sets the time).
    fn closer(&self, near: &Near, gained: i64, to: i64) -> Result<Near, NumError> {
        let x = BigRat::new(&near.units, &Big::from_u128(1).raise(near.words)?)?;
        let steep = self.steepness(&x)?;
        let slope = self.of.density(&x, bits_past(gained, steep)?)?;
        let bits = bits_past(to, steep)?;
        let f = self.of.at(&x, bits)?;
        let gap = f.sub(&Enclosure::rational(&self.level, f.words())?)?;
        // both by the sum of their ends, twice the middle: the twos part
        let (over, under) = (gap.lo().add(gap.hi())?, slope.lo().add(slope.hi())?);
        let words = words_after(to)?.max(near.words);
        let raised = total(&[words, slope.words()])?;
        let moved = over.raise(raised)?.div_floor(&under.raise(gap.words())?)?;
        let finer = words.checked_sub(near.words).ok_or(NumError::Invariant)?;
        Ok(Near {
            units: near.units.raise(finer)?.sub(&moved)?,
            words,
            bits,
        })
    }

    /// A p with the density at `x` at least 2^p, and not far over it. L §7.3.
    fn steepness(&self, x: &BigRat) -> Result<i64, NumError> {
        let mut bits = FIRST_BITS;
        while bits <= LAST_BITS {
            let slope = self.of.density(x, bits)?;
            let long = slope.lo().bits();
            if !slope.lo().is_negative() && long >= SLOPE_BITS {
                let long = i64::try_from(long).map_err(|_| NumError::Invariant)?;
                return minus(minus(long, 1)?, bits_of(slope.words())?.into());
            }
            bits = bits.checked_mul(2).ok_or(NumError::Invariant)?;
        }
        Err(NumError::Undecided)
    }
}

impl Rise {
    /// F(`x`), about 2^−`bits` wide. L §5.16, §7.3.
    fn at(&self, x: &BigRat, bits: u32) -> Result<Enclosure, NumError> {
        let positive = !x.numer().is_zero() && !x.numer().is_negative();
        match self {
            Rise::Normal => Normal::Below(Score::Rational(x.clone())).enclosure(bits),
            Rise::Gamma(a) if positive => {
                let below = Gamma::Lower {
                    a: a.clone(),
                    x: x.clone(),
                };
                below.enclosure(bits)
            }
            // at most x arrivals by the time `mean` when the next comes after it
            Rise::Poisson(mean) if !x.numer().is_negative() => {
                let next = x.numer().div_floor(x.denom())?.add(&Big::from_u128(1))?;
                let come = Gamma::Lower {
                    a: BigRat::integer(next),
                    x: mean.clone(),
                };
                one_less(&come.enclosure(bits)?)
            }
            Rise::Gamma(_) | Rise::Poisson(_) => Enclosure::rational(&rat(0), words_for(bits)?),
        }
    }

    /// F's density at `x`, above 0 for a gamma, about 2^−`bits` wide. L §5.16, §7.3.
    fn density(&self, x: &BigRat, bits: u32) -> Result<Enclosure, NumError> {
        match self {
            Rise::Normal => Normal::Density(Score::Rational(x.clone())).enclosure(bits),
            Rise::Gamma(a) => {
                let per = a.mul(&x.recip()?)?;
                let finer = total(&[bits, whole_bits(&per)?])?;
                let mass = Gamma::Mass {
                    a: a.clone(),
                    x: x.clone(),
                };
                mass.enclosure(finer)?.times(&per)
            }
            Rise::Poisson(_) => Err(NumError::Invariant),
        }
    }

    /// |f′ / f| at `x`, f the density: |x| for Φ's, |(a − 1) / x − 1| for a gamma's. L §7.3.
    fn bend(&self, x: &BigRat) -> Result<BigRat, NumError> {
        let slope = match self {
            Rise::Normal => x.clone(),
            Rise::Gamma(a) => less(&less(a, &rat(1))?.mul(&x.recip()?)?, &rat(1))?,
            Rise::Poisson(_) => return Err(NumError::Invariant),
        };
        if slope.numer().is_negative() {
            return slope.neg();
        }
        Ok(slope)
    }
}

impl Points {
    /// The point of `j`. L §7.3.
    fn at(self, j: &Big) -> Result<BigRat, NumError> {
        match self {
            Points::Grid(words) => BigRat::new(j, &Big::from_u128(1).raise(words)?),
            Points::Powers => {
                let size = j.abs().to_u64().and_then(|size| u32::try_from(size).ok());
                let size = size.ok_or(NumError::NotBuilt("a quantile past 2^(2^32)"))?;
                let power = BigRat::integer(Big::from_u128(2).power(size)?);
                if j.is_negative() {
                    return power.recip();
                }
                Ok(power)
            }
        }
    }
}

/// `a` − `b`. L §7.1.
fn less(a: &BigRat, b: &BigRat) -> Result<BigRat, NumError> {
    a.add(&b.neg()?)
}

/// The greater of two. L §7.1.
fn greater(a: BigRat, b: BigRat) -> Result<BigRat, NumError> {
    Ok(if a.compare(&b)? == Ordering::Less {
        b
    } else {
        a
    })
}

/// `a` − `b`, for counts of bits. L §7.3.
fn minus(a: i64, b: i64) -> Result<i64, NumError> {
    a.checked_sub(b).ok_or(NumError::Invariant)
}

/// The bits after the point that show `shown` bits past 2^`steep`, and a few. L §7.3.
fn bits_past(shown: i64, steep: i64) -> Result<u32, NumError> {
    let bits = minus(shown, minus(steep, 4)?)?.max(8).min(LAST_BITS.into());
    u32::try_from(bits).map_err(|_| NumError::Invariant)
}

/// The fewest words after the point that hold `right` bits; none for a point known only to
/// whole numbers. L §7.3.
fn words_after(right: i64) -> Result<u32, NumError> {
    words_for(u32::try_from(right.max(0)).map_err(|_| NumError::Invariant)?)
}
