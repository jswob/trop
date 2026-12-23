//! A value given its target's declared type: a row's literal converted (numbers in its unit, money, keys, days, lists, records, calendars), an expression's value typed.
//! Spec: L §3.1 (the types and their values: dates, months, quarters, month-days, `dates`,
//! `key K`, records, calendars), §3.2 (a number's unit, `%`, a keyed unit's `$v`), §3.3 (a
//! rate's code words), §2.1, §4.2 (keys as values), §4.4 (a window), §5.7
//! (an event kind's keys are movements), §5.8 (inputs and their values), §5.19 (a reading's
//! row), §5.11 and §2.4 (whatever gives an item its value gives a value of its type, printed in
//! it), §7.1 (exact numbers, a bare figure in the declared unit), §8.3 (`LOAD-UNIT`), §8.4.
//! Twin: engine/tools/refcore/loader.py (`convert_value` and its arms, `key_value`);
//! evaluate.py (`coerce_def`, `coerce_to`).
//! Invariants: `given` is the one place that types an expression's value, whatever gives it;
//! a converted value has its target's declared type; a stated hole stays its
//! text; money is whole in its minor unit; a hole is built in the hole module.

use super::keys::literal_key;
use super::read::keyed;
use super::state::{invariant, num_stop, refuse, unit_stop};
use crate::base::{Load, Refusal, Run};
use crate::hole::Hole;
use crate::load::{beside_unit, figure_text};
use crate::model::{
    BindInfo, Class, Code, CodeKind, Domain, KeyVal, Lone, NameKind, Number, Pat, PeriodWord,
    Reality, Shown, Ty, Unit, Value, Window, currency_id, currency_unit, money_num, num_money,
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

/// What a number of a row is converted with beside its type: for a keyed unit, the key text its
/// pattern states for each bound variable (refcore's `convert_value`'s `env`, from `binds` and
/// `pattern`).
#[derive(Debug, Clone)]
pub(crate) struct ConvertFor {
    /// `(variable, key text)` for each key the row states; left empty unless the type's
    /// unit holds a `$var`.
    pub(crate) keys: Vec<(String, String)>,
}

impl ConvertFor {
    /// A value that no row of a declared item states by itself, with no keys: a record's field, a
    /// band row's end, an observed attribute, a pin, a reading. L §3.2, §7.1.
    pub(crate) fn unkeyed() -> ConvertFor {
        ConvertFor { keys: Vec::new() }
    }

    /// A row of a target of type `ty`, its keys stated by `pattern` at `binds` (refcore's
    /// `convert_value`'s `env`). L §3.2.
    pub(crate) fn row(ty: &Ty, binds: &[BindInfo], pattern: &[Pat]) -> ConvertFor {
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
        ConvertFor { keys }
    }
}

/// The value of row `what`, a reading's or an observed one's, as a runtime value of type `ty`:
/// the value, or a stated hole's text (refcore's `convert_value`). L §5.19, §5.8.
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
    what: &str,
) -> Result<Result<Value, String>, Stop> {
    match convert(m, value, ty, what, &ConvertFor::unkeyed())? {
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

/// Value `v`, which an expression gives to `what`, declared `ty`, as a value of that type: the
/// one place that types whatever gives an item its value, a def's rule or its `solve`, a pin,
/// an `as if`, a scenario's row, a band's argument or row, an attribute, and a record's field in
/// any of them. A row's literal is read by [`convert`], in the same types.
/// - At an `int` a whole number is that int, any other is `RUN-NOT-INT`.
/// - At a `num` or a `num %` a number of no unit is shown as the type shows it, a bare figure
///   of a `num %` is in per cent (1 is 1 %), and money is its number.
/// - At money a bare figure is that money and an int's 0 is its zero.
/// - At a key a word is the key it names, and a key past the index is `RUN-KEY`.
///
/// A hole, `none` and `never` stand, and an error bound is kept; a record nests as deep as its
/// type is written (refcore's `as_type`, and its checker's `_flexto`). L §5.11 (Whatever gives
/// an item its value gives a value of its type), §2.4 (Values), §3.2, §7.1, §7.3.
///
/// # Errors
///
/// `RUN-NOT-INT`; `RUN-KEY`; `RUN-DOMAIN` for a bare figure as a rate, a number stored as money
/// and money finer than its minor unit, each where load doesn't see it, as in a record's field
/// (L §8.4); a number error.
pub(crate) fn given(m: &Reality, (ty, what): (&Ty, &str), v: Value) -> Result<Value, Stop> {
    match (ty, v) {
        (_, v @ (Value::Hole(_) | Value::None | Value::Never)) => Ok(v),
        (Ty::Record(types), Value::Record(fields)) => {
            let mut out = Vec::with_capacity(fields.len());
            for (name, value) in fields {
                let value = match types.iter().find(|(field, _)| *field == name) {
                    Some((_, field_ty)) => given(m, (field_ty, what), value)?,
                    None => value,
                };
                out.push((name, value));
            }
            Ok(Value::Record(out))
        }
        (Ty::Key(index), Value::Word(word)) => word_key(m, index, word),
        // a name spelled like a thing some version enters: the index's key (L §2.5 Keys)
        (Ty::Key(index), Value::Key(KeyVal::Thing(name))) if m.kinds.get(index).is_none() => {
            word_key(m, index, name)
        }
        (Ty::Key(index), Value::Number(n)) => {
            super::keys::held_key(m, index, Value::Number(own_figure(n)))
        }
        (Ty::Key(index), v) => super::keys::held_key(m, index, v),
        (Ty::Num(..), Value::Money(money)) => {
            let q = money_num(m, &money).map_err(num_stop)?;
            let unit = currency_unit(m, money.currency()).map_err(num_stop)?;
            Ok(Value::Number(Number::plain(q, unit)))
        }
        (_, Value::Number(n)) => number_given(m, (ty, what), n),
        (_, v) => Ok(v),
    }
}

/// Number `n` given to `what`, declared `ty` ([`given`]'s numbers). L §5.11, §2.4, §3.2, §7.1.
fn number_given(m: &Reality, (ty, what): (&Ty, &str), n: Number) -> Result<Value, Stop> {
    // a figure an operation gives is a plain number, whatever it is given to; a lone one has its
    // declared type already (L §7.1)
    let n = own_figure(n);
    if let Ty::Int = ty {
        if n.q.is_integer() {
            return Ok(Value::Number(Number {
                class: Class::Int,
                ..n
            }));
        }
        let shown = Value::Number(n).text(m).map_err(num_stop)?;
        return Err(refuse(Run::NotInt, format!("{shown} is not an integer")));
    }
    if let Ty::Num(unit, lone) = ty {
        let n = n.unmoneyed();
        let class = match n.class {
            Class::Int => Class::Num(unit.clone(), lone.shown()),
            // a declared item prints in its declared type: a `num` given a `num %` prints
            // plain, a `num %` given a plain number with its `%` (L §2.4 Values)
            Class::Num(of, _) if of.is_one() && unit.is_one() => Class::Num(of, lone.shown()),
            class @ (Class::Num(..) | Class::Rate(_) | Class::Flex) => class,
        };
        return Ok(Value::Number(Number { class, ..n }));
    }
    if let Ty::Money(cur) = ty {
        if n.is_money() {
            return Ok(Value::Number(n));
        }
        if n.q.is_zero() && matches!(n.class, Class::Int) {
            let id = currency_id(m, cur).map_err(num_stop)?;
            return Ok(Value::Money(crate::num::Money::from_minor(0, id)));
        }
        let message = format!("a num stored as money in {what}");
        return Err(refuse(Run::Domain, message));
    }
    if let Ty::Rate = ty {
        if matches!(n.class, Class::Int) || matches!(&n.class, Class::Num(of, _) if of.is_one()) {
            return Err(refuse(
                Run::Domain,
                "a bare figure as a rate: a rate states its period (L §3.3)".to_owned(),
            ));
        }
        if matches!(n.class, Class::Num(..)) && n.unit().period_of().is_some() {
            // a figure with a period's unit is that rate, as a row's is (`10 %/year` is
            // 0.1 /year; L §3.3, pick P16)
            let class = Class::Rate(n.unit());
            return Ok(Value::Number(Number { class, ..n }));
        }
    }
    Ok(Value::Number(n))
}

/// A bare figure where no type gives it a unit, an int or a plain `num`; any other number as it
/// is. L §3.2 Inline figures.
fn own_figure(n: Number) -> Number {
    let class = match n.class {
        Class::Flex if n.q.is_integer() => Class::Int,
        Class::Flex => Class::Num(Unit::one(), Shown::Plain),
        class @ (Class::Int | Class::Num(..) | Class::Rate(_)) => class,
    };
    Number { class, ..n }
}

/// Key literal `word` as the key of index, kind or axis `id` it names; else the word as it
/// stands, which the position that reads it resolves (refcore's `assign`, its `keylit` arm).
/// L §2.5.
fn word_key(m: &Reality, id: &str, word: String) -> Result<Value, Stop> {
    let domain = if m.axes.contains(id) {
        Domain::Axis(id.to_owned())
    } else if m.kinds.get(id).is_some() {
        Domain::Kind(id.to_owned())
    } else {
        Domain::Index(id.to_owned())
    };
    let key = literal_key(m, &Lit::Name(word.clone()), &domain)?;
    Ok(key.map_or(Value::Word(word), |k| Value::of_key(&k)))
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
/// a field's only call, and `one_of` is no name of the language, §4.4); a stated hole is a hole
/// where the field is read (L §5.3; tally 2.3.2); a window or another expression stops "not
/// built" (refcore's `convert_value` on the field). L §3.1.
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
    if let FieldValue::Hole(text) = written {
        // the row's read names it (`named_fields`)
        return Ok(Value::Hole(Hole::asked(text, "")));
    }
    let lit =
        field_literal(written).ok_or(Stop::NotBuilt("a record field that is an expression"))?;
    convert_lit(m, &lit, ty, target, &ConvertFor::unkeyed())
}

/// Whose name a hole stated in a field of a row's record takes. L §5.3, §5.19.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FieldOf {
    /// The field's own, under the item the row states: `h.r`.
    Item,
    /// The observed row's.
    Row,
}

/// Value `v` of a row, each hole a field of its record states named by the field under
/// `figure`, or by `figure` itself for an observed row (refcore's `field_holes`; the row
/// reader builds no nested record). L §5.3 ("or a field of it"), §8.1 `HOLE-STATED`.
pub(crate) fn named_fields(v: Value, figure: &str, of: FieldOf) -> Value {
    let Value::Record(mut fields) = v else {
        return v;
    };
    for (name, value) in &mut fields {
        if let Value::Hole(stated) = value {
            let named = match of {
                FieldOf::Item => stated.asked_of(&format!("{figure}.{name}")),
                FieldOf::Row => stated.asked_of(figure),
            };
            *value = Value::Hole(named);
        }
    }
    Value::Record(fields)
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
            format!("{} terminates; write it as a decimal", figure_text(n)),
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
        Ty::Money(cur) => money_value(m, n, cur, written.as_ref(), ty),
        Ty::Num(unit, lone) => {
            let q = number_in(n, (unit, lone), written.as_ref(), of, ty)?;
            Ok(Value::Number(Number {
                q,
                class: Class::Num(unit.clone(), lone.shown()),
                bound: None,
            }))
        }
        Ty::Int => {
            if written.is_some() || !n.whole || n.fraction {
                return Err(unit_refusal(format!("{} is not an int", figure_text(n))));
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
                    figure_text(n)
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
        figure_text(n),
        ty.show()
    ))
}

/// `LOAD-UNIT <n> <unit> and <type> have different units`, the literal with its unit as
/// written (refcore's `_txt_node`, tally 2.1.6 issue #71).
fn different_units(n: &crate::syntax::Number, written: &Unit, ty: &Ty) -> Stop {
    unit_refusal(format!(
        "{} and {} have different units",
        beside_unit(n, &written.text()),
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
    ty: &Ty,
) -> Result<Value, Stop> {
    let q = match written {
        None => n.value.clone(),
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

/// A number literal's quantity in the type's unit, a lone figure as the type takes it, a keyed
/// unit taking the keys the row states (refcore's `convert_value`, its num arm). L §3.2, §7.1.
fn number_in(
    n: &crate::syntax::Number,
    (unit, lone): (&Unit, &Lone),
    written: Option<&(Unit, Num)>,
    of: &ConvertFor,
    ty: &Ty,
) -> Result<Num, Stop> {
    let Some((from, f)) = written else {
        return lone.quantity(&n.value).map_err(num_stop);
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
                figure_text(n),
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

    #[test]
    fn a_message_shows_a_percentage_with_its_sign() {
        // L §2.4 Values, §7.1: `%` is a scale, so `-5` for a written `-(5 %)` is another number
        // (ruling 85): in a message with units and in one with the figure alone
        let head = "model signs\n  tally 2\n  on 2026-06-30\n  start 2026-01-01\n  end \
                    2026-12-31\nsource s \"invented\"\nunit PLN: currency minor 0.01\nunit kg \
                    \"kilogram\"\ninput csh: money PLN\ninput cnt: int\ninput rt: rate\n";
        let tail = "version v\n  cite s\n  governs always\n  known 2026-01-01\n  csh = 10.00 PLN\n  \
                    cnt = 3\n  rt = 2 %/year\n";
        for (item, written, said) in [
            ("csh", "5 %", "5 % and money PLN have different units"),
            ("csh", "-(5 %)", "-5 % and money PLN have different units"),
            (
                "csh",
                "-(5 %/year)",
                "-5 %/year and money PLN have different units",
            ),
            ("csh", "5 %*kg", "5 %*kg and money PLN have different units"),
            ("csh", "5 kg*%", "5 %*kg and money PLN have different units"),
            ("csh", "5 kg", "5 kg and money PLN have different units"),
            ("cnt", "-(5 %)", "-5 % is not an int"),
            ("cnt", "5 kg", "5 is not an int"),
            ("rt", "-(5 %)", "a rate states its period: -5 %"),
        ] {
            let text = format!("{head}ask a: {item} with {item} = {written}\n{tail}");
            let given = vec![Given {
                path: "signs.tally".to_owned(),
                bytes: Some(text.into_bytes()),
            }];
            let answer = run(Files::new(given), &Request::new(Asks::Every)).expect("an answer");
            let want = format!("refused: LOAD-UNIT {said} (signs.tally:12)");
            let first = answer.lines().first().cloned();
            assert_eq!(first, Some(want), "{item} = {written}");
        }
    }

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

    /// A `num` given to a `num %`, a `num %` to a `num`, money to a `num PLN` and a lone figure
    /// to each, by every giver there is: a def's rule, a pin of an item and of a field, an
    /// `as if`, an attribute, a band's row, end and argument, a record's field in each of them.
    const GIVING: &str = r#"model giving
  tally 2
  on 2026-06-30
  start 2026-01-01
  end 2026-12-31

source s "invented"
unit PLN: currency minor 0.01
place world: outside lives 1900-01-01..
place a: accounts PLN lives 2026-01-01..
kind pay: transfers
  attr perc: num %
  attr dec: num
  attr share: num PLN

input yes: bool
input d0: date
input plain: num
input pct: num %
input m: money PLN
input mn: num PLN
input i: int
input rec: (r num %, n int)
input sums: (r num %, m money PLN)
input low: num %
input high: num %

band bp(x: num): num %
band bn(x: num): num
band br(x: num): (r num %, n int)
band ends(x: num %): int
band bare(x: num %): int

def of_plain: num % = plain
def of_pct: num = pct
def of_money: num PLN = m
def made: (r num %, n int) = (r: plain, n: i)
def ones: (r num %, n int) = (r: 1, n: i)

move m1: pay
  on d0
  leg cash from a to world amount m
  attr perc = plain
  attr dec = pct
  attr share = m

ask a_rule: of_plain, of_pct, of_money, round(of_plain, 1 %, half-up)
ask b_pin: pct, plain, mn with pct = plain, plain = pct, mn = m
ask b_pin_def: of_plain, of_pct with of_plain = i, of_pct = pct
ask b_pin_lone: pct, m, plain with pct = 20, m = 20, plain = 20
ask b_pin_if: pct, m with pct = if yes then 20 else plain, m = if yes then 20 else 1
ask c_as_if: pct as if {pct = plain}, plain as if {plain = pct}
ask d_attr: m1.perc, m1.dec, m1.share
ask e_band: bp(plain), bn(plain), br(plain), ends(1)
ask f_ends: ends(low), ends(high), bare(low), bare(high), bare(plain)
ask g_row: rec, rec.r, m * rec.r, sums
ask h_field: made, ones, made.r * m
ask i_pin: rec with rec = (r: 20, n: 1)
ask i_pin_of: rec with rec = (r: plain, n: i)
ask i_pin_if: sums with sums = (r: if yes then 20 else plain, m: if yes then 5 else 7)
ask i_pin_in: sums with sums = if yes then (r: 20, m: -5) else (r: 10, m: 7)
ask j_one: rec.r, sums.m with rec.r = 20, sums.m = 20
ask j_one_of: rec.r with rec.r = plain
ask k_stored: sums with sums = (r: 1, m: mn)

version v
  cite s
  governs always
  known 2026-01-01
  yes = true
  d0 = 2026-02-02
  plain = 0.05
  pct = 10
  m = 100.00 PLN
  mn = 7
  i = 3
  rec = (r: 10.4, n: 5)
  sums = (r: 1, m: 7)
  low = 49
  high = 50
  bp: (-inf, inf) = plain
  bn: (-inf, inf) = pct
  br: (-inf, inf) = (r: 20, n: 5)
  ends: (-inf, 50 %) = 1
  ends: [50 %, inf) = 2
  bare: (-inf, 50) = 1
  bare: [50, inf) = 2
"#;

    #[test]
    fn what_gives_an_item_its_value_gives_a_value_of_its_type() {
        // L §5.11, §2.4, §7.1 (tally 2.3.2, G2's review B1 and A1, rulings 35, 37 and 38): one
        // step types what every giver gives, so 0.05 is 5 % at a `num %`, 10 % is 0.1 at a
        // `num`, a lone 20 is 20 % or 20.00 PLN, and a record prints each field in its type
        let given = vec![Given {
            path: "giving.tally".to_owned(),
            bytes: Some(GIVING.as_bytes().to_vec()),
        }];
        let answer = run(Files::new(given), &Request::new(Asks::Every)).expect("an answer");
        let lines = answer.lines().iter().filter(|line| !line.starts_with("  "));
        let lines: Vec<&str> = lines.map(String::as_str).collect();
        assert_eq!(
            lines,
            [
                "a_rule: (5 %, 0.1, 100 PLN, 0.05)",
                "b_pin: (5 %, 0.1, 100 PLN)",
                "b_pin_def: (300 %, 0.1)",
                "b_pin_if: (20 %, 20.00 PLN)",
                "b_pin_lone: (20 %, 20.00 PLN, 20)",
                "c_as_if: (5 %, 0.1)",
                "d_attr: (5 %, 0.1, 100 PLN)",
                "e_band: (5 %, 0.1, (r: 20 %, n: 5), 1)",
                "f_ends: (1, 2, 1, 2, 1)",
                "g_row: ((r: 10.4 %, n: 5), 10.4 %, 10.4 PLN, (r: 1 %, m: 7.00 PLN))",
                "h_field: ((r: 5 %, n: 3), (r: 1 %, n: 3), 5 PLN)",
                "i_pin: (r: 20 %, n: 1)",
                "i_pin_if: (r: 20 %, m: 5.00 PLN)",
                "i_pin_in: (r: 20 %, m: -5.00 PLN)",
                "i_pin_of: (r: 5 %, n: 3)",
                "j_one: (20 %, 20.00 PLN)",
                "j_one_of: 5 %",
                "k_stored: refused: RUN-DOMAIN a num stored as money in sums"
            ],
            "each giver"
        );
    }

    /// A lone figure over a `num %/year`, and one over a unit whose scale is another, at each
    /// place a figure stands: a row, a record's field, a band's row, end and argument, a rule, a
    /// pin, an attribute, a `solve`'s bracket and step.
    const YEARLY: &str = r#"model yearly
  tally 2
  on 2026-06-30
  start 2026-01-01
  end 2026-12-31

source s "invented"
unit PLN: currency minor 0.01
place world: outside lives 1900-01-01..
place a: accounts PLN lives 2026-01-01..
kind pay: transfers
  attr rr: (r num %/year, n int)
  attr att: num %/year

input yes: bool
input d0: date
input m: money PLN
input g: num %/year
input low: num %/year
input tiny: num %^2
input rec: (r num %/year, n int)

band bk(x: num %/year): num %/year
band br(x: num): (r num %/year, n int)

def whole: num %/year = 1
def picked: num %/year = if yes then 1 else g
def made: (r num %/year, n int) = (r: 1, n: 1)

move m1: pay
  on d0
  leg cash from world to a amount m
  attr rr = (r: if yes then 1 else g, n: 1)
  attr att = 1

ask a_rows: g, tiny, rec, rec.r
ask b_rules: whole, picked, made
ask c_pin: g with g = 7
ask c_pin_if: g with g = if yes then 1 else g
ask c_field: rec.r with rec.r = 7
ask c_record: rec with rec = (r: 7, n: 1)
ask c_as_if: g as if {g = 7}
ask d_band: bk(g), bk(low), bk(1), br(0)
ask e_attr: m1.att, m1.rr
ask f_solve: solve g == low for g in [0, 10] to 1
ask f_solve_half: solve g == low for g in [0, 10] to 0.5
ask f_solve_unit: solve g == low for g in [0 %/year, 10 %/year] to 1 %/year
ask g_beside: 1 + g, if yes then 1 else g

version v
  cite s
  governs always
  known 2026-01-01
  yes = true
  d0 = 2026-02-02
  m = 100.00 PLN
  g = 5
  low = 4
  tiny = 5
  rec = (r: 5, n: 2)
  bk: (-inf, 5) = 1
  bk: [5, inf) = 2
  br: (-inf, inf) = (r: 5, n: 2)
"#;

    #[test]
    fn a_lone_figure_takes_the_scale_its_types_unit_brings() {
        // L §7.1, §3.2: in the declared unit wherever it stands, so 5 over a `num %/year` is
        // 5 %/year, as its row has it; beside one, 1 is the number 1
        let given = vec![Given {
            path: "yearly.tally".to_owned(),
            bytes: Some(YEARLY.as_bytes().to_vec()),
        }];
        let answer = run(Files::new(given), &Request::new(Asks::Every)).expect("an answer");
        let lines = answer.lines().iter().filter(|line| !line.starts_with("  "));
        let lines: Vec<&str> = lines.map(String::as_str).collect();
        assert_eq!(
            lines,
            [
                "a_rows: (0.05 1/year, 0.0005, (r: 0.05 1/year, n: 2), 0.05 1/year)",
                "b_rules: (0.01 1/year, 0.01 1/year, (r: 0.01 1/year, n: 1))",
                "c_as_if: 0.07 1/year",
                "c_field: 0.07 1/year",
                "c_pin: 0.07 1/year",
                "c_pin_if: 0.01 1/year",
                "c_record: (r: 0.07 1/year, n: 1)",
                "d_band: (0.02 1/year, 0.01 1/year, 0.01 1/year, (r: 0.05 1/year, n: 2))",
                "e_attr: (0.01 1/year, (r: 0.01 1/year, n: 1))",
                "f_solve: 0.04 1/year",
                "f_solve_half: 0.04 1/year",
                "f_solve_unit: 0.04 1/year",
                "g_beside: (1.05 1/year, 1 1/year)"
            ],
            "each place"
        );
    }

    /// A row's record and an observed row's, each with a field stated as a hole.
    const FIELD_HOLES: &str = r#"model field_holes
  tally 2
  on 2026-06-30
  start 2026-01-01
  end 2026-12-31

source s "invented"
unit PLN: currency minor 0.01
index ks = 1..2
place konto: accounts PLN lives 2026-01-01..
place work: accounts PLN lives 2026-01-01..
kind pays: event certain
  leg cash: PLN
  attr rr: (r num %, n int)

input h: (r num %, n int)
input per[k in ks]: (r num %, n int)
input bank: observed
input yy: year
def d: (r num %, n int) = h
def seen_r: num % = sum(e.rr.r for e in pays over yy)
def seen_n: int = sum(e.rr.n for e in pays over yy)

ask a: h.r, h.n
ask b: h
ask c: d.r, d
ask ff: per[2].r, per[2].n
ask fg: explain h
ask g: seen_r, seen_n

version v
  cite s
  governs always
  known 2026-01-01
  yy = 2026
  h = (r: ?"what", n: 1)
  per[*] = (r: ?"which", n: 2)
  bank[r1] = (on: 2026-02-03, kind: pays, leg cash from konto to work amount 2.00 PLN, rr: (r: ?"seen", n: 4))
"#;

    #[test]
    fn a_records_field_stated_as_a_hole_is_a_hole_where_it_is_read() {
        // L §5.3 ("or a field of it"; tally 2.3.2): the field's question names it, `h.r`, an
        // observed row's the row; the other fields are read as ever
        let given = vec![Given {
            path: "holes.tally".to_owned(),
            bytes: Some(FIELD_HOLES.as_bytes().to_vec()),
        }];
        let answer = run(Files::new(given), &Request::new(Asks::Every)).expect("an answer");
        let kept = |line: &&String| {
            !line.starts_with("  cut")
                && !line.starts_with("   ")
                && !line.starts_with("  unfulfilled")
                && !line.starts_with("warning")
        };
        assert_eq!(
            answer.lines().iter().filter(kept).collect::<Vec<_>>(),
            [
                "a: (?\"what\" (h.r), 1)",
                "b: (r: ?\"what\" (h.r), n: 1)",
                "c: (?\"what\" (h.r), (r: ?\"what\" (h.r), n: 1))",
                "ff: (?\"which\" (per[2].r), 2)",
                "fg: (r: ?\"what\" (h.r), n: 1)",
                "  [1] row v:h = (r: ?\"what\" (h.r), n: 1)",
                "g: (?\"seen\" (bank[r1]), 4)",
            ],
            "each field's own"
        );
    }

    /// An observed row whose record states one of its two fields.
    const LACKS: &str = r#"model lacks
  tally 2
  on 2026-06-30
  start 2026-01-01
  end 2026-12-31

source s "invented"
unit PLN: currency minor 0.01

kind pays: event certain
  leg cash: PLN
  attr rr: (r num, n int)

place konto: accounts PLN lives 2026-01-01..
place work: accounts PLN lives 2026-01-01..

input bank: observed

version v
  cite s
  governs always
  known 2026-01-01
  bank[r1] = (on: 2026-02-03, kind: pays, leg cash from konto to work amount 2.00 PLN, rr: (r: 10.4))

ask a: sum(e.rr.n for e in pays over 2026)
"#;

    #[test]
    fn an_observed_rows_record_that_lacks_a_field_is_named_by_its_row() {
        // L §3.1 records, §5.19: the row names the value, as an input's row does
        let given = vec![Given {
            path: "lacks.tally".to_owned(),
            bytes: Some(LACKS.as_bytes().to_vec()),
        }];
        let answer = run(Files::new(given), &Request::new(Asks::Every)).expect("an answer");
        assert_eq!(
            answer.lines(),
            ["refused: LOAD-FIELD bank[r1] lacks field n (lacks.tally:23)"],
            "the row by its key"
        );
    }
}
