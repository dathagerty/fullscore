//! What MusicXML calls chords, and what is printed for them.

/// Names of kinds, with what is written after the root: first what we write, then other ways.
const KINDS: &[(&str, &[&str])] = &[
    ("major", &["", "maj", "M", "ma", "major"]),
    ("minor", &["m", "min", "mi", "-", "minor"]),
    ("augmented", &["aug", "+"]),
    ("diminished", &["dim", "°", "o"]),
    ("dominant", &["7"]),
    ("major-seventh", &["maj7", "M7", "ma7", "Maj7", "△7", "Δ7", "△", "Δ"]),
    ("minor-seventh", &["m7", "min7", "mi7", "-7"]),
    ("diminished-seventh", &["dim7", "°7", "o7"]),
    ("augmented-seventh", &["aug7", "+7", "7+"]),
    ("half-diminished", &["m7b5", "ø7", "ø", "min7b5", "mi7b5", "-7b5", "m7(b5)"]),
    ("major-minor", &["m(maj7)", "mMaj7", "mM7", "mmaj7", "m(M7)", "minmaj7"]),
    ("major-sixth", &["6", "maj6"]),
    ("minor-sixth", &["m6", "min6", "mi6", "-6"]),
    ("dominant-ninth", &["9"]),
    ("major-ninth", &["maj9", "M9", "Maj9", "ma9"]),
    ("minor-ninth", &["m9", "min9", "mi9", "-9"]),
    ("dominant-11th", &["11"]),
    ("major-11th", &["maj11", "M11", "Maj11"]),
    ("minor-11th", &["m11", "min11", "-11"]),
    ("dominant-13th", &["13"]),
    ("major-13th", &["maj13", "M13", "Maj13"]),
    ("minor-13th", &["m13", "min13", "-13"]),
    ("suspended-second", &["sus2"]),
    ("suspended-fourth", &["sus4", "sus"]),
    ("power", &["5"]),
];

/// The name of a kind from what is printed.
pub fn name(printed: &str) -> &'static str {
    KINDS.iter().find(|k| k.1.contains(&printed)).map_or("other", |k| k.0)
}

/// What is printed for a kind, if there is a usual way.
pub fn printed(name: &str) -> Option<&'static str> {
    // As some programs have it.
    let name = if name == "minor-major" { "major-minor" } else { name };
    KINDS.iter().find(|k| k.0 == name).map(|k| k.1[0])
}
