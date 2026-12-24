//! Milestone M4's group reviews on the engine (issue #252; `MILESTONE-M4.md` row 5): each
//! review's findings as vectors in `m4/fixes/<group>/`, refcore's whole output in
//! `m4/vectors.refcore` (groups `fixes-…`), and the spec's answer where refcore crashes or
//! answers otherwise in `m4/spec.vectors` (groups `spec-…`, `m4/spec.py`); refcore's bytes
//! beside a spec answer are held "for #n" in `held.tsv`. One test per group, so a review's
//! blocking fix turns its own groups green; every failure of a group is collected before it
//! fails.

#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use tally_runner::corpus::pack;
    use tally_runner::engine::run_args;
    use tally_runner::held::is_held;
    use tally_runner::kernel::{Vector, difference, vectors};
    use tally_runner::m4::{SPEC, VECTORS};

    /// The groups this target tests, one `#[test]` each: refcore's (`fixes-…`) and the
    /// spec's (`spec-…`).
    const GROUPS: [&str; 45] = [
        "fixes-g1",
        "fixes-g2",
        "fixes-g2fix",
        "fixes-g3",
        "fixes-g3fix",
        "fixes-g4",
        "fixes-g6",
        "fixes-g6c",
        "fixes-g6cfix",
        "fixes-gate",
        "fixes-gate8",
        "fixes-gatefix",
        "fixes-gatelead",
        "fixes-narrow",
        "fixes-p12",
        "fixes-p21",
        "fixes-p22",
        "fixes-p23",
        "fixes-p30",
        "fixes-p32",
        "fixes-p40",
        "fixes-p40fix",
        "fixes-p43",
        "fixes-t231g1",
        "fixes-t231g2",
        "fixes-t231g34",
        "fixes-t231g3fix",
        "fixes-t231g58",
        "fixes-t231p1",
        "fixes-t231p1fix",
        "fixes-t231rv1",
        "fixes-t231rv2",
        "fixes-t231rv3",
        "fixes-traced",
        "spec-g1",
        "spec-g2",
        "spec-g2fix",
        "spec-g3",
        "spec-g3fix",
        "spec-gate",
        "spec-p12",
        "spec-p21",
        "spec-p22",
        "spec-p31",
        "spec-t231g3fix",
    ];

    /// Runs every vector of `group` in `store` on the engine and holds it to the stored run.
    fn group_holds(store: &[u8], group: &str) {
        let all = vectors(store).expect("the store reads");
        let mine: Vec<_> = all.iter().filter(|v| v.group == group).collect();
        assert!(!mine.is_empty(), "the group {group} has vectors");
        let failed: Vec<String> = mine
            .iter()
            .filter(|v| !is_held("m4_fixes", &v.id))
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

    /// The M4p run's groups (#270), a list apart so that another run's groups join `GROUPS`
    /// without touching these.
    const M4P_GROUPS: [&str; 7] = [
        "fixes-m4p",
        "fixes-m4pk",
        "fixes-m4pw",
        "fixes-m4pz",
        "fixes-m4px",
        "spec-m4pw",
        "spec-m4px",
    ];

    /// tally 2.3.2's groups (#287), a list apart for the same reason.
    const T232_GROUPS: [&str; 33] = [
        "fixes-t232adjust",
        "fixes-t232ahead",
        "fixes-t232bound",
        "fixes-t232chance",
        "fixes-t232circle",
        "fixes-t232clauses",
        "fixes-t232cut",
        "fixes-t232diff",
        "fixes-t232fields",
        "fixes-t232figure",
        "fixes-t232gate",
        "fixes-t232given",
        "fixes-t232keys",
        "fixes-t232known",
        "fixes-t232left",
        "fixes-t232lists",
        "fixes-t232mutants",
        "fixes-t232names",
        "fixes-t232odds",
        "fixes-t232one",
        "fixes-t232order",
        "fixes-t232review",
        "fixes-t232rules",
        "fixes-t232solve",
        "fixes-t232turned",
        "fixes-t232types",
        "fixes-t232walk",
        "spec-t232c",
        "spec-t232fields",
        "spec-t232figure",
        "spec-t232given",
        "spec-t232names",
        "spec-t232one",
    ];

    #[test]
    fn m4_fixes_every_group_is_tested() {
        let named: BTreeSet<String> = vectors(VECTORS)
            .expect("m4/vectors.refcore reads")
            .into_iter()
            .chain(vectors(SPEC).expect("m4/spec.vectors reads"))
            .map(|v| v.group)
            .filter(|g| g.starts_with("fixes-") || g.starts_with("spec-"))
            .collect();
        let tested: BTreeSet<String> = GROUPS
            .iter()
            .chain(&M4P_GROUPS)
            .chain(&T232_GROUPS)
            .map(|g| (*g).to_owned())
            .collect();
        assert_eq!(
            named, tested,
            "each fixes- and spec- group of M4's stores has its test here"
        );
    }

    /// G1 `pins-accrue`'s review (`tmp/m4/review-g1.md`), refcore's bytes for each probe's
    /// asks: B1, a per-tuple pin whose value names two bindings inside a walk's read (`last`,
    /// `bal`, `flows`, `value`, a `count` over a span; `B1_min`, `p2_unordered`, `p14_bal`,
    /// `b1_reads`), which stops the run "not implemented" (L §5.11 A pin's keys, §8.2); the
    /// crossings both engines answer alike; and, held for #255, B2's holes and the
    /// non-blocking rows where refcore is wrong.
    #[test]
    fn m4_fixes_g1() {
        group_holds(VECTORS, "fixes-g1");
    }

    /// G2 `paper`'s review (`tmp/m4/review-g2.md`), refcore's bytes for each probe's asks:
    /// B1, a bare key pinned on a key input or def, whose keyed check prints its difference
    /// and whose key arithmetic answers (`b1_pinkey`, `b1b`, `b15_pinkey2`, `a8_more`; L §4.2,
    /// §5.18, §3.2 Inline figures); B3 across indexes, two `by 3` month keys differing by
    /// months (`g3_min`, `a10_steps` `c1`); B4, a four-digit figure pinned on a `year` is the
    /// year, on a date or month `LOAD-UNIT` (`b11_yearmin`, `b4_date`, `b13_ratety`); the
    /// crossings both engines answer alike, a bare figure on `num %` among them; and, held for
    /// #255, B3's step counts within one index, B4's `LOAD-KEY` on a year-index key, B5's
    /// open-index difference and B6's `num %/year` pin.
    #[test]
    fn m4_fixes_g2() {
        group_holds(VECTORS, "fixes-g2");
    }

    /// G2's fix review (`tmp/m4/review-g2fix.md`) under picks P13 to P16, refcore's bytes:
    /// a four-digit pin on a key target outside its index, or of another period, is refused
    /// `LOAD-KEY` as the same row is (P16 F2: `p7_yk_out`, `p5_b4`, `r3_y4_mk`, `r3_y4_dk`;
    /// the rows `p6_row_*`); keys of a plain day index subtract (`r2_dayidx`); `b + (a - b)`
    /// is `a` on a `by 3` index (`r1_by3`, P15); `n = 0` with a known day refuses `RUN-ZERO`
    /// (`q5_zero`); a known `never` alone in `add_business` and `is_business`; held for #255,
    /// refcore's hole beside a `never` day or `n = 0`, its `RUN-DOMAIN` for `never`, its
    /// `with mk = 2026-08` on a `by 3` key, and its `LOAD-KEY` on `p4_yk`'s in-index pins.
    #[test]
    fn m4_fixes_g2fix() {
        group_holds(VECTORS, "fixes-g2fix");
    }

    /// G3 `walked`'s review (`tmp/m4/review-g3.md`, pick P18), refcore's bytes for `explain`
    /// of a decision's `flows` or `count`: B2, a hole running read prints its question
    /// (`f6_holerun` `e_wb`, `f11_window` `e_cu`); B3, under a `with` axis pin (`f7_axpin`);
    /// B4, two decisions refused `RUN-ORDER` print no body (`f12_order`, `f11_runorder`); B5
    /// and non-blocking 1, `count` and `sum` over transfers with a decision member and a
    /// `where` (`f13c_count_where`, `f13_bind`, `f13b_bind_plan`); the `inputs-of` asks;
    /// held for #255, B1's explains, where refcore lists runs outside the cell's key or span
    /// or another move's.
    #[test]
    fn m4_fixes_g3() {
        group_holds(VECTORS, "fixes-g3");
    }

    /// G3's fix review (`tmp/m4/review-g3fix.md`) under pick P20, the read set of a decision's
    /// `flows` or `count`, refcore's bytes: a `count` lists a false-`when` member's reads (F2:
    /// `c6_count_false_when`, `c5_dec_false`, a plan's in `c7_count_plan_false`); a refused
    /// order lists each tested instance's `when` and amount (F1: `RUN-ORDER` in
    /// `o1_order_inputs`, `c1_false_when`, `RUN-TIE` in `t1_tie`, `t2_tie_inputs`); a plan whose
    /// `when` is false, through `explain flows`, answers (`c2_plan_false`, `c3`, `c4`); held for
    /// #255, the `inputs-of` lists that leave those reads out and the explains that list
    /// another move's runs.
    #[test]
    fn m4_fixes_g3fix() {
        group_holds(VECTORS, "fixes-g3fix");
    }

    /// Pick P21 (G3's last fix's STOP-REPORT): M3's whole run `t221-gd/216-o0` is held for #255
    /// for its `i2` (a refused member's reads, P20), so its other asks gate here one by one,
    /// refcore's bytes (`m3/fixes/t221/o216/o0.tally`: `f`, `ra`, `r1` to `r4`, `i1`).
    #[test]
    fn m4_fixes_p21() {
        group_holds(VECTORS, "fixes-p21");
    }

    /// G4 `backlog`'s review X1, pick P28 (`tmp/m4/review-g4.md`), refcore's bytes: a `given`
    /// row in a version that governs from 2026 on, read at a law date after the cut, prints its
    /// `held:` line as an `input` there does (`m4/fixes/g4/h1_held` `q_late`, and `q_x`, the
    /// input; L §8.2's `held:` row).
    #[test]
    fn m4_fixes_g4() {
        group_holds(VECTORS, "fixes-g4");
    }

    /// The performance groups' guard (U1, `tmp/m4/perf-plan.md` §5 items 1 and 4), refcore's
    /// bytes, which no G6 group may move: a register that grows month by month through a
    /// decision's nested balance reads, printed in code-point order where a key seen later
    /// sorts first (`z10[…]` before `z1[…]` before `z_1[…]`, `aa[…]` first; `held:` past the
    /// cut; `r1_register`); `with uncertain` across a projection's window, an uncertain
    /// movement on its first and last days, the days beside them, one fulfilled, one with a
    /// hole day (`u1_uncertain`).
    #[test]
    fn m4_fixes_g6() {
        group_holds(VECTORS, "fixes-g6");
    }

    /// Fence F7's own realities (`m4/narrow/`, perf plan §5 items 2 and 3; the CLI's
    /// `narrow_oracle` runs them under `Plans::Narrow` and `Plans::Whole`), refcore's bytes:
    /// `o.fulfils` read at a past booking cut while another instance of the named move refuses,
    /// is a hole or has a hole day, and where the named instance itself does (`n1_fulfils`);
    /// `flows(mv, span)` read so, on a span's first and last days, a window day inside a span
    /// and a missing day that may fall in any (`n2_flows`); projections whose window holds or
    /// excludes a hole-day instance and instances on its first and last days (`n3_window`).
    #[test]
    fn m4_fixes_narrow() {
        group_holds(VECTORS, "fixes-narrow");
    }

    /// G6c's review B1 (`tmp/m4/review-g6c.md`), refcore's bytes: the links an observation names
    /// at a past cut give their reads to the reader that reads them, whichever instance first
    /// enters the narrow read there (`p09b_pin` `zp`: no `pinned:` line; `p09_first_min` `i`: no
    /// `v:ok[2026-01]`; L §8.2 One read set, R-130).
    #[test]
    fn m4_fixes_g6c() {
        group_holds(VECTORS, "fixes-g6c");
    }

    /// P22's refcore bytes, every one held for #255 (so the group holds none today): `n4_own`'s
    /// asks, where refcore's `o.fulfils` builds the named move's whole list with its amounts, and
    /// `n2_flows`' `e_jan` and `i_may`, a plan's `flows` read set; the text's answers are
    /// `spec-p22`'s.
    #[test]
    fn m4_fixes_p22() {
        group_holds(VECTORS, "fixes-p22");
    }

    /// The widening's fix review (`tmp/m4/review-g6cfix.md`), X1's corners where refcore answers
    /// and reads no link at the ask's cut that names the reader's own instance: an amount that
    /// refuses (`RUN-NEG`) or is a hole, a day that is a hole, a `when` false (`RUN-RECORD`) or a
    /// hole (`x1a_amounts`, `x1b_when` `k`, `f`, `l`, `n`); the control reading the rows by their
    /// place (`x1e_nofulfils`); `loose` alone at the cut and at months no link names
    /// (`x1d_selfk_min` `l`, `x1g_order` `l1`, `l3`).
    #[test]
    fn m4_fixes_g6cfix() {
        group_holds(VECTORS, "fixes-g6cfix");
    }

    /// P30's refcore bytes, every one held for #255 (so the group holds none today): `o.fulfils`
    /// naming the reading move's own instance at the ask's cut, where refcore builds the move's
    /// plan and stops `ENGINE-INVARIANT` (`RUN-CYCLE` for `x1d_selfk_min` `f`), alone and in both
    /// ask orders (`x1h_order_min`, `x1g_order`, `x1d_selfk_min`); the statement's answers are
    /// `spec-p30`'s.
    #[test]
    fn m4_fixes_p30() {
        group_holds(VECTORS, "fixes-p30");
    }

    /// P32, the coordinator's probes on P30 (`m4/fixes/p32/`), refcore's bytes: an observation
    /// naming its own reader, whose day reads the reading cell (`e_selfcycle`, held for #255:
    /// refcore answers `loose[2026-04]` 0.00 PLN where L §5.11 refuses the cycle); a `when`
    /// reading the cell (`b_whencycle`: `l4`, and `l24`, `f` held, where refcore refuses with its
    /// old list guard); a `when` false on the named instance (`c_nowhen`, `RUN-RECORD`); a pin of
    /// the day by `with` and `as if` (`d_pin` `fw`, `fa`). The text's lines are `spec-p32`'s.
    #[test]
    fn m4_fixes_p32() {
        group_holds(VECTORS, "fixes-p32");
    }

    /// The gate review's probes (`tmp/m4/gate-review.md`, `m4/fixes/gate/`), refcore's bytes:
    /// B1, a rate literal pinned on a `rate` by `with` and `as if` (`c02_ratepin`, `p_c1` `p16`,
    /// `s01_solve` `s8`); B2, an untaken or empty term holding `round` with a read mode,
    /// `accrue` or a per-tuple pin (`B2_empty_sum_min`, `o03_bare`, `p_s1` `q5`, `q6`, `q12`);
    /// X1, `solve`'s centre to a minor unit (`s02_solve_minor` `a2`); X3, `explain` above back
    /// pay (`p_X3_explain_backpay_min` `z2` to `z5`), and `p_g5x`'s three stops, held for #255
    /// (P31: refcore lists swap's whole list; the text's lines are `spec-gate`'s).
    #[test]
    fn m4_fixes_gate() {
        group_holds(VECTORS, "fixes-gate");
    }

    /// The gate fix's review (`tmp/m4/review-gatefix.md`, `m4/fixes/gatefix/`), refcore's bytes:
    /// G1, `solve` through a money def at step 3's centre (`x1_min`, `x1_grossup2`, `r4` `h5`,
    /// `s3` `i3`; P36); G2 and G3, an empty `sum` or a bare branch beside a leg's `flows`, a keyed
    /// place's `bal`, a band read, `band_lo`, a place of `any` unit, `pow`, `accrue` of a band
    /// (`b_legflows*`, `b_keyedbal*`, `b_roundband`, `b_bandif`, `t1_*`, `t2_*`), each 0 in its
    /// term's load type (P36); `b_bindbal`, a place bound by `for p in accounts` (a bare 0).
    #[test]
    fn m4_fixes_gatefix() {
        group_holds(VECTORS, "fixes-gatefix");
    }

    /// The coordinator's probes on the gate's fixes (`m4/fixes/gatelead/`), refcore's bytes:
    /// P36's bare 0s and empty terms (`p36_t1`, every ask; `a7` held for #255, where refcore
    /// prints `0` for money PLN; `a12`, a rate's bare 0, prints `0` on both), and P37's settled
    /// back pay (`x3_settled` `z3`, `z4`; `z5`, `e5` held for #255, where refcore's `explain`
    /// leaves out the settling movement). The text's lines are `spec-gate`'s.
    #[test]
    fn m4_fixes_gatelead() {
        group_holds(VECTORS, "fixes-gatelead");
    }

    /// Gate 8's survivor sort (`tmp/m4/gate8/survivor-sort.md`, its K rows; `m4/fixes/gate8/`),
    /// refcore's bytes, each an ask that tells a narrow read's code from a surviving mutant:
    /// a list that stops at a refused `where` (`k_stop`), a link's `assumed` `when` absorbed by
    /// the move's first reader (`k_pin`), a hole domain (`k_hole`, and `k_r35` with a version
    /// known before the cut), an uncertain kind (`k_unc`), a refused day (`k_day`, and
    /// `k_dayref` through an existence read), B1's shape at the link's own day (`k_b1`), a
    /// refused tuple's instance named by `o.fulfils` read by its id or in a binding (`k_r60`,
    /// `k_r65`), and `x1r`, every spend tuple refused, whose `l24` refcore refuses with its
    /// list guard (held for #255; the text's lines are `spec-gate8`'s).
    #[test]
    fn m4_fixes_gate8() {
        group_holds(VECTORS, "fixes-gate8");
    }

    /// P40's two cases, refcore's bytes: B1, an existence read takes only what decides that
    /// the instance exists, so no other instance's link's `assumed:` line (`k_link` `qz`, after
    /// `qa` and before it, and `qa` alone; refcore's bytes are the answer, green since P40's fix,
    /// 8f6f4338); B2, a list that stops gives that stop to every read of it (`k_stop3`,
    /// `k_stop2`, each ask alone and in both orders), where refcore prints `ENGINE-INVARIANT`:
    /// held for #255, the text's lines are `spec-p40`'s.
    #[test]
    fn m4_fixes_p40() {
        group_holds(VECTORS, "fixes-p40");
    }

    /// P40's fix and P42's (8f6f4338, b9969e50), the builder's crossings and the coordinator's
    /// probes (`m4/fixes/p40/`), refcore's bytes: a list that stops read nine ways, alone and in
    /// orders (`c1_stop`); existence reads beside a link whose `when` reads an `assumed` row,
    /// open, closed, of a refused tuple and of a decision's instance, and their `explain`, alone
    /// and in both full orders (`c2_link`, `c3_dec`, `c4_when` with pins and a decision's running
    /// `when`, `c5_wref` with a refused `when`); P40's probes (`p40a` a stopping list, `p40b` a
    /// whole one; `e4` left out). Where refcore prints its B2 fault after another ask, its list
    /// guard, P22's whole-list reads or an answer load refuses (P43, `c4_when` `qo`), held for
    /// #255 with the text's lines in `spec-p40fix`; `c4_when` `efo` isn't stored (#256). Since
    /// P43's fix (ca2f2ea2) and P44, eleven `explain` asks of `c2_link`, `c4_when` and `c5_wref`
    /// list the named instance's own `where` row first: held for #255, `spec-p43`'s lines.
    #[test]
    fn m4_fixes_p40fix() {
        group_holds(VECTORS, "fixes-p40fix");
    }

    /// P43's fix (ca2f2ea2): `explain` lists the `where` rows an existence read rests on.
    /// Refcore's bytes for `p40b` `e4`, alone and beside `f`, and the builder's `c6_own` (a
    /// def reading its own move's flows through an existence read); held for #255 where refcore
    /// adds the whole list's rows or refuses with its list guard (`RUN-CYCLE`), the text's lines
    /// in `spec-p43`; `c6_own` `l4`, `c4`, `f3` gate.
    #[test]
    fn m4_fixes_p43() {
        group_holds(VECTORS, "fixes-p43");
    }

    /// Picks P23 and P24, G4 `backlog`'s: refcore's bytes for `explain` under an axis `*`
    /// (`fixes/g3/f5_cross` `e_pr`, `RUN-DIV`, held for #255 since P31: the text's lines are
    /// `spec-p31`'s) and under a hole axis (`fixes/g3fix/h2_plan_hole_axis` `e_cw`, `e_sm`), and
    /// a `given` row marked `assumed` printing its `assumed:` line (`fixes/g6b/g1_given_assumed`
    /// `q`; L §8.2).
    #[test]
    fn m4_fixes_p23() {
        group_holds(VECTORS, "fixes-p23");
    }

    /// F7's traced reads, apart so `fixes-narrow` gated green while the engine stopped them "not
    /// implemented": `explain` of a `flows` whose plan reads `o.fulfils` at its day's cut
    /// (`n1_fulfils` `e_feb`) and of a hole booking's skipped read (`p06_holebook_io` `e1`);
    /// refcore's bytes, which list the named move's whole list, both held for #255 since P31
    /// (the text's lines are `spec-p31`'s).
    #[test]
    fn m4_fixes_traced() {
        group_holds(VECTORS, "fixes-traced");
    }

    /// tally 2.3.1's group 1 (#259; the plan's §2, §8.1, §12, §16 row 1), refcore's bytes at
    /// the first pin's texts (`m4/fixes/t231g1/`, the writer's W1 tests and the critic's
    /// probes): what an operation decides (R1) — `any` and `all` by a deciding term in every
    /// order (`anyall_first`, `anyall`), a check not made on a hole (`chk`, `hd_sign_q`), a
    /// window comparison naming both days (`win2`), step 5's hole beside two candidates
    /// (`a03_conflict_hole`), `same`'s two days as bounds (`same2`), a hole-day decision's legs
    /// the hole by every path (`holeday`, `holeday_b`), an uncertain hole-day movement left out
    /// (`b1e`), a lifespan's end against a hole balance printing the balance's hole (#248 face
    /// (b): `life_amt`, `life_day`, `j3q`); `never` the latest date in ordering (S9, `never`);
    /// `age_months` in the calendar's last month (S23, `age_last`).
    #[test]
    fn m4_fixes_t231g1() {
        group_holds(VECTORS, "fixes-t231g1");
    }

    /// tally 2.3.1's group 2 (#259; the plan's §3, §7, §10, §16 row 2), refcore's bytes at
    /// the second pin's texts (`m4/fixes/t231g2/`): an instance's existence is one cell (R6) —
    /// a refused `where` stands for its tuple alone (`where2`, `k_stop3_nodiv`), the order of
    /// its reads (`w1_day` to `w5_whenhole`, `hdfalse`), a field read of a missing instance
    /// `RUN-NONE` (`x_none`), a tuple reading another tuple of its move (`selfread`), a
    /// decision's link judged at its walk point (`dec_link`, `exist_mark`), a row fulfilling an
    /// instance that doesn't exist (`k_refw`, `RUN-RECORD`); a link's reads only for the readers
    /// that rest on it, a refused link refusing them (item 6: `first`, `l_false`).
    #[test]
    fn m4_fixes_t231g2() {
        group_holds(VECTORS, "fixes-t231g2");
    }

    /// tally 2.3.1 G1's review (`tmp/spec-2.3.1/inputs/review-g1.md`), refcore's bytes where
    /// the rulings give refcore's line (`m4/fixes/t231rv1/`): B1, a refused `where` under
    /// `any`/`all` (`p21_where_min`, `p02_where_refused`); B2 and B3, step 5's hole and its
    /// `explain` beside two candidates (`p20_step5_min`, `p04_step5`); B4, a scenario turning
    /// a `same` pair into equal amounts on two days (`p16`); B5, a decision side of a two-day
    /// `same` (`p18_same_dec`); B6, `explain` of the last day where a reading comes between
    /// (`p09_same_two`); N1, every side of a three-sided `same` (`p10_same_three`). Left out,
    /// for the writer: `p09` `f_a`, `f_b`, `p10` `fb`, `fy` (refcore's `flows` over the two
    /// days) and N5's `p03c` (refcore still refuses where a member decides).
    #[test]
    fn m4_fixes_t231rv1() {
        group_holds(VECTORS, "fixes-t231rv1");
    }

    /// tally 2.3.1's groups 3 and 4 and the writer's W2d on the fifth pin (#259), refcore's
    /// bytes from the writer's new tests (`m4/fixes/t231g34/`): R3, a pin is a row of its
    /// target (`pinrow`, `p5_b3`, `p4_holeone`); R5, keys and periods are points (`points`,
    /// `keys`, `a5_none`); S21 and S22 (`a6_inv`, `a10_zero`, `b1_reads`); the law date and the
    /// cut on one line (`lawpin`, `lawpin_q4`, `_q5`, `_q7`, `lawclock`); the singletons
    /// (`none_eq`, `tuple`, `beats_chain`, `beats_ver`, `order_cycle`, `axis_pins`); a
    /// made-to-exist instance's day (`i3_later`). Left out: value asks only (rulings 21), and
    /// the link class (`dl_chk5`, the lead's change of 2026-11-24).
    #[test]
    fn m4_fixes_t231g34() {
        group_holds(VECTORS, "fixes-t231g34");
    }

    /// tally 2.3.1 G1's and G2's fix reviews (`tmp/spec-2.3.1/inputs/review-g1fix.md`,
    /// `review-g2fix.md`), refcore's bytes on the third pin where rulings 17 and 19 give its
    /// line (`m4/fixes/t231rv2/`): statement A, a member of `any`, `all`, `sum` (`f01` to
    /// `f05`, `f14`); step 5 beside a beaten candidate (`f06` to `f08`); statement B, a `same`
    /// group's days (`f10`, `f11`, `s2` to `s4`); statement C, a refused link on every timeline
    /// with its read set (`b1_*`, `b3_*`, `b5_*`, `q2_*`, `q3_cmp`); statement D, step 7's
    /// mark at load (`b4_first`, `b6_*`). Left out, refcore lagging a ruling: every side listed
    /// (`f09` c9, `f13` c9, s3, n3), B5's decision sides (`f12` b6, b8, c8; `s5`'s seven),
    /// `explain`'s scope (ten `ef`, `efc` asks), `f10` p8 (refcore's parts crash); no ruling
    /// yet: `dy` of an early row's own decision, an anchor after a refused early row
    /// (`q2_reset` fc, b04, b06).
    #[test]
    fn m4_fixes_t231rv2() {
        group_holds(VECTORS, "fixes-t231rv2");
    }

    /// tally 2.3.1's G2 rest review (`tmp/spec-2.3.1/inputs/review-g2rest.md`), its probes on
    /// the sixth pin (`m4/fixes/t231rv3/`): links by part 1 (rulings 22, the user's P23 to P27:
    /// a row stands in for the instance its `fulfils` names, by the name alone; a decision's
    /// own-day row at its point; a dead link in the residual ledger alone), on the forms the
    /// review built for statements C to E (`q1_plan*`, `q5_*`, `c_order`, `dl_whenref_k`,
    /// `p15_axis`, `wt_*`). Value asks only (rulings 21); left out, refcore lagging the review's
    /// B1, B2, N4, N6 then (`hd_false*`, `cyc_link`, `*_nowhen`, `p16_*`).
    #[test]
    fn m4_fixes_t231rv3() {
        group_holds(VECTORS, "fixes-t231rv3");
    }

    /// The M4p run's staleness probes (#270; `m4/fixes/m4p/`): one text per value the engine
    /// keeps under ids, each printing another byte if the value were read past its key
    /// (E §3.2; `MILESTONE-M4.md` § M4p lists what each catches). `askcut2` `c3`, `askcut4`
    /// `c5` and `askcut5` `c7`: a `known` pin of the `with` clause moves the ask's cut after its
    /// values were read, so a `held:` line went missing (#271; L §8.2, K is the ask's cut).
    #[test]
    fn m4_fixes_m4p() {
        group_holds(VECTORS, "fixes-m4p");
    }

    /// The M4p run's G4, a projection's window of its cut's plan (#270; `m4/fixes/m4p/standing`,
    /// `edgedays`, `absent`, `leftout`, `months`, `served`, its review's texts, and `walked`,
    /// `spans`, T's): holes before the window and on no day, a plan and a decision on its first
    /// and last day, a false `when`, what decided a movement outside a span (E §4.2, §4.3, L
    /// §8.2); `perline`, `explain` under a pin's day as written.
    #[test]
    fn m4_fixes_m4pw() {
        group_holds(VECTORS, "fixes-m4pw");
    }

    /// The M4p run's last rows (#270; `m4/fixes/m4p/leak_where`, `leak_def`, `twice`, `anchored`,
    /// `lastday`, `samelegs`, `dechole`, `explproj`): a binding's value gone at the next one, two
    /// movements of one id that don't come, a balance after an anchor, a false `when` on a read's last
    /// day, one movement stated on two days, a decision's key written twice on a hole day; and the
    /// texts held for an issue (`rowed`, `readorder`, `pads`, `booked`, `member`). Then gate 8's
    /// survivors: a fulfilled payment's own day (`fulfilled`), a statement after a payment that
    /// didn't come (`reopened`), a decision on its scenario's first day (`fromday`), the count of
    /// a scenario's decisions left out (`countout`), a refused payment to an account nobody named
    /// (`unsetplace`), one payment on two days, `modelled` (`samemodel`). L §5.11, §5.14, §5.18, §5.19, §6.1, §6.4, §8.2, §8.4.
    #[test]
    fn m4_fixes_m4pz() {
        group_holds(VECTORS, "fixes-m4pz");
    }

    /// `perline`'s `a1`, `explain` under a `known` pin formed per tuple, which refcore stops at
    /// (`REFCORE-NOT-YET`; #271, pick P13), L §5.11, §8.2; and `samemodel`'s `after`, a `modelled`
    /// read whose holes are the plain read's, where refcore keeps one (#273), L §5.19.
    #[test]
    fn m4_fixes_spec_m4pw() {
        group_holds(SPEC, "spec-m4pw");
    }

    /// The M4p run's G2 review, F1 (#270; `m4/fixes/m4p/f1_min`, `f1_forms`, `alike`): two keys
    /// of a stepped range that print alike and that `==` tells apart, a money and a number of
    /// its currency, share a number, so an input's kept read answered for the other. The value,
    /// a hole, a row's `assumed`, a pin; and the pairs that are one key (L §2.5, §4.6, P §3.3).
    #[test]
    fn m4_fixes_m4pk() {
        group_holds(VECTORS, "fixes-m4pk");
    }

    /// The M4p run's G1 review, B1 (#270; `m4/fixes/m4p/b1_min`, `cross`): an ask whose `law`
    /// names its `for`'s variable binds its tuples in one engine and answers each in another,
    /// so a key's number carried across named another key. Each form an ask can take, over an
    /// index, a kind and two keys, for inputs and defs, in a scenario's world and between two
    /// stacks of scenarios (L §2.5, §5.18, §6.4).
    #[test]
    fn m4_fixes_m4px() {
        group_holds(VECTORS, "fixes-m4px");
    }

    /// B1's forms refcore stops at (`REFCORE-NOT-YET`): a `with` pin and an `as known` formed
    /// per tuple (`b1_forms` `a1`, `a3`, `b4`), and an `as known` clause that reads by the
    /// tuple's key itself, in an engine of its own (`cross` `known_in`, `known_def`). L §5.11,
    /// §5.18.
    #[test]
    fn m4_fixes_spec_m4px() {
        group_holds(SPEC, "spec-m4px");
    }

    /// tally 2.3.1's part 1 (rulings 22), the critic's probes (`tmp/spec-2.3.1/inputs/
    /// critic-part1.md`, `m4/fixes/t231p1/`): a decision's own-day row at its point, the link
    /// good or dead (`d1_point*`); a dead link's numbers (`p1_badlink`); a missing leg refused
    /// at load, `LOAD-LEG` (`l1_lacks`); a row's period from its named tuple (`f1_for`); a hole
    /// instance its rows fulfil (`h1_hole`); a link to an adjustment, §5.14.3's (`a1_adj`); a
    /// field read through `o.fulfils` (`o1_fields`); step 7's reach through that read
    /// (`m1_mark*`). Value asks only (rulings 21).
    #[test]
    fn m4_fixes_t231p1() {
        group_holds(VECTORS, "fixes-t231p1");
    }

    /// tally 2.3.1's groups 5 and 8 on the sixth pin, refcore's bytes from the writer's new
    /// tests (`m4/fixes/t231g58/`): R4, one printer (`held:` once per row and keys read,
    /// `heldruns`; a check's sides in their declared type, `pct`; `RUN-NONE` naming its read,
    /// `nonewords`; a one-day window and a tuple, `win1`; a bare 0 in a nested `if`,
    /// `p36_t1`); W8, a mean of rates is a rate (`b3`), a fraction pin is a row (`n3`), two law
    /// pins in one `as if` overlap (`n6`). Value and `held:` asks (rulings 21, P24).
    #[test]
    fn m4_fixes_t231g58() {
        group_holds(VECTORS, "fixes-t231g58");
    }

    /// tally 2.3.1's G3 fix review on the eighth pin (`tmp/spec-2.3.1/inputs/review/g3fix/`,
    /// `m4/fixes/t231g3fix/`, one text per ask): statement G, a pin read as its target's row
    /// (rulings 24: its value typed at the target's type, a key at the target's index through
    /// brackets, a sign and both arms of an `if`; `LOAD-KEY` off the grid, the row's words for
    /// a wrong type), returned tuples as keys, a mean of rates, a date literal in a rule. Only
    /// the asks both interpreters print alike, value asks only.
    #[test]
    fn m4_fixes_t231g3fix() {
        group_holds(VECTORS, "fixes-t231g3fix");
    }

    /// tally 2.3.1's part-1 fix review on the eighth pin (`tmp/spec-2.3.1/inputs/review/
    /// part1fix/`, `m4/fixes/t231p1fix/`): links, frozen in this round (#262, the user's P38):
    /// the asks both interpreters print alike gate; those where they differ, or where either
    /// departs from statement F, are held for #262 by name. Value asks only.
    #[test]
    fn m4_fixes_t231p1fix() {
        group_holds(VECTORS, "fixes-t231p1fix");
    }

    /// P12, the one statement for built-ins (`tmp/m4/auto-picks.md`; G1's fix review F1,
    /// `tmp/m4/review-g1fix.md`): refcore's bytes for each cell of `m4/fixes/p12/`'s
    /// `accrue`, `periodic`, `factor`, `round`, `dcf`, `add_business`, `last_business`,
    /// `schedule` and `is_business` (a hole in each argument, alone, with another hole, or
    /// beside each other argument's refusal or a `never` day; two refusals) where refcore
    /// gives the text's answer, a `none` calendar read at a day the line doesn't know among
    /// them (P13: the hole); F1, a hole compounding code in `periodic` is the hole (`F1_min`,
    /// `F1_if`, `c1_codehole`, `periodic` `h_c`); held for #255, the cells where refcore is
    /// hole-first.
    #[test]
    fn m4_fixes_p12() {
        group_holds(VECTORS, "fixes-p12");
    }

    /// G1's review, the spec's answers (#255): B2, a refusal outranks a hole in `accrue`,
    /// `periodic`, `factor` and `round` (L §8; each from refcore's run of a twin that states
    /// the hole); a second pin on one hole keeps its `pinned:` line (L §8.2); `explain`'s
    /// `see [n]` in one world (E §10); ranges and inverses over rates (L §3.3, §5.11);
    /// `nominal 0` (`RUN-DIV`); `with` pins naming the ask's `for` (L §5.18), where refcore
    /// crashes. The written ones are G1's build's answers, checked by hand.
    #[test]
    fn m4_fixes_spec_g1() {
        group_holds(SPEC, "spec-g1");
    }

    /// G2's review, the spec's answers: B2, a `none` side of a keyed check prints no
    /// difference (L §5.18, §3.1; written, where refcore crashes); and for #255, B3, keys of a
    /// range `by n` differ by its periods (L §4.2, from twins without `by n`); B4, the key
    /// 2024 of a year index (a twin pinning it through an input); B5, an open index's keys
    /// print no difference (L §5.6, written); B6, `with g = 5` on `num %/year` is
    /// `0.05 1/year` (L §3.2, a twin pinning `5 %/year`). The written ones were checked by hand.
    #[test]
    fn m4_fixes_spec_g2() {
        group_holds(SPEC, "spec-g2");
    }

    /// P12's answers (#255): a built-in's known argument that alone forces a refusal (`none`,
    /// a monthly rate, `discount`, `nominal 0`, a step not positive, `n = 0`, a `never` day)
    /// refuses it before any hole (L §8; from twins stating the hole; `RUN-DIV`, a `none`
    /// roll, `RUN-NONE never in …` (P16) and `RUN-ZERO` with the hole printed (P14) written);
    /// of two refusals, the first argument in written order prints (#255 item 20; twins
    /// stating the second argument good).
    #[test]
    fn m4_fixes_spec_p12() {
        group_holds(SPEC, "spec-p12");
    }

    /// G2's fix review, the spec's answers (#255): a known `never` day refuses `accrue`,
    /// `dcf` and `add_business` beside a hole, `RUN-NONE never in …` (P16 F1, L §3.1);
    /// `add_business(d, 0, cal)` with d a hole refuses `RUN-ZERO`, the hole printed (P14);
    /// `with mk = 2026-08` on a `by 3` key is refused `LOAD-KEY` as its row is (P16 F2);
    /// `pos(yk)` and the key 2024 on a year index (a twin pinning keys through inputs). The
    /// written ones were checked by hand.
    #[test]
    fn m4_fixes_spec_g2fix() {
        group_holds(SPEC, "spec-g2fix");
    }

    /// G3's review, the spec's answers (#255, P18): B1, `explain` of a decision's `flows` or
    /// `count` lists L §8.2's one read set, the days that decided a movement doesn't count but
    /// no run outside the cell's key or span and no other move's runs (`f4_min`, `f3_span`,
    /// `f6_holerun`, `f11_window`); with B2, the hole running read's question. Written by
    /// hand from refcore's and G3's build's lines.
    #[test]
    fn m4_fixes_spec_g3() {
        group_holds(SPEC, "spec-g3");
    }

    /// P20's answers (#255): `explain` and `inputs-of` of a decision's `flows` or `count` list
    /// one set, each due instance at the cell's key and in its span with every `when` it
    /// tested and amount it read, a refused order's tested instances, nothing at another key
    /// or of another move (`c1_false_when`, `c5_dec_false`, `c6_count_false_when`,
    /// `c7_count_plan_false`, `o1_order_inputs`, `t1_tie`, `t2_tie_inputs`). Written by hand
    /// from refcore's and G3's fix's lines; `f2_keyed`'s and `f7_axpin`'s are in `spec-g3`.
    #[test]
    fn m4_fixes_spec_g3fix() {
        group_holds(SPEC, "spec-g3fix");
    }

    /// P21's answer (#255): M1's `fixes/g12/r_p_mr3_z2`, held, lists the false-`when` run's
    /// balance line `unfulfilled: rent[2026-01]` beside refcore's `rent[2026-02]` (P20; L §8.2,
    /// E §10), written by hand.
    #[test]
    fn m4_fixes_spec_p21() {
        group_holds(SPEC, "spec-p21");
    }

    /// P22's answers (#255): a link reads only its instance's existence (L §5.19), so a plan
    /// reading `o.fulfils` of rows naming its own instances reads none of their amounts
    /// (`n4_own` `k`, `f`, `l`, from refcore's run of a twin reading the rows by their place);
    /// a plan's `flows` read set is P20's (`n2_flows` `e_jan`, `i_may`, written from build/m4's
    /// lines at 00143f5a and checked by hand).
    #[test]
    fn m4_fixes_spec_p22() {
        group_holds(SPEC, "spec-p22");
    }

    /// P31's answers (#255; P20, P22, P30): `explain` lists one read set (L §8.2), a refused
    /// projection a balance node for its refusal with the main walk's runs that name its place
    /// through the refused one (`fixes/g3/f5_cross` `e_pr`), a binding the `when` it reads
    /// judging a link and an existence read its day's rows, no other instance's
    /// (`fixes/g6c/p06_holebook_io` `e1`, `fixes/narrow/n1_fulfils` `e_feb`). Written from
    /// build/m4's run at 15d512ec (G3's P31 turn), checked by hand.
    #[test]
    fn m4_fixes_spec_p31() {
        group_holds(SPEC, "spec-p31");
    }

    /// The gate's answers (#255, #250), written from build/m4's run at 4b450ec8: `p_g5x`'s
    /// three `explain` stops in P31's read set (their answer lines refcore's); P36, a bare 0
    /// beside money is money (`p36_t1` `a7`, 0.00 PLN); P37, `explain` of a span lists the
    /// movement that settles its adjustment (`x3_settled` `z5`, `e5`); L §4.2, `age_months` in
    /// the calendar's last month is 0 (`items/age` `a_last`, held for #250 since C3).
    #[test]
    fn m4_fixes_spec_gate() {
        group_holds(SPEC, "spec-gate");
    }

    /// A pin that gives an `int` 3.5 is `RUN-NOT-INT` (L §3.2, §5.11; M6's pick P42): five asks
    /// of `fixes-t231g3fix` where refcore prints 3.5 or 7, held for #268 item 40. Written from
    /// the text.
    #[test]
    fn m4_fixes_spec_t231g3fix() {
        group_holds(SPEC, "spec-t231g3fix");
    }

    /// tally 2.3.2's group 1, R7 (#287, #279; L §8 What a result reads, E §4.2 step 5; `m4/fixes/t232g1/walk/`): one
    /// finished walk answers every read, so a leg refused in it is refused for every reader but a
    /// movement booked before it. The plan's probes (`w1`, `c3` to `c5`, `f1`, `f2`, `f4`, `h1`,
    /// `h3`, `early2`), the writer's (`attr` by an attribute, `dayex` by a key bind's `where`) and
    /// T's: `readers` (by field, `sum`, `flows` and `count`, from a movement booked before, in the
    /// batch and after), `stated` (a statement after the refusal), `worlds` (`with`, `as if`, a
    /// scenario, `diff`) and `clauses` (`partial`, `as known`, beside a hole). Each ask alone, the
    /// asks in reverse order (`rev`), and each line's parts the other way round (`…_back`).
    #[test]
    fn m4_fixes_t232walk() {
        group_holds(VECTORS, "fixes-t232walk");
    }

    /// R7's circles (#287, #276; L §8.4 `RUN-CYCLE`, "Nesting is finite" in E §4.2;
    /// `m4/fixes/t232g1/circle/`): projections that come back to one another are refused, `from`
    /// and `partial` included, and a finite nest answers (`n3s`). A group of its own: before the
    /// fix the engine walked these until its stack ended, which ends the test's process.
    #[test]
    fn m4_fixes_t232circle() {
        group_holds(VECTORS, "fixes-t232circle");
    }

    /// N280, N273.7 and N273.10 (#287, #273; L §2.5 Keys; `m4/fixes/t232g1/keys/`): a key at a
    /// stepped range or a list of figures names the member it equals, a money and its `num CUR`
    /// alike, in a read, a row, a pin, a movement's key and `fulfils:`; the cell and the pin print
    /// as the member's.
    #[test]
    fn m4_fixes_t232keys() {
        group_holds(VECTORS, "fixes-t232keys");
    }

    /// T1 (#287; L §7.1; `m4/fixes/t232g1/one/`): beside a `num %` a bare 1 is `100 %`; as a whole
    /// value, a row, a pin or a `solve`'s bracket it is in the declared unit, 1 %. `ask-1` (whether
    /// a whole value 1 is refused) waits for the user: a yes turns `whole` and `k7` `q4` alone.
    #[test]
    fn m4_fixes_t232one() {
        group_holds(VECTORS, "fixes-t232one");
    }

    /// `check rise == 1` prints the difference e - f, -95.9 % (L §5.18, §7.1), where refcore
    /// prints -0.959 (#287). Written from the text.
    #[test]
    fn m4_fixes_spec_t232one() {
        group_holds(SPEC, "spec-t232one");
    }

    /// G1's review (#287; L §7.1, §8 What a result reads, E §4.3): its B1 to B4 forwards,
    /// reversed (`rev`, `turned`, `…_back`) and each ask alone (`projected`, `gap`, `worlds`,
    /// `worlds_def`, `attr`); a leg read through another world's `as if` in a movement is as
    /// planned (`as_if`, ruling 26); an attribute of a movement that isn't there (`absent`); a
    /// range from a `num PLN` prints its keys so (`start`, N1); an argument passed as a bare 1 is
    /// 1 % (`argument`, N2), and so is a bare 1 through an `if` or a pin (`whole`).
    /// `m4/fixes/t232g1/review/`.
    #[test]
    fn m4_fixes_t232review() {
        group_holds(VECTORS, "fixes-t232review");
    }

    /// R2 and R3 (#268; L §7.3, §5.12, §5.15, §5.16): every operation passes its operands'
    /// interval on, so the printed bound holds the real value. `families`, `form` and `dist`
    /// agree with a second method (`writer/t2/truth2.py`); an `if` a hole leaves open holds both
    /// branches' intervals (`open_if`, `open_more`, ruling 19). Queries over random facts are
    /// held for M7. `m4/fixes/t232g2/bound/`.
    #[test]
    fn m4_fixes_t232bound() {
        group_holds(VECTORS, "fixes-t232bound");
    }

    /// R4 (#268; L §5.11, §3.2, §4.4, §2.5): what gives an item its value gives one of its type
    /// (`pins`, `value_type`, `scenario`, `keys`, `index`), a value nothing reads refuses
    /// nothing, `x in [a, b]` is `==` for every type (`in_list`, `in_types`, `in_more`, ruling
    /// 18), a key past its end beside `none` is `RUN-KEY` (`past_end`, `kpast`).
    /// `m4/fixes/t232g2/types/`.
    #[test]
    fn m4_fixes_t232types() {
        group_holds(VECTORS, "fixes-t232types");
    }

    /// What is checked first (#268; L §8, §5.12): a bad weight before a hole beside it,
    /// `RUN-WEIGHTS` for `crps` as for `prorata` (`weights`), a level outside 0 to 1 (`level`),
    /// an interval's end past the cap. `m4/fixes/t232g2/order/`.
    #[test]
    fn m4_fixes_t232order() {
        group_holds(VECTORS, "fixes-t232order");
    }

    /// Per cents (#268 items 31 and 19; L §5.18, §7.1): a `solve`'s bare bracket and step over a
    /// `num %` are per cents, so 19 % is found by 1 % (`percent`, ruling 22), and a `check`
    /// against a bare 1 prints its difference in per cent (`check`). `m4/fixes/t232g2/solve/`.
    #[test]
    fn m4_fixes_t232solve() {
        group_holds(VECTORS, "fixes-t232solve");
    }

    /// R5 (#273, #268 items 11 and 32; E §3.2, §5; L §5.14.3): a rule is a read, by its id and
    /// its version, as a row is: `before from:` under a scenario's `replace rule` (`before`), an
    /// adjustment named by every version of its step (`version`, `both`), a cited rule (`cited`),
    /// a key like a thing (`thing`, N273.14). `m4/fixes/t232g3/rules/`.
    #[test]
    fn m4_fixes_t232rules() {
        group_holds(VECTORS, "fixes-t232rules");
    }

    /// R6 (#273; L §5.18 The world of an ask): `in`, then `as known` read at `on`, `law` at that
    /// cut, then the pins (ruling 28); a clause that names a key of the line is set per tuple,
    /// which `where` reads (`tuple`, `law_key`, `crew`, `projection`, `span`); nested `wording`
    /// pins are tests of their own (`nested`, `wording`, N273.1); a clause on every form, by each
    /// axis option (`axes`). `m4/fixes/t232g3/clauses/`.
    #[test]
    fn m4_fixes_t232clauses() {
        group_holds(VECTORS, "fixes-t232clauses");
    }

    /// T2 (#287; L §5.18 `diff`): a line with a hole or a refusal on a side is unchanged only
    /// where every row, rule and pin it read says the same in both worlds.
    /// `m4/fixes/t232g3/diff/`.
    #[test]
    fn m4_fixes_t232diff() {
        group_holds(VECTORS, "fixes-t232diff");
    }

    /// The adjustment of a movement that reads a refused leg (#273 item 19, ruling 17; L §5.14.3,
    /// §8): refused where the movement's own booking had refused the leg, else as planned;
    /// settled, projected, listed and explained. `m4/fixes/t232g3/adjust/`.
    #[test]
    fn m4_fixes_t232adjust() {
        group_holds(VECTORS, "fixes-t232adjust");
    }

    /// Neither a movement's name nor its place in the text decides what reaches it (#287; L §8, E
    /// §4.3; rulings 40 to 42): the review's texts for F1 and F2, a chain of 40 links, decisions,
    /// legs and attributes. `m4/fixes/t232g1/names/`.
    #[test]
    fn m4_fixes_t232names() {
        group_holds(VECTORS, "fixes-t232names");
    }

    /// A lone figure is in its declared unit wherever it gives a value to something declared, and
    /// a figure an operation gives is a plain number (#287; L §7.1; rulings 34 to 39 and 45):
    /// each place of the writer's table (`places`, `record`, `args`, `giv`), a bare 1 in every
    /// form of a `num %` rule (`below`, `branch`, `deep`, `mixed`) beside the forms that stay 1
    /// %, the review's and its fix's findings (`ag`, `asif`, `operation`, `year_if`, `unlike`),
    /// and what prints in the declared type (`printed`, `messages`). `m4/fixes/t232g2/figure/`.
    #[test]
    fn m4_fixes_t232figure() {
        group_holds(VECTORS, "fixes-t232figure");
    }

    /// What gives an item its value gives one of its type (#287; L §5.11, §2.5, §3.2, §8; rulings
    /// 29, 30): G2's review (B1, B2, A1, N1; `dates_hole`, `mode`, `percent`), a term over an
    /// unknown member (`term`, `member`), the bounds of `sum` and `fill` (each true value inside,
    /// by a second method), a range's or a list's key in another unit (`range_years`,
    /// `list_units`), a `given` worked out (`worked_out`). `m4/fixes/t232g2/given/`.
    #[test]
    fn m4_fixes_t232given() {
        group_holds(VECTORS, "fixes-t232given");
    }

    /// A pin of a record's field pins that field alone, and the register lists the pins a result
    /// took (#287; L §5.11, §8.2; rulings 31, 44, 46): forwards (`fwd`), reversed (`rev`) and
    /// each ask alone. `m4/fixes/t232g2/fields/`.
    #[test]
    fn m4_fixes_t232fields() {
        group_holds(VECTORS, "fixes-t232fields");
    }

    /// What a listing prints (#287; L §8.2, E §8.2, §3.2; ruling 43): the `unfulfilled:`
    /// movements a refusal rests on, `explain`'s steps with their `to u`, `check`'s sides,
    /// `orient` on every form. `m4/fixes/t232g5/lists/`.
    #[test]
    fn m4_fixes_t232lists() {
        group_holds(VECTORS, "fixes-t232lists");
    }

    /// Chance without paths (#287; L §5.16): the courses of a query and their count, closed
    /// forms, a query inside a query, sample pins, what is refused (`RUN-COURSES`, `RUN-EMPTY`),
    /// an estimate that names itself, a `dist %`, and the six stories of the blind reading with
    /// their questions. M7's, held for #267 but for the ask that reads nothing random; the runs
    /// past 10 s are `m4/load/chance.tsv`'s. `m4/fixes/t232g4/chance/`.
    #[test]
    fn m4_fixes_t232chance() {
        group_holds(VECTORS, "fixes-t232chance");
    }

    /// A forecast reads the days before its start from the walk it continues, a day's start before
    /// that day's movements, and counts what its first day hasn't run (#287, #292; L §5.14.1;
    /// rulings 60, 64, 75, 83): `past2`, `day_start`, `leak2`, `two`, `tax_on_refused`; a circle
    /// that isn't one (`cyc1`, `minv`, `cycle…`); what may move a place with a sign rule (`max0`,
    /// `min0_plan`, `holeday`); a past day and a day's start in one text (`past_day`,
    /// `day_where`). `m4/fixes/t232c/forecast/`.
    #[test]
    fn m4_fixes_t232ahead() {
        group_holds(VECTORS, "fixes-t232ahead");
    }

    /// A `where` is asked at its own bind, in its tuple's world, before the next domain, and a
    /// tuple it leaves out takes its later domains along (#287; L §5.10, §5.16, §5.18; rulings
    /// 70, 73, 79, 81): `dom1` to `dom6`, `one`, `later`, `wh2`, `wherehole`, `dompin`; `diff`
    /// says `unchanged` only of what is the same (71: `part1`, `e3`, `bandr`, `diff_where`); a
    /// number compared with a list's key is one of its keys (58: `key_rule`, `keys_whr`,
    /// `key_ask4`). `m4/fixes/t232c/where/`.
    #[test]
    fn m4_fixes_t232left() {
        group_holds(VECTORS, "fixes-t232left");
    }

    /// An adjustment is read at the ask's own cut, and a key in a clause makes the clause per
    /// tuple (#287; L §5.12, §5.18; rulings 72, 73, 80): `adjk`, `b1`, `b2`, `b3settle`, `s1` to
    /// `s4`, `k1`, `adjust_tuple`; one ask's parts in both orders (`keyed`, `keyed_late`: `pair`,
    /// `riap`); `as if` round a bound movement's field (`asif`), a `known` pin per tuple
    /// (`per_tuple`, `perl`). `m4/fixes/t232c/adjust/`.
    #[test]
    fn m4_fixes_t232cut() {
        group_holds(VECTORS, "fixes-t232cut");
    }

    /// Rules due on one day that read each other (#287; L §5.14.1; ruling 83): five households
    /// whose amounts turned with their rules' names in 2.3.1, `twice`, `component`, `deep`,
    /// `fee_small_after`, `load_order`. A name still decides there (ruling 86), so a row whose
    /// answer turns is held for #296 and the text's answer is in `spec-t232c`; the runner's
    /// `names` reports them. An account that ends (#295, ruling 78: `m1`, `latef`, `nest_end`),
    /// what 2.3.1 prints. `m4/fixes/t232c/names/`.
    #[test]
    fn m4_fixes_t232turned() {
        group_holds(VECTORS, "fixes-t232turned");
    }

    /// What the gate's review found on the mend of ruling 83 (#287, #296; L §5.14.1, E §4.3): four
    /// texts, F1 to F3, whose figures are the text's today and stay (`gate/`; of `z1` the ask of
    /// February alone: a name decides the rest), and three false `RUN-CYCLE`s since ruling 60,
    /// held for #296 with their right figures (`lost/`). Every figure is worked by
    /// `names/ring.py`. `m4/fixes/t232c/{gate,lost}/`.
    #[test]
    fn m4_fixes_t232gate() {
        group_holds(VECTORS, "fixes-t232gate");
    }

    /// F1 of the gate's review: a def that holds a forecast has one figure (L §5.14.1: "an ask that
    /// reads the def sees what the decision saw"). In each text the def asked alone, the def asked
    /// in the whole run, and `explain`'s figure at the point of the rule that read it are one; in
    /// `n1_used` so is the figure that rule's amount was worked from. An answer's first line is
    /// read, so no listing decides here. `z1`'s isn't one: its row `a4` is held for #296.
    #[test]
    fn m4_fixes_t232_gate_find_is_one_figure() {
        let all = vectors(VECTORS).expect("m4/vectors.refcore reads");
        for (text, asks, explained, at, figure) in [
            (
                "n1",
                ["a1"].as_slice(),
                "a4",
                "left at (2026-04-24, stratum 1, alfa)",
                "120.00 PLN",
            ),
            (
                "n1_used",
                ["u1", "u2"].as_slice(),
                "u3",
                "left at (2026-04-24, stratum 1, alfa)",
                "120.00 PLN",
            ),
            (
                "n2",
                ["a1"].as_slice(),
                "a4",
                "left at (2026-04-24, stratum 1, alfa)",
                "120.00 PLN",
            ),
            (
                "p1",
                ["a3"].as_slice(),
                "a4",
                "left[1] at (2026-04-01, stratum 1, early)",
                "120.00 PLN",
            ),
        ] {
            let of = |ask: &str| {
                let id = format!("fixes/t232c/gate/{text}/{ask}");
                let v = all.iter().find(|v| v.id == id).expect("a row of the text");
                run_args(&v.args, &v.files).out
            };
            let first = asks.first().expect("the def's own ask");
            let v = all
                .iter()
                .find(|v| v.id == format!("fixes/t232c/gate/{text}/{first}"))
                .expect("the def's own row");
            let whole = run_args(v.args.get(..2).expect("run and the file"), &v.files).out;
            for ask in asks {
                // `p1` asks the def at both keys: its first part is the one the rule read
                let line = [format!("{ask}: {figure}\n"), format!("{ask}: ({figure}, ")];
                assert!(
                    line.iter().any(|l| of(ask).starts_with(l)),
                    "{text} {ask} alone is {figure}: {}",
                    of(ask)
                );
                assert!(
                    line.iter()
                        .any(|l| whole.starts_with(l) || whole.contains(&format!("\n{l}"))),
                    "{text} {ask} in the whole run is {figure}: {whole}"
                );
            }
            let said = format!("\n  {at}: {figure}\n");
            assert!(
                of(explained).contains(&said) && whole.contains(&said),
                "{text}: explain says {figure} at that point: {}",
                of(explained)
            );
        }
    }

    /// The round's planted faults that a text can kill (#287; R-87, the mutation run on 0b2c6664):
    /// each ask is one that a surviving mutant answered otherwise, its figure worked from the
    /// spec by hand. `m4/fixes/t232c/mutants/`.
    #[test]
    fn m4_fixes_t232mutants() {
        group_holds(VECTORS, "fixes-t232mutants");
    }

    /// What sorting those faults found (#287, rulings 88 and 89): an attribute read through a
    /// binding that keeps a refused leg's planned amount (#302), held; a day's batch checked without
    /// the amounts a lifespan refused (#303, mended), with its other ways in: out of an account
    /// that ended, into one not open yet, an observed payment; and beside them the texts a mend
    /// may not change (L §8, E §4.2 step 5). `m4/fixes/t232c/known/`.
    #[test]
    fn m4_fixes_t232known() {
        group_holds(VECTORS, "fixes-t232known");
    }

    /// Chance as the paper check of M7 left it (#287, #290 items 1 to 4 and 6 to 10; L §5.16;
    /// rulings 54 to 56, 62, 68, 69, 77, 82): each figure and its count of courses worked again
    /// by plain enumeration (`m4/odds.py`). M7's, every row held for #267.
    /// `m4/fixes/t232c/chance/`.
    #[test]
    fn m4_fixes_t232odds() {
        group_holds(VECTORS, "fixes-t232odds");
    }

    /// The text's answers where refcore's closing pin prints another (#287; its rows in
    /// `fixes-t232ahead`, `fixes-t232left` and `m0_codes` are held): a leg's place on the day its
    /// law names (`holeday`), a `where` over a hole beside other asks (`wherehole`), a per cent
    /// range and a rate in a message (`limits/range_pct`, `n1_p17`; ruling 85). And the answers
    /// neither interpreter gives while a rule's name decides (ruling 86), each held for #296.
    #[test]
    fn m4_fixes_spec_t232c() {
        group_holds(SPEC, "spec-t232c");
    }

    /// The text's answers where tally 2.3.2's third pin printed another (#287; its rows in
    /// `fixes-t232names` hold the same bytes since the closing pin): `t10`: a movement whose `when` is a hole and that reads a
    /// refused leg is refused, and so is what reads it (ruling 42).
    #[test]
    fn m4_fixes_spec_t232names() {
        group_holds(SPEC, "spec-t232names");
    }

    /// The text's answers where tally 2.3.2's third pin printed another (#287; its rows in
    /// `fixes-t232figure` hold the same bytes since the closing pin): A year in a record's pin (`yk`, `year_if`, `year_key_if`),
    /// an `if` of records with money beside a `num PLN` (`unlike_money`), a pin no read takes
    /// (`giv`).
    #[test]
    fn m4_fixes_spec_t232figure() {
        group_holds(SPEC, "spec-t232figure");
    }

    /// The text's answers where tally 2.3.2's third pin printed another (#287; its rows in
    /// `fixes-t232given` hold the same bytes since the closing pin): `hand` r1: two records equal in number, each field with both
    /// intervals.
    #[test]
    fn m4_fixes_spec_t232given() {
        group_holds(SPEC, "spec-t232given");
    }

    /// The text's answers where tally 2.3.2's third pin printed another (#287; its rows in
    /// `fixes-t232fields` hold the same bytes since the closing pin): The pins a read took, and an open `if` of records (rulings
    /// 44 and 46).
    #[test]
    fn m4_fixes_spec_t232fields() {
        group_holds(SPEC, "spec-t232fields");
    }

    /// An output's asks: each first line with the lines under it, the warnings left out.
    fn asks_of(out: &str) -> Vec<Vec<String>> {
        let mut asks: Vec<Vec<String>> = Vec::new();
        for line in out.lines().filter(|l| !l.starts_with("warning")) {
            match asks.last_mut() {
                Some(ask) if line.starts_with(' ') => ask.push(line.to_owned()),
                _ => asks.push(vec![line.to_owned()]),
            }
        }
        asks
    }

    /// The text's answer to a vector: `m4/spec.vectors`' where refcore prints another, its stored
    /// run otherwise.
    fn answer<'a>(spec: &'a [Vector], v: &'a Vector) -> &'a str {
        spec.iter()
            .find(|s| s.id.strip_prefix("spec/") == Some(v.id.as_str()))
            .map_or(v.refcore.out.as_str(), |s| s.refcore.out.as_str())
    }

    /// A line `a: (x, y)` as `a: (y, x)`; any other line as it is.
    fn turned(line: &str) -> String {
        let Some((id, parts)) = line
            .split_once(": (")
            .and_then(|(id, rest)| Some((id, rest.strip_suffix(')')?)))
        else {
            return line.to_owned();
        };
        let mut back: Vec<&str> = parts.split(", ").collect();
        back.reverse();
        format!("{id}: ({})", back.join(", "))
    }

    /// The text whose asks this vector turns round: its `rev`, or `turned` where an ask of the
    /// text has that name.
    fn reversed(id: &str) -> Option<&str> {
        let asks = [
            "fixes/t232g1/names/C40/rev",
            "fixes/t232g1/review/projected/rev",
            "fixes/t232g1/review/worlds/rev",
        ];
        id.strip_suffix("/turned")
            .or_else(|| id.strip_suffix("/rev").filter(|_| !asks.contains(&id)))
    }

    /// The names of a reality's movements, in order (`over` is a word of the language too, so a
    /// twin keeps it).
    fn movements(files: &[u8]) -> Vec<String> {
        let table = String::from_utf8_lossy(files);
        let names: BTreeSet<String> = table
            .lines()
            .filter_map(|l| l.strip_prefix("move "))
            .map(|l| {
                l.split([':', '[', ' '])
                    .next()
                    .unwrap_or_default()
                    .to_owned()
            })
            .filter(|n| n != "over")
            .collect();
        names.into_iter().collect()
    }

    /// The law of names on the text's answers (ruling 40; L §8 What a result reads, E §4.3): a
    /// text whose movements are renamed so that their order turns, its sections the other way
    /// round (`<text>_named`), answers each ask as the text does, the names put back: the same
    /// first line, and the same lines under it, whose order may follow the names.
    #[test]
    fn m4_fixes_t232_names_change_no_answer() {
        let all = vectors(VECTORS).expect("m4/vectors.refcore reads");
        let spec = vectors(SPEC).expect("m4/spec.vectors reads");
        let mut looked = 0_usize;
        let mut broken: Vec<String> = Vec::new();
        for v in all.iter().filter(|v| v.id.starts_with("fixes/t232")) {
            let Some(text) = v.id.strip_suffix("_named/all") else {
                continue;
            };
            let own = format!("{text}/");
            let alone: Vec<_> = all.iter().filter(|o| o.id.starts_with(&own)).collect();
            let names = alone
                .first()
                .map(|o| movements(&o.files))
                .unwrap_or_default();
            let back = |line: &str| {
                names.iter().enumerate().fold(line.to_owned(), |l, (i, n)| {
                    l.replace(&format!("zq{:02}mv", names.len() - i), n)
                })
            };
            let sorted = |ask: &[String]| -> (Option<String>, Vec<String>) {
                let mut under: Vec<String> = ask.iter().skip(1).map(|l| back(l)).collect();
                under.sort();
                (ask.first().map(|l| back(l)), under)
            };
            for ask in asks_of(answer(&spec, v)) {
                let ask = sorted(&ask);
                let first = ask.0.clone().unwrap_or_default();
                let id = first.split([':', ' ']).next().unwrap_or_default();
                let holds = alone
                    .iter()
                    .filter(|o| o.id.strip_prefix(&own) == Some(id))
                    .any(|o| asks_of(answer(&spec, o)).iter().any(|a| sorted(a) == ask));
                if !holds {
                    broken.push(format!("{}: {first}", v.id));
                }
                looked += 1;
            }
        }
        assert!(looked > 56, "{looked} answers looked at");
        assert!(
            broken.is_empty(),
            "{} answers depend on the names:\n{}",
            broken.len(),
            broken.join("\n")
        );
    }

    /// R7's own law on the text's answers (#279: an answer depended on what was read before it):
    /// a text's asks in reverse order, and each line's parts the other way round, change no byte
    /// of an answer. The two groups above hold the engine to the same bytes.
    #[test]
    fn m4_fixes_t232_order_changes_no_answer() {
        let all = vectors(VECTORS).expect("m4/vectors.refcore reads");
        let spec = vectors(SPEC).expect("m4/spec.vectors reads");
        let mine: Vec<_> = all
            .iter()
            .filter(|v| v.id.starts_with("fixes/t232"))
            .collect();
        let alone = |text: &str, line: &str| -> Vec<Vec<String>> {
            let id = line.split([':', ' ']).next().unwrap_or_default();
            mine.iter()
                // a whole text load refuses prints one line, the same for each ask alone
                .find(|v| {
                    v.id == format!("{text}/{id}")
                        || (id == "refused"
                            && reversed(&v.id).is_none()
                            && v.id.rsplit_once('/').is_some_and(|(t, _)| t == text))
                })
                .map(|v| asks_of(answer(&spec, v)))
                .unwrap_or_default()
        };
        let mut looked: Vec<String> = Vec::new();
        let mut broken: Vec<String> = Vec::new();
        for v in &mine {
            let (text, back) = if let Some(text) = reversed(&v.id) {
                (text, false)
            } else if let Some(text) = v.id.strip_suffix("_back/all") {
                (text, true)
            } else {
                continue;
            };
            for ask in asks_of(answer(&spec, v)) {
                let (Some(first), under) = (ask.first(), ask.get(1..).unwrap_or_default()) else {
                    continue;
                };
                let holds = alone(text, first).iter().any(|one| {
                    one.get(1..).unwrap_or_default() == under
                        && one
                            .first()
                            .is_some_and(|f| f == first || (back && turned(f) == *first))
                });
                let name = format!("{}: {first}", v.id);
                if !holds {
                    broken.push(name.clone());
                }
                looked.push(name);
            }
        }
        assert!(looked.len() > 100, "{} answers looked at", looked.len());
        assert!(
            broken.is_empty(),
            "{} answers depend on the order:\n{}",
            broken.len(),
            broken.join("\n")
        );
    }

    /// #279's household (`integration/amendments/real11/c2`, its days cut to 2028 and its end to
    /// 2027, the smallest form that keeps the fault).
    const HOUSEHOLD: [(&str, &str); 13] = [
        (
            "asks.tally",
            include_str!("../../m4/fixes/t232g1/household/asks.tally"),
        ),
        (
            "c2/facts/2026.tally",
            include_str!("../../integration/amendments/real11/c2/facts/2026.tally"),
        ),
        (
            "c2/law/pl/benefits.tally",
            include_str!("../../integration/amendments/real11/c2/law/pl/benefits.tally"),
        ),
        (
            "c2/law/pl/business.tally",
            include_str!("../../integration/amendments/real11/c2/law/pl/business.tally"),
        ),
        (
            "c2/law/pl/common.tally",
            include_str!("../../integration/amendments/real11/c2/law/pl/common.tally"),
        ),
        (
            "c2/law/pl/employment.tally",
            include_str!("../../integration/amendments/real11/c2/law/pl/employment.tally"),
        ),
        (
            "c2/law/pl/wrappers.tally",
            include_str!("../../integration/amendments/real11/c2/law/pl/wrappers.tally"),
        ),
        (
            "c2/loans.tally",
            include_str!("../../integration/amendments/real11/c2/loans.tally"),
        ),
        (
            "c2/pays.tally",
            include_str!("../../integration/amendments/real11/c2/pays.tally"),
        ),
        (
            "c2/people.tally",
            include_str!("../../integration/amendments/real11/c2/people.tally"),
        ),
        (
            "c2/places.tally",
            include_str!("../../integration/amendments/real11/c2/places.tally"),
        ),
        (
            "c2/records/mbank/2026-09.tally",
            include_str!("../../integration/amendments/real11/c2/records/mbank/2026-09.tally"),
        ),
        (
            "reality.tally",
            include_str!("../../m4/fixes/t232g1/household/reality.tally"),
        ),
    ];

    /// The household's balance is 6 760.19 PLN whatever is read before it (#279; L §8 What a
    /// result reads): after `health_settle`, a def over the walk's own legs, whose reading first
    /// made the settlement a circle; before it; and alone. The engine alone: refcore needs more
    /// than 8 GB for it. The value is the plan's (`tmp/spec-2.3.2/inputs/plan.md` §3, §13), where
    /// the balance alone gave it before the round too; `health_settle`'s sum over three years is
    /// the engine's own, the same in both orders. The lines under the answer are the same too.
    #[test]
    fn m4_fixes_t232_household_in_any_order() {
        let files = pack(&HOUSEHOLD);
        let run = |ask: &str| -> Vec<String> {
            let mut args = vec!["run".to_owned()];
            args.extend(HOUSEHOLD.iter().map(|(path, _)| (*path).to_owned()));
            args.extend(["--ask".to_owned(), ask.to_owned()]);
            let got = run_args(&args, &files);
            assert_eq!(got.code, 0, "{ask}: {}", got.out);
            got.out.lines().map(str::to_owned).collect()
        };
        let (settled, balance, alone) = (run("settled_first"), run("balance_first"), run("alone"));
        assert_eq!(
            settled.first().map(String::as_str),
            Some("settled_first: (3 111.27 PLN, 6 760.19 PLN)"),
            "the balance after the settlement"
        );
        assert_eq!(
            balance.first().map(String::as_str),
            Some("balance_first: (6 760.19 PLN, 3 111.27 PLN)"),
            "the balance before the settlement"
        );
        assert_eq!(
            alone.first().map(String::as_str),
            Some("alone: 6 760.19 PLN"),
            "the balance alone"
        );
        assert_eq!(
            settled.get(1..),
            balance.get(1..),
            "the lines under the answer, in both orders"
        );
    }
}
