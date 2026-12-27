//! Sharing chords out among players, and gathering the lines of several on one staff.

use crate::edit::{Bar, respell};
use crate::excerpt::enclose;
use crate::model::sort_notes;
use crate::again::fill;
use crate::*;

/// One voice from a run of measures, empty where it is silent, and the staff of the clip it is from.
struct Line {
    staff: usize,
    bars: Vec<Vec<Event>>,
}

impl Line {
    fn notes(&self) -> impl Iterator<Item = &Note> {
        self.bars.iter().flatten().flat_map(Event::all_notes)
    }
    /// Twelve for an octave.
    fn height(&self) -> f32 {
        let (sum, n) = self.notes().fold((0.0, 0.0), |(s, n), note| (s + note.pitch.midi() as f32, n + 1.0));
        if n == 0.0 { 0.0 } else { sum / n }
    }
    /// The most notes it has at once.
    fn thickness(&self) -> usize {
        self.bars.iter().flatten().map(|e| e.notes.iter().filter(|n| n.head != Head::Diamond).count()).max().unwrap_or(0)
    }
}

/// Which of `count` notes, from the highest, one of so many players has. Every note has someone, and
/// everyone has a note.
fn share(count: usize, player: usize, players: usize) -> std::ops::Range<usize> {
    if count >= players {
        player * count / players..(player + 1) * count / players
    } else {
        let one = player * count / players;
        one..(one + 1).min(count)
    }
}

/// What one of so many players has of an event.
fn one_share(e: &Event, player: usize, players: usize) -> Event {
    let of = |all: &[Note]| -> Vec<Note> {
        // Stored from the lowest, and counted from the highest. Diamonds stay with the note under them.
        let units: Vec<&[Note]> = all.chunk_by(|a, b| a.head != Head::Diamond && b.head == Head::Diamond).collect();
        let s = share(units.len(), player, players);
        units[units.len() - s.end..units.len() - s.start].iter().copied().flatten().map(|n| Note { finger: None, string: None, ..*n }).collect()
    };
    let highest = of(&e.notes).last().map(|n| n.pitch) == e.notes.last().map(|n| n.pitch);
    let mut out = Event { notes: of(&e.notes), alternate: of(&e.alternate), arpeggio: None, dynamic_moved: Moved::default(), ..e.clone() };
    out.set.stem = None;
    if !highest {
        out.ornament = None;
    }
    for g in [&mut out.before, &mut out.after] {
        // Small notes that aren't chords like the big one lead to the highest.
        let alike = g.notes.iter().all(|g| g.notes.len() == e.notes.len());
        if alike {
            g.notes.iter_mut().for_each(|g| g.notes = of(&g.notes));
        } else if !highest {
            *g = Graces::default();
        }
    }
    out
}

/// So many players for each line, at least one, and more where there are more notes.
fn portions(lines: &[Line], players: usize) -> Vec<usize> {
    let mut out = vec![1; lines.len()];
    for _ in lines.len()..players {
        let need = |i: &usize| lines[*i].thickness() as f32 / out[*i] as f32;
        let most = (0..lines.len()).rev().max_by(|a, b| need(a).total_cmp(&need(b)));
        most.into_iter().for_each(|i| out[i] += 1);
    }
    out
}

/// One event, or the notes of a tuplet, which stay together.
struct Piece {
    at: Frac,
    len: Frac,
    events: Vec<Event>,
}

/// The pieces of a measure but for its rests.
fn pieces(events: &[Event]) -> Vec<Piece> {
    let groups: Vec<_> = tuplet_groups(events).into_iter().map(|g| g.0).collect();
    let mut out: Vec<Piece> = Vec::new();
    for (i, (at, e)) in with_onsets(events).enumerate() {
        match out.last_mut().filter(|_| groups.iter().any(|g| g.contains(&i) && g.start != i)) {
            Some(p) => {
                p.len += e.dur.len();
                p.events.push(e.clone());
            }
            None => out.push(Piece { at, len: e.dur.len(), events: vec![e.clone()] }),
        }
    }
    out.retain(|p| p.events.iter().any(|e| !e.is_rest()));
    out
}

