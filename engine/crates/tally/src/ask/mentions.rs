//! Which variables an expression of an ask may name: the walk that finds an ask's own `for` in its clauses and pins.
//! Spec: L §8.2 (a pin or a clause formed per binding tuple), §5.18 (an ask's `for`, `with`,
//! `law`, `as known`).
//! Twin: engine/tools/refcore/ask.py (`_answer`, which evaluates each clause in the tuple's
//! scope, so walks no names).
//! Invariants: the walk is conservative: a form whose parts it doesn't follow may name any
//! variable, so a clause is taken as formed per tuple rather than its variable read as a key
//! literal; nothing recurses (a worklist, R-16).

use crate::eval::names_in;
use crate::syntax::{Ask, Domain, Expr, Key, OfQ, Pin, PinForm, Step};

/// Whether one of ask `ask`'s `with` pins names a variable of its own `for`, by its value, a
/// key or a date: a pin formed per binding tuple (L §8.2), which the ask's pins, evaluated
/// once outside the line, can't take. A form whose names aren't walked keeps its path.
pub(super) fn pins_name_for(ask: &Ask) -> bool {
    for pin in &ask.pins {
        let named = match &pin.form {
            PinForm::Set { target, value, .. } => {
                names_a_for(ask, value)
                    || target
                        .keys
                        .iter()
                        .flatten()
                        .any(|key| matches!(key, Key::Expr(e) if names_a_for(ask, e)))
            }
            PinForm::Law(e) | PinForm::Known(e) | PinForm::Wording(e, _) => names_a_for(ask, e),
            PinForm::Scenario(_) => false,
        };
        if named {
            return true;
        }
    }
    false
}

/// Whether expression `e` names a variable of ask `ask`'s own `for`, by the walk of the names
/// it reads; a form whose names that walk doesn't follow (an aggregate, a walk's read) is
/// walked by [`mentions`]. L §8.2.
pub(super) fn names_a_for(ask: &Ask, e: &Expr) -> bool {
    let Some(names) = names_in(e) else {
        return ask.binds.iter().any(|b| mentions(e, &b.var));
    };
    for name in names {
        if ask.binds.iter().any(|b| b.var == name) {
            return true;
        }
    }
    false
}

/// Whether expression `e` may name variable `var`: every part walked, those [`extra_parts`]
/// adds to the walk's children included, a binding of its own of that name too; a form whose
/// parts aren't walked here may (a conservative test: such a pin stops "not implemented"
/// rather than read the variable as a key literal). L §8.2.
fn mentions(e: &Expr, var: &str) -> bool {
    let mut work = vec![e];
    while let Some(x) = work.pop() {
        if let Expr::Name(n) = x
            && n == var
        {
            return true;
        }
        if matches!(
            x,
            Expr::Calendar(_)
                | Expr::Query(_)
                | Expr::Crps(_)
                | Expr::DistFn(_)
                | Expr::Dist(_)
                | Expr::Prorata(_)
        ) {
            return true;
        }
        work.extend(extra_parts(x));
        work.extend(crate::load::expr_children(x));
    }
    false
}

/// The parts of read form `x` the walk's children leave out: an aggregate's bindings' ranges,
/// `on` and `where` and its `ties by`; a balance's `from` and `of`; a value's `by` and `of`;
/// a leg's `of`; a step read from an expression; a span's ends; an `as if`'s pins. L §8.2.
pub(super) fn extra_parts(x: &Expr) -> Vec<&Expr> {
    let mut out: Vec<&Expr> = Vec::new();
    match x {
        Expr::Agg(agg) => {
            for bind in &agg.binds {
                if let Domain::Range(ends) = &bind.domain {
                    out.extend([&ends.0, &ends.1]);
                    out.extend(ends.2.iter());
                }
                out.extend(bind.on.iter());
                out.extend(bind.filter.iter());
            }
            out.extend(agg.ties.iter().flatten());
        }
        Expr::Bal(bal) => {
            out.extend(bal.proj.from.iter());
            out.extend(bal.of.iter().flat_map(of_parts));
        }
        Expr::Value(v) => {
            out.extend(v.by.iter().map(|p| &p.input));
            out.extend(v.of.iter().flat_map(of_parts));
        }
        Expr::LegOf(_, of) => out.extend(of_parts(of)),
        Expr::To(_, step) => {
            if let Step::Ref(e) = step.as_ref() {
                out.push(e);
            }
        }
        Expr::Flows(flows) => {
            out.extend([&flows.span.from, &flows.span.to].into_iter().flatten());
            out.extend(flows.for_key.iter());
        }
        Expr::Covered(pair) => out.extend([&pair.1.from, &pair.1.to].into_iter().flatten()),
        Expr::AsIf(_, pins) => {
            for pin in pins {
                out.extend(pin_parts(pin));
            }
        }
        Expr::Last(_)
        | Expr::Calendar(_)
        | Expr::Query(_)
        | Expr::Crps(_)
        | Expr::DistFn(_)
        | Expr::Dist(_)
        | Expr::Prorata(_)
        | Expr::Lit(_)
        | Expr::Str(_)
        | Expr::Name(_)
        | Expr::None
        | Expr::Never
        | Expr::Cut
        | Expr::List(_)
        | Expr::If(..)
        | Expr::Or(_)
        | Expr::And(_)
        | Expr::Not(_)
        | Expr::Neg(_)
        | Expr::Paren(_)
        | Expr::Cmp(_)
        | Expr::In(_)
        | Expr::Sum(..)
        | Expr::Prod(..)
        | Expr::Post(..)
        | Expr::Call(_)
        | Expr::Record(_) => {}
    }
    out
}

/// The expressions of an `of q`: one reference, or a pair's two.
fn of_parts(of: &OfQ) -> Vec<&Expr> {
    match of {
        OfQ::Ref(e) => vec![e],
        OfQ::Pair(a, b) => vec![a, b],
    }
}

/// The expressions of pin `pin`: a value pin's value and keys, a date pin's date.
pub(super) fn pin_parts(pin: &Pin) -> Vec<&Expr> {
    match &pin.form {
        PinForm::Set { target, value, .. } => {
            let mut out = vec![value];
            for key in target.keys.iter().flatten() {
                if let Key::Expr(e) = key {
                    out.push(e);
                }
            }
            out
        }
        PinForm::Law(e) | PinForm::Known(e) | PinForm::Wording(e, _) => vec![e],
        PinForm::Scenario(_) => Vec::new(),
    }
}
