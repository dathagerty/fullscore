//! Opens files of MuseScore 3 and 4. They are turned into MusicXML, whose reader already knows what
//! to make of instruments, percussion, voices and signs. What that format can't say as well as
//! theirs is added as attributes of our own: `sounding` for pitches and keys that aren't written
//! for the player, and `joined` for beams set by hand.

use crate::read::{Import, ImportError, LIMIT, all, child, decode, from_musicxml, number};
use roxmltree::{Document, Node, ParsingOptions};
use score::{Base, Dur, Frac, Interval, Pitch, Step};
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write;
use std::io::{Cursor, Read};

/// Units in a quarter note: divides anything down to 256ths, in 3, 5, 7 or 9.
const QUARTER: i64 = 80_640;

fn bad(why: impl ToString) -> ImportError {
    ImportError::NotMuseScore(why.to_string())
}

/// The name of the score itself in a compressed file, and not of a part.
fn inside(bytes: &[u8]) -> Option<String> {
    let zip = zip::ZipArchive::new(Cursor::new(bytes)).ok()?;
    let fits = |n: &&str| n.ends_with(".mscx") && !n.contains("__MACOSX") && !n.contains("Excerpts/");
    zip.file_names().filter(fits).min_by_key(|n| n.len()).map(str::to_owned)
}

pub fn is_musescore(bytes: &[u8]) -> bool {
    if bytes.starts_with(b"PK") {
        return inside(bytes).is_some();
    }
    let start = &bytes[..bytes.len().min(1000)];
    start.windows(10).any(|w| w == b"<museScore")
}

/// Reads a MuseScore file, compressed (`.mscz`) or plain (`.mscx`).
pub fn from_musescore(bytes: &[u8]) -> Result<Import, ImportError> {
    let text = match inside(bytes).filter(|_| bytes.starts_with(b"PK")) {
        None => decode(bytes),
        Some(name) => {
            let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(bad)?;
            let mut out = Vec::new();
            zip.by_name(&name).map_err(bad)?.take(LIMIT + 1).read_to_end(&mut out).map_err(bad)?;
            if out.len() as u64 > LIMIT {
                return Err(bad("it is too large"));
            }
            decode(&out)
        }
    };
    let options = ParsingOptions { allow_dtd: true, ..Default::default() };
    let doc = Document::parse_with_options(&text, options).map_err(bad)?;
    let root = doc.root_element();
    if !root.has_tag_name("museScore") {
        return Err(bad(format!("it starts with <{}>", root.tag_name().name())));
    }
    let version = root.attribute("version").unwrap_or("0");
    if !matches!(version.split('.').next(), Some("3" | "4")) {
        return Err(ImportError::Unsupported("the format of another MuseScore than 3 or 4. Open it there and save it again; that"));
    }
    let score = child(root, "Score").ok_or_else(|| bad("it has no score"))?;
    let (xml, lost) = Reader::new(score)?.write();
    let mut import = from_musicxml(xml.as_bytes())?;
    import.lost.extend(lost.into_iter().map(|(what, n)| format!("{what} ({n})")));
    Ok(import)
}

/// Escapes text.
fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn frac(s: &str) -> Option<Frac> {
    let (a, b) = s.trim().split_once('/')?;
    let (a, b): (i64, i64) = (a.trim().parse().ok()?, b.trim().parse().ok()?);
    ((1..=65536).contains(&b) && a.abs() <= 1024 * b).then(|| Frac::new(a, b))
}

/// A sum of times. Those of a broken file are rounded and cut before they grow out of bounds.
fn sum(a: Frac, b: Frac) -> Frac {
    let end = Frac::new(4096, 1);
    near(a + b).clamp(Frac::ZERO - end, end)
}

fn near(a: Frac) -> Frac {
    if a.den() > 1 << 20 { a.floor_to(Frac::new(1, 4 * QUARTER)) } else { a }
}

/// How many notes there are in the time of how many, in one tuplet or several, each in the one before.
fn ratio(tuplets: &[(i64, i64)]) -> (i64, i64) {
    tuplets.iter().take(3).fold((1, 1), |r, t| (r.0 * t.0, r.1 * t.1))
}

/// What is directly in an element.
fn own<'a>(n: Node<'a, 'a>, name: &str) -> Option<&'a str> {
    child(n, name)?.text().map(str::trim).filter(|t| !t.is_empty())
}

fn hidden(n: Node) -> bool {
    own(n, "visible") == Some("0")
}

/// Text as it is read, without its looks. Signs of their own font become letters where they are.
fn plain(n: Node) -> String {
    fn collect(n: Node, out: &mut String) {
        for c in n.children() {
            match c.tag_name().name() {
                _ if c.is_text() => out.push_str(c.text().unwrap_or_default()),
                "sym" => out.push_str(sign(c.text().unwrap_or_default().trim())),
                "br" => out.push(' '),
                _ => collect(c, out),
            }
        }
    }
    let mut out = String::new();
    collect(n, &mut out);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn sign(name: &str) -> &'static str {
    match name {
        "dynamicPiano" => "p",
        "dynamicForte" => "f",
        "dynamicMezzo" => "m",
        "dynamicSforzando" => "s",
        "dynamicRinforzando" => "r",
        "dynamicZ" => "z",
        "dynamicNiente" => "n",
        "accidentalFlat" | "csymAccidentalFlat" => "♭",
        "accidentalSharp" | "csymAccidentalSharp" => "♯",
        "accidentalNatural" | "csymAccidentalNatural" => "♮",
        "space" => " ",
        _ => "",
    }
}

/// A pitch from its key and its place in the circle of fifths, where 14 is C.
fn spelled(key: i32, tpc: i32) -> Option<Pitch> {
    let around = tpc.saturating_add(1);
    let step = Step::from_letter("FCGDAEB".chars().nth(around.rem_euclid(7) as usize)?)?;
    let alter = i8::try_from(around.div_euclid(7) - 2).ok().filter(|a| a.abs() <= 2)?;
    let octave = (-1..=10).find(|o| Pitch::new(step, alter, *o).midi() == key)?;
    Some(Pitch::new(step, alter, octave))
}

/// The step of a place in the circle of fifths, and how it is altered.
fn tone(tpc: i32) -> Option<(char, i32)> {
    let around = tpc.saturating_add(1);
    let alter = around.div_euclid(7) - 2;
    ("FCGDAEB".chars().nth(around.rem_euclid(7) as usize)).filter(|_| alter.abs() <= 2).map(|s| (s, alter))
}

/// One staff of a part.
struct Staff<'a> {
    /// Its measures, without those that stand for several others.
    measures: Vec<Node<'a, 'a>>,
    /// The clef at the start.
    clef: String,
    lines: i32,
}

struct Player<'a> {
    /// Which one it is.
    at: usize,
    staves: Vec<Staff<'a>>,
    /// Instruments, and the measures from which they are played.
    instruments: Vec<(usize, Kind<'a>)>,
}

struct Kind<'a> {
    node: Node<'a, 'a>,
    transposition: Interval,
    drums: Option<HashMap<i32, Drum>>,
}

impl Kind<'_> {
    /// Whether this is another instrument than the one before, and not only another sound of it.
    fn is_other(&self, before: &Kind) -> bool {
        let (new, old) = (name_of(self.node), name_of(before.node));
        let named = !new.0.is_empty() && new.0 != old.0 && (new.2.is_empty() || new.2 != old.2);
        named || self.transposition != before.transposition || self.drums.is_some() != before.drums.is_some()
    }
}

#[derive(Clone)]
struct Drum {
    name: String,
    line: i32,
    head: String,
}

/// A chord or rest, or a grace.
struct Sung {
    at: Frac,
    len: Frac,
    /// For a grace, whether it comes after its note.
    grace: Option<bool>,
    /// What goes into every note of it, and the notes, or none for a rest.
    common: String,
    notes: Vec<String>,
    /// Goes into the first: marks, by the element they belong in, and lyrics.
    marks: Vec<(&'static str, String)>,
    lyrics: String,
}

/// Notes written in another octave: from where, until where, and how many octaves lower.
type Shift = (Moment, Moment, i32);

/// A measure, and how far into it.
type Moment = (usize, Frac);

/// Something in the measure that isn't a note: when, which comes first, and what.
type Aside = (Frac, u8, String);

/// Where a slur starts or ends: staff, voice, measure, time, and which grace.
type Place = (i64, i64, i64, Frac, Option<i64>);

#[derive(Default)]
struct Bar {
    /// By staff and voice.
    voices: BTreeMap<(usize, usize), Vec<Sung>>,
    asides: Vec<Aside>,
    /// The shape of a fermata over the barline after it.
    fermata: Option<&'static str>,
}

struct Reader<'a> {
    score: Node<'a, 'a>,
    players: Vec<Player<'a>>,
    lens: Vec<Frac>,
    concert: bool,
    lost: BTreeMap<&'static str, usize>,
    slurs: HashMap<(Place, Place), usize>,
    /// How many lines there were so far, to number them.
    lines: usize,
}

