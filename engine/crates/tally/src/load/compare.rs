//! Load's checker, its comparisons: two sides typed and compared, `pos(k)` guards, key-list variables and period literals as keys, and membership.
//! Spec: L §7.1 and §5.11 (a comparison's sides, `pos(k) > n` a guard of the def's key
//! arithmetic), §2.5 (a bare key takes the other side's index; a period literal a key of a
//! period index of its granularity), §2.1 and §4.2 (a key-list variable as an int or a year,
//! keys as values), §3.1 and §3.2 (what compares: numbers of like units, bools, texts, codes,
//! month-days, records), §5.7 (membership; things compare only by == and !=), §8.3
//! (`LOAD-UNIT`, `LOAD-KEY`, `LOAD-LIMIT`), §8.4.
//! Twin: engine/tools/refcore/check.py (`t_cmp` with its guard, `kl_value`, `compare` with its
//! literal, number and last arms, `t_in`).
//! Invariants: the checks run in refcore's order; `Unseen` on either side gives `Unseen` and
//! refuses nothing; a four-digit literal's reading is decided where refcore decides it.

use super::across::bare;
use super::check::{Checker, Figure, Reading, Scope, Var, VarDom};
use super::ops::key_digits;
use super::texts::cmp_sign;
use super::types::{
    Operand, Typed, converts, is_date, key_pk, key_value_kind, list_number, lit_rule, no_order,
    number_key, numcls, period_kind, refused, uerr, unit_of,
};
use crate::base::Load;
use crate::model::{Domain, KindSpec, NameKind, PeriodWord, Reality, Ty, Unit};
use crate::syntax::{CmpOp, Expr, In, Lit, NodeNo, Stop};
use crate::time::PeriodKind;

impl Checker {
    /// Keeps for the run, at the comparison `no`, the type of the side its written `none`
    /// stands beside: a key past its index's end is refused there (tally 2.3.2). L §4.2 Keys
    /// and periods.
    pub(super) fn keep_beside_none(&mut self, no: NodeNo, sides: &(Ty, Ty)) -> Result<(), Stop> {
        if let (ty, Ty::None) | (Ty::None, ty) = sides {
            self.types.set(no, ty.clone())?;
        }
        Ok(())
    }

    /// A comparison: its sides typed, a bare key or figure taking the other side's type,
    /// then compared (refcore's `t_cmp`). L §7.1, §5.11.
    pub(super) fn cmp(
        &mut self,
        m: &Reality,
        scope: &Scope,
        (l, op, r, no): &(Expr, CmpOp, Expr, NodeNo),
        depth: u32,
    ) -> Typed {
        let sides = self.cmp_sides(m, scope, l, *op, r, depth)?;
        self.keep_beside_none(*no, &sides)?;
        Ok(Ty::Bool)
    }

    /// A comparison typed as [`Self::cmp`] types it, giving its two sides' types, a bare key
    /// resolved by the other side's (refcore's `t_cmp`, the `_t` it leaves on each side).
    /// L §7.1, §5.11, §2.5.
    pub(super) fn cmp_sides(
        &mut self,
        m: &Reality,
        scope: &Scope,
        l: &Expr,
        op: CmpOp,
        r: &Expr,
        depth: u32,
    ) -> Result<(Ty, Ty), Stop> {
        let left = self.operand(m, &beside_key(scope, l, r)?, l, None, depth)?;
        self.sides_from(m, scope, (l, left), op, r, depth)
    }

