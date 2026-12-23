//! `prorata`: a total shared by one binding's weights to a step and read at one key, each rest made by the number kernel's split.
//! Spec: L §5.13 (`prorata(total, w[j] for j in IDX [where c], k, u, mode, rest none | last)`
//! and `… rest largest [ties by e]`: the total is money or a `num CUR`; a key the binding
//! leaves out has share 0, the split still made; the shares' type follows `round`, money when
//! u is a whole number of minor units, under `rest last` only when the total is money too;
//! `RUN-WEIGHTS`, `RUN-PRORATA`, `RUN-TIE`), §5.11 (`ties by (e1, e2)`: the least e first, e2
//! compared among those e1 left tied; a hole member), §7.2 (the step and the mode as `round`
//! reads them: a bare figure takes the total's unit), §8.1 (holes spread), §8.4 (`RUN-NONE`,
//! `RUN-DOMAIN`).
//! Twin: engine/tools/refcore/eval2.py (`m_e_prorata`).
//! Invariants: every share comes from `num::Weights`, the one split (R-114), a `rest largest`
//! split made once per total, step and weights and kept (`Splits`, L §5.13 Cost); a tie among the
//! remainders is broken only by the written `ties by`, never by key order, and a term of it is
//! read only for tied keys whose order still decides which of them take a step (D-5); a hole
//! among the total, the weights, the members, the key, the step or the mode, or in a `ties by`
//! term that decides, makes the share that hole (refcore returns the first hole of a `ties by`
//! where the engine spreads them, L §8.1).

use super::aggregate::{Brings, Member, Way};
use super::arith::{Kind, currency_of, finish, operand, same_value, stated};
use super::bindings::bind_domain;
use super::builtin::rounding_mode;
use super::dists::WeightsRead;
use super::expr::literal;
use super::extremes::{Scored, pick_extreme};
use super::keys::literal_key;
use super::state::{Ctx, Engine, Env, invariant, num_stop, refuse, refuse_load};
use super::years::year_literal;
use crate::base::{Load, Run};
use crate::hole::{Hole, spread};
use crate::model::{Class, Number, Reality, Shown, Unit, Value};
use crate::num::{Approx, Largest, Mode, Money, Num, NumError, SplitError, Tie, Weights};
use crate::syntax::{Lit, Prorata, Rest, Step, Stop};
use std::collections::BTreeMap;

/// A number or money as `prorata` reads it: its value in its unit with its error bound, the
/// unit, and whether it is money, by its type (L §5.13: "The total is money or a `num CUR`",
/// §7.3).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Amount {
    /// The value in its unit.
    value: Approx,
    /// Its unit.
    unit: Unit,
    /// Whether it is money, with an error bound or without.
    money: bool,
}

impl Amount {
    /// The amount of a number or money (refcore's `Num.q` and `Num.u`). L §5.13, §7.1.
    fn of(m: &Reality, v: &Value) -> Result<Amount, Stop> {
        let Some(read) = operand(m, v)? else {
            // a value that is no number among them, whose answer here no section gives
            return Err(Stop::NotBuilt(
                "a prorata amount that is no number, met at run",
            ));
        };
        Ok(Amount {
            unit: read.unit(m)?,
            money: matches!(read.kind, Kind::Money(_)),
            value: read.value,
        })
    }

    /// The value in unit `to`, or none where the units don't convert. L §3.2.
    fn in_unit(&self, to: &Unit) -> Result<Option<Num>, Stop> {
        if self.unit == *to {
            return Ok(Some(self.value.q.clone()));
        }
        let Some(factor) = self.unit.conv(to).map_err(num_stop)? else {
            return Ok(None);
        };
        Ok(Some(self.value.q.checked_mul(&factor).map_err(num_stop)?))
    }

    /// The amount as a value in its type, money or a `num` of its unit, its error bound kept.
    /// L §3.2, §5.13, §7.3.
    fn typed(self, m: &Reality) -> Result<Value, Stop> {
        let kind = if self.money {
            Kind::Money(currency_id_of(m, &self.unit)?)
        } else {
            Kind::Plain(Class::Num(self.unit, Shown::Plain))
        };
        finish(m, self.value, kind)
    }
}

/// `RUN-NONE` for a `none` that `prorata` reads (refcore's `no_none`). L §8.4.
fn no_none(v: &Value) -> Result<(), Stop> {
    if *v == Value::None {
        return Err(refuse(
            Run::None,
            "a value is none here: prorata".to_owned(),
        ));
    }
    Ok(())
}

