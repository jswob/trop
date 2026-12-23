//! A row's value converted to its target's type: numbers in its unit, money in its currency, keys, days, lists, records and calendars.
//! Spec: L §3.1 (the types and their values: dates, months, quarters, month-days, `dates`,
//! `key K`, records, calendars), §3.2 (a number's unit, `%`, a keyed unit's `$v`), §3.3 (a
//! rate's code words), §2.1, §4.2 (keys as values), §4.4 (a window), §5.7
//! (an event kind's keys are movements), §5.8 (inputs and their values), §5.19 (a reading's
//! row), §7.1 (exact numbers), §8.3 (`LOAD-UNIT`), §8.4.
//! Twin: engine/tools/refcore/loader.py (`convert_value` and its arms, `key_value`).
//! Invariants: a converted value has its target's declared type; a stated hole stays its
//! text; money is whole in its minor unit; a hole is built in the hole module.

use super::keys::literal_key;
use super::read::keyed;
use super::state::{invariant, num_stop, refuse, unit_stop};
use crate::base::{Load, Refusal, Run};
use crate::model::{
    BindInfo, Class, Code, CodeKind, Domain, NameKind, Number, Pat, PeriodWord, Reality, Ty, Unit,
    Value, Window, currency_id, num_money,
};
use crate::num::Num;
use crate::syntax::{
    Calendar as CalendarLit, CalendarDay, Expr, Field, FieldValue, Lit, Stop, Value as Written,
};
use crate::time::{Added, Calendar, Day, FirstYear, Period, weekday_number};

/// A row's value converted to its target's type: a value, or a stated hole's text (refcore's
/// `convert_value`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Converted {
    /// A value.
    Value(Value),
    /// `?"…"`: the hole's question, built with its figure where it is read.
    Hole(String),
}

/// What a number of a row is converted with: the factor a `%` in its type's unit brings, and,
/// for a keyed unit, the key text its pattern states for each bound variable (refcore's
/// `convert_value`'s `factor`, and its `env` from `binds` and `pattern`).
#[derive(Debug, Clone)]
pub(crate) struct ConvertFor {
    /// The `%` the type's unit brings.
    pub(crate) factor: Num,
    /// `(variable, key text)` for each key the row states; left empty unless the type's
    /// unit holds a `$var`.
    pub(crate) keys: Vec<(String, String)>,
}

impl ConvertFor {
    /// A value with no `%` factor and no keys: a reading's, a record field's.
    pub(crate) fn plain() -> ConvertFor {
        ConvertFor {
            factor: Num::int(1),
            keys: Vec::new(),
        }
    }

    /// A row of a target of type `ty` whose unit brings `factor`, its keys stated by
    /// `pattern` at `binds` (refcore's `convert_value`'s `env`). L §3.2.
    pub(crate) fn row(factor: &Num, ty: &Ty, binds: &[BindInfo], pattern: &[Pat]) -> ConvertFor {
        let keys = match ty {
            Ty::Num(unit, _) if keyed(unit) => binds
                .iter()
                .zip(pattern)
                .filter_map(|(bind, pat)| match pat {
                    Pat::Key(key) => Some((bind.var.clone(), key.text())),
                    Pat::Star | Pat::Range(..) => None,
                })
                .collect(),
            Ty::Int
            | Ty::Num(..)
            | Ty::Money(_)
            | Ty::Rate
            | Ty::Period(_)
            | Ty::Bool
            | Ty::Text
            | Ty::Date
            | Ty::Dates
            | Ty::Dist(_)
            | Ty::Calendar
            | Ty::Code(_)
            | Ty::MonthDay
            | Ty::Key(_)
            | Ty::Record(_)
            | Ty::List(_)
            | Ty::Tuple(_)
            | Ty::Flex(_)
            | Ty::Year4
            | Ty::KeyLit(_)
            | Ty::KeyList
            | Ty::Dyn
            | Ty::UnitKey
            | Ty::Unseen
            | Ty::None
            | Ty::Hole
            | Ty::Never
            | Ty::DistKeys(_)
            | Ty::KindName => Vec::new(),
        };
        ConvertFor {
            factor: factor.clone(),
            keys,
        }
    }
}

/// A reading's row value as a runtime value of type `ty`: the value, or a stated hole's text
/// (refcore's `convert_value`, for the walk's readings). L §5.19, §5.8.
///
/// Load's place-value check has converted every reading row before the walk reads one, with
/// its input named, so no refusal of a message that names the target is met here.
///
/// # Errors
///
/// The unit refusals load makes; `NotBuilt` for a window.
pub(crate) fn convert_row(
    m: &Reality,
    value: &Written,
    ty: &Ty,
) -> Result<Result<Value, String>, Stop> {
    match convert(m, value, ty, "a reading", &ConvertFor::plain())? {
        Converted::Value(v) => Ok(Ok(v)),
        Converted::Hole(text) => Ok(Err(text)),
    }
}