    /// A comparison whose left side is typed `left` already, its right side typed beside it
    /// (refcore's `t_pair`). L §7.1, §5.11, §2.5.
    fn sides_from(
        &mut self,
        m: &Reality,
        scope: &Scope,
        (l, mut left): (&Expr, Operand),
        op: CmpOp,
        r: &Expr,
        depth: u32,
    ) -> Result<(Ty, Ty), Stop> {
        let mut right_scope = beside_key(scope, r, l)?;
        if let Expr::Lit(Lit::Num(n)) = r
            && n.whole
            && n.unit.is_none()
            && let Expr::Call(call) = l
            && call.name == "pos"
        {
            key_digits(n)?;
            self.pos_guard(scope, call.args.first(), n)?;
            right_scope.allow_lit = true;
        }
        let open = |t: &Ty| matches!(t, Ty::KeyLit(_) | Ty::Flex(_) | Ty::Year4);
        let expect = (!open(&left.ty)).then(|| left.ty.clone());
        let right = self.operand(m, &right_scope, r, expect.as_ref(), depth)?;
        if open(&left.ty) && !matches!(right.ty, Ty::KeyLit(_)) {
            left = self.operand(m, &beside_key(scope, l, r)?, l, Some(&right.ty), depth)?;
        }
        if listed_literal(m, scope, l, r)? || listed_literal(m, scope, r, l)? {
            return Ok((left.ty, right.ty));
        }
        let (lt, rt) = self.compare(m, scope, op, &left, &right)?;
        Ok((lt.unwrap_or(left.ty), rt.unwrap_or(right.ty)))
    }

    /// `pos(k) > n` in a def: `n` an offset of the def's key arithmetic on `k` (refcore's
    /// `t_cmp`, its guard). L §7.1, §5.11.
    fn pos_guard(
        &self,
        scope: &Scope,
        arg: Option<&Expr>,
        n: &crate::syntax::Number,
    ) -> Result<(), Stop> {
        let Some(offsets) = self.offsets_of(&scope.item) else {
            return Ok(());
        };
        let ruled = matches!(
            scope.stands,
            super::check::Stands::Rule | super::check::Stands::At
        );
        if !ruled || super::types::is_inline(&n.value) {
            return Ok(());
        }
        let held = match (arg, n.value.to_i64()) {
            (Some(Expr::Name(var)), Some(v)) => {
                offsets.get(var).is_some_and(|set| set.contains(&v))
            }
            (Some(_) | None, Some(_) | None) => false,
        };
        if held {
            return Ok(());
        }
        Err(refused(
            Load::Literal,
            format!(
                "figure {} in a rule; make it a row (a guard holds only an offset of the key arithmetic it protects)",
                n.text
            ),
        ))
    }

    /// A key-list variable outside a key position: a key of the index the other side names,
    /// else an int or a year by its keys (refcore's `kl_value`). L §2.5, §4.2, §2.1.
    pub(super) fn kl_value(
        &mut self,
        m: &Reality,
        scope: &Scope,
        side: &Operand,
        use_as: Reading,
        other: Option<&Ty>,
    ) -> Result<Option<Ty>, Stop> {
        let Some(var) = side.var.as_ref().and_then(|v| scope.vars.get(v)) else {
            return Ok(None);
        };
        if !matches!(var.ty, Ty::KeyList) {
            return Ok(None);
        }
        if let Some(Ty::Key(ix)) = other
            && m.indexes.get(ix).is_some()
        {
            let domain = Domain::Index(ix.clone());
            let var = var.clone();
            self.fix_list(m, scope, &var, &domain)?;
            return Ok(Some(Ty::Key(ix.clone())));
        }
        let all_int = var
            .keylist
            .iter()
            .all(|k| matches!(k, Lit::Num(n) if n.whole && n.unit.is_none()));
        if var.keylist.is_empty() || !all_int {
            return Ok(None);
        }
        let ty = match use_as {
            Reading::Year => {
                if !var
                    .keylist
                    .iter()
                    .all(|k| matches!(k, Lit::Num(n) if n.four))
                {
                    return Ok(None);
                }
                Ty::Period(PeriodWord::Year)
            }
            Reading::Int => Ty::Int,
        };
        self.kl_uses.push(super::check::KeyListUse {
            var: var.id,
            name: var.name.clone(),
            reading: use_as,
            at: scope.at.clone(),
        });
        Ok(Some(ty))
    }

