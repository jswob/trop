//! Milestone M6's checks on the engine (issue #267; `MILESTONE-M6.md` row 1): 11 of the 36
//! checks of BUILD-ORDER § M6's "Green (36)", each refcore's whole output in
//! `m6/vectors.refcore`, the engine's held to it byte for byte. The two light models' 23 are
//! `m6_light`'s, `U:rand/RAND-02` gates in `s_kernel` since S, and `I:M:LH-11~key` is a key
//! script that runs no engine (`run.py` runs it). One test per group (`checks-…` in
//! `m6/vectors.tsv`); every failure of a group is collected before it fails.

#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use tally_runner::engine::run_args;
    use tally_runner::held::is_held;
    use tally_runner::kernel::{difference, vectors};
    use tally_runner::m6::VECTORS;

    /// The groups this target tests, one `#[test]` each.
    const GROUPS: [&str; 3] = ["checks-green", "checks-to", "checks-dists"];

    /// Runs every vector of `group` on the engine and holds it to refcore's run.
    fn group_holds(group: &str) {
        let all = vectors(VECTORS).expect("m6/vectors.refcore reads");
        let mine: Vec<_> = all.iter().filter(|v| v.group == group).collect();
        assert!(!mine.is_empty(), "the group {group} has vectors");
        let failed: Vec<String> = mine
            .iter()
            .filter(|v| !is_held("m6_checks", &v.id))
            .filter_map(|v| {
                difference(&v.refcore, &run_args(&v.args, &v.files))
                    .map(|d| format!("{}: {d}", v.id))
            })
            .collect();
        assert!(
            failed.is_empty(),
            "{} of {} vectors of {group} differ from refcore:\n{}",
            failed.len(),
            mine.len(),
            failed.join("\n")
        );
    }

    #[test]
    fn m6_checks_every_group_is_tested() {
        let named: BTreeSet<String> = vectors(VECTORS)
            .expect("m6/vectors.refcore reads")
            .into_iter()
            .map(|v| v.group)
            .filter(|g| g.starts_with("checks-"))
            .collect();
        let tested: BTreeSet<String> = GROUPS.iter().map(|g| (*g).to_owned()).collect();
        assert_eq!(
            named, tested,
            "each checks- group of m6/vectors.tsv has its test here"
        );
    }

    /// RAND-02, LAW-20 (a law that names its iteration), CH-02, UL-07 and UL-08: the engine
    /// answered them before M6. Green from the start; it keeps them so.
    #[test]
    fn m6_checks_green() {
        group_holds("checks-green");
    }

    /// CH-06, LH-11 and LH-18: `exp` and `ln` `to u` (L §7.3), `ln` inside `exp` in LH-18.
    /// Stopped "not implemented" today. LH-10, `pow` under an ask's `solve`, is `m6_light`'s.
    #[test]
    fn m6_checks_to() {
        group_holds("checks-to");
    }

    /// CH-01 and CH-03: distribution functions, quantiles and `crps` (L §5.15, §5.16).
    /// LH-17 is held for #268 item 1: the text gives its ruin probabilities a wider bound than
    /// refcore prints, and `m6_fixes_spec_checks` holds the engine to that (pick P6).
    #[test]
    fn m6_checks_dists() {
        group_holds("checks-dists");
    }
}
