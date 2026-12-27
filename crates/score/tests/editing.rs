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
fn slurs_between_staves_keep_to_their_notes() {
    let mut doc = Document::new(Score::new("", vec![instrument("piano").unwrap()], 2, TimeSig::new(4, 4), Key::new(0)));
    let on = |staff, measure, q| Loc { staff: StaffId { part: 0, staff }, measure, voice: 0, at: Frac::new(q, 4) };
    let (from, to) = (on(1, 0, 3), on(0, 1, 1));
    for (l, n) in [(from, "C3"), (to, "C5"), (on(0, 1, 0), "B4")] {
        doc.edit(|t| t.enter(l, d("1/4"), &[p(n)]));
    }
    assert!(!doc.edit(|t| t.toggle_leap(to, from)));
    assert!(doc.edit(|t| t.toggle_leap(from, to)));
    assert_eq!(doc.score().leaps(0), [(from, to)]);
    let s = doc.score();
    assert_eq!(from_json(&to_json(s)).unwrap(), *s);

    // Measures between make it longer, and without them it is as it was.
    doc.edit(|t| t.insert_measures(1, 2));
    assert_eq!(doc.score().leaps(0), [(from, on(0, 3, 1))]);
    doc.edit(|t| t.remove_measures(1..3));
    assert_eq!(doc.score().leaps(0), [(from, to)]);

    // Without its last note it ends on the one before, and without its first it goes.
    doc.edit(|t| t.delete(to));
    assert_eq!(doc.score().leaps(0), [(from, on(0, 1, 0))]);
    doc.edit(|t| t.delete(from));
    assert_eq!(doc.score().leaps(0), []);
    doc.score().check().unwrap();
}

#[test]
fn accidentals_remind_when_asked_to() {
    let mut doc = doc(2, (4, 4));
    let mut l = at(0, 0, 1);
    for n in ["F#5", "F5", "F4", "F#5"] {
        l = doc.edit(|t| t.enter(l, d("1/4"), &[p(n)])).unwrap();
    }
    for n in ["F5", "F5"] {
        l = doc.edit(|t| t.enter(l, d("1/4"), &[p(n)])).unwrap();
    }
    let signs = |doc: &Document, m: usize| doc.score().read(V1, m, false).iter().map(|r| match r.sign { None => '-', Some(false) => 'x', Some(true) => '(' }).collect::<String>();
    assert_eq!((signs(&doc, 0), signs(&doc, 1)), ("xx-x".into(), "--".into()));

    // By itself: after the barline, and once only.
    doc.edit(|t| t.set_style(Style { remind: true, ..Style::default() }));
    assert_eq!((signs(&doc, 0), signs(&doc, 1)), ("xx-x".into(), "x-".into()));
    doc.undo();

    // On one note, until its pitch changes.
    assert!(doc.edit(|t| t.set_reminder(at(1, 0, 1), None, p("F5"), Reminder::Bracketed)));
    assert_eq!(signs(&doc, 1), "(-");
    let s = doc.score();
    assert_eq!(from_json(&to_json(s)).unwrap(), *s);
    doc.edit(|t| t.repitch(at(1, 0, 1), p("F5"), p("G5")));
    assert_eq!(signs(&doc, 1), "--");
}

#[test]
fn a_reminder_stays_on_the_first_of_tied_notes() {
    let mut doc = doc(2, (4, 4));
    doc.edit(|t| t.enter(at(0, 0, 1), d("1/1"), &[p("C5")]));
    doc.edit(|t| t.set_reminder(at(0, 0, 1), None, p("C5"), Reminder::Shown));
    assert!(doc.edit(|t| t.set_time(0, TimeSig::new(3, 4))));
    assert_eq!(show(&doc, V1, 0), "C5~ 1/2. | C5 1/4, r 1/4, r 1/4 | -");
    let with = |m| doc.score().voice(V1, m, 0)[0].notes[0].reminder;
    assert_eq!((with(0), with(1)), (Reminder::Shown, Reminder::None));
}

#[test]
fn an_altered_note_in_another_octave_can_be_reminded_of() {
    let mut doc = doc(1, (4, 4));
    let l = doc.edit(|t| t.enter(at(0, 0, 1), d("1/4"), &[p("Bb4")])).unwrap();
    doc.edit(|t| t.enter(l, d("1/4"), &[p("B5")]));
    let last = |doc: &Document| doc.score().read(V1, 0, false)[1];
    assert_eq!((last(&doc).needed, last(&doc).sign), (false, None));
    doc.edit(|t| t.set_style(Style { remind: true, ..Style::default() }));
    assert_eq!((last(&doc).needed, last(&doc).sign), (false, Some(false)));
}

#[test]
fn uneven_measures_show_their_groups() {
    let grouped = |g: &str| TimeSig::new(5, 8).grouped(g.parse().unwrap(), false);
    let mut doc = doc(2, (5, 8));
    doc.edit(|t| t.enter(at(0, 0, 1), d("1/8"), &[p("C5")]));
    assert_eq!(show(&doc, V1, 0), "C5 1/8, r 1/8, r 1/8, r 1/4 | -");
    let before = doc.score().clone();

    // Dividing it another way leaves the music alone.
    assert!(doc.edit(|t| t.set_time(0, grouped("2+3").unwrap())));
    assert_eq!(show(&doc, V1, 0), "C5 1/8, r 1/8, r 1/8, r 1/4 | -");
    doc.edit(|t| t.enter(at(1, 0, 1), d("1/8"), &[p("C5")]));
    assert_eq!(show(&doc, V1, 0), "C5 1/8, r 1/8, r 1/8, r 1/4 | C5 1/8, r 1/8, r 1/4.");
    doc.undo();
    doc.undo();
    assert_eq!(*doc.score(), before);

    assert_eq!(grouped("3+3"), None);
    assert_eq!("3+0+2".parse::<Groups>(), Err(()));
    assert_eq!(TimeSig::new(3, 4).symbol(), None);
}

