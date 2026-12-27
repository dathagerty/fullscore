use crate::heading::{HeadingId, MovedHeading};
use crate::TimeSig;
use crate::{in_octaves, Clef, Dur, Frac, Harmony, Instrument, Interval, Key, Pace, Pages, Pitch, Reminder, Step, TempoChange, Turn};
use serde::{Deserialize, Serialize};

/// Independent rhythmic layers per staff. Where several are used, stems of the first and third go up.
pub const VOICES: usize = 4;

pub(crate) fn is_default<T: Default + PartialEq>(v: &T) -> bool {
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

/// How the score is to look.
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Style {
    /// On pages, leave out instruments that rest for a whole system, but for the first.
    #[serde(default, skip_serializing_if = "is_default")]
    pub hide_empty: bool,
    /// Accidentals also on notes that were altered another way just before: in the last measure, or
    /// in another octave.
    #[serde(default, skip_serializing_if = "is_default")]
    pub remind: bool,
    /// Paper for the full score. Parts have their own.
    #[serde(default, skip_serializing_if = "is_default")]
    pub pages: Pages,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Score {
    pub header: Header,
    #[serde(default, skip_serializing_if = "is_default")]
    pub style: Style,
    pub measures: Vec<MeasureInfo>,
    pub parts: Vec<Part>,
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
    /// Changes of speed later in the measure, and those that take time. In order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tempos: Vec<TempoChange>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rehearsal: Option<String>,
    /// The right-hand barline, unless a repeat ends there.
    #[serde(default, skip_serializing_if = "is_default")]
    pub barline: Barline,
    /// Over that barline, for a silence before what follows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fermata: Option<Articulation>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub repeat_start: bool,
    /// A repeat ends after this measure, having been played this many times in all.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repeat_end: Option<u8>,
    /// The times through a repeat at which this measure is played, in order; none for always.
    /// Neighbours with the same numbers are under one bracket.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ending: Vec<u8>,
    /// Signs at the start, for jumps to find.
    #[serde(default, skip_serializing_if = "is_default")]
    pub segno: bool,
    #[serde(default, skip_serializing_if = "is_default")]
    pub coda: bool,
    /// After this measure, once a jump has been made: on to the coda, or stop.
    #[serde(default, skip_serializing_if = "is_default")]
    pub to_coda: bool,
    #[serde(default, skip_serializing_if = "is_default")]
    pub fine: bool,
    /// After this measure, the first time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub jump: Option<Jump>,
    /// A new line or page after this measure in the full score.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<Turn>,
    /// What stands above the staves here and was moved by hand.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub moved: Vec<MovedHeading>,
}

/// An instruction to go back, such as "D.S. al Coda".
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Jump {
    pub to: Target,
    #[serde(default, skip_serializing_if = "is_default")]
    pub until: Until,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Target {
    /// Da capo.
    Start,
    /// Dal segno.
    Segno,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Until {
    #[default]
    End,
    Fine,
    Coda,
}

impl Jump {
    pub const ALL: [Jump; 6] = [
        Jump { to: Target::Start, until: Until::End },
        Jump { to: Target::Start, until: Until::Fine },
        Jump { to: Target::Start, until: Until::Coda },
        Jump { to: Target::Segno, until: Until::End },
        Jump { to: Target::Segno, until: Until::Fine },
        Jump { to: Target::Segno, until: Until::Coda },
    ];

    pub fn name(self) -> &'static str {
        match (self.to, self.until) {
            (Target::Start, Until::End) => "D.C.",
            (Target::Start, Until::Fine) => "D.C. al Fine",
            (Target::Start, Until::Coda) => "D.C. al Coda",
            (Target::Segno, Until::End) => "D.S.",
            (Target::Segno, Until::Fine) => "D.S. al Fine",
            (Target::Segno, Until::Coda) => "D.S. al Coda",
        }
    }
}

impl MeasureInfo {
    pub fn new(time: TimeSig, key: Key) -> Self {
        MeasureInfo {
            time,
            key,
            actual: None,
            tempo: None,
            tempos: Vec::new(),
            rehearsal: None,
            barline: Barline::Single,
            fermata: None,
            repeat_start: false,
            repeat_end: None,
            ending: Vec::new(),
            segno: false,
            coda: false,
            to_coda: false,
            fine: false,
            jump: None,
            turn: None,
            moved: Vec::new(),
        }
    }
    /// Without anything that says where to play next, or that may be aimed at.
    pub fn without_signs(&self) -> Self {
        let mut info = MeasureInfo {
            tempo: self.tempo.clone(),
            tempos: self.tempos.clone(),
            rehearsal: self.rehearsal.clone(),
            actual: self.actual,
            barline: self.barline,
            fermata: self.fermata,
            moved: self.moved.clone(),
            ..MeasureInfo::new(self.time, self.key)
        };
        info.settle();
        info
    }
    pub fn len(&self) -> Frac {
        self.actual.unwrap_or(self.time.len())
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Part {
    /// What it is for at the start, and known by.
    pub instrument: Instrument,
    /// Where the player takes up another, or the first again. In order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub changes: Vec<InstrumentChange>,
    #[serde(default, skip_serializing_if = "Mix::is_plain")]
    pub mix: Mix,
    #[serde(default, skip_serializing_if = "is_default")]
    pub pages: Pages,
    /// Two parts with the same number share a staff in the condensed score, and one with a number of
    /// its own has one to itself. The rest find each other by themselves.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shares: Option<u32>,
    pub staves: Vec<Staff>,
}

/// How a part is heard when the score is played. Its notation is the same whatever this is.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Mix {
    /// Louder or softer than usual, in decibels.
    #[serde(skip_serializing_if = "is_zero")]
    pub loudness: i8,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub mute: bool,
    /// Whether only this part and others like it are heard.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub solo: bool,
}

fn is_zero(n: &i8) -> bool {
    *n == 0
}

impl Mix {
    pub const SOFTEST: i8 = -30;
    pub const LOUDEST: i8 = 12;
    pub fn is_plain(&self) -> bool {
        *self == Mix::default()
    }
}

/// Another instrument from the start of a measure on, never the first one. It has as many staves.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct InstrumentChange {
    pub measure: usize,
    pub instrument: Instrument,
}

impl Part {
    pub fn empty(instrument: Instrument, measures: usize) -> Self {
        let staves = instrument
            .clefs
            .iter()
            .map(|_| Staff { room: Room::default(), measures: vec![StaffMeasure::default(); measures] })
            .collect();
        Part { instrument, changes: vec![], mix: Mix::default(), pages: Pages::default(), shares: None, staves }
    }
    fn change_before(&self, measure: usize) -> Option<&InstrumentChange> {
        self.changes[..self.changes.partition_point(|c| c.measure <= measure)].last()
    }
    /// The instrument being played in a measure.
    pub fn at(&self, measure: usize) -> &Instrument {
        self.change_before(measure).map_or(&self.instrument, |c| &c.instrument)
    }
    /// The change that starts a measure.
    pub fn change_at(&self, measure: usize) -> Option<&Instrument> {
        self.change_before(measure).filter(|c| c.measure == measure).map(|c| &c.instrument)
    }
    /// How many lines its staves have at most.
    pub fn most_lines(&self) -> u8 {
        self.changes.iter().map(|c| c.instrument.lines).fold(self.instrument.lines, u8::max)
    }
    /// Every instrument once, the first one first.
    pub fn instruments(&self) -> Vec<&Instrument> {
        let mut all = vec![&self.instrument];
        for c in &self.changes {
            if !all.contains(&&c.instrument) {
                all.push(&c.instrument);
            }
        }
        all
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Staff {
    /// More room above it on every line.
    #[serde(default, skip_serializing_if = "is_default")]
    pub room: Room,
    pub measures: Vec<StaffMeasure>,
}

/// Room above a staff beyond what it needs, or less, in tenths of a staff space. The score and the
/// parts each have their own.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct Room {
    #[serde(default, skip_serializing_if = "is_default")]
    pub score: i16,
    #[serde(default, skip_serializing_if = "is_default")]
    pub part: i16,
}

impl Room {
    pub fn of(&self, part: bool) -> i16 {
        if part { self.part } else { self.score }
    }
    pub fn of_mut(&mut self, part: bool) -> &mut i16 {
        if part { &mut self.part } else { &mut self.score }
    }
    pub fn is_near(&self) -> bool {
        [self.score, self.part].iter().all(|x| (-FURTHEST..=FURTHEST).contains(x))
    }
}

/// One staff's content in one measure.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct StaffMeasure {
    /// A clef taking effect at the start of this measure.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clef: Option<Clef>,
    /// Clefs taking effect later in the measure, in time order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub clefs: Vec<ClefChange>,
    /// Each voice is either empty (silent) or its events exactly fill the measure.
    #[serde(default, skip_serializing_if = "voices_empty", serialize_with = "write_voices", deserialize_with = "read_voices")]
    pub voices: [Vec<Event>; VOICES],
    /// Marks that belong to the staff at a moment, whatever is played then. In time order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub directions: Vec<Direction>,
    /// On the first staff of a part: a new line or page after this measure where it is printed alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<Turn>,
    /// The staff to show in the part while this one rests.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cue: Option<StaffId>,
    /// On a staff for when the part is divided: that it is, whether or not there is anything to play.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub divided: bool,
    /// A fermata over the rest, while the staff is silent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fermata: Option<Articulation>,
    /// While it is silent: there is a sign to play again the measure that is this many before. See
    /// [`Score::repeats`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repeats: Option<u8>,
    /// More room above the staff on the line of the page that this measure is on.
    #[serde(default, skip_serializing_if = "is_default")]
    pub room: Room,
}

/// A new clef for what starts at `at` or later.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct ClefChange {
    /// Offset from the barline: after it, and before the end of the measure.
    pub at: Frac,
    pub clef: Clef,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Direction {
    /// Offset from the barline, before the end of the measure.
    pub at: Frac,
    #[serde(flatten)]
    pub kind: DirectionKind,
    /// Over the staff, and for its upper voices alone. Only for what [`DirectionKind::is_loudness`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub above: bool,
    #[serde(default, skip_serializing_if = "is_default")]
    pub moved: Moved,
}

/// How far a mark was moved by hand from where it would be placed: to the right and up, in tenths
/// of a staff space. The score and the parts are laid out differently, so each has its own.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct Moved {
    #[serde(default, skip_serializing_if = "is_default")]
    pub score: [i16; 2],
    #[serde(default, skip_serializing_if = "is_default")]
    pub part: [i16; 2],
}

/// The furthest a mark can be moved, in tenths of a staff space.
pub const FURTHEST: i16 = 500;

impl Moved {
    pub fn of(&self, part: bool) -> [i16; 2] {
        if part { self.part } else { self.score }
    }
    pub fn is_near(&self) -> bool {
        self.score.iter().chain(&self.part).all(|x| (-FURTHEST..=FURTHEST).contains(x))
    }
    pub fn of_mut(&mut self, part: bool) -> &mut [i16; 2] {
        if part { &mut self.part } else { &mut self.score }
    }
}

/// A mark that can be moved.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum MarkId {
    Direction(DirectionId),
    /// The dynamic of the note or rest there.
    Dynamic(Loc),
    /// This is pulled into shape rather than moved.
    Slur(SlurId),
    Heading(HeadingId),
}

impl From<DirectionId> for MarkId {
    fn from(id: DirectionId) -> MarkId {
        MarkId::Direction(id)
    }
}

/// Whether a voice is one of those with stems up when a staff is shared.
pub fn is_upper(voice: usize) -> bool {
    voice.is_multiple_of(2)
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DirectionKind {
    /// How to play, such as `pizz.` or `a2`: upright, above the staff.
    Technique(String),
    /// Loudness from a moment on when no note starts there, or on a rest.
    Dynamic(Dynamic),
    /// Character, such as `dolce`: italic, beside the dynamics.
    Expression(String),
    /// A chord symbol, above the staff.
    Chord(Harmony),
    /// Lasts for `len`, which may run over barlines. With words, such as `cresc.`, those stand in place
    /// of the wedge, with dashes for as long as it lasts.
    Hairpin {
        shape: Hairpin,
        len: Frac,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        words: Option<String>,
    },
    /// Notes that start within `len` are written so many octaves lower than they sound, or higher if
    /// negative.
    Octave { octaves: i8, len: Frac },
    /// The pedal is held down for `len`, for every staff of the part. Another that starts where this
    /// ends is a change of pedal.
    Pedal { len: Frac },
}

impl DirectionKind {
    /// How long it lasts, if it is a line of some kind.
    pub fn len(&self) -> Option<Frac> {
        match self {
            DirectionKind::Hairpin { len, .. } | DirectionKind::Octave { len, .. } | DirectionKind::Pedal { len } => Some(*len),
            _ => None,
        }
    }
    pub fn len_mut(&mut self) -> Option<&mut Frac> {
        match self {
            DirectionKind::Hairpin { len, .. } | DirectionKind::Octave { len, .. } | DirectionKind::Pedal { len } => Some(len),
            _ => None,
        }
    }
    /// Whether it is about how loud to play, and so may be for the upper voices alone.
    pub fn is_loudness(&self) -> bool {
        matches!(self, DirectionKind::Dynamic(_) | DirectionKind::Expression(_) | DirectionKind::Hairpin { .. })
    }
    /// Whether both are the same kind of mark, whatever they say.
    pub fn is_like(&self, other: &DirectionKind) -> bool {
        std::mem::discriminant(self) == std::mem::discriminant(other)
    }
}

impl Direction {
    pub fn new(at: Frac, kind: DirectionKind) -> Direction {
        Direction { at, kind, above: false, moved: Moved::default() }
    }
    /// Whether two say the same, wherever they were moved to.
    pub fn is_same(&self, o: &Direction) -> bool {
        (self.at, self.above) == (o.at, o.above) && self.kind == o.kind
    }
    /// The order marks are kept in: by time, then lines last.
    pub fn order(&self) -> (Frac, u8) {
        let kind = match self.kind {
            DirectionKind::Chord(_) => 0,
            DirectionKind::Technique(_) => 1,
            DirectionKind::Dynamic(_) => 2,
            DirectionKind::Expression(_) => 3,
            DirectionKind::Hairpin { .. } => 4,
            DirectionKind::Octave { .. } => 5,
            DirectionKind::Pedal { .. } => 6,
        };
        (self.at, kind)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Hairpin {
    Crescendo,
    Diminuendo,
}

impl Hairpin {
    /// Whether words ask to get gradually louder or softer.
    pub fn said(words: &str) -> Option<Hairpin> {
        let words = words.to_lowercase();
        let any = |ways: &[&str]| words.split_whitespace().any(|w| ways.iter().any(|x| w.starts_with(x)));
        if any(&["dim", "decresc", "morendo", "calando"]) {
            Some(Hairpin::Diminuendo)
        } else {
            any(&["cresc"]).then_some(Hairpin::Crescendo)
        }
    }
}

/// Names one direction. Only good until the next edit of that measure.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct DirectionId {
    pub staff: StaffId,
    pub measure: usize,
    pub index: usize,
}

fn voices_empty(v: &[Vec<Event>; VOICES]) -> bool {
    v.iter().all(Vec::is_empty)
}

/// Writes voices up to the last that has something.
fn write_voices<S: serde::Serializer>(v: &[Vec<Event>; VOICES], to: S) -> Result<S::Ok, S::Error> {
    let used = v.iter().rposition(|v| !v.is_empty()).map_or(0, |i| i + 1);
    v[..used].serialize(to)
}

/// Reads as many voices as there are, once two and now up to four.
fn read_voices<'de, D: serde::Deserializer<'de>>(from: D) -> Result<[Vec<Event>; VOICES], D::Error> {
    let mut all = Vec::<Vec<Event>>::deserialize(from)?;
    if all.len() > VOICES {
        return Err(serde::de::Error::custom("more voices than a staff can have"));
    }
    all.resize(VOICES, vec![]);
    Ok(std::array::from_fn(|i| std::mem::take(&mut all[i])))
}

impl StaffMeasure {
    /// Whether more than one voice has something here.
    pub fn is_shared(&self) -> bool {
        self.voices.iter().filter(|v| !v.is_empty()).count() > 1
    }
    pub fn changes_clef(&self) -> bool {
        self.clef.is_some() || !self.clefs.is_empty()
    }
    /// The octave lines that start here.
    pub fn octave_lines(&self) -> impl Iterator<Item = &Direction> {
        self.directions.iter().filter(|d| matches!(d.kind, DirectionKind::Octave { .. }))
    }
    pub fn is_silent(&self) -> bool {
        voices_empty(&self.voices)
    }
    /// The fermata over the rest of a silent measure.
    pub fn pause(&self) -> Option<Articulation> {
        self.fermata.filter(|_| self.is_silent())
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Articulation {
    // From the note outwards.
    Staccato,
    /// A wedge: shorter still, and struck.
    Staccatissimo,
    Tenuto,
    Accent,
    Marcato,
    /// A small circle: a natural harmonic at the written pitch.
    Harmonic,
    /// A plus: the bell stopped by the hand, a mute closed, or a string plucked by the left hand.
    Stopped,
    /// A small circle: the bell or mute open again, or an open string.
    Open,
    /// Plucked so that the string hits the fingerboard: a Bartók pizzicato.
    Snap,
    UpBow,
    DownBow,
    Fermata,
    ShortFermata,
    LongFermata,
    /// A comma after the note.
    Breath,
    /// Two strokes after the note: everybody stops for a moment.
    Caesura,
}

impl Articulation {
    /// Belongs to the end of a note rather than its start.
    pub fn ends(self) -> bool {
        matches!(self, Articulation::Breath | Articulation::Caesura)
    }
    pub fn is_fermata(self) -> bool {
        matches!(self, Articulation::Fermata | Articulation::ShortFermata | Articulation::LongFermata)
    }
    /// Whether a grace note can have it.
    pub fn fits_graces(self) -> bool {
        !self.ends() && !self.is_fermata()
    }
    /// Whether a note can't have both.
    pub fn excludes(self, other: Articulation) -> bool {
        use Articulation::*;
        let either = |a, b| (self, other) == (a, b) || (self, other) == (b, a);
        self != other && (self.is_fermata() && other.is_fermata() || self.ends() && other.ends())
            || either(Staccato, Staccatissimo)
            || either(Stopped, Open)
            || either(Harmonic, Open)
            || either(UpBow, DownBow)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OrnamentKind {
    Trill,
    /// To the note above and back, once. Also called an inverted mordent.
    ShortTrill,
    /// To the note below and back, once.
    Mordent,
    /// The notes above, on, and below.
    Turn,
    InvertedTurn,
}

impl OrnamentKind {
    pub const ALL: [OrnamentKind; 5] = [
        OrnamentKind::Trill, OrnamentKind::ShortTrill, OrnamentKind::Mordent, OrnamentKind::Turn, OrnamentKind::InvertedTurn,
    ];
    pub fn name(self) -> &'static str {
        ["Trill", "Short trill", "Mordent", "Turn", "Inverted turn"][self as usize]
    }
    /// Whether it uses the note above, or below.
    pub fn uses(self, above: bool) -> bool {
        match self {
            OrnamentKind::Trill | OrnamentKind::ShortTrill => above,
            OrnamentKind::Mordent => !above,
            OrnamentKind::Turn | OrnamentKind::InvertedTurn => true,
        }
    }
}

/// A sign for quick notes around the highest of an event.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Ornament {
    pub kind: OrnamentKind,
    /// The alteration of the sounding note a step above or below, where the sign gives one.
    /// Otherwise it follows from the key and what came before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub above: Option<i8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub below: Option<i8>,
    /// For a trill, a wavy line until the note ends, ties included.
    #[serde(default, skip_serializing_if = "is_default")]
    pub line: bool,
}

impl Ornament {
    pub fn new(kind: OrnamentKind) -> Ornament {
        Ornament { kind, above: None, below: None, line: false }
    }
    pub fn alter(&self, above: bool) -> Option<i8> {
        if above { self.above } else { self.below }
    }
    pub fn set_alter(&mut self, above: bool, alter: Option<i8>) {
        *(if above { &mut self.above } else { &mut self.below }) = alter;
    }
    /// Changes the signs so that they mean the same after the note they are on moves.
    pub(crate) fn follow(&mut self, from: Pitch, by: Interval) {
        let to = from.transpose(by);
        for above in [true, false] {
            let d = if above { 1 } else { -1 };
            let near = self.alter(above).map(|a| Pitch::from_diatonic(from.diatonic() + d, a).transpose(by));
            self.set_alter(above, near.filter(|p| p.diatonic() == to.diatonic() + d).map(|p| p.alter));
        }
    }
}

/// The notes of a chord played one after another.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Arpeggio {
    /// From the bottom.
    Up,
    Down,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Dynamic {
    /// To or from nothing.
    N,
    Pppp,
    Ppp,
    Pp,
    P,
    Mp,
    Mf,
    F,
    Ff,
    Fff,
    Ffff,
    Fp,
    Sfp,
    Sf,
    Sfz,
    Sffz,
    Fz,
    Rf,
    Rfz,
}

impl Dynamic {
    pub const ALL: [Dynamic; 19] = [
        Dynamic::N, Dynamic::Pppp, Dynamic::Ppp, Dynamic::Pp, Dynamic::P, Dynamic::Mp, Dynamic::Mf, Dynamic::F,
        Dynamic::Ff, Dynamic::Fff, Dynamic::Ffff, Dynamic::Fp, Dynamic::Sfp, Dynamic::Sf, Dynamic::Sfz, Dynamic::Sffz,
        Dynamic::Fz, Dynamic::Rf, Dynamic::Rfz,
    ];
    pub fn name(self) -> &'static str {
        [
            "n", "pppp", "ppp", "pp", "p", "mp", "mf", "f", "ff", "fff", "ffff", "fp", "sfp", "sf", "sfz", "sffz", "fz", "rf", "rfz",
        ][self as usize]
    }
    /// Whether it is only for the note it is on, and leaves the loudness as it was.
    pub fn passes(self) -> bool {
        matches!(self, Dynamic::Sf | Dynamic::Sfz | Dynamic::Sffz | Dynamic::Fz | Dynamic::Rf | Dynamic::Rfz)
    }
    /// Whether it is loud for a moment and then soft.
    pub fn drops(self) -> bool {
        matches!(self, Dynamic::Fp | Dynamic::Sfp)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Note {
    pub pitch: Pitch,
    /// Tied to the same pitch in the next event of this voice.
    #[serde(default, skip_serializing_if = "is_default")]
    pub tie: bool,
    #[serde(default, skip_serializing_if = "is_default")]
    pub reminder: Reminder,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finger: Option<crate::Finger>,
    /// The string to play it on, from 1, the highest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub string: Option<u8>,
    /// Of unpitched percussion the kit says it instead.
    #[serde(default, skip_serializing_if = "crate::Head::is_normal")]
    pub head: crate::Head,
}

impl Note {
    pub fn new(pitch: Pitch) -> Self {
        Note { pitch, tie: false, reminder: Reminder::None, finger: None, string: None, head: crate::Head::Normal }
    }
}

/// Small notes played in passing on one side of a note. They take no time in the measure.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Graces {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<Grace>,
    /// A stroke through the first stem: as quick as can be.
    #[serde(default, skip_serializing_if = "is_default")]
    pub slash: bool,
    /// Slurred to the note they belong to.
    #[serde(default, skip_serializing_if = "is_default")]
    pub slur: bool,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Grace {
    /// Only how it is written. Never in a tuplet.
    pub dur: Dur,
    /// Lowest first. A tie leads to the same pitch in the next of them, or in the note they are before.
    #[serde(rename = "pitches", with = "bare")]
    pub notes: Vec<Note>,
    /// Never one that is about how a note ends, nor a fermata.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub artics: Vec<Articulation>,
    /// The notes beside its highest are those of the key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ornament: Option<OrnamentKind>,
}

impl Grace {
    pub fn new(dur: Dur, pitches: impl IntoIterator<Item = Pitch>) -> Self {
        Grace { dur, notes: pitches.into_iter().map(Note::new).collect(), artics: vec![], ornament: None }
    }
    pub fn pitches(&self) -> impl Iterator<Item = Pitch> {
        self.notes.iter().map(|n| n.pitch)
    }
}

/// Notes with nothing more to say than their pitch are written as that alone.
mod bare {
    use super::*;
    use serde::{Deserializer, Serializer};

    #[derive(Serialize, Deserialize)]
    #[serde(untagged)]
    enum Either {
        Pitch(Pitch),
        Note(Note),
    }

    pub fn serialize<S: Serializer>(notes: &[Note], s: S) -> Result<S::Ok, S::Error> {
        s.collect_seq(notes.iter().map(|n| if *n == Note::new(n.pitch) { Either::Pitch(n.pitch) } else { Either::Note(*n) }))
    }
    pub fn deserialize<'d, D: Deserializer<'d>>(d: D) -> Result<Vec<Note>, D::Error> {
        let all = Vec::<Either>::deserialize(d)?;
        Ok(all.into_iter().map(|e| match e { Either::Pitch(p) => Note::new(p), Either::Note(n) => n }).collect())
    }
}

/// Most grace notes in a row.
pub const MAX_GRACES: usize = 64;

/// Names one of the graces of an event.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub struct GraceId {
    /// After the note rather than before it.
    pub after: bool,
    pub index: usize,
}

/// Orders everything read in one measure, graces included, for accidentals.
pub type Moment = (Frac, u8, usize);

/// What joins a syllable to the next of its verse.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Follow {
    /// Nothing: the word ends.
    #[default]
    Space,
    /// The word goes on.
    Hyphen,
    /// The word ends, but is held under the notes that have no syllable of their own.
    Line,
}

/// What is sung to a note in one verse.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Syllable {
    /// From 0.
    #[serde(default, skip_serializing_if = "is_default")]
    pub verse: u8,
    pub text: String,
    #[serde(default, skip_serializing_if = "is_default")]
    pub follow: Follow,
}

pub const MAX_VERSES: u8 = 12;
/// Joins the vowels of two words sung to one note.
pub const ELISION: char = '‿';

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
    /// Where that was moved to.
    #[serde(default, skip_serializing_if = "is_default")]
    pub dynamic_moved: Moved,
    #[serde(default, skip_serializing_if = "is_default")]
    pub slur_start: bool,
    #[serde(default, skip_serializing_if = "is_default")]
    pub slur_end: bool,
    /// A second slur over or across the others, such as a phrase mark.
    #[serde(default, skip_serializing_if = "is_default")]
    pub phrase_start: bool,
    #[serde(default, skip_serializing_if = "is_default")]
    pub phrase_end: bool,
    /// Slurs from here to other voices.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub leaps: Vec<Leap>,
    /// Tremolo strokes, on top of any flags or beams.
    #[serde(default, skip_serializing_if = "is_default")]
    pub tremolo: u8,
    /// For a tremolo between two notes or chords, the second, lowest first. Each is written with
    /// the event's whole value.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub alternate: Vec<Note>,
    /// Grace notes leading to this note. Rests have none.
    #[serde(default, skip_serializing_if = "is_default")]
    pub before: Graces,
    /// Grace notes leading away from it, as at the end of a trill.
    #[serde(default, skip_serializing_if = "is_default")]
    pub after: Graces,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ornament: Option<Ornament>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arpeggio: Option<Arpeggio>,
    /// Slides to the next note of the voice through those between.
    #[serde(default, skip_serializing_if = "is_default")]
    pub gliss: bool,
    /// One for each verse that has one, in order. Rests have none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lyrics: Vec<Syllable>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub set: ByHand,
}

/// Up or down: which way a stem points, or on which side a slur is.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Way {
    Up,
    Down,
}

impl Way {
    pub fn of(up: bool) -> Way {
        if up { Way::Up } else { Way::Down }
    }
}

/// How a note goes with the one before it under a beam.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Beaming {
    /// As the time signature has it.
    #[default]
    Usual,
    Apart,
    Together,
}

