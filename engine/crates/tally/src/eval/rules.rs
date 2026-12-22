//! Def cells: a def read at its keys, its law date set by `at`, its value from a given or from the rule that wins, kept in the memo.
//! Spec: L §5.11 (def and rule: `at`, givens, the versions of a rule in force, `when`,
//! `beats`, the candidates, a hole `when`, `RUN-CONFLICT`, `RUN-NO-RULE`), §4.3 (the law date),
//! §8.2 (`assumed`, `given`, `missing` entries); E §3.2 (the memo: one cell per def, keys and
//! context, its result kept, refusal included; a cell read while it is computed is `RUN-CYCLE`);
//! L §4.4 (a window a def computes is the read's value in its cell's world; one it passes on
//! keeps the read that made it); E §10 (a walk-bound def's cell at each walk point a decision
//! read it, kept for `explain`); L §5.18 (a `solve` a rule states, `solve.rs`'s), §7.3 (a
//! `to u` step that is a rule's whole value prints as the def's own line).
//! Twin: engine/tools/refcore/evaluate.py (`read_def`, `_read_def`, `law_value`, `def_cell`,
//! `coerce_def`, `rule_in_force`, `beats_order`, `eval_rules`).
//! Invariants: every result a cell computes is kept, with the register entries it met; the
//! entries reach every reader of the cell; recursion through cells is counted (R-16).

use std::collections::BTreeMap;
use std::rc::Rc;

use super::state::{
    Binding, Cell, Ctx, DEPTH_LIMIT, DefShare, Engine, Env, Task, Var, a_day, invariant, num_stop,
    refuse, refuse_load,
};
use crate::base::{Load, Run};
use crate::hole::{Hole, spread};
use crate::model::{
    BindInfo, Class, DefInfo, Domain, KeyVal, Node, NodeKind, Number, Reality, RuleVer, Shown, Ty,
    Unit, Value, Window,
};
use crate::read::{Clocks, Test, candidates, choose, held, origin, rule_in_force, worded};
use crate::syntax::{Expr, LawDate, RuleValue, Stop};
use crate::time::Day;

use super::convert::{ConvertFor, Converted, convert_read, int_given};
use super::ids::Keys;
use super::memo::{CellId, LawClass, Read, rows_class, rules_class};
use super::read::{at_keys, pinned_at, row_cell, shown};
use super::trace::{RuleState, Seen};
use super::windows::{Takes, as_read, held_by, listed, named_window, window_days};

impl Engine {
    /// A read of def `def` at keys already made keys (refcore's `read_def`): its law date by
    /// its `at`, then its cell. Its key binds' `where` and its `at` are the def's own, so the
    /// def holds the projections they write (L §5.14.1: "the item holding the read: in a def";
    /// "the def that holds it, never … who reads the def"). L §5.11, §4.3.
    ///
    /// # Errors
    ///
    /// The refusals of the def's evaluation.
    pub(super) fn read_def_at(
        &mut self,
        m: &Reality,
        def: &DefInfo,
        keys: &Keys,
        ctx: Ctx,
    ) -> Result<Value, Stop> {
        // a def whose cell's context reads nothing holds nothing here, and binds its keys only
        // where its rules run
        let read = if reads_first(def) {
            let share = self.def_share(m, def);
            let env = key_env(&share, keys);
            let outer = self.holder.replace(Rc::clone(&share.node));
            let read = self.read_def_held(m, def, (keys, Some(&env)), ctx);
            self.holder = outer;
            read
        } else {
            self.read_def_held(m, def, (keys, None), ctx)
        };
        self.keep_walk_cell(m, def, keys, ctx, &read)?;
        read
    }

    /// Keeps walk-bound def `def`'s cell at `keys` where a decision read it at its point of
    /// a main walk, its value or refusal, for `explain` to print (refcore's `read_def`, its
    /// `walk_cells`); an engine answering another ask keeps none, so copies none. E §10,
    /// §3.2.
    ///
    /// # Errors
    ///
    /// `ENGINE-INVARIANT` for a walk the engine lacks.
    fn keep_walk_cell(
        &mut self,
        m: &Reality,
        def: &DefInfo,
        keys: &[KeyVal],
        ctx: Ctx,
        read: &Result<Value, Stop>,
    ) -> Result<(), Stop> {
        let Some(at) = ctx.at else {
            return Ok(());
        };
        if !self.keep_walk_cells
            || self.rereading
            || !m.graph.walk_bound.contains(&def.id)
            || self.walk(at.walk)?.proj.is_some()
        {
            return Ok(());
        }
        let kept = match read {
            Ok(value) => Ok(value.clone()),
            Err(Stop::Refused(refusal)) => Err(refusal.clone()),
            Err(_) => return Ok(()),
        };
        let key = (at.walk, origin(&def.id, keys));
        match self.walk_cells.get_mut(&key) {
            Some(cells) => {
                cells.insert(at.point, kept);
            }
            None => {
                self.walk_cells
                    .insert(key, BTreeMap::from([(at.point, kept)]));
            }
        }
        Ok(())
    }

    /// [`Engine::read_def_at`] with the def holding what its `where` and `at` read, its keys
    /// bound in `env` where it has any (`reads_first`). L §5.11, §5.14.1.
    fn read_def_held(
        &mut self,
        m: &Reality,
        def: &DefInfo,
        (keys, env): (&Keys, Option<&Env>),
        ctx: Ctx,
    ) -> Result<Value, Stop> {
        // the cell's context is made in a frame of its own, gone while the cell reads on
        // (R-16)
        let cell = match self.cell_ctx(m, def, (keys, env), ctx)? {
            Err(read) => return Ok(read),
            Ok(cell) => cell,
        };
        let value = self.def_cell(m, def, keys, cell)?;
        // only a window is named by its read: any other value is itself, its cell's names
        // never built (#244 row 8)
        if !matches!(value, Value::Window(_)) {
            return Ok(value);
        }
        // a window the def computed is this read's value, in the world its cell is computed
        // in; one it passes on keeps the read that made it (L §4.4); one no cell held before,
        // written in its rule, is the unknown day of this cell, which a caller pins (R21)
        let figure = origin(&def.id, keys);
        let value = as_read(value, (&def.id, keys), cell.world());
        Ok(held_by(value, (format!("def {figure}"), &figure)))
    }

