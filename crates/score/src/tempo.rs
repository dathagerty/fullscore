//! Changes of speed other than at a barline, and those that take time.

use crate::*;
use serde::{Deserialize, Serialize};

/// Something said about the speed at a moment in a measure.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct TempoChange {
    /// Offset from the barline, before the end of the measure.
    pub at: Frac,
    #[serde(flatten)]
    pub kind: Pace,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Pace {
    /// A new tempo. At the start of a measure it is the measure's [`tempo`](MeasureInfo::tempo).
    Mark(Tempo),
    /// Words such as "a tempo": back to the last tempo marked.
    Back(String),
    Gradual(Gradual),
}

/// Slowing down or speeding up. The speed reached stays until something else is said.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Gradual {
    /// Words such as "rit.".
    pub text: String,
    pub faster: bool,
    /// How long it takes, which may be past the end of the measure.
    pub len: Frac,
    /// The speed reached, as a fraction of that at the start. If not given, it is that of a tempo
    /// mark at the end, or a moderate change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<f32>,
}

/// What words say about the speed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PaceWords {
    Slower,
    Faster,
    Back,
}

/// The meaning of words such as "poco rit.", if they change the speed bit by bit or bring it back.
pub fn pace_words(text: &str) -> Option<PaceWords> {
    let text = text.to_lowercase();
    let words: Vec<&str> = text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    if matches!(words[..], ["a" | "in" | "al", "tempo"]) {
        return Some(PaceWords::Back);
    }
    // Longer texts are likelier to be about something else.
    if words.len() > 5 {
        return None;
    }
    let is = |whole: &[&str], start: &[&str]| words.iter().any(|w| whole.contains(w) || start.iter().any(|s| w.starts_with(s)));
    if is(&["rit", "rall", "allarg", "cédez", "cedez"], &["ritard", "riten", "rallent", "allargand", "slentand", "ritardier", "zurückhalt"]) {
        Some(PaceWords::Slower)
    } else if is(&["accel", "string", "serrez"], &["acceler", "stringend", "affrett", "beschleunig"]) {
        Some(PaceWords::Faster)
    } else {
        None
    }
}

impl Pace {
    /// Which of the two things that can be said at one moment it is: a speed, and what becomes of it.
    pub fn slot(&self) -> u8 {
        u8::from(matches!(self, Pace::Gradual(_)))
    }
}

impl Tempo {
    /// Whether it can be played.
    pub fn is_possible(&self) -> bool {
        self.quarters > 0.0 && self.quarters <= 1000.0
    }
}

impl MeasureInfo {
    /// All that is said about the speed, in order, with the tempo at the start.
    pub fn paces(&self) -> Vec<TempoChange> {
        let first = self.tempo.iter().map(|t| TempoChange { at: Frac::ZERO, kind: Pace::Mark(t.clone()) });
        first.chain(self.tempos.iter().cloned()).collect()
    }

    /// Says something about the speed, in place of what was said at the same moment.
    pub fn set_pace(&mut self, at: Frac, kind: Pace) {
        self.clear_pace(at, kind.slot());
        match kind {
            Pace::Mark(t) if at.is_zero() => self.tempo = Some(t),
            kind => {
                let i = self.tempos.partition_point(|t| (t.at, t.kind.slot()) < (at, kind.slot()));
                self.tempos.insert(i, TempoChange { at, kind });
            }
        }
    }

    pub fn clear_pace(&mut self, at: Frac, slot: u8) {
        if at.is_zero() && slot == 0 {
            self.tempo = None;
        }
        self.tempos.retain(|t| (t.at, t.kind.slot()) != (at, slot));
    }

    pub(crate) fn check_paces(&self) -> bool {
        let bounded = |f: Frac| f.num() <= 1 << 24 && f.den() <= 1 << 20;
        let fine = |t: &TempoChange| {
            bounded(t.at) && t.at >= Frac::ZERO && t.at < self.len() && match &t.kind {
                Pace::Mark(m) => m.is_possible() && !t.at.is_zero(),
                Pace::Back(text) => !text.trim().is_empty() && !(t.at.is_zero() && self.tempo.is_some()),
                Pace::Gradual(g) => {
                    !g.text.trim().is_empty() && bounded(g.len) && g.len > Frac::ZERO && g.to.is_none_or(|t| (0.05..=20.0).contains(&t))
                }
            }
        };
        self.tempo.as_ref().is_none_or(Tempo::is_possible)
            && self.tempos.iter().all(fine)
            && self.tempos.is_sorted_by(|a, b| (a.at, a.kind.slot()) < (b.at, b.kind.slot()))
    }
}
