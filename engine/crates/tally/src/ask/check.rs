//! An ask's `check e == f`: `ok`, `differs` with the difference, or both sides where one is a hole or refused.
//! Spec: L §5.18 (`check e == f` prints `ok`, or `differs: e = …, f = …` and, where e − f is
//! defined, the difference e − f; a hole or refused side prints in its place with the other
//! side's value beside it; sides read at different law dates list each), §8.2 (the register's
//! law date line), §3.2 and §4.2 (where e − f is defined).
//! Twin: engine/tools/refcore/ask.py (`check`, `side_law`, `_check`, `CheckOut`).
//! Invariants: each side is read once, as an ask line reads a value; a load refusal met at
//! run refuses the run; a side's text is refcore's `_txt` of the expression.

use super::register::Dates;
use crate::base::{Code, Refusal, Run};
use crate::eval::{
    Collected, Ctx, Engine, Env, Item, Op, arith, equal_sides, keys_differ, num_stop, partial_text,
    resolved_sides,
};
use crate::hole::Unknown;
use crate::model::{Reality, Value};
use crate::syntax::{Expr, NodeNo, PinForm, Stop};
use crate::time::{Day, PeriodKind};

/// What an ask's line prints after its head: its text, the lines under it, the register
/// entries it met, and, for a `check` or a `diff`, each side's dates where they aren't the line's.
#[derive(Debug, Clone)]
pub(super) struct Printed {
    /// The line's values, or a check's `ok`, `differs: …` or both sides.
    pub text: String,
    /// The lines under the head, before the register: an `explain`'s derivation, an
    /// `inputs-of`'s rows (L §5.18).
    pub body: Vec<String>,
    /// Whether the head stands alone and the lines under it are the result: `inputs-of`'s
    /// (refcore's `print_line`, its `RowSet`).
    pub bare: bool,
    /// Whether the lines under the head are part of the result, as a `diff`'s are (L §5.5).
    pub whole: bool,
    /// Whether the line prints alone, no register under it: a residual ledger whose place or
    /// span is a hole (refcore's `answer_residuals`, L §8.1).
    pub alone: bool,
    /// The register entries the line met.
    pub met: Collected,
    /// Each side's law date and cut where they aren't its line's: a check's whose own `as if
    /// {law D}` makes them differ, a `diff`'s, whose worlds each set the ask's clauses.
    pub sides: Option<[Dates; 2]>,
    /// The unknown days the holes among the values it prints carry: what its register's
    /// `unknown day:` lines name (L §4.4, §8.2; refcore's `hole_days`).
    pub unknown: Vec<Unknown>,
}

impl Printed {
    /// The line's head `head` with its text, then the lines under it (refcore's
    /// `print_line`). L §5.18.
    pub(super) fn lines(&self, head: &str) -> Vec<String> {
        let first = if self.bare {
            format!("{head}:")
        } else {
            format!("{head}: {}", self.text)
        };
        let mut out = vec![first];
        out.extend(self.body.iter().cloned());
        out
    }

    /// Whether `other` gives the same result: the same text, and the same lines under a bare
    /// head or a diff's (refcore's `Result.key`, `rkey`, `diff_print`). L §5.5.
    pub(super) fn same(&self, other: &Printed) -> bool {
        self.text == other.text
            && self.bare == other.bare
            && self.whole == other.whole
            && (!(self.bare || self.whole) || self.body == other.body)
    }
}

/// The unknown days the holes among the values `items` carry, in order, each once (refcore's
/// `hole_days`). L §4.4, §8.2.
pub(super) fn hole_days(items: &[&Item]) -> Vec<Unknown> {
    let mut out = Vec::new();
    for item in items {
        if let Item::Value(v) = item {
            v.hole_days_into(&mut out);
        }
    }
    out
}

