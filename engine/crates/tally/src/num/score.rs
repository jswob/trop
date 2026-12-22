//! `crps`, a forecast's score: a normal forecast's in closed form, as enclosures; a sample's,
//! exact, with weights or without, and its bound.
//! Spec: L §5.15 (the scores' formulas, a sample's through order statistics), §7.3 (a normal's
//! correctly rounded to a step; exact arithmetic on ≈ values by interval arithmetic).
//! Twin: engine/tools/refcore/eval2.py (`crps_normal_real`, `crps_sample`, `crps_weighted`,
//! `crps_enclosure`).
//! Invariants: an enclosure holds the true value at every scale; a sample's bound is the
//! interval of L §5.15's formula as it is written, each value and each weight's share of the
//! sum taken over its own interval, a member against itself 0.

use super::big::BigRat;
use super::bound::{Approx, Ends};
use super::enclose::{Enclosure, total, whole_bits, words_for};
use super::hull::distances;
use super::normal::{Normal, Score};
use super::quantile::less;
use super::rational::{Num, NumError};
use super::series::{self, Argument, elementary_work, rising, work_of};
use core::cmp::Ordering;

/// The most members a sample's bound takes pair by pair, where a weight may be below 0.
/// L §7.3 (which only sets the time).
const MOST_SIGNED: usize = 2_000;

/// z(2Φ(z) − 1) + 2φ(z) − 1/√π for a z of 0 or more, about 2^−`bits` wide: a normal's `crps`
/// in units of its s, z being the outcome's distance from m in them. L §5.15, §7.3.
pub(super) fn at_distance(z: &BigRat, bits: u32) -> Result<Enclosure, NumError> {
    let finer = total(&[bits, whole_bits(z)?, 4])?;
    let words = words_for(finer)?;
    let point = || Score::Rational(z.clone());
    let twice = BigRat::from_reduced_i128(2, 1);
    let below = Normal::Below(point()).enclosure(finer)?.rescale(words)?;
    let density = Normal::Density(point()).enclosure(finer)?.rescale(words)?;
    let away = below
        .times(&z.mul(&twice)?)?
        .sub(&Enclosure::rational(z, words)?)?;
    let spread = density.times(&twice)?.sub(&over_root_pi(finer, words)?)?;
    away.add(&spread)
}

/// The work of [`at_distance`]: its Φ's, and its φ's and π's together. L §7.3 (which only sets
/// what isn't built).
pub(super) fn at_distance_work(z: &BigRat, bits: u32) -> Result<u64, NumError> {
    let finer = total(&[bits, whole_bits(z)?, 4])?;
    let below = Normal::Below(Score::Rational(z.clone())).work(finer)?;
    work_of(&[below, elementary_work(finer)?])
}

/// 2Φ(√(ln 2)) − 1, about 2^−`bits` wide: the least `crps` of a normal over all its s, per unit
/// of the outcome's distance d from m. L §5.15, §7.3.
///
/// Over s the score's slope is 2φ(d/s) − 1/√π, which is 0 at (d/s)² = ln 2 alone, below 0 at a
/// lesser s and above it at a greater. There 2φ(z) = 1/√π, so what is left of the score is
/// d(2Φ(z) − 1), and that is z/√π·K(½, z²/2) by `normal.rs`'s identity.
pub(super) fn least_over_spread(bits: u32) -> Result<Enclosure, NumError> {
    let finer = total(&[bits, 6])?;
    let words = words_for(finer)?;
    let half = BigRat::from_reduced_i128(1, 2);
    let log = series::ln(&BigRat::from_reduced_i128(2, 1), finer)?;
    let sum = rising(&half, &Argument::Enclosed(log.times(&half)?), finer)?;
    let z = log.square_root()?.rescale(words)?;
    z.product(&over_root_pi(finer, words)?, words)?
        .product(&sum, words)
}

/// At most the work of [`least_over_spread`]: Φ's at 1, a point farther out. L §7.3 (which only
/// sets what isn't built).
pub(super) fn least_over_spread_work(bits: u32) -> Result<u64, NumError> {
    at_distance_work(&BigRat::from_reduced_i128(1, 1), bits)
}

