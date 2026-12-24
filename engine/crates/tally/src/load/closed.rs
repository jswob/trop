//! Load's closed forms: whether a query over a random value has one, the random fact it reads, and the refusal of one that must and doesn't.
//! Spec: L §5.16 (Closed forms: the table's affine forms, `share`'s comparison; a query with none
//! goes by its courses), §8.3 (`LOAD-RANDOM`, `LOAD-ASKONLY`), §8.4 (`LOAD-TO`).
//! Twin: engine/tools/refcore/check2.py (`m_affine`, `m_closed_form`, `reads_balances`, the
//! queries' part of `m_finish_random`).
//! Invariants: the affine form's recursion is counted; a form is decided on the text alone, its
//! random parts those of the cone.

use super::check::{Scope, invariant};
use super::cone::{Cone, is_dist_fact, is_random, read_node};
use super::random::{QueryAt, strip};
use super::stepless::check_to;
use super::texts::text;
use super::types::refused;
use crate::base::Load;
use crate::eval::expr_parts;
use crate::model::{QueryForm, QueryForms, Reality, Side};
use crate::syntax::{DistFnKind, Expr, MulOp, Postfix, Query, QueryFn, Stop};

/// How deep the affine form's recursion goes before it is an invariant (R-16).
const AFFINE_DEPTH: u32 = 64;

/// Whether an expression reads a balance, flows or a value (refcore's `reads_balances`).
fn reads_balances(e: &Expr) -> bool {
    let mut stack = vec![e];
    while let Some(x) = stack.pop() {
        if matches!(x, Expr::Bal(_) | Expr::Flows(_) | Expr::Value(_)) {
            return true;
        }
        stack.extend(expr_parts(x));
    }
    false
}

/// `e` where it is a random fact read directly, its sample (refcore's `is_fact`).
fn fact_read<'a>(m: &Reality, e: &'a Expr) -> Option<&'a Expr> {
    fact_name(e).filter(|name| is_dist_fact(m, name))?;
    Some(strip(e))
}

/// The name read by `e`, a name alone or at its keys.
fn fact_name(e: &Expr) -> Option<&String> {
    let x = strip(e);
    let base = if let Expr::Post(base, posts) = x
        && posts.iter().all(|p| matches!(p, Postfix::Keys(_)))
    {
        &**base
    } else {
        x
    };
    let Expr::Name(name) = base else {
        return None;
    };
    Some(name)
}

/// The reads of random facts in an affine form, a sum of known multiples of them plus a known
/// constant; `None` when `e` isn't one (refcore's `affine`). L §5.16.
fn affine<'a>(
    m: &Reality,
    cone: &Cone,
    e: &'a Expr,
    depth: u32,
) -> Result<Option<Vec<&'a Expr>>, Stop> {
    let depth = depth
        .checked_add(1)
        .filter(|d| *d <= AFFINE_DEPTH)
        .ok_or_else(|| invariant("an affine form nested past its count".to_owned()))?;
    let x = strip(e);
    if let Some(read) = fact_read(m, x) {
        return Ok(Some(vec![read]));
    }
    if !is_random(m, cone, x) {
        return Ok(Some(Vec::new()));
    }
    if let Expr::Neg(inner) = x {
        return affine(m, cone, inner, depth);
    }
    if let Expr::Sum(first, rest) = x {
        let mut out = Vec::new();
        for term in core::iter::once(&**first).chain(rest.iter().map(|(_, t)| t)) {
            let Some(found) = affine(m, cone, term, depth)? else {
                return Ok(None);
            };
            out.extend(found);
        }
        return Ok(Some(out));
    }
    if let Expr::Prod(first, rest) = x {
        // the one random factor, which divides nothing
        let mut random = is_random(m, cone, first).then_some(&**first);
        for (op, factor) in rest {
            if !is_random(m, cone, factor) {
                continue;
            }
            if random.is_some() || *op == MulOp::Div {
                return Ok(None);
            }
            random = Some(factor);
        }
        return match random {
            Some(factor) => affine(m, cone, factor, depth),
            None => Err(invariant("a random product of known factors".to_owned())),
        };
    }
    Ok(None)
}

/// `LOAD-RANDOM` for the query or score `word` of a value that is not random. L §5.16.
fn not_random(word: &str) -> Stop {
    refused(
        Load::Random,
        format!(
            "{word} of a value that is not random: a query is asked of a random value (L §5.16)"
        ),
    )
}

/// Whether a query's argument and `where` read nothing random and no balance (refcore's
/// `finish_random`, its first test).
fn unrandom(m: &Reality, cone: &Cone, arg: &Expr, filter: Option<&Expr>) -> bool {
    !is_random(m, cone, arg)
        && !filter.is_some_and(|f| is_random(m, cone, f))
        && !reads_balances(arg)
}

