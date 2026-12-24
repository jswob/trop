//! The gamma's distribution function P(a, x) and the mass x^a·e^(−x)/Γ(a + 1) as enclosures:
//! the gamma's `cdf` and `pdf`, the Poisson's `cdf` and `pmf`.
//! Spec: L §5.16 (`gamma(shape, scale)`, `poisson(mean)`), §7.3 (decided by interval
//! arithmetic).
//! Twin: engine/tools/refcore/reals.py (`lngamma_q`, `lower_P_q`), dists.py (`cdf`, `pdf`,
//! `pmf`), hulls.py (`shape_at`).
//! Invariants: the enclosure given holds the true value at every scale; `a` is 0 or more and
//! `x` above 0, both checked, else `ENGINE-INVARIANT`.
//!
//! Γ is never approximated by a formula of its own. With K the series of `series.rs`,
//! Σ x^n / ((a + 1)…(a + n)), and γ(a, x), Γ(a, x) the two parts of the integral
//! Γ(a) = ∫ t^(a−1)·e^(−t) dt, below x and above it:
//!
//! - γ(a, x) = x^a·e^(−x)·K(a, x) / a, by parts again and again: so P(a, x), which is
//!   γ(a, x) / Γ(a), is the mass times K(a, x);
//! - at a whole X far above a, Γ(a + 1) = a·γ(a, X) + a·Γ(a, X), and the second part is small;
//! - Γ(a, x) = x^(a−1)·e^(−x)·A(a, x), `series.rs`'s other series, for an x far above a: so
//!   1 − P(a, x) is the mass times (a/x)·A(a, x).
//!
//! A value of 2^−t shows only the digits after its first t bits: each function finds t first
//! ([`depth`]), and its series work to `bits` − t.

use super::big::{Big, BigRat, Side};
use super::bound::{greater, lesser};
use super::enclose::{Enclosure, length, level, total, whole_bits, words_for};
use super::quantile::less;
use super::rational::NumError;
use super::real::two_to;
use super::series::{
    self, Argument, LEAST_WORK, bits_before_point, elementary_work, falling, falling_work, rising,
    rising_work, work_of,
};
use core::cmp::Ordering;

/// Guard bits of a quotient and a product of two enclosures. L §7.3 (which only sets the width).
const GUARD_BITS: u32 = 8;
/// The bits before the point a sum is counted with before it is known. L §7.3 (which only sets
/// what isn't built).
const SUM_BITS: u32 = 64;

/// A function of the gamma's, for a shape a and an x above 0.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Gamma {
    /// P(a, x), a above 0.
    Lower {
        /// The shape.
        a: BigRat,
        /// The point, in scales.
        x: BigRat,
    },
    /// x^a·e^(−x) / Γ(a + 1), a of 0 or more.
    Mass {
        /// The shape, or a count.
        a: BigRat,
        /// The point, in scales, or a mean.
        x: BigRat,
    },
    /// The greatest x^a·e^(−x) / Γ(a) of the shapes a from `low` to `high`, both above 0: x
    /// times a density of scale 1.
    Top {
        /// The point, in scales.
        x: BigRat,
        /// The least shape.
        low: BigRat,
        /// The greatest.
        high: BigRat,
    },
}

impl Gamma {
    /// Its value, about 2^−`bits` wide. L §5.16, §7.3.
    pub(super) fn enclosure(&self, bits: u32) -> Result<Enclosure, NumError> {
        match self {
            Gamma::Lower { a, x } => lower(a, x, bits),
            Gamma::Mass { a, x } => mass(a, x, bits),
            Gamma::Top { x, low, high } => {
                let asked = bits;
                let finer = total(&[asked, whole_bits(high)?, GUARD_BITS])?;
                OverShape {
                    x,
                    asked,
                    bits: finer,
                }
                .greatest(low, high)
            }
        }
    }

