//! Standard MIDI files. Notes keep their places in the measure, and tempo marks and fermatas
//! become changes of tempo, so that a sequencer shows the same barlines as the score.

use perform::{Colour, Manner, Note, Performance, Track, Unfolded};
use score::*;
use std::collections::BTreeMap;

/// Ticks in a quarter note: divides 256th notes and the triplets of 64ths evenly.
const QUARTER: u16 = 960;
/// Ticks between steps of a swell.
const STEP: u32 = 60;
/// Every channel but the tenth, which is for drums.
const DRUMS: u8 = 9;
const CHANNELS: [u8; 15] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 10, 11, 12, 13, 14, 15];
/// Overlaps up to this many seconds are slurs, not notes held against each other.
const SLUR: f64 = 0.05;

/// Orders what happens in the same tick.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Rank {
    Release,
    Setting,
    Strike,
}

/// Writes a score as it is played, repeats included, with one track for each part after one for
/// the tempo.
pub fn to_midi(score: &Score) -> Vec<u8> {
    let unfolded = Unfolded::new(score);
    let what = Performance::of(&unfolded);
    let score = &unfolded.score;
    let ticks = |whole: f64| (whole * 4.0 * f64::from(QUARTER)).round().max(0.0) as u32;
    let mut starts = vec![Frac::ZERO];
    for m in &score.measures {
        starts.push(starts[starts.len() - 1] + m.len());
    }
    let end = ticks(starts[score.measures.len()].to_f64());
    let kit = kit(&what);

    let mut out = b"MThd\0\0\0\x06\0\x01".to_vec();
    out.extend((score.parts.len() as u16 + 1).to_be_bytes());
    out.extend(QUARTER.to_be_bytes());
    out.extend(conductor(score, &what, &starts, ticks).finish(end));
    for (part, (channel, port)) in channels(score).into_iter().enumerate() {
        let name = &score.parts[part].instrument.name;
        let mut lane = Lane::default();
        lane.text(0, 0x03, name);
        lane.text(0, 0x04, name);
        if let Some(port) = port {
            lane.meta(0, 0x21, &[port]);
        }
        play(&what, part, (channel, kit), ticks, &mut lane);
        words(&unfolded, part, |m, at| ticks((starts[m] + at).to_f64()), &mut lane);
        out.extend(lane.finish(end));
    }
    out
}

/// Writes what a part sings: each time through a repeat the next verse, if there is one.
fn words(unfolded: &Unfolded, part: usize, tick: impl Fn(usize, Frac) -> u32, lane: &mut Lane) {
    let events = unfolded.score.parts[part].staves.iter().flat_map(|s| &s.measures).flat_map(|m| m.voices.iter().flatten());
    let first = events.flat_map(|e| &e.lyrics).map(|s| usize::from(s.verse)).min().unwrap_or(0);
    for (m, original) in unfolded.order.iter().enumerate() {
        let before = unfolded.order[..m].iter().filter(|o| *o == original).count();
        let once = unfolded.order.iter().filter(|o| *o == original).count() == 1;
        for staff in &unfolded.score.parts[part].staves {
            for (at, e) in staff.measures[m].voices.iter().flat_map(|v| with_onsets(v)) {
                // Without a repeat it is the first there is, whichever verse that is said to be.
                let verse = e.lyrics.iter().rfind(|s| usize::from(s.verse) <= before + first);
                let Some(s) = verse.or(e.lyrics.first().filter(|_| once)) else { continue };
                let end = if s.follow == Follow::Hyphen { "-" } else { " " };
                lane.meta(tick(m, at), 0x05, format!("{}{end}", s.text.replace(ELISION, " ")).as_bytes());
            }
        }
    }
}

/// The kit for all unpitched parts, as they share a channel. The one for orchestras is only good if
/// nothing is played that it has other sounds for.
fn kit(what: &Performance) -> u8 {
    let fine = |t: &Track| t.program == ORCHESTRAL;
    let same = |n: &Note| !(27..=34).contains(&n.key) && !(41..=53).contains(&n.key);
    let mut notes = what.notes.iter().filter(|n| what.tracks[n.track].kit);
    let all = notes.all(|n| fine(&what.tracks[n.track]) && same(n));
    if all { ORCHESTRAL } else { 0 }
}

