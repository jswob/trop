//! The Tally engine: a reality goes in as bytes, a result comes out (ENGINE §1).
//! Spec: E §1 (the run function); the modules name their own sections.
//! Twin: engine/tools/refcore/cli.py.
//! Invariants: the library reads no clock, environment or file (R-38, R-39); [`run`] answers
//! a read, parse or load refusal and the asks a loaded reality's evaluator can read, and
//! `NotImplemented` for anything past the part built (milestones S, M0 and M1).
//!
//! Milestone S built it in groups (`engine/BUILD-LOG.md`, the S plan): the exact numbers,
//! [`num`]; the code catalogue and refusals, [`base`]; the entry and its read step, [`run`];
//! days, [`time`]; the lexer and the parser, [`syntax`]; load, [`load`], into the model,
//! [`model`]; the read rule, [`read`]; the evaluator and the memo, [`eval`]; holes, [`hole`];
//! the walk, its checkpoints and the written projection, [`walk`]; observations, readings,
//! adjustments and the residual ledger, [`book`]; the asks, [`ask`]; E §9 invariant 4, asks
//! move no money, `invariant.rs`. `engine/ARCHITECTURE.md` is the map.

#![forbid(unsafe_code)]

mod api;
#[cfg(feature = "counters")]
mod counters;
mod invariant;
mod oracle;

pub use api::{
    Answer, Asks, Files, Given, Pin, Request, Source, check, load_report, reprint, reprint_in, run,
    run_with_how,
};
#[cfg(feature = "counters")]
pub use counters::Counters;
#[cfg(feature = "counters")]
pub(crate) use counters::Unit;
pub use eval::How;
pub use oracle::Days;
#[cfg(feature = "fault-injection")]
pub use walk::Fault;

/// The foundations every other module stands on: the catalogue of codes (L §8, E §11) and
/// the refusal that carries one. The module's code is its files under `base/`.
pub mod base {
    mod code;
    mod refusal;
    mod symbol;
    mod table;

    pub use code::{Code, Hole, Load, Req, Run, Warn};
    pub(crate) use refusal::dotted;
    pub use refusal::{Place, Reach, Refusal};
    pub use symbol::{Internal, Interner, Symbol};
    pub use table::Table;
}

/// The text of a reality (L §2): its lines and tokens, and the tree the parser makes of
/// them. The lexer and the parser are the `lexer-parser` area. The module's code is its
/// files under `syntax/`.
pub mod syntax {
    mod ask;
    mod binds;
    mod calls;
    mod canon;
    mod canon_order;
    mod decls;
    mod expr;
    mod item;
    mod lex;
    mod parens;
    mod parse;
    mod reads;
    mod spacing;
    mod tree;

    pub use canon::{printed_hash, reprint, reprint_among};
    pub(crate) use expr::is_builtin;
    pub(crate) use item::{parse_lines, prescan_units};
    pub use item::{parse_reality, parse_split};
    pub(crate) use lex::cannot;
    pub use lex::{Canon, Kind, Line, Mark, Paren, Read, Role, Tok, split_lines};
    pub use parse::Stop;
    pub use tree::{
        AddOp, Agg, AggFn, Ask, AskBody, Axis, Bal, Band, BandRow, Bind, Calendar, CalendarDay,
        Call, Certainty, CmpOp, Crps, Def, Diff, Dist, DistFn, DistFnKind, DistKind, Domain, Edge,
        Enter, Expr, Field, FieldValue, File, Fill, FillLines, Flows, Gap, Governs, Header,
        HeaderKind, In, Index, IndexForm, IndexFrom, Input, InputForm, Instant, Interval, Item,
        ItemForm, Key, KindDecl, KindSpec, LSpan, LawDate, Leg, Lit, LoadType, Move, MoveLines,
        MulOp, Number, OfQ, OfRow, Order, Orient, PRef, PartsClause, Pin, PinForm, Place, Postfix,
        Price, Proj, Prorata, Query, QueryFn, RChoice, Residuals, Rest, Row, RowKey, Rule,
        RuleValue, Section, Sign, Site, SiteKey, Solve, Source, Span, Step, Takes, Type,
        TypedInput, Unit, UnitDecl, UnitForm, UnitTerm, Valuation, Value, Version,
    };
}

