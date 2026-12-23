//! A read's keys: each key written or computed made a key of its position's index, kind, axis, list or range, and checked against what the cut and the world see.
//! Spec: L §2.5 (keys by position, key literals, a stepped range's keys), §4.2 (keys as
//! values), §4.6 (a day or a period read at a period key), §5.5 (an axis's option), §5.7 and
//! §5.11 (a movement as the key of an event kind), §6.4 (keys a world sees), §7.6 item 3 (a
//! key offset's 18 digits), §8.1 (a read whose key is a hole carries the key's questions
//! only; a window as a key is `HOLE-IMPRECISE … for a key`, tally 2.1.8 R13, but for a
//! period's key that holds the whole window, §4.4, §4.6), §8.4
//! (`RUN-KEY`, `RUN-NONE`).
//! Twin: engine/tools/refcore/evaluate.py (`key_values`, `to_key`, `check_key`) and loader.py
//! (`resolve_key_literal`).
//! Invariants: a key a read takes is a key its domain holds and the cut and the read's world
//! see (L §6.4); a hole key makes the read that hole, built in the hole module.

use super::arith::int_of;
use super::ids::{KeyId, Keys, TupleId};
use super::ranges::value_key;
use super::state::{Ctx, Engine, Env, Figures, a_day, invariant, num_stop, refuse};
use super::windows::{Takes, imprecise, listed, single};
use crate::base::Run;
use crate::hole::Hole;
use crate::load::index_key_of;
use crate::model::{BindInfo, Domain, IndexInfo, KeyVal, Reality, Value};
use crate::syntax::{Expr, Key, Lit, Stop};
use crate::time::{Day, Period, PeriodKind};

/// A key a read is given: a value, or a key literal its position resolves (L §2.5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Given {
    /// A value.
    Value(Value),
    /// A key literal, resolved in the position's domain.
    Literal(Lit),
}

/// Whose keys are made. L §2.5, §5.11 A pin's keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum KeyFor {
    /// A read's, each checked to be one its position holds.
    Read,
    /// A pin's, each the cell its value names.
    Pin,
}

impl Engine {
    /// The keys of a read that are movements, each checked to be a movement of its position's
    /// event kind or a subkind (refcore's `check_key`, a movement). L §5.7, §5.11.
    ///
    /// # Errors
    ///
    /// `RUN-KEY` for a movement of another kind.
    pub(super) fn movement_keys(
        &mut self,
        m: &Reality,
        binds: &[BindInfo],
        keys: &[KeyVal],
        ctx: Ctx,
    ) -> Result<(), Stop> {
        for (bind, key) in binds.iter().zip(keys) {
            let (Domain::Kind(kind), KeyVal::Mv(mv)) = (&bind.domain, key) else {
                continue;
            };
            if !self.mv_kind_in(m, mv, kind, ctx)? {
                return Err(refuse(
                    Run::Key,
                    format!("{} is not a movement of {kind}", mv.id),
                ));
            }
        }
        Ok(())
    }

    /// The keys of a read of `item` ([`Engine::make_keys`]) with their list's number, noted
    /// as seen by the cut and the world of `ctx`; or the hole a key is. L §2.5, §8.1, §4.5.
    ///
    /// # Errors
    ///
    /// As [`Engine::make_keys`].
    pub(super) fn numbered_keys(
        &mut self,
        m: &Reality,
        (item, binds): (&str, &[BindInfo]),
        given: Vec<Given>,
        ctx: Ctx,
    ) -> Result<Result<Keys, Hole>, Stop> {
        let made = match self.make_keys(m, item, binds, given, ctx)? {
            Err(hole) => return Ok(Err(hole)),
            Ok(made) => made,
        };
        let keys = self.ids.keys(m, binds, made)?;
        self.ids.note_seen(&keys, (ctx.cut, ctx.world))?;
        Ok(Ok(keys))
    }