    /// Two typed sides compared with `op`, giving the type a side takes where its period
    /// literal is the other side's key (refcore's `compare`). L §2.5, §3.2, §4.2, §5.7.
    fn compare(
        &mut self,
        m: &Reality,
        scope: &Scope,
        op: CmpOp,
        left: &Operand,
        right: &Operand,
    ) -> Result<(Option<Ty>, Option<Ty>), Stop> {
        let mut lt = left.ty.clone();
        let mut rt = right.ty.clone();
        if matches!(lt, Ty::KeyList)
            && let Some(t) = self.kl_value(m, scope, left, Reading::Int, Some(&rt))?
        {
            lt = t;
        }
        if matches!(rt, Ty::KeyList)
            && let Some(t) = self.kl_value(m, scope, right, Reading::Int, Some(&lt))?
        {
            rt = t;
        }
        let (lk, rk) = (lt.word(), rt.word());
        let eq = matches!(op, CmpOp::Eq | CmpOp::Ne);
        if lk == "unseen" || rk == "unseen" || lk == "none" || rk == "none" {
            return Ok((None, None));
        }
        if !eq {
            no_order(m, &lt, "an order")?;
            no_order(m, &rt, "an order")?;
        }
        if lk == "never" || rk == "never" {
            let other = if lk == "never" { &rt } else { &lt };
            if matches!(other, Ty::Date | Ty::Never) || key_value_kind(m, other) == Some("date") {
                return Ok((None, None));
            }
            return Err(uerr(format!(
                "never is a date; compared with {}",
                other.show()
            )));
        }
        // a period literal that is the other side's key takes its type (refcore's `side._t`)
        if self.period_literal(m, scope, left, &lt, &rt)? {
            return Ok((Some(rt), None));
        }
        if self.period_literal(m, scope, right, &rt, &lt)? {
            return Ok((None, Some(lt)));
        }
        if lk == "year4" || rk == "year4" {
            let (side, other) = if lk == "year4" {
                (left, &rt)
            } else {
                (right, &lt)
            };
            let year = matches!(other, Ty::Period(PeriodWord::Year))
                || key_pk(m, other) == Some(PeriodKind::Year);
            if year {
                self.decide(side.year4, Reading::Year);
                return Ok((None, None));
            }
            if matches!(numcls(m, other), Some("int" | "num" | "flex")) {
                self.decide(side.year4, Reading::Int);
                return Ok((None, None));
            }
            self.year4_now(side.year4, Reading::Int)?;
            return Err(uerr(format!("{} compared with {}", lt.show(), rt.show())));
        }
        compare_rest(m, op, &lt, &rt).map(|()| (None, None))
    }

    /// A period literal compared with a key of a period index of its granularity is that
    /// index's key, bracketed or as both arms of an `if`, each arm its key or `LOAD-KEY`
    /// (refcore's `compare`, its literal arm; G3's review B4). L §2.5 Keys, §7.1.
    pub(super) fn period_literal(
        &mut self,
        m: &Reality,
        scope: &Scope,
        side: &Operand,
        t: &Ty,
        other: &Ty,
    ) -> Result<bool, Stop> {
        let Ty::Key(ix) = other else {
            return Ok(false);
        };
        let Some(index) = m.indexes.get(ix) else {
            return Ok(false);
        };
        let Some(lits) = &side.arms else {
            return Ok(false);
        };
        let mut shared: Option<PeriodKind> = None;
        for lit in lits {
            let gran = match lit {
                Lit::Num(_) if matches!(t, Ty::Year4) => PeriodKind::Year,
                Lit::Month(..) if matches!(t, Ty::Period(_)) => PeriodKind::Month,
                Lit::Quarter(..) if matches!(t, Ty::Period(_)) => PeriodKind::Quarter,
                Lit::Num(_)
                | Lit::Month(..)
                | Lit::Quarter(..)
                | Lit::Day(_)
                | Lit::MonthDay(..)
                | Lit::Key(_)
                | Lit::Cur(_)
                | Lit::Bool(_)
                | Lit::Inf { .. }
                | Lit::Nominal(_)
                | Lit::Name(_) => return Ok(false),
            };
            if shared.is_some_and(|before| before != gran) {
                // arms of two granularities are no one period's key
                return Ok(false);
            }
            shared = Some(gran);
        }
        let periodic = matches!(
            index.period,
            Some(PeriodKind::Year | PeriodKind::Quarter | PeriodKind::Month)
        );
        if !periodic || shared.is_none() || index.period != shared {
            return Ok(false);
        }
        if let Some(entry) = side.year4 {
            let at = self.year4.get(entry).map(|y| y.scope.clone());
            if let Some(at) = at {
                lit_rule(&at, Figure::Date, "", None)?;
            }
            if let Some(y) = self.year4.get_mut(entry) {
                y.keyed = true;
            }
        } else if shared == Some(PeriodKind::Year) {
            // a year reached through brackets or an `if`'s arms is a date as the bare one is,
            // under the date figure's literal rule: in a rule, `LOAD-LITERAL` (L §2.5 Keys,
            // §7.1; tally 2.3.1 statement G, refcore's `reach_leaves` with each leaf's rule)
            lit_rule(scope, Figure::Date, "", None)?;
        }
        for lit in lits {
            super::keyed::resolve_lit(m, scope, &lit.expr(), &Domain::Index(ix.clone()))?;
        }
        Ok(true)
    }

