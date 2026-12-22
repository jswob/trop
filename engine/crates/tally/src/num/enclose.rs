//! An enclosure: two whole numbers at a binary scale that hold a real value between them.
//! Spec: L §7.3 (a transcendental is decided by interval arithmetic).
//! Twin: engine/tools/refcore/reals.py (`fi`, `iadd`, `imul`, `imulq`).
//! Invariants: `lo / 2^V ≤ x ≤ hi / 2^V` for the value x it stands for, V = 32 × `words`;
//! every operation rounds outward, the low end below and the high end above, so its result
//! holds the result of any two values its operands hold; two enclosures meet only at one scale.
//!
//! No rounding error is ever counted here. An operation that loses bits gives a wider
//! enclosure, never a wrong one, so what a caller proves from the ends is proven whatever scale
//! it chose. "A unit" is 2^−V.

use super::NumError;
use super::big::{Big, BigRat, Side};
use core::cmp::Ordering;

/// The bits of one word of the scale.
const WORD_BITS: u32 = 32;

/// Two ends around a real value, at the scale 2^(32 × `words`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Enclosure {
    /// The low end, in units.
    lo: Big,
    /// The high end, in units.
    hi: Big,
    /// The scale, in 32-bit words after the point.
    words: u32,
}

impl Enclosure {
    /// The quotient `n ÷ d` of two whole numbers, `d` positive: the two whole numbers of units
    /// around it, or one twice when it is one. L §7.3.
    pub(super) fn quotient(n: &Big, d: &Big, words: u32) -> Result<Enclosure, NumError> {
        let raised = n.raise(words)?;
        Ok(Enclosure {
            lo: raised.div_to(d, Side::Below)?,
            hi: raised.div_to(d, Side::Above)?,
            words,
        })
    }

    /// The rational `q`. L §7.3.
    pub(super) fn rational(q: &BigRat, words: u32) -> Result<Enclosure, NumError> {
        Enclosure::quotient(q.numer(), q.denom(), words)
    }

    /// A value above 0 and below one unit. L §7.3.
    pub(super) fn under_a_unit(words: u32) -> Enclosure {
        Enclosure {
            lo: Big::zero(),
            hi: Big::from_u128(1),
            words,
        }
    }

    /// A value above 0 and at most 2^−`bits`, at the fewest words that hold `bits`: its high end
    /// is what is proven, which may be many units. L §7.3.
    pub(super) fn under_bits(bits: u32) -> Result<Enclosure, NumError> {
        let words = words_for(bits)?;
        let over = bits_of(words)?
            .checked_sub(bits)
            .ok_or(NumError::Invariant)?;
        Ok(Enclosure {
            lo: Big::zero(),
            hi: Big::from_u128(2).power(over)?,
            words,
        })
    }

    /// The square root of the rational `x`, 0 or more. With a = ⌊x × 4^V⌋ and r = ⌊√a⌋:
    /// r ≤ √x × 2^V, and √x × 2^V < r + 1 since x × 4^V < a + 1 ≤ (r + 1)². L §7.3.
    pub(super) fn root(x: &BigRat, words: u32) -> Result<Enclosure, NumError> {
        let twice = words.checked_mul(2).ok_or(NumError::Invariant)?;
        let lo = x.numer().raise(twice)?.div_floor(x.denom())?.iroot(2)?;
        let hi = lo.add(&Big::from_u128(1))?;
        Ok(Enclosure { lo, hi, words })
    }

    /// The square root of a value of 0 or more (else `ENGINE-INVARIANT`): at each end e, in
    /// units, √(e / 2^V) × 2^V = √(e × 2^V), taken down at the low end and over at the high
    /// one, as [`Enclosure::root`] does. L §7.3.
    pub(super) fn square_root(&self) -> Result<Enclosure, NumError> {
        let lo = self.lo.raise(self.words)?.iroot(2)?;
        let hi = self
            .hi
            .raise(self.words)?
            .iroot(2)?
            .add(&Big::from_u128(1))?;
        let words = self.words;
        Ok(Enclosure { lo, hi, words })
    }

    /// (m − 1) / (m + 1) for this m, above −1: it grows with m, so its ends are at m's ends.
    /// L §7.3 (the argument of ln's series).
    pub(super) fn less_over_more(&self) -> Result<Enclosure, NumError> {
        let one = self.one()?;
        let at = |end: &Big| Enclosure::quotient(&end.sub(&one)?, &end.add(&one)?, self.words);
        let (low, high) = (at(&self.lo)?, at(&self.hi)?);
        Ok(Enclosure {
            lo: low.lo,
            hi: high.hi,
            words: self.words,
        })
    }