/// What is kept while reading one voice of a measure.
struct Hand {
    at: Frac,
    tuplets: Vec<(i64, i64)>,
    fermata: Option<&'static str>,
    graces: Vec<Sung>,
    /// A tremolo to the next chord.
    pair: Option<u8>,
    /// Whether the next chord starts a new beam.
    apart: bool,
    /// Ends of slurs for the next note.
    slurs: Vec<(&'static str, String)>,
    /// The way of the stems of the beam that comes next.
    stem: Option<&'static str>,
}

impl<'a> Reader<'a> {
    fn new(score: Node<'a, 'a>) -> Result<Self, ImportError> {
        let mut out = Reader {
            score, players: Vec::new(), lens: Vec::new(),
            concert: child(score, "Style").and_then(|s| own(s, "concertPitch")) == Some("1"),
            lost: BTreeMap::new(), slurs: HashMap::new(), lines: 0,
        };
        let mut music = all(score, "Staff");
        for part in all(score, "Part") {
            let found: Vec<(Node, Vec<Node>)> = all(part, "Staff")
                .zip(&mut music)
                .map(|(s, m)| (s, all(m, "Measure").filter(|m| child(*m, "multiMeasureRest").is_none()).collect()))
                .collect();
            let Some(first) = child(part, "Instrument") else { continue };
            let tab = |s: &Node| child(*s, "StaffType").and_then(|t| t.attribute("group")) == Some("tablature");
            let only_tab = found.iter().all(|s| tab(&s.0));
            let staves: Vec<Staff> = found.into_iter().enumerate().filter_map(|(i, (s, measures))| {
                if tab(&s) && !only_tab {
                    out.lose("staves with tablature");
                    return None;
                }
                Some(Staff { measures, clef: first_clef(s, first, i), lines: lines(s) })
            }).collect();
            if staves.is_empty() {
                continue;
            }
            let mut instruments = vec![(0, out.kind(first))];
            for m in 0..staves[0].measures.len() {
                for node in staves.iter().filter_map(|s| s.measures.get(m)) {
                    // A change belongs to the measure it is in if it comes before the notes there.
                    let mut played = false;
                    for n in all(*node, "voice").flat_map(|v| v.children()) {
                        played |= n.has_tag_name("Chord");
                        let Some(new) = child(n, "Instrument").filter(|_| n.has_tag_name("InstrumentChange")) else { continue };
                        let (new, from) = (out.kind(new), m + usize::from(played));
                        if instruments.last().is_some_and(|last| !new.is_other(&last.1)) {
                            continue;
                        }
                        instruments.retain(|i| i.0 < from.max(1));
                        instruments.push((from, new));
                    }
                }
            }
            out.players.push(Player { at: out.players.len(), staves, instruments });
        }
        let first = out.players.first().and_then(|p| p.staves.first()).ok_or_else(|| bad("it has no staves"))?;
        let mut time = Frac::new(1, 1);
        for m in &first.measures {
            let sig = all(*m, "voice").flat_map(|v| v.children()).find(|n| n.has_tag_name("TimeSig"));
            time = sig.and_then(|t| frac(&format!("{}/{}", own(t, "sigN")?, own(t, "sigD")?))).filter(|t| *t > Frac::ZERO).unwrap_or(time);
            let len = m.attribute("len").and_then(frac).filter(|l| *l > Frac::ZERO).unwrap_or(time);
            out.lens.push(len);
        }
        if out.lens.is_empty() { Err(bad("it has no measures")) } else { Ok(out) }
    }

    fn lose(&mut self, what: &'static str) {
        *self.lost.entry(what).or_default() += 1;
    }

    fn kind(&mut self, node: Node<'a, 'a>) -> Kind<'a> {
        let get = |name| number(node, name).unwrap_or(0.0).clamp(-48.0, 48.0) as i8;
        let transposition = Interval::new(get("transposeDiatonic"), get("transposeChromatic"));
        let drums = (own(node, "useDrumset") == Some("1")).then(|| {
            all(node, "Drum").filter_map(|d| {
                let drum = Drum {
                    name: own(d, "name").unwrap_or("Drum").to_string(),
                    line: number(d, "line").unwrap_or(4.0).clamp(-20.0, 20.0) as i32,
                    head: own(d, "head").unwrap_or("normal").to_string(),
                };
                Some((d.attribute("pitch")?.parse().ok()?, drum))
            }).collect()
        });
        Kind { node, transposition, drums }
    }

    /// The time some way from a place in a measure, as a measure and how far into it.
    fn away(&self, m: usize, at: Frac, location: Option<Node>) -> (i64, Frac) {
        let far = |name| location.and_then(|l| own(l, name));
        let measures: i64 = far("measures").and_then(|n| n.parse().ok()).unwrap_or(0);
        let (mut m, mut at) = (m as i64 + measures.clamp(-100_000, 100_000), sum(at, far("fractions").and_then(frac).unwrap_or(Frac::ZERO)));
        while at < Frac::ZERO && m > 0 {
            m -= 1;
            at = sum(at, self.lens.get(m as usize).copied().unwrap_or(Frac::ZERO));
        }
        (m, at.max(Frac::ZERO))
    }

    /// The end of a line, if it is one that starts here.
    fn end(&self, spanner: Node, m: usize, at: Frac) -> Option<(usize, Frac)> {
        let (to, at) = self.away(m, at, child(child(spanner, "next")?, "location"));
        let to = usize::try_from(to).ok()?;
        // The end of the last measure may be given as the start of one after it.
        if to < self.lens.len() { Some((to, at)) } else { Some((self.lens.len() - 1, *self.lens.last()?)) }
    }

