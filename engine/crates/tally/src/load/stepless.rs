//! Load's check of a read that needs `to u` by its def's rules, made only where no text of the run replaces them.
//! Spec: L §5.16 (`to u` where a function is transcendental; a pin that changes a
//! distribution), §5.11 (`as if`, givens, `replace rule`), §6.1 (a member's def named by its
//! path), §6.4 (a scenario's versions), §8.4 (`LOAD-TO`, and the run's `RUN-DOMAIN … needs to
//! u`); #268 item 17, by the M6 run's pick P33.
//! Twin: none: refcore meets each of these reads at run.
//! Invariants: the names are gathered from the lines of every file of the run before any of
//! them loads, so each world's load and each member's sees the same ones; a name counts only
//! where the line replaces what it names; nothing here follows a read.

use super::exact::{Under, under_to};
use super::joint::SEP;
use super::random::rules_need_to;
use crate::model::Reality;
use crate::syntax::{DistFnKind, Line, Stop, Tok};
use std::collections::BTreeSet;

/// The names `lines` replace the value or the rules of: each pin's target, in a `with` or an
/// `as if`, each `given` row's and each `replace rule`'s def. A name written by its path,
/// `a.odds`, is the one the merge gives a member's def. L §5.11, §6.1.
pub(super) fn replaced_names(lines: &[Line]) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for line in lines {
        for at in 0..line.toks.len() {
            out.extend(line.toks.get(at..).and_then(replaced_at));
        }
    }
    out
}

/// The name replaced by what `toks` start with, if anything. L §2.3 (`pin`, `vitem`).
fn replaced_at(toks: &[Tok]) -> Option<String> {
    let [first, rest @ ..] = toks else {
        return None;
    };
    match first.text.as_str() {
        "replace" => {
            let [rule, target @ ..] = rest else {
                return None;
            };
            let (name, _) = path(target)?;
            let (def, _) = name.rsplit_once(SEP)?;
            (rule.text == "rule").then(|| def.to_owned())
        }
        "with" | "{" | "," | "sample" | "given" => assigned(rest),
        _ => None,
    }
}

/// The name of a pin's or a row's target, `ID ["." ID] ["[" keys "]"] {"." FIELD}` before its
/// `=`; none when `toks` don't start with one. L §2.3 (`pref`).
fn assigned(toks: &[Tok]) -> Option<String> {
    let (name, mut rest) = path(toks)?;
    if rest.first()?.text == "[" {
        let mut open = 0_usize;
        while let [tok, after @ ..] = rest {
            rest = after;
            open = match tok.text.as_str() {
                "[" => open.checked_add(1)?,
                "]" => open.checked_sub(1)?,
                _ => open,
            };
            if open == 0 {
                break;
            }
        }
        while let [dot, _, after @ ..] = rest
            && dot.text == "."
        {
            rest = after;
        }
    }
    (rest.first()?.text == "=").then_some(name)
}

/// The names joined by dots that `toks` start with, as the merge joins them, and what follows
/// them.
fn path(toks: &[Tok]) -> Option<(String, &[Tok])> {
    let (first, mut rest) = toks.split_first()?;
    let mut name = first.text.clone();
    while let [dot, part, after @ ..] = rest
        && dot.text == "."
    {
        name.push(SEP);
        name.push_str(&part.text);
        rest = after;
    }
    Some((name, rest))
}

/// The names of `names` that are member `alias`'s, as its own files write them. L §6.1.
pub(super) fn names_in_member(names: &BTreeSet<String>, alias: &str) -> BTreeSet<String> {
    let split = names.iter().filter_map(|name| name.split_once(SEP));
    let of_member = split.filter(|(owner, _)| *owner == alias);
    of_member.map(|(_, own)| own.to_owned()).collect()
}

/// Member `alias`'s own `names`, as the merge writes them. L §6.1.
pub(super) fn names_of_member(names: &BTreeSet<String>, alias: &str) -> BTreeSet<String> {
    names
        .iter()
        .map(|name| format!("{alias}{SEP}{name}"))
        .collect()
}

