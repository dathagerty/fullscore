use crate::chords;
use crate::cues::{self, Cues, Heard};
use crate::homes::{Homes, homes, is_split};
use crate::kits::{self, Sounds};
use crate::signs::Signs;
use roxmltree::{Document, Node, ParsingOptions};
use score::{Note, *};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::rc::Rc;
use std::fmt;
use std::io::{Cursor, Read};

/// Largest document accepted, after decompression.
pub const LIMIT: u64 = 256 << 20;

/// A score read from MusicXML.
#[derive(Debug)]
pub struct Import {
    pub score: Score,
    /// What the score lost on the way in, in words for the user, such as `grace notes (12)`.
    pub lost: Vec<String>,
}

#[derive(Debug)]
pub enum ImportError {
    /// Not a MusicXML file at all.
    NotMusicXml(String),
    /// Not a MIDI file with music in it.
    NotMidi(String),
    /// Not a file of MuseScore's.
    NotMuseScore(String),
    /// Valid MusicXML of a kind this can't read.
    Unsupported(&'static str),
}

impl fmt::Display for ImportError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            ImportError::NotMusicXml(why) => write!(f, "It isn't readable MusicXML: {why}."),
            ImportError::NotMidi(why) => write!(f, "It isn't a readable MIDI file: {why}."),
            ImportError::NotMuseScore(why) => write!(f, "It isn't a readable MuseScore file: {why}."),
            ImportError::Unsupported(what) => write!(f, "It uses {what}, which can't be read yet."),
        }
    }
}

impl std::error::Error for ImportError {}

fn bad(why: impl ToString) -> ImportError {
    ImportError::NotMusicXml(why.to_string())
}

/// Reads MusicXML, compressed (`.mxl`) or plain (`.musicxml`, `.xml`).
pub fn from_musicxml(bytes: &[u8]) -> Result<Import, ImportError> {
    let text = if bytes.starts_with(b"PK") { unpack(bytes)? } else { decode(bytes) };
    let options = ParsingOptions { allow_dtd: true, ..Default::default() };
    let doc = Document::parse_with_options(&text, options).map_err(bad)?;
    let root = doc.root_element();
    match root.tag_name().name() {
        "score-partwise" => Reader::new(root).read(),
        "score-timewise" => Err(ImportError::Unsupported("the time-wise layout")),
        other => Err(bad(format!("it starts with <{other}>"))),
    }
}

pub fn decode(bytes: &[u8]) -> String {
    let wide = |b: &[u8], f: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = b.as_chunks::<2>().0.iter().map(|c| f(*c)).collect();
        String::from_utf16_lossy(&units)
    };
    match bytes {
        [0xFF, 0xFE, rest @ ..] => wide(rest, u16::from_le_bytes),
        [0xFE, 0xFF, rest @ ..] => wide(rest, u16::from_be_bytes),
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        _ => String::from_utf8_lossy(bytes).into_owned(),
    }
}

/// Finds and unpacks the score inside a compressed file.
fn unpack(bytes: &[u8]) -> Result<String, ImportError> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(bad)?;
    // An ordinary archive with a score in it will do as well as a real .mxl.
    let bare = zip.file_names().find(|n| !n.contains("__MACOSX") && (n.ends_with(".musicxml") || n.ends_with(".xml")));
    let bare = bare.filter(|_| zip.index_for_name("META-INF/container.xml").is_none()).map(str::to_owned);
    let mut entry = |name: &str| -> Result<String, ImportError> {
        let file = zip.by_name(name).map_err(|_| bad(format!("{name} is missing")))?;
        let mut out = Vec::new();
        file.take(LIMIT + 1).read_to_end(&mut out).map_err(bad)?;
        if out.len() as u64 > LIMIT {
            return Err(bad("it is too large"));
        }
        Ok(decode(&out))
    };
    if let Some(name) = bare {
        return entry(&name);
    }
    let container = entry("META-INF/container.xml")?;
    let options = ParsingOptions { allow_dtd: true, ..Default::default() };
    let doc = Document::parse_with_options(&container, options).map_err(bad)?;
    let root = doc.descendants().find(|n| n.has_tag_name("rootfile")).and_then(|n| n.attribute("full-path"));
    entry(root.ok_or_else(|| bad("it names no score"))?)
}

pub fn child<'a>(n: Node<'a, 'a>, name: &str) -> Option<Node<'a, 'a>> {
    n.children().find(|c| c.has_tag_name(name))
}

pub fn all<'a>(n: Node<'a, 'a>, name: &'static str) -> impl Iterator<Item = Node<'a, 'a>> {
    n.children().filter(move |c| c.has_tag_name(name))
}

pub fn text(n: Node, name: &str) -> Option<String> {
    let t = child(n, name)?.text()?.split_whitespace().collect::<Vec<_>>().join(" ");
    (!t.is_empty()).then_some(t)
}

pub fn number(n: Node, name: &str) -> Option<f64> {
    text(n, name)?.parse().ok().filter(|x: &f64| x.is_finite())
}

/// A note or rest as the file gives it, before it is fitted into a voice.
struct Raw {
    at: Frac,
    len: Frac,
    dur: Option<Dur>,
    event: Event,
    /// Starts (`true`) or ends a tremolo between two notes.
    pair: Option<bool>,
    /// Accidentals over and under its ornament, as written.
    signs: [Option<i8>; 2],
    /// How many staves below that of its voice it is written.
    cross: i8,
    /// Whether its stem points up, if the file says.
    up: Option<bool>,
    /// The beam it is under, by number, and whether that goes on from a note before.
    beam: Option<(usize, bool)>,
    /// Whether it is beamed to the note before, if the file only says so for some.
    joined: Option<bool>,
}

impl Raw {
    /// Turns the accidentals on an ornament from what is read to what sounds.
    fn sign_ornament(&mut self, to_written: Interval) {
        let top = self.event.notes.iter().map(|n| n.pitch).max_by_key(|p| (p.diatonic(), p.alter));
        let (Some(o), Some(top)) = (&mut self.event.ornament, top) else { return };
        let read = top.transpose(to_written).diatonic();
        for (sign, above) in self.signs.into_iter().zip([true, false]) {
            let step = if above { 1 } else { -1 };
            let near = sign.filter(|_| o.kind.uses(above)).map(|a| Pitch::from_diatonic(read + step, a).transpose(to_written.inverse()));
            o.set_alter(above, near.filter(|p| p.diatonic() == top.diatonic() + step).map(|p| p.alter));
        }
    }
}

/// A grace note as the file gives it, before it is known which note it belongs to.
struct Loose {
    spot: Spot,
    /// Said to take its time from the note before.
    trailing: bool,
    dur: Option<Dur>,
    notes: Vec<Note>,
    artics: Vec<Articulation>,
    ornament: Option<OrnamentKind>,
    slash: bool,
}

/// One end of a slur: a note, or a grace by its place in [`Slurs::graces`].
struct End {
    spot: Spot,
    grace: Option<usize>,
    /// Which side of its notes the slur is on, if the file says so here.
    way: Option<Way>,
}

fn way(slur: Node) -> Option<Way> {
    match slur.attribute("placement").or(slur.attribute("orientation"))? {
        "above" | "over" => Some(Way::Up),
        "below" | "under" => Some(Way::Down),
        _ => None,
    }
}

/// Grace notes and slurs found on a part, before either are attached to notes.
#[derive(Default)]
struct Slurs {
    graces: Vec<Loose>,
    /// Starts without an end so far, with the file's number for each, and ends without a start. The
    /// file goes back in time for each voice, so either may come first.
    open: Vec<(String, End)>,
    ends: Vec<(String, End)>,
    done: Vec<(End, End)>,
}

/// Whether a mark is over its staff, going by its `direction` or by its own place.
fn is_above(direction: Node, mark: Node) -> bool {
    match direction.attribute("placement") {
        Some(p) => p == "above",
        None => mark.attribute("default-y").and_then(|y| y.parse::<f32>().ok()).is_some_and(|y| y > 0.0),
    }
}

type Loud = (usize, Frac, Frac, usize, Option<String>, Dynamic, bool);

/// The start of a hairpin: the moment, the staff, its shape, and whether it is over the staff.
type Wedge = (usize, Frac, usize, Hairpin, bool);

/// Marks found on a part, before its measures are filled.
#[derive(Default)]
struct Marks {
    /// The measure, the moment, that of the note they are written beside, the staff and voice, and
    /// whether they are over the staff.
    dynamics: Vec<Loud>,
    /// Hairpins begun and not ended, with the file's number for each, latest last.
    wedges: Vec<(String, Wedge)>,
    /// Octave lines, likewise, with how many octaves higher they say to play.
    shifts: Vec<(String, (usize, Frac, usize, i8))>,
    /// When the pedal last went down, if it hasn't come up.
    pedal: Option<Moment>,
    /// Dashes after words about the speed, not ended yet: the file's number, and where they start.
    dashes: Vec<(String, Moment)>,
    /// Other dashes likewise, with their staff.
    said: Vec<(String, usize, Moment)>,
    /// Those that ended: the staff, and where they start and end.
    lasted: Vec<(usize, Moment, Moment)>,
    /// Where the last note under a trill ends, in each voice of a staff.
    trilled: HashMap<(usize, String), Option<Moment>>,
}

/// A measure and how far into it.
type Moment = (usize, Frac);

/// What the file calls each voice of a staff in a measure.
type Slots = BTreeMap<(usize, usize), [Option<String>; VOICES]>;

/// Where a note is, for pairing up slurs.
type Spot = (usize, Frac, usize, String);

/// A slur from one note to another, and the side it is on if the file says.
type Arch = (Spot, Spot, Option<Way>);

#[derive(Default)]
pub struct PartState {
    /// The last beam begun in each voice, and on which staff.
    beams: HashMap<String, (usize, usize)>,
    divisions: i64,
    clock: Clock,
    transposition: Interval,
    fifths: i8,
    pub clefs: BTreeMap<usize, Clef>,
    /// Where its voices belong that go from staff to staff.
    homes: Homes,
    /// The staff, voice and length of the last note that others can be stacked on.
    stem: Option<(usize, String, Frac)>,
}

/// The shortest note, of which measures are made up.
fn grid() -> Frac {
    Base::N256.len()
}

/// The time in the measure being read.
///
/// Files count time in whole units, so a triplet in units of 1/1024 is written 341, 342, 341. The
/// count is kept to follow the file's moves back and forth, beside the time it stands for.
#[derive(Default)]
struct Clock {
    at: Frac,
    count: Frac,
    /// The time every count reached so far stands for.
    known: BTreeMap<Frac, Frac>,
}

impl Clock {
    /// Goes on by a counted length, or by the exact one it stands for.
    fn go(&mut self, counted: Frac, exact: Option<Frac>) {
        self.known.entry(self.count).or_insert(self.at);
        self.count += counted;
        self.at = match exact {
            // Do not let fractions grow without end in a file that makes no sense.
            Some(len) if (self.at + len).den() <= 1 << 24 => self.at + len,
            _ => self.time_of(self.count, self.at + counted),
        };
    }

    fn back(&mut self, counted: Frac) {
        self.known.entry(self.count).or_insert(self.at);
        let count = (self.count - counted).max(Frac::ZERO);
        self.at = self.time_of(count, self.at - counted);
        self.count = count;
    }

    /// The time at a distance from here, which may be negative.
    fn beside(&self, counted: Frac) -> Frac {
        let count = self.count + counted;
        if counted.is_zero() {
            self.at
        } else if count <= Frac::ZERO {
            Frac::ZERO
        } else {
            self.time_of(count, self.at + counted)
        }
    }

    /// The time a count stands for, where `near` is that time if nothing on the way was rounded.
    fn time_of(&self, count: Frac, near: Frac) -> Frac {
        let plain = |f: &Frac| f.is_multiple_of(grid());
        let known = self.known.get(&count).copied();
        known.or_else(|| [near, count].into_iter().find(plain)).unwrap_or(count)
    }
}

struct Reader<'a> {
    root: Node<'a, 'a>,
    parts: Vec<Vec<Node<'a, 'a>>>,
    lost: BTreeMap<&'static str, usize>,
    signs: Signs,
    /// By part and measure, how to read notes without pitch where a player has drums.
    kits: Vec<Vec<Option<Rc<Sounds>>>>,
    /// Gradual changes of speed that the file doesn't say the end of.
    endless: Vec<Moment>,
    /// Whether the file says which notes have beams.
    beamed: bool,
    cues: Cues,
    /// How many beams there were so far, and those from one staff to another.
    beams: usize,
    between: HashSet<usize>,
}

impl<'a> Reader<'a> {
    fn new(root: Node<'a, 'a>) -> Self {
        let parts = all(root, "part").map(|p| all(p, "measure").collect()).collect();
        // Or else that nothing has one.
        let says = |n: Node| n.has_tag_name("supports") && n.attribute("element") == Some("beam") && n.attribute("type") == Some("yes");
        let beamed = root.descendants().any(|n| n.has_tag_name("beam") || says(n));
        Reader {
            root, parts, beamed, cues: Cues::new(),
            lost: BTreeMap::new(), signs: Signs::default(), kits: Vec::new(), endless: Vec::new(), beams: 0, between: HashSet::new(),
        }
    }

    fn lose(&mut self, what: &'static str) {
        *self.lost.entry(what).or_default() += 1;
    }

