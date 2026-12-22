//! Fuzz target `real`: a transcendental of the kernel (`tally::num::Real`: `exp`, `ln`, `sqrt`,
//! `pow`, then a × E + b) rounded to a step. The input is text, read leniently so that every
//! mutation is a case: the function's name (its first letter; `pow` for any other), then x, q, a,
//! b and the step, each a decimal or a fraction of two (`pow 6.25 1/2 1 0 1/5`); a field left
//! out has its default.
//!
//! The oracle is the kernel's promise (pick P19 of M6, issue #267; L §7.3): a value on an edge of
//! its cell, or more than 2^−cap from every edge, is answered, any other is `Undecided`.
//!
//! - The enclosures at two precisions meet, each at most 2^(8 − bits) wide, and the answer lies
//!   in both: an exact one itself, any other by its cell, half a step to each side.
//! - The answer is a whole number of steps, and an answer at the low cap is the run's too.
//! - `Undecided` comes only with an edge that close, by an enclosure finer than the cap.
//! - `NumError::Invariant`, a panic or a hang is a finding (DONE gate 9).
//!
//! **The low cap is 1 024 bits,** not lower: near a low cap the kernel's loop can run very long
//! on a shape no run reaches (the review of G1's fix, finding 2). The run's own cap,
//! `CAP_BITS`, is asked where the low one answers; a value within 2^−1024 of an edge would take
//! it seconds. **The length of a field is bounded** (`FIELD`), and values of many hundred digits
//! are left out (`LONG`), so an input takes well under a second; and no b or step has the 1 024
//! factors of 2 that would put a value exactly at the low cap's limit, the review's shape.

#![no_main]

use libfuzzer_sys::fuzz_target;
use std::cmp::Ordering;
use tally::num::{CAP_BITS, Mode, Num, NumError, Real, Rounded};

/// The cap each value is judged at first, in bits.
const LOW_CAP: u32 = 1_024;
/// The two enclosures' precisions; the finer is past the low cap, to judge a refusal there.
const COARSE: u32 = 64;
const FINE: u32 = 1_100;
/// The most digits read before and after the point of each side of a field: the edge table's
/// inputs stand 1e-60 off.
const FIELD: usize = 72;

/// The sizes left out, in bits before the point, by `length`'s estimate, about twice the true
/// size at most: a value this long yet under the digit cap (13 607 bits) takes a second, and a run's
/// figures are far shorter. A longer one is refused at once, and that is a case.
const LONG: std::ops::Range<i64> = 2_000..28_000;

type Outcome<T> = Result<T, NumError>;

/// One side of a field as a decimal: its digits, at most `FIELD` before its first point and
/// `FIELD` after.
fn decimal(side: &str) -> Outcome<Num> {
    let (before, after) = side.split_once('.').unwrap_or((side, ""));
    let digits = |s: &str| -> String { s.chars().filter(char::is_ascii_digit).take(FIELD).collect() };
    let (before, after) = (digits(before), digits(after));
    let before = if before.is_empty() { "0".to_owned() } else { before };
    if after.is_empty() {
        return Num::parse_decimal(&before);
    }
    Num::parse_decimal(&format!("{before}.{after}"))
}

/// A field's value, `default` where it is missing or holds no digit, or divides by 0.
fn number(field: Option<&str>, default: &Num) -> Outcome<Num> {
    let Some(text) = field.filter(|t| t.contains(|c: char| c.is_ascii_digit())) else {
        return Ok(default.clone());
    };
    let (over, under) = text.split_once('/').unwrap_or((text, "1"));
    let (over, under) = (decimal(over)?, decimal(under)?);
    if under.is_zero() {
        return Ok(default.clone());
    }
    let size = over.checked_div(&under)?;
    if text.starts_with('-') { size.checked_neg() } else { Ok(size) }
}

/// One case: the value and the step.
struct Case {
    value: Real,
    step: Num,
}

/// About the bits before the point of e^y, or of x^q: |q| × those of x, or of 1/x for a q below
/// 0, a base under 256 measured by its 64th power, since one near 1 has a fraction of a bit.
fn length(name: Option<&u8>, x: &Num, q: &Num) -> Outcome<Num> {
    match name {
        // log₂ e is just under 3/2
        Some(b'e') => x.checked_mul(&Num::ratio(3, 2)?),
        Some(b'l' | b's') => Ok(Num::zero()),
        _ if x.is_zero() => Ok(Num::zero()),
        _ => {
            let (base, power) = if q.is_negative() {
                (Num::int(1).checked_div(x)?, q.checked_neg()?)
            } else {
                (x.clone(), q.clone())
            };
            let size = if base.is_negative() { base.checked_neg()? } else { base };
            let (size, times) = if at_most(&size, &Num::int(256))? {
                (size.round(&Num::ratio(1, 1_024)?, Mode::Ceil)?.checked_pow(64)?, 64)
            } else {
                (size, 1)
            };
            let bits = size.round(&Num::int(1), Mode::Floor)?.bits();
            let bits = i64::try_from(bits).map_err(|_| NumError::Digits)?;
            power.checked_mul(&Num::ratio(bits, times)?)
        }
    }
}

