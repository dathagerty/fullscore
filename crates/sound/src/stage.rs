//! Which sound each player uses, and where they sit.

use crate::bank::{Bank, Patch, g};
use perform::{Colour, Manner, Track};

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
        "flute" | "alto-flute" | "bass-flute" => (-0.18, 0.32, 0.7),
        "oboe" | "oboe-damore" | "english-horn" => (0.12, 0.32, 0.5),
        "clarinet-eb" | "clarinet-bb" | "clarinet-a" | "basset-horn" | "alto-clarinet" | "bass-clarinet" | "contrabass-clarinet" => (-0.2, 0.34, 1.0),
        "soprano-sax" | "alto-sax" | "tenor-sax" => (-0.3, 0.32, 0.8),
        "baritone-sax" => (-0.3, 0.32, 1.2),
        "bassoon" | "contrabassoon" => (0.16, 0.34, 0.75),
        "horn-f" | "tenor-horn" => (-0.42, 0.45, 0.95),
        "trumpet-bb" | "trumpet-c" | "piccolo-trumpet" | "cornet-eb" | "cornet" | "flugelhorn" => (0.18, 0.4, 0.85),
        "trombone" | "trombone-tc" | "alto-trombone" | "bass-trombone" | "baritone-horn" | "euphonium" | "euphonium-tc" => (0.35, 0.4, 0.55),
        "tuba" | "bass-eb" | "bass-bb" => (0.48, 0.4, 1.25),
        "timpani" => (-0.08, 0.42, 1.2),
        "glockenspiel" | "xylophone" | "vibraphone" | "marimba" => (-0.35, 0.4, 1.2),
        "snare-drum" | "percussion" | "drum-set" | "tom-toms" => (0.1, 0.42, 1.0),
        "bass-drum" => (0.02, 0.42, 1.2),
        "cymbals" | "suspended-cymbal" | "tam-tam" => (0.22, 0.45, 1.3),
        "harp" | "celesta" => (-0.55, 0.32, 1.0),
        "piano" => (0.0, 0.25, 1.2),
        "soprano" | "mezzo-soprano" => (-0.35, 0.4, 1.0),
        "alto" => (-0.12, 0.4, 1.0),
        "tenor" => (0.12, 0.4, 1.0),
        "bass" | "baritone" => (0.35, 0.4, 1.0),
        // The rest of the smaller percussion.
        _ if t.kit => (0.28, 0.42, 0.8),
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

/// The sound for a manner of playing: the best the file has, down to plain General MIDI, so that
/// any SoundFont will do.
pub fn patch(bank: &Bank, t: &Track, manner: Manner, colour: Colour) -> Patch {
    if t.kit {
        return kit(bank, t.program.into());
    }
    // Sections in MuseScore's fonts: bank numbers of the expressive sounds and of the plain.
    let section = match (&t.instrument[..], t.desk) {
        ("violin", 1..) => 25,
        ("violin", _) => 20,
        ("viola", _) => 30,
        ("cello", _) => 40,
        ("double-bass", _) => 50,
        _ => 0,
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
    let many = matches!(manner, Manner::Pizzicato | Manner::Tremolo | Manner::Section);
    want(if many { section } else { 0 }, t.sound(manner, colour).into());
    want(0, t.sound(Manner::Solo, Colour::Plain).into());
    want(0, t.program.into());
    wanted.push((0, 0));
    let any = || bank.presets().next().map(|x| (x.0, x.1)).into_iter().collect::<Vec<_>>();
    bank.find(&wanted).or_else(|| bank.find(&any())).unwrap_or_default()
}

/// Bank of General MIDI's percussion.
const DRUMS: u16 = 128;
const TAM_TAM: u8 = 52;
const CLASH: u8 = 57;

/// A kit, with each key sounding as in the standard one, though the orchestra's own is better where
/// it has the same instruments. A file with no percussion at all leaves it silent.
fn kit(bank: &Bank, program: u16) -> Patch {
    let standard = bank.find(&[(DRUMS, 0)]);
    let Some(mut own) = bank.find(&[(DRUMS, program)]) else { return standard.unwrap_or_default() };
    if program == u16::from(perform::ORCHESTRAL) {
        // Hi-hats and kettledrums have taken the places of other things.
        let elsewhere = |key: u8| (27..=34).contains(&key) || (41..=53).contains(&key);
        own.regions.retain(|r| !elsewhere(r.keys.0));
        own.regions.extend(standard.unwrap_or_default().regions.into_iter().filter(|r| elsewhere(r.keys.0)));
        // General MIDI has no tam-tam, only a small Chinese cymbal. A slowed clash is much nearer.
        let slowed = own.regions.iter().find(|r| r.keys.0 <= CLASH && CLASH <= r.keys.1).cloned();
        if let Some(mut gong) = slowed {
            gong.keys = (TAM_TAM, TAM_TAM);
            gong.gens[g::FIXED_KEY] = CLASH.into();
            gong.gens[g::COARSE] -= 17;
            own.regions.retain(|r| r.keys != gong.keys);
            own.regions.push(gong);
        }
    }
    own
}
