//! The standard error of a `quantile` over paths, by the Maritz–Jarrett method, in intervals that
//! hold it.
//! Spec: L §5.16 (`quantile`'s standard error), §7.3 (decided by interval arithmetic; a figure no
//! number of bits settles is `RUN-UNDECIDED`); E §7.
//! Twin: engine/tools/refcore/eval2.py (`mj_beta_S`, `m_se_quantile`).
//! Invariants: every interval holds the true value; a figure is given only where both its ends
//! round to it; a halfway point is told apart up to [`MOST_EXACT`] samples (pick P12).
//!
//! N samples, the m-th of them the quantile, a = m − 1, b = N − m. Step i's weight W is the
//! integral of the density of Beta(m, N − m + 1), f ∝ x^a·(1 − x)^b, from (i − 1)/N to i/N.
//! About the step's middle, with u = 2i − 1, v = 2(N − i) + 1 and t from −1 to 1 across it, f is
//! its middle's times g(t) = (1 + t/u)^a·(1 − t/v)^b, a polynomial of degree N − 1. So W is in
//! proportion to w = p·S: p the middle's density over step m's, S the mean of g. A number is a
//! [`Ball`], in units of 2^−P:
//!
//! - B1: the n-th coefficient of g, c(n), is at most Lⁿ/n! in size, L = a/u + b/v, as
//!   e^(at/u)·e^(bt/v) bounds g coefficient by coefficient;
//! - B2: where n + 1 ≥ 2L the terms from n on add up to at most 2·Lⁿ/n!, in S, g(1) and g(−1),
//!   each bound being at most half the one before;
//! - B3: uv(n + 1)·c(n + 1) = (av − bu − (v − u)n)·c(n) − (N − n)·c(n − 1), so a rounding passes
//!   on by the sizes of those factors, and the one floor adds less than 1;
//! - B4, B5: a product's and a quotient's radius, at [`Ball::times`] and [`Ball::over`];
//! - B6: going up, the next step's p is this one's × its g(1) / the next one's g(−1), both being
//!   f at the shared edge, inside 0 to 1; going down, with the signs changed over;
//! - B7: ln f is concave, so the ratio of two steps' weights falls outward, and the weights past
//!   one of w after one of w′ add up to at most w²/(w′ − w), and to at most w each;
//! - B8: with y = (x − x(m))/Y, Y the largest |x − x(m)|, the variance is A₂/T − (A₁/T)², T, A₁
//!   and A₂ the sums of w, wy and wy²; a weight left out adds 0 to its bound to T and A₂, and to
//!   A₁ with the sign of its side; the variance rises in A₂/T and falls in |A₁/T|;
//! - B9: the error Y·√V rounds to k steps of 1e-6 where (2k − 1)² < 4·10^12·Y²·V < (2k + 1)² at
//!   both ends of V; under k = 0 there is no edge.
//!
//! For given samples every radius is some units, whatever P, so an error off every halfway
//! point is told at some P.

use super::big::{Big, BigRat, Side};
use super::quantile::less;
use super::rational::{Num, NumError};
use super::real::CAP_BITS;
use super::series::MOST_WORK;
use super::stats::{in_steps, root};
use core::cmp::Ordering;

/// The 32-bit words of the first scale tried, 128 bits; each next one has twice as many.
const FIRST_WORDS: u32 = 4;
/// The words from which the exact twin answers for what isn't told yet: 512 bits.
const EXACT_WORDS: u32 = 16;
/// The words of the finest scale: [`CAP_BITS`].
const MOST_WORDS: u32 = 2_048;
/// The most samples the exact twin takes, as its numbers grow to N^N. A tie of more is
/// undecided (pick P12).
const MOST_EXACT: usize = 256;

/// The rank m = ⌈`level` × `count`⌉ of the sample a quantile over paths is. L §5.16.
///
/// # Errors
///
/// `NumError::Invariant` for no samples and for a level of 0 or less or above 1: the caller
/// refuses the one before (`RUN-EMPTY`) and the other (`RUN-DOMAIN`).
pub fn rank(level: &Num, count: usize) -> Result<usize, NumError> {
    let level = level.to_big();
    let all = Big::from_u128(u128::try_from(count).map_err(|_| NumError::Invariant)?);
    let place = level
        .numer()
        .mul(&all)?
        .div_to(level.denom(), Side::Above)?;
    let place = place.to_u64().and_then(|m| usize::try_from(m).ok());
    place
        .filter(|m| (1..=count).contains(m))
        .ok_or(NumError::Invariant)
}

