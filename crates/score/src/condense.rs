//! The condensed score: two players of one instrument share a staff wherever that can be read, as
//! conductors know it. It is worked out from the parts and never stored, so that it always says
//! what they say.

use crate::*;

/// Two players who may share a staff. In a [`Condensed`] score the shared staff is the part `at`, and
/// the two follow, each with a staff to have alone.
#[derive(Clone, PartialEq, Debug)]
pub struct Shared {
    pub at: usize,
    /// Per measure, whether the two have staves of their own there. A system must not mix them.
    pub apart: Vec<bool>,
}

pub struct Condensed {
    pub score: Score,
    pub shared: Vec<Shared>,
}

/// How two players share a measure.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Way {
    /// Neither plays.
    Rest,
    /// Both play the same.
    Unison,
    /// Only the first plays, or only the second.
    First,
    Second,
    /// They move together, and share their stems.
    Chords,
    /// Stems up for the first, and down for the second.
    Voices,
    /// They can't share.
    Apart,
}

impl Way {
    /// Whether the second player's notes are in the first voice.
    fn joined(self) -> bool {
        matches!(self, Way::Unison | Way::Second | Way::Chords)
    }
}

/// The number of the player a name is for, such as `1`, if it has one, and the name without it.
/// There is no answer if it is for several already, as `2 Oboes` and `Horn 1, 3` are.
fn numbered(name: &str) -> Option<(&str, Option<&str>)> {
    let roman = |w: &&str| ["I", "II", "III", "IV", "V", "VI", "VII", "VIII"].contains(w);
    let digits = name.split(|c: char| !c.is_ascii_digit()).filter(|n| !n.is_empty());
    let mut numbers = digits.chain(name.split(|c: char| !c.is_alphanumeric()).filter(roman));
    let Some(number) = numbers.next() else { return Some((name, None)) };
    let at = number.as_ptr() as usize - name.as_ptr() as usize;
    let (before, after) = (name[..at].trim_end(), &name[at + number.len()..]);
    // As in `1. Flöte` or `1st Flute`.
    let ordinal = || [".", "st ", "nd ", "rd ", "th "].iter().find_map(|end| after.strip_prefix(end));
    let stem = if before.is_empty() { ordinal()?.trim_start() } else { before };
    (numbers.next().is_none() && !stem.is_empty()).then_some((stem, Some(number)))
}

/// One name for two players, such as `Flute 1.2`.
fn together(a: &str, b: &str) -> String {
    match (numbered(a), numbered(b)) {
        _ if a == b => a.into(),
        (Some((s, Some(m))), Some((t, Some(n)))) if s == t => format!("{s} {m}.{n}"),
        _ => format!("{a}, {b}"),
    }
}

/// Whether nothing at all is to be played or read.
fn silent(m: &StaffMeasure) -> bool {
    m.directions.is_empty() && m.voices.iter().flatten().all(Event::is_rest)
}

fn sole_voice(m: &StaffMeasure) -> bool {
    m.voices[1..].iter().all(Vec::is_empty)
}

/// An event without what was placed or added by hand for one player alone.
fn plain(e: &Event) -> Event {
    let mut e = e.clone();
    e.set = ByHand { beam: e.set.beam, ..ByHand::default() };
    e.dynamic_moved = Moved::default();
    for n in e.notes.iter_mut().chain(&mut e.alternate) {
        (n.finger, n.string, n.reminder) = (None, None, Reminder::default());
    }
    for l in &mut e.leaps {
        (l.way, l.bend) = (None, Bends::default());
    }
    e
}

/// A chord for two who do the same at the same time, the first always higher.
fn chord(a: &Event, b: &Event) -> Option<Event> {
    let (a, b) = (plain(a), plain(b));
    let alone = |e: &Event| Event { notes: vec![], ..e.clone() };
    if alone(&a) != alone(&b) || a.is_rest() != b.is_rest() {
        return None;
    }
    if a.is_rest() {
        return Some(a);
    }
    let one_note = a.alternate.is_empty() && a.before.notes.is_empty() && a.after.notes.is_empty();
    let easy = one_note && a.ornament.is_none() && a.arpeggio.is_none() && !a.gliss && a.lyrics.is_empty();
    let low = a.notes.iter().map(|n| (n.pitch.diatonic(), n.pitch.midi())).min()?;
    let high = b.notes.iter().map(|n| (n.pitch.diatonic(), n.pitch.midi())).max()?;
    let notes = a.notes.iter().chain(&b.notes).copied().collect();
    (easy && low.0 > high.0 && low.1 > high.1).then(|| Event { notes: Event::chord(a.dur, notes).notes, ..a })
}

