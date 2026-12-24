//! The text's answers on the engine where refcore answers otherwise, or never ends (issues #289,
//! #290; `MILESTONE-M7.md` row 5): each worked out by hand or by a model of T's own (`m7/spec.tsv`,
//! its `section`) and stored in `m7/spec.vectors`; refcore's bytes beside each are held "for #290"
//! in `held.tsv`. One test per folder of `m7/constructs/` and builder's group; every failure of a
//! group is collected before it fails.

#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use tally_runner::engine::run_args;
    use tally_runner::held::is_held;
    use tally_runner::kernel::{difference, vectors};
    use tally_runner::m7::SPEC;

    /// The groups this target tests, one `#[test]` each.
    const GROUPS: [&str; 9] = [
        "spec-closed-g1",
        "spec-pins-g1",
        "spec-walks-g1",
        "spec-courses-g2",
        "spec-walks-g3",
        "spec-paths-g4",
        "spec-pins-g4",
        "spec-walks-g4",
        "spec-clause-c",
    ];

    /// Runs every vector of `group` on the engine and holds it to the text's answer.
    fn group_holds(group: &str) {
        let all = vectors(SPEC).expect("m7/spec.vectors reads");
        let mine: Vec<_> = all.iter().filter(|v| v.group == group).collect();
        assert!(!mine.is_empty(), "the group {group} has vectors");
        let failed: Vec<String> = mine
            .iter()
            .filter(|v| !is_held("m7_spec", &v.id))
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
    fn m7_spec_every_group_is_tested() {
        let named: BTreeSet<String> = vectors(SPEC)
            .expect("m7/spec.vectors reads")
            .into_iter()
            .map(|v| v.group)
            .filter(|g| g.starts_with("spec-"))
            .collect();
        let tested: BTreeSet<String> = GROUPS.iter().map(|g| (*g).to_owned()).collect();
        assert_eq!(
            named, tested,
            "each spec- group of m7/spec.vectors has its test here"
        );
    }

    /// A `quantile` of things is refused at load, and a refusal beside a hole refuses the sum,
    /// whichever stands first. For G1.
    #[test]
    fn m7_spec_closed_g1() {
        group_holds("spec-closed-g1");
    }

    /// A uniform pinned at 0 or 1 is refused at load, whatever its fact's distribution. For G1.
    #[test]
    fn m7_spec_pins_g1() {
        group_holds("spec-pins-g1");
    }

    /// The refusal of a random leg, `sum`, `diff` or `where` names the ask and what in it is random
    /// (#290 item 21), and the mean of a balance no random movement reaches is refused (item 30).
    /// For G1.
    #[test]
    fn m7_spec_walks_g1() {
        group_holds("spec-walks-g1");
    }

    /// A form with a factor of 0 goes by its courses, `mean … partial`, `quantile` of what `<=`
    /// takes, a tied value's widest bound, and exactly 100 000 courses beside 100 001, which
    /// refcore can't reach. For G2.
    #[test]
    fn m7_spec_courses_g2() {
        group_holds("spec-courses-g2");
    }

    /// A leg of a busy day read as far as its own booking: the draws booked after it aren't read
    /// (#290 item 6). For G3.
    #[test]
    fn m7_spec_walks_g3() {
        group_holds("spec-walks-g3");
    }

    /// What a replayed path lists, a sample whose amount comes to 0 among it, in which unit; an
    /// explained row; an estimate's error over keys. For G4.
    #[test]
    fn m7_spec_paths_g4() {
        group_holds("spec-paths-g4");
    }

    /// Two pins of one sample, in one layer and in two, and a pin nothing reads. For G4.
    #[test]
    fn m7_spec_pins_g4() {
        group_holds("spec-pins-g4");
    }

    /// The walk's items under a pin and over paths. For G4.
    #[test]
    fn m7_spec_walks_g4() {
        group_holds("spec-walks-g4");
    }

    /// A clause whose level is a hole, a look ahead beside another draw, what a replayed decision
    /// lists, and the refusal that names the look ahead. For C.
    #[test]
    fn m7_spec_clause_c() {
        group_holds("spec-clause-c");
    }
}
