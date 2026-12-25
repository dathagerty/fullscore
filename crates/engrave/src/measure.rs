//! Engraves one measure across all visible staves.
//!
//! Horizontal places are kept as (column, offset) pairs, where a column is an instant at which
//! something starts on any staff. Only the gaps between columns depend on justification, so an
//! engraved measure can be reused at any width.

use crate::font::music_bounds;
use crate::smufl::{self, HEAD};
use score::*;
use std::collections::HashMap;
use std::ops::Range;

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

pub struct Stem {
    pub dx: f32,
    pub base: f32,
    pub tip: f32,
    pub up: bool,
}

/// Holds no measure number: engraved measures are reused after others are inserted before them.
pub struct Chord {
    pub col: usize,
    pub staff: StaffId,
    pub voice: usize,
    pub at: Frac,
    pub dur: Dur,
    pub heads: Vec<Head>,
    pub accidentals: Vec<(char, f32, i32)>,
    /// Offset and height of each augmentation dot.
    pub dots: Vec<(f32, f32)>,
    pub ledgers: Vec<(f32, f32, f32)>,
    pub stem: Option<Stem>,
    pub flag: Option<char>,
    pub rest: Option<(char, f32)>,
    pub marks: Vec<(char, f32, f32)>,
    pub dynamic: Option<char>,
    /// Strokes through the stem, or between this chord and `other`.
    pub tremolo: u8,
    /// The second chord of a two-note tremolo, half way through the first one's time.
    pub other: Option<Box<Chord>>,
    /// Which way stems point, or would.
    pub up: bool,
    pub slur_start: bool,
    pub slur_end: bool,
    pub left: f32,
    pub right: f32,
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
        self.heads.iter().for_each(|h| y = y.min(h.pos as f32 / 2.0 - 0.5));
        self.stem.iter().for_each(|s| y = y.min(s.tip));
        self.marks.iter().for_each(|m| y = y.min(m.2 + music_bounds(m.0).min.y));
        self.rest.iter().for_each(|r| y = y.min(r.1 + music_bounds(r.0).min.y));
        self.strokes().iter().for_each(|s| y = y.min(s.1 - s.2 / 2.0));
        y
    }
    pub fn bottom(&self) -> f32 {
        let mut y = f32::MIN;
        self.heads.iter().for_each(|h| y = y.max(h.pos as f32 / 2.0 + 0.5));
        self.stem.iter().for_each(|s| y = y.max(s.tip));
        self.marks.iter().for_each(|m| y = y.max(m.2 + music_bounds(m.0).max.y));
        self.rest.iter().for_each(|r| y = y.max(r.1 + music_bounds(r.0).max.y));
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

pub struct TupletMark {
    pub chords: Range<usize>,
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

#[derive(Default)]
pub struct StaffEng {
    pub chords: Vec<Chord>,
    pub beams: Vec<Beam>,
    pub tuplets: Vec<TupletMark>,
    pub lead: Vec<Fixed>,
    /// A clef change for the next measure; `x` is measured back from the barline.
    pub tail: Vec<Fixed>,
    /// Silent: centre a whole rest.
    pub full_rest: bool,
    /// Pitches tied in from the previous measure, drawn when this measure starts a system.
    pub tied_in: Vec<(i32, bool)>,
    /// Hairpins within the measure: start, end, and the room they need between.
    hairpins: Vec<(Frac, Frac, f32)>,
    pub top: f32,
    pub bottom: f32,
}

pub struct Column {
    pub at: Frac,
    /// Distance to the next column, or the end: at least `rod`, ideally `ideal`.
    pub rod: f32,
    pub ideal: f32,
}

pub struct MeasureEng {
    pub staves: Vec<StaffEng>,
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

struct Reading {
    clef: Clef,
    key: Key,
    to_written: Interval,
}

fn reading(s: &Score, id: StaffId, m: usize, concert: bool) -> Reading {
    let (key, to_written) = s.written_key(id.part, m, concert);
    Reading { clef: s.clef_at(id, m), key, to_written }
}

pub fn engrave(s: &Score, staves: &[StaffId], concert: bool, m: usize, header: bool) -> MeasureEng {
    let info = &s.measures[m];
    let mut out: Vec<StaffEng> = Vec::with_capacity(staves.len());
    for &id in staves {
        out.push(engrave_staff(s, id, concert, m));
    }
    let (mut lead, repeat) = lead_in(s, staves, concert, m, header, &mut out);
    let tail = tail(s, staves, m, &mut out);

    // Columns: every instant where something starts.
    let half = |c: &Chord| c.at + c.dur.len() / Frac::new(2, 1);
    let mut ats: Vec<Frac> = out.iter().flat_map(|e| e.chords.iter().map(|c| c.at)).collect();
    ats.extend(out.iter().flat_map(|e| &e.chords).filter(|c| c.other.is_some()).map(half));
    ats.push(Frac::ZERO);
    ats.sort();
    ats.dedup();
    for e in &mut out {
        for c in &mut e.chords {
            c.col = ats.binary_search(&c.at).unwrap_or(0);
            let col = ats.binary_search(&half(c)).unwrap_or(0);
            c.other.iter_mut().for_each(|o| o.col = col);
        }
    }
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
    let first_left = out.iter().flat_map(|e| &e.chords).filter(|c| c.col == 0).map(|c| c.left);
    lead += first_left.fold(0.0, f32::max);
    let mut edge = vec![f32::MIN; out.len()];
    let mut x = 0.0;
    let mut starts = Vec::with_capacity(n);
    for (i, col) in cols.iter_mut().enumerate() {
        starts.push(x);
        for (e, edge) in out.iter().zip(&mut edge) {
            for c in e.chords.iter().flat_map(Chord::sides).filter(|c| c.col == i) {
                *edge = edge.max(x + c.right);
            }
        }
        let need = if i + 1 == n {
            edge.iter().copied().fold(f32::MIN, f32::max) + PAD
        } else {
            out.iter()
                .zip(&edge)
                .filter_map(|(e, edge)| {
                    let left = e.chords.iter().flat_map(Chord::sides).filter(|c| c.col == i + 1).map(|c| c.left);
                    left.reduce(f32::max).map(|l| edge + l + PAD)
                })
                .fold(f32::MIN, f32::max)
        };
        // Hairpins too short to read get more room.
        let next = ats.get(i + 1).copied().unwrap_or(info.len());
        let pins = out.iter().flat_map(|e| &e.hairpins).filter(|p| p.1 == next);
        let need = pins.fold(need, |need, p| {
            let from = ats.partition_point(|a| *a <= p.0).saturating_sub(1).min(i);
            need.max(starts[from] + p.2)
        });
        col.rod = col.rod.max(need - x);
        x += col.rod.max(col.ideal);
    }

    let mut eng = MeasureEng { staves: out, cols, lead, tail, len: info.len(), span: 1, repeat };
    let xs = eng.xs(1.0);
    for e in &mut eng.staves {
        finish_staff(e, &xs);
    }
    eng
}

/// A rest standing for several silent measures.
pub fn engrave_rests(s: &Score, staves: &[StaffId], concert: bool, ms: Range<usize>, header: bool) -> MeasureEng {
    let mut out: Vec<StaffEng> =
        staves.iter().map(|_| StaffEng { bottom: 4.0, top: -2.6, ..Default::default() }).collect();
    let (lead, repeat) = lead_in(s, staves, concert, ms.start, header, &mut out);
    let tail = tail(s, staves, ms.end - 1, &mut out);
    let cols = vec![Column { at: Frac::ZERO, rod: 8.0, ideal: 11.0 }];
    MeasureEng { staves: out, cols, lead, tail, len: s.measures[ms.start].len(), span: ms.len(), repeat }
}

fn number(n: usize, x: f32, width: f32, y: f32) -> Vec<Fixed> {
    let glyphs: Vec<(char, f32)> =
        smufl::digits(n, smufl::TIME_ZERO).map(|c| (c, music_bounds(c).max.x + 0.08)).collect();
    let total: f32 = glyphs.iter().map(|g| g.1).sum();
    let mut x = x + (width - total) / 2.0;
    glyphs
        .into_iter()
        .map(|(glyph, w)| {
            let f = Fixed { glyph, x, y, scale: 1.0 };
            x += w;
            f
        })
        .collect()
}

fn lead_in(s: &Score, staves: &[StaffId], concert: bool, m: usize, header: bool, out: &mut [StaffEng]) -> (f32, Option<f32>) {
    let info = &s.measures[m];
    let prev = m.checked_sub(1).map(|p| &s.measures[p]);
    let show_key = header || prev.is_some_and(|p| p.key != info.key);
    let show_time = prev.is_none_or(|p| p.time != info.time);
    let mut x = if header { 0.7 } else { 0.0 };
    if header {
        for (id, e) in staves.iter().zip(&mut *out) {
            let (glyph, y) = smufl::clef(s.clef_at(*id, m));
            e.lead.push(Fixed { glyph, x, y, scale: 1.0 });
            e.top = e.top.min(y + music_bounds(glyph).min.y);
        }
        x += 3.2;
    } else if show_key || show_time {
        x += 0.8;
    }
    if show_key {
        let mut widest: f32 = 0.0;
        for (id, e) in staves.iter().zip(&mut *out) {
            let r = reading(s, *id, m, concert);
            let mut fifths = r.key.fifths;
            let mut glyph = smufl::accidental(fifths.signum());
            // Going to C major, the old signature is cancelled with naturals.
            if fifths == 0 && !header && m > 0 {
                fifths = s.written_key(id.part, m - 1, concert).0.fifths;
                glyph = smufl::accidental(0);
            }
            let step = music_bounds(glyph).max.x + if glyph == smufl::accidental(0) { 0.2 } else { 0.02 };
            let mut kx = x;
            for pos in smufl::key_positions(r.clef, fifths) {
                e.lead.push(Fixed { glyph, x: kx, y: pos as f32 / 2.0, scale: 1.0 });
                kx += step;
            }
            widest = widest.max(kx - x);
        }
        if widest > 0.0 {
            x += widest + 0.7;
        }
    }
    if show_time {
        let digit_width = |n: u8| number(n.into(), 0.0, 0.0, 0.0).len() as f32 * 1.85;
        let width = digit_width(info.time.beats).max(digit_width(info.time.unit));
        for e in out.iter_mut() {
            e.lead.extend(number(info.time.beats.into(), x, width, 1.0));
            e.lead.extend(number(info.time.unit.into(), x, width, 3.0));
        }
        x += width + 0.6;
    }
    let repeat = info.repeat_start.then_some(x);
    if info.repeat_start {
        x += smufl::REPEAT;
    }
    (x + LEAD_PAD, repeat)
}

/// Announces clef changes just before the barline, and makes room for a repeat sign.
fn tail(s: &Score, staves: &[StaffId], m: usize, out: &mut [StaffEng]) -> f32 {
    let sign = if s.measures[m].repeat_end.is_some() { smufl::REPEAT } else { 0.0 };
    let mut width = sign;
    if m + 1 < s.measures.len() {
        for (id, e) in staves.iter().zip(out) {
            let next = s.clef_at(*id, m + 1);
            if next != s.clef_at(*id, m) {
                let (glyph, y) = smufl::clef(next);
                e.tail.push(Fixed { glyph, x: sign + 2.5, y, scale: 0.75 });
                width = sign + 2.9;
            }
        }
    }
    width
}

fn engrave_staff(s: &Score, id: StaffId, concert: bool, m: usize) -> StaffEng {
    let mut out = StaffEng { top: 0.0, bottom: 4.0, ..Default::default() };
    let r = reading(s, id, m, concert);
    let content = s.staff_measure(id, m);
    let top_line = r.clef.top_line();
    let both = content.voices.iter().all(|v| !v.is_empty());
    out.full_rest = content.is_silent();
    for d in &content.directions {
        let DirectionKind::Hairpin { len, .. } = d.kind else { continue };
        let end = d.at + len;
        if end <= s.measures[m].len() {
            let dynamic = |at: Frac| {
                let events = content.voices.iter().flat_map(|v| with_onsets(v));
                let here = events.filter(|(t, _)| *t == at).filter_map(|(_, e)| e.dynamic).next();
                here.map_or(0.0, |d| music_bounds(smufl::dynamic(d)).max.x / 2.0)
            };
            out.hairpins.push((d.at, end, 3.4 + dynamic(d.at) + dynamic(end)));
        }
    }

    // Accidentals depend on order of sounding across voices.
    let mut order: Vec<(Frac, usize, usize, bool)> = Vec::new();
    for (v, events) in content.voices.iter().enumerate() {
        for (i, (at, e)) in with_onsets(events).enumerate() {
            order.push((at, v, i, false));
            if !e.alternate.is_empty() {
                order.push((at + e.dur.len() / Frac::new(2, 1), v, i, true));
            }
        }
    }
    order.sort();
    let mut state: HashMap<i32, i8> = HashMap::new();
    let mut shown: HashMap<(usize, usize, bool), Vec<Pitch>> = HashMap::new();
    let tied_before = |v: usize| -> Vec<Pitch> {
        m.checked_sub(1)
            .and_then(|p| s.voice(id, p, v).last())
            .map(|e| e.notes.iter().filter(|n| n.tie).map(|n| n.pitch).collect())
            .unwrap_or_default()
    };
    for &(_, v, i, second) in &order {
        let e = &content.voices[v][i];
        let tied_in: Vec<Pitch> = if i == 0 && !second { tied_before(v) } else { vec![] };
        for n in if second { &e.alternate } else { &e.notes } {
            let p = n.pitch.transpose(r.to_written);
            let d = p.diatonic();
            let current = state.get(&d).copied().unwrap_or_else(|| r.key.alter(p.step));
            let from_tie = tied_in.contains(&n.pitch);
            if from_tie {
                out.tied_in.push((top_line - d, v == 0 && both));
            } else if p.alter != current {
                state.insert(d, p.alter);
                shown.entry((v, i, second)).or_default().push(p);
            }
        }
    }

    for (v, events) in content.voices.iter().enumerate() {
        for (i, (at, e)) in with_onsets(events).enumerate() {
            let mut show = |second| shown.remove(&(v, i, second)).unwrap_or_default();
            let (first, other) = (show(false), show(true));
            let place = (id, v, at);
            let mut c = chord(e, place, &r, both, None, &first);
            if !e.alternate.is_empty() {
                // Both stems point one way, chosen for all the notes together.
                let all = Event { notes: e.all_notes().copied().collect(), ..e.clone() };
                let up = Some(chord(&all, place, &r, both, None, &[]).up);
                c = chord(e, place, &r, both, up, &first);
                let second = Event { notes: e.alternate.clone(), ..Event::rest(e.dur) };
                c.other = Some(Box::new(chord(&second, place, &r, both, up, &other)));
                c.flag = None;
                c.other.iter_mut().for_each(|o| o.flag = None);
                c.right += if c.stem.is_some() { 1.4 } else { 2.6 };
            }
            out.chords.push(c);
        }
    }
    if both {
        separate_voices(&mut out.chords);
    }
    group_beams(&mut out, s.measures[m].time);
    group_tuplets(&mut out, content);
    out
}

/// Engraves one chord or rest, its stem pointing `up` or down if that is settled already.
fn chord(
    e: &Event,
    (staff, voice, at): (StaffId, usize, Frac),
    r: &Reading,
    both: bool,
    up: Option<bool>,
    show: &[Pitch],
) -> Chord {
    let top_line = r.clef.top_line();
    let mut c = Chord {
        col: 0,
        staff,
        voice,
        at,
        dur: e.dur,
        heads: vec![],
        accidentals: vec![],
        dots: vec![],
        ledgers: vec![],
        stem: None,
        flag: None,
        rest: None,
        marks: vec![],
        dynamic: e.dynamic.map(smufl::dynamic),
        tremolo: e.tremolo,
        other: None,
        up: voice == 0,
        slur_start: e.slur_start,
        slur_end: e.slur_end,
        left: 0.0,
        right: HEAD,
    };
    if e.is_rest() {
        let (glyph, y) = smufl::rest(e.dur.base);
        let shift = if !both { 0.0 } else if voice == 0 { -2.0 } else { 2.0 };
        c.rest = Some((glyph, y + shift));
        c.right = music_bounds(glyph).max.x;
        for i in 0..e.dur.dots {
            c.dots.push((c.right + 0.3 + i as f32 * 0.6, 1.5 + shift));
        }
        c.right += e.dur.dots as f32 * 0.7;
        return c;
    }

    // Highest first.
    let mut notes: Vec<(i32, Pitch, bool)> = e
        .notes
        .iter()
        .map(|n| (top_line - n.pitch.transpose(r.to_written).diatonic(), n.pitch, n.tie))
        .collect();
    notes.sort_by_key(|n| n.0);
    let (hi, lo) = (notes[0].0, notes[notes.len() - 1].0);
    if !both {
        c.up = up.unwrap_or(lo - 4 > 4 - hi);
    }
    let glyph = smufl::head(e.dur.base);
    let head_width = music_bounds(glyph).max.x;

    // Seconds: every other head moves to the far side of the stem.
    let mut displaced = vec![false; notes.len()];
    let from_stem: Vec<usize> = if c.up { (0..notes.len()).rev().collect() } else { (0..notes.len()).collect() };
    for w in from_stem.windows(2) {
        displaced[w[1]] = (notes[w[0]].0 - notes[w[1]].0).abs() <= 1 && !displaced[w[0]];
    }
    let shift = if c.up { head_width - smufl::STEM } else { -(head_width - smufl::STEM) };
    for (n, d) in notes.iter().zip(&displaced) {
        c.heads.push(Head { pos: n.0, dx: if *d { shift } else { 0.0 }, glyph, pitch: n.1, tie: n.2 });
    }
    let any = displaced.contains(&true);
    let (min_dx, max_dx) = (if any && !c.up { shift } else { 0.0 }, if any && c.up { shift } else { 0.0 });
    c.right = head_width + max_dx;

    // Accidentals, zigzagging into columns wherever they would collide.
    let mut show: Vec<(i32, i8)> = show.iter().map(|p| (top_line - p.diatonic(), p.alter)).collect();
    show.sort();
    let mut columns: Vec<i32> = Vec::new();
    let mut top_down = std::collections::VecDeque::from(show);
    let mut from_top = true;
    let mut left = -min_dx;
    let mut taken: Vec<(usize, i32, i8)> = Vec::new();
    while let Some((pos, alter)) = if from_top { top_down.pop_front() } else { top_down.pop_back() } {
        from_top = !from_top;
        let col = (0..)
            .find(|k| taken.iter().all(|(c, p, _)| c != k || (p - pos).abs() >= 6))
            .unwrap_or(0);
        columns.resize(columns.len().max(col + 1), 0);
        taken.push((col, pos, alter));
    }
    for k in 0..columns.len() {
        let here = taken.iter().filter(|t| t.0 == k);
        let w = here.clone().map(|t| music_bounds(smufl::accidental(t.2)).max.x).fold(0.0, f32::max);
        left += w + 0.2;
        for t in here {
            c.accidentals.push((smufl::accidental(t.2), -left, t.1));
        }
    }
    c.left = left;

    // Ledger lines.
    let over = smufl::LEDGER_OVERHANG;
    let (l0, l1) = (min_dx - over, head_width + max_dx + over);
    let lines = (hi..=-2).chain(10..=lo).filter(|p| p % 2 == 0);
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
        c.stem = Some(if c.up {
            Stem { dx: head_width - smufl::STEM / 2.0, base: base - 0.168, tip: (far - long).min(2.0), up: true }
        } else {
            Stem { dx: smufl::STEM / 2.0, base: base + 0.168, tip: (far + long).max(2.0), up: false }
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

    // Articulations go by the heads, away from the stem; fermatas and marcato always above.
    let mut near_y = if c.up { lo as f32 / 2.0 + 0.5 } else { hi as f32 / 2.0 - 0.5 };
    let mut far_y = c.stem.as_ref().map_or(hi as f32 / 2.0 - 0.5, |s| if s.up { s.tip } else { hi as f32 / 2.0 - 0.5 });
    if !c.up || both {
        far_y = far_y.min(near_y);
    }
    if let (true, None, Some((_, y, h))) = (c.up, &c.stem, c.strokes()) {
        far_y = far_y.min(y - h / 2.0);
    }
    let mut marks = e.artics.clone();
    marks.sort_by_key(|a| *a as u8);
    for a in marks {
        let above = matches!(a, Articulation::Fermata | Articulation::Marcato)
            || if both { voice == 0 } else { !c.up };
        let glyph = smufl::articulation(a, above);
        let b = music_bounds(glyph);
        let (w, h) = (b.max.x - b.min.x, b.max.y - b.min.y);
        let x = (HEAD - w) / 2.0;
        let small = matches!(a, Articulation::Staccato | Articulation::Tenuto);
        if above {
            let from = if c.up { &mut far_y } else { &mut near_y };
            let mut base = *from - 0.35;
            // Dots and dashes inside the staff belong in a space; the rest stay outside it.
            if small && base > 0.0 {
                base = base.floor() + 0.5 + h / 2.0 - if (base.floor() + 0.5 + h / 2.0) > base { 1.0 } else { 0.0 };
            } else {
                base = base.min(-0.3);
            }
            c.marks.push((glyph, x, base));
            *from = base - h;
        } else {
            let mut top = near_y + 0.35;
            if small && top < 4.0 {
                let centre = (top + h / 2.0 - 0.5).ceil() + 0.5;
                top = centre - h / 2.0;
            } else {
                top = top.max(4.3);
            }
            c.marks.push((glyph, x, top));
            near_y = top + h;
        }
    }
    c
}

/// Moves the lower voice aside where heads of both voices would collide.
fn separate_voices(chords: &mut [Chord]) {
    let split = chords.iter().position(|c| c.voice == 1).unwrap_or(chords.len());
    let (upper, lower) = chords.split_at_mut(split);
    for l in lower.iter_mut().filter(|c| c.rest.is_none()) {
        let Some(u) = upper.iter().find(|u| u.at == l.at && u.rest.is_none()) else { continue };
        let (Some(u_low), Some(l_high)) = (u.heads.last(), l.heads.first()) else { continue };
        let unison = u_low.pos == l_high.pos && u_low.glyph == l_high.glyph && u.dur.dots == l.dur.dots;
        if u_low.pos >= l_high.pos - 1 && !unison {
            let shift = if u_low.pos == l_high.pos - 1 { HEAD - smufl::STEM } else { u.right + 0.25 };
            l.heads.iter_mut().for_each(|h| h.dx += shift);
            l.dots.iter_mut().for_each(|d| d.0 += shift);
            l.ledgers.iter_mut().for_each(|x| (x.0, x.1) = (x.0 + shift, x.1 + shift));
            l.marks.iter_mut().for_each(|m| m.1 += shift);
            if let Some(s) = &mut l.stem {
                s.dx += shift;
            }
            l.right += shift;
        }
        // Accidentals of the lower voice clear those of the upper.
        if !l.accidentals.is_empty() && !u.accidentals.is_empty() {
            let clear = u.left;
            l.accidentals.iter_mut().for_each(|a| a.1 -= clear);
            l.left += clear;
        }
    }
}

fn group_beams(e: &mut StaffEng, time: TimeSig) {
    let beat = beat_len(time);
    let half = Frac::new(1, 2);
    // Plain eighths in common time are beamed by the half bar.
    let by_half = time.unit == 4 && time.beats.is_multiple_of(2);
    let unit = if time.unit >= 8 && beat.num() == 1 {
        if time.beats == 3 { time.len() } else { Frac::new(1, 4) }
    } else {
        beat
    };
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let mut open: Option<(usize, Frac, bool)> = None;
    for (i, c) in e.chords.iter().enumerate() {
        if c.heads.is_empty() || c.dur.base.flags() == 0 || c.other.is_some() {
            open = None;
            continue;
        }
        let key = (c.voice, c.at.floor_to(unit), c.dur.tuplet.is_some());
        match groups.last_mut() {
            Some(g) if open == Some(key) => g.push(i),
            _ => groups.push(vec![i]),
        }
        open = Some(key);
    }
    if by_half {
        let eighths = |g: &[usize], e: &StaffEng| {
            g.len() == 2 && g.iter().all(|i| e.chords[*i].dur == Dur::new(Base::Eighth))
        };
        let mut merged: Vec<Vec<usize>> = Vec::new();
        for g in groups {
            if let Some(last) = merged.last_mut()
                && eighths(last, e)
                && eighths(&g, e)
                && last[1] + 1 == g[0]
                && e.chords[last[0]].at.floor_to(half) == e.chords[g[0]].at.floor_to(half)
                && e.chords[last[0]].voice == e.chords[g[0]].voice
            {
                last.extend(g);
            } else {
                merged.push(g);
            }
        }
        groups = merged;
    }

    for g in groups.into_iter().filter(|g| g.len() > 1) {
        let both = e.chords.iter().any(|c| c.voice != e.chords[g[0]].voice);
        let hi = g.iter().filter_map(|i| e.chords[*i].heads.first()).map(|h| h.pos).min().unwrap_or(4);
        let lo = g.iter().filter_map(|i| e.chords[*i].heads.last()).map(|h| h.pos).max().unwrap_or(4);
        let up = if both { e.chords[g[0]].voice == 0 } else { lo - 4 > 4 - hi };
        let flags: Vec<usize> = g.iter().map(|i| e.chords[*i].dur.base.flags()).collect();
        let mut runs = Vec::new();
        for level in 0..flags.iter().copied().max().unwrap_or(0) {
            let mut i = 0;
            while i < g.len() {
                if flags[i] <= level {
                    i += 1;
                    continue;
                }
                let start = i;
                while i < g.len() && flags[i] > level {
                    i += 1;
                }
                runs.push((level, start..i, start == 0));
            }
        }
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
    let width = c.heads.first().map_or(HEAD, |h| music_bounds(h.glyph).max.x);
    let (Some(hi), Some(lo)) = (c.heads.iter().map(|h| h.pos).min(), c.heads.iter().map(|h| h.pos).max()) else {
        return;
    };
    // Displaced heads swap sides, and the chord slides so its main column stays put.
    let had = c.heads.iter().any(|h| h.dx != 0.0);
    if had {
        let shift = width - smufl::STEM;
        let mut heads: Vec<usize> = (0..c.heads.len()).collect();
        if up {
            heads.reverse();
        }
        let mut prev: Option<(i32, bool)> = None;
        for i in heads {
            let pos = c.heads[i].pos;
            let d = prev.is_some_and(|(p, was)| (p - pos).abs() <= 1 && !was);
            c.heads[i].dx = if !d { 0.0 } else if up { shift } else { -shift };
            prev = Some((pos, d));
        }
        if up {
            c.right = c.right.max(width + shift);
        } else {
            c.accidentals.iter_mut().for_each(|a| a.1 -= shift);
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
    c.stem = Some(if up {
        Stem { dx: width - smufl::STEM / 2.0, base: lo as f32 / 2.0 - 0.168, tip: (hi as f32 / 2.0 - 3.5).min(2.0), up }
    } else {
        Stem { dx: smufl::STEM / 2.0, base: hi as f32 / 2.0 + 0.168, tip: (lo as f32 / 2.0 + 3.5).max(2.0), up }
    });
}

fn group_tuplets(e: &mut StaffEng, content: &StaffMeasure) {
    let mut offset = 0;
    for events in &content.voices {
        for (r, t) in tuplet_groups(events) {
            let chords = r.start + offset..r.end + offset;
            let beamed = e.beams.iter().any(|b| b.chords.iter().copied().eq(chords.clone()));
            let ups = chords.clone().filter(|i| e.chords[*i].up && e.chords[*i].rest.is_none()).count();
            let above = ups * 2 >= chords.len();
            e.tuplets.push(TupletMark { chords, number: t.actual, y: 0.0, above, bracket: !beamed });
        }
        offset += events.len();
    }
}

/// Everything that needs horizontal places: beam slopes, then what stacks outside them.
fn finish_staff(e: &mut StaffEng, xs: &[f32]) {
    for b in &mut e.beams {
        let stem_x = |c: &Chord| xs[c.col] + c.stem.as_ref().map_or(0.0, |s| s.dx);
        let first = &e.chords[b.chords[0]];
        let last = &e.chords[b.chords[b.chords.len() - 1]];
        let (x0, x1) = (stem_x(first), stem_x(last));
        let sign = if b.up { 1.0 } else { -1.0 };
        // The head nearest the beam, as distance towards the beam.
        let near = |c: &Chord| {
            let pos = if b.up { c.heads.first() } else { c.heads.last() }.map_or(4, |h| h.pos);
            pos as f32 / 2.0
        };
        let (a, z) = (near(first), near(last));
        let inner = b.chords[1..b.chords.len() - 1].iter().map(|i| near(&e.chords[*i]) * sign);
        let blocked = inner.fold(f32::MAX, f32::min) < (a * sign).min(z * sign);
        let reach = ((x1 - x0) * 0.25).min(1.25);
        let slope = if blocked { 0.0 } else { ((z - a) * 0.5).clamp(-reach, reach) };
        let levels = b.runs.iter().map(|r| r.0).max().unwrap_or(0) as f32;
        // Move the beam out until every stem is long enough and it reaches the middle line.
        let mut y0 = f32::MAX;
        for i in &b.chords {
            let c = &e.chords[*i];
            let t = (stem_x(c) - x0) / (x1 - x0).max(0.01);
            let clear = (3.0 + levels * 0.6).max(c.stem_for_strokes());
            let want = (near(c) - sign * clear) * sign;
            y0 = y0.min(want.min(2.0 * sign) - slope * t * sign);
        }
        let y0 = y0 * sign;
        b.y = (y0, y0 + slope);
        for i in b.chords.clone() {
            let t = (stem_x(&e.chords[i]) - x0) / (x1 - x0).max(0.01);
            let c = &mut e.chords[i];
            let heads = near(c);
            if let Some(s) = &mut c.stem {
                // Marks beyond the stem travel with its tip.
                let moved = y0 + slope * t - s.tip;
                s.tip += moved;
                c.marks.iter_mut().filter(|m| (m.2 - heads) * sign < -1.0).for_each(|m| m.2 += moved);
            }
        }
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

    for c in e.chords.iter().flat_map(Chord::sides) {
        e.top = e.top.min(c.top());
        e.bottom = e.bottom.max(c.bottom());
    }
    for t in &mut e.tuplets {
        let cs = &e.chords[t.chords.clone()];
        if t.above {
            t.y = cs.iter().map(Chord::top).fold(-0.3, f32::min) - 0.7;
            e.top = e.top.min(t.y - 1.2);
        } else {
            t.y = cs.iter().map(Chord::bottom).fold(4.3, f32::max) + 0.7;
            e.bottom = e.bottom.max(t.y + 1.2);
        }
    }
}