    /// The context def `def`'s cell at its keys is computed in, `env` binding them: its law
    /// date by its `at`, after its key binds' `where`; else the read's value already: a pin
    /// of the cell, or a hole law date (refcore's `read_def`). L §5.11, §4.3, §5.14.1.
    fn cell_ctx(
        &mut self,
        m: &Reality,
        def: &DefInfo,
        (keys, env): (&Keys, Option<&Env>),
        ctx: Ctx,
    ) -> Result<Result<Ctx, Value>, Stop> {
        let ctx = if m.graph.walk_bound.contains(&def.id) {
            ctx
        } else {
            Ctx { at: None, ..ctx }
        };
        if self.def_share(m, def).assumed {
            self.index_assumed(m, &def.binds)?;
        }
        // a pin wins over the def's rules and givens (L §5.11); the def's cell keeps only the
        // pins its def reaches (E §3.2)
        if let Some(pinned) = self.pin_of(&def.id, keys, ctx)? {
            let value = pinned_at(pinned, &def.binds, keys)?;
            return Ok(Err(Self::pinned_window(value, &origin(&def.id, keys))));
        }
        let ctx = self.trimmed(m, &def.id, ctx)?;
        for bind in &def.binds {
            let Some(filter) = &bind.node.filter else {
                continue;
            };
            let env = env.ok_or_else(unbound)?;
            if self.ev(m, filter, env, ctx.at_law(None))? != Value::Bool(true) {
                return Err(refuse(
                    Run::Domain,
                    format!("{} read at a key its key bind's where leaves out", def.id),
                ));
            }
        }
        let cell = match &def.at {
            None => ctx.at_law(None),
            Some(LawDate::Reader) => {
                if ctx.law.is_none() {
                    return Err(refuse_load(
                        Load::LawDate,
                        format!("ask reaches an at reader def ({}) without law", def.id),
                    ));
                }
                ctx
            }
            Some(LawDate::Expr(e)) => {
                let law = self.ev(m, e, env.ok_or_else(unbound)?, ctx)?;
                if let Value::Hole(_) = law {
                    return Ok(Err(law));
                }
                if let Value::Window(w) = &law {
                    // a window `at` reads the def at each law date the window can take
                    // (L §4.3, §5.14 `at e`); the memo shares a class's cells
                    return self.def_window(m, def, keys, ctx, w).map(Err);
                }
                let Value::Day(day) = law else {
                    return Err(bad_law_date(m, def, &law)?);
                };
                ctx.at_law(Some(a_day(day)?))
            }
        };
        Ok(Ok(cell))
    }

    /// Def `def` whose `at` gives window `w`: its cell at each law date the window can take,
    /// one value where all agree, else `HOLE-IMPRECISE` (refcore's `def_window`). L §4.3,
    /// E §3.2.
    ///
    /// # Errors
    ///
    /// The refusals of its cells; not built where every day gives the gap rule's hole and
    /// they differ only by the day they name (E §3.2's classes, refcore's `window_bounded`).
    fn def_window(
        &mut self,
        m: &Reality,
        def: &DefInfo,
        keys: &Keys,
        ctx: Ctx,
        w: &Window,
    ) -> Result<Value, Stop> {
        listed("at", Takes::LawDate)?;
        // once per law-date class: a day its class holds gives what it gave (L §4.4's cost)
        let mut vals = Vec::new();
        let mut class: Option<LawClass> = None;
        for day in window_days(w)? {
            if class.is_some_and(|c| c.holds(day)) {
                continue;
            }
            let mark = self.open_law_class(day);
            let value = self.def_cell(m, def, keys, ctx.at_law(Some(day)));
            class = Some(self.close_law_class(mark, day)?);
            vals.push(as_read(value?, (&def.id, keys), ctx.world()));
        }
        let Some((first, rest)) = vals.split_first() else {
            return Err(invariant("a window with no day"));
        };
        if rest.iter().all(|v| v == first) {
            return Ok(first.clone());
        }
        let window = w.question_text();
        let imprecise = Value::Hole(
            Hole::asked(
                &format!(
                    "date within {window} not precise enough for the law date of {}",
                    def.id
                ),
                &origin(&def.id, keys),
            )
            .carrying(&w.carry),
        );
        let mut undated = Vec::with_capacity(vals.len());
        for v in &vals {
            let Value::Hole(h) = v else {
                return Ok(imprecise);
            };
            undated.push(h.undated());
        }
        // every day a hole, alike but for the day the gap rule's names: one law-date class
        // or two, by the spans inside the window (E §3.2)
        let dated = undated.iter().any(|(_, dated)| *dated);
        let alike = match undated.split_first() {
            Some(((head, _), others)) => others.iter().all(|(q, _)| q == head),
            None => true,
        };
        if dated && alike {
            return Err(Stop::NotBuilt(
                "a window `at` whose days give the gap rule's holes (E §3.2's classes)",
            ));
        }
        Ok(imprecise)
    }

    /// What the reads of def `def` share, made at the first. L §5.11, §5.14.1.
    fn def_share(&mut self, m: &Reality, def: &DefInfo) -> Rc<DefShare> {
        let number = def.symbol.number();
        if let Some(share) = self.def_shares.get(&number) {
            return Rc::clone(share);
        }
        let assumed = |bind: &BindInfo| {
            matches!(&bind.domain, Domain::Index(id)
                if m.indexes.get(id).is_some_and(|ix| ix.assumed.is_some()))
        };
        let share = Rc::new(DefShare {
            node: Rc::new(Node::new(NodeKind::Def, &def.id)),
            bindings: def.binds.iter().map(key_binding).collect(),
            assumed: def.binds.iter().any(assumed),
        });
        self.def_shares.insert(number, Rc::clone(&share));
        share
    }

