//! The gamma's distribution function P(a, x) and the mass x^a·e^(−x)/Γ(a + 1) as enclosures:
//! the gamma's `cdf` and `pdf`, the Poisson's `cdf` and `pmf`.
//! Spec: L §5.16 (`gamma(shape, scale)`, `poisson(mean)`), §7.3 (decided by interval
//! arithmetic).
//! Twin: engine/tools/refcore/reals.py (`lngamma_q`, `lower_P_q`), dists.py (`cdf`, `pdf`,
//! `pmf`).
//! Invariants: the enclosure given holds the true value at every scale; `a` is 0 or more and
//! `x` above 0, both checked, else `ENGINE-INVARIANT`.
//!
//! Γ is never approximated by a formula of its own. With K the series of `series.rs`,
//! Σ x^n / ((a + 1)…(a + n)), and γ(a, x), Γ(a, x) the two parts of the integral
//! Γ(a) = ∫ t^(a−1)·e^(−t) dt, below x and above it:
//!
//! - γ(a, x) = x^a·e^(−x)·K(a, x) / a, by parts again and again: so P(a, x), which is
//!   γ(a, x) / Γ(a), is the mass times K(a, x);
//! - at a whole X far above a, Γ(a + 1) = a·γ(a, X) + a·Γ(a, X), and the second part is small;
//! - Γ(a, x) = x^(a−1)·e^(−x)·A(a, x), `series.rs`'s other series, for an x far above a: so
//!   1 − P(a, x) is the mass times (a/x)·A(a, x).
//!
//! A value of 2^−t shows only the digits after its first t bits: each function finds t first
//! ([`depth`]), and its series work to `bits` − t.

use super::big::{Big, BigRat, Side};
use super::enclose::{Enclosure, length, total, words_for};
use super::rational::NumError;
use super::series::{
    self, Argument, LEAST_WORK, bits_before_point, elementary_work, falling, falling_work, rising,
    rising_work, work_of,
};
use core::cmp::Ordering;

/// Guard bits of a quotient and a product of two enclosures. L §7.3 (which only sets the width).
const GUARD_BITS: u32 = 8;
/// The bits before the point a sum is counted with before it is known. L §7.3 (which only sets
/// what isn't built).
const SUM_BITS: u32 = 64;

/// A function of the gamma's, for a shape a and an x above 0.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Gamma {
    /// P(a, x), a above 0.
    Lower {
        /// The shape.
        a: BigRat,
        /// The point, in scales.
        x: BigRat,
    },
    /// x^a·e^(−x) / Γ(a + 1), a of 0 or more.
    Mass {
        /// The shape, or a count.
        a: BigRat,
        /// The point, in scales, or a mean.
        x: BigRat,
    },
}

impl Gamma {
    /// Its value, about 2^−`bits` wide. L §5.16, §7.3.
    pub(super) fn enclosure(&self, bits: u32) -> Result<Enclosure, NumError> {
        match self {
            Gamma::Lower { a, x } => lower(a, x, bits),
            Gamma::Mass { a, x } => mass(a, x, bits),
        }
    }

    /// The work of [`Gamma::enclosure`]. L §7.3 (which only sets what isn't built).
    pub(super) fn work(&self, bits: u32) -> Result<u64, NumError> {
        match self {
            Gamma::Lower { a, x } => lower_work(a, x, bits),
            Gamma::Mass { a, x } => mass_work(a, x, bits),
        }
    }
}

/// The work of [`lower`]: its two series and its mass, whose bits past `bits` are a sum's
/// before the point; none far out. L §7.3 (which only sets what isn't built).
fn lower_work(a: &BigRat, x: &BigRat, bits: u32) -> Result<u64, NumError> {
    let left = bits.checked_sub(depth(a, x, bits)?);
    let left = left.ok_or(NumError::Invariant)?;
    if left == 0 {
        return Ok(LEAST_WORK);
    }
    let point = Argument::Rational(x.clone());
    let mass = mass_work(a, x, total(&[bits, SUM_BITS])?)?;
    if x.compare(a)? == Ordering::Less {
        return work_of(&[mass, rising_work(a, &point, total(&[left, 3])?)?]);
    }
    let (first, sure) = falling_work(a, &point, total(&[left, 3])?)?;
    if sure {
        return work_of(&[mass, first]);
    }
    work_of(&[mass, first, rising_work(a, &point, total(&[bits, 3])?)?])
}

