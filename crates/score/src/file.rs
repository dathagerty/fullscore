//! The native file format: plain JSON, documented in `docs/file-format.md`.

use crate::*;
use serde::{Deserialize, Serialize};
use std::fmt;

const FORMAT: &str = "fullscore";
/// 2 added directions and tremolos; 3 added repeats, endings and jumps; 4 added grace
/// notes; 5 added unpitched percussion; 6 added ornaments, arpeggios, glissandos and bowing;
/// 7 added clef changes inside a measure; 8 added lyrics, and notes
/// shorter than a 64th; 9 added changes of instrument; 10 added dynamics away from notes, more of them, how loud each part is heard, and phrase marks; 11 added third and fourth voices; 12 added chord symbols; 13 added `tempos`, `pages`, `turn` and octave lines; 14 added pedals and cues; 15 added marks for the upper voices alone; 16 added marks moved by hand, and how times are written and divided; 17 added reminder accidentals and slurs between voices; 18 added stems, beams and slurs set by hand; 19 added slurs pulled into shape, marks above the staves moved by hand, and room between staves; 20 added fingerings and strings; 21 added notes written on another staff, and marks on grace notes; 22 added fermatas over barlines; 23 added fermatas over the rests of silent measures; 24 added whom parts share a staff with; 25 added
/// heads to notes; 26 added words to hairpins; 27 added
/// staves for divided parts, and ties and ornaments of grace notes; 28 added
/// signs to repeat measures.
const VERSION: u32 = 28;

#[derive(Serialize)]
struct Out<'a> {
    format: &'a str,
    version: u32,
    #[serde(flatten)]
    score: &'a Score,
}

#[derive(Deserialize)]
struct Envelope {
    format: String,
    version: u32,
}

#[derive(Debug)]
pub enum FileError {
    NotAScore(String),
    TooNew(u32),
    Damaged(String),
}

impl fmt::Display for FileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FileError::NotAScore(e) => write!(f, "This is not a fullscore file ({e})."),
            FileError::TooNew(v) => {
                write!(f, "This file uses format version {v}; this app reads up to {VERSION}.")
            }
            FileError::Damaged(e) => write!(f, "The file is damaged: {e}."),
        }
    }
}
impl std::error::Error for FileError {}

pub fn to_json(score: &Score) -> String {
    serde_json::to_string(&Out { format: FORMAT, version: VERSION, score })
        .expect("a score always serialises")
}

/// Reads a score and checks every invariant the editor relies on.
pub fn from_json(text: &str) -> Result<Score, FileError> {
    let head: Envelope = serde_json::from_str(text).map_err(|e| FileError::NotAScore(e.to_string()))?;
    if head.format != FORMAT {
        return Err(FileError::NotAScore(format!("format is {:?}", head.format)));
    }
    if head.version > VERSION {
        return Err(FileError::TooNew(head.version));
    }
    let score: Score = serde_json::from_str(text).map_err(|e| FileError::Damaged(e.to_string()))?;
    score.check().map_err(FileError::Damaged)?;
    Ok(score)
}

/// What a file says of itself, read without the music.
pub struct Glance {
    pub title: String,
    pub composer: String,
    pub parts: usize,
}

/// Looks at a file without reading it all, nor checking that it could be opened.
pub fn glance(text: &str) -> Option<Glance> {
    #[derive(Deserialize)]
    struct Seen {
        format: String,
        header: Header,
        parts: Vec<serde::de::IgnoredAny>,
    }
    let s: Seen = serde_json::from_str(text).ok()?;
    (s.format == FORMAT).then_some(Glance { title: s.header.title, composer: s.header.composer, parts: s.parts.len() })
}

impl Instrument {
    fn check(&self, staves: usize) -> Result<(), String> {
        let Instrument { name, transposition: t, kit, lines, .. } = self;
        if t.diatonic.abs() > 28 || t.chromatic.abs() > 48 {
            return Err(format!("{name} has an impossible transposition"));
        }
        if staves != self.clefs.len() {
            return Err(format!("{name} has {staves} staves"));
        }
        let twice = |i: usize| kit[..i].iter().any(|d| d.at == kit[i].at);
        if kit.len() > MOST_DRUMS || (0..kit.len()).any(|i| !kit[i].at.is_valid() || kit[i].key > 127 || twice(i)) {
            return Err(format!("{name} has an impossible set of sounds"));
        }
        if !(*lines == 5 || *lines == 1 && !kit.is_empty()) {
            return Err(format!("{name} has a staff of {lines} lines"));
        }
        if !kit.is_empty() && *t != Interval::UNISON {
            return Err(format!("{name} has no pitch to transpose"));
        }
        Ok(())
    }
}

