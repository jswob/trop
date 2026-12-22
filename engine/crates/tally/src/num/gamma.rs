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
//! - at a whole X far above a, Γ(a + 1) = a·γ(a, X) + a·Γ(a, X), and the second part is small.

use super::big::{Big, BigRat, Side};
use super::enclose::{Enclosure, length, total, words_for};
use super::rational::NumError;
use super::series::{self, Argument, bits_before_point, rising};
use core::cmp::Ordering;

/// Guard bits of a quotient and a product of two enclosures. L §7.3 (which only sets the width).
const GUARD_BITS: u32 = 8;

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
}

/// Where x stands, for a precision of so many bits.
enum Reach {
    /// So far below a that P(a, x) and the mass are under 2^−bits.
    FarBelow,
    /// Near enough that they are computed.
    Near,
    /// So far above a that 1 − P(a, x) and the mass are under 2^−bits.
    FarAbove,
}

/// P(a, x), the chance that a gamma of shape a > 0 and scale 1 is at most x > 0, about
/// 2^−`bits` wide.
///
/// - **Far out,** no series: 1 − P(a, x) for x > a, and P(a, x) for x < a, are above 0 and at
///   most c = (x/a)^a·e^(a−x) < 2^−`bits` ([`reach`]). The reason is Chernoff's: for a gamma G
///   and an s of x − a's sign, s < 1, the chance that G passes x on that side is at most
///   E(e^(sG)) / e^(sx) = (1 − s)^(−a)·e^(−sx), and s = 1 − a/x makes that c.
/// - **Else** the mass times K(a, x), an identity (above). Both are above 0, and K's bits
///   before the point are the mass's guard bits.
///
/// L §5.16, §7.3.
fn lower(a: &BigRat, x: &BigRat, bits: u32) -> Result<Enclosure, NumError> {
    let words = words_for(total(&[bits, 2])?)?;
    match reach(a, x, bits)? {
        Reach::FarBelow => Ok(Enclosure::under_a_unit(words_for(bits)?)),
        Reach::FarAbove => less_than_one(words_for(bits)?),
        Reach::Near => {
            let sum = rising(a, &Argument::Rational(x.clone()), total(&[bits, 3])?)?;
            let before = whole_part_bits(&sum)?;
            let mass = mass(a, x, total(&[bits, before, 3])?)?;
            mass.product(&sum, words)
        }
    }
}

/// A value below 1 by less than a unit. L §7.3.
pub(super) fn less_than_one(words: u32) -> Result<Enclosure, NumError> {
    let one = Enclosure::quotient(&Big::from_u128(1), &Big::from_u128(1), words)?;
    one.sub(&Enclosure::under_a_unit(words))
}

/// The bits an enclosure's high end takes before the point. L §7.3.
pub(super) fn whole_part_bits(e: &Enclosure) -> Result<u32, NumError> {
    let (_, above) = e.whole_numbers()?;
    u32::try_from(above.bits()).map_err(|_| NumError::Invariant)
}