/// A row's value as a runtime value of type `ty`; `target` is the item a message names
/// (refcore's `convert_value`, its checks in its order). L §5.8, §3.1, §3.2, §2.1.
///
/// # Errors
///
/// `LOAD-UNIT`, `LOAD-PRECISION`, `LOAD-FIELD`, `LOAD-DOMAIN` and `LOAD-PARSE` as refcore
/// refuses a row's value; `NotBuilt` for a scenario's expression row, a distribution and a
/// movement named as a value.
pub(crate) fn convert(
    m: &Reality,
    value: &Written,
    ty: &Ty,
    target: &str,
    of: &ConvertFor,
) -> Result<Converted, Stop> {
    let v = match value {
        Written::Hole(text) => return Ok(Converted::Hole(text.clone())),
        Written::None => Value::None,
        Written::Never if *ty == Ty::Date => Value::Never,
        Written::Never => {
            return Err(unit_refusal(format!(
                "never is a date; {target} is {}",
                ty.show()
            )));
        }
        Written::Lit(lit) => convert_lit(m, lit, ty, target, of)?,
        Written::Str(s) if *ty == Ty::Text => Value::Text(s.clone()),
        Written::Str(_) => return Err(wrong_for("text", ty)),
        Written::Window(a, b) => return window_value((*a, *b), ty, target),
        Written::List(items) => list_value(items, ty, target)?,
        Written::Record(fields) => convert_record(m, fields, ty, target)?,
        Written::Calendar(cal) if *ty == Ty::Calendar => calendar_value(cal)?,
        Written::Calendar(_) => {
            return Err(unit_refusal(format!("a calendar for {}", ty.show())));
        }
        Written::Dist(_) if matches!(ty, Ty::Dist(_)) => {
            return Err(Stop::NotBuilt("distributions"));
        }
        Written::Dist(_) => {
            return Err(unit_refusal(format!("a distribution for {}", ty.show())));
        }
        Written::Expr(_) => return Err(Stop::NotBuilt("a scenario's expression row")),
    };
    Ok(Converted::Value(v))
}

/// Whether a pin's value `value` on a target of type `ty` is read as that target's row (L
/// §5.11 A pin is a row; §2.5 Keys: the position reaches through brackets and into both
/// branches of an `if`; tally 2.3.1 statement G): every leaf through brackets, a sign and the
/// arms of each `if` is a figure, or a date, month or quarter with no sign over it, and the
/// type is one a row's literal states. A record, a distribution, a unit keyed by `$v`, whose
/// row takes its keys' units, and an undeclared type are typed as expressions (refcore's
/// `pin_row`, its literal kinds).
pub(crate) fn pin_row(value: &Expr, ty: &Ty) -> bool {
    let keyed_unit = matches!(ty, Ty::Num(unit, _) if keyed(unit));
    if keyed_unit || matches!(ty, Ty::Record(_) | Ty::Dist(_) | Ty::Unseen) {
        return false;
    }
    let mut work = vec![(value, false)];
    while let Some((node, signed)) = work.pop() {
        if let Expr::Paren(inner) = node {
            work.push((inner, signed));
        } else if let Expr::Neg(inner) = node {
            work.push((inner, true));
        } else if let Expr::If(parts, _) = node {
            let [_, yes, no] = parts.as_ref();
            work.extend([(no, signed), (yes, signed)]);
        } else if let Expr::Lit(lit) = node {
            let dated = matches!(lit, Lit::Day(_) | Lit::Month(..) | Lit::Quarter(..));
            if !(matches!(lit, Lit::Num(_)) || (dated && !signed)) {
                return false;
            }
        } else {
            return false;
        }
    }
    true
}

/// A pin's row literal `lit` under signs that negate it: the figure negated, written with its
/// minus, as its row is (refcore's `pin_row`, its `sign`); any other literal as it is. L §5.11.
///
/// # Errors
///
/// The number kernel's refusal of the negation.
pub(crate) fn negated_literal(lit: &Lit) -> Result<Lit, Stop> {
    let Lit::Num(n) = lit else {
        return Ok(lit.clone());
    };
    let mut signed = n.clone();
    signed.value = n.value.checked_neg().map_err(num_stop)?;
    signed.text = format!("-{}", n.text);
    Ok(Lit::Num(signed))
}