    /// A def's cell: the memo's result, or the rules evaluated now and kept (refcore's
    /// `def_cell`); past the counted depth the cell waits on the work stack and the read
    /// unwinds (R-16). E §3.2.
    pub(super) fn def_cell(
        &mut self,
        m: &Reality,
        def: &DefInfo,
        keys: &Keys,
        ctx: Ctx,
    ) -> Result<Value, Stop> {
        // the memo's lookup and the keeping run in frames of their own, gone while the rules
        // read on (R-16)
        let id = match self.open_cell(def, keys, ctx)? {
            Err(read) => return read,
            Ok(id) => id,
        };
        let share = self.def_share(m, def);
        let outer = self.holder.replace(Rc::clone(&share.node));
        let node = self.trace_def(id, (&def.id, keys), ctx.law);
        let env = key_env(&share, keys);
        let result = self
            .rules(m, def, (keys, &env, ctx), node)
            .and_then(|v| coerce_def(m, def, v));
        let result = self.close_cell(id, (node, outer), ctx, result);
        #[cfg(feature = "counters")]
        if result != Err(Stop::Deep) && result != Err(Stop::NotBuilt(super::GUARDED)) {
            self.counts.miss(&def.id);
        }
        result
    }

    /// The start of def `def`'s cell at its keys: the memo's result, a cell read while it is
    /// computed, or a cell past the counted depth, waiting on the work stack, as the read's
    /// result; else the cell opened and counted (refcore's `def_cell`). E §3.2.
    fn open_cell(
        &mut self,
        def: &DefInfo,
        keys: &Keys,
        ctx: Ctx,
    ) -> Result<Result<CellId, Result<Value, Stop>>, Stop> {
        let key = self.cell_key(def.symbol, keys, ctx)?;
        let id = CellId::new(key, ctx.law);
        // under a trace the cone is evaluated again: the memo gives only a cell the trace
        // has met, which is referenced by its node (E §10)
        let seen = self.trace_seen(id);
        if let Some((cell, class)) = self.cells.get(key, ctx.law).filter(|_| seen != Seen::Unmet) {
            let result = cell.result.clone();
            let met = cell.met.clone();
            self.absorb(&met);
            self.narrow(ctx.law, class);
            match seen {
                Seen::Met(at) => self.trace_again(at),
                Seen::Dropped(at) => self.trace_taken_back(id, at),
                Seen::Untraced | Seen::Unmet => {}
            }
            self.read(Read::Cell(id));
            #[cfg(feature = "counters")]
            self.counts.add(crate::Unit::DefHit);
            return Ok(Err(result));
        }
        if self.active.contains(&id) {
            self.narrow_open_to_days();
            self.read(Read::Cell(id));
            if self.guarded.as_ref().is_some_and(|g| g.contains(&id)) {
                // the walk a leg's read started inside this cell needs it: that walk's
                // attempt is given up (refcore's `outer_hit`)
                return Ok(Err(Err(Stop::NotBuilt(super::GUARDED))));
            }
            return Ok(Err(Err(refuse(
                Run::Cycle,
                format!(
                    "{} reads itself through a computed key",
                    origin(&def.id, keys)
                ),
            ))));
        }
        if self.depth >= DEPTH_LIMIT {
            self.work.push(Task {
                def: def.id.clone(),
                keys: keys.clone(),
                ctx,
                unwound: Vec::new(),
            });
            return Ok(Err(Err(Stop::Deep)));
        }
        self.active.insert(id);
        self.depth = self
            .depth
            .checked_add(1)
            .ok_or_else(|| invariant("the depth count"))?;
        self.open_met(ctx.law);
        Ok(Ok(id))
    }

    /// The end of cell `id`, its rules' `result` computed under trace node `node`, the
    /// holder `outer` restored: uncounted, and kept in the memo with the register entries
    /// and reads it met, unless it waits on the work stack or a walk's attempt was given up
    /// (refcore's `def_cell`). E §3.2.
    fn close_cell(
        &mut self,
        id: CellId,
        (node, outer): (Option<usize>, Option<Rc<Node>>),
        ctx: Ctx,
        result: Result<Value, Stop>,
    ) -> Result<Value, Stop> {
        self.trace_close(node);
        self.trace_cell(id, node, &result);
        self.holder = outer;
        let closed = self.close_met();
        self.depth = self
            .depth
            .checked_sub(1)
            .ok_or_else(|| invariant("the depth count"))?;
        let (met, class, reads) = closed?;
        if result == Err(Stop::Deep) {
            self.suspend(id)?;
            #[cfg(feature = "counters")]
            self.counts.add(crate::Unit::DefUnwound);
            return result;
        }
        self.active.remove(&id);
        if result == Err(Stop::NotBuilt(super::GUARDED)) {
            // a walk's attempt given up: nothing it reached is kept (refcore's journal)
            return result;
        }
        self.absorb(&met);
        // a walk-bound cell is kept at its own point and law date (E §3.2)
        let class = match (ctx.at, ctx.law) {
            (Some(_), Some(day)) => LawClass::day(day),
            _ => class,
        };
        let cell = Cell {
            result: result.clone(),
            met,
            reads,
        };
        let kept = self.cells.keep(id.key, ctx.law, class, cell)?;
        self.narrow(ctx.law, kept);
        self.read(Read::Cell(id));
        result
    }

