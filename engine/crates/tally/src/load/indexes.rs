//! Load's indexes: the built-in period indexes over the run, written lists and ranges, and open indexes' keys.
//! Spec: L §4.1 (indexes: lists, integer and period ranges with `by` and `from`, open indexes,
//! the built-in `days`, `months`, `years`, `bank_account`), §5.6 (keys and their order), §7.6
//! (a range's keys, digits and days inside Tally's capacity).
//! Twin: engine/tools/refcore/loader.py (`build_indexes`, `build_range`, `prescan_open_keys`).
//! Invariants: a range's keys are in its order and each period is `by` long; a built-in period
//! index holds the periods that meet the run [S, E]; an open index's keys are in text order.

use core::cmp::Ordering;
use std::collections::BTreeSet;

use super::check::invariant;
use super::keys::{KeyLit, int_of, key_source_text, lit_text};
use super::steps::{Loader, num_stop, refuse};
use crate::base::{Code, Load};
use crate::model::{Domain, IndexForm as Form, IndexInfo, KeyVal, NameKind};
use crate::num::Num;
use crate::syntax::{IndexForm, IndexFrom, ItemForm, Lit, Row, Section, Stop};
use crate::time::{Day, Period, PeriodKind, Step};

/// A range's written ends, step and anchor.
struct Range {
    /// The index's id.
    id: String,
    /// The period word.
    period: Option<String>,
    /// The first key.
    lo: Lit,
    /// The last key.
    hi: Lit,
    /// `by n`, 1 if unwritten.
    by: Num,
    /// `from …`.
    from: Option<IndexFrom>,
    /// The file it is in.
    file: String,
    /// Its line.
    line: u32,
}

impl Loader {
    /// The built-in indexes, then each `index` section (refcore's `build_indexes`). L §4.1.
    pub(super) fn build_indexes(&mut self) -> Result<(), Stop> {
        let not_built = Stop::NotBuilt("a run past the end of time");
        let mut days = IndexInfo::new("days", Form::Builtin);
        days.period = Some(PeriodKind::Day);
        let mut day = Some(self.m.start);
        let mut day_list = Vec::new();
        while let Some(d) = day.filter(|x| *x <= self.m.end) {
            day_list.push(KeyVal::Day(d));
            day = d.next();
        }
        days.set_keys(day_list);
        let mut months = IndexInfo::new("months", Form::Builtin);
        months.period = Some(PeriodKind::Month);
        let mut years = IndexInfo::new("years", Form::Builtin);
        years.period = Some(PeriodKind::Year);
        for (index, first) in [
            (&mut months, Period::month_of(self.m.start)),
            (&mut years, Period::year_of(self.m.start)),
        ] {
            let mut period = first.ok_or(not_built.clone())?;
            let mut periods = vec![KeyVal::Period(period)];
            while period.end() <= self.m.end {
                period = period.shift(1).ok_or(not_built.clone())?;
                periods.push(KeyVal::Period(period));
            }
            index.set_keys(periods);
        }
        for index in [
            days,
            months,
            years,
            IndexInfo::new("bank_account", Form::Open),
        ] {
            let id = index.id.clone();
            self.m.indexes.push(&mut self.m.symbols, &id, index)?;
        }
        for (file, section) in &self.sections {
            let Section::Index(decl) = section else {
                continue;
            };
            let mut index = match &decl.form {
                IndexForm::Open => IndexInfo::new(&decl.id, Form::Open),
                IndexForm::List(keys) => list_index(&decl.id, keys, file, decl.line)?,
                IndexForm::Range {
                    period,
                    lo,
                    hi,
                    by,
                    from,
                } => {
                    let by = by.clone().unwrap_or_else(|| Num::int(1));
                    if by.compare(&Num::int(1)).map_err(num_stop)? == Ordering::Less {
                        let message = format!(
                            "index {}: by {} is not a positive step",
                            decl.id,
                            by.integer_text()
                                .ok_or(Stop::NotBuilt("a by that isn't whole"))?
                        );
                        return Err(refuse(Load::Domain, message, file, decl.line));
                    }
                    build_range(&Range {
                        id: decl.id.clone(),
                        period: period.clone(),
                        lo: lo.clone(),
                        hi: hi.as_ref().clone(),
                        by,
                        from: from.clone(),
                        file: file.clone(),
                        line: decl.line,
                    })?
                }
            };
            index.assumed.clone_from(&decl.assumed);
            index.v.clone_from(&decl.v);
            index.line = Some(decl.line);
            index.anchored = matches!(&decl.form, IndexForm::Range { from: Some(_), .. });
            self.m.indexes.push(&mut self.m.symbols, &decl.id, index)?;
        }
        Ok(())
    }

