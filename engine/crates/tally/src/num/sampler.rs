//! One path's sample at an address: the uniform u of its hash, and a normal's or a lognormal's
//! quantile at u in 128-bit fixed point.
//! Spec: L §5.16 (a sample is `quantile(D, u)`), §7.3 (correctly rounded to the step); E §7.
//! Twin: engine/tools/refcore/dists.py (`uniform_of`, `sample`).
//! Invariants: a sample is given only where both ends of its interval round to one step, else the
//! exact quantile answers.
//! PERF: P8-4, P8-L1 (a sample's cost a path); plain twin: quantile.rs.
