//! A leg's ends in the walk: refused or a hole, kept at each place the leg names; and the legs a walk refused, each with its point.
//! Spec: E §4.2 step 5 (a refused leg refuses its places to each one's next reading; holes in
//! the walk); L §8 (Refusals outrank holes, tally 2.1.8; What a result reads: a movement meets
//! the legs refused by its own booking), §5.19, §8.1.
//! Twin: engine/tools/refcore/walk.py (`leg_bad`, `pbad`, `act`'s `legq` and `perm`; its
//! `bad_legs`).
//! Invariants: a refused leg is kept at its unit, else its place's, else every unit of a
//! place of unit `any`; one whose day is a hole or refused is ended by no reading; a walk's
//! refused legs only grow, in the order of their points.

use std::collections::{BTreeMap, BTreeSet};

use super::day::ends;
use super::instance::LegVal;
use super::point::At;
use super::state::{ALL, Change, Ent, Walk};
use crate::base::Refusal;
use crate::eval::Collected;
use crate::model::Reality;
use crate::syntax::Stop;

/// Why a leg or an attribute is refused: its refusal, and what that rests on, which every read
/// it reaches lists (L §8.2 One read set; tally 2.3.2, ruling 43). E §4.2 step 5.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Refused {
    /// The refusal.
    pub refusal: Refusal,
    /// What its evaluation read: a day's sign rule, the balance it tested.
    pub read: Collected,
}

/// The legs a walk refused, by (movement, leg), each with its refusal and the point it was
/// refused at. E §4.2 step 5; L §8 What a result reads.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct RefusedLegs {
    /// Each refused leg.
    legs: BTreeMap<(String, String), (At, Refused)>,
    /// Their keys by what the movement is of: a move, an observed input, or the pads.
    by: BTreeMap<String, Vec<(String, String)>>,
    /// What the movement of each is of, in the order they were refused.
    order: Vec<String>,
}

/// Which legs are refused, each by its movement and its name, with what refused it: what a
/// movement's cell that reaches them is named by. E §3.2; L §8 What a result reads.
pub(crate) type RefusedSet = BTreeSet<(String, String, String)>;

impl RefusedLegs {
    /// Leg `leg` of movement `movement` refused at `at`; one refused before keeps the point it
    /// was first refused at. E §4.2 step 5.
    pub(super) fn put(&mut self, (movement, leg): (&str, &str), at: At, why: &Refused) {
        let key = (movement.to_owned(), leg.to_owned());
        if let Some((_, known)) = self.legs.get_mut(&key) {
            known.clone_from(why);
            return;
        }
        let by = self.by.entry(moved_by(movement).to_owned());
        by.or_insert_with(Vec::new).push(key.clone());
        self.order.push(moved_by(movement).to_owned());
        self.legs.insert(key, (at, why.clone()));
    }

    /// Whether leg `key` is refused. E §4.2 step 5.
    pub(crate) fn holds(&self, key: &(String, String)) -> bool {
        self.legs.contains_key(key)
    }

    /// The refusal of leg `leg` of movement `movement`, if it is refused. E §4.2 step 5.
    pub(super) fn of(&self, movement: &str, leg: &str) -> Option<&Refused> {
        // most walks refuse nothing, and this is asked of every booking
        if self.legs.is_empty() {
            return None;
        }
        self.before(&(movement.to_owned(), leg.to_owned()), None)
    }

    /// The refusal of leg `key`, where it was refused before point `before`, or at all with
    /// none. L §8 What a result reads.
    pub(super) fn before(&self, key: &(String, String), before: Option<At>) -> Option<&Refused> {
        let (at, why) = self.legs.get(key)?;
        before.is_none_or(|b| *at < b).then_some(why)
    }

    /// Which legs of what `of` names were refused before point `before`, or at all with none.
    /// L §8 What a result reads.
    pub(super) fn among(&self, of: &BTreeSet<String>, before: Option<At>) -> RefusedSet {
        let keys = of.iter().filter_map(|by| self.by.get(by)).flatten();
        keys.filter_map(|key| {
            let why = self.before(key, before)?;
            Some((key.0.clone(), key.1.clone(), why.refusal.text()))
        })
        .collect()
    }

    /// What the movements are of whose legs were refused after the first `known`. E §4.2 step 5.
    pub(super) fn since(&self, known: usize) -> BTreeSet<String> {
        self.order.iter().skip(known).cloned().collect()
    }

    /// How many there are. E §4.2 step 5.
    pub(super) fn count(&self) -> usize {
        self.legs.len()
    }

    /// Why each refused leg is. E §4.2 step 5.
    pub(crate) fn by_leg(&self) -> BTreeMap<(String, String), Refused> {
        self.legs
            .iter()
            .map(|(key, (_, why))| (key.clone(), why.clone()))
            .collect()
    }
}

/// What a movement is of, by its id: the move or the observed input its keys follow, or the
/// pads ([`PADS`]). L §5.14, §5.19, §6.1.
fn moved_by(movement: &str) -> &str {
    movement
        .find(['[', ':'])
        .and_then(|end| movement.get(..end))
        .unwrap_or(movement)
}

/// The kind of the pads, whose movements' ids it starts (L §6.1).
pub(super) const PADS: &str = "pads";

impl Walk {
    /// A refused leg: its places refused from here to each one's next reading; a leg whose
    /// amount is refused has no unit of its own, so it is kept at its place's unit, where that
    /// reading ends it, or at every unit of a place of unit `any` (refcore's `leg_bad`). E §4.2
    /// step 5; L §8 (Refusals outrank holes, tally 2.1.8).
    pub(crate) fn leg_bad(
        &mut self,
        m: &Reality,
        (movement, lg, read): (&str, &LegVal, &Collected),
        err: &Refusal,
        at: At,
    ) -> Result<(), Stop> {
        self.leg_refused(
            m,
            (movement, lg, read),
            &Ent::new(at, Change::Bad(err.clone())),
        )
    }