    /// The low end, in units. L §7.3.
    pub(super) fn lo(&self) -> &Big {
        &self.lo
    }

    /// The high end, in units. L §7.3.
    pub(super) fn hi(&self) -> &Big {
        &self.hi
    }

    /// The scale, in 32-bit words. L §7.3.
    pub(super) fn words(&self) -> u32 {
        self.words
    }

    /// The units in 1: 2^V. L §7.3.
    pub(super) fn one(&self) -> Result<Big, NumError> {
        Big::from_u128(1).raise(self.words)
    }

    /// The sum with `o`, exact at the ends. L §7.3.
    pub(super) fn add(&self, o: &Enclosure) -> Result<Enclosure, NumError> {
        Ok(Enclosure {
            lo: self.lo.add(&o.lo)?,
            hi: self.hi.add(&o.hi)?,
            words: self.shared(o)?,
        })
    }

    /// The difference from `o`, exact at the ends: the least less the greatest, the greatest
    /// less the least. L §7.3.
    pub(super) fn sub(&self, o: &Enclosure) -> Result<Enclosure, NumError> {
        self.add(&o.neg()?)
    }

    /// The negative, its ends exchanged. L §7.3.
    pub(super) fn neg(&self) -> Result<Enclosure, NumError> {
        Ok(Enclosure {
            lo: self.hi.neg()?,
            hi: self.lo.neg()?,
            words: self.words,
        })
    }

    /// The product with `o`, where neither goes below 0: then the least product is the low
    /// ends' and the greatest the high ends'. An end below 0 is `ENGINE-INVARIANT`. L §7.3.
    pub(super) fn mul(&self, o: &Enclosure) -> Result<Enclosure, NumError> {
        if self.lo.is_negative() || o.lo.is_negative() {
            return Err(NumError::Invariant);
        }
        Ok(Enclosure {
            lo: self.lo.mul(&o.lo)?.lower(self.words, Side::Below)?,
            hi: self.hi.mul(&o.hi)?.lower(self.words, Side::Above)?,
            words: self.shared(o)?,
        })
    }

    /// The product with the rational `q`, of any sign: below 0 it exchanges the ends. L §7.3.
    pub(super) fn times(&self, q: &BigRat) -> Result<Enclosure, NumError> {
        let (least, greatest) = if q.numer().is_negative() {
            (&self.hi, &self.lo)
        } else {
            (&self.lo, &self.hi)
        };
        Ok(Enclosure {
            lo: least.mul(q.numer())?.div_to(q.denom(), Side::Below)?,
            hi: greatest.mul(q.numer())?.div_to(q.denom(), Side::Above)?,
            words: self.words,
        })
    }

    /// The product with `n / d`, `n` 0 or more and `d` positive, the fraction not reduced: a
    /// series' step from one term to the next. L §7.3.
    pub(super) fn by_fraction(&self, n: &Big, d: &Big) -> Result<Enclosure, NumError> {
        Ok(Enclosure {
            lo: self.lo.mul(n)?.div_to(d, Side::Below)?,
            hi: self.hi.mul(n)?.div_to(d, Side::Above)?,
            words: self.words,
        })
    }

    /// The product with `o`, which may stand at another scale, at the scale of `words` words,
    /// at most the two scales together. Neither goes below 0, as in [`Enclosure::mul`]. L §7.3.
    pub(super) fn product(&self, o: &Enclosure, words: u32) -> Result<Enclosure, NumError> {
        if self.lo.is_negative() || o.lo.is_negative() {
            return Err(NumError::Invariant);
        }
        let both = self.words.checked_add(o.words);
        let past = both
            .and_then(|sum| sum.checked_sub(words))
            .ok_or(NumError::Invariant)?;
        Ok(Enclosure {
            lo: self.lo.mul(&o.lo)?.lower(past, Side::Below)?,
            hi: self.hi.mul(&o.hi)?.lower(past, Side::Above)?,
            words,
        })
    }

