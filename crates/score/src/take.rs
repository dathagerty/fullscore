//! Writing down what was played in time. Nobody plays quite evenly, so every beat is taken to be
//! divided in two again and again, or in three or six if that is clearly nearer.

use crate::*;
use std::collections::BTreeMap;

/// A key that was played: when it went down and up, in whole notes from the start of the first
/// measure.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Struck {
    pub key: u8,
    pub down: f64,
    pub up: f64,
}

/// One beat of the measures played, and where in it notes can be.
struct Beat {
    start: Frac,
    len: Frac,
    /// The distance from one place to the next.
    step: Frac,
    in_three: bool,
}

/// How much nearer notes must be to a division in three for it to be meant.
const CLEARLY: f64 = 0.8;
/// The same for a beat with one note besides that on the beat, which is far more often dotted.
const ALONE: f64 = 0.45;
const SIXTHS: f64 = 0.35;
/// Keys this close, in shortest notes, are one chord.
const TOGETHER: f64 = 0.3;

/// Beats from the start of a measure, as long as anything was played. The keys are in order.
fn beats(s: &Score, first: usize, finest: Base, struck: &[Struck]) -> Vec<Beat> {
    let last = struck.iter().map(|n| n.up).fold(0.0, f64::max);
    let mut out: Vec<Beat> = Vec::new();
    let mut start = Frac::ZERO;
    for (m, info) in s.measures.iter().enumerate().skip(first) {
        if start.to_f64() > last {
            break;
        }
        let late = s.late(m);
        let mut at = Frac::ZERO;
        while at < info.len() {
            let (from, len) = match info.time.group_at(late + at) {
                Some(g) => g,
                None => ((late + at).floor_to(info.time.beat()), info.time.beat()),
            };
            // Long beats are divided as two quarters would be.
            let quarter = Frac::new(1, 4);
            let whole = len.num() == 3 || len <= quarter;
            let (from, len) = if whole { (from, len) } else { ((late + at).floor_to(quarter), quarter) };
            let len = (from + len - late - at).min(info.len() - at);
            out.push(Beat { start: start + at, len, step: finest.len().min(len), in_three: false });
            at += len;
        }
        start += info.len();
    }
    for b in &mut out {
        let (from, len) = (b.start.to_f64(), b.len.to_f64());
        // Compound beats have their three already, and a cut one can't be divided.
        if Dur::exactly(b.len, None).is_none_or(|d| d.dots > 0) || b.len < finest.len() {
            continue;
        }
        let near = |t: f64| struck.partition_point(|n| n.down < from + len * t);
        let within: Vec<f64> = struck[near(-0.1)..near(0.95)].iter().map(|n| (n.down - from) / len).collect();
        // What falls on the beat itself speaks for neither.
        let inner = || within.iter().filter(|t| (0.12..0.88).contains(*t));
        let off = |parts: f64| inner().map(|t| (t - (t * parts).round() / parts).abs()).sum::<f64>();
        let straight = off((b.len / b.step).to_f64());
        // Six in a beat need more to show for them, as they are near to anything.
        let sixths = off(6.0);
        if inner().count() > 2 && sixths < straight.min(off(3.0)) * SIXTHS {
            b.step = b.len / Frac::new(6, 1);
            b.in_three = true;
            continue;
        }
        let clearly = if inner().count() > 1 { CLEARLY } else { ALONE };
        let threes = inner().any(|t| (0.2..0.8).contains(t));
        if threes && off(3.0) < straight * clearly {
            b.step = b.len / Frac::new(3, 1);
            b.in_three = true;
        }
    }
    out
}

/// The nearest place to a time where a note can be.
fn nearest(beats: &[Beat], time: f64) -> Frac {
    let i = beats.partition_point(|b| b.start.to_f64() <= time).max(1) - 1;
    let b = &beats[i];
    let steps = ((time - b.start.to_f64()) / b.step.to_f64()).round().max(0.0) as i64;
    b.start + (b.step * Frac::new(steps, 1)).min(b.len)
}

/// Where a note let go at some time was meant to end. Fingers leave keys early, and more so before
/// a rest, so the end of the beat or half of it is taken if it comes soon.
fn end_of(beats: &[Beat], up: f64) -> Frac {
    let i = beats.partition_point(|b| b.start.to_f64() <= up).max(1) - 1;
    let b = &beats[i];
    let (within, len) = (up - b.start.to_f64(), b.len.to_f64());
    if len - within < len * 0.35 {
        return b.start + b.len;
    }
    let half = b.len / Frac::new(2, 1);
    if !b.in_three && b.step <= half && (0.27..0.55).contains(&(within / len)) && b.len.num() == 1 {
        return b.start + half;
    }
    nearest(beats, up)
}