    /// A def's value at its keys: a given that governs, else the rule that wins (refcore's
    /// `eval_rules`); under a trace, each rule's state on the def cell's node `node` (E §10).
    /// L §5.11 steps 1–5.
    fn rules(
        &mut self,
        m: &Reality,
        def: &DefInfo,
        (keys, env, ctx): (&Keys, &Env, Ctx),
        node: Option<usize>,
    ) -> Result<Value, Stop> {
        // the rule is chosen in its own frame, gone before its value reads on (R-16)
        let rule = match self.winning(m, def, (keys, env, ctx), node)? {
            Err(decided) => return Ok(decided),
            Ok(win) => version_of(def, win)?,
        };
        match &rule.rule.value {
            RuleValue::Hole(text) => Ok(Value::Hole(Hole::asked(text, &origin(&def.id, keys)))),
            RuleValue::Expr(e) => {
                let group = self.trace_group();
                let value = self.ev(m, e, env, ctx);
                self.trace_close(group);
                if let Expr::To(..) = crate::load::unwrapped(e) {
                    self.trace_whole(group);
                }
                self.trace_groups(node, &rule.label, (None, group));
                at_cell(m, (def, keys), value)
            }
            RuleValue::Solve(form) => {
                let group = self.trace_group();
                let value = self.solve(m, form, env, ctx);
                self.trace_close(group);
                self.trace_groups(node, &rule.label, (None, group));
                at_cell(m, (def, keys), value)
            }
        }
    }

    /// The rule of def `def` that wins at its keys (L §5.11 steps 1–4), with its register
    /// entries; else the value already decided: a given that governs, or a hole `when` that
    /// keeps the def a hole (refcore's `eval_rules`). L §5.11.
    fn winning(
        &mut self,
        m: &Reality,
        def: &DefInfo,
        (keys, env, ctx): (&Keys, &Env, Ctx),
        node: Option<usize>,
    ) -> Result<Result<InForce, Value>, Stop> {
        let figure = origin(&def.id, keys);
        if let Some(given) = self.given(m, def, keys, ctx, node)? {
            return Ok(Err(given));
        }
        if let Some(day) = ctx.law {
            let class = rules_class(m, def, (ctx.cut, ctx.world), day)?;
            self.narrow(ctx.law, class);
        }
        let live = in_force(m, def, self.clocks(ctx, &def.id)?)?;
        let order = beats_order(def, &live)?;
        let mut applicable: Vec<InForce> = Vec::new();
        let mut unknown: Vec<(InForce, Hole)> = Vec::new();
        let mut missing_true: Vec<InForce> = Vec::new();
        for at in order {
            let rule = version_of(def, at)?;
            if beaten_by_any(def, &applicable, at) {
                self.trace_beaten(def, node, at, &applicable);
                continue;
            }
            let Some(when) = &rule.rule.when else {
                applicable.push(at);
                continue;
            };
            self.push();
            let group = self.trace_group();
            let w = self.ev(m, when, env, ctx);
            self.trace_close(group);
            let met = self.pop_alone();
            self.absorb(&met);
            if met.missing_held() {
                missing_true.push(at);
            }
            let tested = w?;
            self.trace_tested(node, (&rule.label, group), &tested);
            if let Value::Hole(h) = tested {
                unknown.push((at, h));
                continue;
            }
            if tested == Value::None {
                return Err(refuse(
                    Run::None,
                    format!("the when of {}.{} is none here", def.id, rule.label),
                ));
            }
            let Value::Bool(holds) = tested else {
                return Err(refuse_load(
                    Load::Unit,
                    format!("the when of {}.{} is not bool", def.id, rule.label),
                ));
            };
            if holds {
                applicable.push(at);
            }
        }
        let cands: Vec<InForce> = applicable
            .iter()
            .copied()
            .filter(|l| !beaten_by_any(def, &applicable, *l))
            .collect();
        let law_text = ctx.law.map_or_else(|| "no law date".to_owned(), Day::text);
        let relevant = changes_outcome(def, &cands, &unknown);
        if let ([first, second, ..], None) = (cands.as_slice(), &relevant) {
            self.narrow_to_day(ctx.law);
            return Err(refuse(
                Run::Conflict,
                format!(
                    "rules {} and {} both win for {figure} on {law_text}",
                    version_of(def, *first)?.label,
                    version_of(def, *second)?.label
                ),
            ));
        }
        self.trace_candidates(def, node, &applicable, &cands);
        if let Some(hole) = relevant {
            for cand in &cands {
                self.trace_state(node, label_of(def, *cand), RuleState::Candidate);
            }
            return Ok(Err(Value::Hole(hole)));
        }
        let Some(win) = cands.first().copied() else {
            self.narrow_to_day(ctx.law);
            return Err(refuse(
                Run::NoRule,
                format!("no rule applies to {figure} on {law_text}"),
            ));
        };
        let rule = version_of(def, win)?;
        self.trace_won(m, node, rule);
        self.rule_entries(m, def, rule, &missing_true, win)?;
        Ok(Ok(win))
    }

    /// Under a trace, rule `at`'s state on the def cell's node `node`: beaten, by the rules
    /// among `applicable` that beat it (refcore's `eval_rules`, its states). L §5.18.
    fn trace_beaten(
        &mut self,
        def: &DefInfo,
        node: Option<usize>,
        at: InForce,
        applicable: &[InForce],
    ) {
        if node.is_some() {
            self.trace_state(node, label_of(def, at), beaten_state(def, applicable, at));
        }
    }

    /// Under a trace, the state the `when` of the rule labelled `label` gives it on the def
    /// cell's node `node`, `tested` its value: `unknown` for a hole, `not applicable` for
    /// false, none yet for true; and the group the `when` read (refcore's `eval_rules`).
    /// L §5.18.
    fn trace_tested(
        &mut self,
        node: Option<usize>,
        (label, group): (&str, Option<usize>),
        tested: &Value,
    ) {
        if node.is_none() {
            return;
        }
        if let Value::Hole(_) = tested {
            self.trace_state(node, label, RuleState::Unknown);
        } else if *tested == Value::Bool(false) {
            self.trace_state(node, label, RuleState::NotApplicable);
        }
        self.trace_groups(node, label, (group, None));
    }

    /// Under a trace, the candidates `cands` of the def cell's node `node` are known: each
    /// rule of `applicable` that isn't one is beaten, and the rules show (refcore's
    /// `eval_rules`, where it sets `rule_states`). L §5.18.
    fn trace_candidates(
        &mut self,
        def: &DefInfo,
        node: Option<usize>,
        applicable: &[InForce],
        cands: &[InForce],
    ) {
        if node.is_none() {
            return;
        }
        for at in applicable.iter().filter(|at| !cands.contains(at)) {
            self.trace_beaten(def, node, *at, applicable);
        }
        self.trace_shown(node);
    }

