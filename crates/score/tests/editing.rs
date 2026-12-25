//! Drives the model the way the app does: through `Document`.

use score::*;

const V1: StaffId = StaffId { part: 0, staff: 0 };

fn doc(measures: usize, time: (u8, u8)) -> Document {
    let i = vec![instrument("violin").unwrap(), instrument("clarinet-bb").unwrap()];
    Document::new(Score::new("Test", i, measures, TimeSig::new(time.0, time.1), Key::new(0)))
}
fn at(measure: usize, n: i64, d: i64) -> Loc {
    Loc { staff: V1, measure, voice: 0, at: Frac::new(n, d) }
}
fn p(s: &str) -> Pitch {
    s.parse().unwrap()
}
fn d(s: &str) -> Dur {
    s.parse().unwrap()
}
/// `C4 1/4~ | r 1/2` style rendering of a voice.
fn show(doc: &Document, staff: StaffId, voice: usize) -> String {
    let s = doc.score();
    s.check().unwrap();
    (0..s.measures.len())
        .map(|m| {
            let v = s.voice(staff, m, voice);
            if v.is_empty() {
                return "-".to_string();
            }
            v.iter()
                .map(|e| {
                    let notes: Vec<String> = e
                        .notes
                        .iter()
                        .map(|n| format!("{}{}", n.pitch, if n.tie { "~" } else { "" }))
                        .collect();
                    format!("{} {}", if notes.is_empty() { "r".into() } else { notes.join("+") }, e.dur)
                })
                .collect::<Vec<_>>()
                .join(", ")
        })
        .collect::<Vec<_>>()
        .join(" | ")
}

#[test]
fn entering_a_note_fills_the_rest_of_the_measure_with_rests() {
    let mut doc = doc(1, (4, 4));
    let next = doc.edit(|t| t.enter(at(0, 1, 4), d("1/8"), &[p("A4")]));
    assert_eq!(next, Some(at(0, 3, 8)));
    assert_eq!(show(&doc, V1, 0), "r 1/4, A4 1/8, r 1/8, r 1/2");
}

#[test]
fn a_note_longer_than_the_measure_is_tied_over_the_barline() {
    let mut doc = doc(2, (4, 4));
    let next = doc.edit(|t| t.enter(at(0, 3, 4), d("1/2."), &[p("C5")]));
    assert_eq!(show(&doc, V1, 0), "r 1/2, r 1/4, C5~ 1/4 | C5 1/2, r 1/2");
    assert_eq!(next, Some(at(1, 1, 2)));
}

#[test]
fn entering_past_the_end_adds_a_measure_and_keeps_the_final_barline_last() {
    let mut doc = doc(1, (4, 4));
    doc.edit(|t| t.enter(at(0, 3, 4), d("1/2"), &[p("C5")]));
    assert_eq!(doc.score().measures.len(), 2);
    assert_eq!(doc.score().measures[0].barline, Barline::Single);
    assert_eq!(doc.score().measures[1].barline, Barline::Final);
    doc.undo();
    assert_eq!(doc.score().measures.len(), 1);
    assert_eq!(doc.score().measures[0].barline, Barline::Final);
}

#[test]
fn overwriting_shortens_the_earlier_note() {
    let mut doc = doc(1, (4, 4));
    doc.edit(|t| t.enter(at(0, 0, 1), d("1/1"), &[p("C5")]));
    doc.edit(|t| t.enter(at(0, 3, 8), d("1/4"), &[p("D5")]));
    assert_eq!(show(&doc, V1, 0), "C5 1/4., D5 1/4, r 1/8, r 1/4");
}

#[test]
fn triplets_open_a_group_and_then_fill_it() {
    let mut doc = doc(1, (4, 4));
    let t8 = d("1/8:3/2");
    let next = doc.edit(|t| t.enter(at(0, 1, 4), t8, &[p("C5")])).unwrap();
    assert_eq!(show(&doc, V1, 0), "r 1/4, C5 1/8:3/2, r 1/8:3/2, r 1/8:3/2, r 1/2");
    // A plain eighth inside the group joins it.
    let next = doc.edit(|t| t.enter(next, d("1/8"), &[p("D5")])).unwrap();
    let next = doc.edit(|t| t.enter(next, t8, &[p("E5")])).unwrap();
    assert_eq!(show(&doc, V1, 0), "r 1/4, C5 1/8:3/2, D5 1/8:3/2, E5 1/8:3/2, r 1/2");
    assert_eq!(next, at(0, 1, 2));
    // A plain value over the start replaces the whole group rather than cutting it.
    doc.edit(|t| t.enter(at(0, 1, 4), d("1/8"), &[p("G5")]));
    assert_eq!(show(&doc, V1, 0), "r 1/4, G5 1/8, r 1/8, r 1/2");
}

