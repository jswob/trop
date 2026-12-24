//! The builder's load tests: a small reality loads to refcore's indexes, things, rows and observations, and load's refusals print refcore's text.
//! Spec: E §3.1 steps 1–4; L §4.1 (indexes), §4.6 (rows and their stable ids), §5.3
//! (versions), §5.7 (kinds, things, lifespans), §5.10 (places), §5.19 (observations), §8.3,
//! §8.5 (WARN-UNREAD for a source and a place); §5.10 (priced places, `bal`, `value`), §5.14
//! (moves and legs, `flows`), §5.19 (`observed`, `gap`, `covered`) for the checks of moves,
//! prices and reads; §5.3 (`known`, `moves`), §4.6 (overlap and `replace`, a period
//! across keys), §5.9 (band tables), §5.19 (`covers`) for the checks of versions and rows;
//! §3.6, §5.7 (the parts clauses, the arrival and leaving rules), §5.19 (stated parts),
//! §5.14.1 (an arrival rule's reads) for the checks of parts; §5.11 (recurrence reads and
//! their guards), §4.3 (law dates), §5.14.1 (running reads, a decision's balance of a day
//! load sees), §4.6 (readings `after` a move), §4.2 (schedules) for the item graph's checks;
//! §5.5 (axes, their keys, a mode, `LOAD-FORKS`), §5.12 (fills and `.taken`), §5.11 (`as
//! if`), §5.18 (pins and the ask forms), §6.4 (an ask naming an unloaded world) for G8's;
//! §5.16 (distributions, queries, `crps`, `cdf`, `pdf`, `pmf`, the random cone), §7.3 and
//! §3.3 (`to u`, the transcendental calls), §5.18 (`solve`), §5.13 (`prorata`), §6.4 (an
//! expression row outside a scenario) for G8's second step; §6.4 (the base names no item of
//! a scenario, a rule's `v` included; a scenario's move books nothing before `from`), §5.16
//! (a draw past its slots; a decision's projection reaching a random amount after its day;
//! sample pins; a query on a `path p` line, at load by issue #83) for G8's third; §6.4 (a
//! scenario's expression rows: the base's items through its id, the type of the row, what
//! they read through defs; the asks a scenario's reality checks), §2.3 Calls (`household.b(x)`)
//! for G10's; §6.1 and §2.5 (a prefix that names nothing, a member's ask read or called) for
//! its sweep.
//! Twin: engine/tools/refcore/loader.py; each expected line is refcore's load of the same
//! text, printed in the same normalized form, but where issue #75 rules that the spec wins:
//! there the line is L §8.3's form, and the case's comment says so.
//! Invariants: reads no test, vector or answer key (R-93); the text is written here, small.

#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    use tally::Source;
    use tally::load::load;
    use tally::model::{Reality, World};
    use tally::syntax::{Stop, parse_reality};

    /// A reality with a subkind, list, range and open indexes, a keyed place, a `replace`, an
    /// observation and balance readings.
    const REALITY: &str = "model m
  tally 2
  on 2026-03-01
  start 2026-01-01
  end 2026-12-31

source card \"a card\"

source unused \"never cited\"

unit PLN: currency minor 0.01

kind person

kind adult: person

index month = month 2026-01..2026-03

index colour = [red, green]

index acct: open

place konto: accounts PLN lives 2026-01-01..

place wallet[p in adult]: cash PLN lives 2026-02-01..

place shop: outside lives 2026-01-01..

input pay[p in adult, m in month]: money PLN

input code[a in acct]: int

input bank: observed

version v1
  cite card
  governs always
  known 2026-01-01
  adult + [ana, bob] lives 2026-01-01..
  colour + [blue]
  pay[ana, 2026-01] = 100.00
  pay[*, 2026-02] = 50.00
  code[x1] = 1
  opening[konto] = 10.00 at 2026-01-01 start

version v2
  cite card
  governs 2026-02
  known 2026-02-10
  covers konto
  anchor konto
  replace pay[ana, 2026-01] = 120.00
  bank[r1] = (on: 2026-02-03, kind: transfers, leg cash from konto to shop amount 5.00 PLN)
  stated[konto] = 5.00 at 2026-02-28 end

ask q1: pay[ana, 2026-01], code[x1]
";

    /// The load of one file `a.tally` holding `text`.
    fn load_one(text: &str) -> Result<Reality, Stop> {
        let files = parse_reality(&[Source {
            path: "a.tally".to_owned(),
            text: text.to_owned(),
        }])?;
        load(files)
    }

    /// The refusal `text` meets, as the run prints it.
    fn refusal(text: &str) -> String {
        match load_one(text) {
            Err(Stop::Refused(r)) => r.text(),
            Err(Stop::NotBuilt(what)) => format!("not built: {what}"),
            Err(Stop::Fault(what)) => format!("fault: {what}"),
            Err(Stop::Deep) => "deep".to_owned(),
            Ok(_) => "loaded".to_owned(),
        }
    }

    /// The reality's load facts, one per line, in refcore's order and form (`refx.py`).
    fn facts(m: &Reality) -> Vec<String> {
        let mut out = Vec::new();
        for (id, ix) in m.indexes.entries() {
            let first = ix
                .keys()
                .first()
                .map_or_else(|| "-".to_owned(), tally::model::KeyVal::text);
            out.push(format!("index {id} {} {first}", ix.keys().len()));
        }
        for (id, p) in m.places.entries() {
            out.push(format!("place {id} {} {}", p.kind, p.things.len()));
        }
        for (name, t) in m.things.entries() {
            let span = m
                .lifespan(t, (m.on, World::Whole))
                .map_or_else(|| "-".to_owned(), |s| s.text());
            let base = t.base.as_deref().unwrap_or("None");
            out.push(format!("thing {name} {base} {span}"));
        }
        for (_, input) in m.inputs.entries() {
            for row in &input.rows {
                out.push(format!("row {}", row.sid));
            }
            for o in &input.observations {
                let legs: Vec<String> = o
                    .legs
                    .iter()
                    .map(|l| format!("'{} {}->{} {}'", l.name, l.from, l.to, l.unit))
                    .collect();
                let day = o
                    .day
                    .map_or_else(|| "None".to_owned(), tally::time::Day::text);
                let kind = o.kind.as_deref().unwrap_or("None");
                let fulfils = if o.fulfils.is_some() { "True" } else { "False" };
                out.push(format!(
                    "obs {} {day} {kind} [{}] {fulfils}",
                    o.sid(),
                    legs.join(", ")
                ));
            }
        }
        for (code, text) in &m.warnings {
            out.push(format!("warning {} {text}", code.as_str()));
        }
        out
    }

    #[test]
    fn a_reality_loads_as_refcore_loads_it() {
        let m = load_one(REALITY).expect("the reality loads");
        let expected = [
            "index days 365 2026-01-01",
            "index months 12 2026-01",
            "index years 1 2026",
            "index bank_account 0 -",
            "index month 3 2026-01",
            "index colour 3 red",
            "index acct 1 x1",
            "place konto accounts 1",
            "place wallet cash 2",
            "place shop outside 1",
            "thing PLN currencies always",
            "thing ana adult 2026-01-01..",
            "thing bob adult 2026-01-01..",
            "thing konto accounts 2026-01-01..",
            "thing wallet[ana] cash 2026-02-01..",
            "thing wallet[bob] cash 2026-02-01..",
            "thing shop outside 2026-01-01..",
            "row v1:opening[konto]",
            "row v2:stated[konto]",
            "row v1:pay[ana, 2026-01]",
            "row v1:pay[*, 2026-02]",
            "row v2:pay[ana, 2026-01]",
            "row v1:code[x1]",
            "obs bank[r1] 2026-02-03 transfers ['cash konto->shop PLN'] False",
            "warning WARN-UNREAD source unused is read by nothing",
            "warning WARN-UNREAD place wallet is read by nothing",
        ];
        assert_eq!(facts(&m), expected, "refcore's load facts");
        let adult = m.kind("adult").expect("adult");
        assert_eq!(
            adult.parent.as_deref(),
            Some("person"),
            "a subkind's parent"
        );
        assert_eq!(
            m.kind("person").map(|k| k.children.clone()),
            Some(vec!["adult".to_owned()]),
            "and its children"
        );
        let v2 = m.versions.get("v2").expect("v2");
        assert_eq!(v2.covers.len(), 1, "covers konto");
        assert_eq!(v2.gap_roles.len(), 1, "anchor konto");
    }

    #[test]
    fn load_refusals_print_refcore_text() {
        let cases = [
            (
                "ask q1:",
                "ask a:",
                "LOAD-SHADOW bound variable a has the name of a top-level id (a.tally:31)",
            ),
            (
                "  cite card\n  governs 2026-02",
                "  cite carde\n  governs 2026-02",
                "LOAD-NAME unknown id carde (version v2 cites no source) (a.tally:46)",
            ),
            (
                "  known 2026-02-10",
                "  known 2026-03-10",
                "LOAD-KNOWN version v2 is known after the model's on date (a.tally:46)",
            ),
            (
                "adult + [ana, bob]",
                "adult + [ana, ana]",
                "LOAD-DUP a key entered twice: ana in adult (a.tally:39)",
            ),
            (
                "index month = month 2026-01..2026-03",
                "index month = month 2026-03..2026-01",
                "LOAD-KEY range out of order (a.tally:17)",
            ),
            (
                "amount 5.00 PLN)",
                "amount 5.001 PLN)",
                "LOAD-PRECISION 5.001 is finer than the minor unit (a.tally:53)",
            ),
        ];
        for (old, new, expected) in cases {
            let text = REALITY.replacen(old, new, 1);
            assert_eq!(refusal(&text), expected, "{new}");
        }
    }

    /// A reality whose rows, kinds, `prices … by` and bindings G4a checks at load; it loads
    /// clean, as in refcore.
    const TYPED: &str = "model g
  tally 2
  on 2026-03-01
  start 2026-01-01
  end 2026-12-31

source card \"an invented card\"

unit PLN: currency minor 0.01

index qs = [q1, q2]

index ys = year 2025..2026

input amt: money PLN

input day: date

input n: int

input rate[k in qs]: num

input cpi[y in ys]: num

input real: money PLN prices 2026 by cpi

def total: money PLN = sum(round(amt * rate[k], minor(PLN), half-up) for k in qs)

place konto: accounts PLN lives 2026-01-01..

place world: outside lives 1900-01-01..

move pay: transfers
  on day
  leg cash from konto to world amount amt

ask q: total, bal(konto, 2026-12-31)

version card_2026
  cite card
  governs always
  known 2026-01-01
  amt = 100.00 PLN \"the card\"
  day = 2026-02-10 \"the card\"
  n = 2 \"the card\"
  rate[q1] = 0.5 \"the card\"
  rate[q2] = 0 \"the card\"
  cpi[2025] = 1 \"the card\"
  cpi[2026] = 1.1 \"the card\"
  real = 10.00 PLN \"the card\"
  opening[konto] = 500.00 PLN at 2026-01-01 start \"the card\"
";

    #[test]
    fn rows_kinds_prices_and_bindings_are_checked_at_load_as_refcore_checks_them() {
        assert_eq!(refusal(TYPED), "loaded", "the base");
        let ask = "ask q: total, bal(konto, 2026-12-31)";
        let each = "rate[k], minor(PLN), half-up) for k in qs)";
        let kind = "place konto:";
        let cases = [
            (
                "  amt = 100.00 PLN",
                "  amt = 100.005 PLN",
                "LOAD-PRECISION 100.005 is finer than the minor unit (a.tally:43)",
            ),
            (
                "  rate[q1] = 0.5",
                "  rate[q1] = 1/2",
                "LOAD-PRECISION 1/2 terminates; write it as a decimal (a.tally:46)",
            ),
            ("  rate[q1] = 0.5", "  rate[q1] = 1/3", "loaded"),
            (
                "  n = 2",
                "  n = 1.5",
                "LOAD-UNIT 1.5 is not an int (a.tally:45)",
            ),
            (
                "  day = 2026-02-10",
                "  day = 2026-02",
                "LOAD-UNIT a value of the wrong type: a month for date (a.tally:44)",
            ),
            (
                "  opening[konto] = 500.00 PLN at",
                "  opening[konto] = \"x\" at",
                "LOAD-UNIT a value of the wrong type for opening[konto] (a.tally:51)",
            ),
            (
                kind,
                "kind wages: event certain\n  leg cash: PLM\n\nplace konto:",
                "LOAD-UNIT money in an undeclared currency PLM (a.tally:29)",
            ),
            (
                kind,
                "kind wages: event certain\n  leg cash: zloty\n\nplace konto:",
                "LOAD-NAME unknown id zloty (the unit of leg cash of wages) (a.tally:29)",
            ),
            (
                kind,
                "kind wages: event certain\n  leg cash: PLN\n  attr grade: key levels\n\nplace konto:",
                "LOAD-NAME unknown id levels (a.tally:29)",
            ),
            (
                "prices 2026 by cpi",
                "prices 2026 by cpx",
                "LOAD-NAME unknown id cpx (a.tally:25)",
            ),
            (
                "prices 2026 by cpi",
                "prices 2026 by rate",
                "LOAD-KEY prices by rate: not keyed by a time index (a.tally:25)",
            ),
            (
                "prices 2026 by cpi",
                "prices 2027 by cpi",
                "LOAD-KEY prices 2027 by cpi needs an index with a key for the year 2027 (a.tally:25)",
            ),
            (
                ask,
                "ask q: total, sum(sum(rate[k] for k in qs) for k in qs)",
                "LOAD-SHADOW bound variable k has the name of a bound variable in scope (a.tally:37)",
            ),
            (
                each,
                "rate[amt], minor(PLN), half-up) for amt in qs)",
                "LOAD-SHADOW bound variable amt has the name of a top-level id (a.tally:27)",
            ),
            (
                each,
                "rate[q1], minor(PLN), half-up) for q1 in qs)",
                "LOAD-SHADOW bound variable q1 has the spelling of a key of qs (a.tally:27)",
            ),
            (
                ask,
                "ask q: total, count(a in [a, b])",
                "LOAD-SHADOW bound variable a has the spelling of a key of its list (a.tally:37)",
            ),
            (
                ask,
                "ask q: total, count(e in event over 2026-01-01..2026-12-31)",
                "LOAD-NAME unknown id event (a.tally:37)",
            ),
            (
                ask,
                "ask q: total, count(x in amt)",
                "LOAD-KEY amt is not an index, a kind, a key list or a range (a.tally:37)",
            ),
            (
                ask,
                "ask q: total, count(p in accounts)",
                "LOAD-ALIVE binding over accounts needs on or over (a.tally:37)",
            ),
            (
                ask,
                "ask q: total, count(p in accounts on 2026-01-01)",
                "loaded",
            ),
            (
                ask,
                "ask q: total, count(k in qs on 2026-01-01)",
                "LOAD-DOMAIN on on a binding that is not over a kind (a.tally:37)",
            ),
            (
                ask,
                "ask q: total, count(k in qs over 2026-01-01..2026-12-31)",
                "LOAD-DOMAIN over on a binding that is not over a kind (a.tally:37)",
            ),
            (
                "amount amt",
                "amount fees[q1]",
                "LOAD-NAME unknown id fees (a.tally:35)",
            ),
            (
                "  on day\n",
                "  on day\n  when ratex[q1] > 0\n",
                "LOAD-NAME unknown id ratex (a.tally:35)",
            ),
        ];
        for (old, new, expected) in cases {
            assert!(TYPED.contains(old), "{old} is in the base");
            let text = TYPED.replacen(old, new, 1);
            assert_eq!(refusal(&text), expected, "{new}");
        }
    }

    /// A reality with priced places, a quantity place, a move of a kind and a decision that
    /// reads a balance through a projection; defs and an ask on `value`, `flows` and `bal`.
    const MOVES: &str = "model g
  tally 2
  on 2026-03-01
  start 2026-01-01
  end 2026-12-31

source card \"an invented card\"

unit PLN: currency minor 0.01

unit EUR: currency minor 0.01

unit etf_u \"fund units\"

kind stocks: place one min 0

kind homes: place PLN min 0

kind wages: event certain
  leg cash: PLN

index qs = [q1, q2]

input amt: money PLN

input day: date

input y: year

input hv: money PLN

input px: num PLN/etf_u

input fx: num PLN/EUR

input rate[k in qs]: num

place konto: accounts PLN lives 2026-01-01..

place konto_eur: accounts EUR lives 2026-01-01..

place world: outside lives 1900-01-01..

place flat: homes priced hv lives 2026-01-01..

place st: stocks etf_u priced px lives 2026-01-01..

move pay: wages
  on day
  leg cash from world to konto amount amt

move sweep: transfers
  on day
  reads konto
  leg cash from konto to world amount bal(konto, day) from day

def worth: num PLN = value(flat, day) in PLN

def flowed: money PLN = flows(pay, y)

ask q: worth, flowed, bal(konto, 2026-12-31)

version card_2026
  cite card
  governs always
  known 2026-01-01
  amt = 100.00 PLN \"the card\"
  day = 2026-02-10 \"the card\"
  y = 2026 \"the card\"
  hv = 300 000.00 PLN \"the card\"
  opening[konto] = 500.00 PLN at 2026-01-01 start \"the card\"
";

    #[test]
    fn moves_legs_prices_and_reads_are_checked_at_load_as_refcore_checks_them() {
        assert_eq!(refusal(MOVES), "loaded", "the base");
        let priced = "place flat: homes priced hv";
        let leg = "leg cash from world to konto amount amt";
        let sweep = "  reads konto\n  leg cash from konto to world amount bal(konto, day) from day";
        let ask = "ask q: worth, flowed, bal(konto, 2026-12-31)";
        let worth = "def worth: num PLN = value(flat, day) in PLN";
        let flowed = "def flowed: money PLN = flows(pay, y)";
        let pay = "place st: stocks etf_u priced px lives 2026-01-01..\n\nmove pay: wages\n  on day\n  leg cash from world to konto amount amt";
        let cases = [
            (
                priced,
                "place flat: homes priced hz",
                "LOAD-NAME unknown id hz (a.tally:44)",
            ),
            (
                priced,
                "place flat: homes priced konto",
                "LOAD-UNIT place flat is priced by konto, a place, not an input or a def (a.tally:44)",
            ),
            (
                priced,
                "place flat: homes priced day",
                "LOAD-UNIT place flat is priced by day of type date, not num CUR (a value) or num CUR/u (a price per unit) (a.tally:44)",
            ),
            (
                priced,
                "place flat: homes priced rate[q1]",
                "LOAD-UNIT place flat is priced by rate of type num, not num CUR (a value) or num CUR/u (a price per unit) (a.tally:44)",
            ),
            (
                priced,
                "place flat: homes priced last(worth)",
                "LOAD-UNIT place flat is priced by last(worth): last reads an input (L §4.6) (a.tally:44)",
            ),
            (
                priced,
                "place flat: assets PLN lives 2026-01-01..\n\nplace flat2: homes priced hv",
                "LOAD-PRICE asset flat names no price input (a.tally:44)",
            ),
            (priced, "place flat: assets PLN priced hv", "loaded"),
            (
                pay,
                "place st: assets etf_u priced px lives 2026-01-01..\n\nmove pay: wages\n  on day\n  leg cash from world to st amount amt",
                "LOAD-KIND a leg to or from an asset (cash of pay) (a.tally:50)",
            ),
            (
                leg,
                "leg cash from world to amt amount amt",
                "LOAD-UNIT leg cash of pay: to is money PLN, not a place (a.tally:50)",
            ),
            (
                leg,
                "leg cash from konto_eur to konto amount amt",
                "LOAD-UNIT leg cash of pay runs between places of different units (EUR, PLN) (a.tally:50)",
            ),
            (
                leg,
                "leg cash from world to konto_eur amount amt",
                "LOAD-UNIT leg cash of pay is in PLN; its places hold EUR (a.tally:50)",
            ),
            (
                leg,
                "leg cash from world to konto amount day",
                "LOAD-UNIT the amount of leg cash of pay is date, not money PLN (a.tally:50)",
            ),
            (
                "  on day\n  leg cash from world",
                "  on day\n  fulfils konto\n  leg cash from world",
                "LOAD-UNIT fulfils of pay names key accounts, not a movement (a.tally:48)",
            ),
            (
                "  reads konto",
                "  reads amt",
                "LOAD-READS sweep declares reads amt, which is not a place or a move (a.tally:54)",
            ),
            (
                sweep,
                "  reads konto\n  leg cash from konto to world amount day",
                "LOAD-UNIT the amount of leg cash of sweep is date, not money PLN (a.tally:55)",
            ),
            (
                sweep,
                "  reads konto\n  leg cash from konto to world amount bal(konto, day)",
                "LOAD-CYCLE sweep reads bal(konto, day), its own day: its own result or its future (write the projection) (a.tally:52)",
            ),
            (
                sweep,
                "  reads konto\n  leg cash from konto to world amount bal(konto, day start)",
                "loaded",
            ),
            (
                sweep,
                "  reads konto\n  leg cash from konto to world amount bal(konto, day + 1 day)",
                "LOAD-CYCLE sweep reads bal(konto, day + 1 day), a later day: its own result or its future (write the projection) (a.tally:52)",
            ),
            (
                sweep,
                "  reads konto\n  leg cash from konto to world amount bal(konto, day) from amt",
                "LOAD-UNIT from of a projection is money PLN, not a date (a.tally:55)",
            ),
            (
                ask,
                "ask q: worth, flowed, bal(amt, 2026-12-31)",
                "LOAD-UNIT bal of money PLN, which is not a place (a.tally:61)",
            ),
            (
                ask,
                "ask q: worth, flowed, bal(konto, amt)",
                "LOAD-UNIT the day of bal is money PLN, not a date (a.tally:61)",
            ),
            (
                ask,
                "ask q: worth, flowed, bal(konto) modelled",
                "LOAD-PARSE cannot parse: bal(x) with no day takes no clause (a.tally:61)",
            ),
            (
                ask,
                "ask q: worth, flowed, bal(konto, PLN, 2026-12-31) + amt",
                "loaded",
            ),
            (
                ask,
                "ask q: worth, flowed, bal(konto, 2026-12-31) + day",
                "LOAD-UNIT money PLN + date (a.tally:61)",
            ),
            (
                ask,
                "ask q: worth, flowed, bal(konto, 2026-12-31) of konto",
                "LOAD-UNIT of konto is key accounts, not a party, a batch or the pair (a.tally:61)",
            ),
            (
                ask,
                "ask q: worth, flowed, pay.cash of konto",
                "LOAD-FIELD of after pay.cash: a read of parts follows a leg's amount (m.leg.amount of q) (a.tally:61)",
            ),
            // tally 2.2 cut `low` and `next` (S-9): a name before `(` that is no built-in is read
            // as an item at its keys, and a span is no key (refcore's words at b9eb505c)
            (
                ask,
                "ask q: worth, flowed, low(konto, y)",
                "LOAD-NAME unknown id low (a.tally:61)",
            ),
            (
                ask,
                "ask q: worth, flowed, low(konto, 2026-01-01..2026-12-31) + amt",
                "LOAD-PARSE cannot parse: expected \")\", got .. (a.tally:61)",
            ),
            (
                ask,
                "ask q: worth, flowed, gap(konto, amt)",
                "LOAD-UNIT gap(x, d): d is money PLN, not a date (a.tally:61)",
            ),
            (
                ask,
                "ask q: worth, flowed, gap(konto, day) + day",
                "LOAD-UNIT money PLN + date (a.tally:61)",
            ),
            (
                ask,
                "ask q: worth, flowed, covered(amt, y)",
                "LOAD-UNIT covered of money PLN, which is not a place (a.tally:61)",
            ),
            (
                ask,
                "ask q: worth, flowed, next(wages, day) + amt",
                "LOAD-NAME unknown id next (a.tally:61)",
            ),
            (
                ask,
                "ask q: explain low(konto, 2026-01-01 .. 2026-12-31) from 2026-01-01",
                "LOAD-PARSE cannot parse: expected end of line, got ( (a.tally:61)",
            ),
            (
                ask,
                "ask q: worth, flowed, observed(amt)",
                "LOAD-PARSE cannot parse: observed takes a planned instance m[k] (a.tally:61)",
            ),
            (
                ask,
                "ask q: worth, flowed, observed(pay) + amt",
                "LOAD-UNIT (cash (from key places, to key places, amount money PLN, day date), day date) and money PLN in arithmetic (a.tally:61)",
            ),
            (
                ask,
                "ask q: worth, flowed, observed(pay).cash.amount + amt",
                "loaded",
            ),
            (
                ask,
                "ask q: worth, flowed, unit(world)",
                "LOAD-UNIT unit(world) of a place of unit any: it has no one unit (a.tally:61)",
            ),
            (
                ask,
                "ask q: worth, flowed, unit(st)",
                "LOAD-UNIT unit(st): its unit etf_u is a quantity unit, a key of no unit kind (a.tally:61)",
            ),
            (
                ask,
                "ask q: worth, flowed, unit(day)",
                "LOAD-UNIT unit of date, which is neither a place nor a quantity (a.tally:61)",
            ),
            (
                ask,
                "ask q: worth, flowed, unit(konto) + amt",
                "LOAD-UNIT key currencies + money PLN (a.tally:61)",
            ),
            (
                flowed,
                "def flowed: money PLN = flows(pay.tax, y)",
                "LOAD-LEG flows(pay.tax, span): wages names no leg tax (a.tally:59)",
            ),
            (
                flowed,
                "def flowed: money PLN = flows(pay, y) + day",
                "LOAD-UNIT money PLN + date (a.tally:59)",
            ),
            (
                flowed,
                "def flowed: money PLN = flows(world, y)",
                "LOAD-UNIT flows of world, a place of unit any: it sums no one unit (a.tally:59)",
            ),
            (flowed, "def flowed: money PLN = flows(konto, y)", "loaded"),
            (
                flowed,
                "def flowed: money PLN = flows(pay[q1], y)",
                "LOAD-KEY wrong number of keys for pay (a.tally:59)",
            ),
            (
                worth,
                "def worth: num PLN = value(amt, day) in PLN",
                "LOAD-UNIT value of money PLN, which is not a place (a.tally:57)",
            ),
            (
                worth,
                "def worth: num PLN = value(flat, amt) in PLN",
                "LOAD-UNIT the day of value is money PLN, not a date (a.tally:57)",
            ),
            (
                worth,
                "def worth: num PLN = value(flat, day) in USD",
                "LOAD-UNIT money in an undeclared currency USD (a.tally:57)",
            ),
            (
                worth,
                "def worth: money PLN = value(flat, day) in PLN",
                "LOAD-UNIT rule base of worth gives a num PLN; a money value needs round or prorata (a num CUR stored as money) (a.tally:57)",
            ),
            (
                worth,
                "def worth: num EUR = value(flat, day) in EUR",
                "LOAD-PRICE value(flat) in EUR holds units in PLN and states no by (a.tally:57)",
            ),
            (
                worth,
                "def worth: num PLN = value(st, day) in PLN by amt",
                "LOAD-UNIT value by amt: the price is money PLN, not num PLN/u (a.tally:57)",
            ),
            // tally 2.1.7 (F11a, R4/R6): st's own price, px, already prices its position, so
            // the `by` names it twice (refcore 2.1.7's bytes)
            (
                worth,
                "def worth: num PLN = value(st, day) in PLN by last(px)",
                "LOAD-PRICE value(st) by last(px): st's price already gives its etf_u (a.tally:57)",
            ),
            (
                worth,
                "def worth: num PLN = value(st, day) in PLN by last(hv)",
                "LOAD-UNIT value by last(hv): the price is money PLN, not num PLN/u (a.tally:57)",
            ),
            (
                worth,
                "def worth: num PLN = value(st, day) in PLN by last(zz)",
                "LOAD-NAME unknown price input zz (a.tally:57)",
            ),
            // G14, #130 (P61): a price keyed by a key that isn't a unit, of type `num`, is
            // not a `num CUR/u` (L §5.10), where refcore loads it
            (
                worth,
                "def worth: num PLN = value(st, day) in PLN by rate",
                "LOAD-UNIT value by rate: the price is num, not num PLN/u (a.tally:57)",
            ),
            (
                worth,
                "def worth: num PLN = value(st, day) in PLN by last(flowed)",
                "LOAD-UNIT value by flowed: a price is a num CUR/u keyed by unit, or an expression of that type with its keys (a.tally:57)",
            ),
            // tally 2.2, S-1: `any` is the unit of an outside kind only, and a place of unit
            // `any` takes no balance reading (refcore's words at spec/2.2 300cda08)
            (
                "kind homes: place PLN min 0",
                "kind homes: place PLN min 0\n\nkind wallets: place any signed",
                "LOAD-PLACEKIND place kind wallets is of unit any and isn't outside (a.tally:19)",
            ),
            (
                "  known 2026-01-01",
                "  known 2026-01-01\n  anchor world\n  stated[world] = 5.00 PLN at 2026-01-31 end \"the card\"",
                "LOAD-UNIT stated[world]: a place of unit any takes no balance reading (a.tally:68)",
            ),
        ];
        for (old, new, expected) in cases {
            assert!(MOVES.contains(old), "{old} is in the base");
            let text = MOVES.replacen(old, new, 1);
            assert_eq!(refusal(&text), expected, "{new}");
        }
    }

    /// A reality with two versions, keyed rows, a reading, an observation in a covered span,
    /// and band tables over ints, days and money: each case one edit of it.
    const VERSIONS: &str = "model g
  tally 2
  on 2026-06-01
  start 2026-01-01
  end 2026-12-31

source card \"an invented card\"

unit PLN: currency minor 0.01

kind wages: event certain
  leg cash: PLN

index qs = [q1, q2]

index tiers = [t1, t2, t3]

input amt: money PLN

input pay_day: date

input rate[k in qs]: num

input fee[k in qs, j in tiers]: num

input price: num PLN reading

input bank: observed

band scale(x: int): num

band dated(d: date): num

band tier(x: money PLN): num

place konto: accounts PLN lives 2026-01-01..

place world: outside lives 1900-01-01..

move pay: wages
  on pay_day
  leg cash from world to konto amount amt

ask q: amt + amt law 2026-05-01

version card_2026
  cite card
  governs always
  known 2026-01-01
  amt = 100.00 PLN \"the card\"
  pay_day = 2026-02-10 \"the card\"
  rate[q1] = 1 \"the card\"
  rate[q2] = 2 \"the card\"
  fee[q1, t1] = 1 \"the card\"
  price = 10 PLN at 2026-01-05 \"the card\"
  scale: [0, 10] = 1 \"the card\"
  scale: [11, 20) = 2 \"the card\"
  scale: [20, inf) = 3 \"the card\"
  dated: [2026-01-01, 2026-07-01) = 1 \"the card\"
  dated: [2026-07-01, inf) = 2 \"the card\"
  tier: [0, 100) = 1 \"the card\"
  tier: [100, inf) = 2 \"the card\"
  opening[konto] = 500.00 PLN at 2026-01-01 start \"the card\"

version bank_a
  cite card
  governs 2026-02
  known 2026-03-01
  covers konto
  anchor konto
  bank[r1] = (on: 2026-02-10, kind: wages, leg cash from world to konto amount 100.00 PLN, fulfils: pay) \"the statement\"