/// A query's closed form and the random facts it reads, by the table; none where it has none:
/// a `where`, a value that isn't an affine form, more than one fact where the table takes one,
/// a fact with a random parameter (refcore's `closed_form`). L §5.16.
fn closed_form<'a>(
    m: &Reality,
    cone: &Cone,
    query: &'a Query,
) -> Result<Option<(QueryForm, Vec<&'a String>)>, Stop> {
    if query.filter.is_some() {
        return Ok(None);
    }
    let arg = strip(&query.arg);
    let (side, read_on) = if query.func == QueryFn::Share {
        let Expr::Cmp(cmp) = arg else {
            return Ok(None);
        };
        let (left, _, right, _) = &**cmp;
        match (is_random(m, cone, left), is_random(m, cone, right)) {
            (true, true) => return Ok(None),
            (true, false) => (left, Side::Left),
            (false, _) => (right, Side::Right),
        }
    } else {
        (arg, Side::Left)
    };
    let Some(reads) = affine(m, cone, side, 0)? else {
        return Ok(None);
    };
    let names: Vec<&String> = reads.iter().filter_map(|read| fact_name(read)).collect();
    let mut nodes = names.iter().filter_map(|name| read_node(m, name));
    if nodes.any(|node| cone.holds(&node)) {
        return Ok(None);
    }
    let form = match (query.func, reads.as_slice()) {
        (_, []) => return Ok(None),
        (QueryFn::Mean, _) => QueryForm::Mean,
        (QueryFn::Quantile, [x]) => QueryForm::Quantile((*x).clone()),
        (QueryFn::Share, [x]) => QueryForm::Share((*x).clone(), read_on),
        (QueryFn::Quantile | QueryFn::Share, _) => return Ok(None),
    };
    Ok(Some((form, names)))
}

/// The refusal of a `share` at `at` of one of `facts` that needs `to u` and hasn't one
/// (`stepless.rs`), at its line. L §5.16.
fn stepless(m: &Reality, (at, query): (&QueryAt, &Query), facts: &[&String]) -> Option<Stop> {
    if query.func != QueryFn::Share {
        return None;
    }
    let scope = Scope::new(at.item.clone(), at.stands, &at.at.0, at.at.1);
    let mut checks = facts
        .iter()
        .map(|def| check_to(m, def, DistFnKind::Cdf, ("share", at.under)));
    checks.find_map(Result::err).map(|stop| scope.place(stop))
}

/// Where a query stands, which decides what one with no closed form is. L §5.16.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Standing {
    /// In an ask, which answers it by its courses.
    Ask,
    /// Elsewhere, where it is refused.
    Item,
}

/// Each query's form, by its number, with the refusals of the shares that need `to u`, which
/// come after every other of step 10. E §3.1 step 10.
#[derive(Debug, Default)]
pub(super) struct Formed {
    /// The forms.
    pub(super) forms: QueryForms,
    /// The refusals.
    pub(super) shares: Vec<Stop>,
}

impl Formed {
    /// Decides the form of the query or score at `at` (refcore's `finish_random`, one of its
    /// queries). L §5.16, §8.3.
    ///
    /// # Errors
    ///
    /// `LOAD-RANDOM` for one of a value that is not random, and for a `crps` of a random value
    /// outside an ask; `LOAD-ASKONLY` for a query outside an ask with no closed form.
    pub(super) fn add(
        &mut self,
        m: &Reality,
        cone: &Cone,
        (at, standing): (&QueryAt, Standing),
    ) -> Result<(), Stop> {
        let place =
            |stop: Stop| Scope::new(at.item.clone(), at.stands, &at.at.0, at.at.1).place(stop);
        if let Expr::Crps(score) = &at.form {
            if standing == Standing::Item {
                let why = "crps of a random value outside an ask".to_owned();
                return Err(place(refused(Load::Random, why)));
            }
            if unrandom(m, cone, &score.forecast, None) {
                return Err(place(not_random("crps")));
            }
            return Ok(());
        }
        let Expr::Query(query) = &at.form else {
            return Err(invariant("a query kept that is none".to_owned()));
        };
        if unrandom(m, cone, &query.arg, query.filter.as_ref()) {
            return Err(place(not_random(match query.func {
                QueryFn::Mean => "mean",
                QueryFn::Share => "share",
                QueryFn::Quantile => "quantile",
            })));
        }
        let form = match closed_form(m, cone, query).map_err(place)? {
            Some((form, facts)) => {
                self.shares.extend(stepless(m, (at, query), &facts));
                form
            }
            None if standing == Standing::Ask => QueryForm::Courses,
            None => {
                let why = format!("{} has no closed form outside an ask", text(&at.form));
                return Err(place(refused(Load::AskOnly, why)));
            }
        };
        self.forms.set(query.no, form).map_err(Stop::from)
    }
}
