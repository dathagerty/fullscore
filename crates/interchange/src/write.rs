use crate::chords;
use crate::cues;
use score::*;
use std::collections::HashMap;
use std::fmt::Write as _;

struct Xml {
    out: String,
    depth: usize,
}

impl Xml {
    fn line(&mut self, s: &str) {
        let _ = writeln!(self.out, "{:1$}{s}", "", self.depth * 2);
    }
    fn open(&mut self, tag: &str) {
        self.line(&format!("<{tag}>"));
        self.depth += 1;
    }
    fn close(&mut self, tag: &str) {
        self.depth -= 1;
        self.line(&format!("</{tag}>"));
    }
    fn text(&mut self, tag: &str, text: impl ToString) {
        let name = tag.split(' ').next().unwrap_or(tag);
        self.line(&format!("<{tag}>{}</{name}>", escape(&text.to_string())));
    }
}

fn escape(s: &str) -> String {
    s.chars().filter(|c| *c >= ' ' || *c == '\n').fold(String::new(), |mut o, c| {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            c => o.push(c),
        }
        o
    })
}

fn lcm(a: i64, b: i64) -> i64 {
    let gcd = |mut a: i64, mut b: i64| {
        while b != 0 {
            (a, b) = (b, a % b);
        }
        a
    };
    a / gcd(a, b) * b
}

