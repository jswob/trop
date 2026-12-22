//! `exp`, `ln`, π and the rising series of Φ and the gamma as enclosures: each a truncated
//! series with its tail's bound added.
//! Spec: L §7.3 (`exp(x)`, `ln(x)`, `pow(x, q)`, `cdf`, `pdf` and `pmf`, decided by interval
//! arithmetic).
//! Twin: engine/tools/refcore/reals.py (`exp_q`, `ln_q`, `ln2`, `pi`, `Phi_q`, `lower_P_q`).
//! Invariants: the enclosure given holds the true value at every scale; each series checks its
//! argument against the bound its tail needs, and adds at most a number of terms fixed before
//! the first (the scale's bits; [`rising`]'s its argument's too), both else
//! `ENGINE-INVARIANT`.
//!
//! The scale a function works at (its "guard" bits past those asked for) decides only how
//! narrow the enclosure is. "A unit" is 2^−V at the working scale V.

use super::NumError;
use super::big::{Big, BigRat, Side};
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

/// e^y for every y that `y` holds, between two ends about 2^−`bits` apart where y's own are
/// at most 2^−(`bits` + 1 + the bits of e^y before the point).
///
/// - Where y ≤ −V, V the scale, no series: 0 < e^y < 2^−V, a value under a unit.
/// - Where y may be on either side of 0, e^y lies between its values at the two ends, since it
///   grows with y.
/// - Else [`exp`], y halved until |y| / 2^s ≤ 2^−√V, with the guard bits its width needs.
///
/// L §7.3.
pub(super) fn power_of(y: &Enclosure, bits: u32) -> Result<Enclosure, NumError> {
    let (floor, ceil) = y.whole_numbers()?;
    let words = words_for(bits)?;
    let least = Big::from_i128(i128::from(bits_of(words)?)).neg()?;
    if ceil.order(&least) != Ordering::Greater {
        return Ok(Enclosure::under_a_unit(words));
    }
    let own = bits_before_point(&ceil)?;
    let farthest = whole(&floor.abs())?.max(whole(&ceil.abs())?);
    let halvings = total(&[length(farthest)?, total(&[bits, own])?.isqrt(), 1])?;
    let working = total(&[bits, own, halvings, length(bits.into())?, 2])?;
    let y = y.rescale(words_for(working)?)?;
    if y.straddles() {
        let (low, high) = y.ends();
        return exp(&low, halvings)?.up_to(&exp(&high, halvings)?);
    }
    exp(&y, halvings)
}

/// The bits of e^y before the point for a y of at most `ceil`: 3/2 × `ceil` rounded up, since
/// log₂ e < 3/2; none below 0. L §7.3.
pub(super) fn bits_before_point(ceil: &Big) -> Result<u32, NumError> {
    if ceil.is_negative() {
        return Ok(0);
    }
    let half = whole(ceil)?
        .checked_add(1)
        .and_then(|up| up.checked_div_euclid(2))
        .ok_or(NumError::Invariant)?;
    let bits = half.checked_mul(3).ok_or(NumError::Invariant)?;
    u32::try_from(bits).map_err(|_| NumError::Invariant)
}

/// The whole number at or below v × `num` / `den`, 0 for a v below 0 and `most` where it is
/// more: with v nats and 36/25 < log₂ e, bits a value of e^−v surely lies under 1 by. L §7.3.
pub(super) fn bits_under(v: &Big, (num, den): (u32, u32), most: u32) -> Result<u32, NumError> {
    if v.is_negative() {
        return Ok(0);
    }
    let bits = v
        .mul(&Big::from_u128(num.into()))?
        .div_floor(&Big::from_u128(den.into()))?;
    if bits.order(&Big::from_u128(most.into())) != Ordering::Less {
        return Ok(most);
    }
    u32::try_from(whole(&bits)?).map_err(|_| NumError::Invariant)
}