    /// The keys of a read at the written `keys`, where each is a variable bound over its
    /// position's own domain: the keys the variables' numbers name, with nothing to make, and
    /// nothing to check where `ctx`'s cut and world are known to see them all. None for any
    /// other read, and on a `partial` line, whose variables are read as its rules say (L
    /// §5.18). L §2.5, §4.5, §6.4.
    ///
    /// # Errors
    ///
    /// `RUN-KEY` for a key the cut or the world doesn't see.
    pub(super) fn bound_keys(
        &mut self,
        m: &Reality,
        (binds, keys): (&[BindInfo], &[Key]),
        env: &Env,
        ctx: Ctx,
    ) -> Result<Option<Keys>, Stop> {
        if ctx.partial || keys.len() != binds.len() {
            return Ok(None);
        }
        let seen = (ctx.cut, ctx.world);
        let mut known = Some(TupleId::EMPTY);
        for (key, bind) in keys.iter().zip(binds) {
            let Some(id) = bound_key(key, bind, env) else {
                return Ok(None);
            };
            known = known.and_then(|tuple| self.ids.with_key(tuple, id));
        }
        if let Some(made) = known.and_then(|tuple| self.ids.seen_keys(tuple, seen)) {
            return Ok(Some(made));
        }
        let ids: Vec<KeyId> = keys
            .iter()
            .zip(binds)
            .filter_map(|(key, bind)| bound_key(key, bind, env))
            .collect();
        let made = self.ids.held(m, &ids)?;
        for (key, bind) in made.iter().zip(binds) {
            check_seen(m, key, &bind.domain, seen)?;
        }
        self.ids.note_seen(&made, seen)?;
        Ok(Some(made))
    }

    /// The keys of a read: each given key made a key of its position's domain, checked
    /// against the domain, the cut and the world of `ctx`, a stepped range's against its
    /// values with the read's earlier keys bound; a hole key makes the read that hole,
    /// carrying the keys' questions only (refcore's `key_values`). L §2.5, §8.1, §6.4.
    ///
    /// # Errors
    ///
    /// `RUN-KEY`, `RUN-NONE` and the conversions' refusals.
    pub(crate) fn make_keys(
        &mut self,
        m: &Reality,
        item: &str,
        binds: &[BindInfo],
        given: Vec<Given>,
        ctx: Ctx,
    ) -> Result<Result<Vec<KeyVal>, Hole>, Stop> {
        self.keys_for(m, (item, binds), given, ctx, KeyFor::Read)
    }

    /// The keys of a pin, [`Engine::make_keys`]'s but for the check: a key its position doesn't
    /// hold here names its cell all the same, for the pins beside it may bring it in (a range's
    /// end, a later cut, a scenario), and a read that still finds no such key refuses
    /// (refcore's `pin_key`). L §5.11 A pin's keys, §2.5 (tally 2.3.2, R4).
    ///
    /// # Errors
    ///
    /// The conversions' refusals: such a value is no key of the position at all.
    pub(super) fn pin_keys(
        &mut self,
        m: &Reality,
        item: &str,
        binds: &[BindInfo],
        given: Vec<Given>,
        ctx: Ctx,
    ) -> Result<Result<Vec<KeyVal>, Hole>, Stop> {
        self.keys_for(m, (item, binds), given, ctx, KeyFor::Pin)
    }