/// The binding's members with their weights, in binding order: each member, its key and the
/// weights, checked (L §5.11, §5.13 step 1).
struct Shared {
    /// Each member, its scope with its variable bound.
    members: Vec<Member>,
    /// Each member's key.
    keys: Vec<Value>,
    /// The members' weights.
    weights: Weights,
}

/// What a rest splits: the binding's keys with their weights, the total, the step, and the
/// position of key k among those keys, none for a key the binding leaves out (L §5.13).
struct ToShare {
    /// The binding's members, keys and weights.
    shared: Shared,
    /// The total.
    total: Amount,
    /// The step.
    step: StepIn,
    /// Key k's position among the binding's keys.
    at: Option<usize>,
}

/// `rest none` and `rest last`: key k's share rounded by `mode`, the last key's the remainder
/// under `rest last`, with the total's error bound; 0 for a key the binding leaves out.
/// L §5.13 step 2, §7.3.
fn rest_rounded(p: &Prorata, split: &ToShare, mode: Mode) -> Result<Approx, Stop> {
    let Some(j) = split.at else {
        return Ok(Approx::exact(Num::zero()));
    };
    let (total, step) = (&split.total.value, &split.step.q);
    let weights = &split.shared.weights;
    let made = if p.rest == Rest::None {
        weights.rounded(&total.q, j, step, mode).map(Approx::exact)
    } else {
        weights.last_rest(total, j, step, mode)
    };
    made.map_err(split_stop)
}

/// The keys at positions `at` as `RUN-TIE` lists them, `q1, q2`. L §8.4.
fn keys_text(m: &Reality, keys: &[Value], at: &[usize]) -> Result<String, Stop> {
    let mut out = Vec::with_capacity(at.len());
    for j in at {
        let key = keys
            .get(*j)
            .ok_or_else(|| invariant("a tied key past the list"))?;
        out.push(key.text(m).map_err(num_stop)?);
    }
    Ok(out.join(", "))
}

/// The splits `rest largest` made, kept for the other keys that read them (L §5.13 Cost:
/// "O(n log n) once per (total, weights), memoised"): by the total and the step, each with
/// the weights that made it. A split is a function of these three alone, so a kept one holds
/// in every context.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Splits {
    /// The splits by their total and step.
    by: BTreeMap<SplitAt, Vec<Kept>>,
}

/// The total and the step of a split, each its exact value (`exact`).
type SplitAt = [Exact; 2];

/// A number's exact value: its sign, and its numerator's and denominator's digits, since a
/// number is kept reduced (L §7.1). The sign is kept apart because `fraction_parts` gives the
/// numerator without it, and a negative total's shares are the negatives of its absolute
/// value's (L §5.13 step 2).
type Exact = (bool, String, String);

/// The exact value of `q`, as a kept split is found by it (L §7.1, §5.13 Cost).
fn exact(q: &Num) -> Exact {
    let (numerator, denominator) = q.fraction_parts();
    (q.is_negative(), numerator, denominator)
}

/// A split kept: its weights, the split before its tie is broken, and its shares by the tied
/// keys a `ties by` chose, none where it has no tie (L §5.13 step 2).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Kept {
    /// The weights that made it.
    weights: Weights,
    /// The split, before its tie is broken.
    made: Largest,
    /// Its shares in key order, by the tied keys chosen.
    shares: Vec<(Vec<usize>, Vec<Num>)>,
}

/// Where a kept split is: its total and step, and its place among theirs.
struct KeptAt {
    /// Its total and step.
    at: SplitAt,
    /// Its place among the splits of that total and step.
    place: usize,
}

impl Splits {
    /// Where the split of `total` by `weights` to `step` is kept, made the first time it is
    /// sought (L §5.13 step 2, Cost); a refused split is not kept.
    fn made(&mut self, weights: &Weights, total: &Num, step: &Num) -> Result<KeptAt, SplitError> {
        let at = [exact(total), exact(step)];
        if let Some(kept) = self.by.get(&at)
            && let Some(place) = kept.iter().position(|k| k.weights == *weights)
        {
            return Ok(KeptAt { at, place });
        }
        let new = Kept {
            weights: weights.clone(),
            made: weights.largest(total, step)?,
            shares: Vec::new(),
        };
        let place = if let Some(kept) = self.by.get_mut(&at) {
            kept.push(new);
            kept.len()
                .checked_sub(1)
                .ok_or(SplitError::Num(NumError::Invariant))?
        } else {
            self.by.insert(at.clone(), vec![new]);
            0
        };
        Ok(KeptAt { at, place })
    }

    /// The split kept at `at`. L §5.13.
    fn kept(&mut self, at: &KeptAt) -> Result<&mut Kept, Stop> {
        self.by
            .get_mut(&at.at)
            .and_then(|kept| kept.get_mut(at.place))
            .ok_or_else(|| invariant("a split kept nowhere"))
    }
}

