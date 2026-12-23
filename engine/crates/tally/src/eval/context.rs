//! The context's layers over its law date and cut, interned as one small id: its pins, its wording pins and its axis options.
//! Spec: E §3.2 (the context; trimmed to what the item can depend on: an item that no pin
//! reaches shares the unpinned cell, one that reaches no axis has no axis options; a pin set is
//! keyed by the pins' values), §3.3 (a timeline per pin set the moves reach); P §3.1 (the
//! context interned once as a small id, after it is trimmed), §3.2 (a pin set's layer, freed
//! when its `as if` or `solve` step ends), §3.5 (one memo per context, freed when its scope
//! ends); L §5.11 (nested pins don't leak to their siblings), §4.3 (the `wording` pins), §5.18
//! (a `solve` step pins its one cell), §5.11 with §4.6's cascade (a pin of a record's field pins
//! that field alone, the winner asked first), §6.4 (the world a scenario names), §5.5 (an axis read
//! at its option). The pins themselves are applied in `pins.rs`.
//! Twin: engine/tools/refcore/evaluate.py (`PinVal`, `Ctx.pins`, `Ctx.wording`, `Ctx.axes`,
//! `wording_ok`, `world_chain`, `axis_option`, `def_axes`, `movement_keyed_cone`,
//! `keyed_by_movement`).
//! Invariants: layer 0 is the unpinned context; two pin sets with the same targets and values
//! are one layer, whatever their texts; a def's cell is kept under its context trimmed to the
//! pins its def reaches, less a `solve` step's on an item it reads only inside its own `solve`
//! for it, and to every pin the walk reaches where it reads the timeline, but
//! whole where its cone holds a def keyed by a movement (tally 2.2, 2.2-10); a
//! layer no open scope holds is freed with its cells and timelines when the scope that made it
//! ends, never while a read that unwound past the counted depth still needs it; a scope's
//! reads of the walk read the timeline of its world and walk pins (`timelines.rs`). The world
//! is the context's own field, never trimmed; an axis option is the layer's, trimmed as pins
//! are, and set for one combination of an ask's fan-out or by an axis pin.

use std::collections::{BTreeMap, BTreeSet};

use super::bindings::{expr_parts, names_in};
use super::expr::Item;
use super::ids::Keys;
use super::state::{Ctx, Engine, invariant, refuse};
use crate::base::{Refusal, Run};
use crate::model::{Domain, KeyVal, KindSpec, NameKind, Node, NodeKind, Reality, Ty, Value, World};
use crate::read::Asked;
use crate::syntax::{Domain as Ranges, Expr, LawDate, Postfix, RuleValue, Step, Stop};
use crate::time::Day;

/// A context's layer above its law date and cut: an interned set of pins (E §3.2, P §3.1).
/// It has no order of its own (R-47): a map keyed by layers is keyed by their numbers, the
/// order they were interned in, and no output is sorted by it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layer(u32);

impl Layer {
    /// The unpinned context.
    pub const BASE: Layer = Layer(0);

    /// Whether this is the unpinned context.
    #[must_use]
    pub fn is_base(self) -> bool {
        self == Layer::BASE
    }

    /// The layer's number, which names its world in a read's text (L §4.4).
    #[must_use]
    pub fn number(self) -> u32 {
        self.0
    }
}

/// One pin of a layer: a value an input's or a def's reads at matching keys take
/// (refcore's `PinVal`). L §5.11.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Pinned {
    /// A `solve` step's pin of its variable, which the register doesn't list (L §5.18).
    pub(super) solve: bool,
    /// The input or def pinned.
    pub(super) item: String,
    /// Its keys by position, none at a `*`; empty for an item with no keys.
    pub(super) keys: Vec<Option<KeyVal>>,
    /// The record fields pinned, outermost first.
    pub(super) fields: Vec<String>,
    /// The value pinned, or the run refusal that refuses whatever reads it (L §5.11).
    pub(super) value: Result<Value, Refusal>,
    /// The pin as the register prints it.
    pub(super) text: String,
    /// Its scope: a pin written inside others is deeper, and wins (L §4.6's cascade; tally
    /// 2.1.7 R4).
    pub(super) layer: u32,
    /// The pin of its own set it ties with on the same cells, by its text: the cell is
    /// refused where it is read (`RUN-CONFLICT`, R4).
    pub(super) tied: Option<String>,
}

impl Pinned {
    /// Whether its keys are `other`'s or lie inside them at every position (a key inside
    /// `*`): it is at least as narrow (L §4.6's cascade).
    fn inside(&self, other: &Pinned) -> bool {
        self.keys
            .iter()
            .zip(&other.keys)
            .all(|(mine, theirs)| theirs.is_none() || mine == theirs)
    }

    /// Whether it lies inside each of `others`: the narrowest of them (L §4.6 step 4.1).
    fn inside_all(&self, others: &[&Pinned]) -> bool {
        others.iter().all(|other| self.inside(other))
    }

    /// Whether it pins a field of a record, not the whole value. L §5.11.
    fn is_field(&self) -> bool {
        !self.fields.is_empty()
    }

    /// Whether one of `others` is stronger: of a deeper layer, or of the same one and narrower
    /// (L §4.6's cascade).
    fn under_any(&self, others: &[&Pinned]) -> bool {
        others.iter().any(|other| {
            other.layer > self.layer
                || other.layer == self.layer && other.inside(self) && !self.inside(other)
        })
    }

    /// Whether `other` pins the same cells: the same item, keys and fields (refcore's
    /// `key()[:4]`).
    fn same_target(&self, other: &Pinned) -> bool {
        self.solve == other.solve
            && self.item == other.item
            && self.keys == other.keys
            && self.fields == other.fields
    }

    /// Whether `other` is the same pin: the same target, value and scope, whatever its text
    /// (E §3.2: "keyed by the pins' values"; the scope decides which pin wins, L §4.6 step 2,
    /// refcore's `PinVal.key`), and tied with the same pin or with none: a tie is refused where
    /// it is read (step 4).
    fn same(&self, other: &Pinned) -> bool {
        self.same_target(other)
            && self.value == other.value
            && self.layer == other.layer
            && self.tied == other.tied
    }

    /// Whether the pin holds at `keys` of its item: every key it names is the key read.
    fn holds_at(&self, item: &str, keys: &[KeyVal]) -> bool {
        self.item == item
            && (self.keys.is_empty() && keys.is_empty() || self.keys.len() == keys.len())
            && self
                .keys
                .iter()
                .zip(keys)
                .all(|(pinned, key)| pinned.is_none() || pinned.as_ref() == Some(key))
    }
}

/// What a layer holds: its pins, its wording pins and its axis options (E §3.2; refcore's
/// `Ctx.pins`, `Ctx.wording` and `Ctx.axes`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct LayerData {
    /// The pins, in the order applied: a later pin of the same target replaces an earlier.
    /// Each set of pins goes inside those in force, so they stand by depth, ascending.
    pub(super) pins: Vec<Pinned>,
    /// Each item a `wording D for […]` pin names, with D: every pin around the read is a test
    /// of its own (refcore's `wording_ok`; L §4.6 step 1, tally 2.3.2).
    pub(super) wording: Vec<(String, Day)>,
    /// The option each axis takes, by the axis's id: one combination of an ask's fan-out, or
    /// an axis pin (L §5.5).
    pub(super) axes: BTreeMap<String, String>,
}