/// Keys by when they start together, and when each chord ends.
fn chords(beats: &[Beat], struck: &[Struck]) -> Vec<(Frac, Frac, Vec<u8>)> {
    let end = beats.last().map_or(Frac::ZERO, |b| b.start + b.len);
    let mut at: BTreeMap<Frac, Vec<Struck>> = BTreeMap::new();
    let mut first = f64::NEG_INFINITY;
    let together = beats.iter().map(|b| b.step.to_f64()).fold(1.0, f64::min) * TOGETHER;
    for n in struck {
        if n.down - first > together {
            first = n.down;
        }
        let start = nearest(beats, first);
        if start < end {
            at.entry(start).or_default().push(*n);
        }
    }
    let starts: Vec<Frac> = at.keys().copied().collect();
    at.into_iter().enumerate().map(|(i, (start, notes))| {
        let next = starts.get(i + 1).copied().unwrap_or(end);
        let b = &beats[beats.partition_point(|b| b.start <= start) - 1];
        let up = notes.iter().map(|n| n.up).fold(0.0, f64::max);
        let shortest = start + b.step;
        // Fingers leave a key well before the next: that is no rest.
        let held = (up - start.to_f64()) / (next - start).to_f64();
        let let_go = end_of(beats, up).max(shortest);
        let half = b.len / Frac::new(2, 1);
        let last = i + 1 == starts.len();
        let on = if last { false } else if next - start <= b.len { held > 0.45 } else { next - let_go <= half };
        let mut keys: Vec<u8> = notes.iter().map(|n| n.key).collect();
        keys.sort();
        keys.dedup();
        (start, if on { next } else { let_go.min(next) }, keys)
    }).collect()
}

/// Note values for a stretch that keeps to one kind of beat, `at` being counted as the time
/// signature does.
fn values(at: Frac, len: Frac, time: TimeSig, in_three: bool, rest: bool) -> Vec<Dur> {
    if in_three {
        return decompose(at, len, time, Some(Tuplet { actual: 3, normal: 2 }));
    }
    let beat = time.beat();
    let plain = Dur::exactly(len, None).filter(|d| {
        let half = d.base.len() / Frac::new(2, 1);
        // An off-beat note may cross one beat, but not in compound time.
        let within = beat.num() != 3 || at + len <= at.floor_to(beat) + beat;
        let clear = at.is_multiple_of(beat) || within && (at.is_multiple_of(d.base.len()) || d.dots == 0 && at.is_multiple_of(half));
        !rest && clear
    });
    plain.map_or_else(|| decompose(at, len, time, None), |d| vec![d])
}