    /// The quotient by `o` at the scale of `words` words, for a value of 0 or more and an `o`
    /// above 0, both checked: the least is the low end over o's high one. With the ends in
    /// units of their own scales, (n / 2^V) / (d / 2^U) × 2^W = n × 2^(U + W) / (d × 2^V).
    /// L §7.3.
    pub(super) fn divided_by(&self, o: &Enclosure, words: u32) -> Result<Enclosure, NumError> {
        if self.lo.is_negative() || o.lo.is_negative() || o.lo.is_zero() {
            return Err(NumError::Invariant);
        }
        let raised = o.words.checked_add(words).ok_or(NumError::Invariant)?;
        let at =
            |n: &Big, d: &Big, side: Side| n.raise(raised)?.div_to(&d.raise(self.words)?, side);
        Ok(Enclosure {
            lo: at(&self.lo, &o.hi, Side::Below)?,
            hi: at(&self.hi, &o.lo, Side::Above)?,
            words,
        })
    }

    /// The size of the value: itself where it is 0 or more, its negative where it is 0 or
    /// less, and from 0 to the farther end where it may be either. L §7.3.
    pub(super) fn size(&self) -> Result<Enclosure, NumError> {
        if !self.lo.is_negative() {
            return Ok(self.clone());
        }
        let turned = self.neg()?;
        if !turned.lo.is_negative() {
            return Ok(turned);
        }
        let farther = if turned.hi.order(&self.hi) == Ordering::Less {
            self.hi.clone()
        } else {
            turned.hi
        };
        Ok(Enclosure {
            lo: Big::zero(),
            hi: farther,
            words: self.words,
        })
    }

    /// Whether the value may be on either side of 0. L §7.3.
    pub(super) fn straddles(&self) -> bool {
        self.lo.is_negative() && !self.hi.is_negative() && !self.hi.is_zero()
    }

    /// Its two ends, each as an enclosure of that one number. L §7.3.
    pub(super) fn ends(&self) -> (Enclosure, Enclosure) {
        let at = |end: &Big| Enclosure {
            lo: end.clone(),
            hi: end.clone(),
            words: self.words,
        };
        (at(&self.lo), at(&self.hi))
    }

    /// From this value's low end to `o`'s high one, for a value known to lie between the two.
    /// L §7.3.
    pub(super) fn up_to(&self, o: &Enclosure) -> Result<Enclosure, NumError> {
        Ok(Enclosure {
            lo: self.lo.clone(),
            hi: o.hi.clone(),
            words: self.shared(o)?,
        })
    }

    /// The quotient by the positive whole number `k`. L §7.3.
    pub(super) fn over(&self, k: &Big) -> Result<Enclosure, NumError> {
        Ok(Enclosure {
            lo: self.lo.div_to(k, Side::Below)?,
            hi: self.hi.div_to(k, Side::Above)?,
            words: self.words,
        })
    }

    /// The sum with a truncated series' tail of either sign, at most `by` units in size: that
    /// much more at each end. L §7.3.
    pub(super) fn with_tail(&self, by: &Big) -> Result<Enclosure, NumError> {
        Ok(Enclosure {
            lo: self.lo.sub(by)?,
            hi: self.hi.add(by)?,
            words: self.words,
        })
    }

    /// The sum with a truncated series' tail of 0 to `by` units: that much more at the high
    /// end alone, so a value of 0 or more keeps a low end of 0 or more. L §7.3.
    pub(super) fn with_tail_above(&self, by: &Big) -> Result<Enclosure, NumError> {
        Ok(Enclosure {
            lo: self.lo.clone(),
            hi: self.hi.add(by)?,
            words: self.words,
        })
    }

    /// The whole numbers around the value: one at most the low end, one at least the high end.
    /// L §7.3.
    pub(super) fn whole_numbers(&self) -> Result<(Big, Big), NumError> {
        Ok((
            self.lo.lower(self.words, Side::Below)?,
            self.hi.lower(self.words, Side::Above)?,
        ))
    }

    /// The same value at the scale of `words` words: exact at a finer one, outward at a
    /// coarser one. L §7.3.
    pub(super) fn rescale(&self, words: u32) -> Result<Enclosure, NumError> {
        if let Some(finer) = words.checked_sub(self.words) {
            return Ok(Enclosure {
                lo: self.lo.raise(finer)?,
                hi: self.hi.raise(finer)?,
                words,
            });
        }
        let coarser = self.words.checked_sub(words).ok_or(NumError::Invariant)?;
        Ok(Enclosure {
            lo: self.lo.lower(coarser, Side::Below)?,
            hi: self.hi.lower(coarser, Side::Above)?,
            words,
        })
    }