/// `v` as a 64-bit count; past that no series is started, and [`TOO_LONG`] says so. L §7.3.
pub(super) fn whole(v: &Big) -> Result<u64, NumError> {
    v.to_u64().ok_or(TOO_LONG)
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

/// π, about 2^−`bits` wide: 16 × arctan(1/5) − 4 × arctan(1/239), Machin's identity, exact.
/// L §7.3 (the normal's density).
pub(super) fn pi(bits: u32) -> Result<Enclosure, NumError> {
    let words = words_for(total(&[bits, length(bits.into())?, 6])?)?;
    let near = arctan_of_one_over(5, words)?.times(&BigRat::from_reduced_i128(16, 1))?;
    near.sub(&arctan_of_one_over(239, words)?.times(&BigRat::from_reduced_i128(4, 1))?)
}

/// arctan(1/k) = Σ (−1)^j / ((2j + 1) × k^(2j+1)) for a whole k ≥ 2. The terms fall and change
/// sign, so what is left out is smaller than the first term left out, whichever its sign: the
/// series stops at a power 1/k^(2j+1) of at most a unit, and its high end, no less than that
/// term, is added at both ends. Each power is at most a quarter of the one before, so the
/// scale's bits are more steps than it takes. L §7.3.
fn arctan_of_one_over(k: u32, words: u32) -> Result<Enclosure, NumError> {
    let k = Big::from_u128(k.into());
    let square = k.mul(&k)?;
    let mut power = Enclosure::quotient(&Big::from_u128(1), &k, words)?;
    let mut sum = power.clone();
    for j in 1..=bits_of(words)? {
        power = power.over(&square)?;
        if at_most_a_unit(&power) {
            return sum.with_tail(power.hi());
        }
        let odd = u64::from(j)
            .checked_mul(2)
            .and_then(|twice| twice.checked_add(1))
            .ok_or(NumError::Invariant)?;
        let term = power.over(&Big::from_u128(odd.into()))?;
        sum = if j & 1 == 1 {
            sum.sub(&term)?
        } else {
            sum.add(&term)?
        };
    }
    Err(NumError::Invariant)
}

/// The argument w of [`rising`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Argument {
    /// A rational.
    Rational(BigRat),
    /// An enclosure of a value that isn't one.
    Enclosed(Enclosure),
}

/// The bits either part of a rational argument may have and still be multiplied by at each
/// term: more, and its powers are taken in blocks. L §7.3 (which only sets the time).
const SHORT_BITS: u64 = 128;

impl Argument {
    /// The whole number at or above it. L §7.3.
    pub(super) fn ceil(&self) -> Result<Big, NumError> {
        match self {
            Argument::Rational(q) => q.numer().div_to(q.denom(), Side::Above),
            Argument::Enclosed(e) => Ok(e.whole_numbers()?.1),
        }
    }

    /// The whole number at or below it. L §7.3.
    fn floor(&self) -> Result<Big, NumError> {
        match self {
            Argument::Rational(q) => q.numer().div_floor(q.denom()),
            Argument::Enclosed(e) => Ok(e.whole_numbers()?.0),
        }
    }

    /// 1 / w for a w above 0, at the scale of `words` words. L §7.3.
    fn over_it(&self, words: u32) -> Result<Enclosure, NumError> {
        match self {
            Argument::Rational(q) => Enclosure::quotient(q.denom(), q.numer(), words),
            Argument::Enclosed(e) => {
                let one = Big::from_u128(1);
                Enclosure::quotient(&one, &one, 0)?.divided_by(e, words)
            }
        }
    }

    /// It as an enclosure at the scale of `words` words. L §7.3.
    fn enclosed(&self, words: u32) -> Result<Enclosure, NumError> {
        match self {
            Argument::Rational(q) => Enclosure::rational(q, words),
            Argument::Enclosed(e) => e.rescale(words),
        }
    }
}

/// The bits a series' scale is coarsened by at a time, in words: seldom enough to cost
/// nothing. L §7.3 (which only sets the time).
const COARSER_WORDS: u32 = 8;

