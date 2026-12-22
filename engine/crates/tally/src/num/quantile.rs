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
/// The bits a step of a walk costs beside its number's own. L §7.3.
const STEP_BITS: u64 = 1_024;
/// The most bits a walk over a count's chances goes through, about 5 seconds. L §7.3.
const MOST_WORK: u64 = 1 << 34;
/// The refusal of a walk past [`MOST_WORK`]. L §5.16.
const TOO_MANY: NumError = NumError::NotBuilt("a quantile over so many counts");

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

/// The bits a walk over a count's chances has gone through so far. L §7.3.
struct Work(u64);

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
    /// - **A count,** exact: the least whole number at which the sum reaches q ([`Counts`]).
    ///
    /// # Errors
    ///
    /// `NumError::NotBuilt` for a sum of too many counts.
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
            (Family::Poisson | Family::Binomial | Family::Negbin, _) => {
                let least = Counts::of(self, params)?.reaching(q)?;
                Ok(Real::known(BigRat::integer(whole(least))))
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

    /// The least count that holds a chance of `q` at or under it, `q` above 0 and at most 1.
    /// L §5.16 (type 1).
    ///
    /// # Errors
    ///
    /// `NumError::NotBuilt` past [`MOST_WORK`].
    fn reaching(&self, q: &BigRat) -> Result<u64, NumError> {
        if let Count::Binomial(n) = self.of {
            if q == &rat(1) {
                return Ok(if self.more.is_zero() { 0 } else { n });
            }
            // as many are likely from either end: half of them, or the one below the middle two
            if self.more == self.less && q == &BigRat::from_reduced_i128(1, 2) {
                return n.checked_div(2).ok_or(NumError::Invariant);
            }
        }
        let mode = self.mode()?;
        let mut bits = total(&[FIRST_BITS, depth(q)?])?;
        let mut work = Work(0);
        loop {
            let words = words_for(total(&[bits, GUARD_BITS])?)?;
            let peak = Chance {
                at: mode,
                size: Big::from_u128(1).raise(words)?,
                off: 0,
            };
            if let Some(least) = self.found(&peak, q, &mut work)? {
                return Ok(least);
            }
            bits = bits.checked_mul(2).ok_or(NumError::Invariant)?;
        }
    }

    /// [`Counts::reaching`] with the chances in units of the likeliest count's, `peak`; none
    /// where those units are too coarse to tell. L §5.16, §7.3.
    ///
    /// The sum up to a count reaches q of the whole sum exactly when, less the sum below the
    /// mode, it reaches what q of the whole is over that. So the search starts at the mode, and
    /// goes down while the sum still does without the count left, or up until it does.
    fn found(&self, peak: &Chance, q: &BigRat, work: &mut Work) -> Result<Option<u64>, NumError> {
        let below = self.side(peak, Way::Down, work)?;
        let above = self.side(peak, Way::Up, work)?;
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
                return Ok(None);
            };
            if reached {
                return self.down(&last, &need, work);
            }
        }
        sum.gain(&last)?;
        while let Some(ratio) = self.ratio(last.at, Way::Up)? {
            match self.meets(&need, &sum, last.at)? {
                None => return Ok(None),
                Some(true) => break,
                Some(false) => last = last.next(&ratio, work)?,
            }
            sum.gain(&last)?;
        }
        Ok(Some(last.at))
    }

    /// [`Counts::found`] below the mode `peak`, where the sum up to the count under it is
    /// known to reach `need`: the last count that sum can't do without. L §5.16.
    fn down(&self, peak: &Chance, need: &Need, work: &mut Work) -> Result<Option<u64>, NumError> {
        let mut last = peak.clone();
        let mut sum = Sum::zero();
        while let Some(ratio) = self.ratio(last.at, Way::Down)? {
            last = last.next(&ratio, work)?;
            sum.lose(&last)?;
            let Some(under) = last.at.checked_sub(1) else {
                break;
            };
            match self.meets(need, &sum, under)? {
                None => return Ok(None),
                Some(true) => (),
                Some(false) => break,
            }
        }
        Ok(Some(last.at))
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
    fn side(&self, peak: &Chance, way: Way, work: &mut Work) -> Result<Sum, NumError> {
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
            last = last.next(&ratio, work)?;
            sum.gain(&last)?;
        }
        Ok(sum)
    }

    /// The likeliest count, the lower of two: the least k whose next is less likely. L §5.16.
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
        let mode = mode.to_u64().ok_or(TOO_MANY)?;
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
        weight.map(whole).ok_or(TOO_MANY)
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
        let at = k.checked_add(1).ok_or(TOO_MANY)?;
        let over = self.weight(k)?.mul(&self.more)?;
        let under = whole(at).mul(&self.less)?;
        Ok(Some(Ratio { at, over, under }))
    }
}