/// Writes the score as uncompressed MusicXML 4.0, with parts at written pitch.
pub fn to_musicxml(s: &Score) -> String {
    // What is repeated by a sign has to be there as well.
    let s = &*s.written_out();
    let mut x = Xml { out: String::new(), depth: 0 };
    x.line(r#"<?xml version="1.0" encoding="UTF-8"?>"#);
    x.line(r#"<!DOCTYPE score-partwise PUBLIC "-//Recordare//DTD MusicXML 4.0 Partwise//EN" "http://www.musicxml.org/dtds/partwise.dtd">"#);
    x.open(r#"score-partwise version="4.0""#);
    x.open("work");
    x.text("work-title", &s.header.title);
    x.close("work");
    x.open("identification");
    if !s.header.composer.is_empty() {
        x.text(r#"creator type="composer""#, &s.header.composer);
    }
    x.open("encoding");
    x.text("software", "fullscore");
    x.line("<supports element=\"beam\" type=\"yes\"/>");
    x.close("encoding");
    x.close("identification");
    if !s.header.subtitle.is_empty() {
        x.open("credit page=\"1\"");
        x.text("credit-type", "subtitle");
        x.text("credit-words", &s.header.subtitle);
        x.close("credit");
    }
    part_list(s, &mut x);

    // Divisions fine enough for every length used, as whole numbers.
    let lengths = s.parts.iter().flat_map(|p| &p.staves).flat_map(|s| &s.measures).flat_map(|m| m.voices.iter().flatten());
    let half = |e: &Event| if e.alternate.is_empty() { 1 } else { 2 };
    let events = lengths.map(|e| e.dur.len().den() * half(e));
    let lines = lines(s);
    let marks = s.parts.iter().flat_map(|p| &p.staves).flat_map(|s| &s.measures).flat_map(|m| &m.directions).map(|d| d.at.den());
    let ends = lines.iter().map(|h| h.to.1.den());
    let clefs = s.parts.iter().flat_map(|p| &p.staves).flat_map(|s| &s.measures).flat_map(|m| &m.clefs).map(|c| c.at.den());
    // Marks off a very fine grid are nudged onto it.
    let grid = |a, b| Some(lcm(a, b)).filter(|n| *n <= 1 << 24).unwrap_or(a);
    let whole = events.chain(s.measures.iter().map(|m| m.len().den())).fold(4, lcm);
    let tempos = s.measures.iter().flat_map(|m| &m.tempos).map(|t| t.at.den());
    let over = (0..s.measures.len()).flat_map(|m| s.paces_ending_in(m)).map(Frac::den);
    let whole = marks.chain(ends).chain(clefs).chain(tempos).chain(over).fold(whole, grid);
    for (i, p) in s.parts.iter().enumerate() {
        x.open(&format!("part id=\"P{}\"", i + 1));
        let leaps = s.leaps(i);
        for m in 0..s.measures.len() {
            measure(s, i, p, m, whole, &lines, &leaps, &mut x);
        }
        x.close("part");
    }
    x.close("score-partwise");
    x.out
}

/// A hairpin, octave line or pedal.
struct Hair {
    staff: StaffId,
    from: (usize, Frac),
    to: (usize, Frac),
    kind: DirectionKind,
    above: bool,
}

fn lines(s: &Score) -> Vec<Hair> {
    let mut out = Vec::new();
    for staff in s.staff_ids() {
        for m in 0..s.measures.len() {
            for d in &s.staff_measure(staff, m).directions {
                if let Some(len) = d.kind.len() {
                    out.push(Hair { staff, from: (m, d.at), to: s.later((m, d.at), len), kind: d.kind.clone(), above: d.above });
                }
            }
        }
    }
    out
}

/// What is printed by a staff's marks in one measure: when, and the element that says it, in
/// order, with the ends of lines before the starts of others.
/// Chord symbols have elements of their own, and here no placement.
fn staff_marks(s: &Score, id: StaffId, m: usize, lines: &[Hair]) -> Vec<(Frac, &'static str, String)> {
    let number = id.staff + 1;
    let mut out = Vec::new();
    let place = |above| if above { "above" } else { "below" };
    // Two hairpins at once need numbers to tell them apart, of which there are six.
    let wedge = |above| if above { number + 3 } else { number };
    for h in lines.iter().filter(|h| h.staff == id && h.to.0 == m) {
        out.push(match h.kind {
            DirectionKind::Octave { octaves, .. } => (h.to.1, side(octaves), format!("<octave-shift type=\"stop\" size=\"{}\" number=\"{number}\"/>", size(octaves))),
            DirectionKind::Pedal { .. } => (h.to.1, "below", "<pedal type=\"stop\" line=\"yes\" sign=\"yes\"/>".into()),
            DirectionKind::Hairpin { words: Some(_), .. } => (h.to.1, place(h.above), format!("<dashes type=\"stop\" number=\"{}\"/>", wedge(h.above))),
            _ => (h.to.1, place(h.above), format!("<wedge type=\"stop\" number=\"{}\"/>", wedge(h.above))),
        });
    }
    for h in lines.iter().filter(|h| h.staff == id && h.from.0 == m) {
        out.push(match h.kind {
            // Which way the notes are moved from where they sound.
            DirectionKind::Octave { octaves, .. } => {
                let way = if octaves > 0 { "down" } else { "up" };
                (h.from.1, side(octaves), format!("<octave-shift type=\"{way}\" size=\"{}\" number=\"{number}\"/>", size(octaves)))
            }
            DirectionKind::Pedal { .. } => (h.from.1, "below", "<pedal type=\"start\" line=\"yes\" sign=\"yes\"/>".into()),
            DirectionKind::Hairpin { words: Some(ref w), .. } => {
                let dashes = format!("<dashes type=\"start\" number=\"{}\"/>", wedge(h.above));
                (h.from.1, place(h.above), format!("<words font-style=\"italic\">{}</words></direction-type><direction-type>{dashes}", escape(w)))
            }
            DirectionKind::Hairpin { shape: Hairpin::Crescendo, .. } => (h.from.1, place(h.above), format!("<wedge type=\"crescendo\" number=\"{}\"/>", wedge(h.above))),
            _ => (h.from.1, place(h.above), format!("<wedge type=\"diminuendo\" number=\"{}\"/>", wedge(h.above))),
        });
    }
    for d in &s.staff_measure(id, m).directions {
        match &d.kind {
            DirectionKind::Technique(t) => out.push((d.at, "above", format!("<words>{}</words>", escape(t)))),
            DirectionKind::Dynamic(k) => out.push((d.at, place(d.above), format!("<dynamics><{}/></dynamics>", k.name()))),
            DirectionKind::Expression(t) => {
                out.push((d.at, place(d.above), format!("<words font-style=\"italic\">{}</words>", escape(t))));
            }
            DirectionKind::Chord(h) => out.push((d.at, "", harmony(&h.transpose(s.written_key(id.part, m, false).1)))),
            DirectionKind::Hairpin { .. } | DirectionKind::Octave { .. } | DirectionKind::Pedal { .. } => {}
        }
    }
    out.sort_by_key(|d| d.0);
    out
}

/// Where an octave line stands, and how it is measured in steps.
fn side(octaves: i8) -> &'static str {
    if octaves > 0 { "above" } else { "below" }
}

fn size(octaves: i8) -> i8 {
    octaves.abs() * 7 + 1
}

/// What is inside a `harmony` element.
fn harmony(h: &Harmony) -> String {
    let tone = |t: Tone, what: &str| {
        let alter = if t.alter == 0 { String::new() } else { format!("<{what}-alter>{}</{what}-alter>", t.alter) };
        format!("<{what}><{what}-step>{}</{what}-step>{alter}</{what}>", t.step.letter())
    };
    let bass = h.bass.map_or(String::new(), |b| tone(b, "bass"));
    format!("{}<kind text=\"{}\">{}</kind>{bass}", tone(h.root, "root"), escape(&h.kind), chords::name(&h.kind))
}

/// The id of a sound: that of an instrument among those of its part, or one of its kit.
fn sound(part: usize, which: usize, n: usize) -> String {
    if which == 0 { format!("P{}-I{}", part + 1, n + 1) } else { format!("P{}-{}-I{}", part + 1, which + 1, n + 1) }
}

fn part_list(s: &Score, x: &mut Xml) {
    x.open("part-list");
    let family = |i: usize| s.parts.get(i).map(|p| p.instrument.family);
    let mut group = 0;
    for (i, p) in s.parts.iter().enumerate() {
        let f = family(i);
        let (before, after) = (i > 0 && family(i - 1) == f, family(i + 1) == f);
        if !before && after {
            group += 1;
            x.open(&format!("part-group type=\"start\" number=\"{group}\""));
            x.text("group-symbol", "bracket");
            x.text("group-barline", "yes");
            x.close("part-group");
        }
        let ins = &p.instrument;
        let all = p.instruments();
        x.open(&format!("score-part id=\"P{}\"", i + 1));
        x.text("part-name", &ins.name);
        x.text("part-abbreviation", &ins.short);
        for (which, ins) in all.iter().enumerate() {
            for (n, d) in ins.kit.iter().enumerate() {
                x.open(&format!("score-instrument id=\"{}\"", sound(i, which, n)));
                x.text("instrument-name", &d.name);
                x.close("score-instrument");
            }
            if !ins.is_kit() {
                x.open(&format!("score-instrument id=\"{}\"", sound(i, which, 0)));
                x.text("instrument-name", &ins.name);
                x.close("score-instrument");
            }
        }
        for (which, ins) in all.iter().enumerate() {
            for (n, d) in ins.kit.iter().enumerate() {
                x.open(&format!("midi-instrument id=\"{}\"", sound(i, which, n)));
                x.text("midi-channel", 10);
                x.text("midi-program", ins.program as u32 + 1);
                x.text("midi-unpitched", d.key as u32 + 1);
                x.close("midi-instrument");
            }
            if !ins.is_kit() {
                x.open(&format!("midi-instrument id=\"{}\"", sound(i, which, 0)));
                x.text("midi-program", ins.program as u32 + 1);
                x.close("midi-instrument");
            }
        }
        x.close("score-part");
        if before && !after {
            x.line(&format!("<part-group type=\"stop\" number=\"{group}\"/>"));
        }
    }
    x.close("part-list");
}

fn clef(c: Clef, staff: Option<usize>, x: &mut Xml) {
    let (sign, line, octave) = match c {
        Clef::Treble => ("G", 2, 0),
        Clef::Treble8vb => ("G", 2, -1),
        Clef::Alto => ("C", 3, 0),
        Clef::Tenor => ("C", 4, 0),
        Clef::Bass => ("F", 4, 0),
        Clef::Percussion => ("percussion", 0, 0),
    };
    x.open(&staff.map_or("clef".into(), |n| format!("clef number=\"{}\"", n + 1)));
    x.text("sign", sign);
    if line > 0 {
        x.text("line", line);
    }
    if octave != 0 {
        x.text("clef-octave-change", octave);
    }
    x.close("clef");
}

#[allow(clippy::too_many_arguments)]
fn measure(s: &Score, part: usize, p: &Part, m: usize, whole: i64, lines: &[Hair], leaps: &[(Loc, Loc)], x: &mut Xml) {
    let info = &s.measures[m];
    let units = |f: Frac| f.num() * whole / f.den();
    let implicit = if info.actual.is_some() { " implicit=\"yes\"" } else { "" };
    // Those that aren't counted still need a number of their own.
    let number = if m == 0 || s.is_counted(m) { s.measure_number(m).to_string() } else { format!("X{}", m + 1) };
    x.open(&format!("measure number=\"{number}\"{implicit}"));
    match m.checked_sub(1).and_then(|m| s.measures[m].turn) {
        Some(Turn::Line) => x.line("<print new-system=\"yes\"/>"),
        Some(Turn::Page) => x.line("<print new-page=\"yes\"/>"),
        None => {}
    }
    let ending = info.ending.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(", ");
    let bracket = s.ending_at(m);
    let begins = !info.ending.is_empty() && bracket.start == m;
    if info.repeat_start || begins {
        x.open("barline location=\"left\"");
        if info.repeat_start {
            x.text("bar-style", "heavy-light");
        }
        if begins {
            x.line(&format!("<ending number=\"{ending}\" type=\"start\"/>"));
        }
        if info.repeat_start {
            x.line("<repeat direction=\"forward\"/>");
        }
        x.close("barline");
    }

    let prev = m.checked_sub(1).map(|i| &s.measures[i]);
    let (_, to_written) = s.written_key(part, m, false);
    let ins = p.at(m);
    let change = p.change_at(m).filter(|_| m > 0);
    let before = m.checked_sub(1).filter(|_| change.is_some()).map(|i| p.at(i));
    // Percussion has none to show, but may be all there is to say it.
    let fifths = |m: usize| if p.at(m).is_kit() { s.measures[m].key.fifths } else { s.written_key(part, m, false).0.fifths };
    let new_key = prev.is_none_or(|p| p.key != info.key) || before.is_some() && fifths(m - 1) != fifths(m);
    let new_time = prev.is_none_or(|p| p.time != info.time);
    let ids: Vec<StaffId> = (0..p.staves.len()).map(|staff| StaffId { part, staff }).collect();
    let several = ids.len() > 1;
    let clefs: Vec<(usize, Clef)> = ids
        .iter()
        .map(|id| (id.staff, s.clef_at(*id, m)))
        .filter(|(i, c)| m == 0 || s.clef_on(ids[*i], m - 1, s.measures[m - 1].len()) != *c)
        .collect();
    let new_lines = before.map_or(5, |b| b.lines) != ins.lines;
    let new_transposition = before.map_or(Interval::UNISON, |b| b.transposition) != ins.transposition;
    let (new_lines, new_transposition) = if m == 0 || change.is_some() { (new_lines, new_transposition) } else { (false, false) };
    // Staves for when the part is divided come and go.
    let turned = |id: &&StaffId| s.is_extra(**id) && if m == 0 { !s.is_there(**id, 0) } else { s.is_there(**id, m) != s.is_there(**id, m - 1) };
    let turned: Vec<StaffId> = ids.iter().filter(turned).copied().collect();
    let repeats = |id: &StaffId, m: usize| s.staff_measure(*id, m).repeats;
    let signs: Vec<StaffId> = ids.iter().filter(|id| repeats(id, m) != m.checked_sub(1).and_then(|b| repeats(id, b))).copied().collect();
    if new_key || new_time || new_lines || new_transposition || !clefs.is_empty() || !turned.is_empty() || !signs.is_empty() {
        x.open("attributes");
        if m == 0 {
            x.text("divisions", whole / 4);
        }
        if new_key {
            x.open("key");
            x.text("fifths", fifths(m));
            x.close("key");
        }
        if new_time {
            let cut = info.time.unit == 2;
            x.open(if info.time.look != TimeLook::Symbol { "time" } else if cut { "time symbol=\"cut\"" } else { "time symbol=\"common\"" });
            match info.time.look {
                TimeLook::Sum => x.text("beats", info.time.groups),
                _ => x.text("beats", info.time.beats),
            }
            x.text("beat-type", info.time.unit);
            x.close("time");
        }
        if m == 0 && several {
            x.text("staves", p.staves.len());
        }
        for (i, c) in clefs {
            clef(c, several.then_some(i), x);
        }
        for id in ids.iter().filter(|id| new_lines || turned.contains(id)) {
            let number = if several { format!(" number=\"{}\"", id.staff + 1) } else { String::new() };
            let shown = if turned.contains(id) { format!(" print-object=\"{}\"", if s.is_there(*id, m) { "yes" } else { "no" }) } else { String::new() };
            if new_lines {
                x.open(&format!("staff-details{number}{shown}"));
                x.text("staff-lines", ins.lines);
                x.close("staff-details");
            } else {
                x.line(&format!("<staff-details{number}{shown}/>"));
            }
        }
        let t = ins.transposition;
        if new_transposition {
            // Whole octaves are stated separately from the rest.
            let octaves = t.chromatic / 12;
            x.open("transpose");
            x.text("diatonic", t.diatonic - octaves * 7);
            x.text("chromatic", t.chromatic - octaves * 12);
            if octaves != 0 {
                x.text("octave-change", octaves);
            }
            x.close("transpose");
        }
        for id in &signs {
            let number = if several { format!(" number=\"{}\"", id.staff + 1) } else { String::new() };
            x.open(&format!("measure-style{number}"));
            x.line(&match repeats(id, m) {
                Some(n) => format!("<measure-repeat type=\"start\">{n}</measure-repeat>"),
                None => "<measure-repeat type=\"stop\"/>".into(),
            });
            x.close("measure-style");
        }
        x.close("attributes");
    }
    if part == 0 {
        directions(s, m, units, x);
    }
    if let Some(i) = change {
        let which = p.instruments().iter().position(|o| *o == i).unwrap_or(0);
        x.open("direction placement=\"above\"");
        x.line(&format!("<direction-type><words>{}</words></direction-type>", escape(&i.name)));
        x.open("sound");
        x.line(&format!("<instrument-change id=\"{}\"/>", sound(part, which, 0)));
        x.close("sound");
        x.close("direction");
    }

    let mut first = true;
    for id in ids.iter().filter(|id| s.is_there(**id, m)) {
        let beams = beams(s, *id, m);
        for v in 0..VOICES {
            let events = s.voice(*id, m, v);
            if events.is_empty() && v > 0 {
                continue;
            }
            if !first {
                x.open("backup");
                x.text("duration", units(info.len()));
                x.close("backup");
            }
            first = false;
            let voice = id.staff * VOICES + v + 1;
            let staff = several.then_some(id.staff + 1);
            // Marks go with the first voice, each before the note it falls on or in.
            let mut marks = if v == 0 { staff_marks(s, *id, m, lines) } else { vec![] }.into_iter().peekable();
            let mut mark_until = |from: Frac, to: Frac, x: &mut Xml| {
                while let Some((at, placement, what)) = marks.next_if(|k| k.0 < to || to == from) {
                    let chord = placement.is_empty();
                    if chord {
                        x.open("harmony");
                        x.line(&what);
                    } else {
                        x.open(&format!("direction placement=\"{placement}\""));
                        x.line(&format!("<direction-type>{what}</direction-type>"));
                    }
                    if at != from {
                        x.text("offset", units(at) - units(from));
                    }
                    staff.iter().for_each(|n| x.text("staff", n));
                    x.close(if chord { "harmony" } else { "direction" });
                }
            };
            if events.is_empty() {
                mark_until(Frac::ZERO, info.len(), x);
                x.open("note");
                x.line("<rest measure=\"yes\"/>");
                x.text("duration", units(info.len()));
                x.text("voice", voice);
                staff.iter().for_each(|n| x.text("staff", n));
                if let Some(f) = s.staff_measure(*id, m).pause() {
                    x.open("notations");
                    fermatas(&[f], x);
                    x.close("notations");
                }
                x.close("note");
            }
            let groups = tuplet_groups(events);
            let mut clefs = if v == 0 { s.clef_changes(*id, m) } else { vec![] };
            let change = |c: ClefChange, x: &mut Xml| {
                x.open("attributes");
                clef(c.clef, several.then_some(id.staff), x);
                x.close("attributes");
            };
            for (i, e) in events.iter().enumerate() {
                let loc = Loc { staff: *id, measure: m, voice: v, at: events[..i].iter().map(|e| e.dur.len()).sum() };
                let edge = Edge {
                    beams: beams.get(&(v, i)).cloned().unwrap_or_default(),
                    start: groups.iter().any(|(r, _)| r.start == i),
                    stop: groups.iter().any(|(r, _)| r.end == i + 1),
                    leaps: leaps.iter().enumerate().flat_map(|(n, l)| {
                        let number = LEAPS + n % 4;
                        [(l.1 == loc).then_some((number, false, None)), (l.0 == loc).then(|| (number, true, s.slur_shape(SlurId::Leap(l.0, l.1)).way))]
                    }).flatten().collect(),
                };
                clefs.extract_if(.., |c| c.at == loc.at).for_each(|c| change(c, x));
                mark_until(loc.at, loc.at + e.dur.len(), x);
                event(s, e, loc, to_written, units(e.dur.len()), voice, staff, edge, x);
            }
            mark_until(info.len(), info.len(), x);
            // Clefs that come while a note lasts: back to that moment, and on again.
            for c in clefs {
                for (way, then) in [("backup", Some(c)), ("forward", None)] {
                    x.open(way);
                    x.text("duration", units(info.len()) - units(c.at));
                    x.close(way);
                    then.into_iter().for_each(|c| change(c, x));
                }
            }
        }
        if let Some(c) = s.cue_in(*id, m) {
            x.open("backup");
            x.text("duration", units(info.len()));
            x.close("backup");
            cue(s, *id, m, c, &units, several.then_some(id.staff + 1), x);
        }
    }
    if part == 0 {
        jumps(info, x);
    }
    let ends = !info.ending.is_empty() && bracket.end == m + 1;
    if info.barline != Barline::Single || info.repeat_end.is_some() || info.fermata.is_some() || ends {
        x.open("barline location=\"right\"");
        match info.barline {
            Barline::Final => x.text("bar-style", "light-heavy"),
            _ if info.repeat_end.is_some() => x.text("bar-style", "light-heavy"),
            Barline::Double => x.text("bar-style", "light-light"),
            Barline::Single => {}
        }
        fermatas(info.fermata.as_slice(), x);
        if ends {
            let kind = if s.ending_closes(m) { "stop" } else { "discontinue" };
            x.line(&format!("<ending number=\"{ending}\" type=\"{kind}\"/>"));
        }
        if let Some(n) = info.repeat_end {
            let times = if n == 2 { String::new() } else { format!(" times=\"{n}\"") };
            x.line(&format!("<repeat direction=\"backward\"{times}/>"));
        }
        x.close("barline");
    }
    x.close("measure");
}

fn sign(what: &str, sound: &str, x: &mut Xml) {
    x.open("direction placement=\"above\"");
    x.line(&format!("<direction-type>{what}</direction-type>"));
    x.line(&format!("<sound {sound}/>"));
    x.close("direction");
}

/// What is said at the end of a measure about where to go next.
fn jumps(info: &MeasureInfo, x: &mut Xml) {
    if info.to_coda {
        sign("<words>To Coda</words>", "tocoda=\"coda\"", x);
    }
    if info.fine {
        sign("<words>Fine</words>", "fine=\"yes\"", x);
    }
    if let Some(j) = info.jump {
        let sound = if j.to == Target::Start { "dacapo=\"yes\"" } else { "dalsegno=\"segno\"" };
        sign(&format!("<words>{}</words>", j.name()), sound, x);
    }
}

fn directions(s: &Score, m: usize, units: impl Fn(Frac) -> i64, x: &mut Xml) {
    let info = &s.measures[m];
    if info.segno {
        sign("<segno/>", "segno=\"segno\"", x);
    }
    if info.coda {
        sign("<coda/>", "coda=\"coda\"", x);
    }
    if let Some(r) = &info.rehearsal {
        x.open("direction placement=\"above\"");
        x.open("direction-type");
        x.text("rehearsal", r);
        x.close("direction-type");
        x.close("direction");
    }
    for t in info.paces() {
        let offset = |x: &mut Xml| if !t.at.is_zero() { x.text("offset", units(t.at)) };
        x.open("direction placement=\"above\"");
        match &t.kind {
            Pace::Mark(t) => {
                if !t.text.is_empty() {
                    x.open("direction-type");
                    x.text("words", &t.text);
                    x.close("direction-type");
                }
                x.open("direction-type");
                x.open("metronome");
                x.text("beat-unit", "quarter");
                x.text("per-minute", t.quarters);
                x.close("metronome");
                x.close("direction-type");
                offset(x);
                x.line(&format!("<sound tempo=\"{}\"/>", t.quarters));
            }
            Pace::Back(text) => {
                x.line(&format!("<direction-type><words font-style=\"italic\">{}</words></direction-type>", escape(text)));
                offset(x);
            }
            Pace::Gradual(g) => {
                x.line(&format!("<direction-type><words font-style=\"italic\">{}</words></direction-type>", escape(&g.text)));
                x.line(&format!("<direction-type><dashes type=\"start\" number=\"{SPEED}\"/></direction-type>"));
                offset(x);
            }
        }
        x.close("direction");
    }
    for at in s.paces_ending_in(m) {
        x.open("direction placement=\"above\"");
        x.line(&format!("<direction-type><dashes type=\"stop\" number=\"{SPEED}\"/></direction-type>"));
        if !at.is_zero() {
            x.text("offset", units(at));
        }
        x.close("direction");
    }
}

/// The number of dashes that go with words about the speed, as those of others count from one.
const SPEED: u8 = 9;

/// Writes what a cue shows, hidden, in a voice beside the rest.
fn cue(s: &Score, id: StaffId, m: usize, cue: Cue, units: &impl Fn(Frac) -> i64, staff: Option<usize>, x: &mut Xml) {
    let loc = |staff| Loc { staff, measure: m, voice: 0, at: Frac::ZERO };
    let pen = if cue.as_played {
        Pen { which: None, ..Pen::new(s, loc(cue.from), Interval::default()) }
    } else {
        Pen::new(s, loc(id), s.written_key(id.part, m, false).1)
    };
    let beams = beams(s, cue.from, m);
    let groups = tuplet_groups(s.voice(cue.from, m, cue.voice));
    let notes = cues::shown(s, cue, m);
    for (n, (i, dur, chord)) in notes.iter().enumerate() {
        // Which of the notes of a tremolo this is.
        let (first, last) = (n == 0 || notes[n - 1].0 != *i, n + 1 == notes.len() || notes[n + 1].0 != *i);
        let all: Vec<Option<&Note>> = if chord.is_empty() { vec![None] } else { chord.iter().map(Some).collect() };
        for (k, note) in all.into_iter().enumerate() {
            x.open("note print-object=\"no\"");
            x.line("<cue/>");
            if k > 0 {
                x.line("<chord/>");
            }
            match note {
                None => x.line("<rest/>"),
                Some(n) => pen.pitch(Pitch { octave: n.pitch.octave - cue.octaves, ..n.pitch }, x),
            }
            x.text("duration", units(dur.len()));
            x.text("voice", id.staff * VOICES + 2);
            x.text("type size=\"cue\"", kind(dur.base));
            (0..dur.dots).for_each(|_| x.line("<dot/>"));
            if let Some(t) = dur.tuplet {
                x.open("time-modification");
                x.text("actual-notes", t.actual);
                x.text("normal-notes", t.normal);
                x.close("time-modification");
            }
            staff.iter().for_each(|n| x.text("staff", n));
            if k > 0 {
                x.close("note");
                continue;
            }
            for (level, kind) in beams.get(&(cue.voice, *i)).into_iter().flatten().enumerate() {
                x.line(&format!("<beam number=\"{}\">{kind}</beam>", level + 1));
            }
            let start = first && groups.iter().any(|(r, _)| r.start == *i);
            let stop = last && groups.iter().any(|(r, _)| r.end == i + 1);
            if start || stop {
                let ends = [(start, "start"), (stop, "stop")].into_iter().filter(|e| e.0);
                let ends: String = ends.map(|e| format!("<tuplet type=\"{}\"/>", e.1)).collect();
                x.line(&format!("<notations>{ends}</notations>"));
            }
            x.close("note");
        }
    }
}

/// What each beam does at each note, by voice and event, from the outermost.
fn beams(s: &Score, id: StaffId, m: usize) -> HashMap<(usize, usize), Vec<&'static str>> {
    let content = s.staff_measure(id, m);
    let mut out: HashMap<_, Vec<_>> = HashMap::new();
    for g in content.beams(s.measures[m].time, s.late(m), true).into_iter().filter(|g| g.events.len() > 1) {
        let flags: Vec<usize> = content.voices[g.voice][g.events.clone()].iter().map(|e| e.dur.base.flags()).collect();
        for (_, run, right) in beam_runs(&flags) {
            for i in run.clone() {
                out.entry((g.voice, g.events.start + i)).or_default().push(match (run.len(), i) {
                    (1, _) if right => "forward hook",
                    (1, _) => "backward hook",
                    (_, i) if i == run.start => "begin",
                    (n, i) if i + 1 == run.start + n => "end",
                    _ => "continue",
                });
            }
        }
    }
    out
}

/// Whether an event is at the start or end of a tuplet, and its beams.
struct Edge {
    start: bool,
    stop: bool,
    /// Slurs to and from other voices, by number, and whether they start here.
    leaps: Vec<(usize, bool, Option<Way>)>,
    /// What each beam does at this note, from the outermost.
    beams: Vec<&'static str>,
}

/// The numbers of slurs between voices are after those of all others.
const LEAPS: usize = 3 * VOICES + 1;

#[allow(clippy::too_many_arguments)]
fn event(s: &Score, e: &Event, loc: Loc, to_written: Interval, len: i64, voice: usize, staff: Option<usize>, edge: Edge, x: &mut Xml) {
    if let Some(d) = e.dynamic {
        let above = s.is_sung(loc.staff) || s.dynamic_is_above(loc, &s.ends_above(loc.staff));
        x.open(if above { "direction placement=\"above\"" } else { "direction placement=\"below\"" });
        x.open("direction-type");
        x.line(&format!("<dynamics><{}/></dynamics>", d.name()));
        x.close("direction-type");
        x.text("voice", voice);
        staff.iter().for_each(|n| x.text("staff", n));
        x.close("direction");
    }
    let pen = Pen::new(s, loc, to_written);
    let staff = staff.map(|_| s.written_on(loc.staff, e).staff + 1);
    graces(e, false, &pen, voice, staff, x);
    let kind = kind(e.dur.base);
    let before = if loc.at > Frac::ZERO {
        with_onsets(s.voice(loc.staff, loc.measure, loc.voice)).take_while(|(at, _)| *at < loc.at).last().map(|p| p.1)
    } else {
        loc.measure.checked_sub(1).and_then(|m| s.voice(loc.staff, m, loc.voice).last())
    };
    let small = e.before.notes.len().checked_sub(1).map(|index| GraceId { after: false, index });
    let tied_in = |p: Pitch| before.is_some_and(|b| b.notes.iter().any(|n| n.tie && n.pitch == p)) || small.is_some_and(|id| e.grace_tie(id, p).is_some());
    // Each note with its place in its chord, and which side of a two-note tremolo it is on.
    let pair = !e.alternate.is_empty();
    let len = if pair { len / 2 } else { len };
    let notes: Vec<(Option<&Note>, usize, bool)> = if e.is_rest() {
        vec![(None, 0, false)]
    } else {
        let first = e.notes.iter().enumerate().map(|(i, n)| (Some(n), i, false));
        first.chain(e.alternate.iter().enumerate().map(|(i, n)| (Some(n), i, true))).collect()
    };
    for (n, i, second) in notes {
        x.open("note");
        if i > 0 {
            x.line("<chord/>");
        }
        let (stop, start) = n.map_or((false, false), |n| (!second && tied_in(n.pitch), !second && n.tie));
        match n {
            None => x.line("<rest/>"),
            Some(n) => pen.pitch(n.pitch, x),
        }
        x.text("duration", len);
        if stop {
            x.line("<tie type=\"stop\"/>");
        }
        if start {
            x.line("<tie type=\"start\"/>");
        }
        n.iter().for_each(|n| pen.sound(n.pitch, x));
        x.text("voice", voice);
        x.text("type", kind);
        (0..e.dur.dots).for_each(|_| x.line("<dot/>"));
        n.iter().for_each(|n| pen.reminder(n, x));
        if e.dur.tuplet.is_some() || pair {
            // Both notes of a tremolo are written with the value of the whole.
            let t = e.dur.tuplet.unwrap_or(Tuplet { actual: 1, normal: 1 });
            x.open("time-modification");
            x.text("actual-notes", t.actual as u32 * if pair { 2 } else { 1 });
            x.text("normal-notes", t.normal);
            x.close("time-modification");
        }
        if let Some(way) = e.set.stem.filter(|_| n.is_some()) {
            x.text("stem", if way == Way::Up { "up" } else { "down" });
        }
        n.iter().for_each(|n| pen.head(n, x));
        staff.iter().for_each(|n| x.text("staff", n));

        let first = i == 0;
        for (level, kind) in edge.beams.iter().enumerate().filter(|_| first) {
            x.line(&format!("<beam number=\"{}\">{kind}</beam>", level + 1));
        }
        // What belongs to the start goes on the first side of a tremolo, and to the end on the last.
        let shown = Event {
            artics: if second { vec![] } else { e.artics.clone() },
            slur_start: e.slur_start && !second,
            slur_end: e.slur_end && second == pair,
            phrase_start: e.phrase_start && !second,
            phrase_end: e.phrase_end && second == pair,
            set: e.set,
            ..Event::rest(e.dur)
        };
        let leaps = edge.leaps.iter().copied().filter(|(_, starts, _)| if *starts { !second } else { second == pair }).collect();
        let edge = Edge { start: edge.start && !second, stop: edge.stop && second == pair, leaps, beams: edge.beams.clone() };
        // A slur from the graces before ends on the first note, and one to those after starts on the last.
        let graced = first && (e.before.slur && !second || e.after.slur && second == pair);
        let gliss_out = if second == pair { slid(e, s.next_event(loc).map(|n| n.1), i, second) } else { None };
        let gliss_in = if second { None } else { before.and_then(|b| slid_to(b, e, i)) };
        let slides = gliss_out.is_some() || gliss_in.is_some();
        // The first event of the trill whose line goes over this one, and whether it ends here.
        let trill = (first && !second && (e.ornament.is_some() || stop)).then(|| {
            let from = if e.ornament.is_some() { Some(loc) } else { s.trill_into(loc) };
            from.map(|f| (f == loc, s.held_to(f) == loc))
        });
        let trill = trill.flatten().filter(|t| t.0 || t.1);
        let spread = e.arpeggio.is_some() && !second;
        let fingered = n.is_some_and(|n| n.finger.is_some() || n.string.is_some());
        let marked = fingered || graced || slides || spread || trill.is_some() || first
            && (!shown.artics.is_empty() || shown.slur_start || shown.slur_end || shown.phrase_start || shown.phrase_end || edge.start || edge.stop || !edge.leaps.is_empty() || e.tremolo > 0);
        if stop || start || marked {
            x.open("notations");
            if stop {
                x.line("<tied type=\"stop\"/>");
            }
            if start {
                x.line("<tied type=\"start\"/>");
            }
            if graced && e.before.slur && !second {
                x.line(&format!("<slur type=\"stop\" number=\"{}\"/>", voice_slur(loc.voice)));
            }
            if graced && e.after.slur && second == pair {
                x.line(&format!("<slur type=\"start\" number=\"{}\"/>", voice_slur(loc.voice)));
            }
            for (number, end) in [(gliss_in, "stop"), (gliss_out, "start")] {
                if let Some(k) = number {
                    let number = loc.voice * SLIDES + k + 1;
                    x.line(&format!("<glissando line-type=\"solid\" number=\"{number}\" type=\"{end}\"/>"));
                }
            }
            if let Some(a) = e.arpeggio.filter(|_| spread) {
                x.line(if a == Arpeggio::Down { "<arpeggiate direction=\"down\"/>" } else { "<arpeggiate/>" });
            }
            if let Some((starts, stops)) = trill {
                x.line(&ornament(e, starts, stops, loc.voice + 1, to_written));
            }
            n.iter().for_each(|n| fingering(n, x));
            if first {
                notations(&shown, loc.voice, &edge, x);
                if e.tremolo > 0 {
                    let kind = if !pair { "single" } else if second { "stop" } else { "start" };
                    x.line(&format!("<ornaments><tremolo type=\"{kind}\">{}</tremolo></ornaments>", e.tremolo));
                }
            }
            x.close("notations");
        }
        for l in e.lyrics.iter().filter(|_| first && !second) {
            lyric(l, goes_on(s, loc, l.verse), x);
        }
        x.close("note");
    }
    graces(e, true, &pen, voice, staff, x);
}

/// Whether a syllable is in the middle of a word begun before it.
fn goes_on(s: &Score, loc: Loc, verse: u8) -> bool {
    let mut at = loc;
    while let Some(before) = s.sung_beside(at, true) {
        if let Some(l) = s.event(before).and_then(|e| e.syllable(verse)) {
            return l.follow == Follow::Hyphen;
        }
        at = before;
    }
    false
}

fn lyric(l: &Syllable, goes_on: bool, x: &mut Xml) {
    x.open(&format!("lyric number=\"{}\"", l.verse + 1));
    for (i, text) in l.text.split(ELISION).enumerate() {
        if i > 0 {
            x.line(&format!("<elision>{ELISION}</elision>"));
        }
        if i == 0 {
            x.text("syllabic", match (goes_on, l.follow == Follow::Hyphen) {
                (false, false) => "single",
                (false, true) => "begin",
                (true, true) => "middle",
                (true, false) => "end",
            });
        }
        x.text("text", text);
    }
    if l.follow == Follow::Line {
        x.line("<extend/>");
    }
    x.close("lyric");
}

/// Most lines written from one chord to another.
const SLIDES: usize = 3;

/// The number of the line from one note of a chord to the next chord, counted from the top.
fn slid(e: &Event, next: Option<&Event>, i: usize, second: bool) -> Option<usize> {
    let notes = if second { &e.alternate } else { &e.notes };
    let pairs = notes.len().min(next.filter(|_| e.gliss)?.notes.len()).min(SLIDES);
    Some(notes.len() - 1 - i).filter(|k| *k < pairs)
}

/// The same for one that arrives at a note.
fn slid_to(before: &Event, e: &Event, i: usize) -> Option<usize> {
    let notes = if before.alternate.is_empty() { &before.notes } else { &before.alternate };
    let pairs = notes.len().min(e.notes.len()).min(SLIDES);
    e.notes.len().checked_sub(i + 1).filter(|k| before.gliss && *k < pairs)
}

fn accidental(alter: i8) -> &'static str {
    match alter {
        ..=-2 => "flat-flat",
        -1 => "flat",
        0 => "natural",
        1 => "sharp",
        2.. => "double-sharp",
    }
}

/// The ornament that starts on a note, and the line after a trill where it starts or stops.
fn ornament(e: &Event, starts: bool, stops: bool, number: usize, to_written: Interval) -> String {
    let mut out = String::from("<ornaments>");
    let own = e.ornament.filter(|_| starts);
    if let Some(o) = own {
        out += ornament_sign(o.kind);
        for (above, step, side) in [(true, 1, "above"), (false, -1, "below")] {
            let Some((alter, top)) = o.alter(above).zip(e.top()) else { continue };
            let near = Pitch::from_diatonic(top.diatonic() + step, alter).transpose(to_written);
            let name = accidental(near.alter);
            out += &format!("<accidental-mark placement=\"{side}\">{name}</accidental-mark>");
        }
        if o.line {
            out += &format!("<wavy-line type=\"start\" number=\"{number}\"/>");
        }
    }
    if stops && own.is_none_or(|o| o.line) {
        out += &format!("<wavy-line type=\"stop\" number=\"{number}\"/>");
    }
    out + "</ornaments>"
}

fn ornament_sign(kind: OrnamentKind) -> &'static str {
    match kind {
        OrnamentKind::Trill => "<trill-mark/>",
        OrnamentKind::ShortTrill => "<inverted-mordent/>",
        OrnamentKind::Mordent => "<mordent/>",
        OrnamentKind::Turn => "<turn/>",
        OrnamentKind::InvertedTurn => "<inverted-turn/>",
    }
}

