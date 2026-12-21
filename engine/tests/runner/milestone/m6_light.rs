//! Milestone M6's two light models on the engine (issue #267; `MILESTONE-M6.md` row 1): 23 of
//! the 36 checks of BUILD-ORDER § M6's "Green (36)", LH-15's light twin whole and LH-16's in
//! 22 asks, each refcore's whole output in `m6/vectors.refcore`, the engine's held to it byte
//! for byte. A target of its own because it is slow (each of LH-16's asks loads the model
//! afresh), so the marker can keep it to the release run. One test per group (`light-…` in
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
    const GROUPS: [&str; 2] = ["light-green", "light-to"];

    /// Runs every vector of `group` on the engine and holds it to refcore's run.
    fn group_holds(group: &str) {
        let all = vectors(VECTORS).expect("m6/vectors.refcore reads");
        let mine: Vec<_> = all.iter().filter(|v| v.group == group).collect();
        assert!(!mine.is_empty(), "the group {group} has vectors");
        let failed: Vec<String> = mine
            .iter()
            .filter(|v| !is_held("m6_light", &v.id))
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
    fn m6_light_every_group_is_tested() {
        let named: BTreeSet<String> = vectors(VECTORS)
            .expect("m6/vectors.refcore reads")
            .into_iter()
            .map(|v| v.group)
            .filter(|g| g.starts_with("light-"))
            .collect();
        let tested: BTreeSet<String> = GROUPS.iter().map(|g| (*g).to_owned()).collect();
        assert_eq!(
            named, tested,
            "each light- group of m6/vectors.tsv has its test here"
        );
    }

    /// LH-16's light twin, the 21 asks the engine answered before M6. It keeps them so.
    #[test]
    fn m6_light_green() {
        group_holds("light-green");
    }

    /// LH-15's light twin (`pow(1 + post_rate, 1/12) to 1e-15`) and LH-16's `t6a_sd`
    /// (`sqrt(…) to 1e-12`): the roots of L §7.3. Stopped "not implemented" today.
    #[test]
    fn m6_light_to() {
        group_holds("light-to");
    }
}
