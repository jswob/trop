# Milestone M6: what must turn green

The checks M6 (exact functions and iteration) must turn green, from BUILD-ORDER § M6 ("Builds", "Green (36)", "Properties") and DONE gates 1, 3, 5, 8, with the paper check's cells (issue #267). Written by T for issue #267 (2026-12-21) on refcore **tally 2.3.1**, from T's plan approved by the coordinator (picks P1 to P10, `tmp/m6/auto-picks.md`). The builder reads this page; T changes it.

M6 is built before M5a. A later rules step moves it in `engine/tools/milestones.toml`; until then `check`'s report line names M5a, and `python3 -I -B engine/tests/m6/vectors.py --engine` says where M6 stands.

## The list

"Today" is the engine at master 09d57418 (tally 2.3.1), 2026-12-21. Every `m6_…` target has `test = false` until M6's marker commit (as at M1 to M4), so T's commits stay green with no `Logged-Red:` line.

| # | What | Ids, vectors | Run by | Gate | Today |
|---|---|---|---|---|---|
| 1 | BUILD-ORDER § M6's 36 checks | 34 in `m6/vectors.tsv`, groups `checks-…` and `light-…` (§ Row 1); `U:rand/RAND-02` gates in `s_kernel` since S; `I:M:LH-11~key` is a key script that runs no engine and stays run.py's | `m6_checks` (4 tests), `m6_light` (4 tests) | 1, 3 | `m6_checks` green on build/m6 at 2d71c043, `I:M:LH-17` held for #268; `m6_light` runs in the release build alone |
| 2 | the corners of M6's constructs, and the paper check | in `m6/vectors.tsv`, groups `constructs-…`: T's own texts in `m6/constructs/`, the paper check's probes in `m6/paper/` (§ Row 2). Chunk C1: `to u` for `exp`, `ln`, `sqrt`, `pow`; C2: the bound and the rates; C3: distributions and quantiles; C4: scores, iteration, `solve` in a def; 807 in all | `m6_constructs` (12 tests) | 1, 5 | 739 green on build/m6 at 2d71c043; 68 held for #268 |
| 3 | § M6's property: every transcendental's printed digits are correct, against a second method | 72 in `m6/vectors.tsv`, groups `digits-…` (§ Row 3, chunk C5), 2 740 printed figures; `m6/real.tsv`, the same inputs for the kernel alone | `m6_digits` (8 tests), `m6_real` (8 tests) | 1 | `m6_digits`: 57 green on build/m6 at 2d71c043, 15 held for #268. `m6_real`: green since G1's fix (45a18187); on G1's kernel (47107566) the cap's test is red (row 6) |
| 4 | where the text is clear and refcore differs: the text's answers | 296 in `m6/spec.tsv`, groups `spec-checks` 1 (row 5), `spec-to` 15, `spec-digits` 15, `spec-bound` 51, `spec-rates` 5, `spec-dists` 56, `spec-quantiles` 13, `spec-scores` 14, `spec-solve` 23, `spec-listings` 9, `spec-gate` 19 (§ Row 4), and gate 8's 75 in eight groups `spec-kill-…` (§ Row 6) | `m6_fixes` (38 tests, row 6's 18 among them) | 1, 8 | 291 green on build/m6 at 2d71c043; 5 held to M7 |
| 5 | LH-17's whole output with the text's bounds (Q1, pick P6) | `spec/I:M:LH-17` in `m6/spec.tsv`, proved by `m6/lh17.py` (§ Row 5) | `m6_fixes_spec_checks` | 1, 3 | green on build/m6 at 2d71c043 |
| 6 | the group reviews' findings; gate 8 | `m6/fixes/<group>/`, groups `fixes-…`: G1's 9, G2's 111, its fix's 32 (`fixes-g2b`), G3's 82, G4's 16, G5's 28, its fix's 15 (`fixes-g5b`), #275's 32 (`fixes-i275`), the gate review's 74 (`fixes-gate`), gate 8's 104 in six groups `fixes-kill-…`; 503 in all, and three calls declined for their size (§ Row 6) | `m6_fixes`; `m6_real` for what no text reaches | 1, 8 | On build/m6 at 2d71c043: 307 green, 196 held (181 for #268, 13 to M7, 2 to M5c); the three declined calls green |

## Row 1: the 36 checks (chunk C1)

**The bytes.** `m6/vectors.py` runs each check's command line on plain refcore (run.py's `run_one`, PyPy, 90 s, the watchdog) and stores the whole output in `m6/vectors.refcore`. Before it writes, each output is tied to the check's stored baseline by run.py's own compare, so no expected byte is new. All 34 tie.

| Group (`for`) | Checks | Today | What turns it green |
|---|---|---|---|
| `checks-green` (`-`) | `U:law/LAW-20~L1`, `I:M:CH-02`, `I:M:UL-07`, `I:M:UL-08` | green, whole output byte for byte | kept green |
| `checks-to` (`to`) | `I:M:CH-06`, `I:M:LH-11`, `I:M:LH-18` | stopped "not implemented" | `exp`, `ln` `to u` (L §7.3): CH-06's `exp(-lam) to 1e-15`; LH-11's `ln(…) to 1e-12` (15 of 40); LH-18's `ln(mk_c) to 1e-18` inside `exp(…) to 1e-15` |
| `checks-dists` (`dists`, `scores`, `quantile`) | `I:M:CH-01`, `I:M:CH-03`, `I:M:LH-17` | CH-01 and CH-03 stopped "not implemented"; LH-17 held for #268 until tally 2.3.2 | CH-01: exact `pmf` and `cdf` of a binomial, `quantile(normal(0, 1), …) to 1e-9` (L §5.16). CH-03: `crps` of a normal, a sample and a weighted sample, `orient` (L §5.15), `pdf(normal) to 1e-30`, `pmf` and `quantile` of `negbin`. LH-17: row 5 |
| `light-green` (`-`) | 21 of `I:light/LH-16-light`'s 22 asks | green | kept green |
| `light-to` (`to`) | `I:light/LH-15-light`, `I:light/LH-16-light~t6a_sd@k13` | stopped "not implemented" | `pow(1 + post_rate, 1/12) to 1e-15`; `sqrt(…) to 1e-12` |
| `light-asks` (`to`) | `I:M:LH-10` | stopped "not implemented" | `pow(1 + rrso_x, -rrso_t) to 1e-12` in a sum under an ask's `solve` (2 of its 38 asks) |

