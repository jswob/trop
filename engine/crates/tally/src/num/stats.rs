//! The statistics over paths and over courses: a course's chance, the uncapped sums, and the errors
//! of `mean` and `share`.
//! Spec: L §5.16 (`mean`, `share`, `quantile`; Courses), §7.1 (neither a statistic's accumulation
//! nor a chance is capped), §7.3; E §7.
//! Twin: engine/tools/refcore/eval2.py (`m_se_mean`, `m_se_share`); courses.py (`Course`,
//! `m_course_stat`, `m_course_mean`).
//! Invariants: only this file makes a [`Total`] (R-117), and none leaves it but inside a
//! [`CourseChance`], which starts at 1 or as a part of a distribution; what comes of one is a
//! value, capped once; an error is the correctly rounded root of an exact fraction.

use super::big::{Big, BigRat};
use super::bound::{Approx, Bound, Ends, Function, greater, lesser, share_between};
use super::rational::{Num, NumError};
use super::real::CAP_BITS;
use core::cmp::Ordering;

/// The steps of 1e-6 in 1, a printed error's step. L §5.16.
const STEPS: u128 = 1_000_000;

/// A number under a statistic, a sum or a course's chance: no value at a key, so the digit cap
/// doesn't reach it. It carries the interval its parts do. L §7.1, §7.3 (R-117).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Total {
    /// The number.
    q: BigRat,
    /// Its bound, none for an exact one.
    bound: Option<Bound>,
}

impl Total {
    /// The number `x`. L §7.1.
    fn of(x: &Approx) -> Total {
        Total {
            q: x.q.to_big(),
            bound: x.bound.as_deref().cloned(),
        }
    }

    /// The exact number `q`. L §7.1.
    fn exact(q: BigRat) -> Total {
        Total { q, bound: None }
    }

    /// `self + o`. L §7.1, §7.3.
    fn plus(&self, o: &Total) -> Result<Total, NumError> {
        self.joined(o, self.q.add(&o.q)?, Ends::plus)
    }

    /// `self × o`. L §7.1, §7.3.
    fn times(&self, o: &Total) -> Result<Total, NumError> {
        self.joined(o, self.q.mul(&o.q)?, Ends::times)
    }

    /// `self ÷ o`, unbounded where o may be 0; `NumError::Div` for an o of 0. L §7.1, §7.3.
    fn over(&self, o: &Total) -> Result<Total, NumError> {
        self.joined(o, self.q.mul(&o.q.recip()?)?, Ends::over)
    }

    /// It as a value, capped here and nowhere before; `NumError::Digits` past the cap. L §7.1.
    fn value(self) -> Result<Approx, NumError> {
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

/// The chance of a course, or the part of one that a draw gives: an exact fraction of any
/// length, with an interval where a distribution's figures have one. No other number becomes
/// one. L §5.16 (Courses), §7.1 (R-117).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CourseChance(Total);

impl CourseChance {
    /// 1, a course's chance before its first draw. L §5.16.
    #[must_use]
    pub fn sure() -> CourseChance {
        CourseChance(Total::exact(whole(1)))
    }

    /// The chance of one value of a distribution with a finite list: [`Function::Share`] for a
    /// key of a `discrete`, the `pmf` of a `binomial` for a count. L §5.16 (Courses), §7.3.
    ///
    /// # Errors
    ///
    /// `NumError::Invariant` for any other function; `NumError::Div` for weights that are all
    /// 0; `NumError::NotBuilt`.
    pub fn of(part: &Function) -> Result<CourseChance, NumError> {
        let (q, bound) = part.chance()?;
        Ok(CourseChance(Total { q, bound }))
    }

    /// The chance of both: a course's so far times that of its next draw. L §5.16.
    ///
    /// # Errors
    ///
    /// A number error of the kernel's own.
    pub fn times(&self, next: &CourseChance) -> Result<CourseChance, NumError> {
        self.0.times(&next.0).map(CourseChance)
    }

    /// The chance of either of two courses. Those of every course of a query add up to
    /// [`CourseChance::sure`]'s number. L §5.16.
    ///
    /// # Errors
    ///
    /// A number error of the kernel's own.
    pub fn plus(&self, other: &CourseChance) -> Result<CourseChance, NumError> {
        self.0.plus(&other.0).map(CourseChance)
    }

    /// How the two stand, their intervals aside. L §7.3 (what is decided is decided on the
    /// number).
    ///
    /// # Errors
    ///
    /// A number error of the kernel's own.
    pub fn compare(&self, other: &CourseChance) -> Result<Ordering, NumError> {
        self.0.q.compare(&other.0.q)
    }
}

/// Where a draw stands on the line from 0 to 1, as finely as its course has read it. A
/// distribution's values take the line one after another, each as much as its chance, so a
/// draw read under two distributions stays one draw. L §5.16 (Courses).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrawPlace {
    /// Its low edge.
    low: BigRat,
    /// Its high edge, above the low one.
    high: BigRat,
    /// The bound of its width, none for an exact one.
    bound: Option<Bound>,
}

impl DrawPlace {
    /// The whole line, a draw's before it is read. L §5.16.
    #[must_use]
    pub fn whole() -> DrawPlace {
        DrawPlace {
            low: whole(0),
            high: whole(1),
            bound: None,
        }
    }

