//! Milestone M7's blind cases on the engine (issue #289; `MILESTONE-M7.md` row 2): the household
//! questions of `m7/cases/`, B16, B17, B18, C01, C02 and D01, each ask refcore's whole output in
//! `m7/vectors.refcore`, the engine's held to it byte for byte. Their keys (`m7/keys/`) were worked
//! out by a writer who saw no answer, and `m7/keys.py` holds refcore's bytes to them. One test per
//! case and builder's group.

#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use tally_runner::engine::run_args;
    use tally_runner::held::is_held;
    use tally_runner::kernel::{difference, vectors};
    use tally_runner::m7::VECTORS;

    /// The groups this target tests, one `#[test]` each.
    const GROUPS: [&str; 8] = [
        "cases-b16-g2",
        "cases-b17-g2",
        "cases-b18-g2",
        "cases-c01-g3",
        "cases-c02-g1",
        "cases-c02-g2",
        "cases-c02-g4",
        "cases-d01-g2",
    ];

    /// Runs every vector of `group` on the engine and holds it to refcore's run.
    fn group_holds(group: &str) {
        let all = vectors(VECTORS).expect("m7/vectors.refcore reads");
        let mine: Vec<_> = all.iter().filter(|v| v.group == group).collect();
        assert!(!mine.is_empty(), "the group {group} has vectors");
        let failed: Vec<String> = mine
            .iter()
            .filter(|v| !is_held("m7_cases", &v.id))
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
    fn m7_cases_every_group_is_tested() {
        let named: BTreeSet<String> = vectors(VECTORS)
            .expect("m7/vectors.refcore reads")
            .into_iter()
            .map(|v| v.group)
            .filter(|g| g.starts_with("cases-"))
            .collect();
        let tested: BTreeSet<String> = GROUPS.iter().map(|g| (*g).to_owned()).collect();
        assert_eq!(
            named, tested,
            "each cases- group of m7/vectors.refcore has its test here"
        );
    }

    /// B16, courses over values. For G2.
    #[test]
    fn m7_cases_b16_g2() {
        group_holds("cases-b16-g2");
    }

    /// B17, courses over values. For G2.
    #[test]
    fn m7_cases_b17_g2() {
        group_holds("cases-b17-g2");
    }

    /// B18, courses over values. For G2.
    #[test]
    fn m7_cases_b18_g2() {
        group_holds("cases-b18-g2");
    }

    /// C01, whose questions read a balance: courses over the walk. For G3.
    #[test]
    fn m7_cases_c01_g3() {
        group_holds("cases-c01-g3");
    }

    /// C02's first question, a closed form. For G1.
    #[test]
    fn m7_cases_c02_g1() {
        group_holds("cases-c02-g1");
    }

    /// C02's questions by courses. For G2.
    #[test]
    fn m7_cases_c02_g2() {
        group_holds("cases-c02-g2");
    }

    /// C02's two questions with more courses than L §5.16 allows, each an estimate on 2 000 paths
    /// whose error `m7/keys.py` holds to the key. For G4.
    #[test]
    fn m7_cases_c02_g4() {
        group_holds("cases-c02-g4");
    }

    /// D01, courses over values. For G2.
    #[test]
    fn m7_cases_d01_g2() {
        group_holds("cases-d01-g2");
    }
}
