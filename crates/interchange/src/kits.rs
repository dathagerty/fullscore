//! Finds out what an unpitched part in a MusicXML file is made of. The file says for each note where
//! it is written, the shape of its head and which of the part's instruments plays it; the score
//! wants a list of all that beforehand.

use crate::read::{all, attributes, child, number, text};
use crate::read::{PartState, recognise};
use roxmltree::Node;
use score::*;
use std::collections::{BTreeMap, BTreeSet};

/// A sound as the file tells it from others: instrument, half spaces below the top line, head.
type Sound = (String, i32, Head);

/// How the notes of one unpitched part are read.
pub struct Sounds {
    /// Added to heights in the file.
    shift: i32,
    places: BTreeMap<Sound, Pitch>,
}

/// An instrument read from a file, and what to know to read its notes.
pub struct Found {
    pub instrument: Instrument,
    pub sounds: Sounds,
    pub lost: Vec<&'static str>,
}

const TOP: i32 = 38;

/// Head shapes, where `None` is one that can't be shown.
pub fn head(n: Node) -> Option<Head> {
    Some(match text(n, "notehead").as_deref() {
        None | Some("normal") => Head::Normal,
        Some("x" | "cross") => Head::X,
        Some("circle-x") => Head::CircleX,
        Some("diamond") => Head::Diamond,
        Some("triangle" | "inverted triangle") => Head::Triangle,
        Some("slash") => Head::Slash,
        _ => return None,
    })
}

fn sound(n: Node, clefs: &BTreeMap<usize, Clef>) -> Option<Sound> {
    let (what, step, octave) = match (child(n, "unpitched"), child(n, "pitch")) {
        (Some(u), _) => (u, "display-step", "display-octave"),
        (_, Some(p)) => (p, "step", "octave"),
        _ => return None,
    };
    let staff = number(n, "staff").map_or(1, |s| s as usize);
    let top = clefs.get(&staff).map_or(TOP, |c| c.top_line());
    let step = text(what, step).and_then(|s| s.chars().next()).and_then(Step::from_letter);
    let place = match (step, number(what, octave)) {
        (Some(s), Some(o)) => top - Pitch::new(s, 0, o.clamp(-1.0, 10.0) as i8).diatonic(),
        // Not said: the middle.
        _ => 4,
    };
    let id = child(n, "instrument").and_then(|i| i.attribute("id")).unwrap_or_default();
    Some((id.into(), place, head(n).unwrap_or_default()))
}

fn is_unpitched(n: Node) -> bool {
    child(n, "unpitched").is_some()
}

/// Whether anything in a part is written without pitch.
pub fn any_unpitched(measures: &[Node]) -> bool {
    measures.iter().flat_map(|m| m.children()).any(is_unpitched)
}

impl Sounds {
    /// The place in the score of a note in the file, and whether it is just as the file has it.
    pub fn read(&self, n: Node, clefs: &BTreeMap<usize, Clef>, instrument: &Instrument) -> Option<(Pitch, bool)> {
        let s = sound(n, clefs)?;
        match self.places.get(&s) {
            Some(p) if is_unpitched(n) => Some((*p, true)),
            _ => instrument.nearest_drum(TOP - s.1 - self.shift, None).map(|d| (d.at, false)),
        }
    }
}

/// Measures a player spends on drums or on a tuned instrument, up to the next.
#[derive(Clone, PartialEq, Debug)]
pub struct Stretch {
    pub from: usize,
    pub kit: bool,
    /// What the instrument is called where it is taken up, if the file says.
    pub name: Option<String>,
}

/// The sound a player changes to, if a node says that, and the words with it.
fn taken_up<'a>(n: Node<'a, 'a>) -> Option<(&'a str, String)> {
    let sound = if n.has_tag_name("sound") { n } else { child(n, "sound")? };
    let id = child(sound, "instrument-change")?.attribute("id")?;
    let words = all(n, "direction-type").filter_map(|d| text(d, "words")).collect::<Vec<_>>().join(" ");
    Some((id, words.trim().into()))
}