/// `LOAD-TO` for `word`, a read of def `def`'s distribution by `function`, unless it stands
/// under `to u`, the def's rules don't all name a family that needs one, or a text of the run
/// replaces them: then the run decides, where the value is known. L §5.16, §8.4; pick P33.
///
/// # Errors
///
/// `LOAD-TO <word> needs to u`.
pub(super) fn check_to(
    m: &Reality,
    def: &str,
    function: DistFnKind,
    (word, under): (&str, Under),
) -> Result<(), Stop> {
    if m.replaced.contains(def) || !rules_need_to(m, def, function) {
        return Ok(());
    }
    under_to(under, word)
}

#[cfg(test)]
mod tests {
    use super::replaced_names;
    use crate::api::{Asks, Files, Given, Pin, Request, Source, run};
    use crate::base::Refusal;
    use crate::load::{Loaded, load_run, split_files};
    use crate::syntax::{Stop, printed_hash, split_lines};
    use std::collections::BTreeMap;

    /// A def whose rule needs `to u`, one beside it, and a fact that needs none.
    const MODEL: &str = r#"model m
  tally 2
  on 2026-06-30
  start 2026-01-01
  end 2027-12-31

source s "invented"

input h: num
input n: num
input alt: dist

def odds: dist = normal(h, h) to 1e-3 at reader
def other: dist = normal(h, h) to 1e-3 at reader
"#;

    const ROWS: &str = r#"
version v
  cite s
  governs always
  known 2026-01-01
  h = 0.5 "s"
  n = 3 "s"
  alt = binomial(3, 0.5) "s"
"#;

    const PLAIN: &str = "LOAD-TO cdf needs to u";
    const RISK: &str = "def risk: num = cdf(odds, h) at reader\n";
    const FAMILY: &str = "  replace rule odds.base = binomial(n, h)";

    /// A scenario over `over` whose version holds `row`, with `lines` after it.
    fn scenario(id: &str, over: &str, row: &str, lines: &str) -> (String, String) {
        let text = format!(
            "scenario {id} over {over}\n  tally 2\n  from 2026-03-01\n\nversion ver_{id}\n  cite s\n  governs 2026-03-01..\n  known 2026-03-01\n{row}\n\n{lines}\n"
        );
        (format!("{id}.tally"), text)
    }

    /// `text` with a law date on each ask: a scenario's rows are law-dated, so what reads them
    /// is `at reader`.
    fn dated(text: &str) -> String {
        let mut out = String::new();
        for line in text.lines() {
            out.push_str(line);
            if line.starts_with("ask ") {
                out.push_str(" law 2026-06-30");
            }
            out.push('\n');
        }
        out
    }

    /// What loading `files` says: `loads`, or its refusal or the first scenario's, without its
    /// line.
    fn loading(files: &[(String, String)]) -> String {
        let sources = files.iter().map(|(path, text)| Source {
            path: path.clone(),
            text: text.clone(),
        });
        let said = |refusal: &Refusal| {
            let whole = refusal.text();
            whole
                .split(" (")
                .next()
                .map_or(whole.clone(), str::to_owned)
        };
        let split = split_files(sources.collect()).expect("files");
        let how = crate::eval::How::FENCES;
        match load_run(&split, &BTreeMap::new(), Pin::Bytes, how) {
            Err(Stop::Refused(refusal)) => said(&refusal),
            Ok(Loaded::Worlds(worlds)) => worlds
                .refused
                .iter()
                .next()
                .map_or("loads".to_owned(), |(id, why)| {
                    format!("{id}: {}", said(why))
                }),
            Ok(Loaded::One(_)) => "loads".to_owned(),
            Err(other) => format!("{other:?}"),
        }
    }

    /// What loading the model with `lines` and the scenarios says.
    fn outcome(lines: &str, scenarios: &[(String, String)]) -> String {
        let base = format!("{MODEL}{lines}\n{ROWS}");
        let base = if scenarios.is_empty() {
            base.replace(" at reader", "")
        } else {
            dated(&base)
        };
        let mut files = vec![("m.tally".to_owned(), base)];
        files.extend(
            scenarios
                .iter()
                .map(|(path, text)| (path.clone(), dated(text))),
        );
        loading(&files)
    }

    fn all(cases: &[(&str, &str)]) {
        for (lines, want) in cases {
            assert_eq!(outcome(lines, &[]), *want, "{lines}");
        }
    }

