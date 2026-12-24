//! The statistics over paths: the uncapped sums they add up, and the errors of `mean` and `share`.
//! Spec: L §5.16 (`mean`, `share`), §7.1 (a statistic's accumulation isn't capped), §7.3; E §7.
//! Twin: engine/tools/refcore/eval2.py (`m_se_mean`, `m_se_share`).
//! Invariants: only this file builds an accumulator (R-117); its result is capped once, as a
//! value.