/// K(a, w) = Σ_(n≥0) w^n / ((a + 1)(a + 2)…(a + n)) for a rational a ≥ 0 and a w of 0 or more
/// (else `ENGINE-INVARIANT`), about K × 2^−`bits` wide where w is known as well: every term is
/// 0 or more, so no digit is lost between them.
///
/// - **What it is for:** the gamma's P(a, x) and Γ itself (`gamma.rs`), and Φ (`normal.rs`).
/// - **The tail:** the term n + 1 is the term n times w / (a + n + 1), a factor that falls. So
///   where it is under 1, t, the term n, and all after it sum to at most a geometric series,
///   t / (1 − w / (a + n + 1)). The series stops at such a t with nothing more to add, and that
///   sum is added at the high end alone, since every term is 0 or more.
/// - **How many terms:** from n = 2w each term is at most half the last, and none is over
///   `e^w` < `2^(2w)`, so 4w + V + a block are enough: the limit is fixed before the first. For
///   a large a it takes far fewer, about √(a × V): [`rising_work`].
/// - **Blocks:** a long w is multiplied by once in m terms. Term n is t × w^j, j being n's
///   place in its block and t having w's powers of whole blocks alone, so K is the sum over j
///   of w^j × (the sum of the t at j): m sums, joined at the end. An error in the sum at j
///   grows by w^j, and the guard bits hold that. A t is looked at before a block's w^m is put
///   in: its high end is never under a unit, nor under w^m units after it.
/// - **The scale** starts at the bits asked for and is coarsened as the terms grow, for the
///   error that counts is measured against the largest.
///
/// L §7.3.
pub(super) fn rising(a: &BigRat, w: &Argument, bits: u32) -> Result<Enclosure, NumError> {
    let Plan {
        most,
        block,
        few,
        words,
    } = Plan::of(a, w, bits)?;
    let reached = w.ceil()?.mul(a.denom())?;
    let step = w.step(block, words)?;
    let mut term = Enclosure::quotient(&Big::from_u128(1), &Big::from_u128(1), words)?;
    let nothing = Enclosure::quotient(&Big::zero(), &Big::from_u128(1), words)?;
    let mut sums = vec![nothing; usize::try_from(block).map_err(|_| NumError::Invariant)?];
    let mut divisor = a.numer().clone();
    let mut n = 0_u64;
    while n <= most {
        for sum in &mut sums {
            *sum = sum.add(&term)?;
            divisor = divisor.add(a.denom())?;
            term = match &step {
                Step::Fraction(num, den) => {
                    term.by_fraction(&num.mul(a.denom())?, &den.mul(&divisor)?)?
                }
                Step::Block(_) => term.by_fraction(a.denom(), &divisor)?,
            };
            n = n.checked_add(1).ok_or(NumError::Invariant)?;
        }
        let spent = at_most_a_few_units(&term, few);
        if let Step::Block(power) = &step {
            term = term.product(power, term.words())?;
        }
        // the term n is next: a + n + 1, and what it is over w by, times a's denominator
        let next = divisor.add(a.denom())?;
        let over = next.sub(&reached)?;
        if spent && !over.is_negative() && !over.is_zero() {
            let tail = term.hi().mul(&next)?.div_to(&over, Side::Above)?;
            return w.joined(&sums)?.with_tail_above(&tail);
        }
        if let Some(coarser) = coarser_scale(&term, words)? {
            term = term.rescale(coarser)?;
            for sum in &mut sums {
                *sum = sum.rescale(coarser)?;
            }
        }
    }
    Err(NumError::Invariant)
}

/// The scale [`rising`] works at, and what bounds its terms.
struct Plan {
    /// More terms than it takes.
    most: u64,
    /// The terms of a block.
    block: u32,
    /// The bits of the units a last term is under.
    few: u32,
    /// The scale's words.
    words: u32,
}

impl Plan {
    /// The plan of K(a, w) to `bits` bits. L §7.3.
    fn of(a: &BigRat, w: &Argument, bits: u32) -> Result<Plan, NumError> {
        let top = whole(&w.ceil()?)?;
        let block = w.block(bits, top)?;
        let guard = block.checked_mul(length(top)?).ok_or(NumError::Invariant)?;
        let most = [
            top,
            top,
            top,
            top,
            bits.into(),
            guard.into(),
            block.into(),
            128,
        ]
        .iter()
        .try_fold(0_u64, |sum, part| sum.checked_add(*part))
        .ok_or(TOO_LONG)?;
        let shape = length(whole(&a.numer().div_to(a.denom(), Side::Above)?)?)?;
        let few = total(&[length(top)?, 1])?;
        let words = words_for(total(&[bits, guard, length(most)?, few, shape, 3])?)?;
        Ok(Plan {
            most,
            block,
            few,
            words,
        })
    }
}

/// The most work of one call of a distribution's function, its value's and its bound's together,
/// in units of about 10 ns: about 10 s on the reference Mac (7 to 12 ns a unit on most forms, 15
/// to 20 for a gamma whose shape has 11 to 13 decimals, the slowest answered 17.3 s, 2026-12-22).
/// It is told from the arguments' lengths and sizes alone, before any of it is done, but for a
/// value within 2^−64 of a cell's edge, whose finer looks are each told when they are reached. A
/// call of more isn't built. The one limit of the engine's own here; L §5.16 and §7.3 set none.
pub(super) const MOST_WORK: u64 = 1_000_000_000;
/// The least work a value is counted as, whatever it takes. L §7.3 (as [`MOST_WORK`]).
pub(super) const LEAST_WORK: u64 = 5_000;
/// The refusal of a call past [`MOST_WORK`], or of one whose work passes 64 bits. L §7.3.
pub(super) const TOO_LONG: NumError =
    NumError::NotBuilt("a distribution's function of so much work");

/// What a call may still do of [`MOST_WORK`]. L §7.3.
pub(super) struct Budget(u64);

