//! Instruments without definite pitch: which sounds a player has, and where each is written.

use crate::*;
use serde::{Deserialize, Serialize};

/// The shape of a note's head.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Head {
    #[default]
    Normal,
    X,
    CircleX,
    Diamond,
    Triangle,
    /// A thick stroke, for rhythms whose notes are left to the player.
    Slash,
}

impl Head {
    pub(crate) fn is_normal(&self) -> bool {
        *self == Head::Normal
    }
}

/// One of the sounds of an unpitched instrument.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Drum {
    pub name: String,
    /// The pitch its notes have in the score. It says only where they are written, read as in the
    /// treble clef, with the line of a one-line staff as B4. Sounds that share a place are told
    /// apart by accidentals, which are never shown.
    pub at: Pitch,
    #[serde(default, skip_serializing_if = "Head::is_normal")]
    pub head: Head,
    /// General MIDI percussion key.
    pub key: u8,
}

/// The line of a one-line staff, and the middle one of five.
const MIDDLE: i32 = 34;
/// How many staff steps from there a sound can be put.
const FARTHEST: i32 = 12;

/// A sound that there is to choose from, with a usual way of writing it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Sound {
    pub key: u8,
    pub name: &'static str,
    /// Where it goes on a staff of five lines.
    pub at: &'static str,
    pub head: Head,
}

/// Every sound an instrument with this General MIDI kit can have, those most used first.
pub fn sounds(program: u8) -> impl Iterator<Item = Sound> {
    let orchestral = program == ORCHESTRAL;
    SOUNDS.iter().filter(move |s| s.1.is_none_or(|o| o == orchestral)).map(|&(key, _, name, at, head)| Sound { key, name, at, head })
}

/// Key, whether only for orchestras or only for others, name, place and head.
const SOUNDS: &[(u8, Option<bool>, &str, &str, Head)] = {
    use Head::*;
    &[
        (38, None, "Snare drum", "C5", Normal),
        (40, Some(false), "Tight snare drum", "C5", Normal),
        (37, None, "Snare rim", "C5", X),
        (36, None, "Bass drum", "F4", Normal),
        (35, Some(false), "Low bass drum", "E4", Normal),
        (57, Some(true), "Clash cymbals", "F5", X),
        (49, Some(true), "Suspended cymbal", "G5", X),
        (49, Some(false), "Crash cymbal", "A5", X),
        (57, Some(false), "Second crash cymbal", "B5", X),
        (51, None, "Ride cymbal", "F5", X),
        (59, Some(false), "Second ride cymbal", "F5", X),
        (53, None, "Ride bell", "F5", Diamond),
        (55, None, "Splash cymbal", "B5", X),
        (52, Some(true), "Tam-tam", "D4", Diamond),
        (52, Some(false), "Chinese cymbal", "B5", CircleX),
        (42, None, "Hi-hat", "G5", X),
        (46, None, "Open hi-hat", "G5", CircleX),
        (44, None, "Hi-hat pedal", "D4", X),
        (50, None, "High tom", "E5", Normal),
        (48, None, "High middle tom", "D5", Normal),
        (47, None, "Middle tom", "D5", Normal),
        (45, None, "Low middle tom", "B4", Normal),
        (43, None, "Floor tom", "A4", Normal),
        (41, None, "Low floor tom", "G4", Normal),
        (81, None, "Triangle", "A5", Triangle),
        (80, None, "Damped triangle", "A5", X),
        (54, None, "Tambourine", "D5", X),
        (76, None, "High wood block", "E5", X),
        (77, None, "Low wood block", "C5", X),
        (85, None, "Castanets", "B4", X),
        (75, None, "Claves", "B4", X),
        (83, None, "Sleigh bells", "B5", X),
        (84, None, "Bell tree", "B5", Diamond),
        (56, None, "Cowbell", "E5", Triangle),
        (70, None, "Maracas", "B4", X),
        (82, None, "Shaker", "B4", X),
        (69, None, "Cabasa", "B4", X),
        (60, None, "High bongo", "E5", Normal),
        (61, None, "Low bongo", "D5", Normal),
        (63, None, "High conga", "C5", Normal),
        (62, None, "Muted conga", "C5", X),
        (64, None, "Low conga", "A4", Normal),
        (65, None, "High timbale", "E5", Normal),
        (66, None, "Low timbale", "C5", Normal),
        (67, None, "High agogo", "E5", Triangle),
        (68, None, "Low agogo", "C5", Triangle),
        (73, None, "Short guiro", "B4", X),
        (74, None, "Long guiro", "B4", X),
        (58, None, "Vibraslap", "B4", Diamond),
        (71, None, "Short whistle", "B5", X),
        (72, None, "Long whistle", "B5", X),
        (78, None, "Muted cuica", "B4", X),
        (79, None, "Open cuica", "B4", Normal),
        (86, None, "Muted surdo", "E4", X),
        (87, None, "Open surdo", "E4", Normal),
        (39, Some(false), "Hand clap", "E5", X),
    ]
};

