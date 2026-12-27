//! Places what stretches over notes or barlines: slurs, dynamics, hairpins and words. This waits
//! until a system's measures have their places, since such marks must clear whatever they span.
//! Heights are measured from the top line of the staff.

use crate::font::{Face, music_bounds, text_width};
use crate::layout::Unit;
use crate::measure::{self, CHORD, Chord, SUNG};
use crate::scene::{Pt, across, pt};
use crate::smufl::{self, CODA, HEAD, PED, SEGNO, SMALL, WAVE_STEP, barline};
use score::*;
use std::collections::BTreeMap;
use std::ops::Range;

pub const WORDS: f32 = 2.2;
/// Half the open end of a hairpin.
const OPENING: f32 = 0.6;
/// Room between marks side by side.
const GAP: f32 = 0.4;

#[derive(Clone, PartialEq, Debug)]
pub enum Sign {
    Dynamic(char),
    Words(Face, String),
    Chord(String),
    /// Half the opening at the left and right ends.
    Hairpin(f32, f32),
    /// Words that say the same, with dashes after them.
    Gradual(String),
    /// How many octaves higher to play, whether that was said on the line before, and whether it
    /// ends here.
    Octave { octaves: i8, again: bool, ends: bool },
    /// How a stretch of pedal starts and ends.
    Pedal(PedalStart, PedalEnd),
    Ornament(Ornate),
    /// A breath or a caesura, or a fermata over a barline.
    Stop(Articulation),
    /// Words sung to the note at a place, in a verse.
    Syllable(String, Loc, u8),
    /// The line after a word that is held.
    Rule,
    /// To play again this many measures, and how far over the middle the number is, if it needs one.
    Again(usize, f32),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PedalStart {
    Sign,
    /// Down again after a change.
    Changed,
    /// On from the system before.
    Again,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PedalEnd {
    Up,
    /// Up for a moment.
    Changed,
    /// On into the next system.
    On,
}

/// The size of the sign for the pedal, and half the width of the notch for a change.
pub const PEDAL: f32 = 0.8;
pub const NOTCH: f32 = 0.6;

/// An ornament as drawn. Without a glyph it goes on from the system before.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Ornate {
    pub glyph: Option<char>,
    /// Accidentals over and under it.
    pub above: Option<char>,
    pub below: Option<char>,
    /// Waves up to the end of the mark.
    pub line: bool,
}

impl Ornate {
    /// How far it reaches over and under its baseline, accidentals included.
    fn reach(&self) -> (f32, f32) {
        let sign = |c: Option<char>| c.map_or(0.0, |c| (music_bounds(c).max.y - music_bounds(c).min.y) * SMALL + 0.25);
        let (up, down) = self.glyph.map_or((0.9, -0.3), |g| (-music_bounds(g).min.y, music_bounds(g).max.y));
        (up + sign(self.above), down + sign(self.below))
    }
}

pub struct Mark {
    pub row: usize,
    pub x0: f32,
    pub x1: f32,
    /// Baseline.
    pub y: f32,
    pub sign: Sign,
    pub id: Option<MarkId>,
}

/// Room for the numeral of an octave line.
pub fn octave_width(octaves: i8, again: bool) -> f32 {
    smufl::octave(octaves, again).into_iter().map(|c| music_bounds(c).max.x + 0.1).sum()
}

/// How far that numeral reaches over its baseline.
pub fn octave_height(octaves: i8) -> f32 {
    smufl::octave(octaves, false).into_iter().map(|c| -music_bounds(c).min.y).fold(0.0, f32::max)
}

impl Mark {
    fn overlaps(&self, o: &Mark) -> bool {
        self.x0 < o.x1 + GAP * 0.5 && o.x0 < self.x1 + GAP * 0.5
    }
    pub fn top(&self) -> f32 {
        match self.sign {
            Sign::Octave { octaves, .. } => self.y - octave_height(octaves),
            Sign::Pedal(PedalStart::Sign, _) => self.y + music_bounds(PED).min.y * PEDAL,
            Sign::Pedal(..) => self.y - 1.0,
            Sign::Ornament(o) => self.y - o.reach().0,
            Sign::Stop(a) => self.y + music_bounds(smufl::articulation(a, true)).min.y,
            Sign::Rule => self.y,
            Sign::Again(n, over) => self.y - if n > 1 { over + 1.0 } else { 1.2 },
            Sign::Chord(_) => self.y - 2.2,
            _ => self.y - 1.7,
        }
    }
    pub fn bottom(&self) -> f32 {
        match self.sign {
            Sign::Octave { .. } | Sign::Pedal(..) => self.y + 0.1,
            Sign::Ornament(o) => self.y + o.reach().1,
            Sign::Stop(_) => self.y,
            Sign::Again(..) => self.y + 1.2,
            _ => self.y + 0.6,
        }
    }
}

pub struct Slur {
    pub row: usize,
    pub curve: [Pt; 4],
    /// None for those of grace notes.
    pub id: Option<SlurId>,
    /// Whether it starts here and whether it ends here, or else goes on from line to line.
    pub ends: [bool; 2],
}

/// Pulls a curve into shape.
fn bend(p: &mut [Pt; 4], b: Bend, ends: [bool; 2]) {
    let far = |by: [i16; 2], on: bool| if on { by.map(|x| f32::from(x) / 10.0) } else { [0.0; 2] };
    let (start, end) = (far(b.start, ends[0]), far(b.end, ends[1]));
    // The middle of a curve moves three quarters as far as the points that shape it.
    let up = f32::from(b.middle) / 7.5;
    for (p, (by, up)) in p.iter_mut().zip([(start, 0.0), (start, up), (end, up), (end, 0.0)]) {
        *p = pt(p.x + by[0], p.y - by[1] - up);
    }
}

/// A slur from one staff to another. Its curve waits until they have their places.
pub struct Crossing {
    pub rows: [usize; 2],
    pub id: SlurId,
    /// Whether it starts here and whether it ends here.
    pub whole: [bool; 2],
    bend: Bend,
    ends: [Pt; 2],
    over: bool,
    /// What it has to clear, by row.
    under: Vec<(usize, Pt)>,
}

impl Crossing {
    /// Its curve, given where a row is. As these can be steep, they bend away from the straight
    /// way between their ends rather than up or down.
    pub fn curve(&self, y: impl Fn(usize) -> f32) -> [Pt; 4] {
        let at = |row: usize, p: Pt| pt(p.x, p.y + y(row));
        let (start, end) = (at(self.rows[0], self.ends[0]), at(self.rows[1], self.ends[1]));
        let under: Vec<Pt> = self.under.iter().map(|(row, p)| at(*row, *p)).collect();
        let (dx, dy) = (end.x - start.x, end.y - start.y);
        let len = dx.hypot(dy).max(0.1);
        let down = across(start, end);
        let out = if self.over { pt(-down.x, -down.y) } else { down };
        let curve = |h: f32| {
            let on = |k: f32| pt(start.x + dx * k + out.x * h, start.y + dy * k + out.y * h);
            [start, on(0.25), on(0.75), end]
        };
        let mut h = (0.8 + len * 0.09).min(4.0);
        let hits = |c: &[Pt; 4]| under.iter().any(|q| {
            let t = ((q.x - start.x) * dx + (q.y - start.y) * dy) / (len * len);
            let p = bezier(c, t.clamp(0.0, 1.0));
            t > 0.05 && t < 0.95 && (q.x - p.x) * out.x + (q.y - p.y) * out.y > 0.0
        });
        while h < 12.0 && hits(&curve(h)) {
            h += 0.4;
        }
        let mut c = curve(h);
        bend(&mut c, self.bend, self.whole);
        c
    }
}

/// A slur from place to place, raised until nothing is in its way.
fn arch(start: Pt, end: Pt, over: bool, hits: impl Fn(&[Pt; 4], f32) -> bool) -> [Pt; 4] {
    let sign = if over { -1.0 } else { 1.0 };
    let w = end.x - start.x;
    let mut h = (0.8 + w * 0.09).min(4.0);
    let curve = |h: f32| [start, pt(start.x + w * 0.25, start.y + sign * h), pt(end.x - w * 0.25, end.y + sign * h), end];
    while h < 12.0 && hits(&curve(h), w.max(0.1)) {
        h += 0.4;
    }
    curve(h)
}

/// What is already drawn around a staff.
#[derive(Clone, Copy)]
struct Around<'a> {
    slurs: &'a [Slur],
    ornaments: &'a [Mark],
}

/// The bracket over an ending, above the top staff.
pub struct Bracket {
    pub x0: f32,
    pub x1: f32,
    pub y: f32,
    /// Its numbers, unless it goes on from the system before.
    pub text: Option<String>,
    pub closed: bool,
}

/// Whether it is about the end of a measure.
fn ends(h: Heading) -> bool {
    matches!(h, Heading::Jump | Heading::Fine | Heading::ToCoda)
}

/// What stands above the whole system, for everyone.
pub struct Over {
    pub x: f32,
    /// Baseline.
    pub y: f32,
    pub what: Above,
    /// None for what goes on from the line before.
    pub id: Option<HeadingId>,
}

pub enum Above {
    Sign(char),
    Rehearsal(String),
    /// Words in bold, and a metronome mark.
    Tempo(String, String),
    /// Words in italics about the speed, and how wide they are with the dashes after them.
    Gradual(String, f32),
    /// Words in italics, with a small coda sign after them or without.
    Jump(String, bool),
}

pub const SIGN: f32 = 0.8;
pub const SMALL_SIGN: f32 = 0.55;
/// Height of each further line of words above a system, where they would run into each other.
const LINE_ABOVE: f32 = 3.6;