fn kind(b: Base) -> &'static str {
    ["breve", "whole", "half", "quarter", "eighth", "16th", "32nd", "64th", "128th", "256th"][b as usize]
}

/// Writes notes for one part.
struct Pen<'a> {
    part: usize,
    instrument: &'a Instrument,
    /// Which it is of the instruments of a player who has several.
    which: Option<usize>,
    to_written: Interval,
}

impl<'a> Pen<'a> {
    fn new(s: &'a Score, loc: Loc, to_written: Interval) -> Self {
        let p = &s.parts[loc.staff.part];
        let instrument = p.at(loc.measure);
        let which = if p.changes.is_empty() { None } else { p.instruments().iter().position(|i| *i == instrument) };
        Pen { part: loc.staff.part, instrument, which, to_written }
    }
    fn pitch(&self, p: Pitch, x: &mut Xml) {
        if self.instrument.is_kit() {
            // The one line of a staff is the lowest of five to the format.
            let p = Pitch::from_diatonic(p.diatonic() - if self.instrument.lines == 1 { 4 } else { 0 }, 0);
            x.open("unpitched");
            x.text("display-step", p.step.letter());
            x.text("display-octave", p.octave.max(0));
            x.close("unpitched");
            return;
        }
        let p = p.transpose(self.to_written);
        x.open("pitch");
        x.text("step", p.step.letter());
        if p.alter != 0 {
            x.text("alter", p.alter);
        }
        x.text("octave", p.octave);
        x.close("pitch");
    }
    /// Other programs work out the accidentals that are needed, but not these.
    fn reminder(&self, n: &Note, x: &mut Xml) {
        let how = match n.reminder {
            Reminder::Shown => "cautionary=\"yes\"",
            Reminder::Bracketed => "cautionary=\"yes\" parentheses=\"yes\"",
            Reminder::None => return,
        };
        if !self.instrument.is_kit() {
            x.text(&format!("accidental {how}"), accidental(n.pitch.transpose(self.to_written).alter));
        }
    }
    /// Which sound of a kit it is.
    fn sound(&self, p: Pitch, x: &mut Xml) {
        let which = self.which.unwrap_or(0);
        if let Some(n) = self.instrument.kit.iter().position(|d| d.at == p) {
            x.line(&format!("<instrument id=\"{}\"/>", sound(self.part, which, n)));
        } else if self.which.is_some() {
            x.line(&format!("<instrument id=\"{}\"/>", sound(self.part, which, 0)));
        }
    }
    fn head(&self, n: &Note, x: &mut Xml) {
        let kit = self.instrument.is_kit();
        let name = match if kit { self.instrument.drum(n.pitch).map_or(Head::Normal, |d| d.head) } else { n.head } {
            Head::Normal => return,
            Head::X => "x",
            Head::CircleX => "circle-x",
            Head::Diamond if !kit => return x.line("<notehead filled=\"no\">diamond</notehead>"),
            Head::Diamond => "diamond",
            Head::Triangle => "triangle",
            Head::Slash => "slash",
        };
        x.text("notehead", name);
    }
}