/// The standard error of the quantile that is the `rank`-th of the `sorted` samples, to 1e-6:
/// √(Σ W·x² − (Σ W·x)²), each sample x with its own step's weight W; none for one sample. L §5.16.
///
/// # Errors
///
/// `NumError::Undecided` for an error that no scale tells from a halfway point, among more than
/// 256 samples, or whose next scale would take longer than a call may; `NumError::Invariant`
/// for samples that aren't sorted or a rank outside them.
pub fn quantile_error(sorted: &[Num], rank: usize) -> Result<Option<Num>, NumError> {
    error_of(sorted, rank, MOST_EXACT)
}

/// [`quantile_error`], the exact twin answering for up to `most_exact` samples. L §5.16, §7.3.
fn error_of(sorted: &[Num], rank: usize, most_exact: usize) -> Result<Option<Num>, NumError> {
    let samples = Samples::of(sorted, rank)?;
    if sorted.len() == 1 {
        return Ok(None);
    }
    if samples.farthest.numer().is_zero() {
        return Ok(Some(Num::zero()));
    }
    let order = Order::of(sorted.len(), rank)?;
    let mut words = FIRST_WORDS;
    let mut done = 0_u64;
    loop {
        let look = order.variance(&samples, words)?;
        if let Some((low, high)) = &look.ends
            && let Some(steps) = steps_between((low, high), &samples.farthest, words)?
        {
            return in_steps(&steps).map(Some);
        }
        if words >= EXACT_WORDS && sorted.len() <= most_exact {
            return order.exactly(&samples).map(Some);
        }
        words = words.checked_mul(2).ok_or(NumError::Invariant)?;
        done = work_with(done, look.terms, words).ok_or(NumError::Undecided)?;
        if words > MOST_WORDS || done > MOST_WORK {
            return Err(NumError::Undecided);
        }
    }
}

/// `done` and the work of a look at a scale of `words` words, in units of about 10 ns, told from
/// the terms the look at half of it took. Twice the bits take 2.1 to 2.3 times the terms, and
/// a term 80 units and 0.8 for each word (1 000 samples, 4 to 256 words), so with 2.5 times the
/// terms it is 200 + 2 × `words` for each. L §7.3 (as [`MOST_WORK`]).
fn work_with(done: u64, terms: u64, words: u32) -> Option<u64> {
    let each = u64::from(words).checked_mul(2)?.checked_add(200)?;
    done.checked_add(terms.checked_mul(each)?)
}

/// The samples, about the one the quantile is. L §5.16.
struct Samples<'a> {
    /// All of them, in order.
    sorted: &'a [Num],
    /// Those before the quantile's own.
    below: &'a [Num],
    /// Those after it.
    above: &'a [Num],
    /// The quantile's own, x(m).
    middle: BigRat,
    /// Y: the largest distance of one from it.
    farthest: BigRat,
}

impl Samples<'_> {
    /// The samples about the `rank`-th. L §5.16.
    fn of(sorted: &[Num], rank: usize) -> Result<Samples<'_>, NumError> {
        let before = rank.checked_sub(1).ok_or(NumError::Invariant)?;
        let (below, rest) = sorted.split_at_checked(before).ok_or(NumError::Invariant)?;
        let (middle, above) = rest.split_first().ok_or(NumError::Invariant)?;
        for (x, next) in sorted.iter().zip(sorted.iter().skip(1)) {
            if x.compare(next)? == Ordering::Greater {
                return Err(NumError::Invariant);
            }
        }
        let middle = middle.to_big();
        let mut farthest = BigRat::integer(Big::zero());
        if let Some(first) = below.first() {
            farthest = less(&middle, &first.to_big())?;
        }
        if let Some(last) = above.last() {
            let up = less(&last.to_big(), &middle)?;
            if up.compare(&farthest)? == Ordering::Greater {
                farthest = up;
            }
        }
        Ok(Samples {
            sorted,
            below,
            above,
            middle,
            farthest,
        })
    }

    /// y = (x − x(m))/Y, from −1 to 1. L §5.16.
    fn placed(&self, x: &Num, words: u32) -> Result<Ball, NumError> {
        let away = less(&x.to_big(), &self.middle)?;
        let top = away.numer().mul(self.farthest.denom())?.raise(words)?;
        let under = away.denom().mul(self.farthest.numer())?;
        Ok(Ball {
            at: top.div_floor(&under)?,
            off: unit(),
        })
    }
}

/// A number held to within `off` of `at`, both in units of 2^−(32 × words). L §7.3.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Ball {
    /// The middle.
    at: Big,
    /// The radius.
    off: Big,
}

impl Ball {
    /// A whole number of units, exactly. L §7.3.
    fn exact(at: Big) -> Ball {
        Ball {
            at,
            off: Big::zero(),
        }
    }