/// A written value's fault: load's, which reads the rows (L §8.3), whenever it is converted.
fn refuse_load(code: Load, message: String) -> Stop {
    Stop::Refused(Refusal::new(crate::base::Code::Load(code), message))
}

/// A row's value converted at run, where it is read: load converted the same row with the
/// same type first, every input's row and every def's given (`check_rows`), so a fault of
/// its value was refused there, at its line (L §8.3, §8.4 R-load); met here, it is a broken
/// promise (E §11).
///
/// # Errors
///
/// `ENGINE-INVARIANT` for a load refusal; `NotBuilt` as [`convert`].
pub(crate) fn convert_read(
    m: &Reality,
    value: &Written,
    ty: &Ty,
    target: &str,
    of: &ConvertFor,
) -> Result<Converted, Stop> {
    match convert(m, value, ty, target, of) {
        Err(Stop::Refused(refusal)) if matches!(refusal.code(), crate::base::Code::Load(_)) => {
            Err(Stop::Refused(Refusal::new(
                crate::base::Code::EngineInvariant,
                "a row's value refused at run: load converts every row first".to_owned(),
            )))
        }
        other => other,
    }
}

/// `LOAD-UNIT` with `message`.
fn unit_refusal(message: String) -> Stop {
    refuse_load(Load::Unit, message)
}

/// `LOAD-UNIT a value of the wrong type: <what> for <type>`.
fn wrong_for(what: &str, ty: &Ty) -> Stop {
    unit_refusal(format!(
        "a value of the wrong type: {what} for {}",
        ty.show()
    ))
}

/// `window(a, b)` as a row's value: a date, any day from a to b (refcore's `convert_value`,
/// its `window` arm); the read that makes it names its origin. L §4.4, §8.4.
fn window_value((a, b): (Day, Day), ty: &Ty, target: &str) -> Result<Converted, Stop> {
    if *ty != Ty::Date {
        return Err(unit_refusal(format!(
            "a window is a date; {target} is {}",
            ty.show()
        )));
    }
    if a > b {
        return Err(refuse_load(
            Load::Domain,
            format!("window({}, {}) with a after b (L §8.4)", a.text(), b.text()),
        ));
    }
    Ok(Converted::Value(Value::Window(Box::new(Window {
        lo: a,
        hi: b,
        src: Some(format!("window({}, {})", a.text(), b.text())),
        figure: None,
        read: None,
        carry: Vec::new(),
    }))))
}

/// A list of days, the value of `dates` (refcore's `convert_value`, its `list` arm). L §3.1.
fn list_value(items: &[Lit], ty: &Ty, target: &str) -> Result<Value, Stop> {
    if *ty != Ty::Dates {
        return Err(unit_refusal(format!(
            "a list is of type dates; {target} is {}",
            ty.show()
        )));
    }
    let mut days = Vec::with_capacity(items.len());
    for item in items {
        let Lit::Day(d) = item else {
            return Err(unit_refusal("dates holds days".to_owned()));
        };
        days.push(Value::Day(*d));
    }
    Ok(Value::List(days))
}

/// Value `v` given to a place of type `ty` by an expression, a rule's, a pin's, a scenario
/// row's, a band's argument or row, an attribute's: at an `int` a whole number is that int,
/// its error bound kept, and any other number is `RUN-NOT-INT`; at a key of an index the index
/// holds it, or it is `RUN-KEY`; a record's fields each so; any other value stands. A record
/// nests as deep as its type is written. L §5.11 (Whatever gives an item its value gives a
/// value of its type), §3.2, §7.3.
///
/// # Errors
///
/// `RUN-NOT-INT`; `RUN-KEY`; a number error from the number's text.
pub(crate) fn int_given(m: &Reality, ty: &Ty, v: Value) -> Result<Value, Stop> {
    match (ty, v) {
        (Ty::Int, Value::Number(n)) if n.q.is_integer() => Ok(Value::Number(Number {
            class: Class::Int,
            ..n
        })),
        (Ty::Int, Value::Number(n)) => {
            let shown = Value::Number(n).text(m).map_err(num_stop)?;
            Err(refuse(Run::NotInt, format!("{shown} is not an integer")))
        }
        (Ty::Record(types), Value::Record(fields)) => {
            let mut out = Vec::with_capacity(fields.len());
            for (name, value) in fields {
                let value = match types.iter().find(|(field, _)| *field == name) {
                    Some((_, field_ty)) => int_given(m, field_ty, value)?,
                    None => value,
                };
                out.push((name, value));
            }
            Ok(Value::Record(out))
        }
        (Ty::Key(index), v) => super::keys::held_key(m, index, v),
        (_, v) => Ok(v),
    }
}

