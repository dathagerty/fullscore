//! Writing music again in notes twice or half as long.

use crate::edit::{filled, rests};
use crate::*;

/// A moment: a measure, and how far into it.
type Moment = (usize, Frac);

impl Base {
    fn twice(self) -> Option<Base> {
        (self as usize).checked_sub(1).map(|i| Base::ALL[i])
    }
    fn half(self) -> Option<Base> {
        Base::ALL.get(self as usize + 1).copied()
    }
}

/// Whether a note only goes on with the one before, tied to it in full.
fn goes_on(a: &Event, b: &Event) -> bool {
    let plain = |e: &Event| !e.is_rest() && e.dur.tuplet.is_none();
    let same = a.notes.len() == b.notes.len() && a.notes.iter().zip(&b.notes).all(|(m, n)| m.tie && m.pitch == n.pitch);
    plain(a) && plain(b) && same && a.after.notes.is_empty() && b.before.notes.is_empty() && a.tremolo == b.tremolo
        && b.ornament.is_none() && b.dynamic.is_none() && b.lyrics.is_empty() && !b.slur_start && !b.phrase_start && !a.slur_end && !a.phrase_end
}

/// Writes notes tied over barlines, which will be elsewhere, as one where there is a value for them.
fn join(events: Vec<Event>) -> Vec<Event> {
    let mut out: Vec<Event> = Vec::new();
    for e in events {
        let one = out.last().filter(|a| goes_on(a, &e)).and_then(|a| Dur::exactly(a.dur.len() + e.dur.len(), None)).filter(|d| d.dots < 2);
        match (one, out.last_mut()) {
            (Some(dur), Some(a)) => {
                a.dur = dur;
                a.notes.iter_mut().zip(&e.notes).for_each(|(n, m)| n.tie = m.tie);
                (a.slur_end, a.phrase_end, a.gliss, a.after) = (e.slur_end, e.phrase_end, e.gliss, e.after);
                a.artics.extend(e.artics.iter().filter(|x| x.ends() || x.is_fermata()));
            }
            _ => out.push(e),
        }
    }
    out
}

impl Score {
    /// The time that notes from one to another take, both included and tuplets whole.
    pub fn time_of(&self, a: Loc, b: Loc) -> Option<(Moment, Moment)> {
        let (a, b) = if (b.measure, b.at) < (a.measure, a.at) { (b, a) } else { (a, b) };
        Some(((a.measure, self.around(a)?.0), (b.measure, self.around(b)?.1)))
    }
}

impl Tx<'_> {
    /// Writes voices of a staff again with every note twice as long, or half, from the same start. The
    /// marks of the staff go with them, unless another voice plays there too. What was after is
    /// written over, or there are rests in its place. Gives where the first and last of it are in each
    /// voice that has notes, or `None`, having changed things, if there are no such values or a tuplet
    /// would go across a barline: see [`Document::attempt`].
    pub fn stretch(&mut self, staff: StaffId, voices: &[usize], (from, to): (Moment, Moment), twice: bool) -> Option<Vec<(Loc, Loc)>> {
        self.write_out(&[staff], from.0..(to.0 + 1).min(self.score().measures.len()));
        let score = self.score();
        let here = |m: usize| if m == from.0 { from.1 } else { Frac::ZERO }..if m == to.0 { to.1 } else { score.measures[m].len() };
        let bars: Vec<(usize, std::ops::Range<Frac>)> = (from.0..=to.0).filter(|m| *m < score.measures.len()).map(|m| (m, here(m))).filter(|(_, r)| r.start < r.end).collect();
        let part = |v: usize| {
            let one = |(m, r): &(usize, std::ops::Range<Frac>)| {
                let events = filled(score.voice(staff, *m, v), &score.measures[*m], score.late(*m));
                with_onsets(&events).filter(|(at, _)| r.contains(at)).map(|(_, e)| e.clone()).collect::<Vec<_>>()
            };
            bars.iter().flat_map(one).collect::<Vec<Event>>()
        };
        let sounds = |v: &usize| part(*v).iter().any(|e| !e.is_rest());
        let playing: Vec<usize> = (0..VOICES).filter(sounds).collect();
        let (mine, others): (Vec<usize>, Vec<usize>) = playing.into_iter().partition(|v| voices.contains(v));

        let by = if twice { Frac::new(2, 1) } else { Frac::new(1, 2) };
        let mut parts = Vec::new();
        for v in mine {
            let mut events = join(part(v));
            for e in &mut events {
                e.dur.base = if twice { e.dur.base.twice() } else { e.dur.base.half() }?;
                e.leaps.clear();
            }
            parts.push((v, events));
        }
        let mut marks = Vec::new();
        let mut kept = Vec::new();
        if others.is_empty() {
            for (m, r) in &bars {
                let (go, stay): (Vec<Direction>, Vec<Direction>) = score.staff_measure(staff, *m).directions.iter().cloned().partition(|d| r.contains(&d.at));
                let before = score.between(from, (*m, Frac::ZERO));
                marks.extend(go.into_iter().map(|mut d| {
                    let at = before + d.at;
                    if let Some(len) = d.kind.len_mut() {
                        *len = *len * by;
                    }
                    (at * by, d)
                }));
                kept.push((*m, stay));
            }
        }
        let quiet: Vec<(Loc, Frac, Vec<Event>)> = parts.iter().flat_map(|(v, _)| {
            bars.iter().map(|(m, r)| {
                let len = r.end - r.start;
                (Loc { staff, measure: *m, voice: *v, at: r.start }, len, rests(score.late(*m) + r.start, len, score.measures[*m].time, None))
            })
        }).collect();

        kept.into_iter().for_each(|(m, d)| self.set_directions(staff, m, d));
        for (at, len, silence) in quiet {
            if !self.splice(at, len, silence) {
                return None;
            }
        }
        let start = Loc { staff, measure: from.0, voice: 0, at: from.1 };
        let mut out = Vec::new();
        for (i, (voice, events)) in parts.into_iter().enumerate() {
            let marks = if i == 0 { std::mem::take(&mut marks) } else { vec![] };
            out.push(self.paste_excerpt(Loc { voice, ..start }, &Excerpt { events, marks })?);
        }
        // With nothing to play there may still be marks.
        for (after, d) in marks {
            let (m, at) = self.score().after_barline(self.score().later(from, after));
            if m >= self.score().measures.len() {
                break;
            }
            self.add_direction(staff, m, Direction { at, ..d });
        }
        let last = out.iter().map(|o| o.1.measure).max().unwrap_or(0).max(bars.last().map_or(0, |b| b.0));
        for m in from.0..=last {
            for (_, l) in out.clone() {
                if self.score().voice(staff, m, l.voice).iter().all(|e| e.is_rest() && e.artics.is_empty() && e.dynamic.is_none()) {
                    self.set_voice(staff, m, l.voice, vec![]);
                }
            }
        }
        Some(out)
    }
}
