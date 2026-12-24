//! The memo's numbers: each key, each list of keys and each context a cell is read in, once, as a small number.
//! Spec: E §3.2 (a cell is an item, its keys and a context; the clauses are in the context);
//! P §3.1 (the memo key: key values, the context trimmed to what the item can depend on),
//! §3.4 (keys by number); L §2.5 (keys by position), §4.5 and §6.4 (the keys a cut and a world
//! see), §4.2 (keys as values).
//! Twin: engine/tools/refcore/evaluate.py (`def_cell`'s key and `Ctx.key`, by value).
//! Invariants: a key the reality holds, an index's or a thing, is numbered by its place there,
//! which every engine on it reads alike, and only such a number is bound with a variable and
//! may pass from one engine to another; every other number (of a key by its value, a list, a
//! context) means something only to the engine that gave it and has no way out of it: a scope
//! can't hold one, and what one engine hands the next (the bookings, the register's entries)
//! holds none. An engine gives a number once and never again, so one kept past what it stands
//! for names nothing else; two keys have one number exactly when they are one key of one
//! index, or equal by the keys' lookup order anywhere else (a movement by its stable id),
//! which may join keys that aren't `==`, so what is found by a number alone must hold for
//! every key that has it (an input's kept read: `Keys::alone`; a def's cell doesn't yet for a
//! stepped range's values, issue #273); a list of keys seen at a cut in a world is seen at
//! every later cut in it, since what a version adds stays; nothing orders output by a number,
//! and the id types have no `Ord` (R-47).

use core::cmp::Ordering;
use core::ops::Deref;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use super::state::{Ctx, Engine, LegsName, invariant};
use crate::model::{BindInfo, Domain, KeyVal, Reality, World, lookup_order};
use crate::syntax::Stop;
use crate::time::Day;
use crate::walk::{At, RefusedSet};

/// A key's number: the table that holds the key, and its place there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct KeyNo {
    /// The table: `OWN`, `THINGS`, or an index's place among the indexes past `INDEXES`.
    table: u32,
    /// The key's place in it.
    at: u32,
}

/// The table of the keys an engine numbers itself, by their values.
const OWN: u32 = 0;

/// The table of the reality's things.
const THINGS: u32 = 1;

/// The table of the reality's first index; each other index's follows in their order.
const INDEXES: u32 = 2;

/// The number of a key the reality holds, a key of an index or a thing: its place there, so
/// it means that one key to every engine on the reality.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct KeyId(KeyNo);

impl KeyId {
    /// The number of the key at place `at` of the index at place `index` among the indexes.
    ///
    /// # Errors
    ///
    /// `ENGINE-INVARIANT` past 2^32 of either.
    pub(super) fn of_index(index: usize, at: usize) -> Result<KeyId, Stop> {
        let table = after(INDEXES, index)?;
        let at = after(0, at)?;
        Ok(KeyId(KeyNo { table, at }))
    }

    /// The number of thing `name`, none where the reality has no such thing.
    ///
    /// # Errors
    ///
    /// `ENGINE-INVARIANT` past 2^32 things.
    pub(super) fn of_thing(m: &Reality, name: &str) -> Result<Option<KeyId>, Stop> {
        let Some(place) = m.things.place(name) else {
            return Ok(None);
        };
        let at = after(0, place)?;
        Ok(Some(KeyId(KeyNo { table: THINGS, at })))
    }

    /// The number of key `key` at a position of `domain` where the reality holds it: an
    /// index's key or a thing of a kind, which a value of that domain is wherever the domain
    /// is read. None for a movement, whose kind the walk decides (L §5.7), for a stepped
    /// range's or a key list's value, which each position checks (L §2.5), and for an axis's
    /// option.
    fn of(m: &Reality, domain: &Domain, key: &KeyVal) -> Result<Option<KeyId>, Stop> {
        match (domain, key) {
            (Domain::Index(id), _) => {
                let Some(index) = m.indexes.place(id) else {
                    return Ok(None);
                };
                match m.indexes.nth(index).and_then(|ix| ix.pos(key)) {
                    Some(at) => KeyId::of_index(index, at).map(Some),
                    None => Ok(None),
                }
            }
            (Domain::Kind(_), KeyVal::Thing(name)) => KeyId::of_thing(m, name),
            (Domain::Kind(_) | Domain::Axis(_) | Domain::List(_) | Domain::Range, _) => Ok(None),
        }
    }