    /// `x in K`, `x in [a, b]`, each member typed as `x == a` types it, `d in dates` (refcore's
    /// `t_in`). L §5.7, §5.11 Logic.
    pub(super) fn membership(
        &mut self,
        m: &Reality,
        scope: &Scope,
        test: &In,
        depth: u32,
    ) -> Typed {
        let member = self.operand(m, scope, &test.member, None, depth)?;
        let mut lt = member.ty.clone();
        if let Some(on) = &test.on {
            let ot = self.expr(m, scope, on, None, depth)?;
            if !is_date(m, &ot) {
                return Err(uerr(format!(
                    "on of a membership test is {}, not a date",
                    ot.show()
                )));
            }
        }
        if let Expr::Name(id) = &test.set
            && !scope.is_var(id)
        {
            match m.names.kind(id) {
                Some(NameKind::Kind) => {
                    if matches!(lt, Ty::KeyLit(_)) {
                        lt =
                            self.expr(m, scope, &test.member, Some(&Ty::Key(id.clone())), depth)?;
                    }
                    let thing = matches!(&lt, Ty::Key(k) if m.kinds.get(k).is_some());
                    if !thing && !matches!(lt, Ty::Unseen) {
                        return Err(uerr(format!("membership of {} in kind {id}", lt.show())));
                    }
                    return Ok(Ty::Bool);
                }
                Some(NameKind::Index) => {
                    return Err(uerr(format!(
                        "membership in index {id}: x in K is defined for a kind or a list (§5.7)"
                    )));
                }
                Some(_) | None => {}
            }
        }
        if let Some(items) = test.members() {
            for item in items {
                let left = member.clone();
                self.sides_from(m, scope, (&test.member, left), CmpOp::Eq, item, depth)?;
            }
            return Ok(Ty::Bool);
        }
        let rt = self.expr(m, scope, &test.set, None, depth)?;
        if matches!(rt, Ty::Dates) && is_date(m, &lt) {
            return Ok(Ty::Bool);
        }
        if matches!(rt, Ty::List(_) | Ty::Unseen) || matches!(lt, Ty::Unseen) {
            return Ok(Ty::Bool);
        }
        Err(uerr(format!(
            "membership of {} in {}",
            lt.show(),
            rt.show()
        )))
    }
}

/// The variable over a written key list or a stepped range that `e` is, bracketed or not.
/// L §2.5 Keys.
fn numbered_var(scope: &Scope, e: &Expr) -> Option<Var> {
    let Expr::Name(name) = bare(e) else {
        return None;
    };
    let var = scope.vars.get(name)?;
    matches!(var.dom, VarDom::List | VarDom::Range).then(|| var.clone())
}

