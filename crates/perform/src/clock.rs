use score::*;
use std::collections::BTreeMap;

/// Speed where the score gives none, in quarter notes per minute.
pub const USUAL: f32 = 120.0;
/// How much slower or faster a gradual change makes it, if the score doesn't say.
pub const SLOWER: f32 = 0.7;
pub const FASTER: f32 = 1.35;
/// While the speed changes bit by bit, it does so this many times in a whole note.
const STEPS: i64 = 16;
/// How much longer a note with a fermata lasts.
const FERMATA: f64 = 2.0;
const SHORT_FERMATA: f64 = 1.5;
const LONG_FERMATA: f64 = 3.0;
/// How long everybody stops at a caesura, in seconds. It is taken from the very end of what comes
/// before, one part of a whole note in this many, where the notes have already ended.
const CAESURA: f64 = 0.7;
/// The same at a barline with a fermata over it.
const PAUSE: f64 = 2.0;
const SHORT_PAUSE: f64 = 1.2;
const LONG_PAUSE: f64 = 3.5;
const CUT: i64 = 32;

/// Converts between places in the score and seconds.
#[derive(Clone, PartialEq, Debug)]
pub struct Clock {
    /// Where each measure starts, in whole notes, and the end of the last.
    measures: Vec<f64>,
    /// Places where the speed changes: whole notes from the start, seconds, and seconds per whole
    /// note from there on.
    turns: Vec<(f64, f64, f64)>,
    /// Where each caesura cuts notes short, and where it ends.
    cuts: Vec<(f64, f64)>,
    /// Speeds as marked: whole notes from the start, and seconds per whole note.
    marks: Vec<(f64, f64)>,
}

impl Clock {
    pub fn new(score: &Score) -> Clock {
        let mut starts = vec![Frac::ZERO];
        for m in &score.measures {
            starts.push(starts[starts.len() - 1] + m.len());
        }
        // Speeds as marked, before fermatas.
        let marks: Vec<(Frac, f64)> = Speeds::new(&score.measures).places.into_iter().map(|(at, q)| (at, 240.0 / q)).collect();
        let holds = holds(score, &starts);
        let cuts = cuts(score, &starts);
        let edges = holds.iter().flat_map(|h| [h.0, h.1]).chain(cuts.iter().flat_map(|c| [c.0, c.1]));
        let mut places: Vec<Frac> = marks.iter().map(|m| m.0).chain(edges).collect();
        places.sort();
        places.dedup();
        let mut turns: Vec<(f64, f64, f64)> = Vec::with_capacity(places.len());
        for p in places {
            let pace = marks[marks.partition_point(|m| m.0 <= p) - 1].1;
            let held = holds.iter().find(|h| h.0 <= p && p < h.1).map_or(1.0, |h| h.2);
            let stop = cuts.iter().find(|c| c.0 <= p && p < c.1).map_or(0.0, |c| c.2 / (c.1 - c.0).to_f64());
            let at = p.to_f64();
            let secs = turns.last().map_or(0.0, |t| t.1 + (at - t.0) * t.2);
            turns.push((at, secs, pace * held + stop));
        }
        let marks = marks.into_iter().map(|m| (m.0.to_f64(), m.1)).collect();
        Clock { marks, measures: starts.into_iter().map(Frac::to_f64).collect(), turns, cuts: cuts.into_iter().map(|c| (c.0.to_f64(), c.1.to_f64())).collect() }
    }

    /// Seconds at a place given in whole notes from the start.
    pub fn seconds(&self, whole: f64) -> f64 {
        let t = self.turns[self.turns.partition_point(|t| t.0 <= whole).saturating_sub(1)];
        t.1 + (whole - t.0) * t.2
    }

    /// When a note is over that lasts between two places: sooner before a caesura.
    pub(crate) fn over(&self, from: f64, to: f64) -> f64 {
        let cut = self.cuts.iter().find(|c| (c.1 - to).abs() < 1e-9 && c.0 > from);
        self.seconds(cut.map_or(to, |c| c.0))
    }

    pub fn seconds_at(&self, measure: usize, at: Frac) -> f64 {
        self.seconds(self.measures[measure.min(self.measures.len() - 1)] + at.to_f64())
    }

    /// The place being played, in whole notes from the start.
    pub fn whole(&self, seconds: f64) -> f64 {
        let t = self.turns[self.turns.partition_point(|t| t.1 <= seconds).saturating_sub(1)];
        t.0 + (seconds.max(0.0) - t.1) / t.2
    }

    /// Seconds a whole note takes at a moment, but for fermatas.
    pub fn pace(&self, seconds: f64) -> f64 {
        let whole = self.whole(seconds) + 1e-9;
        self.marks[self.marks.partition_point(|m| m.0 <= whole).max(1) - 1].1
    }

    /// Where the speed changes, in whole notes from the start, and the seconds a whole note takes
    /// from there on. The first is at the start.
    pub fn speeds(&self) -> impl Iterator<Item = (f64, f64)> {
        self.turns.iter().map(|t| (t.0, t.2))
    }

    /// The measure being played, and whole notes since its start.
    pub fn place(&self, seconds: f64) -> (usize, f64) {
        let whole = self.whole(seconds);
        let m = self.measures.partition_point(|m| *m <= whole).saturating_sub(1).min(self.measures.len() - 2);
        (m, (whole - self.measures[m]).min(self.measures[m + 1] - self.measures[m]))
    }

