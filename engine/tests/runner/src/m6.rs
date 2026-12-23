//! Milestone M6's vectors (issue #267; `MILESTONE-M6.md`): realities run on refcore by
//! `m6/vectors.py`, stored in `m6/vectors.refcore` in `kernel/vectors.refcore`'s six
//! netstrings and read by [`crate::kernel::vectors`]. The milestone targets
//! `milestone/m6_checks.rs` and `milestone/m6_light.rs` (BUILD-ORDER § M6's 36 checks) and
//! `milestone/m6_constructs.rs` (the corners of M6's constructs: the paper check's probes and
//! T's own) and `milestone/m6_digits.rs` (the corpus of `m6/digits.py`, each figure proven by a
//! second method) hold the engine's whole output to them, byte for byte;
//! `milestone/m6_fixes.rs` holds it to the group reviews' findings and to the text's answers.
//!
//! - [`VECTORS`]: the stored vectors.
//! - [`REAL`]: the kernel's own table, which `milestone/m6_real.rs` holds `Real` to.
//! - [`SPEC`]: the text's answers where refcore answers otherwise or never ends (#268;
//!   `m6/spec.py`); refcore's bytes beside them are held "for #268" in `held.tsv` while they differ.

/// The vectors `m6/vectors.py` writes from refcore's runs (`kernel/vectors.refcore`'s form).
pub const VECTORS: &[u8] = include_bytes!("../../m6/vectors.refcore");

/// The text's answers where refcore answers otherwise or never ends (`m6/spec.py`, its
/// `spec.tsv`).
pub const SPEC: &[u8] = include_bytes!("../../m6/spec.vectors");

/// The corpus's inputs of `exp`, `ln`, `sqrt`, `pow` and the rates as a table for the kernel
/// alone, each rounding and each pair of ends proven by `m6/digits.py`'s second method: a
/// header, then `case fn x q a b step value exact lo hi`, tab-separated.
pub const REAL: &str = include_str!("../../m6/real.tsv");

#[cfg(test)]
mod tests {
    use super::{SPEC, VECTORS};
    use crate::corpus::paths;
    use crate::held::{HELD, Held, rows};
    use crate::kernel::{Vector, vectors};
    use std::collections::{BTreeMap, BTreeSet};

    /// The runner tests' groups, `<target>-<group>`: `checks-…` for `m6_checks`, `light-…` for
    /// `m6_light`, `constructs-…` for `m6_constructs`, `digits-…` for `m6_digits`, `fixes-…` for
    /// `m6_fixes`.
    const TARGETS: [&str; 5] = ["checks-", "light-", "constructs-", "digits-", "fixes-"];

    /// Every path `v`'s command line names is in its file table.
    fn table_holds_its_paths(v: &Vector) {
        let table = paths(&v.files).expect("the file table reads");
        let named = v
            .args
            .iter()
            .skip(1)
            .take_while(|a| a.as_str() != "--ask")
            .filter(|a| !a.starts_with("--"));
        for path in named {
            assert!(table.contains(path), "{}: {path} isn't in its table", v.id);
        }
    }

    #[test]
    fn the_m6_vectors_read_and_their_tables_hold_every_path_they_name() {
        let vs = vectors(VECTORS).expect("m6/vectors.refcore reads");
        assert!(!vs.is_empty(), "m6/vectors.refcore holds vectors");
        let mut ids = BTreeSet::new();
        for v in &vs {
            assert!(ids.insert(v.id.clone()), "{}: twice", v.id);
            assert!(
                TARGETS.iter().any(|t| v.group.starts_with(t)),
                "{}: the group {} names no M6 target",
                v.id,
                v.group
            );
            assert_eq!(v.args.first().map(String::as_str), Some("run"), "{}", v.id);
            table_holds_its_paths(v);
        }
    }

    /// BUILD-ORDER § M6 lists 36 checks: 34 are vectors of this store, under their own ids;
    /// `U:rand/RAND-02` gates in `s_kernel` since S, and `I:M:LH-11~key` is a key script that
    /// runs no engine (`run.py` runs it).
    #[test]
    fn the_m6_store_holds_34_of_build_orders_36_checks() {
        let checks = vectors(VECTORS)
            .expect("m6/vectors.refcore reads")
            .into_iter()
            .filter(|v| v.group.starts_with("checks-") || v.group.starts_with("light-"))
            .count();
        assert_eq!(
            checks, 34,
            "BUILD-ORDER § M6's Green (36), less RAND-02 and LH-11's key"
        );
    }

    /// No vector of M6's store is also one of an earlier milestone's: a check is held by one
    /// target.
    #[test]
    fn no_m6_vector_is_held_by_an_earlier_store() {
        let earlier: BTreeSet<String> = [
            crate::kernel::VECTORS,
            crate::m1::VECTORS,
            crate::m2::VECTORS,
            crate::m4::VECTORS,
        ]
        .into_iter()
        .flat_map(|store| vectors(store).expect("an earlier store reads"))
        .map(|v| v.id)
        .collect();
        for v in vectors(VECTORS).expect("m6/vectors.refcore reads") {
            assert!(
                !earlier.contains(&v.id),
                "{}: held by an earlier store",
                v.id
            );
        }
    }

    /// The text's answers read, each `spec/<id>` in a `spec-…` group, its paths in its table.
    /// Where refcore's store has `<id>`, the command is the same. Refcore's bytes there are held
    /// where they aren't the text's answer, or they would gate a wrong one; and a row held "for
    /// #268", refcore's difference from the text, does differ, or it would hold nothing back (a
    /// row that waits for the engine alone, such as #267's, may be the text's answer).
    #[test]
    fn the_m6_text_answers_differ_from_refcores_bytes_only_where_held() {
        let refcore: BTreeMap<String, Vector> = vectors(VECTORS)
            .expect("m6/vectors.refcore reads")
            .into_iter()
            .map(|v| (v.id.clone(), v))
            .collect();
        let spec = vectors(SPEC).expect("m6/spec.vectors reads");
        assert!(!spec.is_empty(), "m6/spec.vectors holds vectors");
        let holds = rows(HELD).expect("held.tsv reads");
        for v in &spec {
            let of = v.id.strip_prefix("spec/").expect("a spec/ id");
            assert!(v.group.starts_with("spec-"), "{}", v.id);
            table_holds_its_paths(v);
            if let Some(r) = refcore.get(of) {
                let of_m6 = |h: &&Held| h.id == of && h.target.starts_with("m6_");
                let held = holds.iter().find(of_m6).map(|h| h.issue.as_str());
                assert_eq!((&r.args, &r.files), (&v.args, &v.files), "{of}");
                if r.refcore == v.refcore {
                    assert_ne!(held, Some("#268"), "{of}: the text's answer is refcore's");
                } else {
                    assert!(held.is_some(), "{of}: refcore's isn't held");
                }
            }
        }
    }
}
