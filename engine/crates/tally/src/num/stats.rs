//! The statistics over paths: the uncapped sums they add up, and the errors of `mean` and `share`.
//! Spec: L §5.16 (`mean`, `share`), §7.1 (a statistic's accumulation isn't capped), §7.3; E §7.
//! Twin: engine/tools/refcore/eval2.py (`m_se_mean`, `m_se_share`).
//! Invariants: only this file makes a [`Total`] (R-117), and only a statistic holds one; what
//! comes of it is a value, capped once; an error is the correctly rounded root of an exact
//! fraction.

use super::big::{Big, BigRat};
use super::bound::{Approx, Bound, Ends};
use super::rational::{Num, NumError};
use super::real::CAP_BITS;
use core::cmp::Ordering;

/// The steps of 1e-6 in 1, a printed error's step. L §5.16.
const STEPS: u128 = 1_000_000;

/// A number under a statistic, a sum or a course's chance: no value at a key, so the digit cap
/// doesn't reach it. It carries the interval its parts do. L §7.1, §7.3 (R-117).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Total {
    /// The number.
    q: BigRat,
    /// Its bound, none for an exact one.
    bound: Option<Bound>,
}

impl Total {
    /// The number `x`. L §7.1.
    #[must_use]
    pub fn of(x: &Approx) -> Total {
        Total {
            q: x.q.to_big(),
            bound: x.bound.as_deref().cloned(),
        }
    }

    /// `self + o`. L §7.1, §7.3.
    ///
    /// # Errors
    ///
    /// A number error of the kernel's own, as every operation here but [`Total::over`].
    pub fn plus(&self, o: &Total) -> Result<Total, NumError> {
        self.joined(o, self.q.add(&o.q)?, Ends::plus)
    }

    /// `self − o`. L §7.1, §7.3.
    ///
    /// # Errors
    ///
    /// A number error of the kernel's own.
    pub fn minus(&self, o: &Total) -> Result<Total, NumError> {
        let q = self.q.add(&o.q.neg()?)?;
        self.joined(o, q, |x, y| x.plus(&y.negated()?))
    }

    /// `self × o`. L §7.1, §7.3.
    ///
    /// # Errors
    ///
    /// A number error of the kernel's own.
    pub fn times(&self, o: &Total) -> Result<Total, NumError> {
        self.joined(o, self.q.mul(&o.q)?, Ends::times)
    }

    /// `self ÷ o`, unbounded where o may be 0. L §7.1, §7.3.
    ///
    /// # Errors
    ///
    /// `NumError::Div` for an o of 0.
    pub fn over(&self, o: &Total) -> Result<Total, NumError> {
        self.joined(o, self.q.mul(&o.q.recip()?)?, Ends::over)
    }

    /// How the two numbers stand, their bounds aside. L §7.3 (what is decided is decided on
    /// the number).
    ///
    /// # Errors
    ///
    /// A number error of the kernel's own.
    pub fn compare(&self, o: &Total) -> Result<Ordering, NumError> {
        self.q.compare(&o.q)
    }

    /// It as a value, capped here and nowhere before. L §7.1.
    ///
    /// # Errors
    ///
    /// `NumError::Digits` past the cap.
    pub fn value(self) -> Result<Approx, NumError> {
        let q = Num::from_big(self.q)?;
        match self.bound {
            None => Ok(Approx::exact(q)),
            Some(bound) => Approx::bounded(q, bound.ends().cloned()),
        }
    }

    /// `q`, what an operation gives of the two, with the interval `step` gives of theirs: none
    /// where both are exact, unbounded where either is. L §7.3.
    fn joined(
        &self,
        o: &Total,
        q: BigRat,
        step: fn(&Ends, &Ends) -> Result<Option<Ends>, NumError>,
    ) -> Result<Total, NumError> {
        if self.bound.is_none() && o.bound.is_none() {
            return Ok(Total { q, bound: None });
        }
        let ends = match (self.held(), o.held()) {
            (Some(x), Some(y)) => step(&x, &y)?,
            (None, _) | (_, None) => None,
        };
        Ok(Total {
            q,
            bound: Some(Bound::of(ends)),
        })
    }

