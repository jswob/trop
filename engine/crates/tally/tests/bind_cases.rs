//! The builder's binding tests: a value an aggregate binds in place is gone after it, however the aggregate ends.
//! Spec: L §5.11 (aggregates, `any`, `all`, `first`, `last`; a def's keys), §2.5 (a name is one
//! thing in a scope), §8.1 (holes), §8.4 (`RUN-DOMAIN`), §5.18 (`for`), §6.4 (a scenario).
//! Twin: engine/tools/refcore/evaluate.py (`members`, `read_def`, which copy the scope); each
//! expected line is refcore's run of the same texts (`python3 -m refcore run`).
//! Invariants: reads no test, vector or answer key (R-93); the texts are written here.

#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    use tally::{Asks, Files, Given, Request, run};

    /// Aggregates that end by a hole, a refusal or early; nested ones over one index, and
    /// under one name (`y` of `row`, `k` of `back`, read where the reader binds its own);
    /// a def that reads itself at other keys from inside its aggregate; pins and tuples; and an
    /// outer `where` whose key `y` of `mark` is spelled as the inner variable, which a value
    /// left bound would take.
    const REALITY: &str = r#"model base
  tally 2
  on 2026-12-01
  start 2026-01-01
  end 2026-12-31

source s "invented"

unit PLN: currency minor 0.01

index slot = [a, b, c]

index num = int 1..5

index mark = [y, z]

input p[x in slot, y in slot]: int

input w[n in num]: int

input q[l in mark, x in slot]: int

input gone[x in slot]: int

input four: int

input five: int

input nine: int

input two2: int

def holed[x in slot]: int = gone[x] + 1 at reader

def over[n in num where n > 1]: int = w[n] at reader

def row[x in slot]: int = sum(p[x, y] for y in slot) at reader

def tria[n in num]: int = (if n == 1 then 1 else n + tria[n - 1]) at reader

def back[n in num]: int = (if n <= two2 then w[n] else sum(back[k] for k in num where k < n)) at reader

def hi[n in num]: int = max(w[k] for k in num where k <= n) at reader

version v
  cite s
  governs always
  known 2025-01-01
  p[a, a] = 1
  p[a, b] = 2
  p[a, c] = 3
  p[b, a] = 4
  p[b, b] = 5
  p[b, c] = 6
  p[c, a] = 7
  p[c, b] = 8
  p[c, c] = 9
  w[1] = 3
  w[2] = 1
  w[3] = 4
  w[4] = 1
  w[5] = 5
  q[y, a] = 0
  q[y, b] = 1
  q[y, c] = 1
  q[z] = 0
  gone[a] = 1
  gone[b] = ? "b is gone?"
  gone[c] = 3
  four = 4
  five = 5
  nine = 9
  two2 = 2

ask hole: sum(gone[x] for x in slot), sum(p[x, x] for x in slot), sum(p[x, y] for x in slot, y in slot where gone[x] > 0) law 2026-11-15

ask hole2: count(x in slot, y in slot where holed[x] > 1 and p[x, y] > two2), sum(p[y, x] for y in slot, x in slot) law 2026-11-15

ask refuse: sum(over[n] for n in num) law 2026-11-15

ask stops: any(w[n] == four for n in num), all(w[n] < four for n in num), all(w[n] < nine for n in num), first(n in num where w[n] == 1), last(n in num where w[n] == 1), count(n in num where w[n] == 1) law 2026-11-15

ask nest: sum(sum(p[x, y] for y in slot where p[y, x] > p[x, y]) for x in slot), max(count(k in num where w[k] < w[n]) for n in num) law 2026-11-15

ask nest2: sum(p[x, y] * count(k in num where k <= p[x, y]) for x in slot, y in slot where count(k in num where w[k] >= p[x, y]) > 1) law 2026-11-15

ask nestany: count(x in slot where any(p[x, y] == five for y in slot)), count(x in slot where p[x, first(y in slot where p[x, y] > two2)] > two2) law 2026-11-15

