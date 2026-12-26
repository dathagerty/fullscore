//! Turns a score into a performance: notes in seconds, loudness as it changes, and the manner of
//! playing. Knows nothing of how sounds are made.

mod clock;
mod level;
mod manner;
mod unfold;

pub use clock::Clock;
pub use level::Curve;
pub use manner::Manner;
pub use unfold::Unfolded;

use manner::Manners;
use score::*;
pub use score::{Family, ORCHESTRAL};

/// One staff's worth of playing.
#[derive(Clone, PartialEq, Debug)]
pub struct Track {
    pub staff: StaffId,
    /// Catalog id of the instrument, and its General MIDI program. See also [`Track::sound`].
    pub instrument: String,
    pub program: u8,
    /// Whether keys are General MIDI percussion sounds, and `program` one of its kits.
    pub kit: bool,
    pub family: Family,
    /// Counts from zero among parts for the same instrument, as for second violins.
    pub desk: usize,
    /// Loudness over time in seconds.
    pub level: Curve,
}

impl Track {
    /// General MIDI program, zero-based, for a manner of playing.
    pub fn sound(&self, manner: Manner) -> u8 {
        match manner {
            _ if self.kit => self.program,
            Manner::Pizzicato => 45,
            Manner::Tremolo => 44,
            Manner::Section => 48,
            Manner::Muted if self.program == 56 => 59,
            Manner::Solo | Manner::Muted => match &self.instrument[..] {
                "violin" => 40,
                "viola" => 41,
                "cello" => 42,
                "double-bass" => 43,
                _ => self.program,
            },
        }
    }

    /// Whether held notes can swell and fade.
    pub fn sustains(&self, manner: Manner) -> bool {
        manner != Manner::Pizzicato && !self.kit && !matches!(self.family, Family::Percussion | Family::Keyboard)
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Note {
    /// Index into [`Performance::tracks`].
    pub track: usize,
    /// MIDI key number.
    pub key: u8,
    /// When it starts and is let go, in seconds.
    pub start: f64,
    pub end: f64,
    /// Added to the track's level as the note begins, as for an accent.
    pub accent: f32,
    pub manner: Manner,
}

/// A whole score, ready to be played.
#[derive(Clone, PartialEq, Debug)]
pub struct Performance {
    pub tracks: Vec<Track>,
    /// In order of starting.
    pub notes: Vec<Note>,
    /// Knows measures as played: see `order`.
    pub clock: Clock,
    /// Which measure of the score each one played is.
    pub order: Vec<usize>,
}

/// How long slurred notes go on into the next, in seconds.
const SLUR: f64 = 0.03;
/// How much softer the grace notes of a flam are than the stroke they lead to.
const FLAM: f32 = 22.0;
/// Longest a quick grace note takes, in seconds.
const GRACE: f64 = 0.09;
/// Shortest time between the strokes of a tremolo, in seconds.
const FASTEST: f64 = 0.055;

fn seconds_of(clock: &Clock, at: Frac) -> f64 {
    clock.seconds(at.to_f64())
}

/// An event with its place counted from the start of the score.
struct Placed<'a> {
    at: Frac,
    e: &'a Event,
}

impl Performance {
    pub fn new(score: &Score) -> Performance {
        Performance::of(&Unfolded::new(score))
    }

    pub fn of(unfolded: &Unfolded) -> Performance {
        let score = &unfolded.score;
        let clock = Clock::new(score);
        let sections = manner::has_sections(score);
        let mut tracks: Vec<Track> = Vec::new();
        let mut notes: Vec<Note> = Vec::new();
        for staff in score.staff_ids() {
            let part = &score.parts[staff.part];
            let i = &part.instrument;
            let desk = score.parts[..staff.part].iter().filter(|p| p.instrument.id == i.id).count();
            let track = tracks.len();
            let manners = Manners::new(unfolded, staff, sections);
            let level = Curve::new(unfolded, staff, &clock);
            for voice in 0..VOICES {
                play(score, &clock, staff, voice, track, &manners, &level, &mut notes);
            }
            tracks.push(Track {
                staff,
                instrument: i.id.clone(),
                program: i.program,
                kit: i.is_kit(),
                family: i.family,
                desk,
                level,
            });
        }
        notes.sort_by(|a, b| a.start.total_cmp(&b.start));
        Performance { tracks, notes, clock, order: unfolded.order.clone() }
    }

    /// The measure of the score being played, and whole notes since its start.
    pub fn place(&self, seconds: f64) -> (usize, f64) {
        let (played, at) = self.clock.place(seconds);
        (self.order[played.min(self.order.len() - 1)], at)
    }

    /// When a place in the score is first played. For one that never is, the next that is.
    pub fn first(&self, measure: usize, at: Frac) -> Option<f64> {
        let found = self.order.iter().position(|m| *m == measure).map(|played| (played, at));
        let later = || (0..self.order.len()).filter(|i| self.order[*i] > measure).min_by_key(|i| (self.order[*i], *i));
        let (played, at) = found.or_else(|| later().map(|played| (played, Frac::ZERO)))?;
        Some(self.clock.seconds_at(played, at))
    }

