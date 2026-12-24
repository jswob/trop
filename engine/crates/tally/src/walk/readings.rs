//! A reading applied at its instant, and the sign rule's groups: the day's first batch, a decision's legs, the closing readings, and what each refuses.
//! Spec: E §4.2 step 0 (readings at the start of the day), step 4 (readings at the end of the
//! day), step 5 (the sign rule at its points; a reading's own place tested at its point; an
//! anchor books no leg); L §5.10 (the sign rule and its three points; `RUN-PLACE`), §5.19
//! (`opening` always anchors), §4.6 (a reading's instant), §8.4; E §9 item 2 (an opening and
//! a refused leg in the day's worth).
//! Twin: engine/tools/refcore/walk.py (`apply_reading`, its opening; `check_batch`,
//! `check_group`, `reading_group`, `sign_anchor`, `unbook`, `book_leg`'s groups).
//! Invariants: a leg booked in a group is tested with the group, at the balance the group
//! leaves; every place of a group is tested before any leg is taken back, so the order of
//! places changes nothing; a refused leg is taken back at both its ends and refuses its places
//! from the group's point; an anchored place with no leg in the group is refused with its
//! reading's message.

use std::collections::BTreeSet;

use super::agenda::{Mv, Reading};
use super::day::ends;
use super::ends::Refused;
use super::instance::{End, LegVal};
use super::plan::{invariant, qty_value};
use super::point::At;
use super::state::{ALL, Batch, Change, Ent, Group, Taken, Walk};
use crate::base::{Code, Refusal, Run};
use crate::eval::{Collected, Engine};
use crate::model::Reality;
use crate::num::Num;
use crate::syntax::{Sign, Stop};
use crate::time::Day;

/// How a refusal of the sign rule names what broke it (refcore's `check_group` messages).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Broke {
    /// The day's first batch.
    Batch(Day),
    /// A decision's legs, by its instance.
    Decision(String),
    /// The closing readings.
    Closing,
}

impl Engine {
    /// A reading at its point: an `opening` anchors, a `stated` one pads or anchors by its
    /// version's gap role (refcore's `apply_reading`). E §4.2 steps 0 and 4, E §6.1, L §5.19.
    pub(super) fn apply_reading(
        &mut self,
        m: &Reality,
        id: usize,
        at: At,
        reading: &Reading,
    ) -> Result<(), Stop> {
        if reading.input == "opening" {
            self.walk_mut(id)?.apply_opening(m, at, reading)
        } else {
            self.apply_stated(m, id, at, reading)
        }
    }

    /// The sign rule after the day's first batch, its legs taken together: the batch is checked
    /// on its amounts as if none were refused, so one that reads a leg the batch itself refused,
    /// into a thing outside its lifespan say, counts as planned; only then is a leg refused in
    /// it refused for every read of it, the batch's own amounts included (refcore's
    /// `check_batch`, then `settle_batch`). Nothing once the batch is settled. L §5.10, §8 What
    /// a result reads; E §4.2 step 5.
    pub(super) fn check_batch(&mut self, m: &Reality, id: usize, day: Day) -> Result<(), Stop> {
        if self.today(id)?.batch == Batch::Settled {
            return Ok(());
        }
        let held = core::mem::replace(&mut self.today_mut(id)?.batch, Batch::Tested);
        if let Batch::Open(legs) = held {
            self.check_group(
                m,
                id,
                &legs,
                At::batch_end(day),
                Taken::Batch(day),
                &Broke::Batch(day),
            )?;
        }
        self.read_batch(m, id, day)?;
        self.today_mut(id)?.batch = Batch::Settled;
        Ok(())
    }

    /// Reads the plans of the day's first batch again until no leg and no attribute of them is
    /// newly refused, whatever refused the first one. Each round reads them all against what was
    /// refused when it began, so neither a movement's name nor its place in the text decides
    /// what reaches it (refcore's `settle_batch`). A day cut short past the counted depth reads
    /// its round again (R-16). L §5 (ids never order what a rule computes), §8 What a result
    /// reads; E §4.2 step 5.
    pub(super) fn read_batch(&mut self, m: &Reality, id: usize, day: Day) -> Result<(), Stop> {
        loop {
            let refused = self.walk(id)?.refused.count();
            if self.today(id)?.batch_read == Some(refused) {
                return Ok(());
            }
            let late = match self.today(id)?.batch_read {
                None => None,
                Some(known) => Some(self.walk(id)?.refused.since(known)),
            };
            let newly = self.newly_refused(m, id, late.as_ref())?;
            self.today_mut(id)?.batch_read = Some(refused);
            for one in &newly {
                self.refuse_reread(m, id, day, one)?;
            }
        }
    }

