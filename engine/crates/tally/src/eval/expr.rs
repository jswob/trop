//! The evaluator's walk over an expression: one arm per node kind, each calling the step that computes it.
//! Spec: E §3.2 (a tree-walk over the resolved tree); L §2.5 (names: a bound variable, an item,
//! a key literal, a movement instance by its move and keys), §3.1 (the absences), §3.2 (inline figures), §5.11 (logic under Kleene
//! rules, `if` with a hole condition), §5.14 (a movement's fields and kind, `in` over a
//! movement kind, movements equal by identity), §5.19 (`covered`), §4.1 (a keyed place
//! `name[keys]`), §8.1 (holes spread), §8.4 (`RUN-NONE`).
//! Twin: engine/tools/refcore/evaluate.py (`ev`, `e_num`, `e_name`, `e_index`, `e_field`,
//! `read`, `binop`, `e_not`, `e_and`, `e_or`, `e_if`, `e_cmp`, `compare`, `e_in`, `e_record`)
//! and mreads.py (`m_mv_field`, `m_mv_kind_in`, `m_c_covered`, `m_e_moveref`); moves.py
//! (`m_find_inst`).
//! Invariants: an operation that meets a hole is the hole of its operands' questions (the hole
//! module's one rule); `none` only compares; every node kind S doesn't build stops `NotBuilt`.

use core::cmp::Ordering;

use super::aggregate::a_terms_refusal;
use super::arith::{
    Op, Test, arith, compare, compare_factor, finish, negate, operand, picked, same_value,
};
use super::ids::Keys;
use super::keys::{Given, lacks_at_run, literal_key};
use super::partial;
use super::state::{
    Ctx, Engine, Env, Figures, invariant, not_typed, num_stop, refuse, refuse_load, unit_stop,
};
use super::time_arith::{duration, keys_differ};
use super::trace::Kind as TraceKind;
use super::windows::{as_window, unlisted, window_arith, window_compare};
use super::years::{as_year, period_like, period_literal, year_literal};
use crate::base::{Load, Refusal, Run};
use crate::book::inst_ref;
use crate::hole::{Hole, spread};
use crate::model::{
    BindInfo, Class, Code, DefId, Domain, InputId, KeyVal, MvRef, MvSrc, Name, NameKind, Number,
    Reality, Shown, Ty, Unit, Value, currency_id, num_money,
};
use crate::read::{Asked, member_span};
use crate::syntax::{
    AddOp, CmpOp, Expr, Field, FieldValue, In, Key, Lit, LoadType, MulOp, Postfix, Step, Stop,
};
use crate::time::Period;

impl Engine {
    /// The value of expression `e` in scope `env` and context `ctx` (refcore's `ev`). E §3.2.
    ///
    /// # Errors
    ///
    /// The refusals of L §8.4 the expression meets; `NotBuilt` for a node S doesn't build.
    pub(crate) fn ev(&mut self, m: &Reality, e: &Expr, env: &Env, ctx: Ctx) -> Result<Value, Stop> {
        #[cfg(feature = "counters")]
        self.counts.add(crate::Unit::Ev);
        let v = self.node(m, e, env, ctx);
        // under a `partial` line a hole stays linear only through L §5.18's operations
        let v = if ctx.partial {
            v.map(|x| partial::partial_value(m, e, env, ctx, x))
        } else {
            v
        };
        #[cfg(feature = "counters")]
        if let Ok(Value::Number(_) | Value::Money(_)) = &v {
            self.counts.add(crate::Unit::NumResult);
        }
        v
    }

    /// One node's value, by its kind (refcore's `ev`). E §3.2.
    fn node(&mut self, m: &Reality, e: &Expr, env: &Env, ctx: Ctx) -> Result<Value, Stop> {
        match e {
            Expr::Lit(lit) => literal(m, lit, env.figures),
            Expr::Str(s) => Ok(Value::Text(s.clone())),
            Expr::Name(name) => self.name(m, name, env, ctx),
            Expr::None => Ok(Value::None),
            Expr::Never => Ok(Value::Never),
            Expr::Cut => Ok(Value::Day(ctx.cut)),
            Expr::If(parts, kept) => self.choice(m, parts, kept, env, ctx),
            Expr::Or(terms) => self.logic(m, terms, Logic::Any, env, ctx),
            Expr::And(terms) => self.logic(m, terms, Logic::All, env, ctx),
            Expr::Not(x) => self.not(m, x, env, ctx),
            Expr::Cmp(c) => self.comparison(m, (e, c), env, ctx),
            Expr::In(x) => self.membership(m, (e, x), env, ctx),
            Expr::Sum(first, rest) => self.sum(m, first, rest, env, ctx),
            Expr::Prod(first, rest) => self.product(m, first, rest, env, ctx),
            Expr::Neg(x) => self.minus(m, x, env, ctx),
            Expr::Post(base, posts) => self.post(m, base, posts, env, ctx),
            Expr::Call(call) => self.call(m, call, env, ctx),
            Expr::Paren(x) => self.ev(m, x, env, ctx),
            Expr::Record(fields) => self.record(m, fields, env, ctx),
            Expr::List(items) => self.list(m, items, env, ctx),
            Expr::Agg(agg) => self.aggregate(m, agg, env, ctx),
            Expr::LegOf(..) => Err(Stop::NotBuilt("a leg's amount of a party or a batch")),
            Expr::To(inner, step) => self.stepped(m, e, (inner, step), env, ctx),
            Expr::Last(last) => self.last_read(m, (&last.0, &last.1), env, ctx),
            Expr::Bal(b) => self.bal(m, b, env, ctx),
            Expr::Flows(f) => self.flows(m, f, env, ctx),
            Expr::Covered(c) => self.covered_call(m, (&c.0, &c.1), env, ctx),
            Expr::Calendar(..) => Err(Stop::NotBuilt("a calendar written in a rule")),
            Expr::Value(v) => self.valuation(m, v, env, ctx),
            Expr::Query(query) => self.key_query(m, query, env, ctx),
            Expr::Crps(c) => self.score(m, c, env, ctx),
            Expr::DistFn(f) => self.dist_value(m, f, env, ctx),
            Expr::Dist(..) => Err(Stop::NotBuilt("distributions")),
            Expr::Prorata(p) => self.prorata(m, p, env, ctx),
            Expr::AsIf(inner, pins) => self.as_if(m, (inner, pins), env, ctx),
        }
    }

    /// `e to u`, `whole` as written: its rounded value, a cause of its own in an `explain`, with
    /// what it read under it (L §7.3 "`explain` shows the `to u` steps", §5.18; #268 item 14).
    fn stepped(
        &mut self,
        m: &Reality,
        whole: &Expr,
        (inner, step): (&Expr, &Step),
        env: &Env,
        ctx: Ctx,
    ) -> Result<Value, Stop> {
        let at = if self.tracing() {
            self.trace_open(TraceKind::Step, &crate::load::expr_text(whole))
        } else {
            None
        };
        let value = self.rounded_to(m, (inner, step), env, ctx);
        self.trace_value(at, &value);
        self.trace_close(at);
        value
    }

    /// A name: a bound variable, a read of an input or a def with no keys, `cut`, an axis at
    /// its option, a thing, else a key literal its use resolves (refcore's `e_name`). L §2.5,
    /// §5.5.
    pub(super) fn name(
        &mut self,
        m: &Reality,
        name: &str,
        env: &Env,
        ctx: Ctx,
    ) -> Result<Value, Stop> {
        if let Some(var) = env.get(name) {
            return Ok(var.value.clone());
        }
        let named = m.names.get(name);
        if let Some(item) = named.and_then(Item::of) {
            return self.read_item(m, item, &[], env, (ctx, ctx));
        }
        match named {
            Some(Name::Move(_)) => self.move_ref(m, name, &[], env, ctx),
            Some(Name::Cut) => Ok(Value::Day(ctx.cut)),
            Some(Name::Axis(_)) => self.axis_option(name, ctx),
            Some(_) | None => {
                if m.things.get(name).is_some() {
                    return Ok(Value::Key(KeyVal::Thing(name.to_owned())));
                }
                Ok(Value::Word(name.to_owned()))
            }
        }
    }

    /// A movement instance named by move `id` and the keys written: the instance the cut sees
    /// at those keys, or the refused one of a tuple refused before its later keys, which stands
    /// for every instance its keys begin (L §5.14 An instance's existence is a cell, l.1362;
    /// tally 2.3.1 R6), else a movement known by its id alone; a hole key makes it that hole
    /// (refcore's `e_moveref`, `find_inst`). L §2.5, §5.14.
    fn move_ref(
        &mut self,
        m: &Reality,
        id: &str,
        keys: &[Key],
        env: &Env,
        ctx: Ctx,
    ) -> Result<Value, Stop> {
        let mv = m
            .moves
            .get(id)
            .ok_or_else(|| invariant("a movement named by a move load didn't build"))?;
        let given = self.given_keys(m, keys, env, ctx)?;
        let made = match self.make_keys(m, id, &mv.binds, given, ctx)? {
            Err(hole) => return Ok(Value::Hole(hole)),
            Ok(made) => made,
        };
        let insts = self.move_instances(m, mv, ctx.cut)?;
        if let Some(inst) = insts.iter().find(|i| i.keys == made) {
            return Ok(Value::Mv(Box::new(inst_ref(inst))));
        }
        if let Some(inst) = insts
            .iter()
            .find(|i| i.err.is_some() && i.keys.len() < made.len() && made.starts_with(&i.keys))
        {
            return Ok(Value::Mv(Box::new(inst_ref(inst))));
        }
        let id = if made.is_empty() {
            id.to_owned()
        } else {
            let texts: Vec<String> = made.iter().map(KeyVal::text).collect();
            format!("{id}[{}]", texts.join(", "))
        };
        Ok(Value::Mv(Box::new(MvRef {
            id,
            day: None,
            src: MvSrc::Missing,
        })))
    }