    /// Its interval, one point for an exact number; none where it is unbounded. L §7.3.
    fn held(&self) -> Option<Ends> {
        match &self.bound {
            None => Some(Ends::point(self.q.clone())),
            Some(bound) => bound.ends().cloned(),
        }
    }
}

/// The mean of the terms, one a path, with its bound. L §5.16, §7.1.
///
/// # Errors
///
/// `NumError::Digits` past the cap; `NumError::Div` for no terms, which `RUN-EMPTY` refuses
/// before.
pub fn mean(terms: &[Approx]) -> Result<Approx, NumError> {
    let exact = |n: BigRat| Total { q: n, bound: None };
    let mut sum = exact(BigRat::integer(Big::zero()));
    for term in terms {
        sum = sum.plus(&Total::of(term))?;
    }
    let all = exact(BigRat::integer(count_of(terms.len())?));
    sum.over(&all)?.value()
}

/// The standard error of [`mean`], to 1e-6: s/√N, s² the sample variance over N − 1; none for
/// one term. L §5.16.
///
/// With Σx² = A/B and Σx = C/D, s²/N = (N·A/B − C²/D²) / (N²(N − 1)), here as whole numbers
/// that are never reduced.
///
/// # Errors
///
/// `NumError::Undecided` for one within 2^−65536 of a halfway point but not on it.
pub fn mean_error(terms: &[Approx]) -> Result<Option<Num>, NumError> {
    let one = Big::from_u128(1);
    let all = count_of(terms.len())?;
    let less = all.sub(&one)?;
    if less.is_zero() || less.is_negative() {
        return Ok(None);
    }
    let zero = || BigRat::integer(Big::zero());
    let (mut sum, mut squares) = (zero(), zero());
    for term in terms {
        let x = term.q.to_big();
        sum = sum.add(&x)?;
        squares = squares.add(&x.mul(&x)?)?;
    }
    let under = sum.denom().mul(sum.denom())?;
    let of_squares = all.mul(squares.numer())?.mul(&under)?;
    let of_sum = sum.numer().mul(sum.numer())?.mul(squares.denom())?;
    let whole = under.mul(squares.denom())?.mul(&all)?.mul(&all)?;
    root(&of_squares.sub(&of_sum)?, &whole.mul(&less)?, CAP_BITS).map(Some)
}

/// The standard error of a `share`, `count` of `all`, to 1e-6: √(s(1 − s)/N) for
/// s = `count`/`all`. L §5.16.
///
/// # Errors
///
/// `NumError::Invariant` for more counted than there are, or for none;
/// `NumError::Undecided` for one within 2^−65536 of a halfway point but not on it.
pub fn share_error(count: usize, all: usize) -> Result<Num, NumError> {
    let others = all.checked_sub(count).ok_or(NumError::Invariant)?;
    let all = count_of(all)?;
    if all.is_zero() {
        return Err(NumError::Invariant);
    }
    let spread = count_of(count)?.mul(&count_of(others)?)?;
    root(&spread, &all.power(3)?, CAP_BITS)
}

