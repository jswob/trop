//! The standard error of a `quantile` over paths, by the Maritz–Jarrett method, in intervals that
//! hold it.
//! Spec: L §5.16 (`quantile`'s standard error), §7.3 (decided by interval arithmetic; a figure no
//! number of bits settles is `RUN-UNDECIDED`); E §7.
//! Twin: engine/tools/refcore/eval2.py (`mj_beta_S`, `m_se_quantile`).
//! Invariants: every interval holds the true value; a figure is given only where both its ends
//! round to it.