/// A record's fields, each named once and each a field of its type, converted, then in the
/// type's order; a field the record leaves out is refused (refcore's `convert_value`, its
/// `record` arm). L §3.1.
fn convert_record(m: &Reality, fields: &[Field], ty: &Ty, target: &str) -> Result<Value, Stop> {
    let Ty::Record(types) = ty else {
        return Err(unit_refusal(format!("a record for {}", ty.show())));
    };
    let mut values: Vec<(&str, Value)> = Vec::with_capacity(fields.len());
    for field in fields {
        let Field::Named(name, written) = field else {
            return Err(refuse_load(
                Load::Field,
                format!("a leg is not a field of {}", ty.show()),
            ));
        };
        let Some((_, field_ty)) = types.iter().find(|(n, _)| n == name) else {
            return Err(refuse_load(
                Load::Field,
                format!("{name} is not a field of {}", ty.show()),
            ));
        };
        if values.iter().any(|(n, _)| n == name) {
            return Err(refuse_load(Load::Field, format!("field {name} twice")));
        }
        values.push((name, field_value(m, written, field_ty, target)?));
    }
    let mut out = Vec::with_capacity(types.len());
    for (name, _) in types {
        let Some((_, value)) = values.iter().find(|(n, _)| n == name) else {
            return Err(refuse_load(
                Load::Field,
                format!("{target} lacks field {name}"),
            ));
        };
        out.push((name.clone(), value.clone()));
    }
    Ok(Value::Record(out))
}

/// A record field's value as a value of its field's type; a call but `window(a, b)` is no value
/// of a row, `LOAD-UNIT` (refcore's `convert_value`, its last line; L §2.3 `field`: a window is
/// a field's only call, and `one_of` is no name of the language, §4.4); a window, a hole or
/// another expression stops "not built" (refcore's `convert_value` on the field). L §3.1.
fn field_value(m: &Reality, written: &FieldValue, ty: &Ty, target: &str) -> Result<Value, Stop> {
    if let FieldValue::None | FieldValue::Expr(Expr::None) = written {
        return Ok(Value::None);
    }
    if let FieldValue::Expr(Expr::Call(call)) = written
        && call.name != "window"
    {
        return Err(unit_refusal(format!(
            "a value of the wrong type for {target}"
        )));
    }
    if let FieldValue::Expr(Expr::Str(s)) = written {
        // a text field, as a row's text is (refcore's `convert_value`, its `str` arm)
        if *ty == Ty::Text {
            return Ok(Value::Text(s.clone()));
        }
        return Err(wrong_for("text", ty));
    }
    let lit = field_literal(written).ok_or(Stop::NotBuilt(
        "a record field that is a hole or an expression",
    ))?;
    convert_lit(m, &lit, ty, target, &ConvertFor::plain())
}

/// The literal a record field states, a word read as a key included; none for `none`, a hole
/// or an expression (refcore's `convert_value`, a record's fields). L §3.1.
pub(crate) fn field_literal(value: &FieldValue) -> Option<Lit> {
    match value {
        FieldValue::Lit(lit) | FieldValue::Expr(Expr::Lit(lit)) => Some(lit.clone()),
        FieldValue::Expr(Expr::Name(word)) => Some(Lit::Name(word.clone())),
        FieldValue::None | FieldValue::Hole(_) | FieldValue::Expr(_) => None,
    }
}

