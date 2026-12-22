//! Milestone M6's text answers on the engine (issues #267, #268; `MILESTONE-M6.md` row 4):
//! where the spec's text and refcore differ, or refcore never ends, the text's answer, written
//! and worked by hand (`m6/spec.tsv`, its `section`), stored in `m6/spec.vectors`. refcore's
//! bytes beside each are held "for #268" in `held.tsv`. One test per group; every failure of a
//! group is collected before it fails.

#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use tally_runner::engine::run_args;
    use tally_runner::held::is_held;
    use tally_runner::kernel::{difference, vectors};
    use tally_runner::m6::SPEC;

    /// The groups this target tests, one `#[test]` each.
    const GROUPS: [&str; 7] = [
        "spec-to",
        "spec-digits",
        "spec-bound",
        "spec-rates",
        "spec-dists",
        "spec-quantiles",
        "spec-listings",
    ];

    /// Runs every vector of `group` on the engine and holds it to the text's answer.
    fn group_holds(group: &str) {
        let all = vectors(SPEC).expect("m6/spec.vectors reads");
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
            "{} of {} vectors of {group} differ from the text's answer:\n{}",
            failed.len(),
            mine.len(),
            failed.join("\n")
        );
    }

    #[test]
    fn m6_fixes_every_group_is_tested() {
        let named: BTreeSet<String> = vectors(SPEC)
            .expect("m6/spec.vectors reads")
            .into_iter()
            .map(|v| v.group)
            .collect();
        let tested: BTreeSet<String> = GROUPS.iter().map(|g| (*g).to_owned()).collect();
        assert_eq!(named, tested, "each group of m6/spec.tsv has its test here");
    }

    /// `to u` where refcore and the text differ (#268): `RUN-DIGITS`, not `RUN-UNDECIDED`, for
    /// a value past 4 096 digits, and an answer where refcore never ends (item 6); a perfect
    /// root past 2^53 found exactly (item 24).
    #[test]
    fn m6_fixes_spec_to() {
        group_holds("spec-to");
    }

    /// The bound of a distribution function, a quantile or a `crps` whose argument is `≈`
    /// (#268 item 1, L §7.3): the hull over the argument's interval, then half a step, each
    /// proven by the corpus's second method (`m6/digits.py`); refcore prints half a step.
    #[test]
    fn m6_fixes_spec_digits() {
        group_holds("spec-digits");
    }

    /// The bound where refcore and the text differ (#268, L §7.3): `marginal` carries its
    /// slices' bound (item 2), a nested bound's two digits are decided past 96 bits (item 4),
    /// a hull whose ends pass the digits cap is still a hull (item 5), a `≈` of a `num %`
    /// prints value and bound in `%` (item 8).
    #[test]
    fn m6_fixes_spec_bound() {
        group_holds("spec-bound");
    }

    /// Two `factor`s on which refcore never ends (#268 item 6, L §3.3, §7.3): a power 1e-60
    /// above 1/2, just above a cell's edge, and 10 to 5 000.5, past the digits cap.
    #[test]
    fn m6_fixes_spec_rates() {
        group_holds("spec-rates");
    }

    /// `cdf`, `pdf` and `pmf` where refcore and the text differ (#268, L §5.16, §7.3): the hull
    /// over a rounded argument (item 1; a binomial's steps inside the interval included), a
    /// probability in `%` (item 8), a count of four digits as a parameter (item 20), a normal's
    /// far tail, decided on either side (item 21).
    #[test]
    fn m6_fixes_spec_dists() {
        group_holds("spec-dists");
    }

    /// `quantile` and `crps` of a rounded argument (#268 item 1): the hull, then half a step.
    #[test]
    fn m6_fixes_spec_quantiles() {
        group_holds("spec-quantiles");
    }

    /// What `explain` and `check` print of a `to u` step (#268, L §5.18, §7.3): an inline step
    /// is a cause of its own, at its term's place, what it read nested under it (item 14, pick
    /// P18); a `check` names a side as written (item 19).
    #[test]
    fn m6_fixes_spec_listings() {
        group_holds("spec-listings");
    }
}
