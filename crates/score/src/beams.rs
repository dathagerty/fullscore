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

impl Score {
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
        // The notes that go on from the one before.
        let joined = |groups: &[Beamed]| -> Vec<(usize, usize)> {
            groups.iter().flat_map(|g| g.events.clone().skip(1).map(|i| (g.voice, i))).collect()
        };
        let (usual, chosen) = (groups(false), groups(true));
        let (by_rule, by_hand) = (joined(&usual), joined(&chosen));

        // How far down each chord reaches.
        let lines = self.parts[id.part].at(measure).lines;
        let onsets: Vec<Vec<Frac>> = content.voices.iter().map(|v| with_onsets(v).map(|(at, _)| at).collect()).collect();
        let mut reach: HashMap<(usize, usize), (i32, i32)> = HashMap::new();
        for n in self.read(id, measure, false).into_iter().filter(|n| !matches!(n.side, Side::Grace(_))) {
            let down = self.clef_on(id, measure, onsets[n.voice][n.event]).top_line() - n.written.diatonic();
            let r = reach.entry((n.voice, n.event)).or_insert((down, down));
            *r = (r.0.min(down), r.1.max(down));
        }
        let grouped = |v: usize, i: usize| chosen.iter().any(|g| g.voice == v && g.events.contains(&i));
        let alone = content.voices.iter().enumerate().flat_map(|(v, e)| (0..e.len()).map(move |i| (v, i)));
        let alone = alone.filter(|(v, i)| !grouped(*v, *i)).map(|(v, i)| Beamed { voice: v, events: i..i + 1 });
        let shared = content.is_shared();
        let mut stems: HashMap<(usize, usize), Way> = HashMap::new();
        for g in chosen.iter().cloned().chain(alone) {
            let events = &content.voices[g.voice][g.events.clone()];
            let ways: Vec<Way> = events.iter().filter_map(|e| e.set.stem).collect();
            let reached = g.events.clone().filter_map(|i| reach.get(&(g.voice, i))).copied();
            let (Some(way), Some((hi, lo))) = (ways.first(), reached.reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))) else { continue };
            let up = if shared { goes_up(g.voice) } else { stem_goes_up(lines, hi, lo) };
            // Stems both ways are of a beam between the notes, which isn't drawn.
            if ways.iter().all(|w| w == way) && Way::of(up) != *way {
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
