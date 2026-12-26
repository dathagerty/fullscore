use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;
use std::str::FromStr;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub enum Step {
    C,
    D,
    E,
    F,
    G,
    A,
    B,
}

impl Step {
    pub const ALL: [Step; 7] = [Step::C, Step::D, Step::E, Step::F, Step::G, Step::A, Step::B];
    pub fn letter(self) -> char {
        ['C', 'D', 'E', 'F', 'G', 'A', 'B'][self as usize]
    }
    pub fn from_letter(c: char) -> Option<Step> {
        Step::ALL.into_iter().find(|s| s.letter() == c.to_ascii_uppercase())
    }
    fn semitones(self) -> i32 {
        [0, 2, 4, 5, 7, 9, 11][self as usize]
    }
}

/// A spelled pitch. F sharp and G flat are different pitches with the same [`midi`](Pitch::midi).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Pitch {
    pub step: Step,
    /// Semitones above the natural: 1 is a sharp, -1 a flat. Between -2 and 2.
    pub alter: i8,
    /// Scientific octave: middle C is C4.
    pub octave: i8,
}

impl Pitch {
    pub fn new(step: Step, alter: i8, octave: i8) -> Self {
        Pitch { step, alter, octave }
    }
    /// Staff steps above C0, ignoring the accidental.
    pub fn diatonic(self) -> i32 {
        self.octave as i32 * 7 + self.step as i32
    }
    pub fn from_diatonic(d: i32, alter: i8) -> Self {
        Pitch { step: Step::ALL[d.rem_euclid(7) as usize], alter, octave: d.div_euclid(7) as i8 }
    }
    /// Whether scores may hold this pitch: up to a double accidental, within the octaves of the file format.
    pub fn is_valid(self) -> bool {
        self.alter.abs() <= 2 && (-1..=10).contains(&self.octave)
    }
    pub fn midi(self) -> i32 {
        (self.octave as i32 + 1) * 12 + self.step.semitones() + self.alter as i32
    }
    /// Spells a MIDI note the way `key` would, using raised or lowered degrees sensibly.
    pub fn from_midi(midi: i32, key: Key) -> Self {
        let octave = midi.div_euclid(12) - 1;
        // Notes on the line of fifths from flat to sharp, centred on the key.
        let pc = midi.rem_euclid(12);
        // Position on the line of fifths (C = 0) that has this pitch class and is nearest to
        // the middle of the key's scale (two fifths above its tonic).
        let base = (pc * 7).rem_euclid(12);
        let centre = key.fifths as i32 + 2;
        let fifth = (-3..=3).map(|k| base + 12 * k).min_by_key(|f| (f - centre).abs()).unwrap_or(base);
        let step = Step::ALL[(fifth * 4).rem_euclid(7) as usize];
        let alter = (fifth + 1).div_euclid(7);
        let mut p = Pitch::new(step, alter as i8, octave as i8);
        // B sharp and C flat belong to the neighbouring octave.
        p.octave += ((midi - p.midi()) / 12) as i8;
        p
    }
    /// The same sound by the name of the step beside, with one accidental at most: A flat for G sharp.
    pub fn respelled(self) -> Option<Self> {
        let beside = [1, -1].map(|d| Pitch::from_diatonic(self.diatonic() + d, 0));
        let named = beside.map(|p| (p, self.midi() - p.midi()));
        named.into_iter().filter(|(_, a)| a.abs() <= 1).min_by_key(|(_, a)| a.abs()).map(|(p, a)| Pitch { alter: a as i8, ..p }).filter(|p| p.is_valid())
    }
    /// Moves by an interval, or respells if the result would need a triple accidental.
    pub fn transpose(self, by: Interval) -> Self {
        let target = self.midi() + by.chromatic as i32;
        let mut d = self.diatonic() + by.diatonic as i32;
        loop {
            let natural = Pitch::from_diatonic(d, 0);
            let alter = target - natural.midi();
            if alter > 2 {
                d += 1;
            } else if alter < -2 {
                d -= 1;
            } else {
                return Pitch { alter: alter as i8, ..natural };
            }
        }
    }
}

