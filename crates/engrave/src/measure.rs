//! Engraves one measure across all visible staves.
//!
//! Horizontal places are kept as (column, offset) pairs, where a column is an instant at which
//! something starts on any staff. Only the gaps between columns depend on justification, so an
//! engraved measure can be reused at any width.

use crate::font::{Face, music_bounds, text_width};
use crate::smufl::{self, HEAD};
use score::*;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

/// Space between a barline or change of key and the first note.
const LEAD_PAD: f32 = 1.1;
const PAD: f32 = 0.45;

pub struct Head {
    /// Half spaces below the top line.
    pub pos: i32,
    pub dx: f32,
    pub glyph: char,
    pub pitch: Pitch,
    pub tie: bool,
}

/// The wavy line beside a chord that is spread.
pub struct Spread {
    pub down: bool,
    /// Its middle.
    pub dx: f32,
    pub top: f32,
    pub bottom: f32,
}

pub struct Stem {
    pub dx: f32,
    pub base: f32,
    pub tip: f32,
    pub up: bool,
}

/// Holds no measure number: engraved measures are reused after others are inserted before them.
pub struct Chord {
    pub col: usize,
    /// The staff it belongs to, which may not be the one it is on.
    pub staff: StaffId,
    pub voice: usize,
    /// Which event of its voice it is.
    pub index: usize,
    pub at: Frac,
    pub dur: Dur,
    /// What was chosen by hand.
    pub set: ByHand,
    pub heads: Vec<Head>,
    pub accidentals: Vec<(char, f32, i32)>,
    /// Offset and height of each augmentation dot.
    pub dots: Vec<(f32, f32)>,
    pub ledgers: Vec<(f32, f32, f32)>,
    pub stem: Option<Stem>,
    pub flag: Option<char>,
    /// Its stem goes to a beam between staves, and is only as long as that once they have their places.
    pub knee: bool,
    /// The sign, how far it is moved aside, and its height.
    pub rest: Option<(char, f32, f32)>,
    pub marks: Vec<(char, f32, f32)>,
    pub dynamic: Option<char>,
    /// Strokes through the stem, or between this chord and `other`.
    pub tremolo: u8,
    /// The second chord of a two-note tremolo, half way through the first one's time.
    pub other: Option<Box<Chord>>,
    /// Which way stems point, or would.
    pub up: bool,
    /// That, if it doesn't depend on the notes.
    settled: Option<bool>,
    pub left: f32,
    pub right: f32,
    /// The ornament over the note, with the alterations it shows as written.
    pub ornament: Option<Ornament>,
    pub arpeggio: Option<Spread>,
    /// A line leads to the next note.
    pub gliss: bool,
    /// The sign after it, if any: a breath or a caesura.
    pub after: Option<Articulation>,
    pub words: Vec<Words>,
    /// Set when this is a grace, and then its size and how far it stands from its column, which
    /// is that of its note or, when it comes after, of whatever comes next.
    pub grace: Option<GraceId>,
    pub scale: f32,
    pub dx: f32,
    pub graces: Vec<Chord>,
    /// Beams over `graces`.
    pub grace_beams: Vec<Beam>,
    /// Which of the graces before and after have a stroke, and which a slur.
    pub slashed: [bool; 2],
    pub grace_slurs: [bool; 2],
}

/// A syllable, placed from the column of its note.
pub struct Words {
    pub verse: u8,
    pub text: String,
    pub x0: f32,
    pub x1: f32,
    pub follow: Follow,
}

/// The size of lyrics.
pub const SUNG: f32 = 2.2;
/// The size of chord symbols.
pub const CHORD: f32 = 2.8;
/// The least room between two words, and between syllables with a hyphen.
const SPACE: f32 = 0.6;
const HYPHEN: f32 = 1.2;

fn words(s: &Syllable) -> Words {
    let w = text_width(Face::Roman, &s.text, SUNG);
    // Under the middle of a note, or starting with it if held for longer.
    let x0 = if s.follow == Follow::Line { 0.0 } else { (HEAD - w) / 2.0 };
    Words { verse: s.verse, text: s.text.clone(), x0, x1: x0 + w, follow: s.follow }
}

/// Room along a stem taken by flags or beams.
fn flag_room(dur: Dur) -> f32 {
    match dur.base.flags() {
        0 => 0.0,
        n => n as f32 * smufl::BEAM_STEP,
    }
}

impl Chord {
    /// This chord and, in a two-note tremolo, the other.
    pub fn sides(&self) -> impl Iterator<Item = &Chord> {
        std::iter::once(self).chain(self.other.as_deref())
    }
    /// Those, and its graces.
    pub fn all(&self) -> impl Iterator<Item = &Chord> {
        self.sides().chain(&self.graces)
    }
    /// Makes this small, its stem no longer than it needs.
    fn shrink(&mut self, k: f32) {
        self.scale = k;
        self.heads.iter_mut().for_each(|h| h.dx *= k);
        self.accidentals.iter_mut().for_each(|a| a.1 *= k);
        self.dots.iter_mut().for_each(|d| d.0 *= k);
        self.marks.iter_mut().for_each(|m| m.1 *= k);
        self.ledgers.iter_mut().for_each(|l| (l.0, l.1) = (l.0 * k, l.1 * k));
        (self.left, self.right) = (self.left * k, self.right * k);
        let far = if self.up { self.heads.first() } else { self.heads.last() }.map_or(4, |h| h.pos) as f32 / 2.0;
        let near = if self.up { self.heads.last() } else { self.heads.first() }.map_or(4, |h| h.pos) as f32 / 2.0;
        let extra = self.dur.base.flags().saturating_sub(2) as f32 * 0.75;
        if let Some(s) = &mut self.stem {
            let out = if s.up { -1.0 } else { 1.0 };
            *s = Stem { dx: s.dx * k, base: near + (s.base - near) * k, tip: far + out * (3.5 + extra) * k, up: s.up };
        }
        if let (Some(f), Some(s)) = (self.flag, &self.stem) {
            self.right = self.right.max(s.dx + music_bounds(f).max.x * k * 0.8);
        }
    }
    /// Shortest stem, from the head nearest its tip, that has room for tremolo strokes.
    fn stem_for_strokes(&self) -> f32 {
        match self.tremolo {
            0 => 0.0,
            n if self.other.is_some() => 3.5 + (n as f32 - 3.0).max(0.0) * smufl::BEAM_STEP,
            n => 0.9 + n as f32 * smufl::BEAM_STEP + flag_room(self.dur),
        }
    }
    /// Centre and height of the strokes on a single chord.
    pub fn strokes(&self) -> Option<(f32, f32, f32)> {
        if self.tremolo == 0 || self.other.is_some() {
            return None;
        }
        let height = music_bounds(smufl::strokes(self.tremolo)).max.y * 2.0;
        let far = if self.up { self.heads.first() } else { self.heads.last() }?.pos as f32 / 2.0;
        let sign = if self.up { -1.0 } else { 1.0 };
        Some(match &self.stem {
            Some(s) => (s.dx, (far + sign * 0.5 + s.tip - sign * flag_room(self.dur)) / 2.0, height),
            None => (HEAD * 0.7, far + sign * (0.85 + height / 2.0), height),
        })
    }
    pub fn loc(&self, measure: usize) -> Loc {
        Loc { staff: self.staff, measure, voice: self.voice, at: self.at }
    }
    pub fn top(&self) -> f32 {
        let mut y = f32::MAX;
        self.heads.iter().for_each(|h| y = y.min(h.pos as f32 / 2.0 - 0.5 * self.scale));
        self.stem.iter().for_each(|s| y = y.min(s.tip));
        self.marks.iter().for_each(|m| y = y.min(m.2 + music_bounds(m.0).min.y * self.scale));
        self.rest.iter().for_each(|r| y = y.min(r.2 + music_bounds(r.0).min.y));
        self.strokes().iter().for_each(|s| y = y.min(s.1 - s.2 / 2.0));
        y
    }
    pub fn bottom(&self) -> f32 {
        let mut y = f32::MIN;
        self.heads.iter().for_each(|h| y = y.max(h.pos as f32 / 2.0 + 0.5 * self.scale));
        self.stem.iter().for_each(|s| y = y.max(s.tip));
        self.marks.iter().for_each(|m| y = y.max(m.2 + music_bounds(m.0).max.y * self.scale));
        self.rest.iter().for_each(|r| y = y.max(r.2 + music_bounds(r.0).max.y));
        self.strokes().iter().for_each(|s| y = y.max(s.1 + s.2 / 2.0));
        y
    }
}

pub struct Beam {
    /// Chord indices, in time order.
    pub chords: Vec<usize>,
    pub up: bool,
    /// Outer edge of the main beam at the first and last stem.
    pub y: (f32, f32),
    /// For each level past the first stem edge: runs of chord places within `chords`. A run of
    /// one is a stub pointing right (`true`) or left.
    pub runs: Vec<(usize, Range<usize>, bool)>,
}

/// A beam over notes on more than one staff. Its place waits until the staves have theirs.
#[derive(Clone)]
pub struct Knee {
    /// Row and place on it of each chord, in time order.
    pub chords: Vec<(usize, usize)>,
    pub runs: Vec<BeamRun>,
    /// Which way all stems point, if not toward each other.
    pub way: Option<Way>,
    /// The number of a tuplet with this beam.
    pub number: Option<u8>,
}

/// The shortest stem to a beam between staves.
const KNEE_STEM: f32 = 2.6;

