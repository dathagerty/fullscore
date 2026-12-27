//! Turns a score into a performance: notes in seconds, loudness as it changes, and the manner of
//! playing. Knows nothing of how sounds are made.

mod clock;
mod level;
mod beats;
mod manner;
mod unfold;

pub use clock::{Clock, FASTER, SLOWER};
pub use level::{Curve, loudness};
pub use beats::{Beat, Weight};
pub use manner::{Colour, Manner};
pub use unfold::Unfolded;

use manner::Manners;
use score::*;
pub use score::{Family, ORCHESTRAL};

/// One staff's worth of playing on one instrument.
#[derive(Clone, PartialEq, Debug)]
pub struct Track {
    pub staff: StaffId,
    /// Whether it is for some of the players of a section that is divided, not for more of them.
    pub extra: bool,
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
    fn new(score: &Score, staff: StaffId, i: &Instrument, level: Curve) -> Track {
        let desk = score.parts[..staff.part].iter().filter(|p| p.instrument.id == i.id).count();
        Track { staff, extra: score.is_extra(staff), instrument: i.id.clone(), program: i.program, kit: i.is_kit(), family: i.family, desk, level }
    }

    /// General MIDI program, zero-based, for a way of playing.
    pub fn sound(&self, manner: Manner, colour: Colour) -> u8 {
        match manner {
            _ if self.kit => self.program,
            _ if colour == Colour::Muted && self.has_mute() => 59,
            Manner::Pizzicato => 45,
            Manner::Tremolo => 44,
            Manner::Section => 48,
            Manner::Solo => match &self.instrument[..] {
                "violin" => 40,
                "viola" => 41,
                "cello" => 42,
                "double-bass" => 43,
                _ => self.program,
            },
        }
    }

    /// Whether General MIDI has a sound for it with a mute, as it does for trumpets alone.
    pub fn has_mute(&self) -> bool {
        self.program == 56 && !self.kit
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
    pub colour: Colour,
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
    /// For a metronome, in order.
    pub beats: Vec<Beat>,
    /// Of each measure played.
    meters: Vec<beats::Meter>,
}

/// How long slurred notes go on into the next, in seconds.
const SLUR: f64 = 0.03;
/// How much softer the grace notes of a flam are than the stroke they lead to.
const FLAM: f32 = 22.0;
/// Longest a quick grace note takes, in seconds.
const GRACE: f64 = 0.09;
/// Shortest time between the strokes of a tremolo, in seconds.
const FASTEST: f64 = 0.055;
/// Time each note of a trill takes, in seconds, and the quick ones of a turn at most.
const TRILL: f64 = 0.075;
const TURN: f64 = 0.09;
/// Time between the notes of a spread chord, in seconds, at most.
const SPREAD: f64 = 0.055;

/// Notes that end this soon after a pedal goes down aren't caught by it, in seconds.
const LIFT: f64 = 0.05;

/// How long notes heard by themselves are held, in seconds.
const GLIMPSE: f64 = 0.5;

fn key(instrument: &Instrument, p: Pitch) -> u8 {
    instrument.drum(p).map_or(p.midi().clamp(0, 127) as u8, |d| d.key)
}

fn higher(key: u8, by: i32) -> u8 {
    (i32::from(key) + by).clamp(0, 127) as u8
}

/// When the pedal of a part is down, in seconds, in order.
fn pedals(score: &Score, clock: &Clock, part: usize) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    for staff in &score.parts[part].staves {
        let mut start = Frac::ZERO;
        for (info, here) in score.measures.iter().zip(&staff.measures) {
            for d in &here.directions {
                if let DirectionKind::Pedal { len } = d.kind {
                    out.push((seconds_of(clock, start + d.at), seconds_of(clock, start + d.at + len)));
                }
            }
            start += info.len();
        }
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}

fn seconds_of(clock: &Clock, at: Frac) -> f64 {
    clock.seconds(at.to_f64())
}

/// An event with its place counted from the start of the score.
struct Placed<'a> {
    at: Frac,
    /// The same as a place in the score.
    place: Loc,
    e: &'a Event,
}

impl Performance {
    pub fn new(score: &Score) -> Performance {
        let mut what = Performance::of(&Unfolded::new(score));
        what.join_unisons();
        what
    }

