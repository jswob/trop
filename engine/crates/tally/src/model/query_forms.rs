//! How each query over a random value is computed, as load decides it, by the query's number.
//! Spec: L §5.16 (Closed forms: the table; a query with none is answered by its courses); E §3.1
//! step 10 (load decides each query's form).
//! Twin: engine/tools/refcore/check2.py (`_qmode` and `_closed`, which `m_finish_random` leaves
//! on a query's node).
//! Invariants: load writes it once, and nothing writes it after; a query over keys, one of a
//! written distribution and one of an ask over paths have no form here.

use crate::base::Internal;
use crate::syntax::{Expr, NodeNo};
use std::collections::BTreeMap;

/// The side of a comparison.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// Before the operator.
    Left,
    /// After it.
    Right,
}

/// How a query over a random value is computed. L §5.16.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QueryForm {
    /// A `mean`: its argument with each random fact it reads at its mean.
    Mean,
    /// A `quantile`: its argument at a quantile of the one random fact it reads, as written.
    Quantile(Expr),
    /// A `share`: a chance of the one random fact it reads, as written, and the side of the
    /// comparison that reads it.
    Share(Expr, Side),
    /// No closed form: by its courses.
    Courses,
}

/// Each query's form, at its number. L §5.16.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QueryForms(BTreeMap<u32, QueryForm>);

impl QueryForms {
    /// Keeps `form` as query `no`'s. L §5.16.
    ///
    /// # Errors
    ///
    /// `Internal` for a query no text wrote.
    pub fn set(&mut self, no: NodeNo, form: QueryForm) -> Result<(), Internal> {
        let number = no
            .number()
            .ok_or(Internal::new("a query load checks has a number"))?;
        self.0.insert(number, form);
        Ok(())
    }

    /// The form of query `no`; none for a query load decides none of. L §5.16.
    #[must_use]
    pub fn get(&self, no: NodeNo) -> Option<&QueryForm> {
        self.0.get(&no.number()?)
    }
}