- **`m6_light` is a target of its own because it is slow:** `m6_light_green` took 76 s on the quick binary with the Mac under heavy load (load average 40), and each of its asks is read whole.
- **LH-10 runs ask by ask** (pick P22): `m6_light_lh10_by_ask` runs its 38 asks each alone, four at a time, joins their outputs in the text's order and holds the whole to refcore's, byte for byte. That can be exact because LH-10 prints no warning, the one thing a run writes once for all its asks. On G2's build the whole takes 85 s of CPU and the slowest ask, `t8_ckk`, 17 s of it, nearly all in long exact fractions; memory stays under 100 MB an ask.
- **Nothing runs `m6_light` until M6 gates** (pick P24: `release_only` in `milestones.toml`). By hand: `cargo nextest run --release -p tally-runner --test m6_light`, from `engine/`.
- **`t6a_sd` against #268** (the paper check listed it as open): its 48 lines are eight holes with their questions and footers, with no `≈`, no `±` and no `%`. None of #268's items reaches it, so it is an ordinary vector.
- **`I:M:LH-17`** printed bounds #268 item 1 calls false: refcore dropped the interval of `lam` through `cdf(gamma(…))` and `cdf(normal(…))`. Mended at tally 2.3.2: its bytes are the text's and gate; row 5 proves them.

## Row 2: the constructs' corners (chunks C1 to C4)

Every text is invented. One vector is one ask; a file refused whole is one vector. `m6/paper/` holds the paper check's probes unchanged, their ids `paper/<probe>/<ask>`.

| Group (`for`) | Vectors | Today | What turns it green |
|---|---|---|---|
| `constructs-to` (`to`) | 68: 65 wait for `to`, 3 (`-`) answered today | 62 red | `exp`, `ln`, `sqrt`, `pow` rounded once to the step (L §7.3), `≈ v ± b`, the domains (`RUN-DOMAIN`), the step's unit |
| `constructs-edges` (`to`) | 33: 32 and 1 | 28 red, 4 held | the roundings on and beside a cell's edge: exact ties half-even, a perfect power printed plain |
| `constructs-digits` (`to`) | 21 | 17 red, 4 held | the 4 096-digit cap (`RUN-DIGITS`, L §7.1), on the result alone |
| `constructs-bound` (`bound`) | 127: 124 and 3 | 114 red, 10 held | the interval behind `≈` (L §7.3), through every operation in the order written, and its two digits |
| `constructs-rates` (`rates`) | 134: 99 and 35 | 35 green, 98 red, 1 held | `periodic`, `factor`, `accrue` `to u` where the power isn't whole (L §3.3); `<function> needs to u` without a step (#256). Every `dcf` vector is green today |
| `constructs-dists` (`dists`) | 85: 83 and 2 | 2 green, 64 red, 19 held | `cdf`, `pdf`, `pmf` of L §5.16's families, their parameters (`RUN-PARAM`) and supports |
| `constructs-quantiles` (`quantile`, `scores`) | 38: 37 and 1 | 33 red, 5 held | `quantile`; one `crps` of a normal with a rounded mean |
| `constructs-scores` (`scores`) | 85: 83 and 2 | 2 green, 68 red, 15 held | `crps` of a normal, a sample, a weighted sample (L §5.15); `orient` printed on every form |
| `constructs-iter` (`to`) | 53: 5 and 48 | 48 green, 5 red | `exp` and `ln` `to u` alone: the iteration itself (`first`, `last` over an index) is built |
| `constructs-solve` (`solve`) | 99: 88 and 11 | 11 green, 84 red, 4 held | `solve` as a rule's value (L §5.18), its pin of the variable while the rule is evaluated |
| `constructs-loads` (`-`) | 64 | 61 green, 3 held | kept green: the loader's refusals. The 3 held are texts the engine must learn to load (#268 item 11) |

**T's own texts** (`m6/constructs/to/`): `step` (steps of 1/3, larger than the value, 0 and negative through a row), `step_unit` (a step in the value's unit and in another currency), `domain`, `exact` (exact results and ties below 0), `bigroot` (perfect squares and cubes past 2^53), `digits` (the cap from both sides), `order` (one def asked in both orders: a coarser answer must not be kept for a finer one).

**A step's own digits** (Q4; pick P17, #268 item 25): the cap is on the result alone. `ln(2) to 1e-4096` answers, `exp(0) to 1e-4200` is a plain 1, `ln(2) to 1e-4100` and `to 1e-4200` are `RUN-DIGITS` on that ask alone. The engine before M6 refuses a file with such a step whole, so every ask of `digits.tally` waits for that too.

**T's texts for the bound** (`m6/constructs/bound/`): `digits` (two digits rounded up over a power of ten: 0.0995 is ± 0.1, 0.9905 is ± 1; bounds of 100, 130 and 10 000), `hull` (an interval that holds 0: `pow(d, 2)` never goes below 0 but `d * d` does, so a root of the first has a bound and of the second none; operations in the order written), `nested` (each function of a rounded value, rising and falling; a power whose base lies on both sides of 1; an interval far thinner than the step), `axis` (two options that differ in the bound alone print two lines), `units`. The second method gives every bound of `digits`, `hull`, `nested` and `units` that isn't plain arithmetic as refcore prints it.

**T's texts for the rates** (`m6/constructs/rates/`): `below` (a rate of −0.25 and −0.15 to 0.1, ties to the even step; a debt as principal; the days backwards), `days` (29 February under `act365`, a leap year's 366/365, 1 460 days as the whole power 4, no days, a power whole under `nominal 5` alone), `kinds` (each compounding over each period, a rate of 0, a power that isn't whole and no step), `approx` (a rounded rate, count or principal in each function, rising, falling and with an interval that holds 0; every bound worked again with the second method). `m6/later/r5_accrue_yearly` (#144) waited in `tests/later/` for `accrue`; its bytes are the same, and the engine prints them already.

**T's texts for the distributions** (`m6/constructs/dists/`): `far` (Φ(±40), Φ(±302), an exponential 40 000 and 45 500 means out: decided where the value lies more than 2^-65536 from an edge, `RUN-UNDECIDED` where it lies nearer, and both decided at a step with no edge there), `params` (each family's invalid parameter, a binomial with p of 0 and 1 and with n of 0, levels outside [0, 1]), `table` (each family at arguments of a quarter, a `discrete` with a weight of 0, money), `approx` (a rounded argument under each discrete family and `uniform`, one interval holding a step of the binomial and one holding none), five loads refused.