    pub fn of(unfolded: &Unfolded) -> Performance {
        let score = &unfolded.score;
        let clock = Clock::new(score);
        let sections = manner::has_sections(score);
        let mut tracks: Vec<Track> = Vec::new();
        let mut notes: Vec<Note> = Vec::new();
        for staff in score.staff_ids() {
            let part = &score.parts[staff.part];
            let instruments = part.instruments();
            let first = tracks.len();
            let who = |m: usize| {
                let instrument = part.at(m);
                let i = instruments.iter().position(|i| *i == instrument).unwrap_or(0);
                (first + i, instrument)
            };
            let manners = Manners::new(unfolded, staff, sections);
            let (level, upper) = Curve::of(unfolded, staff, &clock);
            for voice in 0..VOICES {
                // Upper voices with loudness of their own have tracks of their own.
                let (level, skip) = match &upper {
                    Some(l) if is_upper(voice) => (l, instruments.len()),
                    _ => (&level, 0),
                };
                let who = |m: usize| (who(m).0 + skip, who(m).1);
                play(score, &clock, staff, voice, &who, &manners, level, &mut notes);
            }
            for level in std::iter::once(level).chain(upper) {
                tracks.extend(instruments.iter().map(|i| Track::new(score, staff, i, level.clone())));
            }
        }
        let pedals: Vec<Vec<(f64, f64)>> = (0..score.parts.len()).map(|p| pedals(score, &clock, p)).collect();
        for n in &mut notes {
            let track = &tracks[n.track];
            let instruments = score.parts[track.staff.part].instruments();
            let held = &pedals[track.staff.part];
            if !held.is_empty() && instruments.iter().any(|i| i.id == track.instrument && i.has_pedal()) {
                // What is still down when the pedal goes down rings until it is let go.
                let caught = held.iter().find(|p| n.start < p.1 - LIFT && n.end > p.0 + LIFT && n.end < p.1);
                n.end = caught.map_or(n.end, |p| p.1);
            }
        }
        notes.sort_by(|a, b| a.start.total_cmp(&b.start));
        let meters = beats::meters(score);
        Performance { tracks, notes, order: unfolded.order.clone(), beats: beats::beats(score, &clock, &meters), meters, clock }
    }

    /// The same note for two voices or staves of one part is played by the players it has, not by twice
    /// as many: it sounds once, as loud as the louder and as long as the longer.
    fn join_unisons(&mut self) {
        const TOGETHER: f64 = 0.002;
        let loud = |n: &Note| self.tracks[n.track].level.at(n.start) + n.accent;
        let mut out: Vec<Note> = Vec::with_capacity(self.notes.len());
        for n in &self.notes {
            let recent = out.iter_mut().rev().take_while(|o| o.start > n.start - TOGETHER);
            let same = |o: &&mut Note| {
                let part = |n: &Note| self.tracks[n.track].staff.part;
                (o.key, o.manner, o.colour, part(o)) == (n.key, n.manner, n.colour, part(n)) && self.tracks[o.track].instrument == self.tracks[n.track].instrument
            };
            match { recent }.find(same) {
                Some(o) => {
                    let end = o.end.max(n.end);
                    let louder = if loud(n) > loud(o) { n } else { &*o };
                    *o = Note { start: o.start, end, ..louder.clone() };
                }
                None => out.push(n.clone()),
            }
        }
        self.notes = out;
    }

    /// Some notes by themselves for a moment, as whoever plays that staff would there, though
    /// always about as loud.
    pub fn glimpse(score: &Score, at: Loc, pitches: &[Pitch]) -> Performance {
        Performance::held(score, at, pitches, GLIMPSE)
    }

    /// The same, held for some seconds.
    pub fn held(score: &Score, at: Loc, pitches: &[Pitch], seconds: f64) -> Performance {
        let start = score.measures[..at.measure].iter().map(MeasureInfo::len).fold(Frac::ZERO, |a, b| a + b);
        let instrument = score.parts[at.staff.part].at(at.measure);
        let manners = Manners::read(score, at.staff, manner::has_sections(score), |_| None);
        let (then, family) = (start + at.at, instrument.family);
        let (manner, colour) = (manners.at(then, family), manners.colour(then, family));
        // Where a string is touched and stopped there is one sound, whichever of the two is meant.
        let chord = score.event(at).map(|e| if pitches.iter().any(|p| e.notes.iter().any(|n| n.pitch == *p)) { &e.notes[..] } else { &e.alternate[..] });
        let mut keys: Vec<u8> = pitches.iter().map(|p| instrument.heard(chord.unwrap_or_default(), *p)).map(|(p, by)| higher(key(instrument, p), by)).collect();
        keys.dedup();
        let note = |key: u8| Note { track: 0, key, start: 0.0, end: seconds, accent: 0.0, manner, colour };
        Performance {
            tracks: vec![Track::new(score, at.staff, instrument, Curve::steady(Dynamic::Mf))],
            notes: keys.into_iter().map(note).collect(),
            clock: Clock::new(score),
            order: (0..score.measures.len()).collect(),
            beats: vec![],
            meters: vec![],
        }
    }