impl LayerData {
    /// Whether it pins nothing and sets no axis: the unpinned context.
    fn is_empty(&self) -> bool {
        self.pins.is_empty() && self.wording.is_empty() && self.axes.is_empty()
    }

    /// Whether every pin, wording pin and axis option of this layer is one of `other`'s.
    fn within(&self, other: &LayerData) -> bool {
        self.pins.iter().all(|p| other.holds(p))
            && self.wording.iter().all(|w| other.wording.contains(w))
            && self
                .axes
                .iter()
                .all(|(axis, option)| other.axes.get(axis) == Some(option))
    }

    /// The pins that hold at `keys` of `item`, less a field's that a pin of the whole value is
    /// over: which pin wins is asked before what it holds. L §5.11, §4.6's cascade.
    fn holding(&self, item: &str, keys: &[KeyVal]) -> Vec<&Pinned> {
        let mut hits: Vec<&Pinned> = self
            .pins
            .iter()
            .filter(|p| p.holds_at(item, keys))
            .collect();
        let whole: Vec<&Pinned> = hits.iter().copied().filter(|p| !p.is_field()).collect();
        hits.retain(|p| !p.is_field() || !p.under_any(&whole));
        hits
    }

    /// Whether `pin` is one of the layer's pins, by target, value and depth: compared with the
    /// pins of its own depth alone, so a layer nested n deep isn't searched n times over.
    pub(super) fn holds(&self, pin: &Pinned) -> bool {
        self.at_depth(pin.layer).iter().any(|p| p.same(pin))
    }

    /// The pins at depth `depth`: one run of the list, which stands by depth.
    fn at_depth(&self, depth: u32) -> &[Pinned] {
        let from = self.pins.partition_point(|p| p.layer < depth);
        let until = self.pins.partition_point(|p| p.layer <= depth);
        match self.pins.get(from..until) {
            Some(run) => run,
            None => &[],
        }
    }

    /// Whether the two layers hold the same pins and axis options, as sets.
    pub(super) fn same(&self, other: &LayerData) -> bool {
        self.pins.len() == other.pins.len()
            && self.wording.len() == other.wording.len()
            && self.axes.len() == other.axes.len()
            && self.within(other)
    }

    /// The items its pins and wording pins name, each once.
    fn items(&self) -> BTreeSet<&str> {
        let mut out: BTreeSet<&str> = self.pins.iter().map(|p| p.item.as_str()).collect();
        out.extend(self.wording.iter().map(|(item, _)| item.as_str()));
        out
    }

    /// The layer with only the pins and wording pins on `items` and the options of `axes`
    /// (E §3.2: the context trimmed to what a reader can depend on).
    fn kept(&self, items: &BTreeSet<&str>, axes: &BTreeSet<String>) -> LayerData {
        LayerData {
            pins: self
                .pins
                .iter()
                .filter(|p| items.contains(p.item.as_str()))
                .cloned()
                .collect(),
            wording: self
                .wording
                .iter()
                .filter(|(item, _)| items.contains(item.as_str()))
                .cloned()
                .collect(),
            axes: self
                .axes
                .iter()
                .filter(|(axis, _)| axes.contains(*axis))
                .map(|(axis, option)| (axis.clone(), option.clone()))
                .collect(),
        }
    }

    /// Adds pin `pin` at its layer; a pin of its own set on the same cells ties with it, so
    /// the pin kept is refused where it is read (refcore's `apply_pins_`; tally 2.1.7 R4).
    pub(super) fn pin(&mut self, mut pin: Pinned) {
        pin.tied = self
            .pins
            .iter()
            .find(|p| p.layer == pin.layer && p.same_target(&pin))
            .map(|p| p.text.clone());
        self.pins
            .retain(|p| !(p.layer == pin.layer && p.same_target(&pin)));
        self.pins.push(pin);
    }

    /// The layer a set of pins applied over these takes: inside every pin in force.
    pub(super) fn next_layer(&self) -> Result<u32, Stop> {
        let Some(deepest) = self.pins.iter().map(|p| p.layer).max() else {
            return Ok(1);
        };
        deepest
            .checked_add(1)
            .ok_or_else(|| invariant("a pin's layer past the integers"))
    }

    /// Adds a `wording D for [ids]` pin: D for each item it names, beside the days the pins
    /// around it name the item with (refcore's `apply_pins_`). L §4.3, §5.11.
    pub(super) fn word(&mut self, ids: &[String], day: Day) {
        for id in ids {
            let named = (id.clone(), day);
            if !self.wording.contains(&named) {
                self.wording.push(named);
            }
        }
    }

    /// The day by which what `item` reads entered into force, if a pin names it: the earliest
    /// of its pins' days, which passes the test of each. L §4.6 step 1.
    fn wording_of(&self, item: &str) -> Option<Day> {
        let named = self.wording.iter().filter(|(named, _)| named == item);
        named.map(|(_, day)| *day).min()
    }
}

/// The engine's layers: each interned layer by its id, the trimmed layer of each def, the
/// layers the open scopes hold, and what the graph tells of the timeline (P §3.1, §3.5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Layers {
    /// Each live layer by its number; the base is 0. A freed one is gone, so what a scope's
    /// start and end look at is the layers live then, never the layers ever made (P §3.5).
    slots: BTreeMap<u32, LayerData>,
    /// The number of the last layer made: a freed layer's is never given again.
    made: u32,
    /// Each def's trimmed layer of a layer, by the def's id, the layer's number and whether a
    /// trace is taken (E §3.2, §10).
    trimmed: BTreeMap<(String, u32, bool), Layer>,
    /// The layers of the scopes open now: an ask's `with`, an `as if`, a `solve` step, a
    /// line's world.
    open: Vec<Layer>,
    /// The items the moves, places, prices, parts and fills reach, once computed.
    timeline: Option<BTreeSet<Node>>,
    /// The axes each def reaches on the graph, once computed (L §5.5, E §3.2).
    def_axes: BTreeMap<String, BTreeSet<String>>,
    /// Whether each def's cone holds a def keyed by a movement, once computed (E §3.2).
    movement_keyed: BTreeMap<String, bool>,
    /// The axes the walk's readers reach, once computed (E §3.3).
    walk_axes: Option<BTreeSet<String>>,
    /// Each layer's pins on items the walk reaches and its options of the axes the walk
    /// reaches, by the layer's number (E §3.3).
    walk_pins: BTreeMap<u32, Layer>,
    /// The layers of the scopes a read unwound through past the counted depth: their cells
    /// stay until the outermost read ends, since its replay and its read again need them
    /// (R-16).
    kept: Vec<Layer>,
}