    /// x·y, by B4: (x + δ)(y + ε) is off by |x|ε + |y|δ + δε, and the floor by less than 1.
    /// L §7.3.
    fn times(&self, o: &Ball, words: u32) -> Result<Ball, NumError> {
        let of_one = self.at.abs().mul(&o.off)?;
        let of_other = o.at.abs().mul(&self.off)?;
        let off = of_one.add(&of_other)?.add(&self.off.mul(&o.off)?)?;
        Ok(Ball {
            at: self.at.mul(&o.at)?.lower(words, Side::Below)?,
            off: off.lower(words, Side::Above)?.add(&unit())?,
        })
    }

    /// x/y, by B5; none where y may be 0. X/Y − x/y = (X − x)/Y + (x/y)·(y − Y)/Y with
    /// Y ≥ y − ε, and |x/y| ≤ |q| + 1 for the floor q. L §7.3.
    fn over(&self, o: &Ball, words: u32) -> Result<Option<Ball>, NumError> {
        let least = o.at.sub(&o.off)?;
        if !is_positive(&least) {
            return Ok(None);
        }
        let at = self.at.raise(words)?.div_floor(&o.at)?;
        let of_other = at.abs().add(&unit())?.mul(&o.off)?;
        let off = self.off.raise(words)?.add(&of_other)?;
        let off = off.div_to(&least, Side::Above)?.add(&unit())?;
        Ok(Some(Ball { at, off }))
    }

    /// The sum of the two. L §7.3.
    fn plus(&self, o: &Ball) -> Result<Ball, NumError> {
        Ok(Ball {
            at: self.at.add(&o.at)?,
            off: self.off.add(&o.off)?,
        })
    }

    /// Its two ends. L §7.3.
    fn ends(&self) -> Result<(Big, Big), NumError> {
        Ok((self.at.sub(&self.off)?, self.at.add(&self.off)?))
    }
}

/// What g is over one step, in balls. L §5.16.
struct Step {
    /// S, its mean.
    mean: Ball,
    /// g(−1), at the step's low edge.
    start: Ball,
    /// g(1), at its high edge.
    end: Ball,
    /// The terms its series took.
    terms: u64,
}

/// The steps on one side of step m, outward.
struct Outward {
    /// The weights kept.
    kept: Vec<Ball>,
    /// What the ones past them add up to at most; none where a divisor may be 0.
    rest: Option<Big>,
    /// The terms they took.
    terms: u64,
}

/// What one scale tells of the variance. L §5.16.
struct Look {
    /// V's ends in units, none where a divisor may be 0.
    ends: Option<(Big, Big)>,
    /// The terms it took.
    terms: u64,
}

/// Which way from step m.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    /// To step N.
    Up,
    /// To step 1.
    Down,
}

/// The place of the quantile's sample among all of them.
struct Order {
    /// N.
    count: i128,
    /// m.
    rank: i128,
}

impl Order {
    /// The `rank`-th of `count`. L §5.16.
    fn of(count: usize, rank: usize) -> Result<Order, NumError> {
        let (Ok(count), Ok(rank)) = (i128::try_from(count), i128::try_from(rank)) else {
            return Err(NumError::Invariant);
        };
        Ok(Order { count, rank })
    }

    /// g over step `i`, by its series: B1 to B3. L §5.16.
    fn step(&self, i: i128, words: u32) -> Result<Step, NumError> {
        let u = minus(product(&[2, i])?, 1)?;
        let v = sum(product(&[2, minus(self.count, i)?])?, 1)?;
        let av = product(&[minus(self.rank, 1)?, v])?;
        let bu = product(&[minus(self.count, self.rank)?, u])?;
        let (uv, widens) = (product(&[u, v])?, minus(v, u)?);
        let (tilt, reach) = (minus(av, bu)?, sum(av, bu)?);
        let last = minus(self.count, 1)?;
        let one = unit().raise(words)?;
        let mut before = Ball::exact(Big::zero());
        let mut now = Ball::exact(one.clone());
        let (mut mean, mut start, mut end) = (now.clone(), now.clone(), now.clone());
        // 2^P·Lⁿ/n!, rounded up
        let mut most = one;
        let (mut n, mut terms) = (0, 0_u64);
        let rest = loop {
            if n >= last {
                break Big::zero();
            }
            let next = sum(n, 1)?;
            let under = Big::from_i128(product(&[next, uv])?);
            let of_now = Big::from_i128(minus(tilt, product(&[widens, n])?)?);
            let of_before = Big::from_i128(minus(self.count, n)?);
            let top = now.at.mul(&of_now)?.sub(&before.at.mul(&of_before)?)?;
            let off = now.off.mul(&of_now.abs())?;
            let off = off.add(&before.off.mul(&of_before)?)?;
            let coefficient = Ball {
                at: top.div_floor(&under)?,
                off: off.div_to(&under, Side::Above)?.add(&unit())?,
            };
            before = now;
            now = coefficient;
            n = next;
            terms = terms.checked_add(1).ok_or(NumError::Invariant)?;
            most = most
                .mul(&Big::from_i128(reach))?
                .div_to(&under, Side::Above)?;
            let halves = product(&[sum(n, 1)?, uv])? >= product(&[2, reach])?;
            if halves && most.order(&unit()) != Ordering::Greater {
                break Big::from_u128(2);
            }
            end = end.plus(&now)?;
            if n & 1 == 1 {
                let falls = Ball {
                    at: now.at.neg()?,
                    off: now.off.clone(),
                };
                start = start.plus(&falls)?;
            } else {
                start = start.plus(&now)?;
                let by = Big::from_i128(sum(n, 1)?);
                let part = Ball {
                    at: now.at.div_floor(&by)?,
                    off: now.off.div_to(&by, Side::Above)?.add(&unit())?,
                };
                mean = mean.plus(&part)?;
            }
        };
        let left_out = Ball {
            at: Big::zero(),
            off: rest,
        };
        Ok(Step {
            mean: mean.plus(&left_out)?,
            start: start.plus(&left_out)?,
            end: end.plus(&left_out)?,
            terms,
        })
    }