    /// The beats to count before starting somewhere, from zero, and how long that takes.
    pub fn count_in(&self, seconds: f64) -> (Vec<Beat>, f64) {
        let (played, at) = self.clock.place(seconds);
        self.meters.get(played).map_or((vec![], 0.0), |m| beats::count_in(*m, at, self.clock.pace(seconds)))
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

    /// From when to when a passage of the score is first played, repeats in it included as far as
    /// they come before its last measure is first reached.
    pub fn passage(&self, from: (usize, Frac), to: (usize, Frac)) -> Option<(f64, f64)> {
        let first = self.order.iter().position(|m| *m == from.0)?;
        let last = first + self.order[first..].iter().position(|m| *m == to.0)?;
        let (start, end) = (self.clock.seconds_at(first, from.1), self.clock.seconds_at(last, to.1));
        (end - start > 0.1).then_some((start, end))
    }

    /// When the last note has been let go, or the music written ends if that is later.
    pub fn end(&self) -> f64 {
        self.notes.iter().map(|n| n.end).fold(0.0, f64::max)
    }
}

/// A grace note with the time it is given, in seconds.
struct Quick<'a> {
    grace: &'a Grace,
    /// The event it belongs to, and which of its graces it is.
    of: usize,
    id: GraceId,
    start: f64,
    end: f64,
    slurred: bool,
}

/// Finds time for grace notes, and says when each event then begins and ends. An appoggiatura,
/// alone and without a stroke, falls on the beat and takes the time it is written with from its
/// note, up to half. Any others are quick, and come out of the end of the note or rest before.
fn grace_times<'a>(clock: &Clock, line: &[Placed<'a>]) -> (Vec<(f64, f64)>, Vec<Quick<'a>>) {
    let mut times: Vec<(f64, f64)> =
        line.iter().map(|p| (seconds_of(clock, p.at), clock.over(p.at.to_f64(), (p.at + p.e.dur.len()).to_f64()))).collect();
    let written = |g: &Grace, of: usize| {
        let whole = (times[of].1 - times[of].0) / line[of].e.dur.len().to_f64();
        g.dur.written().to_f64() * whole
    };
    // Those on the beat: the event, and what they take.
    let mut on_beat: Vec<(usize, f64)> = Vec::new();
    // Those that are quick, by the event whose end they take, as if each began at nothing.
    let mut quick: Vec<Vec<Quick>> = line.iter().map(|_| Vec::new()).collect();
    let mut out = Vec::new();
    for (i, p) in line.iter().enumerate() {
        let short = |after: bool| {
            let g = p.e.graces(after);
            g.notes.iter().enumerate().map(move |(index, n)| {
                Quick { grace: n, of: i, id: GraceId { after, index }, start: 0.0, end: written(n, i).min(GRACE), slurred: g.slur }
            })
        };
        let before = &p.e.before;
        let leaning = before.notes.len() == 1 && !before.slash;
        let silence = times[i].0 - if i > 0 { times[i - 1].1 } else { 0.0 };
        if leaning {
            on_beat.push((i, written(&before.notes[0], i)));
        } else if silence > 1e-6 {
            // An empty measure is before it.
            let wanted: f64 = short(false).map(|q| q.end).sum();
            let scale = (silence / wanted.max(1e-9)).min(1.0);
            let mut start = times[i].0 - wanted * scale;
            for q in short(false) {
                let end = start + q.end * scale;
                out.push(Quick { start, end, ..q });
                start = end;
            }
        } else if i > 0 {
            quick[i - 1].extend(short(false));
        } else if !before.notes.is_empty() {
            // With nothing before it, it can only fall on the beat.
            on_beat.push((i, short(false).map(|q| q.end).sum()));
        }
        quick[i].extend(short(true));
    }
    for (i, wanted) in on_beat {
        let g = &line[i].e.before;
        let wanted = wanted.min((times[i].1 - times[i].0) / 2.0);
        let each = wanted / g.notes.len() as f64;
        let start = times[i].0;
        out.extend(g.notes.iter().enumerate().map(|(n, grace)| {
            let start = start + each * n as f64;
            Quick { grace, of: i, id: GraceId { after: false, index: n }, start, end: start + each, slurred: g.slur }
        }));
        times[i].0 += wanted;
    }
    for (i, list) in quick.into_iter().enumerate() {
        let wanted: f64 = list.iter().map(|q| q.end).sum();
        let scale = ((times[i].1 - times[i].0) / 2.0 / wanted.max(1e-9)).min(1.0);
        let mut start = times[i].1 - wanted * scale;
        times[i].1 = start;
        for q in list {
            let end = start + q.end * scale;
            out.push(Quick { start, end, ..q });
            start = end;
        }
    }
    (times, out)
}

