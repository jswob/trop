//! The builder's memo tests: cells shared by law date class answer as refcore does where spans, holes, `held` and rules turn on the day.
//! Spec: E §3.2 (the law date is a class; every law date inside one gives the same value);
//! P §3.3 (a trimming changes no printed byte; its check runs a case with it on and off);
//! L §4.6 (the read rule's spans; the gap's question names the day), §8.2 (`held` names the
//! day read for), §5.11 (`RUN-NO-RULE` names the law date; a rule version in force by its
//! version's span), §5.9 (a band's tables by their spans); P §3.4 (an input's read is kept,
//! and gives each reader what a fresh read gives).
//! Twin: engine/tools/refcore/evaluate.py (`def_cell`, its memo keyed by the exact law date);
//! each expected line is refcore's run of the same text (`python3 -m refcore run`).
//! Invariants: reads no test, vector or answer key (R-93); the text is written here; the same
//! lines under `Memo::Classes` and `Memo::Exact`.

#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    use tally::eval::Memo;
    use tally::{Answer, Asks, Files, Given, How, Request, run_with_how};

    /// Defs read `at reader` from six law dates: two before any row (a hole naming its day),
    /// two in 2026 (one class), two in 2027, past the ask's cut (`held` naming the day, a rule
    /// version and a band table of 2027, `RUN-NO-RULE` naming the day).
    const REALITY: &str = r#"model memo
  tally 2
  on 2026-06-30
  start 2026-01-01
  end 2027-12-31

source card "a card"

unit PLN: currency minor 0.01

index k = int 1..6

input fee: money PLN

input mode: int

input when_of[i in k]: date

band tax(v: money PLN): money PLN

def base: money PLN at reader
  rule base = fee

def chain[i in k]: money PLN at reader
  rule first = base when i == 1
  rule later = chain[i - 1] + base when i > 1

def flag: int at reader
  rule on = 1 when mode == 1

def bonus: money PLN at reader
  rule plain = 0
  rule extra beats plain v v27 = fee

def taxed: money PLN = tax(chain[3]) at reader

def seen[i in k]: money PLN = chain[3] + bonus at when_of[i]

def flagged[i in k]: int = flag at when_of[i]

def taxed_at[i in k]: money PLN = taxed at when_of[i]

version v26
  cite card
  governs 2026
  known 2026-01-01
  fee = 10.00
  mode = 1
  tax: [0, inf) = round(v * 0.1, 0.01, half-up)

version v27
  cite card
  governs 2027..
  known 2026-01-01
  fee = 20.00
  mode = 2
  tax: [0, inf) = round(v * 0.2, 0.01, half-up)

version dates
  cite card
  governs always
  known 2026-01-01
  when_of[1] = 2025-06-01
  when_of[2] = 2025-07-01
  when_of[3] = 2026-03-01
  when_of[4] = 2026-09-01
  when_of[5] = 2027-03-01
  when_of[6] = 2027-06-01

ask s: seen[i] for i in [1, 2, 3, 4, 5, 6]

ask f: flagged[i] for i in [1, 2, 3, 4, 5, 6]