";

    #[test]
    fn versions_rows_observations_and_band_tables_are_checked_at_load_as_refcore_checks_them() {
        assert_eq!(refusal(VERSIONS), "loaded", "the base");
        let known = "  known 2026-01-01\n  amt = 100.00 PLN \"the card\"";
        let rate = "  rate[q2] = 2 \"the card\"";
        let fee = "  fee[q1, t1] = 1 \"the card\"";
        let price = "  price = 10 PLN at 2026-01-05 \"the card\"";
        let opening = "  opening[konto] = 500.00 PLN at 2026-01-01 start \"the card\"";
        let tier = "  tier: [100, inf) = 2 \"the card\"";
        let obs = "  bank[r1] = (on: 2026-02-10, kind: wages, leg cash from world to konto amount 100.00 PLN, fulfils: pay) \"the statement\"";
        let tiers = "index tiers = [t1, t2, t3]";
        let later = "\nversion card_b\n  cite card\n  governs 2026-04-01..\n  known 2026-04-01\n";
        let same = "\nversion card_c\n  cite card\n  governs 2026-04-01..\n  known 2026-01-01\n";
        let fine = "\n\nband fine(x: int): num\n\nversion f1\n  cite card\n  governs 2026-01..2026-03\n  known 2026-02-01\n  fine: [0, 10) = 1 \"a\"\n  fine: [10, 20) = 2 \"a\"\n  fine: [20, inf) = 3 \"a\"\n\nversion f2\n  cite card\n  governs 2026-03..\n  known 2026-04-01\n";
        let fy = "\n\nindex fy = year 2025..2026 from 04-06\n\ninput lim[y in fy]: num\n\n";
        let obs2 = "  bank[r1] = (on: 2026-02-11, kind: wages, leg cash from world to konto amount 100.00 PLN, fulfils: pay) \"again\"";
        let cases: Vec<(&str, String, &str)> = vec![
            // a version's and a row's `known` is a day (tally 2.2, S-2)
            (known, "  known window(2025-12-01, 2026-01-01)\n  amt = 100.00 PLN \"the card\"".to_owned(), "LOAD-PARSE cannot parse: expected a day, got window (a.tally:49)"),
            (known, "  known 2026-07-01\n  amt = 100.00 PLN \"the card\"".to_owned(), "LOAD-KNOWN version card_2026 is known after the model's on date (a.tally:46)"),
            (rate, "  rate[q2] = 2 known 2026-07-01 \"the card\"".to_owned(), "LOAD-KNOWN row rate[q2] is known after the model's on date (a.tally:53)"),
            (rate, "  rate[q2] = 2 known 2025-12-01 \"the card\"".to_owned(), "LOAD-KNOWN row rate[q2] is known before its version card_2026 (a.tally:53)"),
            // a version's moves
            (obs, format!("{obs}{later}  moves bank_a to 2026-02-01..2026-03-31"), "loaded"),
            ("  covers konto", "  moves zz to 2026-03-01..\n  covers konto".to_owned(), "LOAD-MOVES moves zz: unknown, or not known before this version (a.tally:65)"),
            (known, "  known 2026-01-01\n  moves bank_a to 2026-03\n  amt = 100.00 PLN \"the card\"".to_owned(), "LOAD-MOVES moves bank_a: unknown, or not known before this version (a.tally:46)"),
            ("  covers konto", "  moves bank_a to 2026-03\n  covers konto".to_owned(), "LOAD-MOVES moves bank_a: unknown, or not known before this version (a.tally:65)"),
            (tier, format!("{tier}{later}  moves card_2026 to 2026-02-01..\n\nversion card_d\n  cite card\n  known 2026-04-01\n  moves card_2026 to 2026-05-01..\n"), "LOAD-MOVES two moves of card_2026 known the same day (a.tally:69)"),
            ("  covers konto", "  moves card_2026 to amt\n  covers konto".to_owned(), "LOAD-PARSE cannot parse: expected a date or a period, got amt (a.tally:65)"),
            // a key that is also an id
            (tiers, "index tiers = [t1, t2, amt]".to_owned(), "LOAD-KEY a key is also an id: amt (a key of tiers) (a.tally:16)"),
            ("place world: outside lives 1900-01-01..", "place world: outside lives 1900-01-01..\n\nkind persons".to_owned(), "loaded"),
            ("kind wages: event certain", "kind persons\n\nkind wages: event certain".to_owned(), "loaded"),
            (obs, format!("{obs}\n\nkind persons\n\nversion people\n  cite card\n  known 2026-01-01\n  persons + [amt] lives 2000-01-01..\n"), "LOAD-KEY a key is also an id: amt (a.tally:78)"),
            (obs, format!("{obs}\n\nindex rows_ix: open\n\ninput tag[k in rows_ix]: num\n\nversion tags\n  cite card\n  governs always\n  known 2026-01-01\n  tag[amt] = 1 \"a\"\n"), "LOAD-KEY a key is also an id: amt (a key of rows_ix) (a.tally:73)"),
            // rows at the same keys: overlaps and replace
            (rate, format!("{rate}\n  rate[q2] = 3 \"again\""), "LOAD-OVERLAP rows a.tally:53 and a.tally:54 of rate overlap at [q2] in one version (a.tally:54)"),
            (rate, "  rate[q2] = 2 governs 2026-01..2026-03 \"the card\"\n  rate[q2] = 3 governs 2026-04.. \"again\"".to_owned(), "loaded"),
            (rate, "  rate[q2] = 2 governs 2026-01..2026-05 \"the card\"\n  rate[q2] = 3 governs 2026-04.. \"again\"".to_owned(), "LOAD-OVERLAP rows a.tally:53 and a.tally:54 of rate overlap at [q2] in one version (a.tally:54)"),
            (tier, format!("{tier}{later}  rate[q2] = 5 \"later\""), "LOAD-OVERLAP rows a.tally:53 and a.tally:67 of rate overlap at [q2], neither replacing the other (a.tally:67)"),
            (tier, format!("{tier}{later}  replace rate[q2] = 5 \"later\""), "loaded"),
            (rate, "  replace rate[q2] = 2 \"the card\"".to_owned(), "LOAD-REPLACE replace rate[q2]: no earlier row to replace (a.tally:53)"),
            (tier, format!("{tier}\nversion card_b\n  cite card\n  governs 2025\n  known 2026-04-01\n  replace rate[q2] = 5 \"later\""), "loaded"),
            (tier, format!("{tier}{same}  rate[q2] = 5 \"same day\""), "loaded"),
            (tier, format!("{tier}\nversion card_c\n  cite card\n  governs always\n  known 2026-01-01\n  rate[q2] = 5 \"same day\""), "LOAD-OVERLAP rows a.tally:53 and a.tally:67 of rate overlap at [q2], neither replacing the other (a.tally:67)"),
            (fee, format!("{fee}\n  fee[*, t1] = 2 \"all\""), "loaded"),
            (fee, format!("{fee}\n  fee[q1, *] = 2 \"all\"\n  fee[*, t1] = 3 \"all\""), "LOAD-OVERLAP rows a.tally:55 and a.tally:56 of fee overlap at [q1, *] and [*, t1] and tie (a.tally:56)"),
            (fee, "  fee[q1, t1..t2] = 2 \"a\"\n  fee[q1, t2..t3] = 3 \"b\"".to_owned(), "LOAD-OVERLAP rows a.tally:54 and a.tally:55 of fee overlap at [q1, t1..t2] and [q1, t2..t3] and tie (a.tally:55)"),
            (fee, "  fee[q1, t1..t3] = 2 \"a\"\n  fee[q1, t2..t3] = 3 \"b\"".to_owned(), "loaded"),
            (fee, format!("{fee}\n  fee[q1, t1..t3] = 3 \"b\""), "loaded"),
            // readings and balances: one instant each
            (price, format!("{price}\n  price = 11 PLN at 2026-01-05 \"again\""), "LOAD-OVERLAP rows a.tally:55 and a.tally:56 of price overlap at no keys in one version (a.tally:56)"),
            (price, format!("{price}\n  price = 11 PLN at 2026-01-06 \"again\""), "loaded"),
            (tier, format!("{tier}{later}  replace price = 12 PLN at 2026-01-05 \"later\""), "loaded"),
            (tier, format!("{tier}{later}  price = 12 PLN at 2026-01-05 \"later\""), "LOAD-OVERLAP rows a.tally:55 and a.tally:67 of price overlap at no keys, neither replacing the other (a.tally:67)"),
            (opening, format!("{opening}\n  opening[konto] = 600.00 PLN at 2026-01-01 start \"again\""), "LOAD-OVERLAP rows a.tally:63 and a.tally:64 of opening overlap at [konto] in one version (a.tally:64)"),
            (opening, format!("{opening}\n  opening[konto] = none at 2026-01-01 start \"again\""), "LOAD-OVERLAP rows a.tally:63 and a.tally:64 of opening overlap at [konto] in one version (a.tally:64)"),
            (opening, format!("{opening}\n  opening[konto] = 500.00 PLN at 2026-01-01 end \"again\""), "loaded"),
            // observations: one movement per id, on a covered day
            (obs, format!("  replace {}", obs.trim_start()), "LOAD-REPLACE replace bank[r1]: no earlier row to replace (a.tally:71)"),
            (obs, format!("{obs}\n{obs2}"), "LOAD-OVERLAP rows a.tally:71 and a.tally:72 of bank overlap at [r1] (a.tally:72)"),
            (obs, format!("{obs}\n\nversion bank_b\n  cite card\n  governs 2026-02\n  known 2026-04-01\n  anchor konto\n{obs2}"), "LOAD-OVERLAP rows a.tally:71 and a.tally:78 of bank overlap at [r1], neither replacing the other (a.tally:78)"),
            // a correction in a version that doesn't cover the replaced row's covered place (S-223)
            (obs, format!("{obs}\n\nversion bank_b\n  cite card\n  governs 2026-02\n  known 2026-04-01\n  anchor konto\n  replace {}", obs2.trim_start()), "LOAD-COVERS replace bank[r1] of konto: bank_b doesn't cover konto on 2026-02-11 (a.tally:78)"),
            (obs, format!("{obs}\n\nversion bank_b\n  cite card\n  governs 2026-02\n  known 2026-04-01\n  covers konto\n  anchor konto\n  replace {}", obs2.trim_start()), "loaded"),
            (obs, format!("{obs}\n\nversion bank_b\n  cite card\n  governs 2026-02\n  known 2026-04-01\n  anchor konto\n  replace bank[r1] = none \"gone\""), "loaded"),
            (obs, format!("{obs}\n  replace bank[r1] = (on: 2026-02-11, kind: wages, leg cash from world to konto amount 100.00 PLN, fulfils: pay) known 2026-03-02 \"again\""), "loaded"),
            (obs, obs.replace("2026-02-10", "2026-03-10"), "LOAD-COVERS observation bank[r1] of konto is dated outside the span bank_a covers (a.tally:71)"),
            ("  covers konto", "  covers konto 2026-02-01..2026-02-05".to_owned(), "LOAD-COVERS observation bank[r1] of konto is dated outside the span bank_a covers (a.tally:71)"),
            ("  covers konto", "  covers konto 2026-02-01..2026-02-28".to_owned(), "loaded"),
            // one band table: rows in order, whole, no gap
            ("  scale: [0, 10] = 1 \"the card\"", "  scale: [10, 0] = 1 \"the card\"".to_owned(), "LOAD-BAND band scale in card_2026: rows unordered, overlapping or with a gap at 10 (a.tally:56)"),
            ("  scale: [0, 10] = 1 \"the card\"", "  scale: [0, 0) = 1 \"the card\"".to_owned(), "LOAD-BAND band scale in card_2026: rows unordered, overlapping or with a gap at 0 (a.tally:56)"),
            ("  scale: [11, 20) = 2 \"the card\"", "  scale: [12, 20) = 2 \"the card\"".to_owned(), "LOAD-BAND band scale in card_2026: rows unordered, overlapping or with a gap at 12 (a.tally:57)"),
            ("  scale: [11, 20) = 2 \"the card\"", "  scale: (10, 20) = 2 \"the card\"".to_owned(), "loaded"),
            ("  scale: [11, 20) = 2 \"the card\"", "  scale: [10.5, 20) = 2 \"the card\"".to_owned(), "LOAD-UNIT 10.5 is not an int (a.tally:57)"),
            ("  scale: [11, 20) = 2 \"the card\"", "  scale: [9, 20) = 2 \"the card\"".to_owned(), "LOAD-BAND band scale in card_2026: rows unordered, overlapping or with a gap at 9 (a.tally:57)"),
            ("  scale: [20, inf) = 3 \"the card\"", "  scale: [20, inf) = 3 \"the card\"\n  scale: [30, 40) = 4 \"more\"".to_owned(), "LOAD-BAND band scale in card_2026: rows unordered, overlapping or with a gap at 30 (a.tally:59)"),
            ("  scale: [11, 20) = 2 \"the card\"", "  scale: (-inf, 20) = 2 \"the card\"".to_owned(), "LOAD-BAND band scale in card_2026: rows unordered, overlapping or with a gap at -inf (a.tally:57)"),
            (tier, "  tier: (100, inf) = 2 \"the card\"".to_owned(), "LOAD-BAND band tier in card_2026: rows unordered, overlapping or with a gap at 100 (a.tally:62)"),
            (tier, "  tier: [100.5, inf) = 2 \"the card\"".to_owned(), "LOAD-BAND band tier in card_2026: rows unordered, overlapping or with a gap at 201/2 (a.tally:62)"),
            ("  tier: [0, 100) = 1 \"the card\"", "  tier: [0, 100.5) = 1 \"the card\"".to_owned(), "LOAD-BAND band tier in card_2026: rows unordered, overlapping or with a gap at 100 (a.tally:62)"),
            (tier, "  tier: [100.001, inf) = 2 \"the card\"".to_owned(), "LOAD-PRECISION 100.001 is finer than the minor unit (a.tally:62)"),
            ("  dated: [2026-07-01, inf) = 2 \"the card\"", "  dated: [2026-07-02, inf) = 2 \"the card\"".to_owned(), "LOAD-BAND band dated in card_2026: rows unordered, overlapping or with a gap at 2026-07-02 (a.tally:60)"),
            (tier, "  tier: [abc, inf) = 2 \"the card\"".to_owned(), "LOAD-UNIT a value of the wrong type: abc for money PLN (a.tally:62)"),
            // tables of one key across versions: replace, whole or patching
            (tier, format!("{tier}{later}  tier: [0, inf) = 9 \"later\""), "LOAD-OVERLAP band tier: the table of card_b overlaps the table of card_2026 without replace (a.tally:67)"),
            (tier, format!("{tier}{later}  replace tier: [100, inf) = 9 \"later\""), "loaded"),
            (tier, format!("{tier}{later}  replace tier: [0, 50) = 8 \"later\"\n  replace tier: [50, inf) = 9 \"later\""), "loaded"),
            (tier, format!("{tier}{later}  replace tier: [0, 50) = 8 \"later\""), "loaded"),
            (tier, format!("{tier}{later}  replace tier: [100, inf) = 9 \"later\"\n  tier: [0, 100) = 8 \"later\""), "LOAD-BAND band tier in card_b: rows unordered, overlapping or with a gap at 0 (a.tally:68)"),
            (tier, format!("{tier}\n  replace scale: [0, 10] = 4 \"x\""), "LOAD-BAND band scale in card_2026: rows unordered, overlapping or with a gap at 0 (a.tally:63)"),
            (tier, format!("{tier}{same}  tier: [0, inf) = 9 \"same\""), "LOAD-OVERLAP band tier: tables of card_2026 and card_c overlap, known the same day (a.tally:61)"),
            (tier, format!("{tier}\nversion card_b\n  cite card\n  governs 2025-06-01..\n  known 2026-04-01\n  replace tier: [100, inf) = 9 \"later\""), "loaded"),
            (tier, format!("{tier}\nversion card_b\n  cite card\n  governs 2025-06-01..\n  known 2026-04-01\n  replace tier: [0, inf) = 9 \"later\""), "loaded"),
            (obs, format!("{obs}{fine}  replace fine: [0, 10) = 5 \"b\"\n  replace fine: [20, inf) = 6 \"b\""), "LOAD-REPLACE replace rows of fine in f2 patch no table on 2026-04-01.. (a.tally:87)"),
            (obs, format!("{obs}{}  replace fine: [0, 10) = 5 \"b\"\n  replace fine: [20, inf) = 6 \"b\"", fine.replace("governs 2026-03..", "governs 2026-02..2026-03")), "loaded"),
            (obs, format!("{obs}{fine}  replace fine: [0, 10) = 5 \"b\"\n  replace fine: [10, inf) = 6 \"b\""), "loaded"),
            (obs, format!("{obs}{fine}  replace fine: [0, 5) = 5 \"b\"\n  replace fine: [20, inf) = 6 \"b\""), "LOAD-BAND band fine in f2: the replace rows neither match the earlier table's intervals nor form a whole table (a.tally:87)"),
            // a period across two keys of a fiscal-year index
            (tiers, format!("{tiers}{fy}def l[m in months]: num = lim[m]"), "LOAD-KEY 2026-04 lies across keys 2025 and 2026 of fy (a.tally:22)"),
            (tiers, format!("{tiers}{fy}ask zq: lim[2026-04]"), "LOAD-KEY 2026-04 lies across keys 2025 and 2026 of fy (a.tally:22)"),
            (tiers, format!("{tiers}{fy}ask zq: lim[2026-05]"), "loaded"),
            (tiers, format!("{tiers}{fy}ask zq: lim[2026-04-05]"), "loaded"),
            (tiers, format!("{tiers}{fy}def l: num = sum(lim[k] for k in months)"), "loaded"),
            (tiers, format!("{tiers}{fy}def l[d in days]: num = lim[month_of(d)]"), "LOAD-KEY 2026-04 lies across keys 2025 and 2026 of fy (a.tally:22)"),
            (tiers, format!("{tiers}{fy}def l[m in months]: num = lim[(m)]"), "loaded"),
            (tiers, format!("{tiers}{fy}def l[y in years]: num = lim[y]"), "LOAD-KEY 2026 lies across keys 2025 and 2026 of fy (a.tally:22)"),
            (tiers, format!("{tiers}{fy}def l[k in qs, m in months]: num = lim[m]"), "LOAD-KEY 2026-04 lies across keys 2025 and 2026 of fy (a.tally:22)"),
            (tiers, format!("{tiers}{fy}index acct: open\n\ndef l[a in acct, m in months]: num = lim[m]"), "loaded"),
            (tiers, format!("{tiers}{fy}move tick[m in months]: wages\n  on start_of(m)\n  leg cash from world to konto amount 1.00 PLN\n  when lim[m] > 0"), "LOAD-KEY 2026-04 lies across keys 2025 and 2026 of fy (a.tally:25)"),
        ];
        for (old, new, expected) in cases {
            assert!(VERSIONS.contains(old), "{old} is in the base");
            let text = VERSIONS.replacen(old, &new, 1);
            assert_eq!(refusal(&text), expected, "{new}");
        }
    }

    /// The first line a run of `text` prints for ask `q`, or `None` where the engine doesn't
    /// build what the run needs.
    fn first_line(text: &str) -> Option<String> {
        let given = vec![tally::Given {
            path: "a.tally".to_owned(),
            bytes: Some(text.as_bytes().to_vec()),
        }];
        let request = tally::Request::new(tally::Asks::Named(vec!["q".to_owned()]));
        match tally::run(tally::Files::new(given), &request) {
            Ok(answer) => answer.lines().first().cloned(),
            Err(_) => None,
        }
    }

    /// A `moves` line, which M1 stopped on, runs since M2 (picks P6, P26, P36).
    #[test]
    fn an_ask_over_a_moves_line_runs() {
        assert_eq!(
            first_line(VERSIONS).as_deref(),
            Some("q: 200.00 PLN"),
            "refcore's first line"
        );
        let (old, new) = (
            "\"the statement\"\n",
            "\"the statement\"\n\nversion card_b\n  cite card\n  governs 2026-04-01..\n  known 2026-04-01\n  moves bank_a to 2026-02-01..2026-03-31\n",
        );
        assert!(VERSIONS.contains(old), "{old} is in the base");
        let text = VERSIONS.replacen(old, new, 1);
        assert_eq!(refusal(&text), "loaded", "{new} loads");
        assert_eq!(
            first_line(&text).as_deref(),
            Some("q: 200.00 PLN"),
            "{new}: refcore's first line"
        );
    }

    /// Two place kinds that keep parts, one by owner and one by batch, an arrival rule and
    /// both leaving rules, and an opening stated by parts.
    const PARTS: &str = "model g
  tally 2
  on 2026-06-01
  start 2026-01-01
  end 2026-12-31

source card \"a card\"

unit PLN: currency minor 0.01

kind persons: parties

kind gifts: transfers

kind pots: place PLN min 0
  owned by share
  step minor(PLN)
  takes k for w order (if k.owner == ola then 0 else 1) prorata ties by (if k.owner == ola then 0 else 1)

kind lots: place PLN min 0
  batched
  step minor(PLN)
  takes k for w prorata

place pot: pots lives 2026-01-01..

place lot: lots lives 2026-01-01..

place konto: accounts PLN lives 2026-01-01..

place world: outside lives 1900-01-01..

input amt: money PLN

input day: date

def share[m in events, p in parties]: num at m.day
  rule base = (if p == ola then 1 else 0)
  rule gift beats base = (if p == jan then 1 else 0) when m in gifts

move dep: transfers
  on day
  leg cash from world to pot amount amt

move buy: transfers
  on day
  leg cash from world to lot amount amt

ask q: bal(pot, 2026-12-31) of p for p in parties on 2026-12-31

version cast
  cite card
  known 2026-01-01
  persons + [ola] lives 1980-01-01..
  persons + [jan] lives 1982-01-01..

version card_2026
  cite card
  governs always
  known 2026-01-01
  amt = 100.00 PLN \"the card\"
  day = 2026-02-10 \"the card\"
  opening[pot] = 30.00 PLN at 2026-01-01 start \"the card\"
  opening[pot] of ola = 10.00 PLN at 2026-01-01 start \"the card\"
  opening[pot] of jan = 20.00 PLN at 2026-01-01 start \"the card\"
  opening[konto] = 5.00 PLN at 2026-01-01 start \"the card\"
  opening[lot] = 0 PLN at 2026-01-01 start \"the card\"
";

    #[test]
    fn parts_clauses_and_stated_parts_are_checked_at_load_as_refcore_checks_them() {
        assert_eq!(refusal(PARTS), "loaded", "the base");
        let cases: Vec<(&str, String, &str)> = vec![
            // base
            ("  amt = 100.00 PLN \"the card\"", "  amt = 100.00 PLN \"the card\"".to_owned(), "loaded"),
            // not-place
            ("kind persons: parties", "kind persons: parties\n  owned by share\n  step minor(PLN)\n  takes k for w prorata".to_owned(), "LOAD-PARTS kind persons keeps parts and is not a place kind (a.tally:12)"),
            // under
            ("place pot: pots lives 2026-01-01..", "kind sub_pots: pots\n  owned by share\n  step minor(PLN)\n  takes k for w prorata\n\nplace pot: sub_pots lives 2026-01-01..".to_owned(), "LOAD-PARTS sub_pots states parts clauses under pots, which keeps parts (a.tally:26)"),
            // sub-keeps
            ("place pot: pots lives 2026-01-01..", "kind small_pots: pots\n\nplace pot: small_pots lives 2026-01-01..".to_owned(), "loaded"),
            // sub-of-plain-place
            ("kind pots: place PLN min 0", "kind savings: holdings\n  owned by share\n  step minor(PLN)\n  takes k for w prorata\n\nkind pots: place PLN min 0".to_owned(), "loaded"),
            // twice
            ("  batched\n", "  batched\n  batched\n".to_owned(), "LOAD-PARTS kind lots: batched stated twice (a.tally:22)"),
            // order
            ("  batched\n  step minor(PLN)", "  step minor(PLN)\n  batched".to_owned(), "LOAD-PARTS kind lots: batched after step (the parts clauses go owned by, batched, step, takes) (a.tally:22)"),
            // step-missing
            ("  owned by share\n  step minor(PLN)\n", "  owned by share\n".to_owned(), "LOAD-PARTS kind pots: step missing (a.tally:16)"),
            // takes-missing
            ("  batched\n  step minor(PLN)\n  takes k for w prorata", "  batched\n  step minor(PLN)".to_owned(), "LOAD-PARTS kind lots: takes missing (a.tally:21)"),
            // owned-missing
            ("  batched\n  step minor(PLN)\n  takes k for w prorata", "  step minor(PLN)\n  takes k for w prorata".to_owned(), "LOAD-PARTS kind lots: owned by or batched missing (a.tally:21)"),
            // signed
            ("kind pots: place PLN min 0", "kind pots: place PLN signed".to_owned(), "LOAD-PARTS kind pots keeps parts and is signed (a.tally:16)"),
            // max0
            ("kind pots: place PLN min 0", "kind pots: place PLN max 0".to_owned(), "LOAD-PARTS kind pots keeps parts and is max 0 (a.tally:16)"),
            // asset
            ("kind pots: place PLN min 0", "kind homes: assets\n  owned by share\n  step minor(PLN)\n  takes k for w prorata\n\nkind pots: place PLN min 0".to_owned(), "LOAD-PARTS kind homes keeps parts and is an asset kind (a.tally:16)"),
            // accounts-sub
            ("place konto: accounts PLN lives 2026-01-01..", "kind sav2: accounts\n  owned by share\n  step minor(PLN)\n  takes k for w prorata\n\nplace konto: sav2 PLN lives 2026-01-01..".to_owned(), "LOAD-PARTS kind sav2 keeps parts and is signed (a.tally:30)"),
            // both
            ("  batched\n  step minor(PLN)\n  takes k for w prorata", "  owned by share\n  batched\n  step minor(PLN)\n  takes k for w prorata".to_owned(), "loaded"),
            // rule-unknown
            ("  owned by share", "  owned by nope".to_owned(), "LOAD-NAME unknown id nope (a.tally:16)"),
            // rule-not-def
            ("  owned by share", "  owned by amt".to_owned(), "LOAD-PARTS arrival rule amt is not a num keyed by a movement and a party at its movement's day (a.tally:16)"),
            // rule-keys
            ("def share[m in events, p in parties]: num at m.day", "def share[p in parties, m in events]: num at m.day".to_owned(), "LOAD-PARTS arrival rule share is not a num keyed by a movement and a party at its movement's day (a.tally:16)"),
            // rule-one-key
            ("def share[m in events, p in parties]: num at m.day\n  rule base = (if p == ola then 1 else 0)\n  rule gift beats base = (if p == jan then 1 else 0) when m in gifts", "def share[p in parties]: num\n  rule base = (if p == ola then 1 else 0)".to_owned(), "LOAD-PARTS arrival rule share is not a num keyed by a movement and a party at its movement's day (a.tally:16)"),
            // rule-money
            ("def share[m in events, p in parties]: num at m.day", "def share[m in events, p in parties]: money PLN at m.day".to_owned(), "LOAD-PARTS arrival rule share is not a num keyed by a movement and a party at its movement's day (a.tally:16)"),
            // rule-no-at
            ("def share[m in events, p in parties]: num at m.day", "def share[m in events, p in parties]: num".to_owned(), "LOAD-PARTS arrival rule share is not a num keyed by a movement and a party at its movement's day (a.tally:16)"),
            // rule-at-paren
            ("def share[m in events, p in parties]: num at m.day", "def share[m in events, p in parties]: num at (m.day)".to_owned(), "loaded"),
            // rule-at-other
            ("def share[m in events, p in parties]: num at m.day", "def share[m in events, p in parties]: num at day".to_owned(), "LOAD-PARTS arrival rule share is not a num keyed by a movement and a party at its movement's day (a.tally:16)"),
            // rule-subkinds
            ("def share[m in events, p in parties]: num at m.day", "def share[m in gifts, p in persons]: num at m.day".to_owned(), "loaded"),
            // rule-key-index
            ("def share[m in events, p in parties]: num at m.day", "index ks = [a1, a2]\n\ndef share[m in ks, p in parties]: num at m.day".to_owned(), "LOAD-PARTS arrival rule share is not a num keyed by a movement and a party at its movement's day (a.tally:16)"),
            // rule-ties
            ("  owned by share", "  owned by share ties by (if p == ola then 0 else 1)".to_owned(), "loaded"),
            // rule-ties-unknown
            ("  owned by share", "  owned by share ties by zz".to_owned(), "loaded"),
            // takes-dup
            ("  takes k for w order", "  takes w for w order".to_owned(), "LOAD-DUP w is declared twice (takes w for w) (a.tally:18)"),
            // takes-v-unknown
            ("  takes k for w order", "  takes k for w v nope order".to_owned(), "LOAD-NAME takes of pots: v nope names no version (a.tally:18)"),
            // takes-v
            ("  takes k for w order", "  takes k for w v card_2026 order".to_owned(), "loaded"),
            // takes-shadow
            ("  takes k for w order", "  takes amt for w order".to_owned(), "LOAD-SHADOW amt shadows a top-level id (a.tally:18)"),
            // takes-shadow-w
            ("  takes k for w order", "  takes k for day order".to_owned(), "LOAD-SHADOW day shadows a top-level id (a.tally:18)"),
            // takes-term-unknown
            ("  takes k for w order (if k.owner == ola then 0 else 1) prorata ties by (if k.owner == ola then 0 else 1)", "  takes k for w order zz".to_owned(), "loaded"),
            // takes-batch-day
            ("  takes k for w order (if k.owner == ola then 0 else 1) prorata ties by (if k.owner == ola then 0 else 1)", "  takes k for w order k.batch.day".to_owned(), "loaded"),
            // takes-field
            ("  takes k for w order (if k.owner == ola then 0 else 1) prorata ties by (if k.owner == ola then 0 else 1)", "  takes k for w order k.nope".to_owned(), "LOAD-FIELD nope is not a field of (owner key parties, batch key events) (a.tally:18)"),
            // takes-tie-w
            ("  takes k for w order (if k.owner == ola then 0 else 1) prorata ties by (if k.owner == ola then 0 else 1)", "  takes k for w order (if k.owner == ola then 0 else 1) prorata ties by w".to_owned(), "loaded"),
            // step-eur
            ("  owned by share\n  step minor(PLN)\n", "  owned by share\n  step minor(EUR)\n".to_owned(), "LOAD-UNIT money in an undeclared currency EUR (a.tally:17)"),
            // step-number
            ("  owned by share\n  step minor(PLN)\n", "  owned by share\n  step 0.01 PLN\n".to_owned(), "loaded"),
            // step-unknown
            ("  owned by share\n  step minor(PLN)\n", "  owned by share\n  step zz\n".to_owned(), "loaded"),
            // owns
            ("input day: date", "input day: date\n\ninput owns[p in parties, x in places]: num".to_owned(), "LOAD-PARTS owns[ola, pot]: pot keeps parts (a.tally:65)"),
            // of-amt
            ("  amt = 100.00 PLN \"the card\"", "  amt of ola = 100.00 PLN \"the card\"".to_owned(), "LOAD-PARTS of on a row of amt (a.tally:61)"),
            // of-konto
            ("  opening[konto] = 5.00 PLN at 2026-01-01 start \"the card\"", "  opening[konto] = 5.00 PLN at 2026-01-01 start \"the card\"\n  opening[konto] of ola = 5.00 PLN at 2026-01-01 start \"the card\"".to_owned(), "LOAD-PARTS of ola at konto, which keeps no labels of its sort (a.tally:67)"),
            // of-batch-at-pot
            ("  opening[pot] of jan = 20.00 PLN at 2026-01-01 start \"the card\"", "  opening[pot] of dep = 20.00 PLN at 2026-01-01 start \"the card\"".to_owned(), "LOAD-PARTS of dep at pot, which keeps no labels of its sort (a.tally:65)"),
            // of-pair-at-pot
            ("  opening[pot] of jan = 20.00 PLN at 2026-01-01 start \"the card\"", "  opening[pot] of (jan, dep) = 20.00 PLN at 2026-01-01 start \"the card\"".to_owned(), "LOAD-PARTS of (jan, dep) at pot, which keeps no labels of its sort (a.tally:65)"),
            // of-batch-at-lot
            ("  opening[lot] = 0 PLN at 2026-01-01 start \"the card\"", "  opening[lot] = 10.00 PLN at 2026-01-01 start \"the card\"\n  opening[lot] of dep = 10.00 PLN at 2026-01-01 start \"the card\"".to_owned(), "loaded"),
            // of-party-at-lot
            ("  opening[lot] = 0 PLN at 2026-01-01 start \"the card\"", "  opening[lot] = 10.00 PLN at 2026-01-01 start \"the card\"\n  opening[lot] of ola = 10.00 PLN at 2026-01-01 start \"the card\"".to_owned(), "LOAD-PARTS of ola at lot, which keeps no labels of its sort (a.tally:68)"),
            // no total row at all: refcore loads it (it skips an input with no total row);
            // the spec wins (#75), L §5.19 and §8.3's form
            ("  opening[pot] = 30.00 PLN at 2026-01-01 start \"the card\"\n  opening[pot] of ola = 10.00 PLN at 2026-01-01 start \"the card\"\n  opening[pot] of jan = 20.00 PLN at 2026-01-01 start \"the card\"\n  opening[konto] = 5.00 PLN at 2026-01-01 start \"the card\"\n  opening[lot] = 0 PLN at 2026-01-01 start \"the card\"", "  opening[pot] of ola = 10.00 PLN at 2026-01-01 start \"the card\"\n  opening[pot] of jan = 20.00 PLN at 2026-01-01 start \"the card\"".to_owned(), "LOAD-PARTS the parts of pot at 2026-01-01 start have no total in card_2026 (a.tally:63)"),
            // no-total-other-instant
            ("  opening[pot] of jan = 20.00 PLN at 2026-01-01 start \"the card\"", "  opening[pot] of jan = 20.00 PLN at 2026-01-01 end \"the card\"".to_owned(), "LOAD-PARTS the parts of pot at 2026-01-01 end have no total in card_2026 (a.tally:65)"),
            // total-none
            ("  opening[pot] = 30.00 PLN at 2026-01-01 start \"the card\"", "  opening[pot] = none at 2026-01-01 start \"the card\"".to_owned(), "LOAD-PARTS the parts of pot at 2026-01-01 start have no total in card_2026 (a.tally:64)"),
            // below
            ("  opening[pot] of jan = 20.00 PLN at 2026-01-01 start \"the card\"", "  opening[pot] of jan = -20.00 PLN at 2026-01-01 start \"the card\"".to_owned(), "LOAD-PARTS the stated part of jan at pot is below 0 (a.tally:65)"),
            // overlap
            ("  opening[pot] of jan = 20.00 PLN at 2026-01-01 start \"the card\"", "  opening[pot] of ola = 20.00 PLN at 2026-01-01 start \"the card\"".to_owned(), "LOAD-PARTS the stated parts ola and ola of pot overlap (a.tally:65)"),
            // over
            ("  opening[pot] of jan = 20.00 PLN at 2026-01-01 start \"the card\"", "  opening[pot] of jan = 25.00 PLN at 2026-01-01 start \"the card\"".to_owned(), "LOAD-PARTS the stated parts of pot sum to 35.00 PLN, over its total 30.00 PLN (a.tally:65)"),
            // total-hole
            ("  opening[pot] = 30.00 PLN at 2026-01-01 start \"the card\"", "  opening[pot] = ?\"how much\" at 2026-01-01 start \"the card\"".to_owned(), "loaded"),
            // part-hole
            ("  opening[pot] of jan = 20.00 PLN at 2026-01-01 start \"the card\"", "  opening[pot] of jan = ?\"how much\" at 2026-01-01 start \"the card\"".to_owned(), "loaded"),
            // label-unknown
            ("  opening[pot] of jan = 20.00 PLN at 2026-01-01 start \"the card\"", "  opening[pot] of zz = 20.00 PLN at 2026-01-01 start \"the card\"".to_owned(), "loaded"),
            // label-unknown-below
            ("  opening[pot] of jan = 20.00 PLN at 2026-01-01 start \"the card\"", "  opening[pot] of zz = -20.00 PLN at 2026-01-01 start \"the card\"".to_owned(), "LOAD-PARTS the stated part of zz at pot is below 0 (a.tally:65)"),
            // lot-overlap
            ("  opening[lot] = 0 PLN at 2026-01-01 start \"the card\"", "  opening[lot] = 10.00 PLN at 2026-01-01 start \"the card\"\n  opening[lot] of dep = 5.00 PLN at 2026-01-01 start \"the card\"\n  opening[lot] of dep = 5.00 PLN at 2026-01-01 start \"the card\"".to_owned(), "LOAD-PARTS the stated parts dep and dep of lot overlap (a.tally:69)"),
            // read-of-type
            ("ask q: bal(pot, 2026-12-31) of p for p in parties on 2026-12-31", "ask q: bal(pot, 2026-12-31) of p for p in parties on 2026-12-31\n\nask q2: bal(x, 2026-12-31) of ola for x in lots on 2026-12-31".to_owned(), "LOAD-PARTS of ola at lots, which keeps no labels of its sort (a.tally:51)"),
            // read-of-type-ok
            ("ask q: bal(pot, 2026-12-31) of p for p in parties on 2026-12-31", "ask q: bal(pot, 2026-12-31) of p for p in parties on 2026-12-31\n\nask q2: bal(x, 2026-12-31) of dep for x in lots on 2026-12-31".to_owned(), "loaded"),
            // read-of-plain-type
            ("ask q: bal(pot, 2026-12-31) of p for p in parties on 2026-12-31", "ask q: bal(pot, 2026-12-31) of p for p in parties on 2026-12-31\n\nask q2: bal(x, 2026-12-31) of ola for x in accounts on 2026-12-31".to_owned(), "loaded"),
            // read-of-literal
            ("ask q: bal(pot, 2026-12-31) of p for p in parties on 2026-12-31", "ask q: bal(pot, 2026-12-31) of p for p in parties on 2026-12-31\n\nask q2: bal(lot, 2026-12-31) of ola".to_owned(), "LOAD-PARTS of ola at lot, which keeps no labels of its sort (a.tally:51)"),
            // arrival-end
            ("  rule base = (if p == ola then 1 else 0)", "  rule base = (if p == ola then 1 else 0) when bal(konto, m.day) > 0".to_owned(), "LOAD-CYCLE arrival rule share reads bal(konto, m.day): the end of its arrival's day (a.tally:38)"),
            // arrival-start
            ("  rule base = (if p == ola then 1 else 0)", "  rule base = (if p == ola then 1 else 0) when bal(konto, m.day start) > 0".to_owned(), "loaded"),
            // arrival-later
            ("  rule base = (if p == ola then 1 else 0)", "  rule base = (if p == ola then 1 else 0) when bal(konto, m.day + 1 day start) > 0".to_owned(), "LOAD-CYCLE arrival rule share reads bal(konto, m.day + 1 day start): a day after its arrival's (a.tally:38)"),
            // arrival-earlier
            ("  rule base = (if p == ola then 1 else 0)", "  rule base = (if p == ola then 1 else 0) when bal(konto, m.day - 1 day) > 0".to_owned(), "loaded"),
        ];
        for (old, new, expected) in cases {
            assert!(PARTS.contains(old), "{old} is in the base");
            let mut text = PARTS.replacen(old, &new, 1);
            if new.contains("input owns") {
                let day = "  day = 2026-02-10 \"the card\"";
                text = text.replacen(day, &format!("{day}\n  owns[ola, pot] = 1 \"the card\""), 1);
            }
            assert_eq!(refusal(&text), expected, "{new}");
        }
    }

    #[test]
    fn a_def_a_takes_order_reads_is_read_and_an_ask_over_parts_is_not_built_yet() {
        let order = "order (if k.owner == ola then 0 else 1) prorata";
        let day = "input day: date";
        assert!(
            PARTS.contains(order) && PARTS.contains(day),
            "the base's lines"
        );
        let text = PARTS.replacen(order, "order prio[k.owner] prorata", 1).replacen(
            day,
            "input day: date\n\ndef prio[p in parties]: num = (if p == ola then 0 else 1)\n\ndef idle: num = 1",
            1,
        );
        let m = load_one(&text).expect("it loads");
        let warned: Vec<&str> = m.warnings.iter().map(|(_, w)| w.as_str()).collect();
        assert_eq!(
            warned,
            [
                "def idle is read by nothing",
                "place konto is read by nothing"
            ],
            "refcore's WARN-UNREAD lines: prio is read by the takes order, share by the owned clause"
        );
        assert_eq!(first_line(PARTS), None, "M5b walks the parts");
    }

    /// A reality with a recurrence guarded by its rules' conditions, defs that state their law
    /// dates, a band, a plan, a schedule and a decision: each case one or more edits of it.
    const GRAPH: &str = "model g
  tally 2
  on 2026-03-01
  start 2026-01-01
  end 2026-12-31