/// A channel for each part and, when there are more parts than channels, a port. Players that know
/// nothing of ports then hear some parts share a channel, so those that share are the ones that
/// lose least by it: desks of one instrument, then its relatives, and strings last, because they
/// change their sound for plucking.
fn channels(score: &Score) -> Vec<(u8, Option<u8>)> {
    let parts = &score.parts;
    let cost = |a: usize, b: usize| {
        let (a, b) = (&parts[a].instrument, &parts[b].instrument);
        let plucks = u8::from(a.family == Family::Strings || b.family == Family::Strings);
        match (a.id == b.id, a.program == b.program) {
            (true, _) => plucks * 2,
            (_, true) => 1 + plucks * 2,
            _ => 4 + plucks,
        }
    };
    // Groups of parts, each kept in order and known by its first.
    let mut groups: Vec<Vec<usize>> = (0..parts.len()).filter(|p| !parts[*p].instruments().iter().all(|i| i.is_kit())).map(|p| vec![p]).collect();
    let many = groups.len() > CHANNELS.len();
    while groups.len() > CHANNELS.len() {
        let pairs = (0..groups.len()).flat_map(|a| (a + 1..groups.len()).map(move |b| (a, b)));
        let Some((a, b)) = pairs.min_by_key(|&(a, b)| cost(groups[a][0], groups[b][0])) else { break };
        let joined = groups.remove(b);
        groups[a].extend(joined);
    }
    let mut out = vec![(DRUMS, many.then_some(0)); parts.len()];
    for (group, channel) in groups.iter().zip(CHANNELS) {
        for (port, part) in group.iter().enumerate() {
            out[*part] = (channel, many.then_some(port.min(127) as u8));
        }
    }
    out
}

/// Everything that concerns all parts: title, tempo, time and key signatures, rehearsal marks.
fn conductor(score: &Score, what: &Performance, starts: &[Frac], ticks: impl Fn(f64) -> u32) -> Lane {
    let mut lane = Lane::default();
    lane.text(0, 0x03, &score.header.title);
    if !score.header.composer.is_empty() {
        lane.text(0, 0x01, &score.header.composer);
    }
    for (whole, seconds) in what.clock.speeds() {
        // Three bytes hold up to 16.7 seconds for a quarter note.
        let micros = (seconds * 250_000.0).round().clamp(1.0, f64::from(0xFF_FFFF)) as u32;
        lane.meta(ticks(whole), 0x51, &micros.to_be_bytes()[1..]);
    }
    let (mut time, mut key) = (None, None);
    for (m, info) in score.measures.iter().enumerate() {
        let at = ticks(starts[m].to_f64());
        let signature = signature(info);
        if time.replace(signature) != Some(signature) {
            let (beats, power) = signature;
            // A click every quarter note, or every dotted quarter in 6/8 and the like.
            let click = if power == 3 && beats % 3 == 0 { 36 } else { 24 };
            lane.meta(at, 0x58, &[beats, power, click, 8]);
        }
        if key.replace(info.key) != Some(info.key) {
            lane.meta(at, 0x59, &[info.key.fifths.clamp(-7, 7) as u8, 0]);
        }
        for t in info.paces() {
            let text = match &t.kind {
                Pace::Mark(t) => &t.text,
                Pace::Back(text) | Pace::Gradual(Gradual { text, .. }) => text,
            };
            if !text.is_empty() {
                lane.text(ticks((starts[m] + t.at).to_f64()), 0x01, text);
            }
        }
        if let Some(r) = &info.rehearsal {
            lane.text(at, 0x06, r);
        }
    }
    lane
}

/// Beats, and the power of two they are fractions of. Short measures such as pickups get a
/// signature of their own length, or every barline after them would be out of place.
fn signature(info: &MeasureInfo) -> (u8, u8) {
    let unit = i64::from(info.time.unit.max(1));
    let len = info.len();
    let den = len.den().max(unit);
    let beats = len.num() * (den / len.den());
    if den.count_ones() == 1 && den <= 128 && (1..=255).contains(&beats) {
        (beats as u8, den.trailing_zeros() as u8)
    } else {
        (info.time.beats, unit.ilog2() as u8)
    }
}

