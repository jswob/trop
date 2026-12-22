//! Milestone M6's text answers and its group reviews on the engine (issues #267, #268;
//! `MILESTONE-M6.md` rows 4 and 6). Groups `spec-…`: where the spec's text and refcore differ,
//! or refcore never ends, the text's answer, written and worked by hand (`m6/spec.tsv`, its
//! `section`), stored in `m6/spec.vectors`; refcore's bytes beside each are held "for #268" in
//! `held.tsv`. Groups `fixes-…`: each review's findings as texts (`m6/fixes/<group>/`),
//! refcore's whole output in `m6/vectors.refcore`. One test per group; every failure of a group
//! is collected before it fails.

#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use tally_runner::engine::run_args;
    use tally_runner::held::is_held;
    use tally_runner::kernel::{difference, vectors};
    use tally_runner::m6::{SPEC, VECTORS};

    /// The groups this target tests, one `#[test]` each.
    const GROUPS: [&str; 12] = [
        "spec-checks",
        "fixes-g1",
        "fixes-g2",
        "spec-to",
        "spec-digits",
        "spec-bound",
        "spec-rates",
        "spec-dists",
        "spec-quantiles",
        "spec-scores",
        "spec-solve",
        "spec-listings",
    ];

    /// Runs every vector of `group` in `store` on the engine and holds it to the stored run.
    fn group_holds(store: &[u8], group: &str) {
        let all = vectors(store).expect("the store reads");
        let mine: Vec<_> = all.iter().filter(|v| v.group == group).collect();
        assert!(!mine.is_empty(), "the group {group} has vectors");
        let failed: Vec<String> = mine
            .iter()
            .filter(|v| !is_held("m6_fixes", &v.id))
            .filter_map(|v| {
                difference(&v.refcore, &run_args(&v.args, &v.files))
                    .map(|d| format!("{}: {d}", v.id))
            })
            .collect();
        assert!(
            failed.is_empty(),
            "{} of {} vectors of {group} differ from the stored run:\n{}",
            failed.len(),
            mine.len(),
            failed.join("\n")
        );
    }

    #[test]
    fn m6_fixes_every_group_is_tested() {
        let named: BTreeSet<String> = vectors(VECTORS)
            .expect("m6/vectors.refcore reads")
            .into_iter()
            .chain(vectors(SPEC).expect("m6/spec.vectors reads"))
            .map(|v| v.group)
            .filter(|g| g.starts_with("fixes-") || g.starts_with("spec-"))
            .collect();
        let tested: BTreeSet<String> = GROUPS.iter().map(|g| (*g).to_owned()).collect();
        assert_eq!(
            named, tested,
            "each fixes- and spec- group of M6's stores has its test here"
        );
    }

    /// G1 `interval kernel`'s review (`tmp/m6/review-g1.md`): B1, the precision cap measured
    /// from the value (L §7.3, pick P19), through `cdf(exponential(1), y)` and `accrue`: y at
    /// 65 535.9 bits below 1 answers and at 65 537.3 is `RUN-UNDECIDED`; `accrue` 65 534.2 and
    /// 65 537.0 bits above −1 PLN likewise; a step with no edge there answers. A whole power of
    /// 1e-100 is refused as near an edge too, though it is known exactly (non-blocking 1):
    /// refcore answers it, held for #268 item 26. `m6_real` holds the kernel to the same.
    #[test]
    fn m6_fixes_g1() {
        group_holds(VECTORS, "fixes-g1");
    }

    /// G2's review (`tmp/m6/review-g2.md`; picks P21 and P23): `marginal`'s bound (B1; held, the
    /// text's answers in `spec-bound`), a rate with no `to` over a rounded rate at a fine step
    /// (B2, `bare`), a bound with long ends is kept (B3, `ends`), a `solve` to a step past the
    /// digit cap (B4, `fine`), money beside a num of its currency prints as a num (`digits`);
    /// and the forms its probes crossed that no other text reads, each over a rounded value
    /// (`reads`, `given`, `pins`, `walk`: L §7.3 through them).
    #[test]
    fn m6_fixes_g2() {
        group_holds(VECTORS, "fixes-g2");
    }

    /// `to u` where refcore and the text differ (#268): `RUN-DIGITS`, not `RUN-UNDECIDED`, for
    /// a value past 4 096 digits, and an answer where refcore never ends (items 6 and 27); a
    /// perfect root past 2^53 found exactly (item 24); a root with no step refused, and a step
    /// in a message printed as written (item 27).
    #[test]
    fn m6_fixes_spec_to() {
        group_holds(SPEC, "spec-to");
    }

    /// The bound of a distribution function, a quantile or a `crps` whose argument is `≈`
    /// (#268 item 1, L §7.3): the hull over the argument's interval, then half a step, each
    /// proven by the corpus's second method (`m6/digits.py`); refcore prints half a step.
    #[test]
    fn m6_fixes_spec_digits() {
        group_holds(SPEC, "spec-digits");
    }

    /// The bound where refcore and the text differ (#268, L §7.3): `marginal` carries its
    /// slices' bound (item 2), a nested bound's two digits are decided past 96 bits (item 4),
    /// a hull whose ends pass the digits cap is still a hull, and one whose end passes 2^65536
    /// is `unbounded` (item 5, pick P23), a `≈` of a `num %` prints value and bound in `%`
    /// (item 8), a value keeps its bound through a typed def, a band's row and a sum (item 27),
    /// `check`'s difference of money and a num prints as a num (item 28).
    #[test]
    fn m6_fixes_spec_bound() {
        group_holds(SPEC, "spec-bound");
    }

    /// Two `factor`s on which refcore never ends (#268 item 6, L §3.3, §7.3): a power 1e-60
    /// above 1/2, just above a cell's edge, and 10 to 5 000.5, past the digits cap; and an
    /// `accrue` whose whole power is known, 1e-20000 above an edge: refused, as any value that
    /// near (item 26, pick P19); and a `sum` of rates over keys, which refcore refuses (item 27).
    #[test]
    fn m6_fixes_spec_rates() {
        group_holds(SPEC, "spec-rates");
    }

    /// `cdf`, `pdf` and `pmf` where refcore and the text differ (#268, L §5.16, §7.3): the hull
    /// over a rounded argument (item 1; a binomial's steps inside the interval included), a
    /// probability in `%` (item 8), a count of four digits as a parameter (item 20), a normal's
    /// far tail, decided on either side (item 21).
    #[test]
    fn m6_fixes_spec_dists() {
        group_holds(SPEC, "spec-dists");
    }

    /// `quantile` and `crps` of a rounded argument (#268 item 1): the hull, then half a step.
    #[test]
    fn m6_fixes_spec_quantiles() {
        group_holds(SPEC, "spec-quantiles");
    }

    /// The whole output of `I:M:LH-17` with the text's bounds (#268 item 1, L §7.3): the 136
    /// ruin probabilities whose shape and scale rest on `ln(2) to 1e-30` print the hull's bound,
    /// and 136 lines refcore merges over `lam_round` print once per reading. Built by
    /// `m6/lh17.py`, which first works every figure and bound of refcore's output again.
    #[test]
    fn m6_fixes_spec_checks() {
        group_holds(SPEC, "spec-checks");
    }

    /// `crps` and `orient` where the text and refcore differ (#268, L §5.15, §8): the hull over
    /// a rounded sd, mean or outcome (item 1); the forecast read before the outcome, so its
    /// refusal prints first (item 15); `orient` printed under a `diff` and under a law date that
    /// is a hole (item 18).
    #[test]
    fn m6_fixes_spec_scores() {
        group_holds(SPEC, "spec-scores");
    }

    /// `solve` in a rule where the text and refcore differ (#268, L §5.11, §5.18): a `replace
    /// rule` that holds a `solve` loads, with its version named or not (item 11); a money step
    /// finer than the minor unit is `LOAD-PRECISION`, in a rule and in an ask (item 12); a name
    /// where the bracket takes a literal is refused at load (item 29).
    #[test]
    fn m6_fixes_spec_solve() {
        group_holds(SPEC, "spec-solve");
    }

    /// What `explain` and `check` print of a `to u` step (#268, L §5.18, §7.3): an inline step
    /// is a cause of its own, at its term's place, what it read nested under it (item 14, pick
    /// P18); a `crps`'s causes in the order written, the outcome last (item 14); a `check` names
    /// a side as written (item 19).
    #[test]
    fn m6_fixes_spec_listings() {
        group_holds(SPEC, "spec-listings");
    }
}