    fn write(mut self) -> (String, BTreeMap<&'static str, usize>) {
        let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<score-partwise version=\"4.0\">\n");
        self.header(&mut out);
        let players = std::mem::take(&mut self.players);
        out += "<part-list>\n";
        for (p, player) in players.iter().enumerate() {
            list(p, player, &mut out);
        }
        out += "</part-list>\n";
        for (p, player) in players.iter().enumerate() {
            let _ = writeln!(out, "<part id=\"P{p}\">");
            self.part(p, player, &mut out);
            out += "</part>\n";
        }
        out += "</score-partwise>\n";
        (out, self.lost)
    }

    fn header(&self, out: &mut String) {
        let tag = |name: &str| all(self.score, "metaTag").find(|t| t.attribute("name") == Some(name)).map(plain).filter(|t| !t.is_empty());
        let frames = all(self.score, "Staff").next().into_iter().flat_map(|s| s.children()).take_while(|n| !n.has_tag_name("Measure"));
        let texts: Vec<Node> = frames.flat_map(|f| f.children()).filter(|n| n.has_tag_name("Text")).collect();
        let shown = |style: &str| {
            let t = texts.iter().find(|t| own(**t, "style").is_some_and(|s| s.eq_ignore_ascii_case(style)))?;
            child(*t, "text").map(plain).filter(|t| !t.is_empty())
        };
        if let Some(t) = shown("title").or_else(|| tag("workTitle")).or_else(|| tag("movementTitle")) {
            let _ = writeln!(out, "<work><work-title>{}</work-title></work>", esc(&t));
        }
        if let Some(c) = shown("composer").or_else(|| tag("composer")) {
            let _ = writeln!(out, "<identification><creator type=\"composer\">{}</creator></identification>", esc(&c));
        }
        if let Some(s) = shown("subtitle") {
            let _ = writeln!(out, "<credit><credit-type>subtitle</credit-type><credit-words>{}</credit-words></credit>", esc(&s));
        }
    }

    fn part(&mut self, p: usize, player: &Player, out: &mut String) {
        let count = self.lens.len();
        let mut bars: Vec<Bar> = (0..count).map(|_| Bar::default()).collect();
        for (s, staff) in player.staves.iter().enumerate() {
            // Lines over the whole staff: how many octaves, and until when; and trills.
            let mut octaves: Vec<Shift> = Vec::new();
            let mut trills: Vec<(usize, Moment, Moment)> = Vec::new();
            for (m, node) in staff.measures.iter().enumerate().take(count) {
                for (v, voice) in all(*node, "voice").enumerate().take(4) {
                    let mut at = Frac::ZERO;
                    let mut tuplets = Vec::new();
                    for n in voice.children().filter(Node::is_element) {
                        if n.has_tag_name("Spanner")
                            && let (Some(what), Some(end)) = (child(n, "Ottava").or_else(|| child(n, "Trill")), self.end(n, m, at))
                        {
                            if what.has_tag_name("Trill") {
                                trills.push((v, (m, at), end));
                            } else {
                                let far = match own(what, "subtype").unwrap_or_default() {
                                    t if t.starts_with("22") => 3,
                                    t if t.starts_with("15") => 2,
                                    _ => 1,
                                };
                                let down = own(what, "subtype").is_some_and(|t| t.ends_with('b'));
                                octaves.push(((m, at), end, if down { -far } else { far }));
                            }
                        }
                        at = sum(at, self.takes(n, m, &mut tuplets));
                    }
                }
            }
            for (from, to, far) in &octaves {
                self.lines += 1;
                let (n, size) = (self.lines, far.abs() * 7 + 1);
                let kind = if *far > 0 { "down" } else { "up" };
                let line = |kind: &str| aside("above", &format!("<octave-shift type=\"{kind}\" size=\"{size}\" number=\"{n}\"/>"), s, "");
                bars[from.0].asides.push((from.1, 1, line(kind)));
                bars[to.0].asides.push((to.1, 0, line("stop")));
            }
            for m in 0..count.min(staff.measures.len()) {
                for v in 0..4 {
                    self.voice(p, player, (s, m, v), &octaves, &mut bars);
                }
            }
            for (v, from, to) in trills {
                let mut under: Vec<&mut Sung> = Vec::new();
                for (m, bar) in bars.iter_mut().enumerate().take(to.0 + 1).skip(from.0) {
                    let list = bar.voices.get_mut(&(s, v)).into_iter().flatten();
                    under.extend(list.filter(|n| n.grace.is_none() && !n.notes.is_empty() && (m, n.at) >= from && (m, n.at) < to));
                }
                if under.is_empty() {
                    self.lose("trill lines without a note");
                    continue;
                }
                let last = under.len() - 1;
                if !under[0].marks.iter().any(|k| k.1.contains("trill-mark")) {
                    under[0].marks.push(("ornaments", "<trill-mark/>".into()));
                }
                under[0].marks.push(("ornaments", "<wavy-line type=\"start\"/>".into()));
                under[last].marks.push(("ornaments", "<wavy-line type=\"stop\"/>".into()));
            }
        }
        let endings = if p == 0 { self.endings(player) } else { vec![] };
        for (m, bar) in bars.into_iter().enumerate() {
            let implicit = if player.staves[0].measures.get(m).is_some_and(|n| n.attribute("len").is_some()) { " implicit=\"yes\"" } else { "" };
            let _ = writeln!(out, "<measure number=\"{}\"{implicit}>", m + 1);
            self.attributes(player, m, out);
            if p == 0 {
                self.barlines(player, m, true, &endings, out);
            }
            let fermata = bar.fermata;
            self.bar(bar, m, player, out);
            if let Some(shape) = fermata {
                let _ = writeln!(out, "<barline location=\"right\"><fermata>{shape}</fermata></barline>");
            }
            if p == 0 {
                self.barlines(player, m, false, &endings, out);
            }
            out.push_str("</measure>\n");
        }
    }

    /// How long something in a voice takes, following the tuplets it is in.
    fn takes(&self, n: Node, m: usize, tuplets: &mut Vec<(i64, i64)>) -> Frac {
        match n.tag_name().name() {
            "Tuplet" => {
                let get = |name| number(n, name).map(|x| x as i64).filter(|x| (1..=64).contains(x)).unwrap_or(1);
                tuplets.push((get("actualNotes"), get("normalNotes")));
                Frac::ZERO
            }
            "endTuplet" => {
                tuplets.pop();
                Frac::ZERO
            }
            "location" => own(n, "fractions").and_then(frac).unwrap_or(Frac::ZERO),
            "Chord" if is_grace(n).is_some() => Frac::ZERO,
            "Chord" | "Rest" | "RepeatMeasure" | "MeasureRepeat" => {
                let (actual, normal) = ratio(tuplets);
                near(self.value(n, m).0 * Frac::new(normal, actual))
            }
            _ => Frac::ZERO,
        }
    }

    /// The length of a chord or rest out of any tuplet, and its elements in MusicXML.
    fn value(&self, n: Node, m: usize) -> (Frac, String) {
        let stated = child(n, "duration").and_then(|d| match (d.text().and_then(frac), d.attribute("z"), d.attribute("n")) {
            (Some(f), ..) => Some(f),
            (_, Some(z), Some(n)) => frac(&format!("{z}/{n}")),
            _ => None,
        });
        let kind = own(n, "durationType").unwrap_or("measure");
        let names = ["breve", "whole", "half", "quarter", "eighth", "16th", "32nd", "64th", "128th", "256th"];
        let Some(base) = names.iter().position(|x| *x == kind) else {
            return (stated.unwrap_or(self.lens[m]), String::new());
        };
        let dots = number(n, "dots").unwrap_or(0.0).clamp(0.0, 3.0) as u8;
        let len = stated.unwrap_or_else(|| Dur { base: Base::ALL[base], dots, tuplet: None }.len());
        (len, format!("<type>{kind}</type>{}", "<dot/>".repeat(dots.into())))
    }

    /// What a voice has in a measure, and the measure it is written in, which for a sign to repeat
    /// what was before is an earlier one: this many before, or before that if there is a sign there too.
    fn source<'b>(&self, staff: &Staff<'b>, m: usize, v: usize) -> (Vec<Node<'b, 'b>>, Option<usize>) {
        let voice = |m: usize| all(staff.measures[m], "voice").nth(v).into_iter().flat_map(|v| v.children()).filter(Node::is_element).collect::<Vec<_>>();
        let is = |n: &Node| n.has_tag_name("RepeatMeasure") || n.has_tag_name("MeasureRepeat");
        let sign = |m: usize| all(staff.measures[m], "voice").flat_map(|v| v.children()).find(is);
        let mut from = m;
        let mut again = None;
        while from > 0 {
            // Of two or four measures, each says which of them it is.
            let place = number(staff.measures[from], "measureRepeatCount").map(|c| c as usize).filter(|c| (1..=4).contains(c));
            let first = from + 1 - place.unwrap_or(1).min(from + 1);
            let last = if place.is_some() { (first + 4).min(staff.measures.len()) } else { from + 1 };
            let Some(sign) = (first..last).find_map(sign) else { break };
            let far = number(sign, "subtype").map_or(1, |n| n as usize).clamp(1, 4);
            from = from.saturating_sub(far);
            again.get_or_insert(far);
            if place.is_none() && far > 1 {
                break;
            }
        }
        let mut list = voice(from);
        if again.is_some() {
            // Only the notes, and not what else happens in both measures.
            list.retain(|n| ["Chord", "Rest", "Tuplet", "endTuplet", "location"].contains(&n.tag_name().name()));
            list.extend(voice(m).into_iter().filter(|n| !["Chord", "Rest", "Tuplet", "endTuplet", "location"].contains(&n.tag_name().name()) && !is(n)));
        }
        (list, again)
    }

    fn voice(&mut self, p: usize, player: &Player, (s, m, v): (usize, usize, usize), octaves: &[Shift], bars: &mut [Bar]) {
        let staff = &player.staves[s];
        let (nodes, _) = self.source(staff, m, v);
        let kind = &player.instruments.iter().rfind(|i| i.0 <= m).unwrap_or(&player.instruments[0]).1;
        let which = player.instruments.iter().rposition(|i| i.0 <= m).unwrap_or(0);
        let mut hand = Hand { at: Frac::ZERO, tuplets: vec![], fermata: None, graces: vec![], pair: None, apart: false, slurs: vec![], stem: None };
        let mut sung: Vec<Sung> = Vec::new();
        let before = bars[m].asides.len();
        for n in nodes {
            let at = hand.at;
            match n.tag_name().name() {
                "Chord" | "Rest" => {
                    let mut new = self.sung(n, (p, which, kind), staff, (s, m, v), octaves, &mut hand);
                    if new.grace.is_some() {
                        hand.graces.push(new);
                        continue;
                    }
                    hand.at = sum(hand.at, new.len);
                    if let Some(f) = hand.fermata.take() {
                        new.marks.push(("", format!("<fermata>{f}</fermata>")));
                    }
                    let (after, before): (Vec<Sung>, Vec<Sung>) = std::mem::take(&mut hand.graces).into_iter().partition(|g| g.grace == Some(true));
                    sung.extend(before);
                    let end = sum(new.at, new.len);
                    sung.push(new);
                    // They keep these the last first.
                    sung.extend(after.into_iter().rev().map(|g| Sung { at: end, ..g }));
                }
                "Fermata" => {
                    let short = own(n, "subtype").unwrap_or_default();
                    hand.fermata = Some(if short.contains("Short") { "angled" } else if short.contains("Long") { "square" } else { "normal" });
                }
                "Breath" => {
                    let pause = own(n, "symbol").is_some_and(|t| t.starts_with("caesura"));
                    match sung.iter_mut().rfind(|n| n.grace.is_none() && !n.notes.is_empty()) {
                        Some(last) => last.marks.push(("articulations", if pause { "<caesura/>".into() } else { "<breath-mark/>".into() })),
                        None => self.lose("breath marks away from notes"),
                    }
                }
                "Spanner" => self.spanner(n, (s, m, v), at, bars),
                "Beam" => hand.stem = own(n, "StemDirection").and_then(|d| ["up", "down"].into_iter().find(|w| *w == d)),
                "BarLine" | "Clef" | "KeySig" | "TimeSig" | "Segment" | "StaffState" => {
                    if n.has_tag_name("Clef")
                        && at > Frac::ZERO
                        && let Some(c) = clef(clef_name(n), s)
                    {
                        bars[m].asides.push((at, 0, format!("<attributes>{c}</attributes>")));
                    }
                }
                _ => {
                    if let Some(a) = self.aside(n, player, (s, m, v)) {
                        bars[m].asides.push((at, 2, a));
                    }
                    hand.at = sum(hand.at, self.takes(n, m, &mut hand.tuplets));
                }
            }
        }
        // Signs a hair away from a note are meant for it.
        for a in &mut bars[m].asides[before..] {
            a.0 = a.0.min(self.lens[m]);
            let near = sung.iter().map(|n| n.at).find(|t| (*t - a.0).to_f64().abs() < 1.0 / 64.0);
            a.0 = near.unwrap_or(a.0);
        }
        bars[m].fermata = bars[m].fermata.or(hand.fermata);
        hand.graces.iter().for_each(|_| self.lose("grace notes without a note"));
        if sung.iter().any(|n| !n.notes.is_empty()) || v == 0 {
            bars[m].voices.insert((s, v), sung);
        }
    }

    fn sung(&mut self, n: Node, (p, which, kind): (usize, usize, &Kind), staff: &Staff, (s, m, v): (usize, usize, usize), octaves: &[Shift], hand: &mut Hand) -> Sung {
        let at = hand.at;
        let grace = is_grace(n);
        let (out_of, value) = self.value(n, m);
        let mut ratio = ratio(&hand.tuplets);
        let len = if grace.is_some() { Frac::ZERO } else { near(out_of * Frac::new(ratio.1, ratio.0)) };
        let mut marks: Vec<(&'static str, String)> = Vec::new();

        // A tremolo to the next chord has both written with the whole value.
        let pairs = child(n, "TremoloTwoChord").or_else(|| child(n, "Tremolo").filter(|t| own(*t, "subtype").is_some_and(|t| t.starts_with('c'))));
        let strokes = |t: Node| own(t, "subtype").and_then(|t| t.trim_start_matches(['r', 'c']).parse::<u32>().ok()).filter(|n| n.is_power_of_two() && *n >= 8).map(|n| n.ilog2() as u8 - 2);
        let mut pair = |ratio: &mut (i64, i64), n: u8, kind: &str| {
            marks.push(("ornaments", format!("<tremolo type=\"{kind}\">{n}</tremolo>")));
            *ratio = (ratio.0 * 2, ratio.1);
        };
        if let Some(n) = hand.pair.take_if(|_| n.has_tag_name("Chord")) {
            pair(&mut ratio, n, "stop");
        } else if let Some(n) = pairs.and_then(strokes) {
            pair(&mut ratio, n, "start");
            hand.pair = Some(n);
        } else if let Some(t) = child(n, "TremoloSingleChord").or_else(|| child(n, "Tremolo").filter(|_| pairs.is_none())) {
            match strokes(t) {
                Some(n) => marks.push(("ornaments", format!("<tremolo type=\"single\">{n}</tremolo>"))),
                None => self.lose("unusual tremolos"),
            }
        }

        let moved = number(n, "staffMove").unwrap_or(0.0) as i64;
        let mut common = value;
        if ratio.0 != ratio.1 {
            let _ = write!(common, "<time-modification><actual-notes>{}</actual-notes><normal-notes>{}</normal-notes></time-modification>", ratio.0, ratio.1);
        }
        let beam = if grace.is_none() && n.has_tag_name("Chord") { hand.stem.take() } else { None };
        if let Some(d) = own(n, "StemDirection").filter(|d| ["up", "down"].contains(d)).or(beam) {
            let _ = write!(common, "<stem>{d}</stem>");
        }
        let _ = write!(common, "<voice>{}</voice><staff>{}</staff>", s * 4 + v + 1, (s as i64 + moved).max(0) + 1);

        // Beams set by hand. One that ends has the next note start its own.
        let mode = own(n, "BeamMode").unwrap_or_default();
        let joined = match mode {
            "begin" | "no" => " joined=\"no\"",
            "mid" | "end" => " joined=\"yes\"",
            _ if hand.apart => " joined=\"no\"",
            _ => "",
        };
        if grace.is_none() {
            hand.apart = mode == "no" || mode == "end";
        }

        let index = grace.map(|_| hand.graces.len() as i64);
        if grace.is_none() {
            marks.append(&mut hand.slurs);
        }
        for x in all(n, "Spanner") {
            if x.attribute("type") != Some("Slur") {
                continue;
            }
            let place = (s, m, v);
            if let Some((number, start)) = self.slur(x, place, at, index) {
                let side = child(x, "Slur").and_then(|s| own(s, "up")).map(|u| format!(" placement=\"{}\"", if u == "up" { "above" } else { "below" }));
                let kind = if start { "start" } else { "stop" };
                let start = format!("<slur type=\"{kind}\" number=\"{number}\"");
                let slur = ("", format!("{start}{}/>", side.unwrap_or_default()));
                // One from grace to grace is taken to be up to their note, as slurs of graces are here.
                let within = child(x, "prev").and_then(|p| child(p, "location")).is_some_and(|l| own(l, "grace").is_some() && l.children().filter(Node::is_element).count() == 1);
                if within && grace == Some(false) {
                    hand.slurs.push(slur);
                    continue;
                }
                // Some have the same one several times.
                if !marks.iter().any(|m| m.1.starts_with(&start)) {
                    marks.push(slur);
                }
            }
        }
        for a in all(n, "Articulation").chain(all(n, "Ornament")) {
            self.mark(a, &mut marks);
        }
        if let Some(a) = child(n, "Arpeggio") {
            match own(a, "subtype") {
                Some("3") => marks.push(("", "<non-arpeggiate/>".into())),
                Some("2" | "5") => marks.push(("", "<arpeggiate direction=\"down\"/>".into())),
                _ => marks.push(("", "<arpeggiate/>".into())),
            }
        }
        for (name, what) in [("ChordLine", "falls, doits and the like"), ("StemSlash", "slashes through stems")] {
            all(n, name).for_each(|_| self.lose(what));
        }

        let mut notes = Vec::new();
        let small = own(n, "small") == Some("1");
        let mut written = 0;
        for note in all(n, "Note") {
            let Some(key) = number(note, "pitch").map(|k| k as i32) else { continue };
            let mut x = String::new();
            // Small notes that aren't played show what others have.
            if own(note, "play") == Some("0") && (small || own(note, "small") == Some("1")) {
                x += "<cue/>";
            }
            match &kind.drums {
                Some(drums) => {
                    let drum = drums.get(&key).cloned().unwrap_or_else(|| Drum { name: "Drum".into(), line: 4, head: "normal".into() });
                    let line = if staff.lines == 1 { drum.line + 4 } else { drum.line };
                    let place = Pitch::from_diatonic(Pitch::new(Step::F, 0, 5).diatonic() - line, 0);
                    let _ = write!(x, "<unpitched><display-step>{}</display-step><display-octave>{}</display-octave></unpitched>", place.step.letter(), place.octave);
                    let _ = write!(x, "<instrument id=\"P{p}-I{which}-{key}\"/>");
                    let head = head(own(note, "head").unwrap_or(&drum.head));
                    let _ = write!(x, "<notehead>{head}</notehead>");
                }
                None => {
                    let key = key + 12 * octaves.iter().filter(|o| o.0 <= (m, at) && (m, at) < o.1).map(|o| o.2).sum::<i32>();
                    let tpc = number(note, "tpc").map(|t| t as i32);
                    let Some(pitch) = tpc.and_then(|t| spelled(key, t)).or_else(|| (0..=127).contains(&key).then(|| Pitch::from_midi(key, score::Key::new(0)))) else { continue };
                    let _ = write!(x, "<pitch sounding=\"yes\"><step>{}</step><alter>{}</alter><octave>{}</octave></pitch>", pitch.step.letter(), pitch.alter, pitch.octave);
                    let _ = write!(x, "<instrument id=\"P{p}-I{which}\"/>");
                    if let Some(h) = own(note, "head").filter(|h| *h != "normal") {
                        let _ = write!(x, "<notehead>{}</notehead>", head(h));
                    }
                }
            }
            for a in all(note, "Accidental") {
                let bracket = own(a, "bracket").is_some_and(|b| b != "0");
                // Which one it is follows from the pitch.
                let _ = write!(x, "<accidental{}>sharp</accidental>", if bracket { " parentheses=\"yes\"" } else { "" });
                if !matches!(own(a, "subtype"), None | Some("accidentalSharp" | "accidentalFlat" | "accidentalNatural" | "accidentalDoubleSharp" | "accidentalDoubleFlat" | "accidentalNaturalSharp" | "accidentalNaturalFlat")) {
                    self.lose("accidentals for microtones");
                }
            }
            let mut here = String::new();
            for t in all(note, "Spanner") {
                let start = child(t, "next").is_some();
                match t.attribute("type") {
                    Some("Tie") => {
                        let _ = write!(x, "<tie type=\"{}\"/>", if start { "start" } else { "stop" });
                    }
                    Some("Glissando") if start => here += "<glissando type=\"start\"/>",
                    _ => {}
                }
            }
            for f in all(note, "Fingering") {
                let text = child(f, "text").map(plain).unwrap_or_default();
                let string = own(f, "style").is_some_and(|s| s.to_lowercase().contains("string"));
                let tag = if string { "string" } else { "fingering" };
                let _ = write!(here, "<technical><{tag}>{}</{tag}></technical>", esc(&text));
            }
            if !here.is_empty() {
                let _ = write!(x, "<notations>{here}</notations>");
            }
            if written > 0 {
                x.insert_str(0, "<chord/>");
            }
            if let Some(after) = grace {
                let slash = child(n, "acciaccatura").is_some();
                x.insert_str(0, match (after, slash) {
                    (true, _) => "<grace steal-time-previous=\"20\"/>",
                    (false, true) => "<grace slash=\"yes\"/>",
                    (false, false) => "<grace/>",
                });
            }
            let home = if moved != 0 { format!(" home=\"{}\"", s + 1) } else { String::new() };
            notes.push(format!("<note{joined}{home}>{x}"));
            written += 1;
        }
        let lyrics = all(n, "Lyrics").map(lyric).collect();
        Sung { at, len, grace, common, notes, marks, lyrics }
    }

    /// The number of a slur, given when either end of it is met, and whether it starts here.
    fn slur(&mut self, spanner: Node, (s, m, v): (usize, usize, usize), at: Frac, grace: Option<i64>) -> Option<(usize, bool)> {
        let start = child(spanner, "next").is_some();
        let location = child(child(spanner, if start { "next" } else { "prev" })?, "location");
        let far = |name| location.and_then(|l| number(l, name)).map(|x| x as i64);
        let here: Place = (s as i64, v as i64, m as i64, at, grace);
        let (m, at) = self.away(m, at, location);
        let there: Place = (here.0 + far("staves").unwrap_or(0), here.1 + far("voices").unwrap_or(0), m, at, far("grace"));
        if here == there {
            return None;
        }
        let new = self.lines + 1;
        let number = *self.slurs.entry(if start { (here, there) } else { (there, here) }).or_insert(new);
        self.lines = self.lines.max(number);
        Some((number, start))
    }

    /// Something over or under a note.
    fn mark(&mut self, a: Node, marks: &mut Vec<(&'static str, String)>) {
        let name = own(a, "subtype").unwrap_or_default();
        let name = name.trim_end_matches("Above").trim_end_matches("Below");
        let artics: &[&str] = match name {
            "articStaccato" => &["staccato"],
            "articStaccatissimo" | "articStaccatissimoStroke" | "articStaccatissimoWedge" => &["staccatissimo"],
            "articTenuto" => &["tenuto"],
            "articAccent" => &["accent"],
            "articMarcato" => &["strong-accent"],
            "articAccentStaccato" => &["accent", "staccato"],
            "articMarcatoStaccato" => &["strong-accent", "staccato"],
            "articMarcatoTenuto" => &["strong-accent", "tenuto"],
            "articTenutoAccent" => &["tenuto", "accent"],
            "articTenutoStaccato" => &["detached-legato"],
            _ => &[],
        };
        if !artics.is_empty() {
            marks.extend(artics.iter().map(|a| ("articulations", format!("<{a}/>"))));
            return;
        }
        let playing = match name {
            "stringsUpBow" => "up-bow",
            "stringsDownBow" => "down-bow",
            "stringsHarmonic" => "harmonic",
            "brassMuteClosed" => "stopped",
            "brassMuteOpen" => "open",
            "pluckedSnapPizzicato" => "snap-pizzicato",
            "stringsThumbPosition" => "thumb-position",
            _ => "",
        };
        if !playing.is_empty() {
            marks.push(("technical", format!("<{playing}/>")));
            return;
        }
        let ornament = match name {
            "ornamentTrill" => "trill-mark",
            "ornamentTurn" => "turn",
            "ornamentTurnInverted" | "ornamentTurnSlash" => "inverted-turn",
            "ornamentShortTrill" => "inverted-mordent",
            "ornamentMordent" => "mordent",
            n if n.starts_with("ornament") => "other-ornament",
            _ => return self.lose("less common articulations"),
        };
        let mut x = format!("<{ornament}/>");
        for a in all(a, "Accidental") {
            let sign = match own(a, "subtype") {
                Some("accidentalSharp") => "sharp",
                Some("accidentalFlat") => "flat",
                Some("accidentalNatural") => "natural",
                Some("accidentalDoubleSharp") => "double-sharp",
                Some("accidentalDoubleFlat") => "flat-flat",
                _ => continue,
            };
            let side = own(a, "placement").unwrap_or("above");
            let _ = write!(x, "<accidental-mark placement=\"{side}\">{sign}</accidental-mark>");
        }
        marks.push(("ornaments", x));
    }

    /// Lines that start here, other than those for a whole staff's notes.
    fn spanner(&mut self, n: Node, (s, m, v): (usize, usize, usize), at: Frac, bars: &mut [Bar]) {
        let Some(end) = self.end(n, m, at) else { return };
        let Some(what) = n.children().find(|c| c.is_element() && !["next", "prev"].contains(&c.tag_name().name())) else { return };
        self.lines += 1;
        let number = self.lines;
        let voice = format!("<voice>{}</voice>", s * 4 + v + 1);
        let place = |usual| placement(what, usual);
        let words = || child(what, "beginText").map(plain).unwrap_or_default();
        let mut line = |side: &str, start: String, stop: String| {
            bars[m].asides.push((at, 2, aside(side, &start, s, &voice)));
            bars[end.0].asides.push((end.1, 1, aside(side, &stop, s, &voice)));
        };
        let dashes = |words: &str| {
            let looks = if words.is_empty() { String::new() } else { format!("<words font-style=\"italic\">{}</words></direction-type><direction-type>", esc(words)) };
            (format!("{looks}<dashes type=\"start\" number=\"{number}\"/>"), format!("<dashes type=\"stop\" number=\"{number}\"/>"))
        };
        match what.tag_name().name() {
            "HairPin" => {
                let kind = own(what, "subtype").unwrap_or("0");
                // Those written out as a word and a line.
                if let "2" | "3" = kind {
                    let said = words();
                    let usual = if kind == "2" { "cresc." } else { "dim." };
                    let (start, stop) = dashes(if said.is_empty() { usual } else { &said });
                    return line(place("below"), start, stop);
                }
                let said = words();
                if !said.is_empty() {
                    line(place("below"), format!("<words font-style=\"italic\">{}</words>", esc(&said)), String::new());
                }
                let kind = if kind == "1" { "diminuendo" } else { "crescendo" };
                line(place("below"), format!("<wedge type=\"{kind}\" number=\"{number}\"/>"), format!("<wedge type=\"stop\" number=\"{number}\"/>"));
            }
            "Pedal" => line("below", "<pedal type=\"start\"/>".into(), "<pedal type=\"stop\"/>".into()),
            "TextLine" | "GradualTempoChange" => {
                let usual = own(what, "tempoChangeType").unwrap_or_default();
                let said = Some(words()).filter(|w| !w.is_empty()).unwrap_or_else(|| usual.into());
                if said.is_empty() {
                    return self.lose("lines without words");
                }
                let (start, stop) = dashes(&said);
                line(place("above"), start, stop);
            }
            "Volta" | "Ottava" | "Trill" | "Slur" | "Tie" => {}
            "LetRing" | "PalmMute" | "Vibrato" | "WhammyBar" | "Rasgueado" | "HarmonicMark" | "PickScrape" => self.lose("lines for guitars"),
            _ => self.lose("unusual lines"),
        }
    }

    /// Words, dynamics, tempo, chord symbols and other signs at a moment.
    fn aside(&mut self, n: Node, player: &Player, (s, m, v): (usize, usize, usize)) -> Option<String> {
        let voice = format!("<voice>{}</voice>", s * 4 + v + 1);
        let said = child(n, "text").map(plain).unwrap_or_default();
        let words = |usual: &str| {
            let slanted = child(n, "text").is_some_and(|t| t.children().any(|c| c.has_tag_name("i"))) || own(n, "italic") == Some("1") || n.has_tag_name("Expression");
            let looks = if slanted { " font-style=\"italic\"" } else { "" };
            (!said.is_empty()).then(|| aside(placement(n, usual), &format!("<words{looks}>{}</words>", esc(&said)), s, ""))
        };
        match n.tag_name().name() {
            "Dynamic" => {
                if hidden(n) {
                    return None;
                }
                let kind = own(n, "subtype").unwrap_or_default();
                let known = |k: &str| !k.is_empty() && k.len() <= 6 && k.chars().all(|c| "pmfsrzn".contains(c));
                // What isn't in their list is spelled out, maybe with words after it.
                let (loud, rest) = match said.split_once(' ') {
                    _ if known(kind) => (kind, if known(said.split(' ').next().unwrap_or_default()) { said.split_once(' ').map_or("", |s| s.1) } else { "" }),
                    Some((first, rest)) if known(first) => (first, rest),
                    None if known(&said) => (&said[..], ""),
                    _ => return words("below"),
                };
                let more = if rest.is_empty() { String::new() } else { format!("</direction-type><direction-type><words font-style=\"italic\">{}</words>", esc(rest)) };
                Some(aside(placement(n, "below"), &format!("<dynamics><{loud}/></dynamics>{more}"), s, &voice))
            }
            "StaffText" | "SystemText" | "PlayTechAnnotation" | "Sticking" | "TripletFeel" => words("above"),
            "Expression" => words("below"),
            "InstrumentChange" => {
                let Some((which, (_, kind))) = player.instruments.iter().enumerate().find(|i| Some(i.1.1.node) == child(n, "Instrument")) else {
                    return if hidden(n) { None } else { words("above") };
                };
                let name = name_of(kind.node);
                let shown = if hidden(n) { name.0 } else { said };
                let id = format!("P{}-I{which}", player.at);
                Some(format!("<direction placement=\"above\"><direction-type><words>{}</words></direction-type><sound><instrument-change id=\"{id}\"/></sound></direction>", esc(&shown)))
            }
            "RehearsalMark" => (!said.is_empty()).then(|| aside("above", &format!("<rehearsal>{}</rehearsal>", esc(&said)), s, "")),
            "Tempo" => Some(tempo(n)),
            "Marker" | "Jump" => jump(n),
            "Harmony" => {
                let info = child(n, "harmonyInfo").unwrap_or(n);
                let name = own(info, "name").unwrap_or_default();
                let get = |tag, of: &str| {
                    let (step, alter) = tone(number(info, tag)? as i32)?;
                    Some(format!("<{of}><{of}-step>{step}</{of}-step><{of}-alter>{alter}</{of}-alter></{of}>"))
                };
                let Some(root) = get("root", "root") else {
                    if name.replace('.', "").eq_ignore_ascii_case("nc") {
                        return Some(format!("<harmony><kind>none</kind><staff>{}</staff></harmony>", s + 1));
                    }
                    // Numbers for chords and the like are only words here.
                    return (!name.is_empty()).then(|| aside(placement(n, "above"), &format!("<words>{}</words>", esc(name)), s, ""));
                };
                let bass = get("base", "bass").or_else(|| get("bass", "bass")).unwrap_or_default();
                Some(format!("<harmony>{root}<kind text=\"{}\">other</kind>{bass}<staff>{}</staff></harmony>", esc(name), s + 1))
            }
            "FretDiagram" => {
                self.lose("diagrams for guitars");
                child(n, "Harmony").and_then(|h| self.aside(h, player, (s, m, v)))
            }
            "FiguredBass" => {
                self.lose("figured bass figures");
                None
            }
            "Symbol" if own(n, "name") == Some("keyboardPedalPed") => Some(aside("below", "<pedal type=\"start\"/>", s, &voice)),
            "Symbol" if own(n, "name") == Some("keyboardPedalUp") => Some(aside("below", "<pedal type=\"stop\"/>", s, &voice)),
            "Symbol" | "Image" => {
                self.lose("signs and pictures put in by hand");
                None
            }
            _ => None,
        }
    }

    fn attributes(&self, player: &Player, m: usize, out: &mut String) {
        let mut x = String::new();
        let change = player.instruments.iter().find(|i| i.0 == m);
        if m == 0 {
            let _ = write!(x, "<divisions>{QUARTER}</divisions><staves>{}</staves>", player.staves.len());
        }
        for (s, staff) in player.staves.iter().enumerate() {
            let first = |name: &str| {
                let mut at = Frac::ZERO;
                let mut tuplets = Vec::new();
                all(*staff.measures.get(m)?, "voice").next()?.children().filter(Node::is_element).take_while(|n| {
                    let before = at;
                    at = sum(at, self.takes(*n, m, &mut tuplets));
                    before.is_zero()
                }).find(|n| n.has_tag_name(name))
            };
            if s == 0 && let Some(k) = first("KeySig") {
                // Later versions say what it is as it sounds.
                let sounds = number(k, "concertKey").map(|f| (f, " sounding=\"yes\""));
                let written = number(k, "accidental").or_else(|| number(k, "actualKey")).map(|f| (f, if self.concert { " sounding=\"yes\"" } else { "" }));
                let (fifths, how) = sounds.or(written).unwrap_or((0.0, ""));
                let _ = write!(x, "<key{how}><fifths>{fifths}</fifths></key>");
            } else if s == 0 && m == 0 {
                x += "<key><fifths>0</fifths></key>";
            }
            if s == 0 && let Some(t) = first("TimeSig") {
                let symbol = match own(t, "subtype") {
                    Some("1") => " symbol=\"common\"",
                    Some("2") => " symbol=\"cut\"",
                    _ => "",
                };
                let _ = write!(x, "<time{symbol}><beats>{}</beats><beat-type>{}</beat-type></time>", esc(own(t, "sigN").unwrap_or("4")), esc(own(t, "sigD").unwrap_or("4")));
            }
            let drums = change.is_some_and(|i| i.1.drums.is_some());
            let usual = (m == 0).then(|| staff.clef.clone());
            if let Some(c) = first("Clef").map(|c| clef_name(c).to_string()).or(usual).and_then(|c| clef(if drums { "PERC" } else { &c }, s)) {
                x += &c;
            }
            if m == 0 && staff.lines != 5 {
                let _ = write!(x, "<staff-details number=\"{}\"><staff-lines>{}</staff-lines></staff-details>", s + 1, staff.lines);
            }
        }
        if let Some((_, i)) = change
            && (m > 0 || i.transposition != Interval::UNISON)
        {
            let t = i.transposition;
            let _ = write!(x, "<transpose><diatonic>{}</diatonic><chromatic>{}</chromatic></transpose>", t.diatonic, t.chromatic);
        }
        for (s, staff) in player.staves.iter().enumerate() {
            let sign = |m: usize| self.source(staff, m, 0).1;
            let now = sign(m);
            if now != m.checked_sub(1).and_then(sign) {
                let what = now.map_or("<measure-repeat type=\"stop\"/>".into(), |n| format!("<measure-repeat type=\"start\">{n}</measure-repeat>"));
                let _ = write!(x, "<measure-style number=\"{}\">{what}</measure-style>", s + 1);
            }
        }
        if !x.is_empty() {
            let _ = writeln!(out, "<attributes>{x}</attributes>");
        }
    }

    /// Endings: the first and last measure, and for which times.
    fn endings(&self, player: &Player) -> Vec<(usize, usize, String)> {
        let mut out = Vec::new();
        for (m, n) in player.staves[0].measures.iter().enumerate().take(self.lens.len()) {
            let (mut at, mut tuplets) = (Frac::ZERO, Vec::new());
            for spanner in all(*n, "voice").take(1).flat_map(|v| v.children()) {
                if let Some(v) = child(spanner, "Volta") {
                    let far = child(spanner, "next").and_then(|n| child(n, "location")).and_then(|l| number(l, "measures")).unwrap_or(1.0).max(1.0) as usize;
                    // One that starts at the end of a measure is for the next.
                    let from = m + usize::from(at > Frac::ZERO);
                    out.push((from, from + far - 1, own(v, "endings").unwrap_or("1").replace(' ', "")));
                }
                at = sum(at, self.takes(spanner, m, &mut tuplets));
            }
        }
        out
    }

    /// Repeats, endings and double bars, on one side of a measure.
    fn barlines(&self, player: &Player, m: usize, left: bool, endings: &[(usize, usize, String)], out: &mut String) {
        let measures = &player.staves[0].measures;
        let Some(node) = measures.get(m) else { return };
        let mut x = String::new();
        // Endings that start or stop here.
        for (from, to, numbers) in endings {
            if *(if left { from } else { to }) == m {
                let _ = write!(x, "<ending number=\"{}\" type=\"{}\"/>", esc(numbers), if left { "start" } else { "stop" });
            }
        }
        if left {
            if child(*node, "startRepeat").is_some() {
                x += "<repeat direction=\"forward\"/>";
            }
        } else {
            let style = all(*node, "voice").flat_map(|v| v.children()).filter(|n| n.has_tag_name("BarLine")).find_map(|b| own(b, "subtype"));
            match style {
                Some("double") => x += "<bar-style>light-light</bar-style>",
                Some("end") => x += "<bar-style>light-heavy</bar-style>",
                None if m + 1 == measures.len() => x += "<bar-style>light-heavy</bar-style>",
                _ => {}
            }
            if let Some(times) = child(*node, "endRepeat") {
                let times = times.text().and_then(|t| t.trim().parse::<u8>().ok()).unwrap_or(2);
                let _ = write!(x, "<repeat direction=\"backward\" times=\"{times}\"/>");
            }
        }
        if !x.is_empty() {
            let _ = writeln!(out, "<barline location=\"{}\">{x}</barline>", if left { "left" } else { "right" });
        }
    }

    fn bar(&mut self, bar: Bar, m: usize, player: &Player, out: &mut String) {
        let len = self.lens[m];
        let mut now = Frac::ZERO;
        let go = |from: Frac, to: Frac, out: &mut String| {
            let units = |f: Frac| (f.to_f64() * QUARTER as f64 * 4.0).round() as i64;
            match units(to) - units(from) {
                0 => {}
                d @ 1.. => drop(writeln!(out, "<forward><duration>{d}</duration></forward>")),
                d => drop(writeln!(out, "<backup><duration>{}</duration></backup>", -d)),
            }
        };
        // Instruments are taken up before the notes for them.
        let mut asides = bar.asides;
        for n in player.staves.iter().filter_map(|s| s.measures.get(m)).flat_map(|n| n.children()) {
            if ["Marker", "Jump"].contains(&n.tag_name().name()) {
                // Those that stand at the end of a measure are about what comes after it.
                let last = n.has_tag_name("Jump") || matches!(own(n, "label"), Some("fine" | "coda" | "tocodasym" | "dacoda" | "dalsegno"));
                asides.extend(jump(n).map(|x| (if last { len } else { Frac::ZERO }, 2, x)));
            }
        }
        asides.sort_by_key(|a| (a.0, a.1));
        let early = asides.iter().filter(|a| a.0.is_zero() && a.2.contains("<instrument-change")).map(|a| &a.2[..]).collect::<String>();
        out.push_str(&early);
        for (_, list) in bar.voices {
            for n in list {
                go(now, n.at, out);
                now = sum(n.at, n.len);
                n.write(out);
            }
        }
        for (at, _, x) in asides {
            if at.is_zero() && x.contains("<instrument-change") {
                continue;
            }
            go(now, at, out);
            now = at;
            out.push_str(&x);
            out.push('\n');
        }
        go(now, len, out);
    }
}

impl Sung {
    fn write(self, out: &mut String) {
        let units = |f: Frac| (f.to_f64() * QUARTER as f64 * 4.0).round() as i64;
        // Rounded so that the end is where the next begins.
        let duration = if self.grace.is_some() { String::new() } else { format!("<duration>{}</duration>", units(self.at + self.len) - units(self.at)) };
        let mut marks = String::new();
        if !self.marks.is_empty() {
            marks += "<notations>";
            for (within, x) in &self.marks {
                marks += &if within.is_empty() { x.clone() } else { format!("<{within}>{x}</{within}>") };
            }
            marks += "</notations>";
        }
        if self.notes.is_empty() {
            let _ = writeln!(out, "<note><rest/>{duration}{}{marks}{}</note>", self.common, self.lyrics);
        }
        for (i, n) in self.notes.iter().enumerate() {
            let first = if i == 0 { format!("{marks}{}", self.lyrics) } else { String::new() };
            let _ = writeln!(out, "{n}{duration}{}{first}</note>", self.common);
        }
    }
}

/// Whether a chord is a grace, and if so one that comes after its note.
fn is_grace(n: Node) -> Option<bool> {
    n.children().filter(Node::is_element).find_map(|c| match c.tag_name().name() {
        "acciaccatura" | "appoggiatura" | "grace4" | "grace16" | "grace32" => Some(false),
        "grace8after" | "grace16after" | "grace32after" => Some(true),
        _ => None,
    })
}

fn placement<'a>(n: Node<'a, 'a>, usual: &'a str) -> &'a str {
    match own(n, "placement").or_else(|| own(n, "direction")) {
        Some("above" | "up") => "above",
        Some("below" | "down") => "below",
        _ => usual,
    }
}