    /// Under a trace, rule `rule` won on the def cell's node `node`, with the version that
    /// states it and its source (refcore's `explain_node`). L §5.18, E §10.
    fn trace_won(&mut self, m: &Reality, node: Option<usize>, rule: &RuleVer) {
        if node.is_none() {
            return;
        }
        match won_state(m, rule) {
            Ok(state) => self.trace_state(node, &rule.label, state),
            Err(stop) => self.trace_kept(stop),
        }
    }

    /// The register entries of the rule that wins: its versions' `assumed`, and `missing`, with
    /// the version it is cited by, for a rule whose `when` read a `missing(…)` that held (L
    /// §8.2, §5.11).
    fn rule_entries(
        &mut self,
        m: &Reality,
        def: &DefInfo,
        rule: &RuleVer,
        missing_held: &[InForce],
        win: InForce,
    ) -> Result<(), Stop> {
        for version in [&rule.v, &rule.version].into_iter().flatten() {
            let info = m
                .versions
                .get(version)
                .ok_or_else(|| invariant("a rule names a version load didn't build"))?;
            if let Some(reason) = &info.assumed {
                self.note(
                    "assumed",
                    reason.clone(),
                    format!("{}.{}", def.id, rule.label),
                )?;
            }
        }
        if missing_held.contains(&win)
            && let Some(v) = cited(rule)
        {
            self.note("missing", v.clone(), String::new())?;
        }
        Ok(())
    }

    /// The `given` row that governs the def at its keys, as a value with its `given` entry
    /// (L §5.11 step 1); under a trace, the row and a `given` line on the def cell's node
    /// `node` (E §10).
    fn given(
        &mut self,
        m: &Reality,
        def: &DefInfo,
        keys: &Keys,
        ctx: Ctx,
        node: Option<usize>,
    ) -> Result<Option<Value>, Stop> {
        if def.givens.is_empty() {
            return Ok(None);
        }
        self.read(Read::Givens(def.symbol, keys.tuple()));
        if let Some(day) = ctx.law {
            let class = rows_class(m, &def.givens, (ctx.cut, ctx.world), day)?;
            self.narrow(ctx.law, class);
        }
        let clocks = self.clocks(ctx, &def.id)?;
        let binds: (&[BindInfo], &[KeyVal]) = (&def.binds, keys);
        let givens = &def.givens;
        let cands = candidates(m, givens, binds, Test::At(ctx.law), clocks)?;
        let cands = worded(m, givens, cands, clocks)?;
        let Some(at) = choose(m, givens, &def.binds, &cands, (ctx.cut, ctx.world), &def.id)? else {
            return Ok(None);
        };
        let row = givens
            .get(at)
            .ok_or_else(|| invariant("the read rule took a given the def lacks"))?;
        let figure = origin(&def.id, keys);
        self.note_version(&row.version);
        self.note_row(&row.sid, &row.version, row.locator.as_ref());
        if m.scenarios.of(&row.version).is_some() {
            self.note_listed(&row.version, &def.id);
        }
        // an assumed row, or a row of an assumed version, lists its reason as an input's row
        // does (L §8.2, §5.3; pick P24)
        if let Some(reason) = &row.assumed {
            self.note("assumed", reason.clone(), figure.clone())?;
        }
        let version = m
            .versions
            .get(&row.version)
            .ok_or_else(|| invariant("a given names a version load didn't build"))?;
        if let Some(reason) = &version.assumed {
            self.note("assumed", reason.clone(), figure.clone())?;
        }
        self.read(Read::row(def.symbol, at)?);
        let traced = self.trace_row(m, row);
        let of = ConvertFor::row(&def.unit_factor, &def.ty, &def.binds, &row.pattern);
        let value = if let crate::syntax::Value::Expr(e) = &row.value {
            // a scenario's expression row, at the def's law date (L §6.4)
            self.row_expr(m, (row, e, Some(&def.ty)), &figure, ctx)?
        } else {
            match convert_read(m, &row.value, &def.ty, &def.id, &of)? {
                Converted::Hole(text) => Value::Hole(Hole::asked(&text, &figure)),
                Converted::Value(v) => v,
            }
        };
        let shown = shown(m, &value)?;
        let keys_text = row.keys_text();
        self.note(
            "given",
            format!("{}{keys_text} = {shown} ({})", def.id, row.version),
            String::new(),
        )?;
        // a row with a start and no end, read for a law date after the ask's cut, is held
        // there, as an input's row is (L §8.2 `held`; P28)
        if let Some(day) = ctx.law
            && held(m, row, ctx.law, clocks)?
        {
            self.narrow_to_day(ctx.law);
            self.note(
                "held",
                format!(
                    "{figure} = {shown} ({}), read for {}",
                    row.version,
                    day.text()
                ),
                String::new(),
            )?;
        }
        if traced.is_some() {
            self.trace_value(traced, &Ok(value.clone()));
            let line = format!("given {}{keys_text} (version {})", def.id, row.version);
            self.trace_line(node, line);
        }
        // only a window keeps its read, a given's window named by its row and figure as an
        // input row's is (L §4.4)
        if !matches!(value, Value::Window(_)) {
            return Ok(Some(value));
        }
        let value = as_read(value, (&def.id, keys), row_cell(row));
        Ok(Some(named_window(
            value,
            (format!("row {} {figure}", row.sid), &figure),
        )))
    }
}

/// A rule in force: its label's position among the def's rules and its version's position
/// among the label's versions (L §5.11 step 2).
type InForce = (usize, usize);

/// The rules in force at the law date and cut of `clocks`, under its `wording` pin of the def
/// if one names it, in its world, in the def's order of labels (L §5.11 step 2, §4.3, §6.4).
fn in_force(m: &Reality, def: &DefInfo, clocks: Clocks) -> Result<Vec<InForce>, Stop> {
    let mut live = Vec::new();
    for (label_at, (label, versions)) in def.rules.iter().enumerate() {
        if let Some(at) = rule_in_force(m, &def.id, label, versions, clocks)? {
            live.push((label_at, at));
        }
    }
    Ok(live)
}

