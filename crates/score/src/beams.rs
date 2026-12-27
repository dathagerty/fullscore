//! Which notes share a beam, and which way their stems point.

use crate::*;
use std::collections::HashMap;
use std::ops::Range;

/// Notes of one voice under a beam.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Beamed {
    pub voice: usize,
    pub events: Range<usize>,
}

/// One stretch of beam: its level from the stem's end, the notes it goes over, and for one that
/// only sticks out of a single stem whether it does so to the right.
pub type BeamRun = (usize, Range<usize>, bool);

/// The stretches of beam over notes with these many flags.
pub fn beam_runs(flags: &[usize]) -> Vec<BeamRun> {
    let mut runs = Vec::new();
    for level in 0..flags.iter().copied().max().unwrap_or(0) {
        let mut i = 0;
        while i < flags.len() {
            if flags[i] <= level {
                i += 1;
                continue;
            }
            let start = i;
            while i < flags.len() && flags[i] > level {
                i += 1;
            }
            runs.push((level, start..i, start == 0));
        }
    }
    runs
}

/// Whether the stems of a voice go up when there are others: those of the first and third do.
pub fn goes_up(voice: usize) -> bool {
    voice.is_multiple_of(2)
}

/// Which way the stem of notes on a staff goes that has no others, where the highest and lowest
/// are this far down from the top line.
pub fn stem_goes_up(lines: u8, highest: i32, lowest: i32) -> bool {
    // On a single line stems all go up.
    lines == 1 || lowest - 4 > 4 - highest
}

/// Whether the stem of each note points up, by voice and event.
type Stems = HashMap<(usize, usize), bool>;

impl StaffMeasure {
    /// The notes of a measure that has a flag each, by the beams they share. Those alone have a flag.
    /// What was chosen by hand counts only if `by_hand`.
    pub fn beams(&self, time: TimeSig, late: Frac, by_hand: bool) -> Vec<Beamed> {
        self.voices.iter().enumerate().flat_map(|(v, events)| {
            beams(events, time, late, by_hand).into_iter().map(move |events| Beamed { voice: v, events })
        }).collect()
    }
}

fn beams(events: &[Event], time: TimeSig, late: Frac, by_hand: bool) -> Vec<Range<usize>> {
    let beat = time.beat();
    let half = Frac::new(1, 2);
    // Plain eighths in common time are beamed by the half bar.
    let by_half = time.unit == 4 && time.beats.is_multiple_of(2) && time.groups.is_empty();
    let unit = if time.unit >= 8 && beat.num() == 1 {
        if time.beats == 3 { time.len() } else { Frac::new(1, 4) }
    } else {
        beat
    };
    // From where to where a moment is beamed together with others.
    let span = |at: Frac| match time.group_at(late + at).filter(|_| time.unit >= 8) {
        Some((start, len)) => (start - late, start + len - late),
        None => ((late + at).floor_to(unit) - late, (late + at).floor_to(unit) + unit - late),
    };
    // The same for plain eighths, over two quarters.
    let pair = |at: Frac| match time.group_at(late + at).map(|(start, len)| (start - late, len)) {
        Some((start, len)) if len.is_multiple_of(half) => start + (at - start).floor_to(half),
        Some(_) => (late + at).floor_to(unit),
        None => (late + at).floor_to(half),
    };
    let onsets: Vec<Frac> = with_onsets(events).map(|(at, _)| at).collect();
    // A tuplet that lasts beyond a beat is beamed as one all the same.
    let mut long: HashMap<usize, Frac> = HashMap::new();
    for (r, _) in tuplet_groups(events) {
        let (first, last) = (onsets[r.start], r.end - 1);
        if onsets[last] + events[last].dur.len() > span(first).1 {
            long.extend(r.map(|i| (i, first)));
        }
    }
    let mut groups: Vec<Range<usize>> = Vec::new();
    let mut open: Option<(Frac, bool)> = None;
    for (i, e) in events.iter().enumerate() {
        if e.is_rest() || e.dur.base.flags() == 0 || !e.alternate.is_empty() {
            open = None;
            continue;
        }
        let key = (long.get(&i).copied().unwrap_or(span(onsets[i]).0), e.dur.tuplet.is_some());
        match groups.last_mut() {
            Some(g) if open == Some(key) => g.end = i + 1,
            _ => groups.push(i..i + 1),
        }
        open = Some(key);
    }
    if by_half || time.unit == 4 && !time.groups.is_empty() {
        let eighths = |g: &Range<usize>| g.len() == 2 && events[g.clone()].iter().all(|e| e.dur == Dur::new(Base::Eighth));
        let mut merged: Vec<Range<usize>> = Vec::new();
        for g in groups {
            match merged.last_mut() {
                Some(last) if eighths(last) && eighths(&g) && last.end == g.start && pair(onsets[last.start]) == pair(onsets[g.start]) => last.end = g.end,
                _ => merged.push(g),
            }
        }
        groups = merged;
    }
    if !by_hand {
        return groups;
    }
    let mut chosen: Vec<Range<usize>> = Vec::new();
    for (first, i) in groups.into_iter().flat_map(|g| g.clone().map(move |i| (i == g.start, i))) {
        let after = chosen.last().is_some_and(|g| g.end == i);
        let joined = match events[i].set.beam {
            Beaming::Usual => !first,
            Beaming::Apart => false,
            Beaming::Together => after,
        };
        match chosen.last_mut() {
            Some(g) if joined => g.end = i + 1,
            _ => chosen.push(i..i + 1),
        }
    }
    chosen
}