    #[test]
    fn a_name_counts_only_where_the_line_replaces_it() {
        // L §2.3 (`pin`, `vitem`); a member's def as the merge writes it (L §6.1)
        for (line, want) in [
            ("ask q: h with odds = alt", "odds"),
            ("ask q: h with law 2026-01-01, odds[k, *] = alt", "odds"),
            ("ask q: h with sample odds = h", "odds"),
            ("ask q: h with a.odds = a.alt", "a\u{b7}odds"),
            ("ask q: h with a.odds[konto[ana], 2] = alt", "a\u{b7}odds"),
            ("ask q: h with rec[k].part.sub = 2", "rec"),
            (
                "def d: num = (h as if {odds = alt, other = alt}) + h",
                "odds other",
            ),
            (
                "ask q: h as if {odds = cdf(alt, h), other = alt}",
                "odds other",
            ),
            ("  given odds[k] = alt \"s\"", "odds"),
            ("  replace rule odds.base = alt", "odds"),
            ("  replace rule a.odds.b beats c = alt", "a\u{b7}odds"),
            // read, stated or declared, never replaced
            ("ask q: cdf(odds, h) == share(odds > h)", ""),
            ("ask q: f(h, odds[k]) with other = alt", "other"),
            ("ask q: f(h, odds) as if {scenario sa}", ""),
            ("  replace odds = alt \"s\"", ""),
            ("  odds = alt \"s\"", ""),
            ("  rule base = odds", ""),
            ("def odds: dist = normal(h, h) to 1e-3", ""),
        ] {
            let lines = split_lines(line, "m.tally").expect("tokens");
            let names: Vec<String> = replaced_names(&lines).into_iter().collect();
            assert_eq!(names.join(" "), want, "{line}");
        }
    }

    #[test]
    fn a_text_that_replaces_the_def_leaves_every_read_of_it_to_the_run() {
        // L §5.16, pick P33
        all(&[
            ("ask q: cdf(odds, h)", PLAIN),
            ("ask q: share(odds > h)", "LOAD-TO share needs to u"),
            ("ask q: pdf(odds, h) orient lower", "LOAD-TO pdf needs to u"),
            ("ask q: cdf(odds, h) with odds = alt", "loads"),
            ("ask q: share(odds > h) with odds = alt", "loads"),
            ("ask q: cdf(odds, h) as if {odds = alt}", "loads"),
            ("ask q: share(odds > h) as if {odds = alt}", "loads"),
            (
                "ask q: cdf(odds, h) as if {odds = normal(n, h) to 1e-3}",
                "loads",
            ),
            ("ask q: cdf(odds, h) with sample odds = h", "loads"),
            ("ask q: share(odds > h) with sample odds = h", "loads"),
            // a pin of another def, of a parameter, of the law date
            ("ask q: cdf(odds, h) with other = alt", PLAIN),
            ("ask q: cdf(odds, h) as if {other = alt}", PLAIN),
            ("ask q: cdf(odds, h) as if {h = n}", PLAIN),
            ("ask q: cdf(odds, h) as if {law 2026-02-01}", PLAIN),
            // a pin that doesn't reach the read: the run refuses that ask alone
            ("ask q: (h as if {odds = alt}) + cdf(odds, h)", "loads"),
            ("ask q: h as if {h = cdf(odds, h), odds = alt}", "loads"),
            (
                "ask q: cdf(odds, h) with odds = alt\nask q2: cdf(odds, h)",
                "loads",
            ),
        ]);
    }

    #[test]
    fn a_def_that_reads_it_is_judged_as_an_ask_is() {
        for (lines, want) in [
            ("ask q: risk", PLAIN),
            ("ask q: risk as if {other = alt}", PLAIN),
            ("ask q: h with odds = alt", "loads"),
            ("ask q: risk + (h as if {odds = alt})", "loads"),
            ("ask q: risk with odds = alt", "loads"),
            (
                "def low: num = risk as if {odds = alt} at reader\nask q: low",
                "loads",
            ),
        ] {
            assert_eq!(outcome(&format!("{RISK}{lines}"), &[]), want, "{lines}");
        }
    }

    #[test]
    fn a_pinned_distribution_makes_no_reader_random() {
        // the pin's value is the distribution itself (L §5.16), typed and refused as a row's
        all(&[
            (
                "def low: num = cdf(odds, h) as if {odds = alt} at reader\nask q: low",
                "loads",
            ),
            (
                "ask q: cdf(odds, h) with odds = normal(h, h)",
                "LOAD-TO continuous distribution normal needs to u",
            ),
        ]);
    }