    /// A read of `item` at the keys written (refcore's `read`): each key made a key of its
    /// position in context `ctx`, a hole key making the read that hole, and the item read in
    /// `read`: a scenario row's prefixed name is read in the base, its keys made where the row
    /// is read (its `_world` arm); any other read has one context. L §4.6, §5.11, §6.4, §8.1.
    pub(super) fn read_item(
        &mut self,
        m: &Reality,
        item: Item,
        keys: &[Key],
        env: &Env,
        (ctx, read): (Ctx, Ctx),
    ) -> Result<Value, Stop> {
        let input = match item {
            Item::Def(id) => {
                let def = m.defs.at(id)?;
                return match self.item_keys(m, (&def.id, &def.binds), keys, env, ctx)? {
                    Err(hole) => Ok(Value::Hole(hole)),
                    Ok(made) => self.read_def_at(m, def, &made, read),
                };
            }
            Item::Input(id) => m.inputs.at(id)?,
        };
        if input.observed {
            return self.observed_row(m, (&input.id, keys), read.cut);
        }
        match self.item_keys(m, (&input.id, &input.binds), keys, env, ctx)? {
            Err(hole) => Ok(Value::Hole(hole)),
            Ok(made) => self.read_input_at(m, input, &made, read, Asked::Plain),
        }
    }

    /// The keys of a read of `item` written `keys`, or the hole a key is: as they stand where
    /// each is a variable bound over its position's domain; else each made and checked, a
    /// movement's kind too. L §2.5, §5.7, §8.1.
    fn item_keys(
        &mut self,
        m: &Reality,
        (item, binds): (&str, &[BindInfo]),
        keys: &[Key],
        env: &Env,
        ctx: Ctx,
    ) -> Result<Result<Keys, Hole>, Stop> {
        if let Some(bound) = self.bound_keys(m, (binds, keys), env, ctx)? {
            return Ok(Ok(bound));
        }
        let given = self.given_keys(m, keys, env, ctx)?;
        let made = self.numbered_keys(m, (item, binds), given, ctx)?;
        if let Ok(made) = &made {
            self.movement_keys(m, binds, made, ctx)?;
        }
        Ok(made)
    }

    /// What name `name`, no variable's, is at the keys written: a read of its input or def, a
    /// keyed place's thing, a move's instance; its text is looked up once, and the item found
    /// by the id it has. L §2.5, §5.10.
    fn named_at(
        &mut self,
        m: &Reality,
        name: &str,
        keys: &[Key],
        env: &Env,
        ctx: Ctx,
    ) -> Result<Value, Stop> {
        let named = m.names.get(name);
        if let Some(item) = named.and_then(Item::of) {
            return self.read_item(m, item, keys, env, (ctx, ctx));
        }
        if m.places.get(name).is_some() {
            return self.place_at(m, name, keys, env, ctx);
        }
        if let Some(Name::Move(_)) = named {
            return self.move_ref(m, name, keys, env, ctx);
        }
        Err(Stop::NotBuilt("keys of a place, a move or a member"))
    }

    /// A keyed place at the keys written: its thing; a hole key makes it that hole;
    /// `RUN-KEY` for keys that name none of its places (refcore's `e_place`). L §5.10.
    fn place_at(
        &mut self,
        m: &Reality,
        id: &str,
        keys: &[Key],
        env: &Env,
        ctx: Ctx,
    ) -> Result<Value, Stop> {
        let place = m
            .places
            .get(id)
            .ok_or_else(|| invariant("a place load didn't build"))?;
        let mut given = Vec::with_capacity(keys.len());
        for key in keys {
            let Key::Expr(e) = key else {
                return Err(Stop::NotBuilt("`*` in a place's keys"));
            };
            given.push(self.given_key(m, e, env, ctx)?);
        }
        let made = match self.make_keys(m, id, &place.binds, given, ctx)? {
            Err(hole) => return Ok(Value::Hole(hole)),
            Ok(made) => made,
        };
        if let Some((_, name)) = place.things.iter().find(|(k, _)| *k == made) {
            return Ok(Value::Key(KeyVal::Thing(name.clone())));
        }
        let texts: Vec<String> = made.iter().map(KeyVal::text).collect();
        Err(refuse(
            Run::Key,
            format!("{id}[{}] is not a place", texts.join(", ")),
        ))
    }

    /// A key as written: a literal, bracketed or not, or a name no variable or item holds is a
    /// key literal its position resolves; so is an int a year form gives; anything else is
    /// evaluated (L §2.1, §2.5).
    pub(crate) fn given_key(
        &mut self,
        m: &Reality,
        e: &Expr,
        env: &Env,
        ctx: Ctx,
    ) -> Result<Given, Stop> {
        match e.unbracketed() {
            Expr::Lit(
                lit @ (Lit::Num(_)
                | Lit::Day(_)
                | Lit::Month(..)
                | Lit::Quarter(..)
                | Lit::MonthDay(..)
                | Lit::Key(_)
                | Lit::Name(_)
                | Lit::Cur(_)),
            ) => Ok(Given::Literal(lit.clone())),
            Expr::Lit(Lit::Bool(_) | Lit::Nominal(_) | Lit::Inf { .. })
            | Expr::Str(_)
            | Expr::Name(_)
            | Expr::None
            | Expr::Never
            | Expr::Cut
            | Expr::If(..)
            | Expr::Or(_)
            | Expr::And(_)
            | Expr::Not(_)
            | Expr::Cmp(_)
            | Expr::In(_)
            | Expr::Sum(..)
            | Expr::Prod(..)
            | Expr::Neg(_)
            | Expr::Post(..)
            | Expr::Call(_)
            | Expr::LegOf(..)
            | Expr::To(..)
            | Expr::Paren(_)
            | Expr::Record(_)
            | Expr::List(_)
            | Expr::Agg(_)
            | Expr::Last(_)
            | Expr::Bal(_)
            | Expr::Flows(_)
            | Expr::Covered(_)
            | Expr::Calendar(_)
            | Expr::Value(_)
            | Expr::Query(_)
            | Expr::Crps(_)
            | Expr::DistFn(_)
            | Expr::Dist(_)
            | Expr::Prorata(_)
            | Expr::AsIf(..) => {
                let v = self.ev(m, e, env, ctx)?;
                if let Value::Word(word) = v {
                    return Ok(Given::Literal(Lit::Name(word)));
                }
                if let Some(lit) = year_literal(e, &v)? {
                    return Ok(Given::Literal(lit));
                }
                // a key that is none names its read (L §8.4 `RUN-NONE`'s row; tally 2.3.1
                // P42, the review's note 6)
                if v == Value::None {
                    return Err(super::bindings::none_here(m, e, env, "a key"));
                }
                Ok(Given::Value(v))
            }
        }
    }

    /// A base with its postfixes: a read with keys and fields, or a value's fields (refcore's
    /// `e_index`, `e_field`). L §2.3, §3.1.
    fn post(
        &mut self,
        m: &Reality,
        base: &Expr,
        posts: &[Postfix],
        env: &Env,
        ctx: Ctx,
    ) -> Result<Value, Stop> {
        // a name no variable has, with its first postfix
        let free = match (base, posts) {
            (Expr::Name(name), [first, rest @ ..]) if env.get(name).is_none() => {
                Some((name, first, rest))
            }
            _ => None,
        };
        let (mut value, rest) = match free {
            Some((prefix, Postfix::Field(name), rest)) if self.reads_base(prefix) => {
                match (self.base_read(m, (name, rest), env, ctx)?, rest) {
                    ((value, true), [_, after @ ..]) => (value, after),
                    ((value, _), _) => (value, rest),
                }
            }
            Some((name, Postfix::Keys(keys), rest)) => {
                (self.named_at(m, name, keys, env, ctx)?, rest)
            }
            Some(_) | None => (self.ev(m, base, env, ctx)?, posts),
        };
        let taken = posts
            .len()
            .checked_sub(rest.len())
            .ok_or_else(|| invariant("a postfix chain's rest is its tail"))?;
        for (at, post) in rest.iter().enumerate() {
            value = match post {
                Postfix::Field(name) => {
                    if let Value::Mv(mv) = &value {
                        self.mv_field(m, mv, name, ctx)?
                    } else {
                        // the record read is the base with the postfixes before this field
                        let before = taken
                            .checked_add(at)
                            .and_then(|upto| posts.get(..upto))
                            .ok_or_else(|| invariant("a postfix's position"))?;
                        field(m, value, name, ((base, before), env))?
                    }
                }
                Postfix::Keys(_) => return Err(Stop::NotBuilt("keys after a value")),
            };
        }
        Ok(value)
    }

    /// `if c then a else b` (refcore's `e_if`): a hole condition evaluates both branches, and
    /// the `if` is a hole unless they are equal (L §5.11 Logic, §8.1). A bare figure as a
    /// branch takes the type load's checker gave the `if`, `kept` (L §3.2 Inline figures).
    fn choice(
        &mut self,
        m: &Reality,
        parts: &[Expr; 3],
        kept: &LoadType,
        env: &Env,
        ctx: Ctx,
    ) -> Result<Value, Stop> {
        let [cond, yes, no] = parts;
        let test = self.ev(m, cond, env, ctx)?;
        if let Value::Bool(holds) = test {
            let taken = if holds { yes } else { no };
            let value = self.ev(m, taken, env, ctx)?;
            return flex_branch(m, value, kept);
        }
        if test == Value::None {
            // a condition, named by its read (L §8.4 `RUN-NONE`'s row; tally 2.3.1 R4, Q2.37)
            return Err(super::bindings::none_here(m, cond, env, "a condition"));
        }
        let Value::Hole(cond_hole) = test else {
            return Err(not_typed());
        };
        // both branches are read in a frame of their own, so a decided `if` keeps a small one
        // (R-16)
        self.choice_unknown(m, (&cond_hole, yes, no), kept, env, ctx)
    }