impl Default for Layers {
    fn default() -> Layers {
        Layers {
            slots: BTreeMap::from([(0, LayerData::default())]),
            made: 0,
            trimmed: BTreeMap::new(),
            open: Vec::new(),
            timeline: None,
            def_axes: BTreeMap::new(),
            movement_keyed: BTreeMap::new(),
            walk_axes: None,
            walk_pins: BTreeMap::new(),
            kept: Vec::new(),
        }
    }
}

/// The stop of an axis read where its context sets no option of it: outside the ask's line,
/// or in a walk whose timeline sets none, which then reads each combination's (L §5.5).
pub(crate) const UNSET_AXIS: &str = "an axis read outside the combinations its ask fans out over";

/// The node kinds the walk reads from: whatever they reach, the timeline depends on
/// (E §3.3).
const WALKERS: [NodeKind; 6] = [
    NodeKind::Move,
    NodeKind::MoveOn,
    NodeKind::Place,
    NodeKind::Price,
    NodeKind::Parts,
    NodeKind::Fill,
];

/// Whether what a node of kind `kind` stands for is the walk's: the balances, or what the walk
/// reads from. E §3.3.
pub(crate) fn of_the_walk(kind: NodeKind) -> bool {
    kind == NodeKind::Balances || WALKERS.contains(&kind)
}

impl Layers {
    /// The live layers but the base that no scope of `holders` names, by their numbers: one a
    /// scope names is held by it, so these alone are compared with the scopes' pins (P §3.5).
    fn unnamed(&self, holders: &BTreeSet<u32>) -> Vec<(u32, &LayerData)> {
        self.slots
            .iter()
            .filter(|(number, _)| **number != 0 && !holders.contains(number))
            .map(|(number, data)| (*number, data))
            .collect()
    }
}

impl Engine {
    /// What layer `layer` holds.
    ///
    /// # Errors
    ///
    /// `ENGINE-INVARIANT` for a layer freed or never made.
    pub(super) fn layer_data(&self, layer: Layer) -> Result<&LayerData, Stop> {
        self.layers
            .slots
            .get(&layer.0)
            .ok_or_else(|| invariant("a read in a layer that was freed"))
    }

    /// The layer holding `data`: the one interned with the same pins, or a new one; the base
    /// for no pins (P §3.1).
    pub(super) fn intern(&mut self, data: LayerData) -> Result<Layer, Stop> {
        if data.is_empty() {
            return Ok(Layer::BASE);
        }
        if let Some((number, _)) = self.layers.slots.iter().find(|(_, held)| held.same(&data)) {
            return Ok(Layer(*number));
        }
        self.layers.made = self
            .layers
            .made
            .checked_add(1)
            .ok_or_else(|| invariant("a count of layers"))?;
        self.layers.slots.insert(self.layers.made, data);
        Ok(Layer(self.layers.made))
    }

    /// The value a pin of the context gives the whole of `item` at `keys`: of the pins that hold
    /// there, the narrowest (P38), its `pinned:` entry noted unless it is a `solve` step's
    /// (refcore's `pin_value`); a pin of a field is [`Engine::fields_held`]'s. L §5.11, §5.18,
    /// §8.2, §4.6 step 2.
    ///
    /// # Errors
    ///
    /// The refusal pinned there (L §5.11); `RUN-CONFLICT` for two that tie; `ENGINE-INVARIANT`
    /// for a freed layer.
    pub(super) fn pin_of(
        &mut self,
        item: &str,
        keys: &[KeyVal],
        ctx: Ctx,
    ) -> Result<Option<Value>, Stop> {
        if ctx.layer.is_base() {
            return Ok(None);
        }
        let data = self.layer_data(ctx.layer)?;
        let met: Vec<&Pinned> = data
            .pins
            .iter()
            .filter(|p| p.holds_at(item, keys))
            .collect();
        let hits: Vec<&Pinned> = met.iter().copied().filter(|p| !p.is_field()).collect();
        if hits.is_empty() {
            return Ok(None);
        }
        let pin = hits
            .get(winner((item, keys), &hits)?)
            .ok_or_else(|| invariant("the pin that holds is one of the pins"))?;
        // L §8.2 One read set: the ask pins this read met under the claim it took (R4's
        // cascade), each noted in the read's own set as `pin met`, which prints nothing
        let passed: Vec<String> = met
            .iter()
            .filter(|q| q.text != pin.text && self.pins_read.records(&q.text))
            .map(|q| q.text.clone())
            .collect();
        let (read, text, solve) = (pin.value.clone(), pin.text.clone(), pin.solve);
        for other in passed {
            self.note("pin met", other, String::new())?;
        }
        let value = read.map_err(Stop::Refused)?;
        if !solve {
            self.note("pinned", text, String::new())?;
        }
        Ok(Some(value))
    }

    /// Whether some pin of the context is of a record's field, not of a whole value. L §5.11.
    pub(super) fn pins_fields(&self, ctx: Ctx) -> Result<bool, Stop> {
        if ctx.layer.is_base() {
            return Ok(false);
        }
        let pins = &self.layer_data(ctx.layer)?.pins;
        Ok(pins.iter().any(Pinned::is_field))
    }

    /// Whether a pin of a field of `item` holds at `keys` in the context, no pin of the whole
    /// value over it. L §5.11, §4.6's cascade.
    pub(super) fn field_pinned(&self, item: &str, keys: &[KeyVal], ctx: Ctx) -> Result<bool, Stop> {
        if ctx.layer.is_base() {
            return Ok(false);
        }
        let hits = self.layer_data(ctx.layer)?.holding(item, keys);
        Ok(hits.iter().any(|p| p.is_field()))
    }

    /// `item` at `keys` where a pin of a field of it holds, its field at path `asked` alone or,
    /// for no path, the whole record: each field takes the pin that holds for it, a pin of the
    /// whole value holding for all of them, else what the item is with none, read once and only
    /// where a field needs it; nothing where no field's pin holds (refcore's `field_pins`). L §5.11,
    /// §4.6's cascade, §8.2.
    ///
    /// # Errors
    ///
    /// The refusal the asked field is pinned to, or any field of the whole record;
    /// `RUN-CONFLICT` for two pins of one field that tie; the refusals of the item's own read.
    pub(super) fn fields_held(
        &mut self,
        m: &Reality,
        (item, keys): (&str, &Keys),
        asked: &[String],
        ctx: Ctx,
    ) -> Result<Option<Value>, Stop> {
        if !self.field_pinned(item, keys, ctx)? {
            return Ok(None);
        }
        let held = self.layer_data(ctx.layer)?.holding(item, keys);
        let mut hits: Vec<Pinned> = held.into_iter().cloned().collect();
        // a refusal of two that tie names the inner field's first, the whole value's last
        hits.sort_by_key(|p| core::cmp::Reverse(p.fields.len()));
        let named = m.names.get(item).and_then(Item::of);
        let named = named.ok_or_else(|| invariant("a pin of a field of no input or def"))?;
        let whole = match named {
            Item::Def(id) => Some(&m.defs.at(id)?.ty),
            Item::Input(id) => m.inputs.at(id)?.ty.as_ref(),
        };
        let mut ty = whole;
        for name in asked {
            ty = ty.and_then(|ty| ty.field(name));
        }
        let ty = ty.ok_or_else(|| invariant("a pin of a field its item's type lacks"))?;
        let base = match (is_open(&hits, (ty, asked)), named) {
            (false, _) => None,
            (true, Item::Def(id)) => Some(self.def_unpinned(m, m.defs.at(id)?, keys, ctx)?),
            (true, Item::Input(id)) => {
                Some(self.input_unpinned(m, m.inputs.at(id)?, keys, ctx, Asked::Plain)?)
            }
        };
        let mut used = Vec::new();
        let value = split((item, keys), &hits, (ty, asked), base.as_ref(), &mut used)?;
        for (at, pin) in hits.into_iter().enumerate() {
            if used.contains(&at) && !pin.solve {
                self.note("pinned", pin.text, String::new())?;
            } else if self.pins_read.records(&pin.text) {
                self.note("pin met", pin.text, String::new())?;
            }
        }
        Ok(Some(value))
    }