    /// The weights from step m's `middle` outward, to the first under 2^(−3P/4) or the last
    /// step, by B6 and B7. L §5.16.
    fn outward(&self, way: Way, middle: &Step, words: u32) -> Result<Outward, NumError> {
        // 2^(−3P/4) is 2^(P/4) units
        let little = unit().raise(words.checked_div(4).ok_or(NumError::Invariant)?)?;
        let mut out = Outward {
            kept: Vec::new(),
            rest: Some(Big::zero()),
            terms: 0,
        };
        let mut density = Ball::exact(unit().raise(words)?);
        let mut weight = middle.mean.clone();
        let mut shared = match way {
            Way::Up => middle.end.clone(),
            Way::Down => middle.start.clone(),
        };
        let mut i = self.rank;
        loop {
            i = match way {
                Way::Up => sum(i, 1)?,
                Way::Down => minus(i, 1)?,
            };
            if i < 1 || i > self.count {
                return Ok(out);
            }
            let step = self.step(i, words)?;
            out.terms = plus_terms(out.terms, step.terms)?;
            let (near, far) = match way {
                Way::Up => (&step.start, &step.end),
                Way::Down => (&step.end, &step.start),
            };
            let Some(next) = density.times(&shared, words)?.over(near, words)? else {
                out.rest = None;
                return Ok(out);
            };
            density = next;
            let (least, _) = weight.ends()?;
            weight = density.times(&step.mean, words)?;
            let (_, most) = weight.ends()?;
            shared = far.clone();
            out.kept.push(weight.clone());
            let falls = least.sub(&most)?;
            if most.order(&little) != Ordering::Greater && is_positive(&falls) {
                let left = match way {
                    Way::Up => minus(self.count, i)?,
                    Way::Down => minus(i, 1)?,
                };
                let each = most.mul(&Big::from_i128(left))?;
                let all = most.mul(&most)?.div_to(&falls, Side::Above)?;
                out.rest = Some(lesser(each, all));
                return Ok(out);
            }
        }
    }

    /// V = C₂ − C₁² in units of Y², between two ends: B8. L §5.16.
    fn variance(&self, samples: &Samples<'_>, words: u32) -> Result<Look, NumError> {
        let middle = self.step(self.rank, words)?;
        let up = self.outward(Way::Up, &middle, words)?;
        let down = self.outward(Way::Down, &middle, words)?;
        let terms = plus_terms(plus_terms(middle.terms, up.terms)?, down.terms)?;
        let (Some(up_rest), Some(down_rest)) = (&up.rest, &down.rest) else {
            return Ok(Look { ends: None, terms });
        };
        let mut all = middle.mean;
        let mut first = Ball::exact(Big::zero());
        let mut second = Ball::exact(Big::zero());
        let above = up.kept.iter().zip(samples.above);
        let below = down.kept.iter().zip(samples.below.iter().rev());
        for (weight, x) in above.chain(below) {
            let y = samples.placed(x, words)?;
            let once = weight.times(&y, words)?;
            all = all.plus(weight)?;
            second = second.plus(&once.times(&y, words)?)?;
            first = first.plus(&once)?;
        }
        let rest = up_rest.add(down_rest)?;
        let (all_low, all_high) = all.ends()?;
        let (first_low, first_high) = first.ends()?;
        let (second_low, second_high) = second.ends()?;
        if !is_positive(&all_low) {
            return Ok(Look { ends: None, terms });
        }
        let all_high = all_high.add(&rest)?;
        let first_low = first_low.sub(down_rest)?;
        let first_high = first_high.add(up_rest)?;
        let second_low = greater(second_low, Big::zero());
        let second_high = second_high.add(&rest)?;
        // |A₁| at most and at least
        let far = greater(first_low.neg()?, first_high.clone());
        let near = greater(greater(first_low, first_high.neg()?), Big::zero());
        let far = far.raise(words)?.div_to(&all_low, Side::Above)?;
        let near = near.raise(words)?.div_floor(&all_high)?;
        let low = second_low.raise(words)?.div_floor(&all_high)?;
        let high = second_high.raise(words)?.div_to(&all_low, Side::Above)?;
        let low = low.sub(&far.mul(&far)?.lower(words, Side::Above)?)?;
        let high = high.sub(&near.mul(&near)?.lower(words, Side::Below)?)?;
        Ok(Look {
            ends: Some((greater(low, Big::zero()), high)),
            terms,
        })
    }