#[test]
fn time_signatures_are_kept_as_they_are_written() {
    let groups = "3+2+2".parse().unwrap();
    for t in [TimeSig::new(4, 4).symbol(), TimeSig::new(2, 2).symbol(), TimeSig::new(7, 8).grouped(groups, true), TimeSig::new(7, 8).grouped(groups, false)] {
        let s = Score::new("", vec![instrument("violin").unwrap()], 1, t.unwrap(), Key::new(0));
        assert_eq!(from_json(&to_json(&s)).unwrap(), s);
    }
    let s = to_json(&Score::new("", vec![instrument("violin").unwrap()], 1, TimeSig::new(3, 4).grouped("2+1".parse().unwrap(), true).unwrap(), Key::new(0)));
    assert!(from_json(&s.replace("sum", "symbol")).is_err());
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
    assert_eq!(doc.score().implied_alter(at(0, 1, 4), None, line, true), 1);
    assert_eq!(doc.score().implied_alter(at(0, 0, 1), None, line, true), 0);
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
        t.set_clef_from(V1, 1, Frac::new(1, 4), Clef::Treble);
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
        (r#""version":28"#, r#""version":29"#),
        (r#""format":"fullscore""#, r#""format":"other""#),
        (r#""key":0"#, r#""key":0,"fermata":"staccato""#),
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

fn hairpin(at: Frac, len: Frac) -> Direction {
    Direction::new(at, DirectionKind::Hairpin { words: None, shape: Hairpin::Crescendo, len })
}
fn text(at: Frac, s: &str) -> Direction {
    Direction::new(at, DirectionKind::Technique(s.into()))
}
/// `measure:offset what` for every mark on a staff.
fn marks(doc: &Document) -> Vec<String> {
    let s = doc.score();
    s.check().unwrap();
    let show = |m: usize, d: &Direction| match &d.kind {
        DirectionKind::Dynamic(k) => format!("{m}:{} {}", d.at, k.name()),
        DirectionKind::Hairpin { len, .. } => format!("{m}:{} < {len}", d.at),
        DirectionKind::Technique(t) | DirectionKind::Expression(t) => format!("{m}:{} {t}", d.at),
        DirectionKind::Chord(h) => format!("{m}:{} {h}", d.at),
        DirectionKind::Pedal { len } => format!("{m}:{} P {len}", d.at),
        DirectionKind::Octave { octaves, len } => format!("{m}:{} {octaves} {len}", d.at),
    };
    (0..s.measures.len())
        .flat_map(|m| s.staff_measure(V1, m).directions.iter().map(move |d| show(m, d)))
        .collect()
}

#[test]
fn a_hairpin_replaces_those_it_overlaps_but_not_those_it_touches() {
    let mut doc = doc(3, (4, 4));
    let f = Frac::new;
    doc.edit(|t| {
        t.add_direction(V1, 0, hairpin(f(1, 2), f(1, 1)));
        t.add_direction(V1, 1, hairpin(f(1, 2), f(1, 2)));
    });
    assert_eq!(marks(&doc), ["0:1/2 < 1/1", "1:1/2 < 1/2"]);
    doc.edit(|t| t.add_direction(V1, 1, hairpin(f(1, 4), f(1, 4))));
    assert_eq!(marks(&doc), ["1:1/4 < 1/4", "1:1/2 < 1/2"]);
    doc.undo();
    assert_eq!(marks(&doc), ["0:1/2 < 1/1", "1:1/2 < 1/2"]);
}

#[test]
fn a_hairpin_keeps_its_ends_when_measures_come_and_go_beneath_it() {
    let mut doc = doc(4, (4, 4));
    let f = Frac::new;
    doc.edit(|t| t.add_direction(V1, 0, hairpin(f(1, 2), f(3, 2))));
    let before = doc.score().clone();
    doc.edit(|t| t.insert_measures(1, 2));
    assert_eq!(marks(&doc), ["0:1/2 < 7/2"]);
    doc.edit(|t| t.remove_measures(1..3));
    assert_eq!(doc.score(), &before);
    // Losing the end cuts it short; what begins after it does not matter.
    doc.edit(|t| t.remove_measures(1..3));
    assert_eq!(marks(&doc), ["0:1/2 < 1/2"]);
}

#[test]
fn marks_keep_their_moment_when_the_time_signature_changes() {
    let mut doc = doc(3, (4, 4));
    let f = Frac::new;
    doc.edit(|t| {
        t.add_direction(V1, 0, text(f(3, 4), "pizz."));
        t.add_direction(V1, 1, text(f(0, 1), "arco"));
        t.add_direction(V1, 1, hairpin(f(1, 2), f(3, 4)));
    });
    let before = doc.score().clone();
    assert!(doc.edit(|t| t.set_time(0, TimeSig::new(3, 4))));
    assert_eq!(marks(&doc), ["1:0/1 pizz.", "1:1/4 arco", "2:0/1 < 3/4"]);
    doc.undo();
    assert_eq!(doc.score(), &before);
}

#[test]
fn copying_and_clearing_measures_takes_their_marks_along() {
    let mut doc = doc(2, (4, 4));
    doc.edit(|t| t.add_direction(V1, 0, text(Frac::ZERO, "div.")));
    let clip = doc.score().copy(&[V1], 0..1);
    doc.edit(|t| t.paste(&clip, V1, 1));
    assert_eq!(marks(&doc), ["0:0/1 div.", "1:0/1 div."]);
    doc.edit(|t| t.clear(&[V1], 0..1));
    assert_eq!(marks(&doc), ["1:0/1 div."]);
}

#[test]
fn two_notes_join_into_a_tremolo_and_part_again() {
    let mut doc = doc(1, (4, 4));
    doc.edit(|t| {
        t.enter(at(0, 0, 1), d("1/4"), &[p("C4")]);
        t.enter(at(0, 1, 4), d("1/4"), &[p("E4"), p("G4")]);
    });
    let apart = doc.score().clone();
    assert!(doc.edit(|t| t.join_tremolo(at(0, 0, 1), 3)));
    assert_eq!(show(&doc, V1, 0), "C4 1/2, r 1/2");
    let e = doc.score().event(at(0, 0, 1)).unwrap();
    assert_eq!((e.tremolo, e.alternate.len()), (3, 2));
    let json = to_json(doc.score());
    assert_eq!(from_json(&json).unwrap(), *doc.score());

    assert!(doc.edit(|t| t.part_tremolo(at(0, 0, 1))));
    assert_eq!(doc.score(), &apart);
    // Unequal lengths, and a pitch on both sides, cannot alternate.
    doc.edit(|t| t.enter(at(0, 1, 4), d("1/8"), &[p("E4")]));
    assert!(!doc.edit(|t| t.join_tremolo(at(0, 0, 1), 3)));
    doc.edit(|t| t.enter(at(0, 1, 4), d("1/4"), &[p("C4")]));
    assert!(!doc.edit(|t| t.join_tremolo(at(0, 0, 1), 3)));
}

#[test]
fn a_tremolo_goes_on_over_the_barline_and_ends_with_the_note() {
    let mut doc = doc(2, (4, 4));
    doc.edit(|t| {
        t.enter(at(0, 1, 2), d("1/4"), &[p("C4")]);
        t.set_tremolo(at(0, 1, 2), 3);
        t.retime(at(0, 1, 2), d("1/1"))
    });
    assert_eq!(show(&doc, V1, 0), "r 1/2, C4~ 1/2 | C4 1/2, r 1/2");
    let strokes = |m, n, d| doc.score().event(at(m, n, d)).unwrap().tremolo;
    assert_eq!((strokes(0, 1, 2), strokes(1, 0, 1), strokes(1, 1, 2)), (3, 3, 0));
    // Silencing the note silences the strokes, even with another note in the measure.
    doc.edit(|t| t.enter(at(0, 0, 1), d("1/4"), &[p("G4")]));
    doc.edit(|t| t.delete(at(0, 1, 2)));
    assert_eq!(doc.score().event(at(0, 1, 2)).unwrap().tremolo, 0);
}

#[test]
fn files_from_before_marks_still_open() {
    let plain = doc(3, (4, 4));
    let new = to_json(plain.score());
    for version in [r#""version":1"#, r#""version":2"#, r#""version":3"#, r#""version":4"#, r#""version":5"#, r#""version":6"#, r#""version":7"#, r#""version":8"#, r#""version":9"#] {
        let old = new.replacen(r#""version":28"#, version, 1);
        assert_ne!(old, new);
        assert_eq!(from_json(&old).unwrap(), *plain.score());
    }
}

#[test]
fn impossible_marks_in_a_file_are_refused() {
    let mut doc = doc(2, (4, 4));
    doc.edit(|t| {
        t.add_direction(V1, 0, hairpin(Frac::new(1, 2), Frac::new(3, 4)));
        t.enter(at(1, 0, 1), d("1/4"), &[p("C4")]);
        t.set_tremolo(at(1, 0, 1), 3);
    });
    let good = to_json(doc.score());
    from_json(&good).unwrap();
    for (from, to) in [
        (r#""at":"1/2""#, r#""at":"3/2""#),
        (r#""at":"1/2""#, r#""at":"-1/2""#),
        (r#""len":"3/4""#, r#""len":"0/1""#),
        (r#""tremolo":3"#, r#""tremolo":9"#),
    ] {
        assert!(good.contains(from), "{from}: {good}");
        assert!(from_json(&good.replacen(from, to, 1)).is_err(), "{to}");
    }
}

fn grace(dur: &str, pitches: &[&str]) -> Grace {
    Grace::new(d(dur), pitches.iter().map(|x| p(x)))
}
/// Pitches of the graces on one side of the event at a place.
fn graces(doc: &Document, loc: Loc, after: bool) -> Vec<String> {
    let name = |g: &Grace| g.pitches().map(|p| p.to_string()).collect::<Vec<_>>().join("+");
    doc.score().event(loc).unwrap().graces(after).notes.iter().map(name).collect()
}

#[test]
fn grace_notes_take_no_time_and_stay_with_their_note() {
    let mut doc = doc(2, (4, 4));
    doc.edit(|t| {
        t.enter(at(0, 1, 2), d("1/4"), &[p("C5")]);
        assert!(t.set_graces(at(0, 1, 2), false, |g| {
            g.notes = vec![grace("1/16", &["B4"]), grace("1/16", &["E5", "D5", "D5"])];
            g.slur = true;
        }));
        assert!(t.set_graces(at(0, 1, 2), true, |g| g.notes = vec![grace("1/16", &["B4"])]));
        // A rest has nothing to lead to.
        assert!(!t.set_graces(at(0, 0, 1), false, |g| g.notes = vec![grace("1/8", &["B4"])]));
    });
    assert_eq!(show(&doc, V1, 0), "r 1/2, C5 1/4, r 1/4 | -");
    assert_eq!(graces(&doc, at(0, 1, 2), false), ["B4", "D5+E5"]);
    assert_eq!(from_json(&to_json(doc.score())).unwrap(), *doc.score());

    // Made longer than the measure, the note is led to at its start and left at its end.
    doc.edit(|t| t.retime(at(0, 1, 2), d("1/1")));
    assert_eq!(show(&doc, V1, 0), "r 1/2, C5~ 1/2 | C5 1/2, r 1/2");
    assert_eq!((graces(&doc, at(0, 1, 2), false).len(), graces(&doc, at(0, 1, 2), true).len()), (2, 0));
    assert_eq!((graces(&doc, at(1, 0, 1), false).len(), graces(&doc, at(1, 0, 1), true).len()), (0, 1));
    doc.edit(|t| t.set_time(0, TimeSig::new(3, 4)));
    assert_eq!(show(&doc, V1, 0), "r 1/2, C5~ 1/4 | C5~ 1/4, C5 1/2 | -");
    assert_eq!((graces(&doc, at(0, 1, 2), false).len(), graces(&doc, at(1, 1, 4), true).len()), (2, 1));

    // Copies and transposition take them along; silence takes them away.
    let clip = doc.score().copy(&[V1], 0..1);
    doc.edit(|t| t.paste(&clip, StaffId { part: 1, staff: 0 }, 1));
    doc.edit(|t| t.transpose(&[V1], 0..2, Interval::new(1, 2)));
    assert_eq!(graces(&doc, at(0, 1, 2), false), ["C#5", "E5+F#5"]);
    assert_eq!(graces(&doc, Loc { staff: StaffId { part: 1, staff: 0 }, ..at(1, 1, 2) }, false), ["B4", "D5+E5"]);
    doc.edit(|t| {
        t.enter(at(0, 0, 1), d("1/4"), &[p("G4")]);
        t.delete(at(0, 1, 2));
    });
    assert!(graces(&doc, at(0, 1, 2), false).is_empty());
    doc.score().check().unwrap();
}

#[test]
fn grace_notes_can_be_changed_one_at_a_time() {
    let mut doc = doc(1, (4, 4));
    let first = GraceId { after: false, index: 0 };
    doc.edit(|t| {
        t.enter(at(0, 0, 1), d("1/4"), &[p("C5")]);
        t.set_graces(at(0, 0, 1), false, |g| {
            g.slash = true;
            g.notes = vec![grace("1/8", &["B4", "D5"])];
        });
        assert!(t.repitch_grace(at(0, 0, 1), first, p("D5"), p("A4")));
        assert!(!t.repitch_grace(at(0, 0, 1), first, p("A4"), p("B4")), "it has that already");
        assert!(!t.repitch_grace(at(0, 0, 1), GraceId { index: 1, ..first }, p("A4"), p("G4")));
    });
    assert_eq!(graces(&doc, at(0, 0, 1), false), ["A4+B4"]);
    // Taking the last one away leaves nothing of the group's marks.
    doc.edit(|t| t.set_graces(at(0, 0, 1), false, |g| g.notes[0].notes.clear()));
    assert_eq!(doc.score().event(at(0, 0, 1)).unwrap().before, Graces::default());
    doc.undo();
    assert_eq!(graces(&doc, at(0, 0, 1), false), ["A4+B4"]);
}

#[test]
fn grace_notes_share_accidentals_with_the_measure() {
    let mut doc = doc(1, (4, 4));
    doc.edit(|t| {
        t.enter(at(0, 0, 1), d("1/4"), &[p("G5")]);
        t.enter(at(0, 1, 4), d("1/4"), &[p("G5")]);
        t.set_graces(at(0, 0, 1), true, |g| g.notes = vec![grace("1/16", &["F#5"])]);
        t.set_graces(at(0, 1, 4), false, |g| g.notes = vec![grace("1/16", &["F5"]), grace("1/16", &["A5"])]);
    });
    let implied = |loc, grace: Option<(bool, usize)>| {
        let id = grace.map(|(after, index)| GraceId { after, index });
        doc.score().implied_alter(loc, id, p("F5").diatonic(), true)
    };
    assert_eq!(implied(at(0, 0, 1), None), 0);
    assert_eq!(implied(at(0, 0, 1), Some((true, 1))), 1);
    assert_eq!(implied(at(0, 1, 4), Some((false, 0))), 1);
    assert_eq!(implied(at(0, 1, 4), Some((false, 1))), 0);
    assert_eq!(implied(at(0, 1, 4), None), 0);
}

#[test]
fn impossible_grace_notes_in_a_file_are_refused() {
    let mut doc = doc(1, (4, 4));
    doc.edit(|t| {
        t.enter(at(0, 0, 1), d("1/4"), &[p("C5")]);
        t.set_graces(at(0, 0, 1), false, |g| g.notes = vec![grace("1/8", &["B4"])]);
    });
    let good = to_json(doc.score());
    for (from, to) in [
        (r#""pitches":["B4"]"#, r#""pitches":[]"#),
        (r#"{"dur":"1/8","pitches""#, r#"{"dur":"1/8:3/2","pitches""#),
        (r#""notes":[{"pitch":"C5"}],"#, ""),
    ] {
        assert!(good.contains(from), "{from}: {good}");
        assert!(from_json(&good.replacen(from, to, 1)).is_err(), "{to}");
    }
}

/// A violin and a kit.
fn with_kit(id: &str) -> Document {
    let i = vec![instrument("violin").unwrap(), instrument(id).unwrap()];
    Document::new(Score::new("", i, 2, TimeSig::new(4, 4), Key::new(2)))
}
const KIT: StaffId = StaffId { part: 1, staff: 0 };

#[test]
fn percussion_only_ever_holds_its_own_sounds() {
    let mut doc = with_kit("snare-drum");
    let on_kit = |m, n, d| Loc { staff: KIT, ..at(m, n, d) };
    doc.edit(|t| t.enter(on_kit(0, 0, 1), d("1/4"), &[p("B#4")]));
    // Whatever the note written, there is only one place for it here.
    doc.edit(|t| t.enter(on_kit(0, 1, 4), d("1/4"), &[p("F5"), p("C3")]));
    assert_eq!(show(&doc, KIT, 0), "B#4 1/4, B4 1/4, r 1/2 | -");
    // The other way round, a drum's place becomes an ordinary note.
    doc.edit(|t| t.enter(at(0, 0, 1), d("1/4"), &[p("F#5")]));
    assert_eq!(show(&doc, V1, 0), "F#5 1/4, r 1/4, r 1/2 | -");
    assert_eq!(doc.score().clef_at(KIT, 1), Clef::Percussion);
    assert_eq!(from_json(&to_json(doc.score())).unwrap(), *doc.score());
}

#[test]
fn a_percussionist_can_be_given_other_sounds() {
    let mut doc = with_kit("percussion");
    let loc = |m, n, d| Loc { staff: KIT, ..at(m, n, d) };
    // Snare and its rim, bass drum, triangle, and in the second measure a wood block.
    doc.edit(|t| {
        t.enter(loc(0, 0, 1), d("1/4"), &[p("C5"), p("F4")]);
        t.enter(loc(0, 1, 4), d("1/4"), &[p("C#5")]);
        t.enter(loc(0, 1, 2), d("1/2"), &[p("A5")]);
        t.enter(loc(1, 0, 1), d("1/1"), &[p("E5")]);
    });
    let before = doc.score().clone();
    let old = before.parts[1].instrument.clone();
    let mut new = old.clone();
    // The snare and the bass drum change places, the triangle goes, and a cowbell comes.
    new.kit.retain(|d| d.name != "Triangle");
    let which = |k: &Instrument, name: &str| k.kit.iter().position(|d| d.name == name).unwrap();
    let (snare, bass) = (which(&new, "Snare drum"), which(&new, "Bass drum"));
    (new.kit[snare].at, new.kit[bass].at) = (p("F4"), p("C5"));
    new.kit.push(Drum { name: "Cowbell".into(), at: p("A#5"), head: Head::Normal, key: 56 });
    let moved = [("C5", "F4"), ("F4", "C5"), ("C#5", "C#5"), ("E5", "E5")].map(|(a, b)| (p(a), p(b)));
    doc.edit(|t| t.set_kit(1, &old, new.clone(), &moved));
    assert_eq!(show(&doc, KIT, 0), "F4+C5 1/4, C#5 1/4, A#5 1/2 | E5 1/1");
    assert_eq!(doc.score().parts[1].instrument, new);
    assert_eq!(from_json(&to_json(doc.score())).unwrap(), *doc.score());
    doc.undo();
    assert_eq!(*doc.score(), before);
}

#[test]
fn other_sounds_are_for_wherever_the_instrument_is_played() {
    let mut doc = with_kit("snare-drum");
    let old = instrument("snare-drum").unwrap();
    let blocks = instrument("wood-block").unwrap();
    doc.edit(|t| {
        t.enter(Loc { staff: KIT, ..at(0, 0, 1) }, d("1/1"), &[p("B4")]);
        t.set_instrument(1, 1, blocks.clone());
        t.enter(Loc { staff: KIT, ..at(1, 0, 1) }, d("1/1"), &[p("A4")]);
    });
    let mut new = old.clone();
    new.kit[0].at = p("D5");
    doc.edit(|t| t.set_kit(1, &old, new.clone(), &[(p("B4"), p("D5"))]));
    assert_eq!(show(&doc, KIT, 0), "D5 1/1 | A4 1/1");
    assert_eq!((doc.score().parts[1].at(0), doc.score().parts[1].at(1)), (&new, &blocks));
}

#[test]
fn sounds_that_share_a_line_are_never_mixed_up() {
    let mut i = instrument("percussion").unwrap();
    let snare = i.kit[0].at;
    for _ in 0..3 {
        let at = i.free_place(snare.diatonic(), None).unwrap();
        assert!(i.drum(at).is_none() && at.diatonic() == snare.diatonic());
        i.kit.push(Drum { name: "Another".into(), at, head: Head::X, key: 40 });
    }
    // Five is all that one place can hold, but a sound that is there may stay.
    assert_eq!(i.free_place(snare.diatonic(), None), None);
    assert_eq!(i.free_place(snare.diatonic(), Some(0)), Some(snare));
    assert_eq!(i.free_place(snare.diatonic() + 40, None), None, "too far from the staff");
}

#[test]
fn a_staff_has_room_for_four_voices() {
    let mut doc = with_kit("snare-drum");
    let voices = ["E5", "C5", "A4", "F4"];
    for (voice, note) in voices.iter().enumerate() {
        doc.edit(|t| t.enter(Loc { voice, ..at(0, 0, 1) }, d("1/2"), &[p(note)]));
    }
    let got: Vec<String> = (0..VOICES).map(|v| show(&doc, V1, v)).collect();
    assert_eq!(got, voices.map(|n| format!("{n} 1/2, r 1/2 | -")));
    let text = to_json(doc.score());
    assert_eq!(from_json(&text).unwrap(), *doc.score());
    // No more than that, whatever a file says.
    let fifth = text.replacen(r#""voices":["#, r#""voices":[[],"#, 1);
    assert!(from_json(&fifth).is_err());
}

#[test]
fn files_from_when_there_were_two_voices_open() {
    let mut doc = with_kit("snare-drum");
    doc.edit(|t| t.enter(at(0, 0, 1), d("1/1"), &[p("E5")]));
    let text = to_json(doc.score());
    let one = r#""voices":[["#;
    assert_eq!(text.matches(one).count(), 1);
    // They always held both.
    let end = text.find("]]").expect("the end of the voices");
    let old = format!("{},[]{}", &text[..=end], &text[end + 1..]).replace(r#""version":28"#, r#""version":9"#);
    assert_eq!(from_json(&old).unwrap(), *doc.score());
}

#[test]
fn transposing_leaves_percussion_alone() {
    let mut doc = with_kit("percussion");
    doc.edit(|t| t.enter(at(0, 0, 1), d("1/1"), &[p("D5")]));
    doc.edit(|t| t.enter(Loc { staff: KIT, ..at(0, 0, 1) }, d("1/1"), &[p("F4"), p("C#5")]));
    let up = Interval { diatonic: 1, chromatic: 2 };
    doc.edit(|t| t.transpose(&[V1, KIT], 0..2, up));
    assert_eq!(show(&doc, V1, 0), "E5 1/1 | -");
    assert_eq!(show(&doc, KIT, 0), "F4+C#5 1/1 | -");
}

#[test]
fn impossible_percussion_in_a_file_is_refused() {
    let mut doc = with_kit("wood-block");
    doc.edit(|t| t.enter(Loc { staff: KIT, ..at(0, 0, 1) }, d("1/1"), &[p("C5")]));
    let good = to_json(doc.score());
    assert!(from_json(&good).is_ok());
    for (from, to) in [
        (r#""lines":1"#, r#""lines":3"#),
        (r#""key":76"#, r#""key":200"#),
        // Two sounds in one place, and a note where there are none.
        (r#""at":"A4""#, r#""at":"C5""#),
        (r#""pitch":"C5""#, r#""pitch":"C6""#),
    ] {
        assert!(good.contains(from), "{from} in {good}");
        assert!(from_json(&good.replacen(from, to, 1)).is_err(), "{to}");
    }
}

fn trill(above: Option<i8>) -> Option<Ornament> {
    Some(Ornament { above, line: true, ..Ornament::new(OrnamentKind::Trill) })
}

#[test]
fn an_ornament_uses_the_notes_of_the_key_unless_told_otherwise() {
    let mut doc = doc(2, (4, 4));
    doc.edit(|t| t.set_key(0, Key::new(1)));
    doc.edit(|t| t.enter(at(0, 0, 1), d("1/4"), &[p("G5")]));
    doc.edit(|t| t.enter(at(0, 1, 4), d("1/4"), &[p("C5"), p("E5")]));
    doc.edit(|t| t.set_ornament(at(0, 1, 4), Some(Ornament::new(OrnamentKind::Turn))));
    let near = |doc: &Document, above| doc.score().neighbour(at(0, 1, 4), above).unwrap();
    assert_eq!((near(&doc, true), near(&doc, false)), (p("F#5"), p("D5")));
    // An accidental earlier in the measure holds for ornaments too.
    doc.edit(|t| t.enter(at(0, 0, 1), d("1/4"), &[p("F5")]));
    assert_eq!(near(&doc, true), p("F5"));
    let turn = Ornament { above: Some(1), below: Some(-1), ..Ornament::new(OrnamentKind::Turn) };
    doc.edit(|t| t.set_ornament(at(0, 1, 4), Some(turn)));
    assert_eq!((near(&doc, true), near(&doc, false)), (p("F#5"), p("Db5")));
    // Rests have none, and a trill has no use for the note below.
    assert!(!doc.edit(|t| t.set_ornament(at(0, 1, 2), trill(None))));
    doc.edit(|t| t.set_ornament(at(0, 1, 4), Some(Ornament { kind: OrnamentKind::Trill, ..turn })));
    assert_eq!(doc.score().event(at(0, 1, 4)).unwrap().ornament.unwrap().below, None);
    assert_eq!(from_json(&to_json(doc.score())).unwrap(), *doc.score());
}

#[test]
fn ornaments_mean_the_same_after_their_note_moves() {
    let mut doc = doc(2, (4, 4));
    doc.edit(|t| t.enter(at(0, 0, 1), d("1/2"), &[p("C5")]));
    doc.edit(|t| t.set_ornament(at(0, 0, 1), trill(Some(-1))));
    let above = |doc: &Document| doc.score().event(at(0, 0, 1)).unwrap().ornament.unwrap().above;
    let near = |doc: &Document| doc.score().neighbour(at(0, 0, 1), true).unwrap();
    // C to D flat, up a whole tone, is D to E flat; and by a chromatic semitone, C sharp to D.
    doc.edit(|t| t.transpose(&[V1], 0..2, Interval::new(1, 2)));
    assert_eq!((near(&doc), above(&doc)), (p("Eb5"), Some(-1)));
    doc.undo();
    doc.edit(|t| t.transpose(&[V1], 0..2, Interval::new(0, 1)));
    assert_eq!((near(&doc), above(&doc)), (p("D5"), Some(0)));
    doc.undo();
    // Moved to where the key gives the same semitone, it needs no sign.
    doc.edit(|t| t.repitch(at(0, 0, 1), p("C5"), p("E5")));
    assert_eq!((near(&doc), above(&doc)), (p("F5"), None));
    doc.undo();
    // An accidental on the note itself leaves the one above alone.
    doc.edit(|t| t.repitch(at(0, 0, 1), p("C5"), p("Cb5")));
    assert_eq!(near(&doc), p("Db5"));
    // With another note on top, the sign has nothing to say.
    doc.edit(|t| t.toggle_pitch(at(0, 0, 1), p("G5")));
    assert_eq!((near(&doc), above(&doc)), (p("A5"), None));
}

#[test]
fn a_trill_goes_on_through_ties() {
    let mut doc = doc(3, (4, 4));
    doc.edit(|t| t.enter(at(0, 1, 2), d("1/2"), &[p("C5")]));
    let set = |t: &mut Tx| {
        t.set_ornament(at(0, 1, 2), trill(None));
        t.toggle_articulation(at(0, 1, 2), Articulation::Accent);
        t.toggle_articulation(at(0, 1, 2), Articulation::Breath);
    };
    doc.edit(set);
    doc.edit(|t| t.retime(at(0, 1, 2), d("1/1")));
    assert_eq!(show(&doc, V1, 0), "r 1/2, C5~ 1/2 | C5 1/2, r 1/2 | -");
    let s = doc.score();
    assert_eq!(s.held_to(at(0, 1, 2)), at(1, 0, 1));
    assert_eq!(s.trill_into(at(1, 0, 1)), Some(at(0, 1, 2)));
    assert_eq!((s.trill_into(at(0, 1, 2)), s.trill_into(at(1, 1, 2))), (None, None));
    // The sign and accent belong to the start, a breath to the end.
    let artics = |m, n, d| s.event(at(m, n, d)).unwrap().artics.clone();
    assert_eq!((artics(0, 1, 2), artics(1, 0, 1)), (vec![Articulation::Accent], vec![Articulation::Breath]));
    assert_eq!(s.event(at(1, 0, 1)).unwrap().ornament, None);
    // A new ornament on the tied note ends the first.
    doc.edit(|t| t.set_ornament(at(1, 0, 1), trill(None)));
    assert_eq!(doc.score().held_to(at(0, 1, 2)), at(0, 1, 2));
    assert_eq!(doc.score().trill_into(at(1, 0, 1)), None);
    // Deleting the note takes its signs along.
    doc.edit(|t| t.delete(at(1, 0, 1)));
    doc.score().check().unwrap();
}

#[test]
fn a_glissando_needs_a_note_to_go_to() {
    let mut doc = doc(2, (4, 4));
    doc.edit(|t| t.enter(at(0, 0, 1), d("1/1"), &[p("C5")]));
    assert!(!doc.edit(|t| t.set_gliss(at(0, 0, 1), true)));
    doc.edit(|t| t.enter(at(1, 0, 1), d("1/4"), &[p("C6")]));
    assert!(doc.edit(|t| t.set_gliss(at(0, 0, 1), true)));
    assert!(!doc.edit(|t| t.set_arpeggio(at(1, 1, 2), Some(Arpeggio::Up))));
    // It leaves from the end of what the note is written with.
    doc.edit(|t| t.set_time(0, TimeSig::new(3, 4)));
    let on = |doc: &Document| -> Vec<bool> { (0..2).flat_map(|m| doc.score().voice(V1, m, 0)).map(|e| e.gliss).collect() };
    assert_eq!(show(&doc, V1, 0), "C5~ 1/2. | C5 1/4, C6 1/4, r 1/4 | -");
    assert_eq!(on(&doc), [false, true, false, false]);
}

#[test]
fn impossible_ornaments_in_a_file_are_refused() {
    let mut doc = with_kit("snare-drum");
    let on_kit = Loc { staff: KIT, ..at(0, 0, 1) };
    doc.edit(|t| t.enter(on_kit, d("1/1"), &[p("B4")]));
    doc.edit(|t| t.set_ornament(on_kit, trill(Some(1))));
    // A roll has no note above.
    assert_eq!(doc.score().event(on_kit).unwrap().ornament, trill(None));
    let good = to_json(doc.score());
    assert!(from_json(&good).is_ok());
    let sign = r#"{"kind":"trill""#;
    assert!(good.contains(sign), "{good}");
    assert!(from_json(&good.replacen(sign, r#"{"kind":"trill","above":1"#, 1)).is_err());
    doc.edit(|t| t.enter(at(0, 0, 1), d("1/1"), &[p("C5")]));
    doc.edit(|t| t.set_ornament(at(0, 0, 1), trill(Some(1))));
    let good = to_json(doc.score());
    assert!(from_json(&good.replacen(r#""above":1"#, r#""above":-128"#, 1)).is_err());
    assert!(from_json(&good.replacen(r#""notes":[{"pitch":"C5"}],"#, "", 1)).is_err());
}

#[test]
fn a_clef_can_change_inside_a_measure() {
    let mut doc = doc(4, (4, 4));
    let (half, three) = (Frac::new(1, 2), Frac::new(3, 4));
    doc.edit(|t| {
        t.set_clef_from(V1, 1, three, Clef::Tenor);
        t.set_clef_from(V1, 1, half, Clef::Bass);
    });
    let clef = |doc: &Document, m, at| doc.score().clef_on(V1, m, at);
    assert_eq!([Frac::new(1, 4), half, Frac::new(5, 8), three].map(|at| clef(&doc, 1, at)), [Clef::Treble, Clef::Bass, Clef::Bass, Clef::Tenor]);
    assert_eq!((clef(&doc, 0, three), doc.score().clef_at(V1, 1), doc.score().clef_at(V1, 2)), (Clef::Treble, Clef::Treble, Clef::Tenor));

    // The clef that was there before takes a change away, at a barline too.
    doc.edit(|t| t.set_clef_from(V1, 2, Frac::ZERO, Clef::Alto));
    doc.edit(|t| t.set_clef_from(V1, 2, Frac::ZERO, Clef::Tenor));
    assert_eq!(doc.score().staff_measure(V1, 2).clef, None);
    doc.edit(|t| t.set_clef_from(V1, 1, three, Clef::Bass));
    assert_eq!(doc.score().clef_changes(V1, 1), [ClefChange { at: half, clef: Clef::Bass }]);
    doc.undo();
    assert_eq!(doc.score().clef_at(V1, 3), Clef::Tenor);
}

#[test]
fn clef_changes_keep_their_moment_when_barlines_move() {
    let mut doc = doc(3, (4, 4));
    doc.edit(|t| {
        t.set_clef_from(V1, 0, Frac::new(3, 4), Clef::Alto);
        t.set_clef_from(V1, 1, Frac::ZERO, Clef::Bass);
        assert!(t.set_time(0, TimeSig::new(3, 4)));
    });
    let s = doc.score();
    assert_eq!((s.clef_on(V1, 0, Frac::new(1, 2)), s.staff_measure(V1, 1).clef), (Clef::Treble, Some(Clef::Alto)));
    assert_eq!(s.clef_changes(V1, 1), [ClefChange { at: Frac::new(1, 4), clef: Clef::Bass }]);
    s.check().unwrap();
}

#[test]
fn clearing_a_measure_leaves_the_clef_of_the_next() {
    let mut doc = doc(3, (4, 4));
    doc.edit(|t| {
        t.enter(at(0, 0, 1), d("1/4"), &[p("C5")]);
        t.set_clef_from(V1, 0, Frac::new(1, 2), Clef::Alto);
    });
    doc.edit(|t| t.clear(&[V1], 0..1));
    let s = doc.score();
    assert_eq!((s.clef_changes(V1, 0), s.clef_on(V1, 0, Frac::new(3, 4)), s.clef_at(V1, 1)), (vec![], Clef::Treble, Clef::Alto));
}

#[test]
fn files_with_impossible_clef_changes_are_rejected() {
    let mut doc = doc(1, (4, 4));
    doc.edit(|t| {
        t.set_clef_from(V1, 0, Frac::new(1, 4), Clef::Alto);
        t.set_clef_from(V1, 0, Frac::new(1, 2), Clef::Bass);
    });
    let good = to_json(doc.score());
    assert_eq!(from_json(&good).unwrap(), *doc.score());
    for bad in ["0", "1/1", "3/4", "-1/4"] {
        let text = good.replacen(r#""at":"1/4""#, &format!(r#""at":"{bad}""#), 1);
        assert!(text != good && matches!(from_json(&text), Err(FileError::Damaged(_))), "{bad}");
    }
}

/// Where each tuplet ends, counted in events.
fn groups(rhythm: &str) -> Vec<usize> {
    let events: Vec<Event> = rhythm.split(' ').map(|x| Event::rest(d(x))).collect();
    tuplet_groups(&events).into_iter().map(|g| g.0.end).collect()
}

#[test]
fn tuplets_are_grouped_as_they_are_counted() {
    let of = |n: usize, what: &str| vec![what; n].join(" ");
    assert_eq!(groups(&of(6, "1/8:3/2")), [3, 6]);
    assert_eq!(groups(&of(12, "1/16:6/4")), [6, 12]);
    assert_eq!(groups(&of(4, "1/8:2/3")), [2, 4]);
    assert_eq!(groups(&of(8, "1/8:4/3")), [4, 8]);
    assert_eq!(groups(&of(10, "1/16:5/4")), [5, 10]);
    assert_eq!(groups("1/8.:3/2 1/16:3/2 1/8:3/2 1/8:3/2 1/4:3/2"), [3, 5]);
    assert_eq!(groups("1/4:3/2 1/8:3/2 1/8:3/2 1/4:3/2"), [2, 4]);
    assert_eq!(groups("1/8:6/4 1/16:6/4 1/16:6/4 1/8:6/4 1/4"), [4]);
    // Only values longer than the one counted.
    assert_eq!(groups("1/8:6/4 1/8:6/4 1/8:6/4 1/4"), [3]);
}

#[test]
fn any_tuplet_can_be_written_note_by_note() {
    for (time, tuplet, base, start) in [
        ((4, 4), "5/4", "1/16", at(0, 1, 4)),
        ((4, 4), "6/4", "1/16", at(0, 0, 1)),
        ((4, 4), "7/4", "1/8", at(0, 1, 2)),
        ((6, 8), "2/3", "1/8", at(0, 3, 8)),
        ((6, 8), "4/3", "1/8", at(0, 0, 1)),
        ((4, 4), "11/8", "1/32", at(0, 3, 4)),
    ] {
        let mut doc = doc(2, time);
        let dur = d(&format!("{base}:{tuplet}"));
        let t = dur.tuplet.unwrap();
        let mut loc = start;
        for i in 0..t.actual {
            loc = doc.edit(|t| t.enter(loc, dur, &[p(["C5", "D5", "E5"][i as usize % 3])])).unwrap();
        }
        let whole = Frac::new(1, 1) * dur.written() * Frac::new(t.normal.into(), 1);
        let measure = doc.score().measures[0].len();
        let end = start.at + whole;
        assert_eq!((loc.measure, loc.at), if end == measure { (1, Frac::ZERO) } else { (0, end) }, "{tuplet}");
        let events = doc.score().voice(V1, 0, 0);
        assert_eq!(events.iter().filter(|e| !e.is_rest()).count(), t.actual as usize);
        assert_eq!(tuplet_groups(events).len(), 1, "{tuplet}");
        doc.score().check().unwrap();
    }
}

#[test]
fn a_note_divides_into_a_tuplet_and_back() {
    let mut doc = doc(1, (4, 4));
    doc.edit(|t| {
        t.enter(at(0, 0, 1), d("1/4"), &[p("C5")]);
        t.enter(at(0, 1, 4), d("1/2"), &[p("G5")]);
    });
    let start = doc.edit(|t| t.set_tuplet(at(0, 0, 1), Some(Tuplet::usual(5)))).unwrap();
    assert_eq!(show(&doc, V1, 0), "C5 1/16:5/4, r 1/16:5/4, r 1/16:5/4, r 1/16:5/4, r 1/16:5/4, G5 1/2, r 1/4");
    let next = doc.edit(|t| t.enter(Loc { at: Frac::new(1, 20), ..start }, d("1/16"), &[p("D5")])).unwrap();
    // Another ratio keeps the notes there are, from wherever in the group it is asked for.
    assert_eq!(doc.edit(|t| t.set_tuplet(next, Some(Tuplet::TRIPLET))), Some(start));
    assert_eq!(show(&doc, V1, 0), "C5 1/8:3/2, D5 1/8:3/2, r 1/8:3/2, G5 1/2, r 1/4");
    assert_eq!(doc.edit(|t| t.set_tuplet(Loc { at: Frac::new(1, 12), ..start }, None)), Some(start));
    assert_eq!(show(&doc, V1, 0), "C5 1/4, G5 1/2, r 1/4");
    // A quarter is not three of anything.
    assert_eq!(doc.edit(|t| t.set_tuplet(start, Some(Tuplet::usual(2)))), None);
    assert_eq!(show(&doc, V1, 0), "C5 1/4, G5 1/2, r 1/4");
}

#[test]
fn a_barline_never_parts_a_tuplet() {
    let mut doc = doc(2, (4, 4));
    // From the third beat to the fourth: six eighths in the time of four, with a note on the beat between.
    doc.edit(|t| t.enter(at(0, 1, 2), d("1/8:6/4"), &[p("C5")]));
    let before = doc.score().clone();
    assert!(!doc.edit(|t| t.set_time(0, TimeSig::new(3, 4))));
    assert_eq!(*doc.score(), before);
    assert!(doc.edit(|t| t.set_time(0, TimeSig::new(2, 4))));
}

fn names(s: &Score) -> Vec<&str> {
    s.parts.iter().map(|p| &p.instrument.name[..]).collect()
}

#[test]
fn every_ensemble_is_complete_and_can_be_saved() {
    let mut seen = std::collections::HashSet::new();
    for (_, list) in ensembles() {
        for e in list {
            assert!(seen.insert(e.name.clone()), "two are called {}", e.name);
            let s = Score::new("", e.instruments.clone(), 2, TimeSig::new(4, 4), Key::new(0));
            assert_eq!(from_json(&to_json(&s)).unwrap(), s, "{}", e.name);
            let mut n = names(&s);
            n.sort();
            n.dedup();
            assert_eq!(n.len(), s.parts.len(), "{} has two parts of one name", e.name);
            assert_eq!(ensembles_from_json(&ensembles_to_json(std::slice::from_ref(&e))), [e]);
        }
    }
    let of = |name: &str| ensembles().flat_map(|g| g.1).find(|e| e.name == name).unwrap().instruments.len();
    assert_eq!((of("Symphony orchestra"), of("Large orchestra"), of("Classical orchestra")), (24, 31, 18));
    assert_eq!((of("Concert band"), of("Brass band"), of("Big band")), (26, 18, 17));
    assert_eq!(names(&Score::new("", orchestra(), 1, TimeSig::new(4, 4), Key::new(0)))[9..12], ["Horn in F 1, 3", "Horn in F 2, 4", "Trumpet in B♭ 1"]);
    let ids: std::collections::HashSet<String> = catalog().map(|i| i.id).collect();
    assert_eq!(ids.len(), catalog().count());
}

#[test]
fn damaged_ensembles_are_left_out() {
    assert!(ensembles_from_json("nonsense").is_empty());
    let mut bad = ensembles().next().unwrap().1.remove(3);
    let good = bad.clone();
    bad.instruments[0].clefs.clear();
    let none = Ensemble { name: "Nobody".into(), instruments: vec![] };
    assert_eq!(ensembles_from_json(&ensembles_to_json(&[bad, good.clone(), none])), [good]);
}

#[test]
fn players_join_in_score_order_and_are_numbered() {
    let quartet = ["violin", "viola", "cello"].map(|i| instrument(i).unwrap()).to_vec();
    let mut doc = Document::new(Score::new("", quartet, 2, TimeSig::new(4, 4), Key::new(0)));
    let before = doc.score().clone();
    for id in ["violin", "horn-f", "double-bass", "flute", "horn-f"] {
        doc.edit(|t| t.add_player(instrument(id).unwrap()));
    }
    assert_eq!(names(doc.score()), ["Flute", "Horn in F 1", "Horn in F 2", "Violin I", "Violin II", "Viola", "Violoncello", "Double Bass"]);
    assert_eq!(doc.score().parts[4].instrument.short, "Vln. II");
    doc.edit(|t| t.rename_part(1, "Corno", "Cor."));
    doc.edit(|t| t.drop_player(3));
    assert_eq!(names(doc.score()), ["Flute", "Corno", "Horn in F 2", "Violin", "Viola", "Violoncello", "Double Bass"]);
    doc.edit(|t| t.add_player(instrument("horn-f").unwrap()));
    assert_eq!(names(doc.score())[1..4], ["Corno", "Horn in F 1", "Horn in F 2"]);
    while doc.undo() {}
    assert_eq!(*doc.score(), before);
}

#[test]
fn renaming_the_only_part_keeps_its_music() {
    let mut doc = Document::new(Score::new("", vec![instrument("piano").unwrap()], 2, TimeSig::new(4, 4), Key::new(0)));
    let at = Loc { staff: StaffId { part: 0, staff: 1 }, measure: 1, voice: 0, at: Frac::ZERO };
    doc.edit(|t| t.enter(at, "1/4".parse().unwrap(), &["C3".parse().unwrap()]));
    let music = doc.score().parts[0].staves.clone();
    doc.edit(|t| t.rename_part(0, "Klavier", "Klav."));
    assert_eq!(names(doc.score()), ["Klavier"]);
    assert_eq!(doc.score().parts[0].staves, music);
}

#[test]
fn a_player_can_change_instrument() {
    let get = |id: &str| instrument(id).unwrap();
    let mut d1 = Document::new(Score::new("Test", vec![get("flute"), get("snare-drum")], 8, TimeSig::new(4, 4), Key::new(1)));
    for m in 0..8 {
        d1.edit(|t| t.enter(at(m, 0, 1), d("1/1"), &[p("C5")]));
    }
    let plain = d1.score().clone();
    let has = |doc: &Document| -> Vec<(usize, String)> {
        doc.score().check().unwrap();
        assert_eq!(from_json(&to_json(doc.score())).unwrap(), *doc.score());
        doc.score().parts[0].changes.iter().map(|c| (c.measure, c.instrument.id.clone())).collect()
    };
    let is = |list: &[(usize, &str)]| list.iter().map(|(m, i)| (*m, i.to_string())).collect::<Vec<_>>();
    d1.edit(|t| t.set_instrument(0, 2, get("alto-flute")));
    let own = d1.score().parts[0].instrument.clone();
    d1.edit(|t| t.set_instrument(0, 6, own.clone()));
    assert_eq!(has(&d1), is(&[(2, "alto-flute"), (6, "flute")]));
    // Notes sound the same and are read higher.
    assert_eq!(show(&d1, V1, 0), show(&Document::new(plain.clone()), V1, 0));
    let keys: Vec<i8> = (0..8).map(|m| d1.score().written_key(0, m, false).0.fifths).collect();
    assert_eq!(keys, [1, 1, 0, 0, 0, 0, 1, 1]);
    // Its own clef goes with the instrument, and a clef set for another doesn't.
    d1.edit(|t| t.set_clef(V1, 1, Some(Clef::Bass)));
    assert_eq!([1, 2, 6].map(|m| d1.score().clef_at(V1, m)), [Clef::Bass, Clef::Treble, Clef::Treble]);
    d1.undo();

    let before = d1.score().clone();
    d1.edit(|t| t.insert_measures(2, 1));
    assert_eq!(has(&d1), is(&[(3, "alto-flute"), (7, "flute")]), "measures put before leave it with its music");
    d1.undo();
    d1.edit(|t| t.remove_measures(1..4));
    assert_eq!(has(&d1), is(&[(1, "alto-flute"), (3, "flute")]), "what is left is still for the same instruments");
    d1.undo();
    d1.edit(|t| t.remove_measures(0..3));
    assert_eq!((has(&d1), &d1.score().parts[0].instrument.id[..]), (is(&[(3, "flute")]), "alto-flute"));
    d1.undo();
    d1.edit(|t| t.remove_measures(1..7));
    assert_eq!(has(&d1), []);
    d1.undo();
    assert!(d1.edit(|t| t.set_time(0, TimeSig::new(3, 4))));
    assert_eq!(has(&d1), is(&[(2, "alto-flute"), (8, "flute")]), "from the measure where it falls");
    d1.undo();
    assert!(d1.edit(|t| t.set_time(0, TimeSig::new(12, 4))));
    assert_eq!(has(&d1), is(&[(1, "alto-flute"), (2, "flute")]));
    d1.undo();
    assert_eq!(*d1.score(), before);

    // A new name goes with every return to it.
    d1.edit(|t| t.rename_part(0, "Flute 2", "Fl. 2"));
    assert_eq!(d1.score().parts[0].at(7).name, "Flute 2");
    d1.undo();
    // To go on with the one before is no change, and a needless one after it goes too.
    d1.edit(|t| t.set_instrument(0, 2, own));
    assert_eq!(*d1.score(), plain);
    d1.undo();

    // From pitches to a kit, and back.
    d1.edit(|t| t.set_instrument(0, 2, get("snare-drum")));
    let drum = get("snare-drum").kit[0].at;
    assert_eq!(d1.score().voice(V1, 2, 0)[0].notes[0].pitch, drum);
    assert_eq!(d1.score().voice(V1, 6, 0)[0].notes[0].pitch, p("C5"));
    assert_eq!([1, 2, 6].map(|m| d1.score().clef_at(V1, m)), [Clef::Treble, Clef::Percussion, Clef::Treble]);
    d1.edit(|t| t.enter(at(3, 0, 1), d("1/1"), &[p("G5")]));
    assert_eq!(d1.score().voice(V1, 3, 0)[0].notes[0].pitch, drum);
    assert!(d1.edit(|t| t.set_time(0, TimeSig::new(3, 4))));
    has(&d1);
    while d1.undo() {}
    has(&d1);
    d1.edit(|t| t.set_instrument(0, 2, get("piano")));
    assert_eq!(has(&d1), [], "one with more staves doesn't fit");
}

#[test]
fn impossible_changes_of_instrument_are_refused() {
    let mut doc = doc(4, (4, 4));
    doc.edit(|t| t.set_instrument(0, 2, instrument("viola").unwrap()));
    let good = to_json(doc.score());
    assert!(from_json(&good).is_ok());
    for bad in ["\"measure\":0", "\"measure\":4"] {
        assert!(from_json(&good.replace("\"measure\":2", bad)).is_err(), "{bad}");
    }
    assert!(from_json(&good.replace("[\"alto\"]", "[\"alto\",\"bass\"]")).is_err());
}

#[test]
fn the_mix_is_saved_but_is_no_edit() {
    let mut doc = doc(1, (4, 4));
    let plain = to_json(doc.score());
    assert!(!plain.contains("mix"));
    doc.edit(|t| t.enter(at(0, 0, 1), d("1/4"), &[p("C5")]));
    let (version, saved) = (doc.version(), doc.saved());
    doc.set_mix(0, Mix { loudness: -6, ..Mix::default() });
    assert!(doc.version() == version && doc.saved() != saved, "to be saved, but nothing to draw or play anew");
    let gains = |doc: &Document| [0, 1].map(|p| (doc.score().gain(p) * 10.0).round());
    assert_eq!(gains(&doc), [5.0, 10.0]);
    doc.set_mix(1, Mix { mute: true, ..Mix::default() });
    assert_eq!(gains(&doc), [5.0, 0.0]);
    // Solo counts for more than mute, and silences the others.
    doc.set_mix(1, Mix { mute: true, solo: true, ..Mix::default() });
    assert_eq!(gains(&doc), [0.0, 10.0]);
    let saved = to_json(doc.score());
    assert_eq!(&from_json(&saved).unwrap(), doc.score());
    assert!(from_json(&saved.replace("-6", "-60")).is_err());
    // Undoing takes back the note and leaves the mix.
    doc.undo();
    assert!(show(&doc, V1, 0) == "-" && doc.score().parts[0].mix.loudness == -6);
}

#[test]
fn a_slur_over_others_is_a_phrase_mark() {
    let mut doc = doc(2, (4, 4));
    doc.edit(|t| {
        for measure in 0..2 {
            for i in 0..4 {
                t.enter(at(measure, i, 4), d("1/4"), &[p("C5")]);
            }
        }
    });
    let slurs = |doc: &Document| [false, true].map(|phrase| {
        let beat = |p: Place| p.0 as i64 * 4 + (p.1 * Frac::new(4, 1)).num();
        doc.score().slurs(V1, 0, phrase).into_iter().map(|(a, b)| (beat(a), beat(b))).collect::<Vec<_>>()
    });
    let toggle = |doc: &mut Document, a: i64, b: i64| {
        let beat = |i: i64| at((i / 4) as usize, i % 4, 4);
        doc.edit(|t| t.toggle_slur(beat(a), beat(b)))
    };
    // Two that meet, and one over both.
    for (a, b) in [(0, 2), (2, 3), (0, 5)] {
        assert!(toggle(&mut doc, a, b));
    }
    assert_eq!(slurs(&doc), [vec![(0, 2), (2, 3)], vec![(0, 5)]]);
    assert!(!toggle(&mut doc, 0, 3), "a third over the first two");
    assert_eq!(slurs(&doc), [vec![(0, 2), (2, 3)], vec![(0, 5)]]);
    // Each can be taken away by itself.
    assert!(toggle(&mut doc, 0, 2) && toggle(&mut doc, 2, 3));
    assert_eq!(slurs(&doc), [vec![], vec![(0, 5)]]);
    assert!(toggle(&mut doc, 0, 5));
    // One written inside another goes beneath it.
    assert!(toggle(&mut doc, 0, 5) && toggle(&mut doc, 1, 2) && toggle(&mut doc, 4, 7));
    assert_eq!(slurs(&doc)[1], [(0, 5)]);
    assert_eq!(slurs(&doc)[0], [(1, 2), (4, 7)]);
    let saved = to_json(doc.score());
    assert_eq!(&from_json(&saved).unwrap(), doc.score());
    // A start left without its end doesn't take the end of a new one.
    doc.edit(|t| t.delete(at(0, 2, 4)));
    assert!(toggle(&mut doc, 0, 3));
    assert_eq!(slurs(&doc)[0], [(0, 3), (4, 7)]);
}

#[test]
fn chord_symbols_are_read_and_printed() {
    let read = |s: &str| s.parse::<Harmony>().map(|h| (h.to_string(), h.text()));
    for (typed, kept, printed) in [
        ("C", "C", "C"),
        ("bbmaj7", "Bbmaj7", "B♭maj7"),
        ("F♯m7b5/C#", "F#m7b5/C#", "F♯m7♭5/C♯"),
        ("Ebsus4", "Ebsus4", "E♭sus4"),
        ("C6/9", "C6/9", "C6/9"),
        ("G7#9/B", "G7#9/B", "G7♯9/B"),
        ("Dm / F", "Dm/F", "Dm/F"),
    ] {
        assert_eq!(read(typed), Ok((kept.into(), printed.into())), "{typed}");
        assert_eq!(read(kept).unwrap().0, kept);
    }
    for bad in ["", "H7", "?", "C and very much more after it"] {
        assert!(read(bad).is_err(), "{bad}");
    }
    // The sign of the kind isn't taken for that of the root.
    let c = Tone { step: Step::C, alter: 0 };
    let odd = Harmony::new(c, "b5", None).unwrap();
    assert_eq!(odd.to_string().parse(), Ok(odd));
}

#[test]
fn chord_symbols_are_transposed_with_the_notes() {
    let mut doc = with_kit("snare-drum");
    let put = |t: &mut Tx, h: &str| t.add_direction(V1, 0, Direction::new(Frac::ZERO, DirectionKind::Chord(h.parse().unwrap())));
    doc.edit(|t| put(t, "Am7"));
    // Another at the same moment takes its place.
    doc.edit(|t| put(t, "F#m7/C#"));
    doc.edit(|t| t.transpose(&[V1], 0..1, Interval { diatonic: 1, chromatic: 1 }));
    let marks = &doc.score().staff_measure(V1, 0).directions;
    assert_eq!(marks.iter().map(|d| d.kind.clone()).collect::<Vec<_>>(), [DirectionKind::Chord("Gm7/D".parse().unwrap())]);
    assert_eq!(from_json(&to_json(doc.score())).unwrap(), *doc.score());
    // Never with two sharps or flats.
    let g: Harmony = "G#7".parse().unwrap();
    assert_eq!(g.transpose(Interval { diatonic: 0, chromatic: 1 }).to_string(), "A7");
}

#[test]
fn changes_of_tempo_keep_their_moment_when_barlines_move() {
    let mut doc = with_kit("snare-drum");
    let mark = |q| Pace::Mark(Tempo { text: "Presto".into(), quarters: q });
    let rit = Pace::Gradual(Gradual { text: "rit.".into(), faster: false, len: Frac::new(5, 4), to: None });
    doc.edit(|t| {
        t.set_info(0, |i| i.set_pace(Frac::new(1, 2), rit.clone()));
        t.set_info(0, |i| i.set_pace(Frac::ZERO, mark(100.0)));
        // One speed at a time.
        t.set_info(1, |i| i.set_pace(Frac::new(3, 4), Pace::Back("a tempo".into())));
        t.set_info(1, |i| i.set_pace(Frac::new(3, 4), mark(150.0)));
    });
    let all = |d: &Document| {
        let mut start = Frac::ZERO;
        let mut out = Vec::new();
        for i in &d.score().measures {
            out.extend(i.paces().into_iter().map(|t| (start + t.at, t.kind)));
            start += i.len();
        }
        out
    };
    let before = all(&doc);
    assert_eq!(before, [(Frac::ZERO, mark(100.0)), (Frac::new(1, 2), rit), (Frac::new(7, 4), mark(150.0))]);
    assert_eq!(from_json(&to_json(doc.score())).unwrap(), *doc.score());
    doc.edit(|t| assert!(t.set_time(0, TimeSig::new(3, 4))));
    assert_eq!(all(&doc), before);
    doc.score().check().unwrap();
    // A measure put in the middle of it makes it longer.
    doc.edit(|t| t.insert_measures(1, 1));
    let Pace::Gradual(g) = &all(&doc)[1].1 else { panic!() };
    assert_eq!(g.len, Frac::new(2, 1));
}

#[test]
fn words_about_the_speed_are_understood() {
    use PaceWords::*;
    for (text, means) in [
        ("rit.", Some(Slower)), ("poco rall.", Some(Slower)), ("Ritardando", Some(Slower)), ("molto accel.", Some(Faster)),
        ("stringendo", Some(Faster)), ("a tempo", Some(Back)), ("ritmico", None), ("strings", None), ("cresc.", None),
        ("wait for the soloist to finish the rit. here", None), ("", None),
    ] {
        assert_eq!(pace_words(text), means, "{text}");
    }
}

#[test]
fn page_breaks_stay_with_their_measures() {
    let mut doc = with_kit("snare-drum");
    doc.edit(|t| t.append_measures(6));
    let at = |d: &Document, part| (0..d.score().measures.len()).filter(|m| d.score().turn(part, *m).is_some()).collect::<Vec<_>>();
    let before = doc.score().clone();
    doc.edit(|t| {
        t.set_turn(None, 3, Some(Turn::Page));
        t.set_turn(Some(0), 5, Some(Turn::Line));
        t.set_pages(Some(0), Pages { paper: Some(PaperSize::NineByTwelve), staff: Some(7.0), landscape: false });
        t.set_pages(None, Pages { landscape: true, ..Pages::default() });
    });
    assert_eq!((at(&doc, None), at(&doc, Some(0))), (vec![3], vec![5]));
    assert_eq!(from_json(&to_json(doc.score())).unwrap(), *doc.score());
    doc.edit(|t| t.insert_measures(1, 2));
    assert_eq!((at(&doc, None), at(&doc, Some(0))), (vec![5], vec![7]));
    // Twice as many barlines: after the second half of each.
    doc.edit(|t| assert!(t.set_time(0, TimeSig::new(2, 4))));
    assert_eq!((at(&doc, None), at(&doc, Some(0))), (vec![11], vec![15]));
    for _ in 0..3 {
        doc.undo();
    }
    assert_eq!(*doc.score(), before);
}

#[test]
fn an_octave_line_changes_where_notes_are_written_and_not_how_they_sound() {
    let mut doc = Document::new(Score::new("", vec![instrument("flute").unwrap()], 4, TimeSig::new(4, 4), Key::new(0)));
    let id = StaffId { part: 0, staff: 0 };
    let line = |octaves, len| DirectionKind::Octave { octaves, len };
    let half = Frac::new(1, 2);
    doc.edit(|t| t.add_direction(id, 0, Direction::new(half, line(1, Frac::new(3, 2)))));
    let on = |d: &Document, m, n, of| d.score().octave_on(id, m, Frac::new(n, of));
    assert_eq!([on(&doc, 0, 1, 4), on(&doc, 0, 1, 2), on(&doc, 1, 3, 4), on(&doc, 2, 0, 1)], [0, 1, 1, 0]);
    // It grows with what is put into it, and takes the place of another it would overlap.
    doc.edit(|t| t.insert_measures(1, 1));
    assert_eq!([on(&doc, 1, 3, 4), on(&doc, 2, 3, 4), on(&doc, 3, 0, 1)], [1, 1, 0]);
    let hairpin = DirectionKind::Hairpin { words: None, shape: Hairpin::Crescendo, len: Frac::ONE };
    doc.edit(|t| {
        t.add_direction(id, 1, Direction::new(Frac::ZERO, hairpin));
        t.add_direction(id, 1, Direction::new(Frac::ZERO, line(-2, Frac::ONE)));
    });
    assert_eq!([on(&doc, 0, 1, 2), on(&doc, 1, 0, 1), on(&doc, 2, 0, 1)], [0, -2, 0]);
    assert_eq!(doc.score().staff_measure(id, 1).directions.len(), 2);
    assert_eq!(from_json(&to_json(doc.score())).unwrap(), *doc.score());
    // An accidental counts for its line of the staff, whichever octave that is.
    let mut doc = Document::new(Score::new("", vec![instrument("flute").unwrap()], 1, TimeSig::new(4, 4), Key::new(0)));
    let quarter = Dur::new(Base::Quarter);
    let loc = |n| Loc { staff: id, measure: 0, voice: 0, at: Frac::new(n, 4) };
    doc.edit(|t| {
        t.add_direction(id, 0, Direction::new(half, line(1, half)));
        t.enter(loc(0), quarter, &["F#5".parse().unwrap()]);
    });
    let f = |n: &str| n.parse::<Pitch>().unwrap().diatonic();
    let implied = |n, at| doc.score().implied_alter(loc(n), None, f(at), true);
    assert_eq!([implied(1, "F5"), implied(1, "F6"), implied(2, "F5"), implied(2, "F6")], [1, 0, 0, 1]);
}

#[test]
fn a_cue_follows_whoever_it_is_from() {
    let i = ["flute", "oboe", "horn-f", "cello"].map(|i| instrument(i).unwrap()).to_vec();
    let mut doc = Document::new(Score::new("", i, 4, TimeSig::new(4, 4), Key::new(0)));
    let staff = |part| StaffId { part, staff: 0 };
    let play = |d: &mut Document, part, measure, note: &str| {
        d.edit(|t| t.enter(Loc { staff: staff(part), measure, voice: 0, at: Frac::ZERO }, Dur::new(Base::Whole), &[note.parse().unwrap()]));
    };
    play(&mut doc, 1, 0, "A5");
    play(&mut doc, 1, 2, "A5");
    doc.edit(|t| t.set_cue(staff(3), 0..4, Some(staff(1))));
    // Only where the one plays and the other rests, and near the middle of the other's staff.
    let cues = |d: &Document, part| (0..d.score().measures.len()).map(|m| d.score().cue_in(staff(part), m).map(|c| (c.from.part, c.octaves))).collect::<Vec<_>>();
    assert_eq!(cues(&doc, 3), [Some((1, 2)), None, Some((1, 2)), None]);
    play(&mut doc, 3, 2, "E2");
    assert_eq!(cues(&doc, 3), [Some((1, 2)), None, None, None]);
    doc.undo();
    let before = doc.score().clone();
    assert_eq!(from_json(&to_json(&before)).unwrap(), before);

    // Players come, go and change places.
    doc.edit(|t| t.move_part(1, 3));
    assert_eq!(cues(&doc, 2)[0], Some((3, 2)));
    doc.edit(|t| t.move_part(2, 0));
    assert_eq!(cues(&doc, 0)[0], Some((3, 2)));
    doc.edit(|t| t.remove_part(1));
    assert_eq!(cues(&doc, 0)[0], Some((2, 2)));
    doc.edit(|t| t.remove_part(2));
    assert_eq!(cues(&doc, 0), [None; 4]);
    doc.score().check().unwrap();
    for _ in 0..4 {
        doc.undo();
    }
    assert_eq!(*doc.score(), before);

    // They keep their place in time when barlines move, and there is none of oneself.
    doc.edit(|t| assert!(t.set_time(0, TimeSig::new(2, 4))));
    assert_eq!(cues(&doc, 3).iter().map(Option::is_some).collect::<Vec<_>>(), [true, true, false, false, true, true, false, false]);
    doc.undo();
    doc.edit(|t| t.set_cue(staff(1), 0..1, Some(staff(1))));
    assert_eq!(*doc.score(), before);
    let json = to_json(&before);
    assert!(json.contains(r#""cue":{"part":1,"staff":0}"#), "{json}");
    assert!(from_json(&json.replace(r#""cue":{"part":1,"#, r#""cue":{"part":9,"#)).is_err());
    // A double bass sounds an octave lower than it reads, so there is one more to come down.
    doc.edit(|t| t.set_instrument(3, 0, instrument("double-bass").unwrap()));
    assert_eq!(cues(&doc, 3)[0], Some((1, 3)));
}

#[test]
fn voices_that_share_a_staff_can_have_hairpins_of_their_own() {
    let mut doc = doc(2, (4, 4));
    let id = StaffId { part: 0, staff: 0 };
    let half = Frac::new(1, 2);
    let hair = |shape, above| Direction { above, ..Direction::new(Frac::ZERO, DirectionKind::Hairpin { words: None, shape, len: half }) };
    let marks = |d: &Document| d.score().staff_measure(id, 0).directions.clone();
    let (over, under) = (hair(Hairpin::Crescendo, true), hair(Hairpin::Diminuendo, false));
    doc.edit(|t| {
        t.add_direction(id, 0, over.clone());
        t.add_direction(id, 0, under.clone());
    });
    assert_eq!(marks(&doc), [over.clone(), under.clone()]);
    assert_eq!(from_json(&to_json(doc.score())).unwrap(), *doc.score());
    // One at a time on each side.
    let at = |index| DirectionId { staff: id, measure: 0, index };
    doc.edit(|t| t.set_above(at(1), true));
    assert_eq!(marks(&doc), [hair(Hairpin::Diminuendo, true)]);
    doc.undo();

    // A dynamic goes above when it belongs to a hairpin there, or when the other voice has its own.
    let note = |voice, n| Loc { staff: id, measure: 0, voice, at: Frac::new(n, 4) };
    doc.edit(|t| {
        for (voice, n) in [(0, 0), (0, 1), (0, 3), (1, 0), (1, 3)] {
            t.enter(note(voice, n), Dur::new(Base::Quarter), &["C5".parse().unwrap()]);
            t.set_dynamic(note(voice, n), Some(Dynamic::P));
        }
    });
    let above = |v, n| doc.score().dynamic_is_above(note(v, n), &doc.score().ends_above(id));
    assert_eq!([above(0, 0), above(0, 1), above(0, 3), above(1, 0), above(1, 3)], [true, false, true, false, false]);

    let words = Direction { above: true, ..Direction::new(half, DirectionKind::Technique("pizz.".into())) };
    let mut s = doc.score().clone();
    s.parts[0].staves[0].measures[1].directions.push(words);
    assert!(s.check().is_err());
}

#[test]
fn a_mark_moved_by_hand_stays_moved_until_it_goes() {
    let mut doc = Document::new(demo());
    let staff = StaffId { part: 0, staff: 0 };
    let id = MarkId::from(DirectionId { staff, measure: 1, index: 0 });
    let words = |s: &str| Direction::new(Frac::ZERO, DirectionKind::Technique(s.into()));
    doc.edit(|t| t.add_direction(staff, 1, words("solo")));
    let before = to_json(doc.score());
    // Dragging is one step to undo, however many it took.
    doc.edit(|t| t.move_mark(id, false, [3, 0]));
    doc.edit_on(|t| t.move_mark(id, false, [9, 4]));
    doc.edit_on(|t| t.move_mark(id, false, [9000, -7]));
    assert_eq!(doc.score().moved(id).unwrap().score, [FURTHEST, -7]);
    // Saying the same again adds nothing.
    let marks = |doc: &Document| doc.score().staff_measure(staff, 1).directions.len();
    let n = marks(&doc);
    doc.edit(|t| t.add_direction(staff, 1, words("solo")));
    assert_eq!(marks(&doc), n);
    assert!(doc.undo());
    assert_eq!(to_json(doc.score()), before);
    assert!(doc.redo());
    assert_eq!(doc.score().moved(id).unwrap().score, [FURTHEST, -7]);

    // A dynamic of a note goes on being where it was when it changes, but not when it goes.
    let at = doc.score().staff_ids().flat_map(|staff| (0..4).map(move |measure| Loc { staff, measure, voice: 0, at: Frac::ZERO }));
    let at = at.into_iter().find(|l| doc.score().event(*l).is_some_and(|e| e.dynamic.is_some())).unwrap();
    let id = MarkId::Dynamic(at);
    doc.edit(|t| t.move_mark(id, true, [-5, 5]));
    doc.edit(|t| t.set_dynamic(at, Some(Dynamic::Pp)));
    assert_eq!(doc.score().moved(id).unwrap().part, [-5, 5]);
    doc.edit(|t| t.set_dynamic(at, None));
    assert_eq!(doc.score().moved(id), None);
    doc.edit(|t| t.set_dynamic(at, Some(Dynamic::Pp)));
    assert_eq!(doc.score().moved(id), Some(Moved::default()));
    let far = to_json(doc.score()).replacen(r#""dynamic":"pp""#, r#""dynamic":"pp","dynamic_moved":{"score":[501,0]}"#, 1);
    assert!(from_json(&far).is_err());
}

#[test]
fn a_pickup_has_no_number_and_stays_when_the_time_changes() {
    let mut x = doc(5, (4, 4));
    x.edit(|t| t.enter(at(0, 0, 1), d("1/4"), &[p("G4")]));
    x.edit(|t| t.enter(at(1, 0, 1), d("1/1"), &[p("C5")]));
    assert!(x.edit(|t| t.set_length(0, Frac::new(1, 4))));
    let first = |x: &Document| show(x, V1, 0).split(" | ").take(3).map(String::from).collect::<Vec<_>>();
    assert_eq!(first(&x), ["G4 1/4", "C5 1/1", "-"]);
    let numbers = |x: &Document| (0..x.score().measures.len()).map(|m| x.score().measure_number(m)).collect::<Vec<_>>();
    assert_eq!(numbers(&x), [0, 1, 2, 3, 4]);

    // Notes that would go keep a measure as long as it is.
    assert!(!x.edit(|t| t.set_length(1, Frac::new(1, 2))));
    assert!(x.edit(|t| t.set_time(0, TimeSig::new(2, 4))));
    assert_eq!(first(&x), ["G4 1/4", "C5~ 1/2", "C5 1/2"]);
    assert_eq!(x.score().measures[0].time, TimeSig::new(2, 4));

    assert!(x.edit(|t| t.set_length(0, Frac::new(1, 2))));
    assert_eq!(first(&x)[0], "G4 1/4, r 1/4");
    assert_eq!(x.score().measures[0].actual, None);
    assert_eq!(numbers(&x)[..2], [1, 2]);
    x.undo();
    x.undo();
    assert_eq!(first(&x), ["G4 1/4", "C5 1/1", "-"]);
}

#[test]
fn a_measure_divided_by_a_repeat_counts_once() {
    let mut x = doc(5, (4, 4));
    x.edit(|t| t.set_length(1, Frac::new(3, 4)) && t.set_length(2, Frac::new(1, 4)));
    let s = x.score();
    assert_eq!((0..5).map(|m| s.measure_number(m)).collect::<Vec<_>>(), [1, 2, 2, 3, 4]);
    assert_eq!((s.find_measure("2"), s.find_measure("3"), s.find_measure("9"), s.find_measure("")), (Some(1), Some(3), None, None));
}

#[test]
fn a_measure_is_found_by_its_mark_before_its_number() {
    let mut x = doc(8, (4, 4));
    x.edit(|t| {
        t.set_info(2, |i| i.rehearsal = Some("A".into()));
        t.set_info(5, |i| i.rehearsal = Some("3".into()));
    });
    let find = |w: &str| x.score().find_measure(w);
    assert_eq!((find(" a "), find("3"), find("4")), (Some(2), Some(5), Some(3)));
}

#[test]
fn a_note_has_another_name() {
    let other = |s: &str| p(s).respelled().map(|p| p.to_string());
    let names = |s: &[&str]| s.iter().map(|s| other(s).unwrap_or("-".into())).collect::<Vec<_>>();
    assert_eq!(names(&["G#4", "Ab4", "B3", "Cb4", "C4", "D4", "F##4"]), ["Ab4", "G#4", "Cb4", "B3", "B#3", "-", "G4"]);
}

#[test]
fn a_score_is_transposed_with_its_keys_and_ties() {
    let mut x = doc(3, (4, 4));
    x.edit(|t| {
        t.set_key(0, Key::new(2));
        t.enter(at(0, 0, 1), d("1/1"), &[p("F#4")]);
        t.enter(at(1, 0, 1), d("1/1"), &[p("F#4")]);
        t.set_info(1, |_| ());
        t.set_key(1, Key::new(5));
        t.toggle_tie(at(0, 0, 1), p("F#4"))
    });
    assert_eq!(show(&x, V1, 0), "F#4~ 1/1 | F#4 1/1 | -");
    x.edit(|t| t.transpose_score(Interval::new(2, 3)));
    let keys = |x: &Document| x.score().measures.iter().map(|m| m.key.fifths).collect::<Vec<_>>();
    assert_eq!((show(&x, V1, 0).as_str(), keys(&x)), ("A4~ 1/1 | A4 1/1 | -", vec![-1, 2, 2]));
    x.undo();
    // From B up a semitone is C; from D, E flat. As seconds they fit; as unisons B would be B sharp.
    x.edit(|t| t.transpose_score(Interval::new(0, 1)));
    assert_eq!((show(&x, V1, 0).as_str(), keys(&x)), ("G4~ 1/1 | G4 1/1 | -", vec![-3, 0, 0]));
}

#[test]
fn notes_out_of_range_are_told_from_those_that_are_hard() {
    let how = |id: &str, note: &str| instrument(id).unwrap().reach(p(note));
    // In sounding pitch: a clarinet in B flat goes down to D, a double bass to E or with more strings C.
    assert_eq!([how("clarinet-bb", "D3"), how("clarinet-bb", "C#3")], [Playable::Usual, Playable::Beyond]);
    assert_eq!([how("double-bass", "E1"), how("double-bass", "C1"), how("double-bass", "A0")], [Playable::Usual, Playable::Extreme, Playable::Beyond]);
    assert_eq!([how("violin", "F#3"), how("viola", "F#3")], [Playable::Beyond, Playable::Usual]);
    assert_eq!(how("organ", "C0"), Playable::Usual);
    let score = demo();
    for staff in score.staff_ids() {
        for m in 0..score.measures.len() {
            let i = score.parts[staff.part].at(m);
            for (_, e) in with_onsets(score.voice(staff, m, 0)) {
                assert!(i.is_kit() || e.all_notes().all(|n| i.reach(n.pitch) == Playable::Usual), "{} in measure {}: {:?}", i.name, m + 1, e.notes);
            }
        }
    }
}

#[test]
fn a_slur_pulled_into_shape_is_kept_until_it_changes_sides() {
    let mut doc = doc(1, (4, 4));
    for q in 0..2 {
        doc.edit(|t| t.enter(at(0, q, 4), d("1/4"), &[p("C5")]));
    }
    let id = SlurId::Slur(at(0, 0, 1));
    doc.edit(|t| t.toggle_slur(at(0, 0, 1), at(0, 1, 4)));
    doc.edit(|t| t.bend_slur(id, false, Bend { start: [3, -4], end: [0, 9999], middle: 12 }));
    let kept = Bend { start: [3, -4], end: [0, 500], middle: 12 };
    assert_eq!(doc.score().slur_shape(id).bends, Bends { score: kept, part: Bend::default() });
    let text = to_json(doc.score());
    assert_eq!(from_json(&text).unwrap(), *doc.score());
    assert!(from_json(&text.replace("500", "501")).is_err());
    // As it was written before slurs could be pulled.
    doc.edit(|t| t.set_slur_way(id, Some(Way::Up)));
    let plain = to_json(doc.score());
    assert!(plain.contains(r#""set":{"slur":"up"}"#), "{plain}");
    doc.edit(|t| t.remove_slur(id));
    assert_eq!((doc.score().slur_ends(id), doc.score().slur_shape(id)), (None, SlurShape::default()));
}

#[test]
fn notes_can_be_copied_from_any_beat_to_any_other() {
    let mut doc = doc(3, (4, 4));
    doc.edit(|t| {
        t.enter(at(0, 1, 4), d("1/4"), &[p("C5")]);
        t.enter(at(0, 1, 2), d("1/4"), &[p("D5")]);
        t.enter(at(0, 3, 4), d("1/4"), &[p("E5")]);
        t.enter(at(1, 0, 1), d("1/2"), &[p("F5")]);
        t.toggle_slur(at(0, 1, 4), at(0, 1, 2));
        t.toggle_slur(at(0, 3, 4), at(1, 0, 1));
        let kind = DirectionKind::Hairpin { words: None, shape: Hairpin::Crescendo, len: Frac::new(2, 1) };
        t.add_direction(V1, 0, Direction { at: Frac::new(1, 2), kind, above: false, moved: Moved::default() });
    });
    // From the last to the first is as good as the other way around.
    let (x, end) = doc.score().excerpt(at(0, 3, 4), at(0, 1, 4)).unwrap();
    assert_eq!((x.count(), end), (3, at(0, 1, 1)));
    // Over the barline, a note is parted and tied.
    let done = doc.attempt(|t| t.paste_excerpt(at(1, 5, 8), &x));
    assert_eq!(done, Some((at(1, 5, 8), at(2, 1, 8))));
    assert_eq!(show(&doc, V1, 0), "r 1/4, C5 1/4, D5 1/4, E5 1/4 | F5 1/2, r 1/8, C5 1/4, D5~ 1/8 | D5 1/8, E5 1/4, r 1/8, r 1/2");
    // The slur with both its ends came along, and the other did not. The hairpin ends with the notes.
    let slurs = |l: Loc| doc.score().event(l).unwrap().slur_ends(false);
    assert_eq!([at(1, 5, 8), at(2, 0, 1), at(2, 1, 8)].map(slurs), [(true, false), (false, true), (false, false)]);
    let hairpin = &doc.score().staff_measure(V1, 1).directions[0];
    assert_eq!((hairpin.at, hairpin.kind.len()), (Frac::new(7, 8), Some(Frac::new(1, 2))));
    doc.score().check().unwrap();
    // Past the end there are measures added.
    let (x, end) = doc.score().excerpt(at(1, 0, 1), at(2, 1, 8)).unwrap();
    assert_eq!(end, at(2, 3, 8));
    doc.attempt(|t| t.paste_excerpt(at(2, 1, 1), &x)).unwrap();
    assert_eq!(doc.score().measures.len(), 5);
    assert!(show(&doc, V1, 0).ends_with("| F5 1/2, r 1/8, C5 1/4, D5~ 1/8 | D5 1/8, E5 1/4, r 1/8, r 1/2"));
}

#[test]
fn a_copied_tuplet_stays_whole_or_goes_nowhere() {
    let mut doc = doc(2, (4, 4));
    doc.edit(|t| {
        t.enter(at(0, 0, 1), d("1/8:3/2"), &[p("C5")]);
        t.enter(at(0, 1, 12), d("1/8:3/2"), &[p("D5")]);
        t.enter(at(0, 1, 4), d("1/4"), &[p("E5")]);
    });
    // One note of it brings the rest.
    let (x, end) = doc.score().excerpt(at(0, 1, 12), at(0, 1, 12)).unwrap();
    assert_eq!((x.count(), end), (3, at(0, 1, 4)));
    let before = doc.score().clone();
    for bad in [at(0, 7, 8), at(0, 1, 12)] {
        assert!(doc.attempt(|t| t.paste_excerpt(bad, &x)).is_none());
        assert_eq!(*doc.score(), before);
    }
    assert!(doc.attempt(|t| t.paste_excerpt(at(0, 3, 4), &x)).is_some());
    assert_eq!(doc.score().voice(V1, 0, 0)[..3], doc.score().voice(V1, 0, 0)[5..]);
    doc.undo();
    assert_eq!(*doc.score(), before);
}

#[test]
fn rests_in_a_pickup_show_the_beats_that_lead_to_the_barline() {
    let mut doc = doc(3, (4, 4));
    doc.edit(|t| t.set_length(0, Frac::new(5, 8)));
    doc.edit(|t| t.enter(at(0, 1, 2), d("1/8"), &[p("C5")]));
    assert_eq!(show(&doc, V1, 0), "r 1/8, r 1/4, r 1/8, C5 1/8 | - | -");
    // What is left after a repeat begins as late as the measure before it ended.
    doc.edit(|t| {
        t.set_length(1, Frac::new(3, 4));
        t.set_length(2, Frac::new(1, 4));
    });
    assert_eq!([0, 1, 2].map(|m| doc.score().late(m)), [Frac::new(3, 8), Frac::ZERO, Frac::new(3, 4)]);
}

#[test]
fn a_note_on_the_other_staff_stays_in_its_voice() {
    let i = vec![instrument("harp").unwrap(), instrument("violin").unwrap()];
    let mut doc = Document::new(Score::new("", i, 1, TimeSig::new(4, 4), Key::new(0)));
    let on = |staff, n| Loc { staff: StaffId { part: 0, staff }, measure: 0, voice: 0, at: Frac::new(n, 8) };
    let (upper, lower) = (on(0, 0).staff, on(1, 0).staff);
    doc.edit(|t| {
        for (n, name) in ["C3", "F#4", "F4", "A3"].into_iter().enumerate() {
            t.enter(on(1, n as i64), d("1/8"), &[p(name)]);
        }
        assert!(t.set_cross(on(1, 1), -1) && t.set_cross(on(1, 2), -1));
        // There is nothing further up, nor below.
        assert!(!t.set_cross(on(1, 1), -2) && !t.set_cross(on(1, 1), 1));
        // Rests stay where they are.
        assert!(!t.set_cross(on(1, 4), -1));
        let violin = Loc { staff: StaffId { part: 1, staff: 0 }, ..on(0, 0) };
        t.enter(violin, d("1/4"), &[p("C5")]);
        assert!(!t.set_cross(violin, 1));
    });
    let s = doc.score();
    assert_eq!(show(&doc, lower, 0), "C3 1/8, F#4 1/8, F4 1/8, A3 1/8, r 1/2");
    let shown = |staff| s.shown(staff, 0).iter().filter(|e| !e.event.is_rest()).map(|e| e.index).collect::<Vec<_>>();
    assert_eq!((shown(upper), shown(lower)), (vec![1, 2], vec![0, 3]));
    assert!(s.has_guests(upper, 0) && !s.has_guests(lower, 0));
    // Accidentals are read where the notes are.
    let signs = |staff| s.read(staff, 0, false).iter().map(|n| (n.written.to_string(), n.needed)).collect::<Vec<_>>();
    assert_eq!(signs(upper), [("F#4".to_string(), true), ("F4".to_string(), true)]);
    assert_eq!(signs(lower), [("C3".to_string(), false), ("A3".to_string(), false)]);
    assert_eq!(s.implied_alter(on(0, 2), None, p("F4").diatonic(), false), 1);
    assert_eq!(s.implied_alter(on(1, 3), None, p("F4").diatonic(), false), 0);

    assert_eq!(from_json(&to_json(s)).unwrap(), *s);
    let bad = to_json(s).replacen(r#""cross":-1"#, r#""cross":-9"#, 1);
    assert!(from_json(&bad).is_err());
    let before = s.clone();
    doc.undo();
    doc.redo();
    assert_eq!(*doc.score(), before);
    // What is left of it stays there when it is cut short.
    doc.edit(|t| t.enter(on(1, 1), d("1/16"), &[p("G4")]));
    assert!(!doc.score().has_guests(upper, 0) || doc.score().event(on(1, 2)).unwrap().set.cross == -1);
}

#[test]
fn grace_notes_have_marks_of_their_own() {
    let mut doc = doc(1, (4, 4));
    let first = GraceId { after: false, index: 0 };
    doc.edit(|t| {
        t.enter(at(0, 0, 1), d("1/4"), &[p("C5")]);
        t.set_graces(at(0, 0, 1), false, |g| g.notes = vec![grace("1/16", &["A4", "F5"]), grace("1/16", &["B4"])]);
    });
    // With nothing to say, they are written as they always were.
    assert!(to_json(doc.score()).contains(r#""pitches":["A4","F5"]"#));
    doc.edit(|t| {
        assert!(t.toggle_grace_articulation(at(0, 0, 1), first, Articulation::Staccato));
        assert!(!t.toggle_grace_articulation(at(0, 0, 1), first, Articulation::Fermata));
        assert!(!t.toggle_grace_articulation(at(0, 0, 1), first, Articulation::Breath));
        t.set_reminder(at(0, 0, 1), Some(first), p("F5"), Reminder::Bracketed);
        t.set_finger(at(0, 0, 1), Some(first), p("A4"), Finger::new(2));
    });
    let s = doc.score();
    let e = s.event(at(0, 0, 1)).unwrap();
    let g = e.grace(first).unwrap();
    assert_eq!((g.artics.as_slice(), g.notes[0].finger, g.notes[1].reminder), (&[Articulation::Staccato][..], Finger::new(2), Reminder::Bracketed));
    assert!(e.artics.is_empty() && e.notes[0].finger.is_none());
    let sign = s.read(V1, 0, false).into_iter().find(|n| n.written == p("F5")).unwrap();
    assert_eq!((sign.needed, sign.sign), (false, Some(true)));
    let text = to_json(s);
    assert_eq!(from_json(&text).unwrap(), *s);
    assert!(from_json(&text.replacen(r#""artics":["staccato"]"#, r#""artics":["fermata"]"#, 1)).is_err());
    doc.edit(|t| t.toggle_grace_articulation(at(0, 0, 1), first, Articulation::Staccato));
    assert!(doc.score().event(at(0, 0, 1)).unwrap().before.notes[0].artics.is_empty());
}

/// Strings with a line in the violins and chords in the violas, four measures long.
fn strings() -> Document {
    let find = |id: &str| catalog().find(|i| i.id == id).unwrap();
    let mut doc = Document::new(Score::new("Strings", vec![find("violin"), find("viola")], 6, TimeSig::new(4, 4), Key::default()));
    doc.edit(|t| {
        for m in 0..6 {
            let at = |part| Loc { staff: StaffId { part, staff: 0 }, measure: m, voice: 0, at: Frac::ZERO };
            t.enter(at(0), Dur::new(Base::Whole), &["A4".parse().unwrap()]);
            t.enter(at(1), Dur::new(Base::Whole), &["C4".parse().unwrap(), "E4".parse().unwrap()]);
        }
    });
    doc
}

#[test]
fn a_section_divides_for_some_measures_and_comes_together_again() {
    let mut doc = strings();
    let before = doc.score().clone();
    let (violin, viola) = (StaffId { part: 0, staff: 0 }, StaffId { part: 1, staff: 0 });
    let pitches = |s: &Score, id, m| s.voice(id, m, 0).iter().flat_map(|e| &e.notes).map(|n| n.pitch.to_string()).collect::<Vec<_>>();

    // One line goes to both, and a chord is shared out.
    let second = doc.edit(|t| t.divide(violin, 2..4)).unwrap();
    let low = doc.edit(|t| t.divide(viola, 2..4)).unwrap();
    let s = doc.score();
    assert_eq!((pitches(s, violin, 2), pitches(s, second, 2)), (vec!["A4".into()], vec!["A4".into()]));
    assert_eq!((pitches(s, viola, 3), pitches(s, low, 3)), (vec!["E4".into()], vec!["C4".into()]));
    assert_eq!(s.clef_at(low, 2), Clef::Alto);
    let there: Vec<bool> = (0..6).map(|m| s.is_there(second, m)).collect();
    assert_eq!(there, [false, false, true, true, false, false]);
    let words = |s: &Score, m| s.staff_measure(violin, m).directions.iter().map(|d| format!("{:?}", d.kind)).collect::<String>();
    assert!(words(s, 2).contains("div.") && words(s, 4).contains("unis."));
    assert_eq!(from_json(&to_json(s)).unwrap(), *s);

    // More measures inside belong to it, and more after it don't.
    doc.edit(|t| t.insert_measures(3, 1));
    doc.edit(|t| t.insert_measures(5, 1));
    let there: Vec<bool> = (0..8).map(|m| doc.score().is_there(second, m)).collect();
    assert_eq!(there, [false, false, true, true, true, false, false, false]);
    doc.undo();
    doc.undo();

    // The words stay at its ends when it gets shorter or longer.
    let said = |s: &Score| (0..6).map(|m| match words(s, m) { w if w.contains("div.") => 'd', w if w.contains("unis.") => 'u', _ => '-' }).collect::<String>();
    assert_eq!(said(doc.score()), "--d-u-");
    doc.edit(|t| t.divide(violin, 4..5));
    assert_eq!(said(doc.score()), "--d--u");
    doc.edit(|t| t.unite(0, 3..4));
    assert_eq!(said(doc.score()), "--dudu");
    doc.undo();
    doc.undo();

    // Together again, everything is as it was.
    assert_eq!(doc.edit(|t| t.unite(1, 2..4)), Some(0));
    assert_eq!(doc.edit(|t| t.unite(1, 2..4)), None);
    assert_eq!(doc.score().parts[1].staves, before.parts[1].staves);
    assert_eq!(doc.edit(|t| t.unite(0, 2..4)), Some(0));
    assert_eq!(doc.score().parts[0].staves, before.parts[0].staves);
    while doc.undo() {}
    assert_eq!(doc.score().parts[0].staves.len(), 1);
}

#[test]
fn a_part_has_no_more_than_four_staves_and_a_piano_none_but_its_own() {
    let mut doc = strings();
    let violin = StaffId { part: 0, staff: 0 };
    let all: Vec<_> = (0..4).map(|_| doc.edit(|t| t.divide(violin, 0..2)).map(|s| s.staff)).collect();
    assert_eq!(all, [Some(1), Some(2), Some(3), None]);
    // A staff free elsewhere is used again.
    assert_eq!(doc.edit(|t| t.divide(violin, 3..5)).map(|s| s.staff), Some(1));
    let piano = catalog().find(|i| i.id == "piano").unwrap();
    let mut doc = Document::new(Score::new("", vec![piano], 2, TimeSig::new(4, 4), Key::default()));
    assert_eq!(doc.edit(|t| t.divide(violin, 0..1)), None);
}

/// Which measures the notes in each are the same as, by their highest pitch.
fn tops(s: &Score, staff: StaffId) -> Vec<String> {
    let full = s.written_out();
    (0..s.measures.len()).map(|m| full.voice(staff, m, 0).iter().filter_map(|e| e.top()).map(|p| p.to_string()).collect::<Vec<_>>().join(" ")).collect()
}

#[test]
fn signs_repeat_what_is_before_them_whatever_it_becomes() {
    let id = StaffId { part: 0, staff: 0 };
    let mut doc = Document::new(Score::new("Again", vec![instrument("violin").unwrap()], 7, TimeSig::new(4, 4), Key::new(0)));
    let at = |m| Loc { staff: id, measure: m, voice: 0, at: Frac::ZERO };
    let p = |s: &str| s.parse::<Pitch>().unwrap();
    doc.edit(|t| {
        t.enter(at(0), Dur::new(Base::Whole), &[p("C5")]);
        t.enter(at(1), Dur::new(Base::Whole), &[p("D5")]);
        t.enter(at(3), Dur::new(Base::Whole), &[p("G5")]);
    });
    let before = doc.score().clone();
    assert!(!doc.edit(|t| t.repeat_before(&[id], 0..1, 1)));
    assert!(!doc.edit(|t| t.repeat_before(&[id], 2..5, 2)));
    assert!(doc.edit(|t| t.repeat_before(&[id], 2..6, 2)));
    assert_eq!(tops(doc.score(), id), ["C5", "D5", "C5", "D5", "C5", "D5", ""]);
    assert_eq!((2..6).map(|m| doc.score().again(id, m)).collect::<Vec<_>>(), [Some((2, Again::End)), None, Some((2, Again::End)), None]);
    assert_eq!(from_json(&to_json(doc.score())).unwrap(), *doc.score());

    // They follow the first.
    doc.edit(|t| t.enter(at(1), Dur::new(Base::Whole), &[p("E5")]));
    assert_eq!(tops(doc.score(), id), ["C5", "E5", "C5", "E5", "C5", "E5", ""]);
    let signs = doc.score().clone();

    // Whatever would part them from it has the notes written instead.
    doc.edit(|t| t.insert_measures(3, 1));
    assert_eq!(tops(doc.score(), id), ["C5", "E5", "C5", "", "E5", "C5", "E5", ""]);
    doc.undo();
    assert_eq!(*doc.score(), signs);
    doc.edit(|t| t.remove_measures(0..1));
    assert_eq!(tops(doc.score(), id), ["E5", "C5", "E5", "C5", "E5", ""]);
    doc.undo();
    doc.edit(|t| t.transpose(&[id], 4..7, Interval { diatonic: 1, chromatic: 2 }));
    assert_eq!(tops(doc.score(), id), ["C5", "E5", "C5", "E5", "D5", "F#5", ""]);
    doc.undo();
    assert!(doc.edit(|t| t.set_time(0, TimeSig::new(2, 4))));
    assert_eq!(tops(doc.score(), id)[..12], ["C5", "C5", "E5", "E5", "C5", "C5", "E5", "E5", "C5", "C5", "E5", "E5"]);
    doc.undo();
    assert_eq!(*doc.score(), signs);

    // Silence is repeated as well.
    doc.edit(|t| assert!(t.repeat_before(&[id], 6..7, 1)));
    doc.edit(|t| t.clear(&[id], 5..6));
    assert!(doc.edit(|t| t.set_time(0, TimeSig::new(2, 4))));
    doc.undo();
    doc.undo();
    doc.undo();

    // A copy without the first has the notes.
    let clip = doc.score().copy(&[id], 5..6);
    doc.edit(|t| t.paste(&clip, id, 6));
    assert_eq!((tops(doc.score(), id)[6].as_str(), doc.score().repeats(id, 6)), ("E5", None));
    doc.undo();
    assert!(doc.edit(|t| t.write_out(&[id], 2..6)));
    assert_eq!((2..6).filter(|m| doc.score().repeats(id, *m).is_some()).count(), 0);
    assert_eq!(tops(doc.score(), id), tops(&signs, id));
    while doc.undo() && *doc.score() != before {}
    assert_eq!(*doc.score(), before);
}

/// What a voice has over some measures: each length, and the pitch if it isn't a rest.
fn said(s: &Score, staff: StaffId, measures: std::ops::Range<usize>) -> String {
    let one = |e: &Event| format!("{}{}{}", e.top().map_or("-".into(), |p| p.to_string()), if e.notes.iter().any(|n| n.tie) { "~" } else { "" }, format_args!("={}", e.dur));
    measures.map(|m| s.voice(staff, m, 0).iter().map(one).collect::<Vec<_>>().join(" ")).collect::<Vec<_>>().join(" | ")
}

#[test]
fn notes_are_written_twice_or_half_as_long() {
    let id = StaffId { part: 0, staff: 0 };
    let mut doc = Document::new(Score::new("Long", vec![instrument("violin").unwrap()], 3, TimeSig::new(4, 4), Key::new(0)));
    let at = |m, n, d| Loc { staff: id, measure: m, voice: 0, at: Frac::new(n, d) };
    let p = |s: &str| s.parse::<Pitch>().unwrap();
    let whole = |a: usize, b: usize| ((a, Frac::ZERO), (b, Frac::new(1, 1)));
    doc.edit(|t| {
        for (n, s) in ["C5", "D5", "E5"].iter().enumerate() {
            t.enter(at(0, n as i64, 4), Dur::new(Base::Quarter), &[p(s)]);
        }
        t.enter(at(0, 3, 4), Dur::new(Base::Half), &[p("F5")]);
        t.set_dynamic(at(0, 0, 1), Some(Dynamic::P));
        t.add_direction(id, 0, Direction::new(Frac::new(1, 4), DirectionKind::Hairpin { shape: Hairpin::Crescendo, len: Frac::new(1, 2), words: None, }));
    });
    let before = doc.score().clone();
    assert_eq!(said(&before, id, 0..2), "C5=1/4 D5=1/4 E5=1/4 F5~=1/4 | F5=1/4 -=1/4 -=1/2");

    // A note over a barline is one again where it fits.
    let done = doc.attempt(|t| t.stretch(id, &[0], whole(0, 1), false)).unwrap();
    assert_eq!(said(doc.score(), id, 0..3), "C5=1/8 D5=1/8 E5=1/8 F5~=1/8 F5=1/8 -=1/8 -=1/4 |  | ".replace("F5~=1/8 F5=1/8", "F5=1/4"));
    assert_eq!(done, [(at(0, 0, 1), at(0, 3, 4))]);
    let line = &doc.score().staff_measure(id, 0).directions[0];
    assert_eq!((line.at, line.kind.len()), (Frac::new(1, 8), Some(Frac::new(1, 4))));
    assert_eq!(doc.score().voice(id, 0, 0)[0].dynamic, Some(Dynamic::P));
    // And back.
    doc.attempt(|t| t.stretch(id, &[0], whole(0, 0), true)).unwrap();
    assert_eq!(said(doc.score(), id, 0..2), said(&before, id, 0..2));
    assert_eq!(doc.score().staff_measure(id, 0).directions, before.staff_measure(id, 0).directions);

    // Only some of them, over what comes after.
    let time = doc.score().time_of(at(0, 1, 4), at(0, 2, 4)).unwrap();
    doc.attempt(|t| t.stretch(id, &[0], time, true)).unwrap();
    assert_eq!(said(doc.score(), id, 0..2), "C5=1/4 D5=1/2 E5~=1/4 | E5=1/4 -=1/4 -=1/2");
    while doc.undo() && *doc.score() != before {}
    assert_eq!(*doc.score(), before);

    // A mark at a moment too fine for a file is moved a little.
    doc.edit(|t| t.add_direction(id, 2, Direction::new(Frac::new(77, 3072), DirectionKind::Hairpin { shape: Hairpin::Crescendo, len: Frac::new(5, 3072), words: None })));
    doc.attempt(|t| t.stretch(id, &[0], whole(2, 2), false)).unwrap();
    assert_eq!(from_json(&to_json(doc.score())).unwrap(), *doc.score());
    doc.undo();
    doc.undo();

    // Nothing is shorter than the shortest, nor may a tuplet go across a barline.
    doc.edit(|t| t.enter(at(2, 0, 1), Dur::new(Base::N256), &[p("C5")]));
    let now = doc.score().clone();
    assert!(doc.attempt(|t| t.stretch(id, &[0], whole(2, 2), false)).is_none());
    assert_eq!(*doc.score(), now);
    doc.edit(|t| {
        t.enter(at(1, 1, 2), Dur::new(Base::Half), &[p("C5")]);
        t.set_tuplet(at(1, 1, 2), Some(Tuplet::usual(3)));
    });
    let time = doc.score().time_of(at(1, 1, 2), at(1, 1, 2)).unwrap();
    assert!(doc.attempt(|t| t.stretch(id, &[0], time, true)).is_none());
    assert!(doc.attempt(|t| t.stretch(id, &[0], time, false)).is_some());
}