/// Where a player goes from drums to a tuned instrument, back, or from some drums to others.
pub fn stretches(entry: Option<Node>, measures: &[Node]) -> Vec<Stretch> {
    let id = |n: Node| child(n, "instrument").and_then(|i| i.attribute("id")).unwrap_or_default().to_string();
    let notes = || measures.iter().flat_map(|m| m.children()).filter(|n| child(*n, "cue").is_none());
    let tuned: BTreeSet<String> = notes().filter(|n| child(*n, "pitch").is_some()).map(id).collect();
    let any = notes().any(is_unpitched);
    let drums: Vec<&str> = entry
        .into_iter()
        .flat_map(|e| all(e, "midi-instrument"))
        .filter(|i| child(*i, "midi-unpitched").is_some())
        .filter_map(|i| i.attribute("id"))
        .collect();

    let mut st = PartState::default();
    let mut out: Vec<Stretch> = Vec::new();
    let mut was = None;
    for (m, node) in measures.iter().enumerate() {
        // The clef as the first note comes, and an instrument taken up before it.
        let (mut lined, mut taken) = (None, None);
        let (mut unpitched, mut pitched, mut own) = (0, 0, false);
        for n in node.children() {
            match n.tag_name().name() {
                "attributes" => attributes(n, &mut st),
                "direction" | "sound" if lined.is_none() => taken = taken.or_else(|| taken_up(n)),
                "note" if child(n, "cue").is_none() => {
                    lined = lined.or_else(|| Some(st.clefs.values().any(|c| *c == Clef::Percussion)));
                    if is_unpitched(n) {
                        unpitched += 1;
                        own |= !tuned.contains(&id(n));
                    } else if child(n, "pitch").is_some() {
                        pitched += 1;
                    }
                }
                _ => {}
            }
        }
        let lined = lined.unwrap_or_else(|| st.clefs.values().any(|c| *c == Clef::Percussion));
        let kit = if unpitched > 0 && unpitched >= pitched {
            // Without a sign that they are for another instrument, they are odd notes of this one.
            Some(lined || own)
        } else if pitched > 0 {
            // Some files write drums as if they had pitch.
            Some(lined && (any || drums.len() > 1))
        } else if let Some((id, _)) = &taken {
            Some(drums.contains(id))
        } else {
            (was != Some(lined)).then_some(lined)
        };
        was = Some(lined);
        let name = taken.map(|t| t.1).filter(|t| !t.is_empty());
        let Some(kit) = kit else { continue };
        match out.last() {
            None => out.push(Stretch { from: 0, kit, name: None }),
            Some(o) if o.kit != kit || kit && name.is_some() && name != o.name => out.push(Stretch { from: m, kit, name }),
            _ => {}
        }
    }
    out
}