struct Pair<'a> {
    score: &'a Score,
    players: [StaffId; 2],
}

impl Pair<'_> {
    fn of(&self, player: usize, m: usize) -> &StaffMeasure {
        self.score.staff_measure(self.players[player], m)
    }

    fn way(&self, m: usize) -> Way {
        let (a, b) = (self.of(0, m), self.of(1, m));
        let [i, j] = self.players.map(|p| self.score.parts[p.part].at(m));
        let alike = (i.transposition, &i.clefs, i.is_kit()) == (j.transposition, &j.clefs, j.is_kit()) && i.id == j.id;
        match (silent(a), silent(b)) {
            (true, true) => return Way::Rest,
            (false, true) => return Way::First,
            (true, false) if alike => return Way::Second,
            _ if !alike || !sole_voice(a) || !sole_voice(b) => return Way::Apart,
            _ => {}
        }
        let clefs = |p: usize| (self.score.clef_on(self.players[p], m, Frac::ZERO), &self.of(p, m).clefs);
        let lines = |p: usize| self.score.octaves(self.players[p], m);
        if clefs(0) != clefs(1) || lines(0) != lines(1) {
            return Way::Apart;
        }
        let (v, w) = (&a.voices[0], &b.voices[0]);
        let same_marks = a.directions.len() == b.directions.len() && a.directions.iter().zip(&b.directions).all(|(d, e)| d.is_same(e));
        if !same_marks || v.len() != w.len() {
            return Way::Voices;
        }
        let mut both = v.iter().zip(w);
        if both.clone().all(|(x, y)| plain(x) == plain(y)) {
            Way::Unison
        } else if both.all(|(x, y)| chord(x, y).is_some()) {
            Way::Chords
        } else {
            Way::Voices
        }
    }

    /// Whether a note or slur of a player goes on over the end of each measure, and whether a line does.
    fn crossings(&self, player: usize) -> Vec<(bool, bool)> {
        let mut open = [[false; 2]; VOICES];
        let one = |m: usize| {
            let here = self.of(player, m);
            let len = self.score.measures[m].len();
            let mut notes = false;
            for (events, open) in here.voices.iter().zip(&mut open) {
                for (at, e) in with_onsets(events) {
                    for (phrase, open) in open.iter_mut().enumerate() {
                        let (start, end) = e.slur_ends(phrase == 1);
                        *open = start || *open && !end;
                    }
                    notes |= e.leaps.iter().any(|l| at + l.len >= len);
                }
                notes |= events.last().is_some_and(|e| e.gliss || e.notes.iter().any(|n| n.tie)) || open.contains(&true);
            }
            (notes, here.directions.iter().any(|d| d.kind.len().is_some_and(|l| d.at + l > len)))
        };
        (0..self.score.measures.len()).map(one).collect()
    }

    /// How they share each measure. What goes on over a barline stays in its voice, and on its staff.
    fn ways(&self, apart: impl Fn(usize) -> bool) -> Vec<Way> {
        let mut ways: Vec<Way> = (0..self.score.measures.len()).map(|m| if apart(m) { Way::Apart } else { self.way(m) }).collect();
        let crossings = [self.crossings(0), self.crossings(1)];
        let mut again = true;
        while again {
            again = false;
            for m in 1..ways.len() {
                let [first, second] = [&crossings[0][m - 1], &crossings[1][m - 1]];
                let any = first.0 || first.1 || second.0 || second.1;
                for (from, to) in [(m - 1, m), (m, m - 1)] {
                    let new = match (ways[from], ways[to]) {
                        (Way::Apart, w) if any && w != Way::Apart => Way::Apart,
                        // The first player is in the first voice either way.
                        (Way::Voices, w) if second.0 && w.joined() => if sole_voice(self.of(1, to)) { Way::Voices } else { Way::Apart },
                        _ => continue,
                    };
                    ways[to] = new;
                    again = true;
                }
            }
        }
        ways
    }

    /// Both as voices of one staff, each mark on the side of whoever it is for.
    fn voices(&self, m: usize, numbers: &[String; 2]) -> StaffMeasure {
        let mut out = StaffMeasure::default();
        let (a, b) = (self.of(0, m), self.of(1, m));
        let dynamic = |s: &StaffMeasure, at: Frac| with_onsets(&s.voices[0]).find(|o| o.0 == at).and_then(|o| o.1.dynamic);
        let mark = |d: &Direction, player: usize| {
            let kind = match &d.kind {
                DirectionKind::Technique(t) => DirectionKind::Technique(format!("{}. {t}", numbers[player])),
                k => k.clone(),
            };
            Direction { above: player == 0 && kind.is_loudness(), ..Direction::new(d.at, kind) }
        };
        for (at, e) in with_onsets(&a.voices[0]) {
            let mut e = plain(e);
            if let Some(d) = e.dynamic {
                match dynamic(b, at) {
                    // For both, so once is enough.
                    Some(o) if o == d => e.dynamic = None,
                    // Of two, that of the upper voice goes above by itself.
                    Some(_) => {}
                    None => {
                        e.dynamic = None;
                        out.directions.push(Direction { above: true, ..Direction::new(at, DirectionKind::Dynamic(d)) });
                    }
                }
            }
            out.voices[0].push(e);
        }
        out.voices[1] = b.voices[0].iter().map(plain).collect();
        out.voices[1].iter_mut().flat_map(|e| &mut e.leaps).for_each(|l| l.voice += 1);
        for d in &a.directions {
            let both = b.directions.iter().any(|o| o.is_same(d));
            out.directions.push(if both { Direction { moved: Moved::default(), ..d.clone() } } else { mark(d, 0) });
        }
        out.directions.extend(b.directions.iter().filter(|d| !a.directions.iter().any(|o| o.is_same(d))).map(|d| mark(d, 1)));
        out.directions.sort_by_key(Direction::order);
        out
    }

    /// The shared staff. Who plays is said again in the measures of `starts`.
    fn staff(&self, ways: &[Way], starts: &[usize]) -> Vec<StaffMeasure> {
        let names = self.players.map(|p| &self.score.parts[p.part].instrument.name[..]);
        let number = |p: usize| numbered(names[p]).and_then(|n| n.1).map_or_else(|| (p + 1).to_string(), String::from);
        let numbers = [number(0), number(1)];
        let mut clef = self.score.parts[self.players[0].part].instrument.clefs[0];
        let mut said: Option<String> = None;
        let one = |(m, way): (usize, &Way)| {
            let (a, b) = (self.of(0, m), self.of(1, m));
            let copy = |s: &StaffMeasure| StaffMeasure { voices: s.voices.clone(), directions: s.directions.clone(), ..StaffMeasure::default() };
            let mut out = match way {
                Way::Rest => StaffMeasure { fermata: a.fermata.or(b.fermata), ..StaffMeasure::default() },
                Way::Apart => StaffMeasure::default(),
                Way::First | Way::Unison => copy(a),
                Way::Second => copy(b),
                Way::Chords => {
                    let notes = a.voices[0].iter().zip(&b.voices[0]).filter_map(|(x, y)| chord(x, y)).collect();
                    let mut out = StaffMeasure { directions: a.directions.clone(), ..StaffMeasure::default() };
                    out.voices[0] = notes;
                    out
                }
                Way::Voices => self.voices(m, &numbers),
            };
            if !matches!(way, Way::Rest | Way::Apart) {
                let reader = self.players[usize::from(*way == Way::Second)];
                let here = self.score.clef_on(reader, m, Frac::ZERO);
                out.clef = (here != clef).then_some(here);
                out.clefs = self.score.staff_measure(reader, m).clefs.clone();
                clef = out.clefs.last().map_or(here, |c| c.clef);
            }
            let say = match way {
                Way::Unison => Some("a 2".to_string()),
                Way::First => Some(format!("{}.", numbers[0])),
                Way::Second => Some(format!("{}.", numbers[1])),
                _ => None,
            };
            if let Some(words) = say.clone().filter(|_| said != say || starts.contains(&m)) {
                let first = out.voices.iter().flat_map(|v| with_onsets(v)).filter(|o| !o.1.is_rest()).map(|o| o.0).min();
                out.directions.push(Direction::new(first.unwrap_or(Frac::ZERO), DirectionKind::Technique(words)));
                out.directions.sort_by_key(Direction::order);
            }
            said = say;
            out
        };
        ways.iter().enumerate().map(one).collect()
    }

    /// The staff of one player, with what they play where they are apart.
    fn alone(&self, player: usize, ways: &[Way]) -> Vec<StaffMeasure> {
        let id = self.players[player];
        let mut clef = self.score.parts[id.part].instrument.clefs[0];
        let one = |(m, way): (usize, &Way)| {
            if *way != Way::Apart {
                return StaffMeasure::default();
            }
            let here = self.score.clef_on(id, m, Frac::ZERO);
            let own = self.of(player, m);
            let out = StaffMeasure { clef: (here != clef).then_some(here), cue: None, turn: None, ..own.clone() };
            clef = out.clefs.last().map_or(here, |c| c.clef);
            out
        };
        ways.iter().enumerate().map(one).collect()
    }
}