    /// The keys of open indexes the rows of inputs keyed by them bring, before places keyed by
    /// such an index are built (refcore's `prescan_open_keys`). L §4.1.
    ///
    /// # Errors
    ///
    /// `ENGINE-INVARIANT`, or a depth stop, that a row's key meets; a key's own refusal waits
    /// for its row.
    pub(super) fn prescan_open_keys(&mut self) -> Result<(), Stop> {
        if !self
            .m
            .indexes
            .entries()
            .any(|(_, ix)| ix.form == Form::Open)
        {
            return Ok(());
        }
        let sections = core::mem::take(&mut self.sections);
        let met = self.prescan_sections(&sections);
        self.sections = sections;
        met
    }

    /// The versions' rows of `sections`, each prescanned in turn.
    fn prescan_sections(&mut self, sections: &[(String, Section)]) -> Result<(), Stop> {
        for (file, section) in sections {
            let Section::Version(version) = section else {
                continue;
            };
            for item in &version.items {
                if let ItemForm::Row(row) = &item.form {
                    self.prescan_row(&version.id, row, file, item.line)?;
                }
            }
        }
        Ok(())
    }

    /// The open keys one row of an input brings; a key refused here, or not built, is met
    /// again at its row (refcore's `pass`), so the row's other keys wait for it; an invariant
    /// or a depth stop is no such refusal and stops load (R-66).
    fn prescan_row(&mut self, vid: &str, row: &Row, file: &str, line: u32) -> Result<(), Stop> {
        if row.given || row.qual.is_some() {
            return Ok(());
        }
        let Some(keys) = &row.keys else {
            return Ok(());
        };
        if self.m.names.kind(&row.target) != Some(NameKind::Input) {
            return Ok(());
        }
        let Some(input) = self.m.inputs.get(&row.target).filter(|i| !i.observed) else {
            return Ok(());
        };
        let binds = input.binds.clone();
        for (key, bind) in keys.iter().zip(&binds) {
            let Domain::Index(id) = &bind.domain else {
                continue;
            };
            let open = self
                .m
                .indexes
                .get(id)
                .is_some_and(|ix| ix.form == Form::Open);
            let Some(written) = KeyLit::of_row_key(key).filter(|_| open) else {
                continue;
            };
            match self.pattern_key(&written, bind, Some(vid), file, line) {
                Ok(_) => {}
                Err(Stop::Refused(r)) if r.code() == Code::EngineInvariant => {
                    return Err(Stop::Refused(r));
                }
                Err(stop @ (Stop::Fault(_) | Stop::Deep)) => return Err(stop),
                Err(Stop::Refused(_) | Stop::NotBuilt(_)) => break,
            }
        }
        Ok(())
    }
}

/// A list index's keys, each named once, at most 1 000 000 of them (refcore's
/// `build_indexes`, its list arm and `KEY_LIMIT`). L §4.1, §7.6 item 2.
fn list_index(id: &str, keys: &[Lit], file: &str, line: u32) -> Result<IndexInfo, Stop> {
    let mut list = IndexInfo::new(id, Form::List);
    let mut seen = BTreeSet::new();
    let mut values = Vec::with_capacity(keys.len());
    for key in keys {
        let text = key_source_text(key, file, line)?;
        if !seen.insert(text.clone()) {
            return Err(refuse(
                Load::Dup,
                format!("a key entered twice: {text}"),
                file,
                line,
            ));
        }
        let value = KeyVal::Key {
            index: id.to_owned(),
            name: text.clone(),
        };
        list.texts.push((text, value.clone()));
        values.push(value);
    }
    list.set_keys(values);
    if list.keys().len() > 1_000_000 {
        let message = format!("index {id} holds more than 1 000 000 keys");
        return Err(refuse(Load::Limit, message, file, line));
    }
    Ok(list)
}

