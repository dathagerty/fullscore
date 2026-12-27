//! The condensed score: what two players do together, on one staff where that can be read.

use score::*;

fn staff(part: usize) -> StaffId {
    StaffId { part, staff: 0 }
}

/// Notes such as `C5 1/4, r 1/4 | D5 1/1` for each part, a measure of 4/4 at a time.
fn duet(instruments: [&str; 2], lines: [&str; 2]) -> Document {
    let mut players: Vec<Instrument> = instruments.iter().map(|i| instrument(i).unwrap()).collect();
    number(players.iter_mut());
    let measures = lines[0].split('|').count();
    let mut doc = Document::new(Score::new("", players, measures, TimeSig::new(4, 4), Key::new(0)));
    for (part, line) in lines.iter().enumerate() {
        for (measure, notes) in line.split('|').enumerate() {
            let mut at = Frac::ZERO;
            for note in notes.split(',').map(str::trim).filter(|n| !n.is_empty()) {
                let (pitch, dur) = note.split_once(' ').unwrap();
                let dur: Dur = dur.parse().unwrap();
                if pitch != "r" {
                    let loc = Loc { staff: staff(part), measure, voice: 0, at };
                    doc.edit(|t| t.enter(loc, dur, &[pitch.parse().unwrap()]));
                }
                at += dur.len();
            }
        }
    }
    doc
}

fn show(s: &Score, part: usize, measure: usize) -> String {
    let m = s.staff_measure(staff(part), measure);
    let one = |e: &Event| {
        let notes: Vec<String> = e.notes.iter().map(|n| n.pitch.to_string()).collect();
        if notes.is_empty() { "r".into() } else { notes.join("+") }
    };
    let voices = m.voices.iter().filter(|v| !v.is_empty());
    let mut out = voices.map(|v| v.iter().map(one).collect::<Vec<_>>().join(" ")).collect::<Vec<_>>().join(" / ");
    for d in &m.directions {
        if let DirectionKind::Technique(t) = &d.kind {
            out += &format!(" [{t}]");
        }
    }
    out
}

#[test]
fn two_players_share_a_staff_in_whatever_way_reads_best() {
    let doc = duet(
        ["flute", "flute"],
        [
            "C5 1/2, D5 1/2 | C5 1/2, D5 1/2 | r 1/1       | E5 1/2, F5 1/2 | E5 1/1         | C5 1/1",
            "C5 1/2, D5 1/2 | r 1/1          | G4 1/2, A4 1/2 | C5 1/2, D5 1/2 | C5 1/2, D5 1/2 | E5 1/1",
        ],
    );
    let c = doc.score().condensed(&[], &[]);
    assert_eq!(c.score.parts[0].instrument.name, "Flute 1.2");
    assert_eq!(c.shared, [Shared { at: 0, players: [0, 1], apart: vec![false; 6] }]);
    let shown: Vec<String> = (0..6).map(|m| show(&c.score, 0, m)).collect();
    assert_eq!(
        shown,
        ["C5 D5 [a 2]", "C5 D5 [1.]", "G4 A4 [2.]", "C5+E5 D5+F5", "E5 / C5 D5", "C5 / E5"],
        "the last has the second player higher, which no chord could tell"
    );
    c.score.check().unwrap();
}

#[test]
fn who_plays_is_said_again_only_on_a_new_line() {
    let doc = duet(["oboe", "oboe"], ["C5 1/1 | D5 1/1 | E5 1/1", "C5 1/1 | D5 1/1 | E5 1/1"]);
    let words = |starts: &[usize]| {
        let c = doc.score().condensed(&[], starts);
        (0..3).map(|m| show(&c.score, 0, m)).collect::<Vec<_>>()
    };
    assert_eq!(words(&[]), ["C5 [a 2]", "D5", "E5"]);
    assert_eq!(words(&[0, 2]), ["C5 [a 2]", "D5", "E5 [a 2]"]);
}

#[test]
fn players_with_more_than_one_voice_have_staves_of_their_own() {
    let mut doc = duet(["horn-f", "horn-f"], ["C4 1/1 | C4 1/1 | C4 1/1", "E4 1/1 | E4 1/1 | E4 1/1"]);
    let low = Loc { staff: staff(1), measure: 1, voice: 1, at: Frac::ZERO };
    doc.edit(|t| t.enter(low, Dur::new(Base::Whole), &["G3".parse().unwrap()]));
    let apart = |doc: &Document| doc.score().condensed(&[], &[]).shared[0].apart.clone();
    assert_eq!(apart(&doc), [false, true, false]);
    let c = doc.score().condensed(&[], &[]).score;
    assert_eq!([0, 1, 2].map(|p| show(&c, p, 1)), ["", "C4", "E4 / G3"]);

    // A tie would lose its other end if one of its measures were on another staff.
    let first = Loc { staff: staff(0), measure: 0, voice: 0, at: Frac::ZERO };
    doc.edit(|t| t.toggle_tie(first, "C4".parse().unwrap()));
    assert_eq!(apart(&doc), [true, true, false]);
}

