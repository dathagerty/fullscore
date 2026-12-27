//! Reading MIDI files. They say when keys go down and up, so rhythm, voices and hands have to be
//! found again, as for what is recorded in the app.

use crate::midi_said::{Sung, dynamics, fit, syllables, varies};
use crate::read::{Import, ImportError, recognise};
use score::*;
use std::collections::BTreeMap;

const DRUMS: u8 = 9;
/// Most measures a file may have.
const LONGEST: usize = 10_000;
/// A change of tempo this small isn't one.
const SAME: f64 = 0.04;
/// Middle C, which parts the hands of a pianist.
const MIDDLE: u8 = 60;

struct Heard {
    /// In whole notes from the start.
    at: f64,
    what: What,
}

enum What {
    /// Channel, key and how hard.
    Down(u8, u8, u8),
    Up(u8, u8),
    Program(u8, u8),
    /// How far a channel is turned up while it plays.
    Swell(u8, u8),
    Name(String),
    Marker(String),
    /// Words, with the spaces around them.
    Lyric(String),
    Text(String),
    /// Seconds a quarter note takes.
    Tempo(f64),
    Time(u8, u8),
    Key(i8),
}

/// One player: a channel of a track.
struct Line {
    track: usize,
    channel: u8,
    name: Option<String>,
    program: Option<u8>,
    struck: Vec<Struck>,
    /// When notes are struck, and how loud that is.
    loud: Vec<(f64, f32)>,
}

struct Player {
    instrument: Instrument,
    hands: Vec<Vec<Struck>>,
    tracks: Vec<usize>,
    loud: Vec<(f64, f32)>,
}

fn bad(why: &str) -> ImportError {
    ImportError::NotMidi(why.into())
}

pub fn is_midi(bytes: &[u8]) -> bool {
    bytes.starts_with(b"MThd")
}

