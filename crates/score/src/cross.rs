//! Notes written on another staff of their instrument, as in a run from hand to hand. They stay in
//! the voice they belong to, and only their place on the page is elsewhere.

use crate::*;

/// The most staves a note can be written from its own.
pub const FARTHEST: i8 = 3;

/// An event as a staff shows it, whichever staff it belongs to.
#[derive(Clone, Copy)]
pub struct Shown<'a> {
    /// The staff it belongs to.
    pub staff: StaffId,
    pub voice: usize,
    /// Which event of the voice it is.
    pub index: usize,
    pub at: Frac,
    pub event: &'a Event,
}

impl Score {
    /// The staff an event of another is written on, which is usually its own.
    pub fn written_on(&self, own: StaffId, e: &Event) -> StaffId {
        let to = own.staff as i64 + i64::from(e.set.cross);
        let there = !e.is_rest() && to >= 0 && (to as usize) < self.parts[own.part].staves.len();
        if there { StaffId { staff: to as usize, ..own } } else { own }
    }

    /// Everything a staff shows in a measure: first what is its own, voice after voice, and then
    /// what is written there from other staves.
    pub fn shown(&self, staff: StaffId, measure: usize) -> Vec<Shown<'_>> {
        let all = 0..self.parts[staff.part].staves.len();
        let others = all.filter(|s| *s != staff.staff).map(|s| StaffId { staff: s, ..staff });
        let of = |own: StaffId| {
            let voices = self.staff_measure(own, measure).voices.iter().enumerate();
            let events = voices.flat_map(move |(voice, v)| {
                with_onsets(v).enumerate().map(move |(index, (at, event))| Shown { staff: own, voice, index, at, event })
            });
            events.filter(move |s| self.written_on(own, s.event) == staff)
        };
        std::iter::once(staff).chain(others).flat_map(of).collect()
    }

    /// The highest and lowest staves these events of one staff are written on.
    pub fn written_across(&self, own: StaffId, events: &[Event]) -> (StaffId, StaffId) {
        let on = || events.iter().filter(|e| !e.is_rest()).map(|e| self.written_on(own, e));
        (on().min_by_key(|s| s.staff).unwrap_or(own), on().max_by_key(|s| s.staff).unwrap_or(own))
    }

    /// Whether notes of other staves are written on a staff.
    pub fn has_guests(&self, staff: StaffId, measure: usize) -> bool {
        self.parts[staff.part].staves.len() > 1 && self.shown(staff, measure).iter().any(|s| s.staff != staff)
    }
}

/// Where every voice of a staff begins the same rest, so that one can stand for all, in time order.
/// Notes from other staves need them out of the way.
pub fn shared_rests(shown: &[Shown]) -> Vec<Frac> {
    let voices = |all: &[Shown]| all.iter().fold([false; VOICES], |mut v, s| { v[s.voice] = true; v });
    let count = voices(shown).iter().filter(|v| **v).count();
    if count < 2 || shown.iter().any(|s| s.staff != shown[0].staff) {
        return vec![];
    }
    let own = shown.iter().filter(|s| s.voice == shown[0].voice && s.event.is_rest() && s.event.dur.tuplet.is_none());
    let alike = |s: &&Shown| shown.iter().filter(|o| o.at == s.at && o.event.is_rest() && o.event.dur == s.event.dur).count() == count;
    own.filter(alike).map(|s| s.at).collect()
}

/// How the stems on a staff go that aren't free to follow the notes.
#[derive(Clone, Copy, Debug)]
pub struct Sides {
    staff: StaffId,
    /// Which of its own voices are there.
    pub among: [bool; VOICES],
    /// Notes of other staves are there at the same time, and whether they come from below.
    from_below: Option<bool>,
}

impl Sides {
    pub fn new(staff: StaffId, shown: &[Shown]) -> Sides {
        let (own, guests): (Vec<&Shown>, Vec<&Shown>) = shown.iter().partition(|s| s.staff == staff);
        let mut among = [false; VOICES];
        own.iter().for_each(|s| among[s.voice] = true);
        let end = |s: &Shown| s.at + s.event.dur.len();
        let meets = guests.iter().find(|g| own.iter().any(|o| o.at < end(g) && g.at < end(o)));
        Sides { staff, among, from_below: meets.map(|g| g.staff.staff > staff.staff) }
    }

    /// Whether the notes have to leave room for others.
    pub fn is_shared(&self) -> bool {
        self.among.iter().filter(|v| **v).count() > 1 || self.from_below.is_some()
    }

    /// Whether the stems of a voice point up, if that doesn't depend on its notes. Those of notes
    /// from another staff point back to it.
    pub fn up(&self, own: StaffId, voice: usize) -> Option<bool> {
        if own != self.staff {
            return Some(own.staff < self.staff.staff);
        }
        let several = self.among.iter().filter(|v| **v).count() > 1;
        if several { Some(goes_up(voice)) } else { self.from_below }
    }
}

impl Tx<'_> {
    /// Writes a note so many staves below its own, or above it if that is negative. Returns whether
    /// there is such a staff.
    pub fn set_cross(&mut self, loc: Loc, by: i8) -> bool {
        let to = loc.staff.staff as i64 + i64::from(by);
        let staves = self.score().parts[loc.staff.part].staves.len() as i64;
        if by.abs() > FARTHEST || !(0..staves).contains(&to) || self.score().event(loc).is_none_or(Event::is_rest) {
            return false;
        }
        self.modify(loc, |e| e.set.cross = by)
    }
}
