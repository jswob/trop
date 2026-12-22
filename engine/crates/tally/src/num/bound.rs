//! The error bound of a number that rests on rounded transcendentals: an interval that holds its true real value.
//! Spec: L §7.3 (the error bound: each rounded value r widened to [r − u/2, r + u/2]).
//! Twin: engine/tools/refcore/values.py (`Num`'s `enc`).
//! Invariants: the interval's ends are exact rationals, uncapped, since they are no value at a
//! key (L §7.1); a number that rests on no rounded transcendental carries no `Bound` at all.

use super::big::BigRat;
use super::rational::{Num, NumError};

/// The interval that holds a number's true real value, or none that does. L §7.3.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bound(Held);

/// What a [`Bound`] holds.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Held {
    /// The true value lies between the two, ends included.
    Within {
        /// The low end.
        lo: BigRat,
        /// The high end.
        hi: BigRat,
    },
    /// No interval holds it: an operation has no value somewhere in its operands' intervals.
    Unbounded,
}

impl Bound {
    /// The bound of a value `r` rounded to `step`: [r − u/2, r + u/2]. L §7.3.
    ///
    /// # Errors
    ///
    /// A number error of the kernel's own.
    pub fn around(r: &Num, step: &Num) -> Result<Bound, NumError> {
        let (r, half) = (r.to_big(), half_of(step)?);
        Ok(Bound(Held::Within {
            lo: r.add(&half.neg()?)?,
            hi: r.add(&half)?,
        }))
    }

    /// The bound of a value no interval holds. L §7.3.
    #[must_use]
    pub fn unbounded() -> Bound {
        Bound(Held::Unbounded)
    }
}

/// Half of a step. L §7.3.
fn half_of(step: &Num) -> Result<BigRat, NumError> {
    step.to_big().mul(&BigRat::from_reduced_i128(1, 2))
}

#[cfg(test)]
mod tests {
    use super::{Bound, Held};
    use crate::num::Num;

    #[test]
    fn a_rounded_value_is_widened_by_half_its_step() {
        // L §7.3: 2.718 to 0.001 lies in [2.7175, 2.7185]
        let q = |n, d| Num::ratio(n, d).expect("a fraction");
        let (r, step) = (q(2_718, 1_000), q(1, 1_000));
        let want = Bound(Held::Within {
            lo: q(27_175, 10_000).to_big(),
            hi: q(27_185, 10_000).to_big(),
        });
        assert_eq!(Bound::around(&r, &step), Ok(want), "2.718 ± 0.0005");
    }
}