/// The work of [`mass`]: Γ's series, whose terms take a quarter longer than most, and the
/// powers. L §7.3 (which only sets what isn't built).
fn mass_work(a: &BigRat, x: &BigRat, bits: u32) -> Result<u64, NumError> {
    let left = bits.checked_sub(depth(a, x, bits)?);
    let left = left.ok_or(NumError::Invariant)?;
    if left == 0 {
        return Ok(LEAST_WORK);
    }
    let shape_bits = length(series::whole(&a.numer().div_to(a.denom(), Side::Above)?)?)?;
    let precise = total(&[left, shape_bits, GUARD_BITS])?;
    let far = Argument::Rational(BigRat::integer(far_above(a, precise)?));
    let powers = elementary_work(total(&[bits, shape_bits, GUARD_BITS])?)?;
    let series = rising_work(a, &far, precise)?;
    let more = series.checked_div(4).ok_or(NumError::Invariant)?;
    work_of(&[series, more, powers])
}

/// P(a, x), the chance that a gamma of shape a > 0 and scale 1 is at most x > 0, about
/// 2^−`bits` wide.
///
/// - **Far out,** no series: 1 − P(a, x) for x ≥ a, and P(a, x) for x < a, are above 0 and at
///   most c = (x/a)^a·e^(a−x) ≤ 2^−t ([`depth`]). The reason is Chernoff's: for a gamma G and
///   an s of x − a's sign, s < 1, the chance that G passes x on that side is at most
///   E(e^(sG)) / e^(sx) = (1 − s)^(−a)·e^(−sx), and s = 1 − a/x makes that c.
/// - **Below a** it is the mass times K(a, x), an identity (above). K's bits before the point
///   are the mass's guard bits.
/// - **From a on** it is 1 − the mass times (a/x)·A(a, x), where that series serves; else as
///   below a.
///
/// L §5.16, §7.3.
fn lower(a: &BigRat, x: &BigRat, bits: u32) -> Result<Enclosure, NumError> {
    let above = x.compare(a)? != Ordering::Less;
    let depth = depth(a, x, bits)?;
    let left = bits.checked_sub(depth).ok_or(NumError::Invariant)?;
    if left == 0 {
        let part = Enclosure::under_bits(bits)?;
        return if above { one_less(&part) } else { Ok(part) };
    }
    let words = words_for(total(&[bits, 2])?)?;
    let point = Argument::Rational(x.clone());
    if above && let Some(sum) = falling(a, &point, total(&[left, 3])?)? {
        let before = whole_part_bits(&sum)?;
        let mass = mass(a, x, total(&[bits, before, 3])?)?;
        let part = mass.times(&a.mul(&x.recip()?)?)?.product(&sum, words)?;
        return one_less(&part);
    }
    let asked = if above { bits } else { left };
    let sum = rising(a, &point, total(&[asked, 3])?)?;
    let before = whole_part_bits(&sum)?;
    let mass = mass(a, x, total(&[bits, before, 3])?)?;
    mass.product(&sum, words)
}

/// 1 − `part`, at its scale. L §7.3.
pub(super) fn one_less(part: &Enclosure) -> Result<Enclosure, NumError> {
    let one = Enclosure::quotient(&Big::from_u128(1), &Big::from_u128(1), part.words())?;
    one.sub(part)
}

/// The bits an enclosure's high end takes before the point. L §7.3.
pub(super) fn whole_part_bits(e: &Enclosure) -> Result<u32, NumError> {
    let (_, above) = e.whole_numbers()?;
    u32::try_from(above.bits()).map_err(|_| NumError::Invariant)
}