/// Days, periods and the calendar (L §4). The module's code is its files under `time/`.
pub mod time {
    mod calendar;
    mod day;
    mod period;

    pub use calendar::{Added, Calendar, FirstYear, weekday_number};
    pub use day::Day;
    pub use period::{Period, PeriodKind, Step, age, age_months, overlap_days};
}

/// The resolved reality load builds (E §3.1): units and types, kinds and things, indexes,
/// versions and their rows, and the declarations. The module's code is its files under
/// `model/`.
pub mod model {
    mod decl;
    mod graph;
    mod ids;
    mod index;
    mod key;
    mod kind;
    mod reality;
    mod ty;
    mod unit;
    mod value;
    mod world;

    pub use decl::{
        BalanceRow, BandEnd, BandInfo, BandRow, BindInfo, DefInfo, Domain, Fulfils, InputInfo,
        MoveInfo, ObsLeg, Observation, PlaceInfo, PlaceReadings, Row, RuleVer, Table as BandTable,
        TimePos,
    };
    pub use graph::{Graph, Mark, Node, NodeKind, PartReads, ReadRole, Rel, Shift, Target};
    pub use ids::{
        AxisId, BandId, DefId, FillId, IndexId, InputId, KindId, MoveId, Name, Names, PlaceId,
        SourceId, ThingId, VersionId,
    };
    pub(crate) use index::lookup_order;
    pub use index::{GapRole, IndexForm, IndexInfo, Moved, OwnTime, VersionInfo};
    pub use key::{KeyVal, Pat, RangeValue, Span, pattern_text};
    pub use kind::{Entry, KindInfo, KindSpec, Labels, PRELUDE_KINDS, PlaceKeys, Thing, prelude};
    pub use reality::{
        BUILTIN_INDEXES, BUILTIN_INPUTS, Joint, MemberAlone, MemberAsks, NameKind, Priced, Reality,
        SamePair, price_fields, price_id,
    };
    pub use ty::{CodeKind, Lone, PeriodWord, Shown, Ty};
    pub use unit::{PERIODS, Scaled, Unit, UnitError, is_currency_code};
    pub use value::{
        Class, Code, MvRef, MvSrc, Number, ReadAt, ReadOf, Value, Window, currency, currency_id,
        currency_unit, money_num, num_money, num_money_part,
    };
    pub use world::{Scenarios, World};
}

/// Holes (L §8.1): a missing fact and the questions it carries, built only here (R-116), with
/// the one rule every operator applies to them. The kernel's (gate 8); the module's code is
/// its files under `hole/`.
pub mod hole {
    mod questions;

    pub use questions::{Hole, Linear, Unknown, atom_text, carry_union, imprecise, spread};
}

/// The evaluator (E §3.2): expressions over the reality, def cells in the memo, rules, bands,
/// aggregates and built-ins. The module's code is its files under `eval/`.
pub mod eval {
    mod aggregate;
    mod arith;
    mod band;
    mod bindings;
    mod builtin;
    mod business;
    mod context;
    mod convert;
    mod dates;
    mod dists;
    mod expr;
    mod extremes;
    mod ids;
    mod keys;
    mod memo;
    mod partial;
    mod pins;
    mod prorata;
    mod queries;
    mod ranges;
    mod rates;
    mod read;
    mod register;
    mod rules;
    mod scores;
    mod solve;
    mod srows;
    mod stack;
    mod state;
    mod time_arith;
    mod timelines;
    mod trace;
    mod trans;
    mod ty;
    mod windows;
    mod years;

