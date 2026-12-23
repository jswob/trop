//! The outermost reads: a read whose chain of def cells passes the counted depth is replayed once the work stack has computed the cells it waited on.
//! Spec: E §3.2 (evaluation is demand-driven; a recurrence needs no deep stack); L §5.11 (a
//! chain that returns to a cell still being evaluated is refused at that key, `RUN-CYCLE`).
//! Twin: engine/tools/refcore/evaluate.py (`def_cell`); refcore recurses on a 512 MB thread
//! (cli.py `big_stack`), where the engine counts its depth and keeps a work stack (BUILDER §4).
//! Invariants: the depth is counted, never measured (R-16); a cell on the work stack is
//! computed with the cells that unwound above it still in progress, so a cycle through it
//! meets the `RUN-CYCLE` plain recursion meets; every task the replay finishes adds its cell
//! to the memo, so the replay ends; a read inside another read never replays, the outermost
//! does, and ends with no cell in progress; a task is computed inside what was in progress when
//! it was demanded, the walks included, so a chain gives one answer at any length.

use super::aggregate::{Brings, Kept, Member};
use super::keys::Given;
use super::memo::CellId;
use super::pins::Pinning;
use super::register::Collected;
use super::state::{Ctx, Engine, Env, invariant};
use crate::base::{Code, Refusal};
use crate::book::Ledger;
use crate::hole::Hole;
use crate::model::{DefInfo, KeyVal, Reality, Value};
use crate::syntax::{Bind, Expr, Pin, Residuals, Stop};

/// One value of an ask's line: a value, or the run-time refusal it met, which the line prints
/// in its place (refcore's `one`). L §5.18.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Item {
    /// A value, a hole included.
    Value(Value),
    /// A refusal of L §8.4.
    Refused(Refusal),
}

/// What a read found when it began: the collectors open, and whether it is the outermost
/// read. A replay sets the collectors back before the read starts again.
struct Mark {
    /// The collectors open.
    collectors: usize,
    /// Begun with no def cell open, none in progress and no task waiting: it replays when it
    /// unwinds past the counted depth; an inner read unwinds on (R-16).
    outermost: bool,
    /// Under a trace, the node open and its children then: a replay starts them again
    /// (E §10).
    trace: Option<(usize, usize)>,
}

impl Engine {
    /// The value of expression `e` read from outside the evaluator, as an ask's line reads it:
    /// a chain of def cells past the counted depth is computed from the work stack, then the
    /// read starts again, its earlier cells now in the memo. E §3.2.
    ///
    /// # Errors
    ///
    /// The refusals of L §8.4 the expression meets; `NotBuilt` for a node S doesn't build.
    pub fn value(&mut self, m: &Reality, e: &Expr, env: &Env, ctx: Ctx) -> Result<Value, Stop> {
        let mark = self.mark();
        loop {
            match self.ev(m, e, env, ctx) {
                Err(Stop::Deep) if mark.outermost => self.replay(m, &mark)?,
                result => {
                    self.read_ended(&mark);
                    return result;
                }
            }
        }
    }

    /// A read of def `def` at keys already made keys, from outside the evaluator: as
    /// [`Engine::value`], for one cell. L §5.11, E §3.2.
    ///
    /// # Errors
    ///
    /// The refusals of the def's evaluation.
    pub fn read_def(
        &mut self,
        m: &Reality,
        def: &DefInfo,
        keys: &[KeyVal],
        ctx: Ctx,
    ) -> Result<Value, Stop> {
        let keys = self.ids.keys(m, &def.binds, keys.to_vec())?;
        let mark = self.mark();
        loop {
            match self.read_def_at(m, def, &keys, ctx) {
                Err(Stop::Deep) if mark.outermost => self.replay(m, &mark)?,
                result => {
                    self.read_ended(&mark);
                    return result;
                }
            }
        }
    }

    /// A key as written, read from outside the evaluator: as [`Engine::value`], for a key
    /// (L §2.5).
    ///
    /// # Errors
    ///
    /// The refusals the key's expression meets.
    pub(crate) fn key_given(
        &mut self,
        m: &Reality,
        e: &Expr,
        env: &Env,
        ctx: Ctx,
    ) -> Result<Given, Stop> {
        let mark = self.mark();
        loop {
            match self.given_key(m, e, env, ctx) {
                Err(Stop::Deep) if mark.outermost => self.replay(m, &mark)?,
                result => {
                    self.read_ended(&mark);
                    return result;
                }
            }
        }
    }