/// x^a·e^(−x) / Γ(a + 1) for a ≥ 0 and x > 0, about 2^−`bits` wide: the Poisson chance of a
/// at a mean of x, and x/a times the gamma's density of shape a at x.
///
/// - **Its size:** it is above 0 and at most c ≤ 2^−t of [`lower`], since Γ(a + 1) is at least
///   ∫ t^a·e^(−t) dt from a on, which is at least a^a·∫ e^(−t) dt = a^a·e^(−a). Where that is
///   under 2^−`bits`, no series.
/// - **Else** it is e^y / (K(a, X) + r) for a whole X > a, exact, with y = a·ln(x/X) + X − x
///   and r = a·Γ(a, X) / (X^a·e^(−X)): Γ(a + 1) = X^a·e^(−X)·(K(a, X) + r).
/// - **The part r left out of K:** 0 ≤ r < a / (X − a), so that much is added at the high end
///   alone. For a ≥ 1, Γ(a, X) = X^(a−1)·e^(−X)·∫ (1 + s/X)^(a−1)·e^(−s) ds, and 1 + s/X ≤
///   e^(s/X) makes the integral at most 1 / (1 − (a − 1)/X), so r ≤ a / (X − a + 1). For
///   a < 1 the bracket is at most 1, so r ≤ a / X. Both are at most a / (X − a).
/// - **X** only decides the width: at [`far_above`] a for the p = `bits` − t bits that show,
///   K(a, X) + r ≥ 2^p, so r doesn't show in the quotient, nor does what e^y is off by, t bits
///   and a few after the point.
///
/// L §5.16, §7.3.
fn mass(a: &BigRat, x: &BigRat, bits: u32) -> Result<Enclosure, NumError> {
    if a.numer().is_negative() || x.numer().is_negative() || x.numer().is_zero() {
        return Err(NumError::Invariant);
    }
    let words = words_for(bits)?;
    let depth = depth(a, x, bits)?;
    let left = bits.checked_sub(depth).ok_or(NumError::Invariant)?;
    if left == 0 {
        return Enclosure::under_bits(bits);
    }
    let shape_bits = length(series::whole(&a.numer().div_to(a.denom(), Side::Above)?)?)?;
    let precise = total(&[left, shape_bits, GUARD_BITS])?;
    let far = BigRat::integer(far_above(a, precise)?);
    let sum = rising(a, &Argument::Rational(far.clone()), precise)?;
    let left_out = a.mul(&far.add(&a.neg()?)?.recip()?)?;
    let left_out = Enclosure::rational(&left_out, sum.words())?;
    let gamma = sum.with_tail_above(left_out.hi())?;
    let (_, ceil) = exponent((a, x), &far, GUARD_BITS)?.whole_numbers()?;
    let own = bits_before_point(&ceil)?;
    let finer = total(&[own, depth, shape_bits, GUARD_BITS, 1])?;
    let y = exponent((a, x), &far, finer)?;
    let power = series::power_of(&y, total(&[depth, GUARD_BITS])?)?;
    power.divided_by(&gamma, words)
}

/// y = a·ln(x/X) + X − x of [`mass`], X being `far`: the logarithm's enclosure 2^−`bits` wide,
/// so y's a × 2^−`bits`. L §7.3.
fn exponent((a, x): (&BigRat, &BigRat), far: &BigRat, bits: u32) -> Result<Enclosure, NumError> {
    let log = series::ln(&x.mul(&far.recip()?)?, bits)?.times(a)?;
    let rest = far.add(&x.neg()?)?;
    log.add(&Enclosure::rational(&rest, log.words())?)
}

