//! Milestone M6's text answers and its group reviews on the engine (issues #267, #268;
//! `MILESTONE-M6.md` rows 4 and 6). Groups `spec-…`: where the spec's text and refcore differ,
//! or refcore never ends, the text's answer, written and worked by hand (`m6/spec.tsv`, its
//! `section`), stored in `m6/spec.vectors`; refcore's bytes beside each are held "for #268" in
//! `held.tsv`. Groups `fixes-…`: each review's findings as texts (`m6/fixes/<group>/`),
//! refcore's whole output in `m6/vectors.refcore`. One test per group; every failure of a group
//! is collected before it fails. Groups `…-kill-…`: the texts that kill gate 8's survivors
//! (`m6/fixes/gate8/`), a few functions of `num/` each, since a mutant is judged by the tests
//! that enter its function; and three calls the engine declines for their size.

#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::thread;
    use std::time::Duration;
    use tally_runner::corpus::pack;
    use tally_runner::engine::run_args;
    use tally_runner::held::is_held;
    use tally_runner::kernel::{difference, vectors};
    use tally_runner::m6::{SPEC, VECTORS};

    /// The groups this target tests, one `#[test]` each.
    const GROUPS: [&str; 34] = [
        "spec-checks",
        "fixes-g1",
        "fixes-g2",
        "fixes-g2b",
        "fixes-g3",
        "fixes-g4",
        "fixes-g5",
        "fixes-g5b",
        "fixes-i275",
        "fixes-gate",
        "spec-to",
        "spec-digits",
        "spec-bound",
        "spec-rates",
        "spec-dists",
        "spec-quantiles",
        "spec-scores",
        "spec-solve",
        "spec-listings",
        "spec-gate",
        "fixes-kill-hull",
        "fixes-kill-ends",
        "fixes-kill-far",
        "fixes-kill-quantile",
        "fixes-kill-weights",
        "fixes-kill-members",
        "spec-kill-hull",
        "spec-kill-ends",
        "spec-kill-far",
        "spec-kill-quantile",
        "spec-kill-longpoint",
        "spec-kill-shortpoint",
        "spec-kill-falls",
        "spec-kill-rises",
    ];

    /// The text of the three calls declined for their size.
    const REFUSED: &str = include_str!("../../m6/fixes/gate8/refused.tally");

    /// How long such a call may take before its test fails by itself, in tenths of a second.
    const DECLINED_WITHIN: u32 = 200;

    /// Runs every vector of `group` in `store` on the engine and holds it to the stored run.
    fn group_holds(store: &[u8], group: &str) {
        let all = vectors(store).expect("the store reads");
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
            "{} of {} vectors of {group} differ from the stored run:\n{}",
            failed.len(),
            mine.len(),
            failed.join("\n")
        );
    }

    /// Holds `ask` of `REFUSED` to `not implemented`, exit 69: a call past about 10 s of work is
    /// declined before it starts (pick P31). The limit is the engine's own, no sentence of the
    /// spec: these stand at 1.5 to 2.3 times it, so a small change of the estimate moves none,
    /// and a changed limit may, with nothing wrong. The call runs on a thread of its own, so that
    /// one that starts to work ends here, red, and isn't waited for.
    fn declined_before_it_starts(ask: &str) {
        let args = ["run", "refused.tally", "--ask", ask].map(str::to_owned);
        let files = pack(&[("refused.tally", REFUSED)]);
        let call = thread::spawn(move || run_args(&args, &files));
        for _ in 0..DECLINED_WITHIN {
            if call.is_finished() {
                break;
            }
            thread::sleep(Duration::from_millis(100));
        }
        assert!(
            call.is_finished(),
            "{ask}: at work after 20 s, so it was not declined before it started"
        );
        let run = call.join().expect("the run ends without a panic");
        assert_eq!(
            (run.out.as_str(), run.code),
            ("tally run: not implemented\n", 69),
            "{ask}: declined for its size"
        );
    }

    #[test]
    fn m6_fixes_every_group_is_tested() {
        let named: BTreeSet<String> = vectors(VECTORS)
            .expect("m6/vectors.refcore reads")
            .into_iter()
            .chain(vectors(SPEC).expect("m6/spec.vectors reads"))
            .map(|v| v.group)
            .filter(|g| g.starts_with("fixes-") || g.starts_with("spec-"))
            .collect();
        let tested: BTreeSet<String> = GROUPS.iter().map(|g| (*g).to_owned()).collect();
        assert_eq!(
            named, tested,
            "each fixes- and spec- group of M6's stores has its test here"
        );
    }

    /// G1 `interval kernel`'s review (`tmp/m6/review-g1.md`): B1, the precision cap measured
    /// from the value (L §7.3, pick P19), through `cdf(exponential(1), y)` and `accrue`: y at
    /// 65 535.9 bits below 1 answers and at 65 537.3 is `RUN-UNDECIDED`; `accrue` 65 534.2 and
    /// 65 537.0 bits above −1 PLN likewise; a step with no edge there answers. A whole power of
    /// 1e-100 is refused as near an edge too, though it is known exactly (non-blocking 1):
    /// refcore answers it, held for #268 item 26. `m6_real` holds the kernel to the same.
    #[test]
    fn m6_fixes_g1() {
        group_holds(VECTORS, "fixes-g1");
    }

    /// G2's review (`tmp/m6/review-g2.md`; picks P21 and P23): `marginal`'s bound (B1; held, the
    /// text's answers in `spec-bound`), a rate with no `to` over a rounded rate at a fine step
    /// (B2, `bare`), a bound with long ends is kept (B3, `ends`), a `solve` to a step past the
    /// digit cap (B4, `fine`), money beside a num of its currency prints as a num (`digits`);
    /// and the forms its probes crossed that no other text reads, each over a rounded value
    /// (`reads`, `given`, `pins`, `walk`: L §7.3 through them).
    #[test]
    fn m6_fixes_g2() {
        group_holds(VECTORS, "fixes-g2");
    }

    /// The review of G2's fix (`tmp/m6/review-g2-fix.md`; pick P25, how an interval's end is
    /// held): an end nearer 0 than 2^-65536, under `ln` and a reciprocal and as a bound of
    /// tens of thousands of decimals (`small`, `long`), an end far under 2^-96 that keeps its
    /// sign (`tiny`), an exponent that is `≈` and yet one point (`point`), `solve` to a step
    /// past the digit cap over two brackets (`bracket`, #268 item 30).
    #[test]
    fn m6_fixes_g2b() {
        group_holds(VECTORS, "fixes-g2b");
    }

    /// G3's late fix and its review (`tmp/m6/review-g3.md`; pick P31): a tail just under and
    /// just over half a coarse step, in every family that has one (`tails`); the likeliest
    /// count of a binomial at p = 1 (B1, `mode`); which parameter is refused first (B2,
    /// `first`); answers that need no series and no sum (B3, `huge`); an `≈` count or chance
    /// (N2, `count`); a `discrete`'s keys and weights (`weights`, `key_year`, `key_yearout`);
    /// a known step, level or `crps` weights beside a hole (`hole`, picks P34 and P37).
    #[test]
    fn m6_fixes_g3() {
        group_holds(VECTORS, "fixes-g3");
    }

    /// G4's review and its fix's (`tmp/m6/review-g4.md`, `review-g4-fix.md`; pick P36): a
    /// lognormal's quantile near 1 (B1, `near_one`); an `≈` size over thousands of whole numbers
    /// (N1, `wide`); a level that is a sum exactly, just under and just over it (`ties`).
    #[test]
    fn m6_fixes_g4() {
        group_holds(VECTORS, "fixes-g4");
    }

    /// G5's review (`tmp/m6/review-g5.md`; pick P33): a rule's `solve` against its def's type
    /// (B1, `type_…`), `LOAD-TO` where a pin or a scenario replaces the distribution (B2,
    /// `pin_…`, `scen_…`; their queries over a random fact are held to M7, pick P3),
    /// `missing()` in a `replace rule` line (`missing_…`).
    #[test]
    fn m6_fixes_g5() {
        group_holds(VECTORS, "fixes-g5");
    }

    /// The review of G5's fix (`tmp/m6/review-g5-fix.md`; pick P33): what of the run may replace
    /// a distribution, so that its reads load: a scenario's `given` row (B1, `given_…`), a rule
    /// the scenario itself writes (B2, `rule_…`), a pin that reaches a movement's amount (B3,
    /// `walk_…`), a member's own scenario (B4, `member_…`: held to M5c, which runs joint
    /// models). Every query over a random fact is held to M7.
    #[test]
    fn m6_fixes_g5b() {
        group_holds(VECTORS, "fixes-g5b");
    }

    /// Issue #275: a def typed as an index's key whose rule gives a value outside the index is
    /// `RUN-KEY`, for whole numbers, a list, periods, an axis and a stepped range, through a
    /// `replace rule`, a `given` and a pin; and the value inside, which answers.
    #[test]
    fn m6_fixes_i275() {
        group_holds(VECTORS, "fixes-i275");
    }

    /// The gate review (`tmp/m6/gate-review.md`; pick P41), each text beside an exact twin: a
    /// bound ends only where something rounds or books (B1, `last`; B2, `value`); money is
    /// money with a bound or without, as a key (B3, `key`), as a total to share and book (B4,
    /// `share`) and in `ties by` (B6, `ties`, `tied`); a value given to an `int` is read as a
    /// row's (B5, `whole`), wherever an expression gives it one (pick P42, `int`).
    #[test]
    fn m6_fixes_gate() {
        group_holds(VECTORS, "fixes-gate");
    }

    /// `to u` where refcore and the text differ (#268): `RUN-DIGITS`, not `RUN-UNDECIDED`, for
    /// a value past 4 096 digits, and an answer where refcore never ends (items 6 and 27); a
    /// perfect root past 2^53 found exactly (item 24); a root with no step refused, and a step
    /// in a message printed as written (item 27); a step of 0 or less refused beside a hole
    /// (item 33).
    #[test]
    fn m6_fixes_spec_to() {
        group_holds(SPEC, "spec-to");
    }

    /// The bound of a distribution function, a quantile or a `crps` whose argument is `≈`
    /// (#268 item 1, L §7.3): the hull over the argument's interval, then half a step, each
    /// proven by the corpus's second method (`m6/digits.py`); refcore prints half a step.
    #[test]
    fn m6_fixes_spec_digits() {
        group_holds(SPEC, "spec-digits");
    }

    /// The bound where refcore and the text differ (#268, L §7.3): `marginal` carries its
    /// slices' bound (item 2), a nested bound's two digits are decided past 96 bits (item 4),
    /// a hull whose ends pass the digits cap is still a hull, and one whose end passes 2^65536
    /// is `unbounded` (item 5, pick P23), one nearer 0 than 2^-65536 is held as 0 or 2^-65536,
    /// whichever is outward (item 5, pick P25), a `≈` of a `num %` prints value and bound in `%`
    /// (item 8), a value keeps its bound through a typed def, a band's row and a sum (item 27),
    /// `check`'s difference of money and a num prints as a num (item 28).
    #[test]
    fn m6_fixes_spec_bound() {
        group_holds(SPEC, "spec-bound");
    }

    /// Two `factor`s on which refcore never ends (#268 item 6, L §3.3, §7.3): a power 1e-60
    /// above 1/2, just above a cell's edge, and 10 to 5 000.5, past the digits cap; and an
    /// `accrue` whose whole power is known, 1e-20000 above an edge: refused, as any value that
    /// near (item 26, pick P19); and a `sum` of rates over keys, which refcore refuses (item 27).
    #[test]
    fn m6_fixes_spec_rates() {
        group_holds(SPEC, "spec-rates");
    }

    /// `cdf`, `pdf` and `pmf` where refcore and the text differ (#268, L §5.16, §7.3): the hull
    /// over a rounded argument (item 1; a binomial's steps inside the interval included), a
    /// probability in `%` (item 8), a count of four digits as a parameter (item 20), a normal's
    /// far tail, decided on either side (item 21) and answered whatever its size (item 6); an
    /// `≈` count read at its whole numbers alone, a chance past 0 or 1 `unbounded` (item 34); the
    /// first invalid parameter refused before the next is read (item 33); a `discrete`'s keys,
    /// `none` and weights (item 36); a normal's step asked for at load where nothing in the run
    /// replaces the distribution (item 17, pick P33); a `given` distribution's `cdf`, which
    /// refcore can't answer (held to M7).
    #[test]
    fn m6_fixes_spec_dists() {
        group_holds(SPEC, "spec-dists");
    }

    /// `quantile` and `crps` of a rounded argument (#268 item 1): the hull, then half a step;
    /// a `quantile`'s first invalid parameter, or its level, refused first (item 33); an `≈`
    /// size read at its whole numbers (item 34); the median of `negbin(20000, 20000)`.
    #[test]
    fn m6_fixes_spec_quantiles() {
        group_holds(SPEC, "spec-quantiles");
    }

    /// The whole output of `I:M:LH-17` with the text's bounds (#268 item 1, L §7.3): the 136
    /// ruin probabilities whose shape and scale rest on `ln(2) to 1e-30` print the hull's bound,
    /// and 136 lines refcore merges over `lam_round` print once per reading. Built by
    /// `m6/lh17.py`, which first works every figure and bound of refcore's output again.
    #[test]
    fn m6_fixes_spec_checks() {
        group_holds(SPEC, "spec-checks");
    }

    /// `crps` and `orient` where the text and refcore differ (#268, L §5.15, §8): the hull over
    /// a rounded sd, mean or outcome (item 1); the forecast read before the outcome, so its
    /// refusal prints first (item 15); `orient` printed under a `diff` and under a law date that
    /// is a hole (item 18); weights that sum to 0 refused beside a hole (item 33).
    #[test]
    fn m6_fixes_spec_scores() {
        group_holds(SPEC, "spec-scores");
    }

    /// `solve` in a rule where the text and refcore differ (#268, L §5.11, §5.18): a `replace
    /// rule` that holds a `solve` loads, with its version named or not (item 11); a money step
    /// finer than the minor unit is `LOAD-PRECISION`, in a rule and in an ask (item 12); a name
    /// where the bracket takes a literal is refused at load (item 29); the `solve`'s type is
    /// checked against its def's (item 31); `missing()` in a `replace rule` line (item 32).
    #[test]
    fn m6_fixes_spec_solve() {
        group_holds(SPEC, "spec-solve");
    }

    /// What `explain` and `check` print of a `to u` step (#268, L §5.18, §7.3): an inline step
    /// is a cause of its own, at its term's place, what it read nested under it (item 14, pick
    /// P18); a `crps`'s causes in the order written, the outcome last (item 14); a `check` names
    /// a side as written (item 19).
    #[test]
    fn m6_fixes_spec_listings() {
        group_holds(SPEC, "spec-listings");
    }

    /// The gate review's findings where the text and refcore differ (#268, pick P41): the last
    /// share of `rest last` and a `value` keep their bound (item 39), and so does a value
    /// through a def of type `int` (item 27); an `int` given a number that isn't whole, by a
    /// pin, an `as if`, a band's row or argument, an attribute or a record's field, is
    /// `RUN-NOT-INT` (item 40); a pin that gives a key def a value outside its index is
    /// `RUN-KEY` (item 38); a scenario's `given` row is listed with the value it gives,
    /// and not at all where it is refused.
    #[test]
    fn m6_fixes_spec_gate() {
        group_holds(SPEC, "spec-gate");
    }

    /// Where the extremes of a distribution's function stand over `≈` arguments, 49
    /// asks (`num/hull.rs`). refcore drops the arguments' bounds, so every row is held for #268
    /// item 1; what they are judged by is `m6_fixes_spec_kill_hull`.
    #[test]
    fn m6_fixes_kill_hull() {
        group_holds(VECTORS, "fixes-kill-hull");
    }

    /// How an interval's end is held, a value beside a multiple of the step, a chance that needs
    /// no sum (`num/bound.rs`, `real.rs`, `hull.rs`): refcore's bytes where the text agrees.
    #[test]
    fn m6_fixes_kill_ends() {
        group_holds(VECTORS, "fixes-kill-ends");
    }

    /// Far tails of a normal and a lognormal, 10^5 and 10^12 spreads out (`num/normal.rs`).
    #[test]
    fn m6_fixes_kill_far() {
        group_holds(VECTORS, "fixes-kill-far");
    }

    /// Quantiles of a gamma under the step and far up its tail, and of a count at a level that is
    /// a sum exactly, just over it and just under it (`num/quantile.rs`).
    #[test]
    fn m6_fixes_kill_quantile() {
        group_holds(VECTORS, "fixes-kill-quantile");
    }

    /// `crps` with `≈` weights, values and outcome, a weight under 0 among them (`num/score.rs`).
    #[test]
    fn m6_fixes_kill_weights() {
        group_holds(VECTORS, "fixes-kill-weights");
    }

    /// `crps` of 2 000 members with one `≈` weight, the most the engine pairs one by one
    /// (`num/score.rs`): over 3 s, so a test of its own.
    #[test]
    fn m6_fixes_kill_members() {
        group_holds(VECTORS, "fixes-kill-members");
    }

    /// The hull over the whole box of the `≈` arguments, then half a step (#268 item 1, L §7.3):
    /// each worked by looking at the function all over the box, `m6/spec.tsv` naming its two ends.
    #[test]
    fn m6_fixes_spec_kill_hull() {
        group_holds(SPEC, "spec-kill-hull");
    }

    /// An interval's end where refcore's differs (#268 items 1, 4, 27, 36). `size_…` and `long_…`
    /// store how many digits an end is held to (picks P25, P29), which the spec doesn't state: a
    /// change of that precision may move them with nothing wrong.
    #[test]
    fn m6_fixes_spec_kill_ends() {
        group_holds(SPEC, "spec-kill-ends");
    }

    /// The density and the chance over an `≈` spread (#268 item 1), and three shapes of 10^7 and
    /// more that refcore doesn't end (item 6).
    #[test]
    fn m6_fixes_spec_kill_far() {
        group_holds(SPEC, "spec-kill-far");
    }

    /// A gamma's quantile over an `≈` scale (#268 item 1), and two levels a unit of the 70th
    /// decimal beside a sum of 31 chances, which refcore doesn't end (item 6).
    #[test]
    fn m6_fixes_spec_kill_quantile() {
        group_holds(SPEC, "spec-kill-quantile");
    }

    /// P(500 000, x) to 4 000 decimals at an x of 4 000 digits, each proven from two sums of
    /// fractions (#268 item 6). One of the four calls of `gate8/long.tally`, about 2 s each, which
    /// tell a raised estimate of a call's work (`num/series.rs`): a test of its own each.
    #[test]
    fn m6_fixes_spec_kill_longpoint() {
        group_holds(SPEC, "spec-kill-longpoint");
    }

    /// P(2 000 000, 2 020 000) to 4 000 decimals, as `m6_fixes_spec_kill_longpoint`.
    #[test]
    fn m6_fixes_spec_kill_shortpoint() {
        group_holds(SPEC, "spec-kill-shortpoint");
    }

    /// P(10^8, x) to 2 700 decimals, x over the shape, as `m6_fixes_spec_kill_longpoint`.
    #[test]
    fn m6_fixes_spec_kill_falls() {
        group_holds(SPEC, "spec-kill-falls");
    }

    /// P(5 × 10^6, x) to 2 700 decimals, x under the shape, as `m6_fixes_spec_kill_longpoint`.
    #[test]
    fn m6_fixes_spec_kill_rises() {
        group_holds(SPEC, "spec-kill-rises");
    }

    /// The level of a Poisson count at a mean of 300 decimals, 1.65 times the limit.
    #[test]
    fn m6_fixes_refused_a_poisson() {
        declined_before_it_starts("a_poisson");
    }

    /// P(2 × 10^7, x) to 3 300 decimals, 2.3 times the limit.
    #[test]
    fn m6_fixes_refused_b_falls() {
        declined_before_it_starts("b_falls");
    }

    /// The density of a gamma of shape 10^8 to 4 000 decimals, 1.5 times the limit.
    #[test]
    fn m6_fixes_refused_c_mass() {
        declined_before_it_starts("c_mass");
    }
}