    /// The work of [`Gamma::enclosure`]. L §7.3 (which only sets what isn't built).
    pub(super) fn work(&self, bits: u32) -> Result<u64, NumError> {
        match self {
            Gamma::Lower { a, x } => lower_work(a, x, bits),
            Gamma::Mass { a, x } => mass_work(a, x, bits),
            // eight values at all the bits, and some three times five at fewer
            Gamma::Top { x, high, .. } => {
                let bits = total(&[bits, whole_bits(high)?, GUARD_BITS])?;
                let all = mass_work(high, x, bits)?.checked_mul(20);
                all.ok_or(series::TOO_LONG)
            }
        }
    }
}

/// f(a) = x^a·e^(−x) / Γ(a) over the shape a, for one x. Its logarithm is concave, as ln Γ is
/// convex (Bohr and Mollerup), so f rises to one top and falls: for a < b, the top is over a where
/// f(a) < f(b), and under b where f(a) > f(b). L §5.16, §7.3.
struct OverShape<'a> {
    /// The point, in scales.
    x: &'a BigRat,
    /// The bits the greatest is asked to.
    asked: u32,
    /// The bits its values are worked out to at most.
    bits: u32,
}

/// Three shapes to take f at: a middle one, and 2^`step` to either side.
struct Look {
    /// The middle one.
    middle: BigRat,
    /// The step's power of 2.
    step: i64,
}

impl OverShape<'_> {
    /// f(a) = a × the mass, about 2^−`bits` wide. L §5.16.
    fn at(&self, a: &BigRat, bits: u32) -> Result<Enclosure, NumError> {
        mass(a, self.x, bits)?.times(a)
    }

    /// The greatest f from `low` to `high`, both above 0. L §7.3.
    ///
    /// Within a short way w, it is first told to be beside an end, or looked for
    /// ([`OverShape::nearest`]). It is at least f at either end of that way. By the concave
    /// logarithm, f past the low end l grows over w at most as it did over the w before it: so it
    /// is at most f(l)² / f(l − w), or f(l) where f fell there; and from the high end the same.
    /// Both are off by about w². Where neither is told, f is at most a, the mass being at most 1.
    fn greatest(&self, low: &BigRat, high: &BigRat) -> Result<Enclosure, NumError> {
        let half = i64::from(self.asked.checked_div(2).ok_or(NumError::Invariant)?);
        let least = half.checked_neg().ok_or(NumError::Invariant)?;
        let (low, high) = self.nearest((low, high), least)?;
        let width = less(&high, &low)?;
        let ends = [
            (self.at(&low, self.bits)?, less(&low, &width)?),
            (self.at(&high, self.bits)?, high.add(&width)?),
        ];
        let words = words_for(self.bits)?;
        let mut above = Enclosure::rational(&high, words)?;
        for (own, before) in &ends {
            if before.numer().is_negative() || before.numer().is_zero() {
                continue;
            }
            let before = self.at(before, self.bits)?;
            if before.lo().is_zero() {
                continue;
            }
            let grown = own.product(own, words)?.divided_by(&before, words)?;
            let most = if grown.hi().order(own.hi()) == Ordering::Greater {
                grown
            } else {
                own.clone()
            };
            if most.hi().order(above.hi()) == Ordering::Less {
                above = most;
            }
        }
        let [(one, _), (other, _)] = &ends;
        let below = if one.lo().order(other.lo()) == Ordering::Less {
            other
        } else {
            one
        };
        below.up_to(&above)
    }

    /// The part of `low` to `high` where the greatest f is, a few times 2^`least` wide: beside
    /// an end where f still rises or falls there; else cut down by three values at a time. Each
    /// three that hold the top between them tell where it is about ([`Look::closer`]), and the
    /// next three are taken there, far closer; where they miss it, about the middle of what is
    /// left. Wider where the values don't tell more. L §7.3.
    fn nearest(
        &self,
        (low, high): (&BigRat, &BigRat),
        least: i64,
    ) -> Result<(BigRat, BigRat), NumError> {
        let (mut low, mut high) = (low.clone(), high.clone());
        let unit = two_to(least)?;
        if less(&high, &low)?.compare(&unit)? != Ordering::Greater {
            return Ok((low, high));
        }
        let (after, before) = (low.add(&unit)?, less(&high, &unit)?);
        if told(&self.at(&before, self.bits)?, &self.at(&high, self.bits)?) == Some(Ordering::Less)
        {
            return Ok((before, high));
        }
        if told(&self.at(&low, self.bits)?, &self.at(&after, self.bits)?) == Some(Ordering::Greater)
        {
            return Ok((low, after));
        }
        let enough = least.checked_add(2).ok_or(NumError::Invariant)?;
        let mut next: Option<Look> = None;
        loop {
            let width = less(&high, &low)?;
            if width.numer().is_zero() || level(&width)? <= enough {
                return Ok((low, high));
            }
            let look = match next.take() {
                Some(look) => look,
                None => Look::across(&low, &width)?,
            };
            let step = two_to(look.step)?;
            let (under, over) = (less(&look.middle, &step)?, look.middle.add(&step)?);
            let bits = self.bits_at(look.step)?;
            let first = self.at(&under, bits)?;
            let second = self.at(&look.middle, bits)?;
            let third = self.at(&over, bits)?;
            // the top is over `from` and under `to`
            let (from, to) = match (told(&first, &second), told(&second, &third)) {
                (Some(Ordering::Less), Some(Ordering::Greater)) => {
                    next = Some(look.closer([&first, &second, &third], least)?);
                    (Some(under), Some(over))
                }
                (_, Some(Ordering::Less)) => (Some(look.middle), None),
                (Some(Ordering::Greater), _) => (None, Some(look.middle)),
                (Some(Ordering::Less), _) => (Some(under), None),
                (_, Some(Ordering::Greater)) => (None, Some(over)),
                _ => return Ok((low, high)),
            };
            // the ends themselves where the top is past them
            if let Some(from) = from {
                low = lesser(greater(low, from)?, high.clone())?;
            }
            if let Some(to) = to {
                high = greater(lesser(high, to)?, low.clone())?;
            }
        }
    }

    /// The bits that tell three values 2^`step` apart, and the top between them to about the
    /// step's square: their second difference, near its square, to as many bits again. L §7.3
    /// (which only sets the width).
    fn bits_at(&self, step: i64) -> Result<u32, NumError> {
        let fine = step.checked_neg().and_then(|fine| fine.checked_mul(3));
        let fine = u32::try_from(fine.ok_or(NumError::Invariant)?.max(0));
        let fine = fine.map_err(|_| NumError::Invariant)?;
        let bits = total(&[fine, whole_bits(self.x)?, SUM_BITS])?;
        Ok(bits.min(self.bits))
    }
}

