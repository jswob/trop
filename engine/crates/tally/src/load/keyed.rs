//! Load's checker, its keyed reads: an input, a def, a place or a move read at keys, each key at its position, and a postfix's index or field.
//! Spec: L §2.5 (names, keys by position: a key literal resolved against the index, kind or
//! axis at its position), §2.1 (a four-digit figure at a period key, an if's arms there),
//! §4.6 (a period at a key of another granularity), §5.10 (a place by its id or at keys), §5.7
//! and §5.14.3 (a movement's fields, a kind test's narrowing, `a.adjusts`), §6.4 (a
//! scenario's rows), §8.3 (`LOAD-KEY`, `-FIELD`, `-PARSE`, `-UNIT`); E §3.1 step 5 (each read
//! an edge with its keys' relation).
//! Twin: engine/tools/refcore/check.py (`read`, `key_pos`, `key_conv`, `period_conv`,
//! `t_index`, `t_field`, `member_read`, `dom_of`); check3.py (`m_place_value`,
//! `m_move_value`, `m_movement_field`); model.py (`kind_attrs`).
//! Invariants: each read is typed in refcore's order and recorded as an edge as it is typed; a
//! name the namespace proves is found by its typed id, a miss the engine's invariant; a
//! movement's field its kind lacks is read through the kind test that narrows its name, else
//! refused; every recursion is counted (R-16).

use super::across::bare;
use super::check::{Arms, AxisRead, Checker, Figure, Narrowed, Scope, Var, VarDom, invariant};
use super::keys::{RangeKey, resolve_key};
use super::random::DrawKey;
use super::reads::leg_type;
use super::srows::base_name;
use super::texts::{fill_ref, post_text, text};
use super::types::{
    Typed, granularity, is_keylit_node, key_lit_of, list_number, lit_rule, name_word, num,
    number_key, pk_name, refused, unit_error, unit_of, word_pk,
};
use crate::base::{Code, Load};
use crate::eval::year_form;
use crate::model::{
    BindInfo, Domain, KeyVal, KindSpec, NameKind, Node, NodeKind, PeriodWord, Reality, Rel, Ty,
};
use crate::syntax::{AggFn, Expr, Key, Lit, Postfix, SiteKey, Stop};
use crate::time::PeriodKind;
use std::collections::{BTreeMap, BTreeSet};

/// Whether expression `e`, through brackets and an `if`'s arms, which stand where the whole
/// stands, may be the tuple an `argmin`, `argmax`, `first` or `last` over several bindings
/// returns (L §2.5 Keys, §5.11's aggregate paragraph; G3's review B2).
fn returns_tuple(e: &Expr) -> bool {
    let mut work = vec![e];
    while let Some(node) = work.pop() {
        if let Expr::Agg(agg) = node
            && matches!(
                agg.func,
                AggFn::Argmin | AggFn::Argmax | AggFn::First | AggFn::Last
            )
            && agg.binds.len() > 1
        {
            return true;
        }
        if let Expr::Paren(inner) = node {
            work.push(inner);
        }
        if let Expr::If(parts, _) = node {
            let [_, yes, no] = parts.as_ref();
            work.extend([yes, no]);
        }
    }
    false
}

impl Checker {
    /// A read of an input or a def at keys (refcore's `read`). L §2.5, §4.6; E §3.1 step 5.
    pub(super) fn read(
        &mut self,
        m: &Reality,
        scope: &Scope,
        id: &str,
        kind: NameKind,
        keys: &[Key],
        depth: u32,
    ) -> Typed {
        let affx = if core::mem::take(&mut self.affx_hit) {
            super::random::SampleOf::AffineX
        } else {
            super::random::SampleOf::Scope
        };
        let (binds, declared, observed, priced) = if kind == NameKind::Input {
            let input = m.inputs.at(m.names.input_id(id)?)?;
            let priced = input.prices.is_some() && input.prices_by.is_some();
            (&input.binds, input.ty.clone(), input.observed, priced)
        } else {
            let def = m.defs.at(m.names.def_id(id)?)?;
            (&def.binds, Some(def.ty.clone()), false, false)
        };
        let node_kind = if kind == NameKind::Input {
            NodeKind::Input
        } else {
            NodeKind::Def
        };
        let tupled = self.tuple_keys(m, scope, keys, binds, depth)?;
        if keys.len() != binds.len() && !observed && !tupled {
            return Err(refused(
                Load::Key,
                format!(
                    "wrong number of keys for {id}: {}, not {}",
                    keys.len(),
                    binds.len()
                ),
            ));
        }
        if observed {
            let row = match keys {
                [Key::Expr(key)] if is_keylit_node(m, scope, key) => text(key),
                _ => {
                    return Err(refused(
                        Load::Key,
                        format!("an observation is read by its id: {id}[<id>]"),
                    ));
                }
            };
            // the row read by its id, for step 7's row-precise mark (tally 2.3.1 rulings 19 D)
            let named = &mut self.graph.named_rows;
            let by_input = named
                .entry(scope.item.clone())
                .or_insert_with(BTreeMap::new);
            let rows = by_input.entry(id.to_owned()).or_insert_with(BTreeSet::new);
            rows.insert(row);
            self.edge(&scope.item, Node::new(NodeKind::Input, id), Rel::Any);
            return Ok(Ty::Key("events".to_owned()));
        }
        let mut env = Vec::new();
        if tupled {
            env.extend(binds.iter().map(|b| (b.var.clone(), "$?".to_owned())));
        }
        for (pos, (key, bind)) in keys.iter().zip(binds).enumerate().filter(|_| !tupled) {
            let Key::Expr(kn) = key else {
                return Err(refused(
                    Load::Parse,
                    "cannot parse: * stands only in a pin".to_owned(),
                ));
            };
            let lit = self.bind_key(m, scope, kn, bind, depth)?;
            if matches!(bind.domain, Domain::Kind(_)) {
                self.kind_key(scope, kn, (Node::new(node_kind, id), pos));
            }
            let mut value = "$?".to_owned();
            if let Expr::Name(name) = kn
                && scope.is_var(name)
            {
                value = format!("${name}");
            }
            if let Some(named) = lit {
                value = named.text();
            }
            env.push((bind.var.clone(), value));
        }
        let target = Node::new(node_kind, id);
        let rel = super::check::relation(scope, keys);
        self.direct(&target);
        self.shifted(scope, &target, &rel, keys);
        self.edge(&scope.item, target.clone(), rel);
        let mut ty = declared.unwrap_or(Ty::Unseen);
        if priced {
            ty = num(unit_of(&ty)?);
        }
        if let Ty::Num(unit, lone) = &ty
            && unit.terms().iter().any(|(base, _)| base.starts_with('$'))
        {
            ty = Ty::Num(unit.subst(&env).map_err(unit_error)?, lone.clone());
        }
        if let Ty::Dist(unit) = &ty
            && unit.terms().iter().any(|(base, _)| base.starts_with('$'))
        {
            ty = Ty::Dist(unit.subst(&env).map_err(unit_error)?);
        }
        if matches!(ty, Ty::Dist(_)) {
            return self.dist_read(m, scope, &target, &ty, affx);
        }
        self.note_read(scope, &target);
        Ok(ty)
    }