    pub(crate) use aggregate::Kept;
    pub use aggregate::Member;
    pub use arith::{Op, Test, arith, compare, currency_of, int_of, negate, same_value};
    pub(crate) use arith::{measured, stated};
    pub(crate) use bindings::{
        bind_parts, expr_parts, names_in, order_text, reads_var, written_bound,
    };
    pub use context::Layer;
    pub(crate) use context::{UNSET_AXIS, may_read, of_the_walk, world_named};
    pub(crate) use convert::{
        ConvertFor, Converted, FieldOf, convert, convert_row, field_literal, given, named_fields,
        negated_literal, pin_row,
    };
    pub(crate) use expr::{equal_sides, hole_of, resolved_sides};
    pub(crate) use extremes::min_max;
    pub(crate) use keys::{Given, thing_seen, to_key};
    pub use memo::Memo;
    pub(crate) use partial::{lin_balance, lin_fold, lin_negated, lin_times, partial_text};
    pub(crate) use pins::{after_on, axis_pinned};
    pub(crate) use ranges::{
        key_typed, list_member, listed_key, place_in_list, range_literal_key, value_key,
    };
    pub use register::{Collected, Entries, Entry, EntryId, RowSeen};
    pub use stack::Item;
    pub use state::{Ctx, Engine, Env, How, Legs, Rows};
    pub(crate) use state::{PinsRead, a_day, num_stop, past_days};
    pub(crate) use time_arith::{keys_differ, periods_of};
    pub(crate) use timelines::combinations;
    pub(crate) use trace::{
        Balance as TracedBalance, Keep as TraceKeep, Kind as TraceKind, Node as TraceNode,
        Part as TracePart, RuleLine, Snap, Trace, Walked,
    };
    pub(crate) use windows::{End, held_by, one_day};
    pub(crate) use years::year_form;
}

/// The walk (E §4): the plan pass's instances and their order (E §4.1), the day walk's
/// agenda, days, place states and the sign rule (E §4.2), the decisions at their points, the
/// balance and flows reads, and the written projection's own walk (E §4.3). The kernel's
/// (gate 8); the module's code is its files under `walk/`.
pub mod walk {
    mod agenda;
    mod body;
    mod day;
    mod ends;
    mod flows;
    mod fork;
    mod instance;
    mod legs;
    mod lows;
    mod modelled;
    mod move_flows;
    mod narrow;
    mod order;
    mod plan;
    mod point;
    mod projection;
    mod readings;
    mod reads;
    mod state;
    mod tuples;
    mod value;
    mod window;

    pub use agenda::{Act, Mv, Reading, reading_point};
    pub use day::Ends;
    #[cfg(feature = "fault-injection")]
    pub use day::Fault;
    pub(crate) use ends::{Refused, RefusedSet};
    pub use fork::Forks;
    pub(crate) use fork::Parked;
    pub use instance::{
        Amount, Booked, BookedLeg, Bookings, Dated, End, Exists, Inst, LegVal, Order, Seed, Status,
        Term,
    };
    pub(crate) use lows::Trees;
    pub use lows::{Lows, RangeMinimum};
    pub(crate) use move_flows::{WalkReads, leg_attrs, walk_reads};
    pub use narrow::Plans;
    pub(crate) use narrow::{Narrowed, Narrows};
    pub use order::{Run, WalkAt};
    pub(crate) use plan::{invariant, quantity};
    pub use plan::{kind_certainty, qty_value};
    pub use point::{At, Step};
    pub use projection::ProjKey;
    pub(crate) use projection::lowest_shape;
    pub use readings::Broke;
    pub(crate) use reads::{place_of, state_value};
    pub(crate) use state::GapAt;
    pub use state::{
        ALL, Change, Checkpoint, Ent, Group, Log, Progress, Projected, St, Taken, Today, Walk,
        WalkObs,
    };
    pub use tuples::Law;
    pub(crate) use window::CutPlans;
}

