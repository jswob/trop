//! Milestone M7's constructs on the engine (issue #289; `MILESTONE-M7.md` row 3): T's small texts
//! of `m7/constructs/`, one behaviour a text, seven asks of M6's paper check that waited for a
//! closed form, and two texts that `later/` kept for M7, each ask refcore's whole output in
//! `m7/vectors.refcore`, the engine's held to it byte for byte. `m7/constructs.py` holds refcore's
//! bytes to models of its own. One test per folder and builder's group, so a group's tests turn
//! green with it; every failure of a group is collected before it fails. Where the text and refcore
//! differ, refcore's vector is held "for #290" (`held.tsv`) and `m7_spec` holds the engine to the
//! text's answer.

#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use tally_runner::engine::run_args;
    use tally_runner::held::is_held;
    use tally_runner::kernel::{difference, vectors};
    use tally_runner::m7::VECTORS;

    /// The groups this target tests, one `#[test]` each.
    const GROUPS: [&str; 17] = [
        "constructs-closed-g1",
        "constructs-courses-g1",
        "constructs-walks-g1",
        "constructs-pins-g1",
        "paper-closed",
        "constructs-courses-g2",
        "constructs-closed-g2",
        "constructs-walks-g3",
        "constructs-draws-g4",
        "constructs-closed-g4",
        "constructs-paths-g4",
        "constructs-pins-g4",
        "constructs-walks-g4",
        "later-paths",
        "constructs-clause-c",
        "constructs-pins-c",
        "later-clause",
    ];

    /// Runs every vector of `group` on the engine and holds it to refcore's run.
    fn group_holds(group: &str) {
        let all = vectors(VECTORS).expect("m7/vectors.refcore reads");
        let mine: Vec<_> = all.iter().filter(|v| v.group == group).collect();
        assert!(!mine.is_empty(), "the group {group} has vectors");
        let failed: Vec<String> = mine
            .iter()
            .filter(|v| !is_held("m7_constructs", &v.id))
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
    fn m7_constructs_every_group_is_tested() {
        let named: BTreeSet<String> = vectors(VECTORS)
            .expect("m7/vectors.refcore reads")
            .into_iter()
            .map(|v| v.group)
            .filter(|g| {
                g.starts_with("constructs-") || g.starts_with("paper-") || g.starts_with("later-")
            })
            .collect();
        let tested: BTreeSet<String> = GROUPS.iter().map(|g| (*g).to_owned()).collect();
        assert_eq!(
            named, tested,
            "each constructs-, paper-, later- group of m7/vectors.refcore has its test here"
        );
    }

    /// L §5.16's closed forms: `mean`, `share` and `quantile` of `a × E + b`, `cdf`, `pmf` and
    /// `pdf` of a form, units, bounds carried through, a parameter that is a hole or out of its
    /// range, a query inside a query, scenarios, axes and pins, and every refusal of the loader on
    /// a random line. Some of these texts hold an ask that goes by courses, so load must take that
    /// line and stop its ask alone. For G1.
    #[test]
    fn m7_constructs_closed_g1() {
        group_holds("constructs-closed-g1");
    }

    /// Asks of the courses' texts that have a closed form, or that load refuses. For G1.
    #[test]
    fn m7_constructs_courses_g1() {
        group_holds("constructs-courses-g1");
    }

    /// What load refuses of a balance, a flow, a leg, a count or an adjustment that a draw reaches,
    /// and two closed forms beside a walk. For G1.
    #[test]
    fn m7_constructs_walks_g1() {
        group_holds("constructs-walks-g1");
    }

    /// A uniform pinned at 0 and at 1: outside its range, refused at load. For G1.
    #[test]
    fn m7_constructs_pins_g1() {
        group_holds("constructs-pins-g1");
    }

    /// Seven asks of M6's paper check, a query or an explanation of a random fact: refused "not
    /// implemented" at M6. For G1.
    #[test]
    fn m7_constructs_paper_closed() {
        group_holds("paper-closed");
    }

    /// Courses over values: what is read is drawn and nothing else, `where` first, keys and values
    /// read by a drawn key, chains, dates, cuts, worlds, nested queries, the first refusal and the
    /// holes, the first course in canonical order, the limit, and `crps` of a course's sample. For
    /// G2.
    #[test]
    fn m7_constructs_courses_g2() {
        group_holds("constructs-courses-g2");
    }

    /// Asks beside the closed forms that go by courses. For G2.
    #[test]
    fn m7_constructs_closed_g2() {
        group_holds("constructs-closed-g2");
    }

    /// Courses over the walk: a balance on and before the day of a draw, a day that is itself
    /// drawn, whether a movement happens, a place's floor, a leg and a day read as far as the
    /// movement's own booking, an observed row in a sale's place, the change of a paid sale, the
    /// horizon of each, and a place no draw reaches beside one that a draw does. For G3.
    #[test]
    fn m7_constructs_walks_g3() {
        group_holds("constructs-walks-g3");
    }

    /// One sample of each distribution, and the address it hangs on for each kind of key. A wrong
    /// last digit here is the kernel's; a wrong first one is the address's. For K, through G4's
    /// `path p`.
    #[test]
    fn m7_constructs_draws_g4() {
        group_holds("constructs-draws-g4");
    }

    /// Two closed forms' texts asked over paths. For G4.
    #[test]
    fn m7_constructs_closed_g4() {
        group_holds("constructs-closed-g4");
    }

    /// Estimates and their standard errors, faults over paths, a walk a path, and one path replayed
    /// with every sample it read, each once, in canonical order. For G4.
    #[test]
    fn m7_constructs_paths_g4() {
        group_holds("constructs-paths-g4");
    }

    /// Samples pinned by value and by uniform: which of two wins, what an overlap is, two worlds,
    /// and what is listed. For G4.
    #[test]
    fn m7_constructs_pins_g4() {
        group_holds("constructs-pins-g4");
    }

    /// The walk's texts with a sample pinned, or over paths. For G4.
    #[test]
    fn m7_constructs_walks_g4() {
        group_holds("constructs-walks-g4");
    }

    /// `sample_order` (#49): a path's samples print in the index's order, m2 before m10. For G4.
    #[test]
    fn m7_constructs_later_paths() {
        group_holds("later-paths");
    }

    /// The clause `open … at …` of a projection: what is still open counts by it, what has come
    /// counts as drawn, in a decision and in an ask, with a chance nobody knows and without a
    /// clause. For C.
    #[test]
    fn m7_constructs_clause_c() {
        group_holds("constructs-clause-c");
    }

    /// A decision under a pinned outcome: it knows it from the day it shows, and before that counts
    /// by its clause or is refused, as without the pin. For C.
    #[test]
    fn m7_constructs_pins_c() {
        group_holds("constructs-pins-c");
    }

    /// `t221_random_proj` (#241): a decision's projection reads a random amount by the amount's
    /// day, not by its fact's law date. For C.
    #[test]
    fn m7_constructs_later_clause() {
        group_holds("later-clause");
    }
}