fn aside(side: &str, what: &str, staff: usize, more: &str) -> String {
    format!("<direction placement=\"{side}\"><direction-type>{what}</direction-type>{more}<staff>{}</staff></direction>", staff + 1)
}

fn lines(staff: Node) -> i32 {
    let kind = child(staff, "StaffType");
    let stated = kind.and_then(|k| number(k, "lines")).map(|l| l as i32);
    let named = kind.and_then(|k| own(k, "name")).and_then(|n| n.strip_prefix("perc")).and_then(|n| n.chars().next()?.to_digit(10));
    stated.or(named.map(|n| n as i32)).unwrap_or(5).clamp(1, 5)
}

fn first_clef(staff: Node, instrument: Node, i: usize) -> String {
    let own_clef = own(staff, "defaultTransposingClef").or_else(|| own(staff, "defaultClef"));
    let number = (i + 1).to_string();
    let of = |name| all(instrument, name).find(|c| c.attribute("staff").unwrap_or("1") == number).and_then(|c| c.text());
    own_clef.or_else(|| of("transposingClef")).or_else(|| of("clef")).unwrap_or("G").trim().into()
}

fn clef_name<'a>(n: Node<'a, 'a>) -> &'a str {
    own(n, "transposingClefType").or_else(|| own(n, "concertClefType")).unwrap_or("G")
}

