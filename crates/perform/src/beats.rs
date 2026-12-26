//! Beats for a metronome, and those to count before starting.

use crate::clock::Clock;
use score::*;

/// How much a beat stands out.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Weight {
    Beat,
    /// The first of some that go together, as in 7/8.
    Group,
    /// The first of the measure.
    Measure,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Beat {
    /// In seconds.
    pub at: f64,
    pub weight: Weight,
}

/// The time signature of a measure, and how far into it the measure begins: a pickup, or what
/// is left after a repeat, begins late.
pub(crate) type Meter = (TimeSig, Frac);

pub(crate) fn meters(score: &Score) -> Vec<Meter> {
    let late = |m: usize, i: &MeasureInfo| if score.is_counted(m) { Frac::ZERO } else { i.time.len() - i.len() };
    score.measures.iter().enumerate().map(|(m, i)| (i.time, late(m, i))).collect()
}

/// Beats in a stretch of a time signature that may be longer than one measure.
fn within(time: TimeSig, from: Frac, to: Frac) -> impl Iterator<Item = (Frac, Weight)> {
    let step = time.beat();
    (0i64..).map(move |n| step * Frac::new(n, 1)).skip_while(move |at| *at < from).take_while(move |at| *at < to).map(move |at| {
        let place = at - at.floor_to(time.len());
        let weight = match time.group_at(place) {
            _ if place.is_zero() => Weight::Measure,
            Some((start, _)) if start == place => Weight::Group,
            _ => Weight::Beat,
        };
        (at, weight)
    })
}

pub(crate) fn beats(score: &Score, clock: &Clock, meters: &[Meter]) -> Vec<Beat> {
    let mut out = Vec::new();
    let mut start = Frac::ZERO;
    for (info, (time, late)) in score.measures.iter().zip(meters) {
        let all = within(*time, *late, *late + info.len());
        out.extend(all.map(|(at, weight)| Beat { at: clock.seconds((start + at - *late).to_f64()), weight }));
        start += info.len();
    }
    out
}

/// What to count before starting at a place in a measure: a whole measure, and as much of this one
/// as has gone by. Gives the beats, from zero, and how long it all takes.
pub(crate) fn count_in((time, late): Meter, at: f64, whole: f64) -> (Vec<Beat>, f64) {
    let gone = late + Frac::new((at * 1024.0).round() as i64, 1024);
    let length = time.len() + gone.min(time.len());
    let beats = within(time, Frac::ZERO, length).map(|(at, weight)| Beat { at: at.to_f64() * whole, weight });
    (beats.collect(), length.to_f64() * whole)
}