    /// The places the draw can take where it is read under the distribution whose values have
    /// the chances `parts`, in the order of its list: each with the value's position there,
    /// from 0. A value of chance 0 has none. One place alone is no choice. L §5.16, §7.3.
    ///
    /// A first reading gives a place its value's own interval, and one that leaves the place as
    /// it was keeps the interval it had. Any other place lies between edges of two
    /// distributions: where either has rounded figures, all that holds is that it is a chance,
    /// from 0 to 1.
    ///
    /// # Errors
    ///
    /// A number error of the kernel's own.
    pub fn cut(&self, parts: &[CourseChance]) -> Result<Vec<(usize, DrawPlace)>, NumError> {
        let is_first = self.low == whole(0) && self.high == whole(1);
        let mut places = Vec::new();
        let mut edge = whole(0);
        for (at, CourseChance(part)) in parts.iter().enumerate() {
            let next = edge.add(&part.q)?;
            let low = greater(self.low.clone(), edge)?;
            let high = lesser(self.high.clone(), next.clone())?;
            edge = next;
            if low.compare(&high)? != Ordering::Less {
                continue;
            }
            let is_kept = low == self.low && high == self.high;
            let bound = match (&self.bound, &part.bound) {
                (None, None) => None,
                (Some(held), _) if is_kept => Some(held.clone()),
                (_, read) if is_first => read.clone(),
                _ => Some(Bound::of(Some(Ends {
                    lo: whole(0),
                    hi: whole(1),
                }))),
            };
            places.push((at, DrawPlace { low, high, bound }));
        }
        Ok(places)
    }

    /// The chance of the draw falling here, its width. A course's is the product over its
    /// draws. L §5.16.
    ///
    /// # Errors
    ///
    /// A number error of the kernel's own.
    pub fn chance(&self) -> Result<CourseChance, NumError> {
        let q = self.high.add(&self.low.neg()?)?;
        let bound = self.bound.clone();
        Ok(CourseChance(Total { q, bound }))
    }