fn clef(name: impl AsRef<str>, staff: usize) -> Option<String> {
    let name = name.as_ref();
    let (sign, line) = match name {
        "PERC" | "PERC2" => ("percussion", 3),
        "TAB" | "TAB4" | "TAB2" | "TAB4_SERIF" | "TAB_SERIF" => ("G", 2),
        "G1" => ("G", 1),
        "F_B" | "F_C" => ("F", if name == "F_B" { 3 } else { 5 }),
        n if n.starts_with('G') => ("G", 2),
        n if n.starts_with('F') => ("F", 4),
        n if n.starts_with('C') => ("C", n[1..].chars().next().and_then(|c| c.to_digit(10)).unwrap_or(3)),
        _ => return None,
    };
    let octave = if name.contains("15mb") { -2 } else if name.contains("15ma") { 2 } else if name.contains("8vb") { -1 } else if name.contains("8va") { 1 } else { 0 };
    let octave = if octave == 0 { String::new() } else { format!("<clef-octave-change>{octave}</clef-octave-change>") };
    Some(format!("<clef number=\"{}\"><sign>{sign}</sign><line>{line}</line>{octave}</clef>", staff + 1))
}

/// What an instrument is called: in the score, for short, and in MuseScore's own list.
fn name_of(i: Node) -> (String, String, String) {
    let get = |name| child(i, name).map(plain).unwrap_or_default();
    let (long, short, usual) = (get("longName"), get("shortName"), get("trackName"));
    (if long.is_empty() { usual.clone() } else { long }, short, usual)
}