    /// The day by which what `item` reads entered into force, by the `wording D for […]` pins
    /// of the context that name it, if one does (refcore's `wording_ok`). L §4.3, §4.6 step 1.
    ///
    /// # Errors
    ///
    /// `ENGINE-INVARIANT` for a freed layer.
    pub(super) fn wording_of(&self, item: &str, ctx: Ctx) -> Result<Option<Day>, Stop> {
        if ctx.layer.is_base() {
            return Ok(None);
        }
        Ok(self.layer_data(ctx.layer)?.wording_of(item))
    }

    /// Context `ctx` trimmed for a cell of def `def`: only the pins and wording pins whose
    /// item the def reaches and the options of the axes it reaches, and where the def reads
    /// the timeline (`walks`) every one the walk reaches too, so a def no pin or axis reaches
    /// shares the unpinned cell (E §3.2: "an item that reaches no axis has no axis options",
    /// §3.3; P §3.1). A `solve` step's pin on a whole item the def reads only inside `solve`s of its
    /// own for that item is dropped too: the pin read there is always that inner one (L §4.6
    /// step 2), so a chain of `solve`s computes each link once; not under a trace, which lists
    /// each step's cells (E §10). The world is kept whole: a cell of one world is never
    /// another's. A def whose cone holds a def keyed by a movement keeps `ctx` whole (tally 2.2,
    /// 2.2-10).
    ///
    /// # Errors
    ///
    /// `ENGINE-INVARIANT` for a freed layer.
    pub(super) fn trimmed(
        &mut self,
        m: &Reality,
        (def, walks): (&str, bool),
        ctx: Ctx,
    ) -> Result<Ctx, Stop> {
        if ctx.layer.is_base() || self.movement_keyed_cone(m, def) {
            return Ok(ctx);
        }
        let traced = self.tracing();
        let key = (def.to_owned(), ctx.layer.number(), traced);
        if let Some(layer) = self.layers.trimmed.get(&key) {
            return Ok(Ctx {
                layer: *layer,
                ..ctx
            });
        }
        let from = Node::new(NodeKind::Def, def);
        let cone = self.walk_cone(m);
        let mut axes = self.def_axes(m, def);
        if walks {
            axes.extend(self.walk_axes(m, &cone));
        }
        let data = self.layer_data(ctx.layer)?;
        let mut items = BTreeSet::new();
        let mut solved = BTreeSet::new();
        for item in data.items() {
            let walked = walks && in_cone(m, &cone, item);
            if walked || reaches_item(m, &from, item) {
                items.insert(item);
            }
            if !walked && !traced && !reads_past_solves(m, &from, item) {
                solved.insert(item);
            }
        }
        let mut kept = data.kept(&items, &axes);
        kept.pins
            .retain(|p| !(p.solve && p.keys.is_empty() && solved.contains(p.item.as_str())));
        self.layers.timeline = Some(cone);
        let layer = self.intern(kept)?;
        self.layers.trimmed.insert(key, layer);
        Ok(Ctx { layer, ..ctx })
    }

    /// The pins and wording pins of `layer` on items the walk reaches, and its options of the
    /// axes the walk reaches: the layer a timeline of a reader in `layer` is kept under
    /// (E §3.3: "a timeline per pin set the moves reach", "the axis options are those of the
    /// axes the moves reach").
    ///
    /// # Errors
    ///
    /// `ENGINE-INVARIANT` for a freed layer.
    pub(super) fn walk_pins(&mut self, m: &Reality, layer: Layer) -> Result<Layer, Stop> {
        if layer.is_base() {
            return Ok(layer);
        }
        if let Some(kept) = self.layers.walk_pins.get(&layer.number()) {
            return Ok(*kept);
        }
        let cone = self.walk_cone(m);
        let axes = self.walk_axes(m, &cone);
        let data = self.layer_data(layer)?;
        let mut items = BTreeSet::new();
        for item in data.items() {
            if in_cone(m, &cone, item) {
                items.insert(item);
            }
        }
        let kept = data.kept(&items, &axes);
        self.layers.timeline = Some(cone);
        let pins = self.intern(kept)?;
        self.layers.walk_pins.insert(layer.number(), pins);
        Ok(pins)
    }

    /// The axes def `def` reaches on the graph, once computed (refcore's `def_axes`, as load
    /// counts an ask's, `reach_axes`). L §5.5, E §3.2.
    fn def_axes(&mut self, m: &Reality, def: &str) -> BTreeSet<String> {
        if let Some(axes) = self.layers.def_axes.get(def) {
            return axes.clone();
        }
        let axes = crate::load::reach_axes(m, &m.graph, &Node::new(NodeKind::Def, def));
        self.layers.def_axes.insert(def.to_owned(), axes.clone());
        axes
    }

    /// Whether def `def`'s cone on the graph holds a def keyed by a movement, once computed.
    /// Such a def reads the movements its key ranges over, which the graph records no edge
    /// for, so the cone is no plain cone and the cell keeps its context's axes and pins
    /// (refcore's `movement_keyed_cone`; tally 2.2, 2.2-10). E §3.2.
    fn movement_keyed_cone(&mut self, m: &Reality, def: &str) -> bool {
        if let Some(keyed) = self.layers.movement_keyed.get(def) {
            return *keyed;
        }
        let mut seen = BTreeSet::new();
        let mut stack = vec![Node::new(NodeKind::Def, def)];
        let mut keyed = false;
        while let Some(x) = stack.pop() {
            if keyed || !seen.insert(x.clone()) {
                continue;
            }
            keyed = x.kind == NodeKind::Def && keyed_by_movement(m, &x.id);
            if let Some(reads) = m.graph.edges.get(&x) {
                stack.extend(reads.keys().cloned());
            }
        }
        self.layers.movement_keyed.insert(def.to_owned(), keyed);
        keyed
    }