/// The notes that go on from the one before, by voice and event.
fn joined(groups: &[Beamed]) -> Vec<(usize, usize)> {
    groups.iter().flat_map(|g| g.events.clone().skip(1).map(|i| (g.voice, i))).collect()
}

/// The ways the beats of a time signature may go together without it saying so: first as usual,
/// and then the likelier the sooner. None where it is always clear.
fn ways(time: TimeSig) -> Vec<TimeSig> {
    let threes = time.beats.is_multiple_of(3);
    if !(5..=16).contains(&time.beats) || time.beats == 6 || time.unit < 4 || time.unit == 4 && !matches!(time.beats, 5 | 7) {
        return vec![];
    }
    fn add(left: u8, so_far: &mut Vec<u8>, out: &mut Vec<Vec<u8>>) {
        if left == 0 {
            return out.push(so_far.clone());
        }
        for g in [3, 2, 4].into_iter().filter(|g| *g <= left) {
            so_far.push(g);
            add(left - g, so_far, out);
            so_far.pop();
        }
    }
    let mut all = Vec::new();
    add(time.beats, &mut Vec::new(), &mut all);
    // Threes throughout are usual there, and twos would be another time.
    all.retain(|g| g.len() <= 8 && (!threes || g.contains(&3) && g.iter().any(|x| *x != 3)));
    all.sort_by_key(|g| g.iter().filter(|x| **x == 4).count());
    let grouped = all.iter().filter_map(|g| time.grouped(Groups::new(g)?, false));
    std::iter::once(time).chain(grouped).collect()
}

