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
//!
//! A count's F is a sum, walked out from its likeliest count in whole units, each term with the
//! most it can be off by, so every comparison with q is proven too; an exact tie is told by the
//! least distance two different fractions of those denominators can have.

use super::big::{Big, BigRat};
use super::bound::greater;
use super::enclose::{Enclosure, bits_of, level, total, whole_bits, words_for};
use super::gamma::Gamma;
use super::hull::{Family, count, rat};
use super::normal::{Normal, Score};
use super::rational::{Num, NumError};
use super::real::Real;
use super::series::{MOST_WORK, TOO_LONG};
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
/// The bits a count's chances are held finer than their sum, for the cuts of 2^30 of them.
/// L §7.3 (which only sets the time).
const GUARD_BITS: u32 = 64;
/// The bits at which a chance has all but gone, and the rest of them is bounded. L §7.3 (which
/// only sets the time).
const REST_BITS: u64 = 32;
/// The work of one step of a walk or a series beside its number's own bits. L §7.3 (which only
/// sets the limit).
const STEP_WORK: u64 = 1_024;
/// This file's units of work in one of [`MOST_WORK`]'s, so one is about ¼ ns: a step on a number
/// is as many as its bits, and [`STEP_WORK`]. The quantiles of one call share the limit.
/// L §7.3 (which only sets the limit).
const UNITS: u64 = 40;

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
    /// The quantiles its call works out, this one among them.
    times: u64,
}

/// A distribution function F that rises from 0 to 1.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Rise {
    /// Φ.
    Normal,
    /// P(a, ·), a gamma's of this shape and scale 1.
    Gamma(BigRat),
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

/// A count's chances, each through the one before it: k + 1's is `weight(k)`·`more` over
/// (k + 1)·`less` times k's. That ratio falls as k grows, or stays, so the chances rise to one
/// count, the mode, and fall from it on. L §5.16.
struct Counts {
    /// Whose.
    of: Count,
    /// A poisson's mean, a binomial's chance of a success and a negbin's of a failure: its
    /// numerator.
    more: Big,
    /// The mean's denominator, the chance of a failure over the same one, and the chance of a
    /// failure's.
    less: Big,
}

/// A distribution of counts. L §5.16.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Count {
    /// Arrivals, at a mean of them.
    Poisson,
    /// Successes in this many trials.
    Binomial(u64),
    /// Failures before this many successes.
    Negbin(u64),
}

/// What one look at a count's chances tells.
enum Look {
    /// The quantile.
    Told(u64),
    /// That the sum up to this count is equal to the level, or nearer than the look can tell.
    Near(u64),
}

/// Which way from the mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    /// To the counts under it.
    Down,
    /// To those over it.
    Up,
}

/// A count's chance over another's.
struct Ratio {
    /// The count.
    at: u64,
    /// The ratio's numerator.
    over: Big,
    /// Its denominator.
    under: Big,
}

/// A count's chance, in units of a fraction of the mode's.
#[derive(Clone)]
struct Chance {
    /// The count.
    at: u64,
    /// The whole units of it that are proven.
    size: Big,
    /// The most units it is over that.
    off: i128,
}

/// A sum of chances, in their units.
struct Sum {
    /// The whole units of it that are proven.
    least: Big,
    /// The most units it is over that.
    off: Big,
}

/// What the sum up to a count needs, less the sum below the mode, to hold q of the whole.
struct Need {
    /// At least this many units.
    lo: Big,
    /// At most this many.
    hi: Big,
    /// The bits of the whole sum past those of q's denominator, if any are.
    bits: Option<u64>,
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
    /// - **A count,** exact: the least whole number at which the sum reaches q ([`Counts`]), and
    ///   a binomial's that needs no sum, whatever its trials.
    ///
    /// `times` is the quantiles its call works out, this one among them: what they take is
    /// measured before any is, and shared.
    ///
    /// # Errors
    ///
    /// `NumError::NotBuilt` for a call past [`MOST_WORK`]; a gamma's and a normal's comes when
    /// it is rounded.
    pub(super) fn quantile(
        self,
        params: &[BigRat],
        q: &BigRat,
        times: u64,
    ) -> Result<Real, NumError> {
        let standard = |of: Rise| Quantile {
            of,
            level: q.clone(),
            times,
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
            (Family::Poisson | Family::Binomial | Family::Negbin, _) => {
                if let (Family::Binomial, [n, p]) = (self, params)
                    && let Some(least) = with_no_sum(n, p, q)?
                {
                    return Ok(Real::known(least));
                }
                let least = Counts::of(self, params)?.reaching(q, times)?;
                Ok(Real::known(BigRat::integer(whole(least))))
            }
            _ => Err(NumError::Invariant),
        }
    }
}

