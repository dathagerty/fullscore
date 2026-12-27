//! Musical edits, all expressed as [`Op`]s.

use crate::document::Column;
use crate::model::sort_notes;
use crate::*;

/// Copied measures: by staff, then measure, holding sounding pitches.
#[derive(Clone, Debug)]
pub struct Clip {
    pub(crate) staves: Vec<Vec<StaffMeasure>>,
    pub(crate) bars: Vec<Bar>,
}

/// What has to be known of a measure to write in it.
#[derive(Clone, Debug)]
pub(crate) struct Bar {
    pub len: Frac,
    pub late: Frac,
    pub time: TimeSig,
}

impl Clip {
    pub fn staves(&self) -> usize {
        self.staves.len()
    }
    pub fn measures(&self) -> usize {
        self.bars.len()
    }
}

impl Score {
    /// Copies whole measures from a run of staves. What is repeated from before them is written out.
    pub fn copy(&self, staves: &[StaffId], measures: std::ops::Range<usize>) -> Clip {
        let full = self.written_out();
        let one = |s: StaffId, m: usize| {
            let far = self.repeats(s, m).is_some_and(|n| m - n < measures.start);
            if far { StaffMeasure { repeats: None, ..full.staff_measure(s, m).clone() } } else { self.staff_measure(s, m).clone() }
        };
        Clip {
            staves: staves
                .iter()
                .map(|s| measures.clone().map(|m| one(*s, m)).collect())
                .collect(),
            bars: measures.clone().map(|m| Bar { len: self.measures[m].len(), late: self.late(m), time: self.measures[m].time }).collect(),
        }
    }
}

impl Score {
    /// Lines of the same kind on a staff that share any time with one.
    pub fn lines_during(&self, staff: StaffId, from: (usize, Frac), like: &DirectionKind) -> Vec<DirectionId> {
        let Some(len) = like.len() else { return vec![] };
        let to = self.later(from, len);
        let mut out = Vec::new();
        for measure in 0..=to.0 {
            for (index, d) in self.staff_measure(staff, measure).directions.iter().enumerate() {
                let Some(len) = d.kind.len().filter(|_| d.kind.is_like(like)) else { continue };
                let start = (measure, d.at);
                if start < to && self.later(start, len) > from {
                    out.push(DirectionId { staff, measure, index });
                }
            }
        }
        out
    }
}

/// An event list that covers a whole measure even if the voice is silent. For `late` see [`Score::late`].
pub(crate) fn filled(events: &[Event], info: &MeasureInfo, late: Frac) -> Vec<Event> {
    if events.is_empty() { rests(late, info.len(), info.time, None) } else { events.to_vec() }
}

pub(crate) fn rests(at: Frac, len: Frac, time: TimeSig, tuplet: Option<Tuplet>) -> Vec<Event> {
    decompose(at, len, time, tuplet).into_iter().map(Event::rest).collect()
}

/// Writes one sounding length as tied events. Attack marks and the graces before stay on the first,
/// the slur end, the graces after and what leads on from the note on the last.
pub(crate) fn respell(e: &Event, durs: Vec<Dur>) -> Vec<Event> {
    let n = durs.len();
    durs.into_iter()
        .enumerate()
        .map(|(i, dur)| {
            let (first, last) = (i == 0, i + 1 == n);
            let mut p = e.clone();
            p.dur = dur;
            p.slur_start &= first;
            p.slur_end &= last;
            p.phrase_start &= first;
            p.phrase_end &= last;
            p.leaps.retain(|_| first);
            if !first {
                p.set = ByHand { stem: p.set.stem, cross: p.set.cross, ..ByHand::default() };
            }
            p.artics.retain(|a| if a.ends() { last } else { first });
            p.gliss &= last;
            if !first {
                p.ornament = None;
                p.arpeggio = None;
                (p.dynamic, p.dynamic_moved) = (None, Moved::default());
                p.before = Graces::default();
                p.lyrics.clear();
                p.notes.iter_mut().for_each(|n| *n = Note { tie: n.tie, head: n.head, ..Note::new(n.pitch) });
            }
            if !last {
                p.after = Graces::default();
            }
            if !last && p.alternate.is_empty() {
                p.notes.iter_mut().for_each(|n| n.tie = true);
            }
            p
        })
        .collect()
}

