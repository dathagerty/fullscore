//! What is played in time comes out as whoever played it would have written it.

use score::*;

const STAFF: StaffId = StaffId { part: 0, staff: 0 };

fn blank(time: TimeSig, measures: usize) -> Document {
    Document::new(Score::new("", vec![instrument("flute").unwrap()], measures, time, Key::new(0)))
}

fn sounding(_: &Score, _: usize, key: u8) -> Option<Pitch> {
    Some(Pitch::from_midi(key.into(), Key::new(0)))
}

/// Writes lengths and keys, 0 for a rest, one after another.
fn line(doc: &mut Document, notes: &[(&str, u8)]) {
    doc.edit(|t| {
        let mut at = Loc { staff: STAFF, measure: 0, voice: 0, at: Frac::ZERO };
        for (dur, key) in notes {
            let pitches: Vec<Pitch> = (*key > 0).then(|| Pitch::from_midi((*key).into(), Key::new(0))).into_iter().collect();
            at = t.enter(at, dur.parse().unwrap(), &pitches).unwrap();
        }
    });
}

/// Someone who is never more than so far off, in whole notes, and lets go of keys early. At 120, a
/// hundredth is 20 thousandths of a second.
fn play(s: &Score, off: f64, mut seed: u32) -> Vec<Struck> {
    let mut sway = || {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        (f64::from(seed >> 16 & 0x7FFF) / 16383.5 - 1.0) * off
    };
    let mut out: Vec<Struck> = Vec::new();
    let mut start = Frac::ZERO;
    let mut tied: Vec<Pitch> = vec![];
    for m in 0..s.measures.len() {
        for (at, e) in with_onsets(s.voice(STAFF, m, 0)) {
            let (down, len) = ((start + at).to_f64(), e.dur.len().to_f64());
            let early = (len * 0.2).min(0.05);
            for n in &e.notes {
                match out.iter_mut().rev().find(|o| tied.contains(&n.pitch) && i32::from(o.key) == n.pitch.midi()) {
                    Some(o) => o.up = down + len - early,
                    None => out.push(Struck { key: n.pitch.midi() as u8, down: down + sway(), up: down + len - early + sway() }),
                }
            }
            tied = e.notes.iter().filter(|n| n.tie).map(|n| n.pitch).collect();
        }
        start += s.measures[m].len();
    }
    out
}

fn shown(s: &Score) -> Vec<String> {
    let one = |e: &Event| {
        let notes: Vec<String> = e.notes.iter().map(|n| format!("{}{}", n.pitch, if n.tie { "~" } else { "" })).collect();
        format!("{} {}", e.dur, notes.join("+"))
    };
    (0..s.measures.len()).map(|m| s.voice(STAFF, m, 0).iter().map(one).collect::<Vec<_>>().join(", ")).collect()
}

fn comes_back(time: TimeSig, measures: usize, off: f64, notes: &[(&str, u8)]) {
    let mut doc = blank(time, measures);
    line(&mut doc, notes);
    for seed in 1..40 {
        let struck = play(doc.score(), off, seed);
        let mut again = blank(time, measures);
        again.edit(|t| t.write_take(STAFF, 0, 0, &struck, Base::N16, &sounding));
        assert_eq!(shown(again.score()), shown(doc.score()), "seed {seed}");
        assert!(again.score().check().is_ok());
    }
}

#[test]
fn ordinary_rhythms_are_written_as_they_were_meant() {
    let (four, q, e, s) = (TimeSig::new(4, 4), "1/4", "1/8", "1/16");
    comes_back(four, 2, 0.012, &[(q, 60), (q, 62), (e, 64), (e, 65), (q, 67), ("1/2", 69), (q, 0), (q, 60)]);
    comes_back(four, 1, 0.012, &[("1/8.", 60), (s, 62), (s, 64), (s, 65), (s, 67), (s, 69), (e, 71), (q, 72), (e, 71)]);
    comes_back(TimeSig::new(3, 4), 2, 0.012, &[("1/4.", 60), (e, 62), (q, 64), ("1/2.", 65)]);
    comes_back(TimeSig::new(6, 8), 2, 0.012, &[(e, 60), (e, 62), (e, 64), (q, 65), (e, 67), ("1/4.", 69), (s, 60), (s, 62), (e, 64), (e, 65)]);
}

#[test]
fn beats_in_three_are_told_from_beats_in_two() {
    let t = "1/8:3/2";
    comes_back(TimeSig::new(4, 4), 2, 0.006, &[
        ("1/4", 60), (t, 62), (t, 64), (t, 65), ("1/8", 67), ("1/8", 65), ("1/4", 64),
        ("1/4:3/2", 60), (t, 62), ("1/16", 64), ("1/16", 65), ("1/8", 67), ("1/2", 72),
    ]);
}