/// A measure of these pieces, with rests between them, or `None` if no rests are that long: some
/// files have parts of triplets that start off the beat.
fn measure(mut all: Vec<Piece>, info: &Bar) -> Option<Vec<Event>> {
    all.sort_by_key(|p| p.at);
    let mut out = Vec::new();
    let mut now = Frac::ZERO;
    let rest = |from: Frac, to: Frac, out: &mut Vec<Event>| {
        if to > from {
            out.extend(decompose(info.late + from, to - from, info.time, None).into_iter().map(Event::rest));
        }
    };
    for p in all {
        rest(now, p.at, &mut out);
        now = p.at + p.len;
        out.extend(p.events);
    }
    if !out.is_empty() {
        rest(now, info.len, &mut out);
    }
    (out.is_empty() || out.iter().map(|e| e.dur.len()).sum::<Frac>() == info.len).then_some(out)
}

/// Two events as one chord, the first being the upper one, or `None` if they can't be.
fn chord(a: &Event, b: &Event) -> Option<Event> {
    if a.dur != b.dur {
        return None;
    }
    if a.is_rest() || b.is_rest() {
        return Some(if a.is_rest() { b } else { a }.clone());
    }
    if a.tremolo != b.tremolo || a.alternate.is_empty() != b.alternate.is_empty() || a.gliss != b.gliss || b.ornament.is_some() {
        return None;
    }
    let mut out = a.clone();
    join(&mut out.notes, &b.notes);
    join(&mut out.alternate, &b.alternate);
    out.dynamic = a.dynamic.or(b.dynamic);
    out.artics.extend(b.artics.iter().filter(|x| !a.artics.iter().any(|y| y == *x || y.excludes(**x))));
    out.slur_start |= b.slur_start;
    out.slur_end |= b.slur_end;
    out.phrase_start |= b.phrase_start;
    out.phrase_end |= b.phrase_end;
    if out.lyrics.is_empty() {
        out.lyrics = b.lyrics.clone();
    }
    for (g, h) in [(&mut out.before, &b.before), (&mut out.after, &b.after)] {
        if g.notes.is_empty() {
            *g = h.clone();
        }
    }
    Some(out)
}

/// Adds notes to a chord, each pitch once.
fn join(notes: &mut Vec<Note>, more: &[Note]) {
    for n in more {
        match notes.iter_mut().find(|m| m.pitch == n.pitch) {
            Some(m) => m.tie |= n.tie,
            None => notes.push(*n),
        }
    }
    sort_notes(notes);
}

/// Two lines as one in a measure, if wherever both play they move together.
fn fuse(a: &[Event], b: &[Event], info: &Bar) -> Option<Vec<Event>> {
    let mut all = pieces(a);
    for p in pieces(b) {
        let mut met = all.iter_mut().filter(|q| q.at < p.at + p.len && p.at < q.at + q.len);
        match (met.next(), met.next()) {
            (None, _) => all.push(p),
            (Some(q), None) if (q.at, q.len, q.events.len()) == (p.at, p.len, p.events.len()) => {
                q.events = q.events.iter().zip(&p.events).map(|(x, y)| chord(x, y)).collect::<Option<_>>()?;
            }
            _ => return None,
        }
    }
    measure(all, info)
}

/// The same, but whatever their rhythms: long notes are tied while others move. Not with tuplets, nor
/// with tremolos between two notes.
fn weave(a: &[Event], b: &[Event], info: &Bar) -> Option<Vec<Event>> {
    if a.iter().chain(b).any(|e| e.dur.tuplet.is_some() || !e.alternate.is_empty()) {
        return None;
    }
    let mut cuts: Vec<Frac> = [a, b].into_iter().flat_map(with_onsets).flat_map(|(at, e)| [at, at + e.dur.len()]).collect();
    cuts.sort();
    cuts.dedup();
    let cut = |line: &[Event]| -> Vec<Event> {
        let one = |(at, e): (Frac, &Event)| {
            let within = cuts.windows(2).filter(|w| w[0] >= at && w[1] <= at + e.dur.len());
            let durs = within.flat_map(|w| Dur::exactly(w[1] - w[0], None).map_or_else(|| decompose(info.late + w[0], w[1] - w[0], info.time, None), |d| vec![d]));
            respell(e, durs.collect())
        };
        with_onsets(line).flat_map(one).collect()
    };
    fuse(&cut(a), &cut(b), info)
}