impl Tx<'_> {
    /// Writes what was played from the start of a measure on, in place of what one voice has in all
    /// the measures it reaches, adding some at the end if needed. `finest` is the shortest note to be
    /// written but for triplets, and `pitch` says what a key is in a measure. Gives the last
    /// measure written.
    pub fn write_take(
        &mut self,
        staff: StaffId,
        voice: usize,
        first: usize,
        struck: &[Struck],
        finest: Base,
        pitch: &dyn Fn(&Score, usize, u8) -> Option<Pitch>,
    ) -> Option<usize> {
        let mut struck: Vec<Struck> = struck.iter().filter(|n| n.down.is_finite() && n.up.is_finite() && n.up > 0.0).copied().collect();
        struck.sort_by(|a, b| a.down.total_cmp(&b.down));
        let latest = struck.iter().map(|n| n.up).reduce(f64::max)?;
        // One more than the last note is in, as it may be a little early for the next.
        let total = |s: &Score| s.measures[first..].iter().map(|m| m.len()).sum::<Frac>().to_f64();
        let before = self.score.measures.len();
        while total(self.score) <= latest + 1.0 {
            self.append_measures(1);
        }
        let beats = beats(self.score, first, finest, &struck);
        let chords = chords(&beats, &struck);
        let end = chords.last()?.1;
        // Everything between barlines, beats in three and the ends of notes.
        let mut start = Frac::ZERO;
        let mut last = first;
        for m in first..self.score.measures.len() {
            let info = self.score.measures[m].clone();
            let (len, late) = (info.len(), self.score.late(m));
            if start >= end {
                break;
            }
            // Only what reaches into the measure.
            let chords = &chords[chords.partition_point(|c| c.1 <= start)..chords.partition_point(|c| c.0 < start + len)];
            let beats = &beats[beats.partition_point(|b| b.start < start)..beats.partition_point(|b| b.start < start + len)];
            let mut cuts = vec![start, start + len];
            cuts.extend(chords.iter().flat_map(|c| [c.0, c.1]));
            cuts.extend(beats.iter().filter(|b| b.in_three).flat_map(|b| [b.start, b.start + b.len]));
            cuts.retain(|t| (start..=start + len).contains(t));
            cuts.sort();
            cuts.dedup();
            let mut events: Vec<Event> = Vec::new();
            for w in cuts.windows(2) {
                let (a, b) = (w[0], w[1]);
                let chord = chords.iter().find(|c| c.0 <= a && b <= c.1);
                let notes: Vec<Note> = chord.iter().flat_map(|c| &c.2).filter_map(|k| pitch(self.score, m, *k)).map(Note::new).collect();
                let in_three = beats.iter().any(|x| x.in_three && x.start <= a && b <= x.start + x.len && b - a < x.len);
                let durs = values(late + a - start, b - a, info.time, in_three, notes.is_empty());
                let goes_on = chord.is_some_and(|c| c.1 > b);
                let n = durs.len();
                for (i, d) in durs.into_iter().enumerate() {
                    let mut e = Event::chord(d, notes.clone());
                    e.notes.iter_mut().for_each(|n0| n0.tie = i + 1 < n || goes_on);
                    events.push(e);
                }
            }
            if events.iter().all(Event::is_rest) {
                events.clear();
            }
            self.apply(Op::Voice { staff, measure: m, voice, events });
            last = m;
            start += len;
        }
        // What the note before was tied to is no longer there, nor may the last lead anywhere.
        for m in first.saturating_sub(1)..=last {
            self.clean_ties(staff, m, voice);
        }
        let spare = self.score.measures.len() - (last + 1).max(before);
        if spare > 0 {
            let all = self.score.measures.len();
            let barline = self.score.measures[all - 1].barline;
            self.remove_measures(all - spare..all);
            let info = MeasureInfo { barline, ..self.score.measures[all - spare - 1].clone() };
            self.apply(Op::Info { measure: all - spare - 1, info });
        }
        Some(last)
    }
}

/// How far keys may overlap, in whole notes, before they are held against each other.
const OVERLAP: f64 = 0.032;

/// Shares what was played out among as many voices as are needed for notes that are held while
/// others come, the higher first. What still doesn't fit is in the last, and cut short there.
pub fn voices(struck: &[Struck]) -> [Vec<Struck>; VOICES] {
    let mut all = struck.to_vec();
    all.sort_by(|a, b| a.down.total_cmp(&b.down).then(b.key.cmp(&a.key)));
    let apart = |held: &Struck, next: f64| held.up <= next + OVERLAP.min((held.up - held.down) * 0.3);
    let mut out: [Vec<Struck>; VOICES] = Default::default();
    let mut from = 0;
    while from < all.len() {
        // As far as something is always held over.
        let mut to = from + 1;
        while to < all.len() && all[from..to].iter().rev().take(64).any(|h| !apart(h, all[to].down)) {
            to += 1;
        }
        let mut lines: Vec<Vec<Struck>> = Vec::new();
        for n in &all[from..to] {
            let joins = |l: &Vec<Struck>| l.last().is_some_and(|h| {
                (h.down - n.down).abs() < OVERLAP / 2.0 && ((h.up - n.up).abs() < OVERLAP || (h.up - h.down) / (n.up - n.down).max(1e-3) < 1.3 && (n.up - n.down) / (h.up - h.down).max(1e-3) < 1.3)
            });
            let free = |l: &Vec<Struck>| l.iter().rev().take(16).all(|h| apart(h, n.down));
            let line = lines.iter().position(joins).or_else(|| lines.iter().position(free));
            match line {
                Some(i) => lines[i].push(*n),
                None if lines.len() < VOICES => lines.push(vec![*n]),
                None => lines[VOICES - 1].push(*n),
            }
        }
        let height = |l: &Vec<Struck>| l.iter().map(|n| f64::from(n.key)).sum::<f64>() / l.len() as f64;
        lines.sort_by(|a, b| height(b).total_cmp(&height(a)));
        out.iter_mut().zip(lines).for_each(|(o, l)| o.extend(l));
        from = to;
    }
    out
}