ask t: taxed_at[i] for i in [1, 2, 3, 4, 5, 6]
"#;

    /// refcore's lines for the text.
    const LINES: [&str; 44] = [
        "f (i = 1): ?\"mode: no value at 2025-06-01\" (mode)",
        "  cut 2026-06-30",
        "f (i = 2): ?\"mode: no value at 2025-07-01\" (mode)",
        "  cut 2026-06-30",
        "f (i = 3): 1",
        "  cut 2026-06-30",
        "f (i = 4): 1",
        "  cut 2026-06-30",
        "f (i = 5): refused: RUN-NO-RULE no rule applies to flag on 2027-03-01",
        "  held: mode = 2 (v27), read for 2027-03-01",
        "  cut 2026-06-30",
        "f (i = 6): refused: RUN-NO-RULE no rule applies to flag on 2027-06-01",
        "  held: mode = 2 (v27), read for 2027-06-01",
        "  cut 2026-06-30",
        "s (i = 1): ?\"fee: no value at 2025-06-01\" (fee)",
        "  cut 2026-06-30",
        "s (i = 2): ?\"fee: no value at 2025-07-01\" (fee)",
        "  cut 2026-06-30",
        "s (i = 3): 30.00 PLN",
        "  cut 2026-06-30",
        "s (i = 4): 30.00 PLN",
        "  cut 2026-06-30",
        "s (i = 5): 80.00 PLN",
        "  held: fee = 20.00 PLN (v27), read for 2027-03-01",
        "  cut 2026-06-30",
        "s (i = 6): 80.00 PLN",
        "  held: fee = 20.00 PLN (v27), read for 2027-06-01",
        "  cut 2026-06-30",
        "t (i = 1): ?\"fee: no value at 2025-06-01\" (fee)",
        "  cut 2026-06-30",
        "t (i = 2): ?\"fee: no value at 2025-07-01\" (fee)",
        "  cut 2026-06-30",
        "t (i = 3): 3.00 PLN",
        "  cut 2026-06-30",
        "t (i = 4): 3.00 PLN",
        "  cut 2026-06-30",
        "t (i = 5): 12.00 PLN",
        "  held: fee = 20.00 PLN (v27), read for 2027-03-01",
        "  held: tax row [0, inf) (v27), read for 2027-03-01",
        "  cut 2026-06-30",
        "t (i = 6): 12.00 PLN",
        "  held: fee = 20.00 PLN (v27), read for 2027-06-01",
        "  held: tax row [0, inf) (v27), read for 2027-06-01",
        "  cut 2026-06-30",
    ];

    /// The answer to every ask of `text` with the memo keeping cells as `memo` says.
    fn text_answer(text: &str, memo: Memo) -> Answer {
        let given = vec![Given {
            path: "r.tally".to_owned(),
            bytes: Some(text.as_bytes().to_vec()),
        }];
        let how = How {
            memo,
            ..How::FENCES
        };
        run_with_how(Files::new(given), &Request::new(Asks::Every), how).expect("an answer")
    }

    /// [`REALITY`]'s answer with the memo keeping cells as `memo` says.
    fn answer(memo: Memo) -> Answer {
        text_answer(REALITY, memo)
    }

    #[test]
    fn cells_shared_by_law_date_class_answer_as_refcore() {
        assert_eq!(answer(Memo::Classes).lines(), LINES, "refcore's lines");
    }

    #[test]
    fn cells_kept_at_each_law_date_answer_as_refcore() {
        assert_eq!(answer(Memo::Exact).lines(), LINES, "the twin's lines");
    }

    /// A def's `at` that gives a window, across a span's end and inside one span, read once
    /// per law-date class under `Memo::Classes` and at every law date under `Memo::Exact`
    /// (L §4.4's cost line, §4.3; pick P33). A move's window `at` is a hole law date since
    /// tally 2.3 (S6), so only a def's reads a class.
    const WINDOWS: &str = r#"model memo_w
  tally 2
  on 2026-06-30
  start 2026-01-01
  end 2026-12-31

source card "a card"

unit PLN: currency minor 0.01

input fee: money PLN

input w: date

input v: date

def due: money PLN = fee at w

def flat: money PLN = fee at v

version early
  cite card
  governs ..2026-03-31
  known 2026-01-01
  fee = 10.00 PLN "a"

version late
  cite card
  governs 2026-04-01..
  known 2026-01-01
  fee = 20.00 PLN "b"

version dated
  cite card
  governs always
  known 2026-01-01
  w = window(2026-03-29, 2026-04-02) "c"
  v = window(2026-01-05, 2026-02-20) "c"

ask a: due

ask b1: due with w = 2026-03-31

ask b2: due with w = 2026-04-01

ask c: flat
"#;

    /// refcore's lines for [`WINDOWS`]: a hole names the unknown day it carries, `w`
    /// (tally 2.2 S-4); a pinned day of `w` reads one law-date class.
    const WINDOW_LINES: [&str; 11] = [
        "a: ?\"date within window(2026-03-29, 2026-04-02) not precise enough for the law date of due\" (due)",
        "  unknown day: w",
        "  cut 2026-06-30",
        "b1: 10.00 PLN",
        "  pinned: w = 2026-03-31",
        "  cut 2026-06-30",
        "b2: 20.00 PLN",
        "  pinned: w = 2026-04-01",
        "  cut 2026-06-30",
        "c: 10.00 PLN",
        "  cut 2026-06-30",
    ];

    /// [`WINDOWS`]' answer with the memo keeping cells as `memo` says.
    fn window_answer(memo: Memo) -> Answer {
        text_answer(WINDOWS, memo)
    }

    #[test]
    fn a_window_at_read_once_per_class_answers_as_refcore() {
        assert_eq!(
            window_answer(Memo::Classes).lines(),
            WINDOW_LINES,
            "refcore's lines"
        );
    }

    #[test]
    fn a_window_at_read_at_every_law_date_answers_as_refcore() {
        assert_eq!(
            window_answer(Memo::Exact).lines(),
            WINDOW_LINES,
            "the twin's lines"
        );
    }

    /// Reads of inputs met again, each hit what a fresh read gives (E §3.2, P §3.4): its law
    /// date class, `held`, `assumed`, a pin, a `wording` pin, an earlier cut, a hole's question,
    /// `missing` and the rows `inputs-of` lists.
    const READS: &str = r#"model reads
  tally 2
  on 2026-06-30
  start 2026-01-01
  end 2027-12-31