impl Knee {
    /// How thick the whole beam is.
    pub fn thickness(&self) -> f32 {
        self.runs.iter().map(|r| r.0).max().unwrap_or(0) as f32 * smufl::BEAM_STEP + smufl::BEAM
    }
    pub fn rows(&self) -> (usize, usize) {
        let rows = || self.chords.iter().map(|c| c.0);
        (rows().min().unwrap_or(0), rows().max().unwrap_or(0))
    }
    /// Whether further beams are under the first one.
    pub fn hangs(&self) -> bool {
        self.way != Some(Way::Down)
    }
    pub fn all<'a>(&'a self, eng: &'a MeasureEng) -> impl Iterator<Item = (usize, &'a Chord)> + Clone {
        self.chords.iter().map(|(row, i)| (*row, &eng.staves[*row].chords[*i]))
    }
    /// How low the first beam can be over a note under it, or how high under one over it, from the
    /// top line of its staff.
    fn reach(&self, c: &Chord) -> f32 {
        let head = |h: Option<&Head>| h.map_or(2.0, |h| h.pos as f32 / 2.0);
        if c.up {
            head(c.heads.first()) - KNEE_STEM - self.thickness()
        } else {
            head(c.heads.last()) + KNEE_STEM + if self.hangs() { 0.0 } else { self.thickness() }
        }
    }
    /// For a beam between staves, how far it needs them to be apart.
    pub fn distance(&self, eng: &MeasureEng) -> Option<f32> {
        let (over, under) = self.between(eng)?;
        Some(over - under)
    }
    /// How far down the upper notes push it, from their staff, and how far up the lower ones do.
    pub fn between(&self, eng: &MeasureEng) -> Option<(f32, f32)> {
        if self.way.is_some() {
            return None;
        }
        let reach = |up: bool| self.all(eng).filter(move |(_, c)| c.up == up).map(|(_, c)| self.reach(c));
        Some((reach(false).reduce(f32::max)?, reach(true).reduce(f32::min)?))
    }
    /// The first beam's edge farthest from the others at both ends, given where the stems of its
    /// chords and its rows are.
    pub fn ends(&self, eng: &MeasureEng, x: &[f32], y: impl Fn(usize) -> f32) -> (f32, f32) {
        let (x0, x1) = (x[0], x[x.len() - 1]);
        let t = |x: f32| (x - x0) / (x1 - x0).max(0.01);
        // How low it may be at the first stem, and how high.
        let limits = |slope: f32| {
            let mut out = (f32::MIN, f32::MAX);
            for ((row, c), x) in self.all(eng).zip(x) {
                let at = y(row) + self.reach(c) - slope * t(*x);
                if c.up { out.1 = out.1.min(at) } else { out.0 = out.0.max(at) }
            }
            out
        };
        let middle = |(row, c): (usize, &Chord)| {
            let ends = [c.heads.first(), c.heads.last()].map(|h| h.map_or(4, |h| h.pos));
            y(row) + (ends[0] + ends[1]) as f32 / 4.0
        };
        let climb = self.all(eng).last().map_or(0.0, middle) - self.all(eng).next().map_or(0.0, middle);
        let most = ((x1 - x0) * 0.15).min(1.5);
        let slope = (climb * 0.2).clamp(-most, most);
        let fits = |s: &f32| { let l = limits(*s); l.0 <= l.1 };
        let slope = [slope, slope / 2.0].into_iter().find(fits).unwrap_or(0.0);
        let first = match (limits(slope), self.way) {
            ((over, _), Some(Way::Down)) => over,
            ((_, under), Some(Way::Up)) => under,
            // Nearer the upper notes, as dynamics go below it.
            ((over, under), None) => ((over + under) / 2.0).min(over + 1.0),
        };
        (first, first + slope)
    }
}

pub struct TupletMark {
    /// Its notes on this staff.
    pub chords: Vec<usize>,
    /// The columns of its first and last notes, wherever they are.
    pub cols: (usize, usize),
    pub number: u8,
    pub y: f32,
    pub above: bool,
    pub bracket: bool,
}

/// A fixed symbol before or after the music: clef, key or time signature.
pub struct Fixed {
    pub glyph: char,
    pub x: f32,
    pub y: f32,
    pub scale: f32,
}

/// A clef among the notes, `dx` from its column.
pub struct SmallClef {
    pub at: Frac,
    pub col: usize,
    pub glyph: char,
    pub dx: f32,
    pub y: f32,
}

/// How much smaller a clef is where it changes.
pub const CLEF_CHANGE: f32 = 0.75;

#[derive(Default)]
pub struct StaffEng {
    pub chords: Vec<Chord>,
    pub beams: Vec<Beam>,
    pub tuplets: Vec<TupletMark>,
    pub lead: Vec<Fixed>,
    /// A clef change for the next measure; `x` is measured back from the barline.
    pub tail: Vec<Fixed>,
    /// Clef changes among the notes.
    pub clefs: Vec<SmallClef>,
    /// Lines the staff has.
    pub lines: u8,
    /// The part isn't divided here, so that this staff of it isn't there.
    pub absent: bool,
    /// Silent: centre a whole rest.
    pub full_rest: bool,
    /// There is a sign to play again what was before, in place of the rest.
    pub again: bool,
    /// The rests to centre instead in a measure that is short, such as a pickup.
    pub short_rests: Vec<Dur>,
    /// The notes are a cue, and where that leaves room for the rest.
    pub cue: bool,
    pub rest_y: Option<f32>,
    /// Pitches tied in from the previous measure, drawn when this measure starts a system.
    pub tied_in: Vec<(i32, bool)>,
    /// Hairpins within the measure: start, end, and the room they need between.
    hairpins: Vec<(Frac, Frac, f32)>,
    pub top: f32,
    pub bottom: f32,
}

impl StaffEng {
    fn new(lines: u8) -> StaffEng {
        let (top, bottom) = smufl::barline(lines);
        StaffEng { lines, top, bottom, ..Default::default() }
    }
    fn absent(lines: u8) -> StaffEng {
        StaffEng { absent: true, ..StaffEng::new(lines) }
    }
}

#[derive(Clone)]
pub struct Column {
    pub at: Frac,
    /// Distance to the next column, or the end: at least `rod`, ideally `ideal`.
    pub rod: f32,
    pub ideal: f32,
}

pub struct MeasureEng {
    pub staves: Vec<Rc<StaffEng>>,
    /// Beams from staff to staff.
    pub knees: Vec<Knee>,
    pub cols: Vec<Column>,
    /// Distance from the barline to the first column.
    pub lead: f32,
    pub tail: f32,
    pub len: Frac,
    /// How many measures this stands for: more than one is a multi-measure rest.
    pub span: usize,
    /// Distance from the barline to a repeat sign that starts here. At zero it takes the
    /// barline's place.
    pub repeat: Option<f32>,
}

impl MeasureEng {
    /// The same measure with only some of its staves.
    pub fn only(&self, rows: &[usize]) -> MeasureEng {
        let staves = rows.iter().map(|r| self.staves[*r].clone()).collect();
        let row = |r: usize| rows.iter().position(|x| *x == r);
        let knees = self.knees.iter().filter_map(|k| {
            let chords = k.chords.iter().map(|(r, i)| Some((row(*r)?, *i))).collect::<Option<_>>()?;
            Some(Knee { chords, ..k.clone() })
        });
        MeasureEng { staves, knees: knees.collect(), cols: self.cols.clone(), ..*self }
    }
    /// A chord by the voice it belongs to and its row, on whichever staff of the instrument it is.
    pub fn find(&self, staff: StaffId, voice: usize, is: impl Fn(&Chord) -> bool) -> Option<(usize, &Chord)> {
        let mine = move |c: &&Chord| (c.staff, c.voice) == (staff, voice) && is(c);
        self.staves.iter().enumerate().find_map(|(row, s)| Some((row, s.chords.iter().find(&mine)?)))
    }
    /// Everything that belongs to a staff, on whichever it is.
    pub fn of(&self, staff: StaffId) -> impl Iterator<Item = &Chord> {
        self.staves.iter().flat_map(|s| &s.chords).filter(move |c| c.staff == staff)
    }
    pub fn width(&self, stretch: f32) -> f32 {
        self.lead + self.tail + self.cols.iter().map(|c| c.rod.max(c.ideal * stretch)).sum::<f32>()
    }
    /// Column places from the barline, plus the end of the last.
    pub fn xs(&self, stretch: f32) -> Vec<f32> {
        let mut x = self.lead;
        let mut out = vec![x];
        for c in &self.cols {
            x += c.rod.max(c.ideal * stretch);
            out.push(x);
        }
        out
    }
    /// Where an instant falls, interpolating between columns.
    pub fn x_at(&self, at: Frac, xs: &[f32]) -> f32 {
        let i = self.cols.iter().rposition(|c| c.at <= at).unwrap_or(0);
        let start = self.cols.get(i).map_or(Frac::ZERO, |c| c.at);
        let end = self.cols.get(i + 1).map_or(self.len, |c| c.at);
        let t = (at - start).to_f32() / (end - start).to_f32().max(1e-6);
        xs[i] + (xs[i + 1] - xs[i]) * t.clamp(0.0, 1.0)
    }
}

/// Ideal space after a note, by the shortest value sounding.
fn space_for(len: f32) -> f32 {
    3.3 * (len * 4.0).powf(0.58)
}

#[derive(Clone, Copy)]
struct Reading<'a> {
    of: &'a Instrument,
    clef: Clef,
    key: Key,
    to_written: Interval,
    /// How many octaves lower than they are read for the staff notes stand, under an octave line.
    octaves: i8,
}

fn reading(s: &Score, id: StaffId, m: usize, concert: bool) -> Reading<'_> {
    let (key, to_written) = s.written_key(id.part, m, concert);
    Reading { of: s.parts[id.part].at(m), clef: s.clef_at(id, m), key, to_written, octaves: 0 }
}