/// Number of the slur between a note and its graces, apart from longer ones.
fn voice_slur(voice: usize) -> usize {
    VOICES + voice + 1
}

/// The grace notes on one side of a note.
fn graces(e: &Event, after: bool, pen: &Pen, voice: usize, staff: Option<usize>, x: &mut Xml) {
    let all = e.graces(after);
    for (i, g) in all.notes.iter().enumerate() {
        for (n, note) in g.notes.iter().enumerate() {
            let p = &note.pitch;
            x.open("note");
            let slash = if all.slash { " slash=\"yes\"" } else { "" };
            let steal = if after { " steal-time-previous=\"20\"" } else { "" };
            x.line(&format!("<grace{steal}{slash}/>"));
            if n > 0 {
                x.line("<chord/>");
            }
            pen.pitch(*p, x);
            let id = GraceId { after, index: i };
            let before = i.checked_sub(1).map(|index| GraceId { index, ..id });
            let ties = [before.is_some_and(|b| e.grace_tie(b, *p).is_some()).then_some("stop"), e.grace_tie(id, *p).map(|_| "start")];
            ties.iter().flatten().for_each(|t| x.line(&format!("<tie type=\"{t}\"/>")));
            pen.sound(*p, x);
            x.text("voice", voice);
            x.text("type", kind(g.dur.base));
            (0..g.dur.dots).for_each(|_| x.line("<dot/>"));
            pen.reminder(note, x);
            pen.head(note, x);
            staff.iter().for_each(|n| x.text("staff", n));
            // The slur runs between the note and the grace farthest from it.
            let far = if after { i + 1 == all.notes.len() } else { i == 0 };
            let slurred = all.slur && far && n == 0;
            let marked = n == 0 && !g.artics.is_empty();
            let ornament = g.ornament.filter(|_| n == 0);
            if slurred || marked || ornament.is_some() || ties != [None; 2] || note.finger.is_some() || note.string.is_some() {
                x.open("notations");
                ties.iter().flatten().for_each(|t| x.line(&format!("<tied type=\"{t}\"/>")));
                if slurred {
                    let end = if after { "stop" } else { "start" };
                    x.line(&format!("<slur type=\"{end}\" number=\"{}\"/>", voice_slur((voice - 1) % VOICES)));
                }
                if let Some(o) = ornament {
                    x.line(&format!("<ornaments>{}</ornaments>", ornament_sign(o)));
                }
                fingering(note, x);
                if marked {
                    articulations(&g.artics, x);
                }
                x.close("notations");
            }
            x.close("note");
        }
    }
}