source card \"an invented card\"

unit PLN: currency minor 0.01

kind wages: event certain
  leg cash: PLN

index qs = [q1, q2]

index gm = month 2026-02..2026-03

input amt: money PLN

input day: date

input rate[k in qs]: num

input cal: calendar

band tax(x: money PLN): num

place konto: accounts PLN lives 2026-01-01..

place safe: accounts PLN lives 2026-01-01..

place world: outside lives 1900-01-01..

def acc[m in months]: num
  rule base = rate[q1]
  rule step beats base = acc[m - 1] + rate[q2] when pos(m) > 1

def fee: money PLN = amt at day

def levy: num = tax(amt) at day

move pay[m in gm]: wages
  on start_of(m)
  leg cash from world to konto amount amt

move rent[m in gm]: transfers
  on schedule(m, 1, unadjusted, cal)
  leg cash from konto to world amount amt

move sweep[m in gm]: transfers
  on end_of(m)
  reads konto
  leg cash from konto to safe amount bal(konto, end_of(m) - 1 day)

ask q: fee, levy, acc[2026-02], bal(konto, 2026-12-31)

version card_2026
  cite card
  governs always
  known 2026-01-01
  amt = 100.00 PLN \"the card\"
  day = 2026-02-10 \"the card\"
  rate[q1] = 1 \"the card\"
  rate[q2] = 2 \"the card\"
  cal = calendar(weekends [sat, sun]) \"the card\"
  tax: [0 PLN, inf) = 0 \"the card\"
  opening[konto] = 500.00 PLN at 2026-01-01 start \"the card\"
  opening[safe] = 0 PLN at 2026-01-01 start \"the card\"
";

    #[test]
    fn the_item_graph_s_checks_refuse_as_refcore_refuses() {
        let cases: &[(&[(&str, &str)], &str)] = &[
            // base
            (&[], "loaded"),
            // guard
            (
                &[(
                    "  rule step beats base = acc[m - 1] + rate[q2] when pos(m) > 1",
                    "  rule step beats base = acc[m - 1] + rate[q2]",
                )],
                "LOAD-GUARD acc[m - 1] is a recurrence read with no condition on m or pos(m) guarding it (a.tally:36)",
            ),
            // guard-later
            (
                &[(
                    "  rule step beats base = acc[m - 1] + rate[q2] when pos(m) > 1",
                    "  rule step beats base = acc[m + 1] + rate[q2]",
                )],
                "LOAD-GUARD acc[m + 1] is a recurrence read with no condition on m or pos(m) guarding it (a.tally:36)",
            ),
            // guard-by-beater
            (
                &[("  rule base = rate[q1]", "  rule base = acc[m - 1]")],
                "loaded",
            ),
            // guard-if
            (
                &[(
                    "  rule step beats base = acc[m - 1] + rate[q2] when pos(m) > 1",
                    "  rule step beats base = (if pos(m) > 1 then acc[m - 1] else rate[q1]) + rate[q2]",
                )],
                "loaded",
            ),
            // guard-and
            (
                &[(
                    "  rule step beats base = acc[m - 1] + rate[q2] when pos(m) > 1",
                    "  rule step beats base = rate[q2] when pos(m) > 1 and acc[m - 1] > 0",
                )],
                "loaded",
            ),
            // guard-and-left
            (
                &[(
                    "  rule step beats base = acc[m - 1] + rate[q2] when pos(m) > 1",
                    "  rule step beats base = rate[q2] when acc[m - 1] > 0 and pos(m) > 1",
                )],
                "loaded",
            ),
            // both
            (
                &[(
                    "  rule step beats base = acc[m - 1] + rate[q2] when pos(m) > 1",
                    "  rule step beats base = acc[m - 1] + acc[m + 1] when pos(m) > 1",
                )],
                "LOAD-CYCLE acc reads itself both earlier and later on months (a.tally:36)",
            ),
            // not-recurrence
            (
                &[(
                    "def fee: money PLN = amt at day",
                    "def fee: money PLN = amt at day\n\ndef lag[m in months]: num = acc[m - 1]",
                )],
                "loaded",
            ),
            // mutual
            (
                &[
                    (
                        "def fee: money PLN = amt at day",
                        "def fee: money PLN = amt at day\n\ndef lag[m in months]: num = acc[m - 1]",
                    ),
                    (
                        "  rule step beats base = acc[m - 1] + rate[q2] when pos(m) > 1",
                        "  rule step beats base = lag[m] + rate[q2] when pos(m) > 1",
                    ),
                ],
                "LOAD-GUARD acc[m - 1] is a recurrence read with no condition on m or pos(m) guarding it (a.tally:40)",
            ),
            // dated-move
            (
                &[(
                    "  opening[safe] = 0 PLN at 2026-01-01 start \"the card\"",
                    "  opening[safe] = 0 PLN at 2026-01-01 start \"the card\"\n\nversion card_b\n  cite card\n  governs 2026-06..\n  known 2026-02-01\n  replace amt = 200.00 PLN \"a raise\"",
                )],
                "LOAD-LAWDATE pay reads law-dated facts and states no at (a.tally:42)",
            ),
            // dated-move-at
            (
                &[
                    (
                        "  opening[safe] = 0 PLN at 2026-01-01 start \"the card\"",
                        "  opening[safe] = 0 PLN at 2026-01-01 start \"the card\"\n\nversion card_b\n  cite card\n  governs 2026-06..\n  known 2026-02-01\n  replace amt = 200.00 PLN \"a raise\"",
                    ),
                    ("  on start_of(m)", "  on start_of(m)\n  at start_of(m)"),
                    (
                        "  on schedule(m, 1, unadjusted, cal)",
                        "  on schedule(m, 1, unadjusted, cal)\n  at start_of(m)",
                    ),
                ],
                "loaded",
            ),
            // dated-def
            (
                &[
                    (
                        "  opening[safe] = 0 PLN at 2026-01-01 start \"the card\"",
                        "  opening[safe] = 0 PLN at 2026-01-01 start \"the card\"\n\nversion card_b\n  cite card\n  governs 2026-06..\n  known 2026-02-01\n  replace amt = 200.00 PLN \"a raise\"",
                    ),
                    (
                        "def fee: money PLN = amt at day",
                        "def fee: money PLN = amt",
                    ),
                    (
                        "  leg cash from world to konto amount amt",
                        "  leg cash from world to konto amount fee",
                    ),
                    (
                        "  leg cash from konto to world amount amt",
                        "  leg cash from konto to world amount fee",
                    ),
                ],
                "LOAD-LAWDATE fee reads law-dated facts and states no at (a.tally:38)",
            ),
            // reader
            (
                &[(
                    "def fee: money PLN = amt at day",
                    "def fee: money PLN = amt at reader",
                )],
                "LOAD-LAWDATE ask q reaches an at reader def without law (a.tally:55)",
            ),
            // reader-law
            (
                &[
                    (
                        "def fee: money PLN = amt at day",
                        "def fee: money PLN = amt at reader",
                    ),
                    (
                        "ask q: fee, levy, acc[2026-02], bal(konto, 2026-12-31)",
                        "ask q: fee, levy, acc[2026-02], bal(konto, 2026-12-31) law 2026-02-01",
                    ),
                ],
                "loaded",
            ),
            // at-reader
            (
                &[(
                    "def fee: money PLN = amt at day",
                    "def fee: money PLN = amt at stamp\n\ndef stamp: date = day at reader",
                )],
                "LOAD-LAWDATE ask q reaches fee, whose at reads law-dated facts at its reader's law date, without law (L §4.3) (a.tally:57)",
            ),
            // at-reader-law
            (
                &[
                    (
                        "def fee: money PLN = amt at day",
                        "def fee: money PLN = amt at stamp\n\ndef stamp: date = day at reader",
                    ),
                    (
                        "ask q: fee, levy, acc[2026-02], bal(konto, 2026-12-31)",
                        "ask q: fee, levy, acc[2026-02], bal(konto, 2026-12-31) law 2026-02-01",
                    ),
                ],
                "loaded",
            ),
            // direct-input
            (
                &[
                    (
                        "input cal: calendar",
                        "input cal: calendar\n\ninput spare: num",
                    ),
                    (
                        "  opening[safe] = 0 PLN at 2026-01-01 start \"the card\"",
                        "  opening[safe] = 0 PLN at 2026-01-01 start \"the card\"\n  spare = 1 governs 2026-01..2026-06 \"the card\"\n  spare = -1 governs 2026-07..2026-12 \"the card\"",
                    ),
                    (
                        "ask q: fee, levy, acc[2026-02], bal(konto, 2026-12-31)",
                        "ask q: fee, levy, acc[2026-02], bal(konto, 2026-12-31), spare",
                    ),
                ],
                "LOAD-LAWDATE ask q reads law-dated spare directly, without law (a.tally:57)",
            ),
            // direct-input-law
            (
                &[
                    (
                        "input cal: calendar",
                        "input cal: calendar\n\ninput spare: num",
                    ),
                    (
                        "  opening[safe] = 0 PLN at 2026-01-01 start \"the card\"",
                        "  opening[safe] = 0 PLN at 2026-01-01 start \"the card\"\n  spare = 1 governs 2026-01..2026-06 \"the card\"\n  spare = -1 governs 2026-07..2026-12 \"the card\"",
                    ),
                    (
                        "ask q: fee, levy, acc[2026-02], bal(konto, 2026-12-31)",
                        "ask q: fee, levy, acc[2026-02], bal(konto, 2026-12-31), spare law 2026-02-01",
                    ),
                ],
                "loaded",
            ),
            // direct-band
            (
                &[
                    ("  tax: [0 PLN, inf) = 0 \"the card\"", ""),
                    (
                        "  opening[safe] = 0 PLN at 2026-01-01 start \"the card\"",
                        "  opening[safe] = 0 PLN at 2026-01-01 start \"the card\"\n\nversion bands\n  cite card\n  governs 2026-01..2026-12\n  known 2026-01-01\n  tax: [0 PLN, inf) = 0 \"the card\"",
                    ),
                    (
                        "ask q: fee, levy, acc[2026-02], bal(konto, 2026-12-31)",
                        "ask q: fee, levy, acc[2026-02], bal(konto, 2026-12-31), tax(amt)",
                    ),
                ],
                "LOAD-LAWDATE ask q reads law-dated tax directly, without law (a.tally:55)",
            ),
            // band-def
            (
                &[
                    ("  tax: [0 PLN, inf) = 0 \"the card\"", ""),
                    (
                        "  opening[safe] = 0 PLN at 2026-01-01 start \"the card\"",
                        "  opening[safe] = 0 PLN at 2026-01-01 start \"the card\"\n\nversion bands\n  cite card\n  governs 2026-01..2026-12\n  known 2026-01-01\n  tax: [0 PLN, inf) = 0 \"the card\"",
                    ),
                    (
                        "def levy: num = tax(amt) at day",
                        "def levy: num = tax(amt)",
                    ),
                ],
                "LOAD-LAWDATE levy reads law-dated facts and states no at (a.tally:40)",
            ),
            // def-no-at
            (
                &[
                    (
                        "input cal: calendar",
                        "input cal: calendar\n\ninput spare: num",
                    ),
                    (
                        "  opening[safe] = 0 PLN at 2026-01-01 start \"the card\"",
                        "  opening[safe] = 0 PLN at 2026-01-01 start \"the card\"\n  spare = 1 governs 2026-01..2026-06 \"the card\"\n  spare = -1 governs 2026-07..2026-12 \"the card\"",
                    ),
                    (
                        "def fee: money PLN = amt at day",
                        "def fee: money PLN = amt at day\n\ndef lawd: num = spare",
                    ),
                ],
                "LOAD-LAWDATE lawd reads law-dated facts and states no at (a.tally:42)",
            ),
            // move-at-reader
            (
                &[
                    ("  on start_of(m)", "  on start_of(m)\n  at stamp"),
                    (
                        "def fee: money PLN = amt at day",
                        "def fee: money PLN = amt at day\n\ndef stamp: date = day at reader",
                    ),
                ],
                "LOAD-LAWDATE pay: its at reads stamp, which takes its law date from its reader (a.tally:44)",
            ),
            // move-at-input
            (
                &[
                    (
                        "input cal: calendar",
                        "input cal: calendar\n\ninput spare: num",
                    ),
                    (
                        "  opening[safe] = 0 PLN at 2026-01-01 start \"the card\"",
                        "  opening[safe] = 0 PLN at 2026-01-01 start \"the card\"\n  spare = 1 governs 2026-01..2026-06 \"the card\"\n  spare = -1 governs 2026-07..2026-12 \"the card\"",
                    ),
                    (
                        "  on start_of(m)",
                        "  on start_of(m)\n  at if spare > 0 then start_of(m) else end_of(m)",
                    ),
                ],
                "LOAD-LAWDATE move pay's at reads law-dated spare (a.tally:44)",
            ),
            // move-at-band
            (
                &[
                    ("  tax: [0 PLN, inf) = 0 \"the card\"", ""),
                    (
                        "  opening[safe] = 0 PLN at 2026-01-01 start \"the card\"",
                        "  opening[safe] = 0 PLN at 2026-01-01 start \"the card\"\n\nversion bands\n  cite card\n  governs 2026-01..2026-12\n  known 2026-01-01\n  tax: [0 PLN, inf) = 0 \"the card\"",
                    ),
                    (
                        "  on start_of(m)",
                        "  on start_of(m)\n  at if tax(amt) > 0 then start_of(m) else end_of(m)",
                    ),
                ],
                "LOAD-LAWDATE move pay's at reads law-dated tax (a.tally:42)",
            ),
            // plan-reads
            (
                &[(
                    "  leg cash from world to konto amount amt",
                    "  leg cash from world to konto amount bal(konto, start_of(m))",
                )],
                "LOAD-READS pay reaches a running read or projection of konto without reads konto (a.tally:42)",
            ),
            // plan-reads-def
            (
                &[
                    (
                        "def fee: money PLN = amt at day",
                        "def fee: money PLN = amt at day\n\ndef seen: money PLN = bal(safe, day)",
                    ),
                    (
                        "  leg cash from world to konto amount amt",
                        "  leg cash from world to konto amount seen",
                    ),
                ],
                "LOAD-READS pay reaches a running read or projection of safe without reads safe (a.tally:44)",
            ),
            // day-reads
            (
                &[(
                    "  on end_of(m)",
                    "  on if bal(konto, day) > 0 PLN then end_of(m) else start_of(m)",
                )],
                "LOAD-READS sweep: its day reads running state (konto); a decision's day reads no running state (a.tally:50)",
            ),
            // undeclared
            (
                &[(
                    "  leg cash from konto to safe amount bal(konto, end_of(m) - 1 day)",
                    "  leg cash from konto to safe amount bal(safe, end_of(m) - 1 day)",
                )],
                "LOAD-READS sweep reaches a running read or projection of safe without reads safe (a.tally:50)",
            ),
            // never-read
            (
                &[(
                    "  leg cash from konto to safe amount bal(konto, end_of(m) - 1 day)",
                    "  leg cash from konto to safe amount amt",
                )],
                "LOAD-READS sweep declares reads konto and never reads it (a.tally:50)",
            ),
            // balnow-def
            (
                &[
                    (
                        "def fee: money PLN = amt at day",
                        "def fee: money PLN = amt at day\n\ndef now: money PLN = bal(konto)",
                    ),
                    (
                        "ask q: fee, levy, acc[2026-02], bal(konto, 2026-12-31)",
                        "ask q: fee, levy, acc[2026-02], bal(konto, 2026-12-31), now",
                    ),
                ],
                "LOAD-READS now holds bal(x) with no day: a running read outside a decision and its defs (a.tally:40)",
            ),
            // balnow-decision
            (
                &[
                    (
                        "def fee: money PLN = amt at day",
                        "def fee: money PLN = amt at day\n\ndef now: money PLN = bal(konto)",
                    ),
                    (
                        "  leg cash from konto to safe amount bal(konto, end_of(m) - 1 day)",
                        "  leg cash from konto to safe amount now",
                    ),
                ],
                "loaded",
            ),
            // after-cut: a balance reading stands at its day's start or end; `after m` is cut
            // (tally 2.2, S-3)
            (
                &[
                    (
                        "  opening[safe] = 0 PLN at 2026-01-01 start \"the card\"",
                        "  opening[safe] = 0 PLN at 2026-01-01 start \"the card\"\n  stated[konto] = 400.00 PLN after sweep[2026-02] \"the card\"",
                    ),
                    ("  known 2026-01-01", "  known 2026-01-01\n  anchor konto"),
                ],
                "LOAD-PARSE cannot parse: expected end of line, got after (a.tally:70)",
            ),
            // seen-own
            (
                &[(
                    "  leg cash from konto to safe amount bal(konto, end_of(m) - 1 day)",
                    "  leg cash from konto to safe amount bal(konto, add_days(end_of(m), 0))",
                )],
                "LOAD-CYCLE sweep[2026-02] on 2026-03-01 reads bal(konto, add_days(end_of(m), 0)) = 2026-03-01, its own day: its own result or its future (write the projection) (a.tally:50)",
            ),
            // seen-later
            (
                &[(
                    "  leg cash from konto to safe amount bal(konto, end_of(m) - 1 day)",
                    "  leg cash from konto to safe amount bal(konto, add_days(end_of(m), 1))",
                )],
                "LOAD-CYCLE sweep[2026-02] on 2026-03-01 reads bal(konto, add_days(end_of(m), 1)) = 2026-03-02, a later day: its own result or its future (write the projection) (a.tally:50)",
            ),
            // seen-start
            (
                &[(
                    "  leg cash from konto to safe amount bal(konto, end_of(m) - 1 day)",
                    "  leg cash from konto to safe amount bal(konto, add_days(end_of(m), 0) start)",
                )],
                "loaded",
            ),
            // seen-earlier
            (
                &[(
                    "  leg cash from konto to safe amount bal(konto, end_of(m) - 1 day)",
                    "  leg cash from konto to safe amount bal(konto, add_days(end_of(m), -1))",
                )],
                "loaded",
            ),
            // unseen
            (
                &[(
                    "  leg cash from konto to safe amount bal(konto, end_of(m) - 1 day)",
                    "  leg cash from konto to safe amount bal(konto, day)",
                )],
                "loaded",
            ),
            // schedule-none
            (
                &[(
                    "  on schedule(m, 1, unadjusted, cal)",
                    "  on schedule(m, 0, unadjusted, cal)",
                )],
                "LOAD-SCHEDULE schedule schedule(m, 0, unadjusted, cal) (the day of rent) gives no date in the run (a.tally:46)",
            ),
            // schedule-paren
            (
                &[(
                    "  on schedule(m, 1, unadjusted, cal)",
                    "  on (schedule(m, 0, unadjusted, cal))",
                )],
                "LOAD-SCHEDULE schedule schedule(m, 0, unadjusted, cal) (the day of rent) gives no date in the run (a.tally:46)",
            ),
            // schedule-rolled
            (
                &[(
                    "  on schedule(m, 1, unadjusted, cal)",
                    "  on schedule(m, 0, following, cal)",
                )],
                "LOAD-SCHEDULE schedule schedule(m, 0, following, cal) (the day of rent) gives no date in the run (a.tally:46)",
            ),
            // schedule-some
            (
                &[
                    (
                        "index gm = month 2026-02..2026-03",
                        "index gm = month 2026-02..2026-03\n\nindex dd = int 30..31",
                    ),
                    (
                        "move rent[m in gm]: transfers",
                        "move rent[m in gm, d in dd]: transfers",
                    ),
                    (
                        "  on schedule(m, 1, unadjusted, cal)",
                        "  on schedule(m, d, unadjusted, cal)",
                    ),
                ],
                "loaded",
            ),
            // schedule-every-none
            (
                &[
                    (
                        "index gm = month 2026-02..2026-03",
                        "index gm = month 2026-02..2026-03\n\nindex dd = int 30..31\n\nindex fm = month 2026-02..2026-02",
                    ),
                    (
                        "move rent[m in gm]: transfers",
                        "move rent[m in fm, d in dd]: transfers",
                    ),
                    (
                        "  on schedule(m, 1, unadjusted, cal)",
                        "  on schedule(m, d, unadjusted, cal)",
                    ),
                ],
                "LOAD-SCHEDULE schedule schedule(m, d, unadjusted, cal) (the day of rent) gives no date in the run (a.tally:50)",
            ),
            // schedule-unseen
            (
                &[
                    (
                        "input cal: calendar",
                        "input cal: calendar\n\ninput rd: int",
                    ),
                    (
                        "  on schedule(m, 1, unadjusted, cal)",
                        "  on schedule(m, rd, unadjusted, cal)",
                    ),
                    (
                        "  opening[safe] = 0 PLN at 2026-01-01 start \"the card\"",
                        "  opening[safe] = 0 PLN at 2026-01-01 start \"the card\"\n  rd = 0 \"the card\"",
                    ),
                ],
                "loaded",
            ),
            // schedule-anchored
            (
                &[
                    (
                        "index gm = month 2026-02..2026-03",
                        "index gm = month 2026-02..2026-03\n\nindex am = month 2026-02..2026-03 from 15",
                    ),
                    (
                        "move rent[m in gm]: transfers",
                        "move rent[m in am]: transfers",
                    ),
                ],
                "LOAD-DOMAIN schedule of a key of the anchored index am has no meaning (a.tally:49)",
            ),
            // schedule-year
            (
                &[
                    (
                        "index gm = month 2026-02..2026-03",
                        "index gm = month 2026-02..2026-03\n\nindex ys = year 2026..2026",
                    ),
                    (
                        "move rent[m in gm]: transfers",
                        "move rent[m in ys]: transfers",
                    ),
                ],
                "LOAD-UNIT schedule takes a month, not key ys (a.tally:49)",
            ),
            // schedule-roll
            (
                &[(
                    "  on schedule(m, 1, unadjusted, cal)",
                    "  on schedule(m, 1, half-up, cal)",
                )],
                "LOAD-UNIT half-up is not a roll code (a.tally:47)",
            ),
            // schedule-calendar
            (
                &[(
                    "  on schedule(m, 1, unadjusted, cal)",
                    "  on schedule(m, 1, unadjusted, day)",
                )],
                "LOAD-UNIT schedule: the calendar is date (a.tally:47)",
            ),
            // schedule-arity
            (
                &[(
                    "  on schedule(m, 1, unadjusted, cal)",
                    "  on schedule(m, 1, unadjusted)",
                )],
                "LOAD-PARSE cannot parse: schedule takes 4 arguments (a.tally:47)",
            ),
            // day-of-anchored
            (
                &[
                    (
                        "index gm = month 2026-02..2026-03",
                        "index gm = month 2026-02..2026-03\n\nindex am = month 2026-02..2026-03 from 15",
                    ),
                    ("move pay[m in gm]: wages", "move pay[m in am]: wages"),
                    ("  on start_of(m)", "  on day_of(m, 1)"),
                ],
                "LOAD-DOMAIN day_of of a key of the anchored index am has no meaning (a.tally:45)",
            ),
            // order-guard-lawdate
            (
                &[
                    (
                        "  rule step beats base = acc[m - 1] + rate[q2] when pos(m) > 1",
                        "  rule step beats base = acc[m - 1] + rate[q2]",
                    ),
                    (
                        "input cal: calendar",
                        "input cal: calendar\n\ninput spare: num",
                    ),
                    (
                        "  opening[safe] = 0 PLN at 2026-01-01 start \"the card\"",
                        "  opening[safe] = 0 PLN at 2026-01-01 start \"the card\"\n  spare = 1 governs 2026-01..2026-06 \"the card\"\n  spare = -1 governs 2026-07..2026-12 \"the card\"",
                    ),
                    (
                        "def fee: money PLN = amt at day",
                        "def fee: money PLN = amt at day\n\ndef lawd: num = spare",
                    ),
                ],
                "LOAD-GUARD acc[m - 1] is a recurrence read with no condition on m or pos(m) guarding it (a.tally:38)",
            ),
            // order-reads-lawdate
            (
                &[
                    (
                        "  opening[safe] = 0 PLN at 2026-01-01 start \"the card\"",
                        "  opening[safe] = 0 PLN at 2026-01-01 start \"the card\"\n\nversion card_b\n  cite card\n  governs 2026-06..\n  known 2026-02-01\n  replace amt = 200.00 PLN \"a raise\"",
                    ),
                    (
                        "  leg cash from world to konto amount amt",
                        "  leg cash from world to konto amount bal(konto, start_of(m))",
                    ),
                ],
                "LOAD-READS pay reaches a running read or projection of konto without reads konto (a.tally:42)",
            ),
        ];
        for &(edits, expected) in cases {
            let mut text = GRAPH.to_owned();
            for &(old, new) in edits {
                assert!(text.contains(old), "{old} is in the text");
                text = text.replacen(old, new, 1);
            }
            assert_eq!(refusal(&text), expected, "{edits:?}");
        }
    }

    /// Two axes, one a rounding mode; a fill and a def reading its one output; a check, an
    /// explain and a readers-of ask; an ask pinning an axis option, an input, and an `as if`.
    const ASKS: &str = "model m
  tally 2
  on 2026-03-01
  start 2026-01-01
  end 2026-12-31