/// A literal of a row as a value of type `ty` (refcore's `convert_value`, its arms by the
/// literal's kind). L §5.8, §3.1.
fn convert_lit(
    m: &Reality,
    lit: &Lit,
    ty: &Ty,
    target: &str,
    of: &ConvertFor,
) -> Result<Value, Stop> {
    match lit {
        Lit::Num(n) => convert_number(m, n, ty, of),
        Lit::Bool(b) if *ty == Ty::Bool => Ok(Value::Bool(*b)),
        Lit::Bool(b) => Err(wrong_for(if *b { "True" } else { "False" }, ty)),
        Lit::Day(d) => {
            let own = (*ty == Ty::Date).then_some(Value::Day(*d));
            dated(m, lit, ty, own, "a date")
        }
        Lit::Month(y, mo) => {
            let own = (*ty == Ty::Period(PeriodWord::Month))
                .then(|| Period::month(*y, *mo).map(Value::Period))
                .flatten();
            dated(m, lit, ty, own, "a month")
        }
        Lit::Quarter(y, q) => {
            let own = (*ty == Ty::Period(PeriodWord::Quarter))
                .then(|| Period::quarter(*y, *q).map(Value::Period))
                .flatten();
            dated(m, lit, ty, own, "a quarter")
        }
        Lit::MonthDay(mo, d) => {
            if *ty == Ty::MonthDay && Day::from_ymd(2001, *mo, *d).is_none() {
                return Err(refuse_load(
                    Load::Parse,
                    format!(
                        "cannot parse: {} is not a month-day every year has",
                        lit.text()
                    ),
                ));
            }
            let own = (*ty == Ty::MonthDay).then_some(Value::MonthDay(*mo, *d));
            dated(m, lit, ty, own, "a month-day")
        }
        Lit::Name(text)
            if is_event_key(m, ty)
                && matches!(
                    m.names.kind(text.as_str()),
                    Some(NameKind::Move | NameKind::Input)
                ) =>
        {
            moved_value(m, text)
        }
        Lit::Name(text) | Lit::Key(text) | Lit::Cur(text) => word_value(m, lit, text, ty),
        Lit::Nominal(times) => {
            if *ty != Ty::Code(CodeKind::Compounding) {
                let figure = times
                    .integer_text()
                    .ok_or_else(|| invariant("a nominal the parser read"))?;
                return Err(unit_refusal(format!(
                    "nominal {figure} is a compounding code"
                )));
            }
            // as `eval/expr.rs`'s literal: refcore takes any size, the engine 64 bits
            times
                .to_i64()
                .map(|whole| Value::Code(Code::Nominal(whole)))
                .ok_or(Stop::NotBuilt("a nominal compounding past 64 bits"))
        }
        Lit::Inf { .. } => Err(unit_refusal(format!(
            "a value of the wrong type for {target}"
        ))),
    }
}

/// A date, a month, a quarter or a month-day of a row: its own type's value, a key of
/// `key ix`, or `LOAD-UNIT` naming `what` (refcore's `convert_value`, its dated arms). L §4.2.
fn dated(m: &Reality, lit: &Lit, ty: &Ty, own: Option<Value>, what: &str) -> Result<Value, Stop> {
    if let Some(value) = own {
        return Ok(value);
    }
    if let Ty::Key(ix) = ty {
        return key_value(m, lit, ix);
    }
    Err(wrong_for(what, ty))
}

/// A movement or an input named as a row's value of a kind's key: a move with key binds
/// named without its keys is `LOAD-KEY` (refcore's `convert_value` through `resolve_ref`);
/// an unkeyed move's or an input's movement as the value is not built. L §3.1, §5.14.
fn moved_value(m: &Reality, text: &str) -> Result<Value, Stop> {
    let keyed = m.moves.get(text).is_some_and(|mv| !mv.binds.is_empty());
    if keyed {
        return Err(refuse_load(
            Load::Key,
            format!("wrong number of keys for {text}"),
        ));
    }
    Err(Stop::NotBuilt("a movement named as a row's value"))
}

/// A word of a row: a key of `key ix`, or a code word of its code type (refcore's
/// `convert_value`, its `name`, `key` and `cur` arm). L §3.1, §3.3.
fn word_value(m: &Reality, lit: &Lit, text: &str, ty: &Ty) -> Result<Value, Stop> {
    match ty {
        Ty::Key(ix) => key_value(m, lit, ix),
        Ty::Code(kind) if CodeKind::of_word(text) == Some(*kind) && text != "nominal" => {
            Ok(Value::Code(Code::Word(text.to_owned())))
        }
        Ty::Code(kind) => Err(unit_refusal(format!(
            "{text} is not a {} code",
            kind.name()
        ))),
        Ty::Int
        | Ty::Num(..)
        | Ty::Money(_)
        | Ty::Rate
        | Ty::Period(_)
        | Ty::Bool
        | Ty::Text
        | Ty::Date
        | Ty::Dates
        | Ty::Dist(_)
        | Ty::Calendar
        | Ty::MonthDay
        | Ty::Record(_)
        | Ty::List(_)
        | Ty::Tuple(_)
        | Ty::Flex(_)
        | Ty::Year4
        | Ty::KeyLit(_)
        | Ty::KeyList
        | Ty::Dyn
        | Ty::UnitKey
        | Ty::Unseen
        | Ty::None
        | Ty::Hole
        | Ty::Never
        | Ty::DistKeys(_)
        | Ty::KindName => Err(wrong_for(text, ty)),
    }
}

