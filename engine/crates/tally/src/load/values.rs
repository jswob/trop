//! Load's check of every row's value: each is converted to its target's type before any ask, as refcore converts it.
//! Spec: L §5.8 (a row's value has its input's type), §3.1 (values of each type), §3.2 (units,
//! a keyed unit, money in its minor unit), §2.1 and §7.1 (literals: `a/b` only where it
//! doesn't terminate), §4.6 (a reading's value, in its place's unit); E §3.1 step 4.
//! Twin: engine/tools/refcore/loader.py (`check_rows`, its conversion of each row and its
//! call of `check_overlap`, and `place_value`).
//! Invariants: the rows are checked in refcore's order (inputs, the built-ins first, then
//! defs' givens, each in the order its rows were built); the conversion is the runtime's own
//! (`eval::convert`), so load refuses what a read would; a form whose value the runtime
//! doesn't build yet is left to the read, never guessed.

use super::overlap::{Stated, check_overlap};
use super::steps::Loader;
use super::texts::figure_text;
use crate::base::{Code, Load, Place as At, Refusal};
use crate::eval::{ConvertFor, Converted, convert};
use crate::model::{KeyVal, Lone, Pat, Row, Ty, Unit, Value};
use crate::syntax::{Lit, Section, Stop, Value as Written};
use std::collections::BTreeMap;

impl Loader {
    /// Each row's value converted to its target's type: inputs' rows, a balance reading by its
    /// place's unit, then defs' givens; an observed input's rows are its observations', and a
    /// distribution's row is an expression the checker types (refcore's `check_rows`, its
    /// conversion). L §5.8, §4.6.
    ///
    /// # Errors
    ///
    /// The value's refusal, at its row's line: `LOAD-UNIT`, `LOAD-PRECISION`, `LOAD-FIELD`,
    /// `LOAD-DOMAIN`, `LOAD-PARSE`, `LOAD-KEY` (a reading that states no place).
    pub(super) fn check_rows(&self) -> Result<(), Stop> {
        let files = self.version_files();
        for (id, input) in self.m.inputs.entries() {
            if input.observed {
                continue;
            }
            let balance = input.builtin && (id == "opening" || id == "stated");
            let mut stated = Vec::new();
            for row in &input.rows {
                let file = row_file(&files, row)?;
                let checked = if balance {
                    self.place_value(id, row)
                } else if matches!(row.value, Written::Expr(_)) {
                    self.scenario_row(row).map(|()| stated_of(&row.value))
                } else if let Some(ty) = input.ty.as_ref().filter(|t| !matches!(t, Ty::Dist(_))) {
                    let of = ConvertFor::row(ty, &input.binds, &row.pattern);
                    converted(self, &row.value, ty, id, &of).map(|()| stated_of(&row.value))
                } else {
                    Ok(stated_of(&row.value))
                };
                stated.push(checked.map_err(|stop| at_row(stop, &file, row.line))?);
            }
            let by_unit = input.builtin.then_some(stated.as_slice());
            check_overlap(&self.m, id, &input.binds, &input.rows, by_unit)?;
            if balance {
                // refcore skips an input with no total row; the spec wins (#75): stated parts
                // with no total are refused at load whatever the totals (L §5.19).
                self.check_part_rows(id, input, &files)?;
            }
        }
        for (id, def) in self.m.defs.entries() {
            for row in &def.givens {
                let file = row_file(&files, row)?;
                let checked = if matches!(row.value, Written::Expr(_)) {
                    self.scenario_row(row)
                } else if matches!(def.ty, Ty::Dist(_)) {
                    Ok(())
                } else {
                    let of = ConvertFor::row(&def.ty, &def.binds, &row.pattern);
                    converted(self, &row.value, &def.ty, id, &of)
                };
                checked.map_err(|stop| at_row(stop, &file, row.line))?;
            }
            check_overlap(&self.m, id, &def.binds, &def.givens, None)?;
        }
        self.check_mv_refs()
    }

    /// An expression row: only in a scenario's version, the checker types it (refcore's
    /// `check_rows`, its `rowexpr` arm). L §2.3 row, §6.4.
    fn scenario_row(&self, row: &Row) -> Result<(), Stop> {
        if self.m.scenarios.of(&row.version).is_none() {
            return Err(Stop::Refused(Refusal::new(
                Code::Load(Load::Scenario),
                "an expression row outside a scenario".to_owned(),
            )));
        }
        Ok(())
    }

    /// A balance reading's value: a quantity in its place's unit, which its rows are grouped
    /// by; a place of unit `any` takes none (refcore's `place_value`). L §4.6, §5.10, §5.19.
    fn place_value(&self, input: &str, row: &Row) -> Result<Stated, Stop> {
        self.place_reading(input, row).map(|(stated, _)| stated)
    }