    /// Which place comes first on the line, by the low edges: the order of a list's values.
    /// L §5.16 (Canonical order).
    ///
    /// # Errors
    ///
    /// A number error of the kernel's own.
    pub fn compare(&self, other: &DrawPlace) -> Result<Ordering, NumError> {
        self.low.compare(&other.low)
    }
}

/// The mean over the courses kept, each with its chance and its value, all in one unit: the sum
/// of chance × value over the sum of the chances, with its bound. L §5.16, §7.1, §7.3.
///
/// # Errors
///
/// `NumError::Digits` past the cap; `NumError::Div` for no courses: the caller refuses that
/// before (`RUN-EMPTY`).
pub fn mean_by_chance(courses: &[(&CourseChance, &Approx)]) -> Result<Approx, NumError> {
    let (mut sum, mut kept) = (Total::exact(whole(0)), Total::exact(whole(0)));
    for (CourseChance(chance), value) in courses {
        sum = sum.plus(&chance.times(&Total::of(value))?)?;
        kept = kept.plus(chance)?;
    }
    sum.over(&kept)?.value()
}

/// The share of the courses kept that count, each with its chance and whether it does, with its
/// bound: it rises with a counted chance and falls with another. L §5.16, §7.1, §7.3.
///
/// # Errors
///
/// `NumError::Digits` past the cap; `NumError::Div` for no courses: the caller refuses that
/// before (`RUN-EMPTY`).
pub fn share_by_chance(courses: &[(&CourseChance, bool)]) -> Result<Approx, NumError> {
    let (mut counted, mut others) = (Total::exact(whole(0)), Total::exact(whole(0)));
    for (CourseChance(chance), counts) in courses {
        let sum = if *counts { &mut counted } else { &mut others };
        *sum = sum.plus(chance)?;
    }
    let kept = counted.q.add(&others.q)?;
    let q = counted.q.mul(&kept.recip()?)?;
    counted.joined(&others, q, share_between)?.value()
}

/// The rank, from 1, of the course a quantile is, among those kept in the order of their
/// values: the first by which the chances add up to at least `level` of all of them, told
/// exactly. L §5.16, §7.3.
///
/// # Errors
///
/// `NumError::Invariant` for no courses and for a level of 0 or less or above 1: the caller
/// refuses the one before (`RUN-EMPTY`) and the other (`RUN-DOMAIN`).
pub fn rank_by_chance(sorted: &[&CourseChance], level: &Num) -> Result<usize, NumError> {
    let mut kept = whole(0);
    for CourseChance(chance) in sorted {
        kept = kept.add(&chance.q)?;
    }
    let least = level.to_big().mul(&kept)?;
    if least.numer().is_zero() || least.numer().is_negative() {
        return Err(NumError::Invariant);
    }
    let mut sum = whole(0);
    for (rank, CourseChance(chance)) in (1..).zip(sorted) {
        sum = sum.add(&chance.q)?;
        if sum.compare(&least)? != Ordering::Less {
            return Ok(rank);
        }
    }
    Err(NumError::Invariant)
}

/// The mean of the terms, one a path, with its bound. L §5.16, §7.1.
///
/// # Errors
///
/// `NumError::Digits` past the cap; `NumError::Div` for no terms: the caller refuses that
/// before (`RUN-EMPTY`).
pub fn mean(terms: &[Approx]) -> Result<Approx, NumError> {
    let mut sum = Total::exact(whole(0));
    for term in terms {
        sum = sum.plus(&Total::of(term))?;
    }
    let all = Total::exact(BigRat::integer(count_of(terms.len())?));
    sum.over(&all)?.value()
}

/// The standard error of [`mean`], to 1e-6: s/√N, s² the sample variance over N − 1; none for
/// one term, which prints `none`, and for no terms, which the caller refuses before
/// (`RUN-EMPTY`). L §5.16.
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
    let (mut sum, mut squares) = (whole(0), whole(0));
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
/// `NumError::Invariant` for more counted than there are, and for an `all` of 0: the caller
/// refuses that before (`RUN-EMPTY`);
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

/// The whole number `n` as a fraction. L §7.1.
fn whole(n: i128) -> BigRat {
    BigRat::from_reduced_i128(n, 1)
}

/// How many there are, as a big whole number. L §7.1.
fn count_of(n: usize) -> Result<Big, NumError> {
    let n = u128::try_from(n).map_err(|_| NumError::Invariant)?;
    Ok(Big::from_u128(n))
}

#[cfg(test)]
mod tests {
    use super::{
        CourseChance, DrawPlace, Total, mean, mean_by_chance, mean_error, rank_by_chance, root,
        share_by_chance, share_error,
    };
    use crate::num::big::{Big, BigRat};
    use crate::num::bound::{Approx, Bound, Ends, Function};
    use crate::num::hull::{Family, Law, Reading};
    use crate::num::rational::{Num, NumError};
    use crate::num::real::{CAP_BITS, Real};
    use core::cmp::Ordering;
    use core::slice;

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
        assert_eq!(small.over(&tiny), Ok(tiny), "and back");
        let one = Total::of(&exact(1, 1));
        let sum = one.plus(&small).expect("a sum");
        assert_eq!(
            sum.q.compare(&one.q),
            Ok(Ordering::Greater),
            "told apart from 1"
        );
        assert_eq!(sum.value(), Err(NumError::Digits), "nor is that a value");
        let none = Total::of(&exact(0, 1));
        assert_eq!(one.over(&none), Err(NumError::Div), "over 0");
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