source card \"the card\"

unit PLN: currency minor 0.01

index qs = [q1, q2]

index ys = year 2026..2027

axis path_ax
  low \"a low path\"
  high \"a high path\"

axis rnd
  half-up \"half up\"
  down \"down\"

input amt: money PLN

input rate[q in qs]: num

input grow[a in path_ax]: num

input cap[q in qs]: money PLN

input need[q in qs]: money PLN

place konto: accounts PLN lives 2026-01-01..

fill share[y in ys]
  supply cap[s] for s in qs
  demand need[d] for d in qs
  arc s == d
  order pos(s), pos(d)

def total: money PLN
  rule base = amt

def scaled: num = rate[q1] * grow[path_ax]

def rounded: money PLN = round(amt, 1 PLN, rnd)

def taken[y in ys]: money PLN = share[y].taken[q1, q2]

version v1
  cite card
  governs always
  known 2026-01-01
  amt = 100.00
  rate[q1] = 2
  rate[q2] = 3
  grow[low] = 1
  grow[high] = 2
  cap[q1] = 10.00
  cap[q2] = 20.00
  need[q1] = 5.00
  need[q2] = 25.00
  opening[konto] = 0 PLN at 2026-01-01 start

ask qv: total, scaled with path_ax = low

ask qc: check total == amt

ask qe: explain total

ask qr: readers-of amt

ask qp: total with amt = 50

ask qa: total as if {amt = 20} law 2026-02-01

ask qt: taken[2026], rounded
";

    /// The first line a run of `text` prints for the ask its expected line `line` names, or
    /// `None` where the engine doesn't build what the run needs.
    fn ask_line(text: &str, line: &str) -> Option<String> {
        let (ask, _) = line.split_once(':')?;
        let given = vec![tally::Given {
            path: "a.tally".to_owned(),
            bytes: Some(text.as_bytes().to_vec()),
        }];
        let request = tally::Request::new(tally::Asks::Named(vec![ask.to_owned()]));
        match tally::run(tally::Files::new(given), &request) {
            Ok(answer) => answer.lines().first().cloned(),
            Err(_) => None,
        }
    }

    /// The base `base` with each edit applied once.
    fn edited(base: &str, edits: &[(&str, &str)]) -> String {
        let mut text = base.to_owned();
        for &(old, new) in edits {
            assert!(text.contains(old), "{old} is in the text");
            text = text.replacen(old, new, 1);
        }
        text
    }

    #[test]
    fn axes_fills_pins_and_ask_forms_are_checked_at_load_as_refcore_checks_them() {
        // The load probe's refusal ("loaded" when it loads clean), refcore's text.
        let probes: &[(&[(&str, &str)], &str)] = &[
            // base
            (&[], "loaded"),
            // axis-dup
            (
                &[(
                    "axis path_ax\n  low \"a low path\"\n  high \"a high path\"",
                    "axis path_ax\n  low \"a low path\"\n  low \"again\"",
                )],
                "LOAD-DUP a key entered twice in axis path_ax (a.tally:15)",
            ),
            // axis-key-id
            (
                &[(
                    "axis path_ax\n  low \"a low path\"\n  high \"a high path\"",
                    "axis path_ax\n  low \"a low path\"\n  high \"a high path\"\n\ninput low: num",
                )],
                "LOAD-KEY a key is also an id: low (an option of path_ax)",
            ),
            // axis-key
            (
                &[(
                    "def scaled: num = rate[q1] * grow[path_ax]",
                    "def scaled: num = rate[q1] * grow[high]",
                )],
                "loaded",
            ),
            // axis-key-unknown
            (
                &[(
                    "def scaled: num = rate[q1] * grow[path_ax]",
                    "def scaled: num = rate[q1] * grow[middle]",
                )],
                "LOAD-KEY middle is not a key of path_ax (a.tally:44)",
            ),
            // axis-other
            (
                &[(
                    "def scaled: num = rate[q1] * grow[path_ax]",
                    "def scaled: num = rate[q1] * grow[rnd]",
                )],
                "LOAD-KEY rnd is used as a key of path_ax (a.tally:44)",
            ),
            // axis-value
            (
                &[(
                    "def scaled: num = rate[q1] * grow[path_ax]",
                    "def scaled: bool = path_ax == low",
                )],
                "loaded",
            ),
            // axis-mode
            (
                &[
                    (
                        "axis path_ax\n  low \"a low path\"\n  high \"a high path\"",
                        "axis path_ax\n  low \"a low path\"\n  high \"a high path\"\n\naxis odd\n  half-up \"h\"\n  exact \"e\"",
                    ),
                    (
                        "def rounded: money PLN = round(amt, 1 PLN, rnd)",
                        "def rounded: money PLN = round(amt, 1 PLN, odd)",
                    ),
                ],
                "LOAD-UNIT axis odd is used as a mode, but exact is not a mode name (a.tally:50)",
            ),
            // axis-bind
            (
                &[(
                    "ask qv: total, scaled with path_ax = low",
                    "ask qv: total, scaled with path_ax = low\n\nask qb: sum(rate[q1] for a in path_ax)",
                )],
                "LOAD-DOMAIN a binding over the axis path_ax: a bind is over an index, a kind, a key list or a stepped range (L §5.6) (a.tally:67)",
            ),
            // forks
            (
                &[
                    (
                        "ask qv: total, scaled with path_ax = low",
                        "ask qv: total, scaled",
                    ),
                    (
                        "axis path_ax\n  low \"a low path\"\n  high \"a high path\"",
                        "axis path_ax\n  low \"a low path\"\n  high \"a high path\"\n\naxis ax0\n  a0 \"a\"\n  b0 \"b\"\n\naxis ax1\n  a1 \"a\"\n  b1 \"b\"\n\naxis ax2\n  a2 \"a\"\n  b2 \"b\"\n\naxis ax3\n  a3 \"a\"\n  b3 \"b\"\n\naxis ax4\n  a4 \"a\"\n  b4 \"b\"\n\naxis ax5\n  a5 \"a\"\n  b5 \"b\"",
                    ),
                    (
                        "def scaled: num = rate[q1] * grow[path_ax]",
                        "def scaled: num = rate[q1] * grow[path_ax] + (if ax0 == a0 then 0 else 0) + (if ax1 == a1 then 0 else 0) + (if ax2 == a2 then 0 else 0) + (if ax3 == a3 then 0 else 0) + (if ax4 == a4 then 0 else 0) + (if ax5 == a5 then 0 else 0)",
                    ),
                ],
                "LOAD-FORKS ask qv reaches 128 axis combinations; the cap is 64 (a.tally:89)",
            ),
            // forks-pinned
            (
                &[
                    (
                        "ask qv: total, scaled with path_ax = low",
                        "ask qv: total, scaled with ax0 = a0",
                    ),
                    (
                        "axis path_ax\n  low \"a low path\"\n  high \"a high path\"",
                        "axis path_ax\n  low \"a low path\"\n  high \"a high path\"\n\naxis ax0\n  a0 \"a\"\n  b0 \"b\"\n\naxis ax1\n  a1 \"a\"\n  b1 \"b\"\n\naxis ax2\n  a2 \"a\"\n  b2 \"b\"\n\naxis ax3\n  a3 \"a\"\n  b3 \"b\"\n\naxis ax4\n  a4 \"a\"\n  b4 \"b\"\n\naxis ax5\n  a5 \"a\"\n  b5 \"b\"",
                    ),
                    (
                        "def scaled: num = rate[q1] * grow[path_ax]",
                        "def scaled: num = rate[q1] * grow[path_ax] + (if ax0 == a0 then 0 else 0) + (if ax1 == a1 then 0 else 0) + (if ax2 == a2 then 0 else 0) + (if ax3 == a3 then 0 else 0) + (if ax4 == a4 then 0 else 0) + (if ax5 == a5 then 0 else 0)",
                    ),
                ],
                "loaded",
            ),
            // pin-unknown
            (
                &[(
                    "ask qp: total with amt = 50",
                    "ask qp: total with nope = 50",
                )],
                "LOAD-ASIF pin on unknown id nope (a.tally:73)",
            ),
            // pin-option
            (
                &[(
                    "ask qv: total, scaled with path_ax = low",
                    "ask qv: total, scaled with path_ax = middle",
                )],
                "LOAD-KEY middle is not a key of path_ax (a.tally:65)",
            ),
            // pin-axis-keys
            (
                &[(
                    "ask qv: total, scaled with path_ax = low",
                    "ask qv: total, scaled with path_ax[q1] = low",
                )],
                "LOAD-ASIF an axis pin names its option (a.tally:65)",
            ),
            // pin-place
            (
                &[(
                    "ask qp: total with amt = 50",
                    "ask qp: total with konto = 50",
                )],
                "LOAD-ASIF pin on konto, which is not an input, a def or an axis (a.tally:73)",
            ),
            // pin-keys
            (
                &[(
                    "ask qp: total with amt = 50",
                    "ask qp: total with rate = 50",
                )],
                "LOAD-KEY wrong number of keys for rate: write [*] to pin every key (a.tally:73)",
            ),
            // pin-keys-count
            (
                &[(
                    "ask qp: total with amt = 50",
                    "ask qp: total with rate[q1, q2] = 50",
                )],
                "LOAD-KEY wrong number of keys for rate (a.tally:73)",
            ),
            // pin-star
            (
                &[(
                    "ask qp: total with amt = 50",
                    "ask qp: total with rate[*] = 50",
                )],
                "loaded",
            ),
            // pin-field
            (
                &[(
                    "ask qp: total with amt = 50",
                    "ask qp: total with amt.x = 50",
                )],
                "LOAD-FIELD x is not a field of money PLN (a.tally:73)",
            ),
            // pin-precision
            (
                &[(
                    "ask qp: total with amt = 50",
                    "ask qp: total with amt = 50.001",
                )],
                "LOAD-PRECISION 50.001 is finer than the minor unit (a.tally:73)",
            ),
            // pin-fraction: a pin is a row, so a fraction is read as the row reads it
            // (tally 2.3.1 statement G, P22 N3: refcore at the pin prints it)
            (
                &[(
                    "ask qp: total with amt = 50",
                    "ask qp: total with amt = 1/2",
                )],
                "LOAD-PRECISION 1/2 terminates; write it as a decimal (a.tally:73)",
            ),
            // pin-law
            (
                &[("ask qp: total with amt = 50", "ask qp: total with law 5")],
                "LOAD-UNIT pin law takes a date, not int (a.tally:73)",
            ),
            // pin-wording
            (
                &[(
                    "ask qp: total with amt = 50",
                    "ask qp: total with wording 2026-02-01 for [nope]",
                )],
                "LOAD-ASIF pin on unknown id nope (a.tally:73)",
            ),
            // pin-literal-rule
            (
                &[(
                    "ask qa: total as if {amt = 20} law 2026-02-01",
                    "ask qa: total as if {amt = 20} law 2026-02-01\n\ndef twice: money PLN = total as if {amt = 20}",
                )],
                "LOAD-LITERAL figure 20 in a rule; make it a row (a.tally:77)",
            ),
            // asif-unknown
            (
                &[(
                    "ask qa: total as if {amt = 20} law 2026-02-01",
                    "ask qa: total as if {nope = 20} law 2026-02-01",
                )],
                "LOAD-ASIF pin on unknown id nope (a.tally:75)",
            ),
            // asif-scenario
            (
                &[(
                    "ask qa: total as if {amt = 20} law 2026-02-01",
                    "ask qa: total as if {amt = 20} law 2026-02-01\n\ndef twice: money PLN = total as if {scenario lowered}",
                )],
                "LOAD-ASIF pin on unknown id lowered (a.tally:77)",
            ),
            // check-unit
            (
                &[(
                    "ask qc: check total == amt",
                    "ask qc: check total == rate[q1]",
                )],
                "LOAD-UNIT money PLN and num have different units (a.tally:67)",
            ),
            // explain-ref
            (
                &[("ask qe: explain total", "ask qe: explain total + amt")],
                "LOAD-PARSE cannot parse: expected end of line, got + (a.tally:69)",
            ),
            // inputs-of-bal
            (
                &[(
                    "ask qe: explain total",
                    "ask qe: inputs-of bal(konto, 2026-02-01)",
                )],
                "LOAD-PARSE cannot parse: expected end of line, got ( (a.tally:69)",
            ),
            // readers-of-unknown
            (
                &[("ask qr: readers-of amt", "ask qr: readers-of nope")],
                "LOAD-NAME unknown id nope (a.tally:71)",
            ),
            // readers-of-key
            (
                &[("ask qr: readers-of amt", "ask qr: readers-of rate[q1]")],
                "LOAD-PARSE cannot parse: readers-of takes an id (a.tally:71)",
            ),
            // quantile-level
            (
                &[(
                    "ask qr: readers-of amt",
                    "ask qr: total random at quantile(0.9)",
                )],
                "loaded",
            ),
            // fill-name
            (
                &[(
                    "def taken[y in ys]: money PLN = share[y].taken[q1, q2]",
                    "def taken[y in ys]: money PLN = share",
                )],
                "LOAD-PARSE cannot parse: fill share is read as share.taken[...] (a.tally:48)",
            ),
            // fill-keys
            (
                &[(
                    "def taken[y in ys]: money PLN = share[y].taken[q1, q2]",
                    "def taken[y in ys]: money PLN = share[y]",
                )],
                "LOAD-PARSE cannot parse: fill share is not read with keys (a.tally:48)",
            ),
            // fill-count
            (
                &[(
                    "def taken[y in ys]: money PLN = share[y].taken[q1, q2]",
                    "def taken[y in ys]: money PLN = share[y].taken[q1]",
                )],
                "LOAD-KEY wrong number of keys for share.taken: 1, not 2 (supply keys, then demand keys) (a.tally:48)",
            ),
            // fill-own-keys
            (
                &[(
                    "def taken[y in ys]: money PLN = share[y].taken[q1, q2]",
                    "def taken[y in ys]: money PLN = share.taken[q1, q2]",
                )],
                "LOAD-KEY wrong number of keys for fill share (a.tally:48)",
            ),
            // fill-field
            (
                &[(
                    "def taken[y in ys]: money PLN = share[y].taken[q1, q2]",
                    "def taken[y in ys]: money PLN = share[y].taken[q1, q2].x",
                )],
                "LOAD-FIELD x is not a field of money PLN (a.tally:48)",
            ),
            // fill-units
            (
                &[(
                    "  supply cap[s] for s in qs\n  demand need[d] for d in qs\n  arc s == d\n  order pos(s), pos(d)",
                    "  supply cap[s] for s in qs\n  demand rate[d] for d in qs\n  arc s == d\n  order pos(s), pos(d)",
                )],
                "LOAD-UNIT fill share: supply (money PLN) and demand (num) must share a unit (L §5.12) (a.tally:35)",
            ),
            // fill-supply
            (
                &[(
                    "  supply cap[s] for s in qs\n  demand need[d] for d in qs\n  arc s == d\n  order pos(s), pos(d)",
                    "  supply s == q1 for s in qs\n  demand need[d] for d in qs\n  arc s == d\n  order pos(s), pos(d)",
                )],
                "LOAD-UNIT fill share: the supply is bool (a.tally:35)",
            ),
            // fill-both
            (
                &[(
                    "  supply cap[s] for s in qs\n  demand need[d] for d in qs\n  arc s == d\n  order pos(s), pos(d)",
                    "  supply cap[s] for s in qs\n  demand need[d] for s in qs\n  arc s == d\n  order pos(s), pos(d)",
                )],
                "LOAD-KEY d is not a key of qs (a.tally:37)",
            ),
            // fill-arc
            (
                &[(
                    "  supply cap[s] for s in qs\n  demand need[d] for d in qs\n  arc s == d\n  order pos(s), pos(d)",
                    "  supply cap[s] for s in qs\n  demand need[d] for d in qs\n  arc cap[s]\n  order pos(s), pos(d)",
                )],
                "LOAD-UNIT fill share: arc is money PLN, not bool (a.tally:35)",
            ),
            // fill-key-bind
            (
                &[
                    (
                        "  supply cap[s] for s in qs\n  demand need[d] for d in qs\n  arc s == d\n  order pos(s), pos(d)",
                        "  supply cap[s] for s in qs\n  demand need[d] for d in qs\n  arc s == d\n  order pos(s), pos(d)",
                    ),
                    ("fill share[y in ys]", "fill share[k in konto]"),
                ],
                "LOAD-KEY konto is not an index, a kind, a key list or a range (a.tally:35)",
            ),
        ];
        for &(edits, expected) in probes {
            assert_eq!(refusal(&edited(ASKS, edits)), expected, "{edits:?}");
        }
        // An ask refused alone: the run's first line for the ask it names, refcore's text.
        let runs: &[(&[(&str, &str)], &str)] = &[
            // pin-scenario
            (
                &[(
                    "ask qp: total with amt = 50",
                    "ask qp: total with scenario lowered",
                )],
                "qp: refused: LOAD-SCENARIO ask qp names lowered, neither the model nor a loaded scenario (a.tally:73)",
            ),
            // ask-world
            (
                &[("ask qc: check total == amt", "ask qc: total in lowered")],
                "qc: refused: LOAD-SCENARIO ask qc names lowered, neither the model nor a loaded scenario (a.tally:67)",
            ),
            // diff-world
            (
                &[(
                    "ask qr: readers-of amt",
                    "ask qr: diff(total) in lowered against m",
                )],
                "qr: refused: LOAD-SCENARIO ask qr names lowered, neither the model nor a loaded scenario (a.tally:71)",
            ),
        ];
        for &(edits, expected) in runs {
            let line = ask_line(&edited(ASKS, edits), expected);
            assert_eq!(line.as_deref(), Some(expected), "{edits:?}");
        }
    }

    /// Random facts of each kind (a continuous `dist PLN`, a counting `dist`), a def lifting
    /// one, a `discrete`, the transcendental calls under `to u`, a `prorata`, a `solve` in a
    /// rule with `v`, and an ask of each query form: closed forms, paths with a seed, `orient`.
    const RANDOM: &str = "model r
  tally 2
  on 2026-03-01
  start 2026-01-01
  end 2026-12-31

source card \"the card\"

unit PLN: currency minor 0.01

index qs = [q1, q2]

input amt: money PLN

input rate: rate

input nyears: int

input mu: num

input u4: dist PLN

input k4: dist

input step_in: money PLN

def lifted: num PLN = amt + u4

def picked: dist = discrete(1 for q in qs)

def grown: num = exp(mu) to 0.0001

def compounded: num = factor(rate, nyears, year, effective)

def share_of[q in qs]: money PLN = prorata(amt, 1 for p in qs, q, 1 PLN, half-up, rest last)

def target: money PLN
  rule base v card_2026 = solve amt == lifted for step_in in [0 PLN, 1000 PLN] to 1 PLN

version card_2026
  cite card
  governs always
  known 2026-01-01
  amt = 100.00 PLN \"the card\"
  rate = 5 %/year \"the card\"
  nyears = 3 \"the card\"
  mu = 1 \"the card\"
  u4 = normal(10 PLN, 2 PLN) to 0.01 PLN \"the card\"
  k4 = poisson(2) \"the card\"
  step_in = 1.00 PLN \"the card\"

ask qm: mean(mu * u4 + amt)

ask qsh: share(u4 > amt)

ask qq: quantile(u4, 0.9)

ask qc: cdf(normal(0, 1), 1) to 0.0001

ask qk: pmf(k4, nyears)

ask qo: crps(u4, amt) paths 100 seed 1 orient lower

ask qp: mean(u4 * u4) paths 100 seed 1

ask qv: solve amt == step_in for step_in in [0 PLN, 500 PLN] to 1 PLN
";

    #[test]
    fn random_values_exact_forms_and_scenario_rows_are_checked_at_load_as_refcore_checks_them() {
        // The load probe's refusal ("loaded" when it loads clean), refcore's text.
        let probes: &[(&[(&str, &str)], &str)] = &[
            // base
            (&[], "loaded"),
            // dist-arity
            (
                &[(
                    "  u4 = normal(10 PLN, 2 PLN) to 0.01 PLN \"the card\"",
                    "  u4 = normal(10 PLN) to 0.01 PLN \"the card\"",
                )],
                "LOAD-PARSE cannot parse: normal takes 2 parameters (a.tally:48)",
            ),
            // dist-units
            (
                &[(
                    "  u4 = normal(10 PLN, 2 PLN) to 0.01 PLN \"the card\"",
                    "  u4 = uniform(1 PLN, 2 PLN/year) to 0.01 PLN \"the card\"",
                )],
                "LOAD-UNIT uniform(money PLN, num PLN/year): the parameters have different units (a.tally:48)",
            ),
            // dist-whole
            (
                &[(
                    "  u4 = normal(10 PLN, 2 PLN) to 0.01 PLN \"the card\"",
                    "  u4 = normal(10 PLN, 2 PLN) \"the card\"",
                )],
                "LOAD-TO continuous distribution normal needs to u (a row of u4) (a.tally:48)",
            ),
            // dist-plain
            (
                &[(
                    "  k4 = poisson(2) \"the card\"",
                    "  k4 = poisson(2 PLN) \"the card\"",
                )],
                "LOAD-UNIT poisson: a parameter is money PLN, not a plain number (a.tally:49)",
            ),
            // dist-counts
            (
                &[(
                    "  u4 = normal(10 PLN, 2 PLN) to 0.01 PLN \"the card\"",
                    "  u4 = poisson(2) \"the card\"",
                )],
                "LOAD-UNIT poisson gives counts, not a dist PLN (a.tally:48)",
            ),
            // discrete-range
            (
                &[(
                    "def picked: dist = discrete(1 for q in qs)",
                    "def picked: dist = discrete(1 for q in 1 .. 3)",
                )],
                "LOAD-LITERAL figure 3 in a rule; make it a row (a.tally:29)",
            ),
            // discrete-weight
            (
                &[(
                    "def picked: dist = discrete(1 for q in qs)",
                    "def picked: dist = discrete(amt for q in qs)",
                )],
                "LOAD-UNIT discrete: the weight is money PLN, not a plain number (a.tally:29)",
            ),
            // dist-rule-whole
            (
                &[(
                    "def picked: dist = discrete(1 for q in qs)",
                    "def picked: dist = discrete(1 for q in qs)\n\ndef nd: dist PLN = normal(amt, amt)",
                )],
                "LOAD-TO continuous distribution normal needs to u (rule base of nd) (a.tally:31)",
            ),
            // dist-arith
            (
                &[(
                    "def picked: dist = discrete(1 for q in qs)",
                    "def picked: dist = discrete(1 for q in qs)\n\ndef nd: num = picked + 1",
                )],
                "LOAD-UNIT rule base of nd is key qs, not num (a.tally:31)",
            ),
            // cdf-to
            (
                &[(
                    "ask qc: cdf(normal(0, 1), 1) to 0.0001",
                    "ask qc: cdf(normal(0, 1), 1)",
                )],
                "LOAD-TO cdf of normal needs to u (a.tally:58)",
            ),
            // cdf-affine
            (
                &[(
                    "ask qc: cdf(normal(0, 1), 1) to 0.0001",
                    "ask qc: cdf(u4 * u4, amt) to 0.01",
                )],
                "LOAD-RANDOM cdf of a non-affine random value: it takes a distribution, a random fact read directly or an affine form of one; the question is a share over paths (a.tally:58)",
            ),
            // pmf-continuous
            (
                &[(
                    "ask qc: cdf(normal(0, 1), 1) to 0.0001",
                    "ask qc: pmf(normal(0, 1), 1) to 0.0001",
                )],
                "LOAD-UNIT pmf of the continuous normal (a.tally:58)",
            ),
            // pdf-orient
            (
                &[(
                    "ask qc: cdf(normal(0, 1), 1) to 0.0001",
                    "ask qc: pdf(normal(0, 1), 1) to 0.0001",
                )],
                "LOAD-ORIENT ask qc reaches crps or pdf without orient (a.tally:58)",
            ),
            // pdf-keys
            (
                &[(
                    "ask qk: pmf(k4, nyears)",
                    "ask qk: pdf(picked, q1) orient lower",
                )],
                "LOAD-UNIT pdf of a discrete distribution (a.tally:60)",
            ),
            // cdf-point
            (
                &[(
                    "ask qk: pmf(k4, nyears)",
                    "ask qk: cdf(u4, nyears) to 0.0001",
                )],
                "LOAD-UNIT cdf at int for a value of unit PLN (a.tally:60)",
            ),
            // query-flat
            (
                &[("ask qm: mean(mu * u4 + amt)", "ask qm: mean(amt)")],
                "LOAD-RANDOM mean of a value that is not random: a query is asked of a random value (L §5.16) (a.tally:52)",
            ),
            // query-askonly
            (
                &[(
                    "def picked: dist = discrete(1 for q in qs)",
                    "def picked: dist = discrete(1 for q in qs)\n\ndef sq: num PLN^2 = mean(u4 * u4)",
                )],
                "LOAD-ASKONLY mean(u4 * u4) has no closed form outside an ask (a.tally:31)",
            ),
            // query-where
            (
                &[(
                    "ask qsh: share(u4 > amt)",
                    "ask qsh: share(u4 > amt where amt > step_in)",
                )],
                "LOAD-RANDOM share(u4 > amt where amt > step_in) has no closed form (a query with where); state paths N seed S (a.tally:54)",
            ),
            // quantile-two
            (
                &[(
                    "ask qq: quantile(u4, 0.9)",
                    "ask qq: quantile(u4 + u4, 0.9)",
                )],
                "LOAD-RANDOM quantile(u4 + u4, 0.9) has no closed form (a quantile of more than one random fact); state paths N seed S (a.tally:56)",
            ),
            // share-both
            (
                &[("ask qsh: share(u4 > amt)", "ask qsh: share(u4 > u4)")],
                "LOAD-RANDOM share(u4 > u4) has no closed form (random values on both sides); state paths N seed S (a.tally:54)",
            ),
            // mean-dist
            (
                &[("ask qm: mean(mu * u4 + amt)", "ask qm: mean(normal(0, 1))")],
                "LOAD-RANDOM mean of a distribution value; ask it of a random fact (a.tally:52)",
            ),
            // quantile-to
            (
                &[(
                    "ask qq: quantile(u4, 0.9)",
                    "ask qq: quantile(normal(0, 1), 0.9)",
                )],
                "LOAD-TO quantile of normal needs to u (a.tally:56)",
            ),
            // line-random
            (
                &[("ask qm: mean(mu * u4 + amt)", "ask qm: u4")],
                "LOAD-RANDOM ask qm: u4 is random; apply a query (a.tally:52)",
            ),
            // line-random-def
            (
                &[("ask qm: mean(mu * u4 + amt)", "ask qm: lifted")],
                "LOAD-RANDOM ask qm: lifted is random; apply a query (a.tally:52)",
            ),
            // paths-zero
            (
                &[(
                    "ask qp: mean(u4 * u4) paths 100 seed 1",
                    "ask qp: mean(u4 * u4) paths 0 seed 1",
                )],
                "LOAD-DOMAIN paths 0: N is at least 1 (a.tally:64)",
            ),
            // path-out
            (
                &[(
                    "ask qp: mean(u4 * u4) paths 100 seed 1",
                    "ask qp: mean(u4 * u4) paths 100 seed 1 path 101",
                )],
                "LOAD-DOMAIN path 101 is outside 1..100 (a.tally:64)",
            ),
            // crps-def
            (
                &[(
                    "def picked: dist = discrete(1 for q in qs)",
                    "def picked: dist = discrete(1 for q in qs)\n\ndef sc: num PLN = crps(u4, amt)",
                )],
                "LOAD-RANDOM crps of a random value outside a paths ask (a.tally:31)",
            ),
            // crps-orient
            (
                &[(
                    "ask qo: crps(u4, amt) paths 100 seed 1 orient lower",
                    "ask qo: crps(u4, amt) paths 100 seed 1",
                )],
                "LOAD-ORIENT ask qo reaches crps or pdf without orient (a.tally:62)",
            ),
            // crps-normal
            (
                &[(
                    "ask qo: crps(u4, amt) paths 100 seed 1 orient lower",
                    "ask qo: crps(normal(amt, amt), amt) orient lower",
                )],
                "LOAD-TO crps of a normal forecast needs to u (a.tally:62)",
            ),
            // crps-outcome
            (
                &[(
                    "ask qo: crps(u4, amt) paths 100 seed 1 orient lower",
                    "ask qo: crps(u4, mu) paths 100 seed 1 orient lower",
                )],
                "LOAD-UNIT crps: the outcome num and the forecast (PLN) have different units (a.tally:62)",
            ),
            // to-plain
            (
                &[(
                    "def grown: num = exp(mu) to 0.0001",
                    "def grown: num = mu to 0.0001",
                )],
                "LOAD-UNIT to u on mu: `to` states the precision of a transcendental value (L §7.3) (a.tally:31)",
            ),
            // to-step-unit
            (
                &[(
                    "def grown: num = exp(mu) to 0.0001",
                    "def grown: num = exp(mu) to 1 PLN",
                )],
                "LOAD-UNIT to 1: the step and the value (num) have different units (a.tally:31)",
            ),
            // to-step-zero
            (
                &[(
                    "def grown: num = exp(mu) to 0.0001",
                    "def grown: num = exp(mu) to 0",
                )],
                "LOAD-DOMAIN to 0: a step that is not positive (a.tally:31)",
            ),
            // exp-bare
            (
                &[(
                    "def grown: num = exp(mu) to 0.0001",
                    "def grown: num = exp(mu)",
                )],
                "LOAD-TO exp needs to u (a.tally:31)",
            ),
            // exp-unit
            (
                &[(
                    "def grown: num = exp(mu) to 0.0001",
                    "def grown: num = exp(amt) to 0.0001",
                )],
                "LOAD-UNIT exp of money PLN: its argument is a plain number (a.tally:31)",
            ),
            // sqrt-odd
            (
                &[(
                    "def grown: num = exp(mu) to 0.0001",
                    "def grown: num = sqrt(amt) to 0.0001",
                )],
                "LOAD-UNIT sqrt of money PLN: its unit has an odd power (a.tally:31)",
            ),
            // pow-real
            (
                &[(
                    "def grown: num = exp(mu) to 0.0001",
                    "def grown: num = pow(amt, mu)",
                )],
                "LOAD-UNIT pow of money PLN to a power that may not be an integer: its unit would have a fractional power (a.tally:31)",
            ),
            // pow-literal
            (
                &[(
                    "def grown: num = exp(mu) to 0.0001",
                    "def grown: num = pow(amt, nyears)",
                )],
                "LOAD-UNIT pow of money PLN to a power that is not a literal (a.tally:31)",
            ),
            // factor-to
            (
                &[(
                    "def compounded: num = factor(rate, nyears, year, effective)",
                    "def compounded: num = factor(rate, mu, year, effective)",
                )],
                "LOAD-TO factor needs to u: load can't show its power is an integer (a.tally:33)",
            ),
            // factor-period
            (
                &[(
                    "def compounded: num = factor(rate, nyears, year, effective)",
                    "def compounded: num = factor(rate, nyears, week, effective)",
                )],
                "LOAD-UNIT factor: the period argument is a period word (day, month, quarter or year), not week (a.tally:33)",
            ),
            // factor-rate
            (
                &[(
                    "def compounded: num = factor(rate, nyears, year, effective)",
                    "def compounded: num = factor(mu, nyears, year, effective)",
                )],
                "LOAD-UNIT factor: mu is num, not a rate (a.tally:33)",
            ),
            // factor-code
            (
                &[(
                    "def compounded: num = factor(rate, nyears, year, effective)",
                    "def compounded: num = factor(rate, nyears, year, act365)",
                )],
                "LOAD-UNIT act365 is not a compounding code (a.tally:33)",
            ),
            // solve-askonly
            (
                &[(
                    "  rule base v card_2026 = solve amt == lifted for step_in in [0 PLN, 1000 PLN] to 1 PLN",
                    "  rule base = solve amt == lifted for step_in in [0 PLN, 1000 PLN] to 1 PLN",
                )],
                "LOAD-ASKONLY solve outside an ask (allowed in a rule with v) (a.tally:38)",
            ),
            // solve-grid
            (
                &[(
                    "ask qv: solve amt == step_in for step_in in [0 PLN, 500 PLN] to 1 PLN",
                    "ask qv: solve amt == step_in for step_in in [0 PLN, 500.50 PLN] to 1 PLN",
                )],
                "LOAD-DOMAIN solve: hi is not on the grid lo + i u (a.tally:66)",
            ),
            // solve-below
            (
                &[(
                    "ask qv: solve amt == step_in for step_in in [0 PLN, 500 PLN] to 1 PLN",
                    "ask qv: solve amt == step_in for step_in in [500 PLN, 0 PLN] to 1 PLN",
                )],
                "LOAD-DOMAIN solve: the bracket [lo, hi] has hi below lo (a.tally:66)",
            ),
            // solve-unknown
            (
                &[(
                    "ask qv: solve amt == step_in for step_in in [0 PLN, 500 PLN] to 1 PLN",
                    "ask qv: solve amt == step_in for nope in [0 PLN, 500 PLN] to 1 PLN",
                )],
                "LOAD-NAME unknown id nope (a.tally:66)",
            ),
            // solve-type
            (
                &[(
                    "ask qv: solve amt == step_in for step_in in [0 PLN, 500 PLN] to 1 PLN",
                    "ask qv: solve amt == step_in for k4 in [0, 5] to 1",
                )],
                "LOAD-UNIT solve for k4 of type dist: a root is searched over numbers (a.tally:66)",
            ),
            // solve-number
            (
                &[(
                    "ask qv: solve amt == step_in for step_in in [0 PLN, 500 PLN] to 1 PLN",
                    "ask qv: solve picked == picked for step_in in [0 PLN, 500 PLN] to 1 PLN",
                )],
                "LOAD-UNIT solve key qs == key qs: F = f - g is a number (a.tally:66)",
            ),
            // prorata-total
            (
                &[(
                    "def share_of[q in qs]: money PLN = prorata(amt, 1 for p in qs, q, 1 PLN, half-up, rest last)",
                    "def share_of[q in qs]: money PLN = prorata(mu, 1 for p in qs, q, 1 PLN, half-up, rest last)",
                )],
                "LOAD-UNIT prorata of num: the total is money or a num CUR (L §5.13) (a.tally:35)",
            ),
            // prorata-binds
            (
                &[(
                    "def share_of[q in qs]: money PLN = prorata(amt, 1 for p in qs, q, 1 PLN, half-up, rest last)",
                    "def share_of[q in qs]: money PLN = prorata(amt, 1 for p in qs, r in qs, q, 1 PLN, half-up, rest last)",
                )],
                "LOAD-PARSE cannot parse: prorata takes one binding (a.tally:35)",
            ),
            // prorata-step
            (
                &[(
                    "def share_of[q in qs]: money PLN = prorata(amt, 1 for p in qs, q, 1 PLN, half-up, rest last)",
                    "def share_of[q in qs]: money PLN = prorata(amt, 1 for p in qs, q, 0.01 PLN, half-up, rest last)",
                )],
                "LOAD-LITERAL figure 0.01 PLN in a rule; make it a row (a.tally:35)",
            ),
            // prorata-step-unit
            (
                &[(
                    "def share_of[q in qs]: money PLN = prorata(amt, 1 for p in qs, q, 1 PLN, half-up, rest last)",
                    "def share_of[q in qs]: money PLN = prorata(amt, 1 for p in qs, q, 1 %, half-up, rest last)",
                )],
                "LOAD-UNIT prorata: the step num % and the total money PLN have different units (a.tally:35)",
            ),
            // prorata-weight
            (
                &[(
                    "def share_of[q in qs]: money PLN = prorata(amt, 1 for p in qs, q, 1 PLN, half-up, rest last)",
                    "def share_of[q in qs]: money PLN = prorata(amt, true for p in qs, q, 1 PLN, half-up, rest last)",
                )],
                "LOAD-UNIT prorata: the weight is bool, not a number (a.tally:35)",
            ),
            // prorata-num
            (
                &[(
                    "def share_of[q in qs]: money PLN = prorata(amt, 1 for p in qs, q, 1 PLN, half-up, rest last)",
                    "def share_of[q in qs]: money PLN = prorata(amt, 1 for p in qs, q, step_in, half-up, rest last)",
                )],
                "loaded",
            ),
            // scenario-row
            (
                &[(
                    "  amt = 100.00 PLN \"the card\"",
                    "  amt = step_in + step_in \"the card\"",
                )],
                "LOAD-SCENARIO an expression row outside a scenario (a.tally:44)",
            ),
        ];
        for &(edits, expected) in probes {
            assert_eq!(refusal(&edited(RANDOM, edits)), expected, "{edits:?}");
        }
    }

    /// A model and a scenario over it, for the checks of a reality with scenarios (#75).
    const HOME: &str = "model home
  tally 2
  on 2026-03-01
  start 2026-01-01
  end 2027-12-31

