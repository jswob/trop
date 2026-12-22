//! Load's reads of a def's distribution with no `to u`: refused only where the def's own rules are all that can give the distribution there.
//! Spec: L §5.16 (`to u` where a function is transcendental; a pin that changes a
//! distribution), §5.11 (`as if`), §5.18 (an ask is judged in the worlds its line is evaluated
//! in), §6.4 (a scenario's `replace rule`), §8.4 (`LOAD-TO`, and the run's `RUN-DOMAIN … needs
//! to u`); #268 item 17, by the M6 run's pick P30.
//! Twin: none: refcore meets each of these reads at run.
//! Invariants: a read is judged once every item is typed and the random cone is checked, so a
//! query with no closed form is refused as such first; a read that some pin, `as if` or
//! scenario may reach is left to the run, never refused here; the search is a loop over an
//! explicit stack (R-16).

use super::check::{Scope, Stands};
use super::joint::owner_of;
use super::types::refused;
use crate::base::Load;
use crate::model::{Node, NodeKind, Reality};
use crate::syntax::{Ask, AskBody, Pin, PinForm, Stop};
use std::collections::BTreeSet;

/// What some pins replace: distributions, samples, and the rules a scenario replaces.
#[derive(Debug, Clone, Default)]
struct Replaced {
    /// The items pinned.
    items: BTreeSet<String>,
    /// The random facts whose sample is pinned: a query of one has no closed form (L §5.16).
    samples: BTreeSet<String>,
    /// The worlds named.
    worlds: BTreeSet<String>,
}

impl Replaced {
    /// What the pins `pins` replace.
    fn by(pins: &[Pin]) -> Replaced {
        let mut out = Replaced::default();
        for pin in pins {
            match &pin.form {
                PinForm::Set { target, sample, .. } => {
                    let set = if *sample {
                        &mut out.samples
                    } else {
                        &mut out.items
                    };
                    set.insert(target.id.clone());
                }
                PinForm::Scenario(world) => {
                    out.worlds.insert(world.clone());
                }
                PinForm::Law(_) | PinForm::Known(_) | PinForm::Wording(..) => {}
            }
        }
        out
    }

    /// What ask `ask`'s line is evaluated under: its `with` pins, its `in`, a diff's worlds.
    /// L §5.18, §6.4.
    fn by_ask(ask: &Ask) -> Replaced {
        let mut out = Replaced::by(&ask.pins);
        out.worlds.extend(ask.world.iter().cloned());
        if let AskBody::Diff(diff) = &ask.body {
            out.worlds
                .extend([diff.world.clone(), diff.against.clone()]);
        }
        out
    }

    /// Whether the distribution `read` takes is replaced.
    fn replaces(&self, m: &Reality, read: &Stepless) -> bool {
        self.items.contains(&read.def)
            || (read.is_query && self.samples.contains(&read.def))
            || self.worlds.iter().any(|w| replaced_in(m, w, &read.def))
    }
}

/// Whether scenario `world`, or one it is over, replaces a rule of def `def`. L §6.4.
fn replaced_in(m: &Reality, world: &str, def: &str) -> bool {
    m.replaced.get(world).is_some_and(|defs| defs.contains(def))
}

/// An `as if` typed: what its pins replace, and what its value reads.
#[derive(Debug, Clone)]
struct Block {
    /// What its pins replace.
    replaced: Replaced,
    /// The items its value reads.
    reads: BTreeSet<Node>,
    /// Whether its value reads the walk, which every movement's reads reach.
    walks: bool,
}

/// Where an expression stands, for a refusal at it, and the `as if`s it is written in.
#[derive(Debug, Clone)]
pub(super) struct Written {
    /// The item that holds it.
    pub(super) item: Node,
    /// Where it stands.
    pub(super) stands: Stands,
    /// The file and line it is written on.
    pub(super) at: (String, u32),
    /// The `as if`s around it, by their numbers.
    pub(super) inside: Vec<usize>,
}

/// A `share`, `cdf`, `pdf` or `pmf` with no `to u` of a def whose rules all name a family
/// that needs one. L §5.16.
#[derive(Debug, Clone)]
pub(super) struct Stepless {
    /// The function's word.
    pub(super) word: &'static str,
    /// The def.
    pub(super) def: String,
    /// Whether it is a query, whose random fact a sample pin fixes.
    pub(super) is_query: bool,
    /// Where it is written.
    pub(super) written: Written,
}

