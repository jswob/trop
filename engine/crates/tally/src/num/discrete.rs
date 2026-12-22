//! The binomial's and the negative binomial's `cdf` and `pmf`, exact.
//! Spec: L §5.16 (`binomial(n, p)`, `negbin(mean, size)`), §7.3 (a function whose value is
//! rational is exact).
//! Twin: engine/tools/refcore/dists.py (`_binom_cdf`, `_negbin_cdf`, `_negbin_pmf`, `pmf`).
//! Invariants: every value is an exact fraction, never capped here (L §7.1's cap is a value's
//! at a key); the parameters are valid, which the caller has checked, and so is the work
//! ([`Chance::work`], against the one limit of `series.rs`).
//!
//! A negative binomial is read through a binomial: with p the chance of a success and r the
//! size, at most k failures come before the r-th success exactly when k + r trials hold r
//! successes or more.

use super::big::{Big, BigRat};
use super::enclose::length;
use super::rational::NumError;
use super::series::{LEAST_WORK, TOO_LONG};

/// A chance that needs a sum or a product: of a binomial whose p is neither 0 nor 1, at a k
/// below its n. L §5.16.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Chance {
    /// At most `k` successes.
    UpTo(Trials, u64),
    /// Exactly `k` successes.
    At(Trials, u64),
    /// At most k failures before the r-th success: the trials hold not `fewer` than r.
    FailuresUpTo {
        /// The k + r trials.
        trials: Trials,
        /// r − 1.
        fewer: u64,
    },
    /// Exactly k failures before the r-th success, `size`.
    FailuresAt {
        /// The k + r trials.
        trials: Trials,
        /// r.
        size: u64,
    },
}

/// A count of trials and the chances of the two ends of one, `hit` and `miss` over their sum.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Trials {
    /// How many.
    count: u64,
    /// The chance of a success, times the sum.
    hit: Big,
    /// The chance of a failure, times the sum.
    miss: Big,
    /// The sum.
    both: Big,
}

/// The 64-bit words of a number of `bits` bits, or one more. L §7.3.
fn words(bits: u64) -> Option<u64> {
    bits.checked_div(64)?.checked_add(1)
}

impl Trials {
    /// `count` trials, each a success with chance `p`. L §5.16.
    pub(super) fn of(count: u64, p: &BigRat) -> Result<Trials, NumError> {
        Ok(Trials {
            count,
            hit: p.numer().clone(),
            miss: p.denom().sub(p.numer())?,
            both: p.denom().clone(),
        })
    }

    /// k + `size` trials, each a success with chance `size` / (`size` + `mean`). L §5.16.
    pub(super) fn until(mean: &BigRat, size: u64, k: u64) -> Result<Trials, NumError> {
        let whole = BigRat::integer(whole(size));
        let p = whole.mul(&whole.add(mean)?.recip()?)?;
        Trials::of(k.checked_add(size).ok_or(TOO_LONG)?, &p)
    }

    /// The bits of the common denominator, `both`^count. L §7.3.
    fn length(&self) -> Result<u64, NumError> {
        self.both.bits().checked_mul(self.count).ok_or(TOO_LONG)
    }

    /// The trials past `k`. L §5.16.
    fn past(&self, k: u64) -> Result<u64, NumError> {
        self.count.checked_sub(k).ok_or(NumError::Invariant)
    }