impl Kept {
    /// The share of the key at `at` with the tied keys `chosen` given a step, the shares made
    /// and checked the first time they are sought; 0 for a key the binding leaves out
    /// (L §5.13 step 1, step 2).
    fn share(&mut self, chosen: &[usize], at: Option<usize>) -> Result<Num, SplitError> {
        let place = if let Some(place) = self.shares.iter().position(|(c, _)| c == chosen) {
            place
        } else {
            let shares = self.made.shares(chosen)?;
            self.shares.push((chosen.to_vec(), shares));
            self.shares
                .len()
                .checked_sub(1)
                .ok_or(SplitError::Num(NumError::Invariant))?
        };
        let (_, shares) = self
            .shares
            .get(place)
            .ok_or(SplitError::Num(NumError::Invariant))?;
        let Some(j) = at else {
            return Ok(Num::zero());
        };
        shares
            .get(j)
            .cloned()
            .ok_or(SplitError::Num(NumError::Invariant))
    }
}

/// A group of tied keys, by position among the tied, still to place: the `ties by` term that
/// orders it next and that term's values once read (L §5.11).
struct Pending {
    /// The keys, by position among the tied.
    members: Vec<usize>,
    /// The term that orders them next.
    term: usize,
    /// That term's values, once read.
    scored: Option<Scored>,
}

impl Engine {
    /// `prorata(…)`: key k's share of the total split by the binding's weights to the step,
    /// its rest none, last or largest (refcore's `m_e_prorata`). L §5.13.
    ///
    /// # Errors
    ///
    /// `RUN-WEIGHTS`, `RUN-PRORATA`, `RUN-TIE`, `RUN-NONE`, `RUN-DOMAIN`, the `LOAD-UNIT`
    /// refcore raises at run, and the refusals the expressions it reads meet.
    pub(super) fn prorata(
        &mut self,
        m: &Reality,
        p: &Prorata,
        env: &Env,
        ctx: Ctx,
    ) -> Result<Value, Stop> {
        // each operand is read and checked in the order written, though one before it is a hole;
        // then the first that is one is the answer (L §8, what an operation decides)
        let total = self.ev(m, &p.total, env, ctx)?;
        no_none(&total)?;
        let total = if let Value::Hole(hole) = total {
            Err(hole)
        } else {
            Ok(Amount::of(m, &total)?)
        };
        let shared = self.shared(m, p, env, ctx)?;
        let k = self.ev(m, &p.key, env, ctx)?;
        let step = self.step(m, p, total.as_ref().ok(), env, ctx)?;
        let mode = self.mode(m, p, env, ctx)?;
        let (total, shared) = match (total, shared) {
            (Err(hole), _) | (Ok(_), Err(hole)) => return Ok(Value::Hole(hole)),
            (Ok(total), Ok(shared)) => (total, shared),
        };
        if let Value::Hole(_) = k {
            return Ok(k);
        }
        let step = match step {
            Err(hole) => return Ok(Value::Hole(hole)),
            Ok(step) => step.in_total(m, &total)?,
        };
        let mode = match mode {
            Err(hole) => return Ok(Value::Hole(hole)),
            Ok(mode) => mode,
        };
        let k = written_key(m, p, k)?;
        let mut at = None;
        for (j, key) in shared.keys.iter().enumerate() {
            if same_value(m, key, &k)? {
                at = Some(j);
                break;
            }
        }
        let split = ToShare {
            shared,
            total,
            step,
            at,
        };
        let made = match mode {
            Some(mode) => Ok(rest_rounded(p, &split, mode)?),
            None => self.rest_largest(m, p, &split, ctx)?,
        };
        match made {
            Err(hole) => Ok(Value::Hole(hole)),
            Ok(q) => share_value(m, p, &split.total, &split.step, q),
        }
    }