impl Look {
    /// Three about the middle of the `width` over `low`, under a quarter of it apart. L §7.3.
    fn across(low: &BigRat, width: &BigRat) -> Result<Look, NumError> {
        let step = level(width)?.checked_sub(3).ok_or(NumError::Invariant)?;
        let half = width.mul(&BigRat::from_reduced_i128(1, 2))?;
        Look::beside(&low.add(&half)?, step)
    }

    /// Three 2^`step` apart, the middle one a short number an eighth of that under `at` at most.
    /// L §7.3.
    fn beside(at: &BigRat, step: i64) -> Result<Look, NumError> {
        let eighth = step.checked_sub(3).ok_or(NumError::Invariant)?;
        let raised = at.mul(&two_to(eighth.checked_neg().ok_or(NumError::Invariant)?)?)?;
        let whole = BigRat::integer(raised.numer().div_floor(raised.denom())?);
        let middle = whole.mul(&two_to(eighth)?)?;
        Ok(Look { middle, step })
    }

    /// The next three, from the values at these, the middle one the greatest: about the top of the
    /// parabola through them, at most half a step away. That is off f's own top by about the
    /// step's square over three times the shape, and the next step is over twice that square,
    /// at least 2^`least`. Where to look is no more than a guess: the next values prove what
    /// they hold. L §7.3.
    fn closer(
        &self,
        [first, second, third]: [&Enclosure; 3],
        least: i64,
    ) -> Result<Look, NumError> {
        let falls = second
            .lo()
            .sub(first.lo())?
            .add(&second.lo().sub(third.lo())?)?;
        let leans = third.lo().sub(first.lo())?;
        let off = BigRat::new(&leans, &falls.add(&falls)?)?.mul(&two_to(self.step)?)?;
        let small = 2_i64.checked_sub(level(&self.middle)?).map(|e| e.max(1));
        let square = self.step.checked_mul(2);
        let step = square.and_then(|e| e.checked_add(small?));
        let most = self.step.checked_sub(2).ok_or(NumError::Invariant)?;
        let step = step.ok_or(NumError::Invariant)?.min(most).max(least);
        Look::beside(&self.middle.add(&off)?, step)
    }
}

