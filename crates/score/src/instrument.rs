use crate::{Drum, Interval, drums};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Clef {
    Treble,
    /// Treble sounding an octave lower.
    Treble8vb,
    Alto,
    Tenor,
    Bass,
    /// For instruments without definite pitch. Places are named as in the treble clef.
    Percussion,
}

impl Clef {
    /// Those that say which notes are which.
    pub const PITCHED: [Clef; 5] = [Clef::Treble, Clef::Treble8vb, Clef::Alto, Clef::Tenor, Clef::Bass];
    /// [`Pitch::diatonic`](crate::Pitch::diatonic) of the top staff line.
    pub fn top_line(self) -> i32 {
        match self {
            Clef::Treble | Clef::Percussion => 38,
            Clef::Treble8vb => 31,
            Clef::Alto => 32,
            Clef::Tenor => 30,
            Clef::Bass => 26,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Clef::Treble => "Treble",
            Clef::Treble8vb => "Treble 8vb",
            Clef::Alto => "Alto",
            Clef::Tenor => "Tenor",
            Clef::Bass => "Bass",
            Clef::Percussion => "Percussion",
        }
    }
}

/// Orchestral section, in score order. Adjacent parts of one family share a bracket.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Family {
    Woodwind,
    Brass,
    Percussion,
    Keyboard,
    Voice,
    Strings,
}

impl Family {
    pub const ALL: [Family; 6] = [
        Family::Woodwind, Family::Brass, Family::Percussion, Family::Keyboard, Family::Voice,
        Family::Strings,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Family::Woodwind => "Woodwinds",
            Family::Brass => "Brass",
            Family::Percussion => "Percussion",
            Family::Keyboard => "Harp & keyboards",
            Family::Voice => "Voices",
            Family::Strings => "Strings",
        }
    }
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Instrument {
    /// Stable identifier from the catalog, such as `clarinet-bb`.
    pub id: String,
    pub name: String,
    pub short: String,
    pub family: Family,
    /// One clef per staff.
    pub clefs: Vec<Clef>,
    /// From written to sounding pitch.
    #[serde(default)]
    pub transposition: Interval,
    /// General MIDI program, zero-based.
    #[serde(default)]
    pub program: u8,
    /// The sounds of an unpitched instrument, for which `program` is a General MIDI kit. Empty for
    /// all others.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kit: Vec<Drum>,
    /// Lines on each staff: five, or for a kit perhaps one.
    #[serde(default = "five", skip_serializing_if = "is_five")]
    pub lines: u8,
}

fn five() -> u8 {
    5
}
fn is_five(n: &u8) -> bool {
    *n == 5
}

type Row = (&'static str, &'static str, &'static str, Family, &'static [Clef], (i8, i8), u8);