impl Tx<'_> {
    /// Replaces the time `[at, at + len)` in one measure with `new`, which must be that long.
    /// Notes cut short keep their start; the remains of notes cut at the front become rests.
    /// Refuses, changing nothing, if the remains cannot be written as note values.
    pub(crate) fn splice(&mut self, loc: Loc, len: Frac, new: Vec<Event>) -> bool {
        let info = self.score.measures[loc.measure].clone();
        let late = self.score.late(loc.measure);
        let old = filled(self.score.voice(loc.staff, loc.measure, loc.voice), &info, late);
        let (start, end) = (loc.at, loc.at + len);
        let mut out = Vec::with_capacity(old.len() + new.len());
        let mut tail = Vec::new();
        for (at, e) in with_onsets(&old) {
            let stop = at + e.dur.len();
            if stop <= start {
                out.push(e.clone());
                continue;
            }
            if at < start {
                // A shortened note keeps to one value if it can; rests always show the beat.
                let whole = Dur::exactly(start - at, e.dur.tuplet)
                    .filter(|_| !e.is_rest() || e.dur.tuplet.is_some());
                let durs = whole.map_or_else(
                    || decompose(late + at, start - at, info.time, e.dur.tuplet),
                    |d| vec![d],
                );
                let mut head = respell(e, durs);
                if let Some(last) = head.last_mut() {
                    last.notes.iter_mut().for_each(|n| n.tie = false);
                }
                out.extend(head);
            }
            if at >= end {
                tail.push(e.clone());
            } else if stop > end {
                tail.extend(rests(late + end, stop - end, info.time, e.dur.tuplet));
            }
        }
        out.extend(new);
        out.extend(tail);
        if out.iter().map(|e| e.dur.len()).sum::<Frac>() != info.len() {
            return false;
        }
        self.set_voice(loc.staff, loc.measure, loc.voice, out);
        true
    }

    /// Start, end and ratio of each tuplet in one measure of a voice.
    fn tuplet_spans(&self, loc: Loc) -> Vec<(Frac, Frac, Tuplet)> {
        let events = self.score.voice(loc.staff, loc.measure, loc.voice);
        let onsets: Vec<Frac> = with_onsets(events).map(|(at, _)| at).collect();
        tuplet_groups(events)
            .into_iter()
            .map(|(r, t)| {
                let len: Frac = events[r.clone()].iter().map(|e| e.dur.len()).sum();
                (onsets[r.start], onsets[r.start] + len, t)
            })
            .collect()
    }

    pub(crate) fn set_voice(&mut self, staff: StaffId, measure: usize, voice: usize, events: Vec<Event>) {
        if !events.is_empty() {
            self.apply(Op::Repeats { staff, measure, repeats: None });
        }
        self.apply(Op::Voice { staff, measure, voice, events });
        self.clean_ties(staff, measure, voice);
        if measure > 0 {
            self.clean_ties(staff, measure - 1, voice);
        }
    }

    /// Drops ties that no longer lead to the same pitch.
    pub(crate) fn clean_ties(&mut self, staff: StaffId, measure: usize, voice: usize) {
        let mut events = self.score.voice(staff, measure, voice).to_vec();
        for i in 0..events.len() {
            if !events[i].notes.iter().any(|n| n.tie) {
                continue;
            }
            let next: Vec<Pitch> = match events.get(i + 1) {
                Some(e) => e.notes.iter().map(|n| n.pitch).collect(),
                None if measure + 1 < self.score.measures.len() => self
                    .score
                    .voice(staff, measure + 1, voice)
                    .first()
                    .map(|e| e.notes.iter().map(|n| n.pitch).collect())
                    .unwrap_or_default(),
                None => vec![],
            };
            for n in &mut events[i].notes {
                n.tie &= next.contains(&n.pitch);
            }
        }
        self.apply(Op::Voice { staff, measure, voice, events });
    }

    pub(crate) fn modify(&mut self, loc: Loc, f: impl FnOnce(&mut Event)) -> bool {
        let mut events = self.score.voice(loc.staff, loc.measure, loc.voice).to_vec();
        let Some(i) = with_onsets(&events).position(|(at, _)| at == loc.at) else { return false };
        f(&mut events[i]);
        self.set_voice(loc.staff, loc.measure, loc.voice, events);
        true
    }

    /// Writes a note, chord, or rest (no pitches) at `loc`, replacing what sounds there. Notes too
    /// long for the measure are tied across the barline, adding measures at the end if needed.
    /// Returns the place after it, or `None` if it cannot be written there.
    pub fn enter(&mut self, loc: Loc, dur: Dur, pitches: &[Pitch]) -> Option<Loc> {
        let info = self.score.measures.get(loc.measure)?.clone();
        if loc.at < Frac::ZERO || loc.at >= info.len() {
            return None;
        }
        let notes: Vec<Note> = pitches.iter().map(|p| Note::new(*p)).collect();
        let inside =
            self.tuplet_spans(loc).into_iter().find(|(a, b, _)| *a <= loc.at && loc.at < *b);

        // Notes placed within a tuplet belong to it.
        let mut dur = dur;
        if let Some((start, _, t)) = inside
            && loc.at > start
        {
            dur.tuplet = Some(t);
        }
        if let Some(t) = dur.tuplet {
            let event = Event::chord(dur, notes);
            let next = Loc { at: loc.at + dur.len(), ..loc };
            if let Some((_, end, gt)) = inside
                && gt == t
            {
                if next.at > end {
                    return None;
                }
                if !self.splice(loc, dur.len(), vec![event]) {
                    return None;
                }
            } else {
                let span = dur.written() * Frac::new(t.normal.into(), 1);
                if loc.at + span > info.len() {
                    return None;
                }
                self.clear_tuplets(loc, loc.at + span);
                let mut group = vec![event];
                group.extend((1..t.actual).map(|_| Event::rest(dur)));
                if !self.splice(loc, span, group) {
                    return None;
                }
            }
            return Some(self.wrap(next));
        }

        let mut left = dur.len();
        let mut place = loc;
        loop {
            if place.measure == self.score.measures.len() {
                self.append_measures(1);
            }
            let info = self.score.measures[place.measure].clone();
            let len = left.min(info.len() - place.at);
            self.clear_tuplets(place, place.at + len);
            left = left - len;
            let durs = match Dur::exactly(len, None) {
                Some(d) => vec![d],
                None => decompose(self.score.late(place.measure) + place.at, len, info.time, None),
            };
            let mut events = respell(&Event::chord(dur, notes.clone()), durs);
            if !left.is_zero()
                && let Some(last) = events.last_mut()
            {
                last.notes.iter_mut().for_each(|n| n.tie = true);
            }
            if !self.splice(place, len, events) {
                return None;
            }
            // The tie out of the previous measure had nothing to lead to until now.
            if place.measure > loc.measure {
                self.tie_into(Loc { measure: place.measure - 1, ..place }, &notes);
            }
            place.at += len;
            if left.is_zero() {
                return Some(self.wrap(place));
            }
            place = Loc { measure: place.measure + 1, at: Frac::ZERO, ..place };
        }
    }

    /// Ties the last event of a measure to the next, for the given pitches.
    pub(crate) fn tie_into(&mut self, from: Loc, notes: &[Note]) {
        let mut events = self.score.voice(from.staff, from.measure, from.voice).to_vec();
        if let Some(e) = events.last_mut() {
            for n in &mut e.notes {
                n.tie |= notes.iter().any(|m| m.pitch == n.pitch);
            }
        }
        self.apply(Op::Voice { staff: from.staff, measure: from.measure, voice: from.voice, events });
    }

    /// Divides a note into a tuplet of the same length, whose first note it becomes, or a whole tuplet
    /// into another, whose notes are then all alike. With no ratio, what is there becomes one plain
    /// note, the first of them. Returns where the result starts, or `None`, changing nothing, if
    /// it can't be written.
    pub fn set_tuplet(&mut self, loc: Loc, tuplet: Option<Tuplet>) -> Option<Loc> {
        let events = self.score.voice(loc.staff, loc.measure, loc.voice);
        let here = with_onsets(events).position(|(at, _)| at == loc.at)?;
        let group = tuplet_groups(events).into_iter().map(|g| g.0).find(|r| r.contains(&here)).unwrap_or(here..here + 1);
        let at: Frac = events[..group.start].iter().map(|e| e.dur.len()).sum();
        let len: Frac = events[group.clone()].iter().map(|e| e.dur.len()).sum();
        let mut notes = events[group.clone()].to_vec();
        // Rests at the end only fill it up.
        while notes.len() > 1 && notes.last().is_some_and(|e| e.is_rest() && e.dynamic.is_none()) {
            notes.pop();
        }
        let start = Loc { at, ..loc };
        let (time, late) = (self.score.measures[loc.measure].time, self.score.late(loc.measure));
        let new = if let Some(t) = tuplet {
            let unit = Dur::exactly(len / Frac::new(t.normal.into(), 1), None).filter(|d| d.dots == 0)?;
            let dur = Dur { tuplet, ..unit };
            notes.truncate(t.actual.into());
            notes.resize(t.actual.into(), Event::rest(dur));
            notes.iter_mut().for_each(|e| e.dur = dur);
            notes
        } else {
            let durs = Dur::exactly(len, None).map_or_else(|| decompose(late + at, len, time, None), |d| vec![d]);
            let first = notes.iter().find(|e| !e.is_rest()).unwrap_or(&notes[0]);
            respell(first, durs)
        };
        self.splice(start, len, new).then_some(start)
    }

    /// Turns tuplets that a plain value would cut into back into rests.
    pub(crate) fn clear_tuplets(&mut self, loc: Loc, end: Frac) {
        let (time, late) = (self.score.measures[loc.measure].time, self.score.late(loc.measure));
        for (a, b, _) in self.tuplet_spans(loc) {
            if a < end && loc.at < b {
                self.splice(Loc { at: a, ..loc }, b - a, rests(late + a, b - a, time, None));
            }
        }
    }

    /// Moves a place at the end of a measure to the start of the next.
    fn wrap(&self, loc: Loc) -> Loc {
        if loc.at >= self.score.measures[loc.measure].len() && loc.measure + 1 < self.score.measures.len() {
            Loc { measure: loc.measure + 1, at: Frac::ZERO, ..loc }
        } else {
            loc
        }
    }

    /// Adds a pitch to the chord at `loc`, or removes it if it is already there.
    pub fn toggle_pitch(&mut self, loc: Loc, pitch: Pitch) -> bool {
        self.modify(loc, |e| {
            let top = e.top();
            let count = e.all_notes().count();
            e.notes.retain(|n| n.pitch != pitch);
            e.alternate.retain(|n| n.pitch != pitch);
            if e.all_notes().count() == count {
                e.notes.push(Note::new(pitch));
                sort_notes(&mut e.notes);
            }
            if e.is_rest() {
                // What is left of a two-note tremolo is an ordinary note.
                e.notes = std::mem::take(&mut e.alternate);
            }
            if e.is_rest() {
                strip(e);
            }
            if e.top() != top && let Some(o) = &mut e.ornament {
                // Signs for the notes beside another say nothing about this one.
                (o.above, o.below) = (None, None);
            }
        })
    }

    /// Has a note show its accidental, or only if it needs to.
    pub fn set_reminder(&mut self, loc: Loc, grace: Option<GraceId>, pitch: Pitch, reminder: Reminder) -> bool {
        self.modify(loc, |e| e.notes_at(grace, pitch).for_each(|n| n.reminder = reminder))
    }

    /// Says which finger plays a note, or no longer.
    pub fn set_finger(&mut self, loc: Loc, grace: Option<GraceId>, pitch: Pitch, finger: Option<Finger>) -> bool {
        self.modify(loc, |e| e.notes_at(grace, pitch).for_each(|n| n.finger = finger))
    }

    /// Says which string a note is played on, 1 to 9, or no longer.
    pub fn set_string(&mut self, loc: Loc, grace: Option<GraceId>, pitch: Pitch, string: Option<u8>) -> bool {
        self.modify(loc, |e| e.notes_at(grace, pitch).for_each(|n| n.string = string))
    }

    /// Changes one pitch, along with everything it is tied to.
    pub fn repitch(&mut self, loc: Loc, from: Pitch, to: Pitch) -> bool {
        if !to.is_valid() {
            return false;
        }
        let mut chain = vec![loc];
        let tied = |s: &Score, l: Loc| {
            s.event(l).is_some_and(|e| e.notes.iter().any(|n| n.pitch == from && n.tie))
        };
        while let Some(&l) = chain.last()
            && tied(self.score, l)
            && let Some((next, _)) = self.score.next_event(l)
        {
            chain.push(next);
        }
        let mut changed = false;
        // Write straight through `apply`: cleaning ties midway would break the chain.
        for l in chain {
            let mut events = self.score.voice(l.staff, l.measure, l.voice).to_vec();
            let Some(i) = with_onsets(&events).position(|(at, _)| at == l.at) else { continue };
            let e = &mut events[i];
            let top = e.top();
            let clash = e.all_notes().any(|n| n.pitch == to);
            if let Some(n) = e.notes.iter_mut().chain(&mut e.alternate).find(|n| n.pitch == from)
                && !clash
            {
                (n.pitch, n.reminder) = (to, Reminder::None);
                sort_notes(&mut e.notes);
                sort_notes(&mut e.alternate);
                if let (Some(o), Some(a), Some(b)) = (&mut e.ornament, top, e.notes.last().map(|n| n.pitch))
                    && a.diatonic() != b.diatonic()
                {
                    o.follow(a, Interval::new((b.diatonic() - a.diatonic()) as i8, (b.midi() - a.midi()) as i8));
                }
                changed = true;
                self.apply(Op::Voice { staff: l.staff, measure: l.measure, voice: l.voice, events });
                self.drop_needless_signs(l);
            }
        }
        if changed {
            self.clean_ties(loc.staff, loc.measure, loc.voice);
            if loc.measure > 0 {
                self.clean_ties(loc.staff, loc.measure - 1, loc.voice);
            }
        }
        changed
    }

    /// Gives an event a new length, keeping its notes and marks.
    pub fn retime(&mut self, loc: Loc, dur: Dur) -> bool {
        let Some(old) = self.score.event(loc).cloned() else { return false };
        if old.dur == dur {
            return false;
        }
        let pitches: Vec<Pitch> = old.notes.iter().map(|n| n.pitch).collect();
        let Some(end) = self.enter(loc, dur, &pitches) else { return false };
        // A tremolo goes on through every note it is now written with.
        let within = |l: &Loc| (l.measure, l.at) < (end.measure, end.at);
        let mut at = (old.tremolo > 0).then_some(loc);
        while let Some(l) = at.filter(within) {
            self.modify(l, |e| {
                e.tremolo = old.tremolo;
                e.alternate = old.alternate.clone();
                if !e.alternate.is_empty() {
                    e.notes.iter_mut().for_each(|n| n.tie = false);
                }
            });
            at = self.score.next_event(l).map(|n| n.0);
        }
        let mut last = loc;
        while let Some((next, _)) = self.score.next_event(last).filter(|n| within(&n.0)) {
            last = next;
        }
        let (ends, starts): (Vec<_>, Vec<_>) = old.artics.into_iter().partition(|a| a.ends());
        self.modify(last, |e| {
            e.after = old.after;
            e.gliss = old.gliss;
            e.artics = ends;
        });
        self.modify(loc, |e| {
            e.before = old.before;
            e.ornament = old.ornament;
            e.arpeggio = old.arpeggio;
            e.artics.extend(starts);
            (e.dynamic, e.dynamic_moved) = (old.dynamic, old.dynamic_moved);
            e.slur_start = old.slur_start;
            e.slur_end = old.slur_end;
            e.phrase_start = old.phrase_start;
            e.phrase_end = old.phrase_end;
            e.lyrics = old.lyrics;
            e.set = old.set;
        })
    }

    /// Turns an event into a rest of the same length.
    pub fn delete(&mut self, loc: Loc) -> bool {
        self.modify(loc, |e| {
            e.notes.clear();
            strip(e);
        })
    }

    /// Changes the graces on one side of a note. Those left without pitches go. Refuses for rests.
    pub fn set_graces(&mut self, loc: Loc, after: bool, f: impl FnOnce(&mut Graces)) -> bool {
        if self.score.event(loc).is_none_or(Event::is_rest) {
            return false;
        }
        self.modify(loc, |e| {
            let g = if after { &mut e.after } else { &mut e.before };
            f(g);
            for n in &mut g.notes {
                n.dur.tuplet = None;
                n.notes.retain(|n| n.pitch.is_valid());
                sort_notes(&mut n.notes);
                n.notes.dedup_by_key(|n| n.pitch);
            }
            g.notes.retain(|n| !n.notes.is_empty());
            g.notes.truncate(MAX_GRACES);
            if g.notes.is_empty() {
                *g = Graces::default();
            }
        })
    }

    /// Puts an articulation on a grace note, or takes it off. Refuses those that graces can't have.
    pub fn toggle_grace_articulation(&mut self, loc: Loc, id: GraceId, a: Articulation) -> bool {
        a.fits_graces() && self.set_graces(loc, id.after, |g| {
            let Some(g) = g.notes.get_mut(id.index) else { return };
            match g.artics.iter().position(|x| *x == a) {
                Some(i) => drop(g.artics.remove(i)),
                None => {
                    g.artics.retain(|x| !x.excludes(a));
                    g.artics.push(a);
                }
            }
        })
    }

    /// Puts an ornament on a grace note, or takes it off.
    pub fn set_grace_ornament(&mut self, loc: Loc, id: GraceId, o: Option<OrnamentKind>) -> bool {
        self.set_graces(loc, id.after, |g| {
            if let Some(g) = g.notes.get_mut(id.index) {
                g.ornament = o;
            }
        })
    }

    /// Ties a grace note to the same pitch in what comes next, or no longer. Refuses if it isn't there.
    pub fn toggle_grace_tie(&mut self, loc: Loc, id: GraceId, pitch: Pitch) -> bool {
        let tied = |s: &Score| s.event(loc).is_some_and(|e| e.grace_tie(id, pitch).is_some());
        let before = tied(self.score);
        self.modify(loc, |e| e.notes_at(Some(id), pitch).for_each(|n| n.tie = !before));
        tied(self.score) != before
    }

    /// Changes one pitch of a grace note. Refuses if the grace has the new one already.
    pub fn repitch_grace(&mut self, loc: Loc, id: GraceId, from: Pitch, to: Pitch) -> bool {
        let there = |p: Pitch| self.score.event(loc).and_then(|e| e.grace(id)).is_some_and(|g| g.pitches().any(|x| x == p));
        if !to.is_valid() || !there(from) || there(to) {
            return false;
        }
        self.set_graces(loc, id.after, |g| {
            g.notes[id.index].notes.iter_mut().filter(|n| n.pitch == from).for_each(|n| n.pitch = to);
        })
    }

    /// Takes accidentals off an ornament where it would mean the same without them.
    fn drop_needless_signs(&mut self, loc: Loc) {
        let Some(e) = self.score.event(loc) else { return };
        let Some(mut o) = e.ornament.filter(|o| o.above.is_some() || o.below.is_some()) else { return };
        for above in [true, false] {
            if self.score.neighbour(loc, above) == self.score.usual_neighbour(loc, above) {
                o.set_alter(above, None);
            }
        }
        self.modify(loc, |e| e.ornament = Some(o));
    }

    /// Puts an ornament on a note, or takes it off. Refuses for rests.
    pub fn set_ornament(&mut self, loc: Loc, o: Option<Ornament>) -> bool {
        if self.score.event(loc).is_none_or(Event::is_rest) {
            return false;
        }
        self.modify(loc, |e| {
            e.ornament = o.map(|mut o| {
                for above in [true, false] {
                    o.set_alter(above, o.alter(above).filter(|a| (-2..=2).contains(a) && o.kind.uses(above)));
                }
                o.line &= o.kind == OrnamentKind::Trill;
                o
            });
        })
    }

    /// Spreads a chord, or no longer. Refuses for rests.
    pub fn set_arpeggio(&mut self, loc: Loc, a: Option<Arpeggio>) -> bool {
        self.score.event(loc).is_some_and(|e| !e.is_rest()) && self.modify(loc, |e| e.arpeggio = a)
    }

    /// Slides from a note to the next, or no longer. Refuses where there is none.
    pub fn set_gliss(&mut self, loc: Loc, on: bool) -> bool {
        let sounding = |e: Option<&Event>| e.is_some_and(|e| !e.is_rest());
        let from = sounding(self.score.event(loc)) && !self.score.parts[loc.staff.part].at(loc.measure).is_kit();
        let to = sounding(self.score.next_event(loc).map(|n| n.1));
        from && (to || !on) && self.modify(loc, |e| e.gliss = on)
    }

    pub fn toggle_articulation(&mut self, loc: Loc, a: Articulation) -> bool {
        self.modify(loc, |e| match e.artics.iter().position(|x| *x == a) {
            Some(i) => {
                e.artics.remove(i);
            }
            None if !e.is_rest() || a.is_fermata() => {
                e.artics.retain(|x| !x.excludes(a));
                e.artics.push(a);
            }
            None => {}
        })
    }

    /// Puts a fermata over the rest of a silent measure, or takes it away. Refuses if it isn't silent.
    pub fn set_fermata(&mut self, staff: StaffId, measure: usize, fermata: Option<Articulation>) -> bool {
        let fits = self.score.staff_measure(staff, measure).is_silent() && fermata.is_none_or(Articulation::is_fermata);
        if fits {
            self.apply(Op::Fermata { staff, measure, fermata });
        }
        fits
    }

    /// Puts words to a note in one verse, or takes them away. Refuses for rests.
    pub fn set_syllable(&mut self, loc: Loc, verse: u8, words: Option<(&str, Follow)>) -> bool {
        let words = words.map(|(t, f)| (t.trim(), f)).filter(|(t, _)| !t.is_empty());
        if self.score.event(loc).is_none_or(Event::is_rest) || verse >= MAX_VERSES {
            return false;
        }
        self.modify(loc, |e| {
            e.lyrics.retain(|s| s.verse != verse);
            e.lyrics.extend(words.map(|(text, follow)| Syllable { verse, text: text.into(), follow }));
            e.lyrics.sort_by_key(|s| s.verse);
        })
    }

    pub fn set_dynamic(&mut self, loc: Loc, d: Option<Dynamic>) -> bool {
        self.modify(loc, |e| {
            // One in place of another stays where that was.
            if d.is_none() || e.dynamic.is_none() {
                e.dynamic_moved = Moved::default();
            }
            e.dynamic = d;
        })
    }

    /// Ties or unties one pitch to the next event. Does nothing if that has no such pitch.
    pub fn toggle_tie(&mut self, loc: Loc, pitch: Pitch) -> bool {
        self.modify(loc, |e| e.notes.iter_mut().filter(|n| n.pitch == pitch).for_each(|n| n.tie = !n.tie))
    }

    /// Slurs from one event to a later one in the same voice, or removes that slur. Where it lies
    /// over or across others it becomes a phrase mark. Fails if there would be three on one note.
    pub fn toggle_slur(&mut self, from: Loc, to: Loc) -> bool {
        let sounding = |l: Loc| self.score.event(l).is_some_and(|e| !e.is_rest());
        let ordered = (from.measure, from.at) < (to.measure, to.at);
        if from.staff != to.staff || from.voice != to.voice || !ordered || !sounding(from) || !sounding(to) {
            return false;
        }
        let new = ((from.measure, from.at), (to.measure, to.at));
        let place = |(measure, at): Place| Loc { measure, at, ..from };
        let all = [false, true].map(|phrase| self.score.slurs(from.staff, from.voice, phrase));
        if let Some(level) = all.iter().position(|a| a.contains(&new)) {
            self.set_slur((from, to), level == 1, false);
            return true;
        }
        let crossed = all.map(|a| a.into_iter().filter(|s| s.0 < new.1 && s.1 > new.0).collect::<Vec<_>>());
        match crossed {
            [low, _] if low.is_empty() => self.set_slur((from, to), false, true),
            [_, high] if !high.is_empty() => return false,
            // A smaller one goes beneath the one that is there.
            [low, _] if low.len() == 1 && low[0].0 <= new.0 && new.1 <= low[0].1 => {
                let old = (place(low[0].0), place(low[0].1));
                let shape = self.score.slur_shape(SlurId::Slur(old.0));
                self.set_slur(old, false, false);
                self.set_slur(old, true, true);
                self.shape_slur(SlurId::Phrase(old.0), shape);
                self.set_slur((from, to), false, true);
            }
            _ => self.set_slur((from, to), true, true),
        }
        true
    }

    /// Slurs a note to a later one in another voice or on another staff of its part, or removes
    /// that slur.
    pub fn toggle_leap(&mut self, from: Loc, to: Loc) -> bool {
        let sounding = |l: Loc| self.score.event(l).is_some_and(|e| !e.is_rest());
        let ordered = (from.measure, from.at) < (to.measure, to.at);
        let apart = (from.staff.staff, from.voice) != (to.staff.staff, to.voice);
        if from.staff.part != to.staff.part || !apart || !ordered || !sounding(from) || !sounding(to) {
            return false;
        }
        let len = self.score.between((from.measure, from.at), (to.measure, to.at));
        let there: Vec<Leap> = self.score.event(from).map(|e| e.leaps.clone()).unwrap_or_default();
        let kept: Vec<Leap> = there.iter().copied().filter(|l| self.score.leaps_to(from, *l) != Some(to)).collect();
        let new = kept.len() == there.len();
        if new && kept.len() == MOST_LEAPS {
            return false;
        }
        self.modify(from, |e| {
            e.leaps = kept;
            e.leaps.extend(new.then_some(Leap { staff: to.staff.staff, voice: to.voice, len, way: None, bend: Bends::default() }));
        })
    }

    /// Draws or takes away one slur. Ends in between that belong to none are cleared, or they
    /// would become its own.
    fn set_slur(&mut self, (from, to): (Loc, Loc), phrase: bool, on: bool) {
        self.modify(from, |e| *e.slur_ends_mut(phrase).0 = on);
        self.shape_slur(if phrase { SlurId::Phrase(from) } else { SlurId::Slur(from) }, SlurShape::default());
        self.modify(to, |e| *e.slur_ends_mut(phrase).1 = on);
        let mut at = from;
        while let Some((next, e)) = self.score.next_event(at).filter(|n| (n.0.measure, n.0.at) < (to.measure, to.at)) {
            if e.slur_ends(phrase) != (false, false) {
                self.modify(next, |e| (*e.slur_ends_mut(phrase).0, *e.slur_ends_mut(phrase).1) = (false, false));
            }
            at = next;
        }
    }

    /// Puts a slur over or under its notes, or with `None` where the rules have it. It is then as
    /// if it had never been pulled.
    pub fn set_slur_way(&mut self, id: SlurId, way: Option<Way>) {
        if self.score.slur_shape(id).way != way {
            self.shape_slur(id, SlurShape { way, ..SlurShape::default() });
        }
    }

    /// Pulls a slur into shape, in the score or in its part.
    pub fn bend_slur(&mut self, id: SlurId, part: bool, to: Bend) {
        let mut shape = self.score.slur_shape(id);
        *shape.bends.of_mut(part) = to.clamped();
        self.shape_slur(id, shape);
    }

    pub fn remove_slur(&mut self, id: SlurId) {
        let Some((from, to)) = self.score.slur_ends(id) else { return };
        match id {
            SlurId::Slur(_) => self.set_slur((from, to), false, false),
            SlurId::Phrase(_) => self.set_slur((from, to), true, false),
            SlurId::Leap(..) => {
                self.toggle_leap(from, to);
            }
        }
    }

    fn shape_slur(&mut self, id: SlurId, shape: SlurShape) {
        if self.score.slur_shape(id) == shape {
            return;
        }
        match id {
            SlurId::Slur(l) => self.modify(l, |e| (e.set.slur, e.set.slur_bend) = (shape.way, shape.bends)),
            SlurId::Phrase(l) => self.modify(l, |e| (e.set.phrase, e.set.phrase_bend) = (shape.way, shape.bends)),
            SlurId::Leap(l, to) => {
                let i = self.score.event(l).and_then(|e| e.leaps.iter().position(|x| self.score.leaps_to(l, *x) == Some(to)));
                self.modify(l, |e| i.into_iter().for_each(|i| (e.leaps[i].way, e.leaps[i].bend) = (shape.way, shape.bends)))
            }
        };
    }

    /// Points a note's stem up or down, or with `None` where the rules have it.
    pub fn set_stem(&mut self, loc: Loc, way: Option<Way>) {
        if self.score.event(loc).is_some_and(|e| !e.is_rest() && e.set.stem != way) {
            self.modify(loc, |e| e.set.stem = way);
        }
    }

    /// Beams a note with the one before it, or not.
    pub fn set_beaming(&mut self, loc: Loc, beam: Beaming) {
        if self.score.event(loc).is_some_and(|e| !e.is_rest() && e.set.beam != beam) {
            self.modify(loc, |e| e.set.beam = beam);
        }
    }

    /// Puts strokes through a note's stem, or takes them off with 0.
    pub fn set_tremolo(&mut self, loc: Loc, strokes: u8) -> bool {
        self.modify(loc, |e| {
            if !e.is_rest() {
                e.tremolo = strokes.min(MAX_STROKES);
                if strokes == 0 {
                    // Without strokes there is nothing to alternate: both sides become a chord.
                    let more = std::mem::take(&mut e.alternate);
                    e.notes.extend(more);
                    sort_notes(&mut e.notes);
                }
            }
        })
    }

    /// Joins a note and the next, of equal length, into a tremolo between them. They must share no
    /// pitch and lie in one measure.
    pub fn join_tremolo(&mut self, loc: Loc, strokes: u8) -> bool {
        let (time, late) = (self.score.measures[loc.measure].time, self.score.late(loc.measure));
        let Some(a) = self.score.event(loc).cloned() else { return false };
        let Some((next, b)) = self.score.next_event(loc).map(|(l, e)| (l, e.clone())) else { return false };
        let shared = a.notes.iter().any(|n| b.notes.iter().any(|m| m.pitch == n.pitch));
        let between = !a.after.notes.is_empty() || !b.before.notes.is_empty();
        let plain = !a.is_rest() && !b.is_rest() && a.alternate.is_empty() && b.alternate.is_empty() && !between;
        if next.measure != loc.measure || a.dur.len() != b.dur.len() || shared || !plain {
            return false;
        }
        let whole = a.dur.len() * Frac::new(2, 1);
        let Some(dur) = Dur::exactly(whole, None) else { return false };
        if a.dur.tuplet.is_some() || decompose(late + loc.at, whole, time, None).is_empty() {
            return false;
        }
        let mut e = Event { dur, tremolo: strokes.clamp(1, MAX_STROKES), slur_end: a.slur_end || b.slur_end, phrase_end: a.phrase_end || b.phrase_end, after: b.after, gliss: b.gliss, ..a };
        e.notes.iter_mut().for_each(|n| n.tie = false);
        e.alternate = b.notes.iter().map(|n| Note { head: n.head, ..Note::new(n.pitch) }).collect();
        self.splice(loc, whole, vec![e])
    }

    /// Parts a two-note tremolo into the two notes it alternates.
    pub fn part_tremolo(&mut self, loc: Loc) -> bool {
        let Some(e) = self.score.event(loc).cloned().filter(|e| !e.alternate.is_empty()) else { return false };
        let len = e.dur.len();
        let Some(dur) = Dur::exactly(len / Frac::new(2, 1), None) else { return false };
        let second = Event { slur_end: e.slur_end, phrase_end: e.phrase_end, after: e.after.clone(), gliss: e.gliss, ..Event::chord(dur, e.alternate.clone()) };
        let first = Event { dur, tremolo: 0, alternate: vec![], slur_end: false, phrase_end: false, after: Graces::default(), gliss: false, ..e };
        self.splice(loc, len, vec![first, second])
    }

    pub(crate) fn set_directions(&mut self, staff: StaffId, measure: usize, mut directions: Vec<Direction>) {
        directions.sort_by_key(Direction::order);
        self.apply(Op::Directions { staff, measure, directions });
    }

    /// Adds a mark to a staff. A line takes the place of any of its kind it would overlap, and a
    /// dynamic or chord symbol that of another at the same moment.
    pub fn add_direction(&mut self, staff: StaffId, measure: usize, mut d: Direction) {
        for id in self.score.lines_during(staff, (measure, d.at), &d.kind).into_iter().rev() {
            if self.score.direction(id).is_some_and(|o| o.above == d.above) {
                self.remove_direction(id);
            }
        }
        let mut all = self.score.staff_measure(staff, measure).directions.clone();
        if matches!(d.kind, DirectionKind::Dynamic(_) | DirectionKind::Chord(_)) {
            let stays = |o: &Direction| o.at != d.at || o.above != d.above || !o.kind.is_like(&d.kind);
            // It goes where the one before was moved to.
            let moved = all.iter().find(|o| !stays(o)).map(|o| o.moved).filter(|_| d.moved == Moved::default());
            all.retain(stays);
            d.moved = moved.unwrap_or(d.moved);
        }
        if !all.iter().any(|o| o.is_same(&d)) {
            all.push(d);
        }
        self.set_directions(staff, measure, all);
    }

    pub fn remove_direction(&mut self, id: DirectionId) {
        let mut all = self.score.staff_measure(id.staff, id.measure).directions.clone();
        if id.index < all.len() {
            all.remove(id.index);
            self.set_directions(id.staff, id.measure, all);
        }
    }

    /// Changes what a mark says, leaving it where it is.
    pub fn set_direction(&mut self, id: DirectionId, kind: DirectionKind) {
        let mut all = self.score.staff_measure(id.staff, id.measure).directions.clone();
        if let Some(d) = all.get_mut(id.index) {
            d.kind = kind;
            self.set_directions(id.staff, id.measure, all);
        }
    }

    /// Has a line start and end at other moments, as far as the next of its kind on either side lets it.
    /// Returns what it is known by from then on.
    pub fn set_line(&mut self, id: DirectionId, from: (usize, Frac), to: (usize, Frac)) -> Option<DirectionId> {
        let old = self.score.direction(id)?.clone();
        let start = (id.measure, old.at);
        let (mut from, mut to) = (from, to);
        let mut reach = old.kind.clone();
        *reach.len_mut()? = self.score.between(from.min(start), to);
        for other in self.score.lines_during(id.staff, from.min(start), &reach) {
            let Some(o) = self.score.direction(other).filter(|o| other != id && o.above == old.above) else { continue };
            let begins = (other.measure, o.at);
            if begins >= start {
                to = to.min(begins);
            } else {
                from = from.max(self.score.later(begins, o.kind.len()?));
            }
        }
        if from.1 >= self.score.measures.get(from.0)?.len() {
            from = (from.0 + 1, Frac::ZERO);
        }
        if from.0 >= self.score.measures.len() || from >= to {
            return None;
        }
        let mut new = Direction { at: from.1, ..old };
        *new.kind.len_mut()? = self.score.between(from, to);
        let is = new.clone();
        self.remove_direction(id);
        self.add_direction(id.staff, from.0, new);
        let index = self.score.staff_measure(id.staff, from.0).directions.iter().position(|d| d.is_same(&is))?;
        Some(DirectionId { staff: id.staff, measure: from.0, index })
    }

    /// Puts a mark about loudness over the staff, for the upper voices, or back under it for all.
    /// Another of its kind that is there already goes.
    pub fn set_above(&mut self, id: DirectionId, above: bool) {
        if let Some(d) = self.score.direction(id).filter(|d| d.kind.is_loudness() && d.above != above).cloned() {
            self.remove_direction(id);
            self.add_direction(id.staff, id.measure, Direction { above, moved: Moved::default(), ..d });
        }
    }

    /// Moves a staff down by giving it more room above, everywhere or on the line of a measure, in
    /// the score or in its part.
    pub fn set_room(&mut self, staff: StaffId, measure: Option<usize>, part: bool, to: i16) {
        let mut room = self.score.room(staff, measure);
        if room.of(part) != to {
            *room.of_mut(part) = to.clamp(-FURTHEST, FURTHEST);
            self.apply(Op::Room { staff, measure, room });
        }
    }

    /// Moves a mark from where it would be placed, in the score or in its part.
    pub fn move_mark(&mut self, id: MarkId, part: bool, to: [i16; 2]) {
        let to = to.map(|x| x.clamp(-FURTHEST, FURTHEST));
        if self.score.moved(id).is_none_or(|m| m.of(part) == to) {
            return;
        }
        match id {
            MarkId::Direction(id) => {
                let mut all = self.score.staff_measure(id.staff, id.measure).directions.clone();
                *all[id.index].moved.of_mut(part) = to;
                self.set_directions(id.staff, id.measure, all);
            }
            MarkId::Dynamic(loc) => {
                self.modify(loc, |e| *e.dynamic_moved.of_mut(part) = to);
            }
            MarkId::Slur(_) => {}
            MarkId::Heading(id) => self.set_info(id.measure, |i| {
                let mut by = i.heading_moved(id.heading).unwrap_or_default();
                *by.of_mut(part) = to;
                i.move_heading(id.heading, by);
            }),
        }
    }

    /// Silences whole measures on the given staves, in every voice, and removes their marks. A clef
    /// change among the notes moves to the next barline, so that what follows looks the same.
    pub fn clear(&mut self, staves: &[StaffId], measures: std::ops::Range<usize>) {
        for &s in staves {
            for m in measures.clone() {
                for v in 0..VOICES {
                    self.set_voice(s, m, v, vec![]);
                }
                self.set_directions(s, m, vec![]);
                self.apply(Op::Cue { staff: s, measure: m, cue: None });
                self.apply(Op::Fermata { staff: s, measure: m, fermata: None });
                self.apply(Op::Repeats { staff: s, measure: m, repeats: None });
                let here = self.score.staff_measure(s, m);
                if let Some(last) = here.clefs.last().map(|c| c.clef) {
                    self.apply(Op::Clefs { staff: s, measure: m, clef: here.clef, clefs: vec![] });
                    if m + 1 < self.score.measures.len() && self.score.staff_measure(s, m + 1).clef.is_none() {
                        self.set_clef_from(s, m + 1, Frac::ZERO, last);
                    }
                }
            }
        }
    }

    /// Pastes measures with their top-left at the given staff. Measures whose length differs from
    /// the source are skipped, and measures added at the end if needed. Returns how many were written.
    pub fn paste(&mut self, clip: &Clip, staff: StaffId, measure: usize) -> usize {
        let ids = self.score.staff_ids().skip_while(|s| *s != staff);
        // Staves that aren't there are passed over.
        let ids: Vec<StaffId> = ids.filter(|s| *s == staff || self.score.is_there(*s, measure.min(self.score.measures.len() - 1))).collect();
        let over = (measure + clip.measures()).saturating_sub(self.score.measures.len());
        if over > 0 {
            self.append_measures(over);
        }
        let mut written = 0;
        for (id, src) in ids.into_iter().zip(&clip.staves) {
            for (i, m) in src.iter().enumerate() {
                let at = measure + i;
                if self.score.measures.get(at).is_some_and(|info| info.len() == clip.bars[i].len) {
                    for (voice, events) in m.voices.iter().enumerate() {
                        self.apply(Op::Voice { staff: id, measure: at, voice, events: events.clone() });
                    }
                    self.set_directions(id, at, m.directions.clone());
                    self.apply(Op::Fermata { staff: id, measure: at, fermata: m.fermata });
                    self.apply(Op::Repeats { staff: id, measure: at, repeats: m.repeats });
                    written += 1;
                }
            }
            for m in measure.saturating_sub(1)..(measure + src.len()).min(self.score.measures.len()) {
                for v in 0..VOICES {
                    self.clean_ties(id, m, v);
                }
            }
        }
        written
    }

    /// Transposes everything on the staves by an interval, but for unpitched percussion.
    pub fn transpose(&mut self, staves: &[StaffId], measures: std::ops::Range<usize>, by: Interval) {
        for &s in staves {
            // What is repeated from before stays as it was there.
            let far = measures.clone().take(4).filter(|m| self.score.repeats(s, *m).is_some_and(|n| m - n < measures.start));
            far.collect::<Vec<_>>().into_iter().for_each(|m| { self.write_out(&[s], m..m + 1); });
            for m in measures.clone() {
                if self.score.parts[s.part].at(m).is_kit() {
                    continue;
                }
                for v in 0..VOICES {
                    let mut events = self.score.voice(s, m, v).to_vec();
                    for e in &mut events {
                        let top = e.top();
                        for p in e.pitches_mut() {
                            *p = Some(p.transpose(by)).filter(|p| p.is_valid()).unwrap_or(*p);
                        }
                        if let (Some(top), Some(o)) = (top, &mut e.ornament) {
                            o.follow(top, by);
                        }
                    }
                    self.apply(Op::Voice { staff: s, measure: m, voice: v, events });
                }
                let mut marks = self.score.staff_measure(s, m).directions.clone();
                let mut chords = marks.iter_mut().filter_map(|d| if let DirectionKind::Chord(h) = &mut d.kind { Some(h) } else { None }).peekable();
                if chords.peek().is_some() {
                    chords.for_each(|h| *h = h.transpose(by));
                    self.set_directions(s, m, marks);
                }
            }
            for m in measures.start.saturating_sub(1)..measures.end {
                for v in 0..VOICES {
                    self.clean_ties(s, m, v);
                }
            }
        }
    }

    /// Transposes everything, and the key signatures with it. Where that would take a key past seven
    /// accidentals, all of it goes to the other name of the same place.
    pub fn transpose_score(&mut self, by: Interval) {
        let keys: Vec<Key> = self.score.measures.iter().map(|m| m.key).collect();
        let staves: Vec<StaffId> = self.score.staff_ids().collect();
        let other = |d: i8| Interval::new(by.diatonic + d, by.chromatic);
        let fits = |by: &Interval| keys.iter().all(|k| k.transpose(*by).1 == *by);
        let one = [by, other(1), other(-1)].into_iter().find(fits);
        // Few scores go so far that no one interval does. Each stretch in a key then has its own.
        let mut from = 0;
        for stretch in keys.chunk_by(|a, b| one.is_some() || a == b) {
            let to = from + stretch.len();
            self.transpose(&staves, from..to, one.unwrap_or(stretch[0].transpose(by).1));
            from = to;
        }
        for (measure, key) in keys.iter().enumerate() {
            let info = MeasureInfo { key: key.transpose(one.unwrap_or(by)).0, ..self.score.measures[measure].clone() };
            self.apply(Op::Info { measure, info });
        }
    }

    pub fn set_clef(&mut self, staff: StaffId, measure: usize, clef: Option<Clef>) {
        let clefs = self.score.staff_measure(staff, measure).clefs.clone();
        self.apply(Op::Clefs { staff, measure, clef, clefs });
    }

    /// Puts a clef before what starts at a moment, up to the next change. The clef that was in force
    /// before that moment takes away a change there.
    pub fn set_clef_from(&mut self, staff: StaffId, measure: usize, at: Frac, clef: Clef) {
        if at.is_zero() {
            self.set_clef(staff, measure, None);
            if self.score.clef_at(staff, measure) != clef {
                self.set_clef(staff, measure, Some(clef));
            }
            return;
        }
        let here = self.score.staff_measure(staff, measure);
        let (start, mut clefs) = (here.clef, here.clefs.clone());
        clefs.retain(|c| c.at != at);
        let i = clefs.partition_point(|c| c.at < at);
        let before = i.checked_sub(1).map_or_else(|| self.score.clef_at(staff, measure), |i| clefs[i].clef);
        if before != clef {
            clefs.insert(i, ClefChange { at, clef });
        }
        self.apply(Op::Clefs { staff, measure, clef: start, clefs });
    }

    pub fn set_header(&mut self, header: Header) {
        self.apply(Op::Header(header));
    }

    pub fn set_style(&mut self, style: Style) {
        self.apply(Op::Style(style));
    }

    /// Edits the measure's shared details. Use [`set_time`](Tx::set_time) and
    /// [`set_key`](Tx::set_key) for those, since they carry forward.
    pub fn set_info(&mut self, measure: usize, f: impl FnOnce(&mut MeasureInfo)) {
        let old = self.score.measures[measure].clone();
        let mut info = old.clone();
        f(&mut info);
        info.time = old.time;
        info.key = old.key;
        info.actual = old.actual;
        info.settle();
        self.apply(Op::Info { measure, info });
    }

    /// Sets the key from a measure up to the next key change.
    pub fn set_key(&mut self, from: usize, key: Key) {
        let old = self.score.measures[from].key;
        for m in from..self.score.measures.len() {
            let mut info = self.score.measures[m].clone();
            if info.key != old {
                break;
            }
            info.key = key;
            self.apply(Op::Info { measure: m, info });
        }
    }

    /// Puts repeat signs around measures, replacing any inside, to be played twice.
    pub fn repeat(&mut self, measures: std::ops::Range<usize>) {
        for m in measures.clone() {
            let (first, last) = (m == measures.start, m + 1 == measures.end);
            self.set_info(m, |i| {
                i.repeat_start = first;
                i.repeat_end = if last { i.repeat_end.or(Some(2)) } else { None };
            });
        }
    }

    /// Puts measures under an ending bracket for these times through, or none. All but the last
    /// ending of a repeat go back, so one with a number after it, or `1`, gets a repeat sign.
    pub fn set_ending(&mut self, measures: std::ops::Range<usize>, times: &[u8]) {
        for m in measures.clone() {
            self.set_info(m, |i| i.ending = times.to_vec());
        }
        if times.contains(&1) {
            self.set_info(measures.end - 1, |i| i.repeat_end = i.repeat_end.or(Some(2)));
        }
        // An ending that now has another after it must go back too.
        let before = measures.start.checked_sub(1).filter(|b| {
            let e = &self.score.measures[*b].ending;
            !e.is_empty() && times.first().is_some_and(|t| e.last() < Some(t))
        });
        if let Some(b) = before {
            self.set_info(b, |i| i.repeat_end = i.repeat_end.or(Some(2)));
        }
    }

    fn silent_column(&self, info: MeasureInfo) -> Column {
        Column {
            info,
            staves: self
                .score
                .parts
                .iter()
                .map(|p| vec![StaffMeasure::default(); p.staves.len()])
                .collect(),
            changes: vec![],
        }
    }

    pub fn append_measures(&mut self, count: usize) {
        let at = self.score.measures.len();
        let last = self.score.measures[at - 1].clone();
        let mut tail = MeasureInfo::new(last.time, last.key);
        let mut columns = vec![self.silent_column(tail.clone()); count.saturating_sub(1)];
        // The final barline stays at the end.
        tail.barline = last.barline;
        columns.push(self.silent_column(tail));
        self.apply(Op::Info { measure: at - 1, info: MeasureInfo { barline: Barline::Single, ..last } });
        self.apply(Op::InsertMeasures { at, columns });
    }

    /// Inserts empty measures before `at`, in the time and key found there.
    pub fn insert_measures(&mut self, at: usize, count: usize) {
        self.part_repeats(at);
        let here = &self.score.measures[at];
        let mut info = MeasureInfo::new(here.time, here.key);
        // In the middle of an ending, there is more of it.
        if at > 0 && self.score.measures[at - 1].ending == here.ending {
            info.ending = here.ending.clone();
        }
        let mut col = self.silent_column(info);
        for id in self.score.staff_ids().filter(|id| self.score.is_extra(*id)) {
            col.staves[id.part][id.staff].divided = self.score.is_there(id, at) && !self.score.opens(id, at);
        }
        let more = col.info.len() * Frac::new(count as i64, 1);
        self.resize_lines_across(at, |_| more);
        self.apply(Op::InsertMeasures { at, columns: vec![col; count] });
    }

    /// Removes measures, always leaving at least one.
    pub fn remove_measures(&mut self, measures: std::ops::Range<usize>) {
        let total = self.score.measures.len();
        let count = measures.len().min(total - 1);
        if count == 0 {
            return;
        }
        self.part_repeats(measures.start + count);
        let barline = self.score.measures[total - 1].barline;
        let gone = self.score.between((measures.start, Frac::ZERO), (measures.start + count, Frac::ZERO));
        self.resize_lines_across(measures.start, |after| Frac::ZERO - after.min(gone));
        let next = self.playing(measures.start + count);
        self.apply(Op::RemoveMeasures { at: measures.start, count });
        self.go_on_playing(measures.start, next);
        if measures.end == total {
            self.set_info(self.score.measures.len() - 1, |i| i.barline = barline);
        }
        if measures.start > 0 {
            for s in self.score.staff_ids().collect::<Vec<_>>() {
                for v in 0..VOICES {
                    self.clean_ties(s, measures.start - 1, v);
                }
            }
        }
    }

    /// Changes the length of every line and gradual change of tempo that runs over the barline
    /// before a measure, given how much of it lies after.
    fn resize_lines_across(&mut self, measure: usize, change: impl Fn(Frac) -> Frac) {
        for m in 0..measure.min(self.score.measures.len()) {
            let mut info = self.score.measures[m].clone();
            for t in &mut info.tempos {
                let before = self.score.between((m, t.at), (measure, Frac::ZERO));
                if let Pace::Gradual(g) = &mut t.kind
                    && g.len > before
                {
                    g.len += change(g.len - before);
                }
            }
            self.apply(Op::Info { measure: m, info });
        }
        for staff in self.score.staff_ids().collect::<Vec<_>>() {
            for m in 0..measure.min(self.score.measures.len()) {
                let mut all = self.score.staff_measure(staff, m).directions.clone();
                for d in &mut all {
                    if let Some(len) = d.kind.len_mut() {
                        let before = self.score.between((m, d.at), (measure, Frac::ZERO));
                        if *len > before {
                            *len += change(*len - before);
                        }
                    }
                }
                self.set_directions(staff, m, all);
                for voice in 0..VOICES {
                    let mut events = self.score.voice(staff, m, voice).to_vec();
                    if events.iter().all(|e| e.leaps.is_empty()) {
                        continue;
                    }
                    let mut at = Frac::ZERO;
                    for e in &mut events {
                        let before = self.score.between((m, at), (measure, Frac::ZERO));
                        for l in e.leaps.iter_mut().filter(|l| l.len >= before) {
                            l.len += change(l.len - before);
                        }
                        at += e.dur.len();
                    }
                    self.apply(Op::Voice { staff, measure: m, voice, events });
                }
            }
        }
    }

    pub fn insert_part(&mut self, at: usize, instrument: Instrument) {
        let part = Part::empty(instrument, self.score.measures.len());
        self.apply(Op::InsertPart { at, part: Box::new(part) });
    }

    /// Changes what an instrument is called.
    pub fn rename_part(&mut self, at: usize, name: &str, short: &str) {
        let mut part = self.score.parts[at].clone();
        let old = std::mem::replace(&mut part.instrument.name, name.into());
        part.instrument.short = short.into();
        part.rename_later(&old);
        self.replace_part(at, part);
    }

    /// Adds a part in its usual place, numbering it if there are others for the same instrument.
    pub fn add_player(&mut self, instrument: Instrument) {
        let id = instrument.id.clone();
        self.insert_part(place(self.score.parts.iter().map(|p| &p.instrument), &instrument), instrument);
        self.number_parts(&id);
    }

    /// Removes a part, and closes the gap in the numbers of those for the same instrument.
    pub fn drop_player(&mut self, at: usize) {
        let id = self.score.parts[at].instrument.id.clone();
        self.remove_part(at);
        self.number_parts(&id);
    }

    fn number_parts(&mut self, id: &str) {
        let mine = |i: &&mut Instrument| i.id == id;
        let mut all: Vec<Instrument> = self.score.parts.iter().map(|p| p.instrument.clone()).collect();
        number(all.iter_mut().filter(mine));
        for (at, instrument) in all.into_iter().enumerate() {
            if self.score.parts[at].instrument != instrument {
                let mut part = self.score.parts[at].clone();
                let old = std::mem::replace(&mut part.instrument, instrument);
                part.rename_later(&old.name);
                self.replace_part(at, part);
            }
        }
    }

    /// Has a player take up another instrument from a measure on, up to the next change. Taking up
    /// the one played before that removes a change. Notes keep their pitch, or go to the nearest
    /// sound of a kit.
    pub fn set_instrument(&mut self, at: usize, measure: usize, instrument: Instrument) {
        let mut part = self.score.parts[at].clone();
        if instrument.clefs.len() != part.own_staves() || instrument.is_kit() && part.staves.len() > 1 {
            return;
        }
        let end = part.changes.iter().map(|c| c.measure).find(|m| *m > measure).unwrap_or(self.score.measures.len());
        part.changes.retain(|c| c.measure != measure);
        if measure == 0 {
            part.instrument = instrument;
        } else if *part.at(measure) != instrument {
            let i = part.changes.partition_point(|c| c.measure < measure);
            part.changes.insert(i, InstrumentChange { measure, instrument });
        }
        // What is now the same as before is no change.
        let mut now = part.instrument.clone();
        part.changes.retain(|c| std::mem::replace(&mut now, c.instrument.clone()) != c.instrument);
        let new = part.at(measure).clone();
        if new.is_kit() {
            for m in part.staves.iter_mut().flat_map(|s| &mut s.measures[measure..end]) {
                m.voices.iter_mut().for_each(|v| new.fit(v));
            }
        }
        if part != self.score.parts[at] {
            self.replace_part(at, part);
        }
    }

    /// Gives an unpitched instrument of a part other sounds, wherever it is played. Notes for a
    /// sound that was written at the first of each pair of places move to the second. Those for a
    /// sound that is gone move to the nearest.
    pub fn set_kit(&mut self, at: usize, old: &Instrument, new: Instrument, moved: &[(Pitch, Pitch)]) {
        if !old.is_kit() || !new.is_kit() || new.clefs != old.clefs || *old == new {
            return;
        }
        let mut part = self.score.parts[at].clone();
        for m in (0..self.score.measures.len()).filter(|m| self.score.parts[at].at(*m) == old) {
            for s in &mut part.staves {
                s.measures[m].voices.iter_mut().for_each(|v| new.fit_with(v, moved));
            }
        }
        for i in std::iter::once(&mut part.instrument).chain(part.changes.iter_mut().map(|c| &mut c.instrument)) {
            if i == old {
                *i = new.clone();
            }
        }
        self.replace_part(at, part);
    }

    /// What each part plays in a measure, if there is such a measure.
    fn playing(&self, measure: usize) -> Vec<Instrument> {
        let all = self.score.parts.iter().filter(|_| measure < self.score.measures.len());
        all.map(|p| p.at(measure).clone()).collect()
    }

    /// Changes instruments where measures before have gone and their changes with them.
    fn go_on_playing(&mut self, measure: usize, instruments: Vec<Instrument>) {
        for (at, instrument) in instruments.into_iter().enumerate() {
            if *self.score.parts[at].at(measure) != instrument || measure == 0 && self.score.parts[at].change_at(0).is_some() {
                self.set_instrument(at, measure, instrument);
            }
        }
    }

    pub(crate) fn replace_part(&mut self, at: usize, part: Part) {
        let cues = self.lift_cues(at);
        self.apply(Op::RemovePart { at });
        self.apply(Op::InsertPart { at, part: Box::new(part) });
        self.lay_cues(cues, at, |p| p);
    }

    pub fn remove_part(&mut self, at: usize) {
        self.lift_cues(at);
        self.apply(Op::RemovePart { at });
    }

    pub fn move_part(&mut self, from: usize, to: usize) {
        let cues = self.lift_cues(from);
        let without = |p: usize| if p > from { p - 1 } else { p };
        let new = |p: usize| if without(p) >= to { without(p) + 1 } else { without(p) };
        let mut part = self.score.parts[from].clone();
        part.renumber_cues(new);
        self.apply(Op::RemovePart { at: from });
        self.apply(Op::InsertPart { at: to, part: Box::new(part) });
        self.lay_cues(cues, to, new);
    }

    /// Makes a measure shorter or longer than its time signature says, as for a pickup, or as long as
    /// that. Fails, changing nothing, if there is something in the part that would go.
    pub fn set_length(&mut self, measure: usize, len: Frac) -> bool {
        let info = self.score.measures[measure].clone();
        let old = info.len();
        if len <= Frac::ZERO || !len.is_dyadic() {
            return false;
        }
        let staves: Vec<StaffId> = self.score.staff_ids().collect();
        let taken = |s: &StaffMeasure| {
            // Tuplets stay whole, rests and all.
            let solid = |e: &Event| !e.is_rest() || e.dur.tuplet.is_some();
            let sounds = |v: &Vec<Event>| with_onsets(v).any(|(at, e)| solid(e) && at + e.dur.len() > len);
            s.voices.iter().any(sounds) || s.directions.iter().any(|d| d.at >= len) || s.clefs.iter().any(|c| c.at >= len)
        };
        let full = self.score.written_out();
        if staves.iter().any(|s| taken(full.staff_measure(*s, measure))) || info.tempos.iter().any(|t| t.at >= len) {
            return false;
        }
        self.write_out(&staves, measure..measure + 1);
        self.part_repeats(measure + 1);
        self.resize_lines_across(measure + 1, |_| len - old);
        let actual = (len != info.time.len()).then_some(len);
        self.apply(Op::Info { measure, info: MeasureInfo { actual, ..info.clone() } });
        let late = self.score.late(measure);
        for staff in staves {
            for voice in 0..VOICES {
                let events = self.score.voice(staff, measure, voice);
                if events.is_empty() {
                    continue;
                }
                let end = with_onsets(events).filter(|(_, e)| !e.is_rest() || e.dur.tuplet.is_some()).map(|(at, e)| at + e.dur.len()).last().unwrap_or(Frac::ZERO);
                // Rests that still fit stay as they are.
                let mut kept: Vec<Event> = Vec::new();
                let mut at = Frac::ZERO;
                for e in events {
                    if at + e.dur.len() > len.min(old) || at >= end && len < old {
                        break;
                    }
                    at += e.dur.len();
                    kept.push(e.clone());
                }
                kept.extend(rests(late + at, len - at, info.time, None));
                let events = if kept.iter().all(Event::is_rest) { vec![] } else { kept };
                self.apply(Op::Voice { staff, measure, voice, events });
            }
        }
        true
    }

    /// Sets the time signature from a measure up to the next change, moving barlines through the
    /// music and splitting notes across them with ties. Fails, changing nothing, if a tuplet
    /// would straddle a new barline.
    pub fn set_time(&mut self, from: usize, time: TimeSig) -> bool {
        let old_time = self.score.measures[from].time;
        let end = (from..self.score.measures.len())
            .find(|m| self.score.measures[*m].time != old_time)
            .unwrap_or(self.score.measures.len());
        if old_time == time {
            return true;
        }
        if (old_time.beats, old_time.unit) == (time.beats, time.unit) {
            // Only written or divided another way.
            for m in from..end {
                let info = MeasureInfo { time, ..self.score.measures[m].clone() };
                self.apply(Op::Info { measure: m, info });
            }
            return true;
        }
        if from == 0 && !self.score.is_counted(0) && self.score.measures[0].len() < time.len() && end > 1 {
            // A pickup stays as it is.
            let done = self.set_time(1, time);
            if done {
                let info = MeasureInfo { time, ..self.score.measures[0].clone() };
                self.apply(Op::Info { measure: 0, info });
            }
            return done;
        }
        let staves: Vec<StaffId> = self.score.staff_ids().collect();
        if staves.iter().any(|s| (from..end).any(|m| self.score.repeats(*s, m).is_some())) {
            // Barlines go through what is repeated as well, if they can.
            let mut full = self.score.written_out().into_owned();
            full.parts.iter_mut().flat_map(|p| &mut p.staves).flat_map(|s| &mut s.measures).for_each(|m| m.repeats = None);
            let mut trial = Document::new(full);
            if !trial.edit(|t| t.set_time(from, time)) {
                return false;
            }
            self.write_out(&staves, from..end);
        }
        self.part_repeats(end);
        let total: Frac = self.score.measures[from..end].iter().map(MeasureInfo::len).sum();
        let bars = total / time.len();
        let count = ((bars.num() + bars.den() - 1) / bars.den()).max(1) as usize;

        // Marks and signs keep their moment, or get as near as a barline allows.
        let blank = MeasureInfo::new(time, self.score.measures[from].key);
        let mut infos = vec![blank; count];
        let mut start = Frac::ZERO;
        for old in &self.score.measures[from..end] {
            let bars = |at: Frac| at / time.len();
            let stop = start + old.len();
            let first = (bars(start).num() / bars(start).den()) as usize;
            let last = ((bars(stop).num() - 1) / bars(stop).den()) as usize;
            let i = &mut infos[first.min(count - 1)];
            i.rehearsal = i.rehearsal.take().or_else(|| old.rehearsal.clone());
            i.repeat_start |= old.repeat_start;
            i.segno |= old.segno;
            i.coda |= old.coda;
            let i = &mut infos[last.min(count - 1)];
            i.repeat_end = i.repeat_end.or(old.repeat_end);
            i.to_coda |= old.to_coda;
            i.fine |= old.fine;
            i.jump = i.jump.or(old.jump);
            i.turn = i.turn.or(old.turn);
            i.fermata = i.fermata.or(old.fermata);
            for i in &mut infos[first.min(count - 1)..=last.min(count - 1)] {
                i.key = old.key;
                if i.ending.is_empty() {
                    i.ending = old.ending.clone();
                }
            }
            for t in old.paces() {
                let now = start + t.at;
                let bar = now.floor_to(time.len());
                infos[(bar / time.len()).num() as usize].set_pace(now - bar, t.kind);
            }
            start = stop;
        }
        infos[count - 1].barline = self.score.measures[end - 1].barline;
        let mut columns: Vec<Column> = infos.into_iter().map(|i| self.silent_column(i)).collect();

        for id in self.score.staff_ids().collect::<Vec<_>>() {
            // Marks and clefs keep their moment, whichever measure that now falls in.
            let mut before = Frac::ZERO;
            for m in from..end {
                let place = |at: Frac| {
                    let now = before + at;
                    let start = now.floor_to(time.len());
                    ((start / time.len()).num() as usize, now - start)
                };
                let old = self.score.staff_measure(id, m);
                if old.turn.is_some() {
                    // As the barline before the end of this one.
                    let bars = (before + self.score.measures[m].len()) / time.len();
                    let last = ((bars.num() - 1) / bars.den()) as usize;
                    columns[last].staves[id.part][id.staff].turn = old.turn;
                }
                if self.score.is_extra(id) && self.score.is_there(id, m) {
                    let bars = (before + self.score.measures[m].len()) / time.len();
                    let last = ((bars.num() - 1) / bars.den()) as usize;
                    columns[place(Frac::ZERO).0..=last].iter_mut().for_each(|c| c.staves[id.part][id.staff].divided = true);
                }
                if old.room != Room::default() {
                    columns[place(Frac::ZERO).0].staves[id.part][id.staff].room = old.room;
                }
                if old.cue.is_some() {
                    let bars = (before + self.score.measures[m].len()) / time.len();
                    let last = ((bars.num() - 1) / bars.den()) as usize;
                    for column in &mut columns[place(Frac::ZERO).0..=last] {
                        column.staves[id.part][id.staff].cue = old.cue;
                    }
                }
                if let Some(f) = old.pause() {
                    columns[place(Frac::ZERO).0].staves[id.part][id.staff].fermata = Some(f);
                }
                for d in &old.directions {
                    let (i, at) = place(d.at);
                    columns[i].staves[id.part][id.staff].directions.push(Direction { at, ..d.clone() });
                }
                let first = old.clef.map(|clef| ClefChange { at: Frac::ZERO, clef });
                for c in first.iter().chain(&old.clefs) {
                    let (i, at) = place(c.at);
                    let new = &mut columns[i].staves[id.part][id.staff];
                    if at.is_zero() { new.clef = Some(c.clef) } else { new.clefs.push(ClefChange { at, ..*c }) }
                }
                before += self.score.measures[m].len();
            }
            for voice in 0..VOICES {
                if (from..end).all(|m| self.score.voice(id, m, voice).is_empty()) {
                    continue;
                }
                let mut stream = Vec::new();
                let mut start = Frac::ZERO;
                for m in from..end {
                    let events = self.score.voice(id, m, voice);
                    // A barline may fall on a note inside a tuplet, but still can't part it.
                    let part = |(a, b, _): &(Frac, Frac, Tuplet)| {
                        let (a, b) = (start + *a, start + *b);
                        a.floor_to(time.len()) + time.len() < b
                    };
                    if self.tuplet_spans(Loc { staff: id, measure: m, voice, at: Frac::ZERO }).iter().any(part) {
                        return false;
                    }
                    stream.extend(filled(events, &self.score.measures[m], self.score.late(m)));
                    start += self.score.measures[m].len();
                }
                let Some(bars) = rebar(&stream, time, count) else { return false };
                for (column, events) in columns.iter_mut().zip(bars) {
                    let silent = events.iter().all(|e| e.is_rest() && e.dynamic.is_none());
                    column.staves[id.part][id.staff].voices[voice] = if silent { vec![] } else { events };
                }
            }
        }
        // Players change at the barline before, or as soon as they can.
        for (part, p) in self.score.parts.iter().enumerate() {
            for c in p.changes.iter().filter(|c| (from..end).contains(&c.measure)) {
                let at = self.score.between((from, Frac::ZERO), (c.measure, Frac::ZERO)) / time.len();
                let i = ((at.num() / at.den()) as usize).max(usize::from(from == 0));
                if let Some(column) = columns.get_mut(i) {
                    column.changes.retain(|c| c.0 != part);
                    column.changes.push((part, c.instrument.clone()));
                }
            }
            let mut now = p.at(from);
            for column in &mut columns {
                now = column.changes.iter().find(|c| c.0 == part).map_or(now, |c| &c.1);
                if now.is_kit() {
                    column.staves[part].iter_mut().flat_map(|s| &mut s.voices).for_each(|v| now.fit(v));
                }
            }
        }
        let next = self.playing(end);
        self.apply(Op::InsertMeasures { at: end, columns });
        self.apply(Op::RemoveMeasures { at: from, count: end - from });
        self.go_on_playing(from + count, next);
        true
    }
}