/// The line of `check left == right` of ask `ask` in scope `env` and context `ctx`, `no`
/// the check's number, under which load kept the type a written `none` stands beside
/// (refcore's `check`, `_check`). L §5.18.
///
/// # Errors
///
/// A load refusal met at run; `NotBuilt` for a form not built yet.
pub(super) fn check_line(
    m: &Reality,
    engine: &mut Engine,
    (left, right, no): (&Expr, &Expr, NodeNo),
    ask: &str,
    env: &Env,
    ctx: Ctx,
) -> Result<Printed, Stop> {
    engine.push();
    let read = sides_text(m, engine, (left, right, no), ask, env, ctx).and_then(|text| {
        let laws = (
            side_law(m, engine, left, env, ctx)?,
            side_law(m, engine, right, env, ctx)?,
        );
        Ok((text, laws))
    });
    let met = engine.pop_alone();
    let ((text, unknown), laws) = read?;
    Ok(Printed {
        text,
        body: Vec::new(),
        bare: false,
        whole: false,
        alone: false,
        met,
        sides: (laws.0 != laws.1)
            .then_some([laws.0, laws.1].map(|law| Dates { law, cut: ctx.cut })),
        unknown,
    })
}

/// The check's text: both sides read, then `ok`, `differs` with the difference, or both sides
/// where one is a hole or refused, with the unknown days those carry, the open comparison's
/// too (refcore's `_check`, its `CheckOut` values). L §5.18, §4.4.
fn sides_text(
    m: &Reality,
    engine: &mut Engine,
    (left, right, no): (&Expr, &Expr, NodeNo),
    ask: &str,
    env: &Env,
    ctx: Ctx,
) -> Result<(String, Vec<Unknown>), Stop> {
    let lv = side(engine.value(m, left, env, ctx))?;
    let rv = side(engine.value(m, right, env, ctx))?;
    let (lt, rt) = (crate::load::expr_text(left), crate::load::expr_text(right));
    let both = |open: Option<&Value>| -> Result<(String, Vec<Unknown>), Stop> {
        let text = format!(
            "{lt} = {}, {rt} = {}",
            side_text(m, &lv)?,
            side_text(m, &rv)?
        );
        let mut unknown = hole_days(&[&lv, &rv]);
        if let Some(v) = open {
            v.hole_days_into(&mut unknown);
        }
        Ok((text, unknown))
    };
    let (Item::Value(a), Item::Value(b)) = (&lv, &rv) else {
        return both(None);
    };
    if a.as_hole().is_some() || b.as_hole().is_some() {
        return both(None);
    }
    let same = match equal_sides(m, (left, a), (right, b), no) {
        Ok(v) => v,
        Err(Stop::Refused(r)) if !matches!(r.code(), Code::Load(_)) => {
            return Ok((format!("refused: {}", r.text()), Vec::new()));
        }
        Err(stop) => return Err(stop),
    };
    // an open comparison (a hole) prints both sides (refcore's `open`)
    let Value::Bool(same) = same else {
        return both(Some(&same));
    };
    if same {
        return Ok(("ok".to_owned(), Vec::new()));
    }
    // each side as the comparison took it: a key literal the other side's key, a four-digit
    // literal beside a year that year (refcore's sides, evaluated as load resolved them);
    // each printed in its type, a declared item's `%` kept, and the difference too, `%` kept
    // by `-` where both sides have it (L §2.4 Values l.342; tally 2.3.1 R4, N256.7, P42)
    let (a, b) = resolved_sides(m, (left, a), (right, b))?;
    let text = format!(
        "differs: {lt} = {}, {rt} = {}{}",
        a.typed_text(m).map_err(num_stop)?,
        b.typed_text(m).map_err(num_stop)?,
        difference(m, (&a, &b), ask)?
    );
    Ok((text, Vec::new()))
}