    /// The binding's members and their weights, each in the first's unit, or the hole of the
    /// domain, of the members whose `where` is one and of the weights that are (refcore's
    /// `m_weights`). L §5.11, §5.13 step 1, §8.1.
    ///
    /// # Errors
    ///
    /// `RUN-WEIGHTS` for a weight below 0, whatever else is a hole, or a sum of 0; `LOAD-UNIT`
    /// for weights of units that don't convert.
    fn shared(
        &mut self,
        m: &Reality,
        p: &Prorata,
        env: &Env,
        ctx: Ctx,
    ) -> Result<Result<Shared, Hole>, Stop> {
        let members = match self.members(m, &p.binds, env, ctx, Brings::ToReader)? {
            Err(hole) => return Ok(Err(hole)),
            Ok(members) => members,
        };
        let mut keys = Vec::with_capacity(members.len());
        let mut each: Vec<Num> = Vec::with_capacity(members.len());
        let mut unit: Option<Unit> = None;
        let mut holes: Vec<Hole> = Vec::new();
        let mut weighed = WeightsRead::default();
        for member in &members {
            holes.extend(member.unknown.clone());
            let read = self.weight(m, p, &mut unit, &member.env, ctx);
            if weighed.outranks(read.as_ref().err()) {
                break;
            }
            match read? {
                Err(hole) => {
                    weighed.add(None, None);
                    holes.push(hole);
                }
                Ok(q) => {
                    weighed.add(Some(&q), member.unknown.as_ref());
                    keys.push(bound_key(m, p, &member.env)?);
                    each.push(q);
                }
            }
        }
        if let Some(texts) = weighed.invalid()? {
            let why = format!("prorata weights [{texts}] are negative or sum to 0");
            return Err(refuse(Run::Weights, why));
        }
        let read: Vec<Option<&Hole>> = holes.iter().map(Some).collect();
        if let Some(hole) = spread(&read) {
            return Ok(Err(hole));
        }
        let weights = Weights::new(each).map_err(split_stop)?;
        Ok(Ok(Shared {
            members,
            keys,
            weights,
        }))
    }

    /// The weight of the key `env` binds, in `unit`, the first known weight's, or its hole.
    /// L §5.13 step 1, §3.2.
    fn weight(
        &mut self,
        m: &Reality,
        p: &Prorata,
        unit: &mut Option<Unit>,
        env: &Env,
        ctx: Ctx,
    ) -> Result<Result<Num, Hole>, Stop> {
        let w = self.ev(m, &p.weight, env, ctx)?;
        if let Value::Hole(hole) = w {
            return Ok(Err(hole));
        }
        no_none(&w)?;
        let amount = Amount::of(m, &w)?;
        let unit = unit.get_or_insert_with(|| amount.unit.clone());
        match amount.in_unit(unit)? {
            Some(q) => Ok(Ok(q)),
            None => Err(refuse_load(
                Load::Unit,
                "prorata: weights of different units".to_owned(),
            )),
        }
    }

    /// The mode of `rest none` and `rest last`, none under `rest largest`, which takes none; or
    /// the hole of a mode that is one. It is read and checked though an operand before it is a
    /// hole, as the others are. L §5.13, §8.
    fn mode(
        &mut self,
        m: &Reality,
        p: &Prorata,
        env: &Env,
        ctx: Ctx,
    ) -> Result<Result<Option<Mode>, Hole>, Stop> {
        if p.rest == Rest::Largest {
            return Ok(Ok(None));
        }
        let mode_expr = p
            .mode
            .as_ref()
            .ok_or_else(|| invariant("prorata with no mode"))?;
        let mode = self.ev(m, mode_expr, env, ctx)?;
        if let Value::Hole(hole) = mode {
            return Ok(Err(hole));
        }
        Ok(Ok(Some(rounding_mode(m, "prorata", &mode)?)))
    }

    /// `rest largest`: the split, its tie broken by the `ties by`, and key k's share; 0 for a
    /// key the binding leaves out, the split still made and its refusals standing; or the
    /// hole of a `ties by` term that decides. L §5.13 step 1, step 2.
    ///
    /// # Errors
    ///
    /// `RUN-PRORATA` for a total that isn't a whole number of the step; `RUN-TIE`.
    fn rest_largest(
        &mut self,
        m: &Reality,
        p: &Prorata,
        split: &ToShare,
        ctx: Ctx,
    ) -> Result<Result<Approx, Hole>, Stop> {
        let kept =
            match self
                .splits
                .made(&split.shared.weights, &split.total.value.q, &split.step.q)
            {
                Err(SplitError::NotWhole) => {
                    let message = format!(
                        "{} isn't a whole number of {}",
                        total_text(m, &split.total)?,
                        split.step.shown.text(m).map_err(num_stop)?
                    );
                    return Err(refuse(Run::Prorata, message));
                }
                made => made.map_err(split_stop)?,
            };
        let tie = self.splits.kept(&kept)?.made.tie().cloned();
        let chosen = match tie {
            None => Vec::new(),
            Some(tie) => match self.break_tie(m, p, &split.shared, &tie, ctx)? {
                Err(hole) => return Ok(Err(hole)),
                Ok(chosen) => chosen,
            },
        };
        let share = self.splits.kept(&kept)?.share(&chosen, split.at);
        Ok(Ok(Approx::exact(share.map_err(split_stop)?)))
    }

