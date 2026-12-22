//! The binomial's and the negative binomial's `cdf`, `pmf` and `quantile`, exact.
//! Spec: L §5.16 (`binomial(n, p)`, `negbin(mean, size)`), §7.3 (a function whose value is
//! rational is exact).
//! Twin: engine/tools/refcore/dists.py (`_binom_cdf`, `_negbin_cdf`, `_negbin_pmf`, `pmf`,
//! `quantile`).
//! Invariants: every value is an exact fraction, never capped here (L §7.1's cap is a value's
//! at a key); the parameters are valid, which the caller has checked.
//!
//! A negative binomial is read through a binomial: with p the chance of a success and r the
//! size, at most k failures come before the r-th success exactly when k + r trials hold r
//! successes or more.

use super::big::{Big, BigRat};
use super::rational::NumError;

/// The most bits the common denominator of a sum may have, and the most of them over all its
/// terms: past either, seconds of exact arithmetic, and it isn't built. L §7.3.
const LONGEST: u64 = 1 << 22;
/// The bits over all the terms. L §7.3.
const MOST_WORK: u64 = 1 << 37;

/// A count of trials and the chances of the two ends of one, `hit` and `miss` over their sum.
struct Trials {
    /// How many.
    count: u64,
    /// The chance of a success, times the sum.
    hit: Big,
    /// The chance of a failure, times the sum.
    miss: Big,
    /// The sum.
    both: Big,
}

/// The chance that `count` trials, each a success with chance `p`, hold at most `k`
/// successes. L §5.16.
pub(super) fn binomial_up_to(count: u64, p: &BigRat, k: u64) -> Result<BigRat, NumError> {
    if k >= count {
        return Ok(BigRat::from_reduced_i128(1, 1));
    }
    Trials::of(count, p)?.up_to(k)
}

/// The chance that `count` trials, each a success with chance `p`, hold exactly `k`
/// successes. L §5.16.
pub(super) fn binomial_at(count: u64, p: &BigRat, k: u64) -> Result<BigRat, NumError> {
    let Some(rest) = count.checked_sub(k) else {
        return Ok(BigRat::from_reduced_i128(0, 1));
    };
    Trials::of(count, p)?.exactly(k, rest)
}

/// The chance of at most `k` failures before the `size`-th success, their mean `mean`: that
/// k + size trials hold `size` successes or more. L §5.16.
pub(super) fn negbin_up_to(mean: &BigRat, size: u64, k: u64) -> Result<BigRat, NumError> {
    let count = k.checked_add(size).ok_or(NumError::Invariant)?;
    let fewer = size.checked_sub(1).ok_or(NumError::Invariant)?;
    one_less(&binomial_up_to(count, &success(mean, size)?, fewer)?)
}

/// The chance of exactly `k` failures before the `size`-th success: k + size trials hold
/// `size` successes and the last is one, which it is in size / (k + size) of them. L §5.16.
pub(super) fn negbin_at(mean: &BigRat, size: u64, k: u64) -> Result<BigRat, NumError> {
    let count = k.checked_add(size).ok_or(NumError::Invariant)?;
    let last = BigRat::new(&whole(size), &whole(count))?;
    binomial_at(count, &success(mean, size)?, size)?.mul(&last)
}

/// The least count of successes that `count` trials, each a success with chance `p`, stay at or
/// under with chance `q` or more, `q` above 0 and at most 1. L §5.16 (type 1).
///
/// The sum of [`Trials::fewest`], one term after another, held as what q still lacks of it, in
/// units of q's denominator × `both`^n: at the last count nothing is lacking.
pub(super) fn binomial_reaching(count: u64, p: &BigRat, q: &BigRat) -> Result<BigRat, NumError> {
    let trials = Trials::of(count, p)?;
    if trials.miss.is_zero() {
        return Ok(BigRat::integer(whole(count)));
    }
    let n = times(count)?;
    let mut term = trials.miss.power(n)?;
    let all = trials.both.power(n)?;
    let mut lacking = all.mul(q.numer())?.sub(&term.mul(q.denom())?)?;
    let mut work = Work(0);
    let mut k: u64 = 0;
    while !lacking.is_zero() && !lacking.is_negative() {
        work.add(&all)?;
        term = trials.term_after(&term, k, (&trials.hit, &trials.miss))?;
        lacking = lacking.sub(&term.mul(q.denom())?)?;
        k = k.checked_add(1).ok_or(NumError::Invariant)?;
    }
    Ok(BigRat::integer(whole(k)))
}