    /// [`Engine::make_keys`] or [`Engine::pin_keys`], as `whose` says. L §2.5, §5.11.
    fn keys_for(
        &mut self,
        m: &Reality,
        (item, binds): (&str, &[BindInfo]),
        given: Vec<Given>,
        ctx: Ctx,
        whose: KeyFor,
    ) -> Result<Result<Vec<KeyVal>, Hole>, Stop> {
        // the tuple argmin, argmax, first or last returns stands in a key position of the
        // same indexes, its keys one per position; one that is a hole makes the read that
        // hole, as a hole key does (L §5.11's aggregate paragraph, §8.1; tally 2.3.1 S6,
        // Q1.12, G3's review B1)
        let given = match given.as_slice() {
            [Given::Value(Value::Tuple(items))] if items.len() == binds.len() => {
                items.iter().cloned().map(Given::Value).collect()
            }
            [Given::Value(Value::Hole(h))] if binds.len() > 1 => return Ok(Err(h.clone())),
            _ => given,
        };
        if given.len() != binds.len() {
            return Err(Stop::NotBuilt("a read with fewer or more keys than binds"));
        }
        // a range's ends may read the keys before it (refcore's `benv`)
        let ranged = binds.iter().any(|b| b.domain == Domain::Range);
        let mut earlier = Env::empty();
        let mut keys = Vec::with_capacity(binds.len());
        let mut holes: Vec<Hole> = Vec::new();
        for (bind, written) in binds.iter().zip(given) {
            // a window of one day is that day (L §4.4; refcore's `one_day`)
            let written = match written {
                Given::Value(v @ Value::Window(_)) => Given::Value(single(&v).into_owned()),
                other @ (Given::Value(_) | Given::Literal(_)) => other,
            };
            let made = match written {
                Given::Value(Value::Hole(h)) => Err(h),
                // a window where one key is needed is imprecise, the read its hole, but for a
                // period's key that holds the whole window (L §4.4, §4.6, §8.1; tally 2.1.8
                // R13; refcore's `to_key`)
                Given::Value(Value::Window(w)) => {
                    listed("a key", Takes::Agreed)?;
                    window_key(m, &bind.domain, &w).ok_or_else(|| imprecise(&w, "a key"))
                }
                at_range if bind.domain == Domain::Range => {
                    self.range_key(m, bind, (at_range, whose), (&earlier, ctx))?
                }
                Given::Value(v) => Ok(to_key(m, item, &v, &bind.domain)?),
                Given::Literal(lit) => Ok(literal_at(m, item, &lit, &bind.domain)?),
            };
            let key = match made {
                Ok(key) => key,
                Err(h) => {
                    // a later range end that reads this key reads its hole (L §8.1)
                    if ranged {
                        earlier.bind(&bind.var, Value::Hole(h.clone()), Some(bind.domain.clone()));
                    }
                    holes.push(h);
                    continue;
                }
            };
            if whose == KeyFor::Read {
                check_key(m, &key, &bind.domain, (ctx.cut, ctx.world))?;
            }
            if ranged {
                earlier.bind(&bind.var, Value::of_key(&key), Some(bind.domain.clone()));
            }
            keys.push(key);
        }
        let operands: Vec<Option<&Hole>> = holes.iter().map(Some).collect();
        if let Some(hole) = crate::hole::spread(&operands) {
            return Ok(Err(hole));
        }
        Ok(Ok(keys))
    }
}

/// The key of an index of periods, `domain`, that holds every day window `w` can take, its
/// first and its last in one key's period: decided, so read; none for any other domain, a
/// window across two keys, a day's key (a window of one day is that day before it gets here)
/// or a day no key holds (refcore's `to_key` of an `Iv`; the round's S-window-key, option A).
/// L §4.6 Reading at a date ("reads the key whose period holds it"), §4.4.
fn window_key(m: &Reality, domain: &Domain, w: &crate::model::Window) -> Option<KeyVal> {
    let Domain::Index(id) = domain else {
        return None;
    };
    let ix = m.indexes.get(id)?;
    ix.period?;
    let key = ix.holding(w.lo)?;
    (ix.holding(w.hi)? == key).then(|| key.clone())
}

