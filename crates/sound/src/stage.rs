//! Which sound each player uses, and where they sit.

use crate::bank::{Bank, Patch};
use perform::{Manner, Track};

/// Where a player sits and how they are heard.
pub struct Seat {
    /// -1 is far left as the audience sees it, 1 far right.
    pub pan: f32,
    /// How much of the sound goes into the room, more for those further back.
    pub room: f32,
    /// Set from measurements, so that each part is as loud beside the others as in a hall.
    pub gain: f32,
    /// Players of the same instrument are never exactly in tune. In cents.
    pub detune: f32,
}

pub fn seat(t: &Track) -> Seat {
    let (pan, room, gain) = match &t.instrument[..] {
        "violin" if t.desk == 0 => (-0.55, 0.22, 1.0),
        "violin" => (-0.25, 0.25, 0.95),
        "viola" => (0.2, 0.25, 1.0),
        "cello" => (0.45, 0.22, 1.1),
        "double-bass" => (0.62, 0.26, 1.2),
        "piccolo" => (-0.18, 0.32, 0.5),
        "flute" | "alto-flute" => (-0.18, 0.32, 0.7),
        "oboe" | "english-horn" => (0.12, 0.32, 0.5),
        "clarinet-eb" | "clarinet-bb" | "clarinet-a" | "bass-clarinet" => (-0.2, 0.34, 1.0),
        "alto-sax" | "tenor-sax" => (-0.3, 0.32, 0.8),
        "bassoon" | "contrabassoon" => (0.16, 0.34, 0.75),
        "horn-f" => (-0.42, 0.45, 0.95),
        "trumpet-bb" | "trumpet-c" => (0.18, 0.4, 0.85),
        "trombone" | "bass-trombone" | "euphonium" => (0.35, 0.4, 0.55),
        "tuba" => (0.48, 0.4, 1.25),
        "timpani" => (-0.08, 0.42, 1.2),
        "glockenspiel" | "xylophone" | "vibraphone" | "marimba" => (-0.35, 0.4, 1.2),
        "harp" | "celesta" => (-0.55, 0.32, 1.0),
        "piano" => (0.0, 0.25, 1.2),
        "soprano" => (-0.35, 0.4, 1.0),
        "alto" => (-0.12, 0.4, 1.0),
        "tenor" => (0.12, 0.4, 1.0),
        "bass" => (0.35, 0.4, 1.0),
        _ => (0.0, 0.3, 0.9),
    };
    let n = if t.instrument == "violin" { 0 } else { t.desk };
    let spread = [0.0, 0.09, -0.09, 0.16][n % 4];
    Seat { pan: pan + spread, room, gain, detune: [0.0, 5.0, -4.0, 8.0][n % 4] }
}

/// Evens out sounds that are too quiet or loud beside the same player's others.
pub fn lift(t: &Track, manner: Manner) -> f32 {
    match (&t.instrument[..], manner) {
        ("cello", Manner::Pizzicato) => 1.8,
        ("double-bass", Manner::Pizzicato) => 1.4,
        ("viola" | "cello" | "double-bass", Manner::Tremolo) => 1.3,
        _ => 1.0,
    }
}

/// Whether held notes can swell and fade.
pub fn sustains(t: &Track, manner: Manner) -> bool {
    use perform::Family::*;
    manner != Manner::Pizzicato && !matches!(t.family, Percussion | Keyboard)
}

/// The sound for a manner of playing: the best the file has, down to plain General MIDI, so that
/// any SoundFont will do.
pub fn patch(bank: &Bank, t: &Track, manner: Manner) -> Patch {
    // Sections in MuseScore's fonts: bank numbers of the expressive sounds and of the plain.
    let section = match (&t.instrument[..], t.desk) {
        ("violin", 1..) => 25,
        ("violin", _) => 20,
        ("viola", _) => 30,
        ("cello", _) => 40,
        ("double-bass", _) => 50,
        _ => 0,
    };
    let p = u16::from(t.program);
    let solo = match &t.instrument[..] {
        "violin" => 40,
        "viola" => 41,
        "cello" => 42,
        "double-bass" => 43,
        _ => p,
    };
    let mut wanted = Vec::new();
    let mut want = |bank: u16, program: u16| {
        if bank > 0 {
            wanted.push((bank + 1, program));
            wanted.push((bank, program));
        }
        wanted.push((17, program));
        wanted.push((0, program));
    };
    match manner {
        Manner::Pizzicato => want(section, 45),
        Manner::Tremolo => want(section, 44),
        Manner::Section => want(section, 48),
        Manner::Muted if p == 56 => want(0, 59),
        _ => {}
    }
    want(0, solo);
    want(0, p);
    wanted.push((0, 0));
    let any = || bank.presets().next().map(|x| (x.0, x.1)).into_iter().collect::<Vec<_>>();
    bank.find(&wanted).or_else(|| bank.find(&any())).unwrap_or_default()
}
