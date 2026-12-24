//! M7's laws (`PROPERTIES.md` § M7). The first, `courses`: a query's answer is its courses
//! enumerated, value, count of courses and horizon. The enumeration is a second method in
//! exact fractions, `m7/courses.py`, and `properties/laws_m7.py` proves refcore's stored lines
//! equal to it, so the engine is held to those lines byte for byte. Where the text gives
//! another line than refcore's, [`TEXT`] states it, and the case is held in `held.tsv`.
//!
//! Four more read paths (`properties/chance_m7.py`): `draws`, a sample is its distribution's
//! quantile at the address's u; `estimate`, an answer over 2 000 paths lies where its exact
//! answer over courses says it may; `common`, a path draws the same u in every world;
//! `foresight`, a decision sees no draw before its day. Each is proven on refcore's stored lines
//! by a second method, and the engine is held to those lines.

use crate::corpus::Run;

/// The corpus `properties/gen_m7.py` writes: seventeen families of seven texts.
pub const M7_CORPUS: &[u8] = include_bytes!("../../properties/m7.corpus");

/// refcore's output and exit code for every record of [`M7_CORPUS`], from
/// `properties/laws_m7.py`.
pub const M7_REFCORE: &[u8] = include_bytes!("../../properties/m7.refcore");

/// The corpus of the four laws on a path, from `properties/chance_m7.py`.
pub const CHANCE_CORPUS: &[u8] = include_bytes!("../../properties/m7_chance.corpus");

/// refcore's output and exit code for every record of [`CHANCE_CORPUS`].
pub const CHANCE_REFCORE: &[u8] = include_bytes!("../../properties/m7_chance.refcore");

/// The laws of [`CHANCE_CORPUS`] and how many texts each has.
pub const CHANCE_LAWS: [(&str, usize); 4] = [
    ("draws", 9),
    ("estimate", 180),
    ("common", 24),
    ("foresight", 24),
];

/// The target `held.tsv` names for a case refcore breaks inside a filed issue.
pub const TARGET: &str = "m7_laws";

/// Where the text's line isn't refcore's, a line each: the case, refcore's line, the text's, with
/// tabs between. `properties/laws_m7.py` writes them from its enumeration for the cases
/// `held.tsv` holds, and its `--check` holds the file to that.
pub const TEXT: &str = include_str!("../../properties/m7.text");

/// [`TEXT`]'s lines, in three.
pub fn text_lines() -> Result<Vec<(&'static str, &'static str, &'static str)>, String> {
    TEXT.lines()
        .map(|line| {
            let mut parts = line.split('\t');
            match (parts.next(), parts.next(), parts.next(), parts.next()) {
                (Some(case), Some(theirs), Some(ours), None) => Ok((case, theirs, ours)),
                _ => Err(format!("m7.text: not three parts: {line:?}")),
            }
        })
        .collect()
}

/// What the engine prints for `case`: refcore's run, with the text's line where [`TEXT`] has one.
pub fn expected(case: &str, refcore: &Run) -> Result<Run, String> {
    let mut lines: Vec<&str> = refcore.out.split('\n').collect();
    for (_, theirs, ours) in text_lines()?.into_iter().filter(|(c, _, _)| *c == case) {
        let Some(line) = lines.iter_mut().find(|l| **l == theirs) else {
            return Err(format!(
                "{case}: refcore no longer prints {theirs:?}: run properties/laws_m7.py"
            ));
        };
        *line = ours;
    }
    Ok(Run {
        out: lines.join("\n"),
        code: refcore.code,
    })
}

#[cfg(test)]
mod tests {
    use super::{
        CHANCE_CORPUS, CHANCE_LAWS, CHANCE_REFCORE, M7_CORPUS, M7_REFCORE, TARGET, expected,
        text_lines,
    };
    use crate::corpus::{Run, records, refcore_runs};
    use crate::held::{HELD, rows};
    use std::collections::{BTreeMap, BTreeSet};

    /// refcore ran and answered every record of the corpus: seventeen families, seven texts each.
    #[test]
    fn refcore_answers_every_record_of_the_m7_corpus() {
        let runs = refcore_runs(M7_REFCORE).expect("refcore's runs read");
        let mut families: BTreeMap<String, usize> = BTreeMap::new();
        for r in records(M7_CORPUS).expect("the corpus reads") {
            assert_eq!(r.law, "courses", "{}", r.case);
            let run = runs
                .get(&(r.case.clone(), r.variant.clone()))
                .expect("refcore ran every record");
            assert!(
                run.out.starts_with("q1: "),
                "{}: not answered: {}",
                r.case,
                run.out
            );
            let (family, _) = r.case.rsplit_once('-').expect("a family and a number");
            let of = families.entry(family.to_owned()).or_insert(0);
            *of = of.checked_add(1).expect("a small count");
        }
        assert_eq!(families.len(), 17, "{families:?}");
        assert!(families.values().all(|n| *n == 7), "{families:?}");
    }

    /// refcore ran every record of the laws on a path and refused none, and each law has its texts.
    #[test]
    fn refcore_answers_every_record_of_the_m7_chance_corpus() {
        let runs = refcore_runs(CHANCE_REFCORE).expect("refcore's runs read");
        let mut laws: BTreeMap<String, usize> = BTreeMap::new();
        for r in records(CHANCE_CORPUS).expect("the corpus reads") {
            let run = runs
                .get(&(r.case.clone(), r.variant.clone()))
                .expect("refcore ran every record");
            assert!(
                run.code == 0 && !run.out.contains("refused: "),
                "{}: not answered: {}",
                r.case,
                run.out
            );
            let of = laws.entry(r.law.clone()).or_insert(0);
            *of = of.checked_add(1).expect("a small count");
        }
        let stated: BTreeMap<String, usize> = CHANCE_LAWS
            .iter()
            .map(|(law, n)| ((*law).to_owned(), *n))
            .collect();
        assert_eq!(laws, stated, "each law has the texts PROPERTIES.md states");
    }

    /// Each line of `m7.text` replaces one of refcore's, and the held cases are its cases.
    #[test]
    fn the_m7_text_lines_are_the_held_cases() {
        let runs = refcore_runs(M7_REFCORE).expect("refcore's runs read");
        let stated = text_lines().expect("m7.text reads");
        for (case, _, ours) in &stated {
            let refcore = runs
                .get(&((*case).to_owned(), "text".to_owned()))
                .expect("a case of the corpus");
            let text = expected(case, refcore).expect("refcore prints the line");
            assert!(
                text.out.lines().any(|l| l == *ours),
                "{case}: the text's line"
            );
            assert_ne!(&text, refcore, "{case}: the text's line is refcore's");
        }
        let held: BTreeSet<String> = rows(HELD)
            .expect("held.tsv reads")
            .into_iter()
            .filter(|h| h.target == TARGET)
            .map(|h| h.id)
            .collect();
        let cases: BTreeSet<String> = stated.iter().map(|(c, _, _)| (*c).to_owned()).collect();
        assert_eq!(held, cases, "held.tsv's cases of {TARGET} and m7.text's");
    }

    /// A case with no line of its own is refcore's run, and a line refcore stops printing is
    /// reported.
    #[test]
    fn an_m7_text_line_that_no_longer_applies_is_an_error() {
        let run = Run {
            out: "q1: 1\n".to_owned(),
            code: 0,
        };
        assert_eq!(
            expected("courses-twice-00", &run),
            Ok(run.clone()),
            "a case that isn't held keeps refcore's lines"
        );
        let said = expected("courses-dates-05", &run).expect_err("the line is gone");
        assert!(said.contains("no longer prints"), "{said}");
    }
}