fn notations(e: &Event, voice: usize, edge: &Edge, x: &mut Xml) {
    let side = |way: Option<Way>| match way {
        Some(Way::Up) => " placement=\"above\"",
        Some(Way::Down) => " placement=\"below\"",
        None => "",
    };
    // Those of grace notes have the numbers between.
    for (phrase, number) in [(false, voice + 1), (true, 2 * VOICES + voice + 1)] {
        let (start, end) = e.slur_ends(phrase);
        let way = side(if phrase { e.set.phrase } else { e.set.slur });
        for (kind, side) in [end.then_some(("stop", "")), start.then_some(("start", way))].into_iter().flatten() {
            x.line(&format!("<slur type=\"{kind}\" number=\"{number}\"{side}/>"));
        }
    }
    for (number, starts, way) in &edge.leaps {
        x.line(&format!("<slur type=\"{}\" number=\"{number}\"{}/>", if *starts { "start" } else { "stop" }, side(*way)));
    }
    if edge.start {
        x.line("<tuplet type=\"start\"/>");
    }
    if edge.stop {
        x.line("<tuplet type=\"stop\"/>");
    }
    articulations(&e.artics, x);
}

fn fingering(n: &Note, x: &mut Xml) {
    let finger = n.finger.map(|f| f.number().map_or("<thumb-position/>".into(), |n| format!("<fingering>{n}</fingering>")));
    let how: String = finger.into_iter().chain(n.string.map(|n| format!("<string>{n}</string>"))).collect();
    if !how.is_empty() {
        x.line(&format!("<technical>{how}</technical>"));
    }
}

