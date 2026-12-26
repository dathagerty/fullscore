use crate::{Event, Frac, TimeSig};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;
use std::str::FromStr;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub enum Base {
    Breve,
    Whole,
    Half,
    Quarter,
    Eighth,
    N16,
    N32,
    N64,
    N128,
    N256,
}

impl Base {
    pub const ALL: [Base; 10] = [
        Base::Breve, Base::Whole, Base::Half, Base::Quarter, Base::Eighth, Base::N16, Base::N32,
        Base::N64, Base::N128, Base::N256,
    ];
    pub fn len(self) -> Frac {
        match self {
            Base::Breve => Frac::new(2, 1),
            b => Frac::new(1, 1 << (b as i64 - 1)),
        }
    }
    /// Flags or beams: 1 for an eighth, 2 for a sixteenth.
    pub fn flags(self) -> usize {
        (self as usize).saturating_sub(Base::Quarter as usize)
    }
    pub fn has_stem(self) -> bool {
        self >= Base::Half
    }
}

/// `actual` notes in the time of `normal`: 3 in the time of 2 is a triplet.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Tuplet {
    pub actual: u8,
    pub normal: u8,
}

impl Tuplet {
    pub const TRIPLET: Tuplet = Tuplet { actual: 3, normal: 2 };
    /// The usual meaning of a number alone: as many as fit in the time of fewer plain notes, but for
    /// 2, 4 and 8, which belong to compound time.
    pub fn usual(actual: u8) -> Tuplet {
        let normal = match actual {
            2 | 4 => 3,
            8 => 6,
            _ => 1 << actual.max(2).ilog2(),
        };
        Tuplet { actual, normal }
    }
    pub fn ratio(self) -> Frac {
        Frac::new(self.normal.into(), self.actual.into())
    }
}

/// A written duration: note value, dots, and the tuplet it belongs to if any.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Dur {
    pub base: Base,
    pub dots: u8,
    pub tuplet: Option<Tuplet>,
}

impl Dur {
    pub const fn new(base: Base) -> Self {
        Dur { base, dots: 0, tuplet: None }
    }
    pub const fn dotted(base: Base) -> Self {
        Dur { base, dots: 1, tuplet: None }
    }
    /// Whether scores may hold this value. The limits are far beyond ordinary notation, and keep
    /// arithmetic on lengths safe.
    pub fn is_valid(self) -> bool {
        self.dots <= 3 && self.tuplet.is_none_or(|t| (2..=63).contains(&t.actual) && (1..=63).contains(&t.normal))
    }
    pub fn len(self) -> Frac {
        let written = self.written();
        self.tuplet.map_or(written, |t| written * t.ratio())
    }
    /// Length ignoring the tuplet.
    pub fn written(self) -> Frac {
        let d = 1i64 << self.dots;
        self.base.len() * Frac::new(2 * d - 1, d)
    }
    /// The single written value with exactly this length, if there is one.
    pub fn exactly(len: Frac, tuplet: Option<Tuplet>) -> Option<Dur> {
        Base::ALL
            .into_iter()
            .flat_map(|base| (0..=2).map(move |dots| Dur { base, dots, tuplet }))
            .find(|d| d.len() == len)
    }
}