/// The `as if`s typed so far and those open, and the reads to judge.
#[derive(Debug, Clone, Default)]
pub(super) struct UnderPins {
    /// Every `as if`, in the order typed.
    blocks: Vec<Block>,
    /// Those around the expression being typed, outermost first.
    open: Vec<usize>,
    /// The `cdf`, `pdf` and `pmf` reads to judge.
    pub(super) reads: Vec<Stepless>,
}

impl UnderPins {
    /// Opens an `as if` of `pins`: what is typed until it closes is its value's.
    pub(super) fn open(&mut self, pins: &[Pin]) {
        self.open.push(self.blocks.len());
        self.blocks.push(Block {
            replaced: Replaced::by(pins),
            reads: BTreeSet::new(),
            walks: false,
        });
    }

    /// Closes the `as if` opened last.
    pub(super) fn close(&mut self) {
        self.open.pop();
    }

    /// A read of `target`, in every `as if` open.
    pub(super) fn read(&mut self, target: &Node) {
        for at in &self.open {
            if let Some(block) = self.blocks.get_mut(*at) {
                block.reads.insert(target.clone());
            }
        }
    }

    /// A read of the walk, in every `as if` open.
    pub(super) fn walk(&mut self) {
        for at in &self.open {
            if let Some(block) = self.blocks.get_mut(*at) {
                block.walks = true;
            }
        }
    }

    /// Where an expression typed now in `scope` is written.
    pub(super) fn written(&self, scope: &Scope) -> Written {
        Written {
            item: scope.item.clone(),
            stands: scope.stands,
            at: scope.file_line(),
            inside: self.open.clone(),
        }
    }
}

/// `LOAD-TO` for the first read of `under`'s, then of `queries`, whose def's own rules are all
/// that can give its distribution: no `as if` around it, no pin or world of its ask, none of
/// an ask or an `as if` that reaches the item it stands in, and not the scenario loaded. Any
/// other is the run's to check. L §5.16, §5.18, §8.4; pick P30.
///
/// # Errors
///
/// `LOAD-TO <function> needs to u`, at the read's line.
pub(super) fn check_stepless(
    m: &Reality,
    under: &UnderPins,
    queries: &[Stepless],
) -> Result<(), Stop> {
    for read in under.reads.iter().chain(queries) {
        if may_be_replaced(m, under, read) {
            continue;
        }
        let at = &read.written;
        let scope = Scope::new(at.item.clone(), at.stands, &at.at.0, at.at.1);
        let message = format!("{} needs to u", read.word);
        return Err(scope.place(refused(Load::To, message)));
    }
    Ok(())
}

/// Whether a pin, an `as if` or a scenario that `read` is evaluated under replaces its def's
/// distribution. L §5.16, §5.18, §6.4.
fn may_be_replaced(m: &Reality, under: &UnderPins, read: &Stepless) -> bool {
    let own = m.scenarios.own();
    if own.is_some_and(|world| replaced_in(m, world, &read.def)) {
        return true;
    }
    let around = read.written.inside.iter();
    if around
        .filter_map(|at| under.blocks.get(*at))
        .any(|block| block.replaced.replaces(m, read))
    {
        return true;
    }
    let item = &read.written.item;
    let mut asks = m
        .asks
        .iter()
        .filter(|ask| Replaced::by_ask(ask).replaces(m, read))
        .map(|ask| Node::new(NodeKind::Ask, &ask.id));
    if item.kind == NodeKind::Ask {
        return asks.any(|ask| ask == *item);
    }
    // evaluated too where this load doesn't see: by an ask of a scenario's file, or, for a
    // scenario's own load, one that names another world (the base's load, which holds the item
    // too, has judged it); by a joint model's member's own asks, answered in its load alone
    // (L §6.1, §6.4)
    let member = !owner_of(&item.id).is_empty();
    if own.is_some() || member || m.outside.contains(&read.def) {
        return true;
    }
    let blocks: Vec<&Block> = under
        .blocks
        .iter()
        .filter(|block| block.replaced.replaces(m, read))
        .collect();
    let mut starts: Vec<Node> = asks.collect();
    starts.extend(blocks.iter().flat_map(|block| block.reads.iter().cloned()));
    blocks.iter().any(|block| block.walks) || reaches(m, starts, item)
}