    /// The key it numbers.
    ///
    /// # Errors
    ///
    /// `ENGINE-INVARIANT` for a number no key of the reality has.
    pub(super) fn key(self, m: &Reality) -> Result<KeyVal, Stop> {
        let KeyNo { table, at } = self.0;
        let lost = || invariant("a key's number that no key of the reality has");
        let at = usize::try_from(at).map_err(|_| lost())?;
        if table == THINGS {
            let thing = m.things.nth(at).ok_or_else(lost)?;
            return Ok(KeyVal::Thing(thing.name.clone()));
        }
        let index = table.checked_sub(INDEXES).ok_or_else(lost)?;
        let index = usize::try_from(index).map_err(|_| lost())?;
        let ix = m.indexes.nth(index).ok_or_else(lost)?;
        ix.keys().get(at).cloned().ok_or_else(lost)
    }
}

/// The number of a list of keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TupleId(u32);

impl TupleId {
    /// No key: the list every other starts from.
    pub(super) const EMPTY: TupleId = TupleId(0);

    /// Its number, by which only the memo looks up (R-47).
    pub(super) fn number(self) -> u32 {
        self.0
    }
}

/// The number of a context, its law date apart: the cut, the walk point, the ask line's
/// clauses, the pins and the world (E §3.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ContextId(u32);

impl ContextId {
    /// Its number, by which only the memo looks up (R-47).
    pub(super) fn number(self) -> u32 {
        self.0
    }
}

/// A list's keys with their numbers.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
struct KeyList {
    /// The keys.
    vals: Vec<KeyVal>,
    /// Each key's number, by position.
    ids: Vec<KeyNo>,
}

/// The keys of a read, made keys of its item's positions, with the list's number: a copy
/// shares the keys. It reads as the keys themselves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Keys {
    /// The list's number.
    tuple: TupleId,
    /// The keys.
    list: Rc<KeyList>,
}

impl Keys {
    /// The list's number.
    pub(super) fn tuple(&self) -> TupleId {
        self.tuple
    }

    /// The number of the key at position `at` as the variable bound at that position carries
    /// it, where the reality holds the key (`KeyId::of`): a read at a position of the same
    /// domain needs neither make nor check it. None for a key only this engine numbered.
    pub(super) fn bound(&self, at: usize) -> Option<KeyId> {
        let no = self.list.ids.get(at).copied()?;
        (no.table != OWN).then_some(KeyId(no))
    }

    /// Whether these are the only keys of the list's number: whatever is found by the number
    /// alone holds for them only then. A key the reality holds is its place's one key. One an
    /// engine numbered has the number of every key the lookup's order calls equal to it
    /// (`lookup_order`), so its kind decides whether those are all `==`, as the read rule
    /// compares keys (L §2.5, §4.6 step 1; P §3.3).
    pub(super) fn alone(&self) -> bool {
        let mut each = self.list.vals.iter().zip(&self.list.ids);
        each.all(|(key, no)| no.table != OWN || told_apart(key))
    }
}

/// Whether the lookup's order tells `key` from every key that isn't `==` to it, or prints
/// otherwise. An index's key or an option, a thing and a day are all the order compares. A period
/// is ordered by its days, not its kind and step; a movement by its id, not the day it is read
/// at; a stepped range's or a key list's value and an integer by its number and unit, not its
/// type or its print (`100 %` is 1).
fn told_apart(key: &KeyVal) -> bool {
    match key {
        KeyVal::Key { .. } | KeyVal::Thing(_) | KeyVal::Day(_) => true,
        KeyVal::Int(_) | KeyVal::Period(_) | KeyVal::Mv(_) | KeyVal::Value(_) => false,
    }
}

/// Whether two keys that are one print as one: a stepped range's value prints in its own
/// range's type (L §2.5 Keys), every other key in one form.
fn prints_alike((one, other): (&KeyVal, &KeyVal)) -> bool {
    match (one, other) {
        (KeyVal::Value(v), KeyVal::Value(other_v)) => v.text == other_v.text,
        (KeyVal::Value(v), whole) | (whole, KeyVal::Value(v)) => v.text == whole.text(),
        _ => true,
    }
}