    /// The context inside an ask's `with` pins, read in scope `env` from outside the evaluator:
    /// as [`Engine::value`], for the pins' dates, keys and values; or the hole of a pin whose
    /// key or date is one (L §5.11, §5.18).
    ///
    /// # Errors
    ///
    /// The refusals the pins meet; `NotBuilt` for a pin form not built yet.
    pub fn with_pins(
        &mut self,
        m: &Reality,
        pins: &[Pin],
        env: &Env,
        ctx: Ctx,
    ) -> Result<Result<Ctx, Hole>, Stop> {
        let mark = self.mark();
        loop {
            match self.pinned(m, pins, env, ctx, Pinning::Ask) {
                Err(Stop::Deep) if mark.outermost => self.replay(m, &mark)?,
                result => {
                    self.read_ended(&mark);
                    return result;
                }
            }
        }
    }

    /// The binding tuples of an ask's `for`, or of a diff's own binding inside a tuple's scope
    /// `env`, read from outside the evaluator: each tuple's scope with the hole of a `where`
    /// that is one and the registers of the movements it binds, kept for its own line; or the
    /// hole of the first domain that is one (refcore's `members` with `regs`, as `_answer_in`
    /// reads it). L §5.18, §5.11, §8.2.
    ///
    /// # Errors
    ///
    /// The refusals the domains and `where`s meet.
    pub fn tuples(
        &mut self,
        m: &Reality,
        binds: &[Bind],
        (env, ctx): (&Env, Ctx),
    ) -> Result<Result<Vec<Member>, Hole>, Stop> {
        let mark = self.mark();
        loop {
            match self.members(m, binds, env, ctx, Brings::ToTuple) {
                Err(Stop::Deep) if mark.outermost => self.replay(m, &mark)?,
                result => {
                    self.read_ended(&mark);
                    return result;
                }
            }
        }
    }

    /// The binding tuples as [`Engine::tuples`] gives them, with what their domains and
    /// `where`s read: a domain that is a hole is a `diff`'s line, compared by it. L §5.18.
    ///
    /// # Errors
    ///
    /// As [`Engine::tuples`].
    pub(crate) fn tuples_read(
        &mut self,
        m: &Reality,
        binds: &[Bind],
        (env, ctx): (&Env, Ctx),
    ) -> Result<(Result<Vec<Member>, Hole>, Collected), Stop> {
        self.push();
        let tuples = self.tuples(m, binds, (env, ctx));
        let met = self.pop_alone();
        Ok((tuples?, met))
    }

    /// Whether binding `bind`'s `where` keeps the tuple of scope `env`, read from outside the
    /// evaluator: as [`Engine::value`], for an ask's `where` read in its tuple's own world.
    /// L §5.18, §5.11.
    ///
    /// # Errors
    ///
    /// The refusals the `where` meets.
    pub(crate) fn where_holds(
        &mut self,
        m: &Reality,
        bind: &Bind,
        env: &Env,
        ctx: Ctx,
    ) -> Result<Kept, Stop> {
        let mark = self.mark();
        loop {
            match self.where_keeps(m, bind, env, ctx) {
                Err(Stop::Deep) if mark.outermost => self.replay(m, &mark)?,
                result => {
                    self.read_ended(&mark);
                    return result;
                }
            }
        }
    }

    /// A `residuals` ask's ledger in scope `env`, read from outside the evaluator: as
    /// [`Engine::value`], for its place, its span and the ledger's lines (refcore's
    /// `answer_residuals`, its reads). E §6.3, §3.2.
    ///
    /// # Errors
    ///
    /// The refusals reading them meets; `NotBuilt` past what S builds.
    pub fn residuals(
        &mut self,
        m: &Reality,
        r: &Residuals,
        (env, ctx): (&Env, Ctx),
    ) -> Result<Ledger, Stop> {
        let mark = self.mark();
        loop {
            match self.ledger_of(m, r, (env, ctx)) {
                Err(Stop::Deep) if mark.outermost => self.replay(m, &mark)?,
                result => {
                    self.read_ended(&mark);
                    return result;
                }
            }
        }
    }