    /// Key `key` of item `target`, keyed by a kind: what `target` reads of its key reaches the
    /// graph through this reader, so a key `o.fulfils` is noted for step 7's mark, and the
    /// reader's own key variable passes on what `target` reads of it (E §3.1 steps 5 and 7;
    /// tally 2.3.1 rulings 22 (6), part 1's review B1).
    fn kind_key(&mut self, scope: &Scope, key: &Expr, target: (Node, usize)) {
        if names_fulfils(key) {
            let keyed = self.graph.fulfils_keyed.entry(scope.item.clone());
            keyed.or_insert_with(BTreeSet::new).insert(target);
            return;
        }
        // the reader's own key variable, at its position, passes on what `target` reads there
        if let Expr::Name(var) = bare(key)
            && let Some(own) = scope.keyvars.iter().position(|v| v == var)
        {
            let passes = self.graph.key_passes.entry((scope.item.clone(), own));
            passes.or_insert_with(BTreeSet::new).insert(target);
        }
    }

    /// Whether a read's one key is the tuple `argmin`, `argmax`, `first` or `last` returns over
    /// as many bindings as the read has positions, bracketed or an `if`'s arms included: it
    /// stands in them, each of its keys checked against its position (refcore's `read`, its
    /// `tupitem`; tally 2.3.1 S6, Q1.12, G3's review B2). L §5.11's aggregate paragraph, §2.5.
    fn tuple_keys(
        &mut self,
        m: &Reality,
        scope: &Scope,
        keys: &[Key],
        binds: &[BindInfo],
        depth: u32,
    ) -> Result<bool, Stop> {
        let [Key::Expr(one)] = keys else {
            return Ok(false);
        };
        if binds.len() < 2 || !returns_tuple(one) {
            return Ok(false);
        }
        let Ty::Tuple(items) = self.expr(m, scope, one, None, depth)? else {
            return Ok(false);
        };
        if items.len() != binds.len() {
            return Ok(false);
        }
        for (item, bind) in items.iter().zip(binds) {
            self.key_conv(m, scope, item, &bind.domain, one)?;
        }
        Ok(true)
    }

    /// A place read by its id, or a keyed place at keys (refcore's `m_place_value`).
    /// L §5.10.
    pub(super) fn place_value(
        &mut self,
        m: &Reality,
        scope: &Scope,
        id: &str,
        keys: &[Key],
        depth: u32,
    ) -> Typed {
        let place = m.places.at(m.names.place_id(id)?)?;
        if keys.len() != place.binds.len() {
            return Err(refused(
                Load::Key,
                format!(
                    "wrong number of keys for place {id}: {}, not {}",
                    keys.len(),
                    place.binds.len()
                ),
            ));
        }
        for (key, bind) in keys.iter().zip(&place.binds) {
            let Key::Expr(kn) = key else {
                return Err(refused(
                    Load::Parse,
                    "cannot parse: * stands only in a pin".to_owned(),
                ));
            };
            self.bind_key(m, scope, kn, bind, depth)?;
        }
        self.edge(&scope.item, Node::new(NodeKind::Place, id), Rel::Any);
        Ok(Ty::Key(place.kind.clone()))
    }