impl Deref for Keys {
    type Target = [KeyVal];

    fn deref(&self) -> &[KeyVal] {
        &self.list.vals
    }
}

/// What a list's number stands for.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
struct TupleAt {
    /// The keys, once a read was made at them; none for a list only passed through.
    list: Option<Rc<KeyList>>,
    /// The earliest cut its keys were seen at, with the world they were last seen in: the
    /// checks of `check_key` need no second run there, nor at a later cut (L §4.5, §6.4).
    seen: Option<(Day, World)>,
    /// Whether an input was read at them: the memo keeps an input's read from the second one
    /// on, so a text that reads each value once pays for no cell (P §3.4).
    read: bool,
}

/// A key found by its value, in the order an index looks its keys up (R-47: no output); an
/// adjustment the walk books a movement for apart from the same one any other binding gives,
/// for a cell that reads it at an earlier cut finds it for the walk alone (L §4.5, §5.14.3).
#[derive(Debug, Clone)]
struct ByValue(KeyVal);

impl Ord for ByValue {
    fn cmp(&self, other: &ByValue) -> Ordering {
        let order = lookup_order(&self.0, &other.0);
        match (&self.0, &other.0) {
            (KeyVal::Mv(one), KeyVal::Mv(two)) => {
                order.then_with(|| one.listed_at().cmp(&two.listed_at()))
            }
            _ => order,
        }
    }
}

impl PartialOrd for ByValue {
    fn partial_cmp(&self, other: &ByValue) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for ByValue {
    fn eq(&self, other: &ByValue) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for ByValue {}

/// A context's parts as numbers: the cut, the walk and its point, `with uncertain`,
/// `partial`, whose refusals its legs meet, the pins' layer, the world's layers (none: every
/// one).
type ContextParts = (
    Day,
    Option<(usize, At)>,
    (bool, bool),
    LegsName,
    u32,
    Option<usize>,
);

/// The numbers one engine has given. A trace's own memo and an ask's cut moved keep them, so
/// a cell in progress has one name throughout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Ids {
    /// The keys numbered by their values so far.
    own: u32,
    /// The number of each key the reality holds in no index and as no thing, by its value.
    values: BTreeMap<ByValue, KeyNo>,
    /// The number of a list with one key more, by the list's number and the key's.
    longer: BTreeMap<(u32, u32, u32), u32>,
    /// Each list, by its number.
    tuples: Vec<TupleAt>,
    /// Each context's number.
    contexts: BTreeMap<ContextParts, ContextId>,
    /// The contexts numbered so far, the freed ones too.
    contexts_made: u32,
    /// The context read last, tried first.
    last: Option<(Ctx, ContextId)>,
    /// Each set of refused legs a movement's cell was named by (L §8 What a result reads).
    refused: BTreeMap<RefusedSet, u32>,
}

impl Engine {
    /// The number of the set `legs` of refused legs, one number a set. E §3.2; L §8 What a
    /// result reads.
    ///
    /// # Errors
    ///
    /// `ENGINE-INVARIANT` past 2^32 sets.
    pub(crate) fn refused_no(&mut self, legs: RefusedSet) -> Result<u32, Stop> {
        let sets = &mut self.ids.refused;
        if let Some(no) = sets.get(&legs) {
            return Ok(*no);
        }
        let no = u32::try_from(sets.len()).map_err(|_| invariant("the sets of refused legs"))?;
        sets.insert(legs, no);
        Ok(no)
    }
}

impl Ids {
    /// No number given but the empty list's.
    pub(super) fn new() -> Ids {
        Ids {
            own: 0,
            values: BTreeMap::new(),
            longer: BTreeMap::new(),
            tuples: vec![TupleAt {
                list: Some(Rc::new(KeyList::default())),
                seen: None,
                read: true,
            }],
            contexts: BTreeMap::new(),
            contexts_made: 0,
            last: None,
            refused: BTreeMap::new(),
        }
    }