    /// The weights W × N^N, whole numbers: the exact twin. L §5.16.
    ///
    /// N^N·I(i/N) = Σ (−1)^(k−m)·C(N, k)·C(k − 1, m − 1)·i^k·N^(N−k) over k from m to N.
    fn whole_weights(&self) -> Result<Vec<Big>, NumError> {
        let all = Big::from_i128(self.count);
        let mut binomials = unit();
        for j in 1..=self.rank {
            let ways = Big::from_i128(sum(minus(self.count, j)?, 1)?);
            binomials = binomials.mul(&ways)?.div_exact(&Big::from_i128(j))?;
        }
        // C(N, k)·C(k − 1, m − 1) with its sign, for each k
        let mut row = Vec::new();
        for k in self.rank..=self.count {
            row.push(binomials.clone());
            let top = product(&[minus(k, self.count)?, k])?;
            let under = product(&[sum(k, 1)?, sum(minus(k, self.rank)?, 1)?])?;
            let up = binomials.mul(&Big::from_i128(top))?;
            binomials = up.div_exact(&Big::from_i128(under))?;
        }
        let mut power = unit();
        for of in row.iter_mut().rev() {
            *of = of.mul(&power)?;
            power = power.mul(&all)?;
        }
        let lowest = u32::try_from(self.rank).map_err(|_| NumError::Invariant)?;
        let mut out = Vec::new();
        let mut before = Big::zero();
        for i in 1..=self.count {
            let i = Big::from_i128(i);
            let mut up_to = Big::zero();
            for of in row.iter().rev() {
                up_to = up_to.mul(&i)?.add(of)?;
            }
            let up_to = up_to.mul(&i.power(lowest)?)?;
            out.push(up_to.sub(&before)?);
            before = up_to;
        }
        Ok(out)
    }

    /// The standard error from the exact weights, a tie to the even step. L §5.16, §7.3.
    ///
    /// # Errors
    ///
    /// [`root`]'s.
    fn exactly(&self, samples: &Samples<'_>) -> Result<Num, NumError> {
        let zero = || BigRat::integer(Big::zero());
        let (mut first, mut second) = (zero(), zero());
        let mut all = Big::zero();
        for (weight, x) in self.whole_weights()?.into_iter().zip(samples.sorted) {
            let y = less(&x.to_big(), &samples.middle)?;
            all = all.add(&weight)?;
            let once = y.mul(&BigRat::integer(weight))?;
            second = second.add(&once.mul(&y)?)?;
            first = first.add(&once)?;
        }
        let spread = second.mul(&BigRat::integer(all.clone()))?;
        let spread = less(&spread, &first.mul(&first)?)?;
        let under = spread.denom().mul(&all.mul(&all)?)?;
        root(spread.numer(), &under, CAP_BITS)
    }
}

/// The k with k steps of 1e-6 nearest Y·√V for every V between the two ends, in units: B9;
/// none where they don't agree. L §7.3.
fn steps_between(
    (low, high): (&Big, &Big),
    farthest: &BigRat,
    words: u32,
) -> Result<Option<Big>, NumError> {
    let two = Big::from_u128(2);
    // 4·10^12·Y², the square of the error in halves of a step
    let halves = farthest.numer().mul(&Big::from_u128(2_000_000))?;
    let by = halves.mul(&halves)?;
    let under = farthest.denom().mul(farthest.denom())?.raise(words)?;
    let (low, high) = (low.mul(&by)?, high.mul(&by)?);
    let k = low.div_floor(&under)?.iroot(2)?.add(&unit())?;
    let k = k.div_floor(&two)?;
    let under_it = k.mul(&two)?.sub(&unit())?;
    let over_it = under_it.add(&two)?;
    let square = |edge: &Big| edge.mul(edge)?.mul(&under);
    let is_over = k.is_zero() || square(&under_it)?.order(&low) == Ordering::Less;
    let is_under = high.order(&square(&over_it)?) == Ordering::Less;
    Ok((is_over && is_under).then_some(k))
}

/// One unit of a ball. L §7.3.
fn unit() -> Big {
    Big::from_u128(1)
}

/// Whether v is above 0. L §7.3.
fn is_positive(v: &Big) -> bool {
    !v.is_zero() && !v.is_negative()
}