/// The book (E §5, §6.1, §6.3): observations the cut sees, the places versions cover and the
/// links to the instances observations fulfil; a booked instance measured again at each later
/// version's cut, its adjustments and their settlements; the residual ledger. The kernel's
/// (gate 8); the module's code is its files under `book/`.
pub mod book {
    mod adjust;
    mod ledger;
    mod ledger_order;
    mod members;
    mod observe;
    mod reading;
    mod same;
    mod same_booking;
    mod settle;

    pub(crate) use adjust::hole_booked_before;
    pub use adjust::{Adjustment, Measured, Settled};
    pub use ledger::{Fig, Ledger, Line, UnitLedger, fig_text};
    pub use ledger_order::{Group, GroupKey};
    pub(crate) use members::{MvDom, MvMember, Reading, inst_ref};
    pub use observe::{Coverage, Linked, Obs, inst_id};
    pub use reading::{Pad, Seen, reading_rank};
    pub(crate) use reading::{first_readings, gap_text, instant_text, readings};
    pub(crate) use same::{Fact, inst_side};
    pub use same::{Groups, kept_once, once_obs, same_differ};
    pub(crate) use same_booking::{Member, Waiting};
    pub(crate) use settle::settlement_move;
}

/// The asks (L §5.18): each ask's lines with the register under them (L §8.2), then the
/// run's warnings (L §8.5). The module's code is its files under `ask/`.
pub mod ask {
    mod answer;
    mod axes;
    mod check;
    mod diff;
    mod explain;
    mod instance;
    mod members;
    mod mentions;
    mod register;
    mod residuals;
    mod walkbound;
    mod walked;
    mod worlds;

    pub use crate::eval::How;
    pub use answer::{Answered, answer};
    pub(crate) use mentions::{names_a_for, pin_parts};
    pub use register::{register_lines, warning_lines};
    pub(crate) use walked::plain_lines;
    pub use worlds::{answer_worlds, check_lines, report_lines};
}

/// Load (E §3.1 steps 1–4): the run's files split and told into worlds, the base and each
/// scenario's; the parsed files become each world's reality, constructively; the load refusals
/// made are those construction meets, the rest are M0's later groups'.
pub mod load {
    mod across;
    mod bands;
    mod binds;
    mod calls;
    mod check;
    mod compare;
    mod cone;
    mod decls;
    mod defs;
    mod exact;
    mod fills;
    mod indexes;
    mod joins;
    mod joint;
    mod keyed;
    mod keys;
    mod kinds;
    mod lawdates;
    mod merge;
    mod moves;
    mod names;
    mod observed;
    mod ops;
    mod overlap;
    mod parts;
    mod pins;
    mod places;
    mod prefixed;
    mod prices;
    mod random;
    mod reads;
    mod rows;
    mod same;
    mod scenarios;
    mod spans;
    mod srows;
    mod stepless;
    mod steps;
    mod strata;
    mod targets;
    mod texts;
    mod types;
    mod values;
    mod worlds;

    pub(crate) use across::expr_binds;
    pub use joint::member_paths;
    pub(crate) use joint::reprint_members;
    pub use keys::index_key_of;
    pub(crate) use keys::literal_end;
    pub(crate) use pins::reach_axes;
    pub(crate) use random::{dist_word, fn_word, strip as unwrapped};
    pub(crate) use srows::ask_worlds;
    pub use steps::load;
    pub(crate) use texts::{
        Bound, beside_unit, bound_post_text, bound_span, bound_text, cmp_sign, figure_text,
        text as expr_text,
    };
    pub use worlds::{Loaded, Split, Worlds, load_member, load_run, split_files};
}

/// The read rule (L §4.6): which row a read of an input, a def's givens, a dated rule or a
/// band takes, and what a read with none gives. The kernel's (gate 8); the module's code
/// is its files under `read/`, a plain scan (an input's read met again is taken from the
/// memo instead: fence F3, in F2's module, `eval/memo.rs`).
pub mod read {
    mod bands;
    mod gap;
    mod rows;
    mod rules;