    /// `if c then a else b` with hole condition `cond_hole`: both branches evaluated, the
    /// `if` a hole unless they are equal, then that value with the interval that holds both of
    /// theirs, for neither is decided (refcore's `e_if`). L §5.11 Logic, §7.3, §8.1.
    pub(super) fn choice_unknown(
        &mut self,
        m: &Reality,
        (cond_hole, yes, no): (&Hole, &Expr, &Expr),
        kept: &LoadType,
        env: &Env,
        ctx: Ctx,
    ) -> Result<Value, Stop> {
        let first = self.ev(m, yes, env, ctx)?;
        let second = self.ev(m, no, env, ctx)?;
        let first = flex_branch(m, first, kept)?;
        let second = flex_branch(m, second, kept)?;
        if first.as_hole().is_none()
            && second.as_hole().is_none()
            && same_value(m, &first, &second)?
        {
            return either(m, first, &second);
        }
        hole_of(&[Some(cond_hole), first.as_hole(), second.as_hole()])
    }

    /// `a or b or …` (`any`) and `a and b and …` (`all`) under Kleene logic, left to right as
    /// refcore's binary nodes: a decided term decides, a hole stays only where nothing does
    /// (refcore's `e_or`, `e_and`). L §5.11, §8.1.
    fn logic(
        &mut self,
        m: &Reality,
        terms: &[Expr],
        kind: Logic,
        env: &Env,
        ctx: Ctx,
    ) -> Result<Value, Stop> {
        let any = kind == Logic::Any;
        if kind == Logic::All
            && !m.narrow_tests.is_empty()
            && self.narrowed_false(m, terms, env, ctx)?
        {
            return Ok(Value::Bool(false));
        }
        let mut acc: Option<Value> = None;
        for term in terms {
            if let Some(Value::Bool(b)) = &acc
                && *b == any
            {
                return Ok(Value::Bool(any));
            }
            let v = self.ev(m, term, env, ctx)?;
            let v = boolean(m, v, (term, env))?;
            if v == Value::Bool(any) {
                return Ok(Value::Bool(any));
            }
            acc = Some(match acc {
                None => v,
                Some(prev) => match spread(&[prev.as_hole(), v.as_hole()]) {
                    Some(h) => Value::Hole(h),
                    None => Value::Bool(!any),
                },
            });
        }
        acc.ok_or_else(|| invariant("a logic chain of no terms"))
    }