    /// A refused leg's entry `like`, a dated refusal or one no reading ends, at each place it
    /// names, in its unit or its place's, with the pins its movement's evaluation `read` took:
    /// a refusal rests on the reads that refused it, so a pin nothing it read isn't listed
    /// under it (refcore's `leg_bad`, its kind, and `add`; L §8.2 One read set, 208.2 on
    /// #241). E §4.2 step 5.
    fn leg_refused(
        &mut self,
        m: &Reality,
        (movement, lg, read): (&str, &LegVal, &Collected),
        like: &Ent,
    ) -> Result<(), Stop> {
        let pins = refusal_read(read);
        for p in ends(lg) {
            let own = m.things.get(p).and_then(|t| m.place_unit(t));
            let unit = lg
                .unit
                .clone()
                .or(own)
                .filter(|u| u != "any")
                .unwrap_or_else(|| ALL.to_owned());
            let mut ent = like.clone();
            ent.mv = Some(movement.to_owned());
            ent.coll.clone_from(&pins);
            self.add(m, p, &unit, ent)?;
        }
        Ok(())
    }

    /// A refused movement's leg whose day is a hole or refused: it may fall after any reading,
    /// so no reading ends its places' refusal, as a hole day's hole (refcore's `leg_bad`,
    /// `pbad`). L §8, §5.19; E §4.2 Holes in the walk.
    pub(super) fn leg_bad_undated(
        &mut self,
        m: &Reality,
        (movement, lg, read): (&str, &LegVal, &Collected),
        err: &Refusal,
        at: At,
    ) -> Result<(), Stop> {
        self.leg_refused(
            m,
            (movement, lg, read),
            &Ent::new(at, Change::PermBad(err.clone())),
        )
    }

    /// A hole movement's leg: a hole at both its places (refcore's `act`, `legq` and
    /// `perm`). E §4.2 Holes in the walk.
    pub(super) fn hole_ends(
        &mut self,
        m: &Reality,
        (movement, lg): (&str, &LegVal),
        at: At,
        change: &Change,
        coll: &Collected,
    ) -> Result<(), Stop> {
        let unit = lg.unit.clone().unwrap_or_else(|| ALL.to_owned());
        for p in ends(lg) {
            let mut ent = Ent::new(at, change.clone());
            ent.mv = Some(movement.to_owned());
            ent.coll = Some(coll.clone());
            self.add(m, p, &unit, ent)?;
        }
        Ok(())
    }
}

/// What a refused leg's movement rests on, `read` what its evaluation met: a refusal rests on
/// the reads that refused it, so its places' entry lists every entry they gave like a value's,
/// its pins, its assumptions and its register's `unfulfilled:` lines, and a pin nothing it
/// read isn't (refcore's `add`, a `bad` entry's `mv.coll`); none where it took none. L §8.2
/// One read set (208.2, N2 and P35 on #241).
pub(super) fn refusal_read(read: &Collected) -> Option<Collected> {
    read.has_entries().then(|| read.clone())
}

#[cfg(test)]
mod tests {
    use super::{Refused, RefusedLegs};
    use crate::base::{Code, Refusal, Run};
    use crate::eval::Collected;
    use crate::time::Day;
    use crate::walk::At;
    use std::collections::BTreeSet;

    #[test]
    fn a_refused_leg_keeps_the_point_it_was_first_refused_at() {
        let day = |d| Day::from_ymd(2027, 2, d).expect("a day");
        let no = |text: &str| Refused {
            refusal: Refusal::new(Code::Run(Run::Place), text.to_owned()),
            read: Collected::default(),
        };
        let mut legs = RefusedLegs::default();
        legs.put(("op[2027-02]", "cash"), At::end(day(1)), &no("first"));
        legs.put(("pads:rd:x@y", "cash"), At::end(day(5)), &no("a pad"));
        legs.put(("op[2027-02]", "cash"), At::end(day(9)), &no("again"));
        let key = ("op[2027-02]".to_owned(), "cash".to_owned());
        let named =
            |ids: &[&str]| -> BTreeSet<String> { ids.iter().map(|id| (*id).to_owned()).collect() };
        assert!(legs.holds(&key), "held");
        assert_eq!(legs.count(), 2, "two legs");
        assert_eq!(legs.before(&key, None), Some(&no("again")), "the last word");
        assert_eq!(
            legs.before(&key, Some(At::end(day(1)))),
            None,
            "at its own point"
        );
        assert_eq!(
            legs.before(&key, Some(At::end(day(2)))),
            Some(&no("again")),
            "from the first point on"
        );
        let which = |of: &[&str], before| -> Vec<(String, String)> {
            let set = legs.among(&named(of), before);
            set.into_iter().map(|(mv, _, why)| (mv, why)).collect()
        };
        let op = ("op[2027-02]".to_owned(), "RUN-PLACE again".to_owned());
        let pad = ("pads:rd:x@y".to_owned(), "RUN-PLACE a pad".to_owned());
        assert_eq!(which(&["op"], None), vec![op.clone()], "by the move");
        assert_eq!(
            which(&["op", "pads"], None),
            [op.clone(), pad],
            "and the pads"
        );
        assert_eq!(
            which(&["op", "pads"], Some(At::end(day(5)))),
            [op],
            "before the pad's point"
        );
        assert_eq!(which(&["o"], None), [], "a whole name only");
        assert_eq!(
            legs.by_leg().get(&key),
            Some(&no("again")),
            "as a plain map"
        );
    }
}