    /// The scale two operands share; two scales are `ENGINE-INVARIANT`. L §7.3.
    fn shared(&self, o: &Enclosure) -> Result<u32, NumError> {
        if self.words != o.words {
            return Err(NumError::Invariant);
        }
        Ok(self.words)
    }
}

/// The fewest words that hold `bits` bits. L §7.3 (an enclosure's scale).
pub(super) fn words_for(bits: u32) -> Result<u32, NumError> {
    let whole = bits.checked_div(WORD_BITS).ok_or(NumError::Invariant)?;
    let rest = bits.checked_rem(WORD_BITS).ok_or(NumError::Invariant)?;
    if rest == 0 {
        return Ok(whole);
    }
    whole.checked_add(1).ok_or(NumError::Invariant)
}

/// The bits a scale of `words` words has after the point. L §7.3.
pub(super) fn bits_of(words: u32) -> Result<u32, NumError> {
    words.checked_mul(WORD_BITS).ok_or(NumError::Invariant)
}

/// The sum of a working scale's parts, each a number of bits. L §7.3.
pub(super) fn total(parts: &[u32]) -> Result<u32, NumError> {
    parts
        .iter()
        .try_fold(0_u32, |sum, part| sum.checked_add(*part))
        .ok_or(NumError::Invariant)
}

/// The bits of `q`'s numerator less its denominator's: 2^(level − 1) < |q| < 2^(level + 1)
/// for a q that isn't 0. L §7.3.
pub(super) fn level(q: &BigRat) -> Result<i64, NumError> {
    let lengths = (
        i64::try_from(q.numer().bits()),
        i64::try_from(q.denom().bits()),
    );
    let (Ok(top), Ok(bottom)) = lengths else {
        return Err(NumError::Invariant);
    };
    top.checked_sub(bottom).ok_or(NumError::Invariant)
}

/// The bit length of `v`: the least e with v < 2^e. L §7.3.
pub(super) fn length(v: u64) -> Result<u32, NumError> {
    u64::BITS
        .checked_sub(v.leading_zeros())
        .ok_or(NumError::Invariant)
}

/// The bits the size of `q` takes before the point: an e ≥ 0 with |q| < 2^e, since the
/// numerator is below 2^bits and the denominator at least 2^(bits − 1). L §7.3.
pub(super) fn whole_bits(q: &BigRat) -> Result<u32, NumError> {
    let above = q.numer().bits().checked_add(1).ok_or(NumError::Invariant)?;
    match above.checked_sub(q.denom().bits()) {
        Some(bits) => u32::try_from(bits).map_err(|_| NumError::Invariant),
        None => Ok(0),
    }
}

/// Whether the enclosure's value is certainly at most ½: twice its high end is at most 1.
/// L §7.3 (the condition of the series' tail bounds).
pub(super) fn within_half(e: &Enclosure) -> Result<bool, NumError> {
    Ok(e.hi().add(e.hi())?.order(&e.one()?) != Ordering::Greater)
}

#[cfg(test)]
mod tests {
    use super::{Enclosure, bits_of, length, total, whole_bits, within_half, words_for};
    use crate::num::NumError;
    use crate::num::big::{Big, BigRat};

    fn rat(n: i128, d: i128) -> BigRat {
        BigRat::new(&Big::from_i128(n), &Big::from_i128(d)).expect("a fraction")
    }

    fn at(n: i128, d: i128) -> Enclosure {
        Enclosure::rational(&rat(n, d), 1).expect("an enclosure")
    }

    /// The ends in units, for values small enough to read.
    fn ends(e: &Enclosure) -> (i128, i128) {
        let end = |b: &Big| b.to_i128().expect("a small end");
        (end(e.lo()), end(e.hi()))
    }

    /// ⌊2^32 / 3⌋, the units in 1/3 at one word.
    const THIRD: i128 = 1_431_655_765;