/// Reads those measures of a part as an unpitched instrument, if they are for one.
pub fn find(entry: Option<Node>, name: &str, short: Option<String>, measures: &[Node], mine: &[bool], staves: usize) -> Option<Found> {
    let mut lost = Vec::new();
    let mut st = PartState::default();
    let (mut lines, mut lines_now) = (5, 5);
    let mut unpitched_clef = false;
    let (mut pitched, mut seen): (usize, Vec<Sound>) = (0, Vec::new());
    let (mut known, mut heights, mut count) = (BTreeSet::new(), Vec::new(), 0);
    for (n, mine) in measures.iter().zip(mine).flat_map(|(m, mine)| m.children().map(|n| (n, *mine))) {
        if n.has_tag_name("attributes") {
            attributes(n, &mut st);
            if let Some(l) = all(n, "staff-details").find_map(|d| number(d, "staff-lines")) {
                lines_now = l as i32;
            }
            continue;
        } else if !mine {
            continue;
        }
        lines = lines_now;
        unpitched_clef |= st.clefs.values().any(|c| *c == Clef::Percussion);
        if is_unpitched(n) && child(n, "cue").is_none() {
            let s = sound(n, &st.clefs)?;
            count += 1;
            heights.push(s.1);
            if known.insert(s.clone()) {
                seen.push(s);
            }
        } else if child(n, "pitch").is_some() {
            pitched += 1;
        }
    }
    let catalog = recognise(name, None, Interval::UNISON, true);
    let silent = count == 0 && pitched == 0 && (catalog.exact || unpitched_clef);
    if !silent && (count == 0 || count < pitched) {
        return None;
    }
    if ![1, 5].contains(&lines) {
        lost.push("percussion staves of other than one or five lines, shown with five");
    }
    // A single line is the lowest of five in the file, or in some the middle one; here it is that.
    let low = heights.iter().filter(|h| (**h - 8).abs() <= (**h - 4).abs()).count();
    let one = lines == 1;
    let shift = if one && low * 2 >= heights.len() { -4 } else { 0 };

    let usual = instrument(&catalog.id).filter(|_| catalog.exact);
    let usual = usual.or_else(|| instrument("percussion").filter(|_| silent && !one));
    let mut kit: Vec<Drum> = usual.iter().flat_map(|i| i.kit.clone()).collect();
    let mut used = vec![false; kit.len()];
    let names: BTreeMap<&str, String> = entry
        .into_iter()
        .flat_map(|e| all(e, "score-instrument"))
        .filter_map(|i| Some((i.attribute("id")?, text(i, "instrument-name")?)))
        .collect();
    let keys: BTreeMap<&str, u8> = entry
        .into_iter()
        .flat_map(|e| all(e, "midi-instrument"))
        .filter_map(|i| Some((i.attribute("id")?, (number(i, "midi-unpitched")? as i64 - 1).clamp(0, 127) as u8)))
        .collect();
    let only = (keys.len() == 1).then(|| keys.values().next().copied()).flatten();

    // Which of the kit each sound in the file is.
    let mut which: Vec<usize> = Vec::new();
    for (id, height, head) in &seen {
        let at = Pitch::from_diatonic((TOP - height - shift).clamp(0, 69), 0);
        let given = names.get(&id[..]).filter(|_| names.len() > 1).cloned();
        let key = keys.get(&id[..]).copied().or(only).or_else(|| key_of(given.as_deref()?));
        let key = key.or_else(|| kit.first().map(|d| d.key)).unwrap_or_else(|| {
            lost.push("percussion sounds the file doesn't name, played as a snare drum");
            38
        });
        let free = |i: &usize| !used[*i] && kit[*i].key == key;
        let same = |i: &usize| free(i) && kit[*i].at.diatonic() == at.diatonic() && kit[*i].head == *head;
        let i = (0..kit.len()).find(same).or_else(|| (0..kit.len()).find(free)).unwrap_or_else(|| {
            let mut name = names.get(&id[..]).cloned().unwrap_or_else(|| name.into());
            let twins = kit.iter().filter(|d| d.name == name || d.name.starts_with(&format!("{name} "))).count();
            if twins > 0 {
                name = format!("{name} {}", twins + 1);
            }
            kit.push(Drum { name, at, head: *head, key });
            used.push(false);
            kit.len() - 1
        });
        used[i] = true;
        let d = &mut kit[i];
        d.head = *head;
        if let Some(name) = given {
            d.name = name;
        }
        if d.at.diatonic() != at.diatonic() {
            d.at = at;
        }
        which.push(i);
    }

    // Tell apart those in one place. What the file doesn't use stays only if nothing is in its way.
    let mut taken: Vec<Pitch> = Vec::new();
    let mut now: Vec<Option<Pitch>> = vec![None; kit.len()];
    for i in (0..kit.len()).filter(|i| used[*i]) {
        let p = kit[i].at;
        let free = [p.alter, 0, 1, -1, 2, -2].map(|alter| Pitch { alter, ..p }).into_iter().find(|p| !taken.contains(p));
        now[i] = Some(match free.filter(|_| taken.len() < MOST_DRUMS) {
            Some(p) => {
                taken.push(p);
                p
            }
            None => {
                lost.push("percussion sounds, as too many are written alike");
                Pitch { alter: 0, ..p }
            }
        });
    }
    let same_staff = usual.as_ref().is_some_and(|i| (i.lines == 1) == one);
    for i in (0..kit.len()).filter(|i| !used[*i]) {
        if same_staff && !taken.contains(&kit[i].at) && taken.len() < MOST_DRUMS {
            taken.push(kit[i].at);
            now[i] = Some(kit[i].at);
        }
    }
    let places = seen.into_iter().zip(&which).filter_map(|(s, i)| Some((s, now[*i]?))).collect();
    let mut there = BTreeSet::new();
    let kit: Vec<Drum> = kit
        .into_iter()
        .zip(now)
        .filter_map(|(d, at)| Some(Drum { at: at?, ..d }))
        .filter(|d| there.insert((d.at.diatonic(), d.at.alter)))
        .collect();
    if kit.is_empty() {
        return None;
    }
    let hats = kit.iter().any(|d| [42, 44, 46].contains(&d.key));
    let program = usual.as_ref().map_or(if hats { 0 } else { ORCHESTRAL }, |i| i.program);
    let instrument = Instrument {
        id: usual.as_ref().map_or_else(|| "other".into(), |i| i.id.clone()),
        short: short.or(usual.map(|i| i.short)).unwrap_or_else(|| name.chars().take(6).collect()),
        name: name.into(),
        family: Family::Percussion,
        clefs: vec![Clef::Percussion; staves],
        transposition: Interval::UNISON,
        program,
        kit,
        lines: if one { 1 } else { 5 },
    };
    Some(Found { instrument, sounds: Sounds { shift, places }, lost })
}

/// The General MIDI key for a sound known by the name of one in the catalog.
fn key_of(name: &str) -> Option<u8> {
    let name = name.to_lowercase();
    let drums = catalog().flat_map(|i| i.kit).filter(|d| name.contains(&d.name.to_lowercase()));
    drums.max_by_key(|d| d.name.len()).map(|d| d.key)
}
