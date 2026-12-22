//! `exp` and `ln` as enclosures: each a truncated series with its tail's bound added.
//! Spec: L §7.3 (`exp(x)`, `ln(x)`, `pow(x, q)`, decided by interval arithmetic).
//! Twin: engine/tools/refcore/reals.py (`exp_q`, `ln_q`, `ln2`).
//! Invariants: the enclosure given holds the true value at every scale; each series checks its
//! argument against the bound its tail needs, and adds at most as many terms as the scale has
//! bits, both else `ENGINE-INVARIANT`.
//!
//! The scale a function works at (its "guard" bits past those asked for) decides only how
//! narrow the enclosure is. "A unit" is 2^−V at the working scale V.

use super::NumError;
use super::big::{Big, BigRat};
use super::enclose::{Enclosure, bits_of, length, level, total, within_half, words_for};
use core::cmp::Ordering;

/// e^y for every y that `y` holds; it lies on one side of 0, an end at 0 included, and |y| is
/// at most 2^(s − 1), s = `halvings`: both checked, else `ENGINE-INVARIANT`.
///
/// - **The identity:** e^y = (e^t)^(2^s) with t = y / 2^s, exact; each of the s squarings
///   rounds outward.
/// - **The series:** e^t = Σ t^k / k!, |t| ≤ ½. After the term N ≥ 1 the tail is at most
///   |t|^(N+1)/(N+1)! × 1/(1 − |t|), which is at most the term N itself, since
///   |t|/(N + 1) ≤ ¼ and 1/(1 − |t|) ≤ 2. The series stops at the first term of at most a
///   unit, and that term's high end is added at both ends.
/// - **Below 0** the odd terms are negative: the series of |t| is made in two sums, and the
///   odd one subtracted.
///
/// L §7.3.
pub(super) fn exp(y: &Enclosure, halvings: u32) -> Result<Enclosure, NumError> {
    let below = y.lo().is_negative();
    let size = if below { y.neg()? } else { y.clone() };
    let t = size.over(&Big::pow(2, halvings)?)?;
    if t.lo().is_negative() || !within_half(&t)? {
        return Err(NumError::Invariant);
    }
    let terms = exp_terms(&t)?;
    let sum = if below {
        terms.even.sub(&terms.odd)?
    } else {
        terms.even.add(&terms.odd)?
    };
    let mut value = sum.with_tail(&terms.last)?;
    for _ in 0..halvings {
        value = value.mul(&value)?;
    }
    Ok(value)
}

/// The terms t^k / k! of [`exp`]'s series, summed.
struct ExpTerms {
    /// The even k's, the first 1.
    even: Enclosure,
    /// The odd k's.
    odd: Enclosure,
    /// The high end of the last term, at most a unit: the tail's bound.
    last: Big,
}

/// The terms t^k / k! for 0 ≤ t ≤ ½, to the first of at most a unit. L §7.3.
fn exp_terms(t: &Enclosure) -> Result<ExpTerms, NumError> {
    let mut term = Enclosure::rational(&BigRat::integer(Big::from_u128(1)), t.words())?;
    let mut even = term.clone();
    let mut odd = Enclosure::rational(&BigRat::integer(Big::zero()), t.words())?;
    for k in 1..=bits_of(t.words())? {
        term = term.mul(t)?.over(&Big::from_u128(k.into()))?;
        if k & 1 == 1 {
            odd = odd.add(&term)?;
        } else {
            even = even.add(&term)?;
        }
        if at_most_a_unit(&term) {
            let last = term.hi().clone();
            return Ok(ExpTerms { even, odd, last });
        }
    }
    Err(NumError::Invariant)
}