    /// The legs and the attributes of the first batch's plans that read a leg or an attribute
    /// refused by now, and aren't refused yet, each with its refusal; attributes are held by
    /// their names, which no leg of their movement has (refcore's `reread`, `attr`). Once the
    /// batch was read, only a plan that itself reads what was refused since, `late`, can differ.
    /// L §8 What a result reads; E §4.2 step 5.
    fn newly_refused(
        &mut self,
        m: &Reality,
        id: usize,
        late: Option<&BTreeSet<String>>,
    ) -> Result<Vec<Reread>, Stop> {
        let mut plans = Vec::new();
        for (act, (at, does)) in self.today(id)?.acts.iter().enumerate() {
            if !at.in_first_batch() {
                break;
            }
            if let Some((mv, leg)) = does.planned() {
                plans.push((act, mv, leg));
            }
        }
        let mut newly = Vec::new();
        for (act, mv, leg) in plans {
            let planned = self.movement(id, mv)?;
            let movement = planned
                .inst()
                .ok_or_else(|| invariant("a booked movement its list lacks"))?;
            if late.is_some_and(|late| !self.reads_a_leg_of(m, &movement.move_id, late)) {
                continue;
            }
            let read = match leg {
                None => self.refused_attrs(m, id, movement)?,
                Some(leg) => {
                    let (_, lg) = planned.leg(leg)?;
                    let refused = &self.walk(id)?.refused;
                    if refused.of(&movement.id, &lg.name).is_some() {
                        continue;
                    }
                    let why = self.refused_by_reads(m, id, (movement, lg))?;
                    why.map(|why| (lg.name.clone(), why)).into_iter().collect()
                }
            };
            for (name, why) in read {
                let key = (movement.id.clone(), name);
                if !self.walk(id)?.refused.holds(&key) {
                    newly.push(Reread {
                        act,
                        leg: leg.map(|leg| (mv, leg)),
                        key,
                        why,
                    });
                }
            }
        }
        Ok(newly)
    }

    /// What reading the batch again refused: from its own booking where that is still to come,
    /// which then books nothing; else from the batch's end, what it booked taken back (refcore's
    /// `settle_batch`). E §4.2 step 5.
    fn refuse_reread(
        &mut self,
        m: &Reality,
        id: usize,
        day: Day,
        one: &Reread,
    ) -> Result<(), Stop> {
        let today = self.today(id)?;
        let key = (one.key.0.as_str(), one.key.1.as_str());
        if one.act >= today.next {
            let (at, _) = today
                .acts
                .get(one.act)
                .ok_or_else(|| invariant("an act the day lacks"))?;
            let at = *at;
            self.walk_mut(id)?.refused.put(key, at, &one.why);
            return Ok(());
        }
        let at = At::batch_end(day);
        let Some((mv, leg)) = one.leg else {
            self.walk_mut(id)?.refused.put(key, at, &one.why);
            return Ok(());
        };
        let planned = self.movement(id, mv)?;
        let (movement, lg) = planned.leg(leg)?;
        let unit = lg.unit.clone().unwrap_or_else(|| ALL.to_owned());
        let walk = self.walk_mut(id)?;
        for p in ends(lg) {
            walk.take_back(m, p, &unit, (&movement.id, lg), Taken::Batch(day))?;
        }
        walk.refuse_leg(m, (&movement.id, lg), &one.why, at)
    }