impl Above {
    pub fn width(&self) -> f32 {
        let sign = |c, scale: f32| (music_bounds(c).max.x - music_bounds(c).min.x) * scale;
        match self {
            Above::Sign(c) => sign(*c, SIGN),
            Above::Rehearsal(t) => text_width(Face::Bold, t, 2.8) + 1.2,
            Above::Tempo(t, mark) if t.is_empty() => text_width(Face::Roman, mark, 2.3),
            Above::Tempo(t, mark) => text_width(Face::Bold, t, 2.6) + 0.8 + text_width(Face::Roman, mark, 2.1),
            Above::Gradual(_, width) => *width,
            Above::Jump(t, coda) => text_width(Face::Italic, t, 2.4) + if *coda { 0.4 + sign(CODA, SMALL_SIGN) } else { 0.0 },
        }
    }
}

/// The size of words about the speed.
pub const SPEED: f32 = 2.5;
/// How long the dashes after them are, and as far apart.
pub const DASH: f32 = 1.0;

fn metronome(t: &Tempo) -> String {
    let mark = format!("♩ = {}", t.quarters.round());
    if t.text.is_empty() { mark } else { format!("({mark})") }
}

/// How far down the hooks of a bracket reach.
pub const HOOK: f32 = 2.0;

/// The marks of one system, and how far each staff reaches with them.
#[derive(Default)]
pub struct Marks {
    pub marks: Vec<Mark>,
    pub slurs: Vec<Slur>,
    pub crossings: Vec<Crossing>,
    pub brackets: Vec<Bracket>,
    pub over: Vec<Over>,
    /// The highest baseline among those.
    pub top_most: f32,
    pub top: Vec<f32>,
    pub bottom: Vec<f32>,
    /// How far marks may be beyond those, having been moved by hand.
    pub strayed: f32,
}

/// A hairpin on a visible staff, with both ends as (measure, offset).
pub struct Pin {
    from: (usize, Frac),
    to: (usize, Frac),
    shape: Hairpin,
    words: Option<String>,
    above: bool,
    id: DirectionId,
}

impl Pin {
    /// Whether any of it is in these measures of this staff.
    pub fn is_in(&self, staff: StaffId, ms: &Range<usize>) -> bool {
        self.id.staff == staff && self.from < (ms.end, Frac::ZERO) && self.to > (ms.start, Frac::ZERO)
    }
}

fn hairpins(score: &Score, staves: &[StaffId]) -> Vec<Pin> {
    let mut out = Vec::new();
    for &staff in staves {
        for measure in 0..score.measures.len() {
            for (index, d) in score.staff_measure(staff, measure).directions.iter().enumerate() {
                if let DirectionKind::Hairpin { shape, len, words } = &d.kind {
                    let from = (measure, d.at);
                    let id = DirectionId { staff, measure, index };
                    out.push(Pin { from, to: score.later(from, *len), shape: *shape, words: words.clone(), above: d.above, id });
                }
            }
        }
    }
    out
}

/// An octave line on a visible staff.
struct Shift {
    from: (usize, Frac),
    to: (usize, Frac),
    octaves: i8,
    id: DirectionId,
}

fn shifts(score: &Score, staves: &[StaffId]) -> Vec<Shift> {
    let mut out = Vec::new();
    for &staff in staves {
        for measure in 0..score.measures.len() {
            // Drums have no octaves.
            if score.parts[staff.part].at(measure).is_kit() {
                continue;
            }
            for (index, d) in score.staff_measure(staff, measure).directions.iter().enumerate() {
                if let DirectionKind::Octave { octaves, len } = d.kind {
                    let from = (measure, d.at);
                    out.push(Shift { from, to: score.later(from, len), octaves, id: DirectionId { staff, measure, index } });
                }
            }
        }
    }
    out
}

/// A pedal held down, on a visible staff.
struct Press {
    from: (usize, Frac),
    to: (usize, Frac),
    /// Whether it starts, and ends, with a change.
    changes: (bool, bool),
    id: DirectionId,
}

fn presses(score: &Score, staves: &[StaffId]) -> Vec<Press> {
    let mut out: Vec<Press> = Vec::new();
    for &staff in staves {
        let first = out.len();
        for measure in 0..score.measures.len() {
            for (index, d) in score.staff_measure(staff, measure).directions.iter().enumerate() {
                if let DirectionKind::Pedal { len } = d.kind {
                    let from = (measure, d.at);
                    let last = out.get_mut(first..).and_then(|o| o.last_mut());
                    let changed = last.filter(|p| score.between(p.to, from).is_zero()).map(|p| p.changes.1 = true).is_some();
                    out.push(Press { from, to: score.later(from, len), changes: (changed, false), id: DirectionId { staff, measure, index } });
                }
            }
        }
    }
    out
}

/// What joins two syllables of a verse, or holds one: from its note to that of the next, or the last
/// it is held through.
pub struct Join {
    staff: StaffId,
    voice: usize,
    verse: u8,
    from: (usize, Frac),
    to: (usize, Frac),
    line: bool,
}

/// A slur between two notes, or a phrase mark.
struct Arc {
    staff: StaffId,
    voice: usize,
    phrase: bool,
    id: SlurId,
    from: (usize, Frac),
    to: (usize, Frac),
}

/// Where syllables start and end, by the moment they are sung.
type Ends = BTreeMap<(usize, Frac), (f32, f32)>;

fn joins(score: &Score, staff: StaffId, out: &mut Vec<Join>) {
    for voice in 0..VOICES {
        // Verses whose last syllable is not done with, and how far it has got.
        let mut open: Vec<Join> = Vec::new();
        for measure in 0..score.measures.len() {
            let events = score.voice(staff, measure, voice);
            if events.is_empty() {
                // Silence ends a line, but not a word.
                out.extend(open.extract_if(.., |j| j.line));
            }
            for (at, e) in with_onsets(events) {
                let here = (measure, at);
                for mut j in std::mem::take(&mut open) {
                    if e.syllable(j.verse).is_some() || j.line && e.is_rest() {
                        j.to = if j.line { j.to } else { here };
                        out.push(j);
                    } else {
                        j.to = if j.line { here } else { j.to };
                        open.push(j);
                    }
                }
                let follows = e.lyrics.iter().filter(|s| s.follow != Follow::Space);
                open.extend(follows.map(|s| Join { staff, voice, verse: s.verse, from: here, to: here, line: s.follow == Follow::Line }));
            }
        }
        out.extend(open);
    }
}

/// What may go on from one system to the next.
pub struct Spans {
    pub pins: Vec<Pin>,
    shifts: Vec<Shift>,
    presses: Vec<Press>,
    arcs: Vec<Arc>,
    leaps: Vec<(Loc, Loc)>,
    joins: Vec<Join>,
    /// Staves with words under them and all other marks above.
    sung: Vec<StaffId>,
}

impl Spans {
    pub fn new(score: &Score, staves: &[StaffId]) -> Spans {
        let sung: Vec<StaffId> = staves.iter().copied().filter(|s| score.is_sung(*s)).collect();
        let mut all = Vec::new();
        sung.iter().for_each(|s| joins(score, *s, &mut all));
        let mut arcs = Vec::new();
        for (phrase, &staff) in [false, true].into_iter().flat_map(|p| staves.iter().map(move |s| (p, s))) {
            for voice in 0..VOICES {
                let slurs = score.slurs(staff, voice, phrase).into_iter();
                arcs.extend(slurs.map(|(from, to)| {
                    let loc = Loc { staff, voice, measure: from.0, at: from.1 };
                    let id = if phrase { SlurId::Phrase(loc) } else { SlurId::Slur(loc) };
                    Arc { staff, voice, phrase, id, from, to }
                }));
            }
        }
        let mut parts: Vec<usize> = staves.iter().map(|s| s.part).collect();
        parts.dedup();
        let leaps = parts.into_iter().flat_map(|p| score.leaps(p)).collect();
        Spans { pins: hairpins(score, staves), shifts: shifts(score, staves), presses: presses(score, staves), arcs, leaps, joins: all, sung }
    }
}

/// A system whose measures have their places, but whose staves may not.
pub struct Line<'a> {
    pub score: &'a Score,
    pub staves: &'a [StaffId],
    pub units: &'a [Unit],
    /// Barline places: one per unit and one at the end.
    pub x: &'a [f32],
    pub stretch: f32,
    /// Measure numbers stand over every barline.
    pub numbered: bool,
    /// Whether everyone reads concert pitch.
    pub concert: bool,
    /// Whether this is a part by itself, where marks are moved apart from the score.
    pub part: bool,
}