    /// A balance reading's value as [`Loader::place_value`] groups it, with the value load
    /// converts it to; none for a hole or a form the runtime doesn't build yet (refcore's
    /// `place_value`, its `r.val`). L §4.6, §5.19.
    pub(super) fn place_reading(
        &self,
        input: &str,
        row: &Row,
    ) -> Result<(Stated, Option<Value>), Stop> {
        let Some(Pat::Key(KeyVal::Thing(place))) = row.pattern.first() else {
            return Err(load_refusal(
                Load::Key,
                format!("a row of {input} states its place"),
            ));
        };
        let place_unit = self
            .m
            .things
            .get(place)
            .and_then(|thing| self.m.place_unit(thing));
        // a place of unit `any`, the world beyond the model, takes no balance reading (L §5.10,
        // §8.3; tally 2.2, S-1)
        if place_unit.as_deref() == Some("any") {
            return Err(load_refusal(
                Load::Unit,
                format!("{input}[{place}]: a place of unit any takes no balance reading"),
            ));
        }
        let number = match &row.value {
            Written::Hole(_) => return Ok((Stated::Hole, None)),
            Written::None => return Ok((Stated::Nothing, Some(Value::None))),
            Written::Lit(Lit::Num(number)) => number,
            Written::Never
            | Written::Str(_)
            | Written::Record(_)
            | Written::List(_)
            | Written::Calendar(_)
            | Written::Window(..)
            | Written::Lit(_)
            | Written::Dist(_)
            | Written::Expr(_) => {
                return Err(load_refusal(
                    Load::Unit,
                    format!("a value of the wrong type for {input}[{place}]"),
                ));
            }
        };
        let unit = match place_unit {
            Some(unit) => unit,
            None => row_unit(input, place, number)?,
        };
        let ty = if self.m.currencies.contains_key(&unit) {
            Ty::Money(unit.clone())
        } else {
            let one = Unit::make(vec![(unit.clone(), 1)]).map_err(super::steps::num_stop)?;
            Ty::Num(one, Lone::Plain)
        };
        let value = converted_value(self, &row.value, &ty, input, &ConvertFor::unkeyed())?;
        Ok((Stated::Unit(unit), value))
    }

    /// The file each version's section stands in, by the version's id.
    fn version_files(&self) -> BTreeMap<String, String> {
        let mut files = BTreeMap::new();
        for (file, section) in &self.sections {
            if let Section::Version(version) = section {
                files.insert(version.id.clone(), file.clone());
            }
        }
        files
    }
}

/// The unit a reading's row states where its place has none (refcore's `place_value`, its
/// `pu is None` branch). L §4.6.
fn row_unit(input: &str, place: &str, number: &crate::syntax::Number) -> Result<String, Stop> {
    let Some(written) = &number.unit else {
        return Err(load_refusal(
            Load::Unit,
            format!("{input}[{place}] holds any unit; its row states the unit"),
        ));
    };
    let terms = written
        .terms
        .iter()
        .map(|t| (t.base.clone(), t.power.clone()))
        .collect();
    let (unit, _) = Unit::from_syntax(terms).map_err(super::steps::unit_num_stop)?;
    match unit.terms() {
        [(base, 1)] => Ok(base.clone()),
        _ => Err(load_refusal(
            Load::Unit,
            format!("{} is not a unit of a place", figure_text(number)),
        )),
    }
}

/// What a row's value groups by for the replacement rule: `none`, or nothing of its own.
fn stated_of(value: &Written) -> Stated {
    if *value == Written::None {
        Stated::Nothing
    } else {
        Stated::Hole
    }
}

/// A row's value converted, or left to the read where the runtime doesn't build its form.
fn converted(
    loader: &Loader,
    value: &Written,
    ty: &Ty,
    target: &str,
    of: &ConvertFor,
) -> Result<(), Stop> {
    match convert(&loader.m, value, ty, target, of) {
        Ok(_) | Err(Stop::NotBuilt(_)) => Ok(()),
        Err(stop @ (Stop::Refused(_) | Stop::Fault(_) | Stop::Deep)) => Err(stop),
    }
}

/// A row's value converted, as [`converted`] checks it; none for a hole or a form the runtime
/// doesn't build yet.
fn converted_value(
    loader: &Loader,
    value: &Written,
    ty: &Ty,
    target: &str,
    of: &ConvertFor,
) -> Result<Option<Value>, Stop> {
    match convert(&loader.m, value, ty, target, of) {
        Ok(Converted::Value(v)) => Ok(Some(v)),
        Ok(Converted::Hole(_)) | Err(Stop::NotBuilt(_)) => Ok(None),
        Err(stop @ (Stop::Refused(_) | Stop::Fault(_) | Stop::Deep)) => Err(stop),
    }
}

/// The file of a row's version, which load built from a section of it.
pub(super) fn row_file(files: &BTreeMap<String, String>, row: &Row) -> Result<String, Stop> {
    files.get(&row.version).cloned().ok_or_else(|| {
        Stop::Refused(Refusal::new(
            Code::EngineInvariant,
            "a row of a version with no section".to_owned(),
        ))
    })
}

/// A refusal met converting a row, put at the row's line when it names no place of its own.
pub(super) fn at_row(stop: Stop, file: &str, line: u32) -> Stop {
    match stop {
        Stop::Refused(refusal) => Stop::Refused(refusal.placed(At::Line(file.to_owned(), line))),
        other @ (Stop::NotBuilt(_) | Stop::Fault(_) | Stop::Deep) => other,
    }
}

/// A load refusal with no place yet.
fn load_refusal(code: Load, message: String) -> Stop {
    Stop::Refused(Refusal::new(Code::Load(code), message))
}
