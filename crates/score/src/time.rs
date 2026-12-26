//! Time signatures: how many beats, how they are written, and how they go together.

use crate::Frac;
use crate::model::is_default;
use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct TimeSig {
    pub beats: u8,
    pub unit: u8,
    #[serde(default, skip_serializing_if = "is_default")]
    pub look: TimeLook,
    /// How the beats go together, where that isn't as usual.
    #[serde(default, skip_serializing_if = "is_default")]
    pub groups: Groups,
}

/// How a time signature is written.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TimeLook {
    #[default]
    Numbers,
    /// C for 4/4, and with a stroke for 2/2.
    Symbol,
    /// Its groups over the unit, as 3+2 over 8.
    Sum,
}

/// Numbers of beats that go together, such as 3+2. Unused ones at the end are 0.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(try_from = "Vec<u8>", into = "Vec<u8>")]
pub struct Groups([u8; 8]);

impl Groups {
    /// Up to eight groups, each of at least one beat.
    pub fn new(groups: &[u8]) -> Option<Groups> {
        let mut out = [0; 8];
        out.get_mut(..groups.len())?.copy_from_slice(groups);
        (!groups.contains(&0)).then_some(Groups(out))
    }
    pub fn as_slice(&self) -> &[u8] {
        &self.0[..self.0.iter().position(|g| *g == 0).unwrap_or(self.0.len())]
    }
    pub fn is_empty(&self) -> bool {
        self.as_slice().is_empty()
    }
    fn beats(&self) -> u32 {
        self.0.iter().map(|g| u32::from(*g)).sum()
    }
}

impl TryFrom<Vec<u8>> for Groups {
    type Error = &'static str;
    fn try_from(v: Vec<u8>) -> Result<Groups, Self::Error> {
        Groups::new(&v).ok_or("impossible groups of beats")
    }
}

impl From<Groups> for Vec<u8> {
    fn from(g: Groups) -> Vec<u8> {
        g.as_slice().to_vec()
    }
}

impl fmt::Display for Groups {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let all: Vec<String> = self.as_slice().iter().map(u8::to_string).collect();
        f.write_str(&all.join("+"))
    }
}

impl FromStr for Groups {
    type Err = ();
    fn from_str(s: &str) -> Result<Groups, ()> {
        if s.trim().is_empty() {
            return Ok(Groups::default());
        }
        let all = s.split('+').map(|g| g.trim().parse().map_err(|_| ())).collect::<Result<Vec<u8>, ()>>()?;
        Groups::new(&all).ok_or(())
    }
}

impl TimeSig {
    pub const fn new(beats: u8, unit: u8) -> Self {
        TimeSig { beats, unit, look: TimeLook::Numbers, groups: Groups([0; 8]) }
    }
    /// Divided in groups, which must add up to its beats. Said in numbers only if `shown`.
    pub fn grouped(self, groups: Groups, shown: bool) -> Option<Self> {
        let new = TimeSig { groups, look: if shown { TimeLook::Sum } else { TimeLook::Numbers }, ..self };
        new.is_valid().then_some(new)
    }
    /// Written as C, or as C with a stroke.
    pub fn symbol(self) -> Option<Self> {
        let new = TimeSig { look: TimeLook::Symbol, ..self };
        new.is_valid().then_some(new)
    }
    /// Whether nothing on the page tells them apart but beams.
    pub fn looks_like(self, other: TimeSig) -> bool {
        let seen = |t: TimeSig| if t.look == TimeLook::Sum { t } else { TimeSig { groups: Groups::default(), ..t } };
        seen(self) == seen(other)
    }
    pub fn is_valid(self) -> bool {
        let look = match self.look {
            TimeLook::Numbers => true,
            TimeLook::Symbol => matches!((self.beats, self.unit), (4, 4) | (2, 2)),
            TimeLook::Sum => !self.groups.is_empty(),
        };
        let groups = self.groups.is_empty() || self.groups.beats() == u32::from(self.beats);
        (1..=64).contains(&self.beats) && self.unit.is_power_of_two() && self.unit <= 64 && look && groups
    }
    pub fn len(self) -> Frac {
        Frac::new(self.beats.into(), self.unit.into())
    }
    /// The length of one beat as felt: a dotted value in compound time.
    pub fn beat(self) -> Frac {
        if self.beats > 3 && self.beats.is_multiple_of(3) && self.unit >= 8 && self.groups.is_empty() {
            Frac::new(3, self.unit.into())
        } else {
            Frac::new(1, self.unit.into())
        }
    }
    /// How it divides, if that is not into equal beats: as it says, or as is usual.
    fn division(&self) -> &[u8] {
        if !self.groups.is_empty() || self.unit < 8 {
            return self.groups.as_slice();
        }
        match self.beats {
            5 => &[3, 2],
            7 => &[2, 2, 3],
            8 => &[3, 3, 2],
            10 => &[3, 3, 2, 2],
            11 => &[3, 3, 3, 2],
            _ => &[],
        }
    }
    /// The start and length of the group of beats a moment is in, where beats go together unevenly
    /// or as was asked.
    pub fn group_at(self, at: Frac) -> Option<(Frac, Frac)> {
        let mut start = Frac::ZERO;
        for g in self.division() {
            let len = Frac::new((*g).into(), self.unit.into());
            if at < start + len {
                return Some((start, len));
            }
            start += len;
        }
        None
    }
    /// Whether notes and rests must show where the groups begin. In quarters, equal groups are seen
    /// anyway.
    pub(crate) fn shows_groups(self) -> bool {
        let d = self.division();
        !d.is_empty() && (self.unit >= 8 || d.iter().any(|g| *g != d[0]))
    }
}

impl fmt::Display for TimeSig {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        if self.look == TimeLook::Sum {
            return write!(f, "{}/{}", self.groups, self.unit);
        }
        write!(f, "{}/{}", self.beats, self.unit)
    }
}