/// A side read as an ask line reads a value: a run-time refusal stands in its place; a load
/// refusal met at run refuses the run (refcore's `one`). L §5.18, §8.3.
fn side(read: Result<Value, Stop>) -> Result<Item, Stop> {
    match read {
        Ok(v) => Ok(Item::Value(v)),
        Err(Stop::Refused(r)) if !matches!(r.code(), Code::Load(_)) => Ok(Item::Refused(r)),
        Err(stop) => Err(stop),
    }
}

/// `, difference e − f` where e − f is defined, of two numbers or two money values; nothing
/// for two dates, texts or codes, or where a side is `none`; `, difference refused: …` where
/// the subtraction is refused (refcore's `_check`). Two keys differ only where load typed both
/// sides as keys of one ordered index (`keyed_checks`): the int of positions, of the integers
/// for an integer index, or of the steps for a period index. Two other period values of one
/// type, keys of two indexes or a key and a period value among them, are points of one line
/// and differ by its periods (`m - month_of(d)`; refcore's `point_diff`). L §5.18, §4.2 Keys
/// and periods are points (tally 2.3.1 R5), §3.2, §3.1.
fn difference(m: &Reality, (a, b): (&Value, &Value), ask: &str) -> Result<String, Stop> {
    let numbers = |v: &Value| matches!(v, Value::Number(_) | Value::Money(_));
    if *a == Value::None || *b == Value::None {
        // `none` in arithmetic is `RUN-NONE`: e − f isn't defined (L §3.1)
        return Ok(String::new());
    }
    let periods = matches!((a, b), (Value::Period(late), Value::Period(early))
        if late.kind() == early.kind() && late.kind() != PeriodKind::Day);
    if !(numbers(a) && numbers(b) || periods || m.keyed_checks.contains(ask)) {
        // dates, days, things, an open index's keys, texts, codes: no difference
        return Ok(String::new());
    }
    let keyed = if m.keyed_checks.contains(ask) {
        keys_differ(m, a, b).transpose()
    } else {
        None
    };
    match keyed.unwrap_or_else(|| arith(m, Op::Sub, a, b)) {
        Ok(d) => Ok(format!(
            ", difference {}",
            d.typed_text(m).map_err(num_stop)?
        )),
        Err(Stop::Refused(r)) if !matches!(r.code(), Code::Load(_)) => {
            Ok(format!(", difference refused: {}", r.text()))
        }
        Err(stop) => Err(stop),
    }
}

/// A side as a check prints it in place of a decided comparison: a refusal as `refused: …`, a
/// key outside its index as its `RUN-KEY`, under `partial` a hole in its linear form (tally
/// 2.1.8 R15), any other value as L §5.18 prints it, in its type (L §2.4 l.342; refcore's
/// `fmt_value` and the line's `partial`).
fn side_text(m: &Reality, item: &Item) -> Result<String, Stop> {
    if let Item::Value(Value::Hole(h)) = item
        && let Some(text) = partial_text(m, h)?
    {
        return Ok(text);
    }
    match item {
        Item::Refused(r) => Ok(format!("refused: {}", r.text())),
        Item::Value(Value::OutKey { index, text }) => Ok(format!(
            "refused: {} {text} is outside {index}",
            Code::Run(Run::Key).as_str()
        )),
        // in its type beside a hole or a refused side too (L §2.4 l.342; tally 2.3.1 N256.7,
        // P42 note 1)
        Item::Value(v) => v.typed_text(m).map_err(num_stop),
    }
}

