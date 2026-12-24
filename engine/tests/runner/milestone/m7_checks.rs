//! Milestone M7's checks on the engine (issue #289; `MILESTONE-M7.md` row 1): 20 of the 21 checks
//! of BUILD-ORDER § M7's "Green", each refcore's whole output in `m7/vectors.refcore`, the engine's
//! held to it byte for byte; the other, LH-17's light Monte Carlo twin, is `m7_light`'s. A fifth
//! group, `checks-load`, is P8-4's text on a horizon refcore can run (`m7/load/`). One test per
//! group (`checks-…` in `m7/vectors.tsv`); every failure of a group is collected before it fails.

#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use tally_runner::engine::run_args;
    use tally_runner::held::is_held;
    use tally_runner::kernel::{difference, vectors};
    use tally_runner::m7::VECTORS;

    /// The groups this target tests, one `#[test]` each.
    const GROUPS: [&str; 5] = [
        "checks-green",
        "checks-average",
        "checks-paths",
        "checks-fill",
        "checks-load",
    ];

    /// Runs every vector of `group` on the engine and holds it to refcore's run.
    fn group_holds(group: &str) {
        let all = vectors(VECTORS).expect("m7/vectors.refcore reads");
        let mine: Vec<_> = all.iter().filter(|v| v.group == group).collect();
        assert!(!mine.is_empty(), "the group {group} has vectors");
        let failed: Vec<String> = mine
            .iter()
            .filter(|v| !is_held("m7_checks", &v.id))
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
    fn m7_checks_every_group_is_tested() {
        let named: BTreeSet<String> = vectors(VECTORS)
            .expect("m7/vectors.refcore reads")
            .into_iter()
            .map(|v| v.group)
            .filter(|g| g.starts_with("checks-"))
            .collect();
        let tested: BTreeSet<String> = GROUPS.iter().map(|g| (*g).to_owned()).collect();
        assert_eq!(
            named, tested,
            "each checks- group of m7/vectors.refcore has its test here"
        );
    }

    /// RAND-04 with its scenario not loaded, RULE-09 and its set, D's `d10_closed`, `d10_stream`
    /// and `D-13~D2`, and C-12: no draw in any. The engine answered them before M7; it keeps them
    /// so.
    #[test]
    fn m7_checks_green() {
        group_holds("checks-green");
    }

    /// B's `o3_jan` and `o3_feb`: a plain average, no draw, in a text that holds a `fill`. The
    /// engine refused every ask of such a text until the stop is made per ask (the coordinator's
    /// pick P2). For G1.
    #[test]
    fn m7_checks_average() {
        group_holds("checks-average");
    }

    /// The nine that state `paths`: RAND-01, RAND-03, SURF-03 (one path replayed), the set RAND-04
    /// (common random numbers in two scenarios), D's bands, paths and `D-13~D1`, and the pair
    /// CUR-01+RAND-01. 200 to 60 000 paths, so this is the target's slow test. For G4.
    #[test]
    fn m7_checks_paths() {
        group_holds("checks-paths");
    }

    /// B's `b12_zero_tax` and `b12_tax`: their tax reads the keyed fill `pit_ded`, which M5a
    /// builds, so both are held for M5a by name (`held.tsv`) and this test compares nothing until
    /// then.
    #[test]
    fn m7_checks_fill() {
        group_holds("checks-fill");
    }

    /// P8-4's text to 2028: R7, the household of P8-2, with a drawn year of the fund and a drawn
    /// bill a month; two paths, and one replayed. `m7/load/p84.py` works both out without refcore.
    /// For G4.
    #[test]
    fn m7_checks_load() {
        group_holds("checks-load");
    }
}