/// A key literal at a read's key of `domain`: the key it names; at an index of periods, a
/// date or a period of another granularity, or a four-digit year at an index of days, months
/// or quarters, is read as its value, the key whose period holds it, `RUN-KEY` outside them
/// (L §4.6 Reading at a date; refcore's `key_pos`, its `key_conv`). Any other literal the
/// domain lacks, load refuses first (`LOAD-KEY`).
///
/// # Errors
///
/// `RUN-KEY`; an invariant for a literal load refuses.
fn literal_at(m: &Reality, item: &str, lit: &Lit, domain: &Domain) -> Result<KeyVal, Stop> {
    if let Some(key) = literal_key(m, lit, domain)? {
        return Ok(key);
    }
    let Domain::Index(id) = domain else {
        return Err(lacks_at_run());
    };
    let Some(ix) = m.indexes.get(id) else {
        return Err(lacks_at_run());
    };
    let Some(value) = held_value(ix, lit)? else {
        return Err(lacks_at_run());
    };
    index_key(m, item, ix, &value)
}

/// The value a date, a period or a four-digit year written at a key of index `ix` of periods
/// stands for, where it is read as the key holding it (L §4.6); none at any other index or for
/// any other literal.
fn held_value(ix: &IndexInfo, lit: &Lit) -> Result<Option<Value>, Stop> {
    let Some(kind) = ix.period else {
        return Ok(None);
    };
    match lit {
        Lit::Day(day) => Ok(Some(Value::Day(*day))),
        Lit::Month(year, month) => Ok(Period::month(*year, *month).map(Value::Period)),
        Lit::Quarter(year, quarter) => Ok(Period::quarter(*year, *quarter).map(Value::Period)),
        Lit::Num(n) if n.four && n.whole && n.unit.is_none() && kind != PeriodKind::Year => {
            let year = n
                .value
                .to_i64()
                .and_then(|y| u16::try_from(y).ok())
                .ok_or_else(|| invariant("a four-digit year past 16 bits"))?;
            Ok(Period::year(year).map(Value::Period))
        }
        Lit::Num(_)
        | Lit::MonthDay(..)
        | Lit::Key(_)
        | Lit::Name(_)
        | Lit::Cur(_)
        | Lit::Bool(_)
        | Lit::Inf { .. }
        | Lit::Nominal(_) => Ok(None),
    }
}

/// A value made a key of `domain`, an axis's option included, a stepped range's value as its
/// key, unchecked against the range (refcore's `to_key`). L §2.5, §4.2, §5.5.
///
/// # Errors
///
/// `RUN-NONE` for `none`, `RUN-KEY` for a value the domain doesn't hold; `NotBuilt` for a key
/// list.
pub(crate) fn to_key(m: &Reality, item: &str, v: &Value, domain: &Domain) -> Result<KeyVal, Stop> {
    if *v == Value::None {
        return Err(refuse(Run::None, "a key is none here: a key".to_owned()));
    }
    if let Value::OutKey { index, text } = v {
        return Err(refuse(Run::Key, format!("{text} is outside {index}")));
    }
    if let Some(key) = spelled_key(m, v, domain)? {
        return Ok(key);
    }
    match domain {
        Domain::Index(id) => {
            let ix = m
                .indexes
                .get(id)
                .ok_or_else(|| invariant("a bind over an index load didn't build"))?;
            index_key(m, item, ix, v)
        }
        Domain::Kind(kind) => {
            if let Value::Mv(mv) = v {
                // a key of an event kind is a movement; its kind is checked where the walk
                // can find it (`movement_keys`, L §5.7, §5.11)
                return Ok(KeyVal::Mv(mv.clone()));
            }
            let Value::Key(KeyVal::Thing(name)) = v else {
                return Err(refuse(
                    Run::Key,
                    format!("{} is not a key of {kind}", v.text(m).map_err(num_stop)?),
                ));
            };
            if !m.thing_in(name, kind) {
                return Err(refuse(Run::Key, format!("{name} is not a key of {kind}")));
            }
            Ok(KeyVal::Thing(name.clone()))
        }
        Domain::Axis(axis) => {
            // the axis id in a key position reads at the current option (L §5.5)
            let Value::Key(key @ KeyVal::Key { index, name }) = v else {
                let shown = v.text(m).map_err(num_stop)?;
                return Err(refuse(Run::Key, format!("{shown} is not a key of {axis}")));
            };
            if index != axis {
                return Err(refuse(Run::Key, format!("{name} is not a key of {axis}")));
            }
            if !axis_has(m, axis, name) {
                return Err(invariant("an axis's option it lacks"));
            }
            Ok(key.clone())
        }
        Domain::Range => match value_key(m, v)? {
            Some(key) => Ok(key),
            None => Err(refuse(
                Run::Key,
                format!(
                    "{} is not a value of a stepped range",
                    v.text(m).map_err(num_stop)?
                ),
            )),
        },
        Domain::List(lits) => match list_key(m, v, lits)? {
            Some(key) => Ok(key),
            None => Err(refuse(
                Run::Key,
                format!("{} is not a key of its list", v.text(m).map_err(num_stop)?),
            )),
        },
    }
}