/// What was chosen for a note by hand that the rules would decide otherwise.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct ByHand {
    #[serde(default, skip_serializing_if = "is_default")]
    pub stem: Option<Way>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub beam: Beaming,
    /// For the slur that starts here.
    #[serde(default, skip_serializing_if = "is_default")]
    pub slur: Option<Way>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub phrase: Option<Way>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub slur_bend: Bends,
    #[serde(default, skip_serializing_if = "is_default")]
    pub phrase_bend: Bends,
    /// How many staves below its own the note is written: see [`Score::written_on`].
    #[serde(default, skip_serializing_if = "is_default")]
    pub cross: i8,
}

/// How far a slur was pulled from where it would be, in tenths of a staff space: its ends to the
/// right and up, and its middle up.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct Bend {
    #[serde(default, skip_serializing_if = "is_default")]
    pub start: [i16; 2],
    #[serde(default, skip_serializing_if = "is_default")]
    pub end: [i16; 2],
    #[serde(default, skip_serializing_if = "is_default")]
    pub middle: i16,
}

impl Bend {
    fn each(&self) -> [i16; 5] {
        [self.start[0], self.start[1], self.end[0], self.end[1], self.middle]
    }
    pub fn is_near(&self) -> bool {
        self.each().iter().all(|x| (-FURTHEST..=FURTHEST).contains(x))
    }
    pub fn clamped(self) -> Bend {
        let near = |x: i16| x.clamp(-FURTHEST, FURTHEST);
        Bend { start: self.start.map(near), end: self.end.map(near), middle: near(self.middle) }
    }
}

