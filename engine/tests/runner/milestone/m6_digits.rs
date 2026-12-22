//! Milestone M6's property "every transcendental's printed digits are correct" on the engine
//! (issue #267; BUILD-ORDER § M6; `MILESTONE-M6.md` row 3): a seeded corpus of inputs
//! (`m6/digits/`, written by `m6/digits.py`), each printed figure proven by a second method at a
//! higher precision (`m6/second.py`, no code and no series of refcore's or of the engine's).
//! The proof runs in Python (`m6/digits.py --prove`); this target holds the engine to the proven
//! bytes, one test per group. Where refcore's bound is false (#268 item 1), its bytes are held
//! and `m6_fixes` holds the engine to the proven ones (`spec-digits`).

#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use tally_runner::engine::run_args;
    use tally_runner::held::is_held;
    use tally_runner::kernel::{difference, vectors};
    use tally_runner::m6::VECTORS;

    /// The groups this target tests, one `#[test]` each.
    const GROUPS: [&str; 7] = [
        "digits-functions",
        "digits-bound",
        "digits-rates",
        "digits-dists",
        "digits-quantiles",
        "digits-scores",
        "digits-exact",
    ];

    /// Runs every vector of `group` on the engine and holds it to refcore's run.
    fn group_holds(group: &str) {
        let all = vectors(VECTORS).expect("m6/vectors.refcore reads");
        let mine: Vec<_> = all.iter().filter(|v| v.group == group).collect();
        assert!(!mine.is_empty(), "the group {group} has vectors");
        let failed: Vec<String> = mine
            .iter()
            .filter(|v| !is_held("m6_digits", &v.id))
            .filter_map(|v| {
                difference(&v.refcore, &run_args(&v.args, &v.files))
                    .map(|d| format!("{}: {d}", v.id))
            })
            .collect();
        assert!(
            failed.is_empty(),
            "{} of {} vectors of {group} differ from the proven digits:\n{}",
            failed.len(),
            mine.len(),
            failed.join("\n")
        );
    }

    #[test]
    fn m6_digits_every_group_is_tested() {
        let named: BTreeSet<String> = vectors(VECTORS)
            .expect("m6/vectors.refcore reads")
            .into_iter()
            .map(|v| v.group)
            .filter(|g| g.starts_with("digits-"))
            .collect();
        let tested: BTreeSet<String> = GROUPS.iter().map(|g| (*g).to_owned()).collect();
        assert_eq!(
            named, tested,
            "each digits- group of m6/vectors.tsv has its test here"
        );
    }

    /// `exp`, `ln`, `sqrt`, `pow` `to u` at exact arguments (L §7.3): 84 random inputs each,
    /// steps from the value's own size to 25 digits below it, and 20 beside a cell's edge at a
    /// distance only 30, 120 or 600 digits show.
    #[test]
    fn m6_digits_functions() {
        group_holds("digits-functions");
    }

    /// The bound `± b` where an argument is itself `≈` (L §7.3: the hull over its interval,
    /// then half a step, two digits rounded up): 16 inputs for each function and rate.
    #[test]
    fn m6_digits_bound() {
        group_holds("digits-bound");
    }

    /// `factor`, `periodic` and `accrue` `to u` (L §3.3): the value is a × x^q + b, and a tie is
    /// judged on it, not on x^q.
    #[test]
    fn m6_digits_rates() {
        group_holds("digits-rates");
    }

    /// `cdf`, `pdf`, `pmf` `to u` of the normal, lognormal, exponential, gamma and poisson
    /// (L §5.16).
    #[test]
    fn m6_digits_dists() {
        group_holds("digits-dists");
    }

    /// `quantile` `to u` of the four continuous distributions (L §5.16), each proven by its
    /// `cdf` at the printed cell's two edges.
    #[test]
    fn m6_digits_quantiles() {
        group_holds("digits-quantiles");
    }

    /// `crps` of a normal `to u` (L §5.16, §5.15).
    #[test]
    fn m6_digits_scores() {
        group_holds("digits-scores");
    }

    /// The binomial, the negative binomial and the uniform, whose values are rational: exact,
    /// with no `to u` (L §5.16).
    #[test]
    fn m6_digits_exact() {
        group_holds("digits-exact");
    }
}
