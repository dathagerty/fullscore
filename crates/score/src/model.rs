use crate::{Clef, Dur, Frac, Instrument, Interval, Key, Pitch, Step};
use serde::{Deserialize, Serialize};

/// Independent rhythmic layers per staff. Voice 0 has stems up when both are used.
pub const VOICES: usize = 2;

fn is_default<T: Default + PartialEq>(v: &T) -> bool {
    *v == T::default()
}

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Header {
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub subtitle: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub composer: String,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Score {
    pub header: Header,
    pub measures: Vec<MeasureInfo>,
    pub parts: Vec<Part>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct TimeSig {
    pub beats: u8,
    pub unit: u8,
}

impl TimeSig {
    pub const fn new(beats: u8, unit: u8) -> Self {
        TimeSig { beats, unit }
    }
    pub fn len(self) -> Frac {
        Frac::new(self.beats.into(), self.unit.into())
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Tempo {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    /// Quarter notes per minute.
    pub quarters: f32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Barline {
    #[default]
    Single,
    Double,
    Final,
}

/// What a measure has in common across every part. Time and key are stated on every measure, and
/// shown only where they change.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct MeasureInfo {
    pub time: TimeSig,
    pub key: Key,
    /// Real length when it differs from the time signature, as in a pickup.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actual: Option<Frac>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tempo: Option<Tempo>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rehearsal: Option<String>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub barline: Barline,
}

impl MeasureInfo {
    pub fn new(time: TimeSig, key: Key) -> Self {
        MeasureInfo { time, key, actual: None, tempo: None, rehearsal: None, barline: Barline::Single }
    }
    pub fn len(&self) -> Frac {
        self.actual.unwrap_or(self.time.len())
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Part {
    pub instrument: Instrument,
    pub staves: Vec<Staff>,
}

impl Part {
    pub fn empty(instrument: Instrument, measures: usize) -> Self {
        let staves = instrument
            .clefs
            .iter()
            .map(|_| Staff { measures: vec![StaffMeasure::default(); measures] })
            .collect();
        Part { instrument, staves }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Staff {
    pub measures: Vec<StaffMeasure>,
}

/// One staff's content in one measure.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct StaffMeasure {
    /// A clef taking effect at the start of this measure.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clef: Option<Clef>,
    /// Each voice is either empty (silent) or its events exactly fill the measure.
    #[serde(default, skip_serializing_if = "voices_empty")]
    pub voices: [Vec<Event>; VOICES],
}

fn voices_empty(v: &[Vec<Event>; VOICES]) -> bool {
    v.iter().all(Vec::is_empty)
}

impl StaffMeasure {
    pub fn is_silent(&self) -> bool {
        voices_empty(&self.voices)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Articulation {
    Staccato,
    Tenuto,
    Accent,
    Marcato,
    Fermata,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Dynamic {
    Ppp,
    Pp,
    P,
    Mp,
    Mf,
    F,
    Ff,
    Fff,
    Fp,
    Sf,
    Sfz,
}

impl Dynamic {
    pub const ALL: [Dynamic; 11] = [
        Dynamic::Ppp, Dynamic::Pp, Dynamic::P, Dynamic::Mp, Dynamic::Mf, Dynamic::F, Dynamic::Ff,
        Dynamic::Fff, Dynamic::Fp, Dynamic::Sf, Dynamic::Sfz,
    ];
    pub fn name(self) -> &'static str {
        ["ppp", "pp", "p", "mp", "mf", "f", "ff", "fff", "fp", "sf", "sfz"][self as usize]
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Note {
    pub pitch: Pitch,
    /// Tied to the same pitch in the next event of this voice.
    #[serde(default, skip_serializing_if = "is_default")]
    pub tie: bool,
}

impl Note {
    pub fn new(pitch: Pitch) -> Self {
        Note { pitch, tie: false }
    }
}

/// A chord, a single note, or a rest when `notes` is empty.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Event {
    pub dur: Dur,
    /// Lowest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<Note>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub artics: Vec<Articulation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dynamic: Option<Dynamic>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub slur_start: bool,
    #[serde(default, skip_serializing_if = "is_default")]
    pub slur_end: bool,
}

impl Event {
    pub fn rest(dur: Dur) -> Self {
        Event::chord(dur, vec![])
    }
    pub fn chord(dur: Dur, mut notes: Vec<Note>) -> Self {
        notes.sort_by_key(|n| (n.pitch.diatonic(), n.pitch.alter));
        Event { dur, notes, artics: vec![], dynamic: None, slur_start: false, slur_end: false }
    }
    pub fn is_rest(&self) -> bool {
        self.notes.is_empty()
    }
}

/// A staff, by part and index within the part.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub struct StaffId {
    pub part: usize,
    pub staff: usize,
}

/// A place in the music: where an event starts, or could.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Loc {
    pub staff: StaffId,
    pub measure: usize,
    pub voice: usize,
    /// Offset from the barline.
    pub at: Frac,
}

impl Score {
    pub fn new(title: &str, instruments: Vec<Instrument>, measures: usize, time: TimeSig, key: Key) -> Self {
        let mut infos = vec![MeasureInfo::new(time, key); measures.max(1)];
        if let Some(last) = infos.last_mut() {
            last.barline = Barline::Final;
        }
        Score {
            header: Header { title: title.into(), ..Default::default() },
            parts: instruments.into_iter().map(|i| Part::empty(i, infos.len())).collect(),
            measures: infos,
        }
    }

    pub fn staff_ids(&self) -> impl Iterator<Item = StaffId> + '_ {
        self.parts
            .iter()
            .enumerate()
            .flat_map(|(part, p)| (0..p.staves.len()).map(move |staff| StaffId { part, staff }))
    }
    pub fn staff_measure(&self, staff: StaffId, measure: usize) -> &StaffMeasure {
        &self.parts[staff.part].staves[staff.staff].measures[measure]
    }
    pub fn voice(&self, staff: StaffId, measure: usize, voice: usize) -> &[Event] {
        &self.staff_measure(staff, measure).voices[voice]
    }
    /// The event that starts exactly at `loc`.
    pub fn event(&self, loc: Loc) -> Option<&Event> {
        with_onsets(self.voice(loc.staff, loc.measure, loc.voice))
            .find(|(at, _)| *at == loc.at)
            .map(|(_, e)| e)
    }
    /// The event after the one at `loc` in the same voice, crossing barlines.
    pub fn next_event(&self, loc: Loc) -> Option<(Loc, &Event)> {
        let here = with_onsets(self.voice(loc.staff, loc.measure, loc.voice)).find(|(at, _)| *at > loc.at);
        if let Some((at, e)) = here {
            return Some((Loc { at, ..loc }, e));
        }
        let measure = loc.measure + 1;
        if measure >= self.measures.len() {
            return None;
        }
        let e = self.voice(loc.staff, measure, loc.voice).first()?;
        Some((Loc { measure, at: Frac::ZERO, ..loc }, e))
    }
    /// The clef in force in a measure.
    pub fn clef_at(&self, staff: StaffId, measure: usize) -> Clef {
        let part = &self.parts[staff.part];
        part.staves[staff.staff].measures[..=measure]
            .iter()
            .rev()
            .find_map(|m| m.clef)
            .unwrap_or(part.instrument.clefs[staff.staff])
    }
    /// The key a player reads, and the interval from sounding to written pitch.
    pub fn written_key(&self, part: usize, measure: usize, concert: bool) -> (Key, Interval) {
        let key = self.measures[measure].key;
        let t = self.parts[part].instrument.transposition;
        if !concert {
            return key.transpose(t.inverse());
        }
        // Concert scores still write piccolo, contrabassoon and basses at their usual octave.
        let octaves = if t.chromatic % 12 == 0 { t.inverse() } else { Interval::UNISON };
        (key, octaves)
    }
    /// The alteration a bare note would have at this written staff step: from the key, or from an
    /// earlier accidental in the measure.
    pub fn implied_alter(&self, loc: Loc, written_diatonic: i32, concert: bool) -> i8 {
        let (key, to_written) = self.written_key(loc.staff.part, loc.measure, concert);
        let mut best: Option<(Frac, i8)> = None;
        for voice in 0..VOICES {
            for (at, e) in with_onsets(self.voice(loc.staff, loc.measure, voice)) {
                for n in &e.notes {
                    let p = n.pitch.transpose(to_written);
                    if at < loc.at && p.diatonic() == written_diatonic && best.is_none_or(|(b, _)| at >= b) {
                        best = Some((at, p.alter));
                    }
                }
            }
        }
        best.map_or_else(|| key.alter(step_of(written_diatonic)), |(_, a)| a)
    }
}

fn step_of(diatonic: i32) -> Step {
    Step::ALL[diatonic.rem_euclid(7) as usize]
}

/// Events paired with their offsets from the barline.
pub fn with_onsets(events: &[Event]) -> impl Iterator<Item = (Frac, &Event)> {
    events.iter().scan(Frac::ZERO, |at, e| {
        let start = *at;
        *at += e.dur.len();
        Some((start, e))
    })
}