/// ln x for a rational x above 0, about 2^−`bits` wide.
///
/// - **The identity:** x = m × 2^k with m in [2/3, 4/3), so ln x = ln m + k × ln 2, exact.
/// - **An m below 1** is turned over, ln m = −ln(1/m), so the m below is in [1, 3/2]. An end
///   of its enclosure is then never below 1, nor is a root's.
/// - **Fewer terms:** ln m = 2^r × ln(m^(1/2^r)), exact: r square roots, each outward. A root
///   costs about as much as 60 terms, and r = √bits / 16 is near the cheapest at 2^16 bits.
/// - **The series:** ln m = 2 × atanh(z) with z = (m − 1)/(m + 1), so 0 ≤ z ≤ 1/5, and
///   ln 2 = 2 × atanh(1/3): [`atanh`] twice.
/// - **The guard:** at most V/3 terms, each some units wide, times 2^r, and ln 2's width k
///   times.
///
/// L §7.3.
pub(super) fn ln(x: &BigRat, bits: u32) -> Result<Enclosure, NumError> {
    let (top, bottom, k) = near_one(x)?;
    let roots = bits
        .isqrt()
        .checked_div_euclid(16)
        .ok_or(NumError::Invariant)?;
    let k_length = length(k.unsigned_abs())?;
    let words = words_for(total(&[bits, roots, k_length, length(bits.into())?, 3])?)?;
    let below = top.order(&bottom) == Ordering::Less;
    let mut m = if below {
        Enclosure::quotient(&bottom, &top, words)?
    } else {
        Enclosure::quotient(&top, &bottom, words)?
    };
    for _ in 0..roots {
        m = m.square_root()?;
    }
    let z = m.less_over_more()?;
    let scale = BigRat::integer(Big::pow(2, roots)?);
    let mut half = atanh(&z, &Square::Of(z.mul(&z)?))?.times(&scale)?;
    if below {
        half = half.neg()?;
    }
    if k != 0 {
        let three = Big::from_u128(3);
        let third = Enclosure::quotient(&Big::from_u128(1), &three, words)?;
        let ln2_half = atanh(&third, &Square::OneOver(three.mul(&three)?))?;
        half = half.add(&ln2_half.times(&BigRat::integer(Big::from_i128(k.into())))?)?;
    }
    half.add(&half)
}

/// The m = n / d in [2/3, 4/3) and the k with x = m × 2^k: first the k that puts x's leading
/// bits level, which leaves m in (½, 2), then one doubling or halving where 3n < 2d or
/// 3n ≥ 4d. L §7.3 (ln's argument reduction).
fn near_one(x: &BigRat) -> Result<(Big, Big, i64), NumError> {
    let level = level(x)?;
    let by = u32::try_from(level.unsigned_abs()).map_err(|_| NumError::Invariant)?;
    let (mut n, mut d) = (x.numer().clone(), x.denom().clone());
    if level < 0 {
        n = n.mul(&Big::pow(2, by)?)?;
    } else {
        d = d.mul(&Big::pow(2, by)?)?;
    }
    let (thrice, twice) = (n.mul(&Big::from_u128(3))?, d.add(&d)?);
    if thrice.order(&twice) == Ordering::Less {
        let k = level.checked_sub(1).ok_or(NumError::Invariant)?;
        return Ok((n.add(&n)?, d, k));
    }
    if thrice.order(&twice.add(&twice)?) != Ordering::Less {
        let k = level.checked_add(1).ok_or(NumError::Invariant)?;
        return Ok((n, twice, k));
    }
    Ok((n, d, level))
}

/// z² as [`atanh`] multiplies by it.
enum Square {
    /// 1/k² for z = 1/k: a division by this small whole number.
    OneOver(Big),
    /// An enclosure of z².
    Of(Enclosure),
}