/// 1/√π at the scale of `words` words, about 2^−`bits` wide. L §7.3.
fn over_root_pi(bits: u32, words: u32) -> Result<Enclosure, NumError> {
    let root = series::pi(total(&[bits, 3])?)?.square_root()?;
    Enclosure::rational(&BigRat::from_reduced_i128(1, 1), words)?.divided_by(&root, words)
}

/// `crps` of a sample at the outcome `y`: `members` holds each member's weight and value, a
/// weight of 1 each where none is stated: the mean distance of the values from y, each by its
/// weight's share of the sum, less half the mean distance of two values drawn so. L §5.15.
///
/// # Errors
///
/// `NumError::Div` for weights that sum to 0; `NumError::Digits` for a value past the cap;
/// `NumError::NotBuilt` for the bound of more than 2 000 members of which a weight
/// may be below 0.
pub fn crps(members: &[(Approx, Approx)], y: &Approx) -> Result<Approx, NumError> {
    let exact: Vec<Weighed> = members
        .iter()
        .map(|(w, x)| Weighed::of(w.q.to_big(), x.q.to_big()))
        .collect();
    let per = sum_of_weights(&exact)?.recip()?;
    let at = y.q.to_big();
    let mut near = zero();
    for one in &exact {
        let size = apart(&one.x, &at)?;
        near = near.add(&one.weight.mul(&size)?)?;
    }
    let pairs = above(&exact, &exact)?.mul(&per)?;
    let q = Num::from_big(less(&near, &pairs)?.mul(&per)?)?;
    let rounded = |(w, x): &(Approx, Approx)| w.is_approx() || x.is_approx();
    if !y.is_approx() && !members.iter().any(rounded) {
        return Ok(Approx::exact(q));
    }
    let ends = interval(members, y)?;
    Approx::bounded(q, ends)
}

/// A value with its weight.
struct Weighed {
    /// The weight, or its share of the sum.
    weight: BigRat,
    /// The value.
    x: BigRat,
}

impl Weighed {
    /// `x` with `weight`. L §5.15.
    fn of(weight: BigRat, x: BigRat) -> Weighed {
        Weighed { weight, x }
    }
}

/// The interval of a sample's `crps` over its values' and its weights' own; none where one is
/// unbounded, or the weights' sum may be 0. L §7.3.
fn interval(members: &[(Approx, Approx)], y: &Approx) -> Result<Option<Ends>, NumError> {
    let Some(y) = y.held() else {
        return Ok(None);
    };
    let mut held = Vec::with_capacity(members.len());
    let mut all = Ends {
        lo: zero(),
        hi: zero(),
    };
    for (w, x) in members {
        let (Some(w), Some(x)) = (w.held(), x.held()) else {
            return Ok(None);
        };
        all.lo = all.lo.add(&w.lo)?;
        all.hi = all.hi.add(&w.hi)?;
        held.push((w, x));
    }
    let mut shares = Vec::with_capacity(held.len());
    for (w, x) in held {
        let Some(share) = w.over(&all)? else {
            return Ok(None);
        };
        shares.push((share, x));
    }
    let (mut lo, mut hi) = (zero(), zero());
    for (share, x) in &shares {
        let near = products(share, &distances(x, &y)?)?;
        lo = lo.add(&near.lo)?;
        hi = hi.add(&near.hi)?;
    }
    let signed = shares
        .iter()
        .any(|(share, _)| share.lo.numer().is_negative());
    let pairs = if signed {
        pairs_one_by_one(&shares)?
    } else {
        pairs_in_order(&shares)?
    };
    Ok(Some(Ends {
        lo: less(&lo, &pairs.hi)?,
        hi: less(&hi, &pairs.lo)?,
    }))
}