source card \"a card\"

unit PLN: currency minor 0.01

place konto: accounts PLN lives 2026-01-01..

place world: outside lives 2026-01-01..

input amt: money PLN

def twice: money PLN = amt + amt at reader

ask q: twice, bal(konto, 2026-12-31) law 2026-03-01

version v1
  cite card
  governs always
  known 2026-01-01
  amt = 100.00 PLN \"the card\"
  opening[konto] = 0 PLN at 2026-01-01 start \"the card\"
";

    /// The scenario over [`HOME`], from 2027.
    const UP: &str = "scenario up over home
  tally 2
  from 2027-01-01

version raise
  cite card
  governs 2027..
  known 2026-02-01
  replace amt = 150.00 PLN \"a raise\"

ask q_up: twice in up law 2027-06-01
";

    /// A draw over slots and a decision's projection of a place a random plan books into.
    const DRAWS: &str = "model m
  tally 2
  on 2026-03-01
  start 2026-01-01
  end 2026-12-31

source card \"a card\"

unit PLN: currency minor 0.01

index gm = month 2026-02..2026-02

index slots = int 1..3

index big = int 1..5

place konto: accounts PLN lives 2026-01-01..

place world: outside lives 1900-01-01..

input ru: dist PLN

input nr: dist

input xs[s in slots]: money PLN

def nd: dist = discrete(1 for k in slots)

def drawn: money PLN = sum(xs[s] for s in 1 .. nd step 1)

move gift[m in gm]: transfers
  on start_of(m)
  leg cash from world to konto amount round(ru, minor(PLN), half-up)

move sweep[m in gm]: transfers
  on start_of(m)
  reads konto
  leg cash from konto to world amount bal(konto, end_of(m)) from start_of(m)

ask q_draw: mean(drawn) paths 10 seed 1

version v1
  cite card
  governs always
  known 2026-01-01
  ru = uniform(0 PLN, 4 PLN) to 0.01 PLN \"the card\"
  nr = binomial(3, 0.5) \"the card\"
  xs[1] = 1.00 PLN \"the card\"
  xs[2] = 2.00 PLN \"the card\"
  xs[3] = 3.00 PLN \"the card\"