impl Quantile {
    /// It between two points under 2^−`bits` apart, F below q at the low one and at least q at
    /// the high one. L §5.16, §7.3.
    ///
    /// # Errors
    ///
    /// `NumError::NotBuilt` where its call would go past [`MOST_WORK`].
    pub(super) fn enclosure(&self, bits: u32) -> Result<Enclosure, NumError> {
        is_built(&self.work(bits)?, self.times)?;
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

    /// About the work of [`Quantile::enclosure`]. L §7.3 (which only sets the limit).
    ///
    /// F is read about 6 + log₂ l + ½·log₂ a times with the first bits, and 5 with all of them:
    /// a is the shape, 0 for Φ, and l the first bits × ln 2. A read's series take
    /// 3·l + 8·√(2·a·l) terms, l now by the bits that show, and its ln x and e^y 5 × the square
    /// of all its bits. The numbers are fitted to times on the reference Mac.
    fn work(&self, bits: u32) -> Result<Big, NumError> {
        let first = u64::from(self.first_bits()?);
        let shape = match &self.of {
            Rise::Normal => Big::zero(),
            Rise::Gamma(a) => a.numer().div_floor(a.denom())?.add(&whole(1))?,
        };
        let half = whole(shape.bits()).div_floor(&whole(2))?;
        let nats = |of: &Big| of.mul(&whole(7))?.div_floor(&whole(10));
        let read = |shown: &Big, all: &Big| {
            let l = nats(shown)?;
            let root = shape.mul(&l)?.mul(&whole(2))?.iroot(2)?;
            let terms = l.mul(&whole(3))?.add(&root.mul(&whole(8))?)?;
            let series = terms.mul(&shown.add(&whole(STEP_WORK))?)?;
            series.add(&all.mul(all)?.mul(&whole(5))?)
        };
        let shown = whole(bits.into()).add(&half)?;
        let last = read(&shown, &shown.add(&whole(first))?)?.mul(&whole(5))?;
        let looks = whole(nats(&whole(first))?.bits())
            .add(&half)?
            .add(&whole(6))?;
        read(&whole(FIRST_BITS.into()), &whole(first))?
            .mul(&looks)?
            .add(&last)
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
        let first = self.first_bits()?;
        let Some((mut lo, mut hi)) = self.bracket(bits)? else {
            return Ok(Near {
                units: Big::zero(),
                words: 0,
                bits: first,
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
            if self.is_reached(&middle, first)? {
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
            bits: first,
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

    /// The bits F is first looked at with: [`FIRST_BITS`] past those that tell q from 0 and 1.
    /// L §7.3 (which only sets the time).
    fn first_bits(&self) -> Result<u32, NumError> {
        total(&[FIRST_BITS, depth(&self.level)?])
    }

    /// Two points, F below q at the first and at least q at the second: whole numbers one
    /// apart for Φ, powers of 2 for a gamma; none where the quantile is under 2^−`bits`.
    /// L §7.3.
    fn bracket(&self, bits: u32) -> Result<Option<(BigRat, BigRat)>, NumError> {
        let first = self.first_bits()?;
        let (points, guess) = match &self.of {
            Rise::Normal => (Points::Grid(0), Big::zero()),
            Rise::Gamma(a) => {
                let least = Big::from_i128(i128::from(bits)).neg()?;
                if self.is_reached(&Points::Powers.at(&least)?, first)? {
                    return Ok(None);
                }
                (Points::Powers, Big::from_i128(i128::from(level(a)?)))
            }
        };
        let high = self.least(points, guess, first)?;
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
            Rise::Gamma(_) => Enclosure::rational(&rat(0), words_for(bits)?),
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
        }
    }

    /// |f′ / f| at `x`, f the density: |x| for Φ's, |(a − 1) / x − 1| for a gamma's. L §7.3.
    fn bend(&self, x: &BigRat) -> Result<BigRat, NumError> {
        let slope = match self {
            Rise::Normal => x.clone(),
            Rise::Gamma(a) => less(&less(a, &rat(1))?.mul(&x.recip()?)?, &rat(1))?,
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

impl Counts {
    /// The counts of `family` at `params`. L §5.16.
    fn of(family: Family, params: &[BigRat]) -> Result<Counts, NumError> {
        let (of, ratio) = match (family, params) {
            (Family::Poisson, [mean]) => (Count::Poisson, mean.clone()),
            (Family::Binomial, [n, p]) => {
                let (more, both) = (p.numer().clone(), p.denom());
                let less = both.sub(&more)?;
                let of = Count::Binomial(count(n)?);
                return Ok(Counts { of, more, less });
            }
            (Family::Negbin, [mean, size]) => {
                let missed = mean.mul(&size.add(mean)?.recip()?)?;
                (Count::Negbin(count(size)?), missed)
            }
            _ => return Err(NumError::Invariant),
        };
        let (more, less) = (ratio.numer().clone(), ratio.denom().clone());
        Ok(Counts { of, more, less })
    }

    /// The least count that holds a chance of `q` at or under it, `q` above 0 and below 1, one
    /// of `times` that its call works out. L §5.16 (type 1).
    ///
    /// Each look is measured before it is taken. A later one is needed only where q is as near to
    /// a sum as the last one's bits can't tell: twice as fine while that may be a near miss
    /// ([`Counts::miss_bits`]), and then at once as fine as proves the two equal.
    ///
    /// # Errors
    ///
    /// `NumError::NotBuilt` past [`MOST_WORK`].
    fn reaching(&self, q: &BigRat, times: u64) -> Result<u64, NumError> {
        let mode = self.mode()?;
        let miss = self.miss_bits(q)?;
        let mut bits = total(&[FIRST_BITS, depth(q)?])?;
        let mut work = Big::zero();
        loop {
            // a scale whose length passes 32 bits is past any work too
            let (words, long) = scale_of(bits).map_err(|_| TOO_LONG)?;
            work = work.add(&self.work(mode, long)?)?;
            is_built(&work, times)?;
            let peak = Chance {
                at: mode,
                size: Big::from_u128(1).raise(words)?,
                off: 0,
            };
            let near = match self.found(&peak, q)? {
                Look::Told(least) => return Ok(least),
                Look::Near(count) => count,
            };
            let twice = bits.checked_mul(2).ok_or(TOO_LONG)?;
            bits = match self.grain(near)? {
                Some(grain) if u64::from(bits) >= miss => {
                    let equal = grain.checked_add(miss).ok_or(TOO_LONG)?;
                    u32::try_from(equal).map_err(|_| TOO_LONG)?.max(twice)
                }
                _ => twice,
            };
        }
    }

    /// The bits that tell `q` from a sum it isn't equal to, unless the two are nearer than
    /// numbers of their length come by chance: the first look's, and twice those of `q` and of
    /// the parameters. L §7.3 (which only sets the time and the limit: [`Counts::meets`] proves
    /// what a look tells).
    fn miss_bits(&self, q: &BigRat) -> Result<u64, NumError> {
        [&self.more, &self.less, q.numer(), q.denom()]
            .iter()
            .try_fold(u64::from(FIRST_BITS), |sum, part| {
                part.bits().checked_mul(2)?.checked_add(sum)
            })
            .ok_or(TOO_LONG)
    }

    /// At most the work of [`Counts::found`], the chance of the `mode` as many `bits` long:
    /// both sides walked, and the longer one again. L §7.3 (which only sets the limit).
    ///
    /// The search goes no further out than the sides did: at the last count of either, the sum
    /// is told from q or can't be.
    fn work(&self, mode: u64, bits: u32) -> Result<Big, NumError> {
        let down = whole(self.steps((mode, bits), Way::Down)?);
        let up = whole(self.steps((mode, bits), Way::Up)?);
        let bits = whole(bits.into());
        let longer = if down.order(&up) == Ordering::Less {
            &up
        } else {
            &down
        };
        let steps = down.add(&up)?.add(longer)?;
        // a chance times a ratio's parts: by the product of their bits where both are long
        let ratio = whole(self.more.bits()).add(&whole(self.less.bits()))?;
        let product = bits.mul(&ratio)?.div_floor(&whole(256))?;
        steps.mul(&bits.add(&product)?.add(&whole(STEP_WORK))?)
    }

    /// At most the counts one side of the `mode` is walked out to, its chance as many `bits`
    /// long. L §5.16, §7.3.
    ///
    /// The ratios r fall on the way out, so each of the d steps from the d-th on is at most the
    /// d-th's, and takes at least (1 − r) × 36/25 bits off a chance, for −log₂ r is at least
    /// (1 − r) × log₂ e. The walk ends where the peak's bits are gone, or at the last count.
    fn steps(&self, (mode, bits): (u64, u32), way: Way) -> Result<u64, NumError> {
        // in 2^−64 of a bit
        let mut left = whole(bits.into()).raise(2)?;
        let mut next = 1_u64;
        loop {
            let gone = next.checked_sub(1).ok_or(NumError::Invariant)?;
            let from = match way {
                Way::Down => mode.checked_sub(gone),
                Way::Up => mode.checked_add(gone),
            };
            let last = match (way, self.of) {
                (Way::Down, _) => mode,
                (Way::Up, Count::Binomial(n)) => n.checked_sub(mode).ok_or(NumError::Invariant)?,
                (Way::Up, Count::Poisson | Count::Negbin(_)) => u64::MAX,
            };
            if gone >= last {
                return Ok(last);
            }
            let ratio = self.ratio(from.ok_or(TOO_LONG)?, way)?;
            let Ratio { over, under, .. } = ratio.ok_or(NumError::Invariant)?;
            let short = under.sub(&over)?.mul(&whole(36))?.raise(2)?;
            let taken = short.div_floor(&under.mul(&whole(25))?)?;
            let block = taken.mul(&whole(next))?;
            if left.order(&block) != Ordering::Greater {
                let steps = left.div_floor(&taken)?.add(&whole(1))?.add(&whole(gone))?;
                return Ok(steps.to_u64().ok_or(TOO_LONG)?.min(last));
            }
            left = left.sub(&block)?;
            next = next.checked_mul(2).ok_or(TOO_LONG)?;
        }
    }

    /// [`Counts::reaching`] with the chances in units of the likeliest count's, `peak`.
    /// L §5.16, §7.3.
    ///
    /// The sum up to a count reaches q of the whole sum exactly when, less the sum below the
    /// mode, it reaches what q of the whole is over that. So the search starts at the mode, and
    /// goes down while the sum still does without the count left, or up until it does.
    fn found(&self, peak: &Chance, q: &BigRat) -> Result<Look, NumError> {
        let below = self.side(peak, Way::Down)?;
        let above = self.side(peak, Way::Up)?;
        let least = below.least.add(&peak.size)?.add(&above.least)?;
        let most = least.add(&below.off)?.add(&above.off)?;
        let part = |of: &Big| of.mul(q.numer())?.div_floor(q.denom());
        let need = Need {
            lo: part(&least)?.sub(&below.least)?.sub(&below.off)?,
            hi: part(&most)?.add(&Big::from_u128(1))?.sub(&below.least)?,
            bits: least.bits().checked_sub(q.denom().bits()),
        };
        let mut last = peak.clone();
        let mut sum = Sum::zero();
        if let Some(under) = peak.at.checked_sub(1) {
            let Some(reached) = self.meets(&need, &sum, under)? else {
                return Ok(Look::Near(under));
            };
            if reached {
                return self.down(&last, &need);
            }
        }
        sum.gain(&last)?;
        while let Some(ratio) = self.ratio(last.at, Way::Up)? {
            match self.meets(&need, &sum, last.at)? {
                None => return Ok(Look::Near(last.at)),
                Some(true) => break,
                Some(false) => last = last.next(&ratio)?,
            }
            sum.gain(&last)?;
        }
        Ok(Look::Told(last.at))
    }

    /// [`Counts::found`] below the mode `peak`, where the sum up to the count under it is
    /// known to reach `need`: the last count that sum can't do without. L §5.16.
    fn down(&self, peak: &Chance, need: &Need) -> Result<Look, NumError> {
        let mut last = peak.clone();
        let mut sum = Sum::zero();
        while let Some(ratio) = self.ratio(last.at, Way::Down)? {
            last = last.next(&ratio)?;
            sum.lose(&last)?;
            let Some(under) = last.at.checked_sub(1) else {
                break;
            };
            match self.meets(need, &sum, under)? {
                None => return Ok(Look::Near(under)),
                Some(true) => (),
                Some(false) => break,
            }
        }
        Ok(Look::Told(last.at))
    }

    /// Whether `sum`, of the counts up to `k` less those below the mode, reaches `need`; none
    /// where it can't be told. L §5.16.
    ///
    /// The sum up to k and q are fractions over one denominator, q's own times
    /// 2^[`Counts::grain`] at most, so where they are nearer to each other than 1 over that
    /// they are equal, and the sum reaches q.
    fn meets(&self, need: &Need, sum: &Sum, k: u64) -> Result<Option<bool>, NumError> {
        if sum.least.order(&need.hi) != Ordering::Less {
            return Ok(Some(true));
        }
        if sum.least.add(&sum.off)?.order(&need.lo) == Ordering::Less {
            return Ok(Some(false));
        }
        let apart = need.hi.sub(&need.lo)?.add(&sum.off)?.bits();
        let equal = self
            .grain(k)?
            .and_then(|grain| grain.checked_add(apart))
            .zip(need.bits)
            .is_some_and(|(least, bits)| least < bits);
        Ok(equal.then_some(true))
    }

    /// The bits of the denominator the sum up to `k` is a fraction over; none for a poisson,
    /// whose sums are no fractions, so that none is q. L §5.16.
    fn grain(&self, k: u64) -> Result<Option<u64>, NumError> {
        let (both, times) = match self.of {
            Count::Poisson => return Ok(None),
            Count::Binomial(n) => (self.more.add(&self.less)?.bits(), Some(n)),
            Count::Negbin(size) => (self.less.bits(), size.checked_add(k)),
        };
        Ok(times.and_then(|times| both.checked_mul(times)))
    }

    /// The chances of the counts on one side of `peak`, the mode, in its units: each from the
    /// one before, until none is left or the rest is under a geometric series'. L §5.16.
    fn side(&self, peak: &Chance, way: Way) -> Result<Sum, NumError> {
        let mut last = peak.clone();
        let mut sum = Sum::zero();
        while let Some(ratio) = self.ratio(last.at, way)? {
            if last.size.bits() <= REST_BITS {
                // the ratios fall on the way out, so the rest is at most r + r² + … times it
                let most = last.size.add(&Big::from_i128(last.off))?.mul(&ratio.over)?;
                let rest = most.div_floor(&ratio.under.sub(&ratio.over)?)?;
                sum.off = sum.off.add(&rest)?.add(&Big::from_u128(1))?;
                break;
            }
            last = last.next(&ratio)?;
            sum.gain(&last)?;
        }
        Ok(sum)
    }

    /// The likeliest count, the higher of two: the least k whose next is less likely. L §5.16.
    ///
    /// From `weight(k)`·`more` = (k + 1)·`less`, which is linear in k.
    fn mode(&self) -> Result<u64, NumError> {
        let over = self.weight(0)?.mul(&self.more)?.sub(&self.less)?;
        if over.is_negative() {
            return Ok(0);
        }
        let falls = match self.of {
            Count::Poisson => self.less.clone(),
            Count::Binomial(_) => self.less.add(&self.more)?,
            Count::Negbin(_) => self.less.sub(&self.more)?,
        };
        let mode = over.div_floor(&falls)?.add(&whole(1))?;
        let mode = mode.to_u64().ok_or(TOO_LONG)?;
        Ok(match self.of {
            Count::Binomial(n) => mode.min(n),
            Count::Poisson | Count::Negbin(_) => mode,
        })
    }

    /// The part of the ratio of k + 1's chance to k's that isn't the same for all: 1, the
    /// trials that aren't successes yet, or the size and the failures so far. L §5.16.
    fn weight(&self, k: u64) -> Result<Big, NumError> {
        let weight = match self.of {
            Count::Poisson => Some(1),
            Count::Binomial(n) => n.checked_sub(k),
            Count::Negbin(size) => size.checked_add(k),
        };
        weight.map(whole).ok_or(TOO_LONG)
    }

    /// The count beside `k` on the way out, and its chance over k's; none past the last.
    /// L §5.16.
    fn ratio(&self, k: u64, way: Way) -> Result<Option<Ratio>, NumError> {
        if way == Way::Down {
            let Some(at) = k.checked_sub(1) else {
                return Ok(None);
            };
            let over = whole(k).mul(&self.less)?;
            let under = self.weight(at)?.mul(&self.more)?;
            return Ok(Some(Ratio { at, over, under }));
        }
        if matches!(self.of, Count::Binomial(n) if n == k) {
            return Ok(None);
        }
        let at = k.checked_add(1).ok_or(TOO_LONG)?;
        let over = self.weight(k)?.mul(&self.more)?;
        let under = whole(at).mul(&self.less)?;
        Ok(Some(Ratio { at, over, under }))
    }
}

impl Chance {
    /// The chance `ratio` gives after this one, a ratio of at most 1: what it is short by falls
    /// with it, and the cut to a whole number adds at most 1. L §5.16, §7.3.
    fn next(&self, ratio: &Ratio) -> Result<Chance, NumError> {
        Ok(Chance {
            at: ratio.at,
            size: self.size.mul(&ratio.over)?.div_floor(&ratio.under)?,
            off: self.off.checked_add(1).ok_or(TOO_LONG)?,
        })
    }
}

impl Sum {
    /// Of nothing. L §7.1.
    fn zero() -> Sum {
        Sum {
            least: Big::zero(),
            off: Big::zero(),
        }
    }

    /// `one` more. L §5.16.
    fn gain(&mut self, one: &Chance) -> Result<(), NumError> {
        self.least = self.least.add(&one.size)?;
        self.off = self.off.add(&Big::from_i128(one.off))?;
        Ok(())
    }

    /// `one` less: its low end is less the most it can be. L §5.16.
    fn lose(&mut self, one: &Chance) -> Result<(), NumError> {
        let off = Big::from_i128(one.off);
        self.least = self.least.sub(&one.size)?.sub(&off)?;
        self.off = self.off.add(&off)?;
        Ok(())
    }
}

/// The quantile of a binomial of `n` trials, each a success by a chance of `p`, where it needs
/// no sum: at a p of 0 or 1 there is one count, at a level of 1 it is every trial, and at ½ and
/// ½, where as many are likely from either end, half of them or the lower of the middle two.
/// L §5.16.
fn with_no_sum(n: &BigRat, p: &BigRat, q: &BigRat) -> Result<Option<BigRat>, NumError> {
    let half = BigRat::from_reduced_i128(1, 2);
    if p.numer().is_zero() {
        return Ok(Some(rat(0)));
    }
    if p == &rat(1) || q == &rat(1) {
        return Ok(Some(n.clone()));
    }
    if p == &half && q == &half {
        let middle = n.numer().div_floor(&n.denom().mul(&whole(2))?)?;
        return Ok(Some(BigRat::integer(middle)));
    }
    Ok(None)
}

/// The words of a look with `bits` bits, its guard's among them, and the bits of the mode's
/// chance at that scale. L §7.3 (which only sets the time).
///
/// # Errors
///
/// `NumError::Invariant` for a scale past 32 bits of length.
fn scale_of(bits: u32) -> Result<(u32, u32), NumError> {
    let words = words_for(total(&[bits, GUARD_BITS])?)?;
    Ok((words, total(&[bits_of(words)?, 1])?))
}

/// Whether `times` quantiles of this `work` each are built. L §7.3 (which only sets the limit).
///
/// # Errors
///
/// `NumError::NotBuilt` past [`MOST_WORK`].
fn is_built(work: &Big, times: u64) -> Result<(), NumError> {
    let most = whole(MOST_WORK).mul(&whole(UNITS))?;
    if work.mul(&whole(times))?.order(&most) == Ordering::Greater {
        return Err(TOO_LONG);
    }
    Ok(())
}

/// The bits that tell `q`, above 0 and below 1, from both: its and 1 − `q`'s to their first.
/// L §7.3.
fn depth(q: &BigRat) -> Result<u32, NumError> {
    let rest = less(&rat(1), q)?;
    total(&[whole_bits(&q.recip()?)?, whole_bits(&rest.recip()?)?])
}

/// `n` as a big whole number. L §7.1.
fn whole(n: u64) -> Big {
    Big::from_u128(n.into())
}

/// `a` − `b`. L §7.1.
pub(super) fn less(a: &BigRat, b: &BigRat) -> Result<BigRat, NumError> {
    a.add(&b.neg()?)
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

#[cfg(test)]
mod tests {
    use super::{Chance, Counts, NoQuantile, Quantile, Rise, TOO_LONG, Way};
    use crate::num::Num;
    use crate::num::big::{Big, BigRat};
    use crate::num::hull::Family::{
        self, Binomial, Exponential, Gamma, Lognormal, Negbin, Normal, Poisson, Uniform,
    };
    use crate::num::hull::{Law, Reading};
    use crate::num::real::CAP_BITS;

    fn rat(n: i128, d: i128) -> BigRat {
        BigRat::new(&Big::from_i128(n), &Big::from_i128(d)).expect("a fraction")
    }

    /// 10^−`places`.
    fn tiny(places: u32) -> BigRat {
        let ten = Big::pow(10, places).expect("a power");
        BigRat::new(&Big::from_u128(1), &ten).expect("a fraction")
    }

    /// 1 less it.
    fn rest(of: &BigRat) -> BigRat {
        rat(1, 1)
            .add(&of.neg().expect("its negative"))
            .expect("1 less it")
    }

    /// A lognormal whose quantile at the level [`beside`] is within 10^−31 of 1.
    fn near_one() -> Vec<BigRat> {
        vec![rat(3, 10), rat(11, 10)]
    }

    /// Its chance to be at most 1, to 31 digits.
    fn beside() -> BigRat {
        let level = "0.3925314342737797065528283691612";
        Num::parse_decimal(level).expect("a level").to_big()
    }

    /// The quantile to a step of 10^−`places`, as it prints.
    fn to(family: Family, params: &[BigRat], q: &BigRat, places: u32) -> String {
        let step = Num::from_big(tiny(places)).expect("a step");
        let real = family.quantile(params, q, 1).expect("a quantile");
        let near = real.nearest(&step, CAP_BITS).expect("rounded");
        near.q.to_text().expect("its digits")
    }

    #[test]
    fn a_quantile_by_its_definition() {
        // L §5.16, §7.3: each figure held by T's second method, which shares no series with
        // the engine: F is under q half a step below it and at least q half a step above
        let half = rat(1, 2);
        let past_half = half.add(&tiny(40)).expect("½ and a little");
        let rows = [
            (
                Normal,
                vec![rat(0, 1), rat(1, 1)],
                rat(39, 40),
                6,
                "1.959964",
            ),
            (
                Normal,
                vec![rat(0, 1), rat(1, 1)],
                rat(3, 10),
                12,
                "-0.524400512708",
            ),
            (Normal, vec![rat(10, 1), rat(5, 2)], rat(1, 100), 2, "4.18"),
            (Normal, vec![rat(0, 1), rat(1, 1)], tiny(300), 4, "-37.0471"),
            (
                Normal,
                vec![rat(0, 1), rat(1, 1)],
                rest(&tiny(40)),
                4,
                "13.3109",
            ),
            (
                Normal,
                vec![rat(0, 1), rat(1, 1)],
                past_half,
                45,
                "0.000000000000000000000000000000000000000250663",
            ),
            (
                Lognormal,
                vec![rat(1, 2), rat(6, 5)],
                rat(9, 10),
                4,
                "7.6742",
            ),
            (
                Lognormal,
                vec![rat(-3, 1), rat(1, 100)],
                rat(1, 5),
                8,
                "0.04936981",
            ),
            // m + s·z within 10^−31 of 0, on either side of it at a coarse step's bits
            (Lognormal, near_one(), beside(), 0, "1"),
            (Lognormal, near_one(), beside(), 6, "1"),
            (
                Lognormal,
                near_one(),
                beside(),
                33,
                "1.00000000000000000000000000000002 (1)",
            ),
            (Exponential, vec![rat(1, 4)], rat(19, 20), 4, "11.9829"),
            (
                Gamma,
                vec![rat(37, 10), rat(2, 1)],
                rat(3, 10),
                6,
                "5.012452",
            ),
            (
                Gamma,
                vec![rat(1, 50), rat(1, 1)],
                rat(2, 5),
                25,
                "0.0000000000000000000072342",
            ),
            (
                Gamma,
                vec![rat(1, 1), rat(3, 1)],
                rat(999, 1_000),
                3,
                "20.723",
            ),
            (Gamma, vec![rat(250, 1), rat(1, 1)], tiny(20), 3, "130.414"),
            (Gamma, vec![rat(1, 1_000), rat(1, 1)], rat(1, 5), 3, "0"),
            (Poisson, vec![rat(7, 2)], rat(9, 10), 0, "6"),
            (Poisson, vec![rat(1, 5)], half, 0, "0"),
            (Poisson, vec![rat(40, 1)], tiny(12), 0, "5"),
            (Poisson, vec![rat(40, 1)], rest(&tiny(12)), 0, "92"),
        ];
        for (family, params, q, places, expected) in rows {
            let got = to(family, &params, &q, places);
            assert_eq!(got, expected, "{family:?} at {q:?}");
        }
    }

    #[test]
    fn a_quantile_known_as_it_is_made() {
        // L §5.16: a uniform's a + q(b − a), the medians of the symmetric ones, a count
        let exact = |family: Family, params: &[BigRat], q: &BigRat| {
            let real = family.quantile(params, q, 1).expect("a quantile");
            real.exact().expect("a number").map(|v| v.to_big())
        };
        let half = rat(1, 2);
        let uniform = [rat(-1, 1), rat(4, 1)];
        assert_eq!(exact(Uniform, &uniform, &rat(1, 3)), Some(rat(2, 3)), "⅓");
        assert_eq!(exact(Uniform, &uniform, &rat(1, 1)), Some(rat(4, 1)), "all");
        let normal = [rat(7, 3), rat(2, 1)];
        assert_eq!(exact(Normal, &normal, &half), Some(rat(7, 3)), "the median");
        assert_eq!(exact(Normal, &normal, &rat(1, 3)), None, "another level");
        let lognormal = [rat(0, 1), rat(2, 1)];
        assert_eq!(exact(Lognormal, &lognormal, &half), Some(rat(1, 1)), "e^0");
        let gamma = [rat(1, 1), rat(1, 1)];
        assert_eq!(exact(Gamma, &gamma, &half), None, "ln 2");
        let arrivals = [rat(1, 1)];
        assert_eq!(exact(Poisson, &arrivals, &half), Some(rat(1, 1)), "a count");
    }

    /// A place in a list as a count.
    fn place(at: usize) -> u64 {
        u64::try_from(at).expect("a short list")
    }

    /// Each of a count's own sums up to `last`, as a level, has its count, and a level a little
    /// over it the next one: `sum` is the exact `cdf`.
    fn ties(family: Family, params: &[BigRat], last: u64, sum: &[BigRat]) {
        let least = |q: &BigRat| to(family, params, q, 0);
        for (k, q) in (0_u64..).zip(sum) {
            let at = sum.iter().position(|other| other == q).expect("itself");
            assert_eq!(least(q), at.to_string(), "{family:?} {params:?}: {k}'s sum");
            let past = q.add(&tiny(60)).expect("a little over it");
            let next = sum.iter().position(|other| {
                other.compare(&past).expect("an order") != core::cmp::Ordering::Less
            });
            if let Some(next) = next {
                assert_eq!(least(&past), next.to_string(), "{family:?} past {k}'s");
            }
            assert!(k <= last, "a sum past the last count");
        }
    }

    /// F at `k`, exactly.
    fn up_to(family: Family, params: &[BigRat], k: u64) -> BigRat {
        let reading = Reading::Cdf;
        let sum = Law { reading, family }.at(params, &rat(i128::from(k), 1));
        let sum = sum.and_then(|sum| sum.exact()).expect("a sum");
        sum.expect("a rational").to_big()
    }

    #[test]
    fn a_level_that_is_one_of_the_sums_has_its_count() {
        // L §5.16: type 1, the smallest value with cdf ≥ q, the sums exact fractions
        for n in [0_u64, 1, 2, 5, 12] {
            for p in [rat(0, 1), rat(2, 7), rat(1, 2), rat(9, 10), rat(1, 1)] {
                let sums: Vec<BigRat> = (0..=n)
                    .map(|k| up_to(Binomial, &[rat(i128::from(n), 1), p.clone()], k))
                    .filter(|sum| !sum.numer().is_zero())
                    .collect();
                if place(sums.len()) <= n {
                    // a chance of 1: every trial, whatever the level
                    let all = to(Binomial, &[rat(i128::from(n), 1), p], &rat(1, 3), 0);
                    assert_eq!(all, n.to_string(), "{n} sure ones");
                    continue;
                }
                ties(Binomial, &[rat(i128::from(n), 1), p], n, &sums);
            }
        }
        for (mean, size) in [(rat(3, 1), 1_u64), (rat(1, 3), 2), (rat(9, 2), 4)] {
            let sums: Vec<BigRat> = (0..=14)
                .map(|k| up_to(Negbin, &[mean.clone(), rat(i128::from(size), 1)], k))
                .collect();
            ties(Negbin, &[mean, rat(i128::from(size), 1)], 14, &sums);
        }
    }

    #[test]
    fn a_binomial_that_needs_no_sum() {
        // L §5.16: one count at a chance of 0 or 1, every trial at a level of 1, half of them at
        // ½ and ½, the lower of the middle two; whatever the trials
        let many = BigRat::integer(Big::pow(10, 40).expect("a power"));
        let odd = many.add(&rat(1, 1)).expect("one more");
        let half = many.mul(&rat(1, 2)).expect("its half");
        let least = |n: &BigRat, p: BigRat, q: BigRat| {
            let real = Binomial
                .quantile(&[n.clone(), p], &q, 1)
                .expect("a quantile");
            real.exact().expect("a number").expect("a count").to_big()
        };
        assert_eq!(least(&many, rat(0, 1), rat(1, 1)), rat(0, 1), "none can be");
        assert_eq!(least(&many, rat(1, 1), rat(1, 9)), many, "all are");
        assert_eq!(least(&many, rat(1, 9), rat(1, 1)), many, "all may be");
        assert_eq!(least(&many, rat(1, 2), rat(1, 2)), half, "even");
        assert_eq!(least(&odd, rat(1, 2), rat(1, 2)), half, "odd");
        for (n, p, q, k) in [
            (9, rat(1, 2), rat(1, 2), 4),
            (8, rat(1, 2), rat(1, 2), 4),
            (9, rat(1, 2), rat(51, 100), 5),
            (9, rat(1, 3), rat(1, 2), 3),
            // the mean less 0.5244 deviations of 14 491
            (1_000_000_000, rat(3, 10), rat(3, 10), 299_992_401),
        ] {
            assert_eq!(least(&rat(n, 1), p, q), rat(k, 1), "{n} trials");
        }
    }

    #[test]
    fn a_walk_is_measured_before_it_is_taken() {
        // the bound on its steps is never under them, nor half as many again
        let rows = [
            (Poisson, vec![rat(5, 2)], 2),
            (Poisson, vec![rat(1_000_000, 1)], 4),
            (Binomial, vec![rat(100_000, 1), rat(3, 10)], 6),
            (Binomial, vec![rat(12, 1), rat(1, 2)], 6),
            (Negbin, vec![rat(1_000, 1), rat(5, 1)], 4),
        ];
        for (family, params, words) in rows {
            let counts = Counts::of(family, &params).expect("counts");
            let peak = Chance {
                at: counts.mode().expect("a mode"),
                size: Big::from_u128(1).raise(words).expect("a power"),
                off: 0,
            };
            for way in [Way::Down, Way::Up] {
                let (mut last, mut taken) = (peak.clone(), 0_u64);
                while !last.size.is_zero()
                    && let Some(ratio) = counts.ratio(last.at, way).expect("a ratio")
                {
                    last = last.next(&ratio).expect("the next");
                    taken += 1;
                }
                let long = u32::try_from(peak.size.bits()).expect("its bits");
                let most = counts.steps((peak.at, long), way).expect("measured");
                assert!(taken <= most, "{family:?} {way:?}: {taken} is over {most}");
                assert!(
                    2 * most <= 3 * taken + 120,
                    "{family:?} {way:?}: {most} for {taken}"
                );
            }
        }
    }

    #[test]
    fn a_call_of_too_much_work_isn_t_built() {
        // pick P31: refused at once, by what all the quantiles of a call take together
        let third = rat(1, 3);
        let counts = |family: Family, params: &[BigRat], times: u64| {
            Counts::of(family, params).and_then(|counts| counts.reaching(&third, times))
        };
        let wide = rat(100_000_000_000_000_000, 1);
        assert_eq!(counts(Poisson, &[wide], 1), Err(TOO_LONG), "a wide one");
        let past = rat(i128::MAX, 1);
        assert_eq!(counts(Poisson, &[past], 1), Err(TOO_LONG), "past 64 bits");
        // a level that is a sum: the look that proves it is measured, and taken or not
        let half = |n: i128| {
            let even = [rat(n, 1), rat(n, 1)];
            Counts::of(Negbin, &even).and_then(|walk| walk.reaching(&rat(1, 2), 1))
        };
        assert_eq!(half(900), Ok(899), "as many failures as successes");
        assert_eq!(half(200_000), Err(TOO_LONG), "too many to prove it");
        assert_eq!(half(1 << 40), Err(TOO_LONG), "a proof past 32 bits");
        let brim = half(1_073_741_799);
        assert_eq!(
            brim,
            Err(TOO_LONG),
            "a proof that fills 32 bits, its guard past them"
        );
        let few = [rat(1_000, 1)];
        assert_eq!(counts(Poisson, &few, 1), Ok(986), "a small one");
        let share = counts(Poisson, &few, 1_000_000_000);
        assert_eq!(share, Err(TOO_LONG), "so many of them");
        let of = |shape: BigRat, times: u64| Quantile {
            of: Rise::Gamma(shape),
            level: rat(1, 3),
            times,
        };
        assert!(of(rat(3, 1), 1).enclosure(64).is_ok(), "a small shape");
        let many = of(rat(3, 1), 1_000_000).enclosure(64);
        assert_eq!(many, Err(TOO_LONG), "so many of them");
        let long = BigRat::integer(Big::pow(10, 4_000).expect("a power"));
        assert_eq!(of(long, 1).enclosure(64), Err(TOO_LONG), "a long shape");
    }

    #[test]
    fn a_level_with_no_quantile() {
        // L §5.16, §8.4: above 0 and at most 1; 1 only where the support ends
        let why = |family, q: &str| {
            let q = Num::parse_decimal(q).expect("a level");
            NoQuantile::of(family, &q).expect("told")
        };
        let bounded = [None, Some(Uniform), Some(Binomial)];
        let unbounded = [Normal, Lognormal, Exponential, Gamma, Poisson, Negbin];
        for family in bounded.into_iter().chain(unbounded.map(Some)) {
            for q in ["0", "-1", "1.5"] {
                assert_eq!(
                    why(family, q),
                    Some(NoQuantile::NoSmallest),
                    "{family:?} at {q}"
                );
            }
            assert_eq!(why(family, "0.5"), None, "{family:?} at ½");
            let at_1 = (!bounded.contains(&family)).then_some(NoQuantile::Unbounded);
            assert_eq!(why(family, "1"), at_1, "{family:?} at 1");
        }
    }
}