    /// Whether a kind test of conjunction `terms` whose narrowing a field read uses is false,
    /// the tests taken first, left to right: a conjunct that reads the narrowed fields is
    /// evaluated only where the test holds, and the conjunction is false where it doesn't
    /// (refcore's `e_and`, its `_narrow`). L §5.7.
    fn narrowed_false(
        &mut self,
        m: &Reality,
        terms: &[Expr],
        env: &Env,
        ctx: Ctx,
    ) -> Result<bool, Stop> {
        let mut work: Vec<&Expr> = terms.iter().rev().collect();
        while let Some(node) = work.pop() {
            if let Expr::Paren(inner) = node {
                work.push(inner);
            }
            if let Expr::And(inner) = node {
                work.extend(inner.iter().rev());
            }
            if let Expr::In(test) = node
                && m.narrow_tests.contains(&test.site.key())
                && self.membership(m, (node, test), env, ctx)? == Value::Bool(false)
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// `not e` (refcore's `e_not`). L §5.11.
    fn not(&mut self, m: &Reality, x: &Expr, env: &Env, ctx: Ctx) -> Result<Value, Stop> {
        let v = self.ev(m, x, env, ctx)?;
        let tested = boolean(m, v, (x, env))?;
        if let Value::Bool(holds) = tested {
            return Ok(Value::Bool(!holds));
        }
        Ok(tested)
    }

    /// `a op b` (refcore's `e_cmp`, `compare`): `none` only tests equal, a hole spreads,
    /// `never` is later than every date, a key literal resolves against the other side, a
    /// window decides or is `HOLE-IMPRECISE` naming the comparison `written`. L §3.1, §4.4,
    /// §5.11, §8.4.
    fn comparison(
        &mut self,
        m: &Reality,
        (written, sides): (&Expr, &(Expr, CmpOp, Expr, LoadType)),
        env: &Env,
        ctx: Ctx,
    ) -> Result<Value, Stop> {
        let (lhs, op, rhs, beside) = sides;
        let left = self.ev(m, lhs, env, ctx)?;
        let right = self.ev(m, rhs, env, ctx)?;
        // an instance written `m[k]` and compared with `none` is its existence cell as it
        // stands, a refusal or a hole, whatever decided it (L §8.4, §3.1 l.390; tally 2.3.1
        // R1, R6, rulings 16 Q3, rulings 23 (a)); its list was just read for that side;
        // compared with another movement, the two are compared by name (rulings 22 (1))
        for (side, other, operand) in [(&left, &right, lhs), (&right, &left, rhs)] {
            if let Value::Mv(v) = side
                && *other == Value::None
                && names_movement(m, operand, env)
                && let Some(h) = self.existence_cell(m, v, ctx)?
            {
                return Ok(Value::Hole(h));
            }
        }
        let left = year_beside(lhs, left, &right);
        let right = year_beside(rhs, right, &left);
        let (left, right) = resolve_pair(m, left, right)?;
        key_beside_none(m, beside, [&left, &right])?;
        compare_values(m, *op, (&left, &right), (written, env))
    }
}

/// A key beside a written `none`, `beside` the type load gave it: one past its index's ends is
/// refused, as at a key position, for `false` would say that there is such a key; any other
/// comparison of it stays (`k + 1 > k`; tally 2.3.2). L §4.2 Keys and periods.
///
/// # Errors
///
/// `RUN-KEY <value> is outside <index>`.
fn key_beside_none(m: &Reality, beside: &LoadType, sides: [&Value; 2]) -> Result<(), Stop> {
    let Some(Ty::Key(index)) = beside.get() else {
        return Ok(());
    };
    for side in sides {
        super::keys::held_key(m, &index, side.clone())?;
    }
    Ok(())
}

/// The side of comparison `written` that gave `none`, as written under `env`: the left where
/// its value `a` is `none`, else the right; the whole comparison where it is no comparison
/// (refcore's `compare`, its `RUN-NONE`). L §8.4 `RUN-NONE`'s row; tally 2.2.1 P48 N2.
///
/// # Errors
///
/// A number error printing a bound value.
fn none_side(m: &Reality, (a, written): (&Value, &Expr), env: &Env) -> Result<String, Stop> {
    let Expr::Cmp(cmp) = written else {
        return super::bindings::written_bound(m, written, env);
    };
    let side = if *a == Value::None { &cmp.0 } else { &cmp.2 };
    super::bindings::written_bound(m, side, env)
}

/// `e == f` of two values already read, as a comparison of the two expressions decides it
/// (refcore's `compare('==', …)` in `check`): true, false or the hole of an undecided
/// comparison. L §5.18, §5.11.
///
/// # Errors
///
/// The refusals of a comparison, `RUN-NONE` and `LOAD-UNIT` among them.
pub(crate) fn equal_sides(
    m: &Reality,
    (lhs, left): (&Expr, &Value),
    (rhs, right): (&Expr, &Value),
    beside: &LoadType,
) -> Result<Value, Stop> {
    let (a, b) = resolved_sides(m, (lhs, left), (rhs, right))?;
    key_beside_none(m, beside, [&a, &b])?;
    let sides = (lhs.clone(), CmpOp::Eq, rhs.clone(), beside.clone());
    let written = Expr::Cmp(Box::new(sides));
    compare_values(m, CmpOp::Eq, (&a, &b), (&written, &Env::empty()))
}

/// Two values already read as the comparison of their expressions takes them: a four-digit
/// literal beside a year as that year, a key literal as a key of the other side's index or
/// kind (refcore's static resolution, the values `check` compares and subtracts). L §2.5,
/// §5.18.
///
/// # Errors
///
/// `LOAD-KEY` where a key literal names no key of the other side's index.
pub(crate) fn resolved_sides(
    m: &Reality,
    (lhs, left): (&Expr, &Value),
    (rhs, right): (&Expr, &Value),
) -> Result<(Value, Value), Stop> {
    let left_year = year_beside(lhs, left.clone(), right);
    let right_year = year_beside(rhs, right.clone(), &left_year);
    resolve_pair(m, left_year, right_year)
}

impl Engine {
    /// `x in [a, b]`: whether the value `left` of `lhs` equals (`==`) one of `items`, decided
    /// as `any` is: true at the first that is equal, whatever the others are (refcore's
    /// `e_in`, `in_list`). L §5.11 Logic.
    fn in_list(
        &mut self,
        m: &Reality,
        (lhs, left): (&Expr, &Value),
        items: &[Expr],
        env: &Env,
        ctx: Ctx,
    ) -> Result<Value, Stop> {
        let mut unequal = Unequal::default();
        for item in items {
            let test = self
                .ev(m, item, env, ctx)
                .and_then(|v| equal_sides(m, (lhs, left), (item, &v), &LoadType::default()));
            if unequal.met(test)? {
                return Ok(Value::Bool(true));
            }
        }
        unequal.end()
    }

    /// `d in s`, `written`, of a `dates` value `set`: whether day `left` equals one of its days,
    /// decided as a written list is (refcore's `e_in`, its `Lst` arm). L §5.11 Logic.
    fn in_dates(
        &mut self,
        m: &Reality,
        (written, set): (&Expr, &Expr),
        left: Value,
        env: &Env,
        ctx: Ctx,
    ) -> Result<Value, Stop> {
        if let Value::Hole(_) = left {
            return Ok(left);
        }
        let days = self.ev(m, set, env, ctx)?;
        if let Value::Hole(_) = days {
            return Ok(days);
        }
        let Value::List(days) = days else {
            return Err(Stop::NotBuilt("membership in a value that is no list"));
        };
        let mut unequal = Unequal::default();
        for day in &days {
            if unequal.met(compare_values(m, CmpOp::Eq, (&left, day), (written, env)))? {
                return Ok(Value::Bool(true));
            }
        }
        unequal.end()
    }

    /// `x in K [on d]`: a thing's membership of a kind; `x in [a, b]`: a list's, `d in s` a
    /// `dates` value's (refcore's `e_in`). A `d` that is a hole makes the test that hole; one
    /// that is `none`, `never` or no day is refused as `date_of` refuses it, and a day period
    /// stands for its first day. L §5.7, §5.11 Logic, §8.4.
    fn membership(
        &mut self,
        m: &Reality,
        (written, x): (&Expr, &In),
        env: &Env,
        ctx: Ctx,
    ) -> Result<Value, Stop> {
        let member = self.ev(m, &x.member, env, ctx)?;
        if member == Value::None {
            // named by its read (L §8.4 `RUN-NONE`'s row; tally 2.3.1 R4, Q2.37)
            return Err(super::bindings::none_here(
                m,
                &x.member,
                env,
                "a membership test",
            ));
        }
        if let Some(items) = x.members() {
            return self.in_list(m, (&x.member, &member), items, env, ctx);
        }
        let kind = if let Expr::Name(name) = &x.set
            && m.kinds.get(name).is_some()
        {
            name
        } else {
            return self.in_dates(m, (written, &x.set), member, env, ctx);
        };
        if let Value::Hole(_) = member {
            return Ok(member);
        }
        if let Value::Mv(mv) = &member {
            return Ok(Value::Bool(self.mv_kind_in(m, mv, kind, ctx)?));
        }
        let Value::Key(KeyVal::Thing(name)) = &member else {
            return Err(refuse_load(
                Load::Unit,
                format!(
                    "membership of {} in a kind",
                    member.text(m).map_err(num_stop)?
                ),
            ));
        };
        let Some(thing) = m.things.get(name) else {
            return Ok(Value::Bool(false));
        };
        if let Some(on) = &x.on {
            let day = self.ev(m, on, env, ctx)?;
            if let Value::Hole(h) = day {
                return Ok(Value::Hole(h));
            }
            let day = match super::windows::one_day(m, &day, "the day of a membership test")? {
                Ok(day) => day,
                Err(h) => return Ok(Value::Hole(h)),
            };
            self.note_thing(m, thing, ctx.world, super::state::ThingRead::Member);
            let alive =
                member_span(m, thing, kind, (ctx.cut, ctx.world)).is_some_and(|s| s.contains(day));
            return Ok(Value::Bool(alive));
        }
        if based_in(m, thing, kind) {
            return Ok(Value::Bool(true));
        }
        let sub = m.subtree(kind);
        if thing.entries.iter().any(|e| sub.contains(&e.kind)) {
            return Err(refuse(
                Run::Domain,
                format!(
                    "{name} in {kind} with no on: a membership with a lifespan tested without a day"
                ),
            ));
        }
        Ok(Value::Bool(false))
    }

    /// `a ± b ± …`, left to right (refcore's `e_bin`). L §3.2.
    fn sum(
        &mut self,
        m: &Reality,
        first: &Expr,
        rest: &[(AddOp, Expr)],
        env: &Env,
        ctx: Ctx,
    ) -> Result<Value, Stop> {
        let mut acc = self.ev(m, first, env, ctx)?;
        let mut written = Some(first);
        let mut keys_of = key_index(m, first, env);
        for (op, x) in rest {
            let b = self.ev(m, x, env, ctx)?;
            none_operand(m, (&acc, &b), (written, x), env)?;
            if let Some(e) = written.take()
                && moves_a_year(&b)
                && let Some(year) = as_year(Some(e), &acc)
            {
                acc = Value::Period(year);
            }
            let other = key_index(m, x, env);
            let differ = *op == AddOp::Sub && keys_of.is_some() && keys_of == other;
            // a key moved by an int stays a key of its index; any other sum is none's
            keys_of = keys_of.filter(|_| other.is_none());
            if differ && let Some(d) = keys_differ(m, &acc, &b)? {
                acc = d;
                continue;
            }
            let op = match op {
                AddOp::Add => Op::Add,
                AddOp::Sub => Op::Sub,
            };
            acc = binop(m, op, &acc, &b, ctx)?;
        }
        Ok(acc)
    }

    /// `a × b ÷ …`, left to right (refcore's `e_bin`). L §3.2.
    fn product(
        &mut self,
        m: &Reality,
        first: &Expr,
        rest: &[(MulOp, Expr)],
        env: &Env,
        ctx: Ctx,
    ) -> Result<Value, Stop> {
        let mut acc = self.ev(m, first, env, ctx)?;
        let mut left = Some(first);
        for (op, x) in rest {
            let b = self.ev(m, x, env, ctx)?;
            none_operand(m, (&acc, &b), (left.take(), x), env)?;
            let op = match op {
                MulOp::Mul => Op::Mul,
                MulOp::Div => Op::Div,
            };
            acc = binop(m, op, &acc, &b, ctx)?;
        }
        Ok(acc)
    }

    /// `-e` (refcore's `e_neg`); `-e` of `none` is arithmetic on it, refused naming `e` as
    /// written, each variable by its value (L §3.2, §8.4 `RUN-NONE`'s row; tally 2.2.1
    /// 233.7, P48 N2).
    fn minus(&mut self, m: &Reality, x: &Expr, env: &Env, ctx: Ctx) -> Result<Value, Stop> {
        let v = self.ev(m, x, env, ctx)?;
        if let Value::Hole(h) = &v {
            if ctx.partial {
                return partial::lin_neg(m, h);
            }
            return Ok(v);
        }
        if v == Value::None {
            return Err(refuse(
                Run::None,
                format!(
                    "{} is none here: arithmetic",
                    super::bindings::written_bound(m, x, env)?
                ),
            ));
        }
        // arithmetic, off the list: a ranged date is the hole (L §4.4)
        if let Some(hole) = unlisted(&[&v], "arithmetic") {
            return Ok(Value::Hole(hole));
        }
        match negate(&v)? {
            Some(n) => Ok(n),
            None => Err(refuse_load(
                Load::Unit,
                format!("unary minus on {}", v.text(m).map_err(num_stop)?),
            )),
        }
    }

    /// A list `[a, b]` (refcore's `e_list`): each item's value, a name evaluated as any name
    /// is (a read of an input, a bound variable, a thing, else its word), as load typed it.
    /// L §2.5, §4.4.
    fn list(&mut self, m: &Reality, items: &[Expr], env: &Env, ctx: Ctx) -> Result<Value, Stop> {
        let mut out = Vec::with_capacity(items.len());
        for item in items {
            out.push(self.ev(m, item, env, ctx)?);
        }
        Ok(Value::List(out))
    }

    /// A record literal `(a: x, b: y)` (refcore's `e_record`). L §3.1.
    fn record(
        &mut self,
        m: &Reality,
        fields: &[Field],
        env: &Env,
        ctx: Ctx,
    ) -> Result<Value, Stop> {
        let mut out = Vec::with_capacity(fields.len());
        for f in fields {
            let Field::Named(name, value) = f else {
                return Err(invariant(
                    "a leg in a record: load refuses it first (LOAD-FIELD)",
                ));
            };
            let v = match value {
                FieldValue::Hole(text) => Value::Hole(Hole::asked(text, "")),
                FieldValue::None => Value::None,
                FieldValue::Lit(lit) => literal(m, lit, env.figures)?,
                FieldValue::Expr(e) => self.ev(m, e, env, ctx)?,
            };
            out.push((name.clone(), v));
        }
        Ok(Value::Record(out))
    }
}

/// A chain of logic: `or` holds when any term does, `and` when all do (L §5.11).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Logic {
    /// `or`.
    Any,
    /// `and`.
    All,
}

/// A side of a comparison written in a year form, or as a month or quarter, beside a period:
/// the year it names, and beside a key of a period index of its kind the key it labels on the
/// index's grid, an anchored year or a period `by n` included (refcore's `_year` mark of
/// `compare`, and its `resolve_key_literal` of a literal beside a key of a period index).
/// L §2.1, §2.5, §4.1.
fn year_beside(e: &Expr, v: Value, other: &Value) -> Value {
    let Value::Period(like) = other else {
        return v;
    };
    if let Some(year) = as_year(Some(e), &v) {
        return Value::Period(period_like(*like, year));
    }
    if let Value::Period(written) = &v
        && period_literal(e)
    {
        return Value::Period(period_like(*like, *written));
    }
    v
}

/// Whether a value moves or measures a year in a sum: a period, or a duration. A four-digit
/// figure before one reads as a year, the one reading its arithmetic takes (refcore's
/// `ambig`). L §2.1, §4.2.
fn moves_a_year(v: &Value) -> bool {
    if let Value::Number(n) = v {
        return duration(n).is_some();
    }
    matches!(v, Value::Period(_))
}

/// The index `e` is a key of by its declaration, so two such keys differ by its steps: a
/// variable bound over the index, an input or def typed `key ix`, read whole or at its keys
/// (refcore's static `key ix` type, its `_keydiff`; P15), through brackets and an `as if`,
/// which has its expression's type, so `m2 - m1 as if {m1 = 2026-04}` differs as `with`
/// does (P16, P19). L §4.2 Differences, §5.11.
pub(super) fn key_index(m: &Reality, e: &Expr, env: &Env) -> Option<String> {
    let mut e = e;
    while let Expr::Paren(inner) | Expr::AsIf(inner, _) = e {
        e = inner;
    }
    let mut name = None;
    if let Expr::Name(n) = e {
        if let Some(var) = env.get(n) {
            return if let Some(Domain::Index(ix)) = &var.binding.domain {
                Some(ix.clone())
            } else {
                None
            };
        }
        name = Some(n);
    }
    if let Expr::Post(base, post) = e
        && let [Postfix::Keys(_)] = post.as_slice()
        && let Expr::Name(n) = base.as_ref()
    {
        name = Some(n);
    }
    let name = name?;
    let declared = if let Some(input) = m.inputs.get(name) {
        input.ty.as_ref()
    } else {
        m.defs.get(name).map(|def| &def.ty)
    };
    if let Some(Ty::Key(ix)) = declared {
        return Some(ix.clone());
    }
    None
}

/// The members of `x in [a, b]` read so far, none of them equal: the first refusal and the
/// holes met, which stand only where no later member is equal (refcore's `in_list`).
/// L §5.11 Logic.
#[derive(Debug, Default)]
struct Unequal {
    /// The first refusal.
    refused: Option<Refusal>,
    /// The holes, in order.
    holes: Vec<Hole>,
}

impl Unequal {
    /// Takes in one member's test, `test`: whether it is equal, which decides the whole.
    fn met(&mut self, test: Result<Value, Stop>) -> Result<bool, Stop> {
        let test = match test {
            Err(Stop::Refused(r)) if a_terms_refusal(&r) => {
                self.refused.get_or_insert(r);
                return Ok(false);
            }
            test => test?,
        };
        if let Value::Hole(hole) = test {
            self.holes.push(hole);
            return Ok(false);
        }
        Ok(test == Value::Bool(true))
    }