/// The scope side `side` of a comparison is typed in: a number beside a key of a list or a
/// stepped range is a key literal of it, whatever its digits or unit. L §7.1, §2.5 Keys (tally
/// 2.3.2, ruling 58).
fn beside_key(scope: &Scope, side: &Expr, other: &Expr) -> Result<Scope, Stop> {
    let mut typed_in = scope.clone();
    if numbered_var(scope, other).is_some() && number_key(side)?.is_some() {
        typed_in.allow_lit = true;
    }
    Ok(typed_in)
}

/// Whether `side` is a number beside `other`, a key of a written list, which must hold it:
/// `LOAD-KEY` for one it lacks. A figure a rule may write anywhere, 0, 1 or -1, beside a list of
/// integers stays a figure. L §2.5 Keys, §7.1 (tally 2.3.2, ruling 58).
fn listed_literal(m: &Reality, scope: &Scope, side: &Expr, other: &Expr) -> Result<bool, Stop> {
    let Some(var) = numbered_var(scope, other).filter(|var| !var.listed.is_empty()) else {
        return Ok(false);
    };
    let Some(Lit::Num(n)) = list_number(scope, side)? else {
        return Ok(false);
    };
    let whole = |lit: &Lit| matches!(lit, Lit::Num(k) if k.whole && k.unit.is_none());
    let figure = n.whole && n.unit.is_none() && super::types::is_inline(&n.value);
    if figure && !var.keylist.is_empty() && var.listed.iter().all(whole) {
        return Ok(false);
    }
    let domain = Domain::List(var.listed.clone());
    super::keyed::resolve_lit(m, scope, &Expr::Lit(Lit::Num(n)), &domain)?;
    Ok(true)
}

/// The comparison of two typed sides past the four-digit and the period-literal arms
/// (refcore's `compare`, its rest). L §3.1, §3.2, §4.2, §5.7.
fn compare_rest(m: &Reality, op: CmpOp, lt: &Ty, rt: &Ty) -> Result<(), Stop> {
    let (lk, rk) = (lt.word(), rt.word());
    let eq = matches!(op, CmpOp::Eq | CmpOp::Ne);
    if let (Some(ka), Some(kb)) = (numcls(m, lt), numcls(m, rt)) {
        return compare_numbers(lt, rt, ka, kb);
    }
    if is_date(m, lt) && is_date(m, rt) {
        return Ok(());
    }
    if let (Ty::Tuple(a), Ty::Tuple(b)) = (lt, rt)
        && eq
        && a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|pair| matches!(pair, (Ty::Key(x), Ty::Key(y)) if x == y))
    {
        // the tuple argmin, argmax, first or last returns is its keys: it compares with ==
        // and != key by key (L §5.11's aggregate paragraph; tally 2.3.1 S6, Q1.11)
        return Ok(());
    }
    let pa = if lk == "period" || lk == "key" {
        period_kind(m, lt)
    } else {
        None
    };
    let pb = if rk == "period" || rk == "key" {
        period_kind(m, rt)
    } else {
        None
    };
    let periodic = lk == "period"
        || rk == "period"
        || key_value_kind(m, lt) == Some("period")
        || key_value_kind(m, rt) == Some("period");
    if periodic {
        if pa.is_some() && pa == pb {
            return Ok(());
        }
        return Err(uerr(format!("{} and {} compared", lt.show(), rt.show())));
    }
    if (lk == "unitkey" || rk == "unitkey") && eq {
        let other = if lk == "unitkey" { rt } else { lt };
        let unit_kind =
            matches!(other, Ty::Key(k) if m.kinds.get(k).is_some_and(|k| k.spec == KindSpec::Unit));
        if matches!(other, Ty::UnitKey) || unit_kind {
            return Ok(());
        }
    }
    if let (Ty::Key(a), Ty::Key(b)) = (lt, rt) {
        if a == b {
            return Ok(());
        }
        if m.kinds.get(a).is_some()
            && m.kinds.get(b).is_some()
            && (m.subtree(b).contains(a) || m.subtree(a).contains(b))
        {
            return Ok(());
        }
        return Err(refused(Load::Key, format!("keys of {a} and {b} compared")));
    }
    compare_plain(op, lt, rt)
}