fn list(p: usize, player: &Player, out: &mut String) {
    let (name, short, _) = name_of(player.instruments[0].1.node);
    let _ = write!(out, "<score-part id=\"P{p}\"><part-name>{}</part-name>", esc(&name));
    if !short.is_empty() {
        let _ = write!(out, "<part-abbreviation>{}</part-abbreviation>", esc(&short));
    }
    let mut sounds = String::new();
    for (i, (from, kind)) in player.instruments.iter().enumerate() {
        let until = player.instruments.get(i + 1).map_or(usize::MAX, |n| n.0);
        if let Some(drums) = &kind.drums {
            // Only those that are played.
            let measures = player.staves.iter().flat_map(|s| s.measures.iter().take(until).skip(*from));
            let notes = measures.flat_map(|m| all(*m, "voice")).flat_map(|v| all(v, "Chord")).flat_map(|c| all(c, "Note"));
            let mut keys: Vec<i32> = notes.filter_map(|n| number(n, "pitch")).map(|k| (k as i32).clamp(0, 127)).collect();
            keys.sort();
            keys.dedup();
            for k in keys {
                let name = drums.get(&k).map_or("Drum", |d| &d.name);
                let _ = write!(out, "<score-instrument id=\"P{p}-I{i}-{k}\"><instrument-name>{}</instrument-name></score-instrument>", esc(name));
                let _ = write!(sounds, "<midi-instrument id=\"P{p}-I{i}-{k}\"><midi-channel>10</midi-channel><midi-unpitched>{}</midi-unpitched></midi-instrument>", k + 1);
            }
            continue;
        }
        let (long, _, usual) = name_of(kind.node);
        let _ = write!(out, "<score-instrument id=\"P{p}-I{i}\"><instrument-name>{}</instrument-name></score-instrument>", esc(if usual.is_empty() || i > 0 { &long } else { &usual }));
        let program = child(kind.node, "Channel").and_then(|c| child(c, "program")).and_then(|p| p.attribute("value")).and_then(|v| v.parse::<i32>().ok());
        if let Some(program) = program {
            let _ = write!(sounds, "<midi-instrument id=\"P{p}-I{i}\"><midi-program>{}</midi-program></midi-instrument>", program + 1);
        }
    }
    let _ = writeln!(out, "{sounds}</score-part>");
}