#[test]
fn a_triplet_that_does_not_fit_is_refused() {
    let mut doc = doc(1, (4, 4));
    assert_eq!(doc.edit(|t| t.enter(at(0, 3, 4), d("1/4:3/2"), &[p("C5")])), None);
    assert_eq!(show(&doc, V1, 0), "-");
    assert!(!doc.can_undo());
}

#[test]
fn compound_time_rests_show_the_beat() {
    let mut doc = doc(1, (6, 8));
    doc.edit(|t| t.enter(at(0, 0, 1), d("1/8"), &[p("C5")]));
    assert_eq!(show(&doc, V1, 0), "C5 1/8, r 1/8, r 1/8, r 1/4.");
}

#[test]
fn changing_the_time_signature_moves_barlines_through_the_music() {
    let mut doc = doc(2, (4, 4));
    doc.edit(|t| {
        let l = t.enter(at(0, 0, 1), d("1/2"), &[p("C5")])?;
        let l = t.enter(l, d("1/2"), &[p("D5")])?;
        t.enter(l, d("1/1"), &[p("E5")])
    });
    let before = doc.score().clone();
    assert!(doc.edit(|t| t.set_time(0, TimeSig::new(3, 4))));
    assert_eq!(show(&doc, V1, 0), "C5 1/2, D5~ 1/4 | D5 1/4, E5~ 1/2 | E5 1/2, r 1/4");
    assert_eq!(doc.score().measures.last().unwrap().barline, Barline::Final);
    doc.undo();
    assert_eq!(*doc.score(), before);
}

#[test]
fn deleting_the_target_of_a_tie_removes_the_tie() {
    let mut doc = doc(2, (4, 4));
    doc.edit(|t| t.enter(at(0, 1, 2), d("1/1"), &[p("C5")]));
    doc.edit(|t| t.delete(at(1, 0, 1)));
    assert_eq!(show(&doc, V1, 0), "r 1/2, C5 1/2 | -");
}

#[test]
fn repitching_a_tied_note_moves_the_whole_chain() {
    let mut doc = doc(2, (4, 4));
    doc.edit(|t| t.enter(at(0, 1, 2), d("1/1"), &[p("C5")]));
    doc.edit(|t| t.repitch(at(0, 1, 2), p("C5"), p("D5")));
    assert_eq!(show(&doc, V1, 0), "r 1/2, D5~ 1/2 | D5 1/2, r 1/2");
}

#[test]
fn undo_and_redo_round_trip_a_long_session() {
    let mut doc = doc(4, (4, 4));
    let mut states = vec![doc.score().clone()];
    let step = |doc: &mut Document, f: &dyn Fn(&mut Tx), states: &mut Vec<Score>| {
        doc.edit(|t| f(t));
        states.push(doc.score().clone());
    };
    step(&mut doc, &|t| { t.enter(at(0, 0, 1), d("1/4."), &[p("C5"), p("E5")]); }, &mut states);
    step(&mut doc, &|t| { t.enter(at(0, 3, 8), d("1/8"), &[p("F#5")]); }, &mut states);
    step(&mut doc, &|t| { t.toggle_slur(at(0, 0, 1), at(0, 3, 8)); }, &mut states);
    step(&mut doc, &|t| t.set_key(1, Key::new(-3)), &mut states);
    step(&mut doc, &|t| t.insert_part(1, instrument("harp").unwrap()), &mut states);
    step(&mut doc, &|t| t.insert_measures(1, 2), &mut states);
    step(&mut doc, &|t| { t.set_time(0, TimeSig::new(5, 8)); }, &mut states);
    step(&mut doc, &|t| t.move_part(0, 2), &mut states);
    step(&mut doc, &|t| t.remove_measures(0..3), &mut states);
    for s in states.iter().rev().skip(1) {
        assert!(doc.undo());
        assert_eq!(doc.score(), s);
        doc.score().check().unwrap();
        assert_eq!(doc.revs().len(), s.measures.len());
    }
    for s in &states[1..] {
        assert!(doc.redo());
        assert_eq!(doc.score(), s);
    }
}

