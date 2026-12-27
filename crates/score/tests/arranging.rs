//! Chords shared out among players, and lines gathered on one staff.

use score::*;

fn staff(part: usize) -> StaffId {
    StaffId { part, staff: 0 }
}

/// Voices of violin parts, by measure: notes as `C4 E4:h`, `r:q` for rests, `~` after a tied chord
/// and parentheses around slurs, with quarters where nothing is said.
fn quartet(staves: &[&[&[&str]]]) -> Score {
    let measures = staves[0][0].len();
    let players = staves.iter().map(|_| instrument("violin").unwrap()).collect();
    let mut s = Score::new("", players, measures, TimeSig::new(4, 4), Key::new(0));
    for (p, voices) in staves.iter().enumerate() {
        for (v, bars) in voices.iter().enumerate() {
            for (m, bar) in bars.iter().enumerate() {
                s.parts[p].staves[0].measures[m].voices[v] = bar.split_whitespace().map(event).collect();
            }
        }
    }
    s
}

fn event(word: &str) -> Event {
    let (start, end) = (word.starts_with('('), word.ends_with(')'));
    let (notes, dur) = word.trim_matches(['(', ')']).split_once(':').unwrap_or((word.trim_matches(['(', ')']), "q"));
    let base = match dur {
        "w" => Base::Whole,
        "h" => Base::Half,
        "q" => Base::Quarter,
        _ => Base::Eighth,
    };
    let tied = notes.ends_with('~');
    let notes = notes.trim_end_matches('~');
    let dur = Dur::new(base);
    if notes == "r" {
        return Event::rest(dur);
    }
    let one = |n: &str| Note { tie: tied, ..Note::new(n.parse().unwrap()) };
    Event { slur_start: start, slur_end: end, ..Event::chord(dur, notes.split('+').map(one).collect()) }
}

fn said(events: &[Event]) -> String {
    let one = |e: &Event| {
        let dur = match e.dur.base {
            Base::Whole => ":w",
            Base::Half => ":h",
            Base::Quarter => "",
            _ => ":e",
        };
        let notes: Vec<String> = e.notes.iter().map(|n| n.pitch.to_string()).collect();
        let tie = if e.notes.iter().any(|n| n.tie) { "~" } else { "" };
        let notes = if notes.is_empty() { "r".into() } else { notes.join("+") };
        format!("{}{notes}{tie}{}{dur}{}", if e.slur_start { "(" } else { "" }, if e.dur.dots > 0 { "." } else { "" }, if e.slur_end { ")" } else { "" })
    };
    events.iter().map(one).collect::<Vec<_>>().join(" ")
}

/// What so many staves get of it: for each, its voices by measure.
fn arranged(s: &Score, staves: usize) -> Vec<Vec<Vec<String>>> {
    let all: Vec<StaffId> = s.staff_ids().collect();
    let (clips, lost) = s.copy(&all, 0..s.measures.len()).arranged(staves);
    assert_eq!((clips.len(), lost), (staves, 0));
    let players = vec![instrument("violin").unwrap(); staves];
    let mut doc = Document::new(Score::new("", players, s.measures.len(), TimeSig::new(4, 4), Key::new(0)));
    doc.edit(|t| clips.iter().enumerate().for_each(|(i, c)| assert_eq!(t.paste(c, staff(i), 0), s.measures.len())));
    let d = doc.score();
    for (_, m) in (0..staves).flat_map(|p| (0..s.measures.len()).map(move |m| (p, m))) {
        for v in 0..VOICES {
            let v = d.voice(staff(0), m, v);
            assert!(v.is_empty() || v.iter().map(|e| e.dur.len()).sum::<Frac>() == d.measures[m].len());
        }
    }
    let voices = |p, m| (0..VOICES).map(|v| said(d.voice(staff(p), m, v))).filter(|v| !v.is_empty()).collect();
    (0..staves).map(|p| (0..s.measures.len()).map(|m| voices(p, m)).collect()).collect()
}

fn flat(all: Vec<Vec<Vec<String>>>) -> Vec<String> {
    all.into_iter().map(|staff| staff.into_iter().map(|m| m.join(" / ")).collect::<Vec<_>>().join(" | ")).collect()
}

#[test]
fn chords_are_shared_out_from_the_highest_note() {
    let s = quartet(&[&[&["(C4+E4+G4:h C4+E4+A4~:h", "C4+E4+A4 r B3:h)"]]]);
    assert_eq!(flat(arranged(&s, 3)), ["(G4:h A4~:h | A4 r B3:h)", "(E4:h E4~:h | E4 r B3:h)", "(C4:h C4~:h | C4 r B3:h)"]);
    // Two have to do with it: the lower one plays two notes, and five double.
    assert_eq!(flat(arranged(&s, 2)), ["(G4:h A4~:h | A4 r B3:h)", "(C4+E4:h C4+E4~:h | C4+E4 r B3:h)"]);
    let five = flat(arranged(&s, 5));
    assert_eq!([five[0].clone(), five[4].clone()], ["(G4:h A4~:h | A4 r B3:h)", "(C4:h C4~:h | C4 r B3:h)"]);
}