/// Which of two values is the lesser, where they are told apart. L §7.3.
fn told(a: &Enclosure, b: &Enclosure) -> Option<Ordering> {
    if a.hi().order(b.lo()) == Ordering::Less {
        return Some(Ordering::Less);
    }
    (a.lo().order(b.hi()) == Ordering::Greater).then_some(Ordering::Greater)
}

/// The work of [`lower`]: its two series and its mass, whose bits past `bits` are a sum's
/// before the point; none far out. L §7.3 (which only sets what isn't built).
fn lower_work(a: &BigRat, x: &BigRat, bits: u32) -> Result<u64, NumError> {
    let left = bits.checked_sub(depth(a, x, bits)?);
    let left = left.ok_or(NumError::Invariant)?;
    if left == 0 {
        return Ok(LEAST_WORK);
    }
    let point = Argument::Rational(x.clone());
    let mass = mass_work(a, x, total(&[bits, SUM_BITS])?)?;
    if x.compare(a)? == Ordering::Less {
        return work_of(&[mass, rising_work(a, &point, total(&[left, 3])?)?]);
    }
    let (first, sure) = falling_work(a, &point, total(&[left, 3])?)?;
    if sure {
        return work_of(&[mass, first]);
    }
    work_of(&[mass, first, rising_work(a, &point, total(&[bits, 3])?)?])
}

/// The work of [`mass`]: Γ's series, whose terms take a quarter longer than most, and the
/// powers. L §7.3 (which only sets what isn't built).
fn mass_work(a: &BigRat, x: &BigRat, bits: u32) -> Result<u64, NumError> {
    let left = bits.checked_sub(depth(a, x, bits)?);
    let left = left.ok_or(NumError::Invariant)?;
    if left == 0 {
        return Ok(LEAST_WORK);
    }
    let shape_bits = length(series::whole(&a.numer().div_to(a.denom(), Side::Above)?)?)?;
    let precise = total(&[left, shape_bits, GUARD_BITS])?;
    let far = Argument::Rational(BigRat::integer(far_above(a, precise)?));
    let powers = elementary_work(total(&[bits, shape_bits, GUARD_BITS])?)?;
    let series = rising_work(a, &far, precise)?;
    let more = series.checked_div(4).ok_or(NumError::Invariant)?;
    work_of(&[series, more, powers])
}

