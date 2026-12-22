//! Milestone M6's kernel numbers without a text (issue #267; BUILD-ORDER § M6's property;
//! `MILESTONE-M6.md` row 3): `Real`'s `exp`, `ln`, `sqrt`, `pow` and a × E + b against
//! `m6/real.tsv`, whose roundings and enclosures `m6/digits.py` proves with a second method
//! (`m6/second.py`), so a kernel group can be held before any text reaches it.

#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    use std::cmp::Ordering;
    use tally_cli::tally::num::{CAP_BITS, Num, NumError, Real, Rounded};
    use tally_runner::m6::REAL;

    /// One row of `m6/real.tsv`: the value a × fn(x, q) + b, its rounding to `step`, whether
    /// that is the value itself, and the second method's two ends around it.
    struct Row {
        case: String,
        value: Real,
        step: Num,
        rounded: Rounded,
        ends: (Num, Num),
    }

    /// A rational as the table writes it: `n` or `n/d`, whole numbers of any length.
    fn rational(text: &str) -> Num {
        let whole = |t: &str| Num::parse_decimal(t).expect("a whole number of the table");
        match text.split_once('/') {
            Some((n, d)) => whole(n).checked_div(&whole(d)).expect("a fraction"),
            None => whole(text),
        }
    }

    /// `fn(x, q)`, by the table's name for it.
    fn function(name: &str, x: &Num, q: &str) -> Real {
        match name {
            "exp" => Real::exp(x),
            "ln" => Real::ln(x),
            "sqrt" => Real::sqrt(x),
            "pow" => Real::pow(x, &rational(q)),
            other => panic!("the table names no function {other}"),
        }
        .expect("the arguments are in the function's domain")
    }

    /// The table's rows, less its header.
    fn rows() -> Vec<Row> {
        let scale = Num::int(2).checked_pow(256).expect("2^256");
        let end = |t: &str| rational(t).checked_div(&scale).expect("an end");
        REAL.lines()
            .skip(1)
            .map(|line| {
                let cells: Vec<&str> = line.split('\t').collect();
                let [case, name, x, q, a, b, step, value, exact, lo, hi] = cells[..] else {
                    panic!("m6/real.tsv: a row of {} cells", cells.len());
                };
                Row {
                    case: case.to_owned(),
                    value: function(name, &rational(x), q)
                        .affine(&rational(a), &rational(b))
                        .expect("a × E + b"),
                    step: rational(step),
                    rounded: Rounded {
                        q: rational(value),
                        exact: exact == "1",
                    },
                    ends: (end(lo), end(hi)),
                }
            })
            .collect()
    }

    /// Fails with every line of `wrong`.
    fn none_wrong(of: usize, wrong: &[String]) {
        assert!(of > 0, "m6/real.tsv has rows");
        assert!(
            wrong.is_empty(),
            "{} of {of} rows are wrong:\n{}",
            wrong.len(),
            wrong.join("\n")
        );
    }

    /// Is `a` at most `b`?
    fn at_most(a: &Num, b: &Num) -> bool {
        a.compare(b).expect("two numbers compare") != Ordering::Greater
    }

    /// Every value is rounded to the nearest multiple of its step, a tie to the even one, and
    /// says rightly whether it is that multiple (L §7.3).
    #[test]
    fn m6_real_every_rounding_is_the_proven_one() {
        let all = rows();
        let wrong: Vec<String> = all
            .iter()
            .filter_map(|r| match r.value.nearest(&r.step, CAP_BITS) {
                Ok(got) if got.q == r.rounded.q && got.exact == r.rounded.exact => None,
                Ok(got) => Some(format!(
                    "{}: {:?} (exact: {}), proven {:?} (exact: {})",
                    r.case, got.q, got.exact, r.rounded.q, r.rounded.exact
                )),
                Err(e) => Some(format!("{}: {e:?}", r.case)),
            })
            .collect();
        none_wrong(all.len(), &wrong);
    }

    /// The true value lies in `enclose(bits)`: so its ends meet the second method's, which are
    /// 2^-256 wide; and they are no wider than 2^(8 − bits).
    #[test]
    fn m6_real_every_enclosure_holds_the_value_and_is_narrow() {
        let all = rows();
        let mut wrong = Vec::new();
        for bits in [1_u32, 40, 128, 300] {
            let width = Num::int(2)
                .checked_pow(8 - i64::from(bits))
                .expect("a power of 2");
            for r in &all {
                match r.value.enclose(bits) {
                    Ok((lo, hi)) => {
                        let meets = at_most(&lo, &r.ends.1) && at_most(&r.ends.0, &hi);
                        let narrow = at_most(&hi.checked_sub(&lo).expect("a width"), &width);
                        if !(at_most(&lo, &hi) && meets && narrow) {
                            wrong.push(format!(
                                "{} at {bits} bits: holds it: {meets}, narrow: {narrow}",
                                r.case
                            ));
                        }
                    }
                    Err(e) => wrong.push(format!("{} at {bits} bits: {e:?}", r.case)),
                }
            }
        }
        none_wrong(all.len(), &wrong);
    }

    /// A value within 600 digits of its cell's edge is never guessed at a cap of 128 bits (L
    /// §7.3, `RUN-UNDECIDED`): every `exp` and `ln` is refused there, for neither ever lies on
    /// the edge; a power that does is an exact tie, and rounds right.
    /// `m6_real_every_rounding_is_the_proven_one` decides the same rows at the run's cap.
    #[test]
    fn m6_real_a_rounding_past_the_cap_is_refused() {
        // m6/digits.py's edge rows cut their argument at 30, 120, 600 digits in turn
        let nearest = |r: &Row| {
            let number = r.case.split_once("/e").map(|(_, n)| n.parse::<u32>());
            number.is_some_and(|n| n.expect("a row's number").is_multiple_of(3))
        };
        let near: Vec<Row> = rows().into_iter().filter(nearest).collect();
        let wrong: Vec<String> = near
            .iter()
            .filter_map(|r| {
                let on_no_edge = r.case.starts_with("exp") || r.case.starts_with("ln");
                match r.value.nearest(&r.step, 128) {
                    Err(NumError::Undecided) => None,
                    Ok(got) if !on_no_edge && got == r.rounded => None,
                    other => Some(format!("{}: {other:?}", r.case)),
                }
            })
            .collect();
        none_wrong(near.len(), &wrong);
    }

    /// Texts on which refcore never ends (#268 item 6), so no vector holds them: 3^(10^-10) is
    /// no perfect power; 1.21 to 1/2 + 10^-60 and 10 to 5 000.5 likewise; exp(10^40) and
    /// 10^5000.5 pass the 4 096 digits, known before they are computed (L §7.1).
    #[test]
    fn m6_real_the_texts_refcore_never_ends_on() {
        let pow = |x: &str, q: &str| Real::pow(&rational(x), &rational(q)).expect("a power");
        let near = |v: &Real, step: &str| v.nearest(&rational(step), CAP_BITS);
        let small = near(&pow("3", "1/10000000000"), "1/1000000000000").expect("a rounding");
        assert!(!small.exact, "3^(10^-10) is no rational");
        assert_eq!(
            small.q,
            rational("100000000011/100000000000"),
            "110 steps above 1"
        );
        let past_half = Num::int(10)
            .checked_pow(-60)
            .and_then(|e| e.checked_add(&rational("1/2")))
            .expect("1/2 + 10^-60");
        let beside = Real::pow(&rational("121/100"), &past_half).expect("a power");
        let beside = near(&beside, "1/5").expect("a rounding");
        assert!(!beside.exact, "1.21^(1/2 + 10^-60) is no rational");
        assert_eq!(beside.q, rational("6/5"), "just above the edge 1.1");
        assert_eq!(
            near(&pow("10", "10001/2"), "1").err(),
            Some(NumError::Digits),
            "10^5000.5 has 5 001 digits"
        );
        let far = Num::int(10).checked_pow(40).expect("10^40");
        let far = Real::exp(&far).and_then(|v| v.nearest(&Num::int(1), CAP_BITS));
        assert_eq!(
            far.err(),
            Some(NumError::Digits),
            "exp(10^40) is past the cap"
        );
    }

    /// A perfect power is found exactly at any size (L §7.3 "detects it exactly"), where refcore
    /// misses one past 2^53 (#268): N², (N + 1/2)² on an edge, N³.
    #[test]
    fn m6_real_a_perfect_power_past_2_to_the_53_is_exact() {
        let n = rational("12345678901234567890");
        let one = Num::int(1);
        let square = n.checked_mul(&n).expect("N²");
        let root = Real::sqrt(&square).and_then(|v| v.nearest(&one, CAP_BITS));
        let root = root.expect("a rounding");
        assert!(root.exact, "√N² is N itself");
        assert_eq!(root.q, n, "√N² is N");
        let half = n.checked_add(&rational("1/2")).expect("N + 1/2");
        let tie = half.checked_mul(&half).expect("(N + 1/2)²");
        let tie = Real::sqrt(&tie).and_then(|v| v.nearest(&one, CAP_BITS));
        let tie = tie.expect("a rounding");
        assert!(!tie.exact, "N + 1/2 isn't a whole number");
        assert_eq!(tie.q, n, "a tie goes to the even multiple");
        let cube = square.checked_mul(&n).expect("N³");
        let third = Real::pow(&cube, &rational("1/3")).and_then(|v| v.nearest(&one, CAP_BITS));
        let third = third.expect("a rounding");
        assert!(third.exact, "the cube root of N³ is N itself");
        assert_eq!(third.q, n, "the cube root of N³ is N");
    }
}