    #[test]
    fn a_scenarios_rule_or_given_leaves_the_read_to_the_run_in_every_world() {
        // L §6.4, §5.11 steps 1 and 2; the fix review's B1 and B2
        let given = "  given odds = binomial(4, 0.5) \"s\"";
        let reads = [
            "ask q: cdf(odds, h) in sa",
            "ask q: cdf(odds, h) in sb",
            "ask q: cdf(odds, h)",
            "ask q: cdf(odds, h) as if {scenario sa}",
            "ask q: diff(cdf(odds, h)) in sa against m",
            "RISKask q: risk in sa",
            "RISKdef g: num = h at reader\nask q: g in sa",
        ];
        for (row, want) in [
            (FAMILY, "loads"),
            (given, "loads"),
            ("  replace n = 4 \"s\"", PLAIN),
        ] {
            for lines in reads {
                let text = lines.replace("RISK", RISK);
                let worlds = [
                    scenario("sa", "m", row, ""),
                    scenario("sb", "sa", "  replace h = 0.25 \"s\"", ""),
                ];
                assert_eq!(outcome(&text, &worlds), want, "{row}: {lines}");
            }
        }
        // the read reached by the scenario's own rule only
        let both = format!("  replace rule g.base = risk\n{FAMILY}");
        assert_eq!(
            outcome(
                &format!("{RISK}def g: num = h at reader\nask q: g in sa"),
                &[scenario("sa", "m", &both, "")]
            ),
            "loads",
            "B2"
        );
    }

    #[test]
    fn a_scenarios_own_file_counts_only_where_the_run_holds_it() {
        // the base loads without the scenario's asks and defs (L §6.4)
        let base = format!("{RISK}ask q: h");
        let row = "  replace n = 4 \"s\"";
        for (lines, want) in [
            ("ask z: risk in sa with odds = alt", "loads"),
            (
                "def low: num = risk as if {odds = alt} at reader\nask z: low in sa",
                "loads",
            ),
            ("ask z: risk in sa", PLAIN),
        ] {
            let own = [scenario("sa", "m", row, lines)];
            assert_eq!(outcome(&base, &own), want, "{lines}");
        }
        assert_eq!(outcome(&base, &[]), PLAIN, "the file isn't loaded");
    }

    #[test]
    fn a_pin_reaches_a_movement_by_any_read_of_the_walk() {
        // the fix review's B3: `modelled` and `residuals`
        let decls = r"unit PLN: currency minor 0.01
input lo: money PLN
input hi: money PLN
place konto: accounts PLN lives 2026-01-01..
place work: outside lives 1900-01-01..
move pay[m in months]: transfers
  on start_of(m)
  at start_of(m)
  leg cash from work to konto amount (if cdf(odds, h) > h then lo else hi)
";
        let opening = "\nversion o\n  cite s\n  governs always\n  known 2026-01-01\n  lo = 1.00 PLN \"s\"\n  hi = 2.00 PLN \"s\"\n  opening[konto] = 0.00 PLN at 2026-01-01 start \"own\"\n";
        for (ask, want) in [
            ("bal(konto, 2026-06-30) modelled with odds = alt", "loads"),
            ("residuals konto 2026-01..2026-03 with odds = alt", "loads"),
            ("bal(konto, 2026-06-30) modelled", PLAIN),
        ] {
            assert_eq!(
                outcome(&format!("{decls}ask q: {ask}\n{opening}"), &[]),
                want,
                "{ask}"
            );
        }
    }

    /// The header of a joint model `id` that uses each file of `uses`, by its alias.
    fn joint(id: &str, uses: &[(&str, &[(String, String)])], asks: &str) -> String {
        let lines: Vec<String> = uses
            .iter()
            .map(|(alias, files)| {
                let hash = printed_hash(files);
                format!("  use {alias} = \"{alias}\" sha256 \"{hash}\"\n")
            })
            .collect();
        format!(
            "model {id}\n  tally 2\n  on 2026-06-30\n  start 2026-01-01\n  end 2027-12-31\n{}\n{asks}\n",
            lines.concat()
        )
    }

