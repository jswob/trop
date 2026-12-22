//! The normal's distribution function Φ and density φ as enclosures, at a rational or at a
//! lognormal's (ln x − m) / s.
//! Spec: L §5.16 (`normal(m, s)`, `lognormal(m, s)`), §7.3 (decided by interval arithmetic;
//! Φ(0) = ½ is exact, and taken before a value comes here).
//! Twin: engine/tools/refcore/reals.py (`Phi_q`, `phi_q`), dists.py (`cdf`, `pdf`).
//! Invariants: the enclosure given holds the true value at every scale.

use super::big::{Big, BigRat, Side};
use super::enclose::{Enclosure, length, total, whole_bits, words_for};
use super::gamma::{one_less, whole_part_bits};
use super::rational::NumError;
use super::score;
use super::series::{
    self, Argument, LEAST_WORK, bits_before_point, elementary_work, falling, falling_work, rising,
    rising_work, work_of,
};

/// The bits a score is first looked at with. L §7.3 (which only sets the time).
const ROUGH_BITS: u32 = 64;

/// The score z a normal's functions are taken at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Score {
    /// A rational z.
    Rational(BigRat),
    /// (ln x − m) / s for x above 0 and not 1, s above 0.
    OfLog {
        /// The point.
        x: BigRat,
        /// The mean of the log.
        m: BigRat,
        /// Its deviation.
        s: BigRat,
    },
}

/// A function of the normal's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Normal {
    /// Φ(z).
    Below(Score),
    /// φ(z).
    Density(Score),
    /// e^y / √(2π): φ(0) at y = 0, and a lognormal's greatest density over its point.
    Bell(BigRat),
    /// e^(−½) / (√(2π) × |ln x − m|), a lognormal's greatest density over its deviation,
    /// times x, for an x above 0 and not 1.
    Spread {
        /// The point.
        x: BigRat,
        /// The mean of the log.
        m: BigRat,
        /// A number above 0 that |ln x − m| isn't below.
        least: BigRat,
    },
    /// A normal forecast's `crps` in units of its s, at a z of 0 or more (`score.rs`).
    Crps(BigRat),
    /// The least of it over s, per unit of the outcome's distance (`score.rs`).
    LeastCrps,
}

impl Normal {
    /// Its value, about 2^−`bits` wide. L §5.16, §7.3.
    pub(super) fn enclosure(&self, bits: u32) -> Result<Enclosure, NumError> {
        match self {
            Normal::Below(z) => below(z, bits),
            Normal::Density(z) => density(z, bits),
            Normal::Bell(y) => bell_at(y, bits),
            Normal::Spread { x, m, least } => peak_over_spread((x, m), least, bits),
            Normal::Crps(z) => score::at_distance(z, bits),
            Normal::LeastCrps => score::least_over_spread(bits),
        }
    }

    /// The work of [`Normal::enclosure`]. L §7.3 (which only sets what isn't built).
    pub(super) fn work(&self, bits: u32) -> Result<u64, NumError> {
        match self {
            Normal::Below(z) => below_work(z, bits),
            Normal::Density(_) | Normal::Bell(_) => elementary_work(bits),
            Normal::Spread { least, .. } => {
                let own = whole_bits(&least.recip()?)?;
                elementary_work(total(&[bits, own, own])?)
            }
            Normal::Crps(z) => score::at_distance_work(z, bits),
            Normal::LeastCrps => score::least_over_spread_work(bits),
        }
    }
}

/// The work of [`below`]: its two series, its density and its score; none far out. L §7.3
/// (which only sets what isn't built).
fn below_work(z: &Score, bits: u32) -> Result<u64, NumError> {
    let size = z.enclosure(ROUGH_BITS)?.size()?;
    let (floor, ceil) = size.whole_numbers()?;
    let left = bits.checked_sub(depth(&floor, bits)?);
    let left = left.ok_or(NumError::Invariant)?;
    if left == 0 {
        return Ok(LEAST_WORK);
    }
    let half = BigRat::from_reduced_i128(1, 2);
    let w = z.half_square(&size)?;
    let z_bits = length(series::whole(&ceil)?)?;
    let powers = elementary_work(total(&[bits, z_bits, ROUGH_BITS])?)?;
    let mut first = 0;
    if !floor.is_zero() {
        let (falls, sure) = falling_work(&half, &w, total(&[left, 3])?)?;
        if sure {
            return work_of(&[powers, falls]);
        }
        first = falls;
    }
    work_of(&[powers, first, rising_work(&half, &w, total(&[bits, 4])?)?])
}