/// The lesser of the two. L §7.3.
fn lesser(a: Big, b: Big) -> Big {
    if a.order(&b) == Ordering::Greater {
        b
    } else {
        a
    }
}

/// The greater of the two. L §7.3.
fn greater(a: Big, b: Big) -> Big {
    if a.order(&b) == Ordering::Less { b } else { a }
}

/// The sum of two counts of terms. L §7.3 (as [`MOST_WORK`]).
fn plus_terms(a: u64, b: u64) -> Result<u64, NumError> {
    a.checked_add(b).ok_or(NumError::Invariant)
}

/// The product of a step's whole numbers, each at most a few times the count. L §5.16.
fn product(parts: &[i128]) -> Result<i128, NumError> {
    let all = parts.iter().try_fold(1_i128, |p, x| p.checked_mul(*x));
    all.ok_or(NumError::Invariant)
}

/// a + b, of a step's whole numbers. L §5.16.
fn sum(a: i128, b: i128) -> Result<i128, NumError> {
    a.checked_add(b).ok_or(NumError::Invariant)
}

/// a − b, of a step's whole numbers. L §5.16.
fn minus(a: i128, b: i128) -> Result<i128, NumError> {
    a.checked_sub(b).ok_or(NumError::Invariant)
}

#[cfg(test)]
mod tests {
    use super::{
        Ball, FIRST_WORDS, MOST_EXACT, Order, Samples, error_of, quantile_error, rank, work_with,
    };
    use crate::num::big::{Big, BigRat};
    use crate::num::rational::{Num, NumError};
    use core::cmp::Ordering;

    fn rat(n: i128, d: i128) -> BigRat {
        BigRat::new(&Big::from_i128(n), &Big::from_i128(d)).expect("a fraction")
    }

    fn num(v: BigRat) -> Num {
        Num::from_big(v).expect("a number")
    }

    /// Whole samples over `d`.
    fn over(d: i128, all: &[i128]) -> Vec<Num> {
        all.iter().map(|n| num(rat(*n, d))).collect()
    }

    /// i²/100 for i from 1 to `count`.
    fn squares(count: i128) -> Vec<Num> {
        let square = |i: i128| i.checked_mul(i).expect("a square");
        (1..=count).map(|i| num(rat(square(i), 100))).collect()
    }

    /// A printed error, as its text.
    fn text(sorted: &[Num], place: usize) -> String {
        match quantile_error(sorted, place) {
            Ok(Some(v)) => v.to_text().expect("a text"),
            Ok(None) => "none".to_owned(),
            Err(e) => format!("{e:?}"),
        }
    }

    /// The next of a fixed run of numbers under `most`.
    fn next(state: &mut u64, most: u64) -> i128 {
        for (left, by) in [(true, 13), (false, 7), (true, 17)] {
            let moved = if left {
                state.checked_shl(by)
            } else {
                state.checked_shr(by)
            };
            *state ^= moved.expect("a shift");
        }
        state.checked_rem(most).expect("a rest").into()
    }

    #[test]
    fn a_quantile_s_error_by_other_means() {
        // small ones by fractions, as refcore works them out
        assert_eq!(text(&over(1, &[0, 1]), 1), "0.433013", "√3/4");
        assert_eq!(text(&over(1, &[0, 1]), 2), "0.433013", "the other rank");
        assert_eq!(text(&over(1, &[0, 1, 5]), 2), "1.949992", "three");
        let mixed = [rat(1, 3), rat(1, 2), rat(5, 7), rat(9, 1)].map(num);
        assert_eq!(text(&mixed, 3), "3.688647", "fractions");
        // 300 and 600 with every weight a difference of binomial sums to 12 000 bits
        let squares_300 = squares(300);
        assert_eq!(text(&squares_300, 150), "25.93103", "the median of 300");
        assert_eq!(text(&squares_300, 3), "0.161782", "at 1 %");
        assert_eq!(text(&squares_300, 300), "5.6859", "the greatest");
        assert_eq!(text(&squares(600), 570), "61.60395", "95 % of 600");
        // the largest runs against sums in doubles
        assert_eq!(
            text(&squares(10_000), 9_500),
            "4 144.043753",
            "95 % of 10 000"
        );
        assert_eq!(text(&squares(1_000), 500), "158.022083", "the median");
        let most = squares(100_000);
        assert_eq!(text(&most, 50_000), "158 112.960721", "that of 100 000");
        assert_eq!(text(&most, 99_900), "20 077.193421", "99.9 % of 100 000");
        assert_eq!(text(&most, 100_000), "1 918.962688", "the greatest");
        assert_eq!(text(&most, 1), "0.054335", "the least");
    }