    /// The step as `round` reads it (refcore's `_stepflex`): `minor(CUR)`, a figure, or a
    /// read, above 0 whatever the total is, `total` none where that is a hole; a bare figure
    /// takes the total's unit; or the hole of a read that is one. L §5.13, §7.2, §8.
    fn step(
        &mut self,
        m: &Reality,
        p: &Prorata,
        total: Option<&Amount>,
        env: &Env,
        ctx: Ctx,
    ) -> Result<Result<StepRead, Hole>, Stop> {
        let (written, bare) = match &p.unit {
            Step::Number(n) => (
                literal(m, &Lit::Num(n.clone()), env.figures)?,
                n.unit.is_none() && !n.fraction,
            ),
            Step::Minor(cur) => (
                Value::Money(Money::from_minor(1, currency_of(m, cur)?)),
                false,
            ),
            // a share would stand on it, past the cap (L §7.1; pick P9)
            Step::Fine { .. } => return Err(num_stop(NumError::Digits)),
            Step::Ref(e) => (self.ev(m, e, env, ctx)?, false),
        };
        if let Value::Hole(h) = written {
            return Ok(Err(h));
        }
        no_none(&written)?;
        let mut amount = Amount::of(m, &written)?;
        let shown = match total {
            Some(total) if bare => {
                amount.unit = total.unit.clone();
                Value::Number(Number::plain(amount.value.q.clone(), total.unit.clone()))
            }
            Some(_) | None => written,
        };
        if amount.value.q.is_zero() || amount.value.q.is_negative() {
            return Err(refuse(
                Run::Domain,
                format!(
                    "prorata with a step {} that is not positive",
                    shown.text(m).map_err(num_stop)?
                ),
            ));
        }
        Ok(Ok(StepRead {
            amount,
            bare,
            shown,
        }))
    }

    /// The tied keys, by position among the binding's keys, that take the split's last steps:
    /// the `take` of them with the least `ties by`, e1 read for every tied key and each later
    /// term only among those the earlier left tied where that tie still decides which take a
    /// step (refcore's `m_e_prorata`, its `cmp` over `n.tie`). L §5.13 step 2, §5.11, D-5.
    ///
    /// # Errors
    ///
    /// `RUN-TIE` with no `ties by`, or one that leaves the tie that decides unbroken.
    fn break_tie(
        &mut self,
        m: &Reality,
        p: &Prorata,
        shared: &Shared,
        tie: &Tie,
        ctx: Ctx,
    ) -> Result<Result<Vec<usize>, Hole>, Stop> {
        let Some(ties) = &p.ties else {
            return Err(refuse(
                Run::Tie,
                format!(
                    "prorata has a tie at {} that changes the result, and no ties by",
                    keys_text(m, &shared.keys, &tie.tied)?
                ),
            ));
        };
        let mut envs: Vec<&Env> = Vec::with_capacity(tie.tied.len());
        for j in &tie.tied {
            let member = shared
                .members
                .get(*j)
                .ok_or_else(|| invariant("a tied key past the members"))?;
            envs.push(&member.env);
        }
        let mut pending = vec![Pending {
            members: (0..envs.len()).collect(),
            term: 0,
            scored: None,
        }];
        let mut chosen: Vec<usize> = Vec::with_capacity(tie.take);
        let mut need = tie.take;
        while let Some(group) = pending.pop() {
            if need == 0 {
                break;
            }
            if let Some(left) = need.checked_sub(group.members.len()) {
                need = left;
                chosen.extend(group.members);
                continue;
            }
            let Some(expr) = ties.get(group.term) else {
                return Err(refuse(
                    Run::Tie,
                    format!(
                        "prorata has a tie at {} that changes the result, and its ties by doesn't break it",
                        keys_text(m, &shared.keys, &tie.tied)?
                    ),
                ));
            };
            let scored = match group.scored {
                Some(scored) => scored,
                None => match self.tie_terms(m, (expr, "prorata"), &envs, &group.members, ctx)? {
                    Err(hole) => return Ok(Err(hole)),
                    Ok(scored) => scored,
                },
            };
            let (least, rest) = match pick_extreme(m, scored, Way::Forward, "prorata")? {
                Err(hole) => return Ok(Err(hole)),
                Ok(picked) => picked,
            };
            if !rest.is_empty() {
                pending.push(Pending {
                    members: rest.iter().map(|(at, _)| *at).collect(),
                    term: group.term,
                    scored: Some(rest),
                });
            }
            pending.push(Pending {
                members: least,
                term: group
                    .term
                    .checked_add(1)
                    .ok_or_else(|| invariant("a ties by's next term"))?,
                scored: None,
            });
        }
        let mut out = Vec::with_capacity(chosen.len());
        for at in chosen {
            out.push(
                *tie.tied
                    .get(at)
                    .ok_or_else(|| invariant("a chosen key past the tie"))?,
            );
        }
        Ok(Ok(out))
    }
}