    /// A movement instance named by its move and keys; a decision's is a running read of its
    /// legs (refcore's `m_move_value`). L §2.5, §5.14.1.
    pub(super) fn move_value(
        &mut self,
        m: &Reality,
        scope: &Scope,
        id: &str,
        keys: &[Key],
        depth: u32,
    ) -> Typed {
        self.move_instance(m, scope, id, keys, depth).map(Ty::Key)
    }

    /// The kind of a movement instance named by its move and keys, its keys checked and its
    /// reads noted (refcore's `m_move_value`, whose type is always that kind's key). L §2.5,
    /// §5.14.1.
    pub(super) fn move_instance(
        &mut self,
        m: &Reality,
        scope: &Scope,
        id: &str,
        keys: &[Key],
        depth: u32,
    ) -> Result<String, Stop> {
        let mv = m.moves.at(m.names.move_id(id)?)?;
        if keys.len() != mv.binds.len() {
            return Err(refused(
                Load::Key,
                format!(
                    "wrong number of keys for {id}: {}, not {}",
                    keys.len(),
                    mv.binds.len()
                ),
            ));
        }
        for (key, bind) in keys.iter().zip(&mv.binds) {
            let Key::Expr(kn) = key else {
                return Err(refused(
                    Load::Parse,
                    "cannot parse: * stands only in a pin".to_owned(),
                ));
            };
            self.bind_key(m, scope, kn, bind, depth)?;
        }
        self.edge(&scope.item, Node::new(NodeKind::Move, id), Rel::Any);
        if mv.decision {
            self.mark(
                &scope.item,
                crate::model::Mark::Legs,
                crate::model::Target::Move(id.to_owned()),
            );
        }
        Ok(mv.kind.clone())
    }

    /// A key at the position of binding `bind`, typed there as `key_pos` types it; a literal
    /// at a stepped range whose ends and step are literals is kept for load's check, wherever
    /// it is read, as a row's is (refcore's `key_pos`, `register_range_lit`; tally 2.1.7 R5,
    /// #106). L §2.5, §8.4.
    pub(super) fn bind_key(
        &mut self,
        m: &Reality,
        scope: &Scope,
        written: &Expr,
        bind: &BindInfo,
        depth: u32,
    ) -> Result<Option<KeyVal>, Stop> {
        let resolved = self.key_pos(m, scope, written, &bind.domain, depth)?;
        let Expr::Lit(key) = written.unbracketed() else {
            return Ok(resolved);
        };
        if bind.domain != Domain::Range {
            return Ok(resolved);
        }
        // a literal that is no value of a range is the key's own type check's (refcore's
        // `except LoadError: pass`)
        match crate::eval::range_literal_key(m, key) {
            Ok(Some(_)) => {
                let (file, line) = scope.file_line();
                self.range_keys.extend(RangeKey::of(bind, key, &file, line));
            }
            Ok(None) | Err(Stop::Refused(_)) => {}
            Err(stop) => return Err(stop),
        }
        Ok(resolved)
    }

    /// A key at a key position whose domain is `domain`: typed there, and checked against
    /// it; the key it names when written as a literal, bracketed or not (refcore's
    /// `key_pos`). L §2.1, §2.5, §4.2, §4.6.
    pub(super) fn key_pos(
        &mut self,
        m: &Reality,
        scope: &Scope,
        written: &Expr,
        domain: &Domain,
        depth: u32,
    ) -> Result<Option<KeyVal>, Stop> {
        // the key is read plainly: a calendar read at each day asked, or a read at a day the
        // reader states, is that read's own, not its keys' (L §4.2 "at any keys", §4.3, §4.6;
        // the gate fix review's G-1)
        let plain;
        let scope = if matches!(scope.mode, Some(Rel::Calendar | Rel::Explicit)) {
            plain = scope.without_mode();
            &plain
        } else {
            scope
        };
        let kn = written.unbracketed();
        if let (Domain::Axis(axis), Expr::Name(name)) = (domain, kn)
            && !scope.is_var(name)
        {
            if name == axis {
                self.axis_read(&scope.item, axis, AxisRead::AtKey);
                return Ok(None);
            }
            if m.axes.contains(name) {
                return Err(refused(
                    Load::Key,
                    format!("{name} is used as a key of {axis}"),
                ));
            }
        }
        if matches!(kn, Expr::If(..)) {
            arm_keys(m, scope, kn, domain)?;
        }
        if let Domain::Index(ix) = domain
            && let Some(pk) = m.indexes.get(ix).and_then(|index| index.period)
        {
            let gran = granularity(kn);
            if gran.is_some_and(|g| g != pk) {
                let t = self.expr(m, scope, kn, None, depth)?;
                self.key_conv(m, scope, &t, domain, kn)?;
                return Ok(None);
            }
            let four = matches!(kn, Expr::Lit(Lit::Num(n)) if n.four);
            // an `if` takes the type of the place it stands in, so a four-digit arm is read
            // as the bare figure is here: a year (L §2.1, the ruling on #113)
            let arms = !four && year_form(kn);
            if (four && pk != PeriodKind::Year) || arms {
                let t = self.expr(m, scope, kn, Some(&Ty::Period(PeriodWord::Year)), depth)?;
                self.key_conv(m, scope, &t, domain, kn)?;
                return Ok(None);
            }
        }
        let mut range_lit = false;
        // a number written at a list's or a stepped range's position is a key literal of it,
        // whatever its digits or unit (L §2.5, §7.1; tally 2.1.7 B1, 2.3.2 ruling 58)
        let numbered = matches!(domain, Domain::List(_) | Domain::Range);
        let number = match domain {
            Domain::List(_) => list_number(scope, kn)?,
            Domain::Range => number_key(kn)?,
            Domain::Index(_) | Domain::Kind(_) | Domain::Axis(_) => None,
        };
        if let (Domain::List(_), Some(lit)) = (domain, &number) {
            return resolve_lit(m, scope, &Expr::Lit(lit.clone()), domain).map(Some);
        }
        if is_keylit_node(m, scope, kn) || number.is_some() {
            match domain {
                Domain::Index(_) | Domain::Kind(_) | Domain::Axis(_) => {
                    return literal_key(m, scope, kn, domain).map(Some);
                }
                Domain::List(_) => return resolve_lit(m, scope, kn, domain).map(Some),
                Domain::Range => range_lit = true,
            }
        }
        let mut inner = scope.clone();
        // a key's figure is its own to allow, whatever its pin's value may state (L §7.1 An ask)
        inner.allow_lit = matches!(kn, Expr::Sum(..)) || range_lit;
        inner.arms = if numbered && matches!(kn, Expr::If(..)) {
            Arms::Keys
        } else {
            Arms::Figures
        };
        let expect = match domain {
            Domain::Index(ix) | Domain::Kind(ix) | Domain::Axis(ix) => Some(Ty::Key(ix.clone())),
            Domain::List(_) | Domain::Range => None,
        };
        let t = self.expr(m, &inner, kn, expect.as_ref(), depth)?;
        if let (Domain::Index(ix), Expr::Name(name)) = (domain, kn)
            && let Some(var) = scope.vars.get(name)
            && var.dom == VarDom::Range
            && let Some(end) = &var.end
        {
            self.draws.push(DrawKey {
                end: end.clone(),
                index: ix.clone(),
                at: scope.file_line(),
            });
        }
        self.key_conv(m, scope, &t, domain, kn)?;
        Ok(None)
    }