    /// The sign rule at one of its points: each place tested against the balance the group
    /// leaves, and a place that breaks its kind's rule refused from there with the group's
    /// legs at it, which are taken back; an anchored place with no leg there is refused with
    /// its reading's message (refcore's `check_group`). L §5.10, §8.4, E §4.2 step 5.
    pub(super) fn check_group(
        &mut self,
        m: &Reality,
        id: usize,
        group: &Group,
        at: At,
        taken: Taken,
        broke: &Broke,
    ) -> Result<(), Stop> {
        let mut bad = Vec::new();
        for ((place, unit), legs) in group {
            let st = self.walk(id)?.pstate(m, place, unit, at);
            if let Some(nv) = st.known()
                && breaks(m, place, nv)
            {
                bad.push((place.clone(), unit.clone(), nv.clone(), legs.clone()));
            }
        }
        for (place, unit, nv, legs) in bad {
            let words = self.refusal_words(m, id, broke, (&place, &unit), &legs, &nv)?;
            let err = Refusal::new(Code::Run(Run::Place), words);
            // the test read the place's balance: its register is the refusal's read set, like
            // a value's, its `unfulfilled:` lines too (L §8.2 One read set; B1, P35 on #241)
            let tested = match self.walk(id)?.state(m, &place, &unit, at).1 {
                Some(i) => self.walk_mut(id)?.cum(&place, &unit, i),
                None => Collected::default(),
            };
            if legs.is_empty() {
                // an anchored place with no leg of the group at it: refused from here, with
                // its reading's message (L §8.4; tally 2.1.2)
                let mut ent = Ent::new(at, Change::Bad(err));
                ent.coll = tested.has_entries().then_some(tested);
                self.walk_mut(id)?.add(m, &place, &unit, ent)?;
                continue;
            }
            for (mv, leg) in &legs {
                let walk = self.walk_mut(id)?;
                let key = (mv.clone(), leg.name.clone());
                if walk.refused.holds(&key) {
                    continue;
                }
                // the refusal rests on what booked the leg: the pins its movement took stay
                // listed under it (L §8.2 One read set, l.2248; 208.2)
                let mut read = tested.clone();
                if let Some(own) = walk.booked_pins(ends(leg), &unit, (mv, &leg.name)) {
                    read.merge(&own);
                }
                let pins = super::ends::refusal_read(&read);
                let refusal = err.clone();
                walk.refused
                    .put((mv, &leg.name), at, &Refused { refusal, read });
                for p in ends(leg) {
                    walk.take_back(m, p, &unit, (mv, leg), taken)?;
                }
                for p in ends(leg) {
                    let mut ent = Ent::new(at, Change::Bad(err.clone()));
                    ent.mv = Some(mv.clone());
                    ent.coll.clone_from(&pins);
                    walk.add(m, p, &unit, ent)?;
                }
            }
        }
        Ok(())
    }

    /// The bytes the sign rule's refusal at a group's `place` in `unit` prints for balance
    /// `nv`: the group's message for its legs `legs`, or an anchored place's with no leg there
    /// (refcore's `check_group`, its `words`). L §5.10, §8.4; E §4.2 step 5.
    ///
    /// # Errors
    ///
    /// A number past the cap; `ENGINE-INVARIANT` for an anchored place with no instant.
    fn refusal_words(
        &self,
        m: &Reality,
        id: usize,
        broke: &Broke,
        (place, unit): (&str, &str),
        legs: &[(String, LegVal)],
        nv: &Num,
    ) -> Result<String, Stop> {
        let shown = qty_value(m, nv, unit)?
            .text(m)
            .map_err(crate::eval::num_stop)?;
        if !legs.is_empty() {
            return Ok(broke_text(m, broke, place, &shown, legs));
        }
        let instant = self
            .today(id)?
            .anchors
            .get(&(place.to_owned(), unit.to_owned()))
            .cloned()
            .ok_or_else(|| invariant("a place in a group with no leg and no anchor"))?;
        Ok(format!("{place} is {shown} after its reading at {instant}"))
    }

    /// Puts a leg's booked ends in the group of the sign rule it waits for: the day's first
    /// batch, the running decision's legs, or the closing readings; false when none is open
    /// (refcore's `book_leg`, its groups). L §5.10, E §4.2 step 5.
    pub(super) fn group_legs(
        &mut self,
        id: usize,
        at: At,
        movement: &str,
        lg: &LegVal,
        on: &[(String, i64)],
        unit: &str,
    ) -> Result<bool, Stop> {
        let Some(group) = self.walk_mut(id)?.open_group(at) else {
            return Ok(false);
        };
        for (p, _) in on {
            group
                .entry((p.clone(), unit.to_owned()))
                .or_insert_with(Vec::new)
                .push((movement.to_owned(), lg.clone()));
        }
        Ok(true)
    }
}