/// Whether `ty` is a key of an event kind, whose keys are movements (L §3.1 `key K`, §5.7).
fn is_event_key(m: &Reality, ty: &Ty) -> bool {
    let Ty::Key(ix) = ty else {
        return false;
    };
    m.kinds.contains(ix) && m.subtree("events").contains(ix)
}

/// A key literal of `key ix` as a value: an index's key, or a thing of a kind; a key of an
/// integer index is an int (refcore's `key_value`). L §4.2.
pub(super) fn key_value(m: &Reality, lit: &Lit, ix: &str) -> Result<Value, Stop> {
    let domain = if m.indexes.get(ix).is_some() {
        Domain::Index(ix.to_owned())
    } else if m.kinds.get(ix).is_some() {
        Domain::Kind(ix.to_owned())
    } else {
        return Err(refuse_load(Load::Name, format!("unknown id {ix}")).naming(ix));
    };
    let key = literal_key(m, lit, &domain)?
        .ok_or_else(|| refuse_load(Load::Key, format!("{} is not a key of {ix}", lit.text())))?;
    Ok(Value::of_key(&key))
}

/// A number literal of a row as a value of type `ty` (refcore's `convert_value`, its `num`
/// arm in its order: a terminating fraction, then the type's own rule). L §2.1, §3.2, §7.1.
fn convert_number(
    m: &Reality,
    n: &crate::syntax::Number,
    ty: &Ty,
    of: &ConvertFor,
) -> Result<Value, Stop> {
    if n.fraction && n.value.decimal_places().map_err(num_stop)?.is_some() {
        return Err(refuse_load(
            Load::Precision,
            format!("{} terminates; write it as a decimal", n.text),
        ));
    }
    let written = match &n.unit {
        None => None,
        Some(unit) => {
            let terms = unit
                .terms
                .iter()
                .map(|t| (t.base.clone(), t.power.clone()))
                .collect();
            Some(Unit::from_syntax(terms).map_err(unit_stop)?)
        }
    };
    match ty {
        Ty::Money(cur) => money_value(m, n, cur, written.as_ref(), of, ty),
        Ty::Num(unit, shown) => {
            let q = number_in(n, unit, written.as_ref(), of, ty)?;
            Ok(Value::Number(Number {
                q,
                class: Class::Num(unit.clone(), *shown),
                bound: None,
            }))
        }
        Ty::Int => {
            if written.is_some() || !n.whole || n.fraction {
                return Err(unit_refusal(format!("{} is not an int", n.text)));
            }
            Ok(Value::Number(Number {
                q: n.value.clone(),
                class: Class::Int,
                bound: None,
            }))
        }
        Ty::Rate => {
            let Some((unit, f)) = written.filter(|(u, _)| u.period_of().is_some()) else {
                return Err(unit_refusal(format!(
                    "a rate states its period: {}",
                    n.text
                )));
            };
            Ok(Value::Number(Number {
                q: n.value.checked_mul(&f).map_err(num_stop)?,
                class: Class::Rate(unit),
                bound: None,
            }))
        }
        Ty::Period(PeriodWord::Year) if written.is_none() && n.whole && n.four => {
            let year = n.value.to_i64().and_then(|y| u16::try_from(y).ok());
            year.and_then(Period::year)
                .map(Value::Period)
                .ok_or_else(|| wrong_number(n, ty))
        }
        Ty::Key(ix) => key_value(m, &Lit::Num(n.clone()), ix),
        Ty::Dist(_) => Err(Stop::NotBuilt("distributions")),
        Ty::Period(_)
        | Ty::Bool
        | Ty::Text
        | Ty::Date
        | Ty::Dates
        | Ty::Calendar
        | Ty::Code(_)
        | Ty::MonthDay
        | Ty::Record(_)
        | Ty::List(_)
        | Ty::Tuple(_)
        | Ty::Flex(_)
        | Ty::Year4
        | Ty::KeyLit(_)
        | Ty::KeyList
        | Ty::Dyn
        | Ty::UnitKey
        | Ty::Unseen
        | Ty::None
        | Ty::Hole
        | Ty::Never
        | Ty::DistKeys(_)
        | Ty::KindName => Err(wrong_number(n, ty)),
    }
}

/// `LOAD-UNIT <n> and <type> have different units (a value of the wrong type)`.
fn wrong_number(n: &crate::syntax::Number, ty: &Ty) -> Stop {
    unit_refusal(format!(
        "{} and {} have different units (a value of the wrong type)",
        n.text,
        ty.show()
    ))
}