impl Chance {
    /// The chance `ratio` gives after this one, a ratio of at most 1: what it is short by falls
    /// with it, and the cut to a whole number adds at most 1. L §5.16, §7.3.
    fn next(&self, ratio: &Ratio, work: &mut Work) -> Result<Chance, NumError> {
        work.add(&self.size)?;
        Ok(Chance {
            at: ratio.at,
            size: self.size.mul(&ratio.over)?.div_floor(&ratio.under)?,
            off: self.off.checked_add(1).ok_or(TOO_MANY)?,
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

impl Work {
    /// One more step on a number as long as `of`, not built past [`MOST_WORK`]. L §7.3.
    fn add(&mut self, of: &Big) -> Result<(), NumError> {
        let step = of.bits().checked_add(STEP_BITS).ok_or(TOO_MANY)?;
        self.0 = self.0.checked_add(step).ok_or(TOO_MANY)?;
        if self.0 > MOST_WORK {
            return Err(TOO_MANY);
        }
        Ok(())
    }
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
    use super::{Chance, Counts, MOST_WORK, NoQuantile, STEP_BITS, TOO_MANY, Way, Work};
    use crate::num::big::{Big, BigRat};
    use crate::num::discrete::{binomial_up_to, negbin_up_to};
    use crate::num::hull::Family::{
        self, Binomial, Exponential, Gamma, Lognormal, Negbin, Normal, Poisson, Uniform,
    };
    use crate::num::real::CAP_BITS;
    use crate::num::{Num, NumError};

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

    /// The quantile to a step of 10^−`places`, as it prints.
    fn to(family: Family, params: &[BigRat], q: &BigRat, places: u32) -> String {
        let step = Num::from_big(tiny(places)).expect("a step");
        let real = family.quantile(params, q).expect("a quantile");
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
            let real = family.quantile(params, q).expect("a quantile");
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
        let least = |q: &BigRat| Counts::of(family, params).expect("its counts").reaching(q);
        for (k, q) in (0_u64..).zip(sum) {
            let at = sum.iter().position(|other| other == q).expect("itself");
            assert_eq!(least(q), Ok(place(at)), "{family:?} {params:?}: {k}'s sum");
            let past = q.add(&tiny(60)).expect("a little over it");
            let next = sum.iter().position(|other| {
                other.compare(&past).expect("an order") != core::cmp::Ordering::Less
            });
            if let Some(next) = next {
                assert_eq!(least(&past), Ok(place(next)), "{family:?} past {k}'s");
            }
            assert!(k <= last, "a sum past the last count");
        }
    }

    #[test]
    fn a_level_that_is_one_of_the_sums_has_its_count() {
        // L §5.16: type 1, the smallest value with cdf ≥ q, the sums exact fractions
        for n in [0_u64, 1, 2, 5, 12] {
            for p in [rat(0, 1), rat(2, 7), rat(1, 2), rat(9, 10), rat(1, 1)] {
                let sums: Vec<BigRat> = (0..=n)
                    .map(|k| binomial_up_to(n, &p, k).expect("a sum"))
                    .filter(|sum| !sum.numer().is_zero())
                    .collect();
                if place(sums.len()) <= n {
                    // a chance of 1: every trial, whatever the level
                    let all = Counts::of(Binomial, &[rat(i128::from(n), 1), p]).expect("counts");
                    assert_eq!(all.reaching(&rat(1, 3)), Ok(n), "{n} sure ones");
                    continue;
                }
                ties(Binomial, &[rat(i128::from(n), 1), p], n, &sums);
            }
        }
        for (mean, size) in [(rat(3, 1), 1_u64), (rat(1, 3), 2), (rat(9, 2), 4)] {
            let sums: Vec<BigRat> = (0..=14)
                .map(|k| negbin_up_to(&mean, size, k).expect("a sum"))
                .collect();
            ties(Negbin, &[mean, rat(i128::from(size), 1)], 14, &sums);
        }
    }

    #[test]
    fn a_binomial_has_a_last_count_and_a_middle() {
        // every trial at a level of 1; as many successes as failures at ½: half the trials, or
        // the lower of the two in the middle, however many there are
        let least = |n: i128, p: BigRat, q: BigRat| {
            Counts::of(Binomial, &[rat(n, 1), p])
                .expect("counts")
                .reaching(&q)
        };
        let many = 1_000_000_000_000_000_001;
        assert_eq!(
            least(many, rat(1, 9), rat(1, 1)),
            Ok(1_000_000_000_000_000_001),
            "all"
        );
        assert_eq!(least(9, rat(0, 1), rat(1, 1)), Ok(0), "none can be");
        assert_eq!(
            least(many, rat(1, 2), rat(1, 2)),
            Ok(500_000_000_000_000_000),
            "odd"
        );
        assert_eq!(least(8, rat(1, 2), rat(1, 2)), Ok(4), "even");
        assert_eq!(least(9, rat(1, 2), rat(1, 2)), Ok(4), "odd and few");
        // 10^9 trials at 0.3: the mean less 0.5244 deviations of 14 491
        assert_eq!(
            least(1_000_000_000, rat(3, 10), rat(3, 10)),
            Ok(299_992_401),
            "many"
        );
    }

    #[test]
    fn a_walk_past_its_limit_isn_t_built() {
        let mut work = Work(MOST_WORK - STEP_BITS - 1);
        assert_eq!(work.add(&Big::from_u128(1)), Ok(()), "the last step");
        assert_eq!(work.add(&Big::zero()), Err(TOO_MANY), "one more");
        let counts = Counts::of(Poisson, &[rat(5, 2)]).expect("counts");
        let peak = Chance {
            at: counts.mode().expect("a mode"),
            size: Big::from_u128(1).raise(4).expect("2^128"),
            off: 0,
        };
        assert_eq!(peak.at, 2, "the mode");
        let mut none = Work(MOST_WORK);
        assert!(
            counts.side(&peak, Way::Up, &mut none).is_err(),
            "no step left"
        );
        let past = Counts::of(Poisson, &[rat(i128::MAX, 1)]).expect("counts");
        assert_eq!(
            past.reaching(&rat(1, 2)),
            Err(TOO_MANY),
            "a mean past 64 bits"
        );
        let long = Counts::of(Binomial, &[rat(i128::MAX, 1), rat(1, 2)]);
        assert!(matches!(long, Err(NumError::NotBuilt(_))), "so many trials");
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