impl Budget {
    /// A whole call's. L §7.3 (as [`MOST_WORK`]).
    pub(super) fn whole() -> Budget {
        Budget(MOST_WORK)
    }

    /// Refuses `work` where it isn't all left: how the first round of a call, its value's and
    /// every end's of its bound, is told before any of it. L §7.3 (as [`MOST_WORK`]).
    pub(super) fn holds(&self, work: u64) -> Result<(), NumError> {
        self.0.checked_sub(work).map(|_| ()).ok_or(TOO_LONG)
    }

    /// Takes `work` off, before it is done. L §7.3 (as [`MOST_WORK`]).
    pub(super) fn take(&mut self, work: u64) -> Result<(), NumError> {
        self.0 = self.0.checked_sub(work).ok_or(TOO_LONG)?;
        Ok(())
    }
}

/// The sum of the parts of a call's work. L §7.3 (as [`MOST_WORK`]).
pub(super) fn work_of(parts: &[u64]) -> Result<u64, NumError> {
    let sum = parts.iter().try_fold(0_u64, |sum, x| sum.checked_add(*x));
    sum.ok_or(TOO_LONG)
}

/// The work of a few logarithms, powers and roots to `bits` bits, π among them: words^2.5,
/// twice, and from about 150 words on, where the fast products take over, 25 words². L §7.3
/// (as [`MOST_WORK`]).
pub(super) fn elementary_work(bits: u32) -> Result<u64, NumError> {
    let words = u64::from(words_for(bits)?);
    let long = words
        .checked_mul(words)
        .and_then(|square| square.checked_mul(words.isqrt().checked_mul(2)?.min(25)));
    work_of(&[LEAST_WORK, long.ok_or(TOO_LONG)?])
}

/// The work of `terms` terms of a series at a scale of `words` words, each multiplied and
/// divided by whole numbers of `factor` bits together and, in a block's stead, by `products`
/// full products in all. L §7.3 (as [`MOST_WORK`]).
fn terms_work(terms: u128, words: u32, factor: u64, products: u128) -> Result<u64, NumError> {
    let (words, factor) = (u128::from(words), u128::from(factor));
    // a division by more than a few words passes over the number some times more, but takes
    // two of its words at once; `passes` are in sixths
    let (once, passes, per): (u128, u128, u128) = if factor > 200 {
        (105, 18, 1_280)
    } else {
        (45, 5, 640)
    };
    let work = || {
        let by = words.checked_mul(factor)?.checked_div(per)?;
        // the factors themselves are made anew at each term
        let own = words.checked_mul(passes)?.checked_div(6)?;
        let own = own.checked_add(once)?;
        let own = own.checked_add(factor.checked_div(100)?)?;
        let each = by.checked_add(own)?;
        let full = words.checked_mul(words)?.checked_div(40)?;
        let full = full.checked_mul(products)?;
        u64::try_from(terms.checked_mul(each)?.checked_add(full)?).ok()
    };
    work().ok_or(TOO_LONG)
}

/// The work of [`rising`], from a bound on its terms.
///
/// With D(u) = u·ln(u/w) − u + w, at least 0 and 0 at u = w, the term n is e^(D(a) − D(a + n))
/// but for a factor near 1. It grows to n = w − a, and the series ends some b nats below its
/// largest, b being the scale's. By Bennett's inequality D(w + s) ≥ s²/(2w + 2s/3), so
/// D(w + s) ≥ t from s = t/3 + √(t²/9 + 2wt) on.
///
/// - **a up to w:** (w − a) + that s for t = b.
/// - **a past w:** the terms only fall, and D(a) ≤ (a − w)²/2w: that s for t = b + D(a), less
///   a − w; and no more than b·a/(a − w), since each is under w/a times the one before and
///   ln(a/w) ≥ (a − w)/a.
///
/// L §7.3 (as [`MOST_WORK`]).
pub(super) fn rising_work(a: &BigRat, w: &Argument, bits: u32) -> Result<u64, NumError> {
    let plan = Plan::of(a, w, bits)?;
    let (from, top) = (shape_of(a)?, u128::from(whole(&w.ceil()?)?).max(1));
    // the scale is coarsened some words late
    let late = plan.words.checked_add(COARSER_WORDS);
    let fall = nats_of(late.ok_or(NumError::Invariant)?)?;
    let terms = || {
        let apart = from.abs_diff(top);
        let last = if from <= top {
            reach(top, fall)?.checked_add(apart)?
        } else {
            let depth = apart.checked_mul(apart)?.checked_div(top.checked_mul(2)?)?;
            let near = reach(top, fall.checked_add(depth)?)?.checked_sub(apart)?;
            near.min(fall.checked_mul(from)?.checked_div(apart)?.checked_add(2)?)
        };
        last.checked_add(u128::from(plan.block))
    };
    let terms = terms().ok_or(TOO_LONG)?;
    let own = if plan.block == 1 { w.length() } else { None };
    let (own, products) = if let Some(own) = own {
        (own, 0)
    } else {
        // one a block, a block's to make w^m, and a block's to join the sums
        let block = u128::from(plan.block);
        let blocks = terms.checked_div(block).and_then(|n| n.checked_add(block));
        let all = blocks.and_then(|n| n.checked_add(block));
        (0, all.ok_or(TOO_LONG)?)
    };
    let factor = shape_length(a).and_then(|shape| shape.checked_add(own));
    terms_work(terms, plan.words, factor.ok_or(TOO_LONG)?, products)
}