pub fn engrave(s: &Score, staves: &[StaffId], concert: bool, m: usize, header: bool) -> MeasureEng {
    let info = &s.measures[m];
    let mut out: Vec<StaffEng> = Vec::with_capacity(staves.len());
    for &id in staves {
        if !s.is_there(id, m) {
            out.push(StaffEng::absent(s.parts[id.part].at(m).lines));
            continue;
        }
        // Cues are for a part by itself.
        let cue = s.cue_in(id, m).filter(|_| staves.iter().all(|s| s.part == id.part) && !s.has_guests(id, m));
        out.push(engrave_staff(s, id, concert, m, cue));
    }
    let (mut lead, repeat) = lead_in(s, staves, concert, m, header, &mut out);
    let tail = tail(s, staves, m, &mut out);

    // Columns: every instant where something starts.
    let half = |c: &Chord| c.at + c.dur.len() / Frac::new(2, 1);
    let mut ats: Vec<Frac> = out.iter().flat_map(|e| e.chords.iter().map(|c| c.at)).collect();
    ats.extend(out.iter().flat_map(|e| &e.chords).filter(|c| c.other.is_some()).map(half));
    ats.extend(out.iter().flat_map(|e| &e.clefs).map(|c| c.at));
    ats.push(Frac::ZERO);
    ats.sort();
    ats.dedup();
    for e in &mut out {
        for c in &mut e.clefs {
            c.col = ats.binary_search(&c.at).unwrap_or(0);
        }
        for c in &mut e.chords {
            c.col = ats.binary_search(&c.at).unwrap_or(0);
            let col = ats.binary_search(&half(c)).unwrap_or(0);
            c.other.iter_mut().for_each(|o| o.col = col);
            let next = ats.binary_search(&(c.at + c.dur.len())).unwrap_or(ats.len());
            for g in &mut c.graces {
                g.col = if g.grace.is_some_and(|g| g.after) { next } else { c.col };
            }
        }
    }
    let knees = join(s, staves, m, &mut out);
    let n = ats.len();
    let silent = out.iter().all(|e| e.chords.is_empty());
    let mut shortest = vec![info.len().to_f32(); n];
    for c in out.iter().flat_map(|e| &e.chords) {
        let end = c.at + c.dur.len();
        let len = if c.other.is_some() { half(c) - c.at } else { c.dur.len() };
        for i in c.col..n {
            if ats[i] >= end {
                break;
            }
            shortest[i] = shortest[i].min(len.to_f32());
        }
    }
    let mut cols: Vec<Column> = (0..n)
        .map(|i| {
            let next = ats.get(i + 1).copied().unwrap_or(info.len());
            let delta = (next - ats[i]).to_f32();
            let ideal = if silent { 7.0 } else { space_for(shortest[i]) * delta / shortest[i] };
            Column { at: ats[i], rod: 0.6, ideal }
        })
        .collect();

    // Rods: nothing on a staff may touch its neighbour. Places are as at natural width, which
    // stays valid because justification only ever widens gaps.
    let left_at = |e: &StaffEng, col: usize| {
        let here = e.chords.iter().flat_map(Chord::all).filter(|c| c.col == col);
        let clefs = e.clefs.iter().filter(|c| c.col == col).map(|c| -c.dx);
        here.map(|c| c.left - c.dx).chain(clefs).reduce(f32::max)
    };
    let first_left = out.iter().filter_map(|e| left_at(e, 0));
    lead += first_left.fold(0.0, f32::max);
    let sung = |e: &StaffEng, col: usize| -> Vec<((usize, u8), (f32, f32))> {
        let here = e.chords.iter().filter(|c| c.col == col);
        let place = |c: &Chord, w: &Words| {
            let gap = if w.follow == Follow::Hyphen { HYPHEN } else { SPACE };
            ((c.voice, w.verse), (w.x0, w.x1 + gap))
        };
        here.flat_map(|c| c.words.iter().map(move |w| place(c, w))).collect()
    };
    lead = out.iter().flat_map(|e| sung(e, 0)).fold(lead, |lead, (_, (x0, _))| lead.max(SPACE / 2.0 - x0));
    // How far each line of words reaches.
    let mut lines: Vec<HashMap<(usize, u8), f32>> = vec![HashMap::new(); out.len()];
    let mut edge = vec![f32::MIN; out.len()];
    let mut x = 0.0;
    let mut starts = Vec::with_capacity(n);
    for (i, col) in cols.iter_mut().enumerate() {
        starts.push(x);
        for (e, edge) in out.iter().zip(&mut edge) {
            for c in e.chords.iter().flat_map(Chord::all).filter(|c| c.col == i) {
                *edge = edge.max(x + c.dx + c.right);
            }
        }
        let need = if i + 1 == n {
            out.iter().zip(&edge).map(|(e, edge)| edge + left_at(e, n).unwrap_or(0.0) + PAD).fold(f32::MIN, f32::max)
        } else {
            out.iter().zip(&edge).filter_map(|(e, edge)| Some(edge + left_at(e, i + 1)? + PAD)).fold(f32::MIN, f32::max)
        };
        // Hairpins too short to read get more room.
        let next = ats.get(i + 1).copied().unwrap_or(info.len());
        let pins = out.iter().flat_map(|e| &e.hairpins).filter(|p| p.1 == next);
        let need = pins.fold(need, |need, p| {
            let from = ats.partition_point(|a| *a <= p.0).saturating_sub(1).min(i);
            need.max(starts[from] + p.2)
        });
        let need = out.iter().zip(&mut lines).fold(need, |need, (e, line)| {
            line.extend(sung(e, i).into_iter().map(|(k, (_, x1))| (k, x + x1)));
            let next = sung(e, i + 1);
            let end = line.values().map(|x| x - SPACE / 2.0).filter(|_| i + 1 == n);
            next.iter().filter_map(|(k, (x0, _))| Some(line.get(k)? - x0)).chain(end).fold(need, f32::max)
        });
        col.rod = col.rod.max(need - x);
        x += col.rod.max(col.ideal);
    }

    let mut eng = MeasureEng { staves: vec![], knees, cols, lead, tail, len: info.len(), span: 1, repeat };
    let xs = eng.xs(1.0);
    for e in &mut out {
        finish_staff(e, &xs);
    }
    eng.staves = out.into_iter().map(Rc::new).collect();
    eng
}

/// A rest standing for several silent measures.
pub fn engrave_rests(s: &Score, staves: &[StaffId], concert: bool, ms: Range<usize>, header: bool) -> MeasureEng {
    let mut out: Vec<StaffEng> =
        staves.iter().map(|id| StaffEng { top: -2.6, absent: !s.is_there(*id, ms.start), ..StaffEng::new(s.parts[id.part].at(ms.start).lines) }).collect();
    let (lead, repeat) = lead_in(s, staves, concert, ms.start, header, &mut out);
    let tail = tail(s, staves, ms.end - 1, &mut out);
    let cols = vec![Column { at: Frac::ZERO, rod: 8.0, ideal: 11.0 }];
    let staves = out.into_iter().map(Rc::new).collect();
    MeasureEng { staves, knees: vec![], cols, lead, tail, len: s.measures[ms.start].len(), span: ms.len(), repeat }
}

fn glyphs(line: &[char], x: f32, width: f32, y: f32) -> (Vec<Fixed>, f32) {
    // A plus sign has room on both sides.
    let room = |c: char| if smufl::TIME_PLUS.contains(&c) { 0.16 } else { 0.0 };
    let all: Vec<(char, f32)> = line.iter().map(|c| (*c, music_bounds(*c).max.x + 0.08 + 2.0 * room(*c))).collect();
    let total: f32 = all.iter().map(|g| g.1).sum();
    let mut x = x + (width - total) / 2.0;
    let placed = all.into_iter().map(|(glyph, w)| {
        let f = Fixed { glyph, x: x + room(glyph), y, scale: 1.0 };
        x += w;
        f
    });
    (placed.collect(), total)
}

fn lead_in(s: &Score, staves: &[StaffId], concert: bool, m: usize, header: bool, out: &mut [StaffEng]) -> (f32, Option<f32>) {
    let info = &s.measures[m];
    let prev = m.checked_sub(1).map(|p| &s.measures[p]);
    let opens = |id: &StaffId| !header && s.opens(*id, m);
    let show_key = header || staves.iter().any(|id| new_key(s, *id, m, concert) || opens(id));
    let show_time = prev.is_none_or(|p| !p.time.looks_like(info.time));
    let mut x = if header { 0.7 } else { 0.0 };
    if header || staves.iter().any(opens) {
        if !header {
            x += 0.6;
        }
        for (id, e) in staves.iter().zip(&mut *out).filter(|(id, _)| header && s.is_there(**id, m) || opens(id)) {
            let (glyph, y) = smufl::clef(s.clef_at(*id, m));
            e.lead.push(Fixed { glyph, x, y, scale: 1.0 });
            e.top = e.top.min(y + music_bounds(glyph).min.y);
        }
        x += 3.2;
    } else if show_key || show_time {
        x += 0.8;
    }
    x = signatures(s, staves, concert, m, header, (show_key, show_time), x, |row, f| out[row].lead.push(f));
    let repeat = info.repeat_start.then_some(x);
    if info.repeat_start {
        x += smufl::REPEAT;
    }
    (x + LEAD_PAD, repeat)
}

/// Whether a staff is read in another key than before, because the key or the instrument changes.
fn new_key(s: &Score, id: StaffId, m: usize, concert: bool) -> bool {
    let Some(before) = m.checked_sub(1) else { return false };
    s.written_key(id.part, before, concert).0 != s.written_key(id.part, m, concert).0
}