    /// What the test is with every member read: the refusal, else the hole, else false.
    fn end(self) -> Result<Value, Stop> {
        if let Some(refused) = self.refused {
            return Err(Stop::Refused(refused));
        }
        let holes: Vec<Option<&Hole>> = self.holes.iter().map(Some).collect();
        Ok(spread(&holes).map_or(Value::Bool(false), Value::Hole))
    }
}

/// Value `first` of an `if` left open by a hole, `second` its equal, the other branch's: a
/// number's interval holds both of theirs; any other value as it is. L §5.11 Logic, §7.3.
fn either(m: &Reality, first: Value, second: &Value) -> Result<Value, Stop> {
    let (Some(one), Some(other)) = (operand(m, &first)?, operand(m, second)?) else {
        return Ok(first);
    };
    if !one.value.is_approx() && !other.value.is_approx() {
        return Ok(first);
    }
    let factor = compare_factor(m, &other, &one, (second, &first))?;
    let other = other.value.scaled(&factor).map_err(num_stop)?;
    let value = one.value.either(&other).map_err(num_stop)?;
    if let Value::Number(n) = first {
        return Ok(Value::Number(Number::of(value, n.class)));
    }
    finish(m, value, one.kind)
}

/// An `if`'s branch in the type load's checker gave the `if`, `kept`: a bare figure takes it,
/// still bare where that type takes no figure, and money beside a `num` of its currency is
/// that `num`; beside a `num %` a bare 1 is 100 %, and 1 % where the `if` is the whole value of
/// a `num %` item, whatever its other branch's type (refcore's `flex_to` of `t_if`). L §3.2,
/// §7.1.
///
/// # Errors
///
/// `NotBuilt` for an `if` load didn't type; a number error.
fn flex_branch(m: &Reality, v: Value, kept: &LoadType) -> Result<Value, Stop> {
    if matches!(v, Value::Money(_)) || matches!(&v, Value::Number(n) if n.is_money()) {
        return match kept.get() {
            Some(Ty::Num(..)) => picked(m, v),
            _ => Ok(v),
        };
    }
    let Value::Number(Number {
        q,
        class: Class::Flex,
        ..
    }) = &v
    else {
        return Ok(v);
    };
    if kept.is_whole() {
        let declared = Ty::Num(Unit::one(), Shown::Percent);
        return Ok(typed(m, q, &declared)?.unwrap_or(v));
    }
    let ty = kept.get().ok_or(Stop::NotBuilt(
        "the type of an `if` load's checker didn't give",
    ))?;
    if let Ty::Num(unit, Shown::Percent) = &ty
        && unit.is_one()
    {
        return Ok(Value::Number(Number {
            q: q.clone(),
            class: Class::Num(Unit::one(), Shown::Percent),
            bound: None,
        }));
    }
    Ok(typed(m, q, &ty)?.unwrap_or(v))
}

/// Whether a thing's base kind is `kind` or below it (L §5.7).
fn based_in(m: &Reality, thing: &crate::model::Thing, kind: &str) -> bool {
    let Some(base) = thing.base.as_deref() else {
        return false;
    };
    for k in m.chain(base) {
        if k.id == kind {
            return true;
        }
    }
    false
}

/// What a read names: a def or an input, by its id. L §2.5.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Item {
    /// A def.
    Def(DefId),
    /// An input.
    Input(InputId),
}

impl Item {
    /// The def or the input that `named` is; none for a name of any other sort. L §2.5.
    pub(super) fn of(named: Name) -> Option<Item> {
        if let Name::Def(id) = named {
            return Some(Item::Def(id));
        }
        if let Name::Input(id) = named {
            return Some(Item::Input(id));
        }
        None
    }
}

/// The hole of the operands' questions (the hole module's one rule, L §8.1).
pub(crate) fn hole_of(operands: &[Option<&Hole>]) -> Result<Value, Stop> {
    spread(operands)
        .map(Value::Hole)
        .ok_or_else(|| invariant("a hole spread over operands that hold none"))
}

/// A value in a logic position, the value of `term`: a bool, or a hole; `none` is refused,
/// named by the term as written, each variable a binding gave printed as its value
/// (`ok[b] is none here: a condition`). L §3.1, §5.11, §8.4 `RUN-NONE`'s row (tally 2.3.1 R4,
/// Q2.37: `if`, `and`, `or` and `not` are a condition).
fn boolean(m: &Reality, v: Value, (term, env): (&Expr, &Env)) -> Result<Value, Stop> {
    if let Value::Bool(_) | Value::Hole(_) = v {
        return Ok(v);
    }
    if v == Value::None {
        return Err(super::bindings::none_here(m, term, env, "a condition"));
    }
    Err(not_typed())
}

/// `RUN-NONE` of `a op b` where an operand is `none` and neither is `never`: named by that
/// operand as written, the left one first, each variable a binding gave printed as its value
/// (`fee[2026-02] is none here: arithmetic`; refcore's `e_bin`). Nothing where neither is
/// `none`, or the left is a value computed before, which [`binop`] words. L §8.4 `RUN-NONE`'s
/// row (`<x>[k] is none here: …`; tally 2.2.1's 233.7).
///
/// # Errors
///
/// `RUN-NONE` naming the operand; a number error printing a bound value.
fn none_operand(
    m: &Reality,
    (a, b): (&Value, &Value),
    (left, right): (Option<&Expr>, &Expr),
    env: &Env,
) -> Result<(), Stop> {
    if *a == Value::Never || *b == Value::Never {
        return Ok(());
    }
    let named = match (left, *a == Value::None, *b == Value::None) {
        (Some(e), true, _) => e,
        (_, false, true) => right,
        (None, true, _) | (_, false, false) => return Ok(()),
    };
    let shown = super::bindings::written_bound(m, named, env)?;
    Err(refuse(
        Run::None,
        format!("{shown} is none here: arithmetic"),
    ))
}

/// `a op b` on two values: a hole spreads, unless the other is `none` or `never`, which are
/// refused whatever the hole holds; under a `partial` line it is linear in its holes where the
/// operation is (refcore's `binop`, `lin_bin`). L §3.1, §8.4, §5.18.
pub(super) fn binop(
    m: &Reality,
    op: Op,
    lhs: &Value,
    rhs: &Value,
    ctx: Ctx,
) -> Result<Value, Stop> {
    for v in [lhs, rhs] {
        if *v == Value::Never {
            return Err(refuse(Run::None, "never in arithmetic".to_owned()));
        }
        if *v == Value::None {
            return Err(refuse(
                Run::None,
                "a value is none here: arithmetic".to_owned(),
            ));
        }
    }
    if op == Op::Div && lhs.as_hole().is_some() && known_zero(rhs) {
        // refusals outrank holes (L §8): a hole divided by a known 0 is refused
        return Err(refuse(Run::Div, "division by zero".to_owned()));
    }
    if lhs.as_hole().is_some() || rhs.as_hole().is_some() {
        if ctx.partial {
            return partial::lin_bin(m, op, lhs, rhs);
        }
        return hole_of(&[lhs.as_hole(), rhs.as_hole()]);
    }
    let words = if matches!(lhs, Value::Word(_)) || matches!(rhs, Value::Word(_)) {
        Some(arith_words(m, op, lhs, rhs)?)
    } else {
        None
    };
    let (a, b) = match &words {
        Some((x, y)) => (x, y),
        None => (lhs, rhs),
    };
    if as_window(a).is_some() || as_window(b).is_some() {
        return window_arith(m, op, (a, b));
    }
    arith(m, op, a, b)
}

/// Whether `v` is a known number or money of 0, a divisor that refuses (L §8.4 `RUN-DIV`).
fn known_zero(v: &Value) -> bool {
    if let Value::Number(n) = v {
        return n.q.is_zero();
    }
    if let Value::Money(money) = v {
        return money.is_zero();
    }
    false
}

/// Key literals in arithmetic, resolved as load resolved them (L §2.5): by the key, thing or
/// code beside them, or the index of a key arithmetic left outside it; else, moved by an
/// offset, a number, as a key of the one index that holds them (L §4.2 Key arithmetic).
fn arith_words(m: &Reality, op: Op, lhs: &Value, rhs: &Value) -> Result<(Value, Value), Stop> {
    let (a, b) = resolve_pair(m, lhs.clone(), rhs.clone())?;
    let offset = matches!(op, Op::Add | Op::Sub) && matches!(b, Value::Number(_));
    match (&a, &b) {
        (Value::Word(word), _) if offset => Ok((held_key(m, word)?, b)),
        (Value::OutKey { index, .. }, Value::Word(word)) => {
            Ok((a.clone(), outside_key(m, index, word)?))
        }
        (Value::Word(word), Value::OutKey { index, .. }) => {
            Ok((outside_key(m, index, word)?, b.clone()))
        }
        (Value::Word(_), _) | (_, Value::Word(_)) => Err(Stop::NotBuilt(
            "a key literal in arithmetic no position resolves, met at run",
        )),
        _ => Ok((a, b)),
    }
}

