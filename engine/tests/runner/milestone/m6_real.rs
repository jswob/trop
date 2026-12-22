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

    /// A case's name, its value, step and cap, and its rounding with whether that is the value
    /// itself: `None` where the cap refuses it.
    type AtCap<'a> = (&'a str, Real, &'a str, u32, Option<(&'a str, bool)>);

    /// Rounds every value to its step at its cap.
    fn all_hold(rows: Vec<AtCap<'_>>) {
        let of = rows.len();
        let wrong: Vec<String> = rows
            .into_iter()
            .filter_map(|(case, value, step, cap, want)| {
                let got = value.nearest(&rational(step), cap);
                let want = match want {
                    Some((q, exact)) => Ok(Rounded {
                        q: rational(q),
                        exact,
                    }),
                    None => Err(NumError::Undecided),
                };
                (got != want).then(|| format!("{case} at 2^-{cap}: {got:?}, not {want:?}"))
            })
            .collect();
        none_wrong(of, &wrong);
    }

    /// The cap is measured from the value (L §7.3 "needs a true value within 2^−65536 of a cell
    /// edge"; pick P19, G1's review B1, #268 item 26): a value exactly on an edge, or more than
    /// 2^-cap from every edge of its cell, is rounded; any other is refused, whichever function
    /// it is, on whichever side of the edge, whatever the step, and also where it is a rational
    /// the kernel knows. e^-y is 2^-(y / ln 2): y = 45 426 is 65 535.9 bits, 45 427 is 65 537.3;
    /// 88 is 126.96 bits, 89 is 128.4; 5 is 7.2 bits, 6 is 8.7.
    #[test]
    fn m6_real_the_cap_is_measured_from_the_value() {
        let on =
            |v: Real, a: &str, b: &str| v.affine(&rational(a), &rational(b)).expect("a × E + b");
        // 1 - e^-y, below its edge at 1, and e^-y - 1, above its edge at -1
        let under = |y: &str| on(Real::exp(&rational(y)).expect("exp"), "-1", "1");
        let over = |y: &str| on(Real::exp(&rational(y)).expect("exp"), "1", "-1");
        let less_one = |x: &str, q: &str| {
            on(
                Real::pow(&rational(x), &rational(q)).expect("pow"),
                "1",
                "-1",
            )
        };
        let zero = Some(("0", false));
        let tiny = format!("1/1{}", "0".repeat(100));
        // 1 + r for the rate of the review's accrue, -99.9…98 %/year, over 71 800 and 72 453 days
        let left = format!("1/5{}", "0".repeat(99));
        let billion = |y: &str| on(Real::exp(&rational(y)).expect("exp"), "-1", "1000000000");
        let fine = "2/1000000001";
        all_hold(vec![
            ("1 - e^-45420", under("-45420"), "2", CAP_BITS, zero),
            ("1 - e^-45426", under("-45426"), "2", CAP_BITS, zero),
            ("1 - e^-45427", under("-45427"), "2", CAP_BITS, None),
            ("1 - e^-45500", under("-45500"), "2", CAP_BITS, None),
            ("e^-88 - 1", over("-88"), "2", 128, zero),
            ("e^-89 - 1", over("-89"), "2", 128, None),
            (
                "65 149.7 bits",
                less_one(&left, "14360/73"),
                "2",
                CAP_BITS,
                zero,
            ),
            (
                "65 742.2 bits",
                less_one(&left, "72453/365"),
                "2",
                CAP_BITS,
                None,
            ),
            ("2^-65535 - 1", less_one("2", "-65535"), "2", CAP_BITS, zero),
            ("2^-65536 - 1", less_one("2", "-65536"), "2", CAP_BITS, None),
            ("1e-100^20 - 1", less_one(&tiny, "20"), "2", CAP_BITS, zero),
            (
                "1e-100^200 - 1",
                less_one(&tiny, "200"),
                "2",
                CAP_BITS,
                None,
            ),
            ("1 - e^-88", under("-88"), "2", 128, zero),
            ("1 - e^-89", under("-89"), "2", 128, None),
            ("1 - e^-5", under("-5"), "2", 8, zero),
            ("1 - e^-6", under("-6"), "2", 8, None),
            ("1e9 - e^-88", billion("-88"), "2000000000", 128, zero),
            ("1e9 - e^-89", billion("-89"), "2000000000", 128, None),
            (
                "1 - e^-88, a fine step",
                under("-88"),
                fine,
                128,
                Some(("1000000000/1000000001", false)),
            ),
            ("1 - e^-89, a fine step", under("-89"), fine, 128, None),
        ]);
    }

    /// An exact tie, and a value that is a multiple of its step, are found whatever the cap (L
    /// §7.3 "detects it exactly"; pick P19), also where the power's long denominator goes away
    /// in the sum with b, in the product with a, or against the step's own (G1's review,
    /// non-blocking 7): 3^-200 is 1 over a number of 317 bits, far past a cap of 16.
    #[test]
    fn m6_real_a_known_value_on_an_edge_is_found_at_any_cap() {
        let power = Num::int(3).checked_pow(200).expect("3^200");
        let part = Num::int(1).checked_div(&power).expect("3^-200");
        let less = part.checked_neg().expect("-3^-200");
        let (one, zero) = (Num::int(1), Num::int(0));
        let third = || Real::pow(&rational("1/3"), &Num::int(200)).expect("3^-200");
        let on = |a: &Num, b: &Num| third().affine(a, b).expect("a × E + b");
        let beside = one.checked_sub(&part).expect("1 - 3^-200");
        all_hold(vec![
            (
                "b makes it 1",
                on(&one, &beside),
                "2",
                16,
                Some(("0", false)),
            ),
            ("b makes it 0", on(&one, &less), "2", 16, Some(("0", true))),
            (
                "a makes it 1",
                on(&power, &zero),
                "2",
                16,
                Some(("0", false)),
            ),
            (
                "a makes it 1",
                on(&power, &zero),
                "1",
                16,
                Some(("1", true)),
            ),
        ]);
        let twice = part.checked_add(&part).expect("2 × 3^-200");
        let half = third().nearest(&twice, 16).expect("a tie, half its step");
        assert!(half.q == zero && !half.exact, "half its step goes to 0");
    }

    /// Two terms past the digit cap whose sum is within it are computed, not refused (L §7.1:
    /// the cap is on the value; G1's review, non-blocking 7): 10^8180 × (e^x − 1) for x =
    /// 10^-4095 is 10^4085 and less than 10^-9 more. Without the −1 it has 8 181 digits.
    #[test]
    fn m6_real_the_digit_cap_is_the_value_s_not_a_term_s() {
        let ten = |n| Num::int(10).checked_pow(n).expect("a power of 10");
        let (half, one, zero) = (ten(4090), Num::int(1), Num::int(0));
        let small = || Real::exp(&ten(-4095)).expect("e^x");
        let raised = |v: Real| {
            v.affine(&half, &zero)
                .and_then(|v| v.affine(&half, &zero))
                .expect("10^8180 times it")
        };
        assert_eq!(
            raised(small()).nearest(&one, CAP_BITS),
            Err(NumError::Digits),
            "10^8180 × e^x"
        );
        let less = one.checked_neg().expect("-1");
        let sum = raised(small().affine(&one, &less).expect("e^x - 1"));
        let sum = sum.nearest(&one, CAP_BITS).expect("a rounding");
        assert!(sum.q == ten(4085) && !sum.exact, "10^8180 × (e^x - 1)");
    }
}
