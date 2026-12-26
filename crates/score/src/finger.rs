//! Which finger plays a note.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;
use std::str::FromStr;

/// A finger as players number them, 0 being none, as on an open string.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Finger(u8);

impl Finger {
    /// The side of the thumb, as cellists use it.
    pub const THUMB: Finger = Finger(6);
    pub const ALL: [Finger; 7] = [Finger(0), Finger(1), Finger(2), Finger(3), Finger(4), Finger(5), Finger::THUMB];

    /// From 0 to 5.
    pub fn new(n: u8) -> Option<Finger> {
        (n <= 5).then_some(Finger(n))
    }
    pub fn number(self) -> Option<u8> {
        (self != Finger::THUMB).then_some(self.0)
    }
}

/// The number, or `T` for the thumb.
impl fmt::Display for Finger {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.number() {
            Some(n) => write!(f, "{n}"),
            None => f.write_str("T"),
        }
    }
}
impl FromStr for Finger {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        let known = Finger::ALL.into_iter().find(|f| f.to_string() == s);
        known.ok_or_else(|| format!("invalid finger {s:?}"))
    }
}
impl Serialize for Finger {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}
impl<'de> Deserialize<'de> for Finger {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        String::deserialize(d)?.parse().map_err(serde::de::Error::custom)
    }
}