/// Reads a MIDI file, with one part for each channel of each track.
pub fn from_midi(bytes: &[u8]) -> Result<Import, ImportError> {
    let tracks = tracks(bytes)?;
    let everyone = || tracks.iter().flatten();
    let latest = everyone().map(|h| h.at).fold(0.0, f64::max);
    let measures = measures(&tracks, latest)?;
    let starts: Vec<f64> = measures.iter().scan(Frac::ZERO, |at, m| {
        let start = *at;
        *at += m.len();
        Some(start.to_f64())
    }).collect();

    let mut lines: Vec<Line> = Vec::new();
    let mut lost: BTreeMap<&str, usize> = BTreeMap::new();
    for (i, t) in tracks.iter().enumerate() {
        lines.extend(players(t, i));
    }
    if lines.is_empty() {
        return Err(bad("there are no notes in it"));
    }
    let (finest, exact) = finest(&lines);

    let mut parts: Vec<Player> = Vec::new();
    // Two tracks for the same instrument, when they are all there is or are called hands.
    let pair = lines.len() == 2 && lines[0].name == lines[1].name;
    for l in lines {
        let hand = l.name.as_ref().is_some_and(|n| {
            let n = n.to_lowercase();
            n.split(|c: char| !c.is_alphanumeric()).any(|w| ["left", "lh", "bass", "lower", "down", "links", "gauche", "sinistra"].contains(&w))
        });
        let instrument = l.instrument();
        let staves = instrument.clefs.len();
        // A piece for piano often has a track for each hand.
        if staves > 1
            && let Some(p) = parts.last_mut()
            && p.instrument.id == instrument.id
            && (pair || hand || p.instrument.name == instrument.name && l.program.is_some())
            && p.hands.len() == 1
            && middle(&p.hands[0]) > middle(&l.struck)
        {
            p.hands.push(l.struck);
            p.tracks.push(l.track);
            p.loud.extend(l.loud);
            continue;
        }
        parts.push(Player { instrument, hands: vec![l.struck], tracks: vec![l.track], loud: l.loud });
    }
    for Player { instrument, hands, .. } in &mut parts {
        if instrument.clefs.len() > 1 && hands.len() == 1 {
            let (right, left) = hands[0].iter().partition(|n| n.key >= MIDDLE);
            *hands = vec![right, left];
        }
    }

    let mut score = Score::new("", parts.iter().map(|p| p.instrument.clone()).collect(), measures.len(), TimeSig::new(4, 4), Key::new(0));
    score.measures = measures;
    if let Some(last) = score.measures.last_mut() {
        last.barline = Barline::Final;
    }
    // A track without notes at the start is for what concerns everyone, and named after the piece.
    if let Some(first) = tracks.first().filter(|t| tracks.len() > 1 && !t.iter().any(|h| matches!(h.what, What::Down(..)))) {
        let name = first.iter().find_map(|h| if let What::Name(n) = &h.what { Some(n.clone()) } else { None });
        score.header.title = name.unwrap_or_default();
    }
    for h in everyone() {
        if let What::Marker(text) = &h.what
            && let Some(m) = starts.iter().position(|s| (s - h.at).abs() < 0.01)
        {
            score.measures[m].rehearsal = Some(text.clone());
        }
    }
    tempos(&tracks, &starts, &mut score);

    let mut doc = Document::new(score);
    let mut unknown = 0;
    doc.edit(|t| for (part, Player { instrument, hands, .. }) in parts.iter().enumerate() {
        let sounds = |k: u8| instrument.kit.iter().find(|d| d.key == k).map(|d| d.at);
        for (staff, struck) in hands.iter().enumerate() {
            if instrument.is_kit() {
                unknown += struck.iter().filter(|n| sounds(n.key).is_none()).count();
            }
            let pitch = |s: &Score, m: usize, k: u8| {
                if instrument.is_kit() { sounds(k) } else { Some(Pitch::from_midi(k.into(), s.measures[m].key)) }
            };
            // A drummer's strokes only last as long as it takes to the next.
            let all = if instrument.is_kit() { [struck.clone(), vec![], vec![], vec![]] } else { voices(struck) };
            for (voice, struck) in all.iter().enumerate() {
                t.write_take(StaffId { part, staff }, voice, 0, struck, finest, &pitch);
            }
        }
    });
    for (i, t) in tracks.iter().enumerate() {
        let sung = syllables(&said(t));
        let missed = if sung.is_empty() { 0 } else { sing(&mut doc, &parts, i, &sung) };
        *lost.entry("syllables of lyrics").or_default() += missed;
    }
    // Where everybody plays as loud throughout, nobody thought about it.
    let meant = |p: &Player| p.instrument.id != "drum-set";
    if parts.iter().any(|p| meant(p) && varies(&p.loud)) {
        for (part, p) in parts.iter().enumerate().filter(|p| meant(p.1)) {
            shade(&mut doc, part, &p.loud);
        }
    }
    lost.insert("percussion sounds this instrument lacks", unknown);
    if !exact {
        lost.insert("the rhythm of notes played freely, which is only a guess", 1);
    }
    let score = doc.score().clone();
    score.check().map_err(|e| bad(&e.to_string()))?;
    let lost = lost.into_iter().filter(|l| l.1 > 0).map(|(what, n)| if n == 1 { what.into() } else { format!("{what} ({n})") }).collect();
    Ok(Import { score, lost })
}

/// The words of a track. Karaoke files have them as plain text, new lines beginning with a slash.
fn said(track: &[Heard]) -> Vec<(f64, String)> {
    let lyrics: Vec<(f64, String)> = track.iter().filter_map(|h| if let What::Lyric(t) = &h.what { Some((h.at, t.clone())) } else { None }).collect();
    if !lyrics.is_empty() {
        return lyrics;
    }
    let texts = track.iter().filter_map(|h| if let What::Text(t) = &h.what { Some((h.at, t.clone())) } else { None });
    let texts: Vec<(f64, String)> = texts.filter(|t| !t.1.starts_with('@')).collect();
    let lines = texts.iter().filter(|t| t.1.starts_with(['/', '\\'])).count();
    if lines > 1 { texts } else { vec![] }
}

