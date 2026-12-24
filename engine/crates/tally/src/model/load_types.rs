//! The types load's checker gave the nodes of the texts, by the nodes' numbers.
//! Spec: L §7.1, §3.2 (a lone figure and an `if`'s bare branch take a declared type), §5.11 (a
//! sum over no keys is 0 in its term's type), §4.2 (a key beside `none`); E §3.1 step 7.
//! Twin: engine/tools/refcore/check.py (`_t`, which the checker leaves on a node).
//! Invariants: load writes it while it checks, and nothing writes it after; a node checked
//! twice has its last check's type; a node with no number has no type here.

use super::ty::Ty;
use crate::base::Internal;
use crate::syntax::NodeNo;

/// Each node's type, at its number: an empty aggregate's zero is 0 in its load type, a bare
/// figure beside an `if`'s other branch takes the `if`'s, a lone figure the type of what it is
/// given to, a comparison's written `none` that of the side beside it (pick P36).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LoadTypes {
    /// The types, a slot for each number up to the last that has one.
    types: Vec<Option<Box<Ty>>>,
}

impl LoadTypes {
    /// Keeps `ty` as node `no`'s type; a node with no number keeps none. L §7.1.
    ///
    /// # Errors
    ///
    /// `Internal` for a number past memory.
    pub fn set(&mut self, no: NodeNo, ty: &Ty) -> Result<(), Internal> {
        let Some(number) = no.number() else {
            return Ok(());
        };
        let past = Internal::new("a node's type fits memory");
        let Ok(slot) = usize::try_from(number) else {
            return Err(past);
        };
        while self.types.len() <= slot {
            self.types.push(None);
        }
        let kept = self.types.get_mut(slot).ok_or(past)?;
        *kept = Some(Box::new(ty.clone()));
        Ok(())
    }

    /// The type load gave node `no`; none where load never checked it. L §7.1.
    #[must_use]
    pub fn get(&self, no: NodeNo) -> Option<&Ty> {
        let slot = usize::try_from(no.number()?).ok()?;
        self.types.get(slot)?.as_deref()
    }
}