    /// The chance of each key of a `discrete` with these weights.
    fn keys(weights: &[Approx]) -> Vec<CourseChance> {
        let of = |at: usize| {
            let (before, rest) = weights.split_at_checked(at).expect("a key");
            let (key, after) = rest.split_first().expect("a key");
            let key_first = [slice::from_ref(key), before, after].concat();
            CourseChance::of(&Function::Share {
                weights: key_first,
                counted: 1,
            })
        };
        let all = 0..weights.len();
        all.map(|at| of(at).expect("a chance")).collect()
    }

    /// `reading` of binomial(n, p) at `at`.
    fn binomial(reading: Reading, (n, p): (i128, Approx), at: i128) -> Function {
        let family = Family::Binomial;
        Function::Law {
            law: Law { reading, family },
            args: vec![exact(n, 1), p, exact(at, 1)],
        }
    }

    /// The number n/d within the interval from the second to the third, or unbounded.
    fn held(q: (i128, i128), ends: Option<((i128, i128), (i128, i128))>) -> Total {
        let of = |(n, d)| rat(n, d);
        let ends = ends.map(|(lo, hi)| Ends {
            lo: of(lo),
            hi: of(hi),
        });
        Total {
            q: of(q),
            bound: Some(Bound::of(ends)),
        }
    }

    #[test]
    fn a_chance_is_a_part_of_a_finite_list() {
        // two draws, weights 1, 2, 1 and a binomial(2, 1/3): the nine courses add up to 1
        let first = keys(&[exact(1, 1), exact(2, 1), exact(1, 1)]);
        let second_key = first.get(1).map(|chance| &chance.0);
        assert_eq!(second_key, Some(&Total::exact(rat(1, 2))), "2 of 4");
        let count = |k| CourseChance::of(&binomial(Reading::Pmf, (2, exact(1, 3)), k));
        let second = [0, 1, 2].map(|k| count(k).expect("a chance"));
        let [none, one, both] = &second;
        assert_eq!(one.0, Total::exact(rat(4, 9)), "2 × 1/3 × 2/3");
        assert_eq!(none.compare(both), Ok(Ordering::Greater), "4/9 over 1/9");
        let mut all = CourseChance(Total::exact(rat(0, 1)));
        for key in &first {
            let so_far = CourseChance::sure().times(key).expect("a product");
            for next in &second {
                let course = so_far.times(next).expect("a product");
                all = all.plus(&course).expect("a sum");
            }
        }
        assert_eq!(all, CourseChance::sure(), "every course");
        let others = [
            Function::Exact(exact(1, 2)),
            Function::Sqrt(exact(1, 4)),
            binomial(Reading::Cdf, (2, exact(1, 3)), 1),
        ];
        for other in others {
            let refused = CourseChance::of(&other);
            assert_eq!(refused, Err(NumError::Invariant), "no chance: {other:?}");
        }
    }