fn lyric(n: Node) -> String {
    let text = child(n, "text").map(plain).unwrap_or_default();
    let verse = number(n, "no").unwrap_or(0.0).clamp(0.0, 100.0) as usize + 1;
    let syllabic = own(n, "syllabic").unwrap_or("single");
    let held = child(n, "ticks").or_else(|| child(n, "ticks_f")).is_some() && ["single", "end"].contains(&syllabic);
    let line = if held { "<extend/>" } else { "" };
    format!("<lyric number=\"{verse}\"><syllabic>{}</syllabic><text>{}</text>{line}</lyric>", esc(syllabic), esc(&text))
}

/// A tempo mark: words, then maybe a note and how many there are in a minute.
fn tempo(n: Node) -> String {
    let quarters = number(n, "tempo").map(|t| (t * 6000.0).round() / 100.0);
    let sound = quarters.map(|q| format!("<sound tempo=\"{q}\"/>")).unwrap_or_default();
    if hidden(n) {
        return format!("<direction>{sound}</direction>");
    }
    // The text with each note in it as a letter of its own.
    let mut raw = String::new();
    for t in child(n, "text").into_iter().flat_map(|t| t.descendants()) {
        if t.is_text() {
            let text = t.text().unwrap_or_default();
            match t.parent().filter(|p| p.has_tag_name("sym")) {
                Some(_) => raw += note_sign(text.trim()),
                None => raw += text,
            }
        }
    }
    let is_note = |c: char| ('\u{E000}'..'\u{E00A}').contains(&c);
    let mut x = String::new();
    let (words, rest) = raw.split_at(raw.find(is_note).unwrap_or(raw.len()));
    let mut words = words.split_whitespace().collect::<Vec<_>>().join(" ").trim_end_matches([' ', '(', '[']).to_string();
    if let Some((note, speed)) = rest.split_once('=') {
        let names = ["breve", "whole", "half", "quarter", "eighth", "16th", "32nd", "64th", "128th", "256th"];
        let base = note.chars().find(|c| is_note(*c)).map_or(3, |c| c as usize - 0xE000);
        let dots = note.chars().filter(|c| *c == '\u{E00A}').count();
        let speed: String = speed.chars().filter(|c| !c.is_whitespace() && !"()[]".contains(*c)).collect();
        if speed.contains(|c: char| c.is_ascii_digit()) && !speed.contains(is_note) {
            x = format!(
                "<direction-type><metronome><beat-unit>{}</beat-unit>{}<per-minute>{}</per-minute></metronome></direction-type>",
                names[base.min(9)], "<beat-unit-dot/>".repeat(dots.min(3)), esc(&speed)
            );
        } else if words.is_empty() {
            words = "L'istesso tempo".into();
        }
    }
    let words = if words.is_empty() { String::new() } else { format!("<direction-type><words font-weight=\"bold\">{}</words></direction-type>", esc(&words)) };
    format!("<direction placement=\"above\">{words}{x}{sound}</direction>")
}