#[test]
fn a_thicker_line_gets_more_players() {
    let s = quartet(&[&[&["G5:h F5:h"], &["C4+E4:h D4+F4:h"]]]);
    assert_eq!(flat(arranged(&s, 3)), ["G5:h F5:h", "E4:h F4:h", "C4:h D4:h"]);
}

#[test]
fn lines_that_move_together_become_chords() {
    let s = quartet(&[&[&["G5:h r:h", "(E5 D5) C5:h"]], &[&["E5:h C5:h", "(C5 B4) C5:h"]], &[&["r:h C4:h", "r:w"]]]);
    assert_eq!(flat(arranged(&s, 1)), ["E5+G5:h C4+C5:h | (C5+E5 B4+D5) C5:h"]);
}

#[test]
fn two_that_move_apart_are_two_voices() {
    let s = quartet(&[&[&["G5:h A5:h"]], &[&["C4 D4 E4 F4"]]]);
    assert_eq!(flat(arranged(&s, 1)), ["G5:h A5:h / C4 D4 E4 F4"]);
    // Also where they would fit for once, if something is held over the barline.
    let s = quartet(&[&[&["G5:h A5~:h", "A5:w", "G5:w"]], &[&["C4 D4 E4 F4", "C4:w", "C4:w"]]]);
    assert_eq!(flat(arranged(&s, 1)), ["G5:h A5~:h / C4 D4 E4 F4 | A5:w / C4:w | C4+G5:w"]);
}

#[test]
fn more_than_two_voices_are_made_two_with_ties() {
    let s = quartet(&[&[&["G5:w"]], &[&["C5:h D5:h"]], &[&["C4 D4 E4 F4"]]]);
    assert_eq!(flat(arranged(&s, 1)), ["G5:w / C4+C5~ D4+C5 E4+D5~ F4+D5"]);
}

#[test]
fn neighbors_share_a_staff_when_there_are_fewer_staves() {
    let s = quartet(&[&[&["G5:w"]], &[&["E5:w"]], &[&["C5:w"]], &[&["C4:w"]]]);
    assert_eq!(flat(arranged(&s, 2)), ["E5+G5:w", "C4+C5:w"]);
    assert_eq!(flat(arranged(&s, 4)), ["G5:w", "E5:w", "C5:w", "C4:w"]);
}

#[test]
fn marks_go_with_the_notes_and_chord_symbols_to_one_player() {
    let mut doc = Document::new(quartet(&[&[&["C4+E4:w"]]]));
    let mark = |kind| Direction { at: Frac::ZERO, kind, above: true, moved: Moved::default() };
    doc.edit(|t| {
        t.add_direction(staff(0), 0, mark(DirectionKind::Dynamic(Dynamic::F)));
        t.add_direction(staff(0), 0, mark(DirectionKind::Chord("C".parse().unwrap())));
    });
    let (clips, _) = doc.score().copy(&[staff(0)], 0..1).arranged(2);
    let mut out = Document::new(quartet(&[&[&["r:w"]], &[&["r:w"]]]));
    out.edit(|t| clips.iter().enumerate().for_each(|(i, c)| assert_eq!(t.paste(c, staff(i), 0), 1)));
    let marks = |p| out.score().staff_measure(staff(p), 0).directions.len();
    assert_eq!((marks(0), marks(1)), (2, 1));
    // And back on one staff, each mark is there once.
    let (clips, _) = out.score().copy(&[staff(0), staff(1)], 0..1).arranged(1);
    doc.edit(|t| t.paste(&clips[0], staff(0), 0));
    assert_eq!(doc.score().staff_measure(staff(0), 0).directions.len(), 2);
}

#[test]
fn silence_can_be_shared_too() {
    let s = quartet(&[&[&["r:w"]], &[&["r:w"]]]);
    assert_eq!(flat(arranged(&s, 3)), ["", "", ""]);
}

#[test]
fn a_harmonic_goes_to_one_player_whole() {
    let mut s = quartet(&[&[&["C4+F4+A4:w"]]]);
    s.parts[0].staves[0].measures[0].voices[0][0].notes[1].head = Head::Diamond;
    assert_eq!(flat(arranged(&s, 2)), ["A4:w", "C4+F4:w"]);
}