    /// An ask line's values in scope `env`, each read from outside the evaluator, with the
    /// register entries the line met; a run-time refusal stands as its value (refcore's
    /// `evaluate` and `one`). L §5.18, §8.2.
    ///
    /// # Errors
    ///
    /// A load refusal met at run, which refuses the run; `NotBuilt` for a node S doesn't build.
    pub fn line(
        &mut self,
        m: &Reality,
        exprs: &[Expr],
        env: &Env,
        ctx: Ctx,
    ) -> Result<(Vec<Item>, Collected), Stop> {
        self.push();
        let mut items = Vec::with_capacity(exprs.len());
        let mut stopped = None;
        for e in exprs {
            match self.value(m, e, env, ctx) {
                Ok(v) => items.push(Item::Value(v)),
                Err(Stop::Refused(r)) if !matches!(r.code(), Code::Load(_)) => {
                    items.push(Item::Refused(r));
                }
                Err(stop) => {
                    stopped = Some(stop);
                    break;
                }
            }
        }
        let met = self.pop_alone();
        match stopped {
            Some(stop) => Err(stop),
            None => Ok((items, met)),
        }
    }

    /// Ends a read: the outermost lets go of the layers its unwinding kept, which its replay
    /// and its read again needed (R-16, P §3.5).
    fn read_ended(&mut self, mark: &Mark) {
        if mark.outermost {
            self.release_kept();
        }
    }

    /// What the read finds as it begins.
    fn mark(&self) -> Mark {
        Mark {
            collectors: self.stack.len(),
            outermost: self.outermost(),
            trace: self.trace_mark(),
        }
    }

    /// Whether a read begun now is the outermost: no def cell open, none in progress and no
    /// task waiting (R-16).
    fn outermost(&self) -> bool {
        self.depth == 0 && self.active.is_empty() && self.work.is_empty()
    }

    /// Keeps cell `key`, which unwound past the counted depth, in progress under the task
    /// that its read waits on (R-16).
    pub(super) fn suspend(&mut self, key: CellId) -> Result<(), Stop> {
        let task = self
            .work
            .last_mut()
            .ok_or_else(|| invariant("a cell unwound with no task on the work stack"))?;
        task.unwound.push(key);
        Ok(())
    }

    /// The replay of an outermost read; one that fails ends the read, which lets go of the
    /// layers its unwinding kept (R-16, P §3.5).
    fn replay(&mut self, m: &Reality, mark: &Mark) -> Result<(), Stop> {
        // under a trace, the read's children start again, and what the work stack computes
        // hangs apart until the read references it (E §10)
        self.trace_apart();
        let replayed = self.replay_tasks(m, mark);
        self.trace_join();
        self.trace_restart(mark.trace);
        if replayed.is_err() {
            self.read_ended(mark);
        }
        replayed
    }