/// x^a·e^(−x) / Γ(a + 1) for a ≥ 0 and x > 0, about 2^−`bits` wide: the Poisson chance of a
/// at a mean of x, and x/a times the gamma's density of shape a at x.
///
/// - **Far out,** no series: it is above 0 and at most c of [`lower`], since Γ(a + 1) is at
///   least ∫ t^a·e^(−t) dt from a on, which is at least a^a·∫ e^(−t) dt = a^a·e^(−a).
/// - **Else** it is e^y / (K(a, X) + r) for a whole X > a, exact, with y = a·ln(x/X) + X − x
///   and r = a·Γ(a, X) / (X^a·e^(−X)): Γ(a + 1) = X^a·e^(−X)·(K(a, X) + r).
/// - **The part r left out of K:** 0 ≤ r < a / (X − a), so that much is added at the high end
///   alone. For a ≥ 1, Γ(a, X) = X^(a−1)·e^(−X)·∫ (1 + s/X)^(a−1)·e^(−s) ds, and 1 + s/X ≤
///   e^(s/X) makes the integral at most 1 / (1 − (a − 1)/X), so r ≤ a / (X − a + 1). For
///   a < 1 the bracket is at most 1, so r ≤ a / X. Both are at most a / (X − a).
/// - **X** only decides the width: at [`far_above`] a, K(a, X) + r ≥ 2^`bits`, so r and the
///   last bits of e^y don't show in the quotient.
///
/// L §5.16, §7.3.
fn mass(a: &BigRat, x: &BigRat, bits: u32) -> Result<Enclosure, NumError> {
    if a.numer().is_negative() || x.numer().is_negative() || x.numer().is_zero() {
        return Err(NumError::Invariant);
    }
    let words = words_for(bits)?;
    if !matches!(reach(a, x, bits)?, Reach::Near) {
        return Ok(Enclosure::under_a_unit(words));
    }
    let shape_bits = length(series::whole(&a.numer().div_to(a.denom(), Side::Above)?)?)?;
    let precise = total(&[bits, shape_bits, GUARD_BITS])?;
    let far = BigRat::integer(far_above(a, precise)?);
    let sum = rising(a, &Argument::Rational(far.clone()), precise)?;
    let left_out = a.mul(&far.add(&a.neg()?)?.recip()?)?;
    let left_out = Enclosure::rational(&left_out, sum.words())?;
    let gamma = sum.with_tail_above(left_out.hi())?;
    let (_, ceil) = exponent((a, x), &far, GUARD_BITS)?.whole_numbers()?;
    let own = bits_before_point(&ceil)?;
    let finer = total(&[own, shape_bits, GUARD_BITS, 1])?;
    let power = series::power_of(&exponent((a, x), &far, finer)?, GUARD_BITS)?;
    power.divided_by(&gamma, words)
}

/// y = a·ln(x/X) + X − x of [`mass`], X being `far`: the logarithm's enclosure 2^−`bits` wide,
/// so y's a × 2^−`bits`. L §7.3.
fn exponent((a, x): (&BigRat, &BigRat), far: &BigRat, bits: u32) -> Result<Enclosure, NumError> {
    let log = series::ln(&x.mul(&far.recip()?)?, bits)?.times(a)?;
    let rest = far.add(&x.neg()?)?;
    log.add(&Enclosure::rational(&rest, log.words())?)
}

/// Which side x is on, for `bits` bits: with c the bound of [`lower`], −ln c is
/// a·(h − ln(1 + h)) at x = a·(1 + h), and it must be at least l = `bits` × 7/10 > ln 2^bits.
///
/// - **Above:** [`far_above`].
/// - **Below,** x = a·(1 − d): −d − ln(1 − d) ≥ d²/2 (its series), so −ln c ≥ (a − x)²/(2a),
///   and (a − x)² ≥ 2·a·l is enough.
///
/// L §7.3.
fn reach(a: &BigRat, x: &BigRat, bits: u32) -> Result<Reach, NumError> {
    if x.compare(&BigRat::integer(far_above(a, bits)?))? != Ordering::Less {
        return Ok(Reach::FarAbove);
    }
    let under = a.add(&x.neg()?)?;
    if under.numer().is_negative() || under.numer().is_zero() {
        return Ok(Reach::Near);
    }
    let needed = a.mul(&BigRat::integer(nats(bits)?.mul(&Big::from_u128(2))?))?;
    Ok(if under.mul(&under)?.compare(&needed)? == Ordering::Less {
        Reach::Near
    } else {
        Reach::FarBelow
    })
}

/// A whole X from which on −ln c of [`lower`] is at least l = [`nats`]: X ≥ a + l + √(2·a·l).
/// With s = √(2l/a) that is h ≥ s + s²/2; there ln(1 + s + s²/2) ≤ s, since
/// e^s ≥ 1 + s + s²/2, so a·(h − ln(1 + h)) ≥ a·s²/2 = l, and it grows with h. At a = 0 it is
/// X ≥ l. L §7.3.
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