/// Every chord of a part that isn't tied to the one before, from the top staff down, with its place
/// in whole notes from the start.
fn onsets(s: &Score, part: usize) -> Vec<(f64, Loc)> {
    let mut out = Vec::new();
    for staff in 0..s.parts[part].staves.len() {
        for voice in 0..VOICES {
            let (mut start, mut held) = (Frac::ZERO, false);
            for (measure, info) in s.measures.iter().enumerate() {
                for (at, e) in with_onsets(s.voice(StaffId { part, staff }, measure, voice)) {
                    if !e.is_rest() && !held {
                        out.push(((start + at).to_f64(), Loc { staff: StaffId { part, staff }, measure, voice, at }));
                    }
                    held = e.notes.iter().any(|n| n.tie);
                }
                start += info.len();
            }
        }
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}

/// The nearest to a moment of what is in order, if it is near at all. Of several, the first.
fn nearest(all: &[(f64, Loc)], at: f64) -> Option<(f64, Loc)> {
    let i = all.partition_point(|o| o.0 < at);
    let after = all.get(i);
    let before = i.checked_sub(1).map(|b| &all[all.partition_point(|o| o.0 < all[b].0)]);
    let best = before.into_iter().chain(after).min_by(|a, b| (a.0 - at).abs().total_cmp(&(b.0 - at).abs()))?;
    ((best.0 - at).abs() < 0.07).then_some(*best)
}

/// Puts a track's words to the notes they go with best, those of the track if it has any. Says how
/// many syllables had none.
fn sing(doc: &mut Document, parts: &[Player], track: usize, sung: &[Sung]) -> usize {
    let own = parts.iter().any(|p| p.tracks.contains(&track));
    let fits = |p: &Player| {
        let mut downs: Vec<f64> = p.hands.iter().flatten().map(|n| n.down).collect();
        downs.sort_by(f64::total_cmp);
        fit(sung, &downs)
    };
    let may = parts.iter().enumerate().filter(|(_, p)| !p.instrument.is_kit() && (!own || p.tracks.contains(&track)));
    let mut best = (0.1, None);
    for (i, p) in may {
        let f = fits(p);
        if f > best.0 {
            best = (f, Some(i));
        }
    }
    let Some(part) = best.1 else { return sung.len() };
    let mut free = onsets(doc.score(), part);
    let mut missed = 0;
    doc.edit(|t| for s in sung {
        match nearest(&free, s.at) {
            Some((at, loc)) if t.set_syllable(loc, 0, Some((&s.text, s.follow))) => free.retain(|o| o.0 != at),
            _ => missed += 1,
        }
    });
    missed
}

/// Marks how loud a part is.
fn shade(doc: &mut Document, part: usize, loud: &[(f64, f32)]) {
    let all = onsets(doc.score(), part);
    let top = StaffId { part, staff: 0 };
    let places = |at: f64| nearest(&all, at);
    let turns: Vec<_> = dynamics(loud).into_iter().filter_map(|t| Some((places(t.at)?.1, t))).collect();
    doc.edit(|x| {
        for (loc, t) in turns {
            if let Some((at, shape)) = t.from
                && let Some((_, from)) = places(at)
            {
                let len = x.score().between((from.measure, from.at), (loc.measure, loc.at));
                if len > Frac::ZERO {
                    x.add_direction(top, from.measure, Direction::new(from.at, DirectionKind::Hairpin { words: None, shape, len }));
                }
            }
            // Between the staves, whichever hand plays.
            if loc.staff == top {
                x.set_dynamic(loc, Some(t.to));
            } else {
                x.add_direction(top, loc.measure, Direction::new(loc.at, DirectionKind::Dynamic(t.to)));
            }
        }
    });
}

/// What happens in each track, in order.
fn tracks(bytes: &[u8]) -> Result<Vec<Vec<Heard>>, ImportError> {
    if !is_midi(bytes) || bytes.len() < 14 {
        return Err(bad("it doesn't start as one does"));
    }
    let two = |at: usize| u16::from_be_bytes([bytes[at], bytes[at + 1]]);
    let division = two(12);
    if division == 0 || division & 0x8000 != 0 {
        return Err(bad("it counts time in frames of film, not in beats"));
    }
    let whole = f64::from(division) * 4.0;
    let head = u32::from_be_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
    let mut rest = bytes.get(8usize.saturating_add(head)..).unwrap_or_default();
    let mut out = Vec::new();
    while rest.len() >= 8 {
        let len = u32::from_be_bytes([rest[4], rest[5], rest[6], rest[7]]) as usize;
        // One that was cut off is read as far as it goes.
        let body = &rest[8..len.saturating_add(8).min(rest.len())];
        if rest.starts_with(b"MTrk") {
            out.push(track(body, whole));
        }
        rest = &rest[8 + body.len()..];
    }
    Ok(out)
}

fn track(body: &[u8], whole: f64) -> Vec<Heard> {
    let mut out = Vec::new();
    let mut bytes = body.iter().copied();
    let (mut ticks, mut status) = (0u64, 0u8);
    // Stops at the first thing that makes no sense.
    let mut next = || -> Option<()> {
        ticks += u64::from(number(&mut bytes)?);
        let at = ticks as f64 / whole;
        let mut first = bytes.next()?;
        if first >= 0x80 {
            status = first;
            if first < 0xF0 {
                first = bytes.next()?;
            }
        }
        let channel = status & 0x0F;
        let what = match status {
            0xFF => {
                let kind = bytes.next()?;
                let len = number(&mut bytes)? as usize;
                let body: Vec<u8> = bytes.by_ref().take(len).collect();
                let words = || String::from_utf8(body.clone()).unwrap_or_else(|_| body.iter().map(|b| char::from(*b)).collect());
                let text = || words().trim().to_string();
                match (kind, &body[..]) {
                    (0x2F, _) => return None,
                    (0x03, _) => Some(What::Name(text())),
                    (0x01, _) => Some(What::Text(words())),
                    (0x05, _) => Some(What::Lyric(words())),
                    (0x06, _) => (1..=40).contains(&text().chars().count()).then(|| What::Marker(text())),
                    (0x51, [a, b, c]) => ([*a, *b, *c] != [0; 3]).then(|| What::Tempo(f64::from(u32::from_be_bytes([0, *a, *b, *c])) / 1e6)),
                    (0x58, [beats, power, ..]) => Some(What::Time(*beats, *power)),
                    (0x59, [fifths, ..]) => Some(What::Key(*fifths as i8)),
                    _ => None,
                }
            }
            0xF0..=0xFE => {
                let len = number(&mut bytes)? as usize;
                bytes.by_ref().take(len).for_each(drop);
                None
            }
            0xC0..=0xCF => Some(What::Program(channel, first & 0x7F)),
            0xD0..=0xDF => None,
            0x80..=0xEF => {
                let second = bytes.next()?;
                match status >> 4 {
                    9 if second > 0 => Some(What::Down(channel, first & 0x7F, second & 0x7F)),
                    11 if first == 11 => Some(What::Swell(channel, second & 0x7F)),
                    8 | 9 => Some(What::Up(channel, first & 0x7F)),
                    _ => None,
                }
            }
            _ => return None,
        };
        out.extend(what.map(|what| Heard { at, what }));
        Some(())
    };
    while next().is_some() {}
    out
}

fn number(bytes: &mut impl Iterator<Item = u8>) -> Option<u32> {
    let mut n = 0u32;
    for _ in 0..4 {
        let b = bytes.next()?;
        n = n << 7 | u32::from(b & 0x7F);
        if b < 0x80 {
            return Some(n);
        }
    }
    None
}

/// The channels of a track that play anything.
fn players(track: &[Heard], index: usize) -> Vec<Line> {
    let name = track.iter().find_map(|h| if let What::Name(n) = &h.what { Some(n.clone()) } else { None }).filter(|n| !n.is_empty());
    // They have no flats, so instruments are "in Bb".
    let name = name.map(|n| ["Ab", "Bb", "Db", "Eb"].iter().fold(n, |n, f| n.replace(&format!("in {f}"), &format!("in {}♭", &f[..1]))));
    let mut out: BTreeMap<u8, Line> = BTreeMap::new();
    let mut programs: BTreeMap<u8, u8> = BTreeMap::new();
    let mut down: BTreeMap<(u8, u8), f64> = BTreeMap::new();
    let mut swells: BTreeMap<u8, u8> = BTreeMap::new();
    let mut loud: BTreeMap<u8, Vec<(f64, f32, u8)>> = BTreeMap::new();
    let mut end = 0.0;
    let mut strike = |channel: u8, key: u8, down: f64, up: f64, programs: &BTreeMap<u8, u8>| {
        let line = || Line { track: index, channel, name: None, program: programs.get(&channel).copied(), struck: vec![], loud: vec![] };
        out.entry(channel).or_insert_with(line).struck.push(Struck { key, down, up: up.max(down + 1e-3) });
    };
    for h in track {
        end = h.at;
        match h.what {
            What::Program(channel, program) => drop(programs.insert(channel, program)),
            What::Swell(channel, to) => drop(swells.insert(channel, to)),
            What::Down(channel, key, hard) => {
                loud.entry(channel).or_default().push((h.at, f32::from(hard), swells.get(&channel).copied().unwrap_or(127)));
                // Pressed again without having been let go.
                if let Some(before) = down.insert((channel, key), h.at) {
                    strike(channel, key, before, h.at, &programs);
                }
            }
            What::Up(channel, key) => {
                if let Some(before) = down.remove(&(channel, key)) {
                    strike(channel, key, before, h.at, &programs);
                }
            }
            _ => {}
        }
    }
    for ((channel, key), before) in down {
        strike(channel, key, before, end, &programs);
    }
    let alone = out.len() == 1;
    let loud = |channel: u8| {
        let all = loud.get(&channel).map(Vec::as_slice).unwrap_or_default();
        // Some are turned down throughout, to be in balance.
        let most = all.iter().map(|l| l.2).max().unwrap_or(127).max(1);
        all.iter().map(|(at, hard, swell)| (*at, hard * f32::from(*swell) / f32::from(most))).collect()
    };
    out.into_values().map(|l| Line { name: name.clone().filter(|_| alone), loud: loud(l.channel), ..l }).collect()
}

fn middle(struck: &[Struck]) -> f64 {
    struck.iter().map(|n| f64::from(n.key)).sum::<f64>() / struck.len().max(1) as f64
}

impl Line {
    /// Whether only one note is ever held at a time, but for what a slur takes.
    fn is_line(&self) -> bool {
        self.struck.windows(2).all(|n| n[1].down - n[0].down > 0.01 && n[0].up - n[1].down < 0.02)
    }

    fn instrument(&self) -> Instrument {
        let kit = self.channel == DRUMS;
        let name = self.name.clone().unwrap_or_default();
        let known = recognise(&name, self.program, Interval::UNISON, kit);
        let id = if known.exact {
            known.id
        } else if kit {
            "drum-set".into()
        } else {
            usual(self.program.unwrap_or(0), middle(&self.struck)).into()
        };
        let mut found = instrument(&id).or_else(|| instrument("piano")).expect("there is a piano");
        // One with only a few sounds may be a name for more.
        let lacks = |i: &Instrument| self.struck.iter().filter(|n| !i.kit.iter().any(|d| d.key == n.key)).count();
        if kit {
            let others = ["drum-set", "percussion"].into_iter().filter_map(instrument);
            let best = others.min_by_key(lacks).filter(|o| lacks(o) < lacks(&found));
            found = best.unwrap_or(found);
        }
        if !name.is_empty() {
            if name != found.name && !known.exact {
                found.short = name.chars().take(6).collect::<String>().trim().into();
            }
            found.name = name;
        }
        // One line of music with a name nobody knows, such as a voice, isn't for two hands.
        if !known.exact && found.clefs.len() > 1 && self.name.is_some() && self.is_line() {
            found.clefs = vec![if middle(&self.struck) < 59.0 { Clef::Bass } else { Clef::Treble }];
        }
        found
    }
}

/// The instrument for a General MIDI sound, going by how high it plays where many share one.
fn usual(program: u8, middle: f64) -> &'static str {
    match program {
        4 | 5 => "electric-piano",
        6 | 7 => "harpsichord",
        8 | 10 => "celesta",
        9 => "glockenspiel",
        11 => "vibraphone",
        12 => "marimba",
        13 => "xylophone",
        14 | 15 => "tubular-bells",
        16..=20 => "organ",
        21..=23 => "accordion",
        24 | 25 => "guitar",
        26 => "jazz-guitar",
        27..=31 => "electric-guitar",
        32 => "jazz-bass",
        33..=39 => "bass-guitar",
        40 => "violin",
        41 => "viola",
        42 => "cello",
        43 => "double-bass",
        44 | 45 | 48..=51 => match middle {
            m if m > 65.0 => "violin",
            m if m > 57.0 => "viola",
            m if m > 43.0 => "cello",
            _ => "double-bass",
        },
        46 => "harp",
        47 => "timpani",
        52..=54 => "voice",
        56 | 59 | 61 => "trumpet-bb",
        57 => "trombone",
        58 => "tuba",
        60 => "horn-f",
        64 => "soprano-sax",
        65 => "alto-sax",
        66 => "tenor-sax",
        67 => "baritone-sax",
        68 => "oboe",
        69 => "english-horn",
        70 => "bassoon",
        71 => "clarinet-bb",
        72 => "piccolo",
        73 | 75..=79 => "flute",
        74 => "alto-recorder",
        _ => "piano",
    }
}