/// The most sounds one instrument can have.
pub const MOST_DRUMS: usize = 128;

impl Instrument {
    /// Whether this is an unpitched instrument, whose notes stand for sounds in its kit.
    pub fn is_kit(&self) -> bool {
        !self.kit.is_empty()
    }
    pub fn drum(&self, at: Pitch) -> Option<&Drum> {
        self.kit.iter().find(|d| d.at == at)
    }
    /// The sound written nearest a staff step. Of several in one place it is `like`, if that is
    /// one of them, or else the first.
    pub fn nearest_drum(&self, diatonic: i32, like: Option<Pitch>) -> Option<&Drum> {
        let away = |d: &&Drum| (d.at.diatonic() - diatonic).abs();
        let least = self.kit.iter().map(|d| away(&d)).min()?;
        let mut near = self.kit.iter().filter(|d| away(d) == least);
        near.clone().find(|d| Some(d.at) == like).or_else(|| near.next())
    }
    /// The next sound up or down the staff.
    pub fn drum_beside(&self, at: Pitch, by: i32) -> Option<&Drum> {
        let height = |p: Pitch| (p.diatonic(), p.alter);
        let mut kit: Vec<&Drum> = self.kit.iter().collect();
        kit.sort_by_key(|d| height(d.at));
        let here = kit.iter().position(|d| d.at == at)? as i32;
        Some(kit[(here + by).clamp(0, kit.len() as i32 - 1) as usize])
    }
    /// Where a sound could be written on this line or space without being taken for another. The
    /// place that sound `of` the kit has now is free to it.
    pub fn free_place(&self, diatonic: i32, of: Option<usize>) -> Option<Pitch> {
        let now = of.map(|i| self.kit[i].at).filter(|p| p.diatonic() == diatonic);
        let free = |p: &Pitch| !self.kit.iter().any(|d| d.at == *p);
        now.or_else(|| [0, 1, -1, 2, -2].map(|alter| Pitch::from_diatonic(diatonic, alter)).into_iter().find(free))
            .filter(|_| (diatonic - MIDDLE).abs() <= FARTHEST)
    }
    /// Brings notes from elsewhere to the nearest sounds of this kit.
    pub(crate) fn fit(&self, events: &mut [Event]) {
        self.fit_with(events, &[]);
    }
    /// Brings notes to the sounds of this kit: those written at the first of each pair of places
    /// to the second, and others to the nearest.
    pub(crate) fn fit_with(&self, events: &mut [Event], moved: &[(Pitch, Pitch)]) {
        let there = |p: Pitch| match moved.iter().find(|m| m.0 == p) {
            Some(m) => m.1,
            // With places given, one that isn't among them no longer means what it did.
            None => {
                let same = self.drum(p).filter(|_| moved.is_empty());
                same.or_else(|| self.nearest_drum(p.diatonic(), None)).map_or(p, |d| d.at)
            }
        };
        for e in events {
            e.gliss = false;
            if let Some(o) = &mut e.ornament {
                (o.above, o.below) = (None, None);
            }
            if e.pitches().all(|p| there(p) == p) {
                continue;
            }
            e.pitches_mut().for_each(|p| *p = there(*p));
            for notes in [&mut e.notes, &mut e.alternate] {
                model::sort_notes(notes);
                notes.dedup_by_key(|n| n.pitch);
            }
            for g in e.before.notes.iter_mut().chain(&mut e.after.notes) {
                model::sort_notes(&mut g.notes);
                g.notes.dedup_by_key(|n| n.pitch);
            }
        }
    }
}

type Kit = &'static [(&'static str, &'static str, Head, u8)];