    /// The number of context `ctx`, its law date apart.
    ///
    /// # Errors
    ///
    /// `ENGINE-INVARIANT` past 2^32 contexts.
    pub(super) fn context(&mut self, ctx: Ctx) -> Result<ContextId, Stop> {
        let ctx = ctx.at_law(None);
        if let Some((last, id)) = &self.last
            && *last == ctx
        {
            return Ok(*id);
        }
        let parts = (
            ctx.cut,
            ctx.at.map(|at| (at.walk, at.point)),
            (ctx.unc, ctx.partial),
            ctx.legs.named(),
            ctx.layer.number(),
            match ctx.world {
                World::Whole => None,
                World::Lowest(layers) => Some(layers),
            },
        );
        let id = if let Some(id) = self.contexts.get(&parts) {
            *id
        } else {
            let id = ContextId(self.contexts_made);
            self.contexts_made = after(self.contexts_made, 1)?;
            self.contexts.insert(parts, id);
            id
        };
        self.last = Some((ctx, id));
        Ok(id)
    }

    /// Lets go of the contexts of the layers numbered in `layers`, whose scopes have ended
    /// (P §3.5); returns their numbers, which no context takes again.
    pub(super) fn free(&mut self, layers: &BTreeSet<u32>) -> BTreeSet<u32> {
        let mut freed = BTreeSet::new();
        self.contexts.retain(|(.., layer, _), id| {
            let kept = !layers.contains(layer);
            if !kept {
                freed.insert(id.0);
            }
            kept
        });
        self.last = None;
        freed
    }

    /// The number of key `key` at a position of `domain`, or at none: its place in the reality,
    /// else one of this engine's own.
    ///
    /// # Errors
    ///
    /// `ENGINE-INVARIANT` past 2^32 keys.
    fn key(&mut self, m: &Reality, domain: Option<&Domain>, key: &KeyVal) -> Result<KeyNo, Stop> {
        if let Some(domain) = domain
            && let Some(id) = KeyId::of(m, domain, key)?
        {
            return Ok(id.0);
        }
        let by_value = ByValue(key.clone());
        if let Some(id) = self.values.get(&by_value) {
            return Ok(*id);
        }
        let no = KeyNo {
            table: OWN,
            at: self.own,
        };
        self.own = after(self.own, 1)?;
        self.values.insert(by_value, no);
        Ok(no)
    }

    /// The keys `vals` of an item bound over `binds`, with their list's number. The list
    /// keeps the keys it was first read at; keys the order calls the same but that differ (a
    /// movement read at another cut has the id, not the day) stay as given.
    ///
    /// # Errors
    ///
    /// `ENGINE-INVARIANT` past 2^32 keys or lists.
    pub(super) fn keys(
        &mut self,
        m: &Reality,
        binds: &[BindInfo],
        vals: Vec<KeyVal>,
    ) -> Result<Keys, Stop> {
        let mut ids = Vec::with_capacity(vals.len());
        let mut positions = binds.iter();
        for val in &vals {
            let domain = positions.next().map(|bind| &bind.domain);
            let id = self.key(m, domain, val)?;
            ids.push(id);
        }
        self.listed(vals, ids)
    }

    /// The keys numbered `ids`, each one the reality holds, with their list's number.
    ///
    /// # Errors
    ///
    /// `ENGINE-INVARIANT` past 2^32 lists, or for a number no key of the reality has.
    pub(super) fn held(&mut self, m: &Reality, ids: &[KeyId]) -> Result<Keys, Stop> {
        let mut vals = Vec::with_capacity(ids.len());
        for id in ids {
            vals.push(id.key(m)?);
        }
        self.listed(vals, ids.iter().map(|id| id.0).collect())
    }

    /// The keys `vals`, numbered `ids`, with their list's number.
    fn listed(&mut self, vals: Vec<KeyVal>, ids: Vec<KeyNo>) -> Result<Keys, Stop> {
        let mut tuple = TupleId::EMPTY;
        for no in &ids {
            tuple = self.longer(tuple, *no)?;
        }
        let kept = self.tuple_mut(tuple)?;
        if let Some(list) = &kept.list
            && list.vals == vals
            && list.vals.iter().zip(&vals).all(prints_alike)
        {
            let list = Rc::clone(list);
            return Ok(Keys { tuple, list });
        }
        let list = Rc::new(KeyList { vals, ids });
        if kept.list.is_none() {
            kept.list = Some(Rc::clone(&list));
        }
        Ok(Keys { tuple, list })
    }

