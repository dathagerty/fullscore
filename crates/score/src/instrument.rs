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
            Family::Keyboard => "Harp, keyboards & guitars",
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
        ("bass-flute", "Bass Flute", "B. Fl.", Woodwind, &[Treble], (-7, -12), 73),
        ("soprano-recorder", "Soprano Recorder", "S. Rec.", Woodwind, &[Treble], (7, 12), 74),
        ("alto-recorder", "Alto Recorder", "A. Rec.", Woodwind, &[Treble], (0, 0), 74),
        ("tenor-recorder", "Tenor Recorder", "T. Rec.", Woodwind, &[Treble], (0, 0), 74),
        ("bass-recorder", "Bass Recorder", "B. Rec.", Woodwind, &[Bass], (7, 12), 74),
        ("oboe", "Oboe", "Ob.", Woodwind, &[Treble], (0, 0), 68),
        ("oboe-damore", "Oboe d’amore", "Ob. d’am.", Woodwind, &[Treble], (-2, -3), 68),
        ("english-horn", "English Horn", "E. Hn.", Woodwind, &[Treble], (-4, -7), 69),
        ("clarinet-eb", "Clarinet in E♭", "E♭ Cl.", Woodwind, &[Treble], (2, 3), 71),
        ("clarinet-bb", "Clarinet in B♭", "Cl.", Woodwind, &[Treble], (-1, -2), 71),
        ("clarinet-a", "Clarinet in A", "Cl.", Woodwind, &[Treble], (-2, -3), 71),
        ("basset-horn", "Basset Horn", "Bst. Hn.", Woodwind, &[Treble], (-4, -7), 71),
        ("alto-clarinet", "Alto Clarinet", "A. Cl.", Woodwind, &[Treble], (-5, -9), 71),
        ("bass-clarinet", "Bass Clarinet", "B. Cl.", Woodwind, &[Treble], (-8, -14), 71),
        ("contrabass-clarinet", "Contrabass Clarinet", "Cb. Cl.", Woodwind, &[Treble], (-15, -26), 71),
        ("soprano-sax", "Soprano Saxophone", "S. Sx.", Woodwind, &[Treble], (-1, -2), 64),
        ("alto-sax", "Alto Saxophone", "A. Sx.", Woodwind, &[Treble], (-5, -9), 65),
        ("tenor-sax", "Tenor Saxophone", "T. Sx.", Woodwind, &[Treble], (-8, -14), 66),
        ("baritone-sax", "Baritone Saxophone", "B. Sx.", Woodwind, &[Treble], (-12, -21), 67),
        ("bassoon", "Bassoon", "Bsn.", Woodwind, &[Bass], (0, 0), 70),
        ("contrabassoon", "Contrabassoon", "Cbsn.", Woodwind, &[Bass], (-7, -12), 70),
        ("horn-f", "Horn in F", "Hn.", Brass, &[Treble], (-4, -7), 60),
        ("trumpet-bb", "Trumpet in B♭", "Tpt.", Brass, &[Treble], (-1, -2), 56),
        ("trumpet-c", "Trumpet in C", "Tpt.", Brass, &[Treble], (0, 0), 56),
        ("piccolo-trumpet", "Piccolo Trumpet", "Picc. Tpt.", Brass, &[Treble], (6, 10), 56),
        ("cornet-eb", "Soprano Cornet", "S. Cnt.", Brass, &[Treble], (2, 3), 56),
        ("cornet", "Cornet", "Cnt.", Brass, &[Treble], (-1, -2), 56),
        ("flugelhorn", "Flugelhorn", "Flug.", Brass, &[Treble], (-1, -2), 56),
        ("tenor-horn", "Tenor Horn", "T. Hn.", Brass, &[Treble], (-5, -9), 60),
        ("baritone-horn", "Baritone Horn", "Bar. Hn.", Brass, &[Treble], (-8, -14), 57),
        ("alto-trombone", "Alto Trombone", "A. Tbn.", Brass, &[Alto], (0, 0), 57),
        ("trombone", "Trombone", "Tbn.", Brass, &[Bass], (0, 0), 57),
        // Read by brass bands in the treble clef, as if they were cornets.
        ("trombone-tc", "Trombone in B♭", "Tbn.", Brass, &[Treble], (-8, -14), 57),
        ("bass-trombone", "Bass Trombone", "B. Tbn.", Brass, &[Bass], (0, 0), 57),
        ("euphonium", "Euphonium", "Euph.", Brass, &[Bass], (0, 0), 57),
        ("euphonium-tc", "Euphonium in B♭", "Euph.", Brass, &[Treble], (-8, -14), 57),
        ("tuba", "Tuba", "Tba.", Brass, &[Bass], (0, 0), 58),
        ("bass-eb", "Bass in E♭", "E♭ B.", Brass, &[Treble], (-12, -21), 58),
        ("bass-bb", "Bass in B♭", "B♭ B.", Brass, &[Treble], (-15, -26), 58),
        ("timpani", "Timpani", "Timp.", Percussion, &[Bass], (0, 0), 47),
        ("glockenspiel", "Glockenspiel", "Glock.", Percussion, &[Treble], (14, 24), 9),
        ("xylophone", "Xylophone", "Xyl.", Percussion, &[Treble], (7, 12), 13),
        ("vibraphone", "Vibraphone", "Vib.", Percussion, &[Treble], (0, 0), 11),
        ("marimba", "Marimba", "Mar.", Percussion, &[Treble, Bass], (0, 0), 12),
        ("tubular-bells", "Tubular Bells", "T. B.", Percussion, &[Treble], (0, 0), 14),
        ("harp", "Harp", "Hp.", Keyboard, &[Treble, Bass], (0, 0), 46),
        ("celesta", "Celesta", "Cel.", Keyboard, &[Treble, Bass], (7, 12), 8),
        ("piano", "Piano", "Pno.", Keyboard, &[Treble, Bass], (0, 0), 0),
        ("electric-piano", "Electric Piano", "E. Pno.", Keyboard, &[Treble, Bass], (0, 0), 4),
        ("harpsichord", "Harpsichord", "Hpsd.", Keyboard, &[Treble, Bass], (0, 0), 6),
        ("organ", "Organ", "Org.", Keyboard, &[Treble, Bass, Bass], (0, 0), 19),
        ("accordion", "Accordion", "Acc.", Keyboard, &[Treble, Bass], (0, 0), 21),
        ("guitar", "Guitar", "Gtr.", Keyboard, &[Treble8vb], (0, 0), 24),
        ("jazz-guitar", "Jazz Guitar", "Gtr.", Keyboard, &[Treble8vb], (0, 0), 26),
        ("electric-guitar", "Electric Guitar", "E. Gtr.", Keyboard, &[Treble8vb], (0, 0), 27),
        ("jazz-bass", "Upright Bass", "Bass", Keyboard, &[Bass], (-7, -12), 32),
        ("bass-guitar", "Bass Guitar", "Bass", Keyboard, &[Bass], (-7, -12), 33),
        ("voice", "Voice", "V.", Voice, &[Treble], (0, 0), 52),
        ("soprano", "Soprano", "S.", Voice, &[Treble], (0, 0), 52),
        ("mezzo-soprano", "Mezzo-soprano", "Mzs.", Voice, &[Treble], (0, 0), 52),
        ("alto", "Alto", "A.", Voice, &[Treble], (0, 0), 52),
        ("tenor", "Tenor", "T.", Voice, &[Treble8vb], (0, 0), 52),
        ("baritone", "Baritone", "Bar.", Voice, &[Bass], (0, 0), 52),
        ("bass", "Bass", "B.", Voice, &[Bass], (0, 0), 52),
        ("violin", "Violin", "Vln.", Strings, &[Treble], (0, 0), 48),
        ("viola", "Viola", "Vla.", Strings, &[Alto], (0, 0), 48),
        ("cello", "Violoncello", "Vc.", Strings, &[Bass], (0, 0), 48),
        ("double-bass", "Double Bass", "Db.", Strings, &[Bass], (-7, -12), 48),
    ]
};

impl Instrument {
    /// Whether it has a pedal that lets notes ring on.
    pub fn has_pedal(&self) -> bool {
        ["piano", "electric-piano", "celesta", "vibraphone", "tubular-bells"].contains(&&self.id[..])
    }
}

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