/// Key literal `word` as a key of `index`, the index of a key arithmetic left outside it
/// that the literal meets (L §2.5, §4.2).
fn outside_key(m: &Reality, index: &str, word: &str) -> Result<Value, Stop> {
    let key = literal_key(
        m,
        &Lit::Name(word.to_owned()),
        &Domain::Index(index.to_owned()),
    )?
    .ok_or_else(lacks_at_run)?;
    Ok(Value::of_key(&key))
}

/// Key literal `word` as a key of the one index that holds it: the index its position named
/// at load, which load checked holds it (L §2.5, `LOAD-KEY`).
fn held_key(m: &Reality, word: &str) -> Result<Value, Stop> {
    let mut held = Vec::new();
    for (id, ix) in m.indexes.entries() {
        let key = KeyVal::Key {
            index: id.clone(),
            name: word.to_owned(),
        };
        if ix.pos(&key).is_some() {
            held.push(key);
        }
    }
    match held.as_slice() {
        [key] => Ok(Value::of_key(key)),
        // the run keeps no position's type: which of them load chose isn't seen here
        [_, _, ..] => Err(Stop::NotBuilt(
            "a key literal more indexes hold, moved by an offset",
        )),
        [] => Err(Stop::NotBuilt(
            "a key literal in key arithmetic no index holds, met at run",
        )),
    }
}

/// Two values that meet, a key literal on either side resolved in the key on the other's
/// index or kind (refcore's static resolution of a key literal by what it meets). L §2.5.
pub(super) fn resolve_pair(m: &Reality, lhs: Value, rhs: Value) -> Result<(Value, Value), Stop> {
    if let Value::Word(word) = &lhs {
        let resolved = resolve_word(m, word, &rhs)?;
        return Ok((resolved, rhs));
    }
    if let Value::Word(word) = &rhs {
        let resolved = resolve_word(m, word, &lhs)?;
        return Ok((lhs, resolved));
    }
    Ok((lhs, rhs))
}

/// Key literal `word` as a key of the index or kind of value `other`, an option of its axis
/// (L §5.5), or a code beside a code.
fn resolve_word(m: &Reality, word: &str, other: &Value) -> Result<Value, Stop> {
    if let Value::Key(KeyVal::Key { index, .. }) = other
        && m.axes.contains(index)
    {
        let key = literal_key(m, &Lit::Name(word.to_owned()), &Domain::Axis(index.clone()))?
            .ok_or_else(lacks_at_run)?;
        return Ok(Value::of_key(&key));
    }
    if let Value::Key(KeyVal::Key { index, .. }) = other {
        let key = literal_key(
            m,
            &Lit::Name(word.to_owned()),
            &Domain::Index(index.clone()),
        )?
        .ok_or_else(lacks_at_run)?;
        return Ok(Value::of_key(&key));
    }
    if let Value::Key(KeyVal::Thing(_)) = other {
        return Ok(Value::Key(KeyVal::Thing(word.to_owned())));
    }
    if let Value::Code(_) = other {
        return Ok(Value::Code(Code::Word(word.to_owned())));
    }
    Ok(Value::Word(word.to_owned()))
}

/// Whether `e` names a move's movement as written, `m` or `m[k]`, under `env` (L §2.5,
/// §5.14).
fn names_movement(m: &Reality, e: &Expr, env: &Env) -> bool {
    let base = if let Expr::Post(base, post) = e
        && matches!(post.as_slice(), [Postfix::Keys(_)])
    {
        base.as_ref()
    } else {
        e
    };
    if let Expr::Name(n) = base {
        return env.get(n).is_none() && m.names.kind(n) == Some(NameKind::Move);
    }
    false
}

/// The comparison `a op b` of two values, keys resolved, as `written` under `env` (refcore's
/// `compare`); an ordering of `none` is refused naming the side that gave it, each variable
/// by its value, `rate[k2] is none here: an ordering`. L §3.1, §4.4, §8.4 (tally 2.2.1
/// 235.6, P48 N2).
pub(super) fn compare_values(
    m: &Reality,
    op: CmpOp,
    (a, b): (&Value, &Value),
    (written, env): (&Expr, &Env),
) -> Result<Value, Stop> {
    let eq = matches!(op, CmpOp::Eq | CmpOp::Ne);
    let holds = |same: bool| Value::Bool(same == (op == CmpOp::Eq));
    if *a == Value::None || *b == Value::None {
        if !eq {
            return Err(refuse(
                Run::None,
                format!(
                    "{} is none here: ordering",
                    none_side(m, (a, written), env)?
                ),
            ));
        }
        let other = if *a == Value::None { b } else { a };
        if let Value::Hole(h) = other {
            return Ok(Value::Hole(h.clone()));
        }
        return Ok(holds(a == b));
    }
    if a.as_hole().is_some() || b.as_hole().is_some() {
        return hole_of(&[a.as_hole(), b.as_hole()]);
    }
    if *a == Value::Never || *b == Value::Never {
        if eq {
            return Ok(holds(a == b));
        }
        if a == b {
            return Ok(Value::Bool(matches!(op, CmpOp::Le | CmpOp::Ge)));
        }
        let later = *a == Value::Never;
        return Ok(Value::Bool(match op {
            CmpOp::Lt | CmpOp::Le => !later,
            CmpOp::Gt | CmpOp::Ge | CmpOp::Eq | CmpOp::Ne => later,
        }));
    }
    if as_window(a).is_some() || as_window(b).is_some() {
        return window_compare(m, op, (a, b), &crate::load::expr_text(written));
    }
    if let (Value::Word(x), Value::Word(y)) = (a, b) {
        return Ok(holds(x == y));
    }
    if let (Value::Mv(x), Value::Mv(y), true) = (a, b, eq) {
        return Ok(holds(x.id == y.id));
    }
    if let (Value::Tuple(x), Value::Tuple(y), true) = (a, b, eq) {
        // a returned tuple is its keys: equal where every key is (L §5.11's aggregate
        // paragraph; tally 2.3.1 S6)
        return Ok(holds(x == y));
    }
    let test = if eq { Test::Equality } else { Test::Order };
    let order = compare(m, a, b, test)?;
    Ok(Value::Bool(match op {
        CmpOp::Eq => order == Ordering::Equal,
        CmpOp::Ne => order != Ordering::Equal,
        CmpOp::Lt => order == Ordering::Less,
        CmpOp::Le => order != Ordering::Greater,
        CmpOp::Gt => order == Ordering::Greater,
        CmpOp::Ge => order != Ordering::Less,
    }))
}

/// A record's field `name`, the record `v` read by the written `object` (refcore's
/// `e_field`); a field read of `none` is refused, naming the object as written, each
/// variable of `env` by its value, `rec[k2]` (L §3.1; §8.4 `RUN-NONE`; tally 2.2.1 235.6,
/// P48 N2); a field of a hole is the hole, which a `partial` line can't see through
/// (L §5.18).
fn field(
    m: &Reality,
    v: Value,
    name: &str,
    (object, env): ((&Expr, &[Postfix]), &Env),
) -> Result<Value, Stop> {
    if let Value::Hole(h) = &v {
        return Ok(Value::Hole(h.plain()));
    }
    if v == Value::None {
        let object = crate::load::bound_post_text(object, &env.bound_texts(m)?);
        return Err(refuse(
            Run::None,
            format!("{object} is none here: a field read of it"),
        ));
    }
    let Value::Record(fields) = v else {
        return Err(refuse_load(
            Load::Field,
            format!("{name} is not a field of {}", v.text(m).map_err(num_stop)?),
        ));
    };
    fields
        .into_iter()
        .find(|(f, _)| f == name)
        .map(|(_, value)| value)
        .ok_or_else(|| {
            invariant("a field a record lacks: load's types refuse it first (LOAD-FIELD)")
        })
}

/// A literal's value (refcore's `e_num` and the literal nodes): a number with a currency is
/// money, `19 %` a `num %`; a bare `0`, `1`, `-1` (any bare literal in a band's row) is a
/// figure its context types (L §3.2 Inline figures, §7.1).
///
/// # Errors
///
/// `LOAD-PRECISION` for money finer than its minor unit; `NotBuilt` for `inf` in an
/// expression.
pub(super) fn literal(m: &Reality, lit: &Lit, figures: Figures) -> Result<Value, Stop> {
    match lit {
        Lit::Num(n) => number(m, n, figures),
        Lit::Day(d) => Ok(Value::Day(*d)),
        Lit::Month(y, mo) => Period::month(*y, *mo)
            .map(Value::Period)
            .ok_or_else(|| invariant("a month literal the parser read")),
        Lit::Quarter(y, q) => Period::quarter(*y, *q)
            .map(Value::Period)
            .ok_or_else(|| invariant("a quarter literal the parser read")),
        Lit::MonthDay(mo, d) => Ok(Value::MonthDay(*mo, *d)),
        Lit::Key(t) | Lit::Name(t) | Lit::Cur(t) => Ok(Value::Word(t.clone())),
        Lit::Bool(b) => Ok(Value::Bool(*b)),
        // refcore takes any size: it answers where the compounding divides the period
        // (`periodic(r, month, nominal 120000000000000000000)`) and refuses the power
        // `LOAD-TO` where it doesn't; the engine keeps a compounding in 64 bits and stops
        // past them as not built
        Lit::Nominal(n) => n
            .to_i64()
            .map(|n| Value::Code(Code::Nominal(n)))
            .ok_or(Stop::NotBuilt("a nominal compounding past 64 bits")),
        Lit::Inf { .. } => Err(Stop::NotBuilt("inf in an expression")),
    }
}