/// Measures by the time and key signatures, as many as there is music for.
fn measures(tracks: &[Vec<Heard>], latest: f64) -> Result<Vec<MeasureInfo>, ImportError> {
    let mut times: Vec<(f64, TimeSig)> = Vec::new();
    let mut keys: Vec<(f64, Key)> = Vec::new();
    for h in tracks.iter().flatten() {
        match h.what {
            What::Time(beats, power) if power < 7 => {
                times.extend(Some(TimeSig::new(beats, 1 << power)).filter(|t| t.is_valid()).map(|t| (h.at, t)));
            }
            What::Key(fifths) if (-7..=7).contains(&fifths) => keys.push((h.at, Key::new(fifths))),
            _ => {}
        }
    }
    times.sort_by(|a, b| a.0.total_cmp(&b.0));
    keys.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<MeasureInfo> = Vec::new();
    let mut start = Frac::ZERO;
    while out.is_empty() || start.to_f64() < latest - 0.03 {
        if out.len() == LONGEST {
            return Err(bad("it is too long"));
        }
        let now = start.to_f64() + 0.01;
        let time = times.iter().rfind(|t| t.0 < now).map_or(TimeSig::new(4, 4), |t| t.1);
        let key = keys.iter().rfind(|k| k.0 < now).map_or(Key::new(0), |k| k.1);
        let mut m = MeasureInfo::new(time, key);
        // Another time signature starts a measure, wherever it comes.
        let end = start.to_f64() + time.len().to_f64();
        if let Some(t) = times.iter().find(|t| t.0 >= now && t.0 < end - 0.01) {
            let short = Frac::new(((t.0 - start.to_f64()) * 64.0).round() as i64, 64);
            if short > Frac::ZERO {
                m.actual = Some(short);
            }
        }
        start += m.len();
        out.push(m);
    }
    pickup(&mut out);
    Ok(out)
}