/// The law date a side is read at: its own `as if {law D}`'s D where it states one, else the
/// line's; none where D is a hole or refused (refcore's `side_law`). L §5.18.
///
/// # Errors
///
/// `NotBuilt` for a form not built yet.
fn side_law(
    m: &Reality,
    engine: &mut Engine,
    e: &Expr,
    env: &Env,
    ctx: Ctx,
) -> Result<Option<Day>, Stop> {
    let Expr::AsIf(_, pins) = e.unbracketed() else {
        return Ok(ctx.law);
    };
    let Some(law) = pins.iter().find_map(|pin| match &pin.form {
        PinForm::Law(d) => Some(d),
        PinForm::Known(_) | PinForm::Wording(..) | PinForm::Scenario(_) | PinForm::Set { .. } => {
            None
        }
    }) else {
        return Ok(ctx.law);
    };
    // a refusal leaves the side with no law date; a load refusal and an engine invariant are
    // the run's, as in `check_line` (R-66)
    let v = match engine.value(m, law, env, ctx) {
        Ok(v) => v,
        Err(Stop::Refused(r)) if side_keeps(&r) => return Ok(None),
        Err(stop) => return Err(stop),
    };
    if v.as_hole().is_some() {
        return Ok(None);
    }
    match crate::eval::one_day(m, &v, "the law pin") {
        Ok(Ok(day)) => Ok(Some(day)),
        Ok(Err(_)) => Ok(None),
        Err(Stop::Refused(r)) if side_keeps(&r) => Ok(None),
        Err(stop) => Err(stop),
    }
}

/// Whether refusal `r` of a side's law pin leaves the side with no law date: every refusal
/// but a load refusal met at run and an engine invariant, which are the run's (L §8.3, R-66).
fn side_keeps(r: &Refusal) -> bool {
    !matches!(r.code(), Code::Load(_) | Code::EngineInvariant)
}

#[cfg(test)]
mod tests {
    use crate::api::{Asks, Files, Given, Request, run};

    /// Points of several lines: period values, keys of a plain and a stepped index.
    const POINTS: &str = r#"model points
  tally 2
  on 2026-10-25
  start 2026-01-01
  end 2026-12-31

source s "invented"
index ms = month 2026-01..2026-12
index qs = month 2026-01..2026-12 by 3
index ys = year 2020..2030 by 3
input m1: month
input m2: month
input q1: quarter
input y1: year
input mk: key ms
input qk: key qs
input yk: key ys
input d1: date

ask c1: check m1 == m2
ask c2: check q1 == 2026-Q3
ask c3: check y1 == yk
ask c4: check qk == m1
ask c5: check qk == (2026-10)
ask c6: check mk == (2026-07)
ask c7: check d1 == 2026-01-09
ask c8: check qk == qk + 1

version v
  cite s
  governs always
  known 2026-01-01
  m1 = 2026-03 "s"
  m2 = 2026-07 "s"
  q1 = 2026-Q1 "s"
  y1 = 2024 "s"
  mk = 2026-02 "s"
  qk = 2026-04 "s"
  yk = 2026 "s"
  d1 = 2026-01-05 "s"
"#;

    /// Every ask's first line.
    fn heads(text: &str) -> Vec<String> {
        let given = vec![Given {
            path: "points.tally".to_owned(),
            bytes: Some(text.as_bytes().to_vec()),
        }];
        let lines = run(Files::new(given), &Request::new(Asks::Every))
            .expect("an answer")
            .lines()
            .to_vec();
        lines.into_iter().filter(|l| !l.starts_with(' ')).collect()
    }

    #[test]
    fn points_of_one_type_differ_by_their_steps() {
        // L §4.2 Keys and periods are points (tally 2.3.1 R5): period values, a key and a
        // period value as period values, keys of one index by its steps, a bracketed period
        // literal beside a key that key (L §2.5); two dates none
        assert_eq!(
            heads(POINTS),
            [
                "c1: differs: m1 = 2026-03, m2 = 2026-07, difference -4",
                "c2: differs: q1 = 2026-Q1, 2026-Q3 = 2026-Q3, difference -2",
                "c3: differs: y1 = 2024, yk = 2026, difference -2",
                "c4: differs: qk = 2026-04, m1 = 2026-03, difference 1",
                "c5: differs: qk = 2026-04, (2026-10) = 2026-10, difference -2",
                "c6: differs: mk = 2026-02, (2026-07) = 2026-07, difference -5",
                "c7: differs: d1 = 2026-01-05, 2026-01-09 = 2026-01-09",
                "c8: differs: qk = 2026-04, qk + 1 = 2026-07, difference -1",
            ],
            "each check's difference"
        );
    }