impl Score {
    /// Neighbours who can share a staff in a condensed score: wind and brass players of the same
    /// instrument, two by two, each with a staff to themselves.
    pub fn pairs(&self) -> Vec<(usize, usize)> {
        let one = |p: &Part| {
            let i = &p.instrument;
            matches!(i.family, Family::Woodwind | Family::Brass) && p.staves.len() == 1 && !i.is_kit() && numbered(&i.name).is_some()
        };
        let mut out: Vec<(usize, usize)> = Vec::new();
        for b in 1..self.parts.len() {
            let (p, q) = (&self.parts[b - 1], &self.parts[b]);
            let taken = out.last().is_some_and(|l| l.1 == b - 1);
            if !taken && one(p) && one(q) && !p.instrument.id.is_empty() && p.instrument.id == q.instrument.id {
                out.push((b - 1, b));
            }
        }
        out
    }

    /// The score with every pair on one staff wherever they can share it. For each pair `apart` says
    /// in which measures they must not. Who plays is said again in the measures of `starts`.
    pub fn condensed(&self, apart: &[Vec<bool>], starts: &[usize]) -> Condensed {
        let pairs = self.pairs();
        let mut score = Score { header: self.header.clone(), style: self.style, measures: self.measures.clone(), parts: vec![] };
        let mut shared = Vec::new();
        for (i, part) in self.parts.iter().enumerate() {
            if pairs.iter().any(|p| p.1 == i) {
                continue;
            }
            let Some(n) = pairs.iter().position(|p| p.0 == i) else {
                let mut part = part.clone();
                part.staves.iter_mut().flat_map(|s| &mut s.measures).for_each(|m| m.cue = None);
                score.parts.push(part);
                continue;
            };
            let pair = Pair { score: self, players: [i, i + 1].map(|part| StaffId { part, staff: 0 }) };
            let ways = pair.ways(|m| apart.get(n).is_some_and(|a| a[m]));
            let [a, b] = [i, i + 1].map(|p| &self.parts[p]);
            let staff = |measures| vec![Staff { room: Room::default(), measures }];
            let mut both = Part { staves: staff(pair.staff(&ways, starts)), ..a.without_staves() };
            both.instrument.name = together(&a.instrument.name, &b.instrument.name);
            both.instrument.short = together(&a.instrument.short, &b.instrument.short);
            shared.push(Shared { at: score.parts.len(), apart: ways.iter().map(|w| *w == Way::Apart).collect() });
            score.parts.push(both);
            for (player, part) in [a, b].into_iter().enumerate() {
                score.parts.push(Part { staves: staff(pair.alone(player, &ways)), ..part.without_staves() });
            }
        }
        Condensed { score, shared }
    }
}