    pub use bands::{BandAt, band_no_row, band_no_table, band_origin, band_rows, table_held};
    pub use gap::{
        Asked, Found, Question, last_began, member_span, no_candidate, origin, read_input,
        read_last,
    };
    pub use rows::{
        Clocks, Point, Test, candidates, choose, held, lawless, need_law, row_known, row_place,
        row_span, standing_rows, time_point, worded,
    };
    pub use rules::rule_in_force;
}

/// Exact numbers (L §7.1, §7.2): `Num`, a reduced fraction held small or big; `Money`, a
/// whole number of a currency's minor units; rounding by the seven modes; the split of a
/// total by weights to a step (L §5.13), the largest remainder written once; `Real`, a
/// transcendental value held as its closed form and rounded correctly to a step (L §7.3), a
/// distribution's `cdf`, `pdf`, `pmf` and `quantile` among them (L §5.16), and `crps` (L §5.15).
/// The module's code is its files under `num/`, the kernel's (gate 8); this block only names
/// them.
pub mod num {
    mod beta;
    mod big;
    mod bound;
    mod discrete;
    mod enclose;
    mod exact;
    mod gamma;
    mod gcd;
    mod hull;
    mod money;
    mod normal;
    mod quantile;
    mod rational;
    mod real;
    mod round;
    mod sampler;
    mod score;
    mod series;
    mod small;
    mod split;
    mod stats;
    mod text;

    pub use beta::{quantile_error, rank};
    pub use bound::{Approx, Bound, Extreme, Function, Precision};
    pub use hull::{Family, Law, Reading};
    pub use money::{Currency, Money};
    pub use quantile::NoQuantile;
    pub(crate) use rational::CAP_SURE_BITS;
    pub use rational::{Num, NumError};
    pub use real::{CAP_BITS, Real, Rounded};
    pub use round::Mode;
    pub use sampler::{Uniform, sample};
    pub use score::crps;
    pub use split::{Largest, SplitError, Tie, Weights};
    pub use stats::{
        CourseChance, DrawPlace, mean, mean_by_chance, mean_error, rank_by_chance, share_by_chance,
        share_error,
    };
}

#[cfg(all(feature = "fault-injection", not(debug_assertions)))]
compile_error!("the fault-injection feature exists only in builds with debug assertions (R-51)");
#[cfg(all(feature = "counters", not(debug_assertions)))]
compile_error!("the counters feature exists only in builds with debug assertions (R-51)");

/// The answer of an entry point past the part of the engine built so far.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotImplemented;

/// Splits and parses one file's bytes as a reality of that one file, named `input` (L §2.3,
/// §8.3); the library reads no files (R-39). The fuzz target `parse` calls it.
///
/// # Errors
///
/// The refusal met (bytes that aren't UTF-8 are `LOAD-PARSE`), or the first construct the
/// engine doesn't build yet.
pub fn parse(source: &[u8]) -> Result<Vec<syntax::File>, syntax::Stop> {
    let name = "input";
    let text = String::from_utf8(source.to_vec()).map_err(|_| base::Refusal::not_utf8(name))?;
    syntax::parse_reality(&[Source {
        path: name.to_owned(),
        text,
    }])
}

/// Reprints one file's bytes in the canonical format, as a reality of that one file named
/// `input` (L §2.4); the fuzz target `format` calls it: a text it prints reprints as itself.
///
/// # Errors
///
/// The refusal met (bytes that aren't UTF-8 are `LOAD-PARSE`), or a form whose order the
/// engine doesn't build yet.
pub fn format_file(source: &[u8]) -> Result<String, syntax::Stop> {
    let name = "input";
    let text = String::from_utf8(source.to_vec()).map_err(|_| base::Refusal::not_utf8(name))?;
    let printed = syntax::reprint(&[Source {
        path: name.to_owned(),
        text,
    }])?;
    Ok(printed
        .into_iter()
        .map(|(_, canonical)| canonical)
        .collect())
}