/// Format: `1/4`, `1/4.` when dotted, `1/8:3/2` in a triplet.
impl fmt::Display for Dur {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let l = self.base.len();
        write!(f, "{}/{}{}", l.num(), l.den(), ".".repeat(self.dots.into()))?;
        match self.tuplet {
            Some(t) => write!(f, ":{}/{}", t.actual, t.normal),
            None => Ok(()),
        }
    }
}
impl FromStr for Dur {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        let bad = || format!("invalid duration {s:?}");
        let (value, tuplet) = match s.split_once(':') {
            Some((v, t)) => {
                let (a, n) = t.split_once('/').ok_or_else(bad)?;
                let (actual, normal): (u8, u8) =
                    (a.parse().map_err(|_| bad())?, n.parse().map_err(|_| bad())?);
                (v, Some(Tuplet { actual, normal }))
            }
            None => (s, None),
        };
        let plain = value.trim_end_matches('.');
        let dots = value.len() - plain.len();
        let len: Frac = plain.parse()?;
        let base = Base::ALL.into_iter().find(|b| b.len() == len).ok_or_else(bad)?;
        let dur = Dur { base, dots: u8::try_from(dots).map_err(|_| bad())?, tuplet };
        if dur.is_valid() { Ok(dur) } else { Err(bad()) }
    }
}
impl Serialize for Dur {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}
impl<'de> Deserialize<'de> for Dur {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        String::deserialize(d)?.parse().map_err(serde::de::Error::custom)
    }
}

/// Splits a span into written values that show the beat, as rests or tied notes should.
/// `at` is measured from the barline. Lengths that no combination can write are left short.
pub fn decompose(at: Frac, len: Frac, time: TimeSig, tuplet: Option<Tuplet>) -> Vec<Dur> {
    // Inside a tuplet, work in written lengths; beats no longer line up, so go largest first.
    if let Some(t) = tuplet {
        let mut left = len / t.ratio();
        let mut out = Vec::new();
        for base in Base::ALL {
            while base.len() <= left {
                left = left - base.len();
                out.push(Dur { base, dots: 0, tuplet });
            }
        }
        out.reverse();
        return out;
    }
    let beat = time.beat();
    let compound = beat.num() == 3;
    let (mut p, end) = (at, at + len);
    let mut out = Vec::new();
    while p < end {
        let left = end - p;
        if let Some((start, len)) = time.group_at(p).filter(|_| time.shows_groups()) {
            let limit = left.min(start + len - p);
            let whole = if p == start { Dur::exactly(limit, None) } else { None };
            let near = || Base::ALL.into_iter().find(|b| b.len() <= limit && (p - start).is_multiple_of(b.len())).map(Dur::new);
            let Some(d) = whole.or_else(near) else { break };
            p += d.len();
            out.push(d);
            continue;
        }
        let on_beat = p.is_multiple_of(beat);
        let whole_beats = compound && on_beat && left >= beat;
        let next = if whole_beats {
            let two = beat * Frac::new(2, 1);
            let span = if left >= two && p.is_multiple_of(two) { two } else { beat };
            Dur::exactly(span, None)
        } else {
            let to_beat = p.floor_to(beat) + beat - p;
            let limit = if compound { left.min(to_beat) } else { left };
            Base::ALL
                .into_iter()
                .find(|b| b.len() <= limit && p.is_multiple_of(b.len()))
                .map(Dur::new)
        };
        let Some(d) = next else { break };
        p += d.len();
        out.push(d);
    }
    out
}

/// Index ranges of the events that form each tuplet, with the ratio.
///
/// A group is complete once it holds `actual` of some note value no shorter than its shortest. So
/// three sixteenths of a sextuplet are only half of one, though they last an ordinary eighth. Where
/// that never happens, as when three eighths fill a sextuplet of sixteenths, any value will do.
pub fn tuplet_groups(events: &[Event]) -> Vec<(std::ops::Range<usize>, Tuplet)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < events.len() {
        let Some(t) = events[i].dur.tuplet else {
            i += 1;
            continue;
        };
        let (start, mut end, mut full) = (i, None, false);
        let mut sum = Frac::ZERO;
        let mut shortest = Base::Breve;
        while i < events.len() && events[i].dur.tuplet == Some(t) && !full {
            sum += events[i].dur.written();
            shortest = shortest.max(events[i].dur.base);
            i += 1;
            let unit = sum / Frac::new(t.actual.into(), 1);
            if unit.num().count_ones() == 1 && unit.is_dyadic() {
                end = Some(i);
                full = unit >= shortest.len();
            }
        }
        i = end.unwrap_or(i);
        out.push((start..i, t));
    }
    out
}