    /// Seconds from the first barline to the last.
    pub fn length(&self) -> f64 {
        self.seconds(self.measures[self.measures.len() - 1])
    }
}

/// Speeds in quarter notes per minute.
pub(crate) struct Speeds {
    /// Where the speed changes, in whole notes from the start, which is the first.
    places: Vec<(Frac, f64)>,
    /// At the end: the speed last marked, and the speed there is.
    pub marked: f64,
    pub now: f64,
}

impl Speeds {
    pub fn new(measures: &[MeasureInfo]) -> Speeds {
        let mut said: Vec<(Frac, Pace)> = Vec::new();
        let mut end = Frac::ZERO;
        for info in measures {
            said.extend(info.paces().into_iter().map(|t| (end + t.at, t.kind)));
            end += info.len();
        }
        let speed = |q: f32| f64::from(if q.is_finite() && q > 0.0 { q.clamp(5.0, 1000.0) } else { USUAL });
        let mut out = Speeds { places: vec![(Frac::ZERO, speed(USUAL))], marked: speed(USUAL), now: speed(USUAL) };
        for (i, (at, pace)) in said.iter().enumerate() {
            let next = said.get(i + 1);
            match pace {
                Pace::Mark(t) => {
                    out.marked = speed(t.quarters);
                    out.turn(*at, out.marked);
                }
                Pace::Back(_) => out.turn(*at, out.marked),
                Pace::Gradual(g) => {
                    let from = out.now;
                    let into = next.and_then(|n| if let Pace::Mark(t) = &n.1 { Some((n.0, speed(t.quarters))) } else { None });
                    let into = into.filter(|(there, q)| *there == *at + g.len && if g.faster { *q > from } else { *q < from });
                    let usual = f64::from(if g.faster { FASTER } else { SLOWER });
                    let to = g.to.map_or(into.map_or(from * usual, |i| i.1), |to| from * f64::from(to));
                    // Something else may be said before it is over.
                    let stop = (*at + g.len).min(end).min(next.map_or(end, |n| n.0));
                    let along = |place: Frac| (from + (to - from) * ((place - *at) / g.len).to_f64()).clamp(5.0, 1000.0);
                    let mut place = *at;
                    while place < stop {
                        let after = (place + Frac::new(1, STEPS)).min(stop);
                        out.turn(place, along((place + after) / Frac::new(2, 1)));
                        place = after;
                    }
                    out.turn(stop, along(stop));
                }
            }
        }
        out
    }

    fn turn(&mut self, at: Frac, speed: f64) {
        self.now = speed;
        match self.places.last_mut() {
            Some(l) if l.0 == at => l.1 = speed,
            _ => self.places.push((at, speed)),
        }
    }
}

/// Stretches held by a fermata in any part. Where several start together, the shortest is held.
fn holds(score: &Score, starts: &[Frac]) -> Vec<(Frac, Frac, f64)> {
    let mut out: Vec<(Frac, Frac, f64)> = Vec::new();
    let held = |a: &Articulation| match a {
        Articulation::Fermata => Some(FERMATA),
        Articulation::ShortFermata => Some(SHORT_FERMATA),
        Articulation::LongFermata => Some(LONG_FERMATA),
        _ => None,
    };
    for staff in score.staff_ids() {
        for (m, start) in starts[..score.measures.len()].iter().enumerate() {
            let silent = score.staff_measure(staff, m).pause().as_ref().and_then(held);
            out.extend(silent.map(|t| (*start, *start + score.measures[m].len(), t)));
            for voice in 0..VOICES {
                for (at, e) in with_onsets(score.voice(staff, m, voice)) {
                    let times = e.artics.iter().find_map(held);
                    out.extend(times.map(|t| (*start + at, *start + at + e.dur.len(), t)));
                }
            }
        }
    }
    out.sort_by_key(|h| (h.0, h.1));
    // Holding more than one note of a stretch would hold the whole of it more than once.
    let mut kept: Vec<(Frac, Frac, f64)> = Vec::new();
    for h in out {
        if kept.last().is_none_or(|k| h.0 >= k.1) {
            kept.push(h);
        }
    }
    kept
}

/// The last moment before each caesura, in any part, or pause at a barline, and its seconds.
fn cuts(score: &Score, starts: &[Frac]) -> Vec<(Frac, Frac, f64)> {
    let mut ends: BTreeMap<Frac, f64> = BTreeMap::new();
    for (info, end) in score.measures.iter().zip(&starts[1..]) {
        let secs = info.fermata.map(|f| match f {
            Articulation::ShortFermata => SHORT_PAUSE,
            Articulation::LongFermata => LONG_PAUSE,
            _ => PAUSE,
        });
        ends.extend(secs.map(|s| (*end, s)));
    }
    for staff in score.staff_ids() {
        for (m, start) in starts[..score.measures.len()].iter().enumerate() {
            for voice in 0..VOICES {
                let events = with_onsets(score.voice(staff, m, voice)).filter(|(_, e)| e.artics.contains(&Articulation::Caesura));
                for (at, e) in events {
                    ends.entry(*start + at + e.dur.len()).or_insert(CAESURA);
                }
            }
        }
    }
    ends.into_iter().map(|(end, secs)| ((end - Frac::new(1, CUT)).max(Frac::ZERO), end, secs)).collect()
}