/// A leg or an attribute of the day's first batch that reading the batch again refused.
/// E §4.2 step 5; L §8 What a result reads.
struct Reread {
    /// Its act, by its place in the day's.
    act: usize,
    /// The leg; none for an attribute, which books nothing.
    leg: Option<(Mv, usize)>,
    /// Its movement and its name.
    key: (String, String),
    /// Why it is refused.
    why: Refused,
}

impl Batch {
    /// The legs booked so far, while it is open. E §4.2 step 5.
    fn open(&mut self) -> Option<&mut Group> {
        match self {
            Batch::Open(legs) => Some(legs),
            Batch::Tested | Batch::Settled => None,
        }
    }
}

impl Walk {
    /// The group of the sign rule a booking at `at` waits for: the day's first batch, the
    /// running decision's legs, or the closing readings; none when none is open (refcore's
    /// `reading_group`, `book_leg`'s groups). L §5.10, E §4.2 step 5.
    pub(crate) fn open_group(&mut self, at: At) -> Option<&mut Group> {
        let batch = self.today.as_ref().map(|t| &t.batch);
        if at.in_first_batch() && matches!(batch, Some(Batch::Open(_))) {
            return self.today.as_mut().and_then(|t| t.batch.open());
        }
        if self.group.is_some() {
            return self.group.as_mut();
        }
        if at.at_or_after_end() {
            return self.today.as_mut().and_then(|t| t.closing.as_mut());
        }
        None
    }

    /// A leg refused as it is booked: kept among the refused legs, and its places refused
    /// from `at` by it, with the pins its movement's evaluation `read` took (refcore's
    /// `bad_legs`, `book_leg`'s refusal, `add`; L §8.2 One read set, 208.2). E §4.2 step 5.
    ///
    /// # Errors
    ///
    /// As [`Walk::add`].
    pub(crate) fn refuse_leg(
        &mut self,
        m: &Reality,
        (movement, lg): (&str, &LegVal),
        why: &Refused,
        at: At,
    ) -> Result<(), Stop> {
        self.refused.put((movement, &lg.name), at, why);
        let unit = lg.unit.clone().unwrap_or_else(|| ALL.to_owned());
        for p in ends(lg) {
            let mut ent = Ent::new(at, Change::Bad(why.refusal.clone()));
            ent.mv = Some(movement.to_owned());
            ent.coll = super::ends::refusal_read(&why.read);
            self.add(m, p, &unit, ent)?;
        }
        Ok(())
    }

    /// A leg booked outside every group of the sign rule, tested as it is booked: each end
    /// `on` names, with its sign, against its balance at `at` with the leg; the first that
    /// breaks its kind's rule refuses the leg (`RUN-PLACE <movement> takes <place> …`); an end
    /// whose balance isn't known isn't tested (refcore's `book_leg`, no group). L §5.10 point
    /// 2, E §4.2 step 5.
    ///
    /// # Errors
    ///
    /// A number error.
    pub(super) fn tested_alone(
        &self,
        m: &Reality,
        (movement, q): (&str, &Num),
        on: &[(String, i64)],
        unit: &str,
        at: At,
    ) -> Result<Alone, Stop> {
        for (p, sign) in on {
            let st = self.pstate(m, p, unit, at);
            let flow = super::day::signed(q, *sign)?;
            let Some(v) = st.known() else {
                continue;
            };
            let moved = v.checked_add(&flow).map_err(crate::eval::num_stop)?;
            if breaks(m, p, &moved) {
                return Ok(Alone::Refused(Refusal::new(
                    Code::Run(Run::Place),
                    takes_text(m, movement, p),
                )));
            }
        }
        Ok(Alone::Passes)
    }

