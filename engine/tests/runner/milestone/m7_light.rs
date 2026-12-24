//! Milestone M7's slow check on the engine (issue #289; `MILESTONE-M7.md` row 1): LH-17's light
//! Monte Carlo twin, one of BUILD-ORDER § M7's 21 checks, run ask by ask and joined, refcore's
//! whole output in `m7/vectors.refcore`, the engine's held to it byte for byte. A target of its
//! own because it is slow, so the marker keeps it to the release run (`release_only`).

#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::thread;
    use tally_runner::corpus::{Run, netstrings};
    use tally_runner::engine::run_args;
    use tally_runner::held::is_held;
    use tally_runner::kernel::{difference, vectors};
    use tally_runner::m7::VECTORS;

    /// The one check of this target, `m7/vectors.tsv`'s group `light-asks`.
    const LH17: &str = "I:light/LH-17-mc-light";

    /// How many of its asks run at once.
    const AT_ONCE: usize = 4;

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

    /// LH-17's light twin, its 21 asks each run alone and joined: exponential and normal draws,
    /// a sample pinned by value and by uniform, one path replayed, and `check` on estimates over
    /// 100 and 256 paths. The joined output is refcore's byte for byte, which `m7/vectors.py`
    /// stores the same way: the twin prints no warning, the one thing a run writes once for all
    /// its asks. For G4.
    #[test]
    fn m7_light_lh17_by_ask() {
        let all = vectors(VECTORS).expect("m7/vectors.refcore reads");
        let mine: Vec<_> = all.iter().filter(|v| v.group == "light-asks").collect();
        let [v] = mine.as_slice() else {
            panic!("light-asks holds {LH17} alone, not {} vectors", mine.len());
        };
        assert_eq!(v.id, LH17, "the group light-asks is the light twin");
        if is_held("m7_light", LH17) {
            return;
        }
        let table = netstrings(&v.files).expect("the file table reads");
        let [_, text] = table.as_slice() else {
            panic!("{LH17} is one file, not {} netstrings", table.len());
        };
        let asks = asks_of(std::str::from_utf8(text).expect("the text is UTF-8"));
        assert_eq!(asks.len(), 21, "{LH17}'s asks: {asks:?}");
        let joined = run_by_ask(&v.args, &v.files, &asks);
        assert_eq!(
            difference(&v.refcore, &joined),
            None,
            "{LH17}'s asks, joined, differ from refcore's joined output"
        );
    }
}