/// The step as it was read, before it meets the total (L §5.13, §7.2).
struct StepRead {
    /// Its amount, above 0.
    amount: Amount,
    /// Whether it is a figure with no unit.
    bare: bool,
    /// As it prints.
    shown: Value,
}

impl StepRead {
    /// It in the unit of `total`. L §5.13, §3.2.
    ///
    /// # Errors
    ///
    /// `LOAD-UNIT` for a step whose unit doesn't convert to the total's.
    fn in_total(self, m: &Reality, total: &Amount) -> Result<StepIn, Stop> {
        let Some(q) = self.amount.in_unit(&total.unit)? else {
            return Err(refuse_load(
                Load::Unit,
                format!(
                    "prorata: the step {} and the total {} have different units",
                    self.shown.text(m).map_err(num_stop)?,
                    total_text(m, total)?
                ),
            ));
        };
        let figure = self.bare && whole_minor(m, &self.amount.value.q, &total.unit)?;
        Ok(StepIn {
            q,
            whole: self.amount.money || figure,
            shown: self.shown,
        })
    }
}

/// The step in the total's unit, whether it is a whole number of minor units, and the step as
/// refusals print it (L §5.13, §7.2).
struct StepIn {
    /// Its value in the total's unit.
    q: Num,
    /// Whether it is money, or a bare figure that is a whole number of the total's minor units.
    whole: bool,
    /// As it prints.
    shown: Value,
}

/// The key a member binds, by its stated number (refcore's `e2[b.var]`). L §5.13, §2.5.
fn bound_key(m: &Reality, p: &Prorata, env: &Env) -> Result<Value, Stop> {
    let [bind] = p.binds.as_slice() else {
        return Err(Stop::NotBuilt("prorata over a tuple of bindings"));
    };
    let var = env
        .get(&bind.var)
        .ok_or_else(|| invariant("a bound variable the scope lacks"))?;
    stated(m, var.value.clone())
}

/// The key k as the binding's keys are: a key literal (`q1`), or a key in a year form
/// (`2027` over `years`), resolved in the binding's domain as load resolves it (refcore's
/// load, `assign` of "the key of prorata"). L §2.1, §2.5, §5.13.
fn written_key(m: &Reality, p: &Prorata, k: Value) -> Result<Value, Stop> {
    let lit = if let Value::Word(text) = &k {
        Lit::Name(text.clone())
    } else if let Some(lit) = year_literal(&p.key, &k)? {
        lit
    } else {
        return Ok(k);
    };
    let [bind] = p.binds.as_slice() else {
        return Err(Stop::NotBuilt("prorata over a tuple of bindings"));
    };
    let Some(domain) = bind_domain(m, bind) else {
        return Ok(k);
    };
    let found = literal_key(m, &lit, &domain)?;
    Ok(found.as_ref().map_or(k, Value::of_key))
}

/// The total as refusals print it (refcore's `fmt` of the total). L §2.4.
fn total_text(m: &Reality, total: &Amount) -> Result<String, Stop> {
    total.clone().typed(m)?.text(m).map_err(num_stop)
}

/// The currency of a currency unit. L §3.2.
fn currency_id_of(m: &Reality, unit: &Unit) -> Result<crate::num::Currency, Stop> {
    let [(cur, 1)] = unit.terms() else {
        return Err(invariant("a total whose unit is no currency"));
    };
    currency_of(m, cur)
}

/// Whether `q`, in currency unit `unit`, is a whole number of its minor units (L §7.2 Its
/// type).
fn whole_minor(m: &Reality, q: &Num, unit: &Unit) -> Result<bool, Stop> {
    let [(cur, 1)] = unit.terms() else {
        return Ok(false);
    };
    let minor = m
        .currencies
        .get(cur)
        .ok_or_else(|| invariant("a currency load didn't declare"))?;
    Ok(q.checked_div(minor).map_err(num_stop)?.is_integer())
}

/// A split's error as its refusal. L §5.13, §8.4.
fn split_stop(error: SplitError) -> Stop {
    match error {
        SplitError::Weights => invariant("weights checked twice"),
        SplitError::NotWhole => invariant("a total off the step outside rest largest"),
        SplitError::Num(e) => num_stop(e),
    }
}