/// √(n / d) correctly rounded to 1e-6, a tie to the even multiple, for an n of 0 or more and a
/// d above 0. L §5.16, §7.3.
///
/// In halves of a step the root is r = √t, t = (2·10^6)²·n/d, and k = ⌊(⌊r⌋ + 1)/2⌋ is the
/// multiple with 2k − 1 ≤ r < 2k + 1. Whole numbers alone decide it, so it is the nearest
/// whatever the length of n and d.
///
/// # Errors
///
/// `NumError::Undecided` for a root off a halfway point by at most 2^−`cap_bits`;
/// `NumError::Div` for a d of 0.
pub(super) fn root(n: &Big, d: &Big, cap_bits: u32) -> Result<Num, NumError> {
    let (one, two) = (Big::from_u128(1), Big::from_u128(2));
    let halves = Big::from_u128(STEPS).mul(&two)?;
    let of = n.mul(&halves.mul(&halves)?)?;
    let under = of.div_floor(d)?.iroot(2)?;
    let k = under.add(&one)?.div_floor(&two)?;
    let low = k.mul(&two)?.sub(&one)?;
    let high = low.add(&two)?;
    let is_tie = !k.is_zero() && low.mul(&low)?.mul(d)? == of;
    if is_tie {
        let odd = k.rem_floor(&two)?;
        return in_steps(&k.sub(&odd)?);
    }
    // a root that is no tie is off an edge by |t − edge²| / (r + edge) ≥ 1/(d·(r + edge))
    // halves; r + edge ≤ 2·high, so a short d settles it
    let sure = high.mul(d)?.mul(&halves)?.bits().checked_add(1);
    if sure.ok_or(NumError::Invariant)? < u64::from(cap_bits) {
        return in_steps(&k);
    }
    // an edge ± the limit, both times 2^cap_bits: `halves` of them are the limit
    let scale = Big::pow(2, cap_bits)?;
    let scaled = of.mul(&scale)?.mul(&scale)?;
    let past = |edge: &Big| edge.mul(edge)?.mul(d).map(|square| scaled.order(&square));
    let near_low = past(&low.mul(&scale)?.add(&halves)?)? != Ordering::Greater;
    let near_high = past(&high.mul(&scale)?.sub(&halves)?)? != Ordering::Less;
    if near_high || (near_low && !k.is_zero()) {
        return Err(NumError::Undecided);
    }
    in_steps(&k)
}

/// k steps of 1e-6. L §5.16.
pub(super) fn in_steps(k: &Big) -> Result<Num, NumError> {
    Num::from_big(BigRat::new(k, &Big::from_u128(STEPS))?)
}

/// How many there are, as a big whole number. L §7.1.
fn count_of(n: usize) -> Result<Big, NumError> {
    let n = u128::try_from(n).map_err(|_| NumError::Invariant)?;
    Ok(Big::from_u128(n))
}

#[cfg(test)]
mod tests {
    use super::{Total, mean, mean_error, root, share_error};
    use crate::num::big::{Big, BigRat};
    use crate::num::bound::{Approx, Bound, Ends};
    use crate::num::rational::{Num, NumError};
    use crate::num::real::{CAP_BITS, Real};
    use core::cmp::Ordering;

    fn rat(n: i128, d: i128) -> BigRat {
        BigRat::new(&Big::from_i128(n), &Big::from_i128(d)).expect("a fraction")
    }

    fn exact(n: i128, d: i128) -> Approx {
        Approx::exact(Num::from_big(rat(n, d)).expect("a number"))
    }

    fn add(a: i128, b: i128) -> i128 {
        a.checked_add(b).expect("128 bits")
    }

    fn mul(a: i128, b: i128) -> i128 {
        a.checked_mul(b).expect("128 bits")
    }

    /// q within an interval, its ends in halves, or unbounded.
    fn near(q: i128, halves: Option<(i128, i128)>) -> Approx {
        let ends = halves.map(|(lo, hi)| Ends {
            lo: rat(lo, 2),
            hi: rat(hi, 2),
        });
        Approx::bounded(Num::from_big(rat(q, 1)).expect("a number"), ends).expect("a value")
    }

    /// A printed error, as its text.
    fn text(v: Result<Num, NumError>) -> String {
        match v {
            Ok(v) => v.to_text().expect("a text"),
            Err(e) => format!("{e:?}"),
        }
    }

