//! Perfect powers: the powers x^q whose value is itself a rational, found exactly.
//! Spec: L §7.3 (an exact value on a cell edge is detected exactly: perfect powers).
//! Twin: engine/tools/refcore/reals.py (`exact_root`, `real_pow`).
//! Invariants: a value given is x^q exactly; `None` says "not a perfect power" or "one that
//! can't stand on a cell's edge or middle", and never that the caller may round some other way.
//!
//! For x and q = a/b both reduced, x^q is rational exactly when x's numerator and denominator
//! are both b-th powers of whole numbers (unique factorisation). The other rational values,
//! `exp(0)`, `ln(1)` and the powers of 0 and 1, are taken where a `Real` is made.

use super::NumError;
use super::big::{Big, BigRat};

/// x^q for x above 0, when it is rational and its reduced denominator has at most `longest`
/// bits; else `None`. A denominator is a power of a whole number of B bits, so at least
/// 2^((B − 1) × |a|): past `longest` it is never raised. The numerator is raised whole: the
/// caller has bounded the value's size. L §7.3.
pub(super) fn rational_power(
    x: &BigRat,
    q: &BigRat,
    longest: u64,
) -> Result<Option<BigRat>, NumError> {
    let (Some(n), Some(d)) = (
        whole_root(x.numer(), q.denom())?,
        whole_root(x.denom(), q.denom())?,
    ) else {
        return Ok(None);
    };
    let root = BigRat::new(&n, &d)?;
    let base = if q.numer().is_negative() {
        root.recip()?
    } else {
        root
    };
    let Some(times) = q.numer().abs().to_u64().and_then(|a| u32::try_from(a).ok()) else {
        return Ok(None);
    };
    let whole_bits = base.denom().bits().checked_sub(1);
    let least = whole_bits
        .and_then(|bits| bits.checked_mul(times.into()))
        .ok_or(NumError::Invariant)?;
    if least > longest {
        return Ok(None);
    }
    Ok(Some(base.power(times)?))
}

/// The whole number r with r^b = n, for n above 0, or `None`. A root is looked for only where
/// one can be: 1's is 1, and an n above 1 that is a b-th power is at least 2^b, so b is below
/// its bit length. L §7.3.
fn whole_root(n: &Big, b: &Big) -> Result<Option<Big>, NumError> {
    let one = Big::from_u128(1);
    if n == &one {
        return Ok(Some(one));
    }
    let Some(b) = b.to_u64().filter(|b| *b < n.bits()) else {
        return Ok(None);
    };
    let b = u32::try_from(b).map_err(|_| NumError::Invariant)?;
    let root = n.iroot(b)?;
    if &root.power(b)? == n {
        return Ok(Some(root));
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::rational_power;
    use crate::num::big::{Big, BigRat};

    fn rat(n: i128, d: i128) -> BigRat {
        BigRat::new(&Big::from_i128(n), &Big::from_i128(d)).expect("a fraction")
    }

    #[test]
    fn a_perfect_power_is_found_and_nothing_else() {
        // L §7.3: 2.25^(-1.5) = 8/27; 15.625^(1/3) = 2.5; √2 and 8^(1/2) aren't rational
        let rows = [
            ((9, 4), (1, 2), Some((3, 2))),
            ((9, 4), (-3, 2), Some((8, 27))),
            ((125, 8), (1, 3), Some((5, 2))),
            ((1, 9), (1, 2), Some((1, 3))),
            ((1, 1024), (-3, 10), Some((8, 1))),
            ((3, 7), (2, 1), Some((9, 49))),
            ((2, 1), (1, 2), None),
            ((8, 1), (1, 2), None),
            ((9, 2), (1, 2), None),
            ((2, 9), (1, 2), None),
            ((4, 1), (1, 3), None),
        ];
        for ((n, d), (a, b), want) in rows {
            let got = rational_power(&rat(n, d), &rat(a, b), 1_000).expect("no error");
            assert_eq!(got, want.map(|(p, q)| rat(p, q)), "({n}/{d})^({a}/{b})");
        }
    }

    #[test]
    fn a_power_is_raised_only_where_its_denominator_can_matter() {
        // (2/3)^5 has the denominator 243, of 8 bits and at least 2^5
        let at = |longest| rational_power(&rat(2, 3), &rat(5, 1), longest).expect("no error");
        assert_eq!(at(5), Some(rat(32, 243)), "5 bits may hold it");
        assert_eq!(at(4), None, "4 can't");
        let huge = BigRat::integer(Big::pow(10, 40).expect("10^40"));
        let tiny = huge.recip().expect("10^-40");
        assert_eq!(
            rational_power(&rat(2, 3), &huge, 1_000),
            Ok(None),
            "a power past every count"
        );
        assert_eq!(
            rational_power(&rat(3, 1), &tiny, 1_000),
            Ok(None),
            "a root past the bit length is never tried"
        );
    }
}