/// The key of an index, a key list or an axis that a name spells where a thing some version
/// enters is spelled alike, so its value is `v`, that thing: load gave the name its position's
/// type, which no thing has, so the name is the position's key (refcore's `resolve_key`,
/// before the run). None for another value, and at a kind's position. L §2.5 Keys (tally
/// 2.3.2, N273.14).
///
/// # Errors
///
/// As [`literal_key`].
pub(super) fn spelled_key(m: &Reality, v: &Value, domain: &Domain) -> Result<Option<KeyVal>, Stop> {
    let (Value::Key(KeyVal::Thing(name)), Domain::Index(_) | Domain::List(_) | Domain::Axis(_)) =
        (v, domain)
    else {
        return Ok(None);
    };
    literal_key(m, &Lit::Name(name.clone()), domain)
}

/// Value `v` as a key of a written key list `lits`, `[1.5, 2]`: keyed as a stepped range's
/// value is (an integer an int key, any other number by its value, a day itself), or a key's
/// written text, `1.5`, by the literal written so, where the list holds it; none where it
/// doesn't (L §2.5, §5.14).
///
/// # Errors
///
/// `NotBuilt` for a list of names or of any value no number or day keys.
fn list_key(m: &Reality, v: &Value, lits: &[Lit]) -> Result<Option<KeyVal>, Stop> {
    let unbuilt = || Stop::NotBuilt("a key of a key list of names");
    if let Value::Word(text) = v {
        for lit in lits {
            if lit.text() == *text {
                let held = super::expr::literal(m, lit, Figures::Rule)?;
                return value_key(m, &held)?.ok_or_else(unbuilt).map(Some);
            }
        }
        return Ok(None);
    }
    let key = if let Value::Key(key) = v {
        key.clone()
    } else {
        value_key(m, v)?.ok_or_else(unbuilt)?
    };
    for lit in lits {
        let held = super::expr::literal(m, lit, Figures::Rule)?;
        let held = value_key(m, &held)?.ok_or_else(unbuilt)?;
        if held == key {
            return Ok(Some(held));
        }
    }
    Ok(None)
}

/// A value made a key of index `ix`: an int of an integer index, the key holding a day or a
/// period of a period index, a key of a list or open index as it is (refcore's `to_key`);
/// an integer past 64 bits is no key of an integer index, whose keys have at most 18 digits
/// (L §7.6 item 3), `RUN-KEY`.
fn index_key(m: &Reality, item: &str, ix: &IndexInfo, v: &Value) -> Result<KeyVal, Stop> {
    if ix.is_int {
        if let Value::Number(n) = v
            && n.q.to_i64().is_none()
            && let Some(text) = n.q.integer_text()
        {
            return Err(refuse(Run::Key, format!("{text} is outside {}", ix.id)));
        }
        return Ok(KeyVal::Int(int_of(m, v)?));
    }
    if ix.period.is_some() {
        return period_key(m, item, ix, v);
    }
    if let Value::Key(key @ KeyVal::Key { .. }) = v {
        return Ok(key.clone());
    }
    Err(refuse(
        Run::Key,
        format!("{} is outside {}", v.text(m).map_err(num_stop)?, ix.id),
    ))
}

