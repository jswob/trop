//! Milestone M7's laws on the engine (`engine/tests/PROPERTIES.md` § M7; `MILESTONE-M7.md` row
//! 4; DONE gate 6). Each record of `properties/m7.corpus` runs on the engine in process and is
//! held to the lines its enumeration proves (`properties/laws_m7.py`), byte for byte; where the
//! text's line isn't refcore's (`held.tsv`, target `m7_laws`), to the text's
//! (`laws_m7::TEXT`). One test per builder's group: the families that hold no movement are
//! G2's, those that do G3's; of the six where chance meets a bank row, a later change or a rule's
//! own supposition, `ROWS` are G3's and `RULES` C's. The laws on a path (`properties/m7_chance.corpus`) have a test each:
//! `draws`, `estimate` and `common` are G4's, `foresight` is C's. `test = false` until M7's marker.

#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use tally_runner::corpus::{records, refcore_runs};
    use tally_runner::engine::run_record;
    use tally_runner::kernel::difference;
    use tally_runner::laws_m7::{CHANCE_CORPUS, CHANCE_REFCORE, M7_CORPUS, M7_REFCORE, expected};

    /// The families whose texts hold no movement.
    const VALUES: [&str; 4] = ["twice", "chain", "where", "stops"];

    /// The families whose texts hold movements, read in some asks or in all.
    const WALKS: [&str; 5] = ["dates", "walk", "days", "cuts", "worlds"];

    /// The families where a bank row stands in for a movement or settles a change, and where
    /// several movements fall on one day.
    const ROWS: [&str; 5] = ["stood", "settled", "busy", "first", "changes"];

    /// The families where a decision supposes an outcome, reads a later plan, or looks ahead.
    const RULES: [&str; 3] = ["supposed", "future", "looked"];

    /// The family of a case, `courses-<family>-<number>`.
    fn family(case: &str) -> &str {
        case.split('-').nth(1).unwrap_or_default()
    }

    /// Runs every text of `families` on the engine and holds it to its enumeration's lines,
    /// collecting every failure before failing.
    fn courses_hold(families: &[&str]) {
        let runs = refcore_runs(M7_REFCORE).expect("refcore's runs read");
        let mut ran = 0_usize;
        let mut failed = Vec::new();
        for r in records(M7_CORPUS)
            .expect("the corpus reads")
            .iter()
            .filter(|r| families.contains(&family(&r.case)))
        {
            ran = ran.checked_add(1).expect("a small count");
            let refcore = runs
                .get(&(r.case.clone(), r.variant.clone()))
                .expect("refcore ran every record");
            let want = expected(&r.case, refcore).expect("the text's line replaces one");
            if let Some(d) = difference(&want, &run_record(r)) {
                failed.push(format!("{}: {d}", r.case));
            }
        }
        assert!(ran > 0, "the corpus has texts of {families:?}");
        assert!(
            failed.is_empty(),
            "{} of {ran} texts differ from their enumeration:\n{}",
            failed.len(),
            failed.join("\n")
        );
    }

    /// Runs every text of one law on a path and holds it to refcore's lines, which
    /// `properties/chance_m7.py` proves by a second method.
    fn chance_holds(law: &str) {
        let runs = refcore_runs(CHANCE_REFCORE).expect("refcore's runs read");
        let mut ran = 0_usize;
        let mut failed = Vec::new();
        for r in records(CHANCE_CORPUS)
            .expect("the corpus reads")
            .iter()
            .filter(|r| r.law == law)
        {
            ran = ran.checked_add(1).expect("a small count");
            let want = runs
                .get(&(r.case.clone(), r.variant.clone()))
                .expect("refcore ran every record");
            if let Some(d) = difference(want, &run_record(r)) {
                failed.push(format!("{}: {d}", r.case));
            }
        }
        assert!(ran > 0, "the corpus has texts of the law {law}");
        assert!(
            failed.is_empty(),
            "{} of {ran} texts break the law {law}:\n{}",
            failed.len(),
            failed.join("\n")
        );
    }

    #[test]
    fn m7_laws_every_family_is_tested() {
        let named: BTreeSet<String> = records(M7_CORPUS)
            .expect("the corpus reads")
            .iter()
            .map(|r| family(&r.case).to_owned())
            .collect();
        let tested: BTreeSet<String> = VALUES
            .iter()
            .chain(WALKS.iter())
            .chain(ROWS.iter())
            .chain(RULES.iter())
            .map(|f| (*f).to_owned())
            .collect();
        assert_eq!(named, tested, "each family of m7.corpus has its test here");
    }

    /// Law 6 on texts with no movement: a query's answer is its courses enumerated. For G2.
    #[test]
    fn m7_courses_over_values_are_their_enumeration() {
        courses_hold(&VALUES);
    }

    /// Law 6 on texts with movements: a draw read at a movement's law date, a day that is
    /// itself drawn, two cuts, two worlds. For G3.
    #[test]
    fn m7_courses_over_balances_are_their_enumeration() {
        courses_hold(&WALKS);
    }

    /// Law 6 where a bank row stands in for a plan or a decision, or settles a later change, on
    /// an earlier day or its own; and each of a day's legs read as far as its own booking. For G3.
    #[test]
    fn m7_courses_beside_bank_rows_are_their_enumeration() {
        courses_hold(&ROWS);
    }

    /// Law 6 on what a rule may know: its own sample pin holds in its queries and the asker's
    /// doesn't, a later plan's leg is refused, a def that looks ahead can be asked. For C.
    #[test]
    fn m7_courses_of_rules_are_their_enumeration() {
        courses_hold(&RULES);
    }

    /// Law 8: a sample is its distribution's quantile at the address's u, correctly rounded. For
    /// G4, on K's samples.
    #[test]
    fn m7_draws_are_their_quantile_at_u() {
        chance_holds("draws");
    }

    /// Law 7: an answer over 2 000 paths lies where its exact answer says it may. For G4.
    #[test]
    fn m7_estimates_lie_around_their_courses() {
        chance_holds("estimate");
    }

    /// Law 1: a path draws the same u at the same address in the model, in a scenario, under
    /// `as if` and at each option of an axis. For G4.
    #[test]
    fn m7_paths_draw_alike_in_every_world() {
        chance_holds("common");
    }

    /// Law 5: a decision on a path sees no draw before its day, a pinned one included. For C.
    #[test]
    fn m7_decisions_on_a_path_do_not_look_ahead() {
        chance_holds("foresight");
    }
}