    /// A key's type checked against its position's domain (refcore's `key_conv`). L §2.5,
    /// §4.2 Keys as values, §4.6.
    fn key_conv(
        &mut self,
        m: &Reality,
        scope: &Scope,
        t: &Ty,
        domain: &Domain,
        kn: &Expr,
    ) -> Result<(), Stop> {
        let var = if let Expr::Name(name) = kn {
            scope.vars.get(name)
        } else {
            None
        };
        let listed = var.is_some_and(|v| matches!(v.ty, Ty::KeyList));
        if matches!(t, Ty::Unseen) {
            return Ok(());
        }
        if matches!(t, Ty::KeyList) || (listed && matches!(domain, Domain::Index(_))) {
            if let Some(var) = var {
                self.fix_list(m, scope, var, domain)?;
            }
            return Ok(());
        }
        let not_a_key = |dom: &str| {
            refused(
                Load::Key,
                format!("{} ({}) is not a key of {dom}", text(kn), t.show()),
            )
        };
        match domain {
            Domain::Index(ix) => {
                let index = m.indexes.at(m.names.index_id(ix)?)?;
                if let Ty::Key(other) = t {
                    if key_of_index(m, (ix, index), other, kn)? == Conv::Period {
                        self.period_read(scope, ix, kn);
                    }
                    return Ok(());
                }
                if index.is_int && matches!(t, Ty::Int | Ty::Flex(_) | Ty::Year4) {
                    return Ok(());
                }
                if index.is_int && matches!(t, Ty::Num(unit, _) if unit.is_one()) {
                    return Ok(());
                }
                if index.period.is_some() {
                    if matches!(t, Ty::Date | Ty::Never) {
                        return Ok(());
                    }
                    if let Ty::Period(word) = t {
                        period_conv(index.period, ix, word_pk(*word))?;
                        self.period_read(scope, ix, kn);
                        return Ok(());
                    }
                }
                Err(not_a_key(ix))
            }
            Domain::Kind(kind) => {
                if let Ty::Key(other) = t
                    && m.kinds.get(other).is_some()
                    && (m.subtree(kind).contains(other) || m.subtree(other).contains(kind))
                {
                    return Ok(());
                }
                let unit_kind = m.kinds.get(kind).is_some_and(|k| k.spec == KindSpec::Unit);
                if matches!(t, Ty::UnitKey) && (unit_kind || kind == "currencies") {
                    return Ok(());
                }
                Err(not_a_key(kind))
            }
            Domain::Axis(axis) => {
                if matches!(t, Ty::Key(other) if other == axis) {
                    return Ok(());
                }
                Err(not_a_key(axis))
            }
            Domain::List(_) | Domain::Range => Ok(()),
        }
    }