/// The key of a period index a day or a period stands for: the key holding the day, the
/// key equal to the period or holding it (refcore's `to_key`, `holding` and `period`); the
/// end of time is no day a key holds, `RUN-LIMIT`. L §4.6, §7.6 item 1.
fn period_key(m: &Reality, item: &str, ix: &IndexInfo, v: &Value) -> Result<KeyVal, Stop> {
    let outside = |text: String| refuse(Run::Key, format!("{text} is outside {}", ix.id));
    if let Value::Day(day) = v {
        let day = a_day(*day)?;
        return ix.holding(day).cloned().ok_or_else(|| {
            let def_days = m.defs.get(item).is_some() && ix.period == Some(PeriodKind::Day);
            if def_days {
                refuse(
                    Run::Key,
                    format!("{} is outside the days of {item}", day.text()),
                )
            } else {
                outside(day.text())
            }
        });
    }
    if let Value::Period(p) = v {
        return ix.holding_all(p).cloned().ok_or_else(|| outside(p.label()));
    }
    Err(outside(v.text(m).map_err(num_stop)?))
}

/// A value of type `key id` as it is, unless `id` is an index that doesn't hold it: an integer,
/// a day or a period worked out past the index's keys is refused where the value is given,
/// whoever reads it (refcore's `coerce_def`), and so is a key moved past its ends, which
/// refcore refuses only where it is used (#275). L §2.1, §5.3, §8.
///
/// # Errors
///
/// `RUN-KEY <value> is outside <index>`.
pub(super) fn held_key(m: &Reality, id: &str, v: Value) -> Result<Value, Stop> {
    let Some(ix) = m.indexes.get(id) else {
        return Ok(v);
    };
    let worked = matches!(v, Value::Day(_) | Value::Period(_))
        || (ix.is_int && matches!(v, Value::Number(_)));
    let past = matches!(v, Value::OutKey { .. })
        || (worked && value_key(m, &v)?.is_none_or(|key| ix.pos(&key).is_none()));
    if past {
        let text = v.text(m).map_err(num_stop)?;
        return Err(refuse(Run::Key, format!("{text} is outside {id}")));
    }
    Ok(v)
}

/// A key literal resolved in `domain`: a key of an index, an integer or a period by its
/// label or a key by its text, a thing of a kind by its name, an option of an axis (refcore's
/// `resolve_key_literal`); `None` for a literal the domain doesn't hold, which its caller
/// refuses. L §2.5, §5.5.
///
/// # Errors
///
/// An invariant for an index load didn't build; `NotBuilt` for a key list or a range.
pub(super) fn literal_key(m: &Reality, lit: &Lit, domain: &Domain) -> Result<Option<KeyVal>, Stop> {
    let text = lit.text();
    match domain {
        Domain::Index(id) => {
            let ix = m
                .indexes
                .get(id)
                .ok_or_else(|| invariant("a bind over an index load didn't build"))?;
            Ok(index_key_of(ix, lit))
        }
        Domain::Kind(kind) => Ok(m.thing_in(&text, kind).then_some(KeyVal::Thing(text))),
        Domain::Axis(axis) => Ok(axis_has(m, axis, &text).then_some(KeyVal::Key {
            index: axis.clone(),
            name: text,
        })),
        Domain::List(lits) => {
            let v = super::expr::literal(m, lit, Figures::Rule)?;
            list_key(m, &v, lits)
        }
        Domain::Range => Err(Stop::NotBuilt("a key literal of a range")),
    }
}

/// Whether axis `axis` has an option named `name` (refcore's `k in m.axes[ax].options`).
/// L §5.5.
fn axis_has(m: &Reality, axis: &str, name: &str) -> bool {
    option_at(m, axis, name).is_some()
}