#[test]
fn long_notes_go_over_barlines_and_measures_are_added_for_them() {
    let mut doc = blank(TimeSig::new(4, 4), 1);
    let struck = [Struck { key: 60, down: 0.51, up: 1.74 }, Struck { key: 64, down: 0.495, up: 1.7 }, Struck { key: 62, down: 1.76, up: 1.98 }];
    let last = doc.edit(|t| t.write_take(STAFF, 0, 0, &struck, Base::N16, &sounding));
    assert_eq!(shown(doc.score()), ["1/2 , 1/2 C4~+E4~", "1/2. C4+E4, 1/4 D4"]);
    assert_eq!((last, doc.score().measures.len()), (Some(1), 2));
    assert_eq!(doc.score().measures[1].barline, Barline::Final);
    // All of it is one thing to undo.
    doc.undo();
    assert_eq!(doc.score().measures.len(), 1);
    assert!(doc.score().staff_measure(STAFF, 0).is_silent());
}

#[test]
fn only_the_measures_played_in_are_replaced() {
    let mut doc = blank(TimeSig::new(4, 4), 3);
    line(&mut doc, &[("1/1", 60), ("1/1", 62), ("1/1", 64)]);
    // A little before the beat, and so before the measure.
    let struck = [Struck { key: 72, down: -0.01, up: 0.2 }];
    doc.edit(|t| t.write_take(STAFF, 0, 1, &struck, Base::N16, &sounding));
    assert_eq!(shown(doc.score()), ["1/1 C4", "1/4 C5, 1/4 , 1/2 ", "1/1 E4"]);
    let nothing = doc.edit(|t| t.write_take(STAFF, 0, 1, &[], Base::N16, &sounding));
    assert_eq!(nothing, None);
}

#[test]
fn chords_need_not_be_struck_at_quite_the_same_time() {
    let mut doc = blank(TimeSig::new(4, 4), 1);
    // Around the middle between two sixteenths, which would otherwise part them.
    let struck = [(60, 0.024), (64, 0.033), (67, 0.038)].map(|(key, down)| Struck { key, down, up: 0.24 });
    doc.edit(|t| t.write_take(STAFF, 0, 0, &struck, Base::N16, &sounding));
    assert_eq!(shown(doc.score()), ["1/4 C4+E4+G4, 1/4 , 1/2 "]);
}

#[test]
fn pickups_and_cut_time_are_counted_as_they_are_written() {
    let mut doc = blank(TimeSig::new(2, 2), 2);
    doc.edit(|t| t.set_length(0, Frac::new(1, 4)));
    let struck = [(0.0, 60), (0.125, 62), (0.25, 64), (1.0 / 3.0, 65), (5.0 / 12.0, 67), (0.5, 69)].map(|(down, key)| Struck { key, down, up: down + 0.1 });
    doc.edit(|t| t.write_take(STAFF, 0, 0, &struck, Base::N16, &sounding));
    assert_eq!(shown(doc.score()), ["1/8 C4, 1/8 D4", "1/8:3/2 E4, 1/8:3/2 F4, 1/8:3/2 G4, 1/8 A4, 1/8 , 1/2 "]);
}

#[test]
fn six_in_a_beat_are_told_from_other_notes() {
    let (t, e, s) = ("1/16:3/2", "1/8:3/2", "1/16");
    comes_back(TimeSig::new(4, 4), 1, 0.002, &[(t, 60), (t, 62), (t, 64), (t, 65), (t, 67), (t, 69), (s, 71), (s, 69), (s, 67), (s, 65), (e, 64), (e, 65), (e, 67), ("1/4", 60)]);
}

#[test]
fn held_notes_get_a_voice_of_their_own() {
    let n = |key, down, up| Struck { key, down, up };
    let keys = |v: &[Struck]| v.iter().map(|n| n.key).collect::<Vec<_>>();
    // A long low note under a line, then a chord, then a line over which one is held.
    let played = [
        n(48, 0.0, 1.0), n(72, 0.0, 0.24), n(74, 0.25, 0.51), n(76, 0.5, 0.99),
        n(60, 1.0, 1.24), n(64, 1.0, 1.23), n(67, 1.01, 1.25),
        n(80, 1.5, 2.0), n(60, 1.75, 2.0),
    ];
    let v = voices(&played);
    assert_eq!(keys(&v[0]), [72, 74, 76, 64, 60, 67, 80]);
    assert_eq!(keys(&v[1]), [48, 60]);
    assert!(v[2].is_empty());
}