    /// The work of `steps` steps of a sum or a product whose numbers grow to `grown` bits, and
    /// of the powers and the quotient at its end, in units of about 10 ns. L §7.3 (which only
    /// sets what isn't built).
    ///
    /// A step passes some times over numbers of half that length on average; a power of L
    /// words costs about L·√L, by the library's fast products, and the reduction L. The
    /// measure is far too high for a p of 1/2 away from the middle, a negbin whose mean is its
    /// size among them: `cdf(negbin(1, 1), 100000000) to 1e-9` isn't built, and would take 0.35 s.
    fn work(&self, steps: u64, grown: u64) -> Result<u64, NumError> {
        let length = self.length()?;
        let parts = || {
            let factor = words(self.both.bits())?;
            // a long one goes by the fast products too
            let factor = factor.min(factor.isqrt().checked_mul(4)?);
            let each = words(grown)?.checked_mul(factor)?.checked_add(STEP_WORK)?;
            let all = each.checked_mul(steps)?.checked_mul(5)?.checked_div(8)?;
            let long = words(length)?;
            let ends = long.checked_mul(long.isqrt().checked_add(64)?)?;
            all.checked_add(ends)?.checked_add(LEAST_WORK)
        };
        parts().ok_or(TOO_LONG)
    }

    /// The work of [`Trials::up_to`]. L §7.3.
    fn work_up_to(&self, k: u64) -> Result<u64, NumError> {
        let above = self.past(k)?.checked_sub(1).ok_or(NumError::Invariant)?;
        let steps = k.min(above);
        // a term is C(n, i) ≤ n^i and 2^n, times i factors, and a factor of 1 adds nothing
        let ways = u64::from(length(self.count)?).checked_mul(steps);
        let ways = ways.ok_or(TOO_LONG)?.min(self.count);
        let factor = match self.hit.bits().max(self.miss.bits()) {
            1 => 0,
            bits => bits,
        };
        let grown = factor.checked_mul(steps);
        // C(n, i) nears its length early on: 3/4 of it on average, not a half
        let half = ways.checked_div(2).ok_or(NumError::Invariant)?;
        let ways = ways.checked_add(half).ok_or(TOO_LONG)?;
        let grown = grown.and_then(|bits| bits.checked_add(ways));
        self.work(steps, grown.ok_or(TOO_LONG)?)
    }

    /// The work of [`Trials::exactly`]. L §7.3.
    fn work_exactly(&self, k: u64) -> Result<u64, NumError> {
        let steps = k.min(self.past(k)?);
        let ways = u64::from(length(self.count)?).checked_mul(steps);
        self.work(steps, ways.ok_or(TOO_LONG)?.min(self.count))
    }

    /// At most `k` successes, k below the count: the sum of the shorter side's terms, the
    /// other side's being 1 less it. L §5.16.
    fn up_to(&self, k: u64) -> Result<BigRat, NumError> {
        let above = self.past(k)?.checked_sub(1).ok_or(NumError::Invariant)?;
        if k <= above {
            return self.fewest(&self.hit, &self.miss, k);
        }
        one_less(&self.fewest(&self.miss, &self.hit, above)?)
    }

    /// Σ_(i≤k) C(n, i)·one^i·other^(n−i) over `both`^n, k below n.
    ///
    /// other^(n−k) stands in every term, so it is put in once, at the end. What is left is
    /// S(k) of S(i) = S(i − 1)·other + C(n, i)·one^i, S(0) = 1, whose term is the one before
    /// times (n − i + 1)·one / i, exact: C(n, i) is whole. L §5.16.
    fn fewest(&self, one: &Big, other: &Big, k: u64) -> Result<BigRat, NumError> {
        let mut term = Big::from_u128(1);
        let mut sum = term.clone();
        for i in 1..=k {
            let left = self.past(i)?.checked_add(1).ok_or(NumError::Invariant)?;
            term = term.mul(&whole(left).mul(one)?)?.div_exact(&whole(i))?;
            sum = sum.mul(other)?.add(&term)?;
        }
        let others = other.power(times(self.past(k)?)?)?;
        BigRat::over_power(sum.mul(&others)?, &self.both, times(self.count)?)
    }