ask calls: sum(row[x] * p[x, x] for x in slot), sum(row[y] - p[y, x] for x in slot, y in slot), sum(back[n] * n for n in num), sum(tria[n] - n for n in num) law 2026-11-15

ask same: sum(hi[k] * w[k] for k in num where hi[k] > w[k]), sum(back[k] + hi[k] for k in num) law 2026-11-15

ask arg: argmax(w[n] for n in num), argmin(p[x, y] for x in slot, y in slot), max(w[n] for n in num), min(p[x, y] + w[n] for x in slot, y in slot, n in num where n > two2) law 2026-11-15

ask per: row[x], sum(p[x, y] for y in slot), hi[n] for x in slot, n in num where n > 3 law 2026-11-15

ask pins: (sum(p[x, y] for x in slot, y in slot) as if {p[a, b] = w[3]}) + sum(p[x, x] for x in slot), sum((row[x] as if {p[x, b] = 1}) for x in slot), sum((sum(p[x, y] for y in slot) as if {p[x, a] = nine}) for x in slot) law 2026-11-15

ask spelt: count(x in slot where q[y, x] > 0, y in slot), sum(p[x, y] for x in slot where q[y, x] > 0, y in slot where p[x, y] > two2) law 2026-11-15

ask spelt2: sum(q[y, x] for x in slot where any(p[x, y] == nine for y in slot)), sum(sum(p[x, y] for y in slot) * q[y, x] for x in slot) law 2026-11-15

ask apart: diff(row[x] for x in slot) in up against base law 2026-11-15
"#;

    /// A scenario that moves one value the aggregates read.
    const UP: &str = r"scenario up over base
  tally 2
  from 2026-07-01

version up_v
  cite s
  governs 2026-07-01..
  known 2026-02-01
  replace p[b, b] = 50
";

    /// The answer's lines for the two texts.
    fn lines() -> Vec<String> {
        let given = |path: &str, text: &str| Given {
            path: path.to_owned(),
            bytes: Some(text.as_bytes().to_vec()),
        };
        let files = Files::new(vec![given("b.tally", REALITY), given("up.tally", UP)]);
        run(files, &Request::new(Asks::Every))
            .expect("an answer")
            .lines()
            .to_vec()
    }

    #[test]
    fn a_value_bound_in_place_is_gone_after_its_aggregate() {
        let heads: Vec<String> = lines()
            .into_iter()
            .filter(|line| !line.starts_with("  law date"))
            .collect();
        assert_eq!(
            heads,
            [
                "apart: diff in up against base: 1 changed, 0 added, 0 removed, 2 unchanged",
                "  changed (x = b): 60 against 15",
                "  world: base",
                "  world: up",
                "arg: (5, [a, a], 5, 2)",
                "calls: (297, 90, 129, 20)",
                "hole: (?\"b is gone?\" (gone[b]), 15, ?\"b is gone?\" (gone[b]))",
                "hole2: (?\"b is gone?\" (gone[b]), 45)",
                "nest: (11, 4)",
                "nest2: 30",
                "nestany: (1, 3)",
                "per (x = a, n = 4): (6, 6, 4)",
                "per (x = a, n = 5): (6, 6, 5)",
                "per (x = b, n = 4): (15, 15, 4)",
                "per (x = b, n = 5): (15, 15, 5)",
                "per (x = c, n = 4): (24, 24, 4)",
                "per (x = c, n = 5): (24, 24, 5)",
                "pins: (62, 33, 60)",
                "  pinned: p[a, b] = 4",
                "  pinned: p[x, a] = nine for x in slot",
                "  pinned: p[x, b] = 1 for x in slot",
                "refuse: refused: RUN-DOMAIN over read at a key its key bind's where leaves out",
                "same: (7, 51)",
                "spelt: (6, 39)",
                "spelt2: (1, 39)",
                "stops: (true, false, true, 2, 4, 2)",
            ],
            "refcore's lines"
        );
    }
}