/// Whether evaluating `starts` may evaluate `item`: through what each reads, and through the
/// walk, which reads what every movement does. E §3.1 step 5.
fn reaches(m: &Reality, starts: Vec<Node>, item: &Node) -> bool {
    let mut seen = BTreeSet::new();
    let mut stack = starts;
    while let Some(x) = stack.pop() {
        if x == *item || m.graph.marks.get(&x).is_some_and(|marks| !marks.is_empty()) {
            return true;
        }
        if !seen.insert(x.clone()) {
            continue;
        }
        // a move's instances are dated by one node and booked by the other
        if x.kind == NodeKind::Move {
            stack.push(Node::new(NodeKind::MoveOn, &x.id));
        } else if x.kind == NodeKind::MoveOn {
            stack.push(Node::new(NodeKind::Move, &x.id));
        }
        if let Some(reads) = m.graph.edges.get(&x) {
            stack.extend(reads.keys().cloned());
        }
        if let Some(reads) = m.graph.rand_edges.get(&x) {
            stack.extend(reads.keys().cloned());
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use crate::api::{Pin, Source};
    use crate::base::Refusal;
    use crate::load::{Loaded, load_run, split_files};
    use crate::syntax::Stop;
    use std::collections::BTreeMap;

    /// A def whose rule needs `to u`, one beside it, and a fact that needs none.
    const MODEL: &str = r#"model m
  tally 2
  on 2026-06-30
  start 2026-01-01
  end 2027-12-31

source s "invented"

input h: num
input n: num
input alt: dist

def odds: dist = normal(h, h) to 1e-3 at reader
def other: dist = normal(h, h) to 1e-3 at reader
"#;

    const ROWS: &str = r#"
version v
  cite s
  governs always
  known 2026-01-01
  h = 0.5 "s"
  n = 3 "s"
  alt = binomial(3, 0.5) "s"
"#;

    const PLAIN: &str = "LOAD-TO cdf needs to u";

    /// A scenario over `over` whose version holds `row`, with `lines` after it.
    fn scenario(id: &str, over: &str, row: &str, lines: &str) -> (String, String) {
        let text = format!(
            "scenario {id} over {over}\n  tally 2\n  from 2026-03-01\n\nversion ver_{id}\n  cite s\n  governs 2026-03-01..\n  known 2026-03-01\n{row}\n\n{lines}\n"
        );
        (format!("{id}.tally"), text)
    }

    /// `text` with a law date on each ask: a scenario's rows are law-dated, so what reads them
    /// is `at reader`.
    fn dated(text: &str) -> String {
        let mut out = String::new();
        for line in text.lines() {
            out.push_str(line);
            if line.starts_with("ask ") {
                out.push_str(" law 2026-06-30");
            }
            out.push('\n');
        }
        out
    }

    /// What loading the model with `lines` and the scenarios says: `loads`, or its refusal
    /// or the first scenario's, without its line.
    fn outcome(lines: &str, scenarios: &[(String, String)]) -> String {
        let base = format!("{MODEL}{lines}\n{ROWS}");
        let mut sources = vec![Source {
            path: "m.tally".to_owned(),
            text: if scenarios.is_empty() {
                base.replace(" at reader", "")
            } else {
                dated(&base)
            },
        }];
        sources.extend(scenarios.iter().map(|(path, text)| Source {
            path: path.clone(),
            text: dated(text),
        }));
        let said = |refusal: &Refusal| {
            let whole = refusal.text();
            whole
                .split(" (")
                .next()
                .map_or(whole.clone(), str::to_owned)
        };
        let split = split_files(sources).expect("files");
        let how = crate::eval::How::FENCES;
        match load_run(&split, &BTreeMap::new(), Pin::Canonical, how) {
            Err(Stop::Refused(refusal)) => said(&refusal),
            Ok(Loaded::Worlds(worlds)) => worlds
                .refused
                .iter()
                .next()
                .map_or("loads".to_owned(), |(id, why)| {
                    format!("{id}: {}", said(why))
                }),
            Ok(Loaded::One(_)) => "loads".to_owned(),
            Err(other) => format!("{other:?}"),
        }
    }

    fn all(cases: &[(&str, &str)]) {
        for (lines, want) in cases {
            assert_eq!(outcome(lines, &[]), *want, "{lines}");
        }
    }

    #[test]
    fn a_pin_on_the_def_itself_leaves_the_step_to_the_run() {
        // L §5.16, pick P30: only where the def's own rules are all that can give it
        all(&[
            ("ask q: cdf(odds, h)", PLAIN),
            ("ask q: share(odds > h)", "LOAD-TO share needs to u"),
            ("ask q: pdf(odds, h) orient lower", "LOAD-TO pdf needs to u"),
            ("ask q: cdf(odds, h) with odds = alt", "loads"),
            ("ask q: share(odds > h) with odds = alt", "loads"),
            ("ask q: cdf(odds, h) as if {odds = alt}", "loads"),
            ("ask q: share(odds > h) as if {odds = alt}", "loads"),
            // stated a normal again: the run's to say
            (
                "ask q: cdf(odds, h) as if {odds = normal(n, h) to 1e-3}",
                "loads",
            ),
            // a pin of another def, of a parameter, of the law date
            ("ask q: cdf(odds, h) with other = alt", PLAIN),
            ("ask q: cdf(odds, h) as if {other = alt}", PLAIN),
            ("ask q: cdf(odds, h) as if {h = n}", PLAIN),
            ("ask q: cdf(odds, h) as if {law 2026-02-01}", PLAIN),
            // a sample pin leaves the distribution, and leaves a query no closed form
            ("ask q: cdf(odds, h) with sample odds = h", PLAIN),
            ("ask q: share(odds > h) with sample odds = h", "loads"),
        ]);
    }

    #[test]
    fn a_pin_reaches_only_what_stands_under_it() {
        all(&[
            (
                "ask q: (cdf(odds, h) as if {h = n}) as if {odds = alt}",
                "loads",
            ),
            (
                "ask q: (cdf(odds, h) as if {odds = alt}) as if {h = n}",
                "loads",
            ),
            ("ask q: (h as if {odds = alt}) + cdf(odds, h)", PLAIN),
            // a pin's own value is read outside its set
            ("ask q: h as if {h = cdf(odds, h), odds = alt}", PLAIN),
            // another ask's pin
            (
                "ask q: cdf(odds, h) with odds = alt\nask q2: cdf(odds, h)",
                PLAIN,
            ),
        ]);
    }

    #[test]
    fn a_def_is_left_to_the_run_where_a_pin_reaches_it() {
        let risk = |lines: &str| {
            outcome(
                &format!("def risk: num = cdf(odds, h) at reader\n{lines}"),
                &[],
            )
        };
        for (lines, want) in [
            ("ask q: risk", PLAIN),
            ("ask q: h with odds = alt", PLAIN),
            ("ask q: risk + (h as if {odds = alt})", PLAIN),
            ("ask q: risk as if {other = alt}", PLAIN),
            ("ask q: risk with odds = alt", "loads"),
            ("ask q: risk as if {odds = alt}", "loads"),
            (
                "def twice: num = risk + risk at reader\nask q: twice with odds = alt",
                "loads",
            ),
            (
                "def low: num = risk as if {odds = alt} at reader\nask q: low",
                "loads",
            ),
        ] {
            assert_eq!(risk(lines), want, "{lines}");
        }
    }

    #[test]
    fn a_pinned_distribution_makes_no_reader_random() {
        // the pin's value is the distribution itself (L §5.16), typed and refused as a row's
        all(&[
            (
                "def low: num = cdf(odds, h) as if {odds = alt} at reader\nask q: low",
                "loads",
            ),
            (
                "ask q: cdf(odds, h) with odds = normal(h, h)",
                "LOAD-TO continuous distribution normal needs to u",
            ),
        ]);
    }

    #[test]
    fn a_scenario_that_replaces_the_family_leaves_its_own_world_to_the_run() {
        let family = "  replace rule odds.base = binomial(n, h)";
        let row = "  replace n = 4 \"s\"";
        let two = |over: &str| {
            [
                scenario("sa", "m", family, ""),
                scenario("sb", over, row, ""),
            ]
        };
        let risk = "def risk: num = cdf(odds, h) at reader\n";
        for (over, lines, want) in [
            ("m", "ask q: cdf(odds, h) in sa", "loads"),
            ("m", "ask q: cdf(odds, h) in sb", PLAIN),
            ("sa", "ask q: cdf(odds, h) in sb", "loads"),
            ("m", "ask q: cdf(odds, h)", PLAIN),
            ("m", "ask q: cdf(odds, h) as if {scenario sa}", "loads"),
            ("m", "ask q: cdf(odds, h) as if {scenario sb}", PLAIN),
            ("m", "ask q: diff(cdf(odds, h)) in sa against m", "loads"),
            ("m", "ask q: diff(cdf(odds, h)) in sb against m", PLAIN),
            ("m", "RISKask q: risk in sa", "loads"),
            ("m", "RISKask q: risk in sb", PLAIN),
        ] {
            let lines = lines.replace("RISK", risk);
            assert_eq!(outcome(&lines, &two(over)), want, "{over}: {lines}");
        }
    }

    #[test]
    fn a_scenarios_own_file_may_pin_what_the_base_reads() {
        // the base loads without the scenario's asks and defs (L §6.4)
        let risk = "def risk: num = cdf(odds, h) at reader\nask q: h";
        let other = "  replace n = 4 \"s\"";
        for (row, lines, want) in [
            (
                "  replace rule odds.base = binomial(n, h)",
                "ask z: risk in sa",
                "loads",
            ),
            (other, "ask z: risk in sa with odds = alt", "loads"),
            (
                other,
                "def low: num = risk as if {odds = alt} at reader\nask z: low in sa",
                "loads",
            ),
            (other, "ask z: risk in sa", PLAIN),
        ] {
            let own = [scenario("sa", "m", row, lines)];
            assert_eq!(outcome(risk, &own), want, "{lines}");
        }
    }

    /// A member whose def reads the cdf, `ASK` its own ask.
    const MEMBER: &str = r#"model member
  tally 2
  on 2026-06-30
  start 2026-01-01
  end 2026-12-31

source s "invented"

input h: num

def odds: dist = normal(h, h) to 1e-3
def risk: num = cdf(odds, h)
ASK
version v
  cite s
  governs always
  known 2026-01-01
  h = 0.5 "s"
"#;

    /// What loading a joint model of `MEMBER` with its ask `own` says.
    fn joint(own: &str, sha256: &str) -> String {
        let root = format!(
            "model j\n  tally 2\n  on 2026-06-30\n  start 2026-01-01\n  end 2026-12-31\n  use a = \"part.tally\" sha256 \"{sha256}\"\n\nask q: a.h\n"
        );
        let member = MEMBER.replace("ASK", own);
        let sources = [("j.tally", root), ("part.tally", member)].map(|(path, text)| Source {
            path: path.to_owned(),
            text,
        });
        let split = split_files(sources.into()).expect("files");
        let how = crate::eval::How::FENCES;
        match load_run(&split, &BTreeMap::new(), Pin::Bytes, how) {
            Err(Stop::Refused(refusal)) => refusal.text(),
            Ok(_) => "loads".to_owned(),
            Err(other) => format!("{other:?}"),
        }
    }

    #[test]
    fn a_members_def_is_left_to_the_run_and_its_ask_is_judged() {
        // the joint model's asks may pin a member's def (L §6.1); a member's own ask is
        // answered alone, under its own pins
        assert_eq!(
            joint(
                "",
                "e4de85ac1dabc389797c09e9633dfc5a8b22fa9d34b5e6f7b10823b584f71ff4"
            ),
            "loads",
            "the def"
        );
        let said = joint(
            "ask z: cdf(odds, h)\n",
            "7e6b0d427575263ddad8215a894fc9b374cfd76beddcd4d61924703437b2d7cf",
        );
        assert!(
            said.starts_with("member a: LOAD-TO cdf needs to u"),
            "{said}"
        );
    }

    #[test]
    fn a_query_with_no_closed_form_is_refused_as_such_first() {
        // the second ask's refusal is the text's (the review's N3)
        let said = outcome("ask q: cdf(odds, h)\nask q2: share(odds + other > h)", &[]);
        assert!(said.starts_with("LOAD-RANDOM share"), "{said}");
    }
}
