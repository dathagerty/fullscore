//! Which SMuFL character stands for what, and standard engraving measurements.

use score::{Articulation, Base, Clef, Dynamic, Head, OrnamentKind};

pub const STAFF_LINE: f32 = 0.13;
pub const STEM: f32 = 0.12;
pub const LEDGER: f32 = 0.16;
pub const LEDGER_OVERHANG: f32 = 0.4;
pub const BEAM: f32 = 0.5;
pub const BEAM_STEP: f32 = 0.75;
pub const HAIRPIN: f32 = 0.16;
pub const THIN_BAR: f32 = 0.16;
pub const THICK_BAR: f32 = 0.5;
pub const HEAD: f32 = 1.18;
/// Size of grace notes.
pub const GRACE: f32 = 0.65;

pub const BRACE: char = '\u{E000}';
pub const BRACKET_TOP: char = '\u{E003}';
pub const BRACKET_BOTTOM: char = '\u{E004}';
pub const DOT: char = '\u{E1E7}';
pub const WHOLE_REST: char = '\u{E4E3}';
pub const SEGNO: char = '\u{E047}';
pub const CODA: char = '\u{E048}';

/// From the outer edge of a repeat sign to the far side of its thin line, and of its dots.
pub const REPEAT_LINES: f32 = THICK_BAR + 0.45 + THIN_BAR;
pub const REPEAT: f32 = REPEAT_LINES + 0.8;

pub fn clef(c: Clef) -> (char, f32) {
    match c {
        Clef::Treble => ('\u{E050}', 3.0),
        Clef::Treble8vb => ('\u{E052}', 3.0),
        Clef::Alto => ('\u{E05C}', 2.0),
        Clef::Tenor => ('\u{E05C}', 1.0),
        Clef::Bass => ('\u{E062}', 1.0),
        Clef::Percussion => ('\u{E069}', 2.0),
    }
}

pub fn accidental(alter: i8) -> char {
    match alter {
        ..=-2 => '\u{E264}',
        -1 => '\u{E260}',
        0 => '\u{E261}',
        1 => '\u{E262}',
        2.. => '\u{E263}',
    }
}

/// Parentheses around an accidental.
pub const BRACKETS: [char; 2] = ['\u{E26A}', '\u{E26B}'];

/// Staff positions (half spaces below the top line) of a key signature's accidentals.
pub fn key_positions(clef: Clef, fifths: i8) -> Vec<i32> {
    let n = fifths.unsigned_abs() as usize;
    let row: [i32; 7] = match (clef, fifths > 0) {
        (Clef::Tenor, true) => [6, 2, 5, 1, 4, 0, 3],
        (Clef::Tenor, false) => [3, 0, 4, 1, 5, 2, 6],
        (c, sharps) => {
            let shift = match c {
                Clef::Bass => 2,
                Clef::Alto => 1,
                _ => 0,
            };
            let base = if sharps { [0, 3, -1, 2, 5, 1, 4] } else { [4, 1, 5, 2, 6, 3, 7] };
            base.map(|p| p + shift)
        }
    };
    row[..n].to_vec()
}

pub fn head(shape: Head, b: Base) -> char {
    let row = match shape {
        Head::Normal => ['\u{E0A0}', '\u{E0A2}', '\u{E0A3}', '\u{E0A4}'],
        Head::X => ['\u{E0A6}', '\u{E0A7}', '\u{E0A8}', '\u{E0A9}'],
        Head::CircleX => ['\u{E0B0}', '\u{E0B1}', '\u{E0B2}', '\u{E0B3}'],
        Head::Diamond => ['\u{E0D7}', '\u{E0D8}', '\u{E0D9}', '\u{E0DB}'],
        Head::Triangle => ['\u{E0BA}', '\u{E0BB}', '\u{E0BC}', '\u{E0BE}'],
        Head::Slash => ['\u{E102}', '\u{E102}', '\u{E103}', '\u{E100}'],
    };
    row[(b as usize).min(3)]
}

/// How far below the middle of a head its stem starts.
pub fn stem_start(head: char, up: bool) -> f32 {
    let toward = if up { -1.0 } else { 1.0 };
    match head {
        '\u{E0A3}' | '\u{E0A4}' => 0.168 * toward,
        '\u{E0A8}' | '\u{E0A9}' => 0.4 * toward,
        // Both ways, from the corners at the foot.
        '\u{E0BC}' | '\u{E0BE}' => 0.45,
        _ => 0.0,
    }
}

/// The top and bottom lines of a staff. One line lies where the middle of five would.
pub fn lines(n: u8) -> (f32, f32) {
    if n == 1 { (2.0, 2.0) } else { (0.0, 4.0) }
}

/// The ends of a barline across a staff.
pub fn barline(n: u8) -> (f32, f32) {
    if n == 1 { (1.0, 3.0) } else { (0.0, 4.0) }
}

/// The rest and its height on a staff of so many lines.
pub fn rest(b: Base, lines: u8) -> (char, f32) {
    match b {
        Base::Breve => ('\u{E4E2}', 2.0),
        // It hangs from a line, and there may be only one.
        Base::Whole => (WHOLE_REST, if lines == 1 { 2.0 } else { 1.0 }),
        Base::Half => ('\u{E4E4}', 2.0),
        Base::Quarter => ('\u{E4E5}', 2.0),
        Base::Eighth => ('\u{E4E6}', 2.0),
        Base::N16 => ('\u{E4E7}', 2.0),
        Base::N32 => ('\u{E4E8}', 2.0),
        Base::N64 => ('\u{E4E9}', 2.0),
        Base::N128 => ('\u{E4EA}', 2.0),
        Base::N256 => ('\u{E4EB}', 2.0),
    }
}

