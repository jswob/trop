//! Milestone M6's slow checks on the engine (issue #267; `MILESTONE-M6.md` row 1): 24 of the
//! 36 checks of BUILD-ORDER § M6's "Green (36)", LH-15's light twin whole, LH-16's in 22 asks
//! and LH-10 run ask by ask, each refcore's whole output in `m6/vectors.refcore`, the engine's
//! held to it byte for byte. A target of its own because it is slow (each of LH-16's asks loads
//! the model afresh; LH-10 takes over a minute of CPU), so the marker keeps it to the release
//! run. One test per group (`light-…` in `m6/vectors.tsv`); every failure of a group is
//! collected before it fails.

#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::thread;
    use tally_runner::corpus::{Run, netstrings};
    use tally_runner::engine::run_args;
    use tally_runner::held::is_held;
    use tally_runner::kernel::{difference, vectors};
    use tally_runner::m6::VECTORS;

    /// The groups this target tests, one `#[test]` each.
    const GROUPS: [&str; 3] = ["light-green", "light-to", "light-asks"];

    /// How many of LH-10's asks run at once; each holds less than 100 MB.
    const AT_ONCE: usize = 4;

    /// Runs every vector of `group` on the engine and holds it to refcore's run.
    fn group_holds(group: &str) {
        let all = vectors(VECTORS).expect("m6/vectors.refcore reads");
        let mine: Vec<_> = all.iter().filter(|v| v.group == group).collect();
        assert!(!mine.is_empty(), "the group {group} has vectors");
        let failed: Vec<String> = mine
            .iter()
            .filter(|v| !is_held("m6_light", &v.id))
            .filter_map(|v| {
                difference(&v.refcore, &run_args(&v.args, &v.files))
                    .map(|d| format!("{}: {d}", v.id))
            })
            .collect();
        assert!(
            failed.is_empty(),
            "{} of {} vectors of {group} differ from refcore:\n{}",
            failed.len(),
            mine.len(),
            failed.join("\n")
        );
    }

    /// The names of a text's asks, in the order written, which is the order a run prints them.
    fn asks_of(text: &str) -> Vec<String> {
        text.lines()
            .filter_map(|l| l.strip_prefix("ask ")?.split_once(':'))
            .map(|(name, _)| name.to_owned())
            .collect()
    }

    /// Runs `args` once per ask, `AT_ONCE` at a time, and joins the outputs in the asks' order;
    /// the code is the highest of theirs.
    fn run_by_ask(args: &[String], files: &[u8], asks: &[String]) -> Run {
        let next = AtomicUsize::new(0);
        let runs = Mutex::new(BTreeMap::new());
        thread::scope(|s| {
            for _ in 0..AT_ONCE {
                s.spawn(|| {
                    loop {
                        let at = next.fetch_add(1, Ordering::Relaxed);
                        let Some(ask) = asks.get(at) else { break };
                        let mut one = args.to_vec();
                        one.extend(["--ask".to_owned(), ask.clone()]);
                        let run = run_args(&one, files);
                        runs.lock().expect("no run panicked").insert(at, run);
                    }
                });
            }
        });
        let runs = runs.into_inner().expect("no run panicked");
        assert_eq!(runs.len(), asks.len(), "each ask ran");
        Run {
            out: runs.values().map(|r| r.out.as_str()).collect(),
            code: runs.values().map(|r| r.code).max().unwrap_or_default(),
        }
    }

    #[test]
    fn m6_light_every_group_is_tested() {
        let named: BTreeSet<String> = vectors(VECTORS)
            .expect("m6/vectors.refcore reads")
            .into_iter()
            .map(|v| v.group)
            .filter(|g| g.starts_with("light-"))
            .collect();
        let tested: BTreeSet<String> = GROUPS.iter().map(|g| (*g).to_owned()).collect();
        assert_eq!(
            named, tested,
            "each light- group of m6/vectors.tsv has its test here"
        );
    }

    /// LH-16's light twin, the 21 asks the engine answered before M6. It keeps them so.
    #[test]
    fn m6_light_green() {
        group_holds("light-green");
    }

    /// LH-15's light twin (`pow(1 + post_rate, 1/12) to 1e-15`) and LH-16's `t6a_sd`
    /// (`sqrt(…) to 1e-12`): the roots of L §7.3. Stopped "not implemented" today.
    #[test]
    fn m6_light_to() {
        group_holds("light-to");
    }

    /// LH-10, its 38 asks each run alone and joined (pick P22, #267): `pow(…) to 1e-12` in a sum
    /// under an ask's `solve` (L §7.3, §5.18), and long exact fractions, which take the time.
    /// One run of the whole text could reach the runner's time limit on a busy machine. The
    /// joined output is refcore's whole output byte for byte: LH-10 prints no warning, the one
    /// thing a run writes once for all its asks.
    #[test]
    fn m6_light_lh10_by_ask() {
        let all = vectors(VECTORS).expect("m6/vectors.refcore reads");
        let mine: Vec<_> = all.iter().filter(|v| v.group == "light-asks").collect();
        let [v] = mine.as_slice() else {
            panic!("light-asks holds LH-10 alone, not {} vectors", mine.len());
        };
        let table = netstrings(&v.files).expect("the file table reads");
        let [_, text] = table.as_slice() else {
            panic!("LH-10 is one file, not {} netstrings", table.len());
        };
        let asks = asks_of(std::str::from_utf8(text).expect("LH-10 is UTF-8"));
        assert_eq!(asks.len(), 38, "LH-10's asks: {asks:?}");
        let joined = run_by_ask(&v.args, &v.files, &asks);
        assert_eq!(
            difference(&v.refcore, &joined),
            None,
            "LH-10's asks, joined, differ from refcore's whole output"
        );
    }
}