    #[test]
    fn a_rational_lies_between_its_ends() {
        // L §7.3: outward on both signs; a whole number of units is held exactly
        assert_eq!(ends(&at(1, 3)), (THIRD, THIRD + 1), "1/3");
        assert_eq!(ends(&at(-1, 3)), (-THIRD - 1, -THIRD), "-1/3");
        assert_eq!(ends(&at(-5, 2)), (-10_737_418_240, -10_737_418_240), "-5/2");
        assert_eq!(ends(&Enclosure::under_a_unit(1)), (0, 1), "under a unit");
        let proven = Enclosure::under_bits(30).expect("two ends");
        assert_eq!(ends(&proven), (0, 4), "at most 2^−30, not 2^−32");
    }

    #[test]
    fn each_operation_rounds_outward() {
        let (third, seventh) = (at(1, 3), at(1, 7));
        let (t, s) = (THIRD, 613_566_756);
        assert_eq!(
            ends(&third.add(&seventh).expect("sum")),
            (t + s, t + s + 2),
            "1/3 + 1/7"
        );
        assert_eq!(
            ends(&third.sub(&seventh).expect("difference")),
            (t - s - 1, t + 1 - s),
            "1/3 - 1/7"
        );
        assert_eq!(
            ends(&third.mul(&seventh).expect("product")),
            (204_522_251, 204_522_253),
            "1/3 × 1/7"
        );
        assert_eq!(
            ends(&third.times(&rat(-2, 5)).expect("× -2/5")),
            (-572_662_307, -572_662_306),
            "1/3 × -2/5 exchanges the ends"
        );
        assert_eq!(
            ends(&third.over(&Big::from_i128(5)).expect("÷ 5")),
            (286_331_153, 286_331_154),
            "1/3 ÷ 5"
        );
        let four = Big::from_i128(4);
        assert_eq!(
            ends(&third.with_tail(&four).expect("a tail")),
            (t - 4, t + 5),
            "4 units more at each end"
        );
        assert_eq!(
            ends(&third.with_tail_above(&four).expect("a tail above")),
            (t, t + 5),
            "4 units more at the high end"
        );
        let around = |n, d| at(n, d).whole_numbers().expect("whole numbers");
        let pair = |low, high| (Big::from_i128(low), Big::from_i128(high));
        assert_eq!(around(-7, 3), pair(-3, -2), "around -7/3");
        assert_eq!(around(4, 1), pair(4, 4), "around 4");
        assert_eq!(
            at(-1, 3).mul(&seventh),
            Err(NumError::Invariant),
            "a product below 0 isn't one it takes"
        );
        assert_eq!(
            seventh.mul(&at(-1, 3)),
            Err(NumError::Invariant),
            "on either side"
        );
    }

    #[test]
    fn a_square_root_lies_in_its_unit() {
        let two = Enclosure::root(&rat(2, 1), 1).expect("√2");
        assert_eq!(ends(&two), (6_074_000_999, 6_074_001_000), "√2 × 2^32");
        let exact = Enclosure::root(&rat(9, 4), 1).expect("√2.25");
        assert_eq!(ends(&exact), (6_442_450_944, 6_442_450_945), "√2.25");
        // of an enclosure: the low end's root down, the high end's over
        let of = |n, d| ends(&at(n, d).square_root().expect("a root"));
        assert_eq!(of(9, 4), (6_442_450_944, 6_442_450_945), "√2.25");
        assert_eq!(of(1, 3), (2_479_700_524, 2_479_700_526), "√(1/3)");
        assert_eq!(at(-1, 3).square_root(), Err(NumError::Invariant), "√(-1/3)");
    }

    #[test]
    fn a_logarithm_s_series_argument_is_taken_at_both_ends() {
        // L §7.3: (m - 1) / (m + 1) grows with m
        let of = |n, d| ends(&at(n, d).less_over_more().expect("z"));
        assert_eq!(of(3, 2), (858_993_459, 858_993_460), "1/5 from 3/2");
        assert_eq!(of(1, 1), (0, 0), "0 from 1");
        let wide = at(1, 1).with_tail_above(&Big::from_i128(1 << 31));
        let z = wide.and_then(|m| m.less_over_more()).expect("z");
        assert_eq!(ends(&z), (0, 858_993_460), "0 to 1/5 from 1 to 3/2");
    }

    #[test]
    fn a_scale_changes_outward_and_two_never_mix() {
        let fine = Enclosure::rational(&rat(-1, 3), 3).expect("-1/3");
        assert_eq!(fine.rescale(1).expect("coarser"), at(-1, 3), "coarser");
        let coarse = at(-1, 3);
        let back = coarse.rescale(3).expect("finer").rescale(1).expect("back");
        assert_eq!(back, coarse, "a finer scale is exact");
        assert_eq!(coarse.add(&fine), Err(NumError::Invariant), "two scales");
        assert_eq!(fine.words(), 3, "its words");
    }