/// How two lines are made one in a measure.
type Way = fn(&[Event], &[Event], &Bar) -> Option<Vec<Event>>;

/// Two lines as one through several measures.
fn both(a: &[Vec<Event>], b: &[Vec<Event>], bars: &[Bar], way: Way) -> Option<Vec<Vec<Event>>> {
    a.iter().zip(b).zip(bars).map(|((a, b), bar)| way(a, b, bar)).collect()
}

/// The voices that some lines have together through these measures, highest first, and how many found
/// no room.
fn together(lines: Vec<&[Vec<Event>]>, bars: &[Bar]) -> (Vec<Vec<Vec<Event>>>, usize) {
    let mut out: Vec<Vec<Vec<Event>>> = Vec::new();
    for line in lines.into_iter().filter(|l| l.iter().flatten().any(|e| !e.is_rest())) {
        // Rather with a neighbor than with one farther away.
        match (0..out.len()).rev().find_map(|i| Some((i, both(&out[i], line, bars, fuse)?))) {
            Some((i, one)) => out[i] = one,
            None => out.push(line.to_vec()),
        }
    }
    // Two can be told apart by their stems, and more are hard to read.
    while out.len() > 2 {
        let near = (1..out.len()).rev().find_map(|i| Some((i, both(&out[i - 1], &out[i], bars, weave)?)));
        let Some((i, one)) = near else { break };
        out[i - 1] = one;
        out.remove(i);
    }
    let lost = out.len().saturating_sub(VOICES);
    out.truncate(VOICES);
    (out, lost)
}

/// Whether ties or slurs lead over each barline, so that it has to stay the same voice.
fn leads_on(line: &Line) -> Vec<bool> {
    let mut open = [false; 2];
    let over = |bar: &Vec<Event>| {
        for e in bar {
            for (open, phrase) in open.iter_mut().zip([false, true]) {
                let (start, end) = e.slur_ends(phrase);
                *open = start || *open && !end;
            }
        }
        open.contains(&true) || bar.last().is_some_and(|e| e.gliss || e.notes.iter().any(|n| n.tie))
    };
    line.bars.iter().map(over).collect()
}

/// Lines on one staff: by measure, its voices. Also how much found no room.
fn gather(lines: &[Line], bars: &[Bar]) -> (Vec<StaffMeasure>, usize) {
    let mut out = vec![StaffMeasure::default(); bars.len()];
    let mut lost = 0;
    let over: Vec<Vec<bool>> = lines.iter().map(leads_on).collect();
    let mut from = 0;
    for to in 1..=bars.len() {
        if to < bars.len() && over.iter().any(|o| o[to - 1]) {
            continue;
        }
        let (voices, left) = together(lines.iter().map(|l| &l.bars[from..to]).collect(), &bars[from..to]);
        lost += left;
        // Stems of the first and third voice go up.
        let order = if voices.len() > 2 { [0, 2, 1, 3] } else { [0, 1, 2, 3] };
        for (voice, i) in voices.into_iter().zip(order) {
            out[from..to].iter_mut().zip(voice).for_each(|(m, events)| m.voices[i] = events);
        }
        from = to;
    }
    (out, lost)
}

/// Makes slurs whole, and leaves out voices that only rest.
fn tidy(measures: &mut [StaffMeasure]) {
    for v in 0..VOICES {
        let counts: Vec<usize> = measures.iter().map(|m| m.voices[v].len()).collect();
        let mut all: Vec<Event> = measures.iter_mut().flat_map(|m| std::mem::take(&mut m.voices[v])).collect();
        enclose(&mut all);
        let mut all = all.into_iter();
        for (m, n) in measures.iter_mut().zip(counts) {
            m.voices[v] = all.by_ref().take(n).collect();
            if m.voices[v].iter().all(Event::is_rest) {
                m.voices[v].clear();
            }
            m.voices[v].iter_mut().for_each(|e| e.set.cross = 0);
        }
    }
}

