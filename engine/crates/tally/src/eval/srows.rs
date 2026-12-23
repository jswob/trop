//! A scenario's expression row at run: its expression evaluated at the row's keys and law date, the base's items it names by prefix read in the base.
//! Spec: L §6.4 (a scenario row may be an expression over the base's facts: the base's items
//! named with the base's id as a prefix, read in the base, the scenario's own bare; it reads
//! inputs, bands and defs, which load checks), §2.3 Calls (`household.b(x)`, the base's band,
//! called bare), §4.6 (the row the read rule takes; its value read for the read's law date),
//! §8.4 (`RUN-CYCLE`).
//! Twin: engine/tools/refcore/evaluate.py (`row_value`'s `sexpr` arm, `_sexpr_active`;
//! `read`'s `_world` arm) and check2.py (`m_check_scen_rows`, the rewrite of `base.x` and
//! `base.b(x)`).
//! Invariants: a prefixed name's keys are made where the row is read and the item is read in
//! the world under the row's scenario; a prefixed band call is the bare call, where the row
//! is read; the base and the rows being evaluated are set for the row's evaluation alone and
//! set back after it, a refusal or an unwind included; a row met again at the same figure and
//! law date while it is evaluated reads itself, `RUN-CYCLE`.

use super::context::world_named;
use super::convert::int_given;
use super::expr::Item;
use super::state::{Ctx, Engine, Env, invariant, refuse};
use crate::base::Run;
use crate::model::{Reality, Row, Ty, Value};
use crate::syntax::{Expr, Postfix, Stop};

impl Engine {
    /// The value of scenario row `row`, whose value is expression `e`, read as `figure` in
    /// `at`, at the row's law date: no variable in scope, the base's items named by its id read
    /// in the base (refcore's `row_value`, its `sexpr` arm); of its item's type `ty`, as any
    /// value given to one: at an `int` a whole number or `RUN-NOT-INT`, at a key one of its
    /// index or `RUN-KEY`. L §6.4, §4.6, §5.11, §3.2.
    ///
    /// # Errors
    ///
    /// `RUN-CYCLE` for a row that reads itself; the refusals its expression meets.
    pub(super) fn row_expr(
        &mut self,
        m: &Reality,
        (row, e, ty): (&Row, &Expr, Option<&Ty>),
        figure: &str,
        at: Ctx,
    ) -> Result<Value, Stop> {
        let scenario = m
            .scenarios
            .of(&row.version)
            .ok_or_else(|| invariant("an expression row outside a scenario"))?;
        let base = m
            .scenarios
            .over
            .get(scenario)
            .and_then(Option::as_deref)
            .unwrap_or(&m.header.id)
            .to_owned();
        let world = world_named(m, &base)?;
        let active = (row.sid.clone(), figure.to_owned(), at.law);
        if !self.rows_active.insert(active.clone()) {
            return Err(refuse(
                Run::Cycle,
                format!("{figure} reads itself through its scenario row {}", row.sid),
            ));
        }
        let outer = self.row_base.replace((base, world));
        let value = self.ev(m, e, &Env::empty(), at);
        self.row_base = outer;
        self.rows_active.remove(&active);
        match ty {
            Some(ty) => int_given(m, ty, value?),
            None => value,
        }
    }

    /// Whether `prefix` is the base's id of the expression row being evaluated (refcore's
    /// `m_check_scen_rows`, its `base.x`). L §6.4.
    pub(super) fn reads_base(&self, prefix: &str) -> bool {
        self.row_base
            .as_ref()
            .is_some_and(|(base, _)| base == prefix)
    }

    /// `<base>.name` and the postfixes after it in an expression row: the item read in the
    /// base, at keys made where the row is read; whether it took the keys that follow it
    /// (refcore's `read`, its `_world` arm). L §6.4.
    ///
    /// # Errors
    ///
    /// The refusals of the read.
    pub(super) fn base_read(
        &mut self,
        m: &Reality,
        (name, rest): (&str, &[Postfix]),
        env: &Env,
        ctx: Ctx,
    ) -> Result<(Value, bool), Stop> {
        let (_, world) = self
            .row_base
            .clone()
            .ok_or_else(|| invariant("a base read outside an expression row"))?;
        let read = ctx.in_world(world);
        if let [Postfix::Keys(keys), ..] = rest
            && let Some(item) = m.names.get(name).and_then(Item::of)
        {
            let value = self.read_item(m, item, keys, env, (ctx, read))?;
            return Ok((value, true));
        }
        Ok((self.name(m, name, env, read)?, false))
    }
}