/// Places a measure's key and time signature from `x` on, and returns where they end.
#[expect(clippy::too_many_arguments)]
fn signatures(
    s: &Score, staves: &[StaffId], concert: bool, m: usize, header: bool, (show_key, show_time): (bool, bool), mut x: f32,
    mut push: impl FnMut(usize, Fixed),
) -> f32 {
    let info = &s.measures[m];
    if show_key {
        let mut widest: f32 = 0.0;
        let whole = |id: StaffId| header || s.opens(id, m);
        for (row, id) in staves.iter().enumerate().filter(|(_, id)| s.is_there(**id, m) && (whole(**id) || new_key(s, **id, m, concert))) {
            let r = reading(s, *id, m, concert);
            let mut fifths = r.key.fifths;
            let mut glyph = smufl::accidental(fifths.signum());
            // Going to C major, the old signature is cancelled with naturals.
            if fifths == 0 && !whole(*id) && m > 0 {
                fifths = s.written_key(id.part, m - 1, concert).0.fifths;
                glyph = smufl::accidental(0);
            }
            let step = music_bounds(glyph).max.x + if glyph == smufl::accidental(0) { 0.2 } else { 0.02 };
            let mut kx = x;
            for pos in smufl::key_positions(r.clef, fifths) {
                push(row, Fixed { glyph, x: kx, y: pos as f32 / 2.0, scale: 1.0 });
                kx += step;
            }
            widest = widest.max(kx - x);
        }
        if widest > 0.0 {
            x += widest + 0.7;
        }
    }
    if show_time {
        let time = info.time;
        let below: Vec<char> = smufl::digits(time.unit.into(), smufl::TIME_ZERO).collect();
        let above: Vec<char> = match time.look {
            TimeLook::Symbol => vec![],
            TimeLook::Numbers => smufl::digits(time.beats.into(), smufl::TIME_ZERO).collect(),
            TimeLook::Sum => {
                let groups = time.groups.as_slice().iter().map(|g| smufl::digits((*g).into(), smufl::TIME_ZERO).collect::<Vec<_>>());
                groups.collect::<Vec<_>>().join(&smufl::TIME_PLUS[..])
            }
        };
        let symbol = (time.look == TimeLook::Symbol).then_some(if time.unit == 2 { smufl::CUT_TIME } else { smufl::COMMON_TIME });
        let wide = |line: &[char]| glyphs(line, 0.0, 0.0, 0.0).1;
        let width = symbol.map_or(wide(&above).max(wide(&below)), |c| music_bounds(c).max.x);
        for row in (0..staves.len()).filter(|r| s.is_there(staves[*r], m)) {
            if let Some(glyph) = symbol {
                push(row, Fixed { glyph, x, y: 2.0, scale: 1.0 });
                continue;
            }
            for (line, y) in [(&above, 1.0), (&below, 3.0)] {
                glyphs(line, x, width, y).0.into_iter().for_each(|f| push(row, f));
            }
        }
        x += width + 0.6;
    }
    x
}

/// What warns, at the end of a line, of a new key or time in the measure that starts the next: the
/// signs on each staff, measured from the barline, and their width. Another movement needs none.
pub fn warning(s: &Score, staves: &[StaffId], concert: bool, m: usize) -> Option<(Vec<Vec<Fixed>>, f32)> {
    let (last, next) = (s.measures.get(m.checked_sub(1)?)?, s.measures.get(m)?);
    let new = (staves.iter().any(|id| new_key(s, *id, m, concert)), !last.time.looks_like(next.time));
    if new == (false, false) || last.barline == Barline::Final {
        return None;
    }
    let mut out: Vec<Vec<Fixed>> = staves.iter().map(|_| vec![]).collect();
    let width = signatures(s, staves, concert, m, false, new, 0.8, |row, f| if s.is_there(staves[row], m - 1) { out[row].push(f) });
    Some((out, width))
}

/// Announces clef changes just before the barline, and makes room for a repeat sign.
fn tail(s: &Score, staves: &[StaffId], m: usize, out: &mut [StaffEng]) -> f32 {
    let sign = if s.measures[m].repeat_end.is_some() { smufl::REPEAT } else { 0.0 };
    let mut width = sign;
    if m + 1 < s.measures.len() {
        for (id, e) in staves.iter().zip(out).filter(|(id, _)| s.is_there(**id, m) && s.is_there(**id, m + 1)) {
            // Nothing in a silent measure shows where its clef changes, so that waits until the end.
            let silent = s.staff_measure(*id, m).is_silent() && !s.has_guests(*id, m);
            let now = if silent { s.clef_at(*id, m) } else { s.clef_on(*id, m, s.measures[m].len()) };
            let next = s.clef_at(*id, m + 1);
            if next != now {
                let (glyph, y) = smufl::clef(next);
                e.tail.push(Fixed { glyph, x: sign + 2.5, y, scale: CLEF_CHANGE });
                width = sign + 2.9;
            }
        }
    }
    width
}

/// What is shown of a voice as a cue: its notes, and nothing about how to play them.
fn cue_notes(s: &Score, m: usize, cue: Cue) -> StaffMeasure {
    let bare = |all: &[Note]| all.iter().map(|n| Note { finger: None, string: None, ..*n }).collect();
    let plain = |e: &Event| Event { dur: e.dur, notes: bare(&e.notes), alternate: bare(&e.alternate), tremolo: e.tremolo, ..Event::rest(e.dur) };
    let mut out = StaffMeasure::default();
    out.voices[0] = s.voice(cue.from, m, cue.voice).iter().map(plain).collect();
    out
}

