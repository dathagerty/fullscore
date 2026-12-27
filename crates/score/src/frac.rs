use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::cmp::Ordering;
use std::fmt;
use std::ops::{Add, AddAssign, Div, Mul, Sub};
use std::str::FromStr;

/// An exact musical time or length, in whole notes. Always reduced, denominator positive.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Frac {
    num: i64,
    den: i64,
}

fn gcd(a: i64, b: i64) -> i64 {
    if b == 0 { a.abs() } else { gcd(b, a % b) }
}

/// The finest and largest that can be read from a file. Bounded so that arithmetic on values from a
/// hostile one cannot overflow.
const FINEST: i64 = 4096;
const MOST: i64 = 65536;

impl Frac {
    pub const ZERO: Frac = Frac { num: 0, den: 1 };
    pub const ONE: Frac = Frac { num: 1, den: 1 };

    pub fn new(num: i64, den: i64) -> Self {
        assert!(den != 0, "zero denominator");
        let g = gcd(num, den) * den.signum();
        Frac { num: num / g, den: den / g }
    }
    pub fn num(self) -> i64 {
        self.num
    }
    pub fn den(self) -> i64 {
        self.den
    }
    pub fn to_f64(self) -> f64 {
        self.num as f64 / self.den as f64
    }
    pub fn to_f32(self) -> f32 {
        self.num as f32 / self.den as f32
    }
    pub fn is_zero(self) -> bool {
        self.num == 0
    }
    /// True for positions and lengths that need no tuplet to write.
    pub fn is_dyadic(self) -> bool {
        self.den.count_ones() == 1
    }
    /// Whether `self` is a whole multiple of `unit`.
    pub fn is_multiple_of(self, unit: Frac) -> bool {
        (self / unit).den == 1
    }
    /// As near before this as can be kept in a file, for marks. Notes have lengths of their own.
    pub(crate) fn kept(self) -> Frac {
        let fits = |f: &Frac| f.den <= FINEST && f.num.abs() <= MOST;
        let near = [1024, 64, 1].map(|n| self.floor_to(Frac::new(1, n)));
        std::iter::once(self).chain(near).find(fits).unwrap_or(self)
    }
    /// The same for a length, which doesn't become nothing.
    pub(crate) fn kept_len(self) -> Frac {
        let near = self.kept();
        if near.is_zero() && self > Frac::ZERO { Frac::new(1, 1024) } else { near }
    }
    /// The largest multiple of `unit` that is not after `self`.
    pub fn floor_to(self, unit: Frac) -> Frac {
        let q = self / unit;
        unit * Frac::new(q.num.div_euclid(q.den), 1)
    }
}

impl Default for Frac {
    fn default() -> Self {
        Frac::ZERO
    }
}
impl Add for Frac {
    type Output = Frac;
    fn add(self, o: Frac) -> Frac {
        Frac::new(self.num * o.den + o.num * self.den, self.den * o.den)
    }
}
impl AddAssign for Frac {
    fn add_assign(&mut self, o: Frac) {
        *self = *self + o;
    }
}
impl Sub for Frac {
    type Output = Frac;
    fn sub(self, o: Frac) -> Frac {
        Frac::new(self.num * o.den - o.num * self.den, self.den * o.den)
    }
}
impl Mul for Frac {
    type Output = Frac;
    fn mul(self, o: Frac) -> Frac {
        Frac::new(self.num * o.num, self.den * o.den)
    }
}
impl Div for Frac {
    type Output = Frac;
    fn div(self, o: Frac) -> Frac {
        Frac::new(self.num * o.den, self.den * o.num)
    }
}
impl std::iter::Sum for Frac {
    fn sum<I: Iterator<Item = Frac>>(it: I) -> Frac {
        it.fold(Frac::ZERO, |a, b| a + b)
    }
}
impl Ord for Frac {
    fn cmp(&self, o: &Frac) -> Ordering {
        (self.num * o.den).cmp(&(o.num * self.den))
    }
}
impl PartialOrd for Frac {
    fn partial_cmp(&self, o: &Frac) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}
impl fmt::Display for Frac {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.num, self.den)
    }
}
impl FromStr for Frac {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        let bad = || format!("invalid fraction {s:?}");
        let (n, d) = s.split_once('/').ok_or_else(bad)?;
        let (n, d): (i32, i32) = (n.parse().map_err(|_| bad())?, d.parse().map_err(|_| bad())?);
        let (n, d) = (i64::from(n), i64::from(d));
        if d <= 0 || d > FINEST || n.abs() > MOST {
            return Err(bad());
        }
        Ok(Frac::new(n, d))
    }
}
impl Serialize for Frac {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}
impl<'de> Deserialize<'de> for Frac {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        String::deserialize(d)?.parse().map_err(serde::de::Error::custom)
    }
}