    /// The axes the walk's readers reach, `cone` being the items they reach, once computed:
    /// what each of them reads by id, as a key or as a mode (E §3.3).
    fn walk_axes(&mut self, m: &Reality, cone: &BTreeSet<Node>) -> BTreeSet<String> {
        if let Some(axes) = &self.layers.walk_axes {
            return axes.clone();
        }
        let mut axes = BTreeSet::new();
        let walkers = m.graph.axes_of.keys().filter(|n| WALKERS.contains(&n.kind));
        for node in cone.iter().chain(walkers) {
            if let Some(read) = m.graph.axes_of.get(node) {
                axes.extend(read.iter().cloned());
            }
            if node.kind == NodeKind::Axis {
                axes.insert(node.id.clone());
            }
        }
        self.layers.walk_axes = Some(axes.clone());
        axes
    }

    /// The axes the walk's readers reach that layer `layer` sets no option of, in id order
    /// (E §3.3).
    ///
    /// # Errors
    ///
    /// `ENGINE-INVARIANT` for a freed layer.
    pub(super) fn unset_walk_axes(
        &mut self,
        m: &Reality,
        layer: Layer,
    ) -> Result<Vec<String>, Stop> {
        let cone = self.walk_cone(m);
        let axes = self.walk_axes(m, &cone);
        self.layers.timeline = Some(cone);
        let set = &self.layer_data(layer)?.axes;
        Ok(axes.into_iter().filter(|a| !set.contains_key(a)).collect())
    }

    /// The option axis `axis` takes in context `ctx`: a combination of the ask's fan-out or
    /// an axis pin (refcore's `axis_option`). L §5.5.
    ///
    /// # Errors
    ///
    /// `NotBuilt` for an axis the context sets no option of, noted in `unset_axis`: read
    /// outside the ask's line (its `law`, `as known` or `with` pins, which refcore reads
    /// without the axes, its interpreter guard), or by an `explain`'s derivation outside its
    /// pins, which then fans out over it; `ENGINE-INVARIANT` for a freed layer.
    pub(super) fn axis_option(&mut self, axis: &str, ctx: Ctx) -> Result<Value, Stop> {
        let option = if ctx.layer.is_base() {
            None
        } else {
            self.layer_data(ctx.layer)?.axes.get(axis).cloned()
        };
        let Some(name) = option else {
            self.unset_axis = Some(axis.to_owned());
            return Err(Stop::NotBuilt(UNSET_AXIS));
        };
        Ok(Value::Key(KeyVal::Key {
            index: axis.to_owned(),
            name,
        }))
    }

    /// Context `ctx` with each axis of `combination` at its option: one combination of an
    /// ask's fan-out (L §5.5).
    ///
    /// # Errors
    ///
    /// `ENGINE-INVARIANT` for a freed layer.
    pub(crate) fn with_options(
        &mut self,
        ctx: Ctx,
        combination: &[(String, String)],
    ) -> Result<Ctx, Stop> {
        let mut data = self.layer_data(ctx.layer)?.clone();
        for (axis, option) in combination {
            data.axes.insert(axis.clone(), option.clone());
        }
        let layer = self.intern(data)?;
        Ok(Ctx { layer, ..ctx })
    }

    /// The items the walk's readers reach, once computed; the caller puts it back in
    /// `layers.timeline` when done (E §3.1 step 5, §3.3).
    fn walk_cone(&mut self, m: &Reality) -> BTreeSet<Node> {
        match self.layers.timeline.take() {
            Some(cone) => cone,
            None => timeline_cone(m),
        }
    }

    /// The context of a `solve` step: `ctx` with `item` at `keys` pinned to `value`, listed
    /// nowhere, in a layer inside the pins in force and outside every pin written in F, so
    /// the item's other pins still hold at its other cells (L §5.18: "only that cell is
    /// pinned"; L §4.6's cascade, tally 2.1.7 R4, #120; refcore's `m_solve_value`).
    ///
    /// # Errors
    ///
    /// `ENGINE-INVARIANT` for a freed layer.
    pub(super) fn solve_step(
        &mut self,
        (item, keys): (&str, &[KeyVal]),
        value: Value,
        ctx: Ctx,
    ) -> Result<Ctx, Stop> {
        let mut data = self.layer_data(ctx.layer)?.clone();
        let depth = data.next_layer()?;
        data.pins.push(Pinned {
            solve: true,
            item: item.to_owned(),
            keys: keys.iter().cloned().map(Some).collect(),
            fields: Vec::new(),
            value: Ok(value),
            text: String::new(),
            layer: depth,
            tied: None,
        });
        let layer = self.intern(data)?;
        Ok(Ctx { layer, ..ctx })
    }

    /// Opens a scope of context `inside`: its layer's cells stay while it is open (P §3.5),
    /// and its reads of the walk read the timeline of its world and of the pins its walk
    /// reaches (E §3.3).
    ///
    /// # Errors
    ///
    /// `NotBuilt` for a decision's running read that would change timeline;
    /// `ENGINE-INVARIANT` for a freed layer.
    pub(crate) fn open_layer(&mut self, m: &Reality, inside: Ctx) -> Result<(), Stop> {
        self.enter_timeline(m, inside)?;
        self.layers.open.push(inside.layer);
        Ok(())
    }

    /// Leaves the scope that holds `layer` without freeing anything: a read unwound past the
    /// counted depth through it, and its replay needs the layer's cells (R-16); the timeline
    /// before it is back.
    ///
    /// # Errors
    ///
    /// `ENGINE-INVARIANT` for a scope closed out of order.
    pub(crate) fn leave_layer(&mut self, layer: Layer) -> Result<(), Stop> {
        if self.layers.open.pop() != Some(layer) {
            return Err(invariant("a layer's scope closed out of order"));
        }
        self.leave_timeline()
    }

    /// Ends the scope that holds `layer`, whose read stopped with `stop` if it stopped:
    /// closed, or, where the read unwound past the counted depth, left with its cells kept
    /// until the outermost read ends (R-16, P §3.5).
    ///
    /// # Errors
    ///
    /// As [`Engine::close_layer`].
    pub(crate) fn end_layer(&mut self, layer: Layer, stop: Option<&Stop>) -> Result<(), Stop> {
        if !matches!(stop, Some(Stop::Deep)) {
            return self.close_layer(layer);
        }
        self.leave_layer(layer)?;
        if !self.layers.kept.contains(&layer) {
            self.layers.kept.push(layer);
        }
        Ok(())
    }

    /// Closes the scope that holds `layer`: every layer no open scope holds is freed with its
    /// cells and the timelines kept under it (P §3.2, §3.5: freed when its `as if` or
    /// `solve` step ends).
    ///
    /// # Errors
    ///
    /// `ENGINE-INVARIANT` for a scope closed out of order; `ENGINE-INVARIANT asks move no
    /// money: …` for a freed timeline's walk whose entries changed.
    pub(crate) fn close_layer(&mut self, layer: Layer) -> Result<(), Stop> {
        self.leave_layer(layer)?;
        self.free_layers()
    }

    /// Ends an outermost read: the layers its unwinding kept are let go, to be freed at the
    /// next scope's end that no scope holds them past (R-16, P §3.5). Nothing is freed here: a
    /// read may hand back a layer it has just made, such as an ask's `with` pins', which its
    /// caller opens next.
    pub(super) fn release_kept(&mut self) {
        self.layers.kept.clear();
    }