pub fn flag(b: Base, up: bool) -> Option<char> {
    let i = b.flags() as u32;
    (i > 0).then(|| char::from_u32(0xE240 + (i - 1) * 2 + u32::from(!up)))?
}

/// Characters of a number in one of SMuFL's digit ranges.
pub fn digits(n: usize, zero: u32) -> impl Iterator<Item = char> {
    n.to_string().into_bytes().into_iter().filter_map(move |b| char::from_u32(zero + (b - b'0') as u32))
}
pub const TIME_ZERO: u32 = 0xE080;
pub const TUPLET_ZERO: u32 = 0xE880;

pub fn articulation(a: Articulation, above: bool) -> char {
    let (up, down) = match a {
        Articulation::Accent => ('\u{E4A0}', '\u{E4A1}'),
        Articulation::Staccato => ('\u{E4A2}', '\u{E4A3}'),
        Articulation::Staccatissimo => ('\u{E4A6}', '\u{E4A7}'),
        Articulation::Tenuto => ('\u{E4A4}', '\u{E4A5}'),
        Articulation::Marcato => ('\u{E4AC}', '\u{E4AD}'),
        Articulation::Harmonic => ('\u{E614}', '\u{E614}'),
        Articulation::UpBow => ('\u{E612}', '\u{E612}'),
        Articulation::DownBow => ('\u{E610}', '\u{E610}'),
        Articulation::Fermata => ('\u{E4C0}', '\u{E4C1}'),
        Articulation::ShortFermata => ('\u{E4C4}', '\u{E4C5}'),
        Articulation::LongFermata => ('\u{E4C6}', '\u{E4C7}'),
        Articulation::Breath => ('\u{E4CE}', '\u{E4CE}'),
        Articulation::Caesura => ('\u{E4D1}', '\u{E4D1}'),
        Articulation::Stopped => ('\u{E5E5}', '\u{E5E5}'),
        Articulation::Open => ('\u{E5E7}', '\u{E5E7}'),
        Articulation::Snap => ('\u{E631}', '\u{E630}'),
    };
    if above { up } else { down }
}

pub fn finger(f: score::Finger) -> char {
    f.number().and_then(|n| char::from_u32(0xED10 + u32::from(n))).unwrap_or('\u{E624}')
}

/// The number of a string in its circle, from 1 to 9.
pub fn string(n: u8) -> Option<char> {
    (1..=9).contains(&n).then(|| char::from_u32(0xE833 + u32::from(n)))?
}

pub fn ornament(o: OrnamentKind) -> char {
    match o {
        OrnamentKind::Trill => '\u{E566}',
        OrnamentKind::ShortTrill => '\u{E56C}',
        OrnamentKind::Mordent => '\u{E56D}',
        OrnamentKind::Turn => '\u{E567}',
        OrnamentKind::InvertedTurn => '\u{E568}',
    }
}
/// One wave of the line after a trill, and how far the next is from it.
/// The size of cues.
pub const CUE: f32 = 0.72;

/// Time signatures that are signs rather than numbers, and what joins the numbers of a sum.
pub const COMMON_TIME: char = '\u{E08A}';
pub const CUT_TIME: char = '\u{E08B}';
pub const TIME_PLUS: [char; 1] = ['\u{E08D}'];

/// "Ped."
pub const PED: char = '\u{E650}';

/// The numeral and letters that start an octave line, in brackets where it goes on from the line before.
pub fn octave(octaves: i8, again: bool) -> Vec<char> {
    let sign = match octaves {
        2.. => '\u{E515}',
        0..2 => '\u{E511}',
        -1 => '\u{E51C}',
        _ => '\u{E51D}',
    };
    if again { vec!['\u{E51A}', sign, '\u{E51B}'] } else { vec![sign] }
}

pub const WAVE: char = '\u{EAA4}';
pub const WAVE_STEP: f32 = 0.95;
/// Size of accidentals on ornaments.
pub const SMALL: f32 = 0.65;

/// Tremolo strokes for one stem, centred on the origin.
/// The sign to play again so many measures.
pub fn again(measures: usize) -> char {
    match measures {
        1 => '\u{E500}',
        2 => '\u{E501}',
        _ => '\u{E502}',
    }
}

pub fn strokes(n: u8) -> char {
    ['\u{E220}', '\u{E221}', '\u{E222}', '\u{E223}', '\u{E224}'][n.clamp(1, 5) as usize - 1]
}

pub fn dynamic(d: Dynamic) -> char {
    match d {
        Dynamic::N => '\u{E526}',
        Dynamic::Pppp => '\u{E529}',
        Dynamic::Ffff => '\u{E531}',
        Dynamic::Sfp => '\u{E537}',
        Dynamic::Sffz => '\u{E53B}',
        Dynamic::Fz => '\u{E535}',
        Dynamic::Rf => '\u{E53C}',
        Dynamic::Rfz => '\u{E53D}',
        Dynamic::Ppp => '\u{E52A}',
        Dynamic::Pp => '\u{E52B}',
        Dynamic::P => '\u{E520}',
        Dynamic::Mp => '\u{E52C}',
        Dynamic::Mf => '\u{E52D}',
        Dynamic::F => '\u{E522}',
        Dynamic::Ff => '\u{E52F}',
        Dynamic::Fff => '\u{E530}',
        Dynamic::Fp => '\u{E534}',
        Dynamic::Sf => '\u{E536}',
        Dynamic::Sfz => '\u{E539}',
    }
}
