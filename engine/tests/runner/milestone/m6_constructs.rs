//! Milestone M6's constructs on the engine (issue #267; `MILESTONE-M6.md` row 2): the paper
//! check's probes (`m6/paper/`, unchanged) and T's own corners (`m6/constructs/`), each ask
//! refcore's whole output in `m6/vectors.refcore`, the engine's held to it byte for byte. One
//! test per group (`constructs-<group>` in `m6/vectors.tsv`), so a construct's corners turn
//! green with the group that builds it; every failure of a group is collected before it fails.
//! Where the spec's text and refcore differ, refcore's vector is held "for #268" (`held.tsv`)
//! and `m6_fixes` holds the engine to the text's answer.

#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use tally_runner::engine::run_args;
    use tally_runner::held::is_held;
    use tally_runner::kernel::{difference, vectors};
    use tally_runner::m6::VECTORS;

    /// The groups this target tests, one `#[test]` each.
    const GROUPS: [&str; 8] = [
        "constructs-to",
        "constructs-edges",
        "constructs-digits",
        "constructs-loads",
        "constructs-bound",
        "constructs-rates",
        "constructs-dists",
        "constructs-quantiles",
    ];

    /// Runs every vector of `group` on the engine and holds it to refcore's run.
    fn group_holds(group: &str) {
        let all = vectors(VECTORS).expect("m6/vectors.refcore reads");
        let mine: Vec<_> = all.iter().filter(|v| v.group == group).collect();
        assert!(!mine.is_empty(), "the group {group} has vectors");
        let failed: Vec<String> = mine
            .iter()
            .filter(|v| !is_held("m6_constructs", &v.id))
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
    fn m6_constructs_every_group_is_tested() {
        let named: BTreeSet<String> = vectors(VECTORS)
            .expect("m6/vectors.refcore reads")
            .into_iter()
            .map(|v| v.group)
            .filter(|g| g.starts_with("constructs-"))
            .collect();
        let tested: BTreeSet<String> = GROUPS.iter().map(|g| (*g).to_owned()).collect();
        assert_eq!(
            named, tested,
            "each constructs- group of m6/vectors.tsv has its test here"
        );
    }

    /// `exp`, `ln`, `sqrt` and `pow` `to u` in a text (L §7.3; paper cells D-1 to D-9, D-16):
    /// beside a hole, a hole day, a law date, pins and worlds, the register, a scenario and
    /// `diff`, `check` and `explain`, units, aggregates and `if`; T's steps (1/3, above the
    /// value, 0, below 0, a step per key, a step that is itself rounded), its domain edges
    /// (ln 0, the root of a number just below 0, 0 to a power below 0, a whole power of a
    /// number below 0, the first refusal in the order written) and its two orders of one def.
    #[test]
    fn m6_constructs_to() {
        group_holds("constructs-to");
    }

    /// Values on and beside a cell's edge (L §7.3 "detects it exactly"; the paper check's
    /// edge table): exp 0, ln 1, perfect squares and powers, ties half-even, 1e-60 to either
    /// side; T's twelfth root of 1.01^12 (LH-15's shape), a square of 39 digits and one more
    /// or less than it, a cube root, money's square; and roots past 2^53, where refcore misses
    /// the perfect power (held for #268 item 24).
    #[test]
    fn m6_constructs_edges() {
        group_holds("constructs-edges");
    }

    /// The 4 096 digits of a value beside `to u` (L §7.1, §7.3; D-17): the last argument of
    /// `exp` that fits and the first that doesn't, a value far past the cap (held for #268
    /// item 6). The cap is on the result alone (pick P17, #268 item 25): ln 2 to 1e-4096
    /// answers, exp 0 to 1e-4200 is a plain 1, ln 2 to 1e-4200 is refused at its own ask.
    #[test]
    fn m6_constructs_digits() {
        group_holds("constructs-digits");
    }

    /// The `≈` bound (L §7.3; paper cells D-18 to D-26): beside a hole, a law date, an
    /// expression's pin, an axis, `explain`, `check`, `round` and `prorata`, `min`, `max`,
    /// `abs`, a product by 0, aggregates, a booking; T's two digits rounded up over a power of
    /// ten, hulls that hold 0 or 1, a function of a rounded value in each direction, two
    /// options that differ in the bound alone, units. Held for #268 where refcore drops
    /// `marginal`'s bound (item 2), stops at 96 bits (4), gives no bound where one exists (5),
    /// drops a `%` (8) or names a side "to" (19).
    #[test]
    fn m6_constructs_bound() {
        group_holds("constructs-bound");
    }

    /// `periodic`, `factor`, `accrue` and `dcf` (L §3.3; paper cells D-27 to D-35, D-40, the
    /// edge table): beside a hole, a hole day, a law date, an axis, pins, `check`, `explain`,
    /// aggregates; exact where the power is whole, else rounded once to the step, `RUN-DOMAIN
    /// <function> needs to u` without one (#256; #144's accrue of a monthly rate, waiting in
    /// `later/` since tally 2.1.7); T's rates below 0, leap days and a period of 0 days, each
    /// compounding over each period, and a rounded rate, count or principal under each.
    #[test]
    fn m6_constructs_rates() {
        group_holds("constructs-rates");
    }

    /// `cdf`, `pdf` and `pmf` of L §5.16's families (paper cells D-36 to D-46, the edge table):
    /// beside a hole, a law date, pins, `explain`, `check`, aggregates, units, `orient`; exact
    /// where the table says so; T's far tails on both sides of the precision cap
    /// (`RUN-UNDECIDED`), each family's invalid parameters (`RUN-PARAM`) and the valid ones
    /// beside them, the support's ends, and a rounded argument under each exact function.
    /// Held for #268: a rounded argument's bound (item 1), a `%` (8), a count of four digits
    /// read as a year (20), a far tail refused though decided (21).
    #[test]
    fn m6_constructs_dists() {
        group_holds("constructs-dists");
    }

    /// `quantile` of L §5.16's families, decided exactly where the family is discrete, and one
    /// `crps` of a normal with a rounded mean: a level of 0, 1 or outside [0, 1], a median on
    /// a cell's edge, a level 1e-60 beside it, a level that is a discrete `cdf`'s own value.
    #[test]
    fn m6_constructs_quantiles() {
        group_holds("constructs-quantiles");
    }

    /// Texts load refuses whole (L §7.3, §8.3; D-9 to D-15): a step of another unit or
    /// currency, `exp` of money, an odd power under `sqrt`, `to` on plain arithmetic, no `to`,
    /// a step of 0, money to a power that may not be whole. The engine answered these before
    /// M6; it keeps them so.
    #[test]
    fn m6_constructs_loads() {
        group_holds("constructs-loads");
    }
}