    /// The number of list `tuple` with `key` after it, a new one where no read had it.
    fn longer(&mut self, tuple: TupleId, key: KeyNo) -> Result<TupleId, Stop> {
        if let Some(id) = self.after_key(tuple, key) {
            return Ok(id);
        }
        let id = u32::try_from(self.tuples.len())
            .map_err(|_| invariant("more than 2^32 lists of keys"))?;
        self.tuples.push(TupleAt::default());
        self.longer.insert((tuple.0, key.at, key.table), id);
        Ok(TupleId(id))
    }

    /// The number of list `tuple` with `key` after it, where a read had it.
    pub(super) fn with_key(&self, tuple: TupleId, key: KeyId) -> Option<TupleId> {
        self.after_key(tuple, key.0)
    }

    /// [`Ids::with_key`] of any key.
    fn after_key(&self, tuple: TupleId, key: KeyNo) -> Option<TupleId> {
        let id = self.longer.get(&(tuple.0, key.at, key.table))?;
        Some(TupleId(*id))
    }

    /// Notes that cut `cut` in world `world` sees every key of `keys` (`check_key`).
    ///
    /// # Errors
    ///
    /// `ENGINE-INVARIANT` for a list this engine didn't number.
    pub(super) fn note_seen(
        &mut self,
        keys: &Keys,
        (cut, world): (Day, World),
    ) -> Result<(), Stop> {
        let kept = self.tuple_mut(keys.tuple)?;
        kept.seen = match kept.seen {
            Some((first, held)) if held == world => Some((first.min(cut), world)),
            Some(_) | None => Some((cut, world)),
        };
        Ok(())
    }

    /// Notes a read of an input at `keys`; whether one was read there before (no key: always).
    /// It decides what a read costs, never what it gives. P §3.4.
    ///
    /// # Errors
    ///
    /// `ENGINE-INVARIANT` for a list this engine didn't number.
    pub(super) fn read_again(&mut self, keys: &Keys) -> Result<bool, Stop> {
        let kept = self.tuple_mut(keys.tuple)?;
        Ok(core::mem::replace(&mut kept.read, true))
    }

    /// The keys of list `tuple` where the cut and world of `at` are known to see them all;
    /// none where that is still to check.
    pub(super) fn seen_keys(&self, tuple: TupleId, (cut, world): (Day, World)) -> Option<Keys> {
        let kept = self.tuples.get(usize::try_from(tuple.0).ok()?)?;
        let known = kept
            .seen
            .is_some_and(|(first, held)| held == world && first <= cut);
        if !known && tuple != TupleId::EMPTY {
            return None;
        }
        let list = Rc::clone(kept.list.as_ref()?);
        Some(Keys { tuple, list })
    }

    /// What `tuple` stands for, to change.
    fn tuple_mut(&mut self, tuple: TupleId) -> Result<&mut TupleAt, Stop> {
        usize::try_from(tuple.0)
            .ok()
            .and_then(|at| self.tuples.get_mut(at))
            .ok_or_else(|| invariant("a list of keys this engine didn't number"))
    }
}

/// `count` more numbers after `from`.
fn after(from: u32, count: usize) -> Result<u32, Stop> {
    u32::try_from(count)
        .ok()
        .and_then(|n| from.checked_add(n))
        .ok_or_else(|| invariant("more than 2^32 keys or contexts"))
}

#[cfg(test)]
mod tests {
    use super::{Ids, KeyId, Keys, TupleId};
    use crate::eval::state::Ctx;
    use crate::model::{KeyVal, MvRef, MvSrc, RangeValue, Reality, Value, World};
    use crate::num::Num;
    use crate::time::{Day, Period, PeriodKind, Step};

    /// Two indexes with a key of one name, and a def keyed by both.
    const TWO: &str = r#"model ids
  tally 2
  on 2026-06-30
  start 2026-01-01
  end 2026-12-31

source card "a card"

unit PLN: currency minor 0.01

index tenant = [a, b]

index site = [b, c]

input fee: money PLN

def cap[t in tenant, s in site]: money PLN at reader
  rule base = fee

version v26
  cite card
  governs 2026
  known 2026-01-01
  fee = 10.00

ask qa: cap[a, c] law 2026-03-01
"#;

    fn day(m: u8, d: u8) -> Day {
        Day::from_ymd(2026, m, d).expect("a day")
    }