source card "a card"

unit PLN: currency minor 0.01

index k = int 1..3

index m = month 2026-06..2026-08

index who = [a, b]
  assumed "two people"

input fee: money PLN

input due[w in who, p in m]: money PLN

input cap: money PLN question "what is the cap?"

input odd: int

input when_of[i in k]: date

def x: money PLN = fee at reader

def y: money PLN = fee + fee at reader

def on1[i in k]: money PLN = x + y at when_of[i]

def owed[i in k]: int = count(w in who, p in m where due[w, p] > 0) + i at when_of[i]

def lacks[i in k]: int at when_of[i]
  rule plain = 0
  rule gap beats plain v old = 1 when missing(cap)

version old
  cite card
  governs 2026-01-01..
  known 2026-01-01
  fee = 10.00
  odd = 1
  due[a] = 3.00 governs 2026-02..
  due[b, 2026-08] = 0.00 assumed "a guess"

version new
  cite card
  governs 2026-05-02..
  known 2026-05-10
  replace fee = 20.00

version dates
  cite card
  governs always
  known 2026-01-01
  when_of[1] = 2026-05-01
  when_of[2] = 2026-06-30
  when_of[3] = 2026-07-01

ask class: on1[i] for i in [1, 2, 3]

ask by_day: x as if {law 2026-06-30}, y as if {law 2026-06-30}, y as if {law 2026-07-01} law 2026-05-01

ask cuts: fee, y as if {known 2026-05-09}, fee as if {known 2026-05-09}, y law 2026-06-01

ask pins: y, y as if {fee = 1.00 PLN}, fee as if {odd = 7}, y as if {odd = 7}, fee law 2026-06-01

ask wordings: y, y as if {wording 2026-05-01 for [fee]}, fee as if {wording 2026-05-01 for [fee]}, y law 2026-06-01

ask keyed: owed[i] for i in [1, 2, 3]

ask holes: cap, cap law 2026-06-01

ask each: due[a, 2026-08], due[b, 2026-08], due[b, 2026-07] for i in [1, 2, 3]

ask narrowed: x, y, y as if {law 2026-06-30} law 2026-05-01

ask gone: lacks[1], lacks[2]

ask listed: inputs-of on1[2]

