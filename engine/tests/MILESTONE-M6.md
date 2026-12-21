# Milestone M6: what must turn green

The checks M6 (exact functions and iteration) must turn green, from BUILD-ORDER § M6 ("Builds", "Green (36)", "Properties") and DONE gates 1, 3, 5, 8, with the paper check's cells (issue #267). Written by T for issue #267 (2026-12-21) on refcore **tally 2.3.1**, from T's plan approved by the coordinator (picks P1 to P10, `tmp/m6/auto-picks.md`). The builder reads this page; T changes it.

M6 is built before M5a. A later rules step moves it in `engine/tools/milestones.toml`; until then `check`'s report line names M5a, and `python3 -I -B engine/tests/m6/vectors.py --engine` says where M6 stands.

## The list

"Today" is the engine at master 09d57418 (tally 2.3.1), 2026-12-21. Every `m6_…` target has `test = false` until M6's marker commit (as at M1 to M4), so T's commits stay green with no `Logged-Red:` line.

| # | What | Ids, vectors | Run by | Gate | Today |
|---|---|---|---|---|---|
| 1 | BUILD-ORDER § M6's 36 checks | 34 in `m6/vectors.tsv`, groups `checks-…` and `light-…` (§ Row 1); `U:rand/RAND-02` gates in `s_kernel` since S; `I:M:LH-11~key` is a key script that runs no engine and stays run.py's | `m6_checks` (4 tests), `m6_light` (3 tests) | 1, 3 | 25 green; 8 red (`checks-to` 4, `checks-dists` 2, `light-to` 2); `I:M:LH-17` held for #268 |
| 2 | the corners of M6's constructs, and the paper check | in `m6/vectors.tsv`, groups `constructs-…`: T's own texts in `m6/constructs/`, the paper check's probes in `m6/paper/` (§ Row 2). Chunk C1: `to u` for `exp`, `ln`, `sqrt`, `pow`, 132. To come: the bound and the rates (C2), distributions and quantiles (C3), scores, iteration and `solve` (C4) | `m6_constructs` | 1, 5 | 17 green; 105 red; 10 held for #268 |
| 3 | § M6's property: every transcendental's printed digits are correct, against a second method | `m6/digits/`, `m6/second.py`, `m6/digits.py` (chunk C5) | `m6_digits` | 1 | to come |
| 4 | where the text is clear and refcore differs: the text's answers | `m6/spec.tsv`, group `spec-…` (§ Row 4) | `m6_fixes` | 1 | 10 red |
| 5 | LH-17's whole output with the text's bounds (Q1, pick P6) | `m6/lh17.py` (chunk C6) | `m6_checks` | 1, 3 | to come |
| 6 | the group reviews' findings; gate 8 | `m6/fixes/<group>/` | `m6_fixes` | 1, 8 | to come |

## Row 1: the 36 checks (chunk C1)

**The bytes.** `m6/vectors.py` runs each check's command line on plain refcore (run.py's `run_one`, PyPy, 90 s, the watchdog) and stores the whole output in `m6/vectors.refcore`. Before it writes, each output is tied to the check's stored baseline by run.py's own compare, so no expected byte is new. All 34 tie.

| Group (`for`) | Checks | Today | What turns it green |
|---|---|---|---|
| `checks-green` (`-`) | `U:law/LAW-20~L1`, `I:M:CH-02`, `I:M:UL-07`, `I:M:UL-08` | green, whole output byte for byte | kept green |
| `checks-to` (`to`) | `I:M:CH-06`, `I:M:LH-10`, `I:M:LH-11`, `I:M:LH-18` | stopped "not implemented" | `exp`, `ln`, `pow` `to u` (L §7.3): CH-06's `exp(-lam) to 1e-15`; LH-10's `pow(1 + rrso_x, -rrso_t) to 1e-12` in a sum under an ask's `solve` (2 of its 38 asks); LH-11's `ln(…) to 1e-12` (15 of 40); LH-18's `ln(mk_c) to 1e-18` inside `exp(…) to 1e-15` |
| `checks-dists` (`dists`, `scores`, `quantile`) | `I:M:CH-01`, `I:M:CH-03`, `I:M:LH-17` | CH-01 and CH-03 stopped "not implemented"; LH-17 held for #268 | CH-01: exact `pmf` and `cdf` of a binomial, `quantile(normal(0, 1), …) to 1e-9` (L §5.16). CH-03: `crps` of a normal, a sample and a weighted sample, `orient` (L §5.15), `pdf(normal) to 1e-30`, `pmf` and `quantile` of `negbin`. LH-17: row 5 |
| `light-green` (`-`) | 21 of `I:light/LH-16-light`'s 22 asks | green | kept green |
| `light-to` (`to`) | `I:light/LH-15-light`, `I:light/LH-16-light~t6a_sd@k13` | stopped "not implemented" | `pow(1 + post_rate, 1/12) to 1e-15`; `sqrt(…) to 1e-12` |