    /// An anchored reading's place, an opening's included, tested at the reading's point by
    /// its kind's sign rule: a number at a `min 0` or `max 0` place joins the point's group
    /// with no leg, and the group's test refuses it there when it breaks the rule (refcore's
    /// `sign_anchor`; tally 2.1.2). L §5.10 (points 1 and 3), §5.19; E §4.2 step 5.
    ///
    /// # Errors
    ///
    /// `ENGINE-INVARIANT` for a reading outside every group of the sign rule: a reading stands
    /// at its day's start, in the first batch, or at its end, among the closing readings.
    pub(crate) fn sign_anchor(&mut self, m: &Reality, at: At, r: &Reading) -> Result<(), Stop> {
        let ruled = matches!(place_sign(m, &r.place), Some(Sign::Min0 | Sign::Max0));
        if r.value.is_err() || !ruled {
            return Ok(());
        }
        let key = (r.place.clone(), r.unit.clone());
        let group = self
            .open_group(at)
            .ok_or_else(|| invariant("a reading outside every group of the sign rule"))?;
        group.entry(key.clone()).or_insert_with(Vec::new);
        self.today
            .as_mut()
            .ok_or_else(|| invariant("a reading with no day open"))?
            .anchors
            .insert(key, r.instant.clone());
        Ok(())
    }

    /// An opening reading: its place's balance set to it, the holes since answered, a stated
    /// hole's questions kept; it always anchors, so its place is tested at its point (refcore's
    /// `apply_reading`, an opening). L §5.19, §5.10, E §4.2 step 0.
    fn apply_opening(&mut self, m: &Reality, at: At, reading: &Reading) -> Result<(), Stop> {
        if self.inside(m, &reading.place) {
            // E §9 item 2: an opening states the place's worth; its change counts as stated
            let expected = match &reading.value {
                Ok(v) => {
                    let prev = self.pstate(m, &reading.place, &reading.unit, at);
                    match (&prev.val, prev.known()) {
                        (None, _) => Some(v.clone()),
                        (Some(_), Some(p)) => {
                            Some(v.checked_sub(p).map_err(crate::eval::num_stop)?)
                        }
                        (Some(_), None) => None,
                    }
                }
                Err(_) => None,
            };
            self.worth_add(&reading.unit, expected.as_ref())?;
        }
        let change = match &reading.value {
            Ok(v) => Change::Reset {
                val: v.clone(),
                qs: None,
            },
            Err(h) => Change::Reset {
                val: Num::zero(),
                qs: Some(h.clone()),
            },
        };
        let mut ent = Ent::new(at, change);
        ent.coll = Some(reading.coll.clone());
        self.add(m, &reading.place, &reading.unit, ent)?;
        self.sign_anchor(m, at, reading)
    }

    /// Takes back a refused leg's entries at its end `p` (refcore's `unbook`); what came back
    /// across the boundary leaves the day's worth (E §9 item 2). E §4.2 step 5.
    fn take_back(
        &mut self,
        m: &Reality,
        p: &str,
        unit: &str,
        (movement, leg): (&str, &LegVal),
        taken: Taken,
    ) -> Result<(), Stop> {
        let back = self.unbook(m, p, unit, (movement, &leg.name), taken)?;
        let other = if leg.from.place() == Some(p) {
            &leg.to
        } else {
            &leg.from
        };
        let within = matches!(other, End::Place(o) if self.inside(m, o));
        if self.inside(m, p) && !within {
            let undone = back.checked_neg().map_err(crate::eval::num_stop)?;
            self.worth_add(unit, Some(&undone))?;
        }
        Ok(())
    }
}

/// A place's kind's sign rule (L §5.10).
pub(super) fn place_sign(m: &Reality, place: &str) -> Option<Sign> {
    let base = m.things.get(place)?.base.as_deref()?;
    m.kind_sign(base)
}

/// What a leg tested alone meets (refcore's `book_leg`, its test outside a group). L §5.10,
/// E §4.2 step 5.
pub(super) enum Alone {
    /// The leg is booked.
    Passes,
    /// The leg is refused.
    Refused(Refusal),
}

/// Whether balance `v` breaks its place's sign rule (L §5.10).
fn breaks(m: &Reality, place: &str, v: &Num) -> bool {
    match place_sign(m, place) {
        Some(Sign::Min0) => v.is_negative(),
        Some(Sign::Max0) => !v.is_negative() && !v.is_zero(),
        Some(Sign::Signed) | None => false,
    }
}