fn engrave_staff(s: &Score, id: StaffId, concert: bool, m: usize, cue: Option<Cue>) -> StaffEng {
    let r = reading(s, id, m, concert);
    let mut out = StaffEng::new(r.of.lines);
    let r = match cue {
        Some(c) if c.as_played => Reading { key: Key::default(), ..reading(s, c.from, m, true) },
        Some(c) => Reading { octaves: c.octaves, ..r },
        None => r,
    };
    let notes = cue.map(|c| cue_notes(s, m, c));
    let content = notes.as_ref().unwrap_or_else(|| s.staff_measure(id, m));
    out.cue = cue.is_some();
    let top_line = r.clef.top_line();
    let shown = match cue {
        Some(_) => {
            let events = with_onsets(&content.voices[0]).enumerate();
            events.map(|(index, (at, event))| Shown { staff: id, voice: 0, index, at, event }).collect()
        }
        None => s.shown(id, m),
    };
    let sides = Sides::new(id, &shown);
    let both = sides.is_shared();
    out.full_rest = shown.is_empty() || out.cue;
    let info = &s.measures[m];
    out.again = out.full_rest && s.repeats(id, m).is_some();
    if out.full_rest && !out.cue && !out.again && info.len() < info.time.len() {
        out.short_rests = decompose(s.late(m), info.len(), info.time, None);
    }
    if !out.full_rest {
        out.clefs.extend(s.clef_changes(id, m).iter().map(|c| {
            let (glyph, y) = smufl::clef(c.clef);
            SmallClef { at: c.at, col: 0, glyph, dx: 0.0, y }
        }));
    }
    // Dynamics and the like stay with the staff their notes belong to.
    let onsets = || content.voices.iter().flat_map(|v| with_onsets(v));
    let louds = content.directions.iter().filter_map(|d| if let DirectionKind::Dynamic(k) = d.kind { Some((d.at, k)) } else { None });
    let louds: Vec<(Frac, Dynamic)> = onsets().filter_map(|(at, e)| Some((at, e.dynamic?))).chain(louds).collect();
    let half = |at: Frac| louds.iter().find(|l| l.0 == at).map_or(0.0, |l| music_bounds(smufl::dynamic(l.1)).max.x / 2.0);
    // Room is made between columns. What begins or ends during a note gets its share of the whole.
    let mut room = |from: Frac, to: Frac, width: f32| {
        let end = onsets().map(|o| o.0).filter(|t| *t >= to).min().unwrap_or(s.measures[m].len());
        let begin = onsets().map(|o| o.0).filter(|t| *t <= from).max().unwrap_or(Frac::ZERO);
        let share = ((end - begin) / (to - from)).to_f32().min(6.0);
        out.hairpins.push((begin, end, width * share));
    };
    for d in &content.directions {
        match &d.kind {
            DirectionKind::Hairpin { len, words, .. } if d.at + *len <= s.measures[m].len() => {
                let least = words.as_ref().map_or(3.4, |w| text_width(Face::Italic, w, crate::marks::WORDS) + 2.6);
                // Words may go on past the end, to where the next note starts.
                let next = onsets().map(|o| o.0).filter(|t| words.is_some() && *t >= d.at + *len).min();
                room(d.at, next.unwrap_or(if words.is_some() { s.measures[m].len() } else { d.at + *len }), least + half(d.at) + half(d.at + *len));
            }
            DirectionKind::Dynamic(_) => {
                if let Some(before) = louds.iter().map(|l| l.0).filter(|t| *t < d.at).max() {
                    room(before, d.at, half(before) + half(d.at) + 0.8);
                }
            }
            DirectionKind::Chord(h) => {
                let len = s.measures[m].len();
                let next = content.directions.iter().filter(|o| o.at > d.at && matches!(o.kind, DirectionKind::Chord(_))).map(|o| o.at);
                room(d.at, next.min().unwrap_or(len), text_width(Face::Roman, &h.transpose(r.to_written).text(), CHORD) + 0.9);
            }
            _ => {}
        }
    }

    // Accidentals depend on order of sounding across voices.
    let lines = match cue {
        Some(c) if c.octaves != 0 => vec![(Frac::ZERO, s.measures[m].len(), c.octaves)],
        Some(_) => vec![],
        None => s.octaves(id, m),
    };
    let read = match cue {
        None => s.read(id, m, concert),
        Some(c) => {
            let written = |p: Pitch, at: Frac| down(p.transpose(r.to_written), in_octaves(&lines, at));
            let held = |_: StaffId, _: usize| -> Vec<Pitch> {
                let last = m.checked_sub(1).and_then(|p| s.voice(c.from, p, c.voice).last()).filter(|_| s.cue_goes_on(id, m));
                last.map(|e| e.notes.iter().filter(|n| n.tie).map(|n| n.pitch).collect()).unwrap_or_default()
            };
            Eyes { key: r.key, written: &written, held: &held }.read(&shown, false, HashMap::new())
        }
    };
    let mut signs: HashMap<_, Vec<(Pitch, bool)>> = HashMap::new();
    for n in read {
        if n.tied_in {
            let pos = top_line - n.written.diatonic();
            out.tied_in.push((pos, if both { sides.up(n.staff, n.voice).unwrap_or(pos <= 4) } else { pos <= 4 }));
        }
        if let Some(bracketed) = n.sign.filter(|_| !r.of.is_kit()) {
            signs.entry((n.staff, n.voice, n.event, n.side)).or_default().push((n.written, bracketed));
        }
    }

    let shared = shared_rests(&shown);
    let first_voice = shown.first().map(|s| s.voice);
    // A fermata of any of them goes over it.
    let held = |e: &Event| e.artics.iter().any(|a| a.is_fermata());
    let waits: Vec<(Frac, Articulation)> = shown.iter().filter(|s| shared.contains(&s.at)).filter_map(|s| Some((s.at, *s.event.artics.iter().find(|a| a.is_fermata())?))).collect();
    for Shown { staff, voice: v, index, at, event: e } in shown {
        let mut show = |side| signs.remove(&(staff, v, index, side)).unwrap_or_default();
        let (first, other) = (show(Side::First), show(Side::Second));
        let place = (staff, v, at);
        // Only what is written here with others makes room for them.
        let among = if staff == id { sides.among } else { [false; VOICES] };
        let settled = sides.up(staff, v);
        // One rest in the usual place says it for every voice, and only what else is at the others is shown.
        let one = shared.contains(&at);
        let among = (among, both && !(one && Some(v) == first_voice));
        let r = Reading { clef: if cue.is_some() { r.clef } else { s.clef_on(id, m, at) }, octaves: in_octaves(&lines, at), ..r };
        let wait = waits.iter().find(|w| w.0 == at && !held(e)).map(|w| Event { artics: vec![w.1], ..e.clone() });
        let mut c = chord(wait.as_ref().unwrap_or(e), place, &r, among, settled, &first);
        if !e.alternate.is_empty() {
            // Both stems point one way, chosen for all the notes together.
            let all = Event { notes: e.all_notes().copied().collect(), ..e.clone() };
            let up = Some(chord(&all, place, &r, among, settled, &[]).up);
            c = chord(e, place, &r, among, up, &first);
            let second = Event { notes: e.alternate.clone(), ..Event::rest(e.dur) };
            c.other = Some(Box::new(chord(&second, place, &r, among, up, &other)));
            c.flag = None;
            c.other.iter_mut().for_each(|o| o.flag = None);
            c.right += if c.stem.is_some() { 1.4 } else { 2.6 };
        }
        for (id, g) in e.all_graces() {
            // Stems go up, except in a lower voice.
            let up = Some(!both || settled.unwrap_or(true));
            let one = Event { artics: g.artics.clone(), ornament: g.ornament.map(Ornament::new), ..Event::chord(g.dur, g.notes.clone()) };
            let mut small = chord(&one, place, &r, ([false; VOICES], false), up, &show(Side::Grace(id)));
            small.shrink(smufl::GRACE);
            small.marks.clear();
            articulate(&mut small, &one, both, r.of.lines, staff);
            small.grace = Some(id);
            if id.index == 0 && e.graces(id.after).slash {
                small.left = small.left.max(0.7 - small.stem.as_ref().map_or(0.0, |s| s.dx));
            }
            c.graces.push(small);
        }
        if one && Some(v) != first_voice {
            c.rest = None;
            c.dots.clear();
            c.ledgers.clear();
            c.marks.clear();
        }
        c.slashed = [e.before.slash, e.after.slash];
        c.grace_slurs = [e.before.slur, e.after.slur];
        c.index = index;
        out.chords.push(c);
    }
    if both {
        separate_voices(&mut out.chords, sides.among.iter().filter(|v| **v).count() > 2);
    }
    place_beside(&mut out.chords, &mut out.clefs);
    out
}

/// Joins notes by beams and tuplets, those of a voice being on whichever staves they are.
fn join(s: &Score, staves: &[StaffId], m: usize, out: &mut [StaffEng]) -> Vec<Knee> {
    let mut knees = Vec::new();
    let mut from = 0;
    // Notes only cross within an instrument.
    for part in staves.chunk_by(|a, b| a.part == b.part) {
        let here = from..from + part.len();
        from = here.end;
        let mut places: HashMap<(usize, usize, usize), (usize, usize)> = HashMap::new();
        for row in here.clone() {
            places.extend(out[row].chords.iter().enumerate().map(|(i, c)| ((c.staff.staff, c.voice, c.index), (row, i))));
        }
        for (row, id) in here.zip(part) {
            let cue = s.cue_in(*id, m).filter(|_| out[row].cue).map(|c| cue_notes(s, m, c));
            let content = cue.as_ref().unwrap_or_else(|| s.staff_measure(*id, m));
            let at = |voice: usize, i: usize| places.get(&(id.staff, voice, i)).copied();
            let first = knees.len();
            group_beams(out, content, s.measures[m].time, s.late(m), at, &mut knees);
            group_tuplets(out, content, at, &mut knees[first..]);
            if out[row].cue {
                for c in &mut out[row].chords {
                    c.shrink(smufl::CUE);
                    if let Some(o) = &mut c.other {
                        o.shrink(smufl::CUE);
                    }
                }
            }
        }
    }
    knees
}

fn down(p: Pitch, octaves: i8) -> Pitch {
    Pitch { octave: p.octave - octaves, ..p }
}

/// Lines up graces to the left of their note, or of what follows it, and beams them. A new clef
/// goes between: after what is written in the old one.
fn place_beside(chords: &mut [Chord], clefs: &mut [SmallClef]) {
    const GAP: f32 = 0.3;
    // The room each instant needs to its left, before any graces after the previous note.
    let mut lefts: HashMap<Frac, f32> = HashMap::new();
    for c in chords.iter() {
        let l = lefts.entry(c.at).or_default();
        *l = l.max(c.left);
    }
    for after in [false, true] {
        for c in clefs.iter_mut().filter(|_| after) {
            let l = lefts.entry(c.at).or_default();
            *l += 0.5 + music_bounds(c.glyph).max.x * CLEF_CHANGE;
            c.dx = -*l;
        }
        for c in chords.iter_mut() {
            let at = if after { c.at + c.dur.len() } else { c.at };
            let mut x = -lefts.get(&at).map_or(0.0, |l| if after { l + GAP } else { *l });
            let mine: Vec<usize> =
                (0..c.graces.len()).filter(|i| c.graces[*i].grace.is_some_and(|g| g.after == after)).collect();
            for i in mine.iter().rev() {
                let g = &mut c.graces[*i];
                // Room for a tie to be seen.
                x -= g.right + if g.heads.iter().any(|h| h.tie) { GAP + 0.6 } else { GAP };
                g.dx = x;
                x -= g.left;
            }
            if !mine.is_empty() {
                let l = lefts.entry(at).or_default();
                *l = l.max(-x);
            }
            let flags: Vec<usize> = mine.iter().map(|i| c.graces[*i].dur.base.flags()).collect();
            if mine.len() > 1 && !flags.contains(&0) {
                mine.iter().for_each(|i| c.graces[*i].flag = None);
                let mut b = Beam { chords: mine, up: c.graces[0].up, y: (0.0, 0.0), runs: beam_runs(&flags) };
                set_beam(&mut c.graces, &mut b, |g| g.dx);
                c.grace_beams.push(b);
            }
        }
    }
}

/// Which voices have something in a measure of a staff.
type Among = [bool; VOICES];