/// `LOAD-UNIT <n> <unit> and <type> have different units`, the literal with its unit as
/// written (refcore's `_txt_node`, tally 2.1.6 issue #71).
fn different_units(n: &crate::syntax::Number, written: &Unit, ty: &Ty) -> Stop {
    unit_refusal(format!(
        "{} {} and {} have different units",
        n.text,
        written.text(),
        ty.show()
    ))
}

/// A money literal in its currency, whole in its minor unit (refcore's `convert_value`, its
/// money arm). L §3.2, §7.1.
fn money_value(
    m: &Reality,
    n: &crate::syntax::Number,
    cur: &str,
    written: Option<&(Unit, Num)>,
    of: &ConvertFor,
    ty: &Ty,
) -> Result<Value, Stop> {
    let q = match written {
        None => n.value.checked_mul(&of.factor).map_err(num_stop)?,
        Some((unit, f)) => {
            if unit.terms() != [(cur.to_owned(), 1)] {
                return Err(different_units(n, unit, ty));
            }
            n.value.checked_mul(f).map_err(num_stop)?
        }
    };
    let id = currency_id(m, cur).map_err(num_stop)?;
    num_money(m, &q, id).map(Value::Money).map_err(|_| {
        refuse_load(
            Load::Precision,
            format!("{} is finer than the minor unit", n.text),
        )
    })
}

/// A number literal's quantity in the type's unit, a keyed unit taking the keys the row
/// states (refcore's `convert_value`, its num arm). L §3.2.
fn number_in(
    n: &crate::syntax::Number,
    unit: &Unit,
    written: Option<&(Unit, Num)>,
    of: &ConvertFor,
    ty: &Ty,
) -> Result<Num, Stop> {
    let Some((from, f)) = written else {
        return n.value.checked_mul(&of.factor).map_err(num_stop);
    };
    let to = if keyed(unit) {
        unit.subst(&of.keys).map_err(unit_stop)?
    } else {
        unit.clone()
    };
    let Some(c) = from.conv(&to).map_err(num_stop)? else {
        if keyed(&to) {
            return Err(unit_refusal(format!(
                "{} gives one unit for keys of several units ({})",
                n.text,
                ty.show()
            )));
        }
        return Err(different_units(n, from, ty));
    };
    n.value
        .checked_mul(f)
        .and_then(|q| q.checked_mul(&c))
        .map_err(num_stop)
}

/// A calendar literal of a row as a calendar, its added days as written (refcore's `Cal`).
/// L §4.2.
fn calendar_value(cal: &CalendarLit) -> Result<Value, Stop> {
    let mut weekends = Vec::with_capacity(cal.weekends.len());
    for word in &cal.weekends {
        let n = weekday_number(word).ok_or_else(|| {
            refuse_load(
                Load::Parse,
                format!("{word} is not a weekday (mon tue wed thu fri sat sun)"),
            )
        })?;
        weekends.push(n);
    }
    let mut added = Vec::with_capacity(cal.added.len());
    for day in &cal.added {
        added.push(match day {
            CalendarDay::Day(d) => Added::Day(*d),
            CalendarDay::Hole(q) => Added::Hole(q.clone()),
        });
    }
    let from = match &cal.yearly_from {
        None => None,
        // a first year past 9999, of any size, comes after every day there is (L §2.1)
        Some(n) => Some(
            FirstYear::of(n)
                .ok_or_else(|| refuse_load(Load::Unit, "a calendar's first year".to_owned()))?,
        ),
    };
    Ok(Value::Calendar(Box::new(Calendar::new(
        weekends,
        cal.yearly.clone(),
        from,
        added,
    ))))
}

#[cfg(test)]
mod tests {
    use crate::api::{Asks, Files, Given, Request, run};