/// `beaten by a, b`: the rules among `applicable` that beat rule `at`, by label (refcore's
/// `eval_rules`, its states). L §5.18.
fn beaten_state(def: &DefInfo, applicable: &[InForce], at: InForce) -> RuleState {
    // the labels in their text's order, each once
    let by: std::collections::BTreeSet<&str> = applicable
        .iter()
        .filter(|o| **o != at && beats(def, **o, at))
        .map(|o| label_of(def, *o))
        .collect();
    RuleState::Beaten(by.into_iter().map(str::to_owned).collect())
}

/// The version that cites a rule: its `v`, else, for a `replace rule` line, the version that
/// holds it, to which a `v` on the line adds nothing (#268 item 32). L §5.11 step 2.
fn cited(rule: &RuleVer) -> Option<&String> {
    rule.v.as_ref().or(rule.version.as_ref())
}

/// `won`, with the version that cites the rule and its source, where one does (refcore's
/// `explain_node`, `rv.v or rv.version`). E §10.
fn won_state(m: &Reality, rule: &RuleVer) -> Result<RuleState, Stop> {
    let Some(version) = cited(rule) else {
        return Ok(RuleState::Won(None));
    };
    let cite = &m
        .versions
        .get(version)
        .ok_or_else(|| invariant("a rule names a version load didn't build"))?
        .cite;
    Ok(RuleState::Won(Some((version.clone(), cite.clone()))))
}

/// The version of a rule in force.
fn version_of(def: &DefInfo, entry: InForce) -> Result<&RuleVer, Stop> {
    def.rules
        .get(entry.0)
        .and_then(|(_, versions)| versions.get(entry.1))
        .ok_or_else(|| invariant("a rule version the def lacks"))
}

/// The label of a rule in force.
fn label_of(def: &DefInfo, entry: InForce) -> &str {
    def.rules
        .get(entry.0)
        .map_or("", |(label, _)| label.as_str())
}

/// Whether rule `a` beats rule `b` (L §5.11 `beats`).
fn beats(def: &DefInfo, a: InForce, b: InForce) -> bool {
    let target = label_of(def, b);
    let Ok(version) = version_of(def, a) else {
        return false;
    };
    version.rule.beats.iter().any(|x| x == target)
}

/// The hole of the rules among `unknown`, each a rule of unknown applicability with its
/// `when`'s hole, that could change the outcome of the choice whose candidates are `cands`,
/// one or many: one that would beat a candidate, be a candidate beside the winner, or be the
/// only rule left (refcore's `eval_rules`); none where no such rule is. L §5.11 steps 5 and 6.
fn changes_outcome(def: &DefInfo, cands: &[InForce], unknown: &[(InForce, Hole)]) -> Option<Hole> {
    let mut relevant = Vec::new();
    for (at, hole) in unknown {
        let beats_cand = cands.iter().any(|c| beats(def, *at, *c));
        let beaten_by_cand = cands.iter().any(|c| beats(def, *c, *at));
        if beats_cand || !beaten_by_cand || cands.is_empty() {
            relevant.push(Some(hole));
        }
    }
    spread(&relevant)
}

/// Whether a rule other than `x` among `rules` beats `x`.
fn beaten_by_any(def: &DefInfo, rules: &[InForce], x: InForce) -> bool {
    rules.iter().any(|o| *o != x && beats(def, *o, x))
}

/// The rules in force in the order their `when`s are tried: each once no rule still left
/// beats it, ties in the text order of their labels (refcore's `beats_order`). L §5.11 step 3.
fn beats_order(def: &DefInfo, live: &[InForce]) -> Result<Vec<InForce>, Stop> {
    let mut left: Vec<InForce> = live.to_vec();
    let mut done = Vec::with_capacity(left.len());
    while !left.is_empty() {
        let mut ready: Vec<InForce> = Vec::new();
        for x in &left {
            if !beaten_by_any(def, &left, *x) {
                ready.push(*x);
            }
        }
        if ready.is_empty() {
            return Err(refuse_load(
                Load::Cycle,
                format!("a beats cycle in {}", def.id),
            ));
        }
        ready.sort_by(|a, b| label_of(def, *a).cmp(label_of(def, *b)));
        left.retain(|x| !ready.contains(x));
        done.extend(ready);
    }
    Ok(done)
}

/// A def cell's value at its `keys`: a number whose unit names a key's variable, a figure in
/// a per-unit price's declared type `num CUR/u` or one typed like a branch read at the key,
/// is in CUR per the key's unit (L §3.2 Per-unit prices of a unit kind, Inline figures).
/// Refcore keeps `$u` (its `_flexto` and `typed`).
/// The rule's value `value` is first a whole value in the def's type ([`whole_value`]). Its own
/// function, so the def's recursive evaluation keeps its frame (R-16).
fn at_cell(
    m: &Reality,
    (def, keys): (&DefInfo, &[KeyVal]),
    value: Result<Value, Stop>,
) -> Result<Value, Stop> {
    let v = whole_value(m, &def.ty, value?)?;
    if let Value::Number(n) = v {
        return Ok(Value::Number(at_keys(n, &def.binds, keys)?));
    }
    Ok(v)
}

/// A whole value takes its target's type: a bare figure becomes the def's number type, `1`
/// in a `num %` def being 1 % (L §3.2 Inline figures; refcore's `_flexto` and `typed`).
fn whole_value(m: &Reality, ty: &Ty, v: Value) -> Result<Value, Stop> {
    let Value::Number(Number {
        q,
        class: Class::Flex,
        ..
    }) = v
    else {
        return Ok(v);
    };
    if *ty == Ty::Rate {
        return Err(refuse_load(
            Load::Unit,
            "a bare figure as a rate: a rate states its period (L §3.3)".to_owned(),
        ));
    }
    if let Some(typed_value) = super::expr::typed(m, &q, ty)? {
        return Ok(typed_value);
    }
    let class = if q.is_integer() {
        Class::Int
    } else {
        Class::Num(Unit::one(), Shown::Plain)
    };
    Ok(Value::Number(Number {
        q,
        class,
        bound: None,
    }))
}