/// A letter for each note value, from the double whole note on, and one for a dot.
fn note_sign(name: &str) -> &'static str {
    const NOTES: [(&str, &str); 11] = [
        ("DoubleWhole", "\u{E000}"), ("Whole", "\u{E001}"), ("Half", "\u{E002}"), ("Quarter", "\u{E003}"), ("8th", "\u{E004}"), ("16th", "\u{E005}"),
        ("32nd", "\u{E006}"), ("64th", "\u{E007}"), ("128th", "\u{E008}"), ("256th", "\u{E009}"), ("AugmentationDot", "\u{E00A}"),
    ];
    let Some(name) = name.strip_prefix("met") else { return sign(name) };
    let name = name.strip_prefix("Note").unwrap_or(name);
    NOTES.iter().find(|n| name.starts_with(n.0)).map_or("", |n| n.1)
}

/// Segno, coda, Fine and what sends the player to them.
fn jump(n: Node) -> Option<String> {
    let said = child(n, "text").map(plain).unwrap_or_default();
    let words = |usual: &str| format!("<words>{}</words>", esc(if said.is_empty() { usual } else { &said }));
    let (what, sound) = if n.has_tag_name("Marker") {
        match own(n, "label").or_else(|| own(n, "markerType"))? {
            "segno" | "varsegno" => ("<segno/>".into(), "segno=\"segno\"".to_string()),
            "codab" | "varcoda" | "codetta" => ("<coda/>".into(), "coda=\"coda\"".into()),
            "fine" => (words("Fine"), "fine=\"yes\"".into()),
            "coda" | "tocoda" | "tocodasym" | "dacoda" => (words("To Coda"), "tocoda=\"coda\"".into()),
            _ => return None,
        }
    } else {
        let back = own(n, "jumpTo") == Some("segno");
        let end = match own(n, "playUntil") {
            Some("fine") => " al Fine",
            Some("coda" | "tocodasym" | "dacoda") => " al Coda",
            _ => "",
        };
        let usual = format!("{}{end}", if back { "D.S." } else { "D.C." });
        (words(&usual), if back { "dalsegno=\"segno\"".into() } else { "dacapo=\"yes\"".into() })
    };
    Some(format!("<direction placement=\"above\"><direction-type>{what}</direction-type><sound {sound}/></direction>"))
}

/// What MusicXML calls the head of a note.
fn head(name: &str) -> &str {
    match name {
        "cross" => "x",
        "xcircle" => "circle-x",
        "normal" => "normal",
        h if h.starts_with("triangle") => "triangle",
        h if h.starts_with("diamond") => "diamond",
        h if h.starts_with("slash") => "slash",
        _ => "other",
    }
}