- **`m6_light` is a target of its own because it is slow:** `m6_light_green` took 76 s on the quick binary with the Mac under heavy load (load average 40), and each of its asks is read whole.
- **`t6a_sd` against #268** (the paper check listed it as open): its 48 lines are eight holes with their questions and footers, with no `≈`, no `±` and no `%`. None of #268's items reaches it, so it is an ordinary vector.
- **`I:M:LH-17`** prints bounds #268 item 1 calls false: refcore drops the interval of `lam` through `cdf(gamma(…))` and `cdf(normal(…))`. Its bytes stay stored and held; row 5 gives it a test of its own.

## Row 2: the constructs' corners (chunks C1 to C4)

Every text is invented. One vector is one ask; a file refused whole is one vector. `m6/paper/` holds the paper check's probes unchanged, their ids `paper/<probe>/<ask>`.

| Group (`for`) | Vectors | Today | What turns it green |
|---|---|---|---|
| `constructs-to` (`to`) | 68: 65 wait for `to`, 3 (`-`) answered today | 62 red | `exp`, `ln`, `sqrt`, `pow` rounded once to the step (L §7.3), `≈ v ± b`, the domains (`RUN-DOMAIN`), the step's unit |
| `constructs-edges` (`to`) | 33: 32 and 1 | 28 red, 4 held | the roundings on and beside a cell's edge: exact ties half-even, a perfect power printed plain |
| `constructs-digits` (`to`) | 18 | 15 red, 3 held | the 4 096-digit cap (`RUN-DIGITS`, L §7.1), on the result alone |
| `constructs-loads` (`-`) | 13 | green | kept green: the loader's refusals |

**T's own texts** (`m6/constructs/to/`): `step` (steps of 1/3, larger than the value, 0 and negative through a row), `step_unit` (a step in the value's unit and in another currency), `domain`, `exact` (exact results and ties below 0), `bigroot` (perfect squares and cubes past 2^53), `digits` (the cap from both sides), `order` (one def asked in both orders: a coarser answer must not be kept for a finer one).

**A step's own digits.** `to 1e-4200` is `RUN-DIGITS` on that ask alone, an ordinary vector (Q4): today the engine refuses the whole file. `ln(2) to 1e-4096` answers on refcore, whose cap doesn't reach the step; T's vector uses 1e-4100, so nothing here pins that reading.

## Row 4: the text's answers (`m6/spec.tsv`)

Where the spec's text is clear and refcore differs, refcore's bytes stay in `m6/vectors.refcore`, held "#268" in `held.tsv`, and the text's answer is a vector here; `section` says which sentence gives it.

| #268 | Held | The text's answer |
|---|---|---|
| item 6, `RUN-UNDECIDED` where the text says `RUN-DIGITS` | `paper/to__digits2/qa`, `to__digits3/qb`, `/qc` | stored; also `to__digits5/qa`, on which refcore never ends |
| item 6, a perfect-root test that never ends | none: refcore never answers `to__root/qa` | stored |
| item 14, `explain` leaves out a `to u` step | `paper/to__explain/qa`, `/qb` | not stored: how the step's line prints isn't settled |
| item 19, `check` names a side "to" | `paper/to__check/qb` | stored |
| new (C1): a perfect root past 2^53 is missed | `constructs/to/bigroot/b_square`, `c_tie`, `d_tieodd`, `e_cube` | stored: a perfect power is detected exactly (L §7.3), so it prints plain, and its tie goes to the even multiple |
| item 1, `≈` lost through a distribution's arguments | `I:M:LH-17` | row 5 |

Item 21 (`cdf(normal(0, 1), 40) to 2` is `≈ 0 ± 1`, Q3) comes with the distributions (C3).