/// The share in its type, its error bound kept where it has one: money when the step is a whole
/// number of minor units, under `rest last` only when the total is money too; else a `num` of
/// the total's unit (refcore's `n._money`, check2.py's `t_prorata`). L §5.13.
fn share_value(
    m: &Reality,
    p: &Prorata,
    total: &Amount,
    step: &StepIn,
    share: Approx,
) -> Result<Value, Stop> {
    let money = step.whole && (p.rest != Rest::Last || total.money);
    if money && !whole_minor(m, &share.q, &total.unit)? {
        return Err(refuse_load(
            Load::Unit,
            format!(
                "prorata to money: the step {} is not a whole number of minor units",
                step.shown.text(m).map_err(num_stop)?
            ),
        ));
    }
    let share = Amount {
        value: share,
        unit: total.unit.clone(),
        money,
    };
    share.typed(m)
}

#[cfg(test)]
mod tests {
    use super::Splits;
    use crate::api::{Asks, Files, Given, Request, run};
    use crate::num::{Num, Weights};

    /// Totals that are money and a `num PLN` with an error bound, `lim` ≈ 200 ± 50 PLN and
    /// `ex` ≈ 27.18 ± 0.05 PLN, and the same total exact, split 1 : 2 : 3.
    const TOTALS: &str = r#"model totals
  tally 2
  on 2026-06-30
  start 2026-01-01
  end 2026-12-31

source s "invented"
unit PLN: currency minor 0.01
index ks = [k1, k2, k3]

input x: num
input five: num
input ten: num PLN
input p: money PLN
input flat: money PLN
input w[k in ks]: num

def cnt: int = sqrt(five) to 1
def lim: money PLN = p * cnt
def ex: num PLN = ten * (exp(x) to 0.01)
def kept: money PLN = prorata(lim, w[j] for j in ks, k3, minor(PLN), half-up, rest last)

ASK

version v
  cite s
  governs always
  known 2026-01-01
  x = 1 "s"
  five = 5 "s"
  ten = 10 PLN "s"
  p = 100.00 PLN "s"
  flat = 200.00 PLN "s"
  w[k1] = 1 "s"
  w[k2] = 2 "s"
  w[k3] = 3 "s"
"#;

    /// Ask `q: ask` of `TOTALS`, its value lines.
    fn values(ask: &str) -> Vec<String> {
        let text = TOTALS.replace("ASK", &format!("ask q: {ask}"));
        let given = vec![Given {
            path: "totals.tally".to_owned(),
            bytes: Some(text.into_bytes()),
        }];
        let answer = run(Files::new(given), &Request::new(Asks::Every)).expect("an answer");
        let values = answer.lines().iter().filter(|line| line.starts_with('q'));
        values.cloned().collect()
    }

    #[test]
    fn the_last_share_keeps_the_totals_error_bound() {
        // L §5.13 step 2: under `rest last` the last takes whatever remains of the total, which
        // nothing rounds, so it keeps the total's bound; the others' ends in their rounding
        // (§7.3; the gate's review B1, #268 item 39)
        assert_eq!(
            values("prorata(ex, w[j] for j in ks, k, minor(PLN), half-up, rest last) for k in ks"),
            [
                "q (k = k1): 4.53 PLN",
                "q (k = k2): 9.07 PLN",
                "q (k = k3): ≈ 13.6 PLN ± 0.05 PLN"
            ],
            "a num total"
        );
        assert_eq!(
            values("prorata(lim, w[j] for j in ks, k, minor(PLN), half-up, rest last) for k in ks"),
            [
                "q (k = k1): 33.33 PLN",
                "q (k = k2): 66.67 PLN",
                "q (k = k3): ≈ 100.00 PLN ± 50 PLN"
            ],
            "a money total: its shares are money"
        );
        assert_eq!(
            values("prorata(flat, w[j] for j in ks, k3, minor(PLN), half-up, rest last)"),
            ["q: 100.00 PLN"],
            "an exact total's last share is exact"
        );
        assert_eq!(
            values("prorata(lim, w[j] for j in ks, k3, minor(PLN), half-up, rest none)"),
            ["q: 100.00 PLN"],
            "a share rounded on its own is exact"
        );
        assert_eq!(
            values("prorata(lim, w[j] for j in ks, k3, minor(PLN), rest largest)"),
            ["q: 100.00 PLN"],
            "and so is one of whole steps"
        );
    }