    /// Computes the cells on the work stack, the latest first, each from depth 0 while the
    /// cells that unwound above it stay in progress; a task that unwinds again waits for the
    /// one it pushed. A task done, the cells that waited on it leave progress, to be read
    /// again by the read below it (R-16, BUILDER §4).
    fn replay_tasks(&mut self, m: &Reality, mark: &Mark) -> Result<(), Stop> {
        if self.work.is_empty() {
            return Err(invariant("a read unwound with no cell on the work stack"));
        }
        while let Some(task) = self.work.last() {
            let (id, keys, ctx) = (task.def.clone(), task.keys.clone(), task.ctx);
            let inside = task.inside.clone();
            let def = m
                .defs
                .get(&id)
                .ok_or_else(|| invariant("a task of a def load didn't build"))?;
            let waiting = self.work.len();
            self.depth = 0;
            self.push();
            // the task's own timeline, whatever scope it unwound through (E §3.3), and what was
            // in progress in it, as plain recursion finds it: a walk cut short is being walked
            // still, so a read of it from inside reads it as it stands, and a circle is only a
            // chain that comes back to itself, however long (E §4.3 Nesting; L §5.11)
            let outside = self.go_inside(inside);
            let result = self.def_cell(m, def, &keys, ctx);
            self.come_back(outside)?;
            self.stack.truncate(mark.collectors);
            if result == Err(Stop::Deep) {
                if self.work.len() <= waiting {
                    return Err(invariant("a task unwound with no cell on the work stack"));
                }
                continue;
            }
            let kept = self.cell_key(def.symbol, &keys, ctx)?;
            if self.cells.get(kept, ctx.law).is_none() {
                return Err(invariant("a task finished with no cell in the memo"));
            }
            let done = self
                .work
                .pop()
                .ok_or_else(|| invariant("a task left the work stack twice"))?;
            for key in &done.unwound {
                self.active.remove(key);
            }
        }
        if !self.active.is_empty() {
            return Err(invariant("a cell left in progress after the replay"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::api::{Asks, Files, Given, Request, run};

    /// A chain of `LINKS` cells, read by a decision, whose last reads the walk it runs in; one
    /// whose last reads the first; and one whose last is a projection in which another decision
    /// projects the first again.
    const CHAINS: &str = r#"model chains
  tally 2
  on 2027-02-12
  start 2027-01-01
  end 2027-12-31

source s "invented"

unit PLN: currency minor 0.01

index ns = int 0..3000

input read: date

input soon: date

input paid: date

input last: date

input top: int

input fee: money PLN

place acct: accounts PLN lives 2027-01-01..

place shop: accounts PLN lives 2027-01-01..

place side: accounts PLN lives 2027-01-01..

place purse: accounts PLN lives 2027-01-01..

def chain[i in ns]: money PLN
  rule zero = gap(acct, read) when i == 0
  rule more = chain[i - 1] when i > 0

def ring[i in ns]: money PLN
  rule zero = ring[top] when i == 0
  rule more = ring[i - 1] when i > 0

def ahead[i in ns]: money PLN
  rule zero = bal(side, last) from soon when i == 0
  rule more = ahead[i - 1] when i > 0

move pay: transfers
  on paid
  reads acct
  leg cash from acct to shop amount min(bal(acct), chain[top])

move one: transfers
  on paid
  reads purse, side
  leg cash from purse to side amount min(bal(purse), ahead[top] + fee)

move two: transfers
  on last
  reads purse, side
  leg cash from purse to side amount min(bal(purse), (bal(side, last) from soon) + fee)

ask paid_in: bal(shop, last)

ask both: gap(acct, read), pay.cash.amount

ask round: ring[top]

ask aside: bal(side, last)

version v
  cite s
  governs always
  known 2027-01-01
  read = 2027-02-10
  soon = 2027-02-12
  paid = 2027-04-10
  last = 2027-08-10
  top = LINKS
  fee = 1.00 PLN
  opening[acct] = 500.00 PLN at 2027-01-01 start
  opening[shop] = 0.00 PLN at 2027-01-01 start
  opening[side] = 0.00 PLN at 2027-01-01 start
  opening[purse] = 500.00 PLN at 2027-01-01 start

version w
  cite s
  governs always
  known 2027-02-10
  anchor acct
  stated[acct] = 510.00 PLN at 2027-02-10 end
"#;

    /// The first line of ask `name` over a chain of `links`, its length written `LINKS` again.
    fn answer(name: &str, links: &str) -> String {
        let given = vec![Given {
            path: "chains.tally".to_owned(),
            bytes: Some(CHAINS.replace("LINKS", links).into_bytes()),
        }];
        let request = Request::new(Asks::Named(vec![name.to_owned()]));
        let answer = run(Files::new(given), &request).expect("an answer");
        let line = answer.lines().first().cloned().expect("a line");
        line.replace(&format!("[{links}]"), "[LINKS]")
    }

    #[test]
    fn a_chain_gives_one_answer_at_any_length() {
        // E §3.2, §4.3 Nesting; L §5.11: a walk cut short past the counted depth (R-16) is being
        // walked still for what is computed inside it, so a circle is a chain that comes back to
        // itself and nothing else, of 5 links or of 320
        for links in ["5", "31", "32", "33", "40", "320"] {
            assert_eq!(
                answer("paid_in", links),
                "paid_in: 10.00 PLN",
                "{links} links"
            );
            assert_eq!(
                answer("both", links),
                "both: (10.00 PLN, 10.00 PLN)",
                "{links} links"
            );
            assert_eq!(
                answer("round", links),
                "round: refused: RUN-CYCLE ring[LINKS] reads itself through a computed key",
                "{links} links"
            );
            assert_eq!(
                answer("aside", links),
                answer("aside", "5"),
                "{links} links"
            );
        }
        let circle = "refused: RUN-CYCLE one reads itself through a projection";
        assert_eq!(answer("aside", "5"), format!("aside: {circle}"), "a circle");
    }
}