/// Programs write a pickup as a time signature of its own, for one measure.
fn pickup(measures: &mut [MeasureInfo]) {
    if let [first, second, ..] = measures
        && first.actual.is_none()
        && first.time != second.time
        && first.time.len() < second.time.len()
    {
        first.actual = Some(first.time.len());
        first.time = second.time;
    }
}

/// Marks the tempo at the start, and wherever a new one is kept to for a while.
fn tempos(tracks: &[Vec<Heard>], starts: &[f64], score: &mut Score) {
    let mut said: Vec<(f64, f64)> = tracks.iter().flatten().filter_map(|h| if let What::Tempo(s) = h.what { Some((h.at, s)) } else { None }).collect();
    said.sort_by(|a, b| a.0.total_cmp(&b.0));
    // Quarter notes in a minute, on the whole, in each measure.
    let speed = |m: usize| {
        let (from, to) = (starts[m], starts[m] + score.measures[m].len().to_f64());
        let first = said.partition_point(|t| t.0 <= from + 1e-6);
        let mut now = (from, if first > 0 { said[first - 1].1 } else { 0.5 });
        let mut seconds = 0.0;
        for t in said[first..].iter().take_while(|t| t.0 < to).copied().chain([(to, 0.0)]) {
            seconds += (t.0 - now.0) * 4.0 * now.1;
            now = t;
        }
        (to - from) * 4.0 / seconds.max(1e-6) * 60.0
    };
    let all: Vec<f64> = (0..starts.len()).map(speed).collect();
    let alike = |a: f64, b: f64| (a / b - 1.0).abs() < SAME;
    let settled = |m: usize| all.get(m + 1).is_none_or(|next| alike(*next, all[m]));
    let mut now = None;
    for m in 0..all.len() {
        let new = match now {
            None if settled(m) => all[m],
            // Freely played from the start: what is in the middle of the first measures.
            None => {
                let mut some = all[..all.len().min(8)].to_vec();
                some.sort_by(f64::total_cmp);
                some[some.len() / 2]
            }
            Some(old) if settled(m) && !alike(old, all[m]) => all[m],
            Some(_) => continue,
        };
        now = Some(new);
        let near = if (new - new.round()).abs() < 0.05 { new.round() } else { (new * 10.0).round() / 10.0 };
        score.measures[m].tempo = Some(Tempo { text: String::new(), quarters: near as f32 });
    }
}

/// The shortest note the rhythm needs, and whether it was played or written in time at all.
fn finest(lines: &[Line]) -> (Base, bool) {
    let all: Vec<f64> = lines.iter().flat_map(|l| &l.struck).map(|n| n.down).collect();
    let on = |step: f64, near: f64| {
        let count = all.iter().filter(|t| (*t / step - (*t / step).round()).abs() * step < near).count();
        count as f64 / all.len().max(1) as f64
    };
    // Written notes are where they belong to within a tick or two. Triplets are apart from this.
    let share = |step: f64| on(step, 0.0015);
    let threes = share(1.0 / 24.0) - share(1.0 / 8.0);
    let mut best = Base::N16;
    if share(1.0 / 64.0) + threes > 0.8 {
        for (base, step) in [(Base::N32, 32.0), (Base::N64, 64.0)] {
            if share(1.0 / step) > share(2.0 / step) + 0.01 {
                best = base;
            }
        }
    }
    // By chance, half would be this near.
    let loose = on(1.0 / 16.0, 1.0 / 64.0).max(on(1.0 / 24.0, 1.0 / 96.0));
    (best, all.len() < 20 || loose > 0.62)
}