/// The work of [`falling`] and whether it is sure to serve, from a bound on its terms: with
/// the D of [`rising_work`], its term n is e^(D(a) − D(a − n)) or less down to n = a, and from
/// there on falls until n = a + w, by w nats or more in all. As D(w − s) ≥ s²/2w and D(a) is
/// at most w and (w − a)²/2a, it is under b nats from n = √(2w·(b + D(a))) − (w − a) on; and
/// from b·w/(w − a), each being under a/w times the one before, down to n = 2a. L §7.3 (as
/// [`MOST_WORK`]).
pub(super) fn falling_work(a: &BigRat, w: &Argument, bits: u32) -> Result<(u64, bool), NumError> {
    let (_, words) = falling_scale(w, bits)?;
    let (from, top) = (shape_of(a)?, u128::from(whole(&w.ceil()?)?));
    let fall = nats_of(words)?;
    let sure = fall.checked_add(64).is_some_and(|least| least <= top);
    let terms = || {
        let apart = top.checked_sub(from)?.max(1);
        let depth = apart
            .checked_mul(apart)?
            .checked_div(from.checked_mul(2)?)?;
        let t = fall.checked_add(depth.min(top))?;
        let near = top.checked_mul(t)?.checked_mul(2)?.isqrt();
        let near = near.max(apart).checked_sub(apart)?.checked_add(2)?;
        // of a whole shape the term n = a is 0
        let past = if a.denom().bits() == 1 { 0 } else { top };
        let most = past.checked_add(from)?.checked_add(1)?;
        let steep = fall.checked_mul(top)?.checked_div(apart)?.checked_add(2)?;
        Some(if near <= from || steep <= from {
            near.min(steep)
        } else {
            most
        })
    };
    let terms = terms().ok_or(TOO_LONG)?;
    let own = if w.is_short() { w.length() } else { None };
    let (own, products) = match own {
        Some(own) => (own, 0),
        None => (0, terms),
    };
    let factor = shape_length(a).and_then(|shape| shape.checked_add(own));
    let work = terms_work(terms, words, factor.ok_or(TOO_LONG)?, products)?;
    Ok((work, sure))
}

/// An s past w from which on D(w + s) ≥ t, the D of [`rising_work`]: t/3 + √(t²/9 + 2wt) and
/// a little. L §7.3.
fn reach(w: u128, t: u128) -> Option<u128> {
    let ninth = t.checked_mul(t)?.checked_div(9)?;
    let root = ninth.checked_add(w.checked_mul(t)?.checked_mul(2)?)?;
    let third = t.checked_div(3)?;
    third.checked_add(root.isqrt())?.checked_add(2)
}

/// The whole number at or above a shape. L §7.3.
fn shape_of(a: &BigRat) -> Result<u128, NumError> {
    whole(&a.numer().div_to(a.denom(), Side::Above)?).map(u128::from)
}

/// The bits a shape puts into the two factors of a step: its denominator in both, and its
/// numerator. L §7.3.
fn shape_length(a: &BigRat) -> Option<u64> {
    let denom = a.denom().bits();
    denom.checked_add(denom)?.checked_add(a.numer().bits())
}

/// More than ln 2^V for the V bits of `words` words: ln 2 < 7/10. L §7.3.
fn nats_of(words: u32) -> Result<u128, NumError> {
    let tenths = u128::from(bits_of(words)?).checked_mul(7);
    let nats = tenths.and_then(|n| n.checked_div(10)?.checked_add(1));
    nats.ok_or(NumError::Invariant)
}