/// The place of option `name` among axis `axis`'s, in the order written (refcore's
/// `m.axes[ax].options.index`); none for an axis or an option the reality lacks. L §5.5.
pub(super) fn option_at(m: &Reality, axis: &str, name: &str) -> Option<usize> {
    let options = &m.axes.get(axis)?.options;
    options.iter().position(|(option, _)| option == name)
}

/// The number of the key the written `key` is, where it names a variable of `env` bound over
/// `bind`'s own domain. L §2.5.
fn bound_key(key: &Key, bind: &BindInfo, env: &Env) -> Option<KeyId> {
    let Key::Expr(Expr::Name(name)) = key else {
        return None;
    };
    let var = env.get(name)?;
    var.key
        .filter(|_| var.binding.domain.as_ref() == Some(&bind.domain))
}

/// Whether the cut and the world of `seen` see key `key` of `domain`: a key its index holds
/// and no version known after the cut or unseen in the world added, a thing an entry they
/// see brings (refcore's `check_key`, `IndexInfo.visible`). L §4.5, §6.4.
///
/// # Errors
///
/// `RUN-KEY`.
pub(super) fn check_key(
    m: &Reality,
    key: &KeyVal,
    domain: &Domain,
    seen: (Day, crate::model::World),
) -> Result<(), Stop> {
    if let Domain::Index(id) = domain {
        let ix = m
            .indexes
            .get(id)
            .ok_or_else(|| invariant("a bind over an index load didn't build"))?;
        if ix.pos(key).is_none() {
            return Err(refuse(Run::Key, format!("{} is outside {id}", key.text())));
        }
    }
    check_seen(m, key, domain, seen)
}

/// [`check_key`] of a key its index is known to hold.
fn check_seen(
    m: &Reality,
    key: &KeyVal,
    domain: &Domain,
    (cut, world): (Day, crate::model::World),
) -> Result<(), Stop> {
    match domain {
        Domain::Index(id) => {
            let ix = m
                .indexes
                .get(id)
                .ok_or_else(|| invariant("a bind over an index load didn't build"))?;
            if let Some(version) = ix.added_by(key) {
                let known = m
                    .versions
                    .get(version)
                    .map(|v| v.known)
                    .ok_or_else(|| invariant("a key added by a version load didn't build"))?;
                if known > cut || !m.scenarios.sees(world, Some(version)) {
                    return Err(refuse(
                        Run::Key,
                        format!("{} was added after the cut", key.text()),
                    ));
                }
            }
            Ok(())
        }
        Domain::Kind(kind) => {
            if let KeyVal::Mv(_) = key {
                return Ok(());
            }
            let KeyVal::Thing(name) = key else {
                return Err(refuse(
                    Run::Key,
                    format!("{} is not a key of {kind}", key.text()),
                ));
            };
            let thing = m
                .things
                .get(name)
                .ok_or_else(|| refuse(Run::Key, format!("{name} is not a key of {kind}")))?;
            if !thing_seen(m, thing, (cut, world)) {
                return Err(refuse(Run::Key, format!("{name} was added after the cut")));
            }
            Ok(())
        }
        Domain::List(_) | Domain::Range | Domain::Axis(_) => Ok(()),
    }
}

/// Whether the cut and the world of `seen` see an entry of `thing`: one with no version, or
/// whose version is known by the cut, in a file the world sees (refcore's `thing_seen`,
/// `in_world`). L §4.5, §5.7, §6.4.
#[must_use]
pub(crate) fn thing_seen(
    m: &Reality,
    thing: &crate::model::Thing,
    (cut, world): (Day, crate::model::World),
) -> bool {
    if let Some(keys) = &thing.place {
        let own = thing
            .entries
            .first()
            .is_none_or(|e| m.entry_seen(thing, e, world));
        return own
            && keys
                .key_things
                .iter()
                .filter_map(|name| m.things.get(name))
                .all(|t| thing_seen(m, t, (cut, world)));
    }
    for entry in &thing.entries {
        if !m.entry_seen(thing, entry, world) {
            continue;
        }
        let Some(version) = &entry.version else {
            return true;
        };
        if m.versions.get(version).is_some_and(|v| v.known <= cut) {
            return true;
        }
    }
    false
}

