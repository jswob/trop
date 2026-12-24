//! T's test runner (`tally-runner`), the test owner's crate: the builder never edits it
//! (DONE rule 2). It calls the engine in process through `tally_cli::run`, the way
//! `engine/tests/INTERFACE.md` §4 says, so the tests need no binary and no file.
//!
//! - [`corpus`]: the kernel's property corpus and refcore's outputs for it, embedded;
//! - [`output`]: reading what an ask prints;
//! - [`laws`]: the kernel's six laws (`engine/tests/PROPERTIES.md`), proven on refcore's
//!   outputs by this crate's own tests, which run in `check full` now;
//! - [`laws_m0`]: M0's four laws and idempotence (`PROPERTIES.md` § M0), proven the same way
//!   on refcore's runs of `properties/m0.corpus`;
//! - [`laws_m1`]: M1's thirteen laws (`PROPERTIES.md` § M1), proven the same way on
//!   refcore's runs of `properties/m1.corpus`;
//! - [`laws_m2`]: M2's three laws (`PROPERTIES.md` § M2), proven the same way on
//!   refcore's runs of `properties/m2.corpus`;
//! - [`laws_m7`]: M7's law `courses` (`PROPERTIES.md` § M7), proven on refcore's runs of
//!   `properties/m7.corpus` by a second method, `properties/laws_m7.py`;
//! - [`household`]: household X's base as milestone S runs it, and HH4's hand-checked
//!   vectors restated on it (`hh4/vectors.tsv`), proven on refcore's outputs the same way;
//! - [`codes`]: T's fixtures of the codes no check prints (`codes/fixtures.tsv`), `LOAD-PATH`
//!   first;
//! - [`kernel`]: milestone S's kernel vectors, refcore's whole output for each
//!   (`kernel/vectors.refcore`, issue #41);
//! - [`m0`]: milestone M0's vectors, refcore's reprint of every text set
//!   (`m0/format.refcore`) and its run of the load probe on each (`m0/load.refcore`, issue
//!   #56) and of row 3's realities (`m0/loadcheck.refcore`), and [`m0_texts`] and
//!   [`m0_spec_texts`], the texts they name;
//! - [`m1`]: milestone M1's vectors, refcore's whole output for each (`m1/vectors.refcore`,
//!   issue #108), and #109's text with the law it is held to, a canonical text reprints as
//!   itself;
//! - [`m2`]: milestone M2's vectors, refcore's whole output for each (`m2/vectors.refcore`,
//!   issue #167);
//! - [`m3`]: milestone M3's `check` vectors (`m3/check.vectors`, issue #226), predicted from
//!   refcore's `run` until refcore's `check` confirms them, and its `run` vectors (the seven
//!   changes, the run function: `m3/runs.vectors`), with [`m3_texts`], their texts;
//! - [`m4`]: milestone M4's vectors, refcore's whole output for each (`m4/vectors.refcore`,
//!   issue #252);
//! - [`m6`]: milestone M6's vectors, refcore's whole output for each (`m6/vectors.refcore`,
//!   issue #267), and the text's answers where refcore answers otherwise (`m6/spec.vectors`);
//! - [`m7`]: milestone M7's vectors, refcore's whole output for each (`m7/vectors.refcore`,
//!   issue #289), and the text's answers where refcore answers otherwise (`m7/spec.vectors`);
//! - [`names_texts`]: the texts `milestone/names.rs` runs under every order of their rules' names
//!   (`names/names.tsv`, #287), by default, so in every loop;
//! - [`engine`]: a run on the engine, in process;
//! - [`held`]: the gating vectors T holds "for #n" (`held.tsv`), which the targets leave out.
//!
//! The tests that run the engine are each milestone's test targets (`milestone/s_properties.rs`,
//! `milestone/s_household.rs` and `milestone/s_kernel.rs` for S, `milestone/m0_codes.rs`,
//! `milestone/m0_format.rs`, `milestone/m0_load.rs`, `milestone/m0_loadcheck.rs` and
//! `milestone/m0_properties.rs` for M0, `milestone/m1_checks.rs`, `milestone/m1_format.rs`,
//! `milestone/m1_goldens.rs`, `milestone/m1_codes.rs`, `milestone/m1_carried.rs` and
//! `milestone/m1_fixes.rs` and `milestone/m1_properties.rs` for M1, `milestone/m2_checks.rs`
//! for M2, `milestone/m3_check.rs`, `milestone/m3_changes.rs`, `milestone/m3_run.rs` and
//! `milestone/m3_fixes.rs` for M3, `milestone/m4_checks.rs`, `milestone/m4_constructs.rs`,
//! `milestone/m4_items.rs` and `milestone/m4_fixes.rs` for M4, `milestone/m6_checks.rs`,
//! `milestone/m6_light.rs`, `milestone/m6_constructs.rs`, `milestone/m6_digits.rs`,
//! `milestone/m6_real.rs` and `milestone/m6_fixes.rs` for M6, `milestone/m7_checks.rs`,
//! `milestone/m7_light.rs`, `milestone/m7_cases.rs`, `milestone/m7_constructs.rs`,
//! `milestone/m7_laws.rs` and `milestone/m7_spec.rs` for M7), with `test = false`:
//! red until their milestone is built. The marker `engine/tools/milestones.toml` gates a
//! milestone's targets once it is tagged, and `check` reports the next milestone's, never
//! failing (`MILESTONE-S.md` § Keeping master green). Run one by name:
//! `cargo nextest run -p tally-runner --test s_household`.

#![forbid(unsafe_code)]

pub mod codes;
pub mod corpus;
pub mod engine;
pub mod held;
pub mod household;
pub mod kernel;
pub mod laws;
pub mod laws_m0;
pub mod laws_m1;
pub mod laws_m2;
pub mod laws_m7;
pub mod m0;
pub mod m0_spec_texts;
pub mod m0_texts;
pub mod m1;
pub mod m2;
pub mod m3;
pub mod m3_texts;
pub mod m4;
pub mod m6;
pub mod m7;
pub mod names_texts;
pub mod output;
