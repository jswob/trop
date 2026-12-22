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
use super::normal::{Normal, Score};
use super::rational::{Num, NumError};
use super::series::{self, Argument, rising};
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
/// `NumError::NotBuilt` for the bound of more than [`MOST_SIGNED`] members of which a weight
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
    Ok(Approx::bounded(q, ends))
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
        let near = weighed(share, &distances(x, &y)?)?;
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
            let near = weighed(other, &distances(x, o)?)?;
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

/// The sizes of the differences of a value of each. L §7.3.
fn distances(x: &Ends, y: &Ends) -> Result<Ends, NumError> {
    let (over, under) = (less(&x.lo, &y.hi)?, less(&y.lo, &x.hi)?);
    Ok(Ends {
        lo: greater(greater(over.clone(), under.clone())?, zero())?,
        hi: greater(over.neg()?, under.neg()?)?,
    })
}

/// The products of a share and a distance, 0 or more: the share's ends each at the end of the
/// distance that takes the product farther. L §7.3.
fn weighed(share: &Ends, distance: &Ends) -> Result<Ends, NumError> {
    let (least, most) = (&distance.lo, &distance.hi);
    let low = share.lo.numer().is_negative();
    let high = !share.hi.numer().is_negative();
    Ok(Ends {
        lo: share.lo.mul(if low { most } else { least })?,
        hi: share.hi.mul(if high { most } else { least })?,
    })
}

/// The products of a value of each, whatever their signs: at the ends' four. L §7.3.
fn products(a: &Ends, b: &Ends) -> Result<Ends, NumError> {
    let (low, high) = (weighed_by(&a.lo, b)?, weighed_by(&a.hi, b)?);
    let hi = greater(low.hi, high.hi)?;
    let lo = greater(low.lo.neg()?, high.lo.neg()?)?.neg()?;
    Ok(Ends { lo, hi })
}

/// The products of the number `a` and a value of `b`. L §7.3.
fn weighed_by(a: &BigRat, b: &Ends) -> Result<Ends, NumError> {
    let (one, other) = (a.mul(&b.lo)?, a.mul(&b.hi)?);
    if a.numer().is_negative() {
        return Ok(Ends { lo: other, hi: one });
    }
    Ok(Ends { lo: one, hi: other })
}

/// |a − b|. L §5.15.
fn apart(a: &BigRat, b: &BigRat) -> Result<BigRat, NumError> {
    let over = less(a, b)?;
    if over.numer().is_negative() {
        return over.neg();
    }
    Ok(over)
}

/// `a` − `b`. L §7.1.
fn less(a: &BigRat, b: &BigRat) -> Result<BigRat, NumError> {
    a.add(&b.neg()?)
}

/// The greater of two. L §7.1.
fn greater(a: BigRat, b: BigRat) -> Result<BigRat, NumError> {
    Ok(if a.compare(&b)? == Ordering::Less {
        b
    } else {
        a
    })
}

/// 0 as a fraction. L §7.1.
fn zero() -> BigRat {
    BigRat::from_reduced_i128(0, 1)
}