#[test]
fn only_neighbours_of_one_instrument_share() {
    let pairs = |i: &[&str]| {
        let mut players: Vec<Instrument> = i.iter().map(|i| instrument(i).unwrap()).collect();
        number(players.iter_mut());
        Score::new("", players, 1, TimeSig::new(4, 4), Key::new(0)).pairs()
    };
    assert_eq!(pairs(&["horn-f"; 5]), [(0, 1), (2, 3)]);
    assert_eq!(pairs(&["flute", "oboe", "oboe"]), [(1, 2)]);
    assert_eq!(pairs(&["violin", "violin", "harp", "harp"]), []);
}

#[test]
fn players_share_with_whom_they_are_told_to() {
    let mut players: Vec<Instrument> = ["flute", "horn-f", "horn-f", "horn-f", "horn-f", "oboe", "harp"].iter().map(|i| instrument(i).unwrap()).collect();
    number(players.iter_mut());
    let mut doc = Document::new(Score::new("", players, 1, TimeSig::new(4, 4), Key::new(0)));
    let start = doc.score().clone();
    assert_eq!(start.pairs(), [(1, 2), (3, 4)]);
    // Those who are left find each other.
    doc.edit(|t| assert!(t.set_sharing(1, Sharing::With(3))));
    assert_eq!(doc.score().pairs(), [(1, 3), (2, 4)]);
    assert_eq!([1, 2, 3].map(|p| doc.score().sharing(p)), [Sharing::With(3), Sharing::Usual, Sharing::With(1)]);
    let c = doc.score().condensed(&[], &[]);
    let names: Vec<&str> = c.score.parts.iter().map(|p| &p.instrument.name[..]).collect();
    assert_eq!(names[1..7], ["Horn in F 1.3", "Horn in F 1", "Horn in F 3", "Horn in F 2.4", "Horn in F 2", "Horn in F 4"]);
    assert_eq!(c.shared.iter().map(|s| s.players).collect::<Vec<_>>(), [[1, 3], [2, 4]]);
    // It moves with them, and is kept in the file.
    doc.edit(|t| t.move_part(1, 0));
    assert_eq!(doc.score().pairs(), [(0, 3), (2, 4)]);
    assert_eq!(from_json(&to_json(doc.score())).unwrap(), *doc.score());
    doc.undo();
    // One who is alone leaves nobody waiting for them.
    doc.edit(|t| assert!(t.set_sharing(3, Sharing::Alone)));
    assert_eq!((doc.score().pairs(), doc.score().sharing(3)), (vec![(1, 2)], Sharing::Alone));
    doc.edit(|t| assert!(t.set_sharing(3, Sharing::Usual)));
    assert_eq!(doc.score().pairs(), [(1, 2), (3, 4)]);
    doc.edit(|t| assert!(!t.set_sharing(0, Sharing::With(5)) && !t.set_sharing(6, Sharing::With(6))));
    (0..3).for_each(|_| { doc.undo(); });
    assert_eq!(*doc.score(), start);
}

#[test]
fn nothing_is_lost_in_a_condensed_score() {
    type Note = (usize, Frac, Pitch, Frac, bool);
    let notes = |s: &Score, parts: &[usize]| {
        let mut out: Vec<Note> = Vec::new();
        for (part, m) in parts.iter().flat_map(|p| (0..s.measures.len()).map(move |m| (*p, m))) {
            for (at, e) in (0..VOICES).flat_map(|v| with_onsets(s.voice(staff(part), m, v))) {
                out.extend(e.notes.iter().map(|n| (m, at, n.pitch, e.dur.len(), n.tie)));
            }
        }
        // What both play is on the page once.
        out.sort_by_key(|n| (n.0, n.1, n.2.midi(), n.3, n.4));
        out.dedup();
        out
    };
    let s = demo();
    let c = s.condensed(&[], &[]);
    let pairs = s.pairs();
    assert!(!pairs.is_empty());
    for ((a, b), shared) in pairs.iter().zip(&c.shared) {
        assert_eq!(notes(&s, &[*a, *b]), notes(&c.score, &[shared.at, shared.at + 1, shared.at + 2]));
    }
    assert_eq!(from_json(&to_json(&c.score)).unwrap(), c.score);
}