    /// A key-list variable read at a key position: the first position fixes its index, a
    /// second index is `LOAD-KEY`, and each of its keys must be a key there (refcore's
    /// `key_conv`, its key-list arm). L §2.5.
    pub(super) fn fix_list(
        &mut self,
        m: &Reality,
        scope: &Scope,
        var: &Var,
        domain: &Domain,
    ) -> Result<(), Stop> {
        let name = domain_name(domain);
        match self.kl_fixed.get(&var.id) {
            Some(fixed) if fixed != domain => {
                return Err(refused(
                    Load::Key,
                    format!(
                        "{} is used as a key of {} and {}",
                        var.name,
                        domain_name(fixed),
                        name
                    ),
                ));
            }
            Some(_) => {}
            None => {
                self.kl_fixed.insert(var.id, domain.clone());
            }
        }
        if let (Some(site), Domain::Index(ix)) = (&var.site, domain) {
            self.list_keys.insert(site.clone(), ix.clone());
        }
        for key in &var.keylist {
            resolve_lit(m, scope, &Expr::Lit(key.clone()), domain)?;
        }
        Ok(())
    }

    /// A base with its postfixes: a name read at keys, then fields (refcore's `t_index`,
    /// `t_field`). L §2.5, §3.1, §5.14.
    pub(super) fn post(
        &mut self,
        m: &Reality,
        scope: &Scope,
        base: &Expr,
        posts: &[Postfix],
        expect: Option<&Ty>,
        depth: u32,
    ) -> Typed {
        let Some(first) = posts.first() else {
            return self.expr(m, scope, base, expect, depth);
        };
        if let (Expr::Name(prefix), Postfix::Field(name)) = (base, first)
            && self.base_world.as_ref().is_some_and(|w| w.id == *prefix)
        {
            let rest = posts.get(1..).unwrap_or(&[]);
            return self.base_read(m, scope, name, rest, expect, depth);
        }
        if let Some((fill, fkeys, keys, used)) = fill_ref(m, scope, base, posts) {
            let ty = self.fill_read(m, scope, &fill, (&fkeys, &keys), depth)?;
            return self.post_rest((m, scope), base, posts, (ty, used));
        }
        let ty = match first {
            Postfix::Keys(keys) => self.index(m, scope, base, keys, depth)?,
            Postfix::Field(field) => {
                if names_fulfils(base) {
                    // a field read through a bracketed `(o.fulfils)` is one through `.fulfils`
                    // (L §5.19 Links; tally 2.3.1 rulings 22 (6), part 1's review B1)
                    self.graph.fulfils_fields.insert(scope.item.clone());
                }
                let t = self.expr(m, scope, base, None, depth)?;
                self.field(m, scope, Some(base), &t, field)?
            }
        };
        self.post_rest((m, scope), base, posts, (ty, 1))
    }

    /// `<base>.x` and its postfixes `rest` in a scenario's expression row: x read in the base,
    /// typed as refcore types the name its rewrite leaves (refcore's `m_check_scen_rows`):
    /// alone or under a field, as `t_name`'s base-world arm, after a fill's `taken`; at keys,
    /// as `t_index`, which names the base no more. L §6.4.
    fn base_read(
        &mut self,
        m: &Reality,
        scope: &Scope,
        name: &str,
        rest: &[Postfix],
        expect: Option<&Ty>,
        depth: u32,
    ) -> Typed {
        let bare = Expr::Name(name.to_owned());
        let keyed = matches!(rest.first(), Some(Postfix::Keys(_)));
        if !keyed && fill_ref(m, scope, &bare, rest).is_none() {
            let Some(world) = &self.base_world else {
                return Err(invariant("a base read outside a scenario row".to_owned()));
            };
            base_name(m, world, name)?;
        }
        if rest.is_empty() {
            return self.name(m, scope, name, expect, depth);
        }
        self.post(m, scope, &bare, rest, expect, depth)
    }

    /// The postfixes after the first `done` of `posts`, the value so far of type `ty`: fields
    /// of it; a key there is no read (refcore's `t_index`, `t_field`). L §2.5, §3.1.
    fn post_rest(
        &mut self,
        (m, scope): (&Reality, &Scope),
        base: &Expr,
        posts: &[Postfix],
        (mut ty, mut done): (Ty, usize),
    ) -> Typed {
        for post in posts.get(done..).unwrap_or(&[]) {
            let before = posts.get(..done).unwrap_or(&[]);
            // a field read through a row's `fulfils` is a field read of the instance it names
            // (L §5.19 Links; tally 2.3.1 rulings 22 (6))
            if let (Postfix::Field(_), [.., Postfix::Field(prev)]) = (post, before)
                && prev == "fulfils"
            {
                self.graph.fulfils_fields.insert(scope.item.clone());
            }
            let prefix = post_text(base, before);
            match post {
                Postfix::Keys(_) => {
                    return Err(refused(
                        Load::Parse,
                        format!("cannot parse: {prefix} is not read with keys"),
                    ));
                }
                Postfix::Field(field) => ty = self.field(m, scope, None, &ty, field)?,
            }
            done = done
                .checked_add(1)
                .ok_or(Stop::NotBuilt("a long postfix chain"))?;
        }
        Ok(ty)
    }

