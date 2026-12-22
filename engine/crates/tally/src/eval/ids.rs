//! The memo's numbers: each key, each list of keys and each context a cell is read in, once, as a small number.
//! Spec: E §3.2 (a cell is an item, its keys and a context; the clauses are in the context);
//! P §3.1 (the memo key: key values, the context trimmed to what the item can depend on),
//! §3.4 (keys by number); L §2.5 (keys by position), §4.5 and §6.4 (the keys a cut and a world
//! see), §4.2 (keys as values).
//! Twin: engine/tools/refcore/evaluate.py (`def_cell`'s key and `Ctx.key`, by value).
//! Invariants: a number is given once and never again, so one kept past what it stands for
//! names nothing else; two keys have one number exactly when they are one key of one index, or
//! equal by the keys' lookup order anywhere else (a movement by its stable id); a list of keys
//! seen at a cut in a world is seen at every later cut in it, since what a version adds stays;
//! nothing orders output by a number, and the id types have no `Ord` (R-47).

use core::cmp::Ordering;
use core::ops::Deref;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use super::state::{Ctx, invariant};
use crate::model::{BindInfo, Domain, IndexInfo, KeyVal, Reality, World, lookup_order};
use crate::syntax::Stop;
use crate::time::Day;
use crate::walk::At;

/// A key's number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct KeyId(u32);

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
    ids: Vec<KeyId>,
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

    /// The number of the key at position `at` as a variable bound over `domain` carries it:
    /// where a value of that domain is its key anywhere, so a read at a position of the same
    /// domain needs neither make nor check it: an index's key, an axis's option, a thing of a
    /// kind. None for a movement, whose kind the walk decides (L §5.7), and for a stepped
    /// range's or a key list's value, which each position checks (L §2.5).
    pub(super) fn bound(&self, at: usize, domain: &Domain) -> Option<KeyId> {
        let key = self.list.vals.get(at)?;
        let alike = match domain {
            Domain::Index(_) | Domain::Axis(_) => true,
            Domain::Kind(_) => matches!(key, KeyVal::Thing(_)),
            Domain::List(_) | Domain::Range => false,
        };
        self.list.ids.get(at).copied().filter(|_| alike)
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

/// A key found by its value, in the order an index looks its keys up (R-47: no output).
#[derive(Debug, Clone)]
struct ByValue(KeyVal);

impl Ord for ByValue {
    fn cmp(&self, other: &ByValue) -> Ordering {
        lookup_order(&self.0, &other.0)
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
/// `partial`, the pins' layer, the world's layers (none: every one).
type ContextParts = (Day, Option<(usize, At)>, (bool, bool), u32, Option<usize>);

/// The numbers one engine has given. A trace's own memo and an ask's cut moved keep them, so
/// a cell in progress has one name throughout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Ids {
    /// The keys numbered so far, an index's all at once.
    keys: u32,
    /// The number of each index's first key; its others follow in its order, so an index of
    /// 1 000 000 keys costs one entry (L §7.6 item 2).
    indexes: BTreeMap<String, u32>,
    /// Every other key's number, by its value.
    values: BTreeMap<ByValue, KeyId>,
    /// The number of a list with one key more, by the list's number and the key's.
    longer: BTreeMap<(u32, u32), u32>,
    /// Each list, by its number.
    tuples: Vec<TupleAt>,
    /// Each context's number.
    contexts: BTreeMap<ContextParts, ContextId>,
    /// The contexts numbered so far, the freed ones too.
    contexts_made: u32,
    /// The context read last, tried first.
    last: Option<(Ctx, ContextId)>,
}

impl Ids {
    /// No number given but the empty list's.
    pub(super) fn new() -> Ids {
        Ids {
            keys: 0,
            indexes: BTreeMap::new(),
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

    /// The number of the first key of index `ix`.
    ///
    /// # Errors
    ///
    /// `ENGINE-INVARIANT` past 2^32 keys.
    pub(super) fn index(&mut self, ix: &IndexInfo) -> Result<KeyId, Stop> {
        if let Some(first) = self.indexes.get(&ix.id) {
            return Ok(KeyId(*first));
        }
        let first = self.keys;
        self.keys = after(first, ix.keys().len())?;
        self.indexes.insert(ix.id.clone(), first);
        Ok(KeyId(first))
    }

    /// The number of key `key` at a position of `domain`, or at none.
    ///
    /// # Errors
    ///
    /// `ENGINE-INVARIANT` past 2^32 keys.
    pub(super) fn key(
        &mut self,
        m: &Reality,
        domain: Option<&Domain>,
        key: &KeyVal,
    ) -> Result<KeyId, Stop> {
        if let Some(Domain::Index(id)) = domain
            && let Some(ix) = m.indexes.get(id)
            && let Some(at) = ix.pos(key)
        {
            return self.index(ix)?.plus(at);
        }
        let by_value = ByValue(key.clone());
        if let Some(id) = self.values.get(&by_value) {
            return Ok(*id);
        }
        let id = KeyId(self.keys);
        self.keys = after(self.keys, 1)?;
        self.values.insert(by_value, id);
        Ok(id)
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
        let mut tuple = TupleId::EMPTY;
        let mut ids = Vec::with_capacity(vals.len());
        let mut positions = binds.iter();
        for val in &vals {
            let domain = positions.next().map(|bind| &bind.domain);
            let id = self.key(m, domain, val)?;
            ids.push(id);
            tuple = self.longer(tuple, id)?;
        }
        let kept = self.tuple_mut(tuple)?;
        if let Some(list) = &kept.list
            && list.vals == vals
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
    fn longer(&mut self, tuple: TupleId, key: KeyId) -> Result<TupleId, Stop> {
        if let Some(id) = self.with_key(tuple, key) {
            return Ok(id);
        }
        let id = u32::try_from(self.tuples.len())
            .map_err(|_| invariant("more than 2^32 lists of keys"))?;
        self.tuples.push(TupleAt::default());
        self.longer.insert((tuple.0, key.0), id);
        Ok(TupleId(id))
    }

    /// The number of list `tuple` with `key` after it, where a read had it.
    pub(super) fn with_key(&self, tuple: TupleId, key: KeyId) -> Option<TupleId> {
        self.longer.get(&(tuple.0, key.0)).copied().map(TupleId)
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

impl KeyId {
    /// The number of the key `places` after this one in its index.
    ///
    /// # Errors
    ///
    /// `ENGINE-INVARIANT` past 2^32 keys.
    pub(super) fn plus(self, places: usize) -> Result<KeyId, Stop> {
        after(self.0, places).map(KeyId)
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
    use super::{Ids, Keys, TupleId};
    use crate::eval::state::Ctx;
    use crate::model::{Domain, KeyVal, Reality, World};
    use crate::time::Day;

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
    fn an_index_key_is_its_first_keys_number_and_its_place() {
        let m = reality();
        let mut ids = Ids::new();
        let site = m.indexes.get("site").expect("the index");
        let first = ids.index(site).expect("numbered");
        let domain = Domain::Index("site".to_owned());
        let c = ids
            .key(&m, Some(&domain), &key("site", "c"))
            .expect("numbered");
        assert_eq!(first.plus(1), Ok(c), "c is site's second key");
        let tenant = m.indexes.get("tenant").expect("the index");
        let other = ids.index(tenant).expect("numbered");
        assert_eq!(first.plus(2), Ok(other), "past site's keys, none shared");
        assert_eq!(ids.index(site), Ok(first), "numbered once");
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