/// The least count of failures before the `size`-th success, their mean `mean`, that they stay
/// at or under with chance `q` or more, `q` above 0 and below 1. L §5.16 (type 1).
///
/// The chance of k failures is C(k + r − 1, k)·hit^r·miss^k over `both`^(r + k), its numerator
/// the one before times (k + r − 1)·miss / k, exact. What q still lacks of their sum is held in
/// units of q's denominator × that power, so each term multiplies it by `both`.
pub(super) fn negbin_reaching(mean: &BigRat, size: u64, q: &BigRat) -> Result<BigRat, NumError> {
    let trials = Trials::of(size, &success(mean, size)?)?;
    let r = times(size)?;
    let mut term = trials.hit.power(r)?;
    let mut lacking = trials.both.power(r)?.mul(q.numer())?;
    lacking = lacking.sub(&term.mul(q.denom())?)?;
    let mut work = Work(0);
    let mut k: u64 = 0;
    while !lacking.is_zero() && !lacking.is_negative() {
        work.add(&lacking)?;
        let before = k.checked_add(size).ok_or(NumError::Invariant)?;
        k = k.checked_add(1).ok_or(NumError::Invariant)?;
        term = term
            .mul(&whole(before).mul(&trials.miss)?)?
            .div_exact(&whole(k))?;
        lacking = lacking.mul(&trials.both)?.sub(&term.mul(q.denom())?)?;
    }
    Ok(BigRat::integer(whole(k)))
}

/// The bits the terms of a sum have taken so far. L §7.3.
struct Work(u64);

impl Work {
    /// One more term as long as `of`, not built past [`LONGEST`] or [`MOST_WORK`]. L §7.3.
    fn add(&mut self, of: &Big) -> Result<(), NumError> {
        let sum = self.0.checked_add(of.bits()).ok_or(TOO_LONG)?;
        if of.bits() > LONGEST || sum > MOST_WORK {
            return Err(TOO_LONG);
        }
        self.0 = sum;
        Ok(())
    }
}

/// The chance of a success, size / (size + mean). L §5.16.
fn success(mean: &BigRat, size: u64) -> Result<BigRat, NumError> {
    let size = BigRat::integer(whole(size));
    size.mul(&size.add(mean)?.recip()?)
}

impl Trials {
    /// `count` trials with chance `p`, refused as not built where their sums would be too
    /// long. L §7.3.
    fn of(count: u64, p: &BigRat) -> Result<Trials, NumError> {
        let trials = Trials {
            count,
            hit: p.numer().clone(),
            miss: p.denom().sub(p.numer())?,
            both: p.denom().clone(),
        };
        match trials.length() {
            Some(bits) if bits <= LONGEST => Ok(trials),
            Some(_) | None => Err(TOO_LONG),
        }
    }

    /// The bits of the common denominator, `both`^count. L §7.3.
    fn length(&self) -> Option<u64> {
        self.both.bits().checked_mul(self.count)
    }

    /// At most `k` successes, k below the count: the sum of the shorter side's terms, the
    /// other side's being 1 less it. L §5.16.
    fn up_to(&self, k: u64) -> Result<BigRat, NumError> {
        let above = self
            .count
            .checked_sub(k)
            .and_then(|rest| rest.checked_sub(1))
            .ok_or(NumError::Invariant)?;
        if k <= above {
            return self.fewest(&self.hit, &self.miss, k);
        }
        one_less(&self.fewest(&self.miss, &self.hit, above)?)
    }

    /// Σ_(i≤k) C(n, i)·one^i·other^(n−i) over `both`^n, k below n. Each term is the one before
    /// times (n − i)·one / ((i + 1)·other), exact: C(n, i + 1) is whole, and a term with i < n
    /// holds a factor `other`. An `other` of 0 leaves no term. L §5.16.
    fn fewest(&self, one: &Big, other: &Big, k: u64) -> Result<BigRat, NumError> {
        if other.is_zero() {
            return Ok(BigRat::from_reduced_i128(0, 1));
        }
        let work = self
            .length()
            .and_then(|bits| bits.checked_mul(k))
            .filter(|work| *work <= MOST_WORK);
        if work.is_none() {
            return Err(TOO_LONG);
        }
        let n = times(self.count)?;
        let mut term = other.power(n)?;
        let mut sum = term.clone();
        for i in 0..k {
            term = self.term_after(&term, i, (one, other))?;
            sum = sum.add(&term)?;
        }
        BigRat::new(&sum, &self.both.power(n)?)
    }

    /// The term of i + 1 after `term`, i's, for an `i` below n. L §5.16.
    fn term_after(&self, term: &Big, i: u64, (one, other): (&Big, &Big)) -> Result<Big, NumError> {
        let left = self.count.checked_sub(i).ok_or(NumError::Invariant)?;
        let next = i.checked_add(1).ok_or(NumError::Invariant)?;
        term.mul(&whole(left).mul(one)?)?
            .div_exact(&whole(next).mul(other)?)
    }

    /// Exactly `k` successes and `rest` failures. L §5.16.
    fn exactly(&self, k: u64, rest: u64) -> Result<BigRat, NumError> {
        let mut ways = Big::from_u128(1);
        for i in 0..k.min(rest) {
            let left = self.count.checked_sub(i).ok_or(NumError::Invariant)?;
            let next = i.checked_add(1).ok_or(NumError::Invariant)?;
            ways = ways.mul(&whole(left))?.div_exact(&whole(next))?;
        }
        let hits = self.hit.power(times(k)?)?;
        let misses = self.miss.power(times(rest)?)?;
        let all = self.both.power(times(self.count)?)?;
        BigRat::new(&ways.mul(&hits)?.mul(&misses)?, &all)
    }
}

