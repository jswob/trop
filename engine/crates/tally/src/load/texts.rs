//! Load's checker, its texts: an expression as a load refusal names it, and the expressions directly under each node.
//! Spec: L §8.3 (a load refusal names what it refuses as written), §5.12 (a fill's output read
//! as `F.taken[s, d]`), §5.19 (the spans a `covered()` guard names).
//! Twin: engine/tools/refcore/check.py (`_txt`); check2.py (`m_fill_ref`); check3.py (`_txt`,
//! `span_txt`, `m_covered_spans_of`).
//! Invariants: a text is refcore's byte for byte, but for `to u`, `crps`, `cdf`, `pdf`, `pmf`
//! and a distribution, printed as written where refcore prints its node's word (L §2.4; #268
//! item 19); a text is made from the tree alone, never from a value,
//! but a name node a caller's bindings give, which prints as the value's text it is handed
//! (`bound_text`, refcore's `env_txt`); `children` gives every expression directly under a
//! node, so a walk over them sees the whole tree.

use std::collections::BTreeMap;

use super::check::Scope;
use super::random::{dist_word, fn_word};
use crate::model::{NameKind, Reality, Unit};
use crate::syntax::{
    AddOp, CmpOp, Domain, Expr, Field, FieldValue, Key, Lit, MulOp, Postfix, QueryFn, Span, Step,
};

/// A binding's domain as the text writes it: an index or kind with its member's prefix, a
/// key list, a range with its step (refcore's `_txt`, its `dname`, `dlist`, `drange` arms;
/// L §2.4 Values, tally 2.1.7 R9).
pub(crate) fn domain_text(d: &Domain) -> String {
    match d {
        Domain::Name { id, qual: None } => id.clone(),
        Domain::Name { id, qual: Some(q) } => format!("{q}.{id}"),
        Domain::List(keys) => {
            let keys: Vec<String> = keys.iter().map(lit_txt).collect();
            format!("[{}]", keys.join(", "))
        }
        Domain::Range(range) => {
            let (from, to, step) = range.as_ref();
            let step = step
                .as_ref()
                .map_or_else(String::new, |s| format!(" step {}", text(s)));
            format!("{}..{}{step}", text(from), text(to))
        }
    }
}

/// The names a message prints by their values: each variable a caller's bindings give, with
/// its value's text (tally 2.2.1 235.6; refcore's `env_txt`, its `key_text`).
pub(crate) type Bound = BTreeMap<String, String>;

/// An expression's text, as a message names it (refcore's `_txt`).
pub(crate) fn text(e: &Expr) -> String {
    bound_text(e, &Bound::new())
}