    /// Exactly `k` successes: C(n, k)·hit^k·miss^(n−k) over `both`^n, k at most n. The factors
    /// of C(n, k) are put in as many at a time as 64 bits hold. L §5.16.
    fn exactly(&self, k: u64) -> Result<BigRat, NumError> {
        let rest = self.past(k)?;
        let mut ways = Big::from_u128(1);
        let (mut top, mut bottom) = (1_u64, 1_u64);
        for i in 1..=k.min(rest) {
            let left = self.past(i)?.checked_add(1).ok_or(NumError::Invariant)?;
            // `left` is no less than i, so where the tops fit, the bottoms do
            (top, bottom) = if let Some(joined) = top.checked_mul(left).zip(bottom.checked_mul(i)) {
                joined
            } else {
                ways = ways.mul(&whole(top))?.div_exact(&whole(bottom))?;
                (left, i)
            };
        }
        ways = ways.mul(&whole(top))?.div_exact(&whole(bottom))?;
        let hits = self.hit.power(times(k)?)?;
        let misses = self.miss.power(times(rest)?)?;
        let all = ways.mul(&hits)?.mul(&misses)?;
        BigRat::over_power(all, &self.both, times(self.count)?)
    }
}

impl Chance {
    /// Its work, in units of about 10 ns, told from the lengths of its numbers. L §7.3.
    pub(super) fn work(&self) -> Result<u64, NumError> {
        match self {
            Chance::UpTo(trials, k) | Chance::FailuresUpTo { trials, fewer: k } => {
                trials.work_up_to(*k)
            }
            Chance::At(trials, k) | Chance::FailuresAt { trials, size: k } => {
                trials.work_exactly(*k)
            }
        }
    }

    /// Its value. A negative binomial's k failures before the r-th success are k + r trials
    /// that hold r successes with the last one a success, which it is in r / (k + r) of them.
    /// L §5.16.
    pub(super) fn value(&self) -> Result<BigRat, NumError> {
        match self {
            Chance::UpTo(trials, k) => trials.up_to(*k),
            Chance::At(trials, k) => trials.exactly(*k),
            Chance::FailuresUpTo { trials, fewer } => one_less(&trials.up_to(*fewer)?),
            Chance::FailuresAt { trials, size } => {
                let last = BigRat::new(&whole(*size), &whole(trials.count))?;
                trials.exactly(*size)?.mul(&last)
            }
        }
    }
}