    fn read(mut self) -> Result<Import, ImportError> {
        let count = self.parts.iter().map(Vec::len).max().unwrap_or(0);
        if count == 0 {
            return Err(bad("it has no measures"));
        }
        let mut score = Score { header: self.header(), style: Style::default(), measures: self.measures(count), parts: Vec::new() };
        for i in 0..self.parts.len() {
            let (ins, changes) = self.players(i, count);
            let mut p = Part { changes, ..Part::empty(ins, count) };
            if let Some(seen) = self.divisi(i, &p) {
                p.instrument.clefs.truncate(1);
                p.changes.iter_mut().for_each(|c| c.instrument.clefs.truncate(1));
                for (staff, seen) in p.staves.iter_mut().skip(1).zip(seen) {
                    staff.measures.iter_mut().zip(seen).for_each(|(m, seen)| m.divided = seen);
                }
            }
            score.parts.push(p);
        }
        for i in 0..self.parts.len() {
            self.part(i, &mut score)?;
            self.signs.end_part(&mut score);
            self.repeats(i, &mut score);
        }
        self.end_paces(&mut score);
        let cues = std::mem::take(&mut self.cues);
        (0..cues::settle(&mut score, cues)).for_each(|_| self.lose("cue notes that no other part has"));
        let unsettled = self.signs.settle(&mut score);
        (0..unsettled.wordings).for_each(|_| self.lose("wording of D.C. and D.S. instructions"));
        if unsettled.nowhere {
            self.lose("where to stop after a D.C. or D.S., as no Fine or coda is marked");
        }
        score.check().map_err(bad)?;
        score.find_groups();
        // Files say it for every note.
        for part in 0..score.parts.len() {
            for staff in 0..score.parts[part].staves.len() {
                (0..count).for_each(|m| score.forget_usual(StaffId { part, staff }, m));
            }
            score.forget_usual_slurs(part);
        }
        let lost = self.lost.iter().map(|(what, n)| format!("{what} ({n})")).collect();
        Ok(Import { score, lost })
    }

    fn header(&self) -> Header {
        let work = child(self.root, "work").and_then(|w| text(w, "work-title"));
        let movement = text(self.root, "movement-title");
        let credit = all(self.root, "credit")
            .find(|c| text(*c, "credit-type").as_deref() == Some("subtitle"))
            .and_then(|c| text(c, "credit-words"));
        let composer = child(self.root, "identification")
            .and_then(|i| all(i, "creator").find(|c| c.attribute("type") == Some("composer")))
            .and_then(|c| c.text())
            .map(|t| t.split_whitespace().collect::<Vec<_>>().join(" "));
        let second = movement.clone().filter(|m| work.as_ref().is_some_and(|w| w != m));
        Header {
            title: work.or(movement).unwrap_or_default(),
            subtitle: credit.or(second).unwrap_or_default(),
            composer: composer.unwrap_or_default(),
        }
    }

    /// Key, time and measure lengths, which belong to the whole score here but to each part in the file.
    fn measures(&mut self, count: usize) -> Vec<MeasureInfo> {
        let mut times: BTreeMap<usize, TimeSig> = BTreeMap::new();
        // By measure: the key, and how far the part it came from is to be trusted: most if it is
        // written as it sounds, and least if it has no pitch, since many programs then give no key.
        let mut keys: BTreeMap<usize, (Key, u8)> = BTreeMap::new();
        let mut lens = vec![Frac::ZERO; count];
        let mut implicit = vec![false; count];
        for part in self.parts.clone() {
            let mut st = PartState { divisions: 1, ..Default::default() };
            let unpitched = kits::any_unpitched(&part);
            for (m, node) in part.iter().enumerate() {
                implicit[m] |= node.attribute("implicit") == Some("yes");
                st.clock = Clock::default();
                for n in node.children() {
                    if n.has_tag_name("attributes") {
                        attributes(n, &mut st);
                        if let Some(t) = child(n, "time") {
                            match time(t) {
                                Some(t) => drop(times.entry(m).or_insert(t)),
                                None => self.lose("unmeasured or unusual time signatures"),
                            }
                        }
                        if child(n, "key").is_some() {
                            let sounding = child(n, "key").is_some_and(|k| k.attribute("sounding").is_some());
                            let trust = if unpitched { 0 } else if sounding || st.transposition.diatonic % 7 == 0 { 2 } else { 1 };
                            let key = Key::new(st.fifths);
                            let key = if sounding { key } else { key.transpose(st.transposition).0 };
                            let e = keys.entry(m).or_insert((key, trust));
                            if trust > e.1 {
                                *e = (key, trust);
                            }
                        }
                    }
                    advance(n, &mut st);
                    lens[m] = lens[m].max(st.clock.at);
                }
            }
        }
        let mut info = MeasureInfo::new(TimeSig::new(4, 4), Key::new(0));
        (0..count)
            .map(|m| {
                info.time = times.get(&m).copied().unwrap_or(info.time);
                info.key = keys.get(&m).map_or(info.key, |k| k.0);
                let mut i = MeasureInfo::new(info.time, info.key);
                let (len, full) = (lens[m], info.time.len());
                if len > full {
                    // Overfull: lengthen the measure rather than lose notes.
                    let whole = len.floor_to(grid());
                    i.actual = Some(if whole == len { len } else { whole + grid() });
                } else if len < full && len > Frac::ZERO && len.is_multiple_of(grid()) && (implicit[m] || m == 0 || self.parts.len() > 1) {
                    i.actual = Some(len);
                }
                i
            })
            .collect()
    }

    /// The instrument a player starts with, and others taken up later.
    fn players(&mut self, part: usize, count: usize) -> (Instrument, Vec<InstrumentChange>) {
        let id = all(self.root, "part").nth(part).and_then(|p| p.attribute("id"));
        let entry = child(self.root, "part-list")
            .and_then(|l| all(l, "score-part").find(|s| s.attribute("id") == id));
        let name = entry.and_then(|e| text(e, "part-name")).unwrap_or_else(|| format!("Part {}", part + 1));
        let short = entry.and_then(|e| text(e, "part-abbreviation"));
        let nodes = self.parts[part].clone();
        let mut staves = 1;
        for m in &nodes {
            for a in all(*m, "attributes") {
                if let Some(n) = number(a, "staves") {
                    staves = staves.max((n as usize).clamp(1, 4));
                }
            }
        }
        let mut kits = vec![None; count];
        let mut out: Vec<InstrumentChange> = Vec::new();
        let mut spans = kits::stretches(entry, &nodes);
        if spans.len() > 1 {
            // What is called the same is the same. Drums without a name are those from before.
            let mut names: Vec<Option<String>> = Vec::new();
            for (i, s) in spans.iter().enumerate() {
                let before = (0..i).rev().find(|b| spans[*b].kit).and_then(|b| names[b].clone());
                let given = if i == 0 { Some(name.clone()) } else { s.name.clone() };
                names.push(if s.kit { given.or(before).or_else(|| Some("Percussion".into())) } else { None });
            }
            let ends: Vec<usize> = spans.iter().skip(1).map(|s| s.from).chain([count]).collect();
            for i in 0..spans.len() {
                let Some(name) = &names[i] else { continue };
                if names[..i].contains(&names[i]) {
                    let first = names.iter().position(|n| n.as_ref() == Some(name)).unwrap_or(i);
                    let same = (spans[first].from, out.iter().find(|c| c.measure == spans[first].from).map(|c| c.instrument.clone()));
                    if let (from, Some(instrument)) = same {
                        let sounds: Option<Rc<Sounds>> = kits[from].clone();
                        kits[spans[i].from..ends[i]].fill(sounds);
                        out.push(InstrumentChange { measure: spans[i].from, instrument });
                    }
                    continue;
                }
                let mine: Vec<bool> = (0..nodes.len())
                    .map(|m| (0..spans.len()).any(|j| names[j].as_ref() == Some(name) && (spans[j].from..ends[j]).contains(&m)))
                    .collect();
                let Some(found) = kits::find(entry, name, short.clone().filter(|_| i == 0), &nodes, &mine, staves) else {
                    // Not so sure after all.
                    spans.clear();
                    break;
                };
                found.lost.into_iter().for_each(|l| self.lose(l));
                kits[spans[i].from..ends[i]].fill(Some(Rc::new(found.sounds)));
                out.push(InstrumentChange { measure: spans[i].from, instrument: found.instrument });
            }
        }
        if spans.len() < 2 {
            out.clear();
            kits.fill(None);
            if let Some(found) = kits::find(entry, &name, short.clone(), &nodes, &vec![true; nodes.len()], staves) {
                found.lost.into_iter().for_each(|l| self.lose(l));
                self.kits.push(vec![Some(Rc::new(found.sounds)); count]);
                return (found.instrument, vec![]);
            }
        }
        // What is left has pitch.
        let tuned: Vec<bool> = kits.iter().map(Option::is_none).collect();
        self.kits.push(kits);
        if let Some(from) = tuned.iter().position(|t| *t) {
            let given = spans.iter().find(|s| s.from == from && from > 0).map(|s| s.name.clone());
            let first = self.tuned(entry, (&name, short), given, &nodes, from, staves);
            let changes = self.changes(part, &first, &tuned, from);
            for m in from..count {
                let starts = tuned[m] && (m == 0 || !tuned[m - 1]);
                if starts || changes.iter().any(|c| c.measure == m) {
                    let last = changes.iter().rev().find(|c| c.measure <= m);
                    let instrument = last.map_or(&first, |c| &c.instrument).clone();
                    out.push(InstrumentChange { measure: m, instrument });
                }
            }
        }
        out.sort_by_key(|c| c.measure);
        let first = out.remove(0).instrument;
        let mut now = first.clone();
        out.retain(|c| std::mem::replace(&mut now, c.instrument.clone()) != c.instrument);
        (first, out)
    }

    /// Puts signs for measures that are to be played again, where the notes are the same.
    fn repeats(&mut self, part: usize, score: &mut Score) {
        for staff in 0..score.parts[part].staves.len() {
            let id = StaffId { part, staff };
            let mut now: Option<u8> = None;
            for m in 0..score.measures.len() {
                let here = self.parts[part].get(m).into_iter().flat_map(|n| all(*n, "attributes")).flat_map(|a| all(a, "measure-style"));
                for style in here.filter(|s| s.attribute("number").is_none_or(|n| n.parse() == Ok(staff + 1))) {
                    if let Some(sign) = child(style, "measure-repeat") {
                        let n = || sign.text().and_then(|t| t.trim().parse().ok()).unwrap_or(1);
                        now = (sign.attribute("type") != Some("stop")).then(n);
                    }
                }
                let Some(n) = now else { continue };
                let old = score.staff_measure(id, m).clone();
                let tied = m > 0 && score.staff_measure(id, m - 1).voices.iter().any(|v| v.last().is_some_and(|e| e.notes.iter().any(|n| n.tie)));
                let sung = old.voices.iter().flatten().any(|e| !e.lyrics.is_empty());
                let new = &mut score.parts[part].staves[staff].measures[m];
                new.silence();
                new.repeats = Some(n).filter(|n| REPEATED.contains(n));
                let mut from = m;
                while let Some(n) = score.repeats(id, from) {
                    from -= n;
                }
                let same = from < m && (old.is_silent() || score.staff_measure(id, from).sounds_like(&old));
                if !same || tied || sung {
                    score.parts[part].staves[staff].measures[m] = old;
                    self.lose("signs to repeat measures, where the notes are written instead");
                }
            }
        }
    }

    /// If a part's staves after the first come and go, as when a section is divided: where each of them
    /// is seen. A piano may hide one too, but always has it.
    fn divisi(&self, part: usize, p: &Part) -> Option<Vec<Vec<bool>>> {
        let two_handed = matches!(p.instrument.family, Family::Keyboard | Family::Percussion) || catalog().any(|i| i.id == p.instrument.id && i.clefs.len() > 1);
        if p.staves.len() < 2 || two_handed || self.kits[part].iter().any(Option::is_some) {
            return None;
        }
        let mut seen = vec![vec![]; p.staves.len()];
        let mut now = vec![true; p.staves.len()];
        for m in 0..p.staves[0].measures.len() {
            for d in self.parts[part].get(m).into_iter().flat_map(|n| all(*n, "attributes")).flat_map(|a| all(a, "staff-details")) {
                let staff = d.attribute("number").and_then(|n| n.parse::<usize>().ok()).unwrap_or(1);
                if let (Some(now), Some(shown)) = (staff.checked_sub(1).and_then(|s| now.get_mut(s)), d.attribute("print-object")) {
                    *now = shown != "no";
                }
            }
            seen.iter_mut().zip(&now).for_each(|(s, n)| s.push(*n));
        }
        let first = seen.remove(0);
        (!first.contains(&false) && seen.iter().all(|s| s.contains(&false))).then_some(seen)
    }

    /// The first instrument with pitch in a part. One taken up later may have been given a name.
    fn tuned(&self, entry: Option<Node>, (name, short): (&str, Option<String>), given: Option<Option<String>>, nodes: &[Node], from: usize, staves: usize) -> Instrument {
        let sound = |tag| {
            let id = given.as_ref().and_then(|_| first_sound(nodes.get(from)?));
            let all = entry.into_iter().flat_map(move |e| all(e, tag)).collect::<Vec<_>>();
            all.iter().find(|i| id.is_some() && i.attribute("id") == id).or(all.first().filter(|_| from == 0)).copied()
        };
        let program = sound("midi-instrument").and_then(|m| number(m, "midi-program"));
        let program = program.map(|p| (p as i64 - 1).clamp(0, 127) as u8);
        let (name, short) = match given.clone() {
            None => (name.to_string(), short),
            Some(words) => (words.or_else(|| text(sound("score-instrument")?, "instrument-name")).unwrap_or_else(|| name.into()), None),
        };
        // Only what is stated before the first note describes the instrument itself.
        let mut st = PartState { divisions: 1, ..Default::default() };
        let before = nodes[..from.min(nodes.len())].iter().flat_map(|m| m.children());
        let here = nodes.get(from).into_iter().flat_map(|m| m.children()).take_while(|n| !n.has_tag_name("note"));
        before.chain(here).filter(|n| n.has_tag_name("attributes")).for_each(|n| attributes(n, &mut st));
        let mut known = recognise(&name, program, st.transposition, false);
        // A part in another language, or for several players, may still say what sound it has.
        let short = short.unwrap_or_else(|| if known.exact { known.short.clone() } else { name.chars().take(6).collect() });
        if let Some(sound) = sound("score-instrument").and_then(|i| text(i, "instrument-name")).filter(|_| !known.exact) {
            let other = recognise(&sound, program, st.transposition, false);
            known = if other.exact { other } else { known };
        }
        let clefs = (1..=staves)
            .map(|s| st.clefs.get(&s).copied().filter(|c| from == 0 || *c != Clef::Percussion).unwrap_or(if s == 1 { Clef::Treble } else { Clef::Bass }))
            .collect();
        Instrument {
            id: known.id,
            short,
            name,
            family: known.family,
            clefs,
            transposition: st.transposition,
            program: program.unwrap_or(known.program),
            kit: vec![],
            lines: 5,
        }
    }