/// Engraves one chord or rest, its stem pointing `up` or down if that is settled already.
fn chord(
    e: &Event,
    (staff, voice, at): (StaffId, usize, Frac),
    r: &Reading,
    (among, both): (Among, bool),
    up: Option<bool>,
    show: &[(Pitch, bool)],
) -> Chord {
    let top_line = r.clef.top_line();
    let mut c = Chord {
        col: 0,
        staff,
        voice,
        index: 0,
        at,
        dur: e.dur,
        set: e.set,
        heads: vec![],
        accidentals: vec![],
        dots: vec![],
        ledgers: vec![],
        stem: None,
        flag: None,
        knee: false,
        rest: None,
        marks: vec![],
        dynamic: e.dynamic.map(smufl::dynamic),
        tremolo: e.tremolo,
        other: None,
        up: up.unwrap_or(goes_up(voice)),
        settled: up,
        left: 0.0,
        right: HEAD,
        ornament: e.ornament.map(|o| written(o, e, r.to_written)),
        arpeggio: None,
        gliss: e.gliss,
        after: e.artics.iter().copied().find(|a| a.ends()),
        words: e.lyrics.iter().map(words).collect(),
        grace: None,
        scale: 1.0,
        dx: 0.0,
        graces: vec![],
        grace_beams: vec![],
        slashed: [false; 2],
        grace_slurs: [false; 2],
    };
    if e.is_rest() {
        let (glyph, y) = smufl::rest(e.dur.base, r.of.lines);
        // Out of the way of other voices, and farther if one is between.
        let far = match (both, among[voice ^ 2]) {
            (false, _) => 0.0,
            (_, false) => 2.0,
            (_, true) => if voice < 2 { 4.0 } else { 1.0 },
        };
        let shift = if c.up { -far } else { far };
        c.rest = Some((glyph, 0.0, y + shift));
        c.right = music_bounds(glyph).max.x;
        // Whole and half rests moved off the staff need a line of their own.
        let (first, last) = smufl::lines(r.of.lines);
        if matches!(e.dur.base, Base::Whole | Base::Half) && !(first..=last).contains(&(y + shift)) {
            c.ledgers.push((-0.4, 1.5, y + shift));
        }
        for i in 0..e.dur.dots {
            c.dots.push((c.right + 0.3 + i as f32 * 0.6, 1.5 + shift));
        }
        c.right += e.dur.dots as f32 * 0.7;
        // A fermata may stand over it, or under that of a lower voice.
        if let Some(a) = e.artics.iter().find(|a| a.is_fermata()) {
            let above = !both || c.up;
            let (sign, rest) = (smufl::articulation(*a, above), music_bounds(glyph));
            let b = music_bounds(sign);
            let edge = if above { (y + shift + rest.min.y).min(first) - 0.6 - b.max.y } else { (y + shift + rest.max.y).max(last) + 0.6 - b.min.y };
            c.marks.push((sign, (rest.max.x + rest.min.x - b.max.x - b.min.x) / 2.0, edge));
        }
        return c;
    }

    // Highest first.
    let mut notes: Vec<(i32, Pitch, bool, score::Head)> = e
        .notes
        .iter()
        .map(|n| (top_line - down(n.pitch.transpose(r.to_written), r.octaves).diatonic(), n.pitch, n.tie, n.head))
        .collect();
    notes.sort_by_key(|n| n.0);
    let (hi, lo) = (notes[0].0, notes[notes.len() - 1].0);
    if let Some(way) = e.set.stem {
        c.up = way == Way::Up;
    } else if up.is_none() {
        c.up = stem_goes_up(r.of.lines, hi, lo);
    }
    let kit = |p: Pitch| r.of.drum(p).map_or(score::Head::Normal, |d| d.head);
    let shape = |n: &(i32, Pitch, bool, score::Head)| match n.3 {
        _ if r.of.is_kit() => smufl::head(kit(n.1), e.dur.base),
        // Where a string is touched is hollow whatever the value.
        score::Head::Diamond => smufl::head(n.3, e.dur.base.min(Base::Half)),
        head => smufl::head(head, e.dur.base),
    };
    let glyphs: Vec<char> = notes.iter().map(shape).collect();
    let head_width = glyphs.iter().map(|g| music_bounds(*g).max.x).fold(0.0, f32::max);

    // Seconds: every other head moves to the far side of the stem.
    let mut displaced = vec![false; notes.len()];
    let from_stem: Vec<usize> = if c.up { (0..notes.len()).rev().collect() } else { (0..notes.len()).collect() };
    for w in from_stem.windows(2) {
        displaced[w[1]] = (notes[w[0]].0 - notes[w[1]].0).abs() <= 1 && !displaced[w[0]];
    }
    let shift = if c.up { head_width - smufl::STEM } else { -(head_width - smufl::STEM) };
    for ((n, d), &glyph) in notes.iter().zip(&displaced).zip(&glyphs) {
        // Without a stem to be beside, they are over each other.
        let stemless = e.dur.base <= Base::Whole;
        let own = if stemless { (head_width - music_bounds(glyph).max.x) / 2.0 } else { beside_stem(glyph, head_width, c.up) };
        let dx = own + if *d { shift } else { 0.0 };
        c.heads.push(Head { pos: n.0, dx, glyph, pitch: n.1, tie: n.2 });
    }
    let any = displaced.contains(&true);
    let (min_dx, max_dx) = (if any && !c.up { shift } else { 0.0 }, if any && c.up { shift } else { 0.0 });
    c.right = head_width + max_dx;

    // Accidentals, zigzagging into columns wherever they would collide.
    let mut show: Vec<(i32, i8, bool)> = show.iter().map(|(p, b)| (top_line - p.diatonic(), p.alter, *b)).collect();
    show.sort();
    let mut columns: Vec<i32> = Vec::new();
    let mut top_down = std::collections::VecDeque::from(show);
    let mut from_top = true;
    let mut left = -min_dx;
    let mut taken: Vec<(usize, i32, i8, bool)> = Vec::new();
    while let Some((pos, alter, bracketed)) = if from_top { top_down.pop_front() } else { top_down.pop_back() } {
        from_top = !from_top;
        let col = (0..)
            .find(|k| taken.iter().all(|(c, p, ..)| c != k || (p - pos).abs() >= 6))
            .unwrap_or(0);
        columns.resize(columns.len().max(col + 1), 0);
        taken.push((col, pos, alter, bracketed));
    }
    for k in 0..columns.len() {
        let here = taken.iter().filter(|t| t.0 == k);
        let wide = |g: char| music_bounds(g).max.x;
        let [open, close] = smufl::BRACKETS;
        // Signs line up whether they have parentheses or not.
        let after = if here.clone().any(|t| t.3) { wide(close) + 0.05 } else { 0.0 };
        let w = here.clone().map(|t| wide(smufl::accidental(t.2))).fold(0.0, f32::max);
        left += w + 0.2 + after;
        for t in here.clone() {
            c.accidentals.push((smufl::accidental(t.2), -left, t.1));
            if t.3 {
                c.accidentals.push((close, -left + wide(smufl::accidental(t.2)) + 0.05, t.1));
                c.accidentals.push((open, -left - wide(open) - 0.05, t.1));
            }
        }
        if here.clone().any(|t| t.3) {
            left += wide(open) + 0.05;
        }
    }
    c.left = left;
    c.arpeggio = e.arpeggio.map(|a| {
        c.left += 1.0;
        let (top, bottom) = (hi as f32 / 2.0, lo as f32 / 2.0);
        let extra = ((2.0 - (bottom - top)) / 2.0).max(0.5);
        Spread { down: a == Arpeggio::Down, dx: -left - 0.55, top: top - extra, bottom: bottom + extra }
    });

    // Ledger lines.
    let over = smufl::LEDGER_OVERHANG;
    let (l0, l1) = (min_dx - over, head_width + max_dx + over);
    let (first, last) = smufl::lines(r.of.lines);
    let (first, last) = ((first * 2.0) as i32, (last * 2.0) as i32);
    let lines = (hi..=first - 2).chain(last + 2..=lo).filter(|p| p % 2 == 0);
    for p in lines {
        c.ledgers.push((l0, l1, p as f32 / 2.0));
    }
    if !c.ledgers.is_empty() {
        c.left = c.left.max(-l0 - 0.1);
        c.right = c.right.max(l1 - 0.1);
    }

    // Dots sit in spaces, one per head, never two in the same space.
    let mut spaces: Vec<i32> = Vec::new();
    for h in &c.heads {
        let mut p = if h.pos % 2 == 0 { h.pos - 1 } else { h.pos };
        if spaces.contains(&p) {
            p += 2;
        }
        spaces.push(p);
    }
    let dot_x = c.right.min(head_width + max_dx) + 0.35;
    for i in 0..e.dur.dots {
        for p in &spaces {
            c.dots.push((dot_x + i as f32 * 0.6, *p as f32 / 2.0));
        }
    }
    if e.dur.dots > 0 {
        c.right = c.right.max(dot_x + e.dur.dots as f32 * 0.6);
    }

    if e.dur.base.has_stem() {
        let flags = e.dur.base.flags().saturating_sub(2) as f32 * 0.75;
        let strokes = if e.alternate.is_empty() { c.stem_for_strokes() } else { 0.0 };
        let long = (3.5 + flags).max(strokes);
        let (near, far) = if c.up { (lo, hi) } else { (hi, lo) };
        let (base, far) = (near as f32 / 2.0, far as f32 / 2.0);
        let start = smufl::stem_start(if c.up { glyphs[glyphs.len() - 1] } else { glyphs[0] }, c.up);
        c.stem = Some(if c.up {
            Stem { dx: head_width - smufl::STEM / 2.0, base: base + start, tip: (far - long).min(2.0), up: true }
        } else {
            Stem { dx: smufl::STEM / 2.0, base: base + start, tip: (far + long).max(2.0), up: false }
        });
        c.flag = smufl::flag(e.dur.base, c.up);
    }
    if e.tremolo > 0
        && let Some(s) = &c.stem
    {
        // Strokes stick out on both sides of the stem.
        c.left = c.left.max(0.65 - s.dx);
        c.right = c.right.max(s.dx + 0.65);
    }

    // Signs wider than the note keep clear of their neighbours'.
    if let Some(o) = e.ornament {
        let over = (music_bounds(smufl::ornament(o.kind)).max.x - HEAD) / 2.0 + 0.1;
        c.left = c.left.max(over);
        c.right = c.right.max(HEAD + over);
    }
    if e.gliss {
        c.right += 1.4;
    } else if let Some(a) = c.after {
        c.right += if a == Articulation::Caesura { 2.1 } else { 0.6 };
    }

    articulate(&mut c, e, both, r.of.lines, staff);
    c
}