impl Part {
    fn without_staves(&self) -> Part {
        Part { instrument: self.instrument.clone(), changes: self.changes.clone(), mix: self.mix, pages: self.pages, staves: vec![] }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn players_are_told_by_their_numbers() {
        let one = |s| Some((s, Some("1")));
        for (name, wanted) in [
            ("Flute 1", one("Flute")),
            ("Fl.1", one("Fl.")),
            ("Clarinet in B♭ 1", one("Clarinet in B♭")),
            ("1. Flöte", one("Flöte")),
            ("1st Flute", one("Flute")),
            ("Hn1", one("Hn")),
            ("Flute 1 (Piccolo)", one("Flute")),
            ("Oboe II.", Some(("Oboe", Some("II")))),
            ("Tuba", Some(("Tuba", None))),
            ("2 Oboes", None),
            ("Horn in F 1, 3", None),
            ("Tromboni I e II", None),
            ("1", None),
        ] {
            assert_eq!(numbered(name), wanted, "{name}");
        }
        assert_eq!(together("Flute 1", "Flute 2"), "Flute 1.2");
        assert_eq!(together("Oboe", "Oboe"), "Oboe");
        assert_eq!(together("O1", "O1"), "O1");
        assert_eq!(together("Oboe 1", "English Horn"), "Oboe 1, English Horn");
    }
}