ask rows: inputs-of owed[3]
"#;

    /// refcore's lines for [`READS`].
    const READ_LINES: [&str; 82] = [
        "by_day: (20.00 PLN, 40.00 PLN, 40.00 PLN)",
        "  pinned: law 2026-06-30",
        "  pinned: law 2026-07-01",
        "  held: fee = 20.00 PLN (new), read for 2026-07-01",
        "  law date 2026-05-01, cut 2026-06-30",
        "class (i = 1): 30.00 PLN",
        "  cut 2026-06-30",
        "class (i = 2): 60.00 PLN",
        "  cut 2026-06-30",
        "class (i = 3): 60.00 PLN",
        "  held: fee = 20.00 PLN (new), read for 2026-07-01",
        "  cut 2026-06-30",
        "cuts: (20.00 PLN, 20.00 PLN, 10.00 PLN, 40.00 PLN)",
        "  pinned: known 2026-05-09",
        "  law date 2026-06-01, cut 2026-06-30",
        "each (i = 1): (3.00 PLN, 0.00 PLN, ?\"due at b, 2026-07: no value for 2026-07\" (due[b, 2026-07]))",
        "  assumed: a guess (due[b, 2026-08])",
        "  assumed: who: two people",
        "  held: due[a, 2026-08] = 3.00 PLN (old), read for 2026-08",
        "  held: due[b, 2026-08] = 0.00 PLN (old), read for 2026-08",
        "  cut 2026-06-30",
        "each (i = 2): (3.00 PLN, 0.00 PLN, ?\"due at b, 2026-07: no value for 2026-07\" (due[b, 2026-07]))",
        "  assumed: a guess (due[b, 2026-08])",
        "  assumed: who: two people",
        "  held: due[a, 2026-08] = 3.00 PLN (old), read for 2026-08",
        "  held: due[b, 2026-08] = 0.00 PLN (old), read for 2026-08",
        "  cut 2026-06-30",
        "each (i = 3): (3.00 PLN, 0.00 PLN, ?\"due at b, 2026-07: no value for 2026-07\" (due[b, 2026-07]))",
        "  assumed: a guess (due[b, 2026-08])",
        "  assumed: who: two people",
        "  held: due[a, 2026-08] = 3.00 PLN (old), read for 2026-08",
        "  held: due[b, 2026-08] = 0.00 PLN (old), read for 2026-08",
        "  cut 2026-06-30",
        "gone: (1, 1)",
        "  missing record counted by old",
        "  cut 2026-06-30",
        "holes: (?\"what is the cap?\" (cap), ?\"what is the cap?\" (cap))",
        "  law date 2026-06-01, cut 2026-06-30",
        "keyed (i = 1): ?\"due at b, 2026-06: no value for 2026-06\" (due[b, 2026-06]) ?\"due at b, 2026-07: no value for 2026-07\" (due[b, 2026-07])",
        "  assumed: a guess (due[b, 2026-08])",
        "  assumed: who: two people",
        "  held: due[a, 2026-07] = 3.00 PLN (old), read for 2026-07",
        "  held: due[a, 2026-08] = 3.00 PLN (old), read for 2026-08",
        "  held: due[b, 2026-08] = 0.00 PLN (old), read for 2026-08",
        "  cut 2026-06-30",
        "keyed (i = 2): ?\"due at b, 2026-06: no value for 2026-06\" (due[b, 2026-06]) ?\"due at b, 2026-07: no value for 2026-07\" (due[b, 2026-07])",
        "  assumed: a guess (due[b, 2026-08])",
        "  assumed: who: two people",
        "  held: due[a, 2026-07] = 3.00 PLN (old), read for 2026-07",
        "  held: due[a, 2026-08] = 3.00 PLN (old), read for 2026-08",
        "  held: due[b, 2026-08] = 0.00 PLN (old), read for 2026-08",
        "  cut 2026-06-30",
        "keyed (i = 3): ?\"due at b, 2026-06: no value for 2026-06\" (due[b, 2026-06]) ?\"due at b, 2026-07: no value for 2026-07\" (due[b, 2026-07])",
        "  assumed: a guess (due[b, 2026-08])",
        "  assumed: who: two people",
        "  held: due[a, 2026-07] = 3.00 PLN (old), read for 2026-07",
        "  held: due[a, 2026-08] = 3.00 PLN (old), read for 2026-08",
        "  held: due[b, 2026-08] = 0.00 PLN (old), read for 2026-08",
        "  cut 2026-06-30",
        "listed:",
        "  dates:when_of[2] (source card \"a card\")",
        "  new:fee (source card \"a card\")",
        "  cut 2026-06-30",
        "narrowed: (10.00 PLN, 20.00 PLN, 40.00 PLN)",
        "  pinned: law 2026-06-30",
        "  law date 2026-05-01, cut 2026-06-30",
        "pins: (40.00 PLN, 2.00 PLN, 20.00 PLN, 40.00 PLN, 20.00 PLN)",
        "  pinned: fee = 1.00 PLN",
        "  law date 2026-06-01, cut 2026-06-30",
        "rows:",
        "  dates:when_of[3] (source card \"a card\")",
        "  old:due[a] (source card \"a card\")",
        "  old:due[b, 2026-08] (source card \"a card\")",
        "  assumed: a guess (due[b, 2026-08])",
        "  assumed: who: two people",
        "  held: due[a, 2026-07] = 3.00 PLN (old), read for 2026-07",
        "  held: due[a, 2026-08] = 3.00 PLN (old), read for 2026-08",
        "  held: due[b, 2026-08] = 0.00 PLN (old), read for 2026-08",
        "  cut 2026-06-30",
        "wordings: (40.00 PLN, 20.00 PLN, 10.00 PLN, 40.00 PLN)",
        "  pinned: wording 2026-05-01 for [fee]",
        "  law date 2026-06-01, cut 2026-06-30",
    ];

    #[test]
    fn a_read_met_again_answers_as_refcore() {
        for memo in [Memo::Classes, Memo::Exact] {
            assert_eq!(
                text_answer(READS, memo).lines(),
                READ_LINES,
                "refcore's lines, {memo:?}"
            );
        }
    }

    /// An input keyed by a stepped range of money, read at two keys that are equal: money, as
    /// the row states it, and a number of the same unit. Each names the range's member it
    /// equals, so they are one cell, whichever is read first (L §2.5, §4.6 step 1; P §3.3;
    /// tally 2.3.2, N280).
    const ALIKE: &str = r#"model f1
  tally 2
  on 2026-06-30
  start 2026-01-01
  end 2026-12-31