/// A def's value in its declared type (refcore's `coerce_def`, and the static type its
/// printer `fmt_typed` reads): an int that is one, money from a bare 0, a key of its index,
/// a unitless number shown as its `num` or `num %`. L §5.11, §3.2, §2.4.
fn coerce_def(m: &Reality, def: &DefInfo, v: Value) -> Result<Value, Stop> {
    if matches!(v, Value::Hole(_) | Value::None | Value::Never) {
        return Ok(v);
    }
    match (&def.ty, v) {
        (Ty::Int | Ty::Record(_), v) => int_given(m, &def.ty, v),
        (Ty::Num(_, shown), Value::Number(n)) if matches!(n.class, Class::Int) => {
            Ok(Value::Number(Number {
                class: Class::Num(Unit::one(), *shown),
                ..n
            }))
        }
        // a declared item prints in its declared type: a `num` def built from a `num %`
        // prints plain, a `num %` def built from plain numbers with its `%` (L §2.4 Values;
        // tally 2.3.1 R4, Q2.9)
        (Ty::Num(unit, shown), Value::Number(n))
            if unit.is_one()
                && matches!(&n.class, Class::Num(u, s) if u.is_one() && s != shown) =>
        {
            Ok(Value::Number(Number {
                class: Class::Num(Unit::one(), *shown),
                ..n
            }))
        }
        (Ty::Num(..), Value::Money(money)) => {
            let q = crate::model::money_num(m, &money).map_err(num_stop)?;
            let unit = crate::model::currency_unit(m, money.currency()).map_err(num_stop)?;
            Ok(Value::Number(Number::plain(q, unit)))
        }
        (Ty::Num(..), Value::Number(n)) if n.is_money() => Ok(Value::Number(n.unmoneyed())),
        (Ty::Money(_), Value::Number(n)) if n.is_money() => Ok(Value::Number(n)),
        (Ty::Money(cur), Value::Number(n)) => {
            if n.q.is_zero() && matches!(n.class, Class::Int | Class::Flex) {
                let id = super::arith::currency_of(m, cur)?;
                return Ok(Value::Money(crate::num::Money::from_minor(0, id)));
            }
            Err(refuse_load(
                Load::Unit,
                format!("a num stored as money in {}", def.id),
            ))
        }
        (Ty::Key(ix), Value::Word(word)) => Ok(index_word(m, ix, word)),
        (Ty::Key(ix), v) => super::keys::held_key(m, ix, v),
        (_, v) => Ok(v),
    }
}

/// Key literal `word` as a key of index `ix` where `ix` holds it; else the literal as it
/// stands, which a kind's or an axis's position resolves (L §2.5).
fn index_word(m: &Reality, ix: &str, word: String) -> Value {
    let key = KeyVal::Key {
        index: ix.to_owned(),
        name: word.clone(),
    };
    if m.indexes
        .get(ix)
        .is_some_and(|index| index.pos(&key).is_some())
    {
        return Value::of_key(&key);
    }
    Value::Word(word)
}

/// Whether the context def `def`'s cell is computed in is itself read at its keys: a key bind's
/// `where`, or an `at` that is an expression. L §5.11, §4.3.
fn reads_first(def: &DefInfo) -> bool {
    matches!(def.at, Some(LawDate::Expr(_))) || def.binds.iter().any(|b| b.node.filter.is_some())
}

/// A def whose `where` or `at` reads (`reads_first`) without its keys bound.
fn unbound() -> Stop {
    invariant("a def's `where` or `at` read with its keys unbound")
}

/// A def's scope at its keys, `share` what its reads share: each key variable bound to its
/// key, with its domain (refcore's `read_def`, the env it builds). L §5.11.
fn key_env(share: &DefShare, keys: &Keys) -> Env {
    let mut env = Env::with_room(share.bindings.len());
    for (at, (binding, key)) in share.bindings.iter().zip(keys.iter()).enumerate() {
        env.push(Var {
            binding: Rc::clone(binding),
            value: Value::of_key(key),
            key: keys.bound(at),
        });
    }
    env
}

/// What key bind `bind` of a def binds. L §5.11.
fn key_binding(bind: &BindInfo) -> Rc<Binding> {
    Rc::new(Binding {
        name: bind.var.clone(),
        domain: Some(bind.domain.clone()),
        written: Some(bind.node.text.clone()),
    })
}

/// The refusal of an `at` whose value is no day (refcore's `law_value`). L §4.3.
fn bad_law_date(m: &Reality, def: &DefInfo, v: &Value) -> Result<Stop, Stop> {
    if *v == Value::None {
        return Ok(refuse(
            Run::None,
            format!("the law date of {} is none here", def.id),
        ));
    }
    if *v == Value::Never {
        return Ok(refuse(
            Run::Domain,
            format!("the law date of {} is never", def.id),
        ));
    }
    if let Value::Period(p) = v {
        return Ok(refuse_load(
            Load::LawPeriod,
            format!("at {}: a period is not a law date", p.label()),
        ));
    }
    Ok(refuse_load(
        Load::Unit,
        format!(
            "the law date of {} is {}",
            def.id,
            v.text(m).map_err(num_stop)?
        ),
    ))
}

#[cfg(test)]
mod tests {
    use crate::api::{Asks, Files, Given, Request, run};