    /// Frees every layer that no open scope, no scope a read unwound through and no cell on
    /// the work stack holds, with its cells and the timelines kept under it (P §3.5).
    fn free_layers(&mut self) -> Result<(), Stop> {
        let mut holders: BTreeSet<u32> = BTreeSet::new();
        for layer in self.layers.open.iter().chain(&self.layers.kept) {
            holders.insert(layer.number());
        }
        for task in &self.work {
            holders.insert(task.ctx.layer.number());
        }
        let mut held = Vec::with_capacity(holders.len());
        for number in &holders {
            held.push(self.layer_data(Layer(*number))?);
        }
        let mut freed = BTreeSet::new();
        for (number, data) in self.layers.unnamed(&holders) {
            if !held.iter().any(|o| data.within(o)) {
                freed.insert(number);
            }
        }
        if freed.is_empty() {
            return Ok(());
        }
        self.layers
            .slots
            .retain(|number, _| !freed.contains(number));
        self.layers
            .trimmed
            .retain(|(_, from, _), to| !freed.contains(from) && !freed.contains(&to.number()));
        self.layers
            .walk_pins
            .retain(|from, to| !freed.contains(from) && !freed.contains(&to.number()));
        let contexts = self.ids.free(&freed);
        self.cells.free(&contexts);
        self.free_aside(&freed, &contexts);
        self.free_timelines(&freed)
    }
}

/// The world scenario `id` names in reality `m`: the model's, one of its stack's (L §6.4).
///
/// # Errors
///
/// `NotBuilt` for a scenario of another stack, which the run answers in the reality holding
/// it (refcore's `make_cross`): not built.
pub(crate) fn world_named(m: &Reality, id: &str) -> Result<World, Stop> {
    m.scenarios.world(id, &m.header.id).ok_or(Stop::NotBuilt(
        "a world on another stack of scenarios than the ask's (refcore's cross evaluation)",
    ))
}

/// Whether def `def`'s header key ranges over an event kind, a subkind's included (refcore's
/// `keyed_by_movement`; a subkind's spec is its root's). A def's key can't range over an
/// observed input's rows (`LOAD-KEY`), so a kind is the one case. L §5.6, §5.19.
fn keyed_by_movement(m: &Reality, def: &str) -> bool {
    let Some(info) = m.defs.get(def) else {
        return false;
    };
    for bind in &info.binds {
        let Domain::Kind(kind) = &bind.domain else {
            continue;
        };
        if m.kinds.get(kind).is_some_and(|k| k.spec == KindSpec::Event) {
            return true;
        }
    }
    false
}

/// Whether expression `e` of an ask's line may read the item `item`: an item it names reaches
/// it, or `e` reads the walk, a movement or a kind's members, which may read any. L §5.18;
/// E §3.2.
pub(crate) fn may_read(m: &Reality, e: &Expr, item: &str) -> bool {
    let mut work = vec![e];
    while let Some(x) = work.pop() {
        let walked = matches!(
            x,
            Expr::Bal(_)
                | Expr::Flows(_)
                | Expr::Value(_)
                | Expr::Covered(_)
                | Expr::LegOf(..)
                | Expr::AsIf(..)
        );
        let mut found = crate::load::expr_binds(x).into_iter().any(
            |bind| matches!(&bind.domain, Ranges::Name { id, .. } if m.indexes.place(id).is_none()),
        );
        if let Expr::Name(name) = x {
            found = match item_node(m, name) {
                Some(node) => reaches_item(m, &node, item),
                None => matches!(
                    m.names.kind(name),
                    Some(NameKind::Place | NameKind::Move | NameKind::Fill)
                ),
            };
        } else if let Expr::Call(call) = x
            && m.bands.contains(&call.name)
        {
            found = reaches_item(m, &Node::new(NodeKind::Band, &call.name), item);
        } else if let Expr::Post(base, posts) = x
            && let Expr::Name(name) = &**base
        {
            // a field of a variable: a movement's, or a thing's
            let field = posts.iter().any(|p| matches!(p, Postfix::Field(_)));
            found = field && m.names.kind(name).is_none();
        }
        if walked || found {
            return true;
        }
        work.extend(expr_parts(x));
    }
    false
}

/// Whether the def at `from` reaches the item `item`, as the graph's edges tell; an item the
/// graph has no node for is kept, as reached (E §3.2: a cell is keyed by the pins it reads).
fn reaches_item(m: &Reality, from: &Node, item: &str) -> bool {
    match item_node(m, item) {
        Some(to) => m.graph.reaches(from, &to),
        None => true,
    }
}

/// Whether the def at `from` can read a pin of the whole item `item` made outside it: it
/// reaches the item by a read that isn't inside a `solve` for the item, whose own step pins it
/// there (L §5.18, §4.6 step 2; E §3.2: a cell is keyed by the pins it reads).
fn reads_past_solves(m: &Reality, from: &Node, item: &str) -> bool {
    let Some(to) = item_node(m, item) else {
        return true;
    };
    let mut seen = BTreeSet::new();
    let mut stack = vec![from];
    while let Some(next) = stack.pop() {
        if *next == to {
            return true;
        }
        if let Some(reads) = m.graph.edges.get(next)
            && seen.insert(next)
        {
            let inside = solved_only(m, next, item);
            for read in reads.keys() {
                if !inside
                    .as_ref()
                    .is_some_and(|names| names.contains(&read.id))
                {
                    stack.push(read);
                }
            }
        }
    }
    false
}

/// The names the def at `at` reads only in the two sides of its rules' `solve … for item`, the
/// whole item; none for another node, and where the def holds a form whose names aren't walked,
/// so that every read of it counts. L §5.18, §5.11.
fn solved_only(m: &Reality, at: &Node, item: &str) -> Option<BTreeSet<String>> {
    let def = m.defs.get(&at.id).filter(|_| at.kind == NodeKind::Def)?;
    let mut inside: Vec<&Expr> = Vec::new();
    let mut outside: Vec<&Expr> = Vec::new();
    for bind in &def.decl.binds {
        if bind.on.is_some() || bind.over.is_some() || matches!(bind.domain, Ranges::Range(_)) {
            return None;
        }
        outside.extend(&bind.filter);
    }
    if let Some(LawDate::Expr(e)) = &def.at {
        outside.push(e);
    }
    for version in def.rules.iter().flat_map(|(_, versions)| versions) {
        outside.extend(&version.rule.when);
        match &version.rule.value {
            RuleValue::Hole(_) => {}
            RuleValue::Expr(e) => outside.push(e),
            RuleValue::Solve(solve) => {
                if let Step::Ref(e) = &solve.unit {
                    outside.push(e);
                }
                if matches!(&solve.target, Expr::Name(name) if name == item) {
                    inside.extend([&solve.left, &solve.right]);
                } else {
                    outside.extend([&solve.left, &solve.right, &solve.target]);
                }
            }
        }
    }
    let mut names = BTreeSet::new();
    for e in inside {
        names.extend(names_in(e).into_iter().map(str::to_owned));
    }
    for e in outside {
        for name in names_in(e) {
            names.remove(name);
        }
    }
    Some(names)
}