/// The work of a step of a sum besides its numbers' length. L §7.3.
const STEP_WORK: u64 = 30;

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
    use super::{Chance, Trials};
    use crate::num::NumError;
    use crate::num::big::{Big, BigRat};
    use crate::num::series::{MOST_WORK, TOO_LONG};

    fn q(n: i128, d: i128) -> BigRat {
        BigRat::new(&Big::from_i128(n), &Big::from_i128(d)).expect("a fraction")
    }

    fn trials(count: u64, p: &BigRat) -> Trials {
        Trials::of(count, p).expect("trials")
    }

    fn at(count: u64, p: &BigRat, k: u64) -> Result<BigRat, NumError> {
        Chance::At(trials(count, p), k).value()
    }

    fn up_to(count: u64, p: &BigRat, k: u64) -> Result<BigRat, NumError> {
        Chance::UpTo(trials(count, p), k).value()
    }

    fn failures(mean: &BigRat, size: u64, k: u64) -> (BigRat, BigRat) {
        let trials = Trials::until(mean, size, k).expect("trials");
        let at = Chance::FailuresAt {
            trials: trials.clone(),
            size,
        };
        let fewer = size.checked_sub(1).expect("a size of 1 or more");
        let up_to = Chance::FailuresUpTo { trials, fewer };
        (at.value().expect("at"), up_to.value().expect("up to"))
    }

    #[test]
    fn a_binomial_counts_the_ways() {
        // L §5.16, by hand: C(4, k) / 2^4 is 1, 4, 6, 4, 1 sixteenths; 0.3 in 2 trials gives
        // 0.49, 0.42, 0.09
        let half = q(1, 2);
        for (k, one, all) in [(0, 1, 1), (1, 4, 5), (2, 6, 11), (3, 4, 15)] {
            assert_eq!(at(4, &half, k), Ok(q(one, 16)), "at {k}");
            assert_eq!(up_to(4, &half, k), Ok(q(all, 16)), "up to {k}");
        }
        assert_eq!(at(4, &half, 4), Ok(q(1, 16)), "every one a success");
        let tenths = q(3, 10);
        assert_eq!(up_to(2, &tenths, 1), Ok(q(91, 100)), "0.3 up to 1");
        assert_eq!(at(2, &tenths, 1), Ok(q(42, 100)), "0.3 at 1");
    }

    #[test]
    fn both_tails_give_one_sum() {
        // L §5.16: the sum up to k, whichever side is added, is the sum of the terms; 2/7 and
        // 5/6 share primes with the sums, so the fractions have something to reduce by
        for p in [q(2, 7), q(5, 6), q(1, 2), q(3, 10)] {
            for n in [1_u64, 2, 7, 12, 33] {
                let mut sum = q(0, 1);
                for k in 0..n {
                    sum = sum.add(&at(n, &p, k).expect("a term")).expect("a sum");
                    assert_eq!(up_to(n, &p, k), Ok(sum.clone()), "{k} of {n}");
                }
            }
        }
    }

    #[test]
    fn many_factors_go_in_together() {
        // C(100, 50) and C(70, 30), past 64 bits, as published
        let ways = |n: u64, k: u64| {
            let two = Big::pow(2, u32::try_from(n).expect("n")).expect("2^n");
            at(n, &q(1, 2), k)
                .expect("a chance")
                .mul(&BigRat::integer(two))
        };
        let c100 = BigRat::integer(Big::from_u128(100_891_344_545_564_193_334_812_497_256));
        let c70 = BigRat::integer(Big::from_u128(55_347_740_058_143_507_128));
        assert_eq!(ways(100, 50), Ok(c100), "C(100, 50)");
        assert_eq!(ways(70, 30), Ok(c70), "C(70, 30)");
    }

    #[test]
    fn a_negative_binomial_counts_the_failures() {
        // L §5.16, by hand: a mean of 2 and a size of 2 make p = ½, and k failures
        // (k + 1) / 2^(k + 2): 1/4, 1/4, 3/16; a size of 1 is geometric
        let mean = q(2, 1);
        for (k, one, all) in [(0, 4, 4), (1, 4, 8), (2, 3, 11)] {
            assert_eq!(failures(&mean, 2, k), (q(one, 16), q(all, 16)), "{k}");
        }
        let geometric = failures(&q(3, 1), 1, 2);
        assert_eq!(geometric, (q(9, 64), q(37, 64)), "size 1, 2 failures");
    }

    #[test]
    fn the_work_grows_with_the_steps_and_the_lengths() {
        // L §7.3 sets no limit; the engine's own, both sides of it
        let nine_digits = q(123_456_789, 1_000_000_000);
        let built = |chance: Chance| chance.work().map(|work| work <= MOST_WORK);
        let half = q(1, 2);
        let rows = [
            (Chance::UpTo(trials(100_000, &nine_digits), 12_345), true),
            (Chance::UpTo(trials(100_000, &half), 50_000), true),
            (Chance::UpTo(trials(2_000_000, &half), 1_000_000), false),
            (Chance::UpTo(trials(2_000_000, &half), 1_999_999), true),
            (Chance::At(trials(400_000, &half), 200_000), true),
            (Chance::At(trials(5_000_000, &half), 2_500_000), false),
            (Chance::At(trials(5_000_000, &half), 4_999_999), true),
        ];
        for (chance, fits) in rows {
            assert_eq!(built(chance.clone()), Ok(fits), "{chance:?}");
        }
        let past = Chance::At(trials(u64::MAX, &half), 5).work();
        assert_eq!(past, Err(TOO_LONG), "a denominator past 64 bits of length");
    }
}