";

    /// The first line, warnings left out, that a run of the model `model` and the scenario
    /// `scen` prints for `ask`.
    fn world_line(model: &str, scen: &str, ask: &str) -> String {
        let given = vec![
            tally::Given {
                path: "model.tally".to_owned(),
                bytes: Some(model.as_bytes().to_vec()),
            },
            tally::Given {
                path: "scen.tally".to_owned(),
                bytes: Some(scen.as_bytes().to_vec()),
            },
        ];
        let request = tally::Request::new(tally::Asks::Named(vec![ask.to_owned()]));
        match tally::run(tally::Files::new(given), &request) {
            Ok(answer) => answer
                .lines()
                .iter()
                .find(|line| !line.starts_with("warning:"))
                .map_or_else(|| "no line".to_owned(), String::clone),
            Err(_) => "not built".to_owned(),
        }
    }

    /// Edits of a base text: each old text and its replacement.
    type Edits = &'static [(&'static str, &'static str)];

    #[test]
    fn scenarios_draws_projections_sample_pins_and_path_lines_are_checked_at_load() {
        // A run's first line: refcore's text, or L §8.3's form where the spec wins (#75).
        let worlds: &[(Edits, Edits, &str, &str)] = &[
            // read-ask (#75: the spec wins, L §8.3's form)
            (
                &[(
                    "ask q: twice, bal(konto, 2026-12-31) law 2026-03-01",
                    "ask q: twice, bal(konto, 2026-12-31) law 2026-03-01\n\nask q2: extra law 2027-06-01",
                )],
                &[(
                    "ask q_up: twice in up law 2027-06-01",
                    "ask q_up: twice in up law 2027-06-01\n\ndef extra: money PLN = amt at reader",
                )],
                "q2",
                "refused: LOAD-SCENARIO extra of scenario up is read outside it (model.tally:21)",
            ),
            // read-sum (#75: the spec wins, L §8.3's form)
            (
                &[(
                    "def twice: money PLN = amt + amt at reader",
                    "def twice: money PLN = amt + extra at reader",
                )],
                &[(
                    "ask q_up: twice in up law 2027-06-01",
                    "ask q_up: twice in up law 2027-06-01\n\ninput extra: money PLN",
                )],
                "q",
                "refused: LOAD-SCENARIO extra of scenario up is read outside it (model.tally:17)",
            ),
            // read-call
            (
                &[(
                    "ask q: twice, bal(konto, 2026-12-31) law 2026-03-01",
                    "ask q: twice, bal(konto, 2026-12-31) law 2026-03-01\n\nask q2: extra[1] law 2027-06-01",
                )],
                &[(
                    "ask q_up: twice in up law 2027-06-01",
                    "ask q_up: twice in up law 2027-06-01\n\ninput extra[k in ks]: money PLN\n\nindex ks = int 1..2",
                )],
                "q2",
                "refused: LOAD-SCENARIO extra of scenario up is read outside it (model.tally:21)",
            ),
            // read-key
            (
                &[
                    (
                        "input amt: money PLN",
                        "input amt: money PLN\n\nindex tags = [extra, other]",
                    ),
                    (
                        "ask q: twice, bal(konto, 2026-12-31) law 2026-03-01",
                        "ask q: twice, bal(konto, 2026-12-31) law 2026-03-01\n\nask q2: extra law 2027-06-01",
                    ),
                ],
                &[(
                    "ask q_up: twice in up law 2027-06-01",
                    "ask q_up: twice in up law 2027-06-01\n\ndef extra: money PLN = amt at reader",
                )],
                "zz",
                "refused: REQ-ASK no ask zz",
            ),
            // names-v (#75: the spec wins, L §8.3's form)
            (
                &[(
                    "def twice: money PLN = amt + amt at reader",
                    "def twice: money PLN at reader\n  rule base v raise = amt + amt",
                )],
                &[],
                "q",
                "refused: LOAD-SCENARIO twice of the base names raise of scenario up (model.tally:18)",
            ),
            // names-replace (#75: the spec wins, L §8.3's form)
            (
                &[(
                    "  opening[konto] = 0 PLN at 2026-01-01 start \"the card\"",
                    "  opening[konto] = 0 PLN at 2026-01-01 start \"the card\"\n  replace rule twice.base v raise = amt + amt",
                )],
                &[],
                "q",
                "refused: LOAD-SCENARIO twice of the base names raise of scenario up (model.tally:27)",
            ),
            // names-v-none
            (
                &[(
                    "def twice: money PLN = amt + amt at reader",
                    "def twice: money PLN at reader\n  rule base v nowhere = amt + amt",
                )],
                &[],
                "q",
                "refused: LOAD-NAME rule twice.base: v nowhere names no version (model.tally:18)",
            ),
            // move-early (#75: the spec wins, L §8.3's form)
            (
                &[],
                &[
                    (
                        "ask q_up: twice in up law 2027-06-01",
                        "ask q_up: twice in up law 2027-06-01\n\nindex gm = month 2026-06..2026-06\n\ninput gift_amt: money PLN\n\nmove gift[m in gm]: transfers\n  on start_of(m)\n  leg cash from world to konto amount gift_amt",
                    ),
                    (
                        "  replace amt = 150.00 PLN \"a raise\"",
                        "  replace amt = 150.00 PLN \"a raise\"\n\nversion gifts\n  cite card\n  governs always\n  known 2026-02-01\n  gift_amt = 10.00 PLN \"a gift\"",
                    ),
                ],
                "q",
                "scenario up: refused: LOAD-SCENARIO move gift of up books on 2026-06-01, before 2027-01-01 (scen.tally:23)",
            ),
            // move-window
            (
                &[],
                &[
                    (
                        "ask q_up: twice in up law 2027-06-01",
                        "ask q_up: twice in up law 2027-06-01\n\nindex gm = month 2026-06..2026-06\n\ninput gift_amt: money PLN\n\nmove gift[m in gm]: transfers\n  on m\n  leg cash from world to konto amount gift_amt",
                    ),
                    (
                        "  replace amt = 150.00 PLN \"a raise\"",
                        "  replace amt = 150.00 PLN \"a raise\"\n\nversion gifts\n  cite card\n  governs always\n  known 2026-02-01\n  gift_amt = 10.00 PLN \"a gift\"",
                    ),
                ],
                "q",
                "scenario up: refused: LOAD-UNIT on of move gift is key gm, not a date (scen.tally:23)",
            ),
            // move-from
            (
                &[],
                &[
                    (
                        "ask q_up: twice in up law 2027-06-01",
                        "ask q_up: twice in up law 2027-06-01\n\nindex gm = month 2027-01..2027-02\n\ninput gift_amt: money PLN\n\nmove gift[m in gm]: transfers\n  on start_of(m)\n  leg cash from world to konto amount gift_amt",
                    ),
                    (
                        "  replace amt = 150.00 PLN \"a raise\"",
                        "  replace amt = 150.00 PLN \"a raise\"\n\nversion gifts\n  cite card\n  governs always\n  known 2026-02-01\n  gift_amt = 10.00 PLN \"a gift\"",
                    ),
                ],
                "q",
                "q: (200.00 PLN, 0.00 PLN)",
            ),
            // move-later (#75: the spec wins, L §8.3's form)
            (
                &[],
                &[
                    (
                        "ask q_up: twice in up law 2027-06-01",
                        "ask q_up: twice in up law 2027-06-01\n\nindex gm = month 2027-01..2027-02\n\ninput gift_amt: money PLN\n\nmove gift[m in gm]: transfers\n  on start_of(m - 1)\n  leg cash from world to konto amount gift_amt",
                    ),
                    (
                        "  replace amt = 150.00 PLN \"a raise\"",
                        "  replace amt = 150.00 PLN \"a raise\"\n\nversion gifts\n  cite card\n  governs always\n  known 2026-02-01\n  gift_amt = 10.00 PLN \"a gift\"",
                    ),
                ],
                "q",
                "scenario up: refused: LOAD-SCENARIO move gift of up books on 2026-12-01, before 2027-01-01 (scen.tally:23)",
            ),
        ];
        for &(model, scen, ask, expected) in worlds {
            let line = world_line(&edited(HOME, model), &edited(UP, scen), ask);
            assert_eq!(line, expected, "{model:?} {scen:?}");
        }
        // The load probe's refusal ("loaded" when it loads clean), the same way; a sample
        // pin's checks are refcore's, and a `path p` line's query is refused at load (#83).
        let probes: &[(&[(&str, &str)], &str)] = &[
            // pin-sample
            (
                &[
                    (
                        "ask q_draw: mean(drawn) paths 10 seed 1",
                        "ask q_draw: mean(drawn) with sample nr = 2 paths 10 seed 1",
                    ),
                    ("1 .. nd step 1", "1 .. nr step 1"),
                ],
                "loaded",
            ),
            // pin-sample-key
            (
                &[(
                    "ask q_draw: mean(drawn) paths 10 seed 1",
                    "ask q_draw: mean(drawn) with sample nd = 2 paths 10 seed 1",
                )],
                "loaded",
            ),
            // pin-sample-money
            (
                &[(
                    "ask q_draw: mean(drawn) paths 10 seed 1",
                    "ask q_draw: mean(drawn) with sample ru = 2.00 PLN paths 10 seed 1",
                )],
                "loaded",
            ),
            // pin-sample-unit
            (
                &[(
                    "ask q_draw: mean(drawn) paths 10 seed 1",
                    "ask q_draw: mean(drawn) with sample ru = 2 paths 10 seed 1",
                )],
                "loaded",
            ),
            // pin-sample-u
            (
                &[(
                    "ask q_draw: mean(drawn) paths 10 seed 1",
                    "ask q_draw: mean(drawn) with sample ru.u = 0.37 paths 10 seed 1",
                )],
                "loaded",
            ),
            // pin-sample-u-unit
            (
                &[(
                    "ask q_draw: mean(drawn) paths 10 seed 1",
                    "ask q_draw: mean(drawn) with sample ru.u = 1 PLN paths 10 seed 1",
                )],
                "LOAD-UNIT sample ru.u is money PLN, not a plain number (a.tally:40)",
            ),
            // pin-sample-field
            (
                &[(
                    "ask q_draw: mean(drawn) paths 10 seed 1",
                    "ask q_draw: mean(drawn) with sample ru.v = 0.37 paths 10 seed 1",
                )],
                "LOAD-FIELD v is not a field of a sample (u is) (a.tally:40)",
            ),
            // pin-sample-plain
            (
                &[(
                    "ask q_draw: mean(drawn) paths 10 seed 1",
                    "ask q_draw: mean(drawn) with sample xs[1] = 1.00 PLN paths 10 seed 1",
                )],
                "LOAD-UNIT sample xs: a sample pin names a random fact (an input or def of type dist) (a.tally:40)",
            ),
            // pin-sample-unknown
            (
                &[(
                    "ask q_draw: mean(drawn) paths 10 seed 1",
                    "ask q_draw: mean(drawn) with sample nowhere = 1 paths 10 seed 1",
                )],
                "LOAD-ASIF pin on unknown id nowhere (a.tally:40)",
            ),
            // pin-sample-keys
            (
                &[(
                    "ask q_draw: mean(drawn) paths 10 seed 1",
                    "ask q_draw: mean(drawn) with sample ru[1] = 2.00 PLN paths 10 seed 1",
                )],
                "LOAD-KEY wrong number of keys for ru (a.tally:40)",
            ),
            // pin-sample-star
            (
                &[
                    ("input ru: dist PLN", "input ru[s in slots]: dist PLN"),
                    ("  ru = uniform", "  ru[*] = uniform"),
                    ("round(ru, minor", "round(ru[1], minor"),
                    (
                        "ask q_draw: mean(drawn) paths 10 seed 1",
                        "ask q_draw: mean(drawn) with sample ru[*] = 2.00 PLN paths 10 seed 1",
                    ),
                ],
                "loaded",
            ),
            // pin-sample-nokeys
            (
                &[
                    ("input ru: dist PLN", "input ru[s in slots]: dist PLN"),
                    ("  ru = uniform", "  ru[*] = uniform"),
                    ("round(ru, minor", "round(ru[1], minor"),
                    (
                        "ask q_draw: mean(drawn) paths 10 seed 1",
                        "ask q_draw: mean(drawn) with sample ru = 2.00 PLN paths 10 seed 1",
                    ),
                ],
                "LOAD-KEY wrong number of keys for ru: write [*] to pin every address (a.tally:40)",
            ),
            // path-line (#83: at load; S9: at the ask's line)
            (
                &[(
                    "ask q_draw: mean(drawn) paths 10 seed 1",
                    "ask q_draw: mean(drawn) paths 10 seed 1 path 3",
                )],
                "LOAD-RANDOM a query over paths on a path p line (a.tally:40)",
            ),
            // path-line-plain
            (
                &[(
                    "ask q_draw: mean(drawn) paths 10 seed 1",
                    "ask q_draw: drawn paths 10 seed 1 path 3",
                )],
                "loaded",
            ),
            // rand-base
            (&[], "loaded"),
            // proj-no-at (#75: the spec wins, L §8.3's form)
            (
                &[(
                    "  on start_of(m)\n  leg cash from world",
                    "  on end_of(m)\n  leg cash from world",
                )],
                "LOAD-RANDOM sweep[2026-02] on 2026-02-01: bal(konto, end_of(m)) from start_of(m) reaches random ru after 2026-02-01 with no random clause or query (a.tally:38)",
            ),
            // proj-at
            (
                &[(
                    "  on start_of(m)\n  leg cash from world",
                    "  on end_of(m)\n  at end_of(m)\n  leg cash from world",
                )],
                "LOAD-RANDOM sweep[2026-02] on 2026-02-01: bal(konto, end_of(m)) from start_of(m) reaches random ru after 2026-02-01 with no random clause or query (a.tally:39)",
            ),
            // proj-at-early
            (
                &[(
                    "  on start_of(m)\n  leg cash from world",
                    "  on end_of(m)\n  at start_of(m)\n  leg cash from world",
                )],
                "loaded",
            ),
            // proj-if
            (
                &[
                    (
                        "  on start_of(m)\n  leg cash from world",
                        "  on end_of(m)\n  leg cash from world",
                    ),
                    (
                        "amount round(ru, minor(PLN), half-up)",
                        "amount if pos(m) > 0 then round(ru, minor(PLN), half-up) else 0 PLN",
                    ),
                ],
                "loaded",
            ),
            // proj-when
            (
                &[
                    (
                        "  on start_of(m)\n  leg cash from world",
                        "  on end_of(m)\n  leg cash from world",
                    ),
                    (
                        "  reads konto\n",
                        "  reads konto\n  when bal(konto, end_of(m)) from start_of(m) > 0 PLN\n",
                    ),
                ],
                "loaded",
            ),
            // proj-after-d
            (
                &[(
                    "  on start_of(m)\n  leg cash from world",
                    "  on end_of(m) + 1 day\n  leg cash from world",
                )],
                "loaded",
            ),
            // proj-other-place
            (
                &[
                    (
                        "  on start_of(m)\n  leg cash from world",
                        "  on end_of(m)\n  leg cash from world",
                    ),
                    (
                        "place world: outside lives 1900-01-01..",
                        "place world: outside lives 1900-01-01..\n\nplace spare: accounts PLN lives 2026-01-01..",
                    ),
                    ("to konto amount round", "to spare amount round"),
                ],
                "loaded",
            ),
            // draw-index (#75: the spec wins, L §8.3's form)
            (
                &[(
                    "def nd: dist = discrete(1 for k in slots)",
                    "def nd: dist = discrete(1 for k in big)",
                )],
                "LOAD-RANDOM the draw nd can exceed the last slot of slots (a.tally:29)",
            ),
            // draw-binomial
            (&[("1 .. nd step 1", "1 .. nr step 1")], "loaded"),
            // draw-binomial-past
            (
                &[
                    ("1 .. nd step 1", "1 .. nr step 1"),
                    (
                        "  nr = binomial(3, 0.5) \"the card\"",
                        "  nr = binomial(4, 0.5) \"the card\"",
                    ),
                ],
                "LOAD-RANDOM the draw nr can exceed the last slot of slots (a.tally:29)",
            ),
            // draw-poisson
            (
                &[
                    ("1 .. nd step 1", "1 .. nr step 1"),
                    (
                        "  nr = binomial(3, 0.5) \"the card\"",
                        "  nr = poisson(2) \"the card\"",
                    ),
                ],
                "LOAD-RANDOM the draw nr can exceed the last slot of slots (a.tally:29)",
            ),
            // draw-uniform (#75: the spec wins, L §8.3's form)
            (
                &[
                    ("1 .. nd step 1", "1 .. nr step 1"),
                    (
                        "  nr = binomial(3, 0.5) \"the card\"",
                        "  nr = uniform(1, 4) to 1 \"the card\"",
                    ),
                ],
                "LOAD-RANDOM the draw nr can exceed the last slot of slots (a.tally:29)",
            ),
            // draw-uniform-in
            (
                &[
                    ("1 .. nd step 1", "1 .. nr step 1"),
                    (
                        "  nr = binomial(3, 0.5) \"the card\"",
                        "  nr = uniform(1, 3) to 1 \"the card\"",
                    ),
                ],
                "loaded",
            ),
            // draw-normal (#75: the spec wins, L §8.3's form)
            (
                &[
                    ("1 .. nd step 1", "1 .. nr step 1"),
                    (
                        "  nr = binomial(3, 0.5) \"the card\"",
                        "  nr = normal(2, 1) to 1 \"the card\"",
                    ),
                ],
                "LOAD-RANDOM the draw nr can exceed the last slot of slots (a.tally:29)",
            ),
        ];
        for &(edits, expected) in probes {
            assert_eq!(refusal(&edited(DRAWS, edits)), expected, "{edits:?}");
        }
    }

    /// A model with `same` lines in a version and an observation whose attribute names a
    /// movement (L §6.1, §5.19, §3.1 `key K` of an event kind).
    const SAMES: &str = "model home\n  tally 2\n  on 2026-03-01\n  start 2026-01-01\n  end 2026-12-31\n\nsource card \"a card\"\n\nunit PLN: currency minor 0.01\n\nindex month = month 2026-01..2026-03\n\nindex flat = [a1, a2]\n\nkind persons: parties\n\nkind pays: transfers\n\nkind refunds: transfers\n  attr of_pay: key pays\n\nplace konto: accounts PLN lives 2026-01-01..\n\nplace world: outside lives 2026-01-01..\n\ninput bank: observed\n\ninput card_bank: observed\n\ninput fee[f in flat]: money PLN\n\ninput fee_in[f in flat]: money PLN\n\ninput count: int\n\ninput rent_day: date\n\ndef twice: money PLN = fee[a1] + fee[a1]\n\nmove rent[f in flat]: pays\n  on rent_day\n  leg cash from konto to world amount fee[f]\n\nversion v1\n  cite card\n  governs always\n  known 2026-01-01\n  persons + [ana] lives 2026-01-01..\n  fee[*] = 10.00 PLN\n  fee_in[*] = 10.00 PLN\n  count = 1\n  rent_day = 2026-01-10\n  opening[konto] = 100.00 PLN at 2026-01-01 start\n  bank[r1] = (on: 2026-01-10, kind: pays, leg cash from konto to world amount 10.00 PLN)\n  card_bank[c1] = (on: 2026-01-10, kind: pays, leg cash from konto to world amount 10.00 PLN)\n  bank[r2] = (on: 2026-01-12, kind: refunds, leg cash from world to konto amount 1.00 PLN, of_pay: bank[r1])\n  same bank[r1] = card_bank[c1]\n";

    #[test]
    fn same_lines_and_attributes_naming_a_movement_are_checked_at_load_as_refcore_checks_them() {
        // The load probe's refusal ("loaded" when it loads clean), refcore's text.
        let probes: &[(Edits, &str)] = &[
            // base
            (&[], "loaded"),
            // rows: a row of an input is no side (tally 2.2, S-8)
            (
                &[(
                    "  same bank[r1] = card_bank[c1]",
                    "  same fee[a1] = fee_in[a1]",
                )],
                "LOAD-SAME same fee[a1] = fee_in[a1]: a row of an input and a row of an input (a.tally:57)",
            ),
            // move-row: an instance and an observed row of one model (L §6.1, tally 2.1.8,
            // the user's cut), the row named first
            (
                &[(
                    "  same bank[r1] = card_bank[c1]",
                    "  same rent[a1] = card_bank[c1]",
                )],
                "LOAD-SAME same rent[a1] = card_bank[c1]: an observed row and a planned instance of one model; state fulfils on the row (a.tally:57)",
            ),
            // obs-move: the other order
            (
                &[(
                    "  same bank[r1] = card_bank[c1]",
                    "  same bank[r1] = rent[a1]",
                )],
                "LOAD-SAME same bank[r1] = rent[a1]: an observed row and a planned instance of one model; state fulfils on the row (a.tally:57)",
            ),
            // move-move: two instances still load
            (
                &[(
                    "  same bank[r1] = card_bank[c1]",
                    "  same rent[a1] = rent[a2]",
                )],
                "loaded",
            ),
            // row-move
            (
                &[(
                    "  same bank[r1] = card_bank[c1]",
                    "  same fee[a1] = bank[r1]",
                )],
                "LOAD-SAME same fee[a1] = bank[r1]: a row of an input and a movement (a.tally:57)",
            ),
            // rows of two types: refused as rows, before their types
            (
                &[("  same bank[r1] = card_bank[c1]", "  same fee[a1] = count")],
                "LOAD-SAME same fee[a1] = count: a row of an input and a row of an input (a.tally:57)",
            ),
            // place
            (
                &[("  same bank[r1] = card_bank[c1]", "  same konto = world")],
                "LOAD-SAME same konto = world in a version names a kind or a thing (a.tally:57)",
            ),
            // thing
            (
                &[("  same bank[r1] = card_bank[c1]", "  same ana = bank[r1]")],
                "LOAD-SAME same ana = bank[r1] in a version names a kind or a thing (a.tally:57)",
            ),
            // kind
            (
                &[("  same bank[r1] = card_bank[c1]", "  same bank[r1] = pays")],
                "LOAD-SAME same bank[r1] = pays in a version names a kind or a thing (a.tally:57)",
            ),
            // def
            (
                &[("  same bank[r1] = card_bank[c1]", "  same twice = bank[r1]")],
                "LOAD-SAME same twice = bank[r1]: a def and a movement (a.tally:57)",
            ),
            // def-right
            (
                &[("  same bank[r1] = card_bank[c1]", "  same bank[r1] = twice")],
                "LOAD-SAME same bank[r1] = twice: a movement and a def (a.tally:57)",
            ),
            // index
            (
                &[("  same bank[r1] = card_bank[c1]", "  same month = bank[r1]")],
                "LOAD-SAME same month = bank[r1]: a index and a movement (a.tally:57)",
            ),
            // field
            (
                &[(
                    "  same bank[r1] = card_bank[c1]",
                    "  same bank[r1].cash = card_bank[c1]",
                )],
                "LOAD-SAME same bank[r1].cash = card_bank[c1]: a field path and a movement (a.tally:57)",
            ),
            // unknown
            (
                &[(
                    "  same bank[r1] = card_bank[c1]",
                    "  same bank[r9] = nothing",
                )],
                "LOAD-NAME unknown id nothing (a.tally:57)",
            ),
            // unknown-left
            (
                &[(
                    "  same bank[r1] = card_bank[c1]",
                    "  same nothing = bank[r1]",
                )],
                "LOAD-NAME unknown id nothing (a.tally:57)",
            ),
            // obs-nokey
            (
                &[(
                    "  same bank[r1] = card_bank[c1]",
                    "  same bank = card_bank[c1]",
                )],
                "LOAD-KEY an observation row is named by its id: bank[<id>] (a.tally:57)",
            ),
            // obs-twokeys
            (
                &[(
                    "  same bank[r1] = card_bank[c1]",
                    "  same bank[r1, r2] = card_bank[c1]",
                )],
                "LOAD-KEY an observation row is named by its id: bank[<id>] (a.tally:57)",
            ),
            // row-keys
            (
                &[("  same bank[r1] = card_bank[c1]", "  same fee = fee_in[a1]")],
                "LOAD-KEY wrong number of keys for fee (a.tally:57)",
            ),
            // row-badkey
            (
                &[(
                    "  same bank[r1] = card_bank[c1]",
                    "  same fee[a7] = fee_in[a1]",
                )],
                "LOAD-KEY a7 is not a key of flat (a.tally:57)",
            ),
            // move-keys
            (
                &[("  same bank[r1] = card_bank[c1]", "  same rent = bank[r1]")],
                "LOAD-KEY wrong number of keys for rent (a.tally:57)",
            ),
            // move-badkey
            (
                &[(
                    "  same bank[r1] = card_bank[c1]",
                    "  same rent[a9] = bank[r1]",
                )],
                "LOAD-KEY a9 is not a key of flat (a.tally:57)",
            ),
            // obs-num
            (
                &[(
                    "  same bank[r1] = card_bank[c1]",
                    "  same bank[7] = card_bank[c1]",
                )],
                "loaded",
            ),
            // mvref-move: an instance of a move of the attribute's kind is taken (L §3.1, tally
            // 2.1.6 #86; refcore 2.1.5 refused it, `LOAD-KEY rent[a2] is not a key of pays`)
            (&[("of_pay: bank[r1])", "of_pay: rent[a2])")], "loaded"),
            // mvref-move-nokey
            (
                &[("of_pay: bank[r1])", "of_pay: rent)")],
                "LOAD-KEY wrong number of keys for rent (a.tally:56)",
            ),
            // mvref-move-badkey
            (
                &[("of_pay: bank[r1])", "of_pay: rent[a8])")],
                "LOAD-KEY a8 is not a key of flat (a.tally:56)",
            ),
            // mvref-obs-nokey
            (
                &[("of_pay: bank[r1])", "of_pay: bank)")],
                "LOAD-KEY an observation row is named by its id: bank[<id>] (a.tally:56)",
            ),
            // mvref-obs-two
            (
                &[("of_pay: bank[r1])", "of_pay: bank[r1, r2])")],
                "LOAD-KEY an observation row is named by its id: bank[<id>] (a.tally:56)",
            ),
            // mvref-unknown
            (
                &[("of_pay: bank[r1])", "of_pay: bank[r9])")],
                "LOAD-KEY bank[r9] is not a key of pays (a.tally:56)",
            ),
            // mvref-kind
            (
                &[("of_pay: bank[r1])", "of_pay: bank[r2])")],
                "LOAD-KEY bank[r2] is not a key of pays (a.tally:56)",
            ),
            // mvref-other
            (
                &[("of_pay: bank[r1])", "of_pay: fee[a1])")],
                "LOAD-UNIT a value of the wrong type for bank[r2] (a.tally:56)",
            ),
        ];
        for &(edits, expected) in probes {
            assert_eq!(refusal(&edited(SAMES, edits)), expected, "{edits:?}");
        }
        // M2 builds a version's movements stated `same` at run (G4, the plan's item 3; as picks
        // P26, P36 retired G3's stop): refcore's first line
        let with_ask = edited(SAMES, &[("version v1", "ask q: count\n\nversion v1")]);
        assert_eq!(
            ask_line(&with_ask, "q:"),
            Some("q: 1".to_owned()),
            "an ask over a version's same lines answers at run, as refcore"
        );
    }

    #[test]
    fn a_scenario_s_same_of_an_observed_row_and_an_instance_is_refused_and_two_rows_load() {
        // L §6.1 (tally 2.1.8, the user's cut): a scenario's version is a version of the model
        // it is over, so its line between an observed row and a move instance is refused at
        // load, the base answering; its line between two observed rows loads (refcore's
        // L6_1_same_row_instance_scenario_refused)
        let model = edited(SAMES, &[("version v1", "ask q: count\n\nversion v1")]);
        let scen = |line: &str| {
            format!(
                "scenario sc over home\n  tally 2\n  from 2026-01-01\n\nversion sv\n  cite card\n  governs 2026-01\n  known 2026-02-01\n  {line}\n"
            )
        };
        let refused = [
            ("a.tally", model.clone()),
            ("sc.tally", scen("same rent[a2] = bank[r2]")),
        ];
        let first = |files: &[(&str, String)]| {
            load_lines(files, "q")
                .lines()
                .find(|line| line.starts_with("scenario "))
                .map(str::to_owned)
        };
        assert_eq!(
            first(&refused).as_deref(),
            Some(
                "scenario sc: refused: LOAD-SAME same rent[a2] = bank[r2]: an observed row and a planned instance of one model; state fulfils on the row (sc.tally:9)"
            ),
            "a scenario's version alike"
        );
        let rows = [
            ("a.tally", model),
            ("sc.tally", scen("same bank[r2] = card_bank[c1]")),
        ];
        assert_eq!(first(&rows), None, "two observed rows load");
    }

    /// The load lines (a scenario's refusal, a refusal, a warning) of a run of `files` for
    /// `ask`.
    fn load_lines(files: &[(&str, String)], ask: &str) -> String {
        let given = files
            .iter()
            .map(|(path, text)| tally::Given {
                path: (*path).to_owned(),
                bytes: Some(text.as_bytes().to_vec()),
            })
            .collect();
        let request = tally::Request::new(tally::Asks::Named(vec![ask.to_owned()]));
        match tally::run(tally::Files::new(given), &request) {
            Ok(answer) => answer
                .lines()
                .iter()
                .filter(|line| {
                    line.starts_with("scenario ")
                        || line.starts_with("refused:")
                        || line.starts_with("warning:")
                })
                .cloned()
                .collect::<Vec<String>>()
                .join("\n"),
            Err(_) => "not built".to_owned(),
        }
    }

    #[test]
    fn scenario_expression_rows_and_a_scenario_world_s_asks_are_checked_at_load_as_refcore_checks_them()
     {
        // Each case: its edits of the model and of the scenario, a third file's row over the
        // scenario, and refcore's load lines for a run of the base's ask.
        const MODEL10: &str = "model home\n  tally 2\n  on 2026-03-01\n  start 2026-01-01\n  end 2027-12-31\n\nsource card \"a card\"\n\nunit PLN: currency minor 0.01\n\nindex flat = [a1, a2]\n\nkind pays: transfers\n\nplace konto: accounts PLN lives 2026-01-01..\n\nplace world: outside lives 2026-01-01..\n\ninput amt: money PLN\n\ninput rate: num\n\ninput fee[f in flat]: money PLN\n\ninput rent_day: date\n\ninput bank: observed\n\ndef doubled: money PLN = amt + amt at reader\n\ndef held: money PLN = bal(konto, rent_day) at reader\n\ndef via: money PLN = held + amt at reader\n\nband tax(x: money PLN): money PLN\n\nmove rent[f in flat]: pays\n  on rent_day\n  leg cash from konto to world amount fee[f]\n\nask q: doubled law 2026-03-01\n\nversion card_2026\n  cite card\n  governs always\n  known 2026-01-01\n  amt = 100.00 PLN\n  rate = 0.5\n  fee[*] = 10.00 PLN\n  rent_day = 2026-01-10\n  opening[konto] = 0 PLN at 2026-01-01 start\n  tax: [0 PLN, inf) = 1.00 PLN\n";
        const SCEN10: &str = "scenario raised over home\n  tally 2\n  from 2027-01-01\n\ninput bump: money PLN\n\ndef bumped: money PLN = bump + amt at reader\n\nversion raise_2027\n  cite card\n  governs 2027..\n  known 2026-02-01\n  bump = 5.00 PLN\n  replace amt = 150.00 PLN\n\nask q_raised: doubled in raised law 2027-06-01\n";
        const MORE10: &str = "scenario more over raised\n  tally 2\n  from 2027-01-01\n\nversion more_2027\n  cite card\n  governs 2027..\n  known 2026-02-01\n  replace amt = ROWVALUE\n\nask q_more: doubled in more law 2027-06-01\n";
        let cases: &[(&str, Edits, Edits, Option<&str>, &str)] = &[
            (
                "base",
                &[],
                &[],
                None,
                "warning: WARN-UNREAD def bumped is read by nothing\nwarning: WARN-UNREAD def via is read by nothing\nwarning: WARN-UNREAD input rate is read by nothing",
            ),
            (
                "plain-prefix",
                &[],
                &[(
                    "  replace amt = 150.00 PLN",
                    "  replace amt = home.amt + 50.00 PLN",
                )],
                None,
                "warning: WARN-UNREAD def bumped is read by nothing\nwarning: WARN-UNREAD def via is read by nothing\nwarning: WARN-UNREAD input rate is read by nothing",
            ),
            (
                "times",
                &[],
                &[(
                    "  replace amt = 150.00 PLN",
                    "  replace amt = home.amt * home.rate",
                )],
                None,
                "scenario raised: refused: LOAD-UNIT a row of amt gives a num PLN; a money value needs round or prorata (a num CUR stored as money) (scen.tally:14)\nwarning: WARN-UNREAD def via is read by nothing\nwarning: WARN-UNREAD input rate is read by nothing",
            ),
            (
                "bare-own",
                &[],
                &[(
                    "  replace amt = 150.00 PLN",
                    "  replace amt = bump + 1.00 PLN",
                )],
                None,
                "warning: WARN-UNREAD def bumped is read by nothing\nwarning: WARN-UNREAD def via is read by nothing\nwarning: WARN-UNREAD input rate is read by nothing",
            ),
            (
                "bare-base",
                &[],
                &[(
                    "  replace amt = 150.00 PLN",
                    "  replace amt = doubled + 0.00 PLN",
                )],
                None,
                "warning: WARN-UNREAD def bumped is read by nothing\nwarning: WARN-UNREAD def via is read by nothing\nwarning: WARN-UNREAD input rate is read by nothing",
            ),
            (
                "own-def",
                &[],
                &[(
                    "  replace amt = 150.00 PLN",
                    "  replace amt = bumped + 0.00 PLN",
                )],
                None,
                "warning: WARN-UNREAD def via is read by nothing\nwarning: WARN-UNREAD input rate is read by nothing",
            ),
            (
                "scen-place",
                &[],
                &[
                    (
                        "input bump: money PLN",
                        "input bump: money PLN\n\nplace pot: accounts PLN lives 2026-01-01..",
                    ),
                    (
                        "  replace amt = 150.00 PLN",
                        "  replace amt = bal(pot, 2027-01-01)",
                    ),
                ],
                None,
                "scenario raised: refused: LOAD-SCENARIO the expression row of amt in raised reads the place pot: it reads inputs, bands and defs, never a place or a movement (scen.tally:16)\nwarning: WARN-UNREAD def via is read by nothing\nwarning: WARN-UNREAD input rate is read by nothing",
            ),
            (
                "bal",
                &[],
                &[(
                    "  replace amt = 150.00 PLN",
                    "  replace amt = bal(konto, 2027-01-01)",
                )],
                None,
                "scenario raised: refused: LOAD-SCENARIO the expression row of amt in raised reads the place konto: it reads inputs, bands and defs, never a place or a movement (scen.tally:14)\nwarning: WARN-UNREAD def via is read by nothing\nwarning: WARN-UNREAD input rate is read by nothing",
            ),
            (
                "place",
                &[],
                &[("  replace amt = 150.00 PLN", "  replace amt = home.konto")],
                None,
                "scenario raised: refused: LOAD-SCENARIO home.konto: an expression row reads inputs, bands and defs, never a place (scen.tally:14)\nwarning: WARN-UNREAD def via is read by nothing\nwarning: WARN-UNREAD input rate is read by nothing",
            ),
            (
                "place-bare",
                &[],
                &[(
                    "  replace amt = 150.00 PLN",
                    "  replace amt = konto + 0.00 PLN",
                )],
                None,
                "scenario raised: refused: LOAD-UNIT key accounts + money PLN (scen.tally:14)\nwarning: WARN-UNREAD def via is read by nothing\nwarning: WARN-UNREAD input rate is read by nothing",
            ),
            (
                "unknown",
                &[],
                &[("  replace amt = 150.00 PLN", "  replace amt = home.nothing")],
                None,
                "scenario raised: refused: LOAD-NAME unknown id home.nothing (scen.tally:14)\nwarning: WARN-UNREAD def via is read by nothing\nwarning: WARN-UNREAD input rate is read by nothing",
            ),
            (
                "unknown-keyed",
                &[],
                &[(
                    "  replace amt = 150.00 PLN",
                    "  replace amt = home.nothing[a1]",
                )],
                None,
                "scenario raised: refused: LOAD-NAME unknown id nothing (scen.tally:14)\nwarning: WARN-UNREAD def via is read by nothing\nwarning: WARN-UNREAD input rate is read by nothing",
            ),
            (
                "via-def",
                &[],
                &[("  replace amt = 150.00 PLN", "  replace amt = home.held")],
                None,
                "scenario raised: refused: LOAD-SCENARIO the expression row of amt in raised reads the place konto through held: it reads inputs, bands and defs, never a place or a movement (scen.tally:14)\nwarning: WARN-UNREAD def via is read by nothing\nwarning: WARN-UNREAD input rate is read by nothing",
            ),
            (
                "via-two",
                &[],
                &[("  replace amt = 150.00 PLN", "  replace amt = home.via")],
                None,
                "scenario raised: refused: LOAD-SCENARIO the expression row of amt in raised reads the place konto through via, held: it reads inputs, bands and defs, never a place or a movement (scen.tally:14)\nwarning: WARN-UNREAD def via is read by nothing\nwarning: WARN-UNREAD input rate is read by nothing",
            ),
            (
                "band",
                &[],
                &[(
                    "  replace amt = 150.00 PLN",
                    "  replace amt = home.tax(home.amt)",
                )],
                None,
                "warning: WARN-UNREAD def bumped is read by nothing\nwarning: WARN-UNREAD def via is read by nothing\nwarning: WARN-UNREAD input rate is read by nothing",
            ),
            (
                "band-bare",
                &[],
                &[("  replace amt = 150.00 PLN", "  replace amt = tax(amt)")],
                None,
                "warning: WARN-UNREAD def bumped is read by nothing\nwarning: WARN-UNREAD def via is read by nothing\nwarning: WARN-UNREAD input rate is read by nothing",
            ),
            (
                "wrong-type",
                &[],
                &[("  replace amt = 150.00 PLN", "  replace amt = home.rate")],
                None,
                "scenario raised: refused: LOAD-UNIT a row of amt is num, not money PLN (scen.tally:14)\nwarning: WARN-UNREAD def via is read by nothing\nwarning: WARN-UNREAD input rate is read by nothing",
            ),
            (
                "move",
                &[],
                &[("  replace amt = 150.00 PLN", "  replace amt = home.rent")],
                None,
                "scenario raised: refused: LOAD-SCENARIO home.rent: an expression row reads inputs, bands and defs, never a move (scen.tally:14)\nwarning: WARN-UNREAD def via is read by nothing\nwarning: WARN-UNREAD input rate is read by nothing",
            ),
            (
                "move-keyed",
                &[],
                &[(
                    "  replace amt = 150.00 PLN",
                    "  replace amt = home.rent[a1]",
                )],
                None,
                "scenario raised: refused: LOAD-UNIT a row of amt is key pays, not money PLN (scen.tally:14)\nwarning: WARN-UNREAD def via is read by nothing\nwarning: WARN-UNREAD input rate is read by nothing",
            ),
            (
                "observed",
                &[],
                &[("  replace amt = 150.00 PLN", "  replace amt = home.bank")],
                None,
                "scenario raised: refused: LOAD-KEY an observation is read by its id: bank[<id>] (scen.tally:14)\nwarning: WARN-UNREAD def via is read by nothing\nwarning: WARN-UNREAD input rate is read by nothing",
            ),
            (
                "figure",
                &[],
                &[("  replace amt = 150.00 PLN", "  replace amt = 100")],
                None,
                "warning: WARN-UNREAD def bumped is read by nothing\nwarning: WARN-UNREAD def via is read by nothing\nwarning: WARN-UNREAD input rate is read by nothing",
            ),
            (
                "figure-money",
                &[],
                &[("  replace amt = 150.00 PLN", "  replace amt = 100.00")],
                None,
                "warning: WARN-UNREAD def bumped is read by nothing\nwarning: WARN-UNREAD def via is read by nothing\nwarning: WARN-UNREAD input rate is read by nothing",
            ),
            (
                "date",
                &[],
                &[(
                    "  replace amt = 150.00 PLN",
                    "  replace amt = home.rent_day",
                )],
                None,
                "scenario raised: refused: LOAD-UNIT a row of amt is date, not money PLN (scen.tally:14)\nwarning: WARN-UNREAD def via is read by nothing\nwarning: WARN-UNREAD input rate is read by nothing",
            ),
            (
                "own-prefixed",
                &[],
                &[("  replace amt = 150.00 PLN", "  replace amt = home.bump")],
                None,
                "scenario raised: refused: LOAD-SCENARIO home.bump: bump is declared in scenario raised, not in the base (scen.tally:14)\nwarning: WARN-UNREAD def via is read by nothing\nwarning: WARN-UNREAD input rate is read by nothing",
            ),
            (
                "index",
                &[],
                &[("  replace amt = 150.00 PLN", "  replace amt = home.flat")],
                None,
                "scenario raised: refused: LOAD-SCENARIO home.flat: an expression row reads inputs, bands and defs, never a index (scen.tally:14)\nwarning: WARN-UNREAD def via is read by nothing\nwarning: WARN-UNREAD input rate is read by nothing",
            ),
            (
                "kind",
                &[],
                &[("  replace amt = 150.00 PLN", "  replace amt = home.pays")],
                None,
                "scenario raised: refused: LOAD-SCENARIO home.pays: an expression row reads inputs, bands and defs, never a kind (scen.tally:14)\nwarning: WARN-UNREAD def via is read by nothing\nwarning: WARN-UNREAD input rate is read by nothing",
            ),
            (
                "self",
                &[],
                &[("  replace amt = 150.00 PLN", "  replace amt = home.amt")],
                None,
                "warning: WARN-UNREAD def bumped is read by nothing\nwarning: WARN-UNREAD def via is read by nothing\nwarning: WARN-UNREAD input rate is read by nothing",
            ),
            (
                "self-bare",
                &[],
                &[(
                    "  replace amt = 150.00 PLN",
                    "  replace amt = amt + 1.00 PLN",
                )],
                None,
                "warning: WARN-UNREAD def bumped is read by nothing\nwarning: WARN-UNREAD def via is read by nothing\nwarning: WARN-UNREAD input rate is read by nothing",
            ),
            (
                "self-def",
                &[],
                &[("  replace amt = 150.00 PLN", "  replace amt = home.doubled")],
                None,
                "warning: WARN-UNREAD def bumped is read by nothing\nwarning: WARN-UNREAD def via is read by nothing\nwarning: WARN-UNREAD input rate is read by nothing",
            ),
            (
                "flows",
                &[],
                &[(
                    "  replace amt = 150.00 PLN",
                    "  replace amt = flows(konto, 2026-01-01..2026-02-01)",
                )],
                None,
                "scenario raised: refused: LOAD-SCENARIO the expression row of amt in raised reads the place konto: it reads inputs, bands and defs, never a place or a movement (scen.tally:14)\nwarning: WARN-UNREAD def via is read by nothing\nwarning: WARN-UNREAD input rate is read by nothing",
            ),
            (
                "agg",
                &[],
                &[(
                    "  replace amt = 150.00 PLN",
                    "  replace amt = sum(home.fee[f] for f in flat)",
                )],
                None,
                "warning: WARN-UNREAD def bumped is read by nothing\nwarning: WARN-UNREAD def via is read by nothing\nwarning: WARN-UNREAD input rate is read by nothing",
            ),
            (
                "agg-bare",
                &[],
                &[(
                    "  replace amt = 150.00 PLN",
                    "  replace amt = sum(fee[f] for f in flat)",
                )],
                None,
                "warning: WARN-UNREAD def bumped is read by nothing\nwarning: WARN-UNREAD def via is read by nothing\nwarning: WARN-UNREAD input rate is read by nothing",
            ),
            (
                "def-given",
                &[
                    (
                        "def doubled: money PLN = amt + amt at reader",
                        "def doubled[f in flat]: money PLN = fee[f] at reader",
                    ),
                    ("ask q: doubled law", "ask q: doubled[a1] law"),
                ],
                &[
                    ("ask q_raised: doubled in", "ask q_raised: doubled[a1] in"),
                    (
                        "  replace amt = 150.00 PLN",
                        "  given doubled[a1] = home.fee[a1] * 2",
                    ),
                ],
                None,
                "warning: WARN-UNREAD def bumped is read by nothing\nwarning: WARN-UNREAD def via is read by nothing\nwarning: WARN-UNREAD input rate is read by nothing",
            ),
            (
                "def-given-place",
                &[
                    (
                        "def doubled: money PLN = amt + amt at reader",
                        "def doubled[f in flat]: money PLN = fee[f] at reader",
                    ),
                    ("ask q: doubled law", "ask q: doubled[a1] law"),
                ],
                &[
                    ("ask q_raised: doubled in", "ask q_raised: doubled[a1] in"),
                    (
                        "  replace amt = 150.00 PLN",
                        "  given doubled[a1] = home.held",
                    ),
                ],
                None,
                "scenario raised: refused: LOAD-SCENARIO the expression row of doubled in raised reads the place konto through held: it reads inputs, bands and defs, never a place or a movement (scen.tally:14)\nwarning: WARN-UNREAD def via is read by nothing\nwarning: WARN-UNREAD input rate is read by nothing",
            ),
            (
                "two-faults",
                &[],
                &[(
                    "  replace amt = 150.00 PLN",
                    "  replace amt = home.konto + home.nothing",
                )],
                None,
                "scenario raised: refused: LOAD-SCENARIO home.konto: an expression row reads inputs, bands and defs, never a place (scen.tally:14)\nwarning: WARN-UNREAD def via is read by nothing\nwarning: WARN-UNREAD input rate is read by nothing",
            ),
            (
                "bal-prefixed",
                &[],
                &[(
                    "  replace amt = 150.00 PLN",
                    "  replace amt = bal(home.konto, 2027-01-01)",
                )],
                None,
                "scenario raised: refused: LOAD-SCENARIO home.konto: an expression row reads inputs, bands and defs, never a place (scen.tally:14)\nwarning: WARN-UNREAD def via is read by nothing\nwarning: WARN-UNREAD input rate is read by nothing",
            ),
            (
                "flows-prefixed",
                &[],
                &[(
                    "  replace amt = 150.00 PLN",
                    "  replace amt = flows(home.konto, 2026-01-01..2026-02-01)",
                )],
                None,
                "scenario raised: refused: LOAD-SCENARIO home.konto: an expression row reads inputs, bands and defs, never a place (scen.tally:14)\nwarning: WARN-UNREAD def via is read by nothing\nwarning: WARN-UNREAD input rate is read by nothing",
            ),
            (
                "value-prefixed",
                &[],
                &[(
                    "  replace amt = 150.00 PLN",
                    "  replace amt = value(home.konto, 2027-01-01) in PLN",
                )],
                None,
                "scenario raised: refused: LOAD-SCENARIO home.konto: an expression row reads inputs, bands and defs, never a place (scen.tally:14)\nwarning: WARN-UNREAD def via is read by nothing\nwarning: WARN-UNREAD input rate is read by nothing",
            ),
            (
                "field-prefixed",
                &[],
                &[(
                    "  replace amt = 150.00 PLN",
                    "  replace amt = home.rent.cash",
                )],
                None,
                "scenario raised: refused: LOAD-SCENARIO home.rent: an expression row reads inputs, bands and defs, never a move (scen.tally:14)\nwarning: WARN-UNREAD def via is read by nothing\nwarning: WARN-UNREAD input rate is read by nothing",
            ),
            (
                "band-unknown",
                &[],
                &[(
                    "  replace amt = 150.00 PLN",
                    "  replace amt = home.nosuch(home.amt)",
                )],
                None,
                "scenario raised: refused: LOAD-NAME unknown id nosuch (scen.tally:14)\nwarning: WARN-UNREAD def via is read by nothing\nwarning: WARN-UNREAD input rate is read by nothing",
            ),
            (
                "band-other",
                &[],
                &[(
                    "  replace amt = 150.00 PLN",
                    "  replace amt = other.tax(home.amt)",
                )],
                None,
                "scenario raised: refused: LOAD-NAME unknown id other.tax (scen.tally:14)\nwarning: WARN-UNREAD def via is read by nothing\nwarning: WARN-UNREAD input rate is read by nothing",
            ),
            (
                "prefix-other",
                &[],
                &[("  replace amt = 150.00 PLN", "  replace amt = other.amt")],
                None,
                "scenario raised: refused: LOAD-NAME unknown id other.amt (scen.tally:14)\nwarning: WARN-UNREAD def via is read by nothing\nwarning: WARN-UNREAD input rate is read by nothing",
            ),
            (
                "in-agg",
                &[],
                &[(
                    "  replace amt = 150.00 PLN",
                    "  replace amt = sum(home.fee[f] for f in home.flat)",
                )],
                None,
                "scenario raised: refused: LOAD-NAME unknown id flat (scen.tally:14)\nwarning: WARN-UNREAD def via is read by nothing\nwarning: WARN-UNREAD input rate is read by nothing",
            ),
            (
                "round",
                &[],
                &[(
                    "  replace amt = 150.00 PLN",
                    "  replace amt = round(home.amt * home.rate, 0.01 PLN, half-up)",
                )],
                None,
                "warning: WARN-UNREAD def bumped is read by nothing\nwarning: WARN-UNREAD def via is read by nothing",
            ),
            (
                "as-if",
                &[],
                &[(
                    "  replace amt = 150.00 PLN",
                    "  replace amt = home.doubled as if {amt = 1.00 PLN}",
                )],
                None,
                "warning: WARN-UNREAD def bumped is read by nothing\nwarning: WARN-UNREAD def via is read by nothing\nwarning: WARN-UNREAD input rate is read by nothing",
            ),
            (
                "unknown-then-type",
                &[],
                &[(
                    "  replace amt = 150.00 PLN",
                    "  replace amt = home.nothing + home.rate",
                )],
                None,
                "scenario raised: refused: LOAD-NAME unknown id home.nothing (scen.tally:14)\nwarning: WARN-UNREAD def via is read by nothing\nwarning: WARN-UNREAD input rate is read by nothing",
            ),
            (
                "type-then-unknown",
                &[],
                &[(
                    "  replace amt = 150.00 PLN",
                    "  replace amt = home.rent_day + home.nothing",
                )],
                None,
                "scenario raised: refused: LOAD-NAME unknown id home.nothing (scen.tally:14)\nwarning: WARN-UNREAD def via is read by nothing\nwarning: WARN-UNREAD input rate is read by nothing",
            ),
            (
                "filter-base-ask",
                &[(
                    "ask q: doubled law 2026-03-01",
                    "ask q: doubled law 2026-03-01\n\nask q2: amt",
                )],
                &[],
                None,
                "warning: WARN-UNREAD def bumped is read by nothing\nwarning: WARN-UNREAD def via is read by nothing\nwarning: WARN-UNREAD input rate is read by nothing",
            ),
            (
                "filter-in-ask",
                &[(
                    "ask q: doubled law 2026-03-01",
                    "ask q: doubled law 2026-03-01\n\nask q2: amt in raised",
                )],
                &[],
                None,
                "scenario raised: refused: LOAD-LAWDATE ask q2 reads law-dated amt directly, without law (model.tally:43)\nwarning: WARN-UNREAD def via is read by nothing\nwarning: WARN-UNREAD input rate is read by nothing",
            ),
            (
                "filter-pin-ask",
                &[(
                    "ask q: doubled law 2026-03-01",
                    "ask q: doubled law 2026-03-01\n\nask q2: amt with scenario raised",
                )],
                &[],
                None,
                "scenario raised: refused: LOAD-LAWDATE ask q2 reads law-dated amt directly, without law (model.tally:43)\nwarning: WARN-UNREAD def via is read by nothing\nwarning: WARN-UNREAD input rate is read by nothing",
            ),
            (
                "filter-asif-ask",
                &[(
                    "ask q: doubled law 2026-03-01",
                    "ask q: doubled law 2026-03-01\n\nask q2: amt as if {scenario raised}",
                )],
                &[],
                None,
                "scenario raised: refused: LOAD-LAWDATE ask q2 reads law-dated amt directly, without law (model.tally:43)\nwarning: WARN-UNREAD def via is read by nothing\nwarning: WARN-UNREAD input rate is read by nothing",
            ),
            (
                "filter-diff-ask",
                &[(
                    "ask q: doubled law 2026-03-01",
                    "ask q: doubled law 2026-03-01\n\nask q2: diff(amt) in raised against home",
                )],
                &[],
                None,
                "scenario raised: refused: LOAD-LAWDATE ask q2 reads law-dated amt directly, without law (model.tally:43)\nwarning: WARN-UNREAD def via is read by nothing\nwarning: WARN-UNREAD input rate is read by nothing",
            ),
            (
                "filter-scen-ask",
                &[],
                &[(
                    "ask q_raised: doubled in raised law 2027-06-01",
                    "ask q_raised: amt in raised",
                )],
                None,
                "scenario raised: refused: LOAD-LAWDATE ask q_raised reads law-dated amt directly, without law (scen.tally:16)\nwarning: WARN-UNREAD def via is read by nothing\nwarning: WARN-UNREAD input rate is read by nothing",
            ),
            (
                "filter-asif-def",
                &[
                    (
                        "ask q: doubled law 2026-03-01",
                        "ask q: doubled law 2026-03-01\n\nask q2: lifted, amt",
                    ),
                    (
                        "def via: money PLN = held + amt at reader",
                        "def via: money PLN = held + amt at reader\n\ndef lifted: num = rate as if {scenario raised}",
                    ),
                ],
                &[],
                None,
                "scenario raised: refused: LOAD-LAWDATE ask q2 reads law-dated amt directly, without law (model.tally:45)\nwarning: WARN-UNREAD def via is read by nothing",
            ),
            (
                "stack-raised",
                &[],
                &[],
                Some("raised.amt + 1.00 PLN"),
                "warning: WARN-UNREAD def bumped is read by nothing\nwarning: WARN-UNREAD def via is read by nothing\nwarning: WARN-UNREAD input rate is read by nothing",
            ),
            (
                "stack-raised-bump",
                &[],
                &[],
                Some("raised.bump"),
                "warning: WARN-UNREAD def bumped is read by nothing\nwarning: WARN-UNREAD def via is read by nothing\nwarning: WARN-UNREAD input rate is read by nothing",
            ),
            (
                "stack-home",
                &[],
                &[],
                Some("home.amt"),
                "scenario more: refused: LOAD-NAME unknown id home.amt (more.tally:9)\nwarning: WARN-UNREAD def bumped is read by nothing\nwarning: WARN-UNREAD def via is read by nothing\nwarning: WARN-UNREAD input rate is read by nothing",
            ),
            (
                "stack-bare-bump",
                &[],
                &[],
                Some("bump + 0.00 PLN"),
                "warning: WARN-UNREAD def bumped is read by nothing\nwarning: WARN-UNREAD def via is read by nothing\nwarning: WARN-UNREAD input rate is read by nothing",
            ),
            (
                "stack-raised-bumped",
                &[],
                &[],
                Some("raised.bumped"),
                "warning: WARN-UNREAD def via is read by nothing\nwarning: WARN-UNREAD input rate is read by nothing",
            ),
        ];
        for &(name, model_edits, scen_edits, more, expected) in cases {
            let mut files = vec![
                ("model.tally", edited(MODEL10, model_edits)),
                ("scen.tally", edited(SCEN10, scen_edits)),
            ];
            if let Some(row) = more {
                files.push(("more.tally", MORE10.replace("ROWVALUE", row)));
            }
            assert_eq!(load_lines(&files, "q"), expected, "{name}");
        }
    }

    #[test]
    fn a_prefix_that_names_nothing_and_a_member_s_ask_are_refused_at_load_as_refcore_refuses_them()
    {
        // Each case: its edits of one model, or of a joint model over one member (its pin
        // refcore's hash of the member's text), and refcore's load lines for a run of `zz`.
        const ONE: &str = "model home\n  tally 2\n  on 2026-03-01\n  start 2026-01-01\n  end 2026-12-31\n\nsource card \"a card\"\n\nunit PLN: currency minor 0.01\n\nindex flat = [a1, a2]\n\nindex mon = month 2026-01..2026-03\n\nkind pays: transfers\n\nplace konto: accounts PLN lives 2026-01-01..\n\nplace world: outside lives 2026-01-01..\n\ninput amt: money PLN\n\ninput fee[f in flat]: money PLN\n\nband zb(x: money PLN): money PLN\n\ndef twice: money PLN = amt + amt\n\nask q: twice\n\nversion v1\n  cite card\n  governs always\n  known 2026-01-01\n  amt = 1.00 PLN\n  fee[*] = 1.00 PLN\n  zb: [0 PLN, inf) = 1.00 PLN\n";
        const MEMBER: &str = "model ana\n  tally 2\n  on 2026-03-01\n  start 2026-01-01\n  end 2026-12-31\n\nsource card \"a card\"\n\nunit PLN: currency minor 0.01\n\nindex flat = [a1, a2]\n\nkind persons: parties\n\ninput pay: money PLN\n\ninput fee[f in flat]: money PLN\n\nband zb(x: money PLN): money PLN\n\ndef twice: money PLN = pay + pay\n\nask q: twice\n\nversion card_2026\n  cite card\n  governs always\n  known 2026-01-01\n  pay = 4 000.00 PLN \"the card\"\n  fee[*] = 1.00 PLN\n  zb: [0 PLN, inf) = 1.00 PLN\n";
        const JOINT: &str = "model family\n  tally 2\n  on 2026-03-01\n  start 2026-01-01\n  end 2026-12-31\n  use a = \"a/a.tally\" sha256 \"5ba1fbfee97c6932c395c3b73d2e43b1021ff5b7ce17df9b40017d28777b7294\"\n\nsource jc \"a joint card\"\n\nunit PLN: currency minor 0.01\n\ninput own: money PLN\n\ndef d: money PLN = own + a.twice\n\nask x: d\n\nversion jv\n  cite jc\n  governs always\n  known 2026-01-01\n  own = 1.00 PLN\n";
        let alone: &[(&str, Edits, &str)] = &[
            (
                "member-row",
                &[("  amt = 1.00 PLN", "  a.amt = 1.00 PLN")],
                "refused: LOAD-NAME unknown id a.amt (a.tally:35)",
            ),
            (
                "member-def",
                &[(
                    "def twice: money PLN = amt + amt",
                    "def twice: money PLN = a.amt + amt",
                )],
                "refused: LOAD-NAME unknown id a.amt (a.tally:27)",
            ),
            (
                "member-bind",
                &[(
                    "def twice: money PLN = amt + amt",
                    "def twice: money PLN = sum(fee[f] for f in a.flat)",
                )],
                "refused: LOAD-NAME unknown id flat (a.tally:27)",
            ),
            (
                "member-index-bind",
                &[(
                    "input fee[f in flat]: money PLN",
                    "input fee[f in a.flat]: money PLN",
                )],
                "refused: LOAD-NAME unknown id a.flat (a.tally:23)",
            ),
            (
                "member-def-bind",
                &[(
                    "def twice: money PLN = amt + amt",
                    "def twice[f in a.flat]: money PLN = amt + amt",
                )],
                "refused: LOAD-NAME unknown id a.flat (a.tally:27)",
            ),
            (
                "member-move-kind",
                &[(
                    "def twice: money PLN = amt + amt",
                    "def twice: money PLN = amt + amt\n\nmove pay: a.pays\n  on 2026-01-05\n  leg cash from konto to world amount amt",
                )],
                "refused: LOAD-NAME unknown id a.pays (a.tally:29)",
            ),
            (
                "member-key-type",
                &[(
                    "input amt: money PLN",
                    "input amt: money PLN\n\ninput which: key a.flat",
                )],
                "refused: LOAD-NAME unknown id a.flat (a.tally:23)",
            ),
            (
                "member-rule",
                &[("  amt = 1.00 PLN", "  replace rule a.twice.base = amt")],
                "refused: LOAD-NAME unknown id a.twice (a.tally:35)",
            ),
            (
                "member-band-row",
                &[(
                    "  zb: [0 PLN, inf) = 1.00 PLN",
                    "  a.zb: [0 PLN, inf) = 1.00 PLN",
                )],
                "refused: LOAD-NAME unknown id a.zb (a.tally:37)",
            ),
            (
                "member-entry",
                &[
                    (
                        "kind pays: transfers",
                        "kind pays: transfers\n\nkind persons: parties",
                    ),
                    (
                        "  amt = 1.00 PLN",
                        "  a.persons + [ana] lives 2026-01-01..\n  amt = 1.00 PLN",
                    ),
                ],
                "refused: LOAD-NAME unknown id persons (a.tally:37)",
            ),
            (
                "member-given",
                &[(
                    "  amt = 1.00 PLN",
                    "  given a.twice = 1.00 PLN\n  amt = 1.00 PLN",
                )],
                "refused: LOAD-NAME unknown id a.twice (a.tally:35)",
            ),
        ];
        let joint: &[(&str, Edits, &str)] = &[
            ("base", &[], "refused: REQ-ASK no ask zz"),
            (
                "expr-unknown",
                &[("own + a.twice", "own + a.zz")],
                "refused: LOAD-NAME unknown id a.zz (joint.tally:14)",
            ),
            (
                "expr-ask",
                &[("own + a.twice", "own + a.q")],
                "refused: LOAD-PARSE cannot parse: ask a.q is not a value (joint.tally:14)",
            ),
            (
                "expr-nomember",
                &[("own + a.twice", "own + b.twice")],
                "refused: LOAD-NAME unknown id b.twice (joint.tally:14)",
            ),
            (
                "row-member",
                &[("  own = 1.00 PLN", "  own = 1.00 PLN\n  a.pay = 2.00 PLN")],
                "refused: LOAD-SAME the joint model states a.pay, an item of member a that no same line joins (joint.tally:23)",
            ),
            (
                "row-unknown",
                &[("  own = 1.00 PLN", "  own = 1.00 PLN\n  a.zz = 2.00 PLN")],
                "refused: LOAD-NAME unknown id a.zz (joint.tally:23)",
            ),
            (
                "row-nomember",
                &[("  own = 1.00 PLN", "  own = 1.00 PLN\n  b.pay = 2.00 PLN")],
                "refused: LOAD-NAME unknown id b.pay (joint.tally:23)",
            ),
            (
                "given-member",
                &[(
                    "  own = 1.00 PLN",
                    "  own = 1.00 PLN\n  given a.twice = 2.00 PLN",
                )],
                "refused: REQ-ASK no ask zz",
            ),
            (
                "band-member",
                &[(
                    "  own = 1.00 PLN",
                    "  own = 1.00 PLN\n  a.zb: [0 PLN, inf) = 2.00 PLN",
                )],
                "refused: LOAD-OVERLAP band a.zb: tables of jv and a.card_2026 overlap, known the same day (joint.tally:23)",
            ),
            (
                "rule-member",
                &[(
                    "  own = 1.00 PLN",
                    "  own = 1.00 PLN\n  replace rule a.twice.base = own",
                )],
                "refused: REQ-ASK no ask zz",
            ),
            (
                "entry-member",
                &[(
                    "  own = 1.00 PLN",
                    "  own = 1.00 PLN\n  a.persons + [ola] lives 2026-01-01..",
                )],
                "refused: REQ-ASK no ask zz",
            ),
            (
                "entry-unknown",
                &[(
                    "  own = 1.00 PLN",
                    "  own = 1.00 PLN\n  a.zz + [ola] lives 2026-01-01..",
                )],
                "refused: LOAD-NAME unknown id zz (joint.tally:23)",
            ),
            (
                "bind-member",
                &[(
                    "def d: money PLN = own + a.twice",
                    "def d[f in a.flat]: money PLN = own + a.fee[f]",
                )],
                "refused: LOAD-KEY wrong number of keys for d: 0, not 1 (joint.tally:16)",
            ),
            (
                "bind-unknown",
                &[(
                    "def d: money PLN = own + a.twice",
                    "def d[f in a.zz]: money PLN = own",
                )],
                "refused: LOAD-NAME unknown id a.zz (joint.tally:14)",
            ),
            (
                "bind-nomember",
                &[(
                    "def d: money PLN = own + a.twice",
                    "def d[f in b.flat]: money PLN = own",
                )],
                "refused: LOAD-NAME unknown id b.flat (joint.tally:14)",
            ),
            (
                "key-member",
                &[(
                    "input own: money PLN",
                    "input own: money PLN\n\ninput which: key a.flat",
                )],
                "refused: REQ-ASK no ask zz",
            ),
            (
                "key-unknown",
                &[(
                    "input own: money PLN",
                    "input own: money PLN\n\ninput which: key a.zz",
                )],
                "refused: LOAD-NAME unknown id a.zz (joint.tally:14)",
            ),
            (
                "agg-unknown",
                &[("own + a.twice", "own + sum(a.fee[f] for f in a.zz)")],
                "refused: LOAD-NAME unknown id zz (joint.tally:14)",
            ),
            (
                "call-unknown",
                &[("own + a.twice", "own + a.zz(own)")],
                "refused: LOAD-NAME unknown id a.zz (joint.tally:14)",
            ),
            (
                "call-member",
                &[("own + a.twice", "own + a.zb(own)")],
                "refused: REQ-ASK no ask zz",
            ),
            (
                "call-ask",
                &[("own + a.twice", "own + a.q(own)")],
                "refused: LOAD-PARSE cannot parse: a.q is not a band, and there are no user functions (joint.tally:14)",
            ),
            (
                "call-def",
                &[("own + a.twice", "own + a.twice(own)")],
                "refused: LOAD-PARSE cannot parse: a.twice is not called (joint.tally:14)",
            ),
            (
                "expr-ask-keyed",
                &[("own + a.twice", "own + a.q[a1]")],
                "refused: LOAD-PARSE cannot parse: ask a.q is not a value (joint.tally:14)",
            ),
            (
                "expr-unknown-keyed",
                &[("own + a.twice", "own + a.zz[a1]")],
                "refused: LOAD-NAME unknown id a.zz (joint.tally:14)",
            ),
            (
                "expr-source",
                &[("own + a.twice", "own + a.card")],
                "refused: LOAD-PARSE cannot parse: source a.card is not a value (joint.tally:14)",
            ),
            (
                "ask-of-ask",
                &[("ask x: d", "ask x: a.q")],
                "refused: LOAD-PARSE cannot parse: ask a.q is not a value (joint.tally:16)",
            ),
            (
                "agg-ask",
                &[("own + a.twice", "own + sum(a.fee[f] for f in a.q)")],
                "refused: LOAD-NAME unknown id q (joint.tally:14)",
            ),
        ];
        for &(name, edits, expected) in alone {
            let files = [("a.tally", edited(ONE, edits))];
            assert_eq!(load_lines(&files, "zz"), expected, "{name}");
        }
        for &(name, edits, expected) in joint {
            let files = [
                ("joint.tally", edited(JOINT, edits)),
                ("a/a.tally", MEMBER.to_owned()),
            ];
            assert_eq!(load_lines(&files, "zz"), expected, "{name}");
        }
    }

    /// The M0 gate's B2 and B6 (G11): `lifespan` had no typing arm, so every form below
    /// loaded; a path count past 64 bits was `ENGINE-INVARIANT`. Each expected text is
    /// refcore's load line for a run of `zz` (`tmp/m0/g11/p.py`); no T vector holds `lifespan`.
    #[test]
    fn lifespan_and_a_path_count_of_any_size_are_checked_at_load_as_refcore_checks_them() {
        const ONE: &str = "model home\n  tally 2\n  on 2026-03-01\n  start 2026-01-01\n  end 2026-12-31\n\nsource card \"a card\"\n\nunit PLN: currency minor 0.01\n\nindex flat = [a1, a2]\n\nkind pays: transfers\n\nplace konto: accounts PLN lives 2026-01-01..\n\nplace world: outside lives 2026-01-01..\n\ninput amt: money PLN\n\ninput r: num\n\ninput fee[f in flat]: money PLN\n\ndef twice: money PLN = amt + amt\n\nask q: twice\n\nversion v1\n  cite card\n  governs always\n  known 2026-01-01\n  amt = 1.00 PLN\n  r = 1\n  fee[*] = 1.00 PLN\n";
        const DEF: &str = "def twice: money PLN = amt + amt";
        const ASK: &str = "ask q: twice";
        let no_ask = "refused: REQ-ASK no ask zz";
        let lifespan: &[(&str, &str, &str)] = &[
            ("ok", "def ls: date = lifespan(konto).from", no_ask),
            ("to", "def ls: date = lifespan(world).to", no_ask),
            (
                "kind",
                "def ls[p in accounts]: date = lifespan(p).to",
                no_ask,
            ),
            (
                "two",
                "def ls: date = lifespan(konto, world).from",
                "refused: LOAD-PARSE cannot parse: lifespan takes 1 arguments (a.tally:27)",
            ),
            (
                "none",
                "def ls: date = lifespan().from",
                "refused: LOAD-PARSE cannot parse: lifespan takes 1 arguments (a.tally:27)",
            ),
            (
                "field",
                "def ls: date = lifespan(konto).zz",
                "refused: LOAD-FIELD zz is not a field of (from date, to date) (a.tally:27)",
            ),
            (
                "index-key",
                "def ls: date = lifespan(a1).from",
                "refused: LOAD-UNIT lifespan of keylit, not a thing (a.tally:27)",
            ),
            (
                "unknown",
                "def ls: date = lifespan(nope).to",
                "refused: LOAD-UNIT lifespan of keylit, not a thing (a.tally:27)",
            ),
            (
                "money",
                "def ls: date = lifespan(amt).from",
                "refused: LOAD-UNIT lifespan of money PLN, not a thing (a.tally:27)",
            ),
            (
                "bound",
                "def ls[f in flat]: date = lifespan(f).from",
                "refused: LOAD-UNIT lifespan of key flat, not a thing (a.tally:27)",
            ),
            (
                "whole",
                "def ls: date = lifespan(konto)",
                "refused: LOAD-UNIT rule base of ls is (from date, to date), not date (a.tally:27)",
            ),
            (
                "num",
                "def ls: num = lifespan(konto).from",
                "refused: LOAD-UNIT rule base of ls is date, not num (a.tally:27)",
            ),
            (
                "kind-name",
                "def ls: date = lifespan(accounts).to",
                "refused: LOAD-PARSE cannot parse: kind accounts stands only in a binding or a membership test (a.tally:27)",
            ),
            (
                "int",
                "def ls: date = lifespan(3).from",
                "refused: LOAD-LITERAL figure 3 in a rule; make it a row (a.tally:27)",
            ),
            // The second review's leftovers 2 and 3 (G12): a prelude attribute is `dyn`, an
            // adjustment's `adjusts` a key of `events`, and `lifespan` passes no type it
            // doesn't see (`tmp/m0/g12/p.py`, `t-*`).
            (
                "change",
                "def ls: date = argmax(1 for a in adjustments over ..).change",
                "refused: LOAD-UNIT rule base of ls is dyn, not date (a.tally:27)",
            ),
            (
                "of-change",
                "def ls: date = lifespan(argmax(1 for a in adjustments over ..).change).from",
                "refused: LOAD-UNIT lifespan of dyn, not a thing (a.tally:27)",
            ),
            (
                "adjusts",
                "def ls: date = argmax(1 for a in adjustments over ..).adjusts",
                "refused: LOAD-UNIT rule base of ls is key events, not date (a.tally:27)",
            ),
            // G14, G13 fix's B6: `.adjusts` is a movement, whose lifespan load refuses (L §5.7,
            // §8.4), where refcore loads it and its run crashes (G14's STOP-REPORT)
            (
                "of-adjusts",
                "def ls: date = lifespan(argmax(1 for a in adjustments over ..).adjusts).from",
                "refused: LOAD-UNIT lifespan of key events: a movement has its day, not a lifespan (a.tally:27)",
            ),
            (
                "adjusts-day",
                "def ls: date = argmax(1 for a in adjustments over ..).adjusts.day",
                no_ask,
            ),
            // G12 (2 of 2): a field of `.adjusts` is read by name over the event kinds, else
            // `LOAD-FIELD`, as is a field no kind test can narrow (`t-adjusts-zz`, `t-zz`).
            (
                "adjusts-zz",
                "def ls: date = argmax(1 for a in adjustments over ..).adjusts.zz",
                "refused: LOAD-FIELD zz is not a field of events (a.tally:27)",
            ),
            (
                "adjusts-leg",
                "def ls: date = argmax(1 for a in adjustments over ..).adjusts.cash",
                "refused: LOAD-UNIT rule base of ls is (from key places, to key places, amount dyn, day date), not date (a.tally:27)",
            ),
            (
                "zz",
                "def ls: date = argmax(1 for a in adjustments over ..).zz",
                "refused: LOAD-FIELD zz is not a field of adjustments (a.tally:27)",
            ),
            // G13, the third review's G1: `lifespan` of a bound name's field, which load
            // types `Unseen`, loads as in refcore, over `events` and under a kind test
            // (`t-g1-events`, `t-g1-test`).
            (
                "of-events-field",
                "kind gifts: event certain\n  leg cash: PLN\n  attr giver: key accounts\n\ndef early: int = count(e in events over .. where lifespan(e.giver).from < e.day)",
                no_ask,
            ),
            (
                "of-tested-field",
                "kind gifts: event certain\n  leg cash: PLN\n  attr giver: key accounts\n\ndef early: int = count(e in events over .. where e in gifts and lifespan(e.giver).from < e.day)",
                no_ask,
            ),
            // G13, S1: a unit power past 64 is `LOAD-LIMIT` at its line (L §7.6 item 4, tally
            // 2.1.6, #89), never `ENGINE-INVARIANT` (T's `basic/s1-def-pct`, `s1-def-pow`).
            (
                "unit-digits",
                "def y: num = 1 %^3000",
                "refused: LOAD-LIMIT unit % has a power past 64 (a.tally:27)",
            ),
            (
                "unit-power",
                "def y: num = 1 PLN^9223372036854775807*PLN",
                "refused: LOAD-LIMIT unit PLN has a power past 64 (a.tally:27)",
            ),
        ];
        for &(name, def, expected) in lifespan {
            let added = format!("{DEF}\n\n{def}");
            let files = [("a.tally", edited(ONE, &[(DEF, added.as_str())]))];
            assert_eq!(load_lines(&files, "zz"), expected, "lifespan {name}");
        }
        let paths: &[(&str, &str, &str)] = &[
            (
                "path-alone",
                "ask q: twice path 99999999999999999999",
                "refused: LOAD-PARSE cannot parse: path 99999999999999999999 without paths N seed S (a.tally:27)",
            ),
            (
                "path-past-n",
                "ask q: twice paths 3 seed 1 path 99999999999999999999",
                "refused: LOAD-DOMAIN path 99999999999999999999 is outside 1..3 (a.tally:27)",
            ),
            (
                "both-big",
                "ask q: twice paths 99999999999999999999 seed 1 path 999999999999999999999",
                "refused: LOAD-DOMAIN path 999999999999999999999 is outside 1..99999999999999999999 (a.tally:27)",
            ),
            (
                "n-big",
                "ask q: twice paths 99999999999999999999 seed 1 path 1",
                no_ask,
            ),
            (
                "zero",
                "ask q: twice paths 0 seed 1",
                "refused: LOAD-DOMAIN paths 0: N is at least 1 (a.tally:27)",
            ),
        ];
        for &(name, ask, expected) in paths {
            let files = [("a.tally", edited(ONE, &[(ASK, ask)]))];
            assert_eq!(load_lines(&files, "zz"), expected, "paths {name}");
        }
    }

    /// The M0 gate's second review, N1 (G12): in a scenario's expression row,
    /// `household.covered(…)` drops its base prefix and is a call of `covered`, which had no
    /// typing arm (`ENGINE-INVARIANT`); refcore's `m_c_covered` refuses it. A name parsed as a
    /// form of its own, `household.sum(x)`, is looked up. Each expected text is refcore's load
    /// lines for a run of `q_raised` (`tmp/m0/g12/p.py`, `n1-*`); no T vector holds the form.
    #[test]
    fn a_built_in_called_through_a_scenario_row_s_base_prefix_is_checked_as_refcore_checks_it() {
        const MODEL: &str = "model household\n  tally 2\n  on 2026-03-01\n  start 2026-01-01\n  end 2027-12-31\n\nsource card \"a card\"\n\nunit PLN: currency minor 0.01\n\nplace konto: accounts PLN lives 2026-01-01..\n\ninput amt: money PLN\n\ndef doubled: money PLN = amt + amt at reader\n\nask q: doubled law 2026-03-01\n\nversion card_2026\n  cite card\n  governs always\n  known 2026-01-01\n  amt = 100.00 PLN \"the card\"\n";
        const SCEN: &str = "scenario raised over household\n  tally 2\n  from 2027-01-01\n\nversion raise_2027\n  cite card\n  governs 2027..\n  known 2026-02-01\n  replace amt = ROW \"a raise from 2027\"\n\nask q_raised: doubled in raised law 2027-06-01\n";
        let unread = "warning: WARN-UNREAD place konto is read by nothing";
        let cases: &[(&str, &str)] = &[
            (
                "household.covered(konto, 2027-01-01)",
                "LOAD-PARSE cannot parse: covered(x, span)",
            ),
            (
                "household.covered(konto)",
                "LOAD-PARSE cannot parse: covered(x, span) takes two arguments",
            ),
            (
                "household.covered(konto, 2027-01-01, 1)",
                "LOAD-PARSE cannot parse: covered(x, span) takes two arguments",
            ),
            (
                "household.covered(amt, 2027-01-01)",
                "LOAD-UNIT covered of money PLN, which is not a place",
            ),
            (
                "household.covered(zz, 2027-01-01)",
                "LOAD-KEY zz is not a key of places",
            ),
            ("household.sum(amt)", "LOAD-NAME unknown id sum"),
            ("household.bal(konto)", "LOAD-NAME unknown id bal"),
            (
                "household.amt(1)",
                "LOAD-PARSE cannot parse: amt is not called",
            ),
        ];
        for &(row, refusal) in cases {
            let files = [
                ("model.tally", MODEL.to_owned()),
                ("scen.tally", edited(SCEN, &[("ROW", row)])),
            ];
            let expected = format!("scenario raised: refused: {refusal} (scen.tally:9)\n{unread}");
            assert_eq!(load_lines(&files, "q_raised"), expected, "{row}");
        }
    }

    /// The M0 gate's third review, S2 (G13): an ask's axis combinations were multiplied out
    /// and printed in the output's grouped form; refcore prints its `%d`. Past the digit cap
    /// the count was `ENGINE-INVARIANT`; it is the capacity stop (issue #89), where refcore
    /// prints all 4 270 digits. Expected texts are refcore's (`tmp/m0/g12/s2.py`).
    #[test]
    fn an_ask_s_axis_combinations_are_counted_as_refcore_counts_them() {
        let model = |n: usize| {
            let axes: Vec<String> = (0..n)
                .map(|i| format!("axis a{i}\n  lo \"low\"\n  mid \"mid\"\n  hi \"high\"\n\n"))
                .collect();
            let axes = axes.concat();
            let cond: Vec<String> = (0..n).map(|i| format!("a{i} == lo")).collect();
            format!(
                "model home\n  tally 2\n  on 2026-03-01\n  start 2026-01-01\n  end 2026-12-31\n\nsource card \"a card\"\n\n{axes}def d: bool = {}\n\nask q: d\n",
                cond.join(" and ")
            )
        };
        let cases: &[(usize, &str)] = &[
            (
                4,
                "refused: LOAD-FORKS ask q reaches 81 axis combinations; the cap is 64 (a.tally:31)",
            ),
            (
                70,
                "refused: LOAD-FORKS ask q reaches 2503155504993241601315571986085849 axis combinations; the cap is 64 (a.tally:361)",
            ),
            (8586, "not built"),
        ];
        for &(n, expected) in cases {
            let files = [("a.tally", model(n))];
            assert_eq!(load_lines(&files, "q"), expected, "{n} axes");
        }
    }

    /// M3, #192's row 12 (G1-fix N-a): a base diff's axes over both its worlds are counted at
    /// load, so a diff past 64 refuses the run whatever is asked: its own id, another ask's, an
    /// id no ask has. Where its worlds share a stack, the deeper scenario's own load counts both
    /// sides and refuses that scenario alone. Expected texts are refcore's
    /// (`cross_world_forks`), on `tmp/m3/g1/r12` and `r12x`.
    #[test]
    fn a_base_diff_s_axes_over_both_worlds_are_counted_at_load_whatever_is_asked() {
        const BASE: &str = "model fk\n  tally 2\n  on 2026-06-30\n  start 2026-01-01\n  end 2026-12-31\n\nsource s \"synthetic\"\n\naxis x\n  x1 \"1\"\n  x2 \"2\"\n  x3 \"3\"\n\naxis y\n  y1 \"1\"\n  y2 \"2\"\n  y3 \"3\"\n\naxis z\n  z1 \"1\"\n  z2 \"2\"\n  z3 \"3\"\n\naxis w\n  w1 \"1\"\n  w2 \"2\"\n  w3 \"3\"\n\ninput flag: bool\n\ndef d: int at reader\n  rule base = 1\n  rule bx beats base = 0 when x == x2 and y == y2\n  rule bz beats base, bx = 1 when flag\n\nask other: 1\n\nask q: diff(d) in sa against sb law 2026-06-01\n\nversion v\n  cite s\n  governs always\n  known 2026-01-01\n  flag = false\n";
        let scenario = |id: &str, over: &str, axis: &str| {
            format!(
                "scenario {id} over {over}\n  tally 2\n  from 2026-01-01\n\nversion {id}_v\n  cite s\n  governs 2026-01-01..\n  known 2026-01-01\n  replace rule d.bz = 1 when {axis} == {axis}2\n"
            )
        };
        let forks = "LOAD-FORKS ask q reaches 81 axis combinations; the cap is 64 (base.tally:38)";
        let two_stacks = [
            ("base.tally", BASE.to_owned()),
            ("sa.tally", scenario("sa", "fk", "z")),
            ("sb.tally", scenario("sb", "fk", "w")),
        ];
        for ask in ["q", "other", "nope"] {
            let expected = format!("refused: {forks}");
            assert_eq!(load_lines(&two_stacks, ask), expected, "two stacks, {ask}");
        }
        let one_stack = [
            ("base.tally", BASE.to_owned()),
            ("sa.tally", scenario("sa", "fk", "z")),
            ("sb.tally", scenario("sb", "sa", "w")),
        ];
        let expected = format!("scenario sb: refused: {forks}");
        assert_eq!(load_lines(&one_stack, "other"), expected, "one stack");
    }

    /// A scenario's `moves` narrows what a base statement covers: only the observations that
    /// stand in its world are checked against that span. A base row the scenario replaces
    /// with `none` doesn't stand, so `cut` loads, as refcore does (`I:A:A-13~A1`); a base row
    /// left standing outside the narrowed span refuses `keep` alone, where refcore checks the
    /// base's span and loads (pick P19, #232). L §5.19, §6.4; probes `tmp/m3/g3/p19`.
    #[test]
    fn coverage_narrowed_in_a_scenario_checks_the_rows_standing_there() {
        const BASE: &str = "model t\n  tally 2\n  on 2026-04-30\n  start 2026-01-01\n  end 2026-06-30\n\nsource s \"s\"\nunit PLN: currency minor 0.01\nplace konto: accounts PLN lives 2025-01-01..\nplace shop: accounts PLN lives 2025-01-01..\ninput bank: observed\n\nversion open\n  cite s\n  governs always\n  known 2026-01-01\n  opening[konto] = 100.00 PLN at 2026-01-01 start \"s\"\n\nversion stmt\n  cite s\n  governs 2026-01-01..2026-04-30\n  known 2026-01-02\n  covers konto\n  bank[r1] = (on: 2026-02-10, kind: transfers, leg cash from konto to shop amount 50.00 PLN) \"a\"\n  bank[r2] = (on: 2026-03-10, kind: transfers, leg cash from konto to shop amount 20.00 PLN) \"b\"\n\nask q: bal(konto, 2026-04-30)\n";
        let scenario = |id: &str, removes: &str| {
            format!(
                "scenario {id} over t\n  tally 2\n  from 2026-01-01\n\nversion {id}_v\n  cite s\n  governs 2026-01-01..\n  known 2026-01-03\n  moves stmt to 2026-01-01..2026-02-28\n{removes}"
            )
        };
        let files = [
            ("base.tally", BASE.to_owned()),
            (
                "cut.tally",
                scenario("cut", "  replace bank[r2] = none \"gone\"\n"),
            ),
            ("keep.tally", scenario("keep", "")),
        ];
        assert_eq!(
            load_lines(&files, "q"),
            "scenario keep: refused: LOAD-COVERS observation bank[r2] of konto is dated outside the span stmt covers (base.tally:25)",
            "the row standing in keep's world"
        );
        // `late` over `keep` removes the row, so its own world loads; it is refused with `keep`
        // (L §8; OPERATIONS §2.1 "refuses that scenario and those over it"; the review of G3's
        // B-1, `tmp/m3/review-g3a/cov/st`)
        let late = "scenario late over keep\n  tally 2\n  from 2026-01-01\n\nversion late_v\n  cite s\n  governs 2026-01-01..\n  known 2026-01-04\n  replace bank[r2] = none \"gone\"\n\nask q_late: bal(konto, 2026-04-30) in late\n";
        let stacked = [
            ("base.tally", BASE.to_owned()),
            ("keep.tally", scenario("keep", "")),
            ("late.tally", late.to_owned()),
        ];
        let refused = "refused: LOAD-COVERS observation bank[r2] of konto is dated outside the span stmt covers (base.tally:25)";
        assert_eq!(
            load_lines(&stacked, "q"),
            format!("scenario keep: {refused}\nscenario late: {refused}"),
            "a scenario over a refused one"
        );
        let given = stacked
            .iter()
            .map(|(path, text)| tally::Given {
                path: (*path).to_owned(),
                bytes: Some(text.as_bytes().to_vec()),
            })
            .collect();
        let asks = tally::Asks::Named(vec!["q_late".to_owned()]);
        let answer = tally::run_with_how(
            tally::Files::new(given),
            &tally::Request::new(asks),
            tally::ask::How::FENCES,
        );
        // its own ask prints nothing, as a refused scenario's does (`cov/st/over_bad`'s `q_ob`)
        assert_eq!(
            answer.ok().map(|a| a.lines().to_vec()),
            Some(vec![
                format!("scenario keep: {refused}"),
                format!("scenario late: {refused}"),
            ]),
            "its ask, refused with it"
        );
    }

    /// `none` written for a place in an observed row's leg is named as written (refcore's
    /// `place_ref`, its `ref.k`; the review of group 2's N4). L §5.10.
    #[test]
    fn none_for_a_leg_s_place_is_named_none() {
        let text = r#"model t
  tally 2
  on 2026-04-30
  start 2026-01-01
  end 2026-06-30

source s "s"
unit PLN: currency minor 0.01
place konto: accounts PLN lives 2025-01-01..
input bank: observed

version v
  cite s
  governs always
  known 2026-04-02
  opening[konto] = 100.00 PLN at 2026-01-01 start "s"
  bank[a1] = (on: 2026-03-31, kind: transfers, leg cash from konto to none amount 50.00 PLN) "a"

ask q: bal(konto, 2026-04-30)
"#;
        assert_eq!(
            refusal(text),
            "LOAD-KIND a place is written by its id: none (a.tally:17)",
            "refcore's message"
        );
    }

    /// A settlement bound over adjustments `on act_day`, its `at` reading the key: the
    /// binding is read before the move has a law date (#235, P28; L §4.3, §5.14 Keys).
    const KEY_ON: &str = r#"model m
  tally 2
  on 2026-06-30
  start 2026-01-01
  end 2026-12-31