#[test]
fn only_touched_measures_get_new_revisions() {
    let mut doc = doc(5, (4, 4));
    let before = doc.revs().to_vec();
    doc.edit(|t| t.enter(at(2, 0, 1), d("1/4"), &[p("C5")]));
    let changed: Vec<usize> = (0..5).filter(|m| doc.revs()[*m] != before[*m]).collect();
    assert_eq!(changed, [2]);
}

#[test]
fn transposing_instruments_read_a_different_key() {
    let doc = doc(1, (4, 4));
    let (key, by) = doc.score().written_key(1, 0, false);
    assert_eq!(key, Key::new(2));
    assert_eq!(p("Bb4").transpose(by), p("C5"));
    assert_eq!(doc.score().written_key(1, 0, true).0, Key::new(0));
    // B major would give a B flat clarinet nine sharps... C sharp has seven, D flat five.
    let (key, by) = Key::new(6).transpose(Interval::new(1, 2));
    assert_eq!(key, Key::new(-4));
    assert_eq!(p("F#4").transpose(by), p("Ab4"));
}

#[test]
fn accidentals_carry_through_the_measure() {
    let mut doc = doc(1, (4, 4));
    doc.edit(|t| t.enter(at(0, 0, 1), d("1/4"), &[p("F#5")]));
    let line = p("F5").diatonic();
    assert_eq!(doc.score().implied_alter(at(0, 1, 4), line, true), 1);
    assert_eq!(doc.score().implied_alter(at(0, 0, 1), line, true), 0);
}

#[test]
fn midi_notes_are_spelled_for_the_key() {
    for (midi, fifths, want) in [
        (61, 2, "C#4"), (61, -4, "Db4"), (66, 0, "F#4"), (70, 0, "Bb4"), (71, -6, "Cb5"),
        (60, 7, "B#3"), (60, 0, "C4"),
    ] {
        assert_eq!(Pitch::from_midi(midi, Key::new(fifths)), p(want), "{midi} in {fifths}");
    }
}

#[test]
fn pasting_between_instruments_keeps_the_sounding_pitch() {
    let mut doc = doc(3, (4, 4));
    doc.edit(|t| t.enter(at(0, 1, 2), d("1/1"), &[p("Bb4")]));
    let clip = doc.score().copy(&[V1], 0..2);
    let cl = StaffId { part: 1, staff: 0 };
    assert_eq!(doc.edit(|t| t.paste(&clip, cl, 1)), 2);
    assert_eq!(show(&doc, cl, 0), "- | r 1/2, Bb4~ 1/2 | Bb4 1/2, r 1/2");
}

#[test]
fn files_round_trip() {
    let mut doc = doc(2, (3, 4));
    doc.edit(|t| {
        t.enter(at(0, 0, 1), d("1/8:3/2"), &[p("C#5"), p("Gb5")]);
        t.set_dynamic(at(0, 0, 1), Some(Dynamic::Ff));
        t.set_clef(V1, 1, Some(Clef::Alto));
        t.set_info(0, |i| i.tempo = Some(Tempo { text: "Allegro".into(), quarters: 132.0 }));
    });
    let json = to_json(doc.score());
    assert_eq!(from_json(&json).unwrap(), *doc.score());
}

#[test]
fn malformed_files_are_rejected_not_trusted() {
    let good = to_json(doc(2, (4, 4)).score());
    for (from, to) in [
        (r#""beats":4"#, r#""beats":0"#),
        (r#""unit":4"#, r#""unit":3"#),
        (r#""key":0"#, r#""key":99"#),
        (r#""version":1"#, r#""version":2"#),
        (r#""format":"fullscore""#, r#""format":"other""#),
        (r#""measures":[{},{}]"#, r#""measures":[{}]"#),
        (r#""measures":[{},{}]"#, r#""measures":[{"voices":[[{"dur":"1/4"}],[]]},{}]"#),
    ] {
        assert!(good.contains(from), "{from}");
        assert!(from_json(&good.replacen(from, to, 1)).is_err(), "{to}");
    }
}

#[test]
fn the_demo_is_well_formed() {
    demo().check().unwrap();
}