    /// Declared items beside expressions, a one-day window and a tuple (tally 2.3.1 R4).
    const PRINT: &str = r#"model print
  tally 2
  on 2026-06-30
  start 2026-01-01
  end 2026-12-31

source s "invented"
index ks = [a, b]
input p: num %
input n: num
input w: date
input h[k in ks]: num

def dn: num = p
def dp: num % = n

ask c1: check p == n + p
ask c2: check dp == n + n
ask c3: check dn == dp
ask d1: dn
ask d2: dp
ask d3: dp + p
ask d4: dn + p
ask w1: w
ask t1: argmin(h[k] + h[i] for k in ks, i in ks)

version v
  cite s
  governs always
  known 2026-01-01
  p = 10 % "s"
  n = 0.1 "s"
  w = window(2026-03-05, 2026-03-05) "s"
  h[a] = 1 "s"
  h[b] = 2 "s"
"#;

    #[test]
    fn a_declared_item_prints_in_its_declared_type() {
        // L §2.4 Values (tally 2.3.1 R4): a declared item in its declared type, an
        // expression in its value's unit (`%` kept where every operand has it), the
        // difference plain; a window of one day as that day, a tuple in brackets
        assert_eq!(
            heads(PRINT),
            [
                "c1: differs: p = 10 %, n + p = 0.2, difference -0.1",
                "c2: differs: dp = 10 %, n + n = 0.2, difference -0.1",
                "c3: ok",
                "d1: 0.1",
                "d2: 10 %",
                "d3: 20 %",
                "d4: 0.2",
                "t1: [a, a]",
                "w1: 2026-03-05",
            ],
            "refcore's bytes"
        );
    }

    #[test]
    fn a_bracketed_period_literal_off_a_keys_grid_is_load_key() {
        // L §2.5: the position reaches through parentheses, so `(2026-08)` is a key of qs
        let text = POINTS.replace("check qk == (2026-10)", "check qk == (2026-08)");
        assert_eq!(
            heads(&text),
            ["refused: LOAD-KEY 2026-08 is not a key of qs (points.tally:24)"],
            "as the bare literal"
        );
    }

    /// Declared `num %` sides beside a decided, a hole and a refused side.
    const PCT_SIDES: &str = r#"model chk
  tally 2
  on 2026-06-30
  start 2026-01-01
  end 2026-12-31

source s "invented"
input p: num %
input q: num %
input ph: num %
input xn: num %

ask c1: check p == q
ask c2: check p == ph
ask c3: check xn + p == p

version v
  cite s
  governs always
  known 2026-01-01
  p = 10 % "s"
  q = 30 % "s"
  ph = ?"which?" "s"
  xn = none "s"
"#;

    #[test]
    fn a_declared_percent_side_prints_in_its_type_beside_a_hole_too() {
        // L §2.4 l.342, §5.18 (tally 2.3.1 N256.7, P42 note 1): each side in its type,
        // whatever the other side is, and the difference of two `%` sides with `%`
        let given = vec![Given {
            path: "chk.tally".to_owned(),
            bytes: Some(PCT_SIDES.as_bytes().to_vec()),
        }];
        let answer = run(Files::new(given), &Request::new(Asks::Every)).expect("an answer");
        let lines: Vec<&str> = answer
            .lines()
            .iter()
            .filter(|l| !l.starts_with(' '))
            .map(String::as_str)
            .collect();
        assert_eq!(
            lines,
            [
                "c1: differs: p = 10 %, q = 30 %, difference -20 %",
                "c2: p = 10 %, ph = ?\"which?\" (ph)",
                "c3: xn + p = refused: RUN-NONE xn is none here: arithmetic, p = 10 %",
            ],
            "every side in its type"
        );
    }
}