/// Plays one voice of one staff. `who` says which track and instrument it is in a measure.
#[allow(clippy::too_many_arguments)]
fn play<'a>(
    score: &Score,
    clock: &Clock,
    staff: StaffId,
    voice: usize,
    who: &impl Fn(usize) -> (usize, &'a Instrument),
    manners: &Manners,
    level: &Curve,
    out: &mut Vec<Note>,
) {
    let mut line: Vec<Placed> = Vec::new();
    let mut start = Frac::ZERO;
    for (m, info) in score.measures.iter().enumerate() {
        let place = |at| Loc { staff, measure: m, voice, at };
        line.extend(with_onsets(score.voice(staff, m, voice)).map(|(at, e)| Placed { at: start + at, place: place(at), e }));
        start += info.len();
    }
    let ends = |p: &Placed| p.at + p.e.dur.len();
    let slurred = slurred(&line);
    let (times, graces) = grace_times(clock, &line);
    // Whether a grace is held into what comes next, and since when a note has been sounding that was
    // held into from graces.
    let held_on = |q: &Quick, p: Pitch| {
        let e = line[q.of].e;
        match e.grace_tie(q.id, p) {
            Some(Some(next)) => e.grace(next).is_some_and(|g| g.ornament.is_none() || g.pitches().last() != Some(p)),
            Some(None) => plain(e) && !anew(e, p),
            None => false,
        }
    };
    let since = |of: usize, id: Option<GraceId>, p: Pitch| {
        let mut before = graces.iter().filter(|q| q.of == of && id.map_or(!q.id.after, |id| q.id.after == id.after && q.id < id)).collect::<Vec<_>>();
        before.sort_by_key(|q| q.id);
        before.into_iter().rev().take_while(|q| held_on(q, p)).last().map(|q| q.start)
    };
    for q in &graces {
        let p = &line[q.of];
        let (track, instrument) = who(p.place.measure);
        // As loud as the note it belongs to, though that may be a moment later.
        let accent = level.at(seconds_of(clock, p.at)) - level.at(q.start) - if instrument.is_kit() { FLAM } else { 0.0 };
        let tied_on = q.slurred || slurred[q.of];
        // Those with nothing said about them run into what follows.
        let (accent, end) = if q.grace.artics.is_empty() {
            (accent, q.end + if tied_on { SLUR } else { 0.0 })
        } else {
            let e = Event { artics: q.grace.artics.clone(), ..Event::rest(q.grace.dur) };
            (accent + self::accent(&e), q.start + held_for(q.end - q.start, &e, tied_on, false))
        };
        let (manner, colour) = (manners.at(p.at, instrument.family), manners.colour(p.at, instrument.family));
        for x in q.grace.pitches().filter(|x| !held_on(q, *x)) {
            let mut note = |key, start, end| out.push(Note { track, key, start, end, accent, manner, colour });
            if let Some(kind) = q.grace.ornament.filter(|_| q.grace.pitches().last() == Some(x)) {
                let main = key(instrument, x);
                let near = |above| score.grace_neighbour(p.place, q.id, above).map_or(main, |n| key(instrument, n));
                for (key, from, to) in ornament(kind, main, near, instrument.is_kit() || instrument.id == "timpani", q.end - q.start, end - q.start) {
                    note(key, q.start + from, q.start + to);
                }
                continue;
            }
            note(key(instrument, x), since(q.of, Some(q.id), x).unwrap_or(q.start), end);
        }
    }
    for (i, p) in line.iter().enumerate() {
        let e = p.e;
        if e.is_rest() {
            continue;
        }
        let (track, instrument) = who(p.place.measure);
        let up = |notes: &[score::Note], p: Pitch| instrument.harmonic(notes, p);
        let key = |p: Pitch| key(instrument, p);
        let (manner, colour) = manners.of(e, p.at, instrument.family);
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
                out.extend(side.iter().filter_map(|x| {
                    let key = higher(key(x.pitch), up(side, x.pitch)?);
                    Some(Note { track, key, start: at, end: at + each, accent, manner, colour })
                }));
            }
            continue;
        }
        let manner = if e.tremolo > 0 { Manner::Tremolo } else { manner };
        for n in &e.notes {
            if i > 0 && tied_from(&line[i - 1], p, n) {
                continue;
            }
            let Some(up) = up(&e.notes, n.pitch) else { continue };
            // Hold through ties to the last note of the chain.
            let mut last = i;
            let mut held = n;
            while held.tie
                && let Some(next) = line.get(last + 1).filter(|q| q.at == ends(&line[last]) && plain(q.e) && !anew(q.e, n.pitch))
                && let Some(same) = next.e.notes.iter().find(|x| x.pitch == n.pitch)
            {
                held = same;
                last += 1;
            }
            let t0 = since(i, None, n.pitch).unwrap_or(times[i].0);
            let full = times[last].1 - t0;
            let len = held_for(full, line[last].e, slurred[last], manners.short(p.at));
            let mut note = |key: u8, from: f64, to: f64| {
                let accent = if from == t0 { accent } else { 0.0 };
                out.push(Note { track, key: higher(key, up), start: from, end: to, accent, manner, colour });
            };
            if let Some(o) = e.ornament.filter(|_| anew(e, n.pitch)) {
                let main = key(n.pitch);
                let near = |above| score.neighbour(p.place, above).map_or(main, key);
                let roll = instrument.is_kit() || instrument.id == "timpani";
                for (key, from, to) in ornament(o.kind, main, near, roll, full, len) {
                    note(key, t0 + from, t0 + to);
                }
                continue;
            }
            // How far from the top of its chord, for the one it slides to.
            let place = |notes: &[score::Note]| notes.iter().rev().position(|x| x.pitch == n.pitch);
            if line[last].e.gliss
                && let Some(next) = line.get(last + 1).filter(|q| q.at == ends(&line[last]))
                && let Some(to) = place(&line[last].e.notes).and_then(|k| next.e.notes.iter().rev().nth(k))
            {
                // Strings of a harp and keys have only the notes of the scale between. Guitars have frets.
                let fixed = matches!(instrument.family, Family::Keyboard | Family::Percussion) && !(24..40).contains(&instrument.program);
                let scale = fixed.then(|| score.measures[line[last].place.measure].key);
                let run = between(n.pitch, to.pitch, scale);
                // Others stay on the first note for half the time.
                let from = if fixed { 0.0 } else { full / 2.0 };
                let each = (full - from) / run.len() as f64;
                for (k, key) in run.into_iter().enumerate() {
                    let start = if k == 0 { 0.0 } else { from + each * k as f64 };
                    note(key, t0 + start, t0 + from + each * (k + 1) as f64);
                }
                continue;
            }
            let late = e.arpeggio.map_or(0.0, |a| {
                let n = e.notes.iter().position(|x| x.pitch == n.pitch).unwrap_or(0);
                let step = SPREAD.min(full / 2.0 / e.notes.len() as f64);
                step * if a == Arpeggio::Up { n } else { e.notes.len() - 1 - n } as f64
            });
            note(key(n.pitch), t0 + late, t0 + len.max(late + 0.03));
        }
    }
}

