//! A tree node's number: what load decides about a node is kept in the reality's tables under it, and read there at run.
//! Spec: E §3.1 steps 5–7 (load types every expression), §3.2 (the run reads the reality, which
//! nothing writes any more); L §7.1, §5.11 (what is decided of a node: the type a lone figure,
//! an `if` and an empty sum take).
//! Twin: engine/tools/refcore/parser.py (a `Node` is a Python object: check.py leaves `_t` on it).
//! Invariants: the nodes of one parse have different numbers, over all its files; a reality is
//! loaded from one parse, so a number names one written node in it, and a clone of the node
//! keeps it. A node the engine makes itself has none, so it is never taken for a written one.

use crate::base::Internal;
use std::cell::Cell;

/// A node's number, or none for a node no text wrote. It takes no part in a tree's equality:
/// two trees are the same text wherever written.
#[derive(Debug, Clone, Copy, Default)]
pub struct NodeNo(Option<u32>);

impl NodeNo {
    /// The number, none for a node no text wrote.
    #[must_use]
    pub fn number(self) -> Option<u32> {
        self.0
    }
}

impl PartialEq for NodeNo {
    fn eq(&self, _: &NodeNo) -> bool {
        true
    }
}

impl Eq for NodeNo {}

/// What one parse counts over its files: the numbers it gave, and how deep `as if` nests.
#[derive(Debug, Default)]
pub(super) struct Counts {
    /// The deepest `as if` nesting met since the count was last reset, shared by the lines of
    /// one file: a section's nesting is checked once the whole file parses (L §2.3,
    /// `LOAD-ASIF`).
    pub(super) asif: Cell<u8>,
    /// How many nodes have a number.
    nodes: Cell<u32>,
}

impl Counts {
    /// The next node's number. BUILDER §3.
    ///
    /// # Errors
    ///
    /// `Internal` past the numbers there are.
    pub(super) fn node(&self) -> Result<NodeNo, Internal> {
        let number = self.nodes.get();
        let next = number
            .checked_add(1)
            .ok_or(Internal::new("a parse's nodes fit their numbers"))?;
        self.nodes.set(next);
        Ok(NodeNo(Some(number)))
    }
}

#[cfg(test)]
mod tests {
    use super::{Counts, NodeNo};

    #[test]
    fn each_written_node_has_a_number_of_its_own() {
        let counts = Counts::default();
        let first = counts.node().expect("a number");
        let second = counts.node().expect("a number");
        assert_ne!(first.number(), second.number(), "two nodes");
        assert_eq!(first, second, "the same text wherever written");
        assert_eq!(NodeNo::default().number(), None, "a node no text wrote");
    }
}