    #[test]
    fn what_needs_no_weights() {
        assert_eq!(text(&over(1, &[7]), 1), "none", "one sample");
        assert_eq!(text(&over(3, &[2, 2, 2]), 2), "0", "all alike");
        assert_eq!(text(&over(1, &[1, 2, 1]), 2), "Invariant", "not sorted");
        assert_eq!(text(&over(1, &[1, 2]), 0), "Invariant", "rank 0");
        assert_eq!(text(&over(1, &[1, 2]), 3), "Invariant", "past the last");
        assert_eq!(text(&[], 1), "Invariant", "no samples");
    }

    #[test]
    fn the_intervals_agree_with_the_exact_twin() {
        let mut state = 0x5EED_2026_1224;
        for count in (2..40).chain([64, 90]) {
            for turn in 0..4_usize {
                let most = [3, 1_000, 1_000_000, 50]
                    .get(turn)
                    .copied()
                    .expect("a kind");
                let mut last_one = 0_i128;
                let mut all = Vec::new();
                for _ in 0..count {
                    let by = next(&mut state, most);
                    last_one = last_one.checked_add(by).expect("small");
                    all.push(last_one);
                }
                if let (3, Some(last)) = (turn, all.last_mut()) {
                    // one far out, where the weights are left out
                    *last = 1_000_000_000_000;
                }
                let sorted = over(7, &all);
                let place = usize::try_from(next(&mut state, count)).expect("small");
                let place = place.checked_add(1).expect("a rank");
                let samples = Samples::of(&sorted, place).expect("sorted");
                let order = Order::of(sorted.len(), place).expect("an order");
                let twin = order.exactly(&samples).expect("the twin");
                let got = quantile_error(&sorted, place).expect("an error");
                assert_eq!(got, Some(twin), "{place} of {count}: {all:?}");
            }
        }
    }

    #[test]
    fn every_weight_is_inside_its_ball() {
        // w_i / w_m against W_i / W_m, both ways about, and what a side leaves out
        for (count, place) in [
            (2, 1),
            (9, 1),
            (9, 5),
            (9, 9),
            (60, 20),
            (120, 3),
            (120, 119),
        ] {
            let order = Order::of(count, place).expect("an order");
            let whole = order.whole_weights().expect("the twin");
            let total = whole.iter().try_fold(Big::zero(), |sum, w| sum.add(w));
            let power = u32::try_from(count).expect("small");
            let all = Big::pow(u64::from(power), power);
            assert_eq!(total, all, "the weights of {count} add up to 1");
            let middle = order.step(order.rank, FIRST_WORDS).expect("a step");
            let before = place.checked_sub(1).expect("a rank");
            let (below, others) = whole.split_at_checked(before).expect("inside");
            let (middle_one, above) = others.split_first().expect("its own");
            let own = BigRat::integer(middle_one.clone()).recip().expect("not 0");
            let one = Big::from_u128(1).raise(FIRST_WORDS).expect("a unit");
            let mean = |at: &Big| BigRat::new(at, &one).expect("a number");
            let sides = [
                (super::Way::Up, above.iter().collect::<Vec<_>>()),
                (super::Way::Down, below.iter().rev().collect()),
            ];
            for (way, true_ones) in sides {
                let side = order.outward(way, &middle, FIRST_WORDS).expect("a side");
                let rest = side.rest.expect("no divisor is 0");
                let (low, high) = middle.mean.ends().expect("ends");
                // W_i / W_m × S_m is w_i, S_m between its own two ends
                let shown = |w: &Big, s: &Big| {
                    let part = BigRat::integer(w.clone()).mul(&own).expect("a part");
                    part.mul(&mean(s)).expect("a weight")
                };
                for (ball, w) in side.kept.iter().zip(&true_ones) {
                    let (least, most) = ball.ends().expect("ends");
                    let under = mean(&least).compare(&shown(w, &high));
                    let over = mean(&most).compare(&shown(w, &low));
                    assert_ne!(under, Ok(Ordering::Greater), "{place} of {count}, {way:?}");
                    assert_ne!(over, Ok(Ordering::Less), "{place} of {count}, {way:?}");
                }
                let mut left = Big::zero();
                for w in true_ones.iter().skip(side.kept.len()) {
                    left = left.add(w).expect("a sum");
                }
                let bound = mean(&rest).compare(&shown(&left, &low));
                assert_ne!(bound, Ok(Ordering::Less), "{place} of {count}: left out");
            }
        }
    }

    /// Samples whose error is exactly (k + ½) steps, moved by `off`: whole ones with a variance
    /// (`top` / N^N)², scaled.
    fn planted(ys: &[i128], top: i128, halves: &BigRat) -> Vec<Num> {
        let count = u32::try_from(ys.len()).expect("small");
        let whole = BigRat::integer(Big::pow(u64::from(count), count).expect("N^N"));
        let by = whole.mul(&rat(1, top)).expect("over the root");
        let by = by
            .mul(halves)
            .and_then(|v| v.mul(&rat(1, 2_000_000)))
            .expect("a scale");
        ys.iter()
            .map(|y| num(by.mul(&rat(*y, 1)).expect("scaled")))
            .collect()
    }