/// A literal key its index or kind lacks: load refuses it with its place (`LOAD-KEY`), and a
/// key a version adds after the cut is `RUN-KEY` before it comes here (L §2.5, §5.6).
pub(super) fn lacks_at_run() -> Stop {
    invariant("a literal key its index or kind lacks: load refuses it first (LOAD-KEY)")
}

#[cfg(test)]
mod tests {
    use crate::api::{Asks, Files, Given, Request, run};

    /// Index `mark` and axis `ax` each have a key `y`; version `v` enters a job `y` too.
    const MODEL: &str = r#"model k
  tally 2
  on 2026-06-30
  start 2026-01-01
  end 2026-12-31

source s "invented"

kind job

index mark = [y, z, k]

axis ax
  y "the y way"
  zz "the other"

input q[i in mark]: num

input w[i in job]: num

input n: num

input mk: key mark

def first: key mark at reader
  rule base = if n > 0 then y else z

def second[i in mark]: num at reader
  rule base = if y == i then n else n + n

def way: num at reader
  rule one = n when ax == y
  rule two = n + n when ax == zz

version v
  cite s
  governs always
  known 2026-01-01
  job + [y, u] lives 2026-01-01..
  q = 10
  q[z] = 3
  w = 7
  w[u] = 8
  n = 4
  mk = y

"#;

    /// The first line of `ask` on the model, but its warnings.
    fn first(ask: &str) -> String {
        let given = Given {
            path: "k.tally".to_owned(),
            bytes: Some(format!("{MODEL}ask a: {ask} law 2026-06-30\n").into_bytes()),
        };
        run(Files::new(vec![given]), &Request::new(Asks::Every))
            .expect("an answer")
            .lines()
            .iter()
            .find(|l| !l.starts_with("warning: "))
            .cloned()
            .expect("a line")
    }

    #[test]
    fn a_key_spelled_like_a_thing_is_the_key_its_position_takes() {
        // L §2.5 Keys: a literal takes the type its position gives, through parentheses and
        // both branches of an `if`, and beside `==` the other operand's
        for (ask, value) in [
            ("q[y]", "10"),
            ("q[(y)]", "10"),
            ("q[if n > 0 then y else z]", "10"),
            ("q[if n < 0 then y else z]", "3"),
            ("count(i in mark where i == y)", "1"),
            ("count(i in mark where y == i)", "1"),
            ("count(i in mark where i != y)", "2"),
            ("count(i in mark where i in [y, z])", "2"),
            ("mk == y", "true"),
            ("first == y", "true"),
            ("q[first]", "10"),
            ("second[y]", "4"),
            ("second[z]", "8"),
            ("way with ax = y", "4"),
            ("way with ax = zz", "8"),
            ("q[y] with q[y] = 6", "6"),
            ("q[mk] with mk = y", "10"),
            ("q[mk] as if {mk = y}", "10"),
        ] {
            assert_eq!(first(ask), format!("a: {value}"), "{ask}");
        }
    }

    #[test]
    fn a_thing_spelled_like_a_key_is_the_thing_at_its_kinds_position() {
        // L §2.5 Keys: the same literal at a kind's position, and beside a thing
        for (ask, value) in [
            ("w[y]", "7"),
            ("w[u]", "8"),
            ("count(i in job on 2026-02-01 where i == y)", "1"),
            ("sum(w[i] for i in job on 2026-02-01 where i != y)", "8"),
        ] {
            assert_eq!(first(ask), format!("a: {value}"), "{ask}");
        }
    }
}