    #[test]
    fn a_mean_and_its_error() {
        // 1, 2, 4: the mean 7/3, s² = 7/3, s/√3 = √7/3 = 0.881917...
        let terms = [exact(1, 1), exact(2, 1), exact(4, 1)];
        assert_eq!(mean(&terms), Ok(exact(7, 3)), "the mean");
        let error = mean_error(&terms).expect("an error").expect("three terms");
        assert_eq!(text(Ok(error)), "0.881917", "√7/3");
        assert_eq!(mean_error(&[exact(5, 1)]), Ok(None), "one term has none");
        assert_eq!(mean(&[exact(5, 1)]), Ok(exact(5, 1)), "its mean");
        let alike = mean_error(&[exact(1, 3), exact(1, 3)]);
        assert_eq!(alike, Ok(Some(Num::zero())), "terms all alike");
        assert_eq!(mean(&[]), Err(NumError::Div), "no terms");
        // fractions with unlike denominators: 1/3, 1/7, −2/5, s²/3 worked out by fractions
        let mixed = [exact(1, 3), exact(1, 7), exact(-2, 5)];
        let unlike = mean_error(&mixed).expect("an error").expect("three terms");
        let m = rat(1, 3)
            .add(&rat(1, 7))
            .expect("+")
            .add(&rat(-2, 5))
            .expect("+");
        let m = m.mul(&rat(1, 3)).expect("a third");
        let mut around = rat(0, 1);
        for term in &mixed {
            let off = term.q.to_big().add(&m.neg().expect("-")).expect("off");
            around = around.add(&off.mul(&off).expect("squared")).expect("+");
        }
        let v = around.mul(&rat(1, 6)).expect("over 3 × 2");
        let twin = Real::sqrt_at(&v).expect("a root");
        let twin = twin.nearest(&Num::from_big(rat(1, 1_000_000)).expect("1e-6"), CAP_BITS);
        assert_eq!(unlike, twin.expect("rounded").q, "M6's root");
    }

    #[test]
    fn a_mean_carries_its_terms_bounds() {
        // 1 ± 1/2 and 4 exact: 5/2 ± 1/4
        let held = mean(&[near(1, Some((1, 3))), exact(4, 1)]).expect("a mean");
        let ends = held.held().expect("bounded");
        assert_eq!(
            (ends.lo, ends.hi),
            (rat(9, 4), rat(11, 4)),
            "half the bound"
        );
        let lost = mean(&[near(1, None), exact(4, 1)]).expect("a mean");
        assert_eq!(lost.held(), None, "one unbounded term is enough");
        assert_eq!(lost.q, exact(5, 2).q, "its number stands");
    }

    #[test]
    fn a_total_is_uncapped_until_it_is_a_value() {
        // 10^−8000 has a denominator of 8 001 digits: no value, but a sum may hold it
        let tiny = Num::from_big(rat(1, 10).power(4_000).expect("a power")).expect("a number");
        let tiny = Total::of(&Approx::exact(tiny));
        let small = tiny.times(&tiny).expect("uncapped");
        assert_eq!(
            small.clone().value(),
            Err(NumError::Digits),
            "it is no value"
        );
        let back = small.over(&tiny).expect("a quotient");
        assert_eq!(back.compare(&tiny), Ok(Ordering::Equal), "and back");
        let one = Total::of(&exact(1, 1));
        let less = one.minus(&small).expect("a difference");
        assert_eq!(less.compare(&one), Ok(Ordering::Less), "told apart from 1");
        let sum = less.plus(&small).expect("a sum");
        assert_eq!(sum.value(), Ok(exact(1, 1)), "1 again");
        assert_eq!(
            one.over(&Total::of(&exact(0, 1))),
            Err(NumError::Div),
            "over 0"
        );
    }