/// P(a, x), the chance that a gamma of shape a > 0 and scale 1 is at most x > 0, about
/// 2^−`bits` wide.
///
/// - **Far out,** no series: 1 − P(a, x) for x ≥ a, and P(a, x) for x < a, are above 0 and at
///   most c = (x/a)^a·e^(a−x) ≤ 2^−t ([`depth`]). The reason is Chernoff's: for a gamma G and
///   an s of x − a's sign, s < 1, the chance that G passes x on that side is at most
///   E(e^(sG)) / e^(sx) = (1 − s)^(−a)·e^(−sx), and s = 1 − a/x makes that c.
/// - **Below a** it is the mass times K(a, x), an identity (above). K's bits before the point
///   are the mass's guard bits.
/// - **From a on** it is 1 − the mass times (a/x)·A(a, x), where that series serves; else as
///   below a.
///
/// L §5.16, §7.3.
fn lower(a: &BigRat, x: &BigRat, bits: u32) -> Result<Enclosure, NumError> {
    let above = x.compare(a)? != Ordering::Less;
    let depth = depth(a, x, bits)?;
    let left = bits.checked_sub(depth).ok_or(NumError::Invariant)?;
    if left == 0 {
        let part = Enclosure::under_bits(bits)?;
        return if above { one_less(&part) } else { Ok(part) };
    }
    let words = words_for(total(&[bits, 2])?)?;
    let point = Argument::Rational(x.clone());
    if above && let Some(sum) = falling(a, &point, total(&[left, 3])?)? {
        let before = whole_part_bits(&sum)?;
        let mass = mass(a, x, total(&[bits, before, 3])?)?;
        let part = mass.times(&a.mul(&x.recip()?)?)?.product(&sum, words)?;
        return one_less(&part);
    }
    let asked = if above { bits } else { left };
    let sum = rising(a, &point, total(&[asked, 3])?)?;
    let before = whole_part_bits(&sum)?;
    let mass = mass(a, x, total(&[bits, before, 3])?)?;
    mass.product(&sum, words)
}

/// 1 − `part`, at its scale. L §7.3.
pub(super) fn one_less(part: &Enclosure) -> Result<Enclosure, NumError> {
    let one = Enclosure::quotient(&Big::from_u128(1), &Big::from_u128(1), part.words())?;
    one.sub(part)
}

/// The bits an enclosure's high end takes before the point. L §7.3.
pub(super) fn whole_part_bits(e: &Enclosure) -> Result<u32, NumError> {
    let (_, above) = e.whole_numbers()?;
    u32::try_from(above.bits()).map_err(|_| NumError::Invariant)
}

/// x^a·e^(−x) / Γ(a + 1) for a ≥ 0 and x > 0, about 2^−`bits` wide: the Poisson chance of a
/// at a mean of x, and x/a times the gamma's density of shape a at x.
///
/// - **Its size:** it is above 0 and at most c ≤ 2^−t of [`lower`], since Γ(a + 1) is at least
///   ∫ t^a·e^(−t) dt from a on, which is at least a^a·∫ e^(−t) dt = a^a·e^(−a). Where that is
///   under 2^−`bits`, no series.
/// - **Else** it is e^y / (K(a, X) + r) for a whole X > a, exact, with y = a·ln(x/X) + X − x
///   and r = a·Γ(a, X) / (X^a·e^(−X)): Γ(a + 1) = X^a·e^(−X)·(K(a, X) + r).
/// - **The part r left out of K:** 0 ≤ r < a / (X − a), so that much is added at the high end
///   alone. For a ≥ 1, Γ(a, X) = X^(a−1)·e^(−X)·∫ (1 + s/X)^(a−1)·e^(−s) ds, and 1 + s/X ≤
///   e^(s/X) makes the integral at most 1 / (1 − (a − 1)/X), so r ≤ a / (X − a + 1). For
///   a < 1 the bracket is at most 1, so r ≤ a / X. Both are at most a / (X − a).
/// - **X** only decides the width: at [`far_above`] a for the p = `bits` − t bits that show,
///   K(a, X) + r ≥ 2^p, so r doesn't show in the quotient, nor does what e^y is off by, t bits
///   and a few after the point.
///
/// L §5.16, §7.3.
fn mass(a: &BigRat, x: &BigRat, bits: u32) -> Result<Enclosure, NumError> {
    if a.numer().is_negative() || x.numer().is_negative() || x.numer().is_zero() {
        return Err(NumError::Invariant);
    }
    let words = words_for(bits)?;
    let depth = depth(a, x, bits)?;
    let left = bits.checked_sub(depth).ok_or(NumError::Invariant)?;
    if left == 0 {
        return Enclosure::under_bits(bits);
    }
    let shape_bits = length(series::whole(&a.numer().div_to(a.denom(), Side::Above)?)?)?;
    let precise = total(&[left, shape_bits, GUARD_BITS])?;
    let far = BigRat::integer(far_above(a, precise)?);
    let sum = rising(a, &Argument::Rational(far.clone()), precise)?;
    let left_out = a.mul(&far.add(&a.neg()?)?.recip()?)?;
    let left_out = Enclosure::rational(&left_out, sum.words())?;
    let gamma = sum.with_tail_above(left_out.hi())?;
    let (_, ceil) = exponent((a, x), &far, GUARD_BITS)?.whole_numbers()?;
    let own = bits_before_point(&ceil)?;
    let finer = total(&[own, depth, shape_bits, GUARD_BITS, 1])?;
    let y = exponent((a, x), &far, finer)?;
    let power = series::power_of(&y, total(&[depth, GUARD_BITS])?)?;
    power.divided_by(&gamma, words)
}