const ROWS: &[Row] = {
    use Clef::{Alto, Bass, Treble, Treble8vb};
    use Family::*;
    &[
        ("piccolo", "Piccolo", "Picc.", Woodwind, &[Treble], (7, 12), 72),
        ("flute", "Flute", "Fl.", Woodwind, &[Treble], (0, 0), 73),
        ("alto-flute", "Alto Flute", "A. Fl.", Woodwind, &[Treble], (-3, -5), 73),
        ("oboe", "Oboe", "Ob.", Woodwind, &[Treble], (0, 0), 68),
        ("english-horn", "English Horn", "E. Hn.", Woodwind, &[Treble], (-4, -7), 69),
        ("clarinet-eb", "Clarinet in E♭", "E♭ Cl.", Woodwind, &[Treble], (2, 3), 71),
        ("clarinet-bb", "Clarinet in B♭", "Cl.", Woodwind, &[Treble], (-1, -2), 71),
        ("clarinet-a", "Clarinet in A", "Cl.", Woodwind, &[Treble], (-2, -3), 71),
        ("bass-clarinet", "Bass Clarinet", "B. Cl.", Woodwind, &[Treble], (-8, -14), 71),
        ("alto-sax", "Alto Saxophone", "A. Sx.", Woodwind, &[Treble], (-5, -9), 65),
        ("tenor-sax", "Tenor Saxophone", "T. Sx.", Woodwind, &[Treble], (-8, -14), 66),
        ("bassoon", "Bassoon", "Bsn.", Woodwind, &[Bass], (0, 0), 70),
        ("contrabassoon", "Contrabassoon", "Cbsn.", Woodwind, &[Bass], (-7, -12), 70),
        ("horn-f", "Horn in F", "Hn.", Brass, &[Treble], (-4, -7), 60),
        ("trumpet-bb", "Trumpet in B♭", "Tpt.", Brass, &[Treble], (-1, -2), 56),
        ("trumpet-c", "Trumpet in C", "Tpt.", Brass, &[Treble], (0, 0), 56),
        ("trombone", "Trombone", "Tbn.", Brass, &[Bass], (0, 0), 57),
        ("bass-trombone", "Bass Trombone", "B. Tbn.", Brass, &[Bass], (0, 0), 57),
        ("euphonium", "Euphonium", "Euph.", Brass, &[Bass], (0, 0), 57),
        ("tuba", "Tuba", "Tba.", Brass, &[Bass], (0, 0), 58),
        ("timpani", "Timpani", "Timp.", Percussion, &[Bass], (0, 0), 47),
        ("glockenspiel", "Glockenspiel", "Glock.", Percussion, &[Treble], (14, 24), 9),
        ("xylophone", "Xylophone", "Xyl.", Percussion, &[Treble], (7, 12), 13),
        ("vibraphone", "Vibraphone", "Vib.", Percussion, &[Treble], (0, 0), 11),
        ("marimba", "Marimba", "Mar.", Percussion, &[Treble, Bass], (0, 0), 12),
        ("harp", "Harp", "Hp.", Keyboard, &[Treble, Bass], (0, 0), 46),
        ("celesta", "Celesta", "Cel.", Keyboard, &[Treble, Bass], (7, 12), 8),
        ("piano", "Piano", "Pno.", Keyboard, &[Treble, Bass], (0, 0), 0),
        ("soprano", "Soprano", "S.", Voice, &[Treble], (0, 0), 52),
        ("alto", "Alto", "A.", Voice, &[Treble], (0, 0), 52),
        ("tenor", "Tenor", "T.", Voice, &[Treble8vb], (0, 0), 52),
        ("bass", "Bass", "B.", Voice, &[Bass], (0, 0), 52),
        ("violin", "Violin", "Vln.", Strings, &[Treble], (0, 0), 48),
        ("viola", "Viola", "Vla.", Strings, &[Alto], (0, 0), 48),
        ("cello", "Violoncello", "Vc.", Strings, &[Bass], (0, 0), 48),
        ("double-bass", "Double Bass", "Db.", Strings, &[Bass], (-7, -12), 48),
    ]
};

/// Every instrument the app knows, in score order.
pub fn catalog() -> impl Iterator<Item = Instrument> {
    let pitched = |r: &Row| {
        let &(id, name, short, family, clefs, (d, c), program) = r;
        Instrument {
            id: id.into(),
            name: name.into(),
            short: short.into(),
            family,
            clefs: clefs.into(),
            transposition: Interval::new(d, c),
            program,
            kit: vec![],
            lines: 5,
        }
    };
    let after = ROWS.iter().rposition(|r| r.3 == Family::Percussion).map_or(0, |i| i + 1);
    ROWS[..after].iter().map(pitched).chain(drums::kits()).chain(ROWS[after..].iter().map(pitched))
}

/// Looks up a catalog instrument by id.
pub fn instrument(id: &str) -> Option<Instrument> {
    catalog().find(|i| i.id == id)
}

/// The instruments of a standard symphony orchestra, numbered where a section is split.
pub fn orchestra() -> Vec<Instrument> {
    const PLAYERS: &[(&str, &str)] = &[
        ("piccolo", ""), ("flute", "1"), ("flute", "2"), ("oboe", "1"), ("oboe", "2"),
        ("clarinet-bb", "1"), ("clarinet-bb", "2"), ("bassoon", "1"), ("bassoon", "2"),
        ("horn-f", "1, 3"), ("horn-f", "2, 4"), ("trumpet-bb", "1"), ("trumpet-bb", "2"),
        ("trombone", "1, 2"), ("bass-trombone", ""), ("tuba", ""), ("timpani", ""), ("percussion", ""),
        ("harp", ""),
        ("violin", "I"), ("violin", "II"), ("viola", ""), ("cello", ""), ("double-bass", ""),
    ];
    PLAYERS
        .iter()
        .filter_map(|(id, n)| {
            let mut i = instrument(id)?;
            if !n.is_empty() {
                i.name = format!("{} {n}", i.name);
                i.short = format!("{} {n}", i.short);
            }
            Some(i)
        })
        .collect()
}
