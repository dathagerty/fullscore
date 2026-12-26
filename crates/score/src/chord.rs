//! Chord symbols, such as F♯m7/C♯.

use crate::*;
use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;

/// The name of a note in any octave.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Tone {
    pub step: Step,
    /// From two flats to two sharps.
    pub alter: i8,
}

/// The harmony at a moment, over the staff. Like notes, it is kept as it sounds.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Harmony {
    pub root: Tone,
    /// What is written after the root: nothing for a major triad, or `m7`, `sus4` and so on.
    pub kind: String,
    pub bass: Option<Tone>,
}

/// The longest a kind can be.
const LONGEST: usize = 24;

impl Tone {
    pub fn transpose(self, by: Interval) -> Tone {
        let p = Pitch::new(self.step, self.alter, 4).transpose(by);
        // Nobody wants to read a chord on G double sharp.
        let p = if p.alter.abs() > 1 { Pitch::from_midi(p.midi(), Key::new(0)) } else { p };
        Tone { step: p.step, alter: p.alter }
    }

    /// The tone some text begins with, and what comes after it.
    fn read(s: &str) -> Option<(Tone, &str)> {
        let mut chars = s.chars();
        let step = chars.next().and_then(|c| Step::from_letter(c.to_ascii_uppercase()))?;
        let mut rest = chars.as_str();
        let mut alter = 0;
        for (signs, by) in [(["#", "♯"], 1), (["b", "♭"], -1)] {
            while alter * by >= 0 && alter * by < 2
                && let Some(r) = signs.iter().find_map(|x| rest.strip_prefix(x))
            {
                (alter, rest) = (alter + by, r);
            }
        }
        Some((Tone { step, alter }, rest))
    }

    fn write(self, sharp: &str, flat: &str) -> String {
        let sign = if self.alter > 0 { sharp } else { flat };
        format!("{}{}", self.step.letter(), sign.repeat(self.alter.unsigned_abs().into()))
    }
}

impl Harmony {
    /// None if the kind is too long or can't be printed.
    pub fn new(root: Tone, kind: &str, bass: Option<Tone>) -> Option<Harmony> {
        let mut kind = kind.trim().replace('♯', "#").replace('♭', "b");
        // Not to be taken for the sign of the root, nor for a bass note.
        if kind.starts_with(['b', '#']) {
            kind = format!("({kind})");
        }
        if let Some((k, b)) = kind.rsplit_once('/')
            && Tone::read(b).is_some_and(|b| b.1.is_empty())
        {
            kind = k.into();
        }
        let fine = kind.chars().count() <= LONGEST && !kind.contains(char::is_control);
        fine.then_some(Harmony { root, kind, bass })
    }

    pub fn transpose(&self, by: Interval) -> Harmony {
        Harmony { root: self.root.transpose(by), kind: self.kind.clone(), bass: self.bass.map(|b| b.transpose(by)) }
    }

    /// As it is printed, with proper signs.
    pub fn text(&self) -> String {
        let mut out = self.root.write("♯", "♭");
        let mut rest = self.kind.chars().peekable();
        while let Some(c) = rest.next() {
            // As in 7b5, but not in Bb or sub.
            let sign = rest.peek().is_some_and(char::is_ascii_digit);
            out.push(match c {
                '#' => '♯',
                'b' if sign => '♭',
                c => c,
            });
        }
        out + &self.bass.map_or(String::new(), |b| format!("/{}", b.write("♯", "♭")))
    }
}

impl fmt::Display for Harmony {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{}", self.root.write("#", "b"), self.kind)?;
        self.bass.map_or(Ok(()), |b| write!(f, "/{}", b.write("#", "b")))
    }
}

impl FromStr for Harmony {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        let bad = || format!("{s:?} is no chord");
        let (root, rest) = Tone::read(s.trim()).ok_or_else(bad)?;
        // What comes after a stroke is a bass note, unless it is a number, as in C6/9.
        let over = rest.rsplit_once('/').and_then(|(kind, b)| Some((kind, Tone::read(b.trim()).filter(|b| b.1.is_empty())?.0)));
        let (kind, bass) = over.map_or((rest, None), |(kind, b)| (kind, Some(b)));
        Harmony::new(root, kind, bass).ok_or_else(bad)
    }
}

impl TryFrom<String> for Harmony {
    type Error = String;
    fn try_from(s: String) -> Result<Self, String> {
        s.parse()
    }
}

impl From<Harmony> for String {
    fn from(h: Harmony) -> String {
        h.to_string()
    }
}