/// Whether item `item` is in the timeline's cone `cone`; an item the graph has no node for is
/// taken as in it.
fn in_cone(m: &Reality, cone: &BTreeSet<Node>, item: &str) -> bool {
    match item_node(m, item) {
        Some(node) => cone.contains(&node),
        None => true,
    }
}

/// The graph's node of an input, a def or a band named `item`; none for another name.
fn item_node(m: &Reality, item: &str) -> Option<Node> {
    let kind = match m.names.kind(item)? {
        NameKind::Input => NodeKind::Input,
        NameKind::Def => NodeKind::Def,
        NameKind::Band => NodeKind::Band,
        NameKind::Unit
        | NameKind::Kind
        | NameKind::Index
        | NameKind::Axis
        | NameKind::Place
        | NameKind::Fill
        | NameKind::Move
        | NameKind::Version
        | NameKind::Ask
        | NameKind::Source
        | NameKind::Cut => return None,
    };
    Some(Node::new(kind, item))
}

/// Which of `hits`, pins that hold at one cell or one field of it, wins: the innermost layer,
/// then the narrower pin; two still tied hold at once, refused at the cell (refcore's
/// `best_pin`; tally 2.1.7 R4). L §4.6's cascade, §5.11.
fn winner((item, keys): (&str, &[KeyVal]), hits: &[&Pinned]) -> Result<usize, Stop> {
    let top = hits.iter().map(|p| p.layer).max();
    let inner: Vec<&Pinned> = hits
        .iter()
        .copied()
        .filter(|p| Some(p.layer) == top)
        .collect();
    let mut best = hits
        .iter()
        .enumerate()
        .filter(|(_, p)| Some(p.layer) == top && p.inside_all(&inner));
    match (best.next(), best.next(), inner.as_slice()) {
        (Some((at, pin)), None, _) => match &pin.tied {
            Some(earlier) => Err(conflict(earlier, &pin.text, item, keys)),
            None => Ok(at),
        },
        (_, _, [first, second, ..]) => Err(conflict(&first.text, &second.text, item, keys)),
        (_, _, _) => Err(invariant("pins that hold with no narrowest")),
    }
}

/// Whether the part of type `ty` at `path` of a record pinned by `hits` takes anything from
/// what the item is with no pin: a field no pin holds for. L §5.11.
fn is_open(hits: &[Pinned], (ty, path): (&Ty, &[String])) -> bool {
    if hits.iter().any(|p| path.starts_with(&p.fields)) {
        return false;
    }
    let Ty::Record(types) = ty else {
        return true;
    };
    if !hits.iter().any(|p| p.fields.starts_with(path)) {
        return true;
    }
    types.iter().any(|(name, field_ty)| {
        let at = [path, core::slice::from_ref(name)].concat();
        is_open(hits, (field_ty, &at))
    })
}

/// The part of type `ty` at `path` of record `item` at `keys`, whose fields `hits` pin: the pin
/// that holds for it, which `used` then names, else that part of `base`, what the item is with
/// none; a record some pin lies inside of, field by field, as deep as its type is written
/// (refcore's `field_pins`, its `build`). L §5.11, §3.1.
///
/// # Errors
///
/// The refusal pinned there, any field's where the record is read whole, which takes them all;
/// a field read of `none`.
fn split(
    (item, keys): (&str, &[KeyVal]),
    hits: &[Pinned],
    (ty, path): (&Ty, &[String]),
    base: Option<&Value>,
    used: &mut Vec<usize>,
) -> Result<Value, Stop> {
    let inside = hits
        .iter()
        .any(|p| p.fields.len() > path.len() && p.fields.starts_with(path));
    if inside && let Ty::Record(types) = ty {
        let mut out = Vec::with_capacity(types.len());
        for (name, field_ty) in types {
            let at = [path, core::slice::from_ref(name)].concat();
            let value = split((item, keys), hits, (field_ty, &at), base, used)?;
            out.push((name.clone(), value));
        }
        return Ok(Value::Record(out));
    }
    let lost = || invariant("a field no pin and no read gives");
    let (at, holding): (Vec<usize>, Vec<&Pinned>) = hits
        .iter()
        .enumerate()
        .filter(|(_, p)| path.starts_with(&p.fields))
        .unzip();
    let (mut value, depth) = if holding.is_empty() {
        (base.ok_or_else(lost)?.clone(), 0)
    } else {
        let won = winner((item, keys), &holding)?;
        let pin = holding.get(won).ok_or_else(lost)?;
        used.push(*at.get(won).ok_or_else(lost)?);
        let value = pin.value.clone().map_err(Stop::Refused)?;
        (value, pin.fields.len())
    };
    for name in path.iter().skip(depth) {
        if let Value::Hole(hole) = &value {
            return Ok(Value::Hole(hole.plain()));
        }
        if value == Value::None {
            let figure = crate::read::origin(item, keys);
            let message = format!("{figure} is none here: a field read of it");
            return Err(refuse(Run::None, message));
        }
        let Value::Record(fields) = value else {
            return Err(lost());
        };
        let field = fields.into_iter().find(|(field, _)| field == name);
        (_, value) = field.ok_or_else(lost)?;
    }
    Ok(value)
}

/// `RUN-CONFLICT pins <a> and <b> both hold for <x>[k]`: two pins of one layer, neither
/// narrower, hold for one cell, whose keys only the run gives (L §4.6's cascade, §8.4; tally
/// 2.1.7 R4).
fn conflict(a: &str, b: &str, item: &str, keys: &[KeyVal]) -> Stop {
    refuse(
        Run::Conflict,
        format!(
            "pins {a} and {b} both hold for {}",
            crate::read::origin(item, keys)
        ),
    )
}

/// Every item the walk's readers reach: the moves, their days, the places, the prices, the
/// parts and the fills, with all they read (E §3.1 step 5, §3.3).
fn timeline_cone(m: &Reality) -> BTreeSet<Node> {
    let mut seen = BTreeSet::new();
    let mut stack: Vec<&Node> = m
        .graph
        .edges
        .keys()
        .filter(|n| WALKERS.contains(&n.kind))
        .collect();
    while let Some(next) = stack.pop() {
        if let Some(reads) = m.graph.edges.get(next) {
            for target in reads.keys() {
                if seen.insert(target.clone()) {
                    stack.push(target);
                }
            }
        }
    }
    seen
}

#[cfg(test)]
mod tests {
    use super::{Ctx, LayerData, Layers, Pinned};
    use crate::model::KeyVal;
    use crate::model::Value;
    use crate::time::Day;
    use std::collections::BTreeSet;