impl Line<'_> {
    pub fn place(&self, spans: &Spans) -> Marks {
        let mut out = Marks::default();
        let xs: Vec<Vec<f32>> = self.units.iter().map(|u| u.eng.xs(self.stretch)).collect();
        for row in 0..self.staves.len() {
            let staves = || self.units.iter().map(|u| &u.eng.staves[row]);
            let mut top = staves().map(|s| s.top).fold(f32::MAX, f32::min);
            let mut bottom = staves().map(|s| s.bottom).fold(f32::MIN, f32::max);

            let first_slur = out.slurs.len();
            self.slurs(row, &xs, &spans.arcs, &mut out);
            self.leaps(row, &xs, &spans.leaps, &mut out);
            let first_mark = out.marks.len();
            let slurs = &out.slurs[first_slur..];
            let mut ornaments = Vec::new();
            let mut who: Vec<(StaffId, usize)> = staves().flat_map(|s| s.chords.iter().map(|c| (c.staff, c.voice))).collect();
            who.sort_by_key(|w| (w.0 != self.staves[row], w.0.staff, w.1));
            who.dedup();
            for (staff, voice) in who {
                self.ornaments(row, (staff, voice), &xs, slurs, &mut ornaments);
            }
            self.octave_lines(row, &xs, &spans.shifts, slurs, &mut ornaments);
            self.agains(row, &mut ornaments);
            self.pauses(row, &xs, slurs, &mut ornaments);
            let around = Around { slurs, ornaments: &ornaments };
            let sung = spans.sung.contains(&self.staves[row]);
            for over in [true, false] {
                self.loudness(row, &xs, around, &spans.pins, (over, sung), &mut out.marks);
            }
            let louds = out.marks.split_off(first_mark);
            self.above(row, &xs, around, &louds, &mut out.marks);
            self.pedals(row, &xs, &spans.presses, around, &louds, &mut out.marks);
            out.marks.extend(louds);

            for s in slurs {
                for i in 0..=8 {
                    let y = bezier(&s.curve, i as f32 / 8.0).y;
                    top = top.min(y - 0.2);
                    bottom = bottom.max(y + 0.2);
                }
            }
            for m in &out.marks[first_mark..] {
                top = top.min(m.top());
                bottom = bottom.max(m.bottom());
            }
            if row == 0 {
                self.brackets(&xs, around, &out.marks[first_mark..], &mut out.brackets);
                top = out.brackets.iter().map(|b| b.y - 0.2).fold(top, f32::min);
            }
            for m in &ornaments {
                top = top.min(m.top());
                bottom = bottom.max(m.bottom());
            }
            out.marks.extend(ornaments);
            if sung {
                bottom = self.words(row, &xs, bottom, &spans.joins, &mut out.marks);
            }
            out.top.push(top);
            out.bottom.push(bottom);
        }
        for c in &out.crossings {
            for (row, p) in c.rows.into_iter().zip(c.ends) {
                out.top[row] = out.top[row].min(p.y - 1.0);
                out.bottom[row] = out.bottom[row].max(p.y + 1.0);
            }
        }
        self.over(&xs, &mut out);
        for s in &mut out.slurs {
            let Some(b) = s.id.map(|id| self.score.slur_shape(id).bends.of(self.part)).filter(|b| *b != Bend::default()) else { continue };
            let before = s.curve;
            bend(&mut s.curve, b, s.ends);
            out.strayed = before.iter().zip(&s.curve).map(|(a, b)| (a.y - b.y).abs()).fold(out.strayed, f32::max);
        }
        // All of this went as if nothing had been moved by hand, so that moving one mark leaves the
        // others alone, and the staves too.
        for m in &mut out.marks {
            let Some(moved) = m.id.and_then(|id| self.score.moved(id)) else { continue };
            let [right, up] = moved.of(self.part).map(|x| f32::from(x) / 10.0);
            (m.x0, m.x1, m.y) = (m.x0 + right, m.x1 + right, m.y - up);
            out.strayed = out.strayed.max(up.abs());
        }
        out
    }

    /// Signs, rehearsal and tempo marks, and instructions to jump.
    fn over(&self, xs: &[Vec<f32>], out: &mut Marks) {
        let base = out.top[0].min(-2.0) - 0.8;
        // What is taken on each line, upwards.
        let mut taken: Vec<Vec<(f32, f32)>> = Vec::new();
        // Above the measure numbers from one barline on as far as a place.
        let clear = |from: usize, to: f32| {
            let there = (from..self.units.len()).filter(|u| self.x[*u] < to && self.units[*u].measure > 0 && (self.numbered || *u == 0));
            there.map(|u| -number_height(&self.units[u], u == 0) - 2.2).fold(0.0, f32::min)
        };
        // What still goes on from the line before.
        let going = self.units.first().and_then(|u| self.slowing_into(u.measure));
        for (u, unit) in self.units.iter().enumerate() {
            let info = &self.score.measures[unit.measure];
            let mut y = base;
            if unit.measure > 0 && (self.numbered || u == 0) {
                // Clear of the measure number.
                y = y.min(-number_height(unit, u == 0) - 2.2);
            }
            let mut put = |x: f32, y: f32, what: Above, heading: Option<Heading>| {
                let end = x + what.width();
                let free = |l: &Vec<(f32, f32)>| l.iter().all(|t| x >= t.1 + 0.3 || end + 0.3 <= t.0);
                let line = taken.iter().position(free).unwrap_or_else(|| {
                    taken.push(vec![]);
                    taken.len() - 1
                });
                taken[line].push((x, end));
                let y = y - LINE_ABOVE * line as f32;
                out.top_most = out.top_most.min(y);
                // The others stay where they are.
                let at = unit.measure + if heading.is_some_and(ends) { unit.eng.span - 1 } else { 0 };
                let id = heading.map(|heading| HeadingId { measure: at, heading });
                let moved = id.and_then(|id| self.score.moved(MarkId::Heading(id))).unwrap_or_default();
                let [right, up] = moved.of(self.part).map(|x| f32::from(x) / 10.0);
                out.over.push(Over { x: x + right, y: y - up, what, id });
                out.strayed = out.strayed.max(up.abs());
                end
            };
            if let Some(end) = going.filter(|_| u == 0) {
                let x = self.x[0] + unit.eng.x_at(Frac::ZERO, &xs[0]);
                let width = self.x_near(end, xs) - 0.8 - x;
                if width > DASH {
                    put(x, y.min(clear(0, x + width)), Above::Gradual(String::new(), width), None);
                }
            }
            let mut x = self.x[u];
            let mut tx = x + if u == 0 { 4.0 } else { 0.3 };
            for (_, sign, what) in [(info.segno, SEGNO, Heading::Segno), (info.coda, CODA, Heading::Coda)].into_iter().filter(|s| s.0) {
                x = put(x, y, Above::Sign(sign), Some(what)) + 0.8;
                tx = tx.max(x);
            }
            if let Some(r) = &info.rehearsal {
                tx = tx.max(put(x, y, Above::Rehearsal(r.clone()), Some(Heading::Rehearsal)) + 1.0);
            }
            if let Some(t) = &info.tempo {
                let mark = metronome(t);
                tx = put(tx, y, Above::Tempo(t.text.clone(), mark), Some(Heading::Tempo)) + 1.0;
            }
            for t in &info.tempos {
                let x = self.x[u] + unit.eng.x_at(t.at, &xs[u]) - 0.2;
                let x = if t.at.is_zero() { x.max(tx) } else { x };
                let what = Some(Heading::of(t.at, &t.kind));
                let end = match &t.kind {
                    Pace::Mark(t) => put(x, y, Above::Tempo(t.text.clone(), metronome(t)), what),
                    Pace::Back(text) => put(x, y, Above::Gradual(text.clone(), text_width(Face::Italic, text, SPEED)), what),
                    Pace::Gradual(g) => {
                        let text = text_width(Face::Italic, &g.text, SPEED);
                        let until = self.x_near(self.score.later((unit.measure, t.at), g.len), xs).min(self.x_near(self.next_pace((unit.measure, t.at)), xs));
                        let width = text.max(until - 0.8 - x);
                        put(x, y.min(clear(u, x + width)), Above::Gradual(g.text.clone(), width), what)
                    }
                };
                if t.at.is_zero() {
                    tx = end + 1.0;
                }
            }
            let last = &self.score.measures[unit.measure + unit.eng.span - 1];
            let mut jumps = Vec::new();
            jumps.extend(last.jump.map(|j| (Above::Jump(j.name().into(), false), Heading::Jump)));
            jumps.extend(last.fine.then(|| (Above::Jump("Fine".into(), false), Heading::Fine)));
            jumps.extend(last.to_coda.then(|| (Above::Jump("To Coda".into(), true), Heading::ToCoda)));
            let mut right = self.x[u + 1] - 0.6;
            for (j, what) in jumps {
                let x = right - j.width();
                put(x, y, j, Some(what));
                right = x - 1.0;
            }
        }
    }

    /// Where a moment is on this line, or its nearer end.
    fn x_near(&self, (measure, at): (usize, Frac), xs: &[Vec<f32>]) -> f32 {
        let Some(u) = self.units.iter().rposition(|u| u.measure <= measure) else { return self.x[0] };
        let unit = &self.units[u];
        if measure >= unit.measure + unit.eng.span {
            return self.x[u + 1];
        }
        self.x[u] + unit.eng.x_at(self.score.between((unit.measure, Frac::ZERO), (measure, at)), &xs[u])
    }

    /// The next moment after one where something is said about the speed, or the end.
    fn next_pace(&self, (measure, at): (usize, Frac)) -> (usize, Frac) {
        let all = &self.score.measures;
        let next = (measure..all.len()).find_map(|m| {
            let mut there = all[m].paces().into_iter().map(|t| t.at);
            there.find(|x| (m, *x) > (measure, at)).map(|at| (m, at))
        });
        next.unwrap_or_else(|| (all.len() - 1, all[all.len() - 1].len()))
    }

    /// If the speed is still changing at the start of a measure, where that ends.
    fn slowing_into(&self, measure: usize) -> Option<(usize, Frac)> {
        let start = (measure, Frac::ZERO);
        let last = |m: &usize| self.score.measures[*m].paces().pop().map(|t| (*m, t));
        let (m, t) = (0..measure).rev().find_map(|m| last(&m))?;
        let Pace::Gradual(g) = &t.kind else { return None };
        let end = self.score.later((m, t.at), g.len).min(self.next_pace((m, t.at)));
        (end > start).then_some(end)
    }

    /// Brackets over endings. Those side by side are level.
    fn brackets(&self, xs: &[Vec<f32>], around: Around, marks: &[Mark], out: &mut Vec<Bracket>) {
        let ending = |u: usize| &self.score.measures[self.units[u].measure].ending;
        let mut u = 0;
        let mut row = out.len();
        while u < self.units.len() {
            if ending(u).is_empty() {
                row = out.len();
                u += 1;
                continue;
            }
            let from = u;
            while u < self.units.len() && ending(u) == ending(from) {
                u += 1;
            }
            let measures = self.score.ending_at(self.units[from].measure);
            let last = &self.units[u - 1];
            let end = last.measure + last.eng.span;
            let starts = measures.start == self.units[from].measure;
            let x0 = if from == 0 { self.x[0] + self.units[0].eng.lead - 0.8 } else { self.x[from] + 0.2 };
            let x1 = self.x[u] - 0.2;
            let mut roof = self.reach(0, (x0, x1), xs, around).0.min(-0.4);
            for m in marks.iter().filter(|m| m.y < 0.0 && m.x0 <= x1 && m.x1 >= x0) {
                roof = roof.min(m.top());
            }
            if self.numbered {
                roof = roof.min(self.over_numbers((from, u - 1), (x0, x1)));
            }
            let text = starts.then(|| ending(from).iter().map(|n| format!("{n}.")).collect::<Vec<_>>().join(" "));
            let closed = end == measures.end && self.score.ending_closes(end - 1);
            out.push(Bracket { x0, x1, y: roof - 0.5 - HOOK, text, closed });
            let level = out[row..].iter().map(|b| b.y).fold(f32::MAX, f32::min);
            out[row..].iter_mut().for_each(|b| b.y = level);
        }
    }

    /// The top of the measure numbers that lie between two places.
    fn over_numbers(&self, (from, to): (usize, usize), (x0, x1): (f32, f32)) -> f32 {
        let mut roof = 0.0f32;
        for v in from..=to {
            let n = self.score.measure_number(self.units[v].measure).to_string();
            if self.x[v] <= x1 && self.x[v] + text_width(Face::Italic, &n, 1.9) >= x0 {
                roof = roof.min(-number_height(&self.units[v], false) - 1.4);
            }
        }
        roof
    }

    fn unit_at(&self, x: f32) -> usize {
        self.x.partition_point(|b| *b <= x).saturating_sub(1).min(self.units.len() - 1)
    }

    fn unit_of(&self, measure: usize) -> Option<usize> {
        let u = self.units.partition_point(|u| u.measure + u.eng.span <= measure);
        self.units.get(u).filter(|unit| unit.measure <= measure).map(|_| u)
    }

    fn x_of(&self, (measure, at): (usize, Frac), xs: &[Vec<f32>]) -> Option<f32> {
        let u = self.unit_of(measure)?;
        Some(self.x[u] + self.units[u].eng.x_at(at, &xs[u]))
    }

    /// The highest and lowest points of what is drawn on a staff between two places.
    fn reach(&self, row: usize, (x0, x1): (f32, f32), xs: &[Vec<f32>], around: Around) -> (f32, f32) {
        let (mut top, mut bottom) = barline(self.score.parts[self.staves[row].part].most_lines());
        let bottom_line = bottom;
        let mut cover = |a: f32, b: f32, t: f32, l: f32| {
            if a <= x1 && b >= x0 {
                top = top.min(t);
                bottom = bottom.max(l);
            }
        };
        for u in self.unit_at(x0)..=self.unit_at(x1) {
            let e = &self.units[u].eng.staves[row];
            let at = |col: usize| self.x[u] + xs[u][col];
            let place = |c: &Chord| at(c.col) + c.dx;
            for f in &e.lead {
                let b = music_bounds(f.glyph);
                cover(self.x[u] + f.x, self.x[u] + f.x + b.max.x, f.y + b.min.y, f.y + b.max.y);
            }
            for c in e.chords.iter().flat_map(Chord::all) {
                cover(place(c) - c.left, place(c) + c.right, c.top(), c.bottom());
                for a in &c.accidentals {
                    let y = a.2 as f32 / 2.0;
                    cover(place(c) + a.1, place(c), y - 1.4, y + 0.8);
                }
            }
            for t in &e.tuplets {
                cover(at(t.cols.0), at(t.cols.1) + HEAD, t.y - 1.0, t.y + 1.0);
            }
            // Where a beam between staves is going to be.
            for k in &self.units[u].eng.knees {
                let Some((over, under)) = k.between(&self.units[u].eng) else { continue };
                let cols = k.all(&self.units[u].eng).map(|(_, c)| c.col);
                let (a, b) = (cols.clone().min().unwrap_or(0), cols.max().unwrap_or(0));
                // It may slope, and have a number on either side.
                let room = if k.number.is_some() { 2.2 } else { 1.0 };
                if k.rows().0 == row {
                    cover(at(a), at(b) + HEAD, 0.0, over + k.thickness() + room);
                } else if k.rows().1 == row {
                    cover(at(a), at(b) + HEAD, under - room, 0.0);
                }
            }
            if self.units[u].eng.span > 1 {
                cover(self.x[u], self.x[u + 1], -2.6, bottom_line);
            }
        }
        for m in around.ornaments {
            cover(m.x0, m.x1, m.top(), m.bottom());
        }
        for s in around.slurs {
            let (a, b) = (s.curve[0].x, s.curve[3].x);
            for i in 0..=16 {
                let p = bezier(&s.curve, i as f32 / 16.0);
                let near = (b - a) / 32.0;
                cover(p.x - near, p.x + near, p.y - 0.2, p.y + 0.2);
            }
        }
        (top, bottom)
    }

    /// Puts a mark over or under whatever is drawn on its staff.
    fn beside(&self, mut m: Mark, xs: &[Vec<f32>], around: Around, gap: f32, under: bool) -> Mark {
        let across = (m.x0, m.x1);
        let (mut roof, floor) = self.reach(m.row, across, xs, around);
        if self.numbered && m.row == 0 {
            roof = roof.min(self.over_numbers((self.unit_at(m.x0), self.unit_at(m.x1)), across));
        }
        m.y = if under { floor + gap + (m.y - m.top()) } else { roof - gap - m.bottom() };
        m
    }

    /// Signs to play again what was before.
    fn agains(&self, row: usize, out: &mut Vec<Mark>) {
        for (u, unit) in self.units.iter().enumerate().filter(|(_, unit)| unit.eng.staves[row].again) {
            let Some((n, place)) = self.score.again(self.staves[row], unit.measure) else { continue };
            let middle = match place {
                Again::Middle => (self.x[u] + unit.eng.lead - 1.0 + self.x[u + 1]) / 2.0,
                Again::End => self.x[u + 1] - smufl::THIN_BAR / 2.0,
            };
            let width = music_bounds(smufl::again(n)).max.x;
            let (top, bottom) = smufl::barline(self.score.parts[self.staves[row].part].at(unit.measure).lines);
            let (across, y) = ((middle - width / 2.0, middle + width / 2.0), (top + bottom) / 2.0);
            let clear = if row == 0 && self.numbered { self.over_numbers((u, (u + 1).min(self.units.len() - 1)), across) } else { f32::MAX };
            let over = y - (y - 3.6).min(clear - 1.2);
            out.push(Mark { row, x0: across.0, x1: across.1, y, sign: Sign::Again(n, over), id: None });
        }
    }

    /// Fermatas over barlines and over the rests of silent measures.
    fn pauses(&self, row: usize, xs: &[Vec<f32>], slurs: &[Slur], out: &mut Vec<Mark>) {
        let mut put = |a: Articulation, middle: f32, units: (usize, usize)| {
            let width = music_bounds(smufl::articulation(a, true)).max.x;
            let across = (middle - width / 2.0, middle + width / 2.0);
            let mut y = self.reach(row, across, xs, Around { slurs, ornaments: out }).0;
            if row == 0 && self.numbered {
                y = y.min(self.over_numbers(units, across));
            }
            out.push(Mark { row, x0: across.0, x1: across.1, y: y - 0.7, sign: Sign::Stop(a), id: None });
        };
        for (u, unit) in self.units.iter().enumerate() {
            let silent = self.score.staff_measure(self.staves[row], unit.measure).pause();
            if let Some(a) = silent.filter(|_| unit.eng.staves[row].full_rest) {
                put(a, (self.x[u] + unit.eng.lead - 1.0 + self.x[u + 1]) / 2.0, (u, u));
            }
            let info = &self.score.measures[unit.measure + unit.eng.span - 1];
            let Some(a) = info.fermata else { continue };
            // In the middle of a thick one.
            let thick = info.barline == Barline::Final || info.repeat_end.is_some();
            put(a, self.x[u + 1] - if thick { 0.5 } else { 0.0 }, (u, (u + 1).min(self.units.len() - 1)));
        }
    }

    /// Octave lines, over the staff or, for lower octaves, under it.
    fn octave_lines(&self, row: usize, xs: &[Vec<f32>], shifts: &[Shift], slurs: &[Slur], out: &mut Vec<Mark>) {
        let (first, last) = (&self.units[0], &self.units[self.units.len() - 1]);
        let (start, end) = ((first.measure, Frac::ZERO), (last.measure + last.eng.span, Frac::ZERO));
        for s in shifts.iter().filter(|s| s.id.staff == self.staves[row] && s.from < end && s.to > start) {
            let (again, ends) = (s.from < start, s.to < end);
            let x0 = if again { self.x[0] + first.eng.lead - 0.6 } else { self.x_of(s.from, xs).unwrap_or(self.x[0]) - 0.2 };
            // To the end of the last note, even if that lasts longer.
            let notes = self.units.iter().enumerate().flat_map(|(u, unit)| unit.eng.staves[row].chords.iter().map(move |c| (u, unit, c)));
            let under = notes.filter(|(_, unit, c)| !c.heads.is_empty() && (unit.measure, c.at) < s.to && (unit.measure, c.at) >= s.from);
            let reached = under.map(|(u, _, c)| self.x[u] + xs[u][c.col] + c.right + 0.3).reduce(f32::max);
            let edge = self.x[self.x.len() - 1] - 0.3;
            let x1 = if ends { reached.or_else(|| Some(self.x_of(s.to, xs)? - 0.5)).unwrap_or(edge) } else { edge };
            let sign = Sign::Octave { octaves: s.octaves, again, ends };
            let x1 = x1.max(x0 + octave_width(s.octaves, again) + 0.2);
            let m = Mark { row, x0, x1, y: 0.0, sign, id: Some(s.id.into()) };
            out.push(self.beside(m, xs, Around { slurs, ornaments: out }, 0.6, s.octaves < 0));
        }
    }

    /// Pedals under the staff and all its other marks, all of a system on one line.
    fn pedals(&self, row: usize, xs: &[Vec<f32>], presses: &[Press], around: Around, louds: &[Mark], out: &mut Vec<Mark>) {
        let (first, last) = (&self.units[0], &self.units[self.units.len() - 1]);
        let (start, end) = ((first.measure, Frac::ZERO), (last.measure + last.eng.span, Frac::ZERO));
        let begin = out.len();
        let mut y = 7.0f32;
        for p in presses.iter().filter(|p| p.id.staff == self.staves[row] && p.from < end && p.to > start) {
            let last_bar = self.x[self.x.len() - 1];
            let on = p.to >= end || p.changes.1 && self.score.between(p.to, end).is_zero();
            let (from, x0) = match p.changes.0 {
                _ if p.from < start => (PedalStart::Again, self.x[0] + first.eng.lead - 0.6),
                false => (PedalStart::Sign, self.x_of(p.from, xs).unwrap_or(self.x[0]) - 0.3),
                // With nothing before it on this system there is no notch to go on from.
                true if p.from == start => (PedalStart::Sign, self.x_of(p.from, xs).unwrap_or(self.x[0]) - 0.3),
                true => (PedalStart::Changed, self.x_of(p.from, xs).unwrap_or(self.x[0]) + HEAD / 2.0),
            };
            let (to, x1) = match p.changes.1 {
                _ if on => (PedalEnd::On, last_bar - 0.3),
                // Where the next note is, not at the barline before it.
                true => (PedalEnd::Changed, self.x_of(self.score.after_barline(p.to), xs).unwrap_or(last_bar) + HEAD / 2.0),
                false => (PedalEnd::Up, self.x_of(p.to, xs).unwrap_or(last_bar) - 0.4),
            };
            let least = if from == PedalStart::Sign { music_bounds(PED).max.x * PEDAL + 0.8 } else { 1.2 };
            let m = Mark { row, x0, x1: x1.max(x0 + least), y: 0.0, sign: Sign::Pedal(from, to), id: Some(p.id.into()) };
            let floor = self.reach(row, (m.x0, m.x1), xs, around).1;
            let floor = louds.iter().filter(|o| o.overlaps(&m)).fold(floor, |f, o| f.max(o.bottom()));
            y = y.max(floor + 0.5 + (m.y - m.top()));
            out.push(m);
        }
        out[begin..].iter_mut().for_each(|m| m.y = y);
    }

    /// Ornaments and breaths of one voice, over the staff or, for the lower of two voices, under it.
    fn ornaments(&self, row: usize, who: (StaffId, usize), xs: &[Vec<f32>], slurs: &[Slur], out: &mut Vec<Mark>) {
        let edge = self.x[self.x.len() - 1] - 0.4;
        // Where a note ends, or the graces after it begin.
        let end_of = |loc: Loc| {
            let Some(u) = self.unit_of(loc.measure) else { return edge };
            let Some((_, c)) = self.units[u].eng.find(who.0, who.1, |c| c.at == loc.at) else { return edge };
            let end = self.x[u] + self.units[u].eng.x_at(c.at + c.dur.len(), &xs[u]);
            let after = c.graces.iter().filter(|g| g.grace.is_some_and(|g| g.after));
            end + after.map(|g| g.dx - g.left).fold(-0.2, f32::min) - 0.3
        };
        for (u, unit) in self.units.iter().enumerate() {
            let chords = &unit.eng.staves[row].chords;
            let mine = |c: &&Chord| (c.staff, c.voice) == who;
            // Below others where its stems are, too.
            let low = if who.0 == self.staves[row] { !goes_up(who.1) } else { who.0.staff > self.staves[row].staff };
            let under = low && !chords.iter().all(|c| mine(&c));
            for c in chords.iter().filter(mine).filter(|c| c.after == Some(Articulation::Caesura)) {
                // Through the top line, whatever is near: there is room for it.
                let x = end_of(c.loc(unit.measure)) - 1.4;
                let y = smufl::lines(unit.eng.staves[row].lines).0 + 1.0;
                out.push(Mark { row, x0: x, x1: x + 1.6, y, sign: Sign::Stop(Articulation::Caesura), id: None });
            }
            let mut put = |x0: f32, x1: f32, sign: Sign, gap: f32, under: bool| {
                let m = Mark { row, x0, x1, y: 0.0, sign, id: None };
                out.push(self.beside(m, xs, Around { slurs, ornaments: out }, gap, under));
            };
            for c in chords.iter().filter(mine).filter(|c| !c.heads.is_empty()) {
                let loc = c.loc(unit.measure);
                for (g, o) in c.graces.iter().filter_map(|g| Some((g, g.ornament?))) {
                    let glyph = smufl::ornament(o.kind);
                    // Clear of the stroke through its stem.
                    let struck = g.grace.is_some_and(|id| id.index == 0 && c.slashed[usize::from(id.after)]);
                    let width = music_bounds(glyph).max.x;
                    let x0 = self.x[u] + xs[u][g.col] + g.dx + g.heads[0].dx + (HEAD * g.scale - width) / 2.0;
                    put(x0, x0 + width, Sign::Ornament(Ornate { glyph: Some(glyph), above: None, below: None, line: false }), if struck { 0.8 } else { 0.3 }, under);
                }
                if let Some(a) = c.after.filter(|a| *a != Articulation::Caesura) {
                    let x = end_of(loc) - 0.5;
                    put(x, x + 0.6, Sign::Stop(a), 0.4, false);
                }
                let first = u == 0 && c.at.is_zero();
                let (o, from) = match c.ornament {
                    Some(o) => (o, loc),
                    None if first && self.score.trill_into(loc).is_some() => (Ornament { line: true, ..Ornament::new(OrnamentKind::Trill) }, loc),
                    None => continue,
                };
                let glyph = c.ornament.map(|o| smufl::ornament(o.kind));
                let sign = |above| o.alter(above).map(smufl::accidental);
                let mut ornate = Ornate { glyph, above: sign(true), below: sign(false), line: o.line };
                let width = glyph.map_or(0.0, |g| music_bounds(g).max.x);
                let middle = self.x[u] + xs[u][c.col] + c.heads[0].dx + HEAD / 2.0;
                let x0 = if glyph.is_some() { middle - width / 2.0 } else { self.x[0] + unit.eng.lead - 1.2 };
                let end = if o.line { end_of(self.score.held_to(from)) } else { x0 };
                ornate.line &= end >= x0 + width + WAVE_STEP;
                let x1 = if ornate.line { end } else { x0 + width };
                if ornate.line || glyph.is_some() {
                    // A tie on the same side runs between the note and the line.
                    let tied = ornate.line && c.up == under && c.heads.iter().any(|h| h.tie);
                    put(x0, x1, Sign::Ornament(ornate), if tied { 0.9 } else { 0.4 }, under);
                }
            }
        }
    }

    /// What a player is told of changing instruments: which to take, where the rests before it start,
    /// and its name where it is played. With each, whether it is that.
    fn instruments(&self, staff: StaffId, unit: &Unit) -> impl Iterator<Item = (String, bool)> + use<> {
        let part = &self.score.parts[staff.part];
        let here = unit.measure..unit.measure + unit.eng.span;
        let silent = |m: &usize| part.staves.iter().all(|s| s.measures[*m].is_silent());
        let mut out = vec![];
        let mut before = 0;
        for c in part.changes.iter().filter(|_| staff.staff == 0) {
            if here.contains(&c.measure) {
                out.push((c.instrument.name.clone(), true));
            }
            let rests = c.measure - (before..c.measure).rev().take_while(silent).count();
            if rests < c.measure && (rests > before || before == 0) && here.contains(&rests) {
                out.push((format!("to {}", c.instrument.name), false));
            }
            before = c.measure;
        }
        out.into_iter()
    }

    /// Chord symbols over the staff, all of a system on one line.
    fn chords(&self, row: usize, xs: &[Vec<f32>], around: Around, louds: &[Mark]) -> Vec<Mark> {
        let staff = self.staves[row];
        let mut out: Vec<Mark> = Vec::new();
        let mut line = -1.4f32;
        for (u, unit) in self.units.iter().enumerate() {
            let to_written = self.score.written_key(staff.part, unit.measure, self.concert).1;
            for (index, d) in self.score.staff_measure(staff, unit.measure).directions.iter().enumerate() {
                let DirectionKind::Chord(h) = &d.kind else { continue };
                let text = h.transpose(to_written).text();
                let x0 = self.x[u] + unit.eng.x_at(d.at, &xs[u]);
                let x1 = x0 + text_width(Face::Roman, &text, CHORD);
                let m = Mark { row, x0, x1, y: 0.0, sign: Sign::Chord(text), id: Some(DirectionId { staff, measure: unit.measure, index }.into()) };
                let mut roof = self.reach(row, (x0, x1), xs, around).0;
                if self.numbered && row == 0 {
                    roof = roof.min(self.over_numbers((self.unit_at(x0), self.unit_at(x1)), (x0, x1)));
                }
                line = louds.iter().filter(|o| o.overlaps(&m)).fold(line.min(roof - 0.8), |y, o| y.min(o.top() - 0.8));
                out.push(m);
            }
        }
        out.iter_mut().for_each(|m| m.y = line);
        out
    }

    /// Words over the staff, each above whatever it would touch.
    fn above(&self, row: usize, xs: &[Vec<f32>], around: Around, louds: &[Mark], out: &mut Vec<Mark>) {
        let staff = self.staves[row];
        let mut done = self.chords(row, xs, around, louds);
        for (u, unit) in self.units.iter().enumerate() {
            let at = |at| self.x[u] + unit.eng.x_at(at, &xs[u]);
            let mut all: Vec<(f32, String, Option<MarkId>)> = Vec::new();
            // What comes next is told as soon as the player is free.
            all.extend(self.instruments(staff, unit).map(|(t, now)| (if now { at(Frac::ZERO) } else { self.x[u] + 0.8 }, t, None)));
            // Whose notes a cue shows, over the first.
            if let Some(c) = self.score.cue_in(staff, unit.measure).filter(|_| unit.eng.staves[row].cue && !self.score.cue_goes_on(staff, unit.measure)) {
                let first = unit.eng.staves[row].chords.iter().find(|c| !c.heads.is_empty()).map_or(Frac::ZERO, |c| c.at);
                let mut text = self.score.parts[c.from.part].at(unit.measure).name.clone();
                if c.octaves != 0 {
                    text += &format!(" ({})", octave_name(c.octaves));
                }
                all.push((at(first), text, None));
            }
            for (index, d) in self.score.staff_measure(staff, unit.measure).directions.iter().enumerate() {
                if let DirectionKind::Technique(text) = &d.kind {
                    all.push((at(d.at), text.clone(), Some(DirectionId { staff, measure: unit.measure, index }.into())));
                }
            }
            for (x0, text, id) in all {
                let x1 = x0 + text_width(Face::Roman, &text, WORDS);
                let mut m = Mark { row, x0, x1, y: 0.0, sign: Sign::Words(Face::Roman, text), id };
                let mut roof = self.reach(row, (x0, x1), xs, around).0;
                if self.numbered && row == 0 {
                    roof = roof.min(self.over_numbers((self.unit_at(x0), self.unit_at(x1)), (x0, x1)));
                }
                for o in louds.iter().chain(&done).filter(|o| o.overlaps(&m)) {
                    roof = roof.min(o.top());
                }
                m.y = (roof - 0.8).min(-1.1);
                done.push(m);
            }
        }
        out.extend(done);
    }

    /// The words under a staff, below everything else, each verse of each voice on a line of its
    /// own. Returns how far down they reach.
    fn words(&self, row: usize, xs: &[Vec<f32>], bottom: f32, joins: &[Join], out: &mut Vec<Mark>) -> f32 {
        let staff = self.staves[row];
        let (first, last) = (&self.units[0], &self.units[self.units.len() - 1]);
        let ms = first.measure..last.measure + last.eng.span;
        let joins = joins.iter().filter(|j| j.staff == staff && j.from.0 < ms.end && j.to.0 >= ms.start);
        let joins: Vec<&Join> = joins.collect();
        // Every syllable by its line and moment.
        let mut placed: BTreeMap<(usize, u8), Ends> = BTreeMap::new();
        for j in &joins {
            placed.entry((j.voice, j.verse)).or_default();
        }
        for (u, unit) in self.units.iter().enumerate() {
            for c in unit.eng.of(staff) {
                let x = self.x[u] + xs[u][c.col];
                for w in &c.words {
                    placed.entry((c.voice, w.verse)).or_default().insert((unit.measure, c.at), (x + w.x0, x + w.x1));
                }
            }
        }
        let start = self.x[0] + first.eng.lead - 1.0;
        let edge = self.x[self.x.len() - 1] - 0.3;
        let dash = text_width(Face::Roman, "-", SUNG);
        let mut y = (bottom + 1.9).max(6.8);
        let mut end = bottom;
        for (&(voice, verse), syllables) in &placed {
            for (u, unit) in self.units.iter().enumerate() {
                for c in unit.eng.of(staff).filter(|c| c.voice == voice) {
                    let x = self.x[u] + xs[u][c.col];
                    for w in c.words.iter().filter(|w| w.verse == verse) {
                        let sign = Sign::Syllable(w.text.clone(), c.loc(unit.measure), verse);
                        out.push(Mark { row, x0: x + w.x0, x1: x + w.x1, y, sign, id: None });
                    }
                }
            }
            for j in joins.iter().filter(|j| (j.voice, j.verse) == (voice, verse)) {
                let begins = syllables.get(&j.from).map(|s| s.1);
                let x0 = begins.map_or(start, |x| x + 0.15);
                if j.line {
                    let x1 = if ms.contains(&j.to.0) { self.x_of(j.to, xs).map_or(edge, |x| x + HEAD) } else { edge };
                    if x1 - x0 > 0.8 {
                        out.push(Mark { row, x0, x1, y, sign: Sign::Rule, id: None });
                    }
                    continue;
                }
                let next = syllables.get(&j.to).filter(|_| j.to != j.from).map(|s| s.0);
                // With nothing after it yet, a hyphen stays close.
                let x1 = if j.to == j.from { x0 + dash + 0.3 } else { next.map_or(edge, |x| x - 0.15) };
                let room = x1 - x0;
                // At the start of a line only if the syllable is still some way off.
                if room < 0.35 || begins.is_none() && next.is_some() && room < 4.0 {
                    continue;
                }
                let n = 1 + (room / 12.0) as usize;
                for i in 0..n {
                    let x = x0 + room * (i as f32 + 0.5) / n as f32 - dash / 2.0;
                    out.push(Mark { row, x0: x, x1: x + dash, y, sign: Sign::Words(Face::Roman, "-".into()), id: None });
                }
            }
            end = y + 0.6;
            y += 2.5;
        }
        end
    }

    /// Dynamics, expression and hairpins on one side of the staff: under it, or over it if they are
    /// for the upper voices or it is sung. Those that meet share a baseline.
    fn loudness(&self, row: usize, xs: &[Vec<f32>], around: Around, pins: &[Pin], (over, sung): (bool, bool), out: &mut Vec<Mark>) {
        let staff = self.staves[row];
        let mine = |above: bool| over == (above || sung);
        // Only what is on the staff at all, as this is looked up for every dynamic.
        let ends: Vec<(usize, Frac)> = pins.iter().filter(|p| p.id.staff == staff && p.above).flat_map(|p| [p.from, self.score.after_barline(p.to)]).collect();
        // Things at a moment, with that moment, for hairpins to stop short of.
        let mut points: Vec<((usize, Frac), Mark)> = Vec::new();
        for (u, unit) in self.units.iter().enumerate() {
            let start = points.len();
            for c in unit.eng.of(staff) {
                let Some(g) = c.dynamic.filter(|_| mine(self.score.dynamic_is_above(c.loc(unit.measure), &ends))) else { continue };
                let b = music_bounds(g);
                let x0 = self.x[u] + xs[u][c.col] + HEAD / 2.0 - (b.max.x - b.min.x) / 2.0;
                let m = Mark { row, x0, x1: x0 + b.max.x - b.min.x, y: 0.0, sign: Sign::Dynamic(g), id: Some(MarkId::Dynamic(c.loc(unit.measure))) };
                points.push(((unit.measure, c.at), m));
            }
            for (index, d) in self.score.staff_measure(staff, unit.measure).directions.iter().enumerate().filter(|(_, d)| mine(d.above)) {
                let moment = (unit.measure, d.at);
                let id = MarkId::from(DirectionId { staff, measure: unit.measure, index });
                if let DirectionKind::Dynamic(d) = d.kind {
                    let g = smufl::dynamic(d);
                    let b = music_bounds(g);
                    let x0 = self.x[u] + unit.eng.x_at(moment.1, &xs[u]) + HEAD / 2.0 - (b.max.x - b.min.x) / 2.0;
                    points.push((moment, Mark { row, x0, x1: x0 + b.max.x - b.min.x, y: 0.0, sign: Sign::Dynamic(g), id: Some(id) }));
                }
                let DirectionKind::Expression(text) = &d.kind else { continue };
                let after = points[start..].iter().filter(|p| p.0 == moment).map(|p| p.1.x1 + GAP + 0.1);
                let x0 = after.fold(self.x[u] + unit.eng.x_at(d.at, &xs[u]), f32::max);
                let x1 = x0 + text_width(Face::Italic, text, WORDS);
                points.push((moment, Mark { row, x0, x1, y: 0.0, sign: Sign::Words(Face::Italic, text.clone()), id: Some(id) }));
            }
        }

        // Beside the stems that go up from the staff below to a beam under this one.
        for ((measure, _), m) in points.iter_mut().filter(|(_, m)| !over && matches!(m.sign, Sign::Dynamic(_))) {
            let Some(u) = self.unit_of(*measure) else { continue };
            let eng = &self.units[u].eng;
            let knees = eng.knees.iter().filter(|k| k.way.is_none() && k.rows().0 == row);
            let stems = knees.flat_map(|k| k.all(eng)).filter_map(|(_, c)| Some(self.x[u] + xs[u][c.col] + c.stem.as_ref().filter(|s| s.up)?.dx));
            for x in stems {
                let (left, right) = (m.x1 + 0.5 - x, x + 0.4 - m.x0);
                if left > 0.0 && right > 0.0 {
                    let by = if left < right + 0.5 { -left } else { right };
                    (m.x0, m.x1) = (m.x0 + by, m.x1 + by);
                }
            }
        }

        let (first, last) = (&self.units[0], &self.units[self.units.len() - 1]);
        let end = (last.measure + last.eng.span, Frac::ZERO);
        let mut items: Vec<Mark> = Vec::new();
        for p in pins.iter().filter(|p| mine(p.above) && p.is_in(staff, &(first.measure..end.0))) {
            // A barline is one moment, though it has a measure on either side.
            let same = |a: (usize, Frac), b: (usize, Frac)| a == b || (a.1 == self.score.measures[a.0].len() && b == (a.0 + 1, Frac::ZERO));
            let here = |to| points.iter().filter(move |q| same(to, q.0)).map(|q| &q.1);
            let (starts, ends) = (p.from.0 >= first.measure, p.to < end);
            let mut x0 = if starts {
                let x = self.x_of(p.from, xs).unwrap_or(self.x[0]);
                here(p.from).map(|m| m.x1 + GAP).fold(x, f32::max)
            } else {
                self.x[0] + first.eng.lead - 0.6
            };
            let edge = self.x[self.x.len() - 1] - 0.3;
            let x1 = if ends {
                let x = self.x_of(p.to, xs).unwrap_or(edge) - 0.5;
                // Short of the barline, even if the dynamic it leads to is beyond.
                let bar = self.unit_of(p.to.0).map_or(edge, |u| self.x[u + 1] - 0.4);
                here(p.to).map(|m| (m.x0 - GAP).min(bar)).reduce(f32::min).unwrap_or(x)
            } else {
                edge
            };
            // Too short to follow the words: keep its own time, and the words go underneath.
            if starts && x1 - x0 < 3.0 {
                let x = self.x_of(p.from, xs).unwrap_or(self.x[0]);
                x0 = here(p.from).filter(|m| !matches!(m.sign, Sign::Words(..))).map(|m| m.x1 + GAP).fold(x, f32::max);
            }
            let (narrow, wide) = (if starts { 0.0 } else { OPENING * 0.4 }, if ends { OPENING } else { OPENING * 0.75 });
            let sign = match p.shape {
                Hairpin::Crescendo => Sign::Hairpin(narrow, wide),
                Hairpin::Diminuendo => Sign::Hairpin(if starts { OPENING } else { OPENING * 0.75 }, if ends { 0.0 } else { OPENING * 0.4 }),
            };
            let (sign, least) = match &p.words {
                None => (sign, 1.2),
                Some(w) => {
                    let w = if starts { w.clone() } else { format!("({w})") };
                    let width = text_width(Face::Italic, &w, WORDS);
                    (Sign::Gradual(w), width)
                }
            };
            items.push(Mark { row, x0, x1: x1.max(x0 + least), y: 0.0, sign, id: Some(p.id.into()) });
        }
        items.extend(points.into_iter().map(|p| p.1));

        // Dynamics choose their line first, then hairpins, then words.
        let rank = |m: &Mark| match m.sign {
            Sign::Dynamic(_) => 0,
            Sign::Hairpin(..) | Sign::Gradual(_) => 1,
            _ => 2,
        };
        items.sort_by(|a, b| a.x0.total_cmp(&b.x0));
        let mut groups: Vec<(f32, Vec<Mark>)> = Vec::new();
        for m in items {
            match groups.last_mut() {
                Some((x1, g)) if m.x0 < *x1 + 1.2 => {
                    *x1 = x1.max(m.x1);
                    g.push(m);
                }
                _ => groups.push((m.x1, vec![m])),
            }
        }
        for (x1, mut g) in groups {
            let across = (g[0].x0 - 0.2, x1 + 0.2);
            let (mut roof, floor) = self.reach(row, across, xs, around);
            if over && self.numbered && row == 0 {
                roof = roof.min(self.over_numbers((self.unit_at(across.0), self.unit_at(across.1)), across));
            }
            let (base, step) = if over { ((roof - 0.9).min(-1.4), -2.3) } else { ((floor + 2.1).max(6.4), 2.3) };
            g.sort_by_key(rank);
            let mut done: Vec<Mark> = Vec::new();
            for mut m in g {
                m.y = base;
                while done.iter().any(|o| o.y == m.y && o.overlaps(&m)) {
                    m.y += step;
                }
                done.push(m);
            }
            out.extend(done);
        }
    }

    /// Slurs with an end on this system, or that go on right through it. Phrase marks come last, over
    /// the rest. Each is with the staff its notes are on, or the upper one if there are two.
    fn slurs(&self, row: usize, xs: &[Vec<f32>], arcs: &[Arc], out: &mut Marks) {
        for (u, unit) in self.units.iter().enumerate() {
            for c in &unit.eng.staves[row].chords {
                for (side, _) in c.grace_slurs.iter().enumerate().filter(|s| *s.1) {
                    out.slurs.extend(self.grace_slur(row, (u, c), side == 1, xs));
                }
            }
        }
        let first = self.units[0].measure;
        let last = &self.units[self.units.len() - 1];
        let end = last.measure + last.eng.span;
        let here = self.staves[row];
        let alone = self.staves.iter().filter(|s| s.part == here.part).count() == 1;
        let mine = |a: &&Arc| if alone { a.staff == here } else { a.staff.part == here.part };
        let arcs: Vec<&Arc> = arcs.iter().filter(mine).filter(|a| a.from.0 < end && a.to.0 >= first).collect();
        let mut voices: Vec<(StaffId, usize)> = arcs.iter().map(|a| (a.staff, a.voice)).collect();
        voices.sort_by_key(|v| (v.0.staff, v.1));
        voices.dedup();
        for (staff, voice) in voices {
            let find = |(measure, at): (usize, Frac)| {
                let u = self.unit_of(measure)?;
                self.units[u].eng.find(staff, voice, |c| c.at == at).map(|_| (u, at))
            };
            let drawn = out.slurs.len();
            for a in arcs.iter().filter(|a| (a.staff, a.voice) == (staff, voice)) {
                let ends = [a.from, a.to].map(|m| if (first..end).contains(&m.0) { find(m).map(Some) } else { Some(None) });
                let [Some(from), Some(to)] = ends else { continue };
                if !alone {
                    let notes = self.under(staff, voice, [from, to]);
                    let rows = || notes.iter().map(|n| n.1);
                    if rows().min() != Some(row) {
                        continue;
                    }
                    if rows().max() != Some(row) {
                        let whole = [from.is_some(), to.is_some()];
                        out.crossings.extend(self.crossing(&notes, None, whole, a.id, xs));
                        continue;
                    }
                }
                let inner = if a.phrase { &out.slurs[drawn..] } else { &[] };
                let s = self.slur(row, [(staff, voice); 2], [from, to], a.id, xs, inner);
                out.slurs.extend(s);
            }
        }
    }

    /// The notes of a voice from one moment to another, with their units and rows.
    fn under(&self, staff: StaffId, voice: usize, [from, to]: [Option<(usize, Frac)>; 2]) -> Vec<(usize, usize, &Chord)> {
        let last = self.units.len() - 1;
        let (a, b) = (from.unwrap_or((0, Frac::ZERO)), to.unwrap_or((last, self.units[last].eng.len)));
        let mut out: Vec<(usize, usize, &Chord)> = Vec::new();
        for u in a.0..=b.0 {
            let rows = self.units[u].eng.staves.iter().enumerate().filter(|(row, _)| self.staves[*row].part == staff.part);
            let all = rows.flat_map(|(row, s)| s.chords.iter().map(move |c| (u, row, c)));
            out.extend(all.filter(|(_, _, c)| (c.staff, c.voice) == (staff, voice) && !c.heads.is_empty() && (u, c.at) >= a && (u, c.at) <= b));
        }
        out.sort_by_key(|n| (n.0, n.2.at));
        out
    }

    /// A slur over notes on more than one staff, or what there is of it on this system.
    fn crossing(&self, notes: &[(usize, usize, &Chord)], usual: Option<bool>, whole: [bool; 2], id: SlurId, xs: &[Vec<f32>]) -> Option<Crossing> {
        let x = |u: usize, c: &Chord| self.x[u] + xs[u][c.col] + c.dx + HEAD * c.scale / 2.0;
        let (first, last) = (notes.first()?, notes.last()?);
        let (f, t) = (first.2, last.2.sides().last()?);
        // Over, unless all stems point up and leave the room under them free.
        let usual = usual.unwrap_or_else(|| !notes.iter().all(|n| n.2.up));
        let over = self.score.slur_shape(id).way.map_or(usual, |w| w == Way::Up);
        let edge = |c: &Chord| {
            // The stem to a beam between staves is longer than it says.
            let head = |h: Option<&measure::Head>| h.map_or(2.0, |h| h.pos as f32 / 2.0);
            match (c.knee && c.up == over, over) {
                (true, true) => head(c.heads.first()) - 0.9,
                (true, false) => head(c.heads.last()) + 0.9,
                (_, true) => c.top() - 0.4,
                (_, false) => c.bottom() + 0.4,
            }
        };
        let beside = |c: &Chord| if c.knee && c.up == over { if over { -HEAD * 0.4 } else { HEAD * 0.4 } } else { 0.0 };
        let start = if whole[0] { x(first.0, f) + beside(f) } else { self.x[0] + self.units[0].eng.lead - 1.5 };
        let end = if whole[1] { x(last.0, t) + beside(t) } else { self.x[self.x.len() - 1] - 0.4 };
        let ends = [pt(start, edge(f)), pt(end, edge(t))];
        let places = notes.iter().map(|(u, row, c)| (*row, pt(x(*u, c), edge(c))));
        let under = places.filter(|(_, p)| p.x > start && p.x < end).collect();
        Some(Crossing { rows: [first.1, last.1], id, bend: self.score.slur_shape(id).bends.of(self.part), ends, whole, over, under })
    }

    /// Slurs from this staff to another voice, or what there is of them on this system.
    fn leaps(&self, row: usize, xs: &[Vec<f32>], leaps: &[(Loc, Loc)], out: &mut Marks) {
        let first = self.units[0].measure;
        let last = &self.units[self.units.len() - 1];
        let here = first..last.measure + last.eng.span;
        for (from, to) in leaps.iter().filter(|(a, b)| a.measure < here.end && b.measure >= here.start) {
            if from.staff.part != self.staves[row].part {
                continue;
            }
            let id = SlurId::Leap(*from, *to);
            // The unit and row of a note, or none if it is on another system.
            let find = |l: &Loc| {
                if !here.contains(&l.measure) {
                    return Some(None);
                }
                let u = self.unit_of(l.measure)?;
                let (row, c) = self.units[u].eng.find(l.staff, l.voice, |c| c.at == l.at)?;
                Some(Some((u, row, c)))
            };
            let (Some(a), Some(b)) = (find(from), find(to)) else { continue };
            let who = |l: &Loc| (l.staff, l.voice);
            let own = self.staves[row] == from.staff;
            match (a, b) {
                (Some(f), Some(t)) if f.1 == t.1 && from.staff == to.staff => {
                    if f.1 == row {
                        out.slurs.extend(self.slur(row, [who(from), who(to)], [Some((f.0, from.at)), Some((t.0, to.at))], id, xs, &[]));
                    }
                }
                (Some(f), Some(t)) if f.1 == row => {
                    let ends = [Some((f.0, from.at)), Some((t.0, to.at))];
                    let mut notes = self.under(from.staff, from.voice, ends);
                    notes.extend(self.under(to.staff, to.voice, ends));
                    // From the one note to the other, over whatever is between.
                    let (Some(i), Some(j)) = (notes.iter().position(|n| std::ptr::eq(n.2, f.2)), notes.iter().position(|n| std::ptr::eq(n.2, t.2))) else { continue };
                    let (f, t) = (notes[i], notes[j]);
                    notes.retain(|n| !std::ptr::eq(n.2, f.2) && !std::ptr::eq(n.2, t.2));
                    let ups = f.2.up && t.2.up;
                    notes.insert(0, f);
                    notes.push(t);
                    out.crossings.extend(self.crossing(&notes, Some(!ups), [true; 2], id, xs));
                }
                (Some(f), None) if f.1 == row => out.slurs.extend(self.slur(row, [who(from); 2], [Some((f.0, from.at)), None], id, xs, &[])),
                (None, Some(t)) if t.1 == row => out.slurs.extend(self.slur(row, [who(to); 2], [None, Some((t.0, to.at))], id, xs, &[])),
                (None, None) if own => out.slurs.extend(self.slur(row, [who(from); 2], [None; 2], id, xs, &[])),
                _ => {}
            }
        }
    }

    /// A slur between a note and the farthest of its graces on one side, on the side of the heads.
    fn grace_slur(&self, row: usize, (u, c): (usize, &Chord), after: bool, xs: &[Vec<f32>]) -> Option<Slur> {
        let mut graces = c.graces.iter().filter(|g| g.grace.is_some_and(|g| g.after == after));
        let g = if after { graces.next_back() } else { graces.next() }?;
        let over = !g.up;
        let sign = if over { -1.0 } else { 1.0 };
        let head = |c: &Chord| if over { c.heads.first() } else { c.heads.last() }.map(|h| h.pos as f32 / 2.0);
        let x = |c: &Chord| self.x[u] + xs[u][c.col] + c.dx;
        let small = pt(x(g) + HEAD * g.scale / 2.0, head(g)? + sign * 0.65);
        // Beside the stem of the note, where it is in the way, rather than beyond the head.
        let note = c.sides().last().filter(|_| after).unwrap_or(c);
        let blocked = note.stem.is_some() && note.up == over;
        let along = if !blocked { HEAD / 2.0 } else if after == over { HEAD + 0.2 } else { -0.2 };
        let along = if blocked && after { HEAD * 0.75 } else { along };
        let large = pt(x(note) + along, head(note)? + sign * if blocked { 0.6 } else { 0.8 });
        let (start, end) = if after { (large, small) } else { (small, large) };
        let w = end.x - start.x;
        if !after && (end.y - start.y).abs() > w * 1.3 {
            // Too steep for an arch: leave or arrive level with the outer head.
            let drop = (end.y - start.y) * sign > 0.0;
            let curve = if drop {
                let end = pt(x(note) - 0.25, head(note)? + sign * 0.2);
                let d = end.y - start.y;
                [start, pt(start.x, start.y + d * 0.5), pt(start.x + (end.x - start.x) * 0.4, end.y), end]
            } else {
                let end = pt(x(note) - if blocked { 0.2 } else { -0.3 }, end.y);
                let d = end.y - start.y;
                [start, pt(start.x + (end.x - start.x) * 0.6, start.y + sign * 0.3), pt(end.x, start.y + d * 0.4), end]
            };
            return Some(Slur { row, curve, id: None, ends: [true; 2] });
        }
        let h = sign * (0.5 + w * 0.08).min(2.5);
        Some(Slur { row, curve: [start, pt(start.x + w * 0.25, start.y + h), pt(end.x - w * 0.25, end.y + h), end], id: None, ends: [true; 2] })
    }

    fn slur(
        &self,
        row: usize,
        voices: [(StaffId, usize); 2],
        [from, to]: [Option<(usize, Frac)>; 2],
        id: SlurId,
        xs: &[Vec<f32>],
        inner: &[Slur],
    ) -> Option<Slur> {
        let end = self.units.len() - 1;
        let (a, b) = (from.unwrap_or((0, Frac::ZERO)), to.unwrap_or((end, self.units[end].eng.len)));
        let who = |c: &Chord| (c.staff, c.voice);
        let mut under: Vec<(f32, &Chord)> = Vec::new();
        // The chords at both ends.
        let (mut f, mut l) = (None, None);
        let mut small: Vec<(f32, &Chord)> = Vec::new();
        for u in a.0..=b.0 {
            for c in &self.units[u].eng.staves[row].chords {
                if (u, c.at) >= a && (u, c.at) <= b && voices.contains(&who(c)) && !c.heads.is_empty() {
                    let place = |c: &'_ Chord| self.x[u] + xs[u][c.col] + c.dx + HEAD * c.scale / 2.0;
                    if who(c) == voices[0] && (from.is_none() || (u, c.at) == a) {
                        f = f.or(c.sides().next().map(|c| (place(c), c)));
                    }
                    if who(c) == voices[1] && (to.is_none() || (u, c.at) == b) {
                        l = c.sides().last().map(|c| (place(c), c)).or(l);
                    }
                    under.extend(c.sides().map(|c| (place(c), c)));
                    small.extend(c.graces.iter().map(|c| (place(c), c)));
                }
            }
        }
        let (f, l) = (f?, l?);
        let both = self.units[a.0].eng.staves[row].chords.iter().any(|c| c.staff == self.staves[row] && who(c) != voices[0]);
        let over = if let Some(w) = self.score.slur_shape(id).way { w == Way::Up } else if both { voices.into_iter().any(|v| goes_up(v.1)) } else { under.iter().any(|(_, c)| !c.up) };
        let edge = |c: &Chord| if over { c.top() - 0.4 } else { c.bottom() + 0.4 };
        let sign = if over { -1.0 } else { 1.0 };
        let start = if from.is_some() { pt(f.0, edge(f.1)) } else { pt(self.x[0] + self.units[0].eng.lead - 1.5, edge(f.1)) };
        let end = if to.is_some() { pt(l.0, edge(l.1)) } else { pt(self.x[self.x.len() - 1] - 0.4, edge(l.1)) };
        // Beyond the ends of slurs beneath it, where they share a note.
        let clear = |p: Pt| {
            let ends = inner.iter().flat_map(|s| [s.curve[0], s.curve[3]]).filter(|q| (q.x - p.x).abs() < 0.5);
            ends.fold(p, |p, q| if (q.y - p.y).abs() < 1.0 { pt(p.x, q.y + sign * 0.9) } else { p })
        };
        let (start, end) = (clear(start), clear(end));
        let arches: Vec<Pt> = inner.iter().flat_map(|s| (0..=8).map(|i| bezier(&s.curve, i as f32 / 8.0))).collect();
        // Raise the arch until it clears every note beneath it.
        let curve = arch(start, end, over, |p, w| {
            let hits = under.iter().chain(&small).any(|(x, c)| {
                let t = ((x - start.x) / w).clamp(0.0, 1.0);
                t > 0.02 && t < 0.98 && (bezier(p, t).y - edge(c)) * sign < 0.0
            });
            hits || arches.iter().filter(|q| q.x > start.x + 0.5 && q.x < end.x - 0.5).any(|q| {
                (bezier(p, (q.x - start.x) / w).y - q.y) * sign < 0.6
            })
        });
        Some(Slur { row, curve, id: Some(id), ends: [from.is_some(), to.is_some()] })
    }
}

/// How far above the top staff a measure's number stands.
pub fn number_height(unit: &Unit, first: bool) -> f32 {
    if first {
        return 2.6;
    }
    let notes = unit.eng.staves[0].chords.iter().flat_map(Chord::all).filter(|c| c.col == 0).map(Chord::top);
    notes.fold(-0.4, f32::min).abs() + 0.4
}

/// A point on a cubic curve.
pub fn bezier(p: &[Pt; 4], t: f32) -> Pt {
    let u = 1.0 - t;
    let k = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
    pt(
        p.iter().zip(k).map(|(p, k)| p.x * k).sum(),
        p.iter().zip(k).map(|(p, k)| p.y * k).sum(),
    )
}