    /// A member's files, its model `m1.tally` with `lines` and its scenario `sa` with `row`.
    fn member(lines: &str, row: &str) -> Vec<(String, String)> {
        let (path, text) = scenario("sa", "m", row, "");
        vec![
            (
                "m1.tally".to_owned(),
                dated(&format!("{MODEL}{lines}\n{ROWS}")),
            ),
            (path, dated(&text)),
        ]
    }

    /// `files`, each under the folder `at`.
    fn under(at: &str, files: &[(String, String)]) -> Vec<(String, String)> {
        files
            .iter()
            .map(|(path, text)| (format!("{at}/{path}"), text.clone()))
            .collect()
    }

    #[test]
    fn a_members_def_is_named_by_its_path_above_it_and_by_its_own_name_inside() {
        let row = "  replace n = 4 \"s\"";
        let refused = "member a: LOAD-TO cdf needs to u";
        for (asks, own, row_of_sa, want) in [
            ("ask q: a.h", "", row, refused),
            ("ask q: a.h with a.odds = a.alt", "", row, "loads"),
            ("ask q: a.h as if {a.odds = a.alt}", "", row, "loads"),
            // another member's def of the same name
            ("ask q: a.h with b.odds = a.alt", "", row, refused),
            ("ask q: a.h", "ask z: h with odds = alt", row, "loads"),
            // the fix review's B4: the member's own scenario
            ("ask q: a.h", "ask z: cdf(odds, h) in sa", FAMILY, "loads"),
            (
                "ask q: a.h",
                "ask z: cdf(odds, h) as if {scenario sa}",
                FAMILY,
                "loads",
            ),
        ] {
            let a = member(&format!("{RISK}{own}"), row_of_sa);
            let b = member("", row);
            let root = joint("j", &[("a", &a), ("b", &b)], &dated(asks));
            let mut files = vec![("j.tally".to_owned(), root)];
            files.extend(under("a", &a));
            files.extend(under("b", &b));
            assert_eq!(loading(&files), want, "{asks} / {own}");
        }
    }

    #[test]
    fn a_member_of_a_member_is_named_by_the_model_that_uses_it() {
        let row = "  replace n = 4 \"s\"";
        for (asks, want) in [
            ("ask z: b.h", "member a.b: LOAD-TO cdf needs to u"),
            ("ask z: b.h with b.odds = b.alt", "loads"),
        ] {
            let b = member(RISK, row);
            let inner = joint("inner", &[("b", &b)], &dated(asks));
            let a = [("a".to_owned(), inner)];
            let root = joint("j", &[("a", &a)], &dated("ask q: a.b.h"));
            let mut files = vec![("j.tally".to_owned(), root)];
            files.extend(a);
            files.extend(under("b", &b));
            assert_eq!(loading(&files), want, "{asks}");
        }
    }

    #[test]
    fn a_member_run_again_for_its_ask_keeps_the_names_of_the_whole_run() {
        // `a.z` names the member's scenario, so the member loads once more with all its files;
        // only the joint model names `odds`
        let a = member(&format!("{RISK}ask z: n in sa"), "  replace n = 4 \"s\"");
        let root = joint(
            "j",
            &[("a", &a)],
            &dated("ask q: a.risk with a.odds = a.alt"),
        );
        let mut files = vec![("j.tally".to_owned(), root)];
        files.extend(under("a", &a));
        let given = files.into_iter().map(|(path, text)| Given {
            path,
            bytes: Some(text.into_bytes()),
        });
        let mut given = Files::new(given.collect());
        given.pin = Pin::Bytes;
        let request = Request::new(Asks::Named(vec!["a.z".to_owned()]));
        let answer = run(given, &request).expect("built");
        assert_eq!(
            answer.lines().first().map(String::as_str),
            Some("a.z: 4"),
            "{:?}",
            answer.lines()
        );
    }

    #[test]
    fn a_query_with_no_closed_form_is_refused_as_such_first() {
        // the def's refusal is the text's, whatever the ask before it wants (the review's N3);
        // in an ask the same query goes by its courses (L §5.16)
        let query = "share(odds + other > h)";
        let def = format!("ask q: cdf(odds, h)\ndef both: num = {query} at reader");
        let said = outcome(&def, &[]);
        assert!(said.starts_with("LOAD-ASKONLY share"), "{said}");
        assert_eq!(outcome(&format!("ask q: {query}"), &[]), "loads", "an ask");
    }
}