    #[test]
    fn a_product_and_a_quotient_cross_scales_outward() {
        // L §7.3: 1/3 at one word and 1/7 at three, their product and quotient at two and one
        let seventh = Enclosure::rational(&rat(1, 7), 3).expect("1/7");
        let product = at(1, 3).product(&seventh, 2).expect("1/21");
        let third = i128::from(1_u32 << 31).checked_mul(1 << 33).expect("2^64");
        let exact = third.checked_div(21).expect("2^64 / 21");
        let (lo, hi) = ends(&product);
        assert!(lo <= exact && exact < hi, "{lo} to {hi} hold {exact}");
        assert!(
            hi - lo < 1 << 31,
            "no wider than 1/3 is known: {lo} to {hi}"
        );
        let quotient = seventh.divided_by(&at(1, 3), 1).expect("3/7");
        assert_eq!(ends(&quotient), (1_840_700_268, 1_840_700_271), "3/7");
        let zero = at(1, 3).divided_by(&at(0, 1), 1);
        assert_eq!(zero, Err(NumError::Invariant), "over 0");
        let below = at(-1, 3).product(&seventh, 1);
        assert_eq!(below, Err(NumError::Invariant), "below 0");
        let past = at(1, 3).product(&seventh, 5);
        assert_eq!(past, Err(NumError::Invariant), "finer than both scales");
        let step = at(1, 1).by_fraction(&Big::from_u128(2), &Big::from_u128(6));
        assert_eq!(step.map(|e| ends(&e)), Ok((THIRD, THIRD + 1)), "1 × 2/6");
    }

    #[test]
    fn a_size_is_taken_from_either_side_of_0() {
        let about = |n, by: u128| at(n, 1).with_tail(&Big::from_u128(by)).expect("a tail");
        let size = |e: &Enclosure| ends(&e.size().expect("a size"));
        let one = 1_i128 << 32;
        assert_eq!(size(&about(-1, 5)), (one - 5, one + 5), "below 0");
        assert_eq!(size(&about(1, 5)), (one - 5, one + 5), "above 0");
        assert_eq!(size(&about(0, 5)), (0, 5), "either side of 0");
        let more_above = about(0, 5).with_tail_above(&Big::from_u128(2)).expect("7");
        assert_eq!(size(&more_above), (0, 7), "farther above 0");
        let straddling = [about(0, 5), about(1, 5), about(-1, 5), at(0, 1)];
        let got: Vec<bool> = straddling.iter().map(Enclosure::straddles).collect();
        assert_eq!(got, [true, false, false, false], "only the first");
        let (low, high) = about(0, 5).ends();
        assert_eq!(
            (ends(&low), ends(&high)),
            ((-5, -5), (5, 5)),
            "its two ends"
        );
        let across = low.up_to(&high).expect("one scale");
        assert_eq!(across, about(0, 5), "and back");
    }

    #[test]
    fn the_sizes_bound_the_values() {
        assert_eq!(words_for(0), Ok(0), "0 bits");
        assert_eq!(words_for(32), Ok(1), "32 bits");
        assert_eq!(words_for(33), Ok(2), "33 bits");
        assert_eq!(bits_of(3), Ok(96), "3 words");
        assert_eq!(total(&[1, 2, 40]), Ok(43), "a sum");
        assert_eq!(total(&[u32::MAX, 1]), Err(NumError::Invariant), "too many");
        assert_eq!(length(0), Ok(0), "0 < 2^0");
        assert_eq!(length(8), Ok(4), "8 < 2^4");
        assert_eq!(whole_bits(&rat(7, 1)), Ok(3), "7 < 2^3");
        assert_eq!(whole_bits(&rat(-9, 2)), Ok(3), "4.5 < 2^3");
        assert_eq!(whole_bits(&rat(1, 1000)), Ok(0), "0.001 < 2^0");
        assert_eq!(within_half(&at(1, 2)), Ok(true), "½");
        let unit = Big::from_i128(1);
        let above = at(1, 2).with_tail_above(&unit).expect("½ and a unit");
        assert_eq!(within_half(&above), Ok(false), "½ and a unit");
    }
}