    /// `x[k]` with `x` a name (refcore's `t_index`). L §2.5.
    fn index(
        &mut self,
        m: &Reality,
        scope: &Scope,
        base: &Expr,
        keys: &[Key],
        depth: u32,
    ) -> Typed {
        if let Expr::Name(name) = base
            && !scope.is_var(name)
        {
            let Some(kind) = m.names.kind(name) else {
                return Err(refused(Load::Name, format!("unknown id {name}")).naming(name));
            };
            return match kind {
                NameKind::Input | NameKind::Def => self.read(m, scope, name, kind, keys, depth),
                NameKind::Place => self.place_value(m, scope, name, keys, depth),
                NameKind::Move => self.move_value(m, scope, name, keys, depth),
                NameKind::Unit
                | NameKind::Kind
                | NameKind::Index
                | NameKind::Axis
                | NameKind::Band
                | NameKind::Fill
                | NameKind::Version
                | NameKind::Ask
                | NameKind::Source
                | NameKind::Cut => Err(refused(
                    Load::Parse,
                    format!(
                        "cannot parse: {} {name} is not read with keys",
                        name_word(kind)
                    ),
                )),
            };
        }
        Err(refused(
            Load::Parse,
            format!("cannot parse: {} is not read with keys", text(base)),
        ))
    }

    /// `x.f` of a value of type `t`, the kind test whose narrowing gave it recorded for the run
    /// (refcore's `t_field`, and the flag `narrow_mark` reads). L §3.1, §5.7, §5.14.
    pub(super) fn field(
        &mut self,
        m: &Reality,
        scope: &Scope,
        base: Option<&Expr>,
        t: &Ty,
        field: &str,
    ) -> Typed {
        let (ty, used) = Self::field_of(m, scope, base, t, field)?;
        if let Some(test) = used {
            self.narrow_used.insert(test);
        }
        if let Some(Expr::Name(var)) = base.map(bare)
            && let Some(pos) = scope.keyvars.iter().position(|v| v == var)
            && scope
                .vars
                .get(var)
                .is_some_and(|v| matches!(v.dom, VarDom::Kind(_)))
        {
            // a field of a key over a kind: whoever names that key reads it (E §3.1 step 5)
            self.graph.key_fields.insert((scope.item.clone(), pos));
        }
        if let Ty::Key(kind) = t
            && self.reads_guarded_leg(m, kind, field)?
        {
            // a leg at a place the walk guards is booked against that place's balance, so
            // its record, read inside its combination, reads what the balances read (L §5.5,
            // R8), as `flows` of its move does
            self.edge(&scope.item, Node::balances(), Rel::Flows);
        }
        Ok(ty)
    }

