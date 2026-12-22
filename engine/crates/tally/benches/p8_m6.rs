//! M6's kernel numbers, one rounding each: its wall time on the reference Mac.
//! Spec: L §7.3 (`to u`, the precision cap), §3.3 (a rate's a × E + b).
//! Twin: none, an instrument (R-91), a report: PERFORMANCE §8 has no row for M6, and there is
//! no instruction count.
//! Invariants: the inputs are the builder's request (M6's plan, §5; issue #267); after timing,
//! each answer is checked against the known one, so a fast wrong answer fails the run.
//!
//! - `M6-pow`: 1.0525^(1/12) to 1e-12, a year's growth by month.
//! - `M6-exp`: e^−45 000 + 1/2 to 1. The value is 2^−64 921 past the edge at 1/2, so only the
//!   precision cap's last rung, 2^16 bits, proves its cell: the longest wait of a plain input.
//!
//! `cdf` of a gamma to 1e-9 joins with the kernel's distributions (group G3), a normal's
//! `quantile` to 1e-9 with its quantiles (G4): rows M6-cdf and M6-quantile of
//! tools/perf-budgets.toml wait for them.

use criterion::{Criterion, criterion_group, criterion_main};
use std::hint::black_box;
use tally::num::{CAP_BITS, Num, NumError, Real, Rounded};

/// 1.0525^(1/12) to 1e-12, in units of 1e-12 (`decimal` at 40 digits: 1.00427312776615…).
const MONTH: i64 = 1_004_273_127_766;
/// The units of 1e-12 in 1.
const PICOS: i64 = 1_000_000_000_000;

/// 1.0525^(1/12) to 1e-12.
fn pow(x: &Num, q: &Num, step: &Num) -> Result<Rounded, NumError> {
    Real::pow(x, q)?.nearest(step, CAP_BITS)
}

/// e^y + 1/2 to 1.
fn exp(y: &Num, half: &Num, step: &Num) -> Result<Rounded, NumError> {
    Real::exp(y)?.affine(step, half)?.nearest(step, CAP_BITS)
}

/// Times the power, then says whether its answer is the known one.
fn timed_pow(bench: &mut Criterion) -> Result<bool, NumError> {
    let (x, q, step) = (
        Num::ratio(10_525, 10_000)?,
        Num::ratio(1, 12)?,
        Num::ratio(1, PICOS)?,
    );
    bench.bench_function("M6-pow", |t| {
        t.iter(|| pow(black_box(&x), black_box(&q), black_box(&step)));
    });
    let known = Rounded {
        q: Num::ratio(MONTH, PICOS)?,
        exact: false,
    };
    Ok(pow(&x, &q, &step)? == known)
}

/// Times the exponential at the cap, then says whether its answer is the known one.
fn timed_exp(bench: &mut Criterion) -> Result<bool, NumError> {
    let (y, half, step) = (Num::int(-45_000), Num::ratio(1, 2)?, Num::int(1));
    bench.bench_function("M6-exp", |t| {
        t.iter(|| exp(black_box(&y), black_box(&half), black_box(&step)));
    });
    let known = Rounded {
        q: Num::int(1),
        exact: false,
    };
    Ok(exp(&y, &half, &step)? == known)
}

fn p8_m6(bench: &mut Criterion) {
    assert_eq!(
        timed_pow(bench),
        Ok(true),
        "M6-pow: a fast wrong answer fails"
    );
    assert_eq!(
        timed_exp(bench),
        Ok(true),
        "M6-exp: a fast wrong answer fails"
    );
}

criterion_group! {
    name = benches;
    // a rounding at the cap takes a large part of a second, so ten samples, criterion's least
    config = Criterion::default().sample_size(10);
    targets = p8_m6
}
criterion_main!(benches);