impl Part {
    /// Gives a new name to the first instrument where it is taken up again.
    fn rename_later(&mut self, old: &str) {
        for c in self.changes.iter_mut().filter(|c| c.instrument.id == self.instrument.id && c.instrument.name == old) {
            c.instrument = self.instrument.clone();
        }
    }
}

fn strip(e: &mut Event) {
    e.artics.clear();
    e.slur_start = false;
    e.slur_end = false;
    e.leaps.clear();
    e.phrase_start = false;
    e.phrase_end = false;
    e.tremolo = 0;
    e.alternate.clear();
    e.before = Graces::default();
    e.after = Graces::default();
    e.ornament = None;
    e.arpeggio = None;
    e.gliss = false;
    e.lyrics.clear();
    e.set = ByHand::default();
}

/// Cuts a stream of events into measures of `time`.
fn rebar(stream: &[Event], time: TimeSig, count: usize) -> Option<Vec<Vec<Event>>> {
    let mut bars = vec![Vec::new()];
    let mut at = Frac::ZERO;
    for e in stream {
        let mut left = e.dur.len();
        let mut pieces: Vec<Event> = Vec::new();
        let mut breaks = Vec::new();
        while !left.is_zero() {
            let room = time.len() - at;
            let len = left.min(room);
            if e.dur.tuplet.is_some() && len < left {
                return None;
            }
            let durs = if e.is_rest() && e.dur.tuplet.is_none() {
                decompose(at, len, time, None)
            } else if len == e.dur.len() {
                vec![e.dur]
            } else {
                Dur::exactly(len, None).map_or_else(|| decompose(at, len, time, None), |d| vec![d])
            };
            pieces.extend(durs.into_iter().map(|d| Event { dur: d, ..e.clone() }));
            left = left - len;
            at += len;
            if at == time.len() {
                breaks.push(pieces.len());
                at = Frac::ZERO;
            }
        }
        let last_tie = e.notes.clone();
        let mut pieces = respell(e, pieces.iter().map(|p| p.dur).collect());
        if let Some(l) = pieces.last_mut() {
            // What is tied on goes on being so.
            for (n, was) in l.notes.iter_mut().zip(last_tie) {
                n.tie = was.tie;
            }
        }
        for (i, p) in pieces.into_iter().enumerate() {
            bars.last_mut()?.push(p);
            if breaks.contains(&(i + 1)) {
                bars.push(Vec::new());
            }
        }
    }
    if !at.is_zero() {
        bars.last_mut()?.extend(rests(at, time.len() - at, time, None));
    } else {
        bars.pop();
    }
    bars.resize(count, Vec::new());
    Some(bars)
}