    /// Where a player takes up another instrument: where notes are for another of the part's sounds
    /// with a name we know, or are written for another transposition. Looks at measures for tuned
    /// instruments, after the one where the first of them comes.
    fn changes(&self, part: usize, start: &Instrument, tuned: &[bool], from: usize) -> Vec<InstrumentChange> {
        let mut out: Vec<InstrumentChange> = Vec::new();
        let id = all(self.root, "part").nth(part).and_then(|p| p.attribute("id"));
        let entry = child(self.root, "part-list").and_then(|l| all(l, "score-part").find(|s| s.attribute("id") == id));
        let first = entry.and_then(|e| child(e, "score-instrument")).and_then(|i| i.attribute("id"));
        let first = if from == 0 { first } else { self.parts[part].get(from).and_then(first_sound) };
        let mut st = PartState { divisions: 1, ..Default::default() };
        let mut sound = first;
        for (m, node) in self.parts[part].iter().enumerate() {
            // What the measure starts with, and what sounds the first note is for.
            let mut started = false;
            let mut now = None;
            let mut ahead = PartState { divisions: 1, transposition: st.transposition, clefs: st.clefs.clone(), ..Default::default() };
            for n in node.children() {
                match n.tag_name().name() {
                    "attributes" => {
                        attributes(n, &mut st);
                        if !started {
                            attributes(n, &mut ahead);
                        }
                    }
                    "note" => {
                        started = true;
                        now = now.or_else(|| child(n, "instrument").and_then(|i| i.attribute("id")));
                    }
                    "direction" => now = now.or_else(|| child(child(n, "sound")?, "instrument-change")?.attribute("id")),
                    "sound" => now = now.or_else(|| child(n, "instrument-change")?.attribute("id")),
                    _ => {}
                }
            }
            if !tuned[m] {
                continue;
            }
            let before = out.last().map_or(start, |c| &c.instrument);
            let other = now.filter(|n| Some(*n) != sound);
            sound = now.or(sound);
            if m <= from || other.is_none() && ahead.transposition == before.transposition {
                continue;
            }
            let find = |tag, id| entry.and_then(|e| all(e, tag).find(|i| i.attribute("id") == id));
            let name = other.and_then(|_| find("score-instrument", sound)).and_then(|i| text(i, "instrument-name"));
            let program = find("midi-instrument", sound).and_then(|i| number(i, "midi-program")).map(|p| (p as i64 - 1).clamp(0, 127) as u8);
            let known = name.as_ref().map(|n| recognise(n, program, ahead.transposition, false)).filter(|k| k.exact);
            let clefs = start.clefs.iter().enumerate();
            let clefs = clefs.map(|(s, c)| ahead.clefs.get(&(s + 1)).copied().filter(|c| *c != Clef::Percussion).unwrap_or(*c)).collect();
            let mut next = if sound == first && ahead.transposition == start.transposition {
                start.clone()
            } else if let (Some(name), Some(k)) = (name, known) {
                // The same by another name, as for pizzicato, is no change.
                if k.id == before.id && ahead.transposition == before.transposition {
                    continue;
                }
                let program = program.unwrap_or(k.program);
                Instrument { id: k.id, short: k.short, name, family: k.family, transposition: ahead.transposition, program, ..before.clone() }
            } else if ahead.transposition != before.transposition {
                Instrument { transposition: ahead.transposition, ..before.clone() }
            } else {
                continue;
            };
            if next != *before {
                next.clefs = if next == *start { next.clefs } else { clefs };
                out.push(InstrumentChange { measure: m, instrument: next });
            }
        }
        out
    }