    fn reality() -> Reality {
        let files = crate::syntax::parse_reality(&[crate::api::Source {
            path: "ids.tally".to_owned(),
            text: TWO.to_owned(),
        }])
        .expect("parses");
        crate::load::load(files).expect("loads")
    }

    fn key(index: &str, name: &str) -> KeyVal {
        KeyVal::Key {
            index: index.to_owned(),
            name: name.to_owned(),
        }
    }

    fn cap(ids: &mut Ids, m: &Reality, tenant: &str, site: &str) -> Keys {
        let def = m.defs.get("cap").expect("the def");
        ids.keys(
            m,
            &def.binds,
            vec![key("tenant", tenant), key("site", site)],
        )
        .expect("numbered")
    }

    #[test]
    fn a_list_of_keys_has_one_number_and_no_other_list_has_it() {
        let m = reality();
        let mut ids = Ids::new();
        let ab = cap(&mut ids, &m, "a", "b");
        let bb = cap(&mut ids, &m, "b", "b");
        let ac = cap(&mut ids, &m, "a", "c");
        assert_ne!(ab.tuple(), bb.tuple(), "another tenant");
        assert_ne!(ab.tuple(), ac.tuple(), "another site");
        assert_ne!(bb.tuple(), ac.tuple(), "both others");
        let again = cap(&mut ids, &m, "a", "b");
        assert_eq!(again.tuple(), ab.tuple(), "the same keys");
        assert_eq!(*again, [key("tenant", "a"), key("site", "b")], "as given");
    }

    #[test]
    fn a_bound_keys_number_is_its_place_in_the_reality_to_every_engine() {
        let m = reality();
        // two engines that meet the indexes in another order
        let (mut one, mut other) = (Ids::new(), Ids::new());
        let b = cap(&mut one, &m, "a", "b").bound(1);
        let _first = cap(&mut other, &m, "b", "c");
        assert_eq!(cap(&mut other, &m, "a", "b").bound(1), b, "one number");
        let b = b.expect("site's key");
        assert_eq!(b.key(&m), Ok(key("site", "b")), "the key it names");
        let held = other.held(&m, &[b]).expect("numbered");
        assert_eq!(*held, [key("site", "b")], "in either engine");
        let tenant = cap(&mut one, &m, "b", "b").bound(0);
        assert_ne!(tenant, Some(b), "tenant's b is another key");
    }

    #[test]
    fn a_number_of_no_key_and_a_key_of_no_table_never_name_another() {
        let m = reality();
        let index = m.indexes.place("site").expect("the index");
        let past = KeyId::of_index(index, 2).expect("a number");
        assert!(past.key(&m).is_err(), "site has two keys");
        let mut ids = Ids::new();
        assert!(ids.held(&m, &[past]).is_err(), "no list has it");
        let by_value = ids.keys(&m, &[], vec![KeyVal::Int(3)]).expect("numbered");
        assert_eq!(by_value.bound(0), None, "no variable carries it");
        assert_eq!(KeyId::of_thing(&m, "a"), Ok(None), "a is no thing");
    }

    #[test]
    fn keys_are_known_seen_from_their_earliest_cut_on_in_their_world() {
        let m = reality();
        let mut ids = Ids::new();
        let keys = cap(&mut ids, &m, "a", "b");
        let seen = |held: &Ids, cut: Day, world: World| {
            held.seen_keys(keys.tuple(), (cut, world)).is_some()
        };
        assert!(!seen(&ids, day(6, 1), World::Whole), "never checked");
        let note = |held: &mut Ids, cut: Day, world: World| {
            held.note_seen(&keys, (cut, world)).expect("noted");
        };
        note(&mut ids, day(6, 1), World::Whole);
        assert!(seen(&ids, day(6, 1), World::Whole), "at that cut");
        assert!(seen(&ids, day(6, 2), World::Whole), "and later");
        assert!(!seen(&ids, day(5, 31), World::Whole), "not before it");
        assert!(!seen(&ids, day(6, 2), World::Lowest(1)), "nor elsewhere");
        note(&mut ids, day(3, 1), World::Whole);
        note(&mut ids, day(9, 1), World::Whole);
        assert!(seen(&ids, day(3, 1), World::Whole), "the earliest is kept");
        note(&mut ids, day(6, 1), World::Lowest(1));
        assert!(!seen(&ids, day(9, 1), World::Whole), "one world is held");
        assert!(seen(&ids, day(6, 1), World::Lowest(1)), "the last noted");
    }