/// A number literal's value. L §3.2, §7.1.
fn number(m: &Reality, n: &crate::syntax::Number, figures: Figures) -> Result<Value, Stop> {
    let Some(unit) = &n.unit else {
        let unit_figure = n.value.is_zero()
            || n.value == crate::num::Num::int(1)
            || n.value == crate::num::Num::int(-1);
        let figure = figures == Figures::Band || (n.whole && unit_figure);
        let class = if figure {
            Class::Flex
        } else if n.whole {
            Class::Int
        } else {
            Class::Num(Unit::one(), Shown::Plain)
        };
        return Ok(Value::Number(Number {
            q: n.value.clone(),
            class,
            bound: None,
        }));
    };
    let terms: Vec<(String, crate::num::Num)> = unit
        .terms
        .iter()
        .map(|t| (t.base.clone(), t.power.clone()))
        .collect();
    let percent = terms == [("%".to_owned(), crate::num::Num::int(1))];
    let (u, factor) = Unit::from_syntax(terms).map_err(unit_stop)?;
    let q = n.value.checked_mul(&factor).map_err(num_stop)?;
    if percent {
        return Ok(Value::Number(Number {
            q,
            class: Class::Num(Unit::one(), Shown::Percent),
            bound: None,
        }));
    }
    if u.is_currency()
        && let [(cur, _)] = u.terms()
    {
        let id = currency_id(m, cur).map_err(num_stop)?;
        return num_money(m, &q, id).map(Value::Money).map_err(|_| {
            invariant("money finer than its minor unit: load refuses it first (LOAD-PRECISION)")
        });
    }
    Ok(Value::Number(Number {
        q,
        class: Class::Num(u, Shown::Plain),
        bound: None,
    }))
}