/// y = a·ln(x/X) + X − x of [`mass`], X being `far`: the logarithm's enclosure 2^−`bits` wide,
/// so y's a × 2^−`bits`. L §7.3.
fn exponent((a, x): (&BigRat, &BigRat), far: &BigRat, bits: u32) -> Result<Enclosure, NumError> {
    let log = series::ln(&x.mul(&far.recip()?)?, bits)?.times(a)?;
    let rest = far.add(&x.neg()?)?;
    log.add(&Enclosure::rational(&rest, log.words())?)
}

/// A t of at most `bits` with c ≤ 2^−t for the c of [`lower`]: from the whole number at or
/// below −ln c = x − a − a·ln(x/a) ≥ 0, x itself at a = 0, and log₂ e > 36/25. L §7.3.
fn depth(a: &BigRat, x: &BigRat, bits: u32) -> Result<u32, NumError> {
    let floor = if a.numer().is_zero() {
        x.numer().div_floor(x.denom())?
    } else {
        let above = a.numer().div_to(a.denom(), Side::Above)?;
        // a shape past 64 bits has no series, but its far tail needs none
        let own = u32::try_from(above.bits()).map_err(|_| series::TOO_LONG)?;
        let fine = total(&[own, GUARD_BITS])?;
        let log = series::ln(&x.mul(&a.recip()?)?, fine)?.times(a)?;
        let rest = Enclosure::rational(&x.add(&a.neg()?)?, log.words())?;
        rest.sub(&log)?.whole_numbers()?.0
    };
    series::bits_under(&floor, (36, 25), bits)
}

/// A whole X from which on −ln c of [`lower`] is at least l = [`nats`]: X ≥ a + l + √(2·a·l).
/// At x = a·(1 + h) it is a·(h − ln(1 + h)), which grows with h. With s = √(2l/a), X stands at
/// an h of s + s²/2 or more, and there ln(1 + s + s²/2) ≤ s, since e^s ≥ 1 + s + s²/2: so it is
/// at least a·s²/2 = l. At a = 0 it is X ≥ l. L §7.3.
fn far_above(a: &BigRat, bits: u32) -> Result<Big, NumError> {
    let (whole, l) = (a.numer().div_to(a.denom(), Side::Above)?, nats(bits)?);
    let root = whole.mul(&l)?.mul(&Big::from_u128(2))?.iroot(2)?;
    whole.add(&l)?.add(&root)?.add(&Big::from_u128(1))
}

/// `bits` × 7/10 rounded up, more than ln 2^`bits`: ln 2 < 7/10. L §7.3.
fn nats(bits: u32) -> Result<Big, NumError> {
    Big::from_u128(bits.into())
        .mul(&Big::from_u128(7))?
        .div_to(&Big::from_u128(10), Side::Above)
}

#[cfg(test)]
mod tests {
    use super::{Gamma, far_above, mass};
    use crate::num::NumError;
    use crate::num::big::{Big, BigRat, Side};

    fn rat(n: i128) -> BigRat {
        BigRat::integer(Big::from_i128(n))
    }