    #[test]
    fn a_context_is_its_parts_but_the_law_date() {
        let mut ids = Ids::new();
        let ctx = Ctx::new(Some(day(3, 1)), day(6, 30));
        let first = ids.context(ctx).expect("numbered");
        let same = ids.context(ctx.at_law(Some(day(4, 1))));
        assert_eq!(same, Ok(first), "another law date");
        let earlier = ids.context(Ctx::new(None, day(6, 29))).expect("numbered");
        assert_ne!(earlier, first, "another cut");
        assert_eq!(ids.context(ctx), Ok(first), "found again");
    }

    #[test]
    fn a_freed_contexts_number_is_given_to_no_other() {
        let mut ids = Ids::new();
        let ctx = Ctx::new(None, day(6, 30));
        let first = ids.context(ctx).expect("numbered");
        let layer = ctx.layer.number();
        let freed = ids.free(&[layer].into());
        assert_eq!(freed, [first.number()].into(), "the layer's context");
        let next = ids.context(ctx).expect("numbered");
        assert_ne!(next, first, "a new number");
        assert!(ids.free(&[layer + 1].into()).is_empty(), "no such layer");
        assert_eq!(ids.context(ctx), Ok(next), "kept");
    }

    /// Two keys that aren't `==` have one number where the order calls them equal: each kind
    /// that has such a pair is one `told_apart` refuses.
    #[test]
    fn unequal_keys_with_one_number_are_of_the_kinds_not_told_apart() {
        let year = |step| {
            let period = Period::new(PeriodKind::Year, day(1, 1), day(12, 31), step);
            KeyVal::Period(period.expect("a period"))
        };
        let mv = |on| {
            KeyVal::Mv(Box::new(MvRef {
                id: "bank[r1]".to_owned(),
                day: Some(on),
                src: MvSrc::Obs,
            }))
        };
        let shown = |text: &str| {
            KeyVal::Value(Box::new(RangeValue {
                value: Value::int(1),
                text: text.to_owned(),
                number: Num::int(1),
                same: "1 PLN".to_owned(),
            }))
        };
        let pairs = [
            (year(Step::Months(12)), year(Step::Days(364))),
            (mv(day(3, 1)), mv(day(4, 1))),
            (shown("1 PLN"), shown("1.00 PLN")),
            (KeyVal::Int(1), shown("100 %")),
        ];
        let m = reality();
        let mut ids = Ids::new();
        for (one, other) in pairs {
            assert!(
                one != other || one.text() != other.text(),
                "two keys, or one that prints two ways"
            );
            let one = ids.keys(&m, &[], vec![one]).expect("numbered");
            let other = ids.keys(&m, &[], vec![other]).expect("numbered");
            assert_eq!(one.tuple(), other.tuple(), "with one number");
            assert!(
                *one != *other || one.first().map(KeyVal::text) != other.first().map(KeyVal::text),
                "each list as it was given"
            );
            assert!(!one.alone() && !other.alone(), "{one:?} isn't alone");
        }
        for key in [KeyVal::Day(day(3, 1)), key("tenant", "a")] {
            let keys = ids.keys(&m, &[], vec![key]).expect("numbered");
            assert!(keys.alone(), "{keys:?} has its number alone");
        }
        assert!(cap(&mut ids, &m, "a", "b").alone(), "an index's keys");
    }

    #[test]
    fn a_read_is_met_again_from_the_second_at_its_keys_on() {
        let m = reality();
        let mut ids = Ids::new();
        let ab = cap(&mut ids, &m, "a", "b");
        let ac = cap(&mut ids, &m, "a", "c");
        let mut again = |keys| ids.read_again(keys).expect("a numbered list");
        assert!(!again(&ab), "the first");
        assert!(again(&ab), "the second");
        assert!(!again(&ac), "the first at other keys");
    }

    #[test]
    fn the_empty_list_is_seen_everywhere() {
        let ids = Ids::new();
        let keys = ids.seen_keys(TupleId::EMPTY, (day(1, 1), World::Whole));
        assert!(keys.is_some_and(|k| k.is_empty()), "no key to see");
    }
}