impl Score {
    /// Verifies the invariants: aligned measures everywhere, and voices that fill them.
    pub fn check(&self) -> Result<(), String> {
        let n = self.measures.len();
        if n == 0 {
            return Err("it has no measures".into());
        }
        for (i, m) in self.measures.iter().enumerate() {
            let t = m.time;
            if !t.is_valid() {
                return Err(format!("measure {} has an impossible time signature, {t}", i + 1));
            }
            if m.key.fifths.abs() > 7 {
                return Err(format!("measure {} has a key of {} fifths", i + 1, m.key.fifths));
            }
            if m.actual.is_some_and(|a| a <= Frac::ZERO || !a.is_dyadic()) {
                return Err(format!("measure {} has an impossible length", i + 1));
            }
            if m.moved.iter().any(|h| !m.has(h.what) || !h.by.is_near()) {
                return Err(format!("measure {} has an impossible mark above it", i + 1));
            }
            if m.fermata.is_some_and(|a| !a.is_fermata()) {
                return Err(format!("measure {} has an impossible sign over its barline", i + 1));
            }
            if !m.check_paces() {
                return Err(format!("measure {} has an impossible tempo", i + 1));
            }
            if m.repeat_end.is_some_and(|n| !(2..=MOST_TIMES).contains(&n)) {
                return Err(format!("measure {} is repeated an impossible number of times", i + 1));
            }
            if !m.ending.is_sorted_by(|a, b| a < b) || !m.ending.iter().all(|n| (1..=MOST_TIMES).contains(n)) {
                return Err(format!("measure {} has an impossible ending", i + 1));
            }
        }
        if !self.style.pages.check() || !self.parts.iter().all(|p| p.pages.check()) {
            return Err("staves are to be printed impossibly large or small".into());
        }
        if !self.check_cues() {
            return Err("a cue is from nowhere".into());
        }
        for p in &self.parts {
            let name = &p.instrument.name;
            if !(Mix::SOFTEST..=Mix::LOUDEST).contains(&p.mix.loudness) {
                return Err(format!("{name} is to be played impossibly loud or soft"));
            }
            if p.staves.is_empty() {
                return Err(format!("{name} has no staves"));
            }
            for i in std::iter::once(&p.instrument).chain(p.changes.iter().map(|c| &c.instrument)) {
                i.check(if p.divides() && p.staves.len() <= MOST_STAVES { 1 } else { p.staves.len() })?;
            }
            if !p.changes.is_sorted_by(|a, b| a.measure < b.measure) || p.changes.iter().any(|c| c.measure == 0 || c.measure >= n) {
                return Err(format!("{name} changes instrument at an impossible place"));
            }
            for s in &p.staves {
                if s.measures.len() != n {
                    return Err(format!("{name} has {} measures, not {n}", s.measures.len()));
                }
                if s.measures.iter().any(|m| m.fermata.is_some_and(|f| !f.is_fermata())) {
                    return Err(format!("{name}: an impossible fermata over a rest"));
                }
                if s.measures.iter().any(|m| m.repeats.is_some_and(|n| !REPEATED.contains(&n))) {
                    return Err(format!("{name}: a sign to repeat an impossible number of measures"));
                }
                if !s.room.is_near() || s.measures.iter().any(|m| !m.room.is_near()) {
                    return Err(format!("{name}: a staff too far away"));
                }
                for (i, m) in s.measures.iter().enumerate() {
                    let kit = &p.at(i).kit;
                    let bounded = |f: Frac| f.num() <= 1 << 24 && f.den() <= 1 << 20;
                    for d in &m.directions {
                        let fine = match &d.kind {
                            DirectionKind::Hairpin { words: Some(w), .. } if w.trim().is_empty() => false,
                            DirectionKind::Hairpin { len, .. } | DirectionKind::Pedal { len } => *len > Frac::ZERO && bounded(*len),
                            DirectionKind::Octave { octaves, len } => OCTAVES.contains(octaves) && *len > Frac::ZERO && bounded(*len),
                            DirectionKind::Dynamic(_) | DirectionKind::Chord(_) => true,
                            DirectionKind::Technique(t) | DirectionKind::Expression(t) => !t.trim().is_empty(),
                        };
                        let fine = fine && (!d.above || d.kind.is_loudness()) && d.moved.is_near();
                        if !fine || !bounded(d.at) || d.at < Frac::ZERO || d.at >= self.measures[i].len() {
                            return Err(format!("{name}, measure {}: an impossible mark", i + 1));
                        }
                    }
                    let inside = |at: Frac| bounded(at) && at > Frac::ZERO && at < self.measures[i].len();
                    if !m.clefs.iter().all(|c| inside(c.at)) || !m.clefs.is_sorted_by(|a, b| a.at < b.at) {
                        return Err(format!("{name}, measure {}: an impossible clef change", i + 1));
                    }
                    if !m.directions.is_sorted_by_key(|d| d.at) {
                        return Err(format!("{name}, measure {}: marks out of order", i + 1));
                    }
                    for v in m.voices.iter().filter(|v| !v.is_empty()) {
                        let mut len = Frac::ZERO;
                        for e in v {
                            if !e.dur.is_valid() {
                                return Err(format!("{name}, measure {}: an impossible note value", i + 1));
                            }
                            let slurs = [e.set.slur_bend, e.set.phrase_bend].into_iter().chain(e.leaps.iter().map(|l| l.bend));
                            if !e.dynamic_moved.is_near() || !slurs.into_iter().all(|b| b.is_near()) {
                                return Err(format!("{name}, measure {}: a mark too far away", i + 1));
                            }
                            if e.set.cross.abs() > FARTHEST {
                                return Err(format!("{name}, measure {}: a note on no staff", i + 1));
                            }
                            let far = |l: &Leap| l.len > Frac::ZERO && bounded(l.len) && l.voice < VOICES;
                            if e.leaps.len() > MOST_LEAPS || !e.leaps.iter().all(far) || e.is_rest() && !e.leaps.is_empty() {
                                return Err(format!("{name}, measure {}: an impossible slur", i + 1));
                            }
                            if e.all_notes().any(|n| !n.pitch.is_valid()) {
                                return Err(format!("{name}, measure {}: an impossible pitch", i + 1));
                            }
                            if !kit.is_empty() && e.pitches().any(|p| kit.iter().all(|d| d.at != p)) {
                                return Err(format!("{name}, measure {}: a sound it doesn't have", i + 1));
                            }
                            if e.tremolo > MAX_STROKES || !e.alternate.is_empty() && (e.notes.is_empty() || e.tremolo == 0) {
                                return Err(format!("{name}, measure {}: an impossible tremolo", i + 1));
                            }
                            let graces = [&e.before, &e.after];
                            let fine = |g: &Grace| {
                                let marks = g.artics.iter().all(|a| a.fits_graces());
                                marks && g.dur.is_valid() && g.dur.tuplet.is_none() && !g.notes.is_empty() && g.pitches().all(|p| p.is_valid())
                            };
                            if graces.iter().any(|g| g.notes.len() > MAX_GRACES || !g.notes.iter().all(fine) || e.is_rest() && !g.notes.is_empty()) {
                                return Err(format!("{name}, measure {}: impossible grace notes", i + 1));
                            }
                            let signs = e.ornament.iter().flat_map(|o| [o.above, o.below]).flatten();
                            let lone = e.is_rest() && (e.ornament.is_some() || e.arpeggio.is_some() || e.gliss);
                            if lone || signs.into_iter().any(|a| !(-2..=2).contains(&a) || !kit.is_empty()) {
                                return Err(format!("{name}, measure {}: an impossible ornament", i + 1));
                            }
                            let verses = e.lyrics.iter().map(|s| s.verse);
                            let ordered = verses.clone().zip(verses.clone().skip(1)).all(|(a, b)| a < b);
                            let empty = e.lyrics.iter().any(|s| s.text.trim().is_empty());
                            if e.is_rest() && !e.lyrics.is_empty() || !ordered || empty || verses.max().is_some_and(|v| v >= MAX_VERSES) {
                                return Err(format!("{name}, measure {}: impossible lyrics", i + 1));
                            }
                            len += e.dur.len();
                            // Checked as we go so that sums from a hostile file stay small.
                            if len > self.measures[i].len() || len.den() > 1 << 20 {
                                break;
                            }
                        }
                        if len != self.measures[i].len() {
                            return Err(format!("{name}, measure {}: the rhythm does not fill it", i + 1));
                        }
                    }
                }
            }
        }
        Ok(())
    }
}