/// An expression's text, each name node `bound` holds printed as its value's text, every
/// other node as written: a period word, a field, a function's name or a string is no name
/// node (refcore's `env_txt`, which swaps the tree's name nodes; L §8.1 "with the item and
/// keys each came from", §8.4 `RUN-NONE`'s row; tally 2.2.1 235.6, P48 B1).
pub(crate) fn bound_text(e: &Expr, bound: &Bound) -> String {
    let t = |x: &Expr| bound_text(x, bound);
    match e {
        Expr::Name(id) => match bound.get(id) {
            Some(value) => value.clone(),
            None => id.clone(),
        },
        Expr::Lit(lit) => lit_txt(lit),
        Expr::Str(s) => format!("\"{s}\""),
        Expr::None => "none".to_owned(),
        Expr::Never => "never".to_owned(),
        Expr::Cut => "cut".to_owned(),
        Expr::Paren(inner) => format!("({})", t(inner)),
        Expr::Neg(inner) => format!("-{}", t(inner)),
        Expr::Not(inner) => format!("not {}", t(inner)),
        Expr::Sum(first, rest) => {
            let signed: Vec<(&str, &Expr)> = rest
                .iter()
                .map(|(op, term)| (add_sign(*op), term))
                .collect();
            chain_text(first, &signed, bound)
        }
        Expr::Prod(first, rest) => {
            let signed: Vec<(&str, &Expr)> = rest
                .iter()
                .map(|(op, factor)| (mul_sign(*op), factor))
                .collect();
            chain_text(first, &signed, bound)
        }
        Expr::Or(terms) => joined(terms, "or", bound),
        Expr::And(terms) => joined(terms, "and", bound),
        Expr::Cmp(cmp) => format!("{} {} {}", t(&cmp.0), cmp_sign(cmp.1), t(&cmp.2)),
        Expr::If(parts, _) => {
            let [cond, then, other] = parts.as_ref();
            format!("if {} then {} else {}", t(cond), t(then), t(other))
        }
        Expr::In(test) => {
            let on = test
                .on
                .as_ref()
                .map_or_else(String::new, |on| format!(" on {}", t(on)));
            format!("{} in {}{on}", t(&test.member), t(&test.set))
        }
        Expr::Post(base, posts) => bound_post_text((base, posts), bound),
        Expr::Call(call) => format!("{}({})", call.name, list_text(&call.args, bound)),
        Expr::Agg(agg) => format!("{}(...)", agg.func.word()),
        Expr::Last(pair) => format!("last({}, {})", t(&pair.0), t(&pair.1)),
        Expr::AsIf(inner, _) => format!("{} as if {{...}}", t(inner)),
        Expr::Bal(bal) => {
            let mut s = format!("bal({}", t(&bal.place));
            for arg in &bal.args {
                s.push_str(", ");
                s.push_str(&t(arg));
            }
            if bal.start {
                s.push_str(" start");
            }
            s.push(')');
            if bal.modelled {
                s.push_str(" modelled");
            }
            if let Some(from) = &bal.proj.from {
                s.push_str(" from ");
                s.push_str(&t(from));
            }
            s
        }
        Expr::Value(value) => format!(
            "value({}, {}) in {}",
            t(&value.place),
            t(&value.day),
            value.currency
        ),
        Expr::List(_) => "list".to_owned(),
        Expr::Record(_) => "record".to_owned(),
        Expr::LegOf(..) => "legof".to_owned(),
        Expr::To(inner, step) => format!("{} to {}", t(inner), step_text(step, bound)),
        Expr::Flows(flows) => flows_text(flows, bound),
        Expr::Covered(_) => "covered".to_owned(),
        Expr::Calendar(_) => "calendar".to_owned(),
        Expr::Query(q) => {
            let mut s = t(&q.arg);
            if q.binds.is_some() {
                s.push_str(" for ...");
            }
            if let Some(filter) = &q.filter {
                s.push_str(" where ");
                s.push_str(&t(filter));
            }
            if let Some(level) = &q.level {
                s.push_str(", ");
                s.push_str(&t(level));
            }
            let word = match q.func {
                QueryFn::Mean => "mean",
                QueryFn::Share => "share",
                QueryFn::Quantile => "quantile",
            };
            format!("{word}({s})")
        }
        Expr::Crps(c) => {
            let mut s = t(&c.forecast);
            if let Some(weight) = &c.weight {
                s.push_str(" weight ");
                s.push_str(&t(weight));
            }
            if c.bind.is_some() {
                s.push_str(" for ...");
            }
            format!("crps({s}, {})", t(&c.outcome))
        }
        Expr::DistFn(f) => format!("{}({}, {})", fn_word(f.func), t(&f.value), t(&f.at)),
        Expr::Dist(d) => match &d.term {
            Some(term) => format!("{}({} for ...)", dist_word(d.func), t(term)),
            None => format!("{}({})", dist_word(d.func), list_text(&d.args, bound)),
        },
        Expr::Prorata(_) => "prorata".to_owned(),
    }
}

/// The step of `to u` as the text writes it: `1e-3`, `0.0001 %/year`, `minor(PLN)`, a
/// reference (#268 item 19). L §2.4 Values, §7.1 precision steps.
fn step_text(step: &Step, bound: &Bound) -> String {
    let n = match step {
        Step::Number(n) => n,
        Step::Fine { text, .. } => return text.clone(),
        Step::Minor(cur) => return format!("minor({cur})"),
        Step::Ref(e) => return bound_text(e, bound),
    };
    let Some(unit) = &n.unit else {
        return n.text.clone();
    };
    let written = |t: &crate::syntax::UnitTerm| (t.base.clone(), t.power.clone());
    let rest = unit.terms.iter().filter(|t| t.base != "%").map(written);
    let Ok((other, _)) = Unit::from_syntax(rest.collect()) else {
        return n.text.clone();
    };
    let other = other.text();
    if !unit.terms.iter().any(|t| t.base == "%") {
        return format!("{} {other}", n.text);
    }
    match other.strip_prefix("1/") {
        Some(per) => format!("{} %/{per}", n.text),
        None if other.is_empty() => format!("{} %", n.text),
        None => format!("{} %*{other}", n.text),
    }
}

/// A `flows` read's text, its `for` included (refcore's `_txt` of `flows`).
fn flows_text(flows: &crate::syntax::Flows, bound: &Bound) -> String {
    let mut s = format!(
        "flows({}, {}",
        bound_text(&flows.target, bound),
        bound_span(&flows.span, bound)
    );
    if let Some(key) = &flows.for_key {
        s.push_str(", for ");
        s.push_str(&bound_text(key, bound));
    }
    s.push(')');
    s
}