impl Score {
    /// z, about 2^−`bits` wide. L §5.16, §7.3.
    fn enclosure(&self, bits: u32) -> Result<Enclosure, NumError> {
        match self {
            Score::Rational(z) => Enclosure::rational(z, words_for(bits)?),
            Score::OfLog { x, m, s } => {
                let per = s.recip()?;
                let log = series::ln(x, total(&[bits, whole_bits(&per)?])?)?;
                log.sub(&Enclosure::rational(m, log.words())?)?.times(&per)
            }
        }
    }

    /// z²/2 for the z in `size`, its size. L §7.3.
    fn half_square(&self, size: &Enclosure) -> Result<Argument, NumError> {
        let half = BigRat::from_reduced_i128(1, 2);
        match self {
            Score::Rational(z) => Ok(Argument::Rational(z.mul(z)?.mul(&half)?)),
            Score::OfLog { .. } => {
                let square = size.product(size, size.words())?;
                Ok(Argument::Enclosed(square.times(&half)?))
            }
        }
    }
}

/// Φ(z), the chance that a standard normal is at most z, about 2^−`bits` wide.
///
/// - **The identity:** for z ≥ 0, Φ(z) = ½ + φ(z)·Σ_(n≥0) z^(2n+1) / (1·3·…·(2n + 1)), and the
///   sum is z·K(½, z²/2), `series.rs`'s series with its tail's bound. Below 0,
///   Φ(z) = 1 − Φ(−z).
/// - **Far out,** no series: for z ≥ 1, 0 < 1 − Φ(z) < φ(z)/z < e^(−z²/2) ≤ 2^−t ([`depth`]),
///   since ∫ φ(t) dt from z on is under ∫ (t/z)·φ(t) dt = φ(z)/z.
/// - **On the way there,** for z ≥ 1, 1 − Φ(z) = φ(z)/z·A(½, z²/2), `series.rs`'s other series,
///   by s = t²/2 in ∫ φ(t) dt, where that series serves. A value of 2^−t shows only the digits
///   after its first t bits, so A works to `bits` − t.
/// - **Where z may be on either side of 0,** Φ(z) lies between ½ + z/2 at the two ends, since
///   0 < φ < ½.
/// - **The guard:** K's bits before the point are the density's, whose size they undo.
///
/// L §5.16, §7.3.
fn below(z: &Score, bits: u32) -> Result<Enclosure, NumError> {
    let rough = z.enclosure(ROUGH_BITS)?;
    let negative = rough.lo().is_negative();
    let (floor, ceil) = rough.size()?.whole_numbers()?;
    let depth = depth(&floor, bits)?;
    let left = bits.checked_sub(depth).ok_or(NumError::Invariant)?;
    if left == 0 {
        let part = Enclosure::under_bits(bits)?;
        return if negative { Ok(part) } else { one_less(&part) };
    }
    let z_bits = length(series::whole(&ceil)?)?;
    let near = z.enclosure(total(&[bits, z_bits, 3])?)?;
    let half = BigRat::from_reduced_i128(1, 2);
    if near.straddles() {
        let middle = Enclosure::rational(&half, near.words())?;
        return near.times(&half)?.add(&middle);
    }
    let size = near.size()?;
    let w = z.half_square(&size)?;
    let words = words_for(total(&[bits, 3])?)?;
    if !floor.is_zero()
        && let Some(sum) = falling(&half, &w, total(&[left, 3])?)?
    {
        let density = bell(&w, total(&[bits, 4])?)?;
        let part = density
            .divided_by(&size, density.words())?
            .product(&sum, words)?;
        return if negative { Ok(part) } else { one_less(&part) };
    }
    let sum = rising(&half, &w, total(&[bits, 4])?)?;
    let before = total(&[whole_part_bits(&sum)?, z_bits, 4])?;
    let density = bell(&w, total(&[bits, before])?)?;
    let part = density
        .product(&size, density.words())?
        .product(&sum, words)?;
    let middle = Enclosure::rational(&half, words)?;
    if near.lo().is_negative() {
        middle.sub(&part)
    } else {
        middle.add(&part)
    }
}