    #[test]
    fn a_tie_goes_to_the_even_step_where_it_can_be_told() {
        let squares: [(&[i128], usize, i128); 4] = [
            (&[0, 13, 36, 39], 1, 2_480),
            (&[0, 13, 39, 42], 3, 3_552),
            (&[0, 17, 23, 42, 43], 2, 36_850),
            (&[0, 12, 41, 45], 4, 2_080),
        ];
        // the halves of a step an error is, the even step and those beside
        let ties = [
            (1, ["0", "0", "0.000001"]),
            (3, ["0.000001", "0.000002", "0.000002"]),
            (5, ["0.000002", "0.000002", "0.000003"]),
            (2_000_001, ["1", "1", "1.000001"]),
        ];
        let little = rat(1, 10).power(60).expect("10^-60");
        for (ys, place, top) in squares {
            for (halves, [under, even, over]) in ties {
                let at = rat(halves, 1);
                let tie = planted(ys, top, &at);
                assert_eq!(text(&tie, place), even, "{halves} halves of {ys:?}");
                let refused = error_of(&tie, place, 0);
                assert_eq!(refused, Err(NumError::Undecided), "with no twin");
                let beside = [
                    (under, at.add(&little.neg().expect("-")).expect("under")),
                    (over, at.add(&little).expect("over")),
                ];
                for (expected, off) in beside {
                    let samples = planted(ys, top, &off);
                    assert_eq!(text(&samples, place), expected, "beside {at:?} of {ys:?}");
                    // 10^−60 is told by the intervals too
                    let alone = error_of(&samples, place, 0)
                        .expect("told")
                        .expect("an error");
                    assert_eq!(alone.to_text().expect("a text"), expected, "alone");
                }
            }
        }
    }

    #[test]
    fn a_quantile_s_rank() {
        let at = |n, d, count| rank(&num(rat(n, d)), count);
        assert_eq!(at(1, 2, 4), Ok(2), "half of 4");
        assert_eq!(at(1, 2, 5), Ok(3), "half of 5, up");
        assert_eq!(at(1, 1, 5), Ok(5), "all");
        assert_eq!(at(1, 1_000_000, 5), Ok(1), "the least");
        assert_eq!(at(0, 1, 5), Err(NumError::Invariant), "level 0");
        assert_eq!(at(6, 5, 5), Err(NumError::Invariant), "past 1");
        assert_eq!(at(1, 2, 0), Err(NumError::Invariant), "no samples");
    }

    #[test]
    fn a_ball_holds_what_it_is_made_of() {
        // 3 ± 1/2 and 2 ± 1/4 in units of 2^-32
        let half = Big::from_u128(1 << 31);
        let quarter = Big::from_u128(1 << 30);
        let x = Ball {
            at: Big::from_u128(3 << 32),
            off: half,
        };
        let y = Ball {
            at: Big::from_u128(2 << 32),
            off: quarter,
        };
        let ends = |ball: &Ball| {
            let (low, high) = ball.ends().expect("ends");
            (
                low.to_i128().expect("small"),
                high.to_i128().expect("small"),
            )
        };
        // 5/2·7/4 = 4.375 to 7/2·9/4 = 7.875; the radius 1.875 goes both ways, and a unit
        let product = x.times(&y, 1).expect("a product");
        assert_eq!(
            ends(&product),
            ((33 << 29) - 1, (63 << 29) + 1),
            "the product"
        );
        // 10/9 to 2
        let quotient = x.over(&y, 1).expect("a quotient").expect("no 0");
        let (low, high) = ends(&quotient);
        let ninth = (10_i128 << 32).checked_div_euclid(9).expect("a ninth");
        assert!(
            low <= ninth && high >= (2 << 32),
            "the quotient: {low} to {high}"
        );
        let wide = Ball {
            at: Big::from_u128(1),
            off: Big::from_u128(1),
        };
        assert_eq!(x.over(&wide, 1), Ok(None), "a divisor that may be 0");
    }

    #[test]
    fn the_scales_end_in_time() {
        // 100 000 samples at the median take 127 715 terms at 128 bits
        assert_eq!(work_with(5, 127_715, 8), Some(27_586_445), "at 256 bits");
        assert!(
            work_with(0, 1_000_000, 64) < Some(1_000_000_000),
            "under the limit"
        );
        assert!(work_with(0, 3_100_000, 64) > Some(1_000_000_000), "over it");
        assert_eq!(work_with(0, u64::MAX, 8), None, "past 64 bits");
        assert_eq!(MOST_EXACT, 256, "pick P12's bound");
    }
}
