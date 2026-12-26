use crate::{Clock, Unfolded};
use score::*;

/// Loudness before any is marked: mezzo-forte.
const USUAL: f32 = 80.0;
/// How far a hairpin goes when nothing says where to.
const STEP: f32 = 20.0;
/// The most a written "cresc." is spread over, in whole notes.
const LONGEST: f64 = 4.0;

/// Loudness as it changes, from 1 to 127: straight lines between points, in seconds.
#[derive(Clone, PartialEq, Debug)]
pub struct Curve(Vec<(f64, f32)>);

pub fn loudness(d: Dynamic) -> f32 {
    match d {
        Dynamic::N => 4.0,
        Dynamic::Pppp => 10.0,
        Dynamic::Ppp => 18.0,
        Dynamic::Pp => 34.0,
        Dynamic::P => 50.0,
        Dynamic::Mp => 65.0,
        Dynamic::Mf => USUAL,
        Dynamic::F => 96.0,
        Dynamic::Ff => 111.0,
        Dynamic::Fff => 122.0,
        Dynamic::Ffff => 127.0,
        // Those that are loud for a moment.
        _ => 96.0,
    }
}

impl Curve {
    pub(crate) fn steady(d: Dynamic) -> Curve {
        Curve(vec![(0.0, loudness(d))])
    }
    pub fn at(&self, seconds: f64) -> f32 {
        let i = self.0.partition_point(|p| p.0 <= seconds);
        let Some(&(t0, v0)) = i.checked_sub(1).and_then(|i| self.0.get(i)) else { return self.0.first().map_or(USUAL, |p| p.1) };
        let Some(&(t1, v1)) = self.0.get(i) else { return v0 };
        if t1 <= t0 { v1 } else { v0 + (v1 - v0) * ((seconds - t0) / (t1 - t0)) as f32 }
    }

    /// How loud a staff is, and its upper voices if they have marks of their own.
    pub(crate) fn of(unfolded: &Unfolded, staff: StaffId, clock: &Clock) -> (Curve, Option<Curve>) {
        let staves = unfolded.score.parts[staff.part].staves.len();
        let own = (0..staves).any(|s| splits(&unfolded.score, StaffId { staff: s, ..staff }));
        (Curve::new(unfolded, staff, clock, false), own.then(|| Curve::new(unfolded, staff, clock, true)))
    }

    fn new(unfolded: &Unfolded, staff: StaffId, clock: &Clock, upper: bool) -> Curve {
        let score = &unfolded.score;
        // A piano's two staves share the dynamics written between them.
        let staves = score.parts[staff.part].staves.len();
        let mut marks = Marks::read(score, staff, upper);
        for other in (0..staves).filter(|s| *s != staff.staff) {
            if marks.set.is_empty() {
                marks = Marks::read(score, StaffId { staff: other, ..staff }, upper);
            }
        }
        let mut starts = vec![0.0];
        for m in &score.measures {
            starts.push(starts[starts.len() - 1] + m.len().to_f64());
        }
        marks.returns = (0..score.measures.len()).filter_map(|m| Some((starts[m], starts[unfolded.back_to(m)?]))).collect();
        marks.curve(clock)
    }
}

/// Whether the upper voices of a staff have marks of their own.
fn splits(score: &Score, staff: StaffId) -> bool {
    (0..score.measures.len()).any(|m| {
        let here = score.staff_measure(staff, m);
        let twice = |(at, e): (Frac, &Event)| e.dynamic.is_some() && score.dynamic_is_above(Loc { staff, measure: m, voice: 0, at }, &[]);
        here.directions.iter().any(|d| d.above) || here.voices.iter().step_by(2).any(|v| with_onsets(v).any(twice))
    })
}

/// Everything about loudness on one staff, in whole notes from the start.
#[derive(Default)]
struct Marks {
    set: Vec<(f64, Dynamic)>,
    /// Start, end, louder.
    swells: Vec<(f64, f64, bool)>,
    /// Where a repeat or jump goes back, and the place it goes back to as first played, from
    /// which the loudness is taken up again.
    returns: Vec<(f64, f64)>,
}