    /// When the last note has been let go, or the music written ends if that is later.
    pub fn end(&self) -> f64 {
        self.notes.iter().map(|n| n.end).fold(0.0, f64::max)
    }
}

/// A grace note with the time it is given, in seconds.
struct Quick<'a> {
    grace: &'a Grace,
    /// The event it belongs to.
    of: usize,
    start: f64,
    end: f64,
    slurred: bool,
}

/// Finds time for grace notes, and says when each event then begins and ends. An appoggiatura,
/// alone and without a stroke, falls on the beat and takes the time it is written with from its
/// note, up to half. Any others are quick, and come out of the end of the note or rest before.
fn grace_times<'a>(clock: &Clock, line: &[Placed<'a>]) -> (Vec<(f64, f64)>, Vec<Quick<'a>>) {
    let mut times: Vec<(f64, f64)> =
        line.iter().map(|p| (seconds_of(clock, p.at), seconds_of(clock, p.at + p.e.dur.len()))).collect();
    let written = |g: &Grace, of: usize| {
        let whole = (times[of].1 - times[of].0) / line[of].e.dur.len().to_f64();
        g.dur.written().to_f64() * whole
    };
    // Those on the beat: the event, and what they take.
    let mut on_beat: Vec<(usize, f64)> = Vec::new();
    // Those that are quick, by the event whose end they take.
    let mut quick: Vec<Vec<(usize, &'a Grace, bool, f64)>> = line.iter().map(|_| Vec::new()).collect();
    let mut out = Vec::new();
    for (i, p) in line.iter().enumerate() {
        let short = |g: &'a Graces| g.notes.iter().map(move |n| (i, n, g.slur, written(n, i).min(GRACE)));
        let before = &p.e.before;
        let leaning = before.notes.len() == 1 && !before.slash;
        let silence = times[i].0 - if i > 0 { times[i - 1].1 } else { 0.0 };
        if leaning {
            on_beat.push((i, written(&before.notes[0], i)));
        } else if silence > 1e-6 {
            // An empty measure is before it.
            let wanted: f64 = short(before).map(|s| s.3).sum();
            let scale = (silence / wanted.max(1e-9)).min(1.0);
            let mut start = times[i].0 - wanted * scale;
            for (of, grace, slurred, len) in short(before) {
                out.push(Quick { grace, of, start, end: start + len * scale, slurred });
                start += len * scale;
            }
        } else if i > 0 {
            quick[i - 1].extend(short(before));
        } else if !before.notes.is_empty() {
            // With nothing before it, it can only fall on the beat.
            on_beat.push((i, short(before).map(|s| s.3).sum()));
        }
        quick[i].extend(short(&p.e.after));
    }
    for (i, wanted) in on_beat {
        let g = &line[i].e.before;
        let wanted = wanted.min((times[i].1 - times[i].0) / 2.0);
        let each = wanted / g.notes.len() as f64;
        let start = times[i].0;
        out.extend(g.notes.iter().enumerate().map(|(n, grace)| {
            let start = start + each * n as f64;
            Quick { grace, of: i, start, end: start + each, slurred: g.slur }
        }));
        times[i].0 += wanted;
    }
    for (i, list) in quick.into_iter().enumerate() {
        let wanted: f64 = list.iter().map(|q| q.3).sum();
        let scale = ((times[i].1 - times[i].0) / 2.0 / wanted.max(1e-9)).min(1.0);
        let mut start = times[i].1 - wanted * scale;
        times[i].1 = start;
        for (of, grace, slurred, len) in list {
            let end = start + len * scale;
            out.push(Quick { grace, of, start, end, slurred });
            start = end;
        }
    }
    (times, out)
}

/// Plays one voice of one staff.
#[allow(clippy::too_many_arguments)]
fn play(
    score: &Score,
    clock: &Clock,
    staff: StaffId,
    voice: usize,
    track: usize,
    manners: &Manners,
    level: &Curve,
    out: &mut Vec<Note>,
) {
    let mut line: Vec<Placed> = Vec::new();
    let mut start = Frac::ZERO;
    for (m, info) in score.measures.iter().enumerate() {
        line.extend(with_onsets(score.voice(staff, m, voice)).map(|(at, e)| Placed { at: start + at, e }));
        start += info.len();
    }
    let instrument = &score.parts[staff.part].instrument;
    let key = |p: Pitch| instrument.drum(p).map_or(p.midi().clamp(0, 127) as u8, |d| d.key);
    let ends = |p: &Placed| p.at + p.e.dur.len();
    let slurred = slurred(&line);
    let (times, graces) = grace_times(clock, &line);
    for q in graces {
        let p = &line[q.of];
        // As loud as the note it belongs to, though that may be a moment later.
        let accent = level.at(seconds_of(clock, p.at)) - level.at(q.start) - if instrument.is_kit() { FLAM } else { 0.0 };
        let end = q.end + if q.slurred || slurred[q.of] { SLUR } else { 0.0 };
        let manner = manners.at(p.at);
        out.extend(q.grace.pitches.iter().map(|x| Note { track, key: key(*x), start: q.start, end, accent, manner }));
    }
    for (i, p) in line.iter().enumerate() {
        let e = p.e;
        if e.is_rest() {
            continue;
        }
        let manner = manners.at(p.at);
        let accent = accent(e);
        if e.tremolo > 0
            && let Some(strokes) = strokes(e, manner, times[i].0, times[i].1)
        {
            let (t0, t1) = times[i];
            let each = (t1 - t0) / strokes as f64;
            for n in 0..strokes {
                let side = if n % 2 == 1 && !e.alternate.is_empty() { &e.alternate } else { &e.notes };
                let at = t0 + each * n as f64;
                let accent = if n == 0 { accent } else { 0.0 };
                out.extend(side.iter().map(|x| Note { track, key: key(x.pitch), start: at, end: at + each, accent, manner }));
            }
            continue;
        }
        let manner = if e.tremolo > 0 { Manner::Tremolo } else { manner };
        for n in &e.notes {
            if i > 0 && tied_from(&line[i - 1], p, n) {
                continue;
            }
            // Hold through ties to the last note of the chain.
            let mut last = i;
            let mut held = n;
            while held.tie
                && let Some(next) = line.get(last + 1).filter(|q| q.at == ends(&line[last]) && plain(q.e))
                && let Some(same) = next.e.notes.iter().find(|x| x.pitch == n.pitch)
            {
                held = same;
                last += 1;
            }
            let t0 = times[i].0;
            let full = times[last].1 - t0;
            let len = held_for(full, line[last].e, slurred[last], manners.short(p.at));
            out.push(Note { track, key: key(n.pitch), start: t0, end: t0 + len, accent, manner });
        }
    }
}

/// Whether notes in this event may simply go on sounding from the one before.
fn plain(e: &Event) -> bool {
    e.alternate.is_empty()
}

fn tied_from(before: &Placed, here: &Placed, n: &score::Note) -> bool {
    before.at + before.e.dur.len() == here.at
        && plain(before.e)
        && plain(here.e)
        && before.e.notes.iter().any(|x| x.tie && x.pitch == n.pitch)
}

/// Which events are joined to the next by a slur. The last under one is let go like any other. A
/// slur whose end is not played, because a repeat went elsewhere, joins nothing.
fn slurred(line: &[Placed]) -> Vec<bool> {
    let mut out = vec![false; line.len()];
    let mut open = None;
    for (i, p) in line.iter().enumerate() {
        if p.e.slur_end && let Some(from) = open.take() {
            out[from..i].fill(true);
        }
        if p.e.slur_start {
            open = Some(i);
        }
    }
    out
}

fn accent(e: &Event) -> f32 {
    let mark = |a, by| if e.artics.contains(&a) { by } else { 0.0 };
    let sudden = if matches!(e.dynamic, Some(Dynamic::Sf | Dynamic::Sfz)) { 28.0 } else { 0.0 };
    f32::max(sudden, f32::max(mark(Articulation::Accent, 14.0), mark(Articulation::Marcato, 18.0)))
}

/// How long a note sounds out of the time it fills.
fn held_for(full: f64, e: &Event, slurred: bool, short: bool) -> f64 {
    let has = |a| e.artics.contains(&a);
    if has(Articulation::Staccato) || short {
        (full * 0.5).max(full.min(0.07))
    } else if slurred {
        // Lets the next note begin before this one has gone.
        full + SLUR
    } else if has(Articulation::Tenuto) || has(Articulation::Fermata) {
        full
    } else if has(Articulation::Marcato) {
        full * 0.8
    } else {
        full - (full * 0.12).min(0.06)
    }
}

/// How many separate strokes a tremolo has, or `None` to play it as one continuous sound.
fn strokes(e: &Event, manner: Manner, from: f64, to: f64) -> Option<usize> {
    let lines = e.dur.base.flags() + usize::from(e.tremolo);
    // Three or more strokes mean "as fast as possible" rather than an exact rhythm.
    let free = lines >= 3;
    if free && e.alternate.is_empty() && manner == Manner::Section {
        return None;
    }
    let measured = e.dur.written().to_f64() * f64::from(4u32 << lines.min(8));
    let fit = ((to - from) / FASTEST).floor();
    let n = if free { fit.min(measured * 2.0) } else { measured.min(fit) };
    // Two notes alternating come in pairs.
    let n = n.max(1.0) as usize;
    Some(if e.alternate.is_empty() { n } else { (n / 2 * 2).max(2) })
}