**T's texts for the scores** (`m6/constructs/scores/`): `sample` (one member, equal, repeated and unsorted members, an outcome outside them all, weights with a 0 and weights that sum to 0, money, a score a key), `normal` (an outcome 40 deviations out, 30 digits at the mean, steps wider than the value, an invalid sd), `approx` (a rounded sd, mean, outcome, member and weight; one interval that holds the score's least value), `order` (which of two refusals prints, and holes beside them), `reach` (`orient` through two defs, over a hole, a refusal, a branch not taken, `inputs-of`, `check`; an interval score that may state it), `explain`.

**For the iteration** (`m6/constructs/iter/`): `stops` (a stop at the first key, the last, none; keys past the stop that would refuse or be a hole), `chain` (a keyed iteration, and one that starts where another settles and runs down its index), `approx` (a fixed point of `exp(-x)`, its bound growing with each step).

**For `solve`** (`m6/constructs/solve/`): `ends` (a root on either end, on the grid, halfway, under a jump; a falling F; brackets of one step, of one point, below 0; three roots), `types` (an int, a rate, money, a num of money), `keyed` (one key of a keyed input, a def as the variable, a solve a key), `rules` (two laws' solves in one def, a solve inside another's F), `replace` (#268 item 11), `walk` (a solved gross booked each month and `accrue … to 1e-6` on the balance it leaves: 445.18 PLN on 2026-03-31, 903.50 on 2026-06-30), and what load refuses. Refcore lists every point the bisection tried in `explain` (#268 item 13): the spec is silent, so its bytes are ordinary vectors.

Every figure of these texts but the walk's was worked again: the scores by the double sums of L §5.15 in fractions and by the second method's normal, the roots in closed form, the iterations by plain loops (95 figures, none differs).

**Asks with no vector here.** An ask over a random fact is M7's (pick P3): `distfn__units/qi`, `/qj`, `/qw`, `distfn__explain/qb`, `/qc`, `to__percent/qb`, `closed__year/qa`. Their texts are here for their other asks, so M6 must load them. The probe `bound__args` reads one in three of its five asks; `dists/approx/a_poisson` and `bound/nested` ask the rest. `distfn__units_qp` declares a name twice, so it shows nothing of its cell; `dists/load_pdf_discrete` asks it.

**A probe with a def taken out.** `paper/solve__units` held a money `solve` to 0.001 PLN, `ms2`, which no ask reads and which #268 item 12 refuses at load, so its three asks could never be answered. The def stands alone in `constructs/solve/load_finemoney`, held; `qa`, `qb` and `qc` print what they did.

## Row 3: every printed digit, proven by a second method (chunk C5)

BUILD-ORDER § M6's property "every transcendental's printed digits are correct (against a second method at higher precision)".

**The method** (`m6/second.py`, standard library only) works in whole numbers at a fixed scale, every operation rounded outward, so each result is a pair of ends that holds the true value; the precision doubles until both ends fall in one cell. It shares no code and no series with refcore, nor with the kernel's plan: `exp` by Lambert's continued fraction of tanh, with no reduction and no squaring; `ln` as a guess proven through `exp`; π by the Bailey-Borwein-Plouffe sum; Φ and the gamma by alternating series, and by Laplace's continued fraction far out; a tie of `sqrt`, `pow` or a rate decided in whole numbers.

**The corpus** (`m6/digits/`, written from a seed by `m6/digits.py`): 23 families, a text each for the random inputs and for those beside an edge.

| Ask | Inputs | What it holds |
|---|---|---|
| `q` | 84 a family, exact arguments | the rounding, with steps from the value's own size to 25 digits below it, among them 1/3 and 3/7 |
| `b` | 16 a family, one argument `≈` | the bound: the hull over the argument's interval, its turning point inside it once, then half a step, two digits rounded up |
| `e` | 20 a family | the argument whose value is (k + ½) steps, cut at 30, 120 or 600 digits: the value lies that close to the edge (some are exact ties); the gammas, poisson, `crps` and the quantiles stop at 120 |
| `exact/…` | 100 | the binomial, the negative binomial and the uniform against exact fractions |

| Group (`for`) | Vectors | What turns it green |
|---|---|---|
| `digits-functions` (`to`) | 8 | `exp`, `ln`, `sqrt`, `pow` `to u` |
| `digits-bound` (`bound`) | 7 | the bound of the four functions and the three rates |
| `digits-rates` (`rates`) | 6 | `factor`, `periodic`, `accrue` `to u` |
| `digits-dists` (`dists`) | 30, 10 of them held | `cdf`, `pdf`, `pmf` `to u` |
| `digits-quantiles` (`quantile`) | 12, 4 held | `quantile` `to u` |
| `digits-scores` (`scores`) | 3, 1 held | `crps` of a normal |
| `digits-exact` (`dists`, `quantile`) | 6 | the discrete families and `uniform`, with no `to u` |

**What it found.** refcore rounds all 2 740 figures right. Of its bounds, 239 are too small, in the 15 `b` asks of the distribution functions, the quantiles and `crps`: #268 item 1, whose list of functions the corpus confirms. Those asks were held until tally 2.3.2's second pin (769518d4), which prints the proven bounds, all 2 740 figures; `spec-digits` holds them too. For the seven functions and rates its bounds are all right.

`run.py --self-test` (8x) redraws the corpus from its seed and proves every figure again.

**The kernel alone** (`m6/real.tsv`, 732 rows): the inputs of `exp`, `ln`, `sqrt`, `pow` and the three rates, and four of `ln` for row 6, as a × fn(x, q) + b, with the rounding, whether it is the value itself, and the second method's ends at 2^-256. `m6_real` holds G1's `Real` to it, which no text reaches before G2: `nearest` gives every rounding and its exact flag; `enclose` at 1, 40, 128 and 300 bits meets the second method's ends and is at most 2^(8 − bits) wide; at a cap of 128 bits an input 600 digits from its edge is `Undecided`, never a guess. It also holds the four texts on which refcore never ends (`paper/to__root`, `to__digits5`, `near__root`, `rates__digits2`), and perfect squares and cubes past 2^53. Two faults planted in the table, a rounding off by a step and a pair of ends moved by 2^-100, each turned its test red.

## Row 4: the text's answers (`m6/spec.tsv`)

Where the spec's text is clear and refcore differs, refcore's bytes stay in `m6/vectors.refcore`, held "#268" in `held.tsv`, and the text's answer is a vector here; `section` says which sentence gives it.

**tally 2.3.2's second pin** (769518d4, #287): refcore prints the text's answer for all but items 14, 18 and 19 and the `given` line, so their rows are released. The answers here stay, written from the text. The table says what was held, and why, before that pin.

| #268 | Held | The text's answer |
|---|---|---|
| item 6, `RUN-UNDECIDED` where the text says `RUN-DIGITS` | `paper/to__digits2/qa`, `to__digits3/qb`, `/qc` | stored; also `to__digits5/qa`, on which refcore never ends |
| item 6, a far tail refcore sums term by term | none: refcore never answers `fixes/g3/nostop/a_far`, `cdf(poisson(5), 1e30)` | stored: `≈ 1 ± 0.0000005` |
| item 6, a perfect-root test that never ends | none: refcore never answers `to__root/qa`, `near__root/qa`, `rates__digits2/qa` | stored |
| item 2, `marginal` prints plain | `paper/bound__over2/qg`, `bound__over3/qa`, `/qb`, `/qf`; ten of `fixes/g2/marginal` | stored: interval arithmetic over L §5.9's sum, value × (min(x, hi) − lo) |
| item 4, a bound no finer than 96 bits | `paper/bound__slack/qb`, `/qc` | stored: ± 8.1e-31 and ± 8.6e-41 |
| item 5, no bound where a hull exists (pick P16) | `paper/to__digits3/qa`, `bound__slack/qf` | stored: ± 0.00051; the other `± unbounded` lines are ordinary vectors |
| item 5, a bound with an end past 2^65536 (pick P23) | `fixes/g2/ends/f_first`, `/g_far`, `/h_pow` | stored: `± unbounded`; also `nostop/c_bound`, on which refcore never ends |
| item 5, an end nearer 0 than 2^-65536 (pick P25) | `fixes/g2b/small/d_lnin`, `/f_rec71` to `/h_rec73`, `/j_recout`, `/k_power`; four of `fixes/g2b/long` | stored: held as 0, where `ln` and 1/x have no value, or as 2^-65536, whichever is outward. For `long` this is the pick's limit, not L §7.3's: the hull itself is finer, as refcore prints it |
| item 5, an end that loses its sign | five of `fixes/g2b/tiny` | stored: 1e-30 on [10^-37.5, 10^-22.5] stays above 0, so its reciprocal and its `ln` have a bound; refcore prints `unbounded` |
| item 8, a `≈` of a `num %` without its `%` | `paper/bound__units/qb`, `/qf`, `to__percent/qa`, `/qc` | stored |
| item 11, a `replace rule` that holds a `solve` is refused | the texts `paper/solve__versions`, `solve__versions_nov`, `constructs/solve/replace` | stored, 8 asks: each loads. Refcore gives the same answers for the same law written with `beats` |
| item 12, a money `solve` with a step finer than the minor unit | `paper/solve__money/qa`, `constructs/solve/load_finestep/qa`, `load_askfine/qa`, `load_finemoney/qa` | stored: `LOAD-PRECISION` at the step's line, as refcore refuses a bracket's end. In an ask today's engine ends in `ENGINE-INVARIANT` |
| item 14, `explain` leaves out a `to u` step (pick P18), lists a `crps`'s outcome first | `paper/to__explain/qa`, `/qb`, `rates__views/qc`; `crps__views/qa`, three of `constructs/scores/explain/` | stored (below) |
| item 15, `crps` reads its outcome before its forecast | `paper/crps__over/qa`, `/qb`, four of `constructs/scores/order/` | stored: the normal's mean, its sd and their check, or the members and weights, then the outcome |
| item 17, a `share` with no `to u` is refused at run | `load_share`, `load_sharedef`, `load_shareform`, `load_cdffact` of `constructs/dists/` | stored: `LOAD-TO`, since the def's rule names the family. Where a row names it, the run refuses, which is M7's with the query |
| item 17, `to u` where a text of the run may replace the distribution (pick P33) | `fixes/g5/pin_other/qa`, `scen_base/qa` | stored. `pin_other`: `LOAD-TO`, since the ask pins another input and nothing in the run replaces the normal. `scen_base`: the run's `RUN-DOMAIN cdf needs to u`, for that read alone, since a scenario of the run replaces the normal even though this ask isn't evaluated in it; a query over a random fact, so held to M7 |
| none: a `given` row whose value is a distribution stops refcore (`REFCORE-NOT-YET`) | none: `fixes/g5b/given_in/qb`, `given_asif/qb`, `given_diff/qb`, `given_stack/qb` | stored, held to M7: the answer refcore prints where a `replace rule` gives the same distribution, and L §8.2's line of the row, `given: nd = binomial(4, 0.5) (sv2)` |
| none: a sum of 20 000 terms refcore doesn't finish in 100 s | none: `fixes/g4/nostop/a_median` | stored: `19 999`, by the symmetry of even throws |
| item 18, `orient` left out | `paper/crps__views/qj`, `/qk` | stored: the line last, under a `diff` and under a law date that is a hole |
| item 19, `check` names a side "to" | `paper/to__check/qb`, `bound__check/qc` | stored |
| item 26, a known rational within 2^-65536 of an edge is answered (pick P19) | `fixes/g1/cap_exact/q_within` | stored: `RUN-UNDECIDED`, as any value there |
| item 27, six differences G2 met | thirteen of `fixes/g2/typed` and `fixes/g2/stops`; `fixes/gate/whole/e_scen` | stored: a value keeps its bound through a typed def, a band's row and a sum of one unit's terms; `pow(4, 0.5)` needs a step; a step prints as written; a hull that holds 0 or a pole; a `sum` of rates. Also `nostop/a_sqrt` and `/b_ln`, on which refcore never ends |
| item 28 (new), `check`'s difference of money and a num | `fixes/g2/digits/h_check`, `/i_rounded`, `/j_both` | stored: the difference is e − f (L §5.18), and money beside a num of its currency is a num (L §3.2), so `-28.2 PLN`, as `mq - ex` prints on its own |
| item 29 (new), a name in a `solve`'s bracket | `fixes/g2/name_lo/qa`, `/name_hi/qa` | stored: the bracket takes a signed literal (L §2.3), so an input's name is refused at load as any other name there is, `LOAD-KEY ambiguous key a for the bracket of solve` |
| item 31, a rule's `solve` of another type than its def's | `fixes/g5/type_date/qa`, `type_bool/qa`, `type_money/qa`, `type_rate/qa`, and `type_replace` (with item 11) | stored: `LOAD-UNIT rule law of sv is num, not date`, in the words refcore has for a plain value of that type there |
| item 32, `missing()` in a `replace rule` line | the texts `fixes/g5/missing_v`, `missing_plain` | stored, 4 asks: each loads and prints what the same rule written in the def prints (`missing_def`), the line `missing record counted by v` with it |
| item 33, which parameter is refused first | seven of `fixes/g3/first` | stored: `RUN-PARAM` for the first, before the second is read; the other six are ordinary vectors |
| item 33, a check on one known operand beside a hole (picks P34 and P37) | `paper/distfn__hole/qf`; seven of `fixes/g3/hole` | stored: the refusal, not the hole: a level of 0 or 1, a step of 0 or −1 (`a_exp`, `c_step`, `d_below`), `crps` weights that sum to 0. The other five asks are ordinary vectors |
| item 34, an `≈` count or chance | six of `fixes/g3/count`, four of `fixes/g4/wide` | stored: a count's points are the whole numbers of its interval; `± unbounded` where one of those, or a chance past 0 or 1, has no value |
| item 36, a `discrete`'s keys, `none` and weights | `fixes/g3/key_year`, `key_yearout`, `weights/c_none`, `/e_weights` | stored; also `key_month/qa`, where refcore stops with a `TypeError`. `weights/d_noneparam` stands with them: refcore says "a value is none here" of a parameter where L §8.4's form names the read, `ab[k1] is none here` |
| item 24, a perfect root past 2^53 is missed | `constructs/to/bigroot/b_square`, `c_tie`, `d_tieodd`, `e_cube` | stored: a perfect power is detected exactly (L §7.3), so it prints plain, and its tie goes to the even multiple |
| item 1, `≈` lost through a distribution's arguments | `I:M:LH-17`; the 15 asks `b` of `m6/digits/` over a distribution, a quantile or `crps`; `paper/distfn__bound/qa` to `/qi`; six of `constructs/dists/approx/`, three of `constructs/scores/approx/`; eight of `fixes/g3/mode`, `count/k_inside`; `fixes/g4/near_one/c_back`, `/d_coarse` | row 5; `spec-digits`; `spec-dists`, `spec-quantiles` and `spec-scores`, stored |
| item 20, a count of four digits read as a year | `paper/closed__year/qb` | stored: the text loads |
| item 21, a far tail refused as undecided | `constructs/dists/far/a_forty`, `/h_fine` | stored: `≈ 0 ± 1`; Φ(−40) to 1e-360 is 36 558 935 409 steps (new here, the same refusal in the lower tail) |

**A step's line in `explain`** (item 14, pick P18): `[3] exp(x) to 1e-3 = ≈ 2.718 ± 0.0005`, at its term's place, the expression as written. The bound prints as everywhere else (L §2.4: one form wherever a value prints), so ± 0.0005, not the pick's ± 0.00050. What it read is nested two spaces under it, as under every cause that has no rule line. A step that is a def's whole expression is the def's own line.

**`marginal` where x's interval holds a row's edge** (`bound__over3/qa`: x in [1.095, 1.105], the edge 1.099): the sum as L §5.9 writes it, `min(x, hi)` an operation on the interval, gives ± 0.0021, the answer stored; a first slice taken as passed whole would give ± 0.0017. Both hold the true value. The other three asks give one answer either way.

| item 38, a pin that gives a key def a value outside its index | `fixes/i275/pin/qb` | stored: `RUN-KEY 6 is outside ks`, alone, as any refused pin prints |
| item 39, an ≈ value that nothing rounds or books (pick P41) | `fixes/gate/last/a_last`, `/c_sum`, `share/b_last`; `value/a_price`, `/c_priced`, `/d_rate`, `/e_sum` | stored with the bound: the last share of `rest last` is the total less the others; `value` multiplies, and rounds nothing |
| item 40, an `int` given a number that isn't whole (picks P41 and P42) | by a pin: `fixes/gate/whole/b_pinpart`, `/d_asifpart`, and the same two of `whole_exact`; M4's five are in `MILESTONE-M4.md`. By a band's row and argument, an attribute and a record's field: `fixes/gate/int/b_rowpart`, `/d_argpart`, `/f_attrpart`, `/h_fieldpart` | stored: `RUN-NOT-INT`, as the same value from the def's own rule is refused. As any refused pin prints: a `with` alone, an `as if` with the ask's law date |

| no item yet: a scenario's `given` row worked out from an expression is listed as a hole | `fixes/gate/int/i_scendef`, `/j_scendefpart` | stored: `given: cnt = 5 (trial)`, the value the row gives (L §8.2: `given: <def> = v`), where refcore lists `given: cnt = ? (trial)`; and no such line where the row gives 2.5 to an `int` and is refused, as a refused pin isn't listed. The answers themselves agree |

**#268's items with nothing held:** 3 (pick P4), 7, 9, 13, 16, 25, 30 (`fixes/g2b/bracket`), 34's unit of a hole's answer and 35 (`fixes/g3/weights/g_unit`, `/h_unitknown`, `/f_negative`), where the engine prints refcore's bytes; 10 and the rest of 17, a query over a random fact, M7's (pick P3); 22, a rule for the engine's own bounds that no stored digit shows; 23, a bound the engine doesn't build (pick P13); 37, a distribution pinned to an `if` or an `as if`.

**The 21 held rows** (`tests/held.tsv`, M6's, since tally 2.3.2's third pin; 30 at its second, 285 before the round):

| Held for | Rows |
|---|---|
| #267, to M7: a query over a random fact (pick P3) | 19: 18 of refcore's bytes, 1 text answer |
| #267, to M5c: a joint model's run | 2 |

**tally 2.3.2's third pin** (c8c275b7, #287): items 14, 18 and 19 and the `given` line print the text's answer, so their nine rows are released. A `given` distribution is answered, so the four `qb` of `fixes/g5b/given_…` are refcore's bytes in `m6/vectors.tsv` now, the same as the text's answers `m6/spec.tsv` held; they wait for M7 as before. `fixes/gate8/held_ends/long_exactly` prints `1` again (ruling 36).

**A row that moved outside the plan:** `fixes/gate8/held_ends/long_exactly` stays stored as `1`, which the engine prints. Refcore prints `≈ 1 ± 5.9e-39`: E §3.2 holds an interval's end exactly "while short", both interpreters take 262 144 bits for that, and this end has just that many; refcore's `hulls.py` `power` judges by the operand's bits times the exponent (263 015), the engine by the end's own. Neither is false; the spec doesn't fix the figure (§ Row 6).

## Row 5: LH-17's whole output (chunk C6)

`m6/lh17.py` writes LH-17's defs and its asks again on `second.py` and exact fractions, reading only the text's rows, and works each line (3 s): all 900 figures and bounds of the stored output are the ones it works, and the stored output is `spec.tsv`'s answer. The five asks that are holes have none.

**Until tally 2.3.2's second pin** refcore dropped a rounded argument's interval. By the text's rule 136 lines under `lam_round = exact` print a wider bound, from 0.51 to 1 of a step (`bal_40k`: ± 0.00000000098), and 136 lines refcore printed once with `lam_round = *` print once per reading, in the axis's order. The script then built that answer from refcore's lines; now refcore prints it.

No widened bound lies within 0.0002 of a digit of the next one, so the last digit rests on no enclosure's width.

## Row 6: the group reviews

**G1 `interval kernel`** (`tmp/m6/review-g1.md`; its fix 45a18187 on build/m6-fix1). Pick P19 is the rule: a value exactly on a cell's edge, or more than 2^-65536 from every edge of its cell, is answered; any other is `RUN-UNDECIDED`.

| Finding | Held by |
|---|---|
| B1, the kernel answers to about 2^-65856 | `fixes/g1/cap_cdf`: 1 − e^−y to 2 at y = 45 420 and 45 426 answers, at 45 427 and 45 500 is refused, and answers at a step with no edge there; `cap_accrue`: 2^-65534.2 and 2^-65537.0 above −1 PLN. `m6_real_the_cap_is_measured_from_the_value`: the same pairs on the kernel, the review's own `accrue` powers, 2^-65535 and 2^-65536, both sides of an edge, pairs at caps of 2^-128 and 2^-8, a step of 2e9 and one of 2e-9. On G1's kernel 9 of its 20 rows are wrong |
| non-blocking 1, a known rational beside an edge | `cap_exact/q_within`, 1e-100^200, held for #268 item 26 with the text's answer stored; `q_clear`, 1e-100^20, answers |
| non-blocking 7, faults no unit test would show | the power's denominator going away against b, a or the step: `m6_real_a_known_value_on_an_edge_is_found_at_any_cap`; two terms past the digit cap whose sum is within it: `m6_real_the_digit_cap_is_the_value_s_not_a_term_s`; `ln`'s tail: `real.tsv`'s `ln/tail1` to `/tail4` |

Each fault of non-blocking 7 was planted in a scratch copy of the fixed kernel and turned its test red, but one: `exp` without its tail. A model of its algorithm tried 12 million arguments at 1 to 60 bits and no enclosure missed the value (the squarings' own rounding always covers the tail), so no test here can show it. `cap_accrue` stands for the review's text of that name: the same pair at 1 + r = 2^-10, 20 s an ask on refcore instead of 51 s. `fixes-g1` turns green with the group that builds the distributions; its rows for `accrue` are the rates group's.

**G2 `to u`, the bound and the rates** (`tmp/m6/review-g2.md`; picks P21 and P23). 277 asks of its probes were run alone on both engines: 212 agree. Each kind of difference has a text in `m6/fixes/g2/`, and so has each form the probes crossed that no text here read.

| Finding | Held by |
|---|---|
| B1, `marginal`'s bound | `marginal`: a lower rate above the edge, none above it, x's value on a row's lower and upper edge, x below the edge with its interval passing it, an interval over two edges, a row's value that reads x, money, a pinned x, the bound carried on. All ten held for #268 item 2 |
| B2, a rate with no `to` over a rounded rate | `bare`: `periodic`, `factor` and `accrue` in each compounding, forwards and backwards, at steps of 1e-30 and 1e-40; the bound is exact, as the same power written by hand gives it (`j_byhand`) |
| B3, `± unbounded` where a bound exists | `ends`: two powers whose ends have 700 000 digits (± 1.8e-97); e^45426 kept and e^45426.5 `unbounded`, on either side of 2^65536 |
| B4, `solve … to 1e-4200` | `fine`: a root with few digits answers, on either end of the bracket too; 1/3 is `RUN-DIGITS`; no sign change; in a def's rule (`j_def`, which waits for `solve` in a rule) |
| non-blocking, a name in a `solve`'s bracket | `name_lo`, `name_hi`, held for item 29 |
| non-blocking, the digits of money | `digits`: `min(mq, ex)` of money and a num is a num, so every sum, product and difference of it prints in the shortest decimal (L §3.2). refcore is right in six asks, the engine in the three of `check` (item 28) |
| the crosses | `typed` and `stops` (item 27); `reads` (18 asks: rounding codes, `and`/`or`/`not`, bands, `any` to `count`, nested aggregates, holes, `partial`, `prorata`, products of units, rates, powers, roots of money, dates), `given`, `pins`, `walk` (a chain of rounded steps, rounded amounts booked and read back) |

Every bound of `marginal`, `bare`, `ends`, `typed` and `stops` that isn't half a step was worked again in exact fractions. `min(mq, ex)` alone prints `271.80 PLN` on both engines, the money it picked; by L §3.2's table its type is `num PLN`, whose form is `271.8 PLN`. Those bytes (`digits/f_alone`) are ordinary vectors, and the question is named in item 28.

**G2's fix** (`tmp/m6/review-g2-fix.md`; pick P25), `m6/fixes/g2b/`:

| Finding | Held by |
|---|---|
| F1, an end under 2^-65536 becomes 0 where the answer isn't `unbounded`, and one far under 2^-96 loses its sign | `small`: `ln` and the reciprocal of a power that reaches 2^-131071, -131072, -131073, and the edge itself, 65 536 and 65 537; `tiny` |
| F2, a bound past 65 535 decimals ends the engine | `long`: powers 10 400, 10 401 and 12 500 of ± 5e-7, and 3 130 and 3 131, on either side of 2^-65536 |
| F3, an exponent that is `≈` in form and one point in value | `point`: `min(three, two)` beside `two` written directly |
| R1, `solve` to 1e-4200 | `bracket`: 1 on [0, 8], `RUN-DIGITS` on [0, 3]; on both engines, #268 item 30 |

**G3 the distributions** (`tmp/m6/review-g3.md`; pick P31), `m6/fixes/g3/`:

| Finding | Held by |
|---|---|
| the builder's late fix (8890edc1), a far tail beside half a coarse step | `tails`, 19 asks of two or more steps: the edge just under and just over the tail, two digits apart, for the normal, lognormal, exponential, gamma, poisson, binomial and negbin, upper and lower tails, `pdf` and `pmf`; and three with the edge 50 times off |
| B1, a binomial's likeliest count at p = 1 | `mode`: p of 1, 0.999, 0.5 and 0, n of 3 and 0, `cdf` too |
| B2, a parameter is checked before the next is read | `first`: gamma, binomial, negbin, against a division by zero, a `none` and a hole; `uniform`, whose second parameter alone can be invalid |
| B3, an answer that needs no series and no sum | `huge`: gamma(1e30), poisson(1e30), a binomial of 5 000 000 trials with p of 0 and 1; `nostop` |
| N2 and the differences G3 met | `count`, `weights`, `key_year`, `key_yearout`, `key_month` |
| what is known beside a hole (picks P34 and P37) | `hole`, 12 asks: a step, a level and `crps` weights that are refused whatever the hole is, each beside its twin with no hole, and a hole that stays one; `hole_zero`: a step written `0` is `LOAD-DOMAIN`, hole or not |

N1's slow sums have no vector: they come with G3's fix, two at the limit's edge.

**G5 `solve` in a def, prints and load** (`tmp/m6/review-g5.md`; pick P30), `m6/fixes/g5/`:

| Finding | Held by |
|---|---|
| B1, a rule's `solve` isn't checked against its def's type | `type_date`, `type_bool`, `type_money`, `type_rate`, `type_replace`; `type_int` and `type_ok` load |
| B2, `LOAD-TO` where a pin or a scenario replaces the distribution | `pin_ask`, `pin_def`, `pin_share`, `scen_in`, `scen_asif`, `scen_share`: each loads, its plain ask answers, and its query is held to M7 (#267, pick P3); `pin_other` is refused at load; `scen_base` loads and its read is refused by the run (pick P33) |
| a pinned sample | `sample`: `LOAD-RANDOM`, held to M7 with the queries |
| `missing()` in a `replace rule` line | `missing_v`, `missing_plain`, beside `missing_def` |

**G5's fix** (`tmp/m6/review-g5-fix.md`; pick P33), `m6/fixes/g5b/`. In each text the plain ask `qa` answers today, but in the two joint models, which run from M5c on; each query `qb` is held to M7:

| Finding | Held by |
|---|---|
| B1, a scenario's `given` row gives the distribution | `given_in`, `given_asif`, `given_diff`, `given_stack` (a scenario over the one with the row) |
| B2, a read reached only through the scenario's own rule | `rule_own`, `rule_pin` |
| B3, a pin that reaches a movement's amount | `walk_modelled`, `walk_residuals` |
| B4, a member's ask that names the member's own scenario | `member_in`, `member_asif` |

**G4 `quantiles and scores`** (`tmp/m6/review-g4.md`, `review-g4-fix.md`; pick P36), `m6/fixes/g4/`:

| Finding | Held by |
|---|---|
| B1, a lognormal's quantile near 1 ends in `ENGINE-INVARIANT` | `near_one`: the level of ln x = 0 to 31 digits, at steps of 0.01 and 1, the normal beside it, and the likelier text, a quantile of the family's own rounded `cdf` |
| B2, a negbin's sum of 20 000 terms | `nostop`: `quantile(negbin(20000, 20000), 0.5)`. A size past the engine's limit has no row (pick P39) |
| N1, an `≈` size over thousands of whole numbers | `wide`: the size on [−1995, 2005], [2.5, 7.5] and [0, 10] |
| a level that is a sum, exactly | `ties`: a binomial and a negbin, at the sum, just under and just over it (by at most 1e-30) |

**#275, a def typed as an index's key** (option 1: the rule's value is checked when it is given), `m6/fixes/i275/`:

| Index | Outside | Inside |
|---|---|---|
| whole numbers | `int_out`, `by_out` (a keyed def) | `int_in`, `by_in` |
| a list | `list_out` | `list_in` |
| periods | `period_out` | `period_in` |
| an axis | no text reaches a value outside: `axis_int`, `axis_step` are refused at load | `axis_in` |
| a stepped range | `range_out` (between two steps), `range_past` | `range_in` |
| a `replace rule` | `replace_rule/qa` | `/qb` |
| a `given` | `given`, refused at load | `given_in` |
| a pin | `pin/qa` (the input the rule reads), `/qb`; `pin_literal`, refused at load | `pin/qc` |

refcore is right by the text in 31 of the 32. `pin/qb`, `twice with tier = n + n` with 6 outside 1..3, prints 12 on refcore; by L §5.11 a pin is read and refused as a row of its target would be, so `RUN-KEY`, printed alone (#268 item 38).

Every figure of G2's fix's, G3's, G4's, G5's, its fix's and #275's folders and every bound was worked again in fractions, and with the second method where it is transcendental; each refusal was named from L first. 217 answers, none differs.

**The gate review** (`tmp/m6/gate-review.md`; pick P41: a bound ends only where something rounds or books; money is money by its type, with a bound or without), `m6/fixes/gate/`. Each text has an exact twin, `<name>_exact`: the same asks, the rounded function's value a row's instead, so that a fix that marks too much is seen:

| Finding | Held by |
|---|---|
| B1, the last share of `rest last` loses its bound | `last`: the last share, the same difference by hand, the shares' sum; the first share, `rest none` and `rest largest`, which are rounded and print plain |
| B2, `value` loses its price's bound | `value`: a price by `by`, the product by hand, a kind's own `priced`, an exchange rate, a sum of two values |
| B3, money with a bound misses its key | `key`: a row's key, the key of a pin, a pinned row, an exact 0 left of two bounds, a range that starts at one |
| B4, a money total with a bound is refused | `share`: both shares, the amount booked, the balance after two movements; a booking ends the bound (the user's answer to ask-1) |
| B5, a value given to an `int` isn't read as a row's | `whole`: a pin, an `as if` and a scenario's row, whole and not, beside the def's own rule |
| the other places that give an `int` a number (pick P42; the builder's entry in `BUILD-LOG.md`) | `int`, with no ≈ in it: a band's row and argument, an attribute, a record's field and a scenario's `given` row of a def, each given 5, which stays an `int`, so that 5 × money is money, and 2.5, `RUN-NOT-INT`. A scenario's row of an input is `whole/e_scen`, `/f_scenpart` |
| B6, `ties by` over exact money and money with a bound | `ties`: three keys, two equal in amount, a rank between them; `tied`: no rank, so `RUN-TIE` |

The twins of B1 to B4 and B6 are green on the reviewed build. B5's is not: whole or not, a pin and an `as if` are wrong with no ≈ in the text, so that fault is older than M6. All 74 answers were worked again in fractions from L's sentences, none differs.

**Gate 8's survivors** (the first whole run, on 6e36d7a0: 84.7 %, the floor 87.9 %; the builders' two sorts, `tmp/m6/gate8/sort-hull.md` and `sort-series.md`), `m6/fixes/gate8/`. Their texts, each ask a vector of its own; a few functions of `num/` to a test, since a mutant is judged by the tests that enter its function. A held row kills nothing, so each has the text's answer in `m6/spec.tsv`, green beside it. No mutant was run here.

| Text | Asks | Refcore's bytes | The text's answers |
|---|---|---|---|
| `hull_points` (`num/hull.rs`) | 49 | `fixes-kill-hull`, all held for item 1 | `spec-kill-hull` 49: the function looked at all over the box of its `≈` arguments, on a grid and then ever closer round the best points, with no list of where an extreme may stand |
| `held_ends` (`bound.rs`, `real.rs`, `hull.rs`) | 17 | `fixes-kill-ends`, 12 held (item 1: 2, 4: 6, 27: 1, 36: 3) | `spec-kill-ends` 12, in fractions |
| `far` (`normal.rs`, `gamma.rs`, `series.rs`) | 14 | `fixes-kill-far` 11, 4 held for item 1 | `spec-kill-far` 7: those 4, and 3 shapes of 10^7 and more that refcore doesn't end (item 6) |
| `quantile` (`quantile.rs`) | 20 | `fixes-kill-quantile` 18, 1 held for item 1 | `spec-kill-quantile` 3: that one, and 2 levels beside a sum, in whole numbers (item 6) |
| `weights` (`score.rs`) | 8 | `fixes-kill-weights`, none held | none |
| `members` (`score.rs`) | 1 | `fixes-kill-members`: 2 000 members, a test of its own | none |
| `long` (`series.rs`) | 4 | none: refcore doesn't end them | `spec-kill-longpoint`, `-shortpoint`, `-falls`, `-rises`, a test each: P = A / (A + B), both incomplete gammas as sums of positive fractions, so no gamma function, logarithm or exponential; all 2 700 and 4 000 decimals |
| `refused` (`series.rs`, `gamma.rs`, `quantile.rs`) | 3 | none | none: `m6_fixes_refused_…` hold `tally run: not implemented`, exit 69 |

- **Figures the spec doesn't fix.** `size_…` and `long_…` of `held_ends` store how many digits an end is held to (picks P25 and P29), and `refused` the engine's own limit of work (pick P31): a change of either may turn them red with nothing wrong. The three calls stand at 1.65, 2.3 and 1.5 times the limit by the sort's port of the estimate, so a small change moves none. One that starts to work is ended by its test after 20 s, red.
- **The half step where every value is a whole number of steps.** L §7.3 takes the hull, "then its own ± u/2", and names no exception for an `≈` argument. So a mass that is 0 all over the box prints `≈ 0 ± 0.0000000005`, and a count's quantile 41 away at the farthest prints ± 42. Nine rows of `hull_points` rest on that reading; their `section` says so.
- **Changed from the sort:** `cell_last` is `cell_over`. Its greatest density is just under a multiple of the step, so by the text its bound is 1.5e-55, which the mutant prints and the engine doesn't (1.6e-55: true, and wider). In `cell_over` the end is about 2^-65563 over the multiple, so only the wider figure is true.
- **Left out:** `far/o_shapemass` and `far/q_edgefine` (ruled); `members/b_past`, 2 001 members, a refusal one past the limit that no row needs.
- **Time in gate 8's build** (unoptimised, this Mac, four at once): `fixes-kill-members` 13 s, `spec-kill-…`'s four long calls under 3 s each, every other under 2 s; optimised, 3 to 8 s and under 3 s.