/// A t of at most `bits` with c ≤ 2^−t for the c of [`lower`]: from the whole number at or
/// below −ln c = x − a − a·ln(x/a) ≥ 0, x itself at a = 0, and log₂ e > 36/25. L §7.3.
fn depth(a: &BigRat, x: &BigRat, bits: u32) -> Result<u32, NumError> {
    let floor = if a.numer().is_zero() {
        x.numer().div_floor(x.denom())?
    } else {
        let above = a.numer().div_to(a.denom(), Side::Above)?;
        // a shape past 64 bits has no series, but its far tail needs none
        let own = u32::try_from(above.bits()).map_err(|_| series::TOO_LONG)?;
        let fine = total(&[own, GUARD_BITS])?;
        let log = series::ln(&x.mul(&a.recip()?)?, fine)?.times(a)?;
        let rest = Enclosure::rational(&x.add(&a.neg()?)?, log.words())?;
        rest.sub(&log)?.whole_numbers()?.0
    };
    series::bits_under(&floor, (36, 25), bits)
}

/// A whole X from which on −ln c of [`lower`] is at least l = [`nats`]: X ≥ a + l + √(2·a·l).
/// At x = a·(1 + h) it is a·(h − ln(1 + h)), which grows with h. With s = √(2l/a), X stands at
/// an h of s + s²/2 or more, and there ln(1 + s + s²/2) ≤ s, since e^s ≥ 1 + s + s²/2: so it is
/// at least a·s²/2 = l. At a = 0 it is X ≥ l. L §7.3.
fn far_above(a: &BigRat, bits: u32) -> Result<Big, NumError> {
    let (whole, l) = (a.numer().div_to(a.denom(), Side::Above)?, nats(bits)?);
    let root = whole.mul(&l)?.mul(&Big::from_u128(2))?.iroot(2)?;
    whole.add(&l)?.add(&root)?.add(&Big::from_u128(1))
}

/// `bits` × 7/10 rounded up, more than ln 2^`bits`: ln 2 < 7/10. L §7.3.
fn nats(bits: u32) -> Result<Big, NumError> {
    Big::from_u128(bits.into())
        .mul(&Big::from_u128(7))?
        .div_to(&Big::from_u128(10), Side::Above)
}

#[cfg(test)]
mod tests {
    use super::{Gamma, far_above};
    use crate::num::NumError;
    use crate::num::big::{Big, BigRat, Side};

    fn rat(n: i128) -> BigRat {
        BigRat::integer(Big::from_i128(n))
    }

    /// The enclosure's ends of 60 bits, in units of 2^−60, each taken outward.
    fn ends(v: &Gamma) -> (i128, i128) {
        let e = v.enclosure(60).expect("an enclosure");
        let one = e.one().expect("a scale");
        let units = |end: &Big, side| {
            let raised = end.mul(&Big::pow(2, 60).expect("2^60")).expect("raised");
            let units = raised.div_to(&one, side).expect("units");
            units.to_i128().expect("a small end")
        };
        (units(e.lo(), Side::Below), units(e.hi(), Side::Above))
    }

    #[test]
    fn far_out_there_is_no_series() {
        // L §7.3: past the reach a tail is under a unit, on its own side; from a + l + √(2al)
        // + 1 on, with l = 42 nats for 60 bits: 3 + 42 + 15 + 1
        let far = far_above(&rat(3), 60).expect("a whole number");
        assert_eq!(far, Big::from_u128(61), "from 61 on");
        let one = 1 << 60;
        let rows = [
            (3, 61, (one - 1, one)),
            (3, 200, (one - 1, one)),
            (500, 1, (0, 1)),
        ];
        for (a, x, expected) in rows {
            let (a, x) = (rat(a), rat(x));
            let v = Gamma::Lower { a, x };
            assert_eq!(ends(&v), expected, "{v:?}");
        }
        for (a, x) in [(3, 61), (500, 1), (0, 200)] {
            let (a, x) = (rat(a), rat(x));
            let v = Gamma::Mass { a, x };
            assert_eq!(ends(&v), (0, 1), "{v:?}");
        }
    }

    #[test]
    fn a_shape_or_a_point_out_of_range_is_an_invariant() {
        for (a, x) in [(-1, 1), (1, 0), (1, -1)] {
            let (a, x) = (rat(a), rat(x));
            let v = Gamma::Mass { a, x };
            assert_eq!(v.enclosure(64), Err(NumError::Invariant), "{v:?}");
        }
    }
}