impl Score {
    /// Which way the stems of a measure of a staff point by the rules, given its beams: whether up
    /// for each beam, and for each note without one. Those of a beam between staves go both ways.
    fn usual_stems(&self, id: StaffId, measure: usize, beams: Vec<Beamed>) -> Vec<(Beamed, Option<bool>)> {
        let content = self.staff_measure(id, measure);
        let lines = self.parts[id.part].at(measure).lines;
        let onsets: Vec<Vec<Frac>> = content.voices.iter().map(|v| with_onsets(v).map(|(at, _)| at).collect()).collect();
        // How far down each chord reaches.
        let mut reach: HashMap<(usize, usize), (i32, i32)> = HashMap::new();
        let mut on: Vec<StaffId> = content.voices.iter().flatten().map(|e| self.written_on(id, e)).collect();
        on.sort_by_key(|s| s.staff);
        on.dedup();
        let sides: HashMap<StaffId, Sides> = on.iter().map(|s| (*s, Sides::new(*s, &self.shown(*s, measure)))).collect();
        for staff in on {
            let mine = |n: &ReadNote| n.staff == id && !matches!(n.side, Side::Grace(_));
            for n in self.read(staff, measure, false).into_iter().filter(mine) {
                let down = self.clef_on(staff, measure, onsets[n.voice][n.event]).top_line() - n.written.diatonic();
                let r = reach.entry((n.voice, n.event)).or_insert((down, down));
                *r = (r.0.min(down), r.1.max(down));
            }
        }
        let grouped: Vec<(usize, usize)> = beams.iter().flat_map(|g| g.events.clone().map(|i| (g.voice, i))).collect();
        let every = content.voices.iter().enumerate().flat_map(|(v, e)| (0..e.len()).map(move |i| (v, i)));
        let alone = every.filter(|n| !grouped.contains(n)).map(|(v, i)| Beamed { voice: v, events: i..i + 1 });
        beams.iter().cloned().chain(alone).filter_map(|g| {
            let reached = g.events.clone().filter_map(|i| reach.get(&(g.voice, i))).copied();
            let (hi, lo) = reached.reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))?;
            let (first, last) = self.written_across(id, &content.voices[g.voice][g.events.clone()]);
            let settled = sides.get(&first).and_then(|s| s.up(id, g.voice));
            let up = settled.unwrap_or_else(|| stem_goes_up(lines, hi, lo));
            Some((g, (first == last).then_some(up)))
        }).collect()
    }

    /// Whether the stem of each note in a measure of a staff points up, by voice and event.
    fn stems(&self, id: StaffId, measure: usize) -> Stems {
        let content = self.staff_measure(id, measure);
        let beams = content.beams(self.measures[measure].time, self.late(measure), true);
        self.usual_stems(id, measure, beams).into_iter().flat_map(|(g, usual)| {
            let events = &content.voices[g.voice][g.events.clone()];
            let set = events.iter().find_map(|e| e.set.stem).map(|w| w == Way::Up);
            let highest = self.written_across(id, events).0;
            // Toward a beam between the staves.
            let up = |i: usize| set.or(usual).unwrap_or_else(|| self.written_on(id, &content.voices[g.voice][i]) != highest);
            g.events.clone().map(|i| ((g.voice, i), up(i))).collect::<Vec<_>>()
        }).collect()
    }

    /// Drops the sides chosen for the slurs of a part where the rules would put them there too.
    pub fn forget_usual_slurs(&mut self, part: usize) {
        let mut stems: HashMap<(usize, usize), Stems> = HashMap::new();
        let mut slurs: Vec<(Loc, Loc, SlurId)> = Vec::new();
        for staff in self.staff_ids().filter(|id| id.part == part) {
            for (voice, phrase) in (0..VOICES).flat_map(|v| [(v, false), (v, true)]) {
                let at = |(measure, at)| Loc { staff, measure, voice, at };
                let ends = self.slurs(staff, voice, phrase).into_iter().map(|(from, to)| (at(from), at(to)));
                slurs.extend(ends.map(|(from, to)| (from, to, if phrase { SlurId::Phrase(from) } else { SlurId::Slur(from) })));
            }
        }
        slurs.extend(self.leaps(part).into_iter().map(|(from, to)| (from, to, SlurId::Leap(from, to))));
        slurs.retain(|(from, to, id)| {
            self.slur_shape(*id).way.is_some_and(|w| (w == Way::Up) == self.usual_over(*from, *to, &mut stems))
        });
        for (from, to, id) in slurs {
            let leap = self.event(from).and_then(|e| e.leaps.iter().position(|l| self.leaps_to(from, *l) == Some(to)));
            let events = &mut self.parts[part].staves[from.staff.staff].measures[from.measure].voices[from.voice];
            let i = with_onsets(events).position(|(at, _)| at == from.at);
            let Some(e) = i.map(|i| &mut events[i]) else { continue };
            match (id, leap) {
                (SlurId::Slur(_), _) => e.set.slur = None,
                (SlurId::Phrase(_), _) => e.set.phrase = None,
                (_, Some(i)) => e.leaps[i].way = None,
                _ => {}
            }
        }
    }

    /// Whether a slur between two notes goes over them, by the rules.
    fn usual_over(&self, from: Loc, to: Loc, known: &mut HashMap<(usize, usize), Stems>) -> bool {
        let mut ups = |l: Loc, all: &dyn Fn(Frac) -> bool| -> Vec<bool> {
            let stems = known.entry((l.staff.staff, l.measure)).or_insert_with(|| self.stems(l.staff, l.measure));
            let events = with_onsets(self.voice(l.staff, l.measure, l.voice)).enumerate();
            events.filter(|(_, (at, _))| all(*at)).filter_map(|(i, _)| stems.get(&(l.voice, i)).copied()).collect()
        };
        if from.staff != to.staff {
            // Over, unless both stems point up and leave the room under them free.
            return ![from, to].into_iter().all(|l| ups(l, &|at| at == l.at) == [true]);
        }
        if self.staff_measure(from.staff, from.measure).is_shared() {
            return goes_up(from.voice) || goes_up(to.voice);
        }
        [from.voice, to.voice].into_iter().any(|voice| (from.measure..=to.measure).any(|measure| {
            let within = |at: Frac| (measure, at) >= (from.measure, from.at) && (measure, at) <= (to.measure, to.at);
            ups(Loc { measure, voice, ..from }, &within).contains(&false)
        }))
    }

    /// Finds how beats go together from the beams chosen, where time signatures don't say, as in 7/8
    /// that is 3+2+2. For scores in which every beam is as if chosen by hand.
    pub fn find_groups(&mut self) {
        let mut from = 0;
        while from < self.measures.len() {
            let time = self.measures[from].time;
            let len = self.measures[from..].iter().take_while(|m| m.time == time).count();
            let ways = if time.groups.is_empty() { ways(time) } else { vec![] };
            if !ways.is_empty() {
                self.find_groups_in(from..from + len, &ways);
            }
            from += len;
        }
    }

    fn find_groups_in(&mut self, measures: Range<usize>, ways: &[TimeSig]) {
        let mut off: Vec<Vec<usize>> = measures.clone().map(|m| ways.iter().map(|t| self.unlike(m, *t)).collect()).collect();
        // Where beats usually go in threes, now and then another beam is only that.
        if ways[0].beats.is_multiple_of(3) {
            let sum = (0..ways.len()).map(|w| off.iter().map(|o| o[w]).sum()).collect();
            off = vec![sum; off.len()];
        }
        // The ways that explain the beams of each measure best.
        let best: Vec<Vec<usize>> = off.into_iter().map(|off| {
            let least = off.iter().copied().min().unwrap_or(0);
            // It takes more than an odd beam to be unusual.
            let least = if least * 4 > off[0] { off[0] } else { least };
            (0..ways.len()).filter(|i| off[*i] == least).collect()
        }).collect();
        let often = |way: usize| best.iter().filter(|b| b.contains(&way)).count();
        let likeliest = |best: &Vec<usize>| best.iter().copied().max_by_key(|w| (often(*w), ways.len() - w)).unwrap_or(0);
        // Measures that tell nothing are like the one before, and the first ones like the next.
        let mut way = best.iter().find(|b| b.len() < ways.len()).map_or(0, likeliest);
        for (m, best) in measures.zip(&best) {
            if !best.contains(&way) {
                way = likeliest(best);
            }
            self.measures[m].time = ways[way];
        }
    }

    /// How many notes of a measure are joined to the one before, or not, other than they would be
    /// in some time.
    fn unlike(&self, measure: usize, time: TimeSig) -> usize {
        let late = self.late(measure);
        self.staff_ids().map(|id| {
            let content = self.staff_measure(id, measure);
            if content.voices.iter().flatten().all(|e| e.set.beam == Beaming::Usual) {
                return 0;
            }
            let (rule, chosen) = (joined(&content.beams(time, late, false)), joined(&content.beams(time, late, true)));
            rule.iter().filter(|n| !chosen.contains(n)).count() + chosen.iter().filter(|n| !rule.contains(n)).count()
        }).sum()
    }

    /// Drops what was chosen for beams and stems in a measure of a staff where the rules would
    /// decide the same.
    pub fn forget_usual(&mut self, id: StaffId, measure: usize) {
        let content = self.staff_measure(id, measure);
        let set = |e: &Event| e.set.beam != Beaming::Usual || e.set.stem.is_some();
        if !content.voices.iter().flatten().any(set) {
            return;
        }
        let time = self.measures[measure].time;
        let groups = |by_hand| content.beams(time, self.late(measure), by_hand);
        let (usual, chosen) = (groups(false), groups(true));
        let (by_rule, by_hand) = (joined(&usual), joined(&chosen));

        let mut stems: HashMap<(usize, usize), Way> = HashMap::new();
        for (g, up) in self.usual_stems(id, measure, chosen) {
            let events = &self.staff_measure(id, measure).voices[g.voice][g.events.clone()];
            let ways: Vec<Way> = events.iter().filter_map(|e| e.set.stem).collect();
            let Some(way) = ways.first() else { continue };
            // Stems both ways are of a beam between the notes, which is drawn only between staves.
            if ways.iter().all(|w| w == way) && up.map(Way::of) != Some(*way) {
                stems.extend(g.events.map(|i| ((g.voice, i), *way)));
            }
        }
        for (v, events) in self.parts[id.part].staves[id.staff].measures[measure].voices.iter_mut().enumerate() {
            for (i, e) in events.iter_mut().enumerate() {
                e.set.beam = match (by_hand.contains(&(v, i)), by_rule.contains(&(v, i))) {
                    (true, false) => Beaming::Together,
                    (false, true) => Beaming::Apart,
                    _ => Beaming::Usual,
                };
                e.set.stem = stems.get(&(v, i)).copied();
            }
        }
    }
}