/// The score and the parts are laid out differently, so each has its own.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct Bends {
    #[serde(default, skip_serializing_if = "is_default")]
    pub score: Bend,
    #[serde(default, skip_serializing_if = "is_default")]
    pub part: Bend,
}

impl Bends {
    pub fn of(&self, part: bool) -> Bend {
        if part { self.part } else { self.score }
    }
    pub fn of_mut(&mut self, part: bool) -> &mut Bend {
        if part { &mut self.part } else { &mut self.score }
    }
    pub fn is_near(&self) -> bool {
        self.score.is_near() && self.part.is_near()
    }
}

/// What was chosen by hand about a slur.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct SlurShape {
    /// Its side.
    pub way: Option<Way>,
    pub bends: Bends,
}

/// One slur, by the note it starts on.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum SlurId {
    Slur(Loc),
    Phrase(Loc),
    /// To another voice, or on another staff.
    Leap(Loc, Loc),
}

impl Event {
    pub fn rest(dur: Dur) -> Self {
        Event::chord(dur, vec![])
    }
    pub fn chord(dur: Dur, mut notes: Vec<Note>) -> Self {
        sort_notes(&mut notes);
        Event {
            dur,
            notes,
            artics: vec![],
            dynamic: None,
            dynamic_moved: Moved::default(),
            leaps: vec![],
            slur_start: false,
            slur_end: false,
            phrase_start: false,
            phrase_end: false,
            tremolo: 0,
            alternate: vec![],
            before: Graces::default(),
            after: Graces::default(),
            ornament: None,
            arpeggio: None,
            gliss: false,
            lyrics: vec![],
            set: ByHand::default(),
        }
    }
    /// Whether a slur starts here and whether one ends, among the usual ones or the phrase marks.
    pub fn slur_ends(&self, phrase: bool) -> (bool, bool) {
        if phrase { (self.phrase_start, self.phrase_end) } else { (self.slur_start, self.slur_end) }
    }
    pub fn slur_ends_mut(&mut self, phrase: bool) -> (&mut bool, &mut bool) {
        if phrase { (&mut self.phrase_start, &mut self.phrase_end) } else { (&mut self.slur_start, &mut self.slur_end) }
    }
    pub fn syllable(&self, verse: u8) -> Option<&Syllable> {
        self.lyrics.iter().find(|s| s.verse == verse)
    }
    /// The highest note, which is the one an ornament is about.
    pub fn top(&self) -> Option<Pitch> {
        self.notes.last().map(|n| n.pitch)
    }
    pub fn graces(&self, after: bool) -> &Graces {
        if after { &self.after } else { &self.before }
    }
    pub fn grace(&self, id: GraceId) -> Option<&Grace> {
        self.graces(id.after).notes.get(id.index)
    }
    /// Whether a note of a grace is tied, and where to: the next grace, or `None` for the note itself.
    pub fn grace_tie(&self, id: GraceId, pitch: Pitch) -> Option<Option<GraceId>> {
        self.grace(id)?.notes.iter().find(|n| n.tie && n.pitch == pitch)?;
        let next = GraceId { index: id.index + 1, ..id };
        match self.grace(next) {
            Some(g) => g.pitches().any(|p| p == pitch).then_some(Some(next)),
            None => (!id.after && self.notes.iter().any(|n| n.pitch == pitch)).then_some(None),
        }
    }
    /// Takes off ties of graces that lead nowhere. Returns how many.
    pub fn drop_loose_graces_ties(&mut self) -> usize {
        let tied = |(id, g): (GraceId, &Grace)| g.notes.iter().filter(|n| n.tie).map(move |n| (id, n.pitch)).collect::<Vec<_>>();
        let all: Vec<(GraceId, Pitch)> = self.all_graces().flat_map(tied).collect();
        let loose: Vec<_> = all.into_iter().filter(|(id, p)| self.grace_tie(*id, *p).is_none()).collect();
        loose.iter().for_each(|(id, p)| self.notes_at(Some(*id), *p).for_each(|n| n.tie = false));
        loose.len()
    }
    /// Every grace note, in the order they are played.
    pub fn all_graces(&self) -> impl Iterator<Item = (GraceId, &Grace)> {
        [false, true].into_iter().flat_map(|after| {
            self.graces(after).notes.iter().enumerate().map(move |(index, g)| (GraceId { after, index }, g))
        })
    }
    /// Every pitch, graces included.
    pub fn pitches(&self) -> impl Iterator<Item = Pitch> {
        let graces = self.before.notes.iter().chain(&self.after.notes);
        self.all_notes().map(|n| n.pitch).chain(graces.flat_map(Grace::pitches))
    }
    /// The notes of this pitch, or of a grace's.
    pub(crate) fn notes_at(&mut self, grace: Option<GraceId>, pitch: Pitch) -> impl Iterator<Item = &mut Note> {
        let all: Vec<&mut Note> = match grace {
            None => self.notes.iter_mut().chain(&mut self.alternate).collect(),
            Some(id) => {
                let g = if id.after { &mut self.after } else { &mut self.before };
                g.notes.get_mut(id.index).into_iter().flat_map(|g| &mut g.notes).collect()
            }
        };
        all.into_iter().filter(move |n| n.pitch == pitch)
    }
    pub(crate) fn pitches_mut(&mut self) -> impl Iterator<Item = &mut Pitch> {
        let graces = self.before.notes.iter_mut().chain(&mut self.after.notes);
        let notes = self.notes.iter_mut().chain(&mut self.alternate);
        notes.map(|n| &mut n.pitch).chain(graces.flat_map(|g| g.notes.iter_mut().map(|n| &mut n.pitch)))
    }
    /// When this event, starting at `at`, or one of its graces is read.
    pub fn moment(&self, at: Frac, grace: Option<GraceId>) -> Moment {
        match grace {
            None => (at, 2, 0),
            Some(g) if g.after => (at + self.dur.len(), 0, g.index),
            Some(g) => (at, 1, g.index),
        }
    }
    /// Every note, both sides of a two-note tremolo included.
    pub fn all_notes(&self) -> impl Iterator<Item = &Note> {
        self.notes.iter().chain(&self.alternate)
    }
    pub fn is_rest(&self) -> bool {
        self.notes.is_empty()
    }
}