/// Puts articulations, fingers and strings on a chord whose heads and stem have their places.
fn articulate(c: &mut Chord, e: &Event, both: bool, lines: u8, staff: StaffId) {
    let k = c.scale;
    let ends = |h: Option<&Head>| h.map_or(4, |h| h.pos) as f32 / 2.0;
    let (hi, lo) = (ends(c.heads.first()), ends(c.heads.last()));
    // Articulations go by the heads, away from the stem; fermatas and marcato always above.
    let mut near_y = if c.up { lo + 0.5 * k } else { hi - 0.5 * k };
    let mut far_y = c.stem.as_ref().map_or(hi - 0.5 * k, |s| if s.up { s.tip } else { hi - 0.5 * k });
    if !c.up || both {
        far_y = far_y.min(near_y);
    }
    if let (true, None, Some((_, y, h))) = (c.up, &c.stem, c.strokes()) {
        far_y = far_y.min(y - h / 2.0);
    }
    // Below it all.
    let mut under = c.stem.as_ref().filter(|s| !s.up).map_or(lo + 0.5 * k, |s| s.tip.max(lo + 0.5 * k));
    let (first, last) = smufl::lines(lines);
    let mut marks = e.artics.clone();
    marks.retain(|a| !a.ends());
    marks.sort_by_key(|a| *a as u8);
    let signs = marks.into_iter().map(|a| {
        let above = a.is_fermata() || a == Articulation::Marcato
            || c.up == both
            || !both && matches!(a, Articulation::Harmonic | Articulation::Stopped | Articulation::Open | Articulation::Snap | Articulation::UpBow | Articulation::DownBow);
        (smufl::articulation(a, above), above, matches!(a, Articulation::Staccato | Articulation::Tenuto), a.is_fermata())
    });
    // Fingers go outside of these, in the order of the notes, and under a left hand's staff.
    let over = if both { c.up } else { staff.staff == 0 };
    let mut fingered: Vec<&Note> = e.notes.iter().collect();
    fingered.sort_by_key(|n| if over { n.pitch.diatonic() } else { -n.pitch.diatonic() });
    let fingers = fingered.iter().filter_map(|n| n.finger).map(smufl::finger);
    let strings = fingered.iter().filter_map(|n| smufl::string(n.string?));
    let fingers: Vec<_> = fingers.chain(strings).map(|glyph| (glyph, over, false, false)).collect();
    let (outer, inner): (Vec<_>, Vec<_>) = signs.partition(|s| s.3);
    for (glyph, above, small, _) in inner.into_iter().chain(fingers).chain(outer) {
        let b = music_bounds(glyph);
        let (w, h) = ((b.max.x - b.min.x) * k, (b.max.y - b.min.y) * k);
        let x = (HEAD * k - w) / 2.0;
        if above {
            let from = if c.up { &mut far_y } else { &mut near_y };
            let mut base = *from - 0.35 * k;
            // Dots and dashes inside the staff belong in a space; the rest stay outside it.
            if small && base > first {
                base = base.floor() + 0.5 + h / 2.0 - if (base.floor() + 0.5 + h / 2.0) > base { 1.0 } else { 0.0 };
            } else {
                base = base.min(first - 0.3);
            }
            c.marks.push((glyph, x, base - b.max.y * k));
            *from = base - h;
        } else {
            let mut top = under + 0.35 * k;
            if small && top < last {
                let centre = (top + h / 2.0 - 0.5).ceil() + 0.5;
                top = centre - h / 2.0;
            } else if top + h > first - 0.3 {
                top = top.max(last + 0.3);
            }
            c.marks.push((glyph, x, top - b.min.y * k));
            under = top + h;
        }
    }
}

/// An ornament with its alterations as they are read rather than as they sound.
fn written(o: Ornament, e: &Event, to_written: Interval) -> Ornament {
    let mut out = o;
    for (above, step) in [(true, 1), (false, -1)] {
        let near = o.alter(above).zip(e.top()).map(|(a, top)| Pitch::from_diatonic(top.diatonic() + step, a));
        out.set_alter(above, near.map(|p| p.transpose(to_written).alter));
    }
    out
}

/// Heads narrower than others on their stem still touch it.
fn beside_stem(glyph: char, widest: f32, up: bool) -> f32 {
    if up { widest - music_bounds(glyph).max.x } else { 0.0 }
}

/// Moves voices aside, later ones after earlier, where their notes would collide, and if there are
/// more than two voices also their rests.
fn separate_voices(chords: &mut [Chord], crowded: bool) {
    let mut moved = vec![0.0f32; chords.len()];
    let widest = |u: &Chord| u.heads.iter().map(|h| h.dx + music_bounds(h.glyph).max.x).fold(0.0, f32::max);
    for i in 1..chords.len() {
        let (before, l) = chords.split_at_mut(i);
        let l = &mut l[0];
        let others: Vec<(&Chord, f32)> = before.iter().zip(&moved).filter(|(u, _)| u.at == l.at).map(|(u, m)| (u, *m)).collect();
        let mut shift = 0.0f32;
        // Moving away from one may bring it to another. Every step passes at least one of them.
        for _ in 0..others.len() {
            for (u, m) in &others {
                if shift < u.right && *m < shift + l.right
                    && (crowded || u.rest.is_none() && l.rest.is_none())
                    && let Some(by) = collide(u, l)
                {
                    shift = shift.max(match by {
                        Aside::Beside => widest(u) - smufl::STEM,
                        Aside::Beyond => u.right + 0.25,
                    });
                }
            }
        }
        // Accidentals clear those of the voices before.
        if !l.accidentals.is_empty() {
            let clear = others.iter().filter(|(u, _)| !u.accidentals.is_empty()).map(|(u, _)| u.left).fold(0.0, f32::max);
            l.accidentals.iter_mut().for_each(|a| a.1 -= clear);
            l.arpeggio.iter_mut().for_each(|a| a.dx -= clear);
            l.left += clear;
        }
        l.heads.iter_mut().for_each(|h| h.dx += shift);
        l.rest.iter_mut().for_each(|r| r.1 += shift);
        l.dots.iter_mut().for_each(|d| d.0 += shift);
        l.ledgers.iter_mut().for_each(|x| (x.0, x.1) = (x.0 + shift, x.1 + shift));
        l.marks.iter_mut().for_each(|m| m.1 += shift);
        l.stem.iter_mut().for_each(|s| s.dx += shift);
        l.right += shift;
        moved[i] = shift;
    }
}

enum Aside {
    /// With its head against the stem, as in a chord.
    Beside,
    Beyond,
}

/// Whether chords of two voices, starting together, can't be written in one place.
fn collide(u: &Chord, l: &Chord) -> Option<Aside> {
    let (Some(u_low), Some(l_high)) = (u.heads.last(), l.heads.first()) else {
        // Rests only have to stay clear.
        return (u.top() < l.bottom() && l.top() < u.bottom()).then_some(Aside::Beyond);
    };
    if u.up == l.up {
        // Alike in length they can share a stem, as long as their heads leave each other room.
        let apart = u.heads.iter().all(|a| l.heads.iter().all(|b| (a.pos - b.pos).abs() != 1));
        return (u.dur != l.dur || !apart).then_some(Aside::Beyond);
    }
    let (low, high) = if u.up { (u_low, l_high) } else { (l.heads.last()?, u.heads.first()?) };
    let unison = low.pos == high.pos && low.glyph == high.glyph && u.dur.dots == l.dur.dots;
    match low.pos - high.pos {
        _ if unison => None,
        -1 if u.up => Some(Aside::Beside),
        -1.. => Some(Aside::Beyond),
        _ => None,
    }
}

/// Joins short notes by beams, finding each by its voice and place in it. For `late` see [`Score::late`].
fn group_beams(
    out: &mut [StaffEng], content: &StaffMeasure, time: TimeSig, late: Frac,
    at: impl Fn(usize, usize) -> Option<(usize, usize)>, knees: &mut Vec<Knee>,
) {
    for g in content.beams(time, late, true).into_iter().filter(|g| g.events.len() > 1) {
        let Some(chords) = g.events.map(|i| at(g.voice, i)).collect::<Option<Vec<_>>>() else { continue };
        let all = || chords.iter().map(|(row, i)| &out[*row].chords[*i]);
        let flags: Vec<usize> = all().map(|c| c.dur.base.flags()).collect();
        let runs = beam_runs(&flags);
        let chosen = all().find_map(|c| c.set.stem);
        let (row, first) = chords[0];
        if chords.iter().any(|c| c.0 != row) {
            let k = Knee { chords, runs, way: chosen, number: None };
            let (highest, lowest) = k.rows();
            for (row, i) in &k.chords {
                let c = &mut out[*row].chords[*i];
                (c.flag, c.knee) = (None, true);
                let up = chosen.map_or(*row != highest, |w| w == Way::Up);
                if c.up != up {
                    turn(c, up);
                }
                let ends = if up { c.heads.first() } else { c.heads.last() };
                if let (Some(s), Some(h)) = (&mut c.stem, ends) {
                    s.tip = h.pos as f32 / 2.0 + if up { -KNEE_STEM } else { KNEE_STEM };
                }
            }
            // Over or under them all, the outer staff has to know how far that reaches.
            if let Some(w) = chosen {
                let (outer, out_of) = if w == Way::Up { (highest, -1.0) } else { (lowest, 1.0) };
                let mine: Vec<usize> = k.chords.iter().filter(|c| c.0 == outer).map(|c| c.1).collect();
                let reach = |c: &Chord| c.stem.as_ref().map_or(f32::MIN, |s| (s.tip + out_of * k.thickness()) * out_of);
                let far = mine.iter().map(|i| reach(&out[outer].chords[*i])).fold(f32::MIN, f32::max) * out_of;
                for i in mine {
                    out[outer].chords[i].stem.iter_mut().for_each(|s| s.tip = far);
                }
            }
            knees.push(k);
            continue;
        }
        let e = &mut out[row];
        let g: Vec<usize> = chords.into_iter().map(|c| c.1).collect();
        let hi = g.iter().filter_map(|i| e.chords[*i].heads.first()).map(|h| h.pos).min().unwrap_or(4);
        let lo = g.iter().filter_map(|i| e.chords[*i].heads.last()).map(|h| h.pos).max().unwrap_or(4);
        let up = match chosen {
            Some(way) => way == Way::Up,
            None => e.chords[first].settled.unwrap_or_else(|| stem_goes_up(e.lines, hi, lo)),
        };
        for &i in &g {
            let c = &mut e.chords[i];
            c.flag = None;
            if c.up != up {
                turn(c, up);
            }
        }
        e.beams.push(Beam { chords: g, up, y: (0.0, 0.0), runs });
    }
}