    #[test]
    fn a_total_s_interval_goes_with_it() {
        let a = Total::of(&near(4, Some((6, 10))));
        let b = Total::of(&near(2, Some((3, 5))));
        let ends = |t: Result<Total, NumError>| {
            let held = t.expect("a total").held().expect("bounded");
            (held.lo, held.hi)
        };
        assert_eq!(ends(a.plus(&b)), (rat(9, 2), rat(15, 2)), "3..5 + 3/2..5/2");
        assert_eq!(ends(a.minus(&b)), (rat(1, 2), rat(7, 2)), "3..5 - 3/2..5/2");
        assert_eq!(
            ends(a.times(&b)),
            (rat(9, 2), rat(25, 2)),
            "3..5 × 3/2..5/2"
        );
        assert_eq!(ends(a.over(&b)), (rat(6, 5), rat(10, 3)), "3..5 / 3/2..5/2");
        let wide = Total::of(&near(1, Some((-2, 6))));
        let lost = a.over(&wide).expect("a total");
        assert_eq!(lost.bound, Some(Bound::of(None)), "the divisor may be 0");
        assert_eq!(lost.plus(&a).expect("a total").held(), None, "and stays so");
    }

    #[test]
    fn a_share_s_error() {
        assert_eq!(text(share_error(3, 10)), "0.144914", "√(0.3 × 0.7 / 10)");
        assert_eq!(text(share_error(0, 10)), "0", "none counted");
        assert_eq!(text(share_error(1, 1)), "0", "one path");
        assert_eq!(
            text(share_error(50_000, 100_000)),
            "0.001581",
            "the most paths"
        );
        assert_eq!(share_error(2, 1), Err(NumError::Invariant), "more than all");
        assert_eq!(share_error(0, 0), Err(NumError::Invariant), "of none");
    }

    #[test]
    fn a_root_goes_to_the_nearest_step() {
        let of = |n: i128, d: i128, cap| root(&Big::from_i128(n), &Big::from_i128(d), cap);
        // (k + ½)² steps: a tie goes to the even one, and one just beside it to its own side
        let ties = [(0, "0"), (1, "0.000002"), (2, "0.000002"), (3, "0.000004")];
        let steps = ["0", "0.000001", "0.000002", "0.000003", "0.000004"];
        let d = 4_000_000_000_000;
        for ((k, even), sides) in ties.into_iter().zip(steps.iter().zip(steps.iter().skip(1))) {
            let halves = add(mul(k, 2), 1);
            let square = mul(halves, halves);
            assert_eq!(
                text(of(square, d, CAP_BITS)),
                even,
                "a tie at {k} and a half"
            );
            let (finer, by) = (mul(square, 1_000_000), mul(d, 1_000_000));
            let beside = [-1, 1].map(|off| text(of(add(finer, off), by, CAP_BITS)));
            let [under, over] = &beside;
            assert_eq!(
                (under.as_str(), over.as_str()),
                (*sides.0, *sides.1),
                "beside {k} and a half"
            );
        }
        assert_eq!(text(of(0, 7, CAP_BITS)), "0", "nothing");
        assert_eq!(text(of(4, 1, CAP_BITS)), "2", "a whole one");
        assert_eq!(of(1, 0, CAP_BITS), Err(NumError::Div), "over 0");
    }

    #[test]
    fn a_root_too_near_a_halfway_point_is_undecided() {
        // √(h² ± δ) with h = 1.5 steps lies δ/2h = δ × 10^6/3 off h: with δ = 2^−60 about
        // 2^−41.7, inside a limit of 2^−41 and outside one of 2^−42
        let d = 4_000_000_000_000_i128 * (1 << 60);
        for off in [-4_000_000_000_000, 4_000_000_000_000] {
            let n = add(9 * (1 << 60), off);
            let at = |cap| root(&Big::from_i128(n), &Big::from_i128(d), cap);
            assert_eq!(at(41), Err(NumError::Undecided), "within the limit");
            assert!(at(42).is_ok(), "past it");
        }
        // a tie is a tie at any limit, and 0 has no edge under it
        let tie = root(&Big::from_i128(9), &Big::from_i128(4_000_000_000_000), 1);
        assert_eq!(text(tie), "0.000002", "a tie");
        let none = root(&Big::zero(), &Big::from_i128(1), 30);
        assert_eq!(text(none), "0", "0 at a limit of 2^-30");
    }
}