source plan "p"

unit PLN: currency minor 0.01

kind rents: event certain
  leg cash: PLN

place konto: accounts PLN lives 2026-01-01..

place landlord: outside lives 1900-01-01..

input rent_amt: money PLN

input back_amt: money PLN

input act_day: date

move rent[m in months]: rents
  on start_of(m)
  at start_of(m)
  leg cash from konto to landlord amount rent_amt

move back[a in adjustments on act_day where a.adjusts in rents]: transfers
  on act_day
  at a.day
  leg cash from konto to landlord amount back_amt
  fulfils a

version v
  cite plan
  governs 2026..
  known 2026-01-01
  rent_amt = 900.00 PLN
  back_amt = 100.00 PLN

version day
  cite plan
  governs always
  known 2026-01-01
  act_day = 2026-04-05

ask q: bal(konto, 2026-04-30) law cut
"#;

    #[test]
    fn a_key_read_before_the_move_s_at_reads_nothing_law_dated() {
        assert_eq!(refusal(KEY_ON), "loaded", "act_day governs always");
        let dated = KEY_ON.replace("  governs always\n", "  governs 2026..\n");
        assert_eq!(
            refusal(&dated),
            "LOAD-LAWDATE move back's key a reads law-dated act_day with no law date: its at reads a (a.tally:29)",
            "act_day law-dated; refcore meets it at run (REFCORE-NOT-YET), #235"
        );
    }

    /// #235's key read through a band's call, `on shift(0)`, and through an aggregate's term,
    /// `on min(act_day for k in month)`: law-dated, refused at load, as the plain read is; read
    /// with no law date before, each was `ENGINE-INVARIANT` at run (the review of G3's turn 4,
    /// B-1, `b1_band`, `b4_agg`). L §4.3.
    #[test]
    fn a_key_read_through_a_band_or_an_aggregate_before_the_at_is_refused() {
        let band = KEY_ON
            .replace(
                "input act_day: date\n",
                "input act_day: date\n\nband shift(n: int): date\n",
            )
            .replace("on act_day where", "on shift(0) where")
            .replace(
                "  act_day = 2026-04-05\n",
                "  act_day = 2026-04-05\n  shift: [0, inf) = 2026-04-05\n",
            );
        let aggregate = KEY_ON
            .replace(
                "unit PLN: currency minor 0.01\n",
                "unit PLN: currency minor 0.01\n\nindex month = month 2026-01..2026-12\n",
            )
            .replace("on act_day where", "on min(act_day for k in month) where");
        // the read in the aggregate's own `where` (the fix review of G3's turns 5 and 6, B-1)
        let binding = aggregate.replace(
            "on min(act_day for k in month) where",
            "on max(start_of(k) for k in month where start_of(k) <= act_day) where",
        );
        for (text, read) in [
            (&band, "shift"),
            (&aggregate, "act_day"),
            (&binding, "act_day"),
        ] {
            assert_eq!(refusal(text), "loaded", "{read} governs always");
            let dated = text.replace("  governs always\n", "  governs 2026..\n");
            assert_eq!(
                refusal(&dated),
                format!(
                    "LOAD-LAWDATE move back's key a reads law-dated {read} with no law date: its at reads a (a.tally:31)"
                ),
                "{read} law-dated"
            );
        }
    }

    /// The lines a run of `text` prints, every ask, but its warnings.
    fn answered(text: &str) -> Vec<String> {
        let given = vec![tally::Given {
            path: "a.tally".to_owned(),
            bytes: Some(text.as_bytes().to_vec()),
        }];
        let request = tally::Request::new(tally::Asks::Every);
        let answer = tally::run(tally::Files::new(given), &request).expect("an answer");
        answer
            .lines()
            .iter()
            .filter(|line| !line.starts_with("warning:"))
            .cloned()
            .collect()
    }

    /// `text` with its `day` version governing `always`: the same facts on every day of the
    /// run, read with no law date (a law-free twin).
    fn law_free(text: &str) -> String {
        text.replace(
            "version day\n  cite plan\n  governs 2026..",
            "version day\n  cite plan\n  governs always",
        )
    }

    /// `KEY_ON` with `back_day`, its `day` version dated, `back` bound over every adjustment,
    /// and a raise known 2026-03-15, so that three adjustments are `back`'s tuples (the fix
    /// review of G3's turns 5 and 6, N-1, its `p1_kept`).
    fn adjusted() -> String {
        KEY_ON
            .replace("  governs always\n", "  governs 2026..\n")
            .replace(
                "input act_day: date\n",
                "input act_day: date\n\ninput back_day: date\n",
            )
            .replace(
                "  act_day = 2026-04-05\n",
                "  act_day = 2026-04-05\n  back_day = 2026-04-20\n",
            )
            .replace("on act_day where", "over .. where")
            .replace(
                "version day\n",
                "version v2\n  cite plan\n  governs 2026..\n  known 2026-03-15\n  replace rent_amt = 950.00 PLN \"raise\"\n\nversion day\n",
            )
    }

    /// A refused `at` on a tuple whose `where` waits refuses that instance alone, as its twin's
    /// does (the fix review's B-2, `a_atref`); a false waiting `where` drops its tuple before a
    /// later key's refused `where` is read, in binding order (B-3, `p15_refuse_free`). P31.
    #[test]
    fn a_waiting_where_answers_as_its_law_free_twin_when_a_read_is_refused() {
        let free = adjusted()
            .replace(
                "input act_day: date\n",
                "input act_day: date\n\ninput zero: int\n\ninput one_amt: money PLN\n",
            )
            .replace(
                "back[a in adjustments over .. where a.adjusts in rents]",
                "back[a in adjustments over .. where a.adjusts in rents and act_day > back_day, b in adjustments over .. where b.adjusts == a.adjusts and one_amt / zero > one_amt]",
            )
            .replace("  at a.day\n", "  at b.day\n")
            .replace(
                "ask q:",
                "version fixed\n  cite plan\n  governs always\n  known 2026-01-01\n  zero = 0\n  one_amt = 1.00 PLN\n\nask q:",
            );
        let lines = answered(&free);
        assert_eq!(lines, answered(&law_free(&free)), "B-3");
        assert!(
            lines.iter().all(|line| !line.contains("refused")),
            "{lines:?}"
        );
        let shut = adjusted()
            .replace(
                "place konto: accounts PLN lives 2026-01-01..\n",
                "place konto: accounts PLN lives 2026-01-01..\n\nplace spare: accounts PLN lives 2026-01-01..2026-06-30\n",
            )
            .replace(
                "input act_day: date\n",
                "input act_day: date\n\ninput d_open: date\n\ninput d_shut: date\n",
            )
            .replace(
                "move back[",
                "move shut[p in accounts on d_open where act_day < back_day]: transfers\n  on d_shut\n  at lifespan(p).to\n  leg cash from p to landlord amount back_amt\n\nmove back[",
            )
            .replace(
                "ask q:",
                "version fixed\n  cite plan\n  governs always\n  known 2026-01-01\n  d_open = 2026-01-01\n  d_shut = 2026-06-15\n  opening[spare] = 100.00 PLN at 2026-01-01 start \"w\"\n\nask q1: bal(spare, 2026-06-30) law cut\n\nask q2: bal(konto, 2026-05-31) law cut\n\nask q:",
            );
        let shut_lines = answered(&shut);
        assert_eq!(shut_lines, answered(&law_free(&shut)), "B-2");
        assert!(
            shut_lines.iter().any(|line| line == "q1: 0.00 PLN"),
            "{shut_lines:?}"
        );
    }

    /// A key's `where` that reads law-dated `act_day` and `back_day` while the `at` reads the
    /// key itself, or a key bound after it: read at its tuple's `at`, so it answers as the
    /// same text whose `where` gives that value with no law date (P30, #235; L §4.3, E §4.1
    /// step 1). Before, each read was `ENGINE-INVARIANT`. Three adjustments are its tuples,
    /// so a kept `where` and a dropped one print apart (the fix review's N-1).
    #[test]
    fn a_key_s_where_reads_law_dated_facts_at_its_tuple_s_at() {
        let dated = adjusted();
        let kept = dated.replace(
            "a.adjusts in rents]",
            "a.adjusts in rents and act_day < back_day]",
        );
        let dropped = dated.replace(
            "a.adjusts in rents]",
            "a.adjusts in rents and act_day > back_day]",
        );
        let later = dated.replace(
            "back[a in adjustments over .. where a.adjusts in rents]",
            "back[p in accounts over .. where act_day < back_day, a in adjustments over .. where a.adjusts in rents]",
        );
        let none = dated.replace(
            "a.adjusts in rents]",
            "a.adjusts in rents and a.adjusts in transfers]",
        );
        let reality = load_one(&kept).expect("loads");
        let back = reality.moves.get("back").expect("back");
        assert_eq!(back.dated_wheres, vec![0], "the where reads act_day");
        assert_eq!(answered(&kept), answered(&dated), "the where holds");
        assert_eq!(answered(&dropped), answered(&none), "the where fails");
        assert_ne!(answered(&kept), answered(&dropped), "back's tuples print");
        assert_eq!(
            answered(&kept),
            answered(&law_free(&kept)),
            "its law-free twin"
        );
        let twin = dated.replace("back[a in", "back[p in accounts over .., a in");
        assert_eq!(
            answered(&later),
            answered(&twin),
            "the at reads a later key"
        );
    }

    /// The gate review's B-1: a key's `where` that reads a calendar through `is_business`,
    /// in a move with no `at`, reads the row governing the day it asks about, so it needs no
    /// law date (L §4.2, §4.3): it doesn't wait, and it is read. Before, it waited for an
    /// `at` the move hasn't, and the Saturday and Sunday were paid: `30.00 PLN`.
    const CAL_WHERE: &str = r#"model m
  tally 2
  on 2026-01-31
  start 2026-01-01
  end 2026-01-31