/// The refusal of a sum past [`LONGEST`] or [`MOST_WORK`]. L §5.16.
const TOO_LONG: NumError = NumError::NotBuilt("a binomial or negbin of so many trials");

/// 1 − `v`. L §5.16.
fn one_less(v: &BigRat) -> Result<BigRat, NumError> {
    BigRat::from_reduced_i128(1, 1).add(&v.neg()?)
}

/// `n` as a power's exponent. L §7.1.
fn times(n: u64) -> Result<u32, NumError> {
    u32::try_from(n).map_err(|_| TOO_LONG)
}

/// `n` as a big whole number. L §7.1.
fn whole(n: u64) -> Big {
    Big::from_u128(n.into())
}

#[cfg(test)]
mod tests {
    use super::{TOO_LONG, binomial_at, binomial_up_to, negbin_at, negbin_up_to};
    use crate::num::big::{Big, BigRat};

    fn q(n: i128, d: i128) -> BigRat {
        BigRat::new(&Big::from_i128(n), &Big::from_i128(d)).expect("a fraction")
    }

    #[test]
    fn a_binomial_counts_the_ways() {
        // L §5.16, by hand: C(4, k) / 2^4 is 1, 4, 6, 4, 1 sixteenths; 0.3 in 2 trials gives
        // 0.49, 0.42, 0.09; a chance of 0 or 1 leaves one count
        let half = q(1, 2);
        for (k, at, up_to) in [(0, 1, 1), (1, 4, 5), (2, 6, 11), (3, 4, 15), (4, 1, 16)] {
            assert_eq!(binomial_at(4, &half, k), Ok(q(at, 16)), "at {k}");
            assert_eq!(binomial_up_to(4, &half, k), Ok(q(up_to, 16)), "up to {k}");
        }
        let tenths = q(3, 10);
        assert_eq!(binomial_up_to(2, &tenths, 1), Ok(q(91, 100)), "0.3 up to 1");
        assert_eq!(binomial_at(2, &tenths, 1), Ok(q(42, 100)), "0.3 at 1");
        for (p, k, at, up_to) in [(0, 0, 1, 1), (0, 1, 0, 1), (1, 1, 0, 0), (1, 2, 1, 1)] {
            assert_eq!(binomial_at(2, &q(p, 1), k), Ok(q(at, 1)), "p {p} at {k}");
            assert_eq!(
                binomial_up_to(2, &q(p, 1), k),
                Ok(q(up_to, 1)),
                "p {p} to {k}"
            );
        }
        assert_eq!(binomial_at(0, &half, 0), Ok(q(1, 1)), "no trial");
        assert_eq!(binomial_at(2, &half, 3), Ok(q(0, 1)), "past the count");
    }

    #[test]
    fn both_tails_give_one_sum() {
        // L §5.16: the sum up to k, whichever side is added, is the sum of the terms
        for n in [1_u64, 2, 7, 12] {
            let p = q(2, 7);
            let mut sum = q(0, 1);
            for k in 0..=n {
                sum = sum
                    .add(&binomial_at(n, &p, k).expect("a term"))
                    .expect("a sum");
                assert_eq!(binomial_up_to(n, &p, k), Ok(sum.clone()), "{k} of {n}");
            }
        }
    }

    #[test]
    fn a_negative_binomial_counts_the_failures() {
        // L §5.16, by hand: a mean of 2 and a size of 2 make p = ½, and k failures
        // (k + 1) / 2^(k + 2): 1/4, 1/4, 3/16; a size of 1 is geometric
        let mean = q(2, 1);
        for (k, at, up_to) in [(0, 4, 4), (1, 4, 8), (2, 3, 11)] {
            assert_eq!(negbin_at(&mean, 2, k), Ok(q(at, 16)), "at {k}");
            assert_eq!(negbin_up_to(&mean, 2, k), Ok(q(up_to, 16)), "up to {k}");
        }
        assert_eq!(negbin_at(&q(3, 1), 1, 2), Ok(q(9, 64)), "size 1 at 2");
        assert_eq!(negbin_up_to(&q(3, 1), 1, 2), Ok(q(37, 64)), "size 1 to 2");
    }

    #[test]
    fn a_sum_too_long_isn_t_built() {
        let third = q(1, 3);
        let long = binomial_at(1 << 40, &third, 5);
        assert_eq!(long, Err(TOO_LONG), "2^40 trials");
        let work = binomial_up_to(1 << 20, &third, 1 << 19);
        assert_eq!(work, Err(TOO_LONG), "2^19 terms of 2^21 bits");
        let all = binomial_up_to(1 << 40, &third, 1 << 40);
        assert_eq!(all, Ok(q(1, 1)), "every count");
    }
}