/// A span's text as a read or a ledger's head names it, `a .. b`, each name node `bound`
/// holds printed as its value's text (refcore's `_txt` of a span). L §5.18, §8.1.
pub(crate) fn bound_span(span: &Span, bound: &Bound) -> String {
    let a = span
        .from
        .as_ref()
        .map_or_else(String::new, |e| bound_text(e, bound));
    if !span.dots {
        return a;
    }
    match &span.to {
        Some(b) => format!("{a} .. {}", bound_text(b, bound)),
        None => format!("{a} .."),
    }
}

/// A literal's text: a number with its unit as the unit algebra prints it.
pub(super) fn lit_txt(lit: &Lit) -> String {
    if let Lit::Num(n) = lit
        && let Some(unit) = &n.unit
    {
        let terms = unit
            .terms
            .iter()
            .map(|t| (t.base.clone(), t.power.clone()))
            .collect();
        if let Ok((u, _)) = Unit::from_syntax(terms) {
            let rest = u.text();
            if unit.terms.first().is_none_or(|t| t.base != "%") {
                return format!("{} {rest}", n.text);
            }
            // `%` is a scale, which the algebra's text leaves out (refcore's `_txt`; tally 2.3.2)
            let over = rest.strip_prefix("1/").map(|under| format!("/{under}"));
            let rest = over.unwrap_or(rest);
            let times = if rest.is_empty() || rest.starts_with('/') {
                ""
            } else {
                "*"
            };
            return format!("{} %{times}{rest}", n.text);
        }
    }
    lit.text()
}

/// A left-nested chain's text, `a + b - c`.
fn chain_text(first: &Expr, rest: &[(&str, &Expr)], bound: &Bound) -> String {
    let mut out = bound_text(first, bound);
    for (sign, e) in rest {
        out = format!("{out} {sign} {}", bound_text(e, bound));
    }
    out
}

/// A chain of `and` or `or`.
fn joined(terms: &[Expr], word: &str, bound: &Bound) -> String {
    let shown: Vec<String> = terms.iter().map(|e| bound_text(e, bound)).collect();
    shown.join(&format!(" {word} "))
}

/// Expressions joined by `, `.
fn list_text(exprs: &[Expr], bound: &Bound) -> String {
    let shown: Vec<String> = exprs.iter().map(|e| bound_text(e, bound)).collect();
    shown.join(", ")
}

/// A fill's output at the head of `base` and `posts`: `F.taken[s, d]` or `F[k].taken[s, d]`,
/// `F` a fill: its id, its own keys, the keys of `taken`, and how many postfixes they take
/// (refcore's `m_fill_ref`). L §5.12.
pub(super) fn fill_ref(
    m: &Reality,
    scope: &Scope,
    base: &Expr,
    posts: &[Postfix],
) -> Option<(String, Vec<Key>, Vec<Key>, usize)> {
    let Expr::Name(name) = base else {
        return None;
    };
    if scope.is_var(name) || m.names.kind(name) != Some(NameKind::Fill) {
        return None;
    }
    let (fkeys, at) = match posts {
        [Postfix::Field(f), ..] if f == "taken" => (Vec::new(), 1),
        [Postfix::Keys(keys), Postfix::Field(f), ..] if f == "taken" => (keys.clone(), 2),
        _ => return None,
    };
    match posts.get(at) {
        Some(Postfix::Keys(keys)) => Some((name.clone(), fkeys, keys.clone(), at.checked_add(1)?)),
        Some(Postfix::Field(_)) | None => Some((name.clone(), fkeys, Vec::new(), at)),
    }
}

/// A base with its postfixes, `x[k].f`.
pub(crate) fn post_text(base: &Expr, posts: &[Postfix]) -> String {
    bound_post_text((base, posts), &Bound::new())
}

/// A base with its postfixes, `x[k].f`, each name node `bound` holds printed as its value's
/// text: `rec[2026-03].amount` (refcore's `env_txt`; tally 2.2.1 235.6).
pub(crate) fn bound_post_text((base, posts): (&Expr, &[Postfix]), bound: &Bound) -> String {
    let mut out = bound_text(base, bound);
    for post in posts {
        match post {
            Postfix::Keys(keys) => {
                let shown: Vec<String> = keys.iter().map(|k| key_text(k, bound)).collect();
                out = format!("{out}[{}]", shown.join(", "));
            }
            Postfix::Field(name) => out = format!("{out}.{name}"),
        }
    }
    out
}