    /// The enclosure's ends of 60 bits, in units of 2^−60, each taken outward.
    fn ends(v: &Gamma) -> (i128, i128) {
        let e = v.enclosure(60).expect("an enclosure");
        let one = e.one().expect("a scale");
        let units = |end: &Big, side| {
            let raised = end.mul(&Big::pow(2, 60).expect("2^60")).expect("raised");
            let units = raised.div_to(&one, side).expect("units");
            units.to_i128().expect("a small end")
        };
        (units(e.lo(), Side::Below), units(e.hi(), Side::Above))
    }

    #[test]
    fn far_out_there_is_no_series() {
        // L §7.3: past the reach a tail is under a unit, on its own side; from a + l + √(2al)
        // + 1 on, with l = 42 nats for 60 bits: 3 + 42 + 15 + 1
        let far = far_above(&rat(3), 60).expect("a whole number");
        assert_eq!(far, Big::from_u128(61), "from 61 on");
        let one = 1 << 60;
        let rows = [
            (3, 61, (one - 1, one)),
            (3, 200, (one - 1, one)),
            (500, 1, (0, 1)),
        ];
        for (a, x, expected) in rows {
            let (a, x) = (rat(a), rat(x));
            let v = Gamma::Lower { a, x };
            assert_eq!(ends(&v), expected, "{v:?}");
        }
        for (a, x) in [(3, 61), (500, 1), (0, 200)] {
            let (a, x) = (rat(a), rat(x));
            let v = Gamma::Mass { a, x };
            assert_eq!(ends(&v), (0, 1), "{v:?}");
        }
    }

    #[test]
    fn the_top_over_the_shape_is_held() {
        // L §7.3: x^a·e^(−x)/Γ(a) over the shape a: at least its value at each shape inside, at
        // most a little over the best of a fine grid, and a few units wide
        let part = |n: i128, d: i128| BigRat::from_reduced_i128(n, d);
        let rows = [
            (part(2, 1), part(2, 1), part(3, 1)),
            (part(1, 1000), part(1, 1000), part(1, 2)),
            (part(40, 1), part(121, 3), part(41, 1)),
            // the top under the interval, and over it
            (part(2, 1), part(14, 5), part(3, 1)),
            (part(2, 1), part(2, 1), part(9, 4)),
        ];
        for (x, low, high) in rows {
            let top = Gamma::Top {
                x: x.clone(),
                low: low.clone(),
                high: high.clone(),
            };
            let (least, most) = ends(&top);
            let wide = most.checked_sub(least).expect("small");
            assert!(wide <= 16, "{x:?}: {wide} units");
            let step = high.add(&low.neg().expect("-")).expect("a width");
            let step = step.mul(&part(1, 64)).expect("a step");
            let mut a = low;
            let mut best = 0;
            for _ in 0..=64 {
                let own = mass(&a, &x, 80).and_then(|v| v.times(&a)).expect("a value");
                let one = own.one().expect("a scale");
                let raised = own.lo().mul(&Big::pow(2, 60).expect("2^60"));
                let units = raised.expect("raised").div_to(&one, Side::Below);
                best = best.max(units.expect("units").to_i128().expect("small"));
                a = a.add(&step).expect("the next");
            }
            assert!(best <= most, "{x:?}: {best} is over {most}");
            // the grid's best is within 1/128 of the width of the top, so 1 part in 1 000
            let near = best.checked_div_euclid(1_000).expect("a part");
            let bound = best.checked_add(near).expect("small");
            assert!(least <= bound, "{x:?}: {least} is far over {best}");
        }
    }

    #[test]
    fn a_shape_or_a_point_out_of_range_is_an_invariant() {
        for (a, x) in [(-1, 1), (1, 0), (1, -1)] {
            let (a, x) = (rat(a), rat(x));
            let v = Gamma::Mass { a, x };
            assert_eq!(v.enclosure(64), Err(NumError::Invariant), "{v:?}");
        }
    }
}