impl fmt::Display for Pitch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let acc = ["bb", "b", "", "#", "##"][(self.alter.clamp(-2, 2) + 2) as usize];
        write!(f, "{}{}{}", self.step.letter(), acc, self.octave)
    }
}
impl FromStr for Pitch {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        let bad = || format!("invalid pitch {s:?}");
        let mut chars = s.chars();
        let step = chars.next().and_then(Step::from_letter).ok_or_else(bad)?;
        let rest = chars.as_str();
        let digits = rest.trim_start_matches(['#', 'b']);
        let alter = match &rest[..rest.len() - digits.len()] {
            "bb" => -2,
            "b" => -1,
            "" => 0,
            "#" => 1,
            "##" => 2,
            _ => return Err(bad()),
        };
        let octave: i8 = digits.parse().map_err(|_| bad())?;
        let pitch = Pitch { step, alter, octave };
        if pitch.is_valid() { Ok(pitch) } else { Err(bad()) }
    }
}
impl Serialize for Pitch {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}
impl<'de> Deserialize<'de> for Pitch {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        String::deserialize(d)?.parse().map_err(serde::de::Error::custom)
    }
}

/// A directed interval: staff steps and semitones.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct Interval {
    pub diatonic: i8,
    pub chromatic: i8,
}

impl Interval {
    /// Those to choose from, up to an octave.
    pub const NAMED: [(Interval, &str); 13] = [
        (Interval::new(1, 1), "Minor second"),
        (Interval::new(1, 2), "Major second"),
        (Interval::new(2, 3), "Minor third"),
        (Interval::new(2, 4), "Major third"),
        (Interval::new(3, 5), "Fourth"),
        (Interval::new(3, 6), "Augmented fourth"),
        (Interval::new(4, 6), "Diminished fifth"),
        (Interval::new(4, 7), "Fifth"),
        (Interval::new(5, 8), "Minor sixth"),
        (Interval::new(5, 9), "Major sixth"),
        (Interval::new(6, 10), "Minor seventh"),
        (Interval::new(6, 11), "Major seventh"),
        (Interval::new(7, 12), "Octave"),
    ];
    pub const UNISON: Interval = Interval { diatonic: 0, chromatic: 0 };
    pub const fn new(diatonic: i8, chromatic: i8) -> Self {
        Interval { diatonic, chromatic }
    }
    pub fn inverse(self) -> Self {
        Interval::new(-self.diatonic, -self.chromatic)
    }
    /// How far this interval moves a key around the circle of fifths.
    fn fifths(self) -> i32 {
        self.chromatic as i32 * 7 - self.diatonic as i32 * 12
    }
}

/// A key signature: sharps if positive, flats if negative.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Key {
    pub fifths: i8,
}

impl Key {
    pub fn new(fifths: i8) -> Self {
        Key { fifths }
    }
    pub fn alter(self, step: Step) -> i8 {
        const SHARP_ORDER: [Step; 7] =
            [Step::F, Step::C, Step::G, Step::D, Step::A, Step::E, Step::B];
        let i = SHARP_ORDER.iter().position(|s| *s == step).unwrap_or(0) as i8;
        if self.fifths > i {
            1
        } else if self.fifths < i - 6 {
            -1
        } else {
            0
        }
    }
    /// Transposes the key. If that would need more than seven accidentals the enharmonic key is
    /// used instead, and the returned interval is the one notes must move by to match it.
    pub fn transpose(self, by: Interval) -> (Key, Interval) {
        let mut fifths = self.fifths as i32 + by.fifths();
        let mut by = by;
        while fifths > 7 {
            fifths -= 12;
            by.diatonic += 1;
        }
        while fifths < -7 {
            fifths += 12;
            by.diatonic -= 1;
        }
        (Key::new(fifths as i8), by)
    }
    pub fn name(self) -> &'static str {
        const NAMES: [&str; 15] = [
            "C♭ / a♭", "G♭ / e♭", "D♭ / b♭", "A♭ / f", "E♭ / c", "B♭ / g", "F / d", "C / a",
            "G / e", "D / b", "A / f♯", "E / c♯", "B / g♯", "F♯ / d♯", "C♯ / a♯",
        ];
        NAMES[(self.fifths.clamp(-7, 7) + 7) as usize]
    }
}