    fn part(&mut self, part: usize, score: &mut Score) -> Result<(), ImportError> {
        let nodes = self.parts[part].clone();
        let staves = score.parts[part].staves.len();
        let mut st = PartState { divisions: 1, homes: homes(&nodes, staves), ..Default::default() };
        let mut bars: Vec<BTreeMap<(usize, String), Vec<Raw>>> = Vec::with_capacity(nodes.len());
        let mut marks = Marks::default();
        let mut slurs = Slurs::default();
        // The clef in force on each staff, and what the end of one measure says of the next.
        let mut clefs: Vec<Clef> = (0..staves).map(|s| score.parts[part].instrument.clef(s)).collect();
        let mut ahead: BTreeMap<(usize, Frac), Clef> = BTreeMap::new();
        let has_kit = self.kits[part].iter().any(Option::is_some);

        for (m, node) in nodes.iter().enumerate() {
            let is_kit = self.kits[part][m].is_some();
            let mut bar: BTreeMap<(usize, String), Vec<Raw>> = BTreeMap::new();
            let full = score.measures[m].len();
            st.clock = Clock::default();
            let mut last = Frac::ZERO;
            let mut changes = std::mem::take(&mut ahead);
            if let Some(i) = score.parts[part].change_at(m) {
                // Its clef comes with it, unless the file goes on with the one before.
                for (i, c) in i.clefs.iter().enumerate() {
                    let old = std::mem::replace(&mut clefs[i], *c);
                    if is_kit || m > 0 && self.kits[part][m - 1].is_some() {
                        continue;
                    }
                    changes.entry((i + 1, Frac::ZERO)).or_insert(old);
                }
            }
            for n in node.children() {
                let at = st.clock.at;
                match n.tag_name().name() {
                    "attributes" => {
                        let before = st.transposition;
                        attributes(n, &mut st);
                        if m > 0 && st.transposition != before && st.transposition != score.parts[part].at(m).transposition {
                            self.lose("changes of transposition (the notes still sound right)");
                        }
                        all(n, "clef").filter(|c| !is_kit && !plain_clef(*c)).for_each(|_| self.lose("unusual clefs, replaced by the nearest"));
                        for (staff, c) in stated_clefs(n).filter(|(s, _)| (1..=staves).contains(s)) {
                            // A file can count time more finely than a score does.
                            let at = if at.den() > 1 << 20 { at.floor_to(Frac::new(1, 1 << 20)) } else { at };
                            // Drums have but one, which comes and goes with them.
                            let there = if at < full { m } else { m + 1 };
                            if self.kits[part].get(there).is_none_or(Option::is_some) || has_kit && c == Clef::Percussion {
                                continue;
                            }
                            if at < full { changes.insert((staff, at), c) } else { ahead.insert((staff, Frac::ZERO), c) };
                        }
                    }
                    "note" => {
                        let chord = child(n, "chord").is_some();
                        let start = if chord { last } else { at };
                        self.note(n, start, &mut st, (part, m, staves), score, &mut bar, &mut slurs, &mut marks);
                        last = start;
                    }
                    "direction" => self.direction(n, at, &st, (part, m, staves), score, &mut marks),
                    "barline" => self.barline(n, m, score),
                    "sound" => self.signs.sound(n, at, m, score),
                    "harmony" => self.harmony(n, at, &st, (part, m, staves), score),
                    "figured-bass" => self.lose("figured bass figures"),
                    _ => {}
                }
                advance(n, &mut st);
                if st.clock.at.den() > 1 << 24 {
                    return Err(bad(format!("measure {} has impossible rhythms", m + 1)));
                }
            }
            bars.push(bar);
            for ((staff, at), clef) in changes {
                if std::mem::replace(&mut clefs[staff - 1], clef) != clef {
                    let here = &mut score.parts[part].staves[staff - 1].measures[m];
                    if at.is_zero() { here.clef = Some(clef) } else { here.clefs.push(ClefChange { at, clef }) }
                }
            }
        }
        slurs.open.iter().for_each(|_| self.lose("slurs without an end"));
        slurs.ends.iter().for_each(|_| self.lose("slurs without a start"));
        let slurs = self.attach_graces(slurs, &mut bars);
        let leaps = self.keep_slurs(slurs, &mut bars);
        marks.wedges.iter().for_each(|_| self.lose("hairpins without an end"));
        marks.pedal.iter().for_each(|_| self.lose("pedal marks without an end"));
        marks.shifts.iter().for_each(|_| self.lose("octave lines without an end (the notes are at true pitch)"));
        self.settle_dashes(std::mem::take(&mut marks.lasted), &marks.dynamics, part, score);
        self.settle_hairpins(part, score);
        let slots = self.voices(part, bars, marks.dynamics, score);
        self.keep_leaps(part, leaps, &slots, score);
        needed_signs(part, score);
        // Words that only say what is shown for every change of instrument.
        let Part { changes, staves, .. } = &mut score.parts[part];
        let names: Vec<(usize, String)> = changes.iter().map(|c| (c.measure, c.instrument.name.to_lowercase())).collect();
        for (m, here) in staves.iter_mut().flat_map(|s| s.measures.iter_mut().enumerate()).filter(|_| !names.is_empty()) {
            here.directions.retain(|d| {
                let DirectionKind::Technique(t) = &d.kind else { return true };
                let t = t.trim_end_matches('.').to_lowercase();
                !names.iter().any(|(at, name)| t == *name && *at == m || m < *at && t.strip_prefix("to ").is_some_and(|t| t == name))
            });
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn note(
        &mut self,
        n: Node,
        at: Frac,
        st: &mut PartState,
        (part, m, staves): (usize, usize, usize),
        score: &Score,
        bar: &mut BTreeMap<(usize, String), Vec<Raw>>,
        slurs: &mut Slurs,
        marks: &mut Marks,
    ) {
        if cues::is_cue(n) {
            let staff = number(n, "staff").map_or(0, |s| (s as usize).clamp(1, staves) - 1);
            let pitched = child(n, "pitch").and_then(|p| self.sounding(p, st, part, m, score)).map(|p| Heard::Pitch(p.midi()));
            if let Some(h) = pitched.or_else(|| Heard::place(n)) {
                self.cues.entry((part, staff, m)).or_default().push((at, h));
            }
            return;
        }
        let head = if self.kits[part][m].is_some() { Head::Normal } else { note_head(n) };
        if kits::head(n).is_none() {
            self.lose("unusual noteheads, shown as ordinary ones");
        }
        let staff = number(n, "staff").map_or(0, |s| (s as usize).clamp(1, staves) - 1);
        let stem = st.stem.clone().filter(|_| child(n, "chord").is_some());
        let voice = text(n, "voice").or_else(|| stem.as_ref().map(|s| s.1.clone())).unwrap_or_else(|| "1".into());
        let on = staff;
        // Notes stay in their voice wherever they are written, unless parts of one chord go apart.
        let home = st.homes.get(&(m, voice.clone())).copied();
        let home = home.filter(|h| h.abs_diff(on) <= FARTHEST as usize && *h < staves && !is_split(n));
        let staff = home.unwrap_or(on);
        if let Some(g) = child(n, "grace") {
            all(n, "lyric").for_each(|_| self.lose("syllables under grace notes"));
            let note = self.pitch(n, st, part, m, score).map(|p| Note { reminder: reminder(n), head, ..Note::new(p) });
            return self.grace(n, g, note, (m, at, staff, voice), slurs);
        }
        let counted = length(n, st);
        if counted <= Frac::ZERO {
            return;
        }
        let mut len = written(n, st).unwrap_or(counted);
        // Notes on one stem last as long as the first, whatever they say.
        match stem.filter(|s| s.0 == on && s.1 == voice) {
            Some(s) => len = s.2,
            None => st.stem = Some((on, voice.clone(), len)),
        }
        let pitch = self.pitch(n, st, part, m, score);
        let tie = all(n, "tie").any(|t| t.attribute("type") == Some("start"));
        let dur = duration(n).filter(|d| d.len() == len);

        let list = bar.entry((staff, voice.clone())).or_default();
        let i = match list.iter().position(|r| r.at == at) {
            Some(i) if list[i].len != len || pitch.is_none() => return self.lose("overlapping notes in one voice"),
            Some(i) => i,
            None => {
                let beam = all(n, "beam").find(|b| b.attribute("number").is_none_or(|n| n == "1")).and_then(|b| b.text());
                let beam = match beam.map(str::trim) {
                    Some("begin") => {
                        self.beams += 1;
                        st.beams.insert(voice.clone(), (self.beams, staff));
                        Some((self.beams, false))
                    }
                    Some("continue" | "end") => st.beams.get(&voice).map(|(b, from)| {
                        if *from != staff {
                            self.between.insert(*b);
                        }
                        (*b, true)
                    }),
                    _ => None,
                };
                let up = text(n, "stem").and_then(|s| ["down", "up"].iter().position(|w| *w == s)).map(|i| i == 1);
                let joined = n.attribute("joined").map(|j| j == "yes");
                let cross = if pitch.is_some() { on as i8 - staff as i8 } else { 0 };
                list.push(Raw { cross, at, len, dur, joined, event: Event::rest(Dur::new(Base::Quarter)), pair: None, signs: [None; 2], up, beam });
                list.len() - 1
            }
        };
        if let Some(p) = pitch
            && !list[i].event.notes.iter().any(|n| n.pitch == p)
        {
            list[i].event.notes.push(Note { tie, reminder: reminder(n), head, ..Note::new(p) });
        }

        for l in all(n, "lyric") {
            self.lyric(l, pitch.is_some(), &mut list[i].event.lyrics);
        }

        let spot: Spot = (m, at, staff, voice.clone());
        let tied_in = all(n, "tie").any(|t| t.attribute("type") == Some("stop"));
        let ends = if at + len >= score.measures[m].len() { (m + 1, Frac::ZERO) } else { (m, at + len) };
        let ends = ((m, at), ends);
        for notation in all(n, "notations").flat_map(|x| x.children()).filter(Node::is_element) {
            match notation.tag_name().name() {
                "slur" => self.slur(notation, End { spot: spot.clone(), grace: None, way: way(notation) }, slurs),
                "fermata" => {
                    add_mark(&mut list[i].event.artics, fermata(notation));
                }
                "articulations" | "technical" => {
                    let e = &mut list[i].event;
                    self.playing(notation, pitch, &mut e.artics, &mut e.notes);
                }
                "dynamics" => {
                    for d in notation.children().filter(Node::is_element) {
                        match dynamic(d.tag_name().name()) {
                            Some(d) => marks.dynamics.push((m, at, at, staff, Some(voice.clone()), d, is_above(notation, notation))),
                            None => self.lose("unusual dynamics"),
                        }
                    }
                }
                "ornaments" => {
                    self.ornament(notation, tied_in, ends, &mut list[i], marks.trilled.entry((staff, voice.clone())).or_default());
                    for o in notation.children().filter(Node::is_element) {
                        let strokes = o.text().and_then(|t| t.trim().parse().ok()).filter(|n| (1..=MAX_STROKES).contains(n));
                        match (o.tag_name().name(), strokes) {
                            ("tremolo", Some(n)) => {
                                list[i].event.tremolo = n;
                                list[i].pair = match o.attribute("type") {
                                    Some("start") => Some(true),
                                    Some("stop") => Some(false),
                                    _ => None,
                                };
                            }
                            ("tremolo", None) => self.lose("unusual tremolos"),
                            _ => {}
                        }
                    }
                }
                "arpeggiate" => {
                    let down = notation.attribute("direction") == Some("down");
                    list[i].event.arpeggio = Some(if down { Arpeggio::Down } else { Arpeggio::Up });
                }
                "non-arpeggiate" => self.lose("brackets beside chords"),
                "glissando" | "slide" => list[i].event.gliss |= notation.attribute("type") == Some("start") && self.kits[part][m].is_none(),
                _ => {}
            }
        }
    }

    /// Reads how a note is played: its articulations, or the technique, finger and string.
    fn playing(&mut self, n: Node, pitch: Option<Pitch>, artics: &mut Vec<Articulation>, notes: &mut [Note]) {
        if n.has_tag_name("articulations") {
            for a in n.children().filter(Node::is_element) {
                let marks: &[Articulation] = match a.tag_name().name() {
                    "staccato" => &[Articulation::Staccato],
                    "staccatissimo" | "spiccato" => &[Articulation::Staccatissimo],
                    "caesura" => &[Articulation::Caesura],
                    "tenuto" => &[Articulation::Tenuto],
                    "accent" => &[Articulation::Accent],
                    "strong-accent" => &[Articulation::Marcato],
                    "detached-legato" => &[Articulation::Tenuto, Articulation::Staccato],
                    "breath-mark" => &[Articulation::Breath],
                    _ => &[],
                };
                if marks.is_empty() {
                    self.lose("less common articulations");
                }
                marks.iter().for_each(|a| add_mark(artics, *a));
            }
            return;
        }
        for t in n.children().filter(Node::is_element) {
            match t.tag_name().name() {
                "up-bow" => add_mark(artics, Articulation::UpBow),
                "down-bow" => add_mark(artics, Articulation::DownBow),
                // The two notes of an artificial one say it.
                "harmonic" if child(t, "artificial").is_some() => {}
                "harmonic" => add_mark(artics, Articulation::Harmonic),
                "stopped" => add_mark(artics, Articulation::Stopped),
                "open" | "open-string" => add_mark(artics, Articulation::Open),
                "snap-pizzicato" => add_mark(artics, Articulation::Snap),
                kind @ ("fingering" | "thumb-position") => {
                    let finger = if kind == "fingering" { t.text().and_then(|t| t.trim().parse().ok()) } else { Some(Finger::THUMB) };
                    let note = notes.iter_mut().find(|n| Some(n.pitch) == pitch);
                    match note.filter(|n| finger.is_some() && n.finger.is_none()) {
                        Some(note) => note.finger = finger,
                        None => self.lose("fingerings with more than one finger for a note"),
                    }
                }
                "string" => {
                    let string = t.text().and_then(|t| t.trim().parse().ok()).filter(|n| (1..=9).contains(n));
                    let note = notes.iter_mut().find(|n| Some(n.pitch) == pitch);
                    match note.filter(|_| string.is_some()) {
                        Some(note) => note.string = string,
                        None => self.lose("numbers of strings"),
                    }
                }
                _ => self.lose("less common playing marks"),
            }
        }
    }

    /// Reads the words of one verse under a note.
    fn lyric(&mut self, n: Node, sung: bool, out: &mut Vec<Syllable>) {
        // Words joined by an elision each have their own text.
        let mut text = String::new();
        for t in n.children().filter(Node::is_element) {
            match t.tag_name().name() {
                "text" => text += t.text().unwrap_or(""),
                "elision" => text.push(ELISION),
                _ => {}
            }
        }
        let mut text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        // Some programs leave hyphens and lines to be typed.
        let typed = text.trim_end_matches(['-', '_']).len();
        let (dash, rule) = (text[typed..].contains('-'), text[typed..].contains('_'));
        if typed > 0 {
            text.truncate(typed);
        }
        if text.trim_matches(ELISION).is_empty() {
            return;
        }
        // Files may name a verse in words of their own, such as `part1verse2`.
        let name = n.attribute("number").unwrap_or("1");
        let digits = name.len() - name.trim_end_matches(|c: char| c.is_ascii_digit()).len();
        let verse = name[name.len() - digits..].parse::<u8>().unwrap_or(1).max(1) - 1;
        let first = (verse..MAX_VERSES).find(|v| out.iter().all(|s| s.verse != *v));
        let (Some(verse), true) = (first, sung) else { return self.lose("syllables of lyrics") };
        let goes_on = matches!(child(n, "syllabic").and_then(|s| s.text()), Some("begin" | "middle")) || typed > 0 && dash;
        let held = typed > 0 && rule || child(n, "extend").is_some_and(|e| e.attribute("type") != Some("stop"));
        let follow = if goes_on { Follow::Hyphen } else if held { Follow::Line } else { Follow::Space };
        out.push(Syllable { verse, text, follow });
        out.sort_by_key(|s| s.verse);
    }

    /// Reads trills and the like on a note that lasts from one moment to another. `trilled` is
    /// where the last note under a trill ended.
    fn ornament(&mut self, n: Node, tied_in: bool, (from, to): (Moment, Moment), r: &mut Raw, trilled: &mut Option<Moment>) {
        for o in n.children().filter(Node::is_element) {
            let name = o.tag_name().name();
            let (kind, exact) = match name {
                "tremolo" => continue,
                "trill-mark" => (OrnamentKind::Trill, true),
                "inverted-mordent" => (OrnamentKind::ShortTrill, o.attribute("long") != Some("yes")),
                "mordent" => (OrnamentKind::Mordent, o.attribute("long") != Some("yes")),
                "turn" => (OrnamentKind::Turn, true),
                "inverted-turn" => (OrnamentKind::InvertedTurn, true),
                "delayed-turn" | "vertical-turn" => (OrnamentKind::Turn, false),
                "delayed-inverted-turn" | "inverted-vertical-turn" => (OrnamentKind::InvertedTurn, false),
                "shake" => (OrnamentKind::ShortTrill, false),
                "accidental-mark" => {
                    let alter = match o.text().map(str::trim) {
                        Some("natural") => 0,
                        Some("sharp" | "natural-sharp") => 1,
                        Some("flat" | "natural-flat") => -1,
                        Some("double-sharp" | "sharp-sharp") => 2,
                        Some("flat-flat" | "double-flat") => -2,
                        _ => {
                            self.lose("unusual accidentals on ornaments");
                            continue;
                        }
                    };
                    let below = match o.attribute("placement") {
                        Some(p) => p == "below",
                        None => r.signs[0].is_some() || r.event.ornament.is_some_and(|o| !o.kind.uses(true)),
                    };
                    r.signs[usize::from(below)] = Some(alter);
                    continue;
                }
                "wavy-line" => {
                    let stops = o.attribute("type") == Some("stop");
                    let goes_on = *trilled == Some(from);
                    match &mut r.event.ornament {
                        Some(o) => o.line |= o.kind == OrnamentKind::Trill,
                        // A line over notes that are not tied together is a trill on each.
                        None if goes_on && !tied_in && !stops => {
                            r.event.ornament = Some(Ornament { line: true, ..Ornament::new(OrnamentKind::Trill) });
                        }
                        None if tied_in || stops => {}
                        None => self.lose("wavy lines without a trill"),
                    }
                    if r.event.ornament.is_some() || goes_on {
                        *trilled = (!stops).then_some(to);
                    }
                    continue;
                }
                _ => {
                    self.lose("unusual ornaments");
                    continue;
                }
            };
            if !exact {
                self.lose("unusual ornaments, shown as the nearest usual one");
            }
            match &r.event.ornament {
                Some(o) if o.kind != kind => self.lose("second ornaments on one note"),
                _ => r.event.ornament = Some(Ornament::new(kind)),
            }
        }
    }

    fn slur(&mut self, n: Node, here: End, slurs: &mut Slurs) {
        let key = n.attribute("number").unwrap_or("1").to_string();
        let fits = |from: &End, to: &End| {
            let when = |e: &End| (e.spot.0, e.spot.1);
            let graced = from.grace.is_some() || to.grace.is_some();
            when(from) < when(to) || graced && when(from) == when(to) && from.grace != to.grace
        };
        let start = match n.attribute("type") {
            Some("start") => true,
            Some("stop") => false,
            _ => return,
        };
        // Voices use the same numbers at once, so one in the same voice is likelier than others.
        let voice = |e: &End| (e.spot.2, e.spot.3.clone());
        let list = if start { &mut slurs.ends } else { &mut slurs.open };
        let near = |(k, e): &(String, End)| *k == key && if start { e.spot.0 == here.spot.0 && fits(&here, e) } else { fits(e, &here) };
        let own = list.iter().rposition(|o| near(o) && voice(&o.1) == voice(&here));
        // An end met before its start is only for one in another voice.
        let found = own.or_else(|| list.iter().rposition(near)).map(|i| list.remove(i).1);
        match (found, start) {
            (Some(end), true) => slurs.done.push((here, end)),
            (Some(from), false) => slurs.done.push((from, here)),
            (None, true) => {
                // One begun again in its voice never ended.
                let old = slurs.open.iter().position(|o| o.0 == key && voice(&o.1) == voice(&here));
                if let Some(i) = old {
                    slurs.open.remove(i);
                    self.lose("slurs without an end");
                }
                slurs.open.push((key, here));
            }
            (None, false) => slurs.ends.push((key, here)),
        }
    }

    /// Reads a grace note, or adds to the chord the last one started.
    fn grace(&mut self, n: Node, g: Node, note: Option<Note>, spot: Spot, slurs: &mut Slurs) {
        let Some(mut note) = note else { return self.lose("rests among grace notes") };
        note.tie = all(n, "tie").any(|t| t.attribute("type") == Some("start"));
        match slurs.graces.last_mut().filter(|l| child(n, "chord").is_some() && l.spot == spot) {
            Some(l) => l.notes.push(note),
            None => {
                let trailing = g.attribute("steal-time-previous").is_some();
                let slash = g.attribute("slash") == Some("yes");
                slurs.graces.push(Loose { spot: spot.clone(), trailing, dur: value(n), notes: vec![note], artics: vec![], ornament: None, slash });
            }
        }
        let last = slurs.graces.len() - 1;
        for mark in all(n, "notations").flat_map(|x| x.children()).filter(Node::is_element) {
            match mark.tag_name().name() {
                "slur" => self.slur(mark, End { spot: spot.clone(), grace: Some(last), way: way(mark) }, slurs),
                "tied" | "tuplet" => {}
                "articulations" | "technical" => {
                    let g = &mut slurs.graces[last];
                    self.playing(mark, Some(note.pitch), &mut g.artics, &mut g.notes);
                    let had = g.artics.len();
                    g.artics.retain(|a| a.fits_graces());
                    (g.artics.len()..had).for_each(|_| self.lose("marks on grace notes"));
                }
                "ornaments" => {
                    let mut r = Raw { at: spot.1, len: Frac::ZERO, dur: None, event: Event::chord(Dur::new(Base::Eighth), vec![note]), pair: None, signs: [None; 2], cross: 0, up: None, beam: None, joined: None };
                    self.ornament(mark, false, ((spot.0, spot.1), (spot.0, spot.1)), &mut r, &mut None);
                    if r.signs != [None; 2] {
                        self.lose("accidentals on the ornaments of grace notes");
                    }
                    slurs.graces[last].ornament = r.event.ornament.map(|o| o.kind);
                }
                _ => self.lose("marks on grace notes"),
            }
        }
    }

    /// Gives each run of grace notes to the note it leads to or away from. Returns the slurs that
    /// are left, between notes.
    fn attach_graces(&mut self, slurs: Slurs, bars: &mut [BTreeMap<(usize, String), Vec<Raw>>]) -> Vec<Arch> {
        /// The note at or just before a place, preferring the same voice.
        fn find<'a>(
            bars: &'a mut [BTreeMap<(usize, String), Vec<Raw>>],
            (m, at, staff, voice): &Spot,
            after: bool,
        ) -> Option<(Spot, &'a mut Raw)> {
            let fits = |r: &Raw| !r.event.is_rest() && if after { r.at + r.len == *at } else { r.at == *at };
            let bar = bars.get_mut(*m)?;
            let own = (*staff, voice.clone());
            let other = bar.iter().find(|(k, l)| k.0 == *staff && l.iter().any(fits)).map(|(k, _)| k.clone());
            let key = if bar.get(&own).is_some_and(|l| l.iter().any(fits)) { own } else { other? };
            let r = bar.get_mut(&key)?.iter_mut().find(|r| fits(r))?;
            Some(((*m, r.at, key.0, key.1), r))
        }
        // Where each grace ended up: its note, and whether it comes after it.
        let mut homes: Vec<Option<(Spot, bool)>> = Vec::with_capacity(slurs.graces.len());
        let mut start = 0;
        for run in slurs.graces.chunk_by(|a, b| a.spot == b.spot && a.trailing == b.trailing) {
            let mine = start..start + run.len();
            start = mine.end;
            let first = &run[0];
            // A slur into the run from outside shows that it belongs to what came before.
            let within = |e: &End| e.grace.is_some_and(|g| mine.contains(&g));
            let after = first.trailing || slurs.done.iter().any(|(a, b)| within(b) && !within(a));
            // Where no value is given, the usual one.
            let usual = Dur::new(if run.len() == 1 { Base::Eighth } else { Base::N16 });
            let mut home = None;
            for after in [after, !after] {
                if home.is_none() && let Some((spot, r)) = find(bars, &first.spot, after) {
                    let g = if after { &mut r.event.after } else { &mut r.event.before };
                    if g.notes.is_empty() && run.len() <= MAX_GRACES {
                        g.notes = run.iter().map(|l| Grace { dur: l.dur.unwrap_or(usual), notes: l.notes.clone(), artics: l.artics.clone(), ornament: l.ornament }).collect();
                        g.notes.iter_mut().for_each(|g| g.notes.sort_by_key(|n| (n.pitch.diatonic(), n.pitch.alter)));
                        g.slash = run.iter().any(|l| l.slash);
                        home = Some((spot, after));
                    }
                }
            }
            if home.is_none() {
                run.iter().for_each(|_| self.lose("grace notes beside rests"));
            }
            homes.extend(run.iter().map(|_| home.clone()));
        }
        let mut out = Vec::new();
        for (from, to) in slurs.done {
            let home = |e: &End| match e.grace {
                Some(g) => homes[g].clone().map(|(spot, after)| (spot, Some(after))),
                None => Some((e.spot.clone(), None)),
            };
            let (Some((a, from_side)), Some((b, to_side))) = (home(&from), home(&to)) else {
                self.lose("slurs");
                continue;
            };
            // Graces under a slur are joined to their note, which is where a longer one then ends.
            for (spot, side) in [(&a, from_side), (&b, to_side)] {
                let raw = bars[spot.0].get_mut(&(spot.2, spot.3.clone())).and_then(|l| l.iter_mut().find(|r| r.at == spot.1));
                if let (Some(after), Some(r)) = (side, raw) {
                    if after { r.event.after.slur = true } else { r.event.before.slur = true }
                }
            }
            if a != b {
                out.push((a, b, from.way));
            }
        }
        out
    }

    fn pitch(&mut self, n: Node, st: &PartState, part: usize, m: usize, score: &Score) -> Option<Pitch> {
        if let Some(kit) = &self.kits[part][m] {
            let (at, exact) = kit.read(n, &st.clefs, score.parts[part].at(m))?;
            if !exact {
                self.lose("pitched notes among unpitched percussion, shown as the nearest of its sounds");
            }
            return Some(at);
        }
        if let Some(p) = child(n, "pitch") {
            return self.sounding(p, st, part, m, score);
        }
        let step = |s: Option<String>| s.and_then(|s| s.chars().next()).and_then(Step::from_letter);
        let octave = |o: Option<f64>| o.unwrap_or(4.0).clamp(-1.0, 10.0) as i8;
        let u = child(n, "unpitched")?;
        self.lose("unpitched percussion notes, shown as pitches");
        Some(Pitch::new(step(text(u, "display-step")).unwrap_or(Step::B), 0, octave(number(u, "display-octave"))))
    }

    /// What sounds for a `pitch` as it is written.
    fn sounding(&mut self, p: Node, st: &PartState, part: usize, m: usize, score: &Score) -> Option<Pitch> {
        let alter = number(p, "alter").unwrap_or(0.0);
        if alter.fract() != 0.0 {
            self.lose("microtones, rounded to the nearest semitone");
        }
        let step = text(p, "step")?.chars().next().and_then(Step::from_letter)?;
        let octave = number(p, "octave").unwrap_or(4.0).clamp(-1.0, 10.0) as i8;
        let written = Pitch::new(step, alter.round().clamp(-2.0, 2.0) as i8, octave);
        if p.attribute("sounding").is_some() {
            return Some(written);
        }
        // Remote keys are respelled for transposing instruments; undo that the same way.
        let (key, to_written) = score.written_key(part, m, false);
        let usual = key.fifths == st.fifths && st.transposition == score.parts[part].at(m).transposition;
        Some(written.transpose(if usual { to_written.inverse() } else { st.transposition }))
    }

    /// A chord symbol, with what it adds and leaves out written after its kind.
    fn harmony(&mut self, n: Node, at: Frac, st: &PartState, (part, m, staves): (usize, usize, usize), score: &mut Score) {
        let staff = number(n, "staff").map_or(0, |s| (s as usize).clamp(1, staves) - 1);
        let moment = moment(n, at, st, score.measures[m].len());
        let tone = |what: &str| {
            let t = child(n, what)?;
            let step = text(t, &format!("{what}-step"))?.trim().chars().next().and_then(Step::from_letter)?;
            Some(Tone { step, alter: number(t, &format!("{what}-alter")).unwrap_or(0.0).round().clamp(-2.0, 2.0) as i8 })
        };
        let kind = child(n, "kind");
        let name = text(n, "kind").unwrap_or_default();
        if name == "none" {
            return self.mark((m, moment), StaffId { part, staff }, DirectionKind::Technique("N.C.".into()), score);
        }
        let said = kind.and_then(|k| k.attribute("text"));
        let mut after = said.or_else(|| chords::printed(&name)).unwrap_or(&name).to_string();
        for d in all(n, "degree").filter(|d| d.attribute("print-object") != Some("no")) {
            let value = text(d, "degree-value").unwrap_or_default();
            // Often the text has it already.
            if said.is_some_and(|t| t.contains(&value)) {
                continue;
            }
            let sign = match number(d, "degree-alter").unwrap_or(0.0) as i32 {
                1.. => "#",
                0 => "",
                _ => "b",
            };
            after += &match (text(d, "degree-type").as_deref(), sign) {
                (Some("subtract"), _) => format!("omit{value}"),
                (_, "") => format!("add{value}"),
                _ => format!("{sign}{value}"),
            };
        }
        let (key, to_written) = score.written_key(part, m, false);
        let usual = key.fifths == st.fifths && st.transposition == score.parts[part].at(m).transposition;
        let to_sound = if usual { to_written.inverse() } else { st.transposition };
        match tone("root").and_then(|root| Harmony::new(root, &after, tone("bass"))) {
            Some(h) => {
                // One at a time.
                let there = score.parts[part].staves[staff].measures[m].directions.iter().any(|d| d.at == moment && matches!(d.kind, DirectionKind::Chord(_)));
                if there {
                    return self.lose("second chord symbols at one moment");
                }
                self.mark((m, moment), StaffId { part, staff }, DirectionKind::Chord(h.transpose(to_sound)), score);
            }
            None => self.lose("chord symbols"),
        }
    }

    fn direction(
        &mut self,
        n: Node,
        at: Frac,
        st: &PartState,
        (part, m, staves): (usize, usize, usize),
        score: &mut Score,
        marks: &mut Marks,
    ) {
        let staff = number(n, "staff").map_or(0, |s| (s as usize).clamp(1, staves) - 1);
        let moment = moment(n, at, st, score.measures[m].len());
        let mut italic = false;
        let mut words = Vec::new();
        let mut quarters = None;
        let mut dashes = None;
        let mut coda = false;
        for d in all(n, "direction-type").flat_map(|t| t.children()).filter(Node::is_element) {
            match d.tag_name().name() {
                "dynamics" => {
                    let d_node = d;
                    for d in d.children().filter(Node::is_element) {
                        match dynamic(d.tag_name().name()) {
                            Some(d) => marks.dynamics.push((m, moment, at, staff, text(n, "voice"), d, is_above(n, d_node))),
                            None => self.lose("unusual dynamics"),
                        }
                    }
                }
                "words" => {
                    italic |= d.attribute("font-style") == Some("italic");
                    words.extend(d.text().map(|t| t.split_whitespace().collect::<Vec<_>>().join(" ")));
                }
                "metronome" => quarters = metronome(d),
                "rehearsal" => {
                    let mark = d.text().map(|t| t.trim().to_string()).filter(|t| !t.is_empty());
                    let info = &mut score.measures[m];
                    info.rehearsal = info.rehearsal.take().or(mark);
                }
                "wedge" => {
                    let key = d.attribute("number").unwrap_or("1").to_string();
                    let shape = match d.attribute("type") {
                        Some("crescendo") => Some(Hairpin::Crescendo),
                        Some("diminuendo") => Some(Hairpin::Diminuendo),
                        Some("stop") => None,
                        _ => continue,
                    };
                    if let Some(shape) = shape {
                        marks.wedges.push((key, (m, moment, staff, shape, is_above(n, d))));
                        continue;
                    }
                    // Some programs leave out the numbers even when hairpins overlap.
                    let open = marks.wedges.iter().rposition(|(k, w)| *k == key && (w.0, w.1) < (m, moment));
                    match open.map(|i| marks.wedges.remove(i).1) {
                        Some(w) => self.hairpin((w, None), (m, moment), part, score),
                        None => self.lose("hairpins without a start"),
                    }
                }
                "pedal" => {
                    let (up, down) = match d.attribute("type") {
                        Some("start" | "resume" | "change") => (true, true),
                        Some("stop" | "discontinue") => (true, false),
                        Some("sostenuto") => {
                            self.lose("pedal marks other than for the right pedal");
                            continue;
                        }
                        _ => continue,
                    };
                    if let Some(from) = marks.pedal.take_if(|p| up && *p < (m, moment)) {
                        self.pedal(from, (m, moment), (part, staves), score);
                    }
                    if down {
                        marks.pedal.get_or_insert((m, moment));
                    }
                }
                "octave-shift" => {
                    let key = d.attribute("number").unwrap_or("1").to_string();
                    let far = if d.attribute("size").is_some_and(|s| s != "8") { 2 } else { 1 };
                    let octaves = match d.attribute("type") {
                        Some("down") => far,
                        Some("up") => -far,
                        Some("stop") => 0,
                        _ => continue,
                    };
                    if octaves != 0 {
                        marks.shifts.push((key, (m, moment, staff, octaves)));
                        continue;
                    }
                    let open = marks.shifts.iter().rposition(|(k, w)| *k == key && (w.0, w.1) < (m, moment));
                    match open.map(|i| marks.shifts.remove(i).1) {
                        Some(from) => self.octave_line(from, (m, moment), part, score),
                        None => self.lose("octave lines without a start (the notes are at true pitch)"),
                    }
                }
                "segno" => self.signs.segno(moment, m, score),
                "coda" => coda = true,
                "dashes" => {
                    let key = d.attribute("number").unwrap_or("1").to_string();
                    match (d.attribute("type"), marks.dashes.iter().position(|o| o.0 == key)) {
                        (Some("start"), _) => {
                            marks.said.push((key.clone(), staff, (m, moment)));
                            dashes = Some(key.clone());
                        }
                        (Some("stop"), Some(i)) => {
                            let (m0, at0) = marks.dashes.remove(i).1;
                            let len = tidy(score.between((m0, at0), (m, moment)));
                            for t in score.measures[m0].tempos.iter_mut().filter(|t| t.at == at0 && len > Frac::ZERO) {
                                if let Pace::Gradual(g) = &mut t.kind {
                                    g.len = len;
                                    self.endless.retain(|e| *e != (m0, at0));
                                }
                            }
                        }
                        _ => {}
                    }
                    if d.attribute("type") == Some("stop")
                        && let Some(i) = marks.said.iter().position(|o| o.0 == key && o.2 < (m, moment))
                    {
                        let (_, staff, from) = marks.said.remove(i);
                        marks.lasted.push((staff, from, (m, moment)));
                    }
                }
                _ => {}
            }
        }
        let shown = quarters.is_some();
        let quarters = quarters.or_else(|| child(n, "sound")?.attribute("tempo")?.parse().ok());
        let quarters = quarters.filter(|q| *q > 0.0 && *q <= 1000.0);
        words.retain(|w| !w.is_empty());
        child(n, "sound").iter().for_each(|s| self.signs.sound(*s, moment, m, score));
        // Often a sentence comes in pieces.
        let sentence = words.join(" ");
        if let Some(fully) = self.signs.words(&sentence, moment, coda, m, score) {
            if !fully {
                self.lose("wording of D.C. and D.S. instructions");
            }
            words.clear();
        }
        let sentence = words.join(" ");
        let way = pace_words(&sentence).filter(|_| !shown);
        if let Some(way) = way.filter(|w| *w != PaceWords::Back || quarters.is_none()) {
            // Those dashes are about the speed.
            marks.said.retain(|o| dashes.is_none() || o.2 != (m, moment));
            let moment = self.pace((m, moment), way, sentence, score);
            marks.dashes.extend(dashes.zip(moment));
            return;
        }
        match quarters {
            Some(quarters) if moment.is_zero() || shown || !words.is_empty() => {
                let (m, moment) = if moment < score.measures[m].len() || m + 1 == score.measures.len() { (m, moment) } else { (m + 1, Frac::ZERO) };
                let info = &mut score.measures[m];
                // Often each part has it.
                let tempo = Pace::Mark(Tempo { text: sentence, quarters });
                if moment < info.len() && !info.paces().iter().any(|t| t.kind.slot() == 0 && (t.at == moment || t.kind == tempo)) {
                    info.set_pace(moment, tempo);
                }
            }
            Some(quarters) if m == 0 && score.measures[0].tempo.is_none() => {
                score.measures[0].tempo = Some(Tempo { text: String::new(), quarters });
            }
            Some(_) => self.lose("tempo changes inside a measure that aren't shown"),
            None if words.is_empty() => {}
            None => {
                let below = match n.attribute("placement") {
                    Some(p) => p == "below",
                    None => italic,
                };
                let words = words.join(" ");
                let kind = if below { DirectionKind::Expression(words) } else { DirectionKind::Technique(words) };
                self.mark((m, moment), StaffId { part, staff }, kind, score);
            }
        }
    }

    /// Puts a gradual change of speed, or the end of it, where it is for everyone, and says where
    /// if it is a gradual one.
    fn pace(&mut self, (m, at): Moment, way: PaceWords, text: String, score: &mut Score) -> Option<Moment> {
        let (m, at) = if at < score.measures[m].len() { (m, at) } else { (m + 1, Frac::ZERO) };
        let info = score.measures.get_mut(m)?;
        let kind = match way {
            PaceWords::Back => Pace::Back(text),
            way => Pace::Gradual(Gradual { text, faster: way == PaceWords::Faster, len: info.len() - at, to: None }),
        };
        // Often each part has it.
        let slot = kind.slot();
        if info.paces().iter().any(|t| t.kind.slot() == slot && (t.at == at || std::mem::discriminant(&t.kind) == std::mem::discriminant(&kind))) {
            return None;
        }
        info.set_pace(at, kind);
        if slot == 1 {
            self.endless.push((m, at));
        }
        (slot == 1).then_some((m, at))
    }

    /// Gradual changes with no end given last until something else is said about the speed, if
    /// that is soon, or else until the end of the measure.
    fn end_paces(&mut self, score: &mut Score) {
        for (m, at) in std::mem::take(&mut self.endless) {
            let near = m..(m + 5).min(score.measures.len());
            let next = near.clone().find_map(|n| {
                let mut there = score.measures[n].paces().into_iter().map(|t| t.at);
                there.find(|x| (n, *x) > (m, at)).map(|x| (n, x))
            });
            let Some(next) = next else { continue };
            let len = score.between((m, at), next);
            for t in score.measures[m].tempos.iter_mut().filter(|t| t.at == at) {
                if let Pace::Gradual(g) = &mut t.kind {
                    g.len = len;
                }
            }
        }
    }

    fn hairpin(&mut self, w: (Wedge, Option<String>), to: (usize, Frac), part: usize, score: &mut Score) {
        let ((m, at, staff, shape, above), words) = w;
        let staff = StaffId { part, staff };
        let from = (m, at);
        // One hairpin at a time on each side of a staff: where two overlap, the later cuts the earlier short.
        let mut to = to;
        for id in score.lines_during(staff, from, &DirectionKind::Hairpin { shape, len: score.between(from, to), words: None }).into_iter().rev() {
            let Some(old) = score.direction(id).cloned() else { continue };
            let DirectionKind::Hairpin { shape: other, len, words: said } = old.kind else { continue };
            if old.above != above {
                continue;
            }
            let start = (id.measure, old.at);
            if start == from {
                // Often the same one again, written for another voice.
                if other != shape || score.later(start, len) != to {
                    self.lose("overlapping hairpins");
                }
                return;
            }
            self.lose("overlapping hairpins, shortened");
            if start < from {
                let len = tidy(score.between(start, from)).max(grid());
                let list = &mut score.parts[part].staves[staff.staff].measures[id.measure].directions;
                list[id.index].kind = DirectionKind::Hairpin { shape: other, len, words: said };
            } else {
                to = start;
            }
        }
        let len = tidy(score.between(from, to));
        if len > Frac::ZERO {
            self.put(from, staff, DirectionKind::Hairpin { shape, len, words }, above, score);
        }
    }

    /// Puts dashes with the words before them that say to get louder or softer. Many programs have the
    /// two apart, and start the dashes again on each system.
    fn settle_dashes(&mut self, mut dashes: Vec<(usize, Moment, Moment)>, loud: &[Loud], part: usize, score: &mut Score) {
        dashes.sort();
        let mut last: Option<(usize, Moment, DirectionId)> = None;
        for (staff, from, to) in dashes {
            let id = StaffId { part, staff };
            let near = |then: Moment, reach: Frac| then <= from && score.between(then, from) <= reach;
            // Offsets can put the words a little after where the dashes start.
            let mut found: Option<(Moment, usize)> = None;
            for m in from.0.saturating_sub(1)..=from.0 {
                for (index, d) in score.staff_measure(id, m).directions.iter().enumerate() {
                    let (DirectionKind::Expression(t) | DirectionKind::Technique(t)) = &d.kind else { continue };
                    let then = (m, d.at);
                    if Hairpin::said(t).is_some() && (near(then, Frac::ONE) || then > from && then < to && score.between(from, then) <= Frac::new(1, 4)) {
                        found = Some((then, index));
                    }
                }
            }
            if let Some((then, index)) = found {
                let d = score.parts[part].staves[staff].measures[then.0].directions.remove(index);
                let above = d.above || matches!(d.kind, DirectionKind::Technique(_));
                let (DirectionKind::Expression(t) | DirectionKind::Technique(t)) = d.kind else { continue };
                let Some(shape) = Hairpin::said(&t) else { continue };
                self.hairpin(((then.0, then.1, staff, shape, above), Some(t)), to, part, score);
                let list = &score.staff_measure(id, then.0).directions;
                let index = list.iter().position(|d| d.at == then.1 && matches!(d.kind, DirectionKind::Hairpin { words: Some(_), .. }));
                last = index.map(|index| (staff, to, DirectionId { staff: id, measure: then.0, index }));
                continue;
            }
            // Not past the dynamic it led to.
            let there = |then: Moment| loud.iter().any(|d| d.3 == staff && (then..=from).contains(&(d.0, d.1)));
            match last.filter(|l| l.0 == staff && near(l.1, Frac::ONE) && !there(l.1)) {
                Some((_, _, on)) => {
                    let start = score.direction(on).map_or(Frac::ZERO, |d| d.at);
                    let len = tidy(score.between((on.measure, start), to));
                    let list = &mut score.parts[part].staves[staff].measures[on.measure].directions;
                    if let Some(l) = list.get_mut(on.index).and_then(|d| d.kind.len_mut()) {
                        *l = len;
                    }
                    last = Some((staff, to, on));
                }
                None => self.lose("dashes that don't say what for"),
            }
        }
    }

    /// Hairpins over the staff are only for some voices where there are others under it. By
    /// themselves they are for everyone, wherever the file has them.
    fn settle_hairpins(&mut self, part: usize, score: &mut Score) {
        for id in score.staff_ids().filter(|id| id.part == part).collect::<Vec<_>>() {
            for m in 0..score.measures.len() {
                for index in (0..score.staff_measure(id, m).directions.len()).rev() {
                    let d = &score.staff_measure(id, m).directions[index];
                    if !d.above || d.kind.len().is_none() {
                        continue;
                    }
                    let (from, kind) = ((m, d.at), d.kind.clone());
                    let under: Vec<_> = score.lines_during(id, from, &kind).into_iter().filter_map(|o| Some((o.measure, score.direction(o)?))).filter(|o| !o.1.above).collect();
                    let same = under.iter().any(|(n, o)| (*n, o.at) == from && o.kind == kind);
                    let alone = under.is_empty();
                    let list = &mut score.parts[part].staves[id.staff].measures[m].directions;
                    if same {
                        // The same for both.
                        list.remove(index);
                    } else if alone {
                        list[index].above = false;
                    }
                }
            }
        }
    }

    fn octave_line(&mut self, (m, at, staff, octaves): (usize, Frac, usize, i8), to: Moment, part: usize, score: &mut Score) {
        let (staff, from) = (StaffId { part, staff }, (m, at));
        let kind = DirectionKind::Octave { octaves, len: tidy(score.between(from, to)) };
        if score.parts[part].at(m).is_kit() || kind.len() <= Some(Frac::ZERO) {
            return;
        }
        match score.lines_during(staff, from, &kind)[..] {
            [] => self.mark(from, staff, kind, score),
            // The same one again, written for another voice.
            [id] if score.direction(id).is_some_and(|d| (id.measure, d.at) == from && d.kind == kind) => {}
            _ => self.lose("overlapping octave lines (the notes are at true pitch)"),
        }
    }

    /// Pedals are for every staff of a part, and stand under the last.
    fn pedal(&mut self, from: Moment, to: Moment, (part, staves): (usize, usize), score: &mut Score) {
        let kind = DirectionKind::Pedal { len: tidy(score.between(from, to)) };
        let staff = StaffId { part, staff: staves - 1 };
        if kind.len() > Some(Frac::ZERO) && score.lines_during(staff, from, &kind).is_empty() {
            self.mark(from, staff, kind, score);
        }
    }

    fn mark(&mut self, at: Moment, id: StaffId, kind: DirectionKind, score: &mut Score) {
        self.put(at, id, kind, false, score);
    }

    fn put(&mut self, (m, at): Moment, id: StaffId, kind: DirectionKind, above: bool, score: &mut Score) {
        // The end of a measure is the start of the next, and nothing starts after the last.
        let (m, at) = if at < score.measures[m].len() { (m, at) } else { (m + 1, Frac::ZERO) };
        if m == score.measures.len() {
            return self.lose("marks after the end");
        }
        let list = &mut score.parts[id.part].staves[id.staff].measures[m].directions;
        let d = Direction { above, ..Direction::new(at, kind) };
        if !list.contains(&d) {
            let i = list.partition_point(|o| o.order() <= d.order());
            list.insert(i, d);
        }
    }

    /// Makes one event of each pair of notes with a tremolo between them.
    fn join_pairs(&mut self, raw: Vec<Raw>) -> Vec<Raw> {
        let mut out: Vec<Raw> = Vec::with_capacity(raw.len());
        for mut r in raw {
            match (r.pair, out.last_mut()) {
                (Some(false), Some(a)) if a.pair == Some(true) && a.at + a.len == r.at && a.len == r.len && !r.event.is_rest() => {
                    // Each is written with the value of both together.
                    let written = r.dur.filter(|d| d.tuplet.is_some_and(|t| t.actual % 2 == 0)).map(|d| {
                        let t = d.tuplet.map(|t| Tuplet { actual: t.actual / 2, ..t });
                        Dur { tuplet: t.filter(|t| t.actual != t.normal), ..d }
                    });
                    a.len += r.len;
                    a.dur = written.filter(|d| d.is_valid() && d.len() == a.len).or_else(|| Dur::exactly(a.len, None));
                    a.event.alternate = std::mem::take(&mut r.event.notes);
                    a.event.notes.iter_mut().chain(&mut a.event.alternate).for_each(|n| n.tie = false);
                    a.event.slur_end |= r.event.slur_end;
                    a.event.phrase_end |= r.event.phrase_end;
                    a.event.gliss = r.event.gliss;
                    let between = [std::mem::take(&mut a.event.after), std::mem::take(&mut r.event.before)];
                    between.iter().flat_map(|g| &g.notes).for_each(|_| self.lose("grace notes inside tremolos"));
                    a.event.after = std::mem::take(&mut r.event.after);
                    a.pair = None;
                }
                (pair, last) => {
                    if let Some(a) = last.filter(|a| a.pair == Some(true)) {
                        (a.pair, a.event.tremolo) = (None, 0);
                        self.lose("unusual tremolos");
                    }
                    if pair == Some(false) {
                        (r.pair, r.event.tremolo) = (None, 0);
                    }
                    out.push(r);
                }
            }
        }
        if let Some(a) = out.last_mut().filter(|a| a.pair.is_some()) {
            a.event.tremolo = 0;
            self.lose("unusual tremolos");
        }
        out
    }

    fn barline(&mut self, n: Node, m: usize, score: &mut Score) {
        let left = match n.attribute("location") {
            Some("left") => true,
            Some("middle") => {
                if child(n, "repeat").is_some() || child(n, "ending").is_some() {
                    self.lose("repeat signs inside a measure");
                }
                if child(n, "fermata").is_some() {
                    self.lose("fermatas over barlines inside a measure");
                }
                return;
            }
            _ => false,
        };
        if let Some(e) = child(n, "ending") && !self.signs.ending(e, left, m, score) {
            self.lose("where some endings begin, or their numbers");
        }
        let before = if left { m.checked_sub(1) } else { Some(m) };
        if let Some(f) = child(n, "fermata") {
            match before.and_then(|b| score.measures.get_mut(b)) {
                Some(info) => info.fermata = Some(fermata(f)),
                None => self.lose("fermatas over the first barline"),
            }
        }
        if let Some(r) = child(n, "repeat") {
            if r.attribute("direction") == Some("forward") {
                if let Some(info) = score.measures.get_mut(m + usize::from(!left)) {
                    info.repeat_start = true;
                }
            } else if let Some(info) = before.and_then(|b| score.measures.get_mut(b)) {
                let times = r.attribute("times").and_then(|t| t.parse().ok()).unwrap_or(2u8);
                info.repeat_end = info.repeat_end.or(Some(times.clamp(2, MOST_TIMES)));
            }
            // The style is that of the repeat, except where the music ends as well.
            if m + 1 < score.measures.len() {
                return;
            }
        }
        let style = match text(n, "bar-style").as_deref() {
            Some("light-light") => Barline::Double,
            Some("light-heavy") => Barline::Final,
            _ => return,
        };
        if let Some(info) = before.and_then(|b| score.measures.get_mut(b)) {
            info.barline = style;
        }
    }

    /// The model has one slur at a time in each voice, so of overlapping ones the longest stays.
    fn keep_slurs(&mut self, mut slurs: Vec<Arch>, bars: &mut [BTreeMap<(usize, String), Vec<Raw>>]) -> Vec<Arch> {
        let mut leaps = Vec::new();
        slurs.sort_by(|a, b| {
            let voice = |s: &Spot| (s.2, s.3.clone(), s.0, s.1);
            voice(&a.0).cmp(&voice(&b.0)).then((b.1.0, b.1.1).cmp(&(a.1.0, a.1.1)))
        });
        // The same one again is for another note of the chord.
        slurs.dedup_by(|b, a| (&a.0, &a.1) == (&b.0, &b.1));
        // Where the last slur and the last phrase mark of a voice end.
        let mut last: [Option<Spot>; 2] = [None, None];
        let voice = |s: &Spot| (s.2, s.3.clone());
        let time = |s: &Spot| (s.0, s.1);
        for (i, (from, to, way)) in slurs.iter().enumerate() {
            if voice(from) != voice(to) {
                leaps.push((from.clone(), to.clone(), *way));
                continue;
            }
            // One that lies over others is best made a phrase mark.
            let over = slurs[i + 1..].iter().take_while(|s| voice(&s.0) == voice(from) && time(&s.0) < time(to));
            let over = over.filter(|s| voice(&s.1) == voice(from)).count() > 0;
            let free = |phrase: &bool| last[usize::from(*phrase)].as_ref().is_none_or(|l| voice(l) != voice(from) || time(l) <= time(from));
            let Some(phrase) = [over, !over].into_iter().find(free) else {
                self.lose("slurs inside two others");
                continue;
            };
            for (spot, start) in [(from, true), (to, false)] {
                let list = bars.get_mut(spot.0).and_then(|b| b.get_mut(&(spot.2, spot.3.clone())));
                if let Some(r) = list.and_then(|l| l.iter_mut().find(|r| r.at == spot.1)) {
                    let (starts, ends) = r.event.slur_ends_mut(phrase);
                    if start { *starts = true } else { *ends = true }
                    if start {
                        *if phrase { &mut r.event.set.phrase } else { &mut r.event.set.slur } = *way;
                    }
                }
            }
            last[usize::from(phrase)] = Some(to.clone());
        }
        leaps
    }

    /// Puts slurs between voices on their first notes, once it is known where each voice went.
    fn keep_leaps(&mut self, part: usize, leaps: Vec<Arch>, slots: &Slots, score: &mut Score) {
        let place = |(measure, at, staff, name): &Spot| {
            let voice = slots.get(&(*measure, *staff))?.iter().position(|s| s.as_ref() == Some(name))?;
            Some(Loc { staff: StaffId { part, staff: *staff }, measure: *measure, voice, at: *at })
        };
        for (from, to, way) in &leaps {
            let (Some(from), Some(to)) = (place(from), place(to)) else {
                self.lose("slurs from one voice to another");
                continue;
            };
            let len = score.between((from.measure, from.at), (to.measure, to.at));
            let events = &mut score.parts[part].staves[from.staff.staff].measures[from.measure].voices[from.voice];
            let mut at = Frac::ZERO;
            let first = events.iter_mut().find(|e| {
                let here = at;
                at += e.dur.len();
                here == from.at && !e.is_rest() && e.leaps.len() < MOST_LEAPS
            });
            match first.filter(|_| len > Frac::ZERO) {
                Some(e) => e.leaps.push(Leap { staff: to.staff.staff, voice: to.voice, len, way: *way, bend: Bends::default() }),
                None => self.lose("slurs from one voice to another"),
            }
        }
    }

    /// Fits the notes of each staff into two voices that fill their measures.
    fn voices(
        &mut self,
        part: usize,
        bars: Vec<BTreeMap<(usize, String), Vec<Raw>>>,
        marks: Vec<Loud>,
        score: &mut Score,
    ) -> Slots {
        let mut all = Slots::new();
        let order = |v: &String| (v.parse::<u32>().unwrap_or(u32::MAX), v.clone());
        let mut names: BTreeMap<usize, BTreeSet<(u32, String)>> = BTreeMap::new();
        for (staff, voice) in bars.iter().flat_map(|b| b.keys()) {
            names.entry(*staff).or_default().insert(order(voice));
        }
        let places = voice_places(&bars, &names);
        let kit = score.parts[part].instrument.is_kit();
        for (m, bar) in bars.into_iter().enumerate() {
            let (_, to_written) = score.written_key(part, m, false);
            let full = score.measures[m].len();
            let time = score.measures[m].time;
            let mut here: BTreeMap<usize, Vec<(usize, String, Vec<Raw>)>> = BTreeMap::new();
            for ((staff, voice), list) in bar {
                let rank = names[&staff].iter().position(|n| n.1 == voice).unwrap_or(0);
                here.entry(staff).or_default().push((rank, voice, list));
            }
            let mut taken: BTreeMap<usize, [Option<String>; VOICES]> = BTreeMap::new();
            for (staff, mut list) in here {
                list.sort_by_key(|v| v.0);
                // A lone voice takes the first place, whatever the file calls it.
                let lone = list.len() == 1;
                let mut slots: [Option<String>; VOICES] = Default::default();
                for (_, name, mut raw) in list {
                    if !kit {
                        raw.iter_mut().for_each(|r| r.sign_ornament(to_written));
                    }
                    if raw.iter().all(|r| r.event.is_rest()) {
                        let mut marks = raw.iter().flat_map(|r| &r.event.artics).filter(|a| a.is_fermata());
                        let over = &mut score.parts[part].staves[staff].measures[m].fermata;
                        *over = over.or(marks.next().copied());
                        continue;
                    }
                    let want = if lone { 0 } else { places[&(staff, name.clone())] };
                    // If that is taken, one with stems the same way, or else any.
                    let slot = [want, want ^ 2].into_iter().chain(0..VOICES).find(|s| slots[*s].is_none());
                    let Some(slot) = slot else {
                        raw.iter().filter(|r| !r.event.is_rest()).for_each(|_| self.lose("notes in a fifth voice"));
                        continue;
                    };
                    let count = raw.iter().filter(|r| !r.event.is_rest()).count();
                    match self.fill(raw, full, time) {
                        Some(events) => {
                            score.parts[part].staves[staff].measures[m].voices[slot] = events;
                            slots[slot] = Some(name);
                        }
                        None => (0..count).for_each(|_| self.lose("notes in rhythms too fine to write")),
                    }
                }
                taken.insert(staff, slots);
            }
            for (_, moment, beside, staff, voice, d, above) in marks.iter().filter(|k| k.0 == m) {
                let slots = taken.get(staff);
                let first = slots.and_then(|s| s.iter().position(|s| s.is_some() && s == voice)).unwrap_or(0);
                let measure = &mut score.parts[part].staves[*staff].measures[m];
                // A little away from its note, it is only moved to look better.
                let near = if *moment > *beside { *moment - *beside } else { *beside - *moment } < Frac::new(1, 8);
                if place(measure, first, *moment, *d) || near && place(measure, first, *beside, *d) {
                    continue;
                }
                let other = |o: &&Direction| o.at == *moment && matches!(o.kind, DirectionKind::Dynamic(_));
                match measure.directions.iter().find(other) {
                    Some(o) if o.kind == DirectionKind::Dynamic(*d) => {}
                    Some(_) if *above => self.put((m, *moment), StaffId { part, staff: *staff }, DirectionKind::Dynamic(*d), true, score),
                    Some(_) => self.lose("second dynamics at one moment"),
                    None => self.mark((m, *moment), StaffId { part, staff: *staff }, DirectionKind::Dynamic(*d), score),
                }
            }
            all.extend(taken.into_iter().map(|(staff, slots)| ((m, staff), slots)));
        }
        all
    }

    /// Turns loose notes into events that exactly fill a measure, adding rests in the gaps.
    fn fill(&mut self, mut raw: Vec<Raw>, full: Frac, time: TimeSig) -> Option<Vec<Event>> {
        raw.sort_by_key(|r| r.at);
        let raw = self.join_pairs(raw);
        let mut out = Vec::new();
        // The beam of the note before.
        let mut under = None;
        let mut at = Frac::ZERO;
        for r in raw {
            if r.at < at || r.at + r.len > full {
                self.lose("overlapping notes in one voice");
                continue;
            }
            rests(&mut out, at, r.at, time)?;
            let durs = match r.dur {
                Some(d) => vec![d],
                None => spell(r.at, r.len, time)?,
            };
            let n = durs.len();
            for (i, dur) in durs.into_iter().enumerate() {
                let mut e = Event::chord(dur, r.event.notes.clone());
                e.tremolo = if r.event.is_rest() { 0 } else { r.event.tremolo };
                e.alternate = r.event.alternate.clone();
                e.alternate.sort_by_key(|n| (n.pitch.diatonic(), n.pitch.alter));
                if i + 1 < n && e.alternate.is_empty() {
                    e.notes.iter_mut().for_each(|n| n.tie = true);
                }
                e.artics = r.event.artics.clone();
                let sounds = !e.is_rest();
                e.artics.retain(|a| if a.ends() { i + 1 == n && sounds } else { i == 0 });
                if i == 0 && !e.is_rest() {
                    e.ornament = r.event.ornament;
                    e.arpeggio = r.event.arpeggio;
                }
                if i > 0 {
                    e.notes.iter_mut().for_each(|n| *n = Note { tie: n.tie, ..Note::new(n.pitch) });
                }
                if i == 0 {
                    e.slur_start = r.event.slur_start;
                    e.slur_end = r.event.slur_end;
                    e.phrase_start = r.event.phrase_start;
                    e.phrase_end = r.event.phrase_end;
                    (e.set.slur, e.set.phrase) = (r.event.set.slur, r.event.set.phrase);
                    e.before = r.event.before.clone();
                    e.lyrics = r.event.lyrics.clone();
                    if self.beamed && !e.is_rest() && e.dur.base.flags() > 0 {
                        let on = r.beam.is_some_and(|(b, on)| on && under == Some(b));
                        e.set.beam = if on { Beaming::Together } else { Beaming::Apart };
                    } else if let Some(on) = r.joined && !e.is_rest() && e.dur.base.flags() > 0 {
                        e.set.beam = if on { Beaming::Together } else { Beaming::Apart };
                    }
                }
                if !e.is_rest() && r.beam.is_none_or(|b| !self.between.contains(&b.0)) {
                    e.set.stem = r.up.map(Way::of);
                }
                if !e.is_rest() {
                    e.set.cross = r.cross;
                }
                if i + 1 == n {
                    e.gliss = r.event.gliss && !e.is_rest();
                    e.after = r.event.after.clone();
                }
                (0..e.drop_loose_graces_ties()).for_each(|_| self.lose("ties on grace notes"));
                out.push(e);
            }
            at = r.at + r.len;
            under = r.beam.map(|b| b.0);
        }
        rests(&mut out, at, full, time)?;
        Some(out)
    }
}

/// When a mark is meant for: it may stand away from the note it is written beside.
fn moment(n: Node, at: Frac, st: &PartState, len: Frac) -> Frac {
    let offset = number(n, "offset").unwrap_or(0.0).clamp(-((1 << 24) as f64), (1 << 24) as f64);
    let offset = Frac::new(offset.round() as i64, st.divisions * 4);
    // Smaller than any note, it only nudges the symbol on the page.
    let nudge = offset < grid() && offset > Frac::ZERO - grid();
    tidy(if nudge { at } else { st.clock.beside(offset) }).min(len)
}

/// Which of its part's sounds the first note of a measure is for.
fn first_sound<'a>(m: &Node<'a, 'a>) -> Option<&'a str> {
    all(*m, "note").find_map(|n| child(n, "instrument")?.attribute("id"))
}

fn fermata(n: Node) -> Articulation {
    match n.text().map(str::trim) {
        Some("angled" | "double-angled") => Articulation::ShortFermata,
        Some("square" | "double-square") => Articulation::LongFermata,
        _ => Articulation::Fermata,
    }
}

fn add_mark(artics: &mut Vec<Articulation>, a: Articulation) {
    if !artics.iter().any(|x| *x == a || x.excludes(a)) {
        artics.push(a);
    }
}

/// Which of our voices each voice of a part is to be: the first and third have stems up. Of two on
/// a staff the first is the upper one. With more it matters which way the file has their stems, or
/// else what their numbers mean in most programs, which count four to a staff.
fn voice_places(
    bars: &[BTreeMap<(usize, String), Vec<Raw>>],
    names: &BTreeMap<usize, BTreeSet<(u32, String)>>,
) -> BTreeMap<(usize, String), usize> {
    let mut out = BTreeMap::new();
    for (&staff, names) in names {
        for (rank, (number, name)) in names.iter().enumerate() {
            let place = if names.len() < 3 {
                rank
            } else {
                let usual = if *number == u32::MAX { rank } else { number.saturating_sub(1) as usize } % VOICES;
                let mine = bars.iter().filter_map(|b| b.get(&(staff, name.clone())));
                let (mut up, mut down) = (0, 0);
                for r in mine.flatten() {
                    up += usize::from(r.up == Some(true));
                    down += usize::from(r.up == Some(false));
                }
                match (up > down, usual.is_multiple_of(2)) {
                    _ if up == down => usual,
                    (true, false) => usual - 1,
                    (false, true) => usual + 1,
                    _ => usual,
                }
            };
            out.insert((staff, name.clone()), place);
        }
    }
    out
}

/// Puts a dynamic on the note at a time, preferring one voice. Says whether there is one with it.
fn place(measure: &mut StaffMeasure, first: usize, at: Frac, d: Dynamic) -> bool {
    std::iter::once(first).chain((0..VOICES).filter(|v| *v != first)).any(|v| {
        let mut p = Frac::ZERO;
        for e in &mut measure.voices[v] {
            if p == at && !e.is_rest() && e.dynamic.is_none_or(|o| o == d) {
                e.dynamic = Some(d);
                return true;
            }
            p += e.dur.len();
        }
        false
    })
}

fn rests(out: &mut Vec<Event>, from: Frac, to: Frac, time: TimeSig) -> Option<()> {
    if from < to {
        out.extend(spell(from, to - from, time)?.into_iter().map(Event::rest));
    }
    Some(())
}

/// Note values that add up to a length, using a tuplet when nothing else fits.
fn spell(at: Frac, len: Frac, time: TimeSig) -> Option<Vec<Dur>> {
    let odd = len.den() >> len.den().trailing_zeros();
    let durs = if odd == 1 && at.is_dyadic() {
        if !(at + len).is_multiple_of(grid()) || !at.is_multiple_of(grid()) {
            return None;
        }
        Dur::exactly(len, None).map(|d| vec![d]).unwrap_or_else(|| decompose(at, len, time, None))
    } else {
        let odd = if odd == 1 { at.den() >> at.den().trailing_zeros() } else { odd };
        let actual = u8::try_from(odd).ok().filter(|n| (3..=31).contains(n))?;
        let normal = 1 << actual.ilog2();
        decompose(at, len, time, Some(Tuplet { actual, normal }))
    };
    (durs.iter().map(|d| d.len()).sum::<Frac>() == len).then_some(durs)
}

/// Simplifies the time or length of a mark if it is too fine for the file format to state.
fn tidy(at: Frac) -> Frac {
    if at.den() > 4096 { at.floor_to(grid()) } else { at }
}

fn length(n: Node, st: &PartState) -> Frac {
    let d = number(n, "duration").unwrap_or(0.0).clamp(0.0, (1 << 24) as f64);
    Frac::new(d.round() as i64, st.divisions * 4)
}

/// The exact length of a note, if its value is not a whole number of units and the file had to
/// round it.
fn written(n: Node, st: &PartState) -> Option<Frac> {
    let unit = Frac::new(1, st.divisions * 4);
    let len = duration(n)?.len();
    let counted = length(n, st);
    let off = (len - counted).max(counted - len);
    (!len.is_multiple_of(unit) && off < unit && off + off <= len).then_some(len)
}

/// Moves the time past an element.
fn advance(n: Node, st: &mut PartState) {
    let counted = length(n, st);
    match n.tag_name().name() {
        "note" if child(n, "chord").is_none() && child(n, "grace").is_none() => {
            let exact = written(n, st);
            st.clock.go(counted, exact);
        }
        "forward" => st.clock.go(counted, None),
        "backup" => st.clock.back(counted),
        _ => {}
    }
}

/// The value a note is written with, out of any tuplet.
fn value(n: Node) -> Option<Dur> {
    let names = ["breve", "whole", "half", "quarter", "eighth", "16th", "32nd", "64th", "128th", "256th"];
    let kind = text(n, "type")?;
    let base = Base::ALL[names.iter().position(|x| *x == kind)?];
    let dots = u8::try_from(all(n, "dot").count()).ok()?;
    Some(Dur { base, dots, tuplet: None }).filter(|d| d.is_valid())
}

fn duration(n: Node) -> Option<Dur> {
    let tuplet = match child(n, "time-modification") {
        None => None,
        Some(t) => {
            let get = |name| number(t, name).filter(|x| (1.0..=64.0).contains(x)).map(|x| x as u8);
            Some(Tuplet { actual: get("actual-notes")?, normal: get("normal-notes")? }).filter(|t| t.actual != t.normal)
        }
    };
    Some(Dur { tuplet, ..value(n)? }).filter(|d| d.is_valid())
}

pub fn attributes(n: Node, st: &mut PartState) {
    if let Some(d) = number(n, "divisions") {
        st.divisions = (d.round() as i64).clamp(1, 1 << 20);
    }
    if let Some(f) = child(n, "key").and_then(|k| number(k, "fifths")) {
        st.fifths = f.clamp(-7.0, 7.0) as i8;
    }
    if let Some(t) = child(n, "transpose") {
        let get = |name| number(t, name).map(|x| x.clamp(-24.0, 24.0) as i32);
        let chromatic = get("chromatic").unwrap_or(0);
        // The step count is optional; take the usual spelling of the interval.
        let usual = [0, 1, 1, 2, 2, 3, 3, 4, 5, 5, 6, 6];
        let guess = usual[chromatic.unsigned_abs() as usize % 12] * chromatic.signum() + chromatic / 12 * 7;
        let octaves = get("octave-change").unwrap_or(0).clamp(-3, 3);
        let diatonic = get("diatonic").unwrap_or(guess) + octaves * 7;
        let chromatic = chromatic + octaves * 12;
        st.transposition = Interval::new(diatonic.clamp(-28, 28) as i8, chromatic.clamp(-48, 48) as i8);
    }
    st.clefs.extend(stated_clefs(n));
}

/// Clefs by staff, counted from 1.
fn stated_clefs<'a>(n: Node<'a, 'a>) -> impl Iterator<Item = (usize, Clef)> + 'a {
    all(n, "clef").map(|c| (c.attribute("number").and_then(|n| n.parse().ok()).unwrap_or(1), clef(c)))
}

fn clef(c: Node) -> Clef {
    let line = number(c, "line").map(|l| l as i32);
    match (text(c, "sign").as_deref(), line, number(c, "clef-octave-change").unwrap_or(0.0) as i32) {
        (Some("percussion"), ..) => Clef::Percussion,
        (Some("F"), ..) => Clef::Bass,
        (Some("C"), Some(4 | 5), _) => Clef::Tenor,
        (Some("C"), ..) => Clef::Alto,
        (_, _, ..=-1) => Clef::Treble8vb,
        _ => Clef::Treble,
    }
}

/// Whether [`clef`] keeps this clef as it is.
fn plain_clef(c: Node) -> bool {
    let octave = number(c, "clef-octave-change").unwrap_or(0.0) as i32;
    text(c, "sign").as_deref() == Some("percussion") || matches!(
        (text(c, "sign").as_deref(), number(c, "line").map(|l| l as i32), octave),
        (Some("G"), None | Some(2), -1 | 0) | (Some("F"), None | Some(4), 0) | (Some("C"), None | Some(3 | 4), 0)
    )
}

/// How a note's accidental is written. Whether it is needed is only known once all notes are read.
/// The head of a note with a pitch. Where a string is touched it is a diamond, said or not.
fn note_head(n: Node) -> Head {
    let touched = |t: Node| child(t, "harmonic").is_some_and(|h| child(h, "touching-pitch").is_some());
    if all(n, "notations").flat_map(|x| all(x, "technical")).any(touched) { Head::Diamond } else { kits::head(n).unwrap_or_default() }
}

fn reminder(n: Node) -> Reminder {
    let Some(a) = child(n, "accidental") else { return Reminder::None };
    let is = |name| a.attribute(name) == Some("yes");
    if is("parentheses") || is("bracket") || is("editorial") { Reminder::Bracketed } else { Reminder::Shown }
}

/// Accidentals that have to be there are no reminders.
fn needed_signs(part: usize, score: &mut Score) {
    for staff in 0..score.parts[part].staves.len() {
        let id = StaffId { part, staff };
        let kit = |m| score.parts[part].at(m).is_kit();
        let needed: Vec<Vec<ReadNote>> = (0..score.measures.len())
            .map(|m| score.read(id, m, false).into_iter().filter(|r| r.needed || kit(m)).collect())
            .collect();
        for (m, all) in needed.iter().enumerate() {
            for r in all {
                let e = &mut score.parts[part].staves[r.staff.staff].measures[m].voices[r.voice][r.event];
                let side = match r.side {
                    Side::First => &mut e.notes,
                    Side::Second => &mut e.alternate,
                    Side::Grace(id) => &mut if id.after { &mut e.after } else { &mut e.before }.notes[id.index].notes,
                };
                let shown = |n: &&mut Note| n.pitch == r.sounding && n.reminder == Reminder::Shown;
                side.iter_mut().filter(shown).for_each(|n| n.reminder = Reminder::None);
            }
        }
    }
}

fn time(t: Node) -> Option<TimeSig> {
    let sum = |s: String| s.split('+').map(|b| b.trim().parse::<u32>().ok()).sum::<Option<u32>>();
    let (beats, unit) = (sum(text(t, "beats")?)?, text(t, "beat-type")?.parse::<u32>().ok()?);
    let one = all(t, "beats").count() == 1;
    let plain = TimeSig::new(u8::try_from(beats).ok()?, u8::try_from(unit).ok()?);
    let time = match t.attribute("symbol") {
        // Only where it means that. Some files have it on others.
        Some("common") if unit == 4 => plain.symbol(),
        Some("cut") if unit == 2 => plain.symbol(),
        _ => text(t, "beats")?.parse().ok().filter(|_| text(t, "beats").is_some_and(|b| b.contains('+'))).and_then(|g| plain.grouped(g, true)),
    };
    Some(time.unwrap_or(plain)).filter(|t| one && t.is_valid())
}

fn metronome(n: Node) -> Option<f32> {
    let names = ["breve", "whole", "half", "quarter", "eighth", "16th", "32nd", "64th", "128th", "256th"];
    let unit = text(n, "beat-unit")?;
    let base = Base::ALL[names.iter().position(|x| *x == unit)?];
    let dots = all(n, "beat-unit-dot").count().min(3) as u8;
    let rate: f32 = text(n, "per-minute")?.trim_start_matches(|c: char| !c.is_ascii_digit()).split(|c: char| !c.is_ascii_digit() && c != '.').next()?.parse().ok()?;
    Some(rate * Dur { base, dots, tuplet: None }.len().to_f32() * 4.0)
}

fn dynamic(name: &str) -> Option<Dynamic> {
    let name = match name {
        "ppppp" | "pppppp" => "pppp",
        "fffff" | "ffffff" => "ffff",
        "sfpp" | "sfzp" => "sfp",
        n => n,
    };
    Dynamic::ALL.into_iter().find(|d| d.name() == name)
}

pub struct Known {
    pub id: String,
    short: String,
    family: Family,
    program: u8,
    /// Whether it is in the catalog.
    pub exact: bool,
}

/// Finds the catalog instrument a part is for, by name if possible, otherwise by MIDI program. Looks
/// only among those without pitch, or those with it.
pub fn recognise(name: &str, program: Option<u8>, transposition: Interval, kit: bool) -> Known {
    let words = |s: &str| -> Vec<String> {
        let s = s.to_lowercase().replace('♭', "b");
        s.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect()
    };
    let given = words(name);
    let has = |w: &str| given.iter().any(|g| g == w || g.strip_suffix('s') == Some(w));
    let other: &[(&str, &str)] = &[
        ("violoncello", "cello"), ("contrabass", "double-bass"), ("bass viol", "double-bass"),
        ("double bass", "double-bass"), ("string bass", "double-bass"), ("cor anglais", "english-horn"),
        ("flauto", "flute"), ("fagotto", "bassoon"), ("corno", "horn-f"), ("horn", "horn-f"),
        ("tromba", "trumpet-c"), ("clarinet", "clarinet-bb"), ("trumpet", "trumpet-bb"),
        ("violino", "violin"), ("viole", "viola"), ("contrabasso", "double-bass"), ("timpano", "timpani"),
        ("cello", "cello"), ("violine", "violin"), ("bratsche", "viola"), ("saxophone", "alto-sax"),
        ("snare", "snare-drum"), ("side drum", "snare-drum"), ("tamburo", "snare-drum"), ("kleine trommel", "snare-drum"),
        ("caisse claire", "snare-drum"), ("gran cassa", "bass-drum"), ("grosse caisse", "bass-drum"),
        ("grosse trommel", "bass-drum"), ("cymbal", "cymbals"), ("piatti", "cymbals"), ("becken", "cymbals"),
        ("gong", "tam-tam"), ("tamtam", "tam-tam"), ("triangolo", "triangle"), ("triangel", "triangle"),
        ("tamburin", "tambourine"), ("wood block", "wood-block"), ("woodblock", "wood-block"), ("clave", "claves"),
        ("electric bass", "bass-guitar"), ("fretless bass", "bass-guitar"),
        ("acoustic bass", "jazz-bass"), ("e bass", "bass-guitar"), ("eb bass", "bass-eb"), ("bb bass", "bass-bb"),
        ("tenor trombone", "trombone"), ("alto horn", "tenor-horn"), ("tenor voice", "tenor"), ("bass voice", "bass"),
        ("mezzo", "mezzo-soprano"), ("vocal", "voice"), ("vocals", "voice"), ("recorder", "alto-recorder"), ("cembalo", "harpsichord"),
        ("clavecin", "harpsichord"), ("orgel", "organ"), ("orgue", "organ"), ("organo", "organ"), ("chimes", "tubular-bells"),
        ("tubular bell", "tubular-bells"), ("fluegelhorn", "flugelhorn"), ("cornetto", "cornet"), ("akkordeon", "accordion"),
        ("oboi", "oboe"), ("hautbois", "oboe"), ("flauti", "flute"), ("flöte", "flute"), ("flöten", "flute"), ("flûte", "flute"),
        ("flauto piccolo", "piccolo"), ("ottavino", "piccolo"), ("corno inglese", "english-horn"), ("englischhorn", "english-horn"),
        ("clarinetti", "clarinet-bb"), ("clarinetto", "clarinet-bb"), ("klarinette", "clarinet-bb"), ("klarinetten", "clarinet-bb"),
        ("clarinette", "clarinet-bb"), ("fagotti", "bassoon"), ("fagott", "bassoon"), ("fagotte", "bassoon"), ("basson", "bassoon"),
        ("contrafagotto", "contrabassoon"), ("kontrafagott", "contrabassoon"), ("corni", "horn-f"), ("hörner", "horn-f"),
        ("trombe", "trumpet-c"), ("trompete", "trumpet-bb"), ("trompeten", "trumpet-bb"), ("trompette", "trumpet-c"),
        ("cornetti", "cornet"), ("tromboni", "trombone"), ("posaune", "trombone"), ("posaunen", "trombone"),
        ("pauken", "timpani"), ("timbales", "timpani"), ("arpa", "harp"), ("harfe", "harp"), ("harpe", "harp"),
        ("violini", "violin"), ("violinen", "violin"), ("violon", "violin"), ("violoncelli", "cello"), ("violoncelle", "cello"),
        ("contrabbasso", "double-bass"), ("contrabassi", "double-bass"), ("contrabbassi", "double-bass"), ("kontrabass", "double-bass"),
        ("kontrabässe", "double-bass"), ("contrebasse", "double-bass"), ("gran tamburo", "bass-drum"), ("cinelli", "cymbals"),
        ("campane", "tubular-bells"), ("glocken", "tubular-bells"), ("cloches", "tubular-bells"),
        ("gitarre", "guitar"), ("guitare", "guitar"), ("chitarra", "guitar"), ("corno di bassetto", "basset-horn"),
        ("bassetthorn", "basset-horn"), ("tom", "tom-toms"), ("drumset", "drum-set"), ("drumkit", "drum-set"), ("drum kit", "drum-set"),
        ("drums", "drum-set"), ("schlagzeug", "percussion"), ("batterie", "percussion"), ("batteria", "percussion"),
    ];
    let named = catalog().map(|i| (words(&i.name), i));
    let aliased = other.iter().filter_map(|(n, id)| Some((words(n), instrument(id)?)));
    let best = named
        .chain(aliased)
        .filter(|(w, i)| i.is_kit() == kit && w.iter().all(|w| has(w)))
        // A tenor or a bass that sounds like a guitar or an instrument to blow is no singer.
        .filter(|(_, i)| i.family != Family::Voice || !matches!(program, Some(24..=39 | 56..=79)))
        .max_by_key(|(w, i)| (w.len(), i.transposition == transposition));
    if let Some((_, i)) = best {
        return Known { id: i.id, short: i.short, family: i.family, program: i.program, exact: true };
    }
    let family = match program {
        Some(0..=7 | 16..=23 | 46) => Family::Keyboard,
        Some(8..=15 | 47 | 112..=119) => Family::Percussion,
        Some(56..=63) => Family::Brass,
        Some(64..=79) => Family::Woodwind,
        Some(52..=54) => Family::Voice,
        _ => Family::Strings,
    };
    Known { id: "other".into(), short: String::new(), family, program: program.unwrap_or(0), exact: false }
}