    /// Whether field `field` of a movement of kind `kind` is the leg of a move of that kind,
    /// or of a kind under it, that touches a place the walk guards (`leg_guarded`). L §5.5,
    /// §5.14.
    fn reads_guarded_leg(&self, m: &Reality, kind: &str, field: &str) -> Result<bool, Stop> {
        for ((id, leg), guarded) in &self.leg_guarded {
            if !*guarded || leg != field {
                continue;
            }
            let mv = m.moves.at(m.names.move_id(id)?)?;
            if kind == "events" || m.chain(&mv.kind).iter().any(|k| k.id == kind) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// `x.f` of a value of type `t`, and the site of the kind test whose narrowing gave it, if
    /// one did (refcore's `t_field`). L §3.1, §5.7, §5.14. A prefix that names no item: a
    /// joint model's member whose namespace holds the ask `f` (no value, refcore's
    /// `member_read`), else an unknown id.
    pub(super) fn field_of(
        m: &Reality,
        scope: &Scope,
        base: Option<&Expr>,
        t: &Ty,
        field: &str,
    ) -> Result<(Ty, Option<SiteKey>), Stop> {
        if let (Some(Expr::Name(name)), Ty::KeyLit(_)) = (base, t)
            && !scope.is_var(name)
            && !m.names.contains_key(name)
        {
            if m.joint.as_ref().is_some_and(|j| j.names_ask(name, field)) {
                let text = format!("cannot parse: ask {name}.{field} is not a value");
                return Err(refused(Load::Parse, text));
            }
            let id = format!("{name}.{field}");
            return Err(refused(Load::Name, format!("unknown id {id}")).naming(&id));
        }
        if matches!(t, Ty::Unseen) {
            return Ok((Ty::Unseen, None));
        }
        if let Ty::Record(_) = t {
            let ty = t.field(field).cloned().ok_or_else(|| {
                refused(
                    Load::Field,
                    format!("{field} is not a field of {}", t.show()),
                )
            })?;
            return Ok((ty, None));
        }
        if let Ty::Key(kind) = t
            && let Some(info) = m.kinds.get(kind)
        {
            if info.spec == KindSpec::Event {
                let narrowed = narrowed_kind(scope, base);
                let sub = narrowed.as_ref().map(|n| n.kind.as_str());
                let (ty, used) = movement_field(m, kind, field, sub)?;
                return Ok((ty, narrowed.filter(|_| used).map(|n| n.test)));
            }
            return Err(refused(
                Load::Field,
                format!("{field} is not a field of a thing of {kind}"),
            ));
        }
        Err(refused(
            Load::Field,
            format!("{field} is not a field of {}", t.show()),
        ))
    }
}

/// The domain a key type's index, kind or axis is (refcore's `dom_of`).
pub(super) fn domain_of(m: &Reality, ix: &str) -> Option<Domain> {
    if m.indexes.get(ix).is_some() {
        return Some(Domain::Index(ix.to_owned()));
    }
    if m.kinds.get(ix).is_some() {
        return Some(Domain::Kind(ix.to_owned()));
    }
    (m.names.kind(ix) == Some(NameKind::Axis)).then(|| Domain::Axis(ix.to_owned()))
}

/// A domain's name, as a message names it.
fn domain_name(domain: &Domain) -> String {
    match domain {
        Domain::Index(id) | Domain::Kind(id) | Domain::Axis(id) => id.clone(),
        Domain::List(_) => "list".to_owned(),
        Domain::Range => "range".to_owned(),
    }
}

/// A key literal's key in `domain`, refused at the scope's line (refcore's
/// `resolve_key_literal`). L §2.5.
pub(super) fn resolve_lit(
    m: &Reality,
    scope: &Scope,
    node: &Expr,
    domain: &Domain,
) -> Result<KeyVal, Stop> {
    let Some(key) = key_lit_of(node) else {
        return Err(refused(
            Load::Key,
            format!("{} is not a key of {}", text(node), domain_name(domain)),
        ));
    };
    let (file, line) = scope.file_line();
    resolve_key(m, &key, domain, &file, line)
}

/// A key literal at a position of an index, a kind or an axis: a day, month or quarter, or a
/// four-digit figure at a period index, under the date figure's literal rule; then its key
/// there (refcore's `key_pos`, its literal arm). L §2.1, §2.5.
fn literal_key(m: &Reality, scope: &Scope, kn: &Expr, domain: &Domain) -> Result<KeyVal, Stop> {
    let dated = matches!(
        kn,
        Expr::Lit(Lit::Day(_) | Lit::Month(..) | Lit::Quarter(..))
    );
    let year = matches!(kn, Expr::Lit(Lit::Num(n)) if n.four)
        && matches!(domain, Domain::Index(ix) if m.indexes.get(ix).is_some_and(|i| i.period.is_some()));
    if dated || year {
        lit_rule(scope, Figure::Date, "", None)?;
    }
    resolve_lit(m, scope, kn, domain)
}

/// The key literals an `if` at a key position reaches through brackets and into both its
/// branches, which stand where the whole stands, each resolved as a bare one there, in the
/// text's order: off the index's keys, `LOAD-KEY` (refcore's `key_pos`, its `reach_leaves`
/// loop). A literal of another granularity at a time index, or a four-digit figure at one
/// not of years, reads the key whose period holds it, as the bare one does, and is left to
/// the whole. L §2.5 Keys, §4.6.
fn arm_keys(m: &Reality, scope: &Scope, kn: &Expr, domain: &Domain) -> Result<(), Stop> {
    let period = match domain {
        Domain::Index(ix) => m.indexes.get(ix).and_then(|index| index.period),
        Domain::Kind(_) | Domain::Axis(_) | Domain::List(_) => None,
        Domain::Range => return Ok(()),
    };
    let listed = matches!(domain, Domain::List(_));
    let mut work = vec![kn];
    while let Some(node) = work.pop() {
        if let Expr::If(parts, _) = node {
            let [_, yes, no] = parts.as_ref();
            work.extend([no, yes]);
            continue;
        }
        if let Expr::Paren(inner) = node {
            work.push(inner);
            continue;
        }
        if let Some(pk) = period {
            let other = granularity(node).is_some_and(|g| g != pk);
            let year = matches!(node, Expr::Lit(Lit::Num(n)) if n.four) && pk != PeriodKind::Year;
            if other || year {
                continue;
            }
        }
        if listed && let Some(lit) = list_number(scope, node)? {
            resolve_lit(m, scope, &Expr::Lit(lit), domain)?;
        } else if is_keylit_node(m, scope, node) {
            literal_key(m, scope, node, domain)?;
        }
    }
    Ok(())
}

/// How a key stands at its key position: as a key there, or as a period read at a key of a
/// time index, which load folds at the end (refcore's `key_conv`, its `period` result).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Conv {
    /// A key of the position's index, an integer, or a day.
    Plain,
    /// A period no wider than the index's keys.
    Period,
}

/// A key of index `other` at a key of `ix`: the same index, two integer indexes, or two
/// period indexes where the period isn't wider (refcore's `key_conv`, its key arm). L §2.5,
/// §4.6.
fn key_of_index(
    m: &Reality,
    (ix, index): (&str, &crate::model::IndexInfo),
    other: &str,
    kn: &Expr,
) -> Result<Conv, Stop> {
    if other == ix {
        return Ok(Conv::Plain);
    }
    if let Some(theirs) = m.indexes.get(other) {
        if index.is_int && theirs.is_int {
            return Ok(Conv::Plain);
        }
        if let (Some(_), Some(pk)) = (index.period, theirs.period) {
            period_conv(index.period, ix, pk)?;
            return Ok(Conv::Period);
        }
    }
    Err(refused(
        Load::Key,
        format!("{} is used as a key of {other} and {ix}", text(kn)),
    ))
}

/// `LOAD-KEY` when a period is wider than the index's keys (refcore's `period_conv`).
/// L §4.6.
fn period_conv(index_pk: Option<PeriodKind>, ix: &str, pk: PeriodKind) -> Result<(), Stop> {
    let order = |p: Option<PeriodKind>| match p {
        Some(PeriodKind::Day) => 0,
        Some(PeriodKind::Month) => 1,
        Some(PeriodKind::Quarter) => 2,
        Some(PeriodKind::Year) => 3,
        None => 9,
    };
    if order(Some(pk)) > order(index_pk) {
        let keys = index_pk.map_or("?", pk_name);
        return Err(refused(
            Load::Key,
            format!(
                "a {} holds no key of {ix}, whose keys are {keys}s",
                pk_name(pk)
            ),
        ));
    }
    Ok(())
}

/// The subkind a kind test narrows a field's object to here: a name, parentheses aside, the
/// one object a kind test narrows (refcore's `sc.narrow`, read for a name only). `None` for
/// a field read after another postfix, never a name. L §5.7.
fn narrowed_kind(scope: &Scope, base: Option<&Expr>) -> Option<Narrowed> {
    let mut object = base;
    while let Some(Expr::Paren(inner)) = object {
        object = Some(inner.as_ref());
    }
    let Some(Expr::Name(name)) = object else {
        return None;
    };
    scope.narrow.get(name).cloned()
}

/// A field of a movement of event kind `kind`, and whether the narrowing gave it: a leg, an
/// attribute, `day`, `fulfils`; else, of a name a kind test narrows to a subkind, the
/// subkind's leg or attribute; any other, of a movement of `events` (`a.adjusts.f`, a
/// variable bound over the root), is read by name over every event kind; else `LOAD-FIELD`: a
/// field of a subkind read where no test narrows the variable stays refused (refcore's
/// `m_movement_field`). L §5.7, §5.14, §5.14.3, §8.3.
fn movement_field(
    m: &Reality,
    kind: &str,
    field: &str,
    narrowed: Option<&str>,
) -> Result<(Ty, bool), Stop> {
    if let Some(ty) = kind_field(m, kind, field) {
        return Ok((ty?, false));
    }
    match field {
        "day" => return Ok((Ty::Date, false)),
        "fulfils" => return Ok((Ty::Key("events".to_owned()), false)),
        _ => {}
    }
    if let Some(sub) = narrowed.filter(|sub| *sub != kind)
        && let Some(ty) = kind_field(m, sub, field)
    {
        match ty {
            Ok(ty) => return Ok((ty, true)),
            Err(Stop::Refused(r)) if matches!(r.code(), Code::Load(_)) => {}
            Err(stop) => return Err(stop),
        }
    }
    if kind == "events"
        && let Some(ty) = event_field(m, field)?
    {
        return Ok((ty, false));
    }
    Err(refused(
        Load::Field,
        format!("{field} is not a field of {kind}"),
    ))
}

/// A leg or an attribute of event kind `kind`, the root's attributes first, as refcore's
/// `kind_attrs` lists them; `None` when it has none of that name. L §5.14, §5.14.3.
fn kind_field(m: &Reality, kind: &str, field: &str) -> Option<Typed> {
    for (leg, unit, _) in m.kind_legs(kind) {
        if leg == field {
            return Some(leg_type(m, &unit));
        }
    }
    let chain = m.chain(kind);
    for info in chain.iter().rev() {
        if !info.attrs.iter().any(|(attr, _)| attr == field) {
            continue;
        }
        let declared = info.attr_types.iter().find(|(attr, _)| attr == field);
        if let Some((_, Some(ty))) = declared {
            return Some(Ok(ty.clone()));
        }
        // An attribute the prelude declares has no written type: refcore's `DYN`, but an
        // adjustment's `adjusts`, the movement it adjusts (L §5.14.3).
        let adjustment = chain.iter().any(|k| k.id == "adjustments");
        return Some(Ok(if adjustment && field == "adjusts" {
            Ty::Key("events".to_owned())
        } else {
            Ty::Dyn
        }));
    }
    None
}

/// A field of a movement whose kind load doesn't know (`a.adjusts`, a key of `events`): the
/// first event kind, in the order declared, with a leg of that name gives a leg's record of
/// unit `any`, or with an attribute of that name its declared type, else `dyn` (refcore's
/// `m_movement_field`, its `events` arm, read by name at run). L §5.14.3.
fn event_field(m: &Reality, field: &str) -> Result<Option<Ty>, Stop> {
    for (id, kind) in m.kinds.entries() {
        if kind.spec != KindSpec::Event {
            continue;
        }
        if m.kind_legs(id).iter().any(|(leg, _, _)| leg == field) {
            return leg_type(m, "any").map(Some);
        }
        for info in m.chain(id).into_iter().rev() {
            if info.attrs.iter().any(|(attr, _)| attr == field) {
                let declared = info.attr_types.iter().find(|(attr, _)| attr == field);
                let ty = declared.and_then(|(_, ty)| ty.clone());
                return Ok(Some(ty.unwrap_or(Ty::Dyn)));
            }
        }
    }
    Ok(None)
}

/// Whether `e`, its brackets off, is a row's link `o.fulfils` (L §5.19 Links).
fn names_fulfils(e: &Expr) -> bool {
    let Expr::Post(_, fixes) = bare(e) else {
        return false;
    };
    matches!(fixes.last(), Some(Postfix::Field(field)) if field == "fulfils")
}