/// A key position's text.
fn key_text(key: &Key, bound: &Bound) -> String {
    match key {
        Key::Star => "star".to_owned(),
        Key::Expr(e) => bound_text(e, bound),
    }
}

/// `+` or `-`.
fn add_sign(op: AddOp) -> &'static str {
    match op {
        AddOp::Add => "+",
        AddOp::Sub => "-",
    }
}

/// `*` or `/`.
fn mul_sign(op: MulOp) -> &'static str {
    match op {
        MulOp::Mul => "*",
        MulOp::Div => "/",
    }
}

/// A comparison's operator as written.
pub(crate) fn cmp_sign(op: CmpOp) -> &'static str {
    match op {
        CmpOp::Eq => "==",
        CmpOp::Ne => "!=",
        CmpOp::Lt => "<",
        CmpOp::Le => "<=",
        CmpOp::Gt => ">",
        CmpOp::Ge => ">=",
    }
}

/// A span's text as a guard names it, `a..b` (refcore's `span_txt`).
pub(super) fn span_text(span: &Span) -> String {
    let from = span.from.as_ref().map_or_else(String::new, text);
    if !span.dots {
        return from;
    }
    let to = span.to.as_ref().map_or_else(String::new, text);
    format!("{from}..{to}")
}

/// The spans a condition's `covered()` guards (refcore's `m_covered_spans_of`). L §5.19.
pub(super) fn covered_spans(e: Option<&Expr>, out: &mut std::collections::BTreeSet<String>) {
    let Some(e) = e else {
        return;
    };
    let mut stack = vec![e];
    while let Some(next) = stack.pop() {
        if let Expr::Covered(pair) = next {
            out.insert(span_text(&pair.1));
        }
        stack.extend(children(next));
    }
}

/// The expressions directly under `e`, for a walk over a whole tree.
pub(crate) fn children(e: &Expr) -> Vec<&Expr> {
    let mut out = Vec::new();
    match e {
        Expr::If(parts, _) => out.extend(parts.iter()),
        Expr::Or(terms) | Expr::And(terms) => out.extend(terms.iter()),
        Expr::Not(inner)
        | Expr::Neg(inner)
        | Expr::Paren(inner)
        | Expr::AsIf(inner, _)
        | Expr::LegOf(inner, _)
        | Expr::To(inner, _) => out.push(inner),
        Expr::Cmp(cmp) => out.extend([&cmp.0, &cmp.2]),
        Expr::In(test) => {
            out.extend([&test.member, &test.set]);
            out.extend(test.on.as_ref());
        }
        Expr::Sum(first, rest) => {
            out.push(first);
            out.extend(rest.iter().map(|(_, term)| term));
        }
        Expr::Prod(first, rest) => {
            out.push(first);
            out.extend(rest.iter().map(|(_, factor)| factor));
        }
        Expr::Record(fields) => {
            for field in fields {
                match field {
                    Field::Named(_, FieldValue::Expr(value)) => out.push(value),
                    Field::Named(
                        _,
                        FieldValue::Lit(_) | FieldValue::Hole(_) | FieldValue::None,
                    ) => {}
                    Field::Leg(leg) => out.extend([&leg.from, &leg.to, &leg.amount]),
                }
            }
        }
        Expr::Flows(flows) => out.push(&flows.target),
        Expr::Post(base, posts) => {
            out.push(base);
            for post in posts {
                if let Postfix::Keys(keys) = post {
                    out.extend(keys.iter().filter_map(key_expr));
                }
            }
        }
        Expr::Call(call) => out.extend(call.args.iter()),
        Expr::Agg(agg) => out.extend(agg.term.as_ref()),
        Expr::Last(pair) => out.extend([&pair.0, &pair.1]),
        Expr::Bal(bal) => {
            out.push(&bal.place);
            out.extend(bal.args.iter());
        }
        Expr::Covered(pair) => out.push(&pair.0),
        Expr::List(items) => out.extend(items.iter()),
        Expr::Value(value) => out.extend([&value.place, &value.day]),
        Expr::Lit(_)
        | Expr::Str(_)
        | Expr::Name(_)
        | Expr::None
        | Expr::Never
        | Expr::Cut
        | Expr::Calendar(_)
        | Expr::Query(_)
        | Expr::Crps(_)
        | Expr::DistFn(_)
        | Expr::Dist(_)
        | Expr::Prorata(_) => {}
    }
    out
}

/// A key position's expression, unless it is `*`.
fn key_expr(key: &Key) -> Option<&Expr> {
    match key {
        Key::Star => None,
        Key::Expr(e) => Some(e),
    }
}