/// Two numbers compared (refcore's `compare`, its number arm). L §3.2.
fn compare_numbers(lt: &Ty, rt: &Ty, ka: &str, kb: &str) -> Result<(), Stop> {
    if ka == "dyn" || kb == "dyn" {
        return Ok(());
    }
    if let (Ty::Key(a), Ty::Key(b)) = (lt, rt) {
        if a != b {
            return Err(refused(Load::Key, format!("keys of {a} and {b} compared")));
        }
        return Ok(());
    }
    if ka == "flex" || kb == "flex" {
        return Ok(());
    }
    if ka == "rate" || kb == "rate" {
        if ka == kb {
            return Ok(());
        }
        return Err(uerr(format!("{} and {} compared", lt.show(), rt.show())));
    }
    let differ = || {
        uerr(format!(
            "{} and {} have different units",
            lt.show(),
            rt.show()
        ))
    };
    if let (Ty::Money(a), Ty::Money(b)) = (lt, rt)
        && a != b
    {
        return Err(differ());
    }
    let measured = |k: &str| k == "num" || k == "money";
    let au = if measured(ka) {
        unit_of(lt)?
    } else {
        Unit::one()
    };
    let bu = if measured(kb) {
        unit_of(rt)?
    } else {
        Unit::one()
    };
    if !converts(&au, &bu)? {
        return Err(differ());
    }
    Ok(())
}

/// Bools, texts, codes, month-days, key literals and records compared (refcore's `compare`,
/// its last arms). L §3.1, §2.5, §8.4.
fn compare_plain(op: CmpOp, lt: &Ty, rt: &Ty) -> Result<(), Stop> {
    let eq = matches!(op, CmpOp::Eq | CmpOp::Ne);
    let (lk, rk) = (lt.word(), rt.word());
    if lk == "bool" && rk == "bool" {
        return Ok(());
    }
    if lk == "text" && rk == "text" {
        if !eq {
            return Err(uerr(
                "text is ordered by nothing; only == and != compare it".to_owned(),
            ));
        }
        return Ok(());
    }
    if let (Ty::Code(a), Ty::Code(b)) = (lt, rt)
        && a == b
    {
        if !eq {
            return Err(uerr("codes compare only with == and !=".to_owned()));
        }
        return Ok(());
    }
    if lk == "mmdd" && rk == "mmdd" {
        if !eq {
            return Err(uerr(format!(
                "{} orders month-days: they compare with == and != only",
                cmp_sign(op)
            )));
        }
        return Ok(());
    }
    for side in [lt, rt] {
        if let Ty::KeyLit(written) = side {
            return Err(refused(
                Load::Key,
                format!("ambiguous key {written}: nothing names its index"),
            )
            .naming(written));
        }
    }
    if lk == "record" || rk == "record" {
        return Err(uerr(
            "a comparison of two records (compare their fields)".to_owned(),
        ));
    }
    Err(uerr(format!("{} and {} compared", lt.show(), rt.show())))
}

#[cfg(test)]
mod tests {
    use crate::api::{Asks, Files, Given, Request, run};

    /// The tuple `argmin` and `first` return (the writer's `tuple.tally`, tally 2.3.1 S6).
    const TUPLE: &str = r#"model tuple
  tally 2
  on 2026-10-18
  start 2026-01-01
  end 2026-12-31

source s "s"
unit PLN: currency minor 0.01
index ks = [k1, k2, k3]
index js = [j1, j2]
input v[k in ks, j in js]: money PLN

ask t1: argmin(v[k, j] for k in ks, j in js) == argmax(v[k, j] for k in ks, j in js)
ask t2: argmin(v[k, j] for k in ks, j in js) != argmax(v[k, j] for k in ks, j in js)
ask t3: argmin(v[k, j] for k in ks, j in js) == argmin(v[k, j] for k in ks, j in js)
ask t4: v[argmin(v[k, j] for k in ks, j in js)]
ask t5: v[first(k in ks, j in js where v[k, j] > v[k2, j1])]

version ver
  cite s
  governs always
  known 2026-01-01
  v[k1, j1] = 5.00 PLN "s"
  v[k1, j2] = 7.00 PLN "s"
  v[k2, j1] = 3.00 PLN "s"
  v[k2, j2] = 9.00 PLN "s"
  v[k3, j1] = 4.00 PLN "s"
  v[k3, j2] = 6.00 PLN "s"
"#;

