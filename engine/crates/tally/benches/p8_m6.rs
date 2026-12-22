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
//! - `M6-cdf`: a gamma(2.5, 1 200)'s `cdf` at 4 500 to 1e-6, a household's cost and its chance.
//! - `M6-cdf-cap`: the same to 1e-4 090, near the finest step the 4 096-digit cap lets a text
//!   write. The precision cap's own rung, 2^16 bits, takes a `cdf` past a second, so no row.
//! - `M6-quantile`: the 0.95 quantile of the same gamma to 1e-6. At 1e-4 090 it takes past a
//!   second, so it has no row there.

use criterion::{Criterion, criterion_group, criterion_main};
use std::hint::black_box;
use tally::num::{
    Approx, CAP_BITS, Family, Function, Law, Mode, Num, NumError, Reading, Real, Rounded,
};

/// 1.0525^(1/12) to 1e-12, in units of 1e-12 (`decimal` at 40 digits: 1.00427312776615…).
const MONTH: i64 = 1_004_273_127_766;
/// The units of 1e-12 in 1.
const PICOS: i64 = 1_000_000_000_000;
/// The gamma's `cdf` at 4 500, in units of 1e-12: 0.813970166397…, by P(5/2, x) = erf(√x) −
/// 2√(x/π) · (1 + 2x/3) · e^−x at 90 digits, x = 3.75.
const SHARE: i64 = 813_970_166_397;
/// The gamma's 0.95 quantile in units of 1e-6: 6 642.298616109…, by halving on that formula.
const LEVEL: i64 = 6_642_298_616;
/// The units of 1e-6 in 1.
const MICROS: i64 = 1_000_000;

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

/// A gamma(2.5, 1 200)'s `reading` at `point`.
fn gamma(reading: Reading, point: Num) -> Result<Function, NumError> {
    let args = [Num::ratio(5, 2)?, Num::int(1_200), point];
    Ok(Function::Law {
        law: Law {
            reading,
            family: Family::Gamma,
        },
        args: args.into_iter().map(Approx::exact).collect(),
    })
}

/// The function's value to `step`.
fn value(function: &Function, step: &Num) -> Result<Rounded, NumError> {
    function.real()?.nearest(step, CAP_BITS)
}

/// Times the `cdf`, then says whether its answer is the known one.
fn timed_cdf(bench: &mut Criterion) -> Result<bool, NumError> {
    let (cdf, step) = (
        gamma(Reading::Cdf, Num::int(4_500))?,
        Num::ratio(1, MICROS)?,
    );
    bench.bench_function("M6-cdf", |t| {
        t.iter(|| value(black_box(&cdf), black_box(&step)));
    });
    let known = Rounded {
        q: Num::ratio(SHARE, PICOS)?.round(&step, Mode::HalfEven)?,
        exact: false,
    };
    Ok(value(&cdf, &step)? == known)
}

/// Times the `cdf` near the digit cap, then says whether its first 12 digits are the known ones.
fn timed_cdf_cap(bench: &mut Criterion) -> Result<bool, NumError> {
    let cdf = gamma(Reading::Cdf, Num::int(4_500))?;
    let step = Num::int(10).checked_pow(-4_090)?;
    bench.bench_function("M6-cdf-cap", |t| {
        t.iter(|| value(black_box(&cdf), black_box(&step)));
    });
    let got = value(&cdf, &step)?;
    let shown = got.q.round(&Num::ratio(1, PICOS)?, Mode::HalfEven)?;
    Ok(!got.exact && shown == Num::ratio(SHARE, PICOS)?)
}

/// Times the quantile, then says whether its answer is the known one.
fn timed_quantile(bench: &mut Criterion) -> Result<bool, NumError> {
    let (level, step) = (Num::ratio(19, 20)?, Num::ratio(1, MICROS)?);
    let quantile = gamma(Reading::Quantile, level)?;
    bench.bench_function("M6-quantile", |t| {
        t.iter(|| value(black_box(&quantile), black_box(&step)));
    });
    let known = Rounded {
        q: Num::ratio(LEVEL, MICROS)?,
        exact: false,
    };
    Ok(value(&quantile, &step)? == known)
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
    assert_eq!(
        timed_cdf(bench),
        Ok(true),
        "M6-cdf: a fast wrong answer fails"
    );
    assert_eq!(
        timed_cdf_cap(bench),
        Ok(true),
        "M6-cdf-cap: a fast wrong answer fails"
    );
    assert_eq!(
        timed_quantile(bench),
        Ok(true),
        "M6-quantile: a fast wrong answer fails"
    );
}

criterion_group! {
    name = benches;
    // a rounding at the cap takes a large part of a second, so ten samples, criterion's least
    config = Criterion::default().sample_size(10);
    targets = p8_m6
}
criterion_main!(benches);