source s "invented"

unit PLN: currency minor 0.01

input lo: money PLN

input hi: money PLN

input stp: money PLN

input g[v in lo .. hi step stp]: int

input mon: money PLN

input nup: num PLN

version ver
  cite s
  governs always
  known 2026-01-01
  lo = 1.00 PLN
  hi = 2.00 PLN
  stp = 0.25 PLN
  g[1.25 PLN] = 125
  g = 7
  mon = 1.25 PLN
  nup = 1.25 PLN

ask q1: g[mon], g[mon], g[nup]

ask q2: g[nup], g[nup], g[mon]

ask q5: g[mon / 2 + mon / 2], g[mon], g[mon], g[mon / 2 + mon / 2]
"#;

    /// The lines of [`ALIKE`], refcore's once it reads a key by its value (N280).
    const ALIKE_LINES: [&str; 6] = [
        "q1: (125, 125, 125)",
        "  cut 2026-06-30",
        "q2: (125, 125, 125)",
        "  cut 2026-06-30",
        "q5: (125, 125, 125, 125)",
        "  cut 2026-06-30",
    ];

    #[test]
    fn a_read_at_a_money_and_at_its_number_is_one_cell() {
        for memo in [Memo::Classes, Memo::Exact] {
            assert_eq!(
                text_answer(ALIKE, memo).lines(),
                ALIKE_LINES,
                "one key, {memo:?}"
            );
        }
    }

    /// Asks whose law date is formed per tuple: one engine binds the tuples, and each is then
    /// answered by an engine of its own that meets the indexes in another order, `q1`'s `mo`
    /// before `slot` and `q2`'s `slot` before `mo`. A bound key is the same key to them all.
    const TUPLES: &str = r#"model tup
  tally 2
  on 2026-06-30
  start 2026-01-01
  end 2026-12-31

source s "invented"

index slot = [a, b]

index mo = month 2026-01..2026-02

input g[k in slot]: int

input im[m in mo]: int

version v
  cite s
  governs always
  known 2026-01-01
  g = 7
  im[2026-01] = 1
  im[2026-02] = 2

ask q1: sum(im[k] for k in mo), im[m] for y in slot, m in mo law end_of(m)

ask q2: sum(g[k] for k in slot), im[m] for m in mo law end_of(m)
"#;

    /// refcore's lines for [`TUPLES`].
    const TUPLE_LINES: [&str; 12] = [
        "q1 (y = a, m = 2026-01): (3, 1)",
        "  law date 2026-02-01, cut 2026-06-30",
        "q1 (y = a, m = 2026-02): (3, 2)",
        "  law date 2026-03-01, cut 2026-06-30",
        "q1 (y = b, m = 2026-01): (3, 1)",
        "  law date 2026-02-01, cut 2026-06-30",
        "q1 (y = b, m = 2026-02): (3, 2)",
        "  law date 2026-03-01, cut 2026-06-30",
        "q2 (m = 2026-01): (14, 1)",
        "  law date 2026-02-01, cut 2026-06-30",
        "q2 (m = 2026-02): (14, 2)",
        "  law date 2026-03-01, cut 2026-06-30",
    ];

    #[test]
    fn a_tuples_key_is_one_key_to_the_engine_that_answers_it() {
        for memo in [Memo::Classes, Memo::Exact] {
            assert_eq!(
                text_answer(TUPLES, memo).lines(),
                TUPLE_LINES,
                "refcore's lines, {memo:?}"
            );
        }
    }

    /// The `def_misses` count of a counted run's statistics line.
    #[cfg(feature = "counters")]
    fn misses(answer: &Answer) -> u64 {
        let line = answer.counters().line();
        let count = line
            .split(' ')
            .find_map(|part| part.strip_prefix("def_misses="))
            .expect("a def_misses count");
        count.parse().expect("a number")
    }

    #[cfg(feature = "counters")]
    #[test]
    fn a_class_computes_its_cells_once() {
        let shared = misses(&answer(Memo::Classes));
        let exact = misses(&answer(Memo::Exact));
        assert!(
            shared < exact,
            "{shared} misses shared, {exact} at each law date"
        );
    }
}