impl Marks {
    /// What the upper voices go by, or the lower. Marks are for both, but for those that one side
    /// has instead.
    fn read(score: &Score, staff: StaffId, upper: bool) -> Marks {
        let mut out = Marks::default();
        // Those that are for one side when there is something for the other at the same time.
        let mut yours: Vec<(f64, Dynamic)> = Vec::new();
        let mut theirs = Vec::new();
        let mut under: Vec<(f64, f64, bool)> = Vec::new();
        let mut over = Vec::new();
        // Words say where a change begins, not how long it goes on.
        let mut words: Vec<(f64, bool)> = Vec::new();
        let mut start = Frac::ZERO;
        for (m, info) in score.measures.iter().enumerate() {
            let here = score.staff_measure(staff, m);
            for (v, voice) in here.voices.iter().enumerate() {
                let side = if is_upper(v) == upper { &mut yours } else { &mut theirs };
                side.extend(with_onsets(voice).filter_map(|(at, e)| Some(((start + at).to_f64(), e.dynamic?))));
            }
            for d in here.directions.iter().filter(|d| upper || !d.above) {
                let at = (start + d.at).to_f64();
                match &d.kind {
                    DirectionKind::Hairpin { shape, len } => {
                        let side = if d.above { &mut over } else { &mut under };
                        side.push((at, at + len.to_f64(), *shape == Hairpin::Crescendo));
                    }
                    DirectionKind::Dynamic(k) => {
                        let side = if d.above == upper { &mut yours } else { &mut theirs };
                        side.push((at, *k));
                    }
                    DirectionKind::Chord(_) | DirectionKind::Octave { .. } | DirectionKind::Pedal { .. } => {}
                    DirectionKind::Expression(t) | DirectionKind::Technique(t) => {
                        words.extend(gradual(t).map(|louder| (at, louder)));
                    }
                }
            }
            start += info.len();
        }
        let end = start.to_f64();
        theirs.retain(|t| yours.iter().all(|y| y.0 != t.0));
        under.retain(|u| over.iter().all(|o| u.1 <= o.0 || o.1 <= u.0));
        out.set.extend(yours.into_iter().chain(theirs));
        out.swells.extend(under.into_iter().chain(over));
        // A mark such as sf passes without changing what follows.
        out.set.retain(|s| !s.1.passes());
        out.set.sort_by(|a, b| a.0.total_cmp(&b.0));
        let turns: Vec<f64> = out.set.iter().map(|s| s.0).chain(out.swells.iter().map(|s| s.0)).chain(words.iter().map(|w| w.0)).collect();
        for (at, louder) in words {
            let next = turns.iter().copied().filter(|t| *t > at).fold(end, f64::min);
            out.swells.push((at, next.min(at + LONGEST), louder));
        }
        out.swells.sort_by(|a, b| a.0.total_cmp(&b.0));
        out
    }

    fn curve(&self, clock: &Clock) -> Curve {
        let mut points: Vec<(f64, f32)> = Vec::new();
        let mut now = USUAL;
        let (mut set, mut swells) = (self.set.iter().peekable(), self.swells.iter().peekable());
        let mut returns = self.returns.iter().peekable();
        points.push((0.0, now));
        loop {
            let (a, b) = (set.peek().map(|s| s.0), swells.peek().map(|s| s.0));
            if let Some(&(at, first)) = returns.next_if(|r| a.is_none_or(|a| r.0 <= a) && b.is_none_or(|b| r.0 <= b)) {
                let t = clock.seconds(at);
                points.push((t, now));
                now = before(&points, clock.seconds(first));
                points.push((t, now));
                continue;
            }
            // At one moment, the dynamic comes first and the hairpin starts from it.
            if a.is_some() && (b.is_none() || a <= b) {
                let Some(&(at, d)) = set.next() else { break };
                let t = clock.seconds(at);
                points.push((t, now));
                points.push((t, loudness(d)));
                now = loudness(d);
                if d.drops() {
                    now = loudness(Dynamic::P);
                    points.push((t + 0.12, loudness(d)));
                    points.push((t + 0.3, now));
                }
            } else if let Some(&(from, to, louder)) = swells.next() {
                // The dynamic it leads to may stand on the next note rather than right at its end.
                let next = self.set.iter().find(|s| s.0 > from);
                let to = next.map_or(to, |s| to.min(s.0));
                let to = returns.peek().map_or(to, |r| to.min(r.0));
                let goal = next.filter(|s| s.0 <= to + 0.25).map(|s| loudness(s.1));
                let goal = goal.filter(|g| if louder { *g > now } else { *g < now });
                let goal = goal.unwrap_or(if louder { now + STEP } else { now - STEP }).clamp(if next.is_some_and(|s| matches!(s.1, Dynamic::N | Dynamic::Pppp)) { 1.0 } else { 12.0 }, 127.0);
                points.push((clock.seconds(from), now));
                points.push((clock.seconds(to), goal));
                now = goal;
            } else {
                break;
            }
        }
        // Changes that ran into each other keep time order.
        let mut latest = 0.0f64;
        for p in &mut points {
            latest = latest.max(p.0);
            p.0 = latest;
        }
        Curve(points)
    }
}

/// The value just before a moment.
fn before(points: &[(f64, f32)], seconds: f64) -> f32 {
    let i = points.partition_point(|p| p.0 < seconds);
    let Some(&(t0, v0)) = i.checked_sub(1).and_then(|i| points.get(i)) else { return USUAL };
    let Some(&(t1, v1)) = points.get(i) else { return v0 };
    if t1 <= t0 { v1 } else { v0 + (v1 - v0) * ((seconds - t0) / (t1 - t0)) as f32 }
}

/// Whether words ask to get gradually louder or softer.
fn gradual(text: &str) -> Option<bool> {
    let starts = |ways: &[&str]| {
        let text = text.to_lowercase();
        text.split_whitespace().any(|w| ways.iter().any(|x| w.starts_with(x)))
    };
    if starts(&["dim", "decresc", "morendo", "calando"]) {
        Some(false)
    } else if starts(&["cresc"]) {
        Some(true)
    } else {
        None
    }
}