#[cfg(test)]
mod tests {
    use crate::api::{Asks, Files, Given, Request, run};

    /// A key of `ks` worked out past its end, given by an attribute, a band's row, a record's
    /// field, a pin and, in `SCENARIO`, a scenario's rows.
    const KEYED: &str = r#"model keyed
  tally 2
  on 2026-06-30
  start 2026-01-01
  end 2026-12-31

source s "invented"
unit PLN: currency minor 0.01
place konto: accounts PLN lives 2026-01-01..
place work: accounts PLN lives 2026-01-01..
index ks = int 1..3
index names = [a, b]
kind pays: event certain
  leg cash: PLN
  attr seat: key ks

input n: int
input tier: key ks
input who: key names
input two: (k key ks, b num)
input fee[k in ks]: num
input p: money PLN
input d0: date

band to_key(v: num): key ks
band by_key(k: key ks): num
def rec: (k key ks, b num) = (k: n + 1, b: 1)
def good: (k key ks, b num) = (k: n, b: 1)

move wrong: pays
  on d0
  leg cash from konto to work amount p
  attr seat = n + 1

ask q_tier: tier, fee[tier] in sc law 2026-06-30
ask q_who: who in sc law 2026-06-30
ask q_two: two.k, two.b in sc law 2026-06-30
ask q_attr: wrong.seat law 2026-06-30
ask q_band: to_key(1), to_key(n + n) law 2026-06-30
ask q_band_arg: by_key(n), by_key(n + 1) law 2026-06-30
ask q_rec: rec.k, rec.b, good.k law 2026-06-30
ask q_pin: fee[tier] with tier = n + 1

version v
  cite s
  governs always
  known 2026-01-01
  n = 3
  tier = 1
  who = a
  two = (k: 1, b: 2)
  fee[*] = 10
  fee[3] = 30
  p = 1 PLN
  d0 = 2026-02-01
  to_key: (0, 5) = n
  to_key: [5, inf) = n + 1
  by_key: [1, 3] = 5
  opening[konto] = 1000 PLN at 2026-01-01 start "s"
  opening[work] = 0 PLN at 2026-01-01 start "s"
"#;

    /// The scenario whose rows give a key, a key of names and a record.
    const SCENARIO: &str = r#"scenario sc over keyed
  tally 2
  from 2026-01-01

version sv
  cite s
  governs 2026-01-01..
  known 2026-01-01
  replace tier = keyed.n + 1 "s"
  replace who = keyed.who "s"
  replace two = keyed.rec "s"
"#;

    #[test]
    fn a_key_past_its_index_is_refused_whatever_gives_it() {
        // L §5.11 Whatever gives an item its value gives a value of its type: a key outside its
        // index is `RUN-KEY` by a scenario's row as by a rule or a pin (tally 2.3.2, R4)
        let given = [("keyed.tally", KEYED), ("sc.tally", SCENARIO)].map(|(path, text)| Given {
            path: path.to_owned(),
            bytes: Some(text.as_bytes().to_vec()),
        });
        let ran = run(Files::new(given.to_vec()), &Request::new(Asks::Every)).expect("an answer");
        let lines: Vec<&str> = ran
            .lines()
            .iter()
            .filter(|line| !line.starts_with("  "))
            .map(String::as_str)
            .collect();
        assert_eq!(
            lines,
            [
                "q_attr: refused: RUN-KEY 4 is outside ks",
                "q_band: (3, refused: RUN-KEY 4 is outside ks)",
                "q_band_arg: (5, ?\"by_key: no row holds 4 at 2026-06-30\" (by_key))",
                "q_pin: refused: RUN-KEY 4 is outside ks",
                "q_rec: (refused: RUN-KEY 4 is outside ks, refused: RUN-KEY 4 is outside ks, 3)",
                "q_tier: (refused: RUN-KEY 4 is outside ks, refused: RUN-KEY 4 is outside ks)",
                "q_two: (refused: RUN-KEY 4 is outside ks, refused: RUN-KEY 4 is outside ks)",
                "q_who: a",
            ],
            "4 is no key of ks"
        );
    }
}