pub(crate) fn sort_notes(notes: &mut [Note]) {
    notes.sort_by_key(|n| (n.pitch.diatonic(), n.pitch.alter));
}

/// A slur to a note in another voice, or on another staff of the part.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Leap {
    /// Which staff of the part.
    pub staff: usize,
    pub voice: usize,
    /// How long after the start of the first note the last one starts, or is held.
    pub len: Frac,
    #[serde(default, skip_serializing_if = "is_default")]
    pub way: Option<Way>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub bend: Bends,
}

/// Most of those that can start on one note.
pub const MOST_LEAPS: usize = 4;

/// Most tremolo strokes that can be written.
pub const MAX_STROKES: u8 = 5;

/// A staff, by part and index within the part.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord, Serialize, Deserialize)]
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

/// A measure, and how far into it.
pub type Place = (usize, Frac);

impl Score {
    /// How loud a part is to be heard, 1 being as usual and 0 silent.
    pub fn gain(&self, part: usize) -> f32 {
        let mix = self.parts[part].mix;
        let heard = if self.parts.iter().any(|p| p.mix.solo) { mix.solo } else { !mix.mute };
        if heard { 10f32.powf(f32::from(mix.loudness) / 20.0) } else { 0.0 }
    }
    pub fn new(title: &str, instruments: Vec<Instrument>, measures: usize, time: TimeSig, key: Key) -> Self {
        let mut infos = vec![MeasureInfo::new(time, key); measures.max(1)];
        if let Some(last) = infos.last_mut() {
            last.barline = Barline::Final;
        }
        Score {
            header: Header { title: title.into(), ..Default::default() },
            style: Style::default(),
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
    /// Whether a measure is counted: not a pickup, nor what is left of a measure that a repeat or
    /// double bar divides.
    pub fn is_counted(&self, measure: usize) -> bool {
        let short = |m: usize| self.measures[m].len() < self.measures[m].time.len();
        let rest_of = |m: usize| short(m) && self.measures[m].len() + self.measures[measure].len() == self.measures[m].time.len() && self.is_counted(m);
        !short(measure) || measure.checked_sub(1).is_some_and(|before| !rest_of(before))
    }
    /// How far into its time signature a measure begins. A pickup ends on the barline, and so
    /// begins late, as does what is left after a repeat.
    pub fn late(&self, measure: usize) -> Frac {
        let i = &self.measures[measure];
        if self.is_counted(measure) { Frac::ZERO } else { i.time.len() - i.len() }
    }
    /// The number of a measure as printed. A pickup is 0, and what isn't counted later has that of
    /// the measure before.
    pub fn measure_number(&self, measure: usize) -> usize {
        (0..=measure).filter(|m| self.is_counted(*m)).count()
    }
    /// The first measure with a number, or the one with a rehearsal mark, going by the mark if both fit.
    pub fn find_measure(&self, what: &str) -> Option<usize> {
        let what = what.trim();
        let marked = |i: &MeasureInfo| i.rehearsal.as_ref().is_some_and(|r| r.trim().to_lowercase() == what.to_lowercase());
        let number = || {
            let n: usize = what.parse().ok()?;
            let mut all = 0;
            (0..self.measures.len()).find(|m| {
                all += usize::from(self.is_counted(*m));
                all == n
            })
        };
        self.measures.iter().position(marked).filter(|_| !what.is_empty()).or_else(number)
    }
    /// The slurs of a voice, or its phrase marks, by the notes at both ends. No two overlap.
    pub fn slurs(&self, staff: StaffId, voice: usize, phrase: bool) -> Vec<(Place, Place)> {
        let mut out = Vec::new();
        let mut open = None;
        for measure in 0..self.measures.len() {
            for (at, e) in with_onsets(self.voice(staff, measure, voice)) {
                let (start, end) = e.slur_ends(phrase);
                if end {
                    out.extend(open.take().map(|from| (from, (measure, at))));
                }
                if start {
                    open = Some((measure, at));
                }
            }
        }
        out
    }
    /// Room given above a staff everywhere, or on the line of a measure.
    pub fn room(&self, staff: StaffId, measure: Option<usize>) -> Room {
        let s = &self.parts[staff.part].staves[staff.staff];
        measure.map_or(s.room, |m| s.measures[m].room)
    }
    /// What was chosen by hand about a slur.
    pub fn slur_shape(&self, id: SlurId) -> SlurShape {
        let shape = |l: Loc| self.event(l).map(|e| match id {
            SlurId::Slur(_) => SlurShape { way: e.set.slur, bends: e.set.slur_bend },
            SlurId::Phrase(_) => SlurShape { way: e.set.phrase, bends: e.set.phrase_bend },
            SlurId::Leap(_, to) => e.leaps.iter().find(|x| self.leaps_to(l, **x) == Some(to)).map(|l| SlurShape { way: l.way, bends: l.bend }).unwrap_or_default(),
        });
        let (SlurId::Slur(l) | SlurId::Phrase(l) | SlurId::Leap(l, _)) = id;
        shape(l).unwrap_or_default()
    }
    /// The notes at both ends of a slur, if there is one.
    pub fn slur_ends(&self, id: SlurId) -> Option<(Loc, Loc)> {
        let (from, phrase) = match id {
            SlurId::Slur(l) => (l, false),
            SlurId::Phrase(l) => (l, true),
            SlurId::Leap(l, to) => return self.event(l)?.leaps.iter().any(|x| self.leaps_to(l, *x) == Some(to)).then_some((l, to)),
        };
        if from.staff.part >= self.parts.len() || from.staff.staff >= self.parts[from.staff.part].staves.len() {
            return None;
        }
        let all = self.slurs(from.staff, from.voice, phrase);
        let (_, (measure, at)) = *all.iter().find(|s| s.0 == (from.measure, from.at))?;
        Some((from, Loc { measure, at, ..from }))
    }
    /// The slurs of a part from one voice to another, by the notes at both ends.
    pub fn leaps(&self, part: usize) -> Vec<(Loc, Loc)> {
        let mut out = Vec::new();
        for staff in (0..self.parts[part].staves.len()).map(|staff| StaffId { part, staff }) {
            for (measure, m) in self.parts[part].staves[staff.staff].measures.iter().enumerate() {
                for (voice, events) in m.voices.iter().enumerate() {
                    for (at, e) in with_onsets(events).filter(|(_, e)| !e.leaps.is_empty()) {
                        let from = Loc { staff, measure, voice, at };
                        out.extend(e.leaps.iter().filter_map(|l| Some((from, self.leaps_to(from, *l)?))));
                    }
                }
            }
        }
        out
    }
    /// The note a slur to another voice ends on, if there still is one: the last that has started by then.
    pub fn leaps_to(&self, from: Loc, leap: Leap) -> Option<Loc> {
        let staff = StaffId { staff: leap.staff, ..from.staff };
        if leap.voice >= VOICES || leap.staff >= self.parts[staff.part].staves.len() {
            return None;
        }
        let (mut measure, mut at) = (from.measure, from.at + leap.len);
        while at >= self.measures[measure].len() && measure + 1 < self.measures.len() {
            at = at - self.measures[measure].len();
            measure += 1;
        }
        // Just after that moment, so that what starts there is found.
        let last = with_onsets(self.voice(staff, measure, leap.voice)).take_while(|(t, _)| *t <= at).last();
        let place = Loc { staff, measure, voice: leap.voice, at: last.map_or(Frac::ZERO, |l| l.0) };
        let mut found = match last {
            Some((_, e)) => Some((place, e)),
            None => self.previous_event(place),
        };
        while let Some((l, e)) = found {
            if (l.measure, l.at) <= (from.measure, from.at) {
                return None;
            }
            if !e.is_rest() {
                return Some(l);
            }
            found = self.previous_event(l);
        }
        None
    }
    /// The event before the one at `loc` in the same voice, crossing barlines.
    pub fn previous_event(&self, loc: Loc) -> Option<(Loc, &Event)> {
        let last = |measure: usize, end: Option<Frac>| {
            let v = with_onsets(self.voice(loc.staff, measure, loc.voice));
            v.take_while(|(at, _)| end.is_none_or(|end| *at < end)).last().map(|(at, e)| (Loc { measure, at, ..loc }, e))
        };
        last(loc.measure, Some(loc.at)).or_else(|| last(loc.measure.checked_sub(1)?, None).filter(|_| loc.at.is_zero()))
    }
    /// The nearest note after or before a place in its voice that a syllable can be sung to, past
    /// rests, silent measures and what is only held by ties.
    pub fn sung_beside(&self, loc: Loc, back: bool) -> Option<Loc> {
        let mut at = loc;
        loop {
            let next = if back { self.previous_event(at) } else { self.next_event(at) };
            at = match next {
                Some((l, _)) => l,
                None if back && !at.at.is_zero() => Loc { at: Frac::ZERO, ..at },
                None if back => Loc { measure: at.measure.checked_sub(1)?, at: Frac::ZERO, ..at },
                None => Loc { measure: Some(at.measure + 1).filter(|m| *m < self.measures.len())?, at: Frac::ZERO, ..at },
            };
            if self.is_struck(at) {
                return Some(at);
            }
        }
    }
    /// Whether a note starts here, rather than a rest or something tied from the note before.
    pub fn is_struck(&self, loc: Loc) -> bool {
        let Some(e) = self.event(loc).filter(|e| !e.is_rest()) else { return false };
        let before = self.previous_event(loc).map(|b| b.1);
        !e.notes.iter().all(|n| before.is_some_and(|b| b.notes.iter().any(|m| m.tie && m.pitch == n.pitch)))
    }
    /// Where the hairpins over a staff start and end.
    pub fn ends_above(&self, staff: StaffId) -> Vec<(usize, Frac)> {
        let mut out = Vec::new();
        for m in 0..self.measures.len() {
            for d in self.staff_measure(staff, m).directions.iter().filter(|d| d.above) {
                if let Some(len) = d.kind.len() {
                    out.extend([(m, d.at), self.after_barline(self.later((m, d.at), len))]);
                }
            }
        }
        out
    }
    /// Whether the dynamic of an event is for the upper voices alone, over the staff: when the lower
    /// ones have another there, or when it belongs to a hairpin over the staff. `ends` are those of
    /// [`Score::ends_above`].
    pub fn dynamic_is_above(&self, loc: Loc, ends: &[(usize, Frac)]) -> bool {
        is_upper(loc.voice) && (ends.contains(&(loc.measure, loc.at)) || self.lower_dynamic(loc.staff, loc.measure, loc.at))
    }
    /// Whether there is a dynamic at a moment that isn't for the upper voices.
    fn lower_dynamic(&self, staff: StaffId, measure: usize, at: Frac) -> bool {
        let here = self.staff_measure(staff, measure);
        let lower = here.voices.iter().enumerate().filter(|v| !is_upper(v.0));
        { lower }.any(|(_, v)| with_onsets(v).any(|(t, e)| t == at && e.dynamic.is_some()))
            || here.directions.iter().any(|d| d.at == at && !d.above && matches!(d.kind, DirectionKind::Dynamic(_)))
    }
    /// Whether a staff is for singing, so that its words go under it and other marks above.
    pub fn is_sung(&self, staff: StaffId) -> bool {
        let part = &self.parts[staff.part];
        let events = || part.staves[staff.staff].measures.iter().flat_map(|m| m.voices.iter().flatten());
        part.instrument.family == crate::Family::Voice || events().any(|e| !e.lyrics.is_empty())
    }
    /// The last event that the highest note of one is held through by ties. One with an ornament of
    /// its own is not a part of the one before.
    pub fn held_to(&self, mut loc: Loc) -> Loc {
        let Some(top) = self.event(loc).and_then(Event::top) else { return loc };
        while self.event(loc).is_some_and(|e| e.notes.iter().any(|n| n.tie && n.pitch == top))
            && let Some((next, e)) = self.next_event(loc)
            && e.ornament.is_none()
            && e.notes.iter().any(|n| n.pitch == top)
        {
            loc = next;
        }
        loc
    }
    /// The trill with a line that started before this event and goes on through it.
    pub fn trill_into(&self, loc: Loc) -> Option<Loc> {
        let mut at = loc;
        while self.event(at)?.ornament.is_none() {
            let (before, e) = self.previous_event(at)?;
            if !e.notes.iter().any(|n| n.tie) {
                return None;
            }
            at = before;
        }
        let line = at != loc && self.event(at)?.ornament.is_some_and(|o| o.kind == OrnamentKind::Trill && o.line);
        let end = self.held_to(at);
        (line && (end.measure, end.at) >= (loc.measure, loc.at)).then_some(at)
    }
    /// The sounding note a step above or below the highest at `loc`, as its ornament has it.
    pub fn neighbour(&self, loc: Loc, above: bool) -> Option<Pitch> {
        let e = self.event(loc)?;
        let step = if above { 1 } else { -1 };
        let given = e.ornament.and_then(|o| o.alter(above)).zip(e.top());
        given.map(|(a, top)| Pitch::from_diatonic(top.diatonic() + step, a)).or_else(|| self.usual_neighbour(loc, above))
    }
    /// The same if the ornament has no sign for it.
    pub fn usual_neighbour(&self, loc: Loc, above: bool) -> Option<Pitch> {
        let (_, to_written) = self.written_key(loc.staff.part, loc.measure, true);
        let top = self.event(loc)?.top()?.transpose(to_written);
        let d = top.diatonic() + if above { 1 } else { -1 };
        Some(Pitch::from_diatonic(d, self.implied_alter(loc, None, d, true)).transpose(to_written.inverse()))
    }
    /// The sounding note a step above or below the highest of a grace, as an ornament on it has it.
    pub fn grace_neighbour(&self, loc: Loc, id: GraceId, above: bool) -> Option<Pitch> {
        let (_, to_written) = self.written_key(loc.staff.part, loc.measure, true);
        let top = self.event(loc)?.grace(id)?.pitches().last()?.transpose(to_written);
        let d = top.diatonic() + if above { 1 } else { -1 };
        Some(Pitch::from_diatonic(d, self.implied_alter(loc, Some(id), d, true)).transpose(to_written.inverse()))
    }
    pub fn direction(&self, id: DirectionId) -> Option<&Direction> {
        let staff = self.parts.get(id.staff.part)?.staves.get(id.staff.staff)?;
        staff.measures.get(id.measure)?.directions.get(id.index)
    }
    /// How far a mark was moved, if there is one.
    pub fn moved(&self, id: MarkId) -> Option<Moved> {
        match id {
            MarkId::Direction(id) => self.direction(id).map(|d| d.moved),
            MarkId::Dynamic(loc) => self.event(loc).filter(|e| e.dynamic.is_some()).map(|e| e.dynamic_moved),
            MarkId::Slur(_) => None,
            MarkId::Heading(id) => self.measures.get(id.measure)?.heading_moved(id.heading),
        }
    }
    /// The moment `len` after another, staying before a barline rather than after it. Stops at the
    /// end of the score.
    pub fn later(&self, (mut measure, at): (usize, Frac), len: Frac) -> (usize, Frac) {
        let mut at = at + len;
        while at > self.measures[measure].len() {
            if measure + 1 == self.measures.len() {
                return (measure, self.measures[measure].len());
            }
            at = at - self.measures[measure].len();
            measure += 1;
        }
        (measure, at)
    }
    /// The moments in a measure, by its end at the latest, where gradual changes of speed are over.
    pub fn paces_ending_in(&self, measure: usize) -> Vec<Frac> {
        let starts = (0..=measure).flat_map(|m| self.measures[m].tempos.iter().map(move |t| (m, t)));
        let ends = starts.filter_map(|(m, t)| if let Pace::Gradual(g) = &t.kind { Some(self.later((m, t.at), g.len)) } else { None });
        ends.filter(|e| e.0 == measure).map(|e| e.1).collect()
    }
    /// The same moment, after a barline rather than before it.
    pub fn after_barline(&self, (m, at): (usize, Frac)) -> (usize, Frac) {
        if at == self.measures[m].len() && m + 1 < self.measures.len() { (m + 1, Frac::ZERO) } else { (m, at) }
    }
    /// Time from one moment to a later one.
    pub fn between(&self, from: (usize, Frac), to: (usize, Frac)) -> Frac {
        let whole: Frac = self.measures[from.0..to.0.max(from.0)].iter().map(MeasureInfo::len).sum();
        whole + to.1 - from.1
    }
    /// The clef in force at a moment, by the offset from a measure's start.
    pub fn clef_on(&self, staff: StaffId, measure: usize, at: Frac) -> Clef {
        let later = self.staff_measure(staff, measure).clefs.iter().rev().find(|c| c.at <= at);
        let later = later.filter(|_| !self.parts[staff.part].at(measure).is_kit());
        later.map_or_else(|| self.clef_at(staff, measure), |c| c.clef)
    }
    /// The clefs that differ from the one before within a measure, after its start.
    pub fn clef_changes(&self, staff: StaffId, measure: usize) -> Vec<ClefChange> {
        let mut changes = self.staff_measure(staff, measure).clefs.clone();
        if self.parts[staff.part].at(measure).is_kit() {
            changes.clear();
        }
        if !changes.is_empty() {
            let mut now = self.clef_at(staff, measure);
            changes.retain(|c| std::mem::replace(&mut now, c.clef) != c.clef);
        }
        changes
    }
    /// The clef in force at the start of a measure.
    pub fn clef_at(&self, staff: StaffId, measure: usize) -> Clef {
        let part = &self.parts[staff.part];
        let instrument = part.at(measure);
        if instrument.is_kit() {
            return Clef::Percussion;
        }
        // Another instrument starts with its own clef.
        let from = part.change_before(measure).map_or(0, |c| c.measure);
        let measure = measure - from;
        let measures = &part.staves[staff.staff].measures[from..];
        let before = || measures[..measure].iter().rev().find_map(|m| m.clefs.last().map(|c| c.clef).or(m.clef));
        measures[measure]
            .clef
            .or_else(before)
            .unwrap_or(instrument.clef(staff.staff))
    }
    /// The key a player reads, and the interval from sounding to written pitch.
    pub fn written_key(&self, part: usize, measure: usize, concert: bool) -> (Key, Interval) {
        let key = self.measures[measure].key;
        let instrument = self.parts[part].at(measure);
        if instrument.is_kit() {
            return (Key::default(), Interval::UNISON);
        }
        let t = instrument.transposition;
        if !concert {
            return key.transpose(t.inverse());
        }
        // Concert scores still write piccolo, contrabassoon and basses at their usual octave.
        let octaves = if t.chromatic % 12 == 0 { t.inverse() } else { Interval::UNISON };
        (key, octaves)
    }
    /// The alteration a bare note would have at this written staff step: from the key, or from an
    /// earlier accidental in the measure. The note may be a grace of the one at `loc`.
    pub fn implied_alter(&self, loc: Loc, grace: Option<GraceId>, written_diatonic: i32, concert: bool) -> i8 {
        let (key, to_written) = self.written_key(loc.staff.part, loc.measure, concert);
        let here = self.event(loc).map_or((loc.at, 2, 0), |e| e.moment(loc.at, grace));
        // What counts is the place on the staff.
        let staff = self.event(loc).map_or(loc.staff, |e| self.written_on(loc.staff, e));
        let lines = self.octaves(staff, loc.measure);
        let place = |diatonic: i32, at: Frac| diatonic - 7 * i32::from(in_octaves(&lines, at));
        let written = place(written_diatonic, loc.at);
        let mut best: Option<(Moment, i8)> = None;
        for crate::Shown { at, event: e, .. } in self.shown(staff, loc.measure) {
            let notes = e.all_notes().map(|n| (e.moment(at, None), n.pitch));
            let graces = e.all_graces().flat_map(|(id, g)| g.pitches().map(move |p| (e.moment(at, Some(id)), p)));
            for (when, pitch) in notes.chain(graces) {
                let p = pitch.transpose(to_written);
                if when < here && place(p.diatonic(), at) == written && best.is_none_or(|(b, _)| when >= b) {
                    best = Some((when, p.alter));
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

/// The most times a repeat can be played.
pub const MOST_TIMES: u8 = 32;