/// A t of at most `bits` with e^(−z²/2) ≤ 2^−t for a z of at least `floor` in size: 18/25 of
/// `floor`² or just under, since log₂ e > 36/25. L §7.3.
fn depth(floor: &Big, bits: u32) -> Result<u32, NumError> {
    series::bits_under(&floor.mul(floor)?, (18, 25), bits)
}

/// φ(z) = e^(−z²/2) / √(2π), about 2^−`bits` wide. L §5.16, §7.3.
fn density(z: &Score, bits: u32) -> Result<Enclosure, NumError> {
    let rough = z.enclosure(ROUGH_BITS)?.size()?;
    let (floor, ceil) = rough.whole_numbers()?;
    if depth(&floor, bits)? == bits {
        return Enclosure::under_bits(bits);
    }
    let z_bits = length(series::whole(&ceil)?)?;
    let size = z.enclosure(total(&[bits, z_bits, 3])?)?.size()?;
    bell(&z.half_square(&size)?, bits)
}

/// e^(−w) / √(2π) for w ≥ 0. L §7.3.
fn bell(w: &Argument, bits: u32) -> Result<Enclosure, NumError> {
    let finer = total(&[bits, 2])?;
    let w = match w {
        Argument::Rational(q) => Enclosure::rational(q, words_for(total(&[finer, 1])?)?)?,
        Argument::Enclosed(e) => e.clone(),
    };
    over_root(&series::power_of(&w.neg()?, finer)?, bits)
}

/// e^y / √(2π) for a rational y: the peak of a lognormal's density over its point, where y is
/// s²/2 − m. L §5.16, §7.3.
fn bell_at(y: &BigRat, bits: u32) -> Result<Enclosure, NumError> {
    let own = bits_before_point(&y.numer().div_to(y.denom(), Side::Above)?)?;
    let finer = total(&[bits, 2])?;
    let y = Enclosure::rational(y, words_for(total(&[finer, own, 1])?)?)?;
    over_root(&series::power_of(&y, finer)?, bits)
}

/// e^(−½) / (√(2π) × |ln x − m|), the greatest density a lognormal has at x over all its s,
/// times x: at s = |ln x − m|, which is at least `least`, above 0. L §5.16, §7.3.
fn peak_over_spread(
    (x, m): (&BigRat, &BigRat),
    least: &BigRat,
    bits: u32,
) -> Result<Enclosure, NumError> {
    let own = whole_bits(&least.recip()?)?;
    let away = Score::OfLog {
        x: x.clone(),
        m: m.clone(),
        s: BigRat::from_reduced_i128(1, 1),
    };
    let spread = away.enclosure(total(&[bits, own, own, 4])?)?.size()?;
    let top = bell_at(&BigRat::from_reduced_i128(-1, 2), total(&[bits, own, 2])?)?;
    top.divided_by(&spread, words_for(total(&[bits, 2])?)?)
}

/// `power` / √(2π), about 2^−`bits` wider than `power`: the quotient of two enclosures, the
/// root of 2π taken at both its ends. L §7.3.
fn over_root(power: &Enclosure, bits: u32) -> Result<Enclosure, NumError> {
    let before = whole_part_bits(power)?;
    let pi = series::pi(total(&[bits, before, 3])?)?;
    let root = pi.add(&pi)?.square_root()?;
    power.divided_by(&root, words_for(total(&[bits, 1])?)?)
}