fn articulations(artics: &[Articulation], x: &mut Xml) {
    let small: Vec<&str> = artics
        .iter()
        .filter_map(|a| match a {
            Articulation::Staccato => Some("<staccato/>"),
            Articulation::Staccatissimo => Some("<staccatissimo/>"),
            Articulation::Caesura => Some("<caesura/>"),
            Articulation::Tenuto => Some("<tenuto/>"),
            Articulation::Accent => Some("<accent/>"),
            Articulation::Marcato => Some("<strong-accent type=\"up\"/>"),
            Articulation::Breath => Some("<breath-mark/>"),
            _ => None,
        })
        .collect();
    if !small.is_empty() {
        x.line(&format!("<articulations>{}</articulations>", small.concat()));
    }
    let playing = [
        (Articulation::UpBow, "<up-bow/>"),
        (Articulation::DownBow, "<down-bow/>"),
        (Articulation::Harmonic, "<harmonic/>"),
        (Articulation::Stopped, "<stopped/>"),
        (Articulation::Open, "<open/>"),
        (Articulation::Snap, "<snap-pizzicato/>"),
    ];
    let playing: String = playing.into_iter().filter(|(a, _)| artics.contains(a)).map(|p| p.1).collect();
    if !playing.is_empty() {
        x.line(&format!("<technical>{playing}</technical>"));
    }
    fermatas(artics, x);
}

fn fermatas(artics: &[Articulation], x: &mut Xml) {
    for (a, shape) in [(Articulation::Fermata, "normal"), (Articulation::ShortFermata, "angled"), (Articulation::LongFermata, "square")] {
        if artics.contains(&a) {
            x.line(&format!("<fermata type=\"upright\">{shape}</fermata>"));
        }
    }
}