/// Whether a note starts afresh even if it is tied, being what an ornament is on.
fn anew(e: &Event, p: Pitch) -> bool {
    e.ornament.is_some() && e.top() == Some(p)
}

/// The keys passed on the way from one note to another: those of the scale, or all. The first is
/// included and the last is not.
fn between(from: Pitch, to: Pitch, scale: Option<Key>) -> Vec<u8> {
    let (a, b) = (from.midi(), to.midi());
    let on = |m: i32| scale.is_none_or(|k| (0..7).any(|s| (Pitch::new(Step::ALL[s], k.alter(Step::ALL[s]), 0).midi() - m).rem_euclid(12) == 0));
    let mut out = vec![a];
    let sign = (b - a).signum();
    let mut m = a + sign;
    while m != b && sign != 0 {
        if on(m) {
            out.push(m);
        }
        m += sign;
    }
    out.into_iter().map(|m| m.clamp(0, 127) as u8).collect()
}

/// The notes of an ornament: keys, and when they start and end after it does. The sign fills the
/// time `full`, of which a plain note would sound `len`. What has no note beside it is rolled.
fn ornament(kind: OrnamentKind, main: u8, near: impl Fn(bool) -> u8, roll: bool, full: f64, len: f64) -> Vec<(u8, f64, f64)> {
    let even = |n: usize, other: u8| {
        let each = full / n as f64;
        (0..n).map(|k| (if k % 2 == 0 { main } else { other }, each * k as f64, each * (k + 1) as f64)).collect::<Vec<_>>()
    };
    let around: Vec<u8> = match kind {
        OrnamentKind::Trill if roll => return even((full / FASTEST).max(1.0) as usize, main),
        // An odd number, to end on the note itself.
        OrnamentKind::Trill => return even(((full / TRILL) as usize).max(3) / 2 * 2 + 1, near(true)),
        _ if roll => vec![],
        OrnamentKind::ShortTrill => vec![main, near(true)],
        OrnamentKind::Mordent => vec![main, near(false)],
        OrnamentKind::Turn => vec![near(true), main, near(false)],
        OrnamentKind::InvertedTurn => vec![near(false), main, near(true)],
    };
    let each = if around.len() < 3 { TRILL } else { TURN }.min(full / (around.len() + 1) as f64);
    let rest = each * around.len() as f64;
    let mut out: Vec<_> = around.into_iter().enumerate().map(|(k, key)| (key, each * k as f64, each * (k + 1) as f64)).collect();
    out.push((main, rest, len.max(rest + each / 2.0)));
    out
}