impl Clip {
    /// Whether nobody could tell two players apart in it: one voice without chords.
    pub(crate) fn is_one_line(&self) -> bool {
        self.lines().iter().all(|l| l.bars.iter().flatten().all(|e| e.notes.iter().filter(|n| n.head != Head::Diamond).count() < 2)) && self.lines().len() < 2
    }

    /// The lines there are, from the top staff down and in each from the highest.
    fn lines(&self) -> Vec<Line> {
        let mut out = Vec::new();
        for (staff, measures) in self.staves.iter().enumerate() {
            let voice = |v: usize| Line { staff, bars: measures.iter().map(|m| m.voices[v].clone()).collect() };
            let mut own: Vec<Line> = (0..VOICES).map(voice).filter(|l| l.notes().next().is_some()).collect();
            own.sort_by(|a, b| b.height().total_cmp(&a.height()));
            out.extend(own);
        }
        out
    }

    /// The same music for so many staves, from the highest down. Where there are more of them than
    /// lines, chords are shared out note by note, and where there are fewer, lines are gathered into
    /// chords, or voices where they move apart. Gives one clip for each staff, and how many stretches
    /// of a line found no room.
    pub fn arranged(&self, staves: usize) -> (Vec<Clip>, usize) {
        let mut full = self.clone();
        full.staves.iter_mut().for_each(|s| fill(s, |_, _| true));
        full.shared_out(staves)
    }

    fn shared_out(&self, staves: usize) -> (Vec<Clip>, usize) {
        let lines = self.lines();
        // Whose marks are whose, and the notes.
        let mut parts: Vec<(Vec<usize>, Vec<StaffMeasure>)> = Vec::new();
        let mut lost = 0;
        if lines.len() <= staves {
            for (line, players) in lines.iter().zip(portions(&lines, staves)) {
                for p in 0..players {
                    let share = |events: &Vec<Event>| events.iter().map(|e| one_share(e, p, players)).collect();
                    let measures = line.bars.iter().map(|b| StaffMeasure { voices: [share(b), vec![], vec![], vec![]], ..StaffMeasure::default() });
                    parts.push((vec![line.staff], measures.collect()));
                }
            }
        } else {
            for s in 0..staves {
                let own = &lines[s * lines.len() / staves..(s + 1) * lines.len() / staves];
                let (measures, left) = gather(own, &self.bars);
                lost += left;
                let mut from: Vec<usize> = own.iter().map(|l| l.staff).collect();
                from.dedup();
                parts.push((from, measures));
            }
        }
        // Without a note there are no lines, but the marks and the silence are still to be had.
        parts.resize(staves, ((0..self.staves.len().min(1)).collect(), vec![StaffMeasure::default(); self.bars.len()]));
        let mut symbols: Vec<usize> = Vec::new();
        let clip = |(from, mut measures): (Vec<usize>, Vec<StaffMeasure>)| {
            tidy(&mut measures);
            for staff in from {
                // One player with the chord symbols is enough.
                let first = !symbols.contains(&staff);
                symbols.push(staff);
                for (m, was) in measures.iter_mut().zip(&self.staves[staff]) {
                    if m.voices.iter().all(Vec::is_empty) {
                        m.fermata = m.fermata.or(was.fermata);
                    }
                    for d in was.directions.iter().filter(|d| first || !matches!(d.kind, DirectionKind::Chord(_))) {
                        if !m.directions.iter().any(|o| o.at == d.at && o.kind == d.kind) {
                            m.directions.push(Direction { moved: Moved::default(), ..d.clone() });
                        }
                    }
                    m.directions.sort_by_key(|d| d.at);
                }
            }
            Clip { staves: vec![measures], bars: self.bars.clone() }
        };
        (parts.into_iter().map(clip).collect(), lost)
    }
}