/// atanh z = Σ z^(2j+1)/(2j+1) for 0 ≤ z ≤ ½ (checked, else `ENGINE-INVARIANT`), with z² as
/// `square`. After J ≥ 1 terms the tail is at most z^(2J+1)/(2J+1) × 1/(1 − z²), which is at
/// most z^(2J+1), the power the next term would divide: 1/(1 − z²) ≤ 4/3 and 2J + 1 ≥ 3. The
/// series stops at the first such power of at most a unit, and its high end is added at the
/// high end alone, since every term is 0 or more: so ln x keeps its sign beside 1. L §7.3.
fn atanh(z: &Enclosure, square: &Square) -> Result<Enclosure, NumError> {
    if !within_half(z)? {
        return Err(NumError::Invariant);
    }
    let mut power = z.clone();
    let mut sum = z.clone();
    for j in 1..=bits_of(z.words())? {
        power = match square {
            Square::OneOver(k) => power.over(k)?,
            Square::Of(z2) => power.mul(z2)?,
        };
        if at_most_a_unit(&power) {
            return sum.with_tail_above(power.hi());
        }
        let odd = u64::from(j)
            .checked_mul(2)
            .and_then(|twice| twice.checked_add(1))
            .ok_or(NumError::Invariant)?;
        sum = sum.add(&power.over(&Big::from_u128(odd.into()))?)?;
    }
    Err(NumError::Invariant)
}

/// Whether the enclosure's high end is at most one unit: a series has nothing more to add.
/// L §7.3.
fn at_most_a_unit(term: &Enclosure) -> bool {
    term.hi().order(&Big::from_u128(1)) != Ordering::Greater
}

#[cfg(test)]
mod tests {
    use super::{exp, ln, near_one};
    use crate::num::NumError;
    use crate::num::big::{Big, BigRat};
    use crate::num::enclose::Enclosure;

    fn rat(n: i128, d: i128) -> BigRat {
        BigRat::new(&Big::from_i128(n), &Big::from_i128(d)).expect("a fraction")
    }

    #[test]
    fn a_logarithm_s_argument_is_brought_near_one() {
        // L §7.3: x = m × 2^k with m in [2/3, 4/3), both ends of the range included or not
        for (n, d) in [
            (2, 3),
            (4, 3),
            (1, 1),
            (1, 1000),
            (1000, 1),
            (5, 7),
            (7, 5),
            (3, 2),
        ] {
            let (top, bottom, k) = near_one(&rat(n, d)).expect("m and k");
            let m = BigRat::new(&top, &bottom).expect("m");
            let ge = |v: &BigRat| m.compare(v).expect("an order").is_ge();
            assert!(ge(&rat(2, 3)), "{n}/{d}: m ≥ 2/3");
            assert!(!ge(&rat(4, 3)), "{n}/{d}: m < 4/3");
            let by = Big::pow(2, u32::try_from(k.unsigned_abs()).expect("k")).expect("2^k");
            let scale = BigRat::integer(by);
            let scale = if k < 0 {
                scale.recip().expect("2^k")
            } else {
                scale
            };
            assert_eq!(m.mul(&scale), Ok(rat(n, d)), "{n}/{d}: m × 2^k");
        }
    }

    #[test]
    fn a_logarithm_keeps_its_sign_beside_one() {
        // a power's exponent must lie on one side of 0, however coarse the enclosure
        let ten_60 = BigRat::integer(Big::pow(10, 60).expect("10^60"));
        let off = ten_60.recip().expect("10^-60");
        let over = rat(1, 1).add(&off).expect("above 1");
        let under = rat(1, 1).add(&off.neg().expect("-1e-60")).expect("under 1");
        // no root at 8 bits, two at 1 024
        for bits in [8, 1_024] {
            let above = ln(&over, bits).expect("ln");
            assert!(!above.lo().is_negative(), "{bits}: ln(1 + 1e-60) ≥ 0");
            let below = ln(&under, bits).expect("ln");
            assert!(!below.neg().expect("-ln").lo().is_negative(), "{bits}: ≤ 0");
        }
    }

    #[test]
    fn a_series_refuses_an_argument_its_tail_bound_doesn_t_cover() {
        let at = |n, d| Enclosure::rational(&rat(n, d), 2).expect("an enclosure");
        assert_eq!(exp(&at(3, 1), 2), Err(NumError::Invariant), "3/4 is over ½");
        assert!(exp(&at(3, 1), 3).is_ok(), "3/8 isn't");
        let across = at(1, 1)
            .with_tail(&at(3, 2).hi().clone())
            .expect("-½ to 2½");
        assert_eq!(exp(&across, 4), Err(NumError::Invariant), "both sides of 0");
    }
}