/// Whether notes in this event may simply go on sounding from the one before.
fn plain(e: &Event) -> bool {
    e.alternate.is_empty()
}

fn tied_from(before: &Placed, here: &Placed, n: &score::Note) -> bool {
    before.at + before.e.dur.len() == here.at
        && plain(before.e)
        && plain(here.e)
        && !anew(here.e, n.pitch)
        && before.e.notes.iter().any(|x| x.tie && x.pitch == n.pitch)
}

/// Which events are joined to the next by a slur. The last under one is let go like any other, even
/// under a phrase mark that goes on. A slur whose end is not played, because a repeat went
/// elsewhere, joins nothing.
fn slurred(line: &[Placed]) -> Vec<bool> {
    let mut out = vec![false; line.len()];
    for phrase in [true, false] {
        let mut open = None;
        for (i, p) in line.iter().enumerate() {
            let (start, end) = p.e.slur_ends(phrase);
            if end && let Some(from) = open.take() {
                out[from..i].fill(true);
                out[i] &= phrase;
            }
            if start {
                open = Some(i);
            }
        }
    }
    // The way to another voice begins like any other slur.
    line.iter().zip(&mut out).filter(|(p, _)| !p.e.leaps.is_empty()).for_each(|(_, o)| *o = true);
    out
}

fn accent(e: &Event) -> f32 {
    let mark = |a, by| if e.artics.contains(&a) { by } else { 0.0 };
    let sudden = if e.dynamic.is_some_and(Dynamic::passes) { 28.0 } else { 0.0 };
    f32::max(sudden, [(Articulation::Staccatissimo, 6.0), (Articulation::Accent, 14.0), (Articulation::Marcato, 18.0), (Articulation::Snap, 24.0)].map(|(a, by)| mark(a, by)).into_iter().fold(0.0, f32::max))
}

/// How long a note sounds out of the time it fills.
fn held_for(full: f64, e: &Event, slurred: bool, short: bool) -> f64 {
    let has = |a| e.artics.contains(&a);
    if has(Articulation::Staccatissimo) {
        (full * 0.3).max(full.min(0.06))
    } else if has(Articulation::Staccato) || short {
        (full * 0.5).max(full.min(0.07))
    } else if slurred && !has(Articulation::Breath) {
        // Lets the next note begin before this one has gone.
        full + SLUR
    } else if has(Articulation::Tenuto) || e.artics.iter().any(|a| a.is_fermata()) {
        full
    } else if has(Articulation::Marcato) {
        full * 0.8
    } else if has(Articulation::Breath) {
        full - (full * 0.4).min(0.25)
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