    #[test]
    fn a_chance_has_no_cap() {
        // (2/3)^9000 has a denominator of 4 295 digits: no value, but a course's chance
        let part = binomial(Reading::Pmf, (9_000, exact(1, 3)), 0);
        let real = part.real().expect("a real");
        assert_eq!(part.exact(&real), Err(NumError::Digits), "it is no value");
        let chance = CourseChance::of(&part).expect("a chance");
        let square = chance.times(&chance).expect("a product");
        assert_eq!(square.compare(&chance), Ok(Ordering::Less), "told apart");
        let mean = mean_by_chance(&[(&chance, &exact(7, 1)), (&chance, &exact(9, 1))]);
        assert_eq!(mean, Ok(exact(8, 1)), "over what is kept it is gone");
        let share = share_by_chance(&[(&chance, true), (&square, false)]);
        assert_eq!(share, Err(NumError::Digits), "1 / (1 + chance) is no value");
    }

    #[test]
    fn a_chance_carries_its_figures_bounds() {
        // weights 2, within 1..3, and 2
        let rounded = keys(&[near(2, Some((2, 6))), exact(2, 1)]);
        let [a, b] = rounded.as_slice() else {
            panic!("two chances")
        };
        assert_eq!(a.0, held((1, 2), Some(((1, 3), (3, 5)))), "a");
        assert_eq!(b.0, held((1, 2), Some(((2, 5), (2, 3)))), "b");
        // the mean of 10 and 20: 34/3 to 58/3 over 11/15 to 19/15
        let mean = mean_by_chance(&[(a, &exact(10, 1)), (b, &exact(20, 1))]).expect("a mean");
        let ends = mean.held().expect("bounded");
        assert_eq!(mean.q, exact(15, 1).q, "its number");
        assert_eq!((ends.lo, ends.hi), (rat(170, 19), rat(290, 11)), "its ends");
        // the first's share: its low end beside the other's high one, and the other way round
        let share = share_by_chance(&[(a, true), (b, false)]).expect("a share");
        let third = held((1, 2), Some(((1, 3), (3, 5))));
        assert_eq!(Total::of(&share), third, "its number and its ends");
        // 2p(1 − p) for p within 1/4..3/4 turns at 1/2
        let quarters = Ends {
            lo: rat(1, 4),
            hi: rat(3, 4),
        };
        let half = Approx::bounded(exact(1, 2).q, Some(quarters)).expect("a value");
        let turned = CourseChance::of(&binomial(Reading::Pmf, (2, half), 1));
        let wanted = CourseChance(held((1, 2), Some(((3, 8), (1, 2)))));
        assert_eq!(turned, Ok(wanted), "3/8 to 1/2");
        // a weight that may be 0 with no other, and a p that may pass 1
        let unbounded = CourseChance(held((1, 1), None));
        let lost = keys(&[near(1, Some((0, 4)))]);
        assert_eq!(lost.first(), Some(&unbounded), "0/0");
        let past = binomial(Reading::Pmf, (1, near(1, Some((1, 3)))), 1);
        assert_eq!(CourseChance::of(&past), Ok(unbounded), "p within 1/2..3/2");
    }

    #[test]
    fn a_mean_and_a_share_are_over_what_is_kept() {
        let parts = keys(&[exact(1, 1), exact(2, 1), exact(5, 1)]);
        let [a, b, _] = parts.as_slice() else {
            panic!("three chances")
        };
        // `where` drops the third: 1/8 and 2/8 of 3/8
        let mean = mean_by_chance(&[(a, &exact(3, 1)), (b, &exact(9, 1))]);
        assert_eq!(mean, Ok(exact(7, 1)), "(3 + 2 × 9) / 3");
        let share = share_by_chance(&[(a, true), (b, false)]);
        assert_eq!(share, Ok(exact(1, 3)), "1/8 of 3/8");
        assert_eq!(share_by_chance(&[(a, false)]), Ok(exact(0, 1)), "none");
        // a value's own interval goes in: 1 ± 1/2 at 1/3 and 4 at 2/3
        let bounded = mean_by_chance(&[(a, &near(1, Some((1, 3)))), (b, &exact(4, 1))]);
        let bounded = bounded.map(|value| Total::of(&value));
        let wanted = held((3, 1), Some(((17, 6), (19, 6))));
        assert_eq!(bounded, Ok(wanted), "3 ± 1/6");
        assert_eq!(mean_by_chance(&[]), Err(NumError::Div), "a mean of none");
        assert_eq!(share_by_chance(&[]), Err(NumError::Div), "a share of none");
    }