/// A(a, w) = Γ(a, w) / (w^(a−1)·e^(−w)) for a rational a above 0 and a w above it, about
/// 2^−`bits` wide; none where w isn't far enough above a for so many bits. It is what is left
/// of a gamma above w, over its density's shape there.
///
/// - **The series:** A = ∫ (1 + s/w)^(a−1)·e^(−s) ds over s > 0. With the term n
///   u(n) = (a − 1)(a − 2)…(a − n) / w^n, Taylor's formula at order N gives A = the sum of the
///   u(n) for n < N, and a rest R.
/// - **The rest R** for N ≥ a − 1: Taylor's remainder is the term N of the power's series times
///   (1 + θ)^(a−1−N) for a θ ≥ 0, a factor in (0, 1], so R lies between 0 and u(N).
/// - **For N < a − 1** the terms from N to the first M ≥ a − 1 are 0 or more, and each is
///   (a − n − 1) / w times the one before it, a factor under 1 that falls: with the rest at M,
///   of u(M)'s sign and no larger, they sum to between 0 and u(N) / (1 − (a − N − 1) / w).
/// - **It ends** at the first u(N) of a few units. The terms fall only while |a − n − 1| < w;
///   where they stop falling before that, there is no value here, and [`rising`] serves.
///
/// L §7.3.
pub(super) fn falling(a: &BigRat, w: &Argument, bits: u32) -> Result<Option<Enclosure>, NumError> {
    let (few, words) = falling_scale(w, bits)?;
    let step = w.divisor(a, total(&[words, words_for(few)?])?)?;
    let least = w.floor()?.mul(a.denom())?;
    // past a + w terms they no longer fall
    let most = whole(&w.ceil()?.add(&a.numer().div_to(a.denom(), Side::Above)?)?)?;
    let mut term = Enclosure::quotient(&Big::from_u128(1), &Big::from_u128(1), words)?;
    let mut sum = Enclosure::quotient(&Big::zero(), &Big::from_u128(1), words)?;
    let mut below = false;
    // a − n − 1, times a's denominator
    let mut left = a.numer().sub(a.denom())?;
    for _ in 0..=most {
        let falls = left.abs().order(&least) == Ordering::Less;
        if at_most_a_few_units(&term, few) {
            let rest = if left.is_negative() || left.is_zero() {
                term.hi().clone()
            } else if falls {
                let part = least.sub(&left)?;
                term.hi().mul(&least)?.div_to(&part, Side::Above)?
            } else {
                return Ok(None);
            };
            return sum.with_tail(&rest).map(Some);
        }
        if !falls {
            return Ok(None);
        }
        sum = if below {
            sum.sub(&term)?
        } else {
            sum.add(&term)?
        };
        term = match &step {
            Step::Fraction(num, den) => term.by_fraction(&left.abs().mul(num)?, den)?,
            Step::Block(per) => {
                let next = term.by_fraction(&left.abs(), a.denom())?;
                next.product(per, words)?
            }
        };
        below = below != left.is_negative();
        left = left.sub(a.denom())?;
    }
    Err(NumError::Invariant)
}

/// The bits of the units a last term of [`falling`] is under, and its scale in words. L §7.3.
fn falling_scale(w: &Argument, bits: u32) -> Result<(u32, u32), NumError> {
    let few = total(&[length(whole(&w.ceil()?)?)?, 1])?;
    Ok((few, words_for(total(&[bits, few, few, 4])?)?))
}

/// The scale for a term that has grown, where that is some words coarser than its own: `words`
/// less its whole words, at least one. L §7.3 (which only sets the time).
fn coarser_scale(term: &Enclosure, words: u32) -> Result<Option<u32>, NumError> {
    let held = u32::try_from(term.lo().bits()).map_err(|_| NumError::Invariant)?;
    let held = held.checked_div_euclid(32).ok_or(NumError::Invariant)?;
    let Some(grown) = held.checked_sub(term.words()) else {
        return Ok(None);
    };
    let enough = match words.checked_sub(grown) {
        Some(left) => left.max(1),
        None => 1,
    };
    let least = enough
        .checked_add(COARSER_WORDS)
        .ok_or(NumError::Invariant)?;
    Ok((least <= term.words()).then_some(enough))
}

/// What a term of [`rising`] is multiplied by, besides 1 / (a + n + 1), or one of [`falling`],
/// besides |a − n − 1|.
enum Step {
    /// w itself, its two parts, at each term; 1 / (w × a's denominator).
    Fraction(Big, Big),
    /// w^m, once in m terms; 1 / w.
    Block(Enclosure),
}

impl Argument {
    /// The terms of a block: 1 for a short rational, else about the root of the number of
    /// terms, which makes the products of a block and those that join the sums as many, and
    /// no more than keeps the guard bits under the bits asked for. L §7.3 (which only sets the
    /// time).
    fn block(&self, bits: u32, top: u64) -> Result<u32, NumError> {
        if self.is_short() {
            return Ok(1);
        }
        let terms = top.checked_add(bits.into()).ok_or(NumError::Invariant)?;
        let few = u64::from(bits)
            .checked_div(u64::from(length(top)?).max(1))
            .ok_or(NumError::Invariant)?;
        u32::try_from(terms.isqrt().min(few).max(1)).map_err(|_| NumError::Invariant)
    }