/// The interval of the sum over pairs of members of the product of the two shares and the
/// values' distance, for shares of 0 or more: every product rises with each share and with the
/// distance, so all stand at their low ends or all at their high ones. L §5.15 (through order
/// statistics), §7.3.
///
/// - **The least distance** of two values is what one's low end is over the other's high one,
///   0 where neither is, so the sum over the pairs is [`above`]'s of the low ends over the high
///   ones: of a pair at most one order counts, of a member with itself none.
/// - **The greatest** is the greater of one's high end less the other's low one, either way
///   round: half their sum, which is the two widths', and half their difference's size, which
///   is the distance of lo + hi of the one from lo + hi of the other.
fn pairs_in_order(shares: &[(Ends, Ends)]) -> Result<Ends, NumError> {
    let mut all = zero();
    let (mut lows, mut highs) = (Vec::new(), Vec::new());
    let mut middles = Vec::with_capacity(shares.len());
    for (share, x) in shares {
        all = all.add(&share.hi)?;
        lows.push(Weighed::of(share.lo.clone(), x.lo.clone()));
        highs.push(Weighed::of(share.lo.clone(), x.hi.clone()));
        middles.push(Weighed::of(share.hi.clone(), x.lo.add(&x.hi)?));
    }
    let mut widths = zero();
    for (share, x) in shares {
        let width = less(&x.hi, &x.lo)?;
        let others = less(&all, &share.hi)?;
        widths = widths.add(&share.hi.mul(&width)?.mul(&others)?)?;
    }
    let half = BigRat::from_reduced_i128(1, 2);
    Ok(Ends {
        lo: above(&lows, &highs)?,
        hi: above(&middles, &middles)?.add(&widths)?.mul(&half)?,
    })
}

/// [`pairs_in_order`]'s interval, a pair at a time, for shares that may be below 0. L §5.15,
/// §7.3.
fn pairs_one_by_one(shares: &[(Ends, Ends)]) -> Result<Ends, NumError> {
    if shares.len() > MOST_SIGNED {
        return Err(NumError::NotBuilt(
            "the bound of a `crps` over so many weights, one of them below 0",
        ));
    }
    let (mut lo, mut hi) = (zero(), zero());
    let mut rest = shares;
    while let [(share, x), others @ ..] = rest {
        for (other, o) in others {
            let near = products(other, &distances(x, o)?)?;
            let pair = products(share, &near)?;
            lo = lo.add(&pair.lo)?;
            hi = hi.add(&pair.hi)?;
        }
        rest = others;
    }
    Ok(Ends { lo, hi })
}

/// The sum over a value of `of` and one of `over` below it of the two weights times what the
/// first is over the second, in one pass over both in order. Of one list with itself it is the
/// sum over its pairs of the weights times their distance. L §5.15 (order statistics,
/// O(n log n)).
fn above(of: &[Weighed], over: &[Weighed]) -> Result<BigRat, NumError> {
    let (of, over) = (ranked(of)?, ranked(over)?);
    let mut under = over.iter().peekable();
    // the weights of the values of `over` below the one at hand, and those times the values
    let (mut weight, mut product) = (zero(), zero());
    let mut out = zero();
    for one in of {
        while let Some(low) = under.peek() {
            if low.x.compare(&one.x)? != Ordering::Less {
                break;
            }
            weight = weight.add(&low.weight)?;
            product = product.add(&low.weight.mul(&low.x)?)?;
            under.next();
        }
        let height = less(&one.x.mul(&weight)?, &product)?;
        out = out.add(&one.weight.mul(&height)?)?;
    }
    Ok(out)
}

/// The values from the least on, equals as they stand. L §5.15.
fn ranked(values: &[Weighed]) -> Result<Vec<&Weighed>, NumError> {
    let mut out: Vec<&Weighed> = values.iter().collect();
    let mut failed: Option<NumError> = None;
    out.sort_by(|a, b| match a.x.compare(&b.x) {
        Ok(order) => order,
        Err(error) => {
            failed.get_or_insert(error);
            Ordering::Equal
        }
    });
    match failed {
        Some(error) => Err(error),
        None => Ok(out),
    }
}

/// The sum of the weights. L §5.15.
fn sum_of_weights(members: &[Weighed]) -> Result<BigRat, NumError> {
    let mut sum = zero();
    for one in members {
        sum = sum.add(&one.weight)?;
    }
    if sum.numer().is_zero() {
        return Err(NumError::Div);
    }
    Ok(sum)
}

/// The products of a value of each. L §7.3.
fn products(a: &Ends, b: &Ends) -> Result<Ends, NumError> {
    a.times(b)?.ok_or(NumError::Invariant)
}