    #[test]
    fn a_quantile_s_course_is_told_exactly() {
        let parts = keys(&[exact(1, 1), exact(1, 1), exact(2, 1)]);
        let [a, b, c] = parts.as_slice() else {
            panic!("three chances")
        };
        let all = [a, b, c];
        let at = |n, d| rank_by_chance(&all, &exact(n, d).q);
        let ranks = [at(1, 1000), at(1, 4), at(1, 2), at(3, 4), at(1, 1)];
        assert_eq!(ranks, [Ok(1), Ok(1), Ok(2), Ok(3), Ok(3)], "at and between");
        // 1/2 + 10^−30 is past the second
        let tiny = 1_000_000_000_000_000_000_000_000_000_000;
        assert_eq!(at(add(tiny, 2), mul(tiny, 2)), Ok(3), "a hair past");
        let half = exact(1, 2).q;
        assert_eq!(rank_by_chance(&[a, b], &half), Ok(1), "of 1/2 kept");
        for wrong in [at(0, 1), at(-1, 2), at(3, 2), rank_by_chance(&[], &half)] {
            assert_eq!(wrong, Err(NumError::Invariant), "0, below, past 1, of none");
        }
    }

    /// The places `parts` cut `place` into, each with its value and its chance.
    fn cut(place: &DrawPlace, parts: &[CourseChance]) -> Vec<(usize, Total)> {
        let mut out = Vec::new();
        for (at, part) in place.cut(parts).expect("places") {
            out.push((at, part.chance().expect("a width").0));
        }
        out
    }

    #[test]
    fn a_draw_read_under_two_distributions_is_one() {
        let quarter = keys(&[exact(1, 1), exact(0, 1), exact(3, 1)]);
        let halves = keys(&[exact(1, 1), exact(1, 1)]);
        let quarters = |n| Total::exact(rat(n, 4));
        let whole = DrawPlace::whole();
        let both = vec![(0, quarters(1)), (2, quarters(3))];
        assert_eq!(cut(&whole, &quarter), both, "a chance of 0 has no place");
        let places = whole.cut(&quarter).expect("places");
        let [(_, low), (_, high)] = places.as_slice() else {
            panic!("two places")
        };
        assert_eq!(low.compare(high), Ok(Ordering::Less), "in the list's order");
        assert_eq!(cut(low, &halves), vec![(0, quarters(1))], "no choice");
        let split = vec![(0, quarters(1)), (1, quarters(2))];
        assert_eq!(cut(high, &halves), split, "1/4 to 1/2, and 1/2 to 1");
        assert_eq!(cut(high, &quarter), vec![(2, quarters(3))], "read again");
        // rounded figures: 1/2 within 1/3..3/5, its own as long as it isn't cut
        let rounded = keys(&[near(2, Some((2, 6))), exact(2, 1)]);
        let own = (0, held((1, 2), Some(((1, 3), (3, 5)))));
        assert_eq!(cut(&whole, &rounded).first(), Some(&own), "its own");
        let first = whole.cut(&rounded).expect("places");
        let (_, place) = first.first().expect("a place");
        assert_eq!(cut(place, &rounded), vec![own], "read again");
        let any = held((1, 4), Some(((0, 1), (1, 1))));
        let loose = vec![(0, any.clone()), (2, any.clone())];
        assert_eq!(cut(place, &quarter), loose, "cut by an exact list");
        assert_eq!(cut(low, &rounded), vec![(0, any)], "within a rounded one");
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