/// A bare figure `q` as a whole value of type `ty` (refcore's `typed`): money, an int, `1` as
/// 1 % of a `num %`, a `num u`; `None` for a type a figure doesn't take. L §3.2.
///
/// # Errors
///
/// A number error; `LOAD-PRECISION` for money finer than its minor unit.
pub(super) fn typed(m: &Reality, q: &crate::num::Num, ty: &Ty) -> Result<Option<Value>, Stop> {
    match ty {
        Ty::Money(cur) => {
            let id = currency_id(m, cur).map_err(num_stop)?;
            let money = num_money(m, q, id).map_err(|_| {
                invariant(
                    "a figure finer than the minor unit: load refuses it first (LOAD-PRECISION)",
                )
            })?;
            Ok(Some(Value::Money(money)))
        }
        Ty::Int => Ok(Some(Value::Number(Number {
            q: q.clone(),
            class: Class::Int,
            bound: None,
        }))),
        Ty::Num(_, Shown::Percent) => {
            let hundredth = crate::num::Num::ratio(1, 100).map_err(num_stop)?;
            Ok(Some(Value::Number(Number {
                q: q.checked_mul(&hundredth).map_err(num_stop)?,
                class: Class::Num(Unit::one(), Shown::Percent),
                bound: None,
            })))
        }
        Ty::Num(unit, shown) => Ok(Some(Value::Number(Number {
            q: q.clone(),
            class: Class::Num(unit.clone(), *shown),
            bound: None,
        }))),
        Ty::Bool
        | Ty::Text
        | Ty::Date
        | Ty::Dates
        | Ty::Period(_)
        | Ty::Key(_)
        | Ty::Rate
        | Ty::Dist(_)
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
        | Ty::KindName => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use crate::api::{Asks, Files, Given, Request, run};

    /// Keys of an int index, a list index and a period index at their last, and a month no
    /// index holds, each a step past its end beside `none` and beside others.
    const PAST_THE_END: &str = r#"model past_the_end
  tally 2
  on 2026-06-30
  start 2026-01-01
  end 2026-12-31

source s "invented"

index ks = int 1..3
index ls = [aa, bb, cc]
index ms = month 2026-01..2026-12

input cur: key ks
input low: key ks
input lk: key ls
input far: month
input gone: month
input yes_: bool

def last[m in ms]: bool = m + 1 == none

ask ints: cur + 1 == none, none != cur + 1, low + 1 == none, low + 1 != none
ask keys: lk + 1 == none, (if yes_ then cur + 1 else low) == none
ask by_month: last[2026-11], last[2026-12], far + 1 == none
ask others: cur + 1 > cur, cur + 1 == low, cur - low == none, far + 1 == gone
ask checks: check cur + 1 == none
ask checks_low: check low + 1 == none

version v
  cite s
  governs always
  known 2026-01-01
  cur = 3
  low = 1
  lk = cc
  far = 2026-12
  gone = none
  yes_ = true
"#;

    /// A bare 1 beside a `num %` in every place one stands: an operand, the other branch of an
    /// `if`, a whole value of a def and of a pin, a row, a `round`'s step.
    const PER_CENT: &str = r#"model per_cent
  tally 2
  on 2026-06-30
  start 2026-01-01
  end 2026-12-31

source s "invented"
unit PLN: currency minor 0.01
unit hour "h"

input rise: num %
input share: num %
input base: num PLN
input rent: money PLN
input wage: num PLN/hour
input indexed: bool
input yes_: bool
input open_: bool

def whole: num % = if yes_ then 1 else rise
def whole_minus: num % = -(if yes_ then (if indexed then rise else 1) else rise)
def whole_as_if: num % = (if indexed then rise else 1) as if {yes_ = false}
def whole_sum: num % = if indexed then 1 + rise else 1
def one: num % = 1
def grown: num % = 1 + rise
def operand: num PLN = base * (if yes_ then 1 else rise)
def ruled: num %
  rule usual = 1
  rule high beats usual = 1 - share when share > rise

ask beside: 1 + rise, base * (1 + rise), 1 - share, rise - 1, max(1, rise)
ask compared: rise < 1, rise > 1, (if yes_ then 1 else rise) == 1
ask branch: rent * (if indexed then 1 + rise else 1), operand, if yes_ then 1 else rise
ask open_same: if open_ then 1 else 100 %
ask whole_values: whole, whole_minus, whole_as_if, whole_sum, one
ask reckoned: grown, ruled
ask row_pin: rise with rise = 1
ask if_pin: rise with rise = if yes_ then 1 else share
ask open_pin: rise with rise = if open_ then 1 else 1 %
ask units: rent + 1, wage + 1
ask step: round(rise, 1, half-up)

version v
  cite s
  governs always
  known 2026-01-01
  rise = 4.1
  share = 19 %
  base = 100 PLN
  rent = 1000 PLN
  wage = 30 PLN/hour
  indexed = false
  yes_ = true
  open_ = ? "open?"
"#;

    #[test]
    fn a_bare_one_beside_a_per_cent_is_the_whole_of_it() {
        // L §7.1: `%` is a scale and no unit, so 1 is 100 % beside a `num %`, an `if`'s other
        // branch too; a row, a pin, a `round`'s step and a whole value of a `num %` def or pin
        // are in the declared unit, so 1 is 1 % (tally 2.3.2, T1)
        let given = vec![Given {
            path: "percent.tally".to_owned(),
            bytes: Some(PER_CENT.as_bytes().to_vec()),
        }];
        let answer = run(Files::new(given), &Request::new(Asks::Every)).expect("an answer");
        let lines: Vec<&str> = answer
            .lines()
            .iter()
            .filter(|line| !line.starts_with("  "))
            .map(String::as_str)
            .collect();
        assert_eq!(
            lines,
            [
                "beside: (104.1 %, 104.1 PLN, 81 %, -95.9 %, 100 %)",
                "branch: (1 000 PLN, 100 PLN, 100 %)",
                "compared: (true, false, true)",
                "if_pin: 1 %",
                "open_pin: 1 %",
                "open_same: 100 %",
                "reckoned: (104.1 %, 81 %)",
                "row_pin: 1 %",
                "step: 0.04",
                "units: (1 001.00 PLN, 31 PLN/hour)",
                "whole_values: (1 %, -1 %, 1 %, 1 %, 1 %)"
            ],
            "each 1 by the place it stands in"
        );
    }

    /// A bare 1 as the whole value of everything declared `num %`, the `if` it stands in of
    /// another type: a def, a pin, an attribute, a band's argument and its row.
    const WHOLE: &str = r#"model whole
  tally 2
  on 2026-06-30
  start 2026-01-01
  end 2026-12-31

source s "invented"
unit PLN: currency minor 0.01

kind ev: event certain
  leg cash: PLN
  attr r1: num %
  attr r2: num %

place a: accounts PLN lives 2026-01-01..
place b: accounts PLN lives 2026-01-01..

index ks = int 1..2

input rise: num %
input share: num %
input half: num %
input pl: num
input first: bool
input amt: money PLN
input d: date
input keyed[k in ks]: num %

band bb(x: num %): num %
band bc(x: num %): num %

def z0: num % = if first then 1 else rise
def z1: num % = if first then 1 else rise * share
def z2: num % = if first then 1 else pl
def z3: num % = if first then (if first then 1 else pl) else rise
def z4: num % = -(if first then 1 else pl)
def z5: num % = if first then -1 else pl
def z6: num % = (if first then 1 else pl) as if {pl = share}
def z7[k in ks]: num % = if first then 1 else pl
def abs1: num % = abs(-1)
def plain: num = if first then 1 else pl

move mv: ev
  on d
  leg cash from a to b amount amt
  attr r1 = 1
  attr r2 = if first then 1 else pl

ask defs: z0, z1, z2, z3, z4, z5, z6, z7[1], plain
ask pin_num: rise with rise = if first then 1 else pl
ask pin_product: rise with rise = if first then 1 else rise * share
ask pin_as_if: rise as if {rise = if first then 1 else pl}
ask pin_keyed: keyed[1] with keyed[*] = if first then 1 else pl
ask pin_def: z0 with z0 = if first then 1 else pl
ask attributes: mv.r1, mv.r2
ask passed: bb(1), bb(-1), bb((1)), bb(1 %), bb(if first then 1 else pl)
ask passed_sum: bb(1 + 0), bb(abs(-1))
ask others: marginal(bb, 1), band_hi(bb, 1)
ask rows: bc(rise), bc(share), bc(half)
ask sizes: abs(-1), abs(-1) + rise, rise + abs(1), max(abs(1), rise), abs1

version v
  cite s
  governs always
  known 2026-01-01
  rise = 4.1 %
  share = 19 %
  half = 50 %
  pl = 0.5
  first = true
  amt = 5.00 PLN
  d = 2026-03-01
  keyed[1] = 3 %
  keyed[2] = 4 %
  opening[a] = 100.00 PLN at 2026-01-01 start
  opening[b] = 0.00 PLN at 2026-01-01 start
  bb: [-100 %, 0 %) = 7 %
  bb: [0 %, 1 %) = 5 %
  bb: [1 %, 100 %) = 1 + x
  bb: [100 %, inf) = 9 %
  bc: [0 %, 10 %) = if first then 1 else pl
  bc: [10 %, 20 %) = if first then 1 else rise
  bc: [20 %, inf) = 1
"#;

    #[test]
    fn a_bare_one_as_a_whole_value_is_in_the_declared_unit() {
        // L §7.1: as a row's, a pin's or a band row's; through an `if`, whatever the type of
        // its other branch (tally 2.3.2, T1; rulings 24, an argument; 25, `abs(-1)` no bare
        // figure)
        let given = vec![Given {
            path: "whole.tally".to_owned(),
            bytes: Some(WHOLE.as_bytes().to_vec()),
        }];
        let answer = run(Files::new(given), &Request::new(Asks::Every)).expect("an answer");
        let lines: Vec<&str> = answer
            .lines()
            .iter()
            .filter(|line| !line.starts_with("  cut"))
            .map(String::as_str)
            .collect();
        assert_eq!(
            lines,
            [
                "attributes: (1 %, 1 %)",
                "defs: (1 %, 1 %, 1 %, 1 %, -1 %, -1 %, 1 %, 1 %, 1)",
                "others: (0.0705, 100 %)",
                "passed: (101 %, 7 %, 101 %, 101 %, 101 %)",
                "passed_sum: (9 %, 9 %)",
                "pin_as_if: 1 %",
                "  pinned: rise = 1 %",
                "pin_def: 1 %",
                "  pinned: z0 = 1 %",
                "pin_keyed: 1 %",
                "  pinned: keyed[*] = 1 %",
                "pin_num: 1 %",
                "  pinned: rise = 1 %",
                "pin_product: 1 %",
                "  pinned: rise = 1 %",
                "rows: (1 %, 1 %, 1 %)",
                "sizes: (1, 1.041, 1.041, 1, 100 %)"
            ],
            "1 % in each"
        );
    }

    #[test]
    fn a_key_past_its_end_is_refused_beside_none() {
        // L §4.2 Keys and periods: `false` would say that there is a next key; every other
        // comparison of such a key stays, and so does one of a value that is no index's key
        let given = vec![Given {
            path: "past.tally".to_owned(),
            bytes: Some(PAST_THE_END.as_bytes().to_vec()),
        }];
        let answer = run(Files::new(given), &Request::new(Asks::Every)).expect("an answer");
        let lines: Vec<&str> = answer
            .lines()
            .iter()
            .filter(|line| !line.starts_with("  cut"))
            .map(String::as_str)
            .collect();
        let no = "refused: RUN-KEY 4 is outside ks";
        assert_eq!(
            lines,
            [
                "by_month: (false, refused: RUN-KEY 2027-01 is outside ms, false)",
                &format!("checks: {no}"),
                "checks_low: differs: low + 1 = 2, none = none",
                &format!("ints: ({no}, {no}, false, true)"),
                &format!("keys: (refused: RUN-KEY cc + 1 is outside ls, {no})"),
                "others: (true, false, false, false)"
            ],
            "beside none, and beside others"
        );
    }

    /// The lines of every ask of `text`, a model's, but the register's.
    fn every_line(text: &str) -> Vec<String> {
        let given = vec![Given {
            path: "m.tally".to_owned(),
            bytes: Some(text.as_bytes().to_vec()),
        }];
        let ran = run(Files::new(given), &Request::new(Asks::Every)).expect("an answer");
        let lines = ran.lines().iter().filter(|line| !line.starts_with("  "));
        lines.cloned().collect()
    }

    /// Members of each type beside a value they equal and one they don't.
    const MEMBERS: &str = r#"model members
  tally 2
  on 2026-06-30
  start 2026-01-01
  end 2026-12-31

source s "invented"
unit PLN: currency minor 0.01
place konto: accounts PLN lives 2026-01-01..
place work: accounts PLN lives 2026-01-01..
index ks = int 1..5
index ms = month 2026-01..2026-06
index names = [red, blue]

input n: int
input y: int
input open: int
input nil: int
input r: num
input z: num
input three: num
input a: money PLN
input b: money PLN
input c: num PLN
input d1: date
input d2: date
input early: date
input off: dates
input wide: dates
input kk: key ks
input who: key names
input mm: key ms

def e: num = exp(r) to 0.1
def bad: num = 1 / (r - r)
def ruled: int
  rule one beats base = 1 when n in [0, n]
  rule base = 0

ask bound: (e in [three, z]), (e in [z])
ask counted: count(k in ks where k in [1, n, y]), count(k in ks where n in [k])
ask dates: (d1 in off), (d2 in off), (early in wide), (d1 in [2026-01-05, d2])
ask holes: (n in [open, n]), (n in [open, y]), (open in [n, y]), not (n in [y, open])
ask ints: (n in [n, y]), (n in [r, z]), (r in [z, n]), (n in ([y, y]))
ask keys: (kk in [1, 2]), (kk in [3, 5]), (who in [blue, red]), (mm in [2026-01, 2026-02])
ask money: (a in [b, c]), (c in [b, a]), (b in [c])
ask nils: (n in [nil, y]), (n in [nil, n]), (nil in [n])
ask refused: (n in [bad, n]), (n in [bad, y]), (n in [open, bad])
ask rule: ruled law 2026-06-30
ask things: (konto in [work, konto]), (konto in [work])
ask window: (d2 in [early])

version v
  cite s
  governs always
  known 2026-01-01
  n = 1
  y = 7
  open = ? "open"
  nil = none
  r = 1
  z = 7
  three = 2.7
  a = 1.00 PLN
  b = 2.00 PLN
  c = 1 PLN
  d1 = 2026-01-05
  d2 = 2026-02-05
  early = window(2026-02-01, 2026-02-28)
  off = [2026-01-05, 2026-05-03]
  wide = [2026-02-05]
  kk = 2
  who = red
  mm = 2026-02
"#;

    #[test]
    fn a_member_of_a_list_is_one_it_equals() {
        // L §5.11 Logic: `x in [a, b]`, or in a `dates`, is true where `x ==` a member, decided
        // as `any` is: whatever the others are, then the first refusal, then the hole (tally
        // 2.3.2, ruling 18)
        let early = "date within window(2026-02-01, 2026-02-28) not precise enough for";
        assert_eq!(
            every_line(MEMBERS),
            [
                "bound: (true, false)",
                "counted: (1, 1)",
                &format!("dates: (true, false, ?\"{early} early in wide\" (early), true)"),
                "holes: (true, ?\"open\" (open), ?\"open\" (open), ?\"open\" (open))",
                "ints: (true, true, true, false)",
                "keys: (true, false, true, true)",
                "money: (true, true, false)",
                "nils: (false, true, refused: RUN-NONE nil is none here: a membership test)",
                "refused: (true, refused: RUN-DIV division by zero, refused: RUN-DIV division by zero)",
                "rule: 1",
                "things: (true, false)",
                &format!("window: ?\"{early} d2 == early\" (early)"),
            ],
            "equal to one, to none for certain, and neither"
        );
    }

    /// An `if` whose condition is a hole over branches of one number: 0.1 to 0.1, to 0.05 and
    /// exact, and 100 PLN with an interval and without.
    const UNDECIDED: &str = r#"model undecided
  tally 2
  on 2026-06-30
  start 2026-01-01
  end 2026-12-31

source s "invented"
unit PLN: currency minor 0.01

input c: num
input flag: bool
input yes_: bool
input e3: num
input amt: money PLN

def e1: num = ln(c) to 0.1
def e2: num = ln(c) to 0.05
def m2: num PLN = amt * (exp(c - c + e1 - e1) to 0.5)

ask finer: if flag then e1 else e2
ask first: if flag then e2 else e1
ask exact: if flag then e3 else e1
ask plain: if flag then e3 else e3
ask chain: if flag then e3 else if flag then e2 else e1
ask money: if flag then amt else m2
ask same: if flag then m2 else amt
ask taken: if yes_ then e2 else e1

version v
  cite s
  governs always
  known 2026-01-01
  c = 1.105
  flag = ? "which?"
  yes_ = true
  e3 = 0.1
  amt = 100 PLN
"#;

    #[test]
    fn an_if_left_open_holds_the_intervals_of_both_branches() {
        // L §7.3, §5.11 Logic: neither branch is decided, so the interval holds both of theirs,
        // an exact one's point too: ln(1.105) = 0.0998 lies in [0.05, 0.15] and in
        // [0.075, 0.125], and the wider prints whichever is written first (tally 2.3.2, R1)
        let lines = every_line(UNDECIDED);
        assert_eq!(
            lines,
            [
                "chain: ≈ 0.1 ± 0.05",
                "exact: ≈ 0.1 ± 0.05",
                "finer: ≈ 0.1 ± 0.05",
                "first: ≈ 0.1 ± 0.05",
                "money: ≈ 100.00 PLN ± 36 PLN",
                "plain: 0.1",
                "same: ≈ 100 PLN ± 36 PLN",
                "taken: ≈ 0.1 ± 0.025",
            ],
            "both branches' intervals"
        );
    }
}