    /// Chains of `solve`s for one item: `own` reads it nowhere else; `mid`, between the links
    /// of `far`, reads the step of the link after it; each link of `gate` does, in its `when`.
    const CHAINS: &str = r#"model chains
  tally 2
  on 2026-12-31
  start 2026-01-01
  end 2026-12-31

source s "invented"
index ns = 1..200
input x: num
input y: num

def own[n in ns]: num at reader
  rule base = y
  rule next beats base v v = solve x == own[n - 1] for x in [0, 9] to 0.01 when pos(n) > 1
def mid[n in ns]: num = far[n] + x at reader
def far[n in ns]: num at reader
  rule base = y
  rule next beats base v v = solve x + x == mid[n - 1] for x in [0, 9] to 0.01 when pos(n) > 1
def gate[n in ns]: num at reader
  rule base = y
  rule next beats base v v = solve x == gate[n - 1] for x in [0, 9] to 0.01 when pos(n) > 1 and x < y + y

ask q: own[1] law 2026-06-30

version v
  cite s
  governs always
  known 2025-12-01
  x = 1 "s"
  y = 2 "s"
"#;

    /// The value of link `link` of chain `def`, the layers its evaluation made (one a `solve`
    /// step) and the layers live after it.
    fn chain(def: &str, link: i64) -> (Value, u32, usize) {
        let files = crate::syntax::parse_reality(&[crate::api::Source {
            path: "chains.tally".to_owned(),
            text: CHAINS.to_owned(),
        }])
        .expect("parses");
        let m = crate::load::load(files).expect("loads");
        let info = m.defs.get(def).expect("the def");
        let law = Day::from_ymd(2026, 6, 30).expect("a day");
        let mut engine = crate::eval::Engine::new(m.on);
        let value = engine
            .read_def(&m, info, &[KeyVal::Int(link)], Ctx::new(Some(law), m.on))
            .expect("a value");
        (value, engine.layers.made, engine.layers.slots.len())
    }

    /// A fee of 1.00 PLN in force from January, 2.00 PLN from March, 3.00 PLN from May.
    const WORDINGS: &str = r#"model wordings
  tally 2
  on 2026-12-01
  start 2026-01-01
  end 2026-12-31

source s "invented"

unit PLN: currency minor 0.01

input fee: money PLN

version v1
  cite s
  governs 2026-01-01..
  known 2026-01-01
  fee = 1.00 PLN

version v3
  cite s
  governs 2026-03-01..
  known 2026-03-01
  replace fee = 2.00 PLN

version v5
  cite s
  governs 2026-05-01..
  known 2026-05-01
  replace fee = 3.00 PLN
"#;

    #[test]
    fn each_wording_pin_around_a_read_is_a_test_of_its_own() {
        // L §4.6 step 1: a row counts where it entered into force by the day of every pin
        // around the read, so the order the pins nest in decides nothing; each is listed
        let january = "wording 2026-01-15 for [fee]";
        let march = "wording 2026-03-15 for [fee]";
        let both = [
            format!("(fee as if {{{january}}}) as if {{{march}}}"),
            format!("(fee as if {{{march}}}) as if {{{january}}}"),
            format!("fee as if {{{january}}} with {march}"),
            format!("fee as if {{{march}}} with {january}"),
        ];
        for ask in both {
            let text = format!("{WORDINGS}\nask q: {ask} law 2026-08-01\n");
            let given = crate::api::Given {
                path: "wordings.tally".to_owned(),
                bytes: Some(text.into_bytes()),
            };
            let every = crate::api::Request::new(crate::api::Asks::Every);
            let answer = crate::api::run(crate::api::Files::new(vec![given]), &every);
            assert_eq!(
                answer.expect("an answer").lines(),
                [
                    "q: 1.00 PLN".to_owned(),
                    format!("  pinned: {january}"),
                    format!("  pinned: {march}"),
                    "  law date 2026-08-01, cut 2026-12-01".to_owned(),
                ],
                "{ask}"
            );
        }
    }

    #[test]
    fn a_chain_of_solves_computes_each_link_once() {
        // L §4.6 step 2: a link's `x` is its own solve's, so no outer step's pin keys its cell
        let (_, a_link, _) = chain("own", 2);
        assert!(
            a_link <= 14,
            "two ends, the halvings and the centre: {a_link}"
        );
        for (def, link, times) in [("own", 5, 4), ("own", 20, 19), ("far", 10, 9)] {
            let (value, made, live) = chain(def, link);
            assert_eq!(
                value,
                chain(def, 1).0,
                "{def}[{link}]: the first link's value"
            );
            let most = chain(def, 2).1.checked_mul(times).expect("a small count");
            assert!(
                made <= most,
                "{def}[{link}]: {made} steps, {most} at a link's each"
            );
            assert_eq!(live, 1, "the base alone outlives the read");
        }
        let (_, made, _) = chain("own", 100);
        assert!(
            made < 3000,
            "past the counted depth, 100 links: {made} steps"
        );
    }

    #[test]
    fn a_solve_steps_pin_stays_where_the_def_reads_it_outside_its_own_solve() {
        // `gate` reads `x` in its `when`, so each link is computed under each step above it
        let (_, two, _) = chain("gate", 2);
        let (value, four, live) = chain("gate", 4);
        assert_eq!(value, chain("gate", 1).0, "the first link's value");
        let squared = two.checked_mul(two).expect("a small count");
        assert!(four > squared, "{four} steps, {two} a link");
        assert_eq!(live, 1, "every layer made is freed, none left to look at");
    }

    /// The layer a recurrence opens `n` scopes deep: one cell pinned at each depth.
    fn nested(n: u32) -> LayerData {
        let mut data = LayerData::default();
        for layer in 1..=n {
            data.pin(Pinned {
                solve: true,
                item: "x".to_owned(),
                keys: vec![Some(KeyVal::Int(i64::from(layer)))],
                fields: Vec::new(),
                value: Ok(Value::int(i64::from(layer))),
                text: String::new(),
                layer,
                tied: None,
            });
        }
        data
    }

    /// The layers live when the scope `n` deep closes, each scope outside it holding its own,
    /// and the numbers those scopes name.
    fn closing(n: u32) -> (Layers, BTreeSet<u32>) {
        let mut layers = Layers::default();
        layers
            .slots
            .extend((1..=n).map(|depth| (depth, nested(depth))));
        (layers, (1..n).collect())
    }

    #[test]
    fn a_scopes_end_compares_its_own_layer_alone() {
        // P §3.5: the layers open scopes name are held by them; comparing each with each made
        // a recurrence n deep cost n to the fifth
        for n in [10, 100, 200] {
            let (layers, holders) = closing(n);
            let unnamed = layers.unnamed(&holders);
            let numbers: Vec<u32> = unnamed.iter().map(|(number, _)| *number).collect();
            assert_eq!(numbers, [n], "{n} deep: one layer compared, the one closed");
        }
    }

    #[test]
    fn a_pin_is_compared_with_the_pins_of_its_own_depth() {
        let data = nested(200);
        let compared = data.pins.iter().flat_map(|pin| data.at_depth(pin.layer));
        assert_eq!(compared.count(), 200, "one comparison a pin, not 200");
        assert!(data.at_depth(201).is_empty(), "no pin past the deepest");
        assert!(nested(60).within(&data), "a layer outside lies within it");
        assert!(!data.within(&nested(60)), "and not the other way");
        assert!(data.same(&nested(200)), "the same pins");
    }
}