source s "s"

unit PLN: currency minor 0.01

place konto: accounts PLN lives 2026-01-01..
place shop: outside lives 1900-01-01..

index wk = day 2026-01-05..2026-01-11

input fee: money PLN
input cal: calendar

move pay[d in wk where is_business(d, cal)]: transfers
  on d
  leg cash from konto to shop amount fee

version v
  cite s
  governs always
  known 2026-01-01
  fee = 10.00 PLN
  opening[konto] = 100.00 PLN at 2026-01-01 start "w"

version c
  cite s
  governs 2026..
  known 2026-01-01
  cal = calendar(weekends [sat, sun])

ask q: bal(konto, 2026-01-31)
"#;

    #[test]
    fn a_calendar_read_in_a_key_s_where_needs_no_law_date() {
        let reality = load_one(CAL_WHERE).expect("loads");
        let pay = reality.moves.get("pay").expect("pay");
        assert!(pay.dated_wheres.is_empty(), "nothing waits");
        let lines = answered(CAL_WHERE);
        assert_eq!(
            lines.first().map(String::as_str),
            Some("q: 50.00 PLN"),
            "five weekdays paid"
        );
        let twin = CAL_WHERE.replace("  governs 2026..\n", "  governs always\n");
        assert_eq!(lines, answered(&twin), "its law-free twin");
    }

    /// `CAL_WHERE` with its calendar keyed by a region, `cal[region]`, the region a law-dated
    /// input, and a reading `rd[r]` beside it.
    fn keyed_calendar() -> String {
        CAL_WHERE
            .replace(
                "index wk = day 2026-01-05..2026-01-11\n",
                "index wk = day 2026-01-05..2026-01-11\nindex regions = [pl, de]\n",
            )
            .replace(
                "input cal: calendar\n",
                "input cal[r in regions]: calendar\ninput region: key regions\ninput d0: date\ninput rd[r in regions]: date reading\n",
            )
            .replace("is_business(d, cal)", "is_business(d, cal[region])")
            .replace(
                "  cal = calendar(weekends [sat, sun])\n",
                "  region = pl\n  cal[pl] = calendar(weekends [sat, sun])\n  cal[de] = calendar(weekends [sun])\n",
            )
            .replace(
                "  fee = 10.00 PLN\n",
                "  fee = 10.00 PLN\n  d0 = 2026-01-02\n  rd[pl] = 2026-01-02 at 2026-01-01\n  rd[de] = 2026-01-07 at 2026-01-07\n",
            )
    }

    /// `text` with `region` stated in the version that governs `always`: its law-free twin.
    fn region_free(text: &str) -> String {
        text.replace("  region = pl\n", "")
            .replace("  fee = 10.00 PLN\n", "  fee = 10.00 PLN\n  region = pl\n")
    }

    /// The fix review's G-1: the key of a calendar a business-day function reads, or of a
    /// read `last` or `since` makes at a stated day, is read plainly; only the read itself
    /// needs no law date (L §4.2 "at any keys", §4.3, §4.6). With `region` law-dated: no `at`
    /// is `LOAD-LAWDATE` (A); a key's `on` before the `at` is #235's refusal (B); a `where`
    /// with `at d` waits and answers as its twin (C, and D through `last`); an ask's direct
    /// read of it states `law` (the review's N-6). Each was `ENGINE-INVARIANT` at run.
    #[test]
    fn a_law_dated_key_of_a_calendar_or_a_stated_day_read_is_dated() {
        let keyed = keyed_calendar();
        assert!(
            refusal(&keyed).starts_with("LOAD-LAWDATE pay reads law-dated facts and states no at"),
            "A: {}",
            refusal(&keyed)
        );
        assert_eq!(
            answered(&region_free(&keyed)).first().map(String::as_str),
            Some("q: 50.00 PLN"),
            "A's twin"
        );
        let on = keyed.replace(
            "move pay[d in wk where is_business(d, cal[region])]: transfers\n  on d\n",
            "move pay[p in accounts on add_business(d0, 1, cal[region])]: transfers\n  on d0\n  at lifespan(p).from\n",
        );
        assert!(
            refusal(&on).starts_with(
                "LOAD-LAWDATE move pay's key p reads law-dated region with no law date: its at reads p"
            ),
            "B: {}",
            refusal(&on)
        );
        assert_eq!(refusal(&region_free(&on)), "loaded", "B's twin");
        let at = keyed.replace("  on d\n  leg", "  on d\n  at d\n  leg");
        let last = at.replace("is_business(d, cal[region])", "last(rd[region], d) == d0");
        for (text, form) in [(&at, "C"), (&last, "D")] {
            let reality = load_one(text).expect("loads");
            let pay = reality.moves.get("pay").expect("pay");
            assert_eq!(pay.dated_wheres, vec![0], "{form}: the where waits");
            assert_eq!(answered(text), answered(&region_free(text)), "{form}");
        }
        let ask = keyed.replace(
            "ask q: bal(konto, 2026-01-31)",
            "ask q: last(rd[region], d0)",
        );
        let ask = ask.replace("  on d\n  leg", "  on d\n  at d\n  leg");
        assert!(
            refusal(&ask)
                .starts_with("LOAD-LAWDATE ask q reads law-dated region directly, without law"),
            "N-6: {}",
            refusal(&ask)
        );
    }

    /// The gate review's B-2: a key's `on add_business(act_day, 1, cal)` read before the `at`
    /// reads the calendar at the day it asks about, so it needs no law date (L §4.2, §4.3):
    /// the text loads, where `LOAD-LAWDATE` refused it.
    #[test]
    fn a_key_s_business_day_read_before_the_at_needs_no_law_date() {
        let text = KEY_ON
            .replace(
                "input act_day: date\n",
                "input act_day: date\n\ninput cal: calendar\n",
            )
            .replace("on act_day where", "on add_business(act_day, 1, cal) where")
            .replace(
                "ask q:",
                "version calv\n  cite plan\n  governs 2026..\n  known 2026-01-01\n  cal = calendar(weekends [sat, sun])\n\nask q:",
            );
        assert_eq!(refusal(&text), "loaded", "cal read at the day asked");
    }

    /// The gate review's B-3: #235's check sees every read load typed in a key's `on`, a
    /// query's binding's `where` and an `as if {law D}`'s law date among them; each was
    /// `ENGINE-INVARIANT` at run. The `as if`'s inner read is made at D, so it needs none.
    /// L §4.3, §5.11.
    #[test]
    fn a_key_read_in_a_query_s_binding_or_a_law_pin_before_the_at_is_refused() {
        let text = KEY_ON
            .replace(
                "unit PLN: currency minor 0.01\n",
                "unit PLN: currency minor 0.01\n\nindex month = month 2026-01..2026-12\n",
            )
            .replace(
                "input act_day: date\n",
                "input act_day: date\n\ninput d0: date\n\ninput d1: date\n\ninput one: num\n",
            )
            .replace(
                "  act_day = 2026-04-05\n",
                "  act_day = 2026-04-05\n  d0 = 2026-03-15\n  d1 = 2026-03-16\n  one = 1\n",
            );
        let mean = text.replace(
            "on act_day where",
            "on if mean(one for k in month where start_of(k) <= act_day) > 0 then d0 else d1 where",
        );
        let pin = text.replace("on act_day where", "on (d0 as if {law act_day}) where");
        for form in [&mean, &pin] {
            assert_eq!(refusal(form), "loaded", "act_day governs always");
            let dated = form.replace("  governs always\n", "  governs 2026..\n");
            assert_eq!(
                refusal(&dated),
                "LOAD-LAWDATE move back's key a reads law-dated act_day with no law date: its at reads a (a.tally:37)",
                "act_day law-dated"
            );
        }
        let inner = text
            .replace("on act_day where", "on (act_day as if {law d0}) where")
            .replace("  governs always\n", "  governs 2026..\n");
        let inner = inner.replace("  d0 = 2026-03-15\n  d1 = 2026-03-16\n  one = 1\n", "");
        let inner = inner.replace(
            "ask q:",
            "version fx\n  cite plan\n  governs always\n  known 2026-01-01\n  d0 = 2026-03-15\n  d1 = 2026-03-16\n  one = 1\n\nask q:",
        );
        assert_eq!(refusal(&inner), "loaded", "act_day read at d0");
    }

    /// The gate review's item 4: an `at` whose aggregate reads no key gives the move its law
    /// date before the keys are bound (`reads_var`, load's and the walk's), so the key's
    /// law-dated `on` is read at it and the text answers as its law-free twin; item 13: a key
    /// that reaches an `at reader` def before the `at` is named as such, law-dated or not
    /// (L §4.3: its chain of readers ends at no written date).
    #[test]
    fn an_at_that_reads_no_key_dates_the_key_and_an_at_reader_def_is_named() {
        let aggregate = KEY_ON
            .replace(
                "unit PLN: currency minor 0.01\n",
                "unit PLN: currency minor 0.01\n\nindex month = month 2026-01..2026-12\n",
            )
            .replace("  at a.day\n", "  at max(start_of(k) for k in month)\n");
        let dated = aggregate.replace("  governs always\n", "  governs 2026..\n");
        assert_eq!(refusal(&dated), "loaded", "the at reads no key");
        assert_eq!(answered(&dated), answered(&aggregate), "its law-free twin");
        let reader = KEY_ON
            .replace(
                "move back[",
                "def rd: date = act_day at reader\n\nmove back[",
            )
            .replace("on act_day where", "on rd where");
        for text in [
            reader.clone(),
            reader.replace("  governs always\n", "  governs 2026..\n"),
        ] {
            assert_eq!(
                refusal(&text),
                "LOAD-LAWDATE move back's key a reaches rd, which takes its law date from its reader, with no law date: its at reads a (a.tally:31)",
                "an at reader def"
            );
        }
    }

    /// The gate review's B-4: a scenario's file's own ask refused alone prints its line in a
    /// run, in its place by id, and the others answer, as `check` prints it (OPERATIONS §2.1,
    /// §2.3; L §6.4); the run stopped `not implemented` before.
    #[test]
    fn a_scenario_s_ask_refused_alone_prints_its_line_at_run() {
        let base = KEY_ON.replace(
            "ask q: bal(konto, 2026-04-30) law cut\n",
            "ask q_base: bal(konto, 2026-04-30) law cut\n",
        );
        let scenario = "scenario s over m\n  tally 2\n  from 2026-05-01\n\nask q_gone: bal(konto, 2026-05-31) in nowhere law cut\nask q_in: bal(konto, 2026-05-31) in s law cut\n";
        let given = vec![
            tally::Given {
                path: "a.tally".to_owned(),
                bytes: Some(base.as_bytes().to_vec()),
            },
            tally::Given {
                path: "s.tally".to_owned(),
                bytes: Some(scenario.as_bytes().to_vec()),
            },
        ];
        let request = tally::Request::new(tally::Asks::Every);
        let answer = tally::run(tally::Files::new(given), &request).expect("an answer");
        let heads: Vec<&str> = answer
            .lines()
            .iter()
            .filter(|line| !line.starts_with(' ') && !line.starts_with("warning:"))
            .map(String::as_str)
            .collect();
        assert_eq!(heads.len(), 3, "{heads:?}");
        assert!(
            heads.first().is_some_and(|h| h.starts_with("q_base: ")),
            "{heads:?}"
        );
        assert_eq!(
            heads.get(1).copied(),
            Some(
                "q_gone: refused: LOAD-SCENARIO ask q_gone names nowhere, neither the model nor a loaded scenario (s.tally:5)"
            ),
            "check's line"
        );
        assert!(
            heads.get(2).is_some_and(|h| h.starts_with("q_in: ")),
            "{heads:?}"
        );
    }

    /// `flows` over a span that starts before the run's start: its hole names the target as
    /// written, keys and field too, as refcore's `fmt_node` does (L §8.1; the review of G3's
    /// turn 3, `n4.tally`).
    #[test]
    fn a_flows_hole_before_the_start_names_its_keys() {
        let text = "model n4
  tally 2
  on 2026-03-10
  start 2026-01-01
  end 2026-12-31

source s \"s\"
unit PLN: currency minor 0.01

input rent_amt: money PLN

place konto: accounts PLN lives 2026-01-01..
place landlord: outside lives 1900-01-01..

move rent[m in months]: transfers
  on start_of(m)
  leg cash from konto to landlord amount rent_amt

version base
  cite s
  governs always
  known 2025-01-01
  rent_amt = 2 800.00 PLN
  opening[konto] = 5 000.00 PLN at 2026-01-01 start \"w\"

ask f1: flows(rent[2026-01], 2025-12-01 .. 2026-01-31)
ask f2: flows(rent, 2025-12-01 .. 2026-01-31)
ask f4: flows(rent[2026-01].cash, 2025-12-01 .. 2026-01-31)
";
        let heads: Vec<String> = answered(text)
            .into_iter()
            .filter(|line| line.starts_with('f'))
            .collect();
        assert_eq!(
            heads,
            [
                "f1: ?\"before the run's start\" (rent[2026-01])",
                "f2: ?\"before the run's start\" (rent)",
                "f4: ?\"before the run's start\" (rent[2026-01].cash)",
            ],
            "refcore's lines"
        );
    }

    /// A window written in a move's `on`, one a rule of a `date` def computes, and a calendar
    /// whose `added` holds a day and a hole: the forms tally 2.3 keeps (L §4.4, §4.2).
    const ONE_FORM: &str = "model g3
  tally 2
  on 2026-08-01
  start 2026-01-01
  end 2026-12-31

source s \"invented\"

unit PLN: currency minor 0.01

place konto: accounts PLN lives 2026-01-01..
place spar: accounts PLN lives 2026-01-01..
place world: outside lives 1900-01-01..

input pay: money PLN
input a: date
input b: date
input told: date
input late: date
input d: date
input hol: calendar

def gift: date
  rule base = window(told, late)

move salary: transfers
  on window(a, b)
  leg cash from world to konto amount pay

move bonus: transfers
  on gift
  leg cash from world to spar amount pay

version v
  cite s
  governs always
  known 2026-01-01
  pay = 1 000.00 PLN \"c\"
  a = 2026-03-10 \"c\"
  b = 2026-03-12 \"c\"
  told = 2026-04-10 \"c\"
  late = 2026-04-13 \"c\"
  d = 2026-04-06 \"c\"
  hol = calendar(weekends [sat, sun], added [2026-04-06, ?\"which day is the spring holiday?\"]) \"c\"
  opening[konto] = 0.00 PLN at 2026-01-01 start \"c\"
  opening[spar] = 0.00 PLN at 2026-01-01 start \"c\"

ask sal: bal(konto, 2026-03-31)
ask sal_pin: bal(konto, 2026-03-31) with a = 2026-03-12
ask gft: gift
ask bon: bal(spar, 2026-04-30)
ask bon_pin: bal(spar, 2026-04-30) with gift = 2026-04-12
ask off: is_business(d, hol)
ask next: add_business(d, 1, hol)
";

    /// An observed row with a date attribute (L §5.19), to write a day into its fields.
    const OBSERVED_DATE: &str = "model ob
  tally 2
  on 2026-08-01
  start 2026-01-01
  end 2026-12-31

source s \"invented\"

unit PLN: currency minor 0.01

place konto: accounts PLN lives 2026-01-01..
place world: outside lives 1900-01-01..

kind wages: event certain
  leg cash: PLN
  attr period: date

input bank: observed

version st
  cite s
  governs 2026-03
  known 2026-04-02
  covers konto
  opening[konto] = 0.00 PLN at 2026-03-01 start \"s\"
  bank[r1] = (on: 2026-03-10, kind: wages, leg cash from world to konto amount 50.00 PLN, period: 2019-01-01) \"r1\"

ask d: bank[r1].period
";

    #[test]
    fn one_of_and_a_window_in_added_are_refused_at_load_with_their_line() {
        // tally 2.3 G3 (L §4.4, §4.2): `one_of` is no name of the language, so each place
        // refuses it as it refuses any word it lacks; `added` takes a day or a hole
        let cases = [
            (
                ONE_FORM,
                "  d = 2026-04-06 \"c\"",
                "  d = one_of([2026-04-06, 2026-04-13]) \"c\"",
                "LOAD-SCENARIO an expression row outside a scenario (a.tally:43)",
            ),
            (
                ONE_FORM,
                "rule base = window(told, late)",
                "rule base = one_of([told, late])",
                "LOAD-NAME unknown id one_of (a.tally:24)",
            ),
            (
                ONE_FORM,
                "  on window(a, b)",
                "  on one_of([a, b])",
                "LOAD-NAME unknown id one_of (a.tally:27)",
            ),
            (
                ONE_FORM,
                "added [2026-04-06, ?\"which day is the spring holiday?\"]",
                "added [one_of([2026-04-06, 2026-04-13])]",
                "LOAD-PARSE cannot parse: expected a day or a hole, got one_of (a.tally:44)",
            ),
            (
                ONE_FORM,
                "added [2026-04-06, ?\"which day is the spring holiday?\"]",
                "added [2026-04-06, window(2026-04-13, 2026-04-14)]",
                "LOAD-PARSE cannot parse: expected a day or a hole, got window (a.tally:44)",
            ),
            (
                OBSERVED_DATE,
                "(on: 2026-03-10,",
                "(on: one_of([2026-03-10, 2026-03-11]),",
                "LOAD-UNIT the on of bank[r1] is a day (a.tally:26)",
            ),
            (
                OBSERVED_DATE,
                "period: 2019-01-01)",
                "period: one_of([2019-01-01, 2019-12-31]))",
                "LOAD-UNIT a value of the wrong type for bank[r1] (a.tally:26)",
            ),
        ];
        for (base, old, new, expected) in cases {
            assert_eq!(refusal(&edited(base, &[(old, new)])), expected, "{new}");
        }
        // what stays: a window in an observation's `on` is LOAD-LEG's (L §5.19)
        let on_window = edited(
            OBSERVED_DATE,
            &[("(on: 2026-03-10,", "(on: window(2026-03-10, 2026-03-11),")],
        );
        assert_eq!(
            refusal(&on_window),
            "LOAD-LEG the on of bank[r1] is a window; a window belongs in an attribute (a.tally:26)",
            "a window in an observation's on"
        );
        assert_eq!(
            answered(OBSERVED_DATE).first().map(String::as_str),
            Some("d: 2019-01-01"),
            "a day in a date attribute"
        );
    }

    #[test]
    fn a_window_a_move_writes_and_one_a_rule_computes_stay_as_they_were() {
        // tally 2.3 (pick P11): `window(e1, e2)` in a move's `on` is a hole day named by its
        // movement; computed in a rule of a `date` def it sits in that cell and a pin answers
        // it; an added hole is HOLE-CALENDAR where it decides a result (L §4.4, §4.2)
        let lines = answered(ONE_FORM);
        let expected = [
            "bon: ?\"date within window(2026-04-10, 2026-04-13) not precise enough for the day of bonus\" (gift)",
            "  unknown day: gift",
            "  cut 2026-08-01",
            "bon_pin: 1 000.00 PLN",
            "  pinned: gift = 2026-04-12",
            "  unfulfilled: bonus",
            "  cut 2026-08-01",
            "gft: window(2026-04-10, 2026-04-13)",
            "  cut 2026-08-01",
            "next: ?\"which day is the spring holiday?\" (hol)",
            "  cut 2026-08-01",
            "off: false",
            "  cut 2026-08-01",
            "sal: ?\"date within window(2026-03-10, 2026-03-12) not precise enough for the day of salary\" (salary)",
            "  unknown day: salary",
            "  cut 2026-08-01",
            "sal_pin: 1 000.00 PLN",
            "  pinned: a = 2026-03-12",
            "  unfulfilled: salary",
            "  cut 2026-08-01",
        ];
        assert_eq!(lines, expected, "the lines of the commit G3 started from");
    }

    /// A record input's row with a `date` field (L §2.3 `field`), to write a day into it.
    const RECORD_DATE: &str = "model r
  tally 2
  on 2026-08-01
  start 2026-01-01
  end 2026-12-31
source s \"invented\"
input lot: (bought date, cnt int)
version v
  cite s
  governs always
  known 2026-01-01
  lot = (bought: 2026-04-06, cnt: 3) \"c\"
ask a1: lot.cnt
";

    #[test]
    fn a_call_in_a_record_row_s_field_is_refused_at_load_but_a_window() {
        // tally 2.3 G3's review, B1 (pick P14): a call but `window(a, b)` written in a record
        // row's field is no value of a row, refcore's last line, `one_of` among them; a
        // window there waits for M5a (2.2.1's ruling 12): load leaves it to the read
        assert_eq!(refusal(RECORD_DATE), "loaded", "a day");
        for call in [
            "one_of([2026-04-06, 2026-04-13])",
            "foo([2026-04-06, 2026-04-13])",
            "add_days(2026-04-06, 1)",
        ] {
            let text = edited(
                RECORD_DATE,
                &[("bought: 2026-04-06", &format!("bought: {call}"))],
            );
            assert_eq!(
                refusal(&text),
                "LOAD-UNIT a value of the wrong type for lot (a.tally:12)",
                "{call}"
            );
        }
        let window = edited(
            RECORD_DATE,
            &[(
                "bought: 2026-04-06",
                "bought: window(2026-04-06, 2026-04-13)",
            )],
        );
        assert_eq!(refusal(&window), "loaded", "a window, held to M5a");
    }
}