/// A range's keys: integers, or periods of a word, `by` long, anchored by `from` (refcore's
/// `build_range`). L §4.1.
fn build_range(range: &Range) -> Result<IndexInfo, Stop> {
    let (lo, hi) = (&range.lo, &range.hi);
    let word = if let Some(word) = range.period.as_deref() {
        word
    } else {
        if whole(lo).is_none() || whole(hi).is_none() {
            return Err(range.cannot("a range without a period word is of integers"));
        }
        if is_year(lo) && is_year(hi) {
            return Err(refuse(
                Load::Ambig,
                format!(
                    "{}..{} reads as a year and as an integer here",
                    lit_text(lo),
                    lit_text(hi)
                ),
                &range.file,
                range.line,
            ));
        }
        "int"
    };
    let mut index = IndexInfo::new(&range.id, Form::Range);
    match word {
        "int" => {
            let (Some(a), Some(b)) = (whole(lo), whole(hi)) else {
                return Err(range.cannot("an integer range"));
            };
            if range.from.is_some() {
                return Err(range.cannot("from on an integer range"));
            }
            for n in [a, b, &range.by] {
                range.digits(n)?;
            }
            let (Some(a), Some(b), by) = (a.to_i64(), b.to_i64(), range.step()?) else {
                return Err(range.cannot("an integer range"));
            };
            if a > b {
                return Err(out_of_order(
                    range,
                    &format!("range {a}..{b} is out of order"),
                ));
            }
            range.count(b.checked_sub(a).and_then(|d| d.checked_div_euclid(by)))?;
            index.is_int = true;
            let mut at = a;
            let mut ints = Vec::new();
            while at <= b {
                ints.push(KeyVal::Int(at));
                at = at
                    .checked_add(by)
                    .ok_or(Stop::NotBuilt("a range past i64"))?;
            }
            index.set_keys(ints);
        }
        "year" => {
            range.digits(&range.by)?;
            index.period = Some(PeriodKind::Year);
            index.set_keys(year_keys(range)?);
        }
        "month" => {
            range.digits(&range.by)?;
            index.period = Some(PeriodKind::Month);
            index.set_keys(month_keys(range)?);
        }
        "day" => {
            range.digits(&range.by)?;
            index.period = Some(PeriodKind::Day);
            index.set_keys(day_keys(range)?);
        }
        _ => {
            return Err(invariant(
                "unreachable: the parser reads a range's word as int, year, month or day only"
                    .to_owned(),
            ));
        }
    }
    Ok(index)
}

/// `LOAD-KEY` for a range whose ends are out of order.
fn out_of_order(range: &Range, message: &str) -> Stop {
    refuse(Load::Key, message.to_owned(), &range.file, range.line)
}

impl Range {
    /// `LOAD-PARSE cannot parse: <what>` at the range's line.
    fn cannot(&self, what: &str) -> Stop {
        refuse(
            Load::Parse,
            format!("cannot parse: {what}"),
            &self.file,
            self.line,
        )
    }

    /// `LOAD-LIMIT index <x>: a day passes 9999-12-31` at the range's line (refcore's
    /// `past_days` met building its keys). L §7.6 item 1, §8.3 item 5.
    fn past_days(&self) -> Stop {
        let message = format!("index {}: a day passes 9999-12-31", self.id);
        refuse(Load::Limit, message, &self.file, self.line)
    }

    /// `LOAD-LIMIT <n> has more than 18 digits` for an integer that names keys (refcore's
    /// `digits_limit`). L §7.6 item 3.
    fn digits(&self, n: &Num) -> Result<(), Stop> {
        let Some(text) = n
            .integer_text()
            .filter(|t| t.trim_start_matches('-').len() > 18)
        else {
            return Ok(());
        };
        let message = format!("{text} has more than 18 digits");
        Err(refuse(Load::Limit, message, &self.file, self.line))
    }

    /// `LOAD-LIMIT index <x> holds more than 1 000 000 keys` for a range of `steps` steps
    /// after its first key, none past the integers (refcore's `count_limit`). L §7.6 item 2.
    fn count(&self, steps: Option<i64>) -> Result<(), Stop> {
        if steps.is_some_and(|n| n < 1_000_000) {
            return Ok(());
        }
        let message = format!("index {} holds more than 1 000 000 keys", self.id);
        Err(refuse(Load::Limit, message, &self.file, self.line))
    }

    /// `by n` as a step: at most 18 digits, so an `i64`. L §4.1 `by n`, §7.6 item 3.
    fn step(&self) -> Result<i64, Stop> {
        self.by
            .to_i64()
            .ok_or_else(|| self.cannot("a range's step"))
    }
}

/// A whole number of no unit, as written. L §4.1.
fn whole(lit: &Lit) -> Option<&Num> {
    match lit {
        Lit::Num(n) if n.whole && n.unit.is_none() => Some(&n.value),
        Lit::Num(_)
        | Lit::Day(_)
        | Lit::Month(..)
        | Lit::Quarter(..)
        | Lit::MonthDay(..)
        | Lit::Key(_)
        | Lit::Name(_)
        | Lit::Cur(_)
        | Lit::Bool(_)
        | Lit::Nominal(_)
        | Lit::Inf { .. } => None,
    }
}

/// A four-digit whole number with no unit.
fn is_year(lit: &Lit) -> bool {
    let Lit::Num(n) = lit else {
        return false;
    };
    n.whole && n.unit.is_none() && n.four
}