    /// Every ask's first line.
    fn heads(text: &str) -> Vec<String> {
        let given = vec![Given {
            path: "tuple.tally".to_owned(),
            bytes: Some(text.as_bytes().to_vec()),
        }];
        let lines = run(Files::new(given), &Request::new(Asks::Every))
            .expect("an answer")
            .lines()
            .to_vec();
        lines.into_iter().filter(|l| !l.starts_with(' ')).collect()
    }

    #[test]
    fn a_returned_tuple_compares_and_stands_in_key_positions() {
        // L §5.11's aggregate paragraph: compared with == and != key by key, and the keys
        // of a read of the same indexes
        assert_eq!(
            heads(TUPLE),
            [
                "t1: false",
                "t2: true",
                "t3: true",
                "t4: 3.00 PLN",
                "t5: 5.00 PLN"
            ],
            "each tuple as its keys"
        );
    }

    #[test]
    fn a_returned_tuple_that_is_a_hole_keys_the_read_as_that_hole() {
        // L §8.1 (G3's review B1): the tuple's hole is the read's, the other asks stand
        let text = TUPLE.replace("v[k1, j2] = 7.00 PLN", "v[k1, j2] = ?\"which v?\"");
        let lines = heads(&text);
        assert_eq!(
            lines.get(3).map(String::as_str),
            Some("t4: ?\"which v?\" (v[k1, j2])"),
            "t4 is the argmin's hole"
        );
        assert_eq!(lines.len(), 5, "every ask answers");
    }

    #[test]
    fn a_bracketed_tuple_or_an_ifs_tuples_key_the_read() {
        // L §2.5 Keys (G3's review B2): brackets and an `if`'s arms stand where the whole does
        let t4 = "ask t4: v[argmin(v[k, j] for k in ks, j in js)]";
        let bracketed = TUPLE.replace(t4, "ask t4: v[(argmin(v[k, j] for k in ks, j in js))]");
        assert_eq!(
            heads(&bracketed).get(3).map(String::as_str),
            Some("t4: 3.00 PLN"),
            "bracketed"
        );
        let arms = TUPLE.replace(
            t4,
            "ask t4: v[if true then argmin(v[k, j] for k in ks, j in js) else \
             argmax(v[k, j] for k in ks, j in js)]",
        );
        assert_eq!(
            heads(&arms).get(3).map(String::as_str),
            Some("t4: 3.00 PLN"),
            "an if's arms"
        );
    }

    #[test]
    fn a_tuple_of_other_indexes_is_still_refused() {
        // only keys of the same indexes, in their order: (key ks, key js) against (js, ks)
        let text = TUPLE.replace(
            "== argmax(v[k, j] for k in ks, j in js)",
            "== argmax(v[k, j] for j in js, k in ks)",
        );
        let first = heads(&text).into_iter().next();
        assert_eq!(
            first.as_deref(),
            Some(
                "refused: LOAD-UNIT (key ks, key js) and (key js, key ks) compared (tuple.tally:13)"
            ),
            "a tuple of other key types"
        );
    }