/// The case an input states, none for a value of a size left out; an error where the function
/// refuses its arguments.
fn case(text: &str) -> Outcome<Option<Case>> {
    let mut fields = text.split_ascii_whitespace();
    let name = fields.next().unwrap_or_default();
    let one = Num::int(1);
    let half = Num::ratio(1, 2)?;
    let first = fields.next();
    let q = number(fields.next(), &half)?;
    let a = number(fields.next(), &one)?;
    let b = number(fields.next(), &Num::zero())?;
    let step = number(fields.next(), &one)?;
    let x = number(first, &one)?;
    let name = name.as_bytes().first();
    let long = length(name, &x, &q)?;
    if at_most(&Num::int(LONG.start), &long)? && at_most(&long, &Num::int(LONG.end))? {
        return Ok(None);
    }
    let e = match name {
        Some(b'e') => Real::exp(&x)?,
        Some(b'l') => Real::ln(&x)?,
        Some(b's') => Real::sqrt(&x)?,
        _ => Real::pow(&x, &q)?,
    };
    Ok(Some(Case { value: e.affine(&a, &b)?, step }))
}

fn at_most(a: &Num, b: &Num) -> Outcome<bool> {
    Ok(a.compare(b)? != Ordering::Greater)
}

fn power_of_two(bits: i64) -> Outcome<Num> {
    Num::int(2).checked_pow(bits)
}

/// The value's two ends at `bits`, no wider than promised.
fn enclosure(value: &Real, bits: u32) -> Outcome<(Num, Num)> {
    let (low, high) = value.enclose(bits)?;
    let width = high.checked_sub(&low)?;
    let widest = power_of_two(8 - i64::from(bits))?;
    assert!(at_most(&low, &high)?, "an enclosure at {bits} bits with its ends crossed");
    assert!(at_most(&width, &widest)?, "an enclosure at {bits} bits wider than 2^(8 − bits)");
    Ok((low, high))
}

/// Whether the answer lies in an enclosure: itself where it is exact, else its cell.
fn holds(ends: &(Num, Num), answer: &Rounded, step: &Num) -> Outcome<bool> {
    let slack = if answer.exact { Num::zero() } else { step.checked_div(&Num::int(2))? };
    Ok(at_most(&ends.0, &answer.q.checked_add(&slack)?)? && at_most(&answer.q.checked_sub(&slack)?, &ends.1)?)
}

/// Whether an edge of a cell, a whole number of steps and a half, may be within the low cap of
/// the value between these ends.
fn beside_an_edge(ends: &(Num, Num), step: &Num) -> Outcome<bool> {
    let near = power_of_two(-i64::from(LOW_CAP))?;
    let half = step.checked_div(&Num::int(2))?;
    // the edge nearest the low end: half a step up from the multiple nearest half a step below
    let edge = ends.0.checked_sub(&half)?.round(step, Mode::HalfEven)?.checked_add(&half)?;
    Ok(at_most(&ends.0.checked_sub(&near)?, &edge)? && at_most(&edge, &ends.1.checked_add(&near)?)?)
}

/// Holds one case to the promise; an error is a refusal some call gave.
fn judge(Case { value, step }: &Case) -> Outcome<()> {
    let answer = value.nearest(step, LOW_CAP);
    if matches!(answer, Err(NumError::Invariant | NumError::Domain | NumError::Div)) {
        // the step is above 0, and the function took its arguments
        assert!(step.is_zero() || step.is_negative(), "nearest gives {answer:?}");
        return Ok(());
    }
    if let Ok(got) = &answer {
        assert!(got.q.checked_div(step)?.is_integer(), "an answer that is no multiple of its step");
        assert_eq!(value.nearest(step, CAP_BITS), answer, "the run's cap changes an answer");
    }
    let (coarse, fine) = (enclosure(value, COARSE)?, enclosure(value, FINE)?);
    assert!(
        at_most(&coarse.0, &fine.1)? && at_most(&fine.0, &coarse.1)?,
        "the enclosures at {COARSE} and {FINE} bits don't meet"
    );
    match &answer {
        Ok(got) => assert!(
            holds(&coarse, got, step)? && holds(&fine, got, step)?,
            "the answer {got:?} isn't in both enclosures"
        ),
        Err(NumError::Undecided) => {
            assert!(beside_an_edge(&fine, step)?, "Undecided with no edge within 2^-{LOW_CAP}");
        }
        Err(_) => {}
    }
    Ok(())
}

fuzz_target!(|data: &[u8]| {
    let done = case(&String::from_utf8_lossy(data)).and_then(|c| c.as_ref().map_or(Ok(()), judge));
    assert!(done != Err(NumError::Invariant), "the kernel broke an invariant of its own");
});
