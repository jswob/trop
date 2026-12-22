//! B2, one `where` test read again and again (M4p, issue #270): its instruction count on
//! Linux CI (D4-2, BUILDER §13.3).
//! Spec: P §3.4 (an input's read kept beside a def's), P §8.4; L §5.11 (`count … where`),
//! L §4.6 (the `held:` lines).
//! Twin: none, an instrument (R-91).
//! Invariants: the hard limit comes from `engine/tools/perf limits b2_where_test`, never from
//! this file; the file and the request are built before the count starts, and the teardown,
//! outside the count, checks every printed line, so a fast wrong answer fails the run.
//!
//! Each day from 2026 to 2029 counts the pairs of a client and a month whose fee is owed that
//! day: 140 256 tests over 96 pairs, each at most one input read and two def reads, nearly all
//! met before. So the count is the price of a kept read and of the test around it, which the
//! counters don't see (`def_misses` and `days_stepped` stay as they are when a hit gets
//! dearer). The text is the performance study's micro model R at 2029.

use std::hint::black_box;

use gungraun::prelude::*;
use tally::{Answer, Asks, Files, Given, How, NotImplemented, Request, run_with_how};

/// The reality and its one ask, `t`.
const REALITY: &str = "\
model micro
  tally 2
  on 2026-01-01
  start 2026-01-01
  end 2029-12-31
  note \"the performance study's micro model, invented values\"

source fixture \"invented for a measurement\"

unit PLN: currency minor 0.01

index client = [a, b]

index day = day 2026-01-01..2029-12-31

index month = month 2026-01..2029-12

input fee[c in client, m in month]: money PLN

input t10: int

input t25: int

version facts
  cite fixture
  governs always
  known 2025-12-31
  t10 = 10
  t25 = 25
  fee[a] = 100 governs 2026-01..
  fee[b] = 30 governs 2026-01..

def pd[c in client, m in month]: date = add_days(end_of(m), t10) at start_of(m)

def vd[m in month]: date = add_days(end_of(m), t25) at start_of(m)

def owed[d in day]: int = count(c in client, m in month where fee[c, m] > 0 and pd[c, m] <= d and vd[m] > d) at start_of(d)

ask t: sum(owed[d] for d in day)
";

/// The run's one file, no file table, a `use` pin from the canonical text, and the request
/// for its ask.
fn setup() -> (Files, Request) {
    let files = Files::new(vec![Given {
        path: "R-2029.tally".to_owned(),
        bytes: Some(REALITY.as_bytes().to_vec()),
    }]);
    let asked = Request::new(Asks::Named(vec!["t".to_owned()]));
    (files, asked)
}

/// The lines the run prints: 47 months a client owe for 15 days each (1 410), a `held:` line
/// for each fee read past the cut, then the cut.
fn known() -> Vec<String> {
    let mut lines = vec!["t: 1 410".to_owned()];
    for (client, fee) in [("a", "100.00"), ("b", "30.00")] {
        for year in 2026..=2029 {
            for month in 1..=12 {
                // January 2026 begins on the cut's own day, so it isn't held
                if (year, month) != (2026, 1) {
                    lines.push(format!(
                        "  held: fee[{client}, {year}-{month:02}] = {fee} PLN (facts), \
                         read for {year}-{month:02}"
                    ));
                }
            }
        }
    }
    lines.push("  cut 2026-01-01".to_owned());
    lines
}

fn check(answer: Result<Answer, NotImplemented>) {
    assert!(
        answer.as_ref().is_ok_and(|a| a.lines() == known().as_slice()),
        "B2: a fast wrong answer fails"
    );
}

#[library_benchmark(teardown = check)]
#[bench::count(setup())]
fn b2_where_test(input: (Files, Request)) -> Result<Answer, NotImplemented> {
    let (files, asked) = black_box(input);
    // every fence on, the event walk's days
    run_with_how(files, &asked, black_box(How::FENCES))
}

library_benchmark_group!(name = micro, benchmarks = b2_where_test);

main!(library_benchmark_groups = micro);
