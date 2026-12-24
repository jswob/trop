//! Milestone M7's vectors (issue #289; `MILESTONE-M7.md`): realities run on refcore by
//! `m7/vectors.py`, stored in `m7/vectors.refcore` in `kernel/vectors.refcore`'s six
//! netstrings and read by [`crate::kernel::vectors`]. The milestone targets
//! `milestone/m7_checks.rs` and `milestone/m7_light.rs` (BUILD-ORDER § M7's 21 checks),
//! `milestone/m7_cases.rs` (the household questions of `m7/cases/`, their keys written blind)
//! and `milestone/m7_constructs.rs` (T's small texts, whose answers models of T's own give
//! too) hold the engine's whole output to them, byte for byte; `milestone/m7_spec.rs` holds it
//! to the text's answers.
//!
//! - [`VECTORS`]: the stored vectors.
//! - [`SPEC`]: the text's answers where refcore answers otherwise or never ends (#290;
//!   `m7/spec.py`); refcore's bytes beside them are held "for #290" in `held.tsv` while they differ.

/// The vectors `m7/vectors.py` writes from refcore's runs (`kernel/vectors.refcore`'s form).
pub const VECTORS: &[u8] = include_bytes!("../../m7/vectors.refcore");

/// The text's answers where refcore answers otherwise or never ends (`m7/spec.py`, its
/// `spec.tsv`).
pub const SPEC: &[u8] = include_bytes!("../../m7/spec.vectors");

#[cfg(test)]
mod tests {
    use super::{SPEC, VECTORS};
    use crate::corpus::paths;
    use crate::held::{HELD, Held, rows};
    use crate::kernel::{Vector, vectors};
    use std::collections::{BTreeMap, BTreeSet};

    /// The runner tests' groups: `checks-…` for `m7_checks`, `light-…` for `m7_light`,
    /// `cases-…` for `m7_cases`, the others for `m7_constructs`.
    const TARGETS: [&str; 6] = [
        "checks-",
        "light-",
        "cases-",
        "constructs-",
        "paper-",
        "later-",
    ];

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
    fn the_m7_vectors_read_and_their_tables_hold_every_path_they_name() {
        let vs = vectors(VECTORS).expect("m7/vectors.refcore reads");
        assert!(!vs.is_empty(), "m7/vectors.refcore holds vectors");
        let mut ids = BTreeSet::new();
        for v in &vs {
            assert!(ids.insert(v.id.clone()), "{}: twice", v.id);
            assert!(
                TARGETS.iter().any(|t| v.group.starts_with(t)),
                "{}: the group {} names no M7 target",
                v.id,
                v.group
            );
            assert_eq!(v.args.first().map(String::as_str), Some("run"), "{}", v.id);
            table_holds_its_paths(v);
        }
    }

    /// BUILD-ORDER § M7 lists 21 checks: all are vectors of this store, under their own ids.
    /// `checks-load` is P8-4's text to 2028, beside them.
    #[test]
    fn the_m7_store_holds_build_orders_21_checks() {
        let checks = vectors(VECTORS)
            .expect("m7/vectors.refcore reads")
            .into_iter()
            .filter(|v| v.group.starts_with("checks-") || v.group.starts_with("light-"))
            .filter(|v| v.group != "checks-load")
            .count();
        assert_eq!(checks, 21, "BUILD-ORDER § M7's Green");
    }

    /// No vector of M7's store is also one of an earlier milestone's: a check is held by one
    /// target.
    #[test]
    fn no_m7_vector_is_held_by_an_earlier_store() {
        let earlier: BTreeSet<String> = [
            crate::kernel::VECTORS,
            crate::m1::VECTORS,
            crate::m2::VECTORS,
            crate::m4::VECTORS,
            crate::m6::VECTORS,
        ]
        .into_iter()
        .flat_map(|store| vectors(store).expect("an earlier store reads"))
        .map(|v| v.id)
        .collect();
        for v in vectors(VECTORS).expect("m7/vectors.refcore reads") {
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
    /// #290", refcore's difference from the text, does differ, or it would hold nothing back.
    #[test]
    fn the_m7_text_answers_differ_from_refcores_bytes_only_where_held() {
        let refcore: BTreeMap<String, Vector> = vectors(VECTORS)
            .expect("m7/vectors.refcore reads")
            .into_iter()
            .map(|v| (v.id.clone(), v))
            .collect();
        let spec = vectors(SPEC).expect("m7/spec.vectors reads");
        assert!(!spec.is_empty(), "m7/spec.vectors holds vectors");
        let holds = rows(HELD).expect("held.tsv reads");
        for v in &spec {
            let of = v.id.strip_prefix("spec/").expect("a spec/ id");
            assert!(v.group.starts_with("spec-"), "{}", v.id);
            table_holds_its_paths(v);
            if let Some(r) = refcore.get(of) {
                let of_m7 = |h: &&Held| h.id == of && h.target.starts_with("m7_");
                let held = holds.iter().find(of_m7).map(|h| h.issue.as_str());
                assert_eq!((&r.args, &r.files), (&v.args, &v.files), "{of}");
                if r.refcore == v.refcore {
                    assert_ne!(held, Some("#290"), "{of}: the text's answer is refcore's");
                } else {
                    assert!(held.is_some(), "{of}: refcore's isn't held");
                }
            }
        }
    }
}