    /// Two applicable rules no applicable rule beats, and a rule whose `when` is a hole that
    /// would beat both (`d1`), only one (`d2`), or none and is beaten by one (`d9`).
    const UNKNOWN_BEATS: &str = r#"model unknown_beats
  tally 2
  on 2026-10-25
  start 2026-01-01
  end 2027-12-31

source s "invented values"

unit PLN: currency minor 0.01

input ch: bool

input ct: bool

input va: money PLN

input vb: money PLN

input vt: money PLN

def d1: money PLN at reader
  rule a = va when ct
  rule base = vb
  rule top beats a, base = vt when ch

def d2: money PLN at reader
  rule a = va when ct
  rule base = vb
  rule mid beats base = vt when ch

def d9: money PLN at reader
  rule a beats c = va when ct
  rule b = vb
  rule c = vt when ch

ask q1: d1 law 2026-03-01
ask q2: d2 law 2026-03-01
ask q9: d9 law 2026-03-01
ask e1: explain d1 law 2026-03-01

version v
  cite s
  governs always
  known 2026-01-01
  ch = ?"does it apply?" "s"
  ct = true "s"
  va = 1 PLN "s"
  vb = 2 PLN "s"
  vt = 3 PLN "s"
"#;

    /// Defs whose rule works a key out past its index, of each kind of index that has a value to
    /// work out (#275).
    const PAST: &str = r#"model past
  tally 2
  on 2026-06-30
  start 2026-01-01
  end 2027-12-31

source s "invented values"

index ks = 1..3
index fives = int 0..10 by 5
index ls = [aa, bb, cc]
index ds = day 2026-03-01..2026-03-31
index weeks = day 2026-03-01..2026-03-29 by 7
index ms = month 2026-01..2026-03

input n: int
input d: date
input l: key ls
input fee[k in ks]: num

def int: key ks at reader
  rule law v v = n

def step: key fives at reader
  rule law v v = n

def list: key ls at reader
  rule law v v = l + 1

def day: key ds at reader
  rule law v v = d

def week: key weeks at reader
  rule law v v = d

def month_: key ms at reader
  rule law v v = month_of(d)

def new: key ks at reader
  rule law v v = 1

version v
  cite s
  governs always
  known 2026-01-01
  n = 4 "s"
  d = 2026-06-10 "s"
  l = cc "s"
  fee[1] = 10 "s"
  fee[2] = 10 "s"
  fee[3] = 10 "s"

version w
  cite s
  governs always
  known 2026-02-01
  replace rule new.law = n

ASK
"#;

    /// The first line of the ask `body` on [`PAST`].
    fn past(body: &str) -> String {
        let text = PAST.replace("ASK", &format!("ask q: {body} law 2026-06-30"));
        let given = vec![Given {
            path: "past.tally".to_owned(),
            bytes: Some(text.into_bytes()),
        }];
        let answer = run(Files::new(given), &Request::new(Asks::Every)).expect("an answer");
        answer.lines().first().cloned().expect("a line")
    }

    #[test]
    fn a_key_worked_out_past_its_index_is_refused_whoever_reads_it() {
        // L §2.1, §5.3, §8 (#275): the def, a row at it, a sum and a comparison with it, a pin
        for (body, want) in [
            ("int", "4 is outside ks"),
            ("fee[int]", "4 is outside ks"),
            ("int + n", "4 is outside ks"),
            ("int == none", "4 is outside ks"),
            ("step", "4 is outside fives"),
            ("list", "cc + 1 is outside ls"),
            ("list == none", "cc + 1 is outside ls"),
            ("day", "2026-06-10 is outside ds"),
            ("week", "2026-06-10 is outside weeks"),
            ("month_", "2026-06 is outside ms"),
            ("new", "4 is outside ks"),
            ("new with new = n", "4 is outside ks"),
            ("n with new = n", "4 is outside ks"),
        ] {
            let got = past(body);
            assert!(
                got.ends_with(&format!("refused: RUN-KEY {want}")),
                "{body}: {got}"
            );
        }
        for (body, want) in [
            ("int with n = 3", "q: 3"),
            ("step with n = 5", "q: 5"),
            ("list with l = bb", "q: cc"),
            ("day with d = 2026-03-31", "q: 2026-03-31"),
            ("month_ with d = 2026-03-31", "q: 2026-03"),
            ("new with new = n - 1", "q: 3"),
        ] {
            assert_eq!(past(body), want, "{body}");
        }
    }

    #[test]
    fn an_unknown_rule_that_could_change_a_conflict_makes_the_def_its_hole() {
        // L §5.11 step 5 (tally 2.3.1, N256.3, l.1140): `top` and `mid` would each beat a
        // candidate, so d1 and d2 are their hole; `c`, beaten by the candidate `a` and
        // beating none, changes nothing, so d9 is refused
        let given = vec![Given {
            path: "unknown_beats.tally".to_owned(),
            bytes: Some(UNKNOWN_BEATS.as_bytes().to_vec()),
        }];
        let request = Request::new(Asks::Every);
        let answer = run(Files::new(given), &request).expect("an answer");
        let values: Vec<&str> = answer
            .lines()
            .iter()
            .filter(|line| line.starts_with('q'))
            .map(String::as_str)
            .collect();
        assert_eq!(
            values,
            [
                "q1: ?\"does it apply?\" (ch)",
                "q2: ?\"does it apply?\" (ch)",
                "q9: refused: RUN-CONFLICT rules a and b both win for d9 on 2026-03-01"
            ],
            "the hole where the unknown rule could change the outcome"
        );
    }

    #[test]
    fn explaining_a_step_5_hole_lists_every_candidate() {
        // L §5.18 l.1616: explain prints the def's rules, each with its state; d1's hole
        // has two candidates, a and base, and both show
        let given = vec![Given {
            path: "unknown_beats.tally".to_owned(),
            bytes: Some(UNKNOWN_BEATS.as_bytes().to_vec()),
        }];
        let request = Request::new(Asks::Named(vec!["e1".to_owned()]));
        let answer = run(Files::new(given), &request).expect("an answer");
        let states: Vec<&str> = answer
            .lines()
            .iter()
            .map(|line| line.trim_start())
            .filter(|line| line.starts_with("rule "))
            .collect();
        assert_eq!(
            states,
            [
                "rule a: candidate",
                "rule base: candidate",
                "rule top: unknown"
            ],
            "every candidate with its state"
        );
    }
}
