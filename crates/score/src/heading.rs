//! What stands above the staves for everyone, one by one.

use crate::{Frac, MeasureInfo, Moved, Pace, is_default};
use serde::{Deserialize, Serialize};

/// Something above the staves at a measure.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Heading {
    Segno,
    Coda,
    Rehearsal,
    /// At the start of the measure.
    Tempo,
    /// One of the measure's `tempos`: a change that takes time, or anything else said there.
    Pace { at: Frac, gradual: bool },
    Jump,
    Fine,
    ToCoda,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct HeadingId {
    pub measure: usize,
    pub heading: Heading,
}

/// One that was moved by hand.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct MovedHeading {
    pub what: Heading,
    #[serde(default, skip_serializing_if = "is_default")]
    pub by: Moved,
}

impl Heading {
    pub fn of(at: Frac, kind: &Pace) -> Heading {
        Heading::Pace { at, gradual: matches!(kind, Pace::Gradual(_)) }
    }
}

impl MeasureInfo {
    pub fn has(&self, what: Heading) -> bool {
        match what {
            Heading::Segno => self.segno,
            Heading::Coda => self.coda,
            Heading::Rehearsal => self.rehearsal.is_some(),
            Heading::Tempo => self.tempo.is_some(),
            Heading::Pace { at, .. } => self.tempos.iter().any(|t| Heading::of(at, &t.kind) == what && t.at == at),
            Heading::Jump => self.jump.is_some(),
            Heading::Fine => self.fine,
            Heading::ToCoda => self.to_coda,
        }
    }

    pub fn remove(&mut self, what: Heading) {
        match what {
            Heading::Segno => self.segno = false,
            Heading::Coda => self.coda = false,
            Heading::Rehearsal => self.rehearsal = None,
            Heading::Tempo => self.tempo = None,
            Heading::Pace { .. } => self.tempos.retain(|t| Heading::of(t.at, &t.kind) != what),
            Heading::Jump => self.jump = None,
            Heading::Fine => self.fine = false,
            Heading::ToCoda => self.to_coda = false,
        }
    }

    /// How far it was moved, if it is there.
    pub fn heading_moved(&self, what: Heading) -> Option<Moved> {
        self.has(what).then(|| self.moved.iter().find(|m| m.what == what).map(|m| m.by).unwrap_or_default())
    }

    pub fn move_heading(&mut self, what: Heading, by: Moved) {
        self.moved.retain(|m| m.what != what);
        if by != Moved::default() {
            self.moved.push(MovedHeading { what, by });
        }
    }

    /// Forgets where things were that are gone.
    pub(crate) fn settle(&mut self) {
        let mut moved = std::mem::take(&mut self.moved);
        moved.retain(|m| self.has(m.what));
        self.moved = moved;
    }
}