/// Id, name, short name, lines of the staff, General MIDI kit, and sounds, the main one first.
const KITS: &[(&str, &str, &str, u8, u8, Kit)] = {
    use Head::*;
    &[
        ("snare-drum", "Snare Drum", "S. D.", 1, ORCHESTRAL, &[("Snare", "B4", Normal, 38), ("Rim", "B#4", X, 37)]),
        ("bass-drum", "Bass Drum", "B. D.", 1, ORCHESTRAL, &[("Bass drum", "B4", Normal, 36)]),
        ("cymbals", "Cymbals", "Cym.", 1, ORCHESTRAL, &[("Clash", "B4", Normal, 57), ("Suspended", "B#4", X, 49)]),
        ("suspended-cymbal", "Suspended Cymbal", "Sus. Cym.", 1, ORCHESTRAL, &[("Cymbal", "B4", Normal, 49)]),
        ("tam-tam", "Tam-tam", "T.-t.", 1, ORCHESTRAL, &[("Tam-tam", "B4", Normal, 52)]),
        ("triangle", "Triangle", "Trgl.", 1, ORCHESTRAL, &[("Open", "B4", Normal, 81), ("Damped", "B#4", X, 80)]),
        ("tambourine", "Tambourine", "Tamb.", 1, ORCHESTRAL, &[("Tambourine", "B4", Normal, 54)]),
        ("wood-block", "Wood Blocks", "W. B.", 1, ORCHESTRAL, &[("High", "C5", Normal, 76), ("Low", "A4", Normal, 77)]),
        ("castanets", "Castanets", "Cast.", 1, ORCHESTRAL, &[("Castanets", "B4", Normal, 85)]),
        ("claves", "Claves", "Clv.", 1, ORCHESTRAL, &[("Claves", "B4", Normal, 75)]),
        ("cowbell", "Cowbell", "Cowb.", 1, ORCHESTRAL, &[("Cowbell", "B4", Normal, 56)]),
        ("sleigh-bells", "Sleigh Bells", "Sl. B.", 1, ORCHESTRAL, &[("Sleigh bells", "B4", Normal, 83)]),
        ("maracas", "Maracas", "Mrcs.", 1, ORCHESTRAL, &[("Maracas", "B4", Normal, 70)]),
        ("bongos", "Bongos", "Bon.", 1, ORCHESTRAL, &[("High", "C5", Normal, 60), ("Low", "A4", Normal, 61)]),
        (
            "tom-toms", "Tom-toms", "Toms", 5, 0,
            &[("High", "E5", Normal, 50), ("High middle", "C5", Normal, 48), ("Low middle", "A4", Normal, 45), ("Low", "F4", Normal, 41)],
        ),
        (
            "percussion", "Percussion", "Perc.", 5, ORCHESTRAL,
            &[
                ("Snare drum", "C5", Normal, 38),
                ("Snare rim", "C#5", X, 37),
                ("Bass drum", "F4", Normal, 36),
                ("Clash cymbals", "F5", X, 57),
                ("Suspended cymbal", "G5", X, 49),
                ("Triangle", "A5", Triangle, 81),
                ("Tambourine", "D5", X, 54),
                ("Wood block", "E5", X, 76),
                ("Tom-tom", "A4", Normal, 45),
                ("Tam-tam", "D4", Diamond, 52),
            ],
        ),
        (
            "drum-set", "Drum Set", "Dr.", 5, 0,
            &[
                ("Snare", "C5", Normal, 38),
                ("Side stick", "C#5", X, 37),
                ("Bass drum", "F4", Normal, 36),
                ("Hi-hat", "G5", X, 42),
                ("Open hi-hat", "G#5", CircleX, 46),
                ("Hi-hat pedal", "D4", X, 44),
                ("Ride cymbal", "F5", X, 51),
                ("Ride bell", "F#5", Diamond, 53),
                ("Crash cymbal", "A5", X, 49),
                ("High tom", "E5", Normal, 50),
                ("Middle tom", "D5", Normal, 47),
                ("Floor tom", "A4", Normal, 43),
            ],
        ),
    ]
};

/// General MIDI's kit for orchestras. It has kettledrums in place of tom-toms and most cymbals.
pub const ORCHESTRAL: u8 = 48;

pub(crate) fn kits() -> impl Iterator<Item = Instrument> {
    KITS.iter().map(|&(id, name, short, lines, program, kit)| Instrument {
        id: id.into(),
        name: name.into(),
        short: short.into(),
        family: Family::Percussion,
        clefs: vec![Clef::Percussion],
        transposition: Interval::UNISON,
        program,
        kit: kit
            .iter()
            .map(|&(name, at, head, key)| Drum { name: name.into(), at: at.parse().expect("a pitch"), head, key })
            .collect(),
        lines,
    })
}