    /// Keys of a quarter grid of months and of a year grid by 3, and a read over the first.
    const PERIODS: &str = r#"model periods
  tally 2
  on 2026-10-25
  start 2026-01-01
  end 2026-12-31

source s "s"
index qs = month 2026-01..2026-12 by 3
index ys = year 2020..2030 by 3
input qk: key qs
input yk: key ys
input b: bool
input vv[q in qs]: int

ask n1: check qk == (if b then 2026-10 else 2026-07)
ask n2: check yk == (2029)
ask n3: vv[if b then 2026-07 else 2026-10]

version ver
  cite s
  governs always
  known 2026-01-01
  qk = 2026-04 "s"
  yk = 2026 "s"
  b = true "s"
  vv[2026-07] = 3 "s"
  vv[2026-10] = 4 "s"
"#;

    #[test]
    fn a_period_literal_reaches_through_brackets_and_an_ifs_arms() {
        // L §2.5 Keys (G3's review B4): each is the grid's key, so `check` differs by keys
        assert_eq!(
            heads(PERIODS),
            [
                "n1: differs: qk = 2026-04, (if b then 2026-10 else 2026-07) = 2026-10, \
                 difference -2",
                "n2: differs: yk = 2026, (2029) = 2029, difference -1",
                "n3: 3",
            ],
            "the steps of each grid"
        );
    }

    #[test]
    fn an_off_grid_arm_or_bracketed_year_is_no_key() {
        // L §2.5 Keys (G3's review B4, note 7): an arm off the grid is a literal of no key
        for (ask, refusal) in [
            (
                "ask n3: vv[if b then 2026-08 else 2026-10]",
                "refused: LOAD-KEY 2026-08 is not a key of qs (tuple.tally:17)",
            ),
            (
                "ask n3: check qk == (if b then 2026-10 else 2026-08)",
                "refused: LOAD-KEY 2026-08 is not a key of qs (tuple.tally:17)",
            ),
            (
                "ask n3: check yk == (2028)",
                "refused: LOAD-KEY 2028 is not a key of ys (tuple.tally:17)",
            ),
        ] {
            let text = PERIODS.replace("ask n3: vv[if b then 2026-07 else 2026-10]", ask);
            assert_eq!(
                heads(&text).first().map(String::as_str),
                Some(refusal),
                "{ask}"
            );
        }
    }

    #[test]
    fn a_year_a_rule_gives_a_year_key_is_a_date() {
        // L §7.1 (tally 2.3.2, ruling 57): alone, in brackets, in an `if`'s arm or a record's
        // field; an ask's pin and a row write it, as `yk`'s row does
        for rule in [
            "def z: key ys = 2029",
            "def z: key ys = (2029)",
            "def z: key ys = if b then 2029 else yk",
            "def z: (k key ys, n int) = (k: 2029, n: 1)",
        ] {
            let text = PERIODS.replace(
                "ask n3: vv[if b then 2026-07 else 2026-10]",
                &format!("{rule}\nask n3: z"),
            );
            assert_eq!(
                heads(&text).first().map(String::as_str),
                Some("refused: LOAD-LITERAL a date in a rule; make it a version (tuple.tally:17)"),
                "{rule}"
            );
        }
        let pinned = PERIODS.replace(
            "ask n3: vv[if b then 2026-07 else 2026-10]",
            "ask n3: yk with yk = 2029",
        );
        assert!(
            heads(&pinned).contains(&"n3: 2029".to_owned()),
            "a pin's value: {:?}",
            heads(&pinned)
        );
    }

    #[test]
    fn a_year_reached_through_brackets_or_arms_in_a_rule_is_a_date() {
        // L §2.5 Keys, §7.1 (statement G): beside a year key it is a date, so a rule refuses it
        for rule in [
            "def z: bool = yk == (2029)",
            "def z: bool = yk == (if b then 2029 else 2026)",
            "def z: bool = (if b then 2029 else 2026) == yk",
        ] {
            let text = PERIODS.replace(
                "ask n3: vv[if b then 2026-07 else 2026-10]",
                &format!("{rule}\nask n3: z"),
            );
            assert_eq!(
                heads(&text).first().map(String::as_str),
                Some("refused: LOAD-LITERAL a date in a rule; make it a version (tuple.tally:17)"),
                "{rule}"
            );
        }
    }
}