/// |a − b|. L §5.15.
fn apart(a: &BigRat, b: &BigRat) -> Result<BigRat, NumError> {
    let over = less(a, b)?;
    if over.numer().is_negative() {
        return over.neg();
    }
    Ok(over)
}

/// 0 as a fraction. L §7.1.
fn zero() -> BigRat {
    BigRat::from_reduced_i128(0, 1)
}

#[cfg(test)]
mod tests {
    use super::{MOST_SIGNED, at_distance, crps, least_over_spread};
    use crate::num::big::{Big, BigRat};
    use crate::num::bound::{Approx, Ends};
    use crate::num::enclose::Enclosure;
    use crate::num::{Num, NumError};

    /// 10^18, the places an enclosure is read to.
    const PLACES: i128 = 1_000_000_000_000_000_000;

    /// A test's number: `2.5` or `1/3`, exactly.
    fn n(text: &str) -> Num {
        if let Some((top, bottom)) = text.split_once('/') {
            return n(top).checked_div(&n(bottom)).expect("a fraction");
        }
        Num::parse_decimal(text).expect("a decimal")
    }

    /// `2` or `2±0.5`.
    fn arg(text: &str) -> Approx {
        let Some((q, off)) = text.split_once('±') else {
            return Approx::exact(n(text));
        };
        let (q, off) = (n(q), n(off));
        let lo = q.checked_sub(&off).expect("an end").to_big();
        let hi = q.checked_add(&off).expect("an end").to_big();
        Approx::bounded(q, Some(Ends { lo, hi })).expect("held")
    }

    /// The score of a sample `4 1, 1 2` of values with their weights at the outcome `y`: its
    /// value, and its interval, `exact` where it has none and `none` where that is unbounded.
    fn score(sample: &str, y: &str) -> Result<(String, String), NumError> {
        let mut members = Vec::new();
        for one in sample.split(", ") {
            let (x, w) = one.split_once(' ').unwrap_or((one, "1"));
            members.push((arg(w), arg(x)));
        }
        let got = crps(&members, &arg(y))?;
        let text = |v: BigRat| Num::from_big(v)?.to_text();
        let ends = match got.held() {
            _ if !got.is_approx() => "exact".to_owned(),
            Some(ends) => format!("{} to {}", text(ends.lo)?, text(ends.hi)?),
            None => "none".to_owned(),
        };
        Ok((got.q.to_text()?, ends))
    }

    /// The value of a sample of exact parts.
    fn exact(sample: &str, y: &str) -> String {
        let (q, ends) = score(sample, y).expect("a score");
        assert_eq!(ends, "exact", "{sample} at {y}");
        q
    }

    /// The interval of a sample of parts that are approximate.
    fn held(sample: &str, y: &str) -> String {
        score(sample, y).expect("a score").1
    }

    /// The whole numbers of 10^−18 around an enclosure's value.
    fn read(e: &Enclosure) -> (i128, i128) {
        let places = BigRat::integer(Big::from_i128(PLACES));
        let (lo, hi) = e
            .times(&places)
            .and_then(|e| e.whole_numbers())
            .expect("two ends");
        (lo.to_i128().expect("small"), hi.to_i128().expect("small"))
    }

    #[test]
    fn the_closed_form_of_a_normal() {
        // L §5.15; the digits by T's second method
        let rows = [
            ("0", 233_694_977_255_109_068),
            ("0.3", 269_332_900_686_663_466),
            ("1", 602_441_357_627_616_309),
            ("5", 4_435_810_523_375_554_389),
            ("40", 39_435_810_416_452_243_713),
        ];
        for (z, digits) in rows {
            let e = at_distance(&n(z).to_big(), 100).expect("an enclosure");
            assert_eq!(read(&e), (digits, digits + 1), "at {z}");
        }
    }