    /// Whether it is multiplied by at each term. L §7.3 (which only sets the time).
    fn is_short(&self) -> bool {
        match self {
            Argument::Rational(q) => q.numer().bits().max(q.denom().bits()) <= SHORT_BITS,
            Argument::Enclosed(_) => false,
        }
    }

    /// The bits of its two parts together, none for an enclosure. L §7.3 (as [`MOST_WORK`]).
    fn length(&self) -> Option<u64> {
        match self {
            Argument::Rational(q) => q.numer().bits().checked_add(q.denom().bits()),
            Argument::Enclosed(_) => None,
        }
    }

    /// What [`falling`] multiplies by at each term: 1 / (w × a's denominator) for a short w,
    /// else 1 / w at the scale of `words` words. L §7.3.
    fn divisor(&self, a: &BigRat, words: u32) -> Result<Step, NumError> {
        if let Argument::Rational(q) = self
            && self.is_short()
        {
            let below = q.numer().mul(a.denom())?;
            return Ok(Step::Fraction(q.denom().clone(), below));
        }
        self.over_it(words).map(Step::Block)
    }

    /// The factor of a block of `block` terms. L §7.3.
    fn step(&self, block: u32, words: u32) -> Result<Step, NumError> {
        if let Argument::Rational(q) = self
            && block == 1
        {
            return Ok(Step::Fraction(q.numer().clone(), q.denom().clone()));
        }
        let w = self.enclosed(words)?;
        let mut power = w.clone();
        for _ in 1..block {
            power = power.mul(&w)?;
        }
        Ok(Step::Block(power))
    }

    /// The sum over j of w^j × the j-th of `sums`, from the last to the first, at their scale.
    /// L §7.3.
    fn joined(&self, sums: &[Enclosure]) -> Result<Enclosure, NumError> {
        let Some((last, others)) = sums.split_last() else {
            return Err(NumError::Invariant);
        };
        let mut whole = last.clone();
        if others.is_empty() {
            return Ok(whole);
        }
        let own = u32::try_from(last.hi().bits()).map_err(|_| NumError::Invariant)?;
        let w = self.enclosed(words_for(own)?.max(last.words()))?;
        for sum in others.iter().rev() {
            whole = whole.product(&w, sum.words())?.add(sum)?;
        }
        Ok(whole)
    }
}

/// Whether the enclosure's high end is under 2^`few` units. Each step rounds a term up, so
/// where its factor f is hardly under 1 it stays at about 1 / (1 − f) units: `few` is taken so
/// that this is less, and a series has nothing more to add there. L §7.3 (which only sets the
/// width).
fn at_most_a_few_units(term: &Enclosure, few: u32) -> bool {
    term.hi().bits() <= u64::from(few)
}

/// Whether the enclosure's high end is at most one unit: a series has nothing more to add.
/// L §7.3.
fn at_most_a_unit(term: &Enclosure) -> bool {
    term.hi().order(&Big::from_u128(1)) != Ordering::Greater
}

#[cfg(test)]
mod tests {
    use super::{Argument, exp, falling, falling_work, ln, near_one, pi, power_of, rising};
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

    /// The whole numbers of 10^−18 around the value.
    fn at_18_places(e: &Enclosure) -> (i128, i128) {
        let scaled = e.times(&rat(1_000_000_000_000_000_000, 1)).expect("scaled");
        let (lo, hi) = scaled.whole_numbers().expect("two ends");
        (lo.to_i128().expect("small"), hi.to_i128().expect("small"))
    }

    #[test]
    fn pi_has_its_published_digits() {
        let digits = (3_141_592_653_589_793_238, 3_141_592_653_589_793_239);
        for bits in [64, 100, 1_000] {
            let e = pi(bits).expect("an enclosure");
            assert_eq!(at_18_places(&e), digits, "{bits} bits");
        }
    }

    #[test]
    fn a_power_on_both_sides_of_0_is_taken_at_both_ends() {
        // e^y for y in [−2^−32, 2^−32] holds 1 and is about 2^−31 wide; under the scale, none
        let y = Enclosure::rational(&BigRat::integer(Big::zero()), 1).expect("0");
        let y = y.with_tail(&Big::from_u128(1)).expect("a unit each way");
        let (lo, hi) = at_18_places(&power_of(&y, 64).expect("an enclosure"));
        assert_eq!(
            (lo, hi),
            (999_999_999_767_169_356, 1_000_000_000_232_830_644),
            "e^±2^−32"
        );
        let far = Enclosure::rational(&rat(-64, 1), 1).expect("−64");
        let under = power_of(&far, 64).expect("an enclosure");
        assert_eq!(under, Enclosure::under_a_unit(2), "e^−64 at 64 bits");
    }