#[cfg(test)]
mod tests {
    use super::{Normal, Score, depth};
    use crate::num::big::{Big, BigRat};

    /// 10^15, the places a value is read to.
    const PLACES: i128 = 1_000_000_000_000_000;

    fn rat(n: i128, d: i128) -> BigRat {
        BigRat::new(&Big::from_i128(n), &Big::from_i128(d)).expect("a fraction")
    }

    /// The whole numbers of 10^−15 around the value, from its enclosure of `bits` bits.
    fn at(v: &Normal, bits: u32) -> (i128, i128) {
        let e = v.enclosure(bits).expect("an enclosure");
        let scaled = e.times(&rat(PLACES, 1)).expect("scaled");
        let (lo, hi) = scaled.whole_numbers().expect("two ends");
        (lo.to_i128().expect("small"), hi.to_i128().expect("small"))
    }

    #[test]
    fn a_score_near_0_keeps_both_sides() {
        // L §7.3: ln x − m within 2^−64 of 0, m being ln 2 cut at 19 digits: Φ is ½ to 15
        // digits, and at 4 bits, where the score may be on either side of 0, it holds ½
        let score = Score::OfLog {
            x: rat(2, 1),
            m: rat(6_931_471_805_599_453_094, 10_000_000_000_000_000_000),
            s: rat(1, 1),
        };
        let half = 500_000_000_000_000;
        let fine = at(&Normal::Below(score.clone()), 200);
        assert_eq!(fine, (half, half + 1), "fine");
        let (lo, hi) = at(&Normal::Below(score.clone()), 4);
        assert!(lo <= half && half <= hi, "coarse: {lo} to {hi}");
        let peak = at(&Normal::Density(score), 200);
        assert_eq!(peak, (398_942_280_401_432, 398_942_280_401_433), "φ(0)");
    }

    #[test]
    fn a_long_score_is_taken_in_blocks() {
        // 1.96 + 10^−36, whose square has more bits than one factor takes; the digits of Φ and
        // φ at 1.96 by T's second method
        let score = Score::Rational(rat(
            1_960_000_000_000_000_000_000_000_000_000_000_001,
            1_000_000_000_000_000_000_000_000_000_000_000_000,
        ));
        let below = Normal::Below(score.clone());
        let digits = (975_002_104_851_779, 975_002_104_851_780);
        assert_eq!(at(&below, 100), digits, "Φ");
        assert_eq!(at(&below, 400), digits, "Φ, finer");
        let density = at(&Normal::Density(score), 100);
        assert_eq!(density, (58_440_944_333_451, 58_440_944_333_452), "φ");
    }

    #[test]
    fn far_out_there_is_no_series() {
        // e^(−z²/2) ≤ 2^−t at t = 18·z²/25: 72 at z = 10, and no more than the bits asked for
        let at_most = |z: u128, bits| depth(&Big::from_u128(z), bits).expect("a depth");
        assert_eq!(at_most(10, 73), 72, "10 at 73 bits");
        assert_eq!(at_most(300, 70), 70, "300 at 70 bits");
        assert_eq!(at_most(0, 70), 0, "none at 0");
        let below = |z| Normal::Below(Score::Rational(rat(z, 1)));
        assert_eq!(at(&below(-40), 64), (0, 1), "none below −40");
        assert_eq!(at(&below(40), 64), (PLACES - 1, PLACES), "all below 40");
    }

    #[test]
    fn the_greatest_densities() {
        // e^(½) / √(2π), and e^(−½) / (√(2π)·ln 2), by Python's decimal
        let top = at(&Normal::Bell(rat(1, 2)), 100);
        let bell = (657_744_623_479_456, 657_744_623_479_457);
        assert_eq!(top, bell, "a lognormal's top over its point");
        let spread = Normal::Spread {
            x: rat(2, 1),
            m: rat(0, 1),
            least: rat(1, 2),
        };
        let narrow = (349_089_964_304_077, 349_089_964_304_078);
        assert_eq!(at(&spread, 100), narrow, "over its deviation");
    }
}