    /// A split whose mode is refused, each other operand a hole in turn.
    const MODE: &str = r#"model mode
  tally 2
  on 2026-06-30
  start 2026-01-01
  end 2026-12-31

source s "invented"
unit PLN: currency minor 0.01
index ks = int 1..3

input w[k in ks]: num
input open_w[k in ks]: num
input tot: money PLN
input open_tot: money PLN
input open_k: key ks
input open_step: money PLN
input how[k in ks]: rounding
input z: int

ask a_total: prorata(open_tot, w[k] for k in ks, 2, minor(PLN), how[z], rest none)
ask b_weight: prorata(tot, open_w[k] for k in ks, 2, minor(PLN), how[z], rest last)
ask c_key: prorata(tot, w[k] for k in ks, open_k, minor(PLN), how[z], rest last)
ask d_step: prorata(tot, w[k] for k in ks, 2, open_step, how[z], rest last)
ask e_told: prorata(open_tot, w[k] for k in ks, 2, minor(PLN), how[1], rest none)

version v
  cite s
  governs always
  known 2026-01-01
  w[*] = 1
  open_w[*] = ? "w"
  tot = 100 PLN
  open_tot = ? "tot"
  open_k = ? "k"
  open_step = ? "step"
  how[*] = half-up
  z = 7
"#;

    #[test]
    fn a_refused_mode_refuses_the_split_whatever_else_is_a_hole() {
        // L §8: a refusal and a hole are refused, so the mode is read before a hole of the
        // total, a weight, the key or the step prints (tally 2.3.2, G2's review N1)
        let given = vec![Given {
            path: "mode.tally".to_owned(),
            bytes: Some(MODE.as_bytes().to_vec()),
        }];
        let answer = run(Files::new(given), &Request::new(Asks::Every)).expect("an answer");
        let lines = answer.lines().iter().filter(|line| !line.starts_with("  "));
        let lines: Vec<&str> = lines.map(String::as_str).collect();
        let key = "refused: RUN-KEY 7 is outside ks";
        assert_eq!(
            lines,
            [
                &format!("a_total: {key}"),
                &format!("b_weight: {key}"),
                &format!("c_key: {key}"),
                &format!("d_step: {key}"),
                "e_told: ?\"tot\" (open_tot)",
            ],
            "the mode's refusal"
        );
    }

    #[test]
    fn money_with_an_error_bound_is_a_money_total() {
        // L §5.13 step 2: a share under `rest last` is money when the total is, and money with
        // a bound is money (§3.2, §7.3; the gate's review B4)
        assert_eq!(values("kept"), ["q: ≈ 100.00 PLN ± 50 PLN"], "a money def");
        assert_eq!(
            values("prorata(lim, w[j] for j in ks, k, 1, half-up, rest last) for k in ks"),
            [
                "q (k = k1): 33.00 PLN",
                "q (k = k2): 67.00 PLN",
                "q (k = k3): ≈ 100.00 PLN ± 50 PLN"
            ],
            "a bare step of whole minor units"
        );
    }

    #[test]
    fn a_split_is_made_once_per_total_step_and_weights() {
        let mut splits = Splits::default();
        let thirds = Weights::new(vec![Num::int(1); 3]).expect("weights");
        let halves = Weights::new(vec![Num::int(1); 2]).expect("weights");
        let (total, step) = (Num::int(10), Num::int(1));
        let first = splits.made(&thirds, &total, &step).expect("split");
        let again = splits.made(&thirds, &total, &step).expect("split");
        assert_eq!((&first.at, first.place), (&again.at, again.place), "kept");
        let other = splits.made(&halves, &total, &step).expect("split");
        assert_eq!(other.place, 1, "other weights, another split");
        assert_eq!(splits.by.len(), 1, "one total and step");
        let kept = splits.kept(&first).expect("kept");
        assert!(
            kept.made.tie().is_some(),
            "one step left for three tied keys"
        );
        assert_eq!(kept.share(&[1], Some(1)), Ok(Num::int(4)), "the chosen key");
        assert_eq!(
            kept.share(&[1], Some(0)),
            Ok(Num::int(3)),
            "a key not chosen"
        );
        assert_eq!(kept.share(&[1], None), Ok(Num::zero()), "a key left out");
        assert_eq!(kept.shares.len(), 1, "the shares made once");
    }

    #[test]
    fn a_negative_total_is_a_split_of_its_own() {
        let mut splits = Splits::default();
        let thirds = Weights::new(vec![Num::int(1); 3]).expect("weights");
        let (plus, minus, step) = (Num::int(10), Num::int(-10), Num::int(1));
        let up = splits.made(&thirds, &plus, &step).expect("split");
        let down = splits.made(&thirds, &minus, &step).expect("split");
        assert_ne!(up.at, down.at, "the sign is part of what finds a split");
        let kept = splits.kept(&down).expect("kept");
        assert_eq!(
            kept.share(&[0], Some(0)),
            Ok(Num::int(-4)),
            "the negative's"
        );
    }
}