/// ` units` for a holding: its balance is units, not money (refcore's message). L §5.10.
fn units_word(m: &Reality, place: &str) -> &'static str {
    let holds = m
        .things
        .get(place)
        .and_then(|t| t.base.as_ref())
        .is_some_and(|b| m.subtree("holdings").contains(b));
    if holds { " units" } else { "" }
}

/// `<mover> takes <place> below 0`, ` units` after it for a holding, or `above 0`: a leg
/// the sign rule refuses where it is tested alone or with a decision's (refcore's
/// `check_group`, `book_leg` messages). L §5.10.
fn takes_text(m: &Reality, mover: &str, place: &str) -> String {
    let side = match place_sign(m, place) {
        Some(Sign::Max0) => "above 0".to_owned(),
        Some(Sign::Min0 | Sign::Signed) | None => format!("below 0{}", units_word(m, place)),
    };
    format!("{mover} takes {place} {side}")
}

/// The message of a refusal of the sign rule (refcore's `check_group` messages). L §5.10.
fn broke_text(
    m: &Reality,
    broke: &Broke,
    place: &str,
    shown: &str,
    legs: &[(String, LegVal)],
) -> String {
    match broke {
        Broke::Batch(day) => format!(
            "{place} is {shown} after the day's observations and plans of {}",
            day.text()
        ),
        Broke::Decision(run) => takes_text(m, run, place),
        Broke::Closing => {
            let ids: BTreeSet<&str> = legs.iter().map(|(mv, _)| mv.as_str()).collect();
            let all: Vec<&str> = ids.into_iter().collect();
            let plain = match place_sign(m, place) {
                Some(Sign::Max0) => "above 0",
                Some(Sign::Min0 | Sign::Signed) | None => "below 0",
            };
            format!("{} takes {place} {plain}", all.join(", "))
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::api::{Asks, Files, Given, Request, run};

    /// `topup` moves money into a card that has ended, `back` copies its amount and `rents`
    /// takes more than konto holds, on the day `back` runs; `topup`'s day is left out.
    const GONE: &str = r#"model gone
  tally 2
  on 2026-06-30
  start 2026-01-01
  end 2026-12-31

source s "invented values"

unit PLN: currency minor 0.01

kind pot: place PLN min 0

place konto: pot lives 2026-01-01..

place acct: accounts PLN lives 2026-01-01..

place card: accounts PLN lives 2026-01-01..2026-01-31

input early: date

input late: date

input top: money PLN

input rent: money PLN

move topup: transfers
  on early
  leg cash from acct to card amount top

move back: transfers
  on late
  leg cash from konto to acct amount topup.cash.amount

move rents: transfers
  on late
  leg cash from konto to acct amount rent

ask paid: rents.cash.amount

version v
  cite s
  governs always
  known 2026-01-01
  opening[konto] = 10.00 PLN at 2026-01-01 start "s"
  opening[acct] = 500.00 PLN at 2026-01-01 start "s"
  opening[card] = 0.00 PLN at 2026-01-01 start "s"
  top = 50.00 PLN "s"
  rent = 30.00 PLN "s"
  late = 2026-03-10 "s"
"#;

    /// The value `paid` prints with `topup` on `day`.
    fn paid(day: &str) -> String {
        let given = vec![Given {
            path: "gone.tally".to_owned(),
            bytes: Some(format!("{GONE}  early = {day} \"s\"\n").into_bytes()),
        }];
        let answer = run(Files::new(given), &Request::new(Asks::Every)).expect("an answer");
        let line = answer.lines().iter().find_map(|l| l.strip_prefix("paid: "));
        line.expect("the ask's line").to_owned()
    }

    #[test]
    fn a_batch_is_checked_on_its_amounts_as_if_none_were_refused() {
        // E §4.2 step 5 (#303): the card's refusal is the batch's own, so `back` counts as
        // planned in its test and the day leaves konto at 10 - 50 - 30
        let said = "refused: RUN-PLACE konto is -70.00 PLN after the day's observations and \
                    plans of 2026-03-10";
        assert_eq!(paid("2026-03-10"), said, "refused by the batch's own day");
        // a day earlier it is known when the batch is read: konto's balance is refused, and a
        // place is tested only where its balance is known
        assert_eq!(paid("2026-03-09"), "30.00 PLN", "refused the day before");
    }
}