/// The years of a year range, each `by` years long, from a month-day.
fn year_keys(range: &Range) -> Result<Vec<KeyVal>, Stop> {
    let years =
        (is_year(&range.lo) && is_year(&range.hi)).then(|| (int_of(&range.lo), int_of(&range.hi)));
    let Some((Some(a), Some(b))) = years else {
        return Err(range.cannot("a year range"));
    };
    if a > b {
        return Err(out_of_order(
            range,
            &format!("range {a}..{b} is out of order"),
        ));
    }
    let (month, day) = match &range.from {
        None => (1, 1),
        Some(IndexFrom::MonthDay(month, day)) => {
            if Day::from_ymd(2001, *month, *day).is_none() {
                return Err(range.cannot(&format!(
                    "{month:02}-{day:02} is not a month-day every year has"
                )));
            }
            (*month, *day)
        }
        Some(IndexFrom::Day(_)) => {
            return Err(range.cannot("a year range is anchored by a month-day"));
        }
    };
    let by = range.step()?;
    let months = by.checked_mul(12).ok_or_else(|| range.past_days())?;
    let mut keys = Vec::new();
    let mut year = a;
    while year <= b {
        let start = ymd(year, month, day)?;
        let end = start.end_months(months).ok_or_else(|| range.past_days())?;
        keys.push(KeyVal::Period(period_of(
            PeriodKind::Year,
            (start, end),
            Step::Months(u32::try_from(months).map_err(|_| range.past_days())?),
        )?));
        year = year.checked_add(by).ok_or_else(|| range.past_days())?;
    }
    Ok(keys)
}

/// The period of a range's key, from its start to the first day after it. L §4.1.
fn period_of(kind: PeriodKind, (start, end): (Day, Day), step: Step) -> Result<Period, Stop> {
    Period::new(kind, start, end, step).ok_or_else(|| {
        invariant(
            "unreachable: a range's step below 1 is refused (LOAD-DOMAIN), so each key ends \
             after its start"
                .to_owned(),
        )
    })
}

/// The months of a month range, each `by` months long, from a day of the month.
fn month_keys(range: &Range) -> Result<Vec<KeyVal>, Stop> {
    let (Lit::Month(y0, m0), Lit::Month(y1, m1)) = (&range.lo, &range.hi) else {
        return Err(range.cannot("a month range"));
    };
    let day = match &range.from {
        None => 1,
        Some(IndexFrom::Day(n)) => n
            .to_i64()
            .filter(|d| (1..=28).contains(d))
            .and_then(|d| u8::try_from(d).ok())
            .ok_or_else(|| range.cannot("a month range is anchored by a day 1-28"))?,
        Some(IndexFrom::MonthDay(..)) => {
            return Err(range.cannot("a month range is anchored by a day 1-28"));
        }
    };
    if (y0, m0) > (y1, m1) {
        return Err(out_of_order(range, "range out of order"));
    }
    let by = range.step()?;
    let between = i64::from(*y1)
        .checked_sub(i64::from(*y0))
        .and_then(|y| y.checked_mul(12)?.checked_add(i64::from(*m1)))
        .and_then(|n| n.checked_sub(i64::from(*m0))?.checked_div_euclid(by));
    range.count(between)?;
    let last = Day::from_ymd(*y1, *m1, day).ok_or(Stop::NotBuilt("a month past 9999"))?;
    let mut keys = Vec::new();
    let mut start = Day::from_ymd(*y0, *m0, day).ok_or(Stop::NotBuilt("a month past 9999"))?;
    while start <= last {
        let end = start.end_months(by).ok_or_else(|| range.past_days())?;
        let step = Step::Months(u32::try_from(by).map_err(|_| range.past_days())?);
        keys.push(KeyVal::Period(period_of(
            PeriodKind::Month,
            (start, end),
            step,
        )?));
        start = end;
    }
    Ok(keys)
}

/// The days of a day range: days, or periods `by` days long.
fn day_keys(range: &Range) -> Result<Vec<KeyVal>, Stop> {
    let (Lit::Day(first), Lit::Day(last)) = (&range.lo, &range.hi) else {
        return Err(range.cannot("a day range"));
    };
    if range.from.is_some() {
        return Err(range.cannot("from on a day range"));
    }
    if first > last {
        return Err(out_of_order(range, "range out of order"));
    }
    let by = range.step()?;
    range.count(first.days_to(*last).and_then(|n| n.checked_div_euclid(by)))?;
    let mut keys = Vec::new();
    let mut day = *first;
    while day <= *last {
        let next = day.end_days(by).ok_or_else(|| range.past_days())?;
        if by == 1 {
            keys.push(KeyVal::Day(day));
        } else {
            let step = Step::Days(u32::try_from(by).map_err(|_| range.past_days())?);
            keys.push(KeyVal::Period(period_of(
                PeriodKind::Day,
                (day, next),
                step,
            )?));
        }
        day = next;
    }
    Ok(keys)
}

/// A day from an integer year, a month and a day.
fn ymd(year: i64, month: u8, day: u8) -> Result<Day, Stop> {
    u16::try_from(year)
        .ok()
        .and_then(|y| Day::from_ymd(y, month, day))
        .ok_or(Stop::NotBuilt("a year past 9999"))
}