    /// An `int` given 5, ≈ 2 ± 0.5 and 2.5 at each place an expression gives it one: an
    /// attribute, a record's field, a band's argument and row, a pin, and a scenario's row.
    const INTS: &str = r#"model ints
  tally 2
  on 2026-06-30
  start 2026-01-01
  end 2026-12-31

source s "invented"
unit PLN: currency minor 0.01
place konto: accounts PLN lives 2026-01-01..
place work: accounts PLN lives 2026-01-01..
kind pays: event certain
  leg cash: PLN
  attr seq: int

input two: num
input five: num
input p: money PLN
input n: int
input d0: date

band steps(v: int): money PLN
band whole(v: num): int

def cnt: int = sqrt(five) to 1 at reader
def rec: (a int, b num) = (a: five, b: five / two) at reader
def nums: (a num, b num) = (a: five, b: five) at reader
def halves: (a num, b num) = (a: five / two, b: five) at reader
def bad: (a int, b num) = (a: five / two, b: five) at reader
def cost: money PLN = p * n at reader

move good: pays
  on d0
  leg cash from konto to work amount p
  attr seq = five

move wrong: pays
  on d0
  leg cash from konto to work amount p
  attr seq = five / two

ask attribute: good.seq * p, wrong.seq law 2026-06-30
ask field: rec.a * p, rec.b, bad.a law 2026-06-30
ask argument: steps(five), steps(cnt), steps(five / two) law 2026-06-30
ask row: whole(two) * p, whole(five + five) law 2026-06-30
ask pin: cost with n = five law 2026-06-30
ask pin_bound: cost with n = cnt law 2026-06-30
ask pin_half: cost with n = five / two law 2026-06-30
ask pin_record: rec.a * p with rec = nums law 2026-06-30
ask pin_record_half: rec.b with rec = halves law 2026-06-30
ask pin_def: cnt * p with cnt = five law 2026-06-30
ask inner: (cost as if {n = five}), (cost as if {n = five / two}) law 2026-06-30

version v
  cite s
  governs always
  known 2026-01-01
  two = 2 "s"
  five = 5 "s"
  p = 100.00 PLN "s"
  n = 3 "s"
  d0 = 2026-02-01 "s"
  steps: [0, inf) = v * p "s"
  whole: [0, 5) = five "s"
  whole: [5, inf) = five / two "s"
  opening[konto] = 1000 PLN at 2026-01-01 start "s"
  opening[work] = 0 PLN at 2026-01-01 start "s"


ask scen: cost, n in sc law 2026-06-30
"#;

    /// The scenario whose row gives `n` an expression.
    const SCENARIO: &str = r#"scenario sc over ints
  tally 2
  from 2026-01-01

source guess "a guess"

version trial
  cite guess
  governs 2026-01-01..
  known 2026-01-01
  replace n = ints.five "s"
"#;

    /// The value lines of `INTS` with scenario row `n = row`.
    fn values(row: &str) -> Vec<String> {
        let scenario = SCENARIO.replace("n = ints.five", &format!("n = {row}"));
        let given =
            [("ints.tally", INTS.to_owned()), ("sc.tally", scenario)].map(|(path, text)| Given {
                path: path.to_owned(),
                bytes: Some(text.into_bytes()),
            });
        let answer =
            run(Files::new(given.to_vec()), &Request::new(Asks::Every)).expect("an answer");
        let values = answer.lines().iter().filter(|line| !line.starts_with("  "));
        values.cloned().collect()
    }

    #[test]
    fn an_int_takes_a_whole_number_with_its_bound_and_refuses_any_other() {
        // L §3.2: a `num` that is an integer is accepted where an `int` is expected, any other
        // is refused at that key; so 5 × 100.00 PLN is money and 2.5 is RUN-NOT-INT, by a pin
        // as by a row (the gate's review B5, #268 item 40)
        assert_eq!(
            values("ints.five"),
            [
                "argument: (500.00 PLN, ≈ 200.00 PLN ± 50 PLN, refused: RUN-NOT-INT 2.5 is not an integer)",
                "attribute: (500.00 PLN, refused: RUN-NOT-INT 2.5 is not an integer)",
                "field: (500.00 PLN, 2.5, refused: RUN-NOT-INT 2.5 is not an integer)",
                "inner: (500.00 PLN, refused: RUN-NOT-INT 2.5 is not an integer)",
                "pin: 500.00 PLN",
                "pin_bound: ≈ 200.00 PLN ± 50 PLN",
                "pin_def: 500.00 PLN",
                "pin_half: refused: RUN-NOT-INT 2.5 is not an integer",
                "pin_record: 500.00 PLN",
                "pin_record_half: refused: RUN-NOT-INT 2.5 is not an integer",
                "row: (500.00 PLN, refused: RUN-NOT-INT 2.5 is not an integer)",
                "scen: (500.00 PLN, 5)"
            ],
            "each place an int is given a number"
        );
        assert_eq!(
            values("ints.five / ints.two").last().map(String::as_str),
            Some(
                "scen: (refused: RUN-NOT-INT 2.5 is not an integer, refused: RUN-NOT-INT 2.5 is not an integer)"
            ),
            "a scenario's row of 2.5"
        );
        assert_eq!(
            values("ints.cnt").last().map(String::as_str),
            Some("scen: (≈ 200.00 PLN ± 50 PLN, ≈ 2 ± 0.5)"),
            "a scenario's row of a whole number with a bound"
        );
    }
}