/// Points a chord's stem the other way.
fn turn(c: &mut Chord, up: bool) {
    c.up = up;
    let width = c.heads.iter().map(|h| music_bounds(h.glyph).max.x).fold(0.0, f32::max);
    let (Some(hi), Some(lo)) = (c.heads.iter().map(|h| h.pos).min(), c.heads.iter().map(|h| h.pos).max()) else {
        return;
    };
    // Displaced heads swap sides, and the chord slides so its main column stays put.
    let shift = width - smufl::STEM;
    let mut heads: Vec<usize> = (0..c.heads.len()).collect();
    if up {
        heads.reverse();
    }
    let mut prev: Option<(i32, bool)> = None;
    let mut had = false;
    for i in heads {
        let h = &mut c.heads[i];
        let d = prev.is_some_and(|(p, was)| (p - h.pos).abs() <= 1 && !was);
        h.dx = beside_stem(h.glyph, width, up) + if !d { 0.0 } else if up { shift } else { -shift };
        prev = Some((h.pos, d));
        had |= d;
    }
    if had {
        if up {
            c.right = c.right.max(width + shift);
        } else {
            c.accidentals.iter_mut().for_each(|a| a.1 -= shift);
            c.arpeggio.iter_mut().for_each(|a| a.dx -= shift);
            c.left += shift;
        }
    }
    // Marks beside the heads move to the other side of them.
    for m in &mut c.marks {
        let above = m.2 < hi as f32 / 2.0;
        let small = matches!(m.0, '\u{E4A2}'..='\u{E4A5}' | '\u{E4A0}' | '\u{E4A1}');
        if small && above == up {
            let y = m.2;
            let (h, l) = (hi as f32 / 2.0, lo as f32 / 2.0);
            // Paired glyphs differ by one: even is above, odd below.
            let code = m.0 as u32;
            m.0 = char::from_u32(if up { code + 1 } else { code - 1 }).unwrap_or(m.0);
            m.2 = if up { l + (h - y) } else { h - (y - l) };
        }
    }
    let ends = if up { c.heads.last() } else { c.heads.first() };
    let start = ends.map_or(0.0, |h| smufl::stem_start(h.glyph, up));
    c.stem = Some(if up {
        Stem { dx: width - smufl::STEM / 2.0, base: lo as f32 / 2.0 + start, tip: (hi as f32 / 2.0 - 3.5).min(2.0), up }
    } else {
        Stem { dx: smufl::STEM / 2.0, base: hi as f32 / 2.0 + start, tip: (lo as f32 / 2.0 + 3.5).max(2.0), up }
    });
}

/// Numbers tuplets, by their beam if that is one between staves.
fn group_tuplets(out: &mut [StaffEng], content: &StaffMeasure, at: impl Fn(usize, usize) -> Option<(usize, usize)>, knees: &mut [Knee]) {
    for (voice, events) in content.voices.iter().enumerate() {
        for (r, t) in tuplet_groups(events) {
            let Some(chords) = r.map(|i| at(voice, i)).collect::<Option<Vec<_>>>() else { continue };
            if let Some(k) = knees.iter_mut().find(|k| k.chords == chords) {
                k.number = Some(t.actual);
                continue;
            }
            // From staff to staff the bracket goes over the upper one.
            let row = chords.iter().map(|c| c.0).min().unwrap_or(0);
            let across = chords.iter().any(|c| c.0 != row);
            let col = |c: &(usize, usize)| out[c.0].chords[c.1].col;
            let cols = (col(&chords[0]), col(&chords[chords.len() - 1]));
            let mine: Vec<usize> = chords.iter().filter(|c| c.0 == row).map(|c| c.1).collect();
            let e = &mut out[row];
            let beamed = !across && e.beams.iter().any(|b| b.chords == mine);
            let ups = mine.iter().filter(|i| e.chords[**i].up && e.chords[**i].rest.is_none()).count();
            let above = across || ups * 2 >= mine.len();
            e.tuplets.push(TupletMark { chords: mine, cols, number: t.actual, y: 0.0, above, bracket: !beamed });
        }
    }
}

/// Slopes a beam and brings the stems under it to meet it. `x` gives the place of a chord.
fn set_beam(chords: &mut [Chord], b: &mut Beam, x: impl Fn(&Chord) -> f32) {
    let stem_x = |c: &Chord| x(c) + c.stem.as_ref().map_or(0.0, |s| s.dx);
    let first = &chords[b.chords[0]];
    let last = &chords[b.chords[b.chords.len() - 1]];
    let k = first.scale;
    let (x0, x1) = (stem_x(first), stem_x(last));
    let sign = if b.up { 1.0 } else { -1.0 };
    // The head nearest the beam, as distance towards the beam.
    let near = |c: &Chord| {
        let pos = if b.up { c.heads.first() } else { c.heads.last() }.map_or(4, |h| h.pos);
        pos as f32 / 2.0
    };
    let (a, z) = (near(first), near(last));
    let inner = b.chords[1..b.chords.len() - 1].iter().map(|i| near(&chords[*i]) * sign);
    let blocked = inner.fold(f32::MAX, f32::min) < (a * sign).min(z * sign);
    let reach = ((x1 - x0) * 0.25).min(1.25);
    let slope = if blocked { 0.0 } else { ((z - a) * 0.5).clamp(-reach, reach) };
    let levels = b.runs.iter().map(|r| r.0).max().unwrap_or(0) as f32;
    // Move the beam out until every stem is long enough and, but for small notes, it reaches the
    // middle line.
    let least = if first.scale < 1.0 { f32::MAX } else { 2.0 * sign };
    let mut y0 = f32::MAX;
    for i in &b.chords {
        let c = &chords[*i];
        let t = (stem_x(c) - x0) / (x1 - x0).max(0.01);
        let clear = (3.0 + levels * 0.6).max(c.stem_for_strokes()) * k;
        let want = (near(c) - sign * clear) * sign;
        y0 = y0.min(want.min(least) - slope * t * sign);
    }
    let y0 = y0 * sign;
    b.y = (y0, y0 + slope);
    for i in b.chords.clone() {
        let t = (stem_x(&chords[i]) - x0) / (x1 - x0).max(0.01);
        let c = &mut chords[i];
        let heads = near(c);
        if let Some(s) = &mut c.stem {
            // Marks beyond the stem travel with its tip.
            let moved = y0 + slope * t - s.tip;
            s.tip += moved;
            c.marks.iter_mut().filter(|m| (m.2 - heads) * sign < -1.0).for_each(|m| m.2 += moved);
        }
    }
}

/// Everything that needs horizontal places: beam slopes, then what stacks outside them.
fn finish_staff(e: &mut StaffEng, xs: &[f32]) {
    for b in &mut e.beams {
        set_beam(&mut e.chords, b, |c| xs[c.col]);
    }

    // Stems of a two-note tremolo end on one line, as if beamed.
    for c in &mut e.chords {
        let long = c.stem_for_strokes();
        let up = c.up;
        let far = |c: &Chord| if up { c.heads.first() } else { c.heads.last() }.map_or(4, |h| h.pos) as f32 / 2.0;
        let near = far(c);
        let Some(o) = &mut c.other else { continue };
        let out = if up { -1.0 } else { 1.0 };
        // Heights measured outwards from here on.
        let reach = |y: f32| ((y + out * long) * out).max(2.0 * out);
        let (a, b) = (reach(near), reach(far(o)));
        let slope = (b - a).clamp(-1.25, 1.25);
        let y = a.max(b - slope);
        if let (Some(s), Some(t)) = (&mut c.stem, &mut o.stem) {
            s.tip = y * out;
            t.tip = (y + slope) * out;
        }
    }

    for c in e.chords.iter().flat_map(Chord::all) {
        e.top = e.top.min(c.top());
        e.bottom = e.bottom.max(c.bottom());
    }
    let (first, last) = smufl::lines(e.lines);
    if e.cue {
        // The rest goes on whichever side the notes leave more room.
        let ends = |f: fn(&Chord) -> f32| e.chords.iter().flat_map(Chord::all).map(f).collect::<Vec<_>>();
        let (top, bottom) = (ends(Chord::top).into_iter().fold(f32::MAX, f32::min), ends(Chord::bottom).into_iter().fold(f32::MIN, f32::max));
        // It hangs from a line of its own if that is off the staff.
        let (over, under) = ((top - 1.0).floor().min(first), (bottom + 0.4).ceil().max(last));
        let y = if first - over < under - last { over } else { under };
        e.rest_y = Some(y);
        e.top = e.top.min(y);
        e.bottom = e.bottom.max(y + 0.6);
    }
    for t in &mut e.tuplets {
        let cs = || t.chords.iter().flat_map(|i| e.chords[*i].all());
        if t.above {
            t.y = cs().map(Chord::top).fold(first - 0.3, f32::min) - 0.7;
            e.top = e.top.min(t.y - 1.2);
        } else {
            t.y = cs().map(Chord::bottom).fold(last + 0.3, f32::max) + 0.7;
            e.bottom = e.bottom.max(t.y + 1.2);
        }
    }
}