    #[test]
    fn the_rising_series_in_and_out_of_blocks() {
        // L §7.3: K(0, w) = e^w and K(1, w) = (e^w − 1) / w, at e's published digits; a w of
        // over 128 bits, 1 + 10^−38 thrice, goes by blocks, whose high ends must come down to
        // a unit again though each is multiplied by w^m
        let near = rat(1, 1)
            .add(&rat(1, 100_000_000_000_000_000_000_000_000_000_000_000_000))
            .expect("1 + 1e-38");
        let long = near.power(3).expect("its cube");
        let ten = long.mul(&rat(10, 1)).expect("ten times it");
        let e_1 = (2_718_281_828_459_045_235, 2_718_281_828_459_045_236);
        let less_1 = (1_718_281_828_459_045_235, 1_718_281_828_459_045_236);
        let e_10 = (
            22_026_465_794_806_716_516_957,
            22_026_465_794_806_716_516_958,
        );
        let rows = [
            (0, Argument::Rational(rat(1, 1)), e_1),
            (1, Argument::Rational(rat(1, 1)), less_1),
            (0, Argument::Rational(long), e_1),
            (0, Argument::Rational(rat(10, 1)), e_10),
            (0, Argument::Rational(ten), e_10),
            (0, Argument::Rational(rat(0, 1)), (ONE, ONE)),
        ];
        for (a, w, expected) in rows {
            for bits in [100, 700] {
                let k = rising(&rat(a, 1), &w, bits).expect("an enclosure");
                assert_eq!(at_18_places(&k), expected, "K({a}, {w:?}) at {bits}");
            }
        }
        let enclosed = Enclosure::rational(&rat(10, 1), 8).expect("10");
        let k = rising(&rat(0, 1), &Argument::Enclosed(enclosed), 100).expect("an enclosure");
        assert_eq!(at_18_places(&k), e_10, "K(0, 10), 10 as an enclosure");
    }

    #[test]
    fn a_whole_shape_s_falling_series_ends_at_the_shape() {
        // L §7.3: its term n = a is 0, so far out a shape of 1 costs a few terms; one of 3/2
        // runs on to about a + w of them where w holds too few nats
        let w = Argument::Rational(rat(40_000, 1));
        let at = |a: BigRat| falling_work(&a, &w, 60_000).expect("its work").0;
        let (one, half) = (at(rat(1, 1)), at(rat(3, 2)));
        assert!(one < 10_000, "a shape of 1: {one}");
        assert!(half > 10_000_000, "a shape of 3/2: {half}");
    }

    #[test]
    fn the_falling_series_where_it_serves() {
        // L §7.3: A(3, 10) = 1 + 2/10 + 2/100, the series having no more terms; the others by
        // a continued fraction in Python's decimal
        let rows = [
            (
                rat(3, 1),
                10,
                (1_220_000_000_000_000_000, 1_220_000_000_000_000_000),
            ),
            (
                rat(1, 2),
                100,
                (995_073_187_824_469_747, 995_073_187_824_469_748),
            ),
            (
                rat(5, 2),
                100,
                (1_015_074_630_489_086_835, 1_015_074_630_489_086_836),
            ),
            (
                rat(61, 2),
                400,
                (1_079_391_505_752_489_857, 1_079_391_505_752_489_858),
            ),
        ];
        for (a, w, (floor, ceil)) in rows {
            let w = Argument::Rational(rat(w, 1));
            let e = falling(&a, &w, 100).expect("a series").expect("a value");
            let (lo, hi) = at_18_places(&e);
            assert!(
                lo <= floor && ceil <= hi && hi <= lo + 2,
                "A({a:?}, {w:?}): {lo} to {hi}"
            );
        }
        // the smallest term at w = 4 is about e^−4; at a = 9 and w = 4 the first term grows
        for (a, w) in [(rat(1, 2), 4), (rat(9, 1), 4)] {
            let point = Argument::Rational(rat(w, 1));
            assert_eq!(
                falling(&a, &point, 100),
                Ok(None),
                "A({a:?}, {w}) at 100 bits"
            );
        }
    }

    /// 1 in units of 10^−18.
    const ONE: i128 = 1_000_000_000_000_000_000;
}