/// Writes one part. Loudness is in how hard notes are struck; those held while it changes are
/// struck for the loudest moment and turned down (controller 11) around it.
fn play(what: &Performance, part: usize, (channel, kit): (u8, u8), ticks: impl Fn(f64) -> u32, lane: &mut Lane) {
    let track = |n: &Note| -> &Track { &what.tracks[n.track] };
    let notes: Vec<&Note> = what.notes.iter().filter(|n| track(n).staff.part == part).collect();
    let tick = |seconds: f64| ticks(what.clock.whole(seconds));
    let sound_of = |n: &Note| if track(n).kit { kit } else { track(n).sound(n.manner, n.colour) };
    // Pitched instruments of a player who has both go to the part's channel, and kits to the drums'.
    let on = |t: &Track| if t.kit { DRUMS } else { channel };
    let (mut sound, mut turned) = ([None; 16], [None; 16]);
    let mut turn = |lane: &mut Lane, channel: u8, at: u32, to: u8| {
        if turned[usize::from(channel)].replace(to) != Some(to) {
            lane.add(at, Rank::Setting, vec![0xB0 | channel, 11, to]);
        }
    };
    if let Some(t) = notes.first().map(|n| track(n)).or(what.tracks.iter().find(|t| t.staff.part == part)) {
        let first = notes.first().map_or_else(|| if t.kit { kit } else { t.sound(Manner::Solo, Colour::Plain) }, |n| sound_of(n));
        lane.add(0, Rank::Setting, vec![0xC0 | on(t), first]);
        sound[usize::from(on(t))] = Some(first);
        turn(lane, on(t), 0, 127);
    }
    // When each key now down will be let go.
    let mut down: BTreeMap<(u8, u8), (u32, u32)> = BTreeMap::new();
    let mut spans: Vec<((u8, u8), u32, u32, u8)> = Vec::new();
    let mut i = 0;
    while i < notes.len() {
        // Notes that sound together swell together.
        let first = notes[i];
        let held = track(first).sustains(first.manner);
        let (channel, program) = (on(track(first)), sound_of(first));
        let mut until = first.end;
        let mut j = i + 1;
        while let Some(n) = notes.get(j)
            && n.manner == first.manner
            && (on(track(n)), sound_of(n)) == (channel, program)
            && (n.start == first.start || held && n.start < until - SLUR)
        {
            until = until.max(n.end);
            j += 1;
        }
        let group = &notes[i..j];
        i = j;
        let level = &track(first).level;
        let (from, to) = (tick(first.start), tick(until));
        if sound[usize::from(channel)].replace(program) != Some(program) {
            lane.add(from, Rank::Setting, vec![0xC0 | channel, program]);
        }
        let mut loudest = None;
        if held {
            let every = f64::from(STEP) / 4.0 / f64::from(QUARTER);
            let start = what.clock.whole(first.start);
            let steps = (to - from).div_ceil(STEP);
            let curve: Vec<(u32, f32)> = (0..steps)
                .map(|s| (from + s * STEP, level.at(what.clock.seconds(start + f64::from(s) * every))))
                .collect();
            let peak = curve.iter().map(|c| c.1).fold(1.0, f32::max);
            for (at, l) in curve {
                turn(lane, channel, at, (l / peak * 127.0).round().clamp(1.0, 127.0) as u8);
            }
            loudest = Some(peak);
        } else {
            turn(lane, channel, from, 127);
        }
        for n in group {
            // One channel can only be turned one way at a time, so voices of another loudness are
            // struck as much harder or softer as they are where they begin.
            let own = track(n).level.at(n.start);
            let l = loudest.map_or(own, |peak| if n.track == first.track { peak } else { peak * own / level.at(n.start).max(1.0) }) + n.accent;
            let velocity = l.round().clamp(1.0, 127.0) as u8;
            let (start, mut end) = (tick(n.start), tick(n.end).max(tick(n.start) + 1));
            // A key can't be pressed twice: it is let go first, or already sounds.
            if let Some(&(began, ends)) = down.get(&(channel, n.key))
                && ends > start
            {
                let before = spans.iter_mut().rev().find(|s| s.0 == (channel, n.key) && s.1 == began);
                if let Some(s) = before {
                    if began == start {
                        s.2 = ends.max(end);
                        s.3 = s.3.max(velocity);
                        down.insert((channel, n.key), (start, s.2));
                        continue;
                    }
                    s.2 = start;
                }
                end = end.max(ends);
            }
            down.insert((channel, n.key), (start, end));
            spans.push(((channel, n.key), start, end, velocity));
        }
    }
    for ((channel, key), start, end, velocity) in spans {
        lane.add(start, Rank::Strike, vec![0x90 | channel, key, velocity]);
        lane.add(end, Rank::Release, vec![0x80 | channel, key, 64]);
    }
}

/// One track, in any order until it is finished.
#[derive(Default)]
struct Lane(Vec<(u32, Rank, Vec<u8>)>);

impl Lane {
    fn add(&mut self, at: u32, rank: Rank, bytes: Vec<u8>) {
        self.0.push((at, rank, bytes));
    }
    fn meta(&mut self, at: u32, kind: u8, body: &[u8]) {
        let mut bytes = vec![0xFF, kind];
        number(body.len() as u32, &mut bytes);
        bytes.extend(body);
        self.add(at, Rank::Setting, bytes);
    }
    /// Many programs read text as plain ASCII and make nonsense of music's own signs.
    fn text(&mut self, at: u32, kind: u8, text: &str) {
        self.meta(at, kind, text.replace('♭', "b").replace('♯', "#").replace('♮', "").as_bytes());
    }
    fn finish(mut self, end: u32) -> Vec<u8> {
        self.0.sort_by_key(|e| (e.0, e.1));
        let end = end.max(self.0.last().map_or(0, |e| e.0));
        self.add(end, Rank::Strike, vec![0xFF, 0x2F, 0]);
        let mut body = Vec::new();
        let mut now = 0;
        for (at, _, bytes) in self.0 {
            number(at - now, &mut body);
            body.extend(bytes);
            now = at;
        }
        [&b"MTrk"[..], &(body.len() as u32).to_be_bytes(), &body].concat()
    }
}

/// Seven bits to a byte, highest first, all but the last marked.
fn number(n: u32, out: &mut Vec<u8>) {
    for shift in [28, 21, 14, 7] {
        if n >> shift > 0 {
            out.push((n >> shift & 0x7F) as u8 | 0x80);
        }
    }
    out.push((n & 0x7F) as u8);
}