    #[test]
    fn the_low_point_over_the_deviation() {
        // 2Φ(√(ln 2)) − 1 = erf(√(ln 2 / 2)), by the second method's Φ: the score of 0.8325546…,
        // √(ln 2), by its own closed form is that times it
        let e = least_over_spread(100).expect("an enclosure");
        let (lo, hi) = read(&e);
        assert_eq!(hi, lo + 1, "narrow");
        let turn = n("0.832554611157697756353164644895").to_big();
        let there = read(&at_distance(&turn, 100).expect("an enclosure")).0;
        let held = read(&e.times(&turn).expect("scaled")).0;
        assert!((-1..=1).contains(&(there - held)), "{there} is {held}");
        assert_eq!(there, 495_290_096_342_498_993, "by the second method");
    }

    #[test]
    fn a_sample_by_hand() {
        // L §5.15: 4, 1, 2 at 2: mean distance (2 + 1 + 0)/3, pairs 3 + 2 + 1 over 9
        let third = n("1/3").to_text().expect("a text");
        assert_eq!(exact("4, 1, 2", "2"), third, "3/3 less 6/9");
        assert_eq!(exact("4", "1"), "3", "one member is its distance");
        assert_eq!(exact("2, 2, 2", "2"), "0", "all on it");
        assert_eq!(exact("1, 1, 3, 3", "2"), "0.5", "equals: 1 less 8/16");
        // weights 3, 1, 1 of 5: distances 6 + 1 + 0 over 5, pairs 9 + 6 + 1 over 25
        assert_eq!(exact("4 3, 1 1, 2 1", "2"), "0.76", "weighted");
        assert_eq!(exact("4 0, 1 1, 2 0", "2"), "1", "a weight of 0 drops out");
        // weights 2 and −1 of 1: 2·2 − 1·1, less 2·(−1)·3
        assert_eq!(exact("4 2, 1 -1", "2"), "9", "a weight below 0");
    }

    #[test]
    fn a_sum_of_weights_of_0_has_no_score() {
        assert_eq!(score("4 1, 1 -1", "2"), Err(NumError::Div), "it is 0");
        assert_ne!(held("4 1±0.5, 1 0.5", "2"), "none", "it can't be 0");
        assert_eq!(held("4 1±2, 1 0.5", "2"), "none", "it may be 0");
        assert_eq!(held("4 1±2, 1 1", "2"), "none", "−1 + 1 is 0, at its end");
    }

    #[test]
    fn the_interval_of_a_sample() {
        // one member 4 ± 0.5 at 2, then the outcome 2 ± 0.5 inside a member's interval
        assert_eq!(held("4±0.5", "2"), "1.5 to 2.5", "a member");
        assert_eq!(held("2±0.25", "2±0.5"), "0 to 0.75", "both, 0 inside");
        // members 4 ± 1 and 1 at 1: distances 2..4 and 0 over 2, the pair 2..4 over 4
        assert_eq!(held("4±1, 1", "1"), "0 to 1.5", "a pair apart");
        // 2 ± 1 and 1 ± 1 at 0: distances 1..3 and 0..2 over 2, the pair 0..3 over 4
        assert_eq!(
            held("2±1, 1±1", "0"),
            "-0.25 to 2.5",
            "a pair that may meet"
        );
        // weights 2 ± 1 and 2 of 3..5: shares 1/5..1 and 2/5..2/3, distances 3 and 0, the pair 3
        assert_eq!(held("4 2±1, 1 2", "1"), "-1.4 to 2.76", "a weight");
    }

    #[test]
    fn the_interval_with_a_weight_below_0() {
        // weights 2 and −1 of 1, 4 ± 1 and 1 at 1: 2·(2..4), less 2·(−1)·(2..4)
        let (q, ends) = score("4±1 2, 1 -1", "1").expect("a score");
        assert_eq!(q, "12", "the value");
        assert_eq!(ends, "8 to 16", "its interval");
        // the same way as shares of 0 or more are taken in order
        let one = (arg("1"), arg("0±1"));
        let minus = (arg("-1"), arg("0"));
        let mut members = vec![one; MOST_SIGNED - 1];
        members.push(minus);
        assert!(crps(&members, &arg("0")).is_ok(), "the most pairs");
        members.push((arg("1"), arg("0")));
        let past = crps(&members, &arg("0"));
        assert!(matches!(past, Err(NumError::NotBuilt(_))), "one more");
    }
}
